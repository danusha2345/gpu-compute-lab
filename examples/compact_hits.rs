//! Compare two SHA-256d input forms and two output forms on identical ranges.
//! Timed intervals end with host readback. Verification and publication follow.
#[path = "support/compact_gpu.rs"]
mod compact_gpu;
#[path = "support/compact_result.rs"]
mod compact_result;
#[allow(dead_code)]
#[path = "support/mining.rs"]
mod mining;

use compact_gpu::{Bench, MODES, Sample};
use compact_result::{LIMIT, Task};
use gpu_compute_lab::vulkan::Arena;
use mining::COUNT;
use std::time::Instant;

type Result<T> = std::result::Result<T, String>;
const PACK: usize = 8;
const WORDS: usize = COUNT / PACK;
const PAIRS: usize = 9;

fn edges(bench: &mut Bench) -> Result<()> {
    let header = mining::template();
    let base = u32::MAX - COUNT as u32 + 1;
    let mut values = mining::prefixes(&header, base, COUNT)?;
    values.sort_unstable();
    for (generation, name, target, hits) in [
        (1, "empty", 0, 0),
        (2, "one", values[0], 1),
        (3, "full", values[127], 128),
        (4, "over_one", values[128], 129),
        (5, "all", u32::MAX, COUNT),
    ] {
        let task = Task {
            generation,
            header,
            target,
            capacity: 128,
        };
        let expected = task.expected(base)?;
        if expected.len() != hits {
            return Err(format!("unexpected CPU fixture for {name}"));
        }
        bench.load(task)?;
        for (i, mode) in MODES.iter().enumerate() {
            let s = bench.run(i, base, &expected, None)?;
            if s.retry != (mode.compact && hits > task.capacity) {
                return Err("wrong retry decision".into());
            }
        }
        println!("compact_edge case={name} hits={hits} capacity=128 variants=4");
    }
    // Replace the active all-hit job during one more real mask retry.
    let mut changed = header;
    changed[6] ^= 0x5d;
    changed[75] ^= 0x97;
    let next = Task {
        generation: 6,
        header: changed,
        target: 0x00ff_ffff,
        capacity: LIMIT,
    };
    let base = 0;
    let all: Vec<_> = (0..COUNT as u32).collect();
    if !bench.run(3, base, &all, Some(next))?.retry {
        return Err("job switch did not exercise retry".into());
    }
    let expected = next.expected(base)?;
    if expected.is_empty() || expected.len() > LIMIT {
        return Err("invalid replacement fixture".into());
    }
    bench.run(3, base, &expected, None)?;
    // A repeated completion of the same range cannot publish a second time.
    match bench.run(3, base, &expected, None) {
        Err(e) if e == "range already published" => (),
        Err(e) => return Err(e),
        Ok(_) => return Err("duplicate range published".into()),
    }
    println!(
        "compact_edge case=switch old_published=0 new_published=1 duplicate_rejected=1 hits={}",
        expected.len()
    );
    Ok(())
}

fn median(mut samples: [u64; PAIRS]) -> u64 {
    samples.sort_unstable();
    samples[PAIRS / 2]
}

fn trial(bench: &mut Bench, generation: u32, target: u32) -> Result<()> {
    let task = Task {
        generation,
        header: mining::template(),
        target,
        capacity: LIMIT,
    };
    let t = Instant::now();
    bench.load(task)?;
    let table_ns = t.elapsed().as_nanos();
    let mut samples = [[Sample::default(); PAIRS]; 4];
    let mut total_hits = 0;
    for round in 0..=PAIRS {
        let base = (round * COUNT) as u32;
        let expected = task.expected(base)?;
        if round != 0 {
            total_hits += expected.len();
        }
        for slot in 0..4 {
            let i = (slot + round) % 4;
            let mode = MODES[i];
            let s = bench.run(i, base, &expected, None)?;
            if round == 0 {
                continue;
            }
            if s.ns == 0 {
                return Err("zero time sample".into());
            }
            samples[i][round - 1] = s;
            println!(
                "compact_sample target={target:08x} round={round} slot={slot} base={base} input={} output={} hits={} overflow={} uploads=1 reads={} h2d={} d2h={} submissions={} reset_ns={} counter_ns={} retry_ns={} ns={}",
                mode.input(),
                mode.output(),
                expected.len(),
                u8::from(s.retry),
                s.reads,
                s.upload,
                s.download,
                s.submissions,
                s.reset_ns,
                s.counter_ns,
                s.retry_ns,
                s.ns
            );
        }
    }
    for i in [0, 2] {
        let mask = samples[i].map(|s| s.ns);
        let list = samples[i + 1].map(|s| s.ns);
        let wins = list.iter().zip(mask).filter(|(l, m)| **l < *m).count();
        let retries = samples[i + 1].iter().filter(|s| s.retry).count();
        println!(
            "compact_compare target={target:08x} input={} hits={total_hits} candidates={} density={:.8} mask_median_ns={} list_median_ns={} counter_median_ns={} paired_wins={wins} retries={retries} speedup={:.4} faster={} tables_ns={table_ns}",
            MODES[i].input(),
            COUNT * PAIRS,
            total_hits as f64 / (COUNT * PAIRS) as f64,
            median(mask),
            median(list),
            median(samples[i + 1].map(|s| s.counter_ns)),
            median(mask) as f64 / median(list) as f64,
            if median(list) < median(mask) {
                "list"
            } else {
                "mask"
            },
        );
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [device] = args.as_slice() else {
        return Err("usage: compact_hits <PCI>|--software".into());
    };
    let arena = if device == "--software" {
        Arena::software()?
    } else {
        if std::env::var_os("GCL_REQUIRE_PCI").is_none() {
            return Err("set GCL_REQUIRE_PCI for a physical adapter".into());
        }
        Arena::open(device)?
    };
    let mut bench = Bench::new(arena)?;
    edges(&mut bench)?;
    // Expected densities 1/4096, 1/256, 1/32, 1/10 and 1/4.
    let targets = [
        0x000f_ffff,
        0x00ff_ffff,
        0x07ff_ffff,
        0x1999_9999,
        0x3fff_ffff,
    ];
    for (i, target) in targets.into_iter().enumerate() {
        trial(&mut bench, 7 + i as u32, target)?;
    }
    println!(
        "PASS compact_hits device={device} nonces={COUNT} pack={PACK} variants=4 capacity={LIMIT} densities={} warmup=1 pairs={PAIRS} missing=0 duplicate=0 stale=0",
        targets.len()
    );
    Ok(())
}
