#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
BUILD_DIR="${GCL_LIBNVCUVID_BUILD_DIR:-/tmp/gcl_libnvcuvid_build}"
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

echo "[2/2] Linking libnvcuvid.so.1..."
gcc -O2 -fPIC -shared -fvisibility=hidden \
    -Wall -Wextra -Wno-unused-parameter \
    "${CUBIN_FLAGS[@]}" \
    -I"$REPO_ROOT/win/gcl_kmdf" \
    "$SCRIPT_DIR/gcl_linux_nvcuvid.c" \
    "$STATICLIB" \
    -Wl,-soname,libnvcuvid.so.1 \
    -Wl,--exclude-libs,ALL \
    -Wl,--no-undefined \
    -ldl -lpthread -lm \
    -o "$BUILD_DIR/libnvcuvid.so.1"

ln -sf libnvcuvid.so.1 "$BUILD_DIR/libnvcuvid.so"
echo "Built: $BUILD_DIR/libnvcuvid.so.1 (symlink: $BUILD_DIR/libnvcuvid.so)"
nm -D --defined-only "$BUILD_DIR/libnvcuvid.so.1" | grep -c ' T cuvid' || true

if [[ -d "$(dirname "$OUT_DIR")" ]] && mkdir -p "$OUT_DIR" 2>/dev/null; then
    cp -f "$BUILD_DIR/libnvcuvid.so.1" "$OUT_DIR/libnvcuvid.so.1"
    ln -sf libnvcuvid.so.1 "$OUT_DIR/libnvcuvid.so"
    echo "Copied to: $OUT_DIR/libnvcuvid.so.1"
fi
