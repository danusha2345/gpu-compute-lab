//! Pure `#![no_std]` OpenGL 1.2-4.5 Resolve/Qt query, sync, sampler, transform-feedback,
//! program-pipeline, and state-query handlers (`extern "system"` ABI for direct `DrvGetProcAddress` dispatch).

use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, Ordering};

use crate::state::GLOBAL_GL;
use crate::tex_store::gcl_gl_get_texture_parameter_iv_dsa;
use crate::types::{GLbitfield, GLboolean, GLenum, GLint, GLsizei, GLuint};

static RES_QUERY_ID: AtomicU32 = AtomicU32::new(0);
static RES_SAMPLER_ID: AtomicU32 = AtomicU32::new(0);
static RES_TF_ID: AtomicU32 = AtomicU32::new(0);
static RES_PP_ID: AtomicU32 = AtomicU32::new(0);
static RES_SYNC_ID: AtomicU32 = AtomicU32::new(0);

#[inline]
fn next_id(counter: &AtomicU32) -> GLuint {
    counter.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
}

pub extern "system" fn res_void_stub() {}

pub extern "system" fn res_draw_stub() {
    GLOBAL_GL.with_lock(|st| st.record_draw());
}

pub unsafe extern "system" fn res_gen_queries(n: GLsizei, ids: *mut GLuint) {
    if n <= 0 || ids.is_null() {
        return;
    }
    let mut i = 0isize;
    while i < n as isize {
        unsafe { *ids.offset(i) = next_id(&RES_QUERY_ID) };
        i += 1;
    }
}

pub unsafe extern "system" fn res_create_queries(
    _target: GLenum,
    n: GLsizei,
    ids: *mut GLuint,
) {
    unsafe { res_gen_queries(n, ids) };
}

pub unsafe extern "system" fn res_gen_samplers(n: GLsizei, samplers: *mut GLuint) {
    if n <= 0 || samplers.is_null() {
        return;
    }
    let mut i = 0isize;
    while i < n as isize {
        unsafe { *samplers.offset(i) = next_id(&RES_SAMPLER_ID) };
        i += 1;
    }
}

pub unsafe extern "system" fn res_gen_transform_feedbacks(n: GLsizei, ids: *mut GLuint) {
    if n <= 0 || ids.is_null() {
        return;
    }
    let mut i = 0isize;
    while i < n as isize {
        unsafe { *ids.offset(i) = next_id(&RES_TF_ID) };
        i += 1;
    }
}

pub unsafe extern "system" fn res_gen_program_pipelines(n: GLsizei, pipelines: *mut GLuint) {
    if n <= 0 || pipelines.is_null() {
        return;
    }
    let mut i = 0isize;
    while i < n as isize {
        unsafe { *pipelines.offset(i) = next_id(&RES_PP_ID) };
        i += 1;
    }
}

pub unsafe extern "system" fn res_create_shader_programv(
    _shader_type: GLenum,
    _count: GLsizei,
    _strings: *const *const u8,
) -> GLuint {
    let prog = GLOBAL_GL.with_lock(|st| st.create_program());
    if prog != 0 {
        prog
    } else {
        next_id(&RES_PP_ID)
    }
}

pub extern "system" fn res_is_nonzero_u32(id: GLuint) -> GLboolean {
    if id != 0 { 1 } else { 0 }
}

pub extern "system" fn res_is_sync(sync: *mut c_void) -> GLboolean {
    if !sync.is_null() { 1 } else { 0 }
}

pub extern "system" fn res_return_false() -> GLboolean {
    0
}

pub extern "system" fn res_return_zero_i32() -> GLint {
    0
}

pub extern "system" fn res_check_named_fbo_status(
    _framebuffer: GLuint,
    _target: GLenum,
) -> GLenum {
    0x8CD5 // GL_FRAMEBUFFER_COMPLETE
}

pub extern "system" fn res_fence_sync(_condition: GLenum, _flags: GLbitfield) -> *mut c_void {
    let h = 0x10000usize.wrapping_add(next_id(&RES_SYNC_ID) as usize);
    h as *mut c_void
}

pub extern "system" fn res_client_wait_sync(
    _sync: *mut c_void,
    _flags: GLbitfield,
    _timeout: u64,
) -> GLenum {
    0x911A // GL_ALREADY_SIGNALED
}

pub unsafe extern "system" fn res_get_synciv(
    _sync: *mut c_void,
    pname: GLenum,
    count: GLsizei,
    length: *mut GLsizei,
    values: *mut GLint,
) {
    if !values.is_null() && count > 0 {
        let val = match pname {
            0x9112 => 0x9116, // GL_OBJECT_TYPE -> GL_SYNC_FENCE
            0x9113 => 0x9117, // GL_SYNC_CONDITION -> GL_SYNC_GPU_COMMANDS_COMPLETE
            0x9115 => 0,      // GL_SYNC_FLAGS
            _ => 0x9119,      // GL_SYNC_STATUS -> GL_SIGNALED
        };
        unsafe { *values = val };
        if !length.is_null() {
            unsafe { *length = 1 };
        }
    } else if !length.is_null() {
        unsafe { *length = 0 };
    }
}

pub extern "system" fn res_unmap_buffer(_target_or_buf: GLuint) -> GLboolean {
    1 // GL_TRUE
}

pub unsafe extern "system" fn res_get_null_pointerv(
    _index: GLuint,
    _pname: GLenum,
    pointer: *mut *mut c_void,
) {
    if !pointer.is_null() {
        unsafe { *pointer = core::ptr::null_mut() };
    }
}

pub unsafe extern "system" fn res_get_query_obj_iv(
    _id: GLuint,
    pname: GLenum,
    params: *mut GLint,
) {
    if params.is_null() {
        return;
    }
    unsafe {
        *params = if pname == 0x8867 { 1 } else { 0 }; // GL_QUERY_RESULT_AVAILABLE
    }
}

pub unsafe extern "system" fn res_get_query_obj_i64v(
    _id: GLuint,
    pname: GLenum,
    params: *mut i64,
) {
    if params.is_null() {
        return;
    }
    unsafe {
        *params = if pname == 0x8867 { 1 } else { 0 };
    }
}

pub unsafe extern "system" fn res_get_query_iv(
    _target: GLenum,
    pname: GLenum,
    params: *mut GLint,
) {
    if params.is_null() {
        return;
    }
    unsafe {
        *params = if pname == 0x8864 { 64 } else { 0 }; // GL_QUERY_COUNTER_BITS
    }
}

pub unsafe extern "system" fn res_get_query_indexed_iv(
    target: GLenum,
    _index: GLuint,
    pname: GLenum,
    params: *mut GLint,
) {
    unsafe { res_get_query_iv(target, pname, params) };
}

pub unsafe extern "system" fn res_get_booleani_v(
    _target: GLenum,
    _index: GLuint,
    data: *mut GLboolean,
) {
    if !data.is_null() {
        unsafe { *data = 0 };
    }
}

pub unsafe extern "system" fn res_get_fbo_attach_param_iv(
    _target_or_fbo: GLuint,
    _attachment: GLenum,
    pname: GLenum,
    params: *mut GLint,
) {
    if params.is_null() {
        return;
    }
    let val = match pname {
        0x8CD0 => 0x1702, // GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE -> GL_TEXTURE
        0x8210 => 0x2601, // GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING -> GL_LINEAR
        0x8211 => 0x8C17, // GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE -> GL_UNSIGNED_NORMALIZED
        0x8212 | 0x8213 | 0x8214 | 0x8215 | 0x8217 => 8, // R/G/B/A/Stencil size
        0x8216 => 24,     // DEPTH_SIZE
        _ => 0,
    };
    unsafe { *params = val };
}

pub unsafe extern "system" fn res_get_internalformat_iv(
    _target: GLenum,
    _internalformat: GLenum,
    pname: GLenum,
    count: GLsizei,
    params: *mut GLint,
) {
    if params.is_null() || count <= 0 {
        return;
    }
    let mut i = 0isize;
    while i < count as isize {
        unsafe { *params.offset(i) = 0 };
        i += 1;
    }
    let first = match pname {
        0x9380 => 1, // GL_NUM_SAMPLE_COUNTS
        0x80A9 => 4, // GL_SAMPLES
        0x826F => 1, // GL_INTERNALFORMAT_SUPPORTED
        _ => 0,
    };
    unsafe { *params = first };
}

pub unsafe extern "system" fn res_get_internalformat_i64v(
    _target: GLenum,
    _internalformat: GLenum,
    pname: GLenum,
    count: GLsizei,
    params: *mut i64,
) {
    if params.is_null() || count <= 0 {
        return;
    }
    let mut i = 0isize;
    while i < count as isize {
        unsafe { *params.offset(i) = 0 };
        i += 1;
    }
    let first = match pname {
        0x9380 => 1,
        0x80A9 => 4,
        0x826F => 1,
        _ => 0,
    };
    unsafe { *params = first };
}

pub unsafe extern "system" fn res_get_program_pipeline_iv(
    _pipeline: GLuint,
    pname: GLenum,
    params: *mut GLint,
) {
    if params.is_null() {
        return;
    }
    unsafe {
        *params = if pname == 0x8B83 { 1 } else { 0 }; // GL_VALIDATE_STATUS
    }
}

pub unsafe extern "system" fn res_get_shader_precision_format(
    _shadertype: GLenum,
    _precisiontype: GLenum,
    range: *mut GLint,
    precision: *mut GLint,
) {
    if !range.is_null() {
        unsafe {
            *range = 127;
            *range.add(1) = 127;
        }
    }
    if !precision.is_null() {
        unsafe { *precision = 23 };
    }
}

pub unsafe extern "system" fn res_get_uniform_indices(
    _program: GLuint,
    uniform_count: GLsizei,
    _uniform_names: *const *const u8,
    uniform_indices: *mut GLuint,
) {
    if uniform_indices.is_null() || uniform_count <= 0 {
        return;
    }
    let mut i = 0isize;
    while i < uniform_count as isize {
        unsafe { *uniform_indices.offset(i) = i as GLuint };
        i += 1;
    }
}

pub unsafe extern "system" fn res_get_attached_shaders(
    _program: GLuint,
    _max_count: GLsizei,
    count: *mut GLsizei,
    _shaders: *mut GLuint,
) {
    if !count.is_null() {
        unsafe { *count = 0 };
    }
}

pub unsafe extern "system" fn res_get_program_binary(
    _program: GLuint,
    _buf_size: GLsizei,
    length: *mut GLsizei,
    binary_format: *mut GLenum,
    _binary: *mut c_void,
) {
    if !length.is_null() {
        unsafe { *length = 0 };
    }
    if !binary_format.is_null() {
        unsafe { *binary_format = 0 };
    }
}

pub unsafe extern "system" fn res_get_active_var(
    _program: GLuint,
    _index: GLuint,
    buf_size: GLsizei,
    length: *mut GLsizei,
    size: *mut GLint,
    var_type: *mut GLenum,
    name: *mut u8,
) {
    if !length.is_null() {
        unsafe { *length = 0 };
    }
    if !size.is_null() {
        unsafe { *size = 1 };
    }
    if !var_type.is_null() {
        unsafe { *var_type = 0x1406 }; // GL_FLOAT
    }
    if !name.is_null() && buf_size > 0 {
        unsafe { *name = 0 };
    }
}

pub unsafe extern "system" fn res_get_str_4arg(
    _obj: GLuint,
    buf_size: GLsizei,
    length: *mut GLsizei,
    out: *mut u8,
) {
    if !length.is_null() {
        unsafe { *length = 0 };
    }
    if !out.is_null() && buf_size > 0 {
        unsafe { *out = 0 };
    }
}

pub unsafe extern "system" fn res_get_str_4arg_ptr(
    _ptr: *const c_void,
    buf_size: GLsizei,
    length: *mut GLsizei,
    out: *mut u8,
) {
    if !length.is_null() {
        unsafe { *length = 0 };
    }
    if !out.is_null() && buf_size > 0 {
        unsafe { *out = 0 };
    }
}

pub unsafe extern "system" fn res_get_str_5arg(
    _a: GLuint,
    _b: GLuint,
    buf_size: GLsizei,
    length: *mut GLsizei,
    out: *mut u8,
) {
    if !length.is_null() {
        unsafe { *length = 0 };
    }
    if !out.is_null() && buf_size > 0 {
        unsafe { *out = 0 };
    }
}

pub unsafe extern "system" fn res_get_str_6arg(
    _a: GLuint,
    _b: GLenum,
    _c: GLuint,
    buf_size: GLsizei,
    length: *mut GLsizei,
    out: *mut u8,
) {
    if !length.is_null() {
        unsafe { *length = 0 };
    }
    if !out.is_null() && buf_size > 0 {
        unsafe { *out = 0 };
    }
}

pub unsafe extern "system" fn res_get_active_uniforms_iv(
    _program: GLuint,
    uniform_count: GLsizei,
    _uniform_indices: *const GLuint,
    _pname: GLenum,
    params: *mut GLint,
) {
    if params.is_null() || uniform_count <= 0 {
        return;
    }
    let mut i = 0isize;
    while i < uniform_count as isize {
        unsafe { *params.offset(i) = 0 };
        i += 1;
    }
}

pub unsafe extern "system" fn res_get_program_resource_iv(
    _program: GLuint,
    _program_interface: GLenum,
    _index: GLuint,
    _prop_count: GLsizei,
    _props: *const GLenum,
    count: GLsizei,
    length: *mut GLsizei,
    params: *mut GLint,
) {
    if !length.is_null() {
        unsafe { *length = 0 };
    }
    if !params.is_null() && count > 0 {
        let mut i = 0isize;
        while i < count as isize {
            unsafe { *params.offset(i) = 0 };
            i += 1;
        }
    }
}

pub unsafe extern "system" fn res_out3_i32(_a: GLuint, _b: GLuint, out: *mut GLint) {
    if !out.is_null() {
        unsafe { *out = 0 };
    }
}

pub unsafe extern "system" fn res_out3_i64(_a: GLuint, _b: GLuint, out: *mut i64) {
    if !out.is_null() {
        unsafe { *out = 0 };
    }
}

pub unsafe extern "system" fn res_out3_f32(_a: GLuint, _b: GLuint, out: *mut f32) {
    if !out.is_null() {
        unsafe { *out = 0.0 };
    }
}

pub unsafe extern "system" fn res_out3_f64(_a: GLuint, _b: GLuint, out: *mut f64) {
    if !out.is_null() {
        unsafe { *out = 0.0 };
    }
}

pub unsafe extern "system" fn res_out4_i32(_a: GLuint, _b: GLuint, _c: GLuint, out: *mut GLint) {
    if !out.is_null() {
        unsafe { *out = 0 };
    }
}

pub unsafe extern "system" fn res_out4_i64(_a: GLuint, _b: GLuint, _c: GLuint, out: *mut i64) {
    if !out.is_null() {
        unsafe { *out = 0 };
    }
}

pub unsafe extern "system" fn res_out4_f32(_a: GLuint, _b: GLuint, _c: GLuint, out: *mut f32) {
    if !out.is_null() {
        unsafe { *out = 0.0 };
    }
}

pub unsafe extern "system" fn res_out4_f64(_a: GLuint, _b: GLuint, _c: GLuint, out: *mut f64) {
    if !out.is_null() {
        unsafe { *out = 0.0 };
    }
}

pub unsafe extern "system" fn res_get_texture_parameter_iv(
    texture: GLuint,
    pname: GLenum,
    params: *mut GLint,
) {
    unsafe { gcl_gl_get_texture_parameter_iv_dsa(texture, pname, params) };
}

pub unsafe extern "system" fn res_get_texture_parameter_fv(
    texture: GLuint,
    pname: GLenum,
    params: *mut f32,
) {
    if params.is_null() {
        return;
    }
    let mut v: GLint = 0;
    unsafe { gcl_gl_get_texture_parameter_iv_dsa(texture, pname, &mut v) };
    unsafe { *params = v as f32 };
}
