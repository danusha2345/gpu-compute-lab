//! End-to-end Vulkan latency for a fixed sequence of sixteen submissions.
//! Only one queue is active at a time. All queue setup, CPU references,
//! source resets and full output checks happen outside the host timer.
use gpu_compute_lab::{
    ComputeQueue,
    driver::{Adapter, Backend},
    input, reference,
    scheduler::JobEpoch,
    validate,
    vulkan::{Pipeline, Queue},
};
use std::{cmp::Ordering, time::Instant};

type Result<T> = std::result::Result<T, String>;
const SUBMITS: usize = 16;
const REPEATS: usize = 9;
const MAX_BATCH: usize = 4;
const DEPTH: [usize; 4] = [0, 1, 2, 4]; // zero denotes the blocking API

fn order(round: usize) -> [usize; 4] {
    // Balance positions and immediate predecessors in each block of four.
    [0, 1, 3, 2].map(|i| (i + round) % 4)
}

fn inputs(words: usize, batch: usize, steps: u32, round: usize) -> Vec<Vec<u32>> {
    (0..SUBMITS * batch)
        .map(|i| {
            let id = (round * SUBMITS * MAX_BATCH + i) as u32;
            let seed =
                id.wrapping_mul(0x85eb_ca6b) ^ words as u32 ^ (batch as u32) << 20 ^ (steps << 24);
            input(words, seed)
        })
        .collect()
}

fn open(adapter: Option<&Adapter>, words: usize) -> Result<Queue> {
    match adapter {
        Some(a) => a.vulkan_queue(words),
        // SAFETY: the built-in Vulkan 1.1 shader uses its own in-bounds
        // src/dst word, an identity lookup table and the standard push ABI.
        None => unsafe {
            Queue::software_with_spirv(words, include_bytes!("../src/vulkan/step.spv"))
        },
    }
}

fn verify_count(before: u64, after: u64) -> Result<()> {
    if after.checked_sub(before) != Some(SUBMITS as u64) {
        return Err(format!(
            "expected {SUBMITS} submissions, counter {before} -> {after}"
        ));
    }
    Ok(())
}

fn blocking(q: &mut Queue, data: &mut [Vec<u32>], batch: usize, steps: u32) -> Result<u64> {
    let before = q.submissions();
    let start = Instant::now();
    if batch == 1 {
        for job in data {
            q.execute(job, steps)?;
        }
    } else {
        for jobs in data.chunks_mut(batch) {
            q.execute_batch(jobs, steps)?;
        }
    }
    let elapsed = start.elapsed();
    verify_count(before, q.submissions())?;
    elapsed
        .as_nanos()
        .try_into()
        .map_err(|_| "duration overflow".into())
}

fn pipelined(
    p: &mut Pipeline,
    depth: usize,
    data: &mut Vec<Vec<u32>>,
    batch: usize,
    steps: u32,
    warmup: bool,
) -> Result<u64> {
    if p.depth() != depth || p.outstanding() != 0 {
        return Err("pipeline depth mismatch or leftover work".into());
    }
    let before = p.submissions();
    if warmup {
        let cancelled = JobEpoch::default();
        cancelled.cancel();
        if p.execute_current(data.clone(), steps, batch, &cancelled)?
            .is_some()
            || p.submissions() != before
        {
            return Err("revoked epoch reached the GPU or published data".into());
        }
    }
    let epoch = JobEpoch::default();
    let jobs = std::mem::take(data);
    let start = Instant::now();
    *data = p
        .execute_current(jobs, steps, batch, &epoch)?
        .ok_or("unexpected cancellation")?;
    let elapsed = start.elapsed();
    verify_count(before, p.submissions())?;
    if p.outstanding() != 0 {
        return Err("pipeline still has unread results".into());
    }
    elapsed
        .as_nanos()
        .try_into()
        .map_err(|_| "duration overflow".into())
}

fn summary(samples: &[u64; REPEATS]) -> Result<(u64, u64)> {
    if samples.contains(&0) {
        return Err("incomplete samples or zero-duration measurement".into());
    }
    let mut sorted = *samples;
    sorted.sort_unstable();
    Ok((sorted[REPEATS / 2], sorted[REPEATS - 1]))
}

fn measure(
    baseline: &mut Queue,
    pipes: &mut [Pipeline; 3],
    target: &str,
    batch: usize,
    steps: u32,
) -> Result<()> {
    let words = baseline.words();
    let mut samples = [[0; REPEATS]; 4];
    let mut data = vec![vec![0; words]; SUBMITS * batch];
    for round in 0..=REPEATS {
        let source = inputs(words, batch, steps, round);
        let mut expected = source.clone();
        for job in &mut expected {
            reference(job, steps);
        }
        for mode in order(round) {
            let depth = DEPTH[mode];
            for (dst, src) in data.iter_mut().zip(&source) {
                dst.copy_from_slice(src);
            }
            let elapsed = if mode == 0 {
                blocking(baseline, &mut data, batch, steps)
            } else {
                pipelined(
                    &mut pipes[mode - 1],
                    depth,
                    &mut data,
                    batch,
                    steps,
                    round == 0,
                )
            }
            .map_err(|e| format!("depth={depth} round={round}: {e}"))?;
            for (i, (got, wanted)) in data.iter().zip(&expected).enumerate() {
                validate(got, wanted)
                    .map_err(|e| format!("depth={depth} round={round} job={i}: {e}"))?;
            }
            if round > 0 {
                samples[mode][round - 1] = elapsed;
            }
        }
    }
    // Reject an incomplete geometry before publishing any speed ratios.
    let stats = samples.iter().map(summary).collect::<Result<Vec<_>>>()?;
    let base = stats[0].0;
    for (i, (median, max)) in stats.into_iter().enumerate() {
        let mode = if i == 0 { "sync" } else { "pipeline" };
        let outcome = match median.cmp(&base) {
            _ if i == 0 => "baseline",
            Ordering::Less => "faster",
            Ordering::Greater => "slower",
            Ordering::Equal => "equal",
        };
        let wins = samples[i]
            .iter()
            .zip(&samples[0])
            .filter(|(a, b)| a < b)
            .count();
        let losses = samples[i]
            .iter()
            .zip(&samples[0])
            .filter(|(a, b)| a > b)
            .count();
        let raw = samples[i].map(|n| n.to_string()).join(",");
        let bytes = words * size_of::<u32>();
        let transferred = bytes * batch * SUBMITS;
        println!(
            "PASS async_queue target={target} bytes={bytes} words={words} batch={batch} steps={steps} group={} mode={mode} depth={} submissions={SUBMITS} h2d_bytes={transferred} d2h_bytes={transferred} warmup=1 repeats={REPEATS} verified_words={} median_ns={median} max_ns={max} speedup={:.4} time_saved_pct={:+.2} outcome={outcome} paired_wins={wins} paired_losses={losses} samples_ns=[{raw}]",
            baseline.group(),
            DEPTH[i],
            words * batch * SUBMITS * (REPEATS + 1),
            base as f64 / median as f64,
            (1.0 - median as f64 / base as f64) * 100.0
        );
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [target] = args.as_slice() else {
        return Err("usage: async_queue <PCI> | async_queue --software".into());
    };
    let adapter = if target == "--software" {
        None
    } else {
        Some(Adapter::select(target, Some(Backend::Vulkan))?)
    };
    let name = adapter.as_ref().map_or("software", Adapter::pci);
    for words in [256, 32_768] {
        let mut baseline = open(adapter.as_ref(), words)?;
        let create = |depth| {
            let mut q = open(adapter.as_ref(), words)?;
            q.set_group(baseline.group())?;
            q.into_pipeline(depth, MAX_BATCH)
        };
        let mut pipes = [create(1)?, create(2)?, create(4)?];
        for batch in [1, 4] {
            for steps in [1, 16] {
                measure(&mut baseline, &mut pipes, name, batch, steps)
                    .map_err(|e| format!("words={words} batch={batch} steps={steps}: {e}"))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warmup_and_each_round_use_all_modes_and_new_data() {
        let mut seen = std::collections::HashSet::new();
        let mut positions = [[0; 4]; 4];
        for round in 0..=REPEATS {
            let mut sequence = order(round);
            if (1..=8).contains(&round) {
                for (position, mode) in sequence.into_iter().enumerate() {
                    positions[position][mode] += 1;
                }
            }
            sequence.sort_unstable();
            assert_eq!(sequence, [0, 1, 2, 3]);
            for job in inputs(256, MAX_BATCH, 16, round) {
                assert!(seen.insert(job[0]));
            }
        }
        assert_eq!(positions, [[2; 4]; 4]);
    }

    #[test]
    fn reject_incomplete_or_extra_work() {
        verify_count(3, 19).unwrap();
        for after in [0, 3, 18, 20] {
            assert!(verify_count(3, after).is_err());
        }
        assert!(summary(&[1, 1, 2, 3, 0, 4, 5, 6, 7]).is_err());
        assert_eq!(summary(&[2, 30, 9, 8, 7, 1, 3, 8, 8]).unwrap(), (8, 30));
    }
}
