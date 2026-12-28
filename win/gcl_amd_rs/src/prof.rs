//! Lightweight `GCL6_PROF=1` atomic telemetry counters (`dispatches`, `copies`, `p2p_copies`)
//! for the AMD HIP/HSA runtime.

use std::sync::atomic::{AtomicU64, Ordering};

/// Point-in-time snapshot of [`ProfCounters`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProfSnapshot {
    pub dispatches: u64,
    pub copies: u64,
    pub p2p_copies: u64,
}

/// Lock-free atomic telemetry counters (`dispatches`, `copies`, `p2p_copies`).
#[derive(Debug, Default)]
pub struct ProfCounters {
    dispatches: AtomicU64,
    copies: AtomicU64,
    p2p_copies: AtomicU64,
}

impl ProfCounters {
    pub const fn new() -> Self {
        Self {
            dispatches: AtomicU64::new(0),
            copies: AtomicU64::new(0),
            p2p_copies: AtomicU64::new(0),
        }
    }

    #[inline]
    pub fn inc_dispatches(&self) {
        self.dispatches.fetch_add(1, Ordering::Relaxed);
    }

    #[inline]
    pub fn inc_copies(&self) {
        self.copies.fetch_add(1, Ordering::Relaxed);
    }

    #[inline]
    pub fn inc_p2p_copies(&self) {
        self.p2p_copies.fetch_add(1, Ordering::Relaxed);
    }

    #[inline]
    pub fn snapshot(&self) -> ProfSnapshot {
        ProfSnapshot {
            dispatches: self.dispatches.load(Ordering::Relaxed),
            copies: self.copies.load(Ordering::Relaxed),
            p2p_copies: self.p2p_copies.load(Ordering::Relaxed),
        }
    }

    #[inline]
    pub fn reset(&self) {
        self.dispatches.store(0, Ordering::Relaxed);
        self.copies.store(0, Ordering::Relaxed);
        self.p2p_copies.store(0, Ordering::Relaxed);
    }
}

static GLOBAL_PROF: ProfCounters = ProfCounters::new();

/// Parses a `GCL6_PROF` environment variable value.
#[inline]
pub fn is_prof_enabled_value(val: Option<&str>) -> bool {
    let Some(v) = val else {
        return false;
    };
    let trimmed = v.trim();
    trimmed == "1"
        || trimmed.eq_ignore_ascii_case("true")
        || trimmed.eq_ignore_ascii_case("yes")
        || trimmed.eq_ignore_ascii_case("on")
}

/// Returns `true` when `GCL6_PROF=1` (or `true`/`yes`/`on`) is set in the environment.
#[inline]
pub fn prof_enabled() -> bool {
    let val = std::env::var("GCL6_PROF").ok();
    is_prof_enabled_value(val.as_deref())
}

/// Returns the process-global atomic telemetry counters.
#[inline]
pub fn global_prof() -> &'static ProfCounters {
    &GLOBAL_PROF
}

/// Returns a snapshot of the process-global telemetry counters.
#[inline]
pub fn prof_snapshot() -> ProfSnapshot {
    GLOBAL_PROF.snapshot()
}

#[inline]
pub fn record_dispatch() {
    GLOBAL_PROF.inc_dispatches();
}

#[inline]
pub fn record_copy() {
    GLOBAL_PROF.inc_copies();
}

#[inline]
pub fn record_p2p_copy() {
    GLOBAL_PROF.inc_p2p_copies();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hip_hsa::{AmdBackend, HipMemcpyKind, HsaAqlQueueDesc, RecordedAmdOp};
    use crate::virtual_amd::VirtualAmdBackend;

    #[test]
    fn prof_counters_increment_snapshot_and_reset() {
        let counters = ProfCounters::new();
        assert_eq!(
            counters.snapshot(),
            ProfSnapshot {
                dispatches: 0,
                copies: 0,
                p2p_copies: 0,
            }
        );

        counters.inc_dispatches();
        counters.inc_dispatches();
        counters.inc_copies();
        counters.inc_p2p_copies();
        counters.inc_p2p_copies();
        counters.inc_p2p_copies();

        assert_eq!(
            counters.snapshot(),
            ProfSnapshot {
                dispatches: 2,
                copies: 1,
                p2p_copies: 3,
            }
        );

        counters.reset();
        assert_eq!(counters.snapshot(), ProfSnapshot::default());
    }

    #[test]
    fn prof_env_parser_recognizes_gcl6_prof() {
        assert!(is_prof_enabled_value(Some("1")));
        assert!(is_prof_enabled_value(Some(" 1 ")));
        assert!(is_prof_enabled_value(Some("true")));
        assert!(is_prof_enabled_value(Some("YES")));
        assert!(is_prof_enabled_value(Some("on")));
        assert!(!is_prof_enabled_value(Some("0")));
        assert!(!is_prof_enabled_value(Some("false")));
        assert!(!is_prof_enabled_value(Some("")));
        assert!(!is_prof_enabled_value(None));
    }

    #[test]
    fn global_prof_tracks_virtual_amd_dispatch_copy_and_p2p() {
        let mut backend = VirtualAmdBackend::default();
        let d5 = backend.alloc_device(5, 4096).unwrap();
        let d7 = backend.alloc_device(7, 4096).unwrap();
        let h0 = backend.alloc_host(4096).unwrap();
        let q5 = backend
            .create_aql_queue(5, &HsaAqlQueueDesc::default())
            .unwrap();

        let before = prof_snapshot();

        // 1. Host -> Device copy + gcl_step dispatch
        let mut ka = [0u8; 16];
        ka[0..8].copy_from_slice(&d5.to_le_bytes());
        ka[8..12].copy_from_slice(&64u32.to_le_bytes());
        ka[12..16].copy_from_slice(&1u32.to_le_bytes());

        backend
            .submit_ops(
                5,
                q5,
                &[
                    RecordedAmdOp::Memcpy {
                        dst: d5,
                        src: h0,
                        size: 256,
                        kind: HipMemcpyKind::HostToDevice,
                    },
                    RecordedAmdOp::LaunchKernel {
                        kernel_name: "gcl_step".to_string(),
                        grid_dim: [1, 1, 1],
                        block_dim: [64, 1, 1],
                        shared_mem_bytes: 0,
                        kernarg: ka.to_vec(),
                    },
                ],
            )
            .unwrap();

        // 2. P2P copy MI300X[5] -> MI325X[7]
        backend.p2p_copy_between_devices(7, d7, 5, d5, 256).unwrap();
        backend.destroy_aql_queue(q5).unwrap();

        let after = prof_snapshot();
        assert!(
            after.dispatches >= before.dispatches + 1,
            "expected dispatches to increment: before={before:?} after={after:?}"
        );
        assert!(
            after.copies >= before.copies + 2,
            "expected copies to increment: before={before:?} after={after:?}"
        );
        assert!(
            after.p2p_copies >= before.p2p_copies + 1,
            "expected p2p_copies to increment: before={before:?} after={after:?}"
        );
    }
}
