#ifndef GCL_H264_CAVLC_H
#define GCL_H264_CAVLC_H

#include <stdint.h>
#include <stddef.h>
#include <string.h>
#include <stdlib.h>

/* ===== H.264 Common Constants & Tables (ITU-T Rec. H.264 Baseline Profile) ===== */

static const int gcl_h264_MF[6][3] = {
    { 13107, 5243, 8066 },
    { 11916, 4660, 7490 },
    { 10082, 4194, 6554 },
    {  9362, 3647, 5825 },
    {  8192, 3355, 5243 },
    {  7282, 2893, 4559 },
};

static const int gcl_h264_V[6][3] = {
    { 10, 16, 13 },
    { 11, 18, 14 },
    { 13, 20, 16 },
    { 14, 23, 18 },
    { 16, 25, 20 },
    { 18, 29, 23 },
};

static const uint8_t gcl_h264_qpc[52] = {
     0, 1, 2, 3, 4, 5, 6, 7, 8, 9,10,11,12,13,14,15,
    16,17,18,19,20,21,22,23,24,25,26,27,28,29,29,30,
    31,32,32,33,34,34,35,35,36,36,37,37,37,38,38,38,
    39,39,39,39
};

static const uint8_t gcl_h264_zz4[16] = {
    0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15
};

/* H.264 16x16 luma 4x4 block scan order: blk -> (bx4, by4) in 0..3 */
static const uint8_t gcl_h264_bx4[16] = { 0,1,0,1,2,3,2,3,0,1,0,1,2,3,2,3 };
static const uint8_t gcl_h264_by4[16] = { 0,0,1,1,0,0,1,1,2,2,3,3,2,2,3,3 };
/* Inverse map: (by4<<2)|bx4 -> blk */
static const uint8_t gcl_h264_xy2blk[16] = { 0,1,4,5, 2,3,6,7, 8,9,12,13, 10,11,14,15 };

static inline int gcl_h264_clip255(int v) { return v < 0 ? 0 : (v > 255 ? 255 : v); }

/* ===== Annex-B Bitwriter with RBSP->EBSP emulation prevention ===== */
typedef struct {
    uint8_t *buf;
    size_t cap;
    size_t pos;
    uint32_t acc;
    int bits;
    int zeros;
} gcl_bw_t;

static inline void gcl_bw_init(gcl_bw_t *w, uint8_t *buf, size_t cap) {
    w->buf = buf; w->cap = cap; w->pos = 0; w->acc = 0; w->bits = 0; w->zeros = 0;
}

static inline void gcl_bw_emit_byte(gcl_bw_t *w, uint8_t b) {
    if (w->zeros >= 2 && b <= 3) {
        if (w->pos < w->cap) w->buf[w->pos] = 0x03;
        w->pos++;
        w->zeros = 0;
    }
    if (w->pos < w->cap) w->buf[w->pos] = b;
    w->pos++;
    w->zeros = (b == 0) ? (w->zeros + 1) : 0;
}

static inline void gcl_bw_put(gcl_bw_t *w, uint32_t val, int n) {
    while (n > 0) {
        int take = (n > (32 - w->bits)) ? (32 - w->bits) : n;
        int shift = n - take;
        uint32_t mask = (take == 32) ? 0xFFFFFFFFU : ((1U << take) - 1U);
        w->acc = (take == 32 ? 0U : w->acc << take) | ((val >> shift) & mask);
        w->bits += take;
        n -= take;
        while (w->bits >= 8) {
            w->bits -= 8;
            gcl_bw_emit_byte(w, (uint8_t)(w->acc >> w->bits));
        }
    }
}

static inline void gcl_bw_ue(gcl_bw_t *w, uint32_t v) {
    uint32_t code = v + 1U;
    int n = 0;
    uint32_t t = code;
    while (t >>= 1) n++;
    if (n) gcl_bw_put(w, 0, n);
    gcl_bw_put(w, code, n + 1);
}

static inline void gcl_bw_se(gcl_bw_t *w, int32_t v) {
    uint32_t ue = (v > 0) ? (uint32_t)(2 * v - 1) : (uint32_t)(-2 * v);
    gcl_bw_ue(w, ue);
}

static inline void gcl_bw_rbsp_trailing(gcl_bw_t *w) {
    gcl_bw_put(w, 1U, 1);
    int rem = (8 - (w->bits & 7)) & 7;
    if (rem) gcl_bw_put(w, 0U, rem);
    while (w->bits >= 8) {
        w->bits -= 8;
        gcl_bw_emit_byte(w, (uint8_t)(w->acc >> w->bits));
    }
}

static inline void gcl_bw_startcode(gcl_bw_t *w, uint8_t nal_hdr) {
    if (w->pos + 5 <= w->cap) {
        w->buf[w->pos++] = 0;
        w->buf[w->pos++] = 0;
        w->buf[w->pos++] = 0;
        w->buf[w->pos++] = 1;
        w->buf[w->pos++] = nal_hdr;
    } else {
        w->pos += 5;
    }
    w->acc = 0; w->bits = 0; w->zeros = 0;
}

/* ===== Bitreader on RBSP ===== */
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

static inline size_t gcl_h264_ebsp_to_rbsp(const uint8_t *src, size_t src_len, uint8_t *dst) {
    size_t d = 0;
    int zeros = 0;
    for (size_t i = 0; i < src_len; i++) {
        uint8_t b = src[i];
        if (zeros >= 2 && b == 0x03) { zeros = 0; continue; }
        dst[d++] = b;
        zeros = (b == 0) ? (zeros + 1) : 0;
    }
    return d;
}

/* ===== ITU-T Rec. H.264 CAVLC Tables (Table 9-5, 9-7, 9-8, 9-10) ===== */
typedef struct { uint8_t len; uint16_t code; } gcl_vlc_t;

/* Table 9-5 coeff_token[trailing_ones][total_coeff] for 0 <= nC < 2 */
static const uint8_t c_ct0_len[4][17] = {
    {  1, 6, 8, 9,10,11,13,13,13,14,14,15,15,16,16,16,16 },
    {  0, 2, 6, 8, 9,10,11,13,13,14,14,15,15,15,16,16,16 },
    {  0, 0, 3, 7, 8, 9,10,11,13,13,14,14,15,15,16,16,16 },
    {  0, 0, 0, 5, 6, 7, 8, 9,10,11,13,14,14,15,15,16,16 },
};
static const uint16_t c_ct0_code[4][17] = {
    {  1, 5, 7, 7, 7, 7,15,11, 8,15,11,15,11,15,11, 7, 4 },
    {  0, 1, 4, 6, 6, 6, 6,14,10,14,10,14,10, 1,14,10, 6 },
    {  0, 0, 1, 5, 5, 5, 5, 5,13, 9,13, 9,13, 9,13, 9, 5 },
    {  0, 0, 0, 3, 3, 4, 4, 4, 4, 4,12,12, 8,12, 8,12, 8 },
};

/* Table 9-5 coeff_token for 2 <= nC < 4 */
static const uint8_t c_ct1_len[4][17] = {
    {  2, 6, 6, 7, 8, 8, 9,11,11,12,12,12,13,13,13,14,14 },
    {  0, 2, 5, 6, 6, 7, 8, 9,11,11,12,12,13,13,14,14,14 },
    {  0, 0, 3, 6, 6, 7, 8, 9,11,11,12,12,13,13,13,14,14 },
    {  0, 0, 0, 4, 4, 5, 6, 6, 7, 9,11,11,12,13,13,13,14 },
};
static const uint16_t c_ct1_code[4][17] = {
    {  3,11, 7, 7, 7, 4, 7,15,11,15,11, 8,15,11, 7, 9, 7 },
    {  0, 2, 7,10, 6, 6, 6, 6,14,10,14,10,14,10,11, 8, 6 },
    {  0, 0, 3, 9, 5, 5, 5, 5,13, 9,13, 9,13, 9, 6,10, 5 },
    {  0, 0, 0, 5, 4, 6, 8, 4, 4, 4,12, 8,12,12, 8, 1, 4 },
};

/* Table 9-5 coeff_token for 4 <= nC < 8 */
static const uint8_t c_ct2_len[4][17] = {
    {  4, 6, 6, 6, 7, 7, 7, 7, 8, 8, 9, 9, 9,10,10,10,10 },
    {  0, 4, 5, 5, 5, 5, 6, 6, 7, 8, 8, 9, 9, 9,10,10,10 },
    {  0, 0, 4, 5, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9,10,10,10 },
    {  0, 0, 0, 4, 4, 4, 4, 4, 5, 6, 7, 8, 8, 9,10,10,10 },
};
static const uint16_t c_ct2_code[4][17] = {
    { 15,15,11, 8,15,11, 9, 8,15,11,15,11, 8,13, 9, 5, 1 },
    {  0,14,15,12,10, 8,14,10,14,14,10,14,10, 7,12, 8, 4 },
    {  0, 0,13,14,11, 9,13, 9,13,10,13, 9,13, 9,11, 7, 3 },
    {  0, 0, 0,12,11,10, 9, 8,13,12,12,12, 8,12,10, 6, 2 },
};

/* Table 9-5 coeff_token for nC == -1 (Chroma DC 2x2) */
static const uint8_t c_ctc_len[4][5] = {
    { 2, 6, 6, 6, 6 },
    { 0, 1, 6, 7, 8 },
    { 0, 0, 3, 7, 8 },
    { 0, 0, 0, 6, 7 },
};
static const uint16_t c_ctc_code[4][5] = {
    { 1, 7, 4, 3, 2 },
    { 0, 1, 6, 3, 3 },
    { 0, 0, 1, 2, 2 },
    { 0, 0, 0, 5, 0 },
};

/* Table 9-7 total_zeros for maxNumCoeff=16 (index: tc-1, tz) */
static const uint8_t c_tz16_len[15][16] = {
    { 1, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 9 },
    { 3, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 6, 6, 6, 6, 0 },
    { 4, 3, 3, 3, 4, 4, 3, 3, 4, 5, 5, 6, 5, 6, 0, 0 },
    { 5, 3, 4, 4, 3, 3, 3, 4, 3, 4, 5, 5, 5, 0, 0, 0 },
    { 4, 4, 4, 3, 3, 3, 3, 3, 4, 5, 4, 5, 0, 0, 0, 0 },
    { 6, 5, 3, 3, 3, 3, 3, 3, 4, 3, 6, 0, 0, 0, 0, 0 },
    { 6, 5, 3, 3, 3, 2, 3, 4, 3, 6, 0, 0, 0, 0, 0, 0 },
    { 6, 4, 5, 3, 2, 2, 3, 3, 6, 0, 0, 0, 0, 0, 0, 0 },
    { 6, 6, 4, 2, 2, 3, 2, 5, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 5, 5, 3, 2, 2, 2, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 4, 4, 3, 3, 1, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 4, 4, 2, 1, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 3, 3, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
};
static const uint16_t c_tz16_code[15][16] = {
    { 1, 3, 2, 3, 2, 3, 2, 3, 2, 3, 2, 3, 2, 3, 2, 1 },
    { 7, 6, 5, 4, 3, 5, 4, 3, 2, 3, 2, 3, 2, 1, 0, 0 },
    { 5, 7, 6, 5, 4, 3, 4, 3, 2, 3, 2, 1, 1, 0, 0, 0 },
    { 3, 7, 5, 4, 6, 5, 4, 3, 3, 2, 2, 1, 0, 0, 0, 0 },
    { 5, 4, 3, 7, 6, 5, 4, 3, 2, 1, 1, 0, 0, 0, 0, 0 },
    { 1, 1, 7, 6, 5, 4, 3, 2, 1, 1, 0, 0, 0, 0, 0, 0 },
    { 1, 1, 5, 4, 3, 3, 2, 1, 1, 0, 0, 0, 0, 0, 0, 0 },
    { 1, 1, 1, 3, 3, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 1, 0, 1, 3, 2, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 1, 0, 1, 3, 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 0, 1, 1, 2, 1, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 0, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 0, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
};

/* Table 9-9 total_zeros for chroma DC 2x2 (index: tc-1, tz) */
static const uint8_t c_tz4_len[3][4] = {
    { 1, 2, 3, 3 },
    { 1, 2, 2, 0 },
    { 1, 1, 0, 0 },
};
static const uint16_t c_tz4_code[3][4] = {
    { 1, 1, 1, 0 },
    { 1, 1, 0, 0 },
    { 1, 0, 0, 0 },
};

/* Table 9-10 run_before (zerosLeft clamped to 7 -> row 0..6, col run_before) */
static const uint8_t c_rb_len[7][15] = {
    { 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 }, /* zl=1 */
    { 1, 2, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 }, /* zl=2 */
    { 2, 2, 2, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 }, /* zl=3 */
    { 2, 2, 2, 3, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 }, /* zl=4 */
    { 2, 2, 3, 3, 3, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0 }, /* zl=5 */
    { 2, 3, 3, 3, 3, 3, 3, 0, 0, 0, 0, 0, 0, 0, 0 }, /* zl=6 */
    { 3, 3, 3, 3, 3, 3, 3, 4, 5, 6, 7, 8, 9,10,11 }, /* zl>=7 */
};
static const uint16_t c_rb_code[7][15] = {
    { 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 3, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 3, 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 3, 2, 3, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 3, 0, 1, 3, 2, 5, 4, 0, 0, 0, 0, 0, 0, 0, 0 },
    { 7, 6, 5, 4, 3, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1 },
};

static inline void gcl_cavlc_write_ct(gcl_bw_t *w, int nC, int tc, int t1) {
    if (nC == -1) {
        gcl_bw_put(w, c_ctc_code[t1][tc], c_ctc_len[t1][tc]);
    } else if (nC < 2) {
        gcl_bw_put(w, c_ct0_code[t1][tc], c_ct0_len[t1][tc]);
    } else if (nC < 4) {
        gcl_bw_put(w, c_ct1_code[t1][tc], c_ct1_len[t1][tc]);
    } else if (nC < 8) {
        gcl_bw_put(w, c_ct2_code[t1][tc], c_ct2_len[t1][tc]);
    } else {
        /* FLC(6): 4-bit tc-1, 2-bit t1; for tc==0 -> 0b000011 */
        uint32_t code = (tc == 0) ? 3U : (uint32_t)(((tc - 1) << 2) | t1);
        gcl_bw_put(w, code, 6);
    }
}

static inline int gcl_cavlc_encode_block(gcl_bw_t *w, const int16_t *coeffs, int max_coeff, int nC) {
    int nz_pos[16], nz_val[16];
    int tc = 0, last_nz = -1;
    for (int i = 0; i < max_coeff; i++) {
        if (coeffs[i] != 0) {
            nz_pos[tc] = i;
            nz_val[tc] = (int)coeffs[i];
            tc++;
            last_nz = i;
        }
    }
    if (tc == 0) {
        gcl_cavlc_write_ct(w, nC, 0, 0);
        return 0;
    }
    int t1 = 0;
    while (t1 < 3 && t1 < tc) {
        int v = nz_val[tc - 1 - t1];
        if (v == 1 || v == -1) t1++;
        else break;
    }
    gcl_cavlc_write_ct(w, nC, tc, t1);

    /* trailing_ones_sign_flag (reverse scan order) */
    for (int i = 0; i < t1; i++) {
        gcl_bw_put(w, (nz_val[tc - 1 - i] < 0) ? 1U : 0U, 1);
    }

    /* levels (reverse scan order, after trailing ones) */
    int suffix_len = (tc > 10 && t1 < 3) ? 1 : 0;
    for (int i = t1; i < tc; i++) {
        int v = nz_val[tc - 1 - i];
        int level_code = (v > 0) ? (2 * v - 2) : (-2 * v - 1);
        if (i == t1 && t1 < 3) level_code -= 2;

        int prefix = level_code >> suffix_len;
        if (prefix < 14 || (prefix == 14 && suffix_len > 0)) {
            gcl_bw_put(w, 1U, prefix + 1);
            if (suffix_len) gcl_bw_put(w, (uint32_t)(level_code & ((1 << suffix_len) - 1)), suffix_len);
        } else if (suffix_len == 0 && level_code < 30) {
            gcl_bw_put(w, 1U, 15);
            gcl_bw_put(w, (uint32_t)(level_code - 14), 4);
        } else {
            int level_suffix_size = 12;
            int base = (suffix_len == 0) ? 15 : (15 << suffix_len);
            if (suffix_len == 0) {
                /* escape with 12-bit suffix: level_code = 30 + suffix (prefix==15, suffix_len==0) */
                int lc = level_code - 30;
                if (lc < 0) lc = 0;
                if (lc >= (1 << level_suffix_size)) lc = (1 << level_suffix_size) - 1;
                gcl_bw_put(w, 1U, 16);
                gcl_bw_put(w, (uint32_t)lc, level_suffix_size);
            } else {
                /* escape with 12-bit suffix: level_code = (15 << suffix_len) + suffix */
                int lc = level_code - base;
                if (lc < 0) lc = 0;
                if (lc >= (1 << level_suffix_size)) lc = (1 << level_suffix_size) - 1;
                gcl_bw_put(w, 1U, 16);
                gcl_bw_put(w, (uint32_t)lc, level_suffix_size);
            }
        }
        int abs_v = v < 0 ? -v : v;
        if (suffix_len == 0) suffix_len = 1;
        if (abs_v > (3 << (suffix_len - 1)) && suffix_len < 6) suffix_len++;
    }

    int total_zeros = (last_nz + 1) - tc;
    if (tc < max_coeff) {
        if (max_coeff == 4) {
            gcl_bw_put(w, c_tz4_code[tc - 1][total_zeros], c_tz4_len[tc - 1][total_zeros]);
        } else {
            gcl_bw_put(w, c_tz16_code[tc - 1][total_zeros], c_tz16_len[tc - 1][total_zeros]);
        }
    }

    int zeros_left = total_zeros;
    for (int i = tc - 1; i > 0 && zeros_left > 0; i--) {
        int run = nz_pos[i] - nz_pos[i - 1] - 1;
        int row = (zeros_left > 7 ? 7 : zeros_left) - 1;
        gcl_bw_put(w, c_rb_code[row][run], c_rb_len[row][run]);
        zeros_left -= run;
    }
    return tc;
}

static inline int gcl_cavlc_read_ct(gcl_br_t *r, int nC, int *out_tc, int *out_t1) {
    if (nC >= 8) {
        uint32_t v = gcl_br_get(r, 6);
        if (v == 3U) { *out_tc = 0; *out_t1 = 0; }
        else { *out_tc = (int)(v >> 2) + 1; *out_t1 = (int)(v & 3U); }
        return 0;
    }
    uint32_t code = 0;
    for (int len = 1; len <= 16; len++) {
        code = (code << 1) | gcl_br_get1(r);
        if (nC == -1) {
            if (len > 8) break;
            for (int t1 = 0; t1 < 4; t1++)
                for (int tc = t1; tc <= 4; tc++)
                    if (c_ctc_len[t1][tc] == len && c_ctc_code[t1][tc] == code) {
                        *out_tc = tc; *out_t1 = t1; return 0;
                    }
        } else if (nC < 2) {
            for (int t1 = 0; t1 < 4; t1++)
                for (int tc = t1; tc <= 16; tc++)
                    if (c_ct0_len[t1][tc] == len && c_ct0_code[t1][tc] == code) {
                        *out_tc = tc; *out_t1 = t1; return 0;
                    }
        } else if (nC < 4) {
            if (len > 14) break;
            for (int t1 = 0; t1 < 4; t1++)
                for (int tc = t1; tc <= 16; tc++)
                    if (c_ct1_len[t1][tc] == len && c_ct1_code[t1][tc] == code) {
                        *out_tc = tc; *out_t1 = t1; return 0;
                    }
        } else {
            if (len > 10) break;
            for (int t1 = 0; t1 < 4; t1++)
                for (int tc = t1; tc <= 16; tc++)
                    if (c_ct2_len[t1][tc] == len && c_ct2_code[t1][tc] == code) {
                        *out_tc = tc; *out_t1 = t1; return 0;
                    }
        }
    }
    return -1;
}

static inline int gcl_cavlc_decode_block(gcl_br_t *r, int16_t *out, int max_coeff, int nC) {
    memset(out, 0, (size_t)max_coeff * sizeof(int16_t));
    int tc = 0, t1 = 0;
    if (gcl_cavlc_read_ct(r, nC, &tc, &t1) != 0) return -1;
    if (tc == 0) return 0;

    int levels[16];
    for (int i = 0; i < t1; i++) {
        levels[i] = gcl_br_get1(r) ? -1 : 1;
    }
    int suffix_len = (tc > 10 && t1 < 3) ? 1 : 0;
    for (int i = t1; i < tc; i++) {
        int prefix = 0;
        while (prefix < 31 && gcl_br_get1(r) == 0) prefix++;
        int level_suffix_size = suffix_len;
        if (prefix == 14 && suffix_len == 0) level_suffix_size = 4;
        else if (prefix >= 15) level_suffix_size = 12;
        uint32_t suffix = level_suffix_size ? gcl_br_get(r, level_suffix_size) : 0;
        int level_code = (prefix < 15 ? prefix : 15) << suffix_len;
        if (suffix_len == 0 && prefix == 14) level_code = 14 + (int)suffix;
        else if (suffix_len == 0 && prefix >= 15) level_code = 30 + (int)suffix;
        else if (prefix >= 15) level_code = (15 << suffix_len) + (int)suffix;
        else level_code += (int)suffix;
        if (prefix >= 16) level_code += ((1 << (prefix - 3)) - 4096);
        if (i == t1 && t1 < 3) level_code += 2;
        int v = (level_code & 1) ? -((level_code + 1) >> 1) : ((level_code + 2) >> 1);
        levels[i] = v;
        int abs_v = v < 0 ? -v : v;
        if (suffix_len == 0) suffix_len = 1;
        if (abs_v > (3 << (suffix_len - 1)) && suffix_len < 6) suffix_len++;
    }

    int total_zeros = 0;
    if (tc < max_coeff) {
        uint32_t code = 0;
        int found = 0;
        for (int len = 1; len <= 9 && !found; len++) {
            code = (code << 1) | gcl_br_get1(r);
            int max_tz = max_coeff - tc;
            for (int tz = 0; tz <= max_tz; tz++) {
                if (max_coeff == 4) {
                    if (c_tz4_len[tc - 1][tz] == len && c_tz4_code[tc - 1][tz] == code) { total_zeros = tz; found = 1; break; }
                } else {
                    if (c_tz16_len[tc - 1][tz] == len && c_tz16_code[tc - 1][tz] == code) { total_zeros = tz; found = 1; break; }
                }
            }
        }
        if (!found) return -2;
    }

    int runs[16] = {0};
    int zeros_left = total_zeros;
    for (int i = 0; i < tc - 1; i++) {
        if (zeros_left <= 0) { runs[i] = 0; continue; }
        int row = (zeros_left > 7 ? 7 : zeros_left) - 1;
        uint32_t code = 0;
        int found = 0;
        for (int len = 1; len <= 11 && !found; len++) {
            code = (code << 1) | gcl_br_get1(r);
            int max_r = (zeros_left > 14 ? 14 : zeros_left);
            for (int rb = 0; rb <= max_r; rb++) {
                if (c_rb_len[row][rb] == len && c_rb_code[row][rb] == code) {
                    runs[i] = rb; found = 1; break;
                }
            }
        }
        if (!found) return -3;
        zeros_left -= runs[i];
    }
    runs[tc - 1] = zeros_left;

    int coeff_num = -1;
    for (int i = tc - 1; i >= 0; i--) {
        coeff_num += runs[i] + 1;
        if (coeff_num < 0 || coeff_num >= max_coeff) return -4;
        out[coeff_num] = (int16_t)levels[i];
    }
    return tc;
}

/* ===== Hadamard 4x4 & 2x2 Transforms ===== */
static inline void gcl_hadamard4x4_fwd(const int16_t dc_blk[16], int pred, int16_t out_zz[16], int qp) {
    int x[16];
    for (int b = 0; b < 16; b++) {
        int r = gcl_h264_by4[b], c = gcl_h264_bx4[b];
        x[r * 4 + c] = (int)dc_blk[b] - 16 * pred;
    }
    int t[16];
    for (int r = 0; r < 4; r++) {
        int i = r * 4;
        int s0 = x[i + 0] + x[i + 3], s1 = x[i + 1] + x[i + 2];
        int s2 = x[i + 1] - x[i + 2], s3 = x[i + 0] - x[i + 3];
        t[i + 0] = s0 + s1; t[i + 1] = s3 + s2; t[i + 2] = s0 - s1; t[i + 3] = s3 - s2;
    }
    int w[16];
    for (int c = 0; c < 4; c++) {
        int s0 = t[0 + c] + t[12 + c], s1 = t[4 + c] + t[8 + c];
        int s2 = t[4 + c] - t[8 + c], s3 = t[0 + c] - t[12 + c];
        w[0 + c]  = (s0 + s1) >> 1;
        w[4 + c]  = (s3 + s2) >> 1;
        w[8 + c]  = (s0 - s1) >> 1;
        w[12 + c] = (s3 - s2) >> 1;
    }
    int qp_mod = qp % 6;
    int qbits = 16 + (qp / 6);
    int f_rnd = (1 << qbits) / 3;
    int mf = gcl_h264_MF[qp_mod][0];
    for (int k = 0; k < 16; k++) {
        int v = w[gcl_h264_zz4[k]];
        int av = v < 0 ? -v : v;
        int q = (av * mf + f_rnd) >> qbits;
        out_zz[k] = (int16_t)(v < 0 ? -q : q);
    }
}

static inline void gcl_hadamard4x4_inv(const int16_t in_zz[16], int qp, int16_t out_blk_dc[16]) {
    int c[16] = {0};
    for (int k = 0; k < 16; k++) c[gcl_h264_zz4[k]] = (int)in_zz[k];
    int t[16];
    for (int r = 0; r < 4; r++) {
        int i = r * 4;
        int s0 = c[i + 0] + c[i + 2], s1 = c[i + 0] - c[i + 2];
        int s2 = c[i + 1] - c[i + 3], s3 = c[i + 1] + c[i + 3];
        t[i + 0] = s0 + s3; t[i + 1] = s1 + s2; t[i + 2] = s1 - s2; t[i + 3] = s0 - s3;
    }
    int qp_mod = qp % 6, qp_div = qp / 6;
    int ls = gcl_h264_V[qp_mod][0];
    for (int col = 0; col < 4; col++) {
        int s0 = t[0 + col] + t[8 + col], s1 = t[0 + col] - t[8 + col];
        int s2 = t[4 + col] - t[12 + col], s3 = t[4 + col] + t[12 + col];
        int f[4] = { s0 + s3, s1 + s2, s1 - s2, s0 - s3 };
        for (int row = 0; row < 4; row++) {
            int val = (qp_div >= 2) ? ((f[row] * ls) << (qp_div - 2))
                                    : ((f[row] * ls + (1 << (1 - qp_div))) >> (2 - qp_div));
            out_blk_dc[gcl_h264_xy2blk[row * 4 + col]] = (int16_t)val;
        }
    }
}

static inline void gcl_hadamard2x2_fwd(const int16_t dc4[4], int pred_top, int pred_bot, int16_t out4[4], int qpc) {
    int d0 = (int)dc4[0] - 16 * pred_top;
    int d1 = (int)dc4[1] - 16 * pred_top;
    int d2 = (int)dc4[2] - 16 * pred_bot;
    int d3 = (int)dc4[3] - 16 * pred_bot;
    int w[4] = { d0 + d1 + d2 + d3, d0 - d1 + d2 - d3, d0 + d1 - d2 - d3, d0 - d1 - d2 + d3 };
    int qp_mod = qpc % 6;
    int qbits = 16 + (qpc / 6);
    int f_rnd = (1 << qbits) / 3;
    int mf = gcl_h264_MF[qp_mod][0];
    for (int i = 0; i < 4; i++) {
        int v = w[i];
        int av = v < 0 ? -v : v;
        int q = (av * mf + f_rnd) >> qbits;
        out4[i] = (int16_t)(v < 0 ? -q : q);
    }
}

static inline void gcl_hadamard2x2_inv(const int16_t in4[4], int qpc, int16_t out4[4]) {
    int c0 = in4[0], c1 = in4[1], c2 = in4[2], c3 = in4[3];
    int f[4] = { c0 + c1 + c2 + c3, c0 - c1 + c2 - c3, c0 + c1 - c2 - c3, c0 - c1 - c2 + c3 };
    int ls = gcl_h264_V[qpc % 6][0];
    int qp_div = qpc / 6;
    for (int i = 0; i < 4; i++) {
        out4[i] = (int16_t)(((f[i] * ls) << qp_div) >> 1);
    }
}

/* Compute split right-column mean of a reconstructed chroma 8x8 block (top-4 / bot-4 per H.264 8.3.4.1) */
static inline void gcl_idct_right_col_chroma(const int16_t *mb_ac_64, const int16_t dc_scaled[4], int pred_top, int pred_bot, int qpc, int *out_top, int *out_bot) {
    int qp_mod = qpc % 6, qp_div = qpc / 6;
    const int rblks_c[2] = { 1, 3 };
    int preds[2] = { pred_top, pred_bot };
    int sums[2] = { 0, 0 };
    for (int bi = 0; bi < 2; bi++) {
        int b = rblks_c[bi];
        const int16_t *src = mb_ac_64 + b * 16;
        int d[16] = {0};
        d[0] = (int)dc_scaled[b];
        for (int k = 1; k < 16; k++) {
            int rc = gcl_h264_zz4[k];
            int r = rc >> 2, c = rc & 3;
            int cls = (((r | c) & 1) == 0) ? 0 : (((r & c & 1) != 0) ? 1 : 2);
            d[rc] = ((int)src[k] * gcl_h264_V[qp_mod][cls]) << qp_div;
        }
        int tmp[4];
        for (int r = 0; r < 4; r++) {
            int i = r * 4;
            int e0 = d[i + 0] + d[i + 2];
            int e3 = d[i + 1] + (d[i + 3] >> 1);
            tmp[r] = e0 - e3; /* col 3 only! */
        }
        int e0 = tmp[0] + tmp[2], e1 = tmp[0] - tmp[2];
        int e2 = (tmp[1] >> 1) - tmp[3], e3 = tmp[1] + (tmp[3] >> 1);
        sums[bi] += gcl_h264_clip255(preds[bi] + ((e0 + e3 + 32) >> 6));
        sums[bi] += gcl_h264_clip255(preds[bi] + ((e1 + e2 + 32) >> 6));
        sums[bi] += gcl_h264_clip255(preds[bi] + ((e1 - e2 + 32) >> 6));
        sums[bi] += gcl_h264_clip255(preds[bi] + ((e0 - e3 + 32) >> 6));
    }
    *out_top = (sums[0] + 2) >> 2;
    *out_bot = (sums[1] + 2) >> 2;
}

/* Compute exact right-column mean of a reconstructed MB (for next MB's Intra_16x16 DC pred) */
static inline int gcl_idct_right_col_sum(const int16_t *mb_ac_256, const int16_t dc_scaled[16], int pred, int qp, int is_chroma) {
    int qp_mod = qp % 6, qp_div = qp / 6;
    int sum = 0;
    const int rblks_l[4] = { 5, 7, 13, 15 };
    const int rblks_c[2] = { 1, 3 };
    int nblk = is_chroma ? 2 : 4;
    for (int bi = 0; bi < nblk; bi++) {
        int b = is_chroma ? rblks_c[bi] : rblks_l[bi];
        const int16_t *src = mb_ac_256 + b * 16;
        int d[16] = {0};
        d[0] = (int)dc_scaled[b];
        for (int k = 1; k < 16; k++) {
            int rc = gcl_h264_zz4[k];
            int r = rc >> 2, c = rc & 3;
            int cls = (((r | c) & 1) == 0) ? 0 : (((r & c & 1) != 0) ? 1 : 2);
            d[rc] = ((int)src[k] * gcl_h264_V[qp_mod][cls]) << qp_div;
        }
        int tmp[4];
        for (int r = 0; r < 4; r++) {
            int i = r * 4;
            int e0 = d[i + 0] + d[i + 2];
            int e3 = d[i + 1] + (d[i + 3] >> 1);
            tmp[r] = e0 - e3; /* col 3 only! */
        }
        int e0 = tmp[0] + tmp[2], e1 = tmp[0] - tmp[2];
        int e2 = (tmp[1] >> 1) - tmp[3], e3 = tmp[1] + (tmp[3] >> 1);
        sum += gcl_h264_clip255(pred + ((e0 + e3 + 32) >> 6));
        sum += gcl_h264_clip255(pred + ((e1 + e2 + 32) >> 6));
        sum += gcl_h264_clip255(pred + ((e1 - e2 + 32) >> 6));
        sum += gcl_h264_clip255(pred + ((e0 - e3 + 32) >> 6));
    }
    return is_chroma ? ((sum + 4) >> 3) : ((sum + 8) >> 4);
}

/* Write H.264 Baseline Profile SPS + PPS (Annex-B) */
static inline size_t gcl_h264_write_sps_pps(uint8_t *out, size_t cap, int w, int h, uint32_t fps_num, uint32_t fps_den) {
    int mb_w = (w + 15) / 16;
    int mb_h = (h + 15) / 16;
    int crop_r = (mb_w * 16 - w) / 2;
    int crop_b = (mb_h * 16 - h) / 2;

    gcl_bw_t bw;
    gcl_bw_init(&bw, out, cap);
    /* SPS (NAL type 7, nal_ref_idc 3 -> 0x67) */
    gcl_bw_startcode(&bw, 0x67);
    gcl_bw_put(&bw, 66, 8);   /* profile_idc = Baseline */
    gcl_bw_put(&bw, 0xC0, 8); /* constraint_set0=1, constraint_set1=1 */
    gcl_bw_put(&bw, 51, 8);   /* level_idc = 5.1 (supports 4K!) */
    gcl_bw_ue(&bw, 0);        /* seq_parameter_set_id = 0 */
    gcl_bw_ue(&bw, 0);        /* log2_max_frame_num_minus4 = 0 (4 bits) */
    gcl_bw_ue(&bw, 2);        /* pic_order_cnt_type = 2 */
    gcl_bw_ue(&bw, 1);        /* max_num_ref_frames = 1 */
    gcl_bw_put(&bw, 0, 1);    /* gaps_in_frame_num_value_allowed_flag = 0 */
    gcl_bw_ue(&bw, (uint32_t)(mb_w - 1));
    gcl_bw_ue(&bw, (uint32_t)(mb_h - 1));
    gcl_bw_put(&bw, 1, 1);    /* frame_mbs_only_flag = 1 */
    gcl_bw_put(&bw, 1, 1);    /* direct_8x8_inference_flag = 1 */
    if (crop_r || crop_b) {
        gcl_bw_put(&bw, 1, 1);
        gcl_bw_ue(&bw, 0);
        gcl_bw_ue(&bw, (uint32_t)crop_r);
        gcl_bw_ue(&bw, 0);
        gcl_bw_ue(&bw, (uint32_t)crop_b);
    } else {
        gcl_bw_put(&bw, 0, 1);
    }
    /* Progressive video: one frame spans two VUI clock ticks. */
    int timed = fps_num && fps_den && fps_num <= 0x7FFFFFFFU;
    gcl_bw_put(&bw, 1, 1);    /* vui_parameters_present_flag */
    gcl_bw_put(&bw, 1, 1);    /* aspect_ratio_info_present_flag */
    gcl_bw_put(&bw, 1, 8);    /* square pixels */
    gcl_bw_put(&bw, 0, 3);    /* no overscan, video signal, chroma location */
    gcl_bw_put(&bw, timed, 1);
    if (timed) {
        gcl_bw_put(&bw, fps_den, 32);
        gcl_bw_put(&bw, fps_num * 2U, 32);
        gcl_bw_put(&bw, 1, 1); /* fixed_frame_rate_flag */
    }
    gcl_bw_put(&bw, 0, 4);    /* no HRD, pic_struct, bitstream restriction */
    gcl_bw_rbsp_trailing(&bw);

    /* PPS (NAL type 8, nal_ref_idc 3 -> 0x68) */
    gcl_bw_startcode(&bw, 0x68);
    gcl_bw_ue(&bw, 0);        /* pic_parameter_set_id = 0 */
    gcl_bw_ue(&bw, 0);        /* seq_parameter_set_id = 0 */
    gcl_bw_put(&bw, 0, 1);    /* entropy_coding_mode_flag = 0 (CAVLC) */
    gcl_bw_put(&bw, 0, 1);    /* bottom_field_pic_order_in_frame_present_flag = 0 */
    gcl_bw_ue(&bw, 0);        /* num_slice_groups_minus1 = 0 */
    gcl_bw_ue(&bw, 0);        /* num_ref_idx_l0_default_active_minus1 = 0 */
    gcl_bw_ue(&bw, 0);        /* num_ref_idx_l1_default_active_minus1 = 0 */
    gcl_bw_put(&bw, 0, 1);    /* weighted_pred_flag = 0 */
    gcl_bw_put(&bw, 0, 2);    /* weighted_bipred_idc = 0 */
    gcl_bw_se(&bw, 0);        /* pic_init_qp_minus26 = 0 */
    gcl_bw_se(&bw, 0);        /* pic_init_qs_minus26 = 0 */
    gcl_bw_se(&bw, 0);        /* chroma_qp_index_offset = 0 */
    gcl_bw_put(&bw, 1, 1);    /* deblocking_filter_control_present_flag = 1 */
    gcl_bw_put(&bw, 1, 1);    /* constrained_intra_pred_flag = 1 (Intra MBs after P_Skip predict from 128) */
    gcl_bw_put(&bw, 0, 1);    /* redundant_pic_cnt_present_flag = 0 */
    gcl_bw_rbsp_trailing(&bw);
    return bw.pos;
}

/* Encode one independent MB row slice (first_mb_in_slice = mb_y * mb_w) using I_16x16 DC + CAVLC */
static inline size_t gcl_h264_encode_row_slice(
    uint8_t *out, size_t cap,
    int16_t *y_ac, const int16_t *y_dc,
    int16_t *uv_ac, const int16_t *uv_dc,
    uint8_t *recon_y, uint8_t *recon_uv,
    int mb_w, int mb_y, int qp, int idr_pic_id) {
    int qpc = gcl_h264_qpc[qp < 0 ? 0 : (qp > 51 ? 51 : qp)];
    gcl_bw_t bw;
    gcl_bw_init(&bw, out, cap);
    gcl_bw_startcode(&bw, 0x65); /* IDR slice, nal_ref_idc = 3 */
    gcl_bw_ue(&bw, (uint32_t)(mb_y * mb_w)); /* first_mb_in_slice */
    gcl_bw_ue(&bw, 7);        /* slice_type = I (all I) */
    gcl_bw_ue(&bw, 0);        /* pic_parameter_set_id = 0 */
    gcl_bw_put(&bw, 0, 4);    /* frame_num = 0 (4 bits) */
    gcl_bw_ue(&bw, (uint32_t)(idr_pic_id & 0xFFFF)); /* idr_pic_id */
    gcl_bw_put(&bw, 0, 2);    /* dec_ref_pic_marking: no_output_of_prior=0, long_term=0 */
    gcl_bw_se(&bw, qp - 26);  /* slice_qp_delta */
    gcl_bw_ue(&bw, 1);        /* disable_deblocking_filter_idc = 1 (no deblock across slices) */

    int pred_y = 128, pred_u0 = 128, pred_u1 = 128, pred_v0 = 128, pred_v1 = 128;
    uint8_t left_y[4] = {0,0,0,0}, left_u[2] = {0,0}, left_v[2] = {0,0};

    for (int mb_x = 0; mb_x < mb_w; mb_x++) {
        int mb_idx = mb_y * mb_w + mb_x;
        const int16_t *my_ac = y_ac + (size_t)mb_idx * 256;
        const int16_t *my_dc = y_dc + (size_t)mb_idx * 16;
        const int16_t *muv_ac = uv_ac + (size_t)mb_idx * 128;
        const int16_t *muv_dc = uv_dc + (size_t)mb_idx * 8;

        int16_t ldc_q[16], cdc_u_q[4], cdc_v_q[4];
        gcl_hadamard4x4_fwd(my_dc, pred_y, ldc_q, qp);
        gcl_hadamard2x2_fwd(muv_dc, pred_u0, pred_u1, cdc_u_q, qpc);
        gcl_hadamard2x2_fwd(muv_dc + 4, pred_v0, pred_v1, cdc_v_q, qpc);

        int has_l_ac = 0, has_c_ac = 0, has_c_dc = 0;
        for (int b = 0; b < 16 && !has_l_ac; b++)
            for (int k = 1; k < 16; k++)
                if (my_ac[b * 16 + k]) { has_l_ac = 1; break; }
        for (int b = 0; b < 8 && !has_c_ac; b++)
            for (int k = 1; k < 16; k++)
                if (muv_ac[b * 16 + k]) { has_c_ac = 1; break; }
        for (int k = 0; k < 4; k++)
            if (cdc_u_q[k] || cdc_v_q[k]) { has_c_dc = 1; break; }

        int cbp_c = has_c_ac ? 2 : (has_c_dc ? 1 : 0);
        int mb_type = 1 + 2 /* DC */ + (cbp_c << 2) + (has_l_ac ? 12 : 0);
        gcl_bw_ue(&bw, (uint32_t)mb_type);
        gcl_bw_ue(&bw, 0); /* intra_chroma_pred_mode = DC */
        gcl_bw_se(&bw, 0); /* mb_qp_delta = 0 */

        uint8_t ny[16] = {0}, nu[4] = {0}, nv[4] = {0};
        /* Intra_16x16 Luma DC uses nC computed from top-left luma AC nnz */
        int nc_dc = (mb_x > 0) ? (int)left_y[0] : 0;
        gcl_cavlc_encode_block(&bw, ldc_q, 16, nc_dc);

        if (has_l_ac) {
            for (int b = 0; b < 16; b++) {
                int bx = gcl_h264_bx4[b], by = gcl_h264_by4[b];
                int nA = -1, nB = -1;
                if (bx > 0) nA = (int)ny[gcl_h264_xy2blk[by * 4 + (bx - 1)]];
                else if (mb_x > 0) nA = (int)left_y[by];
                if (by > 0) nB = (int)ny[gcl_h264_xy2blk[(by - 1) * 4 + bx]];
                int nC = (nA >= 0 && nB >= 0) ? ((nA + nB + 1) >> 1) : (nA >= 0 ? nA : (nB >= 0 ? nB : 0));
                int tc = gcl_cavlc_encode_block(&bw, my_ac + b * 16 + 1, 15, nC);
                ny[b] = (uint8_t)tc;
            }
        }
        if (cbp_c >= 1) {
            gcl_cavlc_encode_block(&bw, cdc_u_q, 4, -1);
            gcl_cavlc_encode_block(&bw, cdc_v_q, 4, -1);
        }
        if (cbp_c == 2) {
            for (int b = 0; b < 4; b++) {
                int bx = b & 1, by = b >> 1;
                int nA = bx ? (int)nu[by * 2] : (mb_x > 0 ? (int)left_u[by] : -1);
                int nB = by ? (int)nu[bx] : -1;
                int nC = (nA >= 0 && nB >= 0) ? ((nA + nB + 1) >> 1) : (nA >= 0 ? nA : (nB >= 0 ? nB : 0));
                nu[b] = (uint8_t)gcl_cavlc_encode_block(&bw, muv_ac + b * 16 + 1, 15, nC);
            }
            for (int b = 0; b < 4; b++) {
                int bx = b & 1, by = b >> 1;
                int nA = bx ? (int)nv[by * 2] : (mb_x > 0 ? (int)left_v[by] : -1);
                int nB = by ? (int)nv[bx] : -1;
                int nC = (nA >= 0 && nB >= 0) ? ((nA + nB + 1) >> 1) : (nA >= 0 ? nA : (nB >= 0 ? nB : 0));
                nv[b] = (uint8_t)gcl_cavlc_encode_block(&bw, muv_ac + (b + 4) * 16 + 1, 15, nC);
            }
        }

        /* Update left nnz & exact right-column DC pred for next MB in slice */
        left_y[0] = ny[gcl_h264_xy2blk[3]];
        left_y[1] = ny[gcl_h264_xy2blk[7]];
        left_y[2] = ny[gcl_h264_xy2blk[11]];
        left_y[3] = ny[gcl_h264_xy2blk[15]];
        left_u[0] = nu[1]; left_u[1] = nu[3];
        left_v[0] = nv[1]; left_v[1] = nv[3];

        if (recon_y || mb_x + 1 < mb_w) {
            int16_t ldc_s[16], udc_s[4], vdc_s[4];
            gcl_hadamard4x4_inv(ldc_q, qp, ldc_s);
            gcl_hadamard2x2_inv(cdc_u_q, qpc, udc_s);
            gcl_hadamard2x2_inv(cdc_v_q, qpc, vdc_s);
            /* Entropy coding has consumed this MB. Prepare the IDCT input
             * in-place using the same decoded DC values as the receiver. */
            if (recon_y) {
                recon_y[mb_idx] = (uint8_t)pred_y;
                recon_uv[4*mb_idx] = (uint8_t)pred_u0;
                recon_uv[4*mb_idx+1] = (uint8_t)pred_u1;
                recon_uv[4*mb_idx+2] = (uint8_t)pred_v0;
                recon_uv[4*mb_idx+3] = (uint8_t)pred_v1;
                for (int b = 0; b < 16; ++b) y_ac[mb_idx*256+b*16] = ldc_s[b];
                for (int b = 0; b < 4; ++b) {
                    uv_ac[mb_idx*128+b*16] = udc_s[b];
                    uv_ac[mb_idx*128+64+b*16] = vdc_s[b];
                }
            }
            pred_y = gcl_idct_right_col_sum(my_ac, ldc_s, pred_y, qp, 0);
            gcl_idct_right_col_chroma(muv_ac, udc_s, pred_u0, pred_u1, qpc, &pred_u0, &pred_u1);
            gcl_idct_right_col_chroma(muv_ac + 64, vdc_s, pred_v0, pred_v1, qpc, &pred_v0, &pred_v1);
        }
    }
    gcl_bw_rbsp_trailing(&bw);
    return bw.pos;
}

/* ITU-T H.264 Table 9-4: Inter coded_block_pattern (codeNum -> cbp) */
static const uint8_t gcl_h264_inter_cbp[48] = {
     0, 16,  1,  2,  4,  8, 32,  3,  5, 10, 12, 15, 47,  7, 11, 13,
    14,  6,  9, 31, 35, 37, 42, 44, 33, 34, 36, 40, 39, 43, 45, 46,
    17, 18, 20, 24, 19, 21, 26, 28, 23, 27, 29, 30, 22, 25, 38, 41
};

static inline uint32_t gcl_h264_inter_cbp_to_code(int cbp) {
    for (uint32_t i = 0; i < 48U; i++) {
        if ((int)gcl_h264_inter_cbp[i] == cbp) return i;
    }
    return 0U;
}

/* Encode one independent P-slice MB row supporting P_Skip, P_L0_16x16 (with MVs + 4x4 residual),
 * and I_16x16 intra fallback (100% ITU-T H.264 Baseline Profile spec-compliant). */
static inline size_t gcl_h264_encode_p_row_slice(
    uint8_t *out, size_t cap,
    int16_t *y_ac, const int16_t *y_dc,
    int16_t *uv_ac, const int16_t *uv_dc,
    uint8_t *recon_y, uint8_t *recon_uv,
    const uint8_t *mb_mode, const int16_t *mb_mv,
    int mb_w, int mb_y, int qp, int frame_num) {
    int qpc = gcl_h264_qpc[qp < 0 ? 0 : (qp > 51 ? 51 : qp)];
    gcl_bw_t bw;
    gcl_bw_init(&bw, out, cap);
    gcl_bw_startcode(&bw, 0x41); /* Non-IDR ref slice (nal_ref_idc=2, nal_unit_type=1) */
    gcl_bw_ue(&bw, (uint32_t)(mb_y * mb_w)); /* first_mb_in_slice */
    gcl_bw_ue(&bw, 5);        /* slice_type = P (all P) */
    gcl_bw_ue(&bw, 0);        /* pic_parameter_set_id = 0 */
    gcl_bw_put(&bw, (uint32_t)(frame_num & 15), 4); /* frame_num (4 bits) */
    gcl_bw_put(&bw, 0, 1);    /* num_ref_idx_active_override_flag = 0 */
    gcl_bw_put(&bw, 0, 1);    /* ref_pic_list_modification_flag_l0 = 0 */
    gcl_bw_put(&bw, 0, 1);    /* adaptive_ref_pic_marking_mode_flag = 0 (sliding window) */
    gcl_bw_se(&bw, qp - 26);  /* slice_qp_delta */
    gcl_bw_ue(&bw, 1);        /* disable_deblocking_filter_idc = 1 */

    int pred_y = 128, pred_u0 = 128, pred_u1 = 128, pred_v0 = 128, pred_v1 = 128;
    uint8_t left_y[4] = {0,0,0,0}, left_u[2] = {0,0}, left_v[2] = {0,0};
    int has_left_intra = 0;
    int has_left_inter = 0;
    int cur_mv_x = 0, cur_mv_y = 0;
    uint32_t skip_run = 0;

    for (int mb_x = 0; mb_x < mb_w; mb_x++) {
        int mb_idx = mb_y * mb_w + mb_x;
        int mode = mb_mode ? (int)mb_mode[mb_idx] : 0;

        /* H.264 §8.4.1.1: P_Skip uses mv=(0,0) ONLY when left MB is unavailable/intra or has mv==(0,0).
         * If left MB has non-zero MV, emit P_L0_16x16 with mvd=(-cur_mv) and cbp=0 to reset MV to (0,0)! */
        if (mode == 1) {
            if (!has_left_inter || (cur_mv_x == 0 && cur_mv_y == 0)) {
                skip_run++;
                has_left_intra = 0;
                has_left_inter = 1;
                cur_mv_x = 0; cur_mv_y = 0;
                pred_y = 128; pred_u0 = 128; pred_u1 = 128; pred_v0 = 128; pred_v1 = 128;
                left_y[0] = left_y[1] = left_y[2] = left_y[3] = 0;
                left_u[0] = left_u[1] = 0;
                left_v[0] = left_v[1] = 0;
                continue;
            }
            /* Emit zero-residual P_L0_16x16 resetting MV to (0,0) */
            gcl_bw_ue(&bw, skip_run);
            skip_run = 0;
            gcl_bw_ue(&bw, 0); /* mb_type = P_L0_16x16 */
            gcl_bw_se(&bw, -cur_mv_x);
            gcl_bw_se(&bw, -cur_mv_y);
            gcl_bw_ue(&bw, 0); /* inter cbp code 0 -> cbp=0 (no residual, no mb_qp_delta) */
            has_left_intra = 0;
            has_left_inter = 1;
            cur_mv_x = 0; cur_mv_y = 0;
            pred_y = 128; pred_u0 = 128; pred_u1 = 128; pred_v0 = 128; pred_v1 = 128;
            left_y[0] = left_y[1] = left_y[2] = left_y[3] = 0;
            left_u[0] = left_u[1] = 0;
            left_v[0] = left_v[1] = 0;
            continue;
        }

        gcl_bw_ue(&bw, skip_run);
        skip_run = 0;

        const int16_t *my_ac = y_ac + (size_t)mb_idx * 256;
        const int16_t *my_dc = y_dc + (size_t)mb_idx * 16;
        const int16_t *muv_ac = uv_ac + (size_t)mb_idx * 128;
        const int16_t *muv_dc = uv_dc + (size_t)mb_idx * 8;

        if (mode == 2 && mb_mv) {
            /* P_L0_16x16 Inter macroblock with MV + 4x4 residual CAVLC */
            int mvx = (int)mb_mv[mb_idx * 2 + 0];
            int mvy = (int)mb_mv[mb_idx * 2 + 1];
            int mvp_x = has_left_inter ? cur_mv_x : 0;
            int mvp_y = has_left_inter ? cur_mv_y : 0;

            int16_t cdc_u_q[4], cdc_v_q[4];
            gcl_hadamard2x2_fwd(muv_dc, 0, 0, cdc_u_q, qpc);
            gcl_hadamard2x2_fwd(muv_dc + 4, 0, 0, cdc_v_q, qpc);

            int cbp_l = 0;
            for (int q = 0; q < 4; q++) {
                int nz = 0;
                for (int b = q * 4; b < q * 4 + 4 && !nz; b++)
                    for (int k = 0; k < 16; k++)
                        if (my_ac[b * 16 + k]) { nz = 1; break; }
                if (nz) cbp_l |= (1 << q);
            }
            int has_c_ac = 0, has_c_dc = 0;
            for (int b = 0; b < 8 && !has_c_ac; b++)
                for (int k = 1; k < 16; k++)
                    if (muv_ac[b * 16 + k]) { has_c_ac = 1; break; }
            for (int k = 0; k < 4; k++)
                if (cdc_u_q[k] || cdc_v_q[k]) { has_c_dc = 1; break; }
            int cbp_c = has_c_ac ? 2 : (has_c_dc ? 1 : 0);
            int cbp = cbp_l | (cbp_c << 4);

            gcl_bw_ue(&bw, 0); /* mb_type = P_L0_16x16 */
            gcl_bw_se(&bw, mvx - mvp_x);
            gcl_bw_se(&bw, mvy - mvp_y);
            gcl_bw_ue(&bw, gcl_h264_inter_cbp_to_code(cbp));

            uint8_t ny[16] = {0}, nu[4] = {0}, nv[4] = {0};
            if (cbp != 0) {
                gcl_bw_se(&bw, 0); /* mb_qp_delta = 0 */
                for (int q = 0; q < 4; q++) {
                    if (!(cbp_l & (1 << q))) continue;
                    for (int b = q * 4; b < q * 4 + 4; b++) {
                        int bx = gcl_h264_bx4[b], by = gcl_h264_by4[b];
                        int nA = -1, nB = -1;
                        if (bx > 0) nA = (int)ny[gcl_h264_xy2blk[by * 4 + (bx - 1)]];
                        else if (mb_x > 0) nA = (int)left_y[by];
                        if (by > 0) nB = (int)ny[gcl_h264_xy2blk[(by - 1) * 4 + bx]];
                        int nC = (nA >= 0 && nB >= 0) ? ((nA + nB + 1) >> 1) : (nA >= 0 ? nA : (nB >= 0 ? nB : 0));
                        ny[b] = (uint8_t)gcl_cavlc_encode_block(&bw, my_ac + b * 16, 16, nC);
                    }
                }
                if (cbp_c >= 1) {
                    gcl_cavlc_encode_block(&bw, cdc_u_q, 4, -1);
                    gcl_cavlc_encode_block(&bw, cdc_v_q, 4, -1);
                }
                if (cbp_c == 2) {
                    for (int b = 0; b < 4; b++) {
                        int bx = b & 1, by = b >> 1;
                        int nA = bx ? (int)nu[by * 2] : (mb_x > 0 ? (int)left_u[by] : -1);
                        int nB = by ? (int)nu[bx] : -1;
                        int nC = (nA >= 0 && nB >= 0) ? ((nA + nB + 1) >> 1) : (nA >= 0 ? nA : (nB >= 0 ? nB : 0));
                        nu[b] = (uint8_t)gcl_cavlc_encode_block(&bw, muv_ac + b * 16 + 1, 15, nC);
                    }
                    for (int b = 0; b < 4; b++) {
                        int bx = b & 1, by = b >> 1;
                        int nA = bx ? (int)nv[by * 2] : (mb_x > 0 ? (int)left_v[by] : -1);
                        int nB = by ? (int)nv[bx] : -1;
                        int nC = (nA >= 0 && nB >= 0) ? ((nA + nB + 1) >> 1) : (nA >= 0 ? nA : (nB >= 0 ? nB : 0));
                        nv[b] = (uint8_t)gcl_cavlc_encode_block(&bw, muv_ac + (b + 4) * 16 + 1, 15, nC);
                    }
                }
            }
            left_y[0] = ny[gcl_h264_xy2blk[3]];
            left_y[1] = ny[gcl_h264_xy2blk[7]];
            left_y[2] = ny[gcl_h264_xy2blk[11]];
            left_y[3] = ny[gcl_h264_xy2blk[15]];
            left_u[0] = nu[1]; left_u[1] = nu[3];
            left_v[0] = nv[1]; left_v[1] = nv[3];
            has_left_intra = 0;
            has_left_inter = 1;
            cur_mv_x = mvx; cur_mv_y = mvy;
            if (recon_y) {
                int16_t udc[4], vdc[4];
                gcl_hadamard2x2_inv(cdc_u_q, qpc, udc);
                gcl_hadamard2x2_inv(cdc_v_q, qpc, vdc);
                int scale = gcl_h264_V[qp % 6][0] * (1 << (qp / 6));
                for (int b = 0; b < 16; ++b) {
                    int k = mb_idx*256+b*16;
                    y_ac[k] = (int16_t)((int64_t)y_ac[k] * scale);
                }
                for (int b = 0; b < 4; ++b) {
                    uv_ac[mb_idx*128+b*16] = udc[b];
                    uv_ac[mb_idx*128+64+b*16] = vdc[b];
                }
            }
            pred_y = 128; pred_u0 = 128; pred_u1 = 128; pred_v0 = 128; pred_v1 = 128;
            continue;
        }

        /* I_16x16 intra macroblock in P-slice */
        int16_t ldc_q[16], cdc_u_q[4], cdc_v_q[4];
        gcl_hadamard4x4_fwd(my_dc, pred_y, ldc_q, qp);
        gcl_hadamard2x2_fwd(muv_dc, pred_u0, pred_u1, cdc_u_q, qpc);
        gcl_hadamard2x2_fwd(muv_dc + 4, pred_v0, pred_v1, cdc_v_q, qpc);

        int has_l_ac = 0, has_c_ac = 0, has_c_dc = 0;
        for (int b = 0; b < 16 && !has_l_ac; b++)
            for (int k = 1; k < 16; k++)
                if (my_ac[b * 16 + k]) { has_l_ac = 1; break; }
        for (int b = 0; b < 8 && !has_c_ac; b++)
            for (int k = 1; k < 16; k++)
                if (muv_ac[b * 16 + k]) { has_c_ac = 1; break; }
        for (int k = 0; k < 4; k++)
            if (cdc_u_q[k] || cdc_v_q[k]) { has_c_dc = 1; break; }

        int cbp_c = has_c_ac ? 2 : (has_c_dc ? 1 : 0);
        int i_mb_type = 1 + 2 + (cbp_c << 2) + (has_l_ac ? 12 : 0);
        gcl_bw_ue(&bw, (uint32_t)(5 + i_mb_type)); /* P-slice Intra offset = +5 (Table 7-13) */
        gcl_bw_ue(&bw, 0); /* intra_chroma_pred_mode = DC */
        gcl_bw_se(&bw, 0); /* mb_qp_delta = 0 */

        uint8_t ny[16] = {0}, nu[4] = {0}, nv[4] = {0};
        int nc_dc = (mb_x > 0) ? (int)left_y[0] : 0;
        gcl_cavlc_encode_block(&bw, ldc_q, 16, nc_dc);

        if (has_l_ac) {
            for (int b = 0; b < 16; b++) {
                int bx = gcl_h264_bx4[b], by = gcl_h264_by4[b];
                int nA = -1, nB = -1;
                if (bx > 0) nA = (int)ny[gcl_h264_xy2blk[by * 4 + (bx - 1)]];
                else if (mb_x > 0) nA = (int)left_y[by];
                if (by > 0) nB = (int)ny[gcl_h264_xy2blk[(by - 1) * 4 + bx]];
                int nC = (nA >= 0 && nB >= 0) ? ((nA + nB + 1) >> 1) : (nA >= 0 ? nA : (nB >= 0 ? nB : 0));
                ny[b] = (uint8_t)gcl_cavlc_encode_block(&bw, my_ac + b * 16 + 1, 15, nC);
            }
        }
        if (cbp_c >= 1) {
            gcl_cavlc_encode_block(&bw, cdc_u_q, 4, -1);
            gcl_cavlc_encode_block(&bw, cdc_v_q, 4, -1);
        }
        if (cbp_c == 2) {
            for (int b = 0; b < 4; b++) {
                int bx = b & 1, by = b >> 1;
                int nA = bx ? (int)nu[by * 2] : (mb_x > 0 ? (int)left_u[by] : -1);
                int nB = by ? (int)nu[bx] : -1;
                int nC = (nA >= 0 && nB >= 0) ? ((nA + nB + 1) >> 1) : (nA >= 0 ? nA : (nB >= 0 ? nB : 0));
                nu[b] = (uint8_t)gcl_cavlc_encode_block(&bw, muv_ac + b * 16 + 1, 15, nC);
            }
            for (int b = 0; b < 4; b++) {
                int bx = b & 1, by = b >> 1;
                int nA = bx ? (int)nv[by * 2] : (mb_x > 0 ? (int)left_v[by] : -1);
                int nB = by ? (int)nv[bx] : -1;
                int nC = (nA >= 0 && nB >= 0) ? ((nA + nB + 1) >> 1) : (nA >= 0 ? nA : (nB >= 0 ? nB : 0));
                nv[b] = (uint8_t)gcl_cavlc_encode_block(&bw, muv_ac + (b + 4) * 16 + 1, 15, nC);
            }
        }

        left_y[0] = ny[gcl_h264_xy2blk[3]];
        left_y[1] = ny[gcl_h264_xy2blk[7]];
        left_y[2] = ny[gcl_h264_xy2blk[11]];
        left_y[3] = ny[gcl_h264_xy2blk[15]];
        left_u[0] = nu[1]; left_u[1] = nu[3];
        left_v[0] = nv[1]; left_v[1] = nv[3];
        has_left_intra = 1;
        has_left_inter = 0;
        cur_mv_x = 0; cur_mv_y = 0;

        if (recon_y || (mb_x + 1 < mb_w && (!mb_mode || mb_mode[mb_idx + 1] == 0))) {
            int16_t ldc_s[16], udc_s[4], vdc_s[4];
            gcl_hadamard4x4_inv(ldc_q, qp, ldc_s);
            gcl_hadamard2x2_inv(cdc_u_q, qpc, udc_s);
            gcl_hadamard2x2_inv(cdc_v_q, qpc, vdc_s);
            /* Entropy coding has consumed this MB. Prepare the IDCT input
             * in-place using the same decoded DC values as the receiver. */
            if (recon_y) {
                recon_y[mb_idx] = (uint8_t)pred_y;
                recon_uv[4*mb_idx] = (uint8_t)pred_u0;
                recon_uv[4*mb_idx+1] = (uint8_t)pred_u1;
                recon_uv[4*mb_idx+2] = (uint8_t)pred_v0;
                recon_uv[4*mb_idx+3] = (uint8_t)pred_v1;
                for (int b = 0; b < 16; ++b) y_ac[mb_idx*256+b*16] = ldc_s[b];
                for (int b = 0; b < 4; ++b) {
                    uv_ac[mb_idx*128+b*16] = udc_s[b];
                    uv_ac[mb_idx*128+64+b*16] = vdc_s[b];
                }
            }
            pred_y = gcl_idct_right_col_sum(my_ac, ldc_s, pred_y, qp, 0);
            gcl_idct_right_col_chroma(muv_ac, udc_s, pred_u0, pred_u1, qpc, &pred_u0, &pred_u1);
            gcl_idct_right_col_chroma(muv_ac + 64, vdc_s, pred_v0, pred_v1, qpc, &pred_v0, &pred_v1);
        }
    }
    if (skip_run > 0) gcl_bw_ue(&bw, skip_run);
    gcl_bw_rbsp_trailing(&bw);
    return bw.pos;
}

/* Decode one I-slice or P-slice (P_Skip + P_L0_16x16 + I_16x16) into quantized coeffs + pred + mode + MV arrays */
static inline int gcl_h264_decode_slice(
    const uint8_t *ebsp, size_t ebsp_len,
    uint8_t *rbsp_scratch,
    int16_t *y_q, int16_t *uv_q,
    uint8_t *y_pred, uint8_t *uv_pred,
    uint8_t *mb_mode, int16_t *mb_mv,
    int is_idr,
    int mb_w, int mb_h, int pps_init_qp) {
    size_t rlen = gcl_h264_ebsp_to_rbsp(ebsp, ebsp_len, rbsp_scratch);
    gcl_br_t br;
    gcl_br_init(&br, rbsp_scratch, rlen);

    int first_mb = (int)gcl_br_ue(&br);
    int slice_type = (int)gcl_br_ue(&br);
    int is_p = (slice_type == 0 || slice_type == 5);
    (void)gcl_br_ue(&br); /* pps_id */
    (void)gcl_br_get(&br, 4); /* frame_num */
    if (is_idr) {
        (void)gcl_br_ue(&br); /* idr_pic_id */
    }
    if (is_p) {
        if (gcl_br_get1(&br)) { (void)gcl_br_ue(&br); } /* num_ref_idx_active_override_flag */
        if (gcl_br_get1(&br)) { /* ref_pic_list_modification_flag_l0 */
            for (;;) {
                uint32_t op = gcl_br_ue(&br);
                if (op == 3) break;
                (void)gcl_br_ue(&br);
            }
        }
    }
    if (is_idr) {
        (void)gcl_br_get(&br, 2); /* dec_ref_pic_marking: no_output_of_prior, long_term */
    } else {
        (void)gcl_br_get1(&br); /* adaptive_ref_pic_marking_mode_flag (0 = sliding window) */
    }
    int qp = pps_init_qp + (int)gcl_br_se(&br);
    int disable_dblk = (int)gcl_br_ue(&br);
    if (disable_dblk != 1) { (void)gcl_br_se(&br); (void)gcl_br_se(&br); }
    int qpc = gcl_h264_qpc[qp < 0 ? 0 : (qp > 51 ? 51 : qp)];

    int pred_y = 128, pred_u0 = 128, pred_u1 = 128, pred_v0 = 128, pred_v1 = 128;
    uint8_t left_y[4] = {0,0,0,0}, left_u[2] = {0,0}, left_v[2] = {0,0};
    int has_left_intra = 0;
    int has_left_inter = 0;
    int cur_mv_x = 0, cur_mv_y = 0;
    int mb_y = first_mb / mb_w;
    int mb_x0 = first_mb % mb_w;

    for (int mb_x = mb_x0; mb_x < mb_w && mb_y < mb_h; mb_x++) {
        if (br.byte_pos >= br.len) break;
        if (is_p) {
            uint32_t skip_run = gcl_br_ue(&br);
            for (uint32_t sk = 0; sk < skip_run && mb_x < mb_w; sk++, mb_x++) {
                int sidx = mb_y * mb_w + mb_x;
                int smvx = (has_left_inter && (cur_mv_x || cur_mv_y)) ? cur_mv_x : 0;
                int smvy = (has_left_inter && (cur_mv_x || cur_mv_y)) ? cur_mv_y : 0;
                if (mb_mode) mb_mode[sidx] = 1;
                if (mb_mv) { mb_mv[sidx * 2 + 0] = (int16_t)smvx; mb_mv[sidx * 2 + 1] = (int16_t)smvy; }
                has_left_intra = 0;
                has_left_inter = 1;
                cur_mv_x = smvx; cur_mv_y = smvy;
                pred_y = 128; pred_u0 = 128; pred_u1 = 128; pred_v0 = 128; pred_v1 = 128;
                left_y[0] = left_y[1] = left_y[2] = left_y[3] = 0;
                left_u[0] = left_u[1] = 0;
                left_v[0] = left_v[1] = 0;
            }
            if (mb_x >= mb_w || br.byte_pos >= br.len) break;
        }
        int mb_idx = mb_y * mb_w + mb_x;
        int16_t *my_q = y_q + (size_t)mb_idx * 256;
        int16_t *muv_q = uv_q + (size_t)mb_idx * 128;
        memset(my_q, 0, 256 * sizeof(int16_t));
        memset(muv_q, 0, 128 * sizeof(int16_t));

        int raw_type = (int)gcl_br_ue(&br);
        if (is_p && raw_type == 0) {
            /* P_L0_16x16 Inter macroblock */
            int mvd_x = (int)gcl_br_se(&br);
            int mvd_y = (int)gcl_br_se(&br);
            int mvx = (has_left_inter ? cur_mv_x : 0) + mvd_x;
            int mvy = (has_left_inter ? cur_mv_y : 0) + mvd_y;
            uint32_t cbp_code = gcl_br_ue(&br);
            if (cbp_code >= 48U) return -8;
            int cbp = (int)gcl_h264_inter_cbp[cbp_code];
            int cbp_l = cbp & 15;
            int cbp_c = cbp >> 4;
            uint8_t ny[16] = {0}, nu[4] = {0}, nv[4] = {0};
            if (cbp != 0) {
                int dqp = (int)gcl_br_se(&br);
                qp += dqp;
                qpc = gcl_h264_qpc[qp < 0 ? 0 : (qp > 51 ? 51 : qp)];
                int qp_mod = qp % 6, qp_div = qp / 6;
                int v0 = gcl_h264_V[qp_mod][0];
                for (int q = 0; q < 4; q++) {
                    if (!(cbp_l & (1 << q))) continue;
                    for (int b = q * 4; b < q * 4 + 4; b++) {
                        int bx = gcl_h264_bx4[b], by = gcl_h264_by4[b];
                        int nA = -1, nB = -1;
                        if (bx > 0) nA = (int)ny[gcl_h264_xy2blk[by * 4 + (bx - 1)]];
                        else if (mb_x > 0) nA = (int)left_y[by];
                        if (by > 0) nB = (int)ny[gcl_h264_xy2blk[(by - 1) * 4 + bx]];
                        int nC = (nA >= 0 && nB >= 0) ? ((nA + nB + 1) >> 1) : (nA >= 0 ? nA : (nB >= 0 ? nB : 0));
                        int tc = gcl_cavlc_decode_block(&br, my_q + b * 16, 16, nC);
                        if (tc < 0) return -9;
                        ny[b] = (uint8_t)tc;
                        /* Dequantize Luma 4x4 DC (slot 0) to match k_dec_mb_idct_recon convention! */
                        my_q[b * 16] = (int16_t)(((int)my_q[b * 16] * v0) << qp_div);
                    }
                }
                int16_t cdc_u_q[4] = {0}, cdc_v_q[4] = {0};
                if (cbp_c >= 1) {
                    if (gcl_cavlc_decode_block(&br, cdc_u_q, 4, -1) < 0) return -10;
                    if (gcl_cavlc_decode_block(&br, cdc_v_q, 4, -1) < 0) return -11;
                    int16_t udc_s[4], vdc_s[4];
                    gcl_hadamard2x2_inv(cdc_u_q, qpc, udc_s);
                    gcl_hadamard2x2_inv(cdc_v_q, qpc, vdc_s);
                    for (int b = 0; b < 4; b++) {
                        muv_q[b * 16] = udc_s[b];
                        muv_q[(b + 4) * 16] = vdc_s[b];
                    }
                }
                if (cbp_c == 2) {
                    for (int b = 0; b < 4; b++) {
                        int bx = b & 1, by = b >> 1;
                        int nA = bx ? (int)nu[by * 2] : (mb_x > 0 ? (int)left_u[by] : -1);
                        int nB = by ? (int)nu[bx] : -1;
                        int nC = (nA >= 0 && nB >= 0) ? ((nA + nB + 1) >> 1) : (nA >= 0 ? nA : (nB >= 0 ? nB : 0));
                        int tc = gcl_cavlc_decode_block(&br, muv_q + b * 16 + 1, 15, nC);
                        if (tc < 0) return -12;
                        nu[b] = (uint8_t)tc;
                    }
                    for (int b = 0; b < 4; b++) {
                        int bx = b & 1, by = b >> 1;
                        int nA = bx ? (int)nv[by * 2] : (mb_x > 0 ? (int)left_v[by] : -1);
                        int nB = by ? (int)nv[bx] : -1;
                        int nC = (nA >= 0 && nB >= 0) ? ((nA + nB + 1) >> 1) : (nA >= 0 ? nA : (nB >= 0 ? nB : 0));
                        int tc = gcl_cavlc_decode_block(&br, muv_q + (b + 4) * 16 + 1, 15, nC);
                        if (tc < 0) return -13;
                        nv[b] = (uint8_t)tc;
                    }
                }
            }
            if (mb_mode) mb_mode[mb_idx] = (cbp == 0) ? 1 : 2;
            if (mb_mv) { mb_mv[mb_idx * 2 + 0] = (int16_t)mvx; mb_mv[mb_idx * 2 + 1] = (int16_t)mvy; }
            left_y[0] = ny[gcl_h264_xy2blk[3]];
            left_y[1] = ny[gcl_h264_xy2blk[7]];
            left_y[2] = ny[gcl_h264_xy2blk[11]];
            left_y[3] = ny[gcl_h264_xy2blk[15]];
            left_u[0] = nu[1]; left_u[1] = nu[3];
            left_v[0] = nv[1]; left_v[1] = nv[3];
            has_left_intra = 0;
            has_left_inter = 1;
            cur_mv_x = mvx; cur_mv_y = mvy;
            pred_y = 128; pred_u0 = 128; pred_u1 = 128; pred_v0 = 128; pred_v1 = 128;
            continue;
        }

        if (mb_mode) mb_mode[mb_idx] = 0;
        if (mb_mv) { mb_mv[mb_idx * 2 + 0] = 0; mb_mv[mb_idx * 2 + 1] = 0; }
        int mb_type = is_p ? (raw_type - 5) : raw_type;
        if (mb_type < 1 || mb_type > 24) return -1;
        (void)gcl_br_ue(&br); /* intra_chroma_pred_mode */
        int mt = mb_type - 1;
        int cbp_l = (mt >= 12) ? 15 : 0;
        int cbp_c = (mt % 12) >> 2;
        int dqp = (int)gcl_br_se(&br);
        qp += dqp;
        qpc = gcl_h264_qpc[qp < 0 ? 0 : (qp > 51 ? 51 : qp)];

        int16_t ldc_q[16] = {0}, cdc_u_q[4] = {0}, cdc_v_q[4] = {0};
        uint8_t ny[16] = {0}, nu[4] = {0}, nv[4] = {0};
        int nc_dc = (mb_x > 0) ? (int)left_y[0] : 0;
        if (gcl_cavlc_decode_block(&br, ldc_q, 16, nc_dc) < 0) return -2;

        if (cbp_l) {
            for (int b = 0; b < 16; b++) {
                int bx = gcl_h264_bx4[b], by = gcl_h264_by4[b];
                int nA = -1, nB = -1;
                if (bx > 0) nA = (int)ny[gcl_h264_xy2blk[by * 4 + (bx - 1)]];
                else if (mb_x > 0) nA = (int)left_y[by];
                if (by > 0) nB = (int)ny[gcl_h264_xy2blk[(by - 1) * 4 + bx]];
                int nC = (nA >= 0 && nB >= 0) ? ((nA + nB + 1) >> 1) : (nA >= 0 ? nA : (nB >= 0 ? nB : 0));
                int tc = gcl_cavlc_decode_block(&br, my_q + b * 16 + 1, 15, nC);
                if (tc < 0) return -3;
                ny[b] = (uint8_t)tc;
            }
        }
        if (cbp_c >= 1) {
            if (gcl_cavlc_decode_block(&br, cdc_u_q, 4, -1) < 0) return -4;
            if (gcl_cavlc_decode_block(&br, cdc_v_q, 4, -1) < 0) return -5;
        }
        if (cbp_c == 2) {
            for (int b = 0; b < 4; b++) {
                int bx = b & 1, by = b >> 1;
                int nA = bx ? (int)nu[by * 2] : (mb_x > 0 ? (int)left_u[by] : -1);
                int nB = by ? (int)nu[bx] : -1;
                int nC = (nA >= 0 && nB >= 0) ? ((nA + nB + 1) >> 1) : (nA >= 0 ? nA : (nB >= 0 ? nB : 0));
                int tc = gcl_cavlc_decode_block(&br, muv_q + b * 16 + 1, 15, nC);
                if (tc < 0) return -6;
                nu[b] = (uint8_t)tc;
            }
            for (int b = 0; b < 4; b++) {
                int bx = b & 1, by = b >> 1;
                int nA = bx ? (int)nv[by * 2] : (mb_x > 0 ? (int)left_v[by] : -1);
                int nB = by ? (int)nv[bx] : -1;
                int nC = (nA >= 0 && nB >= 0) ? ((nA + nB + 1) >> 1) : (nA >= 0 ? nA : (nB >= 0 ? nB : 0));
                int tc = gcl_cavlc_decode_block(&br, muv_q + (b + 4) * 16 + 1, 15, nC);
                if (tc < 0) return -7;
                nv[b] = (uint8_t)tc;
            }
        }

        int16_t ldc_s[16], udc_s[4], vdc_s[4];
        gcl_hadamard4x4_inv(ldc_q, qp, ldc_s);
        gcl_hadamard2x2_inv(cdc_u_q, qpc, udc_s);
        gcl_hadamard2x2_inv(cdc_v_q, qpc, vdc_s);
        for (int b = 0; b < 16; b++) my_q[b * 16] = ldc_s[b];
        for (int b = 0; b < 4; b++) {
            muv_q[b * 16] = udc_s[b];
            muv_q[(b + 4) * 16] = vdc_s[b];
        }
        y_pred[mb_idx] = (uint8_t)pred_y;
        uv_pred[mb_idx * 4 + 0] = (uint8_t)pred_u0;
        uv_pred[mb_idx * 4 + 1] = (uint8_t)pred_u1;
        uv_pred[mb_idx * 4 + 2] = (uint8_t)pred_v0;
        uv_pred[mb_idx * 4 + 3] = (uint8_t)pred_v1;

        left_y[0] = ny[gcl_h264_xy2blk[3]];
        left_y[1] = ny[gcl_h264_xy2blk[7]];
        left_y[2] = ny[gcl_h264_xy2blk[11]];
        left_y[3] = ny[gcl_h264_xy2blk[15]];
        left_u[0] = nu[1]; left_u[1] = nu[3];
        left_v[0] = nv[1]; left_v[1] = nv[3];
        has_left_intra = 1;
        has_left_inter = 0;
        cur_mv_x = 0; cur_mv_y = 0;

        if (mb_x + 1 < mb_w) {
            pred_y = gcl_idct_right_col_sum(my_q, ldc_s, pred_y, qp, 0);
            gcl_idct_right_col_chroma(muv_q, udc_s, pred_u0, pred_u1, qpc, &pred_u0, &pred_u1);
            gcl_idct_right_col_chroma(muv_q + 64, vdc_s, pred_v0, pred_v1, qpc, &pred_v0, &pred_v1);
        }
    }
    return qp;
}

static inline int gcl_h264_parse_sps(const uint8_t *ebsp, size_t ebsp_len, int *out_w, int *out_h, uint32_t *fps_n, uint32_t *fps_d, int *square) {
    uint8_t rbsp[256];
    if (ebsp_len > sizeof(rbsp)) ebsp_len = sizeof(rbsp);
    size_t rlen = gcl_h264_ebsp_to_rbsp(ebsp, ebsp_len, rbsp);
    gcl_br_t br;
    gcl_br_init(&br, rbsp, rlen);
    int profile_idc = (int)gcl_br_get(&br, 8); (void)profile_idc;
    (void)gcl_br_get(&br, 8); /* constraints */
    (void)gcl_br_get(&br, 8); /* level_idc */
    (void)gcl_br_ue(&br);     /* sps_id */
    if (profile_idc == 100 || profile_idc == 110 || profile_idc == 122 || profile_idc == 244) {
        uint32_t cf = gcl_br_ue(&br);
        if (cf == 3) (void)gcl_br_get1(&br);
        (void)gcl_br_ue(&br); (void)gcl_br_ue(&br); (void)gcl_br_get1(&br);
        if (gcl_br_get1(&br)) { /* scaling matrix */ return -1; }
    }
    (void)gcl_br_ue(&br); /* log2_max_frame_num_minus4 */
    uint32_t poc_type = gcl_br_ue(&br);
    if (poc_type == 0) (void)gcl_br_ue(&br);
    else if (poc_type == 1) {
        (void)gcl_br_get1(&br); (void)gcl_br_se(&br); (void)gcl_br_se(&br);
        uint32_t n = gcl_br_ue(&br);
        for (uint32_t i = 0; i < n; i++) (void)gcl_br_se(&br);
    }
    (void)gcl_br_ue(&br); /* max_num_ref_frames */
    (void)gcl_br_get1(&br); /* gaps */
    int mb_w = (int)gcl_br_ue(&br) + 1;
    int mb_h = (int)gcl_br_ue(&br) + 1;
    if (!gcl_br_get1(&br)) return -1; /* progressive only */
    (void)gcl_br_get1(&br); /* direct_8x8 */
    int w = mb_w * 16, h = mb_h * 16;
    if (gcl_br_get1(&br)) { /* frame_cropping_flag */
        int cl = (int)gcl_br_ue(&br), cr = (int)gcl_br_ue(&br);
        int ct = (int)gcl_br_ue(&br), cb = (int)gcl_br_ue(&br);
        w -= 2 * (cl + cr);
        h -= 2 * (ct + cb);
    }
    *fps_n = *fps_d = 0;
    *square = 0;
    if (gcl_br_get1(&br)) {
        if (gcl_br_get1(&br)) {
            uint32_t sar = gcl_br_get(&br,8);
            *square = sar == 1;
            if (sar == 255) (void)gcl_br_get(&br,32);
        }
        if (gcl_br_get1(&br)) (void)gcl_br_get1(&br);
        if (gcl_br_get1(&br)) {
            (void)gcl_br_get(&br,4);
            if (gcl_br_get1(&br)) (void)gcl_br_get(&br,24);
        }
        if (gcl_br_get1(&br)) { (void)gcl_br_ue(&br); (void)gcl_br_ue(&br); }
        if (gcl_br_get1(&br)) {
            uint32_t tick = gcl_br_get(&br,32);
            uint32_t scale = gcl_br_get(&br,32);
            if (tick && scale && (!(scale & 1) || tick <= 0x7FFFFFFFU)) {
                *fps_n = (scale & 1) ? scale : scale / 2;
                *fps_d = (scale & 1) ? tick * 2 : tick;
            }
        }
    }
    *out_w = w; *out_h = h;
    return 0;
}

#endif /* GCL_H264_CAVLC_H */
