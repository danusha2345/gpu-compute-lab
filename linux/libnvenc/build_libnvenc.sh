#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
BUILD_DIR="${GCL_LIBNVENC_BUILD_DIR:-/tmp/gcl_libnvenc_build}"
OUT_DIR="${GCL_LINUX_OUT_DIR:-/mnt/epyc4tb/Temp/linux_build}"
RUST_TARGET="${GCL_RUST_TARGET:-x86_64-unknown-linux-gnu}"
mkdir -p "$BUILD_DIR"

echo "[1/2] Building libgcl_video_rs.a (no_std Rust staticlib, PIC, panic=abort)..."
cargo rustc \
    --manifest-path "$REPO_ROOT/win/gcl_video_rs/Cargo.toml" \
    --release \
    --target "$RUST_TARGET" \
    --target-dir "$BUILD_DIR/rs_target" \
    --lib --crate-type=staticlib \
    -- -C panic=abort -C relocation-model=pic

STATICLIB="$BUILD_DIR/rs_target/$RUST_TARGET/release/libgcl_video_rs.a"

CUBIN_FLAGS=()
if [[ -f "$REPO_ROOT/win/gcl_kmdf/gcl_video_cubin.h" ]]; then
    CUBIN_FLAGS+=(-DGCL_HAVE_VIDEO_CUBIN)
fi

echo "[2/2] Linking libnvidia-encode.so.1..."
gcc -O2 -fPIC -shared -fvisibility=hidden \
    -Wall -Wextra -Wno-unused-parameter \
    "${CUBIN_FLAGS[@]}" \
    -I"$REPO_ROOT/win/gcl_kmdf" \
    "$SCRIPT_DIR/gcl_linux_nvenc.c" \
    "$STATICLIB" \
    -Wl,-soname,libnvidia-encode.so.1 \
    -Wl,--exclude-libs,ALL \
    -Wl,--no-undefined \
    -ldl -lpthread -lm \
    -o "$BUILD_DIR/libnvidia-encode.so.1"

ln -sf libnvidia-encode.so.1 "$BUILD_DIR/libnvidia-encode.so"
echo "Built: $BUILD_DIR/libnvidia-encode.so.1 (symlink: $BUILD_DIR/libnvidia-encode.so)"
nm -D --defined-only "$BUILD_DIR/libnvidia-encode.so.1" | grep -c ' T NvEncodeAPI' || true

if [[ -d "$(dirname "$OUT_DIR")" ]] && mkdir -p "$OUT_DIR" 2>/dev/null; then
    cp -f "$BUILD_DIR/libnvidia-encode.so.1" "$OUT_DIR/libnvidia-encode.so.1"
    ln -sf libnvidia-encode.so.1 "$OUT_DIR/libnvidia-encode.so"
    echo "Copied to: $OUT_DIR/libnvidia-encode.so.1"
fi
