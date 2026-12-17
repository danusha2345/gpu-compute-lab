// SPDX-License-Identifier: GPL-2.0-only
//! Stateless discovery for arbitrary PCI domains and vendors. Enumeration
//! never implies permission to open a BAR, bind a driver or start an engine.
const DISPLAY: u32 = 1;
const ACCELERATOR: u32 = 2;
const FAMILY_SHIFT: u32 = 8;

#[unsafe(no_mangle)]
pub extern "C" fn gcl_inventory_kind(vendor: u16, device: u16, class: u32) -> u32 {
    if matches!(vendor, 0 | 0xffff) || device == 0xffff {
        return 0;
    }
    match class >> 16 {
        0x03 => DISPLAY | (crate::ga10x::gcl_ga10x_chip(vendor, device, class) << FAMILY_SHIFT),
        0x12 => ACCELERATOR,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_of_vendor_and_count() {
        let devices = [
            (0x10de, 0x2204, 0x030000, DISPLAY | (102 << 8)),
            (0x10de, 0x2484, 0x030200, DISPLAY | (104 << 8)),
            (0x1002, 0x744c, 0x030000, DISPLAY),
            (0x8086, 0x56a0, 0x030200, DISPLAY),
            (0x1a03, 0x2000, 0x030000, DISPLAY),
            (0x4321, 0x2204, 0x038000, DISPLAY),
            (0x4321, 0x2204, 0x120000, ACCELERATOR),
            (0x10de, 0x2204, 0x040300, 0),
            (0x10de, 0x2204, 0x120000, ACCELERATOR),
            (0xffff, 0x2204, 0x030200, 0),
        ];
        for (v, d, c, k) in devices.iter().copied().cycle().take(4096) {
            assert_eq!(gcl_inventory_kind(v, d, c), k);
        }
    }
    #[test]
    fn unknown_display_never_grants_ownership() {
        for vendor in [0x4321, 0x1a03, 0x1234] {
            assert_eq!(gcl_inventory_kind(vendor, 0x2204, 0x030000), DISPLAY);
            assert_eq!(crate::gcl_profile(vendor, 0x2204, 0x030000, false, true), 0);
        }
        assert_eq!(gcl_inventory_kind(0x10de, 0x2204, 0x1030000), 0);
    }
}
