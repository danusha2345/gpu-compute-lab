//! Compare three ways to admit a ready pair. Within a round the inputs,
//! worker thread, allocations, timers and correctness checks are identical.
use super::*;
use gpu_compute_lab::scheduler::admission::{Priority, ReadyQueue};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Task {
    Frame,
    Hash,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Policy {
    Concurrent,
    Fifo,
    Foreground,
}

impl Policy {
    fn name(self) -> &'static str {
        match self {
            Self::Concurrent => "concurrent",
            Self::Fifo => "fifo",
            Self::Foreground => "foreground",
        }
    }
}

#[derive(Default)]
struct Timings {
    frame: Vec<u64>,
    compute: Vec<u64>,
    pair: Vec<u64>,
}

impl Timings {
    fn add(&mut self, start: Instant, a: &Sample, b: &Sample, policy: Policy) -> Result<()> {
        let valid = match policy {
            Policy::Concurrent => true,
            Policy::Fifo => b.total.end <= a.total.start,
            Policy::Foreground => a.total.end <= b.total.start,
        };
        if !valid {
            return Err("incorrect submission order".into());
        }
        let frame = (a.total.end - start).as_nanos() as u64;
        let compute = (b.total.end - start).as_nanos() as u64;
        self.frame.push(frame);
        self.compute.push(compute);
        self.pair.push(frame.max(compute));
        Ok(())
    }

    fn print(&self, policy: Policy) {
        let total: u64 = self.pair.iter().sum();
        println!(
            "ADMISSION mode={} rounds={ROUNDS} frame_p95_ns={} sha_p95_ns={} pair_p95_ns={} wall_ns={total} nonces_per_s={:.2} frame_ns={} sha_ns={}",
            policy.name(),
            quantile(&self.frame, 95),
            quantile(&self.compute, 95),
            quantile(&self.pair, 95),
            (ROUNDS * NONCES) as f64 * 1e9 / total as f64,
            raw(&self.frame),
            raw(&self.compute)
        );
    }
}

pub(super) fn run(device: &str, mut image: Engine, mut sha: Engine) -> Result<()> {
    use Policy::*;
    let policies = [Concurrent, Fifo, Foreground];
    let mut data = policies.map(|_| Timings::default());
    let mut queue = ReadyQueue::new(2, 1)?;
    let mut intersections = 0;
    thread::scope(|scope| -> Result<()> {
        let (trigger, rx) = mpsc::sync_channel::<(u32, Vec<u8>)>(0);
        let (results, done) = mpsc::channel();
        let worker = thread::Builder::new()
            .spawn_scoped(scope, move || {
                while let Ok((base, mut output)) = rx.recv() {
                    let sample = sha.run(&base.to_le_bytes(), &mut output);
                    if results.send((sample, output)).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let mut pixels = vec![0; 4 * PIXELS];
        let mut digests = vec![0; 36 * NONCES];
        for i in 0..WARM + ROUNDS {
            let input = frame(i);
            let reference = blur(&input, WIDTH);
            let base = u32::try_from(i * NONCES).map_err(|_| "nonce overflow")?;
            let expected = hashes(base)?;
            // Reuse the balanced permutation of three cases, independently
            // of what each position means in the default experiment.
            for index in order(i).map(|m| m as usize) {
                let policy = policies[index];
                let mut hash = None;
                let mut app = None;
                let priority = if policy == Foreground {
                    Priority::Interactive
                } else {
                    Priority::Normal
                };
                let start = Instant::now();
                // Compute arrives first. Both requests are ready when we pop.
                queue
                    .push(Priority::Normal, Task::Hash)
                    .map_err(|_| "hash rejected")?;
                queue
                    .push(priority, Task::Frame)
                    .map_err(|_| "frame rejected")?;
                while let Some(task) = queue.pop() {
                    match task {
                        Task::Frame => app = Some(image.run(&input, &mut pixels)?),
                        Task::Hash => {
                            trigger
                                .send((base, std::mem::take(&mut digests)))
                                .map_err(|_| "worker exited")?;
                            if policy != Concurrent {
                                hash = Some(
                                    done.recv_timeout(Duration::from_secs(30))
                                        .map_err(|e| e.to_string())?,
                                );
                            }
                        }
                    }
                }
                let (result, bytes) = match hash {
                    Some(pair) => pair,
                    None => done
                        .recv_timeout(Duration::from_secs(30))
                        .map_err(|e| e.to_string())?,
                };
                let (a, b) = (app.ok_or("missing frame")?, result?);
                digests = bytes;
                if pixels != reference || digests != expected {
                    return Err(format!("incorrect {} result at round {i}", policy.name()));
                }
                if i >= WARM {
                    if policy == Concurrent && a.total.overlap(b.total) > 0 {
                        intersections += 1;
                    }
                    data[index].add(start, &a, &b, policy)?;
                }
            }
        }
        drop(trigger);
        worker.join().map_err(|_| "worker panicked")?;
        Ok(())
    })?;
    if intersections < ROUNDS / 2 {
        return Err("insufficient overlap in concurrent control".into());
    }
    for (series, policy) in data.iter().zip(policies) {
        if series.pair.len() != ROUNDS {
            return Err("missing sample".into());
        }
        series.print(policy);
    }
    println!(
        "PASS admission target={device} rounds={ROUNDS} overlap={intersections} nonces_per_round={NONCES} policies=3 verified=all"
    );
    Ok(())
}
