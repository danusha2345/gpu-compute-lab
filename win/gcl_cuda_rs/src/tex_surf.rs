//! Pure `#![no_std]` Texture / Surface / Array Descriptor Validation,
//! OpenGL-to-CUDA Format Mapping, and 2D/3D Copy Layout & Pitch Math.
//!
//! Migrates pure validation & layout arithmetic out of `win/gcl_kmdf/gcl_nvcuda.c`
//! with FFI exports (`gcl_cuda_rs_tex_*` / `gcl_cuda_rs_array_*`).

use core::mem::{align_of, size_of};

pub const CUDA_SUCCESS: i32 = 0;
pub const CUDA_ERROR_INVALID_VALUE: i32 = 1;
pub const CUDA_ERROR_NOT_SUPPORTED: i32 = 801;

// `CUarray_format` constants
pub const CU_AD_FORMAT_UNSIGNED_INT8: i32 = 0x01;
pub const CU_AD_FORMAT_UNSIGNED_INT16: i32 = 0x02;
pub const CU_AD_FORMAT_UNSIGNED_INT32: i32 = 0x03;
pub const CU_AD_FORMAT_SIGNED_INT8: i32 = 0x08;
pub const CU_AD_FORMAT_SIGNED_INT16: i32 = 0x09;
pub const CU_AD_FORMAT_SIGNED_INT32: i32 = 0x0A;
pub const CU_AD_FORMAT_HALF: i32 = 0x10;
pub const CU_AD_FORMAT_FLOAT: i32 = 0x20;

/// Validated 1D/2D/3D CUDA Array byte layout.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclRsArrayLayout3D {
    pub width: usize,
    pub height: usize,
    pub depth: usize,
    pub row_pitch: usize,
    pub slice_bytes: usize,
    pub total_bytes: usize,
    pub bpe: u32,
    pub channels: u32,
    pub format: u32,
    pub flags: u32,
}

/// Pure input for classifying a `CUDA_MEMCPY3D` into a graph aux node (`gcl_apply_memcpy3d_to_aux`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclRsMemcpy3dAuxIn {
    pub src_x_in_bytes: usize,
    pub src_y: usize,
    pub src_z: usize,
    pub src_pitch: usize,
    pub src_height: usize,
    pub src_base: u64,
    pub dst_x_in_bytes: usize,
    pub dst_y: usize,
    pub dst_z: usize,
    pub dst_pitch: usize,
    pub dst_height: usize,
    pub dst_base: u64,
    pub width_in_bytes: usize,
    pub height: usize,
    pub depth: usize,
    pub src_mem_type: i32, // resolved 1 (host) or 2 (device)
    pub dst_mem_type: i32, // resolved 1 (host) or 2 (device)
}

/// Pure output for `gcl_apply_memcpy3d_to_aux`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclRsMemcpy3dAuxOut {
    pub src_addr: u64,
    pub dst_addr: u64,
    pub len: usize,
    pub sp: u32,
    pub dp: u32,
    pub w: u32,
    pub h: u32,
    pub kind: u8,         // 1=D2D, 2=D2H, 3=H2D, 14=pitched 2D
    pub uc: u8,           // packed (st | (dt << 4)) for kind==14
    pub needs_h2d_snap: u8,
    pub _pad: u8,
}

/// Pure output for unpacking a graph aux node back to `CUDA_MEMCPY3D` (`gcl_fill_memcpy3d_from_aux`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclRsMemcpy3dUnpackOut {
    pub src_mem_type: i32,
    pub dst_mem_type: i32,
    pub src_addr: u64,
    pub dst_addr: u64,
    pub src_pitch: usize,
    pub dst_pitch: usize,
    pub width_in_bytes: usize,
    pub height: usize,
    pub depth: usize,
}

/// Pure output for `gcl_peer_rows` slice flattening & CE2D tiling.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclRsPeerRowsPlan {
    pub use_ce2d: u32,
    pub _pad: u32,
    pub lines: usize,
    pub depth: usize,
    pub sp: usize,
    pub dp: usize,
    pub tile_limit: usize,
}

const _: () = {
    assert!(size_of::<GclRsArrayLayout3D>() == 64);
    assert!(align_of::<GclRsArrayLayout3D>() == 8);
    assert!(size_of::<GclRsMemcpy3dAuxOut>() == 44 + 4);
    assert!(size_of::<GclRsPeerRowsPlan>() == 48);
};

/// Maps an OpenGL `internalFormat` enum to `(CUarray_format, num_channels)`.
///
/// Mirrors `gcl_gl_map_internal_format` in `win/gcl_kmdf/gcl_nvcuda.c` bit-for-bit.
pub const fn map_gl_internal_format(ifmt: i32) -> (i32, u32) {
    match ifmt as u32 {
        // ---- 8-bit unsigned normalized / uint8 ----
        4 | 3 | 0x1908 | 0x1907 | 0x8058 | 0x8051 | 0x8C43 | 0x8C42 | 0x8C41 | 0x8C40
        | 0x80E1 | 0x80E0 | 0x8D7C | 0x8D7D => (CU_AD_FORMAT_UNSIGNED_INT8, 4),
        2 | 0x822B | 0x8227 | 0x8238 | 0x190A | 0x8045 => (CU_AD_FORMAT_UNSIGNED_INT8, 2),
        1 | 0x8229 | 0x1903 | 0x8232 | 0x1909 | 0x8040 | 0x1906 | 0x803C | 0x8049 | 0x804B => {
            (CU_AD_FORMAT_UNSIGNED_INT8, 1)
        }

        // ---- 8-bit signed / snorm ----
        0x8D8E | 0x8D8F | 0x8F97 | 0x8F96 => (CU_AD_FORMAT_SIGNED_INT8, 4),
        0x8237 | 0x8F95 => (CU_AD_FORMAT_SIGNED_INT8, 2),
        0x8231 | 0x8F94 => (CU_AD_FORMAT_SIGNED_INT8, 1),

        // ---- 16-bit unsigned normalized / uint16 / packed 10-bit ----
        0x805B | 0x805A | 0x8054 | 0x8052 | 0x8059 | 0x906F | 0x8D76 | 0x8D77 => {
            (CU_AD_FORMAT_UNSIGNED_INT16, 4)
        }
        0x822C | 0x823A | 0x8048 => (CU_AD_FORMAT_UNSIGNED_INT16, 2),
        0x822A | 0x8234 | 0x8042 | 0x803E | 0x804D | 0x81A5 => (CU_AD_FORMAT_UNSIGNED_INT16, 1),

        // ---- 16-bit signed / snorm ----
        0x8D88 | 0x8D89 | 0x8F9B | 0x8F9A => (CU_AD_FORMAT_SIGNED_INT16, 4),
        0x8239 | 0x8F99 => (CU_AD_FORMAT_SIGNED_INT16, 2),
        0x8233 | 0x8F98 => (CU_AD_FORMAT_SIGNED_INT16, 1),

        // ---- 32-bit unsigned int ----
        0x8D70 | 0x8D71 => (CU_AD_FORMAT_UNSIGNED_INT32, 4),
        0x823C => (CU_AD_FORMAT_UNSIGNED_INT32, 2),
        0x8236 | 0x88F0 | 0x81A6 => (CU_AD_FORMAT_UNSIGNED_INT32, 1),

        // ---- 32-bit signed int ----
        0x8D82 | 0x8D83 => (CU_AD_FORMAT_SIGNED_INT32, 4),
        0x823B => (CU_AD_FORMAT_SIGNED_INT32, 2),
        0x8235 => (CU_AD_FORMAT_SIGNED_INT32, 1),

        // ---- 16-bit half float ----
        0x881A | 0x881B => (CU_AD_FORMAT_HALF, 4),
        0x822F => (CU_AD_FORMAT_HALF, 2),
        0x822D => (CU_AD_FORMAT_HALF, 1),

        // ---- 32-bit float ----
        0x8814 | 0x8815 => (CU_AD_FORMAT_FLOAT, 4),
        0x8230 => (CU_AD_FORMAT_FLOAT, 2),
        0x822E | 0x8CAC | 0x1902 => (CU_AD_FORMAT_FLOAT, 1),

        // Default to UNSIGNED_INT8 RGBA when GL texture is present
        _ => (CU_AD_FORMAT_UNSIGNED_INT8, 4),
    }
}

/// Returns bytes per channel (1, 2, or 4) for a valid `CUarray_format`, or `None`.
#[inline]
pub const fn array_format_bpe(fmt: u32) -> Option<u32> {
    match fmt {
        0x01 | 0x08 => Some(1),
        0x02 | 0x09 | 0x10 => Some(2),
        0x03 | 0x0A | 0x20 => Some(4),
        _ => None,
    }
}

/// Validates and computes full 1D/2D/3D CUDA array byte layout with overflow checks.
pub fn compute_array_layout_3d(
    width: usize,
    height: usize,
    depth: usize,
    fmt: u32,
    channels_raw: u32,
    flags: u32,
) -> Result<GclRsArrayLayout3D, i32> {
    let channels = if channels_raw != 0 { channels_raw } else { 1 };
    if width == 0 || !(channels == 1 || channels == 2 || channels == 4) || (flags & !0x7F) != 0 {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    let Some(bpe) = array_format_bpe(fmt) else {
        return Err(CUDA_ERROR_INVALID_VALUE);
    };
    let h = if height != 0 { height } else { 1 };
    let d = if depth != 0 { depth } else { 1 };
    let row_pitch = width
        .checked_mul(channels as usize)
        .and_then(|v| v.checked_mul(bpe as usize))
        .ok_or(CUDA_ERROR_INVALID_VALUE)?;
    let slice_bytes = row_pitch.checked_mul(h).ok_or(CUDA_ERROR_INVALID_VALUE)?;
    let total_bytes = slice_bytes.checked_mul(d).ok_or(CUDA_ERROR_INVALID_VALUE)?;
    Ok(GclRsArrayLayout3D {
        width,
        height: h,
        depth: d,
        row_pitch,
        slice_bytes,
        total_bytes,
        bpe,
        channels,
        format: fmt,
        flags,
    })
}

/// Resolves row pitch in bytes for a `CU_MEMORYTYPE_ARRAY` endpoint in `cuMemcpy2D_v2`.
/// If `explicit_pitch != 0`, keeps it; otherwise computes `arr_w * bpe * arr_chans`.
#[inline]
pub const fn resolve_copy2d_array_pitch(
    arr_w: usize,
    arr_fmt: i32,
    arr_chans: u32,
    explicit_pitch: usize,
) -> usize {
    if explicit_pitch != 0 {
        return explicit_pitch;
    }
    let bpe = match array_format_bpe(arr_fmt as u32) {
        Some(v) => v as usize,
        None => 1,
    };
    arr_w.saturating_mul(bpe).saturating_mul(arr_chans as usize)
}

/// Validates the header fields of a `cuMemcpy3DBatchAsync` operation entry.
#[inline]
pub const fn validate_batch3d_op_header(
    width: usize,
    height: usize,
    depth: usize,
    order: u32,
    flags: u32,
) -> i32 {
    if width == 0 || height == 0 || depth == 0 || order < 1 || order > 3 {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if flags != 0 {
        return CUDA_ERROR_NOT_SUPPORTED;
    }
    CUDA_SUCCESS
}

/// Validates one pointer operand of `cuMemcpy3DBatchAsync` (`gcl_batch_operand_check`).
#[allow(clippy::too_many_arguments)]
pub const fn validate_batch3d_operand(
    op_type: u32,
    ptr: u64,
    pitch_raw: usize,
    rows_raw: usize,
    width: usize,
    height: usize,
    depth: usize,
    has_buf: bool,
    buf_off: u64,
    buf_len: u64,
) -> Result<usize, i32> {
    if op_type != 1 {
        return Err(CUDA_ERROR_NOT_SUPPORTED);
    }
    let pitch = if pitch_raw != 0 { pitch_raw } else { width };
    let rows = if rows_raw != 0 { rows_raw } else { height };
    if ptr == 0 || width == 0 || height == 0 || depth == 0 || pitch < width || rows < height {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    let Some(plane) = pitch.checked_mul(rows) else {
        return Err(CUDA_ERROR_INVALID_VALUE);
    };
    if plane.checked_mul(depth).is_none() {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    let Some(z_rows) = (depth - 1).checked_mul(rows) else {
        return Err(CUDA_ERROR_INVALID_VALUE);
    };
    let Some(total_rows) = z_rows.checked_add(height - 1) else {
        return Err(CUDA_ERROR_INVALID_VALUE);
    };
    let Some(row_off) = total_rows.checked_mul(pitch) else {
        return Err(CUDA_ERROR_INVALID_VALUE);
    };
    let Some(span) = row_off.checked_add(width) else {
        return Err(CUDA_ERROR_INVALID_VALUE);
    };
    if ptr > u64::MAX - (span as u64) {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    if has_buf && (buf_off > buf_len || (span as u64) > buf_len - buf_off) {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    Ok(span)
}

/// Plans `gcl_apply_memcpy3d_to_aux` address offsets, kind classification, and H2D snapshot flag.
pub fn plan_memcpy3d_aux(inp: &GclRsMemcpy3dAuxIn) -> Result<GclRsMemcpy3dAuxOut, i32> {
    let h = if inp.height != 0 { inp.height } else { 1 };
    let d = if inp.depth != 0 { inp.depth } else { 1 };
    if d > 1 {
        return Err(CUDA_ERROR_NOT_SUPPORTED);
    }
    let st = inp.src_mem_type;
    let dt = inp.dst_mem_type;
    if (st != 1 && st != 2) || (dt != 1 && dt != 2) || (st == 1 && dt == 1) {
        return Err(CUDA_ERROR_NOT_SUPPORTED);
    }
    let sp = if inp.src_pitch != 0 {
        inp.src_pitch
    } else {
        inp.width_in_bytes
    };
    let sh = if inp.src_height != 0 {
        inp.src_height
    } else {
        h
    };
    let dp = if inp.dst_pitch != 0 {
        inp.dst_pitch
    } else {
        inp.width_in_bytes
    };
    let dh = if inp.dst_height != 0 {
        inp.dst_height
    } else {
        h
    };
    let s_row = inp.src_y.wrapping_add(inp.src_z.wrapping_mul(sh));
    let d_row = inp.dst_y.wrapping_add(inp.dst_z.wrapping_mul(dh));
    let src_addr = inp
        .src_base
        .wrapping_add((s_row.wrapping_mul(sp).wrapping_add(inp.src_x_in_bytes)) as u64);
    let dst_addr = inp
        .dst_base
        .wrapping_add((d_row.wrapping_mul(dp).wrapping_add(inp.dst_x_in_bytes)) as u64);
    let len = inp.width_in_bytes.wrapping_mul(h);

    let (kind, uc, needs_h2d_snap) =
        if h > 1 && (sp != inp.width_in_bytes || dp != inp.width_in_bytes) {
            let uc_val = ((st as u8) & 0xF) | (((dt as u8) & 0xF) << 4);
            let snap = u8::from(st == 1 && dt == 2 && src_addr != 0 && len > 0 && len <= (64 * 1024 * 1024));
            (14u8, uc_val, snap)
        } else if st == 2 && dt == 2 {
            (1u8, 0u8, 0u8)
        } else if st == 2 && dt == 1 {
            (2u8, 0u8, 0u8)
        } else {
            let snap = u8::from(src_addr != 0 && len > 0 && len <= (64 * 1024 * 1024));
            (3u8, 0u8, snap)
        };

    Ok(GclRsMemcpy3dAuxOut {
        src_addr,
        dst_addr,
        len,
        sp: sp as u32,
        dp: dp as u32,
        w: inp.width_in_bytes as u32,
        h: h as u32,
        kind,
        uc,
        needs_h2d_snap,
        _pad: 0,
    })
}

/// Unpacks a graph aux memcpy node back into `CUDA_MEMCPY3D` fields (`gcl_fill_memcpy3d_from_aux`).
#[allow(clippy::too_many_arguments)]
#[inline]
pub const fn unpack_memcpy3d_aux(
    kind: u8,
    uc: u8,
    src: u64,
    dst: u64,
    len: usize,
    sp: u32,
    dp: u32,
    w: u32,
    h: u32,
) -> GclRsMemcpy3dUnpackOut {
    if kind == 14 {
        GclRsMemcpy3dUnpackOut {
            src_mem_type: (uc & 0xF) as i32,
            dst_mem_type: ((uc >> 4) & 0xF) as i32,
            src_addr: src,
            dst_addr: dst,
            src_pitch: sp as usize,
            dst_pitch: dp as usize,
            width_in_bytes: w as usize,
            height: h as usize,
            depth: 1,
        }
    } else if kind == 1 || kind == 15 {
        GclRsMemcpy3dUnpackOut {
            src_mem_type: 2,
            dst_mem_type: 2,
            src_addr: src,
            dst_addr: dst,
            src_pitch: 0,
            dst_pitch: 0,
            width_in_bytes: len,
            height: 1,
            depth: 1,
        }
    } else if kind == 2 {
        GclRsMemcpy3dUnpackOut {
            src_mem_type: 2,
            dst_mem_type: 1,
            src_addr: src,
            dst_addr: dst,
            src_pitch: 0,
            dst_pitch: 0,
            width_in_bytes: len,
            height: 1,
            depth: 1,
        }
    } else if kind == 3 {
        GclRsMemcpy3dUnpackOut {
            src_mem_type: 1,
            dst_mem_type: 2,
            src_addr: src,
            dst_addr: dst,
            src_pitch: 0,
            dst_pitch: 0,
            width_in_bytes: len,
            height: 1,
            depth: 1,
        }
    } else {
        GclRsMemcpy3dUnpackOut {
            src_mem_type: 0,
            dst_mem_type: 0,
            src_addr: 0,
            dst_addr: 0,
            src_pitch: 0,
            dst_pitch: 0,
            width_in_bytes: len,
            height: 1,
            depth: 1,
        }
    }
}

/// Plans slice flattening and CE2D tile height limit for `gcl_peer_rows`.
#[allow(clippy::too_many_arguments)]
pub fn plan_peer_rows_flatten(
    mut lines: usize,
    mut depth: usize,
    mut sp: usize,
    mut dp: usize,
    ss: usize,
    ds: usize,
    bytes: usize,
    p2p_chunk: usize,
) -> GclRsPeerRowsPlan {
    if bytes == 0 || bytes > p2p_chunk / 2 || (lines == 1 && depth == 1) {
        return GclRsPeerRowsPlan {
            use_ce2d: 0,
            _pad: 0,
            lines,
            depth,
            sp,
            dp,
            tile_limit: 0,
        };
    }
    if lines == 1 {
        lines = depth;
        depth = 1;
        sp = ss;
        dp = ds;
    } else if sp.checked_mul(lines) == Some(ss) && dp.checked_mul(lines) == Some(ds) {
        if let Some(flat) = lines.checked_mul(depth) {
            lines = flat;
            depth = 1;
        }
    }
    if sp > i32::MAX as usize || dp > i32::MAX as usize {
        return GclRsPeerRowsPlan {
            use_ce2d: 0,
            _pad: 0,
            lines,
            depth,
            sp,
            dp,
            tile_limit: 0,
        };
    }
    let mut limit = p2p_chunk / bytes;
    if limit > 65535 {
        limit = 65535;
    }
    GclRsPeerRowsPlan {
        use_ce2d: u32::from(limit > 0),
        _pad: 0,
        lines,
        depth,
        sp,
        dp,
        tile_limit: limit,
    }
}

// =============================================================================
// C FFI exports (`gcl_cuda_rs_tex_*` / `gcl_cuda_rs_array_*`)
// =============================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_tex_map_gl_format(
    gl_ifmt: i32,
    out_fmt: *mut i32,
    out_chans: *mut u32,
) -> i32 {
    if out_fmt.is_null() || out_chans.is_null() {
        return 0;
    }
    let (fmt, chans) = map_gl_internal_format(gl_ifmt);
    unsafe {
        *out_fmt = fmt;
        *out_chans = chans;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_array_compute_layout(
    width: usize,
    height: usize,
    depth: usize,
    fmt: u32,
    channels_raw: u32,
    flags: u32,
    out_layout: *mut GclRsArrayLayout3D,
) -> i32 {
    if out_layout.is_null() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    match compute_array_layout_3d(width, height, depth, fmt, channels_raw, flags) {
        Ok(layout) => {
            unsafe { *out_layout = layout };
            CUDA_SUCCESS
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_array_resolve_pitch(
    arr_w: usize,
    arr_fmt: i32,
    arr_chans: u32,
    explicit_pitch: usize,
) -> usize {
    resolve_copy2d_array_pitch(arr_w, arr_fmt, arr_chans, explicit_pitch)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_tex_validate_batch3d_op_header(
    width: usize,
    height: usize,
    depth: usize,
    order: u32,
    flags: u32,
) -> i32 {
    validate_batch3d_op_header(width, height, depth, order, flags)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_tex_validate_batch3d_operand(
    op_type: u32,
    ptr: u64,
    pitch_raw: usize,
    rows_raw: usize,
    width: usize,
    height: usize,
    depth: usize,
    has_buf: i32,
    buf_off: u64,
    buf_len: u64,
    out_span: *mut usize,
) -> i32 {
    match validate_batch3d_operand(
        op_type,
        ptr,
        pitch_raw,
        rows_raw,
        width,
        height,
        depth,
        has_buf != 0,
        buf_off,
        buf_len,
    ) {
        Ok(span) => {
            if !out_span.is_null() {
                unsafe { *out_span = span };
            }
            CUDA_SUCCESS
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_tex_plan_memcpy3d_aux(
    inp: *const GclRsMemcpy3dAuxIn,
    out: *mut GclRsMemcpy3dAuxOut,
) -> i32 {
    if inp.is_null() || out.is_null() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    match plan_memcpy3d_aux(unsafe { &*inp }) {
        Ok(res) => {
            unsafe { *out = res };
            CUDA_SUCCESS
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_tex_unpack_memcpy3d_aux(
    kind: u8,
    uc: u8,
    src: u64,
    dst: u64,
    len: usize,
    sp: u32,
    dp: u32,
    w: u32,
    h: u32,
    out: *mut GclRsMemcpy3dUnpackOut,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe {
        *out = unpack_memcpy3d_aux(kind, uc, src, dst, len, sp, dp, w, h);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_tex_plan_peer_rows(
    lines: usize,
    depth: usize,
    sp: usize,
    dp: usize,
    ss: usize,
    ds: usize,
    bytes: usize,
    p2p_chunk: usize,
    out: *mut GclRsPeerRowsPlan,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe {
        *out = plan_peer_rows_flatten(lines, depth, sp, dp, ss, ds, bytes, p2p_chunk);
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    #[test]
    fn gl_internal_format_mapping_coverage() {
        // Unsigned 8-bit
        assert_eq!(map_gl_internal_format(0x8058), (CU_AD_FORMAT_UNSIGNED_INT8, 4)); // GL_RGBA8
        assert_eq!(map_gl_internal_format(0x822B), (CU_AD_FORMAT_UNSIGNED_INT8, 2)); // GL_RG8
        assert_eq!(map_gl_internal_format(0x8229), (CU_AD_FORMAT_UNSIGNED_INT8, 1)); // GL_R8
        // Signed 8-bit
        assert_eq!(map_gl_internal_format(0x8D8E), (CU_AD_FORMAT_SIGNED_INT8, 4)); // GL_RGBA8I
        assert_eq!(map_gl_internal_format(0x8F95), (CU_AD_FORMAT_SIGNED_INT8, 2)); // GL_RG8_SNORM
        assert_eq!(map_gl_internal_format(0x8231), (CU_AD_FORMAT_SIGNED_INT8, 1)); // GL_R8I
        // Unsigned 16-bit & packed 10-bit
        assert_eq!(map_gl_internal_format(0x8059), (CU_AD_FORMAT_UNSIGNED_INT16, 4)); // GL_RGB10_A2
        assert_eq!(map_gl_internal_format(0x822C), (CU_AD_FORMAT_UNSIGNED_INT16, 2)); // GL_RG16
        assert_eq!(map_gl_internal_format(0x81A5), (CU_AD_FORMAT_UNSIGNED_INT16, 1)); // GL_DEPTH_COMPONENT16
        // Signed 16-bit
        assert_eq!(map_gl_internal_format(0x8D88), (CU_AD_FORMAT_SIGNED_INT16, 4));
        assert_eq!(map_gl_internal_format(0x8239), (CU_AD_FORMAT_SIGNED_INT16, 2));
        assert_eq!(map_gl_internal_format(0x8F98), (CU_AD_FORMAT_SIGNED_INT16, 1));
        // 32-bit int
        assert_eq!(map_gl_internal_format(0x8D70), (CU_AD_FORMAT_UNSIGNED_INT32, 4));
        assert_eq!(map_gl_internal_format(0x88F0), (CU_AD_FORMAT_UNSIGNED_INT32, 1)); // GL_DEPTH24_STENCIL8
        assert_eq!(map_gl_internal_format(0x8D82), (CU_AD_FORMAT_SIGNED_INT32, 4));
        assert_eq!(map_gl_internal_format(0x8235), (CU_AD_FORMAT_SIGNED_INT32, 1));
        // Float16 & Float32
        assert_eq!(map_gl_internal_format(0x881A), (CU_AD_FORMAT_HALF, 4)); // GL_RGBA16F
        assert_eq!(map_gl_internal_format(0x822F), (CU_AD_FORMAT_HALF, 2)); // GL_RG16F
        assert_eq!(map_gl_internal_format(0x822D), (CU_AD_FORMAT_HALF, 1)); // GL_R16F
        assert_eq!(map_gl_internal_format(0x8814), (CU_AD_FORMAT_FLOAT, 4)); // GL_RGBA32F
        assert_eq!(map_gl_internal_format(0x8230), (CU_AD_FORMAT_FLOAT, 2)); // GL_RG32F
        assert_eq!(map_gl_internal_format(0x8CAC), (CU_AD_FORMAT_FLOAT, 1)); // GL_DEPTH_COMPONENT32F
        // Unknown defaults to RGBA8
        assert_eq!(map_gl_internal_format(0x9999), (CU_AD_FORMAT_UNSIGNED_INT8, 4));
    }

    #[test]
    fn array_layout_3d_and_pitch_math() {
        let l = compute_array_layout_3d(128, 64, 4, 0x20, 4, 0).unwrap();
        assert_eq!(l.bpe, 4);
        assert_eq!(l.row_pitch, 128 * 16);
        assert_eq!(l.slice_bytes, 128 * 16 * 64);
        assert_eq!(l.total_bytes, 128 * 16 * 64 * 4);

        // Zero height/depth/channels normalize to 1
        let l1 = compute_array_layout_3d(32, 0, 0, 0x10, 0, 0).unwrap();
        assert_eq!((l1.height, l1.depth, l1.channels), (1, 1, 1));
        assert_eq!(l1.total_bytes, 64);

        // Reject invalid dims/channels/format/flags/overflow
        assert_eq!(compute_array_layout_3d(0, 1, 1, 0x20, 1, 0), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(compute_array_layout_3d(16, 1, 1, 0x20, 3, 0), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(compute_array_layout_3d(16, 1, 1, 0x77, 1, 0), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(compute_array_layout_3d(16, 1, 1, 0x20, 1, 0x80), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(
            compute_array_layout_3d(usize::MAX, 2, 1, 0x20, 4, 0),
            Err(CUDA_ERROR_INVALID_VALUE)
        );

        // Pitch resolution for cuMemcpy2D_v2
        assert_eq!(resolve_copy2d_array_pitch(64, 0x20, 4, 0), 1024);
        assert_eq!(resolve_copy2d_array_pitch(64, 0x20, 4, 2048), 2048);
        assert_eq!(resolve_copy2d_array_pitch(64, 0x10, 2, 0), 256);
    }

    #[test]
    fn batch3d_validation_and_bounds() {
        assert_eq!(validate_batch3d_op_header(64, 32, 4, 1, 0), CUDA_SUCCESS);
        assert_eq!(validate_batch3d_op_header(0, 32, 4, 1, 0), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(validate_batch3d_op_header(64, 32, 4, 4, 0), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(validate_batch3d_op_header(64, 32, 4, 1, 1), CUDA_ERROR_NOT_SUPPORTED);

        // Valid pitched 3D volume inside buffer
        let span = validate_batch3d_operand(1, 0x10000, 128, 16, 64, 8, 3, true, 0, 16384).unwrap();
        // ((3-1)*16 + (8-1))*128 + 64 = 39*128 + 64 = 5056
        assert_eq!(span, 5056);

        // Buffer overflow rejected
        assert_eq!(
            validate_batch3d_operand(1, 0x10000, 128, 16, 64, 8, 3, true, 0, 5055),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        // Unsupported operand type
        assert_eq!(
            validate_batch3d_operand(2, 0x10000, 128, 16, 64, 8, 3, false, 0, 0),
            Err(CUDA_ERROR_NOT_SUPPORTED)
        );
        // Pitch < width rejected
        assert_eq!(
            validate_batch3d_operand(1, 0x10000, 32, 16, 64, 8, 1, false, 0, 0),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        // Pointer wraparound rejected
        assert_eq!(
            validate_batch3d_operand(1, u64::MAX - 10, 64, 1, 64, 1, 1, false, 0, 0),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
    }

    #[test]
    fn memcpy3d_aux_plan_and_unpack_roundtrip() {
        let inp = GclRsMemcpy3dAuxIn {
            src_x_in_bytes: 16,
            src_y: 2,
            src_z: 0,
            src_pitch: 256,
            src_height: 8,
            src_base: 0x10000,
            dst_x_in_bytes: 0,
            dst_y: 1,
            dst_z: 0,
            dst_pitch: 128,
            dst_height: 8,
            dst_base: 0x80_0000_0000,
            width_in_bytes: 64,
            height: 4,
            depth: 1,
            src_mem_type: 1,
            dst_mem_type: 2,
        };
        let out = plan_memcpy3d_aux(&inp).unwrap();
        assert_eq!(out.kind, 14);
        assert_eq!(out.uc, 0x21);
        assert_eq!(out.src_addr, 0x10000 + 2 * 256 + 16);
        assert_eq!(out.dst_addr, 0x80_0000_0000 + 128);
        assert_eq!(out.len, 256);
        assert_eq!(out.needs_h2d_snap, 1);

        let up = unpack_memcpy3d_aux(
            out.kind,
            out.uc,
            out.src_addr,
            out.dst_addr,
            out.len,
            out.sp,
            out.dp,
            out.w,
            out.h,
        );
        assert_eq!(up.src_mem_type, 1);
        assert_eq!(up.dst_mem_type, 2);
        assert_eq!(up.src_pitch, 256);
        assert_eq!(up.dst_pitch, 128);
        assert_eq!(up.width_in_bytes, 64);
        assert_eq!(up.height, 4);

        // Depth > 1 rejected
        let mut inp_d2 = inp;
        inp_d2.depth = 2;
        assert_eq!(plan_memcpy3d_aux(&inp_d2), Err(CUDA_ERROR_NOT_SUPPORTED));
        // H2H rejected
        let mut inp_h2h = inp;
        inp_h2h.dst_mem_type = 1;
        assert_eq!(plan_memcpy3d_aux(&inp_h2h), Err(CUDA_ERROR_NOT_SUPPORTED));
    }

    #[test]
    fn peer_rows_flatten_and_ffi_null_guards() {
        // Dense planes with contiguous slice strides flatten into 1 slice
        let p = plan_peer_rows_flatten(4, 3, 256, 512, 1024, 2048, 128, 4 * 1024 * 1024);
        assert_eq!(p.use_ce2d, 1);
        assert_eq!(p.lines, 12);
        assert_eq!(p.depth, 1);
        assert_eq!(p.tile_limit, (4 * 1024 * 1024) / 128);

        // Single-line slices flatten into depth rows with slice stride
        let p1 = plan_peer_rows_flatten(1, 8, 64, 64, 512, 1024, 64, 1024 * 1024);
        assert_eq!(p1.use_ce2d, 1);
        assert_eq!((p1.lines, p1.depth, p1.sp, p1.dp), (8, 1, 512, 1024));

        // 1x1 skipped
        let p_skip = plan_peer_rows_flatten(1, 1, 64, 64, 64, 64, 64, 1024 * 1024);
        assert_eq!(p_skip.use_ce2d, 0);

        // FFI null guards
        unsafe {
            assert_eq!(gcl_cuda_rs_tex_map_gl_format(0x8058, ptr::null_mut(), ptr::null_mut()), 0);
            assert_eq!(gcl_cuda_rs_array_compute_layout(16, 16, 1, 0x20, 4, 0, ptr::null_mut()), CUDA_ERROR_INVALID_VALUE);
            assert_eq!(gcl_cuda_rs_tex_plan_memcpy3d_aux(ptr::null(), ptr::null_mut()), CUDA_ERROR_INVALID_VALUE);
            assert_eq!(gcl_cuda_rs_tex_unpack_memcpy3d_aux(0, 0, 0, 0, 0, 0, 0, 0, 0, ptr::null_mut()), 0);
            assert_eq!(gcl_cuda_rs_tex_plan_peer_rows(1, 1, 0, 0, 0, 0, 0, 0, ptr::null_mut()), 0);
        }
    }
}
