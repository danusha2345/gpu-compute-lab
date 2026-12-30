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

static LONG g_falcon_enc_init = 0;
static volatile int g_falcon_enc_ready = 0;
static HANDLE g_falcon_enc_handle = INVALID_HANDLE_VALUE;
static uint32_t g_falcon_enc_class = 0xC7B7U;
static int g_falcon_enc_fw_found = 0;

static int gcl_falcon_enc_validate_fw_file(const char *path) {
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

static int gcl_falcon_enc_discover_fw(void) {
    const char *env_dir = getenv("GCL6_FALCON_FW_DIR");
    char cand[MAX_PATH];
    if (env_dir && env_dir[0]) {
        snprintf(cand, sizeof(cand), "%s\\booter_load-535.113.01.bin", env_dir);
        if (gcl_falcon_enc_validate_fw_file(cand)) return 1;
        snprintf(cand, sizeof(cand), "%s/booter_load-535.113.01.bin", env_dir);
        if (gcl_falcon_enc_validate_fw_file(cand)) return 1;
    }
    const char *fixed[] = {
        "win\\gcl_kmdf\\fw\\booter_load-535.113.01.bin",
        "E:\\gpu-compute-lab\\win\\gcl_kmdf\\fw\\booter_load-535.113.01.bin",
        "/lib/firmware/nvidia/ga102/gsp/booter_load-535.113.01.bin",
        NULL
    };
    for (int i = 0; fixed[i]; ++i) {
        if (gcl_falcon_enc_validate_fw_file(fixed[i])) return 1;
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
                    if (gcl_falcon_enc_validate_fw_file(cand)) { FindClose(hf); return 1; }
                }
            } while (FindNextFileA(hf, &fd));
            FindClose(hf);
        }
    }
    return 0;
}

static int gcl_falcon_enc_probe_once(void) {
    if (InterlockedCompareExchange(&g_falcon_enc_init, 1, 0) == 0) {
        const char *env = getenv("GCL6_MEDIA_ASIC");
        if (!(env && env[0] == '0' && env[1] == '\0')) {
            g_falcon_enc_fw_found = gcl_falcon_enc_discover_fw();
            HANDLE h = CreateFileA("\\\\.\\GclKmdf0", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
            if (h == INVALID_HANDLE_VALUE) {
                h = CreateFileA("\\\\.\\GclKmdf", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
            }
            if (h != INVALID_HANDLE_VALUE) {
                uint64_t hdr[4] = { GCL6_MAGIC, GCL6_OP_MEDIA_PING, 1ULL, 0ULL };
                uint64_t rep[8] = {0};
                GCL6_REQ_PKT pkt = {0};
                pkt.hdr_ptr = (uint64_t)(uintptr_t)hdr;
                pkt.hdr_bytes = sizeof(hdr);
                pkt.rep_ptr = (uint64_t)(uintptr_t)rep;
                pkt.rep_bytes = sizeof(rep);
                DWORD ret = 0;
                if (DeviceIoControl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL) &&
                    rep[2] != 0ULL) {
                    g_falcon_enc_handle = h;
                    g_falcon_enc_class = gcl_falcon_class_for_sm_rs(8, 6, 1);
                    g_falcon_enc_ready = 1;
                } else {
                    CloseHandle(h);
                    g_falcon_enc_ready = 0;
                }
            }
            if (getenv("GCL6_VIDEO_TRACE")) {
                fprintf(stderr, "[GCL6 FALCON] NVENC probe: ready=%d fw_found=%d class=0x%x\n",
                        g_falcon_enc_ready, g_falcon_enc_fw_found, g_falcon_enc_class);
            }
        }
        InterlockedExchange(&g_falcon_enc_init, 2);
    } else {
        while (InterlockedCompareExchange(&g_falcon_enc_init, 2, 2) != 2) {
            YieldProcessor();
        }
    }
    return g_falcon_enc_ready;
}

static int gcl_falcon_enc_submit(uint32_t codec, uint32_t pic_idx, uint64_t bs_va, uint32_t bs_bytes, uint64_t surf_va) {
    if (!g_falcon_enc_ready || g_falcon_enc_handle == INVALID_HANDLE_VALUE) return 0;
    uint32_t words[32] = {0};
    size_t wc = 0;
    gcl_falcon_req_t req = {
        g_falcon_enc_class, 1U, codec, 0U, pic_idx, bs_bytes, bs_va, surf_va, 0ULL, 0U, 0U
    };
    if (gcl_falcon_build_media_submit_rs(&req, words, 32, &wc) != 0) return 0;
    if (gcl_falcon_validate_media_submit_rs(words, wc) != 0) return 0;
    uint64_t hdr[4] = { GCL6_MAGIC, GCL6_OP_MEDIA_SUBMIT, 1ULL, (uint64_t)pic_idx };
    uint64_t rep[8] = {0};
    GCL6_REQ_PKT pkt = {0};
    pkt.hdr_ptr = (uint64_t)(uintptr_t)hdr;
    pkt.hdr_bytes = sizeof(hdr);
    pkt.rep_ptr = (uint64_t)(uintptr_t)rep;
    pkt.rep_bytes = sizeof(rep);
    pkt.put_ptr = (uint64_t)(uintptr_t)words;
    pkt.put_bytes = (uint32_t)(wc * sizeof(uint32_t));
    DWORD ret = 0;
    if (!DeviceIoControl(g_falcon_enc_handle, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL)) {
        return 0;
    }
    return rep[2] != 0ULL;
}

typedef struct {
    uint32_t gop_len;
    uint32_t rc_mode;
    uint32_t avg_bitrate;
    int32_t qp_intra;
    int32_t qp_inter_p;
    int32_t qp;
} gcl_enc_cfg_out_t;
typedef char gcl_enc_cfg_out_size_check[(sizeof(gcl_enc_cfg_out_t) == 24) ? 1 : -1];

typedef struct {
    int32_t mb_w;
    int32_t mb_h;
    int32_t total_mbs;
    int32_t _pad;
    size_t d_nv12_sz;
    size_t ref_size;
    size_t recon_y_sz;
    size_t recon_uv_sz;
    size_t y_ac_sz;
    size_t y_dc_sz;
    size_t uv_ac_sz;
    size_t uv_dc_sz;
    size_t mb_skip_sz;
    size_t mb_mv_sz;
    size_t row_cap;
} gcl_enc_work_sizes_t;

typedef struct {
    uint32_t fmt;
    int32_t in_pitch;
    size_t need_bytes;
} gcl_enc_pic_input_t;

typedef struct {
    int32_t cur_is_p;
    uint32_t frame_in_gop;
    int32_t frame_num;
    int32_t qp;
    int32_t emit_sps_pps;
} gcl_enc_frame_step_t;

typedef struct {
    uint32_t multi_pass;
    uint32_t rc_mode;
    uint32_t avg_bitrate;
    uint32_t max_bitrate;
    uint32_t vbv_buffer_size;
    uint32_t vbv_initial_delay;
    uint32_t gop_length;
    int32_t frame_interval_p;
    uint16_t lookahead_depth;
    uint8_t enable_lookahead;
    uint8_t adaptive_bframes;
    uint8_t enable_spatial_aq;
    uint8_t aq_strength;
    uint8_t enable_temporal_aq;
    uint8_t enable_weighted_pred;
    uint8_t enable_non_ref_p;
    uint8_t strict_gop;
    int8_t min_qp;
    int8_t max_qp;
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
    int32_t base_qp;
    int32_t cur_qp;
    int32_t min_qp;
    int32_t max_qp;
    int32_t max_qp_delta;
    uint8_t aq_strength;
    uint8_t enable_temporal_aq;
    uint8_t enable_weighted_pred;
    uint8_t _pad;
} gcl_enc_2pass_rc_t;

typedef struct {
    uint64_t display_order;
    int64_t pts;
    uint32_t complexity_q8;
    uint8_t scene_cut_score;
    uint8_t motion_score;
    uint8_t force_idr;
    uint8_t _pad;
} gcl_enc_lookahead_entry_t;
typedef char gcl_enc_la_entry_size_check[(sizeof(gcl_enc_lookahead_entry_t) == 24) ? 1 : -1];

typedef struct {
    uint64_t display_order;
    uint64_t decode_order;
    int64_t pts;
    int64_t dts;
    int32_t poc;
    uint32_t pic_type;
    int32_t qp_offset;
    uint8_t is_reference;
    uint8_t is_non_ref_p;
    uint8_t use_weighted_pred;
    uint8_t _pad;
} gcl_enc_planned_frame_t;
typedef char gcl_enc_planned_frame_size_check[(sizeof(gcl_enc_planned_frame_t) == 48) ? 1 : -1];

typedef struct {
    gcl_enc_lookahead_entry_t entries[32];
    size_t head;
    size_t count;
    size_t depth;
    uint32_t gop_length;
    uint32_t max_bframes;
    uint8_t adaptive_bframes;
    uint8_t enable_non_ref_p;
    uint8_t enable_weighted_pred;
    uint8_t aq_strength;
    uint64_t next_decode_order;
    uint64_t gop_start_display;
    uint32_t p_counter;
    uint32_t _pad;
} gcl_enc_lookahead_t;

typedef struct {
    uint8_t preset_idx;
    uint8_t tuning_info;
    uint16_t _pad0;
    int32_t me_radius;
    int32_t me_init_step;
    uint32_t skip_scale_q8;
    int32_t qp_bias;
    uint32_t default_multipass;
    uint16_t default_lookahead;
    uint16_t _pad1;
} gcl_preset_params_t;

typedef struct {
    gcl_preset_params_t preset;
    int32_t codec;
    uint32_t gop_length;
    int32_t frame_interval_p;
    uint32_t rc_mode;
    uint32_t avg_bitrate;
    uint32_t max_bitrate;
    uint32_t multi_pass;
    int32_t const_qp_intra;
    int32_t const_qp_inter_p;
    int32_t const_qp_inter_b;
    int32_t min_qp;
    int32_t max_qp;
    uint8_t enable_spatial_aq;
    uint8_t aq_strength;
    uint8_t enable_temporal_aq;
    uint8_t enable_lookahead;
    uint16_t lookahead_depth;
    uint8_t disable_iadapt;
    uint8_t disable_badapt;
    uint8_t req_entropy_mode;
    uint8_t eff_entropy_mode;
    uint8_t h264_level;
    uint8_t _pad;
} gcl_fine_cfg_t;

typedef struct {
    int32_t force_scene_cut_idr;
    int32_t qp_offset;
    uint32_t budget_scale_q8;
    int32_t is_scene_cut;
} gcl_la_decision_t;

typedef struct {
    uint32_t complexity_hist[32];
    uint16_t skip_pct_hist[32];
    uint32_t energy_hist[32];
    uint32_t head;
    uint32_t count;
    uint16_t depth;
    uint8_t disable_iadapt;
    uint8_t pending_scene_cut_idr;
    uint32_t frames_since_idr;
    uint32_t rolling_complexity;
    uint32_t rolling_energy;
    uint32_t last_motion_ratio_q8;
    uint32_t last_avg_activity;
    int32_t last_qp_offset;
    uint32_t last_budget_scale_q8;
} gcl_la_state_t;

extern int32_t gcl_nvenc_preset_params_rs(const uint8_t *preset_guid, uint32_t tuning_info, gcl_preset_params_t *out);
extern int32_t gcl_nvenc_parse_fine_config_rs(int32_t codec, const uint8_t *preset_guid, uint32_t tuning_info, const uint8_t *cfg_bytes, size_t cfg_len, gcl_fine_cfg_t *out);
extern int32_t gcl_nvenc_fill_preset_config_ex_rs(uint8_t *cfg_body, size_t cfg_len, int32_t codec, const uint8_t *preset_guid, uint32_t tuning_info);
extern int32_t gcl_nvenc_aq_modulate_qp_rs(int32_t base_qp, int32_t enable_spatial_aq, uint32_t aq_strength, int32_t enable_temporal_aq, uint32_t avg_activity, uint32_t motion_ratio_q8, int32_t min_qp, int32_t max_qp);
extern uint32_t gcl_nvenc_aq_skip_scale_rs(int32_t enable_temporal_aq, uint32_t motion_ratio_q8);
extern int32_t gcl_nvenc_lookahead_init_rs(uint16_t depth, int32_t disable_iadapt, gcl_la_state_t *out_state);
extern int32_t gcl_nvenc_lookahead_update_rs(gcl_la_state_t *state, uint16_t skip_pct_permille, uint32_t complexity, uint32_t residual_energy, uint32_t avg_activity, int32_t is_idr, gcl_la_decision_t *out_decision);
extern int32_t gcl_nvenc_lookahead_take_idr_rs(gcl_la_state_t *state);
extern int32_t gcl_nvenc_adjust_frame_qp_fine_rs(int32_t qp, uint32_t rc_mode, uint32_t avg_bitrate, uint32_t max_bitrate, uint32_t fps_num, uint32_t fps_den, size_t frame_bytes, uint32_t budget_scale_q8, int32_t min_qp, int32_t max_qp);

extern int32_t gcl_enc_parse_2pass_config_rs(const uint8_t *cfg_bytes, size_t cfg_len, int32_t enable_weighted_pred, gcl_enc_2pass_cfg_t *out);
extern int32_t gcl_enc_2pass_init_rs(const gcl_enc_2pass_cfg_t *cfg, int32_t width, int32_t height, uint32_t fps_num, uint32_t fps_den, gcl_enc_2pass_rc_t *out_state);
extern int32_t gcl_enc_2pass_plan_frame_rs(const gcl_enc_2pass_rc_t *state, uint32_t complexity_q8, uint32_t pic_type, uint64_t *out_budget_bits, int32_t *out_qp);
extern int32_t gcl_enc_2pass_commit_frame_rs(gcl_enc_2pass_rc_t *state, uint64_t actual_bits, uint32_t complexity_q8, int32_t is_intra);
extern int32_t gcl_enc_lookahead_init_rs(const gcl_enc_2pass_cfg_t *cfg, gcl_enc_lookahead_t *out_planner);
extern int32_t gcl_enc_lookahead_plan_sync_rs(gcl_enc_lookahead_t *planner, const gcl_enc_lookahead_entry_t *entry, gcl_enc_planned_frame_t *out_frame);
extern uint32_t gcl_enc_profile_guid_count_rs(int32_t codec);

extern int32_t gcl_enc_skip_sad_y_rs(int32_t qp, uint32_t rc_mode);
extern int32_t gcl_enc_validate_init_dims_rs(uint32_t width, uint32_t height, int32_t codec);
extern int32_t gcl_enc_parse_config_rs(const uint8_t *cfg, size_t cfg_len, uint32_t fps_num, uint32_t fps_den, int32_t width, int32_t height, gcl_enc_cfg_out_t *state);
extern int32_t gcl_enc_fill_preset_config_for_codec_rs(uint8_t *cfg_body, size_t cfg_len, int32_t codec);
extern int32_t gcl_enc_classify_codec_rs(const uint8_t *guid, int32_t has_encoder, int32_t av_mask);
extern int32_t gcl_enc_classify_init_codec_rs(const uint8_t *guid, int32_t has_encoder, int32_t av_mask);
extern int32_t gcl_enc_query_caps_rs(int32_t codec, uint32_t cap_id);
extern uint32_t gcl_enc_fill_input_formats_rs(int32_t *out_fmts, uint32_t cap);
extern int32_t gcl_enc_adjust_frame_qp_rs(int32_t qp, uint32_t rc_mode, uint32_t avg_bitrate, uint32_t fps_num, uint32_t fps_den, size_t frame_bytes);
extern uint32_t gcl_enc_guid_count_rs(int32_t av_mask);
extern uint32_t gcl_enc_fill_codec_guids_rs(int32_t av_mask, uint8_t *out_guids, uint32_t arr_sz);
extern uint32_t gcl_enc_fill_profile_guids_rs(int32_t codec, uint8_t *out_guids, uint32_t arr_sz);
extern uint32_t gcl_enc_fill_preset_guids_rs(uint8_t *out_guids, uint32_t arr_sz);
extern int32_t gcl_enc_validate_cpu_init_rs(int32_t codec, uint32_t width, uint32_t height, uint32_t fps_num, uint32_t fps_den, const uint8_t *enc_cfg, size_t enc_cfg_len, const gcl_enc_cfg_out_t *state);
extern int32_t gcl_enc_compute_work_sizes_rs(uint32_t width, uint32_t height, int32_t closed_loop, gcl_enc_work_sizes_t *out);
extern int32_t gcl_enc_validate_input_buffer_rs(int32_t codec, int32_t enc_w, int32_t enc_h, uint32_t w, uint32_t h, uint32_t fmt, uint32_t *out_pitch, size_t *out_cap);
extern size_t gcl_enc_bitstream_buf_cap_rs(int32_t width, int32_t height);
extern int32_t gcl_enc_validate_pic_input_rs(int32_t codec, int32_t enc_w, int32_t enc_h, uint32_t ib_w, uint32_t ib_h, uint32_t ib_fmt, uint32_t ib_pitch, uint32_t pic_fmt, int32_t pic_pitch, gcl_enc_pic_input_t *out);
extern int32_t gcl_enc_decide_frame_step_rs(uint32_t pic_flags, int32_t has_ref, uint32_t gop_len, uint32_t frame_in_gop, int32_t frame_num, int32_t has_me_or_sad, uint32_t rc_mode, int32_t qp, int32_t qp_intra, int32_t qp_inter_p, gcl_enc_frame_step_t *out);
extern int32_t gcl_enc_query_arch_caps_rs(uint32_t sm_major, uint32_t sm_minor, int32_t codec, uint32_t cap_id);
extern size_t gcl_h264_write_sps_pps_vui(uint8_t *out, size_t cap, int32_t w, int32_t h, uint32_t fps_num, uint32_t fps_den, uint8_t full_range, uint8_t primaries, uint8_t transfer, uint8_t matrix);
extern size_t gcl_h264_write_sps_pps_cabac_vui(uint8_t *out, size_t cap, int32_t w, int32_t h, uint32_t fps_num, uint32_t fps_den, uint8_t full_range, uint8_t primaries, uint8_t transfer, uint8_t matrix);
extern size_t gcl_h264_encode_row_slice_cabac(uint8_t *out, size_t cap, int16_t *y_ac, const int16_t *y_dc, int16_t *uv_ac, const int16_t *uv_dc, uint8_t *recon_y, uint8_t *recon_uv, int32_t mb_w, int32_t mb_y, int32_t qp, int32_t idr_pic_id);
extern size_t gcl_h264_encode_p_row_slice_cabac(uint8_t *out, size_t cap, int16_t *y_ac, const int16_t *y_dc, int16_t *uv_ac, const int16_t *uv_dc, uint8_t *recon_y, uint8_t *recon_uv, const uint8_t *mb_mode, const int16_t *mb_mv, int32_t mb_w, int32_t mb_y, int32_t qp, int32_t frame_num);
extern size_t gcl_h264_encode_p_multi_row_slice_cabac(uint8_t *out, size_t cap, int16_t *y_ac, const int16_t *y_dc, int16_t *uv_ac, const int16_t *uv_dc, uint8_t *recon_y, uint8_t *recon_uv, const uint8_t *mb_mode, const int16_t *mb_mv, int32_t mb_w, int32_t mb_y_start, int32_t mb_y_end, int32_t qp, int32_t frame_num);
extern size_t gcl_hevc_write_vps_sps_pps(uint8_t *out, size_t cap, int32_t w, int32_t h, uint32_t fps_num, uint32_t fps_den, int32_t bit_depth);
extern size_t gcl_hevc_write_vps_sps_pps_vui(uint8_t *out, size_t cap, int32_t w, int32_t h, uint32_t fps_num, uint32_t fps_den, int32_t bit_depth, uint8_t full_range, uint8_t primaries, uint8_t transfer, uint8_t matrix);
extern size_t gcl_hevc_encode_i_row_slice(uint8_t *out, size_t cap, const int16_t *y_q, const int16_t *uv_q, int32_t mb_w, int32_t mb_h, int32_t ctu_y, int32_t qp);
extern size_t gcl_hevc_encode_p_row_slice(uint8_t *out, size_t cap, const int16_t *y_q, const int16_t *uv_q, const uint8_t *mb_mode, const int16_t *mb_mv, int32_t mb_w, int32_t mb_h, int32_t ctu_y, int32_t qp, int32_t poc);
extern int32_t gcl_hevc_query_caps_rs(uint32_t cap_id);
extern size_t gcl_av1_write_seq_hdr_rs(uint8_t *out, size_t cap, uint32_t width, uint32_t height, uint32_t bit_depth);
extern size_t gcl_av1_write_seq_hdr_vui_rs(uint8_t *out, size_t cap, uint32_t width, uint32_t height, uint32_t bit_depth, uint8_t full_range, uint8_t primaries, uint8_t transfer, uint8_t matrix);
extern size_t gcl_av1_encode_keyframe_rs(uint8_t *out, size_t cap, const uint8_t *y_plane, const uint8_t *uv_plane, uint32_t y_stride, uint32_t uv_stride, uint32_t width, uint32_t height, uint32_t bit_depth, uint32_t q_idx, uint16_t *recon_y, uint16_t *recon_uv);
extern size_t gcl_av1_encode_inter_frame_rs(uint8_t *out, size_t cap, const uint8_t *y_plane, const uint8_t *uv_plane, uint32_t y_stride, uint32_t uv_stride, const uint16_t *ref_y, const uint16_t *ref_uv, uint16_t *recon_y, uint16_t *recon_uv, uint32_t width, uint32_t height, uint32_t bit_depth, uint32_t q_idx);
extern uint32_t gcl_av1_plan_tiles_rs(uint32_t width, uint32_t height, uint32_t max_threads, uint32_t *out_tile_cols_log2, uint32_t *out_tile_rows_log2);
extern size_t gcl_av1_write_frame_hdr_rs(uint8_t *out, size_t cap, uint32_t width, uint32_t height, uint32_t bit_depth, uint32_t q_idx, int32_t is_keyframe, uint32_t tile_cols_log2, uint32_t tile_rows_log2, size_t *out_frame_obu_off);
extern size_t gcl_av1_write_frame_hdr_vui_rs(uint8_t *out, size_t cap, uint32_t width, uint32_t height, uint32_t bit_depth, uint32_t q_idx, int32_t is_keyframe, uint32_t tile_cols_log2, uint32_t tile_rows_log2, uint8_t full_range, uint8_t primaries, uint8_t transfer, uint8_t matrix, size_t *out_frame_obu_off);
extern size_t gcl_av1_encode_tile_rs(uint8_t *out, size_t cap, uint32_t tile_idx, uint32_t tile_cols_log2, uint32_t tile_rows_log2, const uint8_t *y_plane, const uint8_t *uv_plane, uint32_t y_stride, uint32_t uv_stride, const uint16_t *ref_y, const uint16_t *ref_uv, uint16_t *recon_y, uint16_t *recon_uv, uint32_t width, uint32_t height, uint32_t bit_depth, uint32_t q_idx, int32_t is_keyframe, uint32_t skip_scale_q8);
extern size_t gcl_av1_assemble_frame_obu_rs(uint8_t *out, size_t cap, size_t hdr_len, size_t frame_obu_off, const uint8_t *const *tile_bufs, const size_t *tile_lens, uint32_t num_tiles);
extern int32_t gcl_av1_query_caps_rs(uint32_t cap_id);

typedef struct {
    uint32_t rc_mode;
    uint32_t target_kbps;
    uint32_t max_kbps;
    uint32_t width;
    uint32_t height;
    uint32_t fps_num;
    uint32_t fps_den;
    uint32_t const_q_idx;
    uint32_t min_q_idx;
    uint32_t max_q_idx;
    int32_t  cur_q_idx;
    uint32_t _pad0;
    uint64_t target_frame_bits;
    uint64_t vbv_size_bits;
    int64_t  vbv_level_bits;
    uint64_t total_bits;
    uint64_t total_frames;
} gcl_av1_rc_t;
typedef char gcl_av1_rc_size_check[(sizeof(gcl_av1_rc_t) == 88) ? 1 : -1];

extern int32_t gcl_av1_rc_init_rs(gcl_av1_rc_t *rc, uint32_t rc_mode, uint32_t target_kbps, uint32_t max_kbps, uint32_t width, uint32_t height, uint32_t fps_num, uint32_t fps_den, uint32_t const_q_idx);
extern uint32_t gcl_av1_rc_next_q_idx_rs(const gcl_av1_rc_t *rc, int32_t is_keyframe);
extern uint32_t gcl_av1_rc_update_rs(gcl_av1_rc_t *rc, uint64_t actual_bits, int32_t is_keyframe);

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
typedef CUresult (*pfn_cuInit)(unsigned);
typedef CUresult (*pfn_cuCtxGetCurrent)(CUcontext *);
typedef CUresult (*pfn_cuDevicePrimaryCtxRetain)(CUcontext *, int);
typedef CUresult (*pfn_cuDevicePrimaryCtxRelease)(int);

#define NVENCAPI __stdcall
#define NV_ENC_SUCCESS 0
#define NV_ENC_ERR_INVALID_PARAM 8
#define NV_ENC_ERR_OUT_OF_MEMORY 10
#define NV_ENC_ERR_INVALID_PTR 6
#define NV_ENC_ERR_UNSUPPORTED_DEVICE 2
/* Max-supported version uses a packed nibble pair, unlike struct versions.
 * v13.0 (0xD0) matches Driver 621.47 / CUDA 13.5 and DaVinci Resolve Studio 21. */
#define GCL_NVENC_MAX_VERSION ((13U << 4) | 0U)

typedef struct { uint32_t Data1; uint16_t Data2, Data3; uint8_t Data4[8]; } GCL_GUID;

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

#define GCL_ALIGN256(x) (((size_t)(x) + 255u) & ~(size_t)255u)

typedef struct {
    uint32_t mb_idx;
    int16_t  y_ac[256];
    int16_t  y_dc[16];
    int16_t  uv_ac[128];
    int16_t  uv_dc[8];
} gcl_compact_mb_t;
typedef char gcl_compact_mb_size_check[(sizeof(gcl_compact_mb_t) == 820) ? 1 : -1];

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
    pfn_cuDevicePrimaryCtxRelease primary_ctx_release;
    CUcontext ctx;
    int owned_primary_ctx;
    int cuda_ready;
    uint32_t dev_type;
    CUmodule mod;
    CUfunction fn_recon;
    CUfunction fn_recon_mr;
    CUfunction fn_deblock;
    CUfunction fn_deblock_slice;
    int h264_mr_slices;
    uint8_t *mr_slice_bufs[48];
    size_t mr_slice_lens[48];
    size_t mr_slice_cap;
    CUdeviceptr d_recon;
    uint8_t *recon_y, *recon_uv;
    volatile LONG next_row;
    PTP_WORK work;
    CUfunction fn_dct;
    CUfunction fn_sad;
    CUfunction fn_me;
    CUfunction fn_compact;
    CUfunction fn_zero_u32;
    CUfunction fn_rgba;
    CUfunction fn_bgra;
    CUfunction fn_iyuv;
    CUfunction fn_hevc_intra;
    CUfunction fn_hevc_inter;
    CUfunction fn_hevc_deblock_ver;
    CUfunction fn_hevc_deblock_hor;
    CUstream in_stream;
    CUstream out_stream;
    uint32_t sm_major;
    uint32_t sm_minor;

    gcl_avenc_api av;
    int codec; /* 0=H264, 1=HEVC (GPU), 2=AV1 (native Rust) */
    int bit_depth; /* 8 or 10 */
    uint8_t vui_full_range;
    uint8_t vui_primaries;
    uint8_t vui_transfer;
    uint8_t vui_matrix;
    int hevc_poc;
    size_t hevc_ref_bytes;
    /* Native Rust AV1 encoder host buffers (double-buffered 16-bit recon + parallel tiles) */
    uint8_t  *av1_host_frame;
    size_t    av1_host_cap;
    uint16_t *av1_recon_y[2];
    uint16_t *av1_recon_uv[2];
    int       av1_ref_idx;
    uint32_t  av1_tile_cols_log2;
    uint32_t  av1_tile_rows_log2;
    uint32_t  av1_num_tiles;
    uint8_t **av1_tile_bufs;
    size_t   *av1_tile_lens;
    size_t    av1_tile_cap;
    const uint8_t  *av1_cur_y;
    const uint8_t  *av1_cur_uv;
    uint32_t        av1_cur_stride;
    const uint16_t *av1_cur_ref_y;
    const uint16_t *av1_cur_ref_uv;
    uint16_t       *av1_cur_recon_y;
    uint16_t       *av1_cur_recon_uv;
    uint32_t        av1_cur_bd;
    uint32_t        av1_cur_q_idx;
    int32_t         av1_cur_is_kf;
    uint32_t        av1_cur_skip_q8;
    int             av1_rc_ready;
    gcl_av1_rc_t    av1_rc;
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
    int has_2pass;
    int has_lookahead;
    int has_fine_cfg;
    uint8_t preset_guid[16];
    uint32_t tuning_info;
    int base_rc_qp;
    uint32_t last_budget_scale_q8;
    uint64_t rc_total_bits;
    uint64_t rc_total_frames;
    uint64_t la_display_order;
    gcl_enc_2pass_cfg_t cfg_2pass;
    gcl_enc_2pass_rc_t rc_2pass;
    gcl_enc_lookahead_t lookahead;
    gcl_fine_cfg_t fine_cfg;
    gcl_la_state_t la_state;
    char last_err[128];

    /* Reusable GPU buffers */
    CUdeviceptr d_nv12;
    CUdeviceptr d_ref_nv12;
    size_t d_nv12_sz;
    CUdeviceptr d_raw;
    size_t d_raw_sz;
    /* Coalesced coefficient slab: [y_ac | uv_ac | y_dc | uv_dc] */
    CUdeviceptr d_coeff_slab;
    void *h_coeff_slab;
    size_t coeff_slab_sz, ac_slab_sz;
    /* Coalesced meta slab: [mb_skip | mb_mv | non_skip_count] */
    CUdeviceptr d_meta_slab;
    void *h_meta_slab;
    size_t meta_slab_sz, meta_mv_end_sz;
    /* Compact non-skip MB buffer */
    CUdeviceptr d_compact_mbs;
    gcl_compact_mb_t *h_compact_mbs;
    size_t compact_mbs_sz;
    int max_compact;
    /* Sub-pointers into coalesced slabs (do NOT free individually) */
    CUdeviceptr d_y_ac, d_y_dc, d_uv_ac, d_uv_dc, d_mb_skip, d_mb_mv, d_non_skip_count;
    int16_t *h_y_ac, *h_y_dc, *h_uv_ac, *h_uv_dc, *h_mb_mv;
    uint8_t *h_mb_skip;
    uint32_t *h_non_skip_count;
    size_t y_ac_sz, y_dc_sz, uv_ac_sz, uv_dc_sz, mb_skip_sz, mb_mv_sz;
    /* Per-row slice output buffers */
    uint8_t **row_bufs;
    size_t *row_lens;
    size_t row_cap;
    int num_threads;
    /* Lightweight profiling (GCL6_NVENC_PROFILE=1) */
    int profile_enabled;
    int falcon_ready;
    LARGE_INTEGER prof_freq;
    uint64_t prof_frames;
    double prof_gpu_ms;
    double prof_d2h_ms;
    double prof_cavlc_ms;
    double prof_total_ms;
    double prof_skip_pct_sum;
    double prof_d2h_mb_sum;
} gcl_enc_t;

typedef struct {
    uint8_t *data;
    size_t cap;
    size_t sz;
    uint32_t pitch;
    uint32_t width, height;
    uint32_t fmt;
    int is_registered;
    int host_is_malloc;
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
    if (e->codec == 2) {
        for (;;) {
            int t = (int)InterlockedIncrement(&e->next_row) - 1;
            if (t >= (int)e->av1_num_tiles) break;
            e->av1_tile_lens[t] = gcl_av1_encode_tile_rs(
                e->av1_tile_bufs[t], e->av1_tile_cap,
                (uint32_t)t, e->av1_tile_cols_log2, e->av1_tile_rows_log2,
                e->av1_cur_y, e->av1_cur_uv, e->av1_cur_stride, e->av1_cur_stride,
                e->av1_cur_ref_y, e->av1_cur_ref_uv,
                e->av1_cur_recon_y, e->av1_cur_recon_uv,
                (uint32_t)e->width, (uint32_t)e->height,
                e->av1_cur_bd, e->av1_cur_q_idx,
                e->av1_cur_is_kf, e->av1_cur_skip_q8);
        }
        return;
    }
    if (e->codec == 0 && e->h264_mr_slices > 0) {
        for (;;) {
            int s = (int)InterlockedIncrement(&e->next_row) - 1;
            if (s >= e->h264_mr_slices) break;
            int y0 = (s * e->mb_h) / e->h264_mr_slices;
            int y1 = ((s + 1) * e->mb_h) / e->h264_mr_slices;
            e->mr_slice_lens[s] = gcl_h264_encode_p_multi_row_slice_cabac(
                e->mr_slice_bufs[s], e->mr_slice_cap,
                e->h_y_ac, e->h_y_dc, e->h_uv_ac, e->h_uv_dc,
                e->recon_y, e->recon_uv,
                e->h_mb_skip, e->h_mb_mv,
                e->mb_w, y0, y1, e->qp, e->frame_num);
        }
        return;
    }
    for (;;) {
        int r = (int)InterlockedIncrement(&e->next_row) - 1;
        if (r >= e->mb_h) break;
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
        } else if (e->has_fine_cfg && e->fine_cfg.eff_entropy_mode == 1U) {
            if (e->cur_is_p) {
                e->row_lens[r] = gcl_h264_encode_p_row_slice_cabac(
                    e->row_bufs[r], e->row_cap,
                    e->h_y_ac, e->h_y_dc, e->h_uv_ac, e->h_uv_dc, e->recon_y, e->recon_uv,
                    e->h_mb_skip, e->h_mb_mv, e->mb_w, r, e->qp, e->frame_num);
            } else {
                e->row_lens[r] = gcl_h264_encode_row_slice_cabac(
                    e->row_bufs[r], e->row_cap,
                    e->h_y_ac, e->h_y_dc, e->h_uv_ac, e->h_uv_dc, e->recon_y, e->recon_uv,
                    e->mb_w, r, e->qp, e->idr_id);
            }
        } else if (e->cur_is_p) {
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
    size_t uv_pred_bytes = (e->h264_mr_slices > 0) ? ((size_t)e->total_mbs * 8u) : e->mb_mv_sz;
    if (e->h2d(e->d_coeff_slab, e->h_coeff_slab, e->ac_slab_sz) ||
        e->h2d(e->d_y_dc, e->recon_y, e->mb_skip_sz) ||
        e->h2d(e->d_uv_dc, e->recon_uv, uv_pred_bytes) ||
        e->h2d(e->d_meta_slab, e->h_meta_slab, e->meta_mv_end_sz)) return -1;
    int pitch = e->mb_w*16;
    CUdeviceptr ref_uv = e->d_ref_nv12 + (size_t)pitch*e->height;
    CUdeviceptr out_uv = e->d_recon + (size_t)pitch*e->height;
    void *args[] = { &e->d_y_ac,&e->d_uv_ac,&e->d_y_dc,&e->d_uv_dc,
        &e->d_mb_skip,&e->d_mb_mv,&e->d_ref_nv12,&pitch,&ref_uv,&pitch,
        &e->d_recon,&pitch,&out_uv,&pitch,&e->mb_w,&e->mb_h,&e->width,&e->height,&e->qp };
    CUfunction recon_fn = (e->h264_mr_slices > 0 && e->fn_recon_mr) ? e->fn_recon_mr : e->fn_recon;
    if (e->launch(recon_fn,(unsigned)e->total_mbs,1,1,32,1,1,0,NULL,args,NULL)) return -1;
    if (e->h264_mr_slices > 0 && e->fn_deblock_slice && e->qp >= 16) {
        int ns = e->h264_mr_slices;
        void *dargs[] = { &e->d_recon,&pitch,&out_uv,&pitch,
            &e->d_y_ac,&e->d_mb_skip,&e->d_mb_mv,
            &e->mb_w,&e->mb_h,&e->height,&e->qp,&ns };
        if (e->launch(e->fn_deblock_slice,(unsigned)ns,1,1,32,1,1,0,NULL,dargs,NULL)) return -1;
    } else if (e->fn_deblock && e->qp >= 16) {
        void *dargs[] = { &e->d_recon,&pitch,&out_uv,&pitch,
            &e->d_y_ac,&e->d_mb_skip,&e->d_mb_mv,
            &e->mb_w,&e->mb_h,&e->height,&e->qp };
        if (e->launch(e->fn_deblock,(unsigned)e->mb_h,1,1,32,1,1,0,NULL,dargs,NULL)) return -1;
    }
    if (e->sync()) return -1;
    CUdeviceptr old = e->d_ref_nv12;
    e->d_ref_nv12 = e->d_recon;
    e->d_recon = old;
    e->has_ref = 1;
    return 0;
}

static int enc_load_cuda(gcl_enc_t *e) {
    if (e->cuda_ready) return 0;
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
    e->primary_ctx_release = (pfn_cuDevicePrimaryCtxRelease)GetProcAddress(h, "cuDevicePrimaryCtxRelease_v2");
    if (!e->primary_ctx_release)
        e->primary_ctx_release = (pfn_cuDevicePrimaryCtxRelease)GetProcAddress(h, "cuDevicePrimaryCtxRelease");
    if (!e->mod_load || !e->mod_fn || !e->mem_alloc || !e->launch) return -2;
    if (!e->sync || !e->h2d || !e->d2h || !e->host_alloc || !e->host_free || !e->mem_free) return -2;
    if (e->ctx) {
        if (!e->ctx_set || e->ctx_set(e->ctx) != 0) return -2;
    } else {
        /* Lazily attach to current or primary CUDA context when deviceType != CUDA or device == NULL */
        pfn_cuCtxGetCurrent ctx_get = (pfn_cuCtxGetCurrent)GetProcAddress(h, "cuCtxGetCurrent");
        CUcontext cur = NULL;
        if (ctx_get && ctx_get(&cur) == 0 && cur != NULL) {
            e->ctx = cur;
        } else {
            pfn_cuInit cu_init = (pfn_cuInit)GetProcAddress(h, "cuInit");
            pfn_cuDevicePrimaryCtxRetain retain = (pfn_cuDevicePrimaryCtxRetain)GetProcAddress(h, "cuDevicePrimaryCtxRetain");
            if (cu_init) (void)cu_init(0);
            if (retain && e->ctx_set) {
                CUcontext pctx = NULL;
                if (retain(&pctx, 0) == 0 && pctx != NULL) {
                    if (e->ctx_set(pctx) == 0) {
                        e->ctx = pctx;
                        e->owned_primary_ctx = 1;
                    } else if (e->primary_ctx_release) {
                        e->primary_ctx_release(0);
                    }
                }
            }
        }
    }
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
    (void)e->mod_fn(&e->fn_recon_mr, e->mod, "k_dec_mb_idct_recon_mr");
    (void)e->mod_fn(&e->fn_deblock, e->mod, "k_h264_deblock_row");
    (void)e->mod_fn(&e->fn_deblock_slice, e->mod, "k_h264_deblock_slice");
    (void)e->mod_fn(&e->fn_me, e->mod, "k_enc_me_p16x16");
    (void)e->mod_fn(&e->fn_compact, e->mod, "k_compact_mbs");
    (void)e->mod_fn(&e->fn_zero_u32, e->mod, "k_enc_zero_u32");
    (void)e->mod_fn(&e->fn_bgra, e->mod, "k_bgra_to_nv12_v");
    (void)e->mod_fn(&e->fn_iyuv, e->mod, "k_iyuv_to_nv12_v");
    (void)e->mod_fn(&e->fn_hevc_intra, e->mod, "k_hevc_enc_intra_row");
    (void)e->mod_fn(&e->fn_hevc_inter, e->mod, "k_hevc_enc_inter_p16x16");
    (void)e->mod_fn(&e->fn_hevc_deblock_ver, e->mod, "k_hevc_deblock_ver");
    (void)e->mod_fn(&e->fn_hevc_deblock_hor, e->mod, "k_hevc_deblock_hor");
    /* Query live GPU SM architecture dynamically (no hardcoded GPU assumptions) */
    {
        int dev_id = 0, maj = 8, min = 6;
        int (*getdev)(int *) = (int (*)(int *))GetProcAddress(h, "cuCtxGetDevice");
        int (*getattr)(int *, int, int) = (int (*)(int *, int, int))GetProcAddress(h, "cuDeviceGetAttribute");
        if (getdev && getdev(&dev_id) == 0 && getattr) {
            int tmaj = 0, tmin = 0;
            if (getattr(&tmaj, 75 /* COMPUTE_CAPABILITY_MAJOR */, dev_id) == 0 &&
                getattr(&tmin, 76 /* COMPUTE_CAPABILITY_MINOR */, dev_id) == 0 && tmaj > 0) {
                maj = tmaj;
                min = tmin;
            }
        }
        e->sm_major = (uint32_t)maj;
        e->sm_minor = (uint32_t)min;
    }
    e->cuda_ready = 1;
    return 0;
}

static void enc_free_work(gcl_enc_t *e) {
    if (e->av.ctx) e->av.close(e->av.ctx);
    e->av.ctx=NULL; e->av.eos=0;
    free(e->av.host); e->av.host=NULL; e->av.capacity=0;
    free(e->av1_host_frame); e->av1_host_frame=NULL; e->av1_host_cap=0;
    for (int i = 0; i < 2; i++) {
        free(e->av1_recon_y[i]);  e->av1_recon_y[i] = NULL;
        free(e->av1_recon_uv[i]); e->av1_recon_uv[i] = NULL;
    }
    e->av1_ref_idx = 0;
    if (e->work) { WaitForThreadpoolWorkCallbacks(e->work,FALSE); CloseThreadpoolWork(e->work); e->work=NULL; }
    if (e->av1_tile_bufs) {
        for (uint32_t t = 0; t < e->av1_num_tiles; t++) free(e->av1_tile_bufs[t]);
        free(e->av1_tile_bufs);
        e->av1_tile_bufs = NULL;
    }
    free(e->av1_tile_lens); e->av1_tile_lens = NULL;
    e->av1_num_tiles = 0;
    e->av1_tile_cols_log2 = 0;
    e->av1_tile_rows_log2 = 0;
    e->av1_tile_cap = 0;
    if (e->mem_free) {
        if (e->d_recon)       { e->mem_free(e->d_recon); e->d_recon = 0; }
        if (e->d_nv12)        { e->mem_free(e->d_nv12); e->d_nv12 = 0; }
        if (e->d_ref_nv12)    { e->mem_free(e->d_ref_nv12); e->d_ref_nv12 = 0; }
        if (e->d_raw)         { e->mem_free(e->d_raw); e->d_raw = 0; e->d_raw_sz = 0; }
        if (e->d_coeff_slab)  { e->mem_free(e->d_coeff_slab); e->d_coeff_slab = 0; }
        if (e->d_meta_slab)   { e->mem_free(e->d_meta_slab); e->d_meta_slab = 0; }
        if (e->d_compact_mbs) { e->mem_free(e->d_compact_mbs); e->d_compact_mbs = 0; }
    }
    e->d_y_ac = e->d_y_dc = e->d_uv_ac = e->d_uv_dc = 0;
    e->d_mb_skip = e->d_mb_mv = e->d_non_skip_count = 0;
    if (e->host_free) {
        if (e->recon_y)       { e->host_free(e->recon_y); e->recon_y = NULL; }
        if (e->recon_uv)      { e->host_free(e->recon_uv); e->recon_uv = NULL; }
        if (e->h_coeff_slab)  { e->host_free(e->h_coeff_slab); e->h_coeff_slab = NULL; }
        if (e->h_meta_slab)   { e->host_free(e->h_meta_slab); e->h_meta_slab = NULL; }
        if (e->h_compact_mbs) { e->host_free(e->h_compact_mbs); e->h_compact_mbs = NULL; }
    }
    e->h_y_ac = e->h_y_dc = e->h_uv_ac = e->h_uv_dc = e->h_mb_mv = NULL;
    e->h_mb_skip = NULL;
    e->h_non_skip_count = NULL;
    e->coeff_slab_sz = e->ac_slab_sz = e->meta_slab_sz = e->meta_mv_end_sz = e->compact_mbs_sz = 0;
    e->max_compact = 0;
    if (e->row_bufs) {
        for (int r = 0; r < e->mb_h; r++) free(e->row_bufs[r]);
        free(e->row_bufs);
        e->row_bufs = NULL;
    }
    free(e->row_lens); e->row_lens = NULL;
    for (int s = 0; s < 48; s++) {
        free(e->mr_slice_bufs[s]);
        e->mr_slice_bufs[s] = NULL;
        e->mr_slice_lens[s] = 0;
    }
    e->mr_slice_cap = 0;
    e->h264_mr_slices = 0;
}

/* ===== NVENC v13.0 API Functions (v9.0..v13.0 compatible) ===== */
static int NVENCAPI gcl_nvEncOpenEncodeSessionEx(void *params, void **encoder) {
    if (!params || !encoder) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS: +0x00 ver, +0x04 deviceType, +0x08 device */
    uint32_t devType = *(uint32_t *)((uint8_t *)params + 0x04);
    void *dev = *(void **)((uint8_t *)params + 0x08);
    /* Accept DIRECTX (0), CUDA (1), and OPENGL (2) so DaVinci Resolve Studio 21's
     * GPU/NVENC probe sessions succeed regardless of device type. */
    if (devType != 0 /* DIRECTX */ && devType != 1 /* CUDA */ && devType != 2 /* OPENGL */)
        return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    gcl_enc_t *e = (gcl_enc_t *)calloc(1, sizeof(*e));
    if (!e) return NV_ENC_ERR_OUT_OF_MEMORY;
    e->dev_type = devType;
    e->ctx = (devType == 1) ? (CUcontext)dev : NULL;
    e->qp = e->qp_intra = e->qp_inter_p = 24;
    e->gop_len = 1U;
    e->fps_num = 30;
    e->fps_den = 1;
    e->bit_depth = 8;
    e->sm_major = 8;
    e->sm_minor = 6;
    strcpy(e->last_err, "OK");
    SYSTEM_INFO si; GetSystemInfo(&si);
    e->num_threads = (int)si.dwNumberOfProcessors;
    if (e->num_threads < 1) e->num_threads = 1;
    if (e->num_threads > 32) e->num_threads = 32;
    const char *prof = getenv("GCL6_NVENC_PROFILE");
    if (prof && prof[0] && strcmp(prof, "0") != 0) {
        e->profile_enabled = 1;
        QueryPerformanceFrequency(&e->prof_freq);
    }
    e->falcon_ready = gcl_falcon_enc_probe_once();
    enc_av_load(&e->av);
    int cu_rc = enc_load_cuda(e);
    if (cu_rc != 0) {
        fprintf(stderr, "[GCL6 VIDEO] nvEncOpenEncodeSessionEx devType=%u: enc_load_cuda rc=%d (continuing; av_mask=0x%x)\n",
                devType, cu_rc, e->av.mask);
        fflush(stderr);
        snprintf(e->last_err, sizeof(e->last_err), "CUDA deferred (%d)", cu_rc);
    }
    *encoder = e;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncOpenEncodeSession(void *device, uint32_t devType, void **encoder) {
    struct { uint32_t ver, dt; void *dev; } p = { 0, devType, device };
    return gcl_nvEncOpenEncodeSessionEx(&p, encoder);
}

static const GCL_GUID GCL_GUID_HEVC_MAIN = {
    0xb514c39aU, 0xb55bU, 0x40faU, { 0x87, 0x8f, 0xf1, 0x25, 0x3b, 0x4d, 0xfd, 0xec }
};
static const GCL_GUID GCL_GUID_HEVC_MAIN10 = {
    0xfa4d2b6cU, 0x3a5bU, 0x411aU, { 0x80, 0x18, 0x0a, 0x3f, 0x5e, 0x3c, 0x9b, 0xe5 }
};

static int enc_effective_av_mask(const gcl_enc_t *e) {
    /* Bit 1 (0x2) = native GPU HEVC encoder; Bit 2 (0x4) = native Rust AV1 encoder. */
    return (e ? e->av.mask : 0) | 2 | 4;
}

static int enc_codec(void *encoder, GCL_GUID guid) {
    const gcl_enc_t *e = (const gcl_enc_t *)encoder;
    return gcl_enc_classify_codec_rs((const uint8_t *)&guid, e != NULL ? 1 : 0, enc_effective_av_mask(e));
}
static int NVENCAPI gcl_nvEncGetEncodeGUIDCount(void *encoder, uint32_t *count) {
    if (!encoder || !count) return NV_ENC_ERR_INVALID_PTR;
    *count = gcl_enc_guid_count_rs(enc_effective_av_mask((const gcl_enc_t *)encoder));
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodeGUIDs(void *encoder, GCL_GUID *guids, uint32_t arrSz, uint32_t *count) {
    if (!encoder || !count || !guids) return NV_ENC_ERR_INVALID_PTR;
    *count = gcl_enc_fill_codec_guids_rs(enc_effective_av_mask((const gcl_enc_t *)encoder), (uint8_t *)guids, arrSz);
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncGetEncodeProfileGUIDCount(void *encoder, GCL_GUID guid, uint32_t *count) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    if (!count) return NV_ENC_ERR_INVALID_PTR;
    *count = (codec == 1) ? 2U : gcl_enc_profile_guid_count_rs(codec);
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodeProfileGUIDs(void *encoder, GCL_GUID guid, GCL_GUID *arr, uint32_t sz, uint32_t *count) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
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
static int NVENCAPI gcl_nvEncGetInputFormatCount(void *encoder, GCL_GUID guid, uint32_t *count) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    uint32_t base = gcl_enc_fill_input_formats_rs(NULL, 0);
    if (count) *count = (codec == 1 || codec == 2) ? (base + 1U) : base;
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetInputFormats(void *encoder, GCL_GUID guid, int *fmts, uint32_t sz, uint32_t *count) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    uint32_t n = gcl_enc_fill_input_formats_rs(fmts, sz);
    if (codec == 1 || codec == 2) {
        if (fmts && sz > n) fmts[n] = 0x00010000; /* NV_ENC_BUFFER_FORMAT_YUV420_10BIT */
        n += 1U;
    }
    if (count) *count = n;
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodeCaps(void *encoder, GCL_GUID guid, void *capsParam, int *capsVal) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    if (!capsParam || !capsVal) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_CAPS_PARAM: +0x00 version, +0x04 capsToQuery */
    uint32_t q = *(uint32_t *)((uint8_t *)capsParam + 0x04);
    if (codec == 2) {
        *capsVal = gcl_av1_query_caps_rs(q);
        return NV_ENC_SUCCESS;
    }
    /* Query architecture-dependent caps dynamically (H.264 4K, HEVC 8K, AV1 8K on Ada/Blackwell) */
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
static int NVENCAPI gcl_nvEncGetEncodePresetCount(void *encoder, GCL_GUID guid, uint32_t *count) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    if (count) *count = gcl_enc_fill_preset_guids_rs(NULL, 0);
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodePresetGUIDs(void *encoder, GCL_GUID guid, GCL_GUID *arr, uint32_t sz, uint32_t *count) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    uint32_t n = gcl_enc_fill_preset_guids_rs((uint8_t *)arr, sz);
    if (count) *count = n;
    return NV_ENC_SUCCESS;
}
static void enc_fill_preset_config(void *presetCfg, int codec, const GCL_GUID *preset, uint32_t tuningInfo) {
    if (!presetCfg) return;
    gcl_nvenc_fill_preset_config_ex_rs((uint8_t *)presetCfg + 0x08, 0xF0, codec,
                                       preset ? (const uint8_t *)preset : NULL, tuningInfo);
}
static int NVENCAPI gcl_nvEncGetEncodePresetConfig(void *encoder, GCL_GUID guid, GCL_GUID preset, void *cfg) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    (void)encoder; (void)guid;
    enc_fill_preset_config(cfg, codec, &preset, 0U);
    return NV_ENC_SUCCESS;
}
static int NVENCAPI gcl_nvEncGetEncodePresetConfigEx(void *encoder, GCL_GUID guid, GCL_GUID preset, uint32_t tuningInfo, void *cfg) {
    int codec=enc_codec(encoder,guid);
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    (void)encoder; (void)guid;
    enc_fill_preset_config(cfg, codec, &preset, tuningInfo);
    return NV_ENC_SUCCESS;
}
static void enc_apply_config(gcl_enc_t *e, const uint8_t *cfg, int enable_weighted_pred) {
    gcl_enc_cfg_out_t st;
    if (!e) return;
    e->has_fine_cfg = gcl_nvenc_parse_fine_config_rs(
        e->codec, e->preset_guid, e->tuning_info, cfg, cfg ? 0x100 : 0, &e->fine_cfg);
    gcl_nvenc_lookahead_init_rs(
        e->has_fine_cfg ? e->fine_cfg.lookahead_depth : 0U,
        e->has_fine_cfg ? (int32_t)e->fine_cfg.disable_iadapt : 0,
        &e->la_state);
    e->last_budget_scale_q8 = 256U;
    e->rc_total_bits = 0ULL;
    e->rc_total_frames = 0ULL;
    if (!cfg) {
        e->base_rc_qp = e->qp;
        return;
    }
    st.gop_len = e->gop_len;
    st.rc_mode = e->rc_mode;
    st.avg_bitrate = e->avg_bitrate;
    st.qp_intra = e->qp_intra;
    st.qp_inter_p = e->qp_inter_p;
    st.qp = e->qp;
    if (gcl_enc_parse_config_rs(cfg, 0x40, e->fps_num, e->fps_den, e->width, e->height, &st)) {
        e->gop_len = st.gop_len;
        e->rc_mode = st.rc_mode;
        e->avg_bitrate = st.avg_bitrate;
        e->qp_intra = st.qp_intra;
        e->qp_inter_p = st.qp_inter_p;
        e->qp = st.qp;
    }
    e->has_2pass = 0;
    e->has_lookahead = 0;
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
    e->base_rc_qp = e->qp;
    e->av1_rc_ready = 0;
    if (e->codec == 2) {
        uint32_t target_kbps = e->avg_bitrate / 1000U;
        if (e->avg_bitrate > 0U && target_kbps == 0U) target_kbps = 1U;
        uint32_t max_br = (e->has_fine_cfg && e->fine_cfg.max_bitrate > 0U) ? e->fine_cfg.max_bitrate : e->avg_bitrate;
        uint32_t max_kbps = max_br / 1000U;
        if (max_br > 0U && max_kbps == 0U) max_kbps = 1U;
        int cq = e->qp * 4;
        if (cq < 4) cq = 4;
        if (cq > 252) cq = 252;
        e->av1_rc_ready = gcl_av1_rc_init_rs(
            &e->av1_rc, e->rc_mode, target_kbps, max_kbps,
            (uint32_t)e->width, (uint32_t)e->height,
            e->fps_num, e->fps_den, (uint32_t)cq);
    }
}

static int NVENCAPI gcl_nvEncInitializeEncoder(void *encoder, void *initParams) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    if (!e || !initParams) return NV_ENC_ERR_INVALID_PTR;
    /* NV_ENC_INITIALIZE_PARAMS (x64):
     * +0x00 version(4), +0x04 encodeGUID(16), +0x14 presetGUID(16),
     * +0x24 encodeWidth(4), +0x28 encodeHeight(4) */
    uint8_t *p = (uint8_t *)initParams;
    int codec = gcl_enc_classify_init_codec_rs(p + 4, 1, enc_effective_av_mask(e));
    if (codec<0) return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    uint32_t w = *(uint32_t *)(p + 0x24);
    uint32_t h = *(uint32_t *)(p + 0x28);
    if (codec == 1) {
        int max_w = gcl_enc_query_arch_caps_rs(e->sm_major, e->sm_minor, 1, 16);
        int max_h = gcl_enc_query_arch_caps_rs(e->sm_major, e->sm_minor, 1, 17);
        if (max_w <= 0) max_w = 8192;
        if (max_h <= 0) max_h = 8192;
        if (w == 0 || h == 0 || ((w | h) & 1U) != 0 || w > (uint32_t)max_w || h > (uint32_t)max_h)
            return NV_ENC_ERR_INVALID_PARAM;
    } else if (codec == 2) {
        int max_w = gcl_av1_query_caps_rs(16);
        int max_h = gcl_av1_query_caps_rs(17);
        if (max_w <= 0) max_w = 8192;
        if (max_h <= 0) max_h = 8192;
        if (w == 0 || h == 0 || ((w | h) & 1U) != 0 || w > (uint32_t)max_w || h > (uint32_t)max_h)
            return NV_ENC_ERR_INVALID_PARAM;
    } else {
        if (!gcl_enc_validate_init_dims_rs(w, h, 0)) return NV_ENC_ERR_INVALID_PARAM;
    }
    uint32_t fn = *(uint32_t *)(p + 0x34);
    uint32_t fd = *(uint32_t *)(p + 0x38);
    e->fps_num = fn ? fn : 30U;
    e->fps_den = fd ? fd : 1U;
    e->initialized = 0;
    enc_free_work(e);
    e->codec = codec;
    e->width = (int)w;
    e->height = (int)h;
    e->idr_id = 0;
    e->frame_in_gop = 0;
    e->frame_num = 0;
    e->hevc_poc = 0;
    e->has_ref = 0;
    e->bit_depth = 8;
    e->vui_full_range = 0;
    e->vui_primaries = 0;
    e->vui_transfer = 0;
    e->vui_matrix = 0;
    e->hevc_ref_bytes = 0;
    memcpy(e->preset_guid, p + 0x14, 16);
    e->tuning_info = *(uint32_t *)(p + 0x88);
    uint32_t initFlags = *(uint32_t *)(p + 0x44);
    int weighted_pred = (initFlags & 0x10U) ? 1 : 0;
    const uint8_t *encCfg = *(const uint8_t **)(p + 0x58);
    enc_apply_config(e, encCfg, weighted_pred);
    if (encCfg && codec == 1 && memcmp(encCfg + 0x04, &GCL_GUID_HEVC_MAIN10, 16) == 0) {
        e->bit_depth = 10;
    }
    if (encCfg && ((*(const uint32_t *)encCfg & 0xF0000000U) == 0x70000000U)) {
        if (codec == 0) {
            /* NV_ENC_CONFIG_H264::h264VUIParameters starts at encCfg + 0xF0 on x64 */
            uint32_t vst = *(const uint32_t *)(encCfg + 0xF8);
            uint32_t vfr = *(const uint32_t *)(encCfg + 0x100);
            uint32_t cdp = *(const uint32_t *)(encCfg + 0x104);
            uint32_t cp  = *(const uint32_t *)(encCfg + 0x108);
            uint32_t tc  = *(const uint32_t *)(encCfg + 0x10C);
            uint32_t mc  = *(const uint32_t *)(encCfg + 0x110);
            if (vst == 1U) {
                e->vui_full_range = (vfr == 1U) ? 1U : 0U;
                if (cdp == 1U && cp <= 255U && tc <= 255U && mc <= 255U) {
                    e->vui_primaries = (uint8_t)cp;
                    e->vui_transfer  = (uint8_t)tc;
                    e->vui_matrix    = (uint8_t)mc;
                }
            }
        } else if (codec == 1) {
            uint32_t out_bd = *(const uint32_t *)(encCfg + 0x170);
            uint32_t in_bd  = *(const uint32_t *)(encCfg + 0x174);
            uint32_t bf_bd  = (*(const uint32_t *)(encCfg + 0xB8) >> 14) & 7U;
            if (out_bd == 10U || in_bd == 10U || bf_bd == 2U) e->bit_depth = 10;
            /* NV_ENC_CONFIG_HEVC::hevcVUIParameters starts at encCfg + 0xE8 on x64 */
            uint32_t vst = *(const uint32_t *)(encCfg + 0xF0);
            uint32_t vfr = *(const uint32_t *)(encCfg + 0xF8);
            uint32_t cdp = *(const uint32_t *)(encCfg + 0xFC);
            uint32_t cp  = *(const uint32_t *)(encCfg + 0x100);
            uint32_t tc  = *(const uint32_t *)(encCfg + 0x104);
            uint32_t mc  = *(const uint32_t *)(encCfg + 0x108);
            if (vst == 1U) {
                e->vui_full_range = (vfr == 1U) ? 1U : 0U;
                if (cdp == 1U && cp <= 255U && tc <= 255U && mc <= 255U) {
                    e->vui_primaries = (uint8_t)cp;
                    e->vui_transfer  = (uint8_t)tc;
                    e->vui_matrix    = (uint8_t)mc;
                }
            }
        } else if (codec == 2) {
            uint32_t out_bd = *(const uint32_t *)(encCfg + 0x118);
            uint32_t in_bd  = *(const uint32_t *)(encCfg + 0x11C);
            if (out_bd == 10U || in_bd == 10U) e->bit_depth = 10;
            /* NV_ENC_CONFIG_AV1 color fields start at encCfg + 0xEC on x64 */
            uint32_t cp = *(const uint32_t *)(encCfg + 0xEC);
            uint32_t tc = *(const uint32_t *)(encCfg + 0xF0);
            uint32_t mc = *(const uint32_t *)(encCfg + 0xF4);
            uint32_t cr = *(const uint32_t *)(encCfg + 0xF8);
            e->vui_full_range = (cr == 1U) ? 1U : 0U;
            if (cp <= 255U && tc <= 255U && mc <= 255U) {
                e->vui_primaries = (uint8_t)cp;
                e->vui_transfer  = (uint8_t)tc;
                e->vui_matrix    = (uint8_t)mc;
            }
        }
    }

    const char *opt = getenv("GCL6_OPEN_LOOP");
    int closed = (codec == 0) && e->gop_len > 1 && e->fn_me && e->fn_recon && !(opt && !strcmp(opt,"1"));
    gcl_enc_work_sizes_t ws;
    gcl_enc_compute_work_sizes_rs(w, h, closed, &ws);
    e->mb_w = ws.mb_w;
    e->mb_h = ws.mb_h;
    e->total_mbs = ws.total_mbs;

    if (codec == 2) {
        size_t w_pad = (size_t)(((w + 7U) >> 3) * 8U);
        size_t h_pad = (size_t)(((h + 7U) >> 3) * 8U);
        size_t recon_y_cnt = w_pad * h_pad;
        size_t recon_uv_cnt = w_pad * (h_pad >> 1);
        for (int i = 0; i < 2; i++) {
            e->av1_recon_y[i]  = (uint16_t *)calloc(recon_y_cnt, sizeof(uint16_t));
            e->av1_recon_uv[i] = (uint16_t *)calloc(recon_uv_cnt, sizeof(uint16_t));
            if (!e->av1_recon_y[i] || !e->av1_recon_uv[i]) {
                enc_free_work(e);
                return NV_ENC_ERR_OUT_OF_MEMORY;
            }
        }
        e->av1_ref_idx = 0;
        e->av1_num_tiles = gcl_av1_plan_tiles_rs(
            w, h, (uint32_t)e->num_threads,
            &e->av1_tile_cols_log2, &e->av1_tile_rows_log2);
        if (e->av1_num_tiles == 0) {
            enc_free_work(e);
            return NV_ENC_ERR_INVALID_PARAM;
        }
        size_t bs_cap = gcl_enc_bitstream_buf_cap_rs((int32_t)w, (int32_t)h);
        e->av1_tile_cap = (bs_cap / (size_t)e->av1_num_tiles) + 262144u;
        if (e->av1_tile_cap < 262144u) e->av1_tile_cap = 262144u;
        e->av1_tile_bufs = (uint8_t **)calloc((size_t)e->av1_num_tiles, sizeof(uint8_t *));
        e->av1_tile_lens = (size_t *)calloc((size_t)e->av1_num_tiles, sizeof(size_t));
        if (!e->av1_tile_bufs || !e->av1_tile_lens) {
            enc_free_work(e);
            return NV_ENC_ERR_OUT_OF_MEMORY;
        }
        for (uint32_t t = 0; t < e->av1_num_tiles; t++) {
            e->av1_tile_bufs[t] = (uint8_t *)malloc(e->av1_tile_cap);
            if (!e->av1_tile_bufs[t]) {
                enc_free_work(e);
                return NV_ENC_ERR_OUT_OF_MEMORY;
            }
        }
        e->work = CreateThreadpoolWork(gcl_enc_worker, e, NULL);
        e->d_nv12_sz = ws.d_nv12_sz;
        if (e->cuda_ready && e->mem_alloc) {
            if (e->mem_alloc(&e->d_nv12, e->d_nv12_sz)) {
                enc_free_work(e);
                return NV_ENC_ERR_OUT_OF_MEMORY;
            }
        }
        if (getenv("GCL6_VIDEO_TRACE")) {
            fprintf(stderr, "[GCL6 VIDEO] native Rust AV1 encoder width=%u height=%u tiles=%u (2^%u x 2^%u) threads=%d gop=%u rc=%u qp=%d/%d bitrate=%u\n",
                    w, h, e->av1_num_tiles, e->av1_tile_cols_log2, e->av1_tile_rows_log2, e->num_threads,
                    e->gop_len, e->rc_mode, e->qp_intra, e->qp_inter_p, e->avg_bitrate);
        }
        e->initialized = 1;
        return NV_ENC_SUCCESS;
    }

    if (!e->cuda_ready && enc_load_cuda(e) != 0) {
        strcpy(e->last_err, "CUDA context/module unavailable for GPU encode");
        return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    }
    if (codec == 1 && (!e->fn_hevc_intra || !e->fn_hevc_inter)) {
        strcpy(e->last_err, "HEVC GPU CUDA kernels unavailable");
        return NV_ENC_ERR_UNSUPPORTED_DEVICE;
    }

    if (closed && (e->mem_alloc(&e->d_recon,ws.ref_size) ||
                   e->host_alloc((void**)&e->recon_y,ws.recon_y_sz) ||
                   e->host_alloc((void**)&e->recon_uv,ws.recon_uv_sz * 2u)))
        return NV_ENC_ERR_OUT_OF_MEMORY;
    size_t ref_alloc_sz = ws.ref_size;
    if (codec == 1) {
        size_t bps = (e->bit_depth >= 10) ? 2u : 1u;
        ref_alloc_sz = (size_t)e->total_mbs * 384u * bps;
        e->hevc_ref_bytes = ref_alloc_sz;
        if (e->mem_alloc(&e->d_recon, ref_alloc_sz) != 0)
            return NV_ENC_ERR_OUT_OF_MEMORY;
    }
    if (getenv("GCL6_VIDEO_TRACE")) fprintf(stderr,"[GCL6 VIDEO] codec=%d bd=%d closed=%d gop=%u qp=%d/%d\n",codec,e->bit_depth,closed,e->gop_len,e->qp_intra,e->qp_inter_p);
    e->work = CreateThreadpoolWork(gcl_enc_worker,e,NULL);
    e->d_nv12_sz  = ws.d_nv12_sz;
    e->y_ac_sz    = ws.y_ac_sz;
    e->y_dc_sz    = ws.y_dc_sz;
    e->uv_ac_sz   = ws.uv_ac_sz;
    e->uv_dc_sz   = ws.uv_dc_sz;
    e->mb_skip_sz = ws.mb_skip_sz;
    e->mb_mv_sz   = ws.mb_mv_sz;

    size_t off_uv_ac  = GCL_ALIGN256(e->y_ac_sz);
    size_t off_y_dc   = off_uv_ac + GCL_ALIGN256(e->uv_ac_sz);
    size_t off_uv_dc  = off_y_dc  + GCL_ALIGN256(e->y_dc_sz);
    e->ac_slab_sz     = off_uv_ac + e->uv_ac_sz;
    e->coeff_slab_sz  = off_uv_dc + GCL_ALIGN256(e->uv_dc_sz);

    size_t off_mb_mv  = GCL_ALIGN256(e->mb_skip_sz);
    size_t off_ns_cnt = off_mb_mv + GCL_ALIGN256(e->mb_mv_sz);
    e->meta_mv_end_sz = off_mb_mv + e->mb_mv_sz;
    e->meta_slab_sz   = off_ns_cnt + 256u;

    e->max_compact    = (e->total_mbs * 3) / 4;
    int alloc_compact = e->max_compact > 0 ? e->max_compact : 1;
    e->compact_mbs_sz = (size_t)alloc_compact * sizeof(gcl_compact_mb_t);

    if (e->mem_alloc(&e->d_nv12, e->d_nv12_sz) != 0 ||
        e->mem_alloc(&e->d_ref_nv12, ref_alloc_sz) != 0 ||
        e->mem_alloc(&e->d_coeff_slab, e->coeff_slab_sz) != 0 ||
        e->mem_alloc(&e->d_meta_slab, e->meta_slab_sz) != 0 ||
        e->mem_alloc(&e->d_compact_mbs, e->compact_mbs_sz) != 0) return NV_ENC_ERR_OUT_OF_MEMORY;

    if (e->host_alloc(&e->h_coeff_slab, e->coeff_slab_sz) != 0 ||
        e->host_alloc(&e->h_meta_slab, e->meta_slab_sz) != 0 ||
        e->host_alloc((void **)&e->h_compact_mbs, e->compact_mbs_sz) != 0) return NV_ENC_ERR_OUT_OF_MEMORY;

    e->d_y_ac           = e->d_coeff_slab;
    e->d_uv_ac          = e->d_coeff_slab + off_uv_ac;
    e->d_y_dc           = e->d_coeff_slab + off_y_dc;
    e->d_uv_dc          = e->d_coeff_slab + off_uv_dc;
    e->d_mb_skip        = e->d_meta_slab;
    e->d_mb_mv          = e->d_meta_slab + off_mb_mv;
    e->d_non_skip_count = e->d_meta_slab + off_ns_cnt;

    e->h_y_ac           = (int16_t *)((uint8_t *)e->h_coeff_slab);
    e->h_uv_ac          = (int16_t *)((uint8_t *)e->h_coeff_slab + off_uv_ac);
    e->h_y_dc           = (int16_t *)((uint8_t *)e->h_coeff_slab + off_y_dc);
    e->h_uv_dc          = (int16_t *)((uint8_t *)e->h_coeff_slab + off_uv_dc);
    e->h_mb_skip        = (uint8_t *)e->h_meta_slab;
    e->h_mb_mv          = (int16_t *)((uint8_t *)e->h_meta_slab + off_mb_mv);
    e->h_non_skip_count = (uint32_t *)((uint8_t *)e->h_meta_slab + off_ns_cnt);

    e->prof_frames = 0;
    e->prof_gpu_ms = e->prof_d2h_ms = e->prof_cavlc_ms = e->prof_total_ms = 0.0;
    e->prof_skip_pct_sum = e->prof_d2h_mb_sum = 0.0;

    e->row_cap = ws.row_cap;
    e->row_bufs = (uint8_t **)calloc((size_t)e->mb_h, sizeof(uint8_t *));
    e->row_lens = (size_t *)calloc((size_t)e->mb_h, sizeof(size_t));
    if (!e->row_bufs || !e->row_lens) return NV_ENC_ERR_OUT_OF_MEMORY;
    for (int r = 0; r < e->mb_h; r++) {
        e->row_bufs[r] = (uint8_t *)malloc(e->row_cap);
        if (!e->row_bufs[r]) return NV_ENC_ERR_OUT_OF_MEMORY;
    }
    if (codec == 0 && e->mb_h >= 16 && e->mb_w <= 512) {
        size_t bs_cap = gcl_enc_bitstream_buf_cap_rs((int32_t)w, (int32_t)h);
        e->mr_slice_cap = (bs_cap / 24u) + 262144u;
        for (int s = 0; s < 48; s++) {
            e->mr_slice_bufs[s] = (uint8_t *)malloc(e->mr_slice_cap);
            if (!e->mr_slice_bufs[s]) {
                enc_free_work(e);
                return NV_ENC_ERR_OUT_OF_MEMORY;
            }
        }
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
    uint32_t pitch = 0;
    size_t cap = 0;
    if (fmt == 0x00010000U /* NV_ENC_BUFFER_FORMAT_YUV420_10BIT */) {
        if (w == 0 || h == 0 || ((w | h) & 1U) != 0) return NV_ENC_ERR_INVALID_PARAM;
        pitch = w * 2U;
        cap = (size_t)pitch * (size_t)h * 3u / 2u;
        if (e->codec == 2) e->bit_depth = 10;
    } else if (!gcl_enc_validate_input_buffer_rs((e->codec == 1 || e->codec == 2) ? 0 : e->codec, e->width, e->height, w, h, fmt, &pitch, &cap)) {
        return NV_ENC_ERR_INVALID_PARAM;
    }
    gcl_enc_buf_t *ib = (gcl_enc_buf_t *)calloc(1, sizeof(*ib));
    if (!ib) return NV_ENC_ERR_OUT_OF_MEMORY;
    ib->width = w; ib->height = h; ib->fmt = fmt;
    ib->pitch = pitch;
    ib->cap = cap;
    if (e->cuda_ready && e->host_alloc) {
        e->host_alloc((void **)&ib->data, ib->cap);
    } else {
        ib->data = (uint8_t *)malloc(ib->cap);
        ib->host_is_malloc = 1;
    }
    if (!ib->data) { free(ib); return NV_ENC_ERR_OUT_OF_MEMORY; }
    *(void **)(b + 0x18) = ib;
    return NV_ENC_SUCCESS;
}

static int NVENCAPI gcl_nvEncDestroyInputBuffer(void *encoder, void *buf) {
    gcl_enc_t *e = (gcl_enc_t *)encoder;
    gcl_enc_buf_t *ib = (gcl_enc_buf_t *)buf;
    if (ib) {
        if (ib->data) {
            if (ib->host_is_malloc) free(ib->data);
            else if (e && e->host_free) e->host_free(ib->data);
        }
        free(ib);
    }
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
    bs->cap = gcl_enc_bitstream_buf_cap_rs(e->width, e->height);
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

static void gcl_nvenc_trace_log(const char *tag, uint32_t a, uint32_t b, uint32_t c, uint32_t d, uint32_t e, uint64_t ptr) {
    const char *path = getenv("GCL6_NVENC_TRACE_FILE");
    if (!path || !path[0]) return;
    static LONG cnt = 0;
    if (InterlockedIncrement(&cnt) > 40) return;
    FILE *f = fopen(path, "a");
    if (f) { fprintf(f, "[NVENC] %s a=%u b=%u c=%u d=0x%x e=0x%x ptr=0x%llx\n", tag, a, b, c, d, e, (unsigned long long)ptr); fclose(f); }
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
    gcl_nvenc_trace_log("RegRes", *(uint32_t *)(b + 0x04), rb->width, rb->height, rb->pitch, rb->fmt, (uint64_t)rb->dev_ptr);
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
    return gcl_enc_skip_sad_y_rs(qp, rc_mode);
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
    if (!ib || !bs || !e->initialized) return NV_ENC_ERR_INVALID_PARAM;
    bs->sz = 0;
    uint32_t eff_fmt = picFmt ? picFmt : ib->fmt;
    if (eff_fmt == 0U) eff_fmt = 1U;
    gcl_enc_pic_input_t pi;
    int is_p010_in = 0;
    if (eff_fmt == 0x00010000U /* NV_ENC_BUFFER_FORMAT_YUV420_10BIT */) {
        int raw_pitch = (ib->is_registered && ib->pitch > 0) ? (int)ib->pitch : *(int *)(b + 0x0c);
        if (raw_pitch <= 0) raw_pitch = (int)ib->pitch;
        if (raw_pitch < e->width * 2 || e->height <= 0) return NV_ENC_ERR_INVALID_PARAM;
        pi.fmt = eff_fmt;
        pi.in_pitch = raw_pitch;
        pi.need_bytes = (size_t)raw_pitch * (size_t)e->height * 3u / 2u;
        is_p010_in = 1;
        if (e->codec == 1 && e->bit_depth < 10) {
            size_t need_ref = (size_t)e->total_mbs * 384u * 2u;
            if (need_ref > e->hevc_ref_bytes) {
                if (e->d_ref_nv12) { e->mem_free(e->d_ref_nv12); e->d_ref_nv12 = 0; }
                if (e->d_recon)    { e->mem_free(e->d_recon); e->d_recon = 0; }
                if (e->mem_alloc(&e->d_ref_nv12, need_ref) != 0 ||
                    e->mem_alloc(&e->d_recon, need_ref) != 0)
                    return NV_ENC_ERR_OUT_OF_MEMORY;
                e->hevc_ref_bytes = need_ref;
                e->has_ref = 0;
            }
            e->bit_depth = 10;
        } else if (e->codec == 2) {
            e->bit_depth = 10;
        }
    } else if (!gcl_enc_validate_pic_input_rs((e->codec == 1 || e->codec == 2) ? 0 : e->codec, e->width, e->height, ib->width, ib->height,
                                              ib->fmt, ib->pitch, picFmt, (ib->is_registered && ib->pitch > 0) ? (int)ib->pitch : *(int *)(b + 0x0c), &pi)) {
        return NV_ENC_ERR_INVALID_PARAM;
    }
    uint32_t fmt = pi.fmt;
    if (e->falcon_ready && ib->dev_ptr && bs->data) { (void)gcl_falcon_enc_submit((uint32_t)e->codec, frameIdx, (uint64_t)ib->dev_ptr, (uint32_t)pi.need_bytes, (uint64_t)e->d_recon); }
    int in_pitch = pi.in_pitch;
    gcl_nvenc_trace_log("EncPic", (uint32_t)e->width, (uint32_t)e->height, (uint32_t)in_pitch, fmt, (uint32_t)(ib->is_registered | ((picFlags & 0xFFU) << 8)), (uint64_t)ib->dev_ptr);

    const uint8_t *av1_y = NULL;
    const uint8_t *av1_uv = NULL;
    uint32_t av1_stride = 0;
    int av1_bd = is_p010_in ? 10 : 8;
    CUdeviceptr y_va = 0, uv_va = 0;
    int y_pitch = in_pitch;
    if (e->codec == 2 && (fmt == 1U || is_p010_in)) {
        e->bit_depth = av1_bd;
        if (!ib->is_registered) {
            av1_y = ib->data;
            av1_uv = ib->data + (size_t)in_pitch * (size_t)e->height;
            av1_stride = (uint32_t)in_pitch;
        } else {
            size_t bytes = (size_t)in_pitch * (size_t)e->height * 3u / 2u;
            if (!ib->dev_ptr || !e->cuda_ready || !e->sync || !e->d2h) return NV_ENC_ERR_INVALID_PARAM;
            if (bytes > e->av1_host_cap) {
                uint8_t *next = (uint8_t *)realloc(e->av1_host_frame, bytes);
                if (!next) return NV_ENC_ERR_OUT_OF_MEMORY;
                e->av1_host_frame = next;
                e->av1_host_cap = bytes;
            }
            if (e->sync() || e->d2h(e->av1_host_frame, ib->dev_ptr, bytes)) return NV_ENC_ERR_INVALID_PARAM;
            av1_y = e->av1_host_frame;
            av1_uv = e->av1_host_frame + (size_t)in_pitch * (size_t)e->height;
            av1_stride = (uint32_t)in_pitch;
        }
    } else if (fmt == 0x01000000U || fmt == 0x10000000U || fmt == 0x100U || fmt == 0x10U) {
        size_t need = pi.need_bytes;
        CUdeviceptr src_va = 0;
        if (ib->is_registered && ib->dev_ptr) {
            src_va = ib->dev_ptr;
        } else {
            if (!e->cuda_ready || !e->mem_alloc || !e->h2d) return NV_ENC_ERR_INVALID_PARAM;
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
        if (e->codec == 2) {
            size_t bytes = (size_t)y_pitch * (size_t)e->height * 3u / 2u;
            if (!e->sync || !e->d2h) return NV_ENC_ERR_INVALID_PARAM;
            if (bytes > e->av1_host_cap) {
                uint8_t *next = (uint8_t *)realloc(e->av1_host_frame, bytes);
                if (!next) return NV_ENC_ERR_OUT_OF_MEMORY;
                e->av1_host_frame = next;
                e->av1_host_cap = bytes;
            }
            if (e->sync() || e->d2h(e->av1_host_frame, y_va, bytes)) return NV_ENC_ERR_INVALID_PARAM;
            av1_y = e->av1_host_frame;
            av1_uv = e->av1_host_frame + (size_t)y_pitch * (size_t)e->height;
            av1_stride = (uint32_t)y_pitch;
            av1_bd = 8;
            e->bit_depth = 8;
        }
    } else if (ib->is_registered && ib->dev_ptr) {
        y_va = ib->dev_ptr;
        uv_va = y_va + (size_t)y_pitch * (size_t)e->height;
    } else {
        size_t need = pi.need_bytes;
        if (!is_p010_in && need <= e->d_nv12_sz) {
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
        uv_va = y_va + (size_t)y_pitch * (size_t)e->height;
    }

    int use_2pass_plan = (e->has_2pass && e->has_lookahead &&
        (e->cfg_2pass.multi_pass != 0 || e->cfg_2pass.frame_interval_p > 1));
    gcl_enc_planned_frame_t planned;
    memset(&planned, 0, sizeof(planned));
    uint32_t eff_pic_flags = picFlags;
    if (e->has_fine_cfg && gcl_nvenc_lookahead_take_idr_rs(&e->la_state)) {
        eff_pic_flags |= 0x2U; /* Adaptive IDR on abrupt scene cut */
    }
    if (use_2pass_plan) {
        gcl_enc_lookahead_entry_t la_in;
        memset(&la_in, 0, sizeof(la_in));
        la_in.display_order = e->la_display_order++;
        la_in.pts = (int64_t)inTs;
        la_in.complexity_q8 = e->has_fine_cfg && e->la_state.rolling_complexity > 0
            ? (uint32_t)(((uint64_t)e->la_state.last_avg_activity * 256ULL) / 1536ULL)
            : 256U;
        if (la_in.complexity_q8 < 64U) la_in.complexity_q8 = 64U;
        if (la_in.complexity_q8 > 1024U) la_in.complexity_q8 = 1024U;
        la_in.force_idr = ((eff_pic_flags & 0x3U) != 0) ? 1U : 0U;
        gcl_enc_lookahead_plan_sync_rs(&e->lookahead, &la_in, &planned);
        if (planned.pic_type == 3U /* PIC_TYPE_IDR */) {
            eff_pic_flags |= 0x2U;
        }
        uint64_t budget_bits = 0;
        int32_t planned_qp = e->base_rc_qp;
        if (gcl_enc_2pass_plan_frame_rs(&e->rc_2pass, la_in.complexity_q8, planned.pic_type, &budget_bits, &planned_qp)) {
            e->base_rc_qp = planned_qp;
        }
    }
    gcl_enc_frame_step_t step;
    gcl_enc_decide_frame_step_rs(eff_pic_flags, e->has_ref, e->gop_len, e->frame_in_gop, e->frame_num,
                                 (e->codec == 2 || e->fn_me != NULL || e->fn_sad != NULL) ? 1 : 0,
                                 e->rc_mode, e->base_rc_qp, e->qp_intra, e->qp_inter_p, &step);
    e->cur_is_p = step.cur_is_p;
    e->frame_in_gop = step.frame_in_gop;
    e->frame_num = step.frame_num;
    int frame_qp = step.qp;
    if (e->has_fine_cfg) {
        int lo_qp = (e->rc_mode == 0U) ? 0 : e->fine_cfg.min_qp;
        int hi_qp = (e->rc_mode == 0U) ? 51 : e->fine_cfg.max_qp;
        frame_qp += e->fine_cfg.preset.qp_bias;
        if (e->rc_mode != 0U && e->fine_cfg.enable_lookahead) {
            frame_qp += e->la_state.last_qp_offset;
        }
        if (e->fine_cfg.enable_spatial_aq || e->fine_cfg.enable_temporal_aq) {
            frame_qp = gcl_nvenc_aq_modulate_qp_rs(
                frame_qp,
                (int32_t)e->fine_cfg.enable_spatial_aq,
                (uint32_t)e->fine_cfg.aq_strength,
                (int32_t)e->fine_cfg.enable_temporal_aq,
                e->la_state.last_avg_activity,
                e->la_state.last_motion_ratio_q8,
                lo_qp,
                hi_qp);
        } else {
            if (frame_qp < lo_qp) frame_qp = lo_qp;
            if (frame_qp > hi_qp) frame_qp = hi_qp;
        }
    }
    e->qp = frame_qp;

    size_t pos = 0;
    uint32_t frame_non_skip = (uint32_t)e->total_mbs;
    if (e->codec == 2) {
        int is_kf = !e->cur_is_p;
        uint32_t q_idx;
        if (e->rc_mode != 0U && e->av1_rc_ready && e->avg_bitrate > 0U) {
            q_idx = gcl_av1_rc_next_q_idx_rs(&e->av1_rc, is_kf);
            e->qp = (int)((q_idx + 2U) >> 2);
            if (e->qp < 1) e->qp = 1;
            if (e->qp > 63) e->qp = 63;
        } else {
            int q_raw = e->qp * 4;
            if (q_raw < 4) q_raw = 4;
            if (q_raw > 252) q_raw = 252;
            q_idx = (uint32_t)q_raw;
        }
        if (!av1_y || !av1_uv) return NV_ENC_ERR_INVALID_PARAM;
        uint32_t preset_skip_q8 = e->has_fine_cfg ? e->fine_cfg.preset.skip_scale_q8 : 256U;
        uint32_t taq_skip_q8 = e->has_fine_cfg
            ? gcl_nvenc_aq_skip_scale_rs((int32_t)e->fine_cfg.enable_temporal_aq, e->la_state.last_motion_ratio_q8)
            : 256U;
        uint32_t av1_skip_q8 = (uint32_t)(((uint64_t)preset_skip_q8 * (uint64_t)taq_skip_q8) >> 8);
        if (av1_skip_q8 == 0U) av1_skip_q8 = 256U;

        int ref_i = e->av1_ref_idx & 1;
        int rec_i = is_kf ? 0 : (ref_i ^ 1);
        size_t frame_obu_off = 0;
        size_t hdr_len = gcl_av1_write_frame_hdr_vui_rs(
            bs->data, bs->cap,
            (uint32_t)e->width, (uint32_t)e->height,
            (uint32_t)av1_bd, q_idx, is_kf,
            e->av1_tile_cols_log2, e->av1_tile_rows_log2,
            e->vui_full_range, e->vui_primaries, e->vui_transfer, e->vui_matrix,
            &frame_obu_off);
        if (hdr_len == 0 || hdr_len >= bs->cap) {
            snprintf(e->last_err, sizeof(e->last_err), "AV1 header write failed (hdr_len=%zu)", hdr_len);
            return NV_ENC_ERR_INVALID_PARAM;
        }

        e->av1_cur_y = av1_y;
        e->av1_cur_uv = av1_uv;
        e->av1_cur_stride = av1_stride;
        e->av1_cur_ref_y = is_kf ? NULL : e->av1_recon_y[ref_i];
        e->av1_cur_ref_uv = is_kf ? NULL : e->av1_recon_uv[ref_i];
        e->av1_cur_recon_y = e->av1_recon_y[rec_i];
        e->av1_cur_recon_uv = e->av1_recon_uv[rec_i];
        e->av1_cur_bd = (uint32_t)av1_bd;
        e->av1_cur_q_idx = q_idx;
        e->av1_cur_is_kf = is_kf;
        e->av1_cur_skip_q8 = av1_skip_q8;

        int nt = e->num_threads;
        if (nt > (int)e->av1_num_tiles) nt = (int)e->av1_num_tiles;
        if (nt < 1) nt = 1;
        e->next_row = 0;
        if (e->work && nt > 1) {
            for (int i = 1; i < nt; i++) SubmitThreadpoolWork(e->work);
        }
        gcl_enc_worker(NULL, e, NULL);
        if (e->work && nt > 1) WaitForThreadpoolWorkCallbacks(e->work, FALSE);

        pos = gcl_av1_assemble_frame_obu_rs(
            bs->data, bs->cap, hdr_len, frame_obu_off,
            (const uint8_t *const *)e->av1_tile_bufs,
            e->av1_tile_lens, e->av1_num_tiles);
        if (pos == 0 || pos > bs->cap) {
            snprintf(e->last_err, sizeof(e->last_err), "AV1 tile assemble failed (pos=%zu)", pos);
            return NV_ENC_ERR_INVALID_PARAM;
        }
        e->av1_ref_idx = rec_i;
        if (is_kf) e->has_ref = 1;
        goto post_encode;
    }

    uint32_t preset_skip_q8 = e->has_fine_cfg ? e->fine_cfg.preset.skip_scale_q8 : 256U;
    /* Under bitrate-constrained VBR/CBR at elevated QP, smoothly relax restrictive
     * preset skip scaling (e.g. P7=144) toward 256 so noise blocks skip cleanly instead of
     * burning header/MV bits and pinning QP at 51. */
    int skip_relax_qp = (e->codec == 1) ? 40 : 36;
    if (e->rc_mode != 0U && e->qp > skip_relax_qp && preset_skip_q8 > 0U && preset_skip_q8 < 256U) {
        uint32_t t = (uint32_t)(e->qp - skip_relax_qp);
        if (t > 10U) t = 10U;
        preset_skip_q8 = preset_skip_q8 + ((256U - preset_skip_q8) * t) / 10U;
    }
    uint32_t taq_skip_q8 = e->has_fine_cfg
        ? gcl_nvenc_aq_skip_scale_rs((int32_t)e->fine_cfg.enable_temporal_aq, e->la_state.last_motion_ratio_q8)
        : 256U;
    uint64_t comb_skip_q8 = ((uint64_t)preset_skip_q8 * (uint64_t)taq_skip_q8) >> 8;
    int me_radius = e->has_fine_cfg ? e->fine_cfg.preset.me_radius : 16;
    int aq_str = (e->has_fine_cfg && e->fine_cfg.enable_spatial_aq) ? (int)e->fine_cfg.aq_strength : 0;

    LARGE_INTEGER prof_t0 = {0}, prof_t_gpu = {0}, prof_t_d2h = {0}, prof_t_end = {0};
    size_t frame_d2h_bytes = 0;
    if (e->profile_enabled) QueryPerformanceCounter(&prof_t0);

    int uv_pitch = y_pitch;
    int use_compact = (e->cur_is_p && e->fn_compact && e->fn_zero_u32 &&
                       e->d_compact_mbs && e->h_compact_mbs && e->max_compact > 0);
    int zero_mv_after_meta = 0;

    if (e->codec == 1) {
        /* GPU HEVC 8-bit & 10-bit closed-loop encode (bit-exact VRAM reconstruction) */
        int bd = e->bit_depth;
        int bps = (bd >= 10) ? 2 : 1;
        int ref_p = e->mb_w * 16 * bps;
        size_t ref_y_bytes = (size_t)ref_p * (size_t)(e->mb_h * 16);
        if (e->cur_is_p) {
            e->hevc_poc = (e->hevc_poc + 1) & 0xFF;
            if (e->fn_zero_u32) {
                void *zargs[] = { &e->d_non_skip_count };
                if (e->launch(e->fn_zero_u32, 1, 1, 1, 1, 1, 1, 0, NULL, zargs, NULL) != 0)
                    return NV_ENC_ERR_INVALID_PARAM;
            }
            CUdeviceptr ref_y = e->d_ref_nv12;
            CUdeviceptr ref_uv = e->d_ref_nv12 + ref_y_bytes;
            CUdeviceptr rec_y = e->d_recon;
            CUdeviceptr rec_uv = e->d_recon + ref_y_bytes;
            int base_thr_y = (gcl_enc_skip_sad_y(e->qp, e->rc_mode) * 3) >> 2;
            if (e->rc_mode != 0U && e->qp > 42) {
                base_thr_y += (e->qp - 42) * 32;
            }
            base_thr_y <<= (bd - 8);
            int thr_y = (int)(((uint64_t)base_thr_y * comb_skip_q8) >> 8);
            int thr_uv = (thr_y * 3) >> 3;
            void *hargs[] = {
                &y_va, &y_pitch, &uv_va, &uv_pitch,
                &ref_y, &ref_p, &ref_uv, &ref_p,
                &rec_y, &ref_p, &rec_uv, &ref_p,
                &e->d_y_ac, &e->d_uv_ac,
                &e->d_mb_skip, &e->d_mb_mv,
                &e->mb_w, &e->mb_h, &e->width, &e->height, &e->qp,
                &thr_y, &thr_uv, &bd, &is_p010_in,
                &me_radius, &aq_str, &e->d_non_skip_count
            };
            if (e->launch(e->fn_hevc_inter, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, hargs, NULL) != 0)
                return NV_ENC_ERR_INVALID_PARAM;
            if (e->fn_hevc_deblock_ver && e->fn_hevc_deblock_hor && e->qp >= 16) {
                int is_intra_f = 0;
                int across_slices = 1;
                void *dvargs[] = {
                    &rec_y, &ref_p, &rec_uv, &ref_p,
                    &e->d_y_ac, &e->d_mb_skip, &e->d_mb_mv,
                    &e->mb_w, &e->mb_h, &e->qp, &bd, &is_intra_f
                };
                void *dhargs[] = {
                    &rec_y, &ref_p, &rec_uv, &ref_p,
                    &e->d_y_ac, &e->d_mb_skip, &e->d_mb_mv,
                    &e->mb_w, &e->mb_h, &e->qp, &bd, &is_intra_f, &across_slices
                };
                if (e->launch(e->fn_hevc_deblock_ver, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, dvargs, NULL) != 0 ||
                    e->launch(e->fn_hevc_deblock_hor, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, dhargs, NULL) != 0)
                    return NV_ENC_ERR_INVALID_PARAM;
            }
            /* Swap ref and recon surfaces */
            CUdeviceptr old_ref = e->d_ref_nv12;
            e->d_ref_nv12 = e->d_recon;
            e->d_recon = old_ref;
            if (use_compact) {
                void *cargs[] = {
                    &e->d_mb_skip, &e->d_y_ac, &e->d_y_dc, &e->d_uv_ac, &e->d_uv_dc,
                    &e->d_compact_mbs, &e->d_non_skip_count, &e->total_mbs, &e->max_compact
                };
                if (e->launch(e->fn_compact, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, cargs, NULL) != 0)
                    return NV_ENC_ERR_INVALID_PARAM;
            }
        } else {
            e->hevc_poc = 0;
            CUdeviceptr ref_y = e->d_ref_nv12;
            CUdeviceptr ref_uv = e->d_ref_nv12 + ref_y_bytes;
            void *hargs[] = {
                &y_va, &y_pitch, &uv_va, &uv_pitch,
                &ref_y, &ref_p, &ref_uv, &ref_p,
                &e->d_y_ac, &e->d_uv_ac,
                &e->mb_w, &e->mb_h, &e->width, &e->height,
                &e->qp, &bd, &is_p010_in
            };
            if (e->launch(e->fn_hevc_intra, (unsigned)e->mb_h, 1, 1, 32, 1, 1, 0, NULL, hargs, NULL) != 0)
                return NV_ENC_ERR_INVALID_PARAM;
            if (e->fn_hevc_deblock_ver && e->fn_hevc_deblock_hor && e->qp >= 16) {
                int is_intra_f = 1;
                int across_slices = 1;
                void *dvargs[] = {
                    &ref_y, &ref_p, &ref_uv, &ref_p,
                    &e->d_y_ac, &e->d_mb_skip, &e->d_mb_mv,
                    &e->mb_w, &e->mb_h, &e->qp, &bd, &is_intra_f
                };
                void *dhargs[] = {
                    &ref_y, &ref_p, &ref_uv, &ref_p,
                    &e->d_y_ac, &e->d_mb_skip, &e->d_mb_mv,
                    &e->mb_w, &e->mb_h, &e->qp, &bd, &is_intra_f, &across_slices
                };
                if (e->launch(e->fn_hevc_deblock_ver, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, dvargs, NULL) != 0 ||
                    e->launch(e->fn_hevc_deblock_hor, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, dhargs, NULL) != 0)
                    return NV_ENC_ERR_INVALID_PARAM;
            }
            e->has_ref = 1;
        }
    } else if (e->cur_is_p && e->fn_me) {
        /* Phase 4: Single-pass GPU 3-step Motion Estimation + Skip/P_L0_16x16/I_16x16 + 4x4 FDCT/Quant! */
        if (e->fn_zero_u32) {
            void *zargs[] = { &e->d_non_skip_count };
            if (e->launch(e->fn_zero_u32, 1, 1, 1, 1, 1, 1, 0, NULL, zargs, NULL) != 0)
                return NV_ENC_ERR_INVALID_PARAM;
        }
        CUdeviceptr ref_y = e->d_ref_nv12;
        int ref_p = e->d_recon ? e->mb_w * 16 : e->width;
        CUdeviceptr ref_uv = e->d_ref_nv12 + (size_t)ref_p * e->height;
        int base_thr_y = gcl_enc_skip_sad_y(e->qp, e->rc_mode);
        if (e->rc_mode != 0U && e->qp > 34) {
            base_thr_y += (e->qp - 34) * 64;
        }
        int thr_y = (int)(((uint64_t)base_thr_y * comb_skip_q8) >> 8);
        int thr_uv = (thr_y * 3) >> 3;
        void *margs[] = {
            &y_va, &y_pitch, &uv_va, &uv_pitch,
            &ref_y, &ref_p, &ref_uv, &ref_p,
            &e->d_y_ac, &e->d_y_dc, &e->d_uv_ac, &e->d_uv_dc,
            &e->d_mb_skip, &e->d_mb_mv,
            &e->mb_w, &e->mb_h, &e->width, &e->height, &e->qp,
            &thr_y, &thr_uv,
            &me_radius, &aq_str, &e->d_non_skip_count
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
        if (use_compact) {
            void *cargs[] = {
                &e->d_mb_skip, &e->d_y_ac, &e->d_y_dc, &e->d_uv_ac, &e->d_uv_dc,
                &e->d_compact_mbs, &e->d_non_skip_count, &e->total_mbs, &e->max_compact
            };
            if (e->launch(e->fn_compact, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, cargs, NULL) != 0)
                return NV_ENC_ERR_INVALID_PARAM;
        }
    } else {
        if (e->cur_is_p) {
            if (use_compact) {
                void *zargs[] = { &e->d_non_skip_count };
                if (e->launch(e->fn_zero_u32, 1, 1, 1, 1, 1, 1, 0, NULL, zargs, NULL) != 0)
                    return NV_ENC_ERR_INVALID_PARAM;
            }
            CUdeviceptr ref_y = e->d_ref_nv12;
            CUdeviceptr ref_uv = e->d_ref_nv12 + (size_t)e->width * e->height;
            int ref_p = e->width;
            int thr_y = gcl_enc_skip_sad_y(e->qp, e->rc_mode);
            int thr_uv = (thr_y * 3) >> 3;
            void *sargs[] = {
                &y_va, &y_pitch, &uv_va, &uv_pitch,
                &ref_y, &ref_p, &ref_uv, &ref_p,
                &e->d_mb_skip, &e->mb_w, &e->mb_h, &e->width, &e->height,
                &thr_y, &thr_uv
            };
            if (e->launch(e->fn_sad, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, sargs, NULL)) return NV_ENC_ERR_INVALID_PARAM;
            zero_mv_after_meta = 1;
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
        if (use_compact) {
            void *cargs[] = {
                &e->d_mb_skip, &e->d_y_ac, &e->d_y_dc, &e->d_uv_ac, &e->d_uv_dc,
                &e->d_compact_mbs, &e->d_non_skip_count, &e->total_mbs, &e->max_compact
            };
            if (e->launch(e->fn_compact, (unsigned)e->total_mbs, 1, 1, 32, 1, 1, 0, NULL, cargs, NULL) != 0)
                return NV_ENC_ERR_INVALID_PARAM;
        }
    }

    if (e->profile_enabled) {
        if (e->sync()) return NV_ENC_ERR_INVALID_PARAM;
        QueryPerformanceCounter(&prof_t_gpu);
    }

    if (e->cur_is_p) {
        /* 1 coalesced D2H for mb_skip + mb_mv + non_skip_count */
        if (e->d2h(e->h_meta_slab, e->d_meta_slab, e->meta_slab_sz)) return NV_ENC_ERR_INVALID_PARAM;
        frame_d2h_bytes += e->meta_slab_sz;
        if (zero_mv_after_meta) memset(e->h_mb_mv, 0, e->mb_mv_sz);
        if (use_compact) {
            uint32_t ns = *e->h_non_skip_count;
            frame_non_skip = ns <= (uint32_t)e->total_mbs ? ns : (uint32_t)e->total_mbs;
            if (ns == 0u) {
                /* 100% skip frame: zero coefficient D2H required */
            } else if ((int)ns < e->max_compact) {
                size_t compact_bytes = (size_t)ns * sizeof(gcl_compact_mb_t);
                if (e->d2h(e->h_compact_mbs, e->d_compact_mbs, compact_bytes))
                    return NV_ENC_ERR_INVALID_PARAM;
                frame_d2h_bytes += compact_bytes;
                for (uint32_t i = 0; i < ns; i++) {
                    const gcl_compact_mb_t *src = &e->h_compact_mbs[i];
                    uint32_t mb = src->mb_idx;
                    if (mb < (uint32_t)e->total_mbs) {
                        memcpy(e->h_y_ac  + (size_t)mb * 256, src->y_ac,  sizeof(src->y_ac));
                        memcpy(e->h_y_dc  + (size_t)mb * 16,  src->y_dc,  sizeof(src->y_dc));
                        memcpy(e->h_uv_ac + (size_t)mb * 128, src->uv_ac, sizeof(src->uv_ac));
                        memcpy(e->h_uv_dc + (size_t)mb * 8,   src->uv_dc, sizeof(src->uv_dc));
                    }
                }
            } else {
                /* High-motion P-frame (>=75% non-skip): 1 coalesced D2H of full coeff slab */
                if (e->d2h(e->h_coeff_slab, e->d_coeff_slab, e->coeff_slab_sz))
                    return NV_ENC_ERR_INVALID_PARAM;
                frame_d2h_bytes += e->coeff_slab_sz;
            }
        } else {
            if (e->d2h(e->h_coeff_slab, e->d_coeff_slab, e->coeff_slab_sz))
                return NV_ENC_ERR_INVALID_PARAM;
            frame_d2h_bytes += e->coeff_slab_sz;
        }
    } else {
        /* I-frame: 1 coalesced D2H of full coeff slab (y_ac + uv_ac + y_dc + uv_dc) */
        if (e->d2h(e->h_coeff_slab, e->d_coeff_slab, e->coeff_slab_sz))
            return NV_ENC_ERR_INVALID_PARAM;
        frame_d2h_bytes += e->coeff_slab_sz;
    }
    if (e->sync()) return NV_ENC_ERR_INVALID_PARAM;
    if (e->profile_enabled) QueryPerformanceCounter(&prof_t_d2h);

    /* Parallel multi-slice entropy coding:
     * For H.264 Main CABAC P-frames, group MB rows into 8 multi-row slices for 2D CABAC/MV/deblock. */
    e->h264_mr_slices = 0;
    int nt = e->num_threads;
    if (e->codec == 0 && e->cur_is_p && e->has_fine_cfg && e->fine_cfg.eff_entropy_mode == 1U &&
        e->mb_h >= 16 && e->mb_w <= 512 && e->fn_recon_mr && e->fn_deblock_slice && e->mr_slice_bufs[0]) {
        int ns = 45;
        if (ns > e->mb_h / 2) ns = e->mb_h / 2;
        if (ns < 1) ns = 1;
        e->h264_mr_slices = ns;
        if (nt > ns) nt = ns;
    } else {
        int max_nt = e->mb_h / 4;
        if (max_nt < 1) max_nt = 1;
        if (nt > max_nt) nt = max_nt;
    }
    e->next_row = 0;
    if (e->work) for (int i=1;i<nt;i++) SubmitThreadpoolWork(e->work);
    gcl_enc_worker(NULL,e,NULL);
    if (e->work) WaitForThreadpoolWorkCallbacks(e->work,FALSE);

    /* OUTPUT_SPSPPS alone does not force an IDR. */
    pos = !step.emit_sps_pps ? 0 : (
        (e->codec == 1)
            ? gcl_hevc_write_vps_sps_pps_vui(bs->data, bs->cap, e->width, e->height, e->fps_num, e->fps_den, e->bit_depth, e->vui_full_range, e->vui_primaries, e->vui_transfer, e->vui_matrix)
            : ((e->has_fine_cfg && e->fine_cfg.eff_entropy_mode == 1U)
                ? gcl_h264_write_sps_pps_cabac_vui(bs->data, bs->cap, e->width, e->height, e->fps_num, e->fps_den, e->vui_full_range, e->vui_primaries, e->vui_transfer, e->vui_matrix)
                : gcl_h264_write_sps_pps_vui(bs->data, bs->cap, e->width, e->height, e->fps_num, e->fps_den, e->vui_full_range, e->vui_primaries, e->vui_transfer, e->vui_matrix))
    );
    if (pos > bs->cap) return NV_ENC_ERR_INVALID_PARAM;
    if (e->codec == 0 && e->h264_mr_slices > 0) {
        for (int s = 0; s < e->h264_mr_slices; s++) {
            if (!e->mr_slice_lens[s] || e->mr_slice_lens[s] > e->mr_slice_cap || e->mr_slice_lens[s] > bs->cap - pos)
                return NV_ENC_ERR_INVALID_PARAM;
            memcpy(bs->data + pos, e->mr_slice_bufs[s], e->mr_slice_lens[s]);
            pos += e->mr_slice_lens[s];
        }
    } else {
        for (int r = 0; r < e->mb_h; r++) {
            if (!e->row_lens[r] || e->row_lens[r] > e->row_cap || e->row_lens[r] > bs->cap - pos)
                return NV_ENC_ERR_INVALID_PARAM;
            memcpy(bs->data + pos, e->row_bufs[r], e->row_lens[r]);
            pos += e->row_lens[r];
        }
    }
    if (e->codec == 0 && e->d_recon && enc_reconstruct(e)) { e->has_ref=0; return NV_ENC_ERR_INVALID_PARAM; }
    if (e->profile_enabled) {
        QueryPerformanceCounter(&prof_t_end);
        double inv_f = e->prof_freq.QuadPart > 0 ? (1000.0 / (double)e->prof_freq.QuadPart) : 0.0;
        double gpu_ms   = (double)(prof_t_gpu.QuadPart - prof_t0.QuadPart) * inv_f;
        double d2h_ms   = (double)(prof_t_d2h.QuadPart - prof_t_gpu.QuadPart) * inv_f;
        double cavlc_ms = (double)(prof_t_end.QuadPart - prof_t_d2h.QuadPart) * inv_f;
        double total_ms = (double)(prof_t_end.QuadPart - prof_t0.QuadPart) * inv_f;
        double skip_pct = e->total_mbs > 0
            ? (100.0 * (double)(e->total_mbs - (int)frame_non_skip) / (double)e->total_mbs)
            : 0.0;
        double d2h_mb   = (double)frame_d2h_bytes / (1024.0 * 1024.0);
        e->prof_gpu_ms       += gpu_ms;
        e->prof_d2h_ms       += d2h_ms;
        e->prof_cavlc_ms     += cavlc_ms;
        e->prof_total_ms     += total_ms;
        e->prof_skip_pct_sum += skip_pct;
        e->prof_d2h_mb_sum   += d2h_mb;
        e->prof_frames++;
        if ((e->prof_frames % 100ULL) == 0ULL) {
            fprintf(stderr,
                "[GCL6 NVENC PROFILE] frames=%llu (%dx%d nt=%d) avg: gpu_ms=%.2f d2h_ms=%.2f cavlc_ms=%.2f total_ms=%.2f skip_pct=%.1f%% d2h_mb=%.2f\n",
                (unsigned long long)e->prof_frames, e->width, e->height, nt,
                e->prof_gpu_ms / 100.0, e->prof_d2h_ms / 100.0,
                e->prof_cavlc_ms / 100.0, e->prof_total_ms / 100.0,
                e->prof_skip_pct_sum / 100.0, e->prof_d2h_mb_sum / 100.0);
            fflush(stderr);
            e->prof_gpu_ms = e->prof_d2h_ms = e->prof_cavlc_ms = e->prof_total_ms = 0.0;
            e->prof_skip_pct_sum = e->prof_d2h_mb_sum = 0.0;
        }
    }
post_encode:
    bs->sz = pos;
    bs->frame_idx = frameIdx;
    bs->num_slices = (e->codec == 2) ? 1U : ((e->codec == 0 && e->h264_mr_slices > 0) ? (uint32_t)e->h264_mr_slices : (uint32_t)e->mb_h);
    bs->timestamp = inTs;
    bs->duration = inDur;
    bs->avg_qp = (uint32_t)e->qp;
    bs->pic_type = use_2pass_plan
        ? (e->cur_is_p ? planned.pic_type : 0x3U)
        : (e->cur_is_p ? 0x0U /* NV_ENC_PIC_TYPE_P */ : 0x3U /* NV_ENC_PIC_TYPE_IDR */);
    /* Update Lookahead & Scene-Cut Analyzer with GPU-measured activity, SAD, skip_pct, and frame bytes */
    uint32_t la_cx_q8 = 256U;
    if (e->has_fine_cfg) {
        uint16_t skip_pm = 0U;
        uint32_t avg_act = e->la_state.last_avg_activity;
        uint32_t avg_sad = (uint32_t)(pos >> 4);
        if (e->cur_is_p && e->total_mbs > 0) {
            uint32_t skipped = (uint32_t)e->total_mbs - frame_non_skip;
            skip_pm = (uint16_t)((skipped * 1000U) / (uint32_t)e->total_mbs);
            if (e->h_non_skip_count) {
                uint32_t act_sum = e->h_non_skip_count[1];
                uint32_t sad_sum = e->h_non_skip_count[2];
                if (act_sum > 0U) avg_act = act_sum / (uint32_t)e->total_mbs;
                if (sad_sum > 0U) avg_sad = sad_sum / (uint32_t)e->total_mbs;
            }
        }
        uint32_t frame_cx = (uint32_t)(pos > 0xFFFFFFFFULL ? 0xFFFFFFFFU : pos);
        if (frame_cx == 0U) frame_cx = 1U;
        gcl_la_decision_t la_dec;
        memset(&la_dec, 0, sizeof(la_dec));
        if (gcl_nvenc_lookahead_update_rs(&e->la_state, skip_pm, frame_cx, avg_sad, avg_act,
                                          !e->cur_is_p ? 1 : 0, &la_dec)) {
            e->last_budget_scale_q8 = la_dec.budget_scale_q8;
            if (e->la_state.rolling_complexity > 0U) {
                uint64_t r = ((uint64_t)frame_cx * 256ULL) / (uint64_t)e->la_state.rolling_complexity;
                if (r < 64ULL) r = 64ULL;
                if (r > 1024ULL) r = 1024ULL;
                la_cx_q8 = (uint32_t)r;
            }
        }
    }
    /* Frame-level CBR/VBR QP feedback controller (AV1 RC / Two-Pass VBV + Lookahead + running bitrate) */
    e->rc_total_bits += (uint64_t)pos * 8ULL;
    e->rc_total_frames += 1ULL;
    if (e->codec == 2 && e->rc_mode != 0U && e->av1_rc_ready && e->avg_bitrate > 0U) {
        uint32_t next_q = gcl_av1_rc_update_rs(&e->av1_rc, (uint64_t)pos * 8ULL, !e->cur_is_p ? 1 : 0);
        e->base_rc_qp = (int)((next_q + 2U) >> 2);
        if (e->base_rc_qp < 1) e->base_rc_qp = 1;
        if (e->base_rc_qp > 63) e->base_rc_qp = 63;
    } else if (e->has_2pass && (e->cfg_2pass.multi_pass != 0 || use_2pass_plan) && (e->rc_mode == 1U || e->rc_mode == 2U)) {
        int next_qp = gcl_enc_2pass_commit_frame_rs(&e->rc_2pass, (uint64_t)pos * 8ULL, la_cx_q8, bs->pic_type == 0x3U);
        if (next_qp >= 0) e->base_rc_qp = next_qp;
    } else if (e->has_fine_cfg) {
        uint32_t eff_scale_q8 = e->last_budget_scale_q8 ? e->last_budget_scale_q8 : 256U;
        if ((e->rc_mode == 1U || e->rc_mode == 2U) && e->avg_bitrate > 0U && e->rc_total_frames >= 4ULL) {
            uint64_t fn_u = e->fps_num ? (uint64_t)e->fps_num : 30ULL;
            uint64_t fd_u = e->fps_den ? (uint64_t)e->fps_den : 1ULL;
            uint64_t target_total_bits = (e->rc_total_frames * (uint64_t)e->avg_bitrate * fd_u) / fn_u;
            if (target_total_bits > 0ULL) {
                if (e->rc_total_bits * 100ULL < target_total_bits * 92ULL) {
                    /* Running average below target: allow QP to relax and use available bits for higher PSNR */
                    eff_scale_q8 = (eff_scale_q8 * 296U) >> 8;
                    if (eff_scale_q8 > 340U) eff_scale_q8 = 340U;
                } else if (e->rc_total_bits * 100ULL > target_total_bits * 112ULL) {
                    /* Running average above target: tighten bit budget to converge */
                    eff_scale_q8 = (eff_scale_q8 * 224U) >> 8;
                    if (eff_scale_q8 < 180U) eff_scale_q8 = 180U;
                }
            }
        }
        e->base_rc_qp = gcl_nvenc_adjust_frame_qp_fine_rs(
            e->base_rc_qp, e->rc_mode, e->avg_bitrate, e->fine_cfg.max_bitrate,
            e->fps_num, e->fps_den, pos, eff_scale_q8,
            e->fine_cfg.min_qp, e->fine_cfg.max_qp);
    } else {
        e->base_rc_qp = gcl_enc_adjust_frame_qp_rs(e->base_rc_qp, e->rc_mode, e->avg_bitrate, e->fps_num, e->fps_den, pos);
    }
    e->qp = e->base_rc_qp;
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
    if (e->codec == 2) {
        if (!dst || !cap) return NV_ENC_ERR_INVALID_PARAM;
        size_t n = gcl_av1_write_seq_hdr_vui_rs(dst, cap, (uint32_t)e->width, (uint32_t)e->height, (uint32_t)e->bit_depth, e->vui_full_range, e->vui_primaries, e->vui_transfer, e->vui_matrix);
        if (!n || n > cap) return NV_ENC_ERR_INVALID_PARAM;
        if (out_sz) *out_sz = (uint32_t)n;
        return NV_ENC_SUCCESS;
    }
    if (dst && cap) {
        size_t n = (e->codec == 1)
            ? gcl_hevc_write_vps_sps_pps_vui(dst, cap, e->width, e->height, e->fps_num, e->fps_den, e->bit_depth, e->vui_full_range, e->vui_primaries, e->vui_transfer, e->vui_matrix)
            : ((e->has_fine_cfg && e->fine_cfg.eff_entropy_mode == 1U)
                ? gcl_h264_write_sps_pps_cabac_vui(dst, cap, e->width, e->height, e->fps_num, e->fps_den, e->vui_full_range, e->vui_primaries, e->vui_transfer, e->vui_matrix)
                : gcl_h264_write_sps_pps_vui(dst, cap, e->width, e->height, e->fps_num, e->fps_den, e->vui_full_range, e->vui_primaries, e->vui_transfer, e->vui_matrix));
        if (!n || n > cap) return NV_ENC_ERR_INVALID_PARAM;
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
    memcpy(e->preset_guid, ip + 0x14, 16);
    e->tuning_info = *(uint32_t *)(ip + 0x88);
    uint32_t initFlags = *(uint32_t *)(ip + 0x44);
    int weighted_pred = (initFlags & 0x10U) ? 1 : 0;
    const uint8_t *encCfg = *(const uint8_t **)(ip + 0x58);
    if (encCfg) enc_apply_config(e, encCfg, weighted_pred);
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
    if (e->owned_primary_ctx && e->primary_ctx_release) e->primary_ctx_release(0);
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
