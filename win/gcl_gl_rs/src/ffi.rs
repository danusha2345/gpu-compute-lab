//! C FFI surface exported by `gcl_gl_rs.lib` for `win/gcl_gl/gcl_gl_icd.c`.

use crate::dispatch::lookup_proc_id;
use crate::extensions::WGL_EXTENSIONS_STR;
use crate::glsl_to_ptx::{GclGlComputeMetadata, translate_glsl_compute_to_ptx};
use crate::pixel_format::{
    choose_pixel_format_arb, describe_pixel_format, get_pixel_format_attrib_iv,
};
use crate::resolve_procs::{ResolveTarget, lookup_resolve_proc, rust_stub_ptr};
use crate::state::{GLOBAL_GL, GlState};
use crate::tex_meta::{
    GclGlRboMeta, GclGlTexMeta, eval_rbo_param, eval_tex_level_param, eval_tex_obj_param,
    internal_format_bpp, normalize_internal_format, proxy_tex_target_to_slot,
    rust_compat_internal_format, rust_compat_pixel_format, rust_compat_pixel_type,
    tex_binding_pname_to_slot, tex_target_to_slot,
};
use crate::types::{
    GL_FALSE, GLbitfield, GLboolean, GLenum, GLint, GLsizei, GLuint, PixelFormatDescriptor,
};
use crate::wgl_attr::{
    wgl_choose_pixel_format_with_fallback, wgl_get_pixel_format_attrib_fv_fallback,
    wgl_get_pixel_format_attrib_iv_fallback,
};

unsafe fn cstr_bytes<'a>(ptr: *const u8, max_len: usize) -> Option<&'a [u8]> {
    if ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    while len < max_len {
        let b = unsafe { *ptr.add(len) };
        if b == 0 {
            break;
        }
        len += 1;
    }
    Some(unsafe { core::slice::from_raw_parts(ptr, len) })
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

// ---- ICD Entrypoint Backing Functions ----

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_validate_version(ul_version: u32) -> i32 {
    if GlState::validate_version(ul_version) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_set_renderer(name_cstr: *const u8) {
    if let Some(bytes) = unsafe { cstr_bytes(name_cstr, 127) } {
        GLOBAL_GL.with_lock(|st| st.set_renderer_name(bytes));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_describe_pixel_format(
    i_pixel_format: i32,
    n_bytes: u32,
    ppfd: *mut PixelFormatDescriptor,
) -> i32 {
    let opt = if ppfd.is_null() {
        None
    } else {
        Some(unsafe { &mut *ppfd })
    };
    describe_pixel_format(i_pixel_format, n_bytes, opt)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_set_pixel_format(hdc: u64, i_pixel_format: i32) -> i32 {
    GLOBAL_GL.with_lock(|st| if st.set_pixel_format(hdc, i_pixel_format) { 1 } else { 0 })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_create_context(hdc: u64) -> u64 {
    GLOBAL_GL.with_lock(|st| st.create_layer_context(hdc, 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_create_layer_context(hdc: u64, layer_plane: i32) -> u64 {
    GLOBAL_GL.with_lock(|st| st.create_layer_context(hdc, layer_plane))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_create_context_attribs(
    hdc: u64,
    share_ctx: u64,
    attrib_list: *const i32,
) -> u64 {
    let slice = if attrib_list.is_null() {
        &[][..]
    } else {
        let mut len = 0usize;
        while len < 64 {
            let k = unsafe { *attrib_list.add(len) };
            len += 1;
            if k == 0 {
                break;
            }
            len += 1;
        }
        unsafe { core::slice::from_raw_parts(attrib_list, len) }
    };
    GLOBAL_GL.with_lock(|st| st.create_context_attribs(hdc, share_ctx, slice))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_delete_context(dhglrc: u64) -> i32 {
    GLOBAL_GL.with_lock(|st| if st.delete_context(dhglrc) { 1 } else { 0 })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_set_context(hdc: u64, dhglrc: u64) -> i32 {
    GLOBAL_GL.with_lock(|st| if st.set_context(hdc, dhglrc) { 1 } else { 0 })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_release_context(dhglrc: u64) -> i32 {
    GLOBAL_GL.with_lock(|st| if st.release_context(dhglrc) { 1 } else { 0 })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_swap_buffers(hdc: u64) -> i32 {
    GLOBAL_GL.with_lock(|st| if st.swap_buffers(hdc) { 1 } else { 0 })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_copy_context(src: u64, dst: u64, mask: u32) -> i32 {
    GLOBAL_GL.with_lock(|st| if st.copy_context(src, dst, mask) { 1 } else { 0 })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_share_lists(h1: u64, h2: u64) -> i32 {
    GLOBAL_GL.with_lock(|st| if st.share_lists(h1, h2) { 1 } else { 0 })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_lookup_proc_id(name_cstr: *const u8) -> i32 {
    let Some(bytes) = (unsafe { cstr_bytes(name_cstr, 128) }) else {
        return -1;
    };
    lookup_proc_id(bytes).map(|id| id as i32).unwrap_or(-1)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_choose_pixel_format_arb(
    pi_attrib_list: *const i32,
    n_max_formats: u32,
    pi_formats: *mut i32,
    pn_num_formats: *mut u32,
) -> i32 {
    if pi_formats.is_null() || pn_num_formats.is_null() || n_max_formats == 0 {
        return 0;
    }
    let attribs = if pi_attrib_list.is_null() {
        &[][..]
    } else {
        let mut len = 0usize;
        while len < 128 {
            let k = unsafe { *pi_attrib_list.add(len) };
            len += 1;
            if k == 0 {
                break;
            }
            len += 1;
        }
        unsafe { core::slice::from_raw_parts(pi_attrib_list, len) }
    };
    let out = unsafe { core::slice::from_raw_parts_mut(pi_formats, n_max_formats as usize) };
    let n = choose_pixel_format_arb(attribs, out);
    unsafe {
        *pn_num_formats = n as u32;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_pixel_format_attrib_iv(
    i_pixel_format: i32,
    n_attributes: u32,
    pi_attributes: *const i32,
    pi_values: *mut i32,
) -> i32 {
    if pi_attributes.is_null() || pi_values.is_null() || n_attributes == 0 {
        return 0;
    }
    let attrs = unsafe { core::slice::from_raw_parts(pi_attributes, n_attributes as usize) };
    let vals = unsafe { core::slice::from_raw_parts_mut(pi_values, n_attributes as usize) };
    if get_pixel_format_attrib_iv(i_pixel_format, attrs, vals) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_get_wgl_extensions_string() -> *const u8 {
    WGL_EXTENSIONS_STR.as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_swap_interval_ext(interval: i32) -> i32 {
    GLOBAL_GL.with_lock(|st| if st.set_swap_interval(interval) { 1 } else { 0 })
}

// ---- OpenGL 4.5 State & Object FFI ----

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_get_string(name: GLenum) -> *const u8 {
    GLOBAL_GL.with_lock(|st| st.get_string(name))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_get_stringi(name: GLenum, index: GLuint) -> *const u8 {
    GLOBAL_GL.with_lock(|st| st.get_stringi(name, index))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_integerv(pname: GLenum, data: *mut GLint) {
    if data.is_null() {
        return;
    }
    let max_out = if pname == crate::types::GL_VIEWPORT {
        4
    } else if pname == crate::types::GL_POLYGON_MODE {
        2
    } else {
        1
    };
    let out = unsafe { core::slice::from_raw_parts_mut(data, max_out) };
    GLOBAL_GL.with_lock(|st| {
        st.get_integerv(pname, out);
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_booleanv(pname: GLenum, data: *mut GLboolean) {
    if data.is_null() {
        return;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(data, 1) };
    GLOBAL_GL.with_lock(|st| {
        st.get_booleanv(pname, out);
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_floatv(pname: GLenum, data: *mut f32) {
    if data.is_null() {
        return;
    }
    let max_out = if pname == crate::types::GL_VIEWPORT { 4 } else { 1 };
    let out = unsafe { core::slice::from_raw_parts_mut(data, max_out) };
    GLOBAL_GL.with_lock(|st| {
        st.get_floatv(pname, out);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_enable(cap: GLenum) {
    GLOBAL_GL.with_lock(|st| st.enable(cap));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_disable(cap: GLenum) {
    GLOBAL_GL.with_lock(|st| st.disable(cap));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_is_enabled(cap: GLenum) -> GLboolean {
    GLOBAL_GL.with_lock(|st| st.is_enabled(cap))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_light_model_i(pname: GLenum, param: GLint) {
    GLOBAL_GL.with_lock(|st| st.light_model_i(pname, param));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_light_model_f(pname: GLenum, param: f32) {
    GLOBAL_GL.with_lock(|st| st.light_model_f(pname, param));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_polygon_mode(face: GLenum, mode: GLenum) {
    GLOBAL_GL.with_lock(|st| st.polygon_mode(face, mode));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_line_width(width: f32) {
    GLOBAL_GL.with_lock(|st| st.line_width(width));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_hint(target: GLenum, mode: GLenum) {
    GLOBAL_GL.with_lock(|st| st.hint(target, mode));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_get_error() -> GLenum {
    GLOBAL_GL.with_lock(|st| st.get_error())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_gen_vertex_arrays(n: GLsizei, arrays: *mut GLuint) {
    if n <= 0 || arrays.is_null() {
        return;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(arrays, n as usize) };
    GLOBAL_GL.with_lock(|st| st.gen_vertex_arrays(out));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_bind_vertex_array(array: GLuint) {
    GLOBAL_GL.with_lock(|st| st.bind_vertex_array(array));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_delete_vertex_arrays(n: GLsizei, arrays: *const GLuint) {
    if n <= 0 || arrays.is_null() {
        return;
    }
    let slice = unsafe { core::slice::from_raw_parts(arrays, n as usize) };
    GLOBAL_GL.with_lock(|st| st.delete_vertex_arrays(slice));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_is_vertex_array(array: GLuint) -> GLboolean {
    GLOBAL_GL.with_lock(|st| st.is_vertex_array(array))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_gen_buffers(n: GLsizei, buffers: *mut GLuint) {
    if n <= 0 || buffers.is_null() {
        return;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(buffers, n as usize) };
    GLOBAL_GL.with_lock(|st| st.gen_buffers(out, false));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_create_buffers(n: GLsizei, buffers: *mut GLuint) {
    if n <= 0 || buffers.is_null() {
        return;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(buffers, n as usize) };
    GLOBAL_GL.with_lock(|st| st.gen_buffers(out, true));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_bind_buffer(target: GLenum, buffer: GLuint) {
    GLOBAL_GL.with_lock(|st| st.bind_buffer(target, buffer));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_bind_buffer_base(target: GLenum, index: GLuint, buffer: GLuint) -> i32 {
    GLOBAL_GL.with_lock(|st| if st.bind_buffer_base(target, index, buffer) { 1 } else { 0 })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_get_ssbo_binding(index: GLuint) -> GLuint {
    GLOBAL_GL.with_lock(|st| st.bound_ssbo_at(index as usize))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_buffer_data(target: GLenum, size: isize, usage: GLenum) -> GLuint {
    GLOBAL_GL.with_lock(|st| st.buffer_data(target, size, usage).unwrap_or(0))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_buffer_sub_data(target: GLenum, offset: isize, size: isize) -> GLuint {
    GLOBAL_GL.with_lock(|st| st.buffer_sub_data(target, offset, size).unwrap_or(0))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_get_buffer_sub_data(target: GLenum, offset: isize, size: isize) -> GLuint {
    GLOBAL_GL.with_lock(|st| st.get_buffer_sub_data(target, offset, size).unwrap_or(0))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_buffer_storage(target: GLenum, size: isize, flags: GLenum) -> GLuint {
    GLOBAL_GL.with_lock(|st| st.buffer_storage(target, size, flags).unwrap_or(0))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_named_buffer_storage(
    buffer: GLuint,
    size: isize,
    flags: GLenum,
) -> GLuint {
    GLOBAL_GL.with_lock(|st| st.named_buffer_storage(buffer, size, flags).unwrap_or(0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_delete_buffers(n: GLsizei, buffers: *const GLuint) {
    if n <= 0 || buffers.is_null() {
        return;
    }
    let slice = unsafe { core::slice::from_raw_parts(buffers, n as usize) };
    GLOBAL_GL.with_lock(|st| st.delete_buffers(slice));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_is_buffer(buffer: GLuint) -> GLboolean {
    GLOBAL_GL.with_lock(|st| st.is_buffer(buffer))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_gen_textures(n: GLsizei, textures: *mut GLuint) {
    if n <= 0 || textures.is_null() {
        return;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(textures, n as usize) };
    GLOBAL_GL.with_lock(|st| st.gen_textures(out, 0));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_create_textures(target: GLenum, n: GLsizei, textures: *mut GLuint) {
    if n <= 0 || textures.is_null() {
        return;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(textures, n as usize) };
    GLOBAL_GL.with_lock(|st| st.gen_textures(out, target));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_bind_texture(target: GLenum, texture: GLuint) {
    GLOBAL_GL.with_lock(|st| st.bind_texture(target, texture));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_tex_image_2d(
    target: GLenum,
    level: GLint,
    internal_format: GLenum,
    width: GLsizei,
    height: GLsizei,
    border: GLint,
    format: GLenum,
    pixel_type: GLenum,
) -> i32 {
    GLOBAL_GL.with_lock(|st| {
        if st.tex_image_2d(
            target,
            level,
            internal_format,
            width,
            height,
            border,
            format,
            pixel_type,
        ) {
            1
        } else {
            0
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_tex_sub_image_2d(
    target: GLenum,
    level: GLint,
    xoffset: GLint,
    yoffset: GLint,
    width: GLsizei,
    height: GLsizei,
    format: GLenum,
    pixel_type: GLenum,
) -> i32 {
    GLOBAL_GL.with_lock(|st| {
        if st.tex_sub_image_2d(
            target, level, xoffset, yoffset, width, height, format, pixel_type,
        ) {
            1
        } else {
            0
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_get_bound_texture_2d() -> GLuint {
    GLOBAL_GL.with_lock(|st| st.bound_texture_2d())
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_get_tex_image(
    target: GLenum,
    level: GLint,
    format: GLenum,
    pixel_type: GLenum,
) -> GLuint {
    GLOBAL_GL.with_lock(|st| st.get_tex_image(target, level, format, pixel_type).unwrap_or(0))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_tex_storage_2d(
    target: GLenum,
    levels: GLsizei,
    internal_format: GLenum,
    width: GLsizei,
    height: GLsizei,
    samples: GLsizei,
) {
    GLOBAL_GL.with_lock(|st| {
        st.tex_storage_2d(target, levels, internal_format, width, height, samples)
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_create_memory_objects_ext(
    n: GLsizei,
    memory_objects: *mut GLuint,
) {
    if n <= 0 || memory_objects.is_null() {
        return;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(memory_objects, n as usize) };
    GLOBAL_GL.with_lock(|st| st.create_memory_objects_ext(out));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_delete_memory_objects_ext(
    n: GLsizei,
    memory_objects: *const GLuint,
) {
    if n <= 0 || memory_objects.is_null() {
        return;
    }
    let slice = unsafe { core::slice::from_raw_parts(memory_objects, n as usize) };
    GLOBAL_GL.with_lock(|st| st.delete_memory_objects_ext(slice));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_is_memory_object_ext(memory: GLuint) -> GLboolean {
    GLOBAL_GL.with_lock(|st| st.is_memory_object_ext(memory))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_import_memory_win32_handle_ext(
    memory: GLuint,
    size: u64,
    handle_type: GLenum,
    handle: u64,
) -> i32 {
    GLOBAL_GL.with_lock(|st| {
        if st.import_memory_win32_handle_ext(memory, size, handle_type, handle) {
            1
        } else {
            0
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_buffer_storage_mem_ext(
    target: GLenum,
    size: isize,
    memory: GLuint,
    offset: u64,
) -> GLuint {
    GLOBAL_GL.with_lock(|st| {
        st.buffer_storage_mem_ext(target, size, memory, offset)
            .unwrap_or(0)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_tex_storage_mem_2d_ext(
    target: GLenum,
    levels: GLsizei,
    internal_format: GLenum,
    width: GLsizei,
    height: GLsizei,
    memory: GLuint,
    offset: u64,
) -> i32 {
    GLOBAL_GL.with_lock(|st| {
        if st.tex_storage_mem_2d_ext(
            target,
            levels,
            internal_format,
            width,
            height,
            memory,
            offset,
        ) {
            1
        } else {
            0
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_delete_textures(n: GLsizei, textures: *const GLuint) {
    if n <= 0 || textures.is_null() {
        return;
    }
    let slice = unsafe { core::slice::from_raw_parts(textures, n as usize) };
    GLOBAL_GL.with_lock(|st| st.delete_textures(slice));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_is_texture(texture: GLuint) -> GLboolean {
    GLOBAL_GL.with_lock(|st| st.is_texture(texture))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_gen_renderbuffers(n: GLsizei, rbos: *mut GLuint) {
    if n <= 0 || rbos.is_null() {
        return;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(rbos, n as usize) };
    GLOBAL_GL.with_lock(|st| st.gen_renderbuffers(out));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_bind_renderbuffer(target: GLenum, rbo: GLuint) {
    GLOBAL_GL.with_lock(|st| st.bind_renderbuffer(target, rbo));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_renderbuffer_storage(
    target: GLenum,
    samples: GLsizei,
    internal_format: GLenum,
    width: GLsizei,
    height: GLsizei,
) {
    GLOBAL_GL.with_lock(|st| {
        st.renderbuffer_storage(target, samples, internal_format, width, height)
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_delete_renderbuffers(n: GLsizei, rbos: *const GLuint) {
    if n <= 0 || rbos.is_null() {
        return;
    }
    let slice = unsafe { core::slice::from_raw_parts(rbos, n as usize) };
    GLOBAL_GL.with_lock(|st| st.delete_renderbuffers(slice));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_is_renderbuffer(rbo: GLuint) -> GLboolean {
    GLOBAL_GL.with_lock(|st| st.is_renderbuffer(rbo))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_gen_framebuffers(n: GLsizei, fbos: *mut GLuint) {
    if n <= 0 || fbos.is_null() {
        return;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(fbos, n as usize) };
    GLOBAL_GL.with_lock(|st| st.gen_framebuffers(out));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_bind_framebuffer(target: GLenum, fbo: GLuint) {
    GLOBAL_GL.with_lock(|st| st.bind_framebuffer(target, fbo));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_framebuffer_attach(
    target: GLenum,
    attachment: GLenum,
    obj_id: GLuint,
) {
    GLOBAL_GL.with_lock(|st| st.framebuffer_attach(target, attachment, obj_id));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_check_framebuffer_status(target: GLenum) -> GLenum {
    GLOBAL_GL.with_lock(|st| st.check_framebuffer_status(target))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_delete_framebuffers(n: GLsizei, fbos: *const GLuint) {
    if n <= 0 || fbos.is_null() {
        return;
    }
    let slice = unsafe { core::slice::from_raw_parts(fbos, n as usize) };
    GLOBAL_GL.with_lock(|st| st.delete_framebuffers(slice));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_is_framebuffer(fbo: GLuint) -> GLboolean {
    GLOBAL_GL.with_lock(|st| st.is_framebuffer(fbo))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_create_shader(shader_type: GLenum) -> GLuint {
    GLOBAL_GL.with_lock(|st| st.create_shader(shader_type))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_shader_source(
    shader: GLuint,
    count: GLsizei,
    string_ptrs: *const *const u8,
    lengths: *const GLint,
) {
    if count <= 0 || string_ptrs.is_null() {
        return;
    }
    let mut total_len = 0usize;
    let mut has_err = false;
    let mut i = 0isize;
    while i < count as isize {
        let sptr = unsafe { *string_ptrs.offset(i) };
        if !sptr.is_null() {
            let len = if !lengths.is_null() {
                let l = unsafe { *lengths.offset(i) };
                if l >= 0 {
                    l as usize
                } else {
                    unsafe { cstr_bytes(sptr, 65536) }.map(|b| b.len()).unwrap_or(0)
                }
            } else {
                unsafe { cstr_bytes(sptr, 65536) }.map(|b| b.len()).unwrap_or(0)
            };
            let slice = unsafe { core::slice::from_raw_parts(sptr, len) };
            if contains_subslice(slice, b"#error") {
                has_err = true;
            }
            total_len = total_len.saturating_add(len);
        }
        i += 1;
    }
    GLOBAL_GL.with_lock(|st| st.shader_source(shader, total_len, has_err));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_compile_shader(shader: GLuint) {
    GLOBAL_GL.with_lock(|st| st.compile_shader(shader));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_shaderiv(shader: GLuint, pname: GLenum, params: *mut GLint) {
    if params.is_null() {
        return;
    }
    GLOBAL_GL.with_lock(|st| {
        if let Some(v) = st.get_shaderiv(shader, pname) {
            unsafe {
                *params = v;
            }
        }
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_shader_info_log(
    shader: GLuint,
    max_length: GLsizei,
    length: *mut GLsizei,
    info_log: *mut u8,
) {
    if max_length <= 0 || info_log.is_null() {
        return;
    }
    let msg = GLOBAL_GL.with_lock(|st| st.get_shader_info_log(shader));
    let copy_len = (msg.len().saturating_sub(1)).min((max_length - 1) as usize);
    unsafe {
        core::ptr::copy_nonoverlapping(msg.as_ptr(), info_log, copy_len);
        *info_log.add(copy_len) = 0;
        if !length.is_null() {
            *length = copy_len as GLsizei;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_delete_shader(shader: GLuint) {
    GLOBAL_GL.with_lock(|st| st.delete_shader(shader));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_is_shader(shader: GLuint) -> GLboolean {
    GLOBAL_GL.with_lock(|st| st.is_shader(shader))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_create_program() -> GLuint {
    GLOBAL_GL.with_lock(|st| st.create_program())
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_attach_shader(program: GLuint, shader: GLuint) {
    GLOBAL_GL.with_lock(|st| st.attach_shader(program, shader));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_detach_shader(program: GLuint, shader: GLuint) {
    GLOBAL_GL.with_lock(|st| st.detach_shader(program, shader));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_link_program(program: GLuint) {
    GLOBAL_GL.with_lock(|st| st.link_program(program));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_programiv(
    program: GLuint,
    pname: GLenum,
    params: *mut GLint,
) {
    if params.is_null() {
        return;
    }
    GLOBAL_GL.with_lock(|st| {
        if let Some(v) = st.get_programiv(program, pname) {
            unsafe {
                *params = v;
            }
        }
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_program_info_log(
    program: GLuint,
    max_length: GLsizei,
    length: *mut GLsizei,
    info_log: *mut u8,
) {
    if max_length <= 0 || info_log.is_null() {
        return;
    }
    let msg = GLOBAL_GL.with_lock(|st| st.get_program_info_log(program));
    let copy_len = (msg.len().saturating_sub(1)).min((max_length - 1) as usize);
    unsafe {
        core::ptr::copy_nonoverlapping(msg.as_ptr(), info_log, copy_len);
        *info_log.add(copy_len) = 0;
        if !length.is_null() {
            *length = copy_len as GLsizei;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_use_program(program: GLuint) {
    GLOBAL_GL.with_lock(|st| st.use_program(program));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_delete_program(program: GLuint) {
    GLOBAL_GL.with_lock(|st| st.delete_program(program));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_is_program(program: GLuint) -> GLboolean {
    GLOBAL_GL.with_lock(|st| st.is_program(program))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_viewport(x: GLint, y: GLint, width: GLsizei, height: GLsizei) {
    GLOBAL_GL.with_lock(|st| st.viewport(x, y, width, height));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_clear_color(r: f32, g: f32, b: f32, a: f32) {
    GLOBAL_GL.with_lock(|st| st.clear_color(r, g, b, a));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_clear_depth(depth: f64) {
    GLOBAL_GL.with_lock(|st| st.clear_depth(depth));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_record_draw() {
    GLOBAL_GL.with_lock(|st| st.record_draw());
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_get_draw_fbo() -> GLuint {
    GLOBAL_GL.with_lock(|st| st.bound_draw_fbo())
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_get_read_fbo() -> GLuint {
    GLOBAL_GL.with_lock(|st| st.bound_read_fbo())
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_get_fbo_color0(fbo: GLuint) -> GLuint {
    GLOBAL_GL.with_lock(|st| st.fbo_color0_attachment(fbo))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_get_bound_array_buffer() -> GLuint {
    GLOBAL_GL.with_lock(|st| st.bound_array_buffer())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_viewport(out_vp: *mut GLint) {
    if out_vp.is_null() {
        return;
    }
    let vp = GLOBAL_GL.with_lock(|st| st.get_viewport());
    unsafe {
        *out_vp.add(0) = vp[0];
        *out_vp.add(1) = vp[1];
        *out_vp.add(2) = vp[2];
        *out_vp.add(3) = vp[3];
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_clear_rgba8(
    mask: GLbitfield,
    fb_ptr: *mut u8,
    fb_len: usize,
    fb_w: u32,
    fb_h: u32,
) -> i32 {
    let fb = if !fb_ptr.is_null() && fb_len > 0 && fb_w > 0 && fb_h > 0 {
        Some((unsafe { core::slice::from_raw_parts_mut(fb_ptr, fb_len) }, fb_w, fb_h))
    } else {
        None
    };
    GLOBAL_GL.with_lock(|st| if st.clear_into(mask, fb) { 1 } else { 0 })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_draw_arrays_rgba8(
    mode: GLenum,
    first: GLint,
    count: GLsizei,
    vbo_ptr: *const u8,
    vbo_len: usize,
    fb_ptr: *mut u8,
    fb_len: usize,
    fb_w: u32,
    fb_h: u32,
) -> i32 {
    let vbo = if !vbo_ptr.is_null() && vbo_len > 0 {
        Some(unsafe { core::slice::from_raw_parts(vbo_ptr, vbo_len) })
    } else {
        None
    };
    let fb = if !fb_ptr.is_null() && fb_len > 0 && fb_w > 0 && fb_h > 0 {
        Some((unsafe { core::slice::from_raw_parts_mut(fb_ptr, fb_len) }, fb_w, fb_h))
    } else {
        None
    };
    GLOBAL_GL.with_lock(|st| {
        if st.draw_arrays_into(mode, first, count, vbo, fb) {
            1
        } else {
            0
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_read_pixels_rgba8(
    x: GLint,
    y: GLint,
    width: GLsizei,
    height: GLsizei,
    format: GLenum,
    pixel_type: GLenum,
    fb_ptr: *const u8,
    fb_len: usize,
    fb_w: u32,
    fb_h: u32,
    out_ptr: *mut u8,
    out_len: usize,
) -> i32 {
    if out_ptr.is_null() && width > 0 && height > 0 {
        return 0;
    }
    let fb = if !fb_ptr.is_null() && fb_len > 0 && fb_w > 0 && fb_h > 0 {
        Some((unsafe { core::slice::from_raw_parts(fb_ptr, fb_len) }, fb_w, fb_h))
    } else {
        None
    };
    let out = if !out_ptr.is_null() && out_len > 0 {
        unsafe { core::slice::from_raw_parts_mut(out_ptr, out_len) }
    } else {
        &mut [][..]
    };
    GLOBAL_GL.with_lock(|st| {
        if st.read_pixels_from(x, y, width, height, format, pixel_type, fb, out) {
            1
        } else {
            0
        }
    })
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn gcl_gl_blit_framebuffer_rgba8(
    sx0: GLint,
    sy0: GLint,
    sx1: GLint,
    sy1: GLint,
    dx0: GLint,
    dy0: GLint,
    dx1: GLint,
    dy1: GLint,
    mask: GLbitfield,
    filter: GLenum,
    src_ptr: *const u8,
    src_len: usize,
    src_w: u32,
    src_h: u32,
    dst_ptr: *mut u8,
    dst_len: usize,
    dst_w: u32,
    dst_h: u32,
) -> i32 {
    let src_fb = if !src_ptr.is_null() && src_len > 0 && src_w > 0 && src_h > 0 {
        Some((unsafe { core::slice::from_raw_parts(src_ptr, src_len) }, src_w, src_h))
    } else {
        None
    };
    let dst_fb = if !dst_ptr.is_null() && dst_len > 0 && dst_w > 0 && dst_h > 0 {
        Some((unsafe { core::slice::from_raw_parts_mut(dst_ptr, dst_len) }, dst_w, dst_h))
    } else {
        None
    };
    GLOBAL_GL.with_lock(|st| {
        if st.blit_framebuffer_into(
            sx0, sy0, sx1, sy1, dx0, dy0, dx1, dy1, mask, filter, src_fb, dst_fb,
        ) {
            1
        } else {
            0
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_dispatch_compute(gx: GLuint, gy: GLuint, gz: GLuint) -> GLuint {
    GLOBAL_GL.with_lock(|st| st.dispatch_compute(gx, gy, gz).unwrap_or(0))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_memory_barrier(barriers: GLbitfield) {
    GLOBAL_GL.with_lock(|st| st.memory_barrier(barriers));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_translate_compute_to_ptx(
    glsl_ptr: *const u8,
    glsl_len: usize,
    ptx_out: *mut u8,
    ptx_cap: usize,
    out_len: *mut usize,
    out_meta: *mut GclGlComputeMetadata,
) -> i32 {
    if glsl_ptr.is_null() || ptx_out.is_null() || glsl_len == 0 || ptx_cap < 64 {
        return 0;
    }
    let glsl = unsafe { core::slice::from_raw_parts(glsl_ptr, glsl_len) };
    let out_buf = unsafe { core::slice::from_raw_parts_mut(ptx_out, ptx_cap) };
    match translate_glsl_compute_to_ptx(glsl, out_buf) {
        Ok((written, meta)) => {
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
        Err(_) => 0,
    }
}

// ---- Wave 41: Texture/Renderbuffer Metadata & WGL Pixel-Format Attribute FFI ----

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_tex_target_to_slot(target: GLenum, allow_cube_faces: i32) -> i32 {
    tex_target_to_slot(target, allow_cube_faces != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_proxy_tex_target_to_slot(target: GLenum) -> i32 {
    proxy_tex_target_to_slot(target)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_tex_binding_pname_to_slot(pname: GLenum) -> i32 {
    tex_binding_pname_to_slot(pname)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_normalize_internal_format(internal_format: GLenum) -> GLenum {
    normalize_internal_format(internal_format)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_rust_compat_internal_format(norm_ifmt: GLenum) -> GLenum {
    rust_compat_internal_format(norm_ifmt)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_rust_compat_pixel_format(format: GLenum) -> GLenum {
    rust_compat_pixel_format(format)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_rust_compat_pixel_type(pixel_type: GLenum) -> GLenum {
    rust_compat_pixel_type(pixel_type)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_internal_format_bpp(norm_ifmt: GLenum) -> u32 {
    internal_format_bpp(norm_ifmt)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_eval_tex_level_param(
    meta: *const GclGlTexMeta,
    level: GLint,
    pname: GLenum,
) -> GLint {
    let opt = if meta.is_null() {
        None
    } else {
        Some(unsafe { &*meta })
    };
    eval_tex_level_param(opt, level, pname)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_eval_tex_obj_param(
    meta: *const GclGlTexMeta,
    pname: GLenum,
) -> GLint {
    let opt = if meta.is_null() {
        None
    } else {
        Some(unsafe { &*meta })
    };
    eval_tex_obj_param(opt, pname)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_eval_rbo_param(
    meta: *const GclGlRboMeta,
    pname: GLenum,
) -> GLint {
    let opt = if meta.is_null() {
        None
    } else {
        Some(unsafe { &*meta })
    };
    eval_rbo_param(opt, pname)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_wgl_choose_pixel_format_arb(
    pi_attrib_list: *const i32,
    n_max_formats: u32,
    pi_formats: *mut i32,
    pn_num_formats: *mut u32,
) -> i32 {
    let attribs = if pi_attrib_list.is_null() {
        None
    } else {
        let mut len = 0usize;
        while len < 128 {
            let k = unsafe { *pi_attrib_list.add(len) };
            len += 1;
            if k == 0 {
                break;
            }
            len += 1;
        }
        Some(unsafe { core::slice::from_raw_parts(pi_attrib_list, len) })
    };
    let out = if pi_formats.is_null() || n_max_formats == 0 {
        None
    } else {
        Some(unsafe { core::slice::from_raw_parts_mut(pi_formats, n_max_formats as usize) })
    };
    let count = wgl_choose_pixel_format_with_fallback(attribs, out);
    if !pn_num_formats.is_null() {
        unsafe {
            *pn_num_formats = count;
        }
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_wgl_get_pixel_format_attrib_iv(
    i_pixel_format: i32,
    n_attributes: u32,
    pi_attributes: *const i32,
    pi_values: *mut i32,
) -> i32 {
    if n_attributes == 0 {
        return 1;
    }
    if pi_attributes.is_null() || pi_values.is_null() {
        return 0;
    }
    let attrs = unsafe { core::slice::from_raw_parts(pi_attributes, n_attributes as usize) };
    let vals = unsafe { core::slice::from_raw_parts_mut(pi_values, n_attributes as usize) };
    if wgl_get_pixel_format_attrib_iv_fallback(i_pixel_format, attrs, vals) {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_wgl_get_pixel_format_attrib_fv(
    i_pixel_format: i32,
    n_attributes: u32,
    pi_attributes: *const i32,
    pf_values: *mut f32,
) -> i32 {
    if n_attributes == 0 {
        return 1;
    }
    if pi_attributes.is_null() || pf_values.is_null() {
        return 0;
    }
    let attrs = unsafe { core::slice::from_raw_parts(pi_attributes, n_attributes as usize) };
    let vals = unsafe { core::slice::from_raw_parts_mut(pf_values, n_attributes as usize) };
    if wgl_get_pixel_format_attrib_fv_fallback(i_pixel_format, attrs, vals) {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_lookup_resolve_proc_rs(
    name_cstr: *const u8,
    out_c_id: *mut i32,
) -> *const core::ffi::c_void {
    if !out_c_id.is_null() {
        unsafe { *out_c_id = -1 };
    }
    let Some(bytes) = (unsafe { cstr_bytes(name_cstr, 128) }) else {
        return core::ptr::null();
    };
    match lookup_resolve_proc(bytes) {
        Some(ResolveTarget::Rust(rid)) => rust_stub_ptr(rid),
        Some(ResolveTarget::C(cid)) => {
            if !out_c_id.is_null() {
                unsafe { *out_c_id = cid as i32 };
            }
            core::ptr::null()
        }
        None => core::ptr::null(),
    }
}

// Keep unused import lint clean in no_std builds
#[allow(dead_code)]
const _FFI_BOOL_CHECK: GLboolean = GL_FALSE;
