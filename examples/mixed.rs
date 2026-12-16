//! Independent Vulkan instances, one PCI pin. No external work or network.
#[path = "support/clients.rs"]
mod clients;
#[path = "support/foreground.rs"]
mod foreground;
use gpu_compute_lab::vulkan::Arena;
use sha2::{Digest, Sha256};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
const WIDTH: usize = 640;
const HEIGHT: usize = 360;
const PIXELS: usize = WIDTH * HEIGHT;
const NONCES: usize = 32768;
const WARM: usize = 6;
const ROUNDS: usize = 108;
const TARGET: [u8; 32] = [3; 32];
const HEADER: [u8; 76] = {
    let mut bytes = [0; 76];
    let mut i = 0;
    while i < 76 {
        bytes[i] = (i * 29 + 7) as u8;
        i += 1;
    }
    bytes
};

fn frame(seed: usize) -> Vec<u8> {
    let mut state = 0x1eaf_0000u32 + seed as u32;
    let mut pixels = vec![0; 4 * PIXELS];
    for rgba in pixels.as_chunks_mut::<4>().0 {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        *rgba = state.to_le_bytes();
    }
    pixels
}

// Independent separable CPU reference. Keep exact horizontal sums; only
// round once, after the vertical pass. Alpha comes from the centre.
fn blur(pixels: &[u8], width: usize) -> Vec<u8> {
    let (src, tail) = pixels.as_chunks::<4>();
    assert!(tail.is_empty() && width > 0 && src.len().is_multiple_of(width));
    let mut sums = vec![[0u16; 3]; src.len()];
    for (row, temp) in src.chunks_exact(width).zip(sums.chunks_exact_mut(width)) {
        for (x, sum) in temp.iter_mut().enumerate() {
            for (c, v) in sum.iter_mut().enumerate() {
                *v = u16::from(row[x.saturating_sub(1)][c])
                    + u16::from(row[x][c])
                    + u16::from(row[(x + 1).min(width - 1)][c]);
            }
        }
    }
    let mut out = pixels.to_vec();
    for (i, p) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let up = i.checked_sub(width).unwrap_or(i);
        let down = if i + width < src.len() { i + width } else { i };
        for (c, v) in p[..3].iter_mut().enumerate() {
            *v = ((sums[up][c] + sums[i][c] + sums[down][c] + 4) / 9) as u8;
        }
    }
    out
}

fn hash_table() -> [u8; 1024] {
    let mut job = [0; 1024];
    job[..76].copy_from_slice(&HEADER);
    job[76..80].copy_from_slice(&(NONCES as u32).to_be_bytes());
    job[80..112].copy_from_slice(&TARGET);
    for word in job.as_chunks_mut::<4>().0 {
        word.reverse();
    }
    job
}

fn hashes(base: u32) -> Result<Vec<u8>> {
    base.checked_add(NONCES as u32 - 1)
        .ok_or("nonce range wraps")?;
    let mut header = [0; 80];
    header[..76].copy_from_slice(&HEADER);
    let mut bytes = Vec::with_capacity(NONCES * 36);
    for i in 0..NONCES {
        header[76..].copy_from_slice(&(base + i as u32).to_le_bytes());
        let mut value: [u8; 32] = Sha256::digest(Sha256::digest(header)).into();
        value.reverse();
        let hit = value <= TARGET;
        for word in value.as_chunks_mut::<4>().0 {
            word.reverse();
        }
        bytes.extend_from_slice(&value);
        bytes.extend_from_slice(&u32::from(hit).to_le_bytes());
    }
    Ok(bytes)
}

#[derive(Clone, Copy)]
struct Window {
    start: Instant,
    end: Instant,
}

impl Window {
    fn len(self) -> u64 {
        (self.end - self.start).as_nanos() as u64
    }
    fn overlap(self, other: Self) -> u64 {
        self.end
            .min(other.end)
            .saturating_duration_since(self.start.max(other.start))
            .as_nanos() as u64
    }
    fn span(self, other: Self) -> u64 {
        (self.end.max(other.end) - self.start.min(other.start)).as_nanos() as u64
    }
}

struct Sample {
    total: Window,
    dispatch: Window,
}
struct Engine {
    arena: Arena,
    buffers: [u64; 3],
    kernel: u64,
    words: usize,
}

impl Engine {
    fn new(device: &str, image: bool) -> Result<Self> {
        let arena = if device == "--software" {
            Arena::software()?
        } else {
            Arena::open(device)?
        };
        Self::with_arena(arena, image)
    }

    fn with_arena(mut arena: Arena, image: bool) -> Result<Self> {
        let (words, shader, table) = if image {
            let mut shape = [0; 1024];
            shape[..4].copy_from_slice(&(WIDTH as u32).to_le_bytes());
            shape[4..8].copy_from_slice(&(HEIGHT as u32).to_le_bytes());
            (PIXELS, &include_bytes!("shaders/mixed_blur.spv")[..], shape)
        } else {
            (
                NONCES * 9,
                &include_bytes!("shaders/full_pow.spv")[..],
                hash_table(),
            )
        };
        let (code, tail) = shader.as_chunks::<4>();
        if !tail.is_empty() {
            return Err("unaligned SPIR-V".into());
        }
        let code: Vec<_> = code.iter().copied().map(u32::from_le_bytes).collect();
        // SAFETY: both checked-in Vulkan 1.1 kernels use the Arena ABI, local
        // size ID 0 and guard i<n. Blur bounds both dimensions before clamping
        // reads and writes only dst[i]. SHA reads src[0] and writes disjoint
        // 9-word records with i<n/9. All table accesses are below 28.
        let kernel = unsafe { arena.create_kernel(&code, 128)? };
        let buffers = [
            arena.alloc(words * 4)?,
            arena.alloc(words * 4)?,
            arena.alloc(1024)?,
        ];
        arena.write(buffers[2], 0, &table)?;
        Ok(Self {
            arena,
            buffers,
            kernel,
            words,
        })
    }

    fn run(&mut self, input: &[u8], output: &mut [u8]) -> Result<Sample> {
        let before = self.arena.submissions();
        let start = Instant::now();
        self.arena.write(self.buffers[0], 0, input)?;
        let begin = Instant::now();
        self.arena
            .dispatch(self.kernel, self.buffers, self.words as u32)?;
        let finish = Instant::now();
        self.arena.read(self.buffers[1], 0, output)?;
        let end = Instant::now();
        if self.arena.submissions() - before != 3 || end <= start {
            return Err("expected one upload, dispatch and readback".into());
        }
        Ok(Sample {
            total: Window { start, end },
            dispatch: Window {
                start: begin,
                end: finish,
            },
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Image,
    Hash,
    Joint,
}

// All six orderings occur equally often in both warm-up and measured rounds.
fn order(round: usize) -> [Mode; 3] {
    use Mode::*;
    [
        [Image, Hash, Joint],
        [Image, Joint, Hash],
        [Hash, Image, Joint],
        [Hash, Joint, Image],
        [Joint, Hash, Image],
        [Joint, Image, Hash],
    ][round % 6]
}

#[derive(Default)]
struct Series {
    solo: Vec<Sample>,
    joint: Vec<Sample>,
}

fn record(
    data: &mut Series,
    mode: Mode,
    sample: Sample,
    warm: bool,
    expected: &[u8],
    actual: &[u8],
) -> Result<()> {
    if actual != expected {
        let i = expected
            .iter()
            .zip(actual)
            .position(|(a, b)| a != b)
            .unwrap_or(actual.len());
        return Err(format!("readback differs at byte {i}"));
    }
    if !warm {
        if mode == Mode::Joint {
            data.joint.push(sample);
        } else {
            data.solo.push(sample);
        }
    }
    Ok(())
}

fn measure(mut image: Engine, mut sha: Engine) -> Result<(Series, Series)> {
    thread::scope(|scope| {
        // A zero-capacity channel hands work to a waiting thread. No barrier
        // remains to block after either side fails. Validate only after both
        // calls return, so the CPU oracle cannot overlap the other worker.
        let (start, requests) = mpsc::sync_channel::<(u32, Vec<u8>)>(0);
        let (done, replies) = mpsc::channel();
        let worker = thread::Builder::new()
            .spawn_scoped(scope, move || {
                while let Ok((base, mut bytes)) = requests.recv() {
                    let result = sha.run(&base.to_le_bytes(), &mut bytes);
                    if done.send((result, bytes)).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let mut app = Series::default();
        let mut compute = Series::default();
        let mut pixels = vec![0; 4 * PIXELS];
        let mut digests = vec![0; 36 * NONCES];
        for i in 0..WARM + ROUNDS {
            let input = frame(i);
            let reference = blur(&input, WIDTH);
            let base = u32::try_from(i * NONCES).map_err(|_| "nonce base overflow")?;
            let expected = hashes(base)?;
            for mode in order(i) {
                let run_hash = mode != Mode::Image;
                if run_hash {
                    start
                        .send((base, std::mem::take(&mut digests)))
                        .map_err(|_| "SHA worker exited")?;
                }
                let sample = if mode != Mode::Hash {
                    Some(image.run(&input, &mut pixels)?)
                } else {
                    None
                };
                if run_hash {
                    let (result, out) = replies
                        .recv_timeout(Duration::from_secs(30))
                        .map_err(|e| format!("SHA worker: {e}"))?;
                    digests = out;
                    record(&mut compute, mode, result?, i < WARM, &expected, &digests)
                        .map_err(|e| format!("SHA round {i}: {e}"))?;
                }
                if let Some(sample) = sample {
                    record(&mut app, mode, sample, i < WARM, &reference, &pixels)
                        .map_err(|e| format!("blur round {i}: {e}"))?;
                }
            }
        }
        drop(start);
        worker.join().map_err(|_| "SHA worker panicked")?;
        Ok((app, compute))
    })
}

fn quantile(ns: &[u64], pct: usize) -> u64 {
    let mut sorted = ns.to_vec();
    sorted.sort_unstable();
    sorted[(pct * ns.len()).div_ceil(100) - 1]
}

fn raw(ns: &[u64]) -> String {
    format!("{ns:?}").replace(' ', "")
}

fn print_series(task: &str, data: &Series, units: usize, bytes: usize, common: u64) -> f64 {
    let mut p95s = [0.0; 2];
    for (k, (mode, samples)) in [("solo", &data.solo), ("joint", &data.joint)]
        .into_iter()
        .enumerate()
    {
        let ns: Vec<_> = samples.iter().map(|s| s.total.len()).collect();
        let active: u64 = ns.iter().sum();
        let wall = if k == 0 { active } else { common };
        let p95 = quantile(&ns, 95);
        p95s[k] = p95 as f64;
        println!(
            "MIXED task={task} mode={mode} samples={ROUNDS} submissions={} units={} bytes={} active_ns={active} wall_ns={wall} units_per_s={:.2} active_units_per_s={:.2} p50_ns={} p95_ns={p95} p99_ns={} samples_ns={}",
            3 * ROUNDS,
            units * ROUNDS,
            bytes * ROUNDS,
            (units * ROUNDS) as f64 * 1e9 / wall as f64,
            (units * ROUNDS) as f64 * 1e9 / active as f64,
            quantile(&ns, 50),
            quantile(&ns, 99),
            raw(&ns)
        );
    }
    p95s[1] / p95s[0]
}

fn report(device: &str, app: Series, sha: Series) -> Result<()> {
    if [&app.solo, &app.joint, &sha.solo, &sha.joint]
        .iter()
        .any(|s| s.len() != ROUNDS)
    {
        return Err("incomplete workload".into());
    }
    let mut host = Vec::new();
    let mut calls = Vec::new();
    let mut wall = Vec::new();
    for (a, s) in app.joint.iter().zip(&sha.joint) {
        host.push(a.total.overlap(s.total));
        calls.push(a.dispatch.overlap(s.dispatch));
        wall.push(a.total.span(s.total));
    }
    let windows = host.iter().filter(|&&v| v > 0).count();
    let call_windows = calls.iter().filter(|&&v| v > 0).count();
    let common: u64 = wall.iter().sum();
    let app95 = print_series("blur", &app, PIXELS, 8 * PIXELS, common);
    let sha95 = print_series("sha256d", &sha, NONCES, 4 + 36 * NONCES, common);
    println!(
        "OVERLAP mixed host_windows={windows} dispatch_windows={call_windows} host_ns={} dispatch_ns={} wall_ns={common} host_samples_ns={} dispatch_samples_ns={} wall_samples_ns={}",
        host.iter().sum::<u64>(),
        calls.iter().sum::<u64>(),
        raw(&host),
        raw(&calls),
        raw(&wall)
    );
    if windows < ROUNDS / 2 {
        return Err("fewer than half of the joint host operations overlapped".into());
    }
    let target = if device == "--software" {
        "software"
    } else {
        device
    };
    println!(
        "PASS mixed target={target} instances=2 warmup={WARM} rounds={ROUNDS} width={WIDTH} height={HEIGHT} nonces_per_round={NONCES} host_windows={windows} dispatch_windows={call_windows} blur_p95_ratio={app95:.4} sha_p95_ratio={sha95:.4} wall_ns={common} verified=all"
    );
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [flag, limit, list, options @ .., device] = args.as_slice()
        && flag == "--clients"
    {
        if device != "--software" {
            std::env::var("GCL_REQUIRE_PCI")
                .map_err(|_| "set GCL_REQUIRE_PCI to the target PCI")?;
        }
        return clients::run(device, limit, list, options);
    }
    let (device, priority) = match args.as_slice() {
        [device] => (device, false),
        [flag, device] if flag == "--foreground" => (device, true),
        _ => {
            return Err(
                "usage: mixed [--foreground | --clients LIMIT TASKS [--memory-mib DEVICE CLIENT]] (--software | <PCI>)".into(),
            );
        }
    };
    if device != "--software" {
        std::env::var("GCL_REQUIRE_PCI").map_err(|_| "set GCL_REQUIRE_PCI to the target PCI")?;
    }
    let image = Engine::new(device, true)?;
    let compute = Engine::new(device, false)?;
    if priority {
        return foreground::run(device, image, compute);
    }
    let (app, sha) = measure(image, compute)?;
    report(device, app, sha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_filter_clamps_edges_rounds_once_and_keeps_alpha() {
        let px = [37, 8, 90, 27];
        assert_eq!(blur(&px, 1), px);
        let row = [0, 255, 4, 12, 255, 0, 8, 63];
        assert_eq!(blur(&row, 2), [85, 170, 5, 12, 170, 85, 7, 63]);
        assert_eq!(blur(&row, 1), [85, 170, 5, 12, 170, 85, 7, 63]);
        let mut impulse = [0u8; 36];
        impulse[16] = 255;
        let out = blur(&impulse, 3);
        assert!(out.as_chunks::<4>().0.iter().all(|p| *p == [28, 0, 0, 0]));
    }

    #[test]
    fn sha_layout_and_tail() {
        assert!(hashes(u32::MAX).is_err());
        let bytes = hashes(0).unwrap();
        assert_eq!(bytes.len(), NONCES * 36);
        // Independently calculated via Python hashlib on the fixed header.
        let digest = "6773863460c7aaae70b94c15a28ede5c206232aa96d924dbc93a0dcdfe4bbf12";
        for i in 0..32 {
            assert_eq!(
                bytes[i],
                u8::from_str_radix(&digest[i * 2..i * 2 + 2], 16).unwrap()
            );
        }
        assert_eq!(bytes[32..36], [0; 4]);
        assert!(
            bytes
                .as_chunks::<36>()
                .0
                .iter()
                .any(|r| r[32..] == [1, 0, 0, 0])
        );
        assert_eq!(hash_table()[76..80], (NONCES as u32).to_le_bytes());
    }

    #[test]
    fn sorted_quantiles_and_balanced_order() {
        let ns: Vec<_> = (1..=108).rev().collect();
        assert_eq!([50, 95, 99].map(|p| quantile(&ns, p)), [54, 103, 107]);
        for phase in [Mode::Image, Mode::Hash, Mode::Joint] {
            for i in 0..3 {
                assert_eq!(
                    (WARM..WARM + ROUNDS)
                        .filter(|&r| order(r)[i] == phase)
                        .count(),
                    ROUNDS / 3
                );
            }
        }
    }

    #[test]
    fn overlap_and_validation() {
        let now = Instant::now();
        let window = |a, b| Window {
            start: now + Duration::from_nanos(a),
            end: now + Duration::from_nanos(b),
        };
        let a = window(2, 8);
        assert_eq!(a.overlap(window(0, 4)), 2);
        assert_eq!(a.overlap(window(4, 5)), 1);
        assert_eq!(a.overlap(window(8, 10)), 0);
        assert_eq!(a.overlap(window(10, 12)), 0);
        assert_eq!(a.span(window(10, 12)), 10);
        let mut series = Series::default();
        for warm in [false, true] {
            let sample = Sample {
                total: a,
                dispatch: window(3, 5),
            };
            assert!(record(&mut series, Mode::Joint, sample, warm, &[0, 1], &[0, 2]).is_err());
        }
        assert!(series.joint.is_empty());
    }
}
