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
extern int32_t  gcl_gl_wgl_choose_pixel_format_arb(const int32_t *piAttribIList, uint32_t nMaxFormats, int32_t *piFormats, uint32_t *nNumFormats);
extern int32_t  gcl_gl_wgl_get_pixel_format_attrib_iv(int32_t iPixelFormat, uint32_t nAttributes, const int32_t *piAttributes, int32_t *piValues);
extern int32_t  gcl_gl_wgl_get_pixel_format_attrib_fv(int32_t iPixelFormat, uint32_t nAttributes, const int32_t *piAttributes, float *pfValues);
extern const char *gcl_gl_get_wgl_extensions_string(void);
extern int32_t  gcl_gl_swap_interval_ext(int32_t interval);

extern void    *gcl_gl_lookup_resolve_proc_rs(const char *name_cstr, int32_t *out_c_id);
extern void     gcl_gl_ctx_bindings_ensure(uint64_t dhglrc);
extern void     gcl_gl_ctx_bindings_delete(uint64_t dhglrc);
extern void     gcl_gl_get_integerv_ctx(uint64_t dhglrc, GLenum pname, GLint *data);
extern void     gcl_gl_gen_textures_meta(GLsizei n, GLuint *textures);
extern void     gcl_gl_create_textures_meta(GLenum target, GLsizei n, GLuint *textures);
extern void     gcl_gl_active_texture_ctx(uint64_t dhglrc, GLenum texture);
extern void     gcl_gl_bind_texture_ctx(uint64_t dhglrc, GLenum target, GLuint texture);
extern void     gcl_gl_bind_texture_unit_ctx(uint64_t dhglrc, GLuint unit, GLuint texture);
extern void     gcl_gl_bind_textures_ctx(uint64_t dhglrc, GLuint first, GLsizei count, const GLuint *textures);
extern void     gcl_gl_delete_textures_meta(GLsizei n, const GLuint *textures);
extern GLboolean gcl_gl_is_texture_meta(GLuint texture);
extern GLuint   gcl_gl_tex_image_2d_ctx(uint64_t dhglrc, GLenum target, GLint level, GLint internalformat, GLsizei width, GLsizei height, GLint border, GLenum format, GLenum pixel_type);
extern GLuint   gcl_gl_tex_sub_image_2d_ctx(uint64_t dhglrc, GLenum target, GLint level, GLint xoffset, GLint yoffset, GLsizei width, GLsizei height, GLenum format, GLenum pixel_type);
extern GLuint   gcl_gl_get_tex_image_ctx(uint64_t dhglrc, GLenum target, GLint level, GLenum format, GLenum pixel_type);
extern GLuint   gcl_gl_tex_storage_2d_ctx(uint64_t dhglrc, GLenum target, GLsizei levels, GLenum internalformat, GLsizei width, GLsizei height, uint32_t *out_bpp);
extern void     gcl_gl_tex_define_nd_ctx(uint64_t dhglrc, GLenum target, GLint level, GLenum internalformat, GLsizei width, GLsizei height, GLsizei depth, GLsizei levels_override, GLsizei samples, uint8_t immutable, uint8_t fixed_sample_locations, uint8_t allow_cube_faces, uint8_t sync_ms_2d);
extern uint32_t gcl_gl_texture_storage_dsa(GLuint texture, GLenum default_target, GLsizei levels, GLsizei samples, GLenum internalformat, GLsizei width, GLsizei height, GLsizei depth, uint8_t fixed_sample_locations);
extern void     gcl_gl_tex_storage_mem_2d_ext_ctx(uint64_t dhglrc, GLenum target, GLsizei levels, GLenum internalformat, GLsizei width, GLsizei height, GLuint memory, uint64_t offset);
extern void     gcl_gl_get_tex_parameter_iv_ctx(uint64_t dhglrc, GLenum target, GLenum pname, GLint *params);
extern void     gcl_gl_get_tex_level_parameter_iv_ctx(uint64_t dhglrc, GLenum target, GLint level, GLenum pname, GLint *params);
extern void     gcl_gl_get_texture_level_parameter_iv_dsa(GLuint texture, GLint level, GLenum pname, GLint *params);
extern void     gcl_gl_gen_renderbuffers_meta(GLsizei n, GLuint *renderbuffers, uint8_t mark_bound);
extern void     gcl_gl_bind_renderbuffer_ctx(uint64_t dhglrc, GLenum target, GLuint renderbuffer);
extern void     gcl_gl_renderbuffer_storage_ctx(uint64_t dhglrc, GLenum target, GLsizei samples, GLenum internalformat, GLsizei width, GLsizei height);
extern void     gcl_gl_named_renderbuffer_storage_dsa(GLuint renderbuffer, GLsizei samples, GLenum internalformat, GLsizei width, GLsizei height);
extern void     gcl_gl_get_renderbuffer_parameter_iv_ctx(uint64_t dhglrc, GLenum target, GLenum pname, GLint *params);
extern void     gcl_gl_get_named_renderbuffer_parameter_iv_dsa(GLuint renderbuffer, GLenum pname, GLint *params);
extern void     gcl_gl_delete_renderbuffers_meta(GLsizei n, const GLuint *renderbuffers);
extern GLboolean gcl_gl_is_renderbuffer_meta(GLuint renderbuffer);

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

static GclGlCudaState    g_gl_cuda;
static GclGlBufBacking   g_gl_bufs[GCL_GL_MAX_BACKINGS];
static GclGlTexBacking   g_gl_texs[GCL_GL_MAX_BACKINGS];
static GclGlShaderSrc    g_gl_shaders[GCL_GL_MAX_SHADERS];
static GclGlComputeProg  g_gl_progs[GCL_GL_MAX_PROGRAMS];
static GclGlDefaultFb    g_gl_default_fb;
static __declspec(thread) uint64_t g_tls_dhglrc = 0;
static SRWLOCK           g_gl_buf_lock = SRWLOCK_INIT;
static INIT_ONCE         g_gl_cuda_probe_once = INIT_ONCE_STATIC_INIT;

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
    return gcl_gl_wgl_choose_pixel_format_arb(piAttribIList, nMaxFormats, piFormats, nNumFormats) ? TRUE : FALSE;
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
    return gcl_gl_wgl_get_pixel_format_attrib_iv(iPixelFormat, nAttributes, piAttributes, piValues) ? TRUE : FALSE;
}

BOOL WINAPI wglGetPixelFormatAttribfvARB(
    HDC hdc,
    int iPixelFormat,
    int iLayerPlane,
    UINT nAttributes,
    const int *piAttributes,
    FLOAT *pfValues
) {
    (void)hdc;
    (void)iLayerPlane;
    return gcl_gl_wgl_get_pixel_format_attrib_fv(iPixelFormat, nAttributes, piAttributes, pfValues) ? TRUE : FALSE;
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
    gcl_gl_get_integerv_ctx(g_tls_dhglrc, pname, data);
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
    gcl_gl_gen_textures_meta(n, textures);
}

void APIENTRY glCreateTextures(GLenum target, GLsizei n, GLuint *textures) {
    gcl_gl_create_textures_meta(target, n, textures);
}

void APIENTRY glActiveTexture(GLenum texture) {
    gcl_gl_active_texture_ctx(g_tls_dhglrc, texture);
}

void APIENTRY glBindTexture(GLenum target, GLuint texture) {
    gcl_gl_bind_texture_ctx(g_tls_dhglrc, target, texture);
}

void APIENTRY glBindTextureUnit(GLuint unit, GLuint texture) {
    gcl_gl_bind_texture_unit_ctx(g_tls_dhglrc, unit, texture);
}

void APIENTRY glBindTextures(GLuint first, GLsizei count, const GLuint *textures) {
    gcl_gl_bind_textures_ctx(g_tls_dhglrc, first, count, textures);
}

void APIENTRY glTexImage2D(
    GLenum target, GLint level, GLint internalformat,
    GLsizei width, GLsizei height, GLint border,
    GLenum format, GLenum type, const void *pixels
) {
    GLuint tid = gcl_gl_tex_image_2d_ctx(
        g_tls_dhglrc, target, level, internalformat, width, height, border, format, type
    );
    if (tid != 0) {
        gl_tex_alloc_backing(tid, width, height, format, type, pixels);
    }
}

void APIENTRY glTexSubImage2D(
    GLenum target, GLint level,
    GLint xoffset, GLint yoffset, GLsizei width, GLsizei height,
    GLenum format, GLenum type, const void *pixels
) {
    GLuint tid = gcl_gl_tex_sub_image_2d_ctx(
        g_tls_dhglrc, target, level, xoffset, yoffset, width, height, format, type
    );
    if (tid != 0 && pixels != NULL) {
        gl_tex_write_subimage(tid, xoffset, yoffset, width, height, pixels);
    }
}

void APIENTRY glGetTexImage(
    GLenum target, GLint level,
    GLenum format, GLenum type, void *pixels
) {
    GLuint tid = gcl_gl_get_tex_image_ctx(g_tls_dhglrc, target, level, format, type);
    if (tid != 0 && pixels != NULL) {
        gl_tex_read_image(tid, pixels);
    }
}

void APIENTRY glTexStorage2D(
    GLenum target, GLsizei levels, GLenum internalformat,
    GLsizei width, GLsizei height
) {
    uint32_t bpp = 4;
    GLuint tid = gcl_gl_tex_storage_2d_ctx(
        g_tls_dhglrc, target, levels, internalformat, width, height, &bpp
    );
    if (tid != 0) {
        gl_tex_alloc_backing_bpp(tid, width, height, bpp, NULL);
    }
}

void APIENTRY glTexStorage2DMultisample(
    GLenum target, GLsizei samples, GLenum internalformat,
    GLsizei width, GLsizei height, GLboolean fixedsamplelocations
) {
    gcl_gl_tex_define_nd_ctx(
        g_tls_dhglrc, target, 0, internalformat, width, height, 1, 1, samples, 1,
        fixedsamplelocations ? 1 : 0, 0, 1
    );
}

void APIENTRY glTexImage2DMultisample(
    GLenum target, GLsizei samples, GLenum internalformat,
    GLsizei width, GLsizei height, GLboolean fixedsamplelocations
) {
    gcl_gl_tex_define_nd_ctx(
        g_tls_dhglrc, target, 0, internalformat, width, height, 1, 1, samples, 0,
        fixedsamplelocations ? 1 : 0, 0, 0
    );
}

void APIENTRY glTexImage3D(
    GLenum target, GLint level, GLint internalformat,
    GLsizei width, GLsizei height, GLsizei depth, GLint border,
    GLenum format, GLenum type, const void *pixels
) {
    (void)format; (void)type; (void)pixels;
    if (border != 0) return;
    gcl_gl_tex_define_nd_ctx(
        g_tls_dhglrc, target, level, (GLenum)internalformat, width, height, depth, 0, 1, 0, 1, 0, 0
    );
}

void APIENTRY glTexImage3DMultisample(
    GLenum target, GLsizei samples, GLenum internalformat,
    GLsizei width, GLsizei height, GLsizei depth, GLboolean fixedsamplelocations
) {
    gcl_gl_tex_define_nd_ctx(
        g_tls_dhglrc, target, 0, internalformat, width, height, depth, 1, samples, 0,
        fixedsamplelocations ? 1 : 0, 0, 0
    );
}

void APIENTRY glTexStorage1D(GLenum target, GLsizei levels, GLenum internalformat, GLsizei width) {
    if (levels <= 0) return;
    gcl_gl_tex_define_nd_ctx(g_tls_dhglrc, target, 0, internalformat, width, 1, 1, levels, 1, 1, 1, 0, 0);
}

void APIENTRY glTexStorage3D(
    GLenum target, GLsizei levels, GLenum internalformat,
    GLsizei width, GLsizei height, GLsizei depth
) {
    if (levels <= 0) return;
    gcl_gl_tex_define_nd_ctx(g_tls_dhglrc, target, 0, internalformat, width, height, depth, levels, 1, 1, 1, 0, 0);
}

void APIENTRY glTexStorage3DMultisample(
    GLenum target, GLsizei samples, GLenum internalformat,
    GLsizei width, GLsizei height, GLsizei depth, GLboolean fixedsamplelocations
) {
    gcl_gl_tex_define_nd_ctx(
        g_tls_dhglrc, target, 0, internalformat, width, height, depth, 1, samples, 1,
        fixedsamplelocations ? 1 : 0, 0, 0
    );
}

void APIENTRY glTextureStorage1D(GLuint texture, GLsizei levels, GLenum internalformat, GLsizei width) {
    (void)gcl_gl_texture_storage_dsa(texture, 0x0DE0u, levels, 1, internalformat, width, 1, 1, 1);
}

void APIENTRY glTextureStorage2D(
    GLuint texture, GLsizei levels, GLenum internalformat,
    GLsizei width, GLsizei height
) {
    uint32_t bpp = gcl_gl_texture_storage_dsa(texture, 0x0DE1u, levels, 1, internalformat, width, height, 1, 1);
    if (bpp != 0) {
        gl_tex_alloc_backing_bpp(texture, width, height, bpp, NULL);
    }
}

void APIENTRY glTextureStorage2DMultisample(
    GLuint texture, GLsizei samples, GLenum internalformat,
    GLsizei width, GLsizei height, GLboolean fixedsamplelocations
) {
    (void)gcl_gl_texture_storage_dsa(
        texture, 0x9100u, 1, samples, internalformat, width, height, 1, fixedsamplelocations ? 1 : 0
    );
}

void APIENTRY glTextureStorage3D(
    GLuint texture, GLsizei levels, GLenum internalformat,
    GLsizei width, GLsizei height, GLsizei depth
) {
    (void)gcl_gl_texture_storage_dsa(texture, 0x806Fu, levels, 1, internalformat, width, height, depth, 1);
}

void APIENTRY glTextureStorage3DMultisample(
    GLuint texture, GLsizei samples, GLenum internalformat,
    GLsizei width, GLsizei height, GLsizei depth, GLboolean fixedsamplelocations
) {
    (void)gcl_gl_texture_storage_dsa(
        texture, 0x9102u, 1, samples, internalformat, width, height, depth, fixedsamplelocations ? 1 : 0
    );
}

static void APIENTRY gcl_gl_res_compressed_tex_image_2d(
    GLenum target, GLint level, GLenum internalformat,
    GLsizei width, GLsizei height, GLint border,
    GLsizei imageSize, const void *data
) {
    (void)imageSize; (void)data;
    if (border != 0) return;
    gcl_gl_tex_define_nd_ctx(g_tls_dhglrc, target, level, internalformat, width, height, 1, 0, 1, 0, 1, 1, 0);
}

static void APIENTRY gcl_gl_res_compressed_tex_image_3d(
    GLenum target, GLint level, GLenum internalformat,
    GLsizei width, GLsizei height, GLsizei depth, GLint border,
    GLsizei imageSize, const void *data
) {
    (void)imageSize; (void)data;
    if (border != 0) return;
    gcl_gl_tex_define_nd_ctx(g_tls_dhglrc, target, level, internalformat, width, height, depth, 0, 1, 0, 1, 0, 0);
}

void APIENTRY glGetTexParameteriv(GLenum target, GLenum pname, GLint *params) {
    gcl_gl_get_tex_parameter_iv_ctx(g_tls_dhglrc, target, pname, params);
}

void APIENTRY glGetTexParameterfv(GLenum target, GLenum pname, GLfloat *params) {
    if (params == NULL) return;
    GLint v = 0;
    gcl_gl_get_tex_parameter_iv_ctx(g_tls_dhglrc, target, pname, &v);
    *params = (GLfloat)v;
}

void APIENTRY glGetTexLevelParameteriv(GLenum target, GLint level, GLenum pname, GLint *params) {
    gcl_gl_get_tex_level_parameter_iv_ctx(g_tls_dhglrc, target, level, pname, params);
}

void APIENTRY glGetTexLevelParameterfv(GLenum target, GLint level, GLenum pname, GLfloat *params) {
    if (params == NULL) return;
    GLint v = 0;
    gcl_gl_get_tex_level_parameter_iv_ctx(g_tls_dhglrc, target, level, pname, &v);
    *params = (GLfloat)v;
}

void APIENTRY glGetTextureLevelParameteriv(GLuint texture, GLint level, GLenum pname, GLint *params) {
    gcl_gl_get_texture_level_parameter_iv_dsa(texture, level, pname, params);
}

void APIENTRY glGetTextureLevelParameterfv(GLuint texture, GLint level, GLenum pname, GLfloat *params) {
    if (params == NULL) return;
    GLint v = 0;
    gcl_gl_get_texture_level_parameter_iv_dsa(texture, level, pname, &v);
    *params = (GLfloat)v;
}

void APIENTRY glDeleteTextures(GLsizei n, const GLuint *textures) {
    gl_tex_delete_backings(n, textures);
    gcl_gl_delete_textures_meta(n, textures);
}

GLboolean APIENTRY glIsTexture(GLuint texture) {
    return gcl_gl_is_texture_meta(texture);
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
    gcl_gl_tex_storage_mem_2d_ext_ctx(
        g_tls_dhglrc, target, levels, internalFormat, width, height, memory, (uint64_t)offset
    );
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
    gcl_gl_gen_renderbuffers_meta(n, renderbuffers, 0);
}

void APIENTRY glCreateRenderbuffers(GLsizei n, GLuint *renderbuffers) {
    gcl_gl_gen_renderbuffers_meta(n, renderbuffers, 1);
}

void APIENTRY glBindRenderbuffer(GLenum target, GLuint renderbuffer) {
    gcl_gl_bind_renderbuffer_ctx(g_tls_dhglrc, target, renderbuffer);
}

void APIENTRY glRenderbufferStorage(
    GLenum target, GLenum internalformat, GLsizei width, GLsizei height
) {
    gcl_gl_renderbuffer_storage_ctx(g_tls_dhglrc, target, 1, internalformat, width, height);
}

void APIENTRY glRenderbufferStorageMultisample(
    GLenum target, GLsizei samples, GLenum internalformat, GLsizei width, GLsizei height
) {
    gcl_gl_renderbuffer_storage_ctx(g_tls_dhglrc, target, samples, internalformat, width, height);
}

void APIENTRY glNamedRenderbufferStorage(
    GLuint renderbuffer, GLenum internalformat, GLsizei width, GLsizei height
) {
    gcl_gl_named_renderbuffer_storage_dsa(renderbuffer, 1, internalformat, width, height);
}

void APIENTRY glNamedRenderbufferStorageMultisample(
    GLuint renderbuffer, GLsizei samples, GLenum internalformat, GLsizei width, GLsizei height
) {
    gcl_gl_named_renderbuffer_storage_dsa(renderbuffer, samples, internalformat, width, height);
}

void APIENTRY glGetRenderbufferParameteriv(GLenum target, GLenum pname, GLint *params) {
    gcl_gl_get_renderbuffer_parameter_iv_ctx(g_tls_dhglrc, target, pname, params);
}

void APIENTRY glGetNamedRenderbufferParameteriv(GLuint renderbuffer, GLenum pname, GLint *params) {
    gcl_gl_get_named_renderbuffer_parameter_iv_dsa(renderbuffer, pname, params);
}

void APIENTRY glDeleteRenderbuffers(GLsizei n, const GLuint *renderbuffers) {
    gcl_gl_delete_renderbuffers_meta(n, renderbuffers);
}

GLboolean APIENTRY glIsRenderbuffer(GLuint renderbuffer) {
    return gcl_gl_is_renderbuffer_meta(renderbuffer);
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

/* ---- Wave 33B: OpenGL 1.2-4.5 Resolve/Qt UI Entry Points (Rust dispatch + C backing hooks) ---- */

typedef int64_t GLint64;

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

static void *APIENTRY gcl_gl_res_map_buffer(GLenum target, GLenum access) {
    (void)target; (void)access;
    return gcl_gl_res_ensure_map_scratch(4u * 1024u * 1024u);
}

static void *APIENTRY gcl_gl_res_map_buffer_range(GLenum target, GLintptr offset, GLsizeiptr length, GLbitfield access) {
    (void)target; (void)offset; (void)access;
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

static void APIENTRY gcl_gl_res_get_buf_pointerv(GLuint target_or_buf, GLenum pname, void **params) {
    (void)target_or_buf; (void)pname;
    if (params != NULL) {
        *params = gcl_gl_res_ensure_map_scratch(65536u);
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
    (void)format; (void)type;
    if (texture != 0 && level == 0 && width > 0 && height > 0 && pixels != NULL) {
        gl_tex_write_subimage(texture, xoffset, yoffset, width, height, pixels);
    }
}

static void APIENTRY gcl_gl_res_get_texture_image(
    GLuint texture, GLint level, GLenum format, GLenum type, GLsizei bufSize, void *pixels
) {
    (void)format; (void)type; (void)bufSize;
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
    (void)readFramebuffer; (void)drawFramebuffer;
    glBlitFramebuffer(srcX0, srcY0, srcX1, srcY1, dstX0, dstY0, dstX1, dstY1, mask, filter);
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

/* Must match ResolveTarget::C(0..44) order in win/gcl_gl_rs/src/resolve_procs.rs */
static const PROC g_resolve_c_procs[45] = {
    (PROC)glActiveTexture,
    (PROC)glBindTextureUnit,
    (PROC)glBindTextures,
    (PROC)gcl_gl_res_blit_named_framebuffer,
    (PROC)gcl_gl_res_compressed_tex_image_2d,
    (PROC)gcl_gl_res_compressed_tex_image_3d,
    (PROC)glGenFramebuffers,
    (PROC)glCreateRenderbuffers,
    (PROC)glGenVertexArrays,
    (PROC)gcl_gl_res_get_buf_pointerv,
    (PROC)gcl_gl_res_get_integer64i_v,
    (PROC)gcl_gl_res_get_integer64v,
    (PROC)gcl_gl_res_get_integeri_v,
    (PROC)gcl_gl_res_get_named_buffer_sub_data,
    (PROC)glGetNamedRenderbufferParameteriv,
    (PROC)glGetRenderbufferParameteriv,
    (PROC)glGetTexLevelParameterfv,
    (PROC)glGetTexLevelParameteriv,
    (PROC)glGetTexParameterfv,
    (PROC)glGetTexParameteriv,
    (PROC)gcl_gl_res_get_texture_image,
    (PROC)glGetTextureLevelParameterfv,
    (PROC)glGetTextureLevelParameteriv,
    (PROC)gcl_gl_res_getn_tex_image,
    (PROC)gcl_gl_res_map_buffer,
    (PROC)gcl_gl_res_map_buffer_range,
    (PROC)gcl_gl_res_map_named_buffer,
    (PROC)gcl_gl_res_map_named_buffer_range,
    (PROC)gcl_gl_res_named_buffer_data,
    (PROC)gcl_gl_res_named_buffer_sub_data,
    (PROC)glNamedRenderbufferStorage,
    (PROC)glNamedRenderbufferStorageMultisample,
    (PROC)gcl_gl_res_readn_pixels,
    (PROC)glTexImage2DMultisample,
    (PROC)glTexImage3D,
    (PROC)glTexImage3DMultisample,
    (PROC)glTexStorage1D,
    (PROC)glTexStorage3D,
    (PROC)glTexStorage3DMultisample,
    (PROC)glTextureStorage1D,
    (PROC)glTextureStorage2D,
    (PROC)glTextureStorage2DMultisample,
    (PROC)glTextureStorage3D,
    (PROC)glTextureStorage3DMultisample,
    (PROC)gcl_gl_res_texture_sub_image_2d,
};

static PROC gcl_gl_lookup_resolve_proc(const char *name) {
    int32_t cid = -1;
    PROC rust_fn = (PROC)gcl_gl_lookup_resolve_proc_rs(name, &cid);
    if (rust_fn != NULL) {
        return rust_fn;
    }
    if (cid >= 0 && cid < 45) {
        return g_resolve_c_procs[cid];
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
        gcl_gl_ctx_bindings_delete(h);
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
    gcl_gl_ctx_bindings_ensure((uint64_t)dhglrc);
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
