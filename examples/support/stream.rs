//! Host-to-device, one integer dispatch and device-to-host through the
//! exported Vulkan functions. Verification and counters are outside timing.
use super::{Api, Objects, Result, check, vk};
use std::time::Instant;

const RUNS: usize = 31;
const WARM: usize = 3;
type Counter = extern "system" fn() -> u64;

fn expect(input: u32, i: usize, table: &[u32; 256]) -> u32 {
    input.wrapping_mul(1_664_525).wrapping_add(1_013_904_223) ^ (i as u32 & !255) ^ table[i & 255]
}

pub(super) fn measure(
    obj: &mut Objects,
    api: &Api,
    queue: vk::Queue,
    submit: &vk::SubmitInfo<'_>,
    n: usize,
) -> Result<String> {
    // SAFETY: gcl extension with a fixed signature, if provided. The library
    // is retained by Api across both reads. Older builds have no counter.
    let counter = unsafe {
        api._lib
            .get::<Counter>(b"gclQueueSubmissions\0")
            .ok()
            .map(|s| *s)
    };
    let mut table = std::array::from_fn::<_, 256, _>(|i| (i as u32).wrapping_mul(0x9e3779b9));
    let mut src = vec![0u32; n];
    let mut dst = vec![0xdead_beef; n];
    obj.map(api, 1, &mut dst, true)?;
    obj.map(api, 2, &mut table, true)?;
    let mut times = [0u64; RUNS];
    let mut before = None;
    for round in 0..WARM + RUNS {
        // Change a previously bound table, retaining the recorded command.
        if round == WARM {
            table.iter_mut().for_each(|v| *v = !*v);
            obj.map(api, 2, &mut table, true)?;
            before = counter.map(|f| f());
        }
        for (i, x) in src.iter_mut().enumerate() {
            *x = (i as u32).wrapping_mul(0x51d7348d) ^ (round as u32).wrapping_mul(0x77cfe555);
        }
        let start = Instant::now();
        obj.map(api, 0, &mut src, true)?;
        obj.submit(api, queue, submit)?;
        obj.map(api, 1, &mut dst, false)?;
        let ns = start.elapsed().as_nanos() as u64;
        if round >= WARM {
            times[round - WARM] = ns;
        }
        for (i, (&x, &y)) in src.iter().zip(&dst).enumerate() {
            if expect(x, i, &table) != y {
                return Err(format!("stream mismatch round={round} word={i}"));
            }
        }
    }
    // SAFETY: query deferred unmap errors while the live queue is idle.
    unsafe {
        check("vkQueueWaitIdle after stream", (api.vkQueueWaitIdle)(queue))?;
    }
    let submits = match (before, counter) {
        (Some(a), Some(f)) => {
            let b = f();
            let d = b.checked_sub(a).ok_or("submission counter regressed")?;
            if b == u64::MAX || d < RUNS as u64 {
                return Err("invalid submission count".into());
            }
            d.to_string()
        }
        _ => "na".into(),
    };
    let mut sorted = times;
    sorted.sort_unstable();
    if sorted[0] == 0 {
        return Err("zero sample".into());
    }
    let samples = times.map(|v| v.to_string()).join(",");
    Ok(format!(
        "words={n} bytes={} warmup={WARM} repeats={RUNS} verified_words={} submissions={submits} median_ns={} p95_ns={} samples_ns=[{samples}]",
        4 * n,
        (WARM + RUNS) * n,
        sorted[RUNS / 2],
        sorted[(RUNS * 95).div_ceil(100) - 1]
    ))
}
