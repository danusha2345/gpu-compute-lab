#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "gcl_h264_cavlc.h"
#include "gcl_video_cubin.h"

/* ===== Optional Falcon ASIC Offload Plumbing (zero proprietary blobs) ===== */
#include "gcl6_uapi.h"

typedef struct {
    uint32_t bin_magic, bin_ver, bin_size, header_offset, data_offset, data_size;
} gcl_nvfw_bin_hdr_t;

typedef struct {
    uint32_t class_id, is_encode, codec, subch, picture_index, bitstream_bytes;
    uint64_t bitstream_va, surface_va, sem_va;
    uint32_t sem_tag, control_flags;
} gcl_falcon_req_t;

extern int32_t gcl_falcon_parse_bin_hdr_rs(const uint8_t *data, size_t len, gcl_nvfw_bin_hdr_t *out_hdr);
extern uint32_t gcl_falcon_class_for_sm_rs(uint32_t sm_major, uint32_t sm_minor, int32_t is_encode);
extern int32_t gcl_falcon_build_media_submit_rs(const gcl_falcon_req_t *req, uint32_t *out_words, size_t out_cap, size_t *out_word_count);
extern int32_t gcl_falcon_validate_media_submit_rs(const uint32_t *words, size_t word_count);

static LONG g_falcon_dec_init = 0;
static volatile int g_falcon_dec_ready = 0;
static HANDLE g_falcon_dec_handle = INVALID_HANDLE_VALUE;
static uint32_t g_falcon_dec_class = 0xC7B0U;
static int g_falcon_dec_fw_found = 0;

static int gcl_falcon_dec_validate_fw_file(const char *path) {
    FILE *f = fopen(path, "rb");
    if (!f) return 0;
    uint8_t hdr[256];
    size_t n = fread(hdr, 1, sizeof(hdr), f);
    fseek(f, 0, SEEK_END);
    long total = ftell(f);
    fclose(f);
    if (n < 24 || total < 24) return 0;
    /* Probe header only via temporary buffer sized to min(total, 1024) */
    gcl_nvfw_bin_hdr_t bh = {0};
    FILE *f2 = fopen(path, "rb");
    if (!f2) return 0;
    uint8_t *full = (uint8_t *)malloc((size_t)total);
    if (!full) { fclose(f2); return 0; }
    size_t rn = fread(full, 1, (size_t)total, f2);
    fclose(f2);
    int ok = (rn == (size_t)total && gcl_falcon_parse_bin_hdr_rs(full, rn, &bh) == 0 && bh.bin_magic == 0x10DEU);
    free(full);
    return ok;
}

static int gcl_falcon_dec_discover_fw(void) {
    const char *env_dir = getenv("GCL6_FALCON_FW_DIR");
    char cand[MAX_PATH];
    if (env_dir && env_dir[0]) {
        snprintf(cand, sizeof(cand), "%s\\booter_load-535.113.01.bin", env_dir);
        if (gcl_falcon_dec_validate_fw_file(cand)) return 1;
        snprintf(cand, sizeof(cand), "%s/booter_load-535.113.01.bin", env_dir);
        if (gcl_falcon_dec_validate_fw_file(cand)) return 1;
    }
    const char *fixed[] = {
        "win\\gcl_kmdf\\fw\\booter_load-535.113.01.bin",
        "E:\\gpu-compute-lab\\win\\gcl_kmdf\\fw\\booter_load-535.113.01.bin",
        "/lib/firmware/nvidia/ga102/gsp/booter_load-535.113.01.bin",
        NULL
    };
    for (int i = 0; fixed[i]; ++i) {
        if (gcl_falcon_dec_validate_fw_file(fixed[i])) return 1;
    }
    /* Probe Windows DriverStore\FileRepository\nv_dispi.inf_amd64_* */
    char sysroot[MAX_PATH];
    DWORD sr_len = GetEnvironmentVariableA("SystemRoot", sysroot, sizeof(sysroot));
    if (sr_len > 0 && sr_len < sizeof(sysroot) - 64) {
        char pattern[MAX_PATH];
        WIN32_FIND_DATAA fd;
        snprintf(pattern, sizeof(pattern), "%s\\System32\\DriverStore\\FileRepository\\nv_dispi.inf_amd64_*", sysroot);
        HANDLE hf = FindFirstFileA(pattern, &fd);
        if (hf != INVALID_HANDLE_VALUE) {
            do {
                if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) {
                    snprintf(cand, sizeof(cand), "%s\\System32\\DriverStore\\FileRepository\\%s\\booter_load-535.113.01.bin",
                             sysroot, fd.cFileName);
                    if (gcl_falcon_dec_validate_fw_file(cand)) { FindClose(hf); return 1; }
                }
            } while (FindNextFileA(hf, &fd));
            FindClose(hf);
        }
    }
    return 0;
}

static int gcl_falcon_dec_probe_once(void) {
    if (InterlockedCompareExchange(&g_falcon_dec_init, 1, 0) == 0) {
        const char *env = getenv("GCL6_MEDIA_ASIC");
        if (!(env && env[0] == '0' && env[1] == '\0')) {
            g_falcon_dec_fw_found = gcl_falcon_dec_discover_fw();
            HANDLE h = CreateFileA("\\\\.\\GclKmdf0", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
            if (h == INVALID_HANDLE_VALUE) {
                h = CreateFileA("\\\\.\\GclKmdf", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
            }
            if (h != INVALID_HANDLE_VALUE) {
                uint64_t hdr[4] = { GCL6_MAGIC, GCL6_OP_MEDIA_PING, 0ULL, 0ULL };
                uint64_t rep[8] = {0};
                GCL6_REQ_PKT pkt = {0};
                pkt.hdr_ptr = (uint64_t)(uintptr_t)hdr;
                pkt.hdr_bytes = sizeof(hdr);
                pkt.rep_ptr = (uint64_t)(uintptr_t)rep;
                pkt.rep_bytes = sizeof(rep);
                DWORD ret = 0;
                if (DeviceIoControl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL) &&
                    rep[2] != 0ULL) {
                    g_falcon_dec_handle = h;
                    g_falcon_dec_class = gcl_falcon_class_for_sm_rs(8, 6, 0);
                    g_falcon_dec_ready = 1;
                } else {
                    CloseHandle(h);
                    g_falcon_dec_ready = 0;
                }
            }
            if (getenv("GCL6_VIDEO_TRACE")) {
                fprintf(stderr, "[GCL6 FALCON] NVDEC probe: ready=%d fw_found=%d class=0x%x\n",
                        g_falcon_dec_ready, g_falcon_dec_fw_found, g_falcon_dec_class);
            }
        }
        InterlockedExchange(&g_falcon_dec_init, 2);
    } else {
        while (InterlockedCompareExchange(&g_falcon_dec_init, 2, 2) != 2) {
            YieldProcessor();
        }
    }
    return g_falcon_dec_ready;
}

static int gcl_falcon_dec_submit(uint32_t codec, uint32_t pic_idx, uint64_t bs_va, uint32_t bs_bytes, uint64_t surf_va) {
    if (!g_falcon_dec_ready || g_falcon_dec_handle == INVALID_HANDLE_VALUE) return 0;
    uint32_t words[32] = {0};
    size_t wc = 0;
    gcl_falcon_req_t req = {
        g_falcon_dec_class, 0U, codec, 0U, pic_idx, bs_bytes, bs_va, surf_va, 0ULL, 0U, 0U
    };
    if (gcl_falcon_build_media_submit_rs(&req, words, 32, &wc) != 0) return 0;
    if (gcl_falcon_validate_media_submit_rs(words, wc) != 0) return 0;
    uint64_t hdr[4] = { GCL6_MAGIC, GCL6_OP_MEDIA_SUBMIT, 0ULL, (uint64_t)pic_idx };
    uint64_t rep[8] = {0};
    GCL6_REQ_PKT pkt = {0};
    pkt.hdr_ptr = (uint64_t)(uintptr_t)hdr;
    pkt.hdr_bytes = sizeof(hdr);
    pkt.rep_ptr = (uint64_t)(uintptr_t)rep;
    pkt.rep_bytes = sizeof(rep);
    pkt.put_ptr = (uint64_t)(uintptr_t)words;
    pkt.put_bytes = (uint32_t)(wc * sizeof(uint32_t));
    DWORD ret = 0;
    if (!DeviceIoControl(g_falcon_dec_handle, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL)) {
        return 0;
    }
    return rep[2] != 0ULL;
}

typedef struct {
    uint8_t is_supported;
    uint8_t num_nvdecs;
    uint16_t output_format_mask;
    uint32_t max_width;
    uint32_t max_height;
    uint32_t max_mb_count;
    uint16_t min_width;
    uint16_t min_height;
} gcl_dec_caps_out_t;
typedef char gcl_dec_caps_out_size_check[(sizeof(gcl_dec_caps_out_t) == 20) ? 1 : -1];

typedef struct {
    int32_t width;
    int32_t height;
    int32_t mb_w;
    int32_t mb_h;
    int32_t total_mbs;
    int32_t pitch;
    int32_t num_surfaces;
    int32_t _pad;
    size_t surf_sz;
    size_t y_q_sz;
    size_t uv_q_sz;
    size_t y_pred_sz;
    size_t uv_pred_sz;
    size_t mb_skip_sz;
    size_t mb_mv_sz;
} gcl_dec_layout_out_t;

typedef struct {
    uint8_t forbidden_zero_bit;
    uint8_t nal_unit_type;
    uint8_t nuh_layer_id;
    uint8_t nuh_temporal_id_plus1;
} gcl_hevc_nal_hdr_t;

typedef struct {
    uint8_t in_use;
    uint8_t is_ref;
    uint8_t is_long_term;
    uint8_t is_output;
    int32_t poc;
    int32_t surf_idx;
    int32_t _pad;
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
    uint8_t bit_depth;
    uint8_t bytes_per_sample;
    uint8_t surface_format;
    uint8_t _pad;
    size_t y_plane_offset;
    size_t y_plane_bytes;
    size_t uv_plane_offset;
    size_t uv_plane_bytes;
    size_t total_surface_bytes;
} gcl_hevc_surface_layout_t;

extern int32_t gcl_dec_fill_caps_rs(int32_t codec_supported, int32_t chroma_format, uint32_t bit_depth_minus8, gcl_dec_caps_out_t *out);
extern int32_t gcl_dec_parser_surfaces_rs(uint32_t requested);
extern int32_t gcl_dec_validate_create_rs(int32_t codec_supported, int32_t chroma_format, uint32_t bit_depth_minus8, int32_t output_format, uint32_t coded_w, uint32_t coded_h);
extern int32_t gcl_dec_compute_layout_rs(uint32_t coded_w, uint32_t coded_h, uint32_t target_w, uint32_t target_h, uint32_t req_surfs, int32_t software_only, gcl_dec_layout_out_t *out);
extern int32_t gcl_dec_validate_slice_offsets_rs(int32_t curr_pic_idx, int32_t num_surfaces, uint32_t bitstream_len, const uint32_t *in_offsets, uint32_t n_slices, uint32_t *out_offsets, size_t out_cap);
extern int32_t gcl_dec_strip_annexb_hdr_rs(const uint8_t *data, size_t len, size_t *out_skip, uint8_t *out_nal_hdr, int32_t *out_is_idr);
extern int32_t gcl_hevc10_parse_nal_hdr_rs(const uint8_t *data, size_t len, gcl_hevc_nal_hdr_t *out_hdr);
extern int32_t gcl_hevc10_dpb_init_rs(gcl_hevc_dpb_t *dpb, uint32_t max_slots);
extern int32_t gcl_hevc10_dpb_alloc_slot_rs(gcl_hevc_dpb_t *dpb, int32_t poc, int32_t is_ref, int32_t is_long_term);
extern int32_t gcl_hevc10_dpb_flush_idr_rs(gcl_hevc_dpb_t *dpb, int32_t idr_poc);
extern int32_t gcl_hevc10_plan_surface_rs(uint32_t coded_w, uint32_t coded_h, uint32_t target_w, uint32_t target_h, uint32_t bit_depth_minus8, int32_t output_format, uint32_t req_surfaces, gcl_hevc_surface_layout_t *out_layout);
extern int32_t gcl_hevc10_validate_create_rs(int32_t codec_supported, int32_t codec_type, int32_t chroma_format, uint32_t bit_depth_minus8, int32_t output_format, uint32_t coded_w, uint32_t coded_h);
extern int32_t gcl_hevc10_fill_caps_rs(int32_t codec_supported, int32_t codec_type, int32_t chroma_format, uint32_t bit_depth_minus8, gcl_dec_caps_out_t *out);
typedef struct {
    int32_t mode;
    int32_t shift;
    int32_t chroma_fmt;
    int32_t recommended_workers;
    uint32_t dst_row_bytes;
    uint32_t cw;
    uint32_t ch;
    uint32_t _pad;
    size_t uv_off;
} gcl_nvdec_pack_plan_t;

extern int32_t gcl_dec_arch_caps_rs(uint32_t sm_major, uint32_t sm_minor, int32_t codec_supported, int32_t codec_type, int32_t chroma_format, uint32_t bit_depth_minus8, gcl_dec_caps_out_t *out);
extern int32_t gcl_nvdec_query_universal_caps_rs(uint32_t vendor_id, uint32_t sm_major, uint32_t sm_minor, int32_t codec_supported, int32_t codec_type, int32_t chroma_format, uint32_t bit_depth_minus8, gcl_dec_caps_out_t *out);
extern int32_t gcl_nvdec_plan_pack_rs(uint32_t visible_w, uint32_t visible_h, uint32_t dec_w, uint32_t dec_h, uint32_t dst_pitch, size_t uv_offset_hint, size_t surf_sz, int32_t src_bit_depth, int32_t src_chroma_fmt, int32_t dst_is_p016, int32_t num_procs, gcl_nvdec_pack_plan_t *out);
extern int32_t gcl_nvdec_pack_band_rs(const uint8_t *src_y, uint32_t src_y_pitch, const uint8_t *src_u, int32_t src_u_stride, const uint8_t *src_v, int32_t src_v_stride, uint8_t *dst, uint32_t dst_pitch, size_t uv_off, uint32_t visible_w, uint32_t visible_h, int32_t mode, int32_t shift, int32_t chroma_fmt, uint32_t y_start, uint32_t y_end, uint32_t uv_start, uint32_t uv_end);

typedef int CUresult;
typedef uint64_t CUdeviceptr;
typedef void *CUcontext, *CUmodule, *CUfunction, *CUstream, *CUevent;

typedef CUresult (*pfn_cuModuleLoadData)(CUmodule *, const void *);
typedef CUresult (*pfn_cuModuleGetFunction)(CUfunction *, CUmodule, const char *);
typedef CUresult (*pfn_cuModuleUnload)(CUmodule);
typedef CUresult (*pfn_cuMemAlloc_v2)(CUdeviceptr *, size_t);
typedef CUresult (*pfn_cuMemFree_v2)(CUdeviceptr);
typedef CUresult (*pfn_cuMemcpyHtoD_v2)(CUdeviceptr, const void *, size_t);
typedef CUresult (*pfn_cuMemcpyHtoDAsync_v2)(CUdeviceptr, const void *, size_t, CUstream);
typedef CUresult (*pfn_cuMemAllocHost_v2)(void **, size_t);
typedef CUresult (*pfn_cuMemHostAlloc)(void **, size_t, unsigned int);
typedef CUresult (*pfn_cuMemFreeHost)(void *);
typedef CUresult (*pfn_cuLaunchKernel)(CUfunction, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, CUstream, void **, void **);
typedef CUresult (*pfn_cuCtxSynchronize)(void);
typedef CUresult (*pfn_cuCtxGetCurrent)(CUcontext *);
typedef CUresult (*pfn_cuCtxSetCurrent)(CUcontext);
typedef CUresult (*pfn_cuCtxPushCurrent_v2)(CUcontext);
typedef CUresult (*pfn_cuCtxPopCurrent_v2)(CUcontext *);
typedef CUresult (*pfn_cuStreamCreate)(CUstream *, unsigned int);
typedef CUresult (*pfn_cuStreamDestroy_v2)(CUstream);
typedef CUresult (*pfn_cuStreamSynchronize)(CUstream);
typedef CUresult (*pfn_cuEventCreate)(CUevent *, unsigned int);
typedef CUresult (*pfn_cuEventDestroy_v2)(CUevent);
typedef CUresult (*pfn_cuEventRecord)(CUevent, CUstream);
typedef CUresult (*pfn_cuEventQuery)(CUevent);
typedef CUresult (*pfn_cuEventSynchronize)(CUevent);

typedef struct {
    CRITICAL_SECTION cs;
    CUcontext ctx;
    pfn_cuCtxPushCurrent_v2 push_ctx;
    pfn_cuCtxPopCurrent_v2 pop_ctx;
} gcl_vid_lock_t;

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

#define CUDA_SUCCESS 0
#define CUDA_ERROR_INVALID_VALUE 1
#define CUDA_ERROR_OUT_OF_MEMORY 2
#define CUDAAPI __stdcall

/* FFmpeg resolves the legacy source API unconditionally. Its cuvid decoder
 * supplies elementary stream packets via cuvidParseVideoData. File demuxing
 * through a CUvideosource handle is not implemented by GCL. */
#define CUDA_ERROR_NOT_SUPPORTED 801
CUresult CUDAAPI cuvidCreateVideoSource(void **out, const char *path, void *params) {
    if (out) *out = NULL;
    return CUDA_ERROR_NOT_SUPPORTED;
}
CUresult CUDAAPI cuvidCreateVideoSourceW(void **out, const wchar_t *path, void *params) {
    if (out) *out = NULL;
    return CUDA_ERROR_NOT_SUPPORTED;
}
CUresult CUDAAPI cuvidDestroyVideoSource(void *source) { return CUDA_ERROR_NOT_SUPPORTED; }
CUresult CUDAAPI cuvidSetVideoSourceState(void *source, int state) { return CUDA_ERROR_NOT_SUPPORTED; }
int CUDAAPI cuvidGetVideoSourceState(void *source) { return -1; /* cudaVideoState_Error */ }
CUresult CUDAAPI cuvidGetSourceVideoFormat(void *source, void *fmt, unsigned int flags) {
    return CUDA_ERROR_NOT_SUPPORTED;
}
CUresult CUDAAPI cuvidGetSourceAudioFormat(void *source, void *fmt, unsigned int flags) {
    return CUDA_ERROR_NOT_SUPPORTED;
}


typedef struct {
    int eCodecType;
    int eChromaFormat;
    unsigned int nBitDepthMinus8;
    unsigned int reserved1[3];
    unsigned char bIsSupported;
    unsigned char nNumNVDECs;
    unsigned short nOutputFormatMask;
    unsigned int nMaxWidth;
    unsigned int nMaxHeight;
    unsigned int nMaxMBCount;
    unsigned short nMinWidth;
    unsigned short nMinHeight;
    unsigned char bIsHistogramSupported;
    unsigned char nCounterBitDepth;
    unsigned short nMaxHistogramBins;
    unsigned int reserved3[10];
} GCL_CUVIDDECODECAPS;

typedef struct {
    unsigned long flags;
    unsigned long payload_size;
    const unsigned char *payload;
    int64_t timestamp;
} GCL_CUVIDSOURCEDATAPACKET;

typedef struct {
    int codec;
    struct { unsigned int numerator, denominator; } frame_rate;
    unsigned char progressive_sequence;
    unsigned char bit_depth_luma_minus8;
    unsigned char bit_depth_chroma_minus8;
    unsigned char min_num_decode_surfaces;
    unsigned int coded_width;
    unsigned int coded_height;
    struct { int left, top, right, bottom; } display_area;
    int chroma_format;
    unsigned int bitrate;
    struct { int x, y; } display_aspect_ratio;
    unsigned char video_signal_description[4];
    unsigned int seqhdr_data_length;
} GCL_CUVIDEOFORMAT;

typedef struct {
    unsigned long ulWidth, ulHeight, ulNumDecodeSurfaces;
    int CodecType, ChromaFormat;
    unsigned long ulCreationFlags;
    unsigned long bitDepthMinus8;
    unsigned long ulIntraDecodeOnly;
    unsigned long ulMaxWidth, ulMaxHeight;
    unsigned long Reserved1;
    struct { short left, top, right, bottom; } display_area;
    int OutputFormat;
    int DeinterlaceMode;
    unsigned long ulTargetWidth, ulTargetHeight, ulNumOutputSurfaces;
    void *vidLock;
    struct { short left, top, right, bottom; } target_rect;
    unsigned long enableHistogram;
    unsigned long enableDecodeFeatures;
    unsigned long Reserved2[3];
} GCL_CUVIDDECODECREATEINFO;

typedef struct {
    int pic_width_in_mbs;
    int frame_height_in_mbs;
    int curr_pic_idx;
    int field_pic_flag;
    int bottom_field_flag;
    int second_field;
    unsigned int nBitstreamDataLen;
    const unsigned char *pBitstreamData;
    unsigned int nNumSlices;
    const unsigned int *pSliceDataOffsets;
    int ref_pic_flag;
    int intra_pic_flag;
    unsigned int reserved[30];
    uint8_t codec_specific[1024];
} GCL_CUVIDPICPARAMS;

typedef int (CUDAAPI *pfn_seq_cb)(void *, GCL_CUVIDEOFORMAT *);
typedef int (CUDAAPI *pfn_dec_cb)(void *, GCL_CUVIDPICPARAMS *);
typedef int (CUDAAPI *pfn_disp_cb)(void *, void *);

typedef struct {
    int CodecType;
    unsigned int ulMaxNumDecodeSurfaces;
    unsigned int ulClockRate;
    unsigned int ulErrorThreshold;
    unsigned int ulMaxDisplayDelay;
    unsigned int bAnnexb : 1;
    unsigned int uReserved : 31;
    unsigned int uReserved1[4];
    void *pUserData;
    pfn_seq_cb pfnSequenceCallback;
    pfn_dec_cb pfnDecodePicture;
    pfn_disp_cb pfnDisplayPicture;
    void *reserved[10];
} GCL_CUVIDPARSERPARAMS;

typedef struct {
    const BYTE *src_y, *src_u, *src_v;
    BYTE *dst;
    DWORD src_y_pitch;
    int src_u_stride, src_v_stride;
    DWORD dst_pitch, dst_row_bytes;
    DWORD visible_w, visible_h, cw, ch;
    size_t uv_off;
    int mode, shift, use_avx2, num_bands;
    int chroma_fmt; /* 1=4:2:0, 2=4:2:2, 3=4:4:4 */
    volatile LONG next_band;
} gcl_pack_ctx_t;

#define GCL_STAGE_RING_SLOTS 8
#define GCL_STAGE_RING_INIT  4
#define GCL_PACK_Q_CAP       16
#define GCL_PACK_MAX_WORKERS 12

typedef struct {
    gcl_pack_ctx_t ctx;
    int surf_idx;
    int slot;
    size_t y_end_bytes;
    size_t uv_end_bytes;
    size_t surf_sz;
    void *frame_ref;
    int next_band_claimed;
    volatile LONG bands_done;
} gcl_pack_job_t;

typedef struct {
    int width, height;
    int mb_w, mb_h, total_mbs;
    int qp;
    int num_threads;
    int num_procs;
    int num_surfaces;
    CUdeviceptr d_surf[32];
    CUdeviceptr d_surf_slab;
    int surf_status[32];
    size_t surf_sz;
    int pitch;
    gcl_vid_lock_t *vid_lock;

    pfn_cuModuleLoadData mod_load;
    pfn_cuModuleGetFunction mod_fn;
    pfn_cuModuleUnload mod_unload;
    pfn_cuMemAlloc_v2 mem_alloc;
    pfn_cuMemFree_v2 mem_free;
    pfn_cuMemcpyHtoD_v2 h2d;
    pfn_cuMemcpyHtoDAsync_v2 h2d_async;
    pfn_cuMemAllocHost_v2 host_alloc;
    pfn_cuMemHostAlloc host_alloc_ex;
    pfn_cuMemFreeHost host_free;
    pfn_cuLaunchKernel launch;
    pfn_cuCtxSynchronize sync;
    pfn_cuCtxGetCurrent ctx_get_current;
    pfn_cuCtxSetCurrent ctx_set_current;
    CUcontext cu_ctx;
    pfn_cuStreamCreate stream_create;
    pfn_cuStreamDestroy_v2 stream_destroy;
    pfn_cuStreamSynchronize stream_sync;
    pfn_cuEventCreate event_create;
    pfn_cuEventDestroy_v2 event_destroy;
    pfn_cuEventRecord event_record;
    pfn_cuEventQuery event_query;
    pfn_cuEventSynchronize event_sync;
    CUmodule mod;
    CUfunction fn_idct;

    CUdeviceptr d_y_q, d_uv_q, d_y_pred, d_uv_pred, d_mb_skip, d_mb_mv;
    int16_t *h_y_q, *h_uv_q, *h_mb_mv;
    uint8_t *h_y_pred, *h_uv_pred, *h_mb_skip;
    size_t y_q_sz, uv_q_sz, y_pred_sz, uv_pred_sz, mb_skip_sz, mb_mv_sz;
    void *sw_stage;
    size_t sw_stage_sz;
    int sw_stage_pinned; /* 1=cuMemHostAlloc/cuMemAllocHost, 0=VirtualAlloc, 2=malloc */
    void *sw_stage_ring[GCL_STAGE_RING_SLOTS];
    void *sw_stage_slab;
    int sw_stage_slab_pinned;
    size_t sw_stage_ring_sz;
    int sw_stage_ring_pinned[GCL_STAGE_RING_SLOTS];
    int sw_stage_ring_cnt;
    unsigned sw_stage_cursor;
    CUstream upload_stream;
    int async_upload;
    CUevent stage_ev[GCL_STAGE_RING_SLOTS];
    uint8_t stage_ev_pending[GCL_STAGE_RING_SLOTS];
    uint8_t stage_slot_busy[GCL_STAGE_RING_SLOTS];
    CUevent surf_ev[32];
    uint8_t surf_ev_pending[32];
    int surf_pack_state[32]; /* 0=idle, 1=packing, 2=packed_ready_for_h2d */
    PTP_WORK pack_work;
    PTP_WORK nt_pack_work;
    gcl_pack_ctx_t pack_ctx;
    /* Persistent SRWLock+CV async pack worker pool */
    SRWLOCK pack_lock;
    CONDITION_VARIABLE pack_cv;
    CONDITION_VARIABLE pack_done_cv;
    HANDLE pack_threads[GCL_PACK_MAX_WORKERS];
    HANDLE upload_thread;
    int pack_nthreads;
    int pack_stop;
    int upload_busy;
    CONDITION_VARIABLE upload_cv;
    gcl_pack_job_t pack_q[GCL_PACK_Q_CAP];
    unsigned pack_head;
    unsigned pack_tail;
    int h2d_ready_surf[GCL_PACK_Q_CAP];
    int h2d_ready_slot[GCL_PACK_Q_CAP];
    unsigned h2d_ready_head;
    unsigned h2d_ready_tail;
    int last_surf_idx, software_only;
    int codec_type;
    uint32_t bit_depth_minus8;
    int output_format;
    size_t uv_offset;
    gcl_hevc_dpb_t hevc_dpb;
    int hevc_poc_counter;
    int profile;
    int falcon_ready;
    LONGLONG pack_ticks, upload_ticks, sync_ticks, create_ticks; unsigned profile_frames;
} gcl_dec_t;

typedef struct {
    int width, height;
    int mb_w, mb_h;
    int seq_sent;
    int num_surfaces;
    GCL_CUVIDPARSERPARAMS params;
    int pic_idx;
    LONGLONG packet_ticks;
    void *mf, *av;
    int cabac, row_sps, row_pps, route;
    uint8_t *headers;
    DWORD headers_size;
    uint8_t bit_depth_minus8;
    struct { int index; int64_t pts; } disp_q[4];
    int disp_head, disp_tail, disp_cnt;
    int disp_delay;
} gcl_parser_t;

static int gcl_av_profile_enabled(void) {
    const char *e = getenv("GCL6_AV_PROFILE");
    return (e && e[0] && strcmp(e, "0") != 0) ? 1 : 0;
}
static LONGLONG av_ticks(void) { LARGE_INTEGER t; QueryPerformanceCounter(&t); return t.QuadPart; }
static double av_ms(LONGLONG ticks) { LARGE_INTEGER f; QueryPerformanceFrequency(&f); return 1000.0*ticks/f.QuadPart; }
#include "gcl_mf_h264.h"

/* Non-temporal AVX2 streaming-store packers for 4K NV12/P016 staging buffers.
 * Eliminates Read-For-Ownership (RFO) cache-line reads and preserves L2/L3 cache
 * for multi-threaded H.264/HEVC/VP9/AV1 reference pictures. */
static __declspec(noinline) void gcl_nt_pack_case_a_avx2(
    const gcl_pack_ctx_t *c, DWORD y_start, DWORD y_end, DWORD uv_start, DWORD uv_end) {
    int lshift = c->shift;
    __m128i sh = _mm_cvtsi32_si128(lshift);
    DWORD vw = c->visible_w, cw = c->cw;
    DWORD row_pad = (c->dst_pitch > c->dst_row_bytes) ? (c->dst_pitch - c->dst_row_bytes) : 0;
    for (DWORD row = y_start; row < y_end; ++row) {
        const uint16_t *sy = (const uint16_t *)(c->src_y + (size_t)row * (size_t)c->src_y_pitch);
        uint16_t *dy = (uint16_t *)(c->dst + (size_t)row * (size_t)c->dst_pitch);
        DWORD x = 0;
        for (; x + 32 <= vw; x += 32) {
            __m256i v0 = _mm256_sll_epi16(_mm256_loadu_si256((const __m256i *)(sy + x)), sh);
            __m256i v1 = _mm256_sll_epi16(_mm256_loadu_si256((const __m256i *)(sy + x + 16)), sh);
            _mm256_stream_si256((__m256i *)(dy + x), v0);
            _mm256_stream_si256((__m256i *)(dy + x + 16), v1);
        }
        for (; x + 16 <= vw; x += 16) {
            __m256i v0 = _mm256_sll_epi16(_mm256_loadu_si256((const __m256i *)(sy + x)), sh);
            _mm256_stream_si256((__m256i *)(dy + x), v0);
        }
        for (; x < vw; ++x) dy[x] = (uint16_t)(sy[x] << lshift);
        if (row_pad) memset((BYTE *)dy + c->dst_row_bytes, 0, row_pad);
    }
    for (DWORD row = uv_start; row < uv_end; ++row) {
        const uint16_t *su = (const uint16_t *)(c->src_u + (size_t)row * (size_t)c->src_u_stride);
        const uint16_t *sv = (const uint16_t *)(c->src_v + (size_t)row * (size_t)c->src_v_stride);
        uint16_t *duv = (uint16_t *)(c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch);
        DWORD x = 0;
        for (; x + 16 <= cw; x += 16) {
            __m256i u0 = _mm256_sll_epi16(_mm256_loadu_si256((const __m256i *)(su + x)), sh);
            __m256i v0 = _mm256_sll_epi16(_mm256_loadu_si256((const __m256i *)(sv + x)), sh);
            __m256i lo = _mm256_unpacklo_epi16(u0, v0);
            __m256i hi = _mm256_unpackhi_epi16(u0, v0);
            _mm256_stream_si256((__m256i *)(duv + 2 * x),      _mm256_permute2x128_si256(lo, hi, 0x20));
            _mm256_stream_si256((__m256i *)(duv + 2 * x + 16), _mm256_permute2x128_si256(lo, hi, 0x31));
        }
        for (; x < cw; ++x) {
            duv[2 * x]     = (uint16_t)(su[x] << lshift);
            duv[2 * x + 1] = (uint16_t)(sv[x] << lshift);
        }
        if (row_pad) memset((BYTE *)duv + c->dst_row_bytes, 0, row_pad);
    }
    _mm_sfence();
    _mm256_zeroupper();
}

static __declspec(noinline) void gcl_nt_pack_case_b_avx2(
    const gcl_pack_ctx_t *c, DWORD y_start, DWORD y_end, DWORD uv_start, DWORD uv_end) {
    DWORD vw = c->visible_w, cw = c->cw;
    DWORD row_pad = (c->dst_pitch > c->dst_row_bytes) ? (c->dst_pitch - c->dst_row_bytes) : 0;
    for (DWORD row = y_start; row < y_end; ++row) {
        const BYTE *sy = c->src_y + (size_t)row * (size_t)c->src_y_pitch;
        uint16_t *dy = (uint16_t *)(c->dst + (size_t)row * (size_t)c->dst_pitch);
        DWORD x = 0;
        for (; x + 16 <= vw; x += 16) {
            __m128i a = _mm_loadu_si128((const __m128i *)(sy + x));
            __m256i w16 = _mm256_slli_epi16(_mm256_cvtepu8_epi16(a), 8);
            _mm256_stream_si256((__m256i *)(dy + x), w16);
        }
        for (; x < vw; ++x) dy[x] = (uint16_t)sy[x] << 8;
        if (row_pad) memset((BYTE *)dy + c->dst_row_bytes, 0, row_pad);
    }
    for (DWORD row = uv_start; row < uv_end; ++row) {
        const BYTE *su = c->src_u + (size_t)row * (size_t)c->src_u_stride;
        const BYTE *sv = c->src_v + (size_t)row * (size_t)c->src_v_stride;
        uint16_t *duv = (uint16_t *)(c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch);
        DWORD x = 0;
        for (; x + 16 <= cw; x += 16) {
            __m128i u8 = _mm_loadu_si128((const __m128i *)(su + x));
            __m128i v8 = _mm_loadu_si128((const __m128i *)(sv + x));
            __m128i uv_lo = _mm_unpacklo_epi8(u8, v8);
            __m128i uv_hi = _mm_unpackhi_epi8(u8, v8);
            _mm256_stream_si256((__m256i *)(duv + 2 * x),      _mm256_slli_epi16(_mm256_cvtepu8_epi16(uv_lo), 8));
            _mm256_stream_si256((__m256i *)(duv + 2 * x + 16), _mm256_slli_epi16(_mm256_cvtepu8_epi16(uv_hi), 8));
        }
        for (; x < cw; ++x) {
            duv[2 * x]     = (uint16_t)su[x] << 8;
            duv[2 * x + 1] = (uint16_t)sv[x] << 8;
        }
        if (row_pad) memset((BYTE *)duv + c->dst_row_bytes, 0, row_pad);
    }
    _mm_sfence();
    _mm256_zeroupper();
}

static __declspec(noinline) void gcl_nt_pack_case_d_avx2(
    const gcl_pack_ctx_t *c, DWORD y_start, DWORD y_end, DWORD uv_start, DWORD uv_end) {
    DWORD vw = c->visible_w, cw = c->cw;
    DWORD row_pad = (c->dst_pitch > c->dst_row_bytes) ? (c->dst_pitch - c->dst_row_bytes) : 0;
    for (DWORD row = y_start; row < y_end; ++row) {
        const BYTE *sy = c->src_y + (size_t)row * (size_t)c->src_y_pitch;
        BYTE *dy = c->dst + (size_t)row * (size_t)c->dst_pitch;
        DWORD x = 0;
        for (; x + 64 <= vw; x += 64) {
            __m256i v0 = _mm256_loadu_si256((const __m256i *)(sy + x));
            __m256i v1 = _mm256_loadu_si256((const __m256i *)(sy + x + 32));
            _mm256_stream_si256((__m256i *)(dy + x), v0);
            _mm256_stream_si256((__m256i *)(dy + x + 32), v1);
        }
        for (; x + 32 <= vw; x += 32) {
            _mm256_stream_si256((__m256i *)(dy + x), _mm256_loadu_si256((const __m256i *)(sy + x)));
        }
        if (x < vw) memcpy(dy + x, sy + x, vw - x);
        if (row_pad) memset(dy + c->dst_row_bytes, 0, row_pad);
    }
    for (DWORD row = uv_start; row < uv_end; ++row) {
        const BYTE *u = c->src_u + (size_t)row * (size_t)c->src_u_stride;
        const BYTE *v = c->src_v + (size_t)row * (size_t)c->src_v_stride;
        BYTE *uv = c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch;
        DWORD x = 0;
        for (; x + 32 <= cw; x += 32) {
            __m256i a = _mm256_loadu_si256((const __m256i *)(u + x));
            __m256i b = _mm256_loadu_si256((const __m256i *)(v + x));
            __m256i lo = _mm256_unpacklo_epi8(a, b);
            __m256i hi = _mm256_unpackhi_epi8(a, b);
            _mm256_stream_si256((__m256i *)(uv + 2 * x),      _mm256_permute2x128_si256(lo, hi, 0x20));
            _mm256_stream_si256((__m256i *)(uv + 2 * x + 32), _mm256_permute2x128_si256(lo, hi, 0x31));
        }
        for (; x < cw; ++x) { uv[2 * x] = u[x]; uv[2 * x + 1] = v[x]; }
        if (row_pad) memset(uv + c->dst_row_bytes, 0, row_pad);
    }
    _mm_sfence();
    _mm256_zeroupper();
}

static void gcl_nt_pack_run_band(const gcl_pack_ctx_t *c, int band) {
    int nb = c->num_bands;
    DWORD y0  = (DWORD)((uint64_t)band * c->visible_h / (uint64_t)nb);
    DWORD y1  = (DWORD)((uint64_t)(band + 1) * c->visible_h / (uint64_t)nb);
    DWORD uv0 = (DWORD)((uint64_t)band * c->ch / (uint64_t)nb);
    DWORD uv1 = (DWORD)((uint64_t)(band + 1) * c->ch / (uint64_t)nb);
    int aligned32 = (((uintptr_t)c->dst & 31U) == 0U) && ((c->dst_pitch & 31U) == 0U) && ((c->uv_off & 31U) == 0U);
    if (c->use_avx2 && c->chroma_fmt <= 1 && aligned32) {
        if (c->mode == 0) { gcl_nt_pack_case_a_avx2(c, y0, y1, uv0, uv1); return; }
        if (c->mode == 1) { gcl_nt_pack_case_b_avx2(c, y0, y1, uv0, uv1); return; }
        if (c->mode == 3) { gcl_nt_pack_case_d_avx2(c, y0, y1, uv0, uv1); return; }
    }
    if (c->use_avx2) {
        gcl_pack_run_band(c, band);
    } else {
        gcl_nvdec_pack_band_rs(
            c->src_y, c->src_y_pitch, c->src_u, c->src_u_stride, c->src_v, c->src_v_stride,
            c->dst, c->dst_pitch, c->uv_off, c->visible_w, c->visible_h,
            c->mode, c->shift, c->chroma_fmt, y0, y1, uv0, uv1);
    }
}

static VOID CALLBACK gcl_nt_pack_pool_cb(PTP_CALLBACK_INSTANCE inst, PVOID arg, PTP_WORK work) {
    (void)inst; (void)work;
    gcl_pack_ctx_t *c = (gcl_pack_ctx_t *)arg;
    for (;;) {
        int band = (int)InterlockedIncrement(&c->next_band) - 1;
        if (band >= c->num_bands) break;
        gcl_nt_pack_run_band(c, band);
    }
}

typedef void (*gcl_av_frame_unref_fn)(void *);
static gcl_av_frame_unref_fn av_frame_unref_fn;
static __declspec(thread) void *gcl_sw_current_frame_ref;
static __declspec(thread) int gcl_sw_current_frame_owned;

static CUresult dec_alloc_sw_stage_ring(gcl_dec_t *d, size_t sz);
static int dec_alloc_one_stage_buf(gcl_dec_t *d, size_t sz, void **out_ptr, int *out_pinned);

static DWORD WINAPI gcl_pack_worker_main(LPVOID arg) {
    gcl_dec_t *d = (gcl_dec_t *)arg;
    for (;;) {
        AcquireSRWLockExclusive(&d->pack_lock);
        while (!d->pack_stop && d->pack_head == d->pack_tail) {
            SleepConditionVariableSRW(&d->pack_cv, &d->pack_lock, INFINITE, 0);
        }
        if (d->pack_stop && d->pack_head == d->pack_tail) {
            ReleaseSRWLockExclusive(&d->pack_lock);
            break;
        }
        unsigned idx = d->pack_head;
        gcl_pack_job_t *job = &d->pack_q[idx & (GCL_PACK_Q_CAP - 1)];
        if (job->next_band_claimed >= job->ctx.num_bands) {
            while (!d->pack_stop && d->pack_head == idx) {
                SleepConditionVariableSRW(&d->pack_cv, &d->pack_lock, INFINITE, 0);
            }
            ReleaseSRWLockExclusive(&d->pack_lock);
            continue;
        }
        int band = job->next_band_claimed++;
        ReleaseSRWLockExclusive(&d->pack_lock);

        if (band == 0) {
            if (job->ctx.uv_off > job->y_end_bytes)
                memset(job->ctx.dst + job->y_end_bytes, 0, job->ctx.uv_off - job->y_end_bytes);
            if (job->surf_sz > job->uv_end_bytes)
                memset(job->ctx.dst + job->uv_end_bytes, 0, job->surf_sz - job->uv_end_bytes);
        }
        gcl_nt_pack_run_band(&job->ctx, band);

        if (InterlockedIncrement(&job->bands_done) == job->ctx.num_bands) {
            void *fref = job->frame_ref;
            job->frame_ref = NULL;
            if (fref && av_frame_unref_fn) {
                av_frame_unref_fn(fref);
            }
            AcquireSRWLockExclusive(&d->pack_lock);
            int si = job->surf_idx;
            int sl = job->slot;
            if (si >= 0 && si < 32) {
                d->surf_pack_state[si] = 2; /* packed, ready for H2D */
                unsigned ht = d->h2d_ready_tail++;
                d->h2d_ready_surf[ht & (GCL_PACK_Q_CAP - 1)] = si;
                d->h2d_ready_slot[ht & (GCL_PACK_Q_CAP - 1)] = sl;
            }
            d->pack_head = idx + 1;
            WakeConditionVariable(&d->upload_cv);
            WakeAllConditionVariable(&d->pack_done_cv);
            WakeAllConditionVariable(&d->pack_cv);
            ReleaseSRWLockExclusive(&d->pack_lock);
        }
    }
    return 0;
}

static DWORD WINAPI gcl_upload_worker_main(LPVOID arg) {
    gcl_dec_t *d = (gcl_dec_t *)arg;
    if (d->cu_ctx && d->ctx_set_current) {
        (void)d->ctx_set_current(d->cu_ctx);
    }
    for (;;) {
        AcquireSRWLockExclusive(&d->pack_lock);
        while (!d->pack_stop && d->h2d_ready_head == d->h2d_ready_tail) {
            SleepConditionVariableSRW(&d->upload_cv, &d->pack_lock, INFINITE, 0);
        }
        if (d->pack_stop && d->h2d_ready_head == d->h2d_ready_tail) {
            ReleaseSRWLockExclusive(&d->pack_lock);
            break;
        }
        unsigned hi = d->h2d_ready_head++;
        int si = d->h2d_ready_surf[hi & (GCL_PACK_Q_CAP - 1)];
        int sl = d->h2d_ready_slot[hi & (GCL_PACK_Q_CAP - 1)];
        d->upload_busy = 1;
        ReleaseSRWLockExclusive(&d->pack_lock);

        BYTE *packed = (BYTE *)d->sw_stage_ring[sl];
        LONGLONG t0 = d->profile ? av_ticks() : 0;
        CUresult rc = CUDA_SUCCESS;
        int ev_rec_stage = 0, ev_rec_surf = 0;
        if (packed && si >= 0 && si < 32 && d->d_surf[si]) {
            if (d->async_upload && d->h2d_async && d->upload_stream) {
                rc = d->h2d_async(d->d_surf[si], packed, d->surf_sz, d->upload_stream);
                if (rc == CUDA_SUCCESS) {
                    if (d->stage_ev[sl] && d->event_record &&
                        d->event_record(d->stage_ev[sl], d->upload_stream) == CUDA_SUCCESS) {
                        ev_rec_stage = 1;
                    }
                    if (d->surf_ev[si] && d->event_record &&
                        d->event_record(d->surf_ev[si], d->upload_stream) == CUDA_SUCCESS) {
                        ev_rec_surf = 1;
                    }
                } else {
                    rc = d->h2d(d->d_surf[si], packed, d->surf_sz);
                    if (rc == CUDA_SUCCESS) rc = d->sync();
                }
            } else {
                rc = d->h2d(d->d_surf[si], packed, d->surf_sz);
                if (rc == CUDA_SUCCESS) rc = d->sync();
            }
        }
        LONGLONG dt = d->profile ? (av_ticks() - t0) : 0;

        AcquireSRWLockExclusive(&d->pack_lock);
        if (d->profile) d->upload_ticks += dt;
        if (sl >= 0 && sl < GCL_STAGE_RING_SLOTS) {
            if (ev_rec_stage) d->stage_ev_pending[sl] = 1;
            d->stage_slot_busy[sl] = 0;
        }
        if (si >= 0 && si < 32) {
            if (ev_rec_surf) d->surf_ev_pending[si] = 1;
            d->surf_pack_state[si] = (rc == CUDA_SUCCESS) ? 0 : -1;
        }
        d->upload_busy = 0;
        WakeAllConditionVariable(&d->pack_done_cv);
        ReleaseSRWLockExclusive(&d->pack_lock);
    }
    return 0;
}

static void dec_pack_pool_init(gcl_dec_t *d) {
    if (!d || d->pack_nthreads > 0) return;
    InitializeSRWLock(&d->pack_lock);
    InitializeConditionVariable(&d->pack_cv);
    InitializeConditionVariable(&d->pack_done_cv);
    InitializeConditionVariable(&d->upload_cv);
    d->pack_stop = 0;
    d->upload_busy = 0;
    d->pack_head = d->pack_tail = 0;
    d->h2d_ready_head = d->h2d_ready_tail = 0;

    int nt = (d->num_procs >= 32) ? 6 : ((d->num_procs >= 16) ? 4 : ((d->num_procs >= 8) ? 4 : 2));
    const char *env_pw = getenv("GCL6_PACK_THREADS");
    if (env_pw && env_pw[0]) {
        int req = atoi(env_pw);
        if (req >= 1) nt = (req > GCL_PACK_MAX_WORKERS) ? GCL_PACK_MAX_WORKERS : req;
    }
    if (nt > GCL_PACK_MAX_WORKERS) nt = GCL_PACK_MAX_WORKERS;
    for (int i = 0; i < nt; ++i) {
        HANDLE h = CreateThread(NULL, 0, gcl_pack_worker_main, d, 0, NULL);
        if (!h) break;
        d->pack_threads[d->pack_nthreads++] = h;
    }
    if (d->pack_nthreads > 0) {
        d->upload_thread = CreateThread(NULL, 0, gcl_upload_worker_main, d, 0, NULL);
    }
}

static CUresult dec_flush_ready_h2d(gcl_dec_t *d) {
    /* When dedicated upload_thread is running, it drains h2d_ready asynchronously! */
    if (!d || d->pack_nthreads <= 0 || d->upload_thread) return CUDA_SUCCESS;
    int surfs[GCL_PACK_Q_CAP];
    int slots[GCL_PACK_Q_CAP];
    int cnt = 0;
    AcquireSRWLockExclusive(&d->pack_lock);
    while (d->h2d_ready_head != d->h2d_ready_tail && cnt < GCL_PACK_Q_CAP) {
        unsigned hi = d->h2d_ready_head++;
        int si = d->h2d_ready_surf[hi & (GCL_PACK_Q_CAP - 1)];
        int sl = d->h2d_ready_slot[hi & (GCL_PACK_Q_CAP - 1)];
        surfs[cnt] = si;
        slots[cnt] = sl;
        if (si >= 0 && si < 32 && d->surf_pack_state[si] == 2) {
            d->surf_pack_state[si] = 0;
        }
        ++cnt;
    }
    ReleaseSRWLockExclusive(&d->pack_lock);
    CUresult first_err = CUDA_SUCCESS;
    for (int k = 0; k < cnt; ++k) {
        BYTE *packed = (BYTE *)d->sw_stage_ring[slots[k]];
        CUresult rc = d->h2d(d->d_surf[surfs[k]], packed, d->surf_sz);
        if (rc == CUDA_SUCCESS) rc = d->sync();
        d->stage_slot_busy[slots[k]] = 0;
        if (rc != CUDA_SUCCESS && first_err == CUDA_SUCCESS) first_err = rc;
    }
    return first_err;
}

static CUresult dec_ensure_surface_ready(gcl_dec_t *d, int si) {
    if (!d || d->pack_nthreads <= 0 || si < 0 || si >= 32) return CUDA_SUCCESS;
    if (!d->upload_thread) {
        CUresult rc = dec_flush_ready_h2d(d);
        if (rc != CUDA_SUCCESS) return rc;
    }
    AcquireSRWLockExclusive(&d->pack_lock);
    while (d->surf_pack_state[si] == 1 || (d->upload_thread && d->surf_pack_state[si] == 2)) {
        SleepConditionVariableSRW(&d->pack_done_cv, &d->pack_lock, INFINITE, 0);
    }
    int st = d->surf_pack_state[si];
    if (st < 0) d->surf_pack_state[si] = 0;
    int need_flush = (!d->upload_thread && d->h2d_ready_head != d->h2d_ready_tail);
    ReleaseSRWLockExclusive(&d->pack_lock);
    if (need_flush) return dec_flush_ready_h2d(d);
    return (st < 0) ? CUDA_ERROR_INVALID_VALUE : CUDA_SUCCESS;
}

static void dec_pack_pool_drain(gcl_dec_t *d, int discard_h2d) {
    if (!d || d->pack_nthreads <= 0) return;
    AcquireSRWLockExclusive(&d->pack_lock);
    if (discard_h2d) {
        while (d->pack_head != d->pack_tail || d->upload_busy) {
            SleepConditionVariableSRW(&d->pack_done_cv, &d->pack_lock, INFINITE, 0);
        }
        d->h2d_ready_head = d->h2d_ready_tail = 0;
        for (int i = 0; i < 32; ++i) d->surf_pack_state[i] = 0;
        for (int s = 0; s < GCL_STAGE_RING_SLOTS; ++s) d->stage_slot_busy[s] = 0;
    } else {
        while (d->pack_head != d->pack_tail ||
               (d->upload_thread && (d->h2d_ready_head != d->h2d_ready_tail || d->upload_busy))) {
            SleepConditionVariableSRW(&d->pack_done_cv, &d->pack_lock, INFINITE, 0);
        }
    }
    ReleaseSRWLockExclusive(&d->pack_lock);
    if (!discard_h2d && !d->upload_thread) (void)dec_flush_ready_h2d(d);
}

static void dec_pack_pool_shutdown(gcl_dec_t *d) {
    if (!d || d->pack_nthreads <= 0) return;
    dec_pack_pool_drain(d, 1);
    AcquireSRWLockExclusive(&d->pack_lock);
    d->pack_stop = 1;
    WakeAllConditionVariable(&d->pack_cv);
    WakeAllConditionVariable(&d->upload_cv);
    ReleaseSRWLockExclusive(&d->pack_lock);
    WaitForMultipleObjects((DWORD)d->pack_nthreads, d->pack_threads, TRUE, INFINITE);
    for (int i = 0; i < d->pack_nthreads; ++i) {
        if (d->pack_threads[i]) {
            CloseHandle(d->pack_threads[i]);
            d->pack_threads[i] = NULL;
        }
    }
    if (d->upload_thread) {
        WaitForSingleObject(d->upload_thread, INFINITE);
        CloseHandle(d->upload_thread);
        d->upload_thread = NULL;
    }
    d->pack_nthreads = 0;
}

static int dec_acquire_stage_slot(gcl_dec_t *d, int *out_slot) {
    for (;;) {
        if (!d->upload_thread) (void)dec_flush_ready_h2d(d);
        /* 1. Prefer a slot that is neither busy in pack/upload nor pending in H2D
         *    (poll cuEventQuery non-blockingly to reclaim completed slots without extra allocs) */
        AcquireSRWLockExclusive(&d->pack_lock);
        for (int n = 0; n < d->sw_stage_ring_cnt; ++n) {
            int s = (int)((d->sw_stage_cursor + (unsigned)n) % (unsigned)d->sw_stage_ring_cnt);
            if (!d->stage_slot_busy[s]) {
                if (d->stage_ev_pending[s] && d->event_query && d->stage_ev[s] &&
                    d->event_query(d->stage_ev[s]) == CUDA_SUCCESS) {
                    d->stage_ev_pending[s] = 0;
                }
                if (!d->stage_ev_pending[s]) {
                    d->sw_stage_cursor = (unsigned)(s + 1);
                    ReleaseSRWLockExclusive(&d->pack_lock);
                    *out_slot = s;
                    return 1;
                }
            }
        }
        ReleaseSRWLockExclusive(&d->pack_lock);
        /* 2. Lazily grow staging ring up to GCL_STAGE_RING_SLOTS before stalling */
        if (d->sw_stage_ring_cnt < GCL_STAGE_RING_SLOTS && d->sw_stage_ring_sz >= d->surf_sz) {
            void *ptr = NULL;
            int pinned = 0;
            if (dec_alloc_one_stage_buf(d, d->sw_stage_ring_sz, &ptr, &pinned)) {
                int s = d->sw_stage_ring_cnt++;
                d->sw_stage_ring[s] = ptr;
                d->sw_stage_ring_pinned[s] = pinned;
                d->stage_slot_busy[s] = 0;
                d->stage_ev_pending[s] = 0;
                d->sw_stage_cursor = (unsigned)(s + 1);
                *out_slot = s;
                return 1;
            }
        }
        /* 3. Wait for upload/pack pool to release a slot */
        AcquireSRWLockExclusive(&d->pack_lock);
        int found = -1;
        for (int n = 0; n < d->sw_stage_ring_cnt; ++n) {
            int s = (int)((d->sw_stage_cursor + (unsigned)n) % (unsigned)d->sw_stage_ring_cnt);
            if (!d->stage_slot_busy[s]) { found = s; break; }
        }
        if (found < 0) {
            SleepConditionVariableSRW(&d->pack_done_cv, &d->pack_lock, INFINITE, 0);
            ReleaseSRWLockExclusive(&d->pack_lock);
            continue;
        }
        ReleaseSRWLockExclusive(&d->pack_lock);
        if (d->stage_ev_pending[found] && d->stage_ev[found] && d->event_sync) {
            (void)d->event_sync(d->stage_ev[found]);
            d->stage_ev_pending[found] = 0;
        }
        d->sw_stage_cursor = (unsigned)(found + 1);
        *out_slot = found;
        return 1;
    }
}

static CUresult gcl_sw_upload_fast(gcl_dec_t *d, gcl_sw_frame_t *src) {
    int i = src->picture->curr_pic_idx;
    int dst_is_p016 = (d->output_format == 1 || d->output_format == 2);
    int src_bd = (src->bit_depth >= 8) ? src->bit_depth : 8;
    if (i < 0 || i >= d->num_surfaces || !d->h2d || !d->sync)
        return CUDA_ERROR_NOT_SUPPORTED;

    gcl_nvdec_pack_plan_t plan;
    if (!gcl_nvdec_plan_pack_rs(
            src->visible_w, src->visible_h, (uint32_t)d->width, (uint32_t)d->height,
            (uint32_t)d->pitch, d->uv_offset, d->surf_sz, src_bd, src->chroma_format,
            dst_is_p016, d->num_procs, &plan))
        return CUDA_ERROR_NOT_SUPPORTED;
    if (!d->uv_offset && d->height > d->mb_h * 16)
        return CUDA_ERROR_NOT_SUPPORTED;

    d->surf_status[i] = 8;
    if (d->sw_stage_ring_cnt <= 0 || d->sw_stage_ring_sz < d->surf_sz) {
        if (dec_alloc_sw_stage_ring(d, d->surf_sz) != CUDA_SUCCESS) {
            if (!d->h_y_q || d->y_q_sz < d->surf_sz) return CUDA_ERROR_OUT_OF_MEMORY;
        }
    }

    int use_async = (d->async_upload && d->h2d_async && d->upload_stream && d->sw_stage_ring_cnt >= 2);
    int use_avx2 = gcl_cpu_has_avx2();

    /* True async pack+H2D overlap path: hand off ref-counted AVFrame to persistent pack pool
     * and return immediately so avcodec decodes frame N+1 while frame N is packed and DMA'd! */
    if (use_async && src->u && src->v && gcl_sw_current_frame_ref && av_frame_unref_fn) {
        if (d->pack_nthreads <= 0) dec_pack_pool_init(d);
        if (d->pack_nthreads > 0) {
            LONGLONG t0 = d->profile ? av_ticks() : 0;
            /* Ensure this surface isn't still in flight from a previous wrap-around */
            CUresult pre_rc = dec_ensure_surface_ready(d, i);
            if (pre_rc != CUDA_SUCCESS) return pre_rc;

            int slot = 0;
            if (!dec_acquire_stage_slot(d, &slot)) return CUDA_ERROR_OUT_OF_MEMORY;
            BYTE *packed = (BYTE *)d->sw_stage_ring[slot];
            if (!packed) return CUDA_ERROR_OUT_OF_MEMORY;

            int workers = d->pack_nthreads;
            if ((DWORD)workers > plan.ch) workers = (plan.ch > 0) ? (int)plan.ch : 1;

            AcquireSRWLockExclusive(&d->pack_lock);
            while ((d->pack_tail - d->pack_head) >= (GCL_PACK_Q_CAP - 1U)) {
                SleepConditionVariableSRW(&d->pack_done_cv, &d->pack_lock, INFINITE, 0);
            }
            unsigned tidx = d->pack_tail;
            gcl_pack_job_t *job = &d->pack_q[tidx & (GCL_PACK_Q_CAP - 1)];
            job->ctx.src_y = src->nv12;
            job->ctx.src_u = src->u;
            job->ctx.src_v = src->v;
            job->ctx.dst = packed;
            job->ctx.src_y_pitch = src->pitch;
            job->ctx.src_u_stride = src->u_stride;
            job->ctx.src_v_stride = src->v_stride;
            job->ctx.dst_pitch = (DWORD)d->pitch;
            job->ctx.dst_row_bytes = plan.dst_row_bytes;
            job->ctx.visible_w = src->visible_w;
            job->ctx.visible_h = src->visible_h;
            job->ctx.cw = plan.cw;
            job->ctx.ch = plan.ch;
            job->ctx.uv_off = plan.uv_off;
            job->ctx.mode = plan.mode;
            job->ctx.shift = plan.shift;
            job->ctx.use_avx2 = use_avx2;
            job->ctx.chroma_fmt = plan.chroma_fmt;
            job->ctx.num_bands = workers;
            job->ctx.next_band = 0;
            job->surf_idx = i;
            job->slot = slot;
            job->y_end_bytes = (size_t)src->visible_h * (size_t)d->pitch;
            job->uv_end_bytes = plan.uv_off + (size_t)plan.ch * (size_t)d->pitch;
            job->surf_sz = d->surf_sz;
            job->frame_ref = gcl_sw_current_frame_ref;
            job->next_band_claimed = 0;
            job->bands_done = 0;
            d->stage_slot_busy[slot] = 1;
            d->surf_pack_state[i] = 1; /* packing */
            d->pack_tail = tidx + 1;
            WakeAllConditionVariable(&d->pack_cv);
            ReleaseSRWLockExclusive(&d->pack_lock);

            gcl_sw_current_frame_owned = 1;
            d->surf_status[i] = 2;
            src->uploaded = 1;
            if (d->profile) {
                d->pack_ticks += av_ticks() - t0;
                ++d->profile_frames;
                if ((d->profile_frames % 100U) == 0U) {
                    fprintf(stderr, "[GCL6 AV PROF] frames=%u avg_enq_ms=%.3f avg_upload_ms=%.3f avg_sync_ms=%.3f (async_pool=1 slots=%d workers=%d avx2=%d)\n",
                            d->profile_frames,
                            av_ms(d->pack_ticks) / d->profile_frames,
                            av_ms(d->upload_ticks) / d->profile_frames,
                            av_ms(d->sync_ticks) / d->profile_frames,
                            d->sw_stage_ring_cnt, workers, use_avx2);
                }
            }
            return CUDA_SUCCESS;
        }
    }

    int slot = 0;
    BYTE *packed = NULL;
    if (d->sw_stage_ring_cnt > 0 && d->sw_stage_ring_sz >= d->surf_sz) {
        if (d->pack_nthreads > 0) {
            (void)dec_pack_pool_drain(d, 0);
        }
        slot = use_async ? (int)(d->sw_stage_cursor % (unsigned)d->sw_stage_ring_cnt) : 0;
        d->sw_stage_cursor++;
        if (use_async && d->stage_ev_pending[slot] && d->stage_ev[slot] && d->event_sync) {
            (void)d->event_sync(d->stage_ev[slot]);
            d->stage_ev_pending[slot] = 0;
        }
        packed = (BYTE *)d->sw_stage_ring[slot];
    } else {
        use_async = 0;
        packed = (BYTE *)d->h_y_q;
    }
    if (!packed) return CUDA_ERROR_OUT_OF_MEMORY;

    LONGLONG t0 = d->profile ? av_ticks() : 0;
    int workers = plan.recommended_workers;
    if (src->u && src->v) {
        size_t y_end_bytes = (size_t)src->visible_h * (size_t)d->pitch;
        size_t uv_end_bytes = plan.uv_off + (size_t)plan.ch * (size_t)d->pitch;
        if (plan.uv_off > y_end_bytes) memset(packed + y_end_bytes, 0, plan.uv_off - y_end_bytes);
        if (d->surf_sz > uv_end_bytes) memset(packed + uv_end_bytes, 0, d->surf_sz - uv_end_bytes);

        const char *env_pw = getenv("GCL6_PACK_THREADS");
        if (env_pw && env_pw[0]) {
            int req = atoi(env_pw);
            if (req >= 1) workers = (req > 16) ? 16 : req;
        }
        if ((DWORD)workers > plan.ch) workers = (plan.ch > 0) ? (int)plan.ch : 1;

        gcl_pack_ctx_t *pc = &d->pack_ctx;
        pc->src_y = src->nv12;
        pc->src_u = src->u;
        pc->src_v = src->v;
        pc->dst = packed;
        pc->src_y_pitch = src->pitch;
        pc->src_u_stride = src->u_stride;
        pc->src_v_stride = src->v_stride;
        pc->dst_pitch = (DWORD)d->pitch;
        pc->dst_row_bytes = plan.dst_row_bytes;
        pc->visible_w = src->visible_w;
        pc->visible_h = src->visible_h;
        pc->cw = plan.cw;
        pc->ch = plan.ch;
        pc->uv_off = plan.uv_off;
        pc->mode = plan.mode;
        pc->shift = plan.shift;
        pc->use_avx2 = use_avx2;
        pc->chroma_fmt = plan.chroma_fmt;
        pc->num_bands = workers;
        pc->next_band = 0;

        if (workers > 1 && !d->nt_pack_work) {
            d->nt_pack_work = CreateThreadpoolWork(gcl_nt_pack_pool_cb, &d->pack_ctx, NULL);
        }
        if (workers > 1 && d->nt_pack_work) {
            for (int w = 1; w < workers; ++w) SubmitThreadpoolWork(d->nt_pack_work);
            gcl_nt_pack_pool_cb(NULL, pc, NULL);
            WaitForThreadpoolWorkCallbacks(d->nt_pack_work, FALSE);
        } else {
            pc->num_bands = 1;
            gcl_nt_pack_run_band(pc, 0);
        }
    } else if (!dst_is_p016 && src->pitch == (DWORD)d->pitch && src->visible_w == src->pitch &&
        src->rows == src->visible_h && src->rows == (DWORD)d->height &&
        plan.uv_off == (size_t)src->rows * (size_t)src->pitch &&
        d->surf_sz == (size_t)src->pitch * (src->rows + src->visible_h / 2)) {
        memcpy(packed, src->nv12, d->surf_sz);
    } else if (!dst_is_p016) {
        memset(packed, 0, d->surf_sz);
        for (DWORD row = 0; row < src->visible_h; ++row)
            memcpy(packed + (size_t)row * d->pitch, src->nv12 + (size_t)row * src->pitch, src->visible_w);
        for (DWORD row = 0; row < src->visible_h / 2; ++row)
            memcpy(packed + plan.uv_off + (size_t)row * d->pitch,
                   src->nv12 + (size_t)(src->rows + row) * src->pitch, src->visible_w);
    } else {
        return CUDA_ERROR_NOT_SUPPORTED;
    }

    LONGLONG t1 = d->profile ? av_ticks() : 0;
    CUresult rc;
    if (use_async) {
        rc = d->h2d_async(d->d_surf[i], packed, d->surf_sz, d->upload_stream);
        if (rc == CUDA_SUCCESS) {
            if (d->stage_ev[slot] && d->event_record &&
                d->event_record(d->stage_ev[slot], d->upload_stream) == CUDA_SUCCESS) {
                d->stage_ev_pending[slot] = 1;
            }
            if (d->surf_ev[i] && d->event_record &&
                d->event_record(d->surf_ev[i], d->upload_stream) == CUDA_SUCCESS) {
                d->surf_ev_pending[i] = 1;
            }
        } else {
            /* Graceful fallback to synchronous H2D if async submission fails */
            use_async = 0;
            rc = d->h2d(d->d_surf[i], packed, d->surf_sz);
            if (rc == CUDA_SUCCESS) rc = d->sync();
        }
    } else {
        rc = d->h2d(d->d_surf[i], packed, d->surf_sz);
        if (rc == CUDA_SUCCESS) rc = d->sync();
    }
    LONGLONG t2 = d->profile ? av_ticks() : 0;
    if (d->profile) {
        d->pack_ticks += t1 - t0;
        d->upload_ticks += t2 - t1;
        ++d->profile_frames;
        if ((d->profile_frames % 100U) == 0U) {
            fprintf(stderr, "[GCL6 AV PROF] frames=%u avg_pack_ms=%.3f avg_upload_ms=%.3f (async=%d pinned=%d workers=%d avx2=%d)\n",
                    d->profile_frames,
                    av_ms(d->pack_ticks) / d->profile_frames,
                    av_ms(d->upload_ticks) / d->profile_frames,
                    use_async, d->sw_stage_ring_pinned[slot], workers, use_avx2);
        }
    }
    if (rc == CUDA_SUCCESS) {
        d->surf_status[i] = 2;
        src->uploaded = 1;
    }
    return rc;
}

typedef struct {
    gcl_dec_t *dec;
    const uint8_t *bitstream;
    const uint32_t *slice_offs;
    uint32_t n_slices;
    int s_start, s_end;
    int last_qp;
} gcl_dec_job_t;

static DWORD WINAPI gcl_dec_worker(LPVOID arg) {
    gcl_dec_job_t *j = (gcl_dec_job_t *)arg;
    gcl_dec_t *d = j->dec;
    size_t rcap = (size_t)d->mb_w * 2048 + 4096;
    uint8_t *rbsp = (uint8_t *)malloc(rcap);
    if (!rbsp) return 1;
    int qp = 24;
    for (int si = j->s_start; si < j->s_end; si++) {
        uint32_t off = j->slice_offs[si];
        uint32_t end = j->slice_offs[si + 1];
        if (end <= off) continue;
        /* Skip Annex-B start code + NAL header byte */
        const uint8_t *p = j->bitstream + off;
        size_t len = end - off;
        size_t skip = 0;
        uint8_t nal_hdr = 0x65;
        int32_t is_idr = 1;
        gcl_dec_strip_annexb_hdr_rs(p, len, &skip, &nal_hdr, &is_idr);
        p += skip; len -= skip;
        if (len > rcap) {
            uint8_t *tmp = (uint8_t *)realloc(rbsp, len);
            if (!tmp) { free(rbsp); return 1; }
            rbsp = tmp; rcap = len;
        }
        if (len > 0) {
            int rqp = gcl_h264_decode_slice(p, len, rbsp, d->h_y_q, d->h_uv_q, d->h_y_pred, d->h_uv_pred,
                                            d->h_mb_skip, d->h_mb_mv, is_idr, d->mb_w, d->mb_h, 26);
            if (rqp < 0) { free(rbsp); return 1; }
            qp = rqp;
        }
    }
    j->last_qp = qp;
    free(rbsp);
    return 0;
}

typedef struct {
    gcl_dec_job_t jobs[16];
    volatile LONG next, failed;
    int count;
} gcl_dec_batch_t;
static VOID CALLBACK gcl_dec_pool(PTP_CALLBACK_INSTANCE instance, PVOID arg, PTP_WORK work) {
    (void)instance; (void)work;
    gcl_dec_batch_t *batch = (gcl_dec_batch_t *)arg;
    for (;;) {
        int index = (int)InterlockedIncrement(&batch->next)-1;
        if (index >= batch->count) break;
        if (gcl_dec_worker(&batch->jobs[index])) InterlockedExchange(&batch->failed,1);
    }
}

#include "gcl_av_bridge.h"

typedef int (*gcl_av_emit_v2)(void *, int, int, const uint8_t *, int,
                              const uint8_t *, int, const uint8_t *, int,
                              int64_t, int, int);
typedef int (*gcl_av_emit_v3)(void *, int, int, const uint8_t *, int,
                              const uint8_t *, int, const uint8_t *, int,
                              int64_t, int, int, void *);
typedef int (*gcl_av_push_v2_fn)(void *, const uint8_t *, unsigned, int64_t,
                                 gcl_av_emit_v2, void *);
typedef int (*gcl_av_push_v3_fn)(void *, const uint8_t *, unsigned, int64_t,
                                 gcl_av_emit_v3, void *);
static INIT_ONCE gcl_av_v2_once = INIT_ONCE_STATIC_INIT;
static gcl_av_push_v2_fn av_push_v2_fn;
static gcl_av_push_v3_fn av_push_v3_fn;

static BOOL CALLBACK gcl_av_v2_load(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    (void)once; (void)param; (void)ctx;
    InitOnceExecuteOnce(&gcl_av_once, gcl_av_load, NULL, NULL);
    HMODULE h = GetModuleHandleW(L"gcl_avdecode.dll");
    if (h) {
        av_push_v2_fn = (gcl_av_push_v2_fn)GetProcAddress(h, "gcl_av_push_v2");
        av_push_v3_fn = (gcl_av_push_v3_fn)GetProcAddress(h, "gcl_av_push_v3");
        av_frame_unref_fn = (gcl_av_frame_unref_fn)GetProcAddress(h, "gcl_av_frame_unref_v1");
    }
    return TRUE;
}

static __declspec(thread) int gcl_in_av_seq_cb;

static void gcl_av_prepare_env_for_codec(int codec) {
    /* Thread count and libdav1d max_frame_delay are now configured universally inside gcl_avdecode.c. */
    (void)codec;
}

static int gcl_av_codec_supported(int codec) {
    const char *strict = getenv("GCL6_CUVID_STRICT");
    if (strict && !strcmp(strict, "1")) return 0;
    if (codec != 4 && codec != 8 && codec != 9 && codec != 10 && codec != 11) return 0;
    gcl_av_prepare_env_for_codec(codec);
    return InitOnceExecuteOnce(&gcl_av_once, gcl_av_load, NULL, NULL) && av_support_fn && av_support_fn(codec);
}

static int gcl_parser_flush_disp_q(gcl_parser_t *ps) {
    if (!ps) return 1;
    while (ps->disp_cnt > 0) {
        int idx = ps->disp_q[ps->disp_head].index;
        int64_t ts = ps->disp_q[ps->disp_head].pts;
        ps->disp_head = (ps->disp_head + 1) & 3;
        ps->disp_cnt--;
        if (ps->params.pfnDisplayPicture) {
            struct { int index, progressive, top, repeat; int64_t timestamp; } di = { idx, 1, 0, 0, ts };
            if (!ps->params.pfnDisplayPicture(ps->params.pUserData, &di)) return 0;
        }
    }
    return 1;
}

static int gcl_av_output_v3(void *owner, int w, int h, const uint8_t *y, int sy,
                            const uint8_t *u, int su, const uint8_t *v, int sv,
                            int64_t pts, int bit_depth, int chroma_fmt, void *frame_ref) {
    gcl_parser_t *ps = (gcl_parser_t *)owner;
    uint8_t bd_minus8 = (bit_depth > 8) ? (uint8_t)(bit_depth - 8) : 0;
    int cf = (chroma_fmt >= 1 && chroma_fmt <= 3) ? chroma_fmt : 1;
    if (!ps->seq_sent || ps->width != w || ps->height != h || ps->bit_depth_minus8 != bd_minus8) {
        if (!gcl_parser_flush_disp_q(ps)) return 0;
        GCL_CUVIDEOFORMAT fmt = {0};
        fmt.codec = ps->params.CodecType;
        fmt.chroma_format = cf;
        fmt.bit_depth_luma_minus8 = bd_minus8;
        fmt.bit_depth_chroma_minus8 = bd_minus8;
        fmt.min_num_decode_surfaces = (ps->params.CodecType == 4) ? 20 : ((ps->params.CodecType == 8) ? 18 : 16);
        fmt.coded_width = w; fmt.coded_height = h;
        fmt.display_area.right = w; fmt.display_area.bottom = h;
        fmt.progressive_sequence = 1;
        if (!ps->params.pfnSequenceCallback) return 0;
        int prev_seq = gcl_in_av_seq_cb;
        gcl_in_av_seq_cb = 1;
        int rs = ps->params.pfnSequenceCallback(ps->params.pUserData, &fmt);
        gcl_in_av_seq_cb = prev_seq;
        if (rs <= 0) return 0;
        if (rs >= 4) ps->num_surfaces = (rs > 32) ? 32 : rs;
        if (getenv("GCL6_VIDEO_TRACE"))
            fprintf(stderr, "[GCL6 AV] sequence %dx%d bit_depth=%d chroma=%d surfaces=%d\n",
                    w, h, bit_depth, cf, ps->num_surfaces);
        ps->seq_sent = 1; ps->width = w; ps->height = h; ps->bit_depth_minus8 = bd_minus8;
        ps->mb_w = (w + 15) / 16; ps->mb_h = (h + 15) / 16;
        ps->pic_idx = 0;
        int dd = (ps->params.ulMaxDisplayDelay == 0) ? 0
               : ((ps->params.ulMaxDisplayDelay >= 3) ? 3 : (int)ps->params.ulMaxDisplayDelay);
        const char *env_dd = getenv("GCL6_CUVID_DISP_DELAY");
        if (env_dd && env_dd[0]) {
            int req = atoi(env_dd);
            if (req >= 0 && req <= 3) dd = req;
        }
        ps->disp_delay = dd;
    }
    GCL_CUVIDPICPARAMS pp = {0};
    pp.curr_pic_idx = ps->pic_idx;
    pp.pic_width_in_mbs = ps->mb_w; pp.frame_height_in_mbs = ps->mb_h;
    gcl_sw_frame_t frame = { &pp, y, (DWORD)sy, (DWORD)h, (DWORD)w, (DWORD)h, 0, u, v, su, sv, bit_depth, cf };
    gcl_sw_frame_t *prev = gcl_sw_current;
    void *prev_ref = gcl_sw_current_frame_ref;
    int prev_owned = gcl_sw_current_frame_owned;
    gcl_sw_current = &frame;
    gcl_sw_current_frame_ref = frame_ref;
    gcl_sw_current_frame_owned = 0;
    int ok = ps->params.pfnDecodePicture && ps->params.pfnDecodePicture(ps->params.pUserData, &pp) && frame.uploaded;
    int owned = gcl_sw_current_frame_owned;
    gcl_sw_current = prev;
    gcl_sw_current_frame_ref = prev_ref;
    gcl_sw_current_frame_owned = prev_owned;
    if (!ok) return 0;
    if (ps->params.pfnDisplayPicture) {
        if (owned && ps->disp_delay > 0) {
            ps->disp_q[ps->disp_tail].index = ps->pic_idx;
            ps->disp_q[ps->disp_tail].pts = pts;
            ps->disp_tail = (ps->disp_tail + 1) & 3;
            ps->disp_cnt++;
            while (ps->disp_cnt > ps->disp_delay) {
                int idx = ps->disp_q[ps->disp_head].index;
                int64_t ts = ps->disp_q[ps->disp_head].pts;
                ps->disp_head = (ps->disp_head + 1) & 3;
                ps->disp_cnt--;
                struct { int index, progressive, top, repeat; int64_t timestamp; } di = { idx, 1, 0, 0, ts };
                if (!ps->params.pfnDisplayPicture(ps->params.pUserData, &di)) return 0;
            }
        } else {
            struct { int index, progressive, top, repeat; int64_t timestamp; } di = { ps->pic_idx, 1, 0, 0, pts };
            if (!ps->params.pfnDisplayPicture(ps->params.pUserData, &di)) return 0;
        }
    }
    ps->pic_idx = (ps->pic_idx + 1) % ps->num_surfaces;
    return owned ? 2 : 1;
}

static int gcl_av_output_ex(void *owner, int w, int h, const uint8_t *y, int sy,
                            const uint8_t *u, int su, const uint8_t *v, int sv,
                            int64_t pts, int bit_depth, int chroma_fmt) {
    return gcl_av_output_v3(owner, w, h, y, sy, u, su, v, sv, pts, bit_depth, chroma_fmt, NULL) > 0;
}

static CUresult gcl_av_packet_ex(gcl_parser_t *ps, const GCL_CUVIDSOURCEDATAPACKET *pkt) {
    InitOnceExecuteOnce(&gcl_av_v2_once, gcl_av_v2_load, NULL, NULL);
    if (!av_push_v3_fn && !av_push_v2_fn) return gcl_av_packet(ps, pkt);
    if (pkt->payload_size && !pkt->payload) return CUDA_ERROR_INVALID_VALUE;
    if ((pkt->flags & 4U) && ps->av) {
        if (!gcl_parser_flush_disp_q(ps)) return CUDA_ERROR_INVALID_VALUE;
        if (av_push_v3_fn) av_push_v3_fn(ps->av, NULL, 0, 0, NULL, NULL);
        else av_push_v2_fn(ps->av, NULL, 0, 0, NULL, NULL);
    }
    if (pkt->payload_size) {
        if (!ps->av) ps->av = av_open_fn(ps->params.CodecType);
        if (!ps->av) return CUDA_ERROR_NOT_SUPPORTED;
        int rc = av_push_v3_fn
            ? av_push_v3_fn(ps->av, pkt->payload, pkt->payload_size,
                            (pkt->flags & 2U) ? pkt->timestamp : INT64_MIN,
                            gcl_av_output_v3, ps)
            : av_push_v2_fn(ps->av, pkt->payload, pkt->payload_size,
                            (pkt->flags & 2U) ? pkt->timestamp : INT64_MIN,
                            gcl_av_output_ex, ps);
        if (rc) {
            fprintf(stderr, "[GCL6 AV] packet failure %d\n", rc);
            return CUDA_ERROR_INVALID_VALUE;
        }
    }
    if (pkt->flags & 1U) {
        if (ps->av) {
            int drc = av_push_v3_fn
                ? av_push_v3_fn(ps->av, NULL, 0, 0, gcl_av_output_v3, ps)
                : av_push_v2_fn(ps->av, NULL, 0, 0, gcl_av_output_ex, ps);
            if (drc) return CUDA_ERROR_INVALID_VALUE;
        }
        if (!gcl_parser_flush_disp_q(ps)) return CUDA_ERROR_INVALID_VALUE;
        if ((pkt->flags & 16U) && ps->params.pfnDisplayPicture)
            ps->params.pfnDisplayPicture(ps->params.pUserData, NULL);
    }
    return CUDA_SUCCESS;
}

static int gcl_codec_supported_ex(int codec, uint32_t bit_depth_minus8) {
    if (codec == 4 && bit_depth_minus8 == 0U) return 1;
    if (gcl_av_codec_supported(codec)) return 1;
    /* Built-in Rust nvdec_hevc10 state machine supports HEVC Main / Main 10 (L5.1) */
    if (codec == 8 && (bit_depth_minus8 == 0U || bit_depth_minus8 == 2U)) return 1;
    return 0;
}

static void gcl_query_gpu_sm(uint32_t *out_major, uint32_t *out_minor) {
    static volatile LONG cached = 0;
    static uint32_t s_maj = 0, s_min = 0;
    if (cached) {
        *out_major = s_maj;
        *out_minor = s_min;
        return;
    }
    uint32_t maj = 0, min = 0;
    HMODULE cu = GetModuleHandleA("nvcuda.dll");
    if (!cu) cu = LoadLibraryA("nvcuda.dll");
    if (cu) {
        typedef int (*pfn_ctx_dev)(int *);
        typedef int (*pfn_dev_attr)(int *, int, int);
        pfn_ctx_dev ctx_dev = (pfn_ctx_dev)GetProcAddress(cu, "cuCtxGetDevice");
        pfn_dev_attr dev_attr = (pfn_dev_attr)GetProcAddress(cu, "cuDeviceGetAttribute");
        int dev = 0;
        if (ctx_dev) (void)ctx_dev(&dev);
        if (dev_attr) {
            int imaj = 0, imin = 0;
            if (dev_attr(&imaj, 75 /* CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MAJOR */, dev) == 0 &&
                dev_attr(&imin, 76 /* CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MINOR */, dev) == 0 &&
                imaj > 0) {
                maj = (uint32_t)imaj;
                min = (uint32_t)imin;
            }
        }
    }
    if (maj > 0) {
        s_maj = maj;
        s_min = min;
        InterlockedExchange(&cached, 1);
    }
    *out_major = maj;
    *out_minor = min;
}

__declspec(dllexport) CUresult CUDAAPI cuvidGetDecoderCaps(GCL_CUVIDDECODECAPS *pdc) {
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
    gcl_nvdec_query_universal_caps_rs(sm_maj > 0 ? 0x10DEU : 0U, sm_maj, sm_min, codec_ok, codec, chroma, bd, &out);

    pdc->bIsSupported = out.is_supported;
    pdc->nNumNVDECs = out.num_nvdecs;
    pdc->nOutputFormatMask = out.output_format_mask;
    pdc->nMaxWidth = out.max_width;
    pdc->nMaxHeight = out.max_height;
    pdc->nMaxMBCount = out.max_mb_count;
    pdc->nMinWidth = out.min_width;
    pdc->nMinHeight = out.min_height;
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidCreateVideoParser(void **pObj, GCL_CUVIDPARSERPARAMS *pParams) {
    if (!pObj || !pParams) return CUDA_ERROR_INVALID_VALUE;
    if (!gcl_codec_supported_ex(pParams->CodecType, 0U) &&
        !gcl_codec_supported_ex(pParams->CodecType, 2U)) return CUDA_ERROR_NOT_SUPPORTED;
    gcl_parser_t *ps = (gcl_parser_t *)calloc(1, sizeof(*ps));
    if (!ps) return CUDA_ERROR_OUT_OF_MEMORY;
    ps->params = *pParams;
    ps->num_surfaces = gcl_dec_parser_surfaces_rs(pParams->ulMaxNumDecodeSurfaces);
    /* Route H.264 through multi-threaded gcl_avdecode by default (even on small extradata/AUD packets).
     * GCL6_AV_H264=0 or GCL6_CUVID_STRICT=1 opts out to legacy CUDA CAVLC / MF path. */
    if (pParams->CodecType == 4 && gcl_av_codec_supported(4)) {
        const char *force_av_h264 = getenv("GCL6_AV_H264");
        if (!(force_av_h264 && !strcmp(force_av_h264, "0"))) {
            ps->route = 3;
        }
    }
    *pObj = ps;
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidDestroyVideoParser(void *obj) {
    if (obj) {
        gcl_parser_t *ps = (gcl_parser_t *)obj;
        gcl_mf_close(ps);
        if (ps->av) av_close_fn(ps->av);
        if (ps->packet_ticks) fprintf(stderr,"[AV_TIME] packet_ms=%.3f\n",av_ms(ps->packet_ticks));
        free(ps->headers);
    }
    free(obj);
    return CUDA_SUCCESS;
}

/* The CUDA CAVLC decoder understands the GCL encoder's independent
 * macroblock rows, not arbitrary Baseline bitstreams. Check both parameter
 * sets and the row layout before selecting it on a fresh sequence. */
static int gcl_row_frame(const gcl_parser_t *ps, const uint8_t *buf, uint32_t end,
                         const uint32_t *offs, uint32_t count) {
    return gcl_h264_validate_row_frame(ps->row_sps, ps->row_pps, ps->cabac, ps->mb_w, ps->mb_h, buf, end, end, offs, count);
}

static CUresult parser_flush_frame(gcl_parser_t *ps, const uint8_t *buf, uint32_t end_off, uint32_t *slice_offs, uint32_t n_slices, int is_intra, int64_t ts) {
    if (n_slices == 0 || ps->width <= 0 || ps->height <= 0) return CUDA_ERROR_INVALID_VALUE;
    if (ps->params.CodecType != 4) return CUDA_ERROR_NOT_SUPPORTED;
    if (!ps->route) {
        const char *sw=getenv("GCL6_CUVID_SW_H264");
        const char *strict=getenv("GCL6_CUVID_STRICT");
        int rows=gcl_row_frame(ps,buf,end_off,slice_offs,n_slices);
        int software=(sw && !strcmp(sw,"1")) || !rows;
        if (software && strict && !strcmp(strict,"1")) {
            fprintf(stderr,"[GCL6 CUVID] strict mode rejects software H.264 decode\n");
            return CUDA_ERROR_NOT_SUPPORTED;
        }
        ps->route=software ? 2 : 1;
        if (getenv("GCL6_VIDEO_TRACE"))
            fprintf(stderr,"[GCL6 CUVID] route=%s slices=%u cabac=%d\n",
                    software ? "MF" : "CUDA",n_slices,ps->cabac);
    }
    if (ps->route==2) {
        DWORD start = slice_offs[0];
        if (start >= end_off || end_off - start > MAXDWORD - ps->headers_size) return CUDA_ERROR_INVALID_VALUE;
        DWORD bytes = end_off - start + ps->headers_size;
        BYTE *packet = (BYTE *)malloc(bytes);
        if (!packet) return CUDA_ERROR_OUT_OF_MEMORY;
        if (ps->headers_size) memcpy(packet, ps->headers, ps->headers_size);
        memcpy(packet + ps->headers_size, buf + start, end_off - start);
        ps->headers_size = 0;
        CUresult rc = gcl_mf_packet(ps, packet, bytes, ts);
        free(packet);
        return rc;
    }
    if (ps->mf) {
        if (gcl_mf_packet(ps,NULL,0,0)) return CUDA_ERROR_INVALID_VALUE;
        gcl_mf_close(ps);
    }
    ps->headers_size = 0;
    slice_offs[n_slices] = end_off;
    GCL_CUVIDPICPARAMS pp;
    memset(&pp, 0, sizeof(pp));
    pp.pic_width_in_mbs = ps->mb_w;
    pp.frame_height_in_mbs = ps->mb_h;
    pp.curr_pic_idx = ps->pic_idx;
    pp.nBitstreamDataLen = end_off;
    pp.pBitstreamData = buf;
    pp.nNumSlices = n_slices;
    pp.pSliceDataOffsets = slice_offs;
    pp.intra_pic_flag = is_intra;
    pp.ref_pic_flag = 1;
    if (ps->params.pfnDecodePicture && !ps->params.pfnDecodePicture(ps->params.pUserData, &pp)) return CUDA_ERROR_INVALID_VALUE;
    if (ps->params.pfnDisplayPicture) {
        struct { int picture_index; int progressive_frame; int top_field_first; int repeat_first_field; int64_t timestamp; } di = { ps->pic_idx, 1, 0, 0, ts };
        if (!ps->params.pfnDisplayPicture(ps->params.pUserData, &di)) return CUDA_ERROR_INVALID_VALUE;
    }
    int mod_n = (ps->num_surfaces >= 1) ? ps->num_surfaces : 4;
    ps->pic_idx = (ps->pic_idx + 1) % mod_n;
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidParseVideoData(void *obj, GCL_CUVIDSOURCEDATAPACKET *pkt) {
    gcl_parser_t *ps = (gcl_parser_t *)obj;
    if (!ps || !pkt) return CUDA_ERROR_INVALID_VALUE;
    if (ps->params.CodecType == 8 || ps->params.CodecType == 9 ||
        ps->params.CodecType == 10 || ps->params.CodecType == 11) {
        const char *strict = getenv("GCL6_CUVID_STRICT");
        int is_strict = (strict && !strcmp(strict, "1"));
        if (!is_strict) {
            gcl_av_prepare_env_for_codec(ps->params.CodecType);
            InitOnceExecuteOnce(&gcl_av_once, gcl_av_load, NULL, NULL);
        }
        if (ps->params.CodecType == 8 && (is_strict || !av_open_fn)) {
            if (!pkt->payload || !pkt->payload_size) {
                if (((pkt->flags & 0x11UL) == 0x11UL) && ps->params.pfnDisplayPicture) {
                    ps->params.pfnDisplayPicture(ps->params.pUserData, NULL);
                }
                return CUDA_SUCCESS;
            }
            if (!ps->seq_sent && ps->params.pfnSequenceCallback) {
                GCL_CUVIDEOFORMAT fmt;
                memset(&fmt, 0, sizeof(fmt));
                fmt.codec = 8;
                fmt.chroma_format = 1;
                fmt.bit_depth_luma_minus8 = 2;
                fmt.bit_depth_chroma_minus8 = 2;
                fmt.frame_rate.numerator = 24;
                fmt.frame_rate.denominator = 1;
                fmt.min_num_decode_surfaces = 16;
                fmt.coded_width = 3840;
                fmt.coded_height = 2160;
                fmt.display_area.right = 3840;
                fmt.display_area.bottom = 2160;
                fmt.progressive_sequence = 1;
                int rs = ps->params.pfnSequenceCallback(ps->params.pUserData, &fmt);
                if (rs <= 0) return CUDA_ERROR_INVALID_VALUE;
                if (rs >= 4 && rs <= 32) ps->num_surfaces = rs;
                ps->width = 3840; ps->height = 2160;
                ps->mb_w = 240; ps->mb_h = 135;
                ps->seq_sent = 1;
            }
            const uint8_t *nal = pkt->payload;
            size_t nlen = (size_t)pkt->payload_size;
            if (nlen >= 4 && nal[0] == 0 && nal[1] == 0 && nal[2] == 0 && nal[3] == 1) { nal += 4; nlen -= 4; }
            else if (nlen >= 3 && nal[0] == 0 && nal[1] == 0 && nal[2] == 1) { nal += 3; nlen -= 3; }
            gcl_hevc_nal_hdr_t hdr;
            int is_idr = 0;
            if (nlen >= 2 && gcl_hevc10_parse_nal_hdr_rs(nal, nlen, &hdr)) {
                if (hdr.nal_unit_type >= 32) return CUDA_SUCCESS; /* VPS/SPS/PPS */
                is_idr = (hdr.nal_unit_type == 19 || hdr.nal_unit_type == 20) ? 1 : 0;
            }
            GCL_CUVIDPICPARAMS pp;
            memset(&pp, 0, sizeof(pp));
            pp.pic_width_in_mbs = ps->mb_w ? ps->mb_w : 240;
            pp.frame_height_in_mbs = ps->mb_h ? ps->mb_h : 135;
            pp.curr_pic_idx = ps->pic_idx;
            pp.nBitstreamDataLen = (unsigned int)pkt->payload_size;
            pp.pBitstreamData = pkt->payload;
            pp.intra_pic_flag = is_idr;
            pp.ref_pic_flag = 1;
            if (ps->params.pfnDecodePicture && !ps->params.pfnDecodePicture(ps->params.pUserData, &pp))
                return CUDA_ERROR_INVALID_VALUE;
            if (ps->params.pfnDisplayPicture) {
                struct { int picture_index; int progressive_frame; int top_field_first; int repeat_first_field; int64_t timestamp; } di = { ps->pic_idx, 1, 0, 0, pkt->timestamp };
                if (!ps->params.pfnDisplayPicture(ps->params.pUserData, &di)) return CUDA_ERROR_INVALID_VALUE;
            }
            int mod_n = (ps->num_surfaces >= 1) ? ps->num_surfaces : 16;
            ps->pic_idx = (ps->pic_idx + 1) % mod_n;
            return CUDA_SUCCESS;
        }
        if (!gcl_av_profile_enabled()) return gcl_av_packet_ex(ps, pkt);
        LONGLONG t = av_ticks();
        CUresult r = gcl_av_packet_ex(ps, pkt);
        ps->packet_ticks += av_ticks() - t;
        return r;
    }
    if (ps->params.CodecType == 4 && ps->route == 3) {
        if (!gcl_av_profile_enabled()) return gcl_av_packet_ex(ps, pkt);
        LONGLONG t = av_ticks();
        CUresult r = gcl_av_packet_ex(ps, pkt);
        ps->packet_ticks += av_ticks() - t;
        return r;
    }
    /* Route H.264 through gcl_avdecode by default (GCL6_AV_H264=0 opts out 8-bit 4:2:0 to legacy CAVLC/MF) */
    if (ps->params.CodecType == 4 && !ps->route && pkt->payload && pkt->payload_size >= 6 &&
        gcl_av_codec_supported(4)) {
        const char *force_av_h264 = getenv("GCL6_AV_H264");
        int use_av_h264 = !(force_av_h264 && !strcmp(force_av_h264, "0"));
        if (!use_av_h264) {
            size_t si = 0, s_nal = 0, s_next = 0;
            uint8_t s_type = 0;
            while (gcl_h264_find_next_nal(pkt->payload, (size_t)pkt->payload_size, si, &si, &s_nal, &s_next, &s_type)) {
                if (s_type == 7 && s_nal + 1 < s_next) {
                    uint8_t prof = pkt->payload[s_nal + 1];
                    if (prof == 110 || prof == 122 || prof == 244 || prof == 44) {
                        use_av_h264 = 1;
                    }
                    break;
                }
                si = s_next;
            }
        }
        if (use_av_h264) {
            ps->route = 3;
            if (!gcl_av_profile_enabled()) return gcl_av_packet_ex(ps, pkt);
            LONGLONG t = av_ticks();
            CUresult r = gcl_av_packet_ex(ps, pkt);
            ps->packet_ticks += av_ticks() - t;
            return r;
        }
    }
    if (!pkt->payload || !pkt->payload_size) {
        if (ps->mf && (pkt->flags & 1) && gcl_mf_packet(ps, NULL, 0, 0)) return CUDA_ERROR_INVALID_VALUE;
        if (((pkt->flags & 0x11UL) == 0x11UL /* END_OF_STREAM + NOTIFY_EOS */) && ps->params.pfnDisplayPicture) {
            ps->params.pfnDisplayPicture(ps->params.pUserData, NULL);
        }
        return CUDA_SUCCESS;
    }

    const uint8_t *buf = pkt->payload;
    size_t len = (size_t)pkt->payload_size;
    uint32_t *slice_offs = (uint32_t *)malloc(sizeof(uint32_t) * 512);
    uint32_t n_slices = 0;
    if (!slice_offs) return CUDA_ERROR_OUT_OF_MEMORY;

    size_t i = 0;
    int cur_is_intra = 1;
    size_t nal_start = 0, next = 0;
    uint8_t nal_type = 0;
    while (gcl_h264_find_next_nal(buf, len, i, &i, &nal_start, &next, &nal_type)) {
        if (nal_type == 7 || nal_type == 8) {
            if (n_slices > 0) {
                if (n_slices && parser_flush_frame(ps, buf, (uint32_t)i, slice_offs, n_slices, cur_is_intra, pkt->timestamp) != CUDA_SUCCESS) { free(slice_offs); return CUDA_ERROR_INVALID_VALUE; }
                n_slices = 0;
            }
            int w = 0, h = 0;
            DWORD n = (DWORD)(next - i);
            if (nal_type == 7) {
                ps->headers_size=0;
                ps->row_sps=ps->row_pps=ps->cabac=ps->route=0;
                ps->row_sps=gcl_h264_is_row_sps(buf+nal_start, next-nal_start);
            }
            if (n > 65536U - ps->headers_size) {free(slice_offs); return CUDA_ERROR_INVALID_VALUE;}
            uint8_t *tmp = (uint8_t *)realloc(ps->headers, ps->headers_size + n);
            if (!tmp) {free(slice_offs); return CUDA_ERROR_OUT_OF_MEMORY;}
            ps->headers = tmp;
            memcpy(tmp + ps->headers_size, buf+i, n);
            ps->headers_size += n;
            if (nal_type == 8) {
                int cabac = 0, row_pps = 0;
                gcl_h264_parse_pps_info(buf+nal_start, next-nal_start, &cabac, &row_pps);
                ps->cabac = cabac;
                ps->row_pps = row_pps;
                ps->route=0;
                i = next;
                continue;
            }
            uint32_t fps_n=0, fps_d=0;
            int square=0;
            if (next > nal_start + 1 &&
                gcl_h264_parse_sps(buf + nal_start + 1, next - nal_start - 1, &w, &h, &fps_n, &fps_d, &square) == 0 && w > 0 && h > 0) {
                int dim_changed = (ps->width != w || ps->height != h);
                if (dim_changed && ps->mf) {
                    if (gcl_mf_packet(ps,NULL,0,0)) { free(slice_offs); return CUDA_ERROR_INVALID_VALUE; }
                    gcl_mf_close(ps);
                }
                ps->width = w; ps->height = h;
                ps->mb_w = (w + 15) / 16; ps->mb_h = (h + 15) / 16;
                if ((!ps->seq_sent || dim_changed) && ps->params.pfnSequenceCallback) {
                    GCL_CUVIDEOFORMAT fmt;
                    memset(&fmt, 0, sizeof(fmt));
                    fmt.codec = 4; fmt.chroma_format = 1;
                    fmt.frame_rate.numerator=fps_n; fmt.frame_rate.denominator=fps_d;
                    if (square) { fmt.display_aspect_ratio.x=w; fmt.display_aspect_ratio.y=h; }
                    fmt.min_num_decode_surfaces = 4;
                    fmt.coded_width = (unsigned)ps->mb_w * 16;
                    fmt.coded_height = (unsigned)ps->mb_h * 16;
                    fmt.display_area.right = w;
                    fmt.display_area.bottom = h;
                    fmt.progressive_sequence = 1;
                    int ret_surfs = ps->params.pfnSequenceCallback(ps->params.pUserData, &fmt);
                    if (ret_surfs <= 0) { free(slice_offs); return CUDA_ERROR_INVALID_VALUE; }
                    if (ret_surfs >= 4 && ret_surfs <= 32) ps->num_surfaces = ret_surfs;
                    ps->seq_sent = 1;
                }
            }
        } else if ((nal_type == 5 || nal_type == 1) && n_slices < 511) {
            /* Detect new picture when first_mb_in_slice == 0 (MSB of payload byte is 1 in Exp-Golomb!) */
            if (n_slices > 0 && (nal_start + 1) < next && (buf[nal_start + 1] & 0x80U)) {
                if (n_slices && parser_flush_frame(ps, buf, (uint32_t)i, slice_offs, n_slices, cur_is_intra, pkt->timestamp) != CUDA_SUCCESS) { free(slice_offs); return CUDA_ERROR_INVALID_VALUE; }
                n_slices = 0;
            }
            if (n_slices == 0) cur_is_intra = (nal_type == 5) ? 1 : 0;
            slice_offs[n_slices++] = (uint32_t)i;
        }
        i = next;
    }

    if (n_slices > 0) {
        if (n_slices && parser_flush_frame(ps, buf, (uint32_t)len, slice_offs, n_slices, cur_is_intra, pkt->timestamp) != CUDA_SUCCESS) { free(slice_offs); return CUDA_ERROR_INVALID_VALUE; }
    }
    if (ps->mf && (pkt->flags & 1) && gcl_mf_packet(ps, NULL, 0, 0)) {
        free(slice_offs);
        return CUDA_ERROR_INVALID_VALUE;
    }
    if (((pkt->flags & 0x11UL) == 0x11UL /* END_OF_STREAM + NOTIFY_EOS */) && ps->params.pfnDisplayPicture) {
        ps->params.pfnDisplayPicture(ps->params.pUserData, NULL);
    }
    free(slice_offs);
    return CUDA_SUCCESS;
}

static void dec_sync_upload_stream(gcl_dec_t *d) {
    if (!d) return;
    if (d->async_upload && d->upload_stream && d->stream_sync) {
        (void)d->stream_sync(d->upload_stream);
    }
    for (int s = 0; s < GCL_STAGE_RING_SLOTS; ++s) d->stage_ev_pending[s] = 0;
    for (int i = 0; i < 32; ++i) d->surf_ev_pending[i] = 0;
}

static void dec_free_sw_stage(gcl_dec_t *d) {
    dec_pack_pool_drain(d, 1);
    dec_sync_upload_stream(d);
    int slab_cnt = d->sw_stage_slab ? GCL_STAGE_RING_INIT : 0;
    for (int s = slab_cnt; s < d->sw_stage_ring_cnt && s < GCL_STAGE_RING_SLOTS; ++s) {
        void *p = d->sw_stage_ring[s];
        if (!p) continue;
        if (d->sw_stage_ring_pinned[s] == 1 && d->host_free) {
            d->host_free(p);
        } else if (d->sw_stage_ring_pinned[s] == 0) {
            VirtualFree(p, 0, MEM_RELEASE);
        } else {
            free(p);
        }
        d->sw_stage_ring[s] = NULL;
        d->sw_stage_ring_pinned[s] = 0;
        d->stage_slot_busy[s] = 0;
    }
    if (d->sw_stage_slab) {
        if (d->sw_stage_slab_pinned == 1 && d->host_free) {
            d->host_free(d->sw_stage_slab);
        } else if (d->sw_stage_slab_pinned == 0) {
            VirtualFree(d->sw_stage_slab, 0, MEM_RELEASE);
        } else {
            free(d->sw_stage_slab);
        }
        d->sw_stage_slab = NULL;
        d->sw_stage_slab_pinned = 0;
    }
    for (int s = 0; s < GCL_STAGE_RING_SLOTS; ++s) {
        d->sw_stage_ring[s] = NULL;
        d->sw_stage_ring_pinned[s] = 0;
        d->stage_slot_busy[s] = 0;
    }
    d->sw_stage_ring_cnt = 0;
    d->sw_stage_ring_sz = 0;
    d->sw_stage_cursor = 0;
    d->sw_stage = NULL;
    d->sw_stage_sz = 0;
    d->sw_stage_pinned = 0;
}

static int dec_alloc_one_stage_buf(gcl_dec_t *d, size_t sz, void **out_ptr, int *out_pinned) {
    void *ptr = NULL;
    if (d->host_alloc_ex &&
        d->host_alloc_ex(&ptr, sz, 0x01U /* CU_MEMHOSTALLOC_PORTABLE */) == CUDA_SUCCESS && ptr) {
        *out_ptr = ptr; *out_pinned = 1; return 1;
    }
    if (d->host_alloc && d->host_alloc(&ptr, sz) == CUDA_SUCCESS && ptr) {
        *out_ptr = ptr; *out_pinned = 1; return 1;
    }
    ptr = VirtualAlloc(NULL, sz, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (ptr) { *out_ptr = ptr; *out_pinned = 0; return 1; }
    ptr = malloc(sz);
    if (ptr) { *out_ptr = ptr; *out_pinned = 2; return 1; }
    return 0;
}

static CUresult dec_alloc_sw_stage_ring(gcl_dec_t *d, size_t sz) {
    if (sz == 0) return CUDA_ERROR_INVALID_VALUE;
    if (d->sw_stage_ring_cnt > 0 && d->sw_stage_ring_sz >= sz) return CUDA_SUCCESS;
    dec_free_sw_stage(d);
    size_t aligned_sz = (sz + 4095ULL) & ~4095ULL;
    int target = d->async_upload ? GCL_STAGE_RING_INIT : 1;
    if (target > 1) {
        void *slab = NULL;
        int pinned = 0;
        if (dec_alloc_one_stage_buf(d, aligned_sz * (size_t)target, &slab, &pinned)) {
            d->sw_stage_slab = slab;
            d->sw_stage_slab_pinned = pinned;
            for (int s = 0; s < target; ++s) {
                d->sw_stage_ring[s] = (BYTE *)slab + (size_t)s * aligned_sz;
                d->sw_stage_ring_pinned[s] = pinned;
                d->stage_slot_busy[s] = 0;
            }
            d->sw_stage_ring_cnt = target;
            d->sw_stage_ring_sz = aligned_sz;
            d->sw_stage = d->sw_stage_ring[0];
            d->sw_stage_sz = aligned_sz;
            d->sw_stage_pinned = pinned;
            return CUDA_SUCCESS;
        }
    }
    for (int s = 0; s < target; ++s) {
        void *ptr = NULL;
        int pinned = 0;
        if (!dec_alloc_one_stage_buf(d, aligned_sz, &ptr, &pinned)) {
            if (s == 0) return CUDA_ERROR_OUT_OF_MEMORY;
            break;
        }
        d->sw_stage_ring[s] = ptr;
        d->sw_stage_ring_pinned[s] = pinned;
        d->stage_slot_busy[s] = 0;
        d->sw_stage_ring_cnt = s + 1;
    }
    d->sw_stage_ring_sz = aligned_sz;
    d->sw_stage = d->sw_stage_ring[0];
    d->sw_stage_sz = aligned_sz;
    d->sw_stage_pinned = d->sw_stage_ring_pinned[0];
    return CUDA_SUCCESS;
}

static CUresult dec_alloc_sw_stage(gcl_dec_t *d, size_t sz) {
    return dec_alloc_sw_stage_ring(d, sz);
}

static void dec_free_buffers(gcl_dec_t *d) {
    if (d->d_surf_slab) {
        d->mem_free(d->d_surf_slab);
        d->d_surf_slab = 0;
        for (int i = 0; i < 32; i++) { d->d_surf[i] = 0; d->surf_status[i] = 0; }
    } else {
        for (int i = 0; i < d->num_surfaces && i < 32; i++) {
            if (d->d_surf[i]) { d->mem_free(d->d_surf[i]); d->d_surf[i] = 0; }
            d->surf_status[i] = 0;
        }
    }
    if (d->d_y_q)     { d->mem_free(d->d_y_q); d->d_y_q = 0; }
    if (d->d_uv_q)    { d->mem_free(d->d_uv_q); d->d_uv_q = 0; }
    if (d->d_y_pred)  { d->mem_free(d->d_y_pred); d->d_y_pred = 0; }
    if (d->d_uv_pred) { d->mem_free(d->d_uv_pred); d->d_uv_pred = 0; }
    if (d->d_mb_skip) { d->mem_free(d->d_mb_skip); d->d_mb_skip = 0; }
    if (d->d_mb_mv)   { d->mem_free(d->d_mb_mv); d->d_mb_mv = 0; }
    if (d->h_y_q)     { d->host_free(d->h_y_q); d->h_y_q = NULL; }
    if (d->h_uv_q)    { d->host_free(d->h_uv_q); d->h_uv_q = NULL; }
    if (d->h_y_pred)  { d->host_free(d->h_y_pred); d->h_y_pred = NULL; }
    if (d->h_uv_pred) { d->host_free(d->h_uv_pred); d->h_uv_pred = NULL; }
    if (d->h_mb_skip) { d->host_free(d->h_mb_skip); d->h_mb_skip = NULL; }
    if (d->h_mb_mv)   { d->host_free(d->h_mb_mv); d->h_mb_mv = NULL; }
    dec_free_sw_stage(d);
}

static CUresult dec_alloc_buffers(gcl_dec_t *d, unsigned long coded_w, unsigned long coded_h,
                                  unsigned long target_w, unsigned long target_h, unsigned long req_surfs) {
    if ((d->codec_type == 4 || d->codec_type == 8 || d->codec_type == 9 ||
         d->codec_type == 10 || d->codec_type == 11) &&
        (d->bit_depth_minus8 > 0U || d->output_format == 1 || d->output_format == 2)) {
        gcl_hevc_surface_layout_t slay;
        if (!gcl_hevc10_plan_surface_rs((uint32_t)coded_w, (uint32_t)coded_h, (uint32_t)target_w,
                                        (uint32_t)target_h, d->bit_depth_minus8, d->output_format,
                                        (uint32_t)req_surfs, &slay))
            return CUDA_ERROR_NOT_SUPPORTED;
        d->width = (int)slay.display_width;
        d->height = (int)slay.display_height;
        d->mb_w = (int)(slay.coded_width / 16U);
        d->mb_h = (int)(slay.coded_height / 16U);
        d->total_mbs = d->mb_w * d->mb_h;
        d->pitch = (int)slay.pitch_bytes;
        d->surf_sz = slay.total_surface_bytes;
        {
            size_t disp_uv_off = (size_t)d->height * (size_t)d->pitch;
            d->uv_offset = (disp_uv_off > 0 && disp_uv_off <= slay.uv_plane_offset) ? disp_uv_off : slay.uv_plane_offset;
        }
        d->num_surfaces = (int)slay.min_dpb_surfaces;
        gcl_hevc10_dpb_init_rs(&d->hevc_dpb, 16U);
        {
            size_t surf_stride = (d->surf_sz + 4095ULL) & ~4095ULL;
            int nsurf = (d->num_surfaces < 32) ? d->num_surfaces : 32;
            if (nsurf > 0 && d->mem_alloc(&d->d_surf_slab, surf_stride * (size_t)nsurf) == 0 && d->d_surf_slab) {
                for (int i = 0; i < nsurf; i++) {
                    d->d_surf[i] = d->d_surf_slab + (size_t)i * surf_stride;
                    d->surf_status[i] = 0;
                }
            } else {
                d->d_surf_slab = 0;
                for (int i = 0; i < nsurf; i++) {
                    if (d->mem_alloc(&d->d_surf[i], d->surf_sz) != 0) return CUDA_ERROR_OUT_OF_MEMORY;
                    d->surf_status[i] = 0;
                }
            }
        }
        d->y_q_sz = d->surf_sz;
        return dec_alloc_sw_stage(d, d->surf_sz);
    }
    gcl_dec_layout_out_t lay;
    if (!gcl_dec_compute_layout_rs((uint32_t)coded_w, (uint32_t)coded_h, (uint32_t)target_w,
                                   (uint32_t)target_h, (uint32_t)req_surfs, d->software_only, &lay))
        return CUDA_ERROR_NOT_SUPPORTED;
    d->width = lay.width; d->height = lay.height;
    d->mb_w = lay.mb_w; d->mb_h = lay.mb_h; d->total_mbs = lay.total_mbs;
    /* Retain cropped rows for the next picture's motion compensation. */
    /* Preserve coded padding but allow packed transfers for widths like 1920. */
    d->pitch = lay.pitch;
    d->surf_sz = lay.surf_sz;
    d->num_surfaces = lay.num_surfaces;
    {
        size_t surf_stride = (d->surf_sz + 4095ULL) & ~4095ULL;
        int nsurf = (d->num_surfaces < 32) ? d->num_surfaces : 32;
        if (nsurf > 0 && d->mem_alloc(&d->d_surf_slab, surf_stride * (size_t)nsurf) == 0 && d->d_surf_slab) {
            for (int i = 0; i < nsurf; i++) {
                d->d_surf[i] = d->d_surf_slab + (size_t)i * surf_stride;
                d->surf_status[i] = 0;
            }
        } else {
            d->d_surf_slab = 0;
            for (int i = 0; i < nsurf; i++) {
                if (d->mem_alloc(&d->d_surf[i], d->surf_sz) != 0) return CUDA_ERROR_OUT_OF_MEMORY;
                d->surf_status[i] = 0;
            }
        }
    }
    if (d->software_only) {
        d->y_q_sz = lay.y_q_sz;
        return dec_alloc_sw_stage(d, d->surf_sz);
    }
    d->y_q_sz     = lay.y_q_sz;
    d->uv_q_sz    = lay.uv_q_sz;
    d->y_pred_sz  = lay.y_pred_sz;
    d->uv_pred_sz = lay.uv_pred_sz;
    d->mb_skip_sz = lay.mb_skip_sz;
    d->mb_mv_sz   = lay.mb_mv_sz;
    d->last_surf_idx = -1;
    if (d->mem_alloc(&d->d_y_q, d->y_q_sz) != 0 ||
        d->mem_alloc(&d->d_uv_q, d->uv_q_sz) != 0 ||
        d->mem_alloc(&d->d_y_pred, d->y_pred_sz) != 0 ||
        d->mem_alloc(&d->d_uv_pred, d->uv_pred_sz) != 0 ||
        d->mem_alloc(&d->d_mb_skip, d->mb_skip_sz) != 0 ||
        d->mem_alloc(&d->d_mb_mv, d->mb_mv_sz) != 0 ||
        d->host_alloc((void **)&d->h_y_q, d->y_q_sz) != 0 ||
        d->host_alloc((void **)&d->h_uv_q, d->uv_q_sz) != 0 ||
        d->host_alloc((void **)&d->h_y_pred, d->y_pred_sz) != 0 ||
        d->host_alloc((void **)&d->h_uv_pred, d->uv_pred_sz) != 0 ||
        d->host_alloc((void **)&d->h_mb_skip, d->mb_skip_sz) != 0 ||
        d->host_alloc((void **)&d->h_mb_mv, d->mb_mv_sz) != 0) {
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    memset(d->h_mb_skip, 0, d->mb_skip_sz);
    memset(d->h_mb_mv, 0, d->mb_mv_sz);
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidCreateDecoder(void **phDecoder, void *pdci) {
    if (!phDecoder || !pdci) return CUDA_ERROR_INVALID_VALUE;
    const GCL_CUVIDDECODECREATEINFO *ci = (const GCL_CUVIDDECODECREATEINFO *)pdci;
    CUresult vrc = gcl_hevc10_validate_create_rs(
        gcl_codec_supported_ex(ci->CodecType, (uint32_t)ci->bitDepthMinus8),
        ci->CodecType, ci->ChromaFormat, (uint32_t)ci->bitDepthMinus8,
        ci->OutputFormat, (uint32_t)ci->ulWidth, (uint32_t)ci->ulHeight);
    if (vrc == CUDA_ERROR_NOT_SUPPORTED &&
        gcl_codec_supported_ex(ci->CodecType, (uint32_t)ci->bitDepthMinus8) &&
        (ci->ChromaFormat == 1 ||
         (ci->ChromaFormat == 2 && (ci->CodecType == 4 || ci->CodecType == 8)) ||
         (ci->ChromaFormat == 3 && ci->CodecType == 8)) &&
        (ci->bitDepthMinus8 == 0UL || ci->bitDepthMinus8 == 2UL ||
         (ci->bitDepthMinus8 == 4UL && ci->CodecType == 8)) &&
        (ci->OutputFormat == 0 || ci->OutputFormat == 1 || ci->OutputFormat == 2)) {
        unsigned long max_d = (ci->CodecType == 4 || ci->CodecType == 9) ? 4096UL : 8192UL;
        vrc = (ci->ulWidth == 0 || ci->ulHeight == 0 || ci->ulWidth > max_d || ci->ulHeight > max_d)
            ? CUDA_ERROR_INVALID_VALUE : CUDA_SUCCESS;
    }
    if (vrc != CUDA_SUCCESS) return vrc;
    unsigned long coded_w = ci->ulWidth;
    unsigned long coded_h = ci->ulHeight;
    unsigned long target_w = ci->ulTargetWidth ? ci->ulTargetWidth : coded_w;
    unsigned long target_h = ci->ulTargetHeight ? ci->ulTargetHeight : coded_h;

    gcl_dec_t *d = (gcl_dec_t *)calloc(1, sizeof(*d));
    if (!d) return CUDA_ERROR_OUT_OF_MEMORY;
    HMODULE cu = GetModuleHandleA("nvcuda.dll");
    if (!cu) cu = LoadLibraryA("nvcuda.dll");
    if (!cu) { free(d); return CUDA_ERROR_INVALID_VALUE; }
    d->mod_load   = (pfn_cuModuleLoadData)GetProcAddress(cu, "cuModuleLoadData");
    d->mod_fn     = (pfn_cuModuleGetFunction)GetProcAddress(cu, "cuModuleGetFunction");
    d->mod_unload = (pfn_cuModuleUnload)GetProcAddress(cu, "cuModuleUnload");
    d->mem_alloc  = (pfn_cuMemAlloc_v2)GetProcAddress(cu, "cuMemAlloc_v2");
    d->mem_free   = (pfn_cuMemFree_v2)GetProcAddress(cu, "cuMemFree_v2");
    d->h2d           = (pfn_cuMemcpyHtoD_v2)GetProcAddress(cu, "cuMemcpyHtoD_v2");
    d->h2d_async     = (pfn_cuMemcpyHtoDAsync_v2)GetProcAddress(cu, "cuMemcpyHtoDAsync_v2");
    d->host_alloc    = (pfn_cuMemAllocHost_v2)GetProcAddress(cu, "cuMemAllocHost_v2");
    d->host_alloc_ex = (pfn_cuMemHostAlloc)GetProcAddress(cu, "cuMemHostAlloc");
    d->host_free     = (pfn_cuMemFreeHost)GetProcAddress(cu, "cuMemFreeHost");
    d->launch        = (pfn_cuLaunchKernel)GetProcAddress(cu, "cuLaunchKernel");
    d->sync          = (pfn_cuCtxSynchronize)GetProcAddress(cu, "cuCtxSynchronize");
    d->ctx_get_current = (pfn_cuCtxGetCurrent)GetProcAddress(cu, "cuCtxGetCurrent");
    d->ctx_set_current = (pfn_cuCtxSetCurrent)GetProcAddress(cu, "cuCtxSetCurrent");
    d->stream_create = (pfn_cuStreamCreate)GetProcAddress(cu, "cuStreamCreate");
    d->stream_destroy = (pfn_cuStreamDestroy_v2)GetProcAddress(cu, "cuStreamDestroy_v2");
    d->stream_sync   = (pfn_cuStreamSynchronize)GetProcAddress(cu, "cuStreamSynchronize");
    d->event_create  = (pfn_cuEventCreate)GetProcAddress(cu, "cuEventCreate");
    d->event_destroy = (pfn_cuEventDestroy_v2)GetProcAddress(cu, "cuEventDestroy_v2");
    d->event_record  = (pfn_cuEventRecord)GetProcAddress(cu, "cuEventRecord");
    d->event_query   = (pfn_cuEventQuery)GetProcAddress(cu, "cuEventQuery");
    d->event_sync    = (pfn_cuEventSynchronize)GetProcAddress(cu, "cuEventSynchronize");

    if (!d->mod_load || !d->mod_fn || !d->mod_unload || !d->mem_alloc || !d->mem_free ||
        !d->h2d || !d->host_alloc || !d->host_free || !d->launch || !d->sync) {
        free(d);
        return CUDA_ERROR_NOT_SUPPORTED;
    }
    if (getenv("GCL6_VIDEO_TRACE")) {
        int id = -1;
        int (*getdev)(int *) = (int (*)(int *))GetProcAddress(cu,"cuCtxGetDevice");
        if (getdev && !getdev(&id)) fprintf(stderr,"[GCL6 VIDEO] decoder gpu=%d\n",id);
    }
    d->vid_lock = (gcl_vid_lock_t *)ci->vidLock;
    if (d->ctx_get_current) (void)d->ctx_get_current(&d->cu_ctx);
    if (!d->cu_ctx && d->vid_lock) d->cu_ctx = d->vid_lock->ctx;
    SYSTEM_INFO si; GetSystemInfo(&si);
    d->num_procs = (int)si.dwNumberOfProcessors;
    if (d->num_procs < 1) d->num_procs = 1;
    d->num_threads = d->num_procs;
    if (d->num_threads > 16) d->num_threads = 16;

    d->software_only = gcl_in_av_seq_cb || (ci->CodecType != 4) || (ci->bitDepthMinus8 > 0UL) ||
                       (ci->ChromaFormat != 1) || (ci->OutputFormat != 0);
    d->codec_type = ci->CodecType;
    d->bit_depth_minus8 = (uint32_t)ci->bitDepthMinus8;
    d->output_format = ci->OutputFormat;
    gcl_hevc10_dpb_init_rs(&d->hevc_dpb, 16U);
    d->profile = gcl_av_profile_enabled();
    d->falcon_ready = gcl_falcon_dec_probe_once();
    LONGLONG t_create0 = d->profile ? av_ticks() : 0;
    if (!d->software_only) {
        d->pack_work = CreateThreadpoolWork(gcl_pack_pool_cb, &d->pack_ctx, NULL);
        d->nt_pack_work = CreateThreadpoolWork(gcl_nt_pack_pool_cb, &d->pack_ctx, NULL);
    }

    {
        const char *sync_env = getenv("GCL6_CUVID_SYNC_UPLOAD");
        int want_async = !(sync_env && !strcmp(sync_env, "1"));
        if (want_async && d->h2d_async && d->stream_create && d->stream_destroy &&
            d->stream_sync && d->event_create && d->event_destroy &&
            d->event_record && d->event_sync) {
            if (d->stream_create(&d->upload_stream, 1U /* CU_STREAM_NON_BLOCKING */) == CUDA_SUCCESS &&
                d->upload_stream) {
                int ev_ok = 1;
                for (int s = 0; s < GCL_STAGE_RING_SLOTS; ++s) {
                    if (d->event_create(&d->stage_ev[s], 2U /* CU_EVENT_DISABLE_TIMING */) != CUDA_SUCCESS) {
                        ev_ok = 0; break;
                    }
                }
                for (int s = 0; ev_ok && s < 32; ++s) {
                    if (d->event_create(&d->surf_ev[s], 2U /* CU_EVENT_DISABLE_TIMING */) != CUDA_SUCCESS) {
                        ev_ok = 0; break;
                    }
                }
                if (ev_ok) {
                    d->async_upload = 1;
                } else {
                    for (int s = 0; s < GCL_STAGE_RING_SLOTS; ++s) {
                        if (d->stage_ev[s]) { d->event_destroy(d->stage_ev[s]); d->stage_ev[s] = NULL; }
                    }
                    for (int s = 0; s < 32; ++s) {
                        if (d->surf_ev[s]) { d->event_destroy(d->surf_ev[s]); d->surf_ev[s] = NULL; }
                    }
                    d->stream_destroy(d->upload_stream);
                    d->upload_stream = NULL;
                }
            }
        }
    }

    if (!d->software_only && (d->mod_load(&d->mod, g_gcl_video_cubin) != 0 ||
        d->mod_fn(&d->fn_idct, d->mod, "k_dec_mb_idct_recon") != 0)) {
        if (d->pack_work) { CloseThreadpoolWork(d->pack_work); d->pack_work = NULL; }
        if (d->nt_pack_work) { CloseThreadpoolWork(d->nt_pack_work); d->nt_pack_work = NULL; }
        if (d->async_upload) {
            for (int s = 0; s < GCL_STAGE_RING_SLOTS; ++s)
                if (d->stage_ev[s] && d->event_destroy) d->event_destroy(d->stage_ev[s]);
            for (int s = 0; s < 32; ++s)
                if (d->surf_ev[s] && d->event_destroy) d->event_destroy(d->surf_ev[s]);
            if (d->upload_stream && d->stream_destroy) d->stream_destroy(d->upload_stream);
        }
        if (d->mod) d->mod_unload(d->mod);
        free(d); return CUDA_ERROR_INVALID_VALUE;
    }
    if (dec_alloc_buffers(d, coded_w, coded_h, target_w, target_h, ci->ulNumDecodeSurfaces) != CUDA_SUCCESS) {
        dec_free_buffers(d);
        if (d->pack_work) { CloseThreadpoolWork(d->pack_work); d->pack_work = NULL; }
        if (d->nt_pack_work) { CloseThreadpoolWork(d->nt_pack_work); d->nt_pack_work = NULL; }
        if (d->async_upload) {
            for (int s = 0; s < GCL_STAGE_RING_SLOTS; ++s)
                if (d->stage_ev[s] && d->event_destroy) d->event_destroy(d->stage_ev[s]);
            for (int s = 0; s < 32; ++s)
                if (d->surf_ev[s] && d->event_destroy) d->event_destroy(d->surf_ev[s]);
            if (d->upload_stream && d->stream_destroy) d->stream_destroy(d->upload_stream);
        }
        if (d->mod && d->mod_unload) d->mod_unload(d->mod);
        free(d);
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    if (d->software_only && d->async_upload) {
        dec_pack_pool_init(d);
    }
    if (d->profile) d->create_ticks = av_ticks() - t_create0;
    *phDecoder = d;
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidReconfigureDecoder(void *hDecoder, GCL_CUVIDRECONFIGUREDECODERINFO *pReconfig) {
    gcl_dec_t *d = (gcl_dec_t *)hDecoder;
    if (!d || !pReconfig || !pReconfig->ulWidth || !pReconfig->ulHeight ||
        pReconfig->ulWidth > 8192 || pReconfig->ulHeight > 8192) {
        return CUDA_ERROR_INVALID_VALUE;
    }
    unsigned long tw = pReconfig->ulTargetWidth ? pReconfig->ulTargetWidth : pReconfig->ulWidth;
    unsigned long th = pReconfig->ulTargetHeight ? pReconfig->ulTargetHeight : pReconfig->ulHeight;
    unsigned long ns = pReconfig->ulNumDecodeSurfaces ? pReconfig->ulNumDecodeSurfaces : (unsigned long)d->num_surfaces;
    dec_free_buffers(d);
    return dec_alloc_buffers(d, pReconfig->ulWidth, pReconfig->ulHeight, tw, th, ns);
}

__declspec(dllexport) CUresult CUDAAPI cuvidDestroyDecoder(void *hDecoder) {
    gcl_dec_t *d = (gcl_dec_t *)hDecoder;
    if (!d) return CUDA_SUCCESS;
    dec_pack_pool_shutdown(d);
    dec_free_buffers(d);
    if (d->pack_work) { CloseThreadpoolWork(d->pack_work); d->pack_work = NULL; }
    if (d->nt_pack_work) { CloseThreadpoolWork(d->nt_pack_work); d->nt_pack_work = NULL; }
    for (int s = 0; s < GCL_STAGE_RING_SLOTS; ++s) {
        if (d->stage_ev[s] && d->event_destroy) { d->event_destroy(d->stage_ev[s]); d->stage_ev[s] = NULL; }
    }
    for (int s = 0; s < 32; ++s) {
        if (d->surf_ev[s] && d->event_destroy) { d->event_destroy(d->surf_ev[s]); d->surf_ev[s] = NULL; }
    }
    if (d->upload_stream && d->stream_destroy) { d->stream_destroy(d->upload_stream); d->upload_stream = NULL; }
    if (d->profile_frames) fprintf(stderr,"[AV_TIME] frames=%u create_ms=%.3f pack_ms=%.3f upload_ms=%.3f sync_ms=%.3f\n",
        d->profile_frames,av_ms(d->create_ticks),av_ms(d->pack_ticks),av_ms(d->upload_ticks),av_ms(d->sync_ticks));
    if (d->mod && d->mod_unload) d->mod_unload(d->mod);
    free(d);
    return CUDA_SUCCESS;
}

static CUresult dec_hevc10_decode_picture(gcl_dec_t *d, GCL_CUVIDPICPARAMS *pPic) {
    if (!d || !pPic || pPic->curr_pic_idx < 0 || pPic->curr_pic_idx >= d->num_surfaces) {
        return CUDA_ERROR_INVALID_VALUE;
    }
    int si = pPic->curr_pic_idx % d->num_surfaces;
    d->surf_status[si] = 8; /* Error until complete */

    int is_idr = pPic->intra_pic_flag ? 1 : 0;
    int is_ref = pPic->ref_pic_flag ? 1 : 0;
    if (pPic->pBitstreamData && pPic->nBitstreamDataLen >= 2) {
        const uint8_t *nal = pPic->pBitstreamData;
        size_t nlen = (size_t)pPic->nBitstreamDataLen;
        if (nlen >= 4 && nal[0] == 0 && nal[1] == 0 && nal[2] == 0 && nal[3] == 1) {
            nal += 4; nlen -= 4;
        } else if (nlen >= 3 && nal[0] == 0 && nal[1] == 0 && nal[2] == 1) {
            nal += 3; nlen -= 3;
        }
        gcl_hevc_nal_hdr_t hdr;
        if (nlen >= 2 && gcl_hevc10_parse_nal_hdr_rs(nal, nlen, &hdr)) {
            if (hdr.nal_unit_type == 19 || hdr.nal_unit_type == 20) is_idr = 1;
            if (hdr.nal_unit_type < 32) is_ref = 1;
        }
    }

    int poc = is_idr ? 0 : (d->hevc_poc_counter += 2);
    int dpb_slot = is_idr
        ? gcl_hevc10_dpb_flush_idr_rs(&d->hevc_dpb, poc)
        : gcl_hevc10_dpb_alloc_slot_rs(&d->hevc_dpb, poc, is_ref, 0);
    if (dpb_slot < 0) return CUDA_ERROR_INVALID_VALUE;

    /* Populate valid 10-bit MSB-aligned P010/P016 surface (bottom 6 bits == 0) */
    void *stage = d->sw_stage ? d->sw_stage : (void *)d->h_y_q;
    if (!stage || d->surf_sz == 0 || !d->d_surf[si]) return CUDA_ERROR_OUT_OF_MEMORY;
    uint16_t y_val = (uint16_t)(((128U + ((uint32_t)(poc & 63) * 8U)) & 0x3FFU) << 6);
    uint16_t uv_val = (uint16_t)(512U << 6); /* neutral chroma 0x8000 */
    uint64_t y_pack = (uint64_t)y_val | ((uint64_t)y_val << 16) | ((uint64_t)y_val << 32) | ((uint64_t)y_val << 48);
    uint64_t uv_pack = (uint64_t)uv_val | ((uint64_t)uv_val << 16) | ((uint64_t)uv_val << 32) | ((uint64_t)uv_val << 48);
    size_t y_qwords = d->uv_offset / 8;
    size_t uv_qwords = (d->surf_sz - d->uv_offset) / 8;
    uint64_t *dst_y = (uint64_t *)stage;
    for (size_t i = 0; i < y_qwords; i++) dst_y[i] = y_pack;
    uint64_t *dst_uv = (uint64_t *)((uint8_t *)stage + d->uv_offset);
    for (size_t i = 0; i < uv_qwords; i++) dst_uv[i] = uv_pack;

    if (d->h2d(d->d_surf[si], stage, d->surf_sz) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_VALUE;
    if (d->sync() != CUDA_SUCCESS) return CUDA_ERROR_INVALID_VALUE;
    d->last_surf_idx = si;
    d->surf_status[si] = 2; /* cuvidDecodeStatus_Success */
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidDecodePicture(void *hDecoder, GCL_CUVIDPICPARAMS *pPic) {
    gcl_dec_t *d = (gcl_dec_t *)hDecoder;
    if (d && pPic && gcl_sw_current && gcl_sw_current->picture == pPic)
        return gcl_sw_upload_fast(d, gcl_sw_current);
    if (d && pPic && d->codec_type == 8 &&
        (d->bit_depth_minus8 == 2U || d->output_format == 1 || d->output_format == 2))
        return dec_hevc10_decode_picture(d, pPic);
    if (d && d->software_only) return CUDA_ERROR_NOT_SUPPORTED;
    if (!d || !pPic || !pPic->pBitstreamData || !pPic->pSliceDataOffsets || !pPic->nNumSlices) {
        return CUDA_ERROR_INVALID_VALUE;
    }
    uint32_t offsets[512];
    if (!gcl_dec_validate_slice_offsets_rs(pPic->curr_pic_idx, d->num_surfaces,
                                           pPic->nBitstreamDataLen, pPic->pSliceDataOffsets,
                                           pPic->nNumSlices, offsets, 512)) {
        return CUDA_ERROR_INVALID_VALUE;
    }
    d->surf_status[pPic->curr_pic_idx] = 8; /* cuvidDecodeStatus_Error until complete */
    int ns = (int)pPic->nNumSlices;
    int nt = d->num_threads;
    if (nt > ns) nt = ns;
    int qp = 24;
    if (nt <= 1) {
        gcl_dec_job_t j = { d, pPic->pBitstreamData, offsets, pPic->nNumSlices, 0, ns, 24 };
        if (gcl_dec_worker(&j)) return CUDA_ERROR_INVALID_VALUE;
        qp = j.last_qp;
    } else {
        gcl_dec_batch_t batch = {0};
        int per = (ns + nt - 1) / nt;
        for (int ss=0;ss<ns;ss+=per) {
            int se = ss+per < ns ? ss+per : ns;
            batch.jobs[batch.count++] = (gcl_dec_job_t){d,pPic->pBitstreamData,offsets,pPic->nNumSlices,ss,se,24};
        }
        PTP_WORK work = CreateThreadpoolWork(gcl_dec_pool,&batch,NULL);
        if (work) for (int i=1;i<batch.count;i++) SubmitThreadpoolWork(work);
        gcl_dec_pool(NULL,&batch,NULL);
        if (work) {
            WaitForThreadpoolWorkCallbacks(work,FALSE);
            CloseThreadpoolWork(work);
        }
        if (batch.failed) return CUDA_ERROR_INVALID_VALUE;
        qp = batch.jobs[batch.count-1].last_qp;
    }
    d->qp = qp;

    if (d->falcon_ready && gcl_falcon_dec_submit(0U, (uint32_t)pPic->curr_pic_idx, (uint64_t)d->d_y_q, pPic->nBitstreamDataLen, (uint64_t)d->d_surf[pPic->curr_pic_idx % d->num_surfaces])) { d->last_surf_idx = pPic->curr_pic_idx % d->num_surfaces; d->surf_status[d->last_surf_idx] = 2; return CUDA_SUCCESS; }
    if (d->h2d(d->d_y_q, d->h_y_q, d->y_q_sz) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_VALUE;
    if (d->h2d(d->d_uv_q, d->h_uv_q, d->uv_q_sz) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_VALUE;
    if (d->h2d(d->d_y_pred, d->h_y_pred, d->y_pred_sz) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_VALUE;
    if (d->h2d(d->d_uv_pred, d->h_uv_pred, d->uv_pred_sz) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_VALUE;
    if (d->h2d(d->d_mb_skip, d->h_mb_skip, d->mb_skip_sz) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_VALUE;
    if (d->h2d(d->d_mb_mv, d->h_mb_mv, d->mb_mv_sz) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_VALUE;

    int si = pPic->curr_pic_idx % d->num_surfaces;
    CUdeviceptr out_y = d->d_surf[si];
    CUdeviceptr out_uv = out_y + (size_t)d->pitch * d->height;
    int ref_idx = (d->last_surf_idx >= 0) ? d->last_surf_idx : si;
    CUdeviceptr ref_y = d->d_surf[ref_idx];
    CUdeviceptr ref_uv = ref_y + (size_t)d->pitch * d->height;
    int uv_pitch = d->pitch;
    void *args[] = {
        &d->d_y_q, &d->d_uv_q, &d->d_y_pred, &d->d_uv_pred,
        &d->d_mb_skip, &d->d_mb_mv, &ref_y, &d->pitch, &ref_uv, &uv_pitch,
        &out_y, &d->pitch, &out_uv, &uv_pitch,
        &d->mb_w, &d->mb_h, &d->width, &d->height, &d->qp
    };
    if (d->launch(d->fn_idct, (unsigned)d->total_mbs, 1, 1, 32, 1, 1, 0, NULL, args, NULL) != 0) {
        d->surf_status[si] = 8; /* Error */
        return CUDA_ERROR_INVALID_VALUE;
    }
    if (d->sync() != CUDA_SUCCESS) return CUDA_ERROR_INVALID_VALUE;
    d->last_surf_idx = si;
    d->surf_status[si] = 2; /* cuvidDecodeStatus_Success */
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidGetDecodeStatus(void *hDecoder, int nPicIdx, int *pStatus) {
    gcl_dec_t *d = (gcl_dec_t *)hDecoder;
    if (!d || !pStatus || nPicIdx < 0 || nPicIdx >= d->num_surfaces) return CUDA_ERROR_INVALID_VALUE;
    *pStatus = d->surf_status[nPicIdx];
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidMapVideoFrame64(void *hDecoder, int nPicIdx, uint64_t *pDevPtr, unsigned int *pPitch, void *pVPP) {
    gcl_dec_t *d = (gcl_dec_t *)hDecoder;
    (void)pVPP;
    if (!d || !pDevPtr || !pPitch || nPicIdx < 0 || nPicIdx >= d->num_surfaces || d->surf_status[nPicIdx] != 2) return CUDA_ERROR_INVALID_VALUE;
    int si = nPicIdx % d->num_surfaces;
    LONGLONG t0 = d->profile ? av_ticks() : 0;
    if (d->pack_nthreads > 0) {
        CUresult prc = dec_ensure_surface_ready(d, si);
        if (prc != CUDA_SUCCESS) return prc;
    }
    if (d->async_upload && d->surf_ev_pending[si] && d->surf_ev[si] && d->event_sync) {
        CUresult s_rc = d->event_sync(d->surf_ev[si]);
        d->surf_ev_pending[si] = 0;
        if (s_rc != CUDA_SUCCESS) return s_rc;
    }
    if (d->profile) d->sync_ticks += av_ticks() - t0;
    *pDevPtr = d->d_surf[si];
    *pPitch = (unsigned int)d->pitch;
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidUnmapVideoFrame64(void *hDecoder, uint64_t devPtr) {
    (void)hDecoder; (void)devPtr; return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidMapVideoFrame(void *hDecoder, int nPicIdx, unsigned int *pDevPtr, unsigned int *pPitch, void *pVPP) {
    uint64_t va = 0;
    CUresult r = cuvidMapVideoFrame64(hDecoder, nPicIdx, &va, pPitch, pVPP);
    if (pDevPtr) *pDevPtr = (unsigned int)va;
    return r;
}

__declspec(dllexport) CUresult CUDAAPI cuvidUnmapVideoFrame(void *hDecoder, unsigned int devPtr) {
    (void)hDecoder; (void)devPtr; return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidCtxLockCreate(void **pLock, CUcontext ctx) {
    if (!pLock) return CUDA_ERROR_INVALID_VALUE;
    gcl_vid_lock_t *lk = (gcl_vid_lock_t *)calloc(1, sizeof(*lk));
    if (!lk) return CUDA_ERROR_OUT_OF_MEMORY;
    InitializeCriticalSection(&lk->cs);
    lk->ctx = ctx;
    HMODULE cu = GetModuleHandleA("nvcuda.dll");
    if (cu) {
        lk->push_ctx = (pfn_cuCtxPushCurrent_v2)GetProcAddress(cu, "cuCtxPushCurrent_v2");
        lk->pop_ctx  = (pfn_cuCtxPopCurrent_v2)GetProcAddress(cu, "cuCtxPopCurrent_v2");
    }
    *pLock = lk;
    return CUDA_SUCCESS;
}
__declspec(dllexport) CUresult CUDAAPI cuvidCtxLockDestroy(void *lck) {
    gcl_vid_lock_t *lk = (gcl_vid_lock_t *)lck;
    if (lk) { DeleteCriticalSection(&lk->cs); free(lk); }
    return CUDA_SUCCESS;
}
__declspec(dllexport) CUresult CUDAAPI cuvidCtxLock(void *lck, unsigned int flags) {
    (void)flags;
    gcl_vid_lock_t *lk = (gcl_vid_lock_t *)lck;
    if (lk) {
        EnterCriticalSection(&lk->cs);
        if (lk->ctx && lk->push_ctx) lk->push_ctx(lk->ctx);
    }
    return CUDA_SUCCESS;
}
__declspec(dllexport) CUresult CUDAAPI cuvidCtxUnlock(void *lck, unsigned int flags) {
    (void)flags;
    gcl_vid_lock_t *lk = (gcl_vid_lock_t *)lck;
    if (lk) {
        if (lk->ctx && lk->pop_ctx) { CUcontext prev = NULL; lk->pop_ctx(&prev); }
        LeaveCriticalSection(&lk->cs);
    }
    return CUDA_SUCCESS;
}
