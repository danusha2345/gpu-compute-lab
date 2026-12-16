//! Application-assigned SHA-256d streams with one controlled pause.
//! No per-window rendezvous, automatic stealing, failover or rate estimates.
#[allow(dead_code)]
#[path = "support/mining.rs"]
mod mining;
#[path = "support/independent.rs"]
mod worker;
use gpu_compute_lab::{
    driver::{Adapter, Backend},
    scheduler::validate_pool_binding,
    validate,
};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
const PACK: usize = 4;
const PAUSE_AFTER: usize = 2;
const REQUIRED: usize = 2;
const TIMEOUT: Duration = Duration::from_secs(90);

// Reserve disjoint nonce stripes in a header. Move to a new header when
// the 32-bit nonce space is exhausted, independent of the adapter count.
const STRIPE: usize = 16 * mining::COUNT;
const PER_HEADER: usize = (1usize << 32) / STRIPE;

#[derive(Clone, Copy)]
struct Assignment {
    id: usize,
    family: usize,
    first: u32,
    windows: usize,
}

impl Assignment {
    fn new(id: usize) -> Self {
        Self {
            id,
            family: id / PER_HEADER,
            first: ((id % PER_HEADER) * STRIPE) as u32,
            windows: 8 + id % 5,
        }
    }
    fn header(&self) -> [u8; 76] {
        let mut h = mining::template();
        h[..8].copy_from_slice(&(self.family as u64).to_le_bytes());
        h
    }
    fn base(&self, index: usize) -> Result<u32> {
        if index >= self.windows || index >= STRIPE / mining::COUNT {
            return Err("window outside application range".into());
        }
        let base = self
            .first
            .checked_add((index * mining::COUNT) as u32)
            .ok_or("nonce wrap")?;
        base.checked_add((mining::COUNT - 1) as u32)
            .ok_or("nonce wrap")?;
        Ok(base)
    }
}

enum Event {
    Window {
        index: usize,
        base: u32,
        issued: Instant,
        bits: Vec<u32>,
    },
    Paused(u64),
    Finished(Result<()>),
}

struct Progress {
    work: Assignment,
    name: String,
    expected: Vec<Vec<u32>>,
    verified: usize,
    during: usize,
    hits: u64,
    done: bool,
}

impl Progress {
    fn new(work: Assignment, name: String) -> Result<Self> {
        let mut expected = Vec::new();
        for i in 0..work.windows {
            let cpu = mining::prefixes(&work.header(), work.base(i)?, mining::COUNT)?;
            expected.push(mining::masks(&cpu, 32));
        }
        Ok(Self {
            work,
            name,
            expected,
            verified: 0,
            during: 0,
            hits: 0,
            done: false,
        })
    }

    fn verify(&mut self, index: usize, base: u32, bits: &[u32]) -> Result<()> {
        if self.done || index != self.verified || base != self.work.base(index)? {
            return Err(format!(
                "{} unexpected window {index} at {base:#x}",
                self.name
            ));
        }
        validate(bits, &self.expected[index])
            .map_err(|e| format!("{} window {index}: {e}", self.name))?;
        self.verified += 1;
        self.hits += bits.iter().map(|w| u64::from(w.count_ones())).sum::<u64>();
        Ok(())
    }
}

fn control(
    progress: &mut [Progress],
    gates: Vec<mpsc::Sender<()>>,
    events: mpsc::Receiver<(usize, Event)>,
) -> Result<()> {
    let n = progress.len();
    let mut waiting_for = n - 1;
    let mut paused = None;
    let mut released = None;
    let mut finished = 0;
    while finished < n {
        let (id, event) = events
            .recv_timeout(TIMEOUT)
            .map_err(|e| format!("worker events: {e}"))?;
        let state = progress.get_mut(id).ok_or("unknown worker")?;
        if state.done {
            return Err("notification after worker exit".into());
        }
        match event {
            Event::Paused(submitted) => {
                if id != 0
                    || paused.is_some()
                    || state.verified != PAUSE_AFTER
                    || submitted != PAUSE_AFTER as u64
                {
                    return Err("incorrect pause boundary".into());
                }
                // The application has already verified the initial results.
                // Only now allow the peers to submit their first tickets.
                paused = Some(Instant::now());
                for gate in &gates[1..] {
                    gate.send(()).map_err(|_| "peer unavailable at start")?;
                }
            }
            Event::Window {
                index,
                base,
                issued,
                bits,
            } => {
                if id == 0 {
                    if index >= PAUSE_AFTER && issued < released.ok_or("premature resume")? {
                        return Err("paused worker submitted too early".into());
                    }
                } else if issued < paused.ok_or("premature peer submission")? {
                    return Err("peer submitted before the pause".into());
                }
                state.verify(index, base, &bits)?;
                if id != 0 && released.is_none() {
                    state.during += 1;
                    if state.during == REQUIRED {
                        waiting_for -= 1;
                    }
                }
            }
            Event::Finished(result) => {
                result.map_err(|e| format!("{}: {e}", state.name))?;
                if state.verified != state.work.windows || state.hits == 0 {
                    return Err("incomplete independent results".into());
                }
                state.done = true;
                finished += 1;
            }
        }
        if paused.is_some() && released.is_none() && waiting_for == 0 {
            released = Some(Instant::now());
            gates[0]
                .send(())
                .map_err(|_| "paused worker unavailable at resume")?;
        }
    }
    if released.is_none() || progress[1..].iter().any(|p| p.during < REQUIRED) {
        return Err("missing independent progress proof".into());
    }
    Ok(())
}

fn run(n: usize, adapters: Vec<Adapter>) -> Result<()> {
    if n == 0 || n.checked_mul(STRIPE).is_none() || (!adapters.is_empty() && n != adapters.len()) {
        return Err("invalid worker count or workload overflow".into());
    }
    let mut progress = Vec::new();
    progress.try_reserve_exact(n).map_err(|e| e.to_string())?;
    for id in 0..n {
        let name = adapters
            .get(id)
            .map_or_else(|| format!("software-{id}"), |a| a.pci().to_owned());
        progress.push(Progress::new(Assignment::new(id), name)?);
    }
    let mut adapters = adapters.into_iter();
    let mut threads = Vec::new();
    let mut gates = Vec::new();
    let (output, events) = mpsc::channel();
    for state in &progress {
        let work = state.work;
        let adapter = adapters.next();
        let send = output.clone();
        let (gate, wait) = mpsc::channel();
        gates.push(gate);
        let handle = thread::Builder::new()
            .name(format!("independent-{}", work.id))
            .spawn(move || {
                let result = worker::run(work, adapter, wait, &send);
                let _ = send.send((work.id, Event::Finished(result)));
            })
            .map_err(|e| e.to_string())?;
        threads.push(handle);
    }
    drop(output);
    control(&mut progress, gates, events)?;
    for handle in threads {
        handle.join().map_err(|_| "independent worker panicked")?;
    }
    let mut total = 0;
    let mut hits = 0;
    let mut during = 0;
    for state in &progress {
        let w = state.work;
        total += state.verified;
        during += state.during;
        hits += state.hits;
        println!(
            "WORKER independent id={} target={} header={} first={:#010x} windows={} verified={} during_pause={} hits={}",
            w.id,
            state.name,
            w.family,
            w.first,
            w.windows,
            state.verified,
            state.during,
            state.hits
        );
    }
    println!(
        "PASS independent workers={n} paused_worker=0 pause_after={PAUSE_AFTER} resumed_verified={} peers={} verified_during_pause={during} pack={PACK} depth=2 nonces_per_window={} submissions={total} published={total} useful_nonces={} hits={hits} reassigned=0 missing=0 duplicate=0",
        progress[0].verified - PAUSE_AFTER,
        n - 1,
        mining::COUNT,
        total * mining::COUNT,
    );
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [mode, count] if mode == "--software-pool" => run(
            count
                .parse()
                .map_err(|_| "expected positive worker count")?,
            Vec::new(),
        ),
        [mode, pci @ ..] if mode == "--pool" => {
            validate_pool_binding(pci)?;
            let adapters = pci
                .iter()
                .map(|addr| Adapter::select(addr, Some(Backend::Vulkan)))
                .collect::<Result<Vec<_>>>()?;
            run(pci.len(), adapters)
        }
        _ => Err("usage: independent --pool PCI... | --software-pool N".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(id: usize) -> Progress {
        let mut work = Assignment::new(id);
        work.windows = 3;
        Progress {
            work,
            name: format!("mock-{id}"),
            expected: vec![vec![1], vec![2], vec![3]],
            verified: 0,
            during: 0,
            hits: 0,
            done: false,
        }
    }

    #[test]
    fn disjoint_stripes_roll_to_a_distinct_header() {
        let mut seen = std::collections::HashSet::new();
        for id in 0..=PER_HEADER {
            let work = Assignment::new(id);
            for i in 0..work.windows {
                let base = work.base(i).unwrap();
                assert_eq!(base as usize % mining::COUNT, 0);
                assert!(seen.insert((work.header(), base)));
            }
            assert!(work.base(work.windows).is_err());
        }
        assert_eq!(Assignment::new(0).first, Assignment::new(PER_HEADER).first);
        assert_ne!(
            Assignment::new(0).header(),
            Assignment::new(PER_HEADER).header()
        );
        assert!(run(0, Vec::new()).is_err());
        assert!(run(usize::MAX, Vec::new()).is_err());
    }

    #[test]
    fn reject_corruption_gaps_duplicates_and_foreign_windows() {
        let mut p = fixture(0);
        assert!(p.verify(0, 0, &[99]).is_err());
        assert!(p.verify(1, p.work.base(1).unwrap(), &[2]).is_err());
        assert!(p.verify(0, fixture(1).work.first, &[1]).is_err());
        assert_eq!(p.verified, 0);
        p.verify(0, 0, &[1]).unwrap();
        assert!(p.verify(0, 0, &[1]).is_err());
        assert_eq!(p.verified, 1);
    }

    #[test]
    fn fastest_peer_can_finish_while_another_has_not_started() {
        let mut progress = [fixture(0), fixture(1), fixture(2)];
        let (send, events) = mpsc::channel();
        let (gates, starts): (Vec<_>, Vec<_>) = (0..3).map(|_| mpsc::channel()).unzip();
        let feed = thread::spawn(move || {
            let emit = |id: usize, index: usize| {
                send.send((
                    id,
                    Event::Window {
                        index,
                        base: fixture(id).work.base(index).unwrap(),
                        issued: Instant::now(),
                        bits: vec![(index + 1) as u32],
                    },
                ))
                .unwrap();
            };
            let wait = |id: usize| starts[id].recv_timeout(Duration::from_secs(2)).unwrap();
            emit(0, 0);
            emit(0, 1);
            send.send((0, Event::Paused(2))).unwrap();
            wait(1);
            for i in 0..3 {
                emit(1, i);
            }
            send.send((1, Event::Finished(Ok(())))).unwrap();
            wait(2);
            emit(2, 0);
            assert!(starts[0].try_recv().is_err());
            emit(2, 1);
            wait(0);
            emit(0, 2);
            emit(2, 2);
            for id in [0, 2] {
                send.send((id, Event::Finished(Ok(())))).unwrap();
            }
        });
        control(&mut progress, gates, events).unwrap();
        feed.join().unwrap();
        assert_eq!(progress.map(|p| p.during), [0, 3, 2]);
    }

    #[test]
    fn disconnected_control_path_is_an_error() {
        let (send, events) = mpsc::channel();
        let (gate, _start) = mpsc::channel();
        drop(send);
        assert!(control(&mut [fixture(0)], vec![gate], events).is_err());
    }
}
