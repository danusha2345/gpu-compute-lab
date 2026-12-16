//! Compare Vulkan timestamp queries off/on using one persistent pipeline per
//! scenario. Host time covers submission, completion and copying results back.
//! Device intervals are summed across submissions and may overlap. They do not
//! partition host elapsed time. Setup, CPU reference and checks are untimed.
use gpu_compute_lab::{
    driver::{Adapter, Backend},
    input, reference, validate,
    vulkan::{Pipeline, Queue},
};
use std::time::Instant;

type Result<T> = std::result::Result<T, String>;
const SUBMITS: usize = 8;
const PAIRS: usize = 9;
type Series = [u64; PAIRS];
// Device total, upload, compute, download, in that order.
type Intervals = [u64; 4];

#[derive(Clone, Copy)]
struct Case {
    words: usize,
    steps: u32,
    batch: usize,
    depth: usize,
}

impl Case {
    fn inputs(self, pair: usize, warmup: bool) -> Vec<Vec<u32>> {
        let count = if warmup { self.depth } else { SUBMITS };
        (0..count * self.batch)
            .map(|job| {
                let id = ((2 * pair + usize::from(warmup)) * SUBMITS * self.batch + job) as u32;
                input(self.words, id.wrapping_mul(0x9e37_79b9) ^ 0x75a2_041b)
            })
            .collect()
    }
}

fn expected(src: &[Vec<u32>], steps: u32) -> Vec<Vec<u32>> {
    let mut out = src.to_vec();
    for row in &mut out {
        reference(row, steps);
    }
    out
}

fn sum_intervals(samples: &[Option<Intervals>], enabled: bool) -> Result<Option<Intervals>> {
    if !enabled {
        if samples.iter().any(Option::is_some) {
            return Err("stale GPU timing while queries disabled".into());
        }
        return Ok(None);
    }
    let mut sums = [0u64; 4];
    for (i, sample) in samples.iter().enumerate() {
        let values =
            sample.ok_or_else(|| format!("missing Vulkan timestamps after submission {i}"))?;
        // The device intervals partition this one instrumented submission.
        // Do not make the same assumption about the host timer or medians.
        if values[1..].iter().copied().try_fold(0u64, u64::checked_add) != Some(values[0]) {
            return Err(format!("inconsistent Vulkan intervals at submission {i}"));
        }
        for (sum, ns) in sums.iter_mut().zip(values) {
            *sum = sum.checked_add(ns).ok_or("GPU timestamp sum overflow")?;
        }
    }
    // Individual short intervals can round to zero at the device resolution.
    if sums[0] == 0 {
        return Err("no measurable GPU interval at this timestamp resolution".into());
    }
    Ok(Some(sums))
}

struct Sample {
    host: u64,
    gpu: Option<Intervals>,
}

fn run(
    p: &mut Pipeline,
    c: Case,
    enabled: bool,
    src: &[Vec<u32>],
    want: &[Vec<u32>],
) -> Result<Sample> {
    let count = src.len() / c.batch;
    if count > SUBMITS
        || count < c.depth
        || count * c.batch != src.len()
        || want.len() != src.len()
        || p.depth() != c.depth
        || p.outstanding() != 0
    {
        return Err("unexpected timing workload or outstanding tickets".into());
    }
    let mut jobs = src.to_vec();
    let mut pending = [None; SUBMITS];
    let mut timings = [None; SUBMITS];
    let before = p.submissions();
    let start = Instant::now();
    for next in 0..count + c.depth {
        let slot = &mut pending[next % c.depth];
        if let Some(ticket) = slot.take() {
            let done = next - c.depth;
            let first = done * c.batch;
            p.wait(ticket, &mut jobs[first..first + c.batch])?;
            // Capture each completed ticket before reusing that same slot.
            timings[done] = p
                .last_gpu_timing()
                .map(|t| [t.total_ns, t.upload_ns, t.compute_ns, t.download_ns]);
        }
        if next < count {
            let first = next * c.batch;
            *slot = Some(
                p.submit(&jobs[first..first + c.batch], c.steps)?
                    .ok_or("unexpected Vulkan pipeline backpressure")?,
            );
        }
    }
    let elapsed = start.elapsed();
    let host = u64::try_from(elapsed.as_nanos()).map_err(|_| "host duration overflow")?;
    if host == 0
        || p.outstanding() != 0
        || p.submissions().checked_sub(before) != Some(count as u64)
    {
        return Err("invalid host duration or incomplete Vulkan submissions".into());
    }
    for (i, (got, expected)) in jobs.iter().zip(want).enumerate() {
        validate(got, expected).map_err(|e| format!("job={i}: {e}"))?;
    }
    Ok(Sample {
        host,
        gpu: sum_intervals(&timings[..count], enabled)?,
    })
}

fn median(mut series: Series) -> u64 {
    series.sort_unstable();
    series[PAIRS / 2]
}

fn paired_overhead(off: Series, on: Series) -> f64 {
    let mut delta: [f64; PAIRS] =
        std::array::from_fn(|i| 100.0 * (on[i] as f64 / off[i] as f64 - 1.0));
    delta.sort_unstable_by(f64::total_cmp);
    delta[PAIRS / 2]
}

fn raw(values: Series) -> String {
    values.map(|v| v.to_string()).join(",")
}

fn measure(target: &str, queue: Queue, c: Case) -> Result<()> {
    let group = queue.group();
    let mut p = queue.into_pipeline(c.depth, c.batch)?;
    let mut host = [[0u64; PAIRS]; 2];
    let mut gpu = [[0u64; PAIRS]; 4];
    for pair in 0..PAIRS {
        let warm = c.inputs(pair, true);
        let warm_want = expected(&warm, c.steps);
        let src = c.inputs(pair, false);
        let want = expected(&src, c.steps);
        // Reverse the order on alternate pairs. Warm every slot after each
        // change, since switching timestamp mode can invalidate recordings.
        for enabled in [pair % 2 == 0, pair % 2 != 0] {
            p.set_gpu_timing(enabled).map_err(|e| {
                format!("cannot set Vulkan timestamp queries enabled={enabled}: {e}")
            })?;
            run(&mut p, c, enabled, &warm, &warm_want)
                .map_err(|e| format!("warmup pair={pair} enabled={enabled}: {e}"))?;
            let sample = run(&mut p, c, enabled, &src, &want)
                .map_err(|e| format!("pair={pair} enabled={enabled}: {e}"))?;
            host[usize::from(enabled)][pair] = sample.host;
            if let Some(values) = sample.gpu {
                for (series, value) in gpu.iter_mut().zip(values) {
                    series[pair] = value;
                }
            }
        }
    }
    let [off, on] = host;
    let [total, upload, compute, download] = gpu;
    let checked = 2 * PAIRS * (SUBMITS + c.depth) * c.words * c.batch;
    println!(
        "PASS gpu_timing target={target} words={} steps={} batch={} depth={} group={group} submissions={SUBMITS} pairs={PAIRS} warmup_submissions_per_mode_pair={} verified_words={checked} host_off_median_ns={} host_on_median_ns={} paired_overhead_pct={:+.3} gpu_total_sum_median_ns={} gpu_upload_sum_median_ns={} gpu_compute_sum_median_ns={} gpu_download_sum_median_ns={} host_off_ns=[{}] host_on_ns=[{}] gpu_total_sum_ns=[{}] gpu_upload_sum_ns=[{}] gpu_compute_sum_ns=[{}] gpu_download_sum_ns=[{}]",
        c.words,
        c.steps,
        c.batch,
        c.depth,
        c.depth,
        median(off),
        median(on),
        paired_overhead(off, on),
        median(total),
        median(upload),
        median(compute),
        median(download),
        raw(off),
        raw(on),
        raw(total),
        raw(upload),
        raw(compute),
        raw(download)
    );
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [target] = args.as_slice() else {
        return Err("usage: gpu_timing <PCI> | gpu_timing --software".into());
    };
    let adapter = if target == "--software" {
        None
    } else {
        Some(Adapter::select(target, Some(Backend::Vulkan))?)
    };
    let name = adapter.as_ref().map_or("software", Adapter::pci);
    for (words, steps, batch, depth) in [
        (256, 1, 1, 1),
        (8192, 2, 1, 1),
        (8192, 2, 8, 1),
        (8192, 2, 8, 4),
        (262144, 1, 1, 1),
        (262144, 16, 1, 1),
    ] {
        let queue = match &adapter {
            Some(a) => a.vulkan_queue(words)?,
            None => Queue::software(words)?,
        };
        measure(
            name,
            queue,
            Case {
                words,
                steps,
                batch,
                depth,
            },
        )
        .map_err(|e| format!("words={words} steps={steps} batch={batch} depth={depth}: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timing_presence_totals_and_overflow() {
        let values = [Some([17, 3, 6, 8]), Some([11, 0, 4, 7])];
        assert_eq!(sum_intervals(&values, true).unwrap(), Some([28, 3, 10, 15]));
        assert_eq!(sum_intervals(&[None; 2], false).unwrap(), None);
        assert!(sum_intervals(&values, false).is_err());
        assert!(sum_intervals(&[values[0], None], true).is_err());
        assert!(sum_intervals(&[Some([0; 4])], true).is_err());
        assert!(sum_intervals(&[Some([u64::MAX; 4]); 2], true).is_err());
        assert!(sum_intervals(&[Some([1, 2, 3, 4])], true).is_err());
        assert!(sum_intervals(&[Some([u64::MAX, u64::MAX, 0, 0]); 2], true).is_err());
    }

    #[test]
    fn overhead_pairs_precede_medians() {
        let off = [10, 10, 10, 10, 20, 40, 40, 40, 40];
        let on = [20, 20, 20, 20, 40, 20, 20, 20, 20];
        assert_eq!(median(off), 20);
        assert_eq!(median(on), 20);
        assert_eq!(paired_overhead(off, on), 100.);
        assert_eq!(paired_overhead([20; PAIRS], [15; PAIRS]), -25.);
    }

    #[test]
    fn exact_pair_inputs_and_separate_warmup() {
        let c = Case {
            words: 5,
            steps: 2,
            batch: 8,
            depth: 4,
        };
        let mut seen = std::collections::HashSet::new();
        for pair in 0..PAIRS {
            for warm in [false, true] {
                let data = c.inputs(pair, warm);
                assert_eq!(data, c.inputs(pair, warm));
                assert_eq!(data.len(), c.batch * if warm { c.depth } else { SUBMITS });
                for row in data {
                    assert!(seen.insert(row[0]));
                }
            }
        }
    }
}
