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
type Page = [u8; SIZE];

struct Trial {
    pci: String,
    step: u32,
    id: u32,
    jobs: usize,
}

impl Trial {
    fn parse(args: &[String]) -> Result<Self> {
        let [pci, step, id] = args else {
            return Err("usage: ce-cuda dddd:bb:dd.f 18|19|20 trial".into());
        };
        let pci = identity::canonical_pci(pci)?;
        let (step, jobs) = match step.as_str() {
            "18" => (18, 2),
            "19" => (19, 16),
            "20" => (20, 1040),
            _ => return Err("expected step 18, 19 or 20".into()),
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
        })
    }

    fn line(&self, stats: &Stats) -> String {
        format!(
            "CUDA_CE pci={} step={} trial={} jobs={} payload={} checked={} readback={SIZE} wait_ns={} elapsed_ns={} rc=0",
            self.pci,
            self.step,
            self.id,
            self.jobs,
            stats.payload,
            self.jobs * SIZE,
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
    let key = (KEY ^ (u64::from(tag) << shift)) | word as u64;
    (0x7142_31d5_0000_0000 ^ key.wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(23)).to_le_bytes()
}

fn prepare(src: &mut Page, dst: &mut Page, span: Span, tag: u32) {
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

fn verify(src: &Page, dst: &Page, span: Span, tag: u32) -> bool {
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
        && guarded(end, SIZE)
}

trait Engine {
    fn roundtrip(&mut self, src: &[u8], mid: usize, dst: &mut [u8]) -> Result<()>;
    fn readback(&mut self, dst: &mut Page) -> Result<()>;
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
        fn cuStreamCreate(stream: *mut Handle, flags: u32) -> i32;
        fn cuStreamDestroy_v2(stream: Handle) -> i32;
        fn cuStreamSynchronize(stream: Handle) -> i32;
        fn cuMemHostAlloc(out: *mut Handle, bytes: usize, flags: u32) -> i32;
        fn cuMemFreeHost(ptr: Handle) -> i32;
        fn cuMemAlloc_v2(out: *mut u64, bytes: usize) -> i32;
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

    impl Engine for Stream {
        fn roundtrip(&mut self, src: &[u8], mid: usize, dst: &mut [u8]) -> Result<()> {
            let addr = self.local + mid as u64;
            // SAFETY: measure uses bounded spans of two distinct pinned pages.
            // The one nonblocking stream orders both transfers and the wait.
            unsafe {
                check(
                    "cuMemcpyHtoDAsync",
                    cuMemcpyHtoDAsync_v2(addr, src.as_ptr().cast(), src.len(), self.handle),
                )?;
                check(
                    "cuMemcpyDtoHAsync",
                    cuMemcpyDtoHAsync_v2(dst.as_mut_ptr().cast(), addr, dst.len(), self.handle),
                )?;
                check("cuStreamSynchronize", cuStreamSynchronize(self.handle))
            }
        }
        fn readback(&mut self, dst: &mut Page) -> Result<()> {
            // SAFETY: all jobs have synchronized. Both allocations span SIZE.
            unsafe {
                check(
                    "cuMemcpyDtoH",
                    cuMemcpyDtoH_v2(dst.as_mut_ptr().cast(), self.local, SIZE),
                )
            }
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
                check("cuMemAlloc", cuMemAlloc_v2(&mut stream.local, SIZE))?;
                for host in &mut hosts {
                    check("cuMemHostAlloc", cuMemHostAlloc(host, SIZE, 0))?;
                    host.cast::<u8>().write_bytes(0, SIZE);
                }
                let [a, b] = hosts;
                measure(
                    t,
                    &mut *a.cast::<Page>(),
                    &mut *b.cast::<Page>(),
                    &mut stream,
                )
            })()
        };
        // If a submission failed, the preceding copy might still be pending.
        // Do not free its storage independently when draining also fails.
        let mut cleanup = Ok(());
        unsafe {
            if result.is_err() && !stream.handle.is_null() {
                cleanup = check("drain", cuStreamSynchronize(stream.handle));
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

    struct Replay {
        local: Page,
        jobs: usize,
        done: usize,
        read: bool,
        skip_one: bool,
        omit_read: bool,
    }

    impl Replay {
        fn new(jobs: usize) -> Self {
            Self {
                local: [0; SIZE],
                jobs,
                done: 0,
                read: false,
                skip_one: false,
                omit_read: false,
            }
        }
    }

    impl Engine for Replay {
        fn roundtrip(&mut self, src: &[u8], mid: usize, dst: &mut [u8]) -> Result<()> {
            assert!(!self.read);
            let span = Span::new(self.jobs, self.done);
            assert_eq!((src.len(), mid, dst.len()), (span.len, span.mid, span.len));
            assert!(src.iter().zip(dst.iter()).all(|(&s, &d)| s == !d));
            self.done += 1;
            let vram = &mut self.local[mid..mid + span.len];
            vram.copy_from_slice(src);
            if !(self.skip_one && span.len == 1) {
                dst.copy_from_slice(vram);
            }
            Ok(())
        }

        fn readback(&mut self, dst: &mut Page) -> Result<()> {
            assert!(!self.read);
            assert_eq!(self.done, self.jobs);
            self.read = true;
            if !self.omit_read {
                dst.copy_from_slice(&self.local);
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
            let mut model = Replay::new(jobs);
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
        let mut model = Replay::new(16);
        model.skip_one = true;
        assert!(measure(&t, &mut [0; SIZE], &mut [0; SIZE], &mut model).is_err());
        assert_eq!(model.done, 2);
        assert!(!model.read);
        let mut model = Replay::new(16);
        model.omit_read = true;
        assert!(measure(&t, &mut [0; SIZE], &mut [0; SIZE], &mut model).is_err());
        assert!(model.read);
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
            ["0000:01:00.0", "21", "1"],
            ["01:00.0", "18", "1"],
        ] {
            assert!(Trial::parse(&args.map(String::from)).is_err());
        }
    }
}
