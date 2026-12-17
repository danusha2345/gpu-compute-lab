#!/usr/bin/env python3
"""Offline regressions for native GSP, CE remapping, GR context and SM86 execution.

Without arguments, exercise synthetic service/kernel pairs only. To check a
capture, supply --module gcl_pci.ko NAME.log [NAME.log ...] and optionally a mode.
The matching NAME.kernel.log is read beside each service log. No device access,
external commands or writes. Synthetic results are never hardware evidence.
"""
import argparse
import hashlib
from pathlib import Path
import re
import runpy
import struct
import sys
from zlib import crc32

stage = runpy.run_path(str(Path(__file__).with_name("check-stage.py")))
validate = stage["validate"]
require = stage["require"]

PRAMIN = {
    8: "GCL_PRAMIN pages=2 bytes=8192 stable=1 patterns=0 checked=0 "
       "restored=0 window=1 flushes=0 scheduled=0 rc=0",
    9: "GCL_PRAMIN pages=2 bytes=8192 stable=1 patterns=2 checked=16384 "
       "restored=8192 window=1 flushes=3 scheduled=0 rc=0",
    10: "GCL_PRAMIN pages=2 bytes=8192 stable=1 patterns=2 checked=16384 "
        "restored=8192 window=1 flushes=4 scheduled=0 rc=0",
}
CONTEXT = ("GCL_CE_CONTEXT ramin=4096 userd=4096 pdb=1 put=0 methods={methods} "
           "mapped=1 submitted=0 rc=0")
CHANNEL = ("GCL_CE_CHANNEL class=c56f chid=0 alloc=1 freed=1 alloc_bytes=392 "
           "free_bytes=16 bound={bound} scheduled={scheduled} rc=0")
BIND = {
    12: "GCL_CE_BIND engine={engine} bind_bytes=28 object=0 alloc_bytes=0 "
        "freed=0 free_bytes=0 submitted=0 rc=0",
    13: "GCL_CE_BIND engine={engine} bind_bytes=28 object=1 alloc_bytes=40 "
        "freed=1 free_bytes=16 submitted=0 rc=0",
    16: "GCL_CE_BIND engine={engine} bind_bytes=28 object=1 alloc_bytes=40 "
        "freed=1 free_bytes=16 submitted=1 rc=0",
}
IMAGE = {
    14: "GCL_CE_IMAGE pages=5 guards=6 root=1 scheduled=0 stopped=0 "
        "put=0 get=0 fence=0 checked=0 rc=0",
    15: "GCL_CE_IMAGE pages=5 guards=6 root=1 scheduled=1 stopped=1 "
        "put=0 get=0 fence=0 checked=0 rc=0",
    16: "GCL_CE_IMAGE pages=5 guards=6 root=1 scheduled=1 stopped=1 "
        "put=1 get=1 fence=1 checked=4096 rc=0",
    17: "GCL_CE_IMAGE pages=6 guards=7 root=1 scheduled=1 stopped=1 "
        "put=1 get=1 fence=1 checked=4096 rc=0",
    18: "GCL_CE_IMAGE pages=6 guards=7 root=1 scheduled=1 stopped=1 "
        "put=2 get=2 fence=1 checked=4096 rc=0",
    19: "GCL_CE_IMAGE pages=6 guards=7 root=1 scheduled=1 stopped=1 "
        "put=16 get=16 fence=1 checked=4096 rc=0",
    21: "GCL_CE_IMAGE pages=9 guards=10 root=1 scheduled=1 stopped=1 "
        "put=2 get=2 fence=1 checked=8192 rc=0",
    22: "GCL_CE_IMAGE pages=27 guards=28 root=1 scheduled=1 stopped=1 "
        "put=16 get=16 fence=1 checked=32768 rc=0",
    24: "GCL_CE_IMAGE pages=24 guards=25 root=1 scheduled=1 stopped=1 "
        "put=16 get=16 fence=1 checked=28672 rc=0",
    25: "GCL_CE_IMAGE pages=15 guards=10 root=1 scheduled=1 stopped=1 "
        "put=2 get=2 fence=1 checked=16384 rc=0",
    26: "GCL_CE_IMAGE pages=27 guards=16 root=1 scheduled=1 stopped=1 "
        "put=16 get=16 fence=1 checked=32768 rc=0",
    27: "GCL_CE_IMAGE pages=195 guards=16 root=1 scheduled=1 stopped=1 "
        "put=128 get=128 fence=1 checked=262144 rc=0",
    28: "GCL_CE_IMAGE pages=147 guards=13 root=1 scheduled=1 stopped=1 "
        "put=16 get=16 fence=1 checked=196608 rc=0",
    30: "GCL_CE_IMAGE pages=15 guards=10 root=1 scheduled=1 stopped=1 "
        "put=4 get=4 fence=1 checked=16384 rc=0",
    31: "GCL_CE_IMAGE pages=15 guards=10 root=1 scheduled=1 stopped=1 "
        "put=16 get=16 fence=1 checked=16384 rc=0",
}
IMAGE[29] = IMAGE[27]
# The same final cursor occurs with one short batch and after two wraps.
IMAGE[20] = IMAGE[19]
IMAGE[23] = IMAGE[22]
IMAGE[32] = IMAGE[31]
TRANSFER = {
    17: "GCL_CE_TRANSFER legs=2 fences=2 readback=4096 restored=4096 rc=0",
    18: "GCL_CE_TRANSFER legs=4 fences=4 readback=4096 restored=4096 rc=0",
    19: "GCL_CE_TRANSFER legs=32 fences=32 readback=4096 restored=4096 rc=0",
    20: "GCL_CE_TRANSFER legs=2080 fences=2080 readback=4096 restored=4096 rc=0",
    21: "GCL_CE_TRANSFER legs=4 fences=4 readback=8192 restored=8192 rc=0",
    22: "GCL_CE_TRANSFER legs=32 fences=32 readback=32768 restored=32768 rc=0",
    23: "GCL_CE_TRANSFER legs=2080 fences=2080 readback=32768 restored=32768 rc=0",
    24: "GCL_CE_TRANSFER legs=2080 fences=2080 readback=28672 restored=28672 rc=0",
    25: "GCL_CE_TRANSFER legs=4 fences=4 readback=16384 restored=16384 rc=0",
    26: "GCL_CE_TRANSFER legs=32 fences=32 readback=32768 restored=32768 rc=0",
    27: "GCL_CE_TRANSFER legs=256 fences=256 readback=262144 restored=262144 rc=0",
    28: "GCL_CE_TRANSFER legs=2080 fences=2080 readback=196608 restored=196608 rc=0",
    30: "GCL_CE_TRANSFER legs=8 fences=8 readback=16384 restored=16384 rc=0",
    31: "GCL_CE_TRANSFER legs=32 fences=32 readback=16384 restored=16384 rc=0",
    32: "GCL_CE_TRANSFER legs=2080 fences=2080 readback=16384 restored=16384 rc=0",
}
TRANSFER[29] = TRANSFER[27]
STREAM = {
    18: "GCL_CE_STREAM jobs=2 wraps=0 payload=8192 checked=8192 min=4096 max=4096 "
        "wait_ns=1 elapsed_ns={ns} rc=0",
    19: "GCL_CE_STREAM jobs=16 wraps=0 payload=20465 checked=65536 min=1 max=4096 "
        "wait_ns=1 elapsed_ns={ns} rc=0",
    20: "GCL_CE_STREAM jobs=1040 wraps=2 payload=1330225 checked=4259840 min=1 max=4096 "
        "wait_ns=1 elapsed_ns={ns} rc=0",
    25: "GCL_CE_STREAM jobs=2 wraps=0 payload=8194 checked=16384 min=4097 max=4097 "
        "wait_ns=1 elapsed_ns={ns} rc=0",
    26: "GCL_CE_STREAM jobs=16 wraps=0 payload=24565 checked=131072 min=1 max=8192 "
        "wait_ns=1 elapsed_ns={ns} rc=0",
    27: "GCL_CE_STREAM jobs=128 wraps=0 payload=8388608 checked=8388608 min=65536 max=65536 "
        "wait_ns=1 elapsed_ns={ns} rc=0",
    28: "GCL_CE_STREAM jobs=1040 wraps=2 payload=21632000 checked=68157440 min=4097 max=65536 "
        "wait_ns=1 elapsed_ns={ns} rc=0",
    30: "GCL_CE_STREAM jobs=4 wraps=0 payload=32768 checked=32768 min=8192 max=8192 "
        "wait_ns=1 elapsed_ns={ns} rc=0",
    31: "GCL_CE_STREAM jobs=16 wraps=0 payload=131072 checked=131072 min=8192 max=8192 "
        "wait_ns=1 elapsed_ns={ns} rc=0",
    32: "GCL_CE_STREAM jobs=1040 wraps=2 payload=8519680 checked=8519680 min=8192 max=8192 "
        "wait_ns=1 elapsed_ns={ns} rc=0",
}
STREAM[29] = STREAM[27]
STREAM.update({21: STREAM[18], 22: STREAM[19], 23: STREAM[20], 24: STREAM[20]})
BATCH = {
    21: "GCL_CE_BATCH depth=2 groups=1 kicks=1 split=0 tail=0 rc=0",
    22: "GCL_CE_BATCH depth=8 groups=2 kicks=2 split=0 tail=0 rc=0",
    23: "GCL_CE_BATCH depth=8 groups=130 kicks=130 split=0 tail=0 rc=0",
    24: "GCL_CE_BATCH depth=7 groups=149 kicks=149 split=2 tail=4 rc=0",
    25: "GCL_CE_BATCH depth=2 groups=1 kicks=1 split=0 tail=0 rc=0",
    26: "GCL_CE_BATCH depth=4 groups=4 kicks=4 split=0 tail=0 rc=0",
    27: "GCL_CE_BATCH depth=4 groups=32 kicks=32 split=0 tail=0 rc=0",
    28: "GCL_CE_BATCH depth=3 groups=347 kicks=347 split=2 tail=2 rc=0",
    30: "GCL_CE_BATCH depth=2 groups=2 kicks=2 split=0 tail=0 rc=0",
    31: "GCL_CE_BATCH depth=2 groups=8 kicks=8 split=0 tail=0 rc=0",
    32: "GCL_CE_BATCH depth=2 groups=520 kicks=520 split=0 tail=0 rc=0",
}
BATCH[29] = BATCH[27]
SPAN = {
    25: "GCL_CE_SPAN pages=2 striped=0 src_cross=2 mid_cross=2 dst_cross=2 rc=0",
    26: "GCL_CE_SPAN pages=2 striped=0 src_cross=15 mid_cross=14 dst_cross=13 rc=0",
    27: "GCL_CE_SPAN pages=16 striped=0 src_cross=128 mid_cross=128 dst_cross=128 rc=0",
    28: "GCL_CE_SPAN pages=16 striped=1 src_cross=1040 mid_cross=1040 dst_cross=1040 rc=0",
    29: "GCL_CE_SPAN pages=16 striped=1 src_cross=128 mid_cross=128 dst_cross=128 rc=0",
    30: "GCL_CE_SPAN pages=2 striped=0 src_cross=4 mid_cross=4 dst_cross=4 rc=0",
    31: "GCL_CE_SPAN pages=2 striped=0 src_cross=16 mid_cross=16 dst_cross=16 rc=0",
    32: "GCL_CE_SPAN pages=2 striped=0 src_cross=1040 mid_cross=1040 dst_cross=1040 rc=0",
}
TLB = {
    30: "GCL_CE_TLB swaps=1 issued=1 ack=1 retired=1 active=1 scope=sys rc=0",
    31: "GCL_CE_TLB swaps=7 issued=7 ack=7 retired=7 active=1 scope=sys rc=0",
    32: "GCL_CE_TLB swaps=519 issued=519 ack=519 retired=519 active=1 scope=sys rc=0",
}
GR_STAGE = ("GCL_GR_STAGE pages=13 mapped=8 text=512 words=1024 checked=53248 "
            "published=0 submitted=0 rc=0")
# Golden values from a 8414822400-byte map: pages, reservation, held free
# bytes and mapped GPU pages. The busy pin count remains three.
RESERVATIONS = {
    21: (4, 16384, 8414806016, 9),
    22: (10, 40960, 8414781440, 27),
    23: (10, 40960, 8414781440, 27),
    24: (9, 36864, 8414785536, 24),
    25: (6, 24576, 8414797824, 15),
    26: (10, 40960, 8414781440, 27),
    27: (66, 270336, 8414552064, 195),
    28: (50, 204800, 8414617600, 147),
    29: (66, 270336, 8414552064, 195),
    30: (6, 24576, 8414797824, 15),
    31: (6, 24576, 8414797824, 15),
    32: (6, 24576, 8414797824, 15),
}


def ce_records(step, sec2):
    rows = []
    if step >= 7:
        info = ("count=10 engine=9 runlist=255 methods=65536" if sec2 else
                "count=1 engine=0 runlist=0 methods=1")
        rows.append(f"GCL_CE_INFO {info} scheduled=0 rc=0")
        if step in RESERVATIONS:
            pages, size, free, _ = RESERVATIONS[step]
            rows.append(f"GCL_CE_VRAM pages={pages} bytes={size} free_before=8414822400 "
                        f"free_held={free} free_after=8414822400 pinned_busy=3 written=1 rc=0")
        elif step >= 17:
            rows.append("GCL_CE_VRAM pages=3 bytes=12288 free_before=8414822400 "
                        "free_held=8414810112 free_after=8414822400 pinned_busy=3 written=1 rc=0")
        else:
            rows.append("GCL_CE_VRAM pages=2 bytes=8192 free_before=8414822400 "
                        f"free_held=8414814208 free_after=8414822400 pinned_busy=2 written={int(step>=9)} rc=0")
    if step >= 8:
        rows.append(PRAMIN[min(step, 10)])
    if step >= 10:
        rows.append(CONTEXT.format(methods=65536 if sec2 else 1))
    if step >= 11:
        if sec2:
            rows.append("GCL_ALLOC_DIFF words=00000000,00000000,00000000,00000000 "
                        "status=0 flags=0 cid=0 sub=0 retained=0")
        rows.append(CHANNEL.format(bound=int(step >= 12), scheduled=int(step >= 15)))
    if step >= 12:
        profile = 16 if step >= 16 else min(13, step)
        rows.append(BIND[profile].format(engine=9 if sec2 else 0))
    if step >= 14:
        rows.append(IMAGE[step])
    if step >= 17:
        rows.append(TRANSFER[step])
    if step >= 18:
        rows.append(STREAM[step].format(ns=5_000_000_000 if sec2 else 1))
    if step >= 21:
        rows.append(BATCH[step])
    if step >= 25:
        rows.append(SPAN[step])
    if step >= 30:
        rows.extend((TLB[step], GR_STAGE))
    mapped = 6 if step >= 17 else {14: 5, 15: 5, 16: 5}.get(step, 0)
    if step in RESERVATIONS:
        mapped = RESERVATIONS[step][3]
    tx = 23 if step >= 15 else {5: 4, 6: 14, 7: 16, 8: 16, 9: 16, 10: 16,
                                11: 18, 12: 19, 13: 21, 14: 21}[step]
    return rows, mapped, tx


# Fixed program IDs, instructions, completion payload and full-page CRCs
# (before dispatch and after). These do not use check-stage's profile map.
GR_PROGRAMS = {
    49: (0, 1, "9c310086", "c7a5c0d7", "5a5aac70"),
    50: (1, 8, "9c310087", "a5b81c87", "38477020"),
    51: (2, 256, "9c310088", "2d470cd5", "b0b86072"),
    52: (3, 7, "9c310089", "ef15b254", "72eadef3"),
}
GR_CASES = {
    # step: (words, TX count, context fields)
    33: (0, 17, "golden=0 compute=0 enabled=0 disabled=0 freed=0"),
    34: (0, 25, "golden=1 compute=0 enabled=0 disabled=0 freed=1"),
    **{step: (words, 33, "golden=1 compute=1 enabled=1 disabled=1 freed=2")
       for step, words in enumerate((0, 1, 127, 128, 129, 1023, 1024, 127, 257, 65,
                                     127, 257, 65, 65) + (129,) * 13, 35)},
}

# Fixed counters for two, sixteen and 512+7 launches. Do not derive these
# from the checker's sequence or ring arithmetic. Each record contains
# the last dispatch, aggregate, jobs, kicks, extra mapped pages and CRC.
GR_SERIES = {
    42: ("put=2 get=2 release=9c310087 checked=114688",
         "GCL_GR_STREAM jobs=2 done=2 kicks=2 wraps=0 words=128", 2, 2, 0, "c77818e8"),
    43: ("put=16 get=16 release=9c310095 checked=917504",
         "GCL_GR_STREAM jobs=16 done=16 kicks=16 wraps=0 words=5508", 16, 16, 0, "a7d30154"),
    44: ("put=7 get=7 release=9c31028c checked=29761536",
         "GCL_GR_STREAM jobs=519 done=519 kicks=519 wraps=1 words=178753", 519, 519, 0, "ce2a3de1"),
    45: ("put=2 get=2 release=9c310087 checked=81920",
         "GCL_GR_BATCH jobs=2 done=2 depth=2 kicks=1 wraps=0 split=0 tail=0 words=128",
         2, 1, 6, "c77818e8"),
    46: ("put=16 get=16 release=9c310095 checked=524288",
         "GCL_GR_BATCH jobs=16 done=16 depth=4 kicks=4 wraps=0 split=0 tail=0 words=5508",
         16, 4, 18, "a7d30154"),
    47: ("put=7 get=7 release=9c31028c checked=14909440",
         "GCL_GR_BATCH jobs=519 done=519 depth=8 kicks=65 wraps=1 split=0 tail=7 words=178753",
         519, 65, 42, "ce2a3de1"),
    48: ("put=7 get=7 release=9c31028c checked=15360000",
         "GCL_GR_BATCH jobs=519 done=519 depth=7 kicks=75 wraps=1 split=1 tail=1 words=178753",
         519, 75, 36, "ce2a3de1"),
    53: ("put=7 get=7 release=9c31028c checked=31887360",
         "GCL_GR_SERIES jobs=519 done=519 programs=3 kicks=519 wraps=1 words=66951",
         519, 519, 1, "2221315e"),
    54: ("put=7 get=7 release=9c31028c checked=27643904",
         "GCL_GR_CHAIN jobs=519 done=519 programs=3 kicks=519 wraps=1 words=66951",
         519, 519, 1, "de7689c5"),
    55: ("put=7 get=7 release=9c31028c checked=25518080",
         "GCL_GR_CHAIN jobs=519 done=519 programs=3 kicks=519 wraps=1 words=66951",
         519, 519, 3, "de7689c5"),
    56: ("put=7 get=7 release=9c31028c checked=17047552",
         "GCL_GR_CHAIN jobs=519 done=519 programs=3 kicks=260 wraps=1 words=66951",
         519, 260, 7, "de7689c5"),
    57: ("put=7 get=7 release=9c31028c checked=12787712",
         "GCL_GR_CHAIN jobs=519 done=519 programs=3 kicks=130 wraps=1 words=66951",
         519, 130, 15, "de7689c5"),
    **dict.fromkeys((58, 59, 60), ("put=7 get=7 release=9c31028c checked=10657792",
         "GCL_GR_CHAIN jobs=519 done=519 programs=3 kicks=65 wraps=1 words=66951",
         519, 65, 31, "de7689c5")),
    61: ("put=7 get=7 release=9c31048c checked=21143552",
         "GCL_GR_CHAIN jobs=1031 done=1031 programs=3 kicks=129 wraps=2 words=132999",
         1031, 129, 31, "01af4a51"),
}


def client_series_crc():
    """Reconstruct client, one and full outputs independently of the driver."""
    mask, key = 0xffffffff, 0x5badf00d
    src = [(i * 0x94d049bb & mask) ^ 0x81ff23ab for i in range(1024)]
    client, one, full = [], src[:129], []
    for i, x in enumerate(one):
        shift = (i - 2) & 31
        y = (x ^ key) << shift if x < key else (x ^ key) >> shift
        client.append(y & mask)
        full.append((x + 255 * (i - 2)) & mask)
    crc = 0
    for seq in range(519):
        head = (client, one, full)[seq % 3]
        tail = [x ^ (0x9c310086 + seq) for x in src[129:]]
        crc = crc32(struct.pack("<1024I", *head, *tail), crc)
    return f"{crc:08x}"


def chain_crc(jobs=519):
    """Alternate writes to the first 129 words. Each page keeps its own tail."""
    mask, key = 0xffffffff, 0x5badf00d
    a = [(i * 0x94d049bb & mask) ^ 0x81ff23ab for i in range(1024)]
    b = [x ^ 0x9c310086 for x in a]
    src, dst = a, b
    for seq in range(jobs):
        for i, x in enumerate(src[:129]):
            shift = (i - 2) & 31
            if seq % 3 == 0:
                x = (x ^ key) << shift if x < key else (x ^ key) >> shift
            elif seq % 3 == 2:
                x += 255 * (i - 2)
            dst[i] = x & mask
        src, dst = dst, src
    return tuple(f"{crc32(struct.pack('<1024I', *page)):08x}" for page in (a, b))


def gr_records(step, sec2):
    # Two fixed layouts, with and without RTV/FECS. The first includes
    # 64 KiB and 2 MiB alignments. Padding is reserved but unmapped.
    if sec2:
        info = ("runlist=255 methods=65536 sizes=1024000,65535,65536,2097152,3145728,8192,4096,4096 "
                "bytes=10850304 pages=1961")
        mapped = 1970
    else:
        info = "runlist=0 methods=1 sizes=4096,4096,4096,4096,4096,0,0,4096 bytes=659456 pages=137"
        mapped = 146
    words, tx, context = GR_CASES[step]
    rows = [f"GCL_GR_INFO engine=1 {info} rc=0", PRAMIN[10],
            f"GCL_GR_CONTEXT {context} restored=1 rc=0"]
    if step in GR_PROGRAMS:
        program, instructions, release, _, crc = GR_PROGRAMS[step]
        elapsed = 2_000_000_000 if sec2 else 1
        rows += [f"GCL_GR_RUN words={words} put=1 get=1 release={release} checked=61440 "
                 f"elapsed_ns={elapsed} rc=0",
                 f"GCL_GR_PROGRAM id={program} instructions={instructions} registers=23 "
                 f"text=2048 cb0=384 dst_crc32={crc} rc=0"]
        return rows, mapped + 1, tx
    if step in GR_SERIES:
        run, stream, _, kicks, extra, crc = GR_SERIES[step]
        if step >= 54:
            src_crc = "9504d162" if step == 61 else "549fde87"
            delta = sec2 * 1000
            low = 5190000 // kicks
            high = 5190000 + delta - low * (kicks - 1)
            rows += [f"GCL_GR_RUN words={words} {run} elapsed_ns={5190000+delta} rc=0",
                     f"{stream} min_ns={low} max_ns={high} total_ns={7785000+delta} "
                     f"src_crc32={src_crc} dst_crc32={crc} rc=0",
                     "GCL_GR_TIMING vram=1 spin_us=80 prepare_ns=1038000 submit_ns=1038000 "
                     f"wait_ns={4152000+delta} check_ns=1557000 polls={kicks} sleeps=0 rc=0"]
            if step >= 55:
                rows.append("GCL_GR_RESIDENT pages=3 uploaded=12288 verified=12288 rc=0")
            if step >= 59:
                policy = "busy" if step == 59 else "hybrid"
                naps = 0 if step == 59 else kicks
                rows.append(f"GCL_GR_WAIT policy={policy} cpu_ns=5000000 naps={naps} rc=0")
            return rows, mapped + extra, tx
        # All samples equal, or one maximum and kicks-1 samples at the minimum.
        elapsed = 2_000_000_000 if sec2 else kicks
        low = elapsed if kicks == 1 else 1
        rows += [f"GCL_GR_RUN words={words} {run} elapsed_ns={elapsed} rc=0",
                 f"{stream} min_ns={low} max_ns={elapsed-kicks+1} "
                 f"total_ns=2000000000 dst_crc32={crc} rc=0"]
        return rows, mapped + extra, tx
    run = ("put=1 get=1 release=9c310086 checked=57344 elapsed_ns=" + ("2000000000" if sec2 else "1")
           if words else "put=0 get=0 release=00000000 checked=0 elapsed_ns=0")
    rows.append(f"GCL_GR_RUN words={words} {run} rc=0")
    return rows, mapped, tx


def fixture(step, sec2):
    """Fixed wire values independent of check-stage's expected value builders."""
    addr = "0000:42:00.0"
    digest = hashlib.sha256(b"synthetic-only").hexdigest()
    engine = (f"GCL_ENGINE bdf={addr} step={step} gsp_imem=65536 gsp_dmem=65536 "
              "sec2_imem=65536 sec2_dmem=65536 reset=1 blocks=222 halted=1 "
              "frts_ok=1 bus_master=0 pending=0 riscv=0 rc=0")
    service = f"""BEGIN pci={addr} kernel=synthetic other_devices=0
GCL_INDEPENDENT phase=before nvidia=0 nouveau=0 gcl_direct=0 sha256={digest}
GCL_INDEPENDENT phase=bound nvidia=0 nouveau=0 gcl_direct=0 sha256={digest}
vendor=10de device=2206 bdf={addr} class=030000 profile=2 mem_bars=0x0b compute=0
boot0=0x172000a1 chipset=0x172 revision=0xa1 match=ga102 reads=1 writes=0 compute=0
bdf={addr} source=hardware fb_bytes=8589934592 vga_start=8588886016 vga_source=no_display first_reserved=8415870976 mmio_reads=262154 mmio_writes=0
mask_bits=47 pages=9495 tables=21 payload=9288 boot=7 libos=179 verified=1 rpc_drafts=2 acpi=omitted
bus_master=0 published=0 started=0 compute=0
host_put=2 host_rx=0 sec2_headers=2 init_done=0 config_reply=0
prior_riscv=0 prior_wpr_lo_set=0 prior_wpr_hi_set=0 prior_frts=0 prior_sb=0
rom_checked=1 rom_config_writes=0 rom_images=2 fwsec_version=3 fwsec_imem=54784 fwsec_dmem=2048 frts_pages=256 fwsec_plans=2 fwsec_started=0
sec2_copies=2 sec2_slots=0,0 sec2_revision=1 sec2_verified=1
fwsec_copies=2 fwsec_slot=2 fwsec_revision=2 fwsec_stride=56832 fwsec_verified=1
channels=3 channel_pages=33 channel_verified=1 gpfifo_put=0 root_installed=0
bdf={addr} chip=ga102 reference=535.113.01
nvidia/ga102/gsp/gsp-535.113.01.bin rc=0 bytes=38061600 format=0
nvidia/ga102/gsp/booter_load-535.113.01.bin rc=0 bytes=59768 format=0
nvidia/ga102/gsp/booter_unload-535.113.01.bin rc=0 bytes=39544 format=0
nvidia/ga102/gsp/bootloader-535.113.01.bin rc=0 bytes=20588 format=0
reference_sha256_mask=0xf reference_match=1
mode=diagnostic start_authorized=0 vendor=10de device=2206 class=030000 owner_gcl=1 boot_display=secondary iommu_group=42
mem_bars=0x0b bar0_bytes=16777216 bar1_bytes=268435456 headers_mask=0xf blockers=0x7f80
headers_ok=1 authenticated=0 started=0 compute=0
{engine}
PASS bound pci={addr} owner=gcl_pci others_unchanged=0 compute=0
GCL_INDEPENDENT phase=verified nvidia=0 nouveau=0 gcl_direct=0 sha256={digest}
RESTORE pci={addr} owner=nvidia gdm=active rc=0
Finished with result: success
Main processes terminated with: code=exited, status=0/SUCCESS
"""
    rows = [
        "GCL_SEC2 kind=1 imem=33536 dmem=25088 slots=2 signature_bytes=384 executed=0",
        "GCL_SEC2 kind=2 imem=18688 dmem=19712 slots=2 signature_bytes=384 executed=0",
        "GCL_ROM bytes=1048576 config_writes=0 phase=0 images=2 fwsec=3 header=1196 "
        "imem=54784 dmem=2048 slots=3 rc=0",
        "GCL_REVISIONS sec2=1 fwsec=2 ucode=3 versions=7 slots=3",
        "GCL_FALCON sec2_slots=0,0 fwsec_slot=2 stride=56832 verified=4 executed=0",
    ]
    if step >= 4:
        rows.append("GCL_FLUSH bound=1 prior_present=1 prior_mapped=0 verified=1")
    if step in (59, 60, 61):
        rows.append("GCL_DMA_CHECK root=1 flush=1 image=43 context=257")
    if step >= 5:
        rows.append("GCL_SEQ_END commands=417 runs=1 op=8 reg=00000000")
        ops, mapped, tx = gr_records(step, sec2) if step >= 33 else ce_records(step, sec2)
        rows.extend(ops)
        if step >= 6:
            rows.append(f"GCL_ROOT_ACK set_bytes=56 unset_bytes=32 mapped_pages={mapped}")
            rows.append("GCL_VM failed=0 sent=3ff ok=3ff checks=3 entries=4 flags=1 "
                        "rpc=0 rm=0 fn=0 len=0 seq=0,0 rc=0 post=0")
        # The second branch includes extra boot events and both accepted
        # private-result encodings from gsp_packet::wire_len_for.
        n = tx + 4 * sec2
        private = "ffffffff" if sec2 else "0"
        rows += [
            "GCL_LIVE phase=9 launch=1 init=1 config=1 unloading=1 ack=1 stopped=1 "
            f"gpc=5 tpcs=5 regions=3 usable=1 tx={tx} rx={n} cmd={tx},{tx} msg={n+1},{n+1} "
            f"last=2f len={40 if sec2 else 32} result=0 private={private} seq={n-1},{int(bool(sec2))} detail=0 rc=0",
            "GCL_LOAD phase=100 blocks=229 halted=1 mbox=0 wpr=01f5b000,01ffee00 riscv=1 started=1",
        ]
    if step >= 4:
        rows.append(f"GCL_STOP action={2 if step >= 5 else 4} phase=100 blocks={150*sec2} "
                    f"halted={sec2} mbox=0 sb_blocks=222 sb_halted=1 sb_mbox=0 sb_status=0 "
                    f"wpr_hi=00000000 riscv=0 ack={int(step>=5)} started={sec2} sb_started=1 drain=0 rc=0")
    if step >= 5:
        rows.append("GCL_MMU regions=1 usable=8414822400 free=8414818304 pte_checked=1 published=0 rc=0")
    cleanup = "flr=0" if step == 3 else "normal_unload=1"
    rows.append(f"GCL_WPR lo=01ffe000 hi=01ffee00 {cleanup} after=00000000")
    if step >= 4:
        rows.append("GCL_FLUSH cleared=1 bus_master=0 pending=0")
    rows += [
        engine,
        "GCL_CHANNEL_RELEASE channels=3 freed=33",
        "GCL_STAGE_RELEASE pages=9495 freed=9495",
    ]
    return service, "".join(f"[ 1.0] gcl_pci {addr}: {row}\n" for row in rows), digest


def live_fields(row, step):
    """Additional R535 checks against kernel/gsp_live.rs and gsp_packet.rs."""
    field = stage["field"]
    rx = int(field(row, "rx", r"[1-9][0-9]{0,9}"))
    # Boot, GET_STATIC_INFO and unload, plus VM, CE discovery, channel
    # allocation/free, engine bind, object allocation/free and start/stop.
    tx = (4 + 10 * (step >= 6) + 2 * (step >= 7) +
          2 * (step >= 11) + (step >= 12) + 2 * (step >= 13) + 2 * (step >= 15))
    if step in GR_CASES:
        tx = 17 + 8 * (step >= 34) + 8 * (step >= 35)
    require(tx <= rx < 1 << 32, "invalid response count")
    inner = int(field(row, "len", "32|40") == "40")
    stage["one"]([row], "GCL_LIVE ",
                 f"tx={tx} cmd={tx},{tx} last=2f result=0 seq={rx-1},{inner} detail=0")
    field(row, "private", "0|ffffffff")
    # Ring cursors count pages. A multi-page event can advance by >1.
    cursors = field(row, "msg", r"[0-9]{1,2},[0-9]{1,2}")
    put, get = map(int, cursors.split(","))
    require(put == get < 63, "invalid message ring cursor")
    gpcs = bin(int(field(row, "gpc", "[0-9a-f]{1,8}"), 16)).count("1")
    tpcs = int(field(row, "tpcs", r"[1-9][0-9]*"))
    require(gpcs <= tpcs <= 32 * gpcs, "invalid TPC count for enabled GPCs")


# Replace one field at a time with an impossible value. No reliance on
# Python assert, which would silently disable negative controls under -O.
INVALID = {
    "GCL_CE_INFO": "count=0 count=11 engine=10 runlist=256 methods=0 methods=65537 "
                   "scheduled=1 rc=-5",
    "GCL_CE_VRAM": "pages=1 bytes=4096 free_before=4096 free_held=1 free_after=0 "
                   "pinned_busy=1 written=2 rc=-5",
    "GCL_PRAMIN": "pages=1 bytes=4096 stable=0 patterns=1 checked=8192 restored=4096 "
                  "window=0 flushes=2 scheduled=1 rc=-5",
    "GCL_CE_CONTEXT": "ramin=0 userd=8192 pdb=0 put=1 methods=0 methods=65537 "
                      "mapped=0 submitted=1 rc=-5",
    "GCL_CE_CHANNEL": "class=c56e chid=1 alloc=0 freed=0 alloc_bytes=0 alloc_bytes=391 "
                      "alloc_bytes=393 free_bytes=0 free_bytes=4 bound=2 scheduled=2 rc=-5",
    "GCL_CE_BIND": "engine=10 bind_bytes=0 bind_bytes=27 bind_bytes=29 object=2 "
                   "alloc_bytes=39 freed=2 free_bytes=4 submitted=2 rc=-5",
    "GCL_CE_IMAGE": "pages=4 pages=7 guards=5 guards=8 root=0 scheduled=2 stopped=2 "
                    "put=512 get=512 fence=2 checked=4095 checked=4097 rc=-5",
    "GCL_CE_TRANSFER": "legs=1 legs=3 fences=1 fences=3 readback=0 readback=4095 readback=4097 "
                       "restored=0 restored=4095 restored=4097 rc=-5",
    "GCL_CE_STREAM": "jobs=1 wraps=1 payload=0 checked=4096 min=2 max=4095 "
                     "wait_ns=0 wait_ns=-1 wait_ns=01 wait_ns=5000000001 elapsed_ns=0 "
                     "elapsed_ns=-1 elapsed_ns=01 elapsed_ns=5000000001 elapsed_ns=10000000000 rc=-5",
    "GCL_CE_BATCH": "depth=0 depth=1 depth=9 groups=0 kicks=0 split=1 tail=1 rc=-5",
    "GCL_CE_SPAN": "pages=1 pages=17 striped=2 src_cross=0 mid_cross=0 dst_cross=0 rc=-5",
    "GCL_CE_TLB": "swaps=0 issued=0 ack=0 retired=0 active=0 active=2 scope=gpu rc=-5",
    "GCL_GR_STAGE": "pages=12 mapped=0 mapped=15 text=2048 words=1023 checked=53247 "
                    "published=1 submitted=1 rc=-5",
    "GCL_GR_INFO": "engine=0 engine=2 runlist=256 methods=0 methods=65537 sizes=1,2,3 "
                   "sizes=1,2,3,4,5,6,7,8,9 bytes=0 bytes=4097 bytes=268439552 pages=0 rc=-5",
    "GCL_GR_CONTEXT": "golden=2 compute=2 enabled=2 disabled=2 freed=3 restored=0 rc=-5",
    "GCL_GR_RUN": "words=1025 put=512 get=512 release=0 release=9c310085 checked=53248 "
                  "elapsed_ns=01 elapsed_ns=-1 elapsed_ns=2000000001 rc=-5",
    "GCL_GR_STREAM": "jobs=0 done=1 kicks=1 wraps=2 words=0 min_ns=0 max_ns=0 "
                     "min_ns=01 max_ns=-1 total_ns=0 total_ns=2000000001 dst_crc32=00000000 rc=-5",
    "GCL_GR_BATCH": "jobs=0 done=1 depth=0 depth=1 depth=9 kicks=0 wraps=2 split=2 tail=8 "
                    "words=0 min_ns=0 max_ns=0 min_ns=01 max_ns=-1 total_ns=0 "
                    "total_ns=2000000001 dst_crc32=00000000 rc=-5",
    "GCL_GR_PROGRAM": "id=4 id=00 instructions=0 instructions=257 registers=10 registers=24 "
                      "text=512 text=2047 cb0=376 cb0=383 dst_crc32=00000000 rc=-5",
    "GCL_GR_SERIES": "jobs=518 done=520 programs=1 programs=2 programs=4 kicks=1 wraps=2 "
                     "words=178753 min_ns=0 max_ns=0 min_ns=01 max_ns=-1 total_ns=0 "
                     "total_ns=2000000001 dst_crc32=ce2a3de1 dst_crc32=72eadef3 rc=-5",
    "GCL_GR_CHAIN": "jobs=518 done=520 programs=1 programs=2 programs=4 kicks=1 wraps=3 "
                    "words=178753 min_ns=0 max_ns=0 total_ns=2000000001 src_crc32=cef13743 "
                    "src_crc32=549fde86 dst_crc32=c03445b4 dst_crc32=2221315e rc=-5",
    "GCL_GR_WAIT": "cpu_ns=0 cpu_ns=2001000001 naps=1 rc=-5",
    "GCL_GR_RESIDENT": "pages=1 pages=4 uploaded=4096 verified=8192 rc=-5",
    "GCL_GR_TIMING": "vram=0 spin_us=24 prepare_ns=0 submit_ns=0 wait_ns=0 check_ns=2000000000 "
                     "polls=0 sleeps=999999 rc=-5",
    "GCL_ROOT_ACK": "set_bytes=32 set_bytes=0 set_bytes=24 unset_bytes=56 unset_bytes=4 unset_bytes=24 mapped_pages=1",
    "GCL_VM": "failed=1 sent=3fe ok=1ff checks=2 entries=512 flags=0 rpc=1 rm=1 "
              "fn=76 len=32 seq=1,0 seq=0,1 rc=-5 post=-5",
    "GCL_STOP": "action=3 phase=99 blocks=1 halted=2 mbox=1 sb_blocks=0 sb_halted=0 "
                "sb_mbox=1 sb_status=1 wpr_hi=00000001 riscv=1 ack=2 started=2 "
                "sb_started=0 drain=-5 rc=-5",
    "GCL_LOAD": "phase=99 blocks=228 halted=0 mbox=1 wpr=00000000,00000000 riscv=0 started=0",
    "GCL_LIVE": "phase=8 launch=0 init=0 config=0 unloading=0 ack=0 stopped=0 gpc=0 "
                "tpcs=0 regions=17 usable=0 tx=3 rx=2 rc=-5",
    "GCL_MMU": "regions=0 usable=4095 free=1 pte_checked=0 published=1 rc=-5",
}
DIAGNOSTICS = ("tx=5 cmd=4,3 msg=63,0 msg=0,63 msg=1,0 last=41 len=36 result=1 private=1 "
               "seq=0,1 seq=0,0 detail=2 tpcs=1025")


def change(row, replacement):
    key = replacement.partition("=")[0]
    new, n = re.subn(rf"(?<= ){key}=\S+", replacement, row)
    require(n == 1 and new != row, f"invalid negative control {replacement}")
    return new


def check(service, kernel, digest, expected=None):
    cards, channels, pages, frts, step = validate(service, kernel, digest)
    require(3 <= step <= 61 and (expected is None or step == expected), "wrong engine step")
    require(frts == 1 and channels >= cards and pages == 9495*cards + 11*channels,
            "inconsistent release totals")
    count = stage["self_test"](service, kernel, digest)
    rows = kernel.splitlines()
    addr = re.search(r"^GCL_ENGINE bdf=(\S+)", service, re.M)[1]
    prefix = f"gcl_pci {addr}: "

    def reject(lines, reason):
        try:
            validate(service, "\n".join(lines), digest)
        except ValueError:
            return
        raise ValueError(f"check-stage accepted {reason}")

    aggregate = "GCL_ROOT_ACK"
    if step in GR_SERIES:
        aggregate = GR_SERIES[step][1].split()[0]
    elif step in GR_PROGRAMS:
        aggregate = "GCL_GR_PROGRAM"
    diagnostics = 0
    for tag in INVALID:
        if tag.startswith("GCL_CE_") or tag == "GCL_GR_STAGE":
            if step in GR_CASES:
                continue
        elif tag.startswith("GCL_GR_") and step not in GR_CASES:
            continue
        if tag == "GCL_GR_WAIT" and step < 59:
            continue
        if tag == "GCL_GR_RESIDENT" and step < 55:
            continue
        if tag == "GCL_GR_TIMING" and step < 54:
            continue
        if tag in ("GCL_GR_STREAM", "GCL_GR_BATCH", "GCL_GR_PROGRAM", "GCL_GR_SERIES",
                   "GCL_GR_CHAIN") and tag != aggregate:
            continue
        minimum = {"GCL_STOP": 4, "GCL_ROOT_ACK": 6, "GCL_VM": 6,
                   "GCL_CE_INFO": 7, "GCL_CE_VRAM": 7, "GCL_PRAMIN": 8,
                   "GCL_CE_CONTEXT": 10, "GCL_CE_CHANNEL": 11, "GCL_CE_BIND": 12,
                   "GCL_CE_IMAGE": 14, "GCL_CE_TRANSFER": 17, "GCL_CE_STREAM": 18,
                   "GCL_CE_BATCH": 21, "GCL_CE_SPAN": 25,
                   "GCL_CE_TLB": 30, "GCL_GR_STAGE": 30}.get(tag, 5)
        if step < minimum:
            continue
        i = next(i for i, s in enumerate(rows) if prefix + tag + " " in s)
        line = rows[i]
        if tag == "GCL_GR_WAIT":
            wrong = "hybrid" if step == 59 else "busy"
            for value in (f"policy={wrong}", f"naps={GR_SERIES[step][3] if step == 59 else 0}"):
                reject(rows[:i] + [change(line, value)] + rows[i+1:], "wrong wait accounting")
                count += 1
        if tag == "GCL_GR_TIMING":
            short = GR_SERIES[step][3] - 1
            reject(rows[:i] + [change(line, f"polls={short}")] + rows[i+1:], "missing poll")
            count += 1
        for value in INVALID[tag].split():
            reject(rows[:i] + [change(line, value)] + rows[i+1:], f"{tag} {value}")
            count += 1
        other = "0000:00:00.0" if addr != "0000:00:00.0" else "0000:00:00.1"
        reject(rows[:i] + [line.replace(prefix, f"gcl_pci {other}: ")] + rows[i+1:], f"{tag} foreign PCI")
        # Move before all probe events and after all teardown events.
        rest = rows[:i] + rows[i+1:]
        reject([line] + rest, f"{tag} early")
        reject(rest + [line], f"{tag} late")
        count += 3
        if tag in ("GCL_VM", "GCL_CE_INFO", "GCL_CE_VRAM", "GCL_PRAMIN",
                   "GCL_CE_CONTEXT", "GCL_CE_CHANNEL", "GCL_CE_BIND", "GCL_CE_IMAGE",
                   "GCL_CE_TRANSFER", "GCL_CE_STREAM", "GCL_CE_BATCH", "GCL_CE_SPAN",
                   "GCL_CE_TLB", "GCL_GR_STAGE", "GCL_ROOT_ACK",
                   "GCL_GR_INFO", "GCL_GR_CONTEXT", "GCL_GR_RUN", "GCL_GR_STREAM",
                   "GCL_GR_BATCH", "GCL_GR_PROGRAM", "GCL_GR_SERIES", "GCL_GR_CHAIN", "GCL_GR_TIMING",
                   "GCL_GR_RESIDENT", "GCL_GR_WAIT"):
            # Move one event just after its required successor, inside the
            # valid interval. Check field counts even when values agree.
            after = {"GCL_CE_INFO": "GCL_CE_VRAM",
                     "GCL_CE_VRAM": "GCL_PRAMIN" if step >= 8 else "GCL_ROOT_ACK",
                     "GCL_PRAMIN": "GCL_CE_CONTEXT" if step >= 10 else "GCL_ROOT_ACK",
                     "GCL_CE_CONTEXT": "GCL_CE_CHANNEL" if step >= 11 else "GCL_ROOT_ACK",
                     "GCL_CE_CHANNEL": "GCL_CE_BIND" if step >= 12 else "GCL_ROOT_ACK",
                     "GCL_CE_BIND": "GCL_CE_IMAGE" if step >= 14 else "GCL_ROOT_ACK",
                     "GCL_CE_IMAGE": "GCL_CE_TRANSFER" if step >= 17 else "GCL_ROOT_ACK",
                     "GCL_CE_TRANSFER": "GCL_CE_STREAM" if step >= 18 else "GCL_ROOT_ACK",
                     "GCL_CE_STREAM": "GCL_CE_BATCH" if step >= 21 else "GCL_ROOT_ACK",
                     "GCL_CE_BATCH": "GCL_CE_SPAN" if step >= 25 else "GCL_ROOT_ACK",
                     "GCL_CE_SPAN": "GCL_CE_TLB" if step >= 30 else "GCL_ROOT_ACK",
                     "GCL_CE_TLB": "GCL_GR_STAGE", "GCL_GR_STAGE": "GCL_ROOT_ACK",
                     "GCL_GR_INFO": "GCL_PRAMIN", "GCL_GR_CONTEXT": "GCL_GR_RUN",
                     "GCL_GR_RUN": aggregate, "GCL_GR_STREAM": "GCL_ROOT_ACK",
                     "GCL_GR_BATCH": "GCL_ROOT_ACK", "GCL_GR_PROGRAM": "GCL_ROOT_ACK",
                     "GCL_GR_SERIES": "GCL_ROOT_ACK",
                     "GCL_GR_CHAIN": "GCL_GR_TIMING",
                     "GCL_GR_TIMING": "GCL_GR_RESIDENT" if step >= 55 else "GCL_ROOT_ACK",
                     "GCL_GR_RESIDENT": "GCL_GR_WAIT" if step >= 59 else "GCL_ROOT_ACK",
                     "GCL_GR_WAIT": "GCL_ROOT_ACK",
                     "GCL_ROOT_ACK": "GCL_VM", "GCL_VM": "GCL_LIVE"}[tag]
            if tag == "GCL_PRAMIN" and step in GR_CASES:
                after = "GCL_GR_CONTEXT"
            j = next(j for j, s in enumerate(rest) if prefix + after + " " in s)
            reject(rest[:j+1] + [line] + rest[j+1:], f"{tag} after {after}")
            reject(rows[:i] + [line + " " + line.split()[-1]] + rows[i+1:], f"{tag} duplicate field")
            count += 2
        if tag == "GCL_GR_INFO":
            sizes = stage["field"](line, "sizes", "[0-9,]+").split(",")
            for idx in (0, 1, 2, 3, 4, 7):
                bad = sizes.copy()
                bad[idx] = "0"
                reject(rows[:i] + [change(line, "sizes=" + ",".join(bad))] + rows[i+1:],
                       "missing required context buffer")
                count += 1
            size = int(stage["field"](line, "bytes", "[0-9]+"))
            pages = int(stage["field"](line, "pages", "[0-9]+"))
            for value in (f"bytes={size-4096}", f"bytes={size+4096}", f"pages={pages+1}",
                          f"pages={size//4096+1}"):
                reject(rows[:i] + [change(line, value)] + rows[i+1:], "wrong GR layout")
                count += 1
            # A matching root count cannot excuse a missing context page.
            extra = GR_SERIES[step][4] if step in GR_SERIES else int(step in GR_PROGRAMS)
            bad = [change(s, f"mapped_pages={pages+8+extra}") if prefix + "GCL_ROOT_ACK " in s
                   else s for s in rows]
            bad[i] = change(line, f"pages={pages-1}")
            reject(bad, "incomplete GR mapping and matching root count")
            count += 1
            for extra in (GR_STAGE, IMAGE[32], "GCL_CE_INFO count=1 engine=0 runlist=0 methods=1 scheduled=0 rc=0"):
                reject(rows[:i+1] + [prefix + extra] + rows[i+1:], "CE records in GR mode")
                count += 1
        if tag in ("GCL_GR_CONTEXT", "GCL_GR_RUN"):
            keys = ("golden", "compute", "enabled", "disabled") if tag == "GCL_GR_CONTEXT" else ("put", "get")
            for key in keys:
                wrong = int(stage["field"](line, key, "[0-9]+")) ^ 1
                reject(rows[:i] + [change(line, f"{key}={wrong}")] + rows[i+1:], f"wrong GR {key}")
                count += 1
            words = GR_CASES[step][0]
            if tag == "GCL_GR_CONTEXT":
                freed = int(stage["field"](line, "freed", "[012]"))
                values = (f"freed={(freed + 1) % 3}",)
            elif step in GR_PROGRAMS:
                release = int(GR_PROGRAMS[step][2], 16)
                values = ("words=128", "words=130", "checked=57344", "checked=61439",
                          "elapsed_ns=0", "release=00000000", f"release={release-1:08x}")
            elif step in GR_SERIES:
                release = int(stage["field"](line, "release", "[0-9a-f]{8}"), 16)
                values = ("words=0", "release=00000000", f"release={release-1:08x}",
                          "checked=57344", "elapsed_ns=0")
            elif words:
                values = ("words=0", "release=00000000", "checked=0", "elapsed_ns=0")
            else:
                values = ("words=1", "release=9c310086", "checked=57344", "elapsed_ns=1")
            for value in values:
                reject(rows[:i] + [change(line, value)] + rows[i+1:], f"unexpected GR {value}")
                count += 1
            for other, (n, _, ctx) in GR_CASES.items():
                if step in GR_SERIES and GR_SERIES[step] == GR_SERIES.get(other):
                    continue
                if step not in GR_PROGRAMS and other in GR_PROGRAMS:
                    continue
                if ((tag == "GCL_GR_CONTEXT" and ctx != GR_CASES[step][2])
                        or (tag == "GCL_GR_RUN" and other != step and
                            (n != words or step in GR_SERIES or step in GR_PROGRAMS))):
                    record = gr_records(other, 0)[0][2 if tag == "GCL_GR_CONTEXT" else 3]
                    reject(rows[:i] + [prefix + record] + rows[i+1:], f"{tag} for step {other}")
                    count += 1
        if tag == "GCL_GR_PROGRAM":
            _, _, _, before, crc = GR_PROGRAMS[step]
            for wrong in (before, "cef13743", "a4d8b021", f"{int(crc,16)^1:08x}"):
                reject(rows[:i] + [change(line, f"dst_crc32={wrong}")] + rows[i+1:],
                       "unmodified, copied or incorrect interpreter result")
                count += 1
            pos = next(j for j, s in enumerate(rows) if prefix + "GCL_GR_RUN " in s)
            for other, (program, instructions, _, _, dst) in GR_PROGRAMS.items():
                if step == other:
                    continue
                for value in (f"id={program}", f"instructions={instructions}", f"dst_crc32={dst}"):
                    reject(rows[:i] + [change(line, value)] + rows[i+1:], "wrong program profile")
                    count += 1
                run, record = gr_records(other, 0)[0][-2:]
                bad = rows.copy()
                bad[pos], bad[i] = prefix + run, prefix + record
                reject(bad, f"coherent program and dispatch for wrong step {other}")
                count += 1
        if tag in ("GCL_GR_STREAM", "GCL_GR_BATCH", "GCL_GR_SERIES", "GCL_GR_CHAIN"):
            _, _, jobs, kicks, extra, crc = GR_SERIES[step]
            pos = next(j for j, s in enumerate(rows) if prefix + "GCL_GR_RUN " in s)
            for value in (f"wraps={int(jobs < 512)}", f"done={jobs-1}", f"kicks={kicks-1}",
                          f"words={GR_CASES[step][0]}", f"dst_crc32={int(crc,16)^1:08x}"):
                reject(rows[:i] + [change(line, value)] + rows[i+1:], f"incorrect stream {value}")
                count += 1
            if tag == "GCL_GR_SERIES":
                require(crc == client_series_crc(), "wrong reference digest for client series")
                for value in ("checked=29761536", "checked=61440", "release=9c310089", "words=66951"):
                    reject(rows[:pos] + [change(rows[pos], value)] + rows[pos+1:],
                           f"wrong series dispatch {value}")
                    count += 1
                program = prefix + gr_records(52, 0)[0][-1]
                reject(rows[:i] + [program] + rows[i+1:], "single program instead of series")
                reject(rows[:i] + [program] + rows[i:], "extra program in series")
                count += 2
            if tag == "GCL_GR_CHAIN":
                src_crc = "9504d162" if step == 61 else "549fde87"
                require(chain_crc(jobs) == (src_crc, crc), "wrong final VRAM pages")
                swapped = change(change(line, f"src_crc32={crc}"), f"dst_crc32={src_crc}")
                reject(rows[:i] + [swapped] + rows[i+1:], "swapped chain pages")
                count += 1
                if step >= 56:
                    for n in (kicks + 1, jobs):
                        reject(rows[:i] + [change(line, f"kicks={n}")] + rows[i+1:], "wrong tail kick")
                        count += 1
                per_kick = 9 + extra if step >= 55 else 13
                subtotal = kicks * per_kick * 4096
                for n in (subtotal, subtotal + 4096, 519*15*4096,
                          27643904 if step >= 55 else 25518080, subtotal + 5*4096):
                    reject(rows[:pos] + [change(rows[pos], f"checked={n}")] + rows[pos+1:],
                           "incorrect number of chain data readbacks")
                    count += 1
            if tag == "GCL_GR_BATCH":
                for key in ("depth", "split", "tail"):
                    wrong = int(stage["field"](line, key, "[0-9]+")) ^ 1
                    reject(rows[:i] + [change(line, f"{key}={wrong}")] + rows[i+1:], f"wrong batch {key}")
                    count += 1
                reject(rows[:i] + [change(line, f"kicks={jobs}")] + rows[i+1:], "kick per job")
                reject(rows[:pos] + [change(rows[pos], f"checked={57344*jobs}")] + rows[pos+1:],
                       "single-slot byte count for a batch")
                count += 2
                if step in (47, 48):
                    checked = int(stage["field"](rows[pos], "checked", "[0-9]+"))
                    skipped = {47: 1, 48: 6}[step] * 6 * 4096
                    reject(rows[:pos] + [change(rows[pos], f"checked={checked-skipped}")] + rows[pos+1:],
                           "unchecked inactive batch slots")
                    count += 1
            # Test a sum inside the naive [kicks*min, kicks*max] range but
            # impossible when both extrema were actually observed.
            for low, high, elapsed, total in ((10, 20, kicks*10+9, kicks*20),
                                              (10, 20, kicks*20-9, kicks*20),
                                              (20, 10, kicks*15, kicks*20),
                                              (15, 15, kicks*15, kicks*15-1)):
                bad = rows.copy()
                bad[pos] = rows[pos].partition(" elapsed_ns=")[0] + f" elapsed_ns={elapsed} rc=0"
                tail = line.partition(" total_ns=")[2].partition(" ")[2]
                bad[i] = (line.partition(" min_ns=")[0] +
                          f" min_ns={low} max_ns={high} total_ns={total} {tail}")
                reject(bad, "inconsistent GR stream durations")
                count += 1
            for other in GR_SERIES:
                if GR_SERIES[step] != GR_SERIES[other]:
                    run, stream = gr_records(other, 0)[0][3:5]
                    bad = rows.copy()
                    bad[pos], bad[i] = prefix + run, prefix + stream
                    reject(bad, f"consistent stream for wrong step {other}")
                    count += 1
        if tag == "GCL_CE_VRAM":
            # Internally valid accounting from a different map.
            actual = int(stage["field"](line, "free_before", "[0-9]+"))
            held = int(stage["field"](line, "bytes", "[0-9]+"))
            wrong = held if actual != held else held + 4096
            bad = change(change(change(line, f"free_before={wrong}"),
                                f"free_held={wrong-held}"), f"free_after={wrong}")
            reject(rows[:i] + [bad] + rows[i+1:], "CE and MMU capacity mismatch")
            bad = change(line, f"written={int(step < 9)}")
            reject(rows[:i] + [bad] + rows[i+1:], "CE write flag for wrong step")
            count += 2
            if step >= 16:
                pins = 2 if step >= 17 else 3
                for value in (f"pages={pins}", f"bytes={4096*pins}", f"pinned_busy={pins}",
                              f"free_held={actual-4096*pins}"):
                    reject(rows[:i] + [change(line, value)] + rows[i+1:], f"wrong VRAM size {value}")
                    count += 1
            if step in RESERVATIONS:
                # Counting pages as independent pins incorrectly reports
                # four to ten busy allocations instead of three.
                bad = change(line, f"pinned_busy={RESERVATIONS[step][0]}")
                reject(rows[:i] + [bad] + rows[i+1:], "busy page count instead of pins")
                count += 1
            if step == 7:
                reject(rows[:i+1] + [prefix + PRAMIN[8]] + rows[i+1:], "PRAMIN during CE discovery")
                count += 1
        if tag == "GCL_PRAMIN":
            # A complete, successful record for the opposite access mode
            # must fail even if the corresponding CE flag was also changed.
            wrong = 9 if step == 8 else 8
            wrong_mode = rows[:i] + [prefix + PRAMIN[wrong]] + rows[i+1:]
            reject(wrong_mode, "PRAMIN record for wrong step")
            reject([change(s, f"written={int(wrong == 9)}") if prefix + "GCL_CE_VRAM " in s
                    else s for s in wrong_mode], "PRAMIN and CE flags for wrong step")
            count += 2
            if step >= 9:
                bad = change(line, f"flushes={3 if step >= 10 else 4}")
                reject(rows[:i] + [bad] + rows[i+1:], "flush count for wrong CE mode")
                count += 1
            if step == 9:
                info = next(s for s in rows if prefix + "GCL_CE_INFO " in s)
                extra = CONTEXT.format(methods=stage["field"](info, "methods", "[0-9]+"))
                reject(rows[:i+1] + [prefix + extra] + rows[i+1:], "CE context during PRAMIN test")
                count += 1
        if tag == "GCL_CE_CONTEXT":
            # In range for both reports, but different from CE discovery.
            methods = stage["field"](line, "methods", "[0-9]+")
            bad = change(line, "methods=1" if methods != "1" else "methods=65536")
            reject(rows[:i] + [bad] + rows[i+1:], "context methods size differs from CE discovery")
            count += 1
            if step == 10:
                reject(rows[:i+1] + [prefix + CHANNEL.format(bound=0, scheduled=0)] + rows[i+1:],
                       "channel during context setup")
                count += 1
        if tag == "GCL_CE_CHANNEL":
            bad = change(line, f"bound={int(step < 12)}")
            reject(rows[:i] + [bad] + rows[i+1:], "wrong channel binding flag")
            bad = change(line, f"scheduled={int(step < 15)}")
            reject(rows[:i] + [bad] + rows[i+1:], "wrong channel scheduling flag")
            count += 2
            if step == 11:
                info = next(s for s in rows if prefix + "GCL_CE_INFO " in s)
                extra = BIND[12].format(engine=stage["field"](info, "engine", "[0-9]+"))
                reject(rows[:i+1] + [prefix + extra] + rows[i+1:], "binding during channel allocation")
                count += 1
        if tag == "GCL_CE_BIND":
            engine = stage["field"](line, "engine", "[0-9]+")
            bad = change(line, "engine=1" if engine == "0" else "engine=0")
            reject(rows[:i] + [bad] + rows[i+1:], "engine differs from CE discovery")
            other = BIND[13 if step == 12 else 12].format(engine=engine)
            reject(rows[:i] + [prefix + other] + rows[i+1:], "object lifecycle for wrong step")
            bad = change(line, f"submitted={int(step < 16)}")
            reject(rows[:i] + [bad] + rows[i+1:], "wrong CE submission flag")
            count += 3
            for value in other.split()[3:7]:
                reject(rows[:i] + [change(line, value)] + rows[i+1:], f"partial object lifecycle {value}")
                count += 1
            if step == 13:
                reject(rows[:i+1] + [prefix + IMAGE[14]] + rows[i+1:], "image during object allocation")
                count += 1
        if tag == "GCL_CE_IMAGE":
            if step == 16:
                reject(rows[:i+1] + [prefix + TRANSFER[17]] + rows[i+1:], "round trip during one-way copy")
                count += 1
            for value in (("pages=5", "guards=6") if step >= 17 else ("pages=6", "guards=7")):
                reject(rows[:i] + [change(line, value)] + rows[i+1:], f"wrong image size {value}")
                count += 1
            # A complete event for a different mode must be rejected, as
            # must a partial copy or a channel left running after scheduling.
            for other_step, image in IMAGE.items():
                if image != IMAGE[step]:
                    reject(rows[:i] + [prefix + image] + rows[i+1:], f"image for step {other_step}")
                    count += 1
            for key in ("scheduled", "stopped", "put", "get", "fence", "checked"):
                actual = int(stage["field"](line, key, "[0-9]+"))
                value = (4096 if key == "checked" else 1) if not actual else 0
                wrong = change(line, f"{key}={value}")
                reject(rows[:i] + [wrong] + rows[i+1:], f"inconsistent image {key}")
                count += 1
        if tag in ("GCL_CE_IMAGE", "GCL_CE_TRANSFER") and step >= 21:
            # The entire allocation needs verification and restoration,
            # even when the last group uses fewer lanes.
            for key in ("checked",) if tag == "GCL_CE_IMAGE" else ("readback", "restored"):
                for size in {24: (4096, 16384), 28: (4096, 131072)}.get(step, (4096,)):
                    reject(rows[:i] + [change(line, f"{key}={size}")] + rows[i+1:],
                           f"partial batch {tag} {key}")
                    count += 1
        if tag == "GCL_CE_TRANSFER":
            if step == 17:
                extra = STREAM[18].format(ns=12345)
                reject(rows[:i+1] + [prefix + extra] + rows[i+1:], "stream during a single round trip")
                count += 1
            for other, transfer in TRANSFER.items():
                if transfer != TRANSFER[step]:
                    reject(rows[:i] + [prefix + transfer] + rows[i+1:], f"transfer counts for step {other}")
                    count += 1
        if tag == "GCL_CE_STREAM":
            wait = "wait_ns=" + stage["field"](line, "wait_ns", "[0-9]+")
            elapsed = "elapsed_ns=" + stage["field"](line, "elapsed_ns", "[0-9]+")
            timing = f"{wait} {elapsed}"
            for bad in (elapsed, f"{wait} {timing}", f"{elapsed} {wait}",
                        "wait_ns=2 elapsed_ns=1"):
                reject(rows[:i] + [line.replace(timing, bad)] + rows[i+1:],
                       f"invalid stream timing {bad}")
                count += 1
            for other, stream in STREAM.items():
                # The contiguous and striped 64 KiB runs have identical
                # counters. Only the span report distinguishes them.
                if (stream, IMAGE[other], TRANSFER[other]) == (STREAM[step], IMAGE[step], TRANSFER[step]):
                    continue
                wrong = stream.format(ns=12345)
                if stream != STREAM[step]:
                    reject(rows[:i] + [prefix + wrong] + rows[i+1:], f"stream for step {other}")
                    count += 1
                # Even a mutually consistent image, transfer count and
                # timing report must agree with the requested engine step.
                swapped = [s.replace(IMAGE[step], IMAGE[other]).replace(TRANSFER[step], TRANSFER[other])
                           for s in rows]
                swapped[i] = prefix + wrong
                reject(swapped, f"complete stream profile for step {other}")
                count += 1
            if step in (20, 23, 24, 28, 32):
                bad = change(line, "wraps=0")
                reject(rows[:i] + [bad] + rows[i+1:], "missing wraps")
                count += 1
            if step in (18, 19, 20):
                reject(rows[:i+1] + [prefix + BATCH[step+3]] + rows[i+1:], "batch in serial run")
                count += 1
        if tag == "GCL_CE_BATCH":
            for other, batch in BATCH.items():
                if batch != BATCH[step]:
                    reject(rows[:i] + [prefix + batch] + rows[i+1:], f"batch for step {other}")
                    count += 1
            for key in ("depth", "groups", "kicks", "split", "tail"):
                current = int(stage["field"](line, key, "[0-9]+"))
                for value in (current + 1, max(0, current - 1)):
                    if value != current:
                        reject(rows[:i] + [change(line, f"{key}={value}")] + rows[i+1:],
                               f"miscounted batch {key}")
                        count += 1
            if step in (24, 28):
                full = 148 if step == 24 else 346
                for bad in (change(line, "split=0"), change(line, "tail=0"),
                            change(change(line, f"groups={full}"), f"kicks={full}")):
                    reject(rows[:i] + [bad] + rows[i+1:], "ignored ring split or partial final group")
                    count += 1
            if step == 24:
                reject(rows[:i+1] + [prefix + SPAN[25]] + rows[i+1:], "span in single-page batch")
                count += 1
        if tag == "GCL_CE_SPAN":
            for other, span in SPAN.items():
                if other != step:
                    reject(rows[:i] + [prefix + span] + rows[i+1:], f"span for step {other}")
                    count += 1
            reject(rows[:i] + [change(line, f"striped={int(step not in (28, 29))}")] + rows[i+1:],
                   "wrong physical page order")
            count += 1
            for key in ("pages", "src_cross", "mid_cross", "dst_cross"):
                value = int(stage["field"](line, key, "[0-9]+"))
                for n in (value - 1, value + 1):
                    reject(rows[:i] + [change(line, f"{key}={n}")] + rows[i+1:], f"wrong {key}")
                    count += 1
            index = next(j for j, s in enumerate(rows) if prefix + "GCL_CE_IMAGE " in s)
            extra = change(rows[index], f"guards={RESERVATIONS[step][3] + 1}")
            reject(rows[:index] + [extra] + rows[index+1:], "guard after every mapped page")
            count += 1
            if step < 30:
                for extra in (TLB[30], GR_STAGE):
                    reject(rows[:i+1] + [prefix + extra] + rows[i+1:], "unexpected TLB or GR report")
                    count += 1
        if tag == "GCL_CE_TLB":
            # A consistent set of counters must still match this batch run.
            swaps = int(stage["field"](line, "swaps", "[0-9]+"))
            for n in (swaps - 1, swaps + 1):
                bad = (f"GCL_CE_TLB swaps={n} issued={n} ack={n} retired={n} "
                       f"active={n%2} scope=sys rc=0")
                reject(rows[:i] + [prefix + bad] + rows[i+1:], "miscounted remaps")
                count += 1
            for other, tlb in TLB.items():
                if step != other:
                    reject(rows[:i] + [prefix + tlb] + rows[i+1:], f"TLB report for step {other}")
                    count += 1
        if tag == "GCL_ROOT_ACK":
            if step in GR_CASES:
                mapped = int(stage["field"](line, "mapped_pages", "[0-9]+"))
                counts = [mapped-9, mapped-2, mapped-1, mapped+1]
                if step in GR_SERIES and GR_SERIES[step][4]:
                    counts.extend((mapped-6, mapped-GR_SERIES[step][4]))
                for n in set(counts):
                    reject(rows[:i] + [change(line, f"mapped_pages={n}")] + rows[i+1:],
                           "incorrect GR root accounting")
                    count += 1
            elif step == 32:
                for extra in gr_records(33, 0)[0]:
                    reject(rows[:i] + [prefix + extra] + rows[i:], "GR lifecycle in CE mode")
                    count += 1
            for pages in (0, 5, 6, 8, 9, 15, 23, 24, 27, 147, 195):
                if f"mapped_pages={pages}" not in line.split():
                    bad = change(line, f"mapped_pages={pages}")
                    reject(rows[:i] + [bad] + rows[i+1:], "wrong number of GPU mappings")
                    count += 1
        if tag == "GCL_LIVE":
            event = line.split(prefix)[-1]
            live_fields(event, step)
            tx = int(stage["field"](event, "tx", "[0-9]+"))
            inner = event.partition(" seq=")[2].split()[0].split(",")[1]
            short = change(change(line, f"rx={tx-1}"), f"seq={tx-2},{inner}")
            reject(rows[:i] + [short] + rows[i+1:], "short RX with consistent sequence")
            count += 1
            if step in GR_CASES:
                for n in (17, 22, 23, 25, 30, 33):
                    if n != tx:
                        bad = change(change(line, f"tx={n}"), f"cmd={n},{n}")
                        reject(rows[:i] + [bad] + rows[i+1:], "wrong GR RPC profile")
                        count += 1
            elif step >= 11:
                previous = 21 if step >= 15 else {11: 16, 12: 18, 13: 19, 14: 19}[step]
                cmd = f"cmd={previous},{previous}"
                short = change(line, f"tx={previous}")
                for bad in (short, change(line, cmd), change(short, cmd)):
                    reject(rows[:i] + [bad] + rows[i+1:], "missing CE RPCs")
                    count += 1
            for value in DIAGNOSTICS.split():
                bad = change(event, value)
                reject(rows[:i] + [change(line, value)] + rows[i+1:], f"{tag} {value}")
                count += 1
                try:
                    live_fields(bad, step)
                except ValueError:
                    diagnostics += 1
                else:
                    raise ValueError(f"diagnostic accepted {value}")
    return step, count, diagnostics


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    stage["add_mode_args"](parser)
    parser.add_argument("--module", type=Path)
    parser.add_argument("logs", nargs="*", type=Path)
    args = parser.parse_args()
    if bool(args.module) != bool(args.logs):
        parser.error("--module and at least one service log must be supplied together")
    if not args.logs:
        for step in (args.step,) if args.step else range(3, 62):
            for sec2 in (0,) if step == 3 else (0, 1):
                _, count, extra = check(*fixture(step, sec2), expected=step)
                print(f"PASS synthetic step={step} unload_sec2={sec2} negative={count} extra={extra}")
        return
    digest = hashlib.sha256(args.module.read_bytes()).hexdigest()
    seen = set()
    for path in args.logs:
        try:
            require(path.suffix == ".log" and not path.name.endswith(".kernel.log")
                    and path.resolve() not in seen, "expected distinct service logs")
            seen.add(path.resolve())
            data = path.read_text(encoding="utf-8"), path.with_suffix(".kernel.log").read_text(encoding="utf-8")
            step, count, extra = check(*data, digest, args.step)
            print(f"PASS replay log={path} step={step} sha256={digest} negative={count} extra={extra}")
        except (ValueError, OSError) as exc:
            raise ValueError(f"{path}: {exc}") from exc


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError) as error:
        sys.exit(f"FAIL live log: {error}")
