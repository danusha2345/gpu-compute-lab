//! Pure `no_std` sorted interval index for O(log N) UVA host <-> GPU VA lookups.
//!
//! Mirrors `gcl_uva_pin` (`GCL_MAX_UVA_PINS = 1024`) in `win/gcl_kmdf/gcl_nvcuda.c`
//! and replaces O(N) linear scans with O(1) bounds fast-reject + O(log N) binary search.

use core::mem::{align_of, offset_of, size_of};

pub const MAX_UVA_PINS: usize = 1024;

/// ABI mirror of `gcl_uva_pin` in `win/gcl_kmdf/gcl_nvcuda.c` (40 bytes on x64).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclRsUvaPin {
    pub host: u64,
    pub len: u64,
    pub gpu_va: u64,
    pub dev: i32,
    pub used: i32,
    pub flags: u32,
    pub _pad: u32,
}

const _: () = {
    assert!(size_of::<GclRsUvaPin>() == 40);
    assert!(align_of::<GclRsUvaPin>() == 8);
    assert!(offset_of!(GclRsUvaPin, host) == 0);
    assert!(offset_of!(GclRsUvaPin, len) == 8);
    assert!(offset_of!(GclRsUvaPin, gpu_va) == 16);
    assert!(offset_of!(GclRsUvaPin, dev) == 24);
    assert!(offset_of!(GclRsUvaPin, used) == 28);
    assert!(offset_of!(GclRsUvaPin, flags) == 32);
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UvaEntry {
    pub host_base: u64,
    pub host_end: u64,
    pub gpu_va: u64,
    pub gpu_end: u64,
    pub slot: u32,
    pub dev: i32,
    pub flags: u32,
    pub _pad: u32,
}

impl UvaEntry {
    const fn empty() -> Self {
        Self {
            host_base: 0,
            host_end: 0,
            gpu_va: 0,
            gpu_end: 0,
            slot: 0,
            dev: 0,
            flags: 0,
            _pad: 0,
        }
    }
}

pub struct UvaIndex {
    host_sorted: [UvaEntry; MAX_UVA_PINS],
    host_max_end: [u64; MAX_UVA_PINS],
    gpu_sorted: [UvaEntry; MAX_UVA_PINS],
    gpu_max_end: [u64; MAX_UVA_PINS],
    len: usize,
    gpu_len: usize,
    host_lo: u64,
    host_hi: u64,
    gpu_lo: u64,
    gpu_hi: u64,
    port_gpu_lo: u64,
    port_gpu_hi: u64,
}

impl UvaIndex {
    pub const fn new() -> Self {
        Self {
            host_sorted: [UvaEntry::empty(); MAX_UVA_PINS],
            host_max_end: [0; MAX_UVA_PINS],
            gpu_sorted: [UvaEntry::empty(); MAX_UVA_PINS],
            gpu_max_end: [0; MAX_UVA_PINS],
            len: 0,
            gpu_len: 0,
            host_lo: u64::MAX,
            host_hi: 0,
            gpu_lo: u64::MAX,
            gpu_hi: 0,
            port_gpu_lo: u64::MAX,
            port_gpu_hi: 0,
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.gpu_len = 0;
        self.host_lo = u64::MAX;
        self.host_hi = 0;
        self.gpu_lo = u64::MAX;
        self.gpu_hi = 0;
        self.port_gpu_lo = u64::MAX;
        self.port_gpu_hi = 0;
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns `(host_lo, host_hi, port_gpu_lo, port_gpu_hi)`.
    #[inline]
    pub fn bounds(&self) -> (u64, u64, u64, u64) {
        (self.host_lo, self.host_hi, self.port_gpu_lo, self.port_gpu_hi)
    }

    fn rebuild_meta(&mut self) {
        let mut hlo = u64::MAX;
        let mut hhi = 0u64;
        let mut run_max = 0u64;
        let mut i = 0;
        while i < self.len {
            let e = self.host_sorted[i];
            if e.host_base < hlo {
                hlo = e.host_base;
            }
            if e.host_end > hhi {
                hhi = e.host_end;
            }
            if e.host_end > run_max {
                run_max = e.host_end;
            }
            self.host_max_end[i] = run_max;
            i += 1;
        }
        self.host_lo = hlo;
        self.host_hi = hhi;

        let mut glo = u64::MAX;
        let mut ghi = 0u64;
        let mut plo = u64::MAX;
        let mut phi = 0u64;
        let mut grun_max = 0u64;
        let mut j = 0;
        while j < self.gpu_len {
            let e = self.gpu_sorted[j];
            if e.gpu_va < glo {
                glo = e.gpu_va;
            }
            if e.gpu_end > ghi {
                ghi = e.gpu_end;
            }
            if (e.flags & 1) != 0 {
                if e.gpu_va < plo {
                    plo = e.gpu_va;
                }
                if e.gpu_end > phi {
                    phi = e.gpu_end;
                }
            }
            if e.gpu_end > grun_max {
                grun_max = e.gpu_end;
            }
            self.gpu_max_end[j] = grun_max;
            j += 1;
        }
        self.gpu_lo = glo;
        self.gpu_hi = ghi;
        self.port_gpu_lo = plo;
        self.port_gpu_hi = phi;
    }

    pub fn insert(
        &mut self,
        slot: u32,
        dev: i32,
        host_base: u64,
        len: u64,
        gpu_va: u64,
        flags: u32,
    ) -> bool {
        if host_base == 0 || len == 0 {
            return false;
        }
        self.remove_slot(slot);
        if self.len >= MAX_UVA_PINS {
            return false;
        }
        let host_end = host_base.saturating_add(len);
        let gpu_end = if gpu_va != 0 {
            gpu_va.saturating_add(len)
        } else {
            0
        };
        let entry = UvaEntry {
            host_base,
            host_end,
            gpu_va,
            gpu_end,
            slot,
            dev,
            flags,
            _pad: 0,
        };

        let hpos = self.host_sorted[..self.len]
            .binary_search_by_key(&(host_base, dev, slot), |e| (e.host_base, e.dev, e.slot))
            .unwrap_or_else(|i| i);
        if hpos < self.len {
            self.host_sorted.copy_within(hpos..self.len, hpos + 1);
        }
        self.host_sorted[hpos] = entry;
        self.len += 1;

        if gpu_va != 0 && self.gpu_len < MAX_UVA_PINS {
            let gpos = self.gpu_sorted[..self.gpu_len]
                .binary_search_by_key(&(gpu_va, dev, slot), |e| (e.gpu_va, e.dev, e.slot))
                .unwrap_or_else(|i| i);
            if gpos < self.gpu_len {
                self.gpu_sorted.copy_within(gpos..self.gpu_len, gpos + 1);
            }
            self.gpu_sorted[gpos] = entry;
            self.gpu_len += 1;
        }

        self.rebuild_meta();
        true
    }

    pub fn remove_slot(&mut self, slot: u32) -> bool {
        let mut removed = false;
        let mut i = 0;
        while i < self.len {
            if self.host_sorted[i].slot == slot {
                if i + 1 < self.len {
                    self.host_sorted.copy_within(i + 1..self.len, i);
                }
                self.len -= 1;
                removed = true;
                break;
            }
            i += 1;
        }
        let mut j = 0;
        while j < self.gpu_len {
            if self.gpu_sorted[j].slot == slot {
                if j + 1 < self.gpu_len {
                    self.gpu_sorted.copy_within(j + 1..self.gpu_len, j);
                }
                self.gpu_len -= 1;
                break;
            }
            j += 1;
        }
        if removed {
            self.rebuild_meta();
        }
        removed
    }

    /// Looks up `[host_ptr, host_ptr + max(len, 1))` on `dev` (or any device if `dev < 0`).
    /// Returns `Some((gpu_va_at_ptr, host_base, flags))`.
    pub fn lookup_host(&self, dev: i32, host_ptr: u64, len: u64) -> Option<(u64, u64, u32)> {
        if self.len == 0 || host_ptr == 0 || host_ptr < self.host_lo || host_ptr >= self.host_hi {
            return None;
        }
        let req_len = if len == 0 { 1 } else { len };
        let req_end = host_ptr.checked_add(req_len)?;
        if req_end > self.host_hi {
            return None;
        }
        let pp = self.host_sorted[..self.len].partition_point(|e| e.host_base <= host_ptr);
        let mut i = pp;
        while i > 0 {
            i -= 1;
            if self.host_max_end[i] < req_end {
                break;
            }
            let e = self.host_sorted[i];
            if host_ptr >= e.host_base && req_end <= e.host_end && (dev < 0 || e.dev == dev) {
                let off = host_ptr - e.host_base;
                let gpu_ptr = if e.gpu_va != 0 {
                    e.gpu_va.wrapping_add(off)
                } else {
                    0
                };
                return Some((gpu_ptr, e.host_base, e.flags));
            }
        }
        None
    }

    /// Looks up `[gpu_va, gpu_va + max(len, 1))` on `dev` (or any device if `dev < 0`).
    /// Returns `Some((host_ptr_at_va, flags))`.
    pub fn lookup_gpu(&self, dev: i32, gpu_va: u64, len: u64) -> Option<(u64, u32)> {
        if self.gpu_len == 0 || gpu_va == 0 || gpu_va < self.gpu_lo || gpu_va >= self.gpu_hi {
            return None;
        }
        let req_len = if len == 0 { 1 } else { len };
        let req_end = gpu_va.checked_add(req_len)?;
        if req_end > self.gpu_hi {
            return None;
        }
        let pp = self.gpu_sorted[..self.gpu_len].partition_point(|e| e.gpu_va <= gpu_va);
        let mut i = pp;
        while i > 0 {
            i -= 1;
            if self.gpu_max_end[i] < req_end {
                break;
            }
            let e = self.gpu_sorted[i];
            if gpu_va >= e.gpu_va && req_end <= e.gpu_end && (dev < 0 || e.dev == dev) {
                let off = gpu_va - e.gpu_va;
                return Some((e.host_base.wrapping_add(off), e.flags));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uva_pin_abi_layout() {
        assert_eq!(size_of::<GclRsUvaPin>(), 40);
        assert_eq!(align_of::<GclRsUvaPin>(), 8);
        assert_eq!(offset_of!(GclRsUvaPin, host), 0);
        assert_eq!(offset_of!(GclRsUvaPin, len), 8);
        assert_eq!(offset_of!(GclRsUvaPin, gpu_va), 16);
        assert_eq!(offset_of!(GclRsUvaPin, dev), 24);
        assert_eq!(offset_of!(GclRsUvaPin, used), 28);
        assert_eq!(offset_of!(GclRsUvaPin, flags), 32);
    }

    #[test]
    fn insert_bounds_lookup_host_gpu_and_remove() {
        let mut idx = Box::new(UvaIndex::new());
        assert_eq!(idx.bounds(), (u64::MAX, 0, u64::MAX, 0));
        assert!(!idx.insert(0, 0, 0, 4096, 0x1000, 1));
        assert!(!idx.insert(0, 0, 0x1000, 0, 0x1000, 1));

        assert!(idx.insert(10, 0, 0x7F00_1000, 0x4000, 0x90_0000_0000, 1));
        assert!(idx.insert(11, 1, 0x7F00_1000, 0x4000, 0xA0_0000_0000, 2));
        assert!(idx.insert(20, 1, 0x7F00_8000, 0x2000, 0xA0_0010_0000, 3));

        assert_eq!(
            idx.bounds(),
            (0x7F00_1000, 0x7F00_A000, 0x90_0000_0000, 0xA0_0010_2000)
        );

        assert_eq!(idx.lookup_host(0, 0x7EFF_0000, 8), None);
        assert_eq!(idx.lookup_host(0, 0x7F00_A000, 8), None);
        assert_eq!(idx.lookup_host(0, 0x7F00_6000, 8), None);

        assert_eq!(
            idx.lookup_host(0, 0x7F00_1200, 0x100),
            Some((0x90_0000_0200, 0x7F00_1000, 1))
        );
        assert_eq!(
            idx.lookup_host(1, 0x7F00_1200, 0x100),
            Some((0xA0_0000_0200, 0x7F00_1000, 2))
        );
        assert_eq!(idx.lookup_host(0, 0x7F00_4F00, 0x200), None);
        assert!(idx.lookup_host(-1, 0x7F00_8100, 16).is_some());

        assert_eq!(
            idx.lookup_gpu(0, 0x90_0000_0200, 0x100),
            Some((0x7F00_1200, 1))
        );
        assert_eq!(idx.lookup_gpu(1, 0x90_0000_0200, 0x100), None);
        assert_eq!(
            idx.lookup_gpu(1, 0xA0_0010_0400, 0),
            Some((0x7F00_8400, 3))
        );

        assert!(idx.remove_slot(10));
        assert!(!idx.remove_slot(10));
        assert_eq!(idx.lookup_host(0, 0x7F00_1200, 0x100), None);
        assert_eq!(idx.lookup_gpu(0, 0x90_0000_0200, 0x100), None);
        assert_eq!(
            idx.lookup_host(1, 0x7F00_1200, 0x100),
            Some((0xA0_0000_0200, 0x7F00_1000, 2))
        );
        assert_eq!(
            idx.bounds(),
            (0x7F00_1000, 0x7F00_A000, 0xA0_0010_0000, 0xA0_0010_2000)
        );
    }

    #[test]
    fn nested_intervals_and_capacity_limit() {
        let mut idx = Box::new(UvaIndex::new());
        assert!(idx.insert(1, 0, 0x10000, 0x20000, 0x10_0000, 0));
        assert!(idx.insert(2, 1, 0x14000, 0x4000, 0x20_0000, 1));
        assert_eq!(
            idx.lookup_host(0, 0x20000, 64),
            Some((0x11_0000, 0x10000, 0))
        );
        assert_eq!(
            idx.lookup_host(1, 0x15000, 64),
            Some((0x20_1000, 0x14000, 1))
        );

        idx.clear();
        for s in 0..MAX_UVA_PINS as u32 {
            let base = 0x1_0000_0000u64 + (s as u64) * 0x2000;
            assert!(idx.insert(s, 0, base, 0x1000, 0x80_0000_0000 + (s as u64) * 0x2000, 1));
        }
        assert_eq!(idx.len(), MAX_UVA_PINS);
        assert!(!idx.insert(MAX_UVA_PINS as u32, 0, 0x9_0000_0000, 0x1000, 0x90_0000_0000, 1));
        assert!(idx.insert(0, 0, 0x1_0000_0000, 0x1800, 0x80_0000_0000, 1));
        assert_eq!(
            idx.lookup_host(0, 0x1_0000_1200, 0x200),
            Some((0x80_0000_1200, 0x1_0000_0000, 1))
        );
    }
}