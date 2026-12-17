#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-only
# Idle Linux lab only. Use systemd-run --collect --wait --property=Type=exec
# so the EXIT handler survives loss of SSH. No PCI reset or driver_override.
set -euo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin LC_ALL=C
die() { echo "STOP: $*" >&2; exit 1; }
[[ $EUID == 0 && ( $# == 4 || $# == 5 ) && $1 == --idle-greeter ]] ||
    die 'expected --idle-greeter BDF SHA256 MODE [PEER]'
bdf=$2
hash=$3
mode=$4
peer=
address_re='^[0-9a-f]{4}:[0-9a-f]{2}:[01][0-9a-f]\.0$'
[[ $bdf =~ $address_re && $hash =~ ^[0-9a-f]{64}$ ]] || die 'invalid target or SHA256'
targets=("$bdf")
module_args=(bdf="$bdf" mode="$mode")
case $mode in
    boot) result='gsp=1 mmu=0 copy=0 peer=0' ;;
    mmu)  result='gsp=1 mmu=1 copy=0 peer=0' ;;
    copy) result='gsp=1 mmu=1 copy=1 peer=0' ;;
    peer|bench)
        [[ $# == 5 && $5 =~ $address_re && $5 != "$bdf" ]] || die 'expected a distinct peer'
        peer=$5
        targets+=("$peer")
        module_args+=(peer_bdf="$peer")
        result='gsp=1 mmu=1 copy=1 peer=1'
        ;;
    *) die 'expected boot, mmu, copy, peer or bench' ;;
esac
[[ -n $peer || $# == 4 ]] || die 'unexpected peer'
expected="mode=$mode $result"
cd "$(dirname "$0")/.."
ko=target/direct/gcl_direct.ko
pci=/sys/bus/pci/devices
nv=/sys/bus/pci/drivers/nvidia
exec {lock}>/run/lock/gcl-direct.lock
flock -n "$lock" || die 'another direct test is running'

owner() {
    local link
    if [[ -L $1/driver ]] && link=$(readlink "$1/driver"); then
        echo "${link##*/}"
    elif [[ -d $1 && ! -L $1/driver && ! -e $1/driver ]]; then
        echo none
    else
        echo unknown
    fi
}
verify_module() {
    local params p
    [[ ! -e /sys/module/gcl_direct && ! -e /sys/bus/pci/drivers/gcl_direct &&
       $(modinfo -F name "$ko") == gcl_direct &&
       $(modinfo -F vermagic "$ko") == "$(uname -r) "* ]] || die 'unexpected module state'
    params=$(modinfo -F parm "$ko") || die 'module parameters unavailable'
    for p in "${module_args[@]}"; do
        grep -q "^${p%%=*}:" <<<"$params" || die "missing parameter ${p%%=*}"
    done
    echo "$hash  $ko" | sha256sum --check --status - || die 'module changed'
}

# Flags can change when a PCI driver reserves a BAR. Only compare ranges.
ranges() {
    awk 'NF < 2 {exit 1} {print $1, $2} END {if (NR < 6) exit 1}' "$pci/$1/resource"
}
declare -A bars=() groups=() others=()
remember_other() {
    local addr=$1
    others[$addr]=$(owner "$pci/$addr")
    [[ ${others[$addr]} != unknown ]] || die "unknown owner: $addr"
    bars[$addr]=$(ranges "$addr") || die "cannot snapshot ranges: $addr"
}
group_snapshot() {
    local addr=$1 group policy audio=${1%.*}.1
    local -a members
    group=$(readlink -e "$pci/$addr/iommu_group") || return 1
    policy=$(cat "$group/type") || return 1
    [[ $policy == DMA || $policy == DMA-FQ ]] || return 1
    members=("$group"/devices/*)
    [[ ${#members[@]} == 2 && $group/devices/$addr -ef $pci/$addr &&
       $group/devices/$audio -ef $pci/$audio &&
       $(<"$pci/$audio/vendor") == 0x10de && $(<"$pci/$audio/class") == 0x040300 &&
       $(owner "$pci/$audio") == snd_hda_intel ]] || return 1
    echo "$group $policy"
}
verify_target() {
    local addr=$1 dev=$pci/$1
    [[ $(owner "$dev") == nvidia && $nv/$addr -ef $dev &&
       $(<"$dev/vendor") == 0x10de && $(<"$dev/device") == 0x2204 &&
       $(<"$dev/class") == 0x030000 && $(<"$dev/boot_vga") == 0 &&
       $(<"$dev/driver_override") == '(null)' && ! -e $dev/gcl_result &&
       -L $dev/iommu_group && -e $nv/bind && -e $nv/unbind ]] ||
        die "expected a secondary NVIDIA GA102: $addr"
}
unchanged() {
    local addr
    for addr in "${!others[@]}"; do
        [[ $(owner "$pci/$addr") == "${others[$addr]}" ]] ||
            { echo "owner changed: $addr" >&2; return 1; }
    done
    for addr in "${!bars[@]}"; do
        [[ $(ranges "$addr") == "${bars[$addr]}" ]] ||
            { echo "BAR address changed: $addr" >&2; return 1; }
    done
    for addr in "${targets[@]}"; do
        [[ $(group_snapshot "$addr") == "${groups[$addr]}" ]] ||
            { echo "IOMMU group changed: $addr" >&2; return 1; }
    done
}
verify_greeter() {
    local seat
    [[ $(cat /sys/class/graphics/fb*/name) == astdrmfb ]] || die 'independent ASPEED framebuffer required'
    seat=$(loginctl show-seat seat0 -p Sessions --value)
    [[ $seat =~ ^[a-zA-Z0-9]+$ && $(loginctl show-session "$seat" -p Class --value) == greeter ]] ||
        die 'expected a single greeter on seat0'
    systemctl is-active --quiet gdm.service || die 'GDM not active'
}
verify_module
verify_greeter
for addr in "${targets[@]}"; do
    verify_target "$addr"
    bars[$addr]=$(ranges "$addr") || die "cannot snapshot ranges: $addr"
    groups[$addr]=$(group_snapshot "$addr") || die "unexpected IOMMU group: $addr"
    remember_other "${addr%.*}.1"
done
persist=no
if systemctl is-active --quiet nvidia-persistenced; then persist=yes; fi
declare -A sampled=()
for gpu in "$nv"/????:??:??.?; do
    [[ -L $gpu ]] || die 'missing NVIDIA device'
    addr=${gpu##*/}
    if [[ $addr != "$bdf" && $addr != "$peer" ]]; then
        remember_other "$addr"
        [[ ${others[$addr]} == nvidia ]] || die "neighbor changed: $addr"
    fi
    sample=$(nvidia-smi --id="$addr" --format=csv,noheader,nounits \
        --query-gpu=display_active,utilization.gpu,utilization.encoder,utilization.decoder,encoder.stats.sessionCount,memory.used)
    [[ $sample =~ ^Disabled,\ 0,\ 0,\ 0,\ 0,\ ([0-9]+)$ && ${BASH_REMATCH[1]} -le 32 ]] ||
        die "busy: $addr $sample"
    jobs=$(nvidia-smi --id="$addr" --format=csv,noheader,nounits --query-compute-apps=pid)
    [[ -z $jobs ]] || die "compute clients active: $addr"
    sampled[$addr]=yes
done
for addr in "${targets[@]}"; do
    [[ ${sampled[$addr]:-no} == yes ]] || die "target not sampled: $addr"
done

cursor=$(journalctl -k -n0 --show-cursor --no-pager | sed -n 's/^-- cursor: //p')
[[ -n $cursor ]] || die 'no kernel journal cursor'
taint_before=$(</proc/sys/kernel/tainted)
check_kernel() {
    local lines addr pattern
    # The first prototype reported successful transfers even after a BAR
    # teardown timeout. A completed unload and a clean kernel run are required.
    lines=$(journalctl -k --after-cursor="$cursor" -o cat --no-pager) || return 1
    [[ $(</proc/sys/kernel/tainted) == "$taint_before" ]] || return 1
    pattern='WARNING:|IO_PAGE_FAULT|NVRM: Xid|BUG:|AER:|Oops:|Call Trace:|gcl_direct .*([Ff]ault|timeout|rc=-|[Ee]rror)'
    if grep -Ei "$pattern" <<<"$lines" >&2; then return 1; fi
    for addr in "${targets[@]}"; do
        [[ $(grep -Fc "gcl_direct $addr: GCL gsp_running=1 riscv=1 init_done=1 " <<<"$lines") == 1 &&
           $(grep -Fxc "gcl_direct $addr: GCL shutdown gsp_running=0" <<<"$lines") == 1 ]] || return 1
    done
    if [[ $mode == bench ]]; then
        # One run measures one direction. Require exactly one completion
        # from this initiator, with the selected provider and no fallback.
        local completion
        completion=$(grep -F "gcl_direct $bdf: GCL BENCH_DONE " <<<"$lines") || return 1
        [[ $completion == "gcl_direct $bdf: GCL BENCH_DONE provider=$peer verified=1 host_fallback=0 rc=0" ]] || return 1
    fi
}
attempted=no
removed=()
released=()
restore() {
    local rc=$? addr dev m gdm
    trap - EXIT
    trap '' HUP INT TERM
    set +e
    if [[ $attempted == yes && -d /sys/module/gcl_direct ]]; then
        if ! rmmod gcl_direct; then
            udevadm settle --timeout=10
            rmmod gcl_direct || rc=1
        fi
    fi
    # A failed unbind may have taken effect. Never detach another owner.
    for addr in "${released[@]}"; do
        case $(owner "$pci/$addr") in
            none) printf '%s' "$addr" > "$nv/bind" || rc=1 ;;
            nvidia) ;;
            *) rc=1 ;;
        esac
    done
    for m in "${removed[@]}"; do
        [[ -d /sys/module/$m ]] || modprobe "$m" || rc=1
    done
    if [[ $persist == yes ]]; then
        systemctl start nvidia-persistenced || rc=1
        systemctl is-active --quiet nvidia-persistenced || rc=1
    fi
    systemctl start gdm.service || rc=1
    gdm=$(systemctl is-active gdm.service)
    [[ $gdm == active && ! -e /sys/module/gcl_direct &&
       ! -e /sys/bus/pci/drivers/gcl_direct ]] || rc=1
    unchanged || rc=1
    for addr in "${targets[@]}"; do
        dev=$pci/$addr
        [[ $(owner "$dev") == nvidia && $nv/$addr -ef $dev && ! -e $dev/gcl_result ]] || rc=1
    done
    if (( rc == 0 )) && ! check_kernel; then
        echo 'STOP: kernel or GSP shutdown check failed' >&2
        rc=1
    fi
    for addr in "${targets[@]}"; do
        echo "RESTORE pci=$addr owner=$(owner "$pci/$addr") gdm=$gdm rc=$rc"
    done
    exit "$rc"
}
verify_greeter
trap restore EXIT
trap 'exit 130' HUP INT TERM
for addr in "${targets[@]}"; do
    echo "BEGIN pci=$addr kernel=$(uname -r) mode=$mode group=${groups[$addr]}"
done
systemctl stop gdm.service
if [[ $persist == yes ]]; then systemctl stop nvidia-persistenced; fi
udevadm settle --timeout=10
for m in nvidia_drm nvidia_modeset nvidia_uvm; do
    [[ -d /sys/module/$m ]] || continue
    [[ $(</sys/module/"$m"/refcnt) == 0 ]] || die "$m still in use"
    modinfo "$m" >/dev/null
    removed=("$m" "${removed[@]}")
    rmmod "$m"
done
[[ $(</sys/module/nvidia/refcnt) == 0 ]] || die 'NVIDIA still in use'
verify_module
unchanged || die 'PCI state changed'
for addr in "${targets[@]}"; do
    verify_target "$addr"
    [[ $(</sys/module/nvidia/refcnt) == 0 ]] || die "NVIDIA no longer idle: $addr"
    released+=("$addr")
    printf '%s' "$addr" > "$nv/unbind"
    [[ $(owner "$pci/$addr") == none ]] || die "not released: $addr"
done
for addr in "${targets[@]}"; do
    [[ $(owner "$pci/$addr") == none ]] || die "target reclaimed: $addr"
done
unchanged || die 'PCI state changed before insertion'
verify_module
attempted=yes
insmod "$ko" "${module_args[@]}"
unchanged || die 'PCI state changed during test'
for addr in "${targets[@]}"; do
    dev=$pci/$addr
    [[ $(owner "$dev") == gcl_direct && -f $dev/gcl_result ]] || die "missing direct result: $addr"
    # Check every byte twice, including the final newline and any extra lines.
    for pass in 1 2; do
        printf '%s\n' "$expected" | cmp -s - "$dev/gcl_result" || die "invalid result $pass: $addr"
    done
    echo "RESULT pci=$addr $expected"
done
for addr in "${targets[@]}"; do
    echo "PASS bound pci=$addr owner=gcl_direct mode=$mode"
done
