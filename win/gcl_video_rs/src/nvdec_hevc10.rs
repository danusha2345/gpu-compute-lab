//! Pure `#![no_std]` H.265 / HEVC Main 10 L5.1 (10-bit `P010`/`P016`) NAL unit header parser,
//! 16-slot DPB reference-frame manager (POC tracking + LRU eviction), and 256-byte GPU-aligned
//! surface stride & plane-offset planner for `win/gcl_kmdf/gcl_nvcuvid.c`.

use crate::caps::NvdecCapsOut;
use crate::nvdec::{
    CUDA_ERROR_INVALID_VALUE, CUDA_ERROR_NOT_SUPPORTED, CUDA_SUCCESS, DEC_MAX_DIM,
    DEC_MAX_SURFACES, DEC_MIN_SURFACES,
};

/// `cudaVideoCodec` constants matching `cuviddec.h`.
pub const CUVID_CODEC_MPEG1: i32 = 0;
pub const CUVID_CODEC_MPEG2: i32 = 1;
pub const CUVID_CODEC_MPEG4: i32 = 2;
pub const CUVID_CODEC_VC1: i32 = 3;
pub const CUVID_CODEC_H264: i32 = 4;
pub const CUVID_CODEC_JPEG: i32 = 5;
pub const CUVID_CODEC_HEVC: i32 = 8;
pub const CUVID_CODEC_VP8: i32 = 9;
pub const CUVID_CODEC_VP9: i32 = 10;
pub const CUVID_CODEC_AV1: i32 = 11;

/// `cudaVideoSurfaceFormat` constants matching `cuviddec.h`.
pub const SURFACE_FMT_NV12: i32 = 0;
pub const SURFACE_FMT_P016: i32 = 1;
/// Logical alias for 10-bit MSB-aligned P010 (identical 16-bit container memory layout to P016).
pub const SURFACE_FMT_P010: i32 = 2;

/// HEVC NAL unit type constants (ITU-T H.265 Table 7-1).
pub const HEVC_NAL_TRAIL_N: u8 = 0;
pub const HEVC_NAL_TRAIL_R: u8 = 1;
pub const HEVC_NAL_TSA_N: u8 = 2;
pub const HEVC_NAL_TSA_R: u8 = 3;
pub const HEVC_NAL_STSA_N: u8 = 4;
pub const HEVC_NAL_STSA_R: u8 = 5;
pub const HEVC_NAL_RADL_N: u8 = 6;
pub const HEVC_NAL_RADL_R: u8 = 7;
pub const HEVC_NAL_RASL_N: u8 = 8;
pub const HEVC_NAL_RASL_R: u8 = 9;
pub const HEVC_NAL_BLA_W_LP: u8 = 16;
pub const HEVC_NAL_BLA_W_RADL: u8 = 17;
pub const HEVC_NAL_BLA_N_LP: u8 = 18;
pub const HEVC_NAL_IDR_W_RADL: u8 = 19;
pub const HEVC_NAL_IDR_N_LP: u8 = 20;
pub const HEVC_NAL_CRA_NUT: u8 = 21;
pub const HEVC_NAL_VPS: u8 = 32;
pub const HEVC_NAL_SPS: u8 = 33;
pub const HEVC_NAL_PPS: u8 = 34;
pub const HEVC_NAL_AUD: u8 = 35;
pub const HEVC_NAL_EOS: u8 = 36;
pub const HEVC_NAL_EOB: u8 = 37;
pub const HEVC_NAL_PREFIX_SEI: u8 = 39;
pub const HEVC_NAL_SUFFIX_SEI: u8 = 40;

/// HEVC Main 10 Profile IDC and Level 5.1 (`level_idc = 5.1 * 30 = 153`).
pub const HEVC_PROFILE_MAIN: u8 = 1;
pub const HEVC_PROFILE_MAIN10: u8 = 2;
pub const HEVC_LEVEL_5_1_IDC: u8 = 153;
/// ITU-T H.265 Table A.8 MaxLumaPs for Level 5.1 (`8,912,896` luma samples, covers 4K 3840x2160 & 4096x2160).
pub const HEVC_L51_MAX_LUMA_PS: u64 = 8_912_896;

/// Maximum reference picture slots in the HEVC Decoded Picture Buffer (DPB).
pub const HEVC_MAX_DPB_SLOTS: usize = 16;
/// Required GPU texture/surface pitch alignment in bytes.
pub const GPU_PITCH_ALIGN: u32 = 256;

/// Parsed 2-byte HEVC NAL unit header (ITU-T H.265 §7.3.1.2).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HevcNalHeader {
    pub forbidden_zero_bit: u8,
    pub nal_unit_type: u8,
    pub nuh_layer_id: u8,
    pub nuh_temporal_id_plus1: u8,
}

impl HevcNalHeader {
    /// Parses a 2-byte HEVC NAL unit header. Returns `None` if `bytes.len() < 2`,
    /// `forbidden_zero_bit != 0`, or `nuh_temporal_id_plus1 == 0`.
    #[inline]
    pub const fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 2 {
            return None;
        }
        let b0 = bytes[0];
        let b1 = bytes[1];
        let forbidden_zero_bit = (b0 >> 7) & 0x01;
        let nal_unit_type = (b0 >> 1) & 0x3F;
        let nuh_layer_id = ((b0 & 0x01) << 5) | ((b1 >> 3) & 0x1F);
        let nuh_temporal_id_plus1 = b1 & 0x07;
        if forbidden_zero_bit != 0 || nuh_temporal_id_plus1 == 0 {
            return None;
        }
        Some(Self {
            forbidden_zero_bit,
            nal_unit_type,
            nuh_layer_id,
            nuh_temporal_id_plus1,
        })
    }

    /// Encodes this header back into its 2-byte wire representation.
    #[inline]
    pub const fn to_bytes(self) -> [u8; 2] {
        let b0 = ((self.forbidden_zero_bit & 0x01) << 7)
            | ((self.nal_unit_type & 0x3F) << 1)
            | ((self.nuh_layer_id >> 5) & 0x01);
        let b1 = ((self.nuh_layer_id & 0x1F) << 3) | (self.nuh_temporal_id_plus1 & 0x07);
        [b0, b1]
    }

    #[inline]
    pub const fn is_vcl(self) -> bool {
        self.nal_unit_type < 32
    }

    #[inline]
    pub const fn is_idr(self) -> bool {
        self.nal_unit_type == HEVC_NAL_IDR_W_RADL || self.nal_unit_type == HEVC_NAL_IDR_N_LP
    }

    #[inline]
    pub const fn is_irap(self) -> bool {
        self.nal_unit_type >= HEVC_NAL_BLA_W_LP && self.nal_unit_type <= HEVC_NAL_CRA_NUT
    }

    #[inline]
    pub const fn is_param_set(self) -> bool {
        self.nal_unit_type == HEVC_NAL_VPS
            || self.nal_unit_type == HEVC_NAL_SPS
            || self.nal_unit_type == HEVC_NAL_PPS
    }

    /// Returns `true` if this VCL NAL unit is a reference picture (not a sub-layer non-reference `*_N`).
    #[inline]
    pub const fn is_reference_vcl(self) -> bool {
        if !self.is_vcl() {
            return false;
        }
        !matches!(
            self.nal_unit_type,
            HEVC_NAL_TRAIL_N
                | HEVC_NAL_TSA_N
                | HEVC_NAL_STSA_N
                | HEVC_NAL_RADL_N
                | HEVC_NAL_RASL_N
        )
    }
}

/// Scans an Annex-B HEVC bitstream from `start` for the next valid 2-byte HEVC NAL unit.
/// Returns `(start_code_pos, nal_header_pos, next_start_code_pos, HevcNalHeader)`.
pub fn find_next_hevc_nal(buf: &[u8], start: usize) -> Option<(usize, usize, usize, HevcNalHeader)> {
    let n = buf.len();
    let mut i = start;
    while i + 4 < n {
        let sc_len = if buf[i] == 0 && buf[i + 1] == 0 && buf[i + 2] == 1 {
            3
        } else if i + 5 < n && buf[i] == 0 && buf[i + 1] == 0 && buf[i + 2] == 0 && buf[i + 3] == 1 {
            4
        } else {
            i += 1;
            continue;
        };
        let nal_start = i + sc_len;
        if nal_start + 2 > n {
            return None;
        }
        let hdr = HevcNalHeader::parse(&buf[nal_start..nal_start + 2])?;
        // Find next start code
        let mut next = nal_start + 2;
        while next + 3 <= n {
            if buf[next] == 0
                && buf[next + 1] == 0
                && (buf[next + 2] == 1
                    || (next + 3 < n && buf[next + 2] == 0 && buf[next + 3] == 1))
            {
                break;
            }
            next += 1;
        }
        if next + 3 > n {
            next = n;
        }
        return Some((i, nal_start, next, hdr));
    }
    None
}

/// Validates whether `(width, height, bit_depth_minus8, level_idc)` fits HEVC Main 10 L5.1.
#[inline]
pub const fn is_valid_hevc_main10_l51(
    width: u32,
    height: u32,
    bit_depth_minus8: u32,
    level_idc: u8,
) -> bool {
    if width == 0 || height == 0 || width > DEC_MAX_DIM || height > DEC_MAX_DIM {
        return false;
    }
    if bit_depth_minus8 != 0 && bit_depth_minus8 != 2 {
        return false;
    }
    if level_idc > HEVC_LEVEL_5_1_IDC {
        return false;
    }
    let luma_ps = (width as u64) * (height as u64);
    luma_ps <= HEVC_L51_MAX_LUMA_PS
}

/// Single reference-picture slot in the HEVC Decoded Picture Buffer (DPB).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HevcDpbSlot {
    pub in_use: u8,
    pub is_ref: u8,
    pub is_long_term: u8,
    pub is_output: u8,
    pub poc: i32,
    pub surf_idx: i32,
    pub _pad: i32,
    pub last_used_tick: u64,
}

impl HevcDpbSlot {
    pub const EMPTY: Self = Self {
        in_use: 0,
        is_ref: 0,
        is_long_term: 0,
        is_output: 0,
        poc: 0,
        surf_idx: -1,
        _pad: 0,
        last_used_tick: 0,
    };
}

/// 16-slot HEVC Decoded Picture Buffer (DPB) with POC tracking and LRU eviction.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HevcDpb {
    pub slots: [HevcDpbSlot; HEVC_MAX_DPB_SLOTS],
    pub max_slots: u32,
    pub active_count: u32,
    pub tick: u64,
}

impl HevcDpb {
    pub const fn new(max_slots: u32) -> Self {
        let cap = if max_slots == 0 || max_slots as usize > HEVC_MAX_DPB_SLOTS {
            HEVC_MAX_DPB_SLOTS as u32
        } else {
            max_slots
        };
        Self {
            slots: [HevcDpbSlot::EMPTY; HEVC_MAX_DPB_SLOTS],
            max_slots: cap,
            active_count: 0,
            tick: 0,
        }
    }

    pub fn reset(&mut self) {
        for s in &mut self.slots {
            *s = HevcDpbSlot::EMPTY;
        }
        self.active_count = 0;
        self.tick = 0;
    }

    /// Flushes all existing reference pictures on an IDR (`IDR_W_RADL` / `IDR_N_LP`)
    /// and allocates slot 0 for the new IDR picture at `idr_poc`.
    pub fn flush_on_idr(&mut self, idr_poc: i32) -> i32 {
        self.reset();
        self.alloc_slot(idr_poc, true, false)
    }

    /// Finds an active DPB slot by Picture Order Count (`poc`).
    pub fn find_by_poc(&self, poc: i32) -> Option<usize> {
        let cap = (self.max_slots as usize).min(HEVC_MAX_DPB_SLOTS);
        for i in 0..cap {
            if self.slots[i].in_use != 0 && self.slots[i].poc == poc {
                return Some(i);
            }
        }
        None
    }

    /// Touches `slot_idx` to mark it recently used (updates LRU timestamp).
    pub fn touch(&mut self, slot_idx: usize) -> bool {
        let cap = (self.max_slots as usize).min(HEVC_MAX_DPB_SLOTS);
        if slot_idx >= cap || self.slots[slot_idx].in_use == 0 {
            return false;
        }
        self.tick = self.tick.saturating_add(1);
        self.slots[slot_idx].last_used_tick = self.tick;
        true
    }

    /// Marks `slot_idx` as output/displayed and no longer needed as a reference.
    pub fn release_slot(&mut self, slot_idx: usize) -> bool {
        let cap = (self.max_slots as usize).min(HEVC_MAX_DPB_SLOTS);
        if slot_idx >= cap || self.slots[slot_idx].in_use == 0 {
            return false;
        }
        self.slots[slot_idx] = HevcDpbSlot::EMPTY;
        self.active_count = self.active_count.saturating_sub(1);
        true
    }

    /// Allocates a DPB slot for a picture with `poc`.
    ///
    /// Selection priority:
    /// 1. First free (`in_use == 0`) slot.
    /// 2. LRU non-reference (`is_ref == 0`) slot.
    /// 3. LRU short-term reference (`is_long_term == 0`) slot.
    /// 4. Global LRU slot (if all slots are long-term references).
    pub fn alloc_slot(&mut self, poc: i32, is_ref: bool, is_long_term: bool) -> i32 {
        let cap = (self.max_slots as usize).min(HEVC_MAX_DPB_SLOTS);
        if cap == 0 {
            return -1;
        }
        self.tick = self.tick.saturating_add(1);

        // 1. Free slot
        let mut chosen: Option<usize> = None;
        for i in 0..cap {
            if self.slots[i].in_use == 0 {
                chosen = Some(i);
                break;
            }
        }

        // 2. LRU non-ref slot
        if chosen.is_none() {
            let mut best_tick = u64::MAX;
            for i in 0..cap {
                if self.slots[i].is_ref == 0 && self.slots[i].last_used_tick < best_tick {
                    best_tick = self.slots[i].last_used_tick;
                    chosen = Some(i);
                }
            }
        }

        // 3. LRU short-term ref slot
        if chosen.is_none() {
            let mut best_tick = u64::MAX;
            for i in 0..cap {
                if self.slots[i].is_long_term == 0 && self.slots[i].last_used_tick < best_tick {
                    best_tick = self.slots[i].last_used_tick;
                    chosen = Some(i);
                }
            }
        }

        // 4. Global LRU fallback
        if chosen.is_none() {
            let mut best_tick = u64::MAX;
            for i in 0..cap {
                if self.slots[i].last_used_tick < best_tick {
                    best_tick = self.slots[i].last_used_tick;
                    chosen = Some(i);
                }
            }
        }

        let idx = chosen.unwrap_or(0);
        if self.slots[idx].in_use == 0 {
            self.active_count += 1;
        }
        self.slots[idx] = HevcDpbSlot {
            in_use: 1,
            is_ref: u8::from(is_ref),
            is_long_term: u8::from(is_ref && is_long_term),
            is_output: 0,
            poc,
            surf_idx: idx as i32,
            _pad: 0,
            last_used_tick: self.tick,
        };
        idx as i32
    }

    pub fn active_ref_count(&self) -> u32 {
        let cap = (self.max_slots as usize).min(HEVC_MAX_DPB_SLOTS);
        let mut n = 0u32;
        for i in 0..cap {
            if self.slots[i].in_use != 0 && self.slots[i].is_ref != 0 {
                n += 1;
            }
        }
        n
    }
}

/// 256-byte GPU-aligned surface stride and plane-offset layout for 8-bit `NV12` vs
/// 10-bit `P010`/`P016` NVDEC surfaces.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HevcSurfaceLayout {
    pub display_width: u32,
    pub display_height: u32,
    pub coded_width: u32,
    pub coded_height: u32,
    pub pitch_bytes: u32,
    pub min_dpb_surfaces: u32,
    pub bit_depth: u8,
    pub bytes_per_sample: u8,
    pub surface_format: u8,
    pub _pad: u8,
    pub y_plane_offset: usize,
    pub y_plane_bytes: usize,
    pub uv_plane_offset: usize,
    pub uv_plane_bytes: usize,
    pub total_surface_bytes: usize,
}

#[inline]
const fn align_up_u32(v: u32, align: u32) -> u32 {
    let rem = v % align;
    if rem == 0 { v } else { v.saturating_add(align - rem) }
}

#[inline]
const fn align_up_usize(v: usize, align: usize) -> usize {
    let rem = v % align;
    if rem == 0 { v } else { v.saturating_add(align - rem) }
}

/// Plans a 256-byte GPU-aligned semi-planar YUV 4:2:0 surface layout (`NV12` 8-bit or `P010`/`P016` 10-bit).
pub const fn plan_hevc_surface_layout(
    coded_w: u32,
    coded_h: u32,
    target_w: u32,
    target_h: u32,
    bit_depth_minus8: u32,
    output_format: i32,
    req_surfaces: u32,
) -> Option<HevcSurfaceLayout> {
    if coded_w == 0
        || coded_h == 0
        || coded_w > DEC_MAX_DIM
        || coded_h > DEC_MAX_DIM
        || target_w == 0
        || target_h == 0
        || target_w > DEC_MAX_DIM
        || target_h > DEC_MAX_DIM
    {
        return None;
    }
    let aligned_w = align_up_u32(coded_w, 16);
    let aligned_h = align_up_u32(coded_h, 16);
    if target_w > aligned_w || target_h > aligned_h {
        return None;
    }

    if bit_depth_minus8 != 0 && bit_depth_minus8 != 2 && bit_depth_minus8 != 4 {
        return None;
    }
    let out_is_16bit = output_format == SURFACE_FMT_P016 || output_format == SURFACE_FMT_P010;
    if !out_is_16bit && output_format != SURFACE_FMT_NV12 {
        return None;
    }

    let bit_depth: u8 = if bit_depth_minus8 == 4 {
        12
    } else if bit_depth_minus8 == 2 || out_is_16bit {
        10
    } else {
        8
    };
    let bps: u8 = if out_is_16bit { 2 } else { 1 };
    let surf_fmt: u8 = if output_format == SURFACE_FMT_P010 {
        SURFACE_FMT_P010 as u8
    } else if output_format == SURFACE_FMT_P016 {
        SURFACE_FMT_P016 as u8
    } else {
        SURFACE_FMT_NV12 as u8
    };

    let raw_row_bytes = aligned_w.saturating_mul(bps as u32);
    let pitch_bytes = align_up_u32(raw_row_bytes, GPU_PITCH_ALIGN);
    let y_plane_bytes = (pitch_bytes as usize) * (aligned_h as usize);
    let uv_plane_offset = align_up_usize(y_plane_bytes, GPU_PITCH_ALIGN as usize);
    let uv_plane_bytes = (pitch_bytes as usize) * ((aligned_h as usize) / 2);
    let total_surface_bytes = uv_plane_offset.saturating_add(uv_plane_bytes);

    let min_surfs = if req_surfaces < DEC_MIN_SURFACES as u32 {
        if bit_depth > 8 { 8 } else { DEC_MIN_SURFACES as u32 }
    } else if req_surfaces > DEC_MAX_SURFACES as u32 {
        DEC_MAX_SURFACES as u32
    } else {
        req_surfaces
    };

    Some(HevcSurfaceLayout {
        display_width: target_w,
        display_height: target_h,
        coded_width: aligned_w,
        coded_height: aligned_h,
        pitch_bytes,
        min_dpb_surfaces: min_surfs,
        bit_depth,
        bytes_per_sample: bps,
        surface_format: surf_fmt,
        _pad: 0,
        y_plane_offset: 0,
        y_plane_bytes,
        uv_plane_offset,
        uv_plane_bytes,
        total_surface_bytes,
    })
}

/// Validates `cuvidCreateDecoder` with full H.265 Main 10 (`bitDepthMinus8 == 2`, `P016`) support
/// while preserving existing 8-bit NV12 validation for H.264 / HEVC / AV1.
pub const fn validate_hevc10_create_decoder(
    codec_supported: bool,
    codec_type: i32,
    chroma_format: i32,
    bit_depth_minus8: u32,
    output_format: i32,
    coded_w: u32,
    coded_h: u32,
) -> i32 {
    if !codec_supported || chroma_format != 1 {
        return CUDA_ERROR_NOT_SUPPORTED;
    }
    let fmt_ok = if codec_type == CUVID_CODEC_HEVC && bit_depth_minus8 == 2 {
        output_format == SURFACE_FMT_P016 || output_format == SURFACE_FMT_P010
    } else {
        bit_depth_minus8 == 0 && output_format == SURFACE_FMT_NV12
    };
    if !fmt_ok {
        return CUDA_ERROR_NOT_SUPPORTED;
    }
    if coded_w == 0 || coded_h == 0 || coded_w > DEC_MAX_DIM || coded_h > DEC_MAX_DIM {
        return CUDA_ERROR_INVALID_VALUE;
    }
    CUDA_SUCCESS
}

/// Runtime `cuvidGetDecoderCaps` responder supporting both existing 8-bit NV12 and
/// H.265 Main 10 (`cudaVideoCodec_HEVC`, `bitDepthMinus8 == 2`, `P016` mask `0x02`).
pub const fn hevc10_runtime_dec_caps(
    codec_supported: bool,
    codec_type: i32,
    chroma_format: i32,
    bit_depth_minus8: u32,
) -> NvdecCapsOut {
    if codec_supported && codec_type == CUVID_CODEC_HEVC && chroma_format == 1 && bit_depth_minus8 == 2 {
        return NvdecCapsOut {
            is_supported: 1,
            num_nvdecs: 1,
            output_format_mask: 0x02, // cudaVideoSurfaceFormat_P016
            max_width: 8192,
            max_height: 8192,
            max_mb_count: 262_144,
            min_width: 144,
            min_height: 144,
        };
    }
    crate::caps::gcl_runtime_dec_caps(codec_supported, chroma_format, bit_depth_minus8)
}

/// Universal architecture-aware NVDEC capability policy across Turing..Blackwell.
///
/// Computes per-codec maximum supported resolutions, NVDEC engine counts, and output
/// surface masks dynamically from `(sm_major, sm_minor)` with zero GPU model hardcodes.
pub const fn dec_arch_caps(
    sm_major: u32,
    sm_minor: u32,
    codec_supported: bool,
    codec_type: i32,
    chroma_format: i32,
    bit_depth_minus8: u32,
) -> NvdecCapsOut {
    if !codec_supported {
        return NvdecCapsOut::UNSUPPORTED;
    }
    let arch = crate::caps::GpuArch::from_sm(sm_major, sm_minor);
    let num_nvdecs: u8 = match arch {
        Some(crate::caps::GpuArch::Hopper) => 7,
        Some(crate::caps::GpuArch::Blackwell) => 2,
        _ => 1,
    };
    let is_ada_or_newer = matches!(
        arch,
        Some(crate::caps::GpuArch::Ada)
            | Some(crate::caps::GpuArch::Hopper)
            | Some(crate::caps::GpuArch::Blackwell)
    );
    match codec_type {
        CUVID_CODEC_H264 => {
            if (chroma_format == 1 || chroma_format == 2)
                && (bit_depth_minus8 == 0 || bit_depth_minus8 == 2)
            {
                NvdecCapsOut {
                    is_supported: 1,
                    num_nvdecs,
                    output_format_mask: if bit_depth_minus8 == 0 { 0x01 } else { 0x02 },
                    max_width: 4096,
                    max_height: 4096,
                    max_mb_count: 65_536,
                    min_width: 16,
                    min_height: 16,
                }
            } else {
                NvdecCapsOut::UNSUPPORTED
            }
        }
        CUVID_CODEC_HEVC => {
            if (chroma_format == 1 || chroma_format == 2 || chroma_format == 3)
                && (bit_depth_minus8 == 0 || bit_depth_minus8 == 2 || bit_depth_minus8 == 4)
            {
                NvdecCapsOut {
                    is_supported: 1,
                    num_nvdecs,
                    output_format_mask: if bit_depth_minus8 == 0 { 0x01 } else { 0x02 },
                    max_width: 8192,
                    max_height: 8192,
                    max_mb_count: 262_144,
                    min_width: 144,
                    min_height: 144,
                }
            } else {
                NvdecCapsOut::UNSUPPORTED
            }
        }
        CUVID_CODEC_VP8 => {
            if chroma_format == 1 && bit_depth_minus8 == 0 {
                NvdecCapsOut {
                    is_supported: 1,
                    num_nvdecs,
                    output_format_mask: 0x01,
                    max_width: 4096,
                    max_height: 4096,
                    max_mb_count: 65_536,
                    min_width: 16,
                    min_height: 16,
                }
            } else {
                NvdecCapsOut::UNSUPPORTED
            }
        }
        CUVID_CODEC_VP9 | CUVID_CODEC_AV1 => {
            if chroma_format == 1 && (bit_depth_minus8 == 0 || bit_depth_minus8 == 2) {
                NvdecCapsOut {
                    is_supported: 1,
                    num_nvdecs,
                    output_format_mask: if bit_depth_minus8 == 0 { 0x01 } else { 0x02 },
                    max_width: 8192,
                    max_height: 8192,
                    max_mb_count: 262_144,
                    min_width: 128,
                    min_height: 128,
                }
            } else {
                NvdecCapsOut::UNSUPPORTED
            }
        }
        CUVID_CODEC_MPEG1 | CUVID_CODEC_MPEG2 | CUVID_CODEC_MPEG4 | CUVID_CODEC_VC1 => {
            if chroma_format == 1 && bit_depth_minus8 == 0 {
                let max_dim = if is_ada_or_newer { 4096 } else { 4096 };
                NvdecCapsOut {
                    is_supported: 1,
                    num_nvdecs,
                    output_format_mask: 0x01,
                    max_width: max_dim,
                    max_height: max_dim,
                    max_mb_count: (max_dim / 16) * (max_dim / 16),
                    min_width: 48,
                    min_height: 16,
                }
            } else {
                NvdecCapsOut::UNSUPPORTED
            }
        }
        CUVID_CODEC_JPEG => {
            if (chroma_format == 1 || chroma_format == 2 || chroma_format == 3)
                && bit_depth_minus8 == 0
            {
                let max_w = if is_ada_or_newer { 32_768 } else { 16_384 };
                let max_h = 16_384;
                NvdecCapsOut {
                    is_supported: 1,
                    num_nvdecs,
                    output_format_mask: 0x01,
                    max_width: max_w,
                    max_height: max_h,
                    max_mb_count: (max_w / 16) * (max_h / 16),
                    min_width: 64,
                    min_height: 64,
                }
            } else {
                NvdecCapsOut::UNSUPPORTED
            }
        }
        _ => NvdecCapsOut::UNSUPPORTED,
    }
}

/// FFI entry point for architecture-aware `cuvidGetDecoderCaps` in `gcl_nvcuvid.c`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_dec_arch_caps_rs(
    sm_major: u32,
    sm_minor: u32,
    codec_supported: i32,
    codec_type: i32,
    chroma_format: i32,
    bit_depth_minus8: u32,
    out: *mut NvdecCapsOut,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe {
        *out = dec_arch_caps(
            sm_major,
            sm_minor,
            codec_supported != 0,
            codec_type,
            chroma_format,
            bit_depth_minus8,
        );
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hevc_nal_header_parsing_and_classification() {
        // VPS = 32, layer=0, tid+1=1 -> b0 = 32<<1 = 0x40, b1 = 0x01
        let vps = HevcNalHeader::parse(&[0x40, 0x01]).unwrap();
        assert_eq!(vps.forbidden_zero_bit, 0);
        assert_eq!(vps.nal_unit_type, HEVC_NAL_VPS);
        assert_eq!(vps.nuh_layer_id, 0);
        assert_eq!(vps.nuh_temporal_id_plus1, 1);
        assert!(vps.is_param_set());
        assert!(!vps.is_vcl());
        assert_eq!(vps.to_bytes(), [0x40, 0x01]);

        // SPS = 33 (0x42, 0x01), PPS = 34 (0x44, 0x01)
        assert_eq!(HevcNalHeader::parse(&[0x42, 0x01]).unwrap().nal_unit_type, HEVC_NAL_SPS);
        assert_eq!(HevcNalHeader::parse(&[0x44, 0x01]).unwrap().nal_unit_type, HEVC_NAL_PPS);

        // IDR_W_RADL = 19 (0x26, 0x01), IDR_N_LP = 20 (0x28, 0x01)
        let idr_radl = HevcNalHeader::parse(&[0x26, 0x01]).unwrap();
        assert_eq!(idr_radl.nal_unit_type, HEVC_NAL_IDR_W_RADL);
        assert!(idr_radl.is_idr() && idr_radl.is_irap() && idr_radl.is_vcl() && idr_radl.is_reference_vcl());

        let idr_nlp = HevcNalHeader::parse(&[0x28, 0x01]).unwrap();
        assert_eq!(idr_nlp.nal_unit_type, HEVC_NAL_IDR_N_LP);
        assert!(idr_nlp.is_idr());

        // TRAIL_R = 1 (0x02, 0x01), TRAIL_N = 0 (0x00, 0x02 -> tid+1=2)
        let trail_r = HevcNalHeader::parse(&[0x02, 0x01]).unwrap();
        assert_eq!(trail_r.nal_unit_type, HEVC_NAL_TRAIL_R);
        assert!(trail_r.is_reference_vcl());
        let trail_n = HevcNalHeader::parse(&[0x00, 0x02]).unwrap();
        assert_eq!(trail_n.nal_unit_type, HEVC_NAL_TRAIL_N);
        assert!(!trail_n.is_reference_vcl());

        // Invalid headers: forbidden_zero_bit=1 or temporal_id_plus1=0
        assert!(HevcNalHeader::parse(&[0xC0, 0x01]).is_none());
        assert!(HevcNalHeader::parse(&[0x40, 0x00]).is_none());
        assert!(HevcNalHeader::parse(&[0x40]).is_none());
    }

    #[test]
    fn hevc_annexb_scanner_vps_sps_pps_idr_trail() {
        let stream: [u8; 29] = [
            0, 0, 0, 1, 0x40, 0x01, 0xAA, // VPS (len 3)
            0, 0, 0, 1, 0x42, 0x01, 0xBB, // SPS
            0, 0, 1, 0x44, 0x01, 0xCC,    // PPS (3-byte start code)
            0, 0, 1, 0x26, 0x01,          // IDR_W_RADL
            0, 0, 1, 0x02,                // truncated (only 1 byte after SC)
        ];
        let mut pos = 0;
        let mut types = [0u8; 4];
        let mut count = 0;
        while let Some((_sc, _ns, next, hdr)) = find_next_hevc_nal(&stream, pos) {
            types[count] = hdr.nal_unit_type;
            count += 1;
            pos = next;
        }
        assert_eq!(count, 4);
        assert_eq!(types, [HEVC_NAL_VPS, HEVC_NAL_SPS, HEVC_NAL_PPS, HEVC_NAL_IDR_W_RADL]);
    }

    #[test]
    fn dpb_poc_tracking_lru_eviction_and_idr_flush() {
        let mut dpb = HevcDpb::new(4);
        let s0 = dpb.flush_on_idr(0);
        assert_eq!(s0, 0);
        let s1 = dpb.alloc_slot(2, true, false);
        let s2 = dpb.alloc_slot(4, true, false);
        let s3 = dpb.alloc_slot(6, false, false); // non-ref B-frame
        assert_eq!((s1, s2, s3), (1, 2, 3));
        assert_eq!(dpb.active_count, 4);
        assert_eq!(dpb.active_ref_count(), 3);
        assert_eq!(dpb.find_by_poc(4), Some(2));

        // Next alloc prefers evicting the non-ref slot (slot 3)
        let s4 = dpb.alloc_slot(8, true, false);
        assert_eq!(s4, 3);
        assert_eq!(dpb.active_ref_count(), 4);

        // Touch slot 0 so slot 1 becomes the LRU short-term ref
        assert!(dpb.touch(0));
        let s5 = dpb.alloc_slot(10, true, false);
        assert_eq!(s5, 1);
        assert_eq!(dpb.find_by_poc(2), None);
        assert_eq!(dpb.find_by_poc(10), Some(1));

        // New IDR flushes all previous references
        let s_idr = dpb.flush_on_idr(0);
        assert_eq!(s_idr, 0);
        assert_eq!(dpb.active_count, 1);
        assert_eq!(dpb.find_by_poc(10), None);
    }

    #[test]
    fn surface_layout_nv12_vs_p010_p016_256b_aligned() {
        // 1080p 8-bit NV12: 1920 -> 2048 pitch (256-byte aligned), coded_h=1088
        let nv12_1080 = plan_hevc_surface_layout(1920, 1080, 1920, 1080, 0, SURFACE_FMT_NV12, 8).unwrap();
        assert_eq!(nv12_1080.bit_depth, 8);
        assert_eq!(nv12_1080.bytes_per_sample, 1);
        assert_eq!(nv12_1080.pitch_bytes, 2048);
        assert_eq!(nv12_1080.pitch_bytes % 256, 0);
        assert_eq!(nv12_1080.uv_plane_offset % 256, 0);
        assert_eq!(nv12_1080.y_plane_bytes, 2048 * 1088);
        assert_eq!(nv12_1080.uv_plane_bytes, 2048 * 544);
        assert_eq!(nv12_1080.total_surface_bytes, 2048 * 1632);

        // 1080p 10-bit P016: 1920*2 = 3840 -> already 256-byte aligned (15*256)
        let p016_1080 = plan_hevc_surface_layout(1920, 1080, 1920, 1080, 2, SURFACE_FMT_P016, 16).unwrap();
        assert_eq!(p016_1080.bit_depth, 10);
        assert_eq!(p016_1080.bytes_per_sample, 2);
        assert_eq!(p016_1080.pitch_bytes, 3840);
        assert_eq!(p016_1080.pitch_bytes % 256, 0);
        assert_eq!(p016_1080.total_surface_bytes, 3840 * 1632);

        // 4K 3840x2160 10-bit P010: 3840*2 = 7680 (30*256), coded_h=2160 (multiple of 16)
        let p010_4k = plan_hevc_surface_layout(3840, 2160, 3840, 2160, 2, SURFACE_FMT_P010, 16).unwrap();
        assert_eq!(p010_4k.coded_width, 3840);
        assert_eq!(p010_4k.coded_height, 2160);
        assert_eq!(p010_4k.pitch_bytes, 7680);
        assert_eq!(p010_4k.y_plane_bytes, 7680 * 2160);
        assert_eq!(p010_4k.uv_plane_offset, 7680 * 2160);
        assert_eq!(p010_4k.uv_plane_bytes, 7680 * 1080);
        assert_eq!(p010_4k.total_surface_bytes, 7680 * 3240);
    }

    #[test]
    fn hevc10_create_validation_and_caps() {
        assert_eq!(
            validate_hevc10_create_decoder(true, CUVID_CODEC_HEVC, 1, 2, SURFACE_FMT_P016, 3840, 2160),
            CUDA_SUCCESS
        );
        assert_eq!(
            validate_hevc10_create_decoder(true, CUVID_CODEC_HEVC, 1, 2, SURFACE_FMT_NV12, 3840, 2160),
            CUDA_ERROR_NOT_SUPPORTED
        );
        assert_eq!(
            validate_hevc10_create_decoder(true, CUVID_CODEC_H264, 1, 2, SURFACE_FMT_P016, 1920, 1080),
            CUDA_ERROR_NOT_SUPPORTED
        );
        assert_eq!(
            validate_hevc10_create_decoder(true, CUVID_CODEC_H264, 1, 0, SURFACE_FMT_NV12, 1920, 1080),
            CUDA_SUCCESS
        );
        assert_eq!(
            validate_hevc10_create_decoder(true, CUVID_CODEC_HEVC, 1, 2, SURFACE_FMT_P016, 8193, 2160),
            CUDA_ERROR_INVALID_VALUE
        );

        let caps = hevc10_runtime_dec_caps(true, CUVID_CODEC_HEVC, 1, 2);
        assert_eq!(caps.is_supported, 1);
        assert_eq!(caps.output_format_mask, 0x02);
        assert_eq!(caps.max_width, 8192);
        assert_eq!(caps.max_height, 8192);
        assert_eq!(caps.max_mb_count, 262_144);
    }

    #[test]
    fn resolve_studio_21_4k24_hevc10_to_h264_2pass_end_to_end() {
        // Exact DaVinci Resolve Studio 21 render profile:
        // Source: 4K 3840x2160 24fps H.265 Main 10 L5.1 (10-bit P016)
        // Output: H.264 Very Slow Two-Pass Full Res, Lookahead 16, Spatial AQ 8, Temporal AQ, Weighted Pred
        assert!(is_valid_hevc_main10_l51(3840, 2160, 2, HEVC_LEVEL_5_1_IDC));
        assert_eq!(
            validate_hevc10_create_decoder(true, CUVID_CODEC_HEVC, 1, 2, SURFACE_FMT_P016, 3840, 2160),
            CUDA_SUCCESS
        );
        let surf = plan_hevc_surface_layout(3840, 2160, 3840, 2160, 2, SURFACE_FMT_P016, 16).unwrap();
        assert_eq!(surf.pitch_bytes, 7680);
        assert_eq!(surf.min_dpb_surfaces, 16);

        let mut dpb = HevcDpb::new(16);
        let mut enc_cfg = crate::nvenc_2pass::Nvenc2PassConfig {
            multi_pass: crate::nvenc_2pass::MULTI_PASS_FULL_RES,
            rc_mode: crate::nvenc_2pass::RC_MODE_VBR,
            avg_bitrate: 45_000_000,
            max_bitrate: 60_000_000,
            vbv_buffer_size: 90_000_000,
            vbv_initial_delay: 67_500_000,
            gop_length: 48,
            frame_interval_p: 4,
            lookahead_depth: 16,
            enable_lookahead: 1,
            adaptive_bframes: 1,
            enable_spatial_aq: 1,
            aq_strength: 8,
            enable_temporal_aq: 1,
            enable_weighted_pred: 1,
            enable_non_ref_p: 0,
            strict_gop: 0,
            min_qp: 12,
            max_qp: 48,
        };
        assert!(crate::nvenc_2pass::validate_2pass_config(&enc_cfg));
        let mut rc = crate::nvenc_2pass::TwoPassRcState::init(&enc_cfg, 3840, 2160, 24, 1);
        let mut planner = crate::nvenc_2pass::LookaheadPlanner::new(&enc_cfg);

        // Decode 24 frames (1 second of 4K24 HEVC Main 10) into DPB and feed Lookahead -> Two-Pass RC
        for i in 0u64..24 {
            let slot = if i == 0 {
                dpb.flush_on_idr(0)
            } else {
                dpb.alloc_slot((i * 2) as i32, true, false)
            };
            assert!(slot >= 0 && slot < 16);
            assert!(planner.push(crate::nvenc_2pass::LookaheadEntry {
                display_order: i,
                pts: (i as i64) * 3750, // 90kHz / 24fps
                complexity_q8: 256 + ((i as u32 % 5) * 24),
                scene_cut_score: 0,
                motion_score: 40,
                force_idr: 0,
                _pad: 0,
            }));
        }

        let mut emitted = 0usize;
        let mut tmp = [crate::nvenc_2pass::PlannedFrame::EMPTY; 8];
        while planner.ready(true) {
            let n = planner.plan_next_minigop(true, &mut tmp);
            assert!(n > 0);
            for k in 0..n {
                let pf = tmp[k];
                let (budget, qp) = rc.plan_frame_qp(280, pf.pic_type);
                assert!(budget > 0);
                assert!(qp >= enc_cfg.min_qp as i32 && qp <= enc_cfg.max_qp as i32);
                rc.commit_frame(budget, 280, pf.pic_type == crate::nvenc_2pass::PIC_TYPE_IDR);
                emitted += 1;
            }
        }
        assert_eq!(emitted, 24);
        assert_eq!(rc.frames_encoded, 24);
        assert!(rc.vbv_fullness_bits <= rc.vbv_buffer_size);

        // Verify AQ strength upper bound check
        enc_cfg.aq_strength = 15;
        assert!(crate::nvenc_2pass::validate_2pass_config(&enc_cfg));
    }

    #[test]
    fn hevc10_4k24_p010_dpb_and_pitch_alignment() {
        let lay = plan_hevc_surface_layout(3840, 2160, 3840, 2160, 2, SURFACE_FMT_P010, 16).unwrap();
        assert_eq!(lay.pitch_bytes, 7680);
        assert_eq!(lay.pitch_bytes % GPU_PITCH_ALIGN, 0);
        assert_eq!(lay.uv_plane_offset, 7680 * 2160);
        assert_eq!(lay.total_surface_bytes, 7680 * 3240);

        let mut dpb = HevcDpb::new(16);
        assert_eq!(dpb.flush_on_idr(0), 0);
        for f in 1..24 {
            let slot = dpb.alloc_slot(f * 2, true, false);
            assert!((0..16).contains(&slot));
        }
        assert_eq!(dpb.active_count, 16);
        // Verify 24..=32 surface requests and 10-bit -> NV12 layout
        let lay24 = plan_hevc_surface_layout(3840, 2160, 3840, 2160, 2, SURFACE_FMT_P016, 24).unwrap();
        assert_eq!(lay24.min_dpb_surfaces, 24);
        assert_eq!(lay24.pitch_bytes, 7680);
        let lay32 = plan_hevc_surface_layout(3840, 2160, 3840, 2160, 2, SURFACE_FMT_P016, 32).unwrap();
        assert_eq!(lay32.min_dpb_surfaces, 32);
        let lay_nv12 = plan_hevc_surface_layout(3840, 2160, 3840, 2160, 2, SURFACE_FMT_NV12, 24).unwrap();
        assert_eq!(lay_nv12.bytes_per_sample, 1);
        assert_eq!(lay_nv12.pitch_bytes, 3840);
        assert_eq!(lay_nv12.min_dpb_surfaces, 24);
    }

    #[test]
    fn dec_arch_caps_universal_across_gpu_families() {
        // H.264 8/10-bit 4:2:0 & 4:2:2 up to 4096x4096
        let h264_10_422 = dec_arch_caps(8, 6, true, CUVID_CODEC_H264, 2, 2);
        assert_eq!(h264_10_422.is_supported, 1);
        assert_eq!(h264_10_422.output_format_mask, 0x02);
        assert_eq!(h264_10_422.max_width, 4096);
        assert_eq!(h264_10_422.max_height, 4096);

        // HEVC 8/10/12-bit 4:2:0/4:2:2/4:4:4 up to 8192x8192
        for chroma in [1, 2, 3] {
            for bd in [0, 2, 4] {
                let c = dec_arch_caps(12, 0, true, CUVID_CODEC_HEVC, chroma, bd);
                assert_eq!(c.is_supported, 1);
                assert_eq!(c.num_nvdecs, 2); // Blackwell
                assert_eq!(c.max_width, 8192);
                assert_eq!(c.max_height, 8192);
                assert_eq!(c.output_format_mask, if bd == 0 { 0x01 } else { 0x02 });
            }
        }

        // VP9 & AV1 8/10-bit 4:2:0 up to 8192x8192
        for codec in [CUVID_CODEC_VP9, CUVID_CODEC_AV1] {
            let c8 = dec_arch_caps(8, 9, true, codec, 1, 0);
            let c10 = dec_arch_caps(9, 0, true, codec, 1, 2);
            assert_eq!(c8.is_supported, 1);
            assert_eq!(c8.max_width, 8192);
            assert_eq!(c8.output_format_mask, 0x01);
            assert_eq!(c10.is_supported, 1);
            assert_eq!(c10.num_nvdecs, 7); // Hopper
            assert_eq!(c10.output_format_mask, 0x02);
        }

        // JPEG scales dynamically on Ada/Blackwell vs Turing/Ampere
        assert_eq!(dec_arch_caps(7, 5, true, CUVID_CODEC_JPEG, 1, 0).max_width, 16_384);
        assert_eq!(dec_arch_caps(8, 9, true, CUVID_CODEC_JPEG, 1, 0).max_width, 32_768);
        assert_eq!(dec_arch_caps(12, 0, true, CUVID_CODEC_MPEG2, 1, 0).max_width, 4096);
    }
}
