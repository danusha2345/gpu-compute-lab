#!/usr/bin/env python3
"""Summarize verified CE streams from steps 18..20, grouped by GPU and step.

Supply --module gcl_pci.ko and service logs. Each NAME.log is paired with
NAME.kernel.log. Add --cuda control-cuda.log for a matched comparison.
Use --self-test alone for offline synthetic checks.
"""
import argparse
from collections import defaultdict
from decimal import Decimal
import hashlib
from pathlib import Path
import re
import runpy
from statistics import median
import sys
from typing import NamedTuple

stage = runpy.run_path(str(Path(__file__).with_name("check-stage.py")))
require = stage["require"]
CUDA = re.compile(
    rf"CUDA_CE pci=({stage['BDF']}) step=(18|19|20) trial=([1-9][0-9]{{0,9}}) "
    r"jobs=([1-9][0-9]{0,3}) payload=([1-9][0-9]{0,6}) checked=([1-9][0-9]{0,6}) "
    r"readback=4096 wait_ns=([1-9][0-9]{0,9}) elapsed_ns=([1-9][0-9]{0,9}) rc=0")


class Run(NamedTuple):
    jobs: int
    payload: int
    checked: int
    wait_ns: int
    elapsed_ns: int


class Timing(NamedTuple):
    total_ns: int
    median_us: Decimal
    min_us: Decimal
    max_us: Decimal
    mbps: Decimal


def stream(service, kernel, digest):
    # check-stage validates the module, lifecycle, BDF, event order and
    # exact stream profile. Read the same in-memory snapshot it accepted.
    *_, step = stage["validate"](service, kernel, digest)
    require(step in (18, 19, 20), "expected engine step 18, 19 or 20")
    line, = (s.strip() for s in kernel.splitlines() if ": GCL_CE_STREAM " in s)
    prefix, _, body = line.partition(": GCL_CE_STREAM ")
    bdf = prefix.rsplit("gcl_pci ", 1)[1]
    fields = dict(token.split("=", 1) for token in body.split())
    require("wait_ns" in fields, "missing GCL wait_ns")
    values = Run(*(int(fields[k]) for k in Run._fields))
    # Preserve the journal timestamp so equal timings in separate runs
    # remain distinct. A copied capture with extra unrelated lines is a
    # duplicate. Without timestamps reject indistinguishable records.
    return line, (bdf, step), values


def collect(paths, digest):
    seen = set()
    for path in paths:
        try:
            require(path.suffix == ".log" and not path.name.endswith(".kernel.log"),
                    "expected a service .log")
            resolved = path.resolve()
            require(resolved not in seen, "duplicate service path")
            seen.add(resolved)
            service = path.read_text(encoding="utf-8")
            kernel = path.with_suffix(".kernel.log").read_text(encoding="utf-8")
            yield stream(service, kernel, digest)
        except (ValueError, OSError) as exc:
            raise ValueError(f"{path}: {exc}") from exc


def group(records):
    groups = defaultdict(list)
    seen = set()
    for event, key, values in records:
        require(event not in seen, f"duplicate CE stream capture: {event}")
        seen.add(event)
        groups[key].append(values)
    return groups


def cuda_groups(text, gcl):
    # Match the profile of the already verified GCL run. Trial numbers
    # identify runs within one (BDF, step), independent of file order.
    trials = {key: {} for key in gcl}
    for i, line in enumerate(text.splitlines(), 1):
        match = CUDA.fullmatch(line)
        require(match, f"invalid CUDA record at line {i}")
        bdf, step, trial, *fields = match.groups()
        key = bdf, int(step)
        number = int(trial)
        require(key in gcl, f"unexpected CUDA group {key}")
        require(number <= len(gcl[key]) and number not in trials[key],
                f"duplicate or out-of-range CUDA trial {trial} for {key}")
        run = Run(*map(int, fields))
        require(run[:3] == gcl[key][0][:3], f"CUDA payload profile mismatch at line {i}")
        require(run.wait_ns <= run.elapsed_ns <= 5_000_000_000,
                f"invalid CUDA timer interval at line {i}")
        trials[key][number] = run
    for key, runs in trials.items():
        require(len(runs) == len(gcl[key]), f"missing CUDA trial for {key}")
    return {key: list(runs.values()) for key, runs in trials.items()}


def timing(runs, timer):
    ns = [getattr(run, timer) for run in runs]
    us = [Decimal(t) / (run.jobs * 1000) for t, run in zip(ns, runs)]
    # 1 byte/ns = 1000 decimal MB/s. Pool payload and time, excluding
    # validation bytes and the separate final readback.
    total = sum(ns)
    rate = Decimal(sum(run.payload for run in runs) * 1000) / total
    return Timing(total, median(us), min(us), max(us), rate)


def summary(groups):
    rows = []
    for (bdf, step), runs in sorted(groups.items()):
        jobs = sum(run.jobs for run in runs)
        payload = sum(run.payload for run in runs)
        full = timing(runs, "elapsed_ns")
        wait = timing(runs, "wait_ns")
        rows.append((bdf, step, len(runs), jobs, payload, full.total_ns,
                     *(f"{v:.6f}" for v in (full.median_us, full.min_us, full.max_us,
                                             full.mbps, 2 * full.mbps)),
                     wait.total_ns, f"{wait.median_us:.6f}", f"{wait.mbps:.6f}"))
    return rows


def comparison(gcl, cuda):
    rows = []
    for key, runs in sorted(gcl.items()):
        for timer in ("wait_ns", "elapsed_ns"):
            a = timing(runs, timer)
            b = timing(cuda[key], timer)
            ratio = a.median_us / b.median_us
            factor = f"{ratio:.6f}" if ratio >= Decimal("0.000001") else f"{ratio:.6e}"
            rows.append((*key, len(runs), timer[:-3], f"{a.median_us:.6f}",
                         f"{b.median_us:.6f}", factor, f"{a.mbps:.6f}", f"{b.mbps:.6f}"))
    return rows


def self_test():
    fixture = runpy.run_path(str(Path(__file__).with_name("test-live-log.py")))["fixture"]

    def sample(step, ns, stamp):
        service, kernel, digest = fixture(step, 0)
        kernel = re.sub(r"wait_ns=\d+ elapsed_ns=\d+", f"wait_ns={ns//2} elapsed_ns={ns}", kernel)
        return service, kernel.replace("[ 1.0]", f"[ {stamp}.0]"), digest

    a = sample(18, 100000, 1)
    b = sample(18, 300000, 2)
    c = sample(19, 16000, 3)
    d = sample(20, 1040000, 4)
    other = tuple(s.replace("0000:42:00.0", "0000:43:00.0") for s in a)
    records = [stream(*args) for args in (other, d, b, c, a)]
    gcl = group(records)
    rows = summary(gcl)
    require(rows == summary(group(reversed(records))) and len(rows) == 4, "unstable groups")
    require(rows[0] == ("0000:42:00.0", 18, 2, 4, 16384, 400000, "100.000000",
                        "50.000000", "150.000000", "40.960000", "81.920000",
                        200000, "50.000000", "81.920000"),
            "wrong latency, units or weighting")
    require(rows[1][1:5] == (19, 1, 16, 20465) and rows[2][1:5] == (20, 1, 1040, 1330225)
            and rows[3][:3] == ("0000:43:00.0", 18, 1), "wrong stream grouping")
    same_time = stream(*sample(18, 100000, 5))
    require(summary(group(records + [same_time]))[0][6] == "50.000000", "wrong odd median")
    service, kernel, digest = a
    zero_time = kernel.replace("elapsed_ns=100000", "elapsed_ns=0")
    late = kernel.replace("wait_ns=50000", "wait_ns=100001")
    for bad in (a, (service, kernel + "\nextra line", digest), sample(17, 1, 1),
                (service, kernel, "0" * 64), (service, zero_time, digest),
                (service, late, digest)):
        try:
            group(records + [stream(*bad)])
        except ValueError:
            continue
        raise ValueError("invalid or duplicate capture accepted")

    lines = []
    for (bdf, step), runs in sorted(gcl.items()):
        for i, run in enumerate(runs, 1):
            lines.append(f"CUDA_CE pci={bdf} step={step} trial={i} jobs={run.jobs} "
                         f"payload={run.payload} checked={run.checked} readback=4096 "
                         f"wait_ns={10000*(i+1)} elapsed_ns=100000 rc=0")
    text = "\n".join(lines)
    table = comparison(gcl, cuda_groups(text, gcl))
    require(table == comparison(gcl, cuda_groups("\n".join(reversed(lines)), gcl)),
            "CUDA row order changed results")
    require(table[0][3:] == ("wait", "50.000000", "12.500000", "4.000000",
                             "81.920000", "327.680000") and
            table[1][3:] == ("elapsed", "100.000000", "50.000000", "2.000000",
                             "40.960000", "81.920000"), "incorrect CUDA comparison")
    changes = [("0000:42", "0000:41"), ("step=18", "step=19"), ("trial=2", "trial=1"),
               ("trial=1", "trial=0"), ("trial=2", "trial=3"), ("jobs=2", "jobs=1"),
               ("payload=8192", "payload=8191"), ("checked=8192", "checked=4096"),
               ("readback=4096", "readback=0"), ("wait_ns=20000", "wait_ns=0"),
               ("wait_ns=20000", "wait_ns=100001"), ("elapsed_ns=100000", "elapsed_ns=0"),
               ("elapsed_ns=100000", "elapsed_ns=5000000001"), ("rc=0", "rc=1")]
    invalid = ["", "\n".join(lines[1:]), text + "\n" + lines[0], text + "\nextra"]
    for bad in invalid + [text.replace(old, new, 1) for old, new in changes]:
        try:
            cuda_groups(bad, gcl)
        except ValueError:
            continue
        raise ValueError("invalid CUDA control accepted")


def print_table(header, rows):
    table = [header.split(), *(list(map(str, row)) for row in rows)]
    widths = [max(map(len, col)) for col in zip(*table)]
    for row in table:
        print("  ".join(cell.rjust(width) for cell, width in zip(row, widths)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--module", type=Path)
    parser.add_argument("--cuda", type=Path, help="matched CUDA_CE control log")
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("logs", nargs="*", type=Path)
    args = parser.parse_args()
    if bool(args.module) != bool(args.logs) or (not args.logs and (args.cuda or not args.self_test)):
        parser.error("supply --module and service logs, or --self-test")
    if args.self_test:
        self_test()
        print("PASS synthetic CE stream report checks")
    if args.logs:
        digest = hashlib.sha256(args.module.read_bytes()).hexdigest()
        groups = group(collect(args.logs, digest))
        if args.cuda:
            cuda = cuda_groups(args.cuda.read_text(encoding="utf-8"), groups)
            rows = comparison(groups, cuda)
            header = ("bdf step runs window GCL_us/job CUDA_us/job time_GCL/CUDA "
                      "GCL_MB/s CUDA_MB/s")
        else:
            rows = summary(groups)
            header = ("bdf step runs jobs payload_bytes elapsed_ns median_us/job min_us/job "
                      "max_us/job payload_MB/s both_legs_MB/s wait_ns wait_us/job wait_MB/s")
        print(f"sha256={digest} runs={len(args.logs)}")
        print_table(header, rows)
        if args.cuda:
            print("Time GCL/CUDA below 1 means lower GCL latency. Rates use each row's window.")
        else:
            print("both_legs_MB/s counts payload twice over elapsed time.")
        print("Median of per-run us/job. Wait sums submission through synchronization per job.")
        print("Elapsed covers first submission through final check, including CPU work and barriers.")
        print("Decimal MB/s = total payload / total time. SYS -> VRAM -> SYS only. "
              "P2P and raw VRAM bandwidth are outside this test.")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError) as error:
        sys.exit(f"FAIL CE stream report: {error}")
