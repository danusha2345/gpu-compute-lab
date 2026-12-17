// SPDX-License-Identifier: GPL-2.0-only
use super::super::{BAD, TAG};
use super::*;

fn group() -> Sample {
    Sample {
        generation: 3,
        active_generation: 3,
        seq_before: 9,
        seq_after: 9,
        now_ns: 8,
        deadline_ns: 10,
        first: 509,
        jobs: 519,
        count: 8,
        get: 5,
        releases: core::array::from_fn(|i| TAG + 509 + i as u32),
    }
}

#[test]
fn shared_and_stale_causes_are_not_notifications() {
    assert_eq!(gcl_gr_irq_route(0, 3, 3), 0);
    assert_eq!(gcl_gr_irq_route(1, 2, 3), 1);
    assert_eq!(gcl_gr_irq_route(1, 0, 0), 1);
    assert_eq!(gcl_gr_irq_route(1, 3, 3), 2);
    assert_eq!(gcl_gr_irq_route(2, 3, 3), INVALID);
}

#[test]
fn consume_only_after_get_and_all_lanes_even_on_wrap() {
    let mut s = group();
    assert_eq!(decide(&s), VERIFY);
    for lane in 0..8 {
        let v = s.releases[lane];
        s.releases[lane] = 0;
        assert_eq!(decide(&s), SLEEP);
        s.seq_after += 1;
        assert_eq!(decide(&s), RESAMPLE);
        s.releases[lane] = v - 512;
        assert_eq!(decide(&s), BAD);
        s.releases[lane] = v;
        s.seq_before = s.seq_after;
    }
    s.get = 4;
    assert_eq!(decide(&s), SLEEP);
    s.get = 6;
    assert_eq!(decide(&s), BAD);
}

#[test]
fn interrupt_before_during_and_after_snapshot() {
    let mut s = group();
    // An early completed dispatch is immediately visible without another edge.
    assert_eq!(decide(&s), VERIFY);
    s.releases[0] = 0;
    s.seq_after += 1;
    assert_eq!(decide(&s), RESAMPLE);
    s.seq_before = s.seq_after;
    assert_eq!(decide(&s), SLEEP);
    // IRQ during queue insertion, before actually blocking.
    s.seq_after += 1;
    assert_eq!(
        gcl_gr_irq_changed(s.generation, s.seq_before, s.active_generation, s.seq_after),
        1
    );
    s.seq_before = s.seq_after;
    assert_eq!(
        gcl_gr_irq_changed(s.generation, s.seq_before, s.active_generation, s.seq_after),
        0
    );
    s.active_generation += 1;
    assert_eq!(
        gcl_gr_irq_changed(s.generation, s.seq_before, s.active_generation, s.seq_after),
        1
    );
    s.releases[0] = TAG + s.first;
    assert_eq!(decide(&s), STALE);
}

#[test]
fn spurious_storm_cannot_extend_deadline() {
    let mut s = group();
    s.get = 4;
    for _ in 0..2 {
        s.seq_after += 1;
        assert_eq!(decide(&s), RESAMPLE);
        s.now_ns += 1;
    }
    assert_eq!(decide(&s), TIMEOUT);
    s.get = 5;
    assert_eq!(decide(&s), VERIFY);
    s.now_ns += 1;
    assert_eq!(decide(&s), TIMEOUT);
}

#[test]
fn malformed_snapshot_and_counter_exhaustion_fail_closed() {
    let mut s = group();
    assert_eq!(core::mem::size_of::<Sample>(), 96);
    // SAFETY: null is rejected before dereference, other samples are private.
    unsafe {
        assert_eq!(gcl_gr_irq_decide(core::ptr::null()), INVALID);
        for n in [0, 9, u32::MAX] {
            s.count = n;
            assert_eq!(gcl_gr_irq_decide(&s), INVALID);
        }
        s.count = 8;
        assert_eq!(gcl_gr_irq_decide(&s), VERIFY);
    }
    s.seq_after = 0;
    assert_eq!(decide(&s), OVERFLOW);
    s.seq_after = u64::MAX;
    assert_eq!(decide(&s), OVERFLOW);
}
