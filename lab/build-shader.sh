#!/usr/bin/env bash
# Debian bookworm glslang-tools 12.0.0-2, spirv-tools 2023.1-2.
# Supply tools via PATH. --check compares bytes without rewriting resources.
set -euo pipefail
cd "$(dirname "$0")/.."
case "$*" in
    ""|--check) ;;
    *) echo "Usage: $0 [--check]" >&2; exit 2 ;;
esac
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
shaders=(src/vulkan/step examples/shaders/{portable,pow,pearl,cfx,resident_range,compact_hits,full_pow,mixed_blur,compact_pow})
for base in "${shaders[@]}"; do
    spv="$tmp/${base##*/}.spv"
    glslangValidator -V --target-env vulkan1.1 -o "$spv" "$base.comp"
    spirv-val --target-env vulkan1.1 "$spv"
done
for base in "${shaders[@]}"; do
    spv="$tmp/${base##*/}.spv"
    if [[ ${1:-} == --check ]]; then
        cmp "$spv" "$base.spv"
    elif ! cmp -s "$spv" "$base.spv"; then
        cp "$spv" "$base.spv"
    fi
    sha256sum "$base.spv"
done
