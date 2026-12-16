//! Fixed full-array SHA-256d input (A) on an asynchronous staged Pipeline.
//! This is a separate experiment from synchronous live_range. Each depth
//! replays identical inputs in an isolated trial. Never sum their rates.
#[allow(dead_code)]
#[path = "support/mining.rs"]
mod mining;
use gpu_compute_lab::{
    driver::{Adapter, Backend},
    scheduler::JobEpoch,
    vulkan::{Pipeline, Queue, Ticket},
};
use mining::{COUNT, job, masks, merge_masks, prefixes, template};
use std::{collections::VecDeque, time::Instant};

type Result<T> = std::result::Result<T, String>;
const PACK: usize = 4;
const GROUP: u32 = 128;
const DEPTHS: [usize; 3] = [1, 2, 4];
const ROUNDS: usize = 9;
const JOBS: usize = 8;
const WARM: usize = 4;
const SWITCHES: usize = 100;
const SHORT: usize = 8192;

fn ns(t: Instant) -> u64 {
    t.elapsed().as_nanos() as u64
}
fn raw(x: &[u64]) -> String {
    format!("{x:?}").replace(' ', "")
}
fn percentile<const N: usize>(mut x: [u64; N], pct: usize) -> u64 {
    x.sort_unstable();
    x[(N * pct).div_ceil(100) - 1]
}

fn open(adapter: Option<&Adapter>, count: usize) -> Result<Queue> {
    let n = count / PACK;
    let mut q = match adapter {
        Some(a) => mining::queue(a, n)?,
        // SAFETY: validated in-tree pow.spv with Vulkan 1.1 main, three
        // std430 buffers, specialization 0, push n and an i<n guard. The
        // single dispatch reads only src[i] and job, writes only dst[i].
        None => unsafe { Queue::software_with_spirv(n, include_bytes!("shaders/pow.spv"))? },
    };
    q.set_group(GROUP)?;
    q.set_table(&job(&template(), PACK, false))?;
    Ok(q)
}

struct Buffers {
    input: Vec<u32>,
    output: Vec<u32>,
    masks: Vec<u32>,
}

impl Buffers {
    fn new(count: usize) -> Self {
        Self {
            input: vec![0; count / PACK],
            output: vec![0; count / PACK],
            masks: vec![0; count / 32],
        }
    }
    fn issue(&mut self, p: &mut Pipeline, base: u32) -> Result<Ticket> {
        if u64::from(base) + (self.input.len() * PACK) as u64 > 1u64 << 32 {
            return Err("wrapped range".into());
        }
        for (i, x) in self.input.iter_mut().enumerate() {
            *x = base + (PACK * i) as u32;
        }
        // submit takes a synchronous snapshot in the slot's staging memory.
        p.submit(std::slice::from_ref(&self.input), 1)?
            .ok_or_else(|| "unexpected backpressure".into())
    }
    fn wait(&mut self, p: &mut Pipeline, t: Ticket) -> Result<()> {
        p.wait(t, std::slice::from_mut(&mut self.output))?;
        merge_masks(&self.output, PACK, &mut self.masks, |x| x)
    }
    fn check(&self, epoch: &JobEpoch, expected: &[u32]) -> Result<u64> {
        if self.masks != expected {
            return Err("CPU mask mismatch".into());
        }
        epoch
            .publish_if_current(|| self.masks.iter().map(|x| u64::from(x.count_ones())).sum())
            .ok_or_else(|| "stale mask publication".into())
    }
}

struct Trial {
    base: u32,
    expected: Vec<u32>,
}

fn inputs() -> Result<Vec<Trial>> {
    (0..ROUNDS * (WARM + JOBS))
        .map(|i| {
            let base = (i * COUNT) as u32;
            let expected = masks(&prefixes(&template(), base, COUNT)?, 32);
            Ok(Trial { base, expected })
        })
        .collect()
}

fn run(p: &mut Pipeline, buf: &mut Buffers, work: &[Trial]) -> Result<(u64, u64)> {
    let mut tickets = VecDeque::with_capacity(p.depth());
    let epoch = JobEpoch::default();
    let mut issued = 0;
    let mut hits = 0;
    let mut peak = 0;
    let before = p.submissions();
    let start = Instant::now();
    for (next, w) in work.iter().enumerate() {
        while tickets.len() < p.depth() && issued < work.len() {
            let t = buf.issue(p, work[issued].base)?;
            tickets.push_back((issued, t));
            issued += 1;
        }
        peak = peak.max(p.outstanding());
        let (id, t) = tickets.pop_front().ok_or("lost request")?;
        if id != next {
            return Err("duplicate or out-of-order completion".into());
        }
        buf.wait(p, t)?;
        hits += buf.check(&epoch, &w.expected)?;
    }
    let elapsed = ns(start);
    if peak != p.depth()
        || p.outstanding() != 0
        || issued != work.len()
        || p.submissions() - before != work.len() as u64
        || elapsed == 0
    {
        return Err("invalid submission count or occupancy".into());
    }
    Ok((elapsed, hits))
}

fn throughput(adapter: Option<&Adapter>, target: &str) -> Result<()> {
    let start = Instant::now();
    let jobs = inputs()?;
    let oracle_ns = ns(start);
    let mut queue = open(adapter, COUNT)?;
    let mut buf = Buffers::new(COUNT);
    let mut times = [[0; ROUNDS]; 3];
    let mut hits = [0; 3];
    for (i, round) in jobs.as_chunks::<{ WARM + JOBS }>().0.iter().enumerate() {
        for turn in 0..3 {
            let index = (turn + i) % 3;
            let mut p = queue.into_pipeline(DEPTHS[index], 1)?;
            run(&mut p, &mut buf, &round[..WARM])?;
            let (elapsed, n) = run(&mut p, &mut buf, &round[WARM..])?;
            times[index][i] = elapsed;
            hits[index] += n;
            queue = p.into_queue()?;
        }
    }
    if hits[0] == 0 || hits != [hits[0]; 3] {
        return Err("different results across depths".into());
    }
    let nonces = ROUNDS * JOBS * COUNT;
    for (i, d) in DEPTHS.into_iter().enumerate() {
        let elapsed = times[i].iter().sum::<u64>();
        let median = percentile(times[i], 50);
        println!(
            "PASS live_depth target={target} depth={d} input=A pack={PACK} group={GROUP} rounds={ROUNDS} jobs_per_round={JOBS} warm_per_round={WARM} nonces_per_job={COUNT} unique_nonces={nonces} hits={} submissions={} peak_tickets={d} slot_payload_bytes={} oracle_ns={oracle_ns} elapsed_ns={elapsed} median_ns={median} unique_per_s={:.2} median_speedup_vs_1={:.6} elapsed_samples_ns={}",
            hits[i],
            ROUNDS * JOBS,
            d * 3 * (COUNT / PACK) * 4,
            nonces as f64 * 1e9 / elapsed as f64,
            percentile(times[0], 50) as f64 / median as f64,
            raw(&times[i])
        );
    }
    Ok(())
}

fn header(id: u32) -> [u8; 76] {
    let mut h = template();
    h[..4].copy_from_slice(&id.to_le_bytes());
    h[72..].copy_from_slice(&id.to_be_bytes());
    h
}

fn cancellation(adapter: Option<&Adapter>, target: &str) -> Result<()> {
    let mut queue = open(adapter, SHORT)?;
    let mut buf = Buffers::new(SHORT);
    for depth in DEPTHS {
        let mut p = queue.into_pipeline(depth, 1)?;
        // Warm all slots and check the old output before measuring any
        // change. Never reuse a ticket from an earlier submission.
        p.set_table(&job(&header(0), PACK, false))?;
        let mut epoch = JobEpoch::default();
        let mut warm = Vec::new();
        for i in 0..depth {
            let base = ((depth + i + 1) * SHORT) as u32;
            warm.push((base, buf.issue(&mut p, base)?));
        }
        for (base, t) in warm {
            buf.wait(&mut p, t)?;
            buf.check(&epoch, &masks(&prefixes(&header(0), base, SHORT)?, 32))?;
        }
        let mut verified = [0; SWITCHES];
        let mut drained = [0; SWITCHES];
        let mut ready = [0; SWITCHES];
        let mut discarded = 0;
        let mut hits = 0;
        let before = p.submissions();
        let mut old = Vec::with_capacity(depth);
        for i in 0..SWITCHES {
            // Populate the entire queue. Outstanding means unretired, not
            // necessarily running on silicon at the moment of cancellation.
            for j in 1..=depth {
                old.push(buf.issue(&mut p, (j * SHORT) as u32)?);
            }
            if p.outstanding() != depth {
                return Err("queue was not full".into());
            }
            let start = Instant::now();
            epoch.cancel();
            p.drain_discard()?;
            drained[i] = ns(start);
            if p.outstanding() != 0 || epoch.publish_if_current(|| ()).is_some() {
                return Err("old generation remained publishable".into());
            }
            discarded += depth;
            epoch = JobEpoch::default();
            let h = header((i + 1) as u32);
            p.set_table(&job(&h, PACK, false))?;
            let t = buf.issue(&mut p, 0)?;
            buf.wait(&mut p, t)?;
            ready[i] = ns(start);
            let expected = masks(&prefixes(&h, 0, SHORT)?, 32);
            hits += buf.check(&epoch, &expected)?;
            verified[i] = ns(start);
            if old.drain(..).any(|t| p.is_ready(t).is_ok()) {
                return Err("retired ticket accepted".into());
            }
        }
        let submitted = p.submissions() - before;
        // One upload of the new table and one current job per switch.
        if submitted != (SWITCHES * (depth + 2)) as u64 || discarded != SWITCHES * depth {
            return Err("incorrect cancellation accounting".into());
        }
        println!(
            "SWITCH live_depth target={target} depth={depth} input=A pack={PACK} count={SWITCHES} nonces={SHORT} discarded={discarded} published={SWITCHES} stale=0 hits={hits} submissions={submitted} drain_p50_ns={} drain_p95_ns={} ready_p50_ns={} ready_p95_ns={} p50_ns={} p95_ns={} drain_ns={} verified_ns={}",
            percentile(drained, 50),
            percentile(drained, 95),
            percentile(ready, 50),
            percentile(ready, 95),
            percentile(verified, 50),
            percentile(verified, 95),
            raw(&drained),
            raw(&verified)
        );
        queue = p.into_queue()?;
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [arg] = args.as_slice() else {
        return Err("usage: live_depth --software | <PCI>".into());
    };
    let adapter = if arg == "--software" {
        None
    } else {
        std::env::var("GCL_REQUIRE_PCI").map_err(|_| "set GCL_REQUIRE_PCI to the target PCI")?;
        Some(Adapter::select(arg, Some(Backend::Vulkan))?)
    };
    let target = adapter.as_ref().map_or("software", Adapter::pci);
    throughput(adapter.as_ref(), target)?;
    cancellation(adapter.as_ref(), target)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn depth_order_is_balanced_and_warmup_covers_all_slots() {
        let mut counts = [[0usize; 3]; 3];
        for i in 0..ROUNDS {
            for (turn, row) in counts.iter_mut().enumerate() {
                row[(turn + i) % 3] += 1;
            }
        }
        assert_eq!(counts, [[3; 3]; 3]);
        assert!(DEPTHS.into_iter().all(|d| d <= WARM && d <= JOBS));
    }
    #[test]
    fn stale_generation_cannot_publish_even_valid_masks() {
        let e = JobEpoch::default();
        let b = Buffers::new(32);
        assert!(b.check(&e, &[1]).is_err());
        e.cancel();
        assert!(b.check(&e, &[0]).is_err());
        let p: [u64; 100] = std::array::from_fn(|i| 100 - i as u64);
        assert_eq!(percentile(p, 95), 95);
    }
}
