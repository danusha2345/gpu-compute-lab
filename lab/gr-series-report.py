#!/usr/bin/env python3
"""Compare step 53 against CUDA logs checked by gr-series-cuda --replay."""
import argparse
import hashlib
from pathlib import Path
import re
import runpy

backup = runpy.run_path(str(Path(__file__).with_name("gr-backup-check.py")))
stage = backup["STAGE"]
require = stage["require"]


def report(module, directory, trials, devices):
    require(trials > 0 and devices and len(set(devices)) == len(devices), "invalid run matrix")
    digest = hashlib.sha256(module.read_bytes()).hexdigest()
    logs = sorted(p.with_suffix(".log") for p in directory.glob("native38-series*.post"))
    rows = backup["check_series"](logs, digest)
    pre = (directory / "pre.log").read_bytes()
    require(pre and pre == (directory / "post.log").read_bytes(), "state drift")
    samples = {pci: [] for pci in devices}
    controls = {pci: [] for pci in devices}
    for path, pci, step, size in rows:
        require(pci in samples and step == 53 and size == 18448384, "unexpected GCL profile")
        f = directory / path
        require(f.with_suffix(".post").read_bytes() == pre, "device state drift")
        require(f.read_text().startswith(f"Running as unit: gcl-{f.stem}.service\n"), "unit mismatch")
        kernel = f.with_suffix(".kernel.log").read_text()
        require(not re.search(r"Xid|AMD-Vi|IO_PAGE_FAULT|IOMMU|BUG:|AER:|WARNING:|GCL_STAGE_QUARANTINE", kernel), "kernel fault")
        require(kernel.count("GCL_STAGE_RELEASE pages=9495 freed=9495") == 2, "stage release")
        require(kernel.count("normal_unload=1 after=00000000") == 1, "WPR release")
        prefix = f"gcl_pci {pci}: "
        events = [line.partition(prefix)[2] for line in kernel.splitlines() if prefix in line]
        run = stage["one"](events, "GCL_GR_RUN ", "")
        series = stage["one"](events, "GCL_GR_SERIES ", "")
        samples[pci].append((int(stage["field"](run, "elapsed_ns", "[0-9]+")),
                             int(stage["field"](series, "total_ns", "[0-9]+"))))
    for i in range(1, trials + 1):
        lines = (directory / f"cuda-{i}.log").read_text().splitlines()
        require(len(lines) == 2 * len(devices), "wrong CUDA sample count")
        for j, pci in enumerate(devices):
            match = re.fullmatch(
                f"CUDA_GR_SERIES pci={re.escape(pci)} jobs=519 cycle=3,0,2 n=129 words=66951 "
                r"first_tag=9c310086 last_tag=9c31028c prechecked=19132416 checked=19132416 "
                r"dst_crc32=2221315e elapsed_ns=([1-9][0-9]*) rc=0", lines[2*j])
            require(match and lines[2*j+1] == f"PASS CUDA_GR_SERIES pci={pci} launches=519 cleanup=ok",
                    "wrong CUDA result")
            ns = int(match[1])
            require(ns >= 519 and ns not in controls[pci], "ambiguous CUDA timing")
            controls[pci].append(ns)
    print("pci trials jobs GCL_us/job CUDA_us/job GCL_full_us/job GCL/CUDA")
    for pci in devices:
        require(len(samples[pci]) == trials, "incomplete GCL series")
        jobs = trials * 519
        gcl, full = (sum(x) for x in zip(*samples[pci]))
        cuda = sum(controls[pci])
        print(f"{pci} {trials} {jobs} {gcl/jobs/1000:.3f} {cuda/jobs/1000:.3f} "
              f"{full/jobs/1000:.3f} {gcl/cuda:.3f}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--module", type=Path, required=True)
    parser.add_argument("--dir", type=Path, required=True)
    parser.add_argument("--trials", type=int, required=True)
    parser.add_argument("pci", nargs="+")
    args = parser.parse_args()
    report(args.module, args.dir, args.trials, args.pci)
