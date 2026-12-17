#!/usr/bin/env bash
# Offline test host only. Run as a transient systemd service so SSH loss
# cannot strand a card. Requires an idle NVIDIA stack and an independent fb.
# Optional GA102 Falcon action runs after all read-only snapshots, on bdf only.
set -euo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin LC_ALL=C
die() { echo "STOP: $*" >&2; exit 1; }
[[ $EUID == 0 && $# -ge 3 && $# -le 7 && $1 == --idle-greeter ]] || die 'expected --idle-greeter BDF SHA256 [--hardware|--hardware-rom|--limits|--reset-falcon|--frts|--shutdown|--gsp|--vm|--ce-info|--pramin-read|--pramin|--ce-context|--ce-channel|--ce-bind|--ce-object|--ce-mapped|--ce-idle|--ce-copy|--ce-roundtrip|--ce-reuse|--ce-bytes|--ce-wrap|--ce-pair|--ce-batch|--ce-batch-wrap|--ce-split|--ce-cross|--ce-edges|--ce-large|--ce-scatter|--ce-striped|--ce-remap|--ce-rotate|--ce-tlb-wrap|--gr-info|--gr-golden|--gr-context|--gr-one|--gr-127|--gr-128|--gr-129|--gr-1023|--gr-1024|--gr-reuse|--gr-stream|--gr-wrap|--gr-pair|--gr-batch|--gr-batch-wrap|--gr-cross|--gr-program-one|--gr-program-mix|--gr-program-full|--gr-client=HEX|--gr-series=HEX:HEX:...|--gr-chain=HEX:HEX:...|--gr-resident=HEX:HEX:...|--gr-resident-[248]=HEX:HEX:...|--gr-busy=HEX:HEX:...|--gr-hybrid=HEX:HEX:...|--gr-long=HEX:HEX:...|--gr-range=N:HEX:HEX:...] [(--boot-id | --stage | --channels N) [PEER]]'
bdf=$2
hash=$3
peer=
targets=("$bdf")
address_re='^[0-9a-f]{4}:[0-9a-f]{2}:[01][0-9a-f]\.[0-7]$'
[[ $bdf =~ $address_re && $hash =~ ^[0-9a-f]{64}$ ]] || die 'invalid target'
read_id=0
stage=0
channels=0
shift 3
hardware=0
rom=0
step=0
gr_jobs=0
case ${1:-} in
    --limits) step=1 ;;
    --reset-falcon) step=2 ;;
    --frts) step=3 ;;
    --shutdown) step=4 ;;
    --gsp) step=5 ;;
    --vm) step=6 ;;
    --ce-info) step=7 ;;
    --pramin-read) step=8 ;;
    --pramin) step=9 ;;
    --ce-context) step=10 ;;
    --ce-channel) step=11 ;;
    --ce-bind) step=12 ;;
    --ce-object) step=13 ;;
    --ce-mapped) step=14 ;;
    --ce-idle) step=15 ;;
    --ce-copy) step=16 ;;
    --ce-roundtrip) step=17 ;;
    --ce-reuse) step=18 ;;
    --ce-bytes) step=19 ;;
    --ce-wrap) step=20 ;;
    --ce-pair) step=21 ;;
    --ce-batch) step=22 ;;
    --ce-batch-wrap) step=23 ;;
    --ce-split) step=24 ;;
    --ce-cross) step=25 ;;
    --ce-edges) step=26 ;;
    --ce-large) step=27 ;;
    --ce-scatter) step=28 ;;
    --ce-striped) step=29 ;;
    --ce-remap) step=30 ;;
    --ce-rotate) step=31 ;;
    --ce-tlb-wrap) step=32 ;;
    --gr-info) step=33 ;;
    --gr-golden) step=34 ;;
    --gr-context) step=35 ;;
    --gr-one) step=36 ;;
    --gr-127) step=37 ;;
    --gr-128) step=38 ;;
    --gr-129) step=39 ;;
    --gr-1023) step=40 ;;
    --gr-1024) step=41 ;;
    --gr-reuse) step=42 ;;
    --gr-stream) step=43 ;;
    --gr-wrap) step=44 ;;
    --gr-pair) step=45 ;;
    --gr-batch) step=46 ;;
    --gr-batch-wrap) step=47 ;;
    --gr-cross) step=48 ;;
    --gr-program-one) step=49 ;;
    --gr-program-mix) step=50 ;;
    --gr-program-full) step=51 ;;
    --gr-series=*|--gr-series-fast=*|--gr-series-vram=*|--gr-chain=*|--gr-resident=*|--gr-resident-[248]=*|--gr-busy=*|--gr-hybrid=*|--gr-long=*|--gr-range=*)
        spin=24
        vram=0
        case "$1" in
            --gr-series-fast=*) spin=80 ;;
            --gr-series-vram=*|--gr-chain=*|--gr-resident=*|--gr-resident-[248]=*|--gr-busy=*|--gr-hybrid=*|--gr-long=*|--gr-range=*) spin=80; vram=1 ;;
        esac
        series=${1#*=}
        if [[ $1 == --gr-range=* ]]; then
            gr_jobs=${series%%:*}
            [[ $series == *:* && $gr_jobs =~ ^[1-9][0-9]{0,3}$ ]] &&
                (( gr_jobs <= 4096 )) || die 'expected --gr-range=1..4096:HEX:HEX:...'
            series=${series#*:}
        fi
        [[ $series =~ ^[0-9a-f]+(:[0-9a-f]+)+$ ]] || die 'invalid GR series'
        IFS=: read -r -a programs <<< "$series"
        (( ${#programs[@]} <= 8 )) || die 'too many programs'
        for code in "${programs[@]}"; do
            (( ${#code} <= 4096 && ${#code} % 16 == 0 )) || die 'invalid program size'
        done
        step=53
        if [[ $1 == --gr-chain=* ]]; then step=54; fi
        if [[ $1 == --gr-resident=* ]]; then step=55; fi
        case "$1" in
            --gr-resident-2=*) step=56 ;;
            --gr-resident-4=*) step=57 ;;
            --gr-resident-8=*) step=58 ;;
            --gr-busy=*) step=59 ;;
            --gr-hybrid=*) step=60 ;;
            --gr-long=*|--gr-range=*) step=61 ;;
        esac ;;
    --gr-client=*)
        client_hex=${1#*=}
        [[ $client_hex =~ ^[0-9a-f]+$ ]] && (( ${#client_hex} <= 4096 && ${#client_hex} % 16 == 0 )) ||
            die 'invalid client instruction encoding'
        step=52 ;;
esac
if (( step )); then hardware=1; rom=1; shift; fi
if [[ ${1:-} == --hardware-rom ]]; then hardware=1; rom=1; shift; fi
if [[ ${1:-} == --hardware ]]; then hardware=1; shift; fi
if (( $# )); then
    case $1 in
        --boot-id) read_id=1 ;;
        --stage) read_id=1; stage=1 ;;
        --channels)
            [[ $# -ge 2 && $2 =~ ^([1-9]|[12][0-9]|3[0-2])$ ]] || die 'expected 1..32 channels'
            read_id=1
            stage=1
            channels=$2
            shift
            ;;
        *) die 'unknown mode' ;;
    esac
    shift
fi
if (( $# )); then
    [[ $# == 1 ]] || die 'expected at most one peer'
    peer=$1
    [[ $peer =~ $address_re && $peer != "$bdf" ]] || die 'expected a distinct peer PCI address'
    targets+=("$peer")
fi
cd "$(dirname "$0")/.."
ko=target/native/gcl_pci.ko
if (( hardware )); then
    (( stage )) || die 'hardware audit requires --stage or --channels'
    (( !step || channels )) || die 'Falcon tests require --channels'
    ko=target/native/hardware/gcl_pci.ko
fi
standalone() {
    local m
    for m in nvidia nvidia_modeset nvidia_drm nvidia_uvm nouveau gcl_direct; do
        [[ ! -e /sys/module/$m ]] || die "unexpected resident module: $m"
    done
    echo "GCL_INDEPENDENT phase=$1 nvidia=0 nouveau=0 gcl_direct=0 sha256=$hash"
}
pci=/sys/bus/pci/devices
nv=/sys/bus/pci/drivers/nvidia
modules=/sys/module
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
    [[ ! -e /sys/module/gcl_pci && $(modinfo -F name "$ko") == gcl_pci &&
       $(modinfo -F vermagic "$ko") == "$(uname -r) "* ]] || die 'module state'
    echo "$hash  $ko" | sha256sum --check --status - || die 'module changed'
    if (( stage )); then
        local params
        params=$(modinfo -F parm "$ko") || die 'cannot inspect stage parameter'
        if (( hardware )); then
            [[ $(modinfo -F description "$ko") == 'GPU Compute Lab native PCI hardware profile' ]] || die 'wrong profile'
            if grep -Eq '^(lab|stage_test|gsp_lab|boot_lab):' <<<"$params"; then die 'fixture parameters present'; fi
        fi
        grep -q '^stage:' <<<"$params" || die 'stage mode unavailable'
        if (( channels )); then
            grep -q '^stage_channels:' <<<"$params" || die 'channel staging unavailable'
        fi
    fi
    if [[ -n $peer ]]; then
        grep -q '^peer_bdf:' <<<"$(modinfo -F parm "$ko")" || die 'peer mode unavailable'
    fi
}
verify_module
stage_reads=0
verify_stage() {
    local addr=$1 file=$pci/$1/gcl_stage first again field key min=$((8 + rom * 262146))
    local -a words
    local -A values=()
    [[ -f $file ]] || die "stage report missing: $addr"
    first=$(cat "$file") || die "cannot read stage report: $addr"
    again=$(cat "$file") || die "cannot reread stage report: $addr"
    [[ -n $first && $first == "$again" ]] || die "unstable stage report: $addr"
    if (( rom )); then
        grep -Eq '^rom_checked=1 rom_config_writes=0 rom_images=[1-9][0-9]* fwsec_version=3 fwsec_imem=[1-9][0-9]* fwsec_dmem=[1-9][0-9]* frts_pages=256 fwsec_plans=2 fwsec_started=0$' <<<"$first" || die 'invalid FWSEC report'
        grep -Fxq 'sec2_copies=2 sec2_slots=0,0 sec2_revision=1 sec2_verified=1' <<<"$first" || die 'invalid SEC2 selection'
        grep -Eq '^fwsec_copies=2 fwsec_slot=[0-9]+ fwsec_revision=[0-9]+ fwsec_stride=[1-9][0-9]* fwsec_verified=1$' <<<"$first" || die 'invalid FWSEC copies'
    fi
    printf '%s\n' "$first"
    read -r -a words <<<"${first//$'\n'/ }"
    for field in "${words[@]}"; do
        case $field in
            bdf=*|source=*|pages=*|tables=*|payload=*|boot=*|libos=*|verified=*|rpc_drafts=*|\
            bus_master=*|published=*|started=*|compute=*|mmio_reads=*|mmio_writes=*|\
            host_put=*|host_rx=*|init_done=*|config_reply=*|sec2_headers=*|\
            prior_riscv=*|prior_wpr_lo_set=*|prior_wpr_hi_set=*|prior_frts=*|prior_sb=*|\
            channels=*|channel_pages=*|channel_verified=*|gpfifo_put=*|root_installed=*)
                key=${field%%=*}
                [[ ! ${values[$key]+present} ]] || die "duplicate stage field $key: $addr"
                values[$key]=${field#*=}
                ;;
        esac
    done
    [[ ${values[bdf]:-} == "$addr" && ${values[source]:-} == hardware && ${values[pages]:-} == 9495 &&
       ${values[tables]:-} == 21 && ${values[payload]:-} == 9288 &&
       ${values[boot]:-} == 7 && ${values[libos]:-} == 179 && ${values[mmio_writes]:-} == 0 &&
       ${values[verified]:-} == 1 && ${values[rpc_drafts]:-} == 2 &&
       ${values[bus_master]:-} == 0 && ${values[published]:-} == 0 &&
       ${values[started]:-} == 0 && ${values[compute]:-} == 0 &&
       ${values[host_put]:-} == 2 && ${values[host_rx]:-} == 0 &&
       ${values[init_done]:-} == 0 && ${values[config_reply]:-} == 0 && ${values[sec2_headers]:-} == 2 &&
       ${values[prior_riscv]:-} =~ ^[01]$ && ${values[prior_wpr_lo_set]:-} =~ ^[01]$ &&
       ${values[prior_wpr_hi_set]:-} =~ ^[01]$ && ${values[prior_frts]:-} =~ ^[0-9]+$ &&
       ${values[prior_sb]:-} =~ ^[0-9]+$ && ${values[mmio_reads]:-} =~ ^[0-9]+$ &&
       ( ${values[mmio_reads]} == "$min" || ${values[mmio_reads]} == "$((min+1))" ) ]] || die "invalid stage report: $addr"
    if (( channels )); then
        [[ ${values[channels]:-} == "$channels" && ${values[channel_pages]:-} == "$((11 * channels))" &&
           ${values[channel_verified]:-} == 1 && ${values[gpfifo_put]:-} == 0 &&
           ${values[root_installed]:-} == 0 ]] || die "invalid channel report: $addr"
    else
        for key in channels channel_pages channel_verified gpfifo_put root_installed; do
            [[ ! ${values[$key]+present} ]] || die "unexpected channel field $key: $addr"
        done
    fi
    # The per-device count already includes the single BOOT0 read.
    stage_reads=$((stage_reads + values[mmio_reads]))
}
verify_target() {
    local addr=$1 dev=$pci/$1
    [[ $(owner "$dev") == nvidia && $nv/$addr -ef $dev && $(<"$dev/vendor") == 0x10de &&
       $(<"$dev/boot_vga") == 0 && $(<"$dev/driver_override") == '(null)' ]] || die "not a secondary NVIDIA device: $addr"
    [[ -L $dev/iommu_group && -e $nv/bind && -e $nv/unbind ]] || die "missing PCI prerequisites: $addr"
}
declare -A bars=()
for addr in "${targets[@]}"; do
    verify_target "$addr"
    bars[$addr]=$(<"$pci/$addr/resource")
    [[ -n ${bars[$addr]} ]] || die "missing BAR snapshot: $addr"
done
[[ $(cat /sys/class/graphics/fb*/name) == astdrmfb ]] || die 'expected independent ASPEED framebuffer'
seat=$(loginctl show-seat seat0 -p Sessions --value)
[[ $seat =~ ^[a-zA-Z0-9]+$ && $(loginctl show-session "$seat" -p Class --value) == greeter ]] || die 'seat is not at the login screen'
active=$(systemctl is-active gdm.service)
[[ $active == active ]] || die 'GDM not active'
persist=no
if systemctl is-active --quiet nvidia-persistenced; then persist=yes; fi
neighbors=()
declare -A sampled=()
for gpu in "$nv"/????:??:??.?; do
    [[ -L $gpu ]] || die 'missing NVIDIA device'
    addr=${gpu##*/}
    [[ $addr == "$bdf" || $addr == "$peer" ]] || neighbors+=("$pci/$addr")
    sample=$(nvidia-smi --id="${gpu##*/}" --format=csv,noheader,nounits --query-gpu=display_active,utilization.gpu,utilization.encoder,utilization.decoder,encoder.stats.sessionCount,memory.used)
    [[ $sample =~ ^Disabled,\ 0,\ 0,\ 0,\ 0,\ ([0-9]+)$ && ${BASH_REMATCH[1]} -le 32 ]] || die "busy: $sample"
    jobs=$(nvidia-smi --id="${gpu##*/}" --format=csv,noheader,nounits --query-compute-apps=pid)
    [[ -z $jobs ]] || die 'compute clients active'
    sampled[$addr]=yes
done
for addr in "${targets[@]}"; do
    [[ ${sampled[$addr]:-no} == yes ]] || die "target not sampled: $addr"
done
if (( hardware )); then
    (( ${#neighbors[@]} == 0 )) || die 'all NVIDIA devices must be included in this standalone test'
    [[ -z $(modinfo -F depends "$ko") && ! -e /sys/module/nouveau && ! -e /sys/module/gcl_direct ]] ||
        die 'expected standalone module with no driver dependencies'
    modinfo nvidia >/dev/null || die 'NVIDIA module unavailable for restore'
fi
loaded=no
reset_saved=
need_flr=no
restore_base=no
removed=()
released=()
falcon_write_failed() {
    local dev=$pci/$bdf
    local expected="GCL_RECOVERED bdf=$bdf step=$step flr=1 wpr=0 bus_master=0 pending=0 riscv=0"
    # Accept only the complete, newline-terminated sysfs record for this
    # device and request. The module has reset it and released DMA already.
    if [[ $need_flr == yes && $attr == "$dev/gcl_falcon" && $(owner "$dev") == gcl_pci ]] &&
        cmp -s "$attr" <(printf '%s\n' "$expected") &&
        [[ $(owner "$dev") == gcl_pci ]]; then
        need_flr=no
        echo "$expected" >&2
    fi
    die 'Falcon request failed'
}
recovery_stop() {
    die "RECOVERY_FAILED pci=$bdf method=flr reason=$1 nvidia_and_gdm_restore=blocked"
}
recover_flr() {
    local dev=$pci/$bdf
    [[ ! -e $modules/gcl_pci ]] || recovery_stop module-still-loaded
    [[ $(owner "$dev") == none ]] || recovery_stop device-not-free
    [[ " $reset_saved " == " flr "* && $(<"$dev/reset_method") == "$reset_saved" ]] ||
        recovery_stop reset-method-unverified
    [[ -e $dev/reset && -w $dev/reset ]] || recovery_stop reset-unavailable
    # Never allow a bus reset as a fallback for a failed function reset.
    if [[ $reset_saved != flr ]]; then
        printf 'flr\n' > "$dev/reset_method" || recovery_stop select-flr
        [[ $(<"$dev/reset_method") == flr ]] || recovery_stop select-flr
    fi
    printf '1\n' > "$dev/reset" || recovery_stop reset-write
    [[ $(owner "$dev") == none && $(<"$dev/reset_method") == flr ]] ||
        recovery_stop reset-postcheck
    if [[ $reset_saved != flr ]]; then
        printf '%s\n' "$reset_saved" > "$dev/reset_method" || recovery_stop restore-methods
        [[ $(<"$dev/reset_method") == "$reset_saved" ]] || recovery_stop restore-methods
    fi
    echo "RECOVERY pci=$bdf method=flr"
}
restore() {
    local rc=$? m addr dev neighbor
    trap - EXIT
    trap '' INT TERM
    set +e
    if [[ $loaded == yes ]] && ! rmmod gcl_pci; then
        [[ $need_flr != yes ]] || recovery_stop module-unload
        rc=1
    fi
    if [[ $need_flr == yes ]]; then
        recover_flr
    elif [[ -n $reset_saved ]]; then
        dev=$pci/$bdf
        [[ $(<"$dev/reset_method") == "$reset_saved" ]] || rc=1
    fi
    if [[ $restore_base == yes && ! -d $modules/nvidia ]]; then
        modprobe nvidia || rc=1
        udevadm settle --timeout=10 || rc=1
    fi
    # A failed unbind can still have released the device. Only retry our
    # own attempted targets and never detach another driver's device.
    for addr in "${released[@]}"; do
        case $(owner "$pci/$addr") in
            none) printf '%s' "$addr" > "$nv/bind" || rc=1 ;;
            nvidia) ;;
            *) rc=1 ;;
        esac
    done
    for m in "${removed[@]}"; do modprobe "$m" || rc=1; done
    if [[ $persist == yes ]]; then systemctl start nvidia-persistenced || rc=1; fi
    systemctl start gdm.service || rc=1
    for neighbor in "${neighbors[@]}"; do [[ $(owner "$neighbor") == nvidia ]] || rc=1; done
    for addr in "${targets[@]}"; do
        dev=$pci/$addr
        [[ $(owner "$dev") == nvidia && ! -e $modules/gcl_pci &&
           $(<"$dev/resource") == "${bars[$addr]}" && ! -e $dev/gcl_info &&
           ! -e $dev/gcl_firmware && ! -e $dev/gcl_stage && ! -e $dev/gcl_falcon ]] || rc=1
    done
    for addr in "${targets[@]}"; do
        if (( step )); then
            [[ $(nvidia-smi --id="$addr" --query-gpu=gsp.mode.current --format=csv,noheader) == Enabled ]] || rc=1
        fi
        echo "RESTORE pci=$addr owner=$(owner "$pci/$addr") gdm=$(systemctl is-active gdm) rc=$rc"
    done
    exit "$rc"
}
trap restore EXIT
trap 'exit 130' INT TERM
for addr in "${targets[@]}"; do echo "BEGIN pci=$addr kernel=$(uname -r) other_devices=${#neighbors[@]}"; done
systemctl stop gdm.service
if [[ $persist == yes ]]; then systemctl stop nvidia-persistenced; fi
udevadm settle --timeout=10
for m in nvidia_drm nvidia_modeset nvidia_uvm; do
    [[ -d /sys/module/$m ]] || continue
    [[ $(</sys/module/"$m"/refcnt) == 0 ]] || die "$m still in use"
    modinfo "$m" >/dev/null
    rmmod "$m"
    removed=("$m" "${removed[@]}")
done
[[ $(</sys/module/nvidia/refcnt) == 0 ]] || die 'NVIDIA still in use'
verify_module
for addr in "${targets[@]}"; do verify_target "$addr"; done
for addr in "${targets[@]}"; do
    [[ $(owner "$pci/$addr") == nvidia && $(</sys/module/nvidia/refcnt) == 0 ]] || die "NVIDIA no longer available: $addr"
    released+=("$addr")
    printf '%s' "$addr" > "$nv/unbind"
    [[ $(owner "$pci/$addr") == none ]] || die "not released: $addr"
done
for addr in "${targets[@]}"; do [[ $(owner "$pci/$addr") == none ]] || die "target reclaimed: $addr"; done
if (( hardware )); then
    [[ $(</sys/module/nvidia/refcnt) == 0 ]] || die 'base module still busy'
    restore_base=yes
    rmmod nvidia
    standalone before
fi
# Defer trapped signals until a successful insertion has been registered.
interrupted=0
trap 'interrupted=1' INT TERM
module_args=(bdf="$bdf" boot_id="$read_id")
if (( stage )); then module_args+=(stage=1); fi
if (( rom )); then module_args+=(stage_rom=1); fi
if (( step )); then module_args+=(falcon_step="$step"); fi
if (( step >= 53 && step <= 61 )); then module_args+=(gr_series="$series" gr_spin_us="$spin" gr_vram="$vram"); fi
if (( gr_jobs )); then module_args+=(gr_jobs="$gr_jobs"); fi
if (( step == 52 )); then module_args+=(gr_client="$client_hex"); fi
if (( channels )); then module_args+=(stage_channels="$channels"); fi
if [[ -n $peer ]]; then module_args+=(peer_bdf="$peer"); fi
insmod "$ko" "${module_args[@]}"
loaded=yes
trap 'exit 130' INT TERM
(( ! interrupted )) || exit 130
if (( hardware )); then standalone bound; fi
for neighbor in "${neighbors[@]}"; do [[ $(owner "$neighbor") == nvidia ]] || die 'unselected device changed'; done
for addr in "${targets[@]}"; do
    dev=$pci/$addr
    [[ $(owner "$dev") == gcl_pci && ! -e $dev/gcl_test ]] || die "wrong profile: $addr"
    info=$(cat "$dev/gcl_info")
    echo "$info"
    [[ $info == *"bdf=$addr "* && $info == *' profile=2 '* && $info == *' compute=0' ]] || die 'PCI diagnostic failed'
    if (( read_id )); then
        [[ $info == "$(cat "$dev/gcl_info")" && -f $dev/gcl_firmware ]] || die 'no stable GA10x snapshot'
        grep -Eq '^boot0=0x[0-9a-f]{8} chipset=0x17[23467] revision=0x[0-9a-f]{2} match=ga10[23467] reads=1 writes=0 compute=0$' <<<"$info"
        if grep -Fq 'gcl_boot_id' /proc/iomem; then die 'BAR0 still held after read'; fi
    fi
    if (( stage )); then verify_stage "$addr"; fi
    if [[ -f $dev/gcl_firmware ]]; then
        fw=$(cat "$dev/gcl_firmware")
        echo "$fw"
        grep -Fxq 'reference_sha256_mask=0xf reference_match=1' <<<"$fw"
        grep -Eq '^mode=diagnostic start_authorized=0 .* owner_gcl=1 boot_display=secondary iommu_group=[0-9]+$' <<<"$fw"
        grep -Eq ' headers_mask=0xf blockers=0x7f80$' <<<"$fw"
        grep -Fxq 'headers_ok=1 authenticated=0 started=0 compute=0' <<<"$fw"
    fi
done
if [[ -n $peer ]]; then
    report=/sys/module/gcl_pci/parameters/report
    snapshot=$(cat "$report")
    again=$(cat "$report")
    [[ $snapshot == "$again" ]] || die 'unstable peer report'
    printf '%s\n' "$snapshot"
    mapfile -t lines <<<"$snapshot"
    expected_mmio=2
    if (( stage )); then
        (( stage_reads >= 16 + 524292*rom && stage_reads <= 18 + 524292*rom )) || die 'invalid total stage read count'
        expected_mmio=$stage_reads
    fi
    [[ ${#lines[@]} == 3 && ${lines[0]} == "mode=peer_owned bdf=$bdf peer_bdf=$peer binding_changed=1 mmio=$expected_mmio dma=0 compute=0" ]] || die 'invalid peer report'
    forward=0
    reverse=0
    for route in "${lines[@]:1}"; do
        [[ $route == *' transfer=NOT_RUN' && ${route% transfer=NOT_RUN} != *' transfer='* ]] || die 'unexpected transfer'
        case $route in
            "route requester=$bdf provider=$peer "*) forward=1 ;;
            "route requester=$peer provider=$bdf "*) reverse=1 ;;
            *) die 'unexpected peer route' ;;
        esac
    done
    (( forward && reverse )) || die 'missing peer direction'
fi
if (( step )); then
    attr=$pci/$bdf/gcl_falcon
    [[ -f $attr && $(owner "$pci/$bdf") == gcl_pci ]] || die 'no Falcon control'
    if [[ -n $peer && -e $pci/$peer/gcl_falcon ]]; then die 'unexpected peer control'; fi
    if (( step >= 3 )); then
        dev=$pci/$bdf
        [[ -w $dev/reset && -r $dev/reset_method ]] || die 'no function reset'
        reset_saved=$(<"$dev/reset_method")
        [[ " $reset_saved " == " flr "* ]] || die 'FLR is not the first reset method'
        need_flr=yes
    fi
    printf '%s' "$bdf" > "$attr" || falcon_write_failed
    outcome=$(cat "$attr") || die 'missing Falcon result'
    [[ $outcome == "$(cat "$attr")" && $outcome == "GCL_ENGINE bdf=$bdf step=$step "* &&
       $outcome == *" bus_master=0 pending=0 riscv=0 rc=0" ]] || die 'unstable or incomplete Falcon result'
    need_flr=no
    printf '%s\n' "$outcome"
fi
for addr in "${targets[@]}"; do
    echo "PASS bound pci=$addr owner=gcl_pci others_unchanged=${#neighbors[@]} compute=0"
done
if (( hardware )); then standalone verified; fi
