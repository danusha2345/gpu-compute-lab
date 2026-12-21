//! Thin `extern "C"` FFI surface for linking `gcl_nvml_rs.lib` into `nvml.dll`.

use crate::rigel_bridge::{SetFanCb, dispatch_fan_slot8};
use crate::rm_wire::{
    CLK_DOMAIN_GPC, CLK_DOMAIN_MCLK, CMD_FAN_GET_CTRL, CMD_FAN_STATUS,
    CMD_PERF_GET_CUR_PSTATE_IDX, CMD_PERF_LIMITS_SET_STATUS_V2, CMD_THERM_EVENT_TEMP,
    CMD_VOLT_RAILS_STATUS, NVML_ERROR_INVALID_ARGUMENT, NVML_ERROR_NOT_SUPPORTED, NVML_SUCCESS,
    SZ_FAN_CTRL, SZ_FAN_STATUS, SZ_PERF_GET_CUR_PSTATE_IDX, SZ_PERF_LIMITS_SET_STATUS_V2,
    SZ_THERM_EVENT_TEMP, SZ_VOLT_RAILS_STATUS_R535, apply_fan_ctrl_override, apply_fan_ctrl_override_calibrated, bit_nth,
    decode_fan_policy, decode_fan_status, decode_pstate_index, decode_therm_event_c,
    decode_volt_rails_info, decode_volt_rails_status_mv, encode_locked_clocks_req,
    encode_therm_event_req, encode_volt_rails_status_req, encode_voltage_cap_req,
    therm_event_for_threshold, wr32,
};

pub type RmControlFn =
    extern "C" fn(dev: i32, cmd: u32, buf: *mut u8, len: u32, out_nv: *mut u32) -> i32;

fn call_rm(rm: RmControlFn, dev: i32, cmd: u32, buf: &mut [u8]) -> bool {
    let mut nv = u32::MAX;
    let rc = rm(dev, cmd, buf.as_mut_ptr(), buf.len() as u32, &mut nv);
    rc == 0 && nv == 0
}

unsafe fn slice_mut<'a>(ptr: *mut u8, len: u32) -> Option<&'a mut [u8]> {
    if ptr.is_null() || len == 0 {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts_mut(ptr, len as usize) })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_set_locked_clocks(
    dev: i32,
    rm: Option<RmControlFn>,
    buf: *mut u8,
    cap: u32,
    clk_domain: u32,
    min_mhz: u32,
    max_mhz: u32,
) -> i32 {
    let Some(rm) = rm else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    let Some(b) = (unsafe { slice_mut(buf, cap) }) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    if let Err(e) = encode_locked_clocks_req(b, clk_domain, min_mhz, max_mhz) {
        return e;
    }
    if call_rm(rm, dev, CMD_PERF_LIMITS_SET_STATUS_V2, &mut b[..SZ_PERF_LIMITS_SET_STATUS_V2]) {
        NVML_SUCCESS
    } else {
        NVML_ERROR_NOT_SUPPORTED
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_set_gpu_locked_clocks(
    dev: i32,
    rm: Option<RmControlFn>,
    buf: *mut u8,
    cap: u32,
    min_mhz: u32,
    max_mhz: u32,
) -> i32 {
    gcl_nvml_rs_set_locked_clocks(dev, rm, buf, cap, CLK_DOMAIN_GPC, min_mhz, max_mhz)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_set_mem_locked_clocks(
    dev: i32,
    rm: Option<RmControlFn>,
    buf: *mut u8,
    cap: u32,
    min_mhz: u32,
    max_mhz: u32,
) -> i32 {
    gcl_nvml_rs_set_locked_clocks(dev, rm, buf, cap, CLK_DOMAIN_MCLK, min_mhz, max_mhz)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_set_voltage_cap_uv(
    dev: i32,
    rm: Option<RmControlFn>,
    buf: *mut u8,
    cap: u32,
    volt_uv: u32,
) -> i32 {
    let Some(rm) = rm else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    let Some(b) = (unsafe { slice_mut(buf, cap) }) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    if let Err(e) = encode_voltage_cap_req(b, volt_uv) {
        return e;
    }
    if call_rm(rm, dev, CMD_PERF_LIMITS_SET_STATUS_V2, &mut b[..SZ_PERF_LIMITS_SET_STATUS_V2]) {
        NVML_SUCCESS
    } else {
        NVML_ERROR_NOT_SUPPORTED
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_decode_volt_info(
    buf: *const u8,
    len: u32,
    out_mask: *mut u32,
    out_rail_idx: *mut u8,
) -> i32 {
    if buf.is_null() || out_mask.is_null() || out_rail_idx.is_null() {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let slice = unsafe { core::slice::from_raw_parts(buf, len as usize) };
    let Some((mask, idx)) = decode_volt_rails_info(slice) else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    unsafe {
        *out_mask = mask;
        *out_rail_idx = idx;
    }
    NVML_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_get_core_voltage_mv(
    dev: i32,
    rm: Option<RmControlFn>,
    buf: *mut u8,
    cap: u32,
    volt_mask: u32,
    rail_idx: u8,
    out_mv: *mut u32,
) -> i32 {
    let Some(rm) = rm else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    if out_mv.is_null() {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let Some(b) = (unsafe { slice_mut(buf, cap) }) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    if !encode_volt_rails_status_req(b, volt_mask) {
        return NVML_ERROR_NOT_SUPPORTED;
    }
    if !call_rm(rm, dev, CMD_VOLT_RAILS_STATUS, &mut b[..SZ_VOLT_RAILS_STATUS_R535]) {
        return NVML_ERROR_NOT_SUPPORTED;
    }
    let Some(mv) = decode_volt_rails_status_mv(&b[..SZ_VOLT_RAILS_STATUS_R535], rail_idx) else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    unsafe {
        *out_mv = mv;
    }
    NVML_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_get_pstate(
    dev: i32,
    rm: Option<RmControlFn>,
    buf: *mut u8,
    cap: u32,
    out_pstate: *mut u32,
) -> i32 {
    let Some(rm) = rm else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    if out_pstate.is_null() {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let Some(b) = (unsafe { slice_mut(buf, cap) }) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    let Some(req) = b.get_mut(..SZ_PERF_GET_CUR_PSTATE_IDX) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    req.fill(0);
    if !call_rm(rm, dev, CMD_PERF_GET_CUR_PSTATE_IDX, req) {
        return NVML_ERROR_NOT_SUPPORTED;
    }
    let Some(ps) = decode_pstate_index(req) else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    unsafe {
        *out_pstate = ps;
    }
    NVML_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_get_temp_threshold(
    dev: i32,
    rm: Option<RmControlFn>,
    buf: *mut u8,
    cap: u32,
    threshold_type: u32,
    out_c: *mut u32,
) -> i32 {
    let Some(rm) = rm else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    if out_c.is_null() {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let Some(ev) = therm_event_for_threshold(threshold_type) else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    let Some(b) = (unsafe { slice_mut(buf, cap) }) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    if !encode_therm_event_req(b, ev) {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    if !call_rm(rm, dev, CMD_THERM_EVENT_TEMP, &mut b[..SZ_THERM_EVENT_TEMP]) {
        return NVML_ERROR_NOT_SUPPORTED;
    }
    let Some(deg) = decode_therm_event_c(&b[..SZ_THERM_EVENT_TEMP]) else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    unsafe {
        *out_c = deg;
    }
    NVML_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_get_fan_rpm(
    dev: i32,
    rm: Option<RmControlFn>,
    buf: *mut u8,
    cap: u32,
    fan_mask: u32,
    fan_idx: u32,
    out_rpm: *mut u32,
) -> i32 {
    let Some(rm) = rm else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    if out_rpm.is_null() {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let Some(slot) = bit_nth(fan_mask, fan_idx) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    let Some(b) = (unsafe { slice_mut(buf, cap) }) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    let Some(req) = b.get_mut(..SZ_FAN_STATUS) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    req.fill(0);
    wr32(req, 4, fan_mask);
    if !call_rm(rm, dev, CMD_FAN_STATUS, req) {
        return NVML_ERROR_NOT_SUPPORTED;
    }
    let Some((_pct, rpm)) = decode_fan_status(req, slot) else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    unsafe {
        *out_rpm = rpm;
    }
    NVML_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_get_fan_policy(
    dev: i32,
    rm: Option<RmControlFn>,
    buf: *mut u8,
    cap: u32,
    fan_mask: u32,
    fan_idx: u32,
    out_policy: *mut u32,
) -> i32 {
    let Some(rm) = rm else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    if out_policy.is_null() {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let Some(slot) = bit_nth(fan_mask, fan_idx) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    let Some(b) = (unsafe { slice_mut(buf, cap) }) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    let Some(req) = b.get_mut(..SZ_FAN_CTRL) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    req.fill(0);
    wr32(req, 4, fan_mask);
    if !call_rm(rm, dev, CMD_FAN_GET_CTRL, req) {
        return NVML_ERROR_NOT_SUPPORTED;
    }
    let Some(pol) = decode_fan_policy(req, slot) else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    unsafe {
        *out_policy = pol;
    }
    NVML_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_encode_fan_ctrl(
    buf: *mut u8,
    len: u32,
    slot: u32,
    set_manual: i32,
    set_speed: i32,
    speed_pct: u32,
    saved_entry: *const u8,
    saved_len: u32,
) -> i32 {
    let Some(b) = (unsafe { slice_mut(buf, len) }) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    let manual = match set_manual {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    };
    let spd = if set_speed != 0 { Some(speed_pct) } else { None };
    let sv = if !saved_entry.is_null() && saved_len > 0 {
        Some(unsafe { core::slice::from_raw_parts(saved_entry, saved_len as usize) })
    } else {
        None
    };
    if apply_fan_ctrl_override(b, slot as usize, manual, spd, sv) {
        NVML_SUCCESS
    } else {
        NVML_ERROR_INVALID_ARGUMENT
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_encode_fan_ctrl_cal(
    buf: *mut u8,
    len: u32,
    slot: u32,
    set_manual: i32,
    set_speed: i32,
    speed_pct: u32,
    saved_entry: *const u8,
    saved_len: u32,
    min_fxp: u32,
    max_fxp: u32,
) -> i32 {
    let Some(b) = (unsafe { slice_mut(buf, len) }) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    let manual = match set_manual {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    };
    let spd = if set_speed != 0 { Some(speed_pct) } else { None };
    let sv = if !saved_entry.is_null() && saved_len > 0 {
        Some(unsafe { core::slice::from_raw_parts(saved_entry, saved_len as usize) })
    } else {
        None
    };
    if apply_fan_ctrl_override_calibrated(b, slot as usize, manual, spd, sv, min_fxp, max_fxp) {
        NVML_SUCCESS
    } else {
        NVML_ERROR_INVALID_ARGUMENT
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_rigel_fan_slot8(
    dev: i32,
    num_fans: u32,
    min_pct: u64,
    max_pct: u64,
    mode: u64,
    set_fan: Option<SetFanCb>,
) -> i32 {
    let Some(cb) = set_fan else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    dispatch_fan_slot8(dev, num_fans, min_pct, max_pct, mode, cb)
}
#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_rigel_rm_slot32(
    dev: i32,
    rm: Option<RmControlFn>,
    scratch: *mut u8,
    cap: u32,
    rm_cmd: u32,
    user_buf: *mut u8,
    user_sz: u32,
    cached_therm_mask: u32,
) -> i32 {
    use crate::rigel_bridge::{
        SZ_THERM_CH_STATUS_R580, translate_therm_ch_info_r535_to_r580,
        translate_therm_ch_status_r535_to_r580,
    };
    use crate::rm_wire::{
        CMD_THERM_CH_INFO, CMD_THERM_CH_STATUS, SZ_THERM_CH_INFO_R535, SZ_THERM_CH_INFO_R580,
        SZ_THERM_CH_STATUS_R535, rd32,
    };
    let Some(rm) = rm else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    if user_buf.is_null() {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let Some(sc) = (unsafe { slice_mut(scratch, cap) }) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    let ub = unsafe { core::slice::from_raw_parts_mut(user_buf, user_sz as usize) };
    if rm_cmd == CMD_THERM_CH_INFO && (user_sz as usize) == SZ_THERM_CH_INFO_R580 {
        let Some(req) = sc.get_mut(..SZ_THERM_CH_INFO_R535) else {
            return NVML_ERROR_INVALID_ARGUMENT;
        };
        req.fill(0);
        if !call_rm(rm, dev, CMD_THERM_CH_INFO, req) {
            return NVML_ERROR_NOT_SUPPORTED;
        }
        return if translate_therm_ch_info_r535_to_r580(req, ub) {
            NVML_SUCCESS
        } else {
            NVML_ERROR_NOT_SUPPORTED
        };
    }
    if rm_cmd == CMD_THERM_CH_STATUS && (user_sz as usize) == SZ_THERM_CH_STATUS_R580 {
        let Some(req) = sc.get_mut(..SZ_THERM_CH_STATUS_R535) else {
            return NVML_ERROR_INVALID_ARGUMENT;
        };
        let req_mask = rd32(ub, 4).filter(|&m| m != 0).unwrap_or(cached_therm_mask);
        if req_mask == 0 {
            return NVML_ERROR_NOT_SUPPORTED;
        }
        req.fill(0);
        wr32(req, 0, 1);
        wr32(req, 4, req_mask);
        if !call_rm(rm, dev, CMD_THERM_CH_STATUS, req) {
            return NVML_ERROR_NOT_SUPPORTED;
        }
        return if translate_therm_ch_status_r535_to_r580(req, ub) {
            NVML_SUCCESS
        } else {
            NVML_ERROR_NOT_SUPPORTED
        };
    }
    NVML_ERROR_NOT_SUPPORTED
}