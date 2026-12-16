use super::*;
use crate::vulkan::device::Context;
use crate::{ComputeQueue, input, reference};

#[test]
#[ignore = "requires a Vulkan CPU ICD"]
fn software_shared_pipeline_preserves_table_and_ticket_ownership() -> Result<()> {
    let mut p = Queue::software(257)?.into_shared_pipeline(3)?;
    assert!(p.set_gpu_timing(true).is_err());
    assert!(p.submit(&[input(257, 1), input(257, 2)], 2).is_err());
    p.set_wait_policy(WaitPolicy::Adaptive)?;
    for salt in [3u32, 0, 0x85eb_ca6b] {
        p.set_table(&std::array::from_fn(|i| i as u32 ^ salt))?;
        let mut pending = Vec::new();
        for steps in [1, 2, 7] {
            let data = input(257, steps);
            let t = p.submit(&[data], steps)?.unwrap();
            pending.push((t, steps));
        }
        assert_eq!(p.submit(&[input(257, 11)], 1)?, None);
        for (t, steps) in pending.into_iter().rev() {
            let mut expected = input(257, steps);
            for _ in 0..steps {
                reference(&mut expected, 1);
                for x in &mut expected {
                    *x ^= salt;
                }
            }
            let mut output = [vec![0; 257]];
            p.wait(t, &mut output)?;
            assert_eq!(output[0], expected);
            assert!(p.is_ready(t).is_err());
        }
    }
    let _stale = p.submit(&[input(257, 4)], 5)?.unwrap();
    p.drain_discard()?;
    let mut staged = p.into_queue()?.into_pipeline(2, 1)?;
    staged.set_table(&std::array::from_fn(|i| i as u32))?;
    let mut data = [input(257, 1)];
    let mut expected = data.clone();
    reference(&mut expected[0], 3);
    staged.execute_stream(&mut data, 3, 1)?;
    assert_eq!(data, expected);
    Ok(())
}

#[test]
fn depth_and_payload_are_bounded_before_allocation() {
    for depth in 1..=8 {
        for batch in 1..=8 {
            let ceiling = BATCH_BYTES / 4 / depth / batch;
            assert!(check_limits(ceiling, depth, batch).is_ok());
            assert!(check_limits(ceiling + 1, depth, batch).is_err());
        }
    }
    for (d, b) in [(0, 1), (9, 1), (1, 0), (1, 9), (usize::MAX, usize::MAX)] {
        assert!(check_limits(1, d, b).is_err());
    }
}

#[test]
fn full_ring_is_stable_and_holes_are_reused_in_any_order() {
    let mut ring = Ledger::new(3).unwrap();
    let mut foreign = Ledger::new(3).unwrap();
    let mut live = [0, 1, 2].map(|_| ring.reserve(1).unwrap().unwrap());
    assert!(ring.check(foreign.reserve(1).unwrap().unwrap()).is_err());
    for i in 0..96 {
        assert_eq!(ring.reserve(1).unwrap(), None);
        let k = [1, 0, 1, 2][i % 4];
        let old = live[k];
        ring.retire(old).unwrap();
        assert!(ring.retire(old).is_err());
        let new = ring.reserve(4).unwrap().unwrap();
        assert_eq!(new.sequence(), 4 + i as u64);
        assert_eq!(new.slot, old.slot);
        live[k] = new;
        assert!(ring.check(old).is_err());
        assert_eq!(ring.check(new).unwrap().jobs, 4);
        assert_eq!(ring.occupied, 3);
        for &t in &live {
            assert!(ring.check(t).is_ok());
        }
    }
}

#[test]
fn sequence_exhaustion_cannot_alias_a_retired_ticket() {
    let mut ring = Ledger::new(1).unwrap();
    ring.sequence = u64::MAX - 1;
    let ticket = ring.reserve(1).unwrap().unwrap();
    assert_eq!(ticket.sequence(), u64::MAX);
    ring.retire(ticket).unwrap();
    assert!(ring.reserve(1).is_err());
    assert_eq!(ring.occupied, 0);
    assert!(ring.check(ticket).is_err());
}

#[test]
#[ignore = "requires a Vulkan CPU ICD"]
fn software_closed_pipeline_settles_earlier_submissions() -> Result<()> {
    let mut p = Queue::build(Context::software()?, 97)?.into_pipeline(3, 1)?;
    let data = [input(97, 42)];
    let _a = p.submit(&data, 2)?.unwrap();
    let _b = p.submit(&data, 3)?.unwrap();
    // Simulate failure during recording of the third, before submission.
    let _c = p.ledger.reserve(1)?.unwrap();
    p.queue.as_mut().unwrap().failed = true;
    assert!(p.drain_discard().is_err());
    p.settle_before_drop();
    assert!(!p.flights.iter().any(Flight::pending));
    assert!(p.submit(&data, 1).is_err());
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan CPU ICD"]
fn software_pipeline_ticket_lifetime_and_drain() -> Result<()> {
    const N: usize = 257;
    let q = Queue::build(Context::software()?, N)?;
    let mut p = q.into_pipeline(3, 4)?;
    let jobs = |seed: u32, count: usize| {
        (0..count)
            .map(|i| input(N, seed + i as u32))
            .collect::<Vec<_>>()
    };
    let expected = |mut data: Vec<Vec<u32>>, steps| {
        for row in &mut data {
            reference(row, steps);
        }
        data
    };
    let start = p.submissions();
    assert!(p.submit(&[], 1).is_err());
    assert!(p.submit(&jobs(0, 5), 1).is_err());
    assert!(p.submit(&jobs(0, 1), 0).is_err());
    assert!(p.submit(&[vec![0; N - 1]], 1).is_err());
    assert_eq!(p.submissions(), start);
    let a = p.submit(&jobs(1, 1), 2)?.unwrap();
    let b = p.submit(&jobs(10, 4), 1)?.unwrap();
    let c = p.submit(&jobs(30, 3), 5)?.unwrap();
    assert_eq!(p.outstanding(), 3);
    assert_eq!(p.submit(&jobs(80, 1), 1)?, None);
    assert_eq!(p.submissions(), start + 3);
    assert!(p.set_table(&[0; 256]).is_err());
    assert!(p.wait(a, &mut [vec![0; 1]]).is_err());
    assert!(p.try_complete(a, &mut jobs(1, 2)).is_err());
    let mut out = jobs(300, 4);
    if !p.wait_for(b, &mut out, Duration::ZERO)? {
        assert_eq!(out, jobs(300, 4));
        p.wait(b, &mut out)?;
    }
    assert_eq!(out, expected(jobs(10, 4), 1));
    assert!(p.wait(b, &mut out).is_err());
    let d = p.submit(&jobs(100, 2), 3)?.unwrap();
    assert!(p.is_ready(b).is_err());
    let mut last = jobs(0, 2);
    if !p.try_complete(d, &mut last)? {
        p.wait(d, &mut last)?;
    }
    assert_eq!(last, expected(jobs(100, 2), 3));
    for (t, seed, count, steps) in [(c, 30, 3, 5), (a, 1, 1, 2)] {
        let mut dst = jobs(0, count);
        p.wait(t, &mut dst)?;
        assert_eq!(dst, expected(jobs(seed, count), steps));
    }
    assert_eq!(p.outstanding(), 0);
    let stale = p.submit(&jobs(40, 1), 6)?.unwrap();
    p.drain_discard()?;
    assert!(p.is_ready(stale).is_err());
    p.set_table(&[0; 256])?;
    let t = p.submit(&jobs(11, 1), 1)?.unwrap();
    let mut out = jobs(0, 1);
    p.wait(t, &mut out)?;
    let mut want = expected(jobs(11, 1), 1);
    for (i, x) in want[0].iter_mut().enumerate() {
        *x ^= i as u32 & 255;
    }
    assert_eq!(out, want);
    let _unread = p.submit(&jobs(8, 2), 3)?.unwrap();
    let mut q = p.into_queue()?;
    q.set_table(&std::array::from_fn(|i| i as u32))?;
    let mut data = jobs(1, 1);
    q.execute(&mut data[0], 2)?;
    assert_eq!(data, expected(jobs(1, 1), 2));
    Ok(())
}
