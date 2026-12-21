//! Safe adapter for private NVML export table (`GUID=6c3efec4-8fc9-4e6c-a327-ee696e12f7c4`).
//! Translates verified R535 <-> R580 thermal channel queries dynamically (zero GPU hardcodes).
//! Never guesses unverified pointer-bearing RM commands (`0x20800122`, `0x2080900a`).

use crate::rm_wire::{
    NVML_ERROR_INVALID_ARGUMENT, NVML_ERROR_NOT_SUPPORTED, NVML_SUCCESS, SZ_THERM_CH_INFO_R535,
    SZ_THERM_CH_INFO_R580, SZ_THERM_CH_STATUS_R535, rd32, wr32,
};

pub const SZ_THERM_CH_STATUS_R580: usize = 1832;

pub type SetFanCb = extern "C" fn(dev: i32, fan: u32, manual: i32, speed_pct: u32) -> i32;

/// Interprets `et_slot[8](dev, min_pct, max_pct, mode)` used by Rigel `--fan-control N`.
pub fn dispatch_fan_slot8(
    dev: i32,
    num_fans: u32,
    min_pct: u64,
    max_pct: u64,
    mode: u64,
    set_fan: SetFanCb,
) -> i32 {
    if dev < 0 || num_fans == 0 || num_fans > 16 {
        return NVML_ERROR_NOT_SUPPORTED;
    }
    if min_pct > 100 {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    // Rigel passes (dev, pct, unused_reg, 0) on some builds; ignore garbage >100 in max_pct.
    let eff_max = if max_pct <= 100 { max_pct } else { min_pct };
    let restore_auto = mode == 0 && min_pct == 0 && eff_max == 0;
    let target = eff_max.max(min_pct) as u32;
    let mut any_ok = false;
    for fan in 0..num_fans {
        let rc = if restore_auto {
            set_fan(dev, fan, 0, 0)
        } else {
            set_fan(dev, fan, 1, target)
        };
        if rc == NVML_SUCCESS {
            any_ok = true;
        }
    }
    if any_ok {
        NVML_SUCCESS
    } else {
        NVML_ERROR_NOT_SUPPORTED
    }
}

/// Translates live R535 `0x2080853a` (`THERMAL_CHANNEL_GET_INFO`, 1168 B) into R580 layout (1456 B).
pub fn translate_therm_ch_info_r535_to_r580(r535: &[u8], r580_out: &mut [u8]) -> bool {
    if r535.len() < SZ_THERM_CH_INFO_R535 || r580_out.len() < SZ_THERM_CH_INFO_R580 {
        return false;
    }
    let Some(mask) = rd32(r535, 4) else {
        return false;
    };
    if mask == 0 {
        return false;
    }
    let pri0 = r535[8];
    let pri1 = r535[9];
    let pri2 = r535[10];
    let pri3 = r535[11];

    let Some(dst) = r580_out.get_mut(..SZ_THERM_CH_INFO_R580) else {
        return false;
    };
    dst.fill(0);
    wr32(dst, 0x000, 1);
    wr32(dst, 0x004, mask);
    wr32(dst, 0x024, u32::from_le_bytes([pri0, pri1, pri2, pri3]));
    wr32(dst, 0x028, 0xff);

    for ch in 0..32u32 {
        if (mask & (1u32 << ch)) == 0 {
            continue;
        }
        let base = 0x30 + (ch as usize) * 0x2c;
        if base + 0x2c > SZ_THERM_CH_INFO_R580 {
            continue;
        }
        if pri3 < 32 && ch == u32::from(pri3) {
            wr32(dst, base + 0x00, 0x0001_0301);
            wr32(dst, base + 0x04, 1);
            wr32(dst, base + 0x0c, 0x7f00);
            wr32(dst, base + 0x14, 0x100);
            wr32(dst, base + 0x20, 0x00c0_0000);
            wr32(dst, base + 0x24, 0x0f);
        } else {
            let kind = if pri1 < 32 && ch == u32::from(pri1) { 0x101 } else { 0x1 };
            wr32(dst, base + 0x00, kind);
            wr32(dst, base + 0x04, 1);
            wr32(dst, base + 0x08, 0xffff_d800);
            wr32(dst, base + 0x0c, 0x9600);
            wr32(dst, base + 0x10, 1);
            wr32(dst, base + 0x14, 0x100);
        }
    }
    true
}

/// Translates live R535 `0x2080853b` (`THERMAL_CHANNEL_GET_STATUS`, 264 B) into R580 layout (1832 B).
pub fn translate_therm_ch_status_r535_to_r580(r535: &[u8], r580_out: &mut [u8]) -> bool {
    if r535.len() < SZ_THERM_CH_STATUS_R535 || r580_out.len() < SZ_THERM_CH_STATUS_R580 {
        return false;
    }
    let Some(mask) = rd32(r535, 4) else {
        return false;
    };
    let Some(dst) = r580_out.get_mut(..SZ_THERM_CH_STATUS_R580) else {
        return false;
    };
    dst.fill(0);
    wr32(dst, 0x00, 1);
    wr32(dst, 0x04, mask);
    for ch in 0..32u32 {
        if (mask & (1u32 << ch)) == 0 {
            continue;
        }
        if let Some(raw) = rd32(r535, 8 + (ch as usize) * 8 + 4) {
            let out_off = 0x28 + (ch as usize) * 0x38 + 4;
            wr32(dst, out_off, raw);
        }
    }
    true
}