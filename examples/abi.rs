//! Independent OpenCL 1.2 / CUDA Driver API transfer client.
//! Usage: abi opencl|cuda <absolute path to a trusted library> <dddd:bb:dd.f>
use libloading::Library;
use std::{
    ffi::{CStr, c_char, c_void},
    path::Path,
    ptr::{null, null_mut},
    time::Instant,
};

type H = *mut c_void;
type R<T> = Result<T, String>;
type Report = (u64, u128);
const WORDS: usize = 1025;
const BYTES: usize = WORDS * 4;
const COPY: usize = BYTES - 12;
const FILL: u32 = 0xdead_beef;

fn benchmark(mut transfer: impl FnMut(&[u32], &mut [u32]) -> R<()>) -> R<Report> {
    let mut times = [0; 9];
    let mut checksum = 0u64;
    for round in 0..=times.len() {
        // Vary the data to catch stale readbacks without timing CPU preparation.
        let src: [u32; WORDS] =
            std::array::from_fn(|i| (i as u32).wrapping_mul(0x9e37_79b9) ^ round as u32);
        let mut dst = [!FILL; WORDS];
        let start = Instant::now();
        transfer(&src, &mut dst)?;
        let elapsed = start.elapsed().as_nanos();
        if round > 0 {
            times[round - 1] = elapsed;
        }
        let mut expected = [FILL; WORDS];
        expected[2..WORDS - 1].copy_from_slice(&src[1..WORDS - 2]);
        for (i, (&got, want)) in dst.iter().zip(expected).enumerate() {
            if got != want {
                return Err(format!("round {round} word {i}: {got:08x} != {want:08x}"));
            }
            checksum = checksum.rotate_left(7).wrapping_add(got.into());
        }
    }
    times.sort_unstable();
    Ok((checksum, times[4]))
}

fn pci(s: &str) -> R<String> {
    let invalid = || format!("invalid PCI address {s:?}");
    let s = if s.len() == 16 {
        s.strip_prefix("0000").ok_or_else(invalid)?
    } else {
        s
    };
    let (domain, rest) = s.split_once(':').ok_or_else(invalid)?;
    let (bus, rest) = rest.split_once(':').ok_or_else(invalid)?;
    let (dev, func) = rest.split_once('.').ok_or_else(invalid)?;
    let fields = [domain, bus, dev, func];
    if fields.map(str::len) != [4, 2, 2, 1]
        || !fields
            .iter()
            .all(|f| f.bytes().all(|b| b.is_ascii_hexdigit()))
        || dev.as_bytes()[0] > b'1'
        || func.as_bytes()[0] > b'7'
    {
        return Err(invalid());
    }
    Ok(s.to_ascii_lowercase())
}

fn check(name: &str, rc: i32) -> R<()> {
    if rc == 0 {
        Ok(())
    } else {
        Err(format!("{name} returned {rc}"))
    }
}

// Load all symbols before allocating anything. The caller keeps the library
// alive through the last release. Signatures follow cl.h and cuda.h (64-bit).
macro_rules! load {
    ($lib:ident; $($name:ident($($arg:ty),*) -> $ret:ty;)+) => {$(
        #[allow(non_snake_case)]
        let $name = unsafe {
            *$lib.get::<unsafe extern "system" fn($($arg),*) -> $ret>(
                stringify!($name).as_bytes()).map_err(|e| e.to_string())?
        };
    )+};
}

macro_rules! call {
    ($name:ident($($arg:expr),*)) => { check(stringify!($name), $name($($arg),*)) };
}

type Release = Box<dyn FnOnce() -> R<()>>;
fn scoped(run: impl FnOnce(&mut Vec<Release>) -> R<Report>) -> R<Report> {
    let mut releases = Vec::new();
    let mut result = run(&mut releases);
    for release in releases.into_iter().rev() {
        if let Err(e) = release() {
            result = Err(match result {
                Ok(_) => e,
                Err(prev) => format!("{prev}, {e}"),
            });
        }
    }
    result
}

fn cuda(lib: &Library, target: &str) -> R<Report> {
    load!(lib;
        cuInit(u32) -> i32;
        cuDeviceGetCount(*mut i32) -> i32;
        cuDeviceGet(*mut i32,i32) -> i32;
        cuDeviceGetPCIBusId(*mut c_char,i32,i32) -> i32;
        cuCtxCreate_v2(*mut H,u32,i32) -> i32;
        cuCtxDestroy_v2(H) -> i32;
        cuCtxSynchronize() -> i32;
        cuMemAlloc_v2(*mut u64,usize) -> i32;
        cuMemFree_v2(u64) -> i32;
        cuMemsetD32_v2(u64,u32,usize) -> i32;
        cuMemcpyHtoD_v2(u64,*const c_void,usize) -> i32;
        cuMemcpyDtoD_v2(u64,u64,usize) -> i32;
        cuMemcpyDtoH_v2(H,u64,usize) -> i32;
    );
    // SAFETY: all calls run on the context's thread. Host slices remain
    // allocated through synchronization and both device ranges fit BYTES.
    unsafe {
        call!(cuInit(0))?;
        let mut count = 0;
        call!(cuDeviceGetCount(&mut count))?;
        let mut selected = None;
        for ordinal in 0..count {
            let mut dev = 0;
            call!(cuDeviceGet(&mut dev, ordinal))?;
            let mut id = [0u8; 32];
            call!(cuDeviceGetPCIBusId(
                id.as_mut_ptr().cast(),
                id.len() as i32,
                dev
            ))?;
            let address = CStr::from_bytes_until_nul(&id).map_err(|e| e.to_string())?;
            if pci(&address.to_string_lossy())? == target && selected.replace(dev).is_some() {
                return Err(format!("ambiguous CUDA PCI {target}"));
            }
        }
        let dev = selected.ok_or_else(|| format!("no CUDA device at {target}"))?;
        scoped(|release| {
            let mut ctx = null_mut();
            call!(cuCtxCreate_v2(&mut ctx, 0, dev))?;
            release.push(Box::new(move || call!(cuCtxDestroy_v2(ctx))));
            let mut allocate = || {
                let mut ptr = 0;
                call!(cuMemAlloc_v2(&mut ptr, BYTES))?;
                release.push(Box::new(move || call!(cuMemFree_v2(ptr))));
                Ok::<_, String>(ptr)
            };
            let (a, b) = (allocate()?, allocate()?);
            call!(cuMemsetD32_v2(b, FILL, WORDS))?;
            call!(cuCtxSynchronize())?;
            benchmark(|src, dst| {
                call!(cuMemcpyHtoD_v2(a, src.as_ptr().cast(), BYTES))?;
                call!(cuMemcpyDtoD_v2(b + 8, a + 4, COPY))?;
                call!(cuMemcpyDtoH_v2(dst.as_mut_ptr().cast(), b, BYTES))?;
                call!(cuCtxSynchronize())
            })
        })
    }
}

// AMD's extension lacks a domain. Resolve it only when unambiguous.
fn amd_pci(suffix: &str) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let mut matches = std::fs::read_dir("/sys/bus/pci/devices")
            .ok()?
            .filter_map(|entry| {
                let e = entry.ok()?;
                let id = e.file_name().into_string().ok()?;
                (id.get(5..)? == suffix
                    && std::fs::read_to_string(e.path().join("vendor"))
                        .ok()?
                        .trim()
                        == "0x1002")
                    .then_some(id)
            });
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    }
    #[cfg(not(target_os = "linux"))]
    cfg!(windows).then(|| format!("0000:{suffix}"))
}

type Info = unsafe extern "system" fn(H, u32, usize, H, *mut usize) -> i32;
fn cl_pci(info: Info, d: H) -> R<Option<String>> {
    // SAFETY: d is an enumerated device and the result arrays are sized
    // for cl_device_pci_bus_info_khr and cl_device_topology_amd respectively.
    unsafe {
        let mut id = [0u32; 4];
        let mut n = 0;
        let rc = info(d, 0x410f, size_of_val(&id), id.as_mut_ptr().cast(), &mut n);
        if rc == 0 && n == size_of_val(&id) {
            let [dom, bus, dev, f] = id;
            return Ok(Some(format!("{dom:04x}:{bus:02x}:{dev:02x}.{f:x}")));
        }
        if rc != -30 {
            check("CL_DEVICE_PCI_BUS_INFO_KHR", rc)?;
        }
        call!(info(d, 0x1030, 0, null_mut(), &mut n))?;
        let mut ext = vec![0u8; n];
        call!(info(d, 0x1030, n, ext.as_mut_ptr().cast(), null_mut()))?;
        if !ext
            .split(|&b| b == 0 || b == b' ')
            .any(|s| s == b"cl_amd_device_attribute_query")
        {
            return Ok(None);
        }
        let mut raw = [0u32; 6];
        call!(info(
            d,
            0x4037,
            size_of_val(&raw),
            raw.as_mut_ptr().cast(),
            &mut n
        ))?;
        if n != size_of_val(&raw) || raw[0] != 1 {
            return Ok(None);
        }
        let [_, bus, dev, f] = raw[5].to_ne_bytes();
        Ok(amd_pci(&format!("{bus:02x}:{dev:02x}.{f:x}")))
    }
}

fn ids(name: &str, enumerate: impl Fn(u32, *mut H, *mut u32) -> i32) -> R<Vec<H>> {
    let mut n = 0;
    let rc = enumerate(0, null_mut(), &mut n);
    if rc == -1 && name == "clGetDeviceIDs" {
        return Ok(vec![]);
    }
    check(name, rc)?;
    let mut out = vec![null_mut(); n as usize];
    if n > 0 {
        check(name, enumerate(n, out.as_mut_ptr(), null_mut()))?;
    }
    out.retain(|p| !p.is_null());
    Ok(out)
}

fn opencl(lib: &Library, target: &str) -> R<Report> {
    type Notify = unsafe extern "system" fn(*const c_char, *const c_void, usize, H);
    load!(lib;
        clGetPlatformIDs(u32,*mut H,*mut u32) -> i32;
        clGetDeviceIDs(H,u64,u32,*mut H,*mut u32) -> i32;
        clGetDeviceInfo(H,u32,usize,H,*mut usize) -> i32;
        clCreateContext(*const isize,u32,*const H,Option<Notify>,H,*mut i32) -> H;
        clCreateCommandQueue(H,H,u64,*mut i32) -> H;
        clCreateBuffer(H,u64,usize,H,*mut i32) -> H;
        clReleaseMemObject(H) -> i32;
        clReleaseCommandQueue(H) -> i32;
        clReleaseContext(H) -> i32;
        clEnqueueFillBuffer(H,H,*const c_void,usize,usize,usize,u32,*const H,*mut H) -> i32;
        clEnqueueWriteBuffer(H,H,u32,usize,usize,*const c_void,u32,*const H,*mut H) -> i32;
        clEnqueueReadBuffer(H,H,u32,usize,usize,H,u32,*const H,*mut H) -> i32;
        clEnqueueCopyBuffer(H,H,H,usize,usize,usize,u32,*const H,*mut H) -> i32;
        clFinish(H) -> i32;
    );
    // No event dependencies or output event on this in-order queue.
    macro_rules! enqueue {
        ($name:ident($($arg:expr),*)) => { call!($name($($arg),*, 0, null(), null_mut())) };
    }
    // SAFETY: handles belong to the selected device and live through clFinish.
    // The in-order queue uses blocking reads/writes to live host slices.
    unsafe {
        let mut selected = None;
        for p in ids("clGetPlatformIDs", |n, o, c| clGetPlatformIDs(n, o, c))? {
            for d in ids("clGetDeviceIDs", |n, o, c| clGetDeviceIDs(p, 4, n, o, c))? {
                if cl_pci(clGetDeviceInfo, d)?.as_deref() == Some(target)
                    && selected.replace((p, d)).is_some()
                {
                    return Err(format!("ambiguous OpenCL PCI {target}"));
                }
            }
        }
        let (p, d) = selected.ok_or_else(|| format!("no OpenCL GPU at {target}"))?;
        scoped(|release| {
            let mut create =
                |name, make: &dyn Fn(*mut i32) -> H, free: unsafe extern "system" fn(H) -> i32| {
                    let mut rc = 0;
                    let obj = make(&mut rc);
                    check(name, rc)?;
                    if obj.is_null() {
                        return Err(format!("{name} returned null"));
                    }
                    release.push(Box::new(move || check("clRelease", free(obj))));
                    Ok(obj)
                };
            let props = [0x1084, p as isize, 0];
            let ctx = create(
                "clCreateContext",
                &|e| clCreateContext(props.as_ptr(), 1, &d, None, null_mut(), e),
                clReleaseContext,
            )?;
            let q = create(
                "clCreateCommandQueue",
                &|e| clCreateCommandQueue(ctx, d, 0, e),
                clReleaseCommandQueue,
            )?;
            let mut allocate = || {
                create(
                    "clCreateBuffer",
                    &|e| clCreateBuffer(ctx, 1, BYTES, null_mut(), e),
                    clReleaseMemObject,
                )
            };
            let (a, b) = (allocate()?, allocate()?);
            let pattern = (&FILL as *const u32).cast();
            enqueue!(clEnqueueFillBuffer(q, b, pattern, 4, 0, BYTES))?;
            call!(clFinish(q))?;
            benchmark(|src, dst| {
                let input = src.as_ptr().cast();
                let output = dst.as_mut_ptr().cast();
                enqueue!(clEnqueueWriteBuffer(q, a, 1, 0, BYTES, input))?;
                enqueue!(clEnqueueCopyBuffer(q, a, b, 4, 8, COPY))?;
                enqueue!(clEnqueueReadBuffer(q, b, 1, 0, BYTES, output))?;
                call!(clFinish(q))
            })
        })
    }
}

fn main() -> R<()> {
    const USAGE: &str = "usage: abi opencl|cuda <absolute library path> <dddd:bb:dd.f>";
    let args: Vec<_> = std::env::args().collect();
    let [_, api, file, address] = args.as_slice() else {
        return Err(USAGE.into());
    };
    let run = match api.as_str() {
        "opencl" => opencl,
        "cuda" => cuda,
        _ => return Err(USAGE.into()),
    };
    let target = pci(address)?;
    if !Path::new(file).is_absolute() || !Path::new(file).is_file() {
        return Err(USAGE.into());
    }
    // SAFETY: the operator supplies a trusted native library for this ABI.
    let lib = unsafe { Library::new(file) }.map_err(|e| e.to_string())?;
    let (checksum, median) = run(&lib, &target)?;
    println!(
        "PASS api={api} pci={target} bytes={BYTES} copy_bytes={COPY} checksum={checksum:016x} warmup=1 samples=9 median_ns={median}"
    );
    Ok(())
}

#[test]
fn oracle_checks_every_round() {
    let mut first = None;
    let report = benchmark(|src, dst| {
        dst.fill(FILL);
        dst[2..1024].copy_from_slice(&src[1..1023]);
        first.get_or_insert_with(|| dst.to_vec());
        Ok(())
    })
    .unwrap();
    assert_eq!(report.0, 0x7d6a_a6d9_a6f4_96cd);
    let stale = first.unwrap();
    let error = benchmark(|_, dst| {
        dst.copy_from_slice(&stale);
        Ok(())
    })
    .unwrap_err();
    assert!(error.starts_with("round 1 word 2:"));
}

#[test]
fn strict_pci() {
    assert_eq!(pci("00000001:BE:1f.7").unwrap(), "0001:be:1f.7");
    for bad in [
        "",
        "01:00.0",
        "00010000:01:00.0",
        "0000:01:20.0",
        "0000:01:00.8",
    ] {
        assert!(pci(bad).is_err());
    }
}
