//! Explicit, synchronous subset of the 64-bit CUDA Driver API (cuda.h 12.8).
//! The exported handles are process-local tokens, never Vulkan or CPU pointers.
//! No PTX, streams, peer transfers, context stacks or implicit primary contexts.
#![allow(non_snake_case)]

use crate::Transport;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    ffi::{c_char, c_void},
    panic::{AssertUnwindSafe, catch_unwind},
    ptr,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

type Cu<T> = Result<T, i32>;
const INVALID_VALUE: i32 = 1;
const OUT_OF_MEMORY: i32 = 2;
const NOT_INITIALIZED: i32 = 3;
const NO_DEVICE: i32 = 100;
const INVALID_DEVICE: i32 = 101;
const INVALID_CONTEXT: i32 = 201;
const ALREADY_CURRENT: i32 = 202;
const NOT_SUPPORTED: i32 = 801;
const UNKNOWN: i32 = 999;
const MAX_BYTES: usize = 64 << 20;

static SELECTED: OnceLock<String> = OnceLock::new();
static NEXT_CONTEXT: AtomicUsize = AtomicUsize::new(1);
static NEXT_VA: AtomicU64 = AtomicU64::new(0x6000_0000_0000_0000);

fn ffi(f: impl FnOnce() -> Cu<()>) -> i32 {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(())) => 0,
        Ok(Err(code)) => code,
        Err(_) => UNKNOWN,
    }
}

fn selected(dev: i32) -> Cu<&'static str> {
    let pci = SELECTED.get().ok_or(NOT_INITIALIZED)?;
    if dev != 0 || crate::selected().as_ref().ok() != Some(pci) {
        return Err(INVALID_DEVICE);
    }
    Ok(pci)
}

#[derive(Clone, Copy)]
struct Allocation {
    id: u64,
    len: usize,
}

#[derive(Default)]
struct Registry(BTreeMap<u64, Allocation>);

fn reserve(len: usize) -> Cu<u64> {
    if len == 0 || len > MAX_BYTES || !len.is_multiple_of(4) {
        return Err(INVALID_VALUE);
    }
    // 256-byte alignment plus a gap. Never recycle a base across contexts,
    // threads or allocations, even when Vulkan reuses a backing object.
    let span = (len as u64).next_multiple_of(256) + 256;
    NEXT_VA
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            n.checked_add(span)
        })
        .map_err(|_| OUT_OF_MEMORY)
}

impl Registry {
    fn range(&self, address: u64, len: usize) -> Cu<(u64, usize)> {
        if len == 0 || !len.is_multiple_of(4) || !address.is_multiple_of(4) {
            return Err(INVALID_VALUE);
        }
        let (&base, allocation) = self.0.range(..=address).next_back().ok_or(INVALID_VALUE)?;
        let offset = usize::try_from(address - base).map_err(|_| INVALID_VALUE)?;
        if offset
            .checked_add(len)
            .is_none_or(|end| end > allocation.len)
        {
            return Err(INVALID_VALUE);
        }
        Ok((allocation.id, offset))
    }

    fn copy(&self, src: u64, dst: u64, bytes: usize) -> Cu<(u64, u64, usize, usize)> {
        let (a, src_offset) = self.range(src, bytes)?;
        let (b, dst_offset) = self.range(dst, bytes)?;
        if a == b && src_offset.abs_diff(dst_offset) < bytes {
            return Err(INVALID_VALUE);
        }
        Ok((a, b, src_offset, dst_offset))
    }

    fn release(&mut self, mut free: impl FnMut(u64) -> Cu<()>) -> Cu<()> {
        let mut result = Ok(());
        for (_, alloc) in std::mem::take(&mut self.0) {
            result = result.and(free(alloc.id));
        }
        result
    }
}

struct Context {
    token: usize,
    arena: Arc<Mutex<Transport>>,
    memory: Registry,
    readback: Vec<u8>,
    failed: bool,
}

thread_local! {
    // Only the creating thread can reach this registry. Clients explicitly
    // destroy their context before exiting. No Vulkan calls from TLS teardown.
    static CURRENT: RefCell<Option<Context>> = const { RefCell::new(None) };
}

fn local<T>(f: impl FnOnce(&mut Option<Context>) -> Cu<T>) -> Cu<T> {
    CURRENT
        .try_with(|cell| {
            let mut slot = cell.try_borrow_mut().map_err(|_| INVALID_CONTEXT)?;
            f(&mut slot)
        })
        .map_err(|_| INVALID_CONTEXT)?
}

fn current(f: impl FnOnce(&mut Context, &mut Transport) -> Cu<()>) -> Cu<()> {
    selected(0)?;
    local(|slot| {
        let ctx = slot.as_mut().ok_or(INVALID_CONTEXT)?;
        if ctx.failed {
            return Err(UNKNOWN);
        }
        let shared = Arc::clone(&ctx.arena);
        let mut arena = shared.lock().map_err(|_| UNKNOWN)?;
        ctx.failed = true;
        let result = f(ctx, &mut arena);
        // An unconfirmed submission must never turn into a successful sync.
        ctx.failed = result == Err(UNKNOWN);
        result
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn cuInit(flags: u32) -> i32 {
    ffi(|| {
        if flags != 0 {
            return Err(INVALID_VALUE);
        }
        let pci = crate::selected().map_err(|_| NO_DEVICE)?;
        let arena = crate::gpu_engine().map_err(|_| NO_DEVICE)?;
        arena
            .lock()
            .map_err(|_| UNKNOWN)?
            .synchronize()
            .map_err(|_| UNKNOWN)?;
        if SELECTED.get_or_init(|| pci.clone()) != &pci {
            return Err(INVALID_DEVICE);
        }
        Ok(())
    })
}

/// # Safety
/// A non-null output must be writable for one C int.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn cuDeviceGetCount(count: *mut i32) -> i32 {
    ffi(|| {
        selected(0)?;
        if count.is_null() {
            return Err(INVALID_VALUE);
        }
        // SAFETY: output is provided by the caller.
        unsafe { count.write_unaligned(1) };
        Ok(())
    })
}

/// # Safety
/// A non-null output must be writable for one CUdevice.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn cuDeviceGet(device: *mut i32, ordinal: i32) -> i32 {
    ffi(|| {
        selected(ordinal)?;
        if device.is_null() {
            return Err(INVALID_VALUE);
        }
        // SAFETY: validated device ordinal and caller-provided output.
        unsafe { device.write_unaligned(0) };
        Ok(())
    })
}

unsafe fn put_string(out: *mut c_char, cap: i32, text: &str, allow_truncated: bool) -> Cu<()> {
    if cap <= 0 || out.is_null() {
        return Err(INVALID_VALUE);
    }
    let n = text.len().min(cap as usize - 1);
    if !allow_truncated && n != text.len() {
        return Err(INVALID_VALUE);
    }
    // SAFETY: caller supplies cap bytes. The source is private ASCII storage.
    unsafe {
        ptr::copy_nonoverlapping(text.as_ptr(), out.cast(), n);
        out.add(n).write(0);
    }
    Ok(())
}

/// # Safety
/// A non-null name must be writable for len bytes.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn cuDeviceGetName(name: *mut c_char, len: i32, dev: i32) -> i32 {
    ffi(|| {
        let text = format!("GCL Vulkan {}", selected(dev)?);
        // SAFETY: the caller supplies the destination.
        unsafe { put_string(name, len, &text, true) }
    })
}

/// # Safety
/// A non-null bus ID output must be writable for len bytes.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn cuDeviceGetPCIBusId(bus: *mut c_char, len: i32, dev: i32) -> i32 {
    // SAFETY: the caller supplies the destination. Never truncate a PCI ID.
    ffi(|| unsafe { put_string(bus, len, selected(dev)?, false) })
}

/// # Safety
/// A non-null output must be writable for one CUcontext.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn cuCtxCreate_v2(out: *mut *mut c_void, flags: u32, dev: i32) -> i32 {
    ffi(|| {
        selected(dev)?;
        if out.is_null() {
            return Err(INVALID_VALUE);
        }
        if flags != 0 {
            return Err(NOT_SUPPORTED);
        }
        local(|slot| {
            if slot.is_some() {
                return Err(ALREADY_CURRENT);
            }
            let token = NEXT_CONTEXT
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .map_err(|_| OUT_OF_MEMORY)?;
            let arena = crate::gpu_engine().map_err(|_| NO_DEVICE)?;
            arena
                .lock()
                .map_err(|_| UNKNOWN)?
                .synchronize()
                .map_err(|_| UNKNOWN)?;
            *slot = Some(Context {
                token,
                arena,
                memory: Registry::default(),
                readback: Vec::new(),
                failed: false,
            });
            // SAFETY: token is an opaque identifier. It is never dereferenced.
            unsafe { out.write_unaligned(ptr::without_provenance_mut(token)) };
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn cuCtxDestroy_v2(handle: *mut c_void) -> i32 {
    ffi(|| {
        SELECTED.get().ok_or(NOT_INITIALIZED)?;
        local(|slot| {
            if slot.as_ref().is_none_or(|ctx| ctx.token != handle.addr()) {
                return Err(INVALID_CONTEXT);
            }
            // Release only this context's allocations, even if the environment
            // changed after creation. Never resolve a new device for cleanup.
            let mut ctx = slot.take().ok_or(INVALID_CONTEXT)?;
            let mut arena = ctx.arena.lock().map_err(|_| UNKNOWN)?;
            ctx.memory.release(|id| arena.free(id).map_err(|_| UNKNOWN))
        })
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn cuCtxSynchronize() -> i32 {
    // All Transport transfers synchronously wait for completion. The checked
    // context and engine lock enforce that no transfer is still in progress.
    ffi(|| current(|_, arena| arena.synchronize().map_err(|_| UNKNOWN)))
}

/// # Safety
/// A non-null output must be writable for one 64-bit CUdeviceptr.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn cuMemAlloc_v2(out: *mut u64, bytes: usize) -> i32 {
    ffi(|| {
        current(|ctx, arena| {
            if out.is_null() {
                return Err(INVALID_VALUE);
            }
            let base = reserve(bytes)?;
            let id = match crate::placement::allocate(arena, bytes) {
                Ok(storage) => storage.id,
                Err(_) => {
                    // Transport zero-fills new storage. Distinguish a failed queue
                    // submission from an exhausted but otherwise usable heap.
                    arena.synchronize().map_err(|_| UNKNOWN)?;
                    return Err(OUT_OF_MEMORY);
                }
            };
            ctx.memory.0.insert(base, Allocation { id, len: bytes });
            // SAFETY: caller supplies a writable CUdeviceptr output.
            unsafe { out.write_unaligned(base) };
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn cuMemFree_v2(address: u64) -> i32 {
    ffi(|| {
        current(|ctx, arena| {
            let alloc = ctx.memory.0.get(&address).ok_or(INVALID_VALUE)?;
            arena.free(alloc.id).map_err(|_| UNKNOWN)?;
            ctx.memory.0.remove(&address);
            Ok(())
        })
    })
}

/// # Safety
/// src must point to bytes initialized and readable for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn cuMemcpyHtoD_v2(dst: u64, src: *const c_void, bytes: usize) -> i32 {
    ffi(|| {
        current(|ctx, arena| {
            if src.is_null() {
                return Err(INVALID_VALUE);
            }
            let (id, offset) = ctx.memory.range(dst, bytes)?;
            // SAFETY: caller's readable region, bounded by the validated allocation.
            let data = unsafe { std::slice::from_raw_parts(src.cast(), bytes) };
            arena.write(id, offset, data).map_err(|_| UNKNOWN)
        })
    })
}

/// # Safety
/// dst must point to bytes writable for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn cuMemcpyDtoH_v2(dst: *mut c_void, src: u64, bytes: usize) -> i32 {
    ffi(|| {
        current(|ctx, arena| {
            if dst.is_null() {
                return Err(INVALID_VALUE);
            }
            let (id, offset) = ctx.memory.range(src, bytes)?;
            // C callers may pass uninitialized memory. Do not form a Rust slice
            // over it or modify the caller's output after a failed GPU operation.
            let scratch = &mut ctx.readback;
            if bytes > scratch.len() {
                scratch
                    .try_reserve(bytes - scratch.len())
                    .map_err(|_| OUT_OF_MEMORY)?;
                scratch.resize(bytes, 0);
            }
            arena
                .read(id, offset, &mut scratch[..bytes])
                .map_err(|_| UNKNOWN)?;
            // SAFETY: scratch is private and the caller supplies bytes writable bytes.
            unsafe { ptr::copy_nonoverlapping(scratch.as_ptr(), dst.cast(), bytes) };
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn cuMemcpyDtoD_v2(dst: u64, src: u64, bytes: usize) -> i32 {
    ffi(|| {
        current(|ctx, arena| {
            let (a, b, from, to) = ctx.memory.copy(src, dst, bytes)?;
            arena.copy(a, b, from, to, bytes).map_err(|_| UNKNOWN)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn cuMemsetD32_v2(dst: u64, value: u32, count: usize) -> i32 {
    ffi(|| {
        current(|ctx, arena| {
            let bytes = count.checked_mul(4).ok_or(INVALID_VALUE)?;
            let (id, offset) = ctx.memory.range(dst, bytes)?;
            arena.fill(id, offset, bytes, value).map_err(|_| UNKNOWN)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn register(memory: &mut Registry, id: u64, len: usize) -> u64 {
        let base = reserve(len).unwrap();
        memory.0.insert(base, Allocation { id, len });
        base
    }

    #[test]
    fn validates_subranges_ownership_and_lifetime() {
        let mut memory = Registry::default();
        let base = register(&mut memory, 1, 256);
        let other = register(&mut memory, 2, 20);
        assert_eq!(base % 256, 0);
        assert_eq!(memory.range(base + 252, 4), Ok((1, 252)));
        for (offset, len) in [
            (1, 4),
            (0, 0),
            (0, 3),
            (252, 8),
            (256, 4),
            (4, usize::MAX - 3),
        ] {
            assert_eq!(memory.range(base + offset, len), Err(INVALID_VALUE));
        }
        assert!(memory.range(u64::MAX - 3, 8).is_err());
        assert!(Registry::default().range(base, 4).is_err());
        assert_eq!(memory.copy(base + 4, other, 20), Ok((1, 2, 4, 0)));
        assert!(memory.copy(base + 4, base + 8, 8).is_err());
        assert!(memory.copy(base, base + 8, 8).is_ok());
        memory.0.remove(&base);
        assert!(memory.range(base, 4).is_err());
        assert_ne!(register(&mut memory, 1, 256), base);
    }

    #[test]
    fn destroy_attempts_all_frees_on_error() {
        let mut memory = Registry::default();
        register(&mut memory, 71, 8);
        register(&mut memory, 72, 8);
        let mut released = Vec::new();
        let rc = memory.release(|id| {
            released.push(id);
            if id == 71 { Err(UNKNOWN) } else { Ok(()) }
        });
        assert_eq!(rc, Err(UNKNOWN));
        assert_eq!(released, [71, 72]);
        assert!(memory.0.is_empty());
    }

    #[test]
    fn rejects_invalid_sizes_and_nonzero_init_flags_before_engine() {
        for size in [0, 3, MAX_BYTES + 4, usize::MAX] {
            assert_eq!(reserve(size), Err(INVALID_VALUE));
        }
        assert_eq!(cuInit(1), INVALID_VALUE);
    }

    #[test]
    fn string_output_preserves_sentinel_and_never_truncates_pci() {
        let mut buf = [0x55u8; 14];
        let pci = "0000:21:00.0";
        // SAFETY: each requested length fits the local test array.
        unsafe {
            let out = buf.as_mut_ptr().cast();
            assert_eq!(put_string(out, 12, pci, false), Err(INVALID_VALUE));
            assert_eq!(buf, [0x55; 14]);
            put_string(out, 13, pci, false).unwrap();
            assert_eq!(&buf[..12], pci.as_bytes());
            assert_eq!(&buf[12..], &[0, 0x55]);
            put_string(out, 3, "GPU", true).unwrap();
            assert_eq!(&buf[..4], &[b'G', b'P', 0, b'0']);
        }
    }
}
