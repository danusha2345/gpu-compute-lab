//! Pure `no_std` NVENC rate-control, preset config, and dimension validation helpers.
//!
//! Mirrors `win/gcl_kmdf/gcl_nvenc.c` lines 466–556 and 726–732 bit-for-bit.

/// Decoded NVENC config fields returned by `parse_enc_config`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncCfgOut {
    pub gop_len: u32,
    pub rc_mode: u32,
    pub avg_bitrate: u32,
    pub qp_intra: i32,
    pub qp_inter_p: i32,
    pub qp: i32,
}

const _: () = {
    assert!(core::mem::size_of::<EncCfgOut>() == 24);
};

const fn guid_bytes(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> [u8; 16] {
    let b1 = d1.to_le_bytes();
    let b2 = d2.to_le_bytes();
    let b3 = d3.to_le_bytes();
    [
        b1[0], b1[1], b1[2], b1[3], b2[0], b2[1], b3[0], b3[1], d4[0], d4[1], d4[2], d4[3], d4[4],
        d4[5], d4[6], d4[7],
    ]
}

pub const GUID_ZERO: [u8; 16] = [0u8; 16];
pub const GUID_AUTO_PROFILE: [u8; 16] =
    guid_bytes(0xbfd6_f8e7, 0x233c, 0x4341, [0x8b, 0x3e, 0x48, 0x18, 0x52, 0x38, 0x03, 0xf4]);
pub const GUID_H264: [u8; 16] =
    guid_bytes(0x6bc8_2762, 0x4e63, 0x4ca4, [0xaa, 0x85, 0x1e, 0x50, 0xf3, 0x21, 0xf6, 0xbf]);
pub const GUID_H264_BASE: [u8; 16] =
    guid_bytes(0x0727_bcaa, 0x78c4, 0x4c83, [0x8c, 0x2f, 0xef, 0x3d, 0xff, 0x26, 0x7c, 0x6a]);
pub const GUID_H264_MAIN: [u8; 16] =
    guid_bytes(0x60b5_c1d4, 0x67fe, 0x4790, [0x94, 0xd5, 0xc4, 0x72, 0x6d, 0x7b, 0x6e, 0x6d]);
pub const GUID_H264_HIGH: [u8; 16] =
    guid_bytes(0xe7cb_c309, 0x4f7a, 0x4b89, [0xaf, 0x2a, 0xd5, 0x37, 0xc9, 0x2b, 0xe3, 0x10]);
pub const GUID_HEVC: [u8; 16] =
    guid_bytes(0x790c_dc88, 0x4522, 0x4d7b, [0x94, 0x25, 0xbd, 0xa9, 0x97, 0x5f, 0x76, 0x03]);
pub const GUID_HEVC_MAIN: [u8; 16] =
    guid_bytes(0xb514_c39a, 0xb55b, 0x40fa, [0x87, 0x8f, 0xf1, 0x25, 0x3b, 0x4d, 0xfd, 0xec]);
pub const GUID_HEVC_M10: [u8; 16] =
    guid_bytes(0xfa4d_2b6c, 0x3a5b, 0x411a, [0x80, 0x18, 0x0a, 0x3f, 0x5e, 0x3c, 0x9b, 0xe5]);
pub const GUID_AV1: [u8; 16] =
    guid_bytes(0x0a35_2289, 0x0aa7, 0x4759, [0x86, 0x2d, 0x5d, 0x15, 0xcd, 0x16, 0xd2, 0x54]);
pub const GUID_AV1_MAIN: [u8; 16] =
    guid_bytes(0x5f2a_39f5, 0xf14e, 0x4f95, [0x9a, 0x9e, 0xb7, 0x6d, 0x56, 0x8f, 0xcf, 0x97]);

/// `NV_ENC_PRESET_P1_GUID` .. `NV_ENC_PRESET_P7_GUID`.
pub const PRESET_GUIDS: [[u8; 16]; 7] = [
    guid_bytes(0xfc0a_8d3e, 0x45f8, 0x4cf8, [0x80, 0xc7, 0x29, 0x88, 0x71, 0x59, 0x0e, 0xbf]),
    guid_bytes(0xf581_cfb8, 0x88d6, 0x4381, [0x93, 0xf0, 0xdf, 0x13, 0xf9, 0xc2, 0x7d, 0xab]),
    guid_bytes(0x3685_0110, 0x3a07, 0x441f, [0x94, 0xd5, 0x36, 0x70, 0x63, 0x1f, 0x91, 0xf6]),
    guid_bytes(0x90a7_b826, 0xdf06, 0x4862, [0xb9, 0xd2, 0xcd, 0x6d, 0x73, 0xa0, 0x86, 0x81]),
    guid_bytes(0x21c6_e6b4, 0x297a, 0x4cba, [0x99, 0x8f, 0xb6, 0xcb, 0xde, 0x72, 0xad, 0xe3]),
    guid_bytes(0x8e75_c279, 0x6299, 0x4ab6, [0x83, 0x02, 0x0b, 0x21, 0x5a, 0x33, 0x5c, 0xf5]),
    guid_bytes(0x8484_8c12, 0x6f71, 0x4c13, [0x93, 0x1b, 0x53, 0xe2, 0x83, 0xf5, 0x79, 0x74]),
];

pub const INPUT_FORMATS: [i32; 5] = [0x1, 0x10, 0x100, 0x0100_0000, 0x1000_0000];

/// Returns the number of exposed NVENC codec GUIDs (`1` for H.264 + optional HEVC/AV1).
#[inline]
pub const fn codec_guid_count(av_mask: i32) -> u32 {
    1 + (((av_mask & 2) != 0) as u32) + (((av_mask & 4) != 0) as u32)
}

/// Fills supported codec GUIDs into `out` and returns the number written (capped by `out.len()`).
pub fn fill_codec_guids(av_mask: i32, out: &mut [[u8; 16]]) -> u32 {
    let all = [GUID_H264, GUID_HEVC, GUID_AV1];
    let mut n = 0usize;
    for g in &all {
        if n >= out.len() {
            break;
        }
        if classify_codec_guid(g, true, av_mask) >= 0 {
            out[n] = *g;
            n += 1;
        }
    }
    n as u32
}

/// Returns the number of exposed profile GUIDs for `codec` (`3` for H.264, `1` for HEVC/AV1).
#[inline]
pub const fn profile_guid_count(codec: i32) -> u32 {
    if codec == 0 { 3 } else { 1 }
}

/// Fills supported profile GUIDs for `codec` into `out` and returns total profile count.
pub fn fill_profile_guids(codec: i32, out: &mut [[u8; 16]]) -> u32 {
    if codec == 0 {
        let h264_profiles = [GUID_H264_BASE, GUID_H264_MAIN, GUID_H264_HIGH];
        let n = out.len().min(h264_profiles.len());
        out[..n].copy_from_slice(&h264_profiles[..n]);
        return h264_profiles.len() as u32;
    }
    if !out.is_empty() {
        out[0] = *profile_guid_for_codec(codec);
    }
    1
}

/// Fills `NV_ENC_PRESET_P1..P7` GUIDs into `out` and returns total preset count (`7`).
pub fn fill_preset_guids(out: &mut [[u8; 16]]) -> u32 {
    let n = out.len().min(PRESET_GUIDS.len());
    out[..n].copy_from_slice(&PRESET_GUIDS[..n]);
    PRESET_GUIDS.len() as u32
}

/// Returns `true` if `guid` matches any of `NV_ENC_PRESET_P1..P7_GUID`.
pub fn is_valid_preset_guid(guid: &[u8; 16]) -> bool {
    PRESET_GUIDS.iter().any(|p| p == guid)
}

/// Classifies an `NV_ENC_INITIALIZE_PARAMS.encodeGUID` (treating all-zero as H.264 `0`).
pub fn classify_init_codec_guid(guid: &[u8; 16], has_encoder: bool, av_mask: i32) -> i32 {
    if *guid == GUID_ZERO {
        return 0;
    }
    classify_codec_guid(guid, has_encoder, av_mask)
}

/// Classifies an NVENC codec GUID (`0=H264`, `1=HEVC`, `2=AV1`, `-1=unsupported`) given `av_mask`.
pub fn classify_codec_guid(guid: &[u8; 16], has_encoder: bool, av_mask: i32) -> i32 {
    if *guid == GUID_H264 {
        return 0;
    }
    if !has_encoder {
        return -1;
    }
    if (av_mask & 2) != 0 && *guid == GUID_HEVC {
        return 1;
    }
    if (av_mask & 4) != 0 && *guid == GUID_AV1 {
        return 2;
    }
    -1
}

/// Returns the canonical profile GUID for `codec` (`0=H264_BASE`, `1=HEVC_MAIN`, `2=AV1_MAIN`).
#[inline]
pub const fn profile_guid_for_codec(codec: i32) -> &'static [u8; 16] {
    match codec {
        1 => &GUID_HEVC_MAIN,
        2 => &GUID_AV1_MAIN,
        _ => &GUID_H264_BASE,
    }
}

/// Populates supported `NV_ENC_BUFFER_FORMAT` entries and returns total format count (`5`).
pub fn fill_input_formats(out: &mut [i32]) -> u32 {
    let n = out.len().min(INPUT_FORMATS.len());
    out[..n].copy_from_slice(&INPUT_FORMATS[..n]);
    INPUT_FORMATS.len() as u32
}

/// Evaluates `NV_ENC_CAPS` queries (`gcl_nvEncGetEncodeCaps`) for `codec` (`0=H264`, `1/2=CPU HEVC/AV1`).
pub const fn query_encode_caps(codec: i32, cap_id: u32) -> i32 {
    if codec != 0 {
        return match cap_id {
            1 => 1,
            16 | 17 => 4096,
            31 => 65_536,
            45 | 46 => 64,
            _ => 0,
        };
    }
    match cap_id {
        0 => 4,          // NV_ENC_CAPS_NUM_MAX_BFRAMES
        1 => 0x07,       // NV_ENC_CAPS_SUPPORTED_RATECONTROL_MODES (CONSTQP | VBR | CBR)
        5 | 6 | 7 | 8 | 19 | 20 | 21 | 22 | 24 | 26 | 27 | 30 | 37 | 38 | 41 | 47 | 49 | 56 => 1,
        13 => 51,        // NV_ENC_CAPS_LEVEL_MAX (Level 5.1)
        14 => 10,        // NV_ENC_CAPS_LEVEL_MIN (Level 1.0)
        16 | 17 => 4096, // NV_ENC_CAPS_WIDTH_MAX / HEIGHT_MAX
        31 => 65_536,    // NV_ENC_CAPS_MB_NUM_MAX
        32 => 4_000_000, // NV_ENC_CAPS_MB_PER_SEC_MAX
        43 => 3,         // NV_ENC_CAPS_SUPPORT_BFRAME_REF_MODE (EACH | MIDDLE)
        45 | 46 => 64,   // NV_ENC_CAPS_WIDTH_MIN / HEIGHT_MIN
        _ => 0,
    }
}

/// Exact integer frame-level CBR/VBR QP feedback controller (`gcl_nvenc.c:972-977`).
///
/// Steps `qp` up (+1, max 48) when `frame_bytes > target_bytes * 1.15`,
/// or down (-1, min 12) when `frame_bytes < target_bytes * 0.85`.
pub const fn adjust_frame_qp(
    qp: i32,
    rc_mode: u32,
    avg_bitrate: u32,
    fps_num: u32,
    fps_den: u32,
    frame_bytes: usize,
) -> i32 {
    if (rc_mode != 1 && rc_mode != 2) || avg_bitrate == 0 {
        return qp;
    }
    let (fn_u, fd_u) = if fps_num > 0 && fps_den > 0 {
        (fps_num as u128, fps_den as u128)
    } else {
        (30u128, 1u128)
    };
    // target_bytes = avg_bitrate * fps_den / (8 * fps_num)
    let lhs = (frame_bytes as u128) * 8 * fn_u * 100;
    let rhs_base = (avg_bitrate as u128) * fd_u;
    if lhs > rhs_base * 115 && qp < 48 {
        qp + 1
    } else if lhs < rhs_base * 85 && qp > 12 {
        qp - 1
    } else {
        qp
    }
}

/// Computes the 16x16 luma block SAD skip threshold (`gcl_enc_skip_sad_y`).
#[inline]
pub const fn skip_sad_y(qp: i32, rc_mode: u32) -> i32 {
    if qp <= 16 {
        return 128;
    }
    if rc_mode != 0 {
        return if qp <= 24 {
            512
        } else if qp <= 32 {
            896
        } else if qp <= 38 {
            1152
        } else {
            1408
        };
    }
    if qp <= 30 {
        512
    } else if qp >= 42 {
        2048
    } else {
        512 + 128 * (qp - 30)
    }
}

/// Computes initial QP from target bitrate, frame rate, and frame size (integer-safe equivalent of C `double` thresholds).
///
/// Exact thresholds: `bpp >= 0.4 -> 18`, `>= 0.15 -> 24`, `>= 0.06 -> 30`, `>= 0.012 -> 32`, else `36`.
#[inline]
pub const fn init_qp_from_bitrate(
    avg_bitrate: u32,
    fps_num: u32,
    fps_den: u32,
    width: i32,
    height: i32,
) -> i32 {
    let pixels = if width > 0 && height > 0 {
        (width as u128) * (height as u128)
    } else {
        1
    };
    let (fn_u, fd_u) = if fps_num > 0 && fps_den > 0 {
        (fps_num as u128, fps_den as u128)
    } else {
        (30u128, 1u128)
    };
    // bpp = avg_bitrate * fps_den / (fps_num * pixels)
    // Compare using cross-multiplication against 400/1000, 150/1000, 60/1000, 12/1000 to avoid float in no_std.
    let lhs = (avg_bitrate as u128) * fd_u * 1000;
    let denom = fn_u * pixels;
    if lhs >= denom * 400 {
        18
    } else if lhs >= denom * 150 {
        24
    } else if lhs >= denom * 60 {
        30
    } else if lhs >= denom * 12 {
        32
    } else {
        36
    }
}

/// Parses raw `NV_ENC_CONFIG` bytes into updated encoder config fields.
pub fn parse_enc_config(
    cfg: &[u8],
    fps_num: u32,
    fps_den: u32,
    width: i32,
    height: i32,
    state: &mut EncCfgOut,
) -> bool {
    if cfg.len() < 0x40 {
        return false;
    }
    let rd = |off: usize| -> u32 {
        u32::from_le_bytes([cfg[off], cfg[off + 1], cfg[off + 2], cfg[off + 3]])
    };
    let version = rd(0x00);
    let gop_len = rd(0x14);
    if gop_len == u32::MAX {
        state.gop_len = 30;
    } else if gop_len >= 1 {
        state.gop_len = gop_len;
    }
    let rc_mode = rd(0x2C);
    let qp_inter_p = rd(0x30);
    let qp_intra = rd(0x38);
    let avg_br = rd(0x3C);
    state.rc_mode = rc_mode;
    state.avg_bitrate = avg_br;
    if rc_mode == 0 {
        let versioned = version != 0;
        if qp_intra <= 51 && (versioned || qp_intra != 0) {
            state.qp_intra = qp_intra as i32;
        }
        if qp_inter_p <= 51 && (versioned || qp_inter_p != 0) {
            state.qp_inter_p = qp_inter_p as i32;
        }
    } else if (rc_mode == 1 || rc_mode == 2) && avg_br > 0 {
        state.qp = init_qp_from_bitrate(avg_br, fps_num, fps_den, width, height);
    }
    true
}

/// Populates the default `NV_ENC_CONFIG` preset fields inside `preset_cfg + 0x08`.
pub fn fill_preset_config_body(cfg: &mut [u8], profile_guid: &[u8; 16]) -> bool {
    if cfg.len() < 0x3C {
        return false;
    }
    cfg[0x04..0x14].copy_from_slice(profile_guid);
    cfg[0x14..0x18].copy_from_slice(&1u32.to_le_bytes()); // gopLength
    cfg[0x18..0x1C].copy_from_slice(&1i32.to_le_bytes()); // frameIntervalP
    cfg[0x2C..0x30].copy_from_slice(&0u32.to_le_bytes()); // CONSTQP
    cfg[0x30..0x34].copy_from_slice(&24u32.to_le_bytes()); // qpInterP
    cfg[0x34..0x38].copy_from_slice(&24u32.to_le_bytes()); // qpInterB
    cfg[0x38..0x3C].copy_from_slice(&24u32.to_le_bytes()); // qpIntra
    true
}

/// Validates encoder initialization dimensions for H.264 (`codec == 0`), HEVC (`1`), or AV1 (`2`).
#[inline]
pub const fn validate_init_dims(width: u32, height: u32, codec: i32) -> bool {
    if width == 0 || height == 0 || ((width | height) & 1) != 0 || width > 4096 || height > 4096 {
        return false;
    }
    if codec != 0 {
        if width < 64 || height < 64 {
            return false;
        }
        if codec == 1 && ((width | height) & 7) != 0 {
            return false;
        }
    }
    true
}

/// Validates optional CPU codec (`codec != 0`) profile and rate-control/GOP constraints.
/// Returns `0` if valid, `1` if profile GUID mismatch, `2` if dimension/FPS/GOP/B-frame/RC invalid.
pub fn validate_cpu_codec_init(
    codec: i32,
    width: u32,
    height: u32,
    fps_num: u32,
    fps_den: u32,
    enc_cfg: Option<&[u8]>,
    state: &EncCfgOut,
) -> i32 {
    if codec == 0 {
        return 0;
    }
    if let Some(cfg) = enc_cfg {
        if cfg.len() >= 0x14 {
            let prof = &cfg[0x04..0x14];
            if prof != GUID_ZERO && prof != GUID_AUTO_PROFILE && prof != profile_guid_for_codec(codec) {
                return 1;
            }
        }
    }
    let frame_interval_p = enc_cfg
        .filter(|c| c.len() >= 0x1C)
        .map(|c| i32::from_le_bytes([c[0x18], c[0x19], c[0x1A], c[0x1B]]))
        .unwrap_or(0);
    let max_i32 = i32::MAX as u32;
    if !validate_init_dims(width, height, codec)
        || fps_num > max_i32
        || fps_den > max_i32
        || state.gop_len > max_i32
        || frame_interval_p > 1
        || state.rc_mode > 1
        || (state.rc_mode == 1 && (state.avg_bitrate == 0 || state.avg_bitrate > max_i32))
    {
        return 2;
    }
    0
}

/// Computed encoder GPU/host work buffer sizes (`gcl_nvEncInitializeEncoder`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncWorkSizes {
    pub mb_w: i32,
    pub mb_h: i32,
    pub total_mbs: i32,
    pub _pad: i32,
    pub d_nv12_sz: usize,
    pub ref_size: usize,
    pub recon_y_sz: usize,
    pub recon_uv_sz: usize,
    pub y_ac_sz: usize,
    pub y_dc_sz: usize,
    pub uv_ac_sz: usize,
    pub uv_dc_sz: usize,
    pub mb_skip_sz: usize,
    pub mb_mv_sz: usize,
    pub row_cap: usize,
}

/// Computes encoder macroblock geometry and buffer sizes for `(width, height, closed_loop)`.
pub const fn compute_enc_work_sizes(width: u32, height: u32, closed_loop: bool) -> EncWorkSizes {
    let mb_w = (width + 15) / 16;
    let mb_h = (height + 15) / 16;
    let total_mbs = (mb_w as usize) * (mb_h as usize);
    let d_nv12_sz = (width as usize) * (height as usize) * 3 / 2;
    let ref_size = if closed_loop { total_mbs * 384 } else { d_nv12_sz };
    let recon_y_sz = (total_mbs + 15) & !15;
    let recon_uv_sz = (total_mbs * 4 + 15) & !15;
    let y_ac_sz = total_mbs * 256 * 2;
    let y_dc_sz = total_mbs * 16 * 2;
    let uv_ac_sz = total_mbs * 128 * 2;
    let uv_dc_sz = total_mbs * 8 * 2;
    let mb_skip_sz = (total_mbs + 15) & !15;
    let mb_mv_sz = (total_mbs * 2 * 2 + 15) & !15;
    let row_cap = (mb_w as usize) * 1024 + 256;
    EncWorkSizes {
        mb_w: mb_w as i32,
        mb_h: mb_h as i32,
        total_mbs: total_mbs as i32,
        _pad: 0,
        d_nv12_sz,
        ref_size,
        recon_y_sz,
        recon_uv_sz,
        y_ac_sz,
        y_dc_sz,
        uv_ac_sz,
        uv_dc_sz,
        mb_skip_sz,
        mb_mv_sz,
        row_cap,
    }
}

/// Returns `true` if `fmt` is one of the 5 supported `NV_ENC_BUFFER_FORMAT` values.
#[inline]
pub const fn is_valid_input_format(fmt: u32) -> bool {
    matches!(fmt, 0x1 | 0x10 | 0x100 | 0x0100_0000 | 0x1000_0000)
}

/// Returns `true` for packed 32-bit RGB formats (`ARGB`/`ABGR`).
#[inline]
pub const fn is_packed_rgb_format(fmt: u32) -> bool {
    fmt == 0x0100_0000 || fmt == 0x1000_0000
}

/// Validates input buffer creation parameters and computes `(pitch, capacity_bytes)`.
pub const fn validate_and_size_input_buffer(
    codec: i32,
    enc_w: i32,
    enc_h: i32,
    w: u32,
    h: u32,
    fmt: u32,
) -> Option<(u32, usize)> {
    if codec != 0 && (w != enc_w as u32 || h != enc_h as u32 || !is_valid_input_format(fmt)) {
        return None;
    }
    let rgb = is_packed_rgb_format(fmt);
    let pitch = if rgb { w.saturating_mul(4) } else { w };
    let rows = if rgb { h as usize } else { (h as usize) * 3 / 2 };
    let cap = (pitch as usize).saturating_mul(rows);
    Some((pitch, cap))
}

/// Computes bitstream output buffer capacity (`max(w*h*2 + 65536, 4 MiB)`).
#[inline]
pub const fn bitstream_buffer_cap(width: i32, height: i32) -> usize {
    let min_cap = 4 * 1024 * 1024;
    if width <= 0 || height <= 0 {
        return min_cap;
    }
    let calc = (width as usize) * (height as usize) * 2 + 65_536;
    if calc < min_cap { min_cap } else { calc }
}

/// Per-frame picture input validation result (`gcl_nvEncEncodePicture`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncPicInputOut {
    pub fmt: u32,
    pub in_pitch: i32,
    pub need_bytes: usize,
}

/// Resolves effective format/pitch, validates CPU codec input constraints, and computes upload size.
#[allow(clippy::too_many_arguments)]
pub const fn validate_pic_input(
    codec: i32,
    enc_w: i32,
    enc_h: i32,
    ib_w: u32,
    ib_h: u32,
    ib_fmt: u32,
    ib_pitch: u32,
    pic_fmt: u32,
    pic_pitch: i32,
) -> Option<EncPicInputOut> {
    let mut fmt = if pic_fmt != 0 { pic_fmt } else { ib_fmt };
    if fmt == 0 {
        fmt = 1; // NV12
    }
    let in_pitch = if pic_pitch > 0 { pic_pitch } else { ib_pitch as i32 };
    if codec != 0 {
        if ib_w != enc_w as u32
            || ib_h != enc_h as u32
            || ib_fmt != fmt
            || in_pitch != ib_pitch as i32
            || in_pitch < enc_w
            || in_pitch > 65_536
            || !is_valid_input_format(fmt)
        {
            return None;
        }
        if is_packed_rgb_format(fmt) && in_pitch < 4 * enc_w {
            return None;
        }
    }
    if in_pitch <= 0 || enc_h <= 0 {
        return None;
    }
    let need_bytes = if is_packed_rgb_format(fmt) {
        (in_pitch as usize) * (enc_h as usize)
    } else {
        (in_pitch as usize) * (enc_h as usize) * 3 / 2
    };
    Some(EncPicInputOut {
        fmt,
        in_pitch,
        need_bytes,
    })
}

/// GOP / frame-type / QP step decision (`gcl_nvEncEncodePicture`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncFrameStepOut {
    pub cur_is_p: i32,
    pub frame_in_gop: u32,
    pub frame_num: i32,
    pub qp: i32,
    pub emit_sps_pps: i32,
}

/// Computes whether the next frame is IDR or P, updates GOP/frame counters, QP, and SPS/PPS emission.
#[allow(clippy::too_many_arguments)]
pub const fn decide_frame_step(
    pic_flags: u32,
    has_ref: bool,
    gop_len: u32,
    frame_in_gop: u32,
    frame_num: i32,
    has_me_or_sad: bool,
    rc_mode: u32,
    qp: i32,
    qp_intra: i32,
    qp_inter_p: i32,
) -> EncFrameStepOut {
    let force_idr = (pic_flags & 0x3) != 0 || !has_ref || gop_len <= 1 || frame_in_gop >= gop_len;
    let cur_is_p = !force_idr && has_me_or_sad;
    let next_qp = if rc_mode == 0 {
        if cur_is_p { qp_inter_p } else { qp_intra }
    } else {
        qp
    };
    let (next_in_gop, next_frame_num) = if !cur_is_p {
        (0u32, 0i32)
    } else {
        (frame_in_gop, (frame_num + 1) & 15)
    };
    let emit_sps_pps = !cur_is_p || (pic_flags & 4) != 0;
    EncFrameStepOut {
        cur_is_p: cur_is_p as i32,
        frame_in_gop: next_in_gop,
        frame_num: next_frame_num,
        qp: next_qp,
        emit_sps_pps: emit_sps_pps as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_sad_y_curve() {
        assert_eq!(skip_sad_y(10, 0), 128);
        assert_eq!(skip_sad_y(16, 1), 128);
        assert_eq!(skip_sad_y(24, 1), 512);
        assert_eq!(skip_sad_y(25, 1), 896);
        assert_eq!(skip_sad_y(33, 1), 1152);
        assert_eq!(skip_sad_y(39, 1), 1408);
        assert_eq!(skip_sad_y(24, 0), 512);
        assert_eq!(skip_sad_y(30, 0), 512);
        assert_eq!(skip_sad_y(31, 0), 640);
        assert_eq!(skip_sad_y(42, 0), 2048);
        assert_eq!(skip_sad_y(51, 0), 2048);
    }

    #[test]
    fn init_qp_thresholds() {
        // 1920x1080 @ 30fps => 62,208,000 px/s
        assert_eq!(init_qp_from_bitrate(25_000_000, 30, 1, 1920, 1080), 18); // ~0.402 bpp
        assert_eq!(init_qp_from_bitrate(10_000_000, 30, 1, 1920, 1080), 24); // ~0.161 bpp
        assert_eq!(init_qp_from_bitrate(4_000_000, 30, 1, 1920, 1080), 30); // ~0.064 bpp
        assert_eq!(init_qp_from_bitrate(2_000_000, 30, 1, 1920, 1080), 32); // ~0.032 bpp
        assert_eq!(init_qp_from_bitrate(4_000_000, 30, 1, 3840, 2160), 32); // ~0.016 bpp (4K 4M)
        assert_eq!(init_qp_from_bitrate(2_000_000, 30, 1, 3840, 2160), 36); // ~0.008 bpp
    }

    #[test]
    fn parse_config_constqp_and_vbr() {
        let mut cfg = [0u8; 0x40];
        cfg[0x14..0x18].copy_from_slice(&u32::MAX.to_le_bytes());
        cfg[0x2C..0x30].copy_from_slice(&0u32.to_le_bytes());
        cfg[0x30..0x34].copy_from_slice(&28u32.to_le_bytes());
        cfg[0x38..0x3C].copy_from_slice(&0u32.to_le_bytes()); // unversioned zero ignored
        let mut st = EncCfgOut {
            gop_len: 1,
            rc_mode: 0,
            avg_bitrate: 0,
            qp_intra: 20,
            qp_inter_p: 22,
            qp: 24,
        };
        assert!(parse_enc_config(&cfg, 30, 1, 1280, 720, &mut st));
        assert_eq!(st.gop_len, 30);
        assert_eq!(st.qp_intra, 20);
        assert_eq!(st.qp_inter_p, 28);

        // Versioned allows 0
        cfg[0x00..0x04].copy_from_slice(&1u32.to_le_bytes());
        assert!(parse_enc_config(&cfg, 30, 1, 1280, 720, &mut st));
        assert_eq!(st.qp_intra, 0);

        // VBR
        cfg[0x2C..0x30].copy_from_slice(&1u32.to_le_bytes());
        cfg[0x3C..0x40].copy_from_slice(&10_000_000u32.to_le_bytes());
        assert!(parse_enc_config(&cfg, 30, 1, 1920, 1080, &mut st));
        assert_eq!(st.qp, 24);
    }

    #[test]
    fn dims_validation() {
        assert!(validate_init_dims(1920, 1080, 0));
        assert!(!validate_init_dims(1921, 1080, 0));
        assert!(!validate_init_dims(0, 720, 0));
        assert!(!validate_init_dims(32, 32, 1));
        assert!(!validate_init_dims(68, 64, 1));
        assert!(validate_init_dims(64, 64, 1));
        assert!(validate_init_dims(68, 64, 2));
    }

    #[test]
    fn codec_guids_caps_formats_and_qp_feedback() {
        assert_eq!(classify_codec_guid(&GUID_H264, false, 0), 0);
        assert_eq!(classify_codec_guid(&GUID_HEVC, true, 0), -1);
        assert_eq!(classify_codec_guid(&GUID_HEVC, true, 2), 1);
        assert_eq!(classify_codec_guid(&GUID_AV1, true, 4), 2);
        assert_eq!(profile_guid_for_codec(0), &GUID_H264_BASE);
        assert_eq!(profile_guid_for_codec(1), &GUID_HEVC_MAIN);
        assert_eq!(profile_guid_for_codec(2), &GUID_AV1_MAIN);

        let mut fmts = [0i32; 3];
        assert_eq!(fill_input_formats(&mut fmts), 5);
        assert_eq!(fmts, [0x1, 0x10, 0x100]);

        assert_eq!(query_encode_caps(0, 0), 4);
        assert_eq!(query_encode_caps(0, 1), 0x07);
        assert_eq!(query_encode_caps(0, 16), 4096);
        assert_eq!(query_encode_caps(0, 32), 4_000_000);
        assert_eq!(query_encode_caps(0, 37), 1); // LOOKAHEAD
        assert_eq!(query_encode_caps(0, 38), 1); // TEMPORAL_AQ
        assert_eq!(query_encode_caps(0, 41), 1); // WEIGHTED_PREDICTION
        assert_eq!(query_encode_caps(0, 43), 3); // BFRAME_REF_MODE
        assert_eq!(query_encode_caps(1, 1), 1);
        assert_eq!(query_encode_caps(1, 32), 0);

        // target_bytes @ 2.4 Mbps, 30 fps = 2,400,000 / 240 = 10,000 B (11,500 hi, 8,500 lo)
        assert_eq!(adjust_frame_qp(24, 1, 2_400_000, 30, 1, 12_000), 25);
        assert_eq!(adjust_frame_qp(24, 2, 2_400_000, 30, 1, 8_000), 23);
        assert_eq!(adjust_frame_qp(24, 1, 2_400_000, 30, 1, 10_000), 24);
        assert_eq!(adjust_frame_qp(48, 1, 2_400_000, 30, 1, 50_000), 48);
        assert_eq!(adjust_frame_qp(12, 1, 2_400_000, 30, 1, 100), 12);
        assert_eq!(adjust_frame_qp(24, 0, 2_400_000, 30, 1, 50_000), 24);
    }

    #[test]
    fn guid_enumeration_and_preset_validation() {
        assert_eq!(codec_guid_count(0), 1);
        assert_eq!(codec_guid_count(2), 2);
        assert_eq!(codec_guid_count(4), 2);
        assert_eq!(codec_guid_count(6), 3);

        let mut g = [[0u8; 16]; 3];
        assert_eq!(fill_codec_guids(0, &mut g), 1);
        assert_eq!(g[0], GUID_H264);
        assert_eq!(fill_codec_guids(6, &mut g), 3);
        assert_eq!(g, [GUID_H264, GUID_HEVC, GUID_AV1]);
        let mut small = [[0u8; 16]; 2];
        assert_eq!(fill_codec_guids(6, &mut small), 2);
        assert_eq!(small, [GUID_H264, GUID_HEVC]);

        let mut prof = [[0u8; 16]; 1];
        assert_eq!(fill_profile_guids(1, &mut prof), 1);
        assert_eq!(prof[0], GUID_HEVC_MAIN);

        let mut h264_profs = [[0u8; 16]; 3];
        assert_eq!(profile_guid_count(0), 3);
        assert_eq!(fill_profile_guids(0, &mut h264_profs), 3);
        assert_eq!(h264_profs, [GUID_H264_BASE, GUID_H264_MAIN, GUID_H264_HIGH]);

        let mut presets = [[0u8; 16]; 7];
        assert_eq!(fill_preset_guids(&mut presets), 7);
        assert_eq!(presets, PRESET_GUIDS);
        for p in &PRESET_GUIDS {
            assert!(is_valid_preset_guid(p));
        }
        assert!(!is_valid_preset_guid(&GUID_ZERO));
        assert!(!is_valid_preset_guid(&GUID_H264));

        assert_eq!(classify_init_codec_guid(&GUID_ZERO, true, 0), 0);
        assert_eq!(classify_init_codec_guid(&GUID_HEVC, true, 2), 1);
        assert_eq!(classify_init_codec_guid(&GUID_AV1, true, 0), -1);
    }

    #[test]
    fn cpu_codec_init_and_buffer_sizing() {
        let mut cfg = [0u8; 0x40];
        cfg[0x04..0x14].copy_from_slice(&GUID_HEVC_MAIN);
        cfg[0x18..0x1C].copy_from_slice(&1i32.to_le_bytes()); // no B-frames
        let st = EncCfgOut {
            gop_len: 30,
            rc_mode: 0,
            avg_bitrate: 0,
            qp_intra: 24,
            qp_inter_p: 24,
            qp: 24,
        };
        assert_eq!(validate_cpu_codec_init(1, 1920, 1080, 30, 1, Some(&cfg), &st), 0);
        assert_eq!(validate_cpu_codec_init(1, 1920, 1088, 30, 1, Some(&cfg), &st), 0);
        assert_eq!(validate_cpu_codec_init(1, 1920, 1084, 30, 1, Some(&cfg), &st), 2);

        // Wrong profile GUID -> returns 1
        cfg[0x04..0x14].copy_from_slice(&GUID_H264_HIGH);
        assert_eq!(validate_cpu_codec_init(1, 1920, 1088, 30, 1, Some(&cfg), &st), 1);
        // Auto profile accepted
        cfg[0x04..0x14].copy_from_slice(&GUID_AUTO_PROFILE);
        assert_eq!(validate_cpu_codec_init(1, 1920, 1088, 30, 1, Some(&cfg), &st), 0);

        // B-frames > 1 rejected for CPU codec
        cfg[0x18..0x1C].copy_from_slice(&2i32.to_le_bytes());
        assert_eq!(validate_cpu_codec_init(1, 1920, 1088, 30, 1, Some(&cfg), &st), 2);

        // Work sizes
        let ws = compute_enc_work_sizes(1920, 1080, true);
        assert_eq!(ws.mb_w, 120);
        assert_eq!(ws.mb_h, 68);
        assert_eq!(ws.total_mbs, 8160);
        assert_eq!(ws.d_nv12_sz, 1920 * 1080 * 3 / 2);
        assert_eq!(ws.ref_size, 8160 * 384);
        assert_eq!(ws.row_cap, 120 * 1024 + 256);

        // Input & bitstream buffer sizing
        assert_eq!(validate_and_size_input_buffer(0, 1920, 1080, 1920, 1080, 1), Some((1920, 1920 * 1080 * 3 / 2)));
        assert_eq!(validate_and_size_input_buffer(1, 1920, 1080, 1920, 1080, 0x1000_0000), Some((7680, 7680 * 1080)));
        assert_eq!(validate_and_size_input_buffer(1, 1920, 1080, 1920, 1080, 0x99), None);
        assert_eq!(validate_and_size_input_buffer(1, 1920, 1080, 1280, 720, 1), None);
        assert_eq!(bitstream_buffer_cap(640, 480), 4 * 1024 * 1024);
        assert_eq!(bitstream_buffer_cap(3840, 2160), 3840 * 2160 * 2 + 65_536);
    }

    #[test]
    fn pic_input_and_gop_frame_step() {
        let p = validate_pic_input(1, 1920, 1080, 1920, 1080, 1, 1920, 0, 0).unwrap();
        assert_eq!(p.fmt, 1);
        assert_eq!(p.in_pitch, 1920);
        assert_eq!(p.need_bytes, 1920 * 1080 * 3 / 2);
        // RGB with too-small pitch rejected for CPU codec
        assert!(validate_pic_input(1, 1920, 1080, 1920, 1080, 0x0100_0000, 1920, 0, 0).is_none());

        // GOP=30: first frame without ref -> IDR, emits SPS/PPS, uses qp_intra
        let s0 = decide_frame_step(0, false, 30, 0, 0, true, 0, 24, 20, 26);
        assert_eq!(s0.cur_is_p, 0);
        assert_eq!(s0.qp, 20);
        assert_eq!(s0.emit_sps_pps, 1);
        assert_eq!(s0.frame_num, 0);

        // Next frame with ref -> P-frame, no SPS/PPS, uses qp_inter_p
        let s1 = decide_frame_step(0, true, 30, 1, 0, true, 0, 20, 20, 26);
        assert_eq!(s1.cur_is_p, 1);
        assert_eq!(s1.qp, 26);
        assert_eq!(s1.emit_sps_pps, 0);
        assert_eq!(s1.frame_num, 1);

        // OUTPUT_SPSPPS flag (0x4) alone does not force IDR
        let s2 = decide_frame_step(0x4, true, 30, 2, 1, true, 0, 26, 20, 26);
        assert_eq!(s2.cur_is_p, 1);
        assert_eq!(s2.emit_sps_pps, 1);
        assert_eq!(s2.frame_num, 2);

        // Force IDR flag (0x2) resets frame_num & frame_in_gop
        let s3 = decide_frame_step(0x2, true, 30, 2, 2, true, 1, 29, 20, 26);
        assert_eq!(s3.cur_is_p, 0);
        assert_eq!(s3.qp, 29); // VBR preserves current QP
        assert_eq!(s3.frame_in_gop, 0);
        assert_eq!(s3.frame_num, 0);
    }

    #[test]
    fn resolve_h264_caps_and_high_profile() {
        // Verify all NV_ENC_CAPS required by DaVinci Resolve Studio 21 H.264 Very Slow Two-Pass
        assert!(query_encode_caps(0, 0) >= 4);    // NUM_MAX_BFRAMES
        assert_eq!(query_encode_caps(0, 1) & 0x07, 0x07); // CONSTQP|VBR|CBR
        assert!(query_encode_caps(0, 16) >= 4096); // WIDTH_MAX
        assert!(query_encode_caps(0, 17) >= 4096); // HEIGHT_MAX
        assert_eq!(query_encode_caps(0, 37), 1);  // SUPPORT_LOOKAHEAD
        assert_eq!(query_encode_caps(0, 38), 1);  // SUPPORT_TEMPORAL_AQ
        assert_eq!(query_encode_caps(0, 41), 1);  // SUPPORT_WEIGHTED_PREDICTION
        assert!(query_encode_caps(0, 43) >= 1);   // SUPPORT_BFRAME_REF_MODE

        let mut profs = [[0u8; 16]; 4];
        let cnt = fill_profile_guids(0, &mut profs);
        assert_eq!(cnt, 3);
        assert!(profs[..3].contains(&GUID_H264_HIGH));
    }
}
