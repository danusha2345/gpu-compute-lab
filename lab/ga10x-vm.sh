#!/usr/bin/env bash
# Build a PRIVATE initramfs containing only explicitly supplied local firmware.
# Do not redistribute it. Standard build-vm.sh never includes firmware.
set -euo pipefail
cd "$(dirname "$0")/.."
vm=$PWD/target/vm
fw=$(realpath "${GCL_GA10X_FW_DIR:?set the uncompressed GA102 GSP directory}")
tmp=$(mktemp -d /tmp/gcl-radix.XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
umask 077
busy=${GCL_CACHE:-$PWD/target/debs}/busybox-static_1.35.0-4+deb12u1+b1_amd64.deb
printf '%s  %s\n' 3d3fdbe91d4660c873e14b092c213fe81c1da6362daa236eb25d0171eb108744 "$busy" | sha256sum -c -
dpkg-deb -x "$busy" "$tmp/tools"
# Reuse the exact tested module and BusyBox. There is no host driver setup.
(
    cd "$tmp"
    gzip -dc "$vm/initrd.gz" | tools/bin/busybox cpio -idu
    cmp "$vm/gcl_pci.ko" gcl_pci.ko
    mkdir -p lib/firmware/nvidia/ga102/gsp
    for kind in gsp booter_load booter_unload bootloader; do
        cp "$fw/$kind-535.113.01.bin" lib/firmware/nvidia/ga102/gsp/
    done
    install -m755 "$vm/../../lab/ga10x-init.sh" init
    # Include the minimal boot tree only. No host paths or network.
    find bin dev sys proc lib init gcl_pci.ko virtio*.ko -print0 |
        LC_ALL=C sort -z | bin/busybox cpio -0 -o -H newc -R 0:0 --ignore-devno --renumber-inodes |
        gzip -1n > "$tmp/radix.gz"
)
install -m600 "$tmp/radix.gz" "$vm/radix-private.gz"
sha256sum "$vm"/{gcl_pci.ko,radix-private.gz}
