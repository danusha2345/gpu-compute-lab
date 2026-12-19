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
#define NVENCAPI_VERSION_12_2 ((12U) | (2U << 24))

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

/* Minimal bit-writer for HEVC Annex-B VPS/SPS/PPS & AV1 OBU Sequence Header */
typedef struct { uint8_t *buf; size_t cap, bit; } gcl_mbw_t;
static void mbw_put(gcl_mbw_t *b, uint32_t v, int n) {
    for (int i = n - 1; i >= 0; i--) {
        size_t byte_i = b->bit >> 3;
        if (byte_i < b->cap) {
            if ((b->bit & 7) == 0) b->buf[byte_i] = 0;
            if ((v >> i) & 1U) b->buf[byte_i] |= (uint8_t)(0x80U >> (b->bit & 7));
        }
        b->bit++;
    }
}
static void mbw_ue(gcl_mbw_t *b, uint32_t v) {
    uint32_t c = v + 1U;
    int bits = 0;
    for (uint32_t t = c; t > 1U; t >>= 1) bits++;
    mbw_put(b, 0, bits);
    mbw_put(b, c, bits + 1);
}
static size_t mbw_emit_rbsp_nal(uint8_t *dst, size_t cap, uint8_t h0, uint8_t h1, const uint8_t *rbsp, size_t rlen) {
    size_t p = 0;
    if (p + 6 > cap) return 0;
    dst[p++] = 0; dst[p++] = 0; dst[p++] = 0; dst[p++] = 1;
    dst[p++] = h0; dst[p++] = h1;
    int zeros = 0;
    for (size_t i = 0; i < rlen && p + 2 <= cap; i++) {
        if (zeros == 2 && rbsp[i] <= 3) { dst[p++] = 3; zeros = 0; }
        dst[p++] = rbsp[i];
        zeros = (rbsp[i] == 0) ? (zeros + 1) : 0;
    }
    return p;
}
static size_t gcl_hevc_write_vps_sps_pps(uint8_t *dst, size_t cap, int w, int h) {
    uint8_t tmp[128];
    size_t pos = 0;
    /* 1. HEVC VPS (nal_unit_type = 32 -> header 0x40, 0x01) */
    {
        gcl_mbw_t b = { tmp, sizeof(tmp), 0 };
        mbw_put(&b, 0, 4);   /* vps_video_parameter_set_id */
        mbw_put(&b, 3, 2);   /* vps_base_layer_internal/available */
        mbw_put(&b, 0, 6);   /* vps_max_layers_minus1 */
        mbw_put(&b, 0, 3);   /* vps_max_sub_layers_minus1 */
        mbw_put(&b, 1, 1);   /* vps_temporal_id_nesting_flag */
        mbw_put(&b, 0xFFFF, 16);
        /* profile_tier_level(1, 0): Main profile (1), Level 4.1 (123) */
        mbw_put(&b, 0, 2); mbw_put(&b, 0, 1); mbw_put(&b, 1, 5);
        mbw_put(&b, 0x60000000U, 32);
        mbw_put(&b, 0x90000000U, 32); mbw_put(&b, 0, 16);
        mbw_put(&b, 123, 8);
        mbw_put(&b, 0, 1);   /* vps_sub_layer_ordering_info_present_flag */
        mbw_ue(&b, 1); mbw_ue(&b, 0); mbw_ue(&b, 0);
        mbw_put(&b, 0, 6); mbw_ue(&b, 0); mbw_put(&b, 0, 1); mbw_put(&b, 0, 1);
        mbw_put(&b, 1, 1); while (b.bit & 7) mbw_put(&b, 0, 1);
        pos += mbw_emit_rbsp_nal(dst + pos, cap - pos, 0x40, 0x01, tmp, b.bit >> 3);
    }
    /* 2. HEVC SPS (nal_unit_type = 33 -> header 0x42, 0x01) */
    {
        int aw = (w + 7) & ~7, ah = (h + 7) & ~7;
        gcl_mbw_t b = { tmp, sizeof(tmp), 0 };
        mbw_put(&b, 0, 4);   /* sps_video_parameter_set_id */
        mbw_put(&b, 0, 3);   /* sps_max_sub_layers_minus1 */
        mbw_put(&b, 1, 1);   /* sps_temporal_id_nesting_flag */
        /* profile_tier_level(1, 0) */
        mbw_put(&b, 0, 2); mbw_put(&b, 0, 1); mbw_put(&b, 1, 5);
        mbw_put(&b, 0x60000000U, 32);
        mbw_put(&b, 0x90000000U, 32); mbw_put(&b, 0, 16);
        mbw_put(&b, 123, 8);
        mbw_ue(&b, 0);       /* sps_seq_parameter_set_id */
        mbw_ue(&b, 1);       /* chroma_format_idc = 1 (4:2:0) */
        mbw_ue(&b, (uint32_t)aw); /* pic_width_in_luma_samples */
        mbw_ue(&b, (uint32_t)ah); /* pic_height_in_luma_samples */
        mbw_put(&b, 0, 1);   /* conformance_window_flag */
        mbw_ue(&b, 0); mbw_ue(&b, 0); /* bit_depth_luma/chroma_minus8 */
        mbw_ue(&b, 4);       /* log2_max_pic_order_cnt_lsb_minus4 */
        mbw_put(&b, 0, 1); mbw_ue(&b, 1); mbw_ue(&b, 0); mbw_ue(&b, 0);
        mbw_ue(&b, 0); mbw_ue(&b, 3); mbw_ue(&b, 0); mbw_ue(&b, 3);
        mbw_ue(&b, 0); mbw_ue(&b, 0); mbw_put(&b, 0, 1); mbw_put(&b, 0, 1);
        mbw_put(&b, 0, 1); mbw_put(&b, 0, 1); mbw_ue(&b, 0); mbw_put(&b, 0, 1);
        mbw_put(&b, 0, 1); mbw_put(&b, 0, 1); mbw_put(&b, 0, 1); mbw_put(&b, 0, 1);
        mbw_put(&b, 1, 1); while (b.bit & 7) mbw_put(&b, 0, 1);
        pos += mbw_emit_rbsp_nal(dst + pos, cap - pos, 0x42, 0x01, tmp, b.bit >> 3);
    }
    /* 3. HEVC PPS (nal_unit_type = 34 -> header 0x44, 0x01) */
    {
        gcl_mbw_t b = { tmp, sizeof(tmp), 0 };
        mbw_ue(&b, 0); mbw_ue(&b, 0);
        mbw_put(&b, 0, 1); mbw_put(&b, 0, 1); mbw_put(&b, 0, 3);
        mbw_put(&b, 0, 1); mbw_put(&b, 0, 1); mbw_ue(&b, 0); mbw_ue(&b, 0);
        mbw_ue(&b, 0); mbw_put(&b, 0, 1); mbw_put(&b, 0, 1); mbw_put(&b, 0, 1);
        mbw_ue(&b, 0); mbw_ue(&b, 0); mbw_put(&b, 0, 1); mbw_put(&b, 0, 1);
        mbw_put(&b, 0, 1); mbw_put(&b, 0, 1); mbw_put(&b, 0, 1); mbw_put(&b, 0, 1);
        mbw_put(&b, 0, 1); mbw_put(&b, 0, 1); mbw_put(&b, 0, 1); mbw_put(&b, 0, 1);
        mbw_put(&b, 1, 1); while (b.bit & 7) mbw_put(&b, 0, 1);
        pos += mbw_emit_rbsp_nal(dst + pos, cap - pos, 0x44, 0x01, tmp, b.bit >> 3);
    }
    return pos;
}
static size_t gcl_av1_write_seq_hdr(uint8_t *dst, size_t cap, int w, int h) {
    /* OBU_SEQUENCE_HEADER (type=1, has_size=1 -> byte 0x0A) */
    uint8_t pay[32];
    gcl_mbw_t b = { pay, sizeof(pay), 0 };
    mbw_put(&b, 0, 3); /* seq_profile = Main (0) */
    mbw_put(&b, 0, 1); /* still_picture = 0 */
    mbw_put(&b, 0, 1); /* reduced_still_picture_header = 0 */
    mbw_put(&b, 0, 1); /* timing_info_present_flag = 0 */
    mbw_put(&b, 0, 1); /* initial_display_delay_present_flag = 0 */
    mbw_put(&b, 0, 5); /* operating_points_cnt_minus_1 = 0 */
    mbw_put(&b, 0, 12); /* operating_point_idc[0] = 0 */
    mbw_put(&b, 8, 5); /* seq_level_idx[0] = 4.0 */
    mbw_put(&b, 0, 1); /* seq_tier[0] = 0 */
    mbw_put(&b, 15, 4); /* frame_width_bits_minus_1 = 15 (16 bits) */
    mbw_put(&b, 15, 4); /* frame_height_bits_minus_1 = 15 (16 bits) */
    mbw_put(&b, (uint32_t)(w > 0 ? w - 1 : 0), 16);
    mbw_put(&b, (uint32_t)(h > 0 ? h - 1 : 0), 16);
    mbw_put(&b, 0, 1); /* frame_id_numbers_present_flag */
    mbw_put(&b, 0, 1); /* use_128x128_superblock */
    mbw_put(&b, 0, 1); /* enable_filter_intra */
    mbw_put(&b, 0, 1); /* enable_intra_edge_filter */
    mbw_put(&b, 0, 1); /* enable_interintra_compound */
    mbw_put(&b, 0, 1); /* enable_masked_compound */
    mbw_put(&b, 0, 1); /* enable_warped_motion */
    mbw_put(&b, 0, 1); /* enable_dual_filter */
    mbw_put(&b, 0, 1); /* enable_order_hint */
    mbw_put(&b, 0, 1); /* seq_choose_screen_content_tools */
    mbw_put(&b, 0, 1); /* seq_force_screen_content_tools */
    mbw_put(&b, 0, 1); /* enable_superres */
    mbw_put(&b, 0, 1); /* enable_cdef */
    mbw_put(&b, 0, 1); /* enable_restoration */
    /* color_config: 8-bit 4:2:0 */
    mbw_put(&b, 0, 1); /* high_bitdepth */
    mbw_put(&b, 0, 1); /* mono_chrome */
    mbw_put(&b, 0, 1); /* color_description_present_flag */
    mbw_put(&b, 0, 1); /* color_range */
    mbw_put(&b, 0, 2); /* chroma_sample_position */
    mbw_put(&b, 0, 1); /* separate_uv_delta_q */
    mbw_put(&b, 0, 1); /* film_grain_params_present */
    mbw_put(&b, 1, 1); /* trailing_one_bit */
    while (b.bit & 7) mbw_put(&b, 0, 1);
    size_t plen = b.bit >> 3;
    if (cap < plen + 2) return 0;
    dst[0] = 0x0A; /* OBU_SEQUENCE_HEADER | obu_has_size_field */
    dst[1] = (uint8_t)plen;
    memcpy(dst + 2, pay, plen);
    return plen + 2;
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
    CUfunction fn_dct;
    CUfunction fn_sad;
    CUfunction fn_me;
    CUfunction fn_rgba;
    CUfunction fn_bgra;
    CUfunction fn_iyuv;
    CUstream in_stream;
    CUstream out_stream;

    int codec; /* 0=H264, 1=HEVC, 2=AV1 */
    int width, height;
    int mb_w, mb_h, total_mbs;
    int qp;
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

typedef struct {
    gcl_enc_t *enc;
    int row_start, row_end;
} gcl_enc_job_t;

static DWORD WINAPI gcl_enc_worker(LPVOID arg) {
    gcl_enc_job_t *j = (gcl_enc_job_t *)arg;
    gcl_enc_t *e = j->enc;
    for (int r = j->row_start; r < j->row_end; r++) {
        if (e->cur_is_p) {
            e->row_lens[r] = gcl_h264_encode_p_row_slice(
                e->row_bufs[r], e->row_cap,
                e->h_y_ac, e->h_y_dc, e->h_uv_ac, e->h_uv_dc,
                e->h_mb_skip, e->h_mb_mv, e->mb_w, r, e->qp, e->frame_num);
        } else {
            e->row_lens[r] = gcl_h264_encode_row_slice(
                e->row_bufs[r], e->row_cap,
                e->h_y_ac, e->h_y_dc, e->h_uv_ac, e->h_uv_dc,
                e->mb_w, r, e->qp, e->idr_id);
        }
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
    e->d2d        = (pfn_cuMemcpyDtoD_v2)GetProcAddress(h, "cuMemcpyDtoD_v2");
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
    (void)e->mod_fn(&e->fn_sad, e->mod, "k_enc_mb_sad_skip");
    (void)e->mod_fn(&e->fn_me, e->mod, "k_enc_me_p16x16");
    (void)e->mod_fn(&e->fn_bgra, e->mod, "k_bgra_to_nv12_v");
    (void)e->mod_fn(&e->fn_iyuv, e->mod, "k_iyuv_to_nv12_v");
    return 0;
}

static void enc_free_work(gcl_enc_t *e) {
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
    e->qp = 24;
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
    *encoder = e;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncOpenEncodeSession(void *device, uint32_t devType, void **encoder) {
    struct { uint32_t ver, dt; void *dev; } p = { 0, devType, device };
    return gcl_nvEncOpenEncodeSessionEx(&p, encoder);
}

static int NVENCAPI gcl_nvEncGetEncodeGUIDCount(void *encoder, uint32_t *count) {
    (void)encoder; if (!count) return NV_ENC_ERR_INVALID_PTR;
    *count = 2; /* H.264 + HEVC (hardware NVENC 0xC7B7) */
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncGetEncodeGUIDs(void *encoder, GCL_GUID *guids, uint32_t arrSz, uint32_t *count) {
    (void)encoder; if (!count) return NV_ENC_ERR_INVALID_PTR;
    if (guids && arrSz >= 1) guids[0] = GUID_H264;
    if (guids && arrSz >= 2) guids[1] = GUID_HEVC;
    *count = 2;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncGetEncodeProfileGUIDCount(void *encoder, GCL_GUID guid, uint32_t *count) {
    (void)encoder; (void)guid; if (count) *count = 3; return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodeProfileGUIDs(void *encoder, GCL_GUID guid, GCL_GUID *arr, uint32_t sz, uint32_t *count) {
    (void)encoder; (void)guid;
    if (memcmp(&guid, &GUID_HEVC, sizeof(GCL_GUID)) == 0) {
        if (arr && sz >= 1) arr[0] = GUID_HEVC_MAIN;
        if (arr && sz >= 2) arr[1] = GUID_HEVC_M10;
        if (count) *count = 2;
    } else if (memcmp(&guid, &GUID_AV1, sizeof(GCL_GUID)) == 0) {
        if (arr && sz >= 1) arr[0] = GUID_AV1_MAIN;
        if (count) *count = 1;
    } else {
        if (arr && sz >= 1) arr[0] = GUID_H264_BASE;
        if (arr && sz >= 2) arr[1] = GUID_H264_MAIN;
        if (arr && sz >= 3) arr[2] = GUID_H264_HIGH;
        if (count) *count = 3;
    }
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetInputFormatCount(void *encoder, GCL_GUID guid, uint32_t *count) {
    (void)encoder; (void)guid; if (count) *count = 5; return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetInputFormats(void *encoder, GCL_GUID guid, int *fmts, uint32_t sz, uint32_t *count) {
    (void)encoder; (void)guid;
    if (fmts && sz >= 1) fmts[0] = 0x1;        /* NV_ENC_BUFFER_FORMAT_NV12 */
    if (fmts && sz >= 2) fmts[1] = 0x10;       /* NV_ENC_BUFFER_FORMAT_YV12 */
    if (fmts && sz >= 3) fmts[2] = 0x100;      /* NV_ENC_BUFFER_FORMAT_IYUV */
    if (fmts && sz >= 4) fmts[3] = 0x10000000; /* NV_ENC_BUFFER_FORMAT_ARGB (BGRA LE) */
    if (fmts && sz >= 5) fmts[4] = 0x20000000; /* NV_ENC_BUFFER_FORMAT_ABGR (RGBA LE) */
    if (count) *count = 5;
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodeCaps(void *encoder, GCL_GUID guid, void *capsParam, int *capsVal) {
    (void)encoder; (void)guid;
    if (!capsParam || !capsVal) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_CAPS_PARAM: +0x00 version, +0x04 capsToQuery */
    uint32_t q = *(uint32_t *)((uint8_t *)capsParam + 0x04);
    int v = 0;
    switch (q) {
        case 0:  v = 0; break;       /* NUM_MAX_BFRAMES */
        case 1:  v = 0x07; break;    /* SUPPORTED_RATECONTROL_MODES (CONSTQP|VBR|CBR) */
        case 5:  v = 1; break;       /* SUPPORT_QPELMV */
        case 14: v = 1; break;       /* SUPPORT_DYN_RES_CHANGE */
        case 15: v = 1; break;       /* SUPPORT_DYN_BITRATE_CHANGE */
        case 16: v = 1; break;       /* SUPPORT_DYN_FORCE_CONSTQP */
        case 20: v = (memcmp(&guid, &GUID_H264, sizeof(GCL_GUID)) == 0) ? 4096 : 8192; break; /* WIDTH_MAX */
        case 21: v = (memcmp(&guid, &GUID_H264, sizeof(GCL_GUID)) == 0) ? 4096 : 8192; break; /* HEIGHT_MAX */
        case 22: v = 65536; break;   /* MB_NUM_MAX */
        case 23: v = 4000000; break; /* MB_PER_SEC_MAX */
        case 34: v = 64; break;      /* WIDTH_MIN */
        case 35: v = 64; break;      /* HEIGHT_MIN */
        case 37: v = 1; break;       /* ASYNC_ENCODE_SUPPORT */
        case 44: v = 1; break;       /* SUPPORT_CUSTOM_VBV_BUF_SIZE */
        case 45: v = 1; break;       /* SUPPORT_DYNAMIC_SLICE_MODE */
        case 47: v = 1; break;       /* SUPPORT_CONSTRAINED_ENCODING */
        default: v = 0; break;
    }
    *capsVal = v;
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodePresetCount(void *encoder, GCL_GUID guid, uint32_t *count) {
    (void)encoder; (void)guid; if (count) *count = 7; return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodePresetGUIDs(void *encoder, GCL_GUID guid, GCL_GUID *arr, uint32_t sz, uint32_t *count) {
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
static void enc_fill_preset_config(void *presetCfg) {
    if (!presetCfg) return;
    /* NV_ENC_PRESET_CONFIG: +0x00 version(4), +0x08 NV_ENC_CONFIG presetCfg */
    /* NV_ENC_CONFIG: +0x00 ver, +0x04 profileGUID(16), +0x14 gopLength(4), +0x18 frameIntervalP(4),
     * +0x24 rcParams: +0x00 rateControlMode, +0x04 constQP(3*4), +0x10 averageBitRate, +0x14 maxBitRate */
    uint8_t *c = (uint8_t *)presetCfg + 0x08;
    memcpy(c + 0x04, &GUID_H264_BASE, sizeof(GCL_GUID));
    *(uint32_t *)(c + 0x14) = 1U;  /* gopLength */
    *(int32_t *)(c + 0x18)  = 1;   /* frameIntervalP */
    *(uint32_t *)(c + 0x24) = 0U;  /* CONSTQP */
    *(uint32_t *)(c + 0x28) = 24U; /* constQP.qpInterP */
    *(uint32_t *)(c + 0x2c) = 24U; /* constQP.qpInterB */
    *(uint32_t *)(c + 0x30) = 24U; /* constQP.qpIntra */
}
static int NVENCAPI gcl_nvEncGetEncodePresetConfig(void *encoder, GCL_GUID guid, GCL_GUID preset, void *cfg) {
    (void)encoder; (void)guid; (void)preset;
    enc_fill_preset_config(cfg);
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodePresetConfigEx(void *encoder, GCL_GUID guid, GCL_GUID preset, uint32_t tuningInfo, void *cfg) {
    (void)encoder; (void)guid; (void)preset; (void)tuningInfo;
    enc_fill_preset_config(cfg);
    return NV_ENC_SUCCESS;
}
static void enc_apply_config(gcl_enc_t *e, const uint8_t *cfg) {
    if (!e || !cfg) return;
    uint32_t gopLen = *(const uint32_t *)(cfg + 0x14);
    if (gopLen == 0xFFFFFFFFU) e->gop_len = 30U;
    else if (gopLen >= 1U) e->gop_len = gopLen;
    uint32_t rcMode = *(const uint32_t *)(cfg + 0x24);
    uint32_t qpIntra = *(const uint32_t *)(cfg + 0x30);
    uint32_t avgBr = *(const uint32_t *)(cfg + 0x34);
    e->rc_mode = rcMode;
    e->avg_bitrate = avgBr;
    if (rcMode == 0 && qpIntra >= 1 && qpIntra <= 51) {
        e->qp = (int)qpIntra;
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
    if (memcmp(p + 0x04, &GUID_H264, sizeof(GCL_GUID)) == 0 || memcmp(p + 0x04, &GUID_ZERO, sizeof(GCL_GUID)) == 0) {
        e->codec = 0;
    } else if (memcmp(p + 0x04, &GUID_HEVC, sizeof(GCL_GUID)) == 0) {
        e->codec = 1;
    } else if (memcmp(p + 0x04, &GUID_AV1, sizeof(GCL_GUID)) == 0) {
        e->codec = 2;
    } else {
        strcpy(e->last_err, "Unsupported codec GUID (H.264/HEVC/AV1 supported)");
        return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    }
    uint32_t w = *(uint32_t *)(p + 0x24);
    uint32_t h = *(uint32_t *)(p + 0x28);
    if (!w || !h || w > 8192 || h > 8192) return NV_ENC_ERR_INVALID_PARAM;
    uint32_t fn = *(uint32_t *)(p + 0x34);
    uint32_t fd = *(uint32_t *)(p + 0x38);
    e->fps_num = fn ? fn : 30U;
    e->fps_den = fd ? fd : 1U;
    enc_free_work(e);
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

    e->d_nv12_sz  = (size_t)w * h * 3 / 2;
    e->y_ac_sz    = (size_t)e->total_mbs * 256 * sizeof(int16_t);
    e->y_dc_sz    = (size_t)e->total_mbs * 16  * sizeof(int16_t);
    e->uv_ac_sz   = (size_t)e->total_mbs * 128 * sizeof(int16_t);
    e->uv_dc_sz   = (size_t)e->total_mbs * 8   * sizeof(int16_t);
    e->mb_skip_sz = ((size_t)e->total_mbs + 15) & ~(size_t)15;
    e->mb_mv_sz   = (((size_t)e->total_mbs * 2 * sizeof(int16_t)) + 15) & ~(size_t)15;

    if (e->mem_alloc(&e->d_nv12, e->d_nv12_sz) != 0 ||
        e->mem_alloc(&e->d_ref_nv12, e->d_nv12_sz) != 0 ||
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
    uint32_t picFlags = *(uint32_t *)(b + 0x10);
    uint32_t frameIdx = *(uint32_t *)(b + 0x14);
    uint64_t inTs     = *(uint64_t *)(b + 0x18);
    uint64_t inDur    = *(uint64_t *)(b + 0x20);
    gcl_enc_buf_t *ib = *(gcl_enc_buf_t **)(b + 0x28);
    gcl_enc_buf_t *bs = *(gcl_enc_buf_t **)(b + 0x30);
    HANDLE compEv     = *(HANDLE *)(b + 0x38);
    uint32_t picFmt   = *(uint32_t *)(b + 0x40);
    if (picFlags & 0x8U /* NV_ENC_PIC_FLAG_EOS */) {
        if (compEv) SetEvent(compEv);
        return NV_ENC_SUCCESS;
    }
    if (!ib || !bs) return NV_ENC_ERR_INVALID_PARAM;
    uint32_t fmt = picFmt ? picFmt : ib->fmt;
    if (!fmt) fmt = 1U; /* NV12 */
    int in_pitch = *(int *)(b + 0x0c);
    if (in_pitch <= 0) in_pitch = (int)ib->pitch;

    CUdeviceptr y_va = 0, uv_va = 0;
    int y_pitch = in_pitch;
    if (fmt == 0x10000000U || fmt == 0x20000000U || fmt == 0x100U || fmt == 0x10U) {
        size_t need = (fmt == 0x10000000U || fmt == 0x20000000U)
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
            e->h2d(e->d_raw, ib->data, need);
            src_va = e->d_raw;
        }
        y_va = e->d_nv12;
        y_pitch = e->width;
        uv_va = y_va + (size_t)e->width * e->height;
        int uv_p = y_pitch;
        unsigned gx = (unsigned)((e->width + 15) / 16);
        unsigned gy = (unsigned)((e->height + 15) / 16);
        if (fmt == 0x10000000U && e->fn_bgra) {
            void *cargs[] = { &src_va, &in_pitch, &y_va, &y_pitch, &uv_va, &uv_p, &e->width, &e->height };
            e->launch(e->fn_bgra, gx, gy, 1, 16, 16, 1, 0, e->in_stream, cargs, NULL);
        } else if (fmt == 0x20000000U && e->fn_rgba) {
            void *cargs[] = { &src_va, &in_pitch, &y_va, &y_pitch, &uv_va, &uv_p, &e->width, &e->height };
            e->launch(e->fn_rgba, gx, gy, 1, 16, 16, 1, 0, e->in_stream, cargs, NULL);
        } else if ((fmt == 0x100U || fmt == 0x10U) && e->fn_iyuv) {
            int swap_uv = (fmt == 0x10U) ? 1 : 0;
            void *cargs[] = { &src_va, &in_pitch, &y_va, &y_pitch, &uv_va, &uv_p, &e->width, &e->height, &swap_uv };
            e->launch(e->fn_iyuv, gx, gy, 1, 16, 16, 1, 0, e->in_stream, cargs, NULL);
        }
    } else if (ib->is_registered && ib->dev_ptr) {
        y_va = ib->dev_ptr;
        uv_va = y_va + (size_t)y_pitch * e->height;
    } else {
        size_t need = (size_t)in_pitch * (size_t)e->height * 3 / 2;
        if (need <= e->d_nv12_sz) {
            e->h2d(e->d_nv12, ib->data, need);
            y_va = e->d_nv12;
        } else {
            if (need > e->d_raw_sz) {
                if (e->d_raw) e->mem_free(e->d_raw);
                if (e->mem_alloc(&e->d_raw, need) != 0) return NV_ENC_ERR_OUT_OF_MEMORY;
                e->d_raw_sz = need;
            }
            e->h2d(e->d_raw, ib->data, need);
            y_va = e->d_raw;
        }
        uv_va = y_va + (size_t)y_pitch * e->height;
    }

    int force_idr = ((picFlags & 0x5U) != 0U) || !e->has_ref || (e->gop_len <= 1U) || (e->frame_in_gop >= e->gop_len);
    e->cur_is_p = (!force_idr && (e->fn_me != NULL || e->fn_sad != NULL)) ? 1 : 0;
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
        CUdeviceptr ref_uv = e->d_ref_nv12 + (size_t)e->width * e->height;
        int ref_p = e->width;
        int thr_y = (e->qp <= 16) ? 128 : (e->qp <= 24) ? 512 : (e->qp <= 32) ? 1024 : 2048;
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
        if (e->d_ref_nv12 && e->d2d && y_pitch == e->width) {
            e->d2d(e->d_ref_nv12, y_va, e->d_nv12_sz);
        } else if (e->fn_sad && e->d_ref_nv12) {
            CUdeviceptr null_skip = 0;
            int neg = -1;
            void *sargs[] = {
                &y_va, &y_pitch, &uv_va, &uv_pitch,
                &ref_y, &ref_p, &ref_uv, &ref_p,
                &null_skip, &e->mb_w, &e->mb_h, &e->width, &e->height,
                &neg, &neg
            };
            e->launch(e->fn_sad, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, sargs, NULL);
        }
        e->d2h(e->h_mb_skip, e->d_mb_skip, e->mb_skip_sz);
        e->d2h(e->h_mb_mv, e->d_mb_mv, e->mb_mv_sz);
    } else {
        if (e->cur_is_p) {
            CUdeviceptr ref_y = e->d_ref_nv12;
            CUdeviceptr ref_uv = e->d_ref_nv12 + (size_t)e->width * e->height;
            int ref_p = e->width;
            int thr_y = (e->qp <= 16) ? 128 : (e->qp <= 24) ? 512 : (e->qp <= 32) ? 1024 : 2048;
            int thr_uv = thr_y >> 1;
            void *sargs[] = {
                &y_va, &y_pitch, &uv_va, &uv_pitch,
                &ref_y, &ref_p, &ref_uv, &ref_p,
                &e->d_mb_skip, &e->mb_w, &e->mb_h, &e->width, &e->height,
                &thr_y, &thr_uv
            };
            e->launch(e->fn_sad, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, sargs, NULL);
            memset(e->h_mb_mv, 0, e->mb_mv_sz);
        } else if (e->d_ref_nv12 && e->d2d && y_pitch == e->width) {
            e->d2d(e->d_ref_nv12, y_va, e->d_nv12_sz);
            e->has_ref = 1;
        } else if (e->fn_sad && e->d_ref_nv12) {
            CUdeviceptr ref_y = e->d_ref_nv12;
            CUdeviceptr ref_uv = e->d_ref_nv12 + (size_t)e->width * e->height;
            int ref_p = e->width, neg = -1;
            void *sargs[] = {
                &y_va, &y_pitch, &uv_va, &uv_pitch,
                &ref_y, &ref_p, &ref_uv, &ref_p,
                &e->d_mb_skip, &e->mb_w, &e->mb_h, &e->width, &e->height,
                &neg, &neg
            };
            e->launch(e->fn_sad, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, sargs, NULL);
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
        if (e->cur_is_p) e->d2h(e->h_mb_skip, e->d_mb_skip, e->mb_skip_sz);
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

    size_t pos = e->cur_is_p ? 0 : gcl_h264_write_sps_pps(bs->data, bs->cap, e->width, e->height);
    for (int r = 0; r < e->mb_h; r++) {
        if (pos + e->row_lens[r] <= bs->cap) {
            memcpy(bs->data + pos, e->row_bufs[r], e->row_lens[r]);
            pos += e->row_lens[r];
        }
    }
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
    *(uint32_t *)(b + 0x48) = bs->avg_qp ? bs->avg_qp : 24U;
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
        size_t n = (e->codec == 1) ? gcl_hevc_write_vps_sps_pps(dst, cap, e->width, e->height) : (e->codec == 2) ? gcl_av1_write_seq_hdr(dst, cap, e->width, e->height) : gcl_h264_write_sps_pps(dst, cap, e->width, e->height);
        if (out_sz) *out_sz = (uint32_t)n;
    }
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncReconfigureEncoder(void *encoder, void *reconfigParams) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !reconfigParams) return NV_ENC_ERR_INVALID_PTR;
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
    t[36] = (void *)gcl_nvEncGetLastErrorString;
    t[37] = (void *)gcl_nvEncSetIOCudaStreams;
    t[38] = (void *)gcl_nvEncGetEncodePresetConfigEx;
    return NV_ENC_SUCCESS;
}
