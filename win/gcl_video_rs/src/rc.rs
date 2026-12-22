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
            1024
        } else {
            2048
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
/// Exact thresholds: `bpp >= 0.4 -> 18`, `>= 0.15 -> 24`, `>= 0.06 -> 30`, else `36`.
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
    // Compare using cross-multiplication against 40/100, 15/100, 6/100 to avoid float in no_std.
    let lhs = (avg_bitrate as u128) * fd_u * 100;
    let denom = fn_u * pixels;
    if lhs >= denom * 40 {
        18
    } else if lhs >= denom * 15 {
        24
    } else if lhs >= denom * 6 {
        30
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_sad_y_curve() {
        assert_eq!(skip_sad_y(10, 0), 128);
        assert_eq!(skip_sad_y(16, 1), 128);
        assert_eq!(skip_sad_y(24, 1), 512);
        assert_eq!(skip_sad_y(25, 1), 1024);
        assert_eq!(skip_sad_y(33, 1), 2048);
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
        assert_eq!(init_qp_from_bitrate(2_000_000, 30, 1, 1920, 1080), 36); // ~0.032 bpp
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
}
