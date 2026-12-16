#!/usr/bin/env bash
# Optional userspace ABI cross-check. Pass the local Linux v6.14
# drivers/gpu/drm/nouveau/include directory. No downloads or kernel build.
set -euo pipefail
headers=$(realpath -- "${1:?pass the Nouveau v6.14 include directory}")
cd "$(dirname "$0")/.."
test "$(uname -m)" = x86_64
tmp=$(mktemp -d /tmp/gcl-abi.XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
"${CC:-cc}" -std=c11 -Wall -Werror -I"$headers" lab/r535-abi.c -o "$tmp/layout"
"$tmp/layout" >"$tmp/reference"
test "$(wc -c <"$tmp/reference")" = 2832
rustc --edition=2024 --test -D warnings kernel/policy.rs -o "$tmp/tests"
GCL_R535_REFERENCE="$tmp/reference" "$tmp/tests" --nocapture --exact \
    gsp::tests::startup_tests::startup_messages_match_reference_bytes | tee "$tmp/results"
grep -q 'R535_ABI_MATCH system=664 static=2168' "$tmp/results"
sha256sum "$tmp/reference" | cut -d ' ' -f1
