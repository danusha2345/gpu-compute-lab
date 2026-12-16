#!/usr/bin/env bash
# Run only a disposable Linux guest with the virtual EDU PCI controller.
# One low-priority TCG vCPU. No disks, networks, display or PCI passthrough.
set -euo pipefail
cd "$(dirname "$0")/.."
vm="$PWD/target/vm"
qemu=${QEMU_BIN:-qemu-system-x86_64}
for x in vmlinuz radix-private.gz gcl_pci.ko; do
    test -r "$vm/$x" || { echo "Missing $vm/$x" >&2; exit 2; }
done
opts=()
if [[ -n ${QEMU_FIRMWARE_DIR:-} ]]; then opts+=(-L "$QEMU_FIRMWARE_DIR"); fi
log=$(mktemp)
trap 'rm -f -- "$log"' EXIT
# The launcher's timeout is independent of the per-message deadline.
timeout 240s nice -n 19 "$qemu" "${opts[@]}" \
    -nodefaults -no-user-config -no-reboot -machine pc \
    -accel tcg,thread=single -cpu max -smp 1 -m 512M -display none \
    -monitor none -serial stdio -nic none -device edu,addr=0x5,dma_mask=0xffffffff \
    -kernel "$vm/vmlinuz" -initrd "$vm/radix-private.gz" \
    -append 'console=ttyS0 quiet panic=-1 oops=panic gcl_session=1' 2>&1 |
    tr -d '\r' | tee "$log" >&2
if grep -Eq 'BUG:|WARNING:|Oops:|Kernel panic|Call Trace:|general protection fault|GCL_[A-Z_]*FAIL' "$log"; then
    exit 1
fi
# Validate the complete marker stream. Emit only verified lines on stdout.
expected() {
    printf 'GCL_MODULE %s  /gcl_pci.ko\n' "$(sha256sum "$vm/gcl_pci.ko" | cut -d ' ' -f1)"
    local i fault pages
    local statuses=(-12 -12 -12 -22 -110 -74 -110 -116 -74 -95 -74 -5 -116 -74 0 0)
    local counts=(0 0 0 0 1 86 94 94 86 88 94 80 80 94 104 104)
    local sizes=(24 9309 9316)
    for i in "${!statuses[@]}"; do
        fault=$((i < 14 ? i + 1 : 0))
        pages=${sizes[i]:-9495}
        if (( fault == 0 )); then
            printf 'GCL_INFO epoch=%d mask=5 tpcs=5 regions=3 candidate=25592594432\n' "$((i+1))"
            printf 'GCL_MMU epoch=%d tables=12 copied=8192 free=25592586240\n' "$((i+1))"
            printf 'GCL_CE epoch=%d posted=18 retired=18 bytes=6912 fence=4294967312\n' "$((i+1))"
        fi
        printf 'GCL_BOOT epoch=%d fault=%d rc=%d pages=%d released=%d commands=%d irq=%d quarantine=0\n' \
            "$((i+1))" "$fault" "${statuses[i]}" "$pages" "$pages" "${counts[i]}" "${counts[i]}"
    done
    echo GCL_BOOT_PASS
}
diff -u <(expected) <(grep GCL_ "$log")
grep '^GCL_' "$log"
