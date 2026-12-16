#!/usr/bin/env bash
# Usage: bash lab/build-vm.sh [--pack-only]
# Linux x86_64, GCC 12, libelf, dpkg-deb, curl, make, rustc + x86_64-unknown-none.
# Private extraction only. Never install packages or load a module on the host.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
cache=${GCL_CACHE:-$root/target/debs}
vm="$root/target/vm"
mkdir -p "$cache" "$vm"
tmp=$(mktemp -d /tmp/gcl.XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
fetch() {
    local hash=$1 path=$2 file="$cache/${2##*/}"
    if [[ ! -f $file ]]; then
        curl -fsSL --retry 2 "https://deb.debian.org/debian/pool/main/$path" -o "$tmp/package.deb"
        printf '%s  %s\n' "$hash" "$tmp/package.deb" | sha256sum -c -
        mv "$tmp/package.deb" "$file"
    fi
    printf '%s  %s\n' "$hash" "$file" | sha256sum -c -
    dpkg-deb -x "$file" "$tmp"
}
# SHA256 from Debian bookworm/main/binary-amd64/Packages.
fetch 3d3fdbe91d4660c873e14b092c213fe81c1da6362daa236eb25d0171eb108744 b/busybox/busybox-static_1.35.0-4+deb12u1+b1_amd64.deb
fetch 4f217f710203cdfedde21f836bc66a0a4d773752d7fe8e5e13f701f891788945 l/linux/linux-image-6.1.0-50-cloud-amd64-unsigned_6.1.176-1_amd64.deb
version=6.1.0-50-cloud-amd64
case ${1:-} in
    --pack-only) module="$root/kernel/gcl_pci.ko" ;;
    "")
        fetch 9fdb34aac8cbd0519c78c2e69db5a4d02df1e82a797bfde0dbbe7a1da4379a92 l/linux/linux-headers-6.1.0-50-cloud-amd64_6.1.176-1_amd64.deb
        fetch 7f6f7bee50efbc36dc02c976be5982b96cf36abe544f03f09368e98cfcc5ac3b l/linux/linux-headers-6.1.0-50-common_6.1.176-1_all.deb
        fetch 667d2e1e94047031c3bcefa4bb67c2520bbc3cc1cce0aa592e67b108dbbead03 l/linux/linux-kbuild-6.1_6.1.176-1_amd64.deb
        k="$tmp/usr/src/linux-headers-$version"
        sed -i "s|/usr/src/|$tmp/usr/src/|" "$k/Makefile"
        mkdir "$tmp/kernel"
        cp kernel/{Makefile,bridge.c,virtio.c,edu.c,bootstrap.rs,ga10x_link.rs,edu.rs,gsp.rs,gsp_static.rs,gsp_cold.rs,gsp_registry.rs,gsp_system.rs,gsp_sequencer.rs,gsp_startup.rs,gsp_lab.rs,gsp_packet.rs,gsp_libos.rs,ga10x.rs,ga10x_start.rs,ga10x_boot.rs,ga10x_wpr.rs,trace.rs,trace_io.rs,policy.rs,gpfifo.rs,queue.rs,quotas.rs,upload.rs,retained.rs,peer.rs,pair_io.rs,virtio_wire.rs,nv_mmu.rs,nv_space.rs,nv_tables.rs,vram.rs,vram_lab.rs,nv_channel.rs,channel_layout.rs,channel_memory.rs,app_queue.rs,app_memory.rs,app_io.rs,compute_ga10x.rs,app_compute.rs,app_program.rs,app_dependency.rs,app_pipeline.rs,app_exchange.rs,app_gr.rs,interpreter.sm86,app_recovery.rs,transform.sm86,byte_plan.rs,copy_plan.rs,ce.rs} "$tmp/kernel/"
        make -C "$k" CC=gcc-12 M="$tmp/kernel" modules
        module="$tmp/kernel/gcl_pci.ko"
        ;;
    *) echo "Usage: $0 [--pack-only]" >&2; exit 2 ;;
esac
grep -aq "vermagic=$version " "$module" || { echo 'Wrong kernel release' >&2; exit 1; }
fs="$tmp/initramfs"
mkdir -p "$fs"/{bin,sys,proc,dev}
install -m755 "$tmp/bin/busybox" "$fs/bin/"
ln -s busybox "$fs/bin/sh"
install -m755 lab/init.sh "$fs/init"
install -m644 "$module" "$fs/gcl_pci.ko"
# Userspace test process with a private memfd. No GPU node or shared host path.
# Build in a fresh target so the executable cannot come from a stale glob.
CARGO_TARGET_DIR="$tmp/guest" RUSTFLAGS="-C target-feature=+crt-static" \
    cargo test --offline --locked --release --lib --no-run
mapfile -t tests < <(find "$tmp/guest/release" -type f -executable -name 'gpu_compute_lab-*')
[[ ${#tests[@]} -eq 1 ]] || { echo "Ambiguous guest test binary" >&2; exit 1; }
if readelf -l "${tests[0]}" | grep -q INTERP; then
    echo "Guest test executable is dynamically linked" >&2; exit 1
fi
install -m755 "${tests[0]}" "$fs/gcl-tests"
rustc --edition=2024 -C opt-level=2 -C target-feature=+crt-static lab/gcl-submit.rs -o "$fs/gcl-submit"
if readelf -l "$fs/gcl-submit" | grep -q INTERP; then
    echo "Guest submission client is dynamically linked" >&2; exit 1
fi
cp "$tmp/lib/modules/$version/kernel/drivers/virtio/"{virtio,virtio_ring,virtio_pci_legacy_dev,virtio_pci_modern_dev,virtio_pci}.ko "$fs/"
(
    cd "$fs"
    find . -exec touch -h -d @0 {} +
    find . -print0 | LC_ALL=C sort -z | bin/busybox cpio -0 -o -H newc -R 0:0 --ignore-devno --renumber-inodes | gzip -n > "$tmp/initrd.gz"
)
cp "$tmp/boot/vmlinuz-$version" "$vm/vmlinuz"
cp "$tmp/initrd.gz" "$fs/gcl_pci.ko" "$fs/gcl-tests" "$fs/gcl-submit" "$vm/"
cd "$vm"
sha256sum vmlinuz initrd.gz gcl_pci.ko gcl-tests gcl-submit
