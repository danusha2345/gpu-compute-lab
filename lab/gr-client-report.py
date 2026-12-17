#!/usr/bin/env python3
"""Replay the three external bytecode vectors on one or more GA102 boards."""
import argparse
from hashlib import sha256
from pathlib import Path
import re
import runpy
import struct
import zlib

backup = runpy.run_path(str(Path(__file__).with_name("gr-backup-check.py")))
require = backup["require"]
MASK = 0xffffffff


def reference(name):
    key = 0x5badf00d
    code = {
        "one": [(0, 0)],
        "full": [(0x01000002, 0)] * 255 + [(0, 0)],
        "client": [(0x201, key), (0x02000305, 0), (0x01030408, 0),
                   (0x01030509, 0), (0x0200060b, 0), (0x0504060c, 0), (0x60000, 0)],
    }[name]
    words = []
    for i in range(1024):
        x = (i * 0x94d049bb & MASK) ^ 0x81ff23ab
        shift = (i - 2) & 31
        if i >= 129:
            y = x ^ 0x9c310089
        elif name == "one":
            y = x
        elif name == "full":
            y = x + 255 * (i - 2)
        elif x < key:
            y = (x ^ key) << shift
        else:
            y = (x ^ key) >> shift
        words.append(y & MASK)
    raw = b"".join(struct.pack("<II", *op) for op in code)
    crc = zlib.crc32(struct.pack("<1024I", *words))
    return raw, f"{crc:08x}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--module", type=Path, required=True)
    parser.add_argument("--dir", type=Path, required=True)
    parser.add_argument("pci", nargs="+")
    args = parser.parse_args()
    require(len(set(args.pci)) == len(args.pci), "duplicate device")
    digest = sha256(args.module.read_bytes()).hexdigest()
    d = args.dir
    baseline = (d / "pre.log").read_bytes()
    require(baseline and baseline == (d / "post.log").read_bytes(), "state drift")
    for name in ("client", "one", "full"):
        raw, crc = reference(name)
        require((d / f"{name}-code.log").read_text() == raw.hex() + "\n", "wrong bytecode")
        # Select the independent oracle before reading the hardware records.
        backup["STAGE"]["GR_PROGRAMS"][52] = (3, len(raw) // 8, crc)
        logs = sorted(d.glob(f"native37-{name}*.post"))
        require(len(logs) == len(args.pci), "wrong capture count")
        for post in logs:
            require(post.read_bytes() == baseline, "failed restore")
            kernel = post.with_suffix(".kernel.log").read_text()
            require(not re.search(r"Xid|AMD-Vi|IO_PAGE_FAULT|IOMMU|BUG:|AER:|WARNING:|GCL_STAGE_QUARANTINE", kernel), "kernel fault")
        rows = backup["check_series"]([p.with_suffix(".log") for p in logs], digest)
        require(sorted(r[1] for r in rows) == sorted(args.pci), "device mismatch")
        for path, pci, step, size in rows:
            require(step == 52 and size == 18448384, "unexpected profile or backup")
            print(f"PASS {path} pci={pci} instructions={len(raw)//8} dst_crc32={crc}")


if __name__ == "__main__":
    main()
