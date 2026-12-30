#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
BUILD_DIR="${GCL_LIBNVML_BUILD_DIR:-/tmp/gcl_libnvml_build}"
OUT_DIR="${GCL_LINUX_OUT_DIR:-/mnt/epyc4tb/Temp/linux_build}"
mkdir -p "$BUILD_DIR"

echo "=== 1. Build libgcl_nvml_rs.a ==="
RUSTFLAGS="-C panic=abort -C relocation-model=pic" cargo build --release \
    --manifest-path "$REPO_ROOT/win/gcl_nvml_rs/Cargo.toml" \
    --target-dir "$BUILD_DIR/rs_target"

echo "=== 2. Compile & link libnvidia-ml.so.1 ==="
gcc -O2 -fPIC -shared -fvisibility=hidden \
    -Wno-unused-function -Wno-unused-variable -Wno-pragmas -Wno-unknown-pragmas \
    -Wno-pointer-sign -Wno-format -Wno-incompatible-pointer-types \
    -I"$REPO_ROOT/linux/libnvml/win_shim" \
    -I"$REPO_ROOT/linux/libcuda/win_shim" \
    -I"$REPO_ROOT/linux/libcuda" \
    -I"$REPO_ROOT/win/gcl_kmdf" \
    "$REPO_ROOT/linux/libnvml/gcl_libnvml_linux.c" \
    "$BUILD_DIR/rs_target/release/libgcl_nvml_rs.a" \
    -Wl,-soname,libnvidia-ml.so.1 \
    -Wl,--exclude-libs,ALL \
    -Wl,--no-undefined \
    -lpthread -ldl -lm \
    -o "$BUILD_DIR/libnvidia-ml.so.1"

ln -sf libnvidia-ml.so.1 "$BUILD_DIR/libnvidia-ml.so"
echo "Built: $BUILD_DIR/libnvidia-ml.so.1 (symlink: $BUILD_DIR/libnvidia-ml.so)"
nm -D --defined-only "$BUILD_DIR/libnvidia-ml.so.1" | grep -c ' T nvml' || true

if [[ -d "$(dirname "$OUT_DIR")" ]] && mkdir -p "$OUT_DIR" 2>/dev/null; then
    cp -f "$BUILD_DIR/libnvidia-ml.so.1" "$OUT_DIR/libnvidia-ml.so.1"
    ln -sf libnvidia-ml.so.1 "$OUT_DIR/libnvidia-ml.so"
    echo "Copied to: $OUT_DIR/libnvidia-ml.so.1"
fi
