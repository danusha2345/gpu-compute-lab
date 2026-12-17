// SPDX-License-Identifier: GPL-2.0-only
//! One cold CUDA Driver API context per invocation, no warm-up copies.
//! rustc --edition 2024 -O -D warnings lab/ce-cuda.rs -o ce-cuda -l cuda
//! rustc --edition 2024 --test -D warnings lab/ce-cuda.rs -o ce-cuda-test
#[cfg_attr(test, allow(dead_code))]
#[path = "../src/identity.rs"]
mod identity;
#[path = "../kernel/ce_workload.rs"]
mod workload;

use std::time::{Duration, Instant};
use workload::Span;

type Result<T> = std::result::Result<T, String>;
const SIZE: usize = 4096;
const INITIAL: u8 = 0xa5;
type Page = [u8; SIZE];

struct Trial {
    pci: String,
    step: u32,
    id: u32,
    jobs: usize,
    depth: usize,
}

impl Trial {
    fn parse(args: &[String]) -> Result<Self> {
        let [pci, step, id] = args else {
            return Err("usage: ce-cuda dddd:bb:dd.f 18..29 trial".into());
        };
        let pci = identity::canonical_pci(pci)?;
        let (step, jobs, depth) = match step.as_str() {
            "18" => (18, 2, 1),
            "19" => (19, 16, 1),
            "20" => (20, 1040, 1),
            "21" => (21, 2, 2),
            "22" => (22, 16, 8),
            "23" => (23, 1040, 8),
            "24" => (24, 1040, 7),
            "25" => (25, 2, 2),
            "26" => (26, 16, 4),
            "27" => (27, 128, 4),
            "28" => (28, 1040, 3),
            "29" => (29, 128, 4),
            _ => return Err("expected step 18..29".into()),
        };
        let id = id.parse::<u32>().map_err(|_| "invalid trial number")?;
        if id == 0 {
            return Err("expected positive trial number".into());
        }
        Ok(Self {
            pci,
            step,
            id,
            jobs,
            depth,
        })
    }

    fn lane_bytes(&self) -> usize {
        match self.step {
            25 | 26 => 2 * SIZE,
            27..=29 => 16 * SIZE,
            _ => SIZE,
        }
    }

    fn span(&self, seq: usize) -> Result<Span> {
        if self.step < 25 {
            return Ok(Span::new(self.jobs, seq));
        }
        let s = Span::wide(self.step as usize, seq).ok_or("missing wide span")?;
        if s.len == 0
            || s.len > self.lane_bytes()
            || s.src.max(s.mid).max(s.dst) > self.lane_bytes() - s.len
        {
            return Err(format!("invalid wide span at job {seq}"));
        }
        Ok(s)
    }

    fn line(&self, stats: &Stats) -> String {
        let batch = if self.depth == 1 {
            String::new()
        } else {
            format!(
                "depth={} groups={} ",
                self.depth,
                self.jobs.div_ceil(self.depth)
            )
        };
        format!(
            "CUDA_CE pci={} step={} trial={} jobs={} payload={} checked={} {batch}readback={} wait_ns={} elapsed_ns={} rc=0",
            self.pci,
            self.step,
            self.id,
            self.jobs,
            stats.payload,
            self.jobs * self.lane_bytes(),
            self.depth * self.lane_bytes(),
            stats.wait.as_nanos(),
            stats.elapsed.as_nanos()
        )
    }
}

struct Stats {
    payload: usize,
    wait: Duration,
    elapsed: Duration,
}

// channel_stage::live_probe and pattern. CUDA hides the DMA page, so use
// the same fixed page key as ce_stream_tests and a per-trial sequence tag.
fn pattern(tag: u32, word: usize) -> [u8; 8] {
    const KEY: u64 = (1 << 63) | ((0x1234_5670_0000u64 / 4096) << 9);
    let shift = if word & 1 == 0 { 31 } else { 9 };
    // Job::source in kernel/ce_stream.rs salts each virtual page separately.
    // Use the same arithmetic on the control path with the fixed DMA seed.
    const MIX: u64 = 0x9e37_79b9_7f4a_7c15;
    let key = (KEY ^ (u64::from(tag) << shift)) | (word & 511) as u64;
    let page = ((word >> 9) as u64).wrapping_mul(MIX);
    (0x7142_31d5_0000_0000 ^ key.wrapping_mul(MIX).rotate_left(23) ^ page).to_le_bytes()
}

fn prepare(src: &mut [u8], dst: &mut [u8], span: Span, tag: u32) {
    for (i, chunk) in src.chunks_exact_mut(8).enumerate() {
        chunk.copy_from_slice(&pattern(tag, i));
    }
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = !s;
    }
    // Inside the copy range even the single byte at a shifted offset
    // must differ from the expected completion before either DMA starts.
    for (d, &s) in dst[span.dst..span.dst + span.len]
        .iter_mut()
        .zip(&src[span.src..])
    {
        *d = !s;
    }
}

fn verify(src: &[u8], dst: &[u8], span: Span, tag: u32) -> bool {
    let end = span.dst + span.len;
    let guarded = |from: usize, to: usize| {
        dst[from..to]
            .iter()
            .zip(&src[from..to])
            .all(|(&d, &s)| d == !s)
    };
    src.chunks_exact(8)
        .enumerate()
        .all(|(i, data)| data == pattern(tag, i))
        && guarded(0, span.dst)
        && dst[span.dst..end] == src[span.src..span.src + span.len]
        && guarded(end, dst.len())
}

trait Engine {
    fn roundtrip(&mut self, src: &[u8], mid: usize, dst: &mut [u8]) -> Result<()>;
    fn readback(&mut self, dst: &mut [u8]) -> Result<()>;
}

fn measure(t: &Trial, src: &mut Page, dst: &mut Page, engine: &mut impl Engine) -> Result<Stats> {
    let first_tag = (t.id.wrapping_mul(0x9e37_79b9) & 0x7ffe_ffff).max(1);
    let mut payload = 0;
    let mut wait = Duration::ZERO;
    let mut first = None;
    for seq in 0..t.jobs {
        let span = Span::new(t.jobs, seq);
        if span.len == 0 || span.mid.checked_add(span.len).is_none_or(|end| end > SIZE) {
            return Err("invalid VRAM span".into());
        }
        let tag = first_tag + seq as u32;
        prepare(src, dst, span, tag);
        let input = &src[span.src..span.src + span.len];
        let output = &mut dst[span.dst..span.dst + span.len];
        let start = Instant::now();
        engine.roundtrip(input, span.mid, output)?;
        let stop = Instant::now();
        first.get_or_insert(start);
        wait += stop.duration_since(start);
        payload += span.len;
        if !verify(src, dst, span, tag) {
            return Err(format!("host verification failed at job {seq}"));
        }
    }
    let elapsed = first.ok_or("empty workload")?.elapsed();
    // Every profile ends with a complete page. Poison the destination so
    // an omitted final DtoH cannot pass on the last job's existing bytes.
    for byte in dst.iter_mut() {
        *byte = !*byte;
    }
    engine.readback(dst)?;
    if dst != src {
        return Err("final VRAM readback mismatch".into());
    }
    Ok(Stats {
        payload,
        wait,
        elapsed,
    })
}

trait BatchEngine: Engine {
    fn initialize(&mut self, bytes: usize) -> Result<()>;
    fn batch(&mut self, src: &[u8], dst: &mut [u8], spans: &[Span], width: usize) -> Result<()>;
}

// Replay the writes outside both timing windows. The expected bytes never
// come from the host DMA buffers. Partial writes preserve earlier data,
// including the lanes omitted from the final short group.
fn expected_vram(t: &Trial, first_tag: u32) -> Result<Vec<u8>> {
    let width = t.lane_bytes();
    let mut image = vec![INITIAL; t.depth * width];
    for seq in 0..t.jobs {
        let s = t.span(seq)?;
        let start = (seq % t.depth) * width + s.mid;
        for (i, dst) in image[start..start + s.len].iter_mut().enumerate() {
            let offset = s.src + i;
            *dst = pattern(first_tag + seq as u32, offset / 8)[offset % 8];
        }
    }
    Ok(image)
}

fn measure_batch(
    t: &Trial,
    src: &mut [u8],
    dst: &mut [u8],
    engine: &mut impl BatchEngine,
) -> Result<Stats> {
    let depth = t.depth;
    let width = t.lane_bytes();
    if !(2..=8).contains(&depth)
        || t.jobs < depth
        || src.len() != depth * width
        || dst.len() != src.len()
    {
        return Err("invalid batch layout".into());
    }
    let first_tag = (t.id.wrapping_mul(0x9e37_79b9) & 0x7ffe_ffff).max(1);
    let mut payload = 0;
    let mut wait = Duration::ZERO;
    let mut first = None;
    let mut spans = vec![t.span(0)?; depth];
    engine.initialize(depth * width)?;
    for base in (0..t.jobs).step_by(depth) {
        let count = depth.min(t.jobs - base);
        for (lane, slot) in spans.iter_mut().take(count).enumerate() {
            let seq = base + lane;
            let span = t.span(seq)?;
            *slot = span;
            let bytes = lane * width..(lane + 1) * width;
            prepare(
                &mut src[bytes.clone()],
                &mut dst[bytes],
                span,
                first_tag + seq as u32,
            );
            payload += span.len;
        }
        let start = Instant::now();
        engine.batch(
            &src[..count * width],
            &mut dst[..count * width],
            &spans[..count],
            width,
        )?;
        let stop = Instant::now();
        first.get_or_insert(start);
        wait += stop.duration_since(start);
        // Also verify that inactive lanes retained their previous contents.
        for (lane, &span) in spans.iter().enumerate() {
            let seq = if lane < count {
                base + lane
            } else {
                base + lane - depth
            };
            let bytes = lane * width..(lane + 1) * width;
            if !verify(
                &src[bytes.clone()],
                &dst[bytes],
                span,
                first_tag + seq as u32,
            ) {
                return Err(format!(
                    "host verification failed at job {seq}, lane {lane}"
                ));
            }
        }
    }
    let elapsed = first.ok_or("empty workload")?.elapsed();
    let expected = expected_vram(t, first_tag)?;
    for (out, &byte) in dst.iter_mut().zip(&expected) {
        *out = !byte;
    }
    engine.readback(dst)?;
    if dst != expected {
        return Err("final batched VRAM readback mismatch".into());
    }
    Ok(Stats {
        payload,
        wait,
        elapsed,
    })
}

#[cfg(not(test))]
mod cuda {
    use super::*;
    use std::ffi::{CStr, CString, c_char, c_void};
    use std::ptr::null_mut;

    type Handle = *mut c_void;
    const CU_CTX_SCHED_SPIN: u32 = 1;
    const CU_STREAM_NON_BLOCKING: u32 = 1;

    unsafe extern "C" {
        fn cuInit(flags: u32) -> i32;
        fn cuDeviceGetByPCIBusId(dev: *mut i32, pci: *const c_char) -> i32;
        fn cuDeviceGetPCIBusId(pci: *mut c_char, len: i32, dev: i32) -> i32;
        fn cuCtxCreate_v2(ctx: *mut Handle, flags: u32, dev: i32) -> i32;
        fn cuCtxDestroy_v2(ctx: Handle) -> i32;
        fn cuCtxSynchronize() -> i32;
        fn cuStreamCreate(stream: *mut Handle, flags: u32) -> i32;
        fn cuStreamDestroy_v2(stream: Handle) -> i32;
        fn cuStreamSynchronize(stream: Handle) -> i32;
        fn cuMemHostAlloc(out: *mut Handle, bytes: usize, flags: u32) -> i32;
        fn cuMemFreeHost(ptr: Handle) -> i32;
        fn cuMemAlloc_v2(out: *mut u64, bytes: usize) -> i32;
        fn cuMemsetD8_v2(dst: u64, value: u8, count: usize) -> i32;
        fn cuMemFree_v2(ptr: u64) -> i32;
        fn cuMemcpyHtoDAsync_v2(dst: u64, src: *const c_void, len: usize, stream: Handle) -> i32;
        fn cuMemcpyDtoHAsync_v2(dst: Handle, src: u64, len: usize, stream: Handle) -> i32;
        fn cuMemcpyDtoH_v2(dst: Handle, src: u64, len: usize) -> i32;
    }

    fn check(name: &str, rc: i32) -> Result<()> {
        if rc == 0 {
            Ok(())
        } else {
            Err(format!("{name} failed (CUDA {rc})"))
        }
    }

    struct Stream {
        handle: Handle,
        local: u64,
    }

    impl Stream {
        // All spans must be in bounds. Keep the two pinned buffers and
        // device allocation untouched until the stream drains.
        unsafe fn enqueue(&self, src: &[u8], mid: usize, dst: &mut [u8]) -> Result<()> {
            let addr = self.local + mid as u64;
            unsafe {
                check(
                    "cuMemcpyHtoDAsync",
                    cuMemcpyHtoDAsync_v2(addr, src.as_ptr().cast(), src.len(), self.handle),
                )?;
                check(
                    "cuMemcpyDtoHAsync",
                    cuMemcpyDtoHAsync_v2(dst.as_mut_ptr().cast(), addr, dst.len(), self.handle),
                )
            }
        }
    }

    impl Engine for Stream {
        fn roundtrip(&mut self, src: &[u8], mid: usize, dst: &mut [u8]) -> Result<()> {
            // SAFETY: measure uses bounded spans of two distinct pinned pages.
            unsafe {
                self.enqueue(src, mid, dst)?;
                check("cuStreamSynchronize", cuStreamSynchronize(self.handle))
            }
        }
        fn readback(&mut self, dst: &mut [u8]) -> Result<()> {
            // SAFETY: all jobs have synchronized. Read the entire allocation.
            unsafe {
                check(
                    "cuMemcpyDtoH",
                    cuMemcpyDtoH_v2(dst.as_mut_ptr().cast(), self.local, dst.len()),
                )
            }
        }
    }

    impl BatchEngine for Stream {
        fn initialize(&mut self, bytes: usize) -> Result<()> {
            // The default stream need not order a nonblocking stream.
            // Finish this one initialization before starting the timer.
            unsafe {
                check("cuMemsetD8", cuMemsetD8_v2(self.local, INITIAL, bytes))?;
                check("cuCtxSynchronize", cuCtxSynchronize())
            }
        }

        fn batch(
            &mut self,
            src: &[u8],
            dst: &mut [u8],
            spans: &[Span],
            width: usize,
        ) -> Result<()> {
            // SAFETY: one disjoint pinned buffer pair per lane, with a matching
            // VRAM extent. All references remain live through the common sync.
            let pairs = src.chunks_exact(width).zip(dst.chunks_exact_mut(width));
            for (lane, ((input, output), s)) in pairs.zip(spans).enumerate() {
                unsafe {
                    self.enqueue(
                        &input[s.src..s.src + s.len],
                        lane * width + s.mid,
                        &mut output[s.dst..s.dst + s.len],
                    )?;
                }
            }
            unsafe { check("cuStreamSynchronize", cuStreamSynchronize(self.handle)) }
        }
    }

    pub(super) fn run(t: &Trial) -> Result<Stats> {
        identity::require_pci(Some(&t.pci))?;
        identity::verify(&t.pci, None)?;
        let pci = CString::new(t.pci.as_bytes()).map_err(|_| "invalid PCI address")?;
        let mut dev = -1;
        let mut bus = [0u8; 32];
        let mut ctx = null_mut();
        // SAFETY: fixed-size outputs, validated BDF and live C string.
        unsafe {
            check("cuInit", cuInit(0))?;
            check(
                "cuDeviceGetByPCIBusId",
                cuDeviceGetByPCIBusId(&mut dev, pci.as_ptr()),
            )?;
            check(
                "cuDeviceGetPCIBusId",
                cuDeviceGetPCIBusId(bus.as_mut_ptr().cast(), bus.len() as i32, dev),
            )?;
            let actual = CStr::from_bytes_until_nul(&bus)
                .map_err(|_| "missing PCI address")?
                .to_str()
                .map_err(|_| "invalid CUDA PCI address")?;
            identity::check_pin(&t.pci, Some(actual))?;
            check(
                "cuCtxCreate",
                cuCtxCreate_v2(&mut ctx, CU_CTX_SCHED_SPIN, dev),
            )?;
        }
        let mut stream = Stream {
            handle: null_mut(),
            local: 0,
        };
        let mut hosts = [null_mut(); 2];
        // SAFETY: all calls use the newly created context on this thread.
        // A failed setup or transfer takes the same cleanup path as success.
        let result = unsafe {
            (|| {
                check(
                    "cuStreamCreate",
                    cuStreamCreate(&mut stream.handle, CU_STREAM_NON_BLOCKING),
                )?;
                let bytes = t.lane_bytes() * t.depth;
                check("cuMemAlloc", cuMemAlloc_v2(&mut stream.local, bytes))?;
                for host in &mut hosts {
                    check("cuMemHostAlloc", cuMemHostAlloc(host, bytes, 0))?;
                    host.cast::<u8>().write_bytes(0, bytes);
                }
                let [a, b] = hosts;
                if t.depth == 1 {
                    measure(
                        t,
                        &mut *a.cast::<Page>(),
                        &mut *b.cast::<Page>(),
                        &mut stream,
                    )
                } else {
                    measure_batch(
                        t,
                        std::slice::from_raw_parts_mut(a.cast::<u8>(), bytes),
                        std::slice::from_raw_parts_mut(b.cast::<u8>(), bytes),
                        &mut stream,
                    )
                }
            })()
        };
        // If a submission failed, the preceding copy might still be pending.
        // Do not free its storage independently when draining also fails.
        let mut cleanup = Ok(());
        unsafe {
            if result.is_err() && !stream.handle.is_null() {
                cleanup = check(
                    "drain",
                    if t.depth > 1 {
                        cuCtxSynchronize()
                    } else {
                        cuStreamSynchronize(stream.handle)
                    },
                );
            }
            if cleanup.is_ok() {
                for host in hosts.into_iter().rev().filter(|h| !h.is_null()) {
                    cleanup = cleanup.and(check("cuMemFreeHost", cuMemFreeHost(host)));
                }
                if stream.local != 0 {
                    cleanup = cleanup.and(check("cuMemFree", cuMemFree_v2(stream.local)));
                }
                if !stream.handle.is_null() {
                    cleanup =
                        cleanup.and(check("cuStreamDestroy", cuStreamDestroy_v2(stream.handle)));
                }
            }
            cleanup = cleanup.and(check("cuCtxDestroy", cuCtxDestroy_v2(ctx)));
        }
        match (result, cleanup) {
            (Err(e), Err(c)) => Err(format!("{e}, cleanup failed: {c}")),
            (_, Err(c)) => Err(c),
            (r, Ok(())) => r,
        }
    }
}

#[cfg(not(test))]
fn main() -> Result<()> {
    let t = Trial::parse(&std::env::args().skip(1).collect::<Vec<_>>())?;
    let stats = cuda::run(&t)?;
    println!("{}", t.line(&stats));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Replay<'a> {
        local: Vec<u8>,
        trial: &'a Trial,
        done: usize,
        groups: Vec<usize>,
        corrupt_read: Option<usize>,
        read: bool,
        skip_one: bool,
        omit_read: bool,
    }

    impl<'a> Replay<'a> {
        fn new(trial: &'a Trial) -> Self {
            Self {
                local: vec![0; SIZE],
                trial,
                done: 0,
                groups: Vec::new(),
                corrupt_read: None,
                read: false,
                skip_one: false,
                omit_read: false,
            }
        }
    }

    impl Engine for Replay<'_> {
        fn roundtrip(&mut self, src: &[u8], mid: usize, dst: &mut [u8]) -> Result<()> {
            assert!(!self.read);
            let span = self.trial.span(self.done).unwrap();
            let lane = self.done % self.trial.depth;
            assert_eq!(
                (src.len(), mid, dst.len()),
                (
                    span.len,
                    lane * self.trial.lane_bytes() + span.mid,
                    span.len
                )
            );
            assert!(src.iter().zip(dst.iter()).all(|(&s, &d)| s == !d));
            self.done += 1;
            let vram = &mut self.local[mid..mid + span.len];
            vram.copy_from_slice(src);
            if !(self.skip_one && span.len == 1) {
                dst.copy_from_slice(vram);
            }
            Ok(())
        }

        fn readback(&mut self, dst: &mut [u8]) -> Result<()> {
            assert!(!self.read);
            assert_eq!(self.done, self.trial.jobs);
            self.read = true;
            assert_eq!(dst.len(), self.local.len());
            if !self.omit_read {
                dst.copy_from_slice(&self.local);
            }
            if let Some(offset) = self.corrupt_read {
                dst[offset] ^= 1;
            }
            Ok(())
        }
    }

    impl BatchEngine for Replay<'_> {
        fn initialize(&mut self, bytes: usize) -> Result<()> {
            assert_eq!(self.local.len(), SIZE);
            assert_eq!(bytes, self.trial.depth * self.trial.lane_bytes());
            self.local = vec![INITIAL; bytes];
            Ok(())
        }

        fn batch(
            &mut self,
            src: &[u8],
            dst: &mut [u8],
            spans: &[Span],
            width: usize,
        ) -> Result<()> {
            assert_eq!(width, self.trial.lane_bytes());
            let depth = self.trial.depth;
            assert!(self.done.is_multiple_of(depth));
            let count = depth.min(self.trial.jobs - self.done);
            assert_eq!(
                (src.len(), dst.len(), spans.len()),
                (count * width, count * width, count)
            );
            self.groups.push(count);
            for (lane, &span) in spans.iter().enumerate() {
                let s = self.trial.span(self.done).unwrap();
                assert_eq!(span, s);
                let start = lane * width;
                self.roundtrip(
                    &src[start + s.src..start + s.src + s.len],
                    start + s.mid,
                    &mut dst[start + s.dst..start + s.dst + s.len],
                )?;
            }
            Ok(())
        }
    }

    fn trial(step: &str) -> Trial {
        Trial::parse(&["0000:01:00.0".into(), step.into(), "1".into()]).unwrap()
    }

    #[test]
    fn exact_profiles_and_report_without_cuda() {
        for (step, jobs, bytes) in [("18", 2, 8192), ("19", 16, 20465), ("20", 1040, 1330225)] {
            let t = trial(step);
            let mut model = Replay::new(&t);
            assert_eq!(t.jobs, jobs);
            let stats = measure(&t, &mut [0; SIZE], &mut [0; SIZE], &mut model).unwrap();
            assert!(model.read);
            assert!(stats.elapsed >= stats.wait);
            assert_eq!(
                t.line(&stats),
                format!(
                    "CUDA_CE pci=0000:01:00.0 step={step} trial=1 jobs={jobs} payload={bytes} checked={} readback=4096 wait_ns={} elapsed_ns={} rc=0",
                    jobs * 4096,
                    stats.wait.as_nanos(),
                    stats.elapsed.as_nanos()
                )
            );
        }
    }

    #[test]
    fn missing_single_byte_and_stale_final_page_both_fail() {
        let t = trial("19");
        let mut model = Replay::new(&t);
        model.skip_one = true;
        assert!(measure(&t, &mut [0; SIZE], &mut [0; SIZE], &mut model).is_err());
        assert_eq!(model.done, 2);
        assert!(!model.read);
        let mut model = Replay::new(&t);
        model.omit_read = true;
        assert!(measure(&t, &mut [0; SIZE], &mut [0; SIZE], &mut model).is_err());
        assert!(model.read);
    }

    fn replay_batch(t: &Trial, model: &mut Replay<'_>) -> Result<Stats> {
        let mut src = vec![0; t.depth * t.lane_bytes()];
        let mut dst = src.clone();
        measure_batch(t, &mut src, &mut dst, model)
    }

    #[test]
    fn batch_sizes_readback_and_reports_match_all_profiles() {
        for (step, jobs, depth, groups, last, payload, width) in [
            ("21", 2, 2, 1, 2, 8192, 4096),
            ("22", 16, 8, 2, 8, 20465, 4096),
            ("23", 1040, 8, 130, 8, 1330225, 4096),
            ("24", 1040, 7, 149, 4, 1330225, 4096),
            ("25", 2, 2, 1, 2, 8194, 8192),
            ("26", 16, 4, 4, 4, 24565, 8192),
            ("27", 128, 4, 32, 4, 8388608, 65536),
            ("28", 1040, 3, 347, 2, 21632000, 65536),
            ("29", 128, 4, 32, 4, 8388608, 65536),
        ] {
            let t = trial(step);
            assert_eq!((t.jobs, t.depth, t.lane_bytes()), (jobs, depth, width));
            let mut model = Replay::new(&t);
            let stats = replay_batch(&t, &mut model).unwrap();
            assert!(model.read && stats.elapsed >= stats.wait);
            assert_eq!(model.groups.len(), groups);
            assert!(model.groups[..groups - 1].iter().all(|&n| n == depth));
            assert_eq!(model.groups.last(), Some(&last));
            assert_eq!(
                t.line(&stats),
                format!(
                    "CUDA_CE pci=0000:01:00.0 step={step} trial=1 jobs={jobs} payload={payload} checked={} depth={depth} groups={groups} readback={} wait_ns={} elapsed_ns={} rc=0",
                    jobs * width,
                    depth * width,
                    stats.wait.as_nanos(),
                    stats.elapsed.as_nanos()
                )
            );
        }
    }

    #[test]
    fn batch_requires_each_byte_and_a_fresh_full_readback() {
        let t = trial("22");
        let mut model = Replay::new(&t);
        model.skip_one = true;
        assert!(replay_batch(&t, &mut model).is_err());
        assert_eq!(model.groups, [8]);
        assert!(!model.read);
        let mut model = Replay::new(&t);
        model.omit_read = true;
        assert!(replay_batch(&t, &mut model).is_err());
        assert!(model.read);
        // Lane one sees two short writes. Most of it must remain untouched.
        assert_eq!(model.local[SIZE], INITIAL);
        for offset in [0, SIZE, 8 * SIZE - 1] {
            let mut model = Replay::new(&t);
            model.corrupt_read = Some(offset);
            assert!(replay_batch(&t, &mut model).is_err());
            assert!(model.read);
        }
        let mut model = Replay::new(&t);
        assert!(measure_batch(&t, &mut [0; SIZE], &mut [0; SIZE], &mut model).is_err());
        assert_eq!(model.done, 0);
    }

    #[test]
    fn wide_control_has_distinct_pages_and_detects_boundary_corruption() {
        let t = trial("25");
        let span = t.span(1).unwrap();
        let mut src = vec![0; t.lane_bytes()];
        let mut dst = src.clone();
        prepare(&mut src, &mut dst, span, 45);
        assert_ne!(src[..4096], src[4096..]);
        dst[span.dst..span.dst + span.len].copy_from_slice(&src[span.src..span.src + span.len]);
        assert!(verify(&src, &dst, span, 45));
        for i in [0, 4095, 4096, 4097, 8191] {
            dst[i] ^= 1;
            assert!(!verify(&src, &dst, span, 45));
            dst[i] ^= 1;
        }
        let mut model = Replay::new(&t);
        model.corrupt_read = Some(2 * 8192 - 1);
        assert!(replay_batch(&t, &mut model).is_err());
        assert!(model.read);
        let t = trial("26");
        let mut model = Replay::new(&t);
        model.skip_one = true;
        assert!(replay_batch(&t, &mut model).is_err());
        assert_eq!(model.groups, [4]);
    }

    #[test]
    fn full_wide_steps_have_identical_cuda_geometry_and_spans() {
        let a = trial("27");
        let b = trial("29");
        assert_eq!(
            (a.jobs, a.depth, a.lane_bytes()),
            (b.jobs, b.depth, b.lane_bytes())
        );
        for seq in 0..a.jobs {
            assert_eq!(a.span(seq).unwrap(), b.span(seq).unwrap());
        }
        assert!(a.span(a.jobs).is_err());
        assert!(b.span(b.jobs).is_err());
    }

    #[test]
    fn check_both_guards_and_source_even_outside_the_copy() {
        let (mut src, mut dst) = ([0; SIZE], [0; SIZE]);
        let s = Span::new(16, 1);
        prepare(&mut src, &mut dst, s, 9);
        dst[s.dst] = src[s.src];
        assert!(verify(&src, &dst, s, 9));
        for index in [0, s.dst - 1, s.dst + 1, SIZE - 1] {
            dst[index] ^= 1;
            assert!(!verify(&src, &dst, s, 9));
            dst[index] ^= 1;
        }
        src[s.dst] ^= 1;
        assert!(!verify(&src, &dst, s, 9));
    }

    #[test]
    fn reject_invalid_trial_step_or_address_before_driver_init() {
        for args in [
            ["0000:01:00.0", "19", "0"],
            ["0000:01:00.0", "30", "1"],
            ["01:00.0", "18", "1"],
        ] {
            assert!(Trial::parse(&args.map(String::from)).is_err());
        }
    }
}
