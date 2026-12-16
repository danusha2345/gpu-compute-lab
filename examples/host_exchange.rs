//! CUDA baseline, explicitly staged through one portable pinned host buffer.
//! Usage: GCL_REQUIRE_PAIR=A,B cargo run --release --example host_exchange -- A B
//! Measured samples exclude setup, source generation, validation and readback.
#[path = "support/host_cuda.rs"]
mod host_cuda;
#[path = "support/host_probe.rs"]
mod host_probe;
#[path = "support/thread_time.rs"]
mod thread_time;

use host_cuda::{Bench, CANARY, GUARD, MAX};
use host_probe::{Result, pci};
use std::time::Instant;

const SIZES: [usize; 5] = [4096, 65536, 1 << 20, 16 << 20, MAX];
const RUNS: usize = 21;

fn pin(a: &str, b: &str, required: Option<&str>) -> Result<[String; 2]> {
    let pair = [pci(a)?, pci(b)?];
    if pair[0] == pair[1] {
        return Err("two distinct PCI addresses required".into());
    }
    let key = pair.join(",");
    if required != Some(&key) {
        return Err(format!("expected GCL_REQUIRE_PAIR={key}"));
    }
    Ok(pair)
}

fn pattern(seed: u32, i: usize) -> u32 {
    let x = seed.wrapping_add(i as u32);
    let x = (x ^ (x >> 16)).wrapping_mul(0x7feb352d);
    let x = (x ^ (x >> 15)).wrapping_mul(0x846ca68b);
    x ^ (x >> 16)
}

// Independent CPU oracle, including the two guard bands and the GPU counter.
// A negative trial accepts only the requested one-bit change in one word.
fn verify(frame: &[u32], seed: u32, damage: Option<usize>) -> Result<()> {
    if frame.len() <= GUARD * 2 + 1 {
        return Err("short readback".into());
    }
    let end = frame.len() - GUARD - 1;
    let words = &frame[GUARD..end];
    if damage.is_some_and(|i| i >= words.len()) {
        return Err("bad injection index".into());
    }
    if frame[..GUARD]
        .iter()
        .chain(&frame[end..end + GUARD])
        .any(|&x| x != CANARY)
    {
        return Err("receiver guard changed".into());
    }
    for (i, &got) in words.iter().enumerate() {
        let want = pattern(seed, i) ^ u32::from(damage == Some(i));
        if got != want {
            return Err(format!(
                "seed={seed} word={i} got={got:08x} expected={want:08x}"
            ));
        }
    }
    let bad = frame[end + GUARD];
    if bad != u32::from(damage.is_some()) {
        return Err(format!("GPU mismatch count={bad} injection={damage:?}"));
    }
    Ok(())
}

struct Sample {
    wall: u128,
    cpu: u128,
    first: u128,
    #[cfg(windows)]
    cycles: u64,
}
fn measure(op: impl FnOnce() -> Result<Option<Instant>>) -> Result<Sample> {
    #[cfg(windows)]
    let cycles = thread_time::cycles()?;
    let before = thread_time::now_ns()?;
    let start = Instant::now();
    let split = op()?;
    let wall = start.elapsed().as_nanos();
    let cpu = thread_time::now_ns()?
        .checked_sub(before)
        .ok_or("thread clock reversed")?;
    #[cfg(windows)]
    let cycles = thread_time::cycles()?
        .checked_sub(cycles)
        .ok_or("cycle clock reversed")?;
    let first = split.map_or(0, |t| t.duration_since(start).as_nanos());
    if wall == 0 || first > wall {
        return Err("bad wall clock".into());
    }
    Ok(Sample {
        wall,
        cpu,
        first,
        #[cfg(windows)]
        cycles,
    })
}

fn percentiles(samples: &[u128]) -> (u128, u128) {
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let rank = |p: usize| sorted[(p * sorted.len()).div_ceil(100) - 1];
    (rank(50), rank(95))
}
fn raw(nums: &[u128]) -> String {
    nums.iter()
        .map(u128::to_string)
        .collect::<Vec<_>>()
        .join(",")
}
fn report(label: &str, bytes: usize, samples: &[Sample], staged: bool) {
    let wall: Vec<_> = samples.iter().map(|s| s.wall).collect();
    let cpu: Vec<_> = samples.iter().map(|s| s.cpu).collect();
    let (median, p95) = percentiles(&wall);
    let cpu_zero = cpu.iter().filter(|&&x| x == 0).count();
    let mut detail = String::new();
    if staged {
        let down: Vec<_> = samples.iter().map(|s| s.first).collect();
        let up: Vec<_> = samples.iter().map(|s| s.wall - s.first).collect();
        detail = format!(
            " d2h_ns=[{}] switch_h2d_ns=[{}] payload_GBs={:.5}",
            raw(&down),
            raw(&up),
            bytes as f64 / median as f64
        );
    }
    #[cfg(windows)]
    {
        let cycles: u128 = samples.iter().map(|s| s.cycles as u128).sum();
        detail.push_str(&format!(" thread_cycles={cycles}"));
    }
    let traffic = if staged { 2 * bytes * RUNS } else { 0 };
    println!(
        "PASS host_exchange {label} bytes={bytes} warmup=1 samples={RUNS} timed_copy_bytes={traffic} median_ns={median} p95_ns={p95} cpu_clock={} thread_cpu_ns={} cpu_zero_samples={cpu_zero} samples_ns=[{}] cpu_ns=[{}]{detail} gpu_check=PASS cpu_check=PASS guards=PASS",
        thread_time::CLOCK,
        cpu.iter().sum::<u128>(),
        raw(&wall),
        raw(&cpu)
    );
}

fn run(b: &mut Bench, pair: &[String; 2]) -> Result<()> {
    let mut cursor = 0u32;
    for bytes in SIZES {
        let mut next_seed = || {
            let start = cursor;
            cursor = cursor
                .checked_add((bytes / 4) as u32)
                .ok_or("pattern range exhausted")?;
            Ok::<u32, String>(start)
        };
        let mut staged = [Vec::new(), Vec::new()];
        for round in 0..=RUNS {
            for src in [round % 2, 1 - round % 2] {
                let negative = round == 0 && bytes == SIZES[0];
                let sample = b.stage(src, bytes, next_seed()?, negative)?;
                if round != 0 {
                    staged[src].push(sample);
                }
                if negative {
                    println!(
                        "PASS corruption receiver={} flipped_bits=1 gpu_mismatches=1 cpu_mismatches=1",
                        pair[1 - src]
                    );
                }
            }
        }
        for (src, samples) in staged.iter().enumerate() {
            let label = format!("route=PINNED_HOST src={} dst={}", pair[src], pair[1 - src]);
            report(&label, bytes, samples, true);
        }
        // Both devices generate disjoint ranges. This is a separate compute
        // workload, not a speedup denominator for the two-copy path.
        let mut independent = Vec::new();
        for round in 0..=RUNS {
            let sample = b.independent(bytes, [next_seed()?, next_seed()?])?;
            if round != 0 {
                independent.push(sample);
            }
        }
        report(
            "route=INDEPENDENT GPUs=2 work=generate_per_gpu",
            bytes,
            &independent,
            false,
        );
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [a, b] = args.as_slice() else {
        return Err("usage: host_exchange <PCI-A> <PCI-B>".into());
    };
    let required = std::env::var("GCL_REQUIRE_PAIR").ok();
    let pair = pin(a, b, required.as_deref())?;
    println!(
        "host_exchange a={} b={} peer_enable=0 direct=NOT_RUN host=PORTABLE_PINNED p95=nearest_rank clocks=host cpu_scope=calling_thread cpu_zero=below_resolution",
        pair[0], pair[1]
    );
    let (driver, devices) = host_probe::inspect(&pair)?;
    let mut bench = Bench::new(driver, devices)?;
    run(&mut bench, &pair)?;
    bench.close()?;
    println!(
        "PASS host_exchange complete directions=2 sizes=5 corruption_rejected=2 direct=NOT_RUN"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pin_both_before_loading_driver() {
        let (a, b) = ("0000:01:00.0", "0000:21:00.0");
        let value = format!("{a},{b}");
        assert!(pin(a, b, Some(&value)).is_ok());
        assert!(pin(b, a, Some(&value)).is_err());
        assert!(pin(a, a, Some(&format!("{a},{a}"))).is_err());
        assert!(pin(a, b, None).is_err());
        assert!(pin(a, b, Some(a)).is_err());
    }
    #[test]
    fn checks_first_middle_last_guards_counter_and_stale_generation() {
        let seed = 17;
        let mut frame = vec![CANARY; GUARD * 2 + 9];
        for i in 0..8 {
            frame[GUARD + i] = pattern(seed, i);
        }
        *frame.last_mut().unwrap() = 0;
        assert!(verify(&frame, seed, None).is_ok());
        assert!(verify(&frame, seed + 1, None).is_err());
        assert!(verify(&[], seed, None).is_err());
        for k in [
            0,
            GUARD - 1,
            GUARD,
            GUARD + 4,
            GUARD + 7,
            GUARD + 8,
            frame.len() - 2,
            frame.len() - 1,
        ] {
            frame[k] ^= 1;
            assert!(verify(&frame, seed, None).is_err());
            frame[k] ^= 1;
        }
        frame[GUARD + 3] ^= 1;
        assert!(verify(&frame, seed, Some(3)).is_err());
        *frame.last_mut().unwrap() = 1;
        assert!(verify(&frame, seed, Some(3)).is_ok());
        assert!(verify(&frame, seed, Some(4)).is_err());
        assert!(verify(&frame, seed, None).is_err());
    }
    #[test]
    fn quantiles_and_unique_ranges() {
        let series: Vec<_> = (1..=21).rev().collect();
        assert_eq!(percentiles(&series), (11, 20));
        assert!(SIZES.iter().sum::<usize>() * (RUNS + 1) < u32::MAX as usize);
        assert_eq!(pattern(0, 0), 0);
        assert_eq!(pattern(1, 0), 0x6889_90c0);
    }
}
