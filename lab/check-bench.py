#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Verify GCL bench service/kernel log pairs and aggregate measured decimal GB/s.

python3 lab/check-bench.py --self-test --csv rates.csv forward.log reverse.log
Each file represents a complete run. Repeated runs contribute all seven timed
samples per operation and size. DUPLEX counts the sum of both directions.
"""
import argparse
from collections import defaultdict, deque
import csv
from pathlib import Path
import re
import runpy
from statistics import median

# Use the same PCI ownership, systemd, exit and kernel error checks as peer
# diagnostics, including the two narrowly matched Ubuntu noise exceptions.
direct = runpy.run_path(str(Path(__file__).with_name("check-direct.py")))
require = direct["require"]
BDF = direct["BDF"]
SHORT_WARM = "ec85f336daac93f3f70d508407f0a3157238f04377df76232294966cb3e0ae05"
SINGLE_WARM = "75b238fd39613fad60827cc172c83e6cac2ac7e45b57b988d0fed9df697fe2bc"
LOCAL_HELPER = "b24bb2bf7e1ce4fbf9e4b392097bdb346678774859ed4d132e57a87d5baef61c"
FIXED_PEER = "877ee0e5c4a6d8635fe45a1e882d39b0179f8bfd133250ee6083337602c656bd"
SIZES = (4096, 131072, 1048576, 8388608)
REQUIRED = {(op, size) for op in ("LOCAL", "PUSH", "PULL") for size in SIZES}
DUPLEX = ("DUPLEX", SIZES[-1])
SWEEPS = {4096: (512, 524288), 131072: (128, 1048576),
          1048576: (32, 4194304), 8388608: (8, 8388608)}
RATE = (rf"RATE op=(LOCAL|PUSH|PULL|DUPLEX) provider=({BDF}) bytes=(\d+) "
        r"reps=([1-9]\d*) sample=(\d+) ns=([1-9]\d*) tag=([0-9a-fA-F]{8}) "
        r"get=(\d+) gen=(\d+) width=(\d+) remote_gen=(\d+) remote_width=(\d+)")
FIELDS = ("initiator", "provider", "op", "bytes", "samples", "median_GBps",
          "min_GBps", "max_GBps")


def service(output):
    # The bench mode uses the exact peer result ABI. Reject peer captures
    # before adapting the mode name for the shared service validator.
    require("mode=peer" not in output, "expected bench service mode")
    return direct["service"](output.replace("mode=bench", "mode=peer"))


def gsp(trace, cards, pattern):
    remaining = set(cards)
    while remaining:
        require(trace.rows and trace.rows[0][1] in remaining,
                "missing or repeated GSP transition")
        card = trace.rows[0][1]
        trace.take(card, pattern)
        remaining.remove(card)


def read_rates(kernel, digest, cards):
    trace = direct["Trace"](kernel, digest)
    trace.rows = deque(row for row in trace.rows if row[2].startswith(
        ("gsp_running", "shutdown", "PREP", "RATE", "VERIFIED", "BENCH_DONE")))
    initiator, peer = cards
    gsp(trace, cards, r"gsp_running=1 riscv=1 init_done=1 ram=[1-9]\d*")
    groups = {}
    tags = defaultdict(set)
    links = set()
    paired = digest not in (SHORT_WARM, SINGLE_WARM)
    balanced = paired and digest not in (LOCAL_HELPER, FIXED_PEER)
    position, previous = 0, None
    while trace.rows and trace.rows[0][2].startswith(("PREP", "RATE")):
        warm = 2
        if digest != SHORT_WARM:
            prep = r"assist=([0123]) " if paired else ""
            if balanced:
                prep += r"helper_bytes=(\d+) "
            kind, length, rounds, duration, *helper = trace.take(
                initiator, r"PREP op=(LOCAL|PUSH|PULL|DUPLEX) bytes=(\d+) rounds=(\d+) ns=(\d+) "
                           rf"{prep}gen=\d+ width=\d+ remote_gen=\d+ remote_width=\d+")
            if paired:
                assist = 3 if balanced else (1 if digest == LOCAL_HELPER else 2)
                active = kind in ("PUSH", "PULL")
                require(helper[0] == str(assist if active else 0), "wrong helper queue state")
                if balanced:
                    n = int(length)
                    require(n in SWEEPS, "unknown probe size")
                    require(int(helper[1]) == (SWEEPS[n][0] * n if active else 0),
                            "unbalanced warmup traffic")
            warm = int(rounds)
            require(2 <= warm <= 4096 and int(duration) >= 500_000_000, "incomplete preconditioning")
        rates = []
        for sample in range(7):
            op, provider, size, reps, index, ns, tag, get, gen, width, rgen, rwidth = (
                trace.take(initiator, RATE))
            size, reps, ns = int(size), int(reps), int(ns)
            require(provider == (initiator if op == "LOCAL" else peer),
                    f"{op} invalid provider {provider}")
            require((op, size) in REQUIRED or (op, size) == DUPLEX,
                    f"invalid benchmark {op} {size}")
            require(int(index) == sample and reps < 2**32 and ns < 2**64,
                    f"{op} invalid sample, repetitions or duration")
            require(reps == SWEEPS[size][0], "invalid batch length")
            require(all(1 <= int(v) <= 6 for v in (gen, rgen)) and
                    all(int(v) in (1, 2, 4, 8, 12, 16, 32) for v in (width, rwidth)),
                    "invalid PCIe link")
            step = 1 if sample else warm + 1
            position = (position + step) % 1024
            require(int(get) == position, "unexpected GPFIFO index")
            if previous is not None:
                require(int(tag, 16) == previous + 2 * step, "unexpected completion sequence")
            previous = int(tag, 16)
            if sample == 0:
                if digest != SHORT_WARM:
                    require((kind, int(length)) == (op, size), "preconditioning mismatch")
                first = (op, size, reps)
                require((op, size) not in groups, f"duplicate series {op} {size}")
            require((op, size, reps) == first, f"series changed at sample {sample}")
            require(int(tag, 16) not in tags[op], f"reused {op} semaphore tag {tag}")
            tags[op].add(int(tag, 16))
            if op != "LOCAL":
                links.add(f"Gen{gen}x{width}/Gen{rgen}x{rwidth}")
            # One byte/ns equals one decimal GB/s. Warmup traffic is excluded.
            rates.append(size * reps * (2 if op == "DUPLEX" else 1) / ns)
        aux = 2 * (1048576 + 8192) if op in ("PUSH", "PULL") else 0
        extra = f"helper={aux} " if paired else ""
        checked, = trace.take(
            initiator, rf"VERIFIED op={op} provider={re.escape(provider)} bytes={size} "
                       rf"checked=(\d+) {extra}warm={warm} revoked={int(op != 'LOCAL')} rc=0")
        require(int(checked) == (4 if op == "DUPLEX" else 2) * (SWEEPS[size][1] + 8192), f"{op} insufficient readback")
        groups[op, size] = rates
    require((REQUIRED | {DUPLEX}) == groups.keys(), f"missing benchmarks {sorted(REQUIRED - groups.keys())}")
    trace.take(initiator, rf"BENCH_DONE provider={re.escape(peer)} verified=1 host_fallback=0 rc=0")
    gsp(trace, cards, "shutdown gsp_running=0")
    require(not trace.rows, "unexpected trailing bench records")
    return groups, sorted(links)


def self_test(output, kernel):
    """Damage in-memory copies of an accepted run and require each to fail."""
    digest, cards = service(output)
    count = 0

    def reject(check, damaged):
        nonlocal count
        try:
            check(damaged)
        except ValueError:
            count += 1
            return
        raise ValueError(f"self-test accepted mutation {count + 1}")

    def check(text):
        read_rates(text, digest, cards)

    reject(service, output.replace("owner=nvidia", "owner=none", 1))
    reject(service, output.replace("mode=bench", "mode=peer", 1))
    for event in ("gsp_running=1", "shutdown", "RATE", "VERIFIED", "BENCH_DONE"):
        row = next(s for s in kernel.splitlines() if f"GCL {event}" in s)
        reject(check, kernel.replace(row, "", 1))
        reject(check, kernel.replace(row, row + "\n" + row, 1))
    for error in ("WARNING: CPU", "AMD-Vi: IO_PAGE_FAULT", "NVRM: Xid", "GCL MAP rc=-5"):
        reject(check, kernel + "\n" + error)
    for event, field, value in (
        ("RATE", "sample", "7"), ("RATE", "ns", "0"), ("RATE", "reps", "0"),
        ("RATE", "get", "-1"), ("RATE", "gen", "?"), ("RATE", "provider", "bad"),
        ("VERIFIED", "checked", "0"), ("VERIFIED", "revoked", "-1"),
        ("BENCH_DONE", "verified", "0"), ("BENCH_DONE", "host_fallback", "1"),
    ):
        pattern = rf"(GCL {event} [^\n]*?\b{field}=)\S+"
        bad = re.sub(pattern, lambda m: m[1] + value, kernel, count=1)
        reject(check, bad)
    rows = [s for s in kernel.splitlines() if "GCL RATE " in s]
    tag = re.search(r"\btag=\w+", rows[0])[0]
    reject(check, kernel.replace(rows[1], re.sub(r"\btag=\w+", tag, rows[1]), 1))
    if digest != SHORT_WARM:
        reject(check, re.sub(r"rounds=\d+", "rounds=1", kernel, count=1))
        reject(check, re.sub(r"(GCL PREP .*? ns=)\d+", r"\g<1>1", kernel, count=1))
    if digest not in (SHORT_WARM, SINGLE_WARM):
        reject(check, re.sub(r"assist=[123]", "assist=0", kernel, count=1))
        reject(check, kernel.replace("helper=2113536", "helper=0", 1))
    if digest not in (SHORT_WARM, SINGLE_WARM, LOCAL_HELPER, FIXED_PEER):
        reject(check, re.sub(r"helper_bytes=[1-9]\d*", "helper_bytes=0", kernel, count=1))
    return count


def collect(paths, test):
    totals = defaultdict(list)
    routes = set()
    captures = set()
    reports = []
    mutations = 0
    for path in paths:
        try:
            require(path.suffix == ".log" and not path.name.endswith(".kernel.log"),
                    "expected a service .log")
            output = path.read_text(encoding="utf-8")
            kernel = path.with_suffix(".kernel.log").read_text(encoding="utf-8")
            digest, cards = service(output)
            groups, links = read_rates(kernel, digest, cards)
            require(kernel not in captures, "duplicate kernel capture")
            captures.add(kernel)
            routes.add((digest, cards, DUPLEX in groups))
            if test:
                mutations += self_test(output, kernel)
            initiator, peer = cards
            for (op, size), rates in groups.items():
                provider = initiator if op == "LOCAL" else peer
                totals[initiator, provider, op, size].extend(rates)
            largest = " ".join(f"{op}={median(rates):.6f}"
                               for (op, size), rates in sorted(groups.items()) if size == SIZES[-1])
            reports.append(f"{path.name} initiator={initiator} peer={peer} samples={7 * len(groups)} "
                           f"links={','.join(links)} median_8MiB_GBps {largest}")
        except (ValueError, OSError) as exc:
            raise ValueError(f"{path}: {exc}") from exc
    require(len({item[0] for item in routes}) == 1, "do not pool distinct module builds")
    for digest, cards, duplex in routes:
        require((digest, cards[::-1], duplex) in routes,
                f"missing reverse run for {cards} with matching build and DUPLEX coverage")
    rows = [(*key, len(values), f"{median(values):.6f}", f"{min(values):.6f}",
             f"{max(values):.6f}") for key, values in sorted(totals.items())]
    return reports, rows, mutations


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true", help="reject in-memory mutations")
    parser.add_argument("--csv", type=Path, help="write the aggregate GB/s table")
    parser.add_argument("logs", nargs="+", type=Path, help="bench service .log files")
    args = parser.parse_args()
    try:
        reports, rows, mutations = collect(args.logs, args.self_test)
        if args.csv:
            if args.csv.exists():
                for log in args.logs:
                    require(not args.csv.samefile(log) and not args.csv.samefile(log.with_suffix(".kernel.log")),
                            "CSV destination conflicts with an input log")
            with args.csv.open("w", newline="", encoding="utf-8") as stream:
                writer = csv.writer(stream)
                writer.writerow(FIELDS)
                writer.writerows(rows)
    except (OSError, ValueError) as exc:
        raise SystemExit(f"FAIL {exc}") from exc
    print(*reports, sep="\n")
    print(*FIELDS)
    for row in rows:
        print(*row)
    print(f"PASS bench runs={len(reports)} groups={len(rows)} samples={sum(row[4] for row in rows)} "
          f"rejected_mutations={mutations}")


if __name__ == "__main__":
    main()
