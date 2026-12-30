#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BUILD_DIR="${GCL_LIBCUDA_BUILD_DIR:-/tmp/gcl_libcuda_build}"
mkdir -p "$BUILD_DIR/zstd_obj"

echo "[1/3] Building libgcl_cuda_rs.a (Rust staticlib, PIC, panic=abort)..."
cargo rustc \
    --manifest-path "$REPO_ROOT/win/gcl_cuda_rs/Cargo.toml" \
    --release \
    --target-dir "$BUILD_DIR/rs_target" \
    --lib --crate-type=staticlib \
    -- -C panic=abort -C relocation-model=pic

echo "[2/3] Building libzstd_dec.a (vendored zstd decompressor, PIC)..."
ZDIR="$REPO_ROOT/win/gcl_kmdf/zstd_dec"
for f in \
    common/debug.c \
    common/entropy_common.c \
    common/error_private.c \
    common/fse_decompress.c \
    common/xxhash.c \
    common/zstd_common.c \
    decompress/huf_decompress.c \
    decompress/zstd_ddict.c \
    decompress/zstd_decompress.c \
    decompress/zstd_decompress_block.c; do
    base="$(basename "$f" .c)"
    gcc -O2 -fPIC -DZSTD_DISABLE_ASM=1 \
        -I"$ZDIR" -I"$ZDIR/common" \
        -c "$ZDIR/$f" -o "$BUILD_DIR/zstd_obj/${base}.o"
done
ar rcs "$BUILD_DIR/libzstd_dec.a" "$BUILD_DIR/zstd_obj"/*.o

echo "[3/3] Linking libcuda.so.1..."
gcc -O2 -shared -fPIC -fvisibility=hidden \
    -Wno-unknown-pragmas -Wno-format \
    -I"$REPO_ROOT/linux/libcuda/win_shim" \
    -I"$REPO_ROOT/linux/libcuda" \
    -I"$REPO_ROOT/win/gcl_kmdf" \
    -I"$REPO_ROOT/win/gcl_kmdf/zstd_dec" \
    "$REPO_ROOT/linux/libcuda/gcl_libcuda_linux.c" \
    "$BUILD_DIR/libzstd_dec.a" \
    "$BUILD_DIR/rs_target/release/libgcl_cuda_rs.a" \
    -Wl,-soname,libcuda.so.1 \
    -Wl,--exclude-libs,ALL \
    -Wl,--no-undefined \
    -lpthread -ldl -lm \
    -o "$BUILD_DIR/libcuda.so.1"

ln -sf libcuda.so.1 "$BUILD_DIR/libcuda.so"
echo "Built: $BUILD_DIR/libcuda.so.1 (symlink: $BUILD_DIR/libcuda.so)"

OUT_DIR="${GCL_LINUX_OUT_DIR:-/mnt/epyc4tb/Temp/linux_build}"
if [[ -d "$(dirname "$OUT_DIR")" ]] && mkdir -p "$OUT_DIR" 2>/dev/null; then
    cp -f "$BUILD_DIR/libcuda.so.1" "$OUT_DIR/libcuda.so.1"
    ln -sf libcuda.so.1 "$OUT_DIR/libcuda.so"
    echo "Copied to: $OUT_DIR/libcuda.so.1"
fi
