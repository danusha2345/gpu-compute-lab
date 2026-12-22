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
}
