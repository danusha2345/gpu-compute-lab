//! Live depth-one SHA-256d prefix-mask queue, no pool/network submission.
//! Wall times include actual Vulkan transfers, fences and the scheduler ack.
//! Full CPU oracles for throughput are prepared before warmup to avoid an
//! idle gap between pairs. Switch latency includes fresh CPU hashing too.
#[path = "support/live.rs"]
mod live;
#[allow(dead_code)]
#[path = "support/mining.rs"]
mod mining;

use gpu_compute_lab::{
    scheduler::JobEpoch,
    vulkan::{
        Arena,
        range_policy::{Monitor, Times, median, second_wins, strong, wins},
    },
};
use live::{GROUP, Route, Sample, Sink};
use mining::{COUNT, masks, prefixes, template};
use std::time::Instant;

type Result<T> = std::result::Result<T, String>;
const PACKS: [usize; 4] = [1, 4, 8, 32];
const MODES: [&str; 3] = ["A", "B", "AUTO"];
const WINDOWS: usize = 3;
const SHORT_WINDOW: usize = 24;
const STEADY_WINDOW: usize = 288;
const CHECKS: usize = 9;
const SWITCHES: usize = 100;
const SHORT: usize = 8192;

fn ns(start: Instant) -> u64 {
    start.elapsed().as_nanos() as u64
}

struct Work {
    base: u32,
    expected: Vec<u32>,
    oracle_ns: u64,
}

fn work(header: &[u8; 76], base: u32, count: usize) -> Result<Work> {
    if count == 0 || count > COUNT || !count.is_multiple_of(32) {
        return Err("invalid whole-mask range".into());
    }
    let start = Instant::now();
    Ok(Work {
        base,
        expected: masks(&prefixes(header, base, count)?, 32),
        oracle_ns: ns(start),
    })
}

fn series(start: usize, count: usize) -> Result<Vec<Work>> {
    (start..start + count)
        .map(|i| {
            let base = u32::try_from(i * COUNT).map_err(|_| "wrapped base")?;
            work(&template(), base, COUNT)
        })
        .collect()
}

struct Lab {
    gpu: Arena,
    kernels: [u64; 2],
    paths: Vec<Route>,
    best: [usize; 2],
    monitor: Option<Monitor>,
    last: Instant,
}

impl Lab {
    fn new(mut gpu: Arena) -> Result<Self> {
        let kernels = live::kernels(&mut gpu)?;
        let mut paths = Vec::new();
        for pack in PACKS {
            for scalar in [false, true] {
                let p = Route::new(&mut gpu, kernels, scalar, COUNT, pack)?;
                p.load(&mut gpu, &template())?;
                paths.push(p);
            }
        }
        Ok(Self {
            gpu,
            kernels,
            paths,
            best: [0, 1],
            monitor: None,
            last: Instant::now(),
        })
    }

    fn run(&mut self, index: usize, w: &Work) -> Result<(Sample, u64)> {
        let s = self.paths[index].run(&mut self.gpu, w.base, None)?;
        self.last = Instant::now();
        let check = Instant::now();
        if !s.valid || self.paths[index].masks != w.expected {
            if let Some(m) = &mut self.monitor {
                m.disable();
            }
            let a = &mut self.paths[self.best[0]];
            let retry = a.run(&mut self.gpu, w.base, None)?;
            let ok = retry.valid && a.masks == w.expected;
            return Err(format!(
                "mask mismatch base={} route={index} profile blocked, A recheck={ok}",
                w.base
            ));
        }
        Ok((s, ns(check)))
    }

    fn pair(&mut self, w: &Work, reverse: bool) -> Result<[(Sample, u64); 2]> {
        let mut results = [(Sample::default(), 0); 2];
        for side in if reverse { [1, 0] } else { [0, 1] } {
            results[side] = self.run(self.best[side], w)?;
        }
        Ok(results)
    }

    fn calibrate(&mut self, jobs: &[Work]) -> Result<()> {
        let mut fastest = [u64::MAX; 2];
        let mut chosen = [0, 1];
        // Compare identical workloads for every pack. A and B qualify for
        // the final head-to-head independently, including mask conversion.
        for (i, pack) in PACKS.into_iter().enumerate() {
            self.best = [2 * i, 2 * i + 1];
            self.pair(&jobs[0], true)?;
            let mut t = [[0; 9]; 2];
            let idle = ns(self.last);
            for (j, w) in jobs[1..10].iter().enumerate() {
                let [(a, _), (b, _)] = self.pair(w, j % 2 != 0)?;
                t[0][j] = a.total();
                t[1][j] = b.total();
            }
            for s in 0..2 {
                if median(t[s]) < fastest[s] {
                    fastest[s] = median(t[s]);
                    chosen[s] = self.best[s];
                }
            }
            report("pack", pack, t, idle);
        }
        self.best = chosen;
        self.pair(&jobs[0], true)?;
        let mut training = [[[0; 9]; 2]; 2];
        for (i, window) in training.iter_mut().enumerate() {
            let idle = ns(self.last);
            for j in 0..9 {
                let [(a, _), (b, _)] = self.pair(&jobs[10 + i * 9 + j], j % 2 != 0)?;
                window[0][j] = a.total();
                window[1][j] = b.total();
            }
            report("train", i + 1, *window, idle);
        }
        self.monitor = Some(Monitor::train(&training));
        Ok(())
    }
}

fn report(kind: &str, i: usize, [a, b]: [Times; 2], idle: u64) {
    println!(
        "PAIR live_range phase={kind} index={i} idle_ns={idle} a_ns={} b_ns={} a_median_ns={} b_median_ns={} b_wins={} second_wins={} strong_b={} strong_a={}",
        format!("{a:?}").replace(' ', ""),
        format!("{b:?}").replace(' ', ""),
        median(a),
        median(b),
        wins(a, b),
        second_wins(a, b),
        strong(a, b),
        strong(b, a)
    );
}

#[derive(Default)]
struct Stats {
    elapsed: u64,
    oracle: u64,
    prep: u64,
    gpu: u64,
    fold: u64,
    check: u64,
    handoff: u64,
    repeat_ns: u64,
    repeats: usize,
    hits: u64,
    b: usize,
    idle: [u64; WINDOWS],
}

// The short run stresses rollback. On a long run, spread the same nine
// controls over the window so each probe measures current performance.
fn control_index(i: usize, width: usize) -> Option<usize> {
    if width == SHORT_WINDOW {
        return (i < CHECKS).then_some(i);
    }
    let stride = STEADY_WINDOW / CHECKS;
    (i < STEADY_WINDOW && i.is_multiple_of(stride)).then_some(i / stride)
}

// The monitor can roll B back to A, but cannot leave A during a session.
// Keep paired controls on A only for reproducing the full audit benchmark.
fn needs_controls(monitor: &Monitor, audit: bool) -> bool {
    audit || monitor.use_b()
}

fn stream(
    lab: &mut Lab,
    sink: &Sink,
    jobs: &[Work],
    width: usize,
    audit: bool,
) -> Result<[Stats; 3]> {
    let mut stats: [Stats; 3] = Default::default();
    let epoch = JobEpoch::default();
    let mut cursor = 0;
    for round in 0..WINDOWS {
        let mut window = [[0; 9]; 2];
        let controls = needs_controls(lab.monitor.as_ref().unwrap(), audit);
        let before = stats[2].repeats;
        for turn in 0..3 {
            let mode = (turn + round) % 3;
            let mut side = if mode == 2 {
                usize::from(lab.monitor.as_ref().unwrap().use_b())
            } else {
                mode
            };
            let stat = &mut stats[mode];
            stat.idle[round] = ns(lab.last);
            let start = Instant::now();
            for i in 0..width {
                let w = &jobs[cursor];
                cursor += 1;
                stat.oracle += w.oracle_ns;
                // One useful range per pair. The second execution is charged
                // to AUTO time but neither counted nor published a second time.
                let probe = if mode == 2 && controls {
                    control_index(i, width)
                } else {
                    None
                };
                let (s, check) = if let Some(j) = probe {
                    let pair = lab.pair(w, j % 2 != 0)?;
                    for path in 0..2 {
                        window[path][j] = pair[path].0.total();
                    }
                    let (extra, verify) = pair[1 - side];
                    stat.repeat_ns += extra.total() + verify;
                    stat.repeats += 1;
                    pair[side]
                } else {
                    lab.run(lab.best[side], w)?
                };
                stat.b += side;
                stat.prep += s.prep;
                stat.gpu += s.transfer_compute;
                stat.fold += s.fold;
                stat.check += check;
                let sent = Instant::now();
                stat.hits += sink.publish(&epoch, 0, w.base, &lab.paths[lab.best[side]].masks)?;
                stat.handoff += ns(sent);
                if probe == Some(CHECKS - 1) {
                    lab.gpu.synchronize()?;
                    if lab.monitor.as_mut().unwrap().observe(window) {
                        // Change at this boundary, before any further submission.
                        side = 0;
                    }
                }
            }
            stat.elapsed += ns(start);
        }
        if stats[2].repeats - before != if controls { CHECKS } else { 0 } {
            return Err("unexpected paired control count".into());
        }
        if controls {
            report("control", round + 1, window, stats[2].idle[round]);
        } else {
            println!(
                "CONTROL live_range index={} pairs=0 reason=baseline_locked",
                round + 1
            );
        }
    }
    if cursor != jobs.len() {
        return Err("unconsumed jobs".into());
    }
    Ok(stats)
}

fn header(generation: u32) -> [u8; 76] {
    let mut h = template();
    h[..4].copy_from_slice(&generation.to_le_bytes());
    h[72..].copy_from_slice(&generation.to_be_bytes());
    h
}

fn pct<const N: usize>(mut times: [u64; N], percent: usize) -> u64 {
    times.sort_unstable();
    times[(percent * N).div_ceil(100) - 1]
}

fn switches(
    lab: &mut Lab,
    sink: &Sink,
    mode: usize,
    side: usize,
    short: &mut [Route; 2],
) -> Result<()> {
    let mut verified = [0; SWITCHES];
    let mut ready = [0; SWITCHES];
    let mut reference = [0; SWITCHES];
    let mut hits = 0;
    let mut during_service = 0;
    let mut generation = (mode as u32 + 1) * 1000;
    let mut epoch = JobEpoch::default();
    let started = Instant::now();
    short[side].load(&mut lab.gpu, &header(generation))?;
    for i in 0..SWITCHES {
        // A new, unpublished range in this generation is already being
        // serviced. The scheduler cancels it just after its upload.
        let stale = work(&header(generation), SHORT as u32, SHORT)?;
        let old = short[side].run(&mut lab.gpu, stale.base, Some((sink, &epoch)))?;
        let drained = Instant::now();
        let cancel = sink.canceled(&epoch)?;
        during_service += usize::from(cancel <= drained);
        if !old.valid || short[side].masks != stale.expected {
            lab.monitor.as_mut().unwrap().disable();
            short[0].load(&mut lab.gpu, &header(generation))?;
            let retry = short[0].run(&mut lab.gpu, stale.base, None)?;
            let ok = retry.valid && short[0].masks == stale.expected;
            return Err(format!(
                "discarded work mismatched CPU, profile blocked, A recheck={ok}"
            ));
        }
        generation += 1;
        epoch = JobEpoch::default();
        let h = header(generation);
        short[side].load(&mut lab.gpu, &h)?;
        let new = short[side].run(&mut lab.gpu, 0, None)?;
        ready[i] = ns(cancel);
        let cpu = Instant::now();
        let expected = work(&h, 0, SHORT)?;
        reference[i] = ns(cpu);
        if !new.valid || short[side].masks != expected.expected {
            lab.monitor.as_mut().unwrap().disable();
            short[0].load(&mut lab.gpu, &h)?;
            let retry = short[0].run(&mut lab.gpu, 0, None)?;
            let ok = retry.valid && short[0].masks == expected.expected;
            return Err(format!(
                "new header mismatch generation={generation} profile blocked, A recheck={ok}"
            ));
        }
        hits += sink.publish(&epoch, generation, 0, &short[side].masks)?;
        verified[i] = ns(cancel);
    }
    let elapsed = ns(started);
    println!(
        "SWITCH live_range mode={} path={} pack={} count={SWITCHES} nonces={SHORT} discarded={SWITCHES} published={SWITCHES} cancel_during_service={during_service} stale=0 duplicates=0 hits={hits} elapsed_ns={elapsed} ready_p50_ns={} ready_p95_ns={} cpu_p50_ns={} p50_ns={} p95_ns={} verified_ns={}",
        MODES[mode],
        MODES[side],
        short[side].pack,
        pct(ready, 50),
        pct(ready, 95),
        pct(reference, 50),
        pct(verified, 50),
        pct(verified, 95),
        format!("{verified:?}").replace(' ', "")
    );
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let audit = args.last().is_some_and(|s| s == "--audit");
    let (arg, width) = match &args[..args.len() - usize::from(audit)] {
        [arg] => (arg, SHORT_WINDOW),
        [arg, flag] if flag == "--steady" => (arg, STEADY_WINDOW),
        _ => return Err("usage: live_range (--software | <PCI>) [--steady] [--audit]".into()),
    };
    let start = Instant::now();
    let (target, gpu) = if arg == "--software" {
        ("software", Arena::software()?)
    } else {
        std::env::var("GCL_REQUIRE_PCI").map_err(|_| "set GCL_REQUIRE_PCI to the target PCI")?;
        (arg.as_str(), Arena::open(arg)?)
    };
    let mut lab = Lab::new(gpu)?;
    let sink = Sink::new();
    let setup = ns(start);
    let start = Instant::now();
    // Distinct nonces in training and every useful range. Reuse the first
    // ten oracle ranges only for equivalent per-pack calibration.
    let training = series(0, 28)?;
    let training_cpu = ns(start);
    let start = Instant::now();
    let jobs = series(28, 3 * width * WINDOWS)?;
    let oracle = ns(start);
    let start = Instant::now();
    let before = lab.gpu.submissions();
    let idle_before_warmup = ns(lab.last);
    let mut warmup_pairs = 0;
    if width == STEADY_WINDOW {
        // After the CPU oracle the GPU can be at its idle clock. Charge
        // warmup to calibration, never to useful work or pack selection.
        while start.elapsed().as_millis() < 250 && warmup_pairs < 192 {
            let i = (warmup_pairs % PACKS.len()) * 2;
            lab.best = [i, i + 1];
            lab.pair(&training[0], warmup_pairs % 2 != 0)?;
            warmup_pairs += 1;
        }
    }
    lab.calibrate(&training)?;
    let calibration = ns(start);
    let calibration_submits = lab.gpu.submissions() - before;
    let initial = usize::from(lab.monitor.as_ref().unwrap().use_b());
    let before = lab.gpu.submissions();
    let stats = stream(&mut lab, &sink, &jobs, width, audit)?;
    let submissions = lab.gpu.submissions() - before;
    if submissions != ((jobs.len() + stats[2].repeats) * 3) as u64 {
        return Err("unexpected production submission count".into());
    }
    let selected = usize::from(lab.monitor.as_ref().unwrap().use_b());
    let [a, b] = lab.best.map(|i| lab.paths[i].pack);
    let mut short = [
        Route::new(&mut lab.gpu, lab.kernels, false, SHORT, a)?,
        Route::new(&mut lab.gpu, lab.kernels, true, SHORT, b)?,
    ];
    let storage: usize = lab
        .paths
        .iter()
        .chain(&short)
        .map(Route::storage_bytes)
        .sum();
    let host: usize = lab.paths.iter().chain(&short).map(Route::host_bytes).sum();
    let oracle_bytes = (training.len() + jobs.len()) * (COUNT / 8);
    println!(
        "PLAN live_range target={target} depth=1 window={width} idle_before_warmup_ns={idle_before_warmup} warmup_pairs={warmup_pairs} group={GROUP} a_pack={a} b_pack={b} initial={} selected={} rollback={} setup_ns={setup} training_cpu_ns={training_cpu} calibration_ns={calibration} calibration_submits={calibration_submits} oracle_ns={oracle} production_submissions={submissions} storage_payload_bytes={storage} staging_payload_bytes={} host_buffers_bytes={host} oracle_bytes={oracle_bytes}",
        MODES[initial],
        MODES[selected],
        initial != selected,
        COUNT * 4
    );
    for (mode, side) in [0, 1, selected].into_iter().enumerate() {
        switches(&mut lab, &sink, mode, side, &mut short)?;
    }
    sink.close()?;
    let jobs = width * WINDOWS;
    let unique = COUNT * jobs;
    for (mode, s) in stats.iter().enumerate() {
        let gain = stats[0].elapsed.saturating_sub(s.elapsed);
        let (payback, payback_ns) = if gain > 0 {
            let n =
                (u128::from(training_cpu + calibration) * jobs as u128).div_ceil(u128::from(gain));
            (
                n.to_string(),
                (n * u128::from(s.elapsed))
                    .div_ceil(jobs as u128)
                    .to_string(),
            )
        } else {
            ("NA".into(), "NA".into())
        };
        let repeats = s.repeats;
        println!(
            "PASS live_range target={target} mode={} depth=1 jobs={jobs} a_jobs={} b_jobs={} repeats={repeats} unique_nonces={unique} hits={} elapsed_ns={} unique_per_s={:.2} speedup_vs_best_a={:.6} payback_ranges={payback} payback_ns={payback_ns} prep_ns={} transfer_compute_ns={} merge_ns={} verify_ns={} scheduler_ns={} repeat_ns={} idle_ns={} reference_ns={} with_reference_per_s={:.2} stale=0 duplicates=0",
            MODES[mode],
            jobs - s.b,
            s.b,
            s.hits,
            s.elapsed,
            unique as f64 * 1e9 / s.elapsed as f64,
            stats[0].elapsed as f64 / s.elapsed as f64,
            s.prep,
            s.gpu,
            s.fold,
            s.check,
            s.handoff,
            s.repeat_ns,
            format!("{:?}", s.idle).replace(' ', ""),
            s.oracle,
            unique as f64 * 1e9 / (s.elapsed + s.oracle) as f64,
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paired_controls_stop_only_after_baseline_is_locked() {
        let fast_b = [[100; CHECKS], [80; CHECKS]];
        let fast_a = [[80; CHECKS], [100; CHECKS]];
        let mut baseline = Monitor::train(&[fast_a; 2]);
        assert!(!needs_controls(&baseline, false));
        assert!(!baseline.observe(fast_b));
        assert!(!baseline.use_b());
        assert!(needs_controls(&baseline, true));

        let mut candidate = Monitor::train(&[fast_b; 2]);
        assert!(needs_controls(&candidate, false));
        assert!(!candidate.observe(fast_a));
        assert!(needs_controls(&candidate, false));
        assert!(candidate.observe(fast_a));
        assert!(!needs_controls(&candidate, false));
        assert!(needs_controls(&candidate, true));
    }

    #[test]
    fn nine_ordered_controls_inside_each_window() {
        for width in [SHORT_WINDOW, STEADY_WINDOW] {
            let probes: Vec<_> = (0..width).filter_map(|i| control_index(i, width)).collect();
            assert_eq!(probes, (0..CHECKS).collect::<Vec<_>>());
            assert_eq!(control_index(width, width), None);
            assert!((28 + 3 * width * WINDOWS) * COUNT < u32::MAX as usize);
        }
    }

    #[test]
    fn all_packings_and_stray_bits() {
        let hashes = prefixes(&template(), 123, 4096).unwrap();
        let reference = masks(&hashes, 32);
        for p in PACKS {
            let mut out = vec![0; reference.len()];
            let mut src = masks(&hashes, p);
            mining::merge_masks(&src, p, &mut out, |x| x).unwrap();
            assert_eq!(out, reference);
            if p != 32 {
                src[0] = 1u32 << p;
                assert!(mining::merge_masks(&src, p, &mut out, |x| x).is_err());
            }
            assert!(mining::merge_masks(&src[1..], p, &mut out, |x| x).is_err());
        }
    }

    #[test]
    fn no_duplicate_or_stale_handoff() {
        let sink = Sink::new();
        let epoch = JobEpoch::default();
        assert_eq!(sink.publish(&epoch, 0, 0, &[7]).unwrap(), 3);
        assert!(sink.publish(&epoch, 0, 0, &[7]).is_err());
        epoch.cancel();
        assert!(sink.publish(&epoch, 0, 32, &[7]).is_err());
        assert_eq!(sink.publish(&JobEpoch::default(), 1, 0, &[5]).unwrap(), 2);
        sink.close().unwrap();
    }

    #[test]
    fn cancellation_percentiles_and_input_boundaries() {
        let t: [u64; 100] = std::array::from_fn(|i| 100 - i as u64);
        assert_eq!((pct(t, 50), pct(t, 95)), (50, 95));
        assert!(work(&header(0), u32::MAX - 31, 32).is_ok());
        assert!(work(&header(0), u32::MAX - 30, 32).is_err());
        assert!(work(&header(0), 0, 33).is_err());
        assert_ne!(header(0), header(1));
    }
}
