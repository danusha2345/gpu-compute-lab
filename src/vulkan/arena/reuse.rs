//! Idle shared storage owned by a single arena. The back is the hottest
//! entry. A bounded reverse scan avoids a second index for just eight items.
use super::{Arena, Buffer, Result};
use std::collections::VecDeque;

const MAX_ENTRIES: usize = 8;
const MAX_BYTES: u64 = 4 << 20;

/// Cumulative per-arena counters plus the current idle allocation footprint.
/// Disabled lookups bypass the counters. Explicit trims count as evictions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReuseStats {
    pub hits: u64,
    pub misses: u64,
    pub evicted: u64,
    pub bytes: u64,
    pub entries: usize,
}

pub(super) struct Cache {
    enabled: bool,
    idle: VecDeque<Buffer>,
    stats: ReuseStats,
}

impl Cache {
    pub fn new() -> Self {
        Self {
            enabled: true,
            idle: VecDeque::new(),
            stats: ReuseStats::default(),
        }
    }

    fn remove(&mut self, index: usize) -> Buffer {
        let b = self.idle.remove(index).expect("valid idle buffer index");
        self.stats.entries -= 1;
        self.stats.bytes -= b.allocation_size;
        b
    }

    pub fn take(&mut self, bytes: u64) -> Result<Option<Buffer>> {
        if !self.enabled {
            return Ok(None);
        }
        let Some(index) = self.idle.iter().rposition(|b| b.bytes == bytes) else {
            self.stats.misses = self.stats.misses.saturating_add(1);
            return Ok(None);
        };
        let mut b = self.remove(index);
        // The new owner cannot see any data left by the previous allocation.
        // A failed flush drops the entry and propagates the original error.
        b.zero_mapped()?;
        self.stats.hits = self.stats.hits.saturating_add(1);
        Ok(Some(b))
    }

    pub fn put(&mut self, b: Buffer) {
        if !self.enabled || !b.is_mapped() || b.allocation_size > MAX_BYTES {
            return;
        }
        debug_assert!(b.available().is_ok());
        while self.idle.len() >= MAX_ENTRIES || self.stats.bytes + b.allocation_size > MAX_BYTES {
            self.evict();
        }
        self.stats.bytes += b.allocation_size;
        self.stats.entries += 1;
        self.idle.push_back(b);
    }

    fn evict(&mut self) {
        drop(self.remove(0));
        self.stats.evicted = self.stats.evicted.saturating_add(1);
    }

    /// Also used to make space for non-pooled storage and staging buffers.
    pub fn trim_to(&mut self, entries: usize) -> bool {
        let changed = self.idle.len() > entries;
        while self.idle.len() > entries {
            self.evict();
        }
        changed
    }
}

impl Arena {
    /// Enable or disable exact-size shared allocation reuse. Disabling
    /// immediately frees all idle allocations and leaves live IDs untouched.
    pub fn set_reuse(&mut self, enabled: bool) -> Result<()> {
        let cache = &mut self.live()?.cache;
        if !enabled {
            cache.trim_to(0);
        }
        cache.enabled = enabled;
        Ok(())
    }

    /// Release all idle shared allocations without changing the reuse policy.
    pub fn trim(&mut self) -> Result<()> {
        self.live()?.cache.trim_to(0);
        Ok(())
    }

    pub fn reuse_stats(&self) -> ReuseStats {
        self.state
            .as_ref()
            .map(|s| s.cache.stats)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires an explicit CPU Vulkan ICD"]
    fn software_shared_reuse_and_exclusive_leases() -> Result<()> {
        let mut a = Arena::software()?;
        let first = a.alloc_shared(4100)?;
        let second = a.alloc_shared(4100)?;
        let p = a.map_shared(first)?.as_ptr().addr();
        let q = a.map_shared(second)?.as_ptr().addr();
        assert_ne!(p, q);
        assert!(a.free(second).is_err());
        assert_eq!(a.reuse_stats().entries, 0);
        a.unmap_shared(first)?;
        a.unmap_shared(second)?;
        a.write(first, 0, &[0x55; 4100])?;
        a.fill(second, 0, 4100, 0xcafef00d)?;
        a.free(first)?;
        a.free(second)?;
        assert_eq!(a.reuse_stats().entries, 2);
        let x = a.alloc_shared(4100)?;
        assert_eq!(a.map_shared(x)?.as_ptr().addr(), q);
        let y = a.alloc_shared(4100)?;
        assert_eq!(a.map_shared(y)?.as_ptr().addr(), p);
        assert_eq!(a.reuse_stats().hits, 2);
        assert!(a.map_shared(second).is_err());
        assert!(a.free(first).is_err());
        for id in [x, y] {
            assert!(![first, second].contains(&id));
            a.unmap_shared(id)?;
            let mut bytes = [0xff; 4100];
            a.read(id, 0, &mut bytes)?;
            assert_eq!(bytes, [0; 4100]);
            a.free(id)?;
        }
        let different = a.alloc_shared(4096)?;
        assert_eq!(a.reuse_stats().misses, 3);
        a.set_reuse(false)?;
        assert_eq!(a.reuse_stats().bytes, 0);
        let before = a.reuse_stats();
        a.free(different)?;
        let fresh = a.alloc_shared(4096)?;
        a.free(fresh)?;
        assert_eq!(a.reuse_stats(), before);
        assert_eq!(a.submissions(), 1);
        Ok(())
    }

    #[test]
    #[ignore = "requires an explicit CPU Vulkan ICD"]
    fn software_shared_reuse_limits() -> Result<()> {
        let mut a = Arena::software()?;
        let mut total = 0;
        for size in 1..=MAX_ENTRIES + 1 {
            let id = a.alloc_shared(size * 4)?;
            if size != 1 {
                total += a.live()?.buffers[&id].allocation_size;
            }
            a.free(id)?;
        }
        let stats = a.reuse_stats();
        assert_eq!(stats.entries, MAX_ENTRIES);
        assert_eq!(stats.evicted, 1);
        assert_eq!(stats.bytes, total);
        assert_eq!(a.live()?.cache.idle.front().unwrap().bytes, 8);
        a.trim()?;
        let large = a.alloc_shared(3 << 20)?;
        let next = a.alloc_shared(2 << 20)?;
        let size = a.live()?.buffers[&next].allocation_size;
        a.free(large)?;
        a.free(next)?;
        assert_eq!(a.reuse_stats().entries, 1);
        assert_eq!(a.reuse_stats().bytes, size);
        let oversized = a.alloc_shared((MAX_BYTES + 4) as usize)?;
        a.free(oversized)?;
        assert_eq!(a.reuse_stats().bytes, size);
        a.trim()?;
        assert_eq!(a.reuse_stats().bytes, 0);
        Ok(())
    }

    #[test]
    #[ignore = "requires an explicit CPU Vulkan ICD"]
    fn software_shared_allocation_count_pressure() -> Result<()> {
        let mut a = Arena::software()?;
        // Simulate a smaller Vulkan limit without exceeding the actual one.
        a.live()?.ctx.limits.max_memory_allocation_count = 3;
        for size in [64, 128] {
            let id = a.alloc_shared(size)?;
            a.free(id)?;
        }
        let shared = a.alloc_shared(256)?;
        assert_eq!(a.reuse_stats().entries, 1);
        let local = a.alloc(64)?;
        assert_eq!(a.reuse_stats().entries, 0);
        assert_eq!(a.reuse_stats().evicted, 2);
        assert!(a.alloc_shared(32).is_err());
        // The reserved third allocation remains available for staging.
        a.write(local, 0, &[7; 64])?;
        a.copy(local, shared, 0, 0, 64)?;
        let mut out = [0; 64];
        a.read(shared, 0, &mut out)?;
        assert_eq!(out, [7; 64]);
        a.free(local)?;
        assert_eq!(a.reuse_stats().entries, 0);
        Ok(())
    }
}
