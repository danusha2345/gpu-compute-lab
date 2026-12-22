#ifndef GCL_H264_CAVLC_H
#define GCL_H264_CAVLC_H

#include <stdint.h>
#include <stddef.h>
#include <string.h>

/* Thin C header backed by pure no_std Rust crate win/gcl_video_rs (gcl_video_rs.lib). */

static inline int gcl_h264_clip255(int v) { return v < 0 ? 0 : (v > 255 ? 255 : v); }

/* ===== Bitreader on RBSP (kept inline for slice/VUI header peeking in gcl_nvcuvid.c) ===== */
typedef struct {
    const uint8_t *buf;
    size_t len;
    size_t byte_pos;
    int bit_pos; /* 0..7 from MSB */
} gcl_br_t;

static inline void gcl_br_init(gcl_br_t *r, const uint8_t *buf, size_t len) {
    r->buf = buf; r->len = len; r->byte_pos = 0; r->bit_pos = 0;
}

static inline uint32_t gcl_br_get1(gcl_br_t *r) {
    if (r->byte_pos >= r->len) return 0;
    uint32_t b = (r->buf[r->byte_pos] >> (7 - r->bit_pos)) & 1U;
    if (++r->bit_pos == 8) { r->bit_pos = 0; r->byte_pos++; }
    return b;
}

static inline uint32_t gcl_br_get(gcl_br_t *r, int n) {
    uint32_t v = 0;
    for (int i = 0; i < n; i++) v = (v << 1) | gcl_br_get1(r);
    return v;
}

static inline uint32_t gcl_br_ue(gcl_br_t *r) {
    int z = 0;
    while (r->byte_pos < r->len && gcl_br_get1(r) == 0 && z < 31) z++;
    if (z == 0) return 0;
    return ((1U << z) - 1U) + gcl_br_get(r, z);
}

static inline int32_t gcl_br_se(gcl_br_t *r) {
    uint32_t u = gcl_br_ue(r);
    return (u & 1U) ? (int32_t)((u + 1U) >> 1) : -(int32_t)(u >> 1);
}

static inline void gcl_br_align(gcl_br_t *r) {
    if (r->bit_pos) { r->bit_pos = 0; r->byte_pos++; }
}

#ifdef __cplusplus
extern "C" {
#endif

size_t gcl_h264_ebsp_to_rbsp(const uint8_t *src, size_t src_len, uint8_t *dst);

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
