#!/usr/bin/env bash
# Diskless software-only test of two independent Linux application queues.
set -euo pipefail
cd "$(dirname "$0")/.."
vm="$PWD/target/vm"
for f in vmlinuz initrd.gz gcl_pci.ko gcl-submit gcl-tests; do
    test -r "$vm/$f" || { echo "Missing $vm/$f" >&2; exit 2; }
done
log=$(mktemp)
trap 'rm -f -- "$log"' EXIT
qemu=${QEMU_BIN:-qemu-system-x86_64}
opts=()
if [[ -n ${QEMU_FIRMWARE_DIR:-} ]]; then opts+=(-L "$QEMU_FIRMWARE_DIR"); fi
# Slot list affects the virtual machine only. The two processes always
# open the same first endpoint. Other queues must stay idle.
slots=("$@")
if (( ${#slots[@]} == 0 )); then slots=(3); fi
first=32
for slot in "${slots[@]}"; do
    [[ $slot =~ ^([3-9]|[12][0-9]|3[01])$ ]] || exit 2
    if (( slot < first )); then first=$slot; fi
    printf -v addr '%x' "$slot"
    opts+=(-device "virtio-gpu-pci,addr=0x$addr,disable-legacy=on,max_outputs=1")
done
timeout 180s nice -n 19 "$qemu" -nodefaults -no-user-config -no-reboot \
    -machine pc -accel tcg,thread=single -cpu max -smp 1 -m 384M \
    -display none -monitor none -serial stdio -nic none -device VGA,addr=0x2 \
    "${opts[@]}" -kernel "$vm/vmlinuz" -initrd "$vm/initrd.gz" \
    -append "console=ttyS0 quiet panic=-1 oops=panic gcl_apps=1" 2>&1 |
    tr -d '\r' | tee "$log" >&2
if grep -Eq 'GCL_.*FAIL|BUG:|WARNING:|Kernel panic|Oops:|Call Trace:|general protection fault' "$log"; then exit 1; fi
expected() {
    echo 'GCL_KERNEL 6.1.0-50-cloud-amd64'
    for pair in MODULE:gcl_pci.ko CLIENT:gcl-submit TESTS:gcl-tests; do
        local f=${pair#*:}
        printf 'GCL_%s %s  /%s\n' "${pair%:*}" "$(sha256sum "$vm/$f" | cut -d ' ' -f1)" "$f"
    done
    echo 'GCL_NOUVEAU_MEMFD_OK'
    printf 'GCL_APPS_PAUSED endpoint=/dev/gcl-vgpu-0000:00:%02x.0 pending=8 progress=5\n' "$first"
    echo 'GCL_APPS_ASYNC_OK completed=8 bytes=53195 progress_a=5'
    echo 'GCL_APPS_MANUAL_OK completed=8 bytes=57255 pending=0'
    echo 'GCL_APPS_STREAM bytes=8388681 batches=129 buffer=65533 quota=1 reopened=1'
    echo 'GCL_RECOVERY timeout=1 canceled=2 scrubbed=4 stale=1 epoch=2 peer_epoch=1 peer_pending=2'
    echo 'GCL_COMPUTE words=8195 launches=18 local_jobs=2 peer_jobs=4 chained_bytes=32780 guards=1'
    echo 'GCL_APPS_OK processes=2 sessions=2 fifo=8 foreign=2 stale=2 zero_reuse=2 close_pending=2'
    echo 'GCL_PROGRAMS_CHAIN_OK words=2051 copies=3 waits=2 blocked_ms=85 guards=1'
    echo 'GCL_PROGRAMS_CANCEL_OK reset=1 close=1 preserved=2 recovered=1 canceled=4'
    echo 'GCL_PROGRAMS_FANOUT_OK depth=8 rejection=1 propagated=2 producer_timeout=1'
    if (( ${#slots[@]} > 1 )); then
        echo 'GCL_PROGRAMS_CROSS_OK devices=2 waits=1 shared_bytes=0'
    else
        echo 'GCL_PROGRAMS_CROSS_SKIP reason=single_endpoint'
    fi
    echo 'GCL_PROGRAMS_OK queues=3 programs=2 opcodes=13'
    echo 'GCL_APPS_PASS'
}
diff -u <(expected) <(grep '^GCL_' "$log")
grep '^GCL_' "$log"
