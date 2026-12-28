//! Zero-overhead `#![no_std]` built-in telemetry profiler for GCL6 UM runtime.
//!
//! Uses relaxed `AtomicU64` counters so instrumentation can be gated behind a
//! single cached environment bit (`GCL_ENV_PROF`) in `gcl_nvcuda.c` with zero
//! overhead when disabled and lock-free increments when enabled.

use core::sync::atomic::{AtomicU64, Ordering};

pub const GCL_PROF_KERNEL_LAUNCHES: u32 = 0;
pub const GCL_PROF_GRAPH_LAUNCHES: u32 = 1;
pub const GCL_PROF_P2P_UM_GR_COPIES: u32 = 2;
pub const GCL_PROF_P2P_KMD_COPIES: u32 = 3;
pub const GCL_PROF_D2H_UM_COPIES: u32 = 4;
pub const GCL_PROF_D2H_KMD_COPIES: u32 = 5;
pub const GCL_PROF_H2D_UM_COPIES: u32 = 6;
pub const GCL_PROF_H2D_KMD_COPIES: u32 = 7;
pub const GCL_PROF_KMD_IOCTLS: u32 = 8;
pub const GCL_PROF_PTX_JIT_COMPILES: u32 = 9;
pub const GCL_PROF_PTX_JIT_CACHE_HITS: u32 = 10;
pub const GCL_PROF_SYNC_WAITS: u32 = 11;
pub const GCL_PROF_METRIC_COUNT: usize = 12;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclProfSnapshot {
    pub kernel_launches: u64,
    pub graph_launches: u64,
    pub p2p_um_gr_copies: u64,
    pub p2p_kmd_copies: u64,
    pub d2h_um_copies: u64,
    pub d2h_kmd_copies: u64,
    pub h2d_um_copies: u64,
    pub h2d_kmd_copies: u64,
    pub kmd_ioctls: u64,
    pub ptx_jit_compiles: u64,
    pub ptx_jit_cache_hits: u64,
    pub sync_waits: u64,
}

const _: () = {
    assert!(core::mem::size_of::<GclProfSnapshot>() == 96);
};

static PROF_COUNTERS: [AtomicU64; GCL_PROF_METRIC_COUNT] =
    [const { AtomicU64::new(0) }; GCL_PROF_METRIC_COUNT];

#[inline]
pub fn prof_inc(metric_id: u32, delta: u64) {
    let idx = metric_id as usize;
    if idx < GCL_PROF_METRIC_COUNT {
        PROF_COUNTERS[idx].fetch_add(delta, Ordering::Relaxed);
    }
}

#[inline]
pub fn prof_read_snapshot() -> GclProfSnapshot {
    GclProfSnapshot {
        kernel_launches: PROF_COUNTERS[GCL_PROF_KERNEL_LAUNCHES as usize].load(Ordering::Relaxed),
        graph_launches: PROF_COUNTERS[GCL_PROF_GRAPH_LAUNCHES as usize].load(Ordering::Relaxed),
        p2p_um_gr_copies: PROF_COUNTERS[GCL_PROF_P2P_UM_GR_COPIES as usize].load(Ordering::Relaxed),
        p2p_kmd_copies: PROF_COUNTERS[GCL_PROF_P2P_KMD_COPIES as usize].load(Ordering::Relaxed),
        d2h_um_copies: PROF_COUNTERS[GCL_PROF_D2H_UM_COPIES as usize].load(Ordering::Relaxed),
        d2h_kmd_copies: PROF_COUNTERS[GCL_PROF_D2H_KMD_COPIES as usize].load(Ordering::Relaxed),
        h2d_um_copies: PROF_COUNTERS[GCL_PROF_H2D_UM_COPIES as usize].load(Ordering::Relaxed),
        h2d_kmd_copies: PROF_COUNTERS[GCL_PROF_H2D_KMD_COPIES as usize].load(Ordering::Relaxed),
        kmd_ioctls: PROF_COUNTERS[GCL_PROF_KMD_IOCTLS as usize].load(Ordering::Relaxed),
        ptx_jit_compiles: PROF_COUNTERS[GCL_PROF_PTX_JIT_COMPILES as usize].load(Ordering::Relaxed),
        ptx_jit_cache_hits: PROF_COUNTERS[GCL_PROF_PTX_JIT_CACHE_HITS as usize]
            .load(Ordering::Relaxed),
        sync_waits: PROF_COUNTERS[GCL_PROF_SYNC_WAITS as usize].load(Ordering::Relaxed),
    }
}

#[inline]
pub fn prof_snapshot(out: *mut GclProfSnapshot) -> bool {
    if out.is_null() || !out.is_aligned() {
        return false;
    }
    unsafe {
        out.write(prof_read_snapshot());
    }
    true
}

#[inline]
pub fn prof_reset() {
    for c in &PROF_COUNTERS {
        c.store(0, Ordering::Relaxed);
    }
}

#[cfg(test)]
pub(crate) static TEST_PROF_LOCK: crate::spinlock::SpinLock<()> = crate::spinlock::SpinLock::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};
    use core::ptr;

    #[test]
    fn snapshot_layout_is_96_bytes() {
        assert_eq!(size_of::<GclProfSnapshot>(), 96);
        assert_eq!(offset_of!(GclProfSnapshot, kernel_launches), 0);
        assert_eq!(offset_of!(GclProfSnapshot, graph_launches), 8);
        assert_eq!(offset_of!(GclProfSnapshot, p2p_um_gr_copies), 16);
        assert_eq!(offset_of!(GclProfSnapshot, p2p_kmd_copies), 24);
        assert_eq!(offset_of!(GclProfSnapshot, d2h_um_copies), 32);
        assert_eq!(offset_of!(GclProfSnapshot, d2h_kmd_copies), 40);
        assert_eq!(offset_of!(GclProfSnapshot, h2d_um_copies), 48);
        assert_eq!(offset_of!(GclProfSnapshot, h2d_kmd_copies), 56);
        assert_eq!(offset_of!(GclProfSnapshot, kmd_ioctls), 64);
        assert_eq!(offset_of!(GclProfSnapshot, ptx_jit_compiles), 72);
        assert_eq!(offset_of!(GclProfSnapshot, ptx_jit_cache_hits), 80);
        assert_eq!(offset_of!(GclProfSnapshot, sync_waits), 88);
    }

    #[test]
    fn prof_inc_snapshot_and_reset_all_counters() {
        let _guard = TEST_PROF_LOCK.lock();
        prof_reset();

        for id in 0..GCL_PROF_METRIC_COUNT as u32 {
            prof_inc(id, (id as u64) + 1);
            prof_inc(id, 10);
        }

        let mut snap = GclProfSnapshot::default();
        assert!(prof_snapshot(&mut snap));
        assert_eq!(snap.kernel_launches, 11);
        assert_eq!(snap.graph_launches, 12);
        assert_eq!(snap.p2p_um_gr_copies, 13);
        assert_eq!(snap.p2p_kmd_copies, 14);
        assert_eq!(snap.d2h_um_copies, 15);
        assert_eq!(snap.d2h_kmd_copies, 16);
        assert_eq!(snap.h2d_um_copies, 17);
        assert_eq!(snap.h2d_kmd_copies, 18);
        assert_eq!(snap.kmd_ioctls, 19);
        assert_eq!(snap.ptx_jit_compiles, 20);
        assert_eq!(snap.ptx_jit_cache_hits, 21);
        assert_eq!(snap.sync_waits, 22);

        prof_reset();
        assert!(prof_snapshot(&mut snap));
        assert_eq!(snap, GclProfSnapshot::default());
    }

    #[test]
    fn prof_out_of_range_and_null_ptr_are_safe() {
        let _guard = TEST_PROF_LOCK.lock();
        prof_reset();

        prof_inc(GCL_PROF_METRIC_COUNT as u32, 99);
        prof_inc(u32::MAX, 123);
        assert!(!prof_snapshot(ptr::null_mut()));

        let snap = prof_read_snapshot();
        assert_eq!(snap, GclProfSnapshot::default());
    }
}
