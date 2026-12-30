//! Standard C ABI HIP / HSA entry points backed by [`AmdRuntime<VirtualAmdBackend>`].
//!
//! All exported symbols validate null pointers and null/invalid handles before dereferencing.
//! Host allocations (`hipHostMalloc`) return real OS-aligned buffers bridged transparently
//! into the virtual GPUVM address space.

use std::alloc::{Layout, alloc_zeroed, dealloc};
use std::collections::BTreeMap;
use std::ffi::{CStr, c_char, c_void};
use std::sync::{Mutex, OnceLock};

use crate::hip_hsa::{
    AmdRuntime, HipDeviceProp, HipEventHandle, HipFunctionHandle, HipMemcpyKind, HipModuleHandle,
    HipResult, HipStreamHandle,
};
use crate::virtual_amd::VirtualAmdBackend;

pub type HipStreamT = *mut c_void;
pub type HipEventT = *mut c_void;
pub type HipModuleT = *mut c_void;
pub type HipFunctionT = *mut c_void;

pub const HIP_LAUNCH_PARAM_BUFFER_POINTER: usize = 0x01;
pub const HIP_LAUNCH_PARAM_BUFFER_SIZE: usize = 0x02;
pub const HIP_LAUNCH_PARAM_END: usize = 0x03;

struct HostMapping {
    virt_va: u64,
    size: usize,
    layout: Layout,
}

struct FfiAmdState {
    rt: AmdRuntime<VirtualAmdBackend>,
    host_allocs: BTreeMap<usize, HostMapping>,
}

unsafe impl Send for FfiAmdState {}

impl FfiAmdState {
    fn new() -> Self {
        Self {
            rt: AmdRuntime::new(VirtualAmdBackend::default()),
            host_allocs: BTreeMap::new(),
        }
    }

    /// Resolves `ptr` against registered OS host allocations (`hipHostMalloc`).
    /// Returns `Ok(Some(virt_va))` if `[ptr, ptr + size_bytes)` fits within a registered host
    /// allocation, `Ok(None)` if `ptr` does not belong to any registered host allocation, or
    /// `Err(HipResult::ErrorInvalidValue)` if `ptr` starts inside a registered host allocation
    /// but `size_bytes` overflows/overruns the allocation bounds.
    fn resolve_host_ptr(
        &self,
        ptr: *const c_void,
        size_bytes: usize,
    ) -> Result<Option<u64>, HipResult> {
        if ptr.is_null() {
            return Ok(None);
        }
        let addr = ptr as usize;
        let Some((&base, map)) = self.host_allocs.range(..=addr).next_back() else {
            return Ok(None);
        };
        let off = addr - base;
        if off >= map.size {
            return Ok(None);
        }
        let end = off
            .checked_add(size_bytes)
            .ok_or(HipResult::ErrorInvalidValue)?;
        if end > map.size {
            return Err(HipResult::ErrorInvalidValue);
        }
        Ok(Some(map.virt_va + off as u64))
    }

    fn sync_host_to_virt(&mut self, os_ptr: *const c_void, size: usize) -> Result<u64, HipResult> {
        if os_ptr.is_null() {
            return Err(HipResult::ErrorInvalidValue);
        }
        if let Some(va) = self.resolve_host_ptr(os_ptr, size)? {
            let dev = self.rt.hip_get_device()? as usize;
            let bytes = unsafe { std::slice::from_raw_parts(os_ptr as *const u8, size) };
            self.rt.backend_mut().write_va(dev, va, bytes)?;
            return Ok(va);
        }
        // Stage unregistered C stack/heap buffer into a temporary virtual host VA
        let va = self.rt.hip_host_malloc((size as u64).max(1))?;
        let dev = self.rt.hip_get_device()? as usize;
        let bytes = unsafe { std::slice::from_raw_parts(os_ptr as *const u8, size) };
        self.rt.backend_mut().write_va(dev, va, bytes)?;
        Ok(va)
    }
}

static STATE: OnceLock<Mutex<FfiAmdState>> = OnceLock::new();

fn state() -> &'static Mutex<FfiAmdState> {
    STATE.get_or_init(|| Mutex::new(FfiAmdState::new()))
}

fn to_ptr(id: u64) -> *mut c_void {
    id as usize as *mut c_void
}

fn from_ptr(ptr: *mut c_void) -> Result<u64, HipResult> {
    if ptr.is_null() {
        Err(HipResult::ErrorInvalidHandle)
    } else {
        Ok(ptr as usize as u64)
    }
}

fn to_hip_result<T>(res: Result<T, HipResult>) -> HipResult {
    match res {
        Ok(_) => HipResult::Success,
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipInit(flags: u32) -> HipResult {
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    to_hip_result(st.rt.hip_init(flags))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipGetDeviceCount(count: *mut i32) -> HipResult {
    if count.is_null() {
        return HipResult::ErrorInvalidValue;
    }
    let Ok(st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    match st.rt.hip_get_device_count() {
        Ok(n) => {
            unsafe { *count = n as i32 };
            HipResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipGetDeviceProperties(
    prop: *mut HipDeviceProp,
    device_id: i32,
) -> HipResult {
    if prop.is_null() {
        return HipResult::ErrorInvalidValue;
    }
    let Ok(st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    match st.rt.hip_get_device_properties(device_id) {
        Ok(p) => {
            unsafe { *prop = p };
            HipResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipSetDevice(device_id: i32) -> HipResult {
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    to_hip_result(st.rt.hip_set_device(device_id))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipGetDevice(device_id: *mut i32) -> HipResult {
    if device_id.is_null() {
        return HipResult::ErrorInvalidValue;
    }
    let Ok(st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    match st.rt.hip_get_device() {
        Ok(d) => {
            unsafe { *device_id = d };
            HipResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipMalloc(ptr: *mut *mut c_void, size: usize) -> HipResult {
    if ptr.is_null() {
        return HipResult::ErrorInvalidValue;
    }
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    if size == 0 {
        unsafe { *ptr = std::ptr::null_mut() };
        return HipResult::Success;
    }
    match st.rt.hip_malloc(size as u64) {
        Ok(va) => {
            unsafe { *ptr = to_ptr(va) };
            HipResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipHostMalloc(
    ptr: *mut *mut c_void,
    size: usize,
    _flags: u32,
) -> HipResult {
    if ptr.is_null() {
        return HipResult::ErrorInvalidValue;
    }
    if size == 0 {
        unsafe { *ptr = std::ptr::null_mut() };
        return HipResult::Success;
    }
    let Ok(layout) = Layout::from_size_align(size, 64) else {
        return HipResult::ErrorInvalidValue;
    };
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    let virt_va = match st.rt.hip_host_malloc(size as u64) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let os_ptr = unsafe { alloc_zeroed(layout) };
    if os_ptr.is_null() {
        let _ = st.rt.hip_free(virt_va);
        return HipResult::ErrorOutOfMemory;
    }
    st.host_allocs.insert(
        os_ptr as usize,
        HostMapping {
            virt_va,
            size,
            layout,
        },
    );
    unsafe { *ptr = os_ptr as *mut c_void };
    HipResult::Success
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipFree(ptr: *mut c_void) -> HipResult {
    if ptr.is_null() {
        return HipResult::Success;
    }
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    if let Some(map) = st.host_allocs.remove(&(ptr as usize)) {
        unsafe { dealloc(ptr as *mut u8, map.layout) };
        return to_hip_result(st.rt.hip_free(map.virt_va));
    }
    to_hip_result(st.rt.hip_free(ptr as usize as u64))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipHostFree(ptr: *mut c_void) -> HipResult {
    unsafe { hipFree(ptr) }
}

fn do_memcpy_internal(
    st: &mut FfiAmdState,
    dst: *mut c_void,
    src: *const c_void,
    size_bytes: usize,
    kind: HipMemcpyKind,
    stream: Option<HipStreamHandle>,
) -> HipResult {
    if dst.is_null() || src.is_null() {
        return HipResult::ErrorInvalidValue;
    }
    if size_bytes == 0 {
        return HipResult::Success;
    }
    let dev = match st.rt.hip_get_device() {
        Ok(d) => d as usize,
        Err(e) => return e,
    };

    let src_host_va = match st.resolve_host_ptr(src, size_bytes) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let dst_host_va = match st.resolve_host_ptr(dst, size_bytes) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let src_is_host_os = src_host_va.is_some();
    let dst_is_host_os = dst_host_va.is_some();

    let (src_va, temp_src) = match kind {
        HipMemcpyKind::HostToDevice | HipMemcpyKind::HostToHost => {
            let owned = src_is_host_os;
            match st.sync_host_to_virt(src, size_bytes) {
                Ok(va) => (va, !owned),
                Err(e) => return e,
            }
        }
        HipMemcpyKind::Default if src_is_host_os => match st.sync_host_to_virt(src, size_bytes) {
            Ok(va) => (va, false),
            Err(e) => return e,
        },
        _ => (src as usize as u64, false),
    };

    let (dst_va, temp_dst) = match kind {
        HipMemcpyKind::DeviceToHost | HipMemcpyKind::HostToHost => {
            if let Some(va) = dst_host_va {
                (va, false)
            } else {
                match st.rt.hip_host_malloc(size_bytes as u64) {
                    Ok(va) => (va, true),
                    Err(e) => {
                        if temp_src {
                            let _ = st.rt.hip_free(src_va);
                        }
                        return e;
                    }
                }
            }
        }
        HipMemcpyKind::Default if dst_is_host_os => {
            let Some(va) = dst_host_va else {
                return HipResult::ErrorInvalidValue;
            };
            (va, false)
        }
        _ => (dst as usize as u64, false),
    };

    let res = st
        .rt
        .hip_memcpy_async(dst_va, src_va, size_bytes as u64, kind, stream);
    let sync_needed = temp_src || temp_dst || dst_is_host_os || matches!(kind, HipMemcpyKind::DeviceToHost | HipMemcpyKind::HostToHost);
    let res = if res.is_ok() && sync_needed {
        st.rt.hip_stream_synchronize(stream)
    } else {
        res
    };

    if res.is_ok()
        && (dst_is_host_os
            || matches!(kind, HipMemcpyKind::DeviceToHost | HipMemcpyKind::HostToHost))
    {
        let mut tmp = vec![0u8; size_bytes];
        if let Err(e) = st.rt.backend_mut().read_va(dev, dst_va, &mut tmp) {
            if temp_src {
                let _ = st.rt.hip_free(src_va);
            }
            if temp_dst {
                let _ = st.rt.hip_free(dst_va);
            }
            return e;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(tmp.as_ptr(), dst as *mut u8, size_bytes);
        }
    }

    if temp_src {
        let _ = st.rt.hip_free(src_va);
    }
    if temp_dst {
        let _ = st.rt.hip_free(dst_va);
    }
    to_hip_result(res)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipMemcpy(
    dst: *mut c_void,
    src: *const c_void,
    size_bytes: usize,
    kind: i32,
) -> HipResult {
    let Ok(k) = HipMemcpyKind::from_raw(kind) else {
        return HipResult::ErrorInvalidValue;
    };
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    do_memcpy_internal(&mut st, dst, src, size_bytes, k, None)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipMemcpyAsync(
    dst: *mut c_void,
    src: *const c_void,
    size_bytes: usize,
    kind: i32,
    stream: HipStreamT,
) -> HipResult {
    let Ok(k) = HipMemcpyKind::from_raw(kind) else {
        return HipResult::ErrorInvalidValue;
    };
    let sh = if stream.is_null() {
        None
    } else {
        Some(HipStreamHandle(stream as usize as u64))
    };
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    do_memcpy_internal(&mut st, dst, src, size_bytes, k, sh)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipMemset(
    dst: *mut c_void,
    value: i32,
    size_bytes: usize,
) -> HipResult {
    if dst.is_null() {
        return HipResult::ErrorInvalidValue;
    }
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    if size_bytes == 0 {
        return HipResult::Success;
    }
    let byte = (value & 0xff) as u32;
    let pat = byte | (byte << 8) | (byte << 16) | (byte << 24);
    let dst_va = match st.resolve_host_ptr(dst, size_bytes) {
        Ok(Some(va)) => {
            unsafe {
                std::ptr::write_bytes(dst as *mut u8, byte as u8, size_bytes);
            }
            va
        }
        Ok(None) => dst as usize as u64,
        Err(e) => return e,
    };
    to_hip_result(st.rt.hip_memset(dst_va, pat, size_bytes as u64, None))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipStreamCreate(stream: *mut HipStreamT) -> HipResult {
    if stream.is_null() {
        return HipResult::ErrorInvalidValue;
    }
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    match st.rt.hip_stream_create() {
        Ok(h) => {
            unsafe { *stream = to_ptr(h.raw()) };
            HipResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipStreamSynchronize(stream: HipStreamT) -> HipResult {
    let sh = if stream.is_null() {
        None
    } else {
        Some(HipStreamHandle(stream as usize as u64))
    };
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    to_hip_result(st.rt.hip_stream_synchronize(sh))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipStreamDestroy(stream: HipStreamT) -> HipResult {
    let id = match from_ptr(stream) {
        Ok(id) => HipStreamHandle(id),
        Err(e) => return e,
    };
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    to_hip_result(st.rt.hip_stream_destroy(id))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipEventCreate(event: *mut HipEventT) -> HipResult {
    if event.is_null() {
        return HipResult::ErrorInvalidValue;
    }
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    match st.rt.hip_event_create() {
        Ok(h) => {
            unsafe { *event = to_ptr(h.raw()) };
            HipResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipEventRecord(event: HipEventT, stream: HipStreamT) -> HipResult {
    let ev = match from_ptr(event) {
        Ok(id) => HipEventHandle(id),
        Err(e) => return e,
    };
    let sh = if stream.is_null() {
        None
    } else {
        Some(HipStreamHandle(stream as usize as u64))
    };
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    to_hip_result(st.rt.hip_event_record(ev, sh))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipEventSynchronize(event: HipEventT) -> HipResult {
    let ev = match from_ptr(event) {
        Ok(id) => HipEventHandle(id),
        Err(e) => return e,
    };
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    to_hip_result(st.rt.hip_event_synchronize(ev))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipEventDestroy(event: HipEventT) -> HipResult {
    let ev = match from_ptr(event) {
        Ok(id) => HipEventHandle(id),
        Err(e) => return e,
    };
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    to_hip_result(st.rt.hip_event_destroy(ev))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipModuleLoadData(
    module: *mut HipModuleT,
    image: *const c_void,
) -> HipResult {
    if module.is_null() || image.is_null() {
        return HipResult::ErrorInvalidValue;
    }
    // Parse ELF64 section headers safely to determine HSACO image length
    let hdr = unsafe { std::slice::from_raw_parts(image as *const u8, 64) };
    if hdr[0..4] != [0x7F, b'E', b'L', b'F'] {
        return HipResult::ErrorInvalidImage;
    }
    let shoff = u64::from_le_bytes(hdr[40..48].try_into().unwrap()) as usize;
    let shentsize = u16::from_le_bytes(hdr[58..60].try_into().unwrap()) as usize;
    let shnum = u16::from_le_bytes(hdr[60..62].try_into().unwrap()) as usize;
    let Some(total_len) = shnum
        .checked_mul(shentsize)
        .and_then(|t| shoff.checked_add(t))
    else {
        return HipResult::ErrorInvalidImage;
    };
    if total_len < 64 {
        return HipResult::ErrorInvalidImage;
    }
    let bytes = unsafe { std::slice::from_raw_parts(image as *const u8, total_len) };
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    match st.rt.hip_module_load_data(bytes) {
        Ok(h) => {
            unsafe { *module = to_ptr(h.raw()) };
            HipResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipModuleUnload(module: HipModuleT) -> HipResult {
    let m = match from_ptr(module) {
        Ok(id) => HipModuleHandle(id),
        Err(e) => return e,
    };
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    to_hip_result(st.rt.hip_module_unload(m))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipModuleGetFunction(
    func: *mut HipFunctionT,
    module: HipModuleT,
    name: *const c_char,
) -> HipResult {
    if func.is_null() || name.is_null() {
        return HipResult::ErrorInvalidValue;
    }
    let m = match from_ptr(module) {
        Ok(id) => HipModuleHandle(id),
        Err(e) => return e,
    };
    let Ok(name_str) = unsafe { CStr::from_ptr(name) }.to_str() else {
        return HipResult::ErrorInvalidValue;
    };
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    match st.rt.hip_module_get_function(m, name_str) {
        Ok(h) => {
            unsafe { *func = to_ptr(h.raw()) };
            HipResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipModuleLaunchKernel(
    func: HipFunctionT,
    grid_dim_x: u32,
    grid_dim_y: u32,
    grid_dim_z: u32,
    block_dim_x: u32,
    block_dim_y: u32,
    block_dim_z: u32,
    shared_mem_bytes: u32,
    stream: HipStreamT,
    _kernel_params: *mut *mut c_void,
    extra: *mut *mut c_void,
) -> HipResult {
    let f = match from_ptr(func) {
        Ok(id) => HipFunctionHandle(id),
        Err(e) => return e,
    };
    let sh = if stream.is_null() {
        None
    } else {
        Some(HipStreamHandle(stream as usize as u64))
    };

    let mut kernarg = Vec::new();
    if !extra.is_null() {
        let mut buf_ptr: *const u8 = std::ptr::null();
        let mut buf_size: usize = 0;
        let mut i = 0usize;
        loop {
            let tag = unsafe { *extra.add(i) } as usize;
            if tag == HIP_LAUNCH_PARAM_END || tag == 0 {
                break;
            } else if tag == HIP_LAUNCH_PARAM_BUFFER_POINTER {
                buf_ptr = unsafe { *extra.add(i + 1) } as *const u8;
                i += 2;
            } else if tag == HIP_LAUNCH_PARAM_BUFFER_SIZE {
                let sz_ptr = unsafe { *extra.add(i + 1) } as *const usize;
                if sz_ptr.is_null() {
                    return HipResult::ErrorInvalidValue;
                }
                buf_size = unsafe { *sz_ptr };
                i += 2;
            } else {
                return HipResult::ErrorInvalidValue;
            }
        }
        if !buf_ptr.is_null() && buf_size > 0 {
            kernarg = unsafe { std::slice::from_raw_parts(buf_ptr, buf_size) }.to_vec();
        }
    }

    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    to_hip_result(st.rt.hip_module_launch_kernel(
        f,
        [grid_dim_x, grid_dim_y, grid_dim_z],
        [block_dim_x, block_dim_y, block_dim_z],
        shared_mem_bytes,
        sh,
        &kernarg,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipDeviceGetName(
    name: *mut c_char,
    len: i32,
    device_id: i32,
) -> HipResult {
    if name.is_null() || len <= 0 {
        return HipResult::ErrorInvalidValue;
    }
    let Ok(st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    match st.rt.hip_get_device_properties(device_id) {
        Ok(p) => {
            let src = p.name_str().as_bytes();
            let max_copy = (len as usize).saturating_sub(1);
            let n = src.len().min(max_copy);
            unsafe {
                std::ptr::copy_nonoverlapping(src.as_ptr(), name as *mut u8, n);
                *(name as *mut u8).add(n) = 0;
            }
            HipResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipDeviceCanAccessPeer(
    can_access_peer: *mut i32,
    device_id: i32,
    peer_device_id: i32,
) -> HipResult {
    if can_access_peer.is_null() {
        return HipResult::ErrorInvalidValue;
    }
    let Ok(st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    match st.rt.hip_device_can_access_peer(device_id, peer_device_id) {
        Ok((ok, _)) => {
            unsafe { *can_access_peer = if ok { 1 } else { 0 } };
            HipResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipMemcpyPeer(
    dst: *mut c_void,
    dst_device_id: i32,
    src: *const c_void,
    src_device_id: i32,
    size_bytes: usize,
) -> HipResult {
    if dst.is_null() || src.is_null() {
        return HipResult::ErrorInvalidValue;
    }
    let Ok(mut st) = state().lock() else {
        return HipResult::ErrorUnknown;
    };
    let count = match st.rt.hip_get_device_count() {
        Ok(n) => n,
        Err(e) => return e,
    };
    let Ok(dst_dev) = usize::try_from(dst_device_id) else {
        return HipResult::ErrorInvalidDevice;
    };
    let Ok(src_dev) = usize::try_from(src_device_id) else {
        return HipResult::ErrorInvalidDevice;
    };
    if dst_dev >= count || src_dev >= count {
        return HipResult::ErrorInvalidDevice;
    }
    if size_bytes == 0 {
        return HipResult::Success;
    }
    to_hip_result(st.rt.backend_mut().p2p_copy_between_devices(
        dst_dev,
        dst as usize as u64,
        src_dev,
        src as usize as u64,
        size_bytes as u64,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hipMemcpyDtoD(
    dst: *mut c_void,
    src: *const c_void,
    size_bytes: usize,
) -> HipResult {
    unsafe { hipMemcpy(dst, src, size_bytes, HipMemcpyKind::DeviceToDevice as i32) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hsaco::HsacoBuilder;
    use std::ffi::CString;
    use std::ptr;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn hip_c_abi_roundtrip_and_null_guards() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            assert_eq!(hipGetDeviceCount(ptr::null_mut()), HipResult::ErrorInvalidValue);
            assert_eq!(hipInit(1), HipResult::ErrorInvalidValue);
            assert_eq!(hipInit(0), HipResult::Success);

            let mut count = 0i32;
            assert_eq!(hipGetDeviceCount(&mut count), HipResult::Success);
            assert_eq!(count, 16);

            let mut prop = HipDeviceProp::default();
            assert_eq!(hipGetDeviceProperties(&mut prop, 5), HipResult::Success);
            assert_eq!(prop.name_str(), "AMD Instinct MI300X");
            assert_eq!(hipSetDevice(5), HipResult::Success);

            let mut d_ptr: *mut c_void = ptr::null_mut();
            let mut h_ptr: *mut c_void = ptr::null_mut();
            assert_eq!(hipMalloc(&mut d_ptr, 4096), HipResult::Success);
            assert_eq!(hipHostMalloc(&mut h_ptr, 4096, 0), HipResult::Success);

            let host_words = std::slice::from_raw_parts_mut(h_ptr as *mut u32, 64);
            for (i, w) in host_words.iter_mut().enumerate() {
                *w = (i as u32).wrapping_mul(0x9e37_79b9) ^ 0x42;
            }
            let expected: Vec<u32> = host_words
                .iter()
                .enumerate()
                .map(|(i, &w)| w.wrapping_mul(1664525).wrapping_add(1013904223) ^ (i as u32))
                .collect();

            let hsaco = HsacoBuilder::new()
                .add_simple_kernel("gcl_step", 64, 16, 0, vec![0xbf; 16])
                .build();
            let mut module: HipModuleT = ptr::null_mut();
            let mut func: HipFunctionT = ptr::null_mut();
            assert_eq!(
                hipModuleLoadData(&mut module, hsaco.as_ptr() as *const c_void),
                HipResult::Success
            );
            let cname = CString::new("gcl_step").unwrap();
            assert_eq!(hipModuleGetFunction(&mut func, module, cname.as_ptr()), HipResult::Success);

            let mut stream: HipStreamT = ptr::null_mut();
            let mut ev: HipEventT = ptr::null_mut();
            assert_eq!(hipStreamCreate(&mut stream), HipResult::Success);
            assert_eq!(hipEventCreate(&mut ev), HipResult::Success);

            assert_eq!(
                hipMemcpyAsync(d_ptr, h_ptr, 256, HipMemcpyKind::HostToDevice as i32, stream),
                HipResult::Success
            );

            let mut ka = [0u8; 16];
            ka[0..8].copy_from_slice(&(d_ptr as usize as u64).to_le_bytes());
            ka[8..12].copy_from_slice(&64u32.to_le_bytes());
            ka[12..16].copy_from_slice(&1u32.to_le_bytes());
            let mut ka_len = ka.len();
            let mut extra = [
                HIP_LAUNCH_PARAM_BUFFER_POINTER as *mut c_void,
                ka.as_mut_ptr() as *mut c_void,
                HIP_LAUNCH_PARAM_BUFFER_SIZE as *mut c_void,
                (&mut ka_len as *mut usize) as *mut c_void,
                HIP_LAUNCH_PARAM_END as *mut c_void,
            ];

            assert_eq!(
                hipModuleLaunchKernel(func, 1, 1, 1, 64, 1, 1, 0, stream, ptr::null_mut(), extra.as_mut_ptr()),
                HipResult::Success
            );
            assert_eq!(hipEventRecord(ev, stream), HipResult::Success);
            assert_eq!(hipEventSynchronize(ev), HipResult::Success);
            assert_eq!(
                hipMemcpy(h_ptr, d_ptr, 256, HipMemcpyKind::DeviceToHost as i32),
                HipResult::Success
            );

            let got = std::slice::from_raw_parts(h_ptr as *const u32, 64);
            assert_eq!(got, expected.as_slice());

            let mut p2p = 0i32;
            assert_eq!(hipDeviceCanAccessPeer(&mut p2p, 5, 7), HipResult::Success);
            assert_eq!(p2p, 1);

            assert_eq!(hipStreamDestroy(ptr::null_mut()), HipResult::ErrorInvalidHandle);
            assert_eq!(hipEventDestroy(ev), HipResult::Success);
            assert_eq!(hipStreamDestroy(stream), HipResult::Success);
            assert_eq!(hipModuleUnload(module), HipResult::Success);
            assert_eq!(hipFree(d_ptr), HipResult::Success);
            assert_eq!(hipHostFree(h_ptr), HipResult::Success);
        }
    }

    #[test]
    fn hip_c_abi_rejects_host_buffer_overrun() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            assert_eq!(hipInit(0), HipResult::Success);
            assert_eq!(hipSetDevice(0), HipResult::Success);

            let mut d_ptr: *mut c_void = ptr::null_mut();
            let mut h_ptr: *mut c_void = ptr::null_mut();
            assert_eq!(hipMalloc(&mut d_ptr, 8192), HipResult::Success);
            assert_eq!(hipHostMalloc(&mut h_ptr, 4096, 0), HipResult::Success);

            // Exact allocation succeeds
            assert_eq!(
                hipMemcpy(d_ptr, h_ptr, 4096, HipMemcpyKind::HostToDevice as i32),
                HipResult::Success
            );

            // Overrunning registered hipHostMalloc bounds must fail cleanly with ErrorInvalidValue
            assert_eq!(
                hipMemcpy(d_ptr, h_ptr, 4097, HipMemcpyKind::HostToDevice as i32),
                HipResult::ErrorInvalidValue
            );
            assert_eq!(
                hipMemcpy(h_ptr, d_ptr, 4097, HipMemcpyKind::DeviceToHost as i32),
                HipResult::ErrorInvalidValue
            );
            assert_eq!(
                hipMemcpy(d_ptr, h_ptr, usize::MAX, HipMemcpyKind::Default as i32),
                HipResult::ErrorInvalidValue
            );
            let h_mid = (h_ptr as *mut u8).add(2048) as *mut c_void;
            assert_eq!(
                hipMemcpy(d_ptr, h_mid, 2049, HipMemcpyKind::HostToDevice as i32),
                HipResult::ErrorInvalidValue
            );
            assert_eq!(hipMemset(h_mid, 0xAB, 2049), HipResult::ErrorInvalidValue);

            assert_eq!(hipFree(d_ptr), HipResult::Success);
            assert_eq!(hipHostFree(h_ptr), HipResult::Success);
        }
    }

    #[test]
    fn hip_c_abi_device_get_name_and_memcpy_peer() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            assert_eq!(hipInit(0), HipResult::Success);

            let mut name_buf = [0 as c_char; 128];
            assert_eq!(
                hipDeviceGetName(ptr::null_mut(), 128, 5),
                HipResult::ErrorInvalidValue
            );
            assert_eq!(
                hipDeviceGetName(name_buf.as_mut_ptr(), 0, 5),
                HipResult::ErrorInvalidValue
            );
            assert_eq!(
                hipDeviceGetName(name_buf.as_mut_ptr(), name_buf.len() as i32, 5),
                HipResult::Success
            );
            let name = CStr::from_ptr(name_buf.as_ptr()).to_str().unwrap();
            assert_eq!(name, "AMD Instinct MI300X");

            let mut can_peer = 0i32;
            assert_eq!(hipDeviceCanAccessPeer(&mut can_peer, 5, 7), HipResult::Success);
            assert_eq!(can_peer, 1);

            let mut d_src: *mut c_void = ptr::null_mut();
            let mut d_dst: *mut c_void = ptr::null_mut();
            let mut h_in: *mut c_void = ptr::null_mut();
            let mut h_out: *mut c_void = ptr::null_mut();

            assert_eq!(hipSetDevice(5), HipResult::Success);
            assert_eq!(hipMalloc(&mut d_src, 4096), HipResult::Success);
            assert_eq!(hipHostMalloc(&mut h_in, 4096, 0), HipResult::Success);
            assert_eq!(hipHostMalloc(&mut h_out, 4096, 0), HipResult::Success);

            let in_words = std::slice::from_raw_parts_mut(h_in as *mut u32, 1024);
            for (i, w) in in_words.iter_mut().enumerate() {
                *w = 0xA5A5_0000u32 ^ (i as u32).wrapping_mul(0x27d4_eb2d);
            }
            assert_eq!(
                hipMemcpy(d_src, h_in, 4096, HipMemcpyKind::HostToDevice as i32),
                HipResult::Success
            );

            assert_eq!(hipSetDevice(7), HipResult::Success);
            assert_eq!(hipMalloc(&mut d_dst, 4096), HipResult::Success);

            assert_eq!(
                hipMemcpyPeer(ptr::null_mut(), 7, d_src, 5, 4096),
                HipResult::ErrorInvalidValue
            );
            assert_eq!(
                hipMemcpyPeer(d_dst, 99, d_src, 5, 4096),
                HipResult::ErrorInvalidDevice
            );
            assert_eq!(
                hipMemcpyPeer(d_dst, 7, d_src, 5, 4096),
                HipResult::Success
            );
            assert_eq!(
                hipMemcpy(h_out, d_dst, 4096, HipMemcpyKind::DeviceToHost as i32),
                HipResult::Success
            );

            let out_words = std::slice::from_raw_parts(h_out as *const u32, 1024);
            assert_eq!(out_words, in_words);

            assert_eq!(hipFree(d_dst), HipResult::Success);
            assert_eq!(hipFree(d_src), HipResult::Success);
            assert_eq!(hipHostFree(h_in), HipResult::Success);
            assert_eq!(hipHostFree(h_out), HipResult::Success);
        }
    }
}
