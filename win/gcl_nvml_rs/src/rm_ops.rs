//! Pure `no_std` GSP-RM device probing, telemetry, power, fan, VF-offset, and field-value
//! workflows orchestrated via the `RmControlFn` callback.

use crate::caps::{
    decode_clk_dom_info, decode_clk_info_v2, decode_fan_info, decode_perf_util_v2,
    decode_pwr_mon_info, decode_pwr_pol_limits, decode_therm_ch_info, decode_therm_channel_temp,
    decode_vf_offset_khz, encode_vf_offset_khz,
};
use crate::policy::select_clock_by_type;
use crate::rm_wire::{
    CMD_FAN_GET_CTRL, CMD_FAN_SET_CTRL, CMD_FAN_STATUS, CMD_PWR_MON_STATUS, CMD_THERM_CH_INFO,
    CMD_THERM_CH_STATUS, CMD_VOLT_RAILS_INFO, NVML_ERROR_INVALID_ARGUMENT,
    NVML_ERROR_NOT_SUPPORTED, NVML_SUCCESS, SZ_FAN_CTRL, SZ_FAN_STATUS, SZ_THERM_CH_INFO_R535,
    SZ_THERM_CH_STATUS_R535, SZ_VOLT_RAILS_INFO_R535, apply_fan_ctrl_override_calibrated, bit_nth,
    decode_fan_status, decode_volt_rails_info, rd32, wr32,
};

pub type RmControlFn =
    extern "C" fn(dev: i32, cmd: u32, buf: *mut u8, len: u32, out_nv: *mut u32) -> i32;
pub type RetainCtxFn = extern "C" fn(dev: i32);

pub const CMD_FAN_INFO: u32 = 0x2080_852e;
pub const SZ_FAN_INFO: usize = 528;
pub const CMD_PWR_MON_INFO: u32 = 0x2080_a612;
pub const SZ_PWR_MON_INFO: usize = 3608;
pub const SZ_PWR_MON_STATUS: usize = 3092;
pub const CMD_PWR_POL_INFO: u32 = 0x2080_a618;
pub const SZ_PWR_POL_INFO: usize = 6944;
pub const CMD_PWR_POL_LIM_GET: u32 = 0x2080_a61f;
pub const SZ_PWR_POL_LIM_GET: usize = 8;
pub const CMD_PWR_POL_LIM_SET: u32 = 0x2080_e61e;
pub const SZ_PWR_POL_LIM_SET: usize = 12;
pub const CMD_CLK_INFO_V2: u32 = 0x2080_9004;
pub const SZ_CLK_INFO_V2: usize = 1544;
pub const CMD_CLK_DOM_INFO: u32 = 0x2080_9029;
pub const SZ_CLK_DOM_INFO: usize = 904;
pub const CMD_CLK_DOM_GET_CTRL: u32 = 0x2080_9030;
pub const CMD_CLK_DOM_SET_CTRL: u32 = 0x2080_d031;
pub const SZ_CLK_DOM_CTRL: usize = 1032;
pub const CMD_PERF_UTIL_V2: u32 = 0x2080_a097;
pub const SZ_PERF_UTIL_V2: usize = 1168;

pub const NVML_FI_DEV_MEMORY_TEMP: u32 = 82;
pub const NVML_FI_DEV_POWER_INSTANT: u32 = 186;
pub const NVML_VALUE_TYPE_UNSIGNED_INT: i32 = 1;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NvmlProbedCaps {
    pub has_therm: i32,
    pub therm_mask: u32,
    pub therm_core_ch: u8,
    pub therm_mem_ch: u8,
    pub has_fan: i32,
    pub fan_mask: u32,
    pub num_fans: u32,
    pub has_pwr_mon: i32,
    pub pwr_mon_mask: u32,
    pub has_pwr_pol: i32,
    pub pwr_pol_idx: u8,
    pub pwr_min_mw: u32,
    pub pwr_def_mw: u32,
    pub pwr_max_mw: u32,
    pub has_clk_dom: i32,
    pub clk_prog_mask: u32,
    pub gpc_idx: i32,
    pub mem_idx: i32,
    pub gpc_min_khz: i32,
    pub gpc_max_khz: i32,
    pub mem_min_khz: i32,
    pub mem_max_khz: i32,
    pub has_volt: i32,
    pub volt_mask: u32,
    pub volt_rail_idx: u8,
}

impl Default for NvmlProbedCaps {
    fn default() -> Self {
        Self {
            has_therm: 0,
            therm_mask: 0,
            therm_core_ch: 0xFF,
            therm_mem_ch: 0xFF,
            has_fan: 0,
            fan_mask: 0,
            num_fans: 0,
            has_pwr_mon: 0,
            pwr_mon_mask: 0,
            has_pwr_pol: 0,
            pwr_pol_idx: 0xFF,
            pwr_min_mw: 0,
            pwr_def_mw: 0,
            pwr_max_mw: 0,
            has_clk_dom: 0,
            clk_prog_mask: 0,
            gpc_idx: -1,
            mem_idx: -1,
            gpc_min_khz: 0,
            gpc_max_khz: 0,
            mem_min_khz: 0,
            mem_max_khz: 0,
            has_volt: 0,
            volt_mask: 0,
            volt_rail_idx: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvmlClockOffset {
    pub version: u32,
    pub clk_type: i32,
    pub pstate: i32,
    pub clock_offset_mhz: i32,
    pub min_clock_offset_mhz: i32,
    pub max_clock_offset_mhz: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvmlFieldValue {
    pub field_id: u32,
    pub scope_id: u32,
    pub timestamp: i64,
    pub latency_usec: i64,
    pub value_type: i32,
    pub nvml_return: i32,
    pub value: u64,
}

const _: () = {
    assert!(core::mem::size_of::<NvmlFieldValue>() == 40);
    assert!(core::mem::offset_of!(NvmlFieldValue, nvml_return) == 28);
    assert!(core::mem::offset_of!(NvmlFieldValue, value) == 32);
};

#[inline]
fn call_rm(rm: RmControlFn, dev: i32, cmd: u32, buf: &mut [u8]) -> bool {
    let mut nv = u32::MAX;
    let rc = rm(dev, cmd, buf.as_mut_ptr(), buf.len() as u32, &mut nv);
    rc == 0 && nv == 0
}

/// Runs the 6-stage dynamic GSP-RM capability probe for a GPU (zero hardcoded SKU tables).
/// Requires `scratch.len() >= SZ_PWR_POL_INFO * 2` (13,888 B) so power policy info can be
/// preserved in-place without large stack allocations.
pub fn probe_device_caps(
    dev: i32,
    rm: RmControlFn,
    retain_ctx: Option<RetainCtxFn>,
    scratch: &mut [u8],
) -> Option<NvmlProbedCaps> {
    if scratch.len() < SZ_PWR_POL_INFO * 2 {
        return None;
    }
    let mut c = NvmlProbedCaps::default();

    // 1. Thermal channels (defer primary ctx retain so telemetry-only monitors avoid grabbing MAP_DOORBELL)
    let req = &mut scratch[..SZ_THERM_CH_INFO_R535];
    req.fill(0);
    let mut therm_ok = call_rm(rm, dev, CMD_THERM_CH_INFO, req);
    if !therm_ok && let Some(retain) = retain_ctx {
        retain(dev);
        let req = &mut scratch[..SZ_THERM_CH_INFO_R535];
        req.fill(0);
        therm_ok = call_rm(rm, dev, CMD_THERM_CH_INFO, req);
    }
    if therm_ok
        && let Some((mask, core_ch, mem_ch)) = decode_therm_ch_info(&scratch[..SZ_THERM_CH_INFO_R535])
    {
        c.has_therm = 1;
        c.therm_mask = mask;
        c.therm_core_ch = core_ch;
        c.therm_mem_ch = mem_ch;
    }

    // 2. Fan coolers (0..N dynamically discovered; 0 on passive/datacenter boards)
    let req = &mut scratch[..SZ_FAN_INFO];
    req.fill(0);
    if call_rm(rm, dev, CMD_FAN_INFO, req)
        && let Some((fmask, nfans)) = decode_fan_info(req)
    {
        c.has_fan = 1;
        c.fan_mask = fmask;
        c.num_fans = nfans;
    }

    // 3. Power monitor channels
    let req = &mut scratch[..SZ_PWR_MON_INFO];
    req.fill(0);
    if call_rm(rm, dev, CMD_PWR_MON_INFO, req)
        && let Some(pm) = decode_pwr_mon_info(req)
    {
        c.has_pwr_mon = 1;
        c.pwr_mon_mask = pm;
    }

    // 4. Power policy limits (dynamic min/default/max mW matching active policy)
    let req = &mut scratch[..SZ_PWR_POL_INFO];
    req.fill(0);
    if call_rm(rm, dev, CMD_PWR_POL_INFO, req) {
        let p0 = req[0x28];
        let p2 = req[0x2a];
        let pol_idx = if p0 != 0xFF {
            1u8
        } else if p2 != 0xFF {
            8u8
        } else {
            0xFFu8
        };
        if pol_idx != 0xFF {
            // Preserve PWR_POL_INFO in the upper half of scratch before issuing LIM_GET
            scratch.copy_within(0..SZ_PWR_POL_INFO, SZ_PWR_POL_INFO);
            let lim_req = &mut scratch[..SZ_PWR_POL_LIM_GET];
            lim_req.fill(0);
            lim_req[0] = pol_idx;
            let active_mw = if call_rm(rm, dev, CMD_PWR_POL_LIM_GET, lim_req) {
                rd32(lim_req, 4).unwrap_or(0)
            } else {
                0
            };
            let saved = &scratch[SZ_PWR_POL_INFO..SZ_PWR_POL_INFO * 2];
            let (mn, df, mx) = decode_pwr_pol_limits(saved, active_mw);
            c.has_pwr_pol = 1;
            c.pwr_pol_idx = pol_idx;
            c.pwr_min_mw = mn;
            c.pwr_def_mw = df;
            c.pwr_max_mw = mx;
        }
    }

    // 5. Programmable clock domains & VBIOS VF offset ranges
    let req = &mut scratch[..SZ_CLK_DOM_INFO];
    req.fill(0);
    if call_rm(rm, dev, CMD_CLK_DOM_INFO, req)
        && let Some(clk) = decode_clk_dom_info(req)
    {
        c.has_clk_dom = 1;
        c.clk_prog_mask = clk.prog_mask;
        c.gpc_idx = clk.gpc_idx;
        c.gpc_min_khz = clk.gpc_min_khz;
        c.gpc_max_khz = clk.gpc_max_khz;
        c.mem_idx = clk.mem_idx;
        c.mem_min_khz = clk.mem_min_khz;
        c.mem_max_khz = clk.mem_max_khz;
    }

    // 6. Voltage rails
    let req = &mut scratch[..SZ_VOLT_RAILS_INFO_R535];
    req.fill(0);
    if call_rm(rm, dev, CMD_VOLT_RAILS_INFO, req)
        && let Some((vm, ri)) = decode_volt_rails_info(req)
    {
        c.has_volt = 1;
        c.volt_mask = vm;
        c.volt_rail_idx = ri;
    }

    Some(c)
}

/// Reads a single thermal channel (°C) via `RM_CMD_THERM_CH_STATUS`.
pub fn get_therm_channel_temp(
    dev: i32,
    rm: RmControlFn,
    scratch: &mut [u8],
    therm_mask: u32,
    ch: u8,
) -> Option<u32> {
    if ch >= 32 || (therm_mask & (1u32 << ch)) == 0 {
        return None;
    }
    let req = scratch.get_mut(..SZ_THERM_CH_STATUS_R535)?;
    req.fill(0);
    wr32(req, 0, 1);
    wr32(req, 4, therm_mask);
    if !call_rm(rm, dev, CMD_THERM_CH_STATUS, req) {
        return None;
    }
    decode_therm_channel_temp(req, ch)
}

/// Reads instantaneous board power usage (mW) via `RM_CMD_PWR_MON_STATUS`.
pub fn get_power_usage_mw(
    dev: i32,
    rm: RmControlFn,
    scratch: &mut [u8],
    pwr_mon_mask: u32,
) -> Option<u32> {
    if pwr_mon_mask == 0 {
        return None;
    }
    let req = scratch.get_mut(..SZ_PWR_MON_STATUS)?;
    req.fill(0);
    wr32(req, 0, 0xFF);
    wr32(req, 4, pwr_mon_mask);
    if !call_rm(rm, dev, CMD_PWR_MON_STATUS, req) {
        return None;
    }
    let mw = rd32(req, 8)?;
    if (1..=2_000_000).contains(&mw) {
        Some(mw)
    } else {
        None
    }
}

/// Reads active power management limit (mW) via `RM_CMD_PWR_POL_LIM_GET`.
pub fn get_power_limit_mw(
    dev: i32,
    rm: RmControlFn,
    scratch: &mut [u8],
    pwr_pol_idx: u8,
) -> Option<u32> {
    let req = scratch.get_mut(..SZ_PWR_POL_LIM_GET)?;
    req.fill(0);
    req[0] = pwr_pol_idx;
    if !call_rm(rm, dev, CMD_PWR_POL_LIM_GET, req) {
        return None;
    }
    let mw = rd32(req, 4)?;
    if mw > 0 { Some(mw) } else { None }
}

/// Validates and applies power management limit (mW) via `RM_CMD_PWR_POL_LIM_SET`.
pub fn set_power_limit_mw(
    dev: i32,
    rm: RmControlFn,
    scratch: &mut [u8],
    pwr_pol_idx: u8,
    min_mw: u32,
    max_mw: u32,
    limit_mw: u32,
) -> i32 {
    if max_mw > 0 && (limit_mw < min_mw || limit_mw > max_mw) {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let Some(req) = scratch.get_mut(..SZ_PWR_POL_LIM_SET) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    req.fill(0);
    req[0] = pwr_pol_idx;
    req[1] = 1;
    wr32(req, 4, limit_mw);
    if call_rm(rm, dev, CMD_PWR_POL_LIM_SET, req) {
        NVML_SUCCESS
    } else {
        NVML_ERROR_NOT_SUPPORTED
    }
}

/// Reads GPU/memory utilization (%) via `RM_CMD_PERF_UTIL_V2`.
pub fn get_utilization_rates(
    dev: i32,
    rm: RmControlFn,
    scratch: &mut [u8],
) -> Option<(u32, u32)> {
    let req = scratch.get_mut(..SZ_PERF_UTIL_V2)?;
    req.fill(0);
    wr32(req, 0, 2);
    wr32(req, 4, 1);
    wr32(req, 0x14, 0x10);
    if !call_rm(rm, dev, CMD_PERF_UTIL_V2, req) {
        return None;
    }
    decode_perf_util_v2(req)
}

/// Reads live clock (MHz) for `clk_type` via `RM_CMD_CLK_INFO_V2`.
pub fn get_clock_info_mhz(
    dev: i32,
    rm: RmControlFn,
    scratch: &mut [u8],
    clk_type: i32,
) -> Option<u32> {
    let req = scratch.get_mut(..SZ_CLK_INFO_V2)?;
    req.fill(0);
    wr32(req, 4, 2);
    wr32(req, 12, 0x01);
    wr32(req, 60, 0x10);
    if !call_rm(rm, dev, CMD_CLK_INFO_V2, req) {
        return None;
    }
    let (gpc, mem) = decode_clk_info_v2(req);
    select_clock_by_type(clk_type, gpc, mem)
}

/// Reads live fan speed (%) via `RM_CMD_FAN_STATUS`.
/// Returns `Err(NVML_ERROR_NOT_SUPPORTED)` when `num_fans == 0` or RM fails,
/// `Err(NVML_ERROR_INVALID_ARGUMENT)` when `fan >= num_fans`.
pub fn get_fan_speed_pct(
    dev: i32,
    rm: RmControlFn,
    scratch: &mut [u8],
    fan_mask: u32,
    num_fans: u32,
    fan: u32,
) -> Result<u32, i32> {
    if num_fans == 0 {
        return Err(NVML_ERROR_NOT_SUPPORTED);
    }
    if fan >= num_fans {
        return Err(NVML_ERROR_INVALID_ARGUMENT);
    }
    let Some(slot) = bit_nth(fan_mask, fan) else {
        return Err(NVML_ERROR_NOT_SUPPORTED);
    };
    let Some(req) = scratch.get_mut(..SZ_FAN_STATUS) else {
        return Err(NVML_ERROR_INVALID_ARGUMENT);
    };
    req.fill(0);
    wr32(req, 4, fan_mask);
    if !call_rm(rm, dev, CMD_FAN_STATUS, req) {
        return Err(NVML_ERROR_NOT_SUPPORTED);
    }
    decode_fan_status(req, slot)
        .map(|(pct, _rpm)| pct)
        .ok_or(NVML_ERROR_NOT_SUPPORTED)
}

/// Applies manual/auto fan policy and optional calibrated duty override via
/// `RM_CMD_FAN_STATUS` (calibration) + `RM_CMD_FAN_GET_CTRL` + `RM_CMD_FAN_SET_CTRL`.
#[allow(clippy::too_many_arguments)]
pub fn apply_fan_ctrl(
    dev: i32,
    rm: RmControlFn,
    scratch: &mut [u8],
    fan_mask: u32,
    num_fans: u32,
    fan: u32,
    set_manual: Option<bool>,
    speed_pct: Option<u32>,
    has_saved: &mut bool,
    saved_ctrl: &mut [u8],
) -> i32 {
    if num_fans == 0 {
        return NVML_ERROR_NOT_SUPPORTED;
    }
    if fan >= num_fans {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let Some(slot) = bit_nth(fan_mask, fan) else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    if scratch.len() < SZ_FAN_CTRL || saved_ctrl.len() < SZ_FAN_CTRL {
        return NVML_ERROR_INVALID_ARGUMENT;
    }

    let mut min_fxp = 0u32;
    let mut max_fxp = 65_536u32;
    if speed_pct.is_some() {
        let st = &mut scratch[..SZ_FAN_STATUS];
        st.fill(0);
        wr32(st, 4, fan_mask);
        if call_rm(rm, dev, CMD_FAN_STATUS, st) {
            let se = 8 + slot * 0x30;
            if let (Some(mn), Some(mx)) = (rd32(st, se + 0x08), rd32(st, se + 0x0c))
                && mx > mn
                && mx <= 65_536
            {
                min_fxp = mn;
                max_fxp = mx;
            }
        }
    }

    let ctrl = &mut scratch[..SZ_FAN_CTRL];
    ctrl.fill(0);
    wr32(ctrl, 4, fan_mask);
    if !call_rm(rm, dev, CMD_FAN_GET_CTRL, ctrl) {
        return NVML_ERROR_NOT_SUPPORTED;
    }
    if !*has_saved {
        saved_ctrl[..SZ_FAN_CTRL].copy_from_slice(ctrl);
        *has_saved = true;
    }
    let e = 8 + slot * 0x38;
    let sv = if *has_saved && e + 0x38 <= saved_ctrl.len() {
        Some(&saved_ctrl[e..e + 0x38])
    } else {
        None
    };
    if !apply_fan_ctrl_override_calibrated(ctrl, slot, set_manual, speed_pct, sv, min_fxp, max_fxp)
    {
        return NVML_ERROR_NOT_SUPPORTED;
    }
    if call_rm(rm, dev, CMD_FAN_SET_CTRL, ctrl) {
        NVML_SUCCESS
    } else {
        NVML_ERROR_NOT_SUPPORTED
    }
}

/// Reads VF clock offset (MHz) for `dom_idx`, scaling kHz by `khz_per_mhz` (1000=GPC, 500=MEM).
pub fn get_vf_offset_mhz(
    dev: i32,
    rm: RmControlFn,
    scratch: &mut [u8],
    dom_idx: i32,
    prog_mask: u32,
    khz_per_mhz: i32,
) -> Result<i32, i32> {
    if dom_idx < 0 || khz_per_mhz <= 0 {
        return Err(NVML_ERROR_NOT_SUPPORTED);
    }
    let Some(req) = scratch.get_mut(..SZ_CLK_DOM_CTRL) else {
        return Err(NVML_ERROR_INVALID_ARGUMENT);
    };
    req.fill(0);
    wr32(req, 4, prog_mask);
    if !call_rm(rm, dev, CMD_CLK_DOM_GET_CTRL, req) {
        return Err(NVML_ERROR_NOT_SUPPORTED);
    }
    let khz = decode_vf_offset_khz(req, dom_idx)?;
    Ok(khz / khz_per_mhz)
}

/// Validates and sets VF clock offset (MHz) for `dom_idx`, scaling by `khz_per_mhz`.
#[allow(clippy::too_many_arguments)]
pub fn set_vf_offset_mhz(
    dev: i32,
    rm: RmControlFn,
    scratch: &mut [u8],
    dom_idx: i32,
    prog_mask: u32,
    min_khz: i32,
    max_khz: i32,
    khz_per_mhz: i32,
    offset_mhz: i32,
) -> i32 {
    if dom_idx < 0 || khz_per_mhz <= 0 {
        return NVML_ERROR_NOT_SUPPORTED;
    }
    let target_khz = i64::from(offset_mhz) * i64::from(khz_per_mhz);
    if target_khz < i64::from(min_khz) || target_khz > i64::from(max_khz) {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let Some(req) = scratch.get_mut(..SZ_CLK_DOM_CTRL) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    req.fill(0);
    wr32(req, 4, prog_mask);
    if !call_rm(rm, dev, CMD_CLK_DOM_GET_CTRL, req) {
        return NVML_ERROR_NOT_SUPPORTED;
    }
    let rc = encode_vf_offset_khz(req, dom_idx, min_khz, max_khz, target_khz as i32);
    if rc != NVML_SUCCESS {
        return rc;
    }
    if call_rm(rm, dev, CMD_CLK_DOM_SET_CTRL, req) {
        NVML_SUCCESS
    } else {
        NVML_ERROR_NOT_SUPPORTED
    }
}

/// Populates `NvmlClockOffset` (`nvmlDeviceGetClockOffsets`) for GPC (`0|1`) or MEM (`2`).
pub fn get_clock_offsets(
    dev: i32,
    rm: RmControlFn,
    scratch: &mut [u8],
    caps: &NvmlProbedCaps,
    info: &mut NvmlClockOffset,
) -> i32 {
    if caps.has_clk_dom == 0 {
        return NVML_ERROR_NOT_SUPPORTED;
    }
    let (dom_idx, min_khz, max_khz, scale) = match info.clk_type {
        0 | 1 => (caps.gpc_idx, caps.gpc_min_khz, caps.gpc_max_khz, 1000),
        2 => (caps.mem_idx, caps.mem_min_khz, caps.mem_max_khz, 500),
        _ => return NVML_ERROR_NOT_SUPPORTED,
    };
    match get_vf_offset_mhz(dev, rm, scratch, dom_idx, caps.clk_prog_mask, scale) {
        Ok(mhz) => {
            info.clock_offset_mhz = mhz;
            info.min_clock_offset_mhz = min_khz / scale;
            info.max_clock_offset_mhz = max_khz / scale;
            NVML_SUCCESS
        }
        Err(e) => e,
    }
}

/// Evaluates a batch of `NvmlFieldValue` queries (`NVML_FI_DEV_MEMORY_TEMP`, `NVML_FI_DEV_POWER_INSTANT`).
pub fn eval_field_values(
    dev: i32,
    rm: RmControlFn,
    scratch: &mut [u8],
    caps: &NvmlProbedCaps,
    values: &mut [NvmlFieldValue],
) {
    for v in values.iter_mut() {
        v.timestamp = 0;
        v.latency_usec = 0;
        v.value_type = NVML_VALUE_TYPE_UNSIGNED_INT;
        v.value = 0;
        v.nvml_return = NVML_ERROR_NOT_SUPPORTED;
        if v.field_id == NVML_FI_DEV_MEMORY_TEMP
            && caps.has_therm != 0
            && caps.therm_mem_ch != 0xFF
        {
            if let Some(tc) =
                get_therm_channel_temp(dev, rm, scratch, caps.therm_mask, caps.therm_mem_ch)
            {
                v.value = u64::from(tc);
                v.nvml_return = NVML_SUCCESS;
            }
        } else if v.field_id == NVML_FI_DEV_POWER_INSTANT && caps.has_pwr_mon != 0 {
            if let Some(mw) = get_power_usage_mw(dev, rm, scratch, caps.pwr_mon_mask) {
                v.value = u64::from(mw);
                v.nvml_return = NVML_SUCCESS;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rm_wire::VOLT_RAIL_DOMAIN_LOGIC;
    use std::sync::Mutex;

    #[derive(Clone, Copy)]
    struct MockGpuProfile {
        therm_mask: u32,
        core_ch: u8,
        mem_ch: u8,
        core_temp_c: i32,
        mem_temp_c: i32,
        fan_mask: u32,
        fan_pct_fxp: u32,
        pwr_mon_mask: u32,
        pwr_usage_mw: u32,
        pwr_min_mw: u32,
        pwr_def_mw: u32,
        pwr_max_mw: u32,
        pwr_active_mw: u32,
        gpc_khz: u32,
        mem_khz: u32,
        gpc_off_khz: i32,
        mem_off_khz: i32,
        gpu_util: u32,
        mem_util: u32,
        require_retain: bool,
    }

    static MOCK_LOCK: Mutex<()> = Mutex::new(());
    static MOCK_STATE: Mutex<Option<(MockGpuProfile, bool, u32, i32, i32)>> = Mutex::new(None);

    extern "C" fn mock_retain(_dev: i32) {
        if let Some(ref mut st) = *MOCK_STATE.lock().unwrap() {
            st.1 = true;
        }
    }

    extern "C" fn mock_rm(_dev: i32, cmd: u32, buf: *mut u8, len: u32, out_nv: *mut u32) -> i32 {
        let mut guard = MOCK_STATE.lock().unwrap();
        let Some((p, retained, ref mut active_pl, ref mut gpc_off, ref mut mem_off)) = *guard
        else {
            unsafe { *out_nv = 1 };
            return -1;
        };
        let s = unsafe { core::slice::from_raw_parts_mut(buf, len as usize) };
        unsafe { *out_nv = 0 };
        match cmd {
            CMD_THERM_CH_INFO => {
                if p.require_retain && !retained {
                    unsafe { *out_nv = 0x56 };
                    return -1;
                }
                wr32(s, 4, p.therm_mask);
                s[8] = p.core_ch;
                s[11] = p.mem_ch;
                0
            }
            CMD_THERM_CH_STATUS => {
                if p.core_ch < 32 {
                    wr32(s, 8 + (p.core_ch as usize) * 8 + 4, (p.core_temp_c << 8) as u32);
                }
                if p.mem_ch < 32 {
                    wr32(s, 8 + (p.mem_ch as usize) * 8 + 4, (p.mem_temp_c << 8) as u32);
                }
                0
            }
            CMD_FAN_INFO => {
                wr32(s, 8, p.fan_mask);
                0
            }
            CMD_FAN_STATUS => {
                for slot in 0..16usize {
                    if (p.fan_mask & (1u32 << slot)) != 0 {
                        let se = 8 + slot * 0x30;
                        wr32(s, se + 0x08, 0x4ccd); // 30% min
                        wr32(s, se + 0x0c, 0x10000); // 100% max
                        wr32(s, se + 0x10, p.fan_pct_fxp);
                        wr32(s, se + 0x24, 1800);
                    }
                }
                0
            }
            CMD_FAN_GET_CTRL => {
                for slot in 0..16usize {
                    if (p.fan_mask & (1u32 << slot)) != 0 {
                        let e = 8 + slot * 0x38;
                        wr32(s, e + 0x08, 2); // AUTO
                    }
                }
                0
            }
            CMD_FAN_SET_CTRL => 0,
            CMD_PWR_MON_INFO => {
                wr32(s, 8, p.pwr_mon_mask);
                0
            }
            CMD_PWR_MON_STATUS => {
                wr32(s, 8, p.pwr_usage_mw);
                0
            }
            CMD_PWR_POL_INFO => {
                s[0x28] = 1;
                wr32(s, 0x48, 0x30);
                wr32(s, 0x50, p.pwr_min_mw);
                wr32(s, 0x54, p.pwr_def_mw);
                wr32(s, 0x58, p.pwr_max_mw);
                0
            }
            CMD_PWR_POL_LIM_GET => {
                wr32(s, 4, *active_pl);
                0
            }
            CMD_PWR_POL_LIM_SET => {
                *active_pl = rd32(s, 4).unwrap_or(*active_pl);
                0
            }
            CMD_CLK_DOM_INFO => {
                wr32(s, 0, 0b101);
                wr32(s, 4, 0b101);
                wr32(s, 8 + 4, 0x01);
                wr32(s, 8 + 0x10, 1_000_000);
                wr32(s, 8 + 0x14, (-500_000i32) as u32);
                let b2 = 8 + 2 * 28;
                wr32(s, b2 + 4, 0x10);
                wr32(s, b2 + 0x10, 1_500_000);
                wr32(s, b2 + 0x14, (-1_000_000i32) as u32);
                0
            }
            CMD_CLK_DOM_GET_CTRL => {
                wr32(s, 8 + 0x08, *gpc_off as u32);
                wr32(s, 8 + 2 * 0x20 + 0x08, *mem_off as u32);
                0
            }
            CMD_CLK_DOM_SET_CTRL => {
                *gpc_off = rd32(s, 8 + 0x08).unwrap() as i32;
                *mem_off = rd32(s, 8 + 2 * 0x20 + 0x08).unwrap() as i32;
                0
            }
            CMD_VOLT_RAILS_INFO => {
                wr32(s, 4, 0x1);
                s[0x3f] = VOLT_RAIL_DOMAIN_LOGIC;
                0
            }
            CMD_PERF_UTIL_V2 => {
                wr32(s, 0x488, 999);
                wr32(s, 0, 2);
                wr32(s, 4, 1);
                wr32(s, 8, p.gpu_util);
                wr32(s, 20, 0x10);
                wr32(s, 24, p.mem_util);
                0
            }
            CMD_CLK_INFO_V2 => {
                wr32(s, 4, 2);
                wr32(s, 12, 0x01);
                wr32(s, 16, p.gpc_khz);
                wr32(s, 60, 0x10);
                wr32(s, 64, p.mem_khz);
                0
            }
            _ => {
                unsafe { *out_nv = 0x56 };
                -1
            }
        }
    }

    fn with_profile<F: FnOnce()>(p: MockGpuProfile, f: F) {
        let _guard = MOCK_LOCK.lock().unwrap();
        *MOCK_STATE.lock().unwrap() =
            Some((p, false, p.pwr_active_mw, p.gpc_off_khz, p.mem_off_khz));
        f();
        *MOCK_STATE.lock().unwrap() = None;
    }

    #[test]
    fn probe_and_telemetry_across_turing_ampere_ada_hopper_blackwell() {
        let profiles = [
            // Turing (RTX 2080 Ti)
            MockGpuProfile {
                therm_mask: 0x1,
                core_ch: 0,
                mem_ch: 0xFF,
                core_temp_c: 64,
                mem_temp_c: 0,
                fan_mask: 0b11,
                fan_pct_fxp: 32_768,
                pwr_mon_mask: 0x1,
                pwr_usage_mw: 215_000,
                pwr_min_mw: 100_000,
                pwr_def_mw: 250_000,
                pwr_max_mw: 300_000,
                pwr_active_mw: 250_000,
                gpc_khz: 1_815_000,
                mem_khz: 7_000_000,
                gpc_off_khz: 75_000,
                mem_off_khz: 250_000,
                gpu_util: 88,
                mem_util: 42,
                require_retain: false,
            },
            // Ampere (RTX 3090, deferred ctx retain)
            MockGpuProfile {
                therm_mask: (1 << 0) | (1 << 28),
                core_ch: 0,
                mem_ch: 28,
                core_temp_c: 62,
                mem_temp_c: 84,
                fan_mask: 0b111,
                fan_pct_fxp: 45_875,
                pwr_mon_mask: 0x3,
                pwr_usage_mw: 310_000,
                pwr_min_mw: 100_000,
                pwr_def_mw: 350_000,
                pwr_max_mw: 375_000,
                pwr_active_mw: 300_000,
                gpc_khz: 1_950_000,
                mem_khz: 9_751_000,
                gpc_off_khz: 120_000,
                mem_off_khz: 500_000,
                gpu_util: 99,
                mem_util: 95,
                require_retain: true,
            },
            // Ada (RTX 4090)
            MockGpuProfile {
                therm_mask: (1 << 0) | (1 << 5),
                core_ch: 0,
                mem_ch: 5,
                core_temp_c: 58,
                mem_temp_c: 72,
                fan_mask: 0b111,
                fan_pct_fxp: 26_214,
                pwr_mon_mask: 0x7,
                pwr_usage_mw: 380_000,
                pwr_min_mw: 150_000,
                pwr_def_mw: 450_000,
                pwr_max_mw: 600_000,
                pwr_active_mw: 450_000,
                gpc_khz: 2_760_000,
                mem_khz: 10_501_000,
                gpc_off_khz: 150_000,
                mem_off_khz: 600_000,
                gpu_util: 100,
                mem_util: 77,
                require_retain: false,
            },
            // Hopper (H100 passive datacenter board: 0 fans)
            MockGpuProfile {
                therm_mask: (1 << 0) | (1 << 2),
                core_ch: 0,
                mem_ch: 2,
                core_temp_c: 51,
                mem_temp_c: 59,
                fan_mask: 0,
                fan_pct_fxp: 0,
                pwr_mon_mask: 0x1,
                pwr_usage_mw: 640_000,
                pwr_min_mw: 200_000,
                pwr_def_mw: 700_000,
                pwr_max_mw: 700_000,
                pwr_active_mw: 700_000,
                gpc_khz: 1_980_000,
                mem_khz: 2_619_000,
                gpc_off_khz: 0,
                mem_off_khz: 0,
                gpu_util: 100,
                mem_util: 92,
                require_retain: false,
            },
            // Blackwell (RTX 5090 / B200)
            MockGpuProfile {
                therm_mask: (1 << 0) | (1 << 3),
                core_ch: 0,
                mem_ch: 3,
                core_temp_c: 66,
                mem_temp_c: 78,
                fan_mask: 0b11,
                fan_pct_fxp: 39_322,
                pwr_mon_mask: 0xF,
                pwr_usage_mw: 540_000,
                pwr_min_mw: 250_000,
                pwr_def_mw: 575_000,
                pwr_max_mw: 600_000,
                pwr_active_mw: 575_000,
                gpc_khz: 2_910_000,
                mem_khz: 14_000_000,
                gpc_off_khz: 200_000,
                mem_off_khz: 750_000,
                gpu_util: 96,
                mem_util: 88,
                require_retain: false,
            },
        ];

        let mut scratch = vec![0u8; 32_768];
        for p in profiles {
            with_profile(p, || {
                let caps = probe_device_caps(0, mock_rm, Some(mock_retain), &mut scratch).unwrap();
                assert_eq!(caps.has_therm, 1);
                assert_eq!(caps.therm_core_ch, p.core_ch);
                assert_eq!(caps.therm_mem_ch, p.mem_ch);
                assert_eq!(caps.num_fans, p.fan_mask.count_ones());
                assert_eq!((caps.pwr_min_mw, caps.pwr_def_mw, caps.pwr_max_mw), (p.pwr_min_mw, p.pwr_def_mw, p.pwr_max_mw));
                assert_eq!(caps.has_volt, 1);

                assert_eq!(
                    get_therm_channel_temp(0, mock_rm, &mut scratch, caps.therm_mask, caps.therm_core_ch),
                    Some(p.core_temp_c as u32)
                );
                assert_eq!(
                    get_power_usage_mw(0, mock_rm, &mut scratch, caps.pwr_mon_mask),
                    Some(p.pwr_usage_mw)
                );
                assert_eq!(
                    get_power_limit_mw(0, mock_rm, &mut scratch, caps.pwr_pol_idx),
                    Some(p.pwr_active_mw)
                );
                assert_eq!(
                    get_utilization_rates(0, mock_rm, &mut scratch),
                    Some((p.gpu_util, p.mem_util))
                );
                assert_eq!(
                    get_clock_info_mhz(0, mock_rm, &mut scratch, 0),
                    Some(p.gpc_khz / 1000)
                );
                assert_eq!(
                    get_clock_info_mhz(0, mock_rm, &mut scratch, 2),
                    Some(p.mem_khz / 1000)
                );

                // Power limit clamping & update
                assert_eq!(
                    set_power_limit_mw(0, mock_rm, &mut scratch, caps.pwr_pol_idx, caps.pwr_min_mw, caps.pwr_max_mw, caps.pwr_min_mw - 1),
                    NVML_ERROR_INVALID_ARGUMENT
                );
                assert_eq!(
                    set_power_limit_mw(0, mock_rm, &mut scratch, caps.pwr_pol_idx, caps.pwr_min_mw, caps.pwr_max_mw, caps.pwr_max_mw + 1),
                    NVML_ERROR_INVALID_ARGUMENT
                );
                assert_eq!(
                    set_power_limit_mw(0, mock_rm, &mut scratch, caps.pwr_pol_idx, caps.pwr_min_mw, caps.pwr_max_mw, caps.pwr_min_mw),
                    NVML_SUCCESS
                );
                assert_eq!(
                    get_power_limit_mw(0, mock_rm, &mut scratch, caps.pwr_pol_idx),
                    Some(caps.pwr_min_mw)
                );

                // Fan behavior (passive Hopper vs active boards)
                if caps.num_fans == 0 {
                    assert_eq!(
                        get_fan_speed_pct(0, mock_rm, &mut scratch, caps.fan_mask, caps.num_fans, 0),
                        Err(NVML_ERROR_NOT_SUPPORTED)
                    );
                } else {
                    assert!(get_fan_speed_pct(0, mock_rm, &mut scratch, caps.fan_mask, caps.num_fans, 0).is_ok());
                    assert_eq!(
                        get_fan_speed_pct(0, mock_rm, &mut scratch, caps.fan_mask, caps.num_fans, caps.num_fans),
                        Err(NVML_ERROR_INVALID_ARGUMENT)
                    );
                    let mut has_saved = false;
                    let mut saved_ctrl = vec![0u8; SZ_FAN_CTRL];
                    assert_eq!(
                        apply_fan_ctrl(0, mock_rm, &mut scratch, caps.fan_mask, caps.num_fans, 0, Some(true), Some(65), &mut has_saved, &mut saved_ctrl),
                        NVML_SUCCESS
                    );
                    assert!(has_saved);
                    assert_eq!(
                        apply_fan_ctrl(0, mock_rm, &mut scratch, caps.fan_mask, caps.num_fans, 0, Some(false), None, &mut has_saved, &mut saved_ctrl),
                        NVML_SUCCESS
                    );
                }

                // VF offsets & unified NvmlClockOffset
                let mut gpc_co = NvmlClockOffset { clk_type: 0, ..Default::default() };
                assert_eq!(get_clock_offsets(0, mock_rm, &mut scratch, &caps, &mut gpc_co), NVML_SUCCESS);
                assert_eq!(gpc_co.clock_offset_mhz, p.gpc_off_khz / 1000);
                assert_eq!((gpc_co.min_clock_offset_mhz, gpc_co.max_clock_offset_mhz), (-500, 1000));

                let mut mem_co = NvmlClockOffset { clk_type: 2, ..Default::default() };
                assert_eq!(get_clock_offsets(0, mock_rm, &mut scratch, &caps, &mut mem_co), NVML_SUCCESS);
                assert_eq!(mem_co.clock_offset_mhz, p.mem_off_khz / 500);
                assert_eq!((mem_co.min_clock_offset_mhz, mem_co.max_clock_offset_mhz), (-2000, 3000));

                assert_eq!(
                    set_vf_offset_mhz(0, mock_rm, &mut scratch, caps.gpc_idx, caps.clk_prog_mask, caps.gpc_min_khz, caps.gpc_max_khz, 1000, 250),
                    NVML_SUCCESS
                );
                assert_eq!(
                    get_vf_offset_mhz(0, mock_rm, &mut scratch, caps.gpc_idx, caps.clk_prog_mask, 1000),
                    Ok(250)
                );
                // Out-of-bounds VF offset rejected
                assert_eq!(
                    set_vf_offset_mhz(0, mock_rm, &mut scratch, caps.gpc_idx, caps.clk_prog_mask, caps.gpc_min_khz, caps.gpc_max_khz, 1000, 9999),
                    NVML_ERROR_INVALID_ARGUMENT
                );

                // Field values batch
                let mut fvs = [
                    NvmlFieldValue { field_id: NVML_FI_DEV_MEMORY_TEMP, ..Default::default() },
                    NvmlFieldValue { field_id: NVML_FI_DEV_POWER_INSTANT, ..Default::default() },
                    NvmlFieldValue { field_id: 9999, ..Default::default() },
                ];
                eval_field_values(0, mock_rm, &mut scratch, &caps, &mut fvs);
                if p.mem_ch != 0xFF {
                    assert_eq!(fvs[0].nvml_return, NVML_SUCCESS);
                    assert_eq!(fvs[0].value, p.mem_temp_c as u64);
                } else {
                    assert_eq!(fvs[0].nvml_return, NVML_ERROR_NOT_SUPPORTED);
                }
                assert_eq!(fvs[1].nvml_return, NVML_SUCCESS);
                assert_eq!(fvs[1].value, p.pwr_usage_mw as u64);
                assert_eq!(fvs[2].nvml_return, NVML_ERROR_NOT_SUPPORTED);
            });
        }
    }

    #[test]
    fn edge_and_invalid_inputs_rejected_cleanly() {
        let _guard = MOCK_LOCK.lock().unwrap();
        *MOCK_STATE.lock().unwrap() = None;
        let mut tiny = [0u8; 64];
        assert!(probe_device_caps(0, mock_rm, None, &mut tiny).is_none());
        assert_eq!(get_therm_channel_temp(0, mock_rm, &mut tiny, 0x1, 32), None);
        assert_eq!(get_power_usage_mw(0, mock_rm, &mut tiny, 0), None);
        assert_eq!(get_power_usage_mw(0, mock_rm, &mut tiny, 1), None);
        assert_eq!(
            set_power_limit_mw(0, mock_rm, &mut tiny[..8], 1, 100_000, 350_000, 200_000),
            NVML_ERROR_INVALID_ARGUMENT
        );
        assert_eq!(
            set_power_limit_mw(0, mock_rm, &mut tiny, 1, 100_000, 350_000, 200_000),
            NVML_ERROR_NOT_SUPPORTED
        );
        assert_eq!(
            get_vf_offset_mhz(0, mock_rm, &mut tiny, -1, 1, 1000),
            Err(NVML_ERROR_NOT_SUPPORTED)
        );
        assert_eq!(
            set_vf_offset_mhz(0, mock_rm, &mut tiny, 0, 1, -1000, 1000, 0, 0),
            NVML_ERROR_NOT_SUPPORTED
        );
        let caps = NvmlProbedCaps::default();
        let mut co = NvmlClockOffset { clk_type: 99, ..Default::default() };
        assert_eq!(get_clock_offsets(0, mock_rm, &mut tiny, &caps, &mut co), NVML_ERROR_NOT_SUPPORTED);
    }
}
