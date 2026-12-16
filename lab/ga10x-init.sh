#!/bin/sh
# PID 1 in a disposable ramdisk only. The firmware file is a private copy.
[ "$$" = 1 ] || exit 2
export PATH=/bin
busybox mount -t devtmpfs devtmpfs /dev || exit 2
exec </dev/console >/dev/console 2>&1
fail() {
    echo "$failure $*"
    busybox dmesg | busybox tail -n 24
    busybox poweroff -f
    exit 1
}
failure=GCL_RADIX_FAIL
busybox mount -t sysfs sysfs /sys || fail sysfs
busybox mount -t proc proc /proc || fail proc
dev=/sys/bus/pci/devices/0000:00:05.0
[ "$(busybox cat "$dev/vendor")" = 0x1234 ] || fail vendor
[ "$(busybox cat "$dev/device")" = 0x11e8 ] || fail device
echo "GCL_MODULE $(busybox sha256sum /gcl_pci.ko)"
for mod in virtio virtio_ring virtio_pci_legacy_dev virtio_pci_modern_dev virtio_pci; do
    busybox insmod "/$mod.ko" || fail "$mod"
done
if busybox grep -qw 'gcl_session=1' /proc/cmdline; then
    failure=GCL_BOOT_FAIL
    [ ! -L "$dev/driver" ] || fail unexpected-owner
    busybox dmesg -c >/dev/null || fail log-clear
    busybox insmod /gcl_pci.ko lab=1 edu=1 boot_lab=1 || fail session-load
    [ "$(busybox readlink -f "$dev/driver")" = /sys/bus/pci/drivers/gcl_edu ] || fail session-binding
    records=$(busybox dmesg | busybox sed -n 's/^.*\(GCL_\(BOOT\|INFO\|MMU\|CE\) .*\)$/\1/p')
    printf '%s\n' "$records"
    busybox rmmod gcl_pci || fail session-unload
    [ ! -L "$dev/driver" ] && [ ! -d /sys/module/gcl_pci ] &&
        [ ! -e /dev/gcl-dma ] && [ ! -e "$dev/gcl_dma" ] || fail session-lingering
    log=$(busybox dmesg) || fail session-log
    if printf '%s\n' "$log" | busybox grep -Eq 'BUG:|WARNING:|Oops:|Kernel panic|Call Trace:|general protection fault|GCL_EDU_DRAIN_FAILED'; then
        fail session-kernel
    fi
    [ "$(printf '%s\n' "$records" | busybox grep -c '^GCL_BOOT ')" = 16 ] &&
        [ "$(printf '%s\n' "$log" | busybox grep -c 'GCL_BOOT')" = 16 ] || fail session-count
    [ "$(printf '%s\n' "$records" | busybox grep -c '^GCL_INFO ')" = 2 ] || fail session-info
    [ "$(printf '%s\n' "$records" | busybox grep -c '^GCL_MMU ')" = 2 ] || fail session-mmu
    [ "$(printf '%s\n' "$records" | busybox grep -c '^GCL_CE ')" = 2 ] || fail session-ce
    echo GCL_BOOT_PASS
    busybox poweroff -f
    exit 0
fi
check() {
    mode=$1
    shift
    busybox dmesg -c >/dev/null
    busybox insmod /gcl_pci.ko lab=1 edu=1 radix_lab=1 "$@" || fail "$mode-load"
    if [ "$mode" = success ]; then
        [ -L "$dev/driver" ] || fail no-binding
    else
        [ ! -L "$dev/driver" ] || fail unexpected-binding
    fi
    busybox rmmod gcl_pci || fail "$mode-unload"
    [ ! -L "$dev/driver" ] || fail lingering
    log=$(busybox dmesg)
    echo "$log" | busybox sed -n 's/^.*\(GCL_RADIX_.*\)$/\1/p'
    case "$mode" in
        partial) want='GCL_RADIX_RELEASE rc=-12 allocated=24 released=24 commands=0 quarantine=0' ;;
        timeout) want='GCL_RADIX_RELEASE rc=-110 allocated=9316 released=9316 commands=1 quarantine=0' ;;
        success) want='GCL_RADIX_RELEASE rc=0 allocated=9316 released=9316 commands=64 quarantine=0' ;;
        mismatch) want='GCL_RADIX_REJECT rc=-74 allocated=0' ;;
        *) fail bad-mode ;;
    esac
    case "$log" in *"$want"*) ;; *) fail "$mode" ;; esac
    if echo "$log" | busybox grep -Eq 'BUG:|WARNING:|Oops:|Kernel panic|Call Trace:'; then fail kernel; fi
}
check partial radix_partial=1
check timeout edu_timeout=1
check success
# The pinned byte at 1024 is 0x63. Only the disposable RAM copy is changed.
printf '\000' | busybox dd of=/lib/firmware/nvidia/ga102/gsp/gsp-535.113.01.bin bs=1 seek=1024 conv=notrunc 2>/dev/null || fail mutation
check mismatch
echo GCL_RADIX_PASS
busybox poweroff -f
