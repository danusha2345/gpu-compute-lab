//! Correctness test of the built-in step workload across explicit backends.
//! Also run the same binary shader through the application's SPIR-V path on
//! the selected Vulkan devices. No automatic fallback or implicit devices.
use gpu_compute_lab::{
    driver::Backend,
    input, reference,
    scheduler::{self, Job, JobEpoch, Pool},
    validate,
    vulkan::StreamPlan,
};
use std::time::Duration;

type Result<T> = std::result::Result<T, String>;
const WORDS: usize = 8192;
const MIN_JOBS: usize = 129;

fn jobs(count: usize, round: usize, steps: u32) -> Vec<Job> {
    (0..count)
        .map(|i| Job {
            data: input(WORDS, ((round * count + i) as u32).wrapping_mul(0x9e3779b9)),
            steps,
        })
        .collect()
}

fn check(pool: &mut Pool, name: &str, adaptive: bool) -> Result<()> {
    let count = MIN_JOBS.max(pool.devices().len());
    let stale = JobEpoch::default();
    stale.cancel();
    if pool.execute_current(jobs(count, 0, 2), &stale)?.is_some() {
        return Err("published stale results".into());
    }
    let mut verified = 0;
    for (round, steps) in [2, 3, 2, 1, 2].into_iter().enumerate() {
        let epoch = JobEpoch::default();
        let batch = pool
            .execute_current(jobs(count, round + 1, steps), &epoch)?
            .ok_or("unexpected cancellation")?;
        let mut counts = vec![0; pool.devices().len()];
        if batch.jobs.len() != count || adaptive && steps != 2 && batch.host_calls() != count {
            return Err("incomplete results or uncalibrated workload grouped".into());
        }
        for (actual, mut job) in batch.jobs.iter().zip(jobs(count, round + 1, steps)) {
            reference(&mut job.data, steps);
            validate(&actual.data, &job.data)?;
            verified += job.data.len();
            counts[actual.worker] += 1;
        }
        if counts.contains(&0) {
            return Err("idle selected worker".into());
        }
        println!(
            "mode={name} round={round} steps={steps} jobs={counts:?} calls={} peak_host_calls={} limits={:?} elapsed_ns={}",
            batch.host_calls(),
            batch.peak_host_calls(),
            pool.wave_limits(),
            batch.elapsed.as_nanos()
        );
    }
    println!(
        "PASS mode={name} devices={} verified_words={verified} stale_returned=false",
        pool.devices().len()
    );
    Ok(())
}

fn main() -> Result<()> {
    let specs: Vec<_> = std::env::args().skip(1).collect();
    if specs.is_empty()
        || specs
            .iter()
            .any(|s| !matches!(s.split_once('@'), Some(("cuda" | "vulkan" | "opencl", _))))
    {
        return Err("usage: mixed_pool <vulkan@PCI|cuda@PCI|opencl@PCI> [...]".into());
    }
    let adapters = scheduler::select(&specs)?;
    let (mut pool, profiles) = Pool::adaptive(adapters, WORDS, 2, Duration::from_millis(1))?;
    for (worker, (device, report)) in pool.devices().iter().zip(profiles).enumerate() {
        if report.is_some() != (device.backend == Backend::Vulkan)
            || report.is_none() && pool.wave_limits()[worker] != 1
        {
            return Err("unexpected calibration or width".into());
        }
        println!(
            "worker={worker} api={} pci={} plan={:?}",
            device.backend.name(),
            device.pci,
            report.map(|p| p.plan)
        );
    }
    check(&mut pool, "adaptive", true)?;
    drop(pool);
    // Validate the full ordered selection again before deriving the subset.
    // GCL_REQUIRE_POOL identifies the whole job, including non-Vulkan devices.
    let selected: Vec<_> = scheduler::select(&specs)?
        .into_iter()
        .filter(|a| a.backend() == Backend::Vulkan)
        .collect();
    if !selected.is_empty() {
        let plans = vec![StreamPlan { batch: 4, depth: 2 }; selected.len()];
        // SAFETY: the checked-in shader obeys the documented storage and
        // specialization ABI. Only its own output word is written.
        let mut custom = unsafe {
            Pool::with_spirv_streams(
                selected,
                WORDS,
                include_bytes!("../src/vulkan/step.spv"),
                plans,
            )?
        };
        check(&mut custom, "explicit_spirv", false)?;
    }
    Ok(())
}
