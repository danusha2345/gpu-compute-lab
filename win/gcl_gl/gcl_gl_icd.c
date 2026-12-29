/*
 * GCL6 Universal OpenGL 4.5 Core + Compatibility Installable Client Driver (ICD)
 * Wraps the standalone #![no_std] Rust state machine (gcl_gl_rs.lib).
 */

#include <windows.h>
#include <stdint.h>
#include <stddef.h>
#include <string.h>
#include <stdio.h>

typedef uint32_t GLenum;
typedef uint8_t  GLboolean;
typedef uint32_t GLbitfield;
typedef int32_t  GLint;
typedef uint32_t GLuint;
typedef uint64_t GLuint64;
typedef int32_t  GLsizei;
typedef float    GLfloat;
typedef double   GLdouble;
typedef intptr_t GLsizeiptr;
typedef intptr_t GLintptr;
typedef char     GLchar;

typedef uintptr_t DHGLRC;

typedef struct GclGlCudaBackingStats {
    uint32_t cuda_active;
    uint32_t vram_alloc_count;
    uint32_t host_alloc_count;
    uint32_t htod_count;
    uint32_t dtoh_count;
    uint32_t active_vram_buffers;
    uint32_t active_host_buffers;
    uint64_t total_vram_bytes;
} GclGlCudaBackingStats;

typedef struct _GLCLTPROCTABLE {
    int   cEntries;
    PROC  glDispatchTable[336];
} GLCLTPROCTABLE, *PGLCLTPROCTABLE;

typedef void (WINAPI *PFN_SETPROCTABLE)(PGLCLTPROCTABLE);

/* ---- Rust FFI declarations (gcl_gl_rs.lib) ---- */
extern int32_t  gcl_gl_validate_version(uint32_t ul_version);
extern void     gcl_gl_set_renderer(const char *name_cstr);
extern int32_t  gcl_gl_describe_pixel_format(int32_t iPixelFormat, uint32_t nBytes, PIXELFORMATDESCRIPTOR *ppfd);
extern int32_t  gcl_gl_set_pixel_format(uint64_t hdc, int32_t iPixelFormat);
extern uint64_t gcl_gl_create_context(uint64_t hdc);
extern uint64_t gcl_gl_create_layer_context(uint64_t hdc, int32_t layer_plane);
extern uint64_t gcl_gl_create_context_attribs(uint64_t hdc, uint64_t share_ctx, const int32_t *attrib_list);
extern int32_t  gcl_gl_delete_context(uint64_t dhglrc);
extern int32_t  gcl_gl_set_context(uint64_t hdc, uint64_t dhglrc);
extern int32_t  gcl_gl_release_context(uint64_t dhglrc);
extern int32_t  gcl_gl_swap_buffers(uint64_t hdc);
extern int32_t  gcl_gl_copy_context(uint64_t src, uint64_t dst, uint32_t mask);
extern int32_t  gcl_gl_share_lists(uint64_t h1, uint64_t h2);
extern int32_t  gcl_gl_lookup_proc_id(const char *name_cstr);
extern int32_t  gcl_gl_choose_pixel_format_arb(const int32_t *piAttribIList, uint32_t nMaxFormats, int32_t *piFormats, uint32_t *nNumFormats);
extern int32_t  gcl_gl_get_pixel_format_attrib_iv(int32_t iPixelFormat, uint32_t nAttributes, const int32_t *piAttributes, int32_t *piValues);
extern const char *gcl_gl_get_wgl_extensions_string(void);
extern int32_t  gcl_gl_swap_interval_ext(int32_t interval);

extern const uint8_t *gcl_gl_get_string(GLenum name);
extern const uint8_t *gcl_gl_get_stringi(GLenum name, GLuint index);
extern void     gcl_gl_get_integerv(GLenum pname, GLint *data);
extern GLenum   gcl_gl_get_error(void);

extern void     gcl_gl_gen_vertex_arrays(GLsizei n, GLuint *arrays);
extern void     gcl_gl_bind_vertex_array(GLuint array);
extern void     gcl_gl_delete_vertex_arrays(GLsizei n, const GLuint *arrays);
extern GLboolean gcl_gl_is_vertex_array(GLuint array);

extern void     gcl_gl_gen_buffers(GLsizei n, GLuint *buffers);
extern void     gcl_gl_create_buffers(GLsizei n, GLuint *buffers);
extern void     gcl_gl_bind_buffer(GLenum target, GLuint buffer);
extern int32_t  gcl_gl_bind_buffer_base(GLenum target, GLuint index, GLuint buffer);
extern GLuint   gcl_gl_get_ssbo_binding(GLuint index);
extern GLuint   gcl_gl_buffer_data(GLenum target, ptrdiff_t size, GLenum usage);
extern GLuint   gcl_gl_buffer_sub_data(GLenum target, ptrdiff_t offset, ptrdiff_t size);
extern GLuint   gcl_gl_get_buffer_sub_data(GLenum target, ptrdiff_t offset, ptrdiff_t size);
extern GLuint   gcl_gl_buffer_storage(GLenum target, ptrdiff_t size, GLenum flags);
extern GLuint   gcl_gl_named_buffer_storage(GLuint buffer, ptrdiff_t size, GLenum flags);
extern void     gcl_gl_delete_buffers(GLsizei n, const GLuint *buffers);
extern GLboolean gcl_gl_is_buffer(GLuint buffer);

extern void     gcl_gl_gen_textures(GLsizei n, GLuint *textures);
extern void     gcl_gl_create_textures(GLenum target, GLsizei n, GLuint *textures);
extern void     gcl_gl_bind_texture(GLenum target, GLuint texture);
extern int32_t  gcl_gl_tex_image_2d(GLenum target, GLint level, GLenum internalformat, GLsizei width, GLsizei height, GLint border, GLenum format, GLenum pixel_type);
extern int32_t  gcl_gl_tex_sub_image_2d(GLenum target, GLint level, GLint xoffset, GLint yoffset, GLsizei width, GLsizei height, GLenum format, GLenum pixel_type);
extern GLuint   gcl_gl_get_bound_texture_2d(void);
extern GLuint   gcl_gl_get_tex_image(GLenum target, GLint level, GLenum format, GLenum pixel_type);
extern void     gcl_gl_tex_storage_2d(GLenum target, GLsizei levels, GLenum internalformat, GLsizei width, GLsizei height, GLsizei samples);
extern void     gcl_gl_delete_textures(GLsizei n, const GLuint *textures);
extern GLboolean gcl_gl_is_texture(GLuint texture);

extern void     gcl_gl_create_memory_objects_ext(GLsizei n, GLuint *memory_objects);
extern void     gcl_gl_delete_memory_objects_ext(GLsizei n, const GLuint *memory_objects);
extern GLboolean gcl_gl_is_memory_object_ext(GLuint memory);
extern int32_t  gcl_gl_import_memory_win32_handle_ext(GLuint memory, uint64_t size, GLenum handle_type, uint64_t handle);
extern GLuint   gcl_gl_buffer_storage_mem_ext(GLenum target, ptrdiff_t size, GLuint memory, uint64_t offset);
extern int32_t  gcl_gl_tex_storage_mem_2d_ext(GLenum target, GLsizei levels, GLenum internalformat, GLsizei width, GLsizei height, GLuint memory, uint64_t offset);

extern void     gcl_gl_gen_renderbuffers(GLsizei n, GLuint *rbos);
extern void     gcl_gl_bind_renderbuffer(GLenum target, GLuint rbo);
extern void     gcl_gl_renderbuffer_storage(GLenum target, GLsizei samples, GLenum internalformat, GLsizei width, GLsizei height);
extern void     gcl_gl_delete_renderbuffers(GLsizei n, const GLuint *rbos);
extern GLboolean gcl_gl_is_renderbuffer(GLuint rbo);

extern void     gcl_gl_gen_framebuffers(GLsizei n, GLuint *fbos);
extern void     gcl_gl_bind_framebuffer(GLenum target, GLuint fbo);
extern void     gcl_gl_framebuffer_attach(GLenum target, GLenum attachment, GLuint obj_id);
extern GLenum   gcl_gl_check_framebuffer_status(GLenum target);
extern void     gcl_gl_delete_framebuffers(GLsizei n, const GLuint *fbos);
extern GLboolean gcl_gl_is_framebuffer(GLuint fbo);

extern GLuint   gcl_gl_create_shader(GLenum shader_type);
extern void     gcl_gl_shader_source(GLuint shader, GLsizei count, const char *const *string_ptrs, const GLint *lengths);
extern void     gcl_gl_compile_shader(GLuint shader);
extern void     gcl_gl_get_shaderiv(GLuint shader, GLenum pname, GLint *params);
extern void     gcl_gl_get_shader_info_log(GLuint shader, GLsizei max_length, GLsizei *length, char *info_log);
extern void     gcl_gl_delete_shader(GLuint shader);
extern GLboolean gcl_gl_is_shader(GLuint shader);

extern GLuint   gcl_gl_create_program(void);
extern void     gcl_gl_attach_shader(GLuint program, GLuint shader);
extern void     gcl_gl_detach_shader(GLuint program, GLuint shader);
extern void     gcl_gl_link_program(GLuint program);
extern void     gcl_gl_get_programiv(GLuint program, GLenum pname, GLint *params);
extern void     gcl_gl_get_program_info_log(GLuint program, GLsizei max_length, GLsizei *length, char *info_log);
extern void     gcl_gl_use_program(GLuint program);
extern void     gcl_gl_delete_program(GLuint program);
extern GLboolean gcl_gl_is_program(GLuint program);

typedef struct GclGlComputeMetadata {
    uint32_t local_size_x;
    uint32_t local_size_y;
    uint32_t local_size_z;
    uint32_t binding_count;
    uint32_t bindings[16];
} GclGlComputeMetadata;

extern void     gcl_gl_viewport(GLint x, GLint y, GLsizei width, GLsizei height);
extern void     gcl_gl_clear_color(GLfloat r, GLfloat g, GLfloat b, GLfloat a);
extern void     gcl_gl_clear_depth(GLdouble depth);
extern void     gcl_gl_record_draw(void);
extern GLuint   gcl_gl_get_draw_fbo(void);
extern GLuint   gcl_gl_get_read_fbo(void);
extern GLuint   gcl_gl_get_fbo_color0(GLuint fbo);
extern GLuint   gcl_gl_get_bound_array_buffer(void);
extern void     gcl_gl_get_viewport(GLint *out_vp);
extern int32_t  gcl_gl_clear_rgba8(GLbitfield mask, uint8_t *fb_ptr, size_t fb_len, uint32_t fb_w, uint32_t fb_h);
extern int32_t  gcl_gl_draw_arrays_rgba8(
    GLenum mode, GLint first, GLsizei count,
    const uint8_t *vbo_ptr, size_t vbo_len,
    uint8_t *fb_ptr, size_t fb_len, uint32_t fb_w, uint32_t fb_h
);
extern int32_t  gcl_gl_read_pixels_rgba8(
    GLint x, GLint y, GLsizei width, GLsizei height, GLenum format, GLenum pixel_type,
    const uint8_t *fb_ptr, size_t fb_len, uint32_t fb_w, uint32_t fb_h,
    uint8_t *out_ptr, size_t out_len
);
extern int32_t  gcl_gl_blit_framebuffer_rgba8(
    GLint sx0, GLint sy0, GLint sx1, GLint sy1,
    GLint dx0, GLint dy0, GLint dx1, GLint dy1,
    GLbitfield mask, GLenum filter,
    const uint8_t *src_ptr, size_t src_len, uint32_t src_w, uint32_t src_h,
    uint8_t *dst_ptr, size_t dst_len, uint32_t dst_w, uint32_t dst_h
);
extern GLuint   gcl_gl_dispatch_compute(GLuint gx, GLuint gy, GLuint gz);
extern void     gcl_gl_memory_barrier(GLbitfield barriers);
extern int32_t  gcl_gl_translate_compute_to_ptx(
    const uint8_t *glsl_ptr, size_t glsl_len,
    uint8_t *ptx_out, size_t ptx_cap,
    size_t *out_len, GclGlComputeMetadata *out_meta
);

/* ---- Lazy nvcuda.dll Probe & Live VRAM / Host Buffer + Texture + Compute Backing ---- */
typedef uint64_t CUdeviceptr;
typedef int      CUdevice;
typedef void*    CUcontext;
typedef void*    CUmodule;
typedef void*    CUfunction;
typedef void*    CUstream;

typedef int (*pfn_cuInit)(unsigned int);
typedef int (*pfn_cuDeviceGetCount)(int*);
typedef int (*pfn_cuDeviceGet)(CUdevice*, int);
typedef int (*pfn_cuDeviceGetName)(char*, int, int);
typedef int (*pfn_cuDevicePrimaryCtxRetain)(CUcontext*, CUdevice);
typedef int (*pfn_cuCtxCreate_v2)(CUcontext*, unsigned int, CUdevice);
typedef int (*pfn_cuCtxSetCurrent)(CUcontext);
typedef int (*pfn_cuCtxGetCurrent)(CUcontext*);
typedef int (*pfn_cuCtxSynchronize)(void);
typedef int (*pfn_cuMemAlloc_v2)(CUdeviceptr*, size_t);
typedef int (*pfn_cuMemFree_v2)(CUdeviceptr);
typedef int (*pfn_cuMemcpyHtoD_v2)(CUdeviceptr, const void*, size_t);
typedef int (*pfn_cuMemcpyDtoH_v2)(void*, CUdeviceptr, size_t);
typedef int (*pfn_cuModuleLoadData)(CUmodule*, const void*);
typedef int (*pfn_cuModuleUnload)(CUmodule);
typedef int (*pfn_cuModuleGetFunction)(CUfunction*, CUmodule, const char*);
typedef int (*pfn_cuLaunchKernel)(
    CUfunction,
    unsigned int, unsigned int, unsigned int,
    unsigned int, unsigned int, unsigned int,
    unsigned int, CUstream, void**, void**
);

#define GCL_GL_MAX_BACKINGS      256
#define GCL_GL_MAX_SHADERS       128
#define GCL_GL_MAX_PROGRAMS      64
#define GCL_GL_MAX_CTX_BINDINGS  64
#define GCL_GL_MAX_TEX_UNITS     32
#define GCL_GL_TEX_TARGET_SLOTS  11
#define GCL_GL_MAX_TEX_META      4096
#define GCL_GL_MAX_RBO_META      1024
#define GCL_GL_COMPUTE_SHADER_ENUM 0x91B9
#define GCL_GL_LINK_STATUS_ENUM    0x8B82

typedef struct GclGlCudaState {
    int                          active;
    CUdevice                     dev;
    CUcontext                    ctx;
    pfn_cuCtxSetCurrent          f_ctx_set_current;
    pfn_cuCtxGetCurrent          f_ctx_get_current;
    pfn_cuCtxSynchronize         f_ctx_sync;
    pfn_cuMemAlloc_v2            f_mem_alloc;
    pfn_cuMemFree_v2             f_mem_free;
    pfn_cuMemcpyHtoD_v2          f_memcpy_htod;
    pfn_cuMemcpyDtoH_v2          f_memcpy_dtoh;
    pfn_cuModuleLoadData         f_module_load_data;
    pfn_cuModuleUnload           f_module_unload;
    pfn_cuModuleGetFunction      f_module_get_func;
    pfn_cuLaunchKernel           f_launch_kernel;
    uint32_t                     vram_alloc_count;
    uint32_t                     host_alloc_count;
    uint32_t                     htod_count;
    uint32_t                     dtoh_count;
    uint64_t                     total_vram_bytes;
} GclGlCudaState;

typedef struct GclGlBufBacking {
    int         active;
    GLuint      buf_id;
    size_t      size;
    int         is_vram;
    CUdeviceptr dptr;
    uint8_t*    host_ptr;
} GclGlBufBacking;

typedef struct GclGlTexBacking {
    int         active;
    GLuint      tex_id;
    GLsizei     width;
    GLsizei     height;
    uint32_t    bpp;
    size_t      size;
    int         is_vram;
    CUdeviceptr dptr;
    uint8_t*    host_ptr;
} GclGlTexBacking;

typedef struct GclGlShaderSrc {
    int    active;
    GLuint shader_id;
    GLenum shader_type;
    char*  src;
    size_t len;
} GclGlShaderSrc;

typedef struct GclGlComputeProg {
    int                  active;
    GLuint               prog_id;
    GLuint               compute_shader_id;
    int                  has_cuda_kernel;
    CUmodule             module;
    CUfunction           func;
    GclGlComputeMetadata meta;
} GclGlComputeProg;

typedef struct GclGlDefaultFb {
    uint8_t *pixels;
    uint32_t width;
    uint32_t height;
    size_t   cap_bytes;
} GclGlDefaultFb;

typedef struct GclGlCtxBindings {
    int      in_use;
    uint64_t dhglrc;
    uint32_t active_unit;
    GLuint   bound_tex[GCL_GL_MAX_TEX_UNITS][GCL_GL_TEX_TARGET_SLOTS];
    GLuint   bound_rbo;
} GclGlCtxBindings;

typedef struct GclGlTexMeta {
    int     active;
    GLuint  tex_id;
    GLenum  target;
    GLenum  internal_format;
    GLsizei width;
    GLsizei height;
    GLsizei depth;
    GLsizei levels;
    GLsizei samples;
    uint8_t immutable;
    uint8_t fixed_sample_locations;
    uint8_t ever_bound;
} GclGlTexMeta;

typedef struct GclGlRboMeta {
    int     active;
    GLuint  rbo_id;
    GLenum  internal_format;
    GLsizei width;
    GLsizei height;
    GLsizei samples;
    uint8_t ever_bound;
} GclGlRboMeta;

static GclGlCudaState    g_gl_cuda;
static GclGlBufBacking   g_gl_bufs[GCL_GL_MAX_BACKINGS];
static GclGlTexBacking   g_gl_texs[GCL_GL_MAX_BACKINGS];
static GclGlShaderSrc    g_gl_shaders[GCL_GL_MAX_SHADERS];
static GclGlComputeProg  g_gl_progs[GCL_GL_MAX_PROGRAMS];
static GclGlDefaultFb    g_gl_default_fb;
static GclGlCtxBindings  g_gl_ctx_bindings[GCL_GL_MAX_CTX_BINDINGS];
static GclGlCtxBindings  g_gl_default_ctx_bindings;
static GclGlTexMeta      g_gl_tex_meta[GCL_GL_MAX_TEX_META];
static GclGlTexMeta      g_gl_proxy_tex_meta[GCL_GL_TEX_TARGET_SLOTS];
static GclGlRboMeta      g_gl_rbo_meta[GCL_GL_MAX_RBO_META];
static __declspec(thread) uint64_t g_tls_dhglrc = 0;
static SRWLOCK           g_gl_buf_lock = SRWLOCK_INIT;
static INIT_ONCE         g_gl_cuda_probe_once = INIT_ONCE_STATIC_INIT;

/* ---- Wave 36B: Texture & Renderbuffer Binding + Level Parameter State ---- */

static int gl_tex_target_to_slot(GLenum target, int allow_cube_faces) {
    switch (target) {
        case 0x0DE0u: return 0;  /* GL_TEXTURE_1D */
        case 0x0DE1u: return 1;  /* GL_TEXTURE_2D */
        case 0x806Fu: return 2;  /* GL_TEXTURE_3D */
        case 0x84F5u: return 3;  /* GL_TEXTURE_RECTANGLE */
        case 0x8513u: return 4;  /* GL_TEXTURE_CUBE_MAP */
        case 0x8C18u: return 5;  /* GL_TEXTURE_1D_ARRAY */
        case 0x8C1Au: return 6;  /* GL_TEXTURE_2D_ARRAY */
        case 0x8C2Au: return 7;  /* GL_TEXTURE_BUFFER */
        case 0x9009u: return 8;  /* GL_TEXTURE_CUBE_MAP_ARRAY */
        case 0x9100u: return 9;  /* GL_TEXTURE_2D_MULTISAMPLE */
        case 0x9102u: return 10; /* GL_TEXTURE_2D_MULTISAMPLE_ARRAY */
        default:
            if (allow_cube_faces && target >= 0x8515u && target <= 0x851Au) {
                return 4; /* GL_TEXTURE_CUBE_MAP_POSITIVE_X .. NEGATIVE_Z */
            }
            return -1;
    }
}

static int gl_proxy_tex_target_to_slot(GLenum target) {
    switch (target) {
        case 0x8063u: return 0;  /* GL_PROXY_TEXTURE_1D */
        case 0x8064u: return 1;  /* GL_PROXY_TEXTURE_2D */
        case 0x8070u: return 2;  /* GL_PROXY_TEXTURE_3D */
        case 0x84F7u: return 3;  /* GL_PROXY_TEXTURE_RECTANGLE */
        case 0x851Bu: return 4;  /* GL_PROXY_TEXTURE_CUBE_MAP */
        case 0x8C19u: return 5;  /* GL_PROXY_TEXTURE_1D_ARRAY */
        case 0x8C1Bu: return 6;  /* GL_PROXY_TEXTURE_2D_ARRAY */
        case 0x900Bu: return 8;  /* GL_PROXY_TEXTURE_CUBE_MAP_ARRAY */
        case 0x9101u: return 9;  /* GL_PROXY_TEXTURE_2D_MULTISAMPLE */
        case 0x9103u: return 10; /* GL_PROXY_TEXTURE_2D_MULTISAMPLE_ARRAY */
        default:      return -1;
    }
}

static int gl_tex_binding_pname_to_slot(GLenum pname) {
    switch (pname) {
        case 0x8068u: return 0;  /* GL_TEXTURE_BINDING_1D */
        case 0x8069u: return 1;  /* GL_TEXTURE_BINDING_2D */
        case 0x806Au: return 2;  /* GL_TEXTURE_BINDING_3D */
        case 0x84F6u: return 3;  /* GL_TEXTURE_BINDING_RECTANGLE */
        case 0x8514u: return 4;  /* GL_TEXTURE_BINDING_CUBE_MAP */
        case 0x8C1Cu: return 5;  /* GL_TEXTURE_BINDING_1D_ARRAY */
        case 0x8C1Du: return 6;  /* GL_TEXTURE_BINDING_2D_ARRAY */
        case 0x8C2Cu: return 7;  /* GL_TEXTURE_BINDING_BUFFER */
        case 0x900Au: return 8;  /* GL_TEXTURE_BINDING_CUBE_MAP_ARRAY */
        case 0x9104u: return 9;  /* GL_TEXTURE_BINDING_2D_MULTISAMPLE */
        case 0x9105u: return 10; /* GL_TEXTURE_BINDING_2D_MULTISAMPLE_ARRAY */
        default:      return -1;
    }
}

static GLenum gl_normalize_internal_format(GLenum internalformat) {
    switch (internalformat) {
        case 1u:
        case 0x1903u: /* GL_RED */
        case 0x1909u: /* GL_LUMINANCE */
            return 0x8229u; /* GL_R8 */
        case 2u:
        case 0x8227u: /* GL_RG */
        case 0x190Au: /* GL_LUMINANCE_ALPHA */
            return 0x822Bu; /* GL_RG8 */
        case 3u:
        case 0x1907u: /* GL_RGB */
        case 0x80E0u: /* GL_BGR */
            return 0x8051u; /* GL_RGB8 */
        case 4u:
        case 0x1908u: /* GL_RGBA */
        case 0x80E1u: /* GL_BGRA */
            return 0x8058u; /* GL_RGBA8 */
        case 0x1902u: /* GL_DEPTH_COMPONENT */
            return 0x81A6u; /* GL_DEPTH_COMPONENT24 */
        case 0x84F9u: /* GL_DEPTH_STENCIL */
            return 0x88F0u; /* GL_DEPTH24_STENCIL8 */
        default:
            return internalformat;
    }
}

static GLenum gl_rust_compat_internal_format(GLenum norm_ifmt) {
    switch (norm_ifmt) {
        case 0x8229u: /* GL_R8 */
        case 0x822Bu: /* GL_RG8 */
        case 0x8051u: /* GL_RGB8 */
        case 0x8058u: /* GL_RGBA8 */
        case 0x8C43u: /* GL_SRGB8_ALPHA8 */
        case 0x822Eu: /* GL_R32F */
        case 0x8230u: /* GL_RG32F */
        case 0x8815u: /* GL_RGB32F */
        case 0x881Au: /* GL_RGBA16F */
        case 0x8814u: /* GL_RGBA32F */
        case 0x88F0u: /* GL_DEPTH24_STENCIL8 */
        case 0x8CACu: /* GL_DEPTH_COMPONENT32F */
            return norm_ifmt;
        default:
            return (norm_ifmt != 0) ? 0x8058u : 0u;
    }
}

static GLenum gl_rust_compat_pixel_format(GLenum format) {
    switch (format) {
        case 0x1903u: /* GL_RED */
        case 0x8227u: /* GL_RG */
        case 0x1907u: /* GL_RGB */
        case 0x1908u: /* GL_RGBA */
        case 0x80E1u: /* GL_BGRA */
        case 0x1902u: /* GL_DEPTH_COMPONENT */
        case 0x84F9u: /* GL_DEPTH_STENCIL */
            return format;
        case 0x1909u: /* GL_LUMINANCE */
        case 0x8D94u: /* GL_RED_INTEGER */
            return 0x1903u;
        case 0x190Au: /* GL_LUMINANCE_ALPHA */
        case 0x8228u: /* GL_RG_INTEGER */
            return 0x8227u;
        case 0x80E0u: /* GL_BGR */
        case 0x8D98u: /* GL_RGB_INTEGER */
        case 0x8D9Au: /* GL_BGR_INTEGER */
            return 0x1907u;
        case 0x8D99u: /* GL_RGBA_INTEGER */
        case 0x8D9Bu: /* GL_BGRA_INTEGER */
            return 0x1908u;
        default:
            return format;
    }
}

static GLenum gl_rust_compat_pixel_type(GLenum type) {
    switch (type) {
        case 0x1401u: /* GL_UNSIGNED_BYTE */
        case 0x1403u: /* GL_UNSIGNED_SHORT */
        case 0x1405u: /* GL_UNSIGNED_INT */
        case 0x1406u: /* GL_FLOAT */
        case 0x140Bu: /* GL_HALF_FLOAT */
        case 0x84FAu: /* GL_UNSIGNED_INT_24_8 */
            return type;
        case 0x1400u: /* GL_BYTE */
        case 0x8035u: /* GL_UNSIGNED_INT_8_8_8_8 */
        case 0x8367u: /* GL_UNSIGNED_INT_8_8_8_8_REV */
        case 0x8036u: /* GL_UNSIGNED_INT_10_10_10_2 */
        case 0x8368u: /* GL_UNSIGNED_INT_2_10_10_10_REV */
            return 0x1401u;
        case 0x1402u: /* GL_SHORT */
            return 0x1403u;
        case 0x1404u: /* GL_INT */
            return 0x1405u;
        default:
            return type;
    }
}

static uint32_t gl_internal_format_bpp(GLenum norm_ifmt) {
    switch (norm_ifmt) {
        case 0x8229u: case 0x8F94u: case 0x8231u: case 0x8232u: /* R8* */
        case 0x8D48u: /* STENCIL_INDEX8 */
            return 1;
        case 0x822Bu: case 0x8F95u: case 0x8237u: case 0x8238u: /* RG8* */
        case 0x822Au: case 0x8F98u: case 0x822Du: case 0x8233u: case 0x8234u: /* R16* */
        case 0x8D62u: case 0x8056u: case 0x8057u: case 0x81A5u: /* RGB565/RGBA4/RGB5_A1/DEPTH16 */
            return 2;
        case 0x8051u: case 0x8F96u: case 0x8C41u: case 0x8D8Fu: case 0x8D7Du: /* RGB8* */
            return 3;
        case 0x8054u: case 0x8F9Au: case 0x881Bu: case 0x8D89u: case 0x8D77u: /* RGB16* */
            return 6;
        case 0x805Bu: case 0x8F9Bu: case 0x881Au: case 0x8D88u: case 0x8D76u: /* RGBA16* */
        case 0x822Eu: /* wait: R32F is 4, RG32F is 8 */
            return (norm_ifmt == 0x822Eu) ? 4u : 8u;
        case 0x8230u: case 0x823Bu: case 0x823Cu: /* RG32* */
        case 0x8CADu: /* DEPTH32F_STENCIL8 */
            return 8;
        case 0x8815u: case 0x8D83u: case 0x8D71u: /* RGB32* */
            return 12;
        case 0x8814u: case 0x8D82u: case 0x8D70u: /* RGBA32* */
            return 16;
        default:
            return 4;
    }
}

static void gl_format_component_bits(
    GLenum norm_ifmt,
    GLint *out_r, GLint *out_g, GLint *out_b, GLint *out_a,
    GLint *out_d, GLint *out_s, GLenum *out_comp_type
) {
    GLint r = 0, g = 0, b = 0, a = 0, d = 0, s = 0;
    /* GL_UNSIGNED_NORMALIZED = 0x8C17, GL_SNORM = 0x8F90, GL_FLOAT = 0x1406, GL_INT = 0x1404, GL_UNSIGNED_INT = 0x1405 */
    GLenum ctype = 0x8C17u;
    if (norm_ifmt == 0) {
        ctype = 0;
    } else {
        switch (norm_ifmt) {
            case 0x8229u: r = 8; break;                                      /* GL_R8 */
            case 0x8F94u: r = 8; ctype = 0x8F90u; break;                     /* GL_R8_SNORM */
            case 0x8231u: r = 8; ctype = 0x1404u; break;                     /* GL_R8I */
            case 0x8232u: r = 8; ctype = 0x1405u; break;                     /* GL_R8UI */
            case 0x822Au: r = 16; break;                                     /* GL_R16 */
            case 0x8F98u: r = 16; ctype = 0x8F90u; break;                    /* GL_R16_SNORM */
            case 0x822Du: r = 16; ctype = 0x1406u; break;                    /* GL_R16F */
            case 0x8233u: r = 16; ctype = 0x1404u; break;                    /* GL_R16I */
            case 0x8234u: r = 16; ctype = 0x1405u; break;                    /* GL_R16UI */
            case 0x822Eu: r = 32; ctype = 0x1406u; break;                    /* GL_R32F */
            case 0x8235u: r = 32; ctype = 0x1404u; break;                    /* GL_R32I */
            case 0x8236u: r = 32; ctype = 0x1405u; break;                    /* GL_R32UI */

            case 0x822Bu: r = 8; g = 8; break;                               /* GL_RG8 */
            case 0x8F95u: r = 8; g = 8; ctype = 0x8F90u; break;              /* GL_RG8_SNORM */
            case 0x8237u: r = 8; g = 8; ctype = 0x1404u; break;              /* GL_RG8I */
            case 0x8238u: r = 8; g = 8; ctype = 0x1405u; break;              /* GL_RG8UI */
            case 0x822Cu: r = 16; g = 16; break;                             /* GL_RG16 */
            case 0x8F99u: r = 16; g = 16; ctype = 0x8F90u; break;            /* GL_RG16_SNORM */
            case 0x822Fu: r = 16; g = 16; ctype = 0x1406u; break;            /* GL_RG16F */
            case 0x8239u: r = 16; g = 16; ctype = 0x1404u; break;            /* GL_RG16I */
            case 0x823Au: r = 16; g = 16; ctype = 0x1405u; break;            /* GL_RG16UI */
            case 0x8230u: r = 32; g = 32; ctype = 0x1406u; break;            /* GL_RG32F */
            case 0x823Bu: r = 32; g = 32; ctype = 0x1404u; break;            /* GL_RG32I */
            case 0x823Cu: r = 32; g = 32; ctype = 0x1405u; break;            /* GL_RG32UI */

            case 0x8D62u: r = 5; g = 6; b = 5; break;                        /* GL_RGB565 */
            case 0x8051u: case 0x8C41u: r = 8; g = 8; b = 8; break;          /* GL_RGB8 / GL_SRGB8 */
            case 0x8F96u: r = 8; g = 8; b = 8; ctype = 0x8F90u; break;       /* GL_RGB8_SNORM */
            case 0x8D8Fu: r = 8; g = 8; b = 8; ctype = 0x1404u; break;       /* GL_RGB8I */
            case 0x8D7Du: r = 8; g = 8; b = 8; ctype = 0x1405u; break;       /* GL_RGB8UI */
            case 0x8C3Au: r = 11; g = 11; b = 10; ctype = 0x1406u; break;    /* GL_R11F_G11F_B10F */
            case 0x8054u: r = 16; g = 16; b = 16; break;                     /* GL_RGB16 */
            case 0x8F9Au: r = 16; g = 16; b = 16; ctype = 0x8F90u; break;    /* GL_RGB16_SNORM */
            case 0x881Bu: r = 16; g = 16; b = 16; ctype = 0x1406u; break;    /* GL_RGB16F */
            case 0x8D89u: r = 16; g = 16; b = 16; ctype = 0x1404u; break;    /* GL_RGB16I */
            case 0x8D77u: r = 16; g = 16; b = 16; ctype = 0x1405u; break;    /* GL_RGB16UI */
            case 0x8815u: r = 32; g = 32; b = 32; ctype = 0x1406u; break;    /* GL_RGB32F */
            case 0x8D83u: r = 32; g = 32; b = 32; ctype = 0x1404u; break;    /* GL_RGB32I */
            case 0x8D71u: r = 32; g = 32; b = 32; ctype = 0x1405u; break;    /* GL_RGB32UI */

            case 0x8056u: r = 4; g = 4; b = 4; a = 4; break;                 /* GL_RGBA4 */
            case 0x8057u: r = 5; g = 5; b = 5; a = 1; break;                 /* GL_RGB5_A1 */
            case 0x8058u: case 0x8C43u: r = 8; g = 8; b = 8; a = 8; break;   /* GL_RGBA8 / GL_SRGB8_ALPHA8 */
            case 0x8F97u: r = 8; g = 8; b = 8; a = 8; ctype = 0x8F90u; break;/* GL_RGBA8_SNORM */
            case 0x8D8Eu: r = 8; g = 8; b = 8; a = 8; ctype = 0x1404u; break;/* GL_RGBA8I */
            case 0x8D7Cu: r = 8; g = 8; b = 8; a = 8; ctype = 0x1405u; break;/* GL_RGBA8UI */
            case 0x8059u: r = 10; g = 10; b = 10; a = 2; break;              /* GL_RGB10_A2 */
            case 0x906Fu: r = 10; g = 10; b = 10; a = 2; ctype = 0x1405u; break; /* GL_RGB10_A2UI */
            case 0x805Bu: r = 16; g = 16; b = 16; a = 16; break;             /* GL_RGBA16 */
            case 0x8F9Bu: r = 16; g = 16; b = 16; a = 16; ctype = 0x8F90u; break; /* GL_RGBA16_SNORM */
            case 0x881Au: r = 16; g = 16; b = 16; a = 16; ctype = 0x1406u; break; /* GL_RGBA16F */
            case 0x8D88u: r = 16; g = 16; b = 16; a = 16; ctype = 0x1404u; break; /* GL_RGBA16I */
            case 0x8D76u: r = 16; g = 16; b = 16; a = 16; ctype = 0x1405u; break; /* GL_RGBA16UI */
            case 0x8814u: r = 32; g = 32; b = 32; a = 32; ctype = 0x1406u; break; /* GL_RGBA32F */
            case 0x8D82u: r = 32; g = 32; b = 32; a = 32; ctype = 0x1404u; break; /* GL_RGBA32I */
            case 0x8D70u: r = 32; g = 32; b = 32; a = 32; ctype = 0x1405u; break; /* GL_RGBA32UI */

            case 0x81A5u: d = 16; break;                                     /* GL_DEPTH_COMPONENT16 */
            case 0x81A6u: d = 24; break;                                     /* GL_DEPTH_COMPONENT24 */
            case 0x81A7u: d = 32; break;                                     /* GL_DEPTH_COMPONENT32 */
            case 0x8CACu: d = 32; ctype = 0x1406u; break;                    /* GL_DEPTH_COMPONENT32F */
            case 0x88F0u: d = 24; s = 8; break;                              /* GL_DEPTH24_STENCIL8 */
            case 0x8CADu: d = 32; s = 8; ctype = 0x1406u; break;             /* GL_DEPTH32F_STENCIL8 */
            case 0x8D48u: s = 8; ctype = 0x1405u; break;                     /* GL_STENCIL_INDEX8 */
            default:      r = 8; g = 8; b = 8; a = 8; break;
        }
    }
    if (out_r) *out_r = r;
    if (out_g) *out_g = g;
    if (out_b) *out_b = b;
    if (out_a) *out_a = a;
    if (out_d) *out_d = d;
    if (out_s) *out_s = s;
    if (out_comp_type) *out_comp_type = ctype;
}

static GclGlCtxBindings *gl_ctx_bindings_get_or_create_locked(uint64_t dhglrc) {
    if (dhglrc == 0) {
        return &g_gl_default_ctx_bindings;
    }
    for (int i = 0; i < GCL_GL_MAX_CTX_BINDINGS; ++i) {
        if (g_gl_ctx_bindings[i].in_use && g_gl_ctx_bindings[i].dhglrc == dhglrc) {
            return &g_gl_ctx_bindings[i];
        }
    }
    for (int i = 0; i < GCL_GL_MAX_CTX_BINDINGS; ++i) {
        if (!g_gl_ctx_bindings[i].in_use) {
            memset(&g_gl_ctx_bindings[i], 0, sizeof(g_gl_ctx_bindings[i]));
            g_gl_ctx_bindings[i].in_use = 1;
            g_gl_ctx_bindings[i].dhglrc = dhglrc;
            return &g_gl_ctx_bindings[i];
        }
    }
    return &g_gl_default_ctx_bindings;
}

static GclGlCtxBindings *gl_ctx_bindings_current_locked(void) {
    return gl_ctx_bindings_get_or_create_locked(g_tls_dhglrc);
}

static GclGlTexMeta *gl_tex_meta_find_locked(GLuint tex_id) {
    if (tex_id == 0) {
        return NULL;
    }
    for (int i = 0; i < GCL_GL_MAX_TEX_META; ++i) {
        if (g_gl_tex_meta[i].active && g_gl_tex_meta[i].tex_id == tex_id) {
            return &g_gl_tex_meta[i];
        }
    }
    return NULL;
}

static GclGlTexMeta *gl_tex_meta_get_or_create_locked(GLuint tex_id) {
    if (tex_id == 0) {
        return NULL;
    }
    GclGlTexMeta *m = gl_tex_meta_find_locked(tex_id);
    if (m != NULL) {
        return m;
    }
    for (int i = 0; i < GCL_GL_MAX_TEX_META; ++i) {
        if (!g_gl_tex_meta[i].active) {
            memset(&g_gl_tex_meta[i], 0, sizeof(g_gl_tex_meta[i]));
            g_gl_tex_meta[i].active = 1;
            g_gl_tex_meta[i].tex_id = tex_id;
            g_gl_tex_meta[i].levels = 1;
            g_gl_tex_meta[i].samples = 1;
            return &g_gl_tex_meta[i];
        }
    }
    return NULL;
}

static GclGlRboMeta *gl_rbo_meta_find_locked(GLuint rbo_id) {
    if (rbo_id == 0) {
        return NULL;
    }
    for (int i = 0; i < GCL_GL_MAX_RBO_META; ++i) {
        if (g_gl_rbo_meta[i].active && g_gl_rbo_meta[i].rbo_id == rbo_id) {
            return &g_gl_rbo_meta[i];
        }
    }
    return NULL;
}

static GclGlRboMeta *gl_rbo_meta_get_or_create_locked(GLuint rbo_id) {
    if (rbo_id == 0) {
        return NULL;
    }
    GclGlRboMeta *m = gl_rbo_meta_find_locked(rbo_id);
    if (m != NULL) {
        return m;
    }
    for (int i = 0; i < GCL_GL_MAX_RBO_META; ++i) {
        if (!g_gl_rbo_meta[i].active) {
            memset(&g_gl_rbo_meta[i], 0, sizeof(g_gl_rbo_meta[i]));
            g_gl_rbo_meta[i].active = 1;
            g_gl_rbo_meta[i].rbo_id = rbo_id;
            g_gl_rbo_meta[i].samples = 1;
            return &g_gl_rbo_meta[i];
        }
    }
    return NULL;
}

static GLuint gl_get_bound_tex_for_target_locked(GLenum target, int allow_cube_faces) {
    int slot = gl_tex_target_to_slot(target, allow_cube_faces);
    if (slot < 0) {
        return 0;
    }
    GclGlCtxBindings *ctx = gl_ctx_bindings_current_locked();
    return ctx->bound_tex[ctx->active_unit][slot];
}

static void gl_record_tex_meta_locked(
    GclGlTexMeta *m,
    GLenum canonical_target,
    GLint level,
    GLenum internalformat,
    GLsizei width,
    GLsizei height,
    GLsizei depth,
    GLsizei levels_override,
    GLsizei samples,
    uint8_t immutable,
    uint8_t fixed_sample_locations
) {
    if (m == NULL) {
        return;
    }
    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    if (canonical_target != 0) {
        m->target = canonical_target;
    }
    m->internal_format = norm_ifmt;
    if (level == 0) {
        m->width = width;
        m->height = height;
        m->depth = depth;
    } else if (level > 0 && m->width == 0 && width > 0) {
        int sh = level < 15 ? level : 15;
        m->width = width << sh;
        m->height = (height > 0) ? (height << sh) : 1;
        m->depth = (depth > 1 && canonical_target == 0x806Fu) ? (depth << sh) : depth;
    }
    if (levels_override > 0) {
        m->levels = levels_override;
    } else if (level + 1 > m->levels) {
        m->levels = level + 1;
    }
    m->samples = samples > 0 ? samples : 1;
    if (immutable) {
        m->immutable = 1;
    }
    m->fixed_sample_locations = fixed_sample_locations;
    m->ever_bound = 1;
}

static GLint gl_eval_tex_level_param_locked(const GclGlTexMeta *m, GLint level, GLenum pname) {
    if (m == NULL || !m->active || level < 0) {
        return 0;
    }
    if (m->immutable && m->levels > 0 && level >= m->levels) {
        return 0;
    }
    int shift = (level < 30) ? (int)level : 30;
    GLint r = 0, g = 0, b = 0, a = 0, d = 0, s = 0;
    GLenum ctype = 0;
    gl_format_component_bits(m->internal_format, &r, &g, &b, &a, &d, &s, &ctype);

    switch (pname) {
        case 0x1000u: /* GL_TEXTURE_WIDTH */
            if (m->width <= 0) return 0;
            if (level == 0) return (GLint)m->width;
            return (m->width >> shift) > 0 ? (GLint)(m->width >> shift) : 1;
        case 0x1001u: /* GL_TEXTURE_HEIGHT */
            if (m->height <= 0) return 0;
            if (level == 0 || m->target == 0x0DE0u /* 1D */ || m->target == 0x8C18u /* 1D_ARRAY */) {
                return (GLint)m->height;
            }
            return (m->height >> shift) > 0 ? (GLint)(m->height >> shift) : 1;
        case 0x8071u: /* GL_TEXTURE_DEPTH */
            if (m->depth <= 0) return (m->width > 0) ? 1 : 0;
            if (level == 0 || m->target != 0x806Fu /* only GL_TEXTURE_3D shrinks depth per mip */) {
                return (GLint)m->depth;
            }
            return (m->depth >> shift) > 0 ? (GLint)(m->depth >> shift) : 1;
        case 0x1003u: /* GL_TEXTURE_INTERNAL_FORMAT */
            return (GLint)m->internal_format;
        case 0x805Cu: /* GL_TEXTURE_RED_SIZE */
            return (m->width > 0) ? r : 0;
        case 0x805Du: /* GL_TEXTURE_GREEN_SIZE */
            return (m->width > 0) ? g : 0;
        case 0x805Eu: /* GL_TEXTURE_BLUE_SIZE */
            return (m->width > 0) ? b : 0;
        case 0x805Fu: /* GL_TEXTURE_ALPHA_SIZE */
            return (m->width > 0) ? a : 0;
        case 0x884Au: /* GL_TEXTURE_DEPTH_SIZE */
            return (m->width > 0) ? d : 0;
        case 0x88F1u: /* GL_TEXTURE_STENCIL_SIZE */
            return (m->width > 0) ? s : 0;
        case 0x8C10u: /* GL_TEXTURE_RED_TYPE */
            return (m->width > 0 && r > 0) ? (GLint)ctype : 0;
        case 0x8C11u: /* GL_TEXTURE_GREEN_TYPE */
            return (m->width > 0 && g > 0) ? (GLint)ctype : 0;
        case 0x8C12u: /* GL_TEXTURE_BLUE_TYPE */
            return (m->width > 0 && b > 0) ? (GLint)ctype : 0;
        case 0x8C13u: /* GL_TEXTURE_ALPHA_TYPE */
            return (m->width > 0 && a > 0) ? (GLint)ctype : 0;
        case 0x8C16u: /* GL_TEXTURE_DEPTH_TYPE */
            return (m->width > 0 && d > 0) ? (GLint)ctype : 0;
        case 0x9106u: /* GL_TEXTURE_SAMPLES */
            return (m->width > 0) ? (GLint)(m->samples > 0 ? m->samples : 1) : 0;
        case 0x9107u: /* GL_TEXTURE_FIXED_SAMPLE_LOCATIONS */
            return (GLint)m->fixed_sample_locations;
        case 0x86A1u: /* GL_TEXTURE_COMPRESSED */
            return 0;
        case 0x1005u: /* GL_TEXTURE_BORDER */
            return 0;
        default:
            return 0;
    }
}

static GLint gl_eval_rbo_param_locked(const GclGlRboMeta *m, GLenum pname) {
    if (m == NULL || !m->active) {
        return 0;
    }
    GLint r = 0, g = 0, b = 0, a = 0, d = 0, s = 0;
    gl_format_component_bits(m->internal_format, &r, &g, &b, &a, &d, &s, NULL);
    switch (pname) {
        case 0x8D42u: /* GL_RENDERBUFFER_WIDTH */
            return (GLint)m->width;
        case 0x8D43u: /* GL_RENDERBUFFER_HEIGHT */
            return (GLint)m->height;
        case 0x8D44u: /* GL_RENDERBUFFER_INTERNAL_FORMAT */
            return (GLint)m->internal_format;
        case 0x8CABu: /* GL_RENDERBUFFER_SAMPLES */
            return (GLint)(m->samples > 0 ? m->samples : 1);
        case 0x8D50u: /* GL_RENDERBUFFER_RED_SIZE */
            return (m->width > 0) ? r : 0;
        case 0x8D51u: /* GL_RENDERBUFFER_GREEN_SIZE */
            return (m->width > 0) ? g : 0;
        case 0x8D52u: /* GL_RENDERBUFFER_BLUE_SIZE */
            return (m->width > 0) ? b : 0;
        case 0x8D53u: /* GL_RENDERBUFFER_ALPHA_SIZE */
            return (m->width > 0) ? a : 0;
        case 0x8D54u: /* GL_RENDERBUFFER_DEPTH_SIZE */
            return (m->width > 0) ? d : 0;
        case 0x8D55u: /* GL_RENDERBUFFER_STENCIL_SIZE */
            return (m->width > 0) ? s : 0;
        default:
            return 0;
    }
}

static int ensure_gl_cuda_ctx(void) {
    if (!g_gl_cuda.active || !g_gl_cuda.ctx || !g_gl_cuda.f_ctx_set_current) {
        return 0;
    }
    if (g_gl_cuda.f_ctx_get_current) {
        CUcontext cur = NULL;
        if (g_gl_cuda.f_ctx_get_current(&cur) == 0 && cur == g_gl_cuda.ctx) {
            return 1;
        }
    }
    return g_gl_cuda.f_ctx_set_current(g_gl_cuda.ctx) == 0;
}

static BOOL CALLBACK probe_gl_cuda_once(PINIT_ONCE init_once, PVOID param, PVOID *ctx) {
    (void)init_once;
    (void)param;
    (void)ctx;

    HMODULE hcu = LoadLibraryA("nvcuda.dll");
    if (hcu == NULL) {
        return TRUE;
    }

    pfn_cuInit f_init = (pfn_cuInit)GetProcAddress(hcu, "cuInit");
    pfn_cuDeviceGetCount f_cnt = (pfn_cuDeviceGetCount)GetProcAddress(hcu, "cuDeviceGetCount");
    pfn_cuDeviceGet f_dev_get = (pfn_cuDeviceGet)GetProcAddress(hcu, "cuDeviceGet");
    pfn_cuDeviceGetName f_name = (pfn_cuDeviceGetName)GetProcAddress(hcu, "cuDeviceGetName");
    pfn_cuDevicePrimaryCtxRetain f_pctx = (pfn_cuDevicePrimaryCtxRetain)GetProcAddress(hcu, "cuDevicePrimaryCtxRetain");
    pfn_cuCtxCreate_v2 f_ctx_create = (pfn_cuCtxCreate_v2)GetProcAddress(hcu, "cuCtxCreate_v2");
    pfn_cuCtxSetCurrent f_ctx_set = (pfn_cuCtxSetCurrent)GetProcAddress(hcu, "cuCtxSetCurrent");
    pfn_cuCtxGetCurrent f_ctx_get = (pfn_cuCtxGetCurrent)GetProcAddress(hcu, "cuCtxGetCurrent");
    pfn_cuCtxSynchronize f_ctx_sync = (pfn_cuCtxSynchronize)GetProcAddress(hcu, "cuCtxSynchronize");
    pfn_cuMemAlloc_v2 f_alloc = (pfn_cuMemAlloc_v2)GetProcAddress(hcu, "cuMemAlloc_v2");
    pfn_cuMemFree_v2 f_free = (pfn_cuMemFree_v2)GetProcAddress(hcu, "cuMemFree_v2");
    pfn_cuMemcpyHtoD_v2 f_htod = (pfn_cuMemcpyHtoD_v2)GetProcAddress(hcu, "cuMemcpyHtoD_v2");
    pfn_cuMemcpyDtoH_v2 f_dtoh = (pfn_cuMemcpyDtoH_v2)GetProcAddress(hcu, "cuMemcpyDtoH_v2");
    pfn_cuModuleLoadData f_mod_load = (pfn_cuModuleLoadData)GetProcAddress(hcu, "cuModuleLoadData");
    pfn_cuModuleUnload f_mod_unload = (pfn_cuModuleUnload)GetProcAddress(hcu, "cuModuleUnload");
    pfn_cuModuleGetFunction f_mod_fn = (pfn_cuModuleGetFunction)GetProcAddress(hcu, "cuModuleGetFunction");
    pfn_cuLaunchKernel f_launch = (pfn_cuLaunchKernel)GetProcAddress(hcu, "cuLaunchKernel");

    int count = 0;
    if (f_init && f_cnt && f_dev_get && (f_pctx || f_ctx_create) && f_ctx_set &&
        f_alloc && f_free && f_htod && f_dtoh &&
        f_init(0) == 0 && f_cnt(&count) == 0 && count > 0) {
        CUdevice cu_dev = 0;
        if (f_dev_get(&cu_dev, 0) == 0) {
            CUcontext cu_ctx = NULL;
            if (f_pctx && f_pctx(&cu_ctx, cu_dev) != 0) {
                cu_ctx = NULL;
            }
            if (!cu_ctx && f_ctx_create && f_ctx_create(&cu_ctx, 0, cu_dev) != 0) {
                cu_ctx = NULL;
            }
            if (cu_ctx && f_ctx_set(cu_ctx) == 0) {
                g_gl_cuda.dev = cu_dev;
                g_gl_cuda.ctx = cu_ctx;
                g_gl_cuda.f_ctx_set_current = f_ctx_set;
                g_gl_cuda.f_ctx_get_current = f_ctx_get;
                g_gl_cuda.f_ctx_sync = f_ctx_sync;
                g_gl_cuda.f_mem_alloc = f_alloc;
                g_gl_cuda.f_mem_free = f_free;
                g_gl_cuda.f_memcpy_htod = f_htod;
                g_gl_cuda.f_memcpy_dtoh = f_dtoh;
                g_gl_cuda.f_module_load_data = f_mod_load;
                g_gl_cuda.f_module_unload = f_mod_unload;
                g_gl_cuda.f_module_get_func = f_mod_fn;
                g_gl_cuda.f_launch_kernel = f_launch;
                g_gl_cuda.active = 1;

                if (f_name) {
                    char gpu_name[96] = {0};
                    if (f_name(gpu_name, (int)sizeof(gpu_name), cu_dev) == 0 && gpu_name[0] != '\0') {
                        char renderer[128] = {0};
                        snprintf(renderer, sizeof(renderer), "GCL6 %s (OpenGL 4.5)", gpu_name);
                        gcl_gl_set_renderer(renderer);
                    }
                }
            }
        }
    }
    return TRUE;
}

static void ensure_gl_cuda_probed(void) {
    InitOnceExecuteOnce(&g_gl_cuda_probe_once, probe_gl_cuda_once, NULL, NULL);
}

static void gl_buf_free_entry_locked(GclGlBufBacking *e) {
    if (!e || !e->active) {
        return;
    }
    if (e->is_vram) {
        if (e->dptr && g_gl_cuda.active && ensure_gl_cuda_ctx()) {
            g_gl_cuda.f_mem_free(e->dptr);
        }
    } else if (e->host_ptr != NULL) {
        HeapFree(GetProcessHeap(), 0, e->host_ptr);
    }
    memset(e, 0, sizeof(*e));
}

static GclGlBufBacking *gl_buf_find_locked(GLuint buf_id) {
    for (int i = 0; i < GCL_GL_MAX_BACKINGS; ++i) {
        if (g_gl_bufs[i].active && g_gl_bufs[i].buf_id == buf_id) {
            return &g_gl_bufs[i];
        }
    }
    return NULL;
}

static void gl_buf_alloc_backing(GLuint buf_id, size_t size, const void *init_data) {
    if (buf_id == 0) {
        return;
    }
    ensure_gl_cuda_probed();
    AcquireSRWLockExclusive(&g_gl_buf_lock);

    GclGlBufBacking *slot = gl_buf_find_locked(buf_id);
    if (slot != NULL) {
        gl_buf_free_entry_locked(slot);
    } else {
        for (int i = 0; i < GCL_GL_MAX_BACKINGS; ++i) {
            if (!g_gl_bufs[i].active) {
                slot = &g_gl_bufs[i];
                break;
            }
        }
    }

    if (slot != NULL && size > 0) {
        int backed = 0;
        if (g_gl_cuda.active && ensure_gl_cuda_ctx()) {
            CUdeviceptr dptr = 0;
            if (g_gl_cuda.f_mem_alloc(&dptr, size) == 0 && dptr != 0) {
                slot->active = 1;
                slot->buf_id = buf_id;
                slot->size = size;
                slot->is_vram = 1;
                slot->dptr = dptr;
                slot->host_ptr = NULL;
                g_gl_cuda.vram_alloc_count++;
                g_gl_cuda.total_vram_bytes += (uint64_t)size;
                if (init_data != NULL) {
                    if (g_gl_cuda.f_memcpy_htod(dptr, init_data, size) == 0) {
                        g_gl_cuda.htod_count++;
                    }
                }
                backed = 1;
            }
        }
        if (!backed) {
            uint8_t *host = (uint8_t *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, size);
            if (host != NULL) {
                slot->active = 1;
                slot->buf_id = buf_id;
                slot->size = size;
                slot->is_vram = 0;
                slot->dptr = 0;
                slot->host_ptr = host;
                g_gl_cuda.host_alloc_count++;
                if (init_data != NULL) {
                    memcpy(host, init_data, size);
                }
            }
        }
    }

    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

static void gl_buf_write_subdata(GLuint buf_id, size_t offset, size_t size, const void *data) {
    if (buf_id == 0 || size == 0 || data == NULL) {
        return;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlBufBacking *e = gl_buf_find_locked(buf_id);
    if (e != NULL && offset <= e->size && size <= (e->size - offset)) {
        if (e->is_vram) {
            if (g_gl_cuda.active && ensure_gl_cuda_ctx()) {
                if (g_gl_cuda.f_memcpy_htod(e->dptr + (uint64_t)offset, data, size) == 0) {
                    g_gl_cuda.htod_count++;
                }
            }
        } else if (e->host_ptr != NULL) {
            memcpy(e->host_ptr + offset, data, size);
        }
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

static void gl_buf_read_subdata(GLuint buf_id, size_t offset, size_t size, void *data) {
    if (buf_id == 0 || size == 0 || data == NULL) {
        return;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlBufBacking *e = gl_buf_find_locked(buf_id);
    if (e != NULL && offset <= e->size && size <= (e->size - offset)) {
        if (e->is_vram) {
            if (g_gl_cuda.active && ensure_gl_cuda_ctx()) {
                if (g_gl_cuda.f_ctx_sync) {
                    g_gl_cuda.f_ctx_sync();
                }
                if (g_gl_cuda.f_memcpy_dtoh(data, e->dptr + (uint64_t)offset, size) == 0) {
                    g_gl_cuda.dtoh_count++;
                }
            }
        } else if (e->host_ptr != NULL) {
            memcpy(data, e->host_ptr + offset, size);
        }
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

/* ---- Texture VRAM / Host Backing ---- */

static uint32_t gl_pixel_bpp(GLenum format, GLenum type) {
    uint32_t comps = 4;
    switch (format) {
        case 0x1903: /* GL_RED */
        case 0x1902: /* GL_DEPTH_COMPONENT */
        case 0x84F9: /* GL_DEPTH_STENCIL */
            comps = 1;
            break;
        case 0x8227: /* GL_RG */
            comps = 2;
            break;
        case 0x1907: /* GL_RGB */
            comps = 3;
            break;
        case 0x1908: /* GL_RGBA */
        case 0x80E1: /* GL_BGRA */
        default:
            comps = 4;
            break;
    }
    uint32_t comp_bytes = 1;
    switch (type) {
        case 0x1401: /* GL_UNSIGNED_BYTE */
            comp_bytes = 1;
            break;
        case 0x1403: /* GL_UNSIGNED_SHORT */
        case 0x140B: /* GL_HALF_FLOAT */
            comp_bytes = 2;
            break;
        case 0x1405: /* GL_UNSIGNED_INT */
        case 0x1406: /* GL_FLOAT */
        case 0x84FA: /* GL_UNSIGNED_INT_24_8 */
            comp_bytes = 4;
            break;
        default:
            comp_bytes = 1;
            break;
    }
    return comps * comp_bytes;
}

static GclGlTexBacking *gl_tex_find_locked(GLuint tex_id);

static void gl_tex_free_entry_locked(GclGlTexBacking *e) {
    if (!e || !e->active) {
        return;
    }
    if (e->is_vram) {
        if (e->dptr && g_gl_cuda.active && ensure_gl_cuda_ctx()) {
            g_gl_cuda.f_mem_free(e->dptr);
        }
    }
    if (e->host_ptr != NULL) {
        HeapFree(GetProcessHeap(), 0, e->host_ptr);
    }
    memset(e, 0, sizeof(*e));
}

static void gl_tex_ensure_host_shadow_locked(GclGlTexBacking *e, int sync_from_vram) {
    if (!e || !e->active || e->size == 0) {
        return;
    }
    if (e->host_ptr == NULL) {
        e->host_ptr = (uint8_t *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, e->size);
    }
    if (e->is_vram && sync_from_vram && e->host_ptr != NULL &&
        e->dptr != 0 && g_gl_cuda.active && ensure_gl_cuda_ctx()) {
        if (g_gl_cuda.f_ctx_sync) {
            g_gl_cuda.f_ctx_sync();
        }
        if (g_gl_cuda.f_memcpy_dtoh(e->host_ptr, e->dptr, e->size) == 0) {
            g_gl_cuda.dtoh_count++;
        }
    }
}

static void gl_tex_flush_host_shadow_locked(GclGlTexBacking *e) {
    if (!e || !e->active || !e->is_vram || e->host_ptr == NULL || e->dptr == 0 || e->size == 0) {
        return;
    }
    if (g_gl_cuda.active && ensure_gl_cuda_ctx()) {
        if (g_gl_cuda.f_memcpy_htod(e->dptr, e->host_ptr, e->size) == 0) {
            g_gl_cuda.htod_count++;
        }
    }
}

static void gl_ensure_default_fb_locked(uint32_t w, uint32_t h) {
    if (w == 0) w = 1;
    if (h == 0) h = 1;
    if (w > 8192) w = 8192;
    if (h > 8192) h = 8192;
    size_t need = (size_t)w * (size_t)h * 4;
    if (g_gl_default_fb.pixels == NULL || g_gl_default_fb.cap_bytes < need) {
        if (g_gl_default_fb.pixels != NULL) {
            HeapFree(GetProcessHeap(), 0, g_gl_default_fb.pixels);
            g_gl_default_fb.pixels = NULL;
            g_gl_default_fb.cap_bytes = 0;
        }
        uint8_t *mem = (uint8_t *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, need);
        if (mem != NULL) {
            g_gl_default_fb.pixels = mem;
            g_gl_default_fb.cap_bytes = need;
        }
    }
    g_gl_default_fb.width = w;
    g_gl_default_fb.height = h;
}

static int gl_acquire_fb_locked(
    GLuint fbo_id,
    int sync_from_vram,
    uint8_t **out_ptr,
    size_t *out_len,
    uint32_t *out_w,
    uint32_t *out_h,
    GclGlTexBacking **out_tex
) {
    *out_ptr = NULL;
    *out_len = 0;
    *out_w = 0;
    *out_h = 0;
    *out_tex = NULL;

    if (fbo_id != 0) {
        GLuint tid = gcl_gl_get_fbo_color0(fbo_id);
        GclGlTexBacking *t = gl_tex_find_locked(tid);
        if (t != NULL && t->width > 0 && t->height > 0 && t->bpp == 4) {
            gl_tex_ensure_host_shadow_locked(t, sync_from_vram);
            if (t->host_ptr != NULL) {
                *out_ptr = t->host_ptr;
                *out_len = t->size;
                *out_w = (uint32_t)t->width;
                *out_h = (uint32_t)t->height;
                *out_tex = t;
                return 1;
            }
        }
        return 0;
    }

    GLint vp[4] = {0, 0, 64, 64};
    gcl_gl_get_viewport(vp);
    uint32_t w = (vp[2] > 0) ? (uint32_t)vp[2] : 64u;
    uint32_t h = (vp[3] > 0) ? (uint32_t)vp[3] : 64u;
    gl_ensure_default_fb_locked(w, h);
    if (g_gl_default_fb.pixels != NULL) {
        *out_ptr = g_gl_default_fb.pixels;
        *out_len = (size_t)g_gl_default_fb.width * (size_t)g_gl_default_fb.height * 4;
        *out_w = g_gl_default_fb.width;
        *out_h = g_gl_default_fb.height;
        return 1;
    }
    return 0;
}

static GclGlTexBacking *gl_tex_find_locked(GLuint tex_id) {
    for (int i = 0; i < GCL_GL_MAX_BACKINGS; ++i) {
        if (g_gl_texs[i].active && g_gl_texs[i].tex_id == tex_id) {
            return &g_gl_texs[i];
        }
    }
    return NULL;
}

static void gl_tex_alloc_backing_bpp(
    GLuint tex_id, GLsizei width, GLsizei height,
    uint32_t bpp, const void *pixels
) {
    if (tex_id == 0 || width <= 0 || height <= 0) {
        return;
    }
    if (bpp == 0) {
        bpp = 4;
    }
    ensure_gl_cuda_probed();
    size_t size = (size_t)width * (size_t)height * (size_t)bpp;

    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlTexBacking *slot = gl_tex_find_locked(tex_id);
    if (slot != NULL) {
        gl_tex_free_entry_locked(slot);
    } else {
        for (int i = 0; i < GCL_GL_MAX_BACKINGS; ++i) {
            if (!g_gl_texs[i].active) {
                slot = &g_gl_texs[i];
                break;
            }
        }
    }

    if (slot != NULL && size > 0) {
        int backed = 0;
        if (g_gl_cuda.active && ensure_gl_cuda_ctx()) {
            CUdeviceptr dptr = 0;
            if (g_gl_cuda.f_mem_alloc(&dptr, size) == 0 && dptr != 0) {
                slot->active = 1;
                slot->tex_id = tex_id;
                slot->width = width;
                slot->height = height;
                slot->bpp = bpp;
                slot->size = size;
                slot->is_vram = 1;
                slot->dptr = dptr;
                slot->host_ptr = NULL;
                g_gl_cuda.vram_alloc_count++;
                g_gl_cuda.total_vram_bytes += (uint64_t)size;
                if (pixels != NULL) {
                    if (g_gl_cuda.f_memcpy_htod(dptr, pixels, size) == 0) {
                        g_gl_cuda.htod_count++;
                    }
                }
                backed = 1;
            }
        }
        if (!backed) {
            uint8_t *host = (uint8_t *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, size);
            if (host != NULL) {
                slot->active = 1;
                slot->tex_id = tex_id;
                slot->width = width;
                slot->height = height;
                slot->bpp = bpp;
                slot->size = size;
                slot->is_vram = 0;
                slot->dptr = 0;
                slot->host_ptr = host;
                g_gl_cuda.host_alloc_count++;
                if (pixels != NULL) {
                    memcpy(host, pixels, size);
                }
            }
        }
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

static void gl_tex_alloc_backing(
    GLuint tex_id, GLsizei width, GLsizei height,
    GLenum format, GLenum type, const void *pixels
) {
    gl_tex_alloc_backing_bpp(tex_id, width, height, gl_pixel_bpp(format, type), pixels);
}

static void gl_tex_write_subimage(
    GLuint tex_id, GLint xoffset, GLint yoffset,
    GLsizei width, GLsizei height, const void *pixels
) {
    if (tex_id == 0 || width <= 0 || height <= 0 || pixels == NULL) {
        return;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlTexBacking *e = gl_tex_find_locked(tex_id);
    if (e != NULL && xoffset >= 0 && yoffset >= 0 &&
        xoffset + width <= e->width && yoffset + height <= e->height) {
        const uint8_t *src = (const uint8_t *)pixels;
        size_t row_bytes = (size_t)width * (size_t)e->bpp;
        if (e->is_vram) {
            if (g_gl_cuda.active && ensure_gl_cuda_ctx()) {
                if (xoffset == 0 && width == e->width) {
                    size_t dst_off = (size_t)yoffset * (size_t)e->width * (size_t)e->bpp;
                    if (g_gl_cuda.f_memcpy_htod(e->dptr + (uint64_t)dst_off, src, row_bytes * (size_t)height) == 0) {
                        g_gl_cuda.htod_count++;
                    }
                } else {
                    int ok = 1;
                    for (GLsizei r = 0; r < height; ++r) {
                        size_t dst_off = ((size_t)(yoffset + r) * (size_t)e->width + (size_t)xoffset) * (size_t)e->bpp;
                        if (g_gl_cuda.f_memcpy_htod(e->dptr + (uint64_t)dst_off, src + (size_t)r * row_bytes, row_bytes) != 0) {
                            ok = 0;
                            break;
                        }
                    }
                    if (ok) {
                        g_gl_cuda.htod_count++;
                    }
                }
            }
        } else if (e->host_ptr != NULL) {
            for (GLsizei r = 0; r < height; ++r) {
                size_t dst_off = ((size_t)(yoffset + r) * (size_t)e->width + (size_t)xoffset) * (size_t)e->bpp;
                memcpy(e->host_ptr + dst_off, src + (size_t)r * row_bytes, row_bytes);
            }
        }
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

static void gl_tex_read_image(GLuint tex_id, void *pixels) {
    if (tex_id == 0 || pixels == NULL) {
        return;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlTexBacking *e = gl_tex_find_locked(tex_id);
    if (e != NULL && e->size > 0) {
        if (e->is_vram) {
            if (g_gl_cuda.active && ensure_gl_cuda_ctx()) {
                if (g_gl_cuda.f_ctx_sync) {
                    g_gl_cuda.f_ctx_sync();
                }
                if (g_gl_cuda.f_memcpy_dtoh(pixels, e->dptr, e->size) == 0) {
                    g_gl_cuda.dtoh_count++;
                }
            }
        } else if (e->host_ptr != NULL) {
            memcpy(pixels, e->host_ptr, e->size);
        }
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

static void gl_tex_delete_backings(GLsizei n, const GLuint *textures) {
    if (n <= 0 || textures == NULL) {
        return;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    for (GLsizei i = 0; i < n; ++i) {
        GLuint tid = textures[i];
        if (tid != 0) {
            GclGlTexBacking *e = gl_tex_find_locked(tid);
            if (e != NULL) {
                gl_tex_free_entry_locked(e);
            }
            GclGlTexMeta *m = gl_tex_meta_find_locked(tid);
            if (m != NULL) {
                memset(m, 0, sizeof(*m));
            }
            for (uint32_t u = 0; u < GCL_GL_MAX_TEX_UNITS; ++u) {
                for (int s = 0; s < GCL_GL_TEX_TARGET_SLOTS; ++s) {
                    if (g_gl_default_ctx_bindings.bound_tex[u][s] == tid) {
                        g_gl_default_ctx_bindings.bound_tex[u][s] = 0;
                    }
                }
            }
            for (int c = 0; c < GCL_GL_MAX_CTX_BINDINGS; ++c) {
                if (!g_gl_ctx_bindings[c].in_use) continue;
                for (uint32_t u = 0; u < GCL_GL_MAX_TEX_UNITS; ++u) {
                    for (int s = 0; s < GCL_GL_TEX_TARGET_SLOTS; ++s) {
                        if (g_gl_ctx_bindings[c].bound_tex[u][s] == tid) {
                            g_gl_ctx_bindings[c].bound_tex[u][s] = 0;
                        }
                    }
                }
            }
        }
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

/* ---- Compute Shader Source & CUDA Module Backing ---- */

static GclGlShaderSrc *gl_shader_src_find_locked(GLuint shader_id) {
    for (int i = 0; i < GCL_GL_MAX_SHADERS; ++i) {
        if (g_gl_shaders[i].active && g_gl_shaders[i].shader_id == shader_id) {
            return &g_gl_shaders[i];
        }
    }
    return NULL;
}

static GclGlComputeProg *gl_compute_prog_find_locked(GLuint prog_id) {
    for (int i = 0; i < GCL_GL_MAX_PROGRAMS; ++i) {
        if (g_gl_progs[i].active && g_gl_progs[i].prog_id == prog_id) {
            return &g_gl_progs[i];
        }
    }
    return NULL;
}

static void gl_shader_track_create(GLuint shader_id, GLenum shader_type) {
    if (shader_id == 0) {
        return;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlShaderSrc *slot = gl_shader_src_find_locked(shader_id);
    if (!slot) {
        for (int i = 0; i < GCL_GL_MAX_SHADERS; ++i) {
            if (!g_gl_shaders[i].active) {
                slot = &g_gl_shaders[i];
                break;
            }
        }
    }
    if (slot) {
        if (slot->src) {
            HeapFree(GetProcessHeap(), 0, slot->src);
        }
        memset(slot, 0, sizeof(*slot));
        slot->active = 1;
        slot->shader_id = shader_id;
        slot->shader_type = shader_type;
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

static void gl_shader_track_source(
    GLuint shader_id, GLsizei count,
    const GLchar *const *strings, const GLint *lengths
) {
    if (shader_id == 0 || count <= 0 || strings == NULL) {
        return;
    }
    size_t total = 0;
    for (GLsizei i = 0; i < count; ++i) {
        if (strings[i] != NULL) {
            if (lengths != NULL && lengths[i] >= 0) {
                total += (size_t)lengths[i];
            } else {
                total += strlen(strings[i]);
            }
        }
    }
    char *buf = (char *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, total + 1);
    if (!buf) {
        return;
    }
    size_t pos = 0;
    for (GLsizei i = 0; i < count; ++i) {
        if (strings[i] != NULL) {
            size_t len = (lengths != NULL && lengths[i] >= 0)
                ? (size_t)lengths[i]
                : strlen(strings[i]);
            if (len > 0) {
                memcpy(buf + pos, strings[i], len);
                pos += len;
            }
        }
    }
    buf[pos] = '\0';

    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlShaderSrc *slot = gl_shader_src_find_locked(shader_id);
    if (slot) {
        if (slot->src) {
            HeapFree(GetProcessHeap(), 0, slot->src);
        }
        slot->src = buf;
        slot->len = pos;
    } else {
        HeapFree(GetProcessHeap(), 0, buf);
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

static void gl_shader_track_delete(GLuint shader_id) {
    if (shader_id == 0) {
        return;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlShaderSrc *slot = gl_shader_src_find_locked(shader_id);
    if (slot) {
        if (slot->src) {
            HeapFree(GetProcessHeap(), 0, slot->src);
        }
        memset(slot, 0, sizeof(*slot));
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

static void gl_prog_track_attach(GLuint prog_id, GLuint shader_id) {
    if (prog_id == 0 || shader_id == 0) {
        return;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlShaderSrc *sh = gl_shader_src_find_locked(shader_id);
    if (sh && sh->shader_type == GCL_GL_COMPUTE_SHADER_ENUM) {
        GclGlComputeProg *p = gl_compute_prog_find_locked(prog_id);
        if (!p) {
            for (int i = 0; i < GCL_GL_MAX_PROGRAMS; ++i) {
                if (!g_gl_progs[i].active) {
                    p = &g_gl_progs[i];
                    memset(p, 0, sizeof(*p));
                    p->active = 1;
                    p->prog_id = prog_id;
                    break;
                }
            }
        }
        if (p) {
            p->compute_shader_id = shader_id;
        }
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

static void gl_prog_compile_compute_ptx(GLuint prog_id) {
    if (prog_id == 0) {
        return;
    }
    ensure_gl_cuda_probed();
    if (!g_gl_cuda.active || !g_gl_cuda.f_module_load_data || !g_gl_cuda.f_module_get_func) {
        return;
    }

    char *src_copy = NULL;
    size_t src_len = 0;

    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlComputeProg *p = gl_compute_prog_find_locked(prog_id);
    if (p && p->compute_shader_id != 0) {
        GclGlShaderSrc *sh = gl_shader_src_find_locked(p->compute_shader_id);
        if (sh && sh->src && sh->len > 0) {
            src_copy = (char *)HeapAlloc(GetProcessHeap(), 0, sh->len + 1);
            if (src_copy) {
                memcpy(src_copy, sh->src, sh->len + 1);
                src_len = sh->len;
            }
        }
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);

    if (!src_copy) {
        return;
    }

    uint8_t *ptx_buf = (uint8_t *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, 32768);
    if (!ptx_buf) {
        HeapFree(GetProcessHeap(), 0, src_copy);
        return;
    }

    size_t ptx_len = 0;
    GclGlComputeMetadata meta;
    memset(&meta, 0, sizeof(meta));
    int ok = gcl_gl_translate_compute_to_ptx(
        (const uint8_t *)src_copy, src_len,
        ptx_buf, 32768, &ptx_len, &meta
    );
    HeapFree(GetProcessHeap(), 0, src_copy);

    if (ok && ptx_len > 0 && ensure_gl_cuda_ctx()) {
        CUmodule mod = NULL;
        CUfunction fn = NULL;
        if (g_gl_cuda.f_module_load_data(&mod, ptx_buf) == 0 && mod != NULL) {
            if (g_gl_cuda.f_module_get_func(&fn, mod, "gcl_gl_compute_main") == 0 && fn != NULL) {
                AcquireSRWLockExclusive(&g_gl_buf_lock);
                GclGlComputeProg *p2 = gl_compute_prog_find_locked(prog_id);
                if (p2) {
                    if (p2->has_cuda_kernel && p2->module && g_gl_cuda.f_module_unload) {
                        g_gl_cuda.f_module_unload(p2->module);
                    }
                    p2->module = mod;
                    p2->func = fn;
                    p2->meta = meta;
                    p2->has_cuda_kernel = 1;
                } else if (g_gl_cuda.f_module_unload) {
                    g_gl_cuda.f_module_unload(mod);
                }
                ReleaseSRWLockExclusive(&g_gl_buf_lock);
            } else if (g_gl_cuda.f_module_unload) {
                g_gl_cuda.f_module_unload(mod);
            }
        }
    }

    HeapFree(GetProcessHeap(), 0, ptx_buf);
}

static void gl_prog_track_delete(GLuint prog_id) {
    if (prog_id == 0) {
        return;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlComputeProg *p = gl_compute_prog_find_locked(prog_id);
    if (p) {
        if (p->has_cuda_kernel && p->module && g_gl_cuda.active &&
            g_gl_cuda.f_module_unload && ensure_gl_cuda_ctx()) {
            g_gl_cuda.f_module_unload(p->module);
        }
        memset(p, 0, sizeof(*p));
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

static void gl_compute_launch_cuda(GLuint prog_id, GLuint gx, GLuint gy, GLuint gz) {
    if (prog_id == 0 || gx == 0 || gy == 0 || gz == 0) {
        return;
    }
    if (!g_gl_cuda.active || !g_gl_cuda.f_launch_kernel || !ensure_gl_cuda_ctx()) {
        return;
    }

    CUfunction fn = NULL;
    GclGlComputeMetadata meta;
    memset(&meta, 0, sizeof(meta));
    CUdeviceptr dptrs[16];
    void *params[16];
    int ready = 0;

    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlComputeProg *p = gl_compute_prog_find_locked(prog_id);
    if (p && p->has_cuda_kernel && p->func && p->meta.binding_count <= 16) {
        fn = p->func;
        meta = p->meta;
        ready = 1;
        for (uint32_t i = 0; i < meta.binding_count; ++i) {
            GLuint buf_id = gcl_gl_get_ssbo_binding(meta.bindings[i]);
            GclGlBufBacking *b = gl_buf_find_locked(buf_id);
            if (!b || !b->is_vram || b->dptr == 0) {
                ready = 0;
                break;
            }
            dptrs[i] = b->dptr;
            params[i] = &dptrs[i];
        }
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);

    if (ready && fn != NULL) {
        g_gl_cuda.f_launch_kernel(
            fn,
            gx, gy, gz,
            meta.local_size_x ? meta.local_size_x : 1,
            meta.local_size_y ? meta.local_size_y : 1,
            meta.local_size_z ? meta.local_size_z : 1,
            0, NULL, params, NULL
        );
    }
}

static void gl_buf_delete_backings(GLsizei n, const GLuint *buffers) {
    if (n <= 0 || buffers == NULL) {
        return;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    for (GLsizei i = 0; i < n; ++i) {
        if (buffers[i] != 0) {
            GclGlBufBacking *e = gl_buf_find_locked(buffers[i]);
            if (e != NULL) {
                gl_buf_free_entry_locked(e);
            }
        }
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

BOOL WINAPI gclGlGetCudaBackingStats(GclGlCudaBackingStats *out_stats) {
    if (out_stats == NULL) {
        return FALSE;
    }
    ensure_gl_cuda_probed();
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    memset(out_stats, 0, sizeof(*out_stats));
    out_stats->cuda_active = (uint32_t)g_gl_cuda.active;
    out_stats->vram_alloc_count = g_gl_cuda.vram_alloc_count;
    out_stats->host_alloc_count = g_gl_cuda.host_alloc_count;
    out_stats->htod_count = g_gl_cuda.htod_count;
    out_stats->dtoh_count = g_gl_cuda.dtoh_count;
    out_stats->total_vram_bytes = g_gl_cuda.total_vram_bytes;
    for (int i = 0; i < GCL_GL_MAX_BACKINGS; ++i) {
        if (g_gl_bufs[i].active) {
            if (g_gl_bufs[i].is_vram) {
                out_stats->active_vram_buffers++;
            } else {
                out_stats->active_host_buffers++;
            }
        }
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
    return TRUE;
}

/* ---- WGL Extension Entrypoints ---- */

HGLRC WINAPI wglCreateContextAttribsARB(HDC hDC, HGLRC hShareContext, const int *attribList) {
    ensure_gl_cuda_probed();
    uint64_t h = gcl_gl_create_context_attribs((uint64_t)(uintptr_t)hDC, (uint64_t)(uintptr_t)hShareContext, attribList);
    return (HGLRC)(uintptr_t)h;
}

static const char g_wgl_extensions_string[] =
    "WGL_ARB_create_context "
    "WGL_ARB_create_context_profile "
    "WGL_ARB_extensions_string "
    "WGL_ARB_pixel_format "
    "WGL_ARB_pixel_format_float "
    "WGL_ARB_multisample "
    "WGL_ARB_pbuffer "
    "WGL_EXT_extensions_string "
    "WGL_EXT_swap_control "
    "WGL_EXT_swap_control_tear";

static volatile LONG g_wgl_swap_interval = 1;

typedef void *HPBUFFERARB;

typedef struct GclWglPbuffer {
    HDC hdc;
    int pixel_format;
    int width;
    int height;
} GclWglPbuffer;

static int gcl_wgl_default_pixel_format_attrib(int attr) {
    switch (attr) {
        case 0x2000: return 2;      /* WGL_NUMBER_PIXEL_FORMATS_ARB */
        case 0x2001: return 1;      /* WGL_DRAW_TO_WINDOW_ARB */
        case 0x2003: return 0x2027; /* WGL_ACCELERATION_ARB -> WGL_FULL_ACCELERATION_ARB */
        case 0x2007: return 0x2028; /* WGL_SWAP_METHOD_ARB -> WGL_SWAP_EXCHANGE_ARB */
        case 0x2008: return 0;      /* WGL_NUMBER_OVERLAYS_ARB */
        case 0x2009: return 0;      /* WGL_NUMBER_UNDERLAYS_ARB */
        case 0x2010: return 1;      /* WGL_SUPPORT_OPENGL_ARB */
        case 0x2011: return 1;      /* WGL_DOUBLE_BUFFER_ARB */
        case 0x2012: return 0;      /* WGL_STEREO_ARB */
        case 0x2013: return 0x202B; /* WGL_PIXEL_TYPE_ARB -> WGL_TYPE_RGBA_ARB */
        case 0x2014: return 32;     /* WGL_COLOR_BITS_ARB */
        case 0x2015: return 8;      /* WGL_RED_BITS_ARB */
        case 0x2016: return 0;      /* WGL_RED_SHIFT_ARB */
        case 0x2017: return 8;      /* WGL_GREEN_BITS_ARB */
        case 0x2018: return 8;      /* WGL_GREEN_SHIFT_ARB */
        case 0x2019: return 8;      /* WGL_BLUE_BITS_ARB */
        case 0x201A: return 16;     /* WGL_BLUE_SHIFT_ARB */
        case 0x201B: return 8;      /* WGL_ALPHA_BITS_ARB */
        case 0x201C: return 24;     /* WGL_ALPHA_SHIFT_ARB */
        case 0x2022: return 24;     /* WGL_DEPTH_BITS_ARB */
        case 0x2023: return 8;      /* WGL_STENCIL_BITS_ARB */
        case 0x202D: return 1;      /* WGL_DRAW_TO_PBUFFER_ARB */
        case 0x2041: return 0;      /* WGL_SAMPLE_BUFFERS_ARB */
        case 0x2042: return 0;      /* WGL_SAMPLES_ARB */
        default:     return 0;
    }
}

BOOL WINAPI wglChoosePixelFormatARB(
    HDC hdc,
    const int *piAttribIList,
    const FLOAT *pfAttribFList,
    UINT nMaxFormats,
    int *piFormats,
    UINT *nNumFormats
) {
    (void)hdc;
    (void)pfAttribFList;
    if (piAttribIList != NULL && piFormats != NULL && nMaxFormats > 0) {
        UINT matched = 0;
        if (gcl_gl_choose_pixel_format_arb(piAttribIList, nMaxFormats, piFormats, &matched) && matched > 0) {
            if (nNumFormats != NULL) {
                *nNumFormats = matched;
            }
            return TRUE;
        }
    }
    if (piFormats != NULL && nMaxFormats > 0) {
        piFormats[0] = 1;
    }
    if (nNumFormats != NULL) {
        *nNumFormats = 1;
    }
    return TRUE;
}

BOOL WINAPI wglGetPixelFormatAttribivARB(
    HDC hdc,
    int iPixelFormat,
    int iLayerPlane,
    UINT nAttributes,
    const int *piAttributes,
    int *piValues
) {
    (void)hdc;
    (void)iLayerPlane;
    if (nAttributes == 0) {
        return TRUE;
    }
    if (piAttributes == NULL || piValues == NULL) {
        return FALSE;
    }
    for (UINT i = 0; i < nAttributes; ++i) {
        int val = 0;
        if (gcl_gl_get_pixel_format_attrib_iv(iPixelFormat, 1, &piAttributes[i], &val)) {
            piValues[i] = val;
        } else {
            piValues[i] = gcl_wgl_default_pixel_format_attrib(piAttributes[i]);
        }
    }
    return TRUE;
}

BOOL WINAPI wglGetPixelFormatAttribfvARB(
    HDC hdc,
    int iPixelFormat,
    int iLayerPlane,
    UINT nAttributes,
    const int *piAttributes,
    FLOAT *pfValues
) {
    if (nAttributes == 0) {
        return TRUE;
    }
    if (piAttributes == NULL || pfValues == NULL) {
        return FALSE;
    }
    for (UINT i = 0; i < nAttributes; ++i) {
        int val = 0;
        if (!wglGetPixelFormatAttribivARB(hdc, iPixelFormat, iLayerPlane, 1, &piAttributes[i], &val)) {
            return FALSE;
        }
        pfValues[i] = (FLOAT)val;
    }
    return TRUE;
}

const char *WINAPI wglGetExtensionsStringARB(HDC hdc) {
    (void)hdc;
    return g_wgl_extensions_string;
}

const char *WINAPI wglGetExtensionsStringEXT(void) {
    return g_wgl_extensions_string;
}

BOOL WINAPI wglSwapIntervalEXT(int interval) {
    InterlockedExchange(&g_wgl_swap_interval, (LONG)interval);
    (void)gcl_gl_swap_interval_ext(interval);
    return TRUE;
}

int WINAPI wglGetSwapIntervalEXT(void) {
    return (int)InterlockedCompareExchange(&g_wgl_swap_interval, 0, 0);
}

HPBUFFERARB WINAPI wglCreatePbufferARB(
    HDC hDC,
    int iPixelFormat,
    int iWidth,
    int iHeight,
    const int *piAttribList
) {
    (void)piAttribList;
    GclWglPbuffer *pb = (GclWglPbuffer *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof(GclWglPbuffer));
    if (pb == NULL) {
        return NULL;
    }
    pb->hdc = hDC != NULL ? hDC : (HDC)pb;
    pb->pixel_format = iPixelFormat > 0 ? iPixelFormat : 1;
    pb->width = iWidth > 0 ? iWidth : 1;
    pb->height = iHeight > 0 ? iHeight : 1;
    return (HPBUFFERARB)pb;
}

HDC WINAPI wglGetPbufferDCARB(HPBUFFERARB hPbuffer) {
    GclWglPbuffer *pb = (GclWglPbuffer *)hPbuffer;
    if (pb == NULL) {
        return NULL;
    }
    return pb->hdc != NULL ? pb->hdc : (HDC)pb;
}

int WINAPI wglReleasePbufferDCARB(HPBUFFERARB hPbuffer, HDC hDC) {
    (void)hPbuffer;
    (void)hDC;
    return 1;
}

BOOL WINAPI wglDestroyPbufferARB(HPBUFFERARB hPbuffer) {
    if (hPbuffer == NULL) {
        return FALSE;
    }
    HeapFree(GetProcessHeap(), 0, hPbuffer);
    return TRUE;
}

BOOL WINAPI wglQueryPbufferARB(HPBUFFERARB hPbuffer, int iAttribute, int *piValue) {
    GclWglPbuffer *pb = (GclWglPbuffer *)hPbuffer;
    if (pb == NULL || piValue == NULL) {
        return FALSE;
    }
    switch (iAttribute) {
        case 0x2034: /* WGL_PBUFFER_WIDTH_ARB */
            *piValue = pb->width;
            break;
        case 0x2035: /* WGL_PBUFFER_HEIGHT_ARB */
            *piValue = pb->height;
            break;
        case 0x2036: /* WGL_PBUFFER_LOST_ARB */
            *piValue = 0;
            break;
        default:
            *piValue = 0;
            break;
    }
    return TRUE;
}

/* ---- OpenGL 4.5 Core + Compatibility Entrypoints ---- */

const uint8_t *APIENTRY glGetString(GLenum name) {
    return gcl_gl_get_string(name);
}

const uint8_t *APIENTRY glGetStringi(GLenum name, GLuint index) {
    return gcl_gl_get_stringi(name, index);
}

void APIENTRY glGetIntegerv(GLenum pname, GLint *data) {
    if (data == NULL) {
        return;
    }
    int bslot = gl_tex_binding_pname_to_slot(pname);
    if (bslot >= 0) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        GclGlCtxBindings *ctx = gl_ctx_bindings_current_locked();
        *data = (GLint)ctx->bound_tex[ctx->active_unit][bslot];
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
        return;
    }
    if (pname == 0x8CA7u) { /* GL_RENDERBUFFER_BINDING */
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        GclGlCtxBindings *ctx = gl_ctx_bindings_current_locked();
        *data = (GLint)ctx->bound_rbo;
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
        return;
    }
    if (pname == 0x84E0u) { /* GL_ACTIVE_TEXTURE */
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        GclGlCtxBindings *ctx = gl_ctx_bindings_current_locked();
        *data = (GLint)(0x84C0u + ctx->active_unit);
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
        return;
    }
    gcl_gl_get_integerv(pname, data);
}

GLenum APIENTRY glGetError(void) {
    return gcl_gl_get_error();
}

void APIENTRY glGenVertexArrays(GLsizei n, GLuint *arrays) {
    gcl_gl_gen_vertex_arrays(n, arrays);
}

void APIENTRY glBindVertexArray(GLuint array) {
    gcl_gl_bind_vertex_array(array);
}

void APIENTRY glDeleteVertexArrays(GLsizei n, const GLuint *arrays) {
    gcl_gl_delete_vertex_arrays(n, arrays);
}

GLboolean APIENTRY glIsVertexArray(GLuint array) {
    return gcl_gl_is_vertex_array(array);
}

void APIENTRY glGenBuffers(GLsizei n, GLuint *buffers) {
    gcl_gl_gen_buffers(n, buffers);
}

void APIENTRY glCreateBuffers(GLsizei n, GLuint *buffers) {
    gcl_gl_create_buffers(n, buffers);
}

void APIENTRY glBindBuffer(GLenum target, GLuint buffer) {
    gcl_gl_bind_buffer(target, buffer);
}

void APIENTRY glBindBufferBase(GLenum target, GLuint index, GLuint buffer) {
    gcl_gl_bind_buffer_base(target, index, buffer);
}

void APIENTRY glBufferData(GLenum target, GLsizeiptr size, const void *data, GLenum usage) {
    GLuint bid = gcl_gl_buffer_data(target, (ptrdiff_t)size, usage);
    if (bid != 0 && size >= 0) {
        gl_buf_alloc_backing(bid, (size_t)size, data);
    }
}

void APIENTRY glBufferSubData(GLenum target, GLintptr offset, GLsizeiptr size, const void *data) {
    GLuint bid = gcl_gl_buffer_sub_data(target, (ptrdiff_t)offset, (ptrdiff_t)size);
    if (bid != 0 && offset >= 0 && size > 0 && data != NULL) {
        gl_buf_write_subdata(bid, (size_t)offset, (size_t)size, data);
    }
}

void APIENTRY glGetBufferSubData(GLenum target, GLintptr offset, GLsizeiptr size, void *data) {
    GLuint bid = gcl_gl_get_buffer_sub_data(target, (ptrdiff_t)offset, (ptrdiff_t)size);
    if (bid != 0 && offset >= 0 && size > 0 && data != NULL) {
        gl_buf_read_subdata(bid, (size_t)offset, (size_t)size, data);
    }
}

void APIENTRY glBufferStorage(GLenum target, GLsizeiptr size, const void *data, GLbitfield flags) {
    GLuint bid = gcl_gl_buffer_storage(target, (ptrdiff_t)size, flags);
    if (bid != 0 && size > 0) {
        gl_buf_alloc_backing(bid, (size_t)size, data);
    }
}

void APIENTRY glNamedBufferStorage(GLuint buffer, GLsizeiptr size, const void *data, GLbitfield flags) {
    GLuint bid = gcl_gl_named_buffer_storage(buffer, (ptrdiff_t)size, flags);
    if (bid != 0 && size > 0) {
        gl_buf_alloc_backing(bid, (size_t)size, data);
    }
}

void APIENTRY glDeleteBuffers(GLsizei n, const GLuint *buffers) {
    gl_buf_delete_backings(n, buffers);
    gcl_gl_delete_buffers(n, buffers);
}

GLboolean APIENTRY glIsBuffer(GLuint buffer) {
    return gcl_gl_is_buffer(buffer);
}

void APIENTRY glGenTextures(GLsizei n, GLuint *textures) {
    gcl_gl_gen_textures(n, textures);
    if (n > 0 && textures != NULL) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        for (GLsizei i = 0; i < n; ++i) {
            if (textures[i] != 0) {
                (void)gl_tex_meta_get_or_create_locked(textures[i]);
            }
        }
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
    }
}

void APIENTRY glCreateTextures(GLenum target, GLsizei n, GLuint *textures) {
    if (target == 0x0DE1u || target == 0x9100u || target == 0x806Fu) {
        gcl_gl_create_textures(target, n, textures);
    } else {
        gcl_gl_gen_textures(n, textures);
    }
    if (n > 0 && textures != NULL) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        for (GLsizei i = 0; i < n; ++i) {
            if (textures[i] != 0) {
                GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(textures[i]);
                if (m != NULL) {
                    m->target = target;
                    m->ever_bound = 1;
                }
            }
        }
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
    }
}

void APIENTRY glActiveTexture(GLenum texture) {
    if (texture >= 0x84C0u && texture < (0x84C0u + GCL_GL_MAX_TEX_UNITS)) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        GclGlCtxBindings *ctx = gl_ctx_bindings_current_locked();
        ctx->active_unit = (uint32_t)(texture - 0x84C0u);
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
    }
}

void APIENTRY glBindTexture(GLenum target, GLuint texture) {
    int slot = gl_tex_target_to_slot(target, 0);
    if (slot >= 0) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        GclGlCtxBindings *ctx = gl_ctx_bindings_current_locked();
        ctx->bound_tex[ctx->active_unit][slot] = texture;
        if (texture != 0) {
            GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(texture);
            if (m != NULL) {
                if (m->target == 0) {
                    m->target = target;
                }
                m->ever_bound = 1;
            }
        }
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
    }
    if (target == 0x0DE1u || target == 0x9100u || target == 0x806Fu) {
        gcl_gl_bind_texture(target, texture);
    }
}

void APIENTRY glBindTextureUnit(GLuint unit, GLuint texture) {
    if (unit >= GCL_GL_MAX_TEX_UNITS) {
        return;
    }
    GLenum sync_target = 0;
    int do_sync = 0;
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlCtxBindings *ctx = gl_ctx_bindings_current_locked();
    if (texture == 0) {
        for (int s = 0; s < GCL_GL_TEX_TARGET_SLOTS; ++s) {
            ctx->bound_tex[unit][s] = 0;
        }
    } else {
        GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(texture);
        GLenum tgt = (m != NULL && m->target != 0) ? m->target : 0x0DE1u;
        int slot = gl_tex_target_to_slot(tgt, 0);
        if (slot >= 0) {
            ctx->bound_tex[unit][slot] = texture;
        }
        if (m != NULL) {
            m->ever_bound = 1;
        }
        if (unit == ctx->active_unit && (tgt == 0x0DE1u || tgt == 0x9100u || tgt == 0x806Fu)) {
            sync_target = tgt;
            do_sync = 1;
        }
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
    if (do_sync) {
        gcl_gl_bind_texture(sync_target, texture);
    }
}

void APIENTRY glBindTextures(GLuint first, GLsizei count, const GLuint *textures) {
    if (count <= 0) {
        return;
    }
    for (GLsizei i = 0; i < count; ++i) {
        GLuint unit = first + (GLuint)i;
        if (unit >= GCL_GL_MAX_TEX_UNITS) {
            break;
        }
        glBindTextureUnit(unit, textures != NULL ? textures[i] : 0u);
    }
}

void APIENTRY glTexImage2D(
    GLenum target, GLint level, GLint internalformat,
    GLsizei width, GLsizei height, GLint border,
    GLenum format, GLenum type, const void *pixels
) {
    int pslot = gl_proxy_tex_target_to_slot(target);
    if (pslot >= 0) {
        if (level >= 0 && width >= 0 && height >= 0 && border == 0) {
            AcquireSRWLockExclusive(&g_gl_buf_lock);
            g_gl_proxy_tex_meta[pslot].active = 1;
            gl_record_tex_meta_locked(
                &g_gl_proxy_tex_meta[pslot], target, level,
                (GLenum)internalformat, width, height, 1, 0, 1, 0, 1
            );
            ReleaseSRWLockExclusive(&g_gl_buf_lock);
        }
        return;
    }

    GLenum norm_ifmt = gl_normalize_internal_format((GLenum)internalformat);
    int rust_ok = 1;
    if (target == 0x0DE1u) {
        rust_ok = gcl_gl_tex_image_2d(
            target, level,
            gl_rust_compat_internal_format(norm_ifmt),
            width, height, border,
            gl_rust_compat_pixel_format(format),
            gl_rust_compat_pixel_type(type)
        );
    } else if (level < 0 || width < 0 || height < 0 || border != 0) {
        rust_ok = 0;
    }

    if (!rust_ok) {
        return;
    }

    GLuint tid = 0;
    GLenum canon_target = (target >= 0x8515u && target <= 0x851Au) ? 0x8513u : target;
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    tid = gl_get_bound_tex_for_target_locked(target, 1);
    if (tid == 0 && target == 0x0DE1u) {
        tid = gcl_gl_get_bound_texture_2d();
    }
    if (tid != 0) {
        GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(tid);
        gl_record_tex_meta_locked(
            m, canon_target, level, norm_ifmt,
            width, height, 1, 0, 1, 0, 1
        );
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);

    if (tid != 0 && level == 0 && width > 0 && height > 0 &&
        (target == 0x0DE1u || target == 0x84F5u)) {
        gl_tex_alloc_backing(tid, width, height, format, type, pixels);
    }
}

void APIENTRY glTexSubImage2D(
    GLenum target, GLint level,
    GLint xoffset, GLint yoffset, GLsizei width, GLsizei height,
    GLenum format, GLenum type, const void *pixels
) {
    if (target == 0x0DE1u) {
        if (gcl_gl_tex_sub_image_2d(
                target, level, xoffset, yoffset, width, height,
                gl_rust_compat_pixel_format(format),
                gl_rust_compat_pixel_type(type))) {
            if (level == 0 && width > 0 && height > 0 && pixels != NULL) {
                GLuint tid = gcl_gl_get_bound_texture_2d();
                gl_tex_write_subimage(tid, xoffset, yoffset, width, height, pixels);
            }
        }
        return;
    }
    if (level == 0 && width > 0 && height > 0 && pixels != NULL) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        GLuint tid = gl_get_bound_tex_for_target_locked(target, 1);
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
        if (tid != 0) {
            gl_tex_write_subimage(tid, xoffset, yoffset, width, height, pixels);
        }
    }
}

void APIENTRY glGetTexImage(
    GLenum target, GLint level,
    GLenum format, GLenum type, void *pixels
) {
    if (target == 0x0DE1u) {
        GLuint tid = gcl_gl_get_tex_image(
            target, level,
            gl_rust_compat_pixel_format(format),
            gl_rust_compat_pixel_type(type)
        );
        if (tid != 0 && level == 0 && pixels != NULL) {
            gl_tex_read_image(tid, pixels);
        }
        return;
    }
    if (level == 0 && pixels != NULL) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        GLuint tid = gl_get_bound_tex_for_target_locked(target, 1);
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
        if (tid != 0) {
            gl_tex_read_image(tid, pixels);
        }
    }
}

void APIENTRY glTexStorage2D(
    GLenum target, GLsizei levels, GLenum internalformat,
    GLsizei width, GLsizei height
) {
    int pslot = gl_proxy_tex_target_to_slot(target);
    if (pslot >= 0) {
        if (levels > 0 && width > 0 && height > 0) {
            AcquireSRWLockExclusive(&g_gl_buf_lock);
            g_gl_proxy_tex_meta[pslot].active = 1;
            gl_record_tex_meta_locked(
                &g_gl_proxy_tex_meta[pslot], target, 0,
                internalformat, width, height, 1, levels, 1, 1, 1
            );
            ReleaseSRWLockExclusive(&g_gl_buf_lock);
        }
        return;
    }

    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    if (target == 0x0DE1u) {
        gcl_gl_tex_storage_2d(target, levels, gl_rust_compat_internal_format(norm_ifmt), width, height, 1);
    }
    if (levels <= 0 || width <= 0 || height <= 0) {
        return;
    }

    GLuint tid = 0;
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    tid = gl_get_bound_tex_for_target_locked(target, 0);
    if (tid == 0 && target == 0x0DE1u) {
        tid = gcl_gl_get_bound_texture_2d();
    }
    if (tid != 0) {
        GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(tid);
        gl_record_tex_meta_locked(
            m, target, 0, norm_ifmt,
            width, height, 1, levels, 1, 1, 1
        );
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);

    if (tid != 0 && (target == 0x0DE1u || target == 0x84F5u)) {
        gl_tex_alloc_backing_bpp(tid, width, height, gl_internal_format_bpp(norm_ifmt), NULL);
    }
}

void APIENTRY glTexStorage2DMultisample(
    GLenum target, GLsizei samples, GLenum internalformat,
    GLsizei width, GLsizei height, GLboolean fixedsamplelocations
) {
    int pslot = gl_proxy_tex_target_to_slot(target);
    if (pslot >= 0) {
        if (samples > 0 && width > 0 && height > 0) {
            AcquireSRWLockExclusive(&g_gl_buf_lock);
            g_gl_proxy_tex_meta[pslot].active = 1;
            gl_record_tex_meta_locked(
                &g_gl_proxy_tex_meta[pslot], target, 0,
                internalformat, width, height, 1, 1, samples, 1,
                fixedsamplelocations ? 1 : 0
            );
            ReleaseSRWLockExclusive(&g_gl_buf_lock);
        }
        return;
    }

    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    if (target == 0x9100u) {
        GLsizei clamped_s = samples > 0 ? (samples <= 8 ? samples : 8) : 1;
        gcl_gl_tex_storage_2d(target, 1, gl_rust_compat_internal_format(norm_ifmt), width, height, clamped_s);
    }
    if (samples <= 0 || width <= 0 || height <= 0) {
        return;
    }

    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GLuint tid = gl_get_bound_tex_for_target_locked(target, 0);
    if (tid != 0) {
        GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(tid);
        gl_record_tex_meta_locked(
            m, target, 0, norm_ifmt,
            width, height, 1, 1, samples, 1,
            fixedsamplelocations ? 1 : 0
        );
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glTexImage2DMultisample(
    GLenum target, GLsizei samples, GLenum internalformat,
    GLsizei width, GLsizei height, GLboolean fixedsamplelocations
) {
    int pslot = gl_proxy_tex_target_to_slot(target);
    if (pslot >= 0) {
        if (samples > 0 && width >= 0 && height >= 0) {
            AcquireSRWLockExclusive(&g_gl_buf_lock);
            g_gl_proxy_tex_meta[pslot].active = 1;
            gl_record_tex_meta_locked(
                &g_gl_proxy_tex_meta[pslot], target, 0,
                internalformat, width, height, 1, 1, samples, 0,
                fixedsamplelocations ? 1 : 0
            );
            ReleaseSRWLockExclusive(&g_gl_buf_lock);
        }
        return;
    }
    if (samples <= 0 || width < 0 || height < 0) {
        return;
    }
    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GLuint tid = gl_get_bound_tex_for_target_locked(target, 0);
    if (tid != 0) {
        GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(tid);
        gl_record_tex_meta_locked(
            m, target, 0, norm_ifmt,
            width, height, 1, 1, samples, 0,
            fixedsamplelocations ? 1 : 0
        );
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glTexImage3D(
    GLenum target, GLint level, GLint internalformat,
    GLsizei width, GLsizei height, GLsizei depth, GLint border,
    GLenum format, GLenum type, const void *pixels
) {
    (void)format;
    (void)type;
    (void)pixels;
    int pslot = gl_proxy_tex_target_to_slot(target);
    if (pslot >= 0) {
        if (level >= 0 && width >= 0 && height >= 0 && depth >= 0 && border == 0) {
            AcquireSRWLockExclusive(&g_gl_buf_lock);
            g_gl_proxy_tex_meta[pslot].active = 1;
            gl_record_tex_meta_locked(
                &g_gl_proxy_tex_meta[pslot], target, level,
                (GLenum)internalformat, width, height, depth, 0, 1, 0, 1
            );
            ReleaseSRWLockExclusive(&g_gl_buf_lock);
        }
        return;
    }
    if (level < 0 || width < 0 || height < 0 || depth < 0 || border != 0) {
        return;
    }
    GLenum norm_ifmt = gl_normalize_internal_format((GLenum)internalformat);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GLuint tid = gl_get_bound_tex_for_target_locked(target, 0);
    if (tid != 0) {
        GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(tid);
        gl_record_tex_meta_locked(
            m, target, level, norm_ifmt,
            width, height, depth, 0, 1, 0, 1
        );
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glTexImage3DMultisample(
    GLenum target, GLsizei samples, GLenum internalformat,
    GLsizei width, GLsizei height, GLsizei depth, GLboolean fixedsamplelocations
) {
    int pslot = gl_proxy_tex_target_to_slot(target);
    if (pslot >= 0) {
        if (samples > 0 && width >= 0 && height >= 0 && depth >= 0) {
            AcquireSRWLockExclusive(&g_gl_buf_lock);
            g_gl_proxy_tex_meta[pslot].active = 1;
            gl_record_tex_meta_locked(
                &g_gl_proxy_tex_meta[pslot], target, 0,
                internalformat, width, height, depth, 1, samples, 0,
                fixedsamplelocations ? 1 : 0
            );
            ReleaseSRWLockExclusive(&g_gl_buf_lock);
        }
        return;
    }
    if (samples <= 0 || width < 0 || height < 0 || depth < 0) {
        return;
    }
    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GLuint tid = gl_get_bound_tex_for_target_locked(target, 0);
    if (tid != 0) {
        GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(tid);
        gl_record_tex_meta_locked(
            m, target, 0, norm_ifmt,
            width, height, depth, 1, samples, 0,
            fixedsamplelocations ? 1 : 0
        );
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glTexStorage1D(GLenum target, GLsizei levels, GLenum internalformat, GLsizei width) {
    int pslot = gl_proxy_tex_target_to_slot(target);
    if (pslot >= 0) {
        if (levels > 0 && width > 0) {
            AcquireSRWLockExclusive(&g_gl_buf_lock);
            g_gl_proxy_tex_meta[pslot].active = 1;
            gl_record_tex_meta_locked(
                &g_gl_proxy_tex_meta[pslot], target, 0,
                internalformat, width, 1, 1, levels, 1, 1, 1
            );
            ReleaseSRWLockExclusive(&g_gl_buf_lock);
        }
        return;
    }
    if (levels <= 0 || width <= 0) {
        return;
    }
    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GLuint tid = gl_get_bound_tex_for_target_locked(target, 0);
    if (tid != 0) {
        GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(tid);
        gl_record_tex_meta_locked(m, target, 0, norm_ifmt, width, 1, 1, levels, 1, 1, 1);
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glTexStorage3D(
    GLenum target, GLsizei levels, GLenum internalformat,
    GLsizei width, GLsizei height, GLsizei depth
) {
    int pslot = gl_proxy_tex_target_to_slot(target);
    if (pslot >= 0) {
        if (levels > 0 && width > 0 && height > 0 && depth > 0) {
            AcquireSRWLockExclusive(&g_gl_buf_lock);
            g_gl_proxy_tex_meta[pslot].active = 1;
            gl_record_tex_meta_locked(
                &g_gl_proxy_tex_meta[pslot], target, 0,
                internalformat, width, height, depth, levels, 1, 1, 1
            );
            ReleaseSRWLockExclusive(&g_gl_buf_lock);
        }
        return;
    }
    if (levels <= 0 || width <= 0 || height <= 0 || depth <= 0) {
        return;
    }
    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GLuint tid = gl_get_bound_tex_for_target_locked(target, 0);
    if (tid != 0) {
        GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(tid);
        gl_record_tex_meta_locked(
            m, target, 0, norm_ifmt,
            width, height, depth, levels, 1, 1, 1
        );
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glTexStorage3DMultisample(
    GLenum target, GLsizei samples, GLenum internalformat,
    GLsizei width, GLsizei height, GLsizei depth, GLboolean fixedsamplelocations
) {
    int pslot = gl_proxy_tex_target_to_slot(target);
    if (pslot >= 0) {
        if (samples > 0 && width > 0 && height > 0 && depth > 0) {
            AcquireSRWLockExclusive(&g_gl_buf_lock);
            g_gl_proxy_tex_meta[pslot].active = 1;
            gl_record_tex_meta_locked(
                &g_gl_proxy_tex_meta[pslot], target, 0,
                internalformat, width, height, depth, 1, samples, 1,
                fixedsamplelocations ? 1 : 0
            );
            ReleaseSRWLockExclusive(&g_gl_buf_lock);
        }
        return;
    }
    if (samples <= 0 || width <= 0 || height <= 0 || depth <= 0) {
        return;
    }
    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GLuint tid = gl_get_bound_tex_for_target_locked(target, 0);
    if (tid != 0) {
        GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(tid);
        gl_record_tex_meta_locked(
            m, target, 0, norm_ifmt,
            width, height, depth, 1, samples, 1,
            fixedsamplelocations ? 1 : 0
        );
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glTextureStorage1D(GLuint texture, GLsizei levels, GLenum internalformat, GLsizei width) {
    if (texture == 0 || levels <= 0 || width <= 0) {
        return;
    }
    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(texture);
    gl_record_tex_meta_locked(
        m, (m && m->target) ? m->target : 0x0DE0u, 0,
        norm_ifmt, width, 1, 1, levels, 1, 1, 1
    );
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glTextureStorage2D(
    GLuint texture, GLsizei levels, GLenum internalformat,
    GLsizei width, GLsizei height
) {
    if (texture == 0 || levels <= 0 || width <= 0 || height <= 0) {
        return;
    }
    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(texture);
    gl_record_tex_meta_locked(
        m, (m && m->target) ? m->target : 0x0DE1u, 0,
        norm_ifmt, width, height, 1, levels, 1, 1, 1
    );
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
    gl_tex_alloc_backing_bpp(texture, width, height, gl_internal_format_bpp(norm_ifmt), NULL);
}

void APIENTRY glTextureStorage2DMultisample(
    GLuint texture, GLsizei samples, GLenum internalformat,
    GLsizei width, GLsizei height, GLboolean fixedsamplelocations
) {
    if (texture == 0 || samples <= 0 || width <= 0 || height <= 0) {
        return;
    }
    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(texture);
    gl_record_tex_meta_locked(
        m, (m && m->target) ? m->target : 0x9100u, 0,
        norm_ifmt, width, height, 1, 1, samples, 1,
        fixedsamplelocations ? 1 : 0
    );
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glTextureStorage3D(
    GLuint texture, GLsizei levels, GLenum internalformat,
    GLsizei width, GLsizei height, GLsizei depth
) {
    if (texture == 0 || levels <= 0 || width <= 0 || height <= 0 || depth <= 0) {
        return;
    }
    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(texture);
    gl_record_tex_meta_locked(
        m, (m && m->target) ? m->target : 0x806Fu, 0,
        norm_ifmt, width, height, depth, levels, 1, 1, 1
    );
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glTextureStorage3DMultisample(
    GLuint texture, GLsizei samples, GLenum internalformat,
    GLsizei width, GLsizei height, GLsizei depth, GLboolean fixedsamplelocations
) {
    if (texture == 0 || samples <= 0 || width <= 0 || height <= 0 || depth <= 0) {
        return;
    }
    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(texture);
    gl_record_tex_meta_locked(
        m, (m && m->target) ? m->target : 0x9102u, 0,
        norm_ifmt, width, height, depth, 1, samples, 1,
        fixedsamplelocations ? 1 : 0
    );
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

static void APIENTRY gcl_gl_res_compressed_tex_image_2d(
    GLenum target, GLint level, GLenum internalformat,
    GLsizei width, GLsizei height, GLint border,
    GLsizei imageSize, const void *data
) {
    (void)imageSize;
    (void)data;
    if (level < 0 || width < 0 || height < 0 || border != 0) {
        return;
    }
    int pslot = gl_proxy_tex_target_to_slot(target);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    if (pslot >= 0) {
        g_gl_proxy_tex_meta[pslot].active = 1;
        gl_record_tex_meta_locked(&g_gl_proxy_tex_meta[pslot], target, level, internalformat, width, height, 1, 0, 1, 0, 1);
    } else {
        GLuint tid = gl_get_bound_tex_for_target_locked(target, 1);
        if (tid != 0) {
            GLenum canon = (target >= 0x8515u && target <= 0x851Au) ? 0x8513u : target;
            gl_record_tex_meta_locked(gl_tex_meta_get_or_create_locked(tid), canon, level, internalformat, width, height, 1, 0, 1, 0, 1);
        }
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

static void APIENTRY gcl_gl_res_compressed_tex_image_3d(
    GLenum target, GLint level, GLenum internalformat,
    GLsizei width, GLsizei height, GLsizei depth, GLint border,
    GLsizei imageSize, const void *data
) {
    (void)imageSize;
    (void)data;
    if (level < 0 || width < 0 || height < 0 || depth < 0 || border != 0) {
        return;
    }
    int pslot = gl_proxy_tex_target_to_slot(target);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    if (pslot >= 0) {
        g_gl_proxy_tex_meta[pslot].active = 1;
        gl_record_tex_meta_locked(&g_gl_proxy_tex_meta[pslot], target, level, internalformat, width, height, depth, 0, 1, 0, 1);
    } else {
        GLuint tid = gl_get_bound_tex_for_target_locked(target, 0);
        if (tid != 0) {
            gl_record_tex_meta_locked(gl_tex_meta_get_or_create_locked(tid), target, level, internalformat, width, height, depth, 0, 1, 0, 1);
        }
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

static GLint gl_eval_tex_obj_param_locked(const GclGlTexMeta *m, GLenum pname) {
    switch (pname) {
        case 0x2800u: /* GL_TEXTURE_MAG_FILTER */
        case 0x2801u: /* GL_TEXTURE_MIN_FILTER */
            return 0x2601; /* GL_LINEAR */
        case 0x2802u: /* GL_TEXTURE_WRAP_S */
        case 0x2803u: /* GL_TEXTURE_WRAP_T */
        case 0x8072u: /* GL_TEXTURE_WRAP_R */
            return 0x2901; /* GL_REPEAT */
        case 0x813Cu: /* GL_TEXTURE_BASE_LEVEL */
            return 0;
        case 0x813Du: /* GL_TEXTURE_MAX_LEVEL */
            return (m && m->immutable && m->levels > 0) ? (GLint)(m->levels - 1) : 1000;
        case 0x912Fu: /* GL_TEXTURE_IMMUTABLE_FORMAT */
            return (m && m->immutable) ? 1 : 0;
        case 0x82DFu: /* GL_TEXTURE_IMMUTABLE_LEVELS */
            return (m && m->immutable) ? (GLint)m->levels : 0;
        case 0x8D45u: /* GL_TEXTURE_TARGET */
            return m ? (GLint)m->target : 0;
        default:
            return 0;
    }
}

void APIENTRY glGetTexParameteriv(GLenum target, GLenum pname, GLint *params) {
    if (params == NULL) {
        return;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GLuint tid = gl_get_bound_tex_for_target_locked(target, 0);
    const GclGlTexMeta *m = gl_tex_meta_find_locked(tid);
    *params = gl_eval_tex_obj_param_locked(m, pname);
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glGetTexParameterfv(GLenum target, GLenum pname, GLfloat *params) {
    if (params == NULL) {
        return;
    }
    GLint v = 0;
    glGetTexParameteriv(target, pname, &v);
    *params = (GLfloat)v;
}

static void APIENTRY gcl_gl_res_get_texture_parameter_iv(GLuint texture, GLenum pname, GLint *params) {
    if (params == NULL) {
        return;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    const GclGlTexMeta *m = gl_tex_meta_find_locked(texture);
    *params = gl_eval_tex_obj_param_locked(m, pname);
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

static void APIENTRY gcl_gl_res_get_texture_parameter_fv(GLuint texture, GLenum pname, GLfloat *params) {
    if (params == NULL) {
        return;
    }
    GLint v = 0;
    gcl_gl_res_get_texture_parameter_iv(texture, pname, &v);
    *params = (GLfloat)v;
}

void APIENTRY glGetTexLevelParameteriv(GLenum target, GLint level, GLenum pname, GLint *params) {
    if (params == NULL) {
        return;
    }
    int pslot = gl_proxy_tex_target_to_slot(target);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    if (pslot >= 0) {
        *params = gl_eval_tex_level_param_locked(&g_gl_proxy_tex_meta[pslot], level, pname);
    } else {
        GLuint tid = gl_get_bound_tex_for_target_locked(target, 1);
        if (tid == 0 && target == 0x0DE1u) {
            tid = gcl_gl_get_bound_texture_2d();
        }
        const GclGlTexMeta *m = gl_tex_meta_find_locked(tid);
        *params = gl_eval_tex_level_param_locked(m, level, pname);
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glGetTexLevelParameterfv(GLenum target, GLint level, GLenum pname, GLfloat *params) {
    if (params == NULL) {
        return;
    }
    GLint v = 0;
    glGetTexLevelParameteriv(target, level, pname, &v);
    *params = (GLfloat)v;
}

void APIENTRY glGetTextureLevelParameteriv(GLuint texture, GLint level, GLenum pname, GLint *params) {
    if (params == NULL) {
        return;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    const GclGlTexMeta *m = gl_tex_meta_find_locked(texture);
    *params = gl_eval_tex_level_param_locked(m, level, pname);
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glGetTextureLevelParameterfv(GLuint texture, GLint level, GLenum pname, GLfloat *params) {
    if (params == NULL) {
        return;
    }
    GLint v = 0;
    glGetTextureLevelParameteriv(texture, level, pname, &v);
    *params = (GLfloat)v;
}

void APIENTRY glDeleteTextures(GLsizei n, const GLuint *textures) {
    gl_tex_delete_backings(n, textures);
    gcl_gl_delete_textures(n, textures);
}

GLboolean APIENTRY glIsTexture(GLuint texture) {
    if (texture == 0) {
        return (GLboolean)0;
    }
    if (gcl_gl_is_texture(texture)) {
        return (GLboolean)1;
    }
    GLboolean ok = 0;
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    const GclGlTexMeta *m = gl_tex_meta_find_locked(texture);
    if (m != NULL && m->ever_bound) {
        ok = (GLboolean)1;
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
    return ok;
}

/* ---- GL_EXT_memory_object / GL_EXT_memory_object_win32 ---- */

void APIENTRY glCreateMemoryObjectsEXT(GLsizei n, GLuint *memoryObjects) {
    gcl_gl_create_memory_objects_ext(n, memoryObjects);
}

void APIENTRY glDeleteMemoryObjectsEXT(GLsizei n, const GLuint *memoryObjects) {
    gcl_gl_delete_memory_objects_ext(n, memoryObjects);
}

GLboolean APIENTRY glIsMemoryObjectEXT(GLuint memory) {
    return gcl_gl_is_memory_object_ext(memory);
}

void APIENTRY glImportMemoryWin32HandleEXT(GLuint memory, GLuint64 size, GLenum handleType, void *handle) {
    gcl_gl_import_memory_win32_handle_ext(memory, (uint64_t)size, handleType, (uint64_t)(uintptr_t)handle);
}

void APIENTRY glBufferStorageMemEXT(GLenum target, GLsizeiptr size, GLuint memory, GLuint64 offset) {
    GLuint bid = gcl_gl_buffer_storage_mem_ext(target, (ptrdiff_t)size, memory, (uint64_t)offset);
    if (bid != 0 && size > 0) {
        gl_buf_alloc_backing(bid, (size_t)size, NULL);
    }
}

void APIENTRY glTexStorageMem2DEXT(
    GLenum target, GLsizei levels, GLenum internalFormat,
    GLsizei width, GLsizei height, GLuint memory, GLuint64 offset
) {
    GLenum norm_ifmt = gl_normalize_internal_format(internalFormat);
    if (target == 0x0DE1u || target == 0x9100u) {
        gcl_gl_tex_storage_mem_2d_ext(
            target, levels, gl_rust_compat_internal_format(norm_ifmt),
            width, height, memory, (uint64_t)offset
        );
    }
    if (levels > 0 && width > 0 && height > 0) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        GLuint tid = gl_get_bound_tex_for_target_locked(target, 0);
        if (tid != 0) {
            GclGlTexMeta *m = gl_tex_meta_get_or_create_locked(tid);
            gl_record_tex_meta_locked(m, target, 0, norm_ifmt, width, height, 1, levels, 1, 1, 1);
        }
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
    }
}

void APIENTRY glGenFramebuffers(GLsizei n, GLuint *framebuffers) {
    gcl_gl_gen_framebuffers(n, framebuffers);
}

void APIENTRY glBindFramebuffer(GLenum target, GLuint framebuffer) {
    gcl_gl_bind_framebuffer(target, framebuffer);
}

void APIENTRY glFramebufferTexture2D(
    GLenum target, GLenum attachment, GLenum textarget,
    GLuint texture, GLint level
) {
    (void)textarget;
    (void)level;
    gcl_gl_framebuffer_attach(target, attachment, texture);
}

void APIENTRY glFramebufferRenderbuffer(
    GLenum target, GLenum attachment, GLenum renderbuffertarget,
    GLuint renderbuffer
) {
    (void)renderbuffertarget;
    gcl_gl_framebuffer_attach(target, attachment, renderbuffer);
}

GLenum APIENTRY glCheckFramebufferStatus(GLenum target) {
    return gcl_gl_check_framebuffer_status(target);
}

void APIENTRY glDeleteFramebuffers(GLsizei n, const GLuint *framebuffers) {
    gcl_gl_delete_framebuffers(n, framebuffers);
}

GLboolean APIENTRY glIsFramebuffer(GLuint framebuffer) {
    return gcl_gl_is_framebuffer(framebuffer);
}

void APIENTRY glGenRenderbuffers(GLsizei n, GLuint *renderbuffers) {
    gcl_gl_gen_renderbuffers(n, renderbuffers);
    if (n > 0 && renderbuffers != NULL) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        for (GLsizei i = 0; i < n; ++i) {
            if (renderbuffers[i] != 0) {
                (void)gl_rbo_meta_get_or_create_locked(renderbuffers[i]);
            }
        }
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
    }
}

void APIENTRY glCreateRenderbuffers(GLsizei n, GLuint *renderbuffers) {
    gcl_gl_gen_renderbuffers(n, renderbuffers);
    if (n > 0 && renderbuffers != NULL) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        for (GLsizei i = 0; i < n; ++i) {
            if (renderbuffers[i] != 0) {
                GclGlRboMeta *m = gl_rbo_meta_get_or_create_locked(renderbuffers[i]);
                if (m != NULL) {
                    m->ever_bound = 1;
                }
            }
        }
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
    }
}

void APIENTRY glBindRenderbuffer(GLenum target, GLuint renderbuffer) {
    gcl_gl_bind_renderbuffer(target, renderbuffer);
    if (target == 0x8D41u) { /* GL_RENDERBUFFER */
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        GclGlCtxBindings *ctx = gl_ctx_bindings_current_locked();
        ctx->bound_rbo = renderbuffer;
        if (renderbuffer != 0) {
            GclGlRboMeta *m = gl_rbo_meta_get_or_create_locked(renderbuffer);
            if (m != NULL) {
                m->ever_bound = 1;
            }
        }
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
    }
}

void APIENTRY glRenderbufferStorage(
    GLenum target, GLenum internalformat, GLsizei width, GLsizei height
) {
    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    gcl_gl_renderbuffer_storage(target, 1, norm_ifmt, width, height);
    if (target == 0x8D41u && width > 0 && height > 0) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        GclGlCtxBindings *ctx = gl_ctx_bindings_current_locked();
        if (ctx->bound_rbo != 0) {
            GclGlRboMeta *m = gl_rbo_meta_get_or_create_locked(ctx->bound_rbo);
            if (m != NULL) {
                m->internal_format = norm_ifmt;
                m->width = width;
                m->height = height;
                m->samples = 1;
                m->ever_bound = 1;
            }
        }
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
    }
}

void APIENTRY glRenderbufferStorageMultisample(
    GLenum target, GLsizei samples, GLenum internalformat, GLsizei width, GLsizei height
) {
    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    GLsizei clamped_s = samples >= 0 ? (samples <= 8 ? samples : 8) : -1;
    gcl_gl_renderbuffer_storage(target, clamped_s, norm_ifmt, width, height);
    if (target == 0x8D41u && width > 0 && height > 0 && samples >= 0) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        GclGlCtxBindings *ctx = gl_ctx_bindings_current_locked();
        if (ctx->bound_rbo != 0) {
            GclGlRboMeta *m = gl_rbo_meta_get_or_create_locked(ctx->bound_rbo);
            if (m != NULL) {
                m->internal_format = norm_ifmt;
                m->width = width;
                m->height = height;
                m->samples = samples > 0 ? samples : 1;
                m->ever_bound = 1;
            }
        }
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
    }
}

void APIENTRY glNamedRenderbufferStorage(
    GLuint renderbuffer, GLenum internalformat, GLsizei width, GLsizei height
) {
    if (renderbuffer == 0 || width <= 0 || height <= 0) {
        return;
    }
    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlRboMeta *m = gl_rbo_meta_get_or_create_locked(renderbuffer);
    if (m != NULL) {
        m->internal_format = norm_ifmt;
        m->width = width;
        m->height = height;
        m->samples = 1;
        m->ever_bound = 1;
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glNamedRenderbufferStorageMultisample(
    GLuint renderbuffer, GLsizei samples, GLenum internalformat, GLsizei width, GLsizei height
) {
    if (renderbuffer == 0 || width <= 0 || height <= 0 || samples < 0) {
        return;
    }
    GLenum norm_ifmt = gl_normalize_internal_format(internalformat);
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlRboMeta *m = gl_rbo_meta_get_or_create_locked(renderbuffer);
    if (m != NULL) {
        m->internal_format = norm_ifmt;
        m->width = width;
        m->height = height;
        m->samples = samples > 0 ? samples : 1;
        m->ever_bound = 1;
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glGetRenderbufferParameteriv(GLenum target, GLenum pname, GLint *params) {
    if (params == NULL) {
        return;
    }
    if (target != 0x8D41u) {
        *params = 0;
        return;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GclGlCtxBindings *ctx = gl_ctx_bindings_current_locked();
    const GclGlRboMeta *m = gl_rbo_meta_find_locked(ctx->bound_rbo);
    *params = gl_eval_rbo_param_locked(m, pname);
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glGetNamedRenderbufferParameteriv(GLuint renderbuffer, GLenum pname, GLint *params) {
    if (params == NULL) {
        return;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    const GclGlRboMeta *m = gl_rbo_meta_find_locked(renderbuffer);
    *params = gl_eval_rbo_param_locked(m, pname);
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glDeleteRenderbuffers(GLsizei n, const GLuint *renderbuffers) {
    if (n > 0 && renderbuffers != NULL) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        for (GLsizei i = 0; i < n; ++i) {
            GLuint rid = renderbuffers[i];
            if (rid != 0) {
                GclGlRboMeta *m = gl_rbo_meta_find_locked(rid);
                if (m != NULL) {
                    memset(m, 0, sizeof(*m));
                }
                if (g_gl_default_ctx_bindings.bound_rbo == rid) {
                    g_gl_default_ctx_bindings.bound_rbo = 0;
                }
                for (int c = 0; c < GCL_GL_MAX_CTX_BINDINGS; ++c) {
                    if (g_gl_ctx_bindings[c].in_use && g_gl_ctx_bindings[c].bound_rbo == rid) {
                        g_gl_ctx_bindings[c].bound_rbo = 0;
                    }
                }
            }
        }
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
    }
    gcl_gl_delete_renderbuffers(n, renderbuffers);
}

GLboolean APIENTRY glIsRenderbuffer(GLuint renderbuffer) {
    if (renderbuffer == 0) {
        return (GLboolean)0;
    }
    if (gcl_gl_is_renderbuffer(renderbuffer)) {
        return (GLboolean)1;
    }
    GLboolean ok = 0;
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    const GclGlRboMeta *m = gl_rbo_meta_find_locked(renderbuffer);
    if (m != NULL && m->ever_bound) {
        ok = (GLboolean)1;
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
    return ok;
}

GLuint APIENTRY glCreateShader(GLenum shaderType) {
    GLuint id = gcl_gl_create_shader(shaderType);
    if (id != 0) {
        gl_shader_track_create(id, shaderType);
    }
    return id;
}

void APIENTRY glShaderSource(
    GLuint shader, GLsizei count, const GLchar *const *string, const GLint *length
) {
    gl_shader_track_source(shader, count, string, length);
    gcl_gl_shader_source(shader, count, string, length);
}

void APIENTRY glCompileShader(GLuint shader) {
    gcl_gl_compile_shader(shader);
}

void APIENTRY glGetShaderiv(GLuint shader, GLenum pname, GLint *params) {
    gcl_gl_get_shaderiv(shader, pname, params);
}

void APIENTRY glGetShaderInfoLog(GLuint shader, GLsizei maxLength, GLsizei *length, GLchar *infoLog) {
    gcl_gl_get_shader_info_log(shader, maxLength, length, infoLog);
}

void APIENTRY glDeleteShader(GLuint shader) {
    gl_shader_track_delete(shader);
    gcl_gl_delete_shader(shader);
}

GLboolean APIENTRY glIsShader(GLuint shader) {
    return gcl_gl_is_shader(shader);
}

GLuint APIENTRY glCreateProgram(void) {
    return gcl_gl_create_program();
}

void APIENTRY glAttachShader(GLuint program, GLuint shader) {
    gl_prog_track_attach(program, shader);
    gcl_gl_attach_shader(program, shader);
}

void APIENTRY glDetachShader(GLuint program, GLuint shader) {
    gcl_gl_detach_shader(program, shader);
}

void APIENTRY glLinkProgram(GLuint program) {
    gcl_gl_link_program(program);
    GLint linked = 0;
    gcl_gl_get_programiv(program, GCL_GL_LINK_STATUS_ENUM, &linked);
    if (linked) {
        gl_prog_compile_compute_ptx(program);
    }
}

void APIENTRY glGetProgramiv(GLuint program, GLenum pname, GLint *params) {
    gcl_gl_get_programiv(program, pname, params);
}

void APIENTRY glGetProgramInfoLog(GLuint program, GLsizei maxLength, GLsizei *length, GLchar *infoLog) {
    gcl_gl_get_program_info_log(program, maxLength, length, infoLog);
}

void APIENTRY glUseProgram(GLuint program) {
    gcl_gl_use_program(program);
}

void APIENTRY glDeleteProgram(GLuint program) {
    gl_prog_track_delete(program);
    gcl_gl_delete_program(program);
}

GLboolean APIENTRY glIsProgram(GLuint program) {
    return gcl_gl_is_program(program);
}

void APIENTRY glViewport(GLint x, GLint y, GLsizei width, GLsizei height) {
    gcl_gl_viewport(x, y, width, height);
}

void APIENTRY glClearColor(GLfloat red, GLfloat green, GLfloat blue, GLfloat alpha) {
    gcl_gl_clear_color(red, green, blue, alpha);
}

void APIENTRY glClearDepth(GLdouble depth) {
    gcl_gl_clear_depth(depth);
}

void APIENTRY glClear(GLbitfield mask) {
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GLuint fbo_id = gcl_gl_get_draw_fbo();
    uint8_t *fb_ptr = NULL;
    size_t fb_len = 0;
    uint32_t fb_w = 0, fb_h = 0;
    GclGlTexBacking *tex = NULL;
    gl_acquire_fb_locked(fbo_id, 0, &fb_ptr, &fb_len, &fb_w, &fb_h, &tex);
    gcl_gl_clear_rgba8(mask, fb_ptr, fb_len, fb_w, fb_h);
    if (tex != NULL && (mask & 0x00004000u)) {
        gl_tex_flush_host_shadow_locked(tex);
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glDrawArrays(GLenum mode, GLint first, GLsizei count) {
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GLuint fbo_id = gcl_gl_get_draw_fbo();
    uint8_t *fb_ptr = NULL;
    size_t fb_len = 0;
    uint32_t fb_w = 0, fb_h = 0;
    GclGlTexBacking *tex = NULL;
    gl_acquire_fb_locked(fbo_id, 1, &fb_ptr, &fb_len, &fb_w, &fb_h, &tex);

    const uint8_t *vbo_ptr = NULL;
    size_t vbo_len = 0;
    uint8_t *tmp_vbo = NULL;
    GLuint vbo_id = gcl_gl_get_bound_array_buffer();
    if (vbo_id != 0) {
        GclGlBufBacking *b = gl_buf_find_locked(vbo_id);
        if (b != NULL && b->size > 0) {
            if (!b->is_vram && b->host_ptr != NULL) {
                vbo_ptr = b->host_ptr;
                vbo_len = b->size;
            } else if (b->is_vram && b->dptr != 0 && b->size <= (16u * 1024u * 1024u) &&
                       g_gl_cuda.active && ensure_gl_cuda_ctx()) {
                tmp_vbo = (uint8_t *)HeapAlloc(GetProcessHeap(), 0, b->size);
                if (tmp_vbo != NULL) {
                    if (g_gl_cuda.f_ctx_sync) {
                        g_gl_cuda.f_ctx_sync();
                    }
                    if (g_gl_cuda.f_memcpy_dtoh(tmp_vbo, b->dptr, b->size) == 0) {
                        vbo_ptr = tmp_vbo;
                        vbo_len = b->size;
                    }
                }
            }
        }
    }

    gcl_gl_draw_arrays_rgba8(mode, first, count, vbo_ptr, vbo_len, fb_ptr, fb_len, fb_w, fb_h);
    if (tmp_vbo != NULL) {
        HeapFree(GetProcessHeap(), 0, tmp_vbo);
    }
    if (tex != NULL) {
        gl_tex_flush_host_shadow_locked(tex);
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glReadPixels(
    GLint x, GLint y, GLsizei width, GLsizei height,
    GLenum format, GLenum type, void *pixels
) {
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GLuint fbo_id = gcl_gl_get_read_fbo();
    uint8_t *fb_ptr = NULL;
    size_t fb_len = 0;
    uint32_t fb_w = 0, fb_h = 0;
    GclGlTexBacking *tex = NULL;
    gl_acquire_fb_locked(fbo_id, 1, &fb_ptr, &fb_len, &fb_w, &fb_h, &tex);

    size_t out_len = 0;
    if (width > 0 && height > 0 && pixels != NULL) {
        out_len = (size_t)width * (size_t)height * (size_t)gl_pixel_bpp(format, type);
    }
    gcl_gl_read_pixels_rgba8(
        x, y, width, height, format, type,
        fb_ptr, fb_len, fb_w, fb_h,
        (uint8_t *)pixels, out_len
    );
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glBlitFramebuffer(
    GLint srcX0, GLint srcY0, GLint srcX1, GLint srcY1,
    GLint dstX0, GLint dstY0, GLint dstX1, GLint dstY1,
    GLbitfield mask, GLenum filter
) {
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    GLuint read_fbo = gcl_gl_get_read_fbo();
    GLuint draw_fbo = gcl_gl_get_draw_fbo();

    uint8_t *src_ptr = NULL;
    size_t src_len = 0;
    uint32_t src_w = 0, src_h = 0;
    GclGlTexBacking *src_tex = NULL;
    gl_acquire_fb_locked(read_fbo, 1, &src_ptr, &src_len, &src_w, &src_h, &src_tex);

    uint8_t *dst_ptr = NULL;
    size_t dst_len = 0;
    uint32_t dst_w = 0, dst_h = 0;
    GclGlTexBacking *dst_tex = NULL;
    if (draw_fbo == read_fbo) {
        dst_ptr = src_ptr;
        dst_len = src_len;
        dst_w = src_w;
        dst_h = src_h;
        dst_tex = src_tex;
    } else {
        gl_acquire_fb_locked(draw_fbo, 1, &dst_ptr, &dst_len, &dst_w, &dst_h, &dst_tex);
    }

    gcl_gl_blit_framebuffer_rgba8(
        srcX0, srcY0, srcX1, srcY1,
        dstX0, dstY0, dstX1, dstY1,
        mask, filter,
        src_ptr, src_len, src_w, src_h,
        dst_ptr, dst_len, dst_w, dst_h
    );
    if (dst_tex != NULL) {
        gl_tex_flush_host_shadow_locked(dst_tex);
    }
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
}

void APIENTRY glDrawElements(GLenum mode, GLsizei count, GLenum type, const void *indices) {
    (void)mode;
    (void)count;
    (void)type;
    (void)indices;
    gcl_gl_record_draw();
}

void APIENTRY glDispatchCompute(GLuint num_groups_x, GLuint num_groups_y, GLuint num_groups_z) {
    GLuint prog_id = gcl_gl_dispatch_compute(num_groups_x, num_groups_y, num_groups_z);
    if (prog_id != 0 && num_groups_x > 0 && num_groups_y > 0 && num_groups_z > 0) {
        gl_compute_launch_cuda(prog_id, num_groups_x, num_groups_y, num_groups_z);
    }
}

void APIENTRY glMemoryBarrier(GLbitfield barriers) {
    gcl_gl_memory_barrier(barriers);
    if (g_gl_cuda.active && g_gl_cuda.f_ctx_sync && ensure_gl_cuda_ctx()) {
        g_gl_cuda.f_ctx_sync();
    }
}

void APIENTRY glFlush(void) {
}

void APIENTRY glFinish(void) {
    if (g_gl_cuda.active && g_gl_cuda.f_ctx_sync && ensure_gl_cuda_ctx()) {
        g_gl_cuda.f_ctx_sync();
    }
}

/* ---- Wave 33B: OpenGL 1.2-4.5 Resolve/Qt UI Entry Points (540 procs) ---- */

typedef int64_t GLint64;
typedef void   *GLsync;

typedef struct GclGlProcEntry {
    const char *name;
    PROC        fn;
} GclGlProcEntry;

static volatile LONG g_res_query_id   = 0;
static volatile LONG g_res_sampler_id = 0;
static volatile LONG g_res_tf_id      = 0;
static volatile LONG g_res_pp_id      = 0;
static volatile LONG g_res_sync_id    = 0;

static uint8_t *g_res_map_scratch     = NULL;
static size_t   g_res_map_scratch_cap = 0;

static void *gcl_gl_res_ensure_map_scratch(size_t min_bytes) {
    if (min_bytes < 4u * 1024u * 1024u) {
        min_bytes = 4u * 1024u * 1024u;
    }
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    if (g_res_map_scratch == NULL || g_res_map_scratch_cap < min_bytes) {
        uint8_t *next = (uint8_t *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, min_bytes);
        if (next != NULL) {
            if (g_res_map_scratch != NULL) {
                HeapFree(GetProcessHeap(), 0, g_res_map_scratch);
            }
            g_res_map_scratch = next;
            g_res_map_scratch_cap = min_bytes;
        }
    }
    void *ptr = (void *)g_res_map_scratch;
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
    return ptr;
}

static void APIENTRY gcl_gl_res_void_stub(void) {
}

static void APIENTRY gcl_gl_res_draw_stub(void) {
    gcl_gl_record_draw();
}

static void APIENTRY gcl_gl_res_gen_queries(GLsizei n, GLuint *ids) {
    if (n <= 0 || ids == NULL) return;
    for (GLsizei i = 0; i < n; ++i) {
        ids[i] = (GLuint)InterlockedIncrement(&g_res_query_id);
    }
}

static void APIENTRY gcl_gl_res_create_queries(GLenum target, GLsizei n, GLuint *ids) {
    (void)target;
    gcl_gl_res_gen_queries(n, ids);
}

static void APIENTRY gcl_gl_res_gen_samplers(GLsizei n, GLuint *samplers) {
    if (n <= 0 || samplers == NULL) return;
    for (GLsizei i = 0; i < n; ++i) {
        samplers[i] = (GLuint)InterlockedIncrement(&g_res_sampler_id);
    }
}

static void APIENTRY gcl_gl_res_gen_transform_feedbacks(GLsizei n, GLuint *ids) {
    if (n <= 0 || ids == NULL) return;
    for (GLsizei i = 0; i < n; ++i) {
        ids[i] = (GLuint)InterlockedIncrement(&g_res_tf_id);
    }
}

static void APIENTRY gcl_gl_res_gen_program_pipelines(GLsizei n, GLuint *pipelines) {
    if (n <= 0 || pipelines == NULL) return;
    for (GLsizei i = 0; i < n; ++i) {
        pipelines[i] = (GLuint)InterlockedIncrement(&g_res_pp_id);
    }
}

static GLuint APIENTRY gcl_gl_res_create_shader_programv(GLenum type, GLsizei count, const GLchar *const *strings) {
    (void)type;
    (void)count;
    (void)strings;
    GLuint prog = gcl_gl_create_program();
    if (prog == 0) {
        prog = (GLuint)InterlockedIncrement(&g_res_pp_id);
    }
    return prog;
}

static GLboolean APIENTRY gcl_gl_res_is_nonzero_u32(GLuint id) {
    return id != 0 ? (GLboolean)1 : (GLboolean)0;
}

static GLboolean APIENTRY gcl_gl_res_is_sync(GLsync sync) {
    return sync != NULL ? (GLboolean)1 : (GLboolean)0;
}

static GLboolean APIENTRY gcl_gl_res_return_false(void) {
    return (GLboolean)0;
}

static GLint APIENTRY gcl_gl_res_return_zero_i32(void) {
    return 0;
}

static GLenum APIENTRY gcl_gl_res_check_named_fbo_status(GLuint framebuffer, GLenum target) {
    (void)framebuffer;
    (void)target;
    return 0x8CD5u; /* GL_FRAMEBUFFER_COMPLETE */
}

static GLsync APIENTRY gcl_gl_res_fence_sync(GLenum condition, GLbitfield flags) {
    (void)condition;
    (void)flags;
    uintptr_t h = (uintptr_t)(0x10000u + (uint32_t)InterlockedIncrement(&g_res_sync_id));
    return (GLsync)h;
}

static GLenum APIENTRY gcl_gl_res_client_wait_sync(GLsync sync, GLbitfield flags, GLuint64 timeout) {
    (void)sync;
    (void)flags;
    (void)timeout;
    return 0x911Au; /* GL_ALREADY_SIGNALED */
}

static void APIENTRY gcl_gl_res_get_synciv(GLsync sync, GLenum pname, GLsizei count, GLsizei *length, GLint *values) {
    (void)sync;
    if (values != NULL && count > 0) {
        switch (pname) {
            case 0x9112u: /* GL_OBJECT_TYPE */
                values[0] = 0x9116; /* GL_SYNC_FENCE */
                break;
            case 0x9113u: /* GL_SYNC_CONDITION */
                values[0] = 0x9117; /* GL_SYNC_GPU_COMMANDS_COMPLETE */
                break;
            case 0x9115u: /* GL_SYNC_FLAGS */
                values[0] = 0;
                break;
            case 0x9114u: /* GL_SYNC_STATUS */
            default:
                values[0] = 0x9119; /* GL_SIGNALED */
                break;
        }
        if (length != NULL) *length = 1;
    } else if (length != NULL) {
        *length = 0;
    }
}

static void *APIENTRY gcl_gl_res_map_buffer(GLenum target, GLenum access) {
    (void)target;
    (void)access;
    return gcl_gl_res_ensure_map_scratch(4u * 1024u * 1024u);
}

static void *APIENTRY gcl_gl_res_map_buffer_range(GLenum target, GLintptr offset, GLsizeiptr length, GLbitfield access) {
    (void)target;
    (void)offset;
    (void)access;
    size_t need = (length > 0) ? (size_t)length : 4096u;
    return gcl_gl_res_ensure_map_scratch(need);
}

static void *APIENTRY gcl_gl_res_map_named_buffer(GLuint buffer, GLenum access) {
    (void)access;
    if (buffer != 0) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        GclGlBufBacking *b = gl_buf_find_locked(buffer);
        if (b != NULL && !b->is_vram && b->host_ptr != NULL && b->size > 0) {
            void *p = (void *)b->host_ptr;
            ReleaseSRWLockExclusive(&g_gl_buf_lock);
            return p;
        }
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
    }
    return gcl_gl_res_ensure_map_scratch(4u * 1024u * 1024u);
}

static void *APIENTRY gcl_gl_res_map_named_buffer_range(GLuint buffer, GLintptr offset, GLsizeiptr length, GLbitfield access) {
    (void)access;
    if (buffer != 0 && offset >= 0 && length > 0) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        GclGlBufBacking *b = gl_buf_find_locked(buffer);
        if (b != NULL && !b->is_vram && b->host_ptr != NULL &&
            (size_t)offset <= b->size && (size_t)length <= (b->size - (size_t)offset)) {
            void *p = (void *)(b->host_ptr + (size_t)offset);
            ReleaseSRWLockExclusive(&g_gl_buf_lock);
            return p;
        }
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
    }
    size_t need = (length > 0) ? (size_t)length : 4096u;
    return gcl_gl_res_ensure_map_scratch(need);
}

static GLboolean APIENTRY gcl_gl_res_unmap_buffer(GLuint target_or_buf) {
    (void)target_or_buf;
    return (GLboolean)1; /* GL_TRUE */
}

static void APIENTRY gcl_gl_res_get_buf_pointerv(GLuint target_or_buf, GLenum pname, void **params) {
    (void)target_or_buf;
    (void)pname;
    if (params != NULL) {
        *params = gcl_gl_res_ensure_map_scratch(65536u);
    }
}

static void APIENTRY gcl_gl_res_get_null_pointerv(GLuint index, GLenum pname, void **pointer) {
    (void)index;
    (void)pname;
    if (pointer != NULL) {
        *pointer = NULL;
    }
}

static void APIENTRY gcl_gl_res_named_buffer_data(GLuint buffer, GLsizeiptr size, const void *data, GLenum usage) {
    (void)usage;
    if (buffer != 0 && size > 0) {
        gl_buf_alloc_backing(buffer, (size_t)size, data);
    }
}

static void APIENTRY gcl_gl_res_named_buffer_sub_data(GLuint buffer, GLintptr offset, GLsizeiptr size, const void *data) {
    if (buffer != 0 && offset >= 0 && size > 0 && data != NULL) {
        gl_buf_write_subdata(buffer, (size_t)offset, (size_t)size, data);
    }
}

static void APIENTRY gcl_gl_res_get_named_buffer_sub_data(GLuint buffer, GLintptr offset, GLsizeiptr size, void *data) {
    if (buffer != 0 && offset >= 0 && size > 0 && data != NULL) {
        gl_buf_read_subdata(buffer, (size_t)offset, (size_t)size, data);
    }
}

static void APIENTRY gcl_gl_res_texture_sub_image_2d(
    GLuint texture, GLint level, GLint xoffset, GLint yoffset,
    GLsizei width, GLsizei height, GLenum format, GLenum type, const void *pixels
) {
    (void)format;
    (void)type;
    if (texture != 0 && level == 0 && width > 0 && height > 0 && pixels != NULL) {
        gl_tex_write_subimage(texture, xoffset, yoffset, width, height, pixels);
    }
}

static void APIENTRY gcl_gl_res_get_texture_image(
    GLuint texture, GLint level, GLenum format, GLenum type, GLsizei bufSize, void *pixels
) {
    (void)format;
    (void)type;
    (void)bufSize;
    if (texture != 0 && level == 0 && pixels != NULL) {
        gl_tex_read_image(texture, pixels);
    }
}

static void APIENTRY gcl_gl_res_getn_tex_image(
    GLenum target, GLint level, GLenum format, GLenum type, GLsizei bufSize, void *pixels
) {
    (void)bufSize;
    glGetTexImage(target, level, format, type, pixels);
}

static void APIENTRY gcl_gl_res_readn_pixels(
    GLint x, GLint y, GLsizei width, GLsizei height,
    GLenum format, GLenum type, GLsizei bufSize, void *data
) {
    (void)bufSize;
    glReadPixels(x, y, width, height, format, type, data);
}

static void APIENTRY gcl_gl_res_blit_named_framebuffer(
    GLuint readFramebuffer, GLuint drawFramebuffer,
    GLint srcX0, GLint srcY0, GLint srcX1, GLint srcY1,
    GLint dstX0, GLint dstY0, GLint dstX1, GLint dstY1,
    GLbitfield mask, GLenum filter
) {
    (void)readFramebuffer;
    (void)drawFramebuffer;
    glBlitFramebuffer(srcX0, srcY0, srcX1, srcY1, dstX0, dstY0, dstX1, dstY1, mask, filter);
}

static void APIENTRY gcl_gl_res_get_query_obj_iv(GLuint id, GLenum pname, GLint *params) {
    (void)id;
    if (params == NULL) return;
    if (pname == 0x8867u) { /* GL_QUERY_RESULT_AVAILABLE */
        *params = 1;
    } else {
        *params = 0;
    }
}

static void APIENTRY gcl_gl_res_get_query_obj_i64v(GLuint id, GLenum pname, GLint64 *params) {
    (void)id;
    if (params == NULL) return;
    if (pname == 0x8867u) { /* GL_QUERY_RESULT_AVAILABLE */
        *params = 1;
    } else {
        *params = 0;
    }
}

static void APIENTRY gcl_gl_res_get_query_iv(GLenum target, GLenum pname, GLint *params) {
    (void)target;
    if (params == NULL) return;
    if (pname == 0x8864u) { /* GL_QUERY_COUNTER_BITS */
        *params = 64;
    } else {
        *params = 0;
    }
}

static void APIENTRY gcl_gl_res_get_query_indexed_iv(GLenum target, GLuint index, GLenum pname, GLint *params) {
    (void)index;
    gcl_gl_res_get_query_iv(target, pname, params);
}

static void APIENTRY gcl_gl_res_get_integer64v(GLenum pname, GLint64 *data) {
    if (data == NULL) return;
    if (pname == 0x8E28u) { /* GL_TIMESTAMP */
        *data = (GLint64)(GetTickCount64() * 1000000ULL);
        return;
    }
    if (pname == 0x9111u) { /* GL_MAX_SERVER_WAIT_TIMEOUT */
        *data = 1000000000LL;
        return;
    }
    GLint v = 0;
    glGetIntegerv(pname, &v);
    *data = (GLint64)v;
}

static void APIENTRY gcl_gl_res_get_integeri_v(GLenum target, GLuint index, GLint *data) {
    (void)index;
    if (data == NULL) return;
    if (target == 0x91BEu) { /* GL_MAX_COMPUTE_WORK_GROUP_COUNT */
        *data = 65535;
        return;
    }
    if (target == 0x91BFu) { /* GL_MAX_COMPUTE_WORK_GROUP_SIZE */
        *data = 1024;
        return;
    }
    GLint v = 0;
    glGetIntegerv(target, &v);
    *data = v;
}

static void APIENTRY gcl_gl_res_get_integer64i_v(GLenum target, GLuint index, GLint64 *data) {
    if (data == NULL) return;
    GLint v = 0;
    gcl_gl_res_get_integeri_v(target, index, &v);
    *data = (GLint64)v;
}

static void APIENTRY gcl_gl_res_get_booleani_v(GLenum target, GLuint index, GLboolean *data) {
    (void)target;
    (void)index;
    if (data != NULL) *data = 0;
}

static void APIENTRY gcl_gl_res_get_fbo_attach_param_iv(GLuint target_or_fbo, GLenum attachment, GLenum pname, GLint *params) {
    (void)target_or_fbo;
    (void)attachment;
    if (params == NULL) return;
    switch (pname) {
        case 0x8CD0u: /* GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE */
            *params = 0x1702; /* GL_TEXTURE */
            break;
        case 0x8210u: /* GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING */
            *params = 0x2601; /* GL_LINEAR */
            break;
        case 0x8211u: /* GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE */
            *params = 0x8C17; /* GL_UNSIGNED_NORMALIZED */
            break;
        case 0x8212u: /* RED_SIZE */
        case 0x8213u: /* GREEN_SIZE */
        case 0x8214u: /* BLUE_SIZE */
        case 0x8215u: /* ALPHA_SIZE */
        case 0x8217u: /* STENCIL_SIZE */
            *params = 8;
            break;
        case 0x8216u: /* DEPTH_SIZE */
            *params = 24;
            break;
        default:
            *params = 0;
            break;
    }
}

static void APIENTRY gcl_gl_res_get_internalformat_iv(
    GLenum target, GLenum internalformat, GLenum pname, GLsizei count, GLint *params
) {
    (void)target;
    (void)internalformat;
    if (params == NULL || count <= 0) return;
    for (GLsizei i = 0; i < count; ++i) params[i] = 0;
    if (pname == 0x9380u) { /* GL_NUM_SAMPLE_COUNTS */
        params[0] = 1;
    } else if (pname == 0x80A9u) { /* GL_SAMPLES */
        params[0] = 4;
    } else if (pname == 0x826Fu) { /* GL_INTERNALFORMAT_SUPPORTED */
        params[0] = 1;
    }
}

static void APIENTRY gcl_gl_res_get_internalformat_i64v(
    GLenum target, GLenum internalformat, GLenum pname, GLsizei count, GLint64 *params
) {
    (void)target;
    (void)internalformat;
    if (params == NULL || count <= 0) return;
    for (GLsizei i = 0; i < count; ++i) params[i] = 0;
    if (pname == 0x9380u) {
        params[0] = 1;
    } else if (pname == 0x80A9u) {
        params[0] = 4;
    } else if (pname == 0x826Fu) {
        params[0] = 1;
    }
}

static void APIENTRY gcl_gl_res_get_program_pipeline_iv(GLuint pipeline, GLenum pname, GLint *params) {
    (void)pipeline;
    if (params == NULL) return;
    if (pname == 0x8B83u) { /* GL_VALIDATE_STATUS */
        *params = 1;
    } else {
        *params = 0;
    }
}

static void APIENTRY gcl_gl_res_get_shader_precision_format(
    GLenum shadertype, GLenum precisiontype, GLint *range, GLint *precision
) {
    (void)shadertype;
    (void)precisiontype;
    if (range != NULL) {
        range[0] = 127;
        range[1] = 127;
    }
    if (precision != NULL) {
        *precision = 23;
    }
}

static void APIENTRY gcl_gl_res_get_uniform_indices(
    GLuint program, GLsizei uniformCount, const GLchar *const *uniformNames, GLuint *uniformIndices
) {
    (void)program;
    (void)uniformNames;
    if (uniformIndices == NULL || uniformCount <= 0) return;
    for (GLsizei i = 0; i < uniformCount; ++i) {
        uniformIndices[i] = (GLuint)i;
    }
}

static void APIENTRY gcl_gl_res_get_attached_shaders(GLuint program, GLsizei maxCount, GLsizei *count, GLuint *shaders) {
    (void)program;
    (void)maxCount;
    (void)shaders;
    if (count != NULL) *count = 0;
}

static void APIENTRY gcl_gl_res_get_program_binary(
    GLuint program, GLsizei bufSize, GLsizei *length, GLenum *binaryFormat, void *binary
) {
    (void)program;
    (void)bufSize;
    (void)binary;
    if (length != NULL) *length = 0;
    if (binaryFormat != NULL) *binaryFormat = 0;
}

static void APIENTRY gcl_gl_res_get_active_var(
    GLuint program, GLuint index, GLsizei bufSize, GLsizei *length, GLint *size, GLenum *type, GLchar *name
) {
    (void)program;
    (void)index;
    if (length != NULL) *length = 0;
    if (size != NULL) *size = 1;
    if (type != NULL) *type = 0x1406u; /* GL_FLOAT */
    if (name != NULL && bufSize > 0) name[0] = '\0';
}

static void APIENTRY gcl_gl_res_get_str_4arg(GLuint obj, GLsizei bufSize, GLsizei *length, GLchar *out) {
    (void)obj;
    if (length != NULL) *length = 0;
    if (out != NULL && bufSize > 0) out[0] = '\0';
}

static void APIENTRY gcl_gl_res_get_str_4arg_ptr(const void *ptr, GLsizei bufSize, GLsizei *length, GLchar *out) {
    (void)ptr;
    if (length != NULL) *length = 0;
    if (out != NULL && bufSize > 0) out[0] = '\0';
}

static void APIENTRY gcl_gl_res_get_str_5arg(GLuint a, GLuint b, GLsizei bufSize, GLsizei *length, GLchar *out) {
    (void)a;
    (void)b;
    if (length != NULL) *length = 0;
    if (out != NULL && bufSize > 0) out[0] = '\0';
}

static void APIENTRY gcl_gl_res_get_str_6arg(GLuint a, GLenum b, GLuint c, GLsizei bufSize, GLsizei *length, GLchar *out) {
    (void)a;
    (void)b;
    (void)c;
    if (length != NULL) *length = 0;
    if (out != NULL && bufSize > 0) out[0] = '\0';
}

static void APIENTRY gcl_gl_res_get_active_uniforms_iv(
    GLuint program, GLsizei uniformCount, const GLuint *uniformIndices, GLenum pname, GLint *params
) {
    (void)program;
    (void)uniformIndices;
    (void)pname;
    if (params == NULL || uniformCount <= 0) return;
    for (GLsizei i = 0; i < uniformCount; ++i) params[i] = 0;
}

static void APIENTRY gcl_gl_res_get_program_resource_iv(
    GLuint program, GLenum programInterface, GLuint index,
    GLsizei propCount, const GLenum *props, GLsizei count, GLsizei *length, GLint *params
) {
    (void)program;
    (void)programInterface;
    (void)index;
    (void)propCount;
    (void)props;
    if (length != NULL) *length = 0;
    if (params != NULL && count > 0) {
        for (GLsizei i = 0; i < count; ++i) params[i] = 0;
    }
}

static void APIENTRY gcl_gl_res_out3_i32(GLuint a, GLuint b, GLint *out) {
    (void)a;
    (void)b;
    if (out != NULL) *out = 0;
}

static void APIENTRY gcl_gl_res_out3_i64(GLuint a, GLuint b, GLint64 *out) {
    (void)a;
    (void)b;
    if (out != NULL) *out = 0;
}

static void APIENTRY gcl_gl_res_out3_f32(GLuint a, GLuint b, GLfloat *out) {
    (void)a;
    (void)b;
    if (out != NULL) *out = 0.0f;
}

static void APIENTRY gcl_gl_res_out3_f64(GLuint a, GLuint b, GLdouble *out) {
    (void)a;
    (void)b;
    if (out != NULL) *out = 0.0;
}

static void APIENTRY gcl_gl_res_out4_i32(GLuint a, GLuint b, GLuint c, GLint *out) {
    (void)a;
    (void)b;
    (void)c;
    if (out != NULL) *out = 0;
}

static void APIENTRY gcl_gl_res_out4_i64(GLuint a, GLuint b, GLuint c, GLint64 *out) {
    (void)a;
    (void)b;
    (void)c;
    if (out != NULL) *out = 0;
}

static void APIENTRY gcl_gl_res_out4_f32(GLuint a, GLuint b, GLuint c, GLfloat *out) {
    (void)a;
    (void)b;
    (void)c;
    if (out != NULL) *out = 0.0f;
}

static void APIENTRY gcl_gl_res_out4_f64(GLuint a, GLuint b, GLuint c, GLdouble *out) {
    (void)a;
    (void)b;
    (void)c;
    if (out != NULL) *out = 0.0;
}

static const GclGlProcEntry g_resolve_gl_procs[] = {
    { "glActiveShaderProgram", (PROC)gcl_gl_res_void_stub },
    { "glActiveTexture", (PROC)glActiveTexture },
    { "glBeginConditionalRender", (PROC)gcl_gl_res_void_stub },
    { "glBeginQuery", (PROC)gcl_gl_res_void_stub },
    { "glBeginQueryIndexed", (PROC)gcl_gl_res_void_stub },
    { "glBeginTransformFeedback", (PROC)gcl_gl_res_void_stub },
    { "glBindAttribLocation", (PROC)gcl_gl_res_void_stub },
    { "glBindBufferRange", (PROC)gcl_gl_res_void_stub },
    { "glBindBuffersBase", (PROC)gcl_gl_res_void_stub },
    { "glBindBuffersRange", (PROC)gcl_gl_res_void_stub },
    { "glBindFragDataLocation", (PROC)gcl_gl_res_void_stub },
    { "glBindFragDataLocationIndexed", (PROC)gcl_gl_res_void_stub },
    { "glBindImageTexture", (PROC)gcl_gl_res_void_stub },
    { "glBindImageTextures", (PROC)gcl_gl_res_void_stub },
    { "glBindProgramPipeline", (PROC)gcl_gl_res_void_stub },
    { "glBindSampler", (PROC)gcl_gl_res_void_stub },
    { "glBindSamplers", (PROC)gcl_gl_res_void_stub },
    { "glBindTextureUnit", (PROC)glBindTextureUnit },
    { "glBindTextures", (PROC)glBindTextures },
    { "glBindTransformFeedback", (PROC)gcl_gl_res_void_stub },
    { "glBindVertexBuffer", (PROC)gcl_gl_res_void_stub },
    { "glBindVertexBuffers", (PROC)gcl_gl_res_void_stub },
    { "glBlendColor", (PROC)gcl_gl_res_void_stub },
    { "glBlendEquation", (PROC)gcl_gl_res_void_stub },
    { "glBlendEquationSeparate", (PROC)gcl_gl_res_void_stub },
    { "glBlendEquationSeparatei", (PROC)gcl_gl_res_void_stub },
    { "glBlendEquationi", (PROC)gcl_gl_res_void_stub },
    { "glBlendFuncSeparate", (PROC)gcl_gl_res_void_stub },
    { "glBlendFuncSeparatei", (PROC)gcl_gl_res_void_stub },
    { "glBlendFunci", (PROC)gcl_gl_res_void_stub },
    { "glBlitNamedFramebuffer", (PROC)gcl_gl_res_blit_named_framebuffer },
    { "glCheckNamedFramebufferStatus", (PROC)gcl_gl_res_check_named_fbo_status },
    { "glClampColor", (PROC)gcl_gl_res_void_stub },
    { "glClearBufferData", (PROC)gcl_gl_res_void_stub },
    { "glClearBufferSubData", (PROC)gcl_gl_res_void_stub },
    { "glClearBufferfi", (PROC)gcl_gl_res_void_stub },
    { "glClearBufferfv", (PROC)gcl_gl_res_void_stub },
    { "glClearBufferiv", (PROC)gcl_gl_res_void_stub },
    { "glClearBufferuiv", (PROC)gcl_gl_res_void_stub },
    { "glClearDepthf", (PROC)gcl_gl_res_void_stub },
    { "glClearNamedBufferData", (PROC)gcl_gl_res_void_stub },
    { "glClearNamedBufferSubData", (PROC)gcl_gl_res_void_stub },
    { "glClearNamedFramebufferfi", (PROC)gcl_gl_res_void_stub },
    { "glClearNamedFramebufferfv", (PROC)gcl_gl_res_void_stub },
    { "glClearNamedFramebufferiv", (PROC)gcl_gl_res_void_stub },
    { "glClearNamedFramebufferuiv", (PROC)gcl_gl_res_void_stub },
    { "glClearTexImage", (PROC)gcl_gl_res_void_stub },
    { "glClearTexSubImage", (PROC)gcl_gl_res_void_stub },
    { "glClientWaitSync", (PROC)gcl_gl_res_client_wait_sync },
    { "glClipControl", (PROC)gcl_gl_res_void_stub },
    { "glColorMaski", (PROC)gcl_gl_res_void_stub },
    { "glCompressedTexImage1D", (PROC)gcl_gl_res_void_stub },
    { "glCompressedTexImage2D", (PROC)gcl_gl_res_compressed_tex_image_2d },
    { "glCompressedTexImage3D", (PROC)gcl_gl_res_compressed_tex_image_3d },
    { "glCompressedTexSubImage1D", (PROC)gcl_gl_res_void_stub },
    { "glCompressedTexSubImage2D", (PROC)gcl_gl_res_void_stub },
    { "glCompressedTexSubImage3D", (PROC)gcl_gl_res_void_stub },
    { "glCompressedTextureSubImage1D", (PROC)gcl_gl_res_void_stub },
    { "glCompressedTextureSubImage2D", (PROC)gcl_gl_res_void_stub },
    { "glCompressedTextureSubImage3D", (PROC)gcl_gl_res_void_stub },
    { "glCopyBufferSubData", (PROC)gcl_gl_res_void_stub },
    { "glCopyImageSubData", (PROC)gcl_gl_res_void_stub },
    { "glCopyNamedBufferSubData", (PROC)gcl_gl_res_void_stub },
    { "glCopyTexSubImage3D", (PROC)gcl_gl_res_void_stub },
    { "glCopyTextureSubImage1D", (PROC)gcl_gl_res_void_stub },
    { "glCopyTextureSubImage2D", (PROC)gcl_gl_res_void_stub },
    { "glCopyTextureSubImage3D", (PROC)gcl_gl_res_void_stub },
    { "glCreateFramebuffers", (PROC)glGenFramebuffers },
    { "glCreateProgramPipelines", (PROC)gcl_gl_res_gen_program_pipelines },
    { "glCreateQueries", (PROC)gcl_gl_res_create_queries },
    { "glCreateRenderbuffers", (PROC)glCreateRenderbuffers },
    { "glCreateSamplers", (PROC)gcl_gl_res_gen_samplers },
    { "glCreateShaderProgramv", (PROC)gcl_gl_res_create_shader_programv },
    { "glCreateTransformFeedbacks", (PROC)gcl_gl_res_gen_transform_feedbacks },
    { "glCreateVertexArrays", (PROC)glGenVertexArrays },
    { "glDebugMessageCallback", (PROC)gcl_gl_res_void_stub },
    { "glDebugMessageControl", (PROC)gcl_gl_res_void_stub },
    { "glDebugMessageInsert", (PROC)gcl_gl_res_void_stub },
    { "glDeleteProgramPipelines", (PROC)gcl_gl_res_void_stub },
    { "glDeleteQueries", (PROC)gcl_gl_res_void_stub },
    { "glDeleteSamplers", (PROC)gcl_gl_res_void_stub },
    { "glDeleteSync", (PROC)gcl_gl_res_void_stub },
    { "glDeleteTransformFeedbacks", (PROC)gcl_gl_res_void_stub },
    { "glDepthRangeArrayv", (PROC)gcl_gl_res_void_stub },
    { "glDepthRangeIndexed", (PROC)gcl_gl_res_void_stub },
    { "glDepthRangef", (PROC)gcl_gl_res_void_stub },
    { "glDisableVertexArrayAttrib", (PROC)gcl_gl_res_void_stub },
    { "glDisableVertexAttribArray", (PROC)gcl_gl_res_void_stub },
    { "glDisablei", (PROC)gcl_gl_res_void_stub },
    { "glDispatchComputeIndirect", (PROC)gcl_gl_res_void_stub },
    { "glDrawArraysIndirect", (PROC)gcl_gl_res_draw_stub },
    { "glDrawArraysInstanced", (PROC)gcl_gl_res_draw_stub },
    { "glDrawArraysInstancedBaseInstance", (PROC)gcl_gl_res_draw_stub },
    { "glDrawBuffers", (PROC)gcl_gl_res_void_stub },
    { "glDrawElementsBaseVertex", (PROC)gcl_gl_res_draw_stub },
    { "glDrawElementsIndirect", (PROC)gcl_gl_res_draw_stub },
    { "glDrawElementsInstanced", (PROC)gcl_gl_res_draw_stub },
    { "glDrawElementsInstancedBaseInstance", (PROC)gcl_gl_res_draw_stub },
    { "glDrawElementsInstancedBaseVertex", (PROC)gcl_gl_res_draw_stub },
    { "glDrawElementsInstancedBaseVertexBaseInstance", (PROC)gcl_gl_res_draw_stub },
    { "glDrawRangeElements", (PROC)gcl_gl_res_draw_stub },
    { "glDrawRangeElementsBaseVertex", (PROC)gcl_gl_res_draw_stub },
    { "glDrawTransformFeedback", (PROC)gcl_gl_res_draw_stub },
    { "glDrawTransformFeedbackInstanced", (PROC)gcl_gl_res_draw_stub },
    { "glDrawTransformFeedbackStream", (PROC)gcl_gl_res_draw_stub },
    { "glDrawTransformFeedbackStreamInstanced", (PROC)gcl_gl_res_draw_stub },
    { "glEnableVertexArrayAttrib", (PROC)gcl_gl_res_void_stub },
    { "glEnableVertexAttribArray", (PROC)gcl_gl_res_void_stub },
    { "glEnablei", (PROC)gcl_gl_res_void_stub },
    { "glEndConditionalRender", (PROC)gcl_gl_res_void_stub },
    { "glEndQuery", (PROC)gcl_gl_res_void_stub },
    { "glEndQueryIndexed", (PROC)gcl_gl_res_void_stub },
    { "glEndTransformFeedback", (PROC)gcl_gl_res_void_stub },
    { "glFenceSync", (PROC)gcl_gl_res_fence_sync },
    { "glFlushMappedBufferRange", (PROC)gcl_gl_res_void_stub },
    { "glFlushMappedNamedBufferRange", (PROC)gcl_gl_res_void_stub },
    { "glFramebufferParameteri", (PROC)gcl_gl_res_void_stub },
    { "glFramebufferTexture", (PROC)gcl_gl_res_void_stub },
    { "glFramebufferTexture1D", (PROC)gcl_gl_res_void_stub },
    { "glFramebufferTexture3D", (PROC)gcl_gl_res_void_stub },
    { "glFramebufferTextureLayer", (PROC)gcl_gl_res_void_stub },
    { "glGenProgramPipelines", (PROC)gcl_gl_res_gen_program_pipelines },
    { "glGenQueries", (PROC)gcl_gl_res_gen_queries },
    { "glGenSamplers", (PROC)gcl_gl_res_gen_samplers },
    { "glGenTransformFeedbacks", (PROC)gcl_gl_res_gen_transform_feedbacks },
    { "glGenerateMipmap", (PROC)gcl_gl_res_void_stub },
    { "glGenerateTextureMipmap", (PROC)gcl_gl_res_void_stub },
    { "glGetActiveAtomicCounterBufferiv", (PROC)gcl_gl_res_out4_i32 },
    { "glGetActiveAttrib", (PROC)gcl_gl_res_get_active_var },
    { "glGetActiveSubroutineName", (PROC)gcl_gl_res_get_str_6arg },
    { "glGetActiveSubroutineUniformName", (PROC)gcl_gl_res_get_str_6arg },
    { "glGetActiveSubroutineUniformiv", (PROC)gcl_gl_res_out4_i32 },
    { "glGetActiveUniform", (PROC)gcl_gl_res_get_active_var },
    { "glGetActiveUniformBlockName", (PROC)gcl_gl_res_get_str_5arg },
    { "glGetActiveUniformBlockiv", (PROC)gcl_gl_res_out4_i32 },
    { "glGetActiveUniformName", (PROC)gcl_gl_res_get_str_5arg },
    { "glGetActiveUniformsiv", (PROC)gcl_gl_res_get_active_uniforms_iv },
    { "glGetAttachedShaders", (PROC)gcl_gl_res_get_attached_shaders },
    { "glGetAttribLocation", (PROC)gcl_gl_res_return_zero_i32 },
    { "glGetBooleani_v", (PROC)gcl_gl_res_get_booleani_v },
    { "glGetBufferParameteri64v", (PROC)gcl_gl_res_out3_i64 },
    { "glGetBufferParameteriv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetBufferPointerv", (PROC)gcl_gl_res_get_buf_pointerv },
    { "glGetCompressedTexImage", (PROC)gcl_gl_res_void_stub },
    { "glGetCompressedTextureImage", (PROC)gcl_gl_res_void_stub },
    { "glGetCompressedTextureSubImage", (PROC)gcl_gl_res_void_stub },
    { "glGetDebugMessageLog", (PROC)gcl_gl_res_return_zero_i32 },
    { "glGetDoublei_v", (PROC)gcl_gl_res_out3_f64 },
    { "glGetFloati_v", (PROC)gcl_gl_res_out3_f32 },
    { "glGetFragDataIndex", (PROC)gcl_gl_res_return_zero_i32 },
    { "glGetFragDataLocation", (PROC)gcl_gl_res_return_zero_i32 },
    { "glGetFramebufferAttachmentParameteriv", (PROC)gcl_gl_res_get_fbo_attach_param_iv },
    { "glGetFramebufferParameteriv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetGraphicsResetStatus", (PROC)gcl_gl_res_return_zero_i32 },
    { "glGetInteger64i_v", (PROC)gcl_gl_res_get_integer64i_v },
    { "glGetInteger64v", (PROC)gcl_gl_res_get_integer64v },
    { "glGetIntegeri_v", (PROC)gcl_gl_res_get_integeri_v },
    { "glGetInternalformati64v", (PROC)gcl_gl_res_get_internalformat_i64v },
    { "glGetInternalformativ", (PROC)gcl_gl_res_get_internalformat_iv },
    { "glGetMultisamplefv", (PROC)gcl_gl_res_out3_f32 },
    { "glGetNamedBufferParameteri64v", (PROC)gcl_gl_res_out3_i64 },
    { "glGetNamedBufferParameteriv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetNamedBufferPointerv", (PROC)gcl_gl_res_get_buf_pointerv },
    { "glGetNamedBufferSubData", (PROC)gcl_gl_res_get_named_buffer_sub_data },
    { "glGetNamedFramebufferAttachmentParameteriv", (PROC)gcl_gl_res_get_fbo_attach_param_iv },
    { "glGetNamedFramebufferParameteriv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetNamedRenderbufferParameteriv", (PROC)glGetNamedRenderbufferParameteriv },
    { "glGetObjectLabel", (PROC)gcl_gl_res_get_str_5arg },
    { "glGetObjectPtrLabel", (PROC)gcl_gl_res_get_str_4arg_ptr },
    { "glGetProgramBinary", (PROC)gcl_gl_res_get_program_binary },
    { "glGetProgramInterfaceiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetProgramPipelineInfoLog", (PROC)gcl_gl_res_get_str_4arg },
    { "glGetProgramPipelineiv", (PROC)gcl_gl_res_get_program_pipeline_iv },
    { "glGetProgramResourceIndex", (PROC)gcl_gl_res_return_zero_i32 },
    { "glGetProgramResourceLocation", (PROC)gcl_gl_res_return_zero_i32 },
    { "glGetProgramResourceLocationIndex", (PROC)gcl_gl_res_return_zero_i32 },
    { "glGetProgramResourceName", (PROC)gcl_gl_res_get_str_6arg },
    { "glGetProgramResourceiv", (PROC)gcl_gl_res_get_program_resource_iv },
    { "glGetProgramStageiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetQueryBufferObjecti64v", (PROC)gcl_gl_res_void_stub },
    { "glGetQueryBufferObjectiv", (PROC)gcl_gl_res_void_stub },
    { "glGetQueryBufferObjectui64v", (PROC)gcl_gl_res_void_stub },
    { "glGetQueryBufferObjectuiv", (PROC)gcl_gl_res_void_stub },
    { "glGetQueryIndexediv", (PROC)gcl_gl_res_get_query_indexed_iv },
    { "glGetQueryObjecti64v", (PROC)gcl_gl_res_get_query_obj_i64v },
    { "glGetQueryObjectiv", (PROC)gcl_gl_res_get_query_obj_iv },
    { "glGetQueryObjectui64v", (PROC)gcl_gl_res_get_query_obj_i64v },
    { "glGetQueryObjectuiv", (PROC)gcl_gl_res_get_query_obj_iv },
    { "glGetQueryiv", (PROC)gcl_gl_res_get_query_iv },
    { "glGetRenderbufferParameteriv", (PROC)glGetRenderbufferParameteriv },
    { "glGetSamplerParameterIiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetSamplerParameterIuiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetSamplerParameterfv", (PROC)gcl_gl_res_out3_f32 },
    { "glGetSamplerParameteriv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetShaderPrecisionFormat", (PROC)gcl_gl_res_get_shader_precision_format },
    { "glGetShaderSource", (PROC)gcl_gl_res_get_str_4arg },
    { "glGetSubroutineIndex", (PROC)gcl_gl_res_return_zero_i32 },
    { "glGetSubroutineUniformLocation", (PROC)gcl_gl_res_return_zero_i32 },
    { "glGetSynciv", (PROC)gcl_gl_res_get_synciv },
    { "glGetTexLevelParameterfv", (PROC)glGetTexLevelParameterfv },
    { "glGetTexLevelParameteriv", (PROC)glGetTexLevelParameteriv },
    { "glGetTexParameterIiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetTexParameterIuiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetTexParameterfv", (PROC)glGetTexParameterfv },
    { "glGetTexParameteriv", (PROC)glGetTexParameteriv },
    { "glGetTextureImage", (PROC)gcl_gl_res_get_texture_image },
    { "glGetTextureLevelParameterfv", (PROC)glGetTextureLevelParameterfv },
    { "glGetTextureLevelParameteriv", (PROC)glGetTextureLevelParameteriv },
    { "glGetTextureParameterIiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetTextureParameterIuiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetTextureParameterfv", (PROC)gcl_gl_res_get_texture_parameter_fv },
    { "glGetTextureParameteriv", (PROC)gcl_gl_res_get_texture_parameter_iv },
    { "glGetTextureSubImage", (PROC)gcl_gl_res_void_stub },
    { "glGetTransformFeedbackVarying", (PROC)gcl_gl_res_get_active_var },
    { "glGetTransformFeedbacki64_v", (PROC)gcl_gl_res_out4_i64 },
    { "glGetTransformFeedbacki_v", (PROC)gcl_gl_res_out4_i32 },
    { "glGetTransformFeedbackiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetUniformBlockIndex", (PROC)gcl_gl_res_return_zero_i32 },
    { "glGetUniformIndices", (PROC)gcl_gl_res_get_uniform_indices },
    { "glGetUniformLocation", (PROC)gcl_gl_res_return_zero_i32 },
    { "glGetUniformSubroutineuiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetUniformdv", (PROC)gcl_gl_res_out3_f64 },
    { "glGetUniformfv", (PROC)gcl_gl_res_out3_f32 },
    { "glGetUniformiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetUniformuiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetVertexArrayIndexed64iv", (PROC)gcl_gl_res_out4_i64 },
    { "glGetVertexArrayIndexediv", (PROC)gcl_gl_res_out4_i32 },
    { "glGetVertexArrayiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetVertexAttribIiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetVertexAttribIuiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetVertexAttribLdv", (PROC)gcl_gl_res_out3_f64 },
    { "glGetVertexAttribPointerv", (PROC)gcl_gl_res_get_null_pointerv },
    { "glGetVertexAttribdv", (PROC)gcl_gl_res_out3_f64 },
    { "glGetVertexAttribfv", (PROC)gcl_gl_res_out3_f32 },
    { "glGetVertexAttribiv", (PROC)gcl_gl_res_out3_i32 },
    { "glGetnCompressedTexImage", (PROC)gcl_gl_res_void_stub },
    { "glGetnTexImage", (PROC)gcl_gl_res_getn_tex_image },
    { "glGetnUniformdv", (PROC)gcl_gl_res_out4_f64 },
    { "glGetnUniformfv", (PROC)gcl_gl_res_out4_f32 },
    { "glGetnUniformiv", (PROC)gcl_gl_res_out4_i32 },
    { "glGetnUniformuiv", (PROC)gcl_gl_res_out4_i32 },
    { "glInvalidateBufferData", (PROC)gcl_gl_res_void_stub },
    { "glInvalidateBufferSubData", (PROC)gcl_gl_res_void_stub },
    { "glInvalidateFramebuffer", (PROC)gcl_gl_res_void_stub },
    { "glInvalidateNamedFramebufferData", (PROC)gcl_gl_res_void_stub },
    { "glInvalidateNamedFramebufferSubData", (PROC)gcl_gl_res_void_stub },
    { "glInvalidateSubFramebuffer", (PROC)gcl_gl_res_void_stub },
    { "glInvalidateTexImage", (PROC)gcl_gl_res_void_stub },
    { "glInvalidateTexSubImage", (PROC)gcl_gl_res_void_stub },
    { "glIsEnabledi", (PROC)gcl_gl_res_return_false },
    { "glIsProgramPipeline", (PROC)gcl_gl_res_is_nonzero_u32 },
    { "glIsQuery", (PROC)gcl_gl_res_is_nonzero_u32 },
    { "glIsSampler", (PROC)gcl_gl_res_is_nonzero_u32 },
    { "glIsSync", (PROC)gcl_gl_res_is_sync },
    { "glIsTransformFeedback", (PROC)gcl_gl_res_is_nonzero_u32 },
    { "glMapBuffer", (PROC)gcl_gl_res_map_buffer },
    { "glMapBufferRange", (PROC)gcl_gl_res_map_buffer_range },
    { "glMapNamedBuffer", (PROC)gcl_gl_res_map_named_buffer },
    { "glMapNamedBufferRange", (PROC)gcl_gl_res_map_named_buffer_range },
    { "glMemoryBarrierByRegion", (PROC)gcl_gl_res_void_stub },
    { "glMinSampleShading", (PROC)gcl_gl_res_void_stub },
    { "glMultiDrawArrays", (PROC)gcl_gl_res_draw_stub },
    { "glMultiDrawArraysIndirect", (PROC)gcl_gl_res_draw_stub },
    { "glMultiDrawElements", (PROC)gcl_gl_res_draw_stub },
    { "glMultiDrawElementsBaseVertex", (PROC)gcl_gl_res_draw_stub },
    { "glMultiDrawElementsIndirect", (PROC)gcl_gl_res_draw_stub },
    { "glNamedBufferData", (PROC)gcl_gl_res_named_buffer_data },
    { "glNamedBufferSubData", (PROC)gcl_gl_res_named_buffer_sub_data },
    { "glNamedFramebufferDrawBuffer", (PROC)gcl_gl_res_void_stub },
    { "glNamedFramebufferDrawBuffers", (PROC)gcl_gl_res_void_stub },
    { "glNamedFramebufferParameteri", (PROC)gcl_gl_res_void_stub },
    { "glNamedFramebufferReadBuffer", (PROC)gcl_gl_res_void_stub },
    { "glNamedFramebufferRenderbuffer", (PROC)gcl_gl_res_void_stub },
    { "glNamedFramebufferTexture", (PROC)gcl_gl_res_void_stub },
    { "glNamedFramebufferTextureLayer", (PROC)gcl_gl_res_void_stub },
    { "glNamedRenderbufferStorage", (PROC)glNamedRenderbufferStorage },
    { "glNamedRenderbufferStorageMultisample", (PROC)glNamedRenderbufferStorageMultisample },
    { "glObjectLabel", (PROC)gcl_gl_res_void_stub },
    { "glObjectPtrLabel", (PROC)gcl_gl_res_void_stub },
    { "glPatchParameterfv", (PROC)gcl_gl_res_void_stub },
    { "glPatchParameteri", (PROC)gcl_gl_res_void_stub },
    { "glPauseTransformFeedback", (PROC)gcl_gl_res_void_stub },
    { "glPointParameterf", (PROC)gcl_gl_res_void_stub },
    { "glPointParameterfv", (PROC)gcl_gl_res_void_stub },
    { "glPointParameteri", (PROC)gcl_gl_res_void_stub },
    { "glPointParameteriv", (PROC)gcl_gl_res_void_stub },
    { "glPopDebugGroup", (PROC)gcl_gl_res_void_stub },
    { "glPrimitiveRestartIndex", (PROC)gcl_gl_res_void_stub },
    { "glProgramBinary", (PROC)gcl_gl_res_void_stub },
    { "glProgramParameteri", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform1d", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform1dv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform1f", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform1fv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform1i", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform1iv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform1ui", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform1uiv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform2d", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform2dv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform2f", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform2fv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform2i", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform2iv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform2ui", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform2uiv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform3d", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform3dv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform3f", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform3fv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform3i", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform3iv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform3ui", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform3uiv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform4d", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform4dv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform4f", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform4fv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform4i", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform4iv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform4ui", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniform4uiv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix2dv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix2fv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix2x3dv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix2x3fv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix2x4dv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix2x4fv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix3dv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix3fv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix3x2dv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix3x2fv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix3x4dv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix3x4fv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix4dv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix4fv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix4x2dv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix4x2fv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix4x3dv", (PROC)gcl_gl_res_void_stub },
    { "glProgramUniformMatrix4x3fv", (PROC)gcl_gl_res_void_stub },
    { "glProvokingVertex", (PROC)gcl_gl_res_void_stub },
    { "glPushDebugGroup", (PROC)gcl_gl_res_void_stub },
    { "glQueryCounter", (PROC)gcl_gl_res_void_stub },
    { "glReadnPixels", (PROC)gcl_gl_res_readn_pixels },
    { "glReleaseShaderCompiler", (PROC)gcl_gl_res_void_stub },
    { "glResumeTransformFeedback", (PROC)gcl_gl_res_void_stub },
    { "glSampleCoverage", (PROC)gcl_gl_res_void_stub },
    { "glSampleMaski", (PROC)gcl_gl_res_void_stub },
    { "glSamplerParameterIiv", (PROC)gcl_gl_res_void_stub },
    { "glSamplerParameterIuiv", (PROC)gcl_gl_res_void_stub },
    { "glSamplerParameterf", (PROC)gcl_gl_res_void_stub },
    { "glSamplerParameterfv", (PROC)gcl_gl_res_void_stub },
    { "glSamplerParameteri", (PROC)gcl_gl_res_void_stub },
    { "glSamplerParameteriv", (PROC)gcl_gl_res_void_stub },
    { "glScissorArrayv", (PROC)gcl_gl_res_void_stub },
    { "glScissorIndexed", (PROC)gcl_gl_res_void_stub },
    { "glScissorIndexedv", (PROC)gcl_gl_res_void_stub },
    { "glShaderBinary", (PROC)gcl_gl_res_void_stub },
    { "glShaderStorageBlockBinding", (PROC)gcl_gl_res_void_stub },
    { "glStencilFuncSeparate", (PROC)gcl_gl_res_void_stub },
    { "glStencilMaskSeparate", (PROC)gcl_gl_res_void_stub },
    { "glStencilOpSeparate", (PROC)gcl_gl_res_void_stub },
    { "glTexBuffer", (PROC)gcl_gl_res_void_stub },
    { "glTexBufferRange", (PROC)gcl_gl_res_void_stub },
    { "glTexImage2DMultisample", (PROC)glTexImage2DMultisample },
    { "glTexImage3D", (PROC)glTexImage3D },
    { "glTexImage3DMultisample", (PROC)glTexImage3DMultisample },
    { "glTexParameterIiv", (PROC)gcl_gl_res_void_stub },
    { "glTexParameterIuiv", (PROC)gcl_gl_res_void_stub },
    { "glTexStorage1D", (PROC)glTexStorage1D },
    { "glTexStorage3D", (PROC)glTexStorage3D },
    { "glTexStorage3DMultisample", (PROC)glTexStorage3DMultisample },
    { "glTexSubImage3D", (PROC)gcl_gl_res_void_stub },
    { "glTextureBarrier", (PROC)gcl_gl_res_void_stub },
    { "glTextureBuffer", (PROC)gcl_gl_res_void_stub },
    { "glTextureBufferRange", (PROC)gcl_gl_res_void_stub },
    { "glTextureParameterIiv", (PROC)gcl_gl_res_void_stub },
    { "glTextureParameterIuiv", (PROC)gcl_gl_res_void_stub },
    { "glTextureParameterf", (PROC)gcl_gl_res_void_stub },
    { "glTextureParameterfv", (PROC)gcl_gl_res_void_stub },
    { "glTextureParameteri", (PROC)gcl_gl_res_void_stub },
    { "glTextureParameteriv", (PROC)gcl_gl_res_void_stub },
    { "glTextureStorage1D", (PROC)glTextureStorage1D },
    { "glTextureStorage2D", (PROC)glTextureStorage2D },
    { "glTextureStorage2DMultisample", (PROC)glTextureStorage2DMultisample },
    { "glTextureStorage3D", (PROC)glTextureStorage3D },
    { "glTextureStorage3DMultisample", (PROC)glTextureStorage3DMultisample },
    { "glTextureSubImage1D", (PROC)gcl_gl_res_void_stub },
    { "glTextureSubImage2D", (PROC)gcl_gl_res_texture_sub_image_2d },
    { "glTextureSubImage3D", (PROC)gcl_gl_res_void_stub },
    { "glTextureView", (PROC)gcl_gl_res_void_stub },
    { "glTransformFeedbackBufferBase", (PROC)gcl_gl_res_void_stub },
    { "glTransformFeedbackBufferRange", (PROC)gcl_gl_res_void_stub },
    { "glTransformFeedbackVaryings", (PROC)gcl_gl_res_void_stub },
    { "glUniform1d", (PROC)gcl_gl_res_void_stub },
    { "glUniform1dv", (PROC)gcl_gl_res_void_stub },
    { "glUniform1f", (PROC)gcl_gl_res_void_stub },
    { "glUniform1fv", (PROC)gcl_gl_res_void_stub },
    { "glUniform1i", (PROC)gcl_gl_res_void_stub },
    { "glUniform1iv", (PROC)gcl_gl_res_void_stub },
    { "glUniform1ui", (PROC)gcl_gl_res_void_stub },
    { "glUniform1uiv", (PROC)gcl_gl_res_void_stub },
    { "glUniform2d", (PROC)gcl_gl_res_void_stub },
    { "glUniform2dv", (PROC)gcl_gl_res_void_stub },
    { "glUniform2f", (PROC)gcl_gl_res_void_stub },
    { "glUniform2fv", (PROC)gcl_gl_res_void_stub },
    { "glUniform2i", (PROC)gcl_gl_res_void_stub },
    { "glUniform2iv", (PROC)gcl_gl_res_void_stub },
    { "glUniform2ui", (PROC)gcl_gl_res_void_stub },
    { "glUniform2uiv", (PROC)gcl_gl_res_void_stub },
    { "glUniform3d", (PROC)gcl_gl_res_void_stub },
    { "glUniform3dv", (PROC)gcl_gl_res_void_stub },
    { "glUniform3f", (PROC)gcl_gl_res_void_stub },
    { "glUniform3fv", (PROC)gcl_gl_res_void_stub },
    { "glUniform3i", (PROC)gcl_gl_res_void_stub },
    { "glUniform3iv", (PROC)gcl_gl_res_void_stub },
    { "glUniform3ui", (PROC)gcl_gl_res_void_stub },
    { "glUniform3uiv", (PROC)gcl_gl_res_void_stub },
    { "glUniform4d", (PROC)gcl_gl_res_void_stub },
    { "glUniform4dv", (PROC)gcl_gl_res_void_stub },
    { "glUniform4f", (PROC)gcl_gl_res_void_stub },
    { "glUniform4fv", (PROC)gcl_gl_res_void_stub },
    { "glUniform4i", (PROC)gcl_gl_res_void_stub },
    { "glUniform4iv", (PROC)gcl_gl_res_void_stub },
    { "glUniform4ui", (PROC)gcl_gl_res_void_stub },
    { "glUniform4uiv", (PROC)gcl_gl_res_void_stub },
    { "glUniformBlockBinding", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix2dv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix2fv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix2x3dv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix2x3fv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix2x4dv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix2x4fv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix3dv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix3fv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix3x2dv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix3x2fv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix3x4dv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix3x4fv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix4dv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix4fv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix4x2dv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix4x2fv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix4x3dv", (PROC)gcl_gl_res_void_stub },
    { "glUniformMatrix4x3fv", (PROC)gcl_gl_res_void_stub },
    { "glUniformSubroutinesuiv", (PROC)gcl_gl_res_void_stub },
    { "glUnmapBuffer", (PROC)gcl_gl_res_unmap_buffer },
    { "glUnmapNamedBuffer", (PROC)gcl_gl_res_unmap_buffer },
    { "glUseProgramStages", (PROC)gcl_gl_res_void_stub },
    { "glValidateProgram", (PROC)gcl_gl_res_void_stub },
    { "glValidateProgramPipeline", (PROC)gcl_gl_res_void_stub },
    { "glVertexArrayAttribBinding", (PROC)gcl_gl_res_void_stub },
    { "glVertexArrayAttribFormat", (PROC)gcl_gl_res_void_stub },
    { "glVertexArrayAttribIFormat", (PROC)gcl_gl_res_void_stub },
    { "glVertexArrayAttribLFormat", (PROC)gcl_gl_res_void_stub },
    { "glVertexArrayBindingDivisor", (PROC)gcl_gl_res_void_stub },
    { "glVertexArrayElementBuffer", (PROC)gcl_gl_res_void_stub },
    { "glVertexArrayVertexBuffer", (PROC)gcl_gl_res_void_stub },
    { "glVertexArrayVertexBuffers", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib1d", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib1dv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib1f", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib1fv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib1s", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib1sv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib2d", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib2dv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib2f", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib2fv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib2s", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib2sv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib3d", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib3dv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib3f", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib3fv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib3s", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib3sv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4Nbv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4Niv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4Nsv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4Nub", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4Nubv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4Nuiv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4Nusv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4bv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4d", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4dv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4f", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4fv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4iv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4s", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4sv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4ubv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4uiv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttrib4usv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribBinding", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribDivisor", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribFormat", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI1i", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI1iv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI1ui", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI1uiv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI2i", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI2iv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI2ui", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI2uiv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI3i", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI3iv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI3ui", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI3uiv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI4bv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI4i", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI4iv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI4sv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI4ubv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI4ui", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI4uiv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribI4usv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribIFormat", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribIPointer", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribL1d", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribL1dv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribL2d", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribL2dv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribL3d", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribL3dv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribL4d", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribL4dv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribLFormat", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribLPointer", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribP1ui", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribP1uiv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribP2ui", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribP2uiv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribP3ui", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribP3uiv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribP4ui", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribP4uiv", (PROC)gcl_gl_res_void_stub },
    { "glVertexAttribPointer", (PROC)gcl_gl_res_void_stub },
    { "glVertexBindingDivisor", (PROC)gcl_gl_res_void_stub },
    { "glViewportArrayv", (PROC)gcl_gl_res_void_stub },
    { "glViewportIndexedf", (PROC)gcl_gl_res_void_stub },
    { "glViewportIndexedfv", (PROC)gcl_gl_res_void_stub },
    { "glWaitSync", (PROC)gcl_gl_res_void_stub },
};

static PROC gcl_gl_lookup_resolve_proc(const char *name) {
    if (name == NULL) {
        return NULL;
    }
    size_t lo = 0;
    size_t hi = sizeof(g_resolve_gl_procs) / sizeof(g_resolve_gl_procs[0]);
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        int cmp = strcmp(name, g_resolve_gl_procs[mid].name);
        if (cmp == 0) {
            return g_resolve_gl_procs[mid].fn;
        }
        if (cmp < 0) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    return NULL;
}
/* ---- Dispatch Table for DrvGetProcAddress (must match GlProcId order) ---- */
static const PROC g_ext_procs[81] = {
    (PROC)wglCreateContextAttribsARB,
    (PROC)wglChoosePixelFormatARB,
    (PROC)wglGetPixelFormatAttribivARB,
    (PROC)wglGetExtensionsStringARB,
    (PROC)wglSwapIntervalEXT,
    (PROC)glGetString,
    (PROC)glGetStringi,
    (PROC)glGetIntegerv,
    (PROC)glGetError,
    (PROC)glGenVertexArrays,
    (PROC)glBindVertexArray,
    (PROC)glDeleteVertexArrays,
    (PROC)glIsVertexArray,
    (PROC)glGenBuffers,
    (PROC)glBindBuffer,
    (PROC)glBufferData,
    (PROC)glBufferStorage,
    (PROC)glCreateBuffers,
    (PROC)glNamedBufferStorage,
    (PROC)glDeleteBuffers,
    (PROC)glIsBuffer,
    (PROC)glGenTextures,
    (PROC)glBindTexture,
    (PROC)glTexImage2D,
    (PROC)glTexStorage2D,
    (PROC)glTexStorage2DMultisample,
    (PROC)glCreateTextures,
    (PROC)glDeleteTextures,
    (PROC)glIsTexture,
    (PROC)glGenFramebuffers,
    (PROC)glBindFramebuffer,
    (PROC)glFramebufferTexture2D,
    (PROC)glFramebufferRenderbuffer,
    (PROC)glCheckFramebufferStatus,
    (PROC)glDeleteFramebuffers,
    (PROC)glIsFramebuffer,
    (PROC)glGenRenderbuffers,
    (PROC)glBindRenderbuffer,
    (PROC)glRenderbufferStorage,
    (PROC)glRenderbufferStorageMultisample,
    (PROC)glDeleteRenderbuffers,
    (PROC)glIsRenderbuffer,
    (PROC)glCreateShader,
    (PROC)glShaderSource,
    (PROC)glCompileShader,
    (PROC)glGetShaderiv,
    (PROC)glGetShaderInfoLog,
    (PROC)glDeleteShader,
    (PROC)glIsShader,
    (PROC)glCreateProgram,
    (PROC)glAttachShader,
    (PROC)glDetachShader,
    (PROC)glLinkProgram,
    (PROC)glGetProgramiv,
    (PROC)glGetProgramInfoLog,
    (PROC)glUseProgram,
    (PROC)glDeleteProgram,
    (PROC)glIsProgram,
    (PROC)glViewport,
    (PROC)glClearColor,
    (PROC)glClearDepth,
    (PROC)glClear,
    (PROC)glDrawArrays,
    (PROC)glDrawElements,
    (PROC)glDispatchCompute,
    (PROC)glMemoryBarrier,
    (PROC)glFlush,
    (PROC)glFinish,
    (PROC)glBufferSubData,
    (PROC)glGetBufferSubData,
    (PROC)glTexSubImage2D,
    (PROC)glCreateMemoryObjectsEXT,
    (PROC)glDeleteMemoryObjectsEXT,
    (PROC)glImportMemoryWin32HandleEXT,
    (PROC)glBufferStorageMemEXT,
    (PROC)glTexStorageMem2DEXT,
    (PROC)glIsMemoryObjectEXT,
    (PROC)glBindBufferBase,
    (PROC)glGetTexImage,
    (PROC)glReadPixels,
    (PROC)glBlitFramebuffer,
};

static GLCLTPROCTABLE g_gl_proc_table;
static int g_gl_proc_table_init = 0;

static void APIENTRY gcl_gl_noop_stub(void) {
}

static void init_gl_proc_table(void) {
    if (g_gl_proc_table_init) {
        return;
    }
    g_gl_proc_table.cEntries = 336;
    for (int i = 0; i < 336; ++i) {
        g_gl_proc_table.glDispatchTable[i] = (PROC)gcl_gl_noop_stub;
    }
    /* Standard Windows 11 opengl32.dll GL 1.1 dispatch table indices (verified against System32\opengl32.dll) */
    g_gl_proc_table.glDispatchTable[183] = (PROC)glTexImage2D;
    g_gl_proc_table.glDispatchTable[203] = (PROC)glClear;
    g_gl_proc_table.glDispatchTable[206] = (PROC)glClearColor;
    g_gl_proc_table.glDispatchTable[208] = (PROC)glClearDepth;
    g_gl_proc_table.glDispatchTable[216] = (PROC)glFinish;
    g_gl_proc_table.glDispatchTable[217] = (PROC)glFlush;
    g_gl_proc_table.glDispatchTable[256] = (PROC)glReadPixels;
    g_gl_proc_table.glDispatchTable[261] = (PROC)glGetError;
    g_gl_proc_table.glDispatchTable[263] = (PROC)glGetIntegerv;
    g_gl_proc_table.glDispatchTable[275] = (PROC)glGetString;
    g_gl_proc_table.glDispatchTable[281] = (PROC)glGetTexImage;
    g_gl_proc_table.glDispatchTable[282] = (PROC)glGetTexParameterfv;
    g_gl_proc_table.glDispatchTable[283] = (PROC)glGetTexParameteriv;
    g_gl_proc_table.glDispatchTable[284] = (PROC)glGetTexLevelParameterfv;
    g_gl_proc_table.glDispatchTable[285] = (PROC)glGetTexLevelParameteriv;
    g_gl_proc_table.glDispatchTable[305] = (PROC)glViewport;
    g_gl_proc_table.glDispatchTable[307] = (PROC)glBindTexture;
    g_gl_proc_table.glDispatchTable[310] = (PROC)glDrawArrays;
    g_gl_proc_table.glDispatchTable[311] = (PROC)glDrawElements;
    g_gl_proc_table.glDispatchTable[327] = (PROC)glDeleteTextures;
    g_gl_proc_table.glDispatchTable[328] = (PROC)glGenTextures;
    g_gl_proc_table.glDispatchTable[330] = (PROC)glIsTexture;
    g_gl_proc_table.glDispatchTable[333] = (PROC)glTexSubImage2D;
    g_gl_proc_table_init = 1;
}

/* ---- Windows OpenGL ICD Entrypoints (Drv*) ---- */

static PROC g_icd_callbacks[16];
static INT  g_icd_callback_count = 0;

BOOL WINAPI DrvValidateVersion(ULONG ulVersion) {
    /* Accept Windows opengl32.dll WDDM ICD versions (0x1000 / 0x10000 / 0x00040005) and legacy 1/2 */
    if (ulVersion == 0x00001000u || ulVersion == 0x00010000u || ulVersion == 0x00040005u) {
        return TRUE;
    }
    return gcl_gl_validate_version((uint32_t)ulVersion) ? TRUE : FALSE;
}

VOID WINAPI DrvSetCallbackProcs(INT nProcs, PROC *pProcs) {
    if (nProcs <= 0 || pProcs == NULL) {
        g_icd_callback_count = 0;
        return;
    }
    INT count = nProcs > 16 ? 16 : nProcs;
    for (INT i = 0; i < count; ++i) {
        g_icd_callbacks[i] = pProcs[i];
    }
    g_icd_callback_count = count;
}

DHGLRC WINAPI DrvCreateContext(HDC hdc) {
    ensure_gl_cuda_probed();
    return (DHGLRC)gcl_gl_create_context((uint64_t)(uintptr_t)hdc);
}

DHGLRC WINAPI DrvCreateLayerContext(HDC hdc, int iLayerPlane) {
    ensure_gl_cuda_probed();
    return (DHGLRC)gcl_gl_create_layer_context((uint64_t)(uintptr_t)hdc, iLayerPlane);
}

BOOL WINAPI DrvDeleteContext(DHGLRC dhglrc) {
    uint64_t h = (uint64_t)dhglrc;
    if (h != 0) {
        AcquireSRWLockExclusive(&g_gl_buf_lock);
        for (int i = 0; i < GCL_GL_MAX_CTX_BINDINGS; ++i) {
            if (g_gl_ctx_bindings[i].in_use && g_gl_ctx_bindings[i].dhglrc == h) {
                memset(&g_gl_ctx_bindings[i], 0, sizeof(g_gl_ctx_bindings[i]));
                break;
            }
        }
        ReleaseSRWLockExclusive(&g_gl_buf_lock);
        if (g_tls_dhglrc == h) {
            g_tls_dhglrc = 0;
        }
    }
    return gcl_gl_delete_context(h) ? TRUE : FALSE;
}

PGLCLTPROCTABLE WINAPI DrvSetContext(HDC hdc, DHGLRC dhglrc, PFN_SETPROCTABLE pfnSetProcTable) {
    init_gl_proc_table();
    if (!gcl_gl_set_context((uint64_t)(uintptr_t)hdc, (uint64_t)dhglrc)) {
        return NULL;
    }
    if (dhglrc == 0) {
        g_tls_dhglrc = 0;
        return NULL;
    }
    g_tls_dhglrc = (uint64_t)dhglrc;
    AcquireSRWLockExclusive(&g_gl_buf_lock);
    (void)gl_ctx_bindings_get_or_create_locked((uint64_t)dhglrc);
    ReleaseSRWLockExclusive(&g_gl_buf_lock);
    if (pfnSetProcTable != NULL) {
        pfnSetProcTable(&g_gl_proc_table);
    }
    return &g_gl_proc_table;
}

BOOL WINAPI DrvReleaseContext(DHGLRC dhglrc) {
    if (dhglrc == 0 || g_tls_dhglrc == (uint64_t)dhglrc) {
        g_tls_dhglrc = 0;
    }
    return gcl_gl_release_context((uint64_t)dhglrc) ? TRUE : FALSE;
}

LONG WINAPI DrvDescribePixelFormat(HDC hdc, INT iPixelFormat, ULONG cjpfd, PIXELFORMATDESCRIPTOR *ppfd) {
    (void)hdc;
    return (LONG)gcl_gl_describe_pixel_format((int32_t)iPixelFormat, (uint32_t)cjpfd, ppfd);
}

BOOL WINAPI DrvSetPixelFormat(HDC hdc, LONG iPixelFormat) {
    return gcl_gl_set_pixel_format((uint64_t)(uintptr_t)hdc, (int32_t)iPixelFormat) ? TRUE : FALSE;
}

BOOL WINAPI DrvSwapBuffers(HDC hdc) {
    return gcl_gl_swap_buffers((uint64_t)(uintptr_t)hdc) ? TRUE : FALSE;
}

PROC WINAPI DrvGetProcAddress(LPCSTR lpszProc) {
    if (lpszProc == NULL) {
        return NULL;
    }
    if (strcmp(lpszProc, "wglCreateContextAttribsARB") == 0)   return (PROC)wglCreateContextAttribsARB;
    if (strcmp(lpszProc, "wglGetExtensionsStringARB") == 0)    return (PROC)wglGetExtensionsStringARB;
    if (strcmp(lpszProc, "wglGetExtensionsStringEXT") == 0)    return (PROC)wglGetExtensionsStringEXT;
    if (strcmp(lpszProc, "wglChoosePixelFormatARB") == 0)      return (PROC)wglChoosePixelFormatARB;
    if (strcmp(lpszProc, "wglGetPixelFormatAttribivARB") == 0) return (PROC)wglGetPixelFormatAttribivARB;
    if (strcmp(lpszProc, "wglGetPixelFormatAttribfvARB") == 0) return (PROC)wglGetPixelFormatAttribfvARB;
    if (strcmp(lpszProc, "wglSwapIntervalEXT") == 0)           return (PROC)wglSwapIntervalEXT;
    if (strcmp(lpszProc, "wglGetSwapIntervalEXT") == 0)        return (PROC)wglGetSwapIntervalEXT;
    if (strcmp(lpszProc, "wglCreatePbufferARB") == 0)          return (PROC)wglCreatePbufferARB;
    if (strcmp(lpszProc, "wglGetPbufferDCARB") == 0)           return (PROC)wglGetPbufferDCARB;
    if (strcmp(lpszProc, "wglReleasePbufferDCARB") == 0)       return (PROC)wglReleasePbufferDCARB;
    if (strcmp(lpszProc, "wglDestroyPbufferARB") == 0)         return (PROC)wglDestroyPbufferARB;
    if (strcmp(lpszProc, "wglQueryPbufferARB") == 0)           return (PROC)wglQueryPbufferARB;
    int32_t id = gcl_gl_lookup_proc_id(lpszProc);
    if (id >= 0 && id < 81) {
        return g_ext_procs[id];
    }
    return gcl_gl_lookup_resolve_proc(lpszProc);
}

BOOL WINAPI DrvCopyContext(DHGLRC dhglrcSrc, DHGLRC dhglrcDst, UINT mask) {
    return gcl_gl_copy_context((uint64_t)dhglrcSrc, (uint64_t)dhglrcDst, (uint32_t)mask) ? TRUE : FALSE;
}

BOOL WINAPI DrvShareLists(DHGLRC dhglrc1, DHGLRC dhglrc2) {
    return gcl_gl_share_lists((uint64_t)dhglrc1, (uint64_t)dhglrc2) ? TRUE : FALSE;
}

BOOL WINAPI DrvPresentBuffers(HDC hdc, PVOID pPresentData) {
    (void)pPresentData;
    return DrvSwapBuffers(hdc);
}

BOOL WINAPI DrvSwapLayerBuffers(HDC hdc, UINT fuPlanes) {
    (void)fuPlanes;
    return DrvSwapBuffers(hdc);
}

BOOL WINAPI DrvDescribeLayerPlane(HDC hdc, INT iPixelFormat, INT iLayerPlane, UINT nBytes, LPLAYERPLANEDESCRIPTOR plpd) {
    (void)hdc;
    (void)iPixelFormat;
    (void)iLayerPlane;
    (void)nBytes;
    (void)plpd;
    return FALSE;
}

BOOL WINAPI DllMain(HINSTANCE hinstDLL, DWORD fdwReason, LPVOID lpReserved) {
    (void)lpReserved;
    if (fdwReason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(hinstDLL);
        init_gl_proc_table();
    }
    return TRUE;
}
