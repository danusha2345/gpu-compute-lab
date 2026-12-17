// SPDX-License-Identifier: GPL-2.0-only
//! GR interrupt wait policy. The adapter serializes each queue's generation
//! and notification sequence under its IRQ-safe lock. An IRQ is only a hint.

use super::{INVALID, observe_range};
const STALE: i32 = -116;
const TIMEOUT: i32 = -110;
const OVERFLOW: i32 = -75;
const SLEEP: i32 = 0;
const VERIFY: i32 = 1;
const RESAMPLE: i32 = 2;

#[path = "irq_wake.rs"]
mod wake;
#[cfg(test)]
use wake::{gcl_gr_irq_changed, gcl_gr_irq_route};

/// CPU snapshot only. seq_before precedes all GET and RELEASE reads.
/// seq_after and active_generation are sampled under the same queue lock.
/// Even on SLEEP the adapter must recheck generation and seq_before in the
/// wait condition. On VERIFY it must acquire DMA visibility, check PUT,
/// validate the image and revalidate the generation before retiring slots.
#[repr(C)]
pub struct Sample {
    generation: u64,
    active_generation: u64,
    seq_before: u64,
    seq_after: u64,
    now_ns: u64,
    deadline_ns: u64,
    first: u32,
    jobs: u32,
    count: u32,
    get: u32,
    releases: [u32; 8],
}

fn decide(s: &Sample) -> i32 {
    if s.generation == 0
        || s.deadline_ns == 0
        || !(1..=super::super::RANGE_LIMIT).contains(&s.jobs)
        || !(1..=8).contains(&s.count)
    {
        return INVALID;
    }
    if s.active_generation != s.generation {
        return STALE;
    }
    if s.seq_after < s.seq_before || s.seq_after == u64::MAX {
        return OVERFLOW;
    }
    let progress = observe_range(s.first, s.get, 0, &s.releases[..s.count as usize], s.jobs);
    match progress {
        err if err < 0 => err,
        _ if s.now_ns > s.deadline_ns => TIMEOUT,
        1 => VERIFY,
        _ if s.now_ns == s.deadline_ns => TIMEOUT,
        _ if s.seq_before != s.seq_after => RESAMPLE,
        _ => SLEEP,
    }
}

/// # Safety
/// Caller owns a fully initialized, immutable Sample throughout the call.
/// Never supply MMIO, a DMA mapping or a pointer to live IRQ state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gr_irq_decide(sample: *const Sample) -> i32 {
    if sample.is_null() || !sample.is_aligned() {
        return INVALID;
    }
    // SAFETY: CPU snapshot lifetime and initialization are the caller's contract.
    decide(unsafe { &*sample })
}

#[cfg(test)]
#[path = "gr_irq_tests.rs"]
mod tests;
