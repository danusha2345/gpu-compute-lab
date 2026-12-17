#!/usr/bin/env python3
"""Compare /proc/gcl_pci_inventory and gcl pci snapshots, optionally in requested order."""
import argparse
from pathlib import Path
import re
import sys

BDF = r"(?:0000)?[0-9a-f]{4}:[0-9a-f]{2}:[01][0-9a-f]\.[0-7]"
COMMON = (rf"bdf=({BDF}) vendor=([0-9a-f]{{4}}) device=([0-9a-f]{{4}}) "
          r"class=([0-9a-f]{6}) subsystem=([0-9a-f]{4}:[0-9a-f]{4}) kind=(display|accelerator)")
MODULE = re.compile(COMMON + r" ga10x=(0|102|103|104|106|107) claimed=0", re.ASCII)
CLI = re.compile(COMMON + r" driver=(?:-|[a-zA-Z0-9_][a-zA-Z0-9_.:+-]*)", re.ASCII)


def address(value):
    if not re.fullmatch(BDF, value.lower()):
        raise ValueError(f"invalid BDF: {value!r}")
    return value[-12:].lower()


def snapshot(path, pattern):
    rows = {}
    for number, line in enumerate(path.read_text(encoding="ascii").splitlines(), 1):
        where = f"{path}:{number}"
        match = pattern.fullmatch(line)
        if not match:
            raise ValueError(f"{where}: malformed inventory record")
        bdf, vendor, device, pci_class, subsystem, kind = match.groups()[:6]
        bdf = address(bdf)
        if bdf in rows:
            raise ValueError(f"{where}: duplicate {bdf}")
        if vendor in ("0000", "ffff") or device == "ffff":
            raise ValueError(f"{where}: invalid PCI ID")
        if kind != {"03": "display", "12": "accelerator"}.get(pci_class[:2]):
            raise ValueError(f"{where}: class and kind disagree")
        if pattern is MODULE and match[7] != "0" and (
                vendor != "10de" or pci_class not in ("030000", "030200")):
            raise ValueError(f"{where}: unexpected GA10x family")
        rows[bdf] = vendor, device, pci_class, subsystem, kind
    if not rows:
        raise ValueError(f"{path}: empty inventory")
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("module_log", type=Path)
    parser.add_argument("cli_log", type=Path)
    parser.add_argument("bdf", nargs="*")
    args = parser.parse_args()
    original = snapshot(args.module_log, MODULE)
    actual = snapshot(args.cli_log, CLI)
    selected = [address(item) for item in args.bdf]
    if len(set(selected)) != len(selected):
        raise ValueError("duplicate requested BDF")
    if selected and list(actual) != selected:
        raise ValueError(f"CLI order {list(actual)} differs from selection {selected}")
    if not selected and original.keys() != actual.keys():
        raise ValueError(f"PCI address sets differ: {sorted(original.keys() ^ actual.keys())}")
    for bdf, row in actual.items():
        if original.get(bdf) != row:
            raise ValueError(f"{bdf}: module={original.get(bdf)} CLI={row}")
    print(f"PASS inventory module={len(original)} cli={len(actual)} ordered={int(bool(selected))}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as err:
        sys.exit(f"FAIL inventory: {err}")
