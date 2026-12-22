#ifndef GCL_H264_CAVLC_H
#define GCL_H264_CAVLC_H

#include <stdint.h>
#include <stddef.h>

/* Thin C header backed completely by pure no_std Rust crate win/gcl_video_rs (gcl_video_rs.lib). */

static inline int gcl_h264_clip255(int v) { return v < 0 ? 0 : (v > 255 ? 255 : v); }

#ifdef __cplusplus
extern "C" {
#endif

size_t gcl_h264_ebsp_to_rbsp(const uint8_t *src, size_t src_len, uint8_t *dst);

int gcl_h264_find_next_nal(
    const uint8_t *buf, size_t len, size_t start,
    size_t *out_sc_pos, size_t *out_nal_start, size_t *out_next_pos, uint8_t *out_nal_type);

int gcl_h264_is_row_sps(const uint8_t *nal_bytes, size_t len);

int gcl_h264_parse_pps_info(
    const uint8_t *nal_bytes, size_t len, int *out_cabac, int *out_row_pps);

int gcl_h264_check_row_slice_hdr(
    const uint8_t *ebsp, size_t len, uint8_t nal_hdr, uint32_t expected_first_mb);

int gcl_h264_validate_row_frame(
    int row_sps, int row_pps, int cabac, int mb_w, int mb_h,
    const uint8_t *buf, size_t buf_len, uint32_t end,
    const uint32_t *offs, uint32_t count);

size_t gcl_h264_write_sps_pps(
    uint8_t *out, size_t cap, int w, int h, uint32_t fps_num, uint32_t fps_den);

int gcl_h264_parse_sps(
    const uint8_t *ebsp, size_t ebsp_len,
    int *out_w, int *out_h, uint32_t *fps_n, uint32_t *fps_d, int *square);

size_t gcl_h264_encode_row_slice(
    uint8_t *out, size_t cap,
    int16_t *y_ac, const int16_t *y_dc,
    int16_t *uv_ac, const int16_t *uv_dc,
    uint8_t *recon_y, uint8_t *recon_uv,
    int mb_w, int mb_y, int qp, int idr_pic_id);

size_t gcl_h264_encode_p_row_slice(
    uint8_t *out, size_t cap,
    int16_t *y_ac, const int16_t *y_dc,
    int16_t *uv_ac, const int16_t *uv_dc,
    uint8_t *recon_y, uint8_t *recon_uv,
    const uint8_t *mb_mode, const int16_t *mb_mv,
    int mb_w, int mb_y, int qp, int frame_num);

int gcl_h264_decode_slice(
    const uint8_t *ebsp, size_t ebsp_len,
    uint8_t *rbsp_scratch,
    int16_t *y_q, int16_t *uv_q,
    uint8_t *y_pred, uint8_t *uv_pred,
    uint8_t *mb_mode, int16_t *mb_mv,
    int is_idr,
    int mb_w, int mb_h, int pps_init_qp);

#ifdef __cplusplus
}
#endif

#endif /* GCL_H264_CAVLC_H */
