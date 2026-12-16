#!/bin/sh
# Only for PID 1 inside a disposable, diskless QEMU guest.
[ "$$" = 1 ] || exit 2
export PATH=/bin
busybox mount -t devtmpfs devtmpfs /dev || exit 2
exec </dev/console >/dev/console 2>&1
fail() {
    echo "GCL_SMOKE_FAIL: $*"
    busybox dmesg | busybox tail -n 35
    busybox poweroff -f
    exit 1
}
busybox mount -t sysfs sysfs /sys || fail sysfs
busybox mount -t proc proc /proc || fail proc
driver=/sys/bus/pci/drivers/gcl_pci
bdf=0000:00:02.0
pci=/sys/bus/pci/devices/$bdf
[ "$(busybox cat "$pci/vendor")" = 0x1234 ] || fail vendor
[ "$(busybox cat "$pci/device")" = 0x1111 ] || fail device
[ ! -L "$pci/driver" ] || fail already-bound
echo "GCL_KERNEL $(busybox uname -r)"
echo "GCL_MODULE $(busybox sha256sum /gcl_pci.ko)"

unload() {
    busybox rmmod gcl_pci || fail rmmod
    [ ! -d /sys/module/gcl_pci ] || fail module-remains
    [ ! -d "$driver" ] || fail driver-remains
    [ ! -L "$pci/driver" ] || fail device-still-bound
    [ ! -e "$pci/gcl_info" ] || fail attribute-remains
    [ ! -e "$pci/gcl_test" ] || fail test-remains
}

busybox insmod /gcl_pci.ko || fail default-load
[ -d /sys/module/gcl_pci ] || fail module-missing
[ ! -L "$pci/driver" ] || fail unexpected-bind
for entry in "$driver"/????:??:??.?; do
    [ ! -L "$entry" ] || fail unexpected-device
done
unload
echo "GCL_DEFAULT_UNBOUND_OK"
if busybox insmod /gcl_pci.ko lab=1 bdf="$bdf"; then
    fail accepted-conflicting-options
fi
[ ! -d /sys/module/gcl_pci ] || fail invalid-module-remains
[ ! -L "$pci/driver" ] || fail invalid-device-bound
echo "GCL_CONFLICT_REJECTED"
for round in 1 2; do
    busybox insmod /gcl_pci.ko lab=1 || fail lab-load
    [ -L "$driver/$bdf" ] || fail lab-bind
    info=$(busybox cat "$driver/$bdf/gcl_info") || fail sysfs-read
    echo "GCL_PROBE $round $info"
    case "$info" in
        "vendor=1234 device=1111 bdf=$bdf class=030000 profile=1 mem_bars=0x"??" compute=0") ;;
        *) fail wrong-info ;;
    esac
    case "$info" in *"mem_bars=0x00 "*) fail empty-bars ;; esac
    if echo 4294967296 > "$pci/gcl_test" 2>/dev/null; then
        fail invalid-seed-accepted
    fi
    for seed in 0 4294967295; do
        echo "$seed" > "$pci/gcl_test" || fail transfer
        status=$(busybox cat "$pci/gcl_test") || fail status
        echo "GCL_MMIO $round $status"
        case "$status" in
            "dispi=0xb0c"?" seed=$seed completed=1024 failed=0") ;;
            *) fail transfer-mismatch ;;
        esac
    done
    unload
    echo "GCL_REMOVE_OK $round"
done
if busybox dmesg | busybox grep -Eq 'BUG:|WARNING: CPU:|Oops:|general protection fault'; then
    fail kernel-diagnostic
fi
echo GCL_SMOKE_PASS
busybox poweroff -f
