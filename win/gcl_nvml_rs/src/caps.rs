//! Pure `no_std` RM capability decoders, BDF parser, thermal & VF offset codecs for `nvml.dll`.
//! Matches `win/gcl_kmdf/gcl_nvml.c` bit-for-bit with strict bounds checks and zero panics.

use crate::rm_wire::{NVML_ERROR_INVALID_ARGUMENT, NVML_ERROR_NOT_SUPPORTED, NVML_SUCCESS, bit_nth, rd32, wr32};

#[inline]
pub const fn popcount(x: u32) -> u32 {
    x.count_ones()
}

#[inline]
const fn hex_val(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some((b - b'0') as u32),
        b'a'..=b'f' => Some((b - b'a' + 10) as u32),
        b'A'..=b'F' => Some((b - b'A' + 10) as u32),
        _ => None,
    }
}

fn parse_hex_field(s: &[u8], pos: &mut usize) -> Option<u32> {
    let start = *pos;
    let mut val = 0u32;
    while let Some(&b) = s.get(*pos) {
        let Some(d) = hex_val(b) else { break };
        val = val.wrapping_shl(4) | d;
        *pos += 1;
    }
    if *pos == start { None } else { Some(val) }
}

/// Parses PCI BDF strings (`DDDD:BB:DD.F`, `DDDD:BB:DD`, `BB:DD.F`, `BB:DD`) identically to
/// `gcl_nvml.c::parse_bdf_tail`.
pub fn parse_bdf_tail(input: &[u8]) -> Option<(u32, u32, u32, u32)> {
    let mut i = 0usize;
    while let Some(&b) = input.get(i) {
        if b == b' ' || b == b'\t' {
            i += 1;
        } else {
            break;
        }
    }
    let a = parse_hex_field(input, &mut i)?;
    if input.get(i) != Some(&b':') {
        return None;
    }
    i += 1;
    let b = parse_hex_field(input, &mut i)?;
    match input.get(i) {
        Some(&b':') => {
            i += 1;
            let c = parse_hex_field(input, &mut i)?;
            if input.get(i) == Some(&b'.') {
                i += 1;
                if let Some(d) = parse_hex_field(input, &mut i) {
                    return Some((a, b, c, d));
                }
            }
            Some((a, b, c, 0))
        }
        Some(&b'.') => {
            i += 1;
            if let Some(c) = parse_hex_field(input, &mut i) {
                return Some((0, a, b, c));
            }
            Some((0, a, b, 0))
        }
        _ => Some((0, a, b, 0)),
    }
}

/// Decodes `RM_CMD_THERM_CH_INFO` -> `(mask, core_ch, mem_ch)`.
pub fn decode_therm_ch_info(buf: &[u8]) -> Option<(u32, u8, u8)> {
    if buf.len() < 12 {
        return None;
    }
    let mask = rd32(buf, 4)?;
    if mask == 0 {
        return None;
    }
    let ch0 = *buf.get(8)?;
    let ch_mem = *buf.get(11)?;
    let core_ch = if ch0 < 32 && (mask & (1u32 << ch0)) != 0 {
        ch0
    } else {
        bit_nth(mask, 0)? as u8
    };
    let mem_ch = if ch_mem < 32 && (mask & (1u32 << ch_mem)) != 0 {
        ch_mem
    } else {
        0xff
    };
    Some((mask, core_ch, mem_ch))
}

/// Decodes `RM_CMD_FAN_INFO` -> `(fan_mask, num_fans)`.
pub fn decode_fan_info(buf: &[u8]) -> Option<(u32, u32)> {
    let fmask = rd32(buf, 8)?;
    Some((fmask, popcount(fmask)))
}

/// Decodes `RM_CMD_PWR_MON_INFO` -> `pwr_mon_mask` (non-zero).
pub fn decode_pwr_mon_info(buf: &[u8]) -> Option<u32> {
    let mut pm = rd32(buf, 8)?;
    if pm == 0 {
        pm = rd32(buf, 4)?;
    }
    if pm != 0 { Some(pm) } else { None }
}

/// Two-pass dynamic discovery of power policy min/default/max mW from `RM_CMD_PWR_POL_INFO`.
pub fn decode_pwr_pol_limits(saved: &[u8], active_mw: u32) -> (u32, u32, u32) {
    let mut mn = 0u32;
    let mut df = 0u32;
    let mut mx = 0u32;

    if active_mw > 0 {
        let mut off = 0x30usize;
        while off + 12 <= saved.len() {
            if let (Some(a), Some(b), Some(d), Some(tag)) = (
                rd32(saved, off),
                rd32(saved, off + 4),
                rd32(saved, off + 8),
                rd32(saved, off - 8),
            ) && b == active_mw
                && a >= 1000
                && a <= b
                && b <= d
                && d <= 2_000_000
                && tag == 0x30
            {
                mn = a;
                df = b;
                mx = d;
                break;
            }
            off += 4;
        }
        if mx == 0 {
            let mut off = 0x30usize;
            while off + 12 <= saved.len() {
                if let (Some(a), Some(b), Some(d)) = (
                    rd32(saved, off),
                    rd32(saved, off + 4),
                    rd32(saved, off + 8),
                ) && b == active_mw
                    && a >= 1000
                    && a <= b
                    && b <= d
                    && d <= 2_000_000
                {
                    mn = a;
                    df = b;
                    mx = d;
                    break;
                }
                off += 4;
            }
        }
    }

    (
        if mn != 0 { mn } else { active_mw },
        if df != 0 { df } else { active_mw },
        if mx != 0 { mx } else { active_mw },
    )
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClkDomCaps {
    pub prog_mask: u32,
    pub gpc_idx: i32,
    pub gpc_min_khz: i32,
    pub gpc_max_khz: i32,
    pub mem_idx: i32,
    pub mem_min_khz: i32,
    pub mem_max_khz: i32,
}

/// Decodes `RM_CMD_CLK_DOM_INFO` programmable clock domains and VBIOS VF offset bounds.
pub fn decode_clk_dom_info(buf: &[u8]) -> Option<ClkDomCaps> {
    let obj = rd32(buf, 0)?;
    let pm = rd32(buf, 4)? & obj;
    let mut caps = ClkDomCaps {
        prog_mask: pm,
        gpc_idx: -1,
        mem_idx: -1,
        ..ClkDomCaps::default()
    };
    for i in 0..32usize {
        if (pm & (1u32 << i)) == 0 {
            continue;
        }
        let b = 8 + i * 28;
        let Some(dom) = rd32(buf, b + 4) else {
            break;
        };
        let Some(mx) = rd32(buf, b + 0x10).map(|v| v as i32) else {
            break;
        };
        let Some(mn) = rd32(buf, b + 0x14).map(|v| v as i32) else {
            break;
        };
        if mn <= mx {
            if dom == 0x01 && caps.gpc_idx < 0 {
                caps.gpc_idx = i as i32;
                caps.gpc_min_khz = mn;
                caps.gpc_max_khz = mx;
            } else if dom == 0x10 && caps.mem_idx < 0 {
                caps.mem_idx = i as i32;
                caps.mem_min_khz = mn;
                caps.mem_max_khz = mx;
            }
        }
    }
    Some(caps)
}

/// Decodes a single thermal channel temperature (°C) from `RM_CMD_THERM_CH_STATUS`.
pub fn decode_therm_channel_temp(buf: &[u8], ch: u8) -> Option<u32> {
    if ch >= 32 {
        return None;
    }
    let off = 8usize + (ch as usize) * 8 + 4;
    let raw = rd32(buf, off)? as i32;
    let deg = raw >> 8;
    if deg > 0 && deg <= 150 {
        Some(deg as u32)
    } else {
        None
    }
}

/// Byte offset of `dom_idx` delta-kHz field inside `RM_CMD_CLK_DOM_{GET,SET}_CTRL`.
#[inline]
pub const fn vf_offset_slot_off(dom_idx: i32) -> Option<usize> {
    if dom_idx < 0 || dom_idx >= 32 {
        return None;
    }
    Some(8usize + (dom_idx as usize) * 0x20 + 0x08)
}

/// Reads the signed VF clock offset (kHz) from `RM_CMD_CLK_DOM_GET_CTRL`.
pub fn decode_vf_offset_khz(buf: &[u8], dom_idx: i32) -> Result<i32, i32> {
    let Some(off) = vf_offset_slot_off(dom_idx) else {
        return Err(NVML_ERROR_NOT_SUPPORTED);
    };
    rd32(buf, off)
        .map(|v| v as i32)
        .ok_or(NVML_ERROR_NOT_SUPPORTED)
}

/// Validates and writes the signed VF clock offset (kHz) into `RM_CMD_CLK_DOM_SET_CTRL`.
pub fn encode_vf_offset_khz(
    buf: &mut [u8],
    dom_idx: i32,
    min_khz: i32,
    max_khz: i32,
    target_khz: i32,
) -> i32 {
    let Some(off) = vf_offset_slot_off(dom_idx) else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    if target_khz < min_khz || target_khz > max_khz {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    if wr32(buf, off, target_khz as u32) {
        NVML_SUCCESS
    } else {
        NVML_ERROR_NOT_SUPPORTED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bdf_parser_formats() {
        assert_eq!(parse_bdf_tail(b"0000:21:00.0"), Some((0, 0x21, 0, 0)));
        assert_eq!(parse_bdf_tail(b"  00000000:01:02.3"), Some((0, 1, 2, 3)));
        assert_eq!(parse_bdf_tail(b"0001:4a:0b"), Some((1, 0x4a, 0x0b, 0)));
        assert_eq!(parse_bdf_tail(b"21:00.1"), Some((0, 0x21, 0, 1)));
        assert_eq!(parse_bdf_tail(b"21:00"), Some((0, 0x21, 0, 0)));
        assert_eq!(parse_bdf_tail(b"invalid"), None);
        assert_eq!(parse_bdf_tail(b""), None);
    }

    #[test]
    fn therm_ch_info_and_temp() {
        let mut buf = [0u8; 64];
        wr32(&mut buf, 4, 0b1010); // ch 1 and 3
        buf[8] = 3; // valid core ch
        buf[11] = 9; // invalid mem ch -> 0xff
        assert_eq!(decode_therm_ch_info(&buf), Some((0b1010, 3, 0xff)));
        buf[8] = 0; // invalid core ch -> fallback first set bit (1)
        buf[11] = 3;
        assert_eq!(decode_therm_ch_info(&buf), Some((0b1010, 1, 3)));

        let mut st = [0u8; 64];
        wr32(&mut st, 8 + 3 * 8 + 4, (58i32 << 8) as u32);
        assert_eq!(decode_therm_channel_temp(&st, 3), Some(58));
        wr32(&mut st, 8 + 3 * 8 + 4, (200i32 << 8) as u32);
        assert_eq!(decode_therm_channel_temp(&st, 3), None);
        assert_eq!(decode_therm_channel_temp(&st, 32), None);
    }

    #[test]
    fn fan_and_pwr_mon_info() {
        let mut buf = [0u8; 16];
        wr32(&mut buf, 8, 0b101);
        assert_eq!(decode_fan_info(&buf), Some((0b101, 2)));
        assert_eq!(decode_pwr_mon_info(&buf), Some(0b101));
        wr32(&mut buf, 8, 0);
        wr32(&mut buf, 4, 0x10);
        assert_eq!(decode_pwr_mon_info(&buf), Some(0x10));
        wr32(&mut buf, 4, 0);
        assert_eq!(decode_pwr_mon_info(&buf), None);
    }

    #[test]
    fn pwr_pol_limits_two_pass() {
        let mut saved = [0u8; 0x80];
        // Pass 2 candidate earlier at 0x34 (no 0x30 tag)
        wr32(&mut saved, 0x34, 150_000);
        wr32(&mut saved, 0x38, 350_000);
        wr32(&mut saved, 0x3c, 360_000);
        // Pass 1 exact candidate at 0x50 with tag 0x30 at 0x48
        wr32(&mut saved, 0x48, 0x30);
        wr32(&mut saved, 0x50, 100_000);
        wr32(&mut saved, 0x54, 350_000);
        wr32(&mut saved, 0x58, 375_000);
        assert_eq!(decode_pwr_pol_limits(&saved, 350_000), (100_000, 350_000, 375_000));
        // Without tag -> falls back to pass 2
        wr32(&mut saved, 0x48, 0);
        assert_eq!(decode_pwr_pol_limits(&saved, 350_000), (150_000, 350_000, 360_000));
        // Active mW missing -> defaults to active_mw
        assert_eq!(decode_pwr_pol_limits(&saved, 250_000), (250_000, 250_000, 250_000));
    }

    #[test]
    fn clk_dom_info_and_vf_offsets() {
        let mut buf = [0u8; 128];
        wr32(&mut buf, 0, 0b101);
        wr32(&mut buf, 4, 0b111); // masked by obj -> 0b101
        // slot 0: GPC (0x01)
        wr32(&mut buf, 8 + 4, 0x01);
        wr32(&mut buf, 8 + 0x10, 1_000_000u32);
        wr32(&mut buf, 8 + 0x14, (-1_000_000i32) as u32);
        // slot 2: MEM (0x10)
        let b2 = 8 + 2 * 28;
        wr32(&mut buf, b2 + 4, 0x10);
        wr32(&mut buf, b2 + 0x10, 1_500_000u32);
        wr32(&mut buf, b2 + 0x14, (-500_000i32) as u32);
        let caps = decode_clk_dom_info(&buf).unwrap();
        assert_eq!(caps.prog_mask, 0b101);
        assert_eq!((caps.gpc_idx, caps.gpc_min_khz, caps.gpc_max_khz), (0, -1_000_000, 1_000_000));
        assert_eq!((caps.mem_idx, caps.mem_min_khz, caps.mem_max_khz), (2, -500_000, 1_500_000));

        let mut ctrl = [0u8; 128];
        assert_eq!(encode_vf_offset_khz(&mut ctrl, 0, -1_000_000, 1_000_000, 150_000), NVML_SUCCESS);
        assert_eq!(decode_vf_offset_khz(&ctrl, 0), Ok(150_000));
        assert_eq!(encode_vf_offset_khz(&mut ctrl, 0, -1_000_000, 1_000_000, 2_000_000), NVML_ERROR_INVALID_ARGUMENT);
        assert_eq!(encode_vf_offset_khz(&mut ctrl, -1, -1_000_000, 1_000_000, 0), NVML_ERROR_NOT_SUPPORTED);
        assert_eq!(decode_vf_offset_khz(&ctrl, 32), Err(NVML_ERROR_NOT_SUPPORTED));
    }
}
