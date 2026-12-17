#!/usr/bin/env bash
# No network, disk, host PCI passthrough or GPU firmware required.
set -euo pipefail
umask 077
[[ $# == 3 ]] || { echo 'Usage: VMLINUZ HARDWARE_KO STATIC_BUSYBOX' >&2; exit 2; }
kernel=$(realpath "$1")
module=$(realpath "$2")
busybox=$(realpath "$3")
qemu=${QEMU_SYSTEM_X86_64:-qemu-system-x86_64}
opts=()
if [[ -n ${QEMU_FIRMWARE:-} ]]; then opts+=(-L "$QEMU_FIRMWARE"); fi
tmp=$(mktemp -d /tmp/gcl-inventory.XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
sha256sum "$kernel" "$module" "$busybox"
mkdir -p "$tmp"/fs/{bin,dev,sys,proc}
install -m755 "$busybox" "$tmp/fs/bin/busybox"
ln -s busybox "$tmp/fs/bin/sh"
install -m644 "$module" "$tmp/fs/gcl_pci.ko"
cat >"$tmp/fs/init" <<'GUEST'
#!/bin/sh
export PATH=/bin
busybox mount -t devtmpfs devtmpfs /dev || exit 2
exec </dev/console >/dev/console 2>&1
fail() {
    echo "GCL_INVENTORY_FAIL $1"
    busybox dmesg | busybox tail -n 12
    busybox poweroff -f
    exit 1
}
busybox mount -t sysfs sysfs /sys || fail sysfs
busybox mount -t proc proc /proc || fail proc
for d in /sys/bus/pci/devices/*; do
    case "$(busybox cat "$d/class")" in
      0x03*|0x12*) echo "${d##*/} $(busybox cat "$d/vendor") $(busybox cat "$d/device") $(busybox cat "$d/class")";;
    esac
done | busybox sed 's/ 0x/ /g' | busybox sort >/expected
[ "$(busybox wc -l </expected)" -eq 49 ] || fail topology
if busybox insmod /gcl_pci.ko inventory=1 boot_id=1; then fail mixed_mode; fi
for pass in 1 2; do
    busybox insmod /gcl_pci.ko inventory=1 || fail load
    [ ! -e /sys/bus/pci/drivers/gcl_pci ] || fail ownership
    [ ! -e /sys/module/gcl_pci/parameters/lab ] &&
        [ ! -e /sys/module/gcl_pci/parameters/stage_test ] || fail fixture
    busybox cat /proc/gcl_pci_inventory >/got || fail read
    [ "$(busybox wc -c </got)" -gt 4096 ] || fail truncated
    busybox awk -F '[ =]' '/claimed=0$/ {print $2,$4,$6,$8}' /got | busybox sort >/seen
    busybox cmp /seen /expected || fail missing
    busybox rmmod gcl_pci || fail unload
    [ ! -e /proc/gcl_pci_inventory ] || fail stale
    echo "GCL_INVENTORY_PASS round=$pass devices=49 bytes=$(busybox wc -c </got)"
done
busybox poweroff -f
GUEST
chmod 755 "$tmp/fs/init"
(
    cd "$tmp/fs"
    find . -print0 | LC_ALL=C sort -z | bin/busybox cpio -0 -o -H newc -R 0:0 --ignore-devno --renumber-inodes | gzip -1n
) >"$tmp/guest.gz"
devices=(-device 'ati-vga,addr=0x2,romfile=')
for slot in 3 4 5 6 7 8; do
    for fn in 0 1 2 3 4 5 6 7; do
        devices+=(-device "secondary-vga,addr=$slot.$fn,multifunction=on,vgamem_mb=4,romfile=")
    done
done
timeout 120s "$qemu" "${opts[@]}" -nodefaults -no-user-config -no-reboot \
    -machine pc -accel tcg -cpu max -smp 2 -m 768M -display none -monitor none \
    -nic none -serial stdio "${devices[@]}" -kernel "$kernel" -initrd "$tmp/guest.gz" \
    -append 'console=ttyS0 quiet panic=-1 oops=panic' | tr -d '\r' | tee "$tmp/run.log"
for pass in 1 2; do grep -Fq "GCL_INVENTORY_PASS round=$pass devices=49 " "$tmp/run.log"; done
if grep -Eq 'GCL_INVENTORY_FAIL|BUG:|WARNING:|Kernel panic|Oops:' "$tmp/run.log"; then exit 1; fi
