#!/usr/bin/env python3
"""Compare 519-command GCL groups and CUDA using the native42 capture directory.

PCI addresses specify both the a, b, ... suffix order and CUDA row order.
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
JOBS = chain["JOBS"]
STEPS = {2: 56, 4: 57, 8: 58}


def report(digest, directory, trials, devices, names, read=Path.read_bytes):
    require(trials > 0 and devices and len(set(devices)) == len(devices)
            and all(re.fullmatch(stage["BDF"], pci) for pci in devices), "invalid run matrix")
    stems = {f"native42-d{d}r{i}{chain['suffix'](j)}": (pci, d)
             for d in STEPS for i in range(1, trials + 1)
             for j, pci in enumerate(devices, 1)}
    cuda = {f"cuda-{d}-{i}.log": d for d in (1, *STEPS) for i in range(1, trials + 1)}
    wanted = {s + ext for s in stems for ext in (".log", ".kernel.log", ".mem.log", ".post")}
    wanted.update(cuda)
    actual = {name for name in names if re.fullmatch(
        r"native42-.*\.(?:post|log)|cuda-[0-9-]+\.log", name)}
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
    phases = {key: [] for key in samples}
    observed = set()
    controls = {(pci, d): [] for pci in devices for d in (1, *STEPS)}
    for name, pci, step, _ in rows:
        path = directory / name
        device, d = stems[path.stem]
        require(pci == device and step == STEPS[d], f"wrong step or PCI in {name}")
        require(data(path.with_suffix(".post")) == pre, f"device state drift in {name}")
        service = data(path).decode("utf-8")
        require(service.startswith(f"Running as unit: gcl-{path.stem}.service\n") and
                service.count("Running as unit:") == 1, f"unit mismatch in {name}")
        kernel = data(path.with_suffix(".kernel.log")).decode("utf-8")
        require(not chain["FAULT"].search(kernel), f"kernel fault in {name}")
        owner = f"gcl_pci {pci}: "
        events = [line.partition(owner)[2] for line in kernel.splitlines() if owner in line]
        run = stage["one"](events, "GCL_GR_RUN ", "")
        group = stage["one"](events, "GCL_GR_CHAIN ", "src_crc32=549fde87 dst_crc32=de7689c5")
        require(int(stage["field"](group, "kicks", "[0-9]+")) == (JOBS+d-1)//d,
                f"incorrect group count in {name}")
        timing = stage["one"](events, "GCL_GR_TIMING ", "")
        phases[pci, d].append(tuple(int(stage["field"](timing, key, "[0-9]+"))
                                    for key in ("prepare_ns", "submit_ns", "wait_ns",
                                                "check_ns", "polls", "sleeps")))
        samples[pci, d].append((int(stage["field"](run, "elapsed_ns", "[0-9]+")),
                                int(stage["field"](group, "total_ns", "[0-9]+"))))
    for name, d in cuda.items():
        capture = data(directory / name)
        require(capture not in observed, f"duplicate CUDA capture in {name}")
        observed.add(capture)
        for pci, ns in chain["cuda_samples"](capture, devices, d):
            controls[pci, d].append(ns)

    lines = [f"PASS groups devices={len(devices)} trials={trials} jobs/run={JOBS} runs={len(rows)}",
             "Median host ns per command. GCL total includes preparation and checks.",
             "pci depth kicks tail GCL_elapsed GCL_total CUDA_elapsed GCL_elapsed/CUDA CUDA_single"]
    for pci in devices:
        single = median(controls[pci, 1]) / JOBS
        for d in STEPS:
            require(len(samples[pci, d]) == len(controls[pci, d]) == trials, "incomplete trials")
            elapsed, total = (median(values) / JOBS for values in zip(*samples[pci, d]))
            control = median(controls[pci, d]) / JOBS
            lines.append(f"{pci} {d} {(JOBS+d-1)//d} {JOBS%d} {elapsed:.3f} {total:.3f} "
                         f"{control:.3f} {elapsed/control:.4f} {single:.3f}")
    lines.append("pci depth prepare_ns/job submit_ns/job wait_ns/job check_ns/job "
                 "polls/group delays/group elapsed_min_ns/job elapsed_max_ns/job")
    for pci in devices:
        for d in STEPS:
            kicks = (JOBS+d-1)//d
            values = [median(column)/(JOBS if j < 4 else kicks)
                      for j, column in enumerate(zip(*phases[pci, d]))]
            elapsed = [pair[0]/JOBS for pair in samples[pci, d]]
            values.extend((min(elapsed), max(elapsed)))
            lines.append(f"{pci} {d} " + " ".join(f"{n:.3f}" for n in values))
    return "\n".join(lines)


def self_test():
    tests = runpy.run_path(str(Path(__file__).with_name("test-live-log.py")))
    devices = ["0000:42:00.0", "0001:02:00.0"]
    files = {"pre.log": b"state\n", "post.log": b"state\n", "memory.log": backup["EMPTY"],
             "memory-post.log": backup["EMPTY"]}
    for d in (1, *STEPS):
        kicks = (JOBS+d-1)//d
        extra = "" if d == 1 else f"batch={d} syncs={kicks} tail={JOBS%d} "
        if d != 1:
            service, kernel, digest = tests["fixture"](STEPS[d], 0)
        for trial, delta in enumerate((0, 10000, 1000), 1):
            block = ""
            for j, pci in enumerate(devices):
                ns = (8000 + 500*d + j*2000 + delta) * JOBS
                block += (f"CUDA_GR_CHAIN pci={pci} jobs=519 cycle=3,0,2 n=129 words=66951 last=B "
                          f"a_crc32=549fde87 b_crc32=de7689c5 {extra}uploads=1 readbacks=1 checked=53248 "
                          f"elapsed_ns={ns} rc=0\nPASS CUDA_GR_CHAIN pci={pci} launches=519 cleanup=ok\n")
                if d == 1:
                    continue
                stem = f"native42-d{d}r{trial}{'ab'[j]}"
                unit = f"Running as unit: gcl-{stem}.service\n"
                files[stem + ".log"] = (unit + service.replace(devices[0], pci)).encode()
                files[stem + ".post"] = files["pre.log"]
                files[stem + ".mem.log"] = files["memory.log"]
                k = kernel.replace(devices[0], pci)
                marker = f"[ 1.0] gcl_pci {pci}: "
                k = k.replace(marker + "GCL_ENGINE ", marker + "GR backup released bytes=2813952\n"
                              + marker + "GCL_ENGINE ")
                elapsed = (10000 + delta) * JOBS
                for field, value in (("elapsed_ns", elapsed), ("total_ns", elapsed + 2595000),
                                     ("min_ns", 10000), ("max_ns", elapsed - (kicks-1)*10000),
                                     ("prepare_ns", 1038000), ("submit_ns", 1038000),
                                     ("wait_ns", elapsed - 1038000), ("check_ns", 1557000)):
                    k = re.sub(rf"\b{field}=[0-9]+ ", f"{field}={value} ", k)
                files[stem + ".kernel.log"] = k.encode()
            files[f"cuda-{d}-{trial}.log"] = block.encode()

    def check(source, sha=digest):
        return report(sha, Path.cwd(), 3, devices, source.keys(), lambda path: source[path.name])

    result = check(files)
    require(f"{devices[0]} 2 260 1 11000.000 16000.000 10000.000 1.1000 9500.000" in result and
            f"{devices[1]} 8 65 7 11000.000 16000.000 15000.000 0.7333 11500.000" in result,
            "median drift")
    require(f"{devices[0]} 2 2000.000 2000.000 9000.000 3000.000" in result,
            "phase accounting drift")
    key = "native42-d2r1a.kernel.log"
    bad = [{"cuda-8-3.log": files["cuda-8-2.log"]},
           {"cuda-2-2.log": files["cuda-4-1.log"]}, {"post.log": b"changed"},
           {"native42-d4r1a.mem.log": b"allocations_4608=1\n"},
           {key: files["native42-d2r2a.kernel.log"]}, {key: files[key] + b"Xid\n"},
           {"native42-d8r1b.post": b"changed"}, {"cuda-8-4.log": b"unexpected"}]
    for old in (b"tail=7", b"syncs=65", b"de7689c5", b"cleanup=ok"):
        bad.append({"cuda-8-1.log": files["cuda-8-1.log"].replace(old, old+b"0")})
    cases = [({**files, **change}, digest) for change in bad]
    cases += [({k: v for k, v in files.items() if k != key}, digest), (files, "0"*64)]
    for data, sha in cases:
        try:
            check(data, sha)
        except ValueError:
            continue
        raise AssertionError("invalid group capture accepted")
    print(f"PASS synthetic group report trials=3 devices=2 negative={len(cases)}")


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
        sys.exit(f"FAIL groups comparison: {error}")
