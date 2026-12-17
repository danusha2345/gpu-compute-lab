#!/usr/bin/env bash
# Two disposable TCG guests. The only module insertion occurs in guest PID 1.
set -euo pipefail
[[ $# == 3 ]] || { echo 'Usage: bash lab/peer-vm.sh VMLINUZ GCL_PCI_KO STATIC_BUSYBOX' >&2; exit 2; }
kernel=$(realpath "$1")
module=$(realpath "$2")
busybox=$(realpath "$3")
qemu=${QEMU_SYSTEM_X86_64:-qemu-system-x86_64}
opts=()
if [[ -n ${QEMU_FIRMWARE:-} ]]; then opts+=(-L "$QEMU_FIRMWARE"); fi
LC_ALL=C grep -aq 'parmtype=edu_peer:' "$module" || { echo 'edu_peer not built' >&2; exit 2; }
tmp=$(mktemp -d /tmp/gcl-peer.XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
sha256sum "$kernel" "$module" "$busybox"
mkdir -p "$tmp"/fs/{bin,dev,sys,proc}
install -m755 "$busybox" "$tmp/fs/bin/busybox"
ln -s busybox "$tmp/fs/bin/sh"
install -m644 "$module" "$tmp/fs/gcl_pci.ko"
cat >"$tmp/fs/init" <<'GUEST'
#!/bin/sh
[ "$$" = 1 ] || exit 2
export PATH=/bin
busybox mount -t devtmpfs devtmpfs /dev || exit 2
exec </dev/console >/dev/console 2>&1
fail() {
    echo "GCL_PEER_FAIL $1"
    busybox dmesg | busybox tail -n 25
    busybox poweroff -f
    exit 1
}
busybox mount -t sysfs sysfs /sys || fail sysfs
busybox mount -t proc proc /proc || fail proc
v=/sys/bus/pci/devices/0000:00:02.0
e=/sys/bus/pci/devices/0000:00:05.0
[ "$(busybox cat "$v/device")" = 0x1111 ] && [ "$(busybox cat "$e/device")" = 0x11e8 ] || fail id
for p in "$v" "$e"; do
    [ "$(busybox cat "$p/vendor")" = 0x1234 ] &&
        [ ! -e "$p/iommu_group" ] && [ ! -L "$p/driver" ] || fail owner
done
mode=$(busybox cat /mode)
busybox insmod /gcl_pci.ko lab=1 edu=1 edu_peer=1 || fail module
[ "$(busybox readlink -f "$v/driver")" = /sys/bus/pci/drivers/gcl_pci ] || fail vga
if [ "$mode" = wide ]; then
    [ "$(busybox readlink -f "$e/driver")" = /sys/bus/pci/drivers/gcl_edu ] || fail edu
    [ "$(busybox cat "$e/gcl_dma")" = 'status=0 issued=10 irq=10 verified=2266 busy=0' ] || fail irq
    busybox dmesg | busybox grep -F 'GCL_EDU_PEER_OK cases=4 bytes=2266 descriptors=8 restored=1 host_staging=0' || fail copy
else
    [ ! -L "$e/driver" ] && [ ! -e "$e/gcl_dma" ] || fail alias
    busybox dmesg | busybox grep -F 'GCL_EDU_PEER_REJECT address_probe peer_writes=0' || fail reject
fi
busybox rmmod gcl_pci || fail unload
[ ! -L "$v/driver" ] && [ ! -L "$e/driver" ] && [ ! -e /sys/module/gcl_pci ] || fail release
echo "GCL_PEER_PASS $mode"
busybox poweroff -f
GUEST
chmod 755 "$tmp/fs/init"
for mode in narrow wide; do
    mask=0x0fffffff
    if [[ $mode == wide ]]; then mask=0xffffffff; fi
    (
        cd "$tmp/fs"
        echo "$mode" > mode
        find . -print0 | LC_ALL=C sort -z |
            bin/busybox cpio -0 -o -H newc -R 0:0 --ignore-devno --renumber-inodes | gzip -1n
    ) >"$tmp/guest.gz"
    timeout 90s "$qemu" "${opts[@]}" -nodefaults -no-user-config -no-reboot \
        -machine pc -accel tcg -cpu max -smp 2 -m 224M -display none -monitor none \
        -nic none -serial stdio -device VGA,addr=0x2 -device "edu,addr=0x5,dma_mask=$mask" \
        -kernel "$kernel" -initrd "$tmp/guest.gz" -append 'console=ttyS0 quiet panic=-1 oops=panic' |
        tr -d '\r' | tee "$tmp/$mode.log"
    grep -Fxq "GCL_PEER_PASS $mode" "$tmp/$mode.log"
    if grep -Eq 'GCL_PEER_FAIL|BUG:|WARNING:|Kernel panic|Oops:' "$tmp/$mode.log"; then exit 1; fi
done
