//! Thread-safe `#![no_std]` OpenGL 4.5 texture/renderbuffer metadata and per-context
//! binding store.
//!
//! Migrated from `win/gcl_gl/gcl_gl_icd.c` (`GclGlCtxBindings`, `GclGlTexMeta`,
//! `GclGlRboMeta`, and proxy texture metadata tables).

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::state::GLOBAL_GL;
use crate::tex_meta::{
    GclGlRboMeta, GclGlTexMeta, eval_rbo_param, eval_tex_level_param, eval_tex_obj_param,
    internal_format_bpp, normalize_internal_format, proxy_tex_target_to_slot,
    rust_compat_internal_format, rust_compat_pixel_format, rust_compat_pixel_type,
    tex_binding_pname_to_slot, tex_target_to_slot,
};
use crate::types::{GLboolean, GLenum, GLint, GLsizei, GLuint};

pub const MAX_CTX_BINDINGS: usize = 64;
pub const MAX_TEX_UNITS: usize = 32;
pub const TEX_TARGET_SLOTS: usize = 11;
pub const MAX_TEX_META: usize = 4096;
pub const MAX_RBO_META: usize = 1024;

#[derive(Clone, Copy)]
pub struct CtxBindings {
    pub in_use: bool,
    pub dhglrc: u64,
    pub active_unit: u32,
    pub bound_tex: [[GLuint; TEX_TARGET_SLOTS]; MAX_TEX_UNITS],
    pub bound_rbo: GLuint,
}

impl CtxBindings {
    pub const fn empty() -> Self {
        Self {
            in_use: false,
            dhglrc: 0,
            active_unit: 0,
            bound_tex: [[0; TEX_TARGET_SLOTS]; MAX_TEX_UNITS],
            bound_rbo: 0,
        }
    }
}

pub struct TexRboStore {
    pub ctx_bindings: [CtxBindings; MAX_CTX_BINDINGS],
    pub default_ctx: CtxBindings,
    pub tex_meta: [GclGlTexMeta; MAX_TEX_META],
    pub proxy_tex_meta: [GclGlTexMeta; TEX_TARGET_SLOTS],
    pub rbo_meta: [GclGlRboMeta; MAX_RBO_META],
}

impl TexRboStore {
    pub const fn new() -> Self {
        Self {
            ctx_bindings: [CtxBindings::empty(); MAX_CTX_BINDINGS],
            default_ctx: CtxBindings::empty(),
            tex_meta: [GclGlTexMeta::zeroed(); MAX_TEX_META],
            proxy_tex_meta: [GclGlTexMeta::zeroed(); TEX_TARGET_SLOTS],
            rbo_meta: [GclGlRboMeta::zeroed(); MAX_RBO_META],
        }
    }

    pub fn ctx_bindings_get_or_create(&mut self, dhglrc: u64) -> &mut CtxBindings {
        if dhglrc == 0 {
            return &mut self.default_ctx;
        }
        let mut found_idx: Option<usize> = None;
        let mut free_idx: Option<usize> = None;
        let mut i = 0;
        while i < MAX_CTX_BINDINGS {
            if self.ctx_bindings[i].in_use && self.ctx_bindings[i].dhglrc == dhglrc {
                found_idx = Some(i);
                break;
            }
            if free_idx.is_none() && !self.ctx_bindings[i].in_use {
                free_idx = Some(i);
            }
            i += 1;
        }
        if let Some(idx) = found_idx {
            return &mut self.ctx_bindings[idx];
        }
        if let Some(idx) = free_idx {
            self.ctx_bindings[idx] = CtxBindings::empty();
            self.ctx_bindings[idx].in_use = true;
            self.ctx_bindings[idx].dhglrc = dhglrc;
            return &mut self.ctx_bindings[idx];
        }
        &mut self.default_ctx
    }

    pub fn ctx_bindings_delete(&mut self, dhglrc: u64) {
        if dhglrc == 0 {
            return;
        }
        let mut i = 0;
        while i < MAX_CTX_BINDINGS {
            if self.ctx_bindings[i].in_use && self.ctx_bindings[i].dhglrc == dhglrc {
                self.ctx_bindings[i] = CtxBindings::empty();
                break;
            }
            i += 1;
        }
    }

    pub fn tex_meta_find(&self, tex_id: GLuint) -> Option<&GclGlTexMeta> {
        if tex_id == 0 {
            return None;
        }
        let mut i = 0;
        while i < MAX_TEX_META {
            if self.tex_meta[i].active != 0 && self.tex_meta[i].tex_id == tex_id {
                return Some(&self.tex_meta[i]);
            }
            i += 1;
        }
        None
    }

    pub fn tex_meta_get_or_create_idx(&mut self, tex_id: GLuint) -> Option<usize> {
        if tex_id == 0 {
            return None;
        }
        let mut free_idx: Option<usize> = None;
        let mut i = 0;
        while i < MAX_TEX_META {
            if self.tex_meta[i].active != 0 && self.tex_meta[i].tex_id == tex_id {
                return Some(i);
            }
            if free_idx.is_none() && self.tex_meta[i].active == 0 {
                free_idx = Some(i);
            }
            i += 1;
        }
        if let Some(idx) = free_idx {
            let mut m = GclGlTexMeta::zeroed();
            m.active = 1;
            m.tex_id = tex_id;
            m.levels = 1;
            m.samples = 1;
            self.tex_meta[idx] = m;
            return Some(idx);
        }
        None
    }

    pub fn rbo_meta_find(&self, rbo_id: GLuint) -> Option<&GclGlRboMeta> {
        if rbo_id == 0 {
            return None;
        }
        let mut i = 0;
        while i < MAX_RBO_META {
            if self.rbo_meta[i].active != 0 && self.rbo_meta[i].rbo_id == rbo_id {
                return Some(&self.rbo_meta[i]);
            }
            i += 1;
        }
        None
    }

    pub fn rbo_meta_get_or_create_idx(&mut self, rbo_id: GLuint) -> Option<usize> {
        if rbo_id == 0 {
            return None;
        }
        let mut free_idx: Option<usize> = None;
        let mut i = 0;
        while i < MAX_RBO_META {
            if self.rbo_meta[i].active != 0 && self.rbo_meta[i].rbo_id == rbo_id {
                return Some(i);
            }
            if free_idx.is_none() && self.rbo_meta[i].active == 0 {
                free_idx = Some(i);
            }
            i += 1;
        }
        if let Some(idx) = free_idx {
            let mut m = GclGlRboMeta::zeroed();
            m.active = 1;
            m.rbo_id = rbo_id;
            m.samples = 1;
            self.rbo_meta[idx] = m;
            return Some(idx);
        }
        None
    }

    pub fn get_bound_tex_for_target(
        &mut self,
        dhglrc: u64,
        target: GLenum,
        allow_cube_faces: bool,
    ) -> GLuint {
        let slot = tex_target_to_slot(target, allow_cube_faces);
        if slot < 0 || (slot as usize) >= TEX_TARGET_SLOTS {
            return 0;
        }
        let ctx = self.ctx_bindings_get_or_create(dhglrc);
        let unit = (ctx.active_unit as usize).min(MAX_TEX_UNITS - 1);
        ctx.bound_tex[unit][slot as usize]
    }

    pub fn record_tex_meta(
        m: &mut GclGlTexMeta,
        canonical_target: GLenum,
        level: GLint,
        internalformat: GLenum,
        width: GLsizei,
        height: GLsizei,
        depth: GLsizei,
        levels_override: GLsizei,
        samples: GLsizei,
        immutable: u8,
        fixed_sample_locations: u8,
    ) {
        let norm_ifmt = normalize_internal_format(internalformat);
        if canonical_target != 0 {
            m.target = canonical_target;
        }
        m.internal_format = norm_ifmt;
        if level == 0 {
            m.width = width;
            m.height = height;
            m.depth = depth;
        } else if level > 0 && m.width == 0 && width > 0 {
            let sh = if level < 15 { level as u32 } else { 15u32 };
            m.width = width.wrapping_shl(sh);
            m.height = if height > 0 { height.wrapping_shl(sh) } else { 1 };
            m.depth = if depth > 1 && canonical_target == 0x806F {
                depth.wrapping_shl(sh)
            } else {
                depth
            };
        }
        if levels_override > 0 {
            m.levels = levels_override;
        } else if level.saturating_add(1) > m.levels {
            m.levels = level.saturating_add(1);
        }
        m.samples = if samples > 0 { samples } else { 1 };
        if immutable != 0 {
            m.immutable = 1;
        }
        m.fixed_sample_locations = fixed_sample_locations;
        m.ever_bound = 1;
    }

    pub fn record_proxy_tex_meta(
        &mut self,
        pslot: usize,
        target: GLenum,
        level: GLint,
        internalformat: GLenum,
        width: GLsizei,
        height: GLsizei,
        depth: GLsizei,
        levels_override: GLsizei,
        samples: GLsizei,
        immutable: u8,
        fixed_sample_locations: u8,
    ) {
        if pslot < TEX_TARGET_SLOTS {
            self.proxy_tex_meta[pslot].active = 1;
            Self::record_tex_meta(
                &mut self.proxy_tex_meta[pslot],
                target,
                level,
                internalformat,
                width,
                height,
                depth,
                levels_override,
                samples,
                immutable,
                fixed_sample_locations,
            );
        }
    }

    pub fn record_tex_id_meta(
        &mut self,
        tex_id: GLuint,
        canonical_target: GLenum,
        level: GLint,
        internalformat: GLenum,
        width: GLsizei,
        height: GLsizei,
        depth: GLsizei,
        levels_override: GLsizei,
        samples: GLsizei,
        immutable: u8,
        fixed_sample_locations: u8,
    ) {
        if let Some(idx) = self.tex_meta_get_or_create_idx(tex_id) {
            Self::record_tex_meta(
                &mut self.tex_meta[idx],
                canonical_target,
                level,
                internalformat,
                width,
                height,
                depth,
                levels_override,
                samples,
                immutable,
                fixed_sample_locations,
            );
        }
    }

    pub fn get_integerv_override(&mut self, dhglrc: u64, pname: GLenum) -> Option<GLint> {
        let bslot = tex_binding_pname_to_slot(pname);
        if bslot >= 0 && (bslot as usize) < TEX_TARGET_SLOTS {
            let ctx = self.ctx_bindings_get_or_create(dhglrc);
            let unit = (ctx.active_unit as usize).min(MAX_TEX_UNITS - 1);
            return Some(ctx.bound_tex[unit][bslot as usize] as GLint);
        }
        if pname == 0x8CA7 {
            // GL_RENDERBUFFER_BINDING
            let ctx = self.ctx_bindings_get_or_create(dhglrc);
            return Some(ctx.bound_rbo as GLint);
        }
        if pname == 0x84E0 {
            // GL_ACTIVE_TEXTURE
            let ctx = self.ctx_bindings_get_or_create(dhglrc);
            return Some((0x84C0u32 + ctx.active_unit) as GLint);
        }
        None
    }

    pub fn active_texture(&mut self, dhglrc: u64, texture: GLenum) {
        if texture >= 0x84C0 && texture < 0x84C0 + MAX_TEX_UNITS as u32 {
            let ctx = self.ctx_bindings_get_or_create(dhglrc);
            ctx.active_unit = texture - 0x84C0;
        }
    }

    pub fn bind_texture(&mut self, dhglrc: u64, target: GLenum, texture: GLuint) {
        let slot = tex_target_to_slot(target, false);
        if slot >= 0 && (slot as usize) < TEX_TARGET_SLOTS {
            {
                let ctx = self.ctx_bindings_get_or_create(dhglrc);
                let unit = (ctx.active_unit as usize).min(MAX_TEX_UNITS - 1);
                ctx.bound_tex[unit][slot as usize] = texture;
            }
            if texture != 0 {
                if let Some(idx) = self.tex_meta_get_or_create_idx(texture) {
                    if self.tex_meta[idx].target == 0 {
                        self.tex_meta[idx].target = target;
                    }
                    self.tex_meta[idx].ever_bound = 1;
                }
            }
        }
    }

    /// Returns `Some(sync_target)` when `GLOBAL_GL.bind_texture(sync_target, texture)` should also run.
    pub fn bind_texture_unit(
        &mut self,
        dhglrc: u64,
        unit: GLuint,
        texture: GLuint,
    ) -> Option<GLenum> {
        if (unit as usize) >= MAX_TEX_UNITS {
            return None;
        }
        let u = unit as usize;
        if texture == 0 {
            let ctx = self.ctx_bindings_get_or_create(dhglrc);
            let mut s = 0;
            while s < TEX_TARGET_SLOTS {
                ctx.bound_tex[u][s] = 0;
                s += 1;
            }
            return None;
        }
        let tgt = if let Some(idx) = self.tex_meta_get_or_create_idx(texture) {
            self.tex_meta[idx].ever_bound = 1;
            if self.tex_meta[idx].target != 0 {
                self.tex_meta[idx].target
            } else {
                0x0DE1
            }
        } else {
            0x0DE1
        };
        let slot = tex_target_to_slot(tgt, false);
        let ctx = self.ctx_bindings_get_or_create(dhglrc);
        if slot >= 0 && (slot as usize) < TEX_TARGET_SLOTS {
            ctx.bound_tex[u][slot as usize] = texture;
        }
        if unit == ctx.active_unit && (tgt == 0x0DE1 || tgt == 0x9100 || tgt == 0x806F) {
            Some(tgt)
        } else {
            None
        }
    }

    pub fn delete_textures(&mut self, textures: &[GLuint]) {
        for &tid in textures {
            if tid == 0 {
                continue;
            }
            let mut i = 0;
            while i < MAX_TEX_META {
                if self.tex_meta[i].active != 0 && self.tex_meta[i].tex_id == tid {
                    self.tex_meta[i] = GclGlTexMeta::zeroed();
                    break;
                }
                i += 1;
            }
            let mut u = 0;
            while u < MAX_TEX_UNITS {
                let mut s = 0;
                while s < TEX_TARGET_SLOTS {
                    if self.default_ctx.bound_tex[u][s] == tid {
                        self.default_ctx.bound_tex[u][s] = 0;
                    }
                    s += 1;
                }
                u += 1;
            }
            let mut c = 0;
            while c < MAX_CTX_BINDINGS {
                if self.ctx_bindings[c].in_use {
                    let mut u2 = 0;
                    while u2 < MAX_TEX_UNITS {
                        let mut s2 = 0;
                        while s2 < TEX_TARGET_SLOTS {
                            if self.ctx_bindings[c].bound_tex[u2][s2] == tid {
                                self.ctx_bindings[c].bound_tex[u2][s2] = 0;
                            }
                            s2 += 1;
                        }
                        u2 += 1;
                    }
                }
                c += 1;
            }
        }
    }

    pub fn bind_renderbuffer(&mut self, dhglrc: u64, target: GLenum, renderbuffer: GLuint) {
        if target == 0x8D41 {
            {
                let ctx = self.ctx_bindings_get_or_create(dhglrc);
                ctx.bound_rbo = renderbuffer;
            }
            if renderbuffer != 0 {
                if let Some(idx) = self.rbo_meta_get_or_create_idx(renderbuffer) {
                    self.rbo_meta[idx].ever_bound = 1;
                }
            }
        }
    }

    pub fn record_rbo_storage(
        &mut self,
        rbo_id: GLuint,
        samples: GLsizei,
        internalformat: GLenum,
        width: GLsizei,
        height: GLsizei,
    ) {
        if rbo_id == 0 || width <= 0 || height <= 0 || samples < 0 {
            return;
        }
        let norm_ifmt = normalize_internal_format(internalformat);
        if let Some(idx) = self.rbo_meta_get_or_create_idx(rbo_id) {
            let m = &mut self.rbo_meta[idx];
            m.internal_format = norm_ifmt;
            m.width = width;
            m.height = height;
            m.samples = if samples > 0 { samples } else { 1 };
            m.ever_bound = 1;
        }
    }

    pub fn delete_renderbuffers(&mut self, renderbuffers: &[GLuint]) {
        for &rid in renderbuffers {
            if rid == 0 {
                continue;
            }
            let mut i = 0;
            while i < MAX_RBO_META {
                if self.rbo_meta[i].active != 0 && self.rbo_meta[i].rbo_id == rid {
                    self.rbo_meta[i] = GclGlRboMeta::zeroed();
                    break;
                }
                i += 1;
            }
            if self.default_ctx.bound_rbo == rid {
                self.default_ctx.bound_rbo = 0;
            }
            let mut c = 0;
            while c < MAX_CTX_BINDINGS {
                if self.ctx_bindings[c].in_use && self.ctx_bindings[c].bound_rbo == rid {
                    self.ctx_bindings[c].bound_rbo = 0;
                }
                c += 1;
            }
        }
    }
}

pub struct GlobalTexRboStore {
    lock: AtomicBool,
    inner: UnsafeCell<TexRboStore>,
}

unsafe impl Sync for GlobalTexRboStore {}

impl GlobalTexRboStore {
    pub const fn new() -> Self {
        Self {
            lock: AtomicBool::new(false),
            inner: UnsafeCell::new(TexRboStore::new()),
        }
    }

    pub fn with_lock<R>(&self, f: impl FnOnce(&mut TexRboStore) -> R) -> R {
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
}

pub static GLOBAL_TEX_RBO: GlobalTexRboStore = GlobalTexRboStore::new();

// ---- Helper for C-callable tex/RBO storage & query FFI ----

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_ctx_bindings_ensure(dhglrc: u64) {
    GLOBAL_TEX_RBO.with_lock(|s| {
        let _ = s.ctx_bindings_get_or_create(dhglrc);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_ctx_bindings_delete(dhglrc: u64) {
    GLOBAL_TEX_RBO.with_lock(|s| s.ctx_bindings_delete(dhglrc));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_integerv_ctx(dhglrc: u64, pname: GLenum, data: *mut GLint) {
    if data.is_null() {
        return;
    }
    if let Some(val) = GLOBAL_TEX_RBO.with_lock(|s| s.get_integerv_override(dhglrc, pname)) {
        unsafe { *data = val };
        return;
    }
    let max_out = if pname == crate::types::GL_VIEWPORT { 4 } else { 1 };
    let out = unsafe { core::slice::from_raw_parts_mut(data, max_out) };
    GLOBAL_GL.with_lock(|st| {
        st.get_integerv(pname, out);
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_gen_textures_meta(n: GLsizei, textures: *mut GLuint) {
    if n <= 0 || textures.is_null() {
        return;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(textures, n as usize) };
    GLOBAL_GL.with_lock(|st| st.gen_textures(out, 0));
    GLOBAL_TEX_RBO.with_lock(|s| {
        for &tid in out.iter() {
            if tid != 0 {
                let _ = s.tex_meta_get_or_create_idx(tid);
            }
        }
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_create_textures_meta(
    target: GLenum,
    n: GLsizei,
    textures: *mut GLuint,
) {
    if n <= 0 || textures.is_null() {
        return;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(textures, n as usize) };
    if target == 0x0DE1 || target == 0x9100 || target == 0x806F {
        GLOBAL_GL.with_lock(|st| st.gen_textures(out, target));
    } else {
        GLOBAL_GL.with_lock(|st| st.gen_textures(out, 0));
    }
    GLOBAL_TEX_RBO.with_lock(|s| {
        for &tid in out.iter() {
            if tid != 0 {
                if let Some(idx) = s.tex_meta_get_or_create_idx(tid) {
                    s.tex_meta[idx].target = target;
                    s.tex_meta[idx].ever_bound = 1;
                }
            }
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_active_texture_ctx(dhglrc: u64, texture: GLenum) {
    GLOBAL_TEX_RBO.with_lock(|s| s.active_texture(dhglrc, texture));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_bind_texture_ctx(dhglrc: u64, target: GLenum, texture: GLuint) {
    GLOBAL_TEX_RBO.with_lock(|s| s.bind_texture(dhglrc, target, texture));
    if target == 0x0DE1 || target == 0x9100 || target == 0x806F {
        GLOBAL_GL.with_lock(|st| st.bind_texture(target, texture));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_bind_texture_unit_ctx(dhglrc: u64, unit: GLuint, texture: GLuint) {
    let sync_target = GLOBAL_TEX_RBO.with_lock(|s| s.bind_texture_unit(dhglrc, unit, texture));
    if let Some(tgt) = sync_target {
        GLOBAL_GL.with_lock(|st| st.bind_texture(tgt, texture));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_bind_textures_ctx(
    dhglrc: u64,
    first: GLuint,
    count: GLsizei,
    textures: *const GLuint,
) {
    if count <= 0 {
        return;
    }
    let mut i: GLsizei = 0;
    while i < count {
        let unit = first.wrapping_add(i as GLuint);
        if (unit as usize) >= MAX_TEX_UNITS {
            break;
        }
        let tex = if textures.is_null() {
            0
        } else {
            unsafe { *textures.add(i as usize) }
        };
        gcl_gl_bind_texture_unit_ctx(dhglrc, unit, tex);
        i += 1;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_delete_textures_meta(n: GLsizei, textures: *const GLuint) {
    if n <= 0 || textures.is_null() {
        return;
    }
    let ids = unsafe { core::slice::from_raw_parts(textures, n as usize) };
    GLOBAL_TEX_RBO.with_lock(|s| s.delete_textures(ids));
    GLOBAL_GL.with_lock(|st| st.delete_textures(ids));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_is_texture_meta(texture: GLuint) -> GLboolean {
    if texture == 0 {
        return 0;
    }
    if GLOBAL_GL.with_lock(|st| st.is_texture(texture)) != 0 {
        return 1;
    }
    GLOBAL_TEX_RBO.with_lock(|s| {
        if let Some(m) = s.tex_meta_find(texture) {
            if m.ever_bound != 0 { 1 } else { 0 }
        } else {
            0
        }
    })
}

/// Returns `tid` if C should allocate/upload CUDA/host backing for level 0 (`GL_TEXTURE_2D` or `GL_TEXTURE_RECTANGLE`), else 0.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_tex_image_2d_ctx(
    dhglrc: u64,
    target: GLenum,
    level: GLint,
    internalformat: GLint,
    width: GLsizei,
    height: GLsizei,
    border: GLint,
    format: GLenum,
    pixel_type: GLenum,
) -> GLuint {
    let pslot = proxy_tex_target_to_slot(target);
    if pslot >= 0 {
        if level >= 0 && width >= 0 && height >= 0 && border == 0 {
            GLOBAL_TEX_RBO.with_lock(|s| {
                s.record_proxy_tex_meta(
                    pslot as usize,
                    target,
                    level,
                    internalformat as GLenum,
                    width,
                    height,
                    1,
                    0,
                    1,
                    0,
                    1,
                );
            });
        }
        return 0;
    }

    let norm_ifmt = normalize_internal_format(internalformat as GLenum);
    let rust_ok = if target == 0x0DE1 {
        GLOBAL_GL.with_lock(|st| {
            st.tex_image_2d(
                target,
                level,
                rust_compat_internal_format(norm_ifmt),
                width,
                height,
                border,
                rust_compat_pixel_format(format),
                rust_compat_pixel_type(pixel_type),
            )
        })
    } else {
        level >= 0 && width >= 0 && height >= 0 && border == 0
    };
    if !rust_ok {
        return 0;
    }

    let canon_target = if (0x8515..=0x851A).contains(&target) {
        0x8513
    } else {
        target
    };
    let mut tid = GLOBAL_TEX_RBO.with_lock(|s| s.get_bound_tex_for_target(dhglrc, target, true));
    if tid == 0 && target == 0x0DE1 {
        tid = GLOBAL_GL.with_lock(|st| st.bound_texture_2d());
    }
    if tid != 0 {
        GLOBAL_TEX_RBO.with_lock(|s| {
            s.record_tex_id_meta(tid, canon_target, level, norm_ifmt, width, height, 1, 0, 1, 0, 1);
        });
    }
    if tid != 0 && level == 0 && width > 0 && height > 0 && (target == 0x0DE1 || target == 0x84F5) {
        tid
    } else {
        0
    }
}

/// Returns `tid` if C should write level-0 subimage pixels into backing, else 0.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_tex_sub_image_2d_ctx(
    dhglrc: u64,
    target: GLenum,
    level: GLint,
    xoffset: GLint,
    yoffset: GLint,
    width: GLsizei,
    height: GLsizei,
    format: GLenum,
    pixel_type: GLenum,
) -> GLuint {
    if target == 0x0DE1 {
        let ok = GLOBAL_GL.with_lock(|st| {
            st.tex_sub_image_2d(
                target,
                level,
                xoffset,
                yoffset,
                width,
                height,
                rust_compat_pixel_format(format),
                rust_compat_pixel_type(pixel_type),
            )
        });
        if ok && level == 0 && width > 0 && height > 0 {
            return GLOBAL_GL.with_lock(|st| st.bound_texture_2d());
        }
        return 0;
    }
    if level == 0 && width > 0 && height > 0 {
        return GLOBAL_TEX_RBO.with_lock(|s| s.get_bound_tex_for_target(dhglrc, target, true));
    }
    0
}

/// Returns `tid` if C should read level-0 pixels from backing, else 0.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_get_tex_image_ctx(
    dhglrc: u64,
    target: GLenum,
    level: GLint,
    format: GLenum,
    pixel_type: GLenum,
) -> GLuint {
    if target == 0x0DE1 {
        let tid = GLOBAL_GL
            .with_lock(|st| {
                st.get_tex_image(
                    target,
                    level,
                    rust_compat_pixel_format(format),
                    rust_compat_pixel_type(pixel_type),
                )
            })
            .unwrap_or(0);
        if tid != 0 && level == 0 {
            return tid;
        }
        return 0;
    }
    if level == 0 {
        return GLOBAL_TEX_RBO.with_lock(|s| s.get_bound_tex_for_target(dhglrc, target, true));
    }
    0
}

/// Returns `tid` if C should allocate backing with `*out_bpp` bytes per pixel, else 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_tex_storage_2d_ctx(
    dhglrc: u64,
    target: GLenum,
    levels: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    out_bpp: *mut u32,
) -> GLuint {
    let pslot = proxy_tex_target_to_slot(target);
    if pslot >= 0 {
        if levels > 0 && width > 0 && height > 0 {
            GLOBAL_TEX_RBO.with_lock(|s| {
                s.record_proxy_tex_meta(
                    pslot as usize,
                    target,
                    0,
                    internalformat,
                    width,
                    height,
                    1,
                    levels,
                    1,
                    1,
                    1,
                );
            });
        }
        return 0;
    }

    let norm_ifmt = normalize_internal_format(internalformat);
    if target == 0x0DE1 {
        GLOBAL_GL.with_lock(|st| {
            st.tex_storage_2d(target, levels, rust_compat_internal_format(norm_ifmt), width, height, 1);
        });
    }
    if levels <= 0 || width <= 0 || height <= 0 {
        return 0;
    }

    let mut tid = GLOBAL_TEX_RBO.with_lock(|s| s.get_bound_tex_for_target(dhglrc, target, false));
    if tid == 0 && target == 0x0DE1 {
        tid = GLOBAL_GL.with_lock(|st| st.bound_texture_2d());
    }
    if tid != 0 {
        GLOBAL_TEX_RBO.with_lock(|s| {
            s.record_tex_id_meta(tid, target, 0, norm_ifmt, width, height, 1, levels, 1, 1, 1);
        });
    }
    if tid != 0 && (target == 0x0DE1 || target == 0x84F5) {
        if !out_bpp.is_null() {
            unsafe { *out_bpp = internal_format_bpp(norm_ifmt) };
        }
        tid
    } else {
        0
    }
}

/// Unified handler for `glTexStorage1D`, `glTexStorage3D`, `glTexStorage2DMultisample`,
/// `glTexStorage3DMultisample`, `glTexImage2DMultisample`, `glTexImage3D`, `glTexImage3DMultisample`,
/// `glCompressedTexImage2D`, `glCompressedTexImage3D`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_tex_define_nd_ctx(
    dhglrc: u64,
    target: GLenum,
    level: GLint,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
    levels_override: GLsizei,
    samples: GLsizei,
    immutable: u8,
    fixed_sample_locations: u8,
    allow_cube_faces: u8,
    sync_ms_2d: u8,
) {
    let pslot = proxy_tex_target_to_slot(target);
    let dims_ok = if immutable != 0 {
        width > 0 && height > 0 && depth > 0
    } else {
        width >= 0 && height >= 0 && depth >= 0
    };
    let lvl_ok = if levels_override > 0 { true } else { level >= 0 };
    let smp_ok = samples > 0;

    if pslot >= 0 {
        if lvl_ok && dims_ok && smp_ok {
            GLOBAL_TEX_RBO.with_lock(|s| {
                s.record_proxy_tex_meta(
                    pslot as usize,
                    target,
                    level,
                    internalformat,
                    width,
                    height,
                    depth,
                    levels_override,
                    samples,
                    immutable,
                    fixed_sample_locations,
                );
            });
        }
        return;
    }

    let norm_ifmt = normalize_internal_format(internalformat);
    if sync_ms_2d != 0 && target == 0x9100 {
        let clamped_s = if samples > 0 { samples.min(8) } else { 1 };
        GLOBAL_GL.with_lock(|st| {
            st.tex_storage_2d(
                target,
                1,
                rust_compat_internal_format(norm_ifmt),
                width,
                height,
                clamped_s,
            );
        });
    }
    if !lvl_ok || !dims_ok || !smp_ok {
        return;
    }

    let allow_cf = allow_cube_faces != 0;
    let canon = if allow_cf && (0x8515..=0x851A).contains(&target) {
        0x8513
    } else {
        target
    };
    GLOBAL_TEX_RBO.with_lock(|s| {
        let tid = s.get_bound_tex_for_target(dhglrc, target, allow_cf);
        if tid != 0 {
            s.record_tex_id_meta(
                tid,
                canon,
                level,
                norm_ifmt,
                width,
                height,
                depth,
                levels_override,
                samples,
                immutable,
                fixed_sample_locations,
            );
        }
    });
}

/// Unified DSA handler for `glTextureStorage1D/2D/2DMultisample/3D/3DMultisample`.
/// Returns bpp (>0) when `texture != 0` and valid so `glTextureStorage2D` can allocate backing.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_texture_storage_dsa(
    texture: GLuint,
    default_target: GLenum,
    levels: GLsizei,
    samples: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
    fixed_sample_locations: u8,
) -> u32 {
    if texture == 0 || levels <= 0 || samples <= 0 || width <= 0 || height <= 0 || depth <= 0 {
        return 0;
    }
    let norm_ifmt = normalize_internal_format(internalformat);
    GLOBAL_TEX_RBO.with_lock(|s| {
        if let Some(idx) = s.tex_meta_get_or_create_idx(texture) {
            let tgt = if s.tex_meta[idx].target != 0 {
                s.tex_meta[idx].target
            } else {
                default_target
            };
            TexRboStore::record_tex_meta(
                &mut s.tex_meta[idx],
                tgt,
                0,
                norm_ifmt,
                width,
                height,
                depth,
                levels,
                samples,
                1,
                fixed_sample_locations,
            );
        }
    });
    internal_format_bpp(norm_ifmt)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_tex_storage_mem_2d_ext_ctx(
    dhglrc: u64,
    target: GLenum,
    levels: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    memory: GLuint,
    offset: u64,
) {
    let norm_ifmt = normalize_internal_format(internalformat);
    if target == 0x0DE1 || target == 0x9100 {
        GLOBAL_GL.with_lock(|st| {
            let _ = st.tex_storage_mem_2d_ext(
                target,
                levels,
                rust_compat_internal_format(norm_ifmt),
                width,
                height,
                memory,
                offset,
            );
        });
    }
    if levels > 0 && width > 0 && height > 0 {
        GLOBAL_TEX_RBO.with_lock(|s| {
            let tid = s.get_bound_tex_for_target(dhglrc, target, false);
            if tid != 0 {
                s.record_tex_id_meta(tid, target, 0, norm_ifmt, width, height, 1, levels, 1, 1, 1);
            }
        });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_tex_parameter_iv_ctx(
    dhglrc: u64,
    target: GLenum,
    pname: GLenum,
    params: *mut GLint,
) {
    if params.is_null() {
        return;
    }
    let val = GLOBAL_TEX_RBO.with_lock(|s| {
        let tid = s.get_bound_tex_for_target(dhglrc, target, false);
        eval_tex_obj_param(s.tex_meta_find(tid), pname)
    });
    unsafe { *params = val };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_texture_parameter_iv_dsa(
    texture: GLuint,
    pname: GLenum,
    params: *mut GLint,
) {
    if params.is_null() {
        return;
    }
    let val = GLOBAL_TEX_RBO.with_lock(|s| eval_tex_obj_param(s.tex_meta_find(texture), pname));
    unsafe { *params = val };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_tex_level_parameter_iv_ctx(
    dhglrc: u64,
    target: GLenum,
    level: GLint,
    pname: GLenum,
    params: *mut GLint,
) {
    if params.is_null() {
        return;
    }
    let pslot = proxy_tex_target_to_slot(target);
    if pslot >= 0 {
        let val = GLOBAL_TEX_RBO
            .with_lock(|s| eval_tex_level_param(Some(&s.proxy_tex_meta[pslot as usize]), level, pname));
        unsafe { *params = val };
        return;
    }
    let mut tid = GLOBAL_TEX_RBO.with_lock(|s| s.get_bound_tex_for_target(dhglrc, target, true));
    if tid == 0 && target == 0x0DE1 {
        tid = GLOBAL_GL.with_lock(|st| st.bound_texture_2d());
    }
    let val = GLOBAL_TEX_RBO
        .with_lock(|s| eval_tex_level_param(s.tex_meta_find(tid), level, pname));
    unsafe { *params = val };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_texture_level_parameter_iv_dsa(
    texture: GLuint,
    level: GLint,
    pname: GLenum,
    params: *mut GLint,
) {
    if params.is_null() {
        return;
    }
    let val = GLOBAL_TEX_RBO
        .with_lock(|s| eval_tex_level_param(s.tex_meta_find(texture), level, pname));
    unsafe { *params = val };
}

// ---- Renderbuffer Metadata & Lifecycle FFI ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_gen_renderbuffers_meta(
    n: GLsizei,
    renderbuffers: *mut GLuint,
    mark_bound: u8,
) {
    if n <= 0 || renderbuffers.is_null() {
        return;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(renderbuffers, n as usize) };
    GLOBAL_GL.with_lock(|st| st.gen_renderbuffers(out));
    GLOBAL_TEX_RBO.with_lock(|s| {
        for &rid in out.iter() {
            if rid != 0 {
                if let Some(idx) = s.rbo_meta_get_or_create_idx(rid) {
                    if mark_bound != 0 {
                        s.rbo_meta[idx].ever_bound = 1;
                    }
                }
            }
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_bind_renderbuffer_ctx(dhglrc: u64, target: GLenum, renderbuffer: GLuint) {
    GLOBAL_GL.with_lock(|st| st.bind_renderbuffer(target, renderbuffer));
    GLOBAL_TEX_RBO.with_lock(|s| s.bind_renderbuffer(dhglrc, target, renderbuffer));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_renderbuffer_storage_ctx(
    dhglrc: u64,
    target: GLenum,
    samples: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
) {
    let norm_ifmt = normalize_internal_format(internalformat);
    let clamped_s = if samples >= 0 { samples.min(8) } else { -1 };
    GLOBAL_GL.with_lock(|st| st.renderbuffer_storage(target, clamped_s, norm_ifmt, width, height));
    if target == 0x8D41 && width > 0 && height > 0 && samples >= 0 {
        GLOBAL_TEX_RBO.with_lock(|s| {
            let rid = s.ctx_bindings_get_or_create(dhglrc).bound_rbo;
            s.record_rbo_storage(rid, samples, norm_ifmt, width, height);
        });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_named_renderbuffer_storage_dsa(
    renderbuffer: GLuint,
    samples: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
) {
    GLOBAL_TEX_RBO.with_lock(|s| {
        s.record_rbo_storage(renderbuffer, samples, internalformat, width, height);
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_renderbuffer_parameter_iv_ctx(
    dhglrc: u64,
    target: GLenum,
    pname: GLenum,
    params: *mut GLint,
) {
    if params.is_null() {
        return;
    }
    if target != 0x8D41 {
        unsafe { *params = 0 };
        return;
    }
    let val = GLOBAL_TEX_RBO.with_lock(|s| {
        let rid = s.ctx_bindings_get_or_create(dhglrc).bound_rbo;
        eval_rbo_param(s.rbo_meta_find(rid), pname)
    });
    unsafe { *params = val };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_get_named_renderbuffer_parameter_iv_dsa(
    renderbuffer: GLuint,
    pname: GLenum,
    params: *mut GLint,
) {
    if params.is_null() {
        return;
    }
    let val = GLOBAL_TEX_RBO.with_lock(|s| eval_rbo_param(s.rbo_meta_find(renderbuffer), pname));
    unsafe { *params = val };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gl_delete_renderbuffers_meta(n: GLsizei, renderbuffers: *const GLuint) {
    if n <= 0 || renderbuffers.is_null() {
        return;
    }
    let ids = unsafe { core::slice::from_raw_parts(renderbuffers, n as usize) };
    GLOBAL_TEX_RBO.with_lock(|s| s.delete_renderbuffers(ids));
    GLOBAL_GL.with_lock(|st| st.delete_renderbuffers(ids));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_gl_is_renderbuffer_meta(renderbuffer: GLuint) -> GLboolean {
    if renderbuffer == 0 {
        return 0;
    }
    if GLOBAL_GL.with_lock(|st| st.is_renderbuffer(renderbuffer)) != 0 {
        return 1;
    }
    GLOBAL_TEX_RBO.with_lock(|s| {
        if let Some(m) = s.rbo_meta_find(renderbuffer) {
            if m.ever_bound != 0 { 1 } else { 0 }
        } else {
            0
        }
    })
}
