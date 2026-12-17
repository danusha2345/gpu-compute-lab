#!/usr/bin/env python3
"""Verify interpreter runs against a pinned GCL module and the CUDA control.

Supply --module gcl_pci.ko --runs NAME.log [...] --cuda control.log.
Each service log has a sibling NAME.kernel.log. --trials counts GCL runs
per device and program. CUDA contributes one untimed result per program.
The report and --self-test operate offline without loading a driver.
"""
import argparse
from collections import defaultdict
from functools import lru_cache
from hashlib import sha256
from pathlib import Path
import runpy
import struct
import sys
from zlib import crc32

stage = runpy.run_path(str(Path(__file__).with_name("check-stage.py")))
require = stage["require"]
N = 129
MASK = 0xffffffff
BASE = 0xfffffffe
TAG = 0x9c310086


def result(program, x, index):
    if program == 0:
        return x
    if program == 1:
        v = (x * 0x9e3779b1 + index - 0x13579bdf) & MASK
        shift = index & 31
        return (((v >> shift) | (v << (32 - shift))) & MASK) ^ x
    if program == 2:
        return (x + index * 255) & MASK
    raise ValueError("unexpected program")


@lru_cache(maxsize=3)
def reference(program):
    # Rebuild the 8-byte instructions from the client ABI. Code CRC covers
    # only active instructions. Both DST CRCs include the full page tail.
    stop = (0, 0, 0, 0, 0)
    ops = (
        [stop],
        [(1, 2, 0, 0, 0x9e3779b1), (4, 3, 0, 2, 0), (2, 3, 3, 1, 0),
         (1, 4, 0, 0, 0x13579bdf), (3, 3, 3, 4, 0), (10, 5, 3, 1, 0),
         (5, 5, 5, 0, 0), (0, 0, 5, 0, 0)],
        [(2, 0, 0, 1, 0)] * 255 + [stop],
    )[program]
    code = b"".join(struct.pack("<BBBBI", *op) for op in ops)
    src = [((i * 0x94d049bb) & MASK) ^ 0x81ff23ab for i in range(1024)]
    out = [result(program, x, (BASE + i) & MASK) if i < N else x ^ (TAG + program)
           for i, x in enumerate(src)]
    before = [x ^ MASK if i < N else x for i, x in enumerate(out)]

    def page(data):
        return f"{crc32(struct.pack('<1024I', *data)):08x}"

    return len(ops), f"{crc32(code):08x}", page(before), page(src), page(out)


def cuda_line(pci, program):
    instructions, code, before, src, dst = reference(program)
    return (f"CUDA_GR_PROGRAM pci={pci} program={program} instructions={instructions} "
            f"n={N} blocks=2 threads=128 base={BASE:08x} tag={TAG+program:08x} "
            f"text=2048 prechecked=36864 checked=36864 code_crc32={code} "
            f"before_crc32={before} src_crc32={src} dst_crc32={dst} rc=0")


def cuda_control(raw):
    require(raw.endswith("\n"), "empty or truncated CUDA transcript")
    rows = raw[:-1].split("\n")
    require(len(rows) % 4 == 0, "incomplete CUDA device block")
    expected = {}
    for start in range(0, len(rows), 4):
        pci = stage["field"](rows[start], "pci", stage["BDF"])
        require((pci, 0) not in expected, f"repeated CUDA device {pci}")
        for program in range(3):
            row = rows[start + program]
            require(row == cuda_line(pci, program),
                    f"incorrect CUDA result or launch parameters {pci} program={program}")
            expected[pci, program] = (int(stage["field"](row, "instructions", "[0-9]+")),
                                      stage["field"](row, "dst_crc32", "[0-9a-f]{8}"))
        require(rows[start+3] == f"PASS CUDA_GR_PROGRAM pci={pci} launches=3 cleanup=ok",
                f"missing or incorrect CUDA cleanup {pci}")
    return expected


def capture(service, kernel, digest):
    *_, step = stage["validate"](service, kernel, digest)
    require(step in stage["GR_PROGRAMS"], "expected interpreter step 49, 50 or 51")
    engine = next(row for row in service.splitlines() if row.startswith("GCL_ENGINE "))
    pci = stage["field"](engine, "bdf", stage["BDF"])
    prefix = f"gcl_pci {pci}: "
    rows = [line.partition(prefix)[2] for line in kernel.splitlines() if prefix in line]
    run = stage["one"](rows, "GCL_GR_RUN ", "")
    info = stage["one"](rows, "GCL_GR_PROGRAM ", "")
    program = int(stage["field"](info, "id", "[012]"))
    instructions = int(stage["field"](info, "instructions", "[0-9]+"))
    dst = stage["field"](info, "dst_crc32", "[0-9a-f]{8}")
    elapsed = int(stage["field"](run, "elapsed_ns", "[1-9][0-9]*"))
    # Journal timestamps and host names can change when re-exporting a run.
    # Without a run ID, identical timed records on one PCI address are ambiguous.
    return (pci, program), (instructions, dst), elapsed, (pci, step, run, info)


def report(samples, cuda, trials):
    require(trials > 0, "expected positive trial count")
    expected = cuda_control(cuda)
    times = defaultdict(list)
    seen = set()
    for key, observed, elapsed, fingerprint in samples:
        require(fingerprint not in seen, f"indistinguishable timed GR captures {key}")
        seen.add(fingerprint)
        require(key in expected and observed == expected[key], f"unmatched GCL capture {key}")
        times[key].append(elapsed)
    lines = ["CUDA verifies results only. GCL elapsed_ns covers submission through observed completion.",
             "pci program instructions dst_crc32 trial GCL_elapsed_ns"]
    for key in sorted(expected):
        pci, program = key
        instructions, dst = expected[key]
        require(len(times[key]) == trials, f"expected {trials} GCL runs for {pci} program={program}")
        for trial, elapsed in enumerate(times[key], 1):
            lines.append(f"{pci} {program} {instructions} {dst} {trial} {elapsed}")
    lines.append(f"PASS programs devices={len(expected)//3} programs=3 trials={trials} "
                 f"gcl_runs={len(seen)} cuda_runs={len(expected)}")
    return "\n".join(lines)


def read_runs(paths, digest):
    seen = set()
    for path in paths:
        try:
            require(path.suffix == ".log" and not path.name.endswith(".kernel.log"),
                    "expected a service .log")
            resolved = path.resolve()
            require(resolved not in seen, "duplicate service path")
            seen.add(resolved)
            yield capture(path.read_text(encoding="utf-8"),
                          path.with_suffix(".kernel.log").read_text(encoding="utf-8"), digest)
        except (OSError, ValueError) as error:
            raise ValueError(f"{path}: {error}") from error


def self_test():
    fixture = runpy.run_path(str(Path(__file__).with_name("test-live-log.py")))["fixture"]
    pci = "0000:42:00.0"
    vectors = [(1, "6522df69", "c7a5c0d7", "cef13743", "5a5aac70"),
               (8, "e464c286", "a5b81c87", "cef13743", "38477020"),
               (256, "4a15bff8", "2d470cd5", "cef13743", "b0b86072")]
    require([reference(i) for i in range(3)] == vectors, "program vector drift")
    control = "".join(cuda_line(pci, i) + "\n" for i in range(3))
    control += f"PASS CUDA_GR_PROGRAM pci={pci} launches=3 cleanup=ok\n"
    runs = [capture(*fixture(step, 0)) for step in (49, 50, 51)]
    base = report(runs, control, 1)
    require(f"{pci} 2 256 b0b86072 1 1\n" in base, "missing full program")
    require(report(reversed(runs), control, 1) == base, "program order affected single trial")
    repeated = runs + [capture(*fixture(step, 1)) for step in (51, 49, 50)]
    require(f"{pci} 1 8 38477020 2 2000000000\n" in report(repeated, control, 2),
            "lost or misattributed second trial")
    devices = [pci, "0001:00:1f.7", "0000:03:00.0"]
    multiple = []
    for addr in devices:
        for step in (49, 50, 51):
            service, kernel, digest = fixture(step, 0)
            multiple.append(capture(service.replace(pci, addr), kernel.replace(pci, addr), digest))
    combined = "".join(control.replace(pci, addr) for addr in reversed(devices))
    require("devices=3" in report(multiple, combined, 1), "multi-device coverage")

    def reject(fn, *args):
        try:
            fn(*args)
        except ValueError:
            return
        raise ValueError(f"{fn.__name__} accepted invalid input")

    for bad in (runs[:-1], runs[:2] + runs[:1], runs + runs, repeated, multiple):
        reject(report, bad, control, 1)
    reject(report, runs + runs, control, 2)
    for edit in (lambda k: k + "\n\n",
                 lambda k: k.replace("[ 1.0] ", "[ 42.0] other-host kernel: ")):
        replay = []
        for step in (49, 50, 51):
            service, kernel, digest = fixture(step, 0)
            replay.append(capture(service, edit(kernel), digest))
        reject(report, runs + replay, control, 2)
    reject(report, runs, combined, 1)
    reject(report, runs, control, 0)
    reject(report, runs, control.replace(pci, devices[1]), 1)
    for bad in ("", control[:-1], control + "\n", control + control, control.split("\n", 1)[1]):
        reject(report, runs, bad, 1)
    for src, dst in (("program=0", "program=1"), ("instructions=256", "instructions=255"),
                     ("n=129", "n=128"), ("blocks=2", "blocks=1"), ("base=fffffffe", "base=ffffffff"),
                     ("9c310087", "9c310086"), ("text=2048", "text=512"), ("36864", "24576"),
                     ("e464c286", "00000000"), ("cef13743", "cef13742"), ("c7a5c0d7", "5a5aac70"),
                     ("b0b86072", "b0b86073"), ("rc=0", "rc=-5"), ("cleanup=ok", "cleanup=err")):
        reject(report, runs, control.replace(src, dst, 1), 1)
    reject(capture, *fixture(39, 0))
    service, kernel, digest = fixture(50, 0)
    reject(capture, service, kernel, "0" * 64)
    for src, dst in (("38477020", "a5b81c87"), ("9c310087", "9c310086"),
                     ("checked=61440", "checked=57344"), ("elapsed_ns=1", "elapsed_ns=0")):
        reject(capture, service, kernel.replace(src, dst), digest)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--module", type=Path)
    parser.add_argument("--runs", nargs="+", type=Path)
    parser.add_argument("--cuda", type=Path)
    parser.add_argument("--trials", type=int, default=1)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        if not (args.module or args.runs or args.cuda):
            print("PASS synthetic program report checks")
            return
    if not (args.module and args.runs and args.cuda):
        parser.error("supply --module, --runs and --cuda together")
    digest = sha256(args.module.read_bytes()).hexdigest()
    print(report(read_runs(args.runs, digest), args.cuda.read_bytes().decode("ascii"), args.trials))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(f"FAIL program comparison: {error}")
