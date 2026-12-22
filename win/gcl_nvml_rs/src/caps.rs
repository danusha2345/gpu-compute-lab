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

/// Multi-pass dynamic discovery of power policy min/default/max mW from `RM_CMD_PWR_POL_INFO`.
/// Handles both default PL (exact `b == active_mw`) and lowered/raised PL (range containment,
/// preferring the widest `max_mw` board TGP policy over narrower sub-rails).
pub fn decode_pwr_pol_limits(saved: &[u8], active_mw: u32) -> (u32, u32, u32) {
    let mut mn = 0u32;
    let mut df = 0u32;
    let mut mx = 0u32;

    if active_mw > 0 {
        // Pass 1: exact default match with tag == 0x30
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
        // Pass 2: range match with tag == 0x30, selecting the largest max_mw (d)
        if mx == 0 {
            let mut off = 0x30usize;
            while off + 12 <= saved.len() {
                if let (Some(a), Some(b), Some(d), Some(tag)) = (
                    rd32(saved, off),
                    rd32(saved, off + 4),
                    rd32(saved, off + 8),
                    rd32(saved, off - 8),
                ) && tag == 0x30
                    && a >= 1000
                    && a < d
                    && a <= b
                    && b <= d
                    && d <= 2_000_000
                    && active_mw >= a
                    && active_mw <= d
                    && d > mx
                {
                    mn = a;
                    df = b;
                    mx = d;
                }
                off += 4;
            }
        }
        // Pass 3: exact default match without tag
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
        // Pass 4: range match without tag, selecting the largest max_mw (d)
        if mx == 0 {
            let mut off = 0x30usize;
            while off + 12 <= saved.len() {
                if let (Some(a), Some(b), Some(d)) = (
                    rd32(saved, off),
                    rd32(saved, off + 4),
                    rd32(saved, off + 8),
                ) && a >= 10_000
                    && a < d
                    && a <= b
                    && b <= d
                    && d <= 1_000_000
                    && active_mw >= a
                    && active_mw <= d
                    && d > mx
                {
                    mn = a;
                    df = b;
                    mx = d;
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

const HEX_LOWER: [u8; 16] = *b"0123456789abcdef";
const HEX_UPPER: [u8; 16] = *b"0123456789ABCDEF";

/// Formats a 16-byte raw GPU UUID into `"GPU-xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx\0"` (41 B).
pub fn format_gpu_uuid(raw: &[u8; 16], out: &mut [u8]) -> bool {
    if out.len() < 41 {
        return false;
    }
    let prefix = b"GPU-";
    out[..4].copy_from_slice(prefix);
    let mut pos = 4usize;
    for (idx, &byte) in raw.iter().enumerate() {
        if idx == 4 || idx == 6 || idx == 8 || idx == 10 {
            out[pos] = b'-';
            pos += 1;
        }
        out[pos] = HEX_LOWER[(byte >> 4) as usize];
        out[pos + 1] = HEX_LOWER[(byte & 0x0f) as usize];
        pos += 2;
    }
    out[pos] = 0;
    true
}

/// Case-insensitive comparison of two NUL-terminated ASCII byte slices (matching `_stricmp == 0`).
pub fn ascii_eq_ignore_case_cstr(a: &[u8], b: &[u8]) -> bool {
    let alen = a.iter().position(|&c| c == 0).unwrap_or(a.len());
    let blen = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    a[..alen].eq_ignore_ascii_case(&b[..blen])
}

fn push_hex_min(out: &mut [u8], pos: &mut usize, val: u32, min_digits: u32) {
    if out.is_empty() {
        return;
    }
    let max_write = out.len() - 1;
    let used_bits = 32u32.saturating_sub(val.leading_zeros());
    let actual_digits = used_bits.div_ceil(4).max(1);
    let digits = actual_digits.max(min_digits);
    let mut d = digits;
    while d > 0 {
        d -= 1;
        let nib = if d >= 8 { 0 } else { ((val >> (d * 4)) & 0x0f) as usize };
        if *pos < max_write {
            out[*pos] = HEX_UPPER[nib];
            *pos += 1;
        }
    }
}

fn push_byte(out: &mut [u8], pos: &mut usize, b: u8) {
    if !out.is_empty() && *pos < out.len() - 1 {
        out[*pos] = b;
        *pos += 1;
    }
}

/// Formats both legacy (`"%04X:%02X:%02X.%X"`, 16 B) and v3 (`"%08X:%02X:%02X.%X"`, 32 B) PCI bus IDs.
pub fn format_pci_bus_ids(
    dom: u32,
    bus: u32,
    dev: u32,
    func: u32,
    out_legacy: &mut [u8],
    out_v3: &mut [u8],
) -> bool {
    if out_legacy.len() < 16 || out_v3.len() < 32 {
        return false;
    }
    let mut p = 0usize;
    push_hex_min(out_legacy, &mut p, dom, 4);
    push_byte(out_legacy, &mut p, b':');
    push_hex_min(out_legacy, &mut p, bus, 2);
    push_byte(out_legacy, &mut p, b':');
    push_hex_min(out_legacy, &mut p, dev, 2);
    push_byte(out_legacy, &mut p, b'.');
    push_hex_min(out_legacy, &mut p, func, 1);
    out_legacy[p] = 0;

    let mut q = 0usize;
    push_hex_min(out_v3, &mut q, dom, 8);
    push_byte(out_v3, &mut q, b':');
    push_hex_min(out_v3, &mut q, bus, 2);
    push_byte(out_v3, &mut q, b':');
    push_hex_min(out_v3, &mut q, dev, 2);
    push_byte(out_v3, &mut q, b'.');
    push_hex_min(out_v3, &mut q, func, 1);
    out_v3[q] = 0;
    true
}

fn match_wide_ascii_ci(wide: &[u16], pos: &mut usize, lit: &[u8]) -> bool {
    if wide.len().saturating_sub(*pos) < lit.len() {
        return false;
    }
    for (i, &expected) in lit.iter().enumerate() {
        let ch = wide[*pos + i];
        if ch > 0x7f || !(ch as u8).eq_ignore_ascii_case(&expected) {
            return false;
        }
    }
    *pos += lit.len();
    true
}

fn parse_wide_hex_max(wide: &[u16], pos: &mut usize, max_digits: usize) -> Option<u32> {
    let start = *pos;
    let mut val = 0u32;
    let mut count = 0usize;
    while count < max_digits {
        let Some(&ch) = wide.get(*pos) else { break };
        if ch == 0 || ch > 0x7f {
            break;
        }
        let Some(d) = hex_val(ch as u8) else { break };
        val = (val << 4) | d;
        *pos += 1;
        count += 1;
    }
    if *pos == start { None } else { Some(val) }
}

/// Parses a Windows UTF-16 PCI Device Instance ID (`PCI\VEN_xxxx&DEV_xxxx&SUBSYS_xxxxxxxx...`)
/// and returns `Some(subsys_id)` when `((dev << 16) | ven) == expected_did`.
pub fn parse_pci_instance_subsys(wide_id: &[u16], expected_did: u32) -> Option<u32> {
    if expected_did == 0 {
        return None;
    }
    let len = wide_id.iter().position(|&c| c == 0).unwrap_or(wide_id.len());
    let s = &wide_id[..len];
    let mut pos = 0usize;
    if !match_wide_ascii_ci(s, &mut pos, b"PCI\\VEN_") {
        return None;
    }
    let ven = parse_wide_hex_max(s, &mut pos, 4)?;
    if !match_wide_ascii_ci(s, &mut pos, b"&DEV_") {
        return None;
    }
    let dev = parse_wide_hex_max(s, &mut pos, 4)?;
    if !match_wide_ascii_ci(s, &mut pos, b"&SUBSYS_") {
        return None;
    }
    let sub = parse_wide_hex_max(s, &mut pos, 8)?;
    if ((dev << 16) | ven) == expected_did {
        Some(sub)
    } else {
        None
    }
}

/// Decodes `RM_CMD_PERF_UTIL_V2` (`0x2080a097`, 1168 B) -> `Some((gpu_pct, mem_pct))`.
pub fn decode_perf_util_v2(buf: &[u8]) -> Option<(u32, u32)> {
    let ts0 = rd32(buf, 0x488)?;
    let ts1 = rd32(buf, 0x48c)?;
    if ts0 == 0 && ts1 == 0 {
        return None;
    }
    let n = rd32(buf, 0)?.min(32);
    let mut g = 0u32;
    let mut m = 0u32;
    for i in 0..n as usize {
        let dom = rd32(buf, 4 + i * 16)?;
        let pct = rd32(buf, 8 + i * 16)?.min(100);
        if dom == 1 {
            g = pct;
        } else if dom == 0x10 {
            m = pct;
        }
    }
    Some((g, m))
}

/// Decodes `RM_CMD_CLK_INFO_V2` (`0x20809004`, 1544 B) -> `(gpc_mhz, mem_mhz)`.
pub fn decode_clk_info_v2(buf: &[u8]) -> (u32, u32) {
    let Some(cnt_raw) = rd32(buf, 4) else {
        return (0, 0);
    };
    let cnt = cnt_raw.min(32) as usize;
    let mut gpc = 0u32;
    let mut mem = 0u32;
    for i in 0..cnt {
        let base = 8 + i * 48;
        let (Some(dom), Some(khz)) = (rd32(buf, base + 4), rd32(buf, base + 8)) else {
            break;
        };
        if dom == 0x01 && khz > 0 {
            gpc = khz / 1000;
        } else if dom == 0x10 && khz > 0 {
            mem = khz / 1000;
        }
    }
    (gpc, mem)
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
        let mut saved = [0u8; 0x90];
        // Pass 3/4 candidate earlier at 0x34 (no 0x30 tag)
        wr32(&mut saved, 0x34, 150_000);
        wr32(&mut saved, 0x38, 350_000);
        wr32(&mut saved, 0x3c, 360_000);
        // Pass 1/2 exact candidate at 0x50 with tag 0x30 at 0x48
        wr32(&mut saved, 0x48, 0x30);
        wr32(&mut saved, 0x50, 100_000);
        wr32(&mut saved, 0x54, 350_000);
        wr32(&mut saved, 0x58, 375_000);
        // Exact default match
        assert_eq!(decode_pwr_pol_limits(&saved, 350_000), (100_000, 350_000, 375_000));
        // Lowered active PL -> still resolves static VBIOS TGP bounds
        assert_eq!(decode_pwr_pol_limits(&saved, 300_000), (100_000, 350_000, 375_000));
        // Smaller tag=0x30 sub-rail alongside main TGP -> picks largest max_mw
        wr32(&mut saved, 0x68, 0x30);
        wr32(&mut saved, 0x70, 50_000);
        wr32(&mut saved, 0x74, 150_000);
        wr32(&mut saved, 0x78, 150_000);
        assert_eq!(decode_pwr_pol_limits(&saved, 120_000), (100_000, 350_000, 375_000));
        // Without tag -> falls back to pass 3 (exact: first match 0x34) and pass 4 (range: largest max_mw 0x50)
        wr32(&mut saved, 0x48, 0);
        wr32(&mut saved, 0x68, 0);
        assert_eq!(decode_pwr_pol_limits(&saved, 350_000), (150_000, 350_000, 360_000));
        assert_eq!(decode_pwr_pol_limits(&saved, 300_000), (100_000, 350_000, 375_000));
        // Out of range (no entry contains 40_000) -> defaults to active_mw
        assert_eq!(decode_pwr_pol_limits(&saved, 40_000), (40_000, 40_000, 40_000));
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

    #[test]
    fn uuid_pci_bus_ids_and_wide_subsys_codecs() {
        let raw: [u8; 16] = [
            0x47, 0x43, 0x4c, 0x36, 0x57, 0x49, 0x4e, 0x2d,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x21, 0x00,
        ];
        let mut short = [0u8; 40];
        assert!(!format_gpu_uuid(&raw, &mut short));
        let mut ubuf = [0xffu8; 41];
        assert!(format_gpu_uuid(&raw, &mut ubuf));
        assert_eq!(&ubuf, b"GPU-47434c36-5749-4e2d-0000-000000002100\0");
        assert!(ascii_eq_ignore_case_cstr(&ubuf, b"gpu-47434C36-5749-4E2D-0000-000000002100\0"));
        assert!(!ascii_eq_ignore_case_cstr(&ubuf, b"GPU-00000000-0000-0000-0000-000000000000\0"));

        let mut leg = [0u8; 16];
        let mut v3 = [0u8; 32];
        assert!(format_pci_bus_ids(0, 0x21, 0, 0, &mut leg, &mut v3));
        assert!(leg.starts_with(b"0000:21:00.0\0"));
        assert!(v3.starts_with(b"00000000:21:00.0\0"));

        let wide: Vec<u16> = "PCI\\VEN_10DE&DEV_2204&SUBSYS_87B51043&REV_A1\\4&1234\0"
            .encode_utf16()
            .collect();
        assert_eq!(parse_pci_instance_subsys(&wide, 0x2204_10DE), Some(0x87B5_1043));
        assert_eq!(parse_pci_instance_subsys(&wide, 0x2684_10DE), None);
    }

    #[test]
    fn perf_util_and_clk_info_v2_decoders() {
        let mut ubuf = [0u8; 1168];
        assert_eq!(decode_perf_util_v2(&ubuf), None);
        wr32(&mut ubuf, 0x488, 12345);
        wr32(&mut ubuf, 0, 2);
        wr32(&mut ubuf, 4, 1);
        wr32(&mut ubuf, 8, 97);
        wr32(&mut ubuf, 20, 0x10);
        wr32(&mut ubuf, 24, 140); // clamped to 100
        assert_eq!(decode_perf_util_v2(&ubuf), Some((97, 100)));

        let mut cbuf = [0u8; 256];
        wr32(&mut cbuf, 4, 2);
        wr32(&mut cbuf, 12, 0x01);
        wr32(&mut cbuf, 16, 1_950_000);
        wr32(&mut cbuf, 60, 0x10);
        wr32(&mut cbuf, 64, 9_751_000);
        assert_eq!(decode_clk_info_v2(&cbuf), (1950, 9751));
    }
}
