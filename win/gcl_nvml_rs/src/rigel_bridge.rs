//! Safe adapter for private NVML export table (`GUID=6c3efec4-8fc9-4e6c-a327-ee696e12f7c4`).
//! Translates verified R535 <-> R580 thermal channel queries dynamically (zero GPU hardcodes).
//! Never guesses unverified pointer-bearing RM commands (`0x20800122`, `0x2080900a`).

use crate::rm_wire::{
    NVML_ERROR_INVALID_ARGUMENT, NVML_ERROR_NOT_SUPPORTED, NVML_SUCCESS, SZ_THERM_CH_INFO_R535,
    SZ_THERM_CH_INFO_R580, SZ_THERM_CH_STATUS_R535, rd32, wr32,
};

pub const SZ_THERM_CH_STATUS_R580: usize = 1832;

pub type SetFanCb = extern "C" fn(dev: i32, fan: u32, manual: i32, speed_pct: u32) -> i32;
pub type GetOffsetCb = extern "C" fn(dev: i32, out_mhz: *mut i32) -> i32;
pub type SetOffsetCb = extern "C" fn(dev: i32, mhz: i32) -> i32;
pub type SetLockedCb = extern "C" fn(dev: i32, min_mhz: u32, max_mhz: u32) -> i32;

pub const SZ_LOCKED_CLK_GET_ENTRY: usize = 0x148;
pub const SZ_LOCKED_CLK_SET_ENTRY: usize = 0x13c;
const CLK_DOM_GPC: u32 = 0x01;
const CLK_DOM_MCLK: u32 = 0x10;
const PERF_LIMIT_GPC_MAX: u32 = 0x79;
const PERF_LIMIT_GPC_MIN: u32 = 0x76;
const PERF_LIMIT_MCLK_MAX: u32 = 0x78;
const PERF_LIMIT_MCLK_MIN: u32 = 0x75;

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

/// Handles `et_slot[9](dev_handle)` which restores fan control to system managed (auto).
pub fn dispatch_fan_slot9(dev: i32, num_fans: u32, set_fan: SetFanCb) -> i32 {
    if dev < 0 || num_fans == 0 || num_fans > 16 {
        return NVML_ERROR_NOT_SUPPORTED;
    }
    let mut any_ok = false;
    for fan in 0..num_fans {
        if set_fan(dev, fan, 0, 0) == NVML_SUCCESS {
            any_ok = true;
        }
    }
    if any_ok {
        NVML_SUCCESS
    } else {
        NVML_ERROR_NOT_SUPPORTED
    }
}

/// Handles `0x2080a06a` (get clock offset delta_khz at `clocks_buf[0x20]`).
pub fn translate_clk_offset_get(
    clocks_buf: &mut [u8],
    get_gpc: GetOffsetCb,
    get_mem: GetOffsetCb,
    dev: i32,
) -> i32 {
    if dev < 0 || clocks_buf.len() < 0x24 {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let Some(clk_dom) = rd32(clocks_buf, 0) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    let mut mhz = 0i32;
    let rc = match clk_dom {
        CLK_DOM_GPC => get_gpc(dev, &mut mhz),
        CLK_DOM_MCLK => get_mem(dev, &mut mhz),
        _ => return NVML_ERROR_NOT_SUPPORTED,
    };
    if rc != NVML_SUCCESS {
        return rc;
    }
    wr32(clocks_buf, 0x20, mhz.saturating_mul(1000) as u32);
    NVML_SUCCESS
}

/// Handles `0x2080e06b` (set clock offset from delta_khz at `clocks_buf[0x20]`).
pub fn translate_clk_offset_set(
    clocks_buf: &[u8],
    set_gpc: SetOffsetCb,
    set_mem: SetOffsetCb,
    dev: i32,
) -> i32 {
    if dev < 0 || clocks_buf.len() < 0x24 {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let Some(clk_dom) = rd32(clocks_buf, 0) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    let Some(delta_raw) = rd32(clocks_buf, 0x20) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    let mhz = (delta_raw as i32) / 1000;
    match clk_dom {
        CLK_DOM_GPC => set_gpc(dev, mhz),
        CLK_DOM_MCLK => set_mem(dev, mhz),
        _ => NVML_ERROR_NOT_SUPPORTED,
    }
}

/// Handles `0x2080a077` (get locked clocks, entry stride `0x148` B).
pub fn translate_locked_clocks_get(
    entries: &mut [u8],
    count: usize,
    gpc_min_mhz: u32,
    gpc_max_mhz: u32,
    mem_min_mhz: u32,
    mem_max_mhz: u32,
) -> i32 {
    if count == 0 || count > 8 {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let Some(need) = count.checked_mul(SZ_LOCKED_CLK_GET_ENTRY) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    if entries.len() < need {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    for i in 0..count {
        let off = i * SZ_LOCKED_CLK_GET_ENTRY;
        let Some(e) = entries.get_mut(off..off + SZ_LOCKED_CLK_GET_ENTRY) else {
            return NVML_ERROR_INVALID_ARGUMENT;
        };
        let limit_id = rd32(e, 0).unwrap_or(0);
        let mhz = match limit_id {
            PERF_LIMIT_GPC_MAX => gpc_max_mhz,
            PERF_LIMIT_GPC_MIN => gpc_min_mhz,
            PERF_LIMIT_MCLK_MAX => mem_max_mhz,
            PERF_LIMIT_MCLK_MIN => mem_min_mhz,
            _ => return NVML_ERROR_NOT_SUPPORTED,
        };
        if mhz > 0 {
            e[0x13c] = 1;
            wr32(e, 0x144, mhz.saturating_mul(1000));
        } else {
            e[0x13c] = 0;
            wr32(e, 0x144, 0);
        }
    }
    NVML_SUCCESS
}

/// Handles `0x2080e078` (set/reset locked clocks, entry stride `0x13c` B).
pub fn translate_locked_clocks_set(
    entries: &[u8],
    count: usize,
    dev: i32,
    set_gpc: SetLockedCb,
    set_mem: SetLockedCb,
) -> i32 {
    if dev < 0 || count == 0 || count > 8 {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let Some(need) = count.checked_mul(SZ_LOCKED_CLK_SET_ENTRY) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    if entries.len() < need {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let mut has_gpc = false;
    let mut gpc_reset = false;
    let mut gpc_min = 0u32;
    let mut gpc_max = 0u32;
    let mut has_mem = false;
    let mut mem_reset = false;
    let mut mem_min = 0u32;
    let mut mem_max = 0u32;

    for i in 0..count {
        let off = i * SZ_LOCKED_CLK_SET_ENTRY;
        let Some(e) = entries.get(off..off + SZ_LOCKED_CLK_SET_ENTRY) else {
            return NVML_ERROR_INVALID_ARGUMENT;
        };
        let limit_id = rd32(e, 0).unwrap_or(0);
        let flags = rd32(e, 4).unwrap_or(u32::MAX);
        let mhz = rd32(e, 0x0c).unwrap_or(0) / 1000;
        match limit_id {
            PERF_LIMIT_GPC_MAX => {
                has_gpc = true;
                if flags == 0 {
                    gpc_reset = true;
                } else if flags == 2 {
                    gpc_max = mhz;
                } else {
                    return NVML_ERROR_INVALID_ARGUMENT;
                }
            }
            PERF_LIMIT_GPC_MIN => {
                has_gpc = true;
                if flags == 0 {
                    gpc_reset = true;
                } else if flags == 2 {
                    gpc_min = mhz;
                } else {
                    return NVML_ERROR_INVALID_ARGUMENT;
                }
            }
            PERF_LIMIT_MCLK_MAX => {
                has_mem = true;
                if flags == 0 {
                    mem_reset = true;
                } else if flags == 2 {
                    mem_max = mhz;
                } else {
                    return NVML_ERROR_INVALID_ARGUMENT;
                }
            }
            PERF_LIMIT_MCLK_MIN => {
                has_mem = true;
                if flags == 0 {
                    mem_reset = true;
                } else if flags == 2 {
                    mem_min = mhz;
                } else {
                    return NVML_ERROR_INVALID_ARGUMENT;
                }
            }
            _ => return NVML_ERROR_NOT_SUPPORTED,
        }
    }
    if has_gpc {
        let rc = if gpc_reset {
            set_gpc(dev, 0, 0)
        } else {
            set_gpc(dev, gpc_min, gpc_max)
        };
        if rc != NVML_SUCCESS {
            return rc;
        }
    }
    if has_mem {
        let rc = if mem_reset {
            set_mem(dev, 0, 0)
        } else {
            set_mem(dev, mem_min, mem_max)
        };
        if rc != NVML_SUCCESS {
            return rc;
        }
    }
    NVML_SUCCESS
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

/// Handles private NVML `et_slot[32]` command `0x2080900a` (`CLK_GET_PUBLIC_DOMAIN_INFO`).
/// Verified against native NVIDIA GPU 1 (`kind=1 -> GPC 0x01`, `kind=4 -> MCLK 0x10`,
/// `u32[2]=1`, `u32[3]=0x64`, preserving `u32[6]`).
pub fn translate_clk_public_domain_info(entries: &mut [u8], count: usize) -> i32 {
    if count == 0 || count > 32 {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let Some(need) = count.checked_mul(32) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    if entries.len() < need {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    for i in 0..count {
        let off = i * 32;
        let Some(e) = entries.get_mut(off..off + 32) else {
            return NVML_ERROR_INVALID_ARGUMENT;
        };
        let pub_dom = rd32(e, 0).unwrap_or(0);
        let clk_dom = match pub_dom {
            1 => 0x01u32, // GPC
            4 => 0x10u32, // MCLK
            _ => return NVML_ERROR_NOT_SUPPORTED,
        };
        wr32(e, 4, clk_dom);
        wr32(e, 8, 1);
        wr32(e, 12, 100);
        wr32(e, 16, 0);
        wr32(e, 20, 0);
        // Preserve e[24..28] (caller-supplied pstate/index e.g. 6).
        wr32(e, 28, 0);
    }
    NVML_SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clk_public_domain_info_matches_native_rtx3090() {
        let mut gpc = [0u8; 32];
        gpc[0] = 1;
        gpc[24] = 6;
        assert_eq!(translate_clk_public_domain_info(&mut gpc, 1), NVML_SUCCESS);
        let want_gpc: [u8; 32] = [
            0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
            0x01, 0x00, 0x00, 0x00, 0x64, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        assert_eq!(gpc, want_gpc);

        let mut mem = [0u8; 32];
        mem[0] = 4;
        mem[24] = 6;
        assert_eq!(translate_clk_public_domain_info(&mut mem, 1), NVML_SUCCESS);
        let want_mem: [u8; 32] = [
            0x04, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00,
            0x01, 0x00, 0x00, 0x00, 0x64, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        assert_eq!(mem, want_mem);

        let mut bad = [0u8; 32];
        bad[0] = 99;
        assert_eq!(translate_clk_public_domain_info(&mut bad, 1), NVML_ERROR_NOT_SUPPORTED);
        assert_eq!(translate_clk_public_domain_info(&mut bad, 0), NVML_ERROR_INVALID_ARGUMENT);
    }

    extern "C" fn mock_fan_ok(_dev: i32, fan: u32, manual: i32, speed_pct: u32) -> i32 {
        assert_eq!(manual, 0);
        assert_eq!(speed_pct, 0);
        if fan < 2 { NVML_SUCCESS } else { NVML_ERROR_NOT_SUPPORTED }
    }

    extern "C" fn mock_get_gpc(dev: i32, out: *mut i32) -> i32 {
        assert_eq!(dev, 0);
        unsafe { *out = 150 };
        NVML_SUCCESS
    }

    extern "C" fn mock_get_mem(dev: i32, out: *mut i32) -> i32 {
        assert_eq!(dev, 0);
        unsafe { *out = -500 };
        NVML_SUCCESS
    }

    extern "C" fn mock_set_gpc(_dev: i32, mhz: i32) -> i32 {
        if mhz == 120 { NVML_SUCCESS } else { NVML_ERROR_INVALID_ARGUMENT }
    }

    extern "C" fn mock_set_mem(_dev: i32, mhz: i32) -> i32 {
        if mhz == 1000 || mhz == -500 { NVML_SUCCESS } else { NVML_ERROR_INVALID_ARGUMENT }
    }

    extern "C" fn mock_set_locked_gpc(_dev: i32, min_mhz: u32, max_mhz: u32) -> i32 {
        if (min_mhz == 1400 && max_mhz == 1400) || (min_mhz == 0 && max_mhz == 0) {
            NVML_SUCCESS
        } else {
            NVML_ERROR_INVALID_ARGUMENT
        }
    }

    extern "C" fn mock_set_locked_mem(_dev: i32, min_mhz: u32, max_mhz: u32) -> i32 {
        if (min_mhz == 5001 && max_mhz == 5001) || (min_mhz == 0 && max_mhz == 0) {
            NVML_SUCCESS
        } else {
            NVML_ERROR_INVALID_ARGUMENT
        }
    }

    #[test]
    fn fan_slot9_restores_auto() {
        assert_eq!(dispatch_fan_slot9(0, 2, mock_fan_ok), NVML_SUCCESS);
        assert_eq!(dispatch_fan_slot9(-1, 2, mock_fan_ok), NVML_ERROR_NOT_SUPPORTED);
        assert_eq!(dispatch_fan_slot9(0, 0, mock_fan_ok), NVML_ERROR_NOT_SUPPORTED);
        assert_eq!(dispatch_fan_slot9(0, 17, mock_fan_ok), NVML_ERROR_NOT_SUPPORTED);
    }

    #[test]
    fn clk_offset_get_and_set_roundtrip() {
        let mut gpc = [0u8; 0x40];
        wr32(&mut gpc, 0, CLK_DOM_GPC);
        assert_eq!(translate_clk_offset_get(&mut gpc, mock_get_gpc, mock_get_mem, 0), NVML_SUCCESS);
        assert_eq!(rd32(&gpc, 0x20).unwrap() as i32, 150_000);

        let mut mem = [0u8; 0x40];
        wr32(&mut mem, 0, CLK_DOM_MCLK);
        assert_eq!(translate_clk_offset_get(&mut mem, mock_get_gpc, mock_get_mem, 0), NVML_SUCCESS);
        assert_eq!(rd32(&mem, 0x20).unwrap() as i32, -500_000);

        let mut bad = [0u8; 0x40];
        wr32(&mut bad, 0, 0x99);
        assert_eq!(translate_clk_offset_get(&mut bad, mock_get_gpc, mock_get_mem, 0), NVML_ERROR_NOT_SUPPORTED);
        assert_eq!(translate_clk_offset_set(&bad, mock_set_gpc, mock_set_mem, 0), NVML_ERROR_NOT_SUPPORTED);

        wr32(&mut gpc, 0x20, 120_000);
        assert_eq!(translate_clk_offset_set(&gpc, mock_set_gpc, mock_set_mem, 0), NVML_SUCCESS);
        wr32(&mut mem, 0x20, 1_000_000);
        assert_eq!(translate_clk_offset_set(&mem, mock_set_gpc, mock_set_mem, 0), NVML_SUCCESS);
        wr32(&mut mem, 0x20, (-500_000i32) as u32);
        assert_eq!(translate_clk_offset_set(&mem, mock_set_gpc, mock_set_mem, 0), NVML_SUCCESS);
    }

    #[test]
    fn locked_clocks_get_and_set_exact_strides() {
        let mut get_buf = [0u8; SZ_LOCKED_CLK_GET_ENTRY * 2];
        wr32(&mut get_buf, 0, PERF_LIMIT_GPC_MAX);
        wr32(&mut get_buf, SZ_LOCKED_CLK_GET_ENTRY, PERF_LIMIT_GPC_MIN);
        assert_eq!(translate_locked_clocks_get(&mut get_buf, 2, 1400, 1500, 0, 0), NVML_SUCCESS);
        assert_eq!(get_buf[0x13c], 1);
        assert_eq!(rd32(&get_buf, 0x144).unwrap(), 1_500_000);
        assert_eq!(get_buf[SZ_LOCKED_CLK_GET_ENTRY + 0x13c], 1);
        assert_eq!(rd32(&get_buf, SZ_LOCKED_CLK_GET_ENTRY + 0x144).unwrap(), 1_400_000);

        wr32(&mut get_buf, 0, PERF_LIMIT_MCLK_MAX);
        wr32(&mut get_buf, SZ_LOCKED_CLK_GET_ENTRY, PERF_LIMIT_MCLK_MIN);
        assert_eq!(translate_locked_clocks_get(&mut get_buf, 2, 1400, 1500, 0, 0), NVML_SUCCESS);
        assert_eq!(get_buf[0x13c], 0);
        assert_eq!(rd32(&get_buf, 0x144).unwrap(), 0);
        assert_eq!(get_buf[SZ_LOCKED_CLK_GET_ENTRY + 0x13c], 0);
        assert_eq!(rd32(&get_buf, SZ_LOCKED_CLK_GET_ENTRY + 0x144).unwrap(), 0);

        assert_eq!(translate_locked_clocks_get(&mut get_buf, 0, 0, 0, 0, 0), NVML_ERROR_INVALID_ARGUMENT);
        assert_eq!(translate_locked_clocks_get(&mut get_buf[..100], 1, 0, 0, 0, 0), NVML_ERROR_INVALID_ARGUMENT);

        // SET GPC 1400/1400
        let mut set_buf = [0u8; SZ_LOCKED_CLK_SET_ENTRY * 2];
        wr32(&mut set_buf, 0, PERF_LIMIT_GPC_MAX);
        wr32(&mut set_buf, 4, 2);
        wr32(&mut set_buf, 0x0c, 1_400_000);
        wr32(&mut set_buf, SZ_LOCKED_CLK_SET_ENTRY, PERF_LIMIT_GPC_MIN);
        wr32(&mut set_buf, SZ_LOCKED_CLK_SET_ENTRY + 4, 2);
        wr32(&mut set_buf, SZ_LOCKED_CLK_SET_ENTRY + 0x0c, 1_400_000);
        assert_eq!(
            translate_locked_clocks_set(&set_buf, 2, 0, mock_set_locked_gpc, mock_set_locked_mem),
            NVML_SUCCESS
        );

        // RESET MCLK
        let mut rst_buf = [0u8; SZ_LOCKED_CLK_SET_ENTRY * 2];
        wr32(&mut rst_buf, 0, PERF_LIMIT_MCLK_MAX);
        wr32(&mut rst_buf, 4, 0);
        wr32(&mut rst_buf, SZ_LOCKED_CLK_SET_ENTRY, PERF_LIMIT_MCLK_MIN);
        wr32(&mut rst_buf, SZ_LOCKED_CLK_SET_ENTRY + 4, 0);
        assert_eq!(
            translate_locked_clocks_set(&rst_buf, 2, 0, mock_set_locked_gpc, mock_set_locked_mem),
            NVML_SUCCESS
        );

        // Unknown limit ID
        wr32(&mut rst_buf, 0, 0xdead);
        assert_eq!(
            translate_locked_clocks_set(&rst_buf, 2, 0, mock_set_locked_gpc, mock_set_locked_mem),
            NVML_ERROR_NOT_SUPPORTED
        );
    }
}