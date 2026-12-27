//! Pure `no_std` NVIDIA bindless texture/surface descriptor (TIC/TSC) encoders.
//!
//! Mirrors `win/gcl_kmdf/gcl_nvcuda.c` lines 10780–10986 bit-for-bit.

/// Maps CUDA array format + channel count to hardware `(comp, data_type, elem_bytes)`.
pub const fn map_tex_format(fmt: u32, ch_raw: u32, norm_float: bool) -> (u32, u32, u32) {
    let ch = if ch_raw < 1 {
        1
    } else if ch_raw > 4 {
        4
    } else {
        ch_raw
    };
    match fmt {
        0x20 => {
            let (comp, eb) = if ch == 1 {
                (0x0F, 4)
            } else if ch == 2 {
                (0x04, 8)
            } else {
                (0x01, 16)
            };
            (comp, 7, eb)
        }
        0x10 => {
            let (comp, eb) = if ch == 1 {
                (0x1B, 2)
            } else if ch == 2 {
                (0x0C, 4)
            } else {
                (0x03, 8)
            };
            (comp, 7, eb)
        }
        0x03 | 0x0A => {
            let dt = if fmt == 0x03 { 4 } else { 3 };
            let (comp, eb) = if ch == 1 {
                (0x0F, 4)
            } else if ch == 2 {
                (0x04, 8)
            } else {
                (0x01, 16)
            };
            (comp, dt, eb)
        }
        0x02 | 0x09 => {
            let dt = if norm_float {
                if fmt == 0x02 { 2 } else { 1 }
            } else if fmt == 0x02 {
                4
            } else {
                3
            };
            let (comp, eb) = if ch == 1 {
                (0x1B, 2)
            } else if ch == 2 {
                (0x0C, 4)
            } else {
                (0x03, 8)
            };
            (comp, dt, eb)
        }
        _ => {
            let dt = if norm_float {
                if fmt == 0x01 { 2 } else { 1 }
            } else if fmt == 0x01 {
                4
            } else {
                3
            };
            let (comp, eb) = if ch == 1 {
                (0x1D, 1)
            } else if ch == 2 {
                (0x18, 2)
            } else {
                (0x08, 4)
            };
            (comp, dt, eb)
        }
    }
}

#[inline]
pub const fn map_addr_mode(m: u32) -> u32 {
    match m {
        1 => 2,
        2 => 1,
        3 => 3,
        _ => 0,
    }
}

/// Encodes an 8-word Texture Sampler Control (TSC) block.
pub const fn encode_tsc(
    addr_u: u32,
    addr_v: u32,
    addr_p: u32,
    filter_mode: u32,
    norm_coords: bool,
) -> [u32; 8] {
    let fhw = if filter_mode == 1 { 2 } else { 1 };
    let tsc0 = map_addr_mode(addr_u) | (map_addr_mode(addr_v) << 3) | (map_addr_mode(addr_p) << 6);
    let tsc1 = fhw | (fhw << 4) | (1 << 6) | (if !norm_coords { 1 << 25 } else { 0 });
    [tsc0, tsc1, 0, 0, 0, 0, 0, 0]
}

#[inline]
const fn tic_word0(comp: u32, dt: u32, ch: u32, is_surface: bool) -> u32 {
    if is_surface {
        return (comp & 0x7F)
            | (dt << 7)
            | (dt << 10)
            | (dt << 13)
            | (dt << 16)
            | (2 << 19)
            | (3 << 22)
            | (4 << 25)
            | (5 << 28);
    }
    let one_src = if dt == 7 || dt == 1 || dt == 2 { 7 } else { 6 };
    (comp & 0x7F)
        | (dt << 7)
        | (dt << 10)
        | (dt << 13)
        | (dt << 16)
        | (2 << 19)
        | ((if ch >= 2 { 3 } else { 0 }) << 22)
        | ((if ch >= 3 { 4 } else { 0 }) << 25)
        | ((if ch >= 4 { 5 } else { one_src }) << 28)
}

/// Encodes a 1D linear buffer TIC (`CU_RESOURCE_TYPE_LINEAR`).
pub const fn encode_tic_linear(
    dev_ptr: u64,
    fmt: u32,
    ch: u32,
    size_bytes: u64,
    norm_float: bool,
) -> [u32; 8] {
    let (comp, dt, eb) = map_tex_format(fmt, ch, norm_float);
    let elems = if eb != 0 { size_bytes / (eb as u64) } else { 0 };
    let w_m1 = if elems > 0 { (elems - 1) as u32 } else { 0 };
    [
        tic_word0(comp, dt, ch, false),
        dev_ptr as u32,
        ((dev_ptr >> 32) as u32) & 0xFFFF,
        (w_m1 >> 16) & 0xFFFF,
        (w_m1 & 0xFFFF) | (6 << 23),
        0,
        0,
        0,
    ]
}

/// Encodes a 2D/3D array TIC (`CU_RESOURCE_TYPE_ARRAY`) for textures or surfaces.
#[allow(clippy::too_many_arguments)]
pub const fn encode_tic_array(
    dptr: u64,
    w: u64,
    h: u64,
    d: u64,
    fmt: u32,
    ch: u32,
    norm_float: bool,
    norm_coords: bool,
    is_surface: bool,
) -> [u32; 8] {
    let (comp, dt, eb) = map_tex_format(fmt, ch, norm_float);
    let width = if w != 0 { w } else { 1 };
    let height = if h != 0 { h } else { 1 };
    let depth = if d != 0 { d } else { 1 };
    let pitch = width.saturating_mul(eb as u64);
    let tex_type = if depth > 1 { 2 } else { 7 };
    let tic5 = if is_surface {
        (height.saturating_sub(1) as u32) & 0xFFFF
    } else {
        ((height.saturating_sub(1) as u32) & 0xFFFF)
            | (((depth.saturating_sub(1) as u32) & 0x3FFF) << 16)
            | (if norm_coords { 1 << 31 } else { 0 })
    };
    [
        tic_word0(comp, dt, ch, is_surface),
        (dptr & 0xFFFF_FFE0) as u32,
        (((dptr >> 32) as u32) & 0xFFFF) | (2 << 21),
        ((pitch >> 5) as u32) & 0xFFFF,
        ((width.saturating_sub(1) as u32) & 0xFFFF) | (tex_type << 23) | (7 << 29),
        tic5,
        0,
        0,
    ]
}

/// Encodes a pitched 2D buffer TIC (`CU_RESOURCE_TYPE_PITCH2D`).
#[allow(clippy::too_many_arguments)]
pub const fn encode_tic_pitch2d(
    dev_ptr: u64,
    fmt: u32,
    ch: u32,
    width: u64,
    height: u64,
    pitch: u64,
    norm_float: bool,
    norm_coords: bool,
) -> [u32; 8] {
    let (comp, dt, _eb) = map_tex_format(fmt, ch, norm_float);
    [
        tic_word0(comp, dt, ch, false),
        (dev_ptr & 0xFFFF_FFE0) as u32,
        (((dev_ptr >> 32) as u32) & 0xFFFF) | (2 << 21),
        ((pitch >> 5) as u32) & 0xFFFF,
        ((if width > 0 { width - 1 } else { 0 } as u32) & 0xFFFF) | (7 << 23) | (7 << 29),
        ((if height > 0 { height - 1 } else { 0 } as u32) & 0xFFFF)
            | (if norm_coords { 1 << 31 } else { 0 }),
        0,
        0,
    ]
}

#[inline]
pub const fn pack_tex_handle(tic_idx: u32, tsc_idx: u32) -> u64 {
    ((tic_idx as u64) & 0xF_FFFF) | (((tsc_idx as u64) & 0xFFF) << 20)
}


use core::mem::{align_of, offset_of, size_of};

pub const TEX_CUDA_SUCCESS: i32 = 0;
pub const TEX_CUDA_ERROR_INVALID_VALUE: i32 = 1;

pub const CU_RESOURCE_TYPE_ARRAY: u32 = 0;
pub const CU_RESOURCE_TYPE_MIPMAPPED_ARRAY: u32 = 1;
pub const CU_RESOURCE_TYPE_LINEAR: u32 = 2;
pub const CU_RESOURCE_TYPE_PITCH2D: u32 = 3;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclRsResDesc {
    pub res_type: u32,
    pub format: u32,
    pub num_channels: u32,
    pub _pad: u32,
    pub dev_ptr_or_handle: u64,
    pub width_or_bytes: u64,
    pub height: u64,
    pub pitch_in_bytes: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclRsTexDesc {
    pub addr_u: u32,
    pub addr_v: u32,
    pub addr_p: u32,
    pub filter_mode: u32,
    pub flags: u32,
    pub read_as_int: u32,
    pub norm_coords: u32,
    pub max_anisotropy: u32,
}

const _: () = {
    assert!(size_of::<GclRsResDesc>() == 48);
    assert!(align_of::<GclRsResDesc>() == 8);
    assert!(offset_of!(GclRsResDesc, res_type) == 0);
    assert!(offset_of!(GclRsResDesc, dev_ptr_or_handle) == 16);
    assert!(size_of::<GclRsTexDesc>() == 32);
    assert!(align_of::<GclRsTexDesc>() == 4);
};

#[inline]
const fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline]
const fn rd_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        b[off], b[off + 1], b[off + 2], b[off + 3], b[off + 4], b[off + 5], b[off + 6], b[off + 7],
    ])
}

#[inline]
pub const fn cuda_array_format_bpe(fmt: u32) -> Option<u32> {
    match fmt {
        0x01 | 0x08 => Some(1),
        0x02 | 0x09 | 0x10 => Some(2),
        0x03 | 0x0A | 0x20 => Some(4),
        _ => None,
    }
}

/// Validates cuArrayCreate_v2 / cuArray3DCreate_v2 / cuMipmappedArrayCreate dimensions and format.
pub fn array_validate_dims(
    width: usize,
    height: usize,
    depth: usize,
    fmt: u32,
    channels: u32,
    flags: u32,
) -> Result<(usize, usize), i32> {
    if width == 0 {
        return Err(TEX_CUDA_ERROR_INVALID_VALUE);
    }
    if !(channels == 1 || channels == 2 || channels == 4) {
        return Err(TEX_CUDA_ERROR_INVALID_VALUE);
    }
    if (flags & !0x7F) != 0 {
        return Err(TEX_CUDA_ERROR_INVALID_VALUE);
    }
    let Some(bpe) = cuda_array_format_bpe(fmt) else {
        return Err(TEX_CUDA_ERROR_INVALID_VALUE);
    };
    let h = if height == 0 { 1 } else { height };
    let d = if depth == 0 { 1 } else { depth };
    let pitch = width
        .checked_mul(channels as usize)
        .and_then(|v| v.checked_mul(bpe as usize))
        .ok_or(TEX_CUDA_ERROR_INVALID_VALUE)?;
    let total = pitch
        .checked_mul(h)
        .and_then(|v| v.checked_mul(d))
        .ok_or(TEX_CUDA_ERROR_INVALID_VALUE)?;
    Ok((pitch, total))
}

/// Unpacks and validates a raw CUDA_RESOURCE_DESC buffer (>= 48 bytes).
pub fn unpack_res_desc(raw: &[u8]) -> Result<GclRsResDesc, i32> {
    if raw.len() < 48 {
        return Err(TEX_CUDA_ERROR_INVALID_VALUE);
    }
    let res_type = rd_u32(raw, 0);
    let dev_ptr_or_handle = rd_u64(raw, 8);
    match res_type {
        CU_RESOURCE_TYPE_ARRAY | CU_RESOURCE_TYPE_MIPMAPPED_ARRAY => {
            if dev_ptr_or_handle == 0 {
                return Err(TEX_CUDA_ERROR_INVALID_VALUE);
            }
            Ok(GclRsResDesc {
                res_type,
                format: 0,
                num_channels: 0,
                _pad: 0,
                dev_ptr_or_handle,
                width_or_bytes: 0,
                height: 0,
                pitch_in_bytes: 0,
            })
        }
        CU_RESOURCE_TYPE_LINEAR => {
            let format = rd_u32(raw, 16);
            let num_channels = rd_u32(raw, 20);
            let size_bytes = rd_u64(raw, 24);
            if dev_ptr_or_handle == 0
                || size_bytes == 0
                || cuda_array_format_bpe(format).is_none()
                || !(num_channels == 1 || num_channels == 2 || num_channels == 4)
            {
                return Err(TEX_CUDA_ERROR_INVALID_VALUE);
            }
            Ok(GclRsResDesc {
                res_type,
                format,
                num_channels,
                _pad: 0,
                dev_ptr_or_handle,
                width_or_bytes: size_bytes,
                height: 1,
                pitch_in_bytes: size_bytes,
            })
        }
        CU_RESOURCE_TYPE_PITCH2D => {
            let format = rd_u32(raw, 16);
            let num_channels = rd_u32(raw, 20);
            let width = rd_u64(raw, 24);
            let height = rd_u64(raw, 32);
            let pitch = rd_u64(raw, 40);
            let Some(bpe) = cuda_array_format_bpe(format) else {
                return Err(TEX_CUDA_ERROR_INVALID_VALUE);
            };
            if dev_ptr_or_handle == 0
                || width == 0
                || height == 0
                || !(num_channels == 1 || num_channels == 2 || num_channels == 4)
            {
                return Err(TEX_CUDA_ERROR_INVALID_VALUE);
            }
            let min_pitch = width
                .checked_mul(num_channels as u64)
                .and_then(|v| v.checked_mul(bpe as u64))
                .ok_or(TEX_CUDA_ERROR_INVALID_VALUE)?;
            if pitch < min_pitch {
                return Err(TEX_CUDA_ERROR_INVALID_VALUE);
            }
            Ok(GclRsResDesc {
                res_type,
                format,
                num_channels,
                _pad: 0,
                dev_ptr_or_handle,
                width_or_bytes: width,
                height,
                pitch_in_bytes: pitch,
            })
        }
        _ => Err(TEX_CUDA_ERROR_INVALID_VALUE),
    }
}

/// Unpacks and validates a raw CUDA_TEXTURE_DESC buffer (>= 24 bytes).
pub fn unpack_tex_desc(raw: &[u8]) -> Result<GclRsTexDesc, i32> {
    if raw.len() < 24 {
        return Err(TEX_CUDA_ERROR_INVALID_VALUE);
    }
    let addr_u = rd_u32(raw, 0);
    let addr_v = rd_u32(raw, 4);
    let addr_p = rd_u32(raw, 8);
    let filter_mode = rd_u32(raw, 12);
    let flags = rd_u32(raw, 16);
    let max_anisotropy = rd_u32(raw, 20);
    if addr_u > 3 || addr_v > 3 || addr_p > 3 || filter_mode > 1 {
        return Err(TEX_CUDA_ERROR_INVALID_VALUE);
    }
    Ok(GclRsTexDesc {
        addr_u,
        addr_v,
        addr_p,
        filter_mode,
        flags,
        read_as_int: u32::from((flags & 1) != 0),
        norm_coords: u32::from((flags & 2) != 0),
        max_anisotropy,
    })
}

/// Builds hardware (TIC[8], TSC[8]) descriptors from raw CUDA_RESOURCE_DESC and CUDA_TEXTURE_DESC.
pub fn build_tic_tsc(
    res_desc: &[u8],
    tex_desc: &[u8],
    dev_addr: u64,
) -> Result<([u32; 8], [u32; 8]), i32> {
    let rd = unpack_res_desc(res_desc)?;
    let td = unpack_tex_desc(tex_desc)?;
    let tsc = encode_tsc(td.addr_u, td.addr_v, td.addr_p, td.filter_mode, td.norm_coords != 0);
    let norm_float = td.read_as_int == 0;
    let addr = if dev_addr != 0 { dev_addr } else { rd.dev_ptr_or_handle };
    let tic = match rd.res_type {
        CU_RESOURCE_TYPE_LINEAR => {
            encode_tic_linear(addr, rd.format, rd.num_channels, rd.width_or_bytes, norm_float)
        }
        CU_RESOURCE_TYPE_PITCH2D => encode_tic_pitch2d(
            addr,
            rd.format,
            rd.num_channels,
            rd.width_or_bytes,
            rd.height,
            rd.pitch_in_bytes,
            norm_float,
            td.norm_coords != 0,
        ),
        CU_RESOURCE_TYPE_ARRAY | CU_RESOURCE_TYPE_MIPMAPPED_ARRAY => {
            if dev_addr == 0 {
                return Err(TEX_CUDA_ERROR_INVALID_VALUE);
            }
            encode_tic_array(
                dev_addr,
                1,
                1,
                1,
                0x20,
                1,
                norm_float,
                td.norm_coords != 0,
                false,
            )
        }
        _ => return Err(TEX_CUDA_ERROR_INVALID_VALUE),
    };
    Ok((tic, tsc))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tex_format_mapping() {
        assert_eq!(map_tex_format(0x20, 1, true), (0x0F, 7, 4));
        assert_eq!(map_tex_format(0x20, 2, true), (0x04, 7, 8));
        assert_eq!(map_tex_format(0x20, 4, true), (0x01, 7, 16));
        assert_eq!(map_tex_format(0x10, 1, false), (0x1B, 7, 2));
        assert_eq!(map_tex_format(0x03, 4, false), (0x01, 4, 16));
        assert_eq!(map_tex_format(0x02, 2, true), (0x0C, 2, 4));
        assert_eq!(map_tex_format(0x09, 2, false), (0x0C, 3, 4));
        assert_eq!(map_tex_format(0x01, 1, true), (0x1D, 2, 1));
        assert_eq!(map_tex_format(0x08, 4, false), (0x08, 3, 4));
    }

    #[test]
    fn tsc_and_tic_encodings() {
        let tsc = encode_tsc(1, 2, 3, 1, false);
        assert_eq!(tsc[0], 2 | (1 << 3) | (3 << 6));
        assert_eq!(tsc[1], 2 | (2 << 4) | (1 << 6) | (1 << 25));

        let lin = encode_tic_linear(0x80_4100_0000, 0x20, 1, 1024, true);
        assert_eq!(lin[1], 0x4100_0000);
        assert_eq!(lin[2], 0x80);
        assert_eq!(lin[4], 255 | (6 << 23));

        let arr3d = encode_tic_array(0x80_4200_0000, 16, 8, 4, 0x20, 4, true, true, false);
        assert_eq!((arr3d[4] >> 23) & 0x7, 2); // THREE_D
        assert_eq!(arr3d[5] & (1 << 31), 1 << 31);
        assert_eq!((arr3d[5] >> 16) & 0x3FFF, 3);

        let surf = encode_tic_array(0x80_4200_0000, 32, 16, 1, 0x20, 1, true, false, true);
        assert_eq!((surf[0] >> 28) & 0x7, 5);
        assert_eq!(surf[5], 15);

        let p2d = encode_tic_pitch2d(0x80_4300_0000, 0x01, 1, 64, 32, 128, true, true);
        assert_eq!(p2d[3], 4);
        assert_eq!(p2d[4] & 0xFFFF, 63);
        assert_eq!(p2d[5], 31 | (1 << 31));

        assert_eq!(pack_tex_handle(0x123, 0x45), 0x0450_0123);
    }

    #[test]
    fn array_dims_validation_and_desc_unpack() {
        assert_eq!(array_validate_dims(64, 32, 0, 0x20, 4, 0), Ok((64 * 16, 64 * 16 * 32)));
        assert_eq!(array_validate_dims(128, 0, 0, 0x10, 2, 1), Ok((128 * 4, 128 * 4)));
        assert_eq!(array_validate_dims(0, 32, 1, 0x20, 1, 0), Err(TEX_CUDA_ERROR_INVALID_VALUE));
        assert_eq!(array_validate_dims(32, 32, 1, 0x20, 3, 0), Err(TEX_CUDA_ERROR_INVALID_VALUE));
        assert_eq!(array_validate_dims(32, 32, 1, 0x99, 1, 0), Err(TEX_CUDA_ERROR_INVALID_VALUE));
        assert_eq!(
            array_validate_dims(usize::MAX, 2, 1, 0x20, 4, 0),
            Err(TEX_CUDA_ERROR_INVALID_VALUE)
        );

        let mut rd = [0u8; 80];
        rd[0..4].copy_from_slice(&CU_RESOURCE_TYPE_LINEAR.to_le_bytes());
        rd[8..16].copy_from_slice(&0x80_4100_0000u64.to_le_bytes());
        rd[16..20].copy_from_slice(&0x20u32.to_le_bytes());
        rd[20..24].copy_from_slice(&1u32.to_le_bytes());
        rd[24..32].copy_from_slice(&1024u64.to_le_bytes());

        let mut td = [0u8; 80];
        td[0..4].copy_from_slice(&1u32.to_le_bytes());
        td[4..8].copy_from_slice(&2u32.to_le_bytes());
        td[8..12].copy_from_slice(&3u32.to_le_bytes());
        td[12..16].copy_from_slice(&1u32.to_le_bytes());
        td[16..20].copy_from_slice(&0u32.to_le_bytes());

        let u_rd = unpack_res_desc(&rd).unwrap();
        assert_eq!(u_rd.res_type, CU_RESOURCE_TYPE_LINEAR);
        assert_eq!(u_rd.width_or_bytes, 1024);

        let u_td = unpack_tex_desc(&td).unwrap();
        assert_eq!(u_td.filter_mode, 1);
        assert_eq!(u_td.read_as_int, 0);

        let (tic, tsc) = build_tic_tsc(&rd, &td, 0).unwrap();
        assert_eq!(tic, encode_tic_linear(0x80_4100_0000, 0x20, 1, 1024, true));
        assert_eq!(tsc, encode_tsc(1, 2, 3, 1, false));

        // Invalid filter mode rejected
        td[12..16].copy_from_slice(&9u32.to_le_bytes());
        assert_eq!(unpack_tex_desc(&td), Err(TEX_CUDA_ERROR_INVALID_VALUE));

        // PITCH2D with pitch < row_bytes rejected
        let mut rd2 = [0u8; 80];
        rd2[0..4].copy_from_slice(&CU_RESOURCE_TYPE_PITCH2D.to_le_bytes());
        rd2[8..16].copy_from_slice(&0x80_4300_0000u64.to_le_bytes());
        rd2[16..20].copy_from_slice(&0x01u32.to_le_bytes());
        rd2[20..24].copy_from_slice(&4u32.to_le_bytes());
        rd2[24..32].copy_from_slice(&64u64.to_le_bytes());
        rd2[32..40].copy_from_slice(&32u64.to_le_bytes());
        rd2[40..48].copy_from_slice(&128u64.to_le_bytes()); // < 64*4=256
        assert_eq!(unpack_res_desc(&rd2), Err(TEX_CUDA_ERROR_INVALID_VALUE));
    }
}