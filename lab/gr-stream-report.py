#!/usr/bin/env python3
"""Compare host submit-to-completion times on matched 519-job GR streams.

First use gr-stream-cuda.rs --replay to verify the complete CUDA transcript.
The module and its matching pair of service/kernel logs are checked here.
"""
import argparse
from hashlib import sha256
from pathlib import Path
import re
import runpy
import sys

stage = runpy.run_path(str(Path(__file__).with_name("check-stage.py")))
require = stage["require"]
N = 519
PCI = r"[0-9a-f]{4}:[0-9a-f]{2}:[01][0-9a-f]\.[0-7]"
TIME = re.compile(rf"CUDA_GR_TIME pci=({PCI}) seq=([0-9]+) words=([0-9]+) elapsed_ns=([1-9][0-9]*)")


def timed(rows):
    require(len(rows) == N, "expected exactly 519 timing samples per series")
    owner, total = None, 0
    for seq, row in enumerate(rows):
        match = TIME.fullmatch(row)
        require(match, f"invalid timing row {seq}")
        pci, index, words, ns = match.groups()
        if owner is None:
            owner = pci
        require(pci == owner and index == str(seq) and
                words == str(stage["GR_LENGTHS"][seq % 8]), f"CUDA order mismatch at {seq}")
        total += int(ns)
    return owner, total


def cuda_devices(path):
    devices = set()
    rows = path.read_text().splitlines()
    require(rows and len(rows) % 4 == 0, "missing CUDA checkpoints")
    for start in range(0, len(rows), 4):
        passed = re.fullmatch(rf"PASS CUDA_GR_STREAM pci=({PCI}) launches=519 prefixes=3 cleanup=ok",
                              rows[start + 3])
        require(passed and passed[1] not in devices, "bad CUDA device or duplicate")
        pci = passed[1]
        devices.add(pci)
        for i, jobs in enumerate((2, 16, N)):
            line = rows[start + i]
            require(line.startswith(f"CUDA_GR_STREAM pci={pci} jobs={jobs} ") and
                    line.endswith(f' dst_crc32={stage["GR_DST_CRC"][jobs]} rc=0'),
                    "CUDA checkpoint differs from GCL")
    return devices


def read_run(path, digest):
    kernel = path.with_suffix(".kernel.log").read_text()
    *_, step = stage["validate"](path.read_text(), kernel, digest)
    require(step == 44, f"{path}: expected a complete ring wrap")
    run, = (row for row in kernel.splitlines() if ": GCL_GR_RUN " in row)
    stream, = (row for row in kernel.splitlines() if ": GCL_GR_STREAM " in row)
    pci = run.split(": GCL_GR_RUN ")[0].rsplit("gcl_pci ", 1)[1]
    require(re.fullmatch(PCI, pci), "missing GR owner")
    elapsed = int(stage["field"](run, "elapsed_ns", "[0-9]+"))
    full = int(stage["field"](stream, "total_ns", "[0-9]+"))
    return pci, elapsed, full


def group(paths, devices, count, parse):
    grouped = {pci: [] for pci in devices}
    unique = set()
    for path in paths:
        pci, *values = parse(path)
        key = sha256(path.read_bytes()).digest()
        require(key not in unique and pci in devices, f"duplicate or unknown sample {path}")
        unique.add(key)
        grouped[pci].append(values)
    for pci in devices:
        require(len(grouped[pci]) == count, f"{pci}: expected {count} series")
    return grouped


def mean(values, col=0):
    return sum(row[col] for row in values) / (len(values) * N)


def compare(args):
    a = sha256(args.baseline_module.read_bytes()).hexdigest()
    b = sha256(args.module.read_bytes()).hexdigest()
    require(a != b and args.trials > 0, "missing distinct builds or trials")
    devices = cuda_devices(args.cuda)
    old = group(args.baseline, devices, 1, lambda path: read_run(path, a))
    new = group(args.runs, devices, args.trials, lambda path: read_run(path, b))
    cuda = group(args.times, devices, args.trials, lambda path: timed(path.read_text().splitlines()))
    print("Mean host latency in ns/job, including first launch. Not GPU-only timings.")
    print("GCL: PUT through observed GET+RELEASE in SYS. CUDA: launch through sync in VRAM.")
    print("Full GCL includes per-job preparation and verification inside the submit loop.")
    print("pci           baseline_ns  current_ns  CUDA_ns  decrease_pct  full_GCL_ns")
    for pci in sorted(devices):
        before, after = mean(old[pci]), mean(new[pci])
        reduction = 100 * (1 - after / before)
        print(f"{pci}  {before:11.2f}  {after:10.2f}  {mean(cuda[pci]):7.2f}  "
              f"{reduction:12.2f}  {mean(new[pci], 1):11.2f}")
    print(f"PASS streams devices={len(devices)} jobs={N} baseline=1 current={args.trials} "
          f"cuda={args.trials} dst_crc32={stage['GR_DST_CRC'][N]}")


def self_test():
    rows = [f"CUDA_GR_TIME pci=0000:01:00.0 seq={i} words={stage['GR_LENGTHS'][i % 8]} elapsed_ns=32"
            for i in range(N)]
    require(timed(rows) == ("0000:01:00.0", N * 32), "incorrect timing sum")
    for bad in (rows[:-1], rows + rows[:1], rows[::-1], [rows[1], *rows[1:]],
                [rows[0].replace("words=1", "words=2"), *rows[1:]],
                [rows[0].replace("01:00", "02:00"), *rows[1:]],
                [rows[0].replace("_ns=32", "_ns=0"), *rows[1:]]):
        try:
            timed(bad)
        except ValueError:
            continue
        raise ValueError("invalid timeline accepted")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--trials", default=3, type=int)
    for name in ("module", "baseline-module", "cuda"):
        parser.add_argument("--" + name, type=Path, required=True)
    for name in ("times", "baseline", "runs"):
        parser.add_argument("--" + name, type=Path, nargs="+", required=True)
    self_test()
    compare(parser.parse_args())


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(f"FAIL comparison: {error}")
