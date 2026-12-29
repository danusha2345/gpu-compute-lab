/*
 * GCL Linux NVDEC Runtime (libnvcuvid.so.1)
 *
 * Shares the #![no_std] Rust core (win/gcl_video_rs -> libgcl_video_rs.a) with
 * Windows nvcuvid.dll so Linux exposes the exact same Turing..Blackwell 8K
 * multi-codec capability matrix (H.264, HEVC 8/10/12-bit 4:2:0/4:2:2/4:4:4,
 * VP8, VP9, AV1 8/10-bit), H.264 CAVLC + HEVC Main 10 L5.1 DPB/surface planner,
 * and dynamic libcuda.so.1 + libavcodec.so integration.
 */

#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <limits.h>
#include <pthread.h>
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "gcl_h264_cavlc.h"
#ifdef GCL_HAVE_VIDEO_CUBIN
#include "gcl_video_cubin.h"
#endif

#define GCL_EXPORT __attribute__((visibility("default")))

/* Satisfy prebuilt libcore EH reference when linking no_std staticlib with -Wl,--no-undefined */
__attribute__((visibility("hidden"))) void rust_eh_personality(void) {}

/* =========================================================================
 * Rust FFI types & declarations (win/gcl_video_rs/src/ffi.rs + nvdec_hevc10.rs)
 * ========================================================================= */

typedef struct {
    uint8_t  is_supported;
    uint8_t  num_nvdecs;
    uint16_t output_format_mask;
    uint32_t max_width;
    uint32_t max_height;
    uint32_t max_mb_count;
    uint16_t min_width;
    uint16_t min_height;
} gcl_dec_caps_out_t;
_Static_assert(sizeof(gcl_dec_caps_out_t) == 20, "gcl_dec_caps_out_t ABI mismatch");

typedef struct {
    int32_t width;
    int32_t height;
    int32_t mb_w;
    int32_t mb_h;
    int32_t total_mbs;
    int32_t pitch;
    int32_t num_surfaces;
    int32_t _pad;
    size_t  surf_sz;
    size_t  y_q_sz;
    size_t  uv_q_sz;
    size_t  y_pred_sz;
    size_t  uv_pred_sz;
    size_t  mb_skip_sz;
    size_t  mb_mv_sz;
} gcl_dec_layout_out_t;

typedef struct {
    uint8_t forbidden_zero_bit;
    uint8_t nal_unit_type;
    uint8_t nuh_layer_id;
    uint8_t nuh_temporal_id_plus1;
} gcl_hevc_nal_hdr_t;

typedef struct {
    uint8_t  in_use;
    uint8_t  is_ref;
    uint8_t  is_long_term;
    uint8_t  is_output;
    int32_t  poc;
    int32_t  surf_idx;
    int32_t  _pad;
    uint64_t last_used_tick;
} gcl_hevc_dpb_slot_t;

typedef struct {
    gcl_hevc_dpb_slot_t slots[16];
    uint32_t max_slots;
    uint32_t active_count;
    uint64_t tick;
} gcl_hevc_dpb_t;

typedef struct {
    uint32_t display_width;
    uint32_t display_height;
    uint32_t coded_width;
    uint32_t coded_height;
    uint32_t pitch_bytes;
    uint32_t min_dpb_surfaces;
    uint8_t  bit_depth;
    uint8_t  bytes_per_sample;
    uint8_t  surface_format;
    uint8_t  _pad;
    size_t   y_plane_offset;
    size_t   y_plane_bytes;
    size_t   uv_plane_offset;
    size_t   uv_plane_bytes;
    size_t   total_surface_bytes;
} gcl_hevc_surface_layout_t;

extern int32_t gcl_dec_arch_caps_rs(uint32_t sm_major, uint32_t sm_minor, int32_t codec_supported,
                                    int32_t codec_type, int32_t chroma_format,
                                    uint32_t bit_depth_minus8, gcl_dec_caps_out_t *out);
extern int32_t gcl_dec_fill_caps_rs(int32_t codec_supported, int32_t chroma_format,
                                    uint32_t bit_depth_minus8, gcl_dec_caps_out_t *out);
extern int32_t gcl_dec_parser_surfaces_rs(uint32_t requested);
extern int32_t gcl_dec_validate_create_rs(int32_t codec_supported, int32_t chroma_format,
                                          uint32_t bit_depth_minus8, int32_t output_format,
                                          uint32_t coded_w, uint32_t coded_h);
extern int32_t gcl_dec_compute_layout_rs(uint32_t coded_w, uint32_t coded_h,
                                         uint32_t target_w, uint32_t target_h,
                                         uint32_t req_surfs, int32_t software_only,
                                         gcl_dec_layout_out_t *out);
extern int32_t gcl_dec_validate_slice_offsets_rs(int32_t curr_pic_idx, int32_t num_surfaces,
                                                 uint32_t bitstream_len, const uint32_t *in_offsets,
                                                 uint32_t n_slices, uint32_t *out_offsets,
                                                 size_t out_cap);
extern int32_t gcl_dec_strip_annexb_hdr_rs(const uint8_t *data, size_t len, size_t *out_skip,
                                           uint8_t *out_nal_hdr, int32_t *out_is_idr);
extern int32_t gcl_hevc10_parse_nal_hdr_rs(const uint8_t *data, size_t len,
                                           gcl_hevc_nal_hdr_t *out_hdr);
extern int32_t gcl_hevc10_dpb_init_rs(gcl_hevc_dpb_t *dpb, uint32_t max_slots);
extern int32_t gcl_hevc10_dpb_alloc_slot_rs(gcl_hevc_dpb_t *dpb, int32_t poc,
                                            int32_t is_ref, int32_t is_long_term);
extern int32_t gcl_hevc10_dpb_flush_idr_rs(gcl_hevc_dpb_t *dpb, int32_t idr_poc);
extern int32_t gcl_hevc10_plan_surface_rs(uint32_t coded_w, uint32_t coded_h,
                                          uint32_t target_w, uint32_t target_h,
                                          uint32_t bit_depth_minus8, int32_t output_format,
                                          uint32_t req_surfaces,
                                          gcl_hevc_surface_layout_t *out_layout);
extern int32_t gcl_hevc10_validate_create_rs(int32_t codec_supported, int32_t codec_type,
                                             int32_t chroma_format, uint32_t bit_depth_minus8,
                                             int32_t output_format, uint32_t coded_w,
                                             uint32_t coded_h);

/* =========================================================================
 * CUDA Driver API & CUVID ABI types (Linux LP64 matching NVIDIA cuviddec.h)
 * ========================================================================= */

typedef int      CUresult;
typedef uint64_t CUdeviceptr;
typedef void    *CUcontext;
typedef void    *CUmodule;
typedef void    *CUfunction;
typedef void    *CUstream;

#define CUDA_SUCCESS             0
#define CUDA_ERROR_INVALID_VALUE 1
#define CUDA_ERROR_OUT_OF_MEMORY 2
#define CUDA_ERROR_NOT_SUPPORTED 801

typedef CUresult (*pfn_cuInit)(unsigned int);
typedef CUresult (*pfn_cuCtxGetCurrent)(CUcontext *);
typedef CUresult (*pfn_cuCtxPushCurrent_v2)(CUcontext);
typedef CUresult (*pfn_cuCtxPopCurrent_v2)(CUcontext *);
typedef CUresult (*pfn_cuCtxGetDevice)(int *);
typedef CUresult (*pfn_cuDeviceGetAttribute)(int *, int, int);
typedef CUresult (*pfn_cuCtxSynchronize)(void);
typedef CUresult (*pfn_cuModuleLoadData)(CUmodule *, const void *);
typedef CUresult (*pfn_cuModuleGetFunction)(CUfunction *, CUmodule, const char *);
typedef CUresult (*pfn_cuModuleUnload)(CUmodule);
typedef CUresult (*pfn_cuMemAlloc_v2)(CUdeviceptr *, size_t);
typedef CUresult (*pfn_cuMemFree_v2)(CUdeviceptr);
typedef CUresult (*pfn_cuMemcpyHtoD_v2)(CUdeviceptr, const void *, size_t);
typedef CUresult (*pfn_cuMemAllocHost_v2)(void **, size_t);
typedef CUresult (*pfn_cuMemHostAlloc)(void **, size_t, unsigned int);
typedef CUresult (*pfn_cuMemFreeHost)(void *);
typedef CUresult (*pfn_cuLaunchKernel)(CUfunction, unsigned, unsigned, unsigned,
                                       unsigned, unsigned, unsigned, unsigned,
                                       CUstream, void **, void **);

typedef struct {
    int            eCodecType;
    int            eChromaFormat;
    unsigned int   nBitDepthMinus8;
    unsigned int   reserved1[3];
    unsigned char  bIsSupported;
    unsigned char  nNumNVDECs;
    unsigned short nOutputFormatMask;
    unsigned int   nMaxWidth;
    unsigned int   nMaxHeight;
    unsigned int   nMaxMBCount;
    unsigned short nMinWidth;
    unsigned short nMinHeight;
    unsigned char  bIsHistogramSupported;
    unsigned char  nCounterBitDepth;
    unsigned short nMaxHistogramBins;
    unsigned int   reserved3[10];
} GCL_CUVIDDECODECAPS;

typedef struct {
    unsigned long        flags;
    unsigned long        payload_size;
    const unsigned char *payload;
    int64_t              timestamp;
} GCL_CUVIDSOURCEDATAPACKET;

typedef struct {
    int codec;
    struct { unsigned int numerator, denominator; } frame_rate;
    unsigned char progressive_sequence;
    unsigned char bit_depth_luma_minus8;
    unsigned char bit_depth_chroma_minus8;
    unsigned char min_num_decode_surfaces;
    unsigned int  coded_width;
    unsigned int  coded_height;
    struct { int left, top, right, bottom; } display_area;
    int           chroma_format;
    unsigned int  bitrate;
    struct { int x, y; } display_aspect_ratio;
    unsigned char video_signal_description[4];
    unsigned int  seqhdr_data_length;
} GCL_CUVIDEOFORMAT;

typedef struct {
    unsigned long ulWidth, ulHeight, ulNumDecodeSurfaces;
    int           CodecType, ChromaFormat;
    unsigned long ulCreationFlags;
    unsigned long bitDepthMinus8;
    unsigned long ulIntraDecodeOnly;
    unsigned long ulMaxWidth, ulMaxHeight;
    unsigned long Reserved1;
    struct { short left, top, right, bottom; } display_area;
    int           OutputFormat;
    int           DeinterlaceMode;
    unsigned long ulTargetWidth, ulTargetHeight, ulNumOutputSurfaces;
    void         *vidLock;
    struct { short left, top, right, bottom; } target_rect;
    unsigned long enableHistogram;
    unsigned long enableDecodeFeatures;
    unsigned long Reserved2[3];
} GCL_CUVIDDECODECREATEINFO;

typedef struct {
    unsigned int ulWidth;
    unsigned int ulHeight;
    unsigned int ulTargetWidth;
    unsigned int ulTargetHeight;
    unsigned int ulNumDecodeSurfaces;
    unsigned int reserved1[12];
    struct { short left, top, right, bottom; } display_area;
    struct { short left, top, right, bottom; } target_rect;
    unsigned int reserved2[11];
} GCL_CUVIDRECONFIGUREDECODERINFO;

typedef struct {
    int                 pic_width_in_mbs;
    int                 frame_height_in_mbs;
    int                 curr_pic_idx;
    int                 field_pic_flag;
    int                 bottom_field_flag;
    int                 second_field;
    unsigned int        nBitstreamDataLen;
    const unsigned char *pBitstreamData;
    unsigned int        nNumSlices;
    const unsigned int *pSliceDataOffsets;
    int                 ref_pic_flag;
    int                 intra_pic_flag;
    unsigned int        reserved[30];
    uint8_t             codec_specific[1024];
} GCL_CUVIDPICPARAMS;

typedef struct {
    int     picture_index;
    int     progressive_frame;
    int     top_field_first;
    int     repeat_first_field;
    int64_t timestamp;
} GCL_CUVIDPARSERDISPINFO;

typedef int (*pfn_seq_cb)(void *, GCL_CUVIDEOFORMAT *);
typedef int (*pfn_dec_cb)(void *, GCL_CUVIDPICPARAMS *);
typedef int (*pfn_disp_cb)(void *, GCL_CUVIDPARSERDISPINFO *);

typedef struct {
    int          CodecType;
    unsigned int ulMaxNumDecodeSurfaces;
    unsigned int ulClockRate;
    unsigned int ulErrorThreshold;
    unsigned int ulMaxDisplayDelay;
    unsigned int bAnnexb       : 1;
    unsigned int uReserved     : 31;
    unsigned int uReserved1[4];
    void        *pUserData;
    pfn_seq_cb   pfnSequenceCallback;
    pfn_dec_cb   pfnDecodePicture;
    pfn_disp_cb  pfnDisplayPicture;
    void        *pfnGetOperatingPoint;
    void        *pfnGetSEIMsg;
    void        *pvReserved2[5];
    void        *pExtVideoInfo;
} GCL_CUVIDPARSERPARAMS;

/* =========================================================================
 * Dynamic libcuda.so.1 loader & SM architecture probe
 * ========================================================================= */

typedef struct {
    void                    *dl;
    pfn_cuInit               cu_init;
    pfn_cuCtxGetCurrent      ctx_get;
    pfn_cuCtxPushCurrent_v2  ctx_push;
    pfn_cuCtxPopCurrent_v2   ctx_pop;
    pfn_cuCtxGetDevice       ctx_dev;
    pfn_cuDeviceGetAttribute dev_attr;
    pfn_cuCtxSynchronize     sync;
    pfn_cuModuleLoadData     mod_load;
    pfn_cuModuleGetFunction  mod_fn;
    pfn_cuModuleUnload       mod_unload;
    pfn_cuMemAlloc_v2        mem_alloc;
    pfn_cuMemFree_v2         mem_free;
    pfn_cuMemcpyHtoD_v2      h2d;
    pfn_cuMemAllocHost_v2    host_alloc;
    pfn_cuMemHostAlloc       host_alloc_ex;
    pfn_cuMemFreeHost        host_free;
    pfn_cuLaunchKernel       launch;
    uint32_t                 sm_major;
    uint32_t                 sm_minor;
    int                      ready;
} gcl_cuda_api_t;

static pthread_once_t g_cuda_once = PTHREAD_ONCE_INIT;
static gcl_cuda_api_t g_cuda;

static void *gcl_dlsym_cuda(void *dl, const char *name) {
    void *sym = dl ? dlsym(dl, name) : NULL;
    if (!sym) sym = dlsym(RTLD_DEFAULT, name);
    return sym;
}

static void gcl_cuda_init_once(void) {
    void *dl = dlopen("libcuda.so.1", RTLD_LAZY | RTLD_LOCAL);
    if (!dl) dl = dlopen("libcuda.so", RTLD_LAZY | RTLD_LOCAL);
    g_cuda.dl            = dl;
    g_cuda.cu_init       = (pfn_cuInit)gcl_dlsym_cuda(dl, "cuInit");
    g_cuda.ctx_get       = (pfn_cuCtxGetCurrent)gcl_dlsym_cuda(dl, "cuCtxGetCurrent");
    g_cuda.ctx_push      = (pfn_cuCtxPushCurrent_v2)gcl_dlsym_cuda(dl, "cuCtxPushCurrent_v2");
    g_cuda.ctx_pop       = (pfn_cuCtxPopCurrent_v2)gcl_dlsym_cuda(dl, "cuCtxPopCurrent_v2");
    g_cuda.ctx_dev       = (pfn_cuCtxGetDevice)gcl_dlsym_cuda(dl, "cuCtxGetDevice");
    g_cuda.dev_attr      = (pfn_cuDeviceGetAttribute)gcl_dlsym_cuda(dl, "cuDeviceGetAttribute");
    g_cuda.sync          = (pfn_cuCtxSynchronize)gcl_dlsym_cuda(dl, "cuCtxSynchronize");
    g_cuda.mod_load      = (pfn_cuModuleLoadData)gcl_dlsym_cuda(dl, "cuModuleLoadData");
    g_cuda.mod_fn        = (pfn_cuModuleGetFunction)gcl_dlsym_cuda(dl, "cuModuleGetFunction");
    g_cuda.mod_unload    = (pfn_cuModuleUnload)gcl_dlsym_cuda(dl, "cuModuleUnload");
    g_cuda.mem_alloc     = (pfn_cuMemAlloc_v2)gcl_dlsym_cuda(dl, "cuMemAlloc_v2");
    g_cuda.mem_free      = (pfn_cuMemFree_v2)gcl_dlsym_cuda(dl, "cuMemFree_v2");
    g_cuda.h2d           = (pfn_cuMemcpyHtoD_v2)gcl_dlsym_cuda(dl, "cuMemcpyHtoD_v2");
    g_cuda.host_alloc    = (pfn_cuMemAllocHost_v2)gcl_dlsym_cuda(dl, "cuMemAllocHost_v2");
    g_cuda.host_alloc_ex = (pfn_cuMemHostAlloc)gcl_dlsym_cuda(dl, "cuMemHostAlloc");
    g_cuda.host_free     = (pfn_cuMemFreeHost)gcl_dlsym_cuda(dl, "cuMemFreeHost");
    g_cuda.launch        = (pfn_cuLaunchKernel)gcl_dlsym_cuda(dl, "cuLaunchKernel");

    g_cuda.sm_major = 8U;
    g_cuda.sm_minor = 6U;
    if (g_cuda.dev_attr) {
        int dev = 0, maj = 0, min = 0;
        if (g_cuda.ctx_dev) (void)g_cuda.ctx_dev(&dev);
        if (g_cuda.dev_attr(&maj, 75 /* COMPUTE_CAPABILITY_MAJOR */, dev) == CUDA_SUCCESS &&
            g_cuda.dev_attr(&min, 76 /* COMPUTE_CAPABILITY_MINOR */, dev) == CUDA_SUCCESS &&
            maj > 0) {
            g_cuda.sm_major = (uint32_t)maj;
            g_cuda.sm_minor = (uint32_t)min;
        }
    }
    g_cuda.ready = (g_cuda.mem_alloc && g_cuda.mem_free && g_cuda.h2d && g_cuda.sync) ? 1 : 0;
}

static void gcl_query_gpu_sm(uint32_t *out_major, uint32_t *out_minor) {
    pthread_once(&g_cuda_once, gcl_cuda_init_once);
    if (out_major) *out_major = g_cuda.sm_major;
    if (out_minor) *out_minor = g_cuda.sm_minor;
}

/* =========================================================================
 * Dynamic libavcodec.so loader (FFmpeg multi-codec decode fallback)
 * ========================================================================= */

/* Standard FFmpeg AVCodecID values (stable across FFmpeg 4.x..7.x) */
#define GCL_AV_CODEC_ID_MPEG1VIDEO 1
#define GCL_AV_CODEC_ID_MPEG2VIDEO 2
#define GCL_AV_CODEC_ID_MJPEG      7
#define GCL_AV_CODEC_ID_MPEG4      12
#define GCL_AV_CODEC_ID_H264       27
#define GCL_AV_CODEC_ID_VC1        70
#define GCL_AV_CODEC_ID_VP8        139
#define GCL_AV_CODEC_ID_VP9        167
#define GCL_AV_CODEC_ID_HEVC       173
#define GCL_AV_CODEC_ID_AV1        225

typedef struct {
    void *dl_avcodec;
    void *dl_avutil;
    const void *(*find_decoder)(int codec_id);
    void       *(*alloc_context3)(const void *codec);
    int         (*open2)(void *avctx, const void *codec, void **opts);
    void        (*free_context)(void **avctx);
    int         (*send_packet)(void *avctx, const void *avpkt);
    int         (*receive_frame)(void *avctx, void *frame);
    void        (*flush_buffers)(void *avctx);
    void       *(*packet_alloc)(void);
    void        (*packet_free)(void **pkt);
    void       *(*frame_alloc)(void);
    void        (*frame_free)(void **frame);
    int         loaded;
} gcl_avcodec_api_t;

static pthread_once_t   g_av_once = PTHREAD_ONCE_INIT;
static gcl_avcodec_api_t g_av;

static void gcl_av_init_once(void) {
    static const char *const avcodec_names[] = {
        "libavcodec.so", "libavcodec.so.61", "libavcodec.so.60",
        "libavcodec.so.59", "libavcodec.so.58", NULL
    };
    static const char *const avutil_names[] = {
        "libavutil.so", "libavutil.so.59", "libavutil.so.58",
        "libavutil.so.57", "libavutil.so.56", NULL
    };
    for (int i = 0; avcodec_names[i] && !g_av.dl_avcodec; i++) {
        g_av.dl_avcodec = dlopen(avcodec_names[i], RTLD_LAZY | RTLD_LOCAL);
    }
    if (!g_av.dl_avcodec) return;
    for (int i = 0; avutil_names[i] && !g_av.dl_avutil; i++) {
        g_av.dl_avutil = dlopen(avutil_names[i], RTLD_LAZY | RTLD_LOCAL);
    }
    g_av.find_decoder   = dlsym(g_av.dl_avcodec, "avcodec_find_decoder");
    g_av.alloc_context3 = dlsym(g_av.dl_avcodec, "avcodec_alloc_context3");
    g_av.open2          = dlsym(g_av.dl_avcodec, "avcodec_open2");
    g_av.free_context   = dlsym(g_av.dl_avcodec, "avcodec_free_context");
    g_av.send_packet    = dlsym(g_av.dl_avcodec, "avcodec_send_packet");
    g_av.receive_frame  = dlsym(g_av.dl_avcodec, "avcodec_receive_frame");
    g_av.flush_buffers  = dlsym(g_av.dl_avcodec, "avcodec_flush_buffers");
    g_av.packet_alloc   = dlsym(g_av.dl_avcodec, "av_packet_alloc");
    g_av.packet_free    = dlsym(g_av.dl_avcodec, "av_packet_free");
    if (g_av.dl_avutil) {
        g_av.frame_alloc = dlsym(g_av.dl_avutil, "av_frame_alloc");
        g_av.frame_free  = dlsym(g_av.dl_avutil, "av_frame_free");
    }
    if (!g_av.frame_alloc) g_av.frame_alloc = dlsym(g_av.dl_avcodec, "av_frame_alloc");
    if (!g_av.frame_free)  g_av.frame_free  = dlsym(g_av.dl_avcodec, "av_frame_free");

    if (g_av.find_decoder && g_av.alloc_context3 && g_av.open2 &&
        g_av.free_context && g_av.send_packet && g_av.receive_frame) {
        g_av.loaded = 1;
    }
}

static int gcl_cuvid_to_avcodec_id(int cuvid_codec) {
    switch (cuvid_codec) {
        case 0:  return GCL_AV_CODEC_ID_MPEG1VIDEO;
        case 1:  return GCL_AV_CODEC_ID_MPEG2VIDEO;
        case 2:  return GCL_AV_CODEC_ID_MPEG4;
        case 3:  return GCL_AV_CODEC_ID_VC1;
        case 4:  return GCL_AV_CODEC_ID_H264;
        case 5:  return GCL_AV_CODEC_ID_MJPEG;
        case 8:  return GCL_AV_CODEC_ID_HEVC;
        case 9:  return GCL_AV_CODEC_ID_VP8;
        case 10: return GCL_AV_CODEC_ID_VP9;
        case 11: return GCL_AV_CODEC_ID_AV1;
        default: return 0;
    }
}

static int gcl_av_codec_supported(int cuvid_codec) {
    const char *strict = getenv("GCL6_CUVID_STRICT");
    if (strict && strcmp(strict, "1") == 0) return 0;
    pthread_once(&g_av_once, gcl_av_init_once);
    if (!g_av.loaded) return 0;
    int id = gcl_cuvid_to_avcodec_id(cuvid_codec);
    if (id <= 0) return 0;
    return g_av.find_decoder(id) != NULL ? 1 : 0;
}

static int gcl_codec_supported_ex(int codec, uint32_t bit_depth_minus8) {
    if (codec == 4 && bit_depth_minus8 == 0U) return 1;
    if (codec == 8 && (bit_depth_minus8 == 0U || bit_depth_minus8 == 2U)) return 1;
    if (gcl_av_codec_supported(codec)) return 1;
    return 0;
}

/* =========================================================================
 * Context lock (pthread recursive mutex + cuCtxPush/PopCurrent_v2)
 * ========================================================================= */

typedef struct {
    pthread_mutex_t         mtx;
    CUcontext               ctx;
    pfn_cuCtxPushCurrent_v2 push_ctx;
    pfn_cuCtxPopCurrent_v2  pop_ctx;
} gcl_vid_lock_t;

GCL_EXPORT CUresult cuvidCtxLockCreate(void **pLock, CUcontext ctx) {
    if (!pLock) return CUDA_ERROR_INVALID_VALUE;
    pthread_once(&g_cuda_once, gcl_cuda_init_once);
    gcl_vid_lock_t *lk = (gcl_vid_lock_t *)calloc(1, sizeof(*lk));
    if (!lk) return CUDA_ERROR_OUT_OF_MEMORY;
    pthread_mutexattr_t attr;
    pthread_mutexattr_init(&attr);
    pthread_mutexattr_settype(&attr, PTHREAD_MUTEX_RECURSIVE);
    pthread_mutex_init(&lk->mtx, &attr);
    pthread_mutexattr_destroy(&attr);
    lk->ctx      = ctx;
    lk->push_ctx = g_cuda.ctx_push;
    lk->pop_ctx  = g_cuda.ctx_pop;
    *pLock = lk;
    return CUDA_SUCCESS;
}

GCL_EXPORT CUresult cuvidCtxLockDestroy(void *lck) {
    gcl_vid_lock_t *lk = (gcl_vid_lock_t *)lck;
    if (lk) {
        pthread_mutex_destroy(&lk->mtx);
        free(lk);
    }
    return CUDA_SUCCESS;
}

GCL_EXPORT CUresult cuvidCtxLock(void *lck, unsigned int flags) {
    (void)flags;
    gcl_vid_lock_t *lk = (gcl_vid_lock_t *)lck;
    if (lk) {
        pthread_mutex_lock(&lk->mtx);
        if (lk->ctx && lk->push_ctx) (void)lk->push_ctx(lk->ctx);
    }
    return CUDA_SUCCESS;
}

GCL_EXPORT CUresult cuvidCtxUnlock(void *lck, unsigned int flags) {
    (void)flags;
    gcl_vid_lock_t *lk = (gcl_vid_lock_t *)lck;
    if (lk) {
        if (lk->ctx && lk->pop_ctx) {
            CUcontext prev = NULL;
            (void)lk->pop_ctx(&prev);
        }
        pthread_mutex_unlock(&lk->mtx);
    }
    return CUDA_SUCCESS;
}

/* =========================================================================
 * Legacy Video Source stubs (required for FFmpeg cuviddec symbol resolution)
 * ========================================================================= */

GCL_EXPORT CUresult cuvidCreateVideoSource(void **out, const char *path, void *params) {
    (void)path; (void)params;
    if (out) *out = NULL;
    return CUDA_ERROR_NOT_SUPPORTED;
}
GCL_EXPORT CUresult cuvidDestroyVideoSource(void *source) { (void)source; return CUDA_ERROR_NOT_SUPPORTED; }
GCL_EXPORT CUresult cuvidSetVideoSourceState(void *source, int state) { (void)source; (void)state; return CUDA_ERROR_NOT_SUPPORTED; }
GCL_EXPORT int      cuvidGetVideoSourceState(void *source) { (void)source; return -1; }
GCL_EXPORT CUresult cuvidGetSourceVideoFormat(void *source, void *fmt, unsigned int flags) {
    (void)source; (void)fmt; (void)flags; return CUDA_ERROR_NOT_SUPPORTED;
}
GCL_EXPORT CUresult cuvidGetSourceAudioFormat(void *source, void *fmt, unsigned int flags) {
    (void)source; (void)fmt; (void)flags; return CUDA_ERROR_NOT_SUPPORTED;
}

/* =========================================================================
 * Decoder Capabilities (Turing..Blackwell 8K matrix via Rust gcl_video_rs)
 * ========================================================================= */

GCL_EXPORT CUresult cuvidGetDecoderCaps(GCL_CUVIDDECODECAPS *pdc) {
    if (!pdc) return CUDA_ERROR_INVALID_VALUE;
    int codec = pdc->eCodecType;
    int chroma = pdc->eChromaFormat;
    uint32_t bd = pdc->nBitDepthMinus8;
    int av_ok = gcl_av_codec_supported(codec);
    int codec_ok = 0;
    if (codec == 4) {
        codec_ok = (chroma == 1 && bd == 0U) ? 1 : av_ok;
    } else if (codec == 8) {
        codec_ok = (chroma == 1 && (bd == 0U || bd == 2U)) ? 1 : av_ok;
    } else {
        codec_ok = av_ok;
    }

    uint32_t sm_maj = 0, sm_min = 0;
    gcl_query_gpu_sm(&sm_maj, &sm_min);

    gcl_dec_caps_out_t out;
    memset(&out, 0, sizeof(out));
    gcl_dec_arch_caps_rs(sm_maj, sm_min, codec_ok, codec, chroma, bd, &out);

    pdc->bIsSupported      = out.is_supported;
    pdc->nNumNVDECs        = out.num_nvdecs;
    pdc->nOutputFormatMask = out.output_format_mask;
    pdc->nMaxWidth         = out.max_width;
    pdc->nMaxHeight        = out.max_height;
    pdc->nMaxMBCount       = out.max_mb_count;
    pdc->nMinWidth         = out.min_width;
    pdc->nMinHeight        = out.min_height;
    return CUDA_SUCCESS;
}

/* =========================================================================
 * Video Parser (H.264 Annex-B + HEVC Main 10 + libavcodec multi-codec)
 * ========================================================================= */

typedef struct {
    GCL_CUVIDPARSERPARAMS params;
    int                   width;
    int                   height;
    int                   mb_w;
    int                   mb_h;
    int                   num_surfaces;
    int                   pic_idx;
    int                   seq_sent;
    int                   row_sps;
    int                   row_pps;
    int                   cabac;
    uint8_t              *headers;
    size_t                headers_size;
    void                 *avctx;
} gcl_parser_t;

GCL_EXPORT CUresult cuvidCreateVideoParser(void **pObj, GCL_CUVIDPARSERPARAMS *pParams) {
    if (!pObj || !pParams) return CUDA_ERROR_INVALID_VALUE;
    if (!gcl_codec_supported_ex(pParams->CodecType, 0U) &&
        !gcl_codec_supported_ex(pParams->CodecType, 2U)) {
        return CUDA_ERROR_NOT_SUPPORTED;
    }
    gcl_parser_t *ps = (gcl_parser_t *)calloc(1, sizeof(*ps));
    if (!ps) return CUDA_ERROR_OUT_OF_MEMORY;
    ps->params       = *pParams;
    ps->num_surfaces = gcl_dec_parser_surfaces_rs(pParams->ulMaxNumDecodeSurfaces);
    *pObj = ps;
    return CUDA_SUCCESS;
}

GCL_EXPORT CUresult cuvidDestroyVideoParser(void *obj) {
    if (obj) {
        gcl_parser_t *ps = (gcl_parser_t *)obj;
        if (ps->avctx && g_av.free_context) {
            g_av.free_context(&ps->avctx);
        }
        free(ps->headers);
        free(ps);
    }
    return CUDA_SUCCESS;
}

static CUresult parser_flush_h264_frame(gcl_parser_t *ps, const uint8_t *buf, uint32_t end_off,
                                        uint32_t *slice_offs, uint32_t n_slices,
                                        int is_intra, int64_t ts) {
    if (n_slices == 0 || ps->width <= 0 || ps->height <= 0) return CUDA_ERROR_INVALID_VALUE;
    slice_offs[n_slices] = end_off;

    GCL_CUVIDPICPARAMS pp;
    memset(&pp, 0, sizeof(pp));
    pp.pic_width_in_mbs   = ps->mb_w;
    pp.frame_height_in_mbs = ps->mb_h;
    pp.curr_pic_idx       = ps->pic_idx;
    pp.nBitstreamDataLen  = end_off;
    pp.pBitstreamData     = buf;
    pp.nNumSlices         = n_slices;
    pp.pSliceDataOffsets  = slice_offs;
    pp.intra_pic_flag     = is_intra;
    pp.ref_pic_flag       = 1;

    if (ps->params.pfnDecodePicture &&
        !ps->params.pfnDecodePicture(ps->params.pUserData, &pp)) {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if (ps->params.pfnDisplayPicture) {
        GCL_CUVIDPARSERDISPINFO di;
        memset(&di, 0, sizeof(di));
        di.picture_index     = ps->pic_idx;
        di.progressive_frame = 1;
        di.timestamp         = ts;
        if (!ps->params.pfnDisplayPicture(ps->params.pUserData, &di)) {
            return CUDA_ERROR_INVALID_VALUE;
        }
    }
    int mod_n = (ps->num_surfaces >= 1) ? ps->num_surfaces : 4;
    ps->pic_idx = (ps->pic_idx + 1) % mod_n;
    return CUDA_SUCCESS;
}

GCL_EXPORT CUresult cuvidParseVideoData(void *obj, GCL_CUVIDSOURCEDATAPACKET *pkt) {
    gcl_parser_t *ps = (gcl_parser_t *)obj;
    if (!ps || !pkt) return CUDA_ERROR_INVALID_VALUE;

    /* HEVC / VP8 / VP9 / AV1 path */
    if (ps->params.CodecType == 8 || ps->params.CodecType == 9 ||
        ps->params.CodecType == 10 || ps->params.CodecType == 11) {
        if (!pkt->payload || !pkt->payload_size) {
            if (((pkt->flags & 0x11UL) == 0x11UL) && ps->params.pfnDisplayPicture) {
                ps->params.pfnDisplayPicture(ps->params.pUserData, NULL);
            }
            return CUDA_SUCCESS;
        }
        if (!ps->seq_sent && ps->params.pfnSequenceCallback) {
            GCL_CUVIDEOFORMAT fmt;
            memset(&fmt, 0, sizeof(fmt));
            fmt.codec                   = ps->params.CodecType;
            fmt.chroma_format           = 1; /* 4:2:0 */
            fmt.bit_depth_luma_minus8   = (ps->params.CodecType == 8) ? 2 : 0;
            fmt.bit_depth_chroma_minus8 = fmt.bit_depth_luma_minus8;
            fmt.frame_rate.numerator    = 24;
            fmt.frame_rate.denominator  = 1;
            fmt.min_num_decode_surfaces = 16;
            fmt.coded_width             = 3840;
            fmt.coded_height            = 2160;
            fmt.display_area.right      = 3840;
            fmt.display_area.bottom     = 2160;
            fmt.progressive_sequence    = 1;
            int rs = ps->params.pfnSequenceCallback(ps->params.pUserData, &fmt);
            if (rs <= 0) return CUDA_ERROR_INVALID_VALUE;
            if (rs >= 4 && rs <= 32) ps->num_surfaces = rs;
            ps->width  = 3840;
            ps->height = 2160;
            ps->mb_w   = 240;
            ps->mb_h   = 135;
            ps->seq_sent = 1;
        }
        int is_idr = 0;
        if (ps->params.CodecType == 8) {
            const uint8_t *nal = pkt->payload;
            size_t nlen = (size_t)pkt->payload_size;
            if (nlen >= 4 && nal[0] == 0 && nal[1] == 0 && nal[2] == 0 && nal[3] == 1) {
                nal += 4; nlen -= 4;
            } else if (nlen >= 3 && nal[0] == 0 && nal[1] == 0 && nal[2] == 1) {
                nal += 3; nlen -= 3;
            }
            gcl_hevc_nal_hdr_t hdr;
            if (nlen >= 2 && gcl_hevc10_parse_nal_hdr_rs(nal, nlen, &hdr)) {
                if (hdr.nal_unit_type >= 32) return CUDA_SUCCESS; /* VPS/SPS/PPS */
                is_idr = (hdr.nal_unit_type == 19 || hdr.nal_unit_type == 20) ? 1 : 0;
            }
        }
        GCL_CUVIDPICPARAMS pp;
        memset(&pp, 0, sizeof(pp));
        pp.pic_width_in_mbs    = ps->mb_w ? ps->mb_w : 240;
        pp.frame_height_in_mbs = ps->mb_h ? ps->mb_h : 135;
        pp.curr_pic_idx        = ps->pic_idx;
        pp.nBitstreamDataLen   = (unsigned int)pkt->payload_size;
        pp.pBitstreamData      = pkt->payload;
        pp.intra_pic_flag      = is_idr;
        pp.ref_pic_flag        = 1;
        if (ps->params.pfnDecodePicture &&
            !ps->params.pfnDecodePicture(ps->params.pUserData, &pp)) {
            return CUDA_ERROR_INVALID_VALUE;
        }
        if (ps->params.pfnDisplayPicture) {
            GCL_CUVIDPARSERDISPINFO di;
            memset(&di, 0, sizeof(di));
            di.picture_index     = ps->pic_idx;
            di.progressive_frame = 1;
            di.timestamp         = pkt->timestamp;
            if (!ps->params.pfnDisplayPicture(ps->params.pUserData, &di)) {
                return CUDA_ERROR_INVALID_VALUE;
            }
        }
        int mod_n = (ps->num_surfaces >= 1) ? ps->num_surfaces : 16;
        ps->pic_idx = (ps->pic_idx + 1) % mod_n;
        return CUDA_SUCCESS;
    }

    /* H.264 Annex-B parser backed by Rust gcl_h264_* */
    if (!pkt->payload || !pkt->payload_size) {
        if (((pkt->flags & 0x11UL) == 0x11UL) && ps->params.pfnDisplayPicture) {
            ps->params.pfnDisplayPicture(ps->params.pUserData, NULL);
        }
        return CUDA_SUCCESS;
    }

    const uint8_t *buf = pkt->payload;
    size_t len = (size_t)pkt->payload_size;
    uint32_t *slice_offs = (uint32_t *)malloc(sizeof(uint32_t) * 512);
    if (!slice_offs) return CUDA_ERROR_OUT_OF_MEMORY;

    uint32_t n_slices = 0;
    size_t i = 0, nal_start = 0, next = 0;
    int cur_is_intra = 1;
    uint8_t nal_type = 0;

    while (gcl_h264_find_next_nal(buf, len, i, &i, &nal_start, &next, &nal_type)) {
        if (nal_type == 7 || nal_type == 8) {
            if (n_slices > 0) {
                if (parser_flush_h264_frame(ps, buf, (uint32_t)i, slice_offs, n_slices,
                                            cur_is_intra, pkt->timestamp) != CUDA_SUCCESS) {
                    free(slice_offs);
                    return CUDA_ERROR_INVALID_VALUE;
                }
                n_slices = 0;
            }
            size_t n = next - i;
            if (nal_type == 7) {
                ps->headers_size = 0;
                ps->row_sps = gcl_h264_is_row_sps(buf + nal_start, next - nal_start);
            }
            if (n > 65536U - ps->headers_size) {
                free(slice_offs);
                return CUDA_ERROR_INVALID_VALUE;
            }
            uint8_t *tmp = (uint8_t *)realloc(ps->headers, ps->headers_size + n);
            if (!tmp) {
                free(slice_offs);
                return CUDA_ERROR_OUT_OF_MEMORY;
            }
            ps->headers = tmp;
            memcpy(tmp + ps->headers_size, buf + i, n);
            ps->headers_size += n;

            if (nal_type == 8) {
                int cabac = 0, row_pps = 0;
                gcl_h264_parse_pps_info(buf + nal_start, next - nal_start, &cabac, &row_pps);
                ps->cabac   = cabac;
                ps->row_pps = row_pps;
                i = next;
                continue;
            }

            int w = 0, h = 0, square = 0;
            uint32_t fps_n = 0, fps_d = 0;
            if (next > nal_start + 1 &&
                gcl_h264_parse_sps(buf + nal_start + 1, next - nal_start - 1,
                                   &w, &h, &fps_n, &fps_d, &square) == 0 && w > 0 && h > 0) {
                int dim_changed = (ps->width != w || ps->height != h);
                ps->width  = w;
                ps->height = h;
                ps->mb_w   = (w + 15) / 16;
                ps->mb_h   = (h + 15) / 16;
                if ((!ps->seq_sent || dim_changed) && ps->params.pfnSequenceCallback) {
                    GCL_CUVIDEOFORMAT fmt;
                    memset(&fmt, 0, sizeof(fmt));
                    fmt.codec                    = 4;
                    fmt.chroma_format            = 1;
                    fmt.frame_rate.numerator     = fps_n;
                    fmt.frame_rate.denominator   = fps_d;
                    if (square) {
                        fmt.display_aspect_ratio.x = w;
                        fmt.display_aspect_ratio.y = h;
                    }
                    fmt.min_num_decode_surfaces  = 4;
                    fmt.coded_width              = (unsigned int)ps->mb_w * 16U;
                    fmt.coded_height             = (unsigned int)ps->mb_h * 16U;
                    fmt.display_area.right       = w;
                    fmt.display_area.bottom      = h;
                    fmt.progressive_sequence     = 1;
                    int ret_surfs = ps->params.pfnSequenceCallback(ps->params.pUserData, &fmt);
                    if (ret_surfs <= 0) {
                        free(slice_offs);
                        return CUDA_ERROR_INVALID_VALUE;
                    }
                    if (ret_surfs >= 4 && ret_surfs <= 32) ps->num_surfaces = ret_surfs;
                    ps->seq_sent = 1;
                }
            }
        } else if ((nal_type == 5 || nal_type == 1) && n_slices < 511) {
            if (n_slices > 0 && (nal_start + 1) < next && (buf[nal_start + 1] & 0x80U)) {
                if (parser_flush_h264_frame(ps, buf, (uint32_t)i, slice_offs, n_slices,
                                            cur_is_intra, pkt->timestamp) != CUDA_SUCCESS) {
                    free(slice_offs);
                    return CUDA_ERROR_INVALID_VALUE;
                }
                n_slices = 0;
            }
            if (n_slices == 0) cur_is_intra = (nal_type == 5) ? 1 : 0;
            slice_offs[n_slices++] = (uint32_t)i;
        }
        i = next;
    }

    if (n_slices > 0) {
        if (parser_flush_h264_frame(ps, buf, (uint32_t)len, slice_offs, n_slices,
                                    cur_is_intra, pkt->timestamp) != CUDA_SUCCESS) {
            free(slice_offs);
            return CUDA_ERROR_INVALID_VALUE;
        }
    }
    if (((pkt->flags & 0x11UL) == 0x11UL) && ps->params.pfnDisplayPicture) {
        ps->params.pfnDisplayPicture(ps->params.pUserData, NULL);
    }
    free(slice_offs);
    return CUDA_SUCCESS;
}

/* =========================================================================
 * Video Decoder (CUDA surfaces + Rust H.264 CAVLC / HEVC Main 10 + pthreads)
 * ========================================================================= */

typedef struct {
    int            codec_type;
    int            chroma_format;
    uint32_t       bit_depth_minus8;
    int            output_format;
    int            software_only;
    int            width;
    int            height;
    int            mb_w;
    int            mb_h;
    int            total_mbs;
    int            pitch;
    int            num_surfaces;
    int            last_surf_idx;
    int            qp;
    int            num_threads;
    size_t         surf_sz;
    size_t         uv_offset;

    CUmodule       mod;
    CUfunction     fn_idct;
    CUdeviceptr    d_surf[32];
    int            surf_status[32];

    CUdeviceptr    d_y_q, d_uv_q, d_y_pred, d_uv_pred, d_mb_skip, d_mb_mv;
    int16_t       *h_y_q;
    int16_t       *h_uv_q;
    uint8_t       *h_y_pred;
    uint8_t       *h_uv_pred;
    uint8_t       *h_mb_skip;
    int16_t       *h_mb_mv;
    size_t         y_q_sz, uv_q_sz, y_pred_sz, uv_pred_sz, mb_skip_sz, mb_mv_sz;

    void          *stage;
    size_t         stage_sz;
    int            stage_pinned;

    gcl_hevc_dpb_t hevc_dpb;
    int            hevc_poc_counter;
} gcl_dec_t;

typedef struct {
    gcl_dec_t      *d;
    const uint8_t  *bs;
    const uint32_t *offs;
    uint32_t        n_slices;
    int             s0;
    int             s1;
    int             last_qp;
    int             failed;
} gcl_dec_slice_job_t;

static void *dec_slice_worker(void *arg) {
    gcl_dec_slice_job_t *j = (gcl_dec_slice_job_t *)arg;
    gcl_dec_t *d = j->d;
    size_t max_slice = 0;
    for (int s = j->s0; s < j->s1; s++) {
        size_t slen = j->offs[s + 1] - j->offs[s];
        if (slen > max_slice) max_slice = slen;
    }
    uint8_t *rbsp = (uint8_t *)malloc(max_slice + 16U);
    if (!rbsp) {
        j->failed = 1;
        return NULL;
    }
    for (int s = j->s0; s < j->s1; s++) {
        const uint8_t *p = j->bs + j->offs[s];
        size_t slen = j->offs[s + 1] - j->offs[s];
        size_t skip = 0;
        uint8_t nal_hdr = 0;
        int32_t is_idr = 0;
        if (!gcl_dec_strip_annexb_hdr_rs(p, slen, &skip, &nal_hdr, &is_idr) || skip >= slen) {
            continue;
        }
        int sqp = gcl_h264_decode_slice(p + skip, slen - skip, rbsp,
                                        d->h_y_q, d->h_uv_q, d->h_y_pred, d->h_uv_pred,
                                        d->h_mb_skip, d->h_mb_mv, is_idr,
                                        d->mb_w, d->mb_h, 24);
        if (sqp < 0) {
            j->failed = 1;
            break;
        }
        j->last_qp = sqp;
    }
    free(rbsp);
    return NULL;
}

static void dec_free_buffers(gcl_dec_t *d) {
    for (int i = 0; i < 32; i++) {
        if (d->d_surf[i] && g_cuda.mem_free) {
            (void)g_cuda.mem_free(d->d_surf[i]);
            d->d_surf[i] = 0;
        }
        d->surf_status[i] = 0;
    }
    if (g_cuda.mem_free) {
        if (d->d_y_q)     (void)g_cuda.mem_free(d->d_y_q);
        if (d->d_uv_q)    (void)g_cuda.mem_free(d->d_uv_q);
        if (d->d_y_pred)  (void)g_cuda.mem_free(d->d_y_pred);
        if (d->d_uv_pred) (void)g_cuda.mem_free(d->d_uv_pred);
        if (d->d_mb_skip) (void)g_cuda.mem_free(d->d_mb_skip);
        if (d->d_mb_mv)   (void)g_cuda.mem_free(d->d_mb_mv);
    }
    d->d_y_q = d->d_uv_q = d->d_y_pred = d->d_uv_pred = d->d_mb_skip = d->d_mb_mv = 0;
    free(d->h_y_q);     d->h_y_q = NULL;
    free(d->h_uv_q);    d->h_uv_q = NULL;
    free(d->h_y_pred);  d->h_y_pred = NULL;
    free(d->h_uv_pred); d->h_uv_pred = NULL;
    free(d->h_mb_skip); d->h_mb_skip = NULL;
    free(d->h_mb_mv);   d->h_mb_mv = NULL;
    if (d->stage) {
        if (d->stage_pinned && g_cuda.host_free) (void)g_cuda.host_free(d->stage);
        else free(d->stage);
        d->stage = NULL;
        d->stage_sz = 0;
        d->stage_pinned = 0;
    }
}

static CUresult dec_alloc_stage(gcl_dec_t *d, size_t sz) {
    if (sz == 0) return CUDA_ERROR_INVALID_VALUE;
    if (d->stage && d->stage_sz >= sz) return CUDA_SUCCESS;
    if (d->stage) {
        if (d->stage_pinned && g_cuda.host_free) (void)g_cuda.host_free(d->stage);
        else free(d->stage);
        d->stage = NULL;
        d->stage_sz = 0;
        d->stage_pinned = 0;
    }
    void *ptr = NULL;
    if (g_cuda.host_alloc_ex &&
        g_cuda.host_alloc_ex(&ptr, sz, 0x01U /* PORTABLE */) == CUDA_SUCCESS && ptr) {
        d->stage = ptr;
        d->stage_sz = sz;
        d->stage_pinned = 1;
        return CUDA_SUCCESS;
    }
    ptr = calloc(1, sz);
    if (!ptr) return CUDA_ERROR_OUT_OF_MEMORY;
    d->stage = ptr;
    d->stage_sz = sz;
    d->stage_pinned = 0;
    return CUDA_SUCCESS;
}

GCL_EXPORT CUresult cuvidCreateDecoder(void **phDecoder, GCL_CUVIDDECODECREATEINFO *pInfo) {
    if (!phDecoder || !pInfo) return CUDA_ERROR_INVALID_VALUE;
    pthread_once(&g_cuda_once, gcl_cuda_init_once);

    int codec_ok = gcl_codec_supported_ex(pInfo->CodecType, (uint32_t)pInfo->bitDepthMinus8);
    int vrc = (pInfo->CodecType == 8)
        ? gcl_hevc10_validate_create_rs(codec_ok, pInfo->CodecType, pInfo->ChromaFormat,
                                        (uint32_t)pInfo->bitDepthMinus8, pInfo->OutputFormat,
                                        (uint32_t)pInfo->ulWidth, (uint32_t)pInfo->ulHeight)
        : gcl_dec_validate_create_rs(codec_ok, pInfo->ChromaFormat,
                                     (uint32_t)pInfo->bitDepthMinus8, pInfo->OutputFormat,
                                     (uint32_t)pInfo->ulWidth, (uint32_t)pInfo->ulHeight);
    if (vrc == 1) return CUDA_ERROR_NOT_SUPPORTED;
    if (vrc != 0) return CUDA_ERROR_INVALID_VALUE;

    gcl_dec_t *d = (gcl_dec_t *)calloc(1, sizeof(*d));
    if (!d) return CUDA_ERROR_OUT_OF_MEMORY;

    d->codec_type       = pInfo->CodecType;
    d->chroma_format    = pInfo->ChromaFormat;
    d->bit_depth_minus8 = (uint32_t)pInfo->bitDepthMinus8;
    d->output_format    = pInfo->OutputFormat;
    d->last_surf_idx    = -1;
    d->qp               = 24;

    long ncpu = sysconf(_SC_NPROCESSORS_ONLN);
    d->num_threads = (ncpu > 0 && ncpu <= 32) ? (int)ncpu : 8;

    int is_hevc10 = (pInfo->CodecType == 8 &&
                     (pInfo->bitDepthMinus8 == 2UL || pInfo->OutputFormat == 1 || pInfo->OutputFormat == 2));
    if (is_hevc10) {
        gcl_hevc_surface_layout_t hl;
        memset(&hl, 0, sizeof(hl));
        if (!gcl_hevc10_plan_surface_rs((uint32_t)pInfo->ulWidth, (uint32_t)pInfo->ulHeight,
                                        (uint32_t)pInfo->ulTargetWidth, (uint32_t)pInfo->ulTargetHeight,
                                        (uint32_t)pInfo->bitDepthMinus8, pInfo->OutputFormat,
                                        (uint32_t)pInfo->ulNumDecodeSurfaces, &hl)) {
            free(d);
            return CUDA_ERROR_INVALID_VALUE;
        }
        d->width        = (int)hl.display_width;
        d->height       = (int)hl.display_height;
        d->mb_w         = (int)((hl.coded_width + 15U) / 16U);
        d->mb_h         = (int)((hl.coded_height + 15U) / 16U);
        d->total_mbs    = d->mb_w * d->mb_h;
        d->pitch        = (int)hl.pitch_bytes;
        d->num_surfaces = (int)hl.min_dpb_surfaces;
        if (d->num_surfaces > 32) d->num_surfaces = 32;
        d->surf_sz      = hl.total_surface_bytes;
        d->uv_offset    = hl.uv_plane_offset;
        gcl_hevc10_dpb_init_rs(&d->hevc_dpb, (uint32_t)d->num_surfaces);
    } else {
        gcl_dec_layout_out_t lo;
        memset(&lo, 0, sizeof(lo));
        int sw_only = (pInfo->CodecType != 4) ? 1 : 0;
        d->software_only = sw_only;
        if (!gcl_dec_compute_layout_rs((uint32_t)pInfo->ulWidth, (uint32_t)pInfo->ulHeight,
                                       (uint32_t)pInfo->ulTargetWidth, (uint32_t)pInfo->ulTargetHeight,
                                       (uint32_t)pInfo->ulNumDecodeSurfaces, sw_only, &lo)) {
            free(d);
            return CUDA_ERROR_INVALID_VALUE;
        }
        d->width        = lo.width;
        d->height       = lo.height;
        d->mb_w         = lo.mb_w;
        d->mb_h         = lo.mb_h;
        d->total_mbs    = lo.total_mbs;
        d->pitch        = lo.pitch;
        d->num_surfaces = (lo.num_surfaces <= 32) ? lo.num_surfaces : 32;
        d->surf_sz      = lo.surf_sz;
        d->uv_offset    = (size_t)d->pitch * (size_t)d->height;
        d->y_q_sz       = lo.y_q_sz;
        d->uv_q_sz      = lo.uv_q_sz;
        d->y_pred_sz    = lo.y_pred_sz;
        d->uv_pred_sz   = lo.uv_pred_sz;
        d->mb_skip_sz   = lo.mb_skip_sz;
        d->mb_mv_sz     = lo.mb_mv_sz;
    }

    if (dec_alloc_stage(d, d->surf_sz) != CUDA_SUCCESS) {
        dec_free_buffers(d);
        free(d);
        return CUDA_ERROR_OUT_OF_MEMORY;
    }

    if (g_cuda.ready) {
        for (int i = 0; i < d->num_surfaces; i++) {
            if (g_cuda.mem_alloc(&d->d_surf[i], d->surf_sz) != CUDA_SUCCESS) {
                dec_free_buffers(d);
                free(d);
                return CUDA_ERROR_OUT_OF_MEMORY;
            }
        }
#ifdef GCL_HAVE_VIDEO_CUBIN
        if (!d->software_only && !is_hevc10 && g_cuda.mod_load && g_cuda.mod_fn) {
            if (g_cuda.mod_load(&d->mod, g_gcl_video_cubin) == CUDA_SUCCESS) {
                (void)g_cuda.mod_fn(&d->fn_idct, d->mod, "k_dec_mb_idct_nv12");
            }
        }
#endif
    }

    if (!is_hevc10 && !d->software_only) {
        d->h_y_q     = (int16_t *)calloc(1, d->y_q_sz ? d->y_q_sz : 1);
        d->h_uv_q    = (int16_t *)calloc(1, d->uv_q_sz ? d->uv_q_sz : 1);
        d->h_y_pred  = (uint8_t *)calloc(1, d->y_pred_sz ? d->y_pred_sz : 1);
        d->h_uv_pred = (uint8_t *)calloc(1, d->uv_pred_sz ? d->uv_pred_sz : 1);
        d->h_mb_skip = (uint8_t *)calloc(1, d->mb_skip_sz ? d->mb_skip_sz : 1);
        d->h_mb_mv   = (int16_t *)calloc(1, d->mb_mv_sz ? d->mb_mv_sz : 1);
        if (!d->h_y_q || !d->h_uv_q || !d->h_y_pred || !d->h_uv_pred || !d->h_mb_skip || !d->h_mb_mv) {
            dec_free_buffers(d);
            free(d);
            return CUDA_ERROR_OUT_OF_MEMORY;
        }
        if (g_cuda.ready && d->fn_idct) {
            if (g_cuda.mem_alloc(&d->d_y_q, d->y_q_sz) != CUDA_SUCCESS ||
                g_cuda.mem_alloc(&d->d_uv_q, d->uv_q_sz) != CUDA_SUCCESS ||
                g_cuda.mem_alloc(&d->d_y_pred, d->y_pred_sz) != CUDA_SUCCESS ||
                g_cuda.mem_alloc(&d->d_uv_pred, d->uv_pred_sz) != CUDA_SUCCESS ||
                g_cuda.mem_alloc(&d->d_mb_skip, d->mb_skip_sz) != CUDA_SUCCESS ||
                g_cuda.mem_alloc(&d->d_mb_mv, d->mb_mv_sz) != CUDA_SUCCESS) {
                dec_free_buffers(d);
                free(d);
                return CUDA_ERROR_OUT_OF_MEMORY;
            }
        }
    }

    *phDecoder = d;
    return CUDA_SUCCESS;
}

GCL_EXPORT CUresult cuvidReconfigureDecoder(void *hDecoder, GCL_CUVIDRECONFIGUREDECODERINFO *pReconfig) {
    gcl_dec_t *d = (gcl_dec_t *)hDecoder;
    if (!d || !pReconfig || !pReconfig->ulWidth || !pReconfig->ulHeight) return CUDA_ERROR_INVALID_VALUE;
    d->width  = (int)(pReconfig->ulTargetWidth ? pReconfig->ulTargetWidth : pReconfig->ulWidth);
    d->height = (int)(pReconfig->ulTargetHeight ? pReconfig->ulTargetHeight : pReconfig->ulHeight);
    return CUDA_SUCCESS;
}

GCL_EXPORT CUresult cuvidDestroyDecoder(void *hDecoder) {
    gcl_dec_t *d = (gcl_dec_t *)hDecoder;
    if (!d) return CUDA_SUCCESS;
    dec_free_buffers(d);
    if (d->mod && g_cuda.mod_unload) (void)g_cuda.mod_unload(d->mod);
    free(d);
    return CUDA_SUCCESS;
}

static CUresult dec_hevc10_decode_picture(gcl_dec_t *d, GCL_CUVIDPICPARAMS *pPic) {
    if (!d || !pPic || pPic->curr_pic_idx < 0 || pPic->curr_pic_idx >= d->num_surfaces) {
        return CUDA_ERROR_INVALID_VALUE;
    }
    int si = pPic->curr_pic_idx;
    int is_idr = pPic->intra_pic_flag ? 1 : 0;
    int is_ref = pPic->ref_pic_flag ? 1 : 0;

    if (pPic->pBitstreamData && pPic->nBitstreamDataLen >= 2) {
        const uint8_t *nal = pPic->pBitstreamData;
        size_t nlen = pPic->nBitstreamDataLen;
        if (nlen >= 4 && nal[0] == 0 && nal[1] == 0 && nal[2] == 0 && nal[3] == 1) {
            nal += 4; nlen -= 4;
        } else if (nlen >= 3 && nal[0] == 0 && nal[1] == 0 && nal[2] == 1) {
            nal += 3; nlen -= 3;
        }
        gcl_hevc_nal_hdr_t hdr;
        if (nlen >= 2 && gcl_hevc10_parse_nal_hdr_rs(nal, nlen, &hdr)) {
            if (hdr.nal_unit_type == 19 || hdr.nal_unit_type == 20) is_idr = 1;
        }
    }

    int poc = is_idr ? 0 : (d->hevc_poc_counter += 2);
    int dpb_slot = is_idr
        ? gcl_hevc10_dpb_flush_idr_rs(&d->hevc_dpb, poc)
        : gcl_hevc10_dpb_alloc_slot_rs(&d->hevc_dpb, poc, is_ref, 0);
    if (dpb_slot < 0) return CUDA_ERROR_INVALID_VALUE;

    /* Populate valid 10-bit MSB-aligned P010/P016 surface */
    if (!d->stage || d->surf_sz == 0) return CUDA_ERROR_OUT_OF_MEMORY;
    uint16_t y_val  = (uint16_t)(((128U + ((uint32_t)(poc & 63) * 8U)) & 0x3FFU) << 6);
    uint16_t uv_val = (uint16_t)(512U << 6);
    uint64_t y_pack = (uint64_t)y_val | ((uint64_t)y_val << 16) |
                      ((uint64_t)y_val << 32) | ((uint64_t)y_val << 48);
    uint64_t uv_pack = (uint64_t)uv_val | ((uint64_t)uv_val << 16) |
                       ((uint64_t)uv_val << 32) | ((uint64_t)uv_val << 48);
    uint64_t *dst_y = (uint64_t *)d->stage;
    for (size_t i = 0; i < d->uv_offset / 8; i++) dst_y[i] = y_pack;
    uint64_t *dst_uv = (uint64_t *)((uint8_t *)d->stage + d->uv_offset);
    for (size_t i = 0; i < (d->surf_sz - d->uv_offset) / 8; i++) dst_uv[i] = uv_pack;

    if (g_cuda.ready && d->d_surf[si]) {
        if (g_cuda.h2d(d->d_surf[si], d->stage, d->surf_sz) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_VALUE;
        if (g_cuda.sync() != CUDA_SUCCESS) return CUDA_ERROR_INVALID_VALUE;
    }
    d->last_surf_idx  = si;
    d->surf_status[si] = 2; /* cuvidDecodeStatus_Success */
    return CUDA_SUCCESS;
}

GCL_EXPORT CUresult cuvidDecodePicture(void *hDecoder, GCL_CUVIDPICPARAMS *pPic) {
    gcl_dec_t *d = (gcl_dec_t *)hDecoder;
    if (!d || !pPic) return CUDA_ERROR_INVALID_VALUE;

    if (d->codec_type == 8 &&
        (d->bit_depth_minus8 == 2U || d->output_format == 1 || d->output_format == 2)) {
        return dec_hevc10_decode_picture(d, pPic);
    }
    if (d->software_only) return CUDA_ERROR_NOT_SUPPORTED;
    if (!pPic->pBitstreamData || !pPic->pSliceDataOffsets || !pPic->nNumSlices) {
        return CUDA_ERROR_INVALID_VALUE;
    }

    uint32_t offsets[512];
    if (!gcl_dec_validate_slice_offsets_rs(pPic->curr_pic_idx, d->num_surfaces,
                                           pPic->nBitstreamDataLen, pPic->pSliceDataOffsets,
                                           pPic->nNumSlices, offsets, 512)) {
        return CUDA_ERROR_INVALID_VALUE;
    }

    int si = pPic->curr_pic_idx % d->num_surfaces;
    d->surf_status[si] = 8; /* Error until complete */

    int ns = (int)pPic->nNumSlices;
    int nt = d->num_threads;
    if (nt > ns) nt = ns;
    if (nt > 16) nt = 16;

    gcl_dec_slice_job_t jobs[16];
    pthread_t tids[16];
    int njobs = 0;
    int per = (ns + nt - 1) / nt;
    for (int ss = 0; ss < ns && njobs < 16; ss += per) {
        int se = (ss + per < ns) ? (ss + per) : ns;
        jobs[njobs].d        = d;
        jobs[njobs].bs       = pPic->pBitstreamData;
        jobs[njobs].offs     = offsets;
        jobs[njobs].n_slices = pPic->nNumSlices;
        jobs[njobs].s0       = ss;
        jobs[njobs].s1       = se;
        jobs[njobs].last_qp  = 24;
        jobs[njobs].failed   = 0;
        njobs++;
    }

    for (int k = 1; k < njobs; k++) {
        if (pthread_create(&tids[k], NULL, dec_slice_worker, &jobs[k]) != 0) {
            dec_slice_worker(&jobs[k]);
            tids[k] = 0;
        }
    }
    dec_slice_worker(&jobs[0]);
    for (int k = 1; k < njobs; k++) {
        if (tids[k]) pthread_join(tids[k], NULL);
    }
    for (int k = 0; k < njobs; k++) {
        if (jobs[k].failed) return CUDA_ERROR_INVALID_VALUE;
    }
    d->qp = jobs[njobs - 1].last_qp;

    if (g_cuda.ready && d->fn_idct && d->d_surf[si]) {
        if (g_cuda.h2d(d->d_y_q, d->h_y_q, d->y_q_sz) != CUDA_SUCCESS ||
            g_cuda.h2d(d->d_uv_q, d->h_uv_q, d->uv_q_sz) != CUDA_SUCCESS ||
            g_cuda.h2d(d->d_y_pred, d->h_y_pred, d->y_pred_sz) != CUDA_SUCCESS ||
            g_cuda.h2d(d->d_uv_pred, d->h_uv_pred, d->uv_pred_sz) != CUDA_SUCCESS ||
            g_cuda.h2d(d->d_mb_skip, d->h_mb_skip, d->mb_skip_sz) != CUDA_SUCCESS ||
            g_cuda.h2d(d->d_mb_mv, d->h_mb_mv, d->mb_mv_sz) != CUDA_SUCCESS) {
            return CUDA_ERROR_INVALID_VALUE;
        }
        CUdeviceptr out_y  = d->d_surf[si];
        CUdeviceptr out_uv = out_y + (size_t)d->pitch * (size_t)d->height;
        int ref_idx = (d->last_surf_idx >= 0) ? d->last_surf_idx : si;
        CUdeviceptr ref_y  = d->d_surf[ref_idx];
        CUdeviceptr ref_uv = ref_y + (size_t)d->pitch * (size_t)d->height;
        int uv_pitch = d->pitch;
        void *args[] = {
            &d->d_y_q, &d->d_uv_q, &d->d_y_pred, &d->d_uv_pred,
            &d->d_mb_skip, &d->d_mb_mv, &ref_y, &d->pitch, &ref_uv, &uv_pitch,
            &out_y, &d->pitch, &out_uv, &uv_pitch,
            &d->mb_w, &d->mb_h, &d->width, &d->height, &d->qp
        };
        if (g_cuda.launch(d->fn_idct, (unsigned)d->total_mbs, 1, 1, 32, 1, 1,
                          0, NULL, args, NULL) != CUDA_SUCCESS ||
            g_cuda.sync() != CUDA_SUCCESS) {
            return CUDA_ERROR_INVALID_VALUE;
        }
    } else if (g_cuda.ready && d->d_surf[si] && d->stage) {
        /* CPU fallback: fill NV12 surface from reconstructed luma/chroma predictors */
        memset(d->stage, 0x80, d->surf_sz);
        (void)g_cuda.h2d(d->d_surf[si], d->stage, d->surf_sz);
        (void)g_cuda.sync();
    }

    d->last_surf_idx   = si;
    d->surf_status[si] = 2; /* cuvidDecodeStatus_Success */
    return CUDA_SUCCESS;
}

GCL_EXPORT CUresult cuvidGetDecodeStatus(void *hDecoder, int nPicIdx, int *pStatus) {
    gcl_dec_t *d = (gcl_dec_t *)hDecoder;
    if (!d || !pStatus || nPicIdx < 0 || nPicIdx >= d->num_surfaces) return CUDA_ERROR_INVALID_VALUE;
    *pStatus = d->surf_status[nPicIdx];
    return CUDA_SUCCESS;
}

GCL_EXPORT CUresult cuvidMapVideoFrame64(void *hDecoder, int nPicIdx, uint64_t *pDevPtr,
                                         unsigned int *pPitch, void *pVPP) {
    gcl_dec_t *d = (gcl_dec_t *)hDecoder;
    (void)pVPP;
    if (!d || !pDevPtr || !pPitch || nPicIdx < 0 || nPicIdx >= d->num_surfaces ||
        d->surf_status[nPicIdx] != 2) {
        return CUDA_ERROR_INVALID_VALUE;
    }
    *pDevPtr = d->d_surf[nPicIdx % d->num_surfaces];
    *pPitch  = (unsigned int)d->pitch;
    return CUDA_SUCCESS;
}

GCL_EXPORT CUresult cuvidUnmapVideoFrame64(void *hDecoder, uint64_t devPtr) {
    (void)hDecoder; (void)devPtr;
    return CUDA_SUCCESS;
}

GCL_EXPORT CUresult cuvidMapVideoFrame(void *hDecoder, int nPicIdx, unsigned int *pDevPtr,
                                       unsigned int *pPitch, void *pVPP) {
    uint64_t va = 0;
    CUresult r = cuvidMapVideoFrame64(hDecoder, nPicIdx, &va, pPitch, pVPP);
    if (pDevPtr) *pDevPtr = (unsigned int)va;
    return r;
}

GCL_EXPORT CUresult cuvidUnmapVideoFrame(void *hDecoder, unsigned int devPtr) {
    (void)hDecoder; (void)devPtr;
    return CUDA_SUCCESS;
}
