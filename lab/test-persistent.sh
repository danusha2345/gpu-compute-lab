#!/usr/bin/env bash
# Diskless TCG, kernel with built-in virtio PCI. No host devices or shared disks.
set -euo pipefail
: "${KERNEL:?}" "${BUSYBOX:?}" "${MODULE:?}" "${CLIENT:?}"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -p "$tmp/fs"/{bin,dev,sys,proc}
install -m755 "$BUSYBOX" "$tmp/fs/bin/busybox"
ln -s busybox "$tmp/fs/bin/sh"
install -m644 "$MODULE" "$tmp/fs/gcl_pci.ko"
install -m755 "$CLIENT" "$tmp/fs/test"
cat > "$tmp/fs/init" <<'INIT'
#!/bin/sh
[ "$$" = 1 ] || exit 1
export PATH=/bin
busybox mount -t devtmpfs devtmpfs /dev || exit 2
exec </dev/console >/dev/console 2>&1
busybox mount -t sysfs sysfs /sys || exit 3
busybox mount -t proc proc /proc || exit 4
busybox uname -r
echo "GCL_GUEST_CPUS $(busybox grep -c '^processor' /proc/cpuinfo)"
busybox sha256sum /test /gcl_pci.ko
if busybox insmod /gcl_pci.ko lab=1 multi=1 shared_quota=2 shared_capacity=2 &&
    /test /dev/gcl-vgpu-* && busybox rmmod gcl_pci; then
    echo GCL_PERSISTENT_UNLOAD_OK
else
    busybox poweroff -f
    exit 1
fi
for mode in 2 3 1; do
    busybox dmesg -c | busybox grep -E 'BUG:|WARNING:|Oops:|Call Trace:|KASAN:|UBSAN:' || true
    busybox insmod /gcl_pci.ko lab=1 edu=1 gsp_lab="$mode" || exit 1
    busybox rmmod gcl_pci || exit 1
    busybox dmesg | busybox grep -E 'BUG:|WARNING:|Oops:|Call Trace:|KASAN:|UBSAN:' || true
    busybox dmesg | busybox sed -n 's/^.*\(GCL_GSP .*\)$/\1/p'
done
busybox poweroff -f
INIT
chmod 755 "$tmp/fs/init"
(cd "$tmp/fs"; find . -print0 | LC_ALL=C sort -z | bin/busybox cpio -0 -o -H newc -R 0:0 | gzip -1n) > "$tmp/initrd.gz"
smp=${GCL_VCPUS:-1}
[[ $smp =~ ^(1|2|4)$ ]] || exit 2
thread=single
if ((smp>1)); then thread=multi; fi
opts=()
if [[ -n ${QEMU_FIRMWARE_DIR:-} ]]; then opts+=(-L "$QEMU_FIRMWARE_DIR"); fi
LD_LIBRARY_PATH="${QEMU_LIBS:-}" timeout 100s "${QEMU_BIN:-qemu-system-x86_64}" "${opts[@]}" \
    -nodefaults -no-user-config -no-reboot -machine pc -accel "tcg,thread=$thread" \
    -cpu max -smp "$smp" -m 768M -display none -monitor none -nic none -serial stdio \
    -device VGA,addr=0x2 -device virtio-gpu-pci,addr=0x3,disable-legacy=on,max_outputs=1 \
    -device edu,addr=0x5,dma_mask=0xffffffff -kernel "$KERNEL" -initrd "$tmp/initrd.gz" -append "console=ttyS0 quiet panic=-1 oops=panic" \
    2>&1 | tr -d '\r' | tee "$tmp/log"
grep -Fxq "GCL_GUEST_CPUS $smp" "$tmp/log"
grep -Eq '^GCL_PERSISTENT_PASS opens=2 canceled=2 completed=194 words=1025 last=[1-9][0-9]*$' "$tmp/log"
grep -Fxq GCL_PERSISTENT_UNLOAD_OK "$tmp/log"
test "$(grep -c '^GCL_GSP ' "$tmp/log")" = 3
for triple in 2:-74:2 3:-110:6 1:0:280; do
    IFS=: read -r mode rc n <<<"$triple"
    grep -Fxq "GCL_GSP mode=$mode rc=$rc pages=179 released=179 commands=$n irq=$n quarantine=0" "$tmp/log"
done
if grep -Eq 'BUG:|WARNING:|Kernel panic|Oops:|Call Trace:|panicked at|KASAN:|UBSAN:' "$tmp/log"; then exit 1; fi
