//! Repeatable two-batch check shared by the local CLI and the SSH example.
use super::{Device, Job, Pool, Result};
use crate::{input, reference, validate};
use std::time::Duration;

pub const WORDS: usize = 65_537;

pub struct Worker {
    pub device: Device,
    pub jobs: usize,
    pub host_time: Duration,
}

pub struct Report {
    pub workers: Vec<Worker>,
    pub peak_host_calls: usize,
    pub checksum: u64,
}

impl Report {
    pub fn print(&self, name: &str) {
        for (i, worker) in self.workers.iter().enumerate() {
            let d = &worker.device;
            println!(
                "worker={i} node={} pci={} backend={} jobs={} host_call_us={}",
                d.node,
                d.pci,
                d.backend.name(),
                worker.jobs,
                worker.host_time.as_micros()
            );
        }
        let count: usize = self.workers.iter().map(|w| w.jobs).sum();
        println!(
            "PASS {name} devices={} batches=2 jobs={count} checked_words={} peak_host_calls={} checksum={:016x}",
            self.workers.len(),
            count * WORDS,
            self.peak_host_calls,
            self.checksum
        );
    }
}

/// Exercise the built-in kernel. Own the pool so any verification failure
/// closes all contexts and transports before the caller regains control.
pub fn verify(mut pool: Pool) -> Result<Report> {
    let n = pool.devices().len();
    let count = n.max(8);
    let mut counts = vec![0; n];
    let mut times = vec![Duration::ZERO; n];
    let mut peak = 0;
    let mut checksum = 0u64;
    let steps = |i: usize| [1, 3, 7, 17][i % 4];
    for wave in 0..2 {
        let seed = |i: usize| 0x7139_1f55 ^ ((wave * count + i) as u32).wrapping_mul(0x9e37_79b9);
        let jobs = (0..count)
            .map(|i| Job {
                data: input(WORDS, seed(i)),
                steps: steps(i),
            })
            .collect();
        let result = pool.execute(jobs)?;
        peak = peak.max(result.peak_host_calls());
        for (i, record) in result.jobs.iter().enumerate() {
            let mut expected = input(WORDS, seed(i));
            reference(&mut expected, steps(i));
            validate(&record.data, &expected)
                .map_err(|e| format!("batch {wave} job {i} GPU {}: {e}", record.worker))?;
            counts[record.worker] += 1;
            times[record.worker] += record.finished.duration_since(record.started);
            for &word in &record.data {
                checksum = checksum.rotate_left(7) ^ u64::from(word);
            }
        }
    }
    if counts.iter().any(|&c| c < 2) || counts.iter().sum::<usize>() != count * 2 {
        return Err("incomplete GPU coverage".into());
    }
    if count == 8 && checksum != 0xd6c2_3da6_c2cb_a774 {
        return Err(format!(
            "unexpected check workload checksum {checksum:016x}"
        ));
    }
    let workers = pool
        .devices()
        .iter()
        .enumerate()
        .map(|(i, d)| Worker {
            device: d.clone(),
            jobs: counts[i],
            host_time: times[i],
        })
        .collect();
    Ok(Report {
        workers,
        peak_host_calls: peak,
        checksum,
    })
}
