//! A device keeps one queue on its owning thread. The coordinator bounds
//! how many equally shaped jobs can enter a single worker call.
use super::{
    Adapter, Backend, ComputeQueue, Device, Duration, JobEpoch, Payload, Pool, Result, devices,
    mpsc,
};
use crate::vulkan::{Pipeline, Queue, StreamPlan, StreamProfile, WaitPolicy};

pub(super) enum WorkerQueue {
    Direct(Box<dyn ComputeQueue>),
    Stream { pipe: Box<Pipeline>, batch: usize },
}

impl WorkerQueue {
    fn from_plan(queue: Queue, plan: StreamPlan) -> Result<Self> {
        if plan.depth == 0 {
            return Ok(Self::Direct(Box::new(queue)));
        }
        Ok(Self::Stream {
            pipe: Box::new(queue.into_pipeline(plan.depth, plan.batch)?),
            batch: plan.batch,
        })
    }

    pub(super) fn supports_batch(&self) -> bool {
        match self {
            Self::Direct(q) => q.supports_batch(),
            Self::Stream { .. } => true,
        }
    }

    pub(super) fn wait_policy(&self) -> Option<WaitPolicy> {
        match self {
            Self::Direct(_) => None,
            Self::Stream { pipe, .. } => Some(pipe.wait_policy()),
        }
    }

    pub(super) fn run(
        &mut self,
        data: &mut Payload,
        steps: u32,
        epoch: Option<&JobEpoch>,
        wait_policy: Option<WaitPolicy>,
    ) -> Result<bool> {
        match self {
            Self::Direct(q) => {
                match data {
                    Payload::One(job) => q.execute(job, steps)?,
                    Payload::Many(jobs) => q.execute_batch(jobs, steps)?,
                }
                Ok(true)
            }
            Self::Stream { pipe, batch } => {
                let policy = wait_policy.ok_or("missing stream wait policy")?;
                if pipe.wait_policy() != policy {
                    pipe.set_wait_policy(policy)?;
                }
                pipe.stream(data.jobs(), steps, *batch, || {
                    epoch.is_none_or(JobEpoch::is_current)
                })
            }
        }
    }
}

/// Hysteresis prevents one slow call from permanently shrinking the pool.
/// Only full waves count towards recovery. A short tail is not a valid
/// measurement of the cost of processing a full wave.
#[derive(Clone)]
pub(super) struct Feedback {
    ceiling: usize,
    budget: Duration,
    slow: u8,
    fast: u8,
}

impl Feedback {
    fn new(ceiling: usize, budget: Duration) -> Self {
        Self {
            ceiling,
            budget,
            slow: 0,
            fast: 0,
        }
    }

    pub(super) fn observe(&mut self, limit: &mut usize, count: usize, elapsed: Duration) {
        if count != *limit {
            return;
        }
        if elapsed > self.budget {
            self.fast = 0;
            self.slow += 1;
            if self.slow == 2 {
                *limit = (*limit / 2).max(1);
                self.slow = 0;
            }
        } else {
            self.slow = 0;
            if *limit < self.ceiling && elapsed <= self.budget / 2 {
                self.fast += 1;
                if self.fast == 16 {
                    *limit = (*limit * 2).min(self.ceiling);
                    self.fast = 0;
                }
            } else {
                self.fast = 0;
            }
        }
    }
}

fn check_plan(words: usize, plan: StreamPlan) -> Result<()> {
    if !(1..=8).contains(&plan.batch)
        || plan.depth > 8
        || !(1..=(64 << 20) / 4 / plan.capacity()).contains(&words)
    {
        return Err("invalid stream plan or combined payload above 64 MiB".into());
    }
    Ok(())
}

impl Pool {
    /// Selected policy for the next wave. None identifies a direct worker
    /// without a Vulkan pipeline, including a synchronous Vulkan plan.
    pub fn wait_policies(&self) -> &[Option<WaitPolicy>] {
        &self.wait_policies
    }

    /// Change one streaming worker independently between calls. Workers
    /// only receive this selection with their next assigned work.
    pub fn set_worker_wait_policy(&mut self, worker: usize, policy: WaitPolicy) -> Result<()> {
        if self.tx.is_empty() {
            return Err("GPU pool closed".into());
        }
        let current = self
            .wait_policies
            .get_mut(worker)
            .ok_or("invalid GPU worker")?
            .as_mut()
            .ok_or("worker has no Vulkan pipeline")?;
        *current = policy;
        Ok(())
    }

    /// Current maximum jobs per host call in device order. Each streaming
    /// call can contain multiple submissions. Poll between execute calls.
    pub fn wave_limits(&self) -> &[usize] {
        &self.limits
    }

    /// Measure a separate plan on each selected Vulkan device. Returns the
    /// startup measurements in adapter order. Feedback only modifies the
    /// live limits. The budget is a tuning target, not a timeout guarantee.
    /// Calibration accepts 1..=16 steps and up to 262144 word updates per job.
    pub fn adaptive_vulkan(
        adapters: Vec<Adapter>,
        words: usize,
        steps: u32,
        budget: Duration,
    ) -> Result<(Self, Vec<StreamProfile>)> {
        if adapters.iter().any(|a| a.backend() != Backend::Vulkan) {
            return Err("adaptive_vulkan requires Vulkan adapters".into());
        }
        let (pool, reports) = Self::adaptive(adapters, words, steps, budget)?;
        let profiles = reports
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or("missing Vulkan stream profile")?;
        Ok((pool, profiles))
    }

    /// Mixed built-in workload. Vulkan workers calibrate their own queues.
    /// Explicit CUDA and OpenCL workers retain single-job calls and return
    /// None in their report slot. A different step count always runs one
    /// job at a time so it cannot distort the measured plan.
    /// If any worker uses Vulkan the calibration limits of
    /// [Queue::calibrate_stream] apply to the pool's initial workload.
    pub fn adaptive(
        adapters: Vec<Adapter>,
        words: usize,
        steps: u32,
        budget: Duration,
    ) -> Result<(Self, Vec<Option<StreamProfile>>)> {
        Self::measure_workers(devices(&adapters), words, steps, budget, move |i| {
            if adapters[i].backend() == Backend::Vulkan {
                let (queue, profile) = adapters[i]
                    .vulkan_queue(words)?
                    .calibrate_stream(steps, budget)?;
                Ok((WorkerQueue::from_plan(queue, profile.plan)?, Some(profile)))
            } else {
                Ok((WorkerQueue::Direct(adapters[i].queue(words)?), None))
            }
        })
    }

    fn measure_workers<F>(
        devices: Vec<Device>,
        words: usize,
        steps: u32,
        budget: Duration,
        create: F,
    ) -> Result<(Self, Vec<Option<StreamProfile>>)>
    where
        F: Fn(usize) -> Result<(WorkerQueue, Option<StreamProfile>)> + Send + Sync + 'static,
    {
        if !(1..=4096).contains(&steps) || budget.is_zero() {
            return Err("adaptive pool needs 1..=4096 steps and a positive time budget".into());
        }
        let (tx, rx) = mpsc::channel();
        let mut pool = Self::build_workers(devices, words, move |i| {
            let (worker, report) = create(i)?;
            tx.send((i, report))
                .map_err(|_| "profile receiver closed")?;
            Ok(worker)
        })?;
        let mut results: Vec<_> = rx.try_iter().collect();
        results.sort_by_key(|(i, _)| *i);
        if results.len() != pool.devices.len() {
            return Err("incomplete device calibration".into());
        }
        for (i, report) in &results {
            if let Some(profile) = report {
                check_plan(words, profile.plan)?;
                let ceiling = profile.plan.capacity();
                pool.feedback[*i] = Some(Feedback::new(ceiling, budget));
                pool.limits[*i] = ceiling;
            }
        }
        pool.profile_steps = Some(steps);
        pool.managed = true;
        Ok((
            pool,
            results.into_iter().map(|(_, profile)| profile).collect(),
        ))
    }

    /// Run a trusted application kernel with explicit per-adapter plans.
    /// A depth of zero requests one synchronous batch. No built-in
    /// reference data is ever dispatched to the application kernel.
    ///
    /// # Safety
    /// The SPIR-V must satisfy Adapter::vulkan_with_spirv on every device.
    pub unsafe fn with_spirv_streams(
        adapters: Vec<Adapter>,
        words: usize,
        spirv: &[u8],
        plans: Vec<StreamPlan>,
    ) -> Result<Self> {
        if plans.len() != adapters.len() || adapters.iter().any(|a| a.backend() != Backend::Vulkan)
        {
            return Err("expected one stream plan per Vulkan adapter".into());
        }
        for plan in &plans {
            check_plan(words, *plan)?;
        }
        let limits = plans.iter().map(|p| p.capacity()).collect();
        let bytes = spirv.to_vec();
        let mut pool = Self::build_workers(devices(&adapters), words, move |i| {
            // SAFETY: the caller certifies this specific kernel for all
            // selected adapters and the storage lives through compilation.
            let queue = unsafe { adapters[i].vulkan_with_spirv(words, &bytes)? };
            WorkerQueue::from_plan(queue, plans[i])
        })?;
        pool.managed = true;
        pool.limits = limits;
        Ok(pool)
    }
}

#[cfg(test)]
mod tests;
