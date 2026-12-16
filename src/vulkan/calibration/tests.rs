use super::*;
use crate::ComputeQueue;

fn trial(batch: usize, depth: usize, median: u64, peak: u64) -> StreamTrial {
    StreamTrial {
        plan: StreamPlan { batch, depth },
        median: Duration::from_micros(median),
        peak_wave: Duration::from_micros(peak),
    }
}

#[test]
fn budget_is_inclusive_and_fallback_is_explicit() {
    let trials = || {
        vec![
            trial(1, 0, 900, 70),
            trial(4, 2, 550, 90),
            trial(8, 4, 400, 400),
        ]
    };
    let p = choose(trials(), Duration::from_micros(90));
    assert_eq!(p.plan, StreamPlan { batch: 4, depth: 2 });
    assert!(p.within_budget);
    let p = choose(trials(), Duration::from_micros(69));
    assert_eq!(p.plan, BASELINE);
    assert!(!p.within_budget);
    assert_eq!(p.trials.len(), 3);
}

#[test]
fn tie_break_is_conservative_and_relative_to_the_fastest_candidate() {
    for (delta, capacity) in [(30, 1), (31, 4)] {
        let trials = vec![
            trial(1, 0, 1000 + delta, 70),
            trial(4, 0, 1010, 200),
            trial(2, 2, 1000, 200),
        ];
        let p = choose(trials, Duration::MAX);
        assert_eq!(p.plan.capacity(), capacity);
        assert_eq!(p.plan.depth, 0);
    }
}

#[test]
fn caps_limit_work_and_skip_unsupported_allocations() {
    let all = candidates(8192, 2, 0, 128).unwrap();
    assert_eq!(all.len(), 12);
    assert_eq!(all[0], BASELINE);
    assert!(all.iter().all(|p| JOBS.is_multiple_of(p.capacity())));
    assert_eq!(all.last().unwrap().capacity(), 32);
    for (words, steps) in [(0, 2), (1, 0), (1, 17), (usize::MAX, 1), (16385, 16)] {
        assert!(candidates(words, steps, 0, 128).is_err());
    }
    assert_eq!(
        candidates(16384, 16, 0, 6).unwrap(),
        [BASELINE, StreamPlan { batch: 2, depth: 0 }]
    );
    assert_eq!(candidates(8192, 2, 6, 51).unwrap().len(), 11);
    assert!(candidates(8192, 2, 0, 5).is_err());
}

#[test]
fn an_incorrect_warmup_or_timed_word_stops_the_probe() {
    let mut samples = Samples::new(StreamPlan { batch: 8, depth: 4 });
    for fail_on in [1, 3] {
        let mut calls = 0;
        let err = samples
            .measure(33, 2, 0..3, |wave| {
                calls += 1;
                for data in &mut *wave {
                    reference(data, 2);
                }
                if calls == fail_on {
                    wave[31][32] ^= 1;
                }
                Ok(())
            })
            .unwrap_err();
        assert!(err.contains("job 31: word 32"));
        assert_eq!(calls, fail_on);
    }
}

#[test]
#[ignore = "requires an explicit CPU Vulkan ICD"]
fn software_measures_all_modes_and_restores_identity() -> Result<()> {
    const N: usize = 257;
    // SAFETY: the checked-in shader is trusted. Calling the custom entry
    // point still does not opt a queue into built-in calibration.
    let custom = unsafe { Queue::software_with_spirv(N, include_bytes!("../step.spv"))? };
    assert!(custom.calibrate_stream(2, Duration::MAX).is_err());
    let mut q = Queue::software(N)?;
    q.set_table(&[7; 256])?;
    let group = q.group();
    let before = q.submissions();
    let (mut q, p) = q.calibrate_stream(2, Duration::MAX)?;
    assert!(p.within_budget);
    assert_eq!(p.trials.len(), 12);
    assert!(p.trials.iter().any(|t| t.plan == p.plan));
    // 1 table upload, 3 depths, 2 warmups and 5 measured rounds per plan.
    assert_eq!(q.submissions() - before, 1 + 3 * 7 * (32 + 16 + 8 + 4));
    assert_eq!(q.group(), group);
    let mut actual = input(N, 8);
    let mut expected = actual.clone();
    reference(&mut expected, 3);
    q.execute(&mut actual, 3)?;
    validate(&actual, &expected)
}
