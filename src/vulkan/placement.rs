//! Paired end-to-end measurements of staged versus host-visible storage.
use super::{Pipeline, Queue, Result, pipeline::PlacementPair};
use crate::{input, reference, validate};
use std::time::Instant;

const PAIRS: usize = 9;
const JOBS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Staged,
    Shared,
}

#[derive(Debug)]
pub struct PlacementReport {
    pub selected: Placement,
    /// Nanoseconds per complete 16-job stream. Both arrays use the original
    /// pair order. All zeros only when the preflight skipped measurement.
    pub staged_ns: [u64; PAIRS],
    pub shared_ns: Option<[u64; PAIRS]>,
    pub reason: &'static str,
}

fn middle_sum(mut half: [u64; 4]) -> u128 {
    half.sort_unstable();
    u128::from(half[1]) + u128::from(half[2])
}

fn choose(staged_ns: [u64; PAIRS], shared: [u64; PAIRS]) -> PlacementReport {
    let wins = shared.iter().zip(&staged_ns).filter(|(a, b)| a < b).count();
    let halves = [0, 5].into_iter().all(|start| {
        let window = |t: &[u64; PAIRS]| middle_sum(std::array::from_fn(|i| t[start + i]));
        window(&shared) < window(&staged_ns)
    });
    let mut a = staged_ns;
    let mut b = shared;
    a.sort_unstable();
    b.sort_unstable();
    let (selected, reason) = if u128::from(b[4]) * 100 > u128::from(a[4]) * 95 {
        (Placement::Staged, "median_gain_below_5pct")
    } else if wins < 7 {
        (Placement::Staged, "fewer_than_7_pair_wins")
    } else if !halves {
        (Placement::Staged, "inconsistent_halves")
    } else if u128::from(b[8]) * 10 > u128::from(a[8]) * 11 {
        (Placement::Staged, "worst_case_above_110pct")
    } else {
        (Placement::Shared, "shared_stable")
    };
    PlacementReport {
        selected,
        staged_ns,
        shared_ns: Some(shared),
        reason,
    }
}

fn check_shape(words: usize, depth: usize, steps: u32) -> Result<()> {
    if !(1..=262_144).contains(&words) || !(1..=8).contains(&depth) || !(1..=16).contains(&steps) {
        return Err(
            "placement tuning requires 1..=262144 words, depth 1..=8 and 1..=16 steps".into(),
        );
    }
    Ok(())
}

fn measure(
    pipe: &mut Pipeline,
    jobs: &mut [Vec<u32>],
    steps: u32,
    expected: &[Vec<u32>],
) -> Result<u64> {
    let before = pipe.submissions();
    let start = Instant::now();
    pipe.execute_stream(jobs, steps, 1)?;
    let ns = start.elapsed().as_nanos();
    if pipe.submissions() - before != JOBS as u64 || pipe.outstanding() != 0 {
        return Err("incomplete Vulkan placement stream".into());
    }
    for (i, (got, want)) in jobs.iter().zip(expected).enumerate() {
        validate(got, want).map_err(|e| format!("Vulkan placement job {i}: {e}"))?;
    }
    if ns == 0 {
        return Err("Vulkan placement clock did not advance".into());
    }
    ns.try_into()
        .map_err(|_| "Vulkan placement elapsed time overflow".into())
}

impl Queue {
    /// Select memory placement for this queue's exact size, step count and
    /// depth, retaining the warmed winner. Each submission holds one job.
    /// **Resets the resident table to identity and leaves it there.**
    /// Only the built-in shader, 1..=262144 words, 1..=16 steps and depth
    /// 1..=8 are supported. Unsupported memory types skip both measurements.
    /// Other construction, execution and verification errors abort tuning.
    ///
    /// Both paths run a full warmup and nine paired 16-job streams with
    /// alternating order. The direct path needs a 5% median time reduction,
    /// seven strict pair wins, lower medians in both the first and last four
    /// pairs and a worst stream at most 10% slower than the staged maximum.
    pub fn tune_placement(
        mut self,
        depth: usize,
        steps: u32,
    ) -> Result<(Pipeline, PlacementReport)> {
        if !self.builtin || self.failed {
            return Err("placement tuning requires a live built-in Vulkan queue".into());
        }
        let words = self.words();
        check_shape(words, depth, steps)?;
        let e = self.engine.as_ref().ok_or("missing Vulkan engine")?;
        let supported = e.buffers.data[0].supports_shared(&e.ctx.memory);
        self.set_table(&std::array::from_fn(|i| i as u32))?;
        if !supported {
            return Ok((
                self.into_pipeline(depth, 1)?,
                PlacementReport {
                    selected: Placement::Staged,
                    staged_ns: [0; PAIRS],
                    shared_ns: None,
                    reason: "shared_memory_unavailable",
                },
            ));
        }

        let mut pair = PlacementPair::new(self, depth)?;
        let mut active = Placement::Staged;
        let mut staged = [0; PAIRS];
        let mut shared = [0; PAIRS];
        // Round zero warms all slots. The first timed pair starts staged.
        // Generate identical inputs for both modes and compute the complete
        // CPU oracle once per pair, outside both timed sections.
        for round in 0..=PAIRS {
            let mut jobs: Vec<_> = (0..JOBS)
                .map(|i| input(words, 0x4f41_0000 ^ (round * JOBS + i) as u32))
                .collect();
            let mut other = jobs.clone();
            let mut expected = jobs.clone();
            for data in &mut expected {
                reference(data, steps);
            }
            let mut order = [Placement::Staged, Placement::Shared];
            if round.is_multiple_of(2) {
                order.reverse();
            }
            for (mode, inputs) in order.into_iter().zip([&mut jobs, &mut other]) {
                if active != mode {
                    pair.switch()?;
                    active = mode;
                }
                let ns = measure(pair.active(), inputs, steps, &expected)
                    .map_err(|e| format!("{mode:?} placement round {round}: {e}"))?;
                if round != 0 {
                    match mode {
                        Placement::Staged => staged[round - 1] = ns,
                        Placement::Shared => shared[round - 1] = ns,
                    }
                }
            }
        }
        let report = choose(staged, shared);
        if active != report.selected {
            pair.switch()?;
        }
        let mut pipe = pair.finish();
        pipe.reset_wait_stats();
        Ok((pipe, report))
    }
}

#[cfg(test)]
mod tests;
