//! Independent validation of Vulkan memory placement. Two logical devices
//! target the same adapter. Only one is active at a time. Setup measures
//! pipeline construction or tuning on a fresh queue, excluding device open.
use gpu_compute_lab::{
    driver::{Adapter, Backend},
    input, reference, validate,
    vulkan::{Pipeline, Placement, PlacementReport, Queue, WaitPolicy, WaitStats},
};
use std::{cmp::Ordering, time::Instant};

type Result<T> = std::result::Result<T, String>;
const PAIRS: usize = 9;
const SUBMITS: usize = 16;
type Series = [u64; PAIRS];

fn open(adapter: Option<&Adapter>, words: usize) -> Result<Queue> {
    match adapter {
        Some(a) => a.vulkan_queue(words),
        None => Queue::software(words),
    }
}

fn inputs(words: usize, steps: u32, depth: usize, round: usize) -> Vec<Vec<u32>> {
    // A dedicated seed range for validation, disjoint from calibration.
    let prefix =
        0xdd00_0000 | (u32::from(words == 262_144) << 20) | ((depth as u32) << 16) | (steps << 8);
    (0..SUBMITS)
        .map(|job| input(words, prefix | (round * SUBMITS + job) as u32))
        .collect()
}

fn run(p: &mut Pipeline, jobs: &mut [Vec<u32>], steps: u32) -> Result<u64> {
    if jobs.len() != SUBMITS || p.outstanding() != 0 || p.wait_policy() != WaitPolicy::Blocking {
        return Err("unexpected job count, pending work or wait policy".into());
    }
    p.reset_wait_stats();
    let before = p.submissions();
    let start = Instant::now();
    p.execute_stream(jobs, steps, 1)?;
    let elapsed = start.elapsed();
    let waits = WaitStats {
        waits: SUBMITS as u64,
        blocking_calls: SUBMITS as u64,
        ..WaitStats::default()
    };
    if p.submissions().checked_sub(before) != Some(SUBMITS as u64)
        || p.outstanding() != 0
        || p.wait_stats() != waits
        || p.last_gpu_timing().is_some()
    {
        return Err(format!(
            "expected {SUBMITS} completed submissions, counter {before} -> {}, outstanding={}, waits={:?}",
            p.submissions(),
            p.outstanding(),
            p.wait_stats()
        ));
    }
    elapsed
        .as_nanos()
        .try_into()
        .map_err(|_| "duration overflow".into())
}

fn compare(
    mut pipes: [Pipeline; 2],
    words: usize,
    steps: u32,
    depth: usize,
) -> Result<[Series; 2]> {
    for p in &mut pipes {
        if p.depth() != depth {
            return Err("unexpected pipeline depth".into());
        }
        p.set_wait_policy(WaitPolicy::Blocking)?;
    }
    let mut samples = [[0; PAIRS]; 2];
    let mut jobs = vec![vec![0; words]; SUBMITS];
    for round in 0..=PAIRS {
        let original = inputs(words, steps, depth, round);
        let mut expected = original.clone();
        for row in &mut expected {
            reference(row, steps);
        }
        // Warm both paths, then alternate which runs first. Restore all
        // inputs before the timer, even when both pipelines use staging.
        for i in [1 - round % 2, round % 2] {
            let path = ["staged", "selected"][i];
            for (dst, src) in jobs.iter_mut().zip(&original) {
                dst.copy_from_slice(src);
            }
            let ns = run(&mut pipes[i], &mut jobs, steps)
                .map_err(|e| format!("{path} round={round}: {e}"))?;
            for (j, (actual, wanted)) in jobs.iter().zip(&expected).enumerate() {
                validate(actual, wanted)
                    .map_err(|e| format!("{path} round={round} job={j}: {e}"))?;
            }
            if round > 0 {
                samples[i][round - 1] = ns;
            }
        }
    }
    Ok(samples)
}

fn median(mut ns: Series) -> Result<u64> {
    if ns.contains(&0) {
        return Err("incomplete or zero-duration series".into());
    }
    ns.sort_unstable();
    Ok(ns[PAIRS / 2])
}

fn raw(ns: Series) -> String {
    format!("[{}]", ns.map(|v| v.to_string()).join(","))
}

fn check_report(r: &PlacementReport) -> Result<()> {
    if let Some(shared) = r.shared_ns {
        median(r.staged_ns)?;
        median(shared)?;
    } else if r.selected == Placement::Shared {
        return Err("shared placement selected without a trial".into());
    }
    Ok(())
}

fn measure(adapter: Option<&Adapter>, words: usize, steps: u32, depth: usize) -> Result<()> {
    let baseline = open(adapter, words)?;
    let candidate = open(adapter, words)?;
    let group = baseline.group();
    if candidate.group() != group {
        return Err("workgroup sizes differ".into());
    }
    let start = Instant::now();
    let staged = baseline.into_pipeline(depth, 1)?;
    let staged_setup_ns = start.elapsed().as_nanos();
    let start = Instant::now();
    let (selected, report) = candidate.tune_placement(depth, steps)?;
    let setup_ns = start.elapsed().as_nanos();
    check_report(&report)?;
    let [a, b] = compare([staged, selected], words, steps, depth)?;
    let staged_median_ns = median(a)?;
    let selected_median_ns = median(b)?;
    let speedup = staged_median_ns as f64 / selected_median_ns as f64;
    let wins = b.iter().zip(&a).filter(|(x, y)| x < y).count();
    let losses = b.iter().zip(&a).filter(|(x, y)| x > y).count();
    let outcome = match selected_median_ns.cmp(&staged_median_ns) {
        Ordering::Less => "faster",
        Ordering::Equal => "equal",
        Ordering::Greater => "slower",
    };
    let target = adapter.map_or("software", Adapter::pci);
    let placement = match report.selected {
        Placement::Staged => "staged",
        Placement::Shared => "shared",
    };
    // A device without compatible shared memory can skip both calibration
    // trials. Its zero-filled report is not a timing sample.
    let shared = report.shared_ns.map_or_else(|| "NA".into(), raw);
    let calibration = if report.staged_ns == [0; PAIRS] {
        "NA".into()
    } else {
        raw(report.staged_ns)
    };
    println!(
        "PASS auto_memory target={target} words={words} steps={steps} depth={depth} batch=1 group={group} wait=blocking submissions={SUBMITS} pairs={PAIRS} warmup=1 selected={placement} reason={} setup_ns={setup_ns} staged_setup_ns={staged_setup_ns} staged_median_ns={staged_median_ns} selected_median_ns={selected_median_ns} speedup={speedup:.6} paired_wins={wins} paired_losses={losses} outcome={outcome} same_path={} verified_words={} calibration_staged_ns={calibration} calibration_shared_ns={shared} staged_ns={} selected_ns={}",
        report.reason,
        report.selected == Placement::Staged,
        words * SUBMITS * 2 * (PAIRS + 1),
        raw(a),
        raw(b)
    );
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [target] = args.as_slice() else {
        return Err("usage: auto_memory <PCI> | auto_memory --software".into());
    };
    let adapter = if target == "--software" {
        None
    } else {
        Some(Adapter::select(target, Some(Backend::Vulkan))?)
    };
    for words in [8192, 262_144] {
        for steps in [1, 2, 16] {
            for depth in [1, 4] {
                measure(adapter.as_ref(), words, steps, depth)
                    .map_err(|e| format!("words={words} steps={steps} depth={depth}: {e}"))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_seeds_change_across_rounds_and_ticket_reuse() {
        let mut seen = std::collections::HashSet::new();
        for round in 0..=PAIRS {
            for job in inputs(8192, 2, 4, round) {
                assert!(seen.insert(job[0]));
            }
        }
        assert_eq!(seen.len(), (PAIRS + 1) * SUBMITS);
    }

    #[test]
    fn skipped_trials_do_not_enter_a_median() {
        let mut r = PlacementReport {
            selected: Placement::Staged,
            staged_ns: [0; PAIRS],
            shared_ns: None,
            reason: "shared_memory_unavailable",
        };
        check_report(&r).unwrap();
        r.selected = Placement::Shared;
        assert!(check_report(&r).is_err());
        r.shared_ns = Some([1; PAIRS]);
        assert!(check_report(&r).is_err());
        r.staged_ns = [7, 3, 9, 1, 4, 5, 2, 8, 6];
        check_report(&r).unwrap();
        assert_eq!(median(r.staged_ns).unwrap(), 5);
        assert_eq!(raw(r.staged_ns), "[7,3,9,1,4,5,2,8,6]");
    }
}
