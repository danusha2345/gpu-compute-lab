//! Periodic interactive work in one process and an independently opened
//! Vulkan queue in a second process. All inputs are fixed and local.
#[path = "support/coexist_frame.rs"]
mod frame;
#[path = "support/coexist_hash.rs"]
mod hash;
#[allow(dead_code)]
#[path = "support/mining.rs"]
mod mining;
#[path = "support/coexist_process.rs"]
mod process;

use frame::Display;
use process::Background;
use std::{
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
const MODES: [(usize, usize); 4] = [(8192, 1), (65536, 1), (8192, 2), (65536, 2)];
const FRAMES: usize = 120;
fn period_ns(us: &str) -> Result<u64> {
    us.parse::<u64>()
        .ok()
        .filter(|n| (4000..=16000).contains(n))
        .map(|n| n * 1000)
        .ok_or_else(|| "period must be 4000..=16000 microseconds".into())
}

fn wait_for(t: Instant) {
    if let Some(left) = t.checked_duration_since(Instant::now()) {
        thread::sleep(left);
    }
}

fn stats(values: &[u64; FRAMES], period: u64) -> ([u64; 3], usize) {
    let mut sorted = *values;
    sorted.sort_unstable();
    (
        [50, 95, 99].map(|p| sorted[(p * FRAMES).div_ceil(100) - 1]),
        values.iter().filter(|&&x| x > period).count(),
    )
}

fn raw(times: &[u64]) -> String {
    format!("{times:?}").replace(' ', "")
}

fn trial(
    display: &mut Display,
    device: &str,
    chunk: usize,
    depth: usize,
    period: u64,
) -> Result<()> {
    let mut bg = if chunk == 0 {
        None
    } else {
        Some(Background::prepare(device, chunk, depth)?)
    };
    let pid = std::process::id();
    let child = bg.as_ref().map_or(0, Background::id);
    if child == pid {
        return Err("expected an independent SHA process".into());
    }
    let mut starts = [0u64; FRAMES];
    let mut latencies = [0u64; FRAMES];
    let mut during = 0;
    let begin = Instant::now();
    if let Some(worker) = &mut bg {
        worker.send("GO")?;
        worker.expect("LIVE")?;
    }
    let origin = Instant::now();
    for i in 0..FRAMES {
        let planned = origin + Duration::from_nanos(i as u64 * period);
        wait_for(planned);
        if let Some(worker) = &mut bg {
            let confirmed = worker.snapshot()?;
            if i == FRAMES - 1 {
                during = confirmed;
            }
        }
        let start = Instant::now();
        let done = display.render(i)?;
        starts[i] = (start - planned).as_nanos() as u64;
        latencies[i] = (done - planned).as_nanos() as u64;
        if i == 0
            && let Some(worker) = &mut bg
        {
            worker.send("BEGIN")?;
        }
        if begin.elapsed() > Duration::from_secs(12) {
            return Err("frame deadline watchdog".into());
        }
    }
    wait_for(origin + Duration::from_nanos(FRAMES as u64 * period));
    let (mode, hashes, hits, end) = if let Some(worker) = &mut bg {
        let (chunks, hits, end) = worker.finish()?;
        let hashes = chunks
            .checked_mul(chunk as u64)
            .ok_or("SHA counter overflow")?;
        if during == 0 || during > chunks || hits > hashes || hashes > 1 << 30 {
            return Err("no verified SHA progress during frames or invalid count".into());
        }
        ("joint", hashes, hits, end)
    } else {
        ("solo", 0, 0, Instant::now())
    };
    let wall = (end - begin).as_nanos() as u64;
    let ([p50, p95, p99], missed) = stats(&latencies, period);
    println!(
        "COEXIST mode={mode} chunk={chunk} depth={depth} frames={FRAMES} period_ns={period} p50_ns={p50} p95_ns={p95} p99_ns={p99} missed={missed} wall_ns={wall} hashes={hashes} hits={hits} hashes_per_s={:.2} latency_ns={} start_ns={} pid={pid} child={child} during={during}",
        hashes as f64 * 1e9 / wall as f64,
        raw(&latencies),
        raw(&starts)
    );
    Ok(())
}

fn pin(device: &str) -> Result<()> {
    if device != "--software" {
        std::env::var("GCL_REQUIRE_PCI").map_err(|_| "set GCL_REQUIRE_PCI to the target PCI")?;
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (device, period) = match args.as_slice() {
        [d] => (d, 8_000_000),
        [flag, us, d] if flag == "--period-us" => (d, period_ns(us)?),
        [flag, d, n, k] if flag == "--coexist-worker" => {
            pin(d)?;
            return hash::worker(
                d,
                n.parse().map_err(|_| "invalid chunk")?,
                k.parse().map_err(|_| "invalid depth")?,
            );
        }
        _ => return Err("usage: coexist [--period-us 4000..16000] <PCI|--software>".into()),
    };
    pin(device)?;
    let mut display = Display::new(device)?;
    for i in 0..8 {
        display.render(i)?;
    }
    trial(&mut display, device, 0, 0, period)?;
    for (chunk, depth) in MODES {
        trial(&mut display, device, chunk, depth, period)?;
    }
    let target = if device == "--software" {
        "software"
    } else {
        device
    };
    println!(
        "PASS coexist target={target} modes=5 frames={FRAMES} period_ns={period} width=640 height=360 verified=all"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn period_bounds_parse_in_microseconds() {
        for bad in ["-1", "3999", "16001", "4.1", ""] {
            assert!(period_ns(bad).is_err());
        }
        assert_eq!(period_ns("4000"), Ok(4_000_000));
        assert_eq!(period_ns("16000"), Ok(16_000_000));
    }

    #[test]
    fn nearest_rank_and_strict_deadline() {
        let samples = std::array::from_fn(|i| (FRAMES - i) as u64);
        assert_eq!(stats(&samples, 114), ([60, 114, 119], 6));
        assert_eq!(stats(&[100; FRAMES], 100), ([100; 3], 0));
    }
}
