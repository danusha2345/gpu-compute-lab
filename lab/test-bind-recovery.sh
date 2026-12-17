#!/usr/bin/env bash
# Run as an ordinary user. Only load the recovery functions, never the PCI harness.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
source <(sed -n '/^die() {/p; /^owner() {$/,/^}$/p; /^falcon_write_failed() {$/,/^}$/p; /^recovery_stop() {$/,/^}$/p; /^recover_flr() {$/,/^}$/p; /^restore() {$/,/^}$/p' "$here/bind-test.sh")
declare -F die owner falcon_write_failed recovery_stop recover_flr restore >/dev/null
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
bdf=0000:01:00.0
targets=("$bdf")
released=("$bdf")
neighbors=()
removed=(nvidia_drm)
declare -A bars=(["$bdf"]=fixture)
step=49
loaded=yes
restore_base=yes
persist=yes

rmmod() {
    [[ $1 == gcl_pci && $scenario != unload ]] || return 1
    if [[ $scenario == proof-* ]]; then rm -f "$pci/$bdf/driver" "$pci/$bdf/gcl_falcon"; fi
}
modprobe() {
    echo "$*" >> "$calls"
    if [[ $1 == nvidia ]]; then ln -s "$nv" "$pci/$bdf/driver"; fi
}
udevadm() { echo "$*" >> "$calls"; }
systemctl() { echo "$*" >> "$calls"; echo active; }
nvidia-smi() { echo smi >> "$calls"; echo Enabled; }

check() {
    local scenario=$1 reason=$2 rc=0 start=17 base=$tmp/$1
    local pci=$base/devices nv=$base/nvidia modules=$base/module calls=$base/calls
    local dev=$pci/$bdf reset_saved=flr need_flr=yes
    mkdir -p "$dev" "$nv" "$modules"
    echo fixture > "$dev/resource"
    echo flr > "$dev/reset_method"
    : > "$dev/reset"
    case $scenario in
        normal) need_flr=no; start=0 ;;
        recovery) ;;
        fallback) reset_saved='flr bus'; echo "$reset_saved" > "$dev/reset_method" ;;
        unload) ;;
        resident) mkdir "$modules/gcl_pci" ;;
        owned) ln -s "$base/other" "$dev/driver" ;;
        missing) reset_saved= ;;
        drift) echo bus > "$dev/reset_method" ;;
        unavailable) rm "$dev/reset" ;;
        write) rm "$dev/reset"; mkdir "$dev/reset" ;;
        postcheck) ln -f "$dev/reset_method" "$dev/reset" ;;
    esac
    ( trap restore EXIT; exit "$start" ) > "$base/out" 2> "$base/err" || rc=$?
    if [[ $reason == ok ]]; then
        [[ $rc == "$start" && $(owner "$dev") == nvidia && $(<"$dev/reset_method") == "$reset_saved" ]]
        grep -Fxq "RESTORE pci=$bdf owner=nvidia gdm=active rc=$start" "$base/out"
        [[ $(<"$calls") == $'nvidia\nsettle --timeout=10\nnvidia_drm\nstart nvidia-persistenced\nstart gdm.service\nsmi\nis-active gdm' ]]
        if [[ $need_flr == yes ]]; then
            [[ $(<"$dev/reset") == 1 ]]
            grep -Fxq "RECOVERY pci=$bdf method=flr" "$base/out"
        else
            [[ ! -s $dev/reset && $(<"$base/out") != *RECOVERY* ]]
        fi
    else
        [[ $rc == 1 && ! -e $calls && ! -e $nv/bind && ! -s $base/out ]]
        grep -Fq "RECOVERY_FAILED pci=$bdf method=flr reason=$reason nvidia_and_gdm_restore=blocked" "$base/err"
    fi
    echo "PASS recovery $scenario"
}

check normal ok
check recovery ok
check fallback ok
check unload module-unload
check resident module-still-loaded
check owned device-not-free
check missing reset-method-unverified
check drift reset-method-unverified
check unavailable reset-unavailable
check write reset-write
check postcheck reset-postcheck

# Simulate a sysfs store returning an error after the driver has produced
# its result. A repeated FLR must be observable even if restore succeeds.
proof() {
    local scenario=proof-$1 rc=0 base=$tmp/proof-$1 step=61
    local pci=$base/devices nv=$base/nvidia modules=$base/module calls=$base/calls
    local dev=$pci/$bdf reset_saved='flr bus cxl_bus' need_flr=yes
    local attr=$dev/gcl_falcon owner_name=gcl_pci
    local record="GCL_RECOVERED bdf=$bdf step=61 flr=1 wpr=0 bus_master=0 pending=0 riscv=0"
    mkdir -p "$dev" "$nv" "$modules"
    echo fixture > "$dev/resource"
    echo "$reset_saved" > "$dev/reset_method"
    : > "$dev/reset"
    case $1 in
        valid) ;;
        absent) record= ;;
        owner) owner_name=other ;;
        peer) record=${record/$bdf/0000:21:00.0} ;;
        step) record=${record/step=61/step=60} ;;
        extra) record+=' rc=0' ;;
        duplicate) record+=$'\n'"$record" ;;
        newline) record+=$'\n' ;;
        flr) record=${record/flr=1/flr=0} ;;
        *) record=${record/$1=0/$1=1} ;;
    esac
    ln -s "$base/$owner_name" "$dev/driver"
    (
        trap restore EXIT
        printf() {
            if [[ $1 == '%s' && $2 == "$bdf" ]]; then
                builtin printf '%s\n' "$record"
                return 1
            fi
            if [[ $1 == 'flr\n' ]]; then echo selected >> "$base/writes"; fi
            builtin printf "$@"
        }
        source <(sed -n '/^    printf .* || falcon_write_failed$/p' "$here/bind-test.sh")
    ) > "$base/out" 2> "$base/err" || rc=$?
    [[ $rc == 1 && $(owner "$dev") == nvidia && $(<"$dev/reset_method") == "$reset_saved" ]]
    grep -Fxq 'STOP: Falcon request failed' "$base/err"
    grep -Fxq "RESTORE pci=$bdf owner=nvidia gdm=active rc=1" "$base/out"
    if [[ $1 == valid ]]; then
        [[ ! -s $dev/reset && ! -e $base/writes ]]
        grep -Fxq "$record" "$base/err"
    else
        [[ $(<"$dev/reset") == 1 && -s $base/writes ]]
        grep -Fxq "RECOVERY pci=$bdf method=flr" "$base/out"
    fi
    echo "PASS recovery $scenario"
}
for kind in valid absent owner peer step extra duplicate newline flr wpr bus_master pending riscv; do
    proof "$kind"
done

# Parse the actual ranges without evaluating root checks or touching PCI.
parse_range() {
    local expected=$1
    set -- --idle-greeter "$bdf" "$(printf '%064d' 0)" "--gr-range=$2" --channels 32
    source <(sed -n '/^bdf=\$2$/,/^cd /{ /^cd /!p; }' "$here/bind-test.sh")
    source <(sed -n '/^module_args=(/,/^insmod /{ /^insmod /!p; }' "$here/bind-test.sh")
    [[ $step == 61 && $gr_jobs == "$expected" && $series == "$codes" && $vram == 1 && $spin == 80 &&
       " ${module_args[*]} " == *" gr_jobs=$expected "* ]]
}
codes=0000000000000000:1111111111111111
for n in 1 512 1031 4096; do (parse_range "$n" "$n:$codes"); done
for n in '' 0 01 -1 4097 10000 '1+1'; do
    if (parse_range "$n" "$n:$codes") 2>/dev/null; then exit 1; fi
done
echo 'PASS GR range parsing'
