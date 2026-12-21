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
typedef CUresult (*pfn_cuMemcpyDtoD_v2)(CUdeviceptr, CUdeviceptr, size_t);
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
/* Max-supported version uses a packed nibble pair, unlike struct versions. */
#define GCL_NVENC_MAX_VERSION ((12U << 4) | 2U)

typedef struct { uint32_t Data1; uint16_t Data2, Data3; uint8_t Data4[8]; } GCL_GUID;

/* NV_ENC_CODEC_H264_GUID: {6BC82762-4E63-4ca4-AA85-1E50F321F6BF} */
static const GCL_GUID GUID_H264 = { 0x6bc82762, 0x4e63, 0x4ca4, { 0xaa,0x85,0x1e,0x50,0xf3,0x21,0xf6,0xbf } };
/* NV_ENC_H264_PROFILE_BASELINE/MAIN/HIGH GUIDs */
static const GCL_GUID GUID_H264_BASE = { 0x0727bcaa, 0x78c4, 0x4c83, { 0x8c,0x2f,0xef,0x3d,0xff,0x26,0x7c,0x6a } };
static const GCL_GUID GUID_H264_MAIN = { 0x60b5c1d4, 0x67fe, 0x4790, { 0x94,0xd5,0xc4,0x72,0x6d,0x7b,0x6e,0x6d } };
static const GCL_GUID GUID_H264_HIGH = { 0xe7cbc309, 0x4f7a, 0x4b89, { 0xaf,0x2a,0xd5,0x37,0xc9,0x2b,0xe3,0x10 } };
/* NV_ENC_CODEC_HEVC_GUID: {790CDC88-4522-4d7b-9425-BDA9975F7603} */
static const GCL_GUID GUID_HEVC      = { 0x790cdc88, 0x4522, 0x4d7b, { 0x94,0x25,0xbd,0xa9,0x97,0x5f,0x76,0x03 } };
static const GCL_GUID GUID_HEVC_MAIN = { 0xb514c39a, 0xb55b, 0x40fa, { 0x87,0x8f,0xf1,0x25,0x3b,0x4d,0xfd,0xec } };
static const GCL_GUID GUID_HEVC_M10  = { 0xfa4d2b6c, 0x3a5b, 0x411a, { 0x80,0x18,0x0a,0x3f,0x5e,0x3c,0x9b,0x55 } };
/* NV_ENC_CODEC_AV1_GUID: {0A352289-0AA7-4759-862D-5D15CD16D254} */
static const GCL_GUID GUID_AV1       = { 0x0a352289, 0x0aa7, 0x4759, { 0x86,0x2d,0x5d,0x15,0xcd,0x16,0xd2,0x54 } };
static const GCL_GUID GUID_AV1_MAIN  = { 0x5f2a39f5, 0xf14e, 0x4f95, { 0x9a,0x9e,0xb7,0x6d,0x56,0x8f,0xcf,0x97 } };

/* Optional CPU codecs. Load only the adapter next to this NVENC DLL.
 * No global change to the application's DLL search path. */
typedef struct {
    HMODULE dll;
    void *ctx;
    int mask, eos;
    uint8_t *host;
    size_t capacity;
    int (*available)(int);
    void *(*open)(int,int,int,int,int,int,int,int);
    int (*headers)(void *,uint8_t *,int);
    int (*frame)(void *,const uint8_t *,int,int,uint8_t *,int,int *);
    int (*flush)(void *);
    void (*close)(void *);
} gcl_avenc_api;

static void enc_av_load(gcl_avenc_api *a) {
    wchar_t file[MAX_PATH];
    HMODULE self = NULL;
    const char *strict = getenv("GCL6_NVENC_STRICT");
    if (strict && strcmp(strict,"0")) return;
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                            GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            (LPCWSTR)&enc_av_load,&self)) return;
    DWORD len=GetModuleFileNameW(self,file,MAX_PATH);
    if (!len || len>=MAX_PATH) return;
    wchar_t *tail=wcsrchr(file,L'\\');
    if (!tail || MAX_PATH-(tail-file)<sizeof(L"\\gcl_av\\gcl_avencode.dll")/sizeof(wchar_t) || wcscpy_s(tail,MAX_PATH-(tail-file),L"\\gcl_av\\gcl_avencode.dll")) return;
    a->dll=LoadLibraryExW(file,NULL,LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR|LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!a->dll) return;
#define ENC_PROC(field) do { *(FARPROC *)&a->field=GetProcAddress(a->dll,"gcl_avenc_" #field); if(!a->field) goto fail; } while(0)
    ENC_PROC(available); ENC_PROC(open); ENC_PROC(headers);
    ENC_PROC(frame); ENC_PROC(flush); ENC_PROC(close);
#undef ENC_PROC
    for(int i=1;i<=2;++i) if(a->available(i)>0) a->mask|=1<<i;
    return;
fail:
    FreeLibrary(a->dll);
    memset(a,0,sizeof(*a));
}

/* NV_ENC_PRESET_P1..P7_GUID */
static const GCL_GUID GUID_P1 = { 0xfc0a8d3e, 0x45f8, 0x4cf8, { 0x80,0xc7,0x29,0x88,0x71,0x59,0x0e,0xbf } };
static const GCL_GUID GUID_P2 = { 0xf581cfb8, 0x88d6, 0x4381, { 0x93,0xf0,0xdf,0x13,0xf9,0xc2,0x7d,0xab } };
static const GCL_GUID GUID_P3 = { 0x36850110, 0x3a07, 0x441f, { 0x94,0xd5,0x36,0x70,0x63,0x1f,0x91,0xf6 } };
static const GCL_GUID GUID_P4 = { 0x90a7b826, 0xdf06, 0x4862, { 0xb9,0xd2,0xcd,0x6d,0x73,0xa0,0x86,0x81 } };
static const GCL_GUID GUID_P5 = { 0x21c6e6b4, 0x297a, 0x4cba, { 0x99,0x8f,0xb6,0xcb,0xde,0x72,0xad,0xe3 } };
static const GCL_GUID GUID_P6 = { 0x8e75c279, 0x6299, 0x4ab6, { 0x83,0x02,0x0b,0x21,0x5a,0x33,0x5c,0xf5 } };
static const GCL_GUID GUID_P7 = { 0x84848c12, 0x6f71, 0x4c13, { 0x93,0x1b,0x53,0xe2,0x83,0xf5,0x79,0x74 } };

typedef struct {
    void *h_cu;
    pfn_cuModuleLoadData mod_load;
    pfn_cuModuleGetFunction mod_fn;
    pfn_cuModuleUnload mod_unload;
    pfn_cuMemAlloc_v2 mem_alloc;
    pfn_cuMemFree_v2 mem_free;
    pfn_cuMemcpyHtoD_v2 h2d;
    pfn_cuMemcpyDtoH_v2 d2h;
    pfn_cuMemcpyDtoD_v2 d2d;
    pfn_cuMemAllocHost_v2 host_alloc;
    pfn_cuMemFreeHost host_free;
    pfn_cuLaunchKernel launch;
    pfn_cuCtxSynchronize sync;
    pfn_cuCtxSetCurrent ctx_set;
    CUcontext ctx;
    CUmodule mod;
    CUfunction fn_recon;
    CUdeviceptr d_recon;
    uint8_t *recon_y, *recon_uv;
    volatile LONG next_row;
    PTP_WORK work;
    CUfunction fn_dct;
    CUfunction fn_sad;
    CUfunction fn_me;
    CUfunction fn_rgba;
    CUfunction fn_bgra;
    CUfunction fn_iyuv;
    CUstream in_stream;
    CUstream out_stream;

    gcl_avenc_api av;
    int codec; /* 0=H264, 1=HEVC, 2=AV1 */
    int width, height;
    int mb_w, mb_h, total_mbs;
    int qp;
    int qp_intra, qp_inter_p;
    uint32_t gop_len;       /* 1 = all-IDR, >1 = IDR + P-frames */
    uint32_t frame_in_gop;
    int frame_num;
    int cur_is_p;
    int has_ref;
    uint32_t rc_mode;       /* 0=CONSTQP, 1=VBR, 2=CBR */
    uint32_t avg_bitrate;   /* bits/sec */
    uint32_t fps_num, fps_den;
    int idr_id;
    int initialized;
    char last_err[128];

    /* Reusable GPU buffers */
    CUdeviceptr d_nv12;
    CUdeviceptr d_ref_nv12;
    size_t d_nv12_sz;
    CUdeviceptr d_raw;
    size_t d_raw_sz;
    CUdeviceptr d_y_ac, d_y_dc, d_uv_ac, d_uv_dc, d_mb_skip, d_mb_mv;
    /* Pinned host readback buffers */
    int16_t *h_y_ac, *h_y_dc, *h_uv_ac, *h_uv_dc, *h_mb_mv;
    uint8_t *h_mb_skip;
    size_t y_ac_sz, y_dc_sz, uv_ac_sz, uv_dc_sz, mb_skip_sz, mb_mv_sz;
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
    uint32_t frame_idx;
    uint32_t num_slices;
    uint64_t timestamp;
    uint64_t duration;
    uint32_t avg_qp;
    uint32_t pic_type; /* 0x3 = IDR, 0x0 = P */
} gcl_enc_buf_t;

static VOID CALLBACK gcl_enc_worker(PTP_CALLBACK_INSTANCE instance, PVOID arg, PTP_WORK work) {
    (void)instance; (void)work;
    gcl_enc_t *e = (gcl_enc_t *)arg;
    for (;;) {
        int r = (int)InterlockedIncrement(&e->next_row) - 1;
        if (r >= e->mb_h) break;
        if (e->cur_is_p) {
            e->row_lens[r] = gcl_h264_encode_p_row_slice(
                e->row_bufs[r], e->row_cap,
                e->h_y_ac, e->h_y_dc, e->h_uv_ac, e->h_uv_dc, e->recon_y, e->recon_uv,
                e->h_mb_skip, e->h_mb_mv, e->mb_w, r, e->qp, e->frame_num);
        } else {
            e->row_lens[r] = gcl_h264_encode_row_slice(
                e->row_bufs[r], e->row_cap,
                e->h_y_ac, e->h_y_dc, e->h_uv_ac, e->h_uv_dc, e->recon_y, e->recon_uv,
                e->mb_w, r, e->qp, e->idr_id);
        }
    }
}

/* Separate read and write surfaces keep motion compensation race-free.
 * DC buffers are free after quantization and hold the prediction bytes. */
static int enc_reconstruct(gcl_enc_t *e) {
    if (!e->cur_is_p) {
        memset(e->h_mb_skip, 0, e->mb_skip_sz);
        memset(e->h_mb_mv, 0, e->mb_mv_sz);
    }
    if (e->h2d(e->d_y_ac,e->h_y_ac,e->y_ac_sz) ||
        e->h2d(e->d_uv_ac,e->h_uv_ac,e->uv_ac_sz) ||
        e->h2d(e->d_y_dc,e->recon_y,e->mb_skip_sz) ||
        e->h2d(e->d_uv_dc,e->recon_uv,e->mb_mv_sz) ||
        e->h2d(e->d_mb_skip,e->h_mb_skip,e->mb_skip_sz) ||
        e->h2d(e->d_mb_mv,e->h_mb_mv,e->mb_mv_sz)) return -1;
    int pitch = e->mb_w*16;
    CUdeviceptr ref_uv = e->d_ref_nv12 + (size_t)pitch*e->height;
    CUdeviceptr out_uv = e->d_recon + (size_t)pitch*e->height;
    void *args[] = { &e->d_y_ac,&e->d_uv_ac,&e->d_y_dc,&e->d_uv_dc,
        &e->d_mb_skip,&e->d_mb_mv,&e->d_ref_nv12,&pitch,&ref_uv,&pitch,
        &e->d_recon,&pitch,&out_uv,&pitch,&e->mb_w,&e->mb_h,&e->width,&e->height,&e->qp };
    if (e->launch(e->fn_recon,(unsigned)e->total_mbs,1,1,32,1,1,0,NULL,args,NULL) || e->sync()) return -1;
    CUdeviceptr old = e->d_ref_nv12;
    e->d_ref_nv12 = e->d_recon;
    e->d_recon = old;
    e->has_ref = 1;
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
    e->d2d        = (pfn_cuMemcpyDtoD_v2)GetProcAddress(h, "cuMemcpyDtoD_v2");
    e->host_alloc = (pfn_cuMemAllocHost_v2)GetProcAddress(h, "cuMemAllocHost_v2");
    e->host_free  = (pfn_cuMemFreeHost)GetProcAddress(h, "cuMemFreeHost");
    e->launch     = (pfn_cuLaunchKernel)GetProcAddress(h, "cuLaunchKernel");
    e->sync       = (pfn_cuCtxSynchronize)GetProcAddress(h, "cuCtxSynchronize");
    e->ctx_set    = (pfn_cuCtxSetCurrent)GetProcAddress(h, "cuCtxSetCurrent");
    if (!e->mod_load || !e->mod_fn || !e->mem_alloc || !e->launch) return -2;
    if (!e->sync || !e->h2d || !e->d2h || !e->host_alloc || !e->host_free || !e->mem_free) return -2;
    if (e->ctx && (!e->ctx_set || e->ctx_set(e->ctx))) return -2;
    if (getenv("GCL6_VIDEO_TRACE")) {
        int id = -1;
        int (*getdev)(int *) = (int (*)(int *))GetProcAddress(h,"cuCtxGetDevice");
        if (getdev && !getdev(&id)) fprintf(stderr,"[GCL6 VIDEO] encoder gpu=%d\n",id);
    }
    if (e->mod_load(&e->mod, g_gcl_video_cubin) != 0) return -3;
    if (e->mod_fn(&e->fn_dct, e->mod, "k_enc_mb_dct_quant") != 0) return -4;
    if (e->mod_fn(&e->fn_rgba, e->mod, "k_rgba_to_nv12_v") != 0) return -5;
    (void)e->mod_fn(&e->fn_sad, e->mod, "k_enc_mb_sad_skip");
    (void)e->mod_fn(&e->fn_recon, e->mod, "k_dec_mb_idct_recon");
    (void)e->mod_fn(&e->fn_me, e->mod, "k_enc_me_p16x16");
    (void)e->mod_fn(&e->fn_bgra, e->mod, "k_bgra_to_nv12_v");
    (void)e->mod_fn(&e->fn_iyuv, e->mod, "k_iyuv_to_nv12_v");
    return 0;
}

static void enc_free_work(gcl_enc_t *e) {
    if (e->av.ctx) e->av.close(e->av.ctx);
    e->av.ctx=NULL; e->av.eos=0;
    free(e->av.host); e->av.host=NULL; e->av.capacity=0;
    if (e->work) { WaitForThreadpoolWorkCallbacks(e->work,FALSE); CloseThreadpoolWork(e->work); e->work=NULL; }
    if (e->d_recon) { e->mem_free(e->d_recon); e->d_recon=0; }
    if (e->recon_y) { e->host_free(e->recon_y); e->recon_y=NULL; }
    if (e->recon_uv) { e->host_free(e->recon_uv); e->recon_uv=NULL; }
    if (e->d_nv12)     { e->mem_free(e->d_nv12); e->d_nv12 = 0; }
    if (e->d_ref_nv12) { e->mem_free(e->d_ref_nv12); e->d_ref_nv12 = 0; }
    if (e->d_raw)      { e->mem_free(e->d_raw);  e->d_raw = 0; e->d_raw_sz = 0; }
    if (e->d_y_ac)     { e->mem_free(e->d_y_ac); e->d_y_ac = 0; }
    if (e->d_y_dc)     { e->mem_free(e->d_y_dc); e->d_y_dc = 0; }
    if (e->d_uv_ac)    { e->mem_free(e->d_uv_ac); e->d_uv_ac = 0; }
    if (e->d_uv_dc)    { e->mem_free(e->d_uv_dc); e->d_uv_dc = 0; }
    if (e->d_mb_skip)  { e->mem_free(e->d_mb_skip); e->d_mb_skip = 0; }
    if (e->d_mb_mv)    { e->mem_free(e->d_mb_mv); e->d_mb_mv = 0; }
    if (e->h_y_ac)     { e->host_free(e->h_y_ac); e->h_y_ac = NULL; }
    if (e->h_y_dc)     { e->host_free(e->h_y_dc); e->h_y_dc = NULL; }
    if (e->h_uv_ac)    { e->host_free(e->h_uv_ac); e->h_uv_ac = NULL; }
    if (e->h_uv_dc)    { e->host_free(e->h_uv_dc); e->h_uv_dc = NULL; }
    if (e->h_mb_skip)  { e->host_free(e->h_mb_skip); e->h_mb_skip = NULL; }
    if (e->h_mb_mv)    { e->host_free(e->h_mb_mv); e->h_mb_mv = NULL; }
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
    e->qp = e->qp_intra = e->qp_inter_p = 24;
    e->gop_len = 1U;
    e->fps_num = 30;
    e->fps_den = 1;
    strcpy(e->last_err, "OK");
    SYSTEM_INFO si; GetSystemInfo(&si);
    e->num_threads = (int)si.dwNumberOfProcessors;
    if (e->num_threads < 1) e->num_threads = 1;
    if (e->num_threads > 16) e->num_threads = 16;
    if (enc_load_cuda(e) != 0) {
        free(e);
        return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    }
    enc_av_load(&e->av);
    *encoder = e;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncOpenEncodeSession(void *device, uint32_t devType, void **encoder) {
    struct { uint32_t ver, dt; void *dev; } p = { 0, devType, device };
    return gcl_nvEncOpenEncodeSessionEx(&p, encoder);
}

static int enc_codec(void *encoder, GCL_GUID guid) {
    const gcl_enc_t *e=(const gcl_enc_t *)encoder;
    if (!memcmp(&guid,&GUID_H264,sizeof(guid))) return 0;
    if (!e) return -1;
    if ((e->av.mask&2) && !memcmp(&guid,&GUID_HEVC,sizeof(guid))) return 1;
    if ((e->av.mask&4) && !memcmp(&guid,&GUID_AV1,sizeof(guid))) return 2;
    return -1;
}
static const GCL_GUID *enc_profile(int codec) {
    return codec==1 ? &GUID_HEVC_MAIN : codec==2 ? &GUID_AV1_MAIN : &GUID_H264_BASE;
}
static int NVENCAPI gcl_nvEncGetEncodeGUIDCount(void *encoder, uint32_t *count) {
    if (!encoder || !count) return NV_ENC_ERR_INVALID_PTR;
    int mask=((gcl_enc_t *)encoder)->av.mask;
    *count=1U+!!(mask&2)+!!(mask&4);
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodeGUIDs(void *encoder, GCL_GUID *guids, uint32_t arrSz, uint32_t *count) {
    if (!encoder || !count || !guids) return NV_ENC_ERR_INVALID_PTR;
    const GCL_GUID *all[]={&GUID_H264,&GUID_HEVC,&GUID_AV1};
    *count=0;
    for(int i=0;i<3 && *count<arrSz;++i)
        if(enc_codec(encoder,*all[i])>=0) guids[(*count)++]=*all[i];
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncGetEncodeProfileGUIDCount(void *encoder, GCL_GUID guid, uint32_t *count) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    (void)encoder;
    if (!count) return NV_ENC_ERR_INVALID_PTR;
    *count = 1;
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodeProfileGUIDs(void *encoder, GCL_GUID guid, GCL_GUID *arr, uint32_t sz, uint32_t *count) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    (void)encoder;
    if (!count) return NV_ENC_ERR_INVALID_PTR;
    if (arr && sz >= 1) arr[0] = *enc_profile(codec);
    *count = 1;
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetInputFormatCount(void *encoder, GCL_GUID guid, uint32_t *count) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    (void)encoder; (void)guid; if (count) *count = 5; return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetInputFormats(void *encoder, GCL_GUID guid, int *fmts, uint32_t sz, uint32_t *count) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    (void)encoder; (void)guid;
    if (fmts && sz >= 1) fmts[0] = 0x1;        /* NV_ENC_BUFFER_FORMAT_NV12 */
    if (fmts && sz >= 2) fmts[1] = 0x10;       /* NV_ENC_BUFFER_FORMAT_YV12 */
    if (fmts && sz >= 3) fmts[2] = 0x100;      /* NV_ENC_BUFFER_FORMAT_IYUV */
    if (fmts && sz >= 4) fmts[3] = 0x01000000; /* NV_ENC_BUFFER_FORMAT_ARGB (BGRA LE) */
    if (fmts && sz >= 5) fmts[4] = 0x10000000; /* NV_ENC_BUFFER_FORMAT_ABGR (RGBA LE) */
    if (count) *count = 5;
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodeCaps(void *encoder, GCL_GUID guid, void *capsParam, int *capsVal) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    (void)encoder; (void)guid;
    if (!capsParam || !capsVal) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_CAPS_PARAM: +0x00 version, +0x04 capsToQuery */
    uint32_t q = *(uint32_t *)((uint8_t *)capsParam + 0x04);
    int v = 0;
    /* NV_ENC_CAPS values from nv-codec-headers 12.2. */
    if (codec) {
        switch(q) {
        case 1: v=1; break; /* VBR */
        case 16: case 17: v=4096; break;
        case 45: case 46: v=64; break;
        case 31: v=65536; break;
        default: break;
        }
        *capsVal=v;
        return NV_ENC_SUCCESS;
    }
    switch (q) {
        case 0:  v = 0; break;       /* NUM_MAX_BFRAMES */
        case 1:  v = 0x03; break;    /* SUPPORTED_RATECONTROL_MODES (CONSTQP|VBR|CBR) */
        case 5:  v = 1; break;       /* SUPPORT_QPELMV */
        case 19: v = 1; break;       /* SUPPORT_DYN_RES_CHANGE */
        case 20: v = 1; break;       /* SUPPORT_DYN_BITRATE_CHANGE */
        case 21: v = 1; break;       /* SUPPORT_DYN_FORCE_CONSTQP */
        case 16: v = (memcmp(&guid, &GUID_H264, sizeof(GCL_GUID)) == 0) ? 4096 : 8192; break; /* WIDTH_MAX */
        case 17: v = (memcmp(&guid, &GUID_H264, sizeof(GCL_GUID)) == 0) ? 4096 : 8192; break; /* HEIGHT_MAX */
        case 31: v = 65536; break;   /* MB_NUM_MAX */
        case 32: v = 4000000; break; /* MB_PER_SEC_MAX */
        case 45: v = 64; break;      /* WIDTH_MIN */
        case 46: v = 64; break;      /* HEIGHT_MIN */
        case 30: v = 1; break;       /* ASYNC_ENCODE_SUPPORT */
        case 26: v = 1; break;       /* SUPPORT_CUSTOM_VBV_BUF_SIZE */
        case 27: v = 1; break;       /* SUPPORT_DYNAMIC_SLICE_MODE */
        case 24: v = 1; break;       /* SUPPORT_CONSTRAINED_ENCODING */
        default: v = 0; break;
    }
    *capsVal = v;
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodePresetCount(void *encoder, GCL_GUID guid, uint32_t *count) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    (void)encoder; (void)guid; if (count) *count = 7; return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodePresetGUIDs(void *encoder, GCL_GUID guid, GCL_GUID *arr, uint32_t sz, uint32_t *count) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    (void)encoder; (void)guid;
    static const GCL_GUID presets[7] = {
        { 0xfc0a8d3e, 0x45f8, 0x4cf8, { 0x80,0xc7,0x29,0x88,0x71,0x59,0x0e,0xbf } },
        { 0xf581cfb8, 0x88d6, 0x4381, { 0x93,0xf0,0xdf,0x13,0xf9,0xc2,0x7d,0xab } },
        { 0x36850110, 0x3a07, 0x441f, { 0x94,0xd5,0x36,0x70,0x63,0x1f,0x91,0xf6 } },
        { 0x90a7b826, 0xdf06, 0x4862, { 0xb9,0xd2,0xcd,0x6d,0x73,0xa0,0x86,0x81 } },
        { 0x21c6e6b4, 0x297a, 0x4cba, { 0x99,0x8f,0xb6,0xcb,0xde,0x72,0xad,0xe3 } },
        { 0x8e75c279, 0x6299, 0x4ab6, { 0x83,0x02,0x0b,0x21,0x5a,0x33,0x5c,0xf5 } },
        { 0x84848c12, 0x6f71, 0x4c13, { 0x93,0x1b,0x53,0xe2,0x83,0xf5,0x79,0x74 } }
    };
    if (arr) {
        uint32_t n = sz < 7 ? sz : 7;
        for (uint32_t i = 0; i < n; i++) arr[i] = presets[i];
    }
    if (count) *count = 7;
    return NV_ENC_SUCCESS;
}
static void enc_fill_preset_config(void *presetCfg,int codec) {
    if (!presetCfg) return;
    /* NV_ENC_PRESET_CONFIG: +0x00 version(4), +0x08 NV_ENC_CONFIG presetCfg */
    /* NV_ENC_CONFIG: +0x00 ver, +0x04 profileGUID(16), +0x14 gopLength(4), +0x18 frameIntervalP(4),
     * +0x28 rcParams: +0x00 version, +0x04 rateControlMode, +0x08 constQP(3*4), +0x14 averageBitRate */
    uint8_t *c = (uint8_t *)presetCfg + 0x08;
    memcpy(c + 0x04, enc_profile(codec), sizeof(GCL_GUID));
    *(uint32_t *)(c + 0x14) = 1U;  /* gopLength */
    *(int32_t *)(c + 0x18)  = 1;   /* frameIntervalP */
    *(uint32_t *)(c + 0x2c) = 0U;  /* CONSTQP */
    *(uint32_t *)(c + 0x30) = 24U; /* constQP.qpInterP */
    *(uint32_t *)(c + 0x34) = 24U; /* constQP.qpInterB */
    *(uint32_t *)(c + 0x38) = 24U; /* constQP.qpIntra */
}
static int NVENCAPI gcl_nvEncGetEncodePresetConfig(void *encoder, GCL_GUID guid, GCL_GUID preset, void *cfg) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    (void)encoder; (void)guid; (void)preset;
    enc_fill_preset_config(cfg,codec);
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodePresetConfigEx(void *encoder, GCL_GUID guid, GCL_GUID preset, uint32_t tuningInfo, void *cfg) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    (void)encoder; (void)guid; (void)preset; (void)tuningInfo;
    enc_fill_preset_config(cfg,codec);
    return NV_ENC_SUCCESS;
}
static void enc_apply_config(gcl_enc_t *e, const uint8_t *cfg) {
    if (!e || !cfg) return;
    uint32_t gopLen = *(const uint32_t *)(cfg + 0x14);
    if (gopLen == 0xFFFFFFFFU) e->gop_len = 30U;
    else if (gopLen >= 1U) e->gop_len = gopLen;
    uint32_t rcMode = *(const uint32_t *)(cfg + 0x2c);
    uint32_t qpInterP = *(const uint32_t *)(cfg + 0x30);
    uint32_t qpIntra = *(const uint32_t *)(cfg + 0x38);
    uint32_t avgBr = *(const uint32_t *)(cfg + 0x3c);
    e->rc_mode = rcMode;
    e->avg_bitrate = avgBr;
    if (rcMode == 0) {
        /* FFmpeg's -qp sets the P quantizer and may scale I separately.
         * Old in-tree fixtures construct an unversioned partial config. */
        int versioned = (*(const uint32_t *)cfg != 0);
        if (qpIntra <= 51 && (versioned || qpIntra)) e->qp_intra = (int)qpIntra;
        if (qpInterP <= 51 && (versioned || qpInterP)) e->qp_inter_p = (int)qpInterP;
    } else if ((rcMode == 1 || rcMode == 2) && avgBr > 0) {
        /* Pick sensible initial QP from bits-per-pixel */
        double fps = (e->fps_den > 0 && e->fps_num > 0) ? ((double)e->fps_num / (double)e->fps_den) : 30.0;
        double bpp = (double)avgBr / (fps * (double)(e->width * e->height > 0 ? e->width * e->height : 1));
        int init_qp = (bpp >= 0.4) ? 18 : (bpp >= 0.15) ? 24 : (bpp >= 0.06) ? 30 : 36;
        e->qp = init_qp;
    }
}

static int NVENCAPI gcl_nvEncInitializeEncoder(void *encoder, void *initParams) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !initParams) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_INITIALIZE_PARAMS (x64):
     * +0x00 version(4), +0x04 encodeGUID(16), +0x14 presetGUID(16),
     * +0x24 encodeWidth(4), +0x28 encodeHeight(4) */
    uint8_t *p = (uint8_t *)initParams;
    static const GCL_GUID GUID_ZERO = { 0, 0, 0, { 0,0,0,0,0,0,0,0 } };
    GCL_GUID guid;
    memcpy(&guid,p+4,sizeof(guid));
    int codec=memcmp(&guid,&GUID_ZERO,sizeof(guid)) ? enc_codec(e,guid) : 0;
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    uint32_t w = *(uint32_t *)(p + 0x24);
    uint32_t h = *(uint32_t *)(p + 0x28);
    if (!w || !h || ((w | h) & 1U) || w > 4096 || h > 4096) return NV_ENC_ERR_INVALID_PARAM;
    uint32_t fn = *(uint32_t *)(p + 0x34);
    uint32_t fd = *(uint32_t *)(p + 0x38);
    e->fps_num = fn ? fn : 30U;
    e->fps_den = fd ? fd : 1U;
    e->initialized = 0;
    enc_free_work(e);
    e->codec = codec;
    e->width = (int)w;
    e->height = (int)h;
    e->mb_w = (e->width + 15) / 16;
    e->mb_h = (e->height + 15) / 16;
    e->total_mbs = e->mb_w * e->mb_h;
    e->idr_id = 0;
    e->frame_in_gop = 0;
    e->frame_num = 0;
    e->has_ref = 0;
    const uint8_t *encCfg = *(const uint8_t **)(p + 0x58);
    if (encCfg) enc_apply_config(e, encCfg);

    if (codec) {
        static const GCL_GUID auto_profile={0xbfd6f8e7,0x233c,0x4341,{0x8b,0x3e,0x48,0x18,0x52,0x38,0x03,0xf4}};
        if(encCfg && memcmp(encCfg+4,&GUID_ZERO,16) && memcmp(encCfg+4,&auto_profile,16)
           && memcmp(encCfg+4,enc_profile(codec),16)) return NV_ENC_ERR_INVALID_PARAM;
        if(w<64 || h<64 || (codec==1 && ((w|h)&7U)) ||
           e->fps_num>INT_MAX || e->fps_den>INT_MAX || e->gop_len>INT_MAX ||
           (encCfg && *(int32_t *)(encCfg+0x18)>1) || e->rc_mode>1 ||
           (e->rc_mode==1 && (!e->avg_bitrate || e->avg_bitrate>INT_MAX))) {
            strcpy(e->last_err,"CPU codec requires 8-bit 4:2:0, no B frames and constant quality or VBR");
            return NV_ENC_ERR_INVALID_PARAM;
        }
        e->av.ctx=e->av.open(codec,w,h,e->fps_num,e->fps_den,e->rc_mode?-1:e->qp_inter_p,
                            e->gop_len,e->rc_mode?(int)e->avg_bitrate:0);
        if(!e->av.ctx) {
            strcpy(e->last_err,"Could not initialize CPU codec");
            return NV_ENC_ERR_UNSUPPORTED_DEVICE;
        }
        e->d_nv12_sz=(size_t)w*h*3/2;
        if(e->mem_alloc(&e->d_nv12,e->d_nv12_sz)) {
            enc_free_work(e);
            return NV_ENC_ERR_OUT_OF_MEMORY;
        }
        fprintf(stderr,"[GCL6 VIDEO] CPU encoder=%s width=%u height=%u quality=%d gop=%u bitrate=%u\n",
                codec==1?"libkvazaar":"libaom-av1",w,h,e->rc_mode?-1:e->qp_inter_p,e->gop_len,e->rc_mode?e->avg_bitrate:0);
        e->initialized=1;
        return NV_ENC_SUCCESS;
    }

    const char *opt = getenv("GCL6_OPEN_LOOP");
    int closed = e->gop_len > 1 && e->fn_me && e->fn_recon && !(opt && !strcmp(opt,"1"));
    size_t ref_size = closed ? (size_t)e->total_mbs*384 : (size_t)w*h*3/2;
    if (closed && (e->mem_alloc(&e->d_recon,ref_size) ||
                   e->host_alloc((void**)&e->recon_y,((size_t)e->total_mbs+15)&~(size_t)15) ||
                   e->host_alloc((void**)&e->recon_uv,((size_t)e->total_mbs*4+15)&~(size_t)15)))
        return NV_ENC_ERR_OUT_OF_MEMORY;
    if (getenv("GCL6_VIDEO_TRACE")) fprintf(stderr,"[GCL6 VIDEO] closed=%d gop=%u qp=%d/%d\n",closed,e->gop_len,e->qp_intra,e->qp_inter_p);
    e->work = CreateThreadpoolWork(gcl_enc_worker,e,NULL);
    e->d_nv12_sz  = (size_t)w * h * 3 / 2;
    e->y_ac_sz    = (size_t)e->total_mbs * 256 * sizeof(int16_t);
    e->y_dc_sz    = (size_t)e->total_mbs * 16  * sizeof(int16_t);
    e->uv_ac_sz   = (size_t)e->total_mbs * 128 * sizeof(int16_t);
    e->uv_dc_sz   = (size_t)e->total_mbs * 8   * sizeof(int16_t);
    e->mb_skip_sz = ((size_t)e->total_mbs + 15) & ~(size_t)15;
    e->mb_mv_sz   = (((size_t)e->total_mbs * 2 * sizeof(int16_t)) + 15) & ~(size_t)15;

    if (e->mem_alloc(&e->d_nv12, e->d_nv12_sz) != 0 ||
        e->mem_alloc(&e->d_ref_nv12, ref_size) != 0 ||
        e->mem_alloc(&e->d_y_ac, e->y_ac_sz) != 0 ||
        e->mem_alloc(&e->d_y_dc, e->y_dc_sz) != 0 ||
        e->mem_alloc(&e->d_uv_ac, e->uv_ac_sz) != 0 ||
        e->mem_alloc(&e->d_uv_dc, e->uv_dc_sz) != 0 ||
        e->mem_alloc(&e->d_mb_skip, e->mb_skip_sz) != 0 ||
        e->mem_alloc(&e->d_mb_mv, e->mb_mv_sz) != 0) return NV_ENC_ERR_OUT_OF_MEMORY;

    if (e->host_alloc((void **)&e->h_y_ac, e->y_ac_sz) != 0 ||
        e->host_alloc((void **)&e->h_y_dc, e->y_dc_sz) != 0 ||
        e->host_alloc((void **)&e->h_uv_ac, e->uv_ac_sz) != 0 ||
        e->host_alloc((void **)&e->h_uv_dc, e->uv_dc_sz) != 0 ||
        e->host_alloc((void **)&e->h_mb_skip, e->mb_skip_sz) != 0 ||
        e->host_alloc((void **)&e->h_mb_mv, e->mb_mv_sz) != 0) return NV_ENC_ERR_OUT_OF_MEMORY;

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
    if (e->codec && (w!=(uint32_t)e->width || h!=(uint32_t)e->height ||
        (fmt!=1U && fmt!=0x10U && fmt!=0x100U && fmt!=0x01000000U && fmt!=0x10000000U)))
        return NV_ENC_ERR_INVALID_PARAM;
    gcl_enc_buf_t *ib = (gcl_enc_buf_t *)calloc(1, sizeof(*ib));
    if (!ib) return NV_ENC_ERR_OUT_OF_MEMORY;
    ib->width = w; ib->height = h; ib->fmt = fmt;
    ib->pitch = (fmt == 0x01000000U || fmt == 0x10000000U) ? (w * 4) : w;
    ib->cap = (size_t)ib->pitch * ((fmt == 0x01000000U || fmt == 0x10000000U) ? h : (h * 3 / 2));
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

/* The SAD budget applies to a 16x16 luma block. Doubling it at QP 25
 * discarded visible residuals on P frames. Keep the QP 24 budget up to
 * QP 30, then grow it by half a level per pixel per step. Preserve the
 * existing rate control feedback for bitrate-constrained sessions. */
static int gcl_enc_skip_sad_y(int qp, uint32_t rc_mode) {
    if (qp <= 16) return 128;
    if (rc_mode != 0U) return qp <= 24 ? 512 : (qp <= 32 ? 1024 : 2048);
    if (qp <= 30) return 512;
    if (qp >= 42) return 2048;
    return 512 + 128 * (qp - 30);
}

static int enc_cpu_packet(gcl_enc_t *e,gcl_enc_buf_t *bs,const uint8_t *host,
                          CUdeviceptr device,int pitch,uint32_t flags,uint32_t index,
                          uint64_t ts,uint64_t duration,HANDLE event) {
    int key=0;
    if(!e->av.ctx || e->av.eos || pitch<e->width || pitch>65536) return NV_ENC_ERR_INVALID_PARAM;
    if(!host) {
        size_t bytes=(size_t)pitch*e->height*3/2;
        if(!device || e->sync()) return NV_ENC_ERR_INVALID_PARAM;
        if(bytes>e->av.capacity) {
            void *next=realloc(e->av.host,bytes);
            if(!next) return NV_ENC_ERR_OUT_OF_MEMORY;
            e->av.host=next; e->av.capacity=bytes;
        }
        if(e->d2h(e->av.host,device,bytes)) return NV_ENC_ERR_INVALID_PARAM;
        host=e->av.host;
    }
    int n=e->av.frame(e->av.ctx,host,pitch,!!(flags&3U),bs->data,(int)bs->cap,&key);
    if(n<=0 || (size_t)n>bs->cap) {
        snprintf(e->last_err,sizeof(e->last_err),"CPU encode failed (%d)",n);
        return NV_ENC_ERR_INVALID_PARAM;
    }
    bs->sz=(size_t)n; bs->frame_idx=index; bs->timestamp=ts; bs->duration=duration;
    bs->num_slices=1U; bs->pic_type=key?3U:0U; bs->avg_qp=e->rc_mode?0:e->qp_inter_p;
    e->frame_num++;
    if(event) SetEvent(event);
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncEncodePicture(void *encoder, void *p) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !e->initialized || !p) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_PIC_PARAMS (x64):
     * +0x00 ver, +0x04 inputWidth, +0x08 inputHeight, +0x0c inputPitch,
     * +0x10 encodePicFlags, +0x14 frameIdx, +0x18 inputTimeStamp, +0x20 inputDuration,
     * +0x28 inputBuffer, +0x30 outputBitstream, +0x38 completionEvent, +0x40 bufferFmt */
    uint8_t *b = (uint8_t *)p;
    uint32_t picFlags = *(uint32_t *)(b + 0x10);
    uint32_t frameIdx = *(uint32_t *)(b + 0x14);
    uint64_t inTs     = *(uint64_t *)(b + 0x18);
    uint64_t inDur    = *(uint64_t *)(b + 0x20);
    gcl_enc_buf_t *ib = *(gcl_enc_buf_t **)(b + 0x28);
    gcl_enc_buf_t *bs = *(gcl_enc_buf_t **)(b + 0x30);
    HANDLE compEv     = *(HANDLE *)(b + 0x38);
    uint32_t picFmt   = *(uint32_t *)(b + 0x40);
    if (picFlags & 0x8U /* NV_ENC_PIC_FLAG_EOS */) {
        if(e->codec && !e->av.eos) {
            if(e->av.flush(e->av.ctx)!=0) return NV_ENC_ERR_INVALID_PARAM;
            e->av.eos=1;
            if(getenv("GCL6_VIDEO_TRACE")) fprintf(stderr,"[GCL6 VIDEO] CPU EOS frames=%d\n",e->frame_num);
        }
        if (compEv) SetEvent(compEv);
        return NV_ENC_SUCCESS;
    }
    if (!ib || !bs || !e->initialized) return NV_ENC_ERR_INVALID_PARAM;
    bs->sz = 0;
    uint32_t fmt = picFmt ? picFmt : ib->fmt;
    if (!fmt) fmt = 1U; /* NV12 */
    int in_pitch = *(int *)(b + 0x0c);
    if (in_pitch <= 0) in_pitch = (int)ib->pitch;

    if(e->codec) {
        if(ib->width!=(uint32_t)e->width || ib->height!=(uint32_t)e->height ||
           ib->fmt!=fmt || in_pitch!=(int)ib->pitch || in_pitch<e->width || in_pitch>65536)
            return NV_ENC_ERR_INVALID_PARAM;
        if(fmt==1U)
            return enc_cpu_packet(e,bs,ib->is_registered?NULL:ib->data,ib->dev_ptr,
                                  in_pitch,picFlags,frameIdx,inTs,inDur,compEv);
        if(fmt!=0x10U && fmt!=0x100U && fmt!=0x01000000U && fmt!=0x10000000U)
            return NV_ENC_ERR_INVALID_PARAM;
        if((fmt==0x01000000U || fmt==0x10000000U) && in_pitch<4*e->width)
            return NV_ENC_ERR_INVALID_PARAM;
    }
    CUdeviceptr y_va = 0, uv_va = 0;
    int y_pitch = in_pitch;
    if (fmt == 0x01000000U || fmt == 0x10000000U || fmt == 0x100U || fmt == 0x10U) {
        size_t need = (fmt == 0x01000000U || fmt == 0x10000000U)
            ? (size_t)in_pitch * (size_t)e->height
            : (size_t)in_pitch * (size_t)e->height * 3 / 2;
        CUdeviceptr src_va = 0;
        if (ib->is_registered && ib->dev_ptr) {
            src_va = ib->dev_ptr;
        } else {
            if (need > e->d_raw_sz) {
                if (e->d_raw) e->mem_free(e->d_raw);
                if (e->mem_alloc(&e->d_raw, need) != 0) return NV_ENC_ERR_OUT_OF_MEMORY;
                e->d_raw_sz = need;
            }
            if (e->h2d(e->d_raw, ib->data, need)) return NV_ENC_ERR_INVALID_PARAM;
            src_va = e->d_raw;
        }
        y_va = e->d_nv12;
        y_pitch = e->width;
        uv_va = y_va + (size_t)e->width * e->height;
        int uv_p = y_pitch;
        unsigned gx = (unsigned)((e->width + 15) / 16);
        unsigned gy = (unsigned)((e->height + 15) / 16);
        if (fmt == 0x01000000U && e->fn_bgra) {
            void *cargs[] = { &src_va, &in_pitch, &y_va, &y_pitch, &uv_va, &uv_p, &e->width, &e->height };
            if (e->launch(e->fn_bgra, gx, gy, 1, 16, 16, 1, 0, e->in_stream, cargs, NULL)) return NV_ENC_ERR_INVALID_PARAM;
        } else if (fmt == 0x10000000U && e->fn_rgba) {
            void *cargs[] = { &src_va, &in_pitch, &y_va, &y_pitch, &uv_va, &uv_p, &e->width, &e->height };
            if (e->launch(e->fn_rgba, gx, gy, 1, 16, 16, 1, 0, e->in_stream, cargs, NULL)) return NV_ENC_ERR_INVALID_PARAM;
        } else if ((fmt == 0x100U || fmt == 0x10U) && e->fn_iyuv) {
            int swap_uv = (fmt == 0x10U) ? 1 : 0;
            void *cargs[] = { &src_va, &in_pitch, &y_va, &y_pitch, &uv_va, &uv_p, &e->width, &e->height, &swap_uv };
            if (e->launch(e->fn_iyuv, gx, gy, 1, 16, 16, 1, 0, e->in_stream, cargs, NULL)) return NV_ENC_ERR_INVALID_PARAM;
        } else return NV_ENC_ERR_INVALID_PARAM;
    } else if (ib->is_registered && ib->dev_ptr) {
        y_va = ib->dev_ptr;
        uv_va = y_va + (size_t)y_pitch * e->height;
    } else {
        size_t need = (size_t)in_pitch * (size_t)e->height * 3 / 2;
        if (need <= e->d_nv12_sz) {
            if (e->h2d(e->d_nv12, ib->data, need)) return NV_ENC_ERR_INVALID_PARAM;
            y_va = e->d_nv12;
        } else {
            if (need > e->d_raw_sz) {
                if (e->d_raw) e->mem_free(e->d_raw);
                if (e->mem_alloc(&e->d_raw, need) != 0) return NV_ENC_ERR_OUT_OF_MEMORY;
                e->d_raw_sz = need;
            }
            if (e->h2d(e->d_raw, ib->data, need)) return NV_ENC_ERR_INVALID_PARAM;
            y_va = e->d_raw;
        }
        uv_va = y_va + (size_t)y_pitch * e->height;
    }

    if(e->codec) return enc_cpu_packet(e,bs,NULL,y_va,y_pitch,picFlags,frameIdx,inTs,inDur,compEv);
    int force_idr = ((picFlags & 0x3U) != 0U) || !e->has_ref || (e->gop_len <= 1U) || (e->frame_in_gop >= e->gop_len);
    e->cur_is_p = (!force_idr && (e->fn_me != NULL || e->fn_sad != NULL)) ? 1 : 0;
    if (e->rc_mode == 0) e->qp = e->cur_is_p ? e->qp_inter_p : e->qp_intra;
    if (!e->cur_is_p) {
        e->frame_in_gop = 0;
        e->frame_num = 0;
    } else {
        e->frame_num = (e->frame_num + 1) & 15;
    }

    int uv_pitch = y_pitch;
    if (e->cur_is_p && e->fn_me) {
        /* Phase 4: Single-pass GPU 3-step Motion Estimation + Skip/P_L0_16x16/I_16x16 + 4x4 FDCT/Quant! */
        CUdeviceptr ref_y = e->d_ref_nv12;
        int ref_p = e->d_recon ? e->mb_w * 16 : e->width;
        CUdeviceptr ref_uv = e->d_ref_nv12 + (size_t)ref_p * e->height;
        int thr_y = gcl_enc_skip_sad_y(e->qp, e->rc_mode);
        int thr_uv = thr_y >> 1;
        void *margs[] = {
            &y_va, &y_pitch, &uv_va, &uv_pitch,
            &ref_y, &ref_p, &ref_uv, &ref_p,
            &e->d_y_ac, &e->d_y_dc, &e->d_uv_ac, &e->d_uv_dc,
            &e->d_mb_skip, &e->d_mb_mv,
            &e->mb_w, &e->mb_h, &e->width, &e->height, &e->qp,
            &thr_y, &thr_uv
        };
        if (e->launch(e->fn_me, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, margs, NULL) != 0) {
            return NV_ENC_ERR_INVALID_PARAM;
        }
        /* Update reference frame AFTER ME finishes (read-only ref during ME prevents cross-MB race!) */
        if (!e->d_recon && e->d_ref_nv12 && e->d2d && y_pitch == e->width) {
            if (e->d2d(e->d_ref_nv12, y_va, e->d_nv12_sz)) return NV_ENC_ERR_INVALID_PARAM;
        } else if (!e->d_recon && e->fn_sad && e->d_ref_nv12) {
            CUdeviceptr null_skip = 0;
            int neg = -1;
            void *sargs[] = {
                &y_va, &y_pitch, &uv_va, &uv_pitch,
                &ref_y, &ref_p, &ref_uv, &ref_p,
                &null_skip, &e->mb_w, &e->mb_h, &e->width, &e->height,
                &neg, &neg
            };
            if (e->launch(e->fn_sad, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, sargs, NULL)) return NV_ENC_ERR_INVALID_PARAM;
        }
        if (e->d2h(e->h_mb_skip, e->d_mb_skip, e->mb_skip_sz)) return NV_ENC_ERR_INVALID_PARAM;
        if (e->d2h(e->h_mb_mv, e->d_mb_mv, e->mb_mv_sz)) return NV_ENC_ERR_INVALID_PARAM;
    } else {
        if (e->cur_is_p) {
            CUdeviceptr ref_y = e->d_ref_nv12;
            CUdeviceptr ref_uv = e->d_ref_nv12 + (size_t)e->width * e->height;
            int ref_p = e->width;
            int thr_y = gcl_enc_skip_sad_y(e->qp, e->rc_mode);
            int thr_uv = thr_y >> 1;
            void *sargs[] = {
                &y_va, &y_pitch, &uv_va, &uv_pitch,
                &ref_y, &ref_p, &ref_uv, &ref_p,
                &e->d_mb_skip, &e->mb_w, &e->mb_h, &e->width, &e->height,
                &thr_y, &thr_uv
            };
            if (e->launch(e->fn_sad, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, sargs, NULL)) return NV_ENC_ERR_INVALID_PARAM;
            memset(e->h_mb_mv, 0, e->mb_mv_sz);
        } else if (!e->d_recon && e->d_ref_nv12 && e->d2d && y_pitch == e->width) {
            if (e->d2d(e->d_ref_nv12, y_va, e->d_nv12_sz)) return NV_ENC_ERR_INVALID_PARAM;
            e->has_ref = 1;
        } else if (!e->d_recon && e->fn_sad && e->d_ref_nv12) {
            CUdeviceptr ref_y = e->d_ref_nv12;
            CUdeviceptr ref_uv = e->d_ref_nv12 + (size_t)e->width * e->height;
            int ref_p = e->width, neg = -1;
            void *sargs[] = {
                &y_va, &y_pitch, &uv_va, &uv_pitch,
                &ref_y, &ref_p, &ref_uv, &ref_p,
                &e->d_mb_skip, &e->mb_w, &e->mb_h, &e->width, &e->height,
                &neg, &neg
            };
            if (e->launch(e->fn_sad, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, sargs, NULL)) return NV_ENC_ERR_INVALID_PARAM;
            e->has_ref = 1;
        }
        void *args[] = {
            &y_va, &y_pitch, &uv_va, &uv_pitch,
            &e->d_y_ac, &e->d_y_dc, &e->d_uv_ac, &e->d_uv_dc,
            &e->mb_w, &e->mb_h, &e->width, &e->height, &e->qp
        };
        if (e->launch(e->fn_dct, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, args, NULL) != 0) {
            return NV_ENC_ERR_INVALID_PARAM;
        }
        if (e->cur_is_p && e->d2h(e->h_mb_skip, e->d_mb_skip, e->mb_skip_sz)) return NV_ENC_ERR_INVALID_PARAM;
    }
    if (e->d2h(e->h_y_ac, e->d_y_ac, e->y_ac_sz)) return NV_ENC_ERR_INVALID_PARAM;
    if (e->d2h(e->h_y_dc, e->d_y_dc, e->y_dc_sz)) return NV_ENC_ERR_INVALID_PARAM;
    if (e->d2h(e->h_uv_ac, e->d_uv_ac, e->uv_ac_sz)) return NV_ENC_ERR_INVALID_PARAM;
    if (e->d2h(e->h_uv_dc, e->d_uv_dc, e->uv_dc_sz)) return NV_ENC_ERR_INVALID_PARAM;
    if (e->sync()) return NV_ENC_ERR_INVALID_PARAM;

    /* Parallel multi-slice CAVLC entropy coding */
    int nt = e->num_threads;
    if (nt > e->mb_h) nt = e->mb_h;
    e->next_row = 0;
    if (e->work) for (int i=1;i<nt;i++) SubmitThreadpoolWork(e->work);
    gcl_enc_worker(NULL,e,NULL);
    if (e->work) WaitForThreadpoolWorkCallbacks(e->work,FALSE);

    /* OUTPUT_SPSPPS alone does not force an IDR. */
    size_t pos = (e->cur_is_p && !(picFlags & 4U)) ? 0 : gcl_h264_write_sps_pps(bs->data, bs->cap, e->width, e->height,e->fps_num,e->fps_den);
    if (pos > bs->cap) return NV_ENC_ERR_INVALID_PARAM;
    for (int r = 0; r < e->mb_h; r++) {
        if (!e->row_lens[r] || e->row_lens[r] > e->row_cap || e->row_lens[r] > bs->cap - pos)
            return NV_ENC_ERR_INVALID_PARAM;
        memcpy(bs->data + pos, e->row_bufs[r], e->row_lens[r]);
        pos += e->row_lens[r];
    }
    if (e->d_recon && enc_reconstruct(e)) { e->has_ref=0; return NV_ENC_ERR_INVALID_PARAM; }
    bs->sz = pos;
    bs->frame_idx = frameIdx;
    bs->num_slices = (uint32_t)e->mb_h;
    bs->timestamp = inTs;
    bs->duration = inDur;
    bs->avg_qp = (uint32_t)e->qp;
    bs->pic_type = e->cur_is_p ? 0x0U /* NV_ENC_PIC_TYPE_P */ : 0x3U /* NV_ENC_PIC_TYPE_IDR */;
    /* Frame-level CBR/VBR QP feedback controller */
    if ((e->rc_mode == 1U || e->rc_mode == 2U) && e->avg_bitrate > 0U) {
        double fps = (e->fps_den > 0U && e->fps_num > 0U) ? ((double)e->fps_num / (double)e->fps_den) : 30.0;
        double target_bytes = (double)e->avg_bitrate / (8.0 * fps);
        if ((double)pos > target_bytes * 1.15 && e->qp < 48) e->qp++;
        else if ((double)pos < target_bytes * 0.85 && e->qp > 12) e->qp--;
    }
    if (!e->cur_is_p) e->idr_id++;
    e->frame_in_gop++;
    if (compEv) SetEvent(compEv);
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncLockBitstream(void *encoder, void *p) {
    (void)encoder; if (!p) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_LOCK_BITSTREAM (x64):
     * +0x00 ver, +0x04 flags, +0x08 outputBitstream, +0x10 sliceOffsets,
     * +0x18 frameIdx, +0x1c hwEncodeStatus, +0x20 numSlices, +0x24 bitstreamSizeInBytes,
     * +0x28 outputTimeStamp, +0x30 outputDuration, +0x38 bitstreamBufferPtr,
     * +0x40 pictureType, +0x44 pictureStruct, +0x48 frameAvgQP */
    uint8_t *b = (uint8_t *)p;
    gcl_enc_buf_t *bs = *(gcl_enc_buf_t **)(b + 0x08);
    if (!bs) return NV_ENC_ERR_INVALID_PARAM;
    *(uint32_t *)(b + 0x18) = bs->frame_idx;
    *(uint32_t *)(b + 0x1c) = 0U;
    *(uint32_t *)(b + 0x20) = bs->num_slices;
    *(uint32_t *)(b + 0x24) = (uint32_t)bs->sz;
    *(uint64_t *)(b + 0x28) = bs->timestamp;
    *(uint64_t *)(b + 0x30) = bs->duration;
    *(void **)(b + 0x38) = bs->data;
    *(uint32_t *)(b + 0x40) = bs->pic_type; /* 0x3=IDR, 0x0=P */
    *(uint32_t *)(b + 0x44) = 0x1U; /* NV_ENC_PIC_STRUCT_FRAME */
    *(uint32_t *)(b + 0x48) = bs->avg_qp;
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
    if(e->codec) {
        if(!e->av.ctx || !dst || !out_sz || !cap || cap>INT_MAX) return NV_ENC_ERR_INVALID_PARAM;
        int n=e->av.headers(e->av.ctx,dst,(int)cap);
        if(n<=0 || (uint32_t)n>cap) return NV_ENC_ERR_INVALID_PARAM;
        *out_sz=(uint32_t)n;
        return NV_ENC_SUCCESS;
    }
    if (dst && cap) {
        size_t n = gcl_h264_write_sps_pps(dst, cap, e->width, e->height,e->fps_num,e->fps_den);
        if (!n || n > cap) return NV_ENC_ERR_INVALID_PARAM;
        if (out_sz) *out_sz = (uint32_t)n;
    }
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncReconfigureEncoder(void *encoder, void *reconfigParams) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !reconfigParams) return NV_ENC_ERR_INVALID_PTR;
    if (e->codec) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    /* NV_ENC_RECONFIGURE_PARAMS: +0x00 version(4), +0x08 NV_ENC_INITIALIZE_PARAMS reInitEncodeParams */
    uint8_t *ip = (uint8_t *)reconfigParams + 0x08;
    uint32_t w = *(uint32_t *)(ip + 0x24);
    uint32_t h = *(uint32_t *)(ip + 0x28);
    if (w && h && ((int)w != e->width || (int)h != e->height)) {
        return gcl_nvEncInitializeEncoder(encoder, ip);
    }
    uint32_t fn = *(uint32_t *)(ip + 0x34);
    uint32_t fd = *(uint32_t *)(ip + 0x38);
    if (fn) e->fps_num = fn;
    if (fd) e->fps_den = fd;
    const uint8_t *encCfg = *(const uint8_t **)(ip + 0x58);
    if (encCfg) enc_apply_config(e, encCfg);
    return NV_ENC_SUCCESS;
}

static const char *NVENCAPI gcl_nvEncGetLastErrorString(void *encoder) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    return (e && e->last_err[0]) ? e->last_err : "OK";
}

static int NVENCAPI gcl_nvEncSetIOCudaStreams(void *encoder, void *inStream, void *outStream) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e) return NV_ENC_ERR_INVALID_PTR;
    e->in_stream = inStream ? *(CUstream *)inStream : NULL;
    e->out_stream = outStream ? *(CUstream *)outStream : NULL;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncStubOk(void) { return NV_ENC_SUCCESS; }

static int NVENCAPI gcl_nvEncDestroyEncoder(void *encoder) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e) return NV_ENC_SUCCESS;
    enc_free_work(e);
    if (e->mod && e->mod_unload) e->mod_unload(e->mod);
    if (e->av.dll) FreeLibrary(e->av.dll);
    free(e);
    return NV_ENC_SUCCESS;
}

__declspec(dllexport) int NVENCAPI NvEncodeAPIGetMaxSupportedVersion(uint32_t *ver) {
    if (!ver) return NV_ENC_ERR_INVALID_PTR;
    *ver = GCL_NVENC_MAX_VERSION;
    return NV_ENC_SUCCESS;
}

__declspec(dllexport) int NVENCAPI NvEncodeAPICreateInstance(void *fnList) {
    if (!fnList) return NV_ENC_ERR_INVALID_PTR;
    void **t = (void **)((uint8_t *)fnList + 0x08);
    for (int i = 0; i < 42; i++) t[i] = (void *)gcl_nvEncStubOk;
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
    t[32] = (void *)gcl_nvEncReconfigureEncoder;
    /* Slot 33 is reserved. Slots 34..36 are ME-only API entries. */
    t[33] = NULL;
    t[37] = (void *)gcl_nvEncGetLastErrorString;
    t[38] = (void *)gcl_nvEncSetIOCudaStreams;
    t[39] = (void *)gcl_nvEncGetEncodePresetConfigEx;
    return NV_ENC_SUCCESS;
}
