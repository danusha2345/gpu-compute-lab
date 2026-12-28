//! Bounded `#![no_std]` per-device VRAM free-list cache for `gcl_nvcuda.c`.
//!
//! Caches freed private VRAM buffer records `(buf_id, va, vram_pa, size)` for
//! small/medium allocations (`size <= 16 MiB`) so hot `cuMemAlloc_v2`/`cuMemFree_v2`
//! cycles avoid round-tripping `GCL6_OP_ALLOC_VRAM` / `GCL6_OP_FREE` KMD IOCTLs.
//!
//! Lock ordering contract:
//! `g_cs -> dc->dev_cs -> SpinLock<DevVramCache>` (never inverted; no callbacks or
//! blocking calls while holding the spinlock).

use crate::spinlock::SpinLock;

/// Maximum number of GPUs tracked independently (universal across 1..16 devices).
pub const VRAM_CACHE_MAX_DEVS: usize = 16;

/// Maximum cached free-list entries per device.
pub const VRAM_CACHE_MAX_ENTRIES_PER_DEV: usize = 128;

/// Maximum size of a single cached VRAM allocation (16 MiB).
pub const VRAM_CACHE_MAX_ENTRY_BYTES: u64 = 16 * 1024 * 1024;

/// Maximum aggregate cached VRAM bytes per device (128 MiB).
pub const VRAM_CACHE_MAX_BYTES_PER_DEV: u64 = 128 * 1024 * 1024;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VramCacheEntry {
    pub buf_id: u32,
    pub va: u64,
    pub vram_pa: u64,
    pub size: u64,
}

pub struct DevVramCache {
    entries: [VramCacheEntry; VRAM_CACHE_MAX_ENTRIES_PER_DEV],
    len: usize,
    total_bytes: u64,
}

impl DevVramCache {
    pub const fn new() -> Self {
        Self {
            entries: [VramCacheEntry {
                buf_id: 0,
                va: 0,
                vram_pa: 0,
                size: 0,
            }; VRAM_CACHE_MAX_ENTRIES_PER_DEV],
            len: 0,
            total_bytes: 0,
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn cached_bytes(&self) -> u64 {
        self.total_bytes
    }

    /// Push a freed private VRAM buffer into this device's cache.
    ///
    /// Returns `true` if cached; `false` if rejected (invalid fields, oversized,
    /// duplicate `buf_id`/`va`, slot budget full, or byte budget exceeded) so the
    /// caller should proceed to `GCL6_OP_FREE`.
    pub fn try_push(&mut self, buf_id: u32, va: u64, vram_pa: u64, size: u64) -> bool {
        if buf_id == 0 || va == 0 || size == 0 || size > VRAM_CACHE_MAX_ENTRY_BYTES {
            return false;
        }
        if self.len >= VRAM_CACHE_MAX_ENTRIES_PER_DEV {
            return false;
        }
        let Some(new_total) = self.total_bytes.checked_add(size) else {
            return false;
        };
        if new_total > VRAM_CACHE_MAX_BYTES_PER_DEV {
            return false;
        }
        // Guard against double-free / duplicate VA or buf_id corruption.
        for i in 0..self.len {
            let e = &self.entries[i];
            if e.buf_id == buf_id || e.va == va {
                return false;
            }
        }
        self.entries[self.len] = VramCacheEntry {
            buf_id,
            va,
            vram_pa,
            size,
        };
        self.len += 1;
        self.total_bytes = new_total;
        true
    }

    /// Pop the best-fit cached block satisfying `min_size <= entry.size <= max_size`.
    ///
    /// Ties on equal size prefer the most recently pushed entry (higher index) for
    /// better cache/TLB locality.
    pub fn try_pop(&mut self, min_size: u64, max_size: u64) -> Option<VramCacheEntry> {
        if min_size == 0 || max_size < min_size || self.len == 0 {
            return None;
        }
        let mut best_idx: Option<usize> = None;
        let mut best_size: u64 = u64::MAX;
        for i in 0..self.len {
            let sz = self.entries[i].size;
            if sz >= min_size && sz <= max_size && sz <= best_size {
                best_size = sz;
                best_idx = Some(i);
            }
        }
        let idx = best_idx?;
        let entry = self.entries[idx];
        self.len -= 1;
        if idx < self.len {
            self.entries[idx] = self.entries[self.len];
        }
        self.entries[self.len] = VramCacheEntry::default();
        self.total_bytes = self.total_bytes.saturating_sub(entry.size);
        Some(entry)
    }

    /// Drain up to `out_buf_ids.len()` cached entries, writing their `buf_id`s into
    /// `out_buf_ids` and returning the number of drained entries.
    pub fn drain(&mut self, out_buf_ids: &mut [u32]) -> usize {
        let cap = out_buf_ids.len();
        if cap == 0 || self.len == 0 {
            return 0;
        }
        let mut n = 0usize;
        while n < cap && self.len > 0 {
            self.len -= 1;
            let entry = self.entries[self.len];
            self.entries[self.len] = VramCacheEntry::default();
            self.total_bytes = self.total_bytes.saturating_sub(entry.size);
            out_buf_ids[n] = entry.buf_id;
            n += 1;
        }
        n
    }
}

static VRAM_CACHES: [SpinLock<DevVramCache>; VRAM_CACHE_MAX_DEVS] =
    [const { SpinLock::new(DevVramCache::new()) }; VRAM_CACHE_MAX_DEVS];

#[inline]
pub fn try_push(dev_idx: usize, buf_id: u32, va: u64, vram_pa: u64, size: u64) -> bool {
    if dev_idx >= VRAM_CACHE_MAX_DEVS {
        return false;
    }
    VRAM_CACHES[dev_idx].lock().try_push(buf_id, va, vram_pa, size)
}

#[inline]
pub fn try_pop(dev_idx: usize, min_size: u64, max_size: u64) -> Option<VramCacheEntry> {
    if dev_idx >= VRAM_CACHE_MAX_DEVS {
        return None;
    }
    VRAM_CACHES[dev_idx].lock().try_pop(min_size, max_size)
}

#[inline]
pub fn drain_dev(dev_idx: usize, out_buf_ids: &mut [u32]) -> usize {
    if dev_idx >= VRAM_CACHE_MAX_DEVS {
        return 0;
    }
    VRAM_CACHES[dev_idx].lock().drain(out_buf_ids)
}

#[inline]
pub fn cached_bytes(dev_idx: usize) -> u64 {
    if dev_idx >= VRAM_CACHE_MAX_DEVS {
        return 0;
    }
    VRAM_CACHES[dev_idx].lock().cached_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn best_fit_and_lifo_tiebreak() {
        let mut c = DevVramCache::new();
        assert!(c.try_push(1, 0x1000, 0xA000, 4096));
        assert!(c.try_push(2, 0x2000, 0xB000, 16384));
        assert!(c.try_push(3, 0x3000, 0xC000, 8192));
        assert!(c.try_push(4, 0x4000, 0xD000, 8192));
        assert_eq!(c.len(), 4);
        assert_eq!(c.cached_bytes(), 4096 + 16384 + 8192 + 8192);

        // Request 5000..=16384 -> best fit is 8192, LIFO tie-break picks buf_id 4 first.
        let e1 = c.try_pop(5000, 16384).unwrap();
        assert_eq!(e1.buf_id, 4);
        assert_eq!(e1.va, 0x4000);
        assert_eq!(e1.vram_pa, 0xD000);
        assert_eq!(e1.size, 8192);

        // Second pop in same range picks remaining 8192 (buf_id 3).
        let e2 = c.try_pop(5000, 16384).unwrap();
        assert_eq!(e2.buf_id, 3);

        // Range too tight for 16384 and too big for 4096 -> miss.
        assert_eq!(c.try_pop(5000, 12000), None);
        // Invalid ranges -> miss.
        assert_eq!(c.try_pop(0, 4096), None);
        assert_eq!(c.try_pop(8192, 4096), None);

        // Exact match for 4096 -> buf_id 1.
        let e3 = c.try_pop(4096, 4096).unwrap();
        assert_eq!(e3.buf_id, 1);
        assert_eq!(c.cached_bytes(), 16384);
        assert_eq!(c.len(), 1);
    }

    #[test]
    fn reject_invalid_oversized_and_duplicates() {
        let mut c = DevVramCache::new();
        assert!(!c.try_push(0, 0x1000, 0, 4096)); // zero buf_id
        assert!(!c.try_push(1, 0, 0, 4096)); // zero va
        assert!(!c.try_push(1, 0x1000, 0, 0)); // zero size
        assert!(!c.try_push(1, 0x1000, 0, VRAM_CACHE_MAX_ENTRY_BYTES + 1)); // > 16 MiB

        // Exact 16 MiB boundary is accepted.
        assert!(c.try_push(10, 0x10_0000, 0x20_0000, VRAM_CACHE_MAX_ENTRY_BYTES));
        // Duplicate buf_id or duplicate va rejected.
        assert!(!c.try_push(10, 0x99_0000, 0, 4096));
        assert!(!c.try_push(11, 0x10_0000, 0, 4096));
        assert_eq!(c.len(), 1);
        assert_eq!(c.cached_bytes(), VRAM_CACHE_MAX_ENTRY_BYTES);
    }

    #[test]
    fn byte_budget_and_slot_budget_limits() {
        // Byte budget: 8 * 16 MiB = 128 MiB fills budget; 9th is rejected.
        let mut c = DevVramCache::new();
        for i in 0..8u32 {
            assert!(c.try_push(
                100 + i,
                0x1_0000_0000 + (i as u64) * 0x100_0000,
                0,
                VRAM_CACHE_MAX_ENTRY_BYTES
            ));
        }
        assert_eq!(c.cached_bytes(), VRAM_CACHE_MAX_BYTES_PER_DEV);
        assert!(!c.try_push(200, 0x9_0000_0000, 0, 16));

        // Pop one 16 MiB entry -> space frees up for another 16 MiB entry.
        assert!(c.try_pop(VRAM_CACHE_MAX_ENTRY_BYTES, VRAM_CACHE_MAX_ENTRY_BYTES).is_some());
        assert_eq!(
            c.cached_bytes(),
            VRAM_CACHE_MAX_BYTES_PER_DEV - VRAM_CACHE_MAX_ENTRY_BYTES
        );
        assert!(c.try_push(201, 0x9_0000_0000, 0, VRAM_CACHE_MAX_ENTRY_BYTES));

        // Slot budget: 128 small entries fill slots; 129th is rejected.
        let mut s = DevVramCache::new();
        for i in 0..VRAM_CACHE_MAX_ENTRIES_PER_DEV {
            assert!(s.try_push(
                1 + i as u32,
                0x1000 + (i as u64) * 0x1000,
                0,
                4096
            ));
        }
        assert_eq!(s.len(), VRAM_CACHE_MAX_ENTRIES_PER_DEV);
        assert!(!s.try_push(999, 0xFFFF_0000, 0, 4096));
    }

    #[test]
    fn drain_partial_and_full() {
        let mut c = DevVramCache::new();
        for i in 0..5u32 {
            assert!(c.try_push(10 + i, 0x1000 + (i as u64) * 0x1000, 0, 4096));
        }
        assert_eq!(c.cached_bytes(), 5 * 4096);

        let mut empty = [];
        assert_eq!(c.drain(&mut empty), 0);
        assert_eq!(c.len(), 5);

        let mut part = [0u32; 2];
        assert_eq!(c.drain(&mut part), 2);
        assert_eq!(part, [14, 13]);
        assert_eq!(c.len(), 3);
        assert_eq!(c.cached_bytes(), 3 * 4096);

        let mut rest = [0u32; 8];
        assert_eq!(c.drain(&mut rest), 3);
        assert_eq!(&rest[..3], &[12, 11, 10]);
        assert!(c.is_empty());
        assert_eq!(c.cached_bytes(), 0);
        assert_eq!(c.drain(&mut rest), 0);
    }

    #[test]
    fn multi_device_isolation_and_bounds() {
        // Use high device slots 13 and 14 so we don't collide with ffi.rs tests on slot 15.
        let mut tmp = [0u32; VRAM_CACHE_MAX_ENTRIES_PER_DEV];
        let _ = drain_dev(13, &mut tmp);
        let _ = drain_dev(14, &mut tmp);

        // Out-of-bounds device index is safely ignored.
        assert!(!try_push(VRAM_CACHE_MAX_DEVS, 1, 0x1000, 0, 4096));
        assert_eq!(try_pop(VRAM_CACHE_MAX_DEVS, 4096, 8192), None);
        assert_eq!(drain_dev(VRAM_CACHE_MAX_DEVS, &mut tmp), 0);
        assert_eq!(cached_bytes(VRAM_CACHE_MAX_DEVS), 0);

        assert!(try_push(13, 301, 0x3000_0000, 0x5000_0000, 8192));
        assert!(try_push(14, 401, 0x4000_0000, 0x6000_0000, 16384));
        assert_eq!(cached_bytes(13), 8192);
        assert_eq!(cached_bytes(14), 16384);

        // Popping from dev 13 cannot see dev 14's 16384 block.
        assert_eq!(try_pop(13, 16384, 16384), None);
        let e = try_pop(14, 16384, 16384).unwrap();
        assert_eq!(e.buf_id, 401);
        assert_eq!(e.vram_pa, 0x6000_0000);
        assert_eq!(cached_bytes(14), 0);
        assert_eq!(cached_bytes(13), 8192);

        // Drain dev 13 cleanly.
        let n = drain_dev(13, &mut tmp);
        assert_eq!(n, 1);
        assert_eq!(tmp[0], 301);
        assert_eq!(cached_bytes(13), 0);
    }
}
