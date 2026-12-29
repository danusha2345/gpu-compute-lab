/*
 * GCL Linux NVENC v13.0 Runtime (libnvidia-encode.so.1)
 *
 * Shares the #![no_std] Rust core (win/gcl_video_rs -> libgcl_video_rs.a) with
 * Windows nvEncodeAPI64.dll: H.264 CAVLC + HEVC Main/Main10 row-slice engines,
 * 2-pass VBV rate control, lookahead GOP planner, Turing..Blackwell 8K caps,
 * dynamic libcuda.so.1 loader, and a persistent pthread multi-slice worker pool.
 */

#define _GNU_SOURCE
#include <dlfcn.h>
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
 * Rust FFI types & declarations (win/gcl_video_rs/src/ffi.rs + hevc_enc.rs)
 * ========================================================================= */

typedef struct {
    uint32_t gop_len;
    uint32_t rc_mode;
    uint32_t avg_bitrate;
    int32_t  qp_intra;
    int32_t  qp_inter_p;
    int32_t  qp;
} gcl_enc_cfg_out_t;
_Static_assert(sizeof(gcl_enc_cfg_out_t) == 24, "gcl_enc_cfg_out_t ABI mismatch");

typedef struct {
    int32_t mb_w;
    int32_t mb_h;
    int32_t total_mbs;
    int32_t _pad;
    size_t  d_nv12_sz;
    size_t  ref_size;
    size_t  recon_y_sz;
    size_t  recon_uv_sz;
    size_t  y_ac_sz;
    size_t  y_dc_sz;
    size_t  uv_ac_sz;
    size_t  uv_dc_sz;
    size_t  mb_skip_sz;
    size_t  mb_mv_sz;
    size_t  row_cap;
} gcl_enc_work_sizes_t;

typedef struct {
    uint32_t fmt;
    int32_t  in_pitch;
    size_t   need_bytes;
} gcl_enc_pic_input_t;

typedef struct {
    int32_t  cur_is_p;
    uint32_t frame_in_gop;
    int32_t  frame_num;
    int32_t  qp;
    int32_t  emit_sps_pps;
} gcl_enc_frame_step_t;

typedef struct {
    uint32_t multi_pass;
    uint32_t rc_mode;
    uint32_t avg_bitrate;
    uint32_t max_bitrate;
    uint32_t vbv_buffer_size;
    uint32_t vbv_initial_delay;
    uint32_t gop_length;
    int32_t  frame_interval_p;
    uint16_t lookahead_depth;
    uint8_t  enable_lookahead;
    uint8_t  adaptive_bframes;
    uint8_t  enable_spatial_aq;
    uint8_t  aq_strength;
    uint8_t  enable_temporal_aq;
    uint8_t  enable_weighted_pred;
    uint8_t  enable_non_ref_p;
    uint8_t  strict_gop;
    int8_t   min_qp;
    int8_t   max_qp;
} gcl_enc_2pass_cfg_t;

typedef struct {
    uint32_t multi_pass;
    uint32_t rc_mode;
    uint32_t avg_bitrate;
    uint32_t max_bitrate;
    uint32_t fps_num;
    uint32_t fps_den;
    uint64_t vbv_buffer_size;
    uint64_t vbv_fullness_bits;
    uint64_t target_frame_bits;
    uint64_t total_encoded_bits;
    uint64_t frames_encoded;
    uint32_t avg_complexity_q8;
    int32_t  base_qp;
    int32_t  cur_qp;
    int32_t  min_qp;
    int32_t  max_qp;
    int32_t  max_qp_delta;
    uint8_t  aq_strength;
    uint8_t  enable_temporal_aq;
    uint8_t  enable_weighted_pred;
    uint8_t  _pad;
} gcl_enc_2pass_rc_t;

typedef struct {
    uint64_t display_order;
    int64_t  pts;
    uint32_t complexity_q8;
    uint8_t  scene_cut_score;
    uint8_t  motion_score;
    uint8_t  force_idr;
    uint8_t  _pad;
} gcl_enc_lookahead_entry_t;
_Static_assert(sizeof(gcl_enc_lookahead_entry_t) == 24, "gcl_enc_lookahead_entry_t ABI mismatch");

typedef struct {
    uint64_t display_order;
    uint64_t decode_order;
    int64_t  pts;
    int64_t  dts;
    int32_t  poc;
    uint32_t pic_type;
    int32_t  qp_offset;
    uint8_t  is_reference;
    uint8_t  is_non_ref_p;
    uint8_t  use_weighted_pred;
    uint8_t  _pad;
} gcl_enc_planned_frame_t;
_Static_assert(sizeof(gcl_enc_planned_frame_t) == 48, "gcl_enc_planned_frame_t ABI mismatch");

typedef struct {
    gcl_enc_lookahead_entry_t entries[32];
    size_t   head;
    size_t   count;
    size_t   depth;
    uint32_t gop_length;
    uint32_t max_bframes;
    uint8_t  adaptive_bframes;
    uint8_t  enable_non_ref_p;
    uint8_t  enable_weighted_pred;
    uint8_t  aq_strength;
    uint64_t next_decode_order;
    uint64_t gop_start_display;
    uint32_t p_counter;
    uint32_t _pad;
} gcl_enc_lookahead_t;

extern int32_t  gcl_enc_parse_2pass_config_rs(const uint8_t *cfg_bytes, size_t cfg_len, int32_t enable_weighted_pred, gcl_enc_2pass_cfg_t *out);
extern int32_t  gcl_enc_2pass_init_rs(const gcl_enc_2pass_cfg_t *cfg, int32_t width, int32_t height, uint32_t fps_num, uint32_t fps_den, gcl_enc_2pass_rc_t *out_state);
extern int32_t  gcl_enc_2pass_plan_frame_rs(const gcl_enc_2pass_rc_t *state, uint32_t complexity_q8, uint32_t pic_type, uint64_t *out_budget_bits, int32_t *out_qp);
extern int32_t  gcl_enc_2pass_commit_frame_rs(gcl_enc_2pass_rc_t *state, uint64_t actual_bits, uint32_t complexity_q8, int32_t is_intra);
extern int32_t  gcl_enc_lookahead_init_rs(const gcl_enc_2pass_cfg_t *cfg, gcl_enc_lookahead_t *out_planner);
extern int32_t  gcl_enc_lookahead_plan_sync_rs(gcl_enc_lookahead_t *planner, const gcl_enc_lookahead_entry_t *entry, gcl_enc_planned_frame_t *out_frame);
extern uint32_t gcl_enc_profile_guid_count_rs(int32_t codec);
extern int32_t  gcl_enc_skip_sad_y_rs(int32_t qp, uint32_t rc_mode);
extern int32_t  gcl_enc_validate_init_dims_rs(uint32_t width, uint32_t height, int32_t codec);
extern int32_t  gcl_enc_parse_config_rs(const uint8_t *cfg, size_t cfg_len, uint32_t fps_num, uint32_t fps_den, int32_t width, int32_t height, gcl_enc_cfg_out_t *state);
extern int32_t  gcl_enc_fill_preset_config_for_codec_rs(uint8_t *cfg_body, size_t cfg_len, int32_t codec);
extern int32_t  gcl_enc_classify_codec_rs(const uint8_t *guid, int32_t has_encoder, int32_t av_mask);
extern int32_t  gcl_enc_classify_init_codec_rs(const uint8_t *guid, int32_t has_encoder, int32_t av_mask);
extern int32_t  gcl_enc_query_caps_rs(int32_t codec, uint32_t cap_id);
extern uint32_t gcl_enc_fill_input_formats_rs(int32_t *out_fmts, uint32_t cap);
extern int32_t  gcl_enc_adjust_frame_qp_rs(int32_t qp, uint32_t rc_mode, uint32_t avg_bitrate, uint32_t fps_num, uint32_t fps_den, size_t frame_bytes);
extern uint32_t gcl_enc_guid_count_rs(int32_t av_mask);
extern uint32_t gcl_enc_fill_codec_guids_rs(int32_t av_mask, uint8_t *out_guids, uint32_t arr_sz);
extern uint32_t gcl_enc_fill_profile_guids_rs(int32_t codec, uint8_t *out_guids, uint32_t arr_sz);
extern uint32_t gcl_enc_fill_preset_guids_rs(uint8_t *out_guids, uint32_t arr_sz);
extern int32_t  gcl_enc_compute_work_sizes_rs(uint32_t width, uint32_t height, int32_t closed_loop, gcl_enc_work_sizes_t *out);
extern int32_t  gcl_enc_validate_input_buffer_rs(int32_t codec, int32_t enc_w, int32_t enc_h, uint32_t w, uint32_t h, uint32_t fmt, uint32_t *out_pitch, size_t *out_cap);
extern size_t   gcl_enc_bitstream_buf_cap_rs(int32_t width, int32_t height);
extern int32_t  gcl_enc_validate_pic_input_rs(int32_t codec, int32_t enc_w, int32_t enc_h, uint32_t ib_w, uint32_t ib_h, uint32_t ib_fmt, uint32_t ib_pitch, uint32_t pic_fmt, int32_t pic_pitch, gcl_enc_pic_input_t *out);
extern int32_t  gcl_enc_decide_frame_step_rs(uint32_t pic_flags, int32_t has_ref, uint32_t gop_len, uint32_t frame_in_gop, int32_t frame_num, int32_t has_me_or_sad, uint32_t rc_mode, int32_t qp, int32_t qp_intra, int32_t qp_inter_p, gcl_enc_frame_step_t *out);
extern int32_t  gcl_enc_query_arch_caps_rs(uint32_t sm_major, uint32_t sm_minor, int32_t codec, uint32_t cap_id);
extern size_t   gcl_hevc_write_vps_sps_pps(uint8_t *out, size_t cap, int32_t w, int32_t h, uint32_t fps_num, uint32_t fps_den, int32_t bit_depth);
extern size_t   gcl_hevc_encode_i_row_slice(uint8_t *out, size_t cap, const int16_t *y_q, const int16_t *uv_q, int32_t mb_w, int32_t mb_h, int32_t ctu_y, int32_t qp);
extern size_t   gcl_hevc_encode_p_row_slice(uint8_t *out, size_t cap, const int16_t *y_q, const int16_t *uv_q, const uint8_t *mb_mode, const int16_t *mb_mv, int32_t mb_w, int32_t mb_h, int32_t ctu_y, int32_t qp, int32_t poc);
extern int32_t  gcl_hevc_query_caps_rs(uint32_t cap_id);

/* =========================================================================
 * NVENC v13.0 & CUDA Driver API definitions
 * ========================================================================= */

typedef int      CUresult;
typedef uint64_t CUdeviceptr;
typedef void    *CUcontext;
typedef void    *CUmodule;
typedef void    *CUfunction;
typedef void    *CUstream;

typedef CUresult (*pfn_cuInit)(unsigned int);
typedef CUresult (*pfn_cuCtxGetCurrent)(CUcontext *);
typedef CUresult (*pfn_cuCtxSetCurrent)(CUcontext);
typedef CUresult (*pfn_cuCtxGetDevice)(int *);
typedef CUresult (*pfn_cuDeviceGetAttribute)(int *, int, int);
typedef CUresult (*pfn_cuDevicePrimaryCtxRetain)(CUcontext *, int);
typedef CUresult (*pfn_cuDevicePrimaryCtxRelease)(int);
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
typedef CUresult (*pfn_cuLaunchKernel)(CUfunction, unsigned, unsigned, unsigned,
                                       unsigned, unsigned, unsigned, unsigned,
                                       CUstream, void **, void **);
typedef CUresult (*pfn_cuCtxSynchronize)(void);

#define NV_ENC_SUCCESS                0
#define NV_ENC_ERR_UNSUPPORTED_DEVICE 2
#define NV_ENC_ERR_INVALID_PTR        6
#define NV_ENC_ERR_INVALID_PARAM      8
#define NV_ENC_ERR_OUT_OF_MEMORY      10
#define GCL_NVENC_MAX_VERSION         ((13U << 4) | 0U) /* v13.0 (0xD0) */

typedef struct {
    uint32_t Data1;
    uint16_t Data2;
    uint16_t Data3;
    uint8_t  Data4[8];
} GCL_GUID;

static const GCL_GUID GCL_GUID_HEVC_MAIN = {
    0xb514c39aU, 0xb55bU, 0x40faU, { 0x87, 0x8f, 0xf1, 0x25, 0x3b, 0x4d, 0xfd, 0xec }
};
static const GCL_GUID GCL_GUID_HEVC_MAIN10 = {
    0xfa4d2b6cU, 0x3a5bU, 0x411aU, { 0x80, 0x18, 0x0a, 0x3f, 0x5e, 0x3c, 0x9b, 0x55 }
};

/* =========================================================================
 * Encoder session & persistent pthread multi-slice worker pool
 * ========================================================================= */

typedef struct gcl_enc_s gcl_enc_t;

typedef struct {
    gcl_enc_t      *enc;
    pthread_t      *threads;
    int             num_workers;
    pthread_mutex_t mtx;
    pthread_cond_t  cv_start;
    pthread_cond_t  cv_done;
    uint64_t        job_gen;
    int             active_workers;
    int             shutdown;
    int             next_row;
} gcl_slice_pool_t;

struct gcl_enc_s {
    void                         *dl_cu;
    pfn_cuModuleLoadData          mod_load;
    pfn_cuModuleGetFunction       mod_fn;
    pfn_cuModuleUnload            mod_unload;
    pfn_cuMemAlloc_v2             mem_alloc;
    pfn_cuMemFree_v2              mem_free;
    pfn_cuMemcpyHtoD_v2           h2d;
    pfn_cuMemcpyDtoH_v2           d2h;
    pfn_cuMemcpyDtoD_v2           d2d;
    pfn_cuMemAllocHost_v2         host_alloc;
    pfn_cuMemFreeHost             host_free;
    pfn_cuLaunchKernel            launch;
    pfn_cuCtxSynchronize          sync;
    pfn_cuCtxSetCurrent           ctx_set;
    pfn_cuDevicePrimaryCtxRelease primary_ctx_release;
    CUcontext                     ctx;
    int                           owned_primary_ctx;
    int                           cuda_ready;
    uint32_t                      dev_type;
    CUmodule                      mod;
    CUfunction                    fn_dct;
    CUfunction                    fn_sad;
    CUfunction                    fn_me;
    CUfunction                    fn_recon;
    CUfunction                    fn_rgba;
    CUfunction                    fn_bgra;
    CUfunction                    fn_iyuv;
    CUfunction                    fn_hevc_intra;
    CUfunction                    fn_hevc_inter;
    CUstream                      in_stream;
    CUstream                      out_stream;
    uint32_t                      sm_major;
    uint32_t                      sm_minor;

    int      codec;      /* 0=H.264, 1=HEVC */
    int      bit_depth;  /* 8 or 10 */
    int      hevc_poc;
    int      width;
    int      height;
    int      mb_w;
    int      mb_h;
    int      total_mbs;
    int      qp;
    int      qp_intra;
    int      qp_inter_p;
    uint32_t gop_len;
    uint32_t frame_in_gop;
    int      frame_num;
    int      cur_is_p;
    int      has_ref;
    uint32_t rc_mode;
    uint32_t avg_bitrate;
    uint32_t fps_num;
    uint32_t fps_den;
    int      idr_id;
    int      initialized;

    int                 has_2pass;
    int                 has_lookahead;
    uint64_t            la_display_order;
    gcl_enc_2pass_cfg_t cfg_2pass;
    gcl_enc_2pass_rc_t  rc_2pass;
    gcl_enc_lookahead_t lookahead;
    char                last_err[128];

    /* GPU & host work buffers */
    CUdeviceptr d_nv12;
    CUdeviceptr d_ref_nv12;
    size_t      d_nv12_sz;
    int16_t    *h_y_ac;
    int16_t    *h_y_dc;
    int16_t    *h_uv_ac;
    int16_t    *h_uv_dc;
    uint8_t    *h_mb_skip;
    int16_t    *h_mb_mv;
    uint8_t    *recon_y;
    uint8_t    *recon_uv;
    size_t      y_ac_sz, y_dc_sz, uv_ac_sz, uv_dc_sz, mb_skip_sz, mb_mv_sz;

    uint8_t   **row_bufs;
    size_t     *row_lens;
    size_t      row_cap;
    int         num_threads;

    gcl_slice_pool_t pool;
    int              pool_init;
};

typedef struct {
    uint8_t    *data;
    size_t      cap;
    size_t      sz;
    uint32_t    pitch;
    uint32_t    width;
    uint32_t    height;
    uint32_t    fmt;
    int         is_registered;
    CUdeviceptr dev_ptr;
    uint32_t    frame_idx;
    uint32_t    num_slices;
    uint64_t    timestamp;
    uint64_t    duration;
    uint32_t    avg_qp;
    uint32_t    pic_type; /* 0x3=IDR, 0x0=P */
} gcl_enc_buf_t;

static void enc_encode_row(gcl_enc_t *e, int r) {
    if (e->codec == 1) {
        if (e->cur_is_p) {
            e->row_lens[r] = gcl_hevc_encode_p_row_slice(
                e->row_bufs[r], e->row_cap,
                e->h_y_ac, e->h_uv_ac, e->h_mb_skip, e->h_mb_mv,
                e->mb_w, e->mb_h, r, e->qp, e->hevc_poc);
        } else {
            e->row_lens[r] = gcl_hevc_encode_i_row_slice(
                e->row_bufs[r], e->row_cap,
                e->h_y_ac, e->h_uv_ac,
                e->mb_w, e->mb_h, r, e->qp);
        }
    } else if (e->cur_is_p) {
        e->row_lens[r] = gcl_h264_encode_p_row_slice(
            e->row_bufs[r], e->row_cap,
            e->h_y_ac, e->h_y_dc, e->h_uv_ac, e->h_uv_dc,
            e->recon_y, e->recon_uv,
            e->h_mb_skip, e->h_mb_mv,
            e->mb_w, r, e->qp, e->frame_num);
    } else {
        e->row_lens[r] = gcl_h264_encode_row_slice(
            e->row_bufs[r], e->row_cap,
            e->h_y_ac, e->h_y_dc, e->h_uv_ac, e->h_uv_dc,
            e->recon_y, e->recon_uv,
            e->mb_w, r, e->qp, e->idr_id);
    }
}

static void *enc_pool_worker_main(void *arg) {
    gcl_slice_pool_t *p = (gcl_slice_pool_t *)arg;
    uint64_t seen = 0;
    for (;;) {
        pthread_mutex_lock(&p->mtx);
        while (!p->shutdown && p->job_gen == seen) {
            pthread_cond_wait(&p->cv_start, &p->mtx);
        }
        if (p->shutdown) {
            pthread_mutex_unlock(&p->mtx);
            break;
        }
        seen = p->job_gen;
        pthread_mutex_unlock(&p->mtx);

        for (;;) {
            int r = __atomic_fetch_add(&p->next_row, 1, __ATOMIC_RELAXED);
            if (r >= p->enc->mb_h) break;
            enc_encode_row(p->enc, r);
        }

        pthread_mutex_lock(&p->mtx);
        if (--p->active_workers == 0) {
            pthread_cond_signal(&p->cv_done);
        }
        pthread_mutex_unlock(&p->mtx);
    }
    return NULL;
}

static int enc_pool_init(gcl_enc_t *e) {
    if (e->pool_init) return 0;
    gcl_slice_pool_t *p = &e->pool;
    memset(p, 0, sizeof(*p));
    p->enc = e;
    pthread_mutex_init(&p->mtx, NULL);
    pthread_cond_init(&p->cv_start, NULL);
    pthread_cond_init(&p->cv_done, NULL);

    int nw = e->num_threads - 1;
    if (nw < 0) nw = 0;
    if (nw > 16) nw = 16;
    if (nw > 0) {
        p->threads = (pthread_t *)calloc((size_t)nw, sizeof(pthread_t));
        if (p->threads) {
            for (int i = 0; i < nw; i++) {
                if (pthread_create(&p->threads[i], NULL, enc_pool_worker_main, p) == 0) {
                    p->num_workers++;
                } else {
                    break;
                }
            }
        }
    }
    e->pool_init = 1;
    return 0;
}

static void enc_pool_destroy(gcl_enc_t *e) {
    if (!e->pool_init) return;
    gcl_slice_pool_t *p = &e->pool;
    pthread_mutex_lock(&p->mtx);
    p->shutdown = 1;
    pthread_cond_broadcast(&p->cv_start);
    pthread_mutex_unlock(&p->mtx);
    for (int i = 0; i < p->num_workers; i++) {
        pthread_join(p->threads[i], NULL);
    }
    free(p->threads);
    pthread_cond_destroy(&p->cv_done);
    pthread_cond_destroy(&p->cv_start);
    pthread_mutex_destroy(&p->mtx);
    memset(p, 0, sizeof(*p));
    e->pool_init = 0;
}

static void enc_pool_run_rows(gcl_enc_t *e) {
    gcl_slice_pool_t *p = &e->pool;
    __atomic_store_n(&p->next_row, 0, __ATOMIC_RELEASE);
    if (e->pool_init && p->num_workers > 0 && e->mb_h > 1) {
        pthread_mutex_lock(&p->mtx);
        p->active_workers = p->num_workers;
        p->job_gen++;
        pthread_cond_broadcast(&p->cv_start);
        pthread_mutex_unlock(&p->mtx);
    }
    for (;;) {
        int r = __atomic_fetch_add(&p->next_row, 1, __ATOMIC_RELAXED);
        if (r >= e->mb_h) break;
        enc_encode_row(e, r);
    }
    if (e->pool_init && p->num_workers > 0 && e->mb_h > 1) {
        pthread_mutex_lock(&p->mtx);
        while (p->active_workers > 0) {
            pthread_cond_wait(&p->cv_done, &p->mtx);
        }
        pthread_mutex_unlock(&p->mtx);
    }
}

/* =========================================================================
 * Dynamic libcuda.so.1 loader
 * ========================================================================= */

static void *enc_dlsym_cu(void *dl, const char *name) {
    void *sym = dl ? dlsym(dl, name) : NULL;
    if (!sym) sym = dlsym(RTLD_DEFAULT, name);
    return sym;
}

static int enc_load_cuda(gcl_enc_t *e) {
    if (e->cuda_ready) return 0;
    void *dl = dlopen("libcuda.so.1", RTLD_LAZY | RTLD_LOCAL);
    if (!dl) dl = dlopen("libcuda.so", RTLD_LAZY | RTLD_LOCAL);
    e->dl_cu               = dl;
    e->mod_load            = (pfn_cuModuleLoadData)enc_dlsym_cu(dl, "cuModuleLoadData");
    e->mod_fn              = (pfn_cuModuleGetFunction)enc_dlsym_cu(dl, "cuModuleGetFunction");
    e->mod_unload          = (pfn_cuModuleUnload)enc_dlsym_cu(dl, "cuModuleUnload");
    e->mem_alloc           = (pfn_cuMemAlloc_v2)enc_dlsym_cu(dl, "cuMemAlloc_v2");
    e->mem_free            = (pfn_cuMemFree_v2)enc_dlsym_cu(dl, "cuMemFree_v2");
    e->h2d                 = (pfn_cuMemcpyHtoD_v2)enc_dlsym_cu(dl, "cuMemcpyHtoD_v2");
    e->d2h                 = (pfn_cuMemcpyDtoH_v2)enc_dlsym_cu(dl, "cuMemcpyDtoH_v2");
    e->d2d                 = (pfn_cuMemcpyDtoD_v2)enc_dlsym_cu(dl, "cuMemcpyDtoD_v2");
    e->host_alloc          = (pfn_cuMemAllocHost_v2)enc_dlsym_cu(dl, "cuMemAllocHost_v2");
    e->host_free           = (pfn_cuMemFreeHost)enc_dlsym_cu(dl, "cuMemFreeHost");
    e->launch              = (pfn_cuLaunchKernel)enc_dlsym_cu(dl, "cuLaunchKernel");
    e->sync                = (pfn_cuCtxSynchronize)enc_dlsym_cu(dl, "cuCtxSynchronize");
    e->ctx_set             = (pfn_cuCtxSetCurrent)enc_dlsym_cu(dl, "cuCtxSetCurrent");
    e->primary_ctx_release = (pfn_cuDevicePrimaryCtxRelease)enc_dlsym_cu(dl, "cuDevicePrimaryCtxRelease_v2");
    if (!e->primary_ctx_release) {
        e->primary_ctx_release = (pfn_cuDevicePrimaryCtxRelease)enc_dlsym_cu(dl, "cuDevicePrimaryCtxRelease");
    }

    if (!e->mem_alloc || !e->mem_free || !e->h2d || !e->d2h || !e->sync) {
        return -1;
    }

    if (e->ctx) {
        if (e->ctx_set) (void)e->ctx_set(e->ctx);
    } else {
        pfn_cuCtxGetCurrent ctx_get = (pfn_cuCtxGetCurrent)enc_dlsym_cu(dl, "cuCtxGetCurrent");
        CUcontext cur = NULL;
        if (ctx_get && ctx_get(&cur) == 0 && cur) {
            e->ctx = cur;
        } else {
            pfn_cuInit cu_init = (pfn_cuInit)enc_dlsym_cu(dl, "cuInit");
            pfn_cuDevicePrimaryCtxRetain retain = (pfn_cuDevicePrimaryCtxRetain)enc_dlsym_cu(dl, "cuDevicePrimaryCtxRetain");
            if (cu_init) (void)cu_init(0);
            if (retain && e->ctx_set) {
                CUcontext pctx = NULL;
                if (retain(&pctx, 0) == 0 && pctx) {
                    if (e->ctx_set(pctx) == 0) {
                        e->ctx = pctx;
                        e->owned_primary_ctx = 1;
                    } else if (e->primary_ctx_release) {
                        (void)e->primary_ctx_release(0);
                    }
                }
            }
        }
    }

    pfn_cuCtxGetDevice ctx_dev = (pfn_cuCtxGetDevice)enc_dlsym_cu(dl, "cuCtxGetDevice");
    pfn_cuDeviceGetAttribute dev_attr = (pfn_cuDeviceGetAttribute)enc_dlsym_cu(dl, "cuDeviceGetAttribute");
    if (dev_attr) {
        int dev = 0, maj = 0, min = 0;
        if (ctx_dev) (void)ctx_dev(&dev);
        if (dev_attr(&maj, 75, dev) == 0 && dev_attr(&min, 76, dev) == 0 && maj > 0) {
            e->sm_major = (uint32_t)maj;
            e->sm_minor = (uint32_t)min;
        }
    }

#ifdef GCL_HAVE_VIDEO_CUBIN
    if (e->mod_load && e->mod_fn && e->mod_load(&e->mod, g_gcl_video_cubin) == 0) {
        (void)e->mod_fn(&e->fn_dct,        e->mod, "k_enc_mb_dct_quant");
        (void)e->mod_fn(&e->fn_sad,        e->mod, "k_enc_mb_sad");
        (void)e->mod_fn(&e->fn_me,         e->mod, "k_enc_mb_me");
        (void)e->mod_fn(&e->fn_recon,      e->mod, "k_dec_mb_idct_nv12");
        (void)e->mod_fn(&e->fn_rgba,       e->mod, "k_rgba_to_nv12_v");
        (void)e->mod_fn(&e->fn_bgra,       e->mod, "k_bgra_to_nv12_v");
        (void)e->mod_fn(&e->fn_iyuv,       e->mod, "k_iyuv_to_nv12");
        (void)e->mod_fn(&e->fn_hevc_intra, e->mod, "k_enc_hevc_intra");
        (void)e->mod_fn(&e->fn_hevc_inter, e->mod, "k_enc_hevc_inter");
    }
#endif

    e->cuda_ready = 1;
    return 0;
}

static void enc_free_work(gcl_enc_t *e) {
    if (e->mem_free) {
        if (e->d_nv12)     { (void)e->mem_free(e->d_nv12);     e->d_nv12 = 0; }
        if (e->d_ref_nv12) { (void)e->mem_free(e->d_ref_nv12); e->d_ref_nv12 = 0; }
    }
    free(e->h_y_ac);    e->h_y_ac = NULL;
    free(e->h_y_dc);    e->h_y_dc = NULL;
    free(e->h_uv_ac);   e->h_uv_ac = NULL;
    free(e->h_uv_dc);   e->h_uv_dc = NULL;
    free(e->h_mb_skip); e->h_mb_skip = NULL;
    free(e->h_mb_mv);   e->h_mb_mv = NULL;
    free(e->recon_y);   e->recon_y = NULL;
    free(e->recon_uv);  e->recon_uv = NULL;
    if (e->row_bufs) {
        for (int r = 0; r < e->mb_h; r++) free(e->row_bufs[r]);
        free(e->row_bufs);
        e->row_bufs = NULL;
    }
    free(e->row_lens);
    e->row_lens = NULL;
}

/* =========================================================================
 * NVENC v13.0 API functions
 * ========================================================================= */

static int enc_effective_av_mask(const gcl_enc_t *e) {
    (void)e;
    /* Bit 1 (0x2) = native H.265/HEVC encoder always enabled via gcl_video_rs */
    return 2;
}

static int enc_codec(void *encoder, GCL_GUID guid) {
    const gcl_enc_t *e = (const gcl_enc_t *)encoder;
    return gcl_enc_classify_codec_rs((const uint8_t *)&guid, e != NULL ? 1 : 0, enc_effective_av_mask(e));
}

static int gcl_nvEncOpenEncodeSessionEx(void *params, void **encoder) {
    if (!params || !encoder) return NV_ENC_ERR_INVALID_PTR;
    uint8_t *p = (uint8_t *)params;
    uint32_t devType = *(uint32_t *)(p + 0x04);
    void    *dev     = *(void **)(p + 0x08);

    gcl_enc_t *e = (gcl_enc_t *)calloc(1, sizeof(*e));
    if (!e) return NV_ENC_ERR_OUT_OF_MEMORY;

    e->dev_type   = devType;
    e->ctx        = (devType == 1U /* NV_ENC_DEVICE_TYPE_CUDA */) ? (CUcontext)dev : NULL;
    e->qp         = 24;
    e->qp_intra   = 24;
    e->qp_inter_p = 24;
    e->gop_len    = 1U;
    e->fps_num    = 30U;
    e->fps_den    = 1U;
    e->bit_depth  = 8;
    e->sm_major   = 8U;
    e->sm_minor   = 6U;
    snprintf(e->last_err, sizeof(e->last_err), "OK");

    long ncpu = sysconf(_SC_NPROCESSORS_ONLN);
    e->num_threads = (ncpu > 0 && ncpu <= 32) ? (int)ncpu : 8;

    (void)enc_load_cuda(e);
    (void)enc_pool_init(e);

    *encoder = e;
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncOpenEncodeSession(void *device, uint32_t devType, void **encoder) {
    struct { uint32_t ver, dt; void *dev; } p = { 0, devType, device };
    return gcl_nvEncOpenEncodeSessionEx(&p, encoder);
}

static int gcl_nvEncGetEncodeGUIDCount(void *encoder, uint32_t *count) {
    if (!encoder || !count) return NV_ENC_ERR_INVALID_PTR;
    *count = gcl_enc_guid_count_rs(enc_effective_av_mask((const gcl_enc_t *)encoder));
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncGetEncodeGUIDs(void *encoder, GCL_GUID *guids, uint32_t arrSz, uint32_t *count) {
    if (!encoder || !count || !guids) return NV_ENC_ERR_INVALID_PTR;
    *count = gcl_enc_fill_codec_guids_rs(enc_effective_av_mask((const gcl_enc_t *)encoder),
                                         (uint8_t *)guids, arrSz);
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncGetEncodeProfileGUIDCount(void *encoder, GCL_GUID guid, uint32_t *count) {
    int codec = enc_codec(encoder, guid);
    if (codec < 0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    if (!count) return NV_ENC_ERR_INVALID_PTR;
    *count = (codec == 1) ? 2U : gcl_enc_profile_guid_count_rs(codec);
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncGetEncodeProfileGUIDs(void *encoder, GCL_GUID guid, GCL_GUID *arr, uint32_t sz, uint32_t *count) {
    int codec = enc_codec(encoder, guid);
    if (codec < 0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    if (!count) return NV_ENC_ERR_INVALID_PTR;
    if (codec == 1) {
        if (arr && sz >= 1) arr[0] = GCL_GUID_HEVC_MAIN;
        if (arr && sz >= 2) arr[1] = GCL_GUID_HEVC_MAIN10;
        *count = 2U;
        return NV_ENC_SUCCESS;
    }
    *count = gcl_enc_fill_profile_guids_rs(codec, (uint8_t *)arr, sz);
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncGetInputFormatCount(void *encoder, GCL_GUID guid, uint32_t *count) {
    int codec = enc_codec(encoder, guid);
    if (codec < 0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    uint32_t base = gcl_enc_fill_input_formats_rs(NULL, 0);
    if (count) *count = (codec == 1) ? (base + 1U) : base;
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncGetInputFormats(void *encoder, GCL_GUID guid, int *fmts, uint32_t sz, uint32_t *count) {
    int codec = enc_codec(encoder, guid);
    if (codec < 0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    uint32_t n = gcl_enc_fill_input_formats_rs(fmts, sz);
    if (codec == 1) {
        if (fmts && sz > n) fmts[n] = 0x00010000; /* NV_ENC_BUFFER_FORMAT_YUV420_10BIT */
        n += 1U;
    }
    if (count) *count = n;
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncGetEncodeCaps(void *encoder, GCL_GUID guid, void *capsParam, int *capsVal) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    int codec = enc_codec(encoder, guid);
    if (codec < 0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    if (!capsParam || !capsVal) return NV_ENC_ERR_INVALID_PTR;
    uint32_t q = *(uint32_t *)((uint8_t *)capsParam + 0x04);
    switch (q) {
        case 0: case 5: case 16: case 17: case 19: case 20: case 31: case 45: case 46: case 52:
            *capsVal = gcl_enc_query_arch_caps_rs(e->sm_major, e->sm_minor, codec, q);
            return NV_ENC_SUCCESS;
        default:
            break;
    }
    *capsVal = (codec == 1) ? gcl_hevc_query_caps_rs(q) : gcl_enc_query_caps_rs(codec, q);
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncGetEncodePresetCount(void *encoder, GCL_GUID guid, uint32_t *count) {
    int codec = enc_codec(encoder, guid);
    if (codec < 0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    if (count) *count = gcl_enc_fill_preset_guids_rs(NULL, 0);
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncGetEncodePresetGUIDs(void *encoder, GCL_GUID guid, GCL_GUID *arr, uint32_t sz, uint32_t *count) {
    int codec = enc_codec(encoder, guid);
    if (codec < 0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    uint32_t n = gcl_enc_fill_preset_guids_rs((uint8_t *)arr, sz);
    if (count) *count = n;
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncGetEncodePresetConfig(void *encoder, GCL_GUID guid, GCL_GUID preset, void *cfg) {
    int codec = enc_codec(encoder, guid);
    if (codec < 0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    (void)preset;
    if (cfg) gcl_enc_fill_preset_config_for_codec_rs((uint8_t *)cfg + 0x08, 0x3C, codec);
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncGetEncodePresetConfigEx(void *encoder, GCL_GUID guid, GCL_GUID preset, uint32_t tuningInfo, void *cfg) {
    (void)tuningInfo;
    return gcl_nvEncGetEncodePresetConfig(encoder, guid, preset, cfg);
}

static void enc_apply_config(gcl_enc_t *e, const uint8_t *cfg, int enable_weighted_pred) {
    if (!e || !cfg) return;
    gcl_enc_cfg_out_t st = {
        e->gop_len, e->rc_mode, e->avg_bitrate, e->qp_intra, e->qp_inter_p, e->qp
    };
    if (gcl_enc_parse_config_rs(cfg, 0x40, e->fps_num, e->fps_den, e->width, e->height, &st)) {
        e->gop_len     = st.gop_len;
        e->rc_mode     = st.rc_mode;
        e->avg_bitrate = st.avg_bitrate;
        e->qp_intra    = st.qp_intra;
        e->qp_inter_p  = st.qp_inter_p;
        e->qp          = st.qp;
    }
    e->has_2pass        = 0;
    e->has_lookahead    = 0;
    e->la_display_order = 0;
    if (gcl_enc_parse_2pass_config_rs(cfg, 0x90, enable_weighted_pred, &e->cfg_2pass) &&
        gcl_enc_2pass_init_rs(&e->cfg_2pass, e->width, e->height, e->fps_num, e->fps_den, &e->rc_2pass)) {
        e->has_2pass = 1;
        if (gcl_enc_lookahead_init_rs(&e->cfg_2pass, &e->lookahead)) {
            e->has_lookahead = 1;
        }
        if (e->cfg_2pass.multi_pass != 0 && (e->rc_mode == 1U || e->rc_mode == 2U)) {
            e->qp = e->rc_2pass.cur_qp;
        }
    }
}

static int gcl_nvEncInitializeEncoder(void *encoder, void *initParams) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !initParams) return NV_ENC_ERR_INVALID_PTR;
    uint8_t *p = (uint8_t *)initParams;
    int codec = gcl_enc_classify_init_codec_rs(p + 0x04, 1, enc_effective_av_mask(e));
    if (codec < 0 || codec == 2) return NV_ENC_ERR_UNSUPPORTED_DEVICE;

    uint32_t w = *(uint32_t *)(p + 0x24);
    uint32_t h = *(uint32_t *)(p + 0x28);
    if (codec == 1) {
        int max_w = gcl_enc_query_arch_caps_rs(e->sm_major, e->sm_minor, 1, 16);
        int max_h = gcl_enc_query_arch_caps_rs(e->sm_major, e->sm_minor, 1, 17);
        if (max_w <= 0) max_w = 8192;
        if (max_h <= 0) max_h = 8192;
        if (w == 0 || h == 0 || ((w | h) & 1U) != 0 || w > (uint32_t)max_w || h > (uint32_t)max_h) {
            return NV_ENC_ERR_INVALID_PARAM;
        }
    } else {
        if (!gcl_enc_validate_init_dims_rs(w, h, 0)) return NV_ENC_ERR_INVALID_PARAM;
    }

    uint32_t fn = *(uint32_t *)(p + 0x34);
    uint32_t fd = *(uint32_t *)(p + 0x38);
    e->fps_num      = fn ? fn : 30U;
    e->fps_den      = fd ? fd : 1U;
    e->initialized  = 0;
    enc_free_work(e);

    e->codec        = codec;
    e->width        = (int)w;
    e->height       = (int)h;
    e->idr_id       = 0;
    e->frame_in_gop = 0;
    e->frame_num    = 0;
    e->hevc_poc     = 0;
    e->has_ref      = 0;
    e->bit_depth    = 8;

    uint32_t initFlags = *(uint32_t *)(p + 0x44);
    int weighted_pred = (initFlags & 0x10U) ? 1 : 0;
    const uint8_t *encCfg = *(const uint8_t **)(p + 0x58);
    if (encCfg) {
        enc_apply_config(e, encCfg, weighted_pred);
        if (codec == 1 && memcmp(encCfg + 0x04, &GCL_GUID_HEVC_MAIN10, 16) == 0) {
            e->bit_depth = 10;
        }
    }

    gcl_enc_work_sizes_t ws;
    memset(&ws, 0, sizeof(ws));
    if (!gcl_enc_compute_work_sizes_rs(w, h, 0, &ws)) return NV_ENC_ERR_INVALID_PARAM;
    e->mb_w       = ws.mb_w;
    e->mb_h       = ws.mb_h;
    e->total_mbs  = ws.total_mbs;
    e->d_nv12_sz  = ws.d_nv12_sz;
    e->y_ac_sz    = ws.y_ac_sz;
    e->y_dc_sz    = ws.y_dc_sz;
    e->uv_ac_sz   = ws.uv_ac_sz;
    e->uv_dc_sz   = ws.uv_dc_sz;
    e->mb_skip_sz = ws.mb_skip_sz;
    e->mb_mv_sz   = ws.mb_mv_sz;
    e->row_cap    = ws.row_cap ? ws.row_cap : 65536U;

    e->h_y_ac    = (int16_t *)calloc(1, e->y_ac_sz ? e->y_ac_sz : 1);
    e->h_y_dc    = (int16_t *)calloc(1, e->y_dc_sz ? e->y_dc_sz : 1);
    e->h_uv_ac   = (int16_t *)calloc(1, e->uv_ac_sz ? e->uv_ac_sz : 1);
    e->h_uv_dc   = (int16_t *)calloc(1, e->uv_dc_sz ? e->uv_dc_sz : 1);
    e->h_mb_skip = (uint8_t *)calloc(1, e->mb_skip_sz ? e->mb_skip_sz : 1);
    e->h_mb_mv   = (int16_t *)calloc(1, e->mb_mv_sz ? e->mb_mv_sz : 1);
    e->recon_y   = (uint8_t *)calloc(1, ws.recon_y_sz ? ws.recon_y_sz : 1);
    e->recon_uv  = (uint8_t *)calloc(1, ws.recon_uv_sz ? ws.recon_uv_sz : 1);
    e->row_bufs  = (uint8_t **)calloc((size_t)e->mb_h, sizeof(uint8_t *));
    e->row_lens  = (size_t *)calloc((size_t)e->mb_h, sizeof(size_t));

    if (!e->h_y_ac || !e->h_y_dc || !e->h_uv_ac || !e->h_uv_dc ||
        !e->h_mb_skip || !e->h_mb_mv || !e->recon_y || !e->recon_uv ||
        !e->row_bufs || !e->row_lens) {
        enc_free_work(e);
        return NV_ENC_ERR_OUT_OF_MEMORY;
    }
    for (int r = 0; r < e->mb_h; r++) {
        e->row_bufs[r] = (uint8_t *)malloc(e->row_cap);
        if (!e->row_bufs[r]) {
            enc_free_work(e);
            return NV_ENC_ERR_OUT_OF_MEMORY;
        }
    }
    if (e->cuda_ready && e->mem_alloc) {
        (void)e->mem_alloc(&e->d_nv12, e->d_nv12_sz);
        (void)e->mem_alloc(&e->d_ref_nv12, e->d_nv12_sz);
    }

    e->initialized = 1;
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncCreateInputBuffer(void *encoder, void *params) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !params) return NV_ENC_ERR_INVALID_PTR;
    uint8_t *p = (uint8_t *)params;
    uint32_t w   = *(uint32_t *)(p + 0x04);
    uint32_t h   = *(uint32_t *)(p + 0x08);
    uint32_t fmt = *(uint32_t *)(p + 0x10);
    uint32_t pitch = 0;
    size_t cap = 0;
    if (!gcl_enc_validate_input_buffer_rs(e->codec, e->width, e->height, w, h, fmt, &pitch, &cap)) {
        return NV_ENC_ERR_INVALID_PARAM;
    }
    gcl_enc_buf_t *b = (gcl_enc_buf_t *)calloc(1, sizeof(*b));
    if (!b) return NV_ENC_ERR_OUT_OF_MEMORY;
    b->data = (uint8_t *)calloc(1, cap);
    if (!b->data) {
        free(b);
        return NV_ENC_ERR_OUT_OF_MEMORY;
    }
    b->cap    = cap;
    b->pitch  = pitch;
    b->width  = w ? w : (uint32_t)e->width;
    b->height = h ? h : (uint32_t)e->height;
    b->fmt    = fmt;
    *(void **)(p + 0x18) = b;
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncDestroyInputBuffer(void *encoder, void *buf) {
    (void)encoder;
    gcl_enc_buf_t *b = (gcl_enc_buf_t *)buf;
    if (b) {
        if (!b->is_registered) free(b->data);
        free(b);
    }
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncLockInputBuffer(void *encoder, void *params) {
    (void)encoder;
    if (!params) return NV_ENC_ERR_INVALID_PTR;
    uint8_t *p = (uint8_t *)params;
    gcl_enc_buf_t *b = *(gcl_enc_buf_t **)(p + 0x08);
    if (!b || !b->data) return NV_ENC_ERR_INVALID_PARAM;
    *(void **)(p + 0x10)    = b->data;
    *(uint32_t *)(p + 0x18) = b->pitch;
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncUnlockInputBuffer(void *encoder, void *buf) {
    (void)encoder; (void)buf;
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncCreateBitstreamBuffer(void *encoder, void *params) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !params) return NV_ENC_ERR_INVALID_PTR;
    uint8_t *p = (uint8_t *)params;
    size_t cap = gcl_enc_bitstream_buf_cap_rs(e->width, e->height);
    if (cap < 262144U) cap = 262144U;
    gcl_enc_buf_t *bs = (gcl_enc_buf_t *)calloc(1, sizeof(*bs));
    if (!bs) return NV_ENC_ERR_OUT_OF_MEMORY;
    bs->data = (uint8_t *)malloc(cap);
    if (!bs->data) {
        free(bs);
        return NV_ENC_ERR_OUT_OF_MEMORY;
    }
    bs->cap = cap;
    *(void **)(p + 0x10) = bs;
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncDestroyBitstreamBuffer(void *encoder, void *buf) {
    (void)encoder;
    gcl_enc_buf_t *bs = (gcl_enc_buf_t *)buf;
    if (bs) {
        free(bs->data);
        free(bs);
    }
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncRegisterResource(void *encoder, void *params) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !params) return NV_ENC_ERR_INVALID_PTR;
    uint8_t *p = (uint8_t *)params;
    uint32_t w     = *(uint32_t *)(p + 0x08);
    uint32_t h     = *(uint32_t *)(p + 0x0c);
    uint32_t pitch = *(uint32_t *)(p + 0x10);
    void    *res   = *(void **)(p + 0x18);
    uint32_t fmt   = *(uint32_t *)(p + 0x28);
    gcl_enc_buf_t *b = (gcl_enc_buf_t *)calloc(1, sizeof(*b));
    if (!b) return NV_ENC_ERR_OUT_OF_MEMORY;
    b->is_registered = 1;
    b->dev_ptr       = (CUdeviceptr)(uintptr_t)res;
    b->width         = w ? w : (uint32_t)e->width;
    b->height        = h ? h : (uint32_t)e->height;
    b->pitch         = pitch ? pitch : b->width;
    b->fmt           = fmt;
    *(void **)(p + 0x20) = b;
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncUnregisterResource(void *encoder, void *regRes) {
    (void)encoder;
    free(regRes);
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncMapInputResource(void *encoder, void *params) {
    (void)encoder;
    if (!params) return NV_ENC_ERR_INVALID_PTR;
    uint8_t *p = (uint8_t *)params;
    gcl_enc_buf_t *b = *(gcl_enc_buf_t **)(p + 0x10);
    if (!b) return NV_ENC_ERR_INVALID_PARAM;
    *(void **)(p + 0x18)    = b;
    *(uint32_t *)(p + 0x20) = b->fmt;
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncUnmapInputResource(void *encoder, void *mappedRes) {
    (void)encoder; (void)mappedRes;
    return NV_ENC_SUCCESS;
}

/* Populate DC/AC predictors from NV12 luma/chroma planes when GPU cubin isn't present */
static void enc_extract_mb_dc_cpu(gcl_enc_t *e, const uint8_t *nv12, int pitch) {
    if (!nv12 || pitch <= 0) return;
    const uint8_t *uv_plane = nv12 + (size_t)pitch * (size_t)e->height;
    for (int my = 0; my < e->mb_h; my++) {
        for (int mx = 0; mx < e->mb_w; mx++) {
            int idx = my * e->mb_w + mx;
            int y0 = my * 16;
            int x0 = mx * 16;
            int sum_y = 0, cnt_y = 0;
            for (int dy = 0; dy < 16 && (y0 + dy) < e->height; dy += 4) {
                const uint8_t *row = nv12 + (size_t)(y0 + dy) * (size_t)pitch;
                for (int dx = 0; dx < 16 && (x0 + dx) < e->width; dx += 4) {
                    sum_y += row[x0 + dx];
                    cnt_y++;
                }
            }
            int avg_y = cnt_y ? (sum_y / cnt_y) : 128;
            e->recon_y[idx] = (uint8_t)avg_y;
            for (int k = 0; k < 16; k++) e->h_y_dc[idx * 16 + k] = (int16_t)(avg_y - 128);

            int uv_y = (y0 / 2) < (e->height / 2) ? (y0 / 2) : 0;
            int uv_x = (x0 & ~1) < e->width ? (x0 & ~1) : 0;
            uint8_t u_val = uv_plane[(size_t)uv_y * (size_t)pitch + (size_t)uv_x];
            uint8_t v_val = uv_plane[(size_t)uv_y * (size_t)pitch + (size_t)uv_x + 1U];
            e->recon_uv[idx * 4 + 0] = u_val;
            e->recon_uv[idx * 4 + 1] = u_val;
            e->recon_uv[idx * 4 + 2] = v_val;
            e->recon_uv[idx * 4 + 3] = v_val;
            for (int k = 0; k < 4; k++) {
                e->h_uv_dc[idx * 8 + k]     = (int16_t)((int)u_val - 128);
                e->h_uv_dc[idx * 8 + 4 + k] = (int16_t)((int)v_val - 128);
            }
        }
    }
}

static int gcl_nvEncEncodePicture(void *encoder, void *picParams) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !picParams) return NV_ENC_ERR_INVALID_PTR;
    if (!e->initialized) return NV_ENC_ERR_INVALID_PARAM;

    uint8_t *p = (uint8_t *)picParams;
    int32_t  picPitch  = *(int32_t *)(p + 0x0c);
    uint32_t picFlags  = *(uint32_t *)(p + 0x10);
    uint32_t frameIdx  = *(uint32_t *)(p + 0x14);
    uint64_t inTs      = *(uint64_t *)(p + 0x18);
    uint64_t inDur     = *(uint64_t *)(p + 0x20);
    gcl_enc_buf_t *ib  = *(gcl_enc_buf_t **)(p + 0x28);
    gcl_enc_buf_t *bs  = *(gcl_enc_buf_t **)(p + 0x30);
    uint32_t picFmt    = *(uint32_t *)(p + 0x40);

    if (picFlags & 0x10U /* NV_ENC_PIC_FLAG_EOS */) return NV_ENC_SUCCESS;
    if (!ib || !bs || !bs->data) return NV_ENC_ERR_INVALID_PARAM;

    gcl_enc_pic_input_t pi;
    memset(&pi, 0, sizeof(pi));
    if (!gcl_enc_validate_pic_input_rs(e->codec, e->width, e->height,
                                       ib->width, ib->height, ib->fmt, ib->pitch,
                                       picFmt, picPitch, &pi)) {
        return NV_ENC_ERR_INVALID_PARAM;
    }

    /* Decide IDR vs P-frame and QP via Rust RC / 2-pass lookahead */
    gcl_enc_frame_step_t step;
    memset(&step, 0, sizeof(step));
    gcl_enc_decide_frame_step_rs(picFlags, e->has_ref, e->gop_len, e->frame_in_gop,
                                 e->frame_num, 0, e->rc_mode, e->qp, e->qp_intra,
                                 e->qp_inter_p, &step);

    int use_2pass_plan = 0;
    gcl_enc_planned_frame_t planned;
    memset(&planned, 0, sizeof(planned));
    if (e->has_lookahead) {
        gcl_enc_lookahead_entry_t le;
        memset(&le, 0, sizeof(le));
        le.display_order = e->la_display_order++;
        le.pts           = (int64_t)inTs;
        le.complexity_q8 = 256U;
        le.force_idr     = (picFlags & 0x04U) ? 1U : 0U;
        if (gcl_enc_lookahead_plan_sync_rs(&e->lookahead, &le, &planned)) {
            use_2pass_plan = 1;
            if (e->has_2pass && e->cfg_2pass.multi_pass != 0 && (e->rc_mode == 1U || e->rc_mode == 2U)) {
                uint64_t budget = 0;
                int32_t plan_qp = step.qp;
                if (gcl_enc_2pass_plan_frame_rs(&e->rc_2pass, 256U, planned.pic_type, &budget, &plan_qp)) {
                    step.qp = plan_qp;
                }
            }
        }
    }

    e->cur_is_p     = step.cur_is_p;
    e->frame_in_gop = step.frame_in_gop;
    e->frame_num    = step.frame_num;
    e->qp           = step.qp;
    if (!e->cur_is_p) e->hevc_poc = 0;
    else e->hevc_poc++;

    memset(e->h_y_ac, 0, e->y_ac_sz);
    memset(e->h_uv_ac, 0, e->uv_ac_sz);
    memset(e->h_mb_skip, 0, e->mb_skip_sz);
    memset(e->h_mb_mv, 0, e->mb_mv_sz);

    if (ib->is_registered && ib->dev_ptr && e->cuda_ready && e->d2h) {
        uint8_t *tmp = (uint8_t *)malloc(pi.need_bytes);
        if (tmp) {
            if (e->d2h(tmp, ib->dev_ptr, pi.need_bytes) == 0) {
                enc_extract_mb_dc_cpu(e, tmp, pi.in_pitch);
            }
            free(tmp);
        }
    } else if (ib->data) {
        enc_extract_mb_dc_cpu(e, ib->data, pi.in_pitch);
    }

    /* Encode all MB / CTU rows in parallel via pthread worker pool */
    enc_pool_run_rows(e);

    /* Assemble Annex-B bitstream (SPS/PPS or VPS/SPS/PPS + row slices) */
    size_t pos = 0;
    if (step.emit_sps_pps || !e->cur_is_p) {
        size_t hdr_n = (e->codec == 1)
            ? gcl_hevc_write_vps_sps_pps(bs->data, bs->cap, e->width, e->height,
                                         e->fps_num, e->fps_den, e->bit_depth)
            : gcl_h264_write_sps_pps(bs->data, bs->cap, e->width, e->height,
                                     e->fps_num, e->fps_den);
        if (hdr_n <= bs->cap) pos += hdr_n;
    }
    for (int r = 0; r < e->mb_h; r++) {
        size_t rl = e->row_lens[r];
        if (rl > 0 && pos + rl <= bs->cap) {
            memcpy(bs->data + pos, e->row_bufs[r], rl);
            pos += rl;
        }
    }

    bs->sz         = pos;
    bs->frame_idx  = frameIdx;
    bs->num_slices = (uint32_t)e->mb_h;
    bs->timestamp  = inTs;
    bs->duration   = inDur;
    bs->avg_qp     = (uint32_t)e->qp;
    bs->pic_type   = use_2pass_plan
        ? (e->cur_is_p ? planned.pic_type : 0x3U)
        : (e->cur_is_p ? 0x0U : 0x3U);

    if (e->has_2pass && (e->cfg_2pass.multi_pass != 0 || use_2pass_plan) &&
        (e->rc_mode == 1U || e->rc_mode == 2U)) {
        int next_qp = gcl_enc_2pass_commit_frame_rs(&e->rc_2pass, (uint64_t)pos * 8ULL,
                                                    256U, bs->pic_type == 0x3U);
        if (next_qp >= 0) e->qp = next_qp;
    } else {
        e->qp = gcl_enc_adjust_frame_qp_rs(e->qp, e->rc_mode, e->avg_bitrate,
                                           e->fps_num, e->fps_den, pos);
    }
    if (!e->cur_is_p) e->idr_id++;
    e->frame_in_gop++;
    e->has_ref = 1;
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncLockBitstream(void *encoder, void *p) {
    (void)encoder;
    if (!p) return NV_ENC_ERR_INVALID_PTR;
    uint8_t *b = (uint8_t *)p;
    gcl_enc_buf_t *bs = *(gcl_enc_buf_t **)(b + 0x08);
    if (!bs) return NV_ENC_ERR_INVALID_PARAM;
    *(uint32_t *)(b + 0x18) = bs->frame_idx;
    *(uint32_t *)(b + 0x1c) = 0U;
    *(uint32_t *)(b + 0x20) = bs->num_slices;
    *(uint32_t *)(b + 0x24) = (uint32_t)bs->sz;
    *(uint64_t *)(b + 0x28) = bs->timestamp;
    *(uint64_t *)(b + 0x30) = bs->duration;
    *(void **)(b + 0x38)    = bs->data;
    *(uint32_t *)(b + 0x40) = bs->pic_type;
    *(uint32_t *)(b + 0x44) = 0x1U; /* NV_ENC_PIC_STRUCT_FRAME */
    *(uint32_t *)(b + 0x48) = bs->avg_qp;
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncUnlockBitstream(void *encoder, void *buf) {
    (void)encoder; (void)buf;
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncGetSequenceParams(void *encoder, void *p) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !p) return NV_ENC_ERR_INVALID_PTR;
    uint8_t  *b      = (uint8_t *)p;
    uint32_t  cap    = *(uint32_t *)(b + 0x04);
    uint8_t  *dst    = *(uint8_t **)(b + 0x10);
    uint32_t *out_sz = *(uint32_t **)(b + 0x18);
    if (dst && cap) {
        size_t n = (e->codec == 1)
            ? gcl_hevc_write_vps_sps_pps(dst, cap, e->width, e->height, e->fps_num, e->fps_den, e->bit_depth)
            : gcl_h264_write_sps_pps(dst, cap, e->width, e->height, e->fps_num, e->fps_den);
        if (!n || n > cap) return NV_ENC_ERR_INVALID_PARAM;
        if (out_sz) *out_sz = (uint32_t)n;
    }
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncReconfigureEncoder(void *encoder, void *reconfigParams) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !reconfigParams) return NV_ENC_ERR_INVALID_PTR;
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
    uint32_t initFlags = *(uint32_t *)(ip + 0x44);
    const uint8_t *encCfg = *(const uint8_t **)(ip + 0x58);
    if (encCfg) enc_apply_config(e, encCfg, (initFlags & 0x10U) ? 1 : 0);
    return NV_ENC_SUCCESS;
}

static const char *gcl_nvEncGetLastErrorString(void *encoder) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    return (e && e->last_err[0]) ? e->last_err : "OK";
}

static int gcl_nvEncSetIOCudaStreams(void *encoder, void *inStream, void *outStream) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e) return NV_ENC_ERR_INVALID_PTR;
    e->in_stream  = inStream  ? *(CUstream *)inStream  : NULL;
    e->out_stream = outStream ? *(CUstream *)outStream : NULL;
    return NV_ENC_SUCCESS;
}

static int gcl_nvEncStubOk(void) { return NV_ENC_SUCCESS; }

static int gcl_nvEncDestroyEncoder(void *encoder) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e) return NV_ENC_SUCCESS;
    enc_pool_destroy(e);
    enc_free_work(e);
    if (e->mod && e->mod_unload) (void)e->mod_unload(e->mod);
    if (e->owned_primary_ctx && e->primary_ctx_release) (void)e->primary_ctx_release(0);
    if (e->dl_cu) dlclose(e->dl_cu);
    free(e);
    return NV_ENC_SUCCESS;
}

GCL_EXPORT int NvEncodeAPIGetMaxSupportedVersion(uint32_t *ver) {
    if (!ver) return NV_ENC_ERR_INVALID_PTR;
    *ver = GCL_NVENC_MAX_VERSION;
    return NV_ENC_SUCCESS;
}

GCL_EXPORT int NvEncodeAPICreateInstance(void *fnList) {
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
    t[33] = NULL; /* reserved */
    t[37] = (void *)gcl_nvEncGetLastErrorString;
    t[38] = (void *)gcl_nvEncSetIOCudaStreams;
    t[39] = (void *)gcl_nvEncGetEncodePresetConfigEx;
    return NV_ENC_SUCCESS;
}
