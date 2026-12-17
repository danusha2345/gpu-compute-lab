#!/usr/bin/env python3
"""Build the standalone SM86 verifier. No CUDA runtime or GPU access."""
import argparse
import hashlib
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / "target"
CUBINS = TARGET / "ga102-cubins"
elf_text = runpy.run_path(str(ROOT / "lab/verify-transform.py"))["elf_text"]
# Complete 12.8.93 cubins produced from the checked-in PTX. In particular,
# --reuse never trusts a foreign ELF solely because one section matched.
shaders = [
    ("transform", 10, 376, "95e076695f75f1a153034cfe0548833051c1c83d9ea1e9112c65cdd300ca5949"),
    ("interpreter", 23, 384, "4979150fb18d36e0515d1b8f0df840109b6f90600b40f1ea8c11878ed19880c1"),
]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ptxas", default="ptxas")
    parser.add_argument("--reuse", action="store_true", help="use target/ga102-cubins from ptxas 12.8.93")
    parser.add_argument("--prepare-only", action="store_true", help="verify and stage cubins without rustc")
    args = parser.parse_args()
    TARGET.mkdir(exist_ok=True)
    if not args.reuse:
        subprocess.run([args.ptxas, "--version"], check=True)
    with tempfile.TemporaryDirectory(dir=TARGET) as tmp:
        stage = Path(tmp)
        for name, regs, cb0, expected in shaders:
            path = stage / f"{name}.cubin"
            if args.reuse:
                path.write_bytes((CUBINS / path.name).read_bytes())
            else:
                subprocess.run([args.ptxas, "-arch=sm_86", "-o", str(path),
                                str(ROOT / f"kernel/{name}_sm86.ptx")], check=True)
            blob = path.read_bytes()
            text = elf_text(blob, name, regs, cb0)
            same = text == (ROOT / f"kernel/{name}.sm86").read_bytes()
            digest = hashlib.sha256(blob).hexdigest()
            print(f"SM86 name={name} bytes={len(text)} text_equal={int(same)} "
                  f"text_sha256={hashlib.sha256(text).hexdigest()} cubin_sha256={digest}", flush=True)
            if not same or digest != expected:
                raise SystemExit(f"Refusing unpinned {name} cubin. Assemble with ptxas 12.8.93.")
        if not args.reuse:
            CUBINS.mkdir(exist_ok=True)
            for path in stage.glob("*.cubin"):
                (CUBINS / path.name).write_bytes(path.read_bytes())
        if args.prepare_only:
            return
        if sys.platform != "linux":
            raise SystemExit("Compile the verifier on Linux. Use --prepare-only to stage cubins elsewhere.")
        env = dict(os.environ, GCL_CUBIN_DIR=str(stage))
        flags = ["rustc", "--edition=2024", "-Dwarnings", "-O", "lab/ga102-smoke.rs"]
        subprocess.run([*flags, "--test", "-o", str(stage / "tests")], cwd=ROOT, env=env, check=True)
        subprocess.run([str(stage / "tests")], check=True)
        exe = stage / "ga102-smoke"
        subprocess.run([*flags, "-o", str(exe)], cwd=ROOT, env=env, check=True)
        subprocess.run([str(exe), "--self-test"], check=True)
        exe.replace(TARGET / exe.name)
        print("Built target/ga102-smoke. CPU checks only.")


if __name__ == "__main__":
    main()
