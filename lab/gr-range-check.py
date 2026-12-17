#!/usr/bin/env python3
"""Verify one step 61 capture against an independently supplied job count and PCI address."""
import argparse
from hashlib import sha256
from pathlib import Path
import re
import runpy
import sys

HERE = Path(__file__).resolve().parent
TESTS = runpy.run_path(str(HERE / "test-live-log.py"))
FAULT = runpy.run_path(str(HERE / "gr-chain-report.py"))["FAULT"]


def check(log, digest, jobs, pci, read=Path.read_bytes):
    # A fresh namespace per capture leaves the standard 1031-job profile intact.
    backup = runpy.run_path(str(HERE / "gr-backup-check.py"))
    stage = backup["STAGE"]
    require = stage["require"]
    require(1 <= jobs <= 4096 and re.fullmatch(stage["BDF"], pci), "invalid job count or PCI")
    a, b = TESTS["chain_crc"](jobs)
    stage["GR_JOBS"][61] = jobs
    stage["GR_CLIENT_SERIES"][61] = (3, 129, b)
    stage["GR_CHAIN_SRC"][61] = a
    cache = {}

    def data(path):
        require(not path.is_symlink(), f"linked capture: {path}")
        if path not in cache:
            cache[path] = read(path)
        return cache[path]

    [(name, device, step, size)] = backup["check_series"]([log], digest, data)
    require(step == 61 and device == pci, "wrong step or PCI")
    pre = data(log.parent / "pre.log")
    require(pre and pre == data(log.with_suffix(".post")), "device state drift")
    kernel = data(log.with_suffix(".kernel.log")).decode("utf-8")
    require(not FAULT.search(kernel), "kernel fault during capture")
    return (f"PASS GR range log={name} pci={pci} jobs={jobs} kicks={(jobs+7)//8} "
            f"wraps={jobs//512} a_crc32={a} b_crc32={b} backup={size}")


def self_test():
    pci = "0000:42:00.0"
    service, kernel, digest = TESTS["fixture"](61, 0)
    marker = f"[ 1.0] gcl_pci {pci}: "
    kernel = kernel.replace(marker + "GCL_ENGINE ", marker + "GR backup released bytes=2813952\n"
                            + marker + "GCL_ENGINE ")
    negatives = 0
    for jobs, kicks, a, b in ((1, 1, "cef13743", "a2262e37"),
                              (512, 64, "a3f6c285", "375d59b6"),
                              (4096, 512, "9fbb24af", "e58f1569")):
        log = Path.cwd() / f"native43-edge{jobs}a.log"
        key = log.with_suffix(".kernel.log")
        run = (f"GCL_GR_RUN words=129 put={jobs%512} get={jobs%512} "
               f"release={0x9c310085+jobs:08x} checked={(40*kicks+2)*4096} elapsed_ns=5190000 rc=0")
        low = 5190000 // kicks
        high = 5190000 - low * (kicks-1)
        chain = (f"GCL_GR_CHAIN jobs={jobs} done={jobs} programs=3 kicks={kicks} wraps={jobs//512} "
                 f"words={129*jobs} min_ns={low} max_ns={high} total_ns=7785000 "
                 f"src_crc32={a} dst_crc32={b} rc=0")
        text = re.sub(r"GCL_GR_RUN .*", run, kernel)
        text = re.sub(r"GCL_GR_CHAIN .*", chain, text)
        text = text.replace("polls=129 ", f"polls={kicks} ").replace("naps=129 ", f"naps={kicks} ")
        files = {log: service.encode(), key: text.encode(), log.parent / "pre.log": b"ok\n",
                 log.with_suffix(".post"): b"ok\n", log.parent / "memory.log": b"allocations_4608=0\n",
                 log.with_suffix(".mem.log"): b"allocations_4608=0\n"}
        check(log, digest, jobs, pci, files.__getitem__)
        for n, device, changes in (
                (jobs + 1 if jobs == 1 else jobs - 1, pci, {}), (jobs, "0000:43:00.0", {}),
                (jobs, pci, {key: text.replace(a, "00000000").encode()}),
                (jobs, pci, {key: text.replace(b, "00000000").encode()}),
                (jobs, pci, {log.with_suffix(".post"): b"changed\n"}),
                (jobs, pci, {key: files[key] + b"Xid\n"})):
            try:
                check(log, digest, n, device, {**files, **changes}.__getitem__)
            except ValueError:
                negatives += 1
                continue
            raise AssertionError("incorrect range accepted")
    # The new captures must prove a private, aligned, non-overlapping SYS root.
    proof = (marker + "GCL_GR_TLB scope=sys issued=1 idle=1 image=0x00000000f2700000 "
             "context=0x00000000f2400000 root=0x00000000fa319000 "
             "flush=0x00000000fd7ee000 methods=0x00000000ff150000\n")
    log = Path.cwd() / "native44-r1-1031a.log"
    key = log.with_suffix(".kernel.log")
    valid = kernel.replace(marker + "GCL_SEQ_END ", proof + marker + "GCL_SEQ_END ")
    files = {log: service.encode(), key: valid.encode(), log.parent / "pre.log": b"ok\n",
             log.with_suffix(".post"): b"ok\n", log.parent / "memory.log": b"allocations_4608=0\n",
             log.with_suffix(".mem.log"): b"allocations_4608=0\n"}
    check(log, digest, 1031, pci, files.__getitem__)
    for bad in (kernel, kernel + proof, valid.replace(proof, proof * 2),
                valid.replace("idle=1 image=", "idle=0 image="),
                valid.replace("scope=sys", "scope=all"),
                valid.replace("f2400000", "f2400001"),
                valid.replace("fa319000", "f2500000"),
                valid.replace("00000000ff150000", "00007ffffffff000"),
                valid.replace(proof, proof.replace(pci, "0000:01:00.0"))):
        try:
            check(log, digest, 1031, pci, {**files, key: bad.encode()}.__getitem__)
        except ValueError:
            negatives += 1
            continue
        raise AssertionError("incorrect GR TLB evidence accepted")
    print(f"PASS synthetic GR range jobs=1,512,4096 tlb=1031 negative={negatives}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--module", type=Path)
    parser.add_argument("--jobs", type=int)
    parser.add_argument("--pci")
    parser.add_argument("log", nargs="?", type=Path)
    args = parser.parse_args()
    fields = (args.module, args.jobs, args.pci, args.log)
    if args.self_test:
        self_test()
        if all(v is None for v in fields):
            return
    if None in fields:
        parser.error("supply --module, --jobs, --pci and a service log")
    print(check(args.log, sha256(args.module.read_bytes()).hexdigest(), args.jobs, args.pci))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError) as exc:
        sys.exit(f"FAIL GR range: {exc}")
