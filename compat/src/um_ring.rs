//! Lock-free UM ring, per-device locking, and sliding BAR1 P2P window primitives
//! for the Linux `gcl-compat` (`libcuda.so`) backend.
//!
//! Mirrors the verified Windows breakthroughs (`9b5b9b0`, `3827d7c`, `74380b5`):
//! - 128 MiB VRAM CodeArena (`CODE_ARENA_BYTES`)
//! - 64-slot UM compute ring (`UM_COMPUTE_RING_SLOTS`) & 256-slot UM graph ring (`UM_GRAPH_RING_SLOTS`)
//! - Lock-free `cuEventQuery` via atomic fence observation (`UmEventTracker`)
//! - 256 B inline w32 threshold (`W32_INLINE_MAX_BYTES`) & 1-byte CE2 H2D/D2H fast path (`CE2_TINY_DMA_MIN_BYTES`)
//! - Per-device lock table (`PerDeviceLockTable`) to prevent cross-GPU persistent-kernel deadlocks
//! - Sliding 256 MiB BAR1 P2P window cache (`Bar1PeerWindowCache`) with VA-import lock guard
#![allow(dead_code)]

use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicU64, Ordering},
};

pub const CODE_ARENA_BYTES: usize = 128 << 20;
pub const UM_COMPUTE_RING_SLOTS: usize = 64;
pub const UM_GRAPH_RING_SLOTS: usize = 256;
pub const W32_INLINE_MAX_BYTES: usize = 256;
pub const CE2_TINY_DMA_MIN_BYTES: usize = 1;
pub const MAX_DEVICES: usize = 16;

const BAR1_HUGE_PAGE: u64 = 2 << 20;
const BAR1_HUGE_MASK: u64 = BAR1_HUGE_PAGE - 1;

/// CUDA error codes matching `cuda.h`.
pub const CUDA_SUCCESS: i32 = 0;
pub const CUDA_ERROR_NOT_READY: i32 = 600;

/// Lock-free event completion tracker (`3827d7c`: lock-free `cuEventQuery`).
/// The GPU/CE2 semaphore writes monotonically increasing completion values;
/// readers observe completion via a single `Acquire` load without taking any mutex.
#[derive(Debug)]
pub struct UmEventTracker {
    completed_fence: AtomicU64,
    next_fence: AtomicU64,
}

impl Default for UmEventTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl UmEventTracker {
    pub const fn new() -> Self {
        Self {
            completed_fence: AtomicU64::new(0),
            next_fence: AtomicU64::new(1),
        }
    }

    /// Issue the next monotonically increasing fence value for an event record.
    pub fn record(&self) -> u64 {
        self.next_fence.fetch_add(1, Ordering::Relaxed)
    }

    /// Publish hardware completion up to `fence` (e.g., from CE2 UM-spin sync).
    pub fn signal_complete(&self, fence: u64) {
        self.completed_fence.fetch_max(fence, Ordering::Release);
    }

    /// Observe the highest completed fence value without taking any lock.
    #[inline]
    pub fn completed_fence(&self) -> u64 {
        self.completed_fence.load(Ordering::Acquire)
    }

    /// Lock-free `cuEventQuery`: returns `CUDA_SUCCESS` (0) if `target_fence` has
    /// completed (or is 0 / unrecorded), else `CUDA_ERROR_NOT_READY` (600).
    #[inline]
    pub fn query_lock_free(&self, target_fence: u64) -> i32 {
        if target_fence == 0 || self.completed_fence.load(Ordering::Acquire) >= target_fence {
            CUDA_SUCCESS
        } else {
            CUDA_ERROR_NOT_READY
        }
    }
}

/// Fixed power-of-two user-mode ring slot allocator for compute (64-slot) and
/// graph (256-slot) submission rings (`9b5b9b0`, `3827d7c`).
#[derive(Debug)]
pub struct UmRing<const SLOTS: usize> {
    head: u64,
    tail: u64,
    slot_fences: [u64; SLOTS],
}

impl<const SLOTS: usize> UmRing<SLOTS> {
    pub const fn new() -> Self {
        assert!(SLOTS > 0 && SLOTS.is_power_of_two());
        Self {
            head: 0,
            tail: 0,
            slot_fences: [0; SLOTS],
        }
    }

    pub fn in_flight(&self) -> usize {
        (self.head - self.tail) as usize
    }

    pub fn reclaim(&mut self, completed_fence: u64) -> usize {
        let mut reclaimed = 0;
        while self.tail < self.head {
            let idx = (self.tail as usize) & (SLOTS - 1);
            if self.slot_fences[idx] <= completed_fence {
                self.tail += 1;
                reclaimed += 1;
            } else {
                break;
            }
        }
        reclaimed
    }

    /// Acquire the next ring slot if available, tagging it with `fence`.
    /// Returns `Some(slot_index)` or `None` if all `SLOTS` are still in flight.
    pub fn try_acquire(&mut self, fence: u64, completed_fence: u64) -> Option<usize> {
        self.reclaim(completed_fence);
        if self.in_flight() >= SLOTS {
            return None;
        }
        let idx = (self.head as usize) & (SLOTS - 1);
        self.slot_fences[idx] = fence;
        self.head += 1;
        Some(idx)
    }
}

/// Per-device lock table (`9b5b9b0`: per-device `um_cs`) so independent GPUs
/// never serialize on a single global mutex during persistent-kernel execution.
pub struct PerDeviceLockTable<T> {
    slots: [Mutex<T>; MAX_DEVICES],
}

impl<T: Default> Default for PerDeviceLockTable<T> {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| Mutex::new(T::default())),
        }
    }
}

impl<T> PerDeviceLockTable<T> {
    pub fn lock_device(&self, dev_index: usize) -> Option<MutexGuard<'_, T>> {
        self.slots.get(dev_index)?.lock().ok()
    }
}

/// Decision for a Direct BAR1 P2P transfer against a peer GPU's sliding window (`74380b5`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Bar1SlideAction {
    /// Already mapped at `bar1_offset = target_pa - window_base`.
    Hit { bar1_offset: u64 },
    /// Kernel must slide the peer BAR1 window to `new_base` (2 MiB aligned);
    /// after sliding, the transfer targets `bar1_offset = target_pa - new_base`.
    Slide { new_base: u64, bar1_offset: u64 },
    /// A slide would be required, but peer VA import is active and pins the current window.
    LockedByVaImport,
    /// Range exceeds window size or VRAM free limit.
    Invalid,
}

/// Userspace cache of a peer GPU's sliding BAR1 VRAM window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Bar1PeerWindowCache {
    window_base: u64,
    window_bytes: u64,
    vram_free_limit: u64,
    va_import_locks: u32,
}

impl Bar1PeerWindowCache {
    pub fn new(window_base: u64, window_bytes: u64, vram_free_limit: u64) -> Option<Self> {
        if window_bytes < (4 << 20) || (window_bytes & BAR1_HUGE_MASK) != 0 {
            return None;
        }
        if (window_base & BAR1_HUGE_MASK) != 0
            || window_base.checked_add(window_bytes)? > vram_free_limit
        {
            return None;
        }
        Some(Self {
            window_base,
            window_bytes,
            vram_free_limit,
            va_import_locks: 0,
        })
    }

    pub fn window_base(&self) -> u64 {
        self.window_base
    }

    pub fn window_bytes(&self) -> u64 {
        self.window_bytes
    }

    pub fn vram_free_limit(&self) -> u64 {
        self.vram_free_limit
    }

    /// Pin the current BAR1 window while a peer VA import references its base.
    pub fn lock_va_import(&mut self) -> bool {
        if let Some(next) = self.va_import_locks.checked_add(1) {
            self.va_import_locks = next;
            true
        } else {
            false
        }
    }

    /// Release one peer VA import pin. Returns `false` if no pin was held.
    pub fn unlock_va_import(&mut self) -> bool {
        if let Some(next) = self.va_import_locks.checked_sub(1) {
            self.va_import_locks = next;
            true
        } else {
            false
        }
    }

    pub fn is_va_import_locked(&self) -> bool {
        self.va_import_locks > 0
    }

    pub fn plan_access(&mut self, target_pa: u64, length: u64) -> Bar1SlideAction {
        if length == 0 || length > self.window_bytes {
            return Bar1SlideAction::Invalid;
        }
        if target_pa >= self.window_base {
            if let Some(end_off) = (target_pa - self.window_base).checked_add(length) {
                if end_off <= self.window_bytes {
                    return Bar1SlideAction::Hit {
                        bar1_offset: target_pa - self.window_base,
                    };
                }
            }
        }
        if self.va_import_locks > 0 {
            return Bar1SlideAction::LockedByVaImport;
        }
        let mut new_base = target_pa & !BAR1_HUGE_MASK;
        let Some(new_end) = new_base.checked_add(self.window_bytes) else {
            return Bar1SlideAction::Invalid;
        };
        if new_end > self.vram_free_limit {
            if self.vram_free_limit < self.window_bytes {
                return Bar1SlideAction::Invalid;
            }
            new_base = (self.vram_free_limit - self.window_bytes) & !BAR1_HUGE_MASK;
        }
        if target_pa < new_base {
            return Bar1SlideAction::Invalid;
        }
        let Some(end_off) = (target_pa - new_base).checked_add(length) else {
            return Bar1SlideAction::Invalid;
        };
        if end_off > self.window_bytes {
            return Bar1SlideAction::Invalid;
        }
        self.window_base = new_base;
        Bar1SlideAction::Slide {
            new_base,
            bar1_offset: target_pa - new_base,
        }
    }
}

/// Fast-path classification for H2D/D2H transfers (`3827d7c`).
#[inline]
pub fn use_inline_w32(bytes: usize) -> bool {
    bytes > 0 && bytes <= W32_INLINE_MAX_BYTES && bytes.is_multiple_of(4)
}

#[inline]
pub fn use_ce2_tiny_dma(bytes: usize) -> bool {
    bytes >= CE2_TINY_DMA_MIN_BYTES && bytes <= W32_INLINE_MAX_BYTES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_free_event_query_tracks_monotonic_completion() {
        let tracker = UmEventTracker::new();
        assert_eq!(tracker.query_lock_free(0), CUDA_SUCCESS);
        let f1 = tracker.record();
        let f2 = tracker.record();
        assert_eq!(tracker.query_lock_free(f1), CUDA_ERROR_NOT_READY);
        assert_eq!(tracker.query_lock_free(f2), CUDA_ERROR_NOT_READY);
        tracker.signal_complete(f1);
        assert_eq!(tracker.query_lock_free(f1), CUDA_SUCCESS);
        assert_eq!(tracker.query_lock_free(f2), CUDA_ERROR_NOT_READY);
        tracker.signal_complete(f2);
        assert_eq!(tracker.query_lock_free(f2), CUDA_SUCCESS);
    }

    #[test]
    fn compute_64_and_graph_256_rings_wrap_and_reclaim() {
        let mut compute = UmRing::<UM_COMPUTE_RING_SLOTS>::new();
        for i in 1..=UM_COMPUTE_RING_SLOTS {
            assert_eq!(compute.try_acquire(i as u64, 0), Some(i - 1));
        }
        assert_eq!(compute.try_acquire(65, 0), None);
        assert_eq!(compute.try_acquire(65, 1), Some(0));
        assert_eq!(compute.in_flight(), UM_COMPUTE_RING_SLOTS);

        let mut graph = UmRing::<UM_GRAPH_RING_SLOTS>::new();
        for i in 1..=UM_GRAPH_RING_SLOTS {
            assert_eq!(graph.try_acquire(i as u64, 0), Some(i - 1));
        }
        assert_eq!(graph.try_acquire(257, 0), None);
        assert_eq!(graph.reclaim(128), 128);
        assert_eq!(graph.try_acquire(257, 128), Some(0));
    }

    #[test]
    fn per_device_locks_are_independent() {
        let table = PerDeviceLockTable::<u64>::default();
        let mut g0 = table.lock_device(0).unwrap();
        let mut g1 = table.lock_device(1).unwrap();
        *g0 = 10;
        *g1 = 20;
        assert_eq!(*g0 + *g1, 30);
        assert!(table.lock_device(MAX_DEVICES).is_none());
    }

    #[test]
    fn bar1_peer_window_cache_hits_and_slides() {
        let mut cache = Bar1PeerWindowCache::new(512 << 20, 256 << 20, 23 << 30).unwrap();
        assert_eq!(
            cache.plan_access((512 << 20) + 4096, 65536),
            Bar1SlideAction::Hit { bar1_offset: 4096 }
        );
        assert_eq!(
            cache.plan_access((8 << 30) + 0x1_2000, 1 << 20),
            Bar1SlideAction::Slide {
                new_base: 8 << 30,
                bar1_offset: 0x1_2000,
            }
        );
        assert_eq!(
            cache.plan_access((8 << 30) + (4 << 20), 1 << 20),
            Bar1SlideAction::Hit {
                bar1_offset: 4 << 20,
            }
        );
        assert_eq!(
            cache.plan_access(0, (256 << 20) + 4096),
            Bar1SlideAction::Invalid
        );
    }

    #[test]
    fn bar1_peer_window_va_import_lock_blocks_slide_but_allows_hit() {
        let mut cache = Bar1PeerWindowCache::new(512 << 20, 256 << 20, 23 << 30).unwrap();
        assert!(!cache.is_va_import_locked());
        assert!(cache.lock_va_import());
        assert!(cache.is_va_import_locked());
        assert_eq!(
            cache.plan_access((512 << 20) + 8192, 4096),
            Bar1SlideAction::Hit { bar1_offset: 8192 }
        );
        assert_eq!(
            cache.plan_access(8 << 30, 1 << 20),
            Bar1SlideAction::LockedByVaImport
        );
        assert_eq!(cache.window_base(), 512 << 20);
        assert!(cache.unlock_va_import());
        assert!(!cache.is_va_import_locked());
        assert_eq!(
            cache.plan_access(8 << 30, 1 << 20),
            Bar1SlideAction::Slide {
                new_base: 8 << 30,
                bar1_offset: 0,
            }
        );
    }

    #[test]
    fn tiny_dma_and_w32_thresholds_match_3827d7c() {
        assert_eq!(CODE_ARENA_BYTES, 128 * 1024 * 1024);
        assert!(use_inline_w32(256));
        assert!(!use_inline_w32(260));
        assert!(!use_inline_w32(1));
        assert!(use_ce2_tiny_dma(1));
        assert!(use_ce2_tiny_dma(256));
        assert!(!use_ce2_tiny_dma(0));
    }
}
