//! Calibrate each selected Vulkan queue, then compare the same persistent
//! pool with and without batching. Host time includes transfers and waits.
use gpu_compute_lab::{
    ComputeQueue, input, reference,
    scheduler::{self, Batch, Device, Job, Pool},
    validate,
    vulkan::Queue,
};
use std::{
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
const WORDS: usize = 8192;
const STEPS: u32 = 2;
const WIDTHS: [usize; 4] = [1, 2, 4, 8];
const PROBE: usize = 8;
const RUNS: usize = 5;
const MAX_CALL_NS: u64 = 1_000_000;
const JOBS: usize = 64;
const PAIRS: usize = 9;

fn median<const N: usize>(mut values: [u64; N]) -> u64 {
    values.sort_unstable();
    values[N / 2]
}

fn nanos(elapsed: Duration) -> Result<u64> {
    elapsed
        .as_nanos()
        .try_into()
        .map_err(|_| "duration overflow".into())
}

fn inputs(round: usize, count: usize) -> Vec<Vec<u32>> {
    (0..count)
        .map(|i| {
            let id = (round * JOBS + i) as u32;
            input(WORDS, id.wrapping_mul(0x85eb_ca6b) ^ 0x738a_d160)
        })
        .collect()
}

fn expected(original: &[Vec<u32>]) -> Vec<Vec<u32>> {
    let mut out = original.to_vec();
    for job in &mut out {
        reference(job, STEPS);
    }
    out
}

struct Profile {
    // Median total for eight jobs and worst observed single API call.
    totals: [u64; 4],
    peaks: [u64; 4],
}

impl Profile {
    fn limit(&self) -> usize {
        // Require at least 5% less time than singles and no measured call
        // over 1 ms. Prefer the smallest width within 3% of the fastest.
        let eligible = |&i: &usize| {
            self.peaks[i] <= MAX_CALL_NS
                && u128::from(self.totals[i]) * 100 <= u128::from(self.totals[0]) * 95
        };
        let Some(best) = (1..WIDTHS.len())
            .filter(eligible)
            .map(|i| self.totals[i])
            .min()
        else {
            return 1;
        };
        (1..WIDTHS.len())
            .filter(eligible)
            .find(|&i| u128::from(self.totals[i]) * 100 <= u128::from(best) * 103)
            .map_or(1, |i| WIDTHS[i])
    }
}

fn calibrate(q: &mut Queue) -> Result<Profile> {
    let mut samples = [[0; RUNS]; 4];
    let mut peaks = [0; 4];
    for round in 0..=RUNS {
        let source = inputs(round, PROBE);
        let wanted = expected(&source);
        let order = if round == 0 {
            [3, 2, 1, 0] // warm the widest staging allocation first
        } else {
            [0, 1, 3, 2].map(|i| (i + round - 1) % 4)
        };
        for i in order {
            let width = WIDTHS[i];
            let mut data = source.clone();
            let before = q.submissions();
            let mut total = Duration::ZERO;
            let mut peak = Duration::ZERO;
            for chunk in data.chunks_mut(width) {
                let start = Instant::now();
                if width == 1 {
                    q.execute(&mut chunk[0], STEPS)?;
                } else {
                    q.execute_batch(chunk, STEPS)?;
                }
                let elapsed = start.elapsed();
                peak = peak.max(elapsed);
                total += elapsed;
            }
            if total.is_zero()
                || q.submissions().checked_sub(before) != Some((PROBE / width) as u64)
            {
                return Err(format!(
                    "invalid calibration timing or submissions for batch {width}"
                ));
            }
            for (j, (got, want)) in data.iter().zip(&wanted).enumerate() {
                validate(got, want)
                    .map_err(|e| format!("probe {round}, batch {width}, job {j}: {e}"))?;
            }
            if round > 0 {
                samples[i][round - 1] = nanos(total)?;
                peaks[i] = peaks[i].max(nanos(peak)?);
            }
        }
    }
    Ok(Profile {
        totals: samples.map(median),
        peaks,
    })
}

fn build(specs: &[String]) -> Result<(Pool, Vec<Profile>)> {
    let adapters = scheduler::select(specs)?;
    let devices = adapters
        .iter()
        .map(|a| Device {
            node: "local".into(),
            pci: a.pci().to_owned(),
            backend: a.backend(),
        })
        .collect();
    let (tx, rx) = mpsc::channel();
    // Isolate each startup probe from other adapters' compilation and I/O.
    // The queues live on their owner threads throughout both comparisons.
    let gate = Mutex::new(());
    let pool = Pool::build(devices, WORDS, move |i| {
        let _guard = gate.lock().map_err(|_| "calibration lock poisoned")?;
        let mut q = adapters[i].vulkan_queue(WORDS)?;
        tx.send((i, calibrate(&mut q)?))
            .map_err(|_| "calibration receiver gone")?;
        Ok(Box::new(q))
    })?;
    let mut reports: Vec<_> = rx.try_iter().collect();
    reports.sort_by_key(|(i, _)| *i);
    if !reports.iter().map(|(i, _)| *i).eq(0..pool.devices().len()) {
        return Err("missing or duplicate worker profile".into());
    }
    Ok((
        pool,
        reports.into_iter().map(|(_, profile)| profile).collect(),
    ))
}

#[derive(Default, Clone)]
struct Worker {
    jobs: usize,
    calls: usize,
    peak_ns: u64,
}

struct Stats {
    times: [u64; PAIRS],
    workers: Vec<Worker>,
}

impl Stats {
    fn check(
        &mut self,
        round: usize,
        batch: Batch,
        limits: &[usize],
        wanted: &[Vec<u32>],
    ) -> Result<()> {
        if batch.jobs.len() != JOBS || batch.elapsed.is_zero() {
            return Err("invalid pool result length or duration".into());
        }
        let mut counts = vec![0usize; limits.len()];
        let mut widest = vec![0; limits.len()];
        for (index, job) in batch.jobs.iter().enumerate() {
            let worker = job.worker;
            *counts.get_mut(worker).ok_or("unknown pool worker")? += 1;
            let first = job.call_start;
            if first > index
                || batch.jobs[first].worker != worker
                || batch.jobs[first].call_start != first
            {
                return Err(format!("invalid call origin for job {index}"));
            }
            widest[worker] = widest[worker].max(index + 1 - first);
            validate(&job.data, &wanted[index]).map_err(|e| {
                format!("round {round}, worker {worker}, original job {index}: {e}")
            })?;
            if round > 0 {
                let ns = nanos(job.finished.duration_since(job.started))?;
                self.workers[worker].peak_ns = self.workers[worker].peak_ns.max(ns);
            }
        }
        let mut total_calls = 0;
        for (i, jobs) in counts.into_iter().enumerate() {
            let calls = batch.worker_calls(i);
            // The first wave has 64 uniform jobs, enough for 8 workers at
            // width 8. Check that every requested limit was actually used.
            if jobs == 0
                || widest[i] != limits[i]
                || !(jobs.div_ceil(limits[i])..=jobs).contains(&calls)
            {
                return Err(format!(
                    "worker {i}: {calls} calls for {jobs} jobs, widest {} at limit {}",
                    widest[i], limits[i]
                ));
            }
            total_calls += calls;
            if round > 0 {
                self.workers[i].calls += calls;
                self.workers[i].jobs += jobs;
            }
        }
        if total_calls != batch.host_calls() {
            return Err("inconsistent pool call count".into());
        }
        if round > 0 {
            self.times[round - 1] = nanos(batch.elapsed)?;
        }
        Ok(())
    }
}

fn compare(pool: &mut Pool, tuned: &[usize]) -> Result<[Stats; 2]> {
    let singles = vec![1; pool.devices().len()];
    let limits = [singles.as_slice(), tuned];
    let mut stats = std::array::from_fn(|_| Stats {
        times: [0; PAIRS],
        workers: vec![Worker::default(); singles.len()],
    });
    for round in 0..=PAIRS {
        let source = inputs(round + RUNS + 1, JOBS);
        let wanted = expected(&source);
        for mode in [round % 2, 1 - round % 2] {
            pool.set_batch_limits(limits[mode])?;
            let jobs = source
                .iter()
                .cloned()
                .map(|data| Job { data, steps: STEPS })
                .collect();
            // Batch.elapsed spans scheduler dispatch through final completion.
            let batch = pool.execute(jobs)?;
            stats[mode].check(round, batch, limits[mode], &wanted)?;
        }
    }
    Ok(stats)
}

fn csv(values: &[impl ToString]) -> String {
    values
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn main() -> Result<()> {
    let specs: Vec<_> = std::env::args()
        .skip(1)
        .map(|pci| format!("vulkan@{pci}"))
        .collect();
    if !(1..=8).contains(&specs.len()) {
        return Err("usage: pool_batch <PCI> [<PCI> ...] (1..=8)".into());
    }
    let (mut pool, profiles) = build(&specs)?;
    let limits: Vec<_> = profiles.iter().map(Profile::limit).collect();
    for (i, p) in profiles.iter().enumerate() {
        let selected = limits[i].ilog2() as usize;
        println!(
            "calibrate pci={} jobs={PROBE} repeats={RUNS} batches={} median_ns={} max_call_ns={} cap_ns={MAX_CALL_NS} limit={} probe_speedup={:.4}",
            pool.devices()[i].pci,
            csv(&WIDTHS),
            csv(&p.totals),
            csv(&p.peaks),
            limits[i],
            p.totals[0] as f64 / p.totals[selected] as f64
        );
    }
    let [single, tuned] = compare(&mut pool, &limits)?;
    for (i, device) in pool.devices().iter().enumerate() {
        let (a, b) = (&single.workers[i], &tuned.workers[i]);
        println!(
            "worker pci={} limit={} single_jobs={} tuned_jobs={} single_calls={} tuned_calls={} single_max_call_ns={} tuned_max_call_ns={}",
            device.pci, limits[i], a.jobs, b.jobs, a.calls, b.calls, a.peak_ns, b.peak_ns
        );
    }
    let a = median(single.times);
    let b = median(tuned.times);
    println!(
        "PASS pool_batch devices={} words={WORDS} steps={STEPS} jobs={JOBS} warmup=1 repeats={PAIRS} limits={} changed={} single_median_ns={a} tuned_median_ns={b} speedup={:.4} time_saved_pct={:+.2} verified_words={} single_samples_ns={} tuned_samples_ns={}",
        limits.len(),
        csv(&limits),
        limits.iter().any(|&n| n > 1),
        a as f64 / b as f64,
        (1.0 - b as f64 / a as f64) * 100.,
        WORDS * JOBS * 2 * (PAIRS + 1),
        csv(&single.times),
        csv(&tuned.times)
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpu_compute_lab::driver::Backend;

    #[test]
    fn limit_requires_gain_and_respects_worst_call() {
        let mut p = Profile {
            totals: [1000, 951, 960, 970],
            peaks: [MAX_CALL_NS; 4],
        };
        assert_eq!(p.limit(), 1);
        p.totals = [1000, 950, 920, 800];
        assert_eq!(p.limit(), 8);
        p.peaks[3] += 1;
        assert_eq!(p.limit(), 4);
        p.totals[1] = 947; // less than 3% slower than width 4
        assert_eq!(p.limit(), 2);
        p.totals[1] = 950;
        p.peaks[2] += 1;
        assert_eq!(p.limit(), 2);
        p.peaks[1] += 1;
        assert_eq!(p.limit(), 1);
    }

    struct Cpu(bool);

    impl ComputeQueue for Cpu {
        fn supports_batch(&self) -> bool {
            true
        }

        fn execute(&mut self, data: &mut [u32], steps: u32) -> Result<()> {
            reference(data, steps);
            Ok(())
        }

        fn execute_batch(&mut self, jobs: &mut [Vec<u32>], steps: u32) -> Result<()> {
            for job in jobs.iter_mut() {
                self.execute(job, steps)?;
            }
            if self.0 {
                jobs.reverse();
            }
            Ok(())
        }
    }

    fn mock(reverse: bool) -> Pool {
        let devices = (1..=2)
            .map(|i| Device {
                node: "mock".into(),
                pci: format!("0000:{i:02x}:00.0"),
                backend: Backend::Vulkan,
            })
            .collect();
        Pool::build(devices, WORDS, move |_| Ok(Box::new(Cpu(reverse)))).unwrap()
    }

    #[test]
    fn every_worker_runs_in_both_modes_on_the_same_pool() {
        let [single, tuned] = compare(&mut mock(false), &[2, 8]).unwrap();
        for stats in [&single, &tuned] {
            assert_eq!(
                stats.workers.iter().map(|w| w.jobs).sum::<usize>(),
                PAIRS * JOBS
            );
            for w in &stats.workers {
                assert!(w.calls >= PAIRS);
            }
        }
        assert!(single.workers.iter().all(|w| w.jobs == w.calls));
        assert!(tuned.workers.iter().all(|w| w.jobs > w.calls));
    }

    #[test]
    fn rejects_reordered_outputs_even_when_every_job_is_present() {
        let result = compare(&mut mock(true), &[2, 8]);
        assert!(result.err().unwrap().contains("original job"));
    }
}
