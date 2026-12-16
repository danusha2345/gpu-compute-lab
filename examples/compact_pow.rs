//! Complete Bitcoin target comparison. Bounded local hit lists with
//! lossless mask recovery on one persistent Vulkan pipeline.
#[allow(dead_code)]
#[path = "support/mining.rs"]
mod mining;
#[path = "support/compact_pow_wire.rs"]
mod wire;

use gpu_compute_lab::{
    driver::{Adapter, Backend},
    scheduler::{
        JobEpoch,
        ranges::{Claim, Ranges},
    },
    vulkan::{Pipeline, Queue, Ticket},
};
use std::{collections::VecDeque, time::Instant};
use wire::{CHUNK, Job, Portion, Target, WORDS};

type Result<T> = std::result::Result<T, String>;
const DEPTH: usize = 2;
const USEFUL: usize = 4;
const PAIRS: usize = 20;
const CONTROLS: usize = 4;

struct Stream {
    pipe: Pipeline,
    generation: u32,
}

struct Pending {
    claim: Claim,
    portion: Portion,
    ticket: Ticket,
    data: Vec<Vec<u32>>,
}

#[derive(Default)]
struct Report {
    hits: Vec<u32>,
    retries: usize,
    discarded: usize,
    submissions: u64,
    bytes: usize,
    first_ns: u128,
    elapsed_ns: u128,
}

impl Stream {
    fn open(device: &str) -> Result<Self> {
        let code = include_bytes!("shaders/compact_pow.spv");
        // SAFETY: validated in-tree Vulkan 1.1 main with size ID 0, push n,
        // three standard storage bindings. i>=n returns without access.
        // Each lane reads only command[i] and job[0..22], executes at most
        // 128 hashes and writes exactly result[i] without shared state.
        let mut queue = unsafe {
            if device == "--software" {
                Queue::software_with_spirv(WORDS, code)?
            } else {
                std::env::var("GCL_REQUIRE_PCI")
                    .map_err(|_| "set GCL_REQUIRE_PCI to the target PCI")?;
                Adapter::select(device, Some(Backend::Vulkan))?.vulkan_with_spirv(WORDS, code)?
            }
        };
        queue.set_group(128)?;
        Ok(Self {
            pipe: queue.into_pipeline(DEPTH, 4)?,
            generation: 0,
        })
    }

    fn issue(&mut self, data: &[Vec<u32>]) -> Result<Ticket> {
        self.pipe
            .submit(data, 1)?
            .ok_or_else(|| "unexpected SHA pipeline backpressure".into())
    }

    fn finish(
        &mut self,
        p: &mut Pending,
        expected: &[u32],
        report: &mut Report,
    ) -> Result<Vec<u32>> {
        self.pipe.wait(p.ticket, &mut p.data)?;
        if p.data.len() == 1 {
            if let Some(hits) = p.portion.compact(&p.data[0], expected)? {
                return Ok(hits);
            }
            // Hold the original claim through the retry. The other ticket,
            // if any, remains owned by its own slot until explicitly read.
            report.retries += 1;
            p.data = p.portion.inputs(false);
            let retry = self.issue(&p.data)?;
            self.pipe.wait(retry, &mut p.data)?;
        }
        p.portion.masks(&p.data)
    }

    fn run(&mut self, job: Job, expected: &[Vec<u32>], compact: bool) -> Result<Report> {
        job.check()?;
        let total = job.count.div_ceil(CHUNK);
        if expected.is_empty() || expected.len() > total || total - expected.len() > DEPTH {
            return Err("bad SHA publication schedule".into());
        }
        let epoch = JobEpoch::default();
        let mut ledger = Ranges::new(total, epoch.clone())?;
        let mut pending = VecDeque::with_capacity(DEPTH);
        let mut report = Report::default();
        let before = self.pipe.submissions();
        self.generation = self.generation.checked_add(1).ok_or("SHA epoch overflow")?;
        let start = Instant::now();
        self.pipe.set_table(&job.table(self.generation)?)?;
        loop {
            while pending.len() < DEPTH {
                let Some(claim) = ledger.claim(0)? else { break };
                let portion = job.portion(claim.index(), self.generation)?;
                let data = portion.inputs(compact);
                let ticket = self.issue(&data)?;
                pending.push_back(Pending {
                    claim,
                    portion,
                    ticket,
                    data,
                });
            }
            if ledger.published() == expected.len() {
                break;
            }
            let mut p = pending.pop_front().ok_or("SHA ticket lost")?;
            let idx = p.claim.index();
            let reference = &expected[idx];
            let hits = self.finish(&mut p, reference, &mut report)?;
            if hits != *reference {
                return Err(format!("full SHA mismatch portion {idx}"));
            }
            if !ledger.publish_verified(&p.claim, || report.hits.extend(hits))
                || ledger.publish_verified(&p.claim, || ())
            {
                return Err("stale or duplicate SHA hit list".into());
            }
            if idx == 0 {
                report.first_ns = start.elapsed().as_nanos();
            }
        }
        report.discarded = pending.len();
        if ledger.published() + report.discarded != total {
            return Err("missing SHA range".into());
        }
        epoch.cancel();
        self.pipe.drain_discard()?;
        report.elapsed_ns = start.elapsed().as_nanos();
        if report.hits.iter().ne(expected.iter().flatten()) {
            return Err("published SHA list differs from CPU order or contents".into());
        }
        for p in pending {
            if self.pipe.is_ready(p.ticket).is_ok() || ledger.publish_verified(&p.claim, || ()) {
                return Err("cancelled SHA answer accepted".into());
            }
        }
        report.submissions = self.pipe.submissions() - before;
        if self.pipe.outstanding() != 0 || report.submissions != (1 + total + report.retries) as u64
        {
            return Err("SHA submission count mismatch".into());
        }
        // Device-to-staging bytes, including cancelled tickets and retries.
        let packets = if compact { total } else { 4 * total };
        report.bytes = (packets + 4 * report.retries) * WORDS * 4;
        Ok(report)
    }
}

const GENESIS: u32 = 2_083_236_893;
fn hex<const N: usize>(s: &str) -> [u8; N] {
    assert_eq!(s.len(), 2 * N);
    std::array::from_fn(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
}

fn genesis() -> Job {
    Job {
        header: hex(concat!(
            "01000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "3ba3edfd7a7b12b27ac72c3e67768f617fc81bc3888a51323a9fb8aa4b1e5e4a",
            "29ab5f49ffff001d",
        )),
        base: GENESIS,
        count: 1,
        target: hex("00000000ffff0000000000000000000000000000000000000000000000000000"),
    }
}

fn boundaries(stream: &mut Stream) -> Result<()> {
    let g = genesis();
    let valid = hex("000000000019d6689c085ae165831e934ff763ae46a2a6c172b3f1b60a8ce26f");
    if g.hash(GENESIS) != valid {
        return Err("genesis CPU mismatch".into());
    }
    let mut below = valid;
    below[31] -= 1;
    let mut checks = vec![
        (g, 1, 0),
        (
            Job {
                base: GENESIS + 1,
                ..g
            },
            0,
            0,
        ),
        (Job { target: valid, ..g }, 1, 0),
        (Job { target: below, ..g }, 0, 0),
    ];
    // Force the first unequal limb to each position in turn. Use a
    // conflicting suffix so that the first differing word must prevail.
    let adjacent = g.hash(GENESIS + 1);
    for limb in 0..8 {
        for above in [false, true] {
            let mut target = adjacent;
            let words = target.as_chunks_mut::<4>().0;
            let value = u32::from_be_bytes(words[limb]);
            let changed = if above {
                value.checked_add(1)
            } else {
                value.checked_sub(1)
            };
            words[limb] = changed.ok_or("bad reference limb")?.to_be_bytes();
            words[limb + 1..].fill(if above { [0; 4] } else { [255; 4] });
            checks.push((
                Job {
                    base: GENESIS + 1,
                    target,
                    ..g
                },
                usize::from(above),
                0,
            ));
        }
    }
    for count in [3, 4, 127, 128, 129, CHUNK + 7] {
        let job = Job {
            base: u32::MAX - (count - 1) as u32,
            count,
            target: [255; 32],
            ..g
        };
        checks.push((
            job,
            count,
            if count <= 3 { 0 } else { count.div_ceil(CHUNK) },
        ));
    }
    checks.push((
        Job {
            base: 0x7fff_fff0,
            count: 257,
            target: [0; 32],
            ..g
        },
        0,
        0,
    ));
    let mut retries = 0;
    for (index, &(job, n, repeat)) in checks.iter().enumerate() {
        let expected = job.expected(job.count.div_ceil(CHUNK))?;
        let b = stream.run(job, &expected, true)?;
        if b.hits.len() != n || b.retries != repeat {
            return Err(format!("wrong boundary result {index}"));
        }
        retries += b.retries;
    }
    let bad = Job {
        base: u32::MAX,
        count: 2,
        ..g
    };
    let before = stream.pipe.submissions();
    if stream.run(bad, &[vec![]], true).is_ok() || stream.pipe.submissions() != before {
        return Err("wrapping job was submitted".into());
    }
    println!(
        "COMPACT_EDGE cases={} genesis=1 adjacent=0 equal=1 below=0 limbs=8 capacity=3 retries={retries} wrap=blocked",
        checks.len()
    );
    Ok(())
}

fn workload(round: usize) -> Job {
    let mut header = mining::template();
    header[..4].copy_from_slice(&(round as u32).to_le_bytes());
    header[72..].copy_from_slice(&(round as u32).to_be_bytes());
    let mut target: Target = [0xff; 32];
    // A dense job in each order forces retries with another live ticket.
    let dense = matches!(round, 3 | 14);
    target[0] = if dense { 7 } else { 0 };
    target[1] = if dense { 255 } else { 15 };
    Job {
        header,
        base: 0x00ff_ffff - 73 + round as u32 * 7,
        count: (USEFUL + DEPTH) * CHUNK,
        target,
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [device] = args.as_slice() else {
        return Err("usage: compact_pow --software | compact_pow <PCI>".into());
    };
    let mut stream = Stream::open(device)?;
    boundaries(&mut stream)?;
    let mut retries = 0;
    let mut unique_hits = 0;
    let mut series = [Vec::new(), Vec::new()];
    for round in 0..=PAIRS {
        let job = workload(round);
        let cpu = Instant::now();
        let expected = job.expected(USEFUL)?;
        let oracle_ns = cpu.elapsed().as_nanos();
        let reference = expected.iter().map(Vec::len).sum::<usize>();
        if round != 0 {
            unique_hits += reference;
        }
        let variants = if round == 0 {
            vec![("warm", [false, true])]
        } else {
            let mut v = vec![];
            if round <= CONTROLS {
                v.push(("AA", [false, false]));
            }
            if round.is_multiple_of(2) {
                v.push(("BA", [true, false]));
            } else {
                v.push(("AB", [false, true]));
            }
            v
        };
        for (pair, order) in variants {
            for (slot, b) in order.into_iter().enumerate() {
                let result = stream.run(job, &expected, b)?;
                if result.hits.len() != reference
                    || result.discarded != DEPTH
                    || (b && matches!(round, 3 | 14) && result.retries != USEFUL)
                {
                    return Err("incomplete SHA verification or retry".into());
                }
                if round == 0 {
                    continue;
                }
                let path = if b { "B" } else { "A" };
                if pair != "AA" {
                    series[usize::from(b)].push(result.elapsed_ns);
                    retries += result.retries;
                }
                // Diagnostic only. Correctness always uses the complete list.
                let checksum = result
                    .hits
                    .iter()
                    .fold(0u64, |sum, &x| sum.rotate_left(7) ^ u64::from(x));
                println!(
                    "COMPACT_SAMPLE round={round} pair={pair} slot={slot} path={path} generation={} base={} useful={} discarded={} hits={} checksum={checksum:016x} retries={} submissions={} staging_d2h={} first_ns={} ns={} oracle_ns={oracle_ns}",
                    stream.generation,
                    job.base,
                    USEFUL * CHUNK,
                    result.discarded,
                    result.hits.len(),
                    result.retries,
                    result.submissions,
                    result.bytes,
                    result.first_ns,
                    result.elapsed_ns
                );
            }
        }
    }
    for times in &mut series {
        if times.len() != PAIRS || times.contains(&0) {
            return Err("missing measurement".into());
        }
        times.sort_unstable();
    }
    let target = if device == "--software" {
        "software"
    } else {
        device
    };
    println!(
        "PASS compact_pow target={target} bits=256 depth={DEPTH} chunk={CHUNK} aa={CONTROLS} pairs={PAIRS} unique_nonces={} unique_hits={unique_hits} retries={retries} stale=0 duplicate=0 mask_p95_ns={} list_p95_ns={} verified=all",
        PAIRS * USEFUL * CHUNK,
        series[0][(95 * PAIRS).div_ceil(100) - 1],
        series[1][(95 * PAIRS).div_ceil(100) - 1]
    );
    Ok(())
}
