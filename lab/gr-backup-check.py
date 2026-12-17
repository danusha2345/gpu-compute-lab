#!/usr/bin/env python3
"""Check GR host backup release and vmalloc snapshots in an offline native35 series."""

import argparse
import hashlib
from pathlib import Path
import re
import runpy

STAGE = runpy.run_path(str(Path(__file__).with_name("check-stage.py")))
require = STAGE["require"]
EMPTY = b"allocations_4608=0\n"


def check_run(service, kernel, digest):
    *_, step = STAGE["validate"](service, kernel, digest)
    require(step in STAGE["GR_WORDS"] and step >= 34, "expected a GR backup stage")
    engine = STAGE["one"](service.splitlines(), "GCL_ENGINE ", "")
    pci = STAGE["field"](engine, "bdf", STAGE["BDF"])
    owner = f"gcl_pci {pci}: "
    rows = kernel.splitlines()
    info = STAGE["one"]([line.partition(owner)[2] for line in rows], "GCL_GR_INFO ", "")
    # GR_INFO excludes the golden image in gr.bytes. gcl_live_release also
    # clears a second golden image and four scratch pages in the host backup.
    size = int(STAGE["field"](info, "bytes", r"[0-9]+")) + (261 * 2 + 4) * 4096
    require(kernel.count("GR backup") == 1 and "GR backup" not in service,
            "missing or duplicate GR backup record")
    release = next(i for i, row in enumerate(rows) if "GR backup" in row)
    expected = f"{owner}GR backup released bytes={size}"
    require(re.search(r"\b" + re.escape(expected) + r"$", rows[release]),
            f"expected {expected}")
    clear = next(i for i, row in enumerate(rows) if owner + "GCL_FLUSH cleared=1 " in row)
    result = next(i for i, row in enumerate(rows) if row.endswith(owner + engine))
    require(clear < release < result, "GR backup release outside teardown")
    return pci, step, size


def check_series(logs, digest, read=Path.read_bytes):
    require(logs, "no service logs")
    directory = logs[0].parent.resolve()
    seen = set()
    kernels = set()
    results = []

    def data(path):
        require(not path.is_symlink() and path.resolve() not in seen,
                f"duplicate or linked file: {path}")
        seen.add(path.resolve())
        return read(path)

    def snapshot(path):
        require(data(path) == EMPTY, f"expected exactly allocations_4608=0 and LF in {path}")

    for log in logs:
        require(log.parent.resolve() == directory and
                re.fullmatch(r"native35-[A-Za-z0-9_-]+\.log", log.name),
                f"expected native35 service logs from one directory: {log}")
        service = data(log).decode("utf-8")
        kernel = data(log.with_suffix(".kernel.log")).decode("utf-8")
        fingerprint = hashlib.sha256("\n".join(kernel.splitlines()).encode()).digest()
        require(fingerprint not in kernels, f"reused kernel log: {log}")
        kernels.add(fingerprint)
        snapshot(log.with_suffix(".mem.log"))
        try:
            results.append((log.name, *check_run(service, kernel, digest)))
        except ValueError as exc:
            raise ValueError(f"{log}: {exc}") from exc
    snapshot(directory / "memory.log")
    return results


def self_test():
    fixture = runpy.run_path(str(Path(__file__).with_name("test-live-log.py")))["fixture"]
    logs = [Path.cwd() / f"native35-{i}.log" for i in (1, 2)]
    final = logs[0].parent / "memory.log"
    files = {final: EMPTY}
    pci = "0000:42:00.0"
    owner = f"gcl_pci {pci}: "
    for log, sec2, size in zip(logs, (0, 1), (2813952, 13004800)):
        service, kernel, digest = fixture(49, sec2)
        event = f"[14363.744014] lab kernel: {owner}GR backup released bytes={size}\n"
        marker = "[ 1.0] " + owner + "GCL_ENGINE "
        files[log] = service.encode()
        files[log.with_suffix(".kernel.log")] = kernel.replace(marker, event + marker).encode()
        files[log.with_suffix(".mem.log")] = EMPTY
    records = check_series(logs, digest, files.__getitem__)
    require([r[1:] for r in records] == [(pci, 49, 2813952), (pci, 49, 13004800)],
            "wrong backup totals")
    negatives = 0

    def reject(changes=None, paths=logs, sha=digest):
        nonlocal negatives
        try:
            check_series(paths, sha, {**files, **(changes or {})}.__getitem__)
        except ValueError:
            negatives += 1
            return
        raise AssertionError("invalid GR backup evidence accepted")

    last = logs[-1]
    key = last.with_suffix(".kernel.log")
    for bad in (kernel, event + kernel, kernel + "\n" + event,
                event + files[key].decode(),
                files[key].decode().replace(event, event.replace(pci, "0000:43:00.0")),
                files[key].decode().replace(event, event.replace("13004800", "13004799")),
                files[key].decode().replace(event, event.rstrip() + " extra\n")):
        reject({key: bad.encode()})
    for path in (final, last.with_suffix(".mem.log")):
        for bad in (b"", EMPTY * 2, b"allocations_4608=1\n", b"allocations_4608=0\r\n"):
            reject({path: bad})
    reject(paths=[last, last])
    reject(paths=[last.with_name("native34-2.log")])
    reject({key: files[logs[0].with_suffix(".kernel.log")]})
    reject(sha="0" * 64)
    print(f"PASS GR backup self-test runs={len(records)} negative={negatives}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--module", type=Path)
    parser.add_argument("--logs", nargs="+", type=Path)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        if args.module or args.logs:
            parser.error("--self-test takes no hardware logs")
        self_test()
        return
    if not args.module or not args.logs:
        parser.error("--module and --logs are required")
    try:
        digest = hashlib.sha256(args.module.read_bytes()).hexdigest()
        records = check_series(args.logs, digest)
    except (OSError, ValueError) as exc:
        parser.exit(1, f"FAIL GR backup: {exc}\n")
    for name, pci, step, size in records:
        print(f"GR backup log={name} pci={pci} step={step} bytes={size}")
    total = sum(row[3] for row in records)
    print(f"PASS GR backup runs={len(records)} bytes={total} allocations_4608=0")


if __name__ == "__main__":
    main()
