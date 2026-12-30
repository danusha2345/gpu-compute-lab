#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="${GCL_REPO_ROOT:-$(cd "$SCRIPT_DIR/../.." && pwd)}"
KMD_SRC="$REPO_ROOT/linux/kmd"
BUILD_DIR="${GCL_KMD_BUILD_DIR:-/tmp/gcl_kmd_build}"
OUT_DIR="${GCL_LINUX_OUT_DIR:-/mnt/epyc4tb/Temp/linux_build}"

rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR/rs"

# 1. Copy Linux KMD sources, DRM/KMS header & Makefile
cp "$KMD_SRC/gcl_uapi_ioctl.h" \
   "$KMD_SRC/gcl_linux_pal.h" \
   "$KMD_SRC/gcl_drm_kms.h" \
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

# 3. Copy Rust kernel policy sources & shared FFI header into build staging
cp "$REPO_ROOT/kernel/"*.rs "$BUILD_DIR/rs/"
cp "$REPO_ROOT/kernel/"*.sm86 "$BUILD_DIR/rs/" 2>/dev/null || true
cp "$REPO_ROOT/kernel/gcl_rs.h" "$BUILD_DIR/gcl_rs.h"
cp "$REPO_ROOT/kernel/gpu_unlock_gates.h" "$BUILD_DIR/gpu_unlock_gates.h"

# 4. Adapt staged gcl_hw.h, gcl_hw.c & gcl_rs.h in $BUILD_DIR for Linux GCC + SMAP
python3 - "$BUILD_DIR/gcl_hw.h" "$BUILD_DIR/gcl_hw.c" "$BUILD_DIR/gcl_rs.h" <<'PY'
import sys

hw_h, hw_c, rs_h = sys.argv[1], sys.argv[2], sys.argv[3]

with open(hw_h, "r", encoding="utf-8") as f:
    s = f.read().replace("\r\n", "\n")

old_inc_v3 = (
    "#include <ntddk.h>\n"
    "#ifndef GCL_WDDM_HOST\n"
    "#include <wdf.h>\n"
    "#endif\n"
    "#include <wdmguid.h>\n"
    '#include "gcl6_uapi.h"'
)
old_inc_v2 = (
    "#include <ntddk.h>\n"
    "#include <wdf.h>\n"
    "#include <wdmguid.h>\n"
    '#include "gcl6_uapi.h"'
)
new_inc = (
    '#include "gcl_linux_pal.h"\n'
    '#include "gcl_uapi_ioctl.h"'
)
if old_inc_v3 in s:
    s = s.replace(old_inc_v3, new_inc, 1)
elif old_inc_v2 in s:
    s = s.replace(old_inc_v2, new_inc, 1)
else:
    raise AssertionError("gcl_hw.h header include block not found")
with open(hw_h, "w", encoding="utf-8") as f:
    f.write(s)

with open(rs_h, "r", encoding="utf-8") as f:
    r = f.read().replace("\r\n", "\n")
r = r.replace("#include <stddef.h>\n#include <stdint.h>", "#include <linux/types.h>", 1)
with open(rs_h, "w", encoding="utf-8") as f:
    f.write(r)

with open(hw_c, "r", encoding="utf-8") as f:
    c = f.read().replace("\r\n", "\n")

c = c.replace('#include "../../kernel/gcl_rs.h"', '#include "gcl_rs.h"', 1)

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
print("Staged gcl_hw.h, gcl_hw.c, and gcl_rs.h cleanly.")
PY

# 5. Build Linux kernel module against running kernel headers
KVER="${GCL_KVER:-$(uname -r)}"
sed -i 's|../../../kernel/gcl_rs.h|../gcl_rs.h|g' "$BUILD_DIR/gpu_unlock/unlock_610.c"
sed -i 's|../../../kernel/gpu_unlock_gates.h|../gpu_unlock_gates.h|g' "$BUILD_DIR/gpu_unlock/unlock_610.c"
make -C "/lib/modules/$KVER/build" M="$BUILD_DIR" modules

# 6. Verify module and copy artifact
modinfo "$BUILD_DIR/gcl_kmd.ko"
if [[ -d "$(dirname "$OUT_DIR")" ]] && mkdir -p "$OUT_DIR" 2>/dev/null; then
    cp -f "$BUILD_DIR/gcl_kmd.ko" "$OUT_DIR/gcl_kmd.ko"
    ls -la "$OUT_DIR/gcl_kmd.ko"
fi
