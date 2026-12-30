//! OpenGL 4.5 + Windows OpenGL ICD types and constants.

pub type GLenum = u32;
pub type GLboolean = u8;
pub type GLbitfield = u32;
pub type GLint = i32;
pub type GLuint = u32;
pub type GLsizei = i32;
pub type GLfloat = f32;
pub type GLdouble = f64;
pub type GLsizeiptr = isize;
pub type GLintptr = isize;
pub type GLchar = u8;

pub const GL_FALSE: GLboolean = 0;
pub const GL_TRUE: GLboolean = 1;

// Errors
pub const GL_NO_ERROR: GLenum = 0x0000;
pub const GL_INVALID_ENUM: GLenum = 0x0500;
pub const GL_INVALID_VALUE: GLenum = 0x0501;
pub const GL_INVALID_OPERATION: GLenum = 0x0502;
pub const GL_OUT_OF_MEMORY: GLenum = 0x0505;
pub const GL_INVALID_FRAMEBUFFER_OPERATION: GLenum = 0x0506;

// String queries
pub const GL_VENDOR: GLenum = 0x1F00;
pub const GL_RENDERER: GLenum = 0x1F01;
pub const GL_VERSION: GLenum = 0x1F02;
pub const GL_EXTENSIONS: GLenum = 0x1F03;
pub const GL_SHADING_LANGUAGE_VERSION: GLenum = 0x8B8C;

// Integer queries
pub const GL_MAX_TEXTURE_SIZE: GLenum = 0x0D33;
pub const GL_MAJOR_VERSION: GLenum = 0x821B;
pub const GL_MINOR_VERSION: GLenum = 0x821C;
pub const GL_NUM_EXTENSIONS: GLenum = 0x821D;
pub const GL_CONTEXT_FLAGS: GLenum = 0x821E;
pub const GL_MAX_COLOR_ATTACHMENTS: GLenum = 0x8CDF;
pub const GL_MAX_SAMPLES: GLenum = 0x8D57;
pub const GL_CONTEXT_PROFILE_MASK: GLenum = 0x9126;
pub const GL_CURRENT_PROGRAM: GLenum = 0x8B8D;
pub const GL_VERTEX_ARRAY_BINDING: GLenum = 0x85B5;
pub const GL_ARRAY_BUFFER_BINDING: GLenum = 0x8894;
pub const GL_FRAMEBUFFER_BINDING: GLenum = 0x8CA6;
pub const GL_DRAW_FRAMEBUFFER_BINDING: GLenum = 0x8CA6;
pub const GL_READ_FRAMEBUFFER_BINDING: GLenum = 0x8CAA;
pub const GL_RENDERBUFFER_BINDING: GLenum = 0x8CA7;
pub const GL_TEXTURE_BINDING_2D: GLenum = 0x8069;
pub const GL_VIEWPORT: GLenum = 0x0BA2;
pub const GL_SHADER_STORAGE_BUFFER_BINDING: GLenum = 0x90D3;
pub const GL_MAX_SHADER_STORAGE_BUFFER_BINDINGS: GLenum = 0x90DD;

// Memory barrier bits
pub const GL_SHADER_STORAGE_BARRIER_BIT: GLbitfield = 0x0000_2000;
pub const GL_ALL_BARRIER_BITS: GLbitfield = 0xFFFF_FFFF;

// Profile bits
pub const GL_CONTEXT_CORE_PROFILE_BIT: u32 = 0x0000_0001;
pub const GL_CONTEXT_COMPATIBILITY_PROFILE_BIT: u32 = 0x0000_0002;

// Buffer targets & usage/query enums
pub const GL_ARRAY_BUFFER: GLenum = 0x8892;
pub const GL_ELEMENT_ARRAY_BUFFER: GLenum = 0x8893;
pub const GL_UNIFORM_BUFFER: GLenum = 0x8A11;
pub const GL_SHADER_STORAGE_BUFFER: GLenum = 0x90D2;
pub const GL_COPY_READ_BUFFER: GLenum = 0x8F36;
pub const GL_COPY_WRITE_BUFFER: GLenum = 0x8F37;
pub const GL_BUFFER_SIZE: GLenum = 0x8764;
pub const GL_BUFFER_USAGE: GLenum = 0x8765;
pub const GL_STREAM_DRAW: GLenum = 0x88E0;
pub const GL_STATIC_DRAW: GLenum = 0x88E4;
pub const GL_DYNAMIC_DRAW: GLenum = 0x88E8;

// Texture targets, formats & pixel types
pub const GL_TEXTURE_2D: GLenum = 0x0DE1;
pub const GL_TEXTURE_3D: GLenum = 0x806F;
pub const GL_TEXTURE_2D_MULTISAMPLE: GLenum = 0x9100;
pub const GL_DEPTH_COMPONENT: GLenum = 0x1902;
pub const GL_RED: GLenum = 0x1903;
pub const GL_RGB: GLenum = 0x1907;
pub const GL_RGBA: GLenum = 0x1908;
pub const GL_BGRA: GLenum = 0x80E1;
pub const GL_RG: GLenum = 0x8227;
pub const GL_DEPTH_STENCIL: GLenum = 0x84F9;
pub const GL_R8: GLenum = 0x8229;
pub const GL_RG8: GLenum = 0x822B;
pub const GL_RGB8: GLenum = 0x8051;
pub const GL_RGBA8: GLenum = 0x8058;
pub const GL_SRGB8_ALPHA8: GLenum = 0x8C43;
pub const GL_R32F: GLenum = 0x822E;
pub const GL_RG32F: GLenum = 0x8230;
pub const GL_RGB32F: GLenum = 0x8815;
pub const GL_RGBA16F: GLenum = 0x881A;
pub const GL_RGBA32F: GLenum = 0x8814;
pub const GL_DEPTH24_STENCIL8: GLenum = 0x88F0;
pub const GL_DEPTH_COMPONENT32F: GLenum = 0x8CAC;

pub const GL_UNSIGNED_BYTE: GLenum = 0x1401;
pub const GL_UNSIGNED_SHORT: GLenum = 0x1403;
pub const GL_UNSIGNED_INT: GLenum = 0x1405;
pub const GL_FLOAT: GLenum = 0x1406;
pub const GL_HALF_FLOAT: GLenum = 0x140B;
pub const GL_UNSIGNED_INT_24_8: GLenum = 0x84FA;

// GL_EXT_memory_object_win32 handle types
pub const GL_HANDLE_TYPE_OPAQUE_WIN32_EXT: GLenum = 0x9587;
pub const GL_HANDLE_TYPE_OPAQUE_WIN32_KMT_EXT: GLenum = 0x9588;
pub const GL_HANDLE_TYPE_D3D12_TILEPOOL_EXT: GLenum = 0x9589;
pub const GL_HANDLE_TYPE_D3D12_RESOURCE_EXT: GLenum = 0x958A;
pub const GL_HANDLE_TYPE_D3D11_IMAGE_EXT: GLenum = 0x958B;
pub const GL_HANDLE_TYPE_D3D11_IMAGE_KMT_EXT: GLenum = 0x958C;

// Framebuffer & renderbuffer
pub const GL_FRAMEBUFFER: GLenum = 0x8D40;
pub const GL_READ_FRAMEBUFFER: GLenum = 0x8CA8;
pub const GL_DRAW_FRAMEBUFFER: GLenum = 0x8CA9;
pub const GL_RENDERBUFFER: GLenum = 0x8D41;
pub const GL_COLOR_ATTACHMENT0: GLenum = 0x8CE0;
pub const GL_COLOR_ATTACHMENT7: GLenum = 0x8CE7;
pub const GL_DEPTH_ATTACHMENT: GLenum = 0x8D00;
pub const GL_STENCIL_ATTACHMENT: GLenum = 0x8D20;
pub const GL_DEPTH_STENCIL_ATTACHMENT: GLenum = 0x821A;
pub const GL_FRAMEBUFFER_COMPLETE: GLenum = 0x8CD5;
pub const GL_FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT: GLenum = 0x8CD7;

// Shaders & Programs
pub const GL_FRAGMENT_SHADER: GLenum = 0x8B30;
pub const GL_VERTEX_SHADER: GLenum = 0x8B31;
pub const GL_GEOMETRY_SHADER: GLenum = 0x8DD9;
pub const GL_TESS_EVALUATION_SHADER: GLenum = 0x8E87;
pub const GL_TESS_CONTROL_SHADER: GLenum = 0x8E88;
pub const GL_COMPUTE_SHADER: GLenum = 0x91B9;

pub const GL_SHADER_TYPE: GLenum = 0x8B4F;
pub const GL_DELETE_STATUS: GLenum = 0x8B80;
pub const GL_COMPILE_STATUS: GLenum = 0x8B81;
pub const GL_LINK_STATUS: GLenum = 0x8B82;
pub const GL_VALIDATE_STATUS: GLenum = 0x8B83;
pub const GL_INFO_LOG_LENGTH: GLenum = 0x8B84;
pub const GL_ATTACHED_SHADERS: GLenum = 0x8B85;

// Clear bits
pub const GL_DEPTH_BUFFER_BIT: GLbitfield = 0x0000_0100;
pub const GL_STENCIL_BUFFER_BIT: GLbitfield = 0x0000_0400;
pub const GL_COLOR_BUFFER_BIT: GLbitfield = 0x0000_4000;

// Primitive modes
pub const GL_POINTS: GLenum = 0x0000;
pub const GL_LINES: GLenum = 0x0001;
pub const GL_LINE_LOOP: GLenum = 0x0002;
pub const GL_LINE_STRIP: GLenum = 0x0003;
pub const GL_TRIANGLES: GLenum = 0x0004;
pub const GL_TRIANGLE_STRIP: GLenum = 0x0005;
pub const GL_TRIANGLE_FAN: GLenum = 0x0006;

// Quadro CAD / Fixed-Function & Rasterization State Enums
pub const GL_FRONT: GLenum = 0x0404;
pub const GL_BACK: GLenum = 0x0405;
pub const GL_FRONT_AND_BACK: GLenum = 0x0408;

pub const GL_LINE_SMOOTH: GLenum = 0x0B20;
pub const GL_LINE_WIDTH: GLenum = 0x0B21;
pub const GL_POLYGON_MODE: GLenum = 0x0B40;
pub const GL_POLYGON_SMOOTH: GLenum = 0x0B41;
pub const GL_CULL_FACE: GLenum = 0x0B44;
pub const GL_LIGHTING: GLenum = 0x0B50;
pub const GL_LIGHT_MODEL_LOCAL_VIEWER: GLenum = 0x0B51;
pub const GL_LIGHT_MODEL_TWO_SIDE: GLenum = 0x0B52;
pub const GL_LIGHT_MODEL_AMBIENT: GLenum = 0x0B53;
pub const GL_COLOR_MATERIAL: GLenum = 0x0B57;
pub const GL_DEPTH_TEST: GLenum = 0x0B71;
pub const GL_STENCIL_TEST: GLenum = 0x0B90;
pub const GL_NORMALIZE: GLenum = 0x0BA1;
pub const GL_DITHER: GLenum = 0x0BD0;
pub const GL_BLEND: GLenum = 0x0BE2;
pub const GL_SCISSOR_TEST: GLenum = 0x0C11;
pub const GL_LINE_SMOOTH_HINT: GLenum = 0x0C52;
pub const GL_POLYGON_SMOOTH_HINT: GLenum = 0x0C53;
pub const GL_PERSPECTIVE_CORRECTION_HINT: GLenum = 0x0C50;
pub const GL_DONT_CARE: GLenum = 0x1100;
pub const GL_FASTEST: GLenum = 0x1101;
pub const GL_NICEST: GLenum = 0x1102;
pub const GL_POINT: GLenum = 0x1B00;
pub const GL_LINE: GLenum = 0x1B01;
pub const GL_FILL: GLenum = 0x1B02;
pub const GL_LIGHT0: GLenum = 0x4000;
pub const GL_LIGHT7: GLenum = 0x4007;
pub const GL_MULTISAMPLE: GLenum = 0x809D;
pub const GL_LIGHT_MODEL_COLOR_CONTROL: GLenum = 0x81F8;

// Blit filters
pub const GL_NEAREST: GLenum = 0x2600;
pub const GL_LINEAR: GLenum = 0x2601;

// Limits
pub const GCL_GL_MAJOR_VERSION: i32 = 4;
pub const GCL_GL_MINOR_VERSION: i32 = 5;
pub const GCL_GL_MAX_TEXTURE_SIZE: i32 = 32768;
pub const GCL_GL_MAX_COLOR_ATTACHMENTS: i32 = 8;
pub const GCL_GL_MAX_SAMPLES: i32 = 8;
pub const GCL_GL_MAX_SSBO_BINDINGS: i32 = 16;
pub const GCL_GL_MAX_COMPUTE_WORK_GROUP_COUNT: u32 = 65535;

// Windows OpenGL ICD / PFD constants
pub const ICD_VERSION_1: u32 = 1;
pub const ICD_VERSION_2: u32 = 2;

pub const PFD_TYPE_RGBA: u8 = 0;
pub const PFD_MAIN_PLANE: u8 = 0;

pub const PFD_DOUBLEBUFFER: u32 = 0x0000_0001;
pub const PFD_DRAW_TO_WINDOW: u32 = 0x0000_0004;
pub const PFD_SUPPORT_OPENGL: u32 = 0x0000_0020;
pub const PFD_SWAP_EXCHANGE: u32 = 0x0000_0200;
pub const PFD_GENERIC_ACCELERATED: u32 = 0x0000_1000;
pub const PFD_SUPPORT_COMPOSITION: u32 = 0x0000_8000;

// WGL_ARB_pixel_format / WGL_ARB_pixel_format_float / WGL_ARB_multisample / WGL_ARB_framebuffer_sRGB
pub const WGL_NUMBER_PIXEL_FORMATS_ARB: i32 = 0x2000;
pub const WGL_DRAW_TO_WINDOW_ARB: i32 = 0x2001;
pub const WGL_ACCELERATION_ARB: i32 = 0x2003;
pub const WGL_SWAP_METHOD_ARB: i32 = 0x2007;
pub const WGL_SUPPORT_OPENGL_ARB: i32 = 0x2010;
pub const WGL_DOUBLE_BUFFER_ARB: i32 = 0x2011;
pub const WGL_PIXEL_TYPE_ARB: i32 = 0x2013;
pub const WGL_COLOR_BITS_ARB: i32 = 0x2014;
pub const WGL_RED_BITS_ARB: i32 = 0x2015;
pub const WGL_RED_SHIFT_ARB: i32 = 0x2016;
pub const WGL_GREEN_BITS_ARB: i32 = 0x2017;
pub const WGL_GREEN_SHIFT_ARB: i32 = 0x2018;
pub const WGL_BLUE_BITS_ARB: i32 = 0x2019;
pub const WGL_BLUE_SHIFT_ARB: i32 = 0x201A;
pub const WGL_ALPHA_BITS_ARB: i32 = 0x201B;
pub const WGL_ALPHA_SHIFT_ARB: i32 = 0x201C;
pub const WGL_DEPTH_BITS_ARB: i32 = 0x2022;
pub const WGL_STENCIL_BITS_ARB: i32 = 0x2023;
pub const WGL_FULL_ACCELERATION_ARB: i32 = 0x2027;
pub const WGL_SWAP_EXCHANGE_ARB: i32 = 0x2028;
pub const WGL_TYPE_RGBA_ARB: i32 = 0x202B;
pub const WGL_SAMPLE_BUFFERS_ARB: i32 = 0x2041;
pub const WGL_SAMPLES_ARB: i32 = 0x2042;
pub const WGL_FRAMEBUFFER_SRGB_CAPABLE_ARB: i32 = 0x20A9;
pub const WGL_TYPE_RGBA_FLOAT_ARB: i32 = 0x21A0;

// WGL_ARB_create_context / WGL_ARB_create_context_profile
pub const WGL_CONTEXT_MAJOR_VERSION_ARB: i32 = 0x2091;
pub const WGL_CONTEXT_MINOR_VERSION_ARB: i32 = 0x2092;
pub const WGL_CONTEXT_LAYER_PLANE_ARB: i32 = 0x2093;
pub const WGL_CONTEXT_FLAGS_ARB: i32 = 0x2094;
pub const WGL_CONTEXT_PROFILE_MASK_ARB: i32 = 0x9126;
pub const WGL_CONTEXT_CORE_PROFILE_BIT_ARB: u32 = 0x0000_0001;
pub const WGL_CONTEXT_COMPATIBILITY_PROFILE_BIT_ARB: u32 = 0x0000_0002;

/// Exact Windows `PIXELFORMATDESCRIPTOR` binary layout (40 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelFormatDescriptor {
    pub n_size: u16,
    pub n_version: u16,
    pub dw_flags: u32,
    pub i_pixel_type: u8,
    pub c_color_bits: u8,
    pub c_red_bits: u8,
    pub c_red_shift: u8,
    pub c_green_bits: u8,
    pub c_green_shift: u8,
    pub c_blue_bits: u8,
    pub c_blue_shift: u8,
    pub c_alpha_bits: u8,
    pub c_alpha_shift: u8,
    pub c_accum_bits: u8,
    pub c_accum_red_bits: u8,
    pub c_accum_green_bits: u8,
    pub c_accum_blue_bits: u8,
    pub c_accum_alpha_bits: u8,
    pub c_depth_bits: u8,
    pub c_stencil_bits: u8,
    pub c_aux_buffers: u8,
    pub i_layer_type: u8,
    pub b_reserved: u8,
    pub dw_layer_mask: u32,
    pub dw_visible_mask: u32,
    pub dw_damage_mask: u32,
}

impl PixelFormatDescriptor {
    pub const fn zeroed() -> Self {
        Self {
            n_size: 40,
            n_version: 1,
            dw_flags: 0,
            i_pixel_type: 0,
            c_color_bits: 0,
            c_red_bits: 0,
            c_red_shift: 0,
            c_green_bits: 0,
            c_green_shift: 0,
            c_blue_bits: 0,
            c_blue_shift: 0,
            c_alpha_bits: 0,
            c_alpha_shift: 0,
            c_accum_bits: 0,
            c_accum_red_bits: 0,
            c_accum_green_bits: 0,
            c_accum_blue_bits: 0,
            c_accum_alpha_bits: 0,
            c_depth_bits: 0,
            c_stencil_bits: 0,
            c_aux_buffers: 0,
            i_layer_type: 0,
            b_reserved: 0,
            dw_layer_mask: 0,
            dw_visible_mask: 0,
            dw_damage_mask: 0,
        }
    }
}
