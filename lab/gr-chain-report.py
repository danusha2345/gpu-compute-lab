#!/usr/bin/env python3
"""Compare VRAM chains and gr-chain-cuda using native40 or --resident native41 logs.

Provide PCI addresses in the order of the a, b, ... suffixes and CUDA rows.
Each trial is a complete 519-launch chain. Report median host time per launch.
"""
import argparse
from hashlib import sha256
from pathlib import Path
import re
import runpy
from statistics import median
import sys

backup = runpy.run_path(str(Path(__file__).with_name("gr-backup-check.py")))
stage = backup["STAGE"]
require = stage["require"]
JOBS = 519
A, B = "549fde87", "de7689c5"
FAULT = re.compile(r"Xid|AMD-Vi|IO_PAGE_FAULT|IOMMU|BUG:|AER:|WARNING:|GCL_STAGE_QUARANTINE")


def cuda_samples(raw, devices, batch=1):
    extra = "" if batch == 1 else (
        f"batch={batch} syncs={(JOBS + batch - 1) // batch} tail={JOBS % batch} ")
    require(raw.endswith(b"\n"), "truncated CUDA log")
    rows = raw[:-1].decode("ascii").split("\n")
    require(len(rows) == 2 * len(devices), "incorrect CUDA device count")
    for j, pci in enumerate(devices):
        match = re.fullmatch(
            f"CUDA_GR_CHAIN pci={re.escape(pci)} jobs=519 cycle=3,0,2 n=129 words=66951 "
            f"last=B a_crc32={A} b_crc32={B} {extra}uploads=1 readbacks=1 checked=53248 "
            r"elapsed_ns=([1-9][0-9]{0,19}) rc=0", rows[2*j])
        require(match and rows[2*j+1] == f"PASS CUDA_GR_CHAIN pci={pci} launches=519 cleanup=ok",
                f"incorrect CUDA result or cleanup for {pci}")
        ns = int(match[1])
        require(JOBS <= ns < 1 << 64, "invalid CUDA elapsed time")
        yield pci, ns


def suffix(index):
    label = ""
    while index:
        index, letter = divmod(index - 1, 26)
        label = chr(97 + letter) + label
    return label


def report(digest, directory, trials, devices, names, read=Path.read_bytes, resident=False):
    require(trials > 0 and devices and len(set(devices)) == len(devices) and
            all(re.fullmatch(stage["BDF"], pci) for pci in devices), "invalid run matrix")
    prefix = "native41-resident" if resident else "native40-chain"
    stems = {f"{prefix}{i}{suffix(j)}": pci for i in range(1, trials+1)
             for j, pci in enumerate(devices, 1)}
    batches = (1, 2, 4, 8) if resident else (1,)
    cuda = {(f"cuda-{batch}-{i}.log" if resident else f"cuda-{i}.log"): batch
            for batch in batches for i in range(1, trials+1)}
    wanted = {stem + ext for stem in stems for ext in (".log", ".kernel.log", ".mem.log", ".post")}
    wanted.update(cuda)
    actual = {name for name in names if re.fullmatch(
        r"(?:native40-chain|native41-resident)[0-9]+[a-z]+(?:\.post|(?:\.mem|\.kernel)?\.log)|cuda-[0-9-]+\.log", name)}
    require(wanted == actual, f"missing={sorted(wanted-actual)} extra={sorted(actual-wanted)}")

    # Read each file once. All checks and extracted measurements use the same bytes.
    cache = {}

    def data(path):
        require(not path.is_symlink(), f"linked log: {path}")
        if path not in cache:
            cache[path] = read(path)
        return cache[path]

    pre = data(directory / "pre.log")
    require(pre and data(directory / "post.log") == pre, "state drift")
    logs = [directory / (stem + ".log") for stem in stems]
    rows = backup["check_series"](logs, digest, data)
    samples = {pci: [] for pci in devices}
    controls = {(pci, b): [] for pci in devices for b in batches}
    for name, pci, step, _ in rows:
        path = directory / name
        require(step == (55 if resident else 54) and stems[path.stem] == pci, f"wrong step or PCI in {name}")
        require(data(path.with_suffix(".post")) == pre, f"device state drift in {name}")
        service = data(path).decode("utf-8")
        require(service.startswith(f"Running as unit: gcl-{path.stem}.service\n") and
                service.count("Running as unit:") == 1, f"unit mismatch in {name}")
        kernel = data(path.with_suffix(".kernel.log")).decode("utf-8")
        require(not FAULT.search(kernel), f"kernel fault in {name}")
        owner = f"gcl_pci {pci}: "
        events = [line.partition(owner)[2] for line in kernel.splitlines() if owner in line]
        run = stage["one"](events, "GCL_GR_RUN ", "")
        chain = stage["one"](events, "GCL_GR_CHAIN ", f"src_crc32={A} dst_crc32={B}")
        samples[pci].append((int(stage["field"](run, "elapsed_ns", "[0-9]+")),
                             int(stage["field"](chain, "total_ns", "[0-9]+"))))
    for name, batch in cuda.items():
        for pci, ns in cuda_samples(data(directory / name), devices, batch):
            require(ns not in controls[pci, batch], f"indistinguishable CUDA timings for {pci}")
            controls[pci, batch].append(ns)

    lines = [f"PASS chain devices={len(devices)} trials={trials} jobs/run={JOBS} "
             f"a_crc32={A} b_crc32={B}",
             "Medians of host times per job across runs. GCL total includes preparation and checks.",
             "pci trials GCL_elapsed_ns/job GCL_total_ns/job CUDA_elapsed_ns/job GCL_elapsed/CUDA"]
    for pci in devices:
        require(len(samples[pci]) == len(controls[pci, 1]) == trials, f"incomplete series for {pci}")
        elapsed, total = (median(values) / JOBS for values in zip(*samples[pci]))
        control = median(controls[pci, 1]) / JOBS
        lines.append(f"{pci} {trials} {elapsed:.3f} {total:.3f} {control:.3f} {elapsed/control:.4f}")
    if resident:
        lines.append("pci CUDA_batch syncs tail CUDA_elapsed_ns/job")
        for pci in devices:
            for b in batches[1:]:
                ns = median(controls[pci, b]) / JOBS
                lines.append(f"{pci} {b} {(JOBS+b-1)//b} {JOBS%b} {ns:.3f}")
    return "\n".join(lines)


def self_test():
    tests = runpy.run_path(str(Path(__file__).with_name("test-live-log.py")))
    require(tests["chain_crc"]() == (A, B), "chain reference drift")
    service, kernel, digest = tests["fixture"](54, 0)
    devices = ["0000:42:00.0", "0001:02:00.0"]
    files = {"pre.log": b"state\n", "post.log": b"state\n", "memory.log": backup["EMPTY"]}
    for trial, delta in enumerate((0, 5190000, 519000), 1):
        block = ""
        for j, pci in enumerate(devices):
            stem = f"native40-chain{trial}{'ab'[j]}"
            unit = f"Running as unit: gcl-{stem}.service\n"
            files[stem + ".log"] = (unit + service.replace(devices[0], pci)).encode()
            files[stem + ".post"] = files["pre.log"]
            files[stem + ".mem.log"] = files["memory.log"]
            k = kernel.replace(devices[0], pci)
            marker = f"[ 1.0] gcl_pci {pci}: "
            k = k.replace(marker + "GCL_ENGINE ", marker + "GR backup released bytes=2813952\n"
                          + marker + "GCL_ENGINE ")
            for key, base in (("elapsed_ns", 5190000), ("total_ns", 7785000),
                              ("max_ns", 10000), ("wait_ns", 4152000)):
                k = k.replace(f"{key}={base} ", f"{key}={base+delta} ")
            files[stem + ".kernel.log"] = k.encode()
            ns = ((9000, 8000, 70000)[trial-1] + j*2000) * JOBS
            block += (f"CUDA_GR_CHAIN pci={pci} jobs=519 cycle=3,0,2 n=129 words=66951 last=B "
                      f"a_crc32=549fde87 b_crc32=de7689c5 uploads=1 readbacks=1 checked=53248 "
                      f"elapsed_ns={ns} rc=0\nPASS CUDA_GR_CHAIN pci={pci} launches=519 cleanup=ok\n")
        files[f"cuda-{trial}.log"] = block.encode()

    def check(data, sha=digest):
        return report(sha, Path.cwd(), 3, devices, data.keys(), lambda path: data[path.name])

    result = check(files)
    require(f"{devices[0]} 3 11000.000 16000.000 9000.000 1.2222" in result and
            f"{devices[1]} 3 11000.000 16000.000 11000.000 1.0000" in result, "median drift")
    bad = [{"cuda-2.log": files["cuda-1.log"]}, {"post.log": b"changed"},
           {"native40-chain1a.mem.log": b"allocations_4608=1\n"},
           {"native40-chain2a.kernel.log": files["native40-chain1a.kernel.log"]}]
    for old, new in ((b"de7689c5", b"549fde87"), (b"549fde87", b"549fde86"),
                     (b"cycle=3,0,2", b"cycle=0,3,2"), (b"cleanup=ok", b"cleanup=error"),
                     (b"readbacks=1", b"readbacks=2"), (b"last=B", b"last=A")):
        bad.append({"cuda-1.log": files["cuda-1.log"].replace(old, new)})
    key = "native40-chain1a.kernel.log"
    bad.append({key: files[key].replace(b"spin_us=80", b"spin_us=24")})
    cases = [({**files, **change}, digest) for change in bad]
    cases += [({k: v for k, v in files.items() if k != key}, digest), (files, "0"*64)]
    for data, sha in cases:
        try:
            check(data, sha)
        except ValueError:
            continue
        raise AssertionError("invalid chain capture accepted")
    block = files["cuda-1.log"].replace(b" uploads=", b" batch=8 syncs=65 tail=7 uploads=")
    require(len(list(cuda_samples(block, devices, 8))) == 2, "batch accounting")
    for key in (b"tail=7", b"syncs=65", b"batch=8"):
        try:
            list(cuda_samples(block.replace(key, key+b"0"), devices, 8))
        except ValueError:
            continue
        raise AssertionError("incorrect batch accepted")
    print(f"PASS synthetic chain report trials=3 devices=2 negative={len(cases)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--module", type=Path)
    parser.add_argument("--dir", type=Path)
    parser.add_argument("--trials", type=int, default=3)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("pci", nargs="*")
    parser.add_argument("--resident", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        if not (args.module or args.dir or args.pci):
            return
    if not (args.module and args.dir and args.pci):
        parser.error("supply --module, --dir and PCI addresses together")
    print(report(sha256(args.module.read_bytes()).hexdigest(), args.dir.resolve(), args.trials,
                 args.pci, {p.name for p in args.dir.iterdir()}, resident=args.resident))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(f"FAIL chain comparison: {error}")
