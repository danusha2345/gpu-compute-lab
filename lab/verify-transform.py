#!/usr/bin/env python3
"""Offline verification of the SM86 shader. Never load a CUDA driver."""
import argparse
import hashlib
from pathlib import Path
import re
import struct
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent
EXPECTED = "936232143ad19b73262708c9390bba291ab45a3a0f3972cbf8d74bc7af4bc1aa"


def check(ok, what):
    if not ok:
        raise SystemExit("Mismatch: " + what)


def elf_text(blob):
    check(blob[:6] == b"\x7fELF\x02\x01", "ELF64 little-endian")
    header = struct.unpack_from("<16sHHIQQQIHHHHHH", blob)
    check(header[2] == 190 and header[7] & 0xff == 86, "CUDA sm_86")
    start, stride, count, names = header[6], *header[-3:]
    check(stride == 64 and 0 < names < count, "section table")
    sections = [struct.unpack_from("<IIQQQQIIQQ", blob, start + i * stride)
                for i in range(count)]

    def data(section):
        offset, n = section[4:6]
        check(offset+n <= len(blob), "section extent")
        return blob[offset:offset+n]

    strings = data(sections[names])
    by_name = {strings[s[0]:].split(b"\x00", 1)[0]: (i, s)
               for i, s in enumerate(sections)}
    index, text = by_name[b".text.gcl_transform"]
    check(text[7] >> 24 == 10 and text[2] & 4, "register count and execute flag")
    check(by_name[b".nv.constant0.gcl_transform"][1][5] == 376, "CB0 size")
    check(not any(s[1] in (4, 9) and s[7] == index for s in sections),
          "unexpected text relocation")
    return data(text)


def tool(*args):
    return subprocess.run(args, check=True, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, text=True).stdout


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ptxas", default="ptxas")
    parser.add_argument("--cuobjdump", default="cuobjdump")
    parser.add_argument("--module", type=Path, help="verify code in the lab kernel module")
    args = parser.parse_args()
    program = (ROOT/"kernel/transform.sm86").read_bytes()
    check(len(program) == 512 and hashlib.sha256(program).hexdigest() == EXPECTED,
          "pinned shader")
    with tempfile.TemporaryDirectory() as d:
        cubin = Path(d)/"shader.cubin"
        print(tool(args.ptxas, "--version").splitlines()[-1])
        tool(args.ptxas, "-arch=sm_86", "-o", cubin, ROOT/"kernel/transform_sm86.ptx")
        check(elf_text(cubin.read_bytes()) == program, "rebuilt .text")
        sass = tool(args.cuobjdump, "-sass", cubin)
        for field in ["160", "168", "170", "174", "118"]:
            check(f"c[0x0][0x{field}]" in sass, "CB0 reference " + field)
        for inst in ["LDG.E", "IMAD", "LOP3.LUT", "STG.E", "EXIT"]:
            check(inst in sass, "instruction " + inst)
        resource = tool(args.cuobjdump, "-res-usage", cubin)
        check(re.search(r"REG:10\s+STACK:0\s+SHARED:0\s+LOCAL:0\s+CONSTANT\[0\]:376",
                        resource), "resource usage")
    if args.module:
        check(program in args.module.read_bytes(), "embedded module code")
    print("GCL_SHADER sm=86 bytes=512 registers=10 cb0=376 sha256=" + EXPECTED)
    print("Offline verification only. No GPU execution.")


if __name__ == "__main__":
    main()
