#!/usr/bin/env bash
# Standalone kernel path: no Cargo workspace, GPU SDK or GPU driver required.
# Never loads a module or changes device ownership.
set -euo pipefail
cd "$(dirname "$0")/.."
out=target/native
make_args=()
audit_args=()
case "$#:${1:-}" in
    1:--test-only) test_only=yes ;;
    0:) test_only=no ;;
    1:--hardware)
        test_only=no
        out+=/hardware
        make_args+=(GCL_HARDWARE=1)
        audit_args+=(--hardware)
        ;;
    *) echo 'Usage: bash lab/build-native.sh [--test-only | --hardware]' >&2; exit 2 ;;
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
make -C "$headers" CC="${CC:-gcc-12}" M="$tmp/kernel" "${make_args[@]}" \
    GCL_RUSTC="${GCL_RUSTC:-rustc} --emit=dep-info=$tmp/kernel/policy.d" modules
ko=$tmp/kernel/gcl_pci.ko
python3 lab/check-native.py "${audit_args[@]}" "$tmp/kernel"
readelf -rW "$ko" >"$tmp/relocations"
if grep -q GOTPCREL "$tmp/relocations"; then echo 'Unexpected GOT reference' >&2; exit 1; fi
readelf -p .modinfo "$ko" | grep -E 'depends=|vermagic=|license='
mkdir -p "$out"
install -m644 "$ko" "$out/gcl_pci.ko"
sha256sum "$out/gcl_pci.ko"
