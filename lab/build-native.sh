#!/usr/bin/env bash
# Standalone kernel path: no Cargo workspace, GPU SDK or GPU driver required.
# Never loads a module or changes device ownership.
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:-}" in
    --test-only) test_only=yes ;;
    "") test_only=no ;;
    *) echo 'Usage: bash lab/build-native.sh [--test-only]' >&2; exit 2 ;;
esac

tmp=$(mktemp -d /tmp/gcl-native.XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
mkdir "$tmp/kernel"
cp kernel/{Makefile,gcl_ffi.h} kernel/{bridge,stage,edu,virtio}.c kernel/*.rs kernel/{transform,interpreter}.sm86 "$tmp/kernel/"
python3 lab/check-native.py --self-test
rustc --edition=2024 -D warnings --test "$tmp/kernel/policy.rs" -o "$tmp/policy-tests"
if [[ -n ${GCL_GA10X_FW_DIR:-} ]]; then
    "$tmp/policy-tests" --include-ignored -q
else
    "$tmp/policy-tests" -q
fi
if [[ $test_only == yes ]]; then exit 0; fi

headers=${KDIR:-/lib/modules/$(uname -r)/build}
make -C "$headers" CC="${CC:-gcc-12}" M="$tmp/kernel" \
    GCL_RUSTC="${GCL_RUSTC:-rustc} --emit=dep-info=$tmp/kernel/policy.d" modules
ko=$tmp/kernel/gcl_pci.ko
python3 lab/check-native.py "$tmp/kernel"
readelf -Ws "$ko" >"$tmp/symbols"
for symbol in gcl_ga10x_wpr gcl_ga10x_radix gcl_gsp_init gcl_gsp_lab gcl_boot_lab gcl_gsp_exchange gcl_ga10x_link gcl_quota_pick; do
    awk -v want="$symbol" '$4=="FUNC" && $5=="GLOBAL" && $7!="UND" && $8==want {found=1} END {exit !found}' "$tmp/symbols"
done
readelf -rW "$ko" >"$tmp/relocations"
if grep -q GOTPCREL "$tmp/relocations"; then echo 'Unexpected GOT reference' >&2; exit 1; fi
readelf -p .modinfo "$ko" | grep -E 'depends=|vermagic=|license='
mkdir -p target/native
install -m644 "$ko" target/native/gcl_pci.ko
sha256sum target/native/gcl_pci.ko
