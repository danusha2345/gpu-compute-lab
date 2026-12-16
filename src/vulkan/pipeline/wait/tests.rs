use super::*;
use crate::{input, reference, vulkan::Queue};

#[test]
fn deadline_is_shared_and_zero_budget_does_not_spin() {
    for (elapsed, remaining) in [(3, 7), (10, 0), (20, 0)] {
        let mut ctrl = Controller {
            policy: WaitPolicy::PollOnce,
            ..Controller::default()
        };
        let mut trace = Vec::new();
        let ready = ctrl
            .timed_probe(
                Duration::from_nanos(10),
                || Duration::from_nanos(elapsed),
                &mut |ns| {
                    trace.push(ns);
                    Ok(false)
                },
            )
            .unwrap();
        assert!(!ready);
        assert_eq!(trace, [None, Some(remaining)]);
        assert_eq!(ctrl.stats.timeouts, 1);
    }
    for policy in [
        WaitPolicy::Blocking,
        WaitPolicy::PollOnce,
        WaitPolicy::Adaptive,
    ] {
        let mut ctrl = Controller {
            policy,
            ..Controller::default()
        };
        assert!(
            ctrl.wait(Duration::ZERO, |ns| {
                assert_eq!(ns, Some(0));
                Ok(true)
            })
            .unwrap()
        );
        assert_eq!(ctrl.stats.polls, 0);
        assert_eq!(ctrl.stats.blocking_calls, 1);
    }
}

#[test]
fn probe_limits_and_adaptive_recovery() {
    let mut ctrl = Controller {
        policy: WaitPolicy::Adaptive,
        ..Controller::default()
    };
    for misses in 1..=10 {
        assert!(ctrl.should_probe());
        let before = ctrl.stats.polls;
        assert!(
            ctrl.timed_probe(Duration::from_secs(1), || Duration::ZERO, &mut |ns| Ok(
                ns.is_some()
            ))
            .unwrap()
        );
        assert_eq!(ctrl.stats.polls - before, u64::from(MAX_POLLS));
        for _ in 0..(1 << misses.min(6)) - 1 {
            assert!(!ctrl.should_probe());
        }
    }
    let mut n = 0;
    assert!(ctrl.should_probe());
    assert!(
        ctrl.timed_probe(Duration::from_secs(1), || Duration::ZERO, &mut |ns| {
            assert!(ns.is_none());
            n += 1;
            Ok(n == 2)
        })
        .unwrap()
    );
    assert_eq!(ctrl.stats.poll_hits, 1);
    assert_eq!(ctrl.misses, 0);
    assert_eq!(ctrl.extra_us, 1);
    assert!(ctrl.should_probe());
    let before = ctrl.stats.polls;
    assert!(
        !ctrl
            .timed_probe(
                Duration::from_secs(1),
                || Duration::from_micros(3),
                &mut |_| Ok(false)
            )
            .unwrap()
    );
    assert_eq!(ctrl.stats.polls - before, 1);
    assert_eq!(ctrl.stats.timeouts, 1);
}

#[test]
fn status_error_never_retries_or_counts_as_a_timeout() {
    for policy in [
        WaitPolicy::Blocking,
        WaitPolicy::PollOnce,
        WaitPolicy::Adaptive,
    ] {
        let mut ctrl = Controller {
            policy,
            ..Controller::default()
        };
        let mut called = 0;
        let err = ctrl
            .wait(Duration::MAX, |ns| {
                called += 1;
                assert_eq!(ns, (policy == WaitPolicy::Blocking).then_some(u64::MAX));
                Err("device error".into())
            })
            .unwrap_err();
        assert_eq!(err, "device error");
        assert_eq!(called, 1);
        assert_eq!(ctrl.stats.timeouts, 0);
    }
}

#[test]
#[ignore = "requires a Vulkan CPU ICD"]
fn software_policy_stats_ticket_order_and_query_toggle() -> Result<()> {
    let mut p = Queue::software(257)?.into_pipeline(2, 3)?;
    assert_eq!(p.wait_policy(), WaitPolicy::Blocking);
    assert!(p.last_gpu_timing().is_none());
    let supported = p.set_gpu_timing(true).is_ok();
    for policy in [
        WaitPolicy::Blocking,
        WaitPolicy::PollOnce,
        WaitPolicy::Adaptive,
    ] {
        p.set_wait_policy(policy)?;
        p.reset_wait_stats();
        let a = p.submit(&[input(257, 7)], 3)?.unwrap();
        let b = p.submit(&[input(257, 8), input(257, 9)], 1)?.unwrap();
        assert!(p.set_gpu_timing(false).is_err());
        assert!(p.set_wait_policy(WaitPolicy::Blocking).is_err());
        assert_eq!(p.wait_policy(), policy);
        let mut out = [vec![0; 257], vec![0; 257]];
        p.wait(b, &mut out)?;
        let mut expected = input(257, 9);
        reference(&mut expected, 1);
        assert_eq!(out[1], expected);
        assert_eq!(p.last_gpu_timing().is_some(), supported);
        p.wait(a, &mut out[..1])?;
        let mut expected = input(257, 7);
        reference(&mut expected, 3);
        assert_eq!(out[0], expected);
        let s = p.wait_stats();
        assert_eq!(s.waits, 2);
        assert_eq!(s.blocking_calls + s.poll_hits, 2);
        assert_eq!(s.timeouts, 0);
        assert_eq!(s.polls == 0, policy == WaitPolicy::Blocking);
        let _discard = p.submit(&[input(257, 12)], 2)?.unwrap();
        p.drain_discard()?;
        assert_eq!(s, p.wait_stats());
    }
    p.set_gpu_timing(false)?;
    assert!(p.last_gpu_timing().is_none());
    p.execute_stream(&mut [input(257, 43)], 2, 1)?;
    assert!(p.last_gpu_timing().is_none());
    Ok(())
}
