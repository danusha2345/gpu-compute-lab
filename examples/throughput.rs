//! Compare the built-in Vulkan queue's single and batched submissions.
//! Each sample is host wall time for eight jobs, including both transfers
//! and completion waits. CPU preparation and verification are untimed.
use gpu_compute_lab::{
    ComputeQueue,
    driver::{Adapter, Backend},
    input, reference, validate,
    vulkan::Queue,
};
use std::time::Instant;

type Result<T> = std::result::Result<T, String>;
const JOBS: usize = 8;
const BATCH: [usize; 4] = [1, 2, 4, 8];
const REPEATS: usize = 9;

fn order(round: usize) -> [usize; 4] {
    if round == 0 {
        // Warm the widest batch first so the staging buffers are large enough.
        return [3, 2, 1, 0];
    }
    // Each four-round block balances both position and immediate predecessor.
    [0, 1, 3, 2].map(|i| (i + round - 1) % BATCH.len())
}

fn inputs(words: usize, steps: u32, round: usize) -> [Vec<u32>; JOBS] {
    std::array::from_fn(|i| {
        let serial = (round * JOBS + i) as u32;
        let seed = serial.wrapping_mul(0x85eb_ca6b) ^ (steps << 24) ^ words as u32;
        input(words, seed)
    })
}

#[derive(Default)]
struct Measurements {
    ns: [u64; REPEATS],
    submissions: u64,
}

impl Measurements {
    fn summary(&self) -> (u64, u64) {
        let mut sorted = self.ns;
        sorted.sort_unstable();
        (sorted[REPEATS / 2], sorted[REPEATS - 1])
    }
}

fn measure(q: &mut Queue, target: &str, steps: u32) -> Result<()> {
    let words = q.words();
    let mut results: [Measurements; 4] = Default::default();
    let mut data = std::array::from_fn::<_, JOBS, _>(|_| vec![0; words]);
    for round in 0..=REPEATS {
        let original = inputs(words, steps, round);
        let mut expected = original.clone();
        for job in &mut expected {
            reference(job, steps);
        }
        for i in order(round) {
            let batch = BATCH[i];
            for (dst, src) in data.iter_mut().zip(&original) {
                dst.copy_from_slice(src);
            }
            let before = q.submissions();
            let start = Instant::now();
            if batch == 1 {
                for job in &mut data {
                    q.execute(job, steps)?;
                }
            } else {
                for chunk in data.chunks_mut(batch) {
                    q.execute_batch(chunk, steps)?;
                }
            }
            let elapsed = start.elapsed();
            let delta = q
                .submissions()
                .checked_sub(before)
                .ok_or("submission counter regressed")?;
            if delta != (JOBS / batch) as u64 {
                return Err(format!(
                    "words={words} steps={steps} batch={batch} round={round} unexpected submissions={delta}"
                ));
            }
            for (j, (got, wanted)) in data.iter().zip(&expected).enumerate() {
                validate(got, wanted).map_err(|e| {
                    format!("words={words} steps={steps} batch={batch} round={round} job={j}: {e}")
                })?;
            }
            if round > 0 {
                if elapsed.is_zero() {
                    return Err("zero-duration sample".into());
                }
                results[i].ns[round - 1] = elapsed
                    .as_nanos()
                    .try_into()
                    .map_err(|_| "duration overflow")?;
                results[i].submissions = delta;
            }
        }
    }
    let baseline = results[0].summary().0 as f64;
    for (batch, result) in BATCH.into_iter().zip(results) {
        let (median, max) = result.summary();
        let samples = result.ns.map(|n| n.to_string()).join(",");
        let speedup = baseline / median as f64;
        let jobs_s = JOBS as f64 * 1e9 / median as f64;
        let updates = (JOBS * words * steps as usize) as f64 / median as f64;
        println!(
            "PASS throughput target={target} words={words} steps={steps} group={} jobs={JOBS} batch={batch} submissions={} warmup=1 repeats={REPEATS} verified_words={} median_ns={median} max_ns={max} speedup={speedup:.4} jobs_s={jobs_s:.1} Gupdates_s={updates:.4} samples_ns=[{samples}]",
            q.group(),
            result.submissions,
            words * JOBS * (REPEATS + 1)
        );
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [target] = args.as_slice() else {
        return Err("usage: throughput <PCI> | throughput --software".into());
    };
    let adapter = if target == "--software" {
        None
    } else {
        Some(Adapter::select(target, Some(Backend::Vulkan))?)
    };
    for words in [256, 32_768, 262_144] {
        let mut q = match &adapter {
            Some(a) => a.vulkan_queue(words)?,
            // SAFETY: exactly the built-in Vulkan 1.1 program. Every live
            // invocation uses its own word and a bounded identity table index.
            None => unsafe {
                Queue::software_with_spirv(words, include_bytes!("../src/vulkan/step.spv"))?
            },
        };
        let name = adapter.as_ref().map_or("software", Adapter::pci);
        for steps in [1, 16] {
            measure(&mut q, name, steps)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_width_occupies_each_slot_and_follows_each_other_width() {
        let mut positions = [[0; 4]; 4];
        let mut pairs = [[0; 4]; 4];
        for round in 1..=4 {
            let sequence = order(round);
            for (slot, i) in sequence.into_iter().enumerate() {
                positions[slot][i] += 1;
            }
            for [a, b] in sequence.array_windows() {
                pairs[*a][*b] += 1;
            }
        }
        assert_eq!(positions, [[1; 4]; 4]);
        for (i, row) in pairs.iter().enumerate() {
            for (j, n) in row.iter().enumerate() {
                assert_eq!(*n, i32::from(i != j));
            }
        }
    }

    #[test]
    fn every_job_and_repetition_has_a_distinct_input() {
        let mut seen = std::collections::HashSet::new();
        for round in 0..=REPEATS {
            for data in inputs(256, 16, round) {
                assert!(seen.insert(data[0]));
            }
        }
    }

    #[test]
    fn median_and_worst_preserve_round_order() {
        let m = Measurements {
            ns: [10, 8, 2, 3, 101, 8, 7, 4, 11],
            submissions: 1,
        };
        assert_eq!(m.summary(), (8, 101));
        assert_eq!(m.ns[4], 101);
    }
}
