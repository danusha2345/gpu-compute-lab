// SPDX-License-Identifier: GPL-2.0-only
//! Linux CUDA Driver API reference for the pinned SM86 gcl_transform.
//! rustc --edition 2024 -O -D warnings lab/gr-cuda.rs -o gr-cuda -l cuda
//! ./gr-cuda dddd:bb:dd.f [target/ga102-cubins/transform.cubin]
//! rustc --edition 2024 --test -D warnings lab/gr-cuda.rs -o gr-cuda-test
//! GCL_TRANSFORM_CUBIN=target/ga102-cubins/transform.cubin ./gr-cuda-test --include-ignored
//! rustc --edition 2024 -O -D warnings --cfg replay_only lab/gr-cuda.rs -o gr-replay
//! ./gr-replay --replay results/native31/gr-cuda.log 3 0000:01:00.0 0000:21:00.0
#[cfg(test)]
#[path = "../kernel/gpfifo.rs"]
pub(crate) mod gpfifo;
mod gr_debug;
#[cfg(test)]
#[path = "../kernel/gr_stage.rs"]
mod gr_stage;
#[cfg_attr(any(test, replay_only), allow(dead_code))]
#[path = "../src/identity.rs"]
pub(crate) mod identity;
#[cfg(test)]
#[path = "../kernel/nv_mmu.rs"]
pub(crate) mod nv_mmu;

use std::io::Read;
#[cfg(any(test, not(replay_only)))]
use std::io::Write;
#[cfg(any(test, not(replay_only)))]
use std::process::{Command, Stdio};

type Result<T> = std::result::Result<T, String>;
#[cfg(any(test, not(replay_only)))]
const DEFAULT_CUBIN: &str = "target/ga102-cubins/transform.cubin";
// lab/build-ga102-smoke.py pins the entire ELF produced by ptxas 12.8.93.
// In this exact ELF .text.gcl_transform is 512 bytes at file offset 0x600.
#[cfg(any(test, not(replay_only)))]
const ELF_BYTES: usize = 2984;
#[cfg(any(test, not(replay_only)))]
const ELF_SHA256: &str = "95e076695f75f1a153034cfe0548833051c1c83d9ea1e9112c65cdd300ca5949";
const TEXT: &[u8; 512] = include_bytes!("../kernel/transform.sm86");
const COUNTS: [u32; 6] = [1, 127, 128, 129, 1023, 1024];
const BASE: u32 = 0xffff_fffe;
const TAG: u32 = 0x9c31_0086;
const THREADS: u32 = 128;
pub(crate) const PAGE: usize = 4096;
pub(crate) const SRC: usize = PAGE;
pub(crate) const DST: usize = 4 * PAGE;
pub(crate) const TOTAL: usize = 6 * PAGE;

#[cfg(any(test, not(replay_only)))]
pub(crate) fn args(args: &[String]) -> Result<(String, &str)> {
    let (bdf, path) = match args {
        [bdf] => (bdf, DEFAULT_CUBIN),
        [bdf, path] if !path.is_empty() => (bdf, path.as_str()),
        _ => return Err("usage: gr-cuda dddd:bb:dd.f [transform.cubin]".into()),
    };
    Ok((identity::canonical_pci(bdf)?, path))
}

// Hash the very bytes passed to cuModuleLoadData. A matching instruction
// fragment elsewhere in a different executable does not authenticate it.
#[cfg(any(test, not(replay_only)))]
fn check_image(image: &[u8]) -> Result<()> {
    if image.len() != ELF_BYTES || &image[0x600..0x600 + TEXT.len()] != TEXT {
        return Err("unexpected cubin length or .text.gcl_transform".into());
    }
    let mut sha = Command::new("/usr/bin/sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("start sha256sum: {e}"))?;
    let write = sha
        .stdin
        .take()
        .ok_or("no sha256sum stdin")?
        .write_all(image);
    let output = sha.wait_with_output().map_err(|e| e.to_string())?;
    write.map_err(|e| e.to_string())?;
    if !output.status.success() || output.stdout != format!("{ELF_SHA256}  -\n").as_bytes() {
        return Err("unrecognized SM86 cubin SHA256".into());
    }
    Ok(())
}

#[cfg(any(test, not(replay_only)))]
fn read_image(path: &str) -> Result<Vec<u8>> {
    let mut image = Vec::with_capacity(ELF_BYTES + 1);
    std::fs::File::open(path)
        .and_then(|f| f.take(ELF_BYTES as u64 + 1).read_to_end(&mut image))
        .map_err(|e| format!("{path}: {e}"))?;
    check_image(&image)?;
    Ok(image)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Case {
    pub n: u32,
    pub base: u32,
    pub tag: u32,
    pub salt: u32,
}

fn fixed(n: u32) -> Case {
    Case {
        n,
        base: BASE,
        tag: TAG,
        salt: 0,
    }
}

fn vectors(n: u32) -> Result<(Vec<u8>, Vec<u8>)> {
    guarded(fixed(n))
}

// Two independent 4 KiB pages as in the direct GR probe. A full guard
// page before and after each one catches stray writes even at N=1024.
pub(crate) fn guarded(job: Case) -> Result<(Vec<u8>, Vec<u8>)> {
    let n = job.n;
    if !(1..=1024).contains(&n) {
        return Err("count outside the data page".into());
    }
    let mut upload: Vec<u8> = (0..TOTAL)
        .map(|i| (i % 251) as u8 ^ (i / PAGE) as u8 ^ n as u8)
        .collect();
    for i in 0..PAGE / 4 {
        let x = (i as u32).wrapping_mul(0x94d0_49bb) ^ 0x81ff_23ab ^ job.salt;
        upload[SRC + i * 4..SRC + i * 4 + 4].copy_from_slice(&x.to_le_bytes());
        upload[DST + i * 4..DST + i * 4 + 4].copy_from_slice(&(x ^ job.tag).to_le_bytes());
    }
    let mut expected = upload.clone();
    for i in 0..n as usize {
        let x = u32::from_le_bytes(upload[SRC + i * 4..SRC + i * 4 + 4].try_into().unwrap());
        // Compute mad.lo in wider precision and keep the low 32 bits.
        let y = (u64::from(x) * 1_664_525 + 1_013_904_223) as u32 ^ job.base.wrapping_add(i as u32);
        let at = DST + 4 * i;
        expected[at..at + 4].copy_from_slice(&y.to_le_bytes());
        upload[at..at + 4].copy_from_slice(&(!y).to_le_bytes());
    }
    Ok((upload, expected))
}

fn crc32(bytes: &[u8]) -> u32 {
    extend_crc32(0, bytes)
}

pub(crate) fn extend_crc32(previous: u32, bytes: &[u8]) -> u32 {
    let mut crc = !previous;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

pub(crate) fn compare(n: u32, actual: &[u8], expected: &[u8]) -> Result<()> {
    if actual.len() != TOTAL || expected.len() != TOTAL {
        return Err(format!("n={n} invalid readback length"));
    }
    if let Some(i) = actual.iter().zip(expected).position(|(a, b)| a != b) {
        return Err(format!(
            "n={n} page={} byte={} actual={:02x} expected={:02x}",
            i / PAGE,
            i % PAGE,
            actual[i],
            expected[i]
        ));
    }
    Ok(())
}

fn verify(pci: &str, n: u32, actual: &[u8], expected: &[u8], before: u32) -> Result<String> {
    compare(n, actual, expected)?;
    Ok(fixed_line(pci, n, actual, before))
}

fn fixed_line(pci: &str, n: u32, actual: &[u8], before: u32) -> String {
    let src = crc32(&actual[SRC..SRC + PAGE]);
    let dst = crc32(&actual[DST..DST + PAGE]);
    format!(
        "CUDA_GR pci={pci} n={n} blocks={} threads={THREADS} base={BASE:08x} tag={TAG:08x} text={} payload={} prechecked={TOTAL} checked={TOTAL} guard={} before_crc32={before:08x} src_crc32={src:08x} dst_crc32={dst:08x} rc=0",
        n.div_ceil(THREADS),
        TEXT.len(),
        4 * n,
        4 * PAGE
    )
}

fn reference_line(pci: &str, n: u32) -> Result<String> {
    let (upload, expected) = vectors(n)?;
    let before = crc32(&upload[DST..DST + PAGE]);
    let mut line = verify(pci, n, &expected, &expected, before)?;
    line.push('\n');
    Ok(line)
}

// Each trial follows the supplied PCI order. A successful replay confirms
// the exact byte stream, including its last LF, not independent GPU execution.
fn replay(mut input: impl Read, params: &[String]) -> Result<String> {
    let [repeat, devices @ ..] = params else {
        return Err("missing repeat count and PCI addresses".into());
    };
    let repeat = repeat
        .parse::<usize>()
        .ok()
        .filter(|&n| n > 0 && n.to_string() == *repeat)
        .ok_or("expected a positive decimal repeat count")?;
    let mut unique = std::collections::BTreeSet::new();
    for pci in devices {
        if identity::canonical_pci(pci)? != *pci || !unique.insert(pci) {
            return Err(format!("noncanonical or duplicate PCI address {pci}"));
        }
    }
    if devices.is_empty() {
        return Err("missing PCI address".into());
    }
    let lines = repeat
        .checked_mul(devices.len())
        .and_then(|v| v.checked_mul(COUNTS.len()))
        .ok_or("too many rows")?;
    let mut actual = Vec::new();
    for trial in 1..=repeat {
        for pci in devices {
            for n in COUNTS {
                let expected = reference_line(pci, n)?;
                actual.resize(expected.len(), 0);
                input
                    .read_exact(&mut actual)
                    .map_err(|e| format!("trial={trial} pci={pci} n={n}: {e}"))?;
                if actual != expected.as_bytes() {
                    return Err(format!("mismatch at trial={trial} pci={pci} n={n}"));
                }
            }
        }
    }
    if input.read(&mut [0]).map_err(|e| e.to_string())? != 0 {
        return Err("extra data after last CUDA_GR row".into());
    }
    Ok(format!(
        "PASS CUDA_GR replay trials={repeat} devices={} rows={lines}",
        devices.len()
    ))
}

// All slots, including inactive trailing ones, are fully initialized and
// checked on both transfers. Only active slots contribute to data CRCs.
#[cfg(any(test, not(replay_only)))]
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn frames(depth: usize, jobs: &[Case]) -> Result<(Vec<u8>, Vec<u8>)> {
    if !(1..=8).contains(&depth) || jobs.is_empty() || jobs.len() > depth {
        return Err("invalid CUDA group".into());
    }
    let mut upload = Vec::with_capacity(depth * TOTAL);
    let mut expected = Vec::with_capacity(depth * TOTAL);
    for &job in jobs {
        let (u, e) = guarded(job)?;
        upload.extend(u);
        expected.extend(e);
    }
    upload.resize(depth * TOTAL, 0xa5);
    expected.resize(depth * TOTAL, 0xa5);
    Ok((upload, expected))
}

#[cfg(any(test, not(replay_only)))]
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn check_frames(jobs: &[Case], actual: &[u8], expected: &[u8]) -> Result<()> {
    if actual.len() != expected.len()
        || !actual.len().is_multiple_of(TOTAL)
        || actual.len() / TOTAL < jobs.len()
    {
        return Err("invalid transfer size".into());
    }
    for (i, (a, e)) in actual
        .chunks_exact(TOTAL)
        .zip(expected.chunks_exact(TOTAL))
        .enumerate()
    {
        let n = jobs.get(i).map_or(0, |job| job.n);
        compare(n, a, e).map_err(|error| {
            if actual.len() == TOTAL {
                error
            } else {
                format!("slot={i} {error}")
            }
        })?;
    }
    Ok(())
}

#[cfg(not(any(test, replay_only)))]
pub(crate) mod cuda {
    use super::*;
    use std::ffi::{CStr, CString, c_char, c_void};
    use std::ptr::null_mut;
    type Handle = *mut c_void;
    const CC_MAJOR: i32 = 75;
    const CC_MINOR: i32 = 76;
    unsafe extern "C" {
        fn cuInit(flags: u32) -> i32;
        fn cuDeviceGetByPCIBusId(dev: *mut i32, pci: *const c_char) -> i32;
        fn cuDeviceGetPCIBusId(pci: *mut c_char, len: i32, dev: i32) -> i32;
        fn cuDeviceGetAttribute(out: *mut i32, attr: i32, dev: i32) -> i32;
        fn cuCtxCreate_v2(ctx: *mut Handle, flags: u32, dev: i32) -> i32;
        fn cuCtxDestroy_v2(ctx: Handle) -> i32;
        fn cuCtxSynchronize() -> i32;
        fn cuModuleLoadData(module: *mut Handle, image: *const c_void) -> i32;
        fn cuModuleGetFunction(func: *mut Handle, module: Handle, name: *const c_char) -> i32;
        fn cuModuleUnload(module: Handle) -> i32;
        fn cuMemAlloc_v2(out: *mut u64, bytes: usize) -> i32;
        fn cuMemFree_v2(ptr: u64) -> i32;
        fn cuMemcpyHtoD_v2(dst: u64, src: *const c_void, len: usize) -> i32;
        fn cuMemcpyDtoH_v2(dst: Handle, src: u64, len: usize) -> i32;
        fn cuLaunchKernel(
            func: Handle,
            gx: u32,
            gy: u32,
            gz: u32,
            bx: u32,
            by: u32,
            bz: u32,
            shared: u32,
            stream: Handle,
            params: *mut Handle,
            extra: *mut Handle,
        ) -> i32;
    }

    fn check(name: &str, rc: i32) -> Result<()> {
        if rc == 0 {
            Ok(())
        } else {
            Err(format!("{name} failed (CUDA {rc})"))
        }
    }

    fn context(pci: &str) -> Result<Handle> {
        identity::require_pci(Some(pci))?;
        identity::verify(pci, None)?;
        let bdf = CString::new(pci).map_err(|_| "invalid PCI address")?;
        let mut device = -1;
        let mut bus = [0u8; 32];
        let (mut major, mut minor) = (0, 0);
        let mut ctx = null_mut();
        // SAFETY: all outputs and the canonical BDF are live during the calls.
        unsafe {
            check("cuInit", cuInit(0))?;
            check(
                "cuDeviceGetByPCIBusId",
                cuDeviceGetByPCIBusId(&mut device, bdf.as_ptr()),
            )?;
            check(
                "cuDeviceGetPCIBusId",
                cuDeviceGetPCIBusId(bus.as_mut_ptr().cast(), bus.len() as i32, device),
            )?;
            let actual = CStr::from_bytes_until_nul(&bus)
                .map_err(|_| "missing PCI address")?
                .to_str()
                .map_err(|_| "malformed PCI address")?;
            identity::check_pin(pci, Some(actual))?;
            check(
                "compute major",
                cuDeviceGetAttribute(&mut major, CC_MAJOR, device),
            )?;
            check(
                "compute minor",
                cuDeviceGetAttribute(&mut minor, CC_MINOR, device),
            )?;
            if (major, minor) != (8, 6) {
                return Err(format!("expected SM86 at {pci}, got SM{major}{minor}"));
            }
            check("cuCtxCreate", cuCtxCreate_v2(&mut ctx, 0, device))?;
        }
        Ok(ctx)
    }

    // Each slot has a distinct six-page extent. The backing buffer is also
    // checked in inactive trailing slots when a final group is short.
    struct Arguments {
        src: u64,
        dst: u64,
        n: u32,
        base: u32,
    }

    fn launch(func: Handle, mem: u64, depth: usize, jobs: &[Case]) -> Result<(Vec<u8>, u32, u64)> {
        let (upload, expected) = frames(depth, jobs)?;
        let bytes = upload.len();
        let mut actual: Vec<u8> = upload.iter().map(|b| !b).collect();
        let mut args: Vec<Arguments> = jobs
            .iter()
            .enumerate()
            .map(|(i, job)| {
                let at = mem + (i * TOTAL) as u64;
                Arguments {
                    src: at + SRC as u64,
                    dst: at + DST as u64,
                    n: job.n,
                    base: job.base,
                }
            })
            .collect();
        // Keep args fixed until the final sync. All launch parameters and
        // grid dimensions are prepared outside the timed interval.
        let mut launches: Vec<(u32, [Handle; 4])> = args
            .iter_mut()
            .map(|a| {
                (
                    a.n.div_ceil(THREADS),
                    [
                        (&raw mut a.src).cast(),
                        (&raw mut a.dst).cast(),
                        (&raw mut a.n).cast(),
                        (&raw mut a.base).cast(),
                    ],
                )
            })
            .collect();
        // SAFETY: the single private allocation covers depth * TOTAL bytes.
        // Parameter types and order follow kernel/transform_sm86.ptx. All
        // transfers and launches use the same context and default stream.
        let before;
        let elapsed;
        unsafe {
            check(
                "cuMemcpyHtoD",
                cuMemcpyHtoD_v2(mem, upload.as_ptr().cast(), bytes),
            )?;
            check(
                "cuMemcpyDtoH (initial)",
                cuMemcpyDtoH_v2(actual.as_mut_ptr().cast(), mem, bytes),
            )?;
            check_frames(jobs, &actual, &upload).map_err(|e| format!("upload {e}"))?;
            // The original single-job control reports this initial checksum.
            before = crc32(&actual[DST..DST + PAGE]);
            for (byte, wanted) in actual.iter_mut().zip(&expected) {
                *byte = !wanted;
            }
            let start = std::time::Instant::now();
            for (slot, (grid, params)) in launches.iter_mut().enumerate() {
                check(
                    "cuLaunchKernel",
                    cuLaunchKernel(
                        func,
                        *grid,
                        1,
                        1,
                        THREADS,
                        1,
                        1,
                        0,
                        null_mut(),
                        params.as_mut_ptr(),
                        null_mut(),
                    ),
                )
                .map_err(|e| format!("slot={slot} {e}"))?;
            }
            check("cuCtxSynchronize", cuCtxSynchronize())?;
            elapsed = u64::try_from(start.elapsed().as_nanos()).map_err(|e| e.to_string())?;
            check(
                "cuMemcpyDtoH",
                cuMemcpyDtoH_v2(actual.as_mut_ptr().cast(), mem, bytes),
            )?;
        }
        check_frames(jobs, &actual, &expected)?;
        Ok((actual, before, elapsed))
    }

    pub(crate) fn run(
        pci: &str,
        path: &str,
        jobs: impl IntoIterator<Item = Case>,
        mut record: impl FnMut(Case, &[u8], u32, u64) -> Result<()>,
    ) -> Result<()> {
        run_grouped(
            pci,
            path,
            1,
            jobs.into_iter().map(|job| [job]),
            |group, actual, before, elapsed| record(group[0], actual, before, elapsed),
        )
    }

    pub(crate) fn run_grouped<G: AsRef<[Case]>>(
        pci: &str,
        path: &str,
        depth: usize,
        groups: impl IntoIterator<Item = G>,
        mut record: impl FnMut(&[Case], &[u8], u32, u64) -> Result<()>,
    ) -> Result<()> {
        if !(1..=8).contains(&depth) {
            return Err("unsupported CUDA batch depth".into());
        }
        let image = read_image(path)?;
        let ctx = context(pci)?;
        let mut module = null_mut();
        let mut func = null_mut();
        let mut mem = 0;
        // SAFETY: same thread and CUDA context until destruction. The
        // complete pinned cubin remains live until module release.
        let result = unsafe {
            (|| {
                check(
                    "cuModuleLoadData",
                    cuModuleLoadData(&mut module, image.as_ptr().cast()),
                )?;
                check(
                    "cuModuleGetFunction",
                    cuModuleGetFunction(&mut func, module, c"gcl_transform".as_ptr()),
                )?;
                check("cuMemAlloc", cuMemAlloc_v2(&mut mem, depth * TOTAL))?;
                let mut seq = 0;
                for group in groups {
                    let jobs = group.as_ref();
                    let (actual, before, elapsed) =
                        launch(func, mem, depth, jobs).map_err(|e| format!("seq={seq} {e}"))?;
                    record(jobs, &actual, before, elapsed)?;
                    seq += jobs.len();
                }
                Ok::<(), String>(())
            })()
        };
        // Always destroy the private context. A failed drain leaves its
        // remaining resources to context teardown.
        let cleanup = unsafe {
            let mut cleanup = check("drain", cuCtxSynchronize());
            if cleanup.is_ok() {
                if mem != 0 {
                    cleanup = cleanup.and(check("cuMemFree", cuMemFree_v2(mem)));
                }
                if !module.is_null() {
                    cleanup = cleanup.and(check("cuModuleUnload", cuModuleUnload(module)));
                }
            }
            cleanup.and(check("cuCtxDestroy", cuCtxDestroy_v2(ctx)))
        };
        match (result, cleanup) {
            (Err(e), Err(c)) => Err(format!("{e}, cleanup failed: {c}")),
            (_, Err(c)) => Err(c),
            (r, Ok(())) => r,
        }
    }
}

#[cfg(not(test))]
fn main() -> Result<()> {
    let argv: Vec<_> = std::env::args().skip(1).collect();
    if let [mode, path, pci] = argv.as_slice()
        && mode == "--check-debug"
    {
        let log = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        println!("{}", gr_debug::check(&log, pci)?);
        return Ok(());
    }
    if argv.first().is_some_and(|s| s == "--replay") {
        let path = argv.get(1).ok_or("missing replay log path")?;
        let input = std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?;
        let summary = replay(std::io::BufReader::new(input), &argv[2..])?;
        println!("{summary}");
        return Ok(());
    }
    #[cfg(replay_only)]
    return Err("usage: gr-replay --replay LOG REPEATS PCI [PCI ...]".into());
    #[cfg(not(replay_only))]
    {
        let (pci, path) = args(&argv)?;
        let mut lines = Vec::new();
        cuda::run(&pci, path, COUNTS.map(fixed), |job, actual, before, _| {
            lines.push(fixed_line(&pci, job.n, actual, before));
            Ok(())
        })?;
        for line in lines {
            println!("{line}");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PCI: &str = "0000:01:00.0";

    #[test]
    fn replay_requires_every_case_in_repeated_device_order() {
        let params = ["2", PCI, "0000:21:00.0", "0123:ab:1f.7"].map(String::from);
        let mut rows = Vec::new();
        for _ in 0..2 {
            for pci in &params[1..] {
                for n in [1, 127, 128, 129, 1023, 1024] {
                    rows.push(reference_line(pci, n).unwrap());
                }
            }
        }
        let log = rows.concat();
        let check = |s: &str| replay(s.as_bytes(), &params);
        assert_eq!(
            check(&log).unwrap(),
            "PASS CUDA_GR replay trials=2 devices=3 rows=36"
        );
        assert_eq!(
            replay(rows[..6].concat().as_bytes(), &["1".into(), PCI.into()]).unwrap(),
            "PASS CUDA_GR replay trials=1 devices=1 rows=6"
        );
        for bad in [
            log[..log.len() - 1].to_owned(),
            rows[..35].concat(),
            format!("{log}{}", rows[0]),
            format!("{log}\n"),
            log.replacen("rc=0", "rc=1", 1),
            log.replacen("cef13743", "cef13742", 1),
            log.replacen(&rows[2], &rows[1], 1),
            log.replacen(&rows[6], "", 1),
        ] {
            assert!(check(&bad).is_err());
        }
        rows.swap(18, 24);
        assert!(check(&rows.concat()).is_err());
    }

    #[test]
    fn replay_rejects_bad_counts_and_ambiguous_pci_lists() {
        let log: String = COUNTS
            .into_iter()
            .map(|n| reference_line(PCI, n).unwrap())
            .collect();
        assert!(replay(log.as_bytes(), &[]).is_err());
        assert!(replay(log.as_bytes(), &["1".into()]).is_err());
        for count in ["0", "-1", "1.0", "+1", "", "2", "18446744073709551615"] {
            assert!(replay(log.as_bytes(), &[count.into(), PCI.into()]).is_err());
        }
        for device in [PCI, "00000000:01:00.0", "1", "0000:01:20.0"] {
            assert!(
                replay(
                    log.repeat(2).as_bytes(),
                    &["1".into(), PCI.into(), device.into()]
                )
                .is_err()
            );
        }
    }

    #[test]
    fn pci_selection_is_required() {
        assert!(args(&[]).is_err());
        for bad in ["0", "01:00.0", "0000:01:20.0", "0000:01:00.8"] {
            assert!(args(&[bad.into()]).is_err());
        }
        let argv = ["00000000:01:00.0".into()];
        assert_eq!(args(&argv).unwrap(), (PCI.to_owned(), DEFAULT_CUBIN));
        let argv = [PCI.into(), "custom.cubin".into()];
        assert_eq!(args(&argv).unwrap(), (PCI.to_owned(), "custom.cubin"));
        assert!(args(&[PCI.into(), "".into()]).is_err());
        assert!(args(&[PCI.into(), "x".into(), "y".into()]).is_err());
    }

    #[test]
    fn matching_text_alone_is_insufficient() {
        assert!(check_image(TEXT).is_err());
        let mut fake = vec![0; ELF_BYTES];
        fake[0x600..0x600 + TEXT.len()].copy_from_slice(TEXT);
        assert!(check_image(&fake).is_err());
        fake.push(0);
        assert!(check_image(&fake).is_err());
    }

    fn fixture() -> Vec<u8> {
        let path =
            std::env::var("GCL_TRANSFORM_CUBIN").unwrap_or_else(|_| DEFAULT_CUBIN.to_owned());
        read_image(&path).unwrap()
    }

    #[test]
    #[ignore = "requires ptxas 12.8.93 transform.cubin"]
    fn check_fixture_and_reject_both_code_and_header_changes() {
        let mut image = fixture();
        for at in [0, 0x600, 0x7ff, ELF_BYTES - 1] {
            image[at] ^= 0x80;
            assert!(check_image(&image).is_err());
            image[at] ^= 0x80;
        }
    }

    #[test]
    #[ignore = "requires ptxas 12.8.93 transform.cubin"]
    fn direct_gr_matches_cubin_arguments_and_both_cuda_pages() {
        use nv_mmu::{
            Access::{ReadOnly, ReadWrite},
            Aperture::Sys,
        };
        const DMA: u64 = 0x47ab_cdef_0000;
        const MASK: u64 = (1 << 47) - 1;
        let elf = fixture();
        let word =
            |bytes: &[u8], at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        for (n, pages) in COUNTS.into_iter().flat_map(|n| [(n, 13), (n, 14)]) {
            let len = pages * PAGE;
            let mut storage = vec![0u64; len / 8];
            let context = if pages == 14 { DMA + len as u64 } else { 0 };
            let (upload, expected) = vectors(n).unwrap();
            let stage = |storage: &mut [u64], mode| {
                // SAFETY: this test exclusively owns the aligned storage.
                // DMA is a model address. Mode 1 initializes all bytes.
                unsafe {
                    gr_stage::gcl_gr_stage(
                        storage.as_mut_ptr().cast(),
                        len,
                        DMA,
                        MASK,
                        mode,
                        n,
                        BASE,
                        TAG,
                        context,
                    )
                }
            };
            for mode in [1, 0] {
                let rc = stage(&mut storage, mode);
                assert_eq!(rc, 0, "n={n} mode={mode}");
            }
            // SAFETY: after successful initialization the CPU owns all pages.
            let m = unsafe { std::slice::from_raw_parts(storage.as_ptr().cast::<u8>(), len) };
            assert_eq!(&m[10 * PAGE..10 * PAGE + 512], &elf[0x600..0x800]);
            assert_eq!(&m[8 * PAGE..9 * PAGE], &upload[SRC..SRC + PAGE]);
            assert_eq!(&m[9 * PAGE..10 * PAGE], &upload[DST..DST + PAGE]);
            let cb = &m[11 * PAGE..12 * PAGE];
            let qmd = &m[12 * PAGE..13 * PAGE];
            assert_eq!(word(cb, 0x170), n);
            assert_eq!(word(cb, 0x174), BASE);
            assert_eq!(word(cb, 0), THREADS);
            assert_eq!(word(cb, 12), n.div_ceil(THREADS));
            assert_eq!(word(qmd, 26 * 4), TAG);
            assert_eq!(word(qmd, 18 * 4) >> 16, THREADS);
            assert_eq!(word(qmd, 12 * 4), n.div_ceil(THREADS));
            // CUDA and the private tree use different VAs. Resolve the
            // actual CB0 pointers, including aperture and access rights.
            for (off, page, access) in [(0x160, 8, ReadOnly), (0x168, 9, ReadWrite)] {
                let va = u64::from_le_bytes(cb[off..off + 8].try_into().unwrap());
                assert_eq!(va & 4095, 0);
                let path = nv_mmu::path(va).unwrap();
                for (level, &slot) in path[..4].iter().enumerate() {
                    let pde = u64::from_le(storage[level * 512 + slot]);
                    assert_eq!(
                        nv_mmu::decode_pde(pde),
                        Some((DMA + (level as u64 + 1) * 4096, Sys))
                    );
                }
                let pte = u64::from_le(storage[4 * 512 + path[4]]);
                assert_eq!(
                    nv_mmu::decode_pte(pte),
                    Some((DMA + page * 4096, Sys, access, false))
                );
            }
            for i in 0..1024 {
                let x = word(m, 8 * PAGE + i * 4);
                let y = if i < n as usize {
                    x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223)
                        ^ BASE.wrapping_add(i as u32)
                } else {
                    word(m, 9 * PAGE + i * 4)
                };
                assert_eq!(word(&expected, DST + i * 4), y, "n={n} index={i}");
            }
            // Replay the independently computed CUDA reference, not a GPU run.
            storage[7 * 512] = u64::from(TAG).to_le();
            for (dest, bytes) in storage[9 * 512..10 * 512]
                .iter_mut()
                .zip(expected[DST..DST + PAGE].chunks_exact(8))
            {
                *dest = u64::from_ne_bytes(bytes.try_into().unwrap());
            }
            assert_eq!(stage(&mut storage, 2), 0);
            assert_eq!(stage(&mut storage, 3), -1);
        }
    }

    #[test]
    fn exact_grid_tail_and_full_page_reference() {
        assert!(vectors(0).is_err());
        assert!(vectors(1025).is_err());
        assert_eq!(crc32(b"123456789"), 0xcbf43926);
        let hashes: [(u32, u32); COUNTS.len()] = [
            (0x4cb3cb29, 0x745034c7),
            (0xbf3b295b, 0x4e73546d),
            (0x78be474c, 0x213c5c68),
            (0x3927dc86, 0xa4d8b021),
            (0xbb103335, 0x53e374cd),
            (0x3c5de1e7, 0x0a1586fc),
        ];
        for ((n, (before, hash)), blocks) in COUNTS.into_iter().zip(hashes).zip([1, 1, 1, 2, 8, 8])
        {
            let (mut actual, expected) = vectors(n).unwrap();
            assert_eq!(crc32(&actual[DST..DST + PAGE]), before);
            assert!(verify(PCI, n, &actual, &expected, before).is_err());
            for tid in 0..blocks * 128u32 {
                if tid >= n {
                    continue;
                }
                let at = tid as usize * 4;
                let x = u32::from_le_bytes(actual[SRC + at..SRC + at + 4].try_into().unwrap());
                let y =
                    x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223) ^ tid.wrapping_add(BASE);
                let out = &mut actual[DST + at..DST + at + 4];
                assert_eq!(out, &(!y).to_le_bytes());
                out.copy_from_slice(&y.to_le_bytes());
            }
            let line = verify(PCI, n, &actual, &expected, before).unwrap();
            assert!(line.starts_with(&format!("CUDA_GR pci={PCI} n={n} blocks={blocks} ")));
            assert!(line.ends_with(&format!("src_crc32=cef13743 dst_crc32={hash:08x} rc=0")));
        }
    }

    #[test]
    fn guards_input_output_and_unused_tail_are_checked() {
        let (_, expected) = vectors(129).unwrap();
        let mut actual = expected.clone();
        let end = DST + 129 * 4;
        for i in [
            0,
            SRC - 1,
            SRC,
            SRC + PAGE - 1,
            SRC + PAGE,
            DST - 1,
            DST,
            end - 1,
            end,
            DST + PAGE - 1,
            DST + PAGE,
            TOTAL - 1,
        ] {
            actual[i] ^= 1;
            assert!(compare(129, &actual, &expected).is_err());
            actual[i] ^= 1;
        }
        assert!(compare(129, &actual[..TOTAL - 1], &expected).is_err());
    }
}
