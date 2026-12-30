//! Freestanding PCI admission and resource policy shared with host tests.
#![cfg_attr(not(test), no_std)]

#[cfg(not(gcl_hardware))]
mod bootstrap;
#[cfg(gcl_hardware)]
mod ce;
#[cfg(any(test, gcl_hardware))]
mod ce_channel;
#[cfg(any(test, gcl_hardware))]
mod ce_bind;
#[cfg(any(test, gcl_hardware))]
mod ce_context;
#[cfg(gcl_hardware)]
mod channel_stage;
#[cfg(not(gcl_hardware))]
mod edu;
#[cfg(not(gcl_hardware))]
use queue::channel::stage as channel_stage;
#[cfg(any(test, gcl_hardware))]
mod ga102_falcon;
mod ga102_rom;
mod ga102_sec2;
pub mod ga10x;
mod gpfifo;
// The physical transport shares the protocol with the isolated harness.
#[cfg_attr(gcl_hardware, allow(dead_code))]
mod gsp;
#[cfg(test)]
mod gsp_ce_plan;
mod inventory;
mod mmu_live;
#[cfg(any(test, gcl_hardware))]
mod mmu_root;
#[cfg(any(test, gcl_hardware))]
mod ce_vram;
#[cfg(any(test, gcl_hardware))]
mod gr_stage;
#[cfg(any(test, gcl_hardware))]
mod gr_context;
mod nv_mmu;
#[cfg(not(gcl_hardware))]
mod nv_space;
#[cfg_attr(not(test), allow(dead_code))]
mod peer;
#[cfg(not(gcl_hardware))]
mod queue;
#[cfg(not(gcl_hardware))]
mod trace;
#[cfg(not(gcl_hardware))]
mod upload;
#[cfg(not(gcl_hardware))]
mod virtio_wire;
#[cfg_attr(gcl_hardware, allow(dead_code))]
mod vram;
#[cfg(not(gcl_hardware))]
mod vram_lab;
#[cfg(any(test, gcl_hardware))]
mod qmd_v3;
#[cfg(any(test, gcl_hardware))]
mod qmd_graph;
#[cfg(any(test, gcl_hardware))]
pub mod qmd_rs;
#[cfg(any(test, gcl_hardware))]
mod ce_pushbuf;
#[cfg(any(test, gcl_hardware))]
mod mmu_pte;
#[cfg(any(test, gcl_hardware))]
mod mmu_walk;
#[cfg(any(test, gcl_hardware))]
mod span_alloc;
#[cfg(any(test, gcl_hardware))]
mod bar1_window;
#[cfg(any(test, gcl_hardware))]
mod gpu_topo;
#[cfg(any(test, gcl_hardware))]
mod um_state;
#[cfg(any(test, gcl_hardware))]
mod vaspace_layout;
#[cfg(any(test, gcl_hardware))]
mod ipc_table;
#[cfg(any(test, gcl_hardware))]
mod buf_table;
#[cfg(any(test, gcl_hardware))]
mod unlock_policy;
#[cfg(any(test, gcl_hardware))]
mod vbios_610;
#[cfg(any(test, gcl_hardware))]
mod fw_prep_610;
#[cfg(any(test, gcl_hardware))]
mod hw_packets;
#[cfg(any(test, gcl_hardware))]
mod unlock_fsm;
#[cfg(any(test, gcl_hardware))]
mod unlock_610_rs;
#[cfg(any(test, gcl_hardware))]
mod falcon_610;
#[cfg(any(test, gcl_hardware))]
mod ioctl_policy;
#[cfg(any(test, gcl_hardware))]
mod wddm_policy;
#[cfg(any(test, gcl_hardware))]
mod wddm_vidpn;
#[cfg(any(test, gcl_hardware))]
mod ce_mmu_rs;
#[cfg(any(test, gcl_hardware))]
mod hw_init_rs;
#[cfg(any(test, gcl_hardware))]
mod hw_chan_rs;
mod hw_vmm_rs;
pub mod gpu_unlock_gates;

const VGA: u32 = 0x0300;
const COMPUTE_3D: u32 = 0x0302;

// Inputs are values from struct pci_dev, never pointers into the kernel.
// 0 = reject, 1 = QEMU lab, 2 = explicitly selected physical adapter.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_profile(
    vendor: u16,
    device: u16,
    class: u32,
    lab: bool,
    selected: bool,
) -> u32 {
    if !matches!(class >> 8, VGA | COMPUTE_3D) || device == 0xffff {
        return 0;
    }
    match (vendor, device, lab, selected) {
        #[cfg(not(gcl_hardware))]
        (0x1234, 0x1111, true, false) => 1,
        (0x10de | 0x1002 | 0x8086, _, false, true) => 2,
        _ => 0,
    }
}

// Report only assigned, non-wrapping memory apertures. This is not a VRAM size.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_bar_bit(index: u32, start: u64, bytes: u64, memory: bool) -> u32 {
    if index >= 6 || !memory || start == 0 || bytes == 0 || start.checked_add(bytes - 1).is_none() {
        return 0;
    }
    1 << index
}

#[cfg(not(gcl_hardware))]
// QEMU standard VGA only. The driver owns exactly one page at the end of
// the emulated framebuffer and cannot take an arbitrary offset from userspace.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_lab_offset(profile: u32, mask: u32, bytes: u64, id: u16) -> u64 {
    if profile != 1
        || mask & 5 != 5
        || !(0xb0c0..=0xb0c5).contains(&id)
        || bytes < 1024 * 1024
        || !bytes.is_power_of_two()
    {
        return 0;
    }
    bytes - 4096
}

#[cfg(not(gcl_hardware))]
fn gcl_pattern(seed: u32, index: u32) -> u32 {
    index.wrapping_mul(0x9e37_79b9).rotate_left(7) ^ seed
}

#[cfg(not(gcl_hardware))]
trait Aperture {
    fn load(&mut self, i: u32) -> u32;
    fn store(&mut self, i: u32, value: u32);
}

// Each posted device write is followed by a read. Always attempt restoration,
// even when the first comparison fails. Return the number of verified words.
#[cfg(not(gcl_hardware))]
fn transaction(page: &mut impl Aperture, seed: u32) -> u32 {
    for i in 0..1024 {
        let original = page.load(i);
        let pattern = gcl_pattern(seed, i);
        page.store(i, pattern);
        let first = page.load(i);
        page.store(i, !pattern);
        let second = page.load(i);
        page.store(i, original);
        let restored = page.load(i);
        if first != pattern || second != !pattern || restored != original {
            return i;
        }
    }
    1024
}

#[cfg(all(not(test), not(gcl_hardware)))]
mod mmio {
    use super::*;
    use core::ffi::c_void;

    unsafe extern "C" {
        fn gcl_read32(base: *mut c_void, index: u32) -> u32;
        fn gcl_write32(base: *mut c_void, index: u32, value: u32);
    }

    struct Window(*mut c_void);
    impl Aperture for Window {
        fn load(&mut self, i: u32) -> u32 {
            // SAFETY: transaction only uses indices 0..1024 on the mapped page.
            unsafe { gcl_read32(self.0, i) }
        }
        fn store(&mut self, i: u32, value: u32) {
            // SAFETY: same bounds as load, exclusive access under the device lock.
            unsafe { gcl_write32(self.0, i, value) }
        }
    }
    /// # Safety
    /// The bridge must hold the mutex and supply a live 4096-byte VGA mapping.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn gcl_transaction(base: *mut c_void, seed: u32) -> u32 {
        transaction(&mut Window(base), seed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Memory {
        data: [u32; 1024],
        reads: usize,
        corrupt: usize,
    }
    impl Aperture for Memory {
        fn load(&mut self, i: u32) -> u32 {
            self.reads += 1;
            self.data[i as usize] ^ u32::from(self.reads == self.corrupt)
        }
        fn store(&mut self, i: u32, value: u32) {
            self.data[i as usize] = value;
        }
    }
    #[test]
    fn restore_on_readback_failure() {
        for (corrupt, expected) in [(0, 1024), (2, 0), (3, 0), (4, 0), (4095, 1023)] {
            let before = std::array::from_fn(|i| i as u32 + 29);
            let mut mem = Memory {
                data: before,
                reads: 0,
                corrupt,
            };
            assert_eq!(transaction(&mut mem, 0xff), expected);
            assert_eq!(mem.data, before);
        }
    }

    #[test]
    fn virtual_page_only() {
        let n = 16 << 20;
        assert_eq!(gcl_lab_offset(1, 5, n, 0xb0c5), n - 4096);
        for (p, m, size, id) in [
            (0, 5, n, 0xb0c5),
            (2, 5, n, 0xb0c5),
            (1, 1, n, 0xb0c5),
            (1, 5, 0, 0xb0c5),
            (1, 5, n - 1, 0xb0c5),
            (1, 5, n, 0xffff),
        ] {
            assert_eq!(gcl_lab_offset(p, m, size, id), 0);
        }
        let words: std::collections::HashSet<_> = (0..1024).map(|i| gcl_pattern(1, i)).collect();
        assert_eq!(words.len(), 1024);
    }
    #[test]
    fn mode_is_exclusive() {
        for lab in [false, true] {
            for selected in [false, true] {
                assert_eq!(
                    gcl_profile(0x1234, 0x1111, 0x030000, lab, selected),
                    u32::from(lab && !selected)
                );
                for vendor in [0x10de, 0x1002, 0x8086] {
                    assert_eq!(
                        gcl_profile(vendor, 0x123, 0x030200, lab, selected),
                        if !lab && selected { 2 } else { 0 }
                    );
                }
            }
        }
    }
    #[test]
    fn reject_other_functions_and_ids() {
        assert_eq!(gcl_profile(0x10de, 0x1234, 0x040300, false, true), 0);
        assert_eq!(gcl_profile(0x10de, 0xffff, 0x030000, false, true), 0);
        assert_eq!(gcl_profile(0x1234, 0x2222, 0x030000, true, false), 0);
        assert_eq!(gcl_profile(0x9999, 0x1111, 0x030000, false, true), 0);
    }
    #[test]
    fn resource_validation() {
        assert_eq!(gcl_bar_bit(5, 0x1000, 0x2000, true), 32);
        assert_eq!(gcl_bar_bit(0, u64::MAX, 1, true), 1);
        for (i, a, n, m) in [
            (6, 1, 1, true),
            (0, 0, 1, true),
            (1, 1, 0, true),
            (2, 1, 1, false),
            (1, u64::MAX, 2, true),
        ] {
            assert_eq!(gcl_bar_bit(i, a, n, m), 0);
        }
    }
}
