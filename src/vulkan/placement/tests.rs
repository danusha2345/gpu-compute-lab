use super::*;
use crate::vulkan::WaitStats;

#[test]
fn acceptance_thresholds_are_inclusive_and_preserve_pair_order() {
    let staged = [100; PAIRS];
    let shared = [110, 95, 95, 95, 95, 95, 95, 95, 100];
    let report = choose(staged, shared);
    assert_eq!(report.selected, Placement::Shared);
    assert_eq!(report.staged_ns, staged);
    assert_eq!(report.shared_ns, Some(shared));
    assert_eq!(choose(staged, [95; PAIRS]).selected, Placement::Shared);
    assert_eq!(choose(staged, [96; PAIRS]).reason, "median_gain_below_5pct");
    assert_eq!(
        choose(staged, [90, 100, 90, 90, 100, 90, 90, 90, 100]).reason,
        "fewer_than_7_pair_wins"
    );
    assert_eq!(
        choose(staged, [90, 90, 110, 110, 90, 90, 90, 90, 90]).reason,
        "inconsistent_halves"
    );
    assert_eq!(
        choose(staged, [90, 90, 90, 90, 90, 110, 110, 90, 90]).reason,
        "inconsistent_halves"
    );
    assert_eq!(
        choose(staged, [90, 90, 90, 90, 111, 90, 90, 90, 90]).reason,
        "worst_case_above_110pct"
    );
    assert_eq!(
        choose([u64::MAX; PAIRS], [u64::MAX / 2; PAIRS]).selected,
        Placement::Shared
    );
}

#[test]
fn pairs_are_compared_by_round_not_by_rank() {
    let staged = [40, 50, 60, 70, 80, 90, 100, 110, 120];
    // Six wins against their actual partners. Independently sorting the
    // samples before counting wins would incorrectly accept this path.
    let shared = [45, 55, 65, 35, 70, 80, 90, 100, 110];
    assert_eq!(choose(staged, shared).reason, "fewer_than_7_pair_wins");
}

#[test]
fn calibration_bounds_are_checked_before_launch() {
    assert!(check_shape(262_144, 8, 16).is_ok());
    assert!(check_shape(1, 1, 1).is_ok());
    for (words, depth, steps) in [
        (0, 1, 1),
        (262_145, 1, 1),
        (1, 0, 1),
        (1, 9, 1),
        (1, 1, 0),
        (1, 1, 17),
    ] {
        assert!(check_shape(words, depth, steps).is_err());
    }
}

#[test]
#[ignore = "requires a CPU Vulkan ICD with cached storage"]
fn software_placement_retains_winner_and_identity() -> Result<()> {
    let mut q = Queue::software(257)?;
    q.set_table(&[91; 256])?;
    let before = q.submissions();
    let (mut p, report) = q.tune_placement(3, 2)?;
    assert_eq!(p.depth(), 3);
    assert_eq!(p.outstanding(), 0);
    assert_eq!(p.wait_stats(), WaitStats::default());
    assert_eq!(p.submissions() - before, 1 + 2 * 10 * 16);
    let shared = report.shared_ns.unwrap();
    assert!(report.staged_ns.iter().chain(&shared).all(|&t| t > 0));
    assert_eq!(report.selected, choose(report.staged_ns, shared).selected);
    // Only the staged path implements transfer-phase timestamps.
    assert_eq!(
        p.set_gpu_timing(true).is_ok(),
        report.selected == Placement::Staged
    );
    p.set_gpu_timing(false)?;
    let mut jobs: Vec<_> = (0..7).map(|i| input(257, 43 + i)).collect();
    let mut expected = jobs.clone();
    for data in &mut expected {
        reference(data, 2);
    }
    p.execute_stream(&mut jobs, 2, 1)?;
    assert_eq!(jobs, expected);
    Ok(())
}

#[test]
#[ignore = "requires a CPU Vulkan ICD"]
fn software_only_missing_memory_type_skips_both_trials() -> Result<()> {
    let mut q = Queue::software(31)?;
    // Hide a capability from the local selector, leaving the actual CPU
    // driver and HOST_VISIBLE staging support unchanged.
    for ty in &mut q.engine.as_mut().unwrap().ctx.memory.memory_types {
        ty.property_flags &= !ash::vk::MemoryPropertyFlags::HOST_CACHED;
    }
    let before = q.submissions();
    let (mut p, report) = q.tune_placement(1, 1)?;
    assert_eq!(report.selected, Placement::Staged);
    assert_eq!(report.reason, "shared_memory_unavailable");
    assert_eq!(report.shared_ns, None);
    assert_eq!(report.staged_ns, [0; PAIRS]);
    assert_eq!(p.submissions() - before, 1); // identity upload only
    let mut jobs = [input(31, 87)];
    let mut expected = jobs.clone();
    reference(&mut expected[0], 1);
    p.execute_stream(&mut jobs, 1, 1)?;
    assert_eq!(jobs, expected);
    Ok(())
}

#[test]
#[ignore = "requires a CPU Vulkan ICD with cached storage"]
fn software_placement_never_exchanges_outstanding_slots() -> Result<()> {
    for direct in [false, true] {
        let mut pair = PlacementPair::new(Queue::software(257)?, 3)?;
        if direct {
            pair.switch()?;
        }
        let _first = pair.active().submit(&[input(257, 1)], 2)?.unwrap();
        let other = pair.active().submit(&[input(257, 2)], 2)?.unwrap();
        assert!(pair.switch().is_err());
        pair.active().wait(other, &mut [vec![0; 257]])?;
        assert!(pair.switch().is_err());
        // Simulate an early error with the first ticket still outstanding.
        // Drop must keep the device alive for the idle and active resources.
        drop(pair);
    }
    Ok(())
}

#[test]
#[ignore = "requires a CPU Vulkan ICD with cached storage"]
fn software_placement_rejects_custom_and_propagates_setup_failure() -> Result<()> {
    // SAFETY: this is the trusted step shader. Custom entry points still
    // require explicit placement and never qualify for auto calibration.
    let q = unsafe { Queue::software_with_spirv(31, include_bytes!("../step.spv"))? };
    assert!(q.tune_placement(1, 1).is_err());
    let mut q = Queue::software(31)?;
    q.engine
        .as_mut()
        .unwrap()
        .ctx
        .limits
        .max_memory_allocation_count = 9;
    let e = q
        .tune_placement(1, 1)
        .err()
        .ok_or("unexpected placement fallback")?;
    assert!(e.contains("allocation limit"));
    Ok(())
}
