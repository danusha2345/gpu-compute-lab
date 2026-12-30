//! OpenGL 4.5 Core + Compatibility ICD state machine (`#![no_std]`, zero heap allocation).

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::extensions::{GL_EXTENSIONS_FLAT_STR, GL_NUM_EXTENSIONS_COUNT, get_extension_cstr};
use crate::pixel_format::get_pixel_format;
use crate::raster::{
    DEFAULT_LINE_VERTS, DEFAULT_TRIANGLE_VERTS, Vertex2D, blit_framebuffer_rgba8, clear_rgba8,
    rasterize_line_rgba8, rasterize_lines_rgba8, rasterize_triangle_rgba8,
    rasterize_triangle_wireframe_rgba8, rasterize_triangles_rgba8, read_pixels_rgba8,
};
use crate::types::{
    GCL_GL_MAJOR_VERSION, GCL_GL_MAX_COLOR_ATTACHMENTS, GCL_GL_MAX_COMPUTE_WORK_GROUP_COUNT,
    GCL_GL_MAX_SAMPLES, GCL_GL_MAX_SSBO_BINDINGS, GCL_GL_MAX_TEXTURE_SIZE, GCL_GL_MINOR_VERSION,
    GL_ARRAY_BUFFER, GL_ARRAY_BUFFER_BINDING, GL_ATTACHED_SHADERS, GL_BACK, GL_BGRA, GL_BLEND,
    GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT7, GL_COLOR_BUFFER_BIT, GL_COLOR_MATERIAL,
    GL_COMPILE_STATUS, GL_COMPUTE_SHADER, GL_CONTEXT_COMPATIBILITY_PROFILE_BIT,
    GL_CONTEXT_CORE_PROFILE_BIT, GL_CONTEXT_FLAGS, GL_CONTEXT_PROFILE_MASK, GL_COPY_READ_BUFFER,
    GL_COPY_WRITE_BUFFER, GL_CULL_FACE, GL_CURRENT_PROGRAM, GL_DELETE_STATUS,
    GL_DEPTH24_STENCIL8, GL_DEPTH_ATTACHMENT, GL_DEPTH_BUFFER_BIT, GL_DEPTH_COMPONENT,
    GL_DEPTH_COMPONENT32F, GL_DEPTH_STENCIL, GL_DEPTH_STENCIL_ATTACHMENT, GL_DEPTH_TEST,
    GL_DITHER, GL_DONT_CARE, GL_DRAW_FRAMEBUFFER, GL_DRAW_FRAMEBUFFER_BINDING,
    GL_ELEMENT_ARRAY_BUFFER, GL_EXTENSIONS, GL_FALSE, GL_FASTEST, GL_FILL, GL_FLOAT,
    GL_FRAGMENT_SHADER, GL_FRAMEBUFFER, GL_FRAMEBUFFER_COMPLETE,
    GL_FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT, GL_FRONT, GL_FRONT_AND_BACK, GL_GEOMETRY_SHADER,
    GL_HALF_FLOAT, GL_HANDLE_TYPE_D3D11_IMAGE_EXT, GL_HANDLE_TYPE_D3D11_IMAGE_KMT_EXT,
    GL_HANDLE_TYPE_D3D12_RESOURCE_EXT, GL_HANDLE_TYPE_D3D12_TILEPOOL_EXT,
    GL_HANDLE_TYPE_OPAQUE_WIN32_EXT, GL_HANDLE_TYPE_OPAQUE_WIN32_KMT_EXT, GL_INFO_LOG_LENGTH,
    GL_INVALID_ENUM, GL_INVALID_OPERATION, GL_INVALID_VALUE, GL_LIGHT0, GL_LIGHT7, GL_LIGHTING,
    GL_LIGHT_MODEL_AMBIENT, GL_LIGHT_MODEL_COLOR_CONTROL, GL_LIGHT_MODEL_LOCAL_VIEWER,
    GL_LIGHT_MODEL_TWO_SIDE, GL_LINE, GL_LINEAR, GL_LINES, GL_LINE_LOOP, GL_LINE_SMOOTH,
    GL_LINE_SMOOTH_HINT, GL_LINE_STRIP, GL_LINE_WIDTH, GL_LINK_STATUS, GL_MAJOR_VERSION,
    GL_MAX_COLOR_ATTACHMENTS, GL_MAX_SAMPLES, GL_MAX_SHADER_STORAGE_BUFFER_BINDINGS,
    GL_MAX_TEXTURE_SIZE, GL_MINOR_VERSION, GL_MULTISAMPLE, GL_NEAREST, GL_NICEST, GL_NORMALIZE,
    GL_NO_ERROR, GL_NUM_EXTENSIONS, GL_OUT_OF_MEMORY, GL_PERSPECTIVE_CORRECTION_HINT, GL_POINT,
    GL_POINTS, GL_POLYGON_MODE, GL_POLYGON_SMOOTH, GL_POLYGON_SMOOTH_HINT, GL_R8, GL_R32F,
    GL_READ_FRAMEBUFFER, GL_READ_FRAMEBUFFER_BINDING, GL_RED, GL_RENDERBUFFER,
    GL_RENDERBUFFER_BINDING, GL_RENDERER, GL_RG, GL_RG8, GL_RG32F, GL_RGB, GL_RGB8, GL_RGB32F,
    GL_RGBA, GL_RGBA8, GL_RGBA16F, GL_RGBA32F, GL_SCISSOR_TEST, GL_SHADER_STORAGE_BUFFER,
    GL_SHADER_STORAGE_BUFFER_BINDING, GL_SHADER_TYPE, GL_SHADING_LANGUAGE_VERSION,
    GL_SRGB8_ALPHA8, GL_STENCIL_ATTACHMENT, GL_STENCIL_BUFFER_BIT, GL_STENCIL_TEST,
    GL_TESS_CONTROL_SHADER, GL_TESS_EVALUATION_SHADER, GL_TEXTURE_2D, GL_TEXTURE_2D_MULTISAMPLE,
    GL_TEXTURE_3D, GL_TEXTURE_BINDING_2D, GL_TRIANGLES, GL_TRIANGLE_FAN, GL_TRIANGLE_STRIP,
    GL_TRUE, GL_UNIFORM_BUFFER, GL_UNSIGNED_BYTE, GL_UNSIGNED_INT, GL_UNSIGNED_INT_24_8,
    GL_UNSIGNED_SHORT, GL_VALIDATE_STATUS, GL_VENDOR, GL_VERSION, GL_VERTEX_ARRAY_BINDING,
    GL_VERTEX_SHADER, GL_VIEWPORT, GLbitfield, GLboolean, GLenum, GLint, GLsizei, GLuint,
    ICD_VERSION_1, ICD_VERSION_2, WGL_CONTEXT_COMPATIBILITY_PROFILE_BIT_ARB,
    WGL_CONTEXT_CORE_PROFILE_BIT_ARB, WGL_CONTEXT_FLAGS_ARB, WGL_CONTEXT_LAYER_PLANE_ARB,
    WGL_CONTEXT_MAJOR_VERSION_ARB, WGL_CONTEXT_MINOR_VERSION_ARB, WGL_CONTEXT_PROFILE_MASK_ARB,
};

pub const GL_VENDOR_STR: &[u8] = b"GCL6 Open Source\0";
pub const GL_DEFAULT_RENDERER_STR: &[u8] = b"GCL6 Universal GPU (OpenGL 4.5)\0";
pub const GL_VERSION_STR: &[u8] = b"4.5.0 GCL6\0";
pub const GL_GLSL_VERSION_STR: &[u8] = b"4.50 GCL6\0";

pub const MAX_SURFACES: usize = 32;
pub const MAX_CONTEXTS: usize = 32;
pub const MAX_VAOS: usize = 128;
pub const MAX_BUFFERS: usize = 256;
pub const MAX_TEXTURES: usize = 256;
pub const MAX_FBOS: usize = 64;
pub const MAX_RBOS: usize = 64;
pub const MAX_SHADERS: usize = 128;
pub const MAX_PROGRAMS: usize = 64;
pub const MAX_MEMORY_OBJECTS: usize = 64;
pub const MAX_SSBO_BINDINGS: usize = 16;

const CONTEXT_HANDLE_BASE: u64 = 0x474C_0001;

#[derive(Clone, Copy)]
pub struct SurfaceState {
    pub in_use: bool,
    pub hdc: u64,
    pub pixel_format: i32,
    pub swap_count: u64,
    pub swap_interval: i32,
}

impl SurfaceState {
    pub const fn empty() -> Self {
        Self {
            in_use: false,
            hdc: 0,
            pixel_format: 0,
            swap_count: 0,
            swap_interval: 1,
        }
    }
}

#[derive(Clone, Copy)]
pub struct GlContext {
    pub in_use: bool,
    pub handle: u64,
    pub hdc: u64,
    pub layer_plane: i32,
    pub major_version: i32,
    pub minor_version: i32,
    pub profile_mask: u32,
    pub context_flags: u32,
    pub share_group: u32,
    pub last_error: GLenum,
    pub bound_vao: GLuint,
    pub bound_array_buffer: GLuint,
    pub bound_element_buffer: GLuint,
    pub bound_ubo: GLuint,
    pub bound_ssbo: GLuint,
    pub bound_ssbo_indexed: [GLuint; MAX_SSBO_BINDINGS],
    pub bound_ubo_indexed: [GLuint; MAX_SSBO_BINDINGS],
    pub bound_copy_read_buffer: GLuint,
    pub bound_copy_write_buffer: GLuint,
    pub bound_tex_2d: GLuint,
    pub bound_tex_2d_ms: GLuint,
    pub bound_tex_3d: GLuint,
    pub bound_fbo_draw: GLuint,
    pub bound_fbo_read: GLuint,
    pub bound_rbo: GLuint,
    pub active_program: GLuint,
    pub viewport: [GLint; 4],
    pub clear_color: [f32; 4],
    pub clear_depth: f64,
    // Quadro CAD / Fixed-Function raster & lighting fast-path state
    pub line_smooth: bool,
    pub polygon_smooth: bool,
    pub lighting_enabled: bool,
    pub light_mask: u8,
    pub color_material_enabled: bool,
    pub normalize_enabled: bool,
    pub blend_enabled: bool,
    pub depth_test_enabled: bool,
    pub stencil_test_enabled: bool,
    pub cull_face_enabled: bool,
    pub scissor_test_enabled: bool,
    pub dither_enabled: bool,
    pub multisample_enabled: bool,
    pub light_model_two_side: GLint,
    pub light_model_local_viewer: GLint,
    pub polygon_mode_front: GLenum,
    pub polygon_mode_back: GLenum,
    pub line_width: f32,
    pub line_smooth_hint: GLenum,
    pub polygon_smooth_hint: GLenum,
    pub draw_calls: u64,
    pub compute_dispatches: u64,
    pub memory_barriers: u64,
}

impl GlContext {
    pub const fn empty() -> Self {
        Self {
            in_use: false,
            handle: 0,
            hdc: 0,
            layer_plane: 0,
            major_version: GCL_GL_MAJOR_VERSION,
            minor_version: GCL_GL_MINOR_VERSION,
            profile_mask: GL_CONTEXT_COMPATIBILITY_PROFILE_BIT,
            context_flags: 0,
            share_group: 0,
            last_error: GL_NO_ERROR,
            bound_vao: 0,
            bound_array_buffer: 0,
            bound_element_buffer: 0,
            bound_ubo: 0,
            bound_ssbo: 0,
            bound_ssbo_indexed: [0; MAX_SSBO_BINDINGS],
            bound_ubo_indexed: [0; MAX_SSBO_BINDINGS],
            bound_copy_read_buffer: 0,
            bound_copy_write_buffer: 0,
            bound_tex_2d: 0,
            bound_tex_2d_ms: 0,
            bound_tex_3d: 0,
            bound_fbo_draw: 0,
            bound_fbo_read: 0,
            bound_rbo: 0,
            active_program: 0,
            viewport: [0, 0, 1920, 1080],
            clear_color: [0.0, 0.0, 0.0, 1.0],
            clear_depth: 1.0,
            line_smooth: false,
            polygon_smooth: false,
            lighting_enabled: false,
            light_mask: 0,
            color_material_enabled: false,
            normalize_enabled: false,
            blend_enabled: false,
            depth_test_enabled: false,
            stencil_test_enabled: false,
            cull_face_enabled: false,
            scissor_test_enabled: false,
            dither_enabled: true,
            multisample_enabled: true,
            light_model_two_side: 0,
            light_model_local_viewer: 0,
            polygon_mode_front: GL_FILL,
            polygon_mode_back: GL_FILL,
            line_width: 1.0,
            line_smooth_hint: GL_DONT_CARE,
            polygon_smooth_hint: GL_DONT_CARE,
            draw_calls: 0,
            compute_dispatches: 0,
            memory_barriers: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct VaoObject {
    pub in_use: bool,
    pub id: GLuint,
    pub owner_ctx: u64,
    pub ever_bound: bool,
}

impl VaoObject {
    pub const fn empty() -> Self {
        Self {
            in_use: false,
            id: 0,
            owner_ctx: 0,
            ever_bound: false,
        }
    }
}

#[derive(Clone, Copy)]
pub struct BufferObject {
    pub in_use: bool,
    pub id: GLuint,
    pub share_group: u32,
    pub target: GLenum,
    pub size: usize,
    pub usage_or_flags: GLenum,
    pub immutable: bool,
    pub ever_bound: bool,
    pub upload_count: u64,
    pub readback_count: u64,
    pub last_subdata_offset: usize,
    pub last_subdata_size: usize,
    pub backed_memory_obj: GLuint,
    pub backed_memory_offset: u64,
}

impl BufferObject {
    pub const fn empty() -> Self {
        Self {
            in_use: false,
            id: 0,
            share_group: 0,
            target: 0,
            size: 0,
            usage_or_flags: 0,
            immutable: false,
            ever_bound: false,
            upload_count: 0,
            readback_count: 0,
            last_subdata_offset: 0,
            last_subdata_size: 0,
            backed_memory_obj: 0,
            backed_memory_offset: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct TextureObject {
    pub in_use: bool,
    pub id: GLuint,
    pub share_group: u32,
    pub target: GLenum,
    pub internal_format: GLenum,
    pub format: GLenum,
    pub pixel_type: GLenum,
    pub width: GLsizei,
    pub height: GLsizei,
    pub depth: GLsizei,
    pub levels: GLsizei,
    pub samples: GLsizei,
    pub immutable: bool,
    pub ever_bound: bool,
    pub upload_count: u64,
    pub readback_count: u64,
    pub last_subimage_rect: [GLint; 4],
    pub backed_memory_obj: GLuint,
    pub backed_memory_offset: u64,
}

impl TextureObject {
    pub const fn empty() -> Self {
        Self {
            in_use: false,
            id: 0,
            share_group: 0,
            target: 0,
            internal_format: 0,
            format: 0,
            pixel_type: 0,
            width: 0,
            height: 0,
            depth: 1,
            levels: 1,
            samples: 1,
            immutable: false,
            ever_bound: false,
            upload_count: 0,
            readback_count: 0,
            last_subimage_rect: [0; 4],
            backed_memory_obj: 0,
            backed_memory_offset: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct MemoryObject {
    pub in_use: bool,
    pub id: GLuint,
    pub share_group: u32,
    pub size: u64,
    pub handle_type: GLenum,
    pub win32_handle: u64,
    pub imported: bool,
}

impl MemoryObject {
    pub const fn empty() -> Self {
        Self {
            in_use: false,
            id: 0,
            share_group: 0,
            size: 0,
            handle_type: 0,
            win32_handle: 0,
            imported: false,
        }
    }
}

#[derive(Clone, Copy)]
pub struct FboObject {
    pub in_use: bool,
    pub id: GLuint,
    pub owner_ctx: u64,
    pub color_attachments: [GLuint; 8],
    pub depth_attachment: GLuint,
    pub stencil_attachment: GLuint,
    pub ever_bound: bool,
}

impl FboObject {
    pub const fn empty() -> Self {
        Self {
            in_use: false,
            id: 0,
            owner_ctx: 0,
            color_attachments: [0; 8],
            depth_attachment: 0,
            stencil_attachment: 0,
            ever_bound: false,
        }
    }

    pub fn has_any_attachment(&self) -> bool {
        if self.depth_attachment != 0 || self.stencil_attachment != 0 {
            return true;
        }
        for &c in &self.color_attachments {
            if c != 0 {
                return true;
            }
        }
        false
    }
}

#[derive(Clone, Copy)]
pub struct RboObject {
    pub in_use: bool,
    pub id: GLuint,
    pub share_group: u32,
    pub internal_format: GLenum,
    pub width: GLsizei,
    pub height: GLsizei,
    pub samples: GLsizei,
    pub ever_bound: bool,
}

impl RboObject {
    pub const fn empty() -> Self {
        Self {
            in_use: false,
            id: 0,
            share_group: 0,
            internal_format: 0,
            width: 0,
            height: 0,
            samples: 1,
            ever_bound: false,
        }
    }
}

#[derive(Clone, Copy)]
pub struct ShaderObject {
    pub in_use: bool,
    pub id: GLuint,
    pub share_group: u32,
    pub shader_type: GLenum,
    pub source_len: usize,
    pub has_error_directive: bool,
    pub compiled: bool,
    pub delete_flagged: bool,
}

impl ShaderObject {
    pub const fn empty() -> Self {
        Self {
            in_use: false,
            id: 0,
            share_group: 0,
            shader_type: 0,
            source_len: 0,
            has_error_directive: false,
            compiled: false,
            delete_flagged: false,
        }
    }
}

#[derive(Clone, Copy)]
pub struct ProgramObject {
    pub in_use: bool,
    pub id: GLuint,
    pub share_group: u32,
    pub attached_shaders: [GLuint; 8],
    pub attached_count: usize,
    pub linked: bool,
    pub validated: bool,
    pub delete_flagged: bool,
}

impl ProgramObject {
    pub const fn empty() -> Self {
        Self {
            in_use: false,
            id: 0,
            share_group: 0,
            attached_shaders: [0; 8],
            attached_count: 0,
            linked: false,
            validated: false,
            delete_flagged: false,
        }
    }
}

pub struct GlState {
    renderer_buf: [u8; 128],
    renderer_custom: bool,
    surfaces: [SurfaceState; MAX_SURFACES],
    contexts: [GlContext; MAX_CONTEXTS],
    vaos: [VaoObject; MAX_VAOS],
    buffers: [BufferObject; MAX_BUFFERS],
    textures: [TextureObject; MAX_TEXTURES],
    fbos: [FboObject; MAX_FBOS],
    rbos: [RboObject; MAX_RBOS],
    shaders: [ShaderObject; MAX_SHADERS],
    programs: [ProgramObject; MAX_PROGRAMS],
    memory_objects: [MemoryObject; MAX_MEMORY_OBJECTS],
    current_ctx: u64,
    current_hdc: u64,
    next_ctx_seq: u64,
    next_share_group: u32,
    next_obj_id: GLuint,
}

impl GlState {
    pub const fn new() -> Self {
        Self {
            renderer_buf: [0; 128],
            renderer_custom: false,
            surfaces: [SurfaceState::empty(); MAX_SURFACES],
            contexts: [GlContext::empty(); MAX_CONTEXTS],
            vaos: [VaoObject::empty(); MAX_VAOS],
            buffers: [BufferObject::empty(); MAX_BUFFERS],
            textures: [TextureObject::empty(); MAX_TEXTURES],
            fbos: [FboObject::empty(); MAX_FBOS],
            rbos: [RboObject::empty(); MAX_RBOS],
            shaders: [ShaderObject::empty(); MAX_SHADERS],
            programs: [ProgramObject::empty(); MAX_PROGRAMS],
            memory_objects: [MemoryObject::empty(); MAX_MEMORY_OBJECTS],
            current_ctx: 0,
            current_hdc: 0,
            next_ctx_seq: 0,
            next_share_group: 1,
            next_obj_id: 1,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn validate_version(ul_version: u32) -> bool {
        ul_version == ICD_VERSION_1 || ul_version == ICD_VERSION_2
    }

    pub fn set_renderer_name(&mut self, name: &[u8]) {
        let len = name.len().min(self.renderer_buf.len() - 1);
        let mut i = 0;
        while i < len {
            self.renderer_buf[i] = name[i];
            i += 1;
        }
        self.renderer_buf[len] = 0;
        self.renderer_custom = len > 0;
    }

    pub fn renderer_cstr(&self) -> *const u8 {
        if self.renderer_custom {
            self.renderer_buf.as_ptr()
        } else {
            GL_DEFAULT_RENDERER_STR.as_ptr()
        }
    }

    fn alloc_obj_id(&mut self) -> GLuint {
        let id = self.next_obj_id;
        self.next_obj_id = self.next_obj_id.wrapping_add(1).max(1);
        id
    }

    fn current_ctx_idx(&self) -> Option<usize> {
        if self.current_ctx == 0 {
            return None;
        }
        self.contexts
            .iter()
            .position(|c| c.in_use && c.handle == self.current_ctx)
    }

    fn ctx_idx_by_handle(&self, handle: u64) -> Option<usize> {
        if handle == 0 {
            return None;
        }
        self.contexts.iter().position(|c| c.in_use && c.handle == handle)
    }

    fn set_error(&mut self, err: GLenum) {
        if let Some(idx) = self.current_ctx_idx() {
            if self.contexts[idx].last_error == GL_NO_ERROR {
                self.contexts[idx].last_error = err;
            }
        }
    }

    pub fn get_error(&mut self) -> GLenum {
        let Some(idx) = self.current_ctx_idx() else {
            return GL_INVALID_OPERATION;
        };
        let err = self.contexts[idx].last_error;
        self.contexts[idx].last_error = GL_NO_ERROR;
        err
    }

    // ---- Surface / PixelFormat / SwapBuffers ----

    pub fn set_pixel_format(&mut self, hdc: u64, i_pixel_format: i32) -> bool {
        if hdc == 0 || get_pixel_format(i_pixel_format).is_none() {
            return false;
        }
        if let Some(s) = self.surfaces.iter_mut().find(|s| s.in_use && s.hdc == hdc) {
            s.pixel_format = i_pixel_format;
            return true;
        }
        if let Some(slot) = self.surfaces.iter_mut().find(|s| !s.in_use) {
            slot.in_use = true;
            slot.hdc = hdc;
            slot.pixel_format = i_pixel_format;
            slot.swap_count = 0;
            slot.swap_interval = 1;
            return true;
        }
        false
    }

    pub fn get_surface_pixel_format(&self, hdc: u64) -> i32 {
        self.surfaces
            .iter()
            .find(|s| s.in_use && s.hdc == hdc)
            .map(|s| s.pixel_format)
            .unwrap_or(0)
    }

    pub fn set_swap_interval(&mut self, interval: i32) -> bool {
        let hdc = self.current_hdc;
        if hdc == 0 {
            return true;
        }
        if let Some(s) = self.surfaces.iter_mut().find(|s| s.in_use && s.hdc == hdc) {
            s.swap_interval = interval;
            return true;
        }
        true
    }

    pub fn swap_buffers(&mut self, hdc: u64) -> bool {
        if hdc == 0 {
            return false;
        }
        if let Some(s) = self.surfaces.iter_mut().find(|s| s.in_use && s.hdc == hdc) {
            s.swap_count = s.swap_count.saturating_add(1);
            return true;
        }
        // Allow swap on an unregistered HDC by lazily creating a surface entry.
        if let Some(slot) = self.surfaces.iter_mut().find(|s| !s.in_use) {
            slot.in_use = true;
            slot.hdc = hdc;
            slot.pixel_format = 1;
            slot.swap_count = 1;
            slot.swap_interval = 1;
            return true;
        }
        true
    }

    pub fn swap_count(&self, hdc: u64) -> u64 {
        self.surfaces
            .iter()
            .find(|s| s.in_use && s.hdc == hdc)
            .map(|s| s.swap_count)
            .unwrap_or(0)
    }

    // ---- Context Lifecycle ----

    pub fn create_layer_context(&mut self, hdc: u64, layer_plane: i32) -> u64 {
        self.create_context_internal(
            hdc,
            0,
            layer_plane,
            GCL_GL_MAJOR_VERSION,
            GCL_GL_MINOR_VERSION,
            GL_CONTEXT_COMPATIBILITY_PROFILE_BIT,
            0,
        )
    }

    pub fn create_context_attribs(
        &mut self,
        hdc: u64,
        share_ctx: u64,
        attribs: &[i32],
    ) -> u64 {
        let mut major = GCL_GL_MAJOR_VERSION;
        let mut minor = GCL_GL_MINOR_VERSION;
        let mut layer_plane = 0i32;
        let mut flags = 0u32;
        let mut profile = WGL_CONTEXT_CORE_PROFILE_BIT_ARB;

        let mut i = 0usize;
        while i + 1 < attribs.len() {
            let key = attribs[i];
            if key == 0 {
                break;
            }
            let val = attribs[i + 1];
            i += 2;
            match key {
                WGL_CONTEXT_MAJOR_VERSION_ARB => major = val,
                WGL_CONTEXT_MINOR_VERSION_ARB => minor = val,
                WGL_CONTEXT_LAYER_PLANE_ARB => layer_plane = val,
                WGL_CONTEXT_FLAGS_ARB => flags = val as u32,
                WGL_CONTEXT_PROFILE_MASK_ARB => profile = val as u32,
                _ => {}
            }
        }

        // Validate requested version <= 4.5
        if major < 1 || major > 4 || (major == 4 && minor > 5) || minor < 0 {
            return 0;
        }
        let profile_mask = if (profile & WGL_CONTEXT_COMPATIBILITY_PROFILE_BIT_ARB) != 0 {
            GL_CONTEXT_COMPATIBILITY_PROFILE_BIT
        } else {
            GL_CONTEXT_CORE_PROFILE_BIT
        };

        self.create_context_internal(hdc, share_ctx, layer_plane, major, minor, profile_mask, flags)
    }

    fn create_context_internal(
        &mut self,
        hdc: u64,
        share_ctx: u64,
        layer_plane: i32,
        major: i32,
        minor: i32,
        profile_mask: u32,
        flags: u32,
    ) -> u64 {
        if hdc == 0 {
            return 0;
        }
        let share_group = if share_ctx != 0 {
            let Some(sidx) = self.ctx_idx_by_handle(share_ctx) else {
                return 0;
            };
            self.contexts[sidx].share_group
        } else {
            let sg = self.next_share_group;
            self.next_share_group = self.next_share_group.wrapping_add(1).max(1);
            sg
        };

        let Some(slot_idx) = self.contexts.iter().position(|c| !c.in_use) else {
            return 0;
        };

        let handle = CONTEXT_HANDLE_BASE.wrapping_add(self.next_ctx_seq);
        self.next_ctx_seq = self.next_ctx_seq.wrapping_add(1);

        let mut ctx = GlContext::empty();
        ctx.in_use = true;
        ctx.handle = handle;
        ctx.hdc = hdc;
        ctx.layer_plane = layer_plane;
        ctx.major_version = major;
        ctx.minor_version = minor;
        ctx.profile_mask = profile_mask;
        ctx.context_flags = flags;
        ctx.share_group = share_group;
        self.contexts[slot_idx] = ctx;
        handle
    }

    pub fn delete_context(&mut self, handle: u64) -> bool {
        let Some(idx) = self.ctx_idx_by_handle(handle) else {
            return false;
        };
        if self.current_ctx == handle {
            self.current_ctx = 0;
            self.current_hdc = 0;
        }
        self.contexts[idx] = GlContext::empty();
        true
    }

    pub fn set_context(&mut self, hdc: u64, handle: u64) -> bool {
        if handle == 0 {
            self.current_ctx = 0;
            self.current_hdc = 0;
            return true;
        }
        let Some(idx) = self.ctx_idx_by_handle(handle) else {
            return false;
        };
        self.contexts[idx].hdc = hdc;
        self.current_ctx = handle;
        self.current_hdc = hdc;
        true
    }

    pub fn release_context(&mut self, handle: u64) -> bool {
        if handle == 0 || self.current_ctx == handle {
            self.current_ctx = 0;
            self.current_hdc = 0;
            return true;
        }
        self.ctx_idx_by_handle(handle).is_some()
    }

    pub fn copy_context(&mut self, src: u64, dst: u64, mask: u32) -> bool {
        let Some(si) = self.ctx_idx_by_handle(src) else {
            return false;
        };
        let Some(di) = self.ctx_idx_by_handle(dst) else {
            return false;
        };
        if si == di {
            return true;
        }
        if mask != 0 {
            self.contexts[di].viewport = self.contexts[si].viewport;
            self.contexts[di].clear_color = self.contexts[si].clear_color;
            self.contexts[di].clear_depth = self.contexts[si].clear_depth;
            self.contexts[di].line_smooth = self.contexts[si].line_smooth;
            self.contexts[di].polygon_smooth = self.contexts[si].polygon_smooth;
            self.contexts[di].lighting_enabled = self.contexts[si].lighting_enabled;
            self.contexts[di].light_mask = self.contexts[si].light_mask;
            self.contexts[di].light_model_two_side = self.contexts[si].light_model_two_side;
            self.contexts[di].polygon_mode_front = self.contexts[si].polygon_mode_front;
            self.contexts[di].polygon_mode_back = self.contexts[si].polygon_mode_back;
            self.contexts[di].line_width = self.contexts[si].line_width;
            self.contexts[di].line_smooth_hint = self.contexts[si].line_smooth_hint;
        }
        true
    }

    pub fn share_lists(&mut self, h1: u64, h2: u64) -> bool {
        let Some(i1) = self.ctx_idx_by_handle(h1) else {
            return false;
        };
        let Some(i2) = self.ctx_idx_by_handle(h2) else {
            return false;
        };
        let target_group = self.contexts[i1].share_group;
        let old_group = self.contexts[i2].share_group;
        self.contexts[i2].share_group = target_group;
        // Migrate any existing shareable objects from old_group to target_group.
        for b in &mut self.buffers {
            if b.in_use && b.share_group == old_group {
                b.share_group = target_group;
            }
        }
        for t in &mut self.textures {
            if t.in_use && t.share_group == old_group {
                t.share_group = target_group;
            }
        }
        for r in &mut self.rbos {
            if r.in_use && r.share_group == old_group {
                r.share_group = target_group;
            }
        }
        for s in &mut self.shaders {
            if s.in_use && s.share_group == old_group {
                s.share_group = target_group;
            }
        }
        for p in &mut self.programs {
            if p.in_use && p.share_group == old_group {
                p.share_group = target_group;
            }
        }
        for m in &mut self.memory_objects {
            if m.in_use && m.share_group == old_group {
                m.share_group = target_group;
            }
        }
        true
    }

    pub fn current_context(&self) -> u64 {
        self.current_ctx
    }

    pub fn context_share_group(&self, handle: u64) -> Option<u32> {
        self.ctx_idx_by_handle(handle).map(|i| self.contexts[i].share_group)
    }

    // ---- Queries ----

    pub fn get_string(&mut self, name: GLenum) -> *const u8 {
        match name {
            GL_VENDOR => GL_VENDOR_STR.as_ptr(),
            GL_RENDERER => self.renderer_cstr(),
            GL_VERSION => GL_VERSION_STR.as_ptr(),
            GL_SHADING_LANGUAGE_VERSION => GL_GLSL_VERSION_STR.as_ptr(),
            GL_EXTENSIONS => GL_EXTENSIONS_FLAT_STR.as_ptr(),
            _ => {
                self.set_error(GL_INVALID_ENUM);
                core::ptr::null()
            }
        }
    }

    pub fn get_stringi(&mut self, name: GLenum, index: GLuint) -> *const u8 {
        if name != GL_EXTENSIONS {
            self.set_error(GL_INVALID_ENUM);
            return core::ptr::null();
        }
        match get_extension_cstr(index) {
            Some(s) => s.as_ptr(),
            None => {
                self.set_error(GL_INVALID_VALUE);
                core::ptr::null()
            }
        }
    }

    pub fn get_integerv(&mut self, pname: GLenum, out: &mut [GLint]) -> usize {
        if out.is_empty() {
            return 0;
        }
        let ctx_opt = self.current_ctx_idx().map(|i| self.contexts[i]);
        match pname {
            GL_MAJOR_VERSION => {
                out[0] = ctx_opt.map(|c| c.major_version).unwrap_or(GCL_GL_MAJOR_VERSION);
                1
            }
            GL_MINOR_VERSION => {
                out[0] = ctx_opt.map(|c| c.minor_version).unwrap_or(GCL_GL_MINOR_VERSION);
                1
            }
            GL_NUM_EXTENSIONS => {
                out[0] = GL_NUM_EXTENSIONS_COUNT;
                1
            }
            GL_MAX_TEXTURE_SIZE => {
                out[0] = GCL_GL_MAX_TEXTURE_SIZE;
                1
            }
            GL_MAX_COLOR_ATTACHMENTS => {
                out[0] = GCL_GL_MAX_COLOR_ATTACHMENTS;
                1
            }
            GL_MAX_SAMPLES => {
                out[0] = GCL_GL_MAX_SAMPLES;
                1
            }
            GL_CONTEXT_PROFILE_MASK => {
                out[0] = ctx_opt
                    .map(|c| c.profile_mask as GLint)
                    .unwrap_or(GL_CONTEXT_CORE_PROFILE_BIT as GLint);
                1
            }
            GL_CONTEXT_FLAGS => {
                out[0] = ctx_opt.map(|c| c.context_flags as GLint).unwrap_or(0);
                1
            }
            GL_CURRENT_PROGRAM => {
                out[0] = ctx_opt.map(|c| c.active_program as GLint).unwrap_or(0);
                1
            }
            GL_VERTEX_ARRAY_BINDING => {
                out[0] = ctx_opt.map(|c| c.bound_vao as GLint).unwrap_or(0);
                1
            }
            GL_ARRAY_BUFFER_BINDING => {
                out[0] = ctx_opt.map(|c| c.bound_array_buffer as GLint).unwrap_or(0);
                1
            }
            GL_DRAW_FRAMEBUFFER_BINDING => {
                out[0] = ctx_opt.map(|c| c.bound_fbo_draw as GLint).unwrap_or(0);
                1
            }
            GL_READ_FRAMEBUFFER_BINDING => {
                out[0] = ctx_opt.map(|c| c.bound_fbo_read as GLint).unwrap_or(0);
                1
            }
            GL_RENDERBUFFER_BINDING => {
                out[0] = ctx_opt.map(|c| c.bound_rbo as GLint).unwrap_or(0);
                1
            }
            GL_TEXTURE_BINDING_2D => {
                out[0] = ctx_opt.map(|c| c.bound_tex_2d as GLint).unwrap_or(0);
                1
            }
            GL_SHADER_STORAGE_BUFFER_BINDING => {
                out[0] = ctx_opt.map(|c| c.bound_ssbo as GLint).unwrap_or(0);
                1
            }
            GL_MAX_SHADER_STORAGE_BUFFER_BINDINGS => {
                out[0] = GCL_GL_MAX_SSBO_BINDINGS;
                1
            }
            GL_VIEWPORT => {
                let vp = ctx_opt.map(|c| c.viewport).unwrap_or([0, 0, 1920, 1080]);
                let n = out.len().min(4);
                let mut i = 0;
                while i < n {
                    out[i] = vp[i];
                    i += 1;
                }
                n
            }
            GL_LINE_SMOOTH => {
                out[0] = ctx_opt.map(|c| if c.line_smooth { 1 } else { 0 }).unwrap_or(0);
                1
            }
            GL_POLYGON_SMOOTH => {
                out[0] = ctx_opt.map(|c| if c.polygon_smooth { 1 } else { 0 }).unwrap_or(0);
                1
            }
            GL_LIGHTING => {
                out[0] = ctx_opt.map(|c| if c.lighting_enabled { 1 } else { 0 }).unwrap_or(0);
                1
            }
            GL_LIGHT_MODEL_TWO_SIDE => {
                out[0] = ctx_opt.map(|c| c.light_model_two_side).unwrap_or(0);
                1
            }
            GL_LIGHT_MODEL_LOCAL_VIEWER => {
                out[0] = ctx_opt.map(|c| c.light_model_local_viewer).unwrap_or(0);
                1
            }
            GL_POLYGON_MODE => {
                let (f, b) = ctx_opt
                    .map(|c| (c.polygon_mode_front as GLint, c.polygon_mode_back as GLint))
                    .unwrap_or((GL_FILL as GLint, GL_FILL as GLint));
                out[0] = f;
                if out.len() >= 2 {
                    out[1] = b;
                    2
                } else {
                    1
                }
            }
            GL_LINE_WIDTH => {
                out[0] = ctx_opt.map(|c| (c.line_width + 0.5) as GLint).unwrap_or(1);
                1
            }
            GL_LINE_SMOOTH_HINT => {
                out[0] = ctx_opt.map(|c| c.line_smooth_hint as GLint).unwrap_or(GL_DONT_CARE as GLint);
                1
            }
            GL_POLYGON_SMOOTH_HINT => {
                out[0] = ctx_opt.map(|c| c.polygon_smooth_hint as GLint).unwrap_or(GL_DONT_CARE as GLint);
                1
            }
            GL_BLEND => {
                out[0] = ctx_opt.map(|c| if c.blend_enabled { 1 } else { 0 }).unwrap_or(0);
                1
            }
            GL_DEPTH_TEST => {
                out[0] = ctx_opt.map(|c| if c.depth_test_enabled { 1 } else { 0 }).unwrap_or(0);
                1
            }
            GL_CULL_FACE => {
                out[0] = ctx_opt.map(|c| if c.cull_face_enabled { 1 } else { 0 }).unwrap_or(0);
                1
            }
            _ => {
                self.set_error(GL_INVALID_ENUM);
                0
            }
        }
    }

    pub fn get_booleanv(&mut self, pname: GLenum, out: &mut [GLboolean]) -> usize {
        if out.is_empty() {
            return 0;
        }
        let mut iv = [0i32; 4];
        let n = self.get_integerv(pname, &mut iv);
        let cnt = n.min(out.len());
        let mut i = 0;
        while i < cnt {
            out[i] = if iv[i] != 0 { GL_TRUE } else { GL_FALSE };
            i += 1;
        }
        cnt
    }

    pub fn get_floatv(&mut self, pname: GLenum, out: &mut [f32]) -> usize {
        if out.is_empty() {
            return 0;
        }
        if pname == GL_LINE_WIDTH {
            out[0] = self
                .current_ctx_idx()
                .map(|i| self.contexts[i].line_width)
                .unwrap_or(1.0);
            return 1;
        }
        let mut iv = [0i32; 4];
        let n = self.get_integerv(pname, &mut iv);
        let cnt = n.min(out.len());
        let mut i = 0;
        while i < cnt {
            out[i] = iv[i] as f32;
            i += 1;
        }
        cnt
    }

    // ---- Quadro CAD Fast-Path State Controls ----

    fn set_cap(&mut self, cap: GLenum, enabled: bool) {
        let Some(cidx) = self.current_ctx_idx() else {
            return;
        };
        let c = &mut self.contexts[cidx];
        match cap {
            GL_LINE_SMOOTH => c.line_smooth = enabled,
            GL_POLYGON_SMOOTH => c.polygon_smooth = enabled,
            GL_LIGHTING => c.lighting_enabled = enabled,
            GL_COLOR_MATERIAL => c.color_material_enabled = enabled,
            GL_NORMALIZE => c.normalize_enabled = enabled,
            GL_BLEND => c.blend_enabled = enabled,
            GL_DEPTH_TEST => c.depth_test_enabled = enabled,
            GL_STENCIL_TEST => c.stencil_test_enabled = enabled,
            GL_CULL_FACE => c.cull_face_enabled = enabled,
            GL_SCISSOR_TEST => c.scissor_test_enabled = enabled,
            GL_DITHER => c.dither_enabled = enabled,
            GL_MULTISAMPLE => c.multisample_enabled = enabled,
            x if (GL_LIGHT0..=GL_LIGHT7).contains(&x) => {
                let bit = 1u8 << (x - GL_LIGHT0);
                if enabled {
                    c.light_mask |= bit;
                } else {
                    c.light_mask &= !bit;
                }
            }
            _ => {}
        }
    }

    pub fn enable(&mut self, cap: GLenum) {
        self.set_cap(cap, true);
    }

    pub fn disable(&mut self, cap: GLenum) {
        self.set_cap(cap, false);
    }

    pub fn is_enabled(&self, cap: GLenum) -> GLboolean {
        let Some(cidx) = self.current_ctx_idx() else {
            return GL_FALSE;
        };
        let c = &self.contexts[cidx];
        let on = match cap {
            GL_LINE_SMOOTH => c.line_smooth,
            GL_POLYGON_SMOOTH => c.polygon_smooth,
            GL_LIGHTING => c.lighting_enabled,
            GL_COLOR_MATERIAL => c.color_material_enabled,
            GL_NORMALIZE => c.normalize_enabled,
            GL_BLEND => c.blend_enabled,
            GL_DEPTH_TEST => c.depth_test_enabled,
            GL_STENCIL_TEST => c.stencil_test_enabled,
            GL_CULL_FACE => c.cull_face_enabled,
            GL_SCISSOR_TEST => c.scissor_test_enabled,
            GL_DITHER => c.dither_enabled,
            GL_MULTISAMPLE => c.multisample_enabled,
            x if (GL_LIGHT0..=GL_LIGHT7).contains(&x) => (c.light_mask & (1u8 << (x - GL_LIGHT0))) != 0,
            _ => false,
        };
        if on { GL_TRUE } else { GL_FALSE }
    }

    pub fn light_model_i(&mut self, pname: GLenum, param: GLint) {
        let Some(cidx) = self.current_ctx_idx() else {
            return;
        };
        match pname {
            GL_LIGHT_MODEL_TWO_SIDE => {
                self.contexts[cidx].light_model_two_side = if param != 0 { 1 } else { 0 };
            }
            GL_LIGHT_MODEL_LOCAL_VIEWER => {
                self.contexts[cidx].light_model_local_viewer = if param != 0 { 1 } else { 0 };
            }
            GL_LIGHT_MODEL_COLOR_CONTROL | GL_LIGHT_MODEL_AMBIENT => {}
            _ => self.set_error(GL_INVALID_ENUM),
        }
    }

    pub fn light_model_f(&mut self, pname: GLenum, param: f32) {
        self.light_model_i(pname, if param != 0.0 { 1 } else { 0 });
    }

    pub fn polygon_mode(&mut self, face: GLenum, mode: GLenum) {
        if mode != GL_POINT && mode != GL_LINE && mode != GL_FILL {
            self.set_error(GL_INVALID_ENUM);
            return;
        }
        let Some(cidx) = self.current_ctx_idx() else {
            return;
        };
        match face {
            GL_FRONT => self.contexts[cidx].polygon_mode_front = mode,
            GL_BACK => self.contexts[cidx].polygon_mode_back = mode,
            GL_FRONT_AND_BACK => {
                self.contexts[cidx].polygon_mode_front = mode;
                self.contexts[cidx].polygon_mode_back = mode;
            }
            _ => self.set_error(GL_INVALID_ENUM),
        }
    }

    pub fn line_width(&mut self, width: f32) {
        if !width.is_finite() || width <= 0.0 {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        if let Some(cidx) = self.current_ctx_idx() {
            self.contexts[cidx].line_width = width;
        }
    }

    pub fn hint(&mut self, target: GLenum, mode: GLenum) {
        if mode != GL_DONT_CARE && mode != GL_FASTEST && mode != GL_NICEST {
            self.set_error(GL_INVALID_ENUM);
            return;
        }
        let Some(cidx) = self.current_ctx_idx() else {
            return;
        };
        match target {
            GL_LINE_SMOOTH_HINT => self.contexts[cidx].line_smooth_hint = mode,
            GL_POLYGON_SMOOTH_HINT => self.contexts[cidx].polygon_smooth_hint = mode,
            GL_PERSPECTIVE_CORRECTION_HINT => {}
            _ => {}
        }
    }

    // ---- VAO ----

    pub fn gen_vertex_arrays(&mut self, out: &mut [GLuint]) {
        let owner = self.current_ctx;
        for dst in out.iter_mut() {
            let Some(slot) = self.vaos.iter().position(|v| !v.in_use) else {
                self.set_error(GL_OUT_OF_MEMORY);
                *dst = 0;
                return;
            };
            let id = self.alloc_obj_id();
            self.vaos[slot] = VaoObject {
                in_use: true,
                id,
                owner_ctx: owner,
                ever_bound: false,
            };
            *dst = id;
        }
    }

    pub fn bind_vertex_array(&mut self, array: GLuint) {
        let Some(cidx) = self.current_ctx_idx() else {
            return;
        };
        if array == 0 {
            self.contexts[cidx].bound_vao = 0;
            return;
        }
        if let Some(v) = self.vaos.iter_mut().find(|v| v.in_use && v.id == array) {
            v.ever_bound = true;
            self.contexts[cidx].bound_vao = array;
        } else {
            self.set_error(GL_INVALID_OPERATION);
        }
    }

    pub fn delete_vertex_arrays(&mut self, arrays: &[GLuint]) {
        for &id in arrays {
            if id == 0 {
                continue;
            }
            if let Some(v) = self.vaos.iter_mut().find(|v| v.in_use && v.id == id) {
                *v = VaoObject::empty();
            }
            if let Some(cidx) = self.current_ctx_idx() {
                if self.contexts[cidx].bound_vao == id {
                    self.contexts[cidx].bound_vao = 0;
                }
            }
        }
    }

    pub fn is_vertex_array(&self, array: GLuint) -> GLboolean {
        if array == 0 {
            return GL_FALSE;
        }
        if self
            .vaos
            .iter()
            .any(|v| v.in_use && v.id == array && v.ever_bound)
        {
            GL_TRUE
        } else {
            GL_FALSE
        }
    }

    // ---- Buffers (VBO / EBO / UBO / SSBO / DSA) ----

    fn current_share_group(&self) -> u32 {
        self.current_ctx_idx()
            .map(|i| self.contexts[i].share_group)
            .unwrap_or(0)
    }

    pub fn gen_buffers(&mut self, out: &mut [GLuint], dsa_create: bool) {
        let sg = self.current_share_group();
        for dst in out.iter_mut() {
            let Some(slot) = self.buffers.iter().position(|b| !b.in_use) else {
                self.set_error(GL_OUT_OF_MEMORY);
                *dst = 0;
                return;
            };
            let id = self.alloc_obj_id();
            self.buffers[slot] = BufferObject {
                in_use: true,
                id,
                share_group: sg,
                target: 0,
                size: 0,
                usage_or_flags: 0,
                immutable: false,
                ever_bound: dsa_create,
                upload_count: 0,
                readback_count: 0,
                last_subdata_offset: 0,
                last_subdata_size: 0,
                backed_memory_obj: 0,
                backed_memory_offset: 0,
            };
            *dst = id;
        }
    }

    pub fn bind_buffer(&mut self, target: GLenum, buffer: GLuint) {
        let Some(cidx) = self.current_ctx_idx() else {
            return;
        };
        if buffer != 0 {
            let Some(b) = self.buffers.iter_mut().find(|b| b.in_use && b.id == buffer) else {
                self.set_error(GL_INVALID_OPERATION);
                return;
            };
            b.target = target;
            b.ever_bound = true;
        }
        match target {
            GL_ARRAY_BUFFER => self.contexts[cidx].bound_array_buffer = buffer,
            GL_ELEMENT_ARRAY_BUFFER => self.contexts[cidx].bound_element_buffer = buffer,
            GL_UNIFORM_BUFFER => self.contexts[cidx].bound_ubo = buffer,
            GL_SHADER_STORAGE_BUFFER => self.contexts[cidx].bound_ssbo = buffer,
            GL_COPY_READ_BUFFER => self.contexts[cidx].bound_copy_read_buffer = buffer,
            GL_COPY_WRITE_BUFFER => self.contexts[cidx].bound_copy_write_buffer = buffer,
            _ => self.set_error(GL_INVALID_ENUM),
        }
    }

    pub fn bind_buffer_base(&mut self, target: GLenum, index: GLuint, buffer: GLuint) -> bool {
        let Some(cidx) = self.current_ctx_idx() else {
            return false;
        };
        if target != GL_SHADER_STORAGE_BUFFER && target != GL_UNIFORM_BUFFER {
            self.set_error(GL_INVALID_ENUM);
            return false;
        }
        let idx = index as usize;
        if idx >= MAX_SSBO_BINDINGS {
            self.set_error(GL_INVALID_VALUE);
            return false;
        }
        if buffer != 0 {
            let Some(b) = self.buffers.iter_mut().find(|b| b.in_use && b.id == buffer) else {
                self.set_error(GL_INVALID_OPERATION);
                return false;
            };
            b.target = target;
            b.ever_bound = true;
        }
        if target == GL_SHADER_STORAGE_BUFFER {
            self.contexts[cidx].bound_ssbo = buffer;
            self.contexts[cidx].bound_ssbo_indexed[idx] = buffer;
        } else {
            self.contexts[cidx].bound_ubo = buffer;
            self.contexts[cidx].bound_ubo_indexed[idx] = buffer;
        }
        true
    }

    pub fn bound_ssbo_at(&self, index: usize) -> GLuint {
        if index >= MAX_SSBO_BINDINGS {
            return 0;
        }
        self.current_ctx_idx()
            .map(|cidx| self.contexts[cidx].bound_ssbo_indexed[index])
            .unwrap_or(0)
    }

    fn bound_buffer_for_target(&self, target: GLenum) -> Option<GLuint> {
        let cidx = self.current_ctx_idx()?;
        let c = &self.contexts[cidx];
        match target {
            GL_ARRAY_BUFFER => Some(c.bound_array_buffer),
            GL_ELEMENT_ARRAY_BUFFER => Some(c.bound_element_buffer),
            GL_UNIFORM_BUFFER => Some(c.bound_ubo),
            GL_SHADER_STORAGE_BUFFER => Some(c.bound_ssbo),
            GL_COPY_READ_BUFFER => Some(c.bound_copy_read_buffer),
            GL_COPY_WRITE_BUFFER => Some(c.bound_copy_write_buffer),
            _ => None,
        }
    }

    pub fn buffer_info(&self, buffer: GLuint) -> Option<BufferObject> {
        if buffer == 0 {
            return None;
        }
        self.buffers.iter().find(|b| b.in_use && b.id == buffer).copied()
    }

    pub fn buffer_data(&mut self, target: GLenum, size: isize, usage: GLenum) -> Option<GLuint> {
        if size < 0 {
            self.set_error(GL_INVALID_VALUE);
            return None;
        }
        let Some(bid) = self.bound_buffer_for_target(target) else {
            self.set_error(GL_INVALID_ENUM);
            return None;
        };
        if bid == 0 {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        }
        if let Some(b) = self.buffers.iter_mut().find(|b| b.in_use && b.id == bid) {
            if b.immutable {
                self.set_error(GL_INVALID_OPERATION);
                return None;
            }
            b.size = size as usize;
            b.usage_or_flags = usage;
            b.upload_count = b.upload_count.saturating_add(1);
            b.last_subdata_offset = 0;
            b.last_subdata_size = size as usize;
            return Some(bid);
        }
        None
    }

    pub fn buffer_sub_data(&mut self, target: GLenum, offset: isize, size: isize) -> Option<GLuint> {
        if offset < 0 || size < 0 {
            self.set_error(GL_INVALID_VALUE);
            return None;
        }
        let Some(bid) = self.bound_buffer_for_target(target) else {
            self.set_error(GL_INVALID_ENUM);
            return None;
        };
        if bid == 0 {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        }
        let off = offset as usize;
        let sz = size as usize;
        let Some(end) = off.checked_add(sz) else {
            self.set_error(GL_INVALID_VALUE);
            return None;
        };
        let Some(b) = self.buffers.iter_mut().find(|b| b.in_use && b.id == bid) else {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        };
        if end > b.size {
            self.set_error(GL_INVALID_VALUE);
            return None;
        }
        b.upload_count = b.upload_count.saturating_add(1);
        b.last_subdata_offset = off;
        b.last_subdata_size = sz;
        Some(bid)
    }

    pub fn get_buffer_sub_data(
        &mut self,
        target: GLenum,
        offset: isize,
        size: isize,
    ) -> Option<GLuint> {
        if offset < 0 || size < 0 {
            self.set_error(GL_INVALID_VALUE);
            return None;
        }
        let Some(bid) = self.bound_buffer_for_target(target) else {
            self.set_error(GL_INVALID_ENUM);
            return None;
        };
        if bid == 0 {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        }
        let off = offset as usize;
        let sz = size as usize;
        let Some(end) = off.checked_add(sz) else {
            self.set_error(GL_INVALID_VALUE);
            return None;
        };
        let Some(b) = self.buffers.iter_mut().find(|b| b.in_use && b.id == bid) else {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        };
        if end > b.size {
            self.set_error(GL_INVALID_VALUE);
            return None;
        }
        b.readback_count = b.readback_count.saturating_add(1);
        Some(bid)
    }

    pub fn buffer_storage(&mut self, target: GLenum, size: isize, flags: GLenum) -> Option<GLuint> {
        if size <= 0 {
            self.set_error(GL_INVALID_VALUE);
            return None;
        }
        let Some(bid) = self.bound_buffer_for_target(target) else {
            self.set_error(GL_INVALID_ENUM);
            return None;
        };
        self.named_buffer_storage(bid, size, flags)
    }

    pub fn named_buffer_storage(
        &mut self,
        buffer: GLuint,
        size: isize,
        flags: GLenum,
    ) -> Option<GLuint> {
        if size <= 0 {
            self.set_error(GL_INVALID_VALUE);
            return None;
        }
        let Some(b) = self.buffers.iter_mut().find(|b| b.in_use && b.id == buffer) else {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        };
        if b.immutable {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        }
        b.size = size as usize;
        b.usage_or_flags = flags;
        b.immutable = true;
        b.upload_count = b.upload_count.saturating_add(1);
        Some(buffer)
    }

    pub fn delete_buffers(&mut self, buffers: &[GLuint]) {
        for &id in buffers {
            if id == 0 {
                continue;
            }
            if let Some(b) = self.buffers.iter_mut().find(|b| b.in_use && b.id == id) {
                *b = BufferObject::empty();
            }
            if let Some(cidx) = self.current_ctx_idx() {
                let c = &mut self.contexts[cidx];
                if c.bound_array_buffer == id {
                    c.bound_array_buffer = 0;
                }
                if c.bound_element_buffer == id {
                    c.bound_element_buffer = 0;
                }
                if c.bound_ubo == id {
                    c.bound_ubo = 0;
                }
                if c.bound_ssbo == id {
                    c.bound_ssbo = 0;
                }
                if c.bound_copy_read_buffer == id {
                    c.bound_copy_read_buffer = 0;
                }
                if c.bound_copy_write_buffer == id {
                    c.bound_copy_write_buffer = 0;
                }
                for slot in &mut c.bound_ssbo_indexed {
                    if *slot == id {
                        *slot = 0;
                    }
                }
                for slot in &mut c.bound_ubo_indexed {
                    if *slot == id {
                        *slot = 0;
                    }
                }
            }
        }
    }

    pub fn is_buffer(&self, buffer: GLuint) -> GLboolean {
        if buffer == 0 {
            return GL_FALSE;
        }
        if self
            .buffers
            .iter()
            .any(|b| b.in_use && b.id == buffer && b.ever_bound)
        {
            GL_TRUE
        } else {
            GL_FALSE
        }
    }

    // ---- Textures ----

    fn is_valid_tex_internal_format(internal_format: GLenum) -> bool {
        matches!(
            internal_format,
            GL_R8
                | GL_RG8
                | GL_RGB8
                | GL_RGBA8
                | GL_SRGB8_ALPHA8
                | GL_R32F
                | GL_RG32F
                | GL_RGB32F
                | GL_RGBA16F
                | GL_RGBA32F
                | GL_DEPTH24_STENCIL8
                | GL_DEPTH_COMPONENT32F
                | GL_RED
                | GL_RG
                | GL_RGB
                | GL_RGBA
                | GL_DEPTH_COMPONENT
                | GL_DEPTH_STENCIL
        )
    }

    fn is_valid_tex_pixel_format(format: GLenum) -> bool {
        matches!(
            format,
            GL_RED
                | GL_RG
                | GL_RGB
                | GL_RGBA
                | GL_BGRA
                | GL_DEPTH_COMPONENT
                | GL_DEPTH_STENCIL
        )
    }

    fn is_valid_tex_pixel_type(pixel_type: GLenum) -> bool {
        matches!(
            pixel_type,
            GL_UNSIGNED_BYTE
                | GL_UNSIGNED_SHORT
                | GL_UNSIGNED_INT
                | GL_FLOAT
                | GL_HALF_FLOAT
                | GL_UNSIGNED_INT_24_8
        )
    }

    fn is_valid_win32_handle_type(handle_type: GLenum) -> bool {
        matches!(
            handle_type,
            GL_HANDLE_TYPE_OPAQUE_WIN32_EXT
                | GL_HANDLE_TYPE_OPAQUE_WIN32_KMT_EXT
                | GL_HANDLE_TYPE_D3D12_TILEPOOL_EXT
                | GL_HANDLE_TYPE_D3D12_RESOURCE_EXT
                | GL_HANDLE_TYPE_D3D11_IMAGE_EXT
                | GL_HANDLE_TYPE_D3D11_IMAGE_KMT_EXT
        )
    }

    pub fn texture_info(&self, texture: GLuint) -> Option<TextureObject> {
        if texture == 0 {
            return None;
        }
        self.textures
            .iter()
            .find(|t| t.in_use && t.id == texture)
            .copied()
    }

    pub fn gen_textures(&mut self, out: &mut [GLuint], dsa_target: GLenum) {
        let sg = self.current_share_group();
        for dst in out.iter_mut() {
            let Some(slot) = self.textures.iter().position(|t| !t.in_use) else {
                self.set_error(GL_OUT_OF_MEMORY);
                *dst = 0;
                return;
            };
            let id = self.alloc_obj_id();
            self.textures[slot] = TextureObject {
                in_use: true,
                id,
                share_group: sg,
                target: dsa_target,
                internal_format: 0,
                format: 0,
                pixel_type: 0,
                width: 0,
                height: 0,
                depth: 1,
                levels: 1,
                samples: 1,
                immutable: false,
                ever_bound: dsa_target != 0,
                upload_count: 0,
                readback_count: 0,
                last_subimage_rect: [0; 4],
                backed_memory_obj: 0,
                backed_memory_offset: 0,
            };
            *dst = id;
        }
    }

    pub fn bind_texture(&mut self, target: GLenum, texture: GLuint) {
        let Some(cidx) = self.current_ctx_idx() else {
            return;
        };
        if texture != 0 {
            let Some(t) = self.textures.iter_mut().find(|t| t.in_use && t.id == texture) else {
                self.set_error(GL_INVALID_OPERATION);
                return;
            };
            t.target = target;
            t.ever_bound = true;
        }
        match target {
            GL_TEXTURE_2D => self.contexts[cidx].bound_tex_2d = texture,
            GL_TEXTURE_2D_MULTISAMPLE => self.contexts[cidx].bound_tex_2d_ms = texture,
            GL_TEXTURE_3D => self.contexts[cidx].bound_tex_3d = texture,
            _ => self.set_error(GL_INVALID_ENUM),
        }
    }

    pub fn tex_image_2d(
        &mut self,
        target: GLenum,
        level: GLint,
        internal_format: GLenum,
        width: GLsizei,
        height: GLsizei,
        border: GLint,
        format: GLenum,
        pixel_type: GLenum,
    ) -> bool {
        if target != GL_TEXTURE_2D {
            self.set_error(GL_INVALID_ENUM);
            return false;
        }
        if !Self::is_valid_tex_pixel_format(format) || !Self::is_valid_tex_pixel_type(pixel_type) {
            self.set_error(GL_INVALID_ENUM);
            return false;
        }
        if border != 0
            || level < 0
            || width < 0
            || height < 0
            || width > GCL_GL_MAX_TEXTURE_SIZE
            || height > GCL_GL_MAX_TEXTURE_SIZE
            || !Self::is_valid_tex_internal_format(internal_format)
        {
            self.set_error(GL_INVALID_VALUE);
            return false;
        }
        let Some(cidx) = self.current_ctx_idx() else {
            return false;
        };
        let tid = self.contexts[cidx].bound_tex_2d;
        if tid == 0 {
            self.set_error(GL_INVALID_OPERATION);
            return false;
        }
        let Some(t) = self.textures.iter_mut().find(|t| t.in_use && t.id == tid) else {
            self.set_error(GL_INVALID_OPERATION);
            return false;
        };
        if t.immutable {
            self.set_error(GL_INVALID_OPERATION);
            return false;
        }
        t.internal_format = internal_format;
        t.format = format;
        t.pixel_type = pixel_type;
        if level == 0 {
            t.width = width;
            t.height = height;
        }
        let req_levels = level.saturating_add(1);
        if req_levels > t.levels {
            t.levels = req_levels;
        }
        t.samples = 1;
        t.upload_count = t.upload_count.saturating_add(1);
        t.last_subimage_rect = [0, 0, width, height];
        true
    }

    pub fn tex_sub_image_2d(
        &mut self,
        target: GLenum,
        level: GLint,
        xoffset: GLint,
        yoffset: GLint,
        width: GLsizei,
        height: GLsizei,
        format: GLenum,
        pixel_type: GLenum,
    ) -> bool {
        if target != GL_TEXTURE_2D {
            self.set_error(GL_INVALID_ENUM);
            return false;
        }
        if !Self::is_valid_tex_pixel_format(format) || !Self::is_valid_tex_pixel_type(pixel_type) {
            self.set_error(GL_INVALID_ENUM);
            return false;
        }
        if level < 0 || xoffset < 0 || yoffset < 0 || width < 0 || height < 0 {
            self.set_error(GL_INVALID_VALUE);
            return false;
        }
        let Some(cidx) = self.current_ctx_idx() else {
            return false;
        };
        let tid = self.contexts[cidx].bound_tex_2d;
        if tid == 0 {
            self.set_error(GL_INVALID_OPERATION);
            return false;
        }
        let Some(t) = self.textures.iter_mut().find(|t| t.in_use && t.id == tid) else {
            self.set_error(GL_INVALID_OPERATION);
            return false;
        };
        if t.width <= 0 || t.height <= 0 {
            self.set_error(GL_INVALID_OPERATION);
            return false;
        }
        if level >= t.levels {
            self.set_error(GL_INVALID_VALUE);
            return false;
        }
        let mip_w = (t.width >> (level as u32).min(30)).max(1) as i64;
        let mip_h = (t.height >> (level as u32).min(30)).max(1) as i64;
        if (xoffset as i64) + (width as i64) > mip_w || (yoffset as i64) + (height as i64) > mip_h {
            self.set_error(GL_INVALID_VALUE);
            return false;
        }
        t.format = format;
        t.pixel_type = pixel_type;
        t.upload_count = t.upload_count.saturating_add(1);
        t.last_subimage_rect = [xoffset, yoffset, width, height];
        true
    }

    pub fn bound_texture_2d(&self) -> GLuint {
        self.current_ctx_idx()
            .map(|cidx| self.contexts[cidx].bound_tex_2d)
            .unwrap_or(0)
    }

    pub fn get_tex_image(
        &mut self,
        target: GLenum,
        level: GLint,
        format: GLenum,
        pixel_type: GLenum,
    ) -> Option<GLuint> {
        if target != GL_TEXTURE_2D {
            self.set_error(GL_INVALID_ENUM);
            return None;
        }
        if !Self::is_valid_tex_pixel_format(format) || !Self::is_valid_tex_pixel_type(pixel_type) {
            self.set_error(GL_INVALID_ENUM);
            return None;
        }
        if level < 0 {
            self.set_error(GL_INVALID_VALUE);
            return None;
        }
        let cidx = self.current_ctx_idx()?;
        let tid = self.contexts[cidx].bound_tex_2d;
        if tid == 0 {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        }
        let Some(t) = self.textures.iter_mut().find(|t| t.in_use && t.id == tid) else {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        };
        if t.width <= 0 || t.height <= 0 {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        }
        if level >= t.levels {
            self.set_error(GL_INVALID_VALUE);
            return None;
        }
        t.readback_count = t.readback_count.saturating_add(1);
        Some(tid)
    }

    pub fn tex_storage_2d(
        &mut self,
        target: GLenum,
        levels: GLsizei,
        internal_format: GLenum,
        width: GLsizei,
        height: GLsizei,
        samples: GLsizei,
    ) {
        if !Self::is_valid_tex_internal_format(internal_format) {
            self.set_error(GL_INVALID_ENUM);
            return;
        }
        if width <= 0
            || height <= 0
            || width > GCL_GL_MAX_TEXTURE_SIZE
            || height > GCL_GL_MAX_TEXTURE_SIZE
            || levels <= 0
            || samples <= 0
            || samples > GCL_GL_MAX_SAMPLES
        {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        let Some(cidx) = self.current_ctx_idx() else {
            return;
        };
        let tid = match target {
            GL_TEXTURE_2D => self.contexts[cidx].bound_tex_2d,
            GL_TEXTURE_2D_MULTISAMPLE => self.contexts[cidx].bound_tex_2d_ms,
            _ => {
                self.set_error(GL_INVALID_ENUM);
                return;
            }
        };
        if tid == 0 {
            self.set_error(GL_INVALID_OPERATION);
            return;
        }
        if let Some(t) = self.textures.iter_mut().find(|t| t.in_use && t.id == tid) {
            if t.immutable {
                self.set_error(GL_INVALID_OPERATION);
                return;
            }
            t.internal_format = internal_format;
            t.width = width;
            t.height = height;
            t.levels = levels;
            t.samples = samples;
            t.immutable = true;
        }
    }

    // ---- GL_EXT_memory_object / GL_EXT_memory_object_win32 ----

    pub fn create_memory_objects_ext(&mut self, out: &mut [GLuint]) {
        let sg = self.current_share_group();
        for dst in out.iter_mut() {
            let Some(slot) = self.memory_objects.iter().position(|m| !m.in_use) else {
                self.set_error(GL_OUT_OF_MEMORY);
                *dst = 0;
                return;
            };
            let id = self.alloc_obj_id();
            self.memory_objects[slot] = MemoryObject {
                in_use: true,
                id,
                share_group: sg,
                size: 0,
                handle_type: 0,
                win32_handle: 0,
                imported: false,
            };
            *dst = id;
        }
    }

    pub fn delete_memory_objects_ext(&mut self, memories: &[GLuint]) {
        for &id in memories {
            if id == 0 {
                continue;
            }
            if let Some(m) = self.memory_objects.iter_mut().find(|m| m.in_use && m.id == id) {
                *m = MemoryObject::empty();
            }
        }
    }

    pub fn is_memory_object_ext(&self, memory: GLuint) -> GLboolean {
        if memory != 0
            && self
                .memory_objects
                .iter()
                .any(|m| m.in_use && m.id == memory)
        {
            GL_TRUE
        } else {
            GL_FALSE
        }
    }

    pub fn memory_object_info(&self, memory: GLuint) -> Option<MemoryObject> {
        if memory == 0 {
            return None;
        }
        self.memory_objects
            .iter()
            .find(|m| m.in_use && m.id == memory)
            .copied()
    }

    pub fn import_memory_win32_handle_ext(
        &mut self,
        memory: GLuint,
        size: u64,
        handle_type: GLenum,
        handle: u64,
    ) -> bool {
        if !Self::is_valid_win32_handle_type(handle_type) {
            self.set_error(GL_INVALID_ENUM);
            return false;
        }
        if size == 0 || handle == 0 {
            self.set_error(GL_INVALID_VALUE);
            return false;
        }
        let Some(m) = self
            .memory_objects
            .iter_mut()
            .find(|m| m.in_use && m.id == memory)
        else {
            self.set_error(GL_INVALID_VALUE);
            return false;
        };
        if m.imported {
            self.set_error(GL_INVALID_OPERATION);
            return false;
        }
        m.size = size;
        m.handle_type = handle_type;
        m.win32_handle = handle;
        m.imported = true;
        true
    }

    pub fn buffer_storage_mem_ext(
        &mut self,
        target: GLenum,
        size: isize,
        memory: GLuint,
        offset: u64,
    ) -> Option<GLuint> {
        if size <= 0 {
            self.set_error(GL_INVALID_VALUE);
            return None;
        }
        let Some(m) = self
            .memory_objects
            .iter()
            .find(|m| m.in_use && m.id == memory)
            .copied()
        else {
            self.set_error(GL_INVALID_VALUE);
            return None;
        };
        if !m.imported {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        }
        let Some(end) = offset.checked_add(size as u64) else {
            self.set_error(GL_INVALID_VALUE);
            return None;
        };
        if end > m.size {
            self.set_error(GL_INVALID_VALUE);
            return None;
        }
        let Some(bid) = self.bound_buffer_for_target(target) else {
            self.set_error(GL_INVALID_ENUM);
            return None;
        };
        if bid == 0 {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        }
        let Some(b) = self.buffers.iter_mut().find(|b| b.in_use && b.id == bid) else {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        };
        if b.immutable {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        }
        b.size = size as usize;
        b.immutable = true;
        b.backed_memory_obj = memory;
        b.backed_memory_offset = offset;
        Some(bid)
    }

    pub fn tex_storage_mem_2d_ext(
        &mut self,
        target: GLenum,
        levels: GLsizei,
        internal_format: GLenum,
        width: GLsizei,
        height: GLsizei,
        memory: GLuint,
        offset: u64,
    ) -> bool {
        if !Self::is_valid_tex_internal_format(internal_format) {
            self.set_error(GL_INVALID_ENUM);
            return false;
        }
        if levels <= 0
            || width <= 0
            || height <= 0
            || width > GCL_GL_MAX_TEXTURE_SIZE
            || height > GCL_GL_MAX_TEXTURE_SIZE
        {
            self.set_error(GL_INVALID_VALUE);
            return false;
        }
        let Some(m) = self
            .memory_objects
            .iter()
            .find(|m| m.in_use && m.id == memory)
            .copied()
        else {
            self.set_error(GL_INVALID_VALUE);
            return false;
        };
        if !m.imported {
            self.set_error(GL_INVALID_OPERATION);
            return false;
        }
        if offset >= m.size {
            self.set_error(GL_INVALID_VALUE);
            return false;
        }
        let Some(cidx) = self.current_ctx_idx() else {
            return false;
        };
        let tid = match target {
            GL_TEXTURE_2D => self.contexts[cidx].bound_tex_2d,
            GL_TEXTURE_2D_MULTISAMPLE => self.contexts[cidx].bound_tex_2d_ms,
            _ => {
                self.set_error(GL_INVALID_ENUM);
                return false;
            }
        };
        if tid == 0 {
            self.set_error(GL_INVALID_OPERATION);
            return false;
        }
        let Some(t) = self.textures.iter_mut().find(|t| t.in_use && t.id == tid) else {
            self.set_error(GL_INVALID_OPERATION);
            return false;
        };
        if t.immutable {
            self.set_error(GL_INVALID_OPERATION);
            return false;
        }
        t.internal_format = internal_format;
        t.width = width;
        t.height = height;
        t.levels = levels;
        t.samples = 1;
        t.immutable = true;
        t.backed_memory_obj = memory;
        t.backed_memory_offset = offset;
        true
    }

    pub fn delete_textures(&mut self, textures: &[GLuint]) {
        for &id in textures {
            if id == 0 {
                continue;
            }
            if let Some(t) = self.textures.iter_mut().find(|t| t.in_use && t.id == id) {
                *t = TextureObject::empty();
            }
            if let Some(cidx) = self.current_ctx_idx() {
                let c = &mut self.contexts[cidx];
                if c.bound_tex_2d == id {
                    c.bound_tex_2d = 0;
                }
                if c.bound_tex_2d_ms == id {
                    c.bound_tex_2d_ms = 0;
                }
                if c.bound_tex_3d == id {
                    c.bound_tex_3d = 0;
                }
            }
        }
    }

    pub fn is_texture(&self, texture: GLuint) -> GLboolean {
        if texture == 0 {
            return GL_FALSE;
        }
        if self
            .textures
            .iter()
            .any(|t| t.in_use && t.id == texture && t.ever_bound)
        {
            GL_TRUE
        } else {
            GL_FALSE
        }
    }

    // ---- Renderbuffers ----

    pub fn gen_renderbuffers(&mut self, out: &mut [GLuint]) {
        let sg = self.current_share_group();
        for dst in out.iter_mut() {
            let Some(slot) = self.rbos.iter().position(|r| !r.in_use) else {
                self.set_error(GL_OUT_OF_MEMORY);
                *dst = 0;
                return;
            };
            let id = self.alloc_obj_id();
            self.rbos[slot] = RboObject {
                in_use: true,
                id,
                share_group: sg,
                internal_format: 0,
                width: 0,
                height: 0,
                samples: 1,
                ever_bound: false,
            };
            *dst = id;
        }
    }

    pub fn bind_renderbuffer(&mut self, target: GLenum, renderbuffer: GLuint) {
        if target != GL_RENDERBUFFER {
            self.set_error(GL_INVALID_ENUM);
            return;
        }
        let Some(cidx) = self.current_ctx_idx() else {
            return;
        };
        if renderbuffer != 0 {
            let Some(r) = self.rbos.iter_mut().find(|r| r.in_use && r.id == renderbuffer) else {
                self.set_error(GL_INVALID_OPERATION);
                return;
            };
            r.ever_bound = true;
        }
        self.contexts[cidx].bound_rbo = renderbuffer;
    }

    pub fn renderbuffer_storage(
        &mut self,
        target: GLenum,
        samples: GLsizei,
        internal_format: GLenum,
        width: GLsizei,
        height: GLsizei,
    ) {
        if target != GL_RENDERBUFFER {
            self.set_error(GL_INVALID_ENUM);
            return;
        }
        if width <= 0
            || height <= 0
            || width > GCL_GL_MAX_TEXTURE_SIZE
            || height > GCL_GL_MAX_TEXTURE_SIZE
            || samples < 0
            || samples > GCL_GL_MAX_SAMPLES
        {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        let Some(cidx) = self.current_ctx_idx() else {
            return;
        };
        let rid = self.contexts[cidx].bound_rbo;
        if rid == 0 {
            self.set_error(GL_INVALID_OPERATION);
            return;
        }
        if let Some(r) = self.rbos.iter_mut().find(|r| r.in_use && r.id == rid) {
            r.internal_format = internal_format;
            r.width = width;
            r.height = height;
            r.samples = samples.max(1);
        }
    }

    pub fn delete_renderbuffers(&mut self, rbos: &[GLuint]) {
        for &id in rbos {
            if id == 0 {
                continue;
            }
            if let Some(r) = self.rbos.iter_mut().find(|r| r.in_use && r.id == id) {
                *r = RboObject::empty();
            }
            if let Some(cidx) = self.current_ctx_idx() {
                if self.contexts[cidx].bound_rbo == id {
                    self.contexts[cidx].bound_rbo = 0;
                }
            }
        }
    }

    pub fn is_renderbuffer(&self, rbo: GLuint) -> GLboolean {
        if rbo == 0 {
            return GL_FALSE;
        }
        if self.rbos.iter().any(|r| r.in_use && r.id == rbo && r.ever_bound) {
            GL_TRUE
        } else {
            GL_FALSE
        }
    }

    // ---- Framebuffers ----

    pub fn gen_framebuffers(&mut self, out: &mut [GLuint]) {
        let owner = self.current_ctx;
        for dst in out.iter_mut() {
            let Some(slot) = self.fbos.iter().position(|f| !f.in_use) else {
                self.set_error(GL_OUT_OF_MEMORY);
                *dst = 0;
                return;
            };
            let id = self.alloc_obj_id();
            self.fbos[slot] = FboObject {
                in_use: true,
                id,
                owner_ctx: owner,
                color_attachments: [0; 8],
                depth_attachment: 0,
                stencil_attachment: 0,
                ever_bound: false,
            };
            *dst = id;
        }
    }

    pub fn bind_framebuffer(&mut self, target: GLenum, framebuffer: GLuint) {
        let Some(cidx) = self.current_ctx_idx() else {
            return;
        };
        if framebuffer != 0 {
            let Some(f) = self.fbos.iter_mut().find(|f| f.in_use && f.id == framebuffer) else {
                self.set_error(GL_INVALID_OPERATION);
                return;
            };
            f.ever_bound = true;
        }
        match target {
            GL_FRAMEBUFFER => {
                self.contexts[cidx].bound_fbo_draw = framebuffer;
                self.contexts[cidx].bound_fbo_read = framebuffer;
            }
            GL_DRAW_FRAMEBUFFER => self.contexts[cidx].bound_fbo_draw = framebuffer,
            GL_READ_FRAMEBUFFER => self.contexts[cidx].bound_fbo_read = framebuffer,
            _ => self.set_error(GL_INVALID_ENUM),
        }
    }

    fn bound_fbo_for_target(&self, target: GLenum) -> Option<GLuint> {
        let cidx = self.current_ctx_idx()?;
        match target {
            GL_FRAMEBUFFER | GL_DRAW_FRAMEBUFFER => Some(self.contexts[cidx].bound_fbo_draw),
            GL_READ_FRAMEBUFFER => Some(self.contexts[cidx].bound_fbo_read),
            _ => None,
        }
    }

    pub fn framebuffer_attach(&mut self, target: GLenum, attachment: GLenum, obj_id: GLuint) {
        let Some(fid) = self.bound_fbo_for_target(target) else {
            self.set_error(GL_INVALID_ENUM);
            return;
        };
        if fid == 0 {
            self.set_error(GL_INVALID_OPERATION);
            return;
        }
        let Some(f) = self.fbos.iter_mut().find(|f| f.in_use && f.id == fid) else {
            self.set_error(GL_INVALID_OPERATION);
            return;
        };
        if attachment >= GL_COLOR_ATTACHMENT0 && attachment <= GL_COLOR_ATTACHMENT7 {
            f.color_attachments[(attachment - GL_COLOR_ATTACHMENT0) as usize] = obj_id;
        } else if attachment == GL_DEPTH_ATTACHMENT {
            f.depth_attachment = obj_id;
        } else if attachment == GL_STENCIL_ATTACHMENT {
            f.stencil_attachment = obj_id;
        } else if attachment == GL_DEPTH_STENCIL_ATTACHMENT {
            f.depth_attachment = obj_id;
            f.stencil_attachment = obj_id;
        } else {
            self.set_error(GL_INVALID_ENUM);
        }
    }

    pub fn check_framebuffer_status(&mut self, target: GLenum) -> GLenum {
        let Some(fid) = self.bound_fbo_for_target(target) else {
            self.set_error(GL_INVALID_ENUM);
            return 0;
        };
        if fid == 0 {
            return GL_FRAMEBUFFER_COMPLETE;
        }
        let Some(f) = self.fbos.iter().find(|f| f.in_use && f.id == fid) else {
            return 0;
        };
        if f.has_any_attachment() {
            GL_FRAMEBUFFER_COMPLETE
        } else {
            GL_FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT
        }
    }

    pub fn delete_framebuffers(&mut self, fbos: &[GLuint]) {
        for &id in fbos {
            if id == 0 {
                continue;
            }
            if let Some(f) = self.fbos.iter_mut().find(|f| f.in_use && f.id == id) {
                *f = FboObject::empty();
            }
            if let Some(cidx) = self.current_ctx_idx() {
                let c = &mut self.contexts[cidx];
                if c.bound_fbo_draw == id {
                    c.bound_fbo_draw = 0;
                }
                if c.bound_fbo_read == id {
                    c.bound_fbo_read = 0;
                }
            }
        }
    }

    pub fn is_framebuffer(&self, fbo: GLuint) -> GLboolean {
        if fbo == 0 {
            return GL_FALSE;
        }
        if self.fbos.iter().any(|f| f.in_use && f.id == fbo && f.ever_bound) {
            GL_TRUE
        } else {
            GL_FALSE
        }
    }

    // ---- Shaders & Programs ----

    pub fn create_shader(&mut self, shader_type: GLenum) -> GLuint {
        let valid = matches!(
            shader_type,
            GL_VERTEX_SHADER
                | GL_FRAGMENT_SHADER
                | GL_GEOMETRY_SHADER
                | GL_TESS_CONTROL_SHADER
                | GL_TESS_EVALUATION_SHADER
                | GL_COMPUTE_SHADER
        );
        if !valid {
            self.set_error(GL_INVALID_ENUM);
            return 0;
        }
        let sg = self.current_share_group();
        let Some(slot) = self.shaders.iter().position(|s| !s.in_use) else {
            self.set_error(GL_OUT_OF_MEMORY);
            return 0;
        };
        let id = self.alloc_obj_id();
        self.shaders[slot] = ShaderObject {
            in_use: true,
            id,
            share_group: sg,
            shader_type,
            source_len: 0,
            has_error_directive: false,
            compiled: false,
            delete_flagged: false,
        };
        id
    }

    pub fn shader_source(&mut self, shader: GLuint, total_len: usize, has_error_directive: bool) {
        let Some(s) = self.shaders.iter_mut().find(|s| s.in_use && s.id == shader) else {
            self.set_error(GL_INVALID_VALUE);
            return;
        };
        s.source_len = total_len;
        s.has_error_directive = has_error_directive;
        s.compiled = false;
    }

    pub fn compile_shader(&mut self, shader: GLuint) {
        let Some(s) = self.shaders.iter_mut().find(|s| s.in_use && s.id == shader) else {
            self.set_error(GL_INVALID_VALUE);
            return;
        };
        s.compiled = s.source_len > 0 && !s.has_error_directive;
    }

    pub fn get_shaderiv(&mut self, shader: GLuint, pname: GLenum) -> Option<GLint> {
        let Some(s) = self.shaders.iter().find(|s| s.in_use && s.id == shader) else {
            self.set_error(GL_INVALID_VALUE);
            return None;
        };
        match pname {
            GL_SHADER_TYPE => Some(s.shader_type as GLint),
            GL_DELETE_STATUS => Some(if s.delete_flagged { GL_TRUE as GLint } else { GL_FALSE as GLint }),
            GL_COMPILE_STATUS => Some(if s.compiled { GL_TRUE as GLint } else { GL_FALSE as GLint }),
            GL_INFO_LOG_LENGTH => Some(if s.compiled { 1 } else { 24 }),
            _ => {
                self.set_error(GL_INVALID_ENUM);
                None
            }
        }
    }

    pub fn get_shader_info_log(&self, shader: GLuint) -> &'static [u8] {
        if let Some(s) = self.shaders.iter().find(|s| s.in_use && s.id == shader) {
            if s.compiled {
                b"\0"
            } else {
                b"GCL6 GLSL compile error\0"
            }
        } else {
            b"\0"
        }
    }

    pub fn delete_shader(&mut self, shader: GLuint) {
        if shader == 0 {
            return;
        }
        let attached = self.programs.iter().any(|p| {
            p.in_use
                && p.attached_shaders[..p.attached_count]
                    .iter()
                    .any(|&sid| sid == shader)
        });
        if let Some(s) = self.shaders.iter_mut().find(|s| s.in_use && s.id == shader) {
            if attached {
                s.delete_flagged = true;
            } else {
                *s = ShaderObject::empty();
            }
        }
    }

    pub fn is_shader(&self, shader: GLuint) -> GLboolean {
        if shader != 0 && self.shaders.iter().any(|s| s.in_use && s.id == shader) {
            GL_TRUE
        } else {
            GL_FALSE
        }
    }

    pub fn create_program(&mut self) -> GLuint {
        let sg = self.current_share_group();
        let Some(slot) = self.programs.iter().position(|p| !p.in_use) else {
            self.set_error(GL_OUT_OF_MEMORY);
            return 0;
        };
        let id = self.alloc_obj_id();
        self.programs[slot] = ProgramObject {
            in_use: true,
            id,
            share_group: sg,
            attached_shaders: [0; 8],
            attached_count: 0,
            linked: false,
            validated: false,
            delete_flagged: false,
        };
        id
    }

    pub fn attach_shader(&mut self, program: GLuint, shader: GLuint) {
        if !self.shaders.iter().any(|s| s.in_use && s.id == shader) {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        let Some(p) = self.programs.iter_mut().find(|p| p.in_use && p.id == program) else {
            self.set_error(GL_INVALID_VALUE);
            return;
        };
        if p.attached_shaders[..p.attached_count]
            .iter()
            .any(|&sid| sid == shader)
        {
            self.set_error(GL_INVALID_OPERATION);
            return;
        }
        if p.attached_count >= p.attached_shaders.len() {
            self.set_error(GL_OUT_OF_MEMORY);
            return;
        }
        p.attached_shaders[p.attached_count] = shader;
        p.attached_count += 1;
    }

    pub fn detach_shader(&mut self, program: GLuint, shader: GLuint) {
        let Some(p) = self.programs.iter_mut().find(|p| p.in_use && p.id == program) else {
            self.set_error(GL_INVALID_VALUE);
            return;
        };
        if let Some(pos) = p.attached_shaders[..p.attached_count]
            .iter()
            .position(|&sid| sid == shader)
        {
            let mut i = pos;
            while i + 1 < p.attached_count {
                p.attached_shaders[i] = p.attached_shaders[i + 1];
                i += 1;
            }
            p.attached_count -= 1;
            p.attached_shaders[p.attached_count] = 0;
        } else {
            self.set_error(GL_INVALID_OPERATION);
        }
    }

    pub fn link_program(&mut self, program: GLuint) {
        let Some(pidx) = self.programs.iter().position(|p| p.in_use && p.id == program) else {
            self.set_error(GL_INVALID_VALUE);
            return;
        };
        let count = self.programs[pidx].attached_count;
        if count == 0 {
            self.programs[pidx].linked = false;
            return;
        }
        let mut all_compiled = true;
        let mut i = 0;
        while i < count {
            let sid = self.programs[pidx].attached_shaders[i];
            let compiled = self
                .shaders
                .iter()
                .find(|s| s.in_use && s.id == sid)
                .map(|s| s.compiled)
                .unwrap_or(false);
            if !compiled {
                all_compiled = false;
                break;
            }
            i += 1;
        }
        self.programs[pidx].linked = all_compiled;
        self.programs[pidx].validated = all_compiled;
    }

    pub fn get_programiv(&mut self, program: GLuint, pname: GLenum) -> Option<GLint> {
        let Some(p) = self.programs.iter().find(|p| p.in_use && p.id == program) else {
            self.set_error(GL_INVALID_VALUE);
            return None;
        };
        match pname {
            GL_DELETE_STATUS => Some(if p.delete_flagged { GL_TRUE as GLint } else { GL_FALSE as GLint }),
            GL_LINK_STATUS => Some(if p.linked { GL_TRUE as GLint } else { GL_FALSE as GLint }),
            GL_VALIDATE_STATUS => Some(if p.validated { GL_TRUE as GLint } else { GL_FALSE as GLint }),
            GL_INFO_LOG_LENGTH => Some(if p.linked { 1 } else { 22 }),
            GL_ATTACHED_SHADERS => Some(p.attached_count as GLint),
            _ => {
                self.set_error(GL_INVALID_ENUM);
                None
            }
        }
    }

    pub fn get_program_info_log(&self, program: GLuint) -> &'static [u8] {
        if let Some(p) = self.programs.iter().find(|p| p.in_use && p.id == program) {
            if p.linked {
                b"\0"
            } else {
                b"GCL6 GLSL link error\0"
            }
        } else {
            b"\0"
        }
    }

    pub fn use_program(&mut self, program: GLuint) {
        let Some(cidx) = self.current_ctx_idx() else {
            return;
        };
        if program == 0 {
            self.contexts[cidx].active_program = 0;
            return;
        }
        let linked = self
            .programs
            .iter()
            .find(|p| p.in_use && p.id == program)
            .map(|p| p.linked);
        match linked {
            Some(true) => self.contexts[cidx].active_program = program,
            Some(false) => self.set_error(GL_INVALID_OPERATION),
            None => self.set_error(GL_INVALID_VALUE),
        }
    }

    pub fn delete_program(&mut self, program: GLuint) {
        if program == 0 {
            return;
        }
        if let Some(p) = self.programs.iter_mut().find(|p| p.in_use && p.id == program) {
            *p = ProgramObject::empty();
        }
        if let Some(cidx) = self.current_ctx_idx() {
            if self.contexts[cidx].active_program == program {
                self.contexts[cidx].active_program = 0;
            }
        }
    }

    pub fn is_program(&self, program: GLuint) -> GLboolean {
        if program != 0 && self.programs.iter().any(|p| p.in_use && p.id == program) {
            GL_TRUE
        } else {
            GL_FALSE
        }
    }

    // ---- Pipeline / Draw / Compute ----

    pub fn viewport(&mut self, x: GLint, y: GLint, width: GLsizei, height: GLsizei) {
        if width < 0 || height < 0 {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        if let Some(cidx) = self.current_ctx_idx() {
            self.contexts[cidx].viewport = [x, y, width, height];
        }
    }

    pub fn clear_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        if let Some(cidx) = self.current_ctx_idx() {
            self.contexts[cidx].clear_color = [r, g, b, a];
        }
    }

    pub fn clear_depth(&mut self, depth: f64) {
        if let Some(cidx) = self.current_ctx_idx() {
            self.contexts[cidx].clear_depth = depth;
        }
    }

    pub fn get_viewport(&self) -> [GLint; 4] {
        self.current_ctx_idx()
            .map(|cidx| self.contexts[cidx].viewport)
            .unwrap_or([0, 0, 1920, 1080])
    }

    pub fn get_clear_color(&self) -> [f32; 4] {
        self.current_ctx_idx()
            .map(|cidx| self.contexts[cidx].clear_color)
            .unwrap_or([0.0, 0.0, 0.0, 1.0])
    }

    pub fn bound_draw_fbo(&self) -> GLuint {
        self.current_ctx_idx()
            .map(|cidx| self.contexts[cidx].bound_fbo_draw)
            .unwrap_or(0)
    }

    pub fn bound_read_fbo(&self) -> GLuint {
        self.current_ctx_idx()
            .map(|cidx| self.contexts[cidx].bound_fbo_read)
            .unwrap_or(0)
    }

    pub fn fbo_color0_attachment(&self, fbo_id: GLuint) -> GLuint {
        if fbo_id == 0 {
            return 0;
        }
        self.fbos
            .iter()
            .find(|f| f.in_use && f.id == fbo_id)
            .map(|f| f.color_attachments[0])
            .unwrap_or(0)
    }

    pub fn bound_array_buffer(&self) -> GLuint {
        self.current_ctx_idx()
            .map(|cidx| self.contexts[cidx].bound_array_buffer)
            .unwrap_or(0)
    }

    pub fn draw_call_count(&self) -> u64 {
        self.current_ctx_idx()
            .map(|cidx| self.contexts[cidx].draw_calls)
            .unwrap_or(0)
    }

    pub fn clear_into(
        &mut self,
        mask: GLbitfield,
        fb: Option<(&mut [u8], u32, u32)>,
    ) -> bool {
        let allowed = GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT;
        if (mask & !allowed) != 0 {
            self.set_error(GL_INVALID_VALUE);
            return false;
        }
        let color = self.get_clear_color();
        if (mask & GL_COLOR_BUFFER_BIT) != 0 {
            if let Some((buf, w, h)) = fb {
                clear_rgba8(buf, w, h, color);
            }
        }
        true
    }

    pub fn draw_arrays_into(
        &mut self,
        mode: GLenum,
        first: GLint,
        count: GLsizei,
        vbo_bytes: Option<&[u8]>,
        fb: Option<(&mut [u8], u32, u32)>,
    ) -> bool {
        let valid_mode = matches!(
            mode,
            GL_POINTS
                | GL_LINES
                | GL_LINE_LOOP
                | GL_LINE_STRIP
                | GL_TRIANGLES
                | GL_TRIANGLE_STRIP
                | GL_TRIANGLE_FAN
        );
        if !valid_mode {
            self.set_error(GL_INVALID_ENUM);
            return false;
        }
        if first < 0 || count < 0 {
            self.set_error(GL_INVALID_VALUE);
            return false;
        }
        self.record_draw();
        if count == 0 {
            return true;
        }
        let vp = self.get_viewport();
        let (line_smooth, line_width, poly_wire, two_sided_lit) = self
            .current_ctx_idx()
            .map(|cidx| {
                let c = &self.contexts[cidx];
                (
                    c.line_smooth,
                    c.line_width,
                    c.polygon_mode_front == GL_LINE || c.polygon_mode_back == GL_LINE,
                    c.lighting_enabled && c.light_model_two_side != 0,
                )
            })
            .unwrap_or((false, 1.0, false, false));
        let Some((buf, fb_w, fb_h)) = fb else {
            return true;
        };
        let first_u = first as usize;
        let count_u = count as usize;
        if mode == GL_TRIANGLES {
            let tri_count = count_u / 3;
            if tri_count == 0 {
                return true;
            }
            if let Some(bytes) = vbo_bytes {
                if Self::rasterize_from_vbo_rgba8(
                    bytes,
                    first_u,
                    tri_count,
                    buf,
                    fb_w,
                    fb_h,
                    vp,
                    poly_wire,
                    line_width,
                    line_smooth,
                    two_sided_lit,
                ) {
                    return true;
                }
            }
            // No populated VBO / vertex attrib array bound -> rasterize default NDC triangle.
            if poly_wire {
                rasterize_triangle_wireframe_rgba8(
                    buf,
                    fb_w,
                    fb_h,
                    vp,
                    DEFAULT_TRIANGLE_VERTS[0],
                    DEFAULT_TRIANGLE_VERTS[1],
                    DEFAULT_TRIANGLE_VERTS[2],
                    line_width,
                    line_smooth,
                );
            } else {
                rasterize_triangles_rgba8(buf, fb_w, fb_h, vp, &DEFAULT_TRIANGLE_VERTS);
            }
        } else if mode == GL_LINES || mode == GL_LINE_STRIP || mode == GL_LINE_LOOP {
            if count_u < 2 {
                return true;
            }
            if let Some(bytes) = vbo_bytes {
                if Self::rasterize_lines_from_vbo_rgba8(
                    mode,
                    bytes,
                    first_u,
                    count_u,
                    buf,
                    fb_w,
                    fb_h,
                    vp,
                    line_width,
                    line_smooth,
                ) {
                    return true;
                }
            }
            rasterize_lines_rgba8(buf, fb_w, fb_h, vp, &DEFAULT_LINE_VERTS, line_width, line_smooth);
        }
        true
    }

    fn read_f32_le(bytes: &[u8], off: usize) -> f32 {
        f32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
    }

    #[inline]
    fn shade_cad_vertex(mut v: Vertex2D, two_sided_lit: bool) -> Vertex2D {
        if two_sided_lit {
            // Subtle two-sided CAD diffuse boost ensuring both front/back faces stay lit.
            v.r = (v.r * 0.85 + 0.15).min(1.0);
            v.g = (v.g * 0.85 + 0.15).min(1.0);
            v.b = (v.b * 0.85 + 0.15).min(1.0);
        }
        v
    }

    #[allow(clippy::too_many_arguments)]
    fn rasterize_from_vbo_rgba8(
        bytes: &[u8],
        first: usize,
        tri_count: usize,
        fb: &mut [u8],
        fb_w: u32,
        fb_h: u32,
        vp: [i32; 4],
        wireframe: bool,
        line_width: f32,
        line_smooth: bool,
        two_sided_lit: bool,
    ) -> bool {
        let vert_end = first.saturating_add(tri_count.saturating_mul(3));
        // Layout A: packed Vertex2D (6 * f32 = 24 bytes per vertex: x, y, r, g, b, a)
        if let Some(needed) = vert_end.checked_mul(24) {
            if bytes.len() >= needed {
                let mut any_nonzero = false;
                let mut valid = true;
                let mut vi = first;
                while vi < vert_end {
                    let base = vi * 24;
                    let x = Self::read_f32_le(bytes, base);
                    let y = Self::read_f32_le(bytes, base + 4);
                    if !x.is_finite() || !y.is_finite() {
                        valid = false;
                        break;
                    }
                    if x != 0.0 || y != 0.0 {
                        any_nonzero = true;
                    }
                    vi += 1;
                }
                if valid && any_nonzero {
                    let mut t = 0usize;
                    while t < tri_count {
                        let mut tri = [DEFAULT_TRIANGLE_VERTS[0]; 3];
                        let mut k = 0usize;
                        while k < 3 {
                            let base = (first + t * 3 + k) * 24;
                            tri[k] = Self::shade_cad_vertex(
                                Vertex2D {
                                    x: Self::read_f32_le(bytes, base),
                                    y: Self::read_f32_le(bytes, base + 4),
                                    r: Self::read_f32_le(bytes, base + 8),
                                    g: Self::read_f32_le(bytes, base + 12),
                                    b: Self::read_f32_le(bytes, base + 16),
                                    a: Self::read_f32_le(bytes, base + 20),
                                },
                                two_sided_lit,
                            );
                            k += 1;
                        }
                        if wireframe {
                            rasterize_triangle_wireframe_rgba8(
                                fb, fb_w, fb_h, vp, tri[0], tri[1], tri[2], line_width, line_smooth,
                            );
                        } else {
                            rasterize_triangle_rgba8(fb, fb_w, fb_h, vp, tri[0], tri[1], tri[2]);
                        }
                        t += 1;
                    }
                    return true;
                }
            }
        }
        // Layout B: packed vec2 positions (2 * f32 = 8 bytes per vertex: x, y)
        if let Some(needed) = vert_end.checked_mul(8) {
            if bytes.len() >= needed {
                let mut any_nonzero = false;
                let mut valid = true;
                let mut vi = first;
                while vi < vert_end {
                    let base = vi * 8;
                    let x = Self::read_f32_le(bytes, base);
                    let y = Self::read_f32_le(bytes, base + 4);
                    if !x.is_finite() || !y.is_finite() {
                        valid = false;
                        break;
                    }
                    if x != 0.0 || y != 0.0 {
                        any_nonzero = true;
                    }
                    vi += 1;
                }
                if valid && any_nonzero {
                    let cols = [
                        [1.0f32, 0.0, 0.0, 1.0],
                        [0.0f32, 1.0, 0.0, 1.0],
                        [0.0f32, 0.0, 1.0, 1.0],
                    ];
                    let mut t = 0usize;
                    while t < tri_count {
                        let mut tri = [DEFAULT_TRIANGLE_VERTS[0]; 3];
                        let mut k = 0usize;
                        while k < 3 {
                            let base = (first + t * 3 + k) * 8;
                            let c = cols[k];
                            tri[k] = Self::shade_cad_vertex(
                                Vertex2D::new(
                                    Self::read_f32_le(bytes, base),
                                    Self::read_f32_le(bytes, base + 4),
                                    c[0],
                                    c[1],
                                    c[2],
                                    c[3],
                                ),
                                two_sided_lit,
                            );
                            k += 1;
                        }
                        if wireframe {
                            rasterize_triangle_wireframe_rgba8(
                                fb, fb_w, fb_h, vp, tri[0], tri[1], tri[2], line_width, line_smooth,
                            );
                        } else {
                            rasterize_triangle_rgba8(fb, fb_w, fb_h, vp, tri[0], tri[1], tri[2]);
                        }
                        t += 1;
                    }
                    return true;
                }
            }
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    fn rasterize_lines_from_vbo_rgba8(
        mode: GLenum,
        bytes: &[u8],
        first: usize,
        count: usize,
        fb: &mut [u8],
        fb_w: u32,
        fb_h: u32,
        vp: [i32; 4],
        line_width: f32,
        line_smooth: bool,
    ) -> bool {
        let vert_end = first.saturating_add(count);
        let read_v24 = |vi: usize| -> Vertex2D {
            let base = vi * 24;
            Vertex2D {
                x: Self::read_f32_le(bytes, base),
                y: Self::read_f32_le(bytes, base + 4),
                r: Self::read_f32_le(bytes, base + 8),
                g: Self::read_f32_le(bytes, base + 12),
                b: Self::read_f32_le(bytes, base + 16),
                a: Self::read_f32_le(bytes, base + 20),
            }
        };
        let read_v8 = |vi: usize| -> Vertex2D {
            let base = vi * 8;
            Vertex2D::new(
                Self::read_f32_le(bytes, base),
                Self::read_f32_le(bytes, base + 4),
                0.85,
                0.92,
                1.0,
                1.0,
            )
        };

        let stride = if vert_end.checked_mul(24).is_some_and(|n| bytes.len() >= n) {
            24usize
        } else if vert_end.checked_mul(8).is_some_and(|n| bytes.len() >= n) {
            8usize
        } else {
            return false;
        };

        let mut any_nonzero = false;
        let mut vi = first;
        while vi < vert_end {
            let base = vi * stride;
            let x = Self::read_f32_le(bytes, base);
            let y = Self::read_f32_le(bytes, base + 4);
            if !x.is_finite() || !y.is_finite() {
                return false;
            }
            if x != 0.0 || y != 0.0 {
                any_nonzero = true;
            }
            vi += 1;
        }
        if !any_nonzero {
            return false;
        }

        let load_v = |idx: usize| if stride == 24 { read_v24(idx) } else { read_v8(idx) };
        if mode == GL_LINES {
            let segs = count / 2;
            let mut s = 0usize;
            while s < segs {
                let v0 = load_v(first + s * 2);
                let v1 = load_v(first + s * 2 + 1);
                rasterize_line_rgba8(fb, fb_w, fb_h, vp, v0, v1, line_width, line_smooth);
                s += 1;
            }
        } else {
            let mut s = 0usize;
            while s + 1 < count {
                let v0 = load_v(first + s);
                let v1 = load_v(first + s + 1);
                rasterize_line_rgba8(fb, fb_w, fb_h, vp, v0, v1, line_width, line_smooth);
                s += 1;
            }
            if mode == GL_LINE_LOOP && count >= 3 {
                let v0 = load_v(first + count - 1);
                let v1 = load_v(first);
                rasterize_line_rgba8(fb, fb_w, fb_h, vp, v0, v1, line_width, line_smooth);
            }
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn read_pixels_from(
        &mut self,
        x: GLint,
        y: GLint,
        width: GLsizei,
        height: GLsizei,
        format: GLenum,
        pixel_type: GLenum,
        fb: Option<(&[u8], u32, u32)>,
        out: &mut [u8],
    ) -> bool {
        if width < 0 || height < 0 {
            self.set_error(GL_INVALID_VALUE);
            return false;
        }
        let valid_fmt = matches!(
            format,
            GL_RGBA | GL_BGRA | GL_RGB | GL_RG | GL_RED | GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL
        );
        let valid_type = matches!(
            pixel_type,
            GL_UNSIGNED_BYTE
                | GL_UNSIGNED_SHORT
                | GL_UNSIGNED_INT
                | GL_FLOAT
                | GL_HALF_FLOAT
                | GL_UNSIGNED_INT_24_8
        );
        if !valid_fmt || !valid_type {
            self.set_error(GL_INVALID_ENUM);
            return false;
        }
        if width == 0 || height == 0 {
            return true;
        }
        let Some((src, fb_w, fb_h)) = fb else {
            return true;
        };
        if (format == GL_RGBA || format == GL_BGRA) && pixel_type == GL_UNSIGNED_BYTE {
            let swap_rb = format == GL_BGRA;
            return read_pixels_rgba8(src, fb_w, fb_h, x, y, width, height, swap_rb, out);
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn blit_framebuffer_into(
        &mut self,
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
        src_fb: Option<(&[u8], u32, u32)>,
        dst_fb: Option<(&mut [u8], u32, u32)>,
    ) -> bool {
        if filter != GL_NEAREST && filter != GL_LINEAR {
            self.set_error(GL_INVALID_ENUM);
            return false;
        }
        let allowed = GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT;
        if (mask & !allowed) != 0 {
            self.set_error(GL_INVALID_VALUE);
            return false;
        }
        if (mask & GL_COLOR_BUFFER_BIT) != 0 {
            if let (Some((src, sw, sh)), Some((dst, dw, dh))) = (src_fb, dst_fb) {
                return blit_framebuffer_rgba8(
                    src, sw, sh, dst, dw, dh, sx0, sy0, sx1, sy1, dx0, dy0, dx1, dy1,
                );
            }
        }
        true
    }

    pub fn record_draw(&mut self) {
        if let Some(cidx) = self.current_ctx_idx() {
            self.contexts[cidx].draw_calls = self.contexts[cidx].draw_calls.saturating_add(1);
        }
    }

    pub fn record_compute_dispatch(&mut self, gx: GLuint, gy: GLuint, gz: GLuint) {
        if gx == 0 || gy == 0 || gz == 0 {
            return;
        }
        if let Some(cidx) = self.current_ctx_idx() {
            self.contexts[cidx].compute_dispatches =
                self.contexts[cidx].compute_dispatches.saturating_add(1);
        }
    }

    pub fn dispatch_compute(&mut self, gx: GLuint, gy: GLuint, gz: GLuint) -> Option<GLuint> {
        let cidx = self.current_ctx_idx()?;
        if gx > GCL_GL_MAX_COMPUTE_WORK_GROUP_COUNT
            || gy > GCL_GL_MAX_COMPUTE_WORK_GROUP_COUNT
            || gz > GCL_GL_MAX_COMPUTE_WORK_GROUP_COUNT
        {
            self.set_error(GL_INVALID_VALUE);
            return None;
        }
        let prog_id = self.contexts[cidx].active_program;
        if prog_id == 0 {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        }
        let linked = self
            .programs
            .iter()
            .find(|p| p.in_use && p.id == prog_id)
            .map(|p| p.linked)
            .unwrap_or(false);
        if !linked {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        }
        if gx == 0 || gy == 0 || gz == 0 {
            return None;
        }
        self.contexts[cidx].compute_dispatches =
            self.contexts[cidx].compute_dispatches.saturating_add(1);
        Some(prog_id)
    }

    pub fn memory_barrier(&mut self, _barriers: GLbitfield) {
        if let Some(cidx) = self.current_ctx_idx() {
            self.contexts[cidx].memory_barriers =
                self.contexts[cidx].memory_barriers.saturating_add(1);
        }
    }

    pub fn compute_dispatch_count(&self) -> u64 {
        self.current_ctx_idx()
            .map(|cidx| self.contexts[cidx].compute_dispatches)
            .unwrap_or(0)
    }

    pub fn memory_barrier_count(&self) -> u64 {
        self.current_ctx_idx()
            .map(|cidx| self.contexts[cidx].memory_barriers)
            .unwrap_or(0)
    }
}

/// Minimal `#![no_std]` spinlock for global ICD state.
pub struct SpinLock<T> {
    locked: AtomicBool,
    inner: UnsafeCell<T>,
}

unsafe impl<T: Send> Sync for SpinLock<T> {}

impl<T> SpinLock<T> {
    pub const fn new(val: T) -> Self {
        Self {
            locked: AtomicBool::new(false),
            inner: UnsafeCell::new(val),
        }
    }

    pub fn with_lock<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        let res = f(unsafe { &mut *self.inner.get() });
        self.locked.store(false, Ordering::Release);
        res
    }
}

pub static GLOBAL_GL: SpinLock<GlState> = SpinLock::new(GlState::new());
