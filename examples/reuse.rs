//! Paired comparison of whole shared-buffer allocation and release.
//! One device and arena, alternating order. Only alloc_shared and free are
//! timed, including their required zeroing. All validation is outside timing.
use gpu_compute_lab::vulkan::Arena;
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, String>;
const BYTES: [usize; 4] = [4096, 4100, 16384, 65536];
const CYCLES: usize = 64;
const PAIRS: usize = 9;
const OPS: usize = BYTES.len() * CYCLES;

struct Sample {
    ns: u64,
    hits: u64,
    misses: u64,
    bytes: u64,
}

fn sample(arena: &mut Arena, enabled: bool) -> Result<Sample> {
    arena.trim()?;
    arena.set_reuse(enabled)?;
    let mut ids = [0; BYTES.len()];
    let mut previous = [0; BYTES.len()];
    let mut scratch = vec![0u8; *BYTES.iter().max().unwrap()];
    let before = arena.reuse_stats();
    let mut elapsed = Duration::ZERO;
    for cycle in 0..=CYCLES {
        let start = Instant::now();
        for (id, size) in ids.iter_mut().zip(BYTES) {
            *id = arena.alloc_shared(size)?;
        }
        let alloc = start.elapsed();
        // Every size was written on the previous cycle. Its new allocation
        // must be entirely zero and all prior IDs must remain invalid.
        for (i, &id) in ids.iter().enumerate() {
            if id == 0
                || ids[..i].contains(&id)
                || previous.contains(&id)
                || (cycle != 0 && arena.read(previous[i], 0, &mut scratch[..4]).is_ok())
            {
                return Err("duplicate or stale shared buffer ID".into());
            }
            let data = &mut scratch[..BYTES[i]];
            data.fill(0xff);
            arena.read(id, 0, data)?;
            if data.iter().any(|&x| x != 0) {
                return Err(format!("dirty allocation at cycle {cycle}, slot {i}"));
            }
            data.fill(i as u8 + 1);
            arena.write(id, 0, data)?;
        }
        for (i, &id) in ids.iter().enumerate() {
            arena.read(id, 0, &mut scratch[..4])?;
            if scratch[..4] != [i as u8 + 1; 4] {
                return Err("aliased active allocation".into());
            }
        }
        previous = ids;
        let start = Instant::now();
        for id in ids {
            arena.free(id)?;
        }
        let free = start.elapsed();
        if cycle != 0 {
            elapsed += alloc + free;
        }
    }
    let after = arena.reuse_stats();
    let hits = after.hits - before.hits;
    let misses = after.misses - before.misses;
    let expected = if enabled {
        (OPS as u64, BYTES.len() as u64, BYTES.len())
    } else {
        (0, 0, 0)
    };
    if (hits, misses, after.entries) != expected
        || after.evicted != before.evicted
        || after.bytes > 4 << 20
        || enabled != (after.bytes > 0)
    {
        return Err(format!("unexpected reuse counters {before:?} -> {after:?}"));
    }
    let ns = u64::try_from(elapsed.as_nanos()).map_err(|_| "elapsed time overflow")?;
    if ns == 0 {
        return Err("zero elapsed time".into());
    }
    Ok(Sample {
        ns,
        hits,
        misses,
        bytes: after.bytes,
    })
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [target] = args.as_slice() else {
        return Err("usage: reuse <PCI> | reuse --software".into());
    };
    let mut arena = if target == "--software" {
        Arena::software()?
    } else {
        Arena::open(target)?
    };
    let mut samples = [[0u64; PAIRS]; 2];
    let (mut hits, mut misses, mut peak) = (0, 0, 0);
    let [off, on] = &mut samples;
    for (pair, (a, b)) in off.iter_mut().zip(on).enumerate() {
        let order = if pair % 2 == 0 {
            [(false, a), (true, b)]
        } else {
            [(true, b), (false, a)]
        };
        for (enabled, slot) in order {
            let measured = sample(&mut arena, enabled)?;
            *slot = measured.ns;
            hits += measured.hits;
            misses += measured.misses;
            peak = peak.max(measured.bytes);
        }
    }
    arena.trim()?;
    let stats = arena.reuse_stats();
    if stats.entries != 0 || stats.bytes != 0 || arena.submissions() != 0 {
        return Err("idle allocations remained after trim or a GPU submission occurred".into());
    }
    let [off, on] = samples;
    let mut ratios: [f64; PAIRS] = std::array::from_fn(|i| off[i] as f64 / on[i] as f64);
    ratios.sort_unstable_by(f64::total_cmp);
    let [baseline, pooled] = samples.map(|mut s| {
        s.sort_unstable();
        s[PAIRS / 2] as f64 / OPS as f64
    });
    println!(
        "PASS reuse target={target} sizes={BYTES:?} pairs={PAIRS} alloc_free_per_sample={OPS} warmup_cycles=1 off_ns_per_op={baseline:.1} on_ns_per_op={pooled:.1} paired_speedup={:.3} hits={hits} misses={misses} evicted={} peak_idle_bytes={peak} after_trim_bytes=0 submissions=0 off_samples_ns={off:?} on_samples_ns={on:?}",
        ratios[PAIRS / 2],
        stats.evicted
    );
    Ok(())
}
