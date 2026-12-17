#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-only
# Collect both halves of a peer test as the unprivileged user. Only the
# transient bind service needs sudo. No service is installed on disk.
set -euo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.."
fail() { echo "STOP: $*" >&2; exit 1; }
mode=peer
if [[ ${1:-} == --bench ]]; then mode=bench; shift; fi
[[ $# == 3 && $EUID != 0 ]] || fail 'expected [--bench] BDF PEER SHA256, run as lab user after sudo -v'
a=$1 b=$2 digest=$3
re='^[0-9a-f]{4}:[0-9a-f]{2}:[01][0-9a-f]\.0$'
[[ $a =~ $re && $b =~ $re && $a != "$b" && $digest =~ ^[0-9a-f]{64}$ ]] || fail 'invalid pair or hash'
echo "$digest  target/direct/gcl_direct.ko" | sha256sum --check --status - || fail 'module changed'
sudo -n true
mkdir -p results
dir=$(mktemp -d "$PWD/results/direct-$mode.XXXXXXXX")
echo "Logs in $dir"

run() {
    local id=$1 from=$2 to=$3 cursor rc=0
    local name
    name="gcl-$(basename "$dir")-$id"
    cursor=$(journalctl -k -n0 --show-cursor --no-pager | sed -n 's/^-- cursor: //p')
    [[ -n $cursor ]] || fail 'cannot read kernel journal'
    echo "hash=$digest" >"$dir/$id.log"
    { sudo -n systemd-run --collect --unit="$name" --service-type=exec --wait --pipe \
        /bin/bash "$PWD/lab/bind-direct.sh" --idle-greeter "$from" "$digest" "$mode" "$to"; } >>"$dir/$id.log" 2>&1 || rc=$?
    journalctl -k --after-cursor="$cursor" -o short-monotonic --no-pager |
        grep -Ei 'GCL|nouveau|nvrm|iommu|amd-vi|Xid|AER:|Bug:|fault|Oops|WARNING:|Call Trace|segfault|RIP:|panic|watchdog|error|timeout' \
        >"$dir/$id.kernel.log" || fail "missing journal for $id"
    if (( rc )); then
        tail -n 15 "$dir/$id.log" >&2
        fail "test $id failed, stopping before any further unbind"
    fi
}
run forward "$a" "$b"
sleep 5
run reverse "$b" "$a"
if [[ $mode == bench ]]; then
    python3 lab/check-bench.py --self-test --csv "$dir/rates.csv" \
        "$dir/forward.log" "$dir/reverse.log" | tee "$dir/check.log"
    exit 0
fi
python3 lab/check-direct.py --sizes 1,3,4095,4096,4097,65536,131065,131072 \
    "$dir/forward.log" "$dir/reverse.log" | tee "$dir/check.log"
