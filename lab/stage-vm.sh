#!/usr/bin/env bash
# Private, disposable boot. No disk, network, guest share or PCI passthrough.
set -euo pipefail
umask 077
[[ $# == 3 ]] || { echo 'Usage: bash lab/stage-vm.sh VMLINUZ GCL_PCI_KO STATIC_BUSYBOX' >&2; exit 2; }
kernel=$(realpath "$1")
module=$(realpath "$2")
busybox=$(realpath "$3")
fw=$(realpath "${GCL_GA10X_FW_DIR:?uncompressed GA102 R535.113.01 directory required}")
qemu=${QEMU_SYSTEM_X86_64:-qemu-system-x86_64}
opts=()
if [[ -n ${QEMU_FIRMWARE:-} ]]; then opts+=(-L "$QEMU_FIRMWARE"); fi
LC_ALL=C grep -aq 'parmtype=stage_channels:' "$module" || { echo 'Missing channel mode' >&2; exit 2; }
tmp=$(mktemp -d /tmp/gcl-stage.XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
sha256sum "$kernel" "$module" "$busybox"
mkdir -p "$tmp"/fs/{bin,dev,sys,proc,lib/firmware/nvidia/ga102/gsp}
install -m755 "$busybox" "$tmp/fs/bin/busybox"
ln -s busybox "$tmp/fs/bin/sh"
install -m644 "$module" "$tmp/fs/gcl_pci.ko"
for part in gsp booter_load booter_unload bootloader; do
    install -m600 "$fw/$part-535.113.01.bin" "$tmp/fs/lib/firmware/nvidia/ga102/gsp/"
done
cat >"$tmp/fs/init" <<'GUEST'
#!/bin/sh
[ "$$" = 1 ] || exit 2
export PATH=/bin
busybox mount -t devtmpfs devtmpfs /dev || exit 2
exec </dev/console >/dev/console 2>&1
fail() {
    echo "GCL_STAGE_VM_FAIL $1"
    busybox dmesg | busybox tail -n 18
    busybox poweroff -f
    exit 1
}
busybox mount -t sysfs sysfs /sys || fail sysfs
busybox mount -t proc proc /proc || fail proc
v=/sys/bus/pci/devices/0000:00:02.0
attr=$v/gcl_stage
[ "$(busybox cat "$v/vendor")" = 0x1234 ] &&
    [ "$(busybox cat "$v/device")" = 0x1111 ] && [ ! -L "$v/driver" ] || fail vga
for fault in 6 7 8 9 10 11 1; do
    busybox dmesg -c >/dev/null || fail clear
    busybox insmod /gcl_pci.ko lab=1 stage_test="$fault" stage_channels=3 || fail load
    case $fault in
        1)
            report=$(busybox cat "$attr") || fail missing
            [ "$report" = "$(busybox cat "$attr")" ] || fail reread
            echo "$report"
            for expected in 'sec2_copies=2 sec2_slots=0,0 sec2_revision=1 sec2_verified=1' 'source=fixture' 'pages=9495' 'verified=1 rpc_drafts=2' \
                'host_put=2 host_rx=0 sec2_headers=2 init_done=0 config_reply=0' \
                'bus_master=0 published=0 started=0 compute=0' \
                'channels=3 channel_pages=33 channel_verified=1 gpfifo_put=0 root_installed=0'; do
                echo "$report" | busybox grep -Fq "$expected" || fail verify
            done
            freed='channels=3 freed=33' ;;
        10|11)
            [ ! -e "$attr" ] && [ ! -L "$v/driver" ] || fail booter
            if [ "$fault" = 10 ]; then phase=verify; err=-84; freed='channels=3 freed=33'
            else phase=falcon; err=-129; freed=; fi
            busybox dmesg | busybox grep -F "GCL_STAGE_FAIL phase=$phase rc=$err" || fail rejection ;;
        8|9)
            [ ! -e "$attr" ] && [ ! -L "$v/driver" ] || fail corruption
            if [ "$fault" = 8 ]; then phase=verify; freed='channels=3 freed=33'
            else phase=assemble; freed=; fi
            busybox dmesg | busybox grep -F "GCL_STAGE_FAIL phase=$phase rc=-74" || fail prefix ;;
        6)
            [ ! -e "$attr" ] && [ ! -L "$v/driver" ] || fail corrupt
            busybox dmesg | busybox grep -F 'GCL_STAGE_FAIL phase=verify rc=-84' || fail pte
            freed='channels=3 freed=33' ;;
        7)
            [ ! -e "$attr" ] && [ ! -L "$v/driver" ] || fail partial
            busybox dmesg | busybox grep -F 'GCL_STAGE_FAIL phase=channels rc=-12' || fail allocation
            freed='channels=1 freed=11' ;;
    esac
    busybox rmmod gcl_pci || fail unload
    [ ! -L "$v/driver" ] && [ ! -e "$attr" ] && [ ! -d /sys/module/gcl_pci ] || fail restore
    if [ -n "$freed" ]; then
        busybox dmesg | busybox grep -F "GCL_CHANNEL_RELEASE $freed" || fail channels
    elif busybox dmesg | busybox grep -q GCL_CHANNEL_RELEASE; then fail unexpected_channels
    fi
    busybox dmesg | busybox grep -F 'GCL_STAGE_RELEASE pages=9495 freed=9495' || fail pages
    echo "GCL_STAGE_VM_PASS mode=$fault"
done
busybox poweroff -f
GUEST
chmod 755 "$tmp/fs/init"
(
    cd "$tmp/fs"
    find . -print0 | LC_ALL=C sort -z |
        bin/busybox cpio -0 -o -H newc -R 0:0 --ignore-devno --renumber-inodes | gzip -1n
) >"$tmp/guest.gz"
timeout 120s "$qemu" "${opts[@]}" -nodefaults -no-user-config -no-reboot \
    -machine pc -accel tcg -cpu max -smp 2 -m 768M -display none -monitor none \
    -nic none -serial stdio -device VGA,addr=0x2 -kernel "$kernel" -initrd "$tmp/guest.gz" \
    -append 'console=ttyS0 quiet panic=-1 oops=panic' | tr -d '\r' | tee "$tmp/run.log"
for mode in 6 7 8 9 10 11 1; do grep -Fxq "GCL_STAGE_VM_PASS mode=$mode" "$tmp/run.log"; done
if grep -Eq 'GCL_STAGE_VM_FAIL|BUG:|WARNING:|Kernel panic|Oops:' "$tmp/run.log"; then exit 1; fi
