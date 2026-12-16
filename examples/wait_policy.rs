//! Compare fence wait policies on one Vulkan pipeline per geometry.
//! Wall times cover an entire 64-submission stream through its last readback.
//! CPU times count the calling thread only, including submission and transfers.
#[path = "support/thread_time.rs"]
mod thread_time;

use gpu_compute_lab::{
    driver::{Adapter, Backend},
    input, reference, validate,
    vulkan::{Pipeline, Queue, WaitPolicy, WaitStats},
};
use std::{cmp::Ordering, time::Instant};

type Result<T> = std::result::Result<T, String>;
const SUBMITS: usize = 64;
const POLICIES: [(&str, WaitPolicy); 3] = [
    ("blocking", WaitPolicy::Blocking),
    ("poll_once", WaitPolicy::PollOnce),
    ("adaptive", WaitPolicy::Adaptive),
];

fn order(round: usize) -> [usize; 3] {
    // Rotate first position and reverse the direction every three rounds.
    let order = if (round / 3).is_multiple_of(2) {
        [0, 1, 2]
    } else {
        [0, 2, 1]
    };
    order.map(|i| (i + round) % 3)
}

struct Stream {
    input: Vec<Vec<u32>>,
    expected: Vec<Vec<u32>>,
}

impl Stream {
    fn new(words: usize, steps: u32, sequence: usize) -> Self {
        let input: Vec<_> = (0..SUBMITS)
            .map(|i| {
                let id = (sequence * SUBMITS + i) as u32;
                input(
                    words,
                    id.wrapping_mul(0x85eb_ca6b) ^ words as u32 ^ (steps << 24),
                )
            })
            .collect();
        let mut expected = input.clone();
        for data in &mut expected {
            reference(data, steps);
        }
        Self { input, expected }
    }

    fn check(&self, data: &[Vec<u32>]) -> Result<()> {
        for (index, (got, wanted)) in data.iter().zip(&self.expected).enumerate() {
            validate(got, wanted).map_err(|e| format!("job {index}: {e}"))?;
        }
        Ok(())
    }
}

fn counts(p: &Pipeline, before: u64) -> Result<WaitStats> {
    let s = p.wait_stats();
    if p.outstanding() != 0
        || p.submissions().checked_sub(before) != Some(SUBMITS as u64)
        || s.waits != SUBMITS as u64
        || s.timeouts != 0
        || s.poll_hits > s.polls
        || s.poll_hits + s.blocking_calls != s.waits
        || (p.wait_policy() == WaitPolicy::Blocking && s.polls != 0)
        || (p.wait_policy() == WaitPolicy::PollOnce && s.polls != s.waits)
    {
        return Err(format!(
            "unexpected wait counters or unfinished work: {s:?}"
        ));
    }
    Ok(s)
}

#[derive(Default)]
struct Samples {
    wall: Vec<u128>,
    cpu: Vec<u128>,
    #[cfg(windows)]
    cycles: Vec<u128>,
    total: WaitStats,
}

impl Samples {
    fn measure(
        &mut self,
        p: &mut Pipeline,
        policy: WaitPolicy,
        steps: u32,
        warm: &Stream,
        timed: &Stream,
    ) -> Result<()> {
        let mut first = warm.input.clone();
        let mut second = timed.input.clone();
        // Selecting a policy clears adaptive history. Prime it each time
        // and reset only the counters between the two distinct streams.
        p.set_wait_policy(policy)?;
        p.reset_wait_stats();
        let before = p.submissions();
        p.execute_stream(&mut first, steps, 1)?;
        counts(p, before)?;
        p.reset_wait_stats();

        let before = p.submissions();
        #[cfg(windows)]
        let cycle_start = thread_time::cycles()?;
        let cpu_start = thread_time::now_ns()?;
        let start = Instant::now();
        p.execute_stream(&mut second, steps, 1)?;
        let elapsed = start.elapsed().as_nanos();
        let cpu = thread_time::now_ns()?
            .checked_sub(cpu_start)
            .ok_or("thread clock regressed")?;
        #[cfg(windows)]
        let cycles = thread_time::cycles()?
            .checked_sub(cycle_start)
            .ok_or("thread cycle counter regressed")?;
        let s = counts(p, before)?;
        warm.check(&first).map_err(|e| format!("warm-up {e}"))?;
        timed.check(&second)?;
        self.wall.push(elapsed);
        // Retain zero readings. Do not convert them into a speedup or
        // clamp CPU to elapsed wall time when scheduler ticks are coarse.
        self.cpu.push(cpu);
        #[cfg(windows)]
        self.cycles.push(u128::from(cycles));
        self.total.waits += s.waits;
        self.total.polls += s.polls;
        self.total.poll_hits += s.poll_hits;
        self.total.blocking_calls += s.blocking_calls;
        self.total.timeouts += s.timeouts;
        Ok(())
    }

    fn cpu_status(&self) -> &'static str {
        if self.cpu.iter().all(|&x| x == 0) {
            "below_resolution"
        } else if cfg!(windows)
            || self.cpu.contains(&0)
            || self.cpu.iter().zip(&self.wall).any(|(c, w)| c > w)
        {
            "coarse"
        } else {
            "nonzero"
        }
    }

    #[cfg(windows)]
    fn cycle_report(&self) -> String {
        let sum: u128 = self.cycles.iter().sum();
        let mean = sum as f64 / (self.cycles.len() * SUBMITS) as f64;
        format!(
            "cycles_total={sum} cycles_per_submit={mean:.2} cycles_samples=[{}]",
            csv(&self.cycles)
        )
    }

    #[cfg(not(windows))]
    fn cycle_report(&self) -> String {
        "cycles_total=NA cycles_per_submit=NA cycles_samples=NA".into()
    }
}

fn summary(ns: &[u128]) -> Result<(u128, u128)> {
    if ns.len() < 9 || ns.contains(&0) {
        return Err("incomplete or zero-duration wall samples".into());
    }
    let mut sorted = ns.to_vec();
    sorted.sort_unstable();
    // Nearest-rank p95 is the maximum with nine samples. --long uses 63.
    let p95 = (95 * sorted.len()).div_ceil(100) - 1;
    Ok((sorted[sorted.len() / 2], sorted[p95]))
}

fn csv(ns: &[u128]) -> String {
    ns.iter().map(u128::to_string).collect::<Vec<_>>().join(",")
}

fn compare(q: Queue, target: &str, steps: u32, depth: usize, repeats: usize) -> Result<()> {
    let words = q.words();
    let group = q.group();
    let mut p = q.into_pipeline(depth, 1)?;
    let mut samples: [Samples; 3] = Default::default();
    for round in 0..repeats {
        let warm = Stream::new(words, steps, 2 * round);
        let timed = Stream::new(words, steps, 2 * round + 1);
        for i in order(round) {
            let (name, policy) = POLICIES[i];
            samples[i]
                .measure(&mut p, policy, steps, &warm, &timed)
                .map_err(|e| format!("policy={name} round={round}: {e}"))?;
        }
    }
    let stats = samples
        .iter()
        .map(|s| summary(&s.wall))
        .collect::<Result<Vec<_>>>()?;
    let baseline = stats[0].0;
    for (i, s) in samples.iter().enumerate() {
        let (median, p95) = stats[i];
        let outcome = match median.cmp(&baseline) {
            _ if i == 0 => "baseline",
            Ordering::Less => "faster",
            Ordering::Equal => "equal",
            Ordering::Greater => "slower",
        };
        let wins = s
            .wall
            .iter()
            .zip(&samples[0].wall)
            .filter(|(a, b)| a < b)
            .count();
        let losses = s
            .wall
            .iter()
            .zip(&samples[0].wall)
            .filter(|(a, b)| a > b)
            .count();
        let cpu_ns: u128 = s.cpu.iter().sum();
        let cpu_zero = s.cpu.iter().filter(|&&v| v == 0).count();
        let WaitStats {
            waits,
            polls,
            poll_hits,
            blocking_calls,
            timeouts,
        } = s.total;
        println!(
            "PASS wait_policy target={target} words={words} steps={steps} group={group} depth={depth} policy={} batch=1 submissions={SUBMITS} warmup_per_repeat={SUBMITS} repeats={repeats} verified_words={} median_ns={median} p95_ns={p95} cpu_ns={cpu_ns} cpu_mean_ns={} cpu_zero_samples={cpu_zero} cpu_status={} cpu_clock={} waits={waits} polls={polls} poll_hits={poll_hits} blocking_calls={blocking_calls} timeouts={timeouts} speedup={:.4} outcome={outcome} paired_wins={wins} paired_losses={losses} samples_ns=[{}] cpu_samples_ns=[{}] {}",
            POLICIES[i].0,
            words * SUBMITS * 2 * repeats,
            cpu_ns / repeats as u128,
            s.cpu_status(),
            thread_time::CLOCK,
            baseline as f64 / median as f64,
            csv(&s.wall),
            csv(&s.cpu),
            s.cycle_report()
        );
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (target, repeats) = match args.as_slice() {
        [target] => (target, 9),
        [target, flag] | [flag, target] if flag == "--long" => (target, 63),
        _ => return Err("usage: wait_policy <PCI> | --software [--long]".into()),
    };
    let adapter = if target == "--software" {
        None
    } else {
        Some(Adapter::select(target, Some(Backend::Vulkan))?)
    };
    let name = adapter.as_ref().map_or("software", Adapter::pci);
    for words in [256, 32_768] {
        for steps in [1, 16] {
            for depth in [1, 4] {
                let q = match &adapter {
                    Some(a) => a.vulkan_queue(words)?,
                    None => Queue::software(words)?,
                };
                compare(q, name, steps, depth, repeats)
                    .map_err(|e| format!("words={words} steps={steps} depth={depth}: {e}"))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn cycles_per_submit_excludes_warmup() {
        let s = Samples {
            cycles: vec![128, 256],
            ..Default::default()
        };
        assert_eq!(
            s.cycle_report(),
            "cycles_total=384 cycles_per_submit=3.00 cycles_samples=[128,256]"
        );
    }

    #[test]
    fn policies_have_equal_coverage_and_warmup_uses_different_data() {
        for repeats in [9, 63] {
            let mut count = [[0; 3]; 3];
            for round in 0..repeats {
                for (position, i) in order(round).into_iter().enumerate() {
                    count[position][i] += 1;
                }
            }
            assert_eq!(count, [[repeats / 3; 3]; 3]);
        }
        let a = Stream::new(256, 1, 0);
        let b = Stream::new(256, 1, 1);
        assert!(a.check(&b.expected).is_err());
    }

    #[test]
    fn nearest_rank_and_cpu_resolution() {
        assert_eq!(summary(&[8, 4, 6, 7, 5, 2, 3, 1, 9]).unwrap(), (5, 9));
        assert_eq!(summary(&(1..=63).collect::<Vec<_>>()).unwrap(), (32, 60));
        assert!(summary(&[5; 8]).is_err());
        assert!(summary(&[0; 9]).is_err());
        let mut s = Samples {
            wall: vec![100; 9],
            cpu: vec![0; 9],
            ..Default::default()
        };
        assert_eq!(s.cpu_status(), "below_resolution");
        s.cpu[1] = 900;
        assert_eq!(s.cpu_status(), "coarse");
    }
}
