#!/usr/bin/env python3
"""Verify one or more bind-test.sh --hardware staging runs against their .ko.

Each NAME.log must have a matching NAME.kernel.log from the same interval.
--self-test also runs negative controls on in-memory copies of each valid pair.
No device access. Steps 3..7 test FRTS, shutdown, GSP-RM, external VM and
CE discovery respectively. Steps 8 and 9 also use the PRAMIN window to
read two reserved pages or to verify patterns and restore their contents.
Step 10 also prepares the CE context without submitting work.
Step 11 allocates and frees the channel without binding or scheduling it.
Steps 12 and 13 bind the CE engine and optionally allocate and free its object.
Steps 14..16 map the CE image, schedule an idle channel and verify a 4 KiB copy.
Step 17 requires two fenced transfers, readback and restoration of 4 KiB.
Steps 18..20 verify reuse, variable byte counts and two GPFIFO wraps.
Steps 21..24 batch those streams and check the final partial group.
Steps 25..29 check multi-page spans, boundary crossings and striped mappings.
Steps 30..32 verify SYS TLB invalidation after remaps and an unpublished GR tree.
Steps 33..41 independently exercise GR discovery, context setup and SM86 execution.
Steps 42..44 reuse a single GR channel, including a GPFIFO wrap at step 44.
Steps 45..48 submit distinct GR slots in batches, including a split across slot 511.
Steps 49..51 execute one of three fixed bytecode programs via the SM86 interpreter.
Step 52 checks a seven-instruction client program using the same interpreter.
Step 53 rotates three bytecode programs over 519 submissions on one channel.
Step 54 chains their results between two resident VRAM pages and reads both back once.
Step 55 also keeps the three bytecode pages in VRAM for the whole chain.
Steps 56-58 submit groups of 2, 4 and 8 launches sharing those pages.
Steps 59-61 measure CPU time with active or hybrid waits, including 1031 launches.
"""
import argparse
import hashlib
from pathlib import Path
import re
import sys
from typing import NamedTuple

BDF = r"[0-9a-f]{4}:[0-9a-f]{2}:[01][0-9a-f]\.[0-7]"
SEC2 = [
    "GCL_SEC2 kind=1 imem=33536 dmem=25088 slots=2 signature_bytes=384 executed=0",
    "GCL_SEC2 kind=2 imem=18688 dmem=19712 slots=2 signature_bytes=384 executed=0",
]
RELEASE = "GCL_STAGE_RELEASE pages=9495 freed=9495"
FIRMWARE = {"gsp": 38061600, "booter_load": 59768,
            "booter_unload": 39544, "bootloader": 20588}
KERNEL_BAD = re.compile(
    r"\b(?:WARNING|BUG|Oops|AER|IOMMU|IO_PAGE_FAULT|DMAR|panic|Xid|GCL_CE_ERROR|GCL_GR_ERROR)\b|"
    r"Call Trace:|\berror:|(?:gcl_pci|GCL_|NVRM:).*(?:\berror\b(?![= ]0\b)|"
    r"(?<!GCL_VM )failed|timeout|fault|\brc=-?[1-9])", re.I)
SERVICE_BAD = re.compile(r"^(?:STOP:|FAIL(?:ED)?\b|ERROR\b|WARNING:)|"
                         r"\b(?:rc=-?[1-9]|source=fixture|stage_test=[1-9]|lab=1)")

# Minimum step and kernel event in reporting order. The optional
# GCL_ALLOC_DIFF diagnostic is independent of these lifecycle records.
CE_EVENTS = (
    (7, "GCL_CE_INFO"), (7, "GCL_CE_VRAM"), (8, "GCL_PRAMIN"),
    (10, "GCL_CE_CONTEXT"), (11, "GCL_CE_CHANNEL"), (12, "GCL_CE_BIND"),
    (14, "GCL_CE_IMAGE"), (17, "GCL_CE_TRANSFER"), (18, "GCL_CE_STREAM"),
    (21, "GCL_CE_BATCH"), (25, "GCL_CE_SPAN"), (30, "GCL_CE_TLB"),
    (30, "GCL_GR_STAGE"),
)
GR_EVENTS = ("GCL_GR_INFO", "GCL_PRAMIN", "GCL_GR_CONTEXT", "GCL_GR_RUN")
VM_EVENTS = ("GCL_ROOT_ACK", "GCL_VM")
OP_TAGS = tuple(dict.fromkeys(tuple(tag for _, tag in CE_EVENTS) + GR_EVENTS +
                              ("GCL_GR_STREAM", "GCL_GR_BATCH", "GCL_GR_PROGRAM", "GCL_GR_SERIES",
                               "GCL_GR_CHAIN")
                              + VM_EVENTS))
OP_RECORD = re.compile(r"\b(?:GCL_(?:CE|GR)_\w+|" + "|".join(OP_TAGS) + r")\b")
GR_RESIDENT = {55: 1, 56: 2, 57: 4, 58: 8, 59: 8, 60: 8, 61: 8}
GR_WAIT = {59: 'busy', 60: 'hybrid', 61: 'hybrid'}
GR_JOBS = {42: 2, 43: 16, 44: 519, 45: 2, 46: 16, 47: 519, 48: 519, 53: 519, 54: 519,
           **dict.fromkeys(GR_RESIDENT, 519), 61: 1031}
GR_BATCH_DEPTH = {45: 2, 46: 4, 47: 8, 48: 7}
GR_LENGTHS = (1, 127, 128, 129, 1023, 1024, 65, 257)
# CRC32 of all 4 KiB DST pages in submission order, including inactive tails.
GR_DST_CRC = {2: "c77818e8", 16: "a7d30154", 519: "ce2a3de1"}
# Step -> (program ID, instruction count, CRC32 of all 1024 DST words).
GR_PROGRAMS = {49: (0, 1, "5a5aac70"), 50: (1, 8, "38477020"),
               51: (2, 256, "b0b86072"), 52: (3, 7, "72eadef3")}
# Step -> (programs, words per launch, destination CRC32). The chain reports
# final A and B pages, while step 53 covers all destination pages in sequence.
GR_CLIENT_SERIES = {53: (3, 129, "2221315e"), 54: (3, 129, "de7689c5"),
                    **dict.fromkeys(GR_RESIDENT, (3, 129, "de7689c5")), 61: (3, 129, "01af4a51")}
GR_CHAIN_SRC = {**dict.fromkeys((54, *GR_RESIDENT), "549fde87"), 61: "9504d162"}
# GCL_GR_RUN reports the last command length, not the combined payload.
GR_WORDS = {33: 0, 34: 0, 35: 0, 36: 1, 37: 127, 38: 128, 39: 129, 40: 1023, 41: 1024,
            **{step: 129 for step in GR_PROGRAMS},
            **{step: GR_LENGTHS[(jobs-1) % len(GR_LENGTHS)] for step, jobs in GR_JOBS.items()
               if step not in GR_CLIENT_SERIES},
            **{step: words for step, (_, words, _) in GR_CLIENT_SERIES.items()}}


class Stream(NamedTuple):
    jobs: int
    depth: int
    width: int  # pages per lane
    payload: int
    minimum: int
    maximum: int
    striped: int = 0


STREAMS = {
    18: Stream(2, 1, 1, 8192, 4096, 4096),
    19: Stream(16, 1, 1, 20465, 1, 4096),
    20: Stream(1040, 1, 1, 1330225, 1, 4096),
    21: Stream(2, 2, 1, 8192, 4096, 4096),
    22: Stream(16, 8, 1, 20465, 1, 4096),
    23: Stream(1040, 8, 1, 1330225, 1, 4096),
    24: Stream(1040, 7, 1, 1330225, 1, 4096),
    25: Stream(2, 2, 2, 8194, 4097, 4097),
    26: Stream(16, 4, 2, 24565, 1, 8192),
    27: Stream(128, 4, 16, 8388608, 65536, 65536),
    28: Stream(1040, 3, 16, 21632000, 4097, 65536, 1),
    29: Stream(128, 4, 16, 8388608, 65536, 65536, 1),
    30: Stream(4, 2, 2, 32768, 8192, 8192),
    31: Stream(16, 2, 2, 131072, 8192, 8192),
    32: Stream(1040, 2, 2, 8519680, 8192, 8192),
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def one(lines, prefix, required):
    rows = [s for s in lines if s.startswith(prefix)]
    require(len(rows) == 1, f"expected one {prefix} record, got {len(rows)}")
    fields = rows[0].split()
    for field in required.split():
        key = field.split("=")[0] + "="
        require([v for v in fields if v.startswith(key)] == [field], f"expected {field}")
    return rows[0]


def field(row, name, pattern):
    values = [word.partition("=")[2] for word in row.split() if word.startswith(name + "=")]
    require(len(values) == 1 and re.fullmatch(pattern, values[0]), f"invalid {name}: {row}")
    return values[0]


def device(block, addr):
    ident = one(block, "vendor=", f"vendor=10de bdf={addr} profile=2 compute=0")
    device_id = field(ident, "device", r"(?!ffff)[0-9a-f]{4}")
    pci_class = field(ident, "class", r"030[02]00")
    one(block, "boot0=", "chipset=0x172 match=ga102 reads=1 writes=0 compute=0")
    stage = [s for s in block if s.startswith("bdf=") and " fb_bytes=" in s]
    first = one(stage, "bdf=", f"bdf={addr} source=hardware mmio_writes=0")
    reads = int(field(first, "mmio_reads", r"[1-9][0-9]*"))
    rom = None
    if any(row.startswith("rom_checked=") for row in block):
        row = one(block, "rom_checked=", "rom_checked=1 rom_config_writes=0 fwsec_version=3 "
                  "frts_pages=256 fwsec_plans=2 fwsec_started=0")
        images = field(row, "rom_images", r"[1-9][0-9]*")
        imem = field(row, "fwsec_imem", r"[1-9][0-9]*")
        dmem = field(row, "fwsec_dmem", r"[1-9][0-9]*")
        rom = (f"bytes=1048576 config_writes=0 phase=0 images={images} fwsec=3 "
               f"imem={imem} dmem={dmem} rc=0")
    falcon = None
    if any(s.startswith(("sec2_copies=", "fwsec_copies=")) for s in block):
        require(rom, f"{addr} Falcon images without a ROM")
        sec = one(block, "sec2_copies=", "")
        fw = one(block, "fwsec_copies=", "")
        require(sec == "sec2_copies=2 sec2_slots=0,0 sec2_revision=1 sec2_verified=1",
                f"{addr} unexpected SEC2 selection")
        slot = int(field(fw, "fwsec_slot", r"[0-9]{1,2}"))
        rev = int(field(fw, "fwsec_revision", r"[0-9]{1,2}"))
        stride = int(field(fw, "fwsec_stride", r"[1-9][0-9]{0,6}"))
        require(rev < 16 and int(imem) % 256 == 0
                and stride == int(imem) + ((int(dmem) + 255) & ~255)
                and stride <= 1048576 and fw ==
                f"fwsec_copies=2 fwsec_slot={slot} fwsec_revision={rev} "
                f"fwsec_stride={stride} fwsec_verified=1", f"{addr} invalid FWSEC report")
        falcon = rev, slot, stride
    # One 32-bit read per ROM word and one revision read for each Falcon.
    extra = (262144 if rom else 0) + (2 if falcon else 0)
    vga = field(first, "vga_source", "no_display|default|relocated|register")
    require(reads == extra + 8 + int(vga != "no_display"), f"{addr} unexpected MMIO read count")
    one(block, "mask_bits=", "pages=9495 tables=21 payload=9288 boot=7 libos=179 "
        "verified=1 rpc_drafts=2")
    one(block, "bus_master=", "bus_master=0 published=0 started=0 compute=0")
    one(block, "host_put=", "host_put=2 host_rx=0 sec2_headers=2 init_done=0 config_reply=0")
    prior = one(block, "prior_riscv=", "")
    for key in ("prior_riscv", "prior_wpr_lo_set", "prior_wpr_hi_set", "prior_frts", "prior_sb"):
        field(prior, key, r"[0-9]+" if key in ("prior_frts", "prior_sb") else r"[01]")
    one(block, f"bdf={addr} chip=", "chip=ga102 reference=535.113.01")
    for name, size in FIRMWARE.items():
        one(block, f"nvidia/ga102/gsp/{name}-535.113.01.bin ", f"rc=0 bytes={size} format=0")
    one(block, "reference_sha256_mask=", "reference_sha256_mask=0xf reference_match=1")
    one(block, "mode=diagnostic ", "start_authorized=0 owner_gcl=1 boot_display=secondary "
        f"vendor=10de device={device_id} class={pci_class}")
    one(block, "mem_bars=", "headers_mask=0xf")
    one(block, "headers_ok=", "headers_ok=1 authenticated=0 started=0 compute=0")
    channels = 0
    if any(s.startswith("channels=") for s in block):
        row = one(block, "channels=", "channel_verified=1 gpfifo_put=0 root_installed=0")
        channels = int(row.split()[0].split("=")[1])
        require(1 <= channels <= 32, f"{addr} invalid channel count")
        one(block, "channels=", f"channels={channels} channel_pages={11 * channels}")
    return channels, reads, rom, falcon


def engine_report(row, addr, report):
    channels, _, rom, falcon = report
    require(channels and falcon, f"{addr} engine run without channels or Falcon images")
    _, _, stride = falcon
    step = int(field(row, "step", "[1-9]|[1-5][0-9]|6[01]"))
    frts = int(step >= 3)
    imem = int(field(rom, "imem", r"\d+"))
    sizes = [("gsp_imem", imem), ("gsp_dmem", stride - imem)]
    for kind in ("imem", "dmem"):
        sizes.append(("sec2_" + kind, max(int(field(s, kind, r"\d+")) for s in SEC2)))
    expected = f"GCL_ENGINE bdf={addr} step={step}"
    for key, minimum in sizes:
        size = int(field(row, key, r"[1-9][0-9]{0,6}"))
        require(size >= minimum and size % 256 == 0, f"{addr} invalid {key} capacity")
        expected += f" {key}={size}"
    expected += (f" reset={int(step >= 2)} blocks={frts * (stride // 256)} halted={frts} "
                 f"frts_ok={frts} bus_master=0 pending=0 riscv=0 rc=0")
    require(row == expected, f"{addr} unexpected engine result: {row}")
    return frts, step


def validate_ce(row):
    match = re.fullmatch(
        r"GCL_CE_INFO count=([1-9][0-9]?) engine=(0|[1-9][0-9]?) "
        r"runlist=(0|[1-9][0-9]{0,2}) methods=([1-9][0-9]{0,4}) scheduled=0 rc=0", row)
    require(match, "malformed CE discovery or unexpected scheduling")
    count, engine, runlist, methods = map(int, match.groups())
    require(count <= 10 and engine < 10 and runlist <= 255 and methods <= 65536,
            "out-of-range CE discovery")
    return engine, methods


def validate_stream(row, step):
    # Each job advances the 512-entry GPFIFO once and checks the entire
    # destination span, including bytes outside the requested payload.
    jobs, _, width, payload, minimum, maximum, _ = STREAMS[step]
    wait = int(field(row, "wait_ns", "[1-9][0-9]{0,9}"))
    elapsed = int(field(row, "elapsed_ns", "[1-9][0-9]{0,9}"))
    require(wait <= elapsed <= 5_000_000_000, "invalid CE wait or total duration")
    require(row == (f"GCL_CE_STREAM jobs={jobs} wraps={jobs//512} payload={payload} "
                    f"checked={4096*jobs*width} min={minimum} max={maximum} wait_ns={wait} "
                    f"elapsed_ns={elapsed} rc=0"),
            "wrong CE stream profile or incomplete verification")
    return jobs


def validate_span(row, step):
    profile = STREAMS[step]
    # Count commands crossing at least one boundary, not the boundaries
    # themselves. A range ending exactly on a boundary does not cross it.
    src = mid = dst = profile.jobs
    if step == 26:
        lengths = (1, 2, 3, 7, 15, 31, 63, 127, 255, 511, 1023, 2047, 4095, 4096, 4097, 8192)
        src, mid, dst = (sum(min(start, 8192 - n) + n > 4096 for n in lengths)
                         for start in (4095, 4094, 4093))
    require(row == (f"GCL_CE_SPAN pages={profile.width} striped={profile.striped} "
                    f"src_cross={src} mid_cross={mid} dst_cross={dst} rc=0"),
            "wrong CE span width, striping or page crossings")


def validate_ce_ops(rows, step):
    engine, methods = validate_ce(rows[0])
    if step >= 10:
        # mapped=1 is the IOMMU mapping of the system-memory fault buffer.
        # GPU mappings are counted separately by GCL_ROOT_ACK.
        require(one(rows, "GCL_CE_CONTEXT ", "") ==
                (f"GCL_CE_CONTEXT ramin=4096 userd=4096 pdb=1 put=0 methods={methods} "
                 "mapped=1 submitted=0 rc=0"), "invalid CE context or unexpected submission")
    scheduled = int(step >= 15)
    submitted = int(step >= 16)
    depth = STREAMS[step].depth if step >= 18 else 1
    data_pages = depth * (STREAMS[step].width if step >= 18 else 1)
    # One pin holds all VRAM transfer pages. The two other pins are for
    # RAMIN and USERD. Guards separate whole spans, not individual pages.
    pinned = 3 if step >= 17 else 2
    vram_pages = 2 + data_pages if step >= 17 else 2
    mapped_pages = 3 + 3 * data_pages if step >= 17 else (5 if step >= 14 else 0)
    guards = 4 + 3 * depth if step >= 17 else 6
    checked_bytes = 4096 * data_pages * submitted
    if step >= 11:
        require(one(rows, "GCL_CE_CHANNEL ", "") ==
                "GCL_CE_CHANNEL class=c56f chid=0 alloc=1 freed=1 alloc_bytes=392 "
                f"free_bytes=16 bound={int(step>=12)} scheduled={scheduled} rc=0",
                "incomplete CE channel lifecycle or unexpected binding or scheduling")
    if step >= 12:
        obj = int(step >= 13)
        require(one(rows, "GCL_CE_BIND ", "") ==
                (f"GCL_CE_BIND engine={engine} bind_bytes=28 object={obj} alloc_bytes={40*obj} "
                 f"freed={obj} free_bytes={16*obj} submitted={submitted} rc=0"),
                "CE binding, object allocation or release mismatch")
    jobs = validate_stream(one(rows, "GCL_CE_STREAM ", ""), step) if step >= 18 else submitted
    if step >= 14:
        cursor = jobs % 512
        require(one(rows, "GCL_CE_IMAGE ", "") ==
                (f"GCL_CE_IMAGE pages={mapped_pages} guards={guards} root=1 "
                 f"scheduled={scheduled} stopped={scheduled} "
                 f"put={cursor} get={cursor} fence={submitted} checked={checked_bytes} rc=0"),
                "CE image, scheduling, completion or byte count mismatch")
    if step >= 17:
        require(one(rows, "GCL_CE_TRANSFER ", "") ==
                (f"GCL_CE_TRANSFER legs={2*jobs} fences={2*jobs} "
                 f"readback={checked_bytes} restored={checked_bytes} rc=0"),
                "incomplete CE round trip, readback or restoration")
    if step >= 21:
        groups = (jobs + depth - 1) // depth
        # A ring boundary inside a group splits its entries, not the kick.
        split = sum(boundary % depth != 0 for boundary in range(512, jobs, 512))
        require(one(rows, "GCL_CE_BATCH ", "") ==
                (f"GCL_CE_BATCH depth={depth} groups={groups} kicks={groups} "
                 f"split={split} tail={jobs%depth} rc=0"),
                "wrong CE batch depth, kick count, split count or tail")
    if step >= 25:
        validate_span(one(rows, "GCL_CE_SPAN ", ""), step)
    if step >= 30:
        # Alternate mappings only between completed groups.
        swaps = groups - 1
        require(one(rows, "GCL_CE_TLB ", "") ==
                (f"GCL_CE_TLB swaps={swaps} issued={swaps} ack={swaps} retired={swaps} "
                 f"active={swaps%2} scope=sys rc=0"), "incomplete SYS TLB invalidation or retirement")
        # The private GR tree contributes no mappings to the live CE root.
        require(one(rows, "GCL_GR_STAGE ", "") ==
                "GCL_GR_STAGE pages=13 mapped=8 text=512 words=1024 checked=53248 "
                "published=0 submitted=0 rc=0", "invalid GR staging or unexpected publication")
    return mapped_pages, vram_pages, pinned


def gr_layout(sizes):
    """Reconstruct GR context backing and active mappings in 4 KiB pages."""
    pa = va = pages = 0
    largest = 1
    # MAIN, PATCH, BUNDLE, PAGEPOOL, ATTRIBUTE, RTV, FECS, ACCESS_MAP.
    # The second context needs its own access map, MAIN and PATCH.
    for i in (0, 1, 2, 3, 4, 5, 6, 7, 7, 0, 1):
        size = sizes[i]
        if not size and i in (5, 6):
            continue
        require(0 < size < 1 << 32, "invalid GR context size")
        n = (size + 4095) // 4096
        if i == 0:
            n += 64
            size = n * 4096
        align = 512 if size >= 2 << 20 else 16 if size >= 65536 else 1
        va_align = 1 << (n - 1).bit_length() if i == 4 else align
        pa = (pa + align - 1) // align * align + n
        va = (va + va_align - 1) // va_align * va_align + n
        largest = max(largest, align)
        pages += n
    reserved = (pa + largest - 1) * 4096
    require(reserved <= 256 << 20 and va * 4096 <= 512 << 20, "oversized GR context")
    return reserved, pages


def gr_stream_tag(step):
    if step in GR_CHAIN_SRC:
        return "GCL_GR_CHAIN"
    if step in GR_CLIENT_SERIES:
        return "GCL_GR_SERIES"
    return "GCL_GR_BATCH" if step in GR_BATCH_DEPTH else "GCL_GR_STREAM"


def validate_gr_stream(rows, step, elapsed, depth, kicks):
    jobs = GR_JOBS[step]
    tag = gr_stream_tag(step)
    row = one(rows, tag + " ", "")
    low, high, total = (int(field(row, key, "[1-9][0-9]{0,9}"))
                        for key in ("min_ns", "max_ns", "total_ns"))
    # One timing sample per doorbell, even for an incomplete final group.
    # Both extrema must occur. A single kick requires low == high == elapsed.
    require(low <= high and low*(kicks-1) + high <= elapsed <= high*(kicks-1) + low
            and elapsed <= total <= 2_000_000_000, "inconsistent GR stream durations")
    prefix = f"{tag} jobs={jobs} done={jobs} "
    if step in GR_CLIENT_SERIES:
        programs, length, crc = GR_CLIENT_SERIES[step]
        words = length * jobs
        prefix += f"programs={programs} "
    else:
        cycles, tail = divmod(jobs, len(GR_LENGTHS))
        words = cycles * sum(GR_LENGTHS) + sum(GR_LENGTHS[:tail])
        crc = GR_DST_CRC[jobs]
    if step in GR_BATCH_DEPTH:
        prefix += f"depth={depth} "
    prefix += f"kicks={kicks} wraps={jobs//512} "
    if step in GR_BATCH_DEPTH:
        # A batch ending exactly at the boundary wraps without a split.
        split = sum(first % 512 + min(depth, jobs-first) > 512
                    for first in range(0, jobs, depth))
        prefix += f"split={split} tail={jobs%depth} "
    prefix += f"words={words} min_ns={low} max_ns={high} total_ns={total} "
    if step in GR_CHAIN_SRC:
        prefix += f"src_crc32={GR_CHAIN_SRC[step]} "
    require(row == f"{prefix}dst_crc32={crc} rc=0", "wrong GR stream accounting")
    return total


def validate_gr(rows, step):
    info = re.fullmatch(
        r"GCL_GR_INFO engine=1 runlist=(0|[1-9][0-9]{0,2}) methods=([1-9][0-9]{0,4}) "
        r"sizes=((?:(?:0|[1-9][0-9]{0,9}),){7}(?:0|[1-9][0-9]{0,9})) "
        r"bytes=([1-9][0-9]{0,8}) pages=([1-9][0-9]{0,4}) rc=0", rows[0])
    require(info and int(info[1]) <= 255 and int(info[2]) <= 65536, "bad GR discovery")
    reserved, pages = gr_layout(tuple(map(int, info[3].split(","))))
    require((reserved, pages) == (int(info[4]), int(info[5])), "wrong GR backing or page count")
    golden, compute = int(step >= 34), int(step >= 35)
    require(one(rows, "GCL_GR_CONTEXT ", "") ==
            (f"GCL_GR_CONTEXT golden={golden} compute={compute} enabled={compute} "
             f"disabled={compute} freed={golden+compute} restored=1 rc=0"),
            "incomplete GR context lifecycle")
    run = one(rows, "GCL_GR_RUN ", "")
    words = GR_WORDS[step]
    jobs = GR_JOBS.get(step, int(words > 0))
    depth = GR_RESIDENT.get(step, GR_BATCH_DEPTH.get(step, 1))
    kicks = (jobs + depth - 1) // depth
    # Resident slots share A/B. Each maps only push, signal, CB0 and QMD.
    # Verify the full image on each kick, including slots unused in the tail.
    extra_pages = (4 if step in GR_RESIDENT else 6) * (depth - 1)
    cursor = jobs % 512
    release = 0x9c310086 + jobs - 1 if jobs else 0
    if step in GR_PROGRAMS or step in GR_CLIENT_SERIES:
        # A single mapped read-only bytecode page, also reused across the series.
        extra_pages += 1
    if step in GR_PROGRAMS:
        program, instructions, crc = GR_PROGRAMS[step]
        release += program
        require(one(rows, "GCL_GR_PROGRAM ", "") ==
                (f"GCL_GR_PROGRAM id={program} instructions={instructions} registers=23 "
                 f"text=2048 cb0=384 dst_crc32={crc} rc=0"), "incorrect GR program or output")
    checked = (14 + extra_pages) * 4096 * kicks
    if step in GR_CHAIN_SRC:
        # A and B stay on the GPU between submissions. Only the final kick
        # includes their two complete pages in the host verification count.
        checked -= (kicks - 1) * 2 * 4096
    if step in GR_RESIDENT:
        # Count resident OPS separately, once per program rather than per kick.
        checked -= kicks * 4096
        extra_pages += 2
        require(one(rows, "GCL_GR_RESIDENT ", "") ==
                "GCL_GR_RESIDENT pages=3 uploaded=12288 verified=12288 rc=0",
                "wrong resident bytecode page count or readback")
    elapsed = int(field(run, "elapsed_ns", "0|[1-9][0-9]{0,9}"))
    require((0 < elapsed <= 2_000_000_000 if jobs else elapsed == 0) and
            run == (f"GCL_GR_RUN words={words} put={cursor} get={cursor} "
                    f"release={release:08x} checked={checked} elapsed_ns={elapsed} rc=0"),
            "wrong GR dispatch, RELEASE0, byte count or duration")
    if step in GR_JOBS:
        total = validate_gr_stream(rows, step, elapsed, depth, kicks)
        if step in GR_WAIT:
            policy = GR_WAIT[step]
            naps = kicks if policy == "hybrid" else 0
            row = one(rows, "GCL_GR_WAIT ", "")
            cpu = int(field(row, "cpu_ns", "[1-9][0-9]{0,9}"))
            require(cpu <= total + 1_000_000 and
                    row == f"GCL_GR_WAIT policy={policy} cpu_ns={cpu} naps={naps} rc=0",
                    "wrong GR wait policy, nap count or CPU time")
        if step in GR_CHAIN_SRC or (step == 53 and any(row.startswith("GCL_GR_TIMING ") for row in rows)):
            timing = re.fullmatch(
                r"GCL_GR_TIMING vram=([01]) spin_us=(24|80) prepare_ns=([1-9]\d*) "
                r"submit_ns=([1-9]\d*) wait_ns=([1-9]\d*) check_ns=([1-9]\d*) "
                r"polls=([1-9]\d*) sleeps=(0|[1-9]\d*) rc=0",
                one(rows, "GCL_GR_TIMING ", ""))
            require(timing, "invalid timing profile")
            vram, spin, prepare, submit, wait, check, polls, sleeps = map(int, timing.groups())
            if step in GR_CHAIN_SRC:
                require((vram, spin) == (1, 80), "wrong GR chain timing profile")
            require(submit + wait == elapsed and prepare + elapsed + check <= total
                    and polls >= kicks and sleeps * 10000 <= wait + 1000 * sleeps,
                    "inconsistent timing totals")
    return 9 + extra_pages + pages


def validate_cycle(kernel, addr, step, stride, first, vga):
    """Match the selected device, startup/teardown ordering and final readback."""
    expected = list(GR_EVENTS) if step in GR_WORDS else [
        tag for minimum, tag in CE_EVENTS if step >= minimum]
    if step in GR_JOBS:
        expected.append(gr_stream_tag(step))
        if step in GR_CHAIN_SRC or (step == 53 and "GCL_GR_TIMING " in kernel):
            expected.append("GCL_GR_TIMING")
        if step in GR_RESIDENT:
            expected.append("GCL_GR_RESIDENT")
        if step in GR_WAIT:
            expected.append("GCL_GR_WAIT")
    elif step in GR_PROGRAMS:
        expected.append("GCL_GR_PROGRAM")
    if step >= 6:
        expected.extend(VM_EVENTS)
    if step >= 5:
        expected.extend(("GCL_LIVE", "GCL_LOAD", "GCL_STOP", "GCL_MMU"))
    elif step == 4:
        expected.append("GCL_STOP")
    marker = f"gcl_pci {addr}: "
    rows = []
    for line in kernel.splitlines():
        if OP_RECORD.search(line) or re.search(r"\bGCL_(?:LIVE|LOAD|STOP|MMU)\b", line):
            event = re.search(fr"\bgcl_pci ({BDF}): (GCL_.*)$", line)
            require(event and event[1] == addr, "unexpected GSP device")
            rows.append(event[2])
    if rows and rows[0].startswith("GCL_GR_TLB "):
        tlb = rows.pop(0)
        require(step in GR_WAIT and kernel.count("GCL_GR_TLB") == 1 and
                0 <= kernel.find("GCL_DMA_CHECK ") < kernel.index(tlb) < kernel.find("GCL_SEQ_END "),
                "wrong GR invalidate order")
        word = r"(0x[0-9a-f]{16})"
        match = re.fullmatch("GCL_GR_TLB scope=sys issued=1 idle=1 " +
                             " ".join(key + "=" + word for key in
                                      ("image", "context", "root", "flush", "methods")), tlb)
        require(match, "bad GR invalidate evidence")
        spans = []
        for address, pages in zip(match.groups(), (43, 257, 1, 1, 5)):
            base = int(address, 16)
            end = base + pages * 4096
            require(base and not base % 4096 and end <= 1 << 47 and
                    all(end <= lo or base >= hi for lo, hi in spans), "invalid GR DMA ranges")
            spans.append((base, end))
    require([row.partition(" ")[0] for row in rows] == expected, "incomplete GSP lifecycle")
    if step < 4:
        return
    require(kernel.rfind("GCL_FALCON ") < kernel.index(rows[0]) and
            kernel.index(rows[-1]) < kernel.index("GCL_WPR "), "GSP records out of order")
    lifecycle = [s for s in kernel.splitlines()
                 if re.search(r"\bGCL_(?:FLUSH|SEQ_END)\b", s)]
    require(len(lifecycle) == (3 if step >= 5 else 2) and
            all(marker in s for s in lifecycle), "missing or foreign DMA lifecycle")
    bind, clear = lifecycle[0], lifecycle[-1]
    if step in GR_WAIT:
        proof = [s for s in kernel.splitlines() if "GCL_DMA_CHECK " in s]
        require(len(proof) == 1 and proof[0].endswith(
            marker + "GCL_DMA_CHECK root=1 flush=1 image=43 context=257")
            and kernel.index(bind) < kernel.index(proof[0]) < kernel.index(rows[0]),
            "missing or invalid DMA check before GR")
    require(re.fullmatch(r"GCL_FLUSH bound=1 prior_present=[01] prior_mapped=[01] verified=1",
                         bind.split(marker)[-1]) and
            clear.endswith(marker + "GCL_FLUSH cleared=1 bus_master=0 pending=0"),
            "invalid PFB flush page")
    require(kernel.rfind("GCL_FALCON ") < kernel.index(bind) < kernel.index(rows[0]) and
            kernel.index("GCL_WPR ") < kernel.index(clear) < kernel.index("GCL_ENGINE "),
            "invalid DMA lifetime")
    if step >= 5:
        seq = lifecycle[1]
        require(seq.endswith(marker + "GCL_SEQ_END commands=417 runs=1 op=8 reg=00000000") and
                kernel.index(bind) < kernel.index(seq) < kernel.index(rows[0]),
                "missing cold boot program")
    if step >= 8:
        patterns, checked, restored = (2, 16384, 8192) if step >= 9 else (0, 0, 0)
        flushes = 4 if step >= 10 else 3 * int(step == 9)
        require(one(rows, "GCL_PRAMIN ", "") ==
                (f"GCL_PRAMIN pages=2 bytes=8192 stable=1 patterns={patterns} "
                 f"checked={checked} restored={restored} window=1 flushes={flushes} scheduled=0 rc=0"),
                "inconsistent PRAMIN access, verification or restoration")
    mapped_pages = 0
    if step in GR_WORDS:
        mapped_pages = validate_gr(rows, step)
    elif step >= 7:
        mapped_pages, vram_pages, pinned = validate_ce_ops(rows, step)
    if step >= 6:
        # The live R535 path additionally requires complete echoed controls.
        require(one(rows, "GCL_ROOT_ACK ", "") ==
                f"GCL_ROOT_ACK set_bytes=56 unset_bytes=32 mapped_pages={mapped_pages}",
                "invalid root reply lengths or mappings")
        require(one(rows, "GCL_VM ", "") ==
                "GCL_VM failed=0 sent=3ff ok=3ff checks=3 entries=4 flags=1 "
                "rpc=0 rm=0 fn=0 len=0 seq=0,0 rc=0 post=0",
                "incomplete VM setup, revocation or post-check")
    stop = one(rows, "GCL_STOP ", "")
    used = int(field(stop, "started", "[01]"))
    require(stop == (f"GCL_STOP action={2 if step >= 5 else 4} phase=100 blocks={used*150} "
                     f"halted={used} mbox=0 sb_blocks={stride//256} sb_halted=1 sb_mbox=0 "
                     f"sb_status=0 wpr_hi=00000000 riscv=0 ack={int(step>=5)} "
                     f"started={used} sb_started=1 drain=0 rc=0"), "invalid firmware stop")
    if step < 5:
        return
    end = vga & ~0x1ffff
    require(first > 0 and first + (1 << 20) < end, "invalid firmware reservation")
    lo = (first + (1 << 20)) >> 8
    hi = (end - (1 << 17)) >> 8
    require(one(rows, "GCL_LOAD ", "") ==
            (f"GCL_LOAD phase=100 blocks=229 halted=1 mbox=0 wpr={lo:08x},{hi:08x} "
                        "riscv=1 started=1"), "invalid SEC2 load")
    live = one(rows, "GCL_LIVE ", "phase=9 launch=1 init=1 config=1 unloading=1 ack=1 stopped=1 rc=0")
    rx = int(field(live, "rx", r"[1-9]\d{0,9}"))
    inner = int(field(live, "len", "32|40") == "40")
    if step in GR_WORDS:
        tx = {33: 17, 34: 25}.get(step, 33)
    else:
        tx = 23 if step >= 15 else {5: 4, 6: 14, 11: 18, 12: 19, 13: 21, 14: 21}.get(step, 16)
    one(rows, "GCL_LIVE ", f"tx={tx} cmd={tx},{tx} last=2f result=0 seq={rx-1},{inner} detail=0")
    field(live, "private", "0|ffffffff")
    put, get = map(int, field(live, "msg", r"\d{1,2},\d{1,2}").split(","))
    require(put == get < 63 and tx <= rx < 1 << 32, "undrained response ring or short RX")
    count = int(field(live, "usable", r"[1-9]\d?"))
    gpcs = bin(int(field(live, "gpc", "[0-9a-f]{1,8}"), 16)).count("1")
    require(count <= int(field(live, "regions", r"[1-9]\d?")) <= 16 and
            gpcs <= int(field(live, "tpcs", r"[1-9]\d*")) <= 32 * gpcs,
            "missing static config or RPC traffic")
    mmu = one(rows, "GCL_MMU ", f"regions={count} pte_checked=1 published=0 rc=0")
    usable = int(field(mmu, "usable", r"[1-9]\d*"))
    free = int(field(mmu, "free", r"\d+"))
    require(usable % 4096 == 0 and free + 4096 == usable <= first,
            "incorrect trial allocation")
    if 7 <= step < 33:
        # All temporary pins must be gone before the separate one-page
        # MMU trial. Derive all three counters from that same map.
        reserved = 4096 * vram_pages
        require(reserved <= usable <= 1 << 37 and one(rows, "GCL_CE_VRAM ", "") ==
                (f"GCL_CE_VRAM pages={vram_pages} bytes={reserved} free_before={usable} "
                 f"free_held={usable-reserved} free_after={usable} pinned_busy={pinned} "
                 f"written={int(step>=9)} rc=0"),
                "inconsistent CE reservation, pinning or release")


def validate(service, kernel, digest):
    lines = [s.strip() for s in service.splitlines()]
    for line in lines:
        # systemd's mixed-case unit-file reload notices are not kernel warnings.
        require(not SERVICE_BAD.search(line), line)
        require(not OP_RECORD.search(line), "kernel record in service log")
    starts = [s for s in lines if s.startswith("BEGIN ")]
    require(1 <= len(starts) <= 2, "expected one or two BEGIN records")
    devices = []
    for line in starts:
        info = re.fullmatch(fr"BEGIN pci=({BDF}) kernel=\S+ other_devices=(\d+)", line)
        require(info and info[1] not in devices, f"bad or duplicate BEGIN: {line}")
        devices.append(info[1])

    def phase(name):
        return f"GCL_INDEPENDENT phase={name} nvidia=0 nouveau=0 gcl_direct=0 sha256={digest}"

    markers = ("BEGIN ", "GCL_INDEPENDENT", "PASS ", "RESTORE ", "Finished with result:",
               "Main processes terminated with:")
    expected = starts + [phase("before"), phase("bound")]
    for addr, line in zip(devices, starts):
        count = line.rsplit("=", 1)[1]
        expected.append(f"PASS bound pci={addr} owner=gcl_pci others_unchanged={count} compute=0")
    expected.append(phase("verified"))
    expected.extend(f"RESTORE pci={addr} owner=nvidia gdm=active rc=0" for addr in devices)
    expected += ["Finished with result: success",
                 "Main processes terminated with: code=exited, status=0/SUCCESS"]
    actual = [s for s in lines if s.startswith(markers)]
    require(actual == expected, "wrong SHA, independent phases, owner, restore or service result")
    indexes = [i for i, line in enumerate(lines) if line.startswith("vendor=")]
    require(len(indexes) == len(devices) and lines.index(phase("bound")) < indexes[0],
            "missing or misplaced GPU report")
    indexes.append(next(i for i, line in enumerate(lines) if line.startswith("PASS ")))
    reports = {}
    for i, addr in enumerate(devices):
        reports[addr] = device(lines[indexes[i]:indexes[i + 1]], addr)
    rom_count = sum(s.startswith("rom_checked=") for s in lines)
    require(rom_count in (0, len(devices)) and
            rom_count == sum(bool(item[2]) for item in reports.values()),
            "incomplete or misplaced ROM reports")
    new_count = sum(bool(item[3]) for item in reports.values())
    require(new_count in (0, len(devices)) and all(
        sum(s.startswith(key) for s in lines) == new_count
        for key in ("sec2_copies=", "fwsec_copies=")), "incomplete or misplaced Falcon reports")
    routes = [s for s in lines if s.startswith("route ")]
    require(len(routes) == (2 if len(devices) == 2 else 0), "unexpected route count")
    if len(devices) == 2:
        reads = sum(item[1] for item in reports.values())
        one(lines, "mode=peer_owned ", f"bdf={devices[0]} peer_bdf={devices[1]} "
            f"binding_changed=1 mmio={reads} dma=0 compute=0")
        for a, b in (devices, devices[::-1]):
            one(routes, f"route requester={a} ", f"provider={b} peer_memory=0 "
                "host_fallback=0 transfer=NOT_RUN")

    engine = [s for s in service.splitlines() if re.search(r"\bGCL_ENGINE\b", s)]
    frts = 0
    step = 0
    require("GCL_STAGE_QUARANTINE" not in kernel and "GCL_ENGINE_QUARANTINE" not in kernel
            and "GCL_ENGINE_FAIL" not in kernel and "RECOVERY pci=" not in service,
            "driver required recovery")
    if engine:
        pos = indexes[-1] - 1
        require(len(engine) == 1 and lines[pos] == engine[0] and
                not any(s.startswith(("route ", "mode=peer_owned ")) for s in lines[pos:]),
                "duplicate or misplaced engine report")
        frts, step = engine_report(engine[0], devices[0], reports[devices[0]])
    stride = reports[devices[0]][3][2] if frts else 0
    first = vga = 0

    # The operation installs exactly 1 MiB at the top of usable VRAM.
    # A successful hand-back also requires a fresh read of a clear WPR2.
    wpr = [s for s in kernel.splitlines() if "GCL_WPR " in s]
    require(len(wpr) == frts, "missing or unexpected WPR readback")
    if frts:
        stage = one(lines, f"bdf={devices[0]} source=hardware ", "")
        vga = int(field(stage, "vga_start", r"[1-9][0-9]*"))
        end = vga & ~0x1ffff
        require(end > 1 << 20, "bad VGA reservation")
        first = int(field(stage, "first_reserved", r"[1-9][0-9]*"))
        cleanup = "normal_unload=1" if step >= 4 else "flr=0"
        expected = (f"gcl_pci {devices[0]}: GCL_WPR lo={(end - (1 << 20)) >> 8:08x} "
                    f"hi={(end - (1 << 17)) >> 8:08x} {cleanup} after=00000000")
        require(wpr[0].endswith(expected) and
                kernel.rfind("GCL_FALCON ") < kernel.index("GCL_WPR ") < kernel.index("GCL_ENGINE "),
                "wrong FRTS bounds, ordering or cleanup")
    validate_cycle(kernel, devices[0], step, stride, first, vga)
    # Different PCI functions may interleave probe and remove events.
    events = {addr: [] for addr in devices}
    for line in kernel.splitlines():
        require(not KERNEL_BAD.search(line), line)
        if re.search(r"\bGCL_(?:SEC2|ROM|REVISIONS|FALCON|ENGINE|STAGE_RELEASE|CHANNEL_RELEASE)\b", line):
            event = re.search(fr"\bgcl_pci ({BDF}): (GCL_.*)$", line)
            require(event and event[1] in events, f"unmatched PCI event: {line}")
            if event[2].startswith("GCL_ENGINE "):
                require(all(rows and rows[-1].startswith("GCL_FALCON ") for rows in events.values()),
                        "engine operation outside the live snapshot interval")
            events[event[1]].append(event[2])
    total = 0
    for addr, (n, _, rom, falcon) in reports.items():
        rom_events = [one(events[addr], "GCL_ROM ", rom)] if rom else []
        if falcon:
            rev, slot, stride = falcon
            revisions = one(events[addr], "GCL_REVISIONS ", "")
            ucode = int(field(revisions, "ucode", r"[1-9][0-9]?"))
            mask = int(field(revisions, "versions", r"[1-9a-f][0-9a-f]{0,3}"), 16)
            slots = int(field(rom_events[0], "slots", r"[1-9][0-9]?"))
            one(rom_events, "GCL_ROM ", f"header={44 + 384 * slots}")
            require(ucode <= 16 and slots == bin(mask).count("1") and mask & (1 << rev)
                    and slot == bin(mask & ((1 << rev) - 1)).count("1"),
                    f"{addr} incompatible FWSEC signature selection")
            rom_events += [f"GCL_REVISIONS sec2=1 fwsec={rev} ucode={ucode} "
                           f"versions={mask:x} slots={slots}",
                           f"GCL_FALCON sec2_slots=0,0 fwsec_slot={slot} stride={stride} "
                           "verified=4 executed=0"]
        channels = [f"GCL_CHANNEL_RELEASE channels={n} freed={n * 11}"] if n else []
        operation = engine if addr == devices[0] else []
        require(events[addr] == SEC2 + rom_events + operation + channels + [RELEASE],
                f"{addr}: incorrect firmware, engine or release records: {events[addr]}")
        total += 9495 + n * 11
    return len(devices), sum(item[0] for item in reports.values()), total, frts, step


def self_test(service, kernel, digest):
    mutations = [
        (digest, "0" * 64 if digest != "0" * 64 else "1" * 64),
        ("phase=before", "phase=bound"), ("nvidia=0", "nvidia=1"),
        ("vendor=10de", "vendor=1002"), ("device=", "device=ffff"),
        ("class=030", "class=040"), ("bdf=", "bdf=invalid"),
        ("source=hardware", "source=fixture"), ("owner_gcl=1", "owner_gcl=0"),
        ("owner=gcl_pci", "owner=nouveau"), ("owner=nvidia", "owner=none"),
        ("host_rx=0", "host_rx=1"), ("published=0", "published=1"),
        ("reference_match=1", "reference_match=0"), ("status=0/SUCCESS", "status=1/FAILURE"),
        ("Finished with result: success", "Finished with result: failed"),
    ]
    cases = [(service.replace(old, new, 1), kernel) for old, new in mutations]
    for old, new in [(SEC2[0], SEC2[1]), ("executed=0", "executed=1"),
                     ("freed=9495", "freed=9494"), (RELEASE, "")]:
        cases.append((service, kernel.replace(old, new, 1)))
    if "GCL_CHANNEL_RELEASE" in kernel:
        cases.append((service, kernel.replace("GCL_CHANNEL_RELEASE", "omitted", 1)))
    if "GCL_ROM " in kernel:
        rom_line = next(s for s in service.splitlines() if s.startswith("rom_checked="))
        rom_event = next(s for s in kernel.splitlines() if "GCL_ROM " in s)
        for old, new in [("rom_checked=", "omitted="), ("rom_config_writes=0", "rom_config_writes=1"),
                         ("fwsec_imem=", "fwsec_imem=9"), ("fwsec_dmem=", "fwsec_dmem=9"),
                         ("frts_pages=256", "frts_pages=255"), ("fwsec_plans=2", "fwsec_plans=1"),
                         ("fwsec_started=0", "fwsec_started=1")]:
            cases.append((service.replace(rom_line, rom_line.replace(old, new, 1), 1), kernel))
        cases.append((service.replace("mmio_reads=", "mmio_reads=9", 1), kernel))
        for old, new in [("GCL_ROM ", "ignored "), ("phase=0", "phase=1"),
                         ("config_writes=0", "config_writes=1"), ("rc=0", "rc=1")]:
            cases.append((service, kernel.replace(rom_event, rom_event.replace(old, new, 1), 1)))
    if "GCL_FALCON " in kernel:
        for key in ("sec2_copies", "sec2_slots", "sec2_revision", "sec2_verified",
                    "fwsec_copies", "fwsec_slot", "fwsec_revision", "fwsec_stride", "fwsec_verified"):
            cases.append((service.replace(key + "=", key + "=9", 1), kernel))
        for prefix, keys in [("GCL_REVISIONS ", ("sec2", "fwsec", "ucode", "versions", "slots")),
                             ("GCL_FALCON ", ("sec2_slots", "fwsec_slot", "stride", "verified", "executed"))]:
            event = next(s for s in kernel.splitlines() if prefix in s)
            for bad in ["", event + "\n" + event] + [
                    event.replace(key + "=", key + "=invalid", 1) for key in keys]:
                cases.append((service, kernel.replace(event, bad, 1)))
        cases.append((re.sub(r"mmio_reads=\d+", "mmio_reads=262153", service, count=1), kernel))
        # A mutually consistent, but wrong, slot must still fail the mask check.
        bad_slot = (int(re.search(r"fwsec_slot=(\d+)", service)[1]) + 1) % 16
        cases.append(tuple(re.sub(r"fwsec_slot=\d+", f"fwsec_slot={bad_slot}", log, count=1)
                           for log in (service, kernel)))
        cases.append((service, re.sub(r"versions=[0-9a-f]+", "versions=0", kernel, count=1)))
    if "GCL_WPR " in kernel:
        for old, new in [("GCL_WPR ", "omitted "), ("lo=", "lo=f"), ("hi=", "hi=f"),
                         ("flr=0" if "flr=0" in kernel else "normal_unload=1", "invalid=1"), ("after=00000000", "after=00000001")]:
            line = next(s for s in kernel.splitlines() if "GCL_WPR " in s)
            cases.append((service, kernel.replace(line, line.replace(old, new, 1), 1)))
    if "GCL_ENGINE " in service:
        row = next(s for s in service.splitlines() if s.startswith("GCL_ENGINE "))
        event = next(s for s in kernel.splitlines() if "GCL_ENGINE " in s)
        for bad in ("", row + "\n" + row):
            cases.append((service.replace(row, bad, 1), kernel))
        for bad in ("", event + "\n" + event):
            cases.append((service, kernel.replace(event, bad, 1)))
        cases.append((row + "\n" + service.replace(row, "", 1), kernel))
        cases.append((service, event + "\n" + kernel.replace(event, "", 1)))
        cases.append((service, kernel.replace(event, "", 1) + "\n" + event))
        capacity = int(field(row, "gsp_imem", r"\d+"))
        other = row.replace(f"gsp_imem={capacity}", f"gsp_imem={capacity + 256}")
        cases.append((service, kernel.replace(row, other, 1)))
        # Matching logs must still describe a valid operation, including the first GPU's stride.
        devices = re.findall(r"BEGIN pci=(\S+)", service)
        bad_fields = {"step": 0, "blocks": int(field(row, "blocks", r"\d+")) + 1,
                      "bdf": devices[1] if len(devices) > 1 else "invalid"}
        for key in ("gsp_imem", "gsp_dmem", "sec2_imem", "sec2_dmem"):
            bad_fields[key] = 256 if key.startswith("sec2_") else 1
        for key in ("reset", "halted", "frts_ok", "bus_master", "pending", "riscv", "rc"):
            bad_fields[key] = 1 - int(field(row, key, "[01]"))
        for key, value in bad_fields.items():
            bad = re.sub(rf"\b{key}=\S+", f"{key}={value}", row)
            cases.append((service.replace(row, bad, 1), kernel.replace(row, bad, 1)))
    op_tags = tuple(tag + " " for tag in OP_TAGS)
    if "GCL_GR_CHAIN " in kernel:
        op_tags += ("GCL_GR_TIMING ", "GCL_GR_RESIDENT ", "GCL_GR_WAIT ")
    for tag in ("GCL_LIVE ", "GCL_STOP ", "GCL_LOAD ", "GCL_MMU ", "GCL_FLUSH ", "GCL_SEQ_END ") + op_tags:
        for line in kernel.splitlines():
            if tag not in line:
                continue
            for value in ("", line + "\n" + line, line.replace(tag, "bad ")):
                cases.append((service, kernel.replace(line, value, 1)))
            if tag in op_tags:
                for token in line.partition(tag)[2].split():
                    key = token.partition("=")[0]
                    bad = line.replace(" " + token, f" {key}=invalid", 1)
                    cases.append((service, kernel.replace(line, bad, 1)))
            for key in ("init", "config", "stopped", "sb_halted", "ack", "wpr_hi", "sb_status",
                        "drain", "blocks", "riscv", "pte_checked", "free", "published",
                        "commands", "runs", "op", "verified", "cleared", "bound"):
                if f" {key}=" in line:
                    cases.append((service, kernel.replace(line, line.replace(f" {key}=", f" {key}=9"), 1)))
    for error in ("GCL_STAGE_QUARANTINE", "GCL_ENGINE_FAIL", "GCL_CE_ERROR", "GCL_GR_ERROR",
                  "WARNING:", "IOMMU fault",
                  "AMD-Vi: IO_PAGE_FAULT", "AER:", "NVRM: Xid", "gcl_pci: timeout", "error:"):
        cases.append((service, kernel + "\n" + error))
    for index, (log, journal) in enumerate(cases, 1):
        try:
            validate(log, journal, digest)
        except ValueError:
            continue
        raise ValueError(f"negative control {index} accepted")
    return len(cases)


def add_mode_args(parser):
    modes = parser.add_mutually_exclusive_group()
    names = ("frts", "shutdown", "gsp", "vm", "ce-info", "pramin-read", "pramin",
             "ce-context", "ce-channel", "ce-bind", "ce-object", "ce-mapped", "ce-idle", "ce-copy",
             "ce-roundtrip", "ce-reuse", "ce-bytes", "ce-wrap",
             "ce-pair", "ce-batch", "ce-batch-wrap", "ce-split",
             "ce-cross", "ce-edges", "ce-large", "ce-scatter", "ce-striped",
             "ce-remap", "ce-rotate", "ce-tlb-wrap", "gr-info", "gr-golden", "gr-context",
             "gr-one", "gr-127", "gr-128", "gr-129", "gr-1023", "gr-1024",
             "gr-reuse", "gr-stream", "gr-wrap", "gr-pair", "gr-batch", "gr-batch-wrap", "gr-cross",
             "gr-program-one", "gr-program-mix", "gr-program-full", "gr-client", "gr-series",
             "gr-chain", "gr-resident", "gr-resident-2", "gr-resident-4", "gr-resident-8",
             "gr-busy", "gr-hybrid", "gr-long")
    for step, name in enumerate(names, 3):
        modes.add_argument("--" + name, dest="step", action="store_const", const=step)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    add_mode_args(parser)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--module", type=Path, required=True)
    parser.add_argument("logs", nargs="+", type=Path)
    args = parser.parse_args()
    digest = hashlib.sha256(args.module.read_bytes()).hexdigest()
    seen = set()
    for path in args.logs:
        try:
            require(path.suffix == ".log" and not path.name.endswith(".kernel.log")
                    and path.resolve() not in seen, "expected distinct service logs")
            seen.add(path.resolve())
            data = (path.read_text(), path.with_suffix(".kernel.log").read_text(), digest)
            cards, channels, pages, frts, step = validate(*data)
            require(args.step is None or step == args.step, "wrong engine step")
            controls = self_test(*data) if args.self_test else 0
            ce = 0 if step in GR_WORDS else step
            print(f"PASS stage log={path} sha256={digest} devices={cards} channels={channels} "
                  f"freed={pages} fwsec_frts={frts} gsp_rm={int(step>=5)} "
                  f"vm={int(step>=6)} ce_info={int(ce>=7)} pramin={int(step>=8)} "
                  f"written={int(step>=9)} ce_context={int(ce>=10)} "
                  f"ce_channel={int(ce>=11)} ce_bind={int(ce>=12)} "
                  f"ce_object={int(ce>=13)} ce_mapped={int(ce>=14)} ce_idle={int(ce==15)} "
                  f"ce_copy={int(ce>=16)} ce_roundtrip={int(ce>=17)} "
                  f"ce_reuse={int(ce>=18)} ce_bytes={int(ce in (19,20,22,23,24,26,28))} "
                  f"ce_wrap={int(ce in (20,23,24,28,32))} ce_pair={int(ce==21)} "
                  f"ce_batch={int(ce>=21)} ce_batch_wrap={int(ce in (23,24,28,32))} "
                  f"ce_split={int(ce in (24,28))} ce_span={int(ce>=25)} "
                  f"ce_striped={int(ce in (28,29))} ce_tlb={int(ce>=30)} gr_stage={int(ce>=30)} "
                  f"gr_info={int(step in GR_WORDS)} gr_golden={int(step>=34)} "
                  f"gr_context={int(step>=35)} gr_words={GR_WORDS.get(step,0)} negative={controls}")
        except ValueError as err:
            raise ValueError(f"{path}: {err}") from err


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError) as exc:
        sys.exit(f"FAIL stage: {exc}")
