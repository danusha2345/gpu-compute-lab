//! OpenGL 4.5 Core + Compatibility and WGL extension tables.

/// NUL-terminated OpenGL extension strings returned by `glGetStringi(GL_EXTENSIONS, index)`.
pub const GL_EXTENSIONS_LIST: &[&[u8]] = &[
    b"GL_ARB_direct_state_access\0",
    b"GL_ARB_shader_storage_buffer_object\0",
    b"GL_ARB_compute_shader\0",
    b"GL_EXT_memory_object\0",
    b"GL_EXT_memory_object_win32\0",
    b"GL_EXT_semaphore\0",
    b"GL_EXT_semaphore_win32\0",
    b"GL_ARB_buffer_storage\0",
    b"GL_ARB_vertex_array_object\0",
    b"GL_ARB_framebuffer_object\0",
    b"GL_ARB_framebuffer_sRGB\0",
    b"GL_ARB_texture_storage\0",
    b"GL_ARB_texture_storage_multisample\0",
    b"GL_ARB_texture_float\0",
    b"GL_ARB_color_buffer_float\0",
    b"GL_ARB_depth_buffer_float\0",
    b"GL_ARB_sync\0",
    b"GL_ARB_uniform_buffer_object\0",
    b"GL_ARB_separate_shader_objects\0",
    b"GL_ARB_explicit_attrib_location\0",
    b"GL_ARB_explicit_uniform_location\0",
    b"GL_ARB_multi_draw_indirect\0",
    b"GL_ARB_program_interface_query\0",
    b"GL_ARB_shading_language_420pack\0",
    b"GL_ARB_clip_control\0",
    b"GL_ARB_timer_query\0",
    b"GL_ARB_debug_output\0",
    b"GL_KHR_debug\0",
    b"GL_EXT_texture_filter_anisotropic\0",
    b"GL_NV_DX_interop2\0",
];

pub const GL_NUM_EXTENSIONS_COUNT: i32 = GL_EXTENSIONS_LIST.len() as i32;

/// Space-separated NUL-terminated WGL extensions string for `wglGetExtensionsStringARB`.
pub const WGL_EXTENSIONS_STR: &[u8] = concat!(
    "WGL_ARB_extensions_string ",
    "WGL_ARB_create_context ",
    "WGL_ARB_create_context_profile ",
    "WGL_ARB_pixel_format ",
    "WGL_ARB_pixel_format_float ",
    "WGL_ARB_multisample ",
    "WGL_ARB_framebuffer_sRGB ",
    "WGL_EXT_swap_control ",
    "WGL_NV_DX_interop2\0"
)
.as_bytes();

/// Space-separated NUL-terminated GL extensions string for legacy `glGetString(GL_EXTENSIONS)`.
pub const GL_EXTENSIONS_FLAT_STR: &[u8] = concat!(
    "GL_ARB_direct_state_access ",
    "GL_ARB_shader_storage_buffer_object ",
    "GL_ARB_compute_shader ",
    "GL_EXT_memory_object ",
    "GL_EXT_memory_object_win32 ",
    "GL_EXT_semaphore ",
    "GL_EXT_semaphore_win32 ",
    "GL_ARB_buffer_storage ",
    "GL_ARB_vertex_array_object ",
    "GL_ARB_framebuffer_object ",
    "GL_ARB_framebuffer_sRGB ",
    "GL_ARB_texture_storage ",
    "GL_ARB_texture_storage_multisample ",
    "GL_ARB_texture_float ",
    "GL_ARB_color_buffer_float ",
    "GL_ARB_depth_buffer_float ",
    "GL_ARB_sync ",
    "GL_ARB_uniform_buffer_object ",
    "GL_ARB_separate_shader_objects ",
    "GL_ARB_explicit_attrib_location ",
    "GL_ARB_explicit_uniform_location ",
    "GL_ARB_multi_draw_indirect ",
    "GL_ARB_program_interface_query ",
    "GL_ARB_shading_language_420pack ",
    "GL_ARB_clip_control ",
    "GL_ARB_timer_query ",
    "GL_ARB_debug_output ",
    "GL_KHR_debug ",
    "GL_EXT_texture_filter_anisotropic ",
    "GL_NV_DX_interop2\0"
)
.as_bytes();

pub fn get_extension_cstr(index: u32) -> Option<&'static [u8]> {
    GL_EXTENSIONS_LIST.get(index as usize).copied()
}
