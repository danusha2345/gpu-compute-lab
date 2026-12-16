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
echo "GCL_CLIENT $(busybox sha256sum /gcl-submit)"
echo "GCL_TESTS $(busybox sha256sum /gcl-tests)"
/gcl-tests --test-threads=1 || fail rust-tests
echo "GCL_NOUVEAU_MEMFD_OK"
for mod in virtio virtio_ring virtio_pci_legacy_dev virtio_pci_modern_dev virtio_pci; do
    busybox insmod "/$mod.ko" || fail "$mod"
done
vpci=/sys/bus/pci/devices/0000:00:03.0
vdev=/sys/bus/virtio/devices/virtio0
[ "$(busybox cat "$vpci/vendor")" = 0x1af4 ] || fail virtio-vendor
[ "$(busybox cat "$vpci/device")" = 0x1050 ] || fail virtio-type
[ -d "$vdev" ] || fail virtio-device

unload() {
    busybox rmmod gcl_pci || fail rmmod
    [ ! -d /sys/module/gcl_pci ] || fail module-remains
    [ ! -d "$driver" ] || fail driver-remains
    [ ! -L "$pci/driver" ] || fail device-still-bound
    [ ! -e "$pci/gcl_info" ] || fail attribute-remains
    [ ! -e "$pci/gcl_test" ] || fail test-remains
    [ ! -e "$vdev/gcl_queue" ] || fail queue-remains
    [ ! -e /dev/gcl-vgpu ] || fail endpoint-remains
    [ ! -L "$vdev/driver" ] || fail virtio-still-bound
}

stream_case() {
    mode=$1
    options=
    case "$mode" in
        stream) expected="status=0 submitted=260 completed=260 depth=8 highwater=4 inflight=0 kicks=140 shadow_bytes=6912" ;;
        isolation) expected="status=0 submitted=181 completed=181 depth=8 highwater=4 inflight=0 kicks=61 shadow_bytes=6912" ;;
        fault)
            options=inject_user_timeout=1
            expected="status=-110 submitted=164 completed=163 depth=8 highwater=4 inflight=1 kicks=44 shadow_bytes=6912"
            ;;
        display) expected="status=0 submitted=198 completed=198 depth=8 highwater=4 inflight=0 kicks=78 shadow_bytes=6912" ;;
        *) fail bad-mode ;;
    esac
    busybox insmod /gcl_pci.ko lab=1 $options || fail "load-$mode"
    [ -c /dev/gcl-vgpu ] || fail "no-endpoint-$mode"
    /gcl-submit "$mode" || fail "client-$mode"
    result=$(busybox cat "$vdev/gcl_queue") || fail "status-$mode"
    echo "GCL_STREAM_QUEUE $mode $result"
    [ "$result" = "$expected" ] || fail "counters-$mode"
    unload
}

if busybox grep -qw 'gcl_display=1' /proc/cmdline; then
    stream_case display
    if busybox dmesg | busybox grep -Eq 'BUG:|WARNING: CPU:|Oops:|general protection fault'; then
        fail display-kernel-diagnostic
    fi
    echo GCL_DISPLAY_PASS
    busybox poweroff -f
    exit 0
fi

busybox insmod /gcl_pci.ko || fail default-load
[ -d /sys/module/gcl_pci ] || fail module-missing
[ ! -L "$pci/driver" ] || fail unexpected-bind
[ ! -e /dev/gcl-vgpu ] || fail default-endpoint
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
    if [ "$round" = 1 ]; then
        kicks=160
        final_kicks=240
        busybox insmod /gcl_pci.ko lab=1 immediate=1 || fail immediate
    else
        # A real queue with replies deliberately left unconsumed. Reset it,
        # release backing only after reset, then reprobe with normal batching.
        busybox insmod /gcl_pci.ko lab=1 inject_timeout=1 || fail inject
        result=$(busybox cat "$vdev/gcl_queue") || fail injected-status
        [ ! -e /dev/gcl-vgpu ] || fail quarantined-endpoint
        echo "GCL_INJECT $result"
        [ "$result" = "status=-110 submitted=12 completed=8 depth=8 highwater=4 inflight=4 kicks=3 shadow_bytes=6912" ] || fail injected-accounting
        unload
        kicks=40
        final_kicks=60
        busybox insmod /gcl_pci.ko lab=1 || fail batch
    fi
    result=$(busybox cat "$vdev/gcl_queue") || fail queue-status
    echo "GCL_QUEUE $round $result"
    [ "$result" = "status=0 submitted=160 completed=160 depth=8 highwater=4 inflight=0 kicks=$kicks shadow_bytes=6912" ] || fail queue
    [ -c /dev/gcl-vgpu ] || fail missing-endpoint
    /gcl-submit "$round" || fail user-submission
    result=$(busybox cat "$vdev/gcl_queue") || fail final-status
    echo "GCL_AFTER_USER $round $result"
    [ "$result" = "status=0 submitted=240 completed=240 depth=8 highwater=8 inflight=0 kicks=$final_kicks shadow_bytes=6912" ] || fail final-queue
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
    if [ "$round" = 2 ]; then
        # Keep one partially consumed receipt open while unbinding virtio0.
        [ "$(busybox readlink -f "$vdev/driver")" = /sys/bus/virtio/drivers/gcl_virtio ] || fail wrong-driver
        exec 3<>/dev/gcl-vgpu || fail open-fd
        /gcl-submit pre-unbind <&3 || fail before-detach
        result=$(busybox cat "$vdev/gcl_queue") || fail pre-detach
        [ "$result" = "status=0 submitted=245 completed=245 depth=8 highwater=8 inflight=0 kicks=65 shadow_bytes=6912" ] || fail detach-accounting
        echo virtio0 > /sys/bus/virtio/drivers/gcl_virtio/unbind || fail unbind
        [ ! -e /dev/gcl-vgpu ] || fail stale-node
        /gcl-submit post-unbind <&3 || fail after-detach
        exec 3>&-
    fi
    unload
    echo "GCL_REMOVE_OK $round"
done
# Reset the transport with an outstanding client descriptor and verify that
# both implicit and explicit close work on subsequent clean devices.
stream_case fault
stream_case isolation
stream_case stream
if busybox dmesg | busybox grep -Eq 'BUG:|WARNING: CPU:|Oops:|general protection fault'; then
    fail kernel-diagnostic
fi
echo GCL_SMOKE_PASS
busybox poweroff -f
