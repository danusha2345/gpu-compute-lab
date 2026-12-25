//! Explicit subset of the 64-bit CUDA Driver API (cuda.h 12.8).
//! The exported handles are process-local tokens, never Vulkan or CPU pointers.
//! Supports P2P peer access/copies, per-device locking, and lock-free `cuEventQuery`
//! backed by `um_ring.rs` and `kmd.rs`.
#![allow(non_snake_case)]

use crate::{
    Route, Transport,
    um_ring::{
        CUDA_SUCCESS, MAX_DEVICES, PerDeviceLockTable, UmEventTracker,
    },
};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    ffi::{c_char, c_void},
    panic::{AssertUnwindSafe, catch_unwind},
    ptr,
    sync::{
        Arc, LazyLock, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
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
const PEER_ACCESS_UNSUPPORTED: i32 = 217;
const INVALID_HANDLE: i32 = 400;
const PEER_ACCESS_ALREADY_ENABLED: i32 = 704;
const PEER_ACCESS_NOT_ENABLED: i32 = 705;
const NOT_SUPPORTED: i32 = 801;
const UNKNOWN: i32 = 999;
const MAX_BYTES: usize = 64 << 20;

/// `CUdevice_P2PAttribute` constants from `cuda.h`.
const CU_DEVICE_P2P_ATTRIBUTE_PERFORMANCE_RANK: u32 = 0x01;
const CU_DEVICE_P2P_ATTRIBUTE_ACCESS_SUPPORTED: u32 = 0x02;
const CU_DEVICE_P2P_ATTRIBUTE_NATIVE_ATOMIC_SUPPORTED: u32 = 0x03;
const CU_DEVICE_P2P_ATTRIBUTE_CUDA_ARRAY_ACCESS_SUPPORTED: u32 = 0x04;

const MAX_EVENTS: usize = 256;

static SELECTED: OnceLock<String> = OnceLock::new();
static NEXT_CONTEXT: AtomicUsize = AtomicUsize::new(1);
static NEXT_VA: AtomicU64 = AtomicU64::new(0x6000_0000_0000_0000);

/// Per-device lock-free event completion trackers (`UmEventTracker`).
static EVENT_TRACKERS: [UmEventTracker; MAX_DEVICES] = [const { UmEventTracker::new() }; MAX_DEVICES];

struct EventSlot {
    in_use: AtomicBool,
    generation: AtomicU64,
    target_fence: AtomicU64,
    dev_index: AtomicUsize,
}

impl EventSlot {
    const fn new() -> Self {
        Self {
            in_use: AtomicBool::new(false),
            generation: AtomicU64::new(1),
            target_fence: AtomicU64::new(0),
            dev_index: AtomicUsize::new(0),
        }
    }
}

static EVENT_SLOTS: [EventSlot; MAX_EVENTS] = [const { EventSlot::new() }; MAX_EVENTS];

fn encode_event_handle(slot_idx: usize, generation: u64) -> *mut c_void {
    let token = ((generation & 0xFFFF_FFFF) << 16) | ((slot_idx as u64 + 1) & 0xFFFF);
    ptr::without_provenance_mut(token as usize)
}

fn decode_event_handle(handle: *mut c_void) -> Cu<(usize, u64)> {
    let raw = handle.addr() as u64;
    if raw == 0 {
        return Err(INVALID_HANDLE);
    }
    let idx_plus_one = (raw & 0xFFFF) as usize;
    let generation = (raw >> 16) & 0xFFFF_FFFF;
    if idx_plus_one == 0 || idx_plus_one > MAX_EVENTS || generation == 0 {
        return Err(INVALID_HANDLE);
    }
    Ok((idx_plus_one - 1, generation))
}

fn alloc_event_slot(dev_index: usize) -> Cu<*mut c_void> {
    if dev_index >= MAX_DEVICES {
        return Err(INVALID_DEVICE);
    }
    for (idx, slot) in EVENT_SLOTS.iter().enumerate() {
        if slot
            .in_use
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
        {
            let generation = slot.generation.load(Ordering::Acquire);
            slot.dev_index.store(dev_index, Ordering::Release);
            slot.target_fence.store(0, Ordering::Release);
            return Ok(encode_event_handle(idx, generation));
        }
    }
    Err(OUT_OF_MEMORY)
}

fn validate_event_slot(handle: *mut c_void) -> Cu<(&'static EventSlot, usize)> {
    let (idx, generation) = decode_event_handle(handle)?;
    let slot = &EVENT_SLOTS[idx];
    if !slot.in_use.load(Ordering::Acquire) || slot.generation.load(Ordering::Acquire) != generation {
        return Err(INVALID_HANDLE);
    }
    Ok((slot, idx))
}

fn free_event_slot(handle: *mut c_void) -> Cu<()> {
    let (slot, _) = validate_event_slot(handle)?;
    slot.generation.fetch_add(1, Ordering::AcqRel);
    slot.target_fence.store(0, Ordering::Release);
    slot.in_use.store(false, Ordering::Release);
    Ok(())
}

/// Per-device peer access state protected by `PerDeviceLockTable` (no global mutex).
#[derive(Default)]
struct DevicePeerState {
    enabled_peer_contexts: Vec<usize>,
}

static PEER_LOCKS: LazyLock<PerDeviceLockTable<DevicePeerState>> =
    LazyLock::new(PerDeviceLockTable::default);

fn ffi(f: impl FnOnce() -> Cu<()>) -> i32 {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(())) => CUDA_SUCCESS,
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

fn can_access_peer_for_route(route: Route, dev_count: i32, dev: i32, peer_dev: i32) -> Cu<i32> {
    if dev < 0 || dev >= dev_count || peer_dev < 0 || peer_dev >= dev_count {
        return Err(INVALID_DEVICE);
    }
    if dev == peer_dev {
        return Ok(0);
    }
    match route {
        Route::Kmd => Ok(1),
        Route::Vulkan | Route::Cpu => Ok(0),
    }
}

fn p2p_attribute_for_route(
    route: Route,
    dev_count: i32,
    attrib: u32,
    src_device: i32,
    dst_device: i32,
) -> Cu<i32> {
    if src_device < 0
        || src_device >= dev_count
        || dst_device < 0
        || dst_device >= dev_count
        || src_device == dst_device
    {
        return Err(INVALID_DEVICE);
    }
    let supported = i32::from(route == Route::Kmd);
    match attrib {
        CU_DEVICE_P2P_ATTRIBUTE_PERFORMANCE_RANK => Ok(if supported != 0 { 1 } else { 0 }),
        CU_DEVICE_P2P_ATTRIBUTE_ACCESS_SUPPORTED => Ok(supported),
        CU_DEVICE_P2P_ATTRIBUTE_NATIVE_ATOMIC_SUPPORTED => Ok(0),
        CU_DEVICE_P2P_ATTRIBUTE_CUDA_ARRAY_ACCESS_SUPPORTED => Ok(0),
        _ => Err(INVALID_VALUE),
    }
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
    dev_index: usize,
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

fn peer_copy_in_context(
    ctx: &mut Context,
    arena: &mut Transport,
    dst_device: u64,
    dst_context: *mut c_void,
    src_device: u64,
    src_context: *mut c_void,
    byte_count: usize,
) -> Cu<()> {
    if dst_context.is_null() || src_context.is_null() {
        return Err(INVALID_CONTEXT);
    }
    let dst_tok = dst_context.addr();
    let src_tok = src_context.addr();
    if dst_tok != ctx.token || src_tok != ctx.token {
        // Cross-context peer copy requires peer access enabled on this device.
        let other = if dst_tok == ctx.token {
            src_tok
        } else if src_tok == ctx.token {
            dst_tok
        } else {
            return Err(INVALID_CONTEXT);
        };
        let state = PEER_LOCKS
            .lock_device(ctx.dev_index)
            .ok_or(INVALID_DEVICE)?;
        if !state.enabled_peer_contexts.contains(&other) {
            return Err(PEER_ACCESS_NOT_ENABLED);
        }
    }
    let (a, b, from, to) = ctx.memory.copy(src_device, dst_device, byte_count)?;
    arena
        .copy(a, b, from, to, byte_count)
        .map_err(|_| UNKNOWN)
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
        let prefix = match crate::active_route() {
            Ok(Route::Kmd) => "GCL KMD",
            _ => "GCL Vulkan",
        };
        let text = format!("{prefix} {}", selected(dev)?);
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
/// A non-null output must be writable for one C int.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn cuDeviceCanAccessPeer(
    can_access_peer: *mut i32,
    dev: i32,
    peer_dev: i32,
) -> i32 {
    ffi(|| {
        if can_access_peer.is_null() {
            return Err(INVALID_VALUE);
        }
        SELECTED.get().ok_or(NOT_INITIALIZED)?;
        let route = crate::active_route().map_err(|_| NOT_INITIALIZED)?;
        let val = can_access_peer_for_route(route, 1, dev, peer_dev)?;
        // SAFETY: caller supplies a writable int output.
        unsafe { can_access_peer.write_unaligned(val) };
        Ok(())
    })
}

/// # Safety
/// A non-null output must be writable for one C int.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn cuDeviceGetP2PAttribute(
    value: *mut i32,
    attrib: u32,
    src_device: i32,
    dst_device: i32,
) -> i32 {
    ffi(|| {
        if value.is_null() {
            return Err(INVALID_VALUE);
        }
        SELECTED.get().ok_or(NOT_INITIALIZED)?;
        let route = crate::active_route().map_err(|_| NOT_INITIALIZED)?;
        let val = p2p_attribute_for_route(route, 1, attrib, src_device, dst_device)?;
        // SAFETY: caller supplies a writable int output.
        unsafe { value.write_unaligned(val) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn cuCtxEnablePeerAccess(peer_context: *mut c_void, flags: u32) -> i32 {
    ffi(|| {
        if flags != 0 {
            return Err(INVALID_VALUE);
        }
        if peer_context.is_null() {
            return Err(INVALID_CONTEXT);
        }
        selected(0)?;
        local(|slot| {
            let ctx = slot.as_ref().ok_or(INVALID_CONTEXT)?;
            let peer_tok = peer_context.addr();
            if peer_tok == ctx.token {
                return Err(PEER_ACCESS_UNSUPPORTED);
            }
            let mut state = PEER_LOCKS
                .lock_device(ctx.dev_index)
                .ok_or(INVALID_DEVICE)?;
            if state.enabled_peer_contexts.contains(&peer_tok) {
                return Err(PEER_ACCESS_ALREADY_ENABLED);
            }
            state.enabled_peer_contexts.push(peer_tok);
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn cuCtxDisablePeerAccess(peer_context: *mut c_void) -> i32 {
    ffi(|| {
        if peer_context.is_null() {
            return Err(INVALID_CONTEXT);
        }
        selected(0)?;
        local(|slot| {
            let ctx = slot.as_ref().ok_or(INVALID_CONTEXT)?;
            let peer_tok = peer_context.addr();
            let mut state = PEER_LOCKS
                .lock_device(ctx.dev_index)
                .ok_or(INVALID_DEVICE)?;
            let pos = state
                .enabled_peer_contexts
                .iter()
                .position(|&tok| tok == peer_tok)
                .ok_or(PEER_ACCESS_NOT_ENABLED)?;
            state.enabled_peer_contexts.swap_remove(pos);
            Ok(())
        })
    })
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
                dev_index: dev as usize,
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
            if let Some(mut state) = PEER_LOCKS.lock_device(ctx.dev_index) {
                state.enabled_peer_contexts.clear();
            }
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
/// A non-null output must be writable for one CUevent.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn cuEventCreate(ph_event: *mut *mut c_void, flags: u32) -> i32 {
    ffi(|| {
        if ph_event.is_null() {
            return Err(INVALID_VALUE);
        }
        // Accept standard CU_EVENT_DEFAULT (0), CU_EVENT_BLOCKING_SYNC (1), CU_EVENT_DISABLE_TIMING (2).
        if (flags & !0x3) != 0 {
            return Err(INVALID_VALUE);
        }
        selected(0)?;
        let dev_index = local(|slot| Ok(slot.as_ref().ok_or(INVALID_CONTEXT)?.dev_index))?;
        let handle = alloc_event_slot(dev_index)?;
        // SAFETY: caller supplies a writable CUevent output.
        unsafe { ph_event.write_unaligned(handle) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn cuEventDestroy_v2(h_event: *mut c_void) -> i32 {
    ffi(|| free_event_slot(h_event))
}

#[unsafe(no_mangle)]
pub extern "system" fn cuEventRecord(h_event: *mut c_void, _h_stream: *mut c_void) -> i32 {
    ffi(|| {
        let (slot, _) = validate_event_slot(h_event)?;
        current(|ctx, arena| {
            let dev_index = ctx.dev_index;
            let fence = EVENT_TRACKERS[dev_index].record();
            slot.dev_index.store(dev_index, Ordering::Release);
            slot.target_fence.store(fence, Ordering::Release);
            arena.synchronize().map_err(|_| UNKNOWN)?;
            EVENT_TRACKERS[dev_index].signal_complete(fence);
            Ok(())
        })
    })
}

/// Lock-free `cuEventQuery` fast path backed by `UmEventTracker::query_lock_free`.
/// Takes zero mutexes and never touches TLS on the hot path.
#[unsafe(no_mangle)]
pub extern "system" fn cuEventQuery(h_event: *mut c_void) -> i32 {
    match catch_unwind(AssertUnwindSafe(|| {
        let (slot, _) = validate_event_slot(h_event)?;
        let dev_index = slot.dev_index.load(Ordering::Acquire);
        if dev_index >= MAX_DEVICES {
            return Err(INVALID_HANDLE);
        }
        let target_fence = slot.target_fence.load(Ordering::Acquire);
        Ok(EVENT_TRACKERS[dev_index].query_lock_free(target_fence))
    })) {
        Ok(Ok(code)) => code,
        Ok(Err(code)) => code,
        Err(_) => UNKNOWN,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn cuEventSynchronize(h_event: *mut c_void) -> i32 {
    ffi(|| {
        let (slot, _) = validate_event_slot(h_event)?;
        let dev_index = slot.dev_index.load(Ordering::Acquire);
        let target_fence = slot.target_fence.load(Ordering::Acquire);
        if dev_index < MAX_DEVICES
            && EVENT_TRACKERS[dev_index].query_lock_free(target_fence) == CUDA_SUCCESS
        {
            return Ok(());
        }
        current(|_, arena| {
            arena.synchronize().map_err(|_| UNKNOWN)?;
            if dev_index < MAX_DEVICES {
                EVENT_TRACKERS[dev_index].signal_complete(target_fence);
            }
            Ok(())
        })
    })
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
pub extern "system" fn cuMemcpyPeer(
    dst_device: u64,
    dst_context: *mut c_void,
    src_device: u64,
    src_context: *mut c_void,
    byte_count: usize,
) -> i32 {
    ffi(|| {
        current(|ctx, arena| {
            peer_copy_in_context(
                ctx,
                arena,
                dst_device,
                dst_context,
                src_device,
                src_context,
                byte_count,
            )
        })
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn cuMemcpyPeerAsync(
    dst_device: u64,
    dst_context: *mut c_void,
    src_device: u64,
    src_context: *mut c_void,
    byte_count: usize,
    _h_stream: *mut c_void,
) -> i32 {
    ffi(|| {
        current(|ctx, arena| {
            peer_copy_in_context(
                ctx,
                arena,
                dst_device,
                dst_context,
                src_device,
                src_context,
                byte_count,
            )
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
    use crate::{kmd::KmdBackend, um_ring::CUDA_ERROR_NOT_READY};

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

    #[test]
    fn p2p_can_access_and_attributes_for_kmd_vs_vulkan() {
        // KMD supports P2P between distinct devices, never self-peer.
        assert_eq!(can_access_peer_for_route(Route::Kmd, 2, 0, 1), Ok(1));
        assert_eq!(can_access_peer_for_route(Route::Kmd, 2, 0, 0), Ok(0));
        assert_eq!(
            can_access_peer_for_route(Route::Kmd, 2, 0, 2),
            Err(INVALID_DEVICE)
        );
        assert_eq!(can_access_peer_for_route(Route::Vulkan, 2, 0, 1), Ok(0));

        // P2P attributes.
        assert_eq!(
            p2p_attribute_for_route(Route::Kmd, 2, CU_DEVICE_P2P_ATTRIBUTE_ACCESS_SUPPORTED, 0, 1),
            Ok(1)
        );
        assert_eq!(
            p2p_attribute_for_route(Route::Kmd, 2, CU_DEVICE_P2P_ATTRIBUTE_PERFORMANCE_RANK, 0, 1),
            Ok(1)
        );
        assert_eq!(
            p2p_attribute_for_route(Route::Kmd, 2, 0xFF, 0, 1),
            Err(INVALID_VALUE)
        );
        assert_eq!(
            p2p_attribute_for_route(Route::Kmd, 2, CU_DEVICE_P2P_ATTRIBUTE_ACCESS_SUPPORTED, 0, 0),
            Err(INVALID_DEVICE)
        );

        // Null output pointer rejected before initialization.
        // SAFETY: passing null to test error handling.
        unsafe {
            assert_eq!(cuDeviceCanAccessPeer(ptr::null_mut(), 0, 1), INVALID_VALUE);
            assert_eq!(
                cuDeviceGetP2PAttribute(
                    ptr::null_mut(),
                    CU_DEVICE_P2P_ATTRIBUTE_ACCESS_SUPPORTED,
                    0,
                    1
                ),
                INVALID_VALUE
            );
        }
    }

    #[test]
    fn lock_free_cu_event_query_observes_fence_without_mutex() {
        assert_eq!(cuEventQuery(ptr::null_mut()), INVALID_HANDLE);
        // Use device slot 7 to stay isolated from other tests.
        let handle = alloc_event_slot(7).unwrap();
        // Unrecorded event (target_fence == 0) is immediately ready.
        assert_eq!(cuEventQuery(handle), CUDA_SUCCESS);

        // Record a pending fence in slot 7.
        let (slot, _) = validate_event_slot(handle).unwrap();
        let fence = EVENT_TRACKERS[7].record();
        slot.target_fence.store(fence, Ordering::Release);
        assert_eq!(cuEventQuery(handle), CUDA_ERROR_NOT_READY);

        // Signal completion -> lock-free query observes CUDA_SUCCESS.
        EVENT_TRACKERS[7].signal_complete(fence);
        assert_eq!(cuEventQuery(handle), CUDA_SUCCESS);

        // Destroyed handle is rejected even if slot is later reused (generation bump).
        assert_eq!(cuEventDestroy_v2(handle), CUDA_SUCCESS);
        assert_eq!(cuEventQuery(handle), INVALID_HANDLE);
    }

    #[test]
    fn peer_copy_executes_over_kmd_transport_and_enforces_peer_access() {
        let kmd = KmdBackend::open_mock("0000:21:00.0", false).unwrap();
        let arena = Arc::new(Mutex::new(Transport::from_kmd(kmd, false)));
        let mut ctx = Context {
            token: 0x1001,
            dev_index: 2,
            arena: Arc::clone(&arena),
            memory: Registry::default(),
            readback: Vec::new(),
            failed: false,
        };
        let (src_va, dst_va) = {
            let mut t = arena.lock().unwrap();
            let src_id = t.alloc(64).unwrap();
            let dst_id = t.alloc(64).unwrap();
            t.write(src_id, 0, &[0x7Eu8; 64]).unwrap();
            let src_va = register(&mut ctx.memory, src_id, 64);
            let dst_va = register(&mut ctx.memory, dst_id, 64);
            (src_va, dst_va)
        };

        let ctx_handle = ptr::without_provenance_mut(ctx.token);
        let peer_handle = ptr::without_provenance_mut(0x2002);

        // Same-context peer copy succeeds.
        {
            let mut t = arena.lock().unwrap();
            peer_copy_in_context(&mut ctx, &mut t, dst_va, ctx_handle, src_va, ctx_handle, 64)
                .unwrap();
            let (dst_id, _) = ctx.memory.range(dst_va, 64).unwrap();
            let mut out = [0u8; 64];
            t.read(dst_id, 0, &mut out).unwrap();
            assert_eq!(out, [0x7Eu8; 64]);
        }

        // Cross-context peer copy fails until peer access is enabled in PerDeviceLockTable.
        {
            let mut t = arena.lock().unwrap();
            assert_eq!(
                peer_copy_in_context(&mut ctx, &mut t, dst_va, peer_handle, src_va, ctx_handle, 64),
                Err(PEER_ACCESS_NOT_ENABLED)
            );
        }
        PEER_LOCKS
            .lock_device(ctx.dev_index)
            .unwrap()
            .enabled_peer_contexts
            .push(peer_handle.addr());
        {
            let mut t = arena.lock().unwrap();
            peer_copy_in_context(&mut ctx, &mut t, dst_va, peer_handle, src_va, ctx_handle, 64)
                .unwrap();
        }
        PEER_LOCKS
            .lock_device(ctx.dev_index)
            .unwrap()
            .enabled_peer_contexts
            .clear();
    }
}
