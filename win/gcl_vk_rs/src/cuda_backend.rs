//! `#![no_std]` CUDA VRAM backing, SPIR-V -> PTX module cache, and command
//! buffer GPU execution backend for `gcl_vk_rs`.
//!
//! Receives a dynamically-loaded `nvcuda.dll` function-pointer table from the
//! thin Win32 loader shim in `gcl_vk_icd.c` and manages all VRAM allocations,
//! buffer bindings, shader word caches, PTX module/function handles, command
//! recording, and GPU dispatch/copy replay without `std` or host heap allocations.

use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::rt_pipeline::{
    BvhNode, GLOBAL_RT, GclRayHit, GclRayQueryInput, GclVkRtStats, MAX_BVH_NODES,
    MAX_BVH_TRIANGLES, RT_BVH2_PTX, RT_BVH2_PTX_ENTRY, RT_RAY_QUERY_PTX_ENTRY, Triangle,
    VK_PIPELINE_BIND_POINT_RAY_TRACING_KHR,
};
use crate::spirv_to_ptx::{GclPtxMeta, translate_spirv_to_ptx};
use crate::state::GLOBAL_VK;
use crate::types::{VK_SUCCESS, VkBufferCopy};

pub type CuDevicePtr = u64;
pub type CuDevice = i32;
pub type CuContext = *mut c_void;
pub type CuModule = *mut c_void;
pub type CuFunction = *mut c_void;
pub type CuStream = *mut c_void;

pub const CUDA_MAX_MEMS: usize = 64;
pub const CUDA_MAX_BUFS: usize = 128;
pub const CUDA_MAX_CBS: usize = 64;
pub const CUDA_MAX_CMDS: usize = 64;
pub const CUDA_MAX_SHADERS: usize = 32;
pub const CUDA_MAX_SHADER_WORDS: usize = 1024;
pub const CUDA_MAX_PIPES: usize = 64;
pub const CUDA_MAX_SETS: usize = 4;
pub const CUDA_MAX_PUSH_CONSTANTS: usize = 128;
pub const CUDA_PTX_SCRATCH_CAP: usize = 16384;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclVkCudaStats {
    pub cuda_active: u32,
    pub vram_alloc_count: u32,
    pub htod_count: u32,
    pub dtod_count: u32,
    pub dtoh_count: u32,
    pub sync_count: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GclCudaVtable {
    pub dev: CuDevice,
    pub ctx: CuContext,
    pub f_ctx_set_current: Option<unsafe extern "C" fn(CuContext) -> i32>,
    pub f_ctx_get_current: Option<unsafe extern "C" fn(*mut CuContext) -> i32>,
    pub f_ctx_sync: Option<unsafe extern "C" fn() -> i32>,
    pub f_mem_alloc: Option<unsafe extern "C" fn(*mut CuDevicePtr, usize) -> i32>,
    pub f_mem_free: Option<unsafe extern "C" fn(CuDevicePtr) -> i32>,
    pub f_memcpy_htod: Option<unsafe extern "C" fn(CuDevicePtr, *const c_void, usize) -> i32>,
    pub f_memcpy_dtoh: Option<unsafe extern "C" fn(*mut c_void, CuDevicePtr, usize) -> i32>,
    pub f_memcpy_dtod: Option<unsafe extern "C" fn(CuDevicePtr, CuDevicePtr, usize) -> i32>,
    pub f_mod_load_data: Option<unsafe extern "C" fn(*mut CuModule, *const c_void) -> i32>,
    pub f_mod_unload: Option<unsafe extern "C" fn(CuModule) -> i32>,
    pub f_mod_get_func: Option<unsafe extern "C" fn(*mut CuFunction, CuModule, *const u8) -> i32>,
    pub f_launch_kernel: Option<
        unsafe extern "C" fn(
            CuFunction,
            u32,
            u32,
            u32,
            u32,
            u32,
            u32,
            u32,
            CuStream,
            *mut *mut c_void,
            *mut *mut c_void,
        ) -> i32,
    >,
}

impl GclCudaVtable {
    pub const fn empty() -> Self {
        Self {
            dev: 0,
            ctx: ptr::null_mut(),
            f_ctx_set_current: None,
            f_ctx_get_current: None,
            f_ctx_sync: None,
            f_mem_alloc: None,
            f_mem_free: None,
            f_memcpy_htod: None,
            f_memcpy_dtoh: None,
            f_memcpy_dtod: None,
            f_mod_load_data: None,
            f_mod_unload: None,
            f_mod_get_func: None,
            f_launch_kernel: None,
        }
    }

    pub fn is_valid(&self) -> bool {
        !self.ctx.is_null()
            && self.f_ctx_set_current.is_some()
            && self.f_ctx_sync.is_some()
            && self.f_mem_alloc.is_some()
            && self.f_mem_free.is_some()
            && self.f_memcpy_htod.is_some()
            && self.f_memcpy_dtoh.is_some()
            && self.f_memcpy_dtod.is_some()
    }

    pub fn ensure_ctx(&self) -> bool {
        let Some(f_set) = self.f_ctx_set_current else {
            return false;
        };
        if self.ctx.is_null() {
            return false;
        }
        if let Some(f_get) = self.f_ctx_get_current {
            let mut cur: CuContext = ptr::null_mut();
            if unsafe { f_get(&mut cur) } == 0 && cur == self.ctx {
                return true;
            }
        }
        unsafe { f_set(self.ctx) == 0 }
    }
}

#[derive(Copy, Clone)]
struct CudaMemEntry {
    active: bool,
    device: usize,
    memory: u64,
    dptr: CuDevicePtr,
    size: u64,
    vram_dirty: bool,
}

impl CudaMemEntry {
    const fn empty() -> Self {
        Self {
            active: false,
            device: 0,
            memory: 0,
            dptr: 0,
            size: 0,
            vram_dirty: false,
        }
    }
}

#[derive(Copy, Clone)]
struct CudaBufEntry {
    active: bool,
    device: usize,
    buffer: u64,
    memory: u64,
    mem_offset: u64,
}

impl CudaBufEntry {
    const fn empty() -> Self {
        Self {
            active: false,
            device: 0,
            buffer: 0,
            memory: 0,
            mem_offset: 0,
        }
    }
}

#[derive(Copy, Clone)]
struct CudaShaderEntry {
    active: bool,
    device: usize,
    module: u64,
    word_count: usize,
    words: [u32; CUDA_MAX_SHADER_WORDS],
}

impl CudaShaderEntry {
    const fn empty() -> Self {
        Self {
            active: false,
            device: 0,
            module: 0,
            word_count: 0,
            words: [0u32; CUDA_MAX_SHADER_WORDS],
        }
    }
}

#[derive(Copy, Clone)]
struct CudaPipeEntry {
    active: bool,
    device: usize,
    pipeline: u64,
    shader_module: u64,
    meta: GclPtxMeta,
    cu_mod: CuModule,
    cu_func: CuFunction,
}

impl CudaPipeEntry {
    const fn empty() -> Self {
        Self {
            active: false,
            device: 0,
            pipeline: 0,
            shader_module: 0,
            meta: GclPtxMeta::empty(),
            cu_mod: ptr::null_mut(),
            cu_func: ptr::null_mut(),
        }
    }
}

#[derive(Copy, Clone)]
enum CudaCmdRec {
    None,
    Copy {
        src_buf: u64,
        dst_buf: u64,
        src_off: u64,
        dst_off: u64,
        size: u64,
    },
    BindPipeline {
        bind_point: u32,
        pipeline: u64,
    },
    BindDescSets {
        bind_point: u32,
        first_set: u32,
        set_count: u32,
        sets: [u64; CUDA_MAX_SETS],
    },
    Dispatch {
        gx: u32,
        gy: u32,
        gz: u32,
    },
    TraceRays {
        width: u32,
        height: u32,
        depth: u32,
    },
    PushConstants {
        offset: u32,
        size: u32,
    },
}

#[derive(Copy, Clone)]
struct CudaCbEntry {
    active: bool,
    cmd: usize,
    device: usize,
    count: usize,
    push_const_data: [u8; CUDA_MAX_PUSH_CONSTANTS],
    cmds: [CudaCmdRec; CUDA_MAX_CMDS],
}

impl CudaCbEntry {
    const fn empty() -> Self {
        Self {
            active: false,
            cmd: 0,
            device: 0,
            count: 0,
            push_const_data: [0u8; CUDA_MAX_PUSH_CONSTANTS],
            cmds: [CudaCmdRec::None; CUDA_MAX_CMDS],
        }
    }
}

pub struct CudaBackend {
    active: bool,
    vt: GclCudaVtable,
    vram_alloc_count: u32,
    htod_count: u32,
    dtod_count: u32,
    dtoh_count: u32,
    sync_count: u32,
    dispatch_count: u32,
    pc_dptr: CuDevicePtr,
    rt_cu_mod: CuModule,
    rt_cu_func: CuFunction,
    rt_rq_func: CuFunction,
    rt_stats: GclVkRtStats,
    mems: [CudaMemEntry; CUDA_MAX_MEMS],
    bufs: [CudaBufEntry; CUDA_MAX_BUFS],
    cbs: [CudaCbEntry; CUDA_MAX_CBS],
    shaders: [CudaShaderEntry; CUDA_MAX_SHADERS],
    pipes: [CudaPipeEntry; CUDA_MAX_PIPES],
}

impl CudaBackend {
    pub const fn new() -> Self {
        Self {
            active: false,
            vt: GclCudaVtable::empty(),
            vram_alloc_count: 0,
            htod_count: 0,
            dtod_count: 0,
            dtoh_count: 0,
            sync_count: 0,
            dispatch_count: 0,
            pc_dptr: 0,
            rt_cu_mod: ptr::null_mut(),
            rt_cu_func: ptr::null_mut(),
            rt_rq_func: ptr::null_mut(),
            rt_stats: GclVkRtStats {
                gpu_rt_dispatches: 0,
                cpu_rt_fallbacks: 0,
                rays_traced: 0,
                last_width: 0,
                last_height: 0,
                last_backend: 0,
            },
            mems: [CudaMemEntry::empty(); CUDA_MAX_MEMS],
            bufs: [CudaBufEntry::empty(); CUDA_MAX_BUFS],
            cbs: [CudaCbEntry::empty(); CUDA_MAX_CBS],
            shaders: [CudaShaderEntry::empty(); CUDA_MAX_SHADERS],
            pipes: [CudaPipeEntry::empty(); CUDA_MAX_PIPES],
        }
    }

    pub fn init(&mut self, vtable: &GclCudaVtable) -> bool {
        if !vtable.is_valid() {
            return false;
        }
        self.vt = *vtable;
        self.active = true;
        true
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn stats(&self) -> GclVkCudaStats {
        GclVkCudaStats {
            cuda_active: u32::from(self.active),
            vram_alloc_count: self.vram_alloc_count,
            htod_count: self.htod_count,
            dtod_count: self.dtod_count,
            dtoh_count: self.dtoh_count,
            sync_count: self.sync_count,
        }
    }

    pub fn dispatch_count(&self) -> u32 {
        self.dispatch_count
    }

    pub fn rt_stats(&self) -> GclVkRtStats {
        self.rt_stats
    }

    fn find_mem(&self, device: usize, memory: u64) -> Option<usize> {
        self.mems
            .iter()
            .position(|m| m.active && m.device == device && m.memory == memory)
    }

    fn find_buf(&self, device: usize, buffer: u64) -> Option<usize> {
        self.bufs
            .iter()
            .position(|b| b.active && b.device == device && b.buffer == buffer)
    }

    fn find_cb(&self, cmd: usize) -> Option<usize> {
        self.cbs.iter().position(|c| c.active && c.cmd == cmd)
    }

    fn find_shader(&self, device: usize, module: u64) -> Option<usize> {
        self.shaders
            .iter()
            .position(|s| s.active && s.device == device && s.module == module)
    }

    fn find_pipe(&self, device: usize, pipeline: u64) -> Option<usize> {
        self.pipes
            .iter()
            .position(|p| p.active && p.device == device && p.pipeline == pipeline)
    }

    fn detach_device(
        &mut self,
        device: usize,
        out_dptrs: &mut [CuDevicePtr; CUDA_MAX_MEMS],
        out_mods: &mut [CuModule; CUDA_MAX_PIPES],
    ) -> (usize, usize, Option<GclCudaVtable>) {
        let mut dptr_cnt = 0usize;
        for m in &mut self.mems {
            if m.active && m.device == device {
                if m.dptr != 0 && dptr_cnt < CUDA_MAX_MEMS {
                    out_dptrs[dptr_cnt] = m.dptr;
                    dptr_cnt += 1;
                }
                m.active = false;
            }
        }
        for b in &mut self.bufs {
            if b.active && b.device == device {
                b.active = false;
            }
        }
        for c in &mut self.cbs {
            if c.active && c.device == device {
                c.active = false;
            }
        }
        let mut mod_cnt = 0usize;
        for p in &mut self.pipes {
            if p.active && p.device == device {
                if !p.cu_mod.is_null() && mod_cnt < CUDA_MAX_PIPES {
                    out_mods[mod_cnt] = p.cu_mod;
                    mod_cnt += 1;
                }
                *p = CudaPipeEntry::empty();
            }
        }
        for s in &mut self.shaders {
            if s.active && s.device == device {
                s.active = false;
                s.word_count = 0;
            }
        }
        let vt = if self.active { Some(self.vt) } else { None };
        (dptr_cnt, mod_cnt, vt)
    }
}

pub struct GlobalCudaState {
    lock: AtomicBool,
    inner: UnsafeCell<CudaBackend>,
}

unsafe impl Sync for GlobalCudaState {}

impl GlobalCudaState {
    pub const fn new() -> Self {
        Self {
            lock: AtomicBool::new(false),
            inner: UnsafeCell::new(CudaBackend::new()),
        }
    }

    fn with_lock<R>(&self, f: impl FnOnce(&mut CudaBackend) -> R) -> R {
        while self
            .lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        let res = f(unsafe { &mut *self.inner.get() });
        self.lock.store(false, Ordering::Release);
        res
    }

    pub fn init(&self, vtable: &GclCudaVtable) -> bool {
        self.with_lock(|b| b.init(vtable))
    }

    pub fn stats(&self) -> GclVkCudaStats {
        self.with_lock(|b| b.stats())
    }

    pub fn rt_stats(&self) -> GclVkRtStats {
        self.with_lock(|b| b.rt_stats())
    }

    pub fn on_destroy_device(&self, device: *const c_void) {
        let mut dptrs = [0u64; CUDA_MAX_MEMS];
        let mut mods = [ptr::null_mut::<c_void>(); CUDA_MAX_PIPES];
        let (dptr_cnt, mod_cnt, vt_opt) =
            self.with_lock(|b| b.detach_device(device as usize, &mut dptrs, &mut mods));
        if let Some(vt) = vt_opt {
            if (dptr_cnt > 0 || mod_cnt > 0) && vt.ensure_ctx() {
                if let Some(f_free) = vt.f_mem_free {
                    for &dptr in &dptrs[..dptr_cnt] {
                        unsafe {
                            f_free(dptr);
                        }
                    }
                }
                if let Some(f_unload) = vt.f_mod_unload {
                    for &cm in &mods[..mod_cnt] {
                        unsafe {
                            f_unload(cm);
                        }
                    }
                }
            }
        }
    }

    pub fn on_allocate_memory(
        &self,
        device: *const c_void,
        memory: u64,
        alloc_size: u64,
        mem_type: u32,
    ) {
        // Back DEVICE_LOCAL allocations (types 0 and 3) with real CUDA VRAM when active.
        let is_device_local = mem_type == 0 || mem_type == 3;
        if !is_device_local || alloc_size == 0 {
            return;
        }
        let vt_opt = self.with_lock(|b| if b.active { Some(b.vt) } else { None });
        let Some(vt) = vt_opt else { return };
        if !vt.ensure_ctx() {
            return;
        }
        let Some(f_alloc) = vt.f_mem_alloc else {
            return;
        };
        let mut dptr: CuDevicePtr = 0;
        if unsafe { f_alloc(&mut dptr, alloc_size as usize) } != 0 || dptr == 0 {
            return;
        }
        let stored = self.with_lock(|b| {
            for m in &mut b.mems {
                if !m.active {
                    *m = CudaMemEntry {
                        active: true,
                        device: device as usize,
                        memory,
                        dptr,
                        size: alloc_size,
                        vram_dirty: false,
                    };
                    b.vram_alloc_count = b.vram_alloc_count.wrapping_add(1);
                    return true;
                }
            }
            false
        });
        if !stored {
            if let Some(f_free) = vt.f_mem_free {
                unsafe {
                    f_free(dptr);
                }
            }
        }
    }

    pub fn on_free_memory(&self, device: *const c_void, memory: u64) {
        let (dptr, vt_opt) = self.with_lock(|b| {
            let mut dptr = 0u64;
            if let Some(idx) = b.find_mem(device as usize, memory) {
                dptr = b.mems[idx].dptr;
                b.mems[idx].active = false;
            }
            (dptr, if b.active { Some(b.vt) } else { None })
        });
        if dptr != 0 {
            if let Some(vt) = vt_opt {
                if vt.ensure_ctx() {
                    if let Some(f_free) = vt.f_mem_free {
                        unsafe {
                            f_free(dptr);
                        }
                    }
                }
            }
        }
    }

    pub fn on_map_memory(
        &self,
        device: *const c_void,
        memory: u64,
        offset: u64,
        size: u64,
        mapped_ptr: *mut c_void,
    ) {
        if mapped_ptr.is_null() {
            return;
        }
        let (dptr, msize, vt_opt) = self.with_lock(|b| {
            let mut dptr = 0u64;
            let mut msize = 0u64;
            if let Some(idx) = b.find_mem(device as usize, memory) {
                dptr = b.mems[idx].dptr;
                msize = b.mems[idx].size;
            }
            (dptr, msize, if b.active { Some(b.vt) } else { None })
        });
        if dptr != 0 && offset < msize {
            if let Some(vt) = vt_opt {
                if vt.ensure_ctx() {
                    if let Some(f_dtoh) = vt.f_memcpy_dtoh {
                        let eff = if size == u64::MAX {
                            msize - offset
                        } else {
                            size
                        };
                        if eff > 0 && offset.saturating_add(eff) <= msize {
                            unsafe {
                                f_dtoh(mapped_ptr, dptr + offset, eff as usize);
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn on_unmap_memory_with<FHost>(
        &self,
        device: *const c_void,
        memory: u64,
        get_host_ptr: FHost,
    ) where
        FHost: FnOnce(*const c_void, u64) -> Option<(*mut u8, usize)>,
    {
        let (dptr, msize, vt_opt) = self.with_lock(|b| {
            let mut dptr = 0u64;
            let mut msize = 0u64;
            if let Some(idx) = b.find_mem(device as usize, memory) {
                dptr = b.mems[idx].dptr;
                msize = b.mems[idx].size;
            }
            (dptr, msize, if b.active { Some(b.vt) } else { None })
        });
        if dptr != 0 && msize > 0 {
            if let Some(vt) = vt_opt {
                if vt.ensure_ctx() {
                    if let Some(f_htod) = vt.f_memcpy_htod {
                        if let Some((hptr, hcap)) = get_host_ptr(device, memory) {
                            if !hptr.is_null() && hcap > 0 {
                                let sync_sz = (msize.min(hcap as u64)) as usize;
                                if unsafe {
                                    f_htod(dptr, hptr as *const c_void, sync_sz)
                                } == 0
                                {
                                    self.with_lock(|b| {
                                        if let Some(idx) = b.find_mem(device as usize, memory) {
                                            b.mems[idx].vram_dirty = true;
                                        }
                                        b.htod_count = b.htod_count.wrapping_add(1);
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn on_unmap_memory(&self, device: *const c_void, memory: u64) {
        self.on_unmap_memory_with(device, memory, |dev, mem| {
            let mut hptr: *mut u8 = ptr::null_mut();
            let mut hcap: usize = 0;
            let rc = GLOBAL_VK.with_lock(|st| {
                st.get_memory_host_ptr(dev, mem, &mut hptr, &mut hcap)
            });
            if rc == VK_SUCCESS && !hptr.is_null() && hcap > 0 {
                Some((hptr, hcap))
            } else {
                None
            }
        });
    }

    pub fn on_destroy_buffer(&self, device: *const c_void, buffer: u64) {
        self.with_lock(|b| {
            if let Some(idx) = b.find_buf(device as usize, buffer) {
                b.bufs[idx].active = false;
            }
        });
    }

    pub fn on_bind_buffer_memory(
        &self,
        device: *const c_void,
        buffer: u64,
        memory: u64,
        mem_offset: u64,
    ) {
        let dev_key = device as usize;
        self.with_lock(|b| {
            let slot = b
                .find_buf(dev_key, buffer)
                .or_else(|| b.bufs.iter().position(|e| !e.active));
            if let Some(idx) = slot {
                b.bufs[idx] = CudaBufEntry {
                    active: true,
                    device: dev_key,
                    buffer,
                    memory,
                    mem_offset,
                };
            }
        });
    }

    pub fn on_create_shader_module(
        &self,
        device: *const c_void,
        module: u64,
        code_size: usize,
        code: *const u32,
    ) {
        if module == 0 || code.is_null() || code_size < 20 {
            return;
        }
        let wc = code_size / 4;
        if wc == 0 || wc > CUDA_MAX_SHADER_WORDS {
            return;
        }
        let words = unsafe { core::slice::from_raw_parts(code, wc) };
        let dev_key = device as usize;
        self.with_lock(|b| {
            for s in &mut b.shaders {
                if !s.active {
                    s.active = true;
                    s.device = dev_key;
                    s.module = module;
                    s.word_count = wc;
                    s.words[..wc].copy_from_slice(words);
                    break;
                }
            }
        });
    }

    pub fn on_destroy_shader_module(&self, device: *const c_void, module: u64) {
        self.with_lock(|b| {
            if let Some(idx) = b.find_shader(device as usize, module) {
                b.shaders[idx].active = false;
                b.shaders[idx].word_count = 0;
            }
        });
    }

    fn translate_and_load_shader(
        &self,
        device: usize,
        shader_module: u64,
    ) -> Option<(GclPtxMeta, CuModule, CuFunction)> {
        let mut words_copy = [0u32; CUDA_MAX_SHADER_WORDS];
        let (wc, vt_opt) = self.with_lock(|b| {
            let mut wc = 0usize;
            if let Some(idx) = b.find_shader(device, shader_module) {
                wc = b.shaders[idx].word_count.min(CUDA_MAX_SHADER_WORDS);
                words_copy[..wc].copy_from_slice(&b.shaders[idx].words[..wc]);
            }
            (wc, if b.active { Some(b.vt) } else { None })
        });
        if wc == 0 {
            return None;
        }

        // Leave final byte as NUL for cuModuleLoadData.
        let mut ptx_buf = [0u8; CUDA_PTX_SCRATCH_CAP];
        let Ok((ptx_len, meta)) =
            translate_spirv_to_ptx(&words_copy[..wc], &mut ptx_buf[..CUDA_PTX_SCRATCH_CAP - 1])
        else {
            return None;
        };
        if ptx_len == 0 {
            return None;
        }
        ptx_buf[ptx_len] = 0;

        let mut cu_mod: CuModule = ptr::null_mut();
        let mut cu_func: CuFunction = ptr::null_mut();
        if let Some(vt) = vt_opt {
            if let (Some(f_load), Some(f_get_func)) = (vt.f_mod_load_data, vt.f_mod_get_func) {
                if vt.ensure_ctx()
                    && unsafe { f_load(&mut cu_mod, ptx_buf.as_ptr() as *const c_void) } == 0
                    && !cu_mod.is_null()
                {
                    if unsafe { f_get_func(&mut cu_func, cu_mod, meta.entry_name.as_ptr()) } != 0 {
                        if let Some(f_unload) = vt.f_mod_unload {
                            unsafe {
                                f_unload(cu_mod);
                            }
                        }
                        cu_mod = ptr::null_mut();
                        cu_func = ptr::null_mut();
                    }
                }
            }
        }
        Some((meta, cu_mod, cu_func))
    }

    pub fn on_create_compute_pipeline(
        &self,
        device: *const c_void,
        shader_module: u64,
        pipeline: u64,
    ) {
        let dev_key = device as usize;
        let Some((meta, cu_mod, cu_func)) = self.translate_and_load_shader(dev_key, shader_module)
        else {
            return;
        };
        let (stored, vt_opt) = self.with_lock(|b| {
            for p in &mut b.pipes {
                if !p.active {
                    *p = CudaPipeEntry {
                        active: true,
                        device: dev_key,
                        pipeline,
                        shader_module,
                        meta,
                        cu_mod,
                        cu_func,
                    };
                    return (true, None);
                }
            }
            (false, if b.active { Some(b.vt) } else { None })
        });
        if !stored && !cu_mod.is_null() {
            if let Some(vt) = vt_opt {
                if vt.ensure_ctx() {
                    if let Some(f_unload) = vt.f_mod_unload {
                        unsafe {
                            f_unload(cu_mod);
                        }
                    }
                }
            }
        }
    }

    pub fn on_destroy_pipeline(&self, device: *const c_void, pipeline: u64) {
        let (cu_mod, vt_opt) = self.with_lock(|b| {
            let mut cm = ptr::null_mut();
            if let Some(idx) = b.find_pipe(device as usize, pipeline) {
                cm = b.pipes[idx].cu_mod;
                b.pipes[idx] = CudaPipeEntry::empty();
            }
            (cm, if b.active { Some(b.vt) } else { None })
        });
        if !cu_mod.is_null() {
            if let Some(vt) = vt_opt {
                if vt.ensure_ctx() {
                    if let Some(f_unload) = vt.f_mod_unload {
                        unsafe {
                            f_unload(cu_mod);
                        }
                    }
                }
            }
        }
    }

    pub fn on_allocate_command_buffers(
        &self,
        device: *const c_void,
        count: u32,
        cmds: *const *mut c_void,
    ) {
        if cmds.is_null() || count == 0 {
            return;
        }
        let dev_key = device as usize;
        let slice = unsafe { core::slice::from_raw_parts(cmds, count as usize) };
        self.with_lock(|b| {
            for &cmd_ptr in slice {
                let cmd_key = cmd_ptr as usize;
                let slot = b
                    .find_cb(cmd_key)
                    .or_else(|| b.cbs.iter().position(|c| !c.active));
                if let Some(idx) = slot {
                    b.cbs[idx].active = true;
                    b.cbs[idx].cmd = cmd_key;
                    b.cbs[idx].device = dev_key;
                    b.cbs[idx].count = 0;
                }
            }
        });
    }

    pub fn on_free_command_buffers(&self, count: u32, cmds: *const *mut c_void) {
        if cmds.is_null() || count == 0 {
            return;
        }
        let slice = unsafe { core::slice::from_raw_parts(cmds, count as usize) };
        self.with_lock(|b| {
            for &cmd_ptr in slice {
                if let Some(idx) = b.find_cb(cmd_ptr as usize) {
                    b.cbs[idx].active = false;
                }
            }
        });
    }

    pub fn on_begin_command_buffer(&self, cmd: *mut c_void) {
        self.with_lock(|b| {
            if let Some(idx) = b.find_cb(cmd as usize) {
                b.cbs[idx].count = 0;
            }
        });
    }

    pub fn on_cmd_bind_pipeline(&self, cmd: *mut c_void, bind_point: u32, pipeline: u64) {
        self.with_lock(|b| {
            if let Some(idx) = b.find_cb(cmd as usize) {
                let cb = &mut b.cbs[idx];
                if cb.count < CUDA_MAX_CMDS {
                    cb.cmds[cb.count] = CudaCmdRec::BindPipeline {
                        bind_point,
                        pipeline,
                    };
                    cb.count += 1;
                }
            }
        });
    }

    pub fn on_cmd_bind_descriptor_sets(
        &self,
        cmd: *mut c_void,
        bind_point: u32,
        first_set: u32,
        set_count: u32,
        sets: *const u64,
    ) {
        if sets.is_null() || set_count == 0 || (set_count as usize) > CUDA_MAX_SETS {
            return;
        }
        let slice = unsafe { core::slice::from_raw_parts(sets, set_count as usize) };
        let mut arr = [0u64; CUDA_MAX_SETS];
        arr[..slice.len()].copy_from_slice(slice);
        self.with_lock(|b| {
            if let Some(idx) = b.find_cb(cmd as usize) {
                let cb = &mut b.cbs[idx];
                if cb.count < CUDA_MAX_CMDS {
                    cb.cmds[cb.count] = CudaCmdRec::BindDescSets {
                        bind_point,
                        first_set,
                        set_count,
                        sets: arr,
                    };
                    cb.count += 1;
                }
            }
        });
    }

    pub fn on_cmd_push_constants(
        &self,
        cmd: *mut c_void,
        offset: u32,
        size: u32,
        values: *const u8,
    ) {
        if values.is_null()
            || size == 0
            || (offset as usize) > CUDA_MAX_PUSH_CONSTANTS
            || (size as usize) > CUDA_MAX_PUSH_CONSTANTS - (offset as usize)
        {
            return;
        }
        let off = offset as usize;
        let sz = size as usize;
        let src = unsafe { core::slice::from_raw_parts(values, sz) };
        self.with_lock(|b| {
            if let Some(idx) = b.find_cb(cmd as usize) {
                let cb = &mut b.cbs[idx];
                cb.push_const_data[off..off + sz].copy_from_slice(src);
                if cb.count < CUDA_MAX_CMDS {
                    cb.cmds[cb.count] = CudaCmdRec::PushConstants { offset, size };
                    cb.count += 1;
                }
            }
        });
    }

    pub fn on_cmd_dispatch(&self, cmd: *mut c_void, gx: u32, gy: u32, gz: u32) {
        self.with_lock(|b| {
            if let Some(idx) = b.find_cb(cmd as usize) {
                let cb = &mut b.cbs[idx];
                if cb.count < CUDA_MAX_CMDS {
                    cb.cmds[cb.count] = CudaCmdRec::Dispatch { gx, gy, gz };
                    cb.count += 1;
                }
            }
        });
    }

    pub fn on_cmd_trace_rays(&self, cmd: *mut c_void, width: u32, height: u32, depth: u32) {
        self.with_lock(|b| {
            if let Some(idx) = b.find_cb(cmd as usize) {
                let cb = &mut b.cbs[idx];
                if cb.count < CUDA_MAX_CMDS {
                    cb.cmds[cb.count] = CudaCmdRec::TraceRays {
                        width,
                        height,
                        depth,
                    };
                    cb.count += 1;
                }
            }
        });
    }

    pub fn on_cmd_copy_buffer(
        &self,
        cmd: *mut c_void,
        src_buf: u64,
        dst_buf: u64,
        region_count: u32,
        regions: *const VkBufferCopy,
    ) {
        if regions.is_null() || region_count == 0 {
            return;
        }
        let slice = unsafe { core::slice::from_raw_parts(regions, region_count as usize) };
        self.with_lock(|b| {
            if let Some(idx) = b.find_cb(cmd as usize) {
                let cb = &mut b.cbs[idx];
                for r in slice {
                    if cb.count >= CUDA_MAX_CMDS {
                        break;
                    }
                    cb.cmds[cb.count] = CudaCmdRec::Copy {
                        src_buf,
                        dst_buf,
                        src_off: r.src_offset,
                        dst_off: r.dst_offset,
                        size: r.size,
                    };
                    cb.count += 1;
                }
            }
        });
    }

    fn ensure_rt_kernel(&self, vt: &GclCudaVtable) -> CuFunction {
        let existing = self.with_lock(|b| b.rt_cu_func);
        if !existing.is_null() {
            return existing;
        }
        let (Some(f_load), Some(f_get_func)) = (vt.f_mod_load_data, vt.f_mod_get_func) else {
            return ptr::null_mut();
        };
        let mut cu_mod: CuModule = ptr::null_mut();
        let mut cu_func: CuFunction = ptr::null_mut();
        if unsafe { f_load(&mut cu_mod, RT_BVH2_PTX.as_ptr() as *const c_void) } != 0
            || cu_mod.is_null()
        {
            return ptr::null_mut();
        }
        if unsafe { f_get_func(&mut cu_func, cu_mod, RT_BVH2_PTX_ENTRY.as_ptr()) } != 0
            || cu_func.is_null()
        {
            if let Some(f_unload) = vt.f_mod_unload {
                unsafe {
                    f_unload(cu_mod);
                }
            }
            return ptr::null_mut();
        }
        let old_mod = self.with_lock(|b| {
            if b.rt_cu_func.is_null() {
                b.rt_cu_mod = cu_mod;
                b.rt_cu_func = cu_func;
                ptr::null_mut()
            } else {
                cu_mod
            }
        });
        if !old_mod.is_null() {
            if let Some(f_unload) = vt.f_mod_unload {
                unsafe {
                    f_unload(old_mod);
                }
            }
        }
        self.with_lock(|b| b.rt_cu_func)
    }

    fn ensure_rt_ray_query_kernel(&self, vt: &GclCudaVtable) -> CuFunction {
        let existing = self.with_lock(|b| b.rt_rq_func);
        if !existing.is_null() {
            return existing;
        }
        let trace_func = self.ensure_rt_kernel(vt);
        if trace_func.is_null() {
            return ptr::null_mut();
        }
        let cu_mod = self.with_lock(|b| b.rt_cu_mod);
        if cu_mod.is_null() {
            return ptr::null_mut();
        }
        let Some(f_get_func) = vt.f_mod_get_func else {
            return ptr::null_mut();
        };
        let mut rq_func: CuFunction = ptr::null_mut();
        if unsafe { f_get_func(&mut rq_func, cu_mod, RT_RAY_QUERY_PTX_ENTRY.as_ptr()) } != 0
            || rq_func.is_null()
        {
            return ptr::null_mut();
        }
        self.with_lock(|b| {
            if b.rt_rq_func.is_null() {
                b.rt_rq_func = rq_func;
            }
            b.rt_rq_func
        })
    }

    /// Executes an inline `VK_KHR_ray_query` batch on GPU PTX (`gcl_rt_ray_query_batch`),
    /// falling back automatically to CPU ordered short-stack SAH-BVH2 traversal when CUDA is inactive.
    pub fn ray_query_batch(
        &self,
        as_handle: u64,
        rays: &[GclRayQueryInput],
        out_hits: &mut [GclRayHit],
    ) -> bool {
        let ray_count = rays.len();
        if ray_count == 0 || out_hits.len() < ray_count || as_handle == 0 {
            return false;
        }
        let vt_opt = self.with_lock(|b| if b.active { Some(b.vt) } else { None });
        if let Some(vt) = vt_opt {
            if vt.ensure_ctx() {
                if let (
                    Some(f_alloc),
                    Some(f_free),
                    Some(f_htod),
                    Some(f_dtoh),
                    Some(f_launch),
                ) = (
                    vt.f_mem_alloc,
                    vt.f_mem_free,
                    vt.f_memcpy_htod,
                    vt.f_memcpy_dtoh,
                    vt.f_launch_kernel,
                ) {
                    let rq_func = self.ensure_rt_ray_query_kernel(&vt);
                    if !rq_func.is_null() {
                        let mut nodes_copy = [BvhNode::empty(); MAX_BVH_NODES];
                        let mut tris_copy = [Triangle::zeroed(); MAX_BVH_TRIANGLES];
                        let snap = GLOBAL_RT.with_lock(|rt| {
                            rt.snapshot_bvh_for_gpu(as_handle, &mut nodes_copy, &mut tris_copy)
                        });
                        if let Some((ncnt, tcnt)) = snap {
                            let nodes_bytes =
                                ncnt.saturating_mul(core::mem::size_of::<BvhNode>());
                            let tris_bytes =
                                tcnt.saturating_mul(core::mem::size_of::<Triangle>());
                            let rays_bytes =
                                ray_count.saturating_mul(core::mem::size_of::<GclRayQueryInput>());
                            let hits_bytes =
                                ray_count.saturating_mul(core::mem::size_of::<GclRayHit>());
                            let mut d_nodes: CuDevicePtr = 0;
                            let mut d_tris: CuDevicePtr = 0;
                            let mut d_rays: CuDevicePtr = 0;
                            let mut d_hits: CuDevicePtr = 0;
                            let alloc_ok = unsafe { f_alloc(&mut d_nodes, nodes_bytes) } == 0
                                && d_nodes != 0
                                && unsafe { f_alloc(&mut d_tris, tris_bytes) } == 0
                                && d_tris != 0
                                && unsafe { f_alloc(&mut d_rays, rays_bytes) } == 0
                                && d_rays != 0
                                && unsafe { f_alloc(&mut d_hits, hits_bytes) } == 0
                                && d_hits != 0;
                            let mut did_gpu = false;
                            if alloc_ok {
                                let htod_ok = unsafe {
                                    f_htod(
                                        d_nodes,
                                        nodes_copy.as_ptr() as *const c_void,
                                        nodes_bytes,
                                    )
                                } == 0
                                    && unsafe {
                                        f_htod(
                                            d_tris,
                                            tris_copy.as_ptr() as *const c_void,
                                            tris_bytes,
                                        )
                                    } == 0
                                    && unsafe {
                                        f_htod(d_rays, rays.as_ptr() as *const c_void, rays_bytes)
                                    } == 0;
                                if htod_ok {
                                    let mut p_rcnt = ray_count as u32;
                                    let mut p_ncnt = ncnt as u32;
                                    let mut kparams: [*mut c_void; 6] = [
                                        (&mut d_nodes as *mut u64) as *mut c_void,
                                        (&mut d_tris as *mut u64) as *mut c_void,
                                        (&mut d_rays as *mut u64) as *mut c_void,
                                        (&mut d_hits as *mut u64) as *mut c_void,
                                        (&mut p_rcnt as *mut u32) as *mut c_void,
                                        (&mut p_ncnt as *mut u32) as *mut c_void,
                                    ];
                                    let bx = 128u32;
                                    let gx = ((ray_count as u32) + bx - 1) / bx;
                                    if unsafe {
                                        f_launch(
                                            rq_func,
                                            gx,
                                            1,
                                            1,
                                            bx,
                                            1,
                                            1,
                                            0,
                                            ptr::null_mut(),
                                            kparams.as_mut_ptr(),
                                            ptr::null_mut(),
                                        )
                                    } == 0
                                        && unsafe {
                                            f_dtoh(
                                                out_hits.as_mut_ptr() as *mut c_void,
                                                d_hits,
                                                hits_bytes,
                                            )
                                        } == 0
                                    {
                                        if let Some(f_sync) = vt.f_ctx_sync {
                                            let _ = unsafe { f_sync() };
                                        }
                                        self.with_lock(|b| {
                                            b.dispatch_count = b.dispatch_count.wrapping_add(1);
                                            b.rt_stats.gpu_rt_dispatches =
                                                b.rt_stats.gpu_rt_dispatches.wrapping_add(1);
                                            b.rt_stats.rays_traced = b
                                                .rt_stats
                                                .rays_traced
                                                .wrapping_add(ray_count as u32);
                                            b.rt_stats.last_width = ray_count as u32;
                                            b.rt_stats.last_height = 1;
                                            b.rt_stats.last_backend = 1;
                                        });
                                        did_gpu = true;
                                    }
                                }
                            }
                            if d_hits != 0 {
                                unsafe { f_free(d_hits) };
                            }
                            if d_rays != 0 {
                                unsafe { f_free(d_rays) };
                            }
                            if d_tris != 0 {
                                unsafe { f_free(d_tris) };
                            }
                            if d_nodes != 0 {
                                unsafe { f_free(d_nodes) };
                            }
                            if did_gpu {
                                return true;
                            }
                        }
                    }
                }
            }
        }

        // Automatic CPU fallback when CUDA is inactive or launch failed
        let ok = GLOBAL_RT
            .with_lock(|rt| rt.trace_ray_batch_cpu(as_handle, rays, out_hits).is_ok());
        if ok {
            self.with_lock(|b| {
                b.rt_stats.cpu_rt_fallbacks = b.rt_stats.cpu_rt_fallbacks.wrapping_add(1);
                b.rt_stats.rays_traced =
                    b.rt_stats.rays_traced.wrapping_add(ray_count as u32);
                b.rt_stats.last_width = ray_count as u32;
                b.rt_stats.last_height = 1;
                b.rt_stats.last_backend = 2;
            });
        }
        ok
    }

    pub fn execute_cb_with<FDesc, FHost>(
        &self,
        cmd: *mut c_void,
        mut get_desc_buf: FDesc,
        mut get_host_ptr: FHost,
    ) where
        FDesc: FnMut(*const c_void, u64, u32) -> Option<(u64, u64, u64)>,
        FHost: FnMut(*const c_void, u64) -> Option<(*mut u8, usize)>,
    {
        let mut cmds = [CudaCmdRec::None; CUDA_MAX_CMDS];
        let mut cb_pc_data = [0u8; CUDA_MAX_PUSH_CONSTANTS];
        let (dev_key, count, vt_opt, has_trace_rays) = self.with_lock(|b| {
            if let Some(idx) = b.find_cb(cmd as usize) {
                let cb = &b.cbs[idx];
                if cb.count > 0 {
                    let n = cb.count.min(CUDA_MAX_CMDS);
                    let mut has_rt = false;
                    let mut i = 0usize;
                    while i < n {
                        if matches!(cb.cmds[i], CudaCmdRec::TraceRays { .. }) {
                            has_rt = true;
                            break;
                        }
                        i += 1;
                    }
                    if !b.active && !has_rt {
                        return (0usize, 0usize, None, false);
                    }
                    cmds[..n].copy_from_slice(&cb.cmds[..n]);
                    cb_pc_data = cb.push_const_data;
                    let vt = if b.active { Some(b.vt) } else { None };
                    return (cb.device, n, vt, has_rt);
                }
            }
            (0usize, 0usize, None, false)
        });

        if dev_key == 0 || count == 0 {
            return;
        }
        let vt_live = match vt_opt {
            Some(vt) if vt.ensure_ctx() => Some(vt),
            _ => None,
        };
        if vt_live.is_none() && !has_trace_rays {
            return;
        }
        let dev_ptr = dev_key as *const c_void;

        let mut bound_pipe: u64 = 0;
        let mut bound_sets = [0u64; CUDA_MAX_SETS];
        let mut bound_rt_sets = [0u64; CUDA_MAX_SETS];
        let mut push_const_buf = [0u8; CUDA_MAX_PUSH_CONSTANTS];
        let mut push_const_len: u32 = 0;
        let mut saw_gpu_copy = false;

        for rec in &cmds[..count] {
            match *rec {
                CudaCmdRec::None => {}
                CudaCmdRec::BindPipeline {
                    bind_point,
                    pipeline,
                } => {
                    if bind_point == 1 {
                        bound_pipe = pipeline;
                    }
                }
                CudaCmdRec::BindDescSets {
                    bind_point,
                    first_set,
                    set_count,
                    sets,
                } => {
                    if bind_point == 1 {
                        for s in 0..(set_count as usize).min(CUDA_MAX_SETS) {
                            let idx = (first_set as usize) + s;
                            if idx < CUDA_MAX_SETS {
                                bound_sets[idx] = sets[s];
                            }
                        }
                    } else if bind_point == VK_PIPELINE_BIND_POINT_RAY_TRACING_KHR {
                        for s in 0..(set_count as usize).min(CUDA_MAX_SETS) {
                            let idx = (first_set as usize) + s;
                            if idx < CUDA_MAX_SETS {
                                bound_rt_sets[idx] = sets[s];
                            }
                        }
                    }
                }
                CudaCmdRec::PushConstants { offset, size } => {
                    let off = offset as usize;
                    let sz = size as usize;
                    if off <= CUDA_MAX_PUSH_CONSTANTS && sz <= CUDA_MAX_PUSH_CONSTANTS - off {
                        push_const_buf[off..off + sz]
                            .copy_from_slice(&cb_pc_data[off..off + sz]);
                        let end = offset + size;
                        if end > push_const_len {
                            push_const_len = end;
                        }
                    }
                }
                CudaCmdRec::Dispatch { gx, gy, gz } => {
                    let Some(vt) = vt_live else {
                        continue;
                    };
                    let Some(f_launch) = vt.f_launch_kernel else {
                        continue;
                    };
                    if bound_pipe == 0 {
                        continue;
                    }

                    let (mut cu_func, mut meta, shader_mod) = self.with_lock(|b| {
                        if let Some(idx) = b.find_pipe(dev_key, bound_pipe) {
                            let pe = &b.pipes[idx];
                            (pe.cu_func, pe.meta, pe.shader_module)
                        } else {
                            (ptr::null_mut(), GclPtxMeta::empty(), 0u64)
                        }
                    });

                    if cu_func.is_null() && shader_mod != 0 {
                        if let Some((new_meta, cm, cf)) =
                            self.translate_and_load_shader(dev_key, shader_mod)
                        {
                            if !cf.is_null() {
                                self.with_lock(|b| {
                                    if let Some(idx) = b.find_pipe(dev_key, bound_pipe) {
                                        b.pipes[idx].cu_mod = cm;
                                        b.pipes[idx].cu_func = cf;
                                        b.pipes[idx].meta = new_meta;
                                    }
                                });
                                cu_func = cf;
                                meta = new_meta;
                            }
                        }
                    }

                    if cu_func.is_null() {
                        continue;
                    }

                    let mut arg_ptrs = [0u64; 16];
                    let mut kernel_params = [ptr::null_mut::<c_void>(); 18];
                    let mut min_elems = u64::MAX;
                    let mut all_bound = true;
                    let bcnt = (meta.binding_count as usize).min(16);

                    for b_idx in 0..bcnt {
                        let set_idx = meta.bindings[b_idx].descriptor_set as usize;
                        let bind_idx = meta.bindings[b_idx].binding;
                        if set_idx >= CUDA_MAX_SETS || bound_sets[set_idx] == 0 {
                            all_bound = false;
                            break;
                        }
                        let Some((buf, buf_off, buf_range)) =
                            get_desc_buf(dev_ptr, bound_sets[set_idx], bind_idx)
                        else {
                            all_bound = false;
                            break;
                        };
                        if buf == 0 {
                            all_bound = false;
                            break;
                        }
                        let (dptr, mem_off, msize) = self.with_lock(|b| {
                            if let Some(bi) = b.find_buf(dev_key, buf) {
                                let be = b.bufs[bi];
                                if let Some(mi) = b.find_mem(dev_key, be.memory) {
                                    let me = b.mems[mi];
                                    return (me.dptr, be.mem_offset, me.size);
                                }
                            }
                            (0u64, 0u64, 0u64)
                        });
                        if dptr == 0 {
                            all_bound = false;
                            break;
                        }
                        let total_off = mem_off.saturating_add(buf_off);
                        if total_off > msize {
                            all_bound = false;
                            break;
                        }
                        let avail = msize - total_off;
                        let eff_bytes = if buf_range == u64::MAX || buf_range > avail {
                            avail
                        } else {
                            buf_range
                        };
                        let elems = eff_bytes / 4;
                        if elems < min_elems {
                            min_elems = elems;
                        }
                        arg_ptrs[b_idx] = dptr + total_off;
                        kernel_params[b_idx] = (&mut arg_ptrs[b_idx] as *mut u64) as *mut c_void;
                    }

                    if !all_bound {
                        continue;
                    }

                    let lx = if meta.local_size[0] != 0 {
                        meta.local_size[0]
                    } else {
                        1
                    };
                    let ly = if meta.local_size[1] != 0 {
                        meta.local_size[1]
                    } else {
                        1
                    };
                    let lz = if meta.local_size[2] != 0 {
                        meta.local_size[2]
                    } else {
                        1
                    };
                    let mut elem_count: u32 = if min_elems < u64::MAX {
                        min_elems as u32
                    } else {
                        gx.wrapping_mul(lx)
                    };
                    kernel_params[bcnt] = (&mut elem_count as *mut u32) as *mut c_void;

                    let mut pc_arg: CuDevicePtr;
                    if meta.has_push_constants != 0 {
                        let mut pc_dptr = self.with_lock(|b| b.pc_dptr);
                        if pc_dptr == 0 {
                            if let Some(f_alloc) = vt.f_mem_alloc {
                                let mut tmp_pc: CuDevicePtr = 0;
                                if unsafe { f_alloc(&mut tmp_pc, CUDA_MAX_PUSH_CONSTANTS) } == 0
                                    && tmp_pc != 0
                                {
                                    pc_dptr = tmp_pc;
                                    self.with_lock(|b| b.pc_dptr = tmp_pc);
                                }
                            }
                        }
                        if pc_dptr == 0 {
                            continue;
                        }
                        let mut upload_sz = if meta.push_constant_size != 0 {
                            meta.push_constant_size as usize
                        } else {
                            push_const_len as usize
                        };
                        if upload_sz == 0 {
                            upload_sz = 16;
                        }
                        if upload_sz > CUDA_MAX_PUSH_CONSTANTS {
                            upload_sz = CUDA_MAX_PUSH_CONSTANTS;
                        }
                        let Some(f_htod) = vt.f_memcpy_htod else {
                            continue;
                        };
                        if unsafe {
                            f_htod(pc_dptr, push_const_buf.as_ptr() as *const c_void, upload_sz)
                        } != 0
                        {
                            continue;
                        }
                        pc_arg = pc_dptr;
                        kernel_params[bcnt + 1] = (&mut pc_arg as *mut u64) as *mut c_void;
                    }

                    if unsafe {
                        f_launch(
                            cu_func,
                            gx,
                            gy,
                            gz,
                            lx,
                            ly,
                            lz,
                            0,
                            ptr::null_mut(),
                            kernel_params.as_mut_ptr(),
                            ptr::null_mut(),
                        )
                    } == 0
                    {
                        self.with_lock(|b| {
                            b.dispatch_count = b.dispatch_count.wrapping_add(1);
                        });
                        saw_gpu_copy = true;
                    }
                }
                CudaCmdRec::TraceRays {
                    width,
                    height,
                    depth,
                } => {
                    if width == 0 || height == 0 || depth == 0 {
                        continue;
                    }
                    let rt_set = if bound_rt_sets[0] != 0 {
                        bound_rt_sets[0]
                    } else {
                        bound_sets[0]
                    };
                    let as_handle_opt = GLOBAL_RT.with_lock(|rt| {
                        let bound = if rt_set != 0 {
                            rt.lookup_descriptor_as(dev_key, rt_set)
                        } else {
                            None
                        };
                        bound.or_else(|| rt.latest_built_as())
                    });
                    let Some(as_handle) = as_handle_opt else {
                        continue;
                    };

                    // Locate output RGBA8 storage buffer in bound descriptor set (binding 1, then 0, then 2..8).
                    let mut out_desc: Option<(u64, u64, u64)> = None;
                    if rt_set != 0 {
                        for b_idx in [1u32, 0, 2, 3, 4, 5, 6, 7] {
                            if let Some(d) = get_desc_buf(dev_ptr, rt_set, b_idx) {
                                if d.0 != 0 {
                                    out_desc = Some(d);
                                    break;
                                }
                            }
                        }
                    }
                    let Some((out_buf, out_buf_off, _out_buf_range)) = out_desc else {
                        continue;
                    };

                    let (out_mem, out_mem_off, out_dptr, out_msize) = self.with_lock(|b| {
                        if let Some(bi) = b.find_buf(dev_key, out_buf) {
                            let be = b.bufs[bi];
                            let (dp, ms) = b
                                .find_mem(dev_key, be.memory)
                                .map(|mi| (b.mems[mi].dptr, b.mems[mi].size))
                                .unwrap_or((0, 0));
                            (be.memory, be.mem_offset, dp, ms)
                        } else {
                            (0, 0, 0, 0)
                        }
                    });
                    if out_mem == 0 {
                        continue;
                    }
                    let total_off = out_mem_off.saturating_add(out_buf_off);
                    let total_pixels = (width as u64).saturating_mul(height as u64);
                    let req_bytes = total_pixels.saturating_mul(4);
                    if req_bytes == 0 {
                        continue;
                    }

                    let mut did_gpu = false;
                    if let Some(vt) = vt_live {
                        if let (
                            Some(f_alloc),
                            Some(f_free),
                            Some(f_htod),
                            Some(f_dtoh),
                            Some(f_launch),
                        ) = (
                            vt.f_mem_alloc,
                            vt.f_mem_free,
                            vt.f_memcpy_htod,
                            vt.f_memcpy_dtoh,
                            vt.f_launch_kernel,
                        ) {
                            let rt_func = self.ensure_rt_kernel(&vt);
                            if !rt_func.is_null() {
                                let mut nodes_copy = [BvhNode::empty(); MAX_BVH_NODES];
                                let mut tris_copy = [Triangle::zeroed(); MAX_BVH_TRIANGLES];
                                let snap = GLOBAL_RT.with_lock(|rt| {
                                    rt.snapshot_bvh_for_gpu(
                                        as_handle,
                                        &mut nodes_copy,
                                        &mut tris_copy,
                                    )
                                });
                                if let Some((ncnt, tcnt)) = snap {
                                    let nodes_bytes =
                                        ncnt.saturating_mul(core::mem::size_of::<BvhNode>());
                                    let tris_bytes =
                                        tcnt.saturating_mul(core::mem::size_of::<Triangle>());
                                    let mut d_nodes: CuDevicePtr = 0;
                                    let mut d_tris: CuDevicePtr = 0;
                                    let mut d_out_tmp: CuDevicePtr = 0;
                                    let use_direct_vram = out_dptr != 0
                                        && total_off.saturating_add(req_bytes) <= out_msize;

                                    let alloc_ok = unsafe { f_alloc(&mut d_nodes, nodes_bytes) }
                                        == 0
                                        && d_nodes != 0
                                        && unsafe { f_alloc(&mut d_tris, tris_bytes) } == 0
                                        && d_tris != 0
                                        && (use_direct_vram
                                            || (unsafe {
                                                f_alloc(&mut d_out_tmp, req_bytes as usize)
                                            } == 0
                                                && d_out_tmp != 0));

                                    if alloc_ok {
                                        let mut target_out_dptr = if use_direct_vram {
                                            out_dptr + total_off
                                        } else {
                                            d_out_tmp
                                        };
                                        let htod_ok = unsafe {
                                            f_htod(
                                                d_nodes,
                                                nodes_copy.as_ptr() as *const c_void,
                                                nodes_bytes,
                                            )
                                        } == 0
                                            && unsafe {
                                                f_htod(
                                                    d_tris,
                                                    tris_copy.as_ptr() as *const c_void,
                                                    tris_bytes,
                                                )
                                            } == 0;
                                        if htod_ok {
                                            let mut p_w = width;
                                            let mut p_h = height;
                                            let mut p_ncnt = ncnt as u32;
                                            let mut kparams: [*mut c_void; 6] = [
                                                (&mut d_nodes as *mut u64) as *mut c_void,
                                                (&mut d_tris as *mut u64) as *mut c_void,
                                                (&mut target_out_dptr as *mut u64) as *mut c_void,
                                                (&mut p_w as *mut u32) as *mut c_void,
                                                (&mut p_h as *mut u32) as *mut c_void,
                                                (&mut p_ncnt as *mut u32) as *mut c_void,
                                            ];
                                            let bx = 16u32;
                                            let by = 16u32;
                                            let gx = (width + bx - 1) / bx;
                                            let gy = (height + by - 1) / by;
                                            if unsafe {
                                                f_launch(
                                                    rt_func,
                                                    gx,
                                                    gy,
                                                    1,
                                                    bx,
                                                    by,
                                                    1,
                                                    0,
                                                    ptr::null_mut(),
                                                    kparams.as_mut_ptr(),
                                                    ptr::null_mut(),
                                                )
                                            } == 0
                                            {
                                                if !use_direct_vram {
                                                    if let Some((hptr, hcap)) =
                                                        get_host_ptr(dev_ptr, out_mem)
                                                    {
                                                        if !hptr.is_null()
                                                            && total_off.saturating_add(req_bytes)
                                                                <= (hcap as u64)
                                                        {
                                                            let _ = unsafe {
                                                                f_dtoh(
                                                                    hptr.add(total_off as usize)
                                                                        as *mut c_void,
                                                                    d_out_tmp,
                                                                    req_bytes as usize,
                                                                )
                                                            };
                                                        }
                                                    }
                                                }
                                                self.with_lock(|b| {
                                                    if use_direct_vram {
                                                        if let Some(idx) =
                                                            b.find_mem(dev_key, out_mem)
                                                        {
                                                            b.mems[idx].vram_dirty = true;
                                                        }
                                                    }
                                                    b.dispatch_count =
                                                        b.dispatch_count.wrapping_add(1);
                                                    b.rt_stats.gpu_rt_dispatches = b
                                                        .rt_stats
                                                        .gpu_rt_dispatches
                                                        .wrapping_add(1);
                                                    b.rt_stats.rays_traced = b
                                                        .rt_stats
                                                        .rays_traced
                                                        .wrapping_add(total_pixels as u32);
                                                    b.rt_stats.last_width = width;
                                                    b.rt_stats.last_height = height;
                                                    b.rt_stats.last_backend = 1;
                                                });
                                                saw_gpu_copy = true;
                                                did_gpu = true;
                                            }
                                        }
                                    }
                                    if d_out_tmp != 0 {
                                        unsafe {
                                            f_free(d_out_tmp);
                                        }
                                    }
                                    if d_tris != 0 {
                                        unsafe {
                                            f_free(d_tris);
                                        }
                                    }
                                    if d_nodes != 0 {
                                        unsafe {
                                            f_free(d_nodes);
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Automatic CPU SAH-BVH2 fallback when CUDA is unavailable or GPU launch failed
                    if !did_gpu {
                        if let Some((hptr, hcap)) = get_host_ptr(dev_ptr, out_mem) {
                            if !hptr.is_null()
                                && total_off.saturating_add(req_bytes) <= (hcap as u64)
                            {
                                let dst_byte_ptr = unsafe { hptr.add(total_off as usize) };
                                if (dst_byte_ptr as usize) % core::mem::align_of::<u32>() == 0 {
                                    let out_slice = unsafe {
                                        core::slice::from_raw_parts_mut(
                                            dst_byte_ptr as *mut u32,
                                            total_pixels as usize,
                                        )
                                    };
                                    let ok = GLOBAL_RT.with_lock(|rt| {
                                        rt.trace_image_cpu(as_handle, width, height, out_slice)
                                    });
                                    if ok {
                                        self.with_lock(|b| {
                                            b.rt_stats.cpu_rt_fallbacks =
                                                b.rt_stats.cpu_rt_fallbacks.wrapping_add(1);
                                            b.rt_stats.rays_traced = b
                                                .rt_stats
                                                .rays_traced
                                                .wrapping_add(total_pixels as u32);
                                            b.rt_stats.last_width = width;
                                            b.rt_stats.last_height = height;
                                            b.rt_stats.last_backend = 2;
                                        });
                                        saw_gpu_copy = true;
                                    }
                                }
                            }
                        }
                    }
                }
                CudaCmdRec::Copy {
                    src_buf,
                    dst_buf,
                    src_off: copy_src_off,
                    dst_off: copy_dst_off,
                    size: sz,
                } => {
                    if sz == 0 {
                        continue;
                    }
                    let (
                        src_mem,
                        dst_mem,
                        src_base,
                        dst_base,
                        src_dptr,
                        dst_dptr,
                        src_msize,
                        dst_msize,
                    ) = self.with_lock(|b| {
                        let (Some(sbi), Some(dbi)) =
                            (b.find_buf(dev_key, src_buf), b.find_buf(dev_key, dst_buf))
                        else {
                            return (0, 0, 0, 0, 0, 0, 0, 0);
                        };
                        let sb = b.bufs[sbi];
                        let db = b.bufs[dbi];
                        let (sd, ss) = b
                            .find_mem(dev_key, sb.memory)
                            .map(|i| (b.mems[i].dptr, b.mems[i].size))
                            .unwrap_or((0, 0));
                        let (dd, ds) = b
                            .find_mem(dev_key, db.memory)
                            .map(|i| (b.mems[i].dptr, b.mems[i].size))
                            .unwrap_or((0, 0));
                        (
                            sb.memory,
                            db.memory,
                            sb.mem_offset,
                            db.mem_offset,
                            sd,
                            dd,
                            ss,
                            ds,
                        )
                    });

                    if src_mem == 0 || dst_mem == 0 {
                        continue;
                    }
                    let src_off = src_base.saturating_add(copy_src_off);
                    let dst_off = dst_base.saturating_add(copy_dst_off);

                    if src_dptr != 0 && dst_dptr != 0 {
                        if let Some(vt) = vt_live {
                            if src_off.saturating_add(sz) <= src_msize
                                && dst_off.saturating_add(sz) <= dst_msize
                            {
                                if let Some(f_dtod) = vt.f_memcpy_dtod {
                                    if unsafe {
                                        f_dtod(dst_dptr + dst_off, src_dptr + src_off, sz as usize)
                                    } == 0
                                    {
                                        self.with_lock(|b| {
                                            if let Some(idx) = b.find_mem(dev_key, dst_mem) {
                                                b.mems[idx].vram_dirty = true;
                                            }
                                            b.dtod_count = b.dtod_count.wrapping_add(1);
                                        });
                                        saw_gpu_copy = true;
                                    }
                                }
                            }
                        }
                    } else if src_dptr == 0 && dst_dptr != 0 {
                        if let Some(vt) = vt_live {
                            if dst_off.saturating_add(sz) <= dst_msize {
                                if let Some((src_hptr, src_hcap)) = get_host_ptr(dev_ptr, src_mem) {
                                    if !src_hptr.is_null()
                                        && src_off.saturating_add(sz) <= (src_hcap as u64)
                                    {
                                        if let Some(f_htod) = vt.f_memcpy_htod {
                                            if unsafe {
                                                f_htod(
                                                    dst_dptr + dst_off,
                                                    src_hptr.add(src_off as usize) as *const c_void,
                                                    sz as usize,
                                                )
                                            } == 0
                                            {
                                                self.with_lock(|b| {
                                                    if let Some(idx) = b.find_mem(dev_key, dst_mem)
                                                    {
                                                        b.mems[idx].vram_dirty = true;
                                                    }
                                                    b.htod_count = b.htod_count.wrapping_add(1);
                                                });
                                                saw_gpu_copy = true;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    } else if src_dptr != 0 && dst_dptr == 0 {
                        if let Some(vt) = vt_live {
                            if src_off.saturating_add(sz) <= src_msize {
                                if let Some((dst_hptr, dst_hcap)) = get_host_ptr(dev_ptr, dst_mem) {
                                    if !dst_hptr.is_null()
                                        && dst_off.saturating_add(sz) <= (dst_hcap as u64)
                                    {
                                        // Clear host destination first so result comes strictly from GPU VRAM.
                                        unsafe {
                                            ptr::write_bytes(
                                                dst_hptr.add(dst_off as usize),
                                                0,
                                                sz as usize,
                                            );
                                        }
                                        if let Some(f_dtoh) = vt.f_memcpy_dtoh {
                                            if unsafe {
                                                f_dtoh(
                                                    dst_hptr.add(dst_off as usize) as *mut c_void,
                                                    src_dptr + src_off,
                                                    sz as usize,
                                                )
                                            } == 0
                                            {
                                                self.with_lock(|b| {
                                                    b.dtoh_count = b.dtoh_count.wrapping_add(1);
                                                });
                                                saw_gpu_copy = true;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    } else if saw_gpu_copy {
                        if let (Some((src_hptr, src_hcap)), Some((dst_hptr, dst_hcap))) =
                            (get_host_ptr(dev_ptr, src_mem), get_host_ptr(dev_ptr, dst_mem))
                        {
                            if !src_hptr.is_null()
                                && !dst_hptr.is_null()
                                && src_off.saturating_add(sz) <= (src_hcap as u64)
                                && dst_off.saturating_add(sz) <= (dst_hcap as u64)
                            {
                                unsafe {
                                    ptr::copy(
                                        src_hptr.add(src_off as usize),
                                        dst_hptr.add(dst_off as usize),
                                        sz as usize,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn execute_cmd_buffers(&self, cmd_count: u32, cmd_buffers: *const *mut c_void) {
        if cmd_buffers.is_null() || cmd_count == 0 {
            return;
        }
        let slice = unsafe { core::slice::from_raw_parts(cmd_buffers, cmd_count as usize) };
        for &cmd in slice {
            self.execute_cb_with(
                cmd,
                |dev, set, binding| {
                    let mut buf = 0u64;
                    let mut off = 0u64;
                    let mut range = 0u64;
                    let rc = GLOBAL_VK.with_lock(|st| {
                        st.get_descriptor_set_buffer(
                            dev, set, binding, &mut buf, &mut off, &mut range,
                        )
                    });
                    if rc == VK_SUCCESS && buf != 0 {
                        Some((buf, off, range))
                    } else {
                        None
                    }
                },
                |dev, mem| {
                    let mut hptr: *mut u8 = ptr::null_mut();
                    let mut hcap: usize = 0;
                    let rc = GLOBAL_VK.with_lock(|st| {
                        st.get_memory_host_ptr(dev, mem, &mut hptr, &mut hcap)
                    });
                    if rc == VK_SUCCESS && !hptr.is_null() && hcap > 0 {
                        Some((hptr, hcap))
                    } else {
                        None
                    }
                },
            );
        }
    }

    pub fn mark_memory_host_newer(&self, device: *const c_void, memory: u64) {
        self.with_lock(|b| {
            if let Some(idx) = b.find_mem(device as usize, memory) {
                b.mems[idx].vram_dirty = false;
            }
        });
    }

    pub fn read_memory_if_vram_dirty(
        &self,
        device: *const c_void,
        memory: u64,
        offset: u64,
        dst_ptr: *mut u8,
        dst_len: usize,
    ) -> bool {
        if dst_ptr.is_null() || dst_len == 0 || memory == 0 {
            return false;
        }
        let (dptr, msize, dirty, vt_opt) = self.with_lock(|b| {
            let mut dptr = 0u64;
            let mut msize = 0u64;
            let mut dirty = false;
            if let Some(idx) = b.find_mem(device as usize, memory) {
                dptr = b.mems[idx].dptr;
                msize = b.mems[idx].size;
                dirty = b.mems[idx].vram_dirty;
            }
            (dptr, msize, dirty, if b.active { Some(b.vt) } else { None })
        });
        if !dirty || dptr == 0 || offset.saturating_add(dst_len as u64) > msize {
            return false;
        }
        let Some(vt) = vt_opt else {
            return false;
        };
        if !vt.ensure_ctx() {
            return false;
        }
        if let Some(f_sync) = vt.f_ctx_sync {
            if unsafe { f_sync() } == 0 {
                self.with_lock(|b| {
                    b.sync_count = b.sync_count.wrapping_add(1);
                });
            }
        }
        let Some(f_dtoh) = vt.f_memcpy_dtoh else {
            return false;
        };
        if unsafe { f_dtoh(dst_ptr as *mut c_void, dptr + offset, dst_len) } == 0 {
            self.with_lock(|b| {
                b.dtoh_count = b.dtoh_count.wrapping_add(1);
            });
            true
        } else {
            false
        }
    }

    pub fn on_wait_idle(&self) {
        let vt_opt = self.with_lock(|b| if b.active { Some(b.vt) } else { None });
        if let Some(vt) = vt_opt {
            if vt.ensure_ctx() {
                if let Some(f_sync) = vt.f_ctx_sync {
                    if unsafe { f_sync() } == 0 {
                        self.with_lock(|b| {
                            b.sync_count = b.sync_count.wrapping_add(1);
                        });
                    }
                }
            }
        }
    }
}

pub static GLOBAL_CUDA: GlobalCudaState = GlobalCudaState::new();
