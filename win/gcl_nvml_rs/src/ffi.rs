//! Thin `extern "C"` FFI surface for linking `gcl_nvml_rs.lib` into `nvml.dll`.

use crate::rigel_bridge::{
    GetOffsetCb, SetFanCb, SetLockedCb, SetOffsetCb, dispatch_fan_slot8, dispatch_fan_slot9,
    translate_clk_offset_get, translate_clk_offset_set, translate_locked_clocks_get,
    translate_locked_clocks_set,
};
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

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_rigel_clk_public_domain_info(
    entries: *mut u8,
    entries_bytes: usize,
    count: u32,
) -> i32 {
    let Some(buf) = (unsafe { slice_mut(entries, entries_bytes as u32) }) else {
        return NVML_ERROR_INVALID_ARGUMENT;
    };
    crate::rigel_bridge::translate_clk_public_domain_info(buf, count as usize)
}
// --- caps / BDF / therm / VF offset FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_bit_nth(mask: u32, nth: u32) -> i32 {
    bit_nth(mask, nth).map_or(-1, |v| v as i32)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_popcount(mask: u32) -> u32 {
    crate::caps::popcount(mask)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_parse_bdf_tail(
    s: *const u8,
    len: usize,
    out_dom: *mut u32,
    out_bus: *mut u32,
    out_dev: *mut u32,
    out_fn: *mut u32,
) -> i32 {
    if s.is_null() || out_dom.is_null() || out_bus.is_null() || out_dev.is_null() || out_fn.is_null() {
        return -1;
    }
    let slice = unsafe { core::slice::from_raw_parts(s, len) };
    match crate::caps::parse_bdf_tail(slice) {
        Some((d, b, dv, f)) => {
            unsafe {
                *out_dom = d;
                *out_bus = b;
                *out_dev = dv;
                *out_fn = f;
            }
            0
        }
        None => -1,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_decode_therm_ch_info(
    buf: *const u8,
    len: usize,
    out_mask: *mut u32,
    out_core_ch: *mut u8,
    out_mem_ch: *mut u8,
) -> i32 {
    if buf.is_null() || out_mask.is_null() || out_core_ch.is_null() || out_mem_ch.is_null() {
        return -1;
    }
    let slice = unsafe { core::slice::from_raw_parts(buf, len) };
    match crate::caps::decode_therm_ch_info(slice) {
        Some((m, core_ch, mem_ch)) => {
            unsafe {
                *out_mask = m;
                *out_core_ch = core_ch;
                *out_mem_ch = mem_ch;
            }
            0
        }
        None => -1,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_decode_fan_info(
    buf: *const u8,
    len: usize,
    out_mask: *mut u32,
    out_num_fans: *mut u32,
) -> i32 {
    if buf.is_null() || out_mask.is_null() || out_num_fans.is_null() {
        return -1;
    }
    let slice = unsafe { core::slice::from_raw_parts(buf, len) };
    match crate::caps::decode_fan_info(slice) {
        Some((m, n)) => {
            unsafe {
                *out_mask = m;
                *out_num_fans = n;
            }
            0
        }
        None => -1,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_decode_pwr_mon_info(
    buf: *const u8,
    len: usize,
    out_mask: *mut u32,
) -> i32 {
    if buf.is_null() || out_mask.is_null() {
        return -1;
    }
    let slice = unsafe { core::slice::from_raw_parts(buf, len) };
    match crate::caps::decode_pwr_mon_info(slice) {
        Some(m) => {
            unsafe { *out_mask = m; }
            0
        }
        None => -1,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_decode_pwr_pol_limits(
    saved: *const u8,
    len: usize,
    active_mw: u32,
    out_min: *mut u32,
    out_def: *mut u32,
    out_max: *mut u32,
) -> i32 {
    if saved.is_null() || out_min.is_null() || out_def.is_null() || out_max.is_null() {
        return -1;
    }
    let slice = unsafe { core::slice::from_raw_parts(saved, len) };
    let (mn, df, mx) = crate::caps::decode_pwr_pol_limits(slice, active_mw);
    unsafe {
        *out_min = mn;
        *out_def = df;
        *out_max = mx;
    }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_decode_clk_dom_info(
    buf: *const u8,
    len: usize,
    out_prog_mask: *mut u32,
    out_gpc_idx: *mut i32,
    out_gpc_min_khz: *mut i32,
    out_gpc_max_khz: *mut i32,
    out_mem_idx: *mut i32,
    out_mem_min_khz: *mut i32,
    out_mem_max_khz: *mut i32,
) -> i32 {
    if buf.is_null()
        || out_prog_mask.is_null()
        || out_gpc_idx.is_null()
        || out_gpc_min_khz.is_null()
        || out_gpc_max_khz.is_null()
        || out_mem_idx.is_null()
        || out_mem_min_khz.is_null()
        || out_mem_max_khz.is_null()
    {
        return -1;
    }
    let slice = unsafe { core::slice::from_raw_parts(buf, len) };
    match crate::caps::decode_clk_dom_info(slice) {
        Some(c) => {
            unsafe {
                *out_prog_mask = c.prog_mask;
                *out_gpc_idx = c.gpc_idx;
                *out_gpc_min_khz = c.gpc_min_khz;
                *out_gpc_max_khz = c.gpc_max_khz;
                *out_mem_idx = c.mem_idx;
                *out_mem_min_khz = c.mem_min_khz;
                *out_mem_max_khz = c.mem_max_khz;
            }
            0
        }
        None => -1,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_decode_therm_channel_temp(
    buf: *const u8,
    len: usize,
    ch: u8,
    out_temp_c: *mut u32,
) -> i32 {
    if buf.is_null() || out_temp_c.is_null() {
        return -1;
    }
    let slice = unsafe { core::slice::from_raw_parts(buf, len) };
    match crate::caps::decode_therm_channel_temp(slice, ch) {
        Some(deg) => {
            unsafe { *out_temp_c = deg; }
            0
        }
        None => -1,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_decode_vf_offset_khz(
    buf: *const u8,
    len: usize,
    dom_idx: i32,
    out_khz: *mut i32,
) -> i32 {
    if buf.is_null() || out_khz.is_null() {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let slice = unsafe { core::slice::from_raw_parts(buf, len) };
    match crate::caps::decode_vf_offset_khz(slice, dom_idx) {
        Ok(v) => {
            unsafe { *out_khz = v; }
            NVML_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_encode_vf_offset_khz(
    buf: *mut u8,
    len: usize,
    dom_idx: i32,
    min_khz: i32,
    max_khz: i32,
    target_khz: i32,
) -> i32 {
    if buf.is_null() {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(buf, len) };
    crate::caps::encode_vf_offset_khz(slice, dom_idx, min_khz, max_khz, target_khz)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_format_uuid(
    raw16: *const u8,
    out_buf: *mut u8,
    out_len: usize,
) -> i32 {
    if raw16.is_null() || out_buf.is_null() || out_len < 41 {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let raw = unsafe { &*(raw16 as *const [u8; 16]) };
    let dst = unsafe { core::slice::from_raw_parts_mut(out_buf, out_len) };
    if crate::caps::format_gpu_uuid(raw, dst) {
        NVML_SUCCESS
    } else {
        NVML_ERROR_INVALID_ARGUMENT
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_uuid_eq_ci(
    a: *const u8,
    a_max: usize,
    b: *const u8,
    b_max: usize,
) -> i32 {
    if a.is_null() || b.is_null() || a_max == 0 || b_max == 0 {
        return 0;
    }
    let sa = unsafe { core::slice::from_raw_parts(a, a_max) };
    let sb = unsafe { core::slice::from_raw_parts(b, b_max) };
    i32::from(crate::caps::ascii_eq_ignore_case_cstr(sa, sb))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_format_pci_bus_ids(
    dom: u32,
    bus: u32,
    dev: u32,
    func: u32,
    out_legacy: *mut u8,
    legacy_cap: usize,
    out_v3: *mut u8,
    v3_cap: usize,
) -> i32 {
    if out_legacy.is_null() || out_v3.is_null() || legacy_cap < 16 || v3_cap < 32 {
        return -1;
    }
    let leg = unsafe { core::slice::from_raw_parts_mut(out_legacy, legacy_cap) };
    let v3 = unsafe { core::slice::from_raw_parts_mut(out_v3, v3_cap) };
    if crate::caps::format_pci_bus_ids(dom, bus, dev, func, leg, v3) {
        0
    } else {
        -1
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_parse_pci_instance_subsys(
    wide_id: *const u16,
    max_wchars: usize,
    expected_did: u32,
) -> u32 {
    if wide_id.is_null() || !wide_id.is_aligned() || max_wchars == 0 {
        return 0;
    }
    let s = unsafe { core::slice::from_raw_parts(wide_id, max_wchars) };
    crate::caps::parse_pci_instance_subsys(s, expected_did).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_decode_perf_util_v2(
    buf: *const u8,
    len: usize,
    out_gpu: *mut u32,
    out_mem: *mut u32,
) -> i32 {
    if buf.is_null() || out_gpu.is_null() || out_mem.is_null() {
        return -1;
    }
    let slice = unsafe { core::slice::from_raw_parts(buf, len) };
    match crate::caps::decode_perf_util_v2(slice) {
        Some((g, m)) => {
            unsafe {
                *out_gpu = g;
                *out_mem = m;
            }
            0
        }
        None => -1,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_decode_clk_info_v2(
    buf: *const u8,
    len: usize,
    out_gpc_mhz: *mut u32,
    out_mem_mhz: *mut u32,
) {
    if buf.is_null() || out_gpc_mhz.is_null() || out_mem_mhz.is_null() {
        return;
    }
    let slice = unsafe { core::slice::from_raw_parts(buf, len) };
    let (g, m) = crate::caps::decode_clk_info_v2(slice);
    unsafe {
        *out_gpc_mhz = g;
        *out_mem_mhz = m;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvml_rs_rigel_fan_slot9(
    dev: i32,
    num_fans: u32,
    set_fan: Option<SetFanCb>,
) -> i32 {
    let Some(set_fan) = set_fan else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    dispatch_fan_slot9(dev, num_fans, set_fan)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_rigel_clk_offset_get(
    dev: i32,
    clocks_buf: *mut u8,
    clocks_len: usize,
    get_gpc: Option<GetOffsetCb>,
    get_mem: Option<GetOffsetCb>,
) -> i32 {
    let (Some(get_gpc), Some(get_mem)) = (get_gpc, get_mem) else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    if clocks_buf.is_null() || clocks_len < 0x24 {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(clocks_buf, clocks_len) };
    translate_clk_offset_get(slice, get_gpc, get_mem, dev)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_rigel_clk_offset_set(
    dev: i32,
    clocks_buf: *const u8,
    clocks_len: usize,
    set_gpc: Option<SetOffsetCb>,
    set_mem: Option<SetOffsetCb>,
) -> i32 {
    let (Some(set_gpc), Some(set_mem)) = (set_gpc, set_mem) else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    if clocks_buf.is_null() || clocks_len < 0x24 {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let slice = unsafe { core::slice::from_raw_parts(clocks_buf, clocks_len) };
    translate_clk_offset_set(slice, set_gpc, set_mem, dev)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_rigel_locked_clocks_get(
    entries: *mut u8,
    entries_len: usize,
    count: u32,
    gpc_min_mhz: u32,
    gpc_max_mhz: u32,
    mem_min_mhz: u32,
    mem_max_mhz: u32,
) -> i32 {
    if entries.is_null() || entries_len == 0 {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(entries, entries_len) };
    translate_locked_clocks_get(
        slice,
        count as usize,
        gpc_min_mhz,
        gpc_max_mhz,
        mem_min_mhz,
        mem_max_mhz,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvml_rs_rigel_locked_clocks_set(
    dev: i32,
    entries: *const u8,
    entries_len: usize,
    count: u32,
    set_gpc: Option<SetLockedCb>,
    set_mem: Option<SetLockedCb>,
) -> i32 {
    let (Some(set_gpc), Some(set_mem)) = (set_gpc, set_mem) else {
        return NVML_ERROR_NOT_SUPPORTED;
    };
    if entries.is_null() || entries_len == 0 {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let slice = unsafe { core::slice::from_raw_parts(entries, entries_len) };
    translate_locked_clocks_set(slice, count as usize, dev, set_gpc, set_mem)
}
