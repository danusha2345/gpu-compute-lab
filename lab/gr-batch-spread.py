#!/usr/bin/env python3
"""Offline spread across independent 519-job runs, using gr-batch-report inputs.

--runs takes service logs for GCL steps 44, 47 and 48 with sibling .kernel.log
files. --cuda takes complete gr-batch-cuda transcripts. --trials counts runs
per driver, device and depth. No pairing by filename or argument order.
"""
import argparse
from collections import defaultdict
from hashlib import sha256
from pathlib import Path
import runpy
from statistics import fmean, median, stdev
import sys

batch = runpy.run_path(str(Path(__file__).with_name("gr-batch-report.py")))
require = batch["require"]
N = batch["N"]


def spread(values):
    """One observation is the amortized cost of a job in a complete run."""
    avg = fmean(values)
    sigma = stdev(values) if len(values) > 1 else None
    variation = "NA NA" if sigma is None else f"{sigma:.2f} {100*sigma/avg:.2f}"
    return (f"{min(values):.2f} {median(values):.2f} {avg:.2f} {max(values):.2f} "
            f"{variation}")


def contrast(seven, eight):
    # Compare medians of separate groups. The observed ranges are descriptive.
    a, b = median(seven), median(eight)
    relation = "overlap"
    if len(seven) == 1:
        relation = "NA"
    elif max(eight) < min(seven):
        relation = "8_lower"
    elif max(seven) < min(eight):
        relation = "7_lower"
    return f"{a/b:.4f} {a-b:.2f} {relation}"


def report(gcl, cuda, trials):
    # Reuse the main report's fingerprint, sample count and profile checks.
    keys = batch["aggregate"](gcl, trials, "GCL").keys()
    require(keys == batch["aggregate"](cuda, trials, "CUDA").keys(),
            "GCL and CUDA device sets differ")
    devices = sorted({pci for pci, _ in keys})
    values = defaultdict(list)
    for name, samples, field in (("GCL", gcl, "elapsed"), ("CUDA", cuda, "elapsed"),
                                 ("GCL_full", gcl, "full")):
        for sample in samples:
            # Divide by actual jobs, including any short tail, exactly once.
            values[sample.pci, name, sample.depth].append(getattr(sample, field) / N)

    lines = [f"PASS batch spread devices={len(devices)} trials={trials} jobs/run={N}",
             "Each sample is host ns/job averaged over one run, including the first launch and tail.",
             "GCL (SYS) covers PUT through releases and GET. CUDA (VRAM) covers launches through sync.",
             "GCL_full covers the launch loop including checks. SD and CV use sample SD across runs.",
             "pci metric depth groups/run min median mean max sd cv_pct"]
    comparisons = ["Separate medians, no pairing. Ratio > 1 means lower cost at depth 8.",
                   "Ranges describe observed run means only. NA indicates one run.",
                   "pci metric median7/median8 median7-minus-median8_ns/job ranges"]
    for pci in devices:
        for name in ("GCL", "CUDA", "GCL_full"):
            for depth in sorted(batch["DEPTH"].values()):
                groups = (N + depth - 1) // depth
                stats = spread(values[pci, name, depth])
                lines.append(f"{pci} {name} {depth} {groups} {stats}")
            comparison = contrast(values[pci, name, 7], values[pci, name, 8])
            comparisons.append(f"{pci} {name} {comparison}")
    return "\n".join(lines + comparisons)


def compare(args):
    digest = sha256(args.module.read_bytes()).hexdigest()
    paths = args.runs + args.cuda
    require(len({p.resolve() for p in paths}) == len(paths), "duplicate input path")
    gcl, cuda = [], []
    for path in args.runs:
        require(path.suffix == ".log" and not path.name.endswith(".kernel.log"),
                f"expected service log {path}")
        try:
            gcl.append(batch["gcl_sample"](path.read_text(encoding="utf-8"),
                       path.with_suffix(".kernel.log").read_text(encoding="utf-8"), digest))
        except ValueError as exc:
            raise ValueError(f"{path}: {exc}") from exc
    for path in args.cuda:
        try:
            cuda.extend(batch["cuda_samples"](path.read_bytes().decode("ascii")))
        except ValueError as exc:
            raise ValueError(f"{path}: {exc}") from exc
    return report(gcl, cuda, args.trials)


def self_test():
    batch["self_test"]()
    pci = "0000:42:00.0"
    other = "0001:00:1f.7"
    costs = {1: (50, 500, 60), 7: (30, 20, 40), 8: (11, 12, 10)}
    gcl = [batch["Sample"](pci, depth, ns * N, 2 * ns * N, (ns,))
           for depth, series in costs.items() for ns in series]
    cuda = [sample._replace(elapsed=sample.elapsed * 3, full=0) for sample in gcl]
    result = report(gcl, cuda, 3)
    for expected in ("GCL 1 519 50.00 60.00 203.33 500.00",
                     "GCL 7 75 20.00 30.00 30.00 40.00 10.00 33.33",
                     "CUDA 8 65 30.00 33.00 33.00 36.00 3.00 9.09",
                     "GCL_full 8 65 20.00 22.00 22.00 24.00 2.00 9.09",
                     "GCL 2.7273 19.00 8_lower", "CUDA 2.7273 57.00 8_lower"):
        require(f"{pci} {expected}" in result, f"incorrect spread or comparison: {expected}")
    require(report(gcl[::-1], cuda[1:] + cuda[:1], 3) == result, "argument order mattered")
    require("NA NA" in report(gcl[::3], cuda[::3], 1), "invented single-run SD")
    require(contrast([5, 6], [6, 8]).endswith(" overlap"), "touching ranges")
    require(contrast([1, 2], [4, 5]).endswith(" 7_lower"), "reversed ranges")
    extra = [s._replace(pci=other) for s in gcl]
    more = [s._replace(pci=other) for s in cuda]
    require("devices=2" in report(gcl + extra, more + cuda, 3), "device grouping")
    for left, right, trials in ((gcl[:-1], cuda, 3), (gcl, cuda, 2), (gcl, more, 3),
                                (gcl[:-1] + gcl[-2:-1], cuda, 3),
                                (gcl, cuda[:-1] + cuda[-2:-1], 3)):
        try:
            report(left, right, trials)
        except ValueError:
            continue
        raise AssertionError("invalid run set accepted")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--module", type=Path)
    parser.add_argument("--runs", nargs="+", type=Path)
    parser.add_argument("--cuda", nargs="+", type=Path)
    parser.add_argument("--trials", default=3, type=int)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")
    if args.self_test:
        self_test()
        if not (args.module or args.runs or args.cuda):
            print("PASS synthetic batch spread checks")
            return
    if not (args.module and args.runs and args.cuda):
        parser.error("supply --module, --runs and --cuda together")
    print(compare(args))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(f"FAIL batch spread: {error}")
