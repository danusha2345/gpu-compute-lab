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
if busybox grep -qw 'gcl_apps=1' /proc/cmdline; then
    busybox dmesg -c >/dev/null || fail apps-log-clear
    busybox insmod /gcl_pci.ko lab=1 multi=1 shared_quota=1 shared_capacity=2 app_stall_test=1 || fail apps-load
    # GCL6 is a private kernel copy queue. The virtio queue stays idle.
    apps_state() {
        for endpoint in /dev/gcl-vgpu-*; do
            [ -c "$endpoint" ] || fail apps-endpoint
            addr=${endpoint##*/gcl-vgpu-}
            dev=/sys/bus/pci/devices/$addr
            [ "$(busybox cat "$dev/vendor")" = 0x1af4 ] &&
                [ "$(busybox cat "$dev/device")" = 0x1050 ] || fail apps-device
            set -- "$dev"/virtio*/gcl_queue
            [ "$#" = 1 ] && [ -f "$1" ] || fail apps-queue
            state=$(busybox cat "$1") || fail apps-state
            [ "$state" = "status=0 submitted=160 completed=160 depth=8 highwater=4 inflight=0 kicks=40 shadow_bytes=6912" ] ||
                fail "apps-accounting-$addr-$state"
        done
    }
    apps_state
    /gcl-submit app-queues || fail apps-client
    apps_state
    busybox rmmod gcl_pci || fail apps-unload
    # One client now owns several separate queues. Keep the original quota
    # regression above isolated from this independent module lifetime.
    busybox insmod /gcl_pci.ko lab=1 multi=1 shared_quota=0 shared_capacity=8 app_stall_test=1 || fail programs-load
    apps_state
    /gcl-submit programs || fail programs-client
    apps_state
    busybox rmmod gcl_pci || fail programs-unload
    for entry in /sys/module/gcl_pci "$driver" /dev/gcl-vgpu* /sys/bus/virtio/devices/*/gcl_queue; do
        [ ! -e "$entry" ] || fail apps-remains
    done
    log=$(busybox dmesg) || fail apps-log
    if printf '%s\n' "$log" | busybox grep -Eq 'BUG:|WARNING:|Oops:|Kernel panic|Call Trace:|general protection fault|KASAN:|UBSAN:'; then
        fail apps-diagnostic
    fi
    echo GCL_APPS_PASS
    busybox poweroff -f
    exit 0
fi
if busybox grep -qw 'gcl_gsp=1' /proc/cmdline; then
    if busybox grep -Eqw 'gcl_dma=1|gcl_pool=1' /proc/cmdline; then fail gsp-conflict; fi
    edu=/sys/bus/pci/devices/0000:00:05.0
    [ "$(busybox cat "$edu/vendor")" = 0x1234 ] && [ "$(busybox cat "$edu/device")" = 0x11e8 ] || fail gsp-edu-id
    [ ! -L "$edu/driver" ] || fail gsp-edu-owner
    for mode in 2 3 1; do
        case "$mode" in
            2) rc=-74; commands=2 ;;
            3) rc=-110; commands=6 ;;
            1) rc=0; commands=280 ;;
        esac
        # Keep each probe and removal in its own guest-only log window.
        busybox dmesg -c >/dev/null || fail gsp-log-clear
        busybox insmod /gcl_pci.ko lab=1 edu=1 gsp_lab="$mode" || fail "gsp-load-$mode"
        if [ "$mode" = 1 ]; then
            [ "$(busybox readlink -f "$edu/driver")" = /sys/bus/pci/drivers/gcl_edu ] || fail gsp-binding
        else
            [ ! -L "$edu/driver" ] || fail "gsp-unexpected-binding-$mode"
        fi
        busybox rmmod gcl_pci || fail "gsp-unload-$mode"
        [ ! -d /sys/module/gcl_pci ] && [ ! -L "$edu/driver" ] && [ ! -e "$edu/gcl_dma" ] &&
            [ ! -e /dev/gcl-dma ] || fail "gsp-remains-$mode"
        log=$(busybox dmesg) || fail gsp-log
        if printf '%s\n' "$log" | busybox grep -Eq 'BUG:|WARNING:|Oops:|Kernel panic|Call Trace:|general protection fault|GCL_EDU_DRAIN_FAILED'; then
            fail "gsp-kernel-$mode"
        fi
        record=$(printf '%s\n' "$log" | busybox sed -n 's/^.*\(GCL_GSP .*\)$/\1/p')
        [ "$record" = "GCL_GSP mode=$mode rc=$rc pages=179 released=179 commands=$commands irq=$commands quarantine=0" ] || fail "gsp-record-$mode"
        echo "$record"
    done
    echo GCL_GSP_PASS
    busybox poweroff -f
    exit 0
fi
# Pool test has no fixed virtio PCI addresses. Enumerate independently of
# driver probe order and compare every device's final hardware counters.
if busybox grep -qw 'gcl_pool=1' /proc/cmdline; then
    victim=$(busybox sed -n 's/.*gcl_victim=\([^ ]*\).*/\1/p' /proc/cmdline)
    [ -n "$victim" ] || fail missing-victim
    for mode in pool pool-fault; do
        if [ "$mode" = pool ]; then
            busybox insmod /gcl_pci.ko lab=1 multi=1 || fail pool-load
            /gcl-submit pool || fail pool-client
        else
            busybox insmod /gcl_pci.ko lab=1 multi=1 inject_user_timeout=1 fault_pci="$victim" || fail fault-load
            /gcl-submit pool-fault "$victim" || fail pool-timeout
        fi
        set -- /dev/gcl-vgpu-*
        count=$#
        for endpoint in "$@"; do
            [ -c "$endpoint" ] || fail missing-endpoint
            addr=${endpoint##*/gcl-vgpu-}
            set -- /sys/bus/pci/devices/"$addr"/virtio*/gcl_queue
            [ "$#" = 1 ] && [ -f "$1" ] || fail wrong-queue
            state=$(busybox cat "$1") || fail missing-state
            status=0
            pending=0
            if [ "$mode" = pool ]; then
                submitted=$((176 + 2 * (count - 1)))
            elif [ "$addr" = "$victim" ]; then
                submitted=164
                pending=1
                status=-110
            else
                submitted=166
            fi
            [ "$state" = "status=$status submitted=$submitted completed=$((submitted - pending)) depth=8 highwater=4 inflight=$pending kicks=$((submitted - 120)) shadow_bytes=6912" ] || fail "pool-accounting-$addr-$state"
            echo "GCL_POOL_STATE mode=$mode pci=$addr $state"
        done
        busybox rmmod gcl_pci || fail pool-unload
        for entry in /dev/gcl-vgpu* /sys/bus/virtio/devices/*/gcl_queue; do
            [ ! -e "$entry" ] || fail pool-endpoint-remains
        done
    done
    if busybox dmesg | busybox grep -Eq 'BUG:|WARNING: CPU:|Oops:|general protection fault'; then
        fail pool-diagnostic
    fi
    echo GCL_POOL_PASS
    busybox poweroff -f
    exit 0
fi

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

if busybox grep -qw 'gcl_dual=1' /proc/cmdline; then
    vpeer=/sys/bus/virtio/devices/virtio1
    peerpci=/sys/bus/pci/devices/0000:00:04.0
    [ -d "$peerpci/virtio1" ] && [ -d "$vpci/virtio0" ] || fail wrong-slots
    [ "$(busybox cat "$peerpci/vendor")" = 0x1af4 ] || fail peer-vendor
    [ "$(busybox cat "$peerpci/device")" = 0x1050 ] || fail peer-type
    busybox insmod /gcl_pci.ko lab=1 || fail default-single
    [ -c /dev/gcl-vgpu ] && [ ! -e /dev/gcl-vgpu1 ] || fail dual-opt-in
    unload
    expect_queue() {
        actual=$(busybox cat "$1/gcl_queue") || fail "queue-$mode"
        echo "GCL_PAIR_QUEUE $mode $1 $actual"
        [ "$actual" = "status=$2 submitted=$3 completed=$4 depth=8 highwater=4 inflight=$5 kicks=$6 shadow_bytes=6912" ] || fail "counts-$mode"
    }
    for mode in dual dual-fault dual-reset; do
        options=
        if [ "$mode" = dual-fault ]; then options=inject_user_timeout=1; fi
        busybox insmod /gcl_pci.ko lab=1 dual=1 $options || fail "load-$mode"
        [ -c /dev/gcl-vgpu ] && [ -c /dev/gcl-vgpu1 ] || fail "devices-$mode"
        if [ "$mode" = dual-reset ]; then
            busybox mkfifo /req /ack || fail fifo
            exec 3<>/req 4<>/ack
            /gcl-submit dual-reset <&4 >&3 &
            client=$!
            read -r -t 10 request <&3 && [ "$request" = RESET_A ] || fail reset-request
            echo virtio0 > /sys/bus/virtio/drivers/gcl_virtio/unbind || fail unbind-peer
            [ ! -e /dev/gcl-vgpu ] && [ -c /dev/gcl-vgpu1 ] || fail isolated-removal
            echo virtio0 > /sys/bus/virtio/drivers/gcl_virtio/bind || fail bind-peer
            echo BOUND_A >&4
            wait "$client" || fail reset-client
            read -r -t 10 result <&3 && [ "$result" = "GCL_DUAL_RESET_OK token=161 detached=19 old_key=116" ] || fail reset-result
            echo "$result"
            exec 3>&- 4>&-
        else
            /gcl-submit "$mode" || fail "client-$mode"
        fi
        if [ "$mode" = dual ]; then
            expect_queue "$vdev" 0 208 208 0 88
            expect_queue "$vpeer" 0 206 206 0 86
        elif [ "$mode" = dual-reset ]; then
            expect_queue "$vdev" 0 168 168 0 48
            expect_queue "$vpeer" 0 170 170 0 50
        else
            expect_queue "$vdev" 0 170 170 0 50
            expect_queue "$vpeer" -110 166 165 1 46
        fi
        unload
        [ ! -e /dev/gcl-vgpu1 ] && [ ! -e "$vpeer/gcl_queue" ] && [ ! -L "$vpeer/driver" ] || fail peer-remains
    done
    mode=trace
    busybox insmod /gcl_pci.ko lab=1 dual=1 || fail load-trace
    /gcl-tests --ignored --exact scheduler::trace::guest::paired_claims --nocapture --test-threads=1 || fail trace
    busybox dmesg | busybox sed -n 's/^.*GCL_KERNEL_TRACE /GCL_KERNEL_TRACE /p'
    expect_queue "$vdev" 0 170 170 0 50
    expect_queue "$vpeer" 0 167 167 0 47
    unload
    [ ! -e /dev/gcl-vgpu1 ] && [ ! -e "$vpeer/gcl_queue" ] || fail trace-remains
    for mode in objects objects-fault; do
        options=
        if [ "$mode" = objects-fault ]; then options=inject_user_timeout=1; fi
        busybox insmod /gcl_pci.ko lab=1 dual=1 $options || fail "load-$mode"
        /gcl-submit "$mode" || fail "client-$mode"
        if [ "$mode" = objects ]; then
            expect_queue "$vdev" 0 172 172 0 52
            expect_queue "$vpeer" 0 171 171 0 51
        else
            expect_queue "$vdev" 0 166 166 0 46
            expect_queue "$vpeer" -110 164 163 1 44
        fi
        unload
        [ ! -e /dev/gcl-vgpu1 ] && [ ! -e "$vpeer/gcl_queue" ] || fail "peer-$mode"
    done
    busybox dmesg | busybox sed -n 's/^.*GCL_LEASE /GCL_LEASE /p' | busybox tail -n 6
    busybox dmesg | busybox sed -n 's/^.*GCL_RESET_DRAIN /GCL_RESET_DRAIN /p' | busybox tail -n 1
    if busybox dmesg | busybox grep -Eq 'BUG:|WARNING: CPU:|Oops:|general protection fault'; then
        fail dual-kernel-diagnostic
    fi
    startup=$(busybox dmesg | busybox grep 'GA10X_MODEL_OK' | busybox tail -n 1)
    case "$startup" in
        *"GA10X_MODEL_OK stages=6 refusals=6 quarantine=18 cycles=10 hardware=0"*) echo GCL_GA10X_MODEL_OK stages=6 refusals=6 quarantine=18 cycles=10 hardware=0 ;;
        *) fail missing-ga10x-model ;;
    esac
    echo GCL_DUAL_PASS
    busybox poweroff -f
    exit 0
fi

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
for mode in shared_timeout shared_clients; do
    options=
    expected="status=0 submitted=237 completed=237 depth=8 highwater=4 inflight=0 kicks=117 shadow_bytes=6912"
    if [ "$mode" = shared_timeout ]; then
        options=inject_user_timeout=1
        expected="status=-110 submitted=167 completed=166 depth=8 highwater=4 inflight=1 kicks=47 shadow_bytes=6912"
    fi
    busybox insmod /gcl_pci.ko lab=1 $options || fail "load-$mode"
    GCL_LAB_SHARED=1 /gcl-tests --ignored --exact "scheduler::trace::guest::$mode" --nocapture --test-threads=1 || fail "$mode"
    result=$(busybox cat "$vdev/gcl_queue") || fail "status-$mode"
    echo "GCL_SHARED_QUEUE $mode $result"
    [ "$result" = "$expected" ] || fail "counters-$mode"
    unload
done
# One context can be cancelled while other clients retain pages on this PCI.
# Lose a real DETACH acknowledgement first, then reload for the healthy case.
for mode in shared_reset_timeout shared_reset; do
    if [ "$mode" = shared_reset_timeout ]; then
        options=inject_user_timeout=1
        expected="status=-110 submitted=167 completed=166 depth=8 highwater=4 inflight=1 kicks=47 shadow_bytes=6912"
        counts="resets=0 discarded=0 rejected=2 retained=2 status=-110 inflight=1"
    else
        options=
        expected="status=0 submitted=177 completed=177 depth=8 highwater=4 inflight=0 kicks=57 shadow_bytes=6912"
        counts="resets=3 discarded=2 rejected=7 retained=0 status=0 inflight=0"
    fi
    busybox insmod /gcl_pci.ko lab=1 $options || fail "load-$mode"
    GCL_LAB_SHARED=1 /gcl-tests --ignored --exact "scheduler::trace::guest::$mode" --nocapture --test-threads=1 || fail "$mode"
    result=$(busybox cat "$vdev/gcl_queue") || fail "status-$mode"
    echo "GCL_CONTEXT_QUEUE $mode $result"
    [ "$result" = "$expected" ] || fail "counters-$mode"
    unload
    stats=$(busybox dmesg | busybox sed -n 's/^.*GCL_CONTEXT_STATS //p' | busybox tail -n 1)
    echo "GCL_CONTEXT_STATS $mode $stats"
    [ "$stats" = "$counts" ] || fail "stats-$mode"
done
for option in shared_quota=9 shared_capacity=9; do
    if busybox insmod /gcl_pci.ko lab=1 "$option"; then
        fail "accepted-$option"
    fi
    [ ! -d /sys/module/gcl_pci ] && [ ! -e /dev/gcl-vgpu ] || fail "partial-$option"
done
echo GCL_QUOTA_LIMITS_REJECTED
for mode in quota_timeout shared_quota; do
    if [ "$mode" = quota_timeout ]; then
        # Replay the lost DETACH case under quota. No charge can be refunded
        # by close while the common device status is uncertain.
        busybox insmod /gcl_pci.ko lab=1 shared_quota=2 shared_capacity=2 inject_user_timeout=1 || fail "load-$mode"
        evidence=$(GCL_LAB_SHARED=1 /gcl-tests --ignored --exact scheduler::trace::guest::shared_reset_timeout --nocapture --test-threads=1) || fail "$mode"
        case "$evidence" in
            *"GCL_CONTEXT_TIMEOUT_OK detach=lost blocked=2 preserved=1"*) ;;
            *) fail quota-timeout-client ;;
        esac
        expected="status=-110 submitted=167 completed=166 depth=8 highwater=4 inflight=1 kicks=47 shadow_bytes=6912"
        counts="limit=2 capacity=2 admitted=2 returned=0 edquot=0 enospc=0 peak=2 held=2 drained_refs=2"
    else
        busybox insmod /gcl_pci.ko lab=1 shared_quota=3 shared_capacity=7 || fail "load-$mode"
        GCL_LAB_SHARED=1 /gcl-tests --ignored --exact scheduler::trace::guest::shared_quota --nocapture --test-threads=1 || fail "$mode"
        expected="status=0 submitted=187 completed=187 depth=8 highwater=4 inflight=0 kicks=67 shadow_bytes=6912"
        counts="limit=3 capacity=7 admitted=11 returned=11 edquot=4 enospc=1 peak=7 held=0 drained_refs=0"
    fi
    result=$(busybox cat "$vdev/gcl_queue") || fail "status-$mode"
    echo "GCL_QUOTA_QUEUE $mode $result"
    [ "$result" = "$expected" ] || fail "counters-$mode"
    unload
    stats=$(busybox dmesg | busybox sed -n 's/^.*GCL_QUOTA_STATS //p' | busybox tail -n 1)
    echo "GCL_QUOTA_STATS $mode $stats"
    [ "$stats" = "$counts" ] || fail "stats-$mode"
done
if busybox grep -qw 'gcl_dma=1' /proc/cmdline; then
    edu=/sys/bus/pci/devices/0000:00:05.0
    [ "$(busybox cat "$edu/vendor")" = 0x1234 ] && [ "$(busybox cat "$edu/device")" = 0x11e8 ] || fail edu-id
    [ ! -L "$edu/driver" ] || fail edu-unexpected-owner
    for mode in dma-fault dma; do
        args=
        if [ "$mode" = dma-fault ]; then args=edu_timeout=1; fi
        busybox insmod /gcl_pci.ko lab=1 edu=1 $args || fail edu-load
        [ -c /dev/gcl-dma ] || fail edu-node
        /gcl-submit "$mode" || fail "client-$mode"
        if [ "$mode" = dma-fault ]; then
            # Observe the late interrupt while the request stays quarantined.
            busybox sleep 1
            expected="status=-110 issued=1 irq=1 verified=0 busy=0"
        else
            expected="status=0 issued=128 irq=128 verified=131072 busy=0"
        fi
        result=$(busybox cat "$edu/gcl_dma") || fail edu-queue
        echo "GCL_EDU $mode $result"
        [ "$result" = "$expected" ] || fail "counters-$mode"
        unload
        [ ! -e /dev/gcl-dma ] && [ ! -L "$edu/driver" ] && [ ! -e "$edu/gcl_dma" ] || fail edu-remains
    done
fi
if busybox dmesg | busybox grep -Eq 'BUG:|WARNING: CPU:|Oops:|general protection fault|GCL_EDU_DRAIN_FAILED'; then
    fail kernel-diagnostic
fi
echo GCL_SMOKE_PASS
busybox poweroff -f
