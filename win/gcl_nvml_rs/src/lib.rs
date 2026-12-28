#![cfg_attr(not(any(test, feature = "std")), no_std)]

pub mod caps;
pub mod ffi;
pub mod policy;
pub mod rigel_bridge;
pub mod rm_ops;
pub mod rm_wire;

#[cfg(not(any(test, feature = "std")))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(test)]
mod tests {
    use super::rigel_bridge::dispatch_fan_slot8;
    use super::rm_wire::*;
    use std::sync::Mutex;

    #[test]
    fn locked_clocks_encode_and_reset() {
        let mut buf = vec![0xAAu8; SZ_PERF_LIMITS_SET_STATUS_V2];
        assert!(encode_locked_clocks_req(&mut buf, CLK_DOMAIN_GPC, 1200, 1500).is_ok());
        assert_eq!(rd32(&buf, 0), Some(2));
        // entry 0: MIN
        assert_eq!(rd32(&buf, 8), Some(PERF_LIMIT_LOCKED_MIN));
        assert_eq!(rd32(&buf, 8 + 4), Some(PERF_INPUT_FREQ));
        assert_eq!(rd32(&buf, 8 + 0x0c), Some(1_200_000));
        assert_eq!(rd32(&buf, 8 + 0x10), Some(CLK_DOMAIN_GPC));
        // entry 1: MAX
        let e1 = 8 + PERF_LIMIT_ENTRY_STRIDE;
        assert_eq!(rd32(&buf, e1), Some(PERF_LIMIT_LOCKED_MAX));
        assert_eq!(rd32(&buf, e1 + 4), Some(PERF_INPUT_FREQ));
        assert_eq!(rd32(&buf, e1 + 0x0c), Some(1_500_000));
        assert_eq!(rd32(&buf, e1 + 0x10), Some(CLK_DOMAIN_GPC));
        // min > max rejected
        assert_eq!(
            encode_locked_clocks_req(&mut buf, CLK_DOMAIN_GPC, 1600, 1500),
            Err(NVML_ERROR_INVALID_ARGUMENT)
        );
        // invalid domain rejected
        assert_eq!(
            encode_locked_clocks_req(&mut buf, 0x99, 1000, 1000),
            Err(NVML_ERROR_INVALID_ARGUMENT)
        );
        // reset (0, 0) sets DISABLED for both
        assert!(encode_locked_clocks_req(&mut buf, CLK_DOMAIN_MCLK, 0, 0).is_ok());
        assert_eq!(rd32(&buf, 8 + 4), Some(PERF_INPUT_DISABLED));
        assert_eq!(rd32(&buf, e1 + 4), Some(PERF_INPUT_DISABLED));
    }

    #[test]
    fn voltage_cap_encode_and_bounds() {
        let mut buf = vec![0u8; SZ_PERF_LIMITS_SET_STATUS_V2];
        assert!(encode_voltage_cap_req(&mut buf, 850_000).is_ok());
        assert_eq!(rd32(&buf, 0), Some(1));
        assert_eq!(rd32(&buf, 8), Some(PERF_LIMIT_LOCKED_MAX));
        assert_eq!(rd32(&buf, 8 + 4), Some(PERF_INPUT_VOLTAGE));
        assert_eq!(rd32(&buf, 8 + 0x0c), Some(1));
        assert_eq!(rd32(&buf, 8 + 0x10), Some(1));
        assert_eq!(rd32(&buf, 8 + 0x14), Some(850_000));
        assert!(encode_voltage_cap_req(&mut buf, 0).is_ok());
        assert_eq!(rd32(&buf, 8 + 4), Some(PERF_INPUT_DISABLED));
        assert_eq!(
            encode_voltage_cap_req(&mut buf, 100_000),
            Err(NVML_ERROR_INVALID_ARGUMENT)
        );
        assert_eq!(
            encode_voltage_cap_req(&mut buf, 2_000_000),
            Err(NVML_ERROR_INVALID_ARGUMENT)
        );
    }

    #[test]
    fn volt_rails_decode_logic_and_mv() {
        let mut info = vec![0u8; SZ_VOLT_RAILS_INFO_R535];
        wr32(&mut info, 0x04, 0x3);
        info[0x3f + 0x44] = VOLT_RAIL_DOMAIN_LOGIC; // rail 1 is logic
        assert_eq!(decode_volt_rails_info(&info), Some((0x3, 1)));

        let mut stat = vec![0u8; SZ_VOLT_RAILS_STATUS_R535];
        wr32(&mut stat, 0x04, 0x3);
        wr32(&mut stat, 0x24 + 0x64, 893_750);
        assert_eq!(decode_volt_rails_status_mv(&stat, 1), Some(893));
        assert_eq!(decode_volt_rails_status_mv(&stat, 2), None);
    }

    #[test]
    fn pstate_and_therm_codecs() {
        assert_eq!(decode_pstate_index(&0x1u32.to_le_bytes()), Some(0));
        assert_eq!(decode_pstate_index(&0x4u32.to_le_bytes()), Some(2));
        assert_eq!(decode_pstate_index(&0x100u32.to_le_bytes()), Some(8));
        assert_eq!(decode_pstate_index(&0x8000u32.to_le_bytes()), Some(15));
        assert_eq!(decode_pstate_index(&0u32.to_le_bytes()), None);
        assert_eq!(decode_pstate_index(&3u32.to_le_bytes()), None);
        assert_eq!(decode_pstate_index(&0x10000u32.to_le_bytes()), None);

        assert_eq!(therm_event_for_threshold(0), Some(0x0a));
        assert_eq!(therm_event_for_threshold(1), Some(0x0d));
        assert_eq!(therm_event_for_threshold(3), Some(0x0c));
        assert_eq!(therm_event_for_threshold(9), None);

        let mut tb = [0u8; SZ_THERM_EVENT_TEMP];
        assert!(encode_therm_event_req(&mut tb, 0x0d));
        assert_eq!(tb[0], 0x0d);
        wr32(&mut tb, 4, 0x0000_5f00); // 95 C
        assert_eq!(decode_therm_event_c(&tb), Some(95));
    }

    #[test]
    fn fan_status_policy_and_override() {
        let mut st = vec![0u8; SZ_FAN_STATUS];
        wr32(&mut st, 8 + 0x30 + 0x10, 32_768); // 50%
        wr32(&mut st, 8 + 0x30 + 0x24, 1850); // 1850 RPM
        assert_eq!(decode_fan_status(&st, 1), Some((50, 1850)));

        let mut ctrl = vec![0u8; SZ_FAN_CTRL];
        wr32(&mut ctrl, 8 + 0x08, 2); // AUTO
        assert_eq!(decode_fan_policy(&ctrl, 0), Some(0));
        assert!(apply_fan_ctrl_override(&mut ctrl, 0, Some(true), Some(55), None));
        assert_eq!(decode_fan_policy(&ctrl, 0), Some(1));
        assert_eq!(rd32(&ctrl, 8 + 0x24), Some(1));
        let fxp = rd32(&ctrl, 8 + 0x28).unwrap();
        assert!((36_040..=36_050).contains(&fxp));
    }

    #[test]
    fn fan_pwm_calibration_range() {
        // 30%..100% range (0x4ccd..0x10000), target 55% -> ~35.7% normalized PWM
        let cal = map_fan_pct_to_pwm_fxp(55, 0x4ccd, 0x1_0000);
        assert!((23_350..=23_460).contains(&cal));
        // Below min clamps to 0; invalid range falls back to linear 55%
        assert_eq!(map_fan_pct_to_pwm_fxp(10, 0x4ccd, 0x1_0000), 0);
        assert!((36_040..=36_050).contains(&map_fan_pct_to_pwm_fxp(55, 0, 0)));
    }

    #[test]
    fn rigel_slot8_multi_fan_and_auto_restore() {
        static CALLS: Mutex<Vec<(i32, u32, i32, u32)>> = Mutex::new(Vec::new());
        extern "C" fn rec(dev: i32, fan: u32, manual: i32, spd: u32) -> i32 {
            CALLS.lock().unwrap().push((dev, fan, manual, spd));
            NVML_SUCCESS
        }
        CALLS.lock().unwrap().clear();
        assert_eq!(dispatch_fan_slot8(0, 3, 55, 55, 0, rec), NVML_SUCCESS);
        assert_eq!(
            *CALLS.lock().unwrap(),
            vec![(0, 0, 1, 55), (0, 1, 1, 55), (0, 2, 1, 55)]
        );
        CALLS.lock().unwrap().clear();
        assert_eq!(dispatch_fan_slot8(0, 2, 0, 0, 0, rec), NVML_SUCCESS);
        assert_eq!(*CALLS.lock().unwrap(), vec![(0, 0, 0, 0), (0, 1, 0, 0)]);
        assert_eq!(
            dispatch_fan_slot8(0, 2, 55, 818_308_705_768, 0, rec),
            NVML_SUCCESS
        );
        assert_eq!(
            dispatch_fan_slot8(0, 2, 150, 50, 0, rec),
            NVML_ERROR_INVALID_ARGUMENT
        );
    }

    #[test]
    fn rigel_therm_r535_to_r580_translation() {
        use super::rigel_bridge::{
            SZ_THERM_CH_STATUS_R580, translate_therm_ch_info_r535_to_r580,
            translate_therm_ch_status_r535_to_r580,
        };
        let mut r535_info = vec![0u8; SZ_THERM_CH_INFO_R535];
        let mask = (1u32 << 0) | (1u32 << 1) | (1u32 << 28);
        wr32(&mut r535_info, 4, mask);
        r535_info[8] = 0;  // GPU_AVG
        r535_info[9] = 1;  // GPU_MAX
        r535_info[10] = 0xff;
        r535_info[11] = 28; // MEMORY
        let mut r580_info = vec![0u8; SZ_THERM_CH_INFO_R580];
        assert!(translate_therm_ch_info_r535_to_r580(&r535_info, &mut r580_info));
        assert_eq!(rd32(&r580_info, 0x004), Some(mask));
        assert_eq!(rd32(&r580_info, 0x024), Some(0x1cff_0100));
        assert_eq!(rd32(&r580_info, 0x30 + 28 * 0x2c), Some(0x0001_0301));

        let mut r535_st = vec![0u8; SZ_THERM_CH_STATUS_R535];
        wr32(&mut r535_st, 4, mask);
        wr32(&mut r535_st, 8 + 0 * 8 + 4, 52 << 8);
        wr32(&mut r535_st, 8 + 28 * 8 + 4, 68 << 8);
        let mut r580_st = vec![0u8; SZ_THERM_CH_STATUS_R580];
        assert!(translate_therm_ch_status_r535_to_r580(&r535_st, &mut r580_st));
        assert_eq!(rd32(&r580_st, 0x04), Some(mask));
        assert_eq!(rd32(&r580_st, 0x28 + 4), Some(52 << 8));
        assert_eq!(rd32(&r580_st, 0x28 + 28 * 0x38 + 4), Some(68 << 8));
    }
}
