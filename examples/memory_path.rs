//! Wall time from the first host upload through the final readback, including
//! the waits. The shared path skips device transfers, but still copies slices
//! on the host. Both paths use the same shader, group size and input sequence.
use gpu_compute_lab::{
    driver::{Adapter, Backend},
    input, reference, validate,
    vulkan::{Pipeline, Queue, WaitPolicy, WaitStats},
};
use std::time::Instant;

type Result<T> = std::result::Result<T, String>;
const PAIRS: usize = 9;
const SUBMITS: usize = 16;
type Series = [u64; PAIRS];

fn inputs(words: usize, round: usize) -> Vec<Vec<u32>> {
    (0..SUBMITS)
        .map(|job| {
            let id = (round * SUBMITS + job) as u32;
            input(words, id.wrapping_mul(0x85eb_ca6b) ^ 0xa56a_9f21)
        })
        .collect()
}

fn run(p: &mut Pipeline, jobs: &mut [Vec<u32>], steps: u32) -> Result<u64> {
    if jobs.len() != SUBMITS || p.outstanding() != 0 || p.wait_policy() != WaitPolicy::Blocking {
        return Err("unexpected stream length, outstanding work or wait policy".into());
    }
    p.reset_wait_stats();
    let before = p.submissions();
    let start = Instant::now();
    p.execute_stream(jobs, steps, 1)?;
    let elapsed = start.elapsed();
    let expected = WaitStats {
        waits: SUBMITS as u64,
        blocking_calls: SUBMITS as u64,
        ..WaitStats::default()
    };
    if p.submissions().checked_sub(before) != Some(SUBMITS as u64)
        || p.outstanding() != 0
        || p.wait_stats() != expected
        || p.last_gpu_timing().is_some()
    {
        return Err(format!(
            "expected {SUBMITS} completed untimestamped submissions, counter {before} -> {}, outstanding={}, waits={:?}",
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

fn median(mut samples: Series) -> u64 {
    samples.sort_unstable();
    samples[PAIRS / 2]
}

fn ratios(staged: Series, shared: Series) -> Result<(f64, f64)> {
    if staged.contains(&0) || shared.contains(&0) {
        return Err("incomplete or zero-duration measurement".into());
    }
    let mut paired: [f64; PAIRS] = std::array::from_fn(|i| staged[i] as f64 / shared[i] as f64);
    paired.sort_unstable_by(f64::total_cmp);
    Ok((
        median(staged) as f64 / median(shared) as f64,
        paired[PAIRS / 2],
    ))
}

fn raw(times: Series) -> String {
    times.map(|t| t.to_string()).join(",")
}

fn measure(adapter: Option<&Adapter>, words: usize, steps: u32, depth: usize) -> Result<()> {
    let open = || match adapter {
        Some(a) => a.vulkan_queue(words),
        None => Queue::software(words),
    };
    let target = adapter.map_or("software", Adapter::pci);
    let staged = open()?;
    let shared = open()?;
    let group = staged.group();
    if shared.group() != group {
        return Err("Vulkan workgroup sizes differ".into());
    }
    let mut pipes = [
        staged.into_pipeline(depth, 1)?,
        shared
            .into_shared_pipeline(depth)
            .map_err(|e| format!("shared Vulkan storage unavailable: {e}"))?,
    ];
    for p in &mut pipes {
        p.set_wait_policy(WaitPolicy::Blocking)?;
        if p.depth() != depth {
            return Err("Vulkan depth mismatch".into());
        }
    }
    let mut samples = [[0; PAIRS]; 2];
    let mut jobs = vec![vec![0; words]; SUBMITS];
    // Round zero warms every slot and is verified but excluded from samples.
    for round in 0..=PAIRS {
        let src = inputs(words, round);
        let mut expected = src.clone();
        for row in &mut expected {
            reference(row, steps);
        }
        // First measured pair staged then shared, next in reverse order.
        for mode in [(round + 1) % 2, round % 2] {
            let path = ["staged", "shared"][mode];
            for (job, row) in jobs.iter_mut().zip(&src) {
                job.copy_from_slice(row);
            }
            let ns = run(&mut pipes[mode], &mut jobs, steps)
                .map_err(|e| format!("{path} round={round}: {e}"))?;
            for (i, (got, want)) in jobs.iter().zip(&expected).enumerate() {
                validate(got, want).map_err(|e| format!("{path} round={round} job={i}: {e}"))?;
            }
            if round != 0 {
                samples[mode][round - 1] = ns;
            }
        }
    }
    let [staged, shared] = samples;
    let (speedup, paired_speedup) = ratios(staged, shared)?;
    let checked = 2 * (PAIRS + 1) * SUBMITS * words;
    println!(
        "PASS memory_path target={target} words={words} steps={steps} batch=1 depth={depth} group={group} wait=blocking submissions={SUBMITS} pairs={PAIRS} warmup_submissions_per_mode={SUBMITS} verified_words={checked} staged_median_ns={} shared_median_ns={} speedup={speedup:.6} paired_speedup={paired_speedup:.6} staged_ns=[{}] shared_ns=[{}]",
        median(staged),
        median(shared),
        raw(staged),
        raw(shared)
    );
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [target] = args.as_slice() else {
        return Err("usage: memory_path <PCI> | memory_path --software".into());
    };
    let adapter = if target == "--software" {
        None
    } else {
        Some(Adapter::select(target, Some(Backend::Vulkan))?)
    };
    for words in [256, 8192, 262144] {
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
    fn ratio_of_medians_and_median_of_ratios() {
        let a = [10, 10, 10, 10, 20, 40, 40, 40, 40];
        let b = [20, 20, 20, 20, 40, 20, 20, 20, 20];
        assert_eq!(ratios(a, b).unwrap(), (1.0, 0.5));
        assert_eq!(ratios(b, a).unwrap(), (1.0, 2.0));
        let mut bad = a;
        bad[8] = 0;
        assert!(ratios(bad, b).is_err());
        assert!(ratios(a, bad).is_err());
    }

    #[test]
    fn distinct_inputs_across_warmup_and_slot_reuse() {
        let mut seen = std::collections::HashSet::new();
        for round in 0..=PAIRS {
            let jobs = inputs(7, round);
            assert_eq!(jobs.len(), SUBMITS);
            assert_eq!(jobs, inputs(7, round));
            for row in jobs {
                assert!(seen.insert(row[0]));
            }
        }
    }
}
