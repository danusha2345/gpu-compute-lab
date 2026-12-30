//! Direct Windows OpenGL 4.5 ICD, WGL, and Core/Compatibility entrypoints
//! exported from `#![no_std]` `gcl_gl_rs.lib`.
//!
//! Migrated from `win/gcl_gl/gcl_gl_icd.c` in Wave 50 so `gcl_gl_icd.c` shrinks
//! toward a thin CUDA/VRAM backing shim.

use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, Ordering};

use crate::dispatch::{GlProcId, lookup_proc_id};
use crate::ffi::{
    gcl_gl_attach_shader, gcl_gl_bind_buffer, gcl_gl_bind_buffer_base, gcl_gl_bind_framebuffer,
    gcl_gl_bind_vertex_array, gcl_gl_check_framebuffer_status, gcl_gl_clear_color,
    gcl_gl_clear_depth, gcl_gl_compile_shader, gcl_gl_copy_context, gcl_gl_create_buffers,
    gcl_gl_create_memory_objects_ext, gcl_gl_create_program, gcl_gl_create_shader,
    gcl_gl_delete_framebuffers, gcl_gl_delete_memory_objects_ext, gcl_gl_delete_shader,
    gcl_gl_delete_vertex_arrays, gcl_gl_describe_pixel_format, gcl_gl_detach_shader,
    gcl_gl_disable, gcl_gl_enable, gcl_gl_framebuffer_attach, gcl_gl_gen_buffers,
    gcl_gl_gen_framebuffers, gcl_gl_gen_vertex_arrays, gcl_gl_get_booleanv, gcl_gl_get_error,
    gcl_gl_get_floatv, gcl_gl_get_program_info_log, gcl_gl_get_programiv,
    gcl_gl_get_shader_info_log, gcl_gl_get_shaderiv, gcl_gl_get_string, gcl_gl_get_stringi,
    gcl_gl_hint, gcl_gl_import_memory_win32_handle_ext, gcl_gl_is_buffer, gcl_gl_is_enabled,
    gcl_gl_is_framebuffer, gcl_gl_is_memory_object_ext, gcl_gl_is_program, gcl_gl_is_shader,
    gcl_gl_is_vertex_array, gcl_gl_light_model_f, gcl_gl_light_model_i, gcl_gl_line_width,
    gcl_gl_polygon_mode, gcl_gl_record_draw, gcl_gl_set_pixel_format, gcl_gl_shader_source,
    gcl_gl_share_lists, gcl_gl_swap_buffers, gcl_gl_swap_interval_ext, gcl_gl_use_program,
    gcl_gl_validate_version, gcl_gl_viewport, gcl_gl_wgl_choose_pixel_format_arb,
    gcl_gl_wgl_get_pixel_format_attrib_fv, gcl_gl_wgl_get_pixel_format_attrib_iv,
};
use crate::glsl_to_ptx::{GclGlComputeMetadata, translate_glsl_compute_to_ptx};
use crate::resolve_procs::{ResolveTarget, lookup_resolve_proc, rust_stub_ptr};
use crate::tex_store::{
    gcl_gl_active_texture_ctx, gcl_gl_bind_renderbuffer_ctx, gcl_gl_bind_texture_ctx,
    gcl_gl_bind_texture_unit_ctx, gcl_gl_bind_textures_ctx, gcl_gl_create_textures_meta,
    gcl_gl_delete_renderbuffers_meta, gcl_gl_gen_renderbuffers_meta, gcl_gl_gen_textures_meta,
    gcl_gl_get_integerv_ctx, gcl_gl_get_named_renderbuffer_parameter_iv_dsa,
    gcl_gl_get_renderbuffer_parameter_iv_ctx, gcl_gl_get_tex_level_parameter_iv_ctx,
    gcl_gl_get_tex_parameter_iv_ctx, gcl_gl_get_texture_level_parameter_iv_dsa,
    gcl_gl_is_renderbuffer_meta, gcl_gl_is_texture_meta, gcl_gl_named_renderbuffer_storage_dsa,
    gcl_gl_renderbuffer_storage_ctx, gcl_gl_tex_define_nd_ctx, gcl_gl_tex_storage_mem_2d_ext_ctx,
    gcl_gl_texture_storage_dsa,
};
use crate::types::{
    GL_COMPUTE_SHADER, GLboolean, GLenum, GLint, GLsizei, GLuint, PixelFormatDescriptor,
};

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn TlsAlloc() -> u32;
    fn TlsFree(dw_tls_index: u32) -> i32;
    fn TlsGetValue(dw_tls_index: u32) -> *mut c_void;
    fn TlsSetValue(dw_tls_index: u32, lp_tls_value: *mut c_void) -> i32;
    fn GetTickCount64() -> u64;
}

const TLS_OUT_OF_INDEXES: u32 = 0xFFFF_FFFF;

static TLS_DHGLRC_SLOT: AtomicU32 = AtomicU32::new(TLS_OUT_OF_INDEXES);

#[cfg(all(not(windows), test))]
std::thread_local! {
    static NONWIN_TLS_DHGLRC: core::cell::Cell<u64> = const { core::cell::Cell::new(0) };
}

#[cfg(all(not(windows), not(test)))]
static NONWIN_TLS_DHGLRC: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

#[cfg(windows)]
fn ensure_tls_slot() -> u32 {
    let slot = TLS_DHGLRC_SLOT.load(Ordering::Acquire);
    if slot != TLS_OUT_OF_INDEXES {
        return slot;
    }
    let allocated = unsafe { TlsAlloc() };
    if allocated == TLS_OUT_OF_INDEXES {
        return TLS_OUT_OF_INDEXES;
    }
    match TLS_DHGLRC_SLOT.compare_exchange(
        TLS_OUT_OF_INDEXES,
        allocated,
        Ordering::AcqRel,
        Ordering::Acquire,
    ) {
        Ok(_) => allocated,
        Err(existing) => {
            unsafe {
                TlsFree(allocated);
            }
            existing
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_get_tls_dhglrc() -> u64 {
    #[cfg(windows)]
    {
        let slot = TLS_DHGLRC_SLOT.load(Ordering::Acquire);
        if slot == TLS_OUT_OF_INDEXES {
            return 0;
        }
        unsafe { TlsGetValue(slot) as usize as u64 }
    }
    #[cfg(all(not(windows), test))]
    {
        NONWIN_TLS_DHGLRC.with(|c| c.get())
    }
    #[cfg(all(not(windows), not(test)))]
    {
        NONWIN_TLS_DHGLRC.load(core::sync::atomic::Ordering::Acquire)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_set_tls_dhglrc(dhglrc: u64) {
    #[cfg(windows)]
    {
        let slot = ensure_tls_slot();
        if slot != TLS_OUT_OF_INDEXES {
            unsafe {
                TlsSetValue(slot, dhglrc as usize as *mut c_void);
            }
        }
    }
    #[cfg(all(not(windows), test))]
    {
        NONWIN_TLS_DHGLRC.with(|c| c.set(dhglrc));
    }
    #[cfg(all(not(windows), not(test)))]
    {
        NONWIN_TLS_DHGLRC.store(dhglrc, core::sync::atomic::Ordering::Release);
    }
}

// ---- SpinLock helper ----

struct MiniLock<T> {
    locked: AtomicBool,
    data: UnsafeCell<T>,
}

unsafe impl<T: Send> Sync for MiniLock<T> {}

impl<T> MiniLock<T> {
    const fn new(val: T) -> Self {
        Self {
            locked: AtomicBool::new(false),
            data: UnsafeCell::new(val),
        }
    }

    fn with_lock<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        let r = f(unsafe { &mut *self.data.get() });
        self.locked.store(false, Ordering::Release);
        r
    }
}

// ---- Pixel BPP helper ----

pub const fn pixel_bpp(format: GLenum, pixel_type: GLenum) -> u32 {
    let comps = match format {
        0x1903 | 0x1902 | 0x84F9 => 1, // GL_RED | GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL
        0x8227 => 2,                   // GL_RG
        0x1907 => 3,                   // GL_RGB
        _ => 4,                        // GL_RGBA | GL_BGRA | default
    };
    let comp_bytes = match pixel_type {
        0x1401 => 1,                   // GL_UNSIGNED_BYTE
        0x1403 | 0x140B => 2,          // GL_UNSIGNED_SHORT | GL_HALF_FLOAT
        0x1405 | 0x1406 | 0x84FA => 4, // GL_UNSIGNED_INT | GL_FLOAT | GL_UNSIGNED_INT_24_8
        _ => 1,
    };
    comps * comp_bytes
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_pixel_bpp(format: GLenum, pixel_type: GLenum) -> u32 {
    pixel_bpp(format, pixel_type)
}

// ---- Compute Shader Source Store (replaces C GclGlShaderSrc / gl_shader_track_*) ----

const MAX_COMPUTE_SHADERS: usize = 16;
const MAX_COMPUTE_SRC_BYTES: usize = 16384;
const MAX_COMPUTE_PROGS: usize = 64;

#[derive(Clone, Copy)]
struct ComputeShaderSlot {
    active: bool,
    shader_id: GLuint,
    len: usize,
    src: [u8; MAX_COMPUTE_SRC_BYTES],
}

impl ComputeShaderSlot {
    const fn empty() -> Self {
        Self {
            active: false,
            shader_id: 0,
            len: 0,
            src: [0u8; MAX_COMPUTE_SRC_BYTES],
        }
    }
}

#[derive(Clone, Copy)]
struct ComputeProgLink {
    active: bool,
    prog_id: GLuint,
    compute_shader_id: GLuint,
}

impl ComputeProgLink {
    const fn empty() -> Self {
        Self {
            active: false,
            prog_id: 0,
            compute_shader_id: 0,
        }
    }
}

struct ComputeSrcStore {
    shaders: [ComputeShaderSlot; MAX_COMPUTE_SHADERS],
    progs: [ComputeProgLink; MAX_COMPUTE_PROGS],
}

impl ComputeSrcStore {
    const fn new() -> Self {
        Self {
            shaders: [ComputeShaderSlot::empty(); MAX_COMPUTE_SHADERS],
            progs: [ComputeProgLink::empty(); MAX_COMPUTE_PROGS],
        }
    }

    fn track_create(&mut self, shader_id: GLuint, shader_type: GLenum) {
        if shader_id == 0 || shader_type != GL_COMPUTE_SHADER {
            return;
        }
        let mut idx = None;
        for i in 0..MAX_COMPUTE_SHADERS {
            if self.shaders[i].active && self.shaders[i].shader_id == shader_id {
                idx = Some(i);
                break;
            }
            if idx.is_none() && !self.shaders[i].active {
                idx = Some(i);
            }
        }
        if let Some(i) = idx {
            self.shaders[i].active = true;
            self.shaders[i].shader_id = shader_id;
            self.shaders[i].len = 0;
        }
    }

    unsafe fn track_source(
        &mut self,
        shader_id: GLuint,
        count: GLsizei,
        strings: *const *const u8,
        lengths: *const GLint,
    ) {
        if shader_id == 0 || count <= 0 || strings.is_null() {
            return;
        }
        let Some(slot) = self
            .shaders
            .iter_mut()
            .find(|s| s.active && s.shader_id == shader_id)
        else {
            return;
        };
        let mut pos = 0usize;
        let mut i = 0isize;
        while i < count as isize {
            let sptr = unsafe { *strings.offset(i) };
            if !sptr.is_null() {
                let len = if !lengths.is_null() {
                    let l = unsafe { *lengths.offset(i) };
                    if l >= 0 {
                        l as usize
                    } else {
                        unsafe { cstr_len(sptr, MAX_COMPUTE_SRC_BYTES) }
                    }
                } else {
                    unsafe { cstr_len(sptr, MAX_COMPUTE_SRC_BYTES) }
                };
                let avail = MAX_COMPUTE_SRC_BYTES.saturating_sub(pos);
                let copy = len.min(avail);
                if copy > 0 {
                    unsafe {
                        core::ptr::copy_nonoverlapping(sptr, slot.src.as_mut_ptr().add(pos), copy);
                    }
                    pos += copy;
                }
            }
            i += 1;
        }
        slot.len = pos;
    }

    fn track_delete_shader(&mut self, shader_id: GLuint) {
        if shader_id == 0 {
            return;
        }
        for s in self.shaders.iter_mut() {
            if s.active && s.shader_id == shader_id {
                s.active = false;
                s.shader_id = 0;
                s.len = 0;
            }
        }
    }

    fn track_attach(&mut self, prog_id: GLuint, shader_id: GLuint) {
        if prog_id == 0 || shader_id == 0 {
            return;
        }
        let is_compute = self
            .shaders
            .iter()
            .any(|s| s.active && s.shader_id == shader_id);
        if !is_compute {
            return;
        }
        let mut idx = None;
        for i in 0..MAX_COMPUTE_PROGS {
            if self.progs[i].active && self.progs[i].prog_id == prog_id {
                idx = Some(i);
                break;
            }
            if idx.is_none() && !self.progs[i].active {
                idx = Some(i);
            }
        }
        if let Some(i) = idx {
            self.progs[i].active = true;
            self.progs[i].prog_id = prog_id;
            self.progs[i].compute_shader_id = shader_id;
        }
    }

    fn track_delete_prog(&mut self, prog_id: GLuint) {
        if prog_id == 0 {
            return;
        }
        for p in self.progs.iter_mut() {
            if p.active && p.prog_id == prog_id {
                *p = ComputeProgLink::empty();
            }
        }
    }

    fn translate_prog_ptx(
        &self,
        prog_id: GLuint,
        ptx_out: &mut [u8],
    ) -> Option<(usize, GclGlComputeMetadata)> {
        let link = self
            .progs
            .iter()
            .find(|p| p.active && p.prog_id == prog_id && p.compute_shader_id != 0)?;
        let sh = self
            .shaders
            .iter()
            .find(|s| s.active && s.shader_id == link.compute_shader_id && s.len > 0)?;
        translate_glsl_compute_to_ptx(&sh.src[..sh.len], ptx_out).ok()
    }
}

static COMPUTE_SRCS: MiniLock<ComputeSrcStore> = MiniLock::new(ComputeSrcStore::new());

unsafe fn cstr_len(ptr: *const u8, max_len: usize) -> usize {
    let mut n = 0usize;
    while n < max_len {
        if unsafe { *ptr.add(n) } == 0 {
            break;
        }
        n += 1;
    }
    n
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_translate_program_compute_to_ptx(
    prog_id: GLuint,
    ptx_out: *mut u8,
    ptx_cap: usize,
    out_len: *mut usize,
    out_meta: *mut GclGlComputeMetadata,
) -> i32 {
    if prog_id == 0 || ptx_out.is_null() || ptx_cap < 64 {
        return 0;
    }
    let out_buf = unsafe { core::slice::from_raw_parts_mut(ptx_out, ptx_cap) };
    let res = COMPUTE_SRCS.with_lock(|store| store.translate_prog_ptx(prog_id, out_buf));
    match res {
        Some((written, meta)) => {
            if !out_len.is_null() {
                unsafe {
                    *out_len = written;
                }
            }
            if !out_meta.is_null() {
                unsafe {
                    *out_meta = meta;
                }
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_compute_prog_delete(prog_id: GLuint) {
    COMPUTE_SRCS.with_lock(|store| store.track_delete_prog(prog_id));
}

// ---- WGL Extensions, Swap Interval, and Pbuffer Table ----

const WGL_ICD_EXTENSIONS_STR: &[u8] = concat!(
    "WGL_ARB_create_context ",
    "WGL_ARB_create_context_profile ",
    "WGL_ARB_extensions_string ",
    "WGL_ARB_pixel_format ",
    "WGL_ARB_pixel_format_float ",
    "WGL_ARB_multisample ",
    "WGL_ARB_pbuffer ",
    "WGL_EXT_extensions_string ",
    "WGL_EXT_swap_control ",
    "WGL_EXT_swap_control_tear\0"
)
.as_bytes();

static WGL_SWAP_INTERVAL: AtomicI32 = AtomicI32::new(1);

const MAX_WGL_PBUFFERS: usize = 64;
const WGL_PBUFFER_HANDLE_BASE: usize = 0x5042_0001;

#[derive(Clone, Copy)]
struct WglPbufferSlot {
    in_use: bool,
    hdc: usize,
    pixel_format: i32,
    width: i32,
    height: i32,
}

impl WglPbufferSlot {
    const fn empty() -> Self {
        Self {
            in_use: false,
            hdc: 0,
            pixel_format: 1,
            width: 1,
            height: 1,
        }
    }
}

static WGL_PBUFFERS: MiniLock<[WglPbufferSlot; MAX_WGL_PBUFFERS]> =
    MiniLock::new([WglPbufferSlot::empty(); MAX_WGL_PBUFFERS]);

fn pbuffer_index(handle: *mut c_void) -> Option<usize> {
    let v = handle as usize;
    if v < WGL_PBUFFER_HANDLE_BASE {
        return None;
    }
    let idx = v - WGL_PBUFFER_HANDLE_BASE;
    if idx < MAX_WGL_PBUFFERS {
        Some(idx)
    } else {
        None
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn wglChoosePixelFormatARB(
    _hdc: *mut c_void,
    pi_attrib_i_list: *const i32,
    _pf_attrib_f_list: *const f32,
    n_max_formats: u32,
    pi_formats: *mut i32,
    n_num_formats: *mut u32,
) -> i32 {
    if unsafe {
        gcl_gl_wgl_choose_pixel_format_arb(
            pi_attrib_i_list,
            n_max_formats,
            pi_formats,
            n_num_formats,
        )
    } != 0
    {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn wglGetPixelFormatAttribivARB(
    _hdc: *mut c_void,
    i_pixel_format: i32,
    _i_layer_plane: i32,
    n_attributes: u32,
    pi_attributes: *const i32,
    pi_values: *mut i32,
) -> i32 {
    if unsafe {
        gcl_gl_wgl_get_pixel_format_attrib_iv(
            i_pixel_format,
            n_attributes,
            pi_attributes,
            pi_values,
        )
    } != 0
    {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn wglGetPixelFormatAttribfvARB(
    _hdc: *mut c_void,
    i_pixel_format: i32,
    _i_layer_plane: i32,
    n_attributes: u32,
    pi_attributes: *const i32,
    pf_values: *mut f32,
) -> i32 {
    if unsafe {
        gcl_gl_wgl_get_pixel_format_attrib_fv(
            i_pixel_format,
            n_attributes,
            pi_attributes,
            pf_values,
        )
    } != 0
    {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn wglGetExtensionsStringARB(_hdc: *mut c_void) -> *const u8 {
    WGL_ICD_EXTENSIONS_STR.as_ptr()
}

#[unsafe(no_mangle)]
pub extern "system" fn wglGetExtensionsStringEXT() -> *const u8 {
    WGL_ICD_EXTENSIONS_STR.as_ptr()
}

#[unsafe(no_mangle)]
pub extern "system" fn wglSwapIntervalEXT(interval: i32) -> i32 {
    WGL_SWAP_INTERVAL.store(interval, Ordering::SeqCst);
    let _ = gcl_gl_swap_interval_ext(interval);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn wglGetSwapIntervalEXT() -> i32 {
    WGL_SWAP_INTERVAL.load(Ordering::SeqCst)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn wglCreatePbufferARB(
    hdc: *mut c_void,
    i_pixel_format: i32,
    i_width: i32,
    i_height: i32,
    _pi_attrib_list: *const i32,
) -> *mut c_void {
    WGL_PBUFFERS.with_lock(|slots| {
        for (i, slot) in slots.iter_mut().enumerate() {
            if !slot.in_use {
                let handle = WGL_PBUFFER_HANDLE_BASE + i;
                slot.in_use = true;
                slot.hdc = if hdc.is_null() { handle } else { hdc as usize };
                slot.pixel_format = if i_pixel_format > 0 { i_pixel_format } else { 1 };
                slot.width = if i_width > 0 { i_width } else { 1 };
                slot.height = if i_height > 0 { i_height } else { 1 };
                return handle as *mut c_void;
            }
        }
        core::ptr::null_mut()
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn wglGetPbufferDCARB(h_pbuffer: *mut c_void) -> *mut c_void {
    let Some(idx) = pbuffer_index(h_pbuffer) else {
        return core::ptr::null_mut();
    };
    WGL_PBUFFERS.with_lock(|slots| {
        let s = &slots[idx];
        if !s.in_use {
            return core::ptr::null_mut();
        }
        if s.hdc != 0 {
            s.hdc as *mut c_void
        } else {
            h_pbuffer
        }
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn wglReleasePbufferDCARB(_h_pbuffer: *mut c_void, _hdc: *mut c_void) -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn wglDestroyPbufferARB(h_pbuffer: *mut c_void) -> i32 {
    let Some(idx) = pbuffer_index(h_pbuffer) else {
        return 0;
    };
    WGL_PBUFFERS.with_lock(|slots| {
        if !slots[idx].in_use {
            return 0;
        }
        slots[idx] = WglPbufferSlot::empty();
        1
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn wglQueryPbufferARB(
    h_pbuffer: *mut c_void,
    i_attribute: i32,
    pi_value: *mut i32,
) -> i32 {
    if pi_value.is_null() {
        return 0;
    }
    let Some(idx) = pbuffer_index(h_pbuffer) else {
        return 0;
    };
    WGL_PBUFFERS.with_lock(|slots| {
        let s = &slots[idx];
        if !s.in_use {
            return 0;
        }
        let val = match i_attribute {
            0x2034 => s.width,  // WGL_PBUFFER_WIDTH_ARB
            0x2035 => s.height, // WGL_PBUFFER_HEIGHT_ARB
            0x2036 => 0,        // WGL_PBUFFER_LOST_ARB
            _ => 0,
        };
        unsafe {
            *pi_value = val;
        }
        1
    })
}

// ---- Windows OpenGL ICD Entrypoints (Drv*) ----

struct IcdCallbacks {
    procs: [usize; 16],
    count: i32,
}

static ICD_CALLBACKS: MiniLock<IcdCallbacks> = MiniLock::new(IcdCallbacks {
    procs: [0usize; 16],
    count: 0,
});

#[unsafe(no_mangle)]
pub extern "system" fn DrvValidateVersion(ul_version: u32) -> i32 {
    if ul_version == 0x0000_1000 || ul_version == 0x0001_0000 || ul_version == 0x0004_0005 {
        return 1;
    }
    if gcl_gl_validate_version(ul_version) != 0 {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DrvSetCallbackProcs(n_procs: i32, p_procs: *const *const c_void) {
    ICD_CALLBACKS.with_lock(|cb| {
        if n_procs <= 0 || p_procs.is_null() {
            cb.count = 0;
            return;
        }
        let count = n_procs.min(16);
        let mut i = 0;
        while i < count as usize {
            cb.procs[i] = unsafe { *p_procs.add(i) } as usize;
            i += 1;
        }
        cb.count = count;
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DrvDescribePixelFormat(
    _hdc: *mut c_void,
    i_pixel_format: i32,
    cjpfd: u32,
    ppfd: *mut PixelFormatDescriptor,
) -> i32 {
    unsafe { gcl_gl_describe_pixel_format(i_pixel_format, cjpfd, ppfd) }
}

#[unsafe(no_mangle)]
pub extern "system" fn DrvSetPixelFormat(hdc: *mut c_void, i_pixel_format: i32) -> i32 {
    if gcl_gl_set_pixel_format(hdc as usize as u64, i_pixel_format) != 0 {
        1
    } else {
        0
    }
}

static SWAP_BLIT_HOOK: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_set_swap_blit_hook(hook: Option<extern "C" fn(*mut c_void)>) {
    let p = match hook {
        Some(f) => f as *mut c_void,
        None => core::ptr::null_mut(),
    };
    SWAP_BLIT_HOOK.store(p, Ordering::Release);
}

#[unsafe(no_mangle)]
pub extern "system" fn DrvSwapBuffers(hdc: *mut c_void) -> i32 {
    if gcl_gl_swap_buffers(hdc as usize as u64) != 0 {
        let hook_ptr = SWAP_BLIT_HOOK.load(Ordering::Acquire);
        if !hook_ptr.is_null() {
            let f: extern "C" fn(*mut c_void) = unsafe { core::mem::transmute(hook_ptr) };
            f(hdc);
        }
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DrvCopyContext(src: usize, dst: usize, mask: u32) -> i32 {
    if gcl_gl_copy_context(src as u64, dst as u64, mask) != 0 {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DrvShareLists(h1: usize, h2: usize) -> i32 {
    if gcl_gl_share_lists(h1 as u64, h2 as u64) != 0 {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DrvPresentBuffers(hdc: *mut c_void, _p_present_data: *mut c_void) -> i32 {
    DrvSwapBuffers(hdc)
}

#[unsafe(no_mangle)]
pub extern "system" fn DrvSwapLayerBuffers(hdc: *mut c_void, _fu_planes: u32) -> i32 {
    DrvSwapBuffers(hdc)
}

#[unsafe(no_mangle)]
pub extern "system" fn DrvDescribeLayerPlane(
    _hdc: *mut c_void,
    _i_pixel_format: i32,
    _i_layer_plane: i32,
    _n_bytes: u32,
    _plpd: *mut c_void,
) -> i32 {
    0
}

// ---- Pure-Rust OpenGL 4.5 Core + Compatibility Entrypoints ----

#[unsafe(no_mangle)]
pub extern "system" fn glGetString(name: GLenum) -> *const u8 {
    gcl_gl_get_string(name)
}

#[unsafe(no_mangle)]
pub extern "system" fn glGetStringi(name: GLenum, index: GLuint) -> *const u8 {
    gcl_gl_get_stringi(name, index)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGetIntegerv(pname: GLenum, data: *mut GLint) {
    unsafe { gcl_gl_get_integerv_ctx(gcl_gl_get_tls_dhglrc(), pname, data) };
}

#[unsafe(no_mangle)]
pub extern "system" fn glGetError() -> GLenum {
    gcl_gl_get_error()
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGenVertexArrays(n: GLsizei, arrays: *mut GLuint) {
    unsafe { gcl_gl_gen_vertex_arrays(n, arrays) };
}

#[unsafe(no_mangle)]
pub extern "system" fn glBindVertexArray(array: GLuint) {
    gcl_gl_bind_vertex_array(array);
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glDeleteVertexArrays(n: GLsizei, arrays: *const GLuint) {
    unsafe { gcl_gl_delete_vertex_arrays(n, arrays) };
}

#[unsafe(no_mangle)]
pub extern "system" fn glIsVertexArray(array: GLuint) -> GLboolean {
    gcl_gl_is_vertex_array(array)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGenBuffers(n: GLsizei, buffers: *mut GLuint) {
    unsafe { gcl_gl_gen_buffers(n, buffers) };
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glCreateBuffers(n: GLsizei, buffers: *mut GLuint) {
    unsafe { gcl_gl_create_buffers(n, buffers) };
}

#[unsafe(no_mangle)]
pub extern "system" fn glBindBuffer(target: GLenum, buffer: GLuint) {
    gcl_gl_bind_buffer(target, buffer);
}

#[unsafe(no_mangle)]
pub extern "system" fn glBindBufferBase(target: GLenum, index: GLuint, buffer: GLuint) {
    let _ = gcl_gl_bind_buffer_base(target, index, buffer);
}

#[unsafe(no_mangle)]
pub extern "system" fn glIsBuffer(buffer: GLuint) -> GLboolean {
    gcl_gl_is_buffer(buffer)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGenTextures(n: GLsizei, textures: *mut GLuint) {
    unsafe { gcl_gl_gen_textures_meta(n, textures) };
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glCreateTextures(target: GLenum, n: GLsizei, textures: *mut GLuint) {
    unsafe { gcl_gl_create_textures_meta(target, n, textures) };
}

#[unsafe(no_mangle)]
pub extern "system" fn glActiveTexture(texture: GLenum) {
    gcl_gl_active_texture_ctx(gcl_gl_get_tls_dhglrc(), texture);
}

#[unsafe(no_mangle)]
pub extern "system" fn glBindTexture(target: GLenum, texture: GLuint) {
    gcl_gl_bind_texture_ctx(gcl_gl_get_tls_dhglrc(), target, texture);
}

#[unsafe(no_mangle)]
pub extern "system" fn glBindTextureUnit(unit: GLuint, texture: GLuint) {
    gcl_gl_bind_texture_unit_ctx(gcl_gl_get_tls_dhglrc(), unit, texture);
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glBindTextures(
    first: GLuint,
    count: GLsizei,
    textures: *const GLuint,
) {
    unsafe { gcl_gl_bind_textures_ctx(gcl_gl_get_tls_dhglrc(), first, count, textures) };
}

#[unsafe(no_mangle)]
pub extern "system" fn glTexStorage2DMultisample(
    target: GLenum,
    samples: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    fixedsamplelocations: GLboolean,
) {
    gcl_gl_tex_define_nd_ctx(
        gcl_gl_get_tls_dhglrc(),
        target,
        0,
        internalformat,
        width,
        height,
        1,
        1,
        samples,
        1,
        if fixedsamplelocations != 0 { 1 } else { 0 },
        0,
        1,
    );
}

#[unsafe(no_mangle)]
pub extern "system" fn glTexImage2DMultisample(
    target: GLenum,
    samples: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    fixedsamplelocations: GLboolean,
) {
    gcl_gl_tex_define_nd_ctx(
        gcl_gl_get_tls_dhglrc(),
        target,
        0,
        internalformat,
        width,
        height,
        1,
        1,
        samples,
        0,
        if fixedsamplelocations != 0 { 1 } else { 0 },
        0,
        0,
    );
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn glTexImage3D(
    target: GLenum,
    level: GLint,
    internalformat: GLint,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
    border: GLint,
    _format: GLenum,
    _pixel_type: GLenum,
    _pixels: *const c_void,
) {
    if border != 0 {
        return;
    }
    gcl_gl_tex_define_nd_ctx(
        gcl_gl_get_tls_dhglrc(),
        target,
        level,
        internalformat as GLenum,
        width,
        height,
        depth,
        0,
        1,
        0,
        1,
        0,
        0,
    );
}

#[unsafe(no_mangle)]
pub extern "system" fn glTexImage3DMultisample(
    target: GLenum,
    samples: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
    fixedsamplelocations: GLboolean,
) {
    gcl_gl_tex_define_nd_ctx(
        gcl_gl_get_tls_dhglrc(),
        target,
        0,
        internalformat,
        width,
        height,
        depth,
        1,
        samples,
        0,
        if fixedsamplelocations != 0 { 1 } else { 0 },
        0,
        0,
    );
}

#[unsafe(no_mangle)]
pub extern "system" fn glTexStorage1D(
    target: GLenum,
    levels: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
) {
    if levels <= 0 {
        return;
    }
    gcl_gl_tex_define_nd_ctx(
        gcl_gl_get_tls_dhglrc(),
        target,
        0,
        internalformat,
        width,
        1,
        1,
        levels,
        1,
        1,
        1,
        0,
        0,
    );
}

#[unsafe(no_mangle)]
pub extern "system" fn glTexStorage3D(
    target: GLenum,
    levels: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
) {
    if levels <= 0 {
        return;
    }
    gcl_gl_tex_define_nd_ctx(
        gcl_gl_get_tls_dhglrc(),
        target,
        0,
        internalformat,
        width,
        height,
        depth,
        levels,
        1,
        1,
        1,
        0,
        0,
    );
}

#[unsafe(no_mangle)]
pub extern "system" fn glTexStorage3DMultisample(
    target: GLenum,
    samples: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
    fixedsamplelocations: GLboolean,
) {
    gcl_gl_tex_define_nd_ctx(
        gcl_gl_get_tls_dhglrc(),
        target,
        0,
        internalformat,
        width,
        height,
        depth,
        1,
        samples,
        1,
        if fixedsamplelocations != 0 { 1 } else { 0 },
        0,
        0,
    );
}

#[unsafe(no_mangle)]
pub extern "system" fn glTextureStorage1D(
    texture: GLuint,
    levels: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
) {
    let _ = gcl_gl_texture_storage_dsa(texture, 0x0DE0, levels, 1, internalformat, width, 1, 1, 1);
}

#[unsafe(no_mangle)]
pub extern "system" fn glTextureStorage2DMultisample(
    texture: GLuint,
    samples: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    fixedsamplelocations: GLboolean,
) {
    let _ = gcl_gl_texture_storage_dsa(
        texture,
        0x9100,
        1,
        samples,
        internalformat,
        width,
        height,
        1,
        if fixedsamplelocations != 0 { 1 } else { 0 },
    );
}

#[unsafe(no_mangle)]
pub extern "system" fn glTextureStorage3D(
    texture: GLuint,
    levels: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
) {
    let _ = gcl_gl_texture_storage_dsa(
        texture,
        0x806F,
        levels,
        1,
        internalformat,
        width,
        height,
        depth,
        1,
    );
}

#[unsafe(no_mangle)]
pub extern "system" fn glTextureStorage3DMultisample(
    texture: GLuint,
    samples: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
    fixedsamplelocations: GLboolean,
) {
    let _ = gcl_gl_texture_storage_dsa(
        texture,
        0x9102,
        1,
        samples,
        internalformat,
        width,
        height,
        depth,
        if fixedsamplelocations != 0 { 1 } else { 0 },
    );
}

#[allow(clippy::too_many_arguments)]
extern "system" fn res_compressed_tex_image_2d(
    target: GLenum,
    level: GLint,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    border: GLint,
    _image_size: GLsizei,
    _data: *const c_void,
) {
    if border != 0 {
        return;
    }
    gcl_gl_tex_define_nd_ctx(
        gcl_gl_get_tls_dhglrc(),
        target,
        level,
        internalformat,
        width,
        height,
        1,
        0,
        1,
        0,
        1,
        1,
        0,
    );
}

#[allow(clippy::too_many_arguments)]
extern "system" fn res_compressed_tex_image_3d(
    target: GLenum,
    level: GLint,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
    border: GLint,
    _image_size: GLsizei,
    _data: *const c_void,
) {
    if border != 0 {
        return;
    }
    gcl_gl_tex_define_nd_ctx(
        gcl_gl_get_tls_dhglrc(),
        target,
        level,
        internalformat,
        width,
        height,
        depth,
        0,
        1,
        0,
        1,
        0,
        0,
    );
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGetTexParameteriv(
    target: GLenum,
    pname: GLenum,
    params: *mut GLint,
) {
    unsafe { gcl_gl_get_tex_parameter_iv_ctx(gcl_gl_get_tls_dhglrc(), target, pname, params) };
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGetTexParameterfv(
    target: GLenum,
    pname: GLenum,
    params: *mut f32,
) {
    if params.is_null() {
        return;
    }
    let mut v: GLint = 0;
    unsafe {
        gcl_gl_get_tex_parameter_iv_ctx(gcl_gl_get_tls_dhglrc(), target, pname, &mut v);
        *params = v as f32;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGetTexLevelParameteriv(
    target: GLenum,
    level: GLint,
    pname: GLenum,
    params: *mut GLint,
) {
    unsafe {
        gcl_gl_get_tex_level_parameter_iv_ctx(gcl_gl_get_tls_dhglrc(), target, level, pname, params)
    };
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGetTexLevelParameterfv(
    target: GLenum,
    level: GLint,
    pname: GLenum,
    params: *mut f32,
) {
    if params.is_null() {
        return;
    }
    let mut v: GLint = 0;
    unsafe {
        gcl_gl_get_tex_level_parameter_iv_ctx(gcl_gl_get_tls_dhglrc(), target, level, pname, &mut v);
        *params = v as f32;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGetTextureLevelParameteriv(
    texture: GLuint,
    level: GLint,
    pname: GLenum,
    params: *mut GLint,
) {
    unsafe { gcl_gl_get_texture_level_parameter_iv_dsa(texture, level, pname, params) };
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGetTextureLevelParameterfv(
    texture: GLuint,
    level: GLint,
    pname: GLenum,
    params: *mut f32,
) {
    if params.is_null() {
        return;
    }
    let mut v: GLint = 0;
    unsafe {
        gcl_gl_get_texture_level_parameter_iv_dsa(texture, level, pname, &mut v);
        *params = v as f32;
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn glIsTexture(texture: GLuint) -> GLboolean {
    gcl_gl_is_texture_meta(texture)
}

// ---- GL_EXT_memory_object / GL_EXT_memory_object_win32 ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glCreateMemoryObjectsEXT(n: GLsizei, memory_objects: *mut GLuint) {
    unsafe { gcl_gl_create_memory_objects_ext(n, memory_objects) };
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glDeleteMemoryObjectsEXT(n: GLsizei, memory_objects: *const GLuint) {
    unsafe { gcl_gl_delete_memory_objects_ext(n, memory_objects) };
}

#[unsafe(no_mangle)]
pub extern "system" fn glIsMemoryObjectEXT(memory: GLuint) -> GLboolean {
    gcl_gl_is_memory_object_ext(memory)
}

#[unsafe(no_mangle)]
pub extern "system" fn glImportMemoryWin32HandleEXT(
    memory: GLuint,
    size: u64,
    handle_type: GLenum,
    handle: *mut c_void,
) {
    let _ = gcl_gl_import_memory_win32_handle_ext(memory, size, handle_type, handle as usize as u64);
}

#[unsafe(no_mangle)]
pub extern "system" fn glTexStorageMem2DEXT(
    target: GLenum,
    levels: GLsizei,
    internal_format: GLenum,
    width: GLsizei,
    height: GLsizei,
    memory: GLuint,
    offset: u64,
) {
    gcl_gl_tex_storage_mem_2d_ext_ctx(
        gcl_gl_get_tls_dhglrc(),
        target,
        levels,
        internal_format,
        width,
        height,
        memory,
        offset,
    );
}

// ---- Framebuffers ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGenFramebuffers(n: GLsizei, framebuffers: *mut GLuint) {
    unsafe { gcl_gl_gen_framebuffers(n, framebuffers) };
}

#[unsafe(no_mangle)]
pub extern "system" fn glBindFramebuffer(target: GLenum, framebuffer: GLuint) {
    gcl_gl_bind_framebuffer(target, framebuffer);
}

#[unsafe(no_mangle)]
pub extern "system" fn glFramebufferTexture2D(
    target: GLenum,
    attachment: GLenum,
    _textarget: GLenum,
    texture: GLuint,
    _level: GLint,
) {
    gcl_gl_framebuffer_attach(target, attachment, texture);
}

#[unsafe(no_mangle)]
pub extern "system" fn glFramebufferRenderbuffer(
    target: GLenum,
    attachment: GLenum,
    _renderbuffertarget: GLenum,
    renderbuffer: GLuint,
) {
    gcl_gl_framebuffer_attach(target, attachment, renderbuffer);
}

#[unsafe(no_mangle)]
pub extern "system" fn glCheckFramebufferStatus(target: GLenum) -> GLenum {
    gcl_gl_check_framebuffer_status(target)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glDeleteFramebuffers(n: GLsizei, framebuffers: *const GLuint) {
    unsafe { gcl_gl_delete_framebuffers(n, framebuffers) };
}

#[unsafe(no_mangle)]
pub extern "system" fn glIsFramebuffer(framebuffer: GLuint) -> GLboolean {
    gcl_gl_is_framebuffer(framebuffer)
}

// ---- Renderbuffers ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGenRenderbuffers(n: GLsizei, renderbuffers: *mut GLuint) {
    unsafe { gcl_gl_gen_renderbuffers_meta(n, renderbuffers, 0) };
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glCreateRenderbuffers(n: GLsizei, renderbuffers: *mut GLuint) {
    unsafe { gcl_gl_gen_renderbuffers_meta(n, renderbuffers, 1) };
}

#[unsafe(no_mangle)]
pub extern "system" fn glBindRenderbuffer(target: GLenum, renderbuffer: GLuint) {
    gcl_gl_bind_renderbuffer_ctx(gcl_gl_get_tls_dhglrc(), target, renderbuffer);
}

#[unsafe(no_mangle)]
pub extern "system" fn glRenderbufferStorage(
    target: GLenum,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
) {
    gcl_gl_renderbuffer_storage_ctx(gcl_gl_get_tls_dhglrc(), target, 1, internalformat, width, height);
}

#[unsafe(no_mangle)]
pub extern "system" fn glRenderbufferStorageMultisample(
    target: GLenum,
    samples: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
) {
    gcl_gl_renderbuffer_storage_ctx(
        gcl_gl_get_tls_dhglrc(),
        target,
        samples,
        internalformat,
        width,
        height,
    );
}

#[unsafe(no_mangle)]
pub extern "system" fn glNamedRenderbufferStorage(
    renderbuffer: GLuint,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
) {
    gcl_gl_named_renderbuffer_storage_dsa(renderbuffer, 1, internalformat, width, height);
}

#[unsafe(no_mangle)]
pub extern "system" fn glNamedRenderbufferStorageMultisample(
    renderbuffer: GLuint,
    samples: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
) {
    gcl_gl_named_renderbuffer_storage_dsa(renderbuffer, samples, internalformat, width, height);
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGetRenderbufferParameteriv(
    target: GLenum,
    pname: GLenum,
    params: *mut GLint,
) {
    unsafe { gcl_gl_get_renderbuffer_parameter_iv_ctx(gcl_gl_get_tls_dhglrc(), target, pname, params) };
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGetNamedRenderbufferParameteriv(
    renderbuffer: GLuint,
    pname: GLenum,
    params: *mut GLint,
) {
    unsafe { gcl_gl_get_named_renderbuffer_parameter_iv_dsa(renderbuffer, pname, params) };
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glDeleteRenderbuffers(n: GLsizei, renderbuffers: *const GLuint) {
    unsafe { gcl_gl_delete_renderbuffers_meta(n, renderbuffers) };
}

#[unsafe(no_mangle)]
pub extern "system" fn glIsRenderbuffer(renderbuffer: GLuint) -> GLboolean {
    gcl_gl_is_renderbuffer_meta(renderbuffer)
}

// ---- Shaders & Programs ----

#[unsafe(no_mangle)]
pub extern "system" fn glCreateShader(shader_type: GLenum) -> GLuint {
    let id = gcl_gl_create_shader(shader_type);
    if id != 0 && shader_type == GL_COMPUTE_SHADER {
        COMPUTE_SRCS.with_lock(|store| store.track_create(id, shader_type));
    }
    id
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glShaderSource(
    shader: GLuint,
    count: GLsizei,
    string: *const *const u8,
    length: *const GLint,
) {
    COMPUTE_SRCS.with_lock(|store| unsafe { store.track_source(shader, count, string, length) });
    unsafe { gcl_gl_shader_source(shader, count, string, length) };
}

#[unsafe(no_mangle)]
pub extern "system" fn glCompileShader(shader: GLuint) {
    gcl_gl_compile_shader(shader);
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGetShaderiv(shader: GLuint, pname: GLenum, params: *mut GLint) {
    unsafe { gcl_gl_get_shaderiv(shader, pname, params) };
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGetShaderInfoLog(
    shader: GLuint,
    max_length: GLsizei,
    length: *mut GLsizei,
    info_log: *mut u8,
) {
    unsafe { gcl_gl_get_shader_info_log(shader, max_length, length, info_log) };
}

#[unsafe(no_mangle)]
pub extern "system" fn glDeleteShader(shader: GLuint) {
    COMPUTE_SRCS.with_lock(|store| store.track_delete_shader(shader));
    gcl_gl_delete_shader(shader);
}

#[unsafe(no_mangle)]
pub extern "system" fn glIsShader(shader: GLuint) -> GLboolean {
    gcl_gl_is_shader(shader)
}

#[unsafe(no_mangle)]
pub extern "system" fn glCreateProgram() -> GLuint {
    gcl_gl_create_program()
}

#[unsafe(no_mangle)]
pub extern "system" fn glAttachShader(program: GLuint, shader: GLuint) {
    COMPUTE_SRCS.with_lock(|store| store.track_attach(program, shader));
    gcl_gl_attach_shader(program, shader);
}

#[unsafe(no_mangle)]
pub extern "system" fn glDetachShader(program: GLuint, shader: GLuint) {
    gcl_gl_detach_shader(program, shader);
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGetProgramiv(program: GLuint, pname: GLenum, params: *mut GLint) {
    unsafe { gcl_gl_get_programiv(program, pname, params) };
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGetProgramInfoLog(
    program: GLuint,
    max_length: GLsizei,
    length: *mut GLsizei,
    info_log: *mut u8,
) {
    unsafe { gcl_gl_get_program_info_log(program, max_length, length, info_log) };
}

#[unsafe(no_mangle)]
pub extern "system" fn glUseProgram(program: GLuint) {
    gcl_gl_use_program(program);
}

#[unsafe(no_mangle)]
pub extern "system" fn glIsProgram(program: GLuint) -> GLboolean {
    gcl_gl_is_program(program)
}

// ---- Viewport, Clear State, DrawElements, Flush, Integer64/i Queries ----

#[unsafe(no_mangle)]
pub extern "system" fn glViewport(x: GLint, y: GLint, width: GLsizei, height: GLsizei) {
    gcl_gl_viewport(x, y, width, height);
}

#[unsafe(no_mangle)]
pub extern "system" fn glClearColor(red: f32, green: f32, blue: f32, alpha: f32) {
    gcl_gl_clear_color(red, green, blue, alpha);
}

#[unsafe(no_mangle)]
pub extern "system" fn glClearDepth(depth: f64) {
    gcl_gl_clear_depth(depth);
}

#[unsafe(no_mangle)]
pub extern "system" fn glDrawElements(
    _mode: GLenum,
    _count: GLsizei,
    _pixel_type: GLenum,
    _indices: *const c_void,
) {
    gcl_gl_record_draw();
}

#[unsafe(no_mangle)]
pub extern "system" fn glFlush() {}

// ---- Quadro CAD Fast-Path Entrypoints (GL_LINE_SMOOTH / GL_LIGHT_MODEL_TWO_SIDE) ----

#[unsafe(no_mangle)]
pub extern "system" fn glEnable(cap: GLenum) {
    gcl_gl_enable(cap);
}

#[unsafe(no_mangle)]
pub extern "system" fn glDisable(cap: GLenum) {
    gcl_gl_disable(cap);
}

#[unsafe(no_mangle)]
pub extern "system" fn glIsEnabled(cap: GLenum) -> GLboolean {
    gcl_gl_is_enabled(cap)
}

#[unsafe(no_mangle)]
pub extern "system" fn glLightModeli(pname: GLenum, param: GLint) {
    gcl_gl_light_model_i(pname, param);
}

#[unsafe(no_mangle)]
pub extern "system" fn glLightModelf(pname: GLenum, param: f32) {
    gcl_gl_light_model_f(pname, param);
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glLightModeliv(pname: GLenum, params: *const GLint) {
    if !params.is_null() {
        gcl_gl_light_model_i(pname, unsafe { *params });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glLightModelfv(pname: GLenum, params: *const f32) {
    if !params.is_null() {
        gcl_gl_light_model_f(pname, unsafe { *params });
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn glPolygonMode(face: GLenum, mode: GLenum) {
    gcl_gl_polygon_mode(face, mode);
}

#[unsafe(no_mangle)]
pub extern "system" fn glLineWidth(width: f32) {
    gcl_gl_line_width(width);
}

#[unsafe(no_mangle)]
pub extern "system" fn glHint(target: GLenum, mode: GLenum) {
    gcl_gl_hint(target, mode);
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGetBooleanv(pname: GLenum, data: *mut GLboolean) {
    unsafe { gcl_gl_get_booleanv(pname, data) };
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn glGetFloatv(pname: GLenum, data: *mut f32) {
    unsafe { gcl_gl_get_floatv(pname, data) };
}

unsafe extern "system" fn res_get_integer64v(pname: GLenum, data: *mut i64) {
    if data.is_null() {
        return;
    }
    if pname == 0x8E28 {
        // GL_TIMESTAMP
        #[cfg(windows)]
        let ts = unsafe { GetTickCount64() }.saturating_mul(1_000_000) as i64;
        #[cfg(not(windows))]
        let ts = 0i64;
        unsafe {
            *data = ts;
        }
        return;
    }
    if pname == 0x9111 {
        // GL_MAX_SERVER_WAIT_TIMEOUT
        unsafe {
            *data = 1_000_000_000;
        }
        return;
    }
    let mut v: GLint = 0;
    unsafe {
        glGetIntegerv(pname, &mut v);
        *data = v as i64;
    }
}

unsafe extern "system" fn res_get_integeri_v(target: GLenum, _index: GLuint, data: *mut GLint) {
    if data.is_null() {
        return;
    }
    if target == 0x91BE {
        // GL_MAX_COMPUTE_WORK_GROUP_COUNT
        unsafe {
            *data = 65535;
        }
        return;
    }
    if target == 0x91BF {
        // GL_MAX_COMPUTE_WORK_GROUP_SIZE
        unsafe {
            *data = 1024;
        }
        return;
    }
    let mut v: GLint = 0;
    unsafe {
        glGetIntegerv(target, &mut v);
        *data = v;
    }
}

unsafe extern "system" fn res_get_integer64i_v(target: GLenum, index: GLuint, data: *mut i64) {
    if data.is_null() {
        return;
    }
    let mut v: GLint = 0;
    unsafe {
        res_get_integeri_v(target, index, &mut v);
        *data = v as i64;
    }
}

// ---- GL 1.1 Dispatch Table Initialization (Pure-Rust Slots + Noop Stubs) ----

extern "system" fn gl_noop_stub() {}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_fill_rust_proc_table(table: *mut *const c_void, count: i32) {
    if table.is_null() || count <= 0 {
        return;
    }
    let n = count as usize;
    let noop = gl_noop_stub as *const () as *const c_void;
    let mut i = 0;
    while i < n {
        unsafe {
            *table.add(i) = noop;
        }
        i += 1;
    }
    let rust_slots: &[(usize, *const ())] = &[
        (158, glHint as *const ()),
        (163, glLightModelf as *const ()),
        (164, glLightModelfv as *const ()),
        (165, glLightModeli as *const ()),
        (166, glLightModeliv as *const ()),
        (168, glLineWidth as *const ()),
        (174, glPolygonMode as *const ()),
        (206, glClearColor as *const ()),
        (208, glClearDepth as *const ()),
        (214, glDisable as *const ()),
        (215, glEnable as *const ()),
        (217, glFlush as *const ()),
        (258, glGetBooleanv as *const ()),
        (261, glGetError as *const ()),
        (262, glGetFloatv as *const ()),
        (263, glGetIntegerv as *const ()),
        (275, glGetString as *const ()),
        (282, glGetTexParameterfv as *const ()),
        (283, glGetTexParameteriv as *const ()),
        (284, glGetTexLevelParameterfv as *const ()),
        (285, glGetTexLevelParameteriv as *const ()),
        (286, glIsEnabled as *const ()),
        (305, glViewport as *const ()),
        (307, glBindTexture as *const ()),
        (311, glDrawElements as *const ()),
        (328, glGenTextures as *const ()),
        (330, glIsTexture as *const ()),
    ];
    for &(idx, ptr) in rust_slots {
        if idx < n {
            unsafe {
                *table.add(idx) = ptr as *const c_void;
            }
        }
    }
}

// ---- Unified DrvGetProcAddress Lookup ----
// C-backed proc IDs (0..36) must match `g_c_procs[36]` in `win/gcl_gl/gcl_gl_icd.c`.

pub const C_PROC_WGL_CREATE_CONTEXT_ATTRIBS_ARB: i32 = 0;
pub const C_PROC_GL_BUFFER_DATA: i32 = 1;
pub const C_PROC_GL_BUFFER_SUB_DATA: i32 = 2;
pub const C_PROC_GL_GET_BUFFER_SUB_DATA: i32 = 3;
pub const C_PROC_GL_BUFFER_STORAGE: i32 = 4;
pub const C_PROC_GL_NAMED_BUFFER_STORAGE: i32 = 5;
pub const C_PROC_GL_DELETE_BUFFERS: i32 = 6;
pub const C_PROC_GL_TEX_IMAGE_2D: i32 = 7;
pub const C_PROC_GL_TEX_SUB_IMAGE_2D: i32 = 8;
pub const C_PROC_GL_GET_TEX_IMAGE: i32 = 9;
pub const C_PROC_GL_TEX_STORAGE_2D: i32 = 10;
pub const C_PROC_GL_DELETE_TEXTURES: i32 = 11;
pub const C_PROC_GL_BUFFER_STORAGE_MEM_EXT: i32 = 12;
pub const C_PROC_GL_LINK_PROGRAM: i32 = 13;
pub const C_PROC_GL_DELETE_PROGRAM: i32 = 14;
pub const C_PROC_GL_CLEAR: i32 = 15;
pub const C_PROC_GL_DRAW_ARRAYS: i32 = 16;
pub const C_PROC_GL_READ_PIXELS: i32 = 17;
pub const C_PROC_GL_BLIT_FRAMEBUFFER: i32 = 18;
pub const C_PROC_GL_DISPATCH_COMPUTE: i32 = 19;
pub const C_PROC_GL_MEMORY_BARRIER: i32 = 20;
pub const C_PROC_GL_FINISH: i32 = 21;
pub const C_PROC_GL_TEXTURE_STORAGE_2D: i32 = 22;
pub const C_PROC_RES_BLIT_NAMED_FRAMEBUFFER: i32 = 23;
pub const C_PROC_RES_GET_BUF_POINTERV: i32 = 24;
pub const C_PROC_RES_GET_NAMED_BUFFER_SUB_DATA: i32 = 25;
pub const C_PROC_RES_GET_TEXTURE_IMAGE: i32 = 26;
pub const C_PROC_RES_GETN_TEX_IMAGE: i32 = 27;
pub const C_PROC_RES_MAP_BUFFER: i32 = 28;
pub const C_PROC_RES_MAP_BUFFER_RANGE: i32 = 29;
pub const C_PROC_RES_MAP_NAMED_BUFFER: i32 = 30;
pub const C_PROC_RES_MAP_NAMED_BUFFER_RANGE: i32 = 31;
pub const C_PROC_RES_NAMED_BUFFER_DATA: i32 = 32;
pub const C_PROC_RES_NAMED_BUFFER_SUB_DATA: i32 = 33;
pub const C_PROC_RES_READN_PIXELS: i32 = 34;
pub const C_PROC_RES_TEXTURE_SUB_IMAGE_2D: i32 = 35;
pub const C_PROC_COUNT: usize = 36;

fn lookup_wgl_proc(name: &[u8]) -> Option<Result<*const c_void, i32>> {
    let p: *const () = match name {
        b"wglCreateContextAttribsARB" => return Some(Err(C_PROC_WGL_CREATE_CONTEXT_ATTRIBS_ARB)),
        b"wglGetExtensionsStringARB" => wglGetExtensionsStringARB as *const (),
        b"wglGetExtensionsStringEXT" => wglGetExtensionsStringEXT as *const (),
        b"wglChoosePixelFormatARB" => wglChoosePixelFormatARB as *const (),
        b"wglGetPixelFormatAttribivARB" => wglGetPixelFormatAttribivARB as *const (),
        b"wglGetPixelFormatAttribfvARB" => wglGetPixelFormatAttribfvARB as *const (),
        b"wglSwapIntervalEXT" => wglSwapIntervalEXT as *const (),
        b"wglGetSwapIntervalEXT" => wglGetSwapIntervalEXT as *const (),
        b"wglCreatePbufferARB" => wglCreatePbufferARB as *const (),
        b"wglGetPbufferDCARB" => wglGetPbufferDCARB as *const (),
        b"wglReleasePbufferDCARB" => wglReleasePbufferDCARB as *const (),
        b"wglDestroyPbufferARB" => wglDestroyPbufferARB as *const (),
        b"wglQueryPbufferARB" => wglQueryPbufferARB as *const (),
        _ => return None,
    };
    Some(Ok(p as *const c_void))
}

fn resolve_core_proc(id: GlProcId) -> Result<*const c_void, i32> {
    let p: *const () = match id {
        GlProcId::WglCreateContextAttribsARB => return Err(C_PROC_WGL_CREATE_CONTEXT_ATTRIBS_ARB),
        GlProcId::WglChoosePixelFormatARB => wglChoosePixelFormatARB as *const (),
        GlProcId::WglGetPixelFormatAttribivARB => wglGetPixelFormatAttribivARB as *const (),
        GlProcId::WglGetExtensionsStringARB => wglGetExtensionsStringARB as *const (),
        GlProcId::WglSwapIntervalEXT => wglSwapIntervalEXT as *const (),
        GlProcId::GlGetString => glGetString as *const (),
        GlProcId::GlGetStringi => glGetStringi as *const (),
        GlProcId::GlGetIntegerv => glGetIntegerv as *const (),
        GlProcId::GlGetError => glGetError as *const (),
        GlProcId::GlGenVertexArrays => glGenVertexArrays as *const (),
        GlProcId::GlBindVertexArray => glBindVertexArray as *const (),
        GlProcId::GlDeleteVertexArrays => glDeleteVertexArrays as *const (),
        GlProcId::GlIsVertexArray => glIsVertexArray as *const (),
        GlProcId::GlGenBuffers => glGenBuffers as *const (),
        GlProcId::GlBindBuffer => glBindBuffer as *const (),
        GlProcId::GlBufferData => return Err(C_PROC_GL_BUFFER_DATA),
        GlProcId::GlBufferStorage => return Err(C_PROC_GL_BUFFER_STORAGE),
        GlProcId::GlCreateBuffers => glCreateBuffers as *const (),
        GlProcId::GlNamedBufferStorage => return Err(C_PROC_GL_NAMED_BUFFER_STORAGE),
        GlProcId::GlDeleteBuffers => return Err(C_PROC_GL_DELETE_BUFFERS),
        GlProcId::GlIsBuffer => glIsBuffer as *const (),
        GlProcId::GlGenTextures => glGenTextures as *const (),
        GlProcId::GlBindTexture => glBindTexture as *const (),
        GlProcId::GlTexImage2D => return Err(C_PROC_GL_TEX_IMAGE_2D),
        GlProcId::GlTexStorage2D => return Err(C_PROC_GL_TEX_STORAGE_2D),
        GlProcId::GlTexStorage2DMultisample => glTexStorage2DMultisample as *const (),
        GlProcId::GlCreateTextures => glCreateTextures as *const (),
        GlProcId::GlDeleteTextures => return Err(C_PROC_GL_DELETE_TEXTURES),
        GlProcId::GlIsTexture => glIsTexture as *const (),
        GlProcId::GlGenFramebuffers => glGenFramebuffers as *const (),
        GlProcId::GlBindFramebuffer => glBindFramebuffer as *const (),
        GlProcId::GlFramebufferTexture2D => glFramebufferTexture2D as *const (),
        GlProcId::GlFramebufferRenderbuffer => glFramebufferRenderbuffer as *const (),
        GlProcId::GlCheckFramebufferStatus => glCheckFramebufferStatus as *const (),
        GlProcId::GlDeleteFramebuffers => glDeleteFramebuffers as *const (),
        GlProcId::GlIsFramebuffer => glIsFramebuffer as *const (),
        GlProcId::GlGenRenderbuffers => glGenRenderbuffers as *const (),
        GlProcId::GlBindRenderbuffer => glBindRenderbuffer as *const (),
        GlProcId::GlRenderbufferStorage => glRenderbufferStorage as *const (),
        GlProcId::GlRenderbufferStorageMultisample => glRenderbufferStorageMultisample as *const (),
        GlProcId::GlDeleteRenderbuffers => glDeleteRenderbuffers as *const (),
        GlProcId::GlIsRenderbuffer => glIsRenderbuffer as *const (),
        GlProcId::GlCreateShader => glCreateShader as *const (),
        GlProcId::GlShaderSource => glShaderSource as *const (),
        GlProcId::GlCompileShader => glCompileShader as *const (),
        GlProcId::GlGetShaderiv => glGetShaderiv as *const (),
        GlProcId::GlGetShaderInfoLog => glGetShaderInfoLog as *const (),
        GlProcId::GlDeleteShader => glDeleteShader as *const (),
        GlProcId::GlIsShader => glIsShader as *const (),
        GlProcId::GlCreateProgram => glCreateProgram as *const (),
        GlProcId::GlAttachShader => glAttachShader as *const (),
        GlProcId::GlDetachShader => glDetachShader as *const (),
        GlProcId::GlLinkProgram => return Err(C_PROC_GL_LINK_PROGRAM),
        GlProcId::GlGetProgramiv => glGetProgramiv as *const (),
        GlProcId::GlGetProgramInfoLog => glGetProgramInfoLog as *const (),
        GlProcId::GlUseProgram => glUseProgram as *const (),
        GlProcId::GlDeleteProgram => return Err(C_PROC_GL_DELETE_PROGRAM),
        GlProcId::GlIsProgram => glIsProgram as *const (),
        GlProcId::GlViewport => glViewport as *const (),
        GlProcId::GlClearColor => glClearColor as *const (),
        GlProcId::GlClearDepth => glClearDepth as *const (),
        GlProcId::GlClear => return Err(C_PROC_GL_CLEAR),
        GlProcId::GlDrawArrays => return Err(C_PROC_GL_DRAW_ARRAYS),
        GlProcId::GlDrawElements => glDrawElements as *const (),
        GlProcId::GlDispatchCompute => return Err(C_PROC_GL_DISPATCH_COMPUTE),
        GlProcId::GlMemoryBarrier => return Err(C_PROC_GL_MEMORY_BARRIER),
        GlProcId::GlFlush => glFlush as *const (),
        GlProcId::GlFinish => return Err(C_PROC_GL_FINISH),
        GlProcId::GlBufferSubData => return Err(C_PROC_GL_BUFFER_SUB_DATA),
        GlProcId::GlGetBufferSubData => return Err(C_PROC_GL_GET_BUFFER_SUB_DATA),
        GlProcId::GlTexSubImage2D => return Err(C_PROC_GL_TEX_SUB_IMAGE_2D),
        GlProcId::GlCreateMemoryObjectsEXT => glCreateMemoryObjectsEXT as *const (),
        GlProcId::GlDeleteMemoryObjectsEXT => glDeleteMemoryObjectsEXT as *const (),
        GlProcId::GlImportMemoryWin32HandleEXT => glImportMemoryWin32HandleEXT as *const (),
        GlProcId::GlBufferStorageMemEXT => return Err(C_PROC_GL_BUFFER_STORAGE_MEM_EXT),
        GlProcId::GlTexStorageMem2DEXT => glTexStorageMem2DEXT as *const (),
        GlProcId::GlIsMemoryObjectEXT => glIsMemoryObjectEXT as *const (),
        GlProcId::GlBindBufferBase => glBindBufferBase as *const (),
        GlProcId::GlGetTexImage => return Err(C_PROC_GL_GET_TEX_IMAGE),
        GlProcId::GlReadPixels => return Err(C_PROC_GL_READ_PIXELS),
        GlProcId::GlBlitFramebuffer => return Err(C_PROC_GL_BLIT_FRAMEBUFFER),
        GlProcId::GlEnable => glEnable as *const (),
        GlProcId::GlDisable => glDisable as *const (),
        GlProcId::GlIsEnabled => glIsEnabled as *const (),
        GlProcId::GlLightModeli => glLightModeli as *const (),
        GlProcId::GlLightModelf => glLightModelf as *const (),
        GlProcId::GlLightModeliv => glLightModeliv as *const (),
        GlProcId::GlLightModelfv => glLightModelfv as *const (),
        GlProcId::GlPolygonMode => glPolygonMode as *const (),
        GlProcId::GlLineWidth => glLineWidth as *const (),
        GlProcId::GlHint => glHint as *const (),
        GlProcId::GlGetBooleanv => glGetBooleanv as *const (),
        GlProcId::GlGetFloatv => glGetFloatv as *const (),
    };
    Ok(p as *const c_void)
}

fn resolve_c_target(cid: u8) -> Result<*const c_void, i32> {
    let p: *const () = match cid {
        0 => glActiveTexture as *const (),
        1 => glBindTextureUnit as *const (),
        2 => glBindTextures as *const (),
        3 => return Err(C_PROC_RES_BLIT_NAMED_FRAMEBUFFER),
        4 => res_compressed_tex_image_2d as *const (),
        5 => res_compressed_tex_image_3d as *const (),
        6 => glGenFramebuffers as *const (),
        7 => glCreateRenderbuffers as *const (),
        8 => glGenVertexArrays as *const (),
        9 => return Err(C_PROC_RES_GET_BUF_POINTERV),
        10 => res_get_integer64i_v as *const (),
        11 => res_get_integer64v as *const (),
        12 => res_get_integeri_v as *const (),
        13 => return Err(C_PROC_RES_GET_NAMED_BUFFER_SUB_DATA),
        14 => glGetNamedRenderbufferParameteriv as *const (),
        15 => glGetRenderbufferParameteriv as *const (),
        16 => glGetTexLevelParameterfv as *const (),
        17 => glGetTexLevelParameteriv as *const (),
        18 => glGetTexParameterfv as *const (),
        19 => glGetTexParameteriv as *const (),
        20 => return Err(C_PROC_RES_GET_TEXTURE_IMAGE),
        21 => glGetTextureLevelParameterfv as *const (),
        22 => glGetTextureLevelParameteriv as *const (),
        23 => return Err(C_PROC_RES_GETN_TEX_IMAGE),
        24 => return Err(C_PROC_RES_MAP_BUFFER),
        25 => return Err(C_PROC_RES_MAP_BUFFER_RANGE),
        26 => return Err(C_PROC_RES_MAP_NAMED_BUFFER),
        27 => return Err(C_PROC_RES_MAP_NAMED_BUFFER_RANGE),
        28 => return Err(C_PROC_RES_NAMED_BUFFER_DATA),
        29 => return Err(C_PROC_RES_NAMED_BUFFER_SUB_DATA),
        30 => glNamedRenderbufferStorage as *const (),
        31 => glNamedRenderbufferStorageMultisample as *const (),
        32 => return Err(C_PROC_RES_READN_PIXELS),
        33 => glTexImage2DMultisample as *const (),
        34 => glTexImage3D as *const (),
        35 => glTexImage3DMultisample as *const (),
        36 => glTexStorage1D as *const (),
        37 => glTexStorage3D as *const (),
        38 => glTexStorage3DMultisample as *const (),
        39 => glTextureStorage1D as *const (),
        40 => return Err(C_PROC_GL_TEXTURE_STORAGE_2D),
        41 => glTextureStorage2DMultisample as *const (),
        42 => glTextureStorage3D as *const (),
        43 => glTextureStorage3DMultisample as *const (),
        44 => return Err(C_PROC_RES_TEXTURE_SUB_IMAGE_2D),
        _ => return Ok(core::ptr::null()),
    };
    Ok(p as *const c_void)
}

pub fn lookup_any_proc(name: &[u8]) -> Option<Result<*const c_void, i32>> {
    if let Some(res) = lookup_wgl_proc(name) {
        return Some(res);
    }
    if let Some(id) = lookup_proc_id(name) {
        return Some(resolve_core_proc(id));
    }
    match lookup_resolve_proc(name) {
        Some(ResolveTarget::Rust(rid)) => Some(Ok(rust_stub_ptr(rid))),
        Some(ResolveTarget::C(cid)) => Some(resolve_c_target(cid)),
        None => None,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_lookup_any_proc_rs(
    name_cstr: *const u8,
    out_c_id: *mut i32,
) -> *const c_void {
    if !out_c_id.is_null() {
        unsafe {
            *out_c_id = -1;
        }
    }
    if name_cstr.is_null() {
        return core::ptr::null();
    }
    let len = unsafe { cstr_len(name_cstr, 128) };
    let bytes = unsafe { core::slice::from_raw_parts(name_cstr, len) };
    match lookup_any_proc(bytes) {
        Some(Ok(ptr)) => ptr,
        Some(Err(cid)) => {
            if !out_c_id.is_null() {
                unsafe {
                    *out_c_id = cid;
                }
            }
            core::ptr::null()
        }
        None => core::ptr::null(),
    }
}
