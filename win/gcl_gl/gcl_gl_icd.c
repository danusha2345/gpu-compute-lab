/*
 * GCL6 Universal OpenGL 4.5 Core + Compatibility Installable Client Driver (ICD)
 * Thin CUDA/VRAM backing shim over the standalone #![no_std] Rust state machine
 * and direct ICD/WGL/GL entrypoints in gcl_gl_rs.lib.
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
typedef intptr_t GLsizeiptr;
typedef intptr_t GLintptr;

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

typedef struct GclGlComputeMetadata {
    uint32_t local_size_x;
    uint32_t local_size_y;
    uint32_t local_size_z;
    uint32_t binding_count;
    uint32_t bindings[16];
} GclGlComputeMetadata;

/* ---- Rust FFI declarations (gcl_gl_rs.lib) ---- */
extern void     gcl_gl_set_renderer(const char *name_cstr);
extern uint64_t gcl_gl_create_context(uint64_t hdc);
extern uint64_t gcl_gl_create_layer_context(uint64_t hdc, int32_t layer_plane);
extern uint64_t gcl_gl_create_context_attribs(uint64_t hdc, uint64_t share_ctx, const int32_t *attrib_list);
extern int32_t  gcl_gl_delete_context(uint64_t dhglrc);
extern int32_t  gcl_gl_set_context(uint64_t hdc, uint64_t dhglrc);
extern int32_t  gcl_gl_release_context(uint64_t dhglrc);
extern uint64_t gcl_gl_get_tls_dhglrc(void);
extern void     gcl_gl_set_tls_dhglrc(uint64_t dhglrc);
extern void     gcl_gl_set_swap_blit_hook(void (*hook)(HDC hdc));
extern void     gcl_gl_ctx_bindings_ensure(uint64_t dhglrc);
extern void     gcl_gl_ctx_bindings_delete(uint64_t dhglrc);
extern void    *gcl_gl_lookup_any_proc_rs(const char *name_cstr, int32_t *out_c_id);
extern void     gcl_gl_fill_rust_proc_table(PROC *table, int32_t count);
extern uint32_t gcl_gl_pixel_bpp(GLenum format, GLenum pixel_type);

extern GLuint   gcl_gl_get_ssbo_binding(GLuint index);
extern GLuint   gcl_gl_buffer_data(GLenum target, ptrdiff_t size, GLenum usage);
extern GLuint   gcl_gl_buffer_sub_data(GLenum target, ptrdiff_t offset, ptrdiff_t size);
extern GLuint   gcl_gl_get_buffer_sub_data(GLenum target, ptrdiff_t offset, ptrdiff_t size);
extern GLuint   gcl_gl_buffer_storage(GLenum target, ptrdiff_t size, GLenum flags);
extern GLuint   gcl_gl_named_buffer_storage(GLuint buffer, ptrdiff_t size, GLenum flags);
extern void     gcl_gl_delete_buffers(GLsizei n, const GLuint *buffers);
extern GLuint   gcl_gl_buffer_storage_mem_ext(GLenum target, ptrdiff_t size, GLuint memory, uint64_t offset);

extern GLuint   gcl_gl_tex_image_2d_ctx(uint64_t dhglrc, GLenum target, GLint level, GLint internalformat, GLsizei width, GLsizei height, GLint border, GLenum format, GLenum pixel_type);
extern GLuint   gcl_gl_tex_sub_image_2d_ctx(uint64_t dhglrc, GLenum target, GLint level, GLint xoffset, GLint yoffset, GLsizei width, GLsizei height, GLenum format, GLenum pixel_type);
extern GLuint   gcl_gl_get_tex_image_ctx(uint64_t dhglrc, GLenum target, GLint level, GLenum format, GLenum pixel_type);
extern GLuint   gcl_gl_tex_storage_2d_ctx(uint64_t dhglrc, GLenum target, GLsizei levels, GLenum internalformat, GLsizei width, GLsizei height, uint32_t *out_bpp);
extern uint32_t gcl_gl_texture_storage_dsa(GLuint texture, GLenum default_target, GLsizei levels, GLsizei samples, GLenum internalformat, GLsizei width, GLsizei height, GLsizei depth, uint8_t fixed_sample_locations);
extern void     gcl_gl_delete_textures_meta(GLsizei n, const GLuint *textures);

extern void     gcl_gl_link_program(GLuint program);
extern void     gcl_gl_get_programiv(GLuint program, GLenum pname, GLint *params);
extern void     gcl_gl_delete_program(GLuint program);
extern int32_t  gcl_gl_translate_program_compute_to_ptx(GLuint prog_id, uint8_t *ptx_out, size_t ptx_cap, size_t *out_len, GclGlComputeMetadata *out_meta);
extern void     gcl_gl_compute_prog_delete(GLuint prog_id);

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

#define GCL_GL_MAX_BACKINGS     256
#define GCL_GL_MAX_PROGRAMS     64
#define GCL_GL_LINK_STATUS_ENUM 0x8B82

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

typedef struct GclGlComputeProg {
    int                  active;
    GLuint               prog_id;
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
static GclGlComputeProg  g_gl_progs[GCL_GL_MAX_PROGRAMS];
static GclGlDefaultFb    g_gl_default_fb;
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

/* ---- Texture VRAM / Host Backing ---- */

static GclGlTexBacking *gl_tex_find_locked(GLuint tex_id) {
    for (int i = 0; i < GCL_GL_MAX_BACKINGS; ++i) {
        if (g_gl_texs[i].active && g_gl_texs[i].tex_id == tex_id) {
            return &g_gl_texs[i];
        }
    }
    return NULL;
}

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
    gl_tex_alloc_backing_bpp(tex_id, width, height, gcl_gl_pixel_bpp(format, type), pixels);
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

/* ---- Compute Program CUDA Module Backing ---- */

static GclGlComputeProg *gl_compute_prog_find_locked(GLuint prog_id) {
    for (int i = 0; i < GCL_GL_MAX_PROGRAMS; ++i) {
        if (g_gl_progs[i].active && g_gl_progs[i].prog_id == prog_id) {
            return &g_gl_progs[i];
        }
    }
    return NULL;
}

static void gl_prog_compile_compute_ptx(GLuint prog_id) {
    if (prog_id == 0) {
        return;
    }
    ensure_gl_cuda_probed();
    if (!g_gl_cuda.active || !g_gl_cuda.f_module_load_data || !g_gl_cuda.f_module_get_func) {
        return;
    }

    uint8_t *ptx_buf = (uint8_t *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, 32768);
    if (!ptx_buf) {
        return;
    }

    size_t ptx_len = 0;
    GclGlComputeMetadata meta;
    memset(&meta, 0, sizeof(meta));
    int ok = gcl_gl_translate_program_compute_to_ptx(prog_id, ptx_buf, 32768, &ptx_len, &meta);

    if (ok && ptx_len > 0 && ensure_gl_cuda_ctx()) {
        CUmodule mod = NULL;
        CUfunction fn = NULL;
        if (g_gl_cuda.f_module_load_data(&mod, ptx_buf) == 0 && mod != NULL) {
            if (g_gl_cuda.f_module_get_func(&fn, mod, "gcl_gl_compute_main") == 0 && fn != NULL) {
                AcquireSRWLockExclusive(&g_gl_buf_lock);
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
                    if (p->has_cuda_kernel && p->module && g_gl_cuda.f_module_unload) {
                        g_gl_cuda.f_module_unload(p->module);
                    }
                    p->module = mod;
                    p->func = fn;
                    p->meta = meta;
                    p->has_cuda_kernel = 1;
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
    gcl_gl_compute_prog_delete(prog_id);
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

/* ---- CUDA-Backed WGL & OpenGL 4.5 Entrypoints (Pure-Rust Entrypoints Exported from gcl_gl_rs.lib) ---- */

HGLRC WINAPI wglCreateContextAttribsARB(HDC hDC, HGLRC hShareContext, const int *attribList) {
    ensure_gl_cuda_probed();
    uint64_t h = gcl_gl_create_context_attribs((uint64_t)(uintptr_t)hDC, (uint64_t)(uintptr_t)hShareContext, attribList);
    return (HGLRC)(uintptr_t)h;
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

void APIENTRY glTexImage2D(
    GLenum target, GLint level, GLint internalformat,
    GLsizei width, GLsizei height, GLint border,
    GLenum format, GLenum type, const void *pixels
) {
    GLuint tid = gcl_gl_tex_image_2d_ctx(
        gcl_gl_get_tls_dhglrc(), target, level, internalformat, width, height, border, format, type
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
        gcl_gl_get_tls_dhglrc(), target, level, xoffset, yoffset, width, height, format, type
    );
    if (tid != 0 && pixels != NULL) {
        gl_tex_write_subimage(tid, xoffset, yoffset, width, height, pixels);
    }
}

void APIENTRY glGetTexImage(
    GLenum target, GLint level,
    GLenum format, GLenum type, void *pixels
) {
    GLuint tid = gcl_gl_get_tex_image_ctx(gcl_gl_get_tls_dhglrc(), target, level, format, type);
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
        gcl_gl_get_tls_dhglrc(), target, levels, internalformat, width, height, &bpp
    );
    if (tid != 0) {
        gl_tex_alloc_backing_bpp(tid, width, height, bpp, NULL);
    }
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

void APIENTRY glDeleteTextures(GLsizei n, const GLuint *textures) {
    gl_tex_delete_backings(n, textures);
    gcl_gl_delete_textures_meta(n, textures);
}

void APIENTRY glBufferStorageMemEXT(GLenum target, GLsizeiptr size, GLuint memory, GLuint64 offset) {
    GLuint bid = gcl_gl_buffer_storage_mem_ext(target, (ptrdiff_t)size, memory, (uint64_t)offset);
    if (bid != 0 && size > 0) {
        gl_buf_alloc_backing(bid, (size_t)size, NULL);
    }
}

void APIENTRY glLinkProgram(GLuint program) {
    gcl_gl_link_program(program);
    GLint linked = 0;
    gcl_gl_get_programiv(program, GCL_GL_LINK_STATUS_ENUM, &linked);
    if (linked) {
        gl_prog_compile_compute_ptx(program);
    }
}

void APIENTRY glDeleteProgram(GLuint program) {
    gl_prog_track_delete(program);
    gcl_gl_delete_program(program);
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
        out_len = (size_t)width * (size_t)height * (size_t)gcl_gl_pixel_bpp(format, type);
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

void APIENTRY glFinish(void) {
    if (g_gl_cuda.active && g_gl_cuda.f_ctx_sync && ensure_gl_cuda_ctx()) {
        g_gl_cuda.f_ctx_sync();
    }
}

/* ---- Resolve/Qt UI C Backing Hooks ---- */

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

/* Must match C_PROC_* (0..35) in win/gcl_gl_rs/src/entrypoints.rs */
static const PROC g_c_procs[36] = {
    (PROC)wglCreateContextAttribsARB,
    (PROC)glBufferData,
    (PROC)glBufferSubData,
    (PROC)glGetBufferSubData,
    (PROC)glBufferStorage,
    (PROC)glNamedBufferStorage,
    (PROC)glDeleteBuffers,
    (PROC)glTexImage2D,
    (PROC)glTexSubImage2D,
    (PROC)glGetTexImage,
    (PROC)glTexStorage2D,
    (PROC)glDeleteTextures,
    (PROC)glBufferStorageMemEXT,
    (PROC)glLinkProgram,
    (PROC)glDeleteProgram,
    (PROC)glClear,
    (PROC)glDrawArrays,
    (PROC)glReadPixels,
    (PROC)glBlitFramebuffer,
    (PROC)glDispatchCompute,
    (PROC)glMemoryBarrier,
    (PROC)glFinish,
    (PROC)glTextureStorage2D,
    (PROC)gcl_gl_res_blit_named_framebuffer,
    (PROC)gcl_gl_res_get_buf_pointerv,
    (PROC)gcl_gl_res_get_named_buffer_sub_data,
    (PROC)gcl_gl_res_get_texture_image,
    (PROC)gcl_gl_res_getn_tex_image,
    (PROC)gcl_gl_res_map_buffer,
    (PROC)gcl_gl_res_map_buffer_range,
    (PROC)gcl_gl_res_map_named_buffer,
    (PROC)gcl_gl_res_map_named_buffer_range,
    (PROC)gcl_gl_res_named_buffer_data,
    (PROC)gcl_gl_res_named_buffer_sub_data,
    (PROC)gcl_gl_res_readn_pixels,
    (PROC)gcl_gl_res_texture_sub_image_2d,
};

static GLCLTPROCTABLE g_gl_proc_table;
static int g_gl_proc_table_init = 0;

static void init_gl_proc_table(void) {
    if (g_gl_proc_table_init) {
        return;
    }
    g_gl_proc_table.cEntries = 336;
    gcl_gl_fill_rust_proc_table(g_gl_proc_table.glDispatchTable, 336);
    /* Standard Windows 11 opengl32.dll GL 1.1 dispatch table indices for C-backed procs */
    g_gl_proc_table.glDispatchTable[183] = (PROC)glTexImage2D;
    g_gl_proc_table.glDispatchTable[203] = (PROC)glClear;
    g_gl_proc_table.glDispatchTable[216] = (PROC)glFinish;
    g_gl_proc_table.glDispatchTable[256] = (PROC)glReadPixels;
    g_gl_proc_table.glDispatchTable[281] = (PROC)glGetTexImage;
    g_gl_proc_table.glDispatchTable[310] = (PROC)glDrawArrays;
    g_gl_proc_table.glDispatchTable[327] = (PROC)glDeleteTextures;
    g_gl_proc_table.glDispatchTable[333] = (PROC)glTexSubImage2D;
    g_gl_proc_table_init = 1;
}

/* ---- Windows OpenGL ICD Lifecycle Entrypoints (Remaining Drv* Exported from gcl_gl_rs.lib) ---- */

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
        if (gcl_gl_get_tls_dhglrc() == h) {
            gcl_gl_set_tls_dhglrc(0);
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
        gcl_gl_set_tls_dhglrc(0);
        return NULL;
    }
    gcl_gl_set_tls_dhglrc((uint64_t)dhglrc);
    gcl_gl_ctx_bindings_ensure((uint64_t)dhglrc);
    if (pfnSetProcTable != NULL) {
        pfnSetProcTable(&g_gl_proc_table);
    }
    return &g_gl_proc_table;
}

BOOL WINAPI DrvReleaseContext(DHGLRC dhglrc) {
    if (dhglrc == 0 || gcl_gl_get_tls_dhglrc() == (uint64_t)dhglrc) {
        gcl_gl_set_tls_dhglrc(0);
    }
    return gcl_gl_release_context((uint64_t)dhglrc) ? TRUE : FALSE;
}

PROC WINAPI DrvGetProcAddress(LPCSTR lpszProc) {
    if (lpszProc == NULL) {
        return NULL;
    }
    int32_t cid = -1;
    PROC rust_fn = (PROC)gcl_gl_lookup_any_proc_rs(lpszProc, &cid);
    if (rust_fn != NULL) {
        return rust_fn;
    }
    if (cid >= 0 && cid < 36) {
        return g_c_procs[cid];
    }
    return NULL;
}

typedef HWND  (WINAPI *pfn_WindowFromDC)(HDC);
typedef BOOL  (WINAPI *pfn_GlIsWindow)(HWND);
typedef BOOL  (WINAPI *pfn_GlGetClientRect)(HWND, LPRECT);
typedef DWORD (WINAPI *pfn_GetObjectType)(HGDIOBJ);
typedef int   (WINAPI *pfn_GlStretchDIBits)(HDC, int, int, int, int, int, int, int, int,
                                            const void*, const BITMAPINFO*, UINT, DWORD);
typedef int   (WINAPI *pfn_GlSetDIBitsToDevice)(HDC, int, int, DWORD, DWORD, int, int,
                                                UINT, UINT, const void*, const BITMAPINFO*, UINT);

typedef struct GclGlGdiProcs {
    pfn_WindowFromDC        f_window_from_dc;
    pfn_GlIsWindow          f_is_window;
    pfn_GlGetClientRect     f_get_client_rect;
    pfn_GetObjectType       f_get_object_type;
    pfn_GlStretchDIBits     f_stretch_dibits;
    pfn_GlSetDIBitsToDevice f_set_dibits_to_device;
} GclGlGdiProcs;

static GclGlGdiProcs g_gl_gdi;
static INIT_ONCE     g_gl_gdi_once = INIT_ONCE_STATIC_INIT;
static SRWLOCK       g_gl_swap_lock = SRWLOCK_INIT;
static uint8_t      *g_gl_swap_bgra = NULL;
static size_t        g_gl_swap_bgra_cap = 0;

static BOOL CALLBACK init_gl_gdi_once(PINIT_ONCE init_once, PVOID param, PVOID *ctx) {
    (void)init_once;
    (void)param;
    (void)ctx;
    HMODULE huser32 = LoadLibraryA("user32.dll");
    HMODULE hgdi32  = LoadLibraryA("gdi32.dll");
    if (huser32) {
        g_gl_gdi.f_window_from_dc  = (pfn_WindowFromDC)GetProcAddress(huser32, "WindowFromDC");
        g_gl_gdi.f_is_window       = (pfn_GlIsWindow)GetProcAddress(huser32, "IsWindow");
        g_gl_gdi.f_get_client_rect = (pfn_GlGetClientRect)GetProcAddress(huser32, "GetClientRect");
    }
    if (hgdi32) {
        g_gl_gdi.f_get_object_type      = (pfn_GetObjectType)GetProcAddress(hgdi32, "GetObjectType");
        g_gl_gdi.f_stretch_dibits       = (pfn_GlStretchDIBits)GetProcAddress(hgdi32, "StretchDIBits");
        g_gl_gdi.f_set_dibits_to_device = (pfn_GlSetDIBitsToDevice)GetProcAddress(hgdi32, "SetDIBitsToDevice");
    }
    return TRUE;
}

static void gl_swap_blit_to_hdc(HDC hdc) {
    if (hdc == NULL) {
        return;
    }
    InitOnceExecuteOnce(&g_gl_gdi_once, init_gl_gdi_once, NULL, NULL);
    if (!g_gl_gdi.f_get_object_type || (!g_gl_gdi.f_set_dibits_to_device && !g_gl_gdi.f_stretch_dibits)) {
        return;
    }
    DWORD obj_type = g_gl_gdi.f_get_object_type((HGDIOBJ)hdc);
    if (obj_type != OBJ_DC && obj_type != OBJ_MEMDC) {
        return;
    }

    AcquireSRWLockExclusive(&g_gl_swap_lock);
    AcquireSRWLockExclusive(&g_gl_buf_lock);

    uint8_t *fb_ptr = NULL;
    size_t fb_len = 0;
    uint32_t fb_w = 0, fb_h = 0;
    GclGlTexBacking *tex = NULL;

    if (g_gl_default_fb.pixels != NULL && g_gl_default_fb.width > 0 && g_gl_default_fb.height > 0) {
        fb_ptr = g_gl_default_fb.pixels;
        fb_w = g_gl_default_fb.width;
        fb_h = g_gl_default_fb.height;
        fb_len = (size_t)fb_w * (size_t)fb_h * 4u;
    } else {
        GLuint draw_fbo = gcl_gl_get_draw_fbo();
        if (draw_fbo != 0) {
            gl_acquire_fb_locked(draw_fbo, 1, &fb_ptr, &fb_len, &fb_w, &fb_h, &tex);
        }
    }

    size_t req_bytes = (size_t)fb_w * (size_t)fb_h * 4u;
    int have_bgra = 0;
    if (fb_ptr != NULL && fb_w > 0 && fb_h > 0 && fb_len >= req_bytes && req_bytes > 0) {
        if (g_gl_swap_bgra == NULL || g_gl_swap_bgra_cap < req_bytes) {
            uint8_t *next = (uint8_t *)HeapAlloc(GetProcessHeap(), 0, req_bytes);
            if (next != NULL) {
                if (g_gl_swap_bgra != NULL) {
                    HeapFree(GetProcessHeap(), 0, g_gl_swap_bgra);
                }
                g_gl_swap_bgra = next;
                g_gl_swap_bgra_cap = req_bytes;
            }
        }
        if (g_gl_swap_bgra != NULL && g_gl_swap_bgra_cap >= req_bytes) {
            size_t npx = (size_t)fb_w * (size_t)fb_h;
            for (size_t i = 0; i < npx; ++i) {
                size_t b = i * 4u;
                g_gl_swap_bgra[b + 0] = fb_ptr[b + 2]; /* B */
                g_gl_swap_bgra[b + 1] = fb_ptr[b + 1]; /* G */
                g_gl_swap_bgra[b + 2] = fb_ptr[b + 0]; /* R */
                g_gl_swap_bgra[b + 3] = fb_ptr[b + 3]; /* A */
            }
            have_bgra = 1;
        }
    }

    ReleaseSRWLockExclusive(&g_gl_buf_lock);

    if (have_bgra) {
        int dst_w = (int)fb_w;
        int dst_h = (int)fb_h;
        if (g_gl_gdi.f_window_from_dc && g_gl_gdi.f_get_client_rect) {
            HWND hwnd = g_gl_gdi.f_window_from_dc(hdc);
            if (hwnd != NULL && (!g_gl_gdi.f_is_window || g_gl_gdi.f_is_window(hwnd))) {
                RECT rc;
                if (g_gl_gdi.f_get_client_rect(hwnd, &rc) && rc.right > rc.left && rc.bottom > rc.top) {
                    dst_w = (int)(rc.right - rc.left);
                    dst_h = (int)(rc.bottom - rc.top);
                }
            }
        }

        BITMAPINFO bmi;
        memset(&bmi, 0, sizeof(bmi));
        bmi.bmiHeader.biSize        = sizeof(BITMAPINFOHEADER);
        bmi.bmiHeader.biWidth       = (LONG)fb_w;
        bmi.bmiHeader.biHeight      = (LONG)fb_h; /* positive = bottom-up DIB matching GL origin */
        bmi.bmiHeader.biPlanes      = 1;
        bmi.bmiHeader.biBitCount    = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        bmi.bmiHeader.biSizeImage   = (DWORD)req_bytes;

        if (dst_w == (int)fb_w && dst_h == (int)fb_h && g_gl_gdi.f_set_dibits_to_device) {
            g_gl_gdi.f_set_dibits_to_device(
                hdc, 0, 0, fb_w, fb_h, 0, 0, 0, fb_h, g_gl_swap_bgra, &bmi, DIB_RGB_COLORS
            );
        } else if (g_gl_gdi.f_stretch_dibits) {
            g_gl_gdi.f_stretch_dibits(
                hdc, 0, 0, dst_w, dst_h, 0, 0, (int)fb_w, (int)fb_h,
                g_gl_swap_bgra, &bmi, DIB_RGB_COLORS, SRCCOPY
            );
        } else if (g_gl_gdi.f_set_dibits_to_device) {
            g_gl_gdi.f_set_dibits_to_device(
                hdc, 0, 0, fb_w, fb_h, 0, 0, 0, fb_h, g_gl_swap_bgra, &bmi, DIB_RGB_COLORS
            );
        }
    }

    ReleaseSRWLockExclusive(&g_gl_swap_lock);
}

BOOL WINAPI DllMain(HINSTANCE hinstDLL, DWORD fdwReason, LPVOID lpReserved) {
    (void)lpReserved;
    if (fdwReason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(hinstDLL);
        init_gl_proc_table();
        gcl_gl_set_swap_blit_hook(gl_swap_blit_to_hdc);
    }
    return TRUE;
}
