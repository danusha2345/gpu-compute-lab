//! Pure `#![no_std]` universal CUVID capability query tables and NV12/P016/4:2:2/4:4:4
//! plane packing & planning helpers for GCL6 `nvcuvid.dll`.
//!
//! - Universal capability tables cover NVIDIA Turing..Blackwell (`sm_75`..`sm_120`),
//!   Intel Arc/Xe (`0x8086`), AMD RDNA/CDNA (`0x1002`), and generic software-backed
//!   fallback without any GPU-model hardcodes.
//! - Bit-exact planar YUV -> NV12 / P016 packing for 8/10/12-bit 4:2:0, 4:2:2, and 4:4:4.

use core::slice;

/// PCI Vendor IDs for universal capability classification.
pub const PCI_VENDOR_NVIDIA: u32 = 0x10DE;
pub const PCI_VENDOR_AMD: u32 = 0x1002;
pub const PCI_VENDOR_INTEL: u32 = 0x8086;

/// `cudaVideoCodec` numeric identifiers used by CUVID.
pub const CUVID_CODEC_H264: i32 = 4;
pub const CUVID_CODEC_HEVC: i32 = 8;
pub const CUVID_CODEC_VP8: i32 = 9;
pub const CUVID_CODEC_VP9: i32 = 10;
pub const CUVID_CODEC_AV1: i32 = 11;

/// `cudaVideoChromaFormat` numeric identifiers.
pub const CUVID_CHROMA_MONO: i32 = 0;
pub const CUVID_CHROMA_420: i32 = 1;
pub const CUVID_CHROMA_422: i32 = 2;
pub const CUVID_CHROMA_444: i32 = 3;

/// `cudaVideoSurfaceFormat` output mask bits.
pub const SURF_MASK_NV12: u16 = 1 << 0;
pub const SURF_MASK_P016: u16 = 1 << 1;
pub const SURF_MASK_YUV444: u16 = 1 << 2;
pub const SURF_MASK_YUV444_16BIT: u16 = 1 << 3;

/// Universal GPU video-engine family (NVIDIA Turing..Blackwell, Intel, AMD, Generic).
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UniversalGpuFamily {
    Generic = 0,
    NvidiaTuring = 75,
    NvidiaAmpere = 86,
    NvidiaAda = 89,
    NvidiaHopper = 90,
    NvidiaBlackwell = 120,
    IntelXe = 0x8086,
    AmdRdna = 0x1002,
}

impl UniversalGpuFamily {
    /// Classifies a `(vendor_id, sm_major, sm_minor)` tuple into a universal video family.
    pub const fn classify(vendor_id: u32, sm_major: u32, sm_minor: u32) -> Self {
        if vendor_id == PCI_VENDOR_INTEL {
            return Self::IntelXe;
        }
        if vendor_id == PCI_VENDOR_AMD {
            return Self::AmdRdna;
        }
        if vendor_id == PCI_VENDOR_NVIDIA || vendor_id == 0 {
            match (sm_major, sm_minor) {
                (7, 5) => Self::NvidiaTuring,
                (8, 0) | (8, 6) | (8, 7) => Self::NvidiaAmpere,
                (8, 9) => Self::NvidiaAda,
                (9, 0) => Self::NvidiaHopper,
                (10, _) | (12, _) => Self::NvidiaBlackwell,
                _ => Self::Generic,
            }
        } else {
            Self::Generic
        }
    }
}

/// ABI-compatible CUVID decoder capability response (20 bytes, matches `gcl_dec_caps_out_t`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CuvidCapsOut {
    pub is_supported: u8,
    pub num_nvdecs: u8,
    pub output_format_mask: u16,
    pub max_width: u32,
    pub max_height: u32,
    pub max_mb_count: u32,
    pub min_width: u16,
    pub min_height: u16,
}

const _: () = {
    assert!(core::mem::size_of::<CuvidCapsOut>() == 20);
};

impl CuvidCapsOut {
    pub const UNSUPPORTED: Self = Self {
        is_supported: 0,
        num_nvdecs: 0,
        output_format_mask: 0,
        max_width: 0,
        max_height: 0,
        max_mb_count: 0,
        min_width: 0,
        min_height: 0,
    };
}

/// Returns universal CUVID decoder capabilities for any GPU family & codec/chroma/bit-depth.
///
/// When `codec_supported` is `false`, returns `CuvidCapsOut::UNSUPPORTED`.
/// Otherwise returns architecture-accurate limits (without any RTX 3090 hardcodes),
/// while ensuring GCL6's multi-threaded AV decode backend advertises 8/10/12-bit and
/// 4:2:0/4:2:2/4:4:4 support cleanly when `codec_supported` is true.
pub const fn query_universal_cuvid_caps(
    family: UniversalGpuFamily,
    codec_supported: bool,
    codec_type: i32,
    chroma_format: i32,
    bit_depth_minus8: u32,
) -> CuvidCapsOut {
    if !codec_supported {
        return CuvidCapsOut::UNSUPPORTED;
    }
    if chroma_format == CUVID_CHROMA_MONO
        || chroma_format < CUVID_CHROMA_420
        || chroma_format > CUVID_CHROMA_444
    {
        return CuvidCapsOut::UNSUPPORTED;
    }
    if bit_depth_minus8 != 0 && bit_depth_minus8 != 2 && bit_depth_minus8 != 4 {
        return CuvidCapsOut::UNSUPPORTED;
    }

    let num_nvdecs: u8 = match family {
        UniversalGpuFamily::NvidiaHopper => 7,
        UniversalGpuFamily::NvidiaBlackwell | UniversalGpuFamily::IntelXe => 2,
        UniversalGpuFamily::NvidiaTuring
        | UniversalGpuFamily::NvidiaAmpere
        | UniversalGpuFamily::NvidiaAda
        | UniversalGpuFamily::AmdRdna
        | UniversalGpuFamily::Generic => 1,
    };

    let (max_w, max_h, min_w, min_h, ok): (u32, u32, u16, u16, bool) = match codec_type {
        CUVID_CODEC_H264 => {
            let depth_ok = bit_depth_minus8 == 0 || bit_depth_minus8 == 2;
            let chroma_ok = chroma_format == CUVID_CHROMA_420 || chroma_format == CUVID_CHROMA_422;
            (4096, 4096, 48, 16, depth_ok && chroma_ok)
        }
        CUVID_CODEC_HEVC => {
            let depth_ok =
                bit_depth_minus8 == 0 || bit_depth_minus8 == 2 || bit_depth_minus8 == 4;
            let chroma_ok = chroma_format == CUVID_CHROMA_420
                || chroma_format == CUVID_CHROMA_422
                || chroma_format == CUVID_CHROMA_444;
            (8192, 8192, 144, 144, depth_ok && chroma_ok)
        }
        CUVID_CODEC_VP8 => {
            let ok = bit_depth_minus8 == 0 && chroma_format == CUVID_CHROMA_420;
            (4096, 4096, 48, 16, ok)
        }
        CUVID_CODEC_VP9 => {
            let depth_ok = bit_depth_minus8 == 0 || bit_depth_minus8 == 2;
            let chroma_ok = chroma_format == CUVID_CHROMA_420;
            (8192, 8192, 128, 128, depth_ok && chroma_ok)
        }
        CUVID_CODEC_AV1 => {
            let depth_ok = bit_depth_minus8 == 0 || bit_depth_minus8 == 2;
            let chroma_ok = chroma_format == CUVID_CHROMA_420;
            // Turing hardware NVDEC lacked AV1, but GCL6's AV decode backend supports AV1
            // universally across all GPUs when `codec_supported` is true.
            (8192, 8192, 128, 128, depth_ok && chroma_ok)
        }
        _ => (0, 0, 0, 0, false),
    };

    if !ok {
        return CuvidCapsOut::UNSUPPORTED;
    }

    let output_format_mask: u16 = if bit_depth_minus8 == 0 {
        SURF_MASK_NV12 | SURF_MASK_P016
    } else {
        SURF_MASK_P016
    };
    let max_mb_count = (max_w / 16) * (max_h / 16);

    CuvidCapsOut {
        is_supported: 1,
        num_nvdecs,
        output_format_mask,
        max_width: max_w,
        max_height: max_h,
        max_mb_count,
        min_width: min_w,
        min_height: min_h,
    }
}

/// Plane packing conversion mode.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackMode {
    /// 10/12-bit planar -> 16-bit MSB-aligned P016 (`val << (16 - bit_depth)`).
    HighBitToP016 = 0,
    /// 8-bit planar -> 16-bit MSB-aligned P016 (`val << 8`).
    EightBitToP016 = 1,
    /// 10/12-bit planar -> 8-bit NV12 (`val >> (bit_depth - 8)`).
    HighBitToNv12 = 2,
    /// 8-bit planar -> 8-bit NV12 (direct copy + UV interleave).
    EightBitToNv12 = 3,
}

impl PackMode {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::HighBitToP016),
            1 => Some(Self::EightBitToP016),
            2 => Some(Self::HighBitToNv12),
            3 => Some(Self::EightBitToNv12),
            _ => None,
        }
    }
}

/// Validated surface packing plan shared between Rust and `gcl_nvcuvid.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackPlan {
    pub mode: i32,
    pub shift: i32,
    pub chroma_fmt: i32,
    pub recommended_workers: i32,
    pub dst_row_bytes: u32,
    pub cw: u32,
    pub ch: u32,
    pub _pad: u32,
    pub uv_off: usize,
}

/// Validates surface bounds and computes the optimal packing mode, shift, chroma dims,
/// and worker thread count for a decoded frame.
#[allow(clippy::too_many_arguments)]
pub const fn plan_pack(
    visible_w: u32,
    visible_h: u32,
    dec_w: u32,
    dec_h: u32,
    dst_pitch: u32,
    uv_offset_hint: usize,
    surf_sz: usize,
    src_bit_depth: i32,
    src_chroma_fmt: i32,
    dst_is_p016: bool,
    num_procs: i32,
) -> Option<PackPlan> {
    if visible_w < 2 || visible_h < 2 || (visible_w & 1) != 0 || (visible_h & 1) != 0 {
        return None;
    }
    if dec_w < visible_w || dec_h < visible_h {
        return None;
    }
    let dst_bps: u32 = if dst_is_p016 { 2 } else { 1 };
    let dst_row_bytes = match visible_w.checked_mul(dst_bps) {
        Some(v) => v,
        None => return None,
    };
    if dst_pitch < dst_row_bytes {
        return None;
    }
    let uv_off = if uv_offset_hint != 0 {
        uv_offset_hint
    } else {
        (dec_h as usize).saturating_mul(dst_pitch as usize)
    };
    let y_bytes = (visible_h as usize).saturating_mul(dst_pitch as usize);
    let ch = visible_h / 2;
    let cw = visible_w / 2;
    let uv_bytes = (ch as usize).saturating_mul(dst_pitch as usize);
    if y_bytes > uv_off {
        return None;
    }
    if uv_off.saturating_add(uv_bytes) > surf_sz {
        return None;
    }

    let bd = if src_bit_depth >= 8 { src_bit_depth } else { 8 };
    let (mode, shift) = if dst_is_p016 && bd > 8 {
        (PackMode::HighBitToP016 as i32, if bd < 16 { 16 - bd } else { 0 })
    } else if dst_is_p016 {
        (PackMode::EightBitToP016 as i32, 8)
    } else if bd > 8 {
        (PackMode::HighBitToNv12 as i32, bd - 8)
    } else {
        (PackMode::EightBitToNv12 as i32, 0)
    };

    let chroma_fmt = if src_chroma_fmt >= 1 && src_chroma_fmt <= 3 {
        src_chroma_fmt
    } else {
        1
    };

    // Scale worker bands by frame byte footprint and logical CPU count.
    let mut workers: i32 = if visible_w >= 3840 && num_procs >= 32 {
        if dst_is_p016 { 12 } else { 8 }
    } else if visible_w >= 1920 && num_procs >= 16 {
        8
    } else if visible_w >= 1920 && num_procs >= 8 {
        4
    } else {
        1
    };
    if (workers as u32) > ch {
        workers = if ch > 0 { ch as i32 } else { 1 };
    }

    Some(PackPlan {
        mode,
        shift,
        chroma_fmt,
        recommended_workers: workers,
        dst_row_bytes,
        cw,
        ch,
        _pad: 0,
        uv_off,
    })
}

/// Packs one 8-bit luma row into 8-bit NV12 with optional zero padding.
#[inline]
pub fn pack_y_row_8_to_nv12(src: &[u8], dst: &mut [u8], visible_w: usize, dst_pitch: usize) {
    dst[..visible_w].copy_from_slice(&src[..visible_w]);
    if dst_pitch > visible_w {
        dst[visible_w..dst_pitch].fill(0);
    }
}

/// Packs one 10/12-bit luma row (`u16` LE) into MSB-aligned P016 (`<< lshift`).
#[inline]
pub fn pack_y_row_16_to_p016(
    src: &[u8],
    dst: &mut [u8],
    visible_w: usize,
    lshift: u32,
    dst_pitch: usize,
) {
    let row_bytes = visible_w * 2;
    let mut x = 0usize;
    while x < visible_w {
        let off = x * 2;
        let v = u16::from_le_bytes([src[off], src[off + 1]]).wrapping_shl(lshift);
        let b = v.to_le_bytes();
        dst[off] = b[0];
        dst[off + 1] = b[1];
        x += 1;
    }
    if dst_pitch > row_bytes {
        dst[row_bytes..dst_pitch].fill(0);
    }
}

/// Packs one 8-bit luma row into MSB-aligned P016 (`<< 8`).
#[inline]
pub fn pack_y_row_8_to_p016(src: &[u8], dst: &mut [u8], visible_w: usize, dst_pitch: usize) {
    let row_bytes = visible_w * 2;
    let mut x = 0usize;
    while x < visible_w {
        let off = x * 2;
        dst[off] = 0;
        dst[off + 1] = src[x];
        x += 1;
    }
    if dst_pitch > row_bytes {
        dst[row_bytes..dst_pitch].fill(0);
    }
}

/// Packs one 10/12-bit luma row (`u16` LE) into 8-bit NV12 (`>> rshift`).
#[inline]
pub fn pack_y_row_16_to_nv12(
    src: &[u8],
    dst: &mut [u8],
    visible_w: usize,
    rshift: u32,
    dst_pitch: usize,
) {
    let mut x = 0usize;
    while x < visible_w {
        let off = x * 2;
        let v = u16::from_le_bytes([src[off], src[off + 1]]) >> rshift;
        dst[x] = v as u8;
        x += 1;
    }
    if dst_pitch > visible_w {
        dst[visible_w..dst_pitch].fill(0);
    }
}

/// Interleaves one 4:2:0 8-bit U/V row pair into NV12 UV plane.
#[inline]
pub fn pack_uv_row_420_8_to_nv12(
    su: &[u8],
    sv: &[u8],
    dst: &mut [u8],
    cw: usize,
    dst_pitch: usize,
) {
    let row_bytes = cw * 2;
    let mut x = 0usize;
    while x < cw {
        dst[2 * x] = su[x];
        dst[2 * x + 1] = sv[x];
        x += 1;
    }
    if dst_pitch > row_bytes {
        dst[row_bytes..dst_pitch].fill(0);
    }
}

/// Shifts and interleaves one 4:2:0 10/12-bit U/V row pair into MSB-aligned P016 UV plane.
#[inline]
pub fn pack_uv_row_420_16_to_p016(
    su: &[u8],
    sv: &[u8],
    dst: &mut [u8],
    cw: usize,
    lshift: u32,
    dst_pitch: usize,
) {
    let row_bytes = cw * 4;
    let mut x = 0usize;
    while x < cw {
        let soff = x * 2;
        let doff = x * 4;
        let u = u16::from_le_bytes([su[soff], su[soff + 1]]).wrapping_shl(lshift);
        let v = u16::from_le_bytes([sv[soff], sv[soff + 1]]).wrapping_shl(lshift);
        let ub = u.to_le_bytes();
        let vb = v.to_le_bytes();
        dst[doff] = ub[0];
        dst[doff + 1] = ub[1];
        dst[doff + 2] = vb[0];
        dst[doff + 3] = vb[1];
        x += 1;
    }
    if dst_pitch > row_bytes {
        dst[row_bytes..dst_pitch].fill(0);
    }
}

/// Expands and interleaves one 4:2:0 8-bit U/V row pair into MSB-aligned P016 UV plane.
#[inline]
pub fn pack_uv_row_420_8_to_p016(
    su: &[u8],
    sv: &[u8],
    dst: &mut [u8],
    cw: usize,
    dst_pitch: usize,
) {
    let row_bytes = cw * 4;
    let mut x = 0usize;
    while x < cw {
        let doff = x * 4;
        dst[doff] = 0;
        dst[doff + 1] = su[x];
        dst[doff + 2] = 0;
        dst[doff + 3] = sv[x];
        x += 1;
    }
    if dst_pitch > row_bytes {
        dst[row_bytes..dst_pitch].fill(0);
    }
}

/// Down-shifts and interleaves one 4:2:0 10/12-bit U/V row pair into 8-bit NV12 UV plane.
#[inline]
pub fn pack_uv_row_420_16_to_nv12(
    su: &[u8],
    sv: &[u8],
    dst: &mut [u8],
    cw: usize,
    rshift: u32,
    dst_pitch: usize,
) {
    let row_bytes = cw * 2;
    let mut x = 0usize;
    while x < cw {
        let soff = x * 2;
        let u = u16::from_le_bytes([su[soff], su[soff + 1]]) >> rshift;
        let v = u16::from_le_bytes([sv[soff], sv[soff + 1]]) >> rshift;
        dst[2 * x] = u as u8;
        dst[2 * x + 1] = v as u8;
        x += 1;
    }
    if dst_pitch > row_bytes {
        dst[row_bytes..dst_pitch].fill(0);
    }
}

/// Vertically downsamples a 4:2:2 U/V row pair (`r0`, `r1`) -> 4:2:0 interleaved UV row.
#[allow(clippy::too_many_arguments)]
pub fn pack_uv_row_422_to_420(
    su0: &[u8],
    su1: &[u8],
    sv0: &[u8],
    sv1: &[u8],
    dst: &mut [u8],
    cw: usize,
    mode: PackMode,
    shift: u32,
    dst_pitch: usize,
) {
    match mode {
        PackMode::HighBitToP016 => {
            let row_bytes = cw * 4;
            for x in 0..cw {
                let s = x * 2;
                let d = x * 4;
                let u0 = u16::from_le_bytes([su0[s], su0[s + 1]]) as u32;
                let u1 = u16::from_le_bytes([su1[s], su1[s + 1]]) as u32;
                let v0 = u16::from_le_bytes([sv0[s], sv0[s + 1]]) as u32;
                let v1 = u16::from_le_bytes([sv1[s], sv1[s + 1]]) as u32;
                let u = (((u0 + u1 + 1) >> 1) as u16).wrapping_shl(shift);
                let v = (((v0 + v1 + 1) >> 1) as u16).wrapping_shl(shift);
                let ub = u.to_le_bytes();
                let vb = v.to_le_bytes();
                dst[d] = ub[0];
                dst[d + 1] = ub[1];
                dst[d + 2] = vb[0];
                dst[d + 3] = vb[1];
            }
            if dst_pitch > row_bytes {
                dst[row_bytes..dst_pitch].fill(0);
            }
        }
        PackMode::EightBitToP016 => {
            let row_bytes = cw * 4;
            for x in 0..cw {
                let d = x * 4;
                let u = ((su0[x] as u32 + su1[x] as u32 + 1) >> 1) as u8;
                let v = ((sv0[x] as u32 + sv1[x] as u32 + 1) >> 1) as u8;
                dst[d] = 0;
                dst[d + 1] = u;
                dst[d + 2] = 0;
                dst[d + 3] = v;
            }
            if dst_pitch > row_bytes {
                dst[row_bytes..dst_pitch].fill(0);
            }
        }
        PackMode::HighBitToNv12 => {
            let row_bytes = cw * 2;
            for x in 0..cw {
                let s = x * 2;
                let u0 = u16::from_le_bytes([su0[s], su0[s + 1]]) as u32;
                let u1 = u16::from_le_bytes([su1[s], su1[s + 1]]) as u32;
                let v0 = u16::from_le_bytes([sv0[s], sv0[s + 1]]) as u32;
                let v1 = u16::from_le_bytes([sv1[s], sv1[s + 1]]) as u32;
                dst[2 * x] = (((u0 + u1 + 1) >> 1) >> shift) as u8;
                dst[2 * x + 1] = (((v0 + v1 + 1) >> 1) >> shift) as u8;
            }
            if dst_pitch > row_bytes {
                dst[row_bytes..dst_pitch].fill(0);
            }
        }
        PackMode::EightBitToNv12 => {
            let row_bytes = cw * 2;
            for x in 0..cw {
                dst[2 * x] = ((su0[x] as u32 + su1[x] as u32 + 1) >> 1) as u8;
                dst[2 * x + 1] = ((sv0[x] as u32 + sv1[x] as u32 + 1) >> 1) as u8;
            }
            if dst_pitch > row_bytes {
                dst[row_bytes..dst_pitch].fill(0);
            }
        }
    }
}

/// 2x2 box-filters a 4:4:4 U/V row pair (`r0`, `r1`) -> 4:2:0 interleaved UV row.
#[allow(clippy::too_many_arguments)]
pub fn pack_uv_row_444_to_420(
    su0: &[u8],
    su1: &[u8],
    sv0: &[u8],
    sv1: &[u8],
    dst: &mut [u8],
    cw: usize,
    mode: PackMode,
    shift: u32,
    dst_pitch: usize,
) {
    match mode {
        PackMode::HighBitToP016 => {
            let row_bytes = cw * 4;
            for x in 0..cw {
                let s0 = x * 4;
                let s1 = s0 + 2;
                let d = x * 4;
                let u = ((u16::from_le_bytes([su0[s0], su0[s0 + 1]]) as u32
                    + u16::from_le_bytes([su0[s1], su0[s1 + 1]]) as u32
                    + u16::from_le_bytes([su1[s0], su1[s0 + 1]]) as u32
                    + u16::from_le_bytes([su1[s1], su1[s1 + 1]]) as u32
                    + 2)
                    >> 2) as u16;
                let v = ((u16::from_le_bytes([sv0[s0], sv0[s0 + 1]]) as u32
                    + u16::from_le_bytes([sv0[s1], sv0[s1 + 1]]) as u32
                    + u16::from_le_bytes([sv1[s0], sv1[s0 + 1]]) as u32
                    + u16::from_le_bytes([sv1[s1], sv1[s1 + 1]]) as u32
                    + 2)
                    >> 2) as u16;
                let ub = u.wrapping_shl(shift).to_le_bytes();
                let vb = v.wrapping_shl(shift).to_le_bytes();
                dst[d] = ub[0];
                dst[d + 1] = ub[1];
                dst[d + 2] = vb[0];
                dst[d + 3] = vb[1];
            }
            if dst_pitch > row_bytes {
                dst[row_bytes..dst_pitch].fill(0);
            }
        }
        PackMode::EightBitToP016 => {
            let row_bytes = cw * 4;
            for x in 0..cw {
                let s0 = x * 2;
                let d = x * 4;
                let u = ((su0[s0] as u32
                    + su0[s0 + 1] as u32
                    + su1[s0] as u32
                    + su1[s0 + 1] as u32
                    + 2)
                    >> 2) as u8;
                let v = ((sv0[s0] as u32
                    + sv0[s0 + 1] as u32
                    + sv1[s0] as u32
                    + sv1[s0 + 1] as u32
                    + 2)
                    >> 2) as u8;
                dst[d] = 0;
                dst[d + 1] = u;
                dst[d + 2] = 0;
                dst[d + 3] = v;
            }
            if dst_pitch > row_bytes {
                dst[row_bytes..dst_pitch].fill(0);
            }
        }
        PackMode::HighBitToNv12 => {
            let row_bytes = cw * 2;
            for x in 0..cw {
                let s0 = x * 4;
                let s1 = s0 + 2;
                let u = (u16::from_le_bytes([su0[s0], su0[s0 + 1]]) as u32
                    + u16::from_le_bytes([su0[s1], su0[s1 + 1]]) as u32
                    + u16::from_le_bytes([su1[s0], su1[s0 + 1]]) as u32
                    + u16::from_le_bytes([su1[s1], su1[s1 + 1]]) as u32
                    + 2)
                    >> 2;
                let v = (u16::from_le_bytes([sv0[s0], sv0[s0 + 1]]) as u32
                    + u16::from_le_bytes([sv0[s1], sv0[s1 + 1]]) as u32
                    + u16::from_le_bytes([sv1[s0], sv1[s0 + 1]]) as u32
                    + u16::from_le_bytes([sv1[s1], sv1[s1 + 1]]) as u32
                    + 2)
                    >> 2;
                dst[2 * x] = (u >> shift) as u8;
                dst[2 * x + 1] = (v >> shift) as u8;
            }
            if dst_pitch > row_bytes {
                dst[row_bytes..dst_pitch].fill(0);
            }
        }
        PackMode::EightBitToNv12 => {
            let row_bytes = cw * 2;
            for x in 0..cw {
                let s0 = x * 2;
                let u = (su0[s0] as u32
                    + su0[s0 + 1] as u32
                    + su1[s0] as u32
                    + su1[s0 + 1] as u32
                    + 2)
                    >> 2;
                let v = (sv0[s0] as u32
                    + sv0[s0 + 1] as u32
                    + sv1[s0] as u32
                    + sv1[s0 + 1] as u32
                    + 2)
                    >> 2;
                dst[2 * x] = u as u8;
                dst[2 * x + 1] = v as u8;
            }
            if dst_pitch > row_bytes {
                dst[row_bytes..dst_pitch].fill(0);
            }
        }
    }
}

/// FFI export: universal CUVID capability query across NVIDIA Turing..Blackwell, Intel, AMD.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvdec_query_universal_caps_rs(
    vendor_id: u32,
    sm_major: u32,
    sm_minor: u32,
    codec_supported: i32,
    codec_type: i32,
    chroma_format: i32,
    bit_depth_minus8: u32,
    out: *mut CuvidCapsOut,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    let family = UniversalGpuFamily::classify(vendor_id, sm_major, sm_minor);
    let caps = query_universal_cuvid_caps(
        family,
        codec_supported != 0,
        codec_type,
        chroma_format,
        bit_depth_minus8,
    );
    unsafe { *out = caps };
    1
}

/// FFI export: validate surface bounds and compute packing plan.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvdec_plan_pack_rs(
    visible_w: u32,
    visible_h: u32,
    dec_w: u32,
    dec_h: u32,
    dst_pitch: u32,
    uv_offset_hint: usize,
    surf_sz: usize,
    src_bit_depth: i32,
    src_chroma_fmt: i32,
    dst_is_p016: i32,
    num_procs: i32,
    out: *mut PackPlan,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    match plan_pack(
        visible_w,
        visible_h,
        dec_w,
        dec_h,
        dst_pitch,
        uv_offset_hint,
        surf_sz,
        src_bit_depth,
        src_chroma_fmt,
        dst_is_p016 != 0,
        num_procs,
    ) {
        Some(p) => {
            unsafe { *out = p };
            1
        }
        None => 0,
    }
}

/// FFI export: pure `#![no_std]` Rust band packer (scalar reference / non-AVX2 fallback).
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvdec_pack_band_rs(
    src_y: *const u8,
    src_y_pitch: u32,
    src_u: *const u8,
    src_u_stride: i32,
    src_v: *const u8,
    src_v_stride: i32,
    dst: *mut u8,
    dst_pitch: u32,
    uv_off: usize,
    visible_w: u32,
    visible_h: u32,
    mode: i32,
    shift: i32,
    chroma_fmt: i32,
    y_start: u32,
    y_end: u32,
    uv_start: u32,
    uv_end: u32,
) -> i32 {
    if src_y.is_null()
        || src_u.is_null()
        || src_v.is_null()
        || dst.is_null()
        || src_u_stride <= 0
        || src_v_stride <= 0
    {
        return 0;
    }
    let Some(pmode) = PackMode::from_i32(mode) else {
        return 0;
    };
    let vw = visible_w as usize;
    let vh = visible_h as usize;
    let cw = vw / 2;
    let dp = dst_pitch as usize;
    let syp = src_y_pitch as usize;
    let sup = src_u_stride as usize;
    let svp = src_v_stride as usize;
    let sh = if shift >= 0 { shift as u32 } else { 0 };
    let src_bps: usize = match pmode {
        PackMode::HighBitToP016 | PackMode::HighBitToNv12 => 2,
        PackMode::EightBitToP016 | PackMode::EightBitToNv12 => 1,
    };

    for row in (y_start as usize)..(y_end as usize) {
        let sy = unsafe { slice::from_raw_parts(src_y.add(row * syp), vw * src_bps) };
        let dy = unsafe { slice::from_raw_parts_mut(dst.add(row * dp), dp) };
        match pmode {
            PackMode::HighBitToP016 => pack_y_row_16_to_p016(sy, dy, vw, sh, dp),
            PackMode::EightBitToP016 => pack_y_row_8_to_p016(sy, dy, vw, dp),
            PackMode::HighBitToNv12 => pack_y_row_16_to_nv12(sy, dy, vw, sh, dp),
            PackMode::EightBitToNv12 => pack_y_row_8_to_nv12(sy, dy, vw, dp),
        }
    }

    for row in (uv_start as usize)..(uv_end as usize) {
        let duv = unsafe { slice::from_raw_parts_mut(dst.add(uv_off + row * dp), dp) };
        if chroma_fmt == CUVID_CHROMA_422 {
            let r0 = 2 * row;
            let r1 = if r0 + 1 < vh { r0 + 1 } else { r0 };
            let su0 = unsafe { slice::from_raw_parts(src_u.add(r0 * sup), cw * src_bps) };
            let su1 = unsafe { slice::from_raw_parts(src_u.add(r1 * sup), cw * src_bps) };
            let sv0 = unsafe { slice::from_raw_parts(src_v.add(r0 * svp), cw * src_bps) };
            let sv1 = unsafe { slice::from_raw_parts(src_v.add(r1 * svp), cw * src_bps) };
            pack_uv_row_422_to_420(su0, su1, sv0, sv1, duv, cw, pmode, sh, dp);
        } else if chroma_fmt == CUVID_CHROMA_444 {
            let r0 = 2 * row;
            let r1 = if r0 + 1 < vh { r0 + 1 } else { r0 };
            let su0 = unsafe { slice::from_raw_parts(src_u.add(r0 * sup), vw * src_bps) };
            let su1 = unsafe { slice::from_raw_parts(src_u.add(r1 * sup), vw * src_bps) };
            let sv0 = unsafe { slice::from_raw_parts(src_v.add(r0 * svp), vw * src_bps) };
            let sv1 = unsafe { slice::from_raw_parts(src_v.add(r1 * svp), vw * src_bps) };
            pack_uv_row_444_to_420(su0, su1, sv0, sv1, duv, cw, pmode, sh, dp);
        } else {
            let su = unsafe { slice::from_raw_parts(src_u.add(row * sup), cw * src_bps) };
            let sv = unsafe { slice::from_raw_parts(src_v.add(row * svp), cw * src_bps) };
            match pmode {
                PackMode::HighBitToP016 => pack_uv_row_420_16_to_p016(su, sv, duv, cw, sh, dp),
                PackMode::EightBitToP016 => pack_uv_row_420_8_to_p016(su, sv, duv, cw, dp),
                PackMode::HighBitToNv12 => pack_uv_row_420_16_to_nv12(su, sv, duv, cw, sh, dp),
                PackMode::EightBitToNv12 => pack_uv_row_420_8_to_nv12(su, sv, duv, cw, dp),
            }
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn universal_gpu_family_classification() {
        assert_eq!(
            UniversalGpuFamily::classify(PCI_VENDOR_NVIDIA, 7, 5),
            UniversalGpuFamily::NvidiaTuring
        );
        assert_eq!(
            UniversalGpuFamily::classify(PCI_VENDOR_NVIDIA, 8, 6),
            UniversalGpuFamily::NvidiaAmpere
        );
        assert_eq!(
            UniversalGpuFamily::classify(PCI_VENDOR_NVIDIA, 8, 9),
            UniversalGpuFamily::NvidiaAda
        );
        assert_eq!(
            UniversalGpuFamily::classify(PCI_VENDOR_NVIDIA, 9, 0),
            UniversalGpuFamily::NvidiaHopper
        );
        assert_eq!(
            UniversalGpuFamily::classify(PCI_VENDOR_NVIDIA, 12, 0),
            UniversalGpuFamily::NvidiaBlackwell
        );
        assert_eq!(
            UniversalGpuFamily::classify(PCI_VENDOR_INTEL, 0, 0),
            UniversalGpuFamily::IntelXe
        );
        assert_eq!(
            UniversalGpuFamily::classify(PCI_VENDOR_AMD, 0, 0),
            UniversalGpuFamily::AmdRdna
        );
        assert_eq!(
            UniversalGpuFamily::classify(0, 0, 0),
            UniversalGpuFamily::Generic
        );
    }

    #[test]
    fn universal_cuvid_caps_all_codecs_and_vendors() {
        for fam in [
            UniversalGpuFamily::NvidiaTuring,
            UniversalGpuFamily::NvidiaAmpere,
            UniversalGpuFamily::NvidiaAda,
            UniversalGpuFamily::NvidiaHopper,
            UniversalGpuFamily::NvidiaBlackwell,
            UniversalGpuFamily::IntelXe,
            UniversalGpuFamily::AmdRdna,
            UniversalGpuFamily::Generic,
        ] {
            let h264 = query_universal_cuvid_caps(fam, true, CUVID_CODEC_H264, CUVID_CHROMA_420, 0);
            assert_eq!(h264.is_supported, 1);
            assert_eq!(h264.max_width, 4096);
            assert_eq!(h264.output_format_mask, SURF_MASK_NV12 | SURF_MASK_P016);

            let hevc10 =
                query_universal_cuvid_caps(fam, true, CUVID_CODEC_HEVC, CUVID_CHROMA_420, 2);
            assert_eq!(hevc10.is_supported, 1);
            assert_eq!(hevc10.max_width, 8192);
            assert_eq!(hevc10.output_format_mask, SURF_MASK_P016);

            let av1_10 =
                query_universal_cuvid_caps(fam, true, CUVID_CODEC_AV1, CUVID_CHROMA_420, 2);
            assert_eq!(av1_10.is_supported, 1);
            assert_eq!(av1_10.max_width, 8192);

            let vp9 = query_universal_cuvid_caps(fam, true, CUVID_CODEC_VP9, CUVID_CHROMA_420, 0);
            assert_eq!(vp9.is_supported, 1);
            assert_eq!(vp9.max_width, 8192);

            // Unsupported when codec_supported=false or monochrome
            assert_eq!(
                query_universal_cuvid_caps(fam, false, CUVID_CODEC_AV1, CUVID_CHROMA_420, 0),
                CuvidCapsOut::UNSUPPORTED
            );
            assert_eq!(
                query_universal_cuvid_caps(fam, true, CUVID_CODEC_HEVC, CUVID_CHROMA_MONO, 0),
                CuvidCapsOut::UNSUPPORTED
            );
        }

        // Hopper advertises 7 NVDECs; Blackwell & Intel Xe advertise 2
        assert_eq!(
            query_universal_cuvid_caps(
                UniversalGpuFamily::NvidiaHopper,
                true,
                CUVID_CODEC_HEVC,
                CUVID_CHROMA_420,
                0
            )
            .num_nvdecs,
            7
        );
        assert_eq!(
            query_universal_cuvid_caps(
                UniversalGpuFamily::NvidiaBlackwell,
                true,
                CUVID_CODEC_H264,
                CUVID_CHROMA_422,
                2
            )
            .num_nvdecs,
            2
        );
        assert_eq!(
            query_universal_cuvid_caps(
                UniversalGpuFamily::IntelXe,
                true,
                CUVID_CODEC_AV1,
                CUVID_CHROMA_420,
                2
            )
            .num_nvdecs,
            2
        );
    }

    #[test]
    fn plan_pack_4k_nv12_and_p016() {
        // 4K 8-bit NV12
        let p8 = plan_pack(3840, 2160, 3840, 2160, 3840, 0, 3840 * 3240, 8, 1, false, 64).unwrap();
        assert_eq!(p8.mode, PackMode::EightBitToNv12 as i32);
        assert_eq!(p8.shift, 0);
        assert_eq!(p8.dst_row_bytes, 3840);
        assert_eq!(p8.uv_off, 3840 * 2160);
        assert_eq!(p8.recommended_workers, 8);

        // 4K 10-bit P016
        let p10 =
            plan_pack(3840, 2160, 3840, 2160, 7680, 0, 7680 * 3240, 10, 1, true, 64).unwrap();
        assert_eq!(p10.mode, PackMode::HighBitToP016 as i32);
        assert_eq!(p10.shift, 6);
        assert_eq!(p10.dst_row_bytes, 7680);
        assert_eq!(p10.recommended_workers, 12);

        // Reject undersized surface
        assert!(plan_pack(3840, 2160, 3840, 2160, 7680, 0, 1024, 10, 1, true, 64).is_none());
    }

    #[test]
    fn pack_420_nv12_and_p016_bit_exact() {
        // 8-bit 4:2:0 -> NV12 with padding
        let sy = [10u8, 20, 30, 40];
        let mut dy = [0xFFu8; 8];
        pack_y_row_8_to_nv12(&sy, &mut dy, 4, 8);
        assert_eq!(dy, [10, 20, 30, 40, 0, 0, 0, 0]);

        let su = [100u8, 110];
        let sv = [200u8, 210];
        let mut duv = [0xFFu8; 8];
        pack_uv_row_420_8_to_nv12(&su, &sv, &mut duv, 2, 8);
        assert_eq!(duv, [100, 200, 110, 210, 0, 0, 0, 0]);

        // 10-bit 4:2:0 -> P016 (MSB-aligned << 6, bottom 6 bits == 0)
        let mut sy10 = [0u8; 8];
        for (i, &val) in [0u16, 512, 768, 1023].iter().enumerate() {
            sy10[i * 2..i * 2 + 2].copy_from_slice(&val.to_le_bytes());
        }
        let mut dy16 = [0u8; 8];
        pack_y_row_16_to_p016(&sy10, &mut dy16, 4, 6, 8);
        for (i, &expected) in [0u16, 512 << 6, 768 << 6, 1023 << 6].iter().enumerate() {
            let got = u16::from_le_bytes([dy16[i * 2], dy16[i * 2 + 1]]);
            assert_eq!(got, expected);
            assert_eq!(got & 0x3F, 0);
        }

        // 10-bit UV -> P016
        let mut su10 = [0u8; 4];
        let mut sv10 = [0u8; 4];
        su10[0..2].copy_from_slice(&256u16.to_le_bytes());
        su10[2..4].copy_from_slice(&512u16.to_le_bytes());
        sv10[0..2].copy_from_slice(&768u16.to_le_bytes());
        sv10[2..4].copy_from_slice(&1023u16.to_le_bytes());
        let mut duv16 = [0u8; 8];
        pack_uv_row_420_16_to_p016(&su10, &sv10, &mut duv16, 2, 6, 8);
        assert_eq!(u16::from_le_bytes([duv16[0], duv16[1]]), 256 << 6);
        assert_eq!(u16::from_le_bytes([duv16[2], duv16[3]]), 768 << 6);
        assert_eq!(u16::from_le_bytes([duv16[4], duv16[5]]), 512 << 6);
        assert_eq!(u16::from_le_bytes([duv16[6], duv16[7]]), 1023 << 6);
    }

    #[test]
    fn pack_422_and_444_downsample_rounding() {
        // 4:2:2 8-bit -> NV12: avg(10, 11) = (10+11+1)>>1 = 11; avg(200, 202) = 201
        let su0 = [10u8, 50];
        let su1 = [11u8, 52];
        let sv0 = [200u8, 100];
        let sv1 = [202u8, 101];
        let mut dst = [0u8; 4];
        pack_uv_row_422_to_420(
            &su0,
            &su1,
            &sv0,
            &sv1,
            &mut dst,
            2,
            PackMode::EightBitToNv12,
            0,
            4,
        );
        assert_eq!(dst, [11, 201, 51, 101]);

        // 4:4:4 8-bit -> NV12: 2x2 box (10+12+14+16+2)>>2 = 13
        let u0 = [10u8, 12, 100, 100];
        let u1 = [14u8, 16, 100, 104];
        let v0 = [20u8, 20, 200, 202];
        let v1 = [20u8, 22, 202, 204];
        let mut dst444 = [0u8; 4];
        pack_uv_row_444_to_420(
            &u0,
            &u1,
            &v0,
            &v1,
            &mut dst444,
            2,
            PackMode::EightBitToNv12,
            0,
            4,
        );
        assert_eq!(dst444, [13, 21, 101, 202]);
    }
}
