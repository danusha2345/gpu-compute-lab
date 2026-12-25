#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-only
set -euo pipefail
cd "$(dirname "$0")/.."
base=$PWD/target/nv18
tree=$base/linux-source-7.3.0/drivers/gpu/drm/nouveau
out=$base/obj
mkdir -p "$base"
if [[ ! -f $tree/nvkm/subdev/mmu/vmmgp100.c ]]; then
    (
        cd "$base"
        apt-get download linux-source-7.3.0=7.3.0-11.12
        echo 'fd4650800524698e2dec4952f32fb138f611a11d2d4b48f8a5802ef00712f288  linux-source-7.3.0_7.3.0-11.12_all.deb' | sha256sum -c -
        dpkg-deb -x linux-source-7.3.0_7.3.0-11.12_all.deb pk
        tar -xf pk/usr/src/linux-source-7.3.0.tar.bz2 linux-source-7.3.0/drivers/gpu/drm/nouveau
    )
fi
echo "75ebc73311b04e7237151d68b812b76d5717e853b464be254a9f625d5f3f2967  $tree/nvkm/subdev/mmu/vmmgp100.c" | sha256sum -c -
if [[ ! -e $out/.prepared ]]; then
    mkdir -p "$out"
    cp -a "$tree"/{nvkm,nvif,include,nouveau_nvif.c} "$out/"
    sed -i '/^#include "nouveau_drv.h"/d' "$out/nouveau_nvif.c"
    sed -i '/^#include "vmm.h"/a extern u64 gcl_direct_leaf(const dma_addr_t *, u64);' "$out/nvkm/subdev/mmu/vmmgp100.c"
    sed -i 's/const u64 data = (\*map->dma++ >> 4) | map->type;/const u64 data = gcl_direct_leaf(map->dma++, map->type);/' "$out/nvkm/subdev/mmu/vmmgp100.c"
    grep -q 'gcl_direct_leaf(map->dma++' "$out/nvkm/subdev/mmu/vmmgp100.c"
    touch "$out/.prepared"
fi
vmm=$out/nvkm/subdev/mmu/vmmgp100.c
if ! grep -q 'gcl_direct_vram(data)' "$vmm"; then
    sed -i '/^#include "vmm.h"/a extern u64 gcl_direct_vram(u64);' "$vmm"
    sed -i '/^gp100_vmm_pgt_pte(/,/^}/s/VMM_WO064(pt, vmm, ptei++ \* 8, data);/const u64 entry = gcl_direct_vram(data);\n\t\tVMM_WO064(pt, vmm, ptei++ * 8, entry);/' "$vmm"
    grep -q 'gcl_direct_vram(data)' "$vmm"
fi
# Tegra-only devfreq uses the DRM frontend. Select its existing non-Tegra stub.
if grep -q '^#if defined(CONFIG_PM_DEVFREQ)' "$out/nvkm/subdev/clk/gk20a_devfreq.h"; then
    sed -i 's/^#if defined(CONFIG_PM_DEVFREQ)/#if 0/' "$out/nvkm/subdev/clk/gk20a_devfreq.h"
    sed -i '/gk20a_devfreq.o/d' "$out/nvkm/subdev/clk/Kbuild"
fi
if ! grep -q 'core/event.h' "$out/nouveau_nvif.c"; then
    sed -i '/^#include <core\/client.h>/a #include <core/event.h>' "$out/nouveau_nvif.c"
fi
(
    cd "$out"
    sha256sum --check <<'HASHES'
fbf13cd6a6b44c023949be3bd8961cef99238e383546d92cfaff8a6b08e6b0aa  nvkm/subdev/mmu/vmmgp100.c
14b52b37a98e24c631139a721c60361e11bc7c373fb008898e928b7f6065faf5  nvkm/subdev/clk/Kbuild
23c89a22a253d4b925ab4a0eabe5c50b225f8522bbba653f7d89370e28bc79f2  nvkm/subdev/clk/gk20a_devfreq.h
0650c87f37eca9851c969e0f18b5fdbaed66cea94b65446ef497a3e552aa6c58  nouveau_nvif.c
HASHES
)
for f in kernel/direct/* kernel/{ce,nv_mmu,gpfifo,mmu_pte,bar1_window}.rs kernel/bar1_linux.{h,c} kernel/gcl_uapi.h; do
    cmp -s "$f" "$out/$(basename "$f")" || cp "$f" "$out/"
done
sed -n '/^GCL_RUSTC/,/^# Linux modules/p' kernel/Makefile > "$out/rust.mk"
make -C "/lib/modules/$(uname -r)/build" M="$out" CC=gcc-15 -j24 modules
mkdir -p target/direct
objcopy --strip-debug "$out/gcl_direct.ko" target/direct/gcl_direct.ko
modinfo target/direct/gcl_direct.ko | grep -E '^(name|depends|vermagic|license):'
sha256sum target/direct/gcl_direct.ko
