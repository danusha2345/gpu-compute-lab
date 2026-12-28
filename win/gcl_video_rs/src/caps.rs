//! Universal Turing..Blackwell NVENC & NVDEC hardware capability tables (`no_std`).
//!
//! Covers NVIDIA GPU architectures from Turing (sm_75) through Blackwell (sm_100/sm_120)
//! for H.264, HEVC, AV1, and VP9, plus GCL's active runtime decoder capability responder.

/// Supported NVIDIA GPU video-engine architecture generations (Turing through Blackwell).
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuArch {
    /// Turing (TU10x/TU11x, sm_75) — 7th-gen NVENC, 4th-gen NVDEC (no AV1).
    Turing = 75,
    /// Ampere (GA10x, sm_80/sm_86/sm_87) — 7th-gen NVENC, 5th-gen NVDEC (adds AV1 decode).
    Ampere = 86,
    /// Ada Lovelace (AD10x, sm_89) — 8th-gen NVENC (adds AV1 encode), 5th-gen NVDEC.
    Ada = 89,
    /// Hopper (GH100, sm_90) — compute/datacenter GPU with 7x NVDEC (H.264/HEVC/AV1/VP9) and 0 NVENC.
    Hopper = 90,
    /// Blackwell (GB10x/GB20x, sm_100/sm_120) — 9th-gen NVENC (adds 4:2:2 10-bit), 6th-gen NVDEC (adds 4:2:2 10-bit).
    Blackwell = 120,
}

impl GpuArch {
    /// Maps a CUDA compute capability `(sm_major, sm_minor)` to its video-engine generation.
    pub const fn from_sm(sm_major: u32, sm_minor: u32) -> Option<Self> {
        match (sm_major, sm_minor) {
            (7, 5) => Some(Self::Turing),
            (8, 0) | (8, 6) | (8, 7) => Some(Self::Ampere),
            (8, 9) => Some(Self::Ada),
            (9, 0) => Some(Self::Hopper),
            (10, _) | (12, _) => Some(Self::Blackwell),
            _ => None,
        }
    }
}

/// Video codec identifier aligned with `cudaVideoCodec` / GCL codec indices.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoCodec {
    H264 = 4,
    Hevc = 8,
    Vp9 = 9,
    Av1 = 11,
}

impl VideoCodec {
    /// Converts a `cudaVideoCodec` integer (`4=H264, 8=HEVC, 9=VP9, 11=AV1`).
    pub const fn from_cuvid(code: i32) -> Option<Self> {
        match code {
            4 => Some(Self::H264),
            8 => Some(Self::Hevc),
            9 => Some(Self::Vp9),
            11 => Some(Self::Av1),
            _ => None,
        }
    }

    /// Converts an NVENC internal codec index (`0=H264, 1=HEVC, 2=AV1`).
    pub const fn from_nvenc_idx(idx: i32) -> Option<Self> {
        match idx {
            0 => Some(Self::H264),
            1 => Some(Self::Hevc),
            2 => Some(Self::Av1),
            _ => None,
        }
    }
}

/// Chroma subsampling format aligned with `cudaVideoChromaFormat`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChromaFormat {
    Monochrome = 0,
    Yuv420 = 1,
    Yuv422 = 2,
    Yuv444 = 3,
}

impl ChromaFormat {
    pub const fn from_cuvid(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Monochrome),
            1 => Some(Self::Yuv420),
            2 => Some(Self::Yuv422),
            3 => Some(Self::Yuv444),
            _ => None,
        }
    }
}

/// Hardware NVENC capability descriptor for a `(GpuArch, VideoCodec)` pair.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NvencArchCaps {
    pub supported: u8,
    pub max_bframes: u8,
    pub supports_10bit: u8,
    pub supports_422: u8,
    pub supports_444: u8,
    pub supports_lossless: u8,
    pub _pad: [u8; 2],
    pub min_width: u32,
    pub min_height: u32,
    pub max_width: u32,
    pub max_height: u32,
    pub max_mb_per_frame: u32,
}

impl NvencArchCaps {
    pub const UNSUPPORTED: Self = Self {
        supported: 0,
        max_bframes: 0,
        supports_10bit: 0,
        supports_422: 0,
        supports_444: 0,
        supports_lossless: 0,
        _pad: [0; 2],
        min_width: 0,
        min_height: 0,
        max_width: 0,
        max_height: 0,
        max_mb_per_frame: 0,
    };
}

/// Hardware NVDEC capability descriptor for a `(GpuArch, VideoCodec, ChromaFormat, bit_depth_minus8)` query.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NvdecCapsOut {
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
    assert!(core::mem::size_of::<NvdecCapsOut>() == 20);
};

impl NvdecCapsOut {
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

/// Returns the universal Turing..Blackwell NVENC hardware capability profile.
pub const fn nvenc_arch_caps(arch: GpuArch, codec: VideoCodec) -> NvencArchCaps {
    // Hopper (GH100, sm_90) is a compute/decode-only datacenter GPU with 0 NVENC engines.
    if matches!(arch, GpuArch::Hopper) {
        return NvencArchCaps::UNSUPPORTED;
    }
    let is_blackwell = matches!(arch, GpuArch::Blackwell);
    match codec {
        VideoCodec::H264 => NvencArchCaps {
            supported: 1,
            max_bframes: 4,
            supports_10bit: 0,
            supports_422: if is_blackwell { 1 } else { 0 },
            supports_444: 1,
            supports_lossless: 1,
            _pad: [0; 2],
            min_width: 145,
            min_height: 49,
            max_width: 4096,
            max_height: 4096,
            max_mb_per_frame: 65_536,
        },
        VideoCodec::Hevc => NvencArchCaps {
            supported: 1,
            max_bframes: 4,
            supports_10bit: 1,
            supports_422: if is_blackwell { 1 } else { 0 },
            supports_444: 1,
            supports_lossless: 1,
            _pad: [0; 2],
            min_width: 145,
            min_height: 49,
            max_width: 8192,
            max_height: 8192,
            max_mb_per_frame: 262_144,
        },
        VideoCodec::Av1 => match arch {
            GpuArch::Ada => NvencArchCaps {
                supported: 1,
                max_bframes: 4,
                supports_10bit: 1,
                supports_422: 0,
                supports_444: 0,
                supports_lossless: 0,
                _pad: [0; 2],
                min_width: 128,
                min_height: 128,
                max_width: 8192,
                max_height: 8192,
                max_mb_per_frame: 262_144,
            },
            GpuArch::Blackwell => NvencArchCaps {
                supported: 1,
                max_bframes: 4,
                supports_10bit: 1,
                supports_422: 1,
                supports_444: 1,
                supports_lossless: 0,
                _pad: [0; 2],
                min_width: 128,
                min_height: 128,
                max_width: 8192,
                max_height: 8192,
                max_mb_per_frame: 262_144,
            },
            GpuArch::Turing | GpuArch::Ampere | GpuArch::Hopper => NvencArchCaps::UNSUPPORTED,
        },
        VideoCodec::Vp9 => NvencArchCaps::UNSUPPORTED,
    }
}

/// Queries a single `NV_ENC_CAPS` value against universal Turing..Blackwell hardware tables.
pub const fn query_nvenc_arch_cap(arch: GpuArch, codec: VideoCodec, cap_id: u32) -> i32 {
    let c = nvenc_arch_caps(arch, codec);
    if c.supported == 0 {
        return 0;
    }
    match cap_id {
        0 => c.max_bframes as i32,     // NV_ENC_CAPS_NUM_MAX_BFRAMES
        1 => 0x07,                     // NV_ENC_CAPS_SUPPORTED_RATECONTROL_MODES (CONSTQP|VBR|CBR)
        5 => c.supports_lossless as i32, // NV_ENC_CAPS_SUPPORT_LOSSLESS_ENCODE
        16 => c.max_width as i32,      // NV_ENC_CAPS_WIDTH_MAX
        17 => c.max_height as i32,     // NV_ENC_CAPS_HEIGHT_MAX
        19 => c.supports_444 as i32,   // NV_ENC_CAPS_SUPPORT_YUV444_ENCODE
        20 => c.supports_10bit as i32, // NV_ENC_CAPS_SUPPORT_10BIT_ENCODE
        31 => c.max_mb_per_frame as i32, // NV_ENC_CAPS_NUM_MAX_MB_PER_FRAME
        45 => c.min_width as i32,      // NV_ENC_CAPS_WIDTH_MIN
        46 => c.min_height as i32,     // NV_ENC_CAPS_HEIGHT_MIN
        52 => c.supports_422 as i32,   // NV_ENC_CAPS_SUPPORT_YUV422_ENCODE (Blackwell+)
        _ => 0,
    }
}

/// Returns universal Turing..Blackwell NVDEC hardware capabilities for a given query.
pub const fn query_nvdec_arch_caps(
    arch: GpuArch,
    codec: VideoCodec,
    chroma: ChromaFormat,
    bit_depth_minus8: u32,
) -> NvdecCapsOut {
    let is_blackwell = matches!(arch, GpuArch::Blackwell);
    let num_nvdecs: u8 = match arch {
        GpuArch::Hopper => 7,
        GpuArch::Blackwell => 2,
        GpuArch::Turing | GpuArch::Ampere | GpuArch::Ada => 1,
    };

    match codec {
        VideoCodec::H264 => {
            let ok = match chroma {
                ChromaFormat::Yuv420 => bit_depth_minus8 == 0,
                ChromaFormat::Yuv422 => is_blackwell && (bit_depth_minus8 == 0 || bit_depth_minus8 == 2),
                ChromaFormat::Monochrome | ChromaFormat::Yuv444 => false,
            };
            if !ok {
                return NvdecCapsOut::UNSUPPORTED;
            }
            let mask: u16 = if bit_depth_minus8 == 0 { 0x01 } else { 0x02 }; // NV12 or P016
            NvdecCapsOut {
                is_supported: 1,
                num_nvdecs,
                output_format_mask: mask,
                max_width: 4096,
                max_height: 4096,
                max_mb_count: 65_536,
                min_width: 48,
                min_height: 16,
            }
        }
        VideoCodec::Hevc => {
            let ok = match chroma {
                ChromaFormat::Yuv420 | ChromaFormat::Yuv444 => {
                    bit_depth_minus8 == 0 || bit_depth_minus8 == 2 || bit_depth_minus8 == 4
                }
                ChromaFormat::Yuv422 => {
                    is_blackwell && (bit_depth_minus8 == 0 || bit_depth_minus8 == 2)
                }
                ChromaFormat::Monochrome => false,
            };
            if !ok {
                return NvdecCapsOut::UNSUPPORTED;
            }
            let mask: u16 = match chroma {
                ChromaFormat::Yuv444 => if bit_depth_minus8 == 0 { 0x04 } else { 0x08 },
                _ => if bit_depth_minus8 == 0 { 0x01 } else { 0x02 },
            };
            NvdecCapsOut {
                is_supported: 1,
                num_nvdecs,
                output_format_mask: mask,
                max_width: 8192,
                max_height: 8192,
                max_mb_count: 262_144,
                min_width: 144,
                min_height: 144,
            }
        }
        VideoCodec::Av1 => {
            // Turing (4th-gen NVDEC) does not support AV1 decode; Ampere+ (5th/6th-gen) does.
            if matches!(arch, GpuArch::Turing) {
                return NvdecCapsOut::UNSUPPORTED;
            }
            let ok = matches!(chroma, ChromaFormat::Yuv420)
                && (bit_depth_minus8 == 0 || bit_depth_minus8 == 2);
            if !ok {
                return NvdecCapsOut::UNSUPPORTED;
            }
            let mask: u16 = if bit_depth_minus8 == 0 { 0x01 } else { 0x02 };
            NvdecCapsOut {
                is_supported: 1,
                num_nvdecs,
                output_format_mask: mask,
                max_width: 8192,
                max_height: 8192,
                max_mb_count: 262_144,
                min_width: 128,
                min_height: 128,
            }
        }
        VideoCodec::Vp9 => {
            let ok = matches!(chroma, ChromaFormat::Yuv420)
                && (bit_depth_minus8 == 0 || bit_depth_minus8 == 2 || bit_depth_minus8 == 4);
            if !ok {
                return NvdecCapsOut::UNSUPPORTED;
            }
            let mask: u16 = if bit_depth_minus8 == 0 { 0x01 } else { 0x02 };
            NvdecCapsOut {
                is_supported: 1,
                num_nvdecs,
                output_format_mask: mask,
                max_width: 8192,
                max_height: 8192,
                max_mb_count: 262_144,
                min_width: 128,
                min_height: 128,
            }
        }
    }
}

/// Computes GCL's active `cuvidGetDecoderCaps` response (8-bit 4:2:0 NV12, 16..4096).
pub const fn gcl_runtime_dec_caps(
    codec_supported: bool,
    chroma_format: i32,
    bit_depth_minus8: u32,
) -> NvdecCapsOut {
    if codec_supported && chroma_format == 1 && bit_depth_minus8 == 0 {
        NvdecCapsOut {
            is_supported: 1,
            num_nvdecs: 1,
            output_format_mask: 1, // NV12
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sm_to_arch_mapping() {
        assert_eq!(GpuArch::from_sm(7, 5), Some(GpuArch::Turing));
        assert_eq!(GpuArch::from_sm(8, 0), Some(GpuArch::Ampere));
        assert_eq!(GpuArch::from_sm(8, 6), Some(GpuArch::Ampere));
        assert_eq!(GpuArch::from_sm(8, 7), Some(GpuArch::Ampere));
        assert_eq!(GpuArch::from_sm(8, 9), Some(GpuArch::Ada));
        assert_eq!(GpuArch::from_sm(9, 0), Some(GpuArch::Hopper));
        assert_eq!(GpuArch::from_sm(10, 0), Some(GpuArch::Blackwell));
        assert_eq!(GpuArch::from_sm(12, 0), Some(GpuArch::Blackwell));
        assert_eq!(GpuArch::from_sm(7, 0), None);
        assert_eq!(GpuArch::from_sm(6, 1), None);
    }

    #[test]
    fn nvenc_caps_turing_through_blackwell() {
        // Turing: H.264 + HEVC (10-bit, 4:4:4, 4 B-frames), no AV1, no 4:2:2
        let t_h264 = nvenc_arch_caps(GpuArch::Turing, VideoCodec::H264);
        assert_eq!(t_h264.supported, 1);
        assert_eq!(t_h264.max_width, 4096);
        assert_eq!(t_h264.max_bframes, 4);
        assert_eq!(t_h264.supports_10bit, 0);
        assert_eq!(t_h264.supports_422, 0);
        assert_eq!(t_h264.supports_444, 1);
        let t_hevc = nvenc_arch_caps(GpuArch::Turing, VideoCodec::Hevc);
        assert_eq!(t_hevc.supported, 1);
        assert_eq!(t_hevc.max_width, 8192);
        assert_eq!(t_hevc.supports_10bit, 1);
        assert_eq!(nvenc_arch_caps(GpuArch::Turing, VideoCodec::Av1).supported, 0);

        // Ampere: same NVENC generation as Turing (no AV1 encode)
        assert_eq!(nvenc_arch_caps(GpuArch::Ampere, VideoCodec::H264).supported, 1);
        assert_eq!(nvenc_arch_caps(GpuArch::Ampere, VideoCodec::Hevc).supports_10bit, 1);
        assert_eq!(nvenc_arch_caps(GpuArch::Ampere, VideoCodec::Av1).supported, 0);

        // Ada: adds 8th-gen NVENC AV1 (8K, 10-bit, 4 B-frames, 4:2:0 only)
        let ada_av1 = nvenc_arch_caps(GpuArch::Ada, VideoCodec::Av1);
        assert_eq!(ada_av1.supported, 1);
        assert_eq!(ada_av1.max_width, 8192);
        assert_eq!(ada_av1.max_bframes, 4);
        assert_eq!(ada_av1.supports_10bit, 1);
        assert_eq!(ada_av1.supports_422, 0);
        assert_eq!(ada_av1.supports_444, 0);

        // Hopper (H100): 0 NVENC engines
        for codec in [VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Av1] {
            assert_eq!(nvenc_arch_caps(GpuArch::Hopper, codec), NvencArchCaps::UNSUPPORTED);
            assert_eq!(query_nvenc_arch_cap(GpuArch::Hopper, codec, 16), 0);
        }

        // Blackwell: 9th-gen NVENC adds 4:2:2 10-bit across H.264/HEVC/AV1 and AV1 4:4:4
        let bw_h264 = nvenc_arch_caps(GpuArch::Blackwell, VideoCodec::H264);
        assert_eq!(bw_h264.supports_422, 1);
        let bw_hevc = nvenc_arch_caps(GpuArch::Blackwell, VideoCodec::Hevc);
        assert_eq!(bw_hevc.supports_422, 1);
        assert_eq!(bw_hevc.supports_10bit, 1);
        let bw_av1 = nvenc_arch_caps(GpuArch::Blackwell, VideoCodec::Av1);
        assert_eq!(bw_av1.supported, 1);
        assert_eq!(bw_av1.supports_422, 1);
        assert_eq!(bw_av1.supports_444, 1);
        assert_eq!(query_nvenc_arch_cap(GpuArch::Blackwell, VideoCodec::Av1, 52), 1);
        assert_eq!(query_nvenc_arch_cap(GpuArch::Ada, VideoCodec::Av1, 52), 0);
        assert_eq!(query_nvenc_arch_cap(GpuArch::Ada, VideoCodec::Hevc, 16), 8192);
        assert_eq!(query_nvenc_arch_cap(GpuArch::Ada, VideoCodec::Hevc, 20), 1);
        assert_eq!(query_nvenc_arch_cap(GpuArch::Ada, VideoCodec::Vp9, 16), 0);
    }

    #[test]
    fn nvdec_caps_turing_through_blackwell() {
        // Turing: H.264/HEVC/VP9 supported, AV1 NOT supported
        assert_eq!(query_nvdec_arch_caps(GpuArch::Turing, VideoCodec::H264, ChromaFormat::Yuv420, 0).is_supported, 1);
        assert_eq!(query_nvdec_arch_caps(GpuArch::Turing, VideoCodec::H264, ChromaFormat::Yuv420, 2).is_supported, 0);
        assert_eq!(query_nvdec_arch_caps(GpuArch::Turing, VideoCodec::Hevc, ChromaFormat::Yuv444, 4).is_supported, 1);
        assert_eq!(query_nvdec_arch_caps(GpuArch::Turing, VideoCodec::Av1, ChromaFormat::Yuv420, 0).is_supported, 0);
        assert_eq!(query_nvdec_arch_caps(GpuArch::Turing, VideoCodec::Vp9, ChromaFormat::Yuv420, 2).is_supported, 1);

        // Ampere & Ada: AV1 8/10-bit 4:2:0 decode supported, 12-bit & 4:2:2 not
        for arch in [GpuArch::Ampere, GpuArch::Ada] {
            let av1_8 = query_nvdec_arch_caps(arch, VideoCodec::Av1, ChromaFormat::Yuv420, 0);
            assert_eq!(av1_8.is_supported, 1);
            assert_eq!(av1_8.max_width, 8192);
            assert_eq!(av1_8.output_format_mask, 1);
            let av1_10 = query_nvdec_arch_caps(arch, VideoCodec::Av1, ChromaFormat::Yuv420, 2);
            assert_eq!(av1_10.is_supported, 1);
            assert_eq!(av1_10.output_format_mask, 2);
            assert_eq!(query_nvdec_arch_caps(arch, VideoCodec::Av1, ChromaFormat::Yuv420, 4).is_supported, 0);
            assert_eq!(query_nvdec_arch_caps(arch, VideoCodec::Hevc, ChromaFormat::Yuv422, 2).is_supported, 0);
        }

        // Hopper: 7 NVDECs with AV1/HEVC/H.264/VP9
        let h_av1 = query_nvdec_arch_caps(GpuArch::Hopper, VideoCodec::Av1, ChromaFormat::Yuv420, 2);
        assert_eq!(h_av1.is_supported, 1);
        assert_eq!(h_av1.num_nvdecs, 7);

        // Blackwell: 2 NVDECs, adds 4:2:2 8/10-bit H.264 & HEVC decode
        let bw_h264_422 = query_nvdec_arch_caps(GpuArch::Blackwell, VideoCodec::H264, ChromaFormat::Yuv422, 2);
        assert_eq!(bw_h264_422.is_supported, 1);
        assert_eq!(bw_h264_422.num_nvdecs, 2);
        assert_eq!(bw_h264_422.output_format_mask, 2);
        let bw_hevc_422 = query_nvdec_arch_caps(GpuArch::Blackwell, VideoCodec::Hevc, ChromaFormat::Yuv422, 0);
        assert_eq!(bw_hevc_422.is_supported, 1);
        assert_eq!(query_nvdec_arch_caps(GpuArch::Blackwell, VideoCodec::Hevc, ChromaFormat::Monochrome, 0).is_supported, 0);
    }

    #[test]
    fn gcl_runtime_decoder_caps() {
        let ok = gcl_runtime_dec_caps(true, 1, 0);
        assert_eq!(ok.is_supported, 1);
        assert_eq!(ok.num_nvdecs, 1);
        assert_eq!(ok.output_format_mask, 1);
        assert_eq!(ok.max_width, 4096);
        assert_eq!(ok.max_height, 4096);
        assert_eq!(ok.max_mb_count, 65_536);
        assert_eq!(ok.min_width, 16);
        assert_eq!(ok.min_height, 16);

        assert_eq!(gcl_runtime_dec_caps(false, 1, 0), NvdecCapsOut::UNSUPPORTED);
        assert_eq!(gcl_runtime_dec_caps(true, 3, 0), NvdecCapsOut::UNSUPPORTED);
        assert_eq!(gcl_runtime_dec_caps(true, 1, 2), NvdecCapsOut::UNSUPPORTED);
    }
}
