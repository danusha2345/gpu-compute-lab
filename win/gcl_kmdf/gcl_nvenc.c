#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "gcl_h264_cavlc.h"
#include "gcl_video_cubin.h"

typedef int CUresult;
typedef uint64_t CUdeviceptr;
typedef void *CUcontext, *CUmodule, *CUfunction, *CUstream;

typedef CUresult (*pfn_cuModuleLoadData)(CUmodule *, const void *);
typedef CUresult (*pfn_cuModuleGetFunction)(CUfunction *, CUmodule, const char *);
typedef CUresult (*pfn_cuModuleUnload)(CUmodule);
typedef CUresult (*pfn_cuMemAlloc_v2)(CUdeviceptr *, size_t);
typedef CUresult (*pfn_cuMemFree_v2)(CUdeviceptr);
typedef CUresult (*pfn_cuMemcpyHtoD_v2)(CUdeviceptr, const void *, size_t);
typedef CUresult (*pfn_cuMemcpyDtoH_v2)(void *, CUdeviceptr, size_t);
typedef CUresult (*pfn_cuMemAllocHost_v2)(void **, size_t);
typedef CUresult (*pfn_cuMemFreeHost)(void *);
typedef CUresult (*pfn_cuLaunchKernel)(CUfunction, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, CUstream, void **, void **);
typedef CUresult (*pfn_cuCtxSynchronize)(void);
typedef CUresult (*pfn_cuCtxSetCurrent)(CUcontext);

#define NVENCAPI __stdcall
#define NV_ENC_SUCCESS 0
#define NV_ENC_ERR_INVALID_PARAM 8
#define NV_ENC_ERR_OUT_OF_MEMORY 10
#define NV_ENC_ERR_INVALID_PTR 6
#define NV_ENC_ERR_UNSUPPORTED_DEVICE 2
#define NVENCAPI_VERSION_12_2 ((12U) | (2U << 24))

typedef struct { uint32_t Data1; uint16_t Data2, Data3; uint8_t Data4[8]; } GCL_GUID;

/* NV_ENC_CODEC_H264_GUID: {6BC82762-4E63-4ca4-AA85-1E50F321F6BF} */
static const GCL_GUID GUID_H264 = { 0x6bc82762, 0x4e63, 0x4ca4, { 0xaa,0x85,0x1e,0x50,0xf3,0x21,0xf6,0xbf } };
/* NV_ENC_CODEC_HEVC_GUID: {790CDC88-4522-4d7b-9425-BDA9975F7603} */
static const GCL_GUID GUID_HEVC = { 0x790cdc88, 0x4522, 0x4d7b, { 0x94,0x25,0xbd,0xa9,0x97,0x5f,0x76,0x03 } };
/* NV_ENC_PRESET_P1_GUID: {FC0A8D3E-45F8-4CF8-80C7-298871590EBF} */
static const GCL_GUID GUID_P1 = { 0xfc0a8d3e, 0x45f8, 0x4cf8, { 0x80,0xc7,0x29,0x88,0x71,0x59,0x0e,0xbf } };
/* NV_ENC_PRESET_P4_GUID: {90A7B826-DF06-4862-B9D2-CD6D73A08681} */
static const GCL_GUID GUID_P4 = { 0x90a7b826, 0xdf06, 0x4862, { 0xb9,0xd2,0xcd,0x6d,0x73,0xa0,0x86,0x81 } };

typedef struct {
    void *h_cu;
    pfn_cuModuleLoadData mod_load;
    pfn_cuModuleGetFunction mod_fn;
    pfn_cuModuleUnload mod_unload;
    pfn_cuMemAlloc_v2 mem_alloc;
    pfn_cuMemFree_v2 mem_free;
    pfn_cuMemcpyHtoD_v2 h2d;
    pfn_cuMemcpyDtoH_v2 d2h;
    pfn_cuMemAllocHost_v2 host_alloc;
    pfn_cuMemFreeHost host_free;
    pfn_cuLaunchKernel launch;
    pfn_cuCtxSynchronize sync;
    pfn_cuCtxSetCurrent ctx_set;
    CUcontext ctx;
    CUmodule mod;
    CUfunction fn_dct;
    CUfunction fn_rgba;

    int width, height;
    int mb_w, mb_h, total_mbs;
    int qp;
    int idr_id;
    int initialized;

    /* Reusable GPU buffers */
    CUdeviceptr d_nv12;
    size_t d_nv12_sz;
    CUdeviceptr d_y_ac, d_y_dc, d_uv_ac, d_uv_dc;
    /* Pinned host readback buffers */
    int16_t *h_y_ac, *h_y_dc, *h_uv_ac, *h_uv_dc;
    size_t y_ac_sz, y_dc_sz, uv_ac_sz, uv_dc_sz;
    /* Per-row slice output buffers */
    uint8_t **row_bufs;
    size_t *row_lens;
    size_t row_cap;
    int num_threads;
} gcl_enc_t;

typedef struct {
    uint8_t *data;
    size_t cap;
    size_t sz;
    uint32_t pitch;
    uint32_t width, height;
    uint32_t fmt;
    int is_registered;
    CUdeviceptr dev_ptr;
} gcl_enc_buf_t;

typedef struct {
    gcl_enc_t *enc;
    int row_start, row_end;
} gcl_enc_job_t;

static DWORD WINAPI gcl_enc_worker(LPVOID arg) {
    gcl_enc_job_t *j = (gcl_enc_job_t *)arg;
    gcl_enc_t *e = j->enc;
    for (int r = j->row_start; r < j->row_end; r++) {
        e->row_lens[r] = gcl_h264_encode_row_slice(
            e->row_bufs[r], e->row_cap,
            e->h_y_ac, e->h_y_dc, e->h_uv_ac, e->h_uv_dc,
            e->mb_w, r, e->qp, e->idr_id);
    }
    return 0;
}

static int enc_load_cuda(gcl_enc_t *e) {
    HMODULE h = GetModuleHandleA("nvcuda.dll");
    if (!h) h = LoadLibraryA("nvcuda.dll");
    if (!h) return -1;
    e->h_cu = h;
    e->mod_load   = (pfn_cuModuleLoadData)GetProcAddress(h, "cuModuleLoadData");
    e->mod_fn     = (pfn_cuModuleGetFunction)GetProcAddress(h, "cuModuleGetFunction");
    e->mod_unload = (pfn_cuModuleUnload)GetProcAddress(h, "cuModuleUnload");
    e->mem_alloc  = (pfn_cuMemAlloc_v2)GetProcAddress(h, "cuMemAlloc_v2");
    e->mem_free   = (pfn_cuMemFree_v2)GetProcAddress(h, "cuMemFree_v2");
    e->h2d        = (pfn_cuMemcpyHtoD_v2)GetProcAddress(h, "cuMemcpyHtoD_v2");
    e->d2h        = (pfn_cuMemcpyDtoH_v2)GetProcAddress(h, "cuMemcpyDtoH_v2");
    e->host_alloc = (pfn_cuMemAllocHost_v2)GetProcAddress(h, "cuMemAllocHost_v2");
    e->host_free  = (pfn_cuMemFreeHost)GetProcAddress(h, "cuMemFreeHost");
    e->launch     = (pfn_cuLaunchKernel)GetProcAddress(h, "cuLaunchKernel");
    e->sync       = (pfn_cuCtxSynchronize)GetProcAddress(h, "cuCtxSynchronize");
    e->ctx_set    = (pfn_cuCtxSetCurrent)GetProcAddress(h, "cuCtxSetCurrent");
    if (!e->mod_load || !e->mod_fn || !e->mem_alloc || !e->launch) return -2;
    if (e->ctx && e->ctx_set) e->ctx_set(e->ctx);
    if (e->mod_load(&e->mod, g_gcl_video_cubin) != 0) return -3;
    if (e->mod_fn(&e->fn_dct, e->mod, "k_enc_mb_dct_quant") != 0) return -4;
    if (e->mod_fn(&e->fn_rgba, e->mod, "k_rgba_to_nv12_v") != 0) return -5;
    return 0;
}

static void enc_free_work(gcl_enc_t *e) {
    if (e->d_nv12)  { e->mem_free(e->d_nv12); e->d_nv12 = 0; }
    if (e->d_y_ac)  { e->mem_free(e->d_y_ac); e->d_y_ac = 0; }
    if (e->d_y_dc)  { e->mem_free(e->d_y_dc); e->d_y_dc = 0; }
    if (e->d_uv_ac) { e->mem_free(e->d_uv_ac); e->d_uv_ac = 0; }
    if (e->d_uv_dc) { e->mem_free(e->d_uv_dc); e->d_uv_dc = 0; }
    if (e->h_y_ac)  { e->host_free(e->h_y_ac); e->h_y_ac = NULL; }
    if (e->h_y_dc)  { e->host_free(e->h_y_dc); e->h_y_dc = NULL; }
    if (e->h_uv_ac) { e->host_free(e->h_uv_ac); e->h_uv_ac = NULL; }
    if (e->h_uv_dc) { e->host_free(e->h_uv_dc); e->h_uv_dc = NULL; }
    if (e->row_bufs) {
        for (int r = 0; r < e->mb_h; r++) free(e->row_bufs[r]);
        free(e->row_bufs);
        e->row_bufs = NULL;
    }
    free(e->row_lens); e->row_lens = NULL;
}

/* ===== NVENC v12.2 API Functions ===== */
static int NVENCAPI gcl_nvEncOpenEncodeSessionEx(void *params, void **encoder) {
    if (!params || !encoder) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS: +0x00 ver, +0x04 deviceType, +0x08 device */
    uint32_t devType = *(uint32_t *)((uint8_t *)params + 0x04);
    void *dev = *(void **)((uint8_t *)params + 0x08);
    if (devType != 1 /* CUDA */) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    gcl_enc_t *e = (gcl_enc_t *)calloc(1, sizeof(*e));
    if (!e) return NV_ENC_ERR_OUT_OF_MEMORY;
    e->ctx = (CUcontext)dev;
    e->qp = 24;
    SYSTEM_INFO si; GetSystemInfo(&si);
    e->num_threads = (int)si.dwNumberOfProcessors;
    if (e->num_threads < 1) e->num_threads = 1;
    if (e->num_threads > 16) e->num_threads = 16;
    if (enc_load_cuda(e) != 0) {
        free(e);
        return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    }
    *encoder = e;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncOpenEncodeSession(void *device, uint32_t devType, void **encoder) {
    struct { uint32_t ver, dt; void *dev; } p = { 0, devType, device };
    return gcl_nvEncOpenEncodeSessionEx(&p, encoder);
}

static int NVENCAPI gcl_nvEncGetEncodeGUIDCount(void *encoder, uint32_t *count) {
    (void)encoder; if (!count) return NV_ENC_ERR_INVALID_PTR;
    *count = 2; /* H.264 + HEVC */
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncGetEncodeGUIDs(void *encoder, GCL_GUID *guids, uint32_t arrSz, uint32_t *count) {
    (void)encoder; if (!count) return NV_ENC_ERR_INVALID_PTR;
    uint32_t n = 0;
    if (guids && arrSz >= 1) guids[n++] = GUID_H264;
    if (guids && arrSz >= 2) guids[n++] = GUID_HEVC;
    *count = 2;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncGetEncodeProfileGUIDCount(void *encoder, GCL_GUID guid, uint32_t *count) {
    (void)encoder; (void)guid; if (count) *count = 1; return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodeProfileGUIDs(void *encoder, GCL_GUID guid, GCL_GUID *arr, uint32_t sz, uint32_t *count) {
    (void)encoder; (void)guid; if (arr && sz) memset(arr, 0, sizeof(GCL_GUID)); if (count) *count = 1; return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetInputFormatCount(void *encoder, GCL_GUID guid, uint32_t *count) {
    (void)encoder; (void)guid; if (count) *count = 2; return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetInputFormats(void *encoder, GCL_GUID guid, int *fmts, uint32_t sz, uint32_t *count) {
    (void)encoder; (void)guid;
    if (fmts && sz >= 1) fmts[0] = 1; /* NV_ENC_BUFFER_FORMAT_NV12 */
    if (fmts && sz >= 2) fmts[1] = 0x10000000; /* ARGB */
    if (count) *count = 2;
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodeCaps(void *encoder, GCL_GUID guid, void *capsParam, int *capsVal) {
    (void)encoder; (void)guid; (void)capsParam;
    if (capsVal) *capsVal = 4096;
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodePresetCount(void *encoder, GCL_GUID guid, uint32_t *count) {
    (void)encoder; (void)guid; if (count) *count = 2; return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodePresetGUIDs(void *encoder, GCL_GUID guid, GCL_GUID *arr, uint32_t sz, uint32_t *count) {
    (void)encoder; (void)guid;
    if (arr && sz >= 1) arr[0] = GUID_P1;
    if (arr && sz >= 2) arr[1] = GUID_P4;
    if (count) *count = 2;
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodePresetConfig(void *encoder, GCL_GUID guid, GCL_GUID preset, void *cfg) {
    (void)encoder; (void)guid; (void)preset; (void)cfg;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncInitializeEncoder(void *encoder, void *initParams) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !initParams) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_INITIALIZE_PARAMS (x64):
     * +0x00 version(4), +0x04 encodeGUID(16), +0x14 presetGUID(16),
     * +0x24 encodeWidth(4), +0x28 encodeHeight(4) */
    uint8_t *p = (uint8_t *)initParams;
    uint32_t w = *(uint32_t *)(p + 0x24);
    uint32_t h = *(uint32_t *)(p + 0x28);
    if (!w || !h || w > 8192 || h > 8192) return NV_ENC_ERR_INVALID_PARAM;
    enc_free_work(e);
    e->width = (int)w;
    e->height = (int)h;
    e->mb_w = (e->width + 15) / 16;
    e->mb_h = (e->height + 15) / 16;
    e->total_mbs = e->mb_w * e->mb_h;
    e->idr_id = 0;

    e->d_nv12_sz = (size_t)w * h * 3 / 2;
    e->y_ac_sz   = (size_t)e->total_mbs * 256 * sizeof(int16_t);
    e->y_dc_sz   = (size_t)e->total_mbs * 16  * sizeof(int16_t);
    e->uv_ac_sz  = (size_t)e->total_mbs * 128 * sizeof(int16_t);
    e->uv_dc_sz  = (size_t)e->total_mbs * 8   * sizeof(int16_t);

    if (e->mem_alloc(&e->d_nv12, e->d_nv12_sz) != 0 ||
        e->mem_alloc(&e->d_y_ac, e->y_ac_sz) != 0 ||
        e->mem_alloc(&e->d_y_dc, e->y_dc_sz) != 0 ||
        e->mem_alloc(&e->d_uv_ac, e->uv_ac_sz) != 0 ||
        e->mem_alloc(&e->d_uv_dc, e->uv_dc_sz) != 0) return NV_ENC_ERR_OUT_OF_MEMORY;

    if (e->host_alloc((void **)&e->h_y_ac, e->y_ac_sz) != 0 ||
        e->host_alloc((void **)&e->h_y_dc, e->y_dc_sz) != 0 ||
        e->host_alloc((void **)&e->h_uv_ac, e->uv_ac_sz) != 0 ||
        e->host_alloc((void **)&e->h_uv_dc, e->uv_dc_sz) != 0) return NV_ENC_ERR_OUT_OF_MEMORY;

    e->row_cap = (size_t)e->mb_w * 1024 + 256;
    e->row_bufs = (uint8_t **)calloc((size_t)e->mb_h, sizeof(uint8_t *));
    e->row_lens = (size_t *)calloc((size_t)e->mb_h, sizeof(size_t));
    if (!e->row_bufs || !e->row_lens) return NV_ENC_ERR_OUT_OF_MEMORY;
    for (int r = 0; r < e->mb_h; r++) {
        e->row_bufs[r] = (uint8_t *)malloc(e->row_cap);
        if (!e->row_bufs[r]) return NV_ENC_ERR_OUT_OF_MEMORY;
    }
    e->initialized = 1;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncCreateInputBuffer(void *encoder, void *p) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !p) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_CREATE_INPUT_BUFFER: +0x00 ver, +0x04 width, +0x08 height, +0x0c pool, +0x10 fmt, +0x18 inputBuffer */
    uint8_t *b = (uint8_t *)p;
    uint32_t w = *(uint32_t *)(b + 0x04);
    uint32_t h = *(uint32_t *)(b + 0x08);
    uint32_t fmt = *(uint32_t *)(b + 0x10);
    gcl_enc_buf_t *ib = (gcl_enc_buf_t *)calloc(1, sizeof(*ib));
    if (!ib) return NV_ENC_ERR_OUT_OF_MEMORY;
    ib->width = w; ib->height = h; ib->fmt = fmt;
    ib->pitch = (fmt == 0x10000000U || fmt == 0x20000000U) ? (w * 4) : w;
    ib->cap = (size_t)ib->pitch * ((fmt == 0x10000000U || fmt == 0x20000000U) ? h : (h * 3 / 2));
    e->host_alloc((void **)&ib->data, ib->cap);
    if (!ib->data) { free(ib); return NV_ENC_ERR_OUT_OF_MEMORY; }
    *(void **)(b + 0x18) = ib;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncDestroyInputBuffer(void *encoder, void *buf) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    gcl_enc_buf_t *ib = (gcl_enc_buf_t *)buf;
    if (ib) { if (ib->data && e) e->host_free(ib->data); free(ib); }
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncLockInputBuffer(void *encoder, void *p) {
    (void)encoder; if (!p) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_LOCK_INPUT_BUFFER: +0x00 ver, +0x04 flags/bitfield, +0x08 inputBuffer, +0x10 bufferDataPtr, +0x18 pitch */
    uint8_t *b = (uint8_t *)p;
    gcl_enc_buf_t *ib = *(gcl_enc_buf_t **)(b + 0x08);
    if (!ib) return NV_ENC_ERR_INVALID_PARAM;
    *(void **)(b + 0x10) = ib->data;
    *(uint32_t *)(b + 0x18) = ib->pitch;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncUnlockInputBuffer(void *encoder, void *buf) {
    (void)encoder; (void)buf; return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncCreateBitstreamBuffer(void *encoder, void *p) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !p) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_CREATE_BITSTREAM_BUFFER: +0x00 ver, +0x04 size, +0x08 memoryHeap, +0x0c reserved, +0x10 bitstreamBuffer */
    uint8_t *b = (uint8_t *)p;
    gcl_enc_buf_t *bs = (gcl_enc_buf_t *)calloc(1, sizeof(*bs));
    if (!bs) return NV_ENC_ERR_OUT_OF_MEMORY;
    bs->cap = (size_t)e->width * e->height * 2 + 65536;
    if (bs->cap < 4 * 1024 * 1024) bs->cap = 4 * 1024 * 1024;
    bs->data = (uint8_t *)malloc(bs->cap);
    if (!bs->data) { free(bs); return NV_ENC_ERR_OUT_OF_MEMORY; }
    *(void **)(b + 0x10) = bs;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncDestroyBitstreamBuffer(void *encoder, void *buf) {
    (void)encoder; gcl_enc_buf_t *bs = (gcl_enc_buf_t *)buf;
    if (bs) { free(bs->data); free(bs); }
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncRegisterResource(void *encoder, void *p) {
    (void)encoder; if (!p) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_REGISTER_RESOURCE: +0x00 ver, +0x04 resType, +0x08 w, +0x0c h, +0x10 pitch, +0x18 resPtr, +0x20 regRes, +0x28 fmt */
    uint8_t *b = (uint8_t *)p;
    gcl_enc_buf_t *rb = (gcl_enc_buf_t *)calloc(1, sizeof(*rb));
    if (!rb) return NV_ENC_ERR_OUT_OF_MEMORY;
    rb->is_registered = 1;
    rb->width = *(uint32_t *)(b + 0x08);
    rb->height = *(uint32_t *)(b + 0x0c);
    rb->pitch = *(uint32_t *)(b + 0x10);
    rb->dev_ptr = (CUdeviceptr)*(void **)(b + 0x18);
    rb->fmt = *(uint32_t *)(b + 0x28);
    *(void **)(b + 0x20) = rb;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncUnregisterResource(void *encoder, void *res) {
    (void)encoder; free(res); return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncMapInputResource(void *encoder, void *p) {
    (void)encoder; if (!p) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_MAP_INPUT_RESOURCE: +0x00 ver, +0x10 registeredResource, +0x18 mappedResource, +0x20 mappedBufferFmt */
    uint8_t *b = (uint8_t *)p;
    gcl_enc_buf_t *rb = *(gcl_enc_buf_t **)(b + 0x10);
    if (!rb) return NV_ENC_ERR_INVALID_PARAM;
    *(void **)(b + 0x18) = rb;
    *(uint32_t *)(b + 0x20) = rb->fmt;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncUnmapInputResource(void *encoder, void *buf) {
    (void)encoder; (void)buf; return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncEncodePicture(void *encoder, void *p) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !e->initialized || !p) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_PIC_PARAMS (x64):
     * +0x00 ver, +0x04 inputWidth, +0x08 inputHeight, +0x0c inputPitch,
     * +0x10 encodePicFlags, +0x14 frameIdx, +0x18 inputTimeStamp, +0x20 inputDuration,
     * +0x28 inputBuffer, +0x30 outputBitstream, +0x38 completionEvent, +0x40 bufferFmt */
    uint8_t *b = (uint8_t *)p;
    gcl_enc_buf_t *ib = *(gcl_enc_buf_t **)(b + 0x28);
    gcl_enc_buf_t *bs = *(gcl_enc_buf_t **)(b + 0x30);
    if (!ib || !bs) return NV_ENC_ERR_INVALID_PARAM;

    CUdeviceptr y_va = 0, uv_va = 0;
    int y_pitch = (int)ib->pitch;
    if (ib->is_registered && ib->dev_ptr) {
        y_va = ib->dev_ptr;
        uv_va = y_va + (size_t)y_pitch * e->height;
    } else {
        e->h2d(e->d_nv12, ib->data, e->d_nv12_sz);
        y_va = e->d_nv12;
        y_pitch = e->width;
        uv_va = y_va + (size_t)e->width * e->height;
    }

    int uv_pitch = y_pitch;
    void *args[] = {
        &y_va, &y_pitch, &uv_va, &uv_pitch,
        &e->d_y_ac, &e->d_y_dc, &e->d_uv_ac, &e->d_uv_dc,
        &e->mb_w, &e->mb_h, &e->width, &e->height, &e->qp
    };
    if (e->launch(e->fn_dct, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, args, NULL) != 0) {
        return NV_ENC_ERR_INVALID_PARAM;
    }
    e->d2h(e->h_y_ac, e->d_y_ac, e->y_ac_sz);
    e->d2h(e->h_y_dc, e->d_y_dc, e->y_dc_sz);
    e->d2h(e->h_uv_ac, e->d_uv_ac, e->uv_ac_sz);
    e->d2h(e->h_uv_dc, e->d_uv_dc, e->uv_dc_sz);
    e->sync();

    /* Parallel multi-slice CAVLC entropy coding */
    int nt = e->num_threads;
    if (nt > e->mb_h) nt = e->mb_h;
    if (nt <= 1) {
        gcl_enc_job_t j = { e, 0, e->mb_h };
        gcl_enc_worker(&j);
    } else {
        gcl_enc_job_t jobs[16];
        HANDLE ths[16];
        int per = (e->mb_h + nt - 1) / nt;
        int launched = 0;
        for (int i = 0; i < nt; i++) {
            int rs = i * per, re = rs + per;
            if (rs >= e->mb_h) break;
            if (re > e->mb_h) re = e->mb_h;
            jobs[launched] = (gcl_enc_job_t){ e, rs, re };
            ths[launched] = CreateThread(NULL, 0, gcl_enc_worker, &jobs[launched], 0, NULL);
            launched++;
        }
        WaitForMultipleObjects((DWORD)launched, ths, TRUE, INFINITE);
        for (int i = 0; i < launched; i++) CloseHandle(ths[i]);
    }

    size_t pos = gcl_h264_write_sps_pps(bs->data, bs->cap, e->width, e->height);
    for (int r = 0; r < e->mb_h; r++) {
        if (pos + e->row_lens[r] <= bs->cap) {
            memcpy(bs->data + pos, e->row_bufs[r], e->row_lens[r]);
            pos += e->row_lens[r];
        }
    }
    bs->sz = pos;
    e->idr_id++;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncLockBitstream(void *encoder, void *p) {
    (void)encoder; if (!p) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_LOCK_BITSTREAM (x64):
     * +0x00 ver, +0x04 flags, +0x08 outputBitstream, +0x10 sliceOffsets,
     * +0x18 frameIdx, +0x1c hwEncodeStatus, +0x20 numSlices, +0x24 bitstreamSizeInBytes,
     * +0x28 outputTimeStamp, +0x30 outputDuration, +0x38 bitstreamBufferPtr, +0x40 pictureType */
    uint8_t *b = (uint8_t *)p;
    gcl_enc_buf_t *bs = *(gcl_enc_buf_t **)(b + 0x08);
    if (!bs) return NV_ENC_ERR_INVALID_PARAM;
    *(uint32_t *)(b + 0x24) = (uint32_t)bs->sz;
    *(void **)(b + 0x38) = bs->data;
    *(uint32_t *)(b + 0x40) = 0x3U; /* NV_ENC_PIC_TYPE_IDR */
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncUnlockBitstream(void *encoder, void *buf) {
    (void)encoder; (void)buf; return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncGetSequenceParams(void *encoder, void *p) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !p) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_SEQUENCE_PARAM_PAYLOAD: +0x00 ver, +0x04 inSPSPPSBufferSize, +0x08 spsId, +0x0c ppsId,
     * +0x10 spsppsBuffer, +0x18 outSPSPPSPayloadSize */
    uint8_t *b = (uint8_t *)p;
    uint32_t cap = *(uint32_t *)(b + 0x04);
    uint8_t *dst = *(uint8_t **)(b + 0x10);
    uint32_t *out_sz = *(uint32_t **)(b + 0x18);
    if (dst && cap) {
        size_t n = gcl_h264_write_sps_pps(dst, cap, e->width, e->height);
        if (out_sz) *out_sz = (uint32_t)n;
    }
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncStubOk(void) { return NV_ENC_SUCCESS; }

static int NVENCAPI gcl_nvEncDestroyEncoder(void *encoder) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e) return NV_ENC_SUCCESS;
    enc_free_work(e);
    if (e->mod && e->mod_unload) e->mod_unload(e->mod);
    free(e);
    return NV_ENC_SUCCESS;
}

__declspec(dllexport) int NVENCAPI NvEncodeAPIGetMaxSupportedVersion(uint32_t *ver) {
    if (!ver) return NV_ENC_ERR_INVALID_PTR;
    *ver = NVENCAPI_VERSION_12_2;
    return NV_ENC_SUCCESS;
}

__declspec(dllexport) int NVENCAPI NvEncodeAPICreateInstance(void *fnList) {
    if (!fnList) return NV_ENC_ERR_INVALID_PTR;
    void **t = (void **)((uint8_t *)fnList + 0x08);
    for (int i = 0; i < 32; i++) t[i] = (void *)gcl_nvEncStubOk;
    t[0]  = (void *)gcl_nvEncOpenEncodeSession;
    t[1]  = (void *)gcl_nvEncGetEncodeGUIDCount;
    t[2]  = (void *)gcl_nvEncGetEncodeProfileGUIDCount;
    t[3]  = (void *)gcl_nvEncGetEncodeProfileGUIDs;
    t[4]  = (void *)gcl_nvEncGetEncodeGUIDs;
    t[5]  = (void *)gcl_nvEncGetInputFormatCount;
    t[6]  = (void *)gcl_nvEncGetInputFormats;
    t[7]  = (void *)gcl_nvEncGetEncodeCaps;
    t[8]  = (void *)gcl_nvEncGetEncodePresetCount;
    t[9]  = (void *)gcl_nvEncGetEncodePresetGUIDs;
    t[10] = (void *)gcl_nvEncGetEncodePresetConfig;
    t[11] = (void *)gcl_nvEncInitializeEncoder;
    t[12] = (void *)gcl_nvEncCreateInputBuffer;
    t[13] = (void *)gcl_nvEncDestroyInputBuffer;
    t[14] = (void *)gcl_nvEncCreateBitstreamBuffer;
    t[15] = (void *)gcl_nvEncDestroyBitstreamBuffer;
    t[16] = (void *)gcl_nvEncEncodePicture;
    t[17] = (void *)gcl_nvEncLockBitstream;
    t[18] = (void *)gcl_nvEncUnlockBitstream;
    t[19] = (void *)gcl_nvEncLockInputBuffer;
    t[20] = (void *)gcl_nvEncUnlockInputBuffer;
    t[22] = (void *)gcl_nvEncGetSequenceParams;
    t[25] = (void *)gcl_nvEncMapInputResource;
    t[26] = (void *)gcl_nvEncUnmapInputResource;
    t[27] = (void *)gcl_nvEncDestroyEncoder;
    t[29] = (void *)gcl_nvEncOpenEncodeSessionEx;
    t[30] = (void *)gcl_nvEncRegisterResource;
    t[31] = (void *)gcl_nvEncUnregisterResource;
    return NV_ENC_SUCCESS;
}
