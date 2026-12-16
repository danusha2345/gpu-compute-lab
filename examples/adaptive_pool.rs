//! Compare one-job and batched submissions on the same blocking pool
//! against independently calibrated Vulkan streams on the same PCI list.
use gpu_compute_lab::{
    driver::{Adapter, Backend},
    input, reference,
    scheduler::{Batch, Job, JobEpoch, Pool},
    validate,
    vulkan::{StreamPlan, StreamProfile, WaitPolicy},
};
use std::{
    cmp::Ordering,
    sync::Barrier,
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
const WORDS: usize = 8192;
const STEPS: u32 = 2;
const JOBS: usize = 128;
const RUNS: usize = 9;
const MODES: [&str; 3] = ["single", "batch", "adaptive"];
const USAGE: &str =
    "usage: adaptive_pool [--budget-us=1000] <PCI> [<PCI> ...] | adaptive_pool --switch <PCI>";

fn parse(args: impl Iterator<Item = String>) -> Result<(Vec<String>, Duration)> {
    let mut addresses = Vec::new();
    let mut budget = None;
    for arg in args {
        if let Some(value) = arg.strip_prefix("--budget-us=") {
            let us = value.parse::<u64>().map_err(|_| USAGE)?;
            if us == 0 || budget.replace(us).is_some() {
                return Err(USAGE.into());
            }
        } else if arg.starts_with('-') || arg.contains('@') {
            return Err(USAGE.into());
        } else {
            addresses.push(arg);
        }
    }
    if addresses.is_empty() || addresses.len() > JOBS {
        return Err(USAGE.into());
    }
    Ok((addresses, Duration::from_micros(budget.unwrap_or(1000))))
}

fn csv(values: &[impl ToString]) -> String {
    values
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

// Use the actual fastest eligible synchronous trial, breaking ties toward
// smaller batches. Fall back to single jobs if even those missed budget.
fn sync_limit(profile: &StreamProfile, budget: Duration) -> Option<usize> {
    profile
        .trials
        .iter()
        .filter(|t| {
            t.plan.depth == 0
                && (1..=8).contains(&t.plan.batch)
                && !t.median.is_zero()
                && t.peak_wave <= budget
        })
        .min_by_key(|t| (t.median, t.plan.batch))
        .map(|t| t.plan.batch)
}

fn workload(round: usize, count: usize) -> (Vec<Vec<u32>>, Vec<Vec<u32>>) {
    let src: Vec<_> = (0..count)
        .map(|i| {
            let seed = ((round * JOBS + i) as u32).wrapping_mul(0x85eb_ca6b) ^ 0x24b5_7941;
            input(WORDS, seed)
        })
        .collect();
    let mut expected = src.clone();
    for words in &mut expected {
        reference(words, STEPS);
    }
    (src, expected)
}

fn jobs(src: &[Vec<u32>]) -> Vec<Job> {
    src.iter()
        .cloned()
        .map(|data| Job { data, steps: STEPS })
        .collect()
}

fn verify(batch: &Batch, expected: &[Vec<u32>]) -> Result<()> {
    if batch.jobs.len() != expected.len() {
        return Err("wrong completion count".into());
    }
    for (i, (got, wanted)) in batch.jobs.iter().zip(expected).enumerate() {
        validate(&got.data, wanted)
            .map_err(|e| format!("worker {} original job {i}: {e}", got.worker))?;
    }
    Ok(())
}

#[derive(Default)]
struct Stats {
    ns: [u128; RUNS],
    jobs: Vec<usize>,
    calls: Vec<usize>,
    peak: usize,
    before: Vec<usize>,
    warm: Vec<usize>,
    after: Vec<usize>,
}

impl Stats {
    fn median(&self) -> u128 {
        let mut sorted = self.ns;
        sorted.sort_unstable();
        sorted[RUNS / 2]
    }

    fn sample(
        &mut self,
        pool: &mut Pool,
        round: usize,
        data: Vec<Job>,
        expected: &[Vec<u32>],
    ) -> Result<()> {
        let n = pool.devices().len();
        if round == 0 {
            self.jobs = vec![0; n];
            self.calls = vec![0; n];
            self.before = pool.wave_limits().to_vec();
        }
        let start = Instant::now();
        let batch = pool.execute(data)?;
        let ns = start.elapsed().as_nanos();
        // All preparation, CPU comparison and reporting are outside the timer.
        verify(&batch, expected)?;
        let mut counts = vec![0; n];
        for job in &batch.jobs {
            *counts.get_mut(job.worker).ok_or("invalid worker index")? += 1;
        }
        let calls: Vec<_> = (0..n).map(|i| batch.worker_calls(i)).collect();
        if ns == 0
            || counts.contains(&0)
            || calls.contains(&0)
            || calls.iter().sum::<usize>() != batch.host_calls()
        {
            return Err("invalid timing, missing device or inconsistent call count".into());
        }
        if round == 0 {
            self.warm = pool.wave_limits().to_vec();
        } else {
            self.ns[round - 1] = ns;
            for i in 0..n {
                self.jobs[i] += counts[i];
                self.calls[i] += calls[i];
            }
            self.peak = self.peak.max(batch.peak_host_calls());
            self.after = pool.wave_limits().to_vec();
        }
        Ok(())
    }
}

fn compare(base: &mut Pool, adaptive: &mut Pool, widths: &[usize]) -> Result<[Stats; 3]> {
    let single = vec![1; widths.len()];
    let mut stats: [Stats; 3] = Default::default();
    for round in 0..=RUNS {
        let (source, expected) = workload(round, JOBS);
        // Every mode occupies each position exactly three times after warm-up.
        for i in (0..3).map(|slot| (slot + round) % 3) {
            let pool = if i == 2 {
                &mut *adaptive
            } else {
                base.set_batch_limits(if i == 0 { &single } else { widths })?;
                &mut *base
            };
            stats[i]
                .sample(pool, round, jobs(&source), &expected)
                .map_err(|e| format!("mode={} round={round}: {e}", MODES[i]))?;
        }
    }
    if stats[0].calls.iter().sum::<usize>() != RUNS * JOBS
        || stats[1].before != widths
        || stats[1].after != widths
    {
        return Err("blocking pool did not apply requested limits".into());
    }
    Ok(stats)
}

fn cancellation(pool: &mut Pool) -> Result<()> {
    let stale = JobEpoch::default();
    stale.cancel();
    let (src, expected) = workload(RUNS + 1, 1);
    if pool.execute_current(jobs(&src), &stale)?.is_some() {
        return Err("pre-cancelled result returned".into());
    }
    let recovered = pool
        .execute_current(jobs(&src), &JobEpoch::default())?
        .ok_or("fresh job lost after pre-cancel")?;
    verify(&recovered, &expected)?;

    // Include the dispatcher, drain, cancellation thread join, fresh call
    // and verification of the first new result. Classify host timing races
    // rather than attributing every request to a live GPU dispatch.
    const ATTEMPTS: usize = 21;
    let mut timed = Vec::with_capacity(ATTEMPTS);
    for trial in 0..ATTEMPTS {
        if let Some(ns) = switch_once(pool, trial, "blocking")? {
            timed.push(ns);
        }
    }
    timed.sort_unstable();
    if timed.is_empty() {
        println!(
            "switch attempts={ATTEMPTS} cancelled_during_host=0 published_old=0 no_timed_samples=true"
        );
    } else {
        println!(
            "switch attempts={ATTEMPTS} cancelled_during_host={} published_old=0 verified_p50_ns={} verified_p95_ns={} verified_max_ns={}",
            timed.len(),
            timed[(timed.len() - 1) / 2],
            timed[(95 * timed.len()).div_ceil(100) - 1],
            timed.last().unwrap()
        );
    }
    Ok(())
}

fn switch_once(pool: &mut Pool, trial: usize, policy: &str) -> Result<Option<u128>> {
    // Try to revoke inside a host call. There is no public signal for
    // physical GPU start. Scheduler timing can also let the request finish.
    let (src, wanted) = workload(RUNS + 2 + 2 * trial, JOBS);
    let old_jobs = jobs(&src);
    let (fresh, next_expected) = workload(RUNS + 3 + 2 * trial, 1);
    let next_jobs = jobs(&fresh);
    let old = JobEpoch::default();
    let next = JobEpoch::default();
    let gate = Barrier::new(2);
    let (began, returned, result, requested, revoked) = thread::scope(|s| -> Result<_> {
        let cancel = s.spawn(|| {
            gate.wait();
            thread::sleep(Duration::from_micros(100));
            let requested = Instant::now();
            old.cancel();
            (requested, Instant::now())
        });
        gate.wait();
        let began = Instant::now();
        let result = pool.execute_current(old_jobs, &old)?;
        let returned = Instant::now();
        let (requested, revoked) = cancel.join().map_err(|_| "cancellation thread failed")?;
        Ok((began, returned, result, requested, revoked))
    })?;
    let fresh = pool
        .execute_current(next_jobs, &next)?
        .ok_or("next job cancelled")?;
    verify(&fresh, &next_expected)?;
    let completed = Instant::now();
    if let Some(batch) = &result {
        verify(batch, &wanted)?;
    }
    if old.publish_if_current(|| ()).is_some() {
        return Err("revoked epoch still publishable".into());
    }
    let status = if requested >= returned {
        "completed_before_cancel"
    } else if revoked <= began {
        "cancelled_before_call"
    } else if result.is_none() && requested >= began && revoked <= returned {
        "cancelled_during_host_call"
    } else {
        "race"
    };
    println!(
        "cancel trial={trial} policy={policy} recovered=true status={status} gpu_inflight=unknown returned_old={} published_old=false old_call_ns={} cancel_request_to_next_ns={} cancel_return_to_next_ns={}",
        result.is_some(),
        returned.duration_since(began).as_nanos(),
        completed.duration_since(requested).as_nanos(),
        completed.duration_since(revoked).as_nanos()
    );
    Ok((status == "cancelled_during_host_call")
        .then_some(completed.duration_since(requested).as_nanos()))
}

fn outcome(a: u128, b: u128) -> &'static str {
    match a.cmp(&b) {
        Ordering::Less => "faster",
        Ordering::Equal => "equal",
        Ordering::Greater => "slower",
    }
}

fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--switch") {
        let args: Vec<_> = std::env::args().skip(2).collect();
        let [pci] = args.as_slice() else {
            return Err(USAGE.into());
        };
        return compare_switches(pci);
    }
    let (pci, budget) = parse(std::env::args().skip(1))?;
    let adapters = || {
        pci.iter()
            .map(|addr| Adapter::select(addr, Some(Backend::Vulkan)))
            .collect::<Result<Vec<_>>>()
    };
    let selected = adapters()?;
    let setup = Instant::now();
    let (mut adaptive, profiles) = Pool::adaptive_vulkan(selected, WORDS, STEPS, budget)?;
    println!("adaptive_setup_ns={}", setup.elapsed().as_nanos());
    let mut base = Pool::new(adapters()?, WORDS)?;
    if profiles.len() != pci.len()
        || !base
            .devices()
            .iter()
            .map(|d| &d.pci)
            .eq(adaptive.devices().iter().map(|d| &d.pci))
    {
        return Err("device order differs between pools or profile missing".into());
    }
    let mut widths = Vec::new();
    for (worker, (device, profile)) in adaptive.devices().iter().zip(&profiles).enumerate() {
        let pci = &device.pci;
        let sync = sync_limit(profile, budget);
        widths.push(sync.unwrap_or(1));
        println!(
            "profile worker={worker} pci={pci} batch={} depth={} within_budget={} sync_batch={} sync_within_budget={}",
            profile.plan.batch,
            profile.plan.depth,
            profile.within_budget,
            sync.unwrap_or(1),
            sync.is_some()
        );
        for t in &profile.trials {
            println!(
                "trial pci={pci} batch={} depth={} median_ns={} peak_wave_ns={} within_budget={}",
                t.plan.batch,
                t.plan.depth,
                t.median.as_nanos(),
                t.peak_wave.as_nanos(),
                t.peak_wave <= budget
            );
        }
    }
    let stats = compare(&mut base, &mut adaptive, &widths)?;
    let single = stats[0].median();
    let batch = stats[1].median();
    let tuned = stats[2].median();
    for (mode, s) in MODES.iter().zip(&stats) {
        let median = s.median();
        println!(
            "mode={mode} median_ns={median} max_ns={} speedup_vs_single={:.4} jobs_s={:.1} host_calls={} peak_host_calls={} jobs_by_device={} calls_by_device={} limits_before={} limits_warm={} limits_after={} samples_ns={}",
            s.ns.iter().max().unwrap(),
            single as f64 / median as f64,
            JOBS as f64 * 1e9 / median as f64,
            s.calls.iter().sum::<usize>(),
            s.peak,
            csv(&s.jobs),
            csv(&s.calls),
            csv(&s.before),
            csv(&s.warm),
            csv(&s.after),
            csv(&s.ns)
        );
    }
    cancellation(&mut adaptive)?;
    println!(
        "PASS adaptive_pool devices={} words={WORDS} steps={STEPS} jobs={JOBS} budget_us={} warmup=1 repeats={RUNS} verified_words={} vs_single={} speedup_vs_single={:.4} vs_batch={} speedup_vs_batch={:.4}",
        pci.len(),
        budget.as_micros(),
        WORDS * JOBS * (RUNS + 1) * 3,
        outcome(tuned, single),
        single as f64 / tuned as f64,
        outcome(tuned, batch),
        batch as f64 / tuned as f64
    );
    Ok(())
}

/// Hold the shader, queue, plan and worker fixed across policies. The
/// normal adaptive mode may choose different plans between invocations.
fn compare_switches(pci: &str) -> Result<()> {
    const N: usize = 21;
    let modes = [
        ("blocking", WaitPolicy::Blocking),
        ("poll_once", WaitPolicy::PollOnce),
        ("adaptive", WaitPolicy::Adaptive),
    ];
    let selected = Adapter::select(pci, Some(Backend::Vulkan))?;
    let plan = StreamPlan { batch: 8, depth: 4 };
    // SAFETY: same trusted in-bounds step kernel used for CPU verification.
    let mut pool = unsafe {
        Pool::with_spirv_streams(
            vec![selected],
            WORDS,
            include_bytes!("../src/vulkan/step.spv"),
            vec![plan],
        )?
    };
    let mut samples: [Vec<u128>; 3] = Default::default();
    for trial in 0..N {
        let (warm, expected) = workload(100 + trial, JOBS);
        for index in (0..3).map(|i| (i + trial) % 3) {
            let (label, policy) = modes[index];
            pool.set_worker_wait_policy(0, policy)?;
            verify(&pool.execute(jobs(&warm))?, &expected)?;
            if let Some(ns) = switch_once(&mut pool, trial, label)? {
                samples[index].push(ns);
            }
        }
    }
    for ((label, _), mut values) in modes.into_iter().zip(samples) {
        let count = values.len();
        if count == 0 {
            return Err(format!(
                "{label}: no observed cancellations during a host call"
            ));
        }
        values.sort_unstable();
        println!(
            "PASS switch_wait target={pci} policy={label} words={WORDS} steps={STEPS} batch=8 depth=4 attempts={N} eligible={count} published_old=0 verified_p50_ns={} verified_p95_ns={} max_ns={}",
            values[(count - 1) / 2],
            values[(95 * count).div_ceil(100) - 1],
            values[count - 1]
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpu_compute_lab::{
        ComputeQueue,
        scheduler::Device,
        vulkan::{StreamPlan, StreamTrial},
    };

    #[test]
    fn accepts_one_positive_budget_and_explicit_addresses() {
        let options = |s: &str| parse(s.split_whitespace().map(str::to_owned));
        let pci = "0000:01:00.0";
        assert_eq!(options(pci).unwrap().1.as_micros(), 1000);
        assert_eq!(
            options(&format!("{pci} --budget-us=75"))
                .unwrap()
                .1
                .as_micros(),
            75
        );
        for invalid in [
            "",
            "--budget-us=7",
            "--software",
            "cuda@0000:01:00.0",
            "pci --budget-us=0",
            "pci --budget-us=10 --budget-us=12",
        ] {
            assert!(options(invalid).is_err());
        }
    }

    #[test]
    fn synchronous_comparator_rejects_streams_and_over_budget_calls() {
        let trial = |batch, depth, median, peak| StreamTrial {
            plan: StreamPlan { batch, depth },
            median: Duration::from_micros(median),
            peak_wave: Duration::from_micros(peak),
        };
        let profile = StreamProfile {
            plan: StreamPlan { batch: 4, depth: 2 },
            within_budget: true,
            trials: vec![
                trial(4, 2, 200, 65),
                trial(8, 0, 210, 101),
                trial(4, 0, 400, 99),
                trial(2, 0, 400, 100),
                trial(1, 0, 440, 55),
            ],
        };
        assert_eq!(sync_limit(&profile, Duration::from_micros(100)), Some(2));
        assert_eq!(sync_limit(&profile, Duration::from_micros(99)), Some(4));
        assert_eq!(sync_limit(&profile, Duration::from_micros(54)), None);
    }

    struct Cpu;
    impl ComputeQueue for Cpu {
        fn supports_batch(&self) -> bool {
            true
        }
        fn execute(&mut self, words: &mut [u32], steps: u32) -> Result<()> {
            reference(words, steps);
            Ok(())
        }
        fn execute_batch(&mut self, jobs: &mut [Vec<u32>], steps: u32) -> Result<()> {
            for data in jobs {
                self.execute(data, steps)?;
            }
            Ok(())
        }
    }

    #[test]
    fn cancellation_and_recovery_are_valid_on_either_side_of_the_race() {
        let devices = (1..=2)
            .map(|i| Device {
                node: "mock".into(),
                pci: format!("0000:{i:02x}:00.0"),
                backend: Backend::Vulkan,
            })
            .collect();
        let mut pool = Pool::build(devices, WORDS, |_| Ok(Box::new(Cpu))).unwrap();
        pool.set_batch_limits(&[2, 4]).unwrap();
        cancellation(&mut pool).unwrap();
    }
}
