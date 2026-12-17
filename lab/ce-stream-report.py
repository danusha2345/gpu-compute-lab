#!/usr/bin/env python3
"""Summarize verified CE streams from steps 18..29, grouped by GPU and step.

Supply --module gcl_pci.ko and service logs. Each NAME.log is paired with
NAME.kernel.log. Add --cuda control-cuda.log for a matched comparison.
Use --cuda with --scaling for the change from step 20 to steps 23 and 24.
Use --cuda with --placement to compare steps 27 and 29 per GPU.
To create that log, use --measure-cuda path/to/ce-cuda as an ordinary
user and redirect stdout. This mode runs one fresh process per log.
Use --self-test alone for offline synthetic checks.
"""
import argparse
from collections import defaultdict
from decimal import Decimal
import hashlib
import os
from pathlib import Path
import re
import runpy
from statistics import median
import subprocess
import sys
from typing import NamedTuple

stage = runpy.run_path(str(Path(__file__).with_name("check-stage.py")))
require = stage["require"]
CUDA = re.compile(
    rf"CUDA_CE pci=({stage['BDF']}) step=(1[89]|2[0-9]) trial=([1-9][0-9]{{0,9}}) "
    r"jobs=([1-9][0-9]{0,3}) payload=([1-9][0-9]{0,7}) checked=([1-9][0-9]{0,7}) "
    r"(?:depth=([23478]) groups=([1-9][0-9]{0,2}) )?readback=([1-9][0-9]{0,5}) "
    r"wait_ns=([1-9][0-9]{0,9}) elapsed_ns=([1-9][0-9]{0,9}) rc=0")


class Run(NamedTuple):
    jobs: int
    payload: int
    checked: int
    depth: int
    groups: int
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
    require(18 <= step <= 29, "expected engine step 18..29")
    line, = (s.strip() for s in kernel.splitlines() if ": GCL_CE_STREAM " in s)
    prefix, _, body = line.partition(": GCL_CE_STREAM ")
    bdf = prefix.rsplit("gcl_pci ", 1)[1]
    fields = dict(token.split("=", 1) for token in body.split())
    require("wait_ns" in fields, "missing GCL wait_ns")
    if step >= 21:
        batch, = (s.partition(": GCL_CE_BATCH ")[2] for s in kernel.splitlines()
                  if ": GCL_CE_BATCH " in s)
        fields.update(token.split("=", 1) for token in batch.split())
    else:
        fields.update(depth="1", groups=fields["jobs"])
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
        require((key, event) not in seen, f"duplicate CE stream capture: {event}")
        seen.add((key, event))
        groups[key].append(values)
    return groups


def cuda_record(line, i, gcl):
    match = CUDA.fullmatch(line)
    require(match, f"invalid CUDA record at line {i}")
    bdf, step, trial, jobs, payload, checked, depth, groups, readback, wait, elapsed = match.groups()
    key = bdf, int(step)
    require(key in gcl, f"unexpected CUDA group {key}")
    require((depth is not None) == (int(step) >= 21), f"CUDA batch format mismatch at line {i}")
    run = Run(*map(int, (jobs, payload, checked, depth or 1, groups or jobs, wait, elapsed)))
    # check-stage validates the full GCL_CE_SPAN record for wide profiles.
    # CUDA has the same logical lane size, independent of GCL page order.
    width = stage["STREAMS"][key[1]].width
    require(run[:5] == gcl[key][0][:5] and int(readback) == run.depth * width * 4096,
            f"CUDA payload or batch profile mismatch at line {i}")
    require(run.wait_ns <= run.elapsed_ns <= 5_000_000_000,
            f"invalid CUDA timer interval at line {i}")
    return key, int(trial), run


def cuda_groups(text, gcl):
    # Match the profile of the already verified GCL run. Trial numbers
    # identify runs within one (BDF, step), independent of file order.
    trials = {key: {} for key in gcl}
    for i, line in enumerate(text.splitlines(), 1):
        key, number, run = cuda_record(line, i, gcl)
        require(number <= len(gcl[key]) and number not in trials[key],
                f"duplicate or out-of-range CUDA trial {number} for {key}")
        trials[key][number] = run
    for key, runs in trials.items():
        require(len(runs) == len(gcl[key]), f"missing CUDA trial for {key}")
    return {key: list(runs.values()) for key, runs in trials.items()}


def measure_cuda(binary, records, gcl):
    # Check a caller-supplied pin against every device before starting
    # the first job. Match src/identity.rs's four- or eight-digit domain.
    base_env = os.environ.copy()
    pin = base_env.get("GCL_REQUIRE_PCI")
    if pin is not None:
        for bdf, _ in gcl:
            require(pin.lower() in (bdf, "0000" + bdf), f"GCL_REQUIRE_PCI conflicts with {bdf}")
    trials = defaultdict(int)
    lines = []
    for i, (_, key, _) in enumerate(records, 1):
        bdf, step = key
        trials[key] += 1
        trial = trials[key]
        env = base_env.copy()
        env.setdefault("GCL_REQUIRE_PCI", bdf)
        name = f"CUDA {bdf} step={step} trial={trial}"
        try:
            proc = subprocess.run([str(binary), bdf, str(step), str(trial)], env=env,
                                  stdin=subprocess.DEVNULL, capture_output=True, timeout=30)
        except subprocess.TimeoutExpired as exc:
            raise ValueError(f"{name} timed out after 30s") from exc
        require(proc.returncode == 0 and not proc.stderr,
                f"{name} exit={proc.returncode} stderr={proc.stderr[:256]!r}")
        line = proc.stdout.decode("ascii").removesuffix("\n").removesuffix("\r")
        observed, number, _ = cuda_record(line, i, gcl)
        require((observed, number) == (key, trial), f"{name} returned a different trial or GPU")
        lines.append(line)
    # Publish only a complete series. A late failure leaves stdout empty.
    return lines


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


def factor(before, after):
    ratio = before / after
    return f"{ratio:.6f}" if ratio >= Decimal("0.000001") else f"{ratio:.6e}"


def comparison(gcl, cuda):
    rows = []
    for key, runs in sorted(gcl.items()):
        for timer in ("wait_ns", "elapsed_ns"):
            a = timing(runs, timer)
            b = timing(cuda[key], timer)
            rows.append((*key, len(runs), timer[:-3], f"{a.median_us:.6f}",
                         f"{b.median_us:.6f}", factor(a.median_us, b.median_us),
                         f"{a.mbps:.6f}", f"{b.mbps:.6f}"))
    return rows


def scaling(gcl, cuda):
    # Each driver is compared to its own single-job synchronization
    # baseline. Divide unrounded medians, never individual trial ratios.
    rows = []
    for bdf in sorted({addr for addr, _ in gcl}):
        baseline = (bdf, 20)
        require(baseline in gcl, f"{bdf} missing baseline step 20")
        n = len(gcl[baseline])
        base = gcl[baseline][0]
        for step in (23, 24):
            key = bdf, step
            require(key in gcl, f"{bdf} missing batch step {step}")
            require(len(gcl[key]) == n, f"{bdf} steps 20 and {step} have different run counts")
            batch = gcl[key][0]
            require(base[:3] == batch[:3], f"{bdf} steps 20 and {step} have different workloads")
            for timer in ("wait_ns", "elapsed_ns"):
                times = []
                for driver in (gcl, cuda):
                    before = timing(driver[baseline], timer).median_us
                    after = timing(driver[key], timer).median_us
                    times.extend((f"{before:.6f}", f"{after:.6f}", factor(before, after)))
                rows.append((bdf, f"20->{step}", n, base.jobs, f"{base.depth}->{batch.depth}",
                             f"{base.groups}->{batch.groups}", timer[:-3], *times))
    return rows


def placement(gcl, cuda):
    def per_job(runs, window):
        # Subtract within each run. Subtracting two medians can give a
        # different result, especially when submission times vary.
        return median(Decimal(window(run)) / (run.jobs * 1000) for run in runs)

    windows = (("wait", lambda r: r.wait_ns),
               ("other", lambda r: r.elapsed_ns - r.wait_ns),
               ("elapsed", lambda r: r.elapsed_ns))
    rows = []
    for bdf in sorted({addr for addr, _ in gcl}):
        a, b = (bdf, 27), (bdf, 29)
        require(a in gcl and b in gcl, f"{bdf} requires both steps 27 and 29")
        n = len(gcl[a])
        require(n == len(gcl[b]), f"{bdf} steps 27 and 29 have different run counts")
        require(gcl[a][0][:5] == gcl[b][0][:5], f"{bdf} placement workload mismatch")
        for label, window in windows:
            values = []
            for driver in (gcl, cuda):
                base = per_job(driver[a], window)
                step29 = per_job(driver[b], window)
                ratio = factor(step29, base) if base else "n/a"
                values.extend((f"{base:.6f}", f"{step29:.6f}", ratio))
            rows.append((bdf, n, label, *values))
    return rows


def test_measurement(records, lines):
    from unittest.mock import patch

    def result(line, rc=0, stderr=b""):
        return subprocess.CompletedProcess([], rc, (line + "\n").encode("ascii"), stderr)

    def reject(inputs, stub):
        try:
            measure_cuda("stub", inputs, group(inputs))
        except ValueError:
            return
        raise ValueError(f"invalid measurement accepted after {stub.call_count} calls")

    # Interleave two cards and three steps. Only the last row is trial 2.
    ordered = [lines[i] for i in (4, 3, 0, 2, 1)]
    with patch.dict(os.environ, {"KEEP": "yes"}, clear=True), patch.object(subprocess, "run") as stub:
        stub.side_effect = [result(line) for line in ordered]
        measured = measure_cuda("stub", records, group(records))
        require(measured == ordered and stub.call_count == len(records), "wrong CUDA process order")
        for call, line in zip(stub.call_args_list, ordered):
            fields = dict(token.split("=") for token in line.split()[1:])
            require(call.args[0] == ["stub", fields["pci"], fields["step"], fields["trial"]]
                    and call.kwargs["env"] == {"KEEP": "yes", "GCL_REQUIRE_PCI": fields["pci"]}
                    and not call.kwargs.get("shell") and call.kwargs["timeout"] == 30,
                    "wrong CUDA arguments, pin or timeout")
        pin = "00000000:43:00.0"
        os.environ["GCL_REQUIRE_PCI"] = pin
        stub.reset_mock()
        reject(records, stub)
        require(not stub.called, "late pin conflict touched a device")
        stub.side_effect = [result(ordered[0])]
        measure_cuda("stub", records[:1], group(records[:1]))
        require(stub.call_args.kwargs["env"]["GCL_REQUIRE_PCI"] == pin, "caller pin changed")
        del os.environ["GCL_REQUIRE_PCI"]
        row = ordered[0]
        for bad in (result(row, 1), result(row, stderr=b"warning"), result(row + "\n" + row),
                    result(row.replace("trial=1", "trial=2")), result(ordered[1]),
                    result(row.replace("payload=8192", "payload=8191")),
                    subprocess.TimeoutExpired("stub", 30)):
            stub.reset_mock()
            stub.side_effect = [bad]
            reject(records, stub)
            require(stub.call_count == 1, "continued after bad CUDA output")


def test_scaling():
    a, b = "0000:42:00.0", "0000:43:00.0"

    def series(base, eight, seven):
        data = {}
        for pci in (b, a):
            for step, depth, times in [(20, 1, base), (23, 8, eight), (24, 7, seven)]:
                # Different outliers in different series distinguish a ratio
                # of medians from an average or a ratio paired by trial ID.
                data[pci, step] = [
                    Run(1040, 1330225, 4259840, depth, (1040 + depth - 1) // depth,
                        wait * 1040000, full * 1040000)
                    for wait, full in times]
        data[a, 18] = [Run(2, 8192, 8192, 1, 2, 1000, 2000)]
        return data

    gcl = series([(4, 10), (8, 12), (40, 50)], [(2, 6), (17, 30), (1, 4)],
                 [(5, 13), (4, 8), (2, 3)])
    cuda = series([(2, 3), (3, 10), (8, 12)], [(1, 8), (3, 5), (2, 4)],
                  [(1, 2), (3, 6), (1, 4)])
    result = scaling(gcl, cuda)
    require(len(result) == 8 and result[4][0] == b and
            result[0] == (a, "20->23", 3, 1040, "1->8", "1040->130", "wait",
                          "8.000000", "2.000000", "4.000000", "3.000000", "2.000000", "1.500000")
            and result[1][6:] == ("elapsed", "12.000000", "6.000000", "2.000000",
                                   "10.000000", "5.000000", "2.000000")
            and result[2][1:7] == ("20->24", 3, 1040, "1->7", "1040->149", "wait")
            and result[3][9::3] == ("1.500000", "2.500000"), "incorrect batch scaling")
    for step in (20, 23, 24):
        key = b, step
        for reduced in ([], gcl[key][:2]):
            bad = gcl.copy()
            if reduced:
                bad[key] = reduced
            else:
                del bad[key]
            try:
                scaling(bad, bad)
            except ValueError:
                continue
            raise ValueError(f"incomplete scaling series accepted for {key}")


def test_placement():
    a, b = "0000:42:00.0", "0000:43:00.0"

    def series(*pairs):
        return [Run(128, 8388608, 8388608, 4, 32, w * 128000, e * 128000) for w, e in pairs]

    gcl = {(b, 27): series((1, 1)), (b, 29): series((1, 2)),
           (a, 27): series((2, 10), (4, 7), (9, 12)),
           (a, 29): series((4, 10), (3, 9), (8, 20)),
           (a, 18): [Run(2, 8192, 8192, 1, 2, 1000, 2000)]}
    cuda = dict(gcl)
    cuda[a, 27] = series((1, 3), (2, 8), (3, 6))
    cuda[a, 29] = series((1, 2), (1, 4), (1, 5))
    rows = placement(gcl, cuda)
    require(len(rows) == 6 and rows[0] == (a, 3, "wait", "4.000000", "4.000000", "1.000000",
                                           "2.000000", "1.000000", "0.500000")
            and rows[1] == (a, 3, "other", "3.000000", "6.000000", "2.000000",
                            "3.000000", "3.000000", "1.000000")
            and rows[2] == (a, 3, "elapsed", "10.000000", "10.000000", "1.000000",
                            "6.000000", "4.000000", "0.666667")
            and rows[4][:3] == (b, 1, "other") and rows[4][5::3] == ("n/a", "n/a"),
            "wrong placement medians, ratio or zero-time handling")
    for step in (27, 29):
        for missing in (True, False):
            bad = dict(gcl)
            if missing:
                del bad[b, step]
            else:
                bad[a, step] = bad[a, step][:2]
            try:
                placement(bad, bad)
            except ValueError:
                continue
            raise ValueError(f"incomplete placement series accepted for step {step}")


def self_test():
    test_scaling()
    test_placement()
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
    test_measurement(records, lines)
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

    for step, jobs, payload, depth, groups, width in [
            (21, 2, 8192, 2, 1, 1), (22, 16, 20465, 8, 2, 1),
            (23, 1040, 1330225, 8, 130, 1), (24, 1040, 1330225, 7, 149, 1),
            (25, 2, 8194, 2, 1, 2), (26, 16, 24565, 4, 4, 2),
            (27, 128, 8388608, 4, 32, 16), (28, 1040, 21632000, 3, 347, 16),
            (29, 128, 8388608, 4, 32, 16)]:
        batched = group([stream(*sample(step, jobs * 2000, step))])
        layout = f"depth={depth} groups={groups} "
        checked = jobs * width * 4096
        readback = depth * width * 4096
        control = (f"CUDA_CE pci=0000:42:00.0 step={step} trial=1 jobs={jobs} payload={payload} "
                   f"checked={checked} {layout}readback={readback} "
                   f"wait_ns={jobs * 1000} elapsed_ns={jobs * 2000} rc=0")
        controls = cuda_groups(control, batched)
        require(controls == batched and comparison(batched, controls)[0][4] == "1.000000",
                "batched rates must use the number of jobs")
        for bad in (control.replace(layout, ""), control.replace(f"depth={depth}", "depth=1"),
                    control.replace(f"groups={groups}", f"groups={groups + 1}"),
                    control.replace(f"checked={checked}", f"checked={checked - 4096}"),
                    control.replace(f"readback={readback}", f"readback={readback - 4096}")):
            try:
                cuda_groups(bad, batched)
            except ValueError:
                continue
            raise ValueError("invalid batch layout accepted")


def print_table(header, rows):
    table = [header.split(), *(list(map(str, row)) for row in rows)]
    widths = [max(map(len, col)) for col in zip(*table)]
    for row in table:
        print("  ".join(cell.rjust(width) for cell, width in zip(row, widths)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--module", type=Path)
    controls = parser.add_mutually_exclusive_group()
    controls.add_argument("--cuda", type=Path, help="matched CUDA_CE control log")
    controls.add_argument("--measure-cuda", type=Path, metavar="BINARY",
                          help="run compiled lab/ce-cuda.rs and emit only CUDA_CE lines")
    views = parser.add_mutually_exclusive_group()
    views.add_argument("--scaling", action="store_true",
                       help="compare step 20 with steps 23 and 24 for each GPU, requires --cuda")
    views.add_argument("--placement", action="store_true",
                       help="compare steps 27 and 29 for each GPU, requires --cuda")
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("logs", nargs="*", type=Path)
    args = parser.parse_args()
    if args.scaling and not args.cuda:
        parser.error("--scaling requires --cuda")
    if args.placement and not args.cuda:
        parser.error("--placement requires --cuda")
    if bool(args.module) != bool(args.logs) or (
            not args.logs and (args.cuda or args.measure_cuda or not args.self_test)):
        parser.error("supply --module and service logs, or --self-test")
    if args.self_test:
        self_test()
        if not args.measure_cuda:
            print("PASS synthetic CE stream report checks")
    if args.logs:
        digest = hashlib.sha256(args.module.read_bytes()).hexdigest()
        records = list(collect(args.logs, digest))
        groups = group(records)
        if args.measure_cuda:
            require(not hasattr(os, "geteuid") or os.geteuid() != 0,
                    "--measure-cuda requires an ordinary user")
            binary = args.measure_cuda.resolve(strict=True)
            require(binary.is_file() and os.access(binary, os.X_OK), f"not executable: {binary}")
            print("\n".join(measure_cuda(binary, records, groups)))
            return
        if args.cuda:
            cuda = cuda_groups(args.cuda.read_text(encoding="utf-8"), groups)
        if args.placement:
            rows = placement(groups, cuda)
            print(f"sha256={digest} runs={len(args.logs)}")
            print_table("bdf runs/step window GCL27_us/job GCL29_us/job GCL_29/27 "
                        "CUDA27_us/job CUDA29_us/job CUDA_29/27", rows)
            print("GCL changes backing-page placement from regular (27) to striped (29).")
            print("CUDA repeats identical commands. Only GCL controls physical page placement.")
            print("Median amortized us/job. Wait covers submissions through synchronization.")
            print("Other = elapsed - wait per run. Elapsed spans first submission through final check.")
            print("29/27 below 1 means less time in step 29. A zero baseline yields n/a.")
            return
        if args.scaling:
            rows = scaling(groups, cuda)
            header = ("bdf steps runs jobs/run depth groups/run window "
                      "GCL_base_us/job GCL_new_us/job GCL_x CUDA_base_us/job CUDA_new_us/job CUDA_x")
        elif args.cuda:
            rows = comparison(groups, cuda)
            header = ("bdf step runs window GCL_us/job CUDA_us/job time_GCL/CUDA "
                      "GCL_MB/s CUDA_MB/s")
        else:
            rows = summary(groups)
            header = ("bdf step runs jobs payload_bytes elapsed_ns median_us/job min_us/job "
                      "max_us/job payload_MB/s both_legs_MB/s wait_ns wait_us/job wait_MB/s")
        batched = any(step >= 21 for _, step in groups)
        wide = any(step >= 25 for _, step in groups) and not args.scaling
        if batched and not args.scaling:
            extra = "pages/lane GCL_striped " if wide else ""
            header = header.replace("step runs", f"step depth groups/run {extra}runs")
            layout = {}
            for key, runs in groups.items():
                profile = stage["STREAMS"][key[1]]
                span = (profile.width, profile.striped) if wide else ()
                layout[key] = (runs[0].depth, runs[0].groups, *span)
            rows = [(*row[:2], *layout[row[:2]], *row[2:]) for row in rows]
        print(f"sha256={digest} runs={len(args.logs)}")
        print_table(header, rows)
        if args.scaling:
            print("Speedup = median step 20 time / median batch time for each driver and window.")
            print("Values above 1 mean lower amortized time per job. Runs are counted per step.")
        elif args.cuda:
            metric = "amortized time per job" if batched else "latency"
            print(f"Time GCL/CUDA below 1 means lower GCL {metric}. Rates use each row's window.")
        else:
            print("both_legs_MB/s counts payload twice over elapsed time.")
        if wide:
            print("Each lane has 4 KiB pages. GCL_striped describes GCL backing-page order only.")
            if args.cuda:
                print("Steps 27 and 29 use identical contiguous CUDA buffers and transfer sizes.")
        if batched:
            print("Median of per-run us/job. Wait sums each group's submissions through one synchronization.")
        else:
            print("Median of per-run us/job. Wait sums submission through synchronization per job.")
        print("Elapsed covers first submission through final check, including CPU work and barriers.")
        rate = "" if args.scaling else "Decimal MB/s = total payload / total time. "
        print(rate + "SYS -> VRAM -> SYS only. P2P and raw VRAM bandwidth are outside this test.")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError) as error:
        sys.exit(f"FAIL CE stream report: {error}")
