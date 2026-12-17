#!/usr/bin/env bash
# Run as the normal user after sudo -v. Module insertion is transient.
# This script never binds or unbinds a PCI function.
set -euo pipefail
cd "$(dirname "$0")/.."
ko=target/native/gcl_pci.ko
report=/sys/module/gcl_pci/parameters/report
pairs=no
if [[ ${1:-} == --pairs ]]; then
    shift
    pairs=yes
    [[ $# -ge 2 ]] || exit 2
    grep -q '^peer_bdf:' <<<"$(modinfo -F parm "$ko")"
fi
[[ $# -ge 1 && -n ${GCL_MODULE_SHA256:-} ]] || {
    echo "Usage: GCL_MODULE_SHA256=<verified digest> bash lab/observe-pci.sh [--pairs] <BDF> ..." >&2
    exit 2
}
[[ ${GCL_MODULE_SHA256} =~ ^[0-9a-f]{64}$ ]]
[[ $(modinfo -F name "$ko") == gcl_pci ]]
[[ $(modinfo -F vermagic "$ko") == "$(uname -r) "* ]]
[[ ! -e /sys/module/gcl_pci ]]
declare -A seen=()
for bdf in "$@"; do
    [[ $bdf =~ ^[0-9a-f]{4}:[0-9a-f]{2}:[01][0-9a-f]\.[0-7]$ ]] || exit 2
    [[ ! -v "seen[$bdf]" ]] || exit 2
    seen[$bdf]=1
    class=$(<"/sys/bus/pci/devices/$bdf/class")
    [[ $class == 0x0300?? || $class == 0x0302?? ]] || exit 2
done
loaded=no
cleanup() {
    if [[ $loaded == yes ]]; then
        sudo -n rmmod gcl_pci
        loaded=no
    fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM
if [[ $pairs == yes ]]; then
    # Each snapshot includes both directions. No vendor library, no BAR reads.
    while (( $# > 1 )); do
        left=$1
        shift
        for right in "$@"; do
            a=/sys/bus/pci/devices/$left
            b=/sys/bus/pci/devices/$right
            owner_a=$(readlink "$a/driver" || true)
            owner_b=$(readlink "$b/driver" || true)
            bars_a=$(<"$a/resource")
            bars_b=$(<"$b/resource")
            echo "$GCL_MODULE_SHA256  $ko" | sha256sum --check --status -
            sudo -n insmod "$ko" observe=1 bdf="$left" peer_bdf="$right"
            loaded=yes
            pair=$(sudo -n cat "$report")
            [[ $pair == "$(sudo -n cat "$report")" && ! -e /sys/bus/pci/drivers/gcl_pci ]]
            cleanup
            printf '%s\n' "$pair"
            mapfile -t lines <<<"$pair"
            end=' linux_p2pdma=NOT_QUERIED distance=-1 dma_ops=-1 peer_memory=0 host_fallback=0 transfer=NOT_RUN'
            [[ ${#lines[@]} == 3 && ${lines[0]} == "mode=peer bdf=$left peer_bdf=$right binding_changed=0 mmio=0 dma=0 compute=0" ]]
            [[ ${lines[1]} == "route requester=$left provider=$right "*"$end" ]]
            [[ ${lines[2]} == "route requester=$right provider=$left "*"$end" ]]
            [[ ! -e /sys/module/gcl_pci && $(<"$a/resource") == "$bars_a" && $(<"$b/resource") == "$bars_b" ]]
            [[ $(readlink "$a/driver" || true) == "$owner_a" && $(readlink "$b/driver" || true) == "$owner_b" ]]
            echo "PASS pair bdf=$left peer_bdf=$right owners_unchanged=1 bars_unchanged=1 unloaded=1"
        done
    done
    exit 0
fi
for bdf in "$@"; do
    dev=/sys/bus/pci/devices/$bdf
    before=$(readlink "$dev/driver" || true)
    bars=$(<"$dev/resource")
    echo "$GCL_MODULE_SHA256  $ko" | sha256sum --check --status -
    sudo -n insmod "$ko" observe=1 bdf="$bdf"
    loaded=yes
    a=$(sudo -n cat "$report")
    printf '%s\n' "$a"
    [[ $a == "$(sudo -n cat "$report")" ]]
    [[ ${a%%$'\n'*} == "mode=observe bdf=$bdf binding_changed=0 mmio=0 dma=0 compute=0" ]]
    [[ ! -e /sys/bus/pci/drivers/gcl_pci && ! -e $dev/gcl_info && ! -e $dev/gcl_firmware ]]
    [[ $(readlink "$dev/driver" || true) == "$before" ]]
    cleanup
    [[ ! -e /sys/module/gcl_pci && -d $dev && $(<"$dev/resource") == "$bars" ]]
    [[ $(readlink "$dev/driver" || true) == "$before" ]]
    echo "PASS observe bdf=$bdf owner=${before##*/} bars_unchanged=1 unloaded=1"
done
