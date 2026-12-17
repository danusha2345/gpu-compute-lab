#!/usr/bin/env python3
"""Validate native43 captures and compare busy and hybrid waits at depth eight.

PCI addresses specify the a, b, ... suffix order. Only equal-length runs
enter the savings calculation. The long series checks the second wrap.
"""
import argparse
from hashlib import sha256
from pathlib import Path
import re
import runpy
from statistics import median
import sys

chain = runpy.run_path(str(Path(__file__).with_name("gr-chain-report.py")))
stage, backup, require = chain["stage"], chain["backup"], chain["require"]
PROFILES = {"busy": (59, 519), "hybrid": (60, 519), "long": (61, 1031)}


def cuda_samples(raw, devices, jobs):
    if jobs == 519:
        yield from chain["cuda_samples"](raw, devices, 8)
        return
    require(jobs == 1031 and raw.endswith(b"\n"), "unsupported or truncated CUDA log")
    rows = raw[:-1].decode("ascii").split("\n")
    require(len(rows) == 2 * len(devices), "incorrect CUDA device count")
    for j, pci in enumerate(devices):
        match = re.fullmatch(
            f"CUDA_GR_CHAIN pci={re.escape(pci)} jobs=1031 cycle=3,0,2 n=129 words=132999 "
            "last=B a_crc32=9504d162 b_crc32=01af4a51 batch=8 syncs=129 tail=7 "
            r"uploads=1 readbacks=1 checked=53248 elapsed_ns=([1-9][0-9]{0,19}) rc=0",
            rows[2*j])
        require(match and rows[2*j+1] == f"PASS CUDA_GR_CHAIN pci={pci} launches=1031 cleanup=ok",
                f"incorrect CUDA result or cleanup for {pci}")
        ns = int(match[1])
        require(jobs <= ns < 1 << 64, "invalid CUDA elapsed time")
        yield pci, ns


def number(event, key):
    return int(stage["field"](event, key, "[0-9]+"))


def report(digest, directory, trials, devices, names, read=Path.read_bytes):
    require(trials > 0 and devices and len(set(devices)) == len(devices)
            and all(re.fullmatch(stage["BDF"], pci) for pci in devices), "invalid run matrix")
    stems = {f"native43-{mode}{i}{chain['suffix'](j)}": (pci, mode)
             for mode in PROFILES for i in range(1, trials + 1)
             for j, pci in enumerate(devices, 1)}
    wanted = {s + ext for s in stems for ext in (".log", ".kernel.log", ".mem.log", ".post")}
    cuda = {f"cuda-{jobs}-{trial}.log": jobs for jobs in (519, 1031)
            for trial in range(1, trials+1)}
    wanted.update(cuda)
    actual = {name for name in names if re.fullmatch(r"native43-.*\.(?:post|log)|cuda-.*\.log", name)}
    require(wanted == actual, f"missing={sorted(wanted-actual)} extra={sorted(actual-wanted)}")

    cache = {}

    def data(path):
        require(not path.is_symlink(), f"linked log: {path}")
        if path not in cache:
            cache[path] = read(path)
        return cache[path]

    pre = data(directory / "pre.log")
    require(pre and data(directory / "post.log") == pre, "state drift")
    require(data(directory / "memory-post.log") == backup["EMPTY"], "backup leak")
    logs = [directory / (stem + ".log") for stem in stems]
    rows = backup["check_series"](logs, digest, data)
    samples = {key: [] for key in stems.values()}
    for name, pci, step, _ in rows:
        path = directory / name
        device, mode = stems[path.stem]
        expected, jobs = PROFILES[mode]
        require(pci == device and step == expected, f"wrong step or PCI in {name}")
        require(data(path.with_suffix(".post")) == pre, f"device state drift in {name}")
        service = data(path).decode("utf-8")
        require(service.startswith(f"Running as unit: gcl-{path.stem}.service\n") and
                service.count("Running as unit:") == 1, f"unit mismatch in {name}")
        kernel = data(path.with_suffix(".kernel.log")).decode("utf-8")
        require(not chain["FAULT"].search(kernel), f"kernel fault in {name}")
        owner = f"gcl_pci {pci}: "
        events = [line.partition(owner)[2] for line in kernel.splitlines() if owner in line]
        run = stage["one"](events, "GCL_GR_RUN ", "")
        group = stage["one"](events, "GCL_GR_CHAIN ", "")
        timing = stage["one"](events, "GCL_GR_TIMING ", "")
        wait = stage["one"](events, "GCL_GR_WAIT ", "")
        kicks = (jobs + 7) // 8
        policy = "busy" if mode == "busy" else "hybrid"
        cpu, total = number(wait, "cpu_ns"), number(group, "total_ns")
        require(number(group, "jobs") == jobs and number(group, "kicks") == kicks
                and number(group, "wraps") == jobs // 512, f"wrong group counts in {name}")
        require(stage["field"](wait, "policy", "busy|hybrid") == policy
                and number(wait, "naps") == (0 if mode == "busy" else kicks)
                and 0 < cpu <= total + 1_000_000, f"wrong wait accounting in {name}")
        samples[pci, mode].append((number(run, "elapsed_ns") / jobs, total / jobs, cpu / jobs,
                                   number(timing, "wait_ns") / jobs, number(timing, "polls") / kicks))

    controls = {(pci, jobs): [] for pci in devices for jobs in (519, 1031)}
    seen = set()
    for name, jobs in cuda.items():
        raw = data(directory / name)
        require(raw not in seen, f"duplicate CUDA capture in {name}")
        seen.add(raw)
        for pci, ns in cuda_samples(raw, devices, jobs):
            controls[pci, jobs].append(ns / jobs)

    lines = [f"PASS waits devices={len(devices)} trials={trials} depth=8 runs={len(rows)}",
             "Median ns per command. Min/max are across complete runs.",
             "pci profile jobs kicks elapsed total cpu wait polls/group "
             "elapsed_min elapsed_max total_min total_max cpu_min cpu_max"]
    for pci in devices:
        for mode, (_, jobs) in PROFILES.items():
            series = samples[pci, mode]
            require(len(series) == trials, f"incomplete series for {pci} {mode}")
            columns = list(zip(*series))
            values = [median(col) for col in columns]
            for col in columns[:3]:
                values.extend((min(col), max(col)))
            lines.append(f"{pci} {mode} {jobs} {(jobs+7)//8} " +
                         " ".join(f"{n:.3f}" for n in values))

    lines.append("pci profile jobs GCL_elapsed CUDA_elapsed GCL_elapsed/CUDA CUDA_min CUDA_max")
    for pci in devices:
        for mode, (_, jobs) in PROFILES.items():
            current = median(row[0] for row in samples[pci, mode])
            values = controls[pci, jobs]
            require(len(values) == trials, f"incomplete CUDA series for {pci} {jobs}")
            control = median(values)
            lines.append(f"{pci} {mode} {jobs} {current:.3f} {control:.3f} "
                         f"{current/control:.4f} {min(values):.3f} {max(values):.3f}")

    lines.append("pci jobs busy_to_hybrid_cpu_saved_pct total_change_pct elapsed_change_pct")
    for pci in devices:
        busy, hybrid = ([median(col) for col in zip(*samples[pci, mode])]
                        for mode in ("busy", "hybrid"))
        lines.append(f"{pci} 519 {100*(1-hybrid[2]/busy[2]):.3f} "
                     f"{100*(hybrid[1]/busy[1]-1):.3f} {100*(hybrid[0]/busy[0]-1):.3f}")
    return "\n".join(lines)


def self_test():
    tests = runpy.run_path(str(Path(__file__).with_name("test-live-log.py")))
    devices = ["0000:42:00.0", "0001:02:00.0"]
    files = {"pre.log": b"state\n", "post.log": b"state\n", "memory.log": backup["EMPTY"],
             "memory-post.log": backup["EMPTY"]}
    for mode, (step, jobs) in PROFILES.items():
        kicks = (jobs + 7) // 8
        service, kernel, digest = tests["fixture"](step, 0)
        for trial, delta in enumerate((0, 10000, 1000), 1):
            for j, pci in enumerate(devices):
                stem = f"native43-{mode}{trial}{'ab'[j]}"
                unit = f"Running as unit: gcl-{stem}.service\n"
                files[stem + ".log"] = (unit + service.replace(devices[0], pci)).encode()
                files[stem + ".post"] = files["pre.log"]
                files[stem + ".mem.log"] = files["memory.log"]
                k = kernel.replace(devices[0], pci)
                marker = f"[ 1.0] gcl_pci {pci}: "
                k = k.replace(marker + "GCL_ENGINE ", marker + "GR backup released bytes=2813952\n"
                              + marker + "GCL_ENGINE ")
                elapsed = (10000 + delta) * jobs
                cpu = (14000 if mode == "busy" else 6500) + delta
                for field, value in (("elapsed_ns", elapsed), ("total_ns", elapsed + 5000*jobs),
                                     ("min_ns", 10000), ("max_ns", elapsed - (kicks-1)*10000),
                                     ("prepare_ns", 2000*jobs), ("submit_ns", 2000*jobs),
                                     ("wait_ns", elapsed - 2000*jobs), ("check_ns", 3000*jobs),
                                     ("polls", 2*kicks), ("cpu_ns", cpu*jobs)):
                    k = re.sub(rf"\b{field}=[0-9]+ ", f"{field}={value} ", k)
                files[stem + ".kernel.log"] = k.encode()

    for jobs, a, b, base in ((519, "549fde87", "de7689c5", 8000),
                             (1031, "9504d162", "01af4a51", 10000)):
        for trial, delta in enumerate((0, 10000, 1000), 1):
            block = ""
            for j, pci in enumerate(devices):
                elapsed = (base + j*1000 + delta) * jobs
                block += (f"CUDA_GR_CHAIN pci={pci} jobs={jobs} cycle=3,0,2 n=129 words={jobs*129} "
                          f"last=B a_crc32={a} b_crc32={b} batch=8 syncs={(jobs+7)//8} tail=7 "
                          f"uploads=1 readbacks=1 checked=53248 elapsed_ns={elapsed} rc=0\n"
                          f"PASS CUDA_GR_CHAIN pci={pci} launches={jobs} cleanup=ok\n")
            files[f"cuda-{jobs}-{trial}.log"] = block.encode()

    def check(source, sha=digest):
        return report(sha, Path.cwd(), 3, devices, source.keys(), lambda path: source[path.name])

    result = check(files)
    require(f"{devices[0]} busy 519 65 11000.000 16000.000 15000.000 9000.000 2.000" in result
            and f"{devices[1]} long 1031 129 11000.000 16000.000 7500.000 9000.000 2.000" in result
            and f"{devices[0]} 519 50.000 0.000 0.000" in result, "median drift")
    require(f"{devices[0]} busy 519 11000.000 9000.000 1.2222" in result
            and f"{devices[1]} hybrid 519 11000.000 10000.000 1.1000" in result
            and f"{devices[1]} long 1031 11000.000 12000.000 0.9167" in result,
            "wrong CUDA comparison")
    key = "native43-hybrid1a.kernel.log"
    bad = [{"post.log": b"changed"}, {"native43-long1a.mem.log": b"allocations_4608=1\n"},
           {key: files["native43-hybrid2a.kernel.log"]}, {key: files[key] + b"Xid\n"},
           {key: files["native43-hybrid1b.kernel.log"]}, {key: files["native43-busy1a.kernel.log"]},
           {"native43-busy1b.post": b"changed"}, {"native43-extra.log": b"unexpected"},
           {"memory-post.log": b"allocations_4608=1\n"}]
    for old, new in ((b"naps=65", b"naps=64"), (b"policy=hybrid", b"policy=busy"),
                     (b"cpu_ns=3373500", b"cpu_ns=0"), (b"cpu_ns=3373500", b"cpu_ns=99999999")):
        bad.append({key: files[key].replace(old, new)})
    long = "cuda-1031-2.log"
    bad += [{long: files["cuda-1031-1.log"]}, {long: files["cuda-519-2.log"]},
            {long: files[long][:-1]}, {"cuda-519-4.log": b"unexpected"},
            {"cuda-519-1.log": files["cuda-519-1.log"].replace(b"syncs=65", b"syncs=64")}]
    for old in (b"9504d162", b"01af4a51", b"words=132999", b"syncs=129", b"tail=7",
                b"cleanup=ok", b"batch=8", b"checked=53248", b"pci=0000:42:00.0"):
        bad.append({long: files[long].replace(old, old + b"0")})
    cases = [({**files, **change}, digest) for change in bad]
    cases += [({k: v for k, v in files.items() if k != long}, digest)]
    cases += [({k: v for k, v in files.items() if k != key}, digest), (files, "0"*64)]
    for data, sha in cases:
        try:
            check(data, sha)
        except ValueError:
            continue
        raise AssertionError("invalid wait capture accepted")
    print(f"PASS synthetic wait report trials=3 devices=2 negative={len(cases)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--module", type=Path)
    parser.add_argument("--dir", type=Path)
    parser.add_argument("--trials", type=int, default=3)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("pci", nargs="*")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        if not (args.module or args.dir or args.pci):
            return
    if not (args.module and args.dir and args.pci):
        parser.error("supply --module, --dir and PCI addresses together")
    print(report(sha256(args.module.read_bytes()).hexdigest(), args.dir.resolve(), args.trials,
                 args.pci, {p.name for p in args.dir.iterdir()}))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(f"FAIL wait comparison: {error}")
