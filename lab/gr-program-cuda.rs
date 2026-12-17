// SPDX-License-Identifier: GPL-2.0-only
//! Pinned SM86 gcl_interpreter on CUDA. Three fixed profiles or the fourth Store test vector via --client.
//! rustc --edition 2024 -D warnings -O lab/gr-program-cuda.rs -o gr-program-cuda -l cuda
//! GCL_REQUIRE_PCI=$pci ./gr-program-cuda [--client] "$pci" [interpreter.cubin]
//! rustc --edition 2024 -D warnings -O --cfg replay_only lab/gr-program-cuda.rs -o gr-program-replay
//! ./gr-program-replay --replay|--replay-client LOG PCI [PCI ...]
//! ./gr-program-replay --check-debug CUDA_GDB_LOG PCI

#[path = "gr-cuda.rs"]
#[allow(dead_code)]
pub(crate) mod reference;
use reference::{DST, PAGE, SRC, identity};
#[cfg(test)]
pub(crate) use reference::{gpfifo, nv_mmu};
#[cfg(not(any(test, replay_only)))]
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
};
type Result<T> = std::result::Result<T, String>;
pub(crate) const OPS: usize = 7 * PAGE;
pub(crate) const TOTAL: usize = 9 * PAGE;
pub(crate) const N: u32 = 129;
pub(crate) const BASE: u32 = 0xffff_fffe;
pub(crate) const TAG: u32 = 0x9c31_0086;
const THREADS: u32 = 128;
const COUNTS: [usize; 4] = [1, 8, 256, 7];
const TEXT: &[u8; 2048] = include_bytes!("../kernel/interpreter.sm86");
// Bytecode CRC, input DST CRC, complete output DST CRC. Independent
// Python zlib.crc32 vectors over LE data, including the inactive tail.
const CRC: [(u32, u32, u32); 4] = [
    (0x6522df69, 0xc7a5c0d7, 0x5a5aac70),
    (0xe464c286, 0xa5b81c87, 0x38477020),
    (0x4a15bff8, 0x2d470cd5, 0xb0b86072),
    (0x4684cd8f, 0xef15b254, 0x72eadef3),
];

fn crc(bytes: &[u8]) -> u32 {
    reference::extend_crc32(0, bytes)
}

// Independent raw ABI words, verified against the Linux client encoder
// in tests. No path for supplying external instructions or GPU addresses.
pub(crate) fn program(id: usize) -> Result<Vec<u8>> {
    let instructions: Vec<(u32, u32)> = match id {
        0 => vec![(0, 0)],
        1 => vec![
            (0x0000_0201, 0x9e37_79b1),
            (0x0200_0304, 0),
            (0x0103_0302, 0),
            (0x0000_0401, 0x1357_9bdf),
            (0x0403_0303, 0),
            (0x0103_050a, 0),
            (0x0005_0505, 0),
            (0x0005_0000, 0),
        ],
        2 => {
            let mut p = vec![(0x0100_0002, 0); 255];
            p.push((0, 0));
            p
        }
        3 => vec![
            (0x201, 0x5bad_f00d),
            (0x02000305, 0),
            (0x01030408, 0),
            (0x01030509, 0),
            (0x0200060b, 0),
            (0x0504060c, 0),
            (0x60000, 0),
        ],
        _ => return Err("unknown program".into()),
    };
    Ok(instructions
        .into_iter()
        .flat_map(|(op, imm)| op.to_le_bytes().into_iter().chain(imm.to_le_bytes()))
        .collect())
}

fn frames(id: usize) -> Result<(Vec<u8>, Vec<u8>)> {
    tagged_frames(id, TAG.wrapping_add(id as u32))
}

pub(crate) fn transform(id: usize, x: u32, k: u32) -> Result<u32> {
    Ok(match id {
        0 => x,
        1 => {
            x.wrapping_mul(0x9e37_79b1)
                .wrapping_add(k)
                .wrapping_sub(0x1357_9bdf)
                .rotate_right(k)
                ^ x
        }
        2 => x.wrapping_add(255u32.wrapping_mul(k)),
        3 if x < 0x5bad_f00d => (x ^ 0x5bad_f00d).wrapping_shl(k),
        3 => (x ^ 0x5bad_f00d).wrapping_shr(k),
        _ => return Err("unknown program".into()),
    })
}

pub(crate) fn tagged_frames(id: usize, tag: u32) -> Result<(Vec<u8>, Vec<u8>)> {
    let code = program(id)?;
    let mut before: Vec<u8> = (0..TOTAL)
        .map(|i| (i % 251) as u8 ^ (i / PAGE) as u8 ^ id as u8)
        .collect();
    before[OPS..OPS + PAGE].fill(0);
    before[OPS..OPS + code.len()].copy_from_slice(&code);
    let mut expected = before.clone();
    for i in 0..1024usize {
        let x = (i as u32).wrapping_mul(0x94d0_49bb) ^ 0x81ff_23ab;
        let k = BASE.wrapping_add(i as u32);
        let y = if i >= N as usize {
            x ^ tag
        } else {
            transform(id, x, k)?
        };
        let initial = if i < N as usize { !y } else { y };
        let src = SRC + 4 * i;
        let dst = DST + 4 * i;
        before[src..src + 4].copy_from_slice(&x.to_le_bytes());
        expected[src..src + 4].copy_from_slice(&x.to_le_bytes());
        before[dst..dst + 4].copy_from_slice(&initial.to_le_bytes());
        expected[dst..dst + 4].copy_from_slice(&y.to_le_bytes());
    }
    if code.len() != COUNTS[id] * 8
        || crc(&before[SRC..SRC + PAGE]) != 0xcef13743
        || crc(&code) != CRC[id].0
        || (tag == TAG + id as u32
            && (crc(&before[DST..DST + PAGE]) != CRC[id].1
                || crc(&expected[DST..DST + PAGE]) != CRC[id].2))
    {
        return Err(format!("host reference drift program={id}"));
    }
    Ok((before, expected))
}

#[cfg(any(test, not(replay_only)))]
fn compare(actual: &[u8], expected: &[u8]) -> Result<()> {
    compare_bytes(actual, expected, TOTAL)
}

#[cfg(any(test, not(replay_only)))]
pub(crate) fn compare_bytes(actual: &[u8], expected: &[u8], len: usize) -> Result<()> {
    if actual.len() != len || expected.len() != len {
        return Err("wrong transfer length".into());
    }
    if let Some(i) = actual.iter().zip(expected).position(|(a, b)| a != b) {
        return Err(format!(
            "page={} byte={} read={:02x} expected={:02x}",
            i / PAGE,
            i % PAGE,
            actual[i],
            expected[i]
        ));
    }
    Ok(())
}

fn line(pci: &str, id: usize, before: u32, out: &[u8]) -> String {
    let count = COUNTS[id];
    let tag = TAG + id as u32;
    let text = TEXT.len();
    let code = crc(&out[OPS..OPS + count * 8]);
    let src = crc(&out[SRC..SRC + PAGE]);
    let dst = crc(&out[DST..DST + PAGE]);
    format!(
        "CUDA_GR_PROGRAM pci={pci} program={id} instructions={count} n={N} blocks=2 threads={THREADS} base={BASE:08x} tag={tag:08x} text={text} prechecked={TOTAL} checked={TOTAL} code_crc32={code:08x} before_crc32={before:08x} src_crc32={src:08x} dst_crc32={dst:08x} rc=0\n"
    )
}

fn footer(pci: &str, client: bool) -> String {
    format!(
        "PASS CUDA_GR_PROGRAM pci={pci} launches={} cleanup=ok\n",
        if client { 1 } else { 3 }
    )
}

fn cases(client: bool) -> core::ops::Range<usize> {
    if client { 3..4 } else { 0..3 }
}
fn expected(pci: &str) -> Result<String> {
    expected_set(pci, false)
}
fn expected_set(pci: &str, client: bool) -> Result<String> {
    if identity::canonical_pci(pci)? != pci {
        return Err("noncanonical PCI address".into());
    }
    let mut log = String::new();
    for id in cases(client) {
        let (upload, out) = frames(id)?;
        log.push_str(&line(pci, id, crc(&upload[DST..DST + PAGE]), &out));
    }
    log.push_str(&footer(pci, client));
    Ok(log)
}

fn replay(log: &str, devices: &[String], client: bool) -> Result<String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut rest = log;
    if devices.is_empty() {
        return Err("missing PCI list".into());
    }
    for pci in devices {
        if !seen.insert(pci) {
            return Err("duplicate PCI address".into());
        }
        rest = rest
            .strip_prefix(&expected_set(pci, client)?)
            .ok_or_else(|| format!("program replay mismatch pci={pci}"))?;
    }
    if !rest.is_empty() {
        return Err("extra program log data".into());
    }
    Ok(format!(
        "PASS CUDA_GR_PROGRAM replay devices={} programs={}",
        devices.len(),
        cases(client).len()
    ))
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

    const ELF_BYTES: usize = 4648;
    const ELF_SHA256: &str = "4979150fb18d36e0515d1b8f0df840109b6f90600b40f1ea8c11878ed19880c1";
    // Hash the very bytes passed to cuModuleLoadData. A matching instruction
    // fragment elsewhere in a different executable does not authenticate it.

    fn check_image(image: &[u8]) -> Result<()> {
        if image.len() != ELF_BYTES || &image[0x680..0x680 + TEXT.len()] != TEXT {
            return Err("unexpected cubin length or .text.gcl_interpreter".into());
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

    fn read_image(path: &str) -> Result<Vec<u8>> {
        let mut image = Vec::with_capacity(ELF_BYTES + 1);
        std::fs::File::open(path)
            .and_then(|f| f.take(ELF_BYTES as u64 + 1).read_to_end(&mut image))
            .map_err(|e| format!("{path}: {e}"))?;
        check_image(&image)?;
        Ok(image)
    }

    pub(crate) struct Sample {
        before: u32,
        pub(crate) actual: Vec<u8>,
        #[allow(dead_code)] // Only gr-series-cuda collects latency.
        pub(crate) elapsed_ns: u64,
    }

    pub(crate) struct Device {
        func: Handle,
        mem: u64,
        bytes: usize,
    }

    impl Device {
        pub(crate) fn upload(&mut self, data: &[u8]) -> Result<()> {
            if data.len() != self.bytes {
                return Err("wrong upload size".into());
            }
            // SAFETY: both buffers cover the entire allocation for this call.
            unsafe {
                check(
                    "upload",
                    cuMemcpyHtoD_v2(self.mem, data.as_ptr().cast(), self.bytes),
                )
            }
        }

        pub(crate) fn read(&mut self, data: &mut [u8]) -> Result<()> {
            if data.len() != self.bytes {
                return Err("wrong readback size".into());
            }
            // SAFETY: exclusive host storage and synchronous device-to-host copy.
            unsafe {
                check(
                    "readback",
                    cuMemcpyDtoH_v2(data.as_mut_ptr().cast(), self.mem, self.bytes),
                )
            }
        }

        pub(crate) fn dispatch(&mut self, from: usize, to: usize, code: usize) -> Result<u64> {
            self.dispatch_group(&[(from, to, code)])
        }

        // All launches use the same default stream in our private context.
        // On early failure with_device drains outstanding work before cleanup.
        pub(crate) fn dispatch_group(&mut self, jobs: &[(usize, usize, usize)]) -> Result<u64> {
            if jobs.is_empty() || jobs.len() > 8 {
                return Err("invalid CUDA group size".into());
            }
            let mut start = None;
            for &(from, to, code) in jobs {
                self.enqueue(from, to, code, &mut start)?;
            }
            // SAFETY: this thread retains the current context until cleanup.
            unsafe { check("synchronize", cuCtxSynchronize())? };
            u64::try_from(start.ok_or("empty group")?.elapsed().as_nanos())
                .map_err(|_| "time overflow".into())
        }

        fn enqueue(
            &mut self,
            from: usize,
            to: usize,
            code: usize,
            start: &mut Option<std::time::Instant>,
        ) -> Result<()> {
            if !matches!((from, to), (SRC, DST) | (DST, SRC))
                || code < OPS
                || !code.is_multiple_of(PAGE)
                || code > self.bytes - PAGE
            {
                return Err("invalid interpreter layout".into());
            }
            let mut src = self.mem + from as u64;
            let mut dst = self.mem + to as u64;
            let mut count = N;
            let mut base = BASE;
            let mut ops = self.mem + code as u64;
            let mut params: [Handle; 5] = [
                (&raw mut src).cast(),
                (&raw mut dst).cast(),
                (&raw mut count).cast(),
                (&raw mut base).cast(),
                (&raw mut ops).cast(),
            ];
            start.get_or_insert_with(std::time::Instant::now);
            // SAFETY: all five arguments match the pinned interpreter's PTX
            // signature. The context owns all three private pages until drain.
            unsafe {
                check(
                    "launch",
                    cuLaunchKernel(
                        self.func,
                        N.div_ceil(THREADS),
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
                )?;
            }
            Ok(())
        }
    }

    fn launch(device: &mut Device, id: usize, tag: u32) -> Result<Sample> {
        let (upload, out) = tagged_frames(id, tag)?;
        let mut actual: Vec<_> = upload.iter().map(|b| !b).collect();
        device.upload(&upload)?;
        device
            .read(&mut actual)
            .map_err(|e| format!("precheck {e}"))?;
        compare(&actual, &upload).map_err(|e| format!("upload {e}"))?;
        let before = crc(&actual[DST..DST + PAGE]);
        for (dst, expected) in actual.iter_mut().zip(&out) {
            *dst = !expected
        }
        let elapsed_ns = device.dispatch(SRC, DST, OPS)?;
        device.read(&mut actual)?;
        compare(&actual, &out)?;
        Ok(Sample {
            before,
            actual,
            elapsed_ns,
        })
    }

    pub(super) fn run(pci: &str, path: &str, client: bool) -> Result<String> {
        with_cuda(pci, path, |submit| {
            let mut log = String::new();
            for id in cases(client) {
                let sample =
                    submit(id, TAG + id as u32).map_err(|e| format!("program={id} {e}"))?;
                log.push_str(&line(pci, id, sample.before, &sample.actual));
            }
            log.push_str(&footer(pci, client));
            Ok(log)
        })
    }

    pub(crate) fn with_cuda<T>(
        pci: &str,
        path: &str,
        work: impl FnOnce(&mut dyn FnMut(usize, u32) -> Result<Sample>) -> Result<T>,
    ) -> Result<T> {
        with_device(pci, path, TOTAL, |device| {
            work(&mut |id, tag| launch(device, id, tag))
        })
    }

    pub(crate) fn with_device<T>(
        pci: &str,
        path: &str,
        bytes: usize,
        work: impl FnOnce(&mut Device) -> Result<T>,
    ) -> Result<T> {
        if bytes < TOTAL || !bytes.is_multiple_of(PAGE) {
            return Err("invalid interpreter allocation".into());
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
                    cuModuleGetFunction(&mut func, module, c"gcl_interpreter".as_ptr()),
                )?;
                check("cuMemAlloc", cuMemAlloc_v2(&mut mem, bytes))?;
                work(&mut Device { func, mem, bytes })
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

fn debug(log: &str, pci: &str) -> Result<String> {
    // Compare relative PCs across the three launches. Ignore unrelated
    // loader diagnostics, but never silently skip extra device stops.
    let mut rows = log.lines().filter(|l| {
        [
            "CUDA thread",
            "program=",
            "=>",
            "UR6",
            "UR7",
            "UR8",
            "UR9",
            "CUDA_GR",
            "PASS CUDA_GR",
            "[Inferior",
            "Error:",
            "No registers",
            "Invalid register",
            "Program received signal",
        ]
        .iter()
        .any(|prefix| l.starts_with(prefix))
    });
    if !log.ends_with('\n') {
        return Err("truncated trace".into());
    }
    let mut pointer = None;
    for id in 0..3 {
        let start = rows
            .next()
            .and_then(|l| {
                l.strip_prefix("CUDA thread hit application kernel entry function breakpoint, 0x")
            })
            .and_then(|l| l.strip_suffix(" in gcl_interpreter<<<(2,1,1),(128,1,1)>>> ()"))
            .and_then(|s| u64::from_str_radix(s, 16).ok())
            .filter(|v| *v != 0 && v.is_multiple_of(16))
            .ok_or_else(|| format!("bad kernel entry program={id}"))?;
        if rows.next() != Some(format!("program={id}").as_str()) {
            return Err("wrong program order".into());
        }
        for (off, op) in [
            (0, "IMAD.MOV.U32 R1, RZ, RZ, c[0x0][0x28]"),
            (112, "ULDC.64 UR6, c[0x0][0x118]"),
            (128, "IADD3 R11, R2, c[0x0][0x174], RZ"),
            (240, "ULDC.64 UR8, c[0x0][0x178]"),
            (256, "LDG.E R12, [R12.64]"),
        ] {
            let pc = start.checked_add(off).ok_or("PC overflow")?;
            let suffix = if off == 0 {
                String::new()
            } else {
                format!("+{off}")
            };
            let row = rows
                .next()
                .unwrap_or("")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if row.replace("R2.reuse,", "R2,")
                != format!("=> {pc:#x} <gcl_interpreter{suffix}>: {op}")
            {
                return Err(format!(
                    "program={id} unexpected instruction at +{off:#x}: {row}"
                ));
            }
            if off == 128 {
                for reg in ["UR6", "UR7"] {
                    if !rows
                        .next()
                        .is_some_and(|r| r.split_whitespace().eq([reg, "0x0", "0"]))
                    {
                        return Err(format!("program={id} {reg} missing or nonzero"));
                    }
                }
            }
            if off == 256 {
                let mut value = 0u64;
                for (reg, shift) in [("UR8", 0), ("UR9", 32)] {
                    let mut fields = rows.next().unwrap_or("").split_whitespace();
                    if fields.next() != Some(reg) {
                        return Err(format!("missing {reg}"));
                    }
                    let word = fields
                        .next()
                        .and_then(|v| v.strip_prefix("0x"))
                        .and_then(|v| u32::from_str_radix(v, 16).ok())
                        .ok_or("invalid register value")?;
                    if !fields
                        .next()
                        .and_then(|v| v.parse::<i64>().ok())
                        .is_some_and(|v| v == i64::from(word) || v == i64::from(word as i32))
                        || fields.next().is_some()
                    {
                        return Err(format!("inconsistent {reg} display"));
                    }
                    value |= u64::from(word) << shift;
                }
                if value == 0
                    || !value.is_multiple_of(8)
                    || pointer.replace(value).is_some_and(|p| p != value)
                {
                    return Err("invalid or changing program pointer".into());
                }
            }
        }
    }
    for line in expected(pci)?.lines() {
        if rows.next() != Some(line) {
            return Err("unexpected program output".into());
        }
    }
    if !rows
        .next()
        .is_some_and(|r| r.ends_with(" exited normally]"))
        || rows.next().is_some()
    {
        return Err("abnormal exit or extra debugger events".into());
    }
    Ok(format!(
        "PASS CUDA-GDB pci={pci} samples=3 cb0_offset=0x118 ur6=0 ur7=0 program_pointer=stable"
    ))
}

#[cfg(not(test))]
fn run() -> Result<()> {
    let argv: Vec<_> = std::env::args().skip(1).collect();
    if let [mode, path, devices @ ..] = argv.as_slice()
        && (mode == "--replay" || mode == "--replay-client" || mode == "--check-debug")
    {
        let log = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        let result = if mode != "--check-debug" {
            replay(&log, devices, mode == "--replay-client")?
        } else if let [pci] = devices {
            debug(&log, pci)?
        } else {
            return Err("expected one debugger PCI address".into());
        };
        println!("{result}");
        return Ok(());
    }
    #[cfg(replay_only)]
    return Err(
        "usage: gr-program-replay --replay|--replay-client LOG PCI [PCI ...] | --check-debug LOG PCI".into(),
    );
    #[cfg(not(replay_only))]
    {
        let client = argv.first().is_some_and(|a| a == "--client");
        let (pci, path) = match &argv[usize::from(client)..] {
            [pci] => (pci, "target/ga102-cubins/interpreter.cubin"),
            [pci, path] => (pci, path.as_str()),
            _ => return Err("usage: gr-program-cuda [--client] PCI [interpreter.cubin]".into()),
        };
        let addr = identity::canonical_pci(pci)?;
        let log = cuda::run(&addr, path, client)?;
        if log != expected_set(&addr, client)? {
            return Err("CUDA result differs from host".into());
        }
        print!("{log}");
        Ok(())
    }
}

#[cfg(not(test))]
fn main() {
    if let Err(e) = run() {
        eprintln!("FAIL CUDA_GR_PROGRAM {e}");
        std::process::exit(1)
    }
}

#[cfg(all(test, target_os = "linux"))]
#[path = "../src/native_queue.rs"]
#[allow(dead_code)]
mod client;

#[cfg(test)]
mod tests {
    use super::*;
    const PCI: &str = "0000:01:00.0";
    #[test]
    #[cfg(target_os = "linux")]
    fn bytecode_matches_public_encoder() {
        use super::client::{BinaryOp::*, Instruction::*};
        let mul = vec![
            Imm(2, 0x9e37_79b1),
            Binary(Mul, 3, 0, 2),
            Binary(Add, 3, 3, 1),
            Imm(4, 0x1357_9bdf),
            Binary(Sub, 3, 3, 4),
            Binary(Rotr, 5, 3, 1),
            Binary(Xor, 5, 5, 0),
            Return(5),
        ];
        let mut full = vec![Binary(Add, 0, 0, 1); 255];
        full.push(Return(0));
        let fourth = vec![
            Imm(2, 0x5bad_f00d),
            Binary(Xor, 3, 0, 2),
            Binary(Shl, 4, 3, 1),
            Binary(Shr, 5, 3, 1),
            Binary(Lt, 6, 0, 2),
            Binary(Select, 6, 4, 5),
            Return(6),
        ];
        for (i, p) in [vec![Return(0)], mul, full, fourth].into_iter().enumerate() {
            let encoded: Vec<u8> = p.into_iter().flat_map(|op| op.encode().unwrap()).collect();
            assert_eq!(encoded, program(i).unwrap());
        }
    }

    #[test]
    fn exact_layout_checks_tail_code_and_guards() {
        for id in 0..4 {
            let (before, after) = frames(id).unwrap();
            let ops = program(id).unwrap();
            assert_eq!(&after[OPS..OPS + ops.len()], ops);
            assert!(after[OPS + ops.len()..OPS + PAGE].iter().all(|&b| b == 0));
            for (i, (&a, &b)) in before.iter().zip(&after).enumerate() {
                if (DST..DST + 4 * N as usize).contains(&i) {
                    assert_eq!(a, !b)
                } else {
                    assert_eq!(a, b)
                }
            }
            compare(&after, &after).unwrap();
            assert!(compare(&before, &after).is_err());
            assert!(compare(&after[1..], &after).is_err());
            let mut dirty = after.clone();
            for index in
                (0..9)
                    .map(|p| p * PAGE)
                    .chain([DST + 4 * N as usize, OPS + ops.len(), TOTAL - 1])
            {
                dirty[index] ^= 1;
                assert!(compare(&dirty, &after).is_err());
                dirty[index] ^= 1;
            }
        }
        assert!(frames(4).is_err());
    }

    #[test]
    fn replay_rejects_reordering_repeated_devices_and_changed_results() {
        let log = expected(PCI).unwrap();
        let check = |s: &str| replay(s, &[PCI.into()], false);
        check(&log).unwrap();
        let fourth = expected_set(PCI, true).unwrap();
        assert!(check(&fourth).is_err());
        replay(&fourth, &[PCI.into()], true).unwrap();
        assert!(replay(&fourth.replace("72eadef3", "00000000"), &[PCI.into()], true).is_err());
        for (a, b) in [
            ("instructions=8", "instructions=7"),
            ("program=1", "program=2"),
            ("5a5aac70", "5a5aac71"),
            ("38477020", "ffffffff"),
            ("b0b86072", "b0b86070"),
            ("cleanup=ok", "cleanup=error"),
            ("checked=36864", "checked=0"),
        ] {
            assert_ne!(log, log.replace(a, b));
            assert!(check(&log.replace(a, b)).is_err());
        }
        assert!(check(log.trim_end()).is_err());
        assert!(replay(&log.repeat(2), &[PCI.into(), PCI.into()], false).is_err());
    }

    #[test]
    fn debugger_checks_both_uniform_loads_and_all_three_submissions() {
        let mut log = String::new();
        for id in 0..3 {
            log.push_str(&format!(
"CUDA thread hit application kernel entry function breakpoint, 0x00001000 in gcl_interpreter<<<(2,1,1),(128,1,1)>>> ()
program={id}
=> 0x1000 <gcl_interpreter>: IMAD.MOV.U32 R1, RZ, RZ, c[0x0][0x28]
=> 0x1070 <gcl_interpreter+112>: ULDC.64 UR6, c[0x0][0x118]
=> 0x1080 <gcl_interpreter+128>: IADD3 R11, R2.reuse, c[0x0][0x174], RZ
UR6 0x0 0
UR7 0x0 0
=> 0x10f0 <gcl_interpreter+240>: ULDC.64 UR8, c[0x0][0x178]
=> 0x1100 <gcl_interpreter+256>: LDG.E R12, [R12.64]
UR8 0x80000000 -2147483648
UR9 0x1 1
"));
        }
        log.push_str(&expected(PCI).unwrap());
        log.push_str("[Inferior 1 (process 42) exited normally]\n");
        debug(&log, PCI).unwrap();
        for (a, b) in [
            ("UR6 0x0", "UR6 0x1"),
            ("UR7 0x0", "UR7 0x01"),
            ("0x118", "0x178"),
            ("0x1070", "0x1080"),
            ("UR9 0x1 1", "UR9 0x2 2"),
            ("UR8 0x80000000", "UR8 0x0"),
            ("program=2", "program=1"),
            ("exited normally", "exited"),
            ("<<<(2", "<<<(1"),
        ] {
            assert!(debug(&log.replacen(a, b, 1), PCI).is_err(), "{a}");
        }
    }
}
