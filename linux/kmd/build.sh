#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="/mnt/epyc4tb/gpu-compute-lab"
KMD_SRC="$REPO_ROOT/linux/kmd"
BUILD_DIR="/tmp/gcl_kmd_build"
OUT_DIR="/mnt/epyc4tb/Temp/linux_build"

rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR/rs"

# 1. Copy Linux KMD sources & Makefile
cp "$KMD_SRC/gcl_uapi_ioctl.h" \
   "$KMD_SRC/gcl_linux_pal.h" \
   "$KMD_SRC/gcl_policy_shim_linux.c" \
   "$KMD_SRC/gcl_kmd_linux.c" \
   "$KMD_SRC/gcl_gpu_unlock_linux.c" \
   "$KMD_SRC/Makefile" \
   "$BUILD_DIR/"
cp -r "$KMD_SRC/gpu_unlock" "$BUILD_DIR/"

# 2. Copy read-only Windows hardware core & SASS headers into build staging
cp "$REPO_ROOT/win/gcl_kmdf/gcl_hw.h" \
   "$REPO_ROOT/win/gcl_kmdf/gcl_hw.c" \
   "$REPO_ROOT/win/gcl_kmdf/gcl_copy_sass.h" \
   "$REPO_ROOT/win/gcl_kmdf/gcl_copy2d_sass.h" \
   "$BUILD_DIR/"

# 3. Copy Rust kernel policy sources into build staging
cp "$REPO_ROOT/kernel/"*.rs "$BUILD_DIR/rs/"
cp "$REPO_ROOT/kernel/"*.sm86 "$BUILD_DIR/rs/" 2>/dev/null || true

# 4. Adapt staged gcl_hw.h & gcl_hw.c in /tmp/gcl_kmd_build/ for Linux GCC + SMAP
python3 - "$BUILD_DIR/gcl_hw.h" "$BUILD_DIR/gcl_hw.c" <<'PY'
import sys

hw_h, hw_c = sys.argv[1], sys.argv[2]

with open(hw_h, "r", encoding="utf-8") as f:
    s = f.read().replace("\r\n", "\n")

old_inc = """#include <ntddk.h>
#include <wdf.h>
#include <wdmguid.h>
#include "gcl6_uapi.h\""""
new_inc = """#include "gcl_linux_pal.h"
#include "gcl_uapi_ioctl.h\""""
assert old_inc in s, "gcl_hw.h header include block not found"
s = s.replace(old_inc, new_inc, 1)
with open(hw_h, "w", encoding="utf-8") as f:
    f.write(s)

with open(hw_c, "r", encoding="utf-8") as f:
    c = f.read().replace("\r\n", "\n")

repls = [
    (
        """                __try {
                    ProbeForRead(UserBuf, (SIZE_T)copyLen, 1);
                    RtlCopyMemory(Hw->CodeArenaBuf[0].Cpu, UserBuf, (SIZE_T)copyLen);
                } __except (EXCEPTION_EXECUTE_HANDLER) {
                    return STATUS_ACCESS_VIOLATION;
                }""",
        """                if (!NT_SUCCESS(gcl_pal_copy_from_user(Hw->CodeArenaBuf[0].Cpu, UserBuf, (SIZE_T)copyLen))) {
                    return STATUS_ACCESS_VIOLATION;
                }"""
    ),
    (
        """                __try {
                    ProbeForWrite(UserBuf, (SIZE_T)copyLen, 1);
                    RtlCopyMemory(UserBuf, Hw->CodeArenaBuf[0].Cpu, (SIZE_T)copyLen);
                } __except (EXCEPTION_EXECUTE_HANDLER) {
                    return STATUS_ACCESS_VIOLATION;
                }""",
        """                if (!NT_SUCCESS(gcl_pal_copy_to_user(UserBuf, Hw->CodeArenaBuf[0].Cpu, (SIZE_T)copyLen))) {
                    return STATUS_ACCESS_VIOLATION;
                }"""
    ),
    (
        """            __try {
                MmProbeAndLockPages(mdl, UserMode, IsWrite ? IoReadAccess : IoWriteAccess);
                locked = TRUE;
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                IoFreeMdl(mdl);
                st = STATUS_ACCESS_VIOLATION;
                break;
            }""",
        """            st = gcl_pal_lock_mdl(Hw->DmaEnabler, mdl, IsWrite ? IoReadAccess : IoWriteAccess);
            if (!NT_SUCCESS(st)) {
                IoFreeMdl(mdl);
                break;
            }
            locked = TRUE;"""
    ),
]

for old, new in repls:
    assert old in c, f"Expected block not found in gcl_hw.c:\n{old}"
    c = c.replace(old, new, 1)

with open(hw_c, "w", encoding="utf-8") as f:
    f.write(c)
print("Staged gcl_hw.h and gcl_hw.c cleanly.")
PY

# 5. Build Linux kernel module against running kernel headers
KVER="$(uname -r)"
make -C "/lib/modules/$KVER/build" M="$BUILD_DIR" modules

# 6. Verify module and copy artifact
modinfo "$BUILD_DIR/gcl_kmd.ko"
mkdir -p "$OUT_DIR"
cp "$BUILD_DIR/gcl_kmd.ko" "$OUT_DIR/gcl_kmd.ko"
ls -la "$OUT_DIR/gcl_kmd.ko"
