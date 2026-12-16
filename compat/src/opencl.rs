//! Direct-link OpenCL host transfer ABI. Every command completes before
//! return. Kernels, callbacks, events and out-of-order queues are unsupported.
//!
//! # Safety
//! Callers supply valid C input ranges, output storage and terminated property
//! lists per CL/cl.h. Object handles are opaque tokens, never host pointers.
//! No host pointer is retained beyond a call.
use crate::Transport;
use crate::{engine, selected, transport::CPU_ID};
use std::{
    collections::HashMap,
    ffi::{c_char, c_void},
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::{self, null_mut},
    sync::{Arc, LazyLock, Mutex, MutexGuard},
};

type H = *mut c_void;
type Notify = unsafe extern "system" fn(*const c_char, *const c_void, usize, H);
type Cl<T> = Result<T, i32>;
const PLATFORM: usize = 0x4743_4c01;
const DEVICE: usize = 0x4743_4c02;
const MAX_BUFFER: usize = 64 << 20;
const DEVICE_NOT_FOUND: i32 = -1;
const DEVICE_UNAVAILABLE: i32 = -2;
const ALLOCATION_FAILED: i32 = -4;
const RESOURCES: i32 = -5;
const OVERLAP: i32 = -8;
const VALUE: i32 = -30;
const DEVICE_TYPE: i32 = -31;
const BAD_PLATFORM: i32 = -32;
const BAD_DEVICE: i32 = -33;
const CONTEXT: i32 = -34;
const QUEUE_PROPS: i32 = -35;
const QUEUE: i32 = -36;
const HOST_PTR: i32 = -37;
const MEMORY: i32 = -38;
const WAIT_LIST: i32 = -57;
const UNSUPPORTED: i32 = -59;
const BUFFER_SIZE: i32 = -61;
const PROPERTY: i32 = -64;

fn boundary<T>(f: impl FnOnce() -> Cl<T>) -> Cl<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(Err(RESOURCES))
}

fn status(f: impl FnOnce() -> Cl<()>) -> i32 {
    boundary(f).err().unwrap_or(0)
}

fn create(err: *mut i32, f: impl FnOnce() -> Cl<usize>) -> H {
    let result = boundary(f);
    if !err.is_null() {
        unsafe { err.write(result.as_ref().err().copied().unwrap_or(0)) };
    }
    result.map_or(null_mut(), ptr::without_provenance_mut)
}

fn enumerate(id: usize, n: u32, out: *mut H, count: *mut u32) -> Cl<()> {
    if (out.is_null() && count.is_null()) || (!out.is_null() && n == 0) {
        return Err(VALUE);
    }
    unsafe {
        if !count.is_null() {
            count.write(1);
        }
        if !out.is_null() {
            out.write(ptr::without_provenance_mut(id));
        }
    }
    Ok(())
}

fn info(bytes: &[u8], capacity: usize, out: H, size: *mut usize) -> Cl<()> {
    if !out.is_null() && capacity < bytes.len() {
        return Err(VALUE);
    }
    unsafe {
        if !out.is_null() {
            ptr::copy_nonoverlapping(bytes.as_ptr(), out.cast(), bytes.len());
        }
        if !size.is_null() {
            size.write(bytes.len());
        }
    }
    Ok(())
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clGetPlatformIDs(n: u32, out: *mut H, count: *mut u32) -> i32 {
    status(|| enumerate(PLATFORM, n, out, count))
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clGetPlatformInfo(
    p: H,
    key: u32,
    cap: usize,
    out: H,
    len: *mut usize,
) -> i32 {
    status(|| {
        if p.addr() != PLATFORM {
            return Err(BAD_PLATFORM);
        }
        let text: &[u8] = match key {
            0x0900 => b"GCL_TRANSFER_SUBSET\0",
            0x0901 => b"OpenCL 1.2 GCL transfer subset\0",
            0x0902 if std::env::var("GCL_TRANSPORT").as_deref() == Ok(CPU_ID) => {
                b"GCL CPU test transfers\0"
            }
            0x0902 => b"GPU Compute Lab Vulkan transfers\0",
            0x0903 => b"GPU Compute Lab\0",
            0x0904 => b"\0",
            _ => return Err(VALUE),
        };
        info(text, cap, out, len)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clGetDeviceIDs(
    p: H,
    kind: u64,
    n: u32,
    out: *mut H,
    count: *mut u32,
) -> i32 {
    status(|| {
        if p.addr() != PLATFORM {
            return Err(BAD_PLATFORM);
        }
        if kind == 0 || (kind != 0xffff_ffff && kind & !0x1f != 0) {
            return Err(DEVICE_TYPE);
        }
        let matches = selected().is_ok_and(|id| kind & if id == CPU_ID { 3 } else { 5 } != 0);
        if !matches {
            if !count.is_null() {
                unsafe { count.write(0) }
            }
            return Err(DEVICE_NOT_FOUND);
        }
        enumerate(DEVICE, n, out, count)
    })
}

fn pci_info(pci: &str) -> Cl<[u8; 16]> {
    let mut parts = pci.split([':', '.']);
    let mut bytes = [0; 16];
    for word in bytes.as_chunks_mut::<4>().0 {
        let part = parts.next().ok_or(BAD_DEVICE)?;
        *word = u32::from_str_radix(part, 16)
            .map_err(|_| BAD_DEVICE)?
            .to_ne_bytes();
    }
    if parts.next().is_some() {
        return Err(BAD_DEVICE);
    }
    Ok(bytes)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clGetDeviceInfo(
    d: H,
    key: u32,
    cap: usize,
    out: H,
    len: *mut usize,
) -> i32 {
    status(|| {
        if d.addr() != DEVICE {
            return Err(BAD_DEVICE);
        }
        let pci = selected().map_err(|_| DEVICE_UNAVAILABLE)?;
        let cpu = pci == CPU_ID;
        let put = |bytes: &[u8]| info(bytes, cap, out, len);
        match key {
            0x1000 if cpu => put(&2u64.to_ne_bytes()), // CL_DEVICE_TYPE_CPU
            0x1000 => put(&4u64.to_ne_bytes()),        // CL_DEVICE_TYPE_GPU
            0x100d => put(&64u32.to_ne_bytes()),
            0x1010 => put(&(MAX_BUFFER as u64).to_ne_bytes()),
            0x1016 | 0x1028 | 0x103e => put(&0u32.to_ne_bytes()), // images, compiler, linker
            0x1026 | 0x1027 | 0x1047 => put(&1u32.to_ne_bytes()),
            0x102a => put(&0u64.to_ne_bytes()),
            0x102b if cpu => put(b"GCL CPU test memory\0"),
            0x102b => put(format!("GCL Vulkan GPU {pci}\0").as_bytes()),
            0x102c => put(b"GPU Compute Lab\0"),
            0x102d => put(concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes()),
            0x102e => put(b"GCL_TRANSFER_SUBSET\0"),
            0x102f => put(b"OpenCL 1.2 GCL transfer subset\0"),
            0x1030 if cpu => put(b"\0"),
            0x1030 => put(b"cl_khr_pci_bus_info\0"),
            0x1031 => put(&PLATFORM.to_ne_bytes()),
            0x410f if !cpu => put(&pci_info(&pci)?),
            _ => Err(VALUE),
        }
    })
}

#[derive(Clone, Copy)]
struct Buffer {
    context: usize,
    id: u64,
    size: usize,
}

#[derive(Clone, Copy)]
enum Object {
    Context,
    Queue(usize),
    Mem(Buffer),
}

#[derive(Default)]
struct Registry {
    next: usize,
    objects: HashMap<usize, Object>,
    // Keep the arena alive when the application releases its context first.
    arena: Option<Arc<Mutex<Transport>>>,
}

static OBJECTS: LazyLock<Mutex<Registry>> = LazyLock::new(|| Mutex::new(Registry::default()));

fn registry() -> Cl<MutexGuard<'static, Registry>> {
    OBJECTS.lock().map_err(|_| RESOURCES)
}

impl Registry {
    fn reserve(&mut self) -> Cl<usize> {
        self.objects.try_reserve(1).map_err(|_| RESOURCES)?;
        self.next = self.next.checked_add(1).ok_or(RESOURCES)?;
        DEVICE.checked_add(self.next).ok_or(RESOURCES)
    }
    fn arena(&self) -> Cl<MutexGuard<'_, Transport>> {
        crate::device().map_err(|_| DEVICE_UNAVAILABLE)?;
        self.for_release()
    }
    fn for_release(&self) -> Cl<MutexGuard<'_, Transport>> {
        self.arena
            .as_ref()
            .ok_or(RESOURCES)?
            .lock()
            .map_err(|_| RESOURCES)
    }
    fn context(&self, context: H) -> Cl<()> {
        match self.objects.get(&context.addr()) {
            Some(Object::Context) => Ok(()),
            _ => Err(CONTEXT),
        }
    }
    fn queue(&self, queue: H) -> Cl<usize> {
        match self.objects.get(&queue.addr()) {
            Some(Object::Queue(c)) => Ok(*c),
            _ => Err(QUEUE),
        }
    }
    fn buffer(&self, ctx: usize, mem: H, offset: usize, size: usize) -> Cl<u64> {
        let Some(Object::Mem(b)) = self.objects.get(&mem.addr()) else {
            return Err(MEMORY);
        };
        if ctx != b.context {
            return Err(CONTEXT);
        }
        if size == 0 || (offset | size) & 3 != 0 || offset > b.size || size > b.size - offset {
            return Err(VALUE);
        }
        Ok(b.id)
    }
    fn remove(&mut self, h: H) {
        self.objects.remove(&h.addr());
        if self.objects.is_empty() {
            self.arena = None;
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clCreateContext(
    props: *const isize,
    n: u32,
    devices: *const H,
    notify: Option<Notify>,
    user: H,
    err: *mut i32,
) -> H {
    create(err, || {
        if n != 1 || devices.is_null() || (notify.is_none() && !user.is_null()) {
            return Err(VALUE);
        }
        if notify.is_some() {
            return Err(UNSUPPORTED);
        }
        unsafe {
            if devices.read().addr() != DEVICE {
                return Err(BAD_DEVICE);
            }
            if !props.is_null() && props.read() != 0 {
                if props.read() != 0x1084 || props.add(2).read() != 0 {
                    return Err(PROPERTY);
                }
                if props.add(1).read() as usize != PLATFORM {
                    return Err(BAD_PLATFORM);
                }
            }
        }
        selected().map_err(|_| DEVICE_UNAVAILABLE)?;
        let mut r = registry()?;
        let id = r.reserve()?;
        if r.arena.is_none() {
            r.arena = Some(engine().map_err(|_| DEVICE_UNAVAILABLE)?);
        }
        r.objects.insert(id, Object::Context);
        Ok(id)
    })
}

fn new_queue(c: H, d: H, flags: u64) -> Cl<usize> {
    let mut r = registry()?;
    r.context(c)?;
    if d.addr() != DEVICE {
        return Err(BAD_DEVICE);
    }
    if flags != 0 {
        return Err(QUEUE_PROPS);
    }
    crate::device().map_err(|_| DEVICE_UNAVAILABLE)?;
    let id = r.reserve()?;
    r.objects.insert(id, Object::Queue(c.addr()));
    Ok(id)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clCreateCommandQueue(c: H, d: H, flags: u64, err: *mut i32) -> H {
    create(err, || new_queue(c, d, flags))
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clCreateCommandQueueWithProperties(
    c: H,
    d: H,
    props: *const u64,
    err: *mut i32,
) -> H {
    create(err, || {
        if !props.is_null() && unsafe { props.read() } != 0 {
            unsafe {
                if props.read() != 0x1093 || props.add(2).read() != 0 {
                    return Err(VALUE);
                }
                return new_queue(c, d, props.add(1).read());
            }
        }
        new_queue(c, d, 0)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clCreateBuffer(
    c: H,
    flags: u64,
    size: usize,
    host: H,
    err: *mut i32,
) -> H {
    create(err, || {
        let mut r = registry()?;
        r.context(c)?;
        if !matches!(flags, 0 | 1 | 2 | 4) {
            return Err(VALUE);
        }
        if !host.is_null() {
            return Err(HOST_PTR);
        }
        if size == 0 || size > MAX_BUFFER || size & 3 != 0 {
            return Err(BUFFER_SIZE);
        }
        let key = r.reserve()?;
        let id = crate::placement::allocate(&mut *r.arena()?, size)
            .map_err(|_| ALLOCATION_FAILED)?
            .id;
        r.objects.insert(
            key,
            Object::Mem(Buffer {
                context: c.addr(),
                id,
                size,
            }),
        );
        Ok(key)
    })
}

fn events(n: u32, list: *const H, out: *mut H) -> Cl<()> {
    if (n == 0) != list.is_null() {
        return Err(WAIT_LIST);
    }
    if n != 0 || !out.is_null() {
        return Err(UNSUPPORTED);
    }
    Ok(())
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clEnqueueWriteBuffer(
    q: H,
    mem: H,
    blocking: u32,
    off: usize,
    n: usize,
    src: *const c_void,
    wait: u32,
    list: *const H,
    event: *mut H,
) -> i32 {
    status(|| {
        let r = registry()?;
        let id = r.buffer(r.queue(q)?, mem, off, n)?;
        events(wait, list, event)?;
        if src.is_null() {
            return Err(VALUE);
        }
        if blocking != 1 {
            return Err(UNSUPPORTED);
        }
        let bytes = unsafe { std::slice::from_raw_parts(src.cast::<u8>(), n) };
        r.arena()?.write(id, off, bytes).map_err(|_| RESOURCES)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clEnqueueReadBuffer(
    q: H,
    mem: H,
    blocking: u32,
    off: usize,
    n: usize,
    dst: H,
    wait: u32,
    list: *const H,
    event: *mut H,
) -> i32 {
    status(|| {
        let r = registry()?;
        let id = r.buffer(r.queue(q)?, mem, off, n)?;
        events(wait, list, event)?;
        if dst.is_null() {
            return Err(VALUE);
        }
        if blocking != 1 {
            return Err(UNSUPPORTED);
        }
        // C callers may supply uninitialized output. Commit only a successful
        // device readback and never create a Rust slice over uninitialized bytes.
        let mut bytes = vec![0u8; n];
        r.arena()?
            .read(id, off, &mut bytes)
            .map_err(|_| RESOURCES)?;
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), dst.cast(), n) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clEnqueueCopyBuffer(
    q: H,
    src: H,
    dst: H,
    from: usize,
    to: usize,
    n: usize,
    wait: u32,
    list: *const H,
    event: *mut H,
) -> i32 {
    status(|| {
        let r = registry()?;
        let ctx = r.queue(q)?;
        let a = r.buffer(ctx, src, from, n)?;
        let b = r.buffer(ctx, dst, to, n)?;
        events(wait, list, event)?;
        if a == b {
            return Err(if from.abs_diff(to) < n {
                OVERLAP
            } else {
                UNSUPPORTED
            });
        }
        r.arena()?.copy(a, b, from, to, n).map_err(|_| RESOURCES)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clEnqueueFillBuffer(
    q: H,
    mem: H,
    pattern: *const c_void,
    width: usize,
    off: usize,
    n: usize,
    wait: u32,
    list: *const H,
    event: *mut H,
) -> i32 {
    status(|| {
        let r = registry()?;
        let id = r.buffer(r.queue(q)?, mem, off, n)?;
        events(wait, list, event)?;
        if pattern.is_null() || width != 4 {
            return Err(VALUE);
        }
        let value = unsafe { pattern.cast::<u32>().read_unaligned() };
        r.arena()?.fill(id, off, n, value).map_err(|_| RESOURCES)
    })
}

fn synchronize(q: H) -> i32 {
    // Synchronous submission makes both calls equivalent. Check the shared
    // device state even when this queue has no more commands to submit.
    status(|| {
        let r = registry()?;
        r.queue(q)?;
        r.arena()?.synchronize().map_err(|_| RESOURCES)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clFlush(q: H) -> i32 {
    synchronize(q)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clFinish(q: H) -> i32 {
    synchronize(q)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clReleaseMemObject(mem: H) -> i32 {
    status(|| {
        let mut r = registry()?;
        let Some(Object::Mem(b)) = r.objects.get(&mem.addr()) else {
            return Err(MEMORY);
        };
        r.for_release()?.free(b.id).map_err(|_| RESOURCES)?;
        r.remove(mem);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clReleaseCommandQueue(q: H) -> i32 {
    status(|| {
        let mut r = registry()?;
        r.queue(q)?;
        r.remove(q);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn clReleaseContext(c: H) -> i32 {
    status(|| {
        let mut r = registry()?;
        r.context(c)?;
        r.remove(c);
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_info_checks_size_before_writing() {
        let mut p = null_mut();
        let mut n = 0;
        let mut sentinel = [42u8; 2];
        unsafe {
            assert_eq!(clGetPlatformIDs(0, &mut p, null_mut()), VALUE);
            assert_eq!(clGetPlatformIDs(1, &mut p, null_mut()), 0);
            assert_eq!(clGetPlatformInfo(p, 0x0902, 0, null_mut(), &mut n), 0);
            assert!(n > sentinel.len());
            assert_eq!(
                clGetPlatformInfo(p, 0x0902, 2, sentinel.as_mut_ptr().cast(), null_mut()),
                VALUE
            );
            assert_eq!(sentinel, [42; 2]);
        }
    }

    #[test]
    fn no_dereference_of_foreign_handles() {
        let bad = ptr::without_provenance_mut(usize::MAX);
        let mut err = 0;
        unsafe {
            assert_eq!(clFinish(bad), QUEUE);
            assert_eq!(clReleaseMemObject(bad), MEMORY);
            assert_eq!(clReleaseContext(bad), CONTEXT);
            assert!(clCreateBuffer(bad, 0, 16, null_mut(), &mut err).is_null());
            assert_eq!(err, CONTEXT);
            assert_eq!(
                clGetDeviceInfo(bad, 0x102b, 0, null_mut(), null_mut()),
                BAD_DEVICE
            );
        }
    }

    #[test]
    fn reject_wrong_context_ranges_and_released_buffers() {
        let mut r = Registry::default();
        let key = r.reserve().unwrap();
        let h = ptr::without_provenance_mut(key);
        r.objects.insert(
            key,
            Object::Mem(Buffer {
                context: 3,
                id: 27,
                size: 12,
            }),
        );
        assert_eq!(r.buffer(3, h, 4, 8), Ok(27));
        assert_eq!(r.buffer(4, h, 4, 8), Err(CONTEXT));
        for (off, n) in [(0, 0), (1, 4), (0, 3), (8, 8), (usize::MAX - 3, 8)] {
            assert_eq!(r.buffer(3, h, off, n), Err(VALUE));
        }
        r.remove(h);
        assert_eq!(r.buffer(3, h, 0, 4), Err(MEMORY));
        assert_ne!(r.reserve().unwrap(), key);
    }

    #[test]
    fn reject_event_requests_and_bad_pci() {
        assert_eq!(events(1, ptr::null(), null_mut()), Err(WAIT_LIST));
        assert_eq!(events(0, ptr::null(), &mut null_mut()), Err(UNSUPPORTED));
        assert!(pci_info("bad").is_err());
        assert_eq!(pci_info("0000:21:00.0").unwrap()[4..8], 33u32.to_ne_bytes());
    }
}
