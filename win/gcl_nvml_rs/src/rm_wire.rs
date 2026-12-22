//! Pure `no_std` GSP-RM control codecs for universal NVML telemetry and tuning.
//! Zero architecture or GPU-model hardcodes; bounds-checked (no panicking slices).

pub const NVML_SUCCESS: i32 = 0;
pub const NVML_ERROR_INVALID_ARGUMENT: i32 = 2;
pub const NVML_ERROR_NOT_SUPPORTED: i32 = 3;

pub const CMD_PERF_LIMITS_SET_STATUS_V2: u32 = 0x2080_e0af;
pub const SZ_PERF_LIMITS_SET_STATUS_V2: usize = 80_904;
pub const PERF_LIMIT_ENTRY_STRIDE: usize = 0x13c;
pub const PERF_LIMIT_LOCKED_MAX: u32 = 0x76;
pub const PERF_LIMIT_LOCKED_MIN: u32 = 0x79;
pub const PERF_INPUT_DISABLED: u32 = 0;
pub const PERF_INPUT_FREQ: u32 = 2;
pub const PERF_INPUT_VOLTAGE: u32 = 5;
pub const CLK_DOMAIN_GPC: u32 = 0x0000_0001;
pub const CLK_DOMAIN_MCLK: u32 = 0x0000_0010;

pub const CMD_VOLT_RAILS_INFO: u32 = 0x2080_b201;
pub const SZ_VOLT_RAILS_INFO_R535: usize = 1676;
pub const CMD_VOLT_RAILS_STATUS: u32 = 0x2080_b202;
pub const SZ_VOLT_RAILS_STATUS_R535: usize = 2208;
pub const VOLT_RAIL_DOMAIN_LOGIC: u8 = 1;

pub const CMD_PERF_GET_CUR_PSTATE_IDX: u32 = 0x2080_a009;
pub const SZ_PERF_GET_CUR_PSTATE_IDX: usize = 4;

pub const CMD_THERM_EVENT_TEMP: u32 = 0x2080_8546;
pub const SZ_THERM_EVENT_TEMP: usize = 24;
pub const THERM_EV_SHUTDOWN: u8 = 0x0a;
pub const THERM_EV_GPU_MAX: u8 = 0x0c;
pub const THERM_EV_SLOWDOWN: u8 = 0x0d;

pub const CMD_THERM_CH_INFO: u32 = 0x2080_853a;
pub const SZ_THERM_CH_INFO_R535: usize = 1168;
pub const SZ_THERM_CH_INFO_R580: usize = 1456;
pub const CMD_THERM_CH_STATUS: u32 = 0x2080_853b;
pub const SZ_THERM_CH_STATUS_R535: usize = 264;

pub const CMD_FAN_STATUS: u32 = 0x2080_852f;
pub const SZ_FAN_STATUS: usize = 776;
pub const CMD_FAN_GET_CTRL: u32 = 0x2080_8530;
pub const CMD_FAN_SET_CTRL: u32 = 0x2080_c531;
pub const SZ_FAN_CTRL: usize = 912;

pub const CMD_PWR_MON_STATUS: u32 = 0x2080_a613;

#[inline]
pub fn rd32(buf: &[u8], off: usize) -> Option<u32> {
    let bytes: [u8; 4] = buf.get(off..off.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

#[inline]
pub fn wr32(buf: &mut [u8], off: usize, val: u32) -> bool {
    let Some(end) = off.checked_add(4) else {
        return false;
    };
    let Some(dst) = buf.get_mut(off..end) else {
        return false;
    };
    dst.copy_from_slice(&val.to_le_bytes());
    true
}

#[inline]
pub fn bit_nth(mask: u32, nth: u32) -> Option<usize> {
    let mut seen = 0u32;
    for i in 0..32u32 {
        if (mask & (1u32 << i)) != 0 {
            if seen == nth {
                return Some(i as usize);
            }
            seen += 1;
        }
    }
    None
}

/// Encodes `NV2080_CTRL_CMD_PERF_LIMITS_SET_STATUS_V2` (`0x2080e0af`, 80,904 B)
/// to lock or reset (`min_mhz == 0 && max_mhz == 0`) a clock domain (`GPC=0x1`, `MCLK=0x10`).
pub fn encode_locked_clocks_req(
    buf: &mut [u8],
    clk_domain: u32,
    min_mhz: u32,
    max_mhz: u32,
) -> Result<(), i32> {
    if clk_domain != CLK_DOMAIN_GPC && clk_domain != CLK_DOMAIN_MCLK {
        return Err(NVML_ERROR_INVALID_ARGUMENT);
    }
    if min_mhz != 0 && max_mhz != 0 && min_mhz > max_mhz {
        return Err(NVML_ERROR_INVALID_ARGUMENT);
    }
    let Some(dst) = buf.get_mut(..SZ_PERF_LIMITS_SET_STATUS_V2) else {
        return Err(NVML_ERROR_INVALID_ARGUMENT);
    };
    dst.fill(0);
    // Always send two entries (MIN + MAX) so locking or resetting clears any stale counterpart.
    wr32(dst, 0, 2);
    let specs: [(u32, u32); 2] = [
        (PERF_LIMIT_LOCKED_MIN, min_mhz),
        (PERF_LIMIT_LOCKED_MAX, max_mhz),
    ];
    for (i, &(limit_id, mhz)) in specs.iter().enumerate() {
        let off = 8 + i * PERF_LIMIT_ENTRY_STRIDE;
        wr32(dst, off, limit_id);
        if mhz == 0 {
            wr32(dst, off + 4, PERF_INPUT_DISABLED);
        } else {
            let khz = mhz.checked_mul(1000).ok_or(NVML_ERROR_INVALID_ARGUMENT)?;
            wr32(dst, off + 4, PERF_INPUT_FREQ);
            wr32(dst, off + 0x0c, khz);
            wr32(dst, off + 0x10, clk_domain);
        }
    }
    Ok(())
}

/// Encodes voltage cap / undervolt via `0x2080e0af` (`PERF_INPUT_VOLTAGE = 4`).
/// `volt_uv == 0` disables/resets the cap.
pub fn encode_voltage_cap_req(buf: &mut [u8], volt_uv: u32) -> Result<(), i32> {
    if volt_uv != 0 && !(400_000..=1_400_000).contains(&volt_uv) {
        return Err(NVML_ERROR_INVALID_ARGUMENT);
    }
    let Some(dst) = buf.get_mut(..SZ_PERF_LIMITS_SET_STATUS_V2) else {
        return Err(NVML_ERROR_INVALID_ARGUMENT);
    };
    dst.fill(0);
    wr32(dst, 0, 1);
    let off = 8;
    wr32(dst, off, PERF_LIMIT_LOCKED_MAX);
    if volt_uv == 0 {
        wr32(dst, off + 4, PERF_INPUT_DISABLED);
    } else {
        wr32(dst, off + 4, PERF_INPUT_VOLTAGE);
        wr32(dst, off + 0x0c, 1);       // numElements = 1
        wr32(dst, off + 0x10, 1);       // elements[0].type = LOGICAL (1)
        wr32(dst, off + 0x14, volt_uv); // elements[0].data.logical.voltageuV
    }
    Ok(())
}

/// Extracts `(rail_mask, primary_rail_idx)` from `VOLT_RAILS_GET_INFO` (`0x2080b201`, R535 1676 B).
/// Prefers the first rail whose `voltDomain` (`+0x3f + idx * 0x44`) equals LOGIC (`1`).
pub fn decode_volt_rails_info(buf: &[u8]) -> Option<(u32, u8)> {
    if buf.len() < SZ_VOLT_RAILS_INFO_R535 {
        return None;
    }
    let mask = rd32(buf, 0x04)?;
    if mask == 0 {
        return None;
    }
    for idx in 0..32usize {
        if (mask & (1u32 << idx)) != 0 {
            if let Some(&dom) = buf.get(0x3f + idx * 0x44)
                && dom == VOLT_RAIL_DOMAIN_LOGIC
            {
                return Some((mask, idx as u8));
            }
        }
    }
    Some((mask, mask.trailing_zeros() as u8))
}

pub fn encode_volt_rails_status_req(buf: &mut [u8], volt_mask: u32) -> bool {
    if volt_mask == 0 {
        return false;
    }
    let Some(dst) = buf.get_mut(..SZ_VOLT_RAILS_STATUS_R535) else {
        return false;
    };
    dst.fill(0);
    wr32(dst, 0x00, 0xff) && wr32(dst, 0x04, volt_mask)
}

/// Decodes rail voltage in mV from `VOLT_RAILS_GET_STATUS` (`0x2080b202`, R535 2208 B).
pub fn decode_volt_rails_status_mv(buf: &[u8], rail_idx: u8) -> Option<u32> {
    if buf.len() < SZ_VOLT_RAILS_STATUS_R535 || rail_idx >= 32 {
        return None;
    }
    let mask = rd32(buf, 0x04).unwrap_or(0);
    if mask != 0 && (mask & (1u32 << rail_idx)) == 0 {
        return None;
    }
    let uv = rd32(buf, 0x24 + (rail_idx as usize) * 0x64)?;
    if (100_000..=2_500_000).contains(&uv) {
        Some(uv / 1000)
    } else {
        None
    }
}

/// Decodes current P-state index (`0..=15`) from `0x2080a009` (4 B).
///
/// Hardware returns a `NV2080_CTRL_PERF_PSTATES_P*` bitmask
/// (`0x1 = P0`, `0x4 = P2`, `0x100 = P8`, `0x8000 = P15`);
/// `0`, non-power-of-two, or `> 0x8000` returns `None`.
pub fn decode_pstate_index(buf: &[u8]) -> Option<u32> {
    let val = rd32(buf, 0)?;
    if val != 0 && val.is_power_of_two() {
        let idx = val.trailing_zeros();
        (idx <= 15).then_some(idx)
    } else {
        None
    }
}

/// Maps `nvmlTemperatureThresholds_t` to R535 `0x20808546` event ID.
pub const fn therm_event_for_threshold(threshold_type: u32) -> Option<u8> {
    match threshold_type {
        0 => Some(THERM_EV_SHUTDOWN), // NVML_TEMPERATURE_THRESHOLD_SHUTDOWN (98C on GA102)
        1 => Some(THERM_EV_SLOWDOWN), // NVML_TEMPERATURE_THRESHOLD_SLOWDOWN (95C on GA102)
        3 => Some(THERM_EV_GPU_MAX),  // NVML_TEMPERATURE_THRESHOLD_GPU_MAX (97C on GA102)
        _ => None,
    }
}

pub fn encode_therm_event_req(buf: &mut [u8], ev_id: u8) -> bool {
    let Some(dst) = buf.get_mut(..SZ_THERM_EVENT_TEMP) else {
        return false;
    };
    dst.fill(0);
    dst[0] = ev_id;
    true
}

pub fn decode_therm_event_c(buf: &[u8]) -> Option<u32> {
    let raw = rd32(buf, 4)? as i32;
    let deg = raw >> 8;
    if (1..=150).contains(&deg) {
        Some(deg as u32)
    } else {
        None
    }
}

/// Decodes live `(speed_pct, rpm)` from `FAN_COOLER_GET_STATUS` (`0x2080852f`, 776 B).
pub fn decode_fan_status(buf: &[u8], slot: usize) -> Option<(u32, u32)> {
    if buf.len() < SZ_FAN_STATUS || slot >= 16 {
        return None;
    }
    let e = 8usize.checked_add(slot.checked_mul(0x30)?)?;
    let lvl_fxp = rd32(buf, e + 0x10)?;
    let rpm = rd32(buf, e + 0x24)?;
    let pct = ((u64::from(lvl_fxp) * 100 + 32_768) / 65_536).min(100) as u32;
    Some((pct, rpm))
}

/// Decodes fan control policy (`0=AUTO`, `1=MANUAL`) from `FAN_COOLER_GET_CONTROL` (`0x20808530`).
pub fn decode_fan_policy(buf: &[u8], slot: usize) -> Option<u32> {
    if buf.len() < SZ_FAN_CTRL || slot >= 16 {
        return None;
    }
    let e = 8usize.checked_add(slot.checked_mul(0x38)?)?;
    let policy_raw = rd32(buf, e + 0x08)?;
    let sim_active = rd32(buf, e + 0x24)?;
    if sim_active == 1 || policy_raw == 1 {
        Some(1)
    } else {
        Some(0)
    }
}

/// Applies manual/auto policy and/or duty override inside a fetched `0x20808530` buffer.
/// Uses verified R535 `ACTIVE_PWM` manual override: `e+0x24 = 1`, `e+0x28 = UFXP16_16(speed_pct)`.
/// Maps target fan percentage `[0..=100]` to normalized PWM `[0..=65536]` using live
/// `FAN_COOLER_GET_STATUS` `[min_fxp, max_fxp]` range (`level = min + pwm * (max - min)`).
#[inline]
pub fn map_fan_pct_to_pwm_fxp(pct: u32, min_fxp: u32, max_fxp: u32) -> u32 {
    let target_fxp = ((u64::from(pct.min(100)) * 65_536 + 50) / 100) as u32;
    if max_fxp > min_fxp && max_fxp <= 65_536 {
        let span = u64::from(max_fxp - min_fxp);
        let rel = u64::from(target_fxp.saturating_sub(min_fxp));
        ((rel * 65_536 + span / 2) / span).min(65_536) as u32
    } else {
        target_fxp
    }
}

pub fn apply_fan_ctrl_override_calibrated(
    buf: &mut [u8],
    slot: usize,
    set_manual: Option<bool>,
    speed_pct: Option<u32>,
    saved_entry: Option<&[u8]>,
    min_fxp: u32,
    max_fxp: u32,
) -> bool {
    if buf.len() < SZ_FAN_CTRL || slot >= 16 {
        return false;
    }
    let e = 8 + slot * 0x38;
    if e + 0x38 > buf.len() {
        return false;
    }
    match set_manual {
        Some(true) => {
            wr32(buf, e + 0x08, 1);
        }
        Some(false) => {
            if let Some(sv) = saved_entry
                && sv.len() >= 0x38
            {
                if let Some(dst) = buf.get_mut(e..e + 0x38) {
                    dst.copy_from_slice(&sv[..0x38]);
                }
            } else {
                wr32(buf, e + 0x08, 2);
                wr32(buf, e + 0x24, 0);
                wr32(buf, e + 0x28, 0);
            }
        }
        None => {}
    }
    if let Some(pct) = speed_pct {
        if pct > 100 {
            return false;
        }
        let fxp = map_fan_pct_to_pwm_fxp(pct, min_fxp, max_fxp);
        wr32(buf, e + 0x24, 1);
        wr32(buf, e + 0x28, fxp);
    }
    true
}

pub fn apply_fan_ctrl_override(
    buf: &mut [u8],
    slot: usize,
    set_manual: Option<bool>,
    speed_pct: Option<u32>,
    saved_entry: Option<&[u8]>,
) -> bool {
    apply_fan_ctrl_override_calibrated(buf, slot, set_manual, speed_pct, saved_entry, 0, 65_536)
}