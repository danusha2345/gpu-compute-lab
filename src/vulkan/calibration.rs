//! End-to-end stream calibration for the built-in step shader.
use super::{BATCH_BYTES, Queue, Result};
use crate::{input, reference, validate};
use std::{
    ops::Range,
    time::{Duration, Instant},
};

const JOBS: usize = 32;
const ROUNDS: usize = 5;
const BASELINE: StreamPlan = StreamPlan { batch: 1, depth: 0 };
const MAX_UPDATES: usize = 262_144;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamPlan {
    /// Independent jobs per queue submission.
    pub batch: usize,
    /// Zero for synchronous execute_batch, otherwise the pipeline depth.
    pub depth: usize,
}

impl StreamPlan {
    /// Jobs per wave, including every in-flight submission.
    pub fn capacity(self) -> usize {
        self.batch * self.depth.max(1)
    }
}

#[derive(Debug)]
pub struct StreamTrial {
    pub plan: StreamPlan,
    /// Median wall time for 32 jobs across five measured rounds.
    pub median: Duration,
    /// Longest single wave observed in the measured rounds, excluding warmup.
    pub peak_wave: Duration,
}

#[derive(Debug)]
pub struct StreamProfile {
    /// Recommended settings. The returned Queue is still synchronous.
    pub plan: StreamPlan,
    pub trials: Vec<StreamTrial>,
    /// False means every measured plan exceeded the budget. In that case
    /// the recommendation is one synchronous job per submission.
    pub within_budget: bool,
}

fn choose(trials: Vec<StreamTrial>, budget: Duration) -> StreamProfile {
    let eligible = trials.iter().filter(|t| t.peak_wave <= budget);
    let winner = eligible.clone().map(|t| t.median).min().and_then(|best| {
        // Prefer a smaller wave and then less pipelining when the time
        // difference is at most 3% of the fastest eligible median.
        eligible
            .filter(|t| t.median.as_nanos() * 100 <= best.as_nanos() * 103)
            .min_by_key(|t| (t.plan.capacity(), t.plan.depth, t.peak_wave, t.median))
            .map(|t| t.plan)
    });
    StreamProfile {
        plan: winner.unwrap_or(BASELINE),
        within_budget: winner.is_some(),
        trials,
    }
}

fn candidates(
    words: usize,
    steps: u32,
    extra: usize,
    allocation_limit: usize,
) -> Result<Vec<StreamPlan>> {
    if !(1..=16).contains(&steps) || !(1..=MAX_UPDATES / steps as usize).contains(&words) {
        return Err(
            "stream calibration requires 1..=16 steps and at most 262144 word updates per job"
                .into(),
        );
    }
    let mut plans = Vec::new();
    // The queue owns six buffers and retains any staging buffers added
    // on the synchronous pass. Only one pipeline exists at a time.
    let mut resident = 6 + extra;
    for depth in [0, 2, 4] {
        for batch in [1, 2, 4, 8] {
            let plan = StreamPlan { batch, depth };
            let needed = if depth == 0 {
                resident.max(6 + batch.saturating_sub(2))
            } else {
                resident + depth * (2 + batch)
            };
            if needed > allocation_limit || words > BATCH_BYTES / size_of::<u32>() / plan.capacity()
            {
                continue;
            }
            if depth == 0 {
                resident = needed;
            }
            plans.push(plan);
        }
    }
    if plans.is_empty() {
        return Err("no stream plan fits the Vulkan allocation limit".into());
    }
    Ok(plans)
}

struct Samples {
    plan: StreamPlan,
    elapsed: [Duration; ROUNDS],
    peak: Duration,
}

impl Samples {
    fn new(plan: StreamPlan) -> Self {
        Self {
            plan,
            elapsed: [Duration::ZERO; ROUNDS],
            peak: Duration::ZERO,
        }
    }

    fn measure(
        &mut self,
        words: usize,
        steps: u32,
        rounds: Range<usize>,
        mut run: impl FnMut(&mut [Vec<u32>]) -> Result<()>,
    ) -> Result<()> {
        let capacity = self.plan.capacity();
        // The checked-in candidate set always divides 32 exactly. Warm
        // every slot, including first recording, before sampling a pass.
        debug_assert!(JOBS.is_multiple_of(capacity));
        let warm_id = ROUNDS + rounds.start;
        for round in std::iter::once(warm_id).chain(rounds) {
            let seed = |i: usize| 0x56cd_7231 ^ (round * JOBS + i) as u32;
            let mut jobs: Vec<_> = (0..JOBS).map(|i| input(words, seed(i))).collect();
            let mut longest = Duration::ZERO;
            let start = Instant::now();
            for wave in jobs.chunks_mut(capacity) {
                let tick = Instant::now();
                run(wave)?;
                longest = longest.max(tick.elapsed());
            }
            let total = start.elapsed();

            // Rebuild each independent input after stopping the clock.
            // Validate warmups too, including tail words and every slot.
            for (i, actual) in jobs.iter().enumerate() {
                let mut expected = input(words, seed(i));
                reference(&mut expected, steps);
                validate(actual, &expected)
                    .map_err(|e| format!("Vulkan {:?} round {round} job {i}: {e}", self.plan))?;
            }
            if round < ROUNDS {
                self.elapsed[round] = total;
                self.peak = self.peak.max(longest);
            }
        }
        Ok(())
    }

    fn pass(&mut self, mut queue: Queue, steps: u32, rounds: Range<usize>) -> Result<Queue> {
        let StreamPlan { batch, depth } = self.plan;
        let words = queue.words();
        let expected = ((rounds.len() + 1) * JOBS / batch) as u64;
        let before = queue.submissions();
        if depth == 0 {
            self.measure(words, steps, rounds, |wave| {
                queue.execute_batch(wave, steps)
            })?;
        } else {
            let mut pipeline = queue.into_pipeline(depth, batch)?;
            self.measure(words, steps, rounds, |wave| {
                pipeline.execute_stream(wave, steps, batch)
            })?;
            queue = pipeline.into_queue()?;
        }
        if queue.submissions() - before != expected {
            return Err("wrong Vulkan submission count during stream calibration".into());
        }
        Ok(queue)
    }

    fn finish(mut self) -> StreamTrial {
        self.elapsed.sort_unstable();
        StreamTrial {
            plan: self.plan,
            median: self.elapsed[ROUNDS / 2],
            peak_wave: self.peak,
        }
    }
}

impl Queue {
    /// Calibrate this device's built-in shader at the current workgroup width.
    /// **Resets the resident lookup table to the identity and leaves it there.**
    /// Only 1..=16 steps and up to 262144 word updates per job are accepted.
    ///
    /// Each candidate processes 32 jobs per round in waves of its capacity.
    /// Three measured rounds in forward candidate order and two in reverse
    /// each follow a full warmup pass. Wall times include transfers, actual
    /// queue execution and fence waits. Setup and CPU verification are untimed.
    /// The budget applies to observed wave peaks and is no latency guarantee.
    /// Any execution or verification failure aborts calibration without retry.
    pub fn calibrate_stream(
        mut self,
        steps: u32,
        budget: Duration,
    ) -> Result<(Queue, StreamProfile)> {
        if !self.builtin {
            return Err("stream calibration requires the built-in shader".into());
        }
        let engine = self.engine.as_ref().ok_or("missing Vulkan engine")?;
        let plans = candidates(
            self.words(),
            steps,
            engine.buffers.extra.len(),
            engine.ctx.limits.max_memory_allocation_count as usize,
        )?;
        self.set_table(&std::array::from_fn(|i| i as u32))?;
        let mut samples: Vec<_> = plans.into_iter().map(Samples::new).collect();
        for candidate in &mut samples {
            self = candidate.pass(self, steps, 0..3)?;
        }
        for candidate in samples.iter_mut().rev() {
            self = candidate.pass(self, steps, 3..ROUNDS)?;
        }
        let trials = samples.into_iter().map(Samples::finish).collect();
        Ok((self, choose(trials, budget)))
    }
}

#[cfg(test)]
mod tests;
