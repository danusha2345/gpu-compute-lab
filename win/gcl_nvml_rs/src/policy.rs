//! Pure `no_std` NVML policy, error-string lookup, throttle/event reason masks,
//! topology/P2P rules, driver-version formatting, PCIe sysfs parsing, and
//! architecture capability synthesis across Turing..Blackwell.

use crate::rm_wire::{NVML_ERROR_INVALID_ARGUMENT, NVML_SUCCESS};

pub const NVML_ERROR_UNINITIALIZED: i32 = 1;
pub const NVML_ERROR_NOT_FOUND: i32 = 6;

pub const GCL_CUDA_DRIVER_VERSION: i32 = 13050;
pub const GCL_NVML_DRIVER_VERSION: &[u8] = b"621.47\0";

// NVML clocks throttle / event reason bits (matching nvml.h)
pub const NVML_CLOCKS_EVENT_REASON_GPU_IDLE: u64 = 0x0000_0000_0000_0001;
pub const NVML_CLOCKS_EVENT_REASON_APPLICATIONS_CLOCKS_SETTING: u64 = 0x0000_0000_0000_0002;
pub const NVML_CLOCKS_EVENT_REASON_SW_POWER_CAP: u64 = 0x0000_0000_0000_0004;
pub const NVML_CLOCKS_EVENT_REASON_HW_SLOWDOWN: u64 = 0x0000_0000_0000_0008;
pub const NVML_CLOCKS_EVENT_REASON_SYNC_BOOST: u64 = 0x0000_0000_0000_0010;
pub const NVML_CLOCKS_EVENT_REASON_SW_THERMAL_SLOWDOWN: u64 = 0x0000_0000_0000_0020;
pub const NVML_CLOCKS_EVENT_REASON_HW_THERMAL_SLOWDOWN: u64 = 0x0000_0000_0000_0040;
pub const NVML_CLOCKS_EVENT_REASON_HW_POWER_BRAKE_SLOWDOWN: u64 = 0x0000_0000_0000_0080;
pub const NVML_CLOCKS_EVENT_REASON_DISPLAY_CLOCK_SETTING: u64 = 0x0000_0000_0000_0100;

/// Full supported throttle/clock-event reason mask (`0x1FF`, required by Hashcat v8.1.0+).
pub const NVML_SUPPORTED_CLOCKS_EVENT_REASONS: u64 = NVML_CLOCKS_EVENT_REASON_GPU_IDLE
    | NVML_CLOCKS_EVENT_REASON_APPLICATIONS_CLOCKS_SETTING
    | NVML_CLOCKS_EVENT_REASON_SW_POWER_CAP
    | NVML_CLOCKS_EVENT_REASON_HW_SLOWDOWN
    | NVML_CLOCKS_EVENT_REASON_SYNC_BOOST
    | NVML_CLOCKS_EVENT_REASON_SW_THERMAL_SLOWDOWN
    | NVML_CLOCKS_EVENT_REASON_HW_THERMAL_SLOWDOWN
    | NVML_CLOCKS_EVENT_REASON_HW_POWER_BRAKE_SLOWDOWN
    | NVML_CLOCKS_EVENT_REASON_DISPLAY_CLOCK_SETTING;

pub const NVML_TOPOLOGY_INTERNAL: i32 = 0;
pub const NVML_TOPOLOGY_PHB: i32 = 20;

pub const NVML_P2P_STATUS_OK: i32 = 0;
pub const NVML_P2P_STATUS_CHIPSET_NOT_SUPPORTED: i32 = 2;
pub const NVML_P2P_STATUS_NOT_SUPPORTED: i32 = 5;

// NVML device architecture constants (nvmlDeviceArchitecture_t)
pub const NVML_DEVICE_ARCH_KEPLER: u32 = 2;
pub const NVML_DEVICE_ARCH_MAXWELL: u32 = 3;
pub const NVML_DEVICE_ARCH_PASCAL: u32 = 4;
pub const NVML_DEVICE_ARCH_VOLTA: u32 = 5;
pub const NVML_DEVICE_ARCH_TURING: u32 = 6;
pub const NVML_DEVICE_ARCH_AMPERE: u32 = 7;
pub const NVML_DEVICE_ARCH_ADA: u32 = 8;
pub const NVML_DEVICE_ARCH_HOPPER: u32 = 9;
pub const NVML_DEVICE_ARCH_BLACKWELL: u32 = 10;
pub const NVML_DEVICE_ARCH_UNKNOWN: u32 = 0xFFFF_FFFF;

/// Static NUL-terminated error string matching `nvmlErrorString`.
#[inline]
pub const fn nvml_error_string(code: i32) -> &'static [u8] {
    match code {
        NVML_SUCCESS => b"Success\0",
        NVML_ERROR_UNINITIALIZED => b"Uninitialized\0",
        NVML_ERROR_INVALID_ARGUMENT => b"Invalid Argument\0",
        3 => b"Not Supported\0",
        NVML_ERROR_NOT_FOUND => b"Not Found\0",
        _ => b"Unknown Error\0",
    }
}

#[inline]
pub const fn current_clocks_throttle_reasons() -> u64 {
    0
}

#[inline]
pub const fn supported_clocks_throttle_reasons() -> u64 {
    NVML_SUPPORTED_CLOCKS_EVENT_REASONS
}

/// Computes `nvmlDeviceGetTopologyCommonAncestor` level for two valid device indices.
#[inline]
pub const fn topology_common_ancestor(dev1: i32, dev2: i32) -> Result<i32, i32> {
    if dev1 < 0 || dev2 < 0 {
        return Err(NVML_ERROR_INVALID_ARGUMENT);
    }
    if dev1 == dev2 {
        Ok(NVML_TOPOLOGY_INTERNAL)
    } else {
        Ok(NVML_TOPOLOGY_PHB)
    }
}

/// Computes `nvmlDeviceGetP2PStatus` given capability index (`0..=4`) and peer access flag.
#[inline]
pub const fn p2p_status(p2p_index: i32, can_access: bool) -> Result<i32, i32> {
    if p2p_index < 0 || p2p_index > 4 {
        return Err(NVML_ERROR_INVALID_ARGUMENT);
    }
    if p2p_index <= 1 {
        Ok(if can_access {
            NVML_P2P_STATUS_OK
        } else {
            NVML_P2P_STATUS_CHIPSET_NOT_SUPPORTED
        })
    } else {
        Ok(NVML_P2P_STATUS_NOT_SUPPORTED)
    }
}

/// Copies either a non-empty override C string or the default driver version into `out`,
/// always NUL-terminating when `out` is non-empty.
pub fn format_driver_version(override_cstr: Option<&[u8]>, out: &mut [u8]) -> bool {
    if out.is_empty() {
        return false;
    }
    let src = match override_cstr {
        Some(s) => {
            let slen = s.iter().position(|&b| b == 0).unwrap_or(s.len());
            if slen > 0 {
                &s[..slen]
            } else {
                &GCL_NVML_DRIVER_VERSION[..GCL_NVML_DRIVER_VERSION.len() - 1]
            }
        }
        None => &GCL_NVML_DRIVER_VERSION[..GCL_NVML_DRIVER_VERSION.len() - 1],
    };
    let copy_len = src.len().min(out.len() - 1);
    out[..copy_len].copy_from_slice(&src[..copy_len]);
    out[copy_len] = 0;
    true
}

/// Validates `nvmlMemory_v2_t::version == ((2 << 24) | sizeof(nvmlMemory_v2_t))`.
#[inline]
pub const fn validate_memory_v2_version(version: u32, struct_size: usize) -> bool {
    version == ((2u32 << 24) | (struct_size as u32))
}

/// Selects a clock value (MHz) for `nvmlClockType_t` (`0=GRAPHICS`, `1=SM`, `2=MEM`, `3=VIDEO`).
#[inline]
pub const fn select_clock_by_type(clk_type: i32, gpc_mhz: u32, mem_mhz: u32) -> Option<u32> {
    match clk_type {
        0 | 1 | 3 if gpc_mhz > 0 => Some(gpc_mhz),
        2 if mem_mhz > 0 => Some(mem_mhz),
        _ => None,
    }
}

fn parse_leading_u32(s: &[u8]) -> Option<u32> {
    let mut i = 0usize;
    while let Some(&b) = s.get(i) {
        if b == b' ' || b == b'\t' {
            i += 1;
        } else {
            break;
        }
    }
    let start = i;
    let mut val = 0u32;
    while let Some(&b) = s.get(i) {
        if !b.is_ascii_digit() {
            break;
        }
        val = val.checked_mul(10)?.checked_add((b - b'0') as u32)?;
        i += 1;
    }
    if i == start { None } else { Some(val) }
}

/// Parses Linux sysfs `current_link_speed` / `max_link_speed` (e.g. `"16.0 GT/s PCIe"` -> Gen 4).
pub fn parse_pcie_link_speed_gen(line: &[u8]) -> Option<u32> {
    let len = line.iter().position(|&b| b == 0).unwrap_or(line.len());
    let s = &line[..len];
    let mut i = 0usize;
    while let Some(&b) = s.get(i) {
        if b == b' ' || b == b'\t' {
            i += 1;
        } else {
            break;
        }
    }
    let trimmed = &s[i..];
    if trimmed.len() >= 3 && &trimmed[..3] == b"2.5" {
        return Some(1);
    }
    match parse_leading_u32(trimmed)? {
        5 => Some(2),
        8 => Some(3),
        16 => Some(4),
        32 => Some(5),
        64 => Some(6),
        _ => None,
    }
}

/// Parses Linux sysfs `current_link_width` / `max_link_width` (`1..=64`).
pub fn parse_pcie_link_width(line: &[u8]) -> Option<u32> {
    let len = line.iter().position(|&b| b == 0).unwrap_or(line.len());
    let w = parse_leading_u32(&line[..len])?;
    if (1..=64).contains(&w) { Some(w) } else { None }
}

/// Synthesizes `nvmlDeviceArchitecture_t` from CUDA compute capability `(major, minor)`.
#[inline]
pub const fn nvml_arch_from_compute_cap(major: i32, minor: i32) -> u32 {
    match (major, minor) {
        (3, 0..=9) => NVML_DEVICE_ARCH_KEPLER,
        (5, 0..=9) => NVML_DEVICE_ARCH_MAXWELL,
        (6, 0..=9) => NVML_DEVICE_ARCH_PASCAL,
        (7, 0..=4) => NVML_DEVICE_ARCH_VOLTA,
        (7, 5..=9) => NVML_DEVICE_ARCH_TURING,
        (8, 0..=8) => NVML_DEVICE_ARCH_AMPERE,
        (8, 9) => NVML_DEVICE_ARCH_ADA,
        (9, 0..=9) => NVML_DEVICE_ARCH_HOPPER,
        (10, 0..=9) | (12, 0..=9) => NVML_DEVICE_ARCH_BLACKWELL,
        _ => NVML_DEVICE_ARCH_UNKNOWN,
    }
}

/// Nominal maximum PCIe generation for an NVML architecture (Turing..Blackwell).
#[inline]
pub const fn arch_max_pcie_gen(arch: u32) -> u32 {
    match arch {
        NVML_DEVICE_ARCH_TURING => 3,
        NVML_DEVICE_ARCH_AMPERE | NVML_DEVICE_ARCH_ADA => 4,
        NVML_DEVICE_ARCH_HOPPER | NVML_DEVICE_ARCH_BLACKWELL => 5,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_strings_match_nvml_codes() {
        assert_eq!(nvml_error_string(0), b"Success\0");
        assert_eq!(nvml_error_string(1), b"Uninitialized\0");
        assert_eq!(nvml_error_string(2), b"Invalid Argument\0");
        assert_eq!(nvml_error_string(3), b"Not Supported\0");
        assert_eq!(nvml_error_string(6), b"Not Found\0");
        assert_eq!(nvml_error_string(999), b"Unknown Error\0");
        assert_eq!(nvml_error_string(-1), b"Unknown Error\0");
    }

    #[test]
    fn throttle_and_event_reason_masks() {
        assert_eq!(supported_clocks_throttle_reasons(), 0x1FF);
        assert_eq!(current_clocks_throttle_reasons(), 0);
        // Verify all 9 individual bits are covered
        for bit in 0..9u32 {
            assert_ne!(supported_clocks_throttle_reasons() & (1u64 << bit), 0);
        }
        assert_eq!(supported_clocks_throttle_reasons() & !0x1FF, 0);
    }

    #[test]
    fn topology_and_p2p_rules() {
        assert_eq!(topology_common_ancestor(0, 0), Ok(NVML_TOPOLOGY_INTERNAL));
        assert_eq!(topology_common_ancestor(0, 1), Ok(NVML_TOPOLOGY_PHB));
        assert_eq!(topology_common_ancestor(-1, 0), Err(NVML_ERROR_INVALID_ARGUMENT));
        assert_eq!(topology_common_ancestor(0, -1), Err(NVML_ERROR_INVALID_ARGUMENT));

        assert_eq!(p2p_status(0, true), Ok(NVML_P2P_STATUS_OK));
        assert_eq!(p2p_status(1, false), Ok(NVML_P2P_STATUS_CHIPSET_NOT_SUPPORTED));
        assert_eq!(p2p_status(2, true), Ok(NVML_P2P_STATUS_NOT_SUPPORTED));
        assert_eq!(p2p_status(4, false), Ok(NVML_P2P_STATUS_NOT_SUPPORTED));
        assert_eq!(p2p_status(-1, true), Err(NVML_ERROR_INVALID_ARGUMENT));
        assert_eq!(p2p_status(5, true), Err(NVML_ERROR_INVALID_ARGUMENT));
    }

    #[test]
    fn driver_version_and_mem_v2_validation() {
        let mut buf = [0xAAu8; 16];
        assert!(format_driver_version(None, &mut buf));
        assert!(buf.starts_with(b"621.47\0"));

        assert!(format_driver_version(Some(b"\0"), &mut buf));
        assert!(buf.starts_with(b"621.47\0"));

        assert!(format_driver_version(Some(b"572.16\0"), &mut buf));
        assert!(buf.starts_with(b"572.16\0"));

        let mut tiny = [0u8; 4];
        assert!(format_driver_version(Some(b"621.47\0"), &mut tiny));
        assert_eq!(&tiny, b"621\0");

        let mut empty: [u8; 0] = [];
        assert!(!format_driver_version(None, &mut empty));

        assert!(validate_memory_v2_version((2u32 << 24) | 40, 40));
        assert!(!validate_memory_v2_version((1u32 << 24) | 40, 40));
        assert!(!validate_memory_v2_version((2u32 << 24) | 32, 40));
    }

    #[test]
    fn clock_selection_and_pcie_sysfs_parsing() {
        assert_eq!(select_clock_by_type(0, 2100, 10501), Some(2100));
        assert_eq!(select_clock_by_type(1, 2100, 10501), Some(2100));
        assert_eq!(select_clock_by_type(3, 2100, 10501), Some(2100));
        assert_eq!(select_clock_by_type(2, 2100, 10501), Some(10501));
        assert_eq!(select_clock_by_type(0, 0, 10501), None);
        assert_eq!(select_clock_by_type(2, 2100, 0), None);
        assert_eq!(select_clock_by_type(99, 2100, 10501), None);

        assert_eq!(parse_pcie_link_speed_gen(b"2.5 GT/s PCIe\n"), Some(1));
        assert_eq!(parse_pcie_link_speed_gen(b"5.0 GT/s PCIe\n"), Some(2));
        assert_eq!(parse_pcie_link_speed_gen(b"8.0 GT/s PCIe\n"), Some(3));
        assert_eq!(parse_pcie_link_speed_gen(b"16.0 GT/s PCIe\n"), Some(4));
        assert_eq!(parse_pcie_link_speed_gen(b"32.0 GT/s PCIe\n"), Some(5));
        assert_eq!(parse_pcie_link_speed_gen(b"64.0 GT/s PCIe\n"), Some(6));
        assert_eq!(parse_pcie_link_speed_gen(b"Unknown\n"), None);
        assert_eq!(parse_pcie_link_speed_gen(b""), None);

        assert_eq!(parse_pcie_link_width(b"16\n"), Some(16));
        assert_eq!(parse_pcie_link_width(b"8\0"), Some(8));
        assert_eq!(parse_pcie_link_width(b"0\n"), None);
        assert_eq!(parse_pcie_link_width(b"128\n"), None);
        assert_eq!(parse_pcie_link_width(b"abc"), None);
    }

    #[test]
    fn arch_synthesis_turing_through_blackwell() {
        // Turing (RTX 2080 Ti, sm_75)
        let turing = nvml_arch_from_compute_cap(7, 5);
        assert_eq!(turing, NVML_DEVICE_ARCH_TURING);
        assert_eq!(arch_max_pcie_gen(turing), 3);

        // Ampere (A100 sm_80, RTX 3090 sm_86, Orin sm_87)
        for minor in [0, 6, 7] {
            let amp = nvml_arch_from_compute_cap(8, minor);
            assert_eq!(amp, NVML_DEVICE_ARCH_AMPERE);
            assert_eq!(arch_max_pcie_gen(amp), 4);
        }

        // Ada Lovelace (RTX 4090 / L40S, sm_89)
        let ada = nvml_arch_from_compute_cap(8, 9);
        assert_eq!(ada, NVML_DEVICE_ARCH_ADA);
        assert_eq!(arch_max_pcie_gen(ada), 4);

        // Hopper (H100 / H200, sm_90)
        let hopper = nvml_arch_from_compute_cap(9, 0);
        assert_eq!(hopper, NVML_DEVICE_ARCH_HOPPER);
        assert_eq!(arch_max_pcie_gen(hopper), 5);

        // Blackwell (B200 sm_100, RTX 5090 sm_120)
        for major in [10, 12] {
            let bw = nvml_arch_from_compute_cap(major, 0);
            assert_eq!(bw, NVML_DEVICE_ARCH_BLACKWELL);
            assert_eq!(arch_max_pcie_gen(bw), 5);
        }

        // Invalid / unknown
        assert_eq!(nvml_arch_from_compute_cap(0, 0), NVML_DEVICE_ARCH_UNKNOWN);
        assert_eq!(nvml_arch_from_compute_cap(-1, 5), NVML_DEVICE_ARCH_UNKNOWN);
        assert_eq!(arch_max_pcie_gen(NVML_DEVICE_ARCH_UNKNOWN), 0);
    }
}
