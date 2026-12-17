#!/usr/bin/env python3
"""Verify one GCL launch and three CUDA reference rows per PCI device and size.

Use --module gcl_pci.ko --cuda gr-cuda.log NAME.log [...] with the matching
NAME.kernel.log files, or --self-test alone. Offline only. No driver loading.
"""
import argparse
import hashlib
from pathlib import Path
import re
import runpy
import struct
import sys
from zlib import crc32

stage = runpy.run_path(str(Path(__file__).with_name("check-stage.py")))
require = stage["require"]
COUNTS = (1, 127, 128, 129, 1023, 1024)
TRIALS = 3
BASE, TAG = 0xfffffffe, 0x9c310086


def vectors(n):
    """Whole-page CRCs including the untouched tail, as in gr-cuda.rs."""
    src, before, after = [], [], []
    for i in range(1024):
        x = (i * 0x94d049bb & 0xffffffff) ^ 0x81ff23ab
        y = ((x * 1664525 + 1013904223) ^ (BASE + i)) & 0xffffffff
        src.append(x)
        before.append(y ^ 0xffffffff if i < n else x ^ TAG)
        after.append(y if i < n else x ^ TAG)
    return tuple(crc32(struct.pack("<1024I", *page)) for page in (before, src, after))


CRCS = {n: vectors(n) for n in COUNTS}


def cuda_line(pci, n):
    before, src, dst = CRCS[n]
    return (f"CUDA_GR pci={pci} n={n} blocks={(n+127)//128} threads=128 base={BASE:08x} "
            f"tag={TAG:08x} text=512 payload={4*n} prechecked=24576 checked=24576 guard=16384 "
            f"before_crc32={before:08x} src_crc32={src:08x} dst_crc32={dst:08x} rc=0\n").encode("ascii")


def check_cuda(raw, devices):
    # Match the exact replay byte stream. The device order is the one
    # recorded in trial 1, independent of the order of service log paths.
    lines = raw.splitlines(keepends=True)
    width = len(COUNTS)
    require(len(lines) == TRIALS * width * len(devices), "wrong number of CUDA_GR rows")
    order = []
    for i in range(len(devices)):
        match = re.match(rb"CUDA_GR pci=([^ ]+) ", lines[i * width])
        require(match, f"invalid CUDA device block {i+1}")
        order.append(match[1].decode("ascii"))
    require(set(order) == devices, "CUDA device list differs from GCL or repeats a PCI address")
    expected = [cuda_line(pci, n) for pci in order for n in COUNTS]
    for i, line in enumerate(lines):
        require(line == expected[i % len(expected)], f"CUDA reference mismatch on line {i+1}")


def launch(service, kernel, digest):
    *_, step = stage["validate"](service, kernel, digest)
    require(36 <= step <= 41, "expected a GR run at step 36..41")
    # Parse the same snapshot whose owner, VM, context, RELEASE0,
    # readback, shutdown, driver restoration and module hash just passed.
    # Other bound devices may be idle, only the GR_RUN owner contributes.
    row, = (s for s in kernel.splitlines() if ": GCL_GR_RUN " in s)
    pci = row.partition(": GCL_GR_RUN ")[0].rsplit("gcl_pci ", 1)[1]
    n = int(stage["field"](row, "words", "[0-9]+"))
    require(n == COUNTS[step-36], "unexpected size for engine step")
    return pci, n, int(stage["field"](row, "elapsed_ns", "[0-9]+"))


def collect(paths, digest):
    seen = set()
    for path in paths:
        try:
            require(path.suffix == ".log" and not path.name.endswith(".kernel.log"),
                    "expected a service .log")
            resolved = path.resolve()
            require(resolved not in seen, "duplicate service path")
            seen.add(resolved)
            yield launch(path.read_text(encoding="utf-8"),
                         path.with_suffix(".kernel.log").read_text(encoding="utf-8"), digest)
        except (ValueError, OSError) as exc:
            raise ValueError(f"{path}: {exc}") from exc


def report(records, cuda, digest):
    times = {}
    for pci, n, elapsed in records:
        require((pci, n) not in times, f"duplicate GCL launch for {pci} n={n}")
        times[pci, n] = elapsed
    devices = {pci for pci, _ in times}
    require(devices, "no GCL launches")
    for pci in devices:
        missing = [n for n in COUNTS if (pci, n) not in times]
        require(not missing, f"missing GCL sizes for {pci}: {missing}")
    check_cuda(cuda, devices)
    ordered = sorted(devices)
    rows = [f"sha256={digest}",
            "GCL elapsed_ns from PUT submission to observed GET and RELEASE0, one sample per cell.",
            "CUDA verifies output only. No CUDA timings, throughput or mining rates.",
            "   N  blocks  CUDA_dst_crc32  " + "  ".join(ordered)]
    for n in COUNTS:
        values = "  ".join(f"{times[pci, n]:12d}" for pci in ordered)
        rows.append(f"{n:4}  {(n+127)//128:6}        {CRCS[n][2]:08x}  {values}")
    rows.append(f"PASS GR devices={len(devices)} sizes={len(COUNTS)} gcl_runs={len(times)} "
                f"cuda_trials={TRIALS} cuda_rows={TRIALS*len(times)}")
    return "\n".join(rows)


def self_test():
    fixture = runpy.run_path(str(Path(__file__).with_name("test-live-log.py")))["fixture"]
    cases = [fixture(step, step % 2) for step in range(36, 42)]
    digest = cases[0][2]
    devices = ("0000:42:00.0", "0000:03:00.0", "0012:fe:1f.7")
    # Values pinned independently by the Rust CUDA replay tests.
    require(CRCS[1] == (0x4cb3cb29, 0xcef13743, 0x745034c7) and
            CRCS[1024] == (0x3c5de1e7, 0xcef13743, 0x0a1586fc), "wrong reference arithmetic")
    records = [launch(service.replace(devices[0], pci), kernel.replace(devices[0], pci), digest)
               for pci in devices for service, kernel, _ in cases]
    rows = [cuda_line(pci, n) for pci in devices for n in COUNTS]
    cuda = b"".join(rows) * TRIALS
    for count in (1, 3):
        text = report(reversed(records[:6*count]), b"".join(rows[:6*count]) * TRIALS, digest)
        require(f"PASS GR devices={count} sizes=6 gcl_runs={6*count} " in text, "bad report")

    def reject(fn, *args):
        try:
            fn(*args)
        except ValueError:
            return
        raise ValueError(f"{fn.__name__} accepted an invalid capture")

    for bad in ([], records[:-1], records[6:], records + records[:1], records[:-1] + records[:1]):
        reject(report, bad, cuda, digest)
    for bad in (cuda[:-1], cuda + b"\n", cuda + rows[0], b"".join(rows) * 2, cuda.replace(b"\n", b"\r\n"),
                cuda.replace(rows[0], rows[1], 1), cuda.replace(b"4cb3cb29", b"4cb3cb28", 1),
                cuda.replace(b"cef13743", b"00000000", 1), cuda.replace(b"0a1586fc", b"0a1586ff", 1),
                cuda.replace(b"guard=16384", b"guard=0", 1), cuda.replace(b"rc=0", b"rc=-5", 1),
                cuda.replace(devices[1].encode(), devices[0].encode()),
                b"".join(rows + rows[6:] + rows[:6] + rows)):
        reject(report, records, bad, digest)
    service, kernel, _ = cases[0]
    reject(launch, service, kernel, "0" * 64)
    for old, new in (("release=9c310086", "release=00000000"), ("checked=57344", "checked=0"),
                     ("words=1 ", "words=127 "), ("GCL_GR_RUN ", "omitted "),
                     ("elapsed_ns=1 ", "elapsed_ns=0 "), ("GCL_STAGE_RELEASE ", "missing ")):
        reject(launch, service, kernel.replace(old, new, 1), digest)
    for step in (32, 33, 35):
        reject(launch, *fixture(step, 0))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--module", type=Path)
    parser.add_argument("--cuda", type=Path)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("logs", nargs="*", type=Path)
    args = parser.parse_args()
    if not (args.module and args.cuda and args.logs):
        if not args.self_test or args.module or args.cuda or args.logs:
            parser.error("supply --module, --cuda and service logs, or --self-test alone")
    if args.self_test:
        self_test()
    if args.logs:
        digest = hashlib.sha256(args.module.read_bytes()).hexdigest()
        print(report(collect(args.logs, digest), args.cuda.read_bytes(), digest))
    else:
        print("PASS synthetic GR report checks")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError) as error:
        sys.exit(f"FAIL GR report: {error}")
