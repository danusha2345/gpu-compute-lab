#!/usr/bin/env python3
"""Compare step 53 timings across complete native39 profiles, offline.

Supply --module gcl_pci.ko --dir DIR --trials N PCI [PCI ...] in a,b,... order.
Repeat --profile NAME to select a subset. By default check all profiles present.
Service, kernel, memory and restore snapshots must refer to the same run.
"""
import argparse
from hashlib import sha256
from itertools import combinations
from pathlib import Path
import re
import runpy
import sys

backup = runpy.run_path(str(Path(__file__).with_name("gr-backup-check.py")))
stage = backup["STAGE"]
require = stage["require"]
JOBS = 519
PROFILES = {"sys24": (0, 24), "sys80": (0, 80), "vram80": (1, 80)}
FAULT = re.compile(r"Xid|AMD-Vi|IO_PAGE_FAULT|IOMMU|BUG:|AER:|WARNING:|GCL_STAGE_QUARANTINE")
TIMING = re.compile(
    r"GCL_GR_TIMING vram=([01]) spin_us=(24|80) prepare_ns=([1-9][0-9]{0,9}) "
    r"submit_ns=([1-9][0-9]{0,9}) wait_ns=([1-9][0-9]{0,9}) check_ns=([1-9][0-9]{0,9}) "
    r"polls=([1-9][0-9]{0,19}) sleeps=(0|[1-9][0-9]{0,19}) rc=0")


def capture(service, kernel, digest, pci, profile):
    require(not FAULT.search(kernel), "kernel fault")
    # Keep the entire sequence intact for the stage and backup validators.
    owner, step, _, fingerprint = backup["check_run"](service, kernel, digest)
    require(owner == pci and step == 53, "unexpected device or stage")
    prefix = f"gcl_pci {pci}: "
    rows = [s.partition(prefix)[2] for s in kernel.splitlines() if prefix in s]
    run = stage["one"](rows, "GCL_GR_RUN ", "")
    series = stage["one"](rows, "GCL_GR_SERIES ", "")
    timing = stage["one"](rows, "GCL_GR_TIMING ", "")
    require(kernel.count("GCL_GR_TIMING") == 1 and rows.index(series) < rows.index(timing)
            < rows.index(stage["one"](rows, "GCL_ROOT_ACK ", "")), "timing order or owner")
    match = TIMING.fullmatch(timing)
    require(match, "malformed timing record")
    vram, spin, prepare, submit, wait, check, polls, sleeps = map(int, match.groups())
    require((vram, spin) == PROFILES[profile], "filename and timing profile disagree")
    elapsed = int(stage["field"](run, "elapsed_ns", "[0-9]+"))
    total = int(stage["field"](series, "total_ns", "[0-9]+"))
    remaining = total - prepare - submit - wait - check
    require(submit + wait == elapsed and remaining >= 0, "inconsistent phase totals")
    require(JOBS <= polls < 1 << 64 and sleeps <= polls, "inconsistent poll counts")
    return (prepare, submit, wait, check, remaining, elapsed, total, polls, sleeps), fingerprint


def suffix(index):
    label = ""
    while index:
        index, letter = divmod(index - 1, 26)
        label = chr(97 + letter) + label
    return label


def report(digest, names, read, devices, trials, profiles):
    require(devices and len(devices) == len(set(devices)) and trials > 0 and
            all(re.fullmatch(stage["BDF"], pci) for pci in devices), "invalid devices or trials")
    present = {p for p in PROFILES if any(s.startswith("native39-" + p) for s in names)}
    selected = profiles or [p for p in PROFILES if p in present]
    require(selected and len(selected) == len(set(selected)) and set(selected) <= present,
            "missing or repeated profile")
    baseline = read("pre.log")
    require(baseline and read("post.log") == baseline, "state drift")
    require(read("memory.log") == backup["EMPTY"], "nonempty final memory snapshot")
    seen, totals = set(), {}
    for profile in selected:
        prefix = "native39-" + profile
        stems = {f"{prefix}{i}{suffix(j)}": pci for i in range(1, trials + 1)
                 for j, pci in enumerate(devices, 1)}
        expected = {stem + ext for stem in stems for ext in (".log", ".kernel.log", ".post", ".mem.log")}
        actual = {name for name in names if name.startswith(prefix) and name.endswith((".log", ".post"))}
        require(actual == expected, f"{profile} missing={sorted(expected-actual)} extra={sorted(actual-expected)}")
        for stem, pci in stems.items():
            require(read(stem + ".post") == baseline, f"{stem} device state drift")
            require(read(stem + ".mem.log") == backup["EMPTY"], f"{stem} nonempty memory snapshot")
            service = read(stem + ".log").decode("utf-8")
            kernel = read(stem + ".kernel.log").decode("utf-8")
            unit = f"Running as unit: gcl-{stem}.service\n"
            require(service.startswith(unit) and service.count("Running as unit:") == 1,
                    f"{stem} service unit mismatch")
            try:
                sample, key = capture(service, kernel, digest, pci, profile)
            except ValueError as exc:
                raise ValueError(f"{stem}: {exc}") from exc
            require(key not in seen, f"{stem} duplicate GR capture")
            seen.add(key)
            values = totals.setdefault((pci, profile), [0] * len(sample))
            for i, value in enumerate(sample):
                values[i] += value

    jobs = JOBS * trials
    lines = [f"PASS GR timing devices={len(devices)} profiles={len(selected)} trials={trials} "
             f"jobs/run={JOBS} runs={len(seen)}",
             "Host ns/job across complete runs. Other is the unassigned part of the launch loop.",
             "pci profile prepare submit wait check other submit+wait total polls/job sleeps/job"]
    for pci in devices:
        for profile in selected:
            means = " ".join(f"{n/jobs:.3f}" for n in totals[pci, profile])
            lines.append(f"{pci} {profile} {means}")
    if len(selected) > 1:
        lines.append("pci A B submit+wait_A/B total_A/B (ratio > 1 means lower time for B)")
        for pci in devices:
            for a, b in combinations(selected, 2):
                left, right = totals[pci, a], totals[pci, b]
                lines.append(f"{pci} {a} {b} {left[5]/right[5]:.4f} {left[6]/right[6]:.4f}")
    return "\n".join(lines)


def self_test():
    fixture = runpy.run_path(str(Path(__file__).with_name("test-live-log.py")))["fixture"]
    service, kernel, digest = fixture(53, 0)
    old = "0000:42:00.0"
    owner = f"[ 1.0] gcl_pci {old}: "
    devices = [old, "0001:02:00.0"]
    files = {"pre.log": b"state\n", "post.log": b"state\n", "memory.log": backup["EMPTY"]}
    for index, (profile, (vram, spin)) in enumerate(PROFILES.items()):
        for trial in (1, 2):
            ns = 20_000 + 1000 * index + trial
            for j, pci in enumerate(devices, 1):
                stem = f"native39-{profile}{trial}{suffix(j)}"
                unit = f"Running as unit: gcl-{stem}.service\n"
                files[stem + ".log"] = (unit + service.replace(old, pci)).encode()
                files[stem + ".post"] = files["pre.log"]
                files[stem + ".mem.log"] = files["memory.log"]
                timing = (f"GCL_GR_TIMING vram={vram} spin_us={spin} prepare_ns={1000*JOBS} "
                          f"submit_ns={5000*JOBS} wait_ns={(ns-5000)*JOBS} check_ns={2000*JOBS} "
                          f"polls=1038 sleeps=0 rc=0")
                k = kernel.replace("elapsed_ns=519 ", f"elapsed_ns={ns*JOBS} ")
                k = k.replace("min_ns=1 max_ns=1 total_ns=2000000000",
                              f"min_ns={ns} max_ns={ns} total_ns={(ns+3010)*JOBS}")
                k = k.replace(owner + "GCL_ROOT_ACK ", owner + timing + "\n" + owner + "GCL_ROOT_ACK ")
                k = k.replace(owner + "GCL_ENGINE ", owner + "GR backup released bytes=2813952\n"
                              + owner + "GCL_ENGINE ")
                files[stem + ".kernel.log"] = k.replace(old, pci).encode()

    def check(data, profiles=None, sha=digest, trials=2):
        return report(sha, data.keys(), data.__getitem__, devices, trials, profiles)

    result = check(files)
    require(f"{old} sys24 1000.000 5000.000 15001.500 2000.000 10.000 20001.500 23011.500 2.000 0.000"
            in result and f"{devices[1]} sys24 sys80 0.9524 0.9584" in result,
            "incorrect phase means or ratios")
    selected = check(files, ["vram80"])
    require("runs=4" in selected and "sys24" not in selected, "profile selection")
    path = "native39-sys241a.kernel.log"
    other = "native39-sys242a.kernel.log"
    incomplete = {name: data for name, data in files.items() if name != other}
    require("runs=8" in check(incomplete, ["sys80", "vram80"]), "unselected profile")
    negatives = 0

    def reject(data, **options):
        nonlocal negatives
        try:
            check(data, **options)
        except ValueError:
            negatives += 1
            return
        raise AssertionError("invalid timing data accepted")

    reject(incomplete)
    reject(files, sha="0"*64)
    reject(files, trials=1)
    reject(files, profiles=["sys24", "sys24"])
    reject({**files, other: files[path].replace(b"[ 1.0]", b"[ 2.0]")})
    reject({**files, "post.log": b"drift"})
    reject({**files, "native39-vram802a.mem.log": b"allocations_4608=1\n"})
    for before, after in ((b"vram=0", b"vram=1"), (b"spin_us=24", b"spin_us=80"),
                          (b"prepare_ns=519000", b"prepare_ns=9999999"),
                          (b"submit_ns=2595000", b"submit_ns=2595001"),
                          (b"polls=1038", b"polls=518"), (b"sleeps=0", b"sleeps=1039"),
                          (b"2221315e", b"ce2a3de1"), (b"GCL_GR_TIMING", b"GCL_GR_WRONG"),
                          (b"42:00.0: GCL_GR_TIMING", b"41:00.0: GCL_GR_TIMING")):
        require(before in files[path], "missing negative control")
        reject({**files, path: files[path].replace(before, after)})
    print(f"PASS synthetic timing report runs=12 negative={negatives}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--module", type=Path)
    parser.add_argument("--dir", type=Path)
    parser.add_argument("--trials", type=int, default=3)
    parser.add_argument("--profile", action="append", choices=PROFILES)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("pci", nargs="*")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        if not (args.module or args.dir or args.pci):
            return
    if not (args.module and args.dir and args.pci):
        parser.error("supply --module, --dir and PCI addresses together")

    def read(name):
        path = args.dir / name
        require(not path.is_symlink(), f"linked log {path}")
        return path.read_bytes()

    names = {path.name for path in args.dir.iterdir()}
    digest = sha256(args.module.read_bytes()).hexdigest()
    print(report(digest, names, read, args.pci, args.trials, args.profile))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(f"FAIL GR timing: {error}")
