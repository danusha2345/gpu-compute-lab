#!/usr/bin/env bash
# Run as an ordinary user. Only load the recovery functions, never the PCI harness.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
source <(sed -n '/^die() {/p; /^owner() {$/,/^}$/p; /^recovery_stop() {$/,/^}$/p; /^recover_flr() {$/,/^}$/p; /^restore() {$/,/^}$/p' "$here/bind-test.sh")
declare -F die owner recovery_stop recover_flr restore >/dev/null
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

rmmod() { [[ $1 == gcl_pci && $scenario != unload ]]; }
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
