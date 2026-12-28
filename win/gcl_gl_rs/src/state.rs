//! OpenGL 4.5 Core + Compatibility ICD state machine (`#![no_std]`, zero heap allocation).

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::extensions::{GL_EXTENSIONS_FLAT_STR, GL_NUM_EXTENSIONS_COUNT, get_extension_cstr};
use crate::pixel_format::get_pixel_format;
use crate::types::{
    GCL_GL_MAJOR_VERSION, GCL_GL_MAX_COLOR_ATTACHMENTS, GCL_GL_MAX_SAMPLES,
    GCL_GL_MAX_TEXTURE_SIZE, GCL_GL_MINOR_VERSION, GL_ARRAY_BUFFER, GL_ARRAY_BUFFER_BINDING,
    GL_ATTACHED_SHADERS, GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT7, GL_COMPILE_STATUS,
    GL_COMPUTE_SHADER, GL_CONTEXT_COMPATIBILITY_PROFILE_BIT, GL_CONTEXT_CORE_PROFILE_BIT,
    GL_CONTEXT_FLAGS, GL_CONTEXT_PROFILE_MASK, GL_COPY_READ_BUFFER, GL_COPY_WRITE_BUFFER,
    GL_CURRENT_PROGRAM, GL_DELETE_STATUS, GL_DEPTH_ATTACHMENT, GL_DEPTH_STENCIL_ATTACHMENT,
    GL_DRAW_FRAMEBUFFER, GL_DRAW_FRAMEBUFFER_BINDING, GL_ELEMENT_ARRAY_BUFFER, GL_EXTENSIONS,
    GL_FALSE, GL_FRAGMENT_SHADER, GL_FRAMEBUFFER, GL_FRAMEBUFFER_COMPLETE,
    GL_FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT, GL_GEOMETRY_SHADER, GL_INFO_LOG_LENGTH,
    GL_INVALID_ENUM, GL_INVALID_OPERATION, GL_INVALID_VALUE, GL_LINK_STATUS, GL_MAJOR_VERSION,
    GL_MAX_COLOR_ATTACHMENTS, GL_MAX_SAMPLES, GL_MAX_TEXTURE_SIZE, GL_MINOR_VERSION, GL_NO_ERROR,
    GL_NUM_EXTENSIONS, GL_OUT_OF_MEMORY, GL_READ_FRAMEBUFFER, GL_READ_FRAMEBUFFER_BINDING,
    GL_RENDERBUFFER, GL_RENDERBUFFER_BINDING, GL_RENDERER, GL_SHADER_STORAGE_BUFFER,
    GL_SHADER_TYPE, GL_SHADING_LANGUAGE_VERSION, GL_STENCIL_ATTACHMENT, GL_TESS_CONTROL_SHADER,
    GL_TESS_EVALUATION_SHADER, GL_TEXTURE_2D, GL_TEXTURE_2D_MULTISAMPLE, GL_TEXTURE_3D,
    GL_TEXTURE_BINDING_2D, GL_TRUE, GL_UNIFORM_BUFFER, GL_VALIDATE_STATUS, GL_VENDOR, GL_VERSION,
    GL_VERTEX_ARRAY_BINDING, GL_VERTEX_SHADER, GL_VIEWPORT, GLboolean, GLenum, GLint, GLsizei,
    GLuint, ICD_VERSION_1, ICD_VERSION_2, WGL_CONTEXT_COMPATIBILITY_PROFILE_BIT_ARB,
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
    pub draw_calls: u64,
    pub compute_dispatches: u64,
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
            draw_calls: 0,
            compute_dispatches: 0,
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
    pub width: GLsizei,
    pub height: GLsizei,
    pub depth: GLsizei,
    pub levels: GLsizei,
    pub samples: GLsizei,
    pub ever_bound: bool,
}

impl TextureObject {
    pub const fn empty() -> Self {
        Self {
            in_use: false,
            id: 0,
            share_group: 0,
            target: 0,
            internal_format: 0,
            width: 0,
            height: 0,
            depth: 1,
            levels: 1,
            samples: 1,
            ever_bound: false,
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
            _ => {
                self.set_error(GL_INVALID_ENUM);
                0
            }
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
            GL_COPY_READ_BUFFER | GL_COPY_WRITE_BUFFER => {}
            _ => self.set_error(GL_INVALID_ENUM),
        }
    }

    fn bound_buffer_for_target(&self, target: GLenum) -> Option<GLuint> {
        let cidx = self.current_ctx_idx()?;
        let c = &self.contexts[cidx];
        match target {
            GL_ARRAY_BUFFER => Some(c.bound_array_buffer),
            GL_ELEMENT_ARRAY_BUFFER => Some(c.bound_element_buffer),
            GL_UNIFORM_BUFFER => Some(c.bound_ubo),
            GL_SHADER_STORAGE_BUFFER => Some(c.bound_ssbo),
            _ => None,
        }
    }

    pub fn buffer_data(&mut self, target: GLenum, size: isize, usage: GLenum) {
        if size < 0 {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        let Some(bid) = self.bound_buffer_for_target(target) else {
            self.set_error(GL_INVALID_ENUM);
            return;
        };
        if bid == 0 {
            self.set_error(GL_INVALID_OPERATION);
            return;
        }
        if let Some(b) = self.buffers.iter_mut().find(|b| b.in_use && b.id == bid) {
            if b.immutable {
                self.set_error(GL_INVALID_OPERATION);
                return;
            }
            b.size = size as usize;
            b.usage_or_flags = usage;
        }
    }

    pub fn buffer_storage(&mut self, target: GLenum, size: isize, flags: GLenum) {
        if size <= 0 {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        let Some(bid) = self.bound_buffer_for_target(target) else {
            self.set_error(GL_INVALID_ENUM);
            return;
        };
        self.named_buffer_storage(bid, size, flags);
    }

    pub fn named_buffer_storage(&mut self, buffer: GLuint, size: isize, flags: GLenum) {
        if size <= 0 {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        let Some(b) = self.buffers.iter_mut().find(|b| b.in_use && b.id == buffer) else {
            self.set_error(GL_INVALID_OPERATION);
            return;
        };
        if b.immutable {
            self.set_error(GL_INVALID_OPERATION);
            return;
        }
        b.size = size as usize;
        b.usage_or_flags = flags;
        b.immutable = true;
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
                width: 0,
                height: 0,
                depth: 1,
                levels: 1,
                samples: 1,
                ever_bound: dsa_target != 0,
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

    pub fn tex_storage_2d(
        &mut self,
        target: GLenum,
        levels: GLsizei,
        internal_format: GLenum,
        width: GLsizei,
        height: GLsizei,
        samples: GLsizei,
    ) {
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
            t.internal_format = internal_format;
            t.width = width;
            t.height = height;
            t.levels = levels;
            t.samples = samples;
        }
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
