#!/usr/bin/env python3
"""Compare matched 519-job GCL and CUDA runs on one or more PCI devices.

--runs takes service logs for steps 44, 47, 48, each beside its .kernel.log.
--cuda takes complete gr-batch-cuda logs (one or more PCI devices per file).
One sample per depth, PCI device and trial is required for each driver.
No modules are loaded. Run --self-test alone for synthetic checks.
"""
import argparse
from collections import defaultdict
from functools import lru_cache
from hashlib import sha256
from pathlib import Path
import runpy
import struct
import sys
from typing import NamedTuple
from zlib import crc32

stage = runpy.run_path(str(Path(__file__).with_name("check-stage.py")))
require = stage["require"]
N = 519
DEPTH = {44: 1, 47: 8, 48: 7}
# The two short controls are verified but excluded from the latency sample.
PROFILES = ((2, 2), (16, 4), (N, 1), (N, 8), (N, 7))


class Sample(NamedTuple):
    pci: str
    depth: int
    elapsed: int
    full: int
    fingerprint: tuple


@lru_cache(maxsize=1)
def vectors():
    """CRC32 over complete active SRC and DST pages, including unused words."""
    mask = 0xffffffff
    source = [(i * 0x94d049bb) & mask ^ 0x81ff23ab for i in range(1024)]
    words = src = dst = 0
    checkpoints = {}
    for seq in range(N):
        n = stage["GR_LENGTHS"][seq % 8]
        salt = (seq * 0x9e3779b9) & mask
        x = [v ^ salt for v in source]
        y = [v ^ (0x9c310086 + seq) for v in x]
        for i in range(n):
            y[i] = ((x[i] * 1664525 + 1013904223) ^ (0xfffffffe + seq * 65537 + i)) & mask
        src = crc32(struct.pack("<1024I", *x), src)
        dst = crc32(struct.pack("<1024I", *y), dst)
        words += n
        checkpoints[seq + 1] = words, f"{src:08x}", f"{dst:08x}"
    for jobs, expected in stage["GR_DST_CRC"].items():
        require(checkpoints[jobs][2] == expected, "GCL and CUDA workload definitions diverged")
    return checkpoints


def cuda_profile(pci, jobs, depth, times):
    """Build the exact wire records independently from the observed durations."""
    checkpoints = vectors()
    head = f"pci={pci} jobs={jobs} depth={depth}"
    for first, ns in zip(range(0, jobs, depth), times, strict=True):
        active = min(depth, jobs - first)
        yield (f"CUDA_GR_BATCH_TIME {head} first={first} count={active} "
               f"dst_crc32={checkpoints[first + active][2]} elapsed_ns={ns}")
    words, src, dst = checkpoints[jobs]
    checked = len(times) * depth * 6 * 4096
    yield (f"CUDA_GR_BATCH {head} groups={len(times)} tail={jobs%depth} words={words} "
           f"prechecked={checked} checked={checked} src_crc32={src} dst_crc32={dst} "
           f"min_ns={min(times)} max_ns={max(times)} elapsed_ns={sum(times)} rc=0")


def cuda_samples(raw):
    require(raw.endswith("\n"), "empty or truncated CUDA transcript")
    rows = raw[:-1].split("\n")
    seen = set()
    offset = 0
    samples = []
    while offset < len(rows):
        pci = stage["field"](rows[offset], "pci", stage["BDF"])
        require(pci not in seen, f"repeated PCI block {pci}")
        seen.add(pci)
        for jobs, depth in PROFILES:
            groups = (jobs + depth - 1) // depth
            end = offset + groups
            require(end < len(rows), f"truncated CUDA profile {pci} depth={depth}")
            times = tuple(int(stage["field"](s, "elapsed_ns", "[1-9][0-9]{0,19}"))
                          for s in rows[offset:end])
            require(sum(times) < 1 << 64, "CUDA time overflow")
            expected = cuda_profile(pci, jobs, depth, times)
            for i, row in enumerate(expected, offset):
                require(row == rows[i], f"invalid CUDA record on line {i+1}")
            if jobs == N:
                samples.append(Sample(pci, depth, sum(times), 0, times))
            offset = end + 1
        require(offset < len(rows) and rows[offset] ==
                f"PASS CUDA_GR_BATCH pci={pci} profiles=5 launches=1575 cleanup=ok",
                f"missing or invalid CUDA cleanup {pci}")
        offset += 1
    return samples


def gcl_sample(service, kernel, digest):
    *_, step = stage["validate"](service, kernel, digest)
    require(step in DEPTH, "expected GCL steps 44, 47 or 48")
    engine = next(row for row in service.splitlines() if row.startswith("GCL_ENGINE "))
    pci = stage["field"](engine, "bdf", stage["BDF"])
    # check-stage already requires the unique records to have this same owner.
    prefix = f"gcl_pci {pci}: "
    rows = [line.partition(prefix)[2] for line in kernel.splitlines() if prefix in line]
    run = stage["one"](rows, "GCL_GR_RUN ", "")
    tag = "GCL_GR_STREAM " if step == 44 else "GCL_GR_BATCH "
    batch = stage["one"](rows, tag, f"dst_crc32={vectors()[N][2]}")
    elapsed = int(stage["field"](run, "elapsed_ns", "[0-9]+"))
    full = int(stage["field"](batch, "total_ns", "[0-9]+"))
    # Reject replay even if paths, wrappers or timestamps were changed.
    return Sample(pci, DEPTH[step], elapsed, full, (run, batch))


def aggregate(samples, trials, driver):
    groups = defaultdict(list)
    for sample in samples:
        key = sample.pci, sample.depth
        require(all(s.fingerprint != sample.fingerprint for s in groups[key]),
                f"duplicate {driver} capture {key}")
        groups[key].append(sample)
    devices = {pci for pci, _ in groups}
    require(devices and trials > 0, f"no {driver} samples or trials")
    for pci in devices:
        for depth in DEPTH.values():
            require(len(groups[pci, depth]) == trials,
                    f"expected {trials} {driver} samples for {pci} depth={depth}")
    return {key: (sum(s.elapsed for s in group), sum(s.full for s in group))
            for key, group in groups.items()}


def report(gcl, cuda, trials):
    gcl = aggregate(gcl, trials, "GCL")
    cuda = aggregate(cuda, trials, "CUDA")
    require(gcl.keys() == cuda.keys(), "GCL and CUDA device sets differ")
    devices = sorted({pci for pci, _ in gcl})
    lines = [f"PASS batch devices={len(devices)} trials={trials} jobs={N} profiles=3 "
             f"dst_crc32={vectors()[N][2]}",
             "Host elapsed times in ns. GCL uses SYS memory and CUDA uses VRAM.",
             "GCL measures PUT through all releases and GET. CUDA measures launches through sync.",
             "Means include the first launch and any partial tail. Full GCL includes checks.",
             "pci depth groups/run GCL/job CUDA/job GCL/group CUDA/group GCL_full/job GCL1/GCL CUDA1/CUDA GCL/CUDA"]
    for pci in devices:
        for depth in DEPTH.values():
            g, full = gcl[pci, depth]
            c = cuda[pci, depth][0]
            groups = (N + depth - 1) // depth
            # Include each actual kick once; a partial group is not padded to depth.
            jobs, kicks = N * trials, groups * trials
            lines.append(f"{pci} {depth} {groups} {g/jobs:.2f} {c/jobs:.2f} "
                         f"{g/kicks:.2f} {c/kicks:.2f} {full/jobs:.2f} "
                         f"{gcl[pci,1][0]/g:.3f} {cuda[pci,1][0]/c:.3f} {g/c:.3f}")
    return "\n".join(lines)


def compare(args):
    digest = sha256(args.module.read_bytes()).hexdigest()
    seen = set()
    gcl, cuda = [], []
    for path in args.runs + args.cuda:
        resolved = path.resolve()
        require(resolved not in seen, f"duplicate path {path}")
        seen.add(resolved)
    for path in args.runs:
        require(path.suffix == ".log" and not path.name.endswith(".kernel.log"),
                f"expected service log {path}")
        try:
            gcl.append(gcl_sample(path.read_text(encoding="utf-8"),
                                  path.with_suffix(".kernel.log").read_text(encoding="utf-8"), digest))
        except ValueError as exc:
            raise ValueError(f"{path}: {exc}") from exc
    for path in args.cuda:
        try:
            cuda.extend(cuda_samples(path.read_bytes().decode("ascii")))
        except ValueError as exc:
            raise ValueError(f"{path}: {exc}") from exc
    return report(gcl, cuda, args.trials)


def self_test():
    fixture = runpy.run_path(str(Path(__file__).with_name("test-live-log.py")))["fixture"]
    pci = "0000:42:00.0"
    gcl = [gcl_sample(*fixture(step, 0)) for step in (44, 47, 48)]

    def transcript(ns):
        lines = []
        for jobs, depth in PROFILES:
            lines.extend(cuda_profile(pci, jobs, depth, [ns] * len(range(0, jobs, depth))))
        lines.append(f"PASS CUDA_GR_BATCH pci={pci} profiles=5 launches=1575 cleanup=ok")
        return "\n".join(lines) + "\n"

    raw = transcript(4)
    cuda = cuda_samples(raw)
    expected = report(gcl, cuda, 1)
    require(f"{pci} 8 65 0.13 0.50 1.00 4.00 3853564.55 7.985 7.985 0.250" in expected,
            "wrong tail weighting or comparison ratios")
    require(report(gcl[::-1], cuda[::-1], 1) == expected, "input order affected comparison")
    # Non-identical repetitions contribute equally for a fixed profile.
    second = [gcl_sample(*fixture(step, 1)) for step in (48, 47, 44)]
    other = cuda_samples(transcript(8))
    require("trials=2" in report(gcl + second, cuda + other, 2), "missing repetition")
    multiple = [s._replace(pci=p) for p in (pci, "0000:03:00.0", "0001:04:00.0") for s in gcl]
    blocks = raw + raw.replace(pci, "0000:03:00.0") + raw.replace(pci, "0001:04:00.0")
    require("devices=3" in report(multiple, cuda_samples(blocks), 1), "multi-device coverage")

    def reject(fn, *args):
        try:
            fn(*args)
        except ValueError:
            return
        raise ValueError(f"invalid input accepted by {fn.__name__}")

    for bad in (raw[:-1], raw + raw, raw + "\n", raw.replace("first=0", "first=1", 1),
                raw.replace("cleanup=ok", "cleanup=err"), raw.replace("count=7", "count=8", 1),
                raw.replace("elapsed_ns=4", "elapsed_ns=0", 1), raw.replace("max_ns=4", "max_ns=5", 1),
                raw.replace("elapsed_ns=4", "elapsed_ns=5", 1), raw.replace("tail=7", "tail=1"),
                raw.replace("ce2a3de1", "ce2a3de0", 1), raw.replace("466c00fb", "466c00fa"),
                raw.replace("groups=75", "groups=74"), raw.replace("depth=8", "depth=7", 1)):
        reject(cuda_samples, bad)
    reject(report, gcl, cuda[:-1], 1)
    reject(report, gcl[1:], cuda, 1)
    reject(report, gcl + gcl, cuda, 2)
    reject(report, gcl, cuda + cuda, 2)
    reject(report, gcl, cuda, 3)
    reject(report, multiple, cuda, 1)
    reject(gcl_sample, *fixture(45, 0))
    service, kernel, digest = fixture(48, 0)
    reject(gcl_sample, service, kernel, "0" * 64)
    reject(gcl_sample, service, kernel.replace("split=1", "split=0"), digest)
    reject(gcl_sample, service, kernel.replace("ce2a3de1", "00000000"), digest)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--trials", default=3, type=int)
    parser.add_argument("--module", type=Path)
    parser.add_argument("--runs", nargs="+", type=Path)
    parser.add_argument("--cuda", nargs="+", type=Path)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")
    if args.self_test:
        self_test()
        if not (args.module or args.runs or args.cuda):
            print("PASS synthetic batch report checks")
            return
    if not (args.module and args.runs and args.cuda):
        parser.error("supply --module, --runs and --cuda together")
    print(compare(args))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(f"FAIL comparison: {error}")
