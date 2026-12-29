//! Pure OpenGL 4.5 texture & renderbuffer metadata, internal-format decoding,
//! target-to-slot mapping, and level/object parameter query evaluators.
//!
//! Migrated from `win/gcl_gl/gcl_gl_icd.c` (Wave 36B) into `#![no_std]` Rust.

use crate::types::{GLenum, GLint, GLsizei, GLuint};

/// C-compatible texture metadata record shared across FFI with `gcl_gl_icd.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclGlTexMeta {
    pub active: i32,
    pub tex_id: GLuint,
    pub target: GLenum,
    pub internal_format: GLenum,
    pub width: GLsizei,
    pub height: GLsizei,
    pub depth: GLsizei,
    pub levels: GLsizei,
    pub samples: GLsizei,
    pub immutable: u8,
    pub fixed_sample_locations: u8,
    pub ever_bound: u8,
}

impl GclGlTexMeta {
    pub const fn zeroed() -> Self {
        Self {
            active: 0,
            tex_id: 0,
            target: 0,
            internal_format: 0,
            width: 0,
            height: 0,
            depth: 0,
            levels: 0,
            samples: 0,
            immutable: 0,
            fixed_sample_locations: 0,
            ever_bound: 0,
        }
    }
}

/// C-compatible renderbuffer metadata record shared across FFI with `gcl_gl_icd.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclGlRboMeta {
    pub active: i32,
    pub rbo_id: GLuint,
    pub internal_format: GLenum,
    pub width: GLsizei,
    pub height: GLsizei,
    pub samples: GLsizei,
    pub ever_bound: u8,
}

impl GclGlRboMeta {
    pub const fn zeroed() -> Self {
        Self {
            active: 0,
            rbo_id: 0,
            internal_format: 0,
            width: 0,
            height: 0,
            samples: 0,
            ever_bound: 0,
        }
    }
}

/// Decoded per-channel bit depths and OpenGL component storage type for an internal format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatComponentBits {
    pub r: GLint,
    pub g: GLint,
    pub b: GLint,
    pub a: GLint,
    pub d: GLint,
    pub s: GLint,
    pub comp_type: GLenum,
}

// Component type enums
pub const GL_UNSIGNED_NORMALIZED: GLenum = 0x8C17;
pub const GL_SIGNED_NORMALIZED: GLenum = 0x8F90;
pub const GL_INT_TYPE: GLenum = 0x1404;
pub const GL_UNSIGNED_INT_TYPE: GLenum = 0x1405;
pub const GL_FLOAT_TYPE: GLenum = 0x1406;

/// Maps an OpenGL texture target enum to a binding slot `[0..10]`, or `-1` if invalid.
pub const fn tex_target_to_slot(target: GLenum, allow_cube_faces: bool) -> i32 {
    match target {
        0x0DE0 => 0,  // GL_TEXTURE_1D
        0x0DE1 => 1,  // GL_TEXTURE_2D
        0x806F => 2,  // GL_TEXTURE_3D
        0x84F5 => 3,  // GL_TEXTURE_RECTANGLE
        0x8513 => 4,  // GL_TEXTURE_CUBE_MAP
        0x8C18 => 5,  // GL_TEXTURE_1D_ARRAY
        0x8C1A => 6,  // GL_TEXTURE_2D_ARRAY
        0x8C2A => 7,  // GL_TEXTURE_BUFFER
        0x9009 => 8,  // GL_TEXTURE_CUBE_MAP_ARRAY
        0x9100 => 9,  // GL_TEXTURE_2D_MULTISAMPLE
        0x9102 => 10, // GL_TEXTURE_2D_MULTISAMPLE_ARRAY
        0x8515..=0x851A if allow_cube_faces => 4, // GL_TEXTURE_CUBE_MAP_POSITIVE_X .. NEGATIVE_Z
        _ => -1,
    }
}

/// Maps an OpenGL proxy texture target enum to a proxy metadata slot `[0..10]`, or `-1` if not a proxy target.
pub const fn proxy_tex_target_to_slot(target: GLenum) -> i32 {
    match target {
        0x8063 => 0,  // GL_PROXY_TEXTURE_1D
        0x8064 => 1,  // GL_PROXY_TEXTURE_2D
        0x8070 => 2,  // GL_PROXY_TEXTURE_3D
        0x84F7 => 3,  // GL_PROXY_TEXTURE_RECTANGLE
        0x851B => 4,  // GL_PROXY_TEXTURE_CUBE_MAP
        0x8C19 => 5,  // GL_PROXY_TEXTURE_1D_ARRAY
        0x8C1B => 6,  // GL_PROXY_TEXTURE_2D_ARRAY
        0x900B => 8,  // GL_PROXY_TEXTURE_CUBE_MAP_ARRAY
        0x9101 => 9,  // GL_PROXY_TEXTURE_2D_MULTISAMPLE
        0x9103 => 10, // GL_PROXY_TEXTURE_2D_MULTISAMPLE_ARRAY
        _ => -1,
    }
}

/// Maps a `GL_TEXTURE_BINDING_*` query pname to its texture binding slot `[0..10]`, or `-1` if unmatched.
pub const fn tex_binding_pname_to_slot(pname: GLenum) -> i32 {
    match pname {
        0x8068 => 0,  // GL_TEXTURE_BINDING_1D
        0x8069 => 1,  // GL_TEXTURE_BINDING_2D
        0x806A => 2,  // GL_TEXTURE_BINDING_3D
        0x84F6 => 3,  // GL_TEXTURE_BINDING_RECTANGLE
        0x8514 => 4,  // GL_TEXTURE_BINDING_CUBE_MAP
        0x8C1C => 5,  // GL_TEXTURE_BINDING_1D_ARRAY
        0x8C1D => 6,  // GL_TEXTURE_BINDING_2D_ARRAY
        0x8C2C => 7,  // GL_TEXTURE_BINDING_BUFFER
        0x900A => 8,  // GL_TEXTURE_BINDING_CUBE_MAP_ARRAY
        0x9104 => 9,  // GL_TEXTURE_BINDING_2D_MULTISAMPLE
        0x9105 => 10, // GL_TEXTURE_BINDING_2D_MULTISAMPLE_ARRAY
        _ => -1,
    }
}

/// Normalizes legacy/unsized OpenGL internal formats (including 1/2/3/4) to sized OpenGL 4.5 formats.
pub const fn normalize_internal_format(internal_format: GLenum) -> GLenum {
    match internal_format {
        1 | 0x1903 | 0x1909 => 0x8229, // 1 / GL_RED / GL_LUMINANCE -> GL_R8
        2 | 0x8227 | 0x190A => 0x822B, // 2 / GL_RG / GL_LUMINANCE_ALPHA -> GL_RG8
        3 | 0x1907 | 0x80E0 => 0x8051, // 3 / GL_RGB / GL_BGR -> GL_RGB8
        4 | 0x1908 | 0x80E1 => 0x8058, // 4 / GL_RGBA / GL_BGRA -> GL_RGBA8
        0x1902 => 0x81A6,              // GL_DEPTH_COMPONENT -> GL_DEPTH_COMPONENT24
        0x84F9 => 0x88F0,              // GL_DEPTH_STENCIL -> GL_DEPTH24_STENCIL8
        other => other,
    }
}

/// Maps a normalized internal format to one accepted by `GlState` core validation.
pub const fn rust_compat_internal_format(norm_ifmt: GLenum) -> GLenum {
    match norm_ifmt {
        0x8229 // GL_R8
        | 0x822B // GL_RG8
        | 0x8051 // GL_RGB8
        | 0x8058 // GL_RGBA8
        | 0x8C43 // GL_SRGB8_ALPHA8
        | 0x822E // GL_R32F
        | 0x8230 // GL_RG32F
        | 0x8815 // GL_RGB32F
        | 0x881A // GL_RGBA16F
        | 0x8814 // GL_RGBA32F
        | 0x88F0 // GL_DEPTH24_STENCIL8
        | 0x8CAC // GL_DEPTH_COMPONENT32F
            => norm_ifmt,
        0 => 0,
        _ => 0x8058, // fallback to GL_RGBA8
    }
}

/// Maps an OpenGL pixel transfer format to one accepted by `GlState` core validation.
pub const fn rust_compat_pixel_format(format: GLenum) -> GLenum {
    match format {
        0x1903 | 0x8227 | 0x1907 | 0x1908 | 0x80E1 | 0x1902 | 0x84F9 => format,
        0x1909 | 0x8D94 => 0x1903,          // GL_LUMINANCE / GL_RED_INTEGER -> GL_RED
        0x190A | 0x8228 => 0x8227,          // GL_LUMINANCE_ALPHA / GL_RG_INTEGER -> GL_RG
        0x80E0 | 0x8D98 | 0x8D9A => 0x1907, // GL_BGR / GL_RGB_INTEGER / GL_BGR_INTEGER -> GL_RGB
        0x8D99 | 0x8D9B => 0x1908,          // GL_RGBA_INTEGER / GL_BGRA_INTEGER -> GL_RGBA
        other => other,
    }
}

/// Maps an OpenGL pixel transfer type to one accepted by `GlState` core validation.
pub const fn rust_compat_pixel_type(pixel_type: GLenum) -> GLenum {
    match pixel_type {
        0x1401 | 0x1403 | 0x1405 | 0x1406 | 0x140B | 0x84FA => pixel_type,
        0x1400 | 0x8035 | 0x8367 | 0x8036 | 0x8368 => 0x1401, // BYTE / packed 8888 / 10_10_10_2 -> UNSIGNED_BYTE
        0x1402 => 0x1403,                                     // GL_SHORT -> GL_UNSIGNED_SHORT
        0x1404 => 0x1405,                                     // GL_INT -> GL_UNSIGNED_INT
        other => other,
    }
}

/// Returns bytes-per-pixel for a normalized OpenGL internal format.
pub const fn internal_format_bpp(norm_ifmt: GLenum) -> u32 {
    match norm_ifmt {
        // R8* + STENCIL_INDEX8
        0x8229 | 0x8F94 | 0x8231 | 0x8232 | 0x8D48 => 1,
        // RG8*, R16*, RGB565, RGBA4, RGB5_A1, DEPTH16
        0x822B | 0x8F95 | 0x8237 | 0x8238 | 0x822A | 0x8F98 | 0x822D | 0x8233 | 0x8234
        | 0x8D62 | 0x8056 | 0x8057 | 0x81A5 => 2,
        // RGB8*
        0x8051 | 0x8F96 | 0x8C41 | 0x8D8F | 0x8D7D => 3,
        // RGB16*
        0x8054 | 0x8F9A | 0x881B | 0x8D89 | 0x8D77 => 6,
        // RGBA16*, RG32*, DEPTH32F_STENCIL8
        0x805B | 0x8F9B | 0x881A | 0x8D88 | 0x8D76 | 0x8230 | 0x823B | 0x823C | 0x8CAD => 8,
        // RGB32*
        0x8815 | 0x8D83 | 0x8D71 => 12,
        // RGBA32*
        0x8814 | 0x8D82 | 0x8D70 => 16,
        // R32F (0x822E), RGBA8*, DEPTH24_STENCIL8, etc.
        _ => 4,
    }
}

/// Decodes R/G/B/A/Depth/Stencil bit depths and component storage type for a normalized internal format.
pub const fn format_component_bits(norm_ifmt: GLenum) -> FormatComponentBits {
    let mut r = 0;
    let mut g = 0;
    let mut b = 0;
    let mut a = 0;
    let mut d = 0;
    let mut s = 0;
    let mut ctype = GL_UNSIGNED_NORMALIZED;

    if norm_ifmt == 0 {
        ctype = 0;
    } else {
        match norm_ifmt {
            // Single-channel R
            0x8229 => { r = 8; }                                         // GL_R8
            0x8F94 => { r = 8; ctype = GL_SIGNED_NORMALIZED; }           // GL_R8_SNORM
            0x8231 => { r = 8; ctype = GL_INT_TYPE; }                    // GL_R8I
            0x8232 => { r = 8; ctype = GL_UNSIGNED_INT_TYPE; }           // GL_R8UI
            0x822A => { r = 16; }                                        // GL_R16
            0x8F98 => { r = 16; ctype = GL_SIGNED_NORMALIZED; }          // GL_R16_SNORM
            0x822D => { r = 16; ctype = GL_FLOAT_TYPE; }                 // GL_R16F
            0x8233 => { r = 16; ctype = GL_INT_TYPE; }                   // GL_R16I
            0x8234 => { r = 16; ctype = GL_UNSIGNED_INT_TYPE; }          // GL_R16UI
            0x822E => { r = 32; ctype = GL_FLOAT_TYPE; }                 // GL_R32F
            0x8235 => { r = 32; ctype = GL_INT_TYPE; }                   // GL_R32I
            0x8236 => { r = 32; ctype = GL_UNSIGNED_INT_TYPE; }          // GL_R32UI

            // Dual-channel RG
            0x822B => { r = 8; g = 8; }                                  // GL_RG8
            0x8F95 => { r = 8; g = 8; ctype = GL_SIGNED_NORMALIZED; }    // GL_RG8_SNORM
            0x8237 => { r = 8; g = 8; ctype = GL_INT_TYPE; }             // GL_RG8I
            0x8238 => { r = 8; g = 8; ctype = GL_UNSIGNED_INT_TYPE; }    // GL_RG8UI
            0x822C => { r = 16; g = 16; }                                // GL_RG16
            0x8F99 => { r = 16; g = 16; ctype = GL_SIGNED_NORMALIZED; }  // GL_RG16_SNORM
            0x822F => { r = 16; g = 16; ctype = GL_FLOAT_TYPE; }         // GL_RG16F
            0x8239 => { r = 16; g = 16; ctype = GL_INT_TYPE; }           // GL_RG16I
            0x823A => { r = 16; g = 16; ctype = GL_UNSIGNED_INT_TYPE; }  // GL_RG16UI
            0x8230 => { r = 32; g = 32; ctype = GL_FLOAT_TYPE; }         // GL_RG32F
            0x823B => { r = 32; g = 32; ctype = GL_INT_TYPE; }           // GL_RG32I
            0x823C => { r = 32; g = 32; ctype = GL_UNSIGNED_INT_TYPE; }  // GL_RG32UI

            // Three-channel RGB
            0x8D62 => { r = 5; g = 6; b = 5; }                                  // GL_RGB565
            0x8051 | 0x8C41 => { r = 8; g = 8; b = 8; }                         // GL_RGB8 / GL_SRGB8
            0x8F96 => { r = 8; g = 8; b = 8; ctype = GL_SIGNED_NORMALIZED; }    // GL_RGB8_SNORM
            0x8D8F => { r = 8; g = 8; b = 8; ctype = GL_INT_TYPE; }             // GL_RGB8I
            0x8D7D => { r = 8; g = 8; b = 8; ctype = GL_UNSIGNED_INT_TYPE; }    // GL_RGB8UI
            0x8C3A => { r = 11; g = 11; b = 10; ctype = GL_FLOAT_TYPE; }        // GL_R11F_G11F_B10F
            0x8054 => { r = 16; g = 16; b = 16; }                               // GL_RGB16
            0x8F9A => { r = 16; g = 16; b = 16; ctype = GL_SIGNED_NORMALIZED; } // GL_RGB16_SNORM
            0x881B => { r = 16; g = 16; b = 16; ctype = GL_FLOAT_TYPE; }        // GL_RGB16F
            0x8D89 => { r = 16; g = 16; b = 16; ctype = GL_INT_TYPE; }          // GL_RGB16I
            0x8D77 => { r = 16; g = 16; b = 16; ctype = GL_UNSIGNED_INT_TYPE; } // GL_RGB16UI
            0x8815 => { r = 32; g = 32; b = 32; ctype = GL_FLOAT_TYPE; }        // GL_RGB32F
            0x8D83 => { r = 32; g = 32; b = 32; ctype = GL_INT_TYPE; }          // GL_RGB32I
            0x8D71 => { r = 32; g = 32; b = 32; ctype = GL_UNSIGNED_INT_TYPE; } // GL_RGB32UI

            // Four-channel RGBA
            0x8056 => { r = 4; g = 4; b = 4; a = 4; }                                  // GL_RGBA4
            0x8057 => { r = 5; g = 5; b = 5; a = 1; }                                  // GL_RGB5_A1
            0x8058 | 0x8C43 => { r = 8; g = 8; b = 8; a = 8; }                         // GL_RGBA8 / GL_SRGB8_ALPHA8
            0x8F97 => { r = 8; g = 8; b = 8; a = 8; ctype = GL_SIGNED_NORMALIZED; }    // GL_RGBA8_SNORM
            0x8D8E => { r = 8; g = 8; b = 8; a = 8; ctype = GL_INT_TYPE; }             // GL_RGBA8I
            0x8D7C => { r = 8; g = 8; b = 8; a = 8; ctype = GL_UNSIGNED_INT_TYPE; }    // GL_RGBA8UI
            0x8059 => { r = 10; g = 10; b = 10; a = 2; }                               // GL_RGB10_A2
            0x906F => { r = 10; g = 10; b = 10; a = 2; ctype = GL_UNSIGNED_INT_TYPE; } // GL_RGB10_A2UI
            0x805B => { r = 16; g = 16; b = 16; a = 16; }                              // GL_RGBA16
            0x8F9B => { r = 16; g = 16; b = 16; a = 16; ctype = GL_SIGNED_NORMALIZED; }// GL_RGBA16_SNORM
            0x881A => { r = 16; g = 16; b = 16; a = 16; ctype = GL_FLOAT_TYPE; }       // GL_RGBA16F
            0x8D88 => { r = 16; g = 16; b = 16; a = 16; ctype = GL_INT_TYPE; }         // GL_RGBA16I
            0x8D76 => { r = 16; g = 16; b = 16; a = 16; ctype = GL_UNSIGNED_INT_TYPE; }// GL_RGBA16UI
            0x8814 => { r = 32; g = 32; b = 32; a = 32; ctype = GL_FLOAT_TYPE; }       // GL_RGBA32F
            0x8D82 => { r = 32; g = 32; b = 32; a = 32; ctype = GL_INT_TYPE; }         // GL_RGBA32I
            0x8D70 => { r = 32; g = 32; b = 32; a = 32; ctype = GL_UNSIGNED_INT_TYPE; }// GL_RGBA32UI

            // Depth & Stencil
            0x81A5 => { d = 16; }                                         // GL_DEPTH_COMPONENT16
            0x81A6 => { d = 24; }                                         // GL_DEPTH_COMPONENT24
            0x81A7 => { d = 32; }                                         // GL_DEPTH_COMPONENT32
            0x8CAC => { d = 32; ctype = GL_FLOAT_TYPE; }                  // GL_DEPTH_COMPONENT32F
            0x88F0 => { d = 24; s = 8; }                                  // GL_DEPTH24_STENCIL8
            0x8CAD => { d = 32; s = 8; ctype = GL_FLOAT_TYPE; }           // GL_DEPTH32F_STENCIL8
            0x8D48 => { s = 8; ctype = GL_UNSIGNED_INT_TYPE; }            // GL_STENCIL_INDEX8

            _ => { r = 8; g = 8; b = 8; a = 8; }
        }
    }

    FormatComponentBits {
        r,
        g,
        b,
        a,
        d,
        s,
        comp_type: ctype,
    }
}

/// Evaluates `glGetTexLevelParameteriv` / `glGetTextureLevelParameteriv` for a texture metadata record.
pub const fn eval_tex_level_param(
    meta: Option<&GclGlTexMeta>,
    level: GLint,
    pname: GLenum,
) -> GLint {
    let Some(m) = meta else {
        return 0;
    };
    if m.active == 0 || level < 0 {
        return 0;
    }
    if m.immutable != 0 && m.levels > 0 && level >= m.levels {
        return 0;
    }
    let shift: u32 = if level < 30 { level as u32 } else { 30 };
    let bits = format_component_bits(m.internal_format);

    match pname {
        0x1000 => {
            // GL_TEXTURE_WIDTH
            if m.width <= 0 {
                0
            } else if level == 0 {
                m.width
            } else {
                let v = m.width.wrapping_shr(shift);
                if v > 0 { v } else { 1 }
            }
        }
        0x1001 => {
            // GL_TEXTURE_HEIGHT
            if m.height <= 0 {
                0
            } else if level == 0 || m.target == 0x0DE0 || m.target == 0x8C18 {
                m.height
            } else {
                let v = m.height.wrapping_shr(shift);
                if v > 0 { v } else { 1 }
            }
        }
        0x8071 => {
            // GL_TEXTURE_DEPTH
            if m.depth <= 0 {
                if m.width > 0 { 1 } else { 0 }
            } else if level == 0 || m.target != 0x806F {
                m.depth
            } else {
                let v = m.depth.wrapping_shr(shift);
                if v > 0 { v } else { 1 }
            }
        }
        0x1003 => m.internal_format as GLint, // GL_TEXTURE_INTERNAL_FORMAT
        0x805C => if m.width > 0 { bits.r } else { 0 }, // GL_TEXTURE_RED_SIZE
        0x805D => if m.width > 0 { bits.g } else { 0 }, // GL_TEXTURE_GREEN_SIZE
        0x805E => if m.width > 0 { bits.b } else { 0 }, // GL_TEXTURE_BLUE_SIZE
        0x805F => if m.width > 0 { bits.a } else { 0 }, // GL_TEXTURE_ALPHA_SIZE
        0x884A => if m.width > 0 { bits.d } else { 0 }, // GL_TEXTURE_DEPTH_SIZE
        0x88F1 => if m.width > 0 { bits.s } else { 0 }, // GL_TEXTURE_STENCIL_SIZE
        0x8C10 => if m.width > 0 && bits.r > 0 { bits.comp_type as GLint } else { 0 }, // GL_TEXTURE_RED_TYPE
        0x8C11 => if m.width > 0 && bits.g > 0 { bits.comp_type as GLint } else { 0 }, // GL_TEXTURE_GREEN_TYPE
        0x8C12 => if m.width > 0 && bits.b > 0 { bits.comp_type as GLint } else { 0 }, // GL_TEXTURE_BLUE_TYPE
        0x8C13 => if m.width > 0 && bits.a > 0 { bits.comp_type as GLint } else { 0 }, // GL_TEXTURE_ALPHA_TYPE
        0x8C16 => if m.width > 0 && bits.d > 0 { bits.comp_type as GLint } else { 0 }, // GL_TEXTURE_DEPTH_TYPE
        0x9106 => {
            // GL_TEXTURE_SAMPLES
            if m.width > 0 {
                if m.samples > 0 { m.samples } else { 1 }
            } else {
                0
            }
        }
        0x9107 => m.fixed_sample_locations as GLint, // GL_TEXTURE_FIXED_SAMPLE_LOCATIONS
        0x86A1 => 0,                                 // GL_TEXTURE_COMPRESSED
        0x1005 => 0,                                 // GL_TEXTURE_BORDER
        _ => 0,
    }
}

/// Evaluates `glGetTexParameteriv` / `glGetTextureParameteriv` for a texture metadata record.
pub const fn eval_tex_obj_param(meta: Option<&GclGlTexMeta>, pname: GLenum) -> GLint {
    match pname {
        0x2800 | 0x2801 => 0x2601,          // GL_TEXTURE_MAG_FILTER / MIN_FILTER -> GL_LINEAR
        0x2802 | 0x2803 | 0x8072 => 0x2901, // GL_TEXTURE_WRAP_S / T / R -> GL_REPEAT
        0x813C => 0,                        // GL_TEXTURE_BASE_LEVEL
        0x813D => {
            // GL_TEXTURE_MAX_LEVEL
            if let Some(m) = meta {
                if m.immutable != 0 && m.levels > 0 {
                    m.levels.saturating_sub(1)
                } else {
                    1000
                }
            } else {
                1000
            }
        }
        0x912F => {
            // GL_TEXTURE_IMMUTABLE_FORMAT
            if let Some(m) = meta {
                if m.immutable != 0 { 1 } else { 0 }
            } else {
                0
            }
        }
        0x82DF => {
            // GL_TEXTURE_IMMUTABLE_LEVELS
            if let Some(m) = meta {
                if m.immutable != 0 { m.levels } else { 0 }
            } else {
                0
            }
        }
        0x8D45 => {
            // GL_TEXTURE_TARGET
            if let Some(m) = meta {
                m.target as GLint
            } else {
                0
            }
        }
        _ => 0,
    }
}

/// Evaluates `glGetRenderbufferParameteriv` / `glGetNamedRenderbufferParameteriv`.
pub const fn eval_rbo_param(meta: Option<&GclGlRboMeta>, pname: GLenum) -> GLint {
    let Some(m) = meta else {
        return 0;
    };
    if m.active == 0 {
        return 0;
    }
    let bits = format_component_bits(m.internal_format);
    match pname {
        0x8D42 => m.width,                               // GL_RENDERBUFFER_WIDTH
        0x8D43 => m.height,                              // GL_RENDERBUFFER_HEIGHT
        0x8D44 => m.internal_format as GLint,            // GL_RENDERBUFFER_INTERNAL_FORMAT
        0x8CAB => if m.samples > 0 { m.samples } else { 1 }, // GL_RENDERBUFFER_SAMPLES
        0x8D50 => if m.width > 0 { bits.r } else { 0 },  // GL_RENDERBUFFER_RED_SIZE
        0x8D51 => if m.width > 0 { bits.g } else { 0 },  // GL_RENDERBUFFER_GREEN_SIZE
        0x8D52 => if m.width > 0 { bits.b } else { 0 },  // GL_RENDERBUFFER_BLUE_SIZE
        0x8D53 => if m.width > 0 { bits.a } else { 0 },  // GL_RENDERBUFFER_ALPHA_SIZE
        0x8D54 => if m.width > 0 { bits.d } else { 0 },  // GL_RENDERBUFFER_DEPTH_SIZE
        0x8D55 => if m.width > 0 { bits.s } else { 0 },  // GL_RENDERBUFFER_STENCIL_SIZE
        _ => 0,
    }
}
