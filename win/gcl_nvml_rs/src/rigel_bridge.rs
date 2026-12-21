//! Safe adapter for private NVML export table (`GUID=6c3efec4-8fc9-4e6c-a327-ee696e12f7c4`).
//! Never guesses unverified struct layouts — unverified RM commands return `NOT_SUPPORTED`.

use crate::rm_wire::{NVML_ERROR_INVALID_ARGUMENT, NVML_ERROR_NOT_SUPPORTED, NVML_SUCCESS};

pub type SetFanCb = extern "C" fn(dev: i32, fan: u32, manual: i32, speed_pct: u32) -> i32;

/// Interprets `et_slot[8](dev, min_pct, max_pct, mode)` used by Rigel `--fan-control N`.
/// - `mode == 0 && min_pct == 0 && max_pct == 0` restores auto curve across all fans (`0..num_fans`).
/// - Otherwise applies manual fan speed `max_pct` (clamped `0..=100`) across all discovered fans.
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
    if min_pct > 100 || max_pct > 100 {
        return NVML_ERROR_INVALID_ARGUMENT;
    }
    let restore_auto = mode == 0 && min_pct == 0 && max_pct == 0;
    let target = max_pct.max(min_pct) as u32;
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