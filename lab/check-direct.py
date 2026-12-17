#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Verify paired bind-direct.sh peer runs and their sibling .kernel.log files.

Example: python3 lab/check-direct.py --self-test --sizes 4096 pair01.log pair02.log
Each run has two LOCAL suites and one directed PUSH/PULL suite. Supply the
reverse run for each pair and module build. No hardware access is required.
"""
import argparse
from collections import Counter, deque
from pathlib import Path
import re
import sys

PAGE = 4096
# The first one-page build emitted Rust leaves only for SYS mappings.
SYS_ONLY_BUILD = "809ebab48f9b08b0e866f3b88d4335449c2d79bc3f8ce41798f6bdb8117eb0dd"
BDF = r"[0-9a-f]{4}:[0-9a-f]{2}:[01][0-9a-f]\.0"
BAD = re.compile(
    r"\b(warning|warn|error|errors|fault|bug|oops|xid|io_page_fault|panic|stop|"
    r"fail|failed|failure|timeout|timed out|mismatch|fallen off|aer|call trace|"
    r"general protection|kernel null pointer|soft lockup|hard lockup)\b|"
    r"\brc=(?!0\b)|\bstatus=(?!0/SUCCESS\b)", re.I)
# Exact, unrelated messages present in the Ubuntu 7.3 reference captures.
RELOAD = re.compile(
    r"Warning: The unit file, source configuration file or drop-ins of "
    r"(?:gdm|nvidia-persistenced)\.service changed on disk\. "
    r"Run 'systemctl daemon-reload' to reload units\.")
FUSE = re.compile(
    r'audit: type=1400 audit\([\d.:]+\): apparmor="DENIED" operation="mount" '
    r'class="mount" info="failed mntpnt match" error=-13 profile="fusermount3" '
    r'name="/" pid=\d+ comm="fusermount3" flags="rw, rprivate"')


def require(ok, message):
    if not ok:
        raise ValueError(message)


def service(text):
    lines = [s.strip() for s in text.splitlines() if not RELOAD.fullmatch(s.strip())]
    for line in lines:
        require(not BAD.search(line), line)
    hashes = [s for s in lines if s.startswith("hash=")]
    require(len(hashes) == 1 and re.fullmatch(r"hash=[0-9a-f]{64}", hashes[0]),
            "expected one module SHA-256")
    events = [s for s in lines if s.startswith(("BEGIN", "RESULT", "PASS", "RESTORE",
                                               "Finished with result", "Main processes"))]
    begin = [re.fullmatch(rf"BEGIN pci=({BDF}) kernel=(\S+) mode=peer "
                          r"group=/sys/kernel/iommu_groups/(\d+) DMA(?:-FQ)?", s)
             for s in events[:2]]
    require(len(begin) == 2 and all(begin), "expected two peer BEGIN records")
    cards = tuple(m[1] for m in begin)
    require(cards[0] != cards[1] and begin[0][2] == begin[1][2] and
            begin[0][3] != begin[1][3], "invalid PCI pair, kernel or IOMMU groups")
    expected = [f"RESULT pci={b} mode=peer gsp=1 mmu=1 copy=1 peer=1" for b in cards]
    expected += [f"PASS bound pci={b} owner=gcl_direct mode=peer" for b in cards]
    expected += [f"RESTORE pci={b} owner=nvidia gdm=active rc=0" for b in cards]
    expected += ["Finished with result: success",
                 "Main processes terminated with: code=exited, status=0/SUCCESS"]
    require(events[2:] == expected, "missing or invalid RESULT, bind, restore or exit")
    return hashes[0][5:], cards


class Trace:
    def __init__(self, text, digest):
        self.rows = deque()
        self.tags = set()
        self.sys_only = digest == SYS_ONLY_BUILD
        self.leaves = 0
        self.operations = Counter()
        self.peer_bytes = self.payload = self.checked = self.packets = 0
        for n, line in enumerate(text.splitlines(), 1):
            msg = line.partition("kernel: ")[2] or line
            if FUSE.fullmatch(msg):
                continue
            require(not BAD.search(line), line)
            if "GCL" in msg:
                m = re.fullmatch(rf"gcl_direct ({BDF}): GCL (.+)", msg)
                require(m, f"unrecognized kernel event {n}: {msg}")
                self.rows.append((n, m[1], m[2]))

    def take(self, card, pattern):
        require(self.rows, f"missing {card} {pattern}")
        n, bdf, msg = self.rows.popleft()
        m = re.fullmatch(pattern, msg)
        require(bdf == card and m, f"kernel line {n}: expected {card} {pattern}, got {bdf} {msg}")
        return m.groups()

    def mapping(self, card, system, ro=0):
        va, size, leaves = self.take(
            card, rf"MAP va=([0-9a-f]+) bytes=(\d+) sys={system} ro={ro} rust_leaves=(\d+) rc=0")
        va, size = int(va, 16), int(size)
        require(va and size and (va | size) % PAGE == 0 and va + size <= 1 << 40,
                f"{card} invalid mapping")
        expected = 0 if self.sys_only and not system else size // PAGE
        require(int(leaves) == expected, f"{card} Rust leaf count")
        self.leaves += int(leaves)
        return va, size

    def copies(self, card, provider, sizes):
        peer = card != provider
        sem = self.mapping(card, 1)
        src = self.mapping(card, 0)
        span = src[1]
        require(sem[1] == PAGE and span >= 3 * PAGE,
                f"{card} unexpected semaphore or guarded VRAM span")
        if not peer:
            dst = self.mapping(card, 0)
            require(dst[1] == span, "unequal local spans")
        seen = {"PUSH": Counter(), "PULL": Counter()} if peer else {"LOCAL": Counter()}
        while self.rows and self.rows[0][2].startswith("MAP "):
            if peer:
                direction = "PULL" if " ro=1 " in self.rows[0][2] else "PUSH"
                dst = self.mapping(card, 1, int(direction == "PULL"))
            else:
                direction = "LOCAL"
            queue = self.mapping(card, 1)
            require(queue[1] == 73728, "invalid push buffer and GPFIFO extent")
            regions = sorted((sem, src, dst, queue))
            require(all(a + length <= b for (a, length), (b, _) in zip(regions, regions[1:])),
                    "overlapping GPU mappings")
            chid, = self.take(card, r"CE runlist=\d+ chid=(\d+) class=c56f priv=0")
            words, release, expected = self.take(
                card, rf"CE chid={chid} dwords=(\d+) put=1 get=1 release=([0-9a-f]{{8}}) "
                      r"expected=([0-9a-f]{8}) rc=0")
            length, offset, tag, checked = self.take(
                card, rf"{direction} provider={re.escape(provider)} bytes=(\d+) offset=(\d+) "
                      rf"tag=([0-9a-f]{{8}}) checked=(\d+) host_fallback=0 revoked={int(peer)} rc=0")
            length, offset, checked = int(length), int(offset), int(checked)
            require(release == expected == tag and int(tag, 16) & 1 and tag not in self.tags,
                    f"{card} missing, stale or mismatched release {tag}")
            self.tags.add(tag)
            require(0 < length <= 32 * PAGE and offset + length <= span - 2 * PAGE
                    and checked == 2 * span,
                    f"{card} invalid transfer or guard check length")
            pages = (offset % PAGE + length + PAGE - 1) // PAGE
            require(int(words) == 17 * pages, f"{card} packet count does not cover transfer")
            if peer:
                require(dst[1] == ((offset + length + PAGE - 1) // PAGE) * PAGE,
                        "invalid peer window")
                self.peer_bytes += length
            seen[direction][length, offset] += 1
            self.operations[direction] += 1
            self.payload += length
            self.checked += checked
            self.packets += pages
        for op, counts in seen.items():
            reported = {n for n, _ in counts}
            require(counts and sizes <= reported, f"{card} incomplete {op} sizes {sorted(reported)}")
        if peer:
            require(seen["PUSH"] == seen["PULL"], f"{card} asymmetric PUSH/PULL sizes")
        return next(iter(seen.values()))

    def check(self, cards, sizes):
        pending = set(cards)
        coverage = []
        for _ in cards:
            require(self.rows and self.rows[0][1] in pending, "missing or duplicate GPU startup")
            card = self.rows[0][1]
            pending.remove(card)
            self.take(card, r"GA102 pinned=4 firmware=535\.113\.01")
            self.take(card, r"gsp_running=1 riscv=1 init_done=1 ram=[1-9]\d*")
            self.take(card, r"MMU bits=47 start=1000 limit=[1-9a-f][0-9a-f]+")
            coverage.append(self.copies(card, card, sizes))
        initiator, provider = cards
        self.take(initiator, rf"peer={re.escape(provider)} distance=\d+ dma_ops=1")
        coverage.append(self.copies(initiator, provider, sizes))
        require(coverage[0] == coverage[1] == coverage[2], "inconsistent LOCAL and P2P coverage")
        pending = set(cards)
        for _ in cards:
            require(self.rows and self.rows[0][1] in pending,
                    "missing or duplicate GSP shutdown")
            card = self.rows[0][1]
            pending.remove(card)
            self.take(card, "shutdown gsp_running=0")
        require(not self.rows, "unexpected trailing kernel records")
        return tuple(sorted(coverage[0].items()))


def self_test(output, kernel, sizes):
    """Corrupt copies in memory. Never edit the original evidence."""
    digest, cards = service(output)
    count = 0

    def reject(check, damaged):
        nonlocal count
        try:
            check(damaged)
        except ValueError:
            count += 1
            return
        raise ValueError(f"self-test accepted damaged capture at mutation {count + 1}")

    def validate(text):
        Trace(text, digest).check(cards, sizes)

    for line in output.splitlines():
        if line.startswith(("BEGIN ", "RESULT ", "PASS bound ", "RESTORE ")):
            reject(service, output.replace(line, "", 1))
    reject(service, output.replace("owner=nvidia", "owner=none", 1))
    for line in kernel.splitlines():
        if "GCL " in line:
            reject(validate, kernel.replace(line, "", 1))
    for error in ("WARNING: CPU", "AMD-Vi: IO_PAGE_FAULT", "NVRM: Xid", "kernel BUG"):
        reject(validate, kernel + "\n" + error)
    for field, value in (("get", "0"), ("put", "0"), ("release", "00000000"),
                         ("expected", "00000000"), ("tag", "00000000"), ("rc", "-1"),
                         ("dwords", "16"), ("checked", "0"), ("provider", cards[0]),
                         ("host_fallback", "1"), ("revoked", "0"), ("ro", "1"),
                         ("rust_leaves", "0"), ("dma_ops", "0")):
        # Mutate the first differing field, even when the first event is LOCAL.
        bad = re.sub(rf"\b{field}=(?!{re.escape(value)}(?:\s|$))\S+",
                     f"{field}={value}", kernel, count=1)
        require(bad != kernel, f"self-test could not exercise {field}")
        reject(validate, bad)
    return count


def parse_sizes(value):
    if not re.fullmatch(r"[1-9]\d*(,[1-9]\d*)*", value):
        raise argparse.ArgumentTypeError("expected comma-separated positive sizes in bytes")
    return set(map(int, value.split(",")))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sizes", type=parse_sizes, default=set(),
                        help="sizes required on each card for LOCAL, PUSH and PULL")
    parser.add_argument("--self-test", action="store_true",
                        help="also check that corrupted in-memory captures fail")
    parser.add_argument("logs", nargs="+", type=Path, help="service .log files")
    args = parser.parse_args()
    routes = set()
    tags = set()
    totals = Counter()
    for path in args.logs:
        try:
            require(path.suffix == ".log" and not path.name.endswith(".kernel.log"),
                    "expected a service .log")
            output = path.read_text(encoding="utf-8")
            kernel = path.with_suffix(".kernel.log").read_text(encoding="utf-8")
            digest, cards = service(output)
            trace = Trace(kernel, digest)
            coverage = trace.check(cards, args.sizes)
            require(tags.isdisjoint(trace.tags), "repeated capture or tag from another run")
            tags.update(trace.tags)
            routes.add((digest, cards, coverage))
            totals.update(trace.operations)
            if args.self_test:
                totals["rejected_mutations"] += self_test(output, kernel, args.sizes)
            totals.update(payload_bytes=trace.payload, peer_bytes=trace.peer_bytes,
                          checked_bytes=trace.checked,
                          packets=trace.packets, rust_leaves=trace.leaves)
            print(f"{path.name} initiator={cards[0]} provider={cards[1]} "
                  f"sizes={','.join(str(n) for (n, _), _ in coverage)} transfers={len(trace.tags)}")
        except (ValueError, OSError) as exc:
            raise SystemExit(f"FAIL {path}: {exc}") from exc
    for digest, cards, coverage in routes:
        if (digest, cards[::-1], coverage) not in routes:
            sys.exit(f"FAIL missing reverse run for {cards} with matching build and coverage")
    print(f"PASS direct runs={len(args.logs)} directions={len(routes)} transfers={len(tags)} "
          + " ".join(f"{key}={totals[key]}" for key in sorted(totals)))


if __name__ == "__main__":
    main()
