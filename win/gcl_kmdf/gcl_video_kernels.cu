#include <stdint.h>

__device__ __forceinline__ int gcl_clip255(int v) {
    return v < 0 ? 0 : (v > 255 ? 255 : v);
}

/* H.264 Table 8-14 MF[qp%6][pos_class], class: 0=(even,even), 1=(odd,odd), 2=mixed */
__device__ __constant__ int c_MF[6][3] = {
    { 13107, 5243, 8066 },
    { 11916, 4660, 7490 },
    { 10082, 4194, 6554 },
    {  9362, 3647, 5825 },
    {  8192, 3355, 5243 },
    {  7282, 2893, 4559 },
};

/* H.264 Table 8-15 LevelScale4x4 (default flat scaling list 16) */
__device__ __constant__ int c_V[6][3] = {
    { 10, 16, 13 },
    { 11, 18, 14 },
    { 13, 20, 16 },
    { 14, 23, 18 },
    { 16, 25, 20 },
    { 18, 29, 23 },
};

__device__ __constant__ uint8_t c_qpc[52] = {
     0, 1, 2, 3, 4, 5, 6, 7, 8, 9,10,11,12,13,14,15,
    16,17,18,19,20,21,22,23,24,25,26,27,28,29,29,30,
    31,32,32,33,34,34,35,35,36,36,37,37,37,38,38,38,
    39,39,39,39
};

/* H.264 4x4 zigzag scan: k -> (r<<2)|c */
__device__ __constant__ uint8_t c_zz4[16] = {
    0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15
};

/* H.264 16x16 luma 4x4 block scan order: blk -> (bx, by) in pixels */
__device__ __constant__ uint8_t c_blk_x[16] = {
    0, 4, 0, 4, 8,12, 8,12, 0, 4, 0, 4, 8,12, 8,12
};
__device__ __constant__ uint8_t c_blk_y[16] = {
    0, 0, 4, 4, 0, 0, 4, 4, 8, 8,12,12, 8, 8,12,12
};

__device__ __forceinline__ int gcl_pos_cls(int r, int c) {
    if (((r | c) & 1) == 0) return 0;
    if ((r & c & 1) != 0)   return 1;
    return 2;
}

__device__ __forceinline__ void gcl_fdct4x4_quant(
    const int x[16],
    int16_t out_zz[16],
    int16_t *out_dc,
    int qp_mod,
    int qbits,
    int f_rnd) {
    int t[16];
    for (int r = 0; r < 4; r++) {
        int i = r * 4;
        int s0 = x[i + 0] + x[i + 3];
        int s1 = x[i + 1] + x[i + 2];
        int s2 = x[i + 1] - x[i + 2];
        int s3 = x[i + 0] - x[i + 3];
        t[i + 0] = s0 + s1;
        t[i + 1] = (s3 << 1) + s2;
        t[i + 2] = s0 - s1;
        t[i + 3] = s3 - (s2 << 1);
    }
    int w[16];
    for (int c = 0; c < 4; c++) {
        int s0 = t[0 + c] + t[12 + c];
        int s1 = t[4 + c] + t[8 + c];
        int s2 = t[4 + c] - t[8 + c];
        int s3 = t[0 + c] - t[12 + c];
        w[0 + c]  = s0 + s1;
        w[4 + c]  = (s3 << 1) + s2;
        w[8 + c]  = s0 - s1;
        w[12 + c] = s3 - (s2 << 1);
    }
    *out_dc = (int16_t)w[0];
    out_zz[0] = 0;
    for (int k = 1; k < 16; k++) {
        int rc = c_zz4[k];
        int r = rc >> 2, c = rc & 3;
        int v = w[rc];
        int av = v < 0 ? -v : v;
        int q = (av * c_MF[qp_mod][gcl_pos_cls(r, c)] + f_rnd) >> qbits;
        out_zz[k] = (int16_t)(v < 0 ? -q : q);
    }
}

/* Full 16-coeff 4x4 FDCT + Inter quantization (includes DC at zz[0], Inter rounding f = (1<<qbits)/6) */
__device__ __forceinline__ void gcl_fdct4x4_quant_inter(
    const int x[16],
    int16_t out_zz[16],
    int16_t *out_dc_raw,
    int qp_mod,
    int qbits,
    int f_rnd,
    int quant_dc) {
    int t[16];
    for (int r = 0; r < 4; r++) {
        int i = r * 4;
        int s0 = x[i + 0] + x[i + 3];
        int s1 = x[i + 1] + x[i + 2];
        int s2 = x[i + 1] - x[i + 2];
        int s3 = x[i + 0] - x[i + 3];
        t[i + 0] = s0 + s1;
        t[i + 1] = (s3 << 1) + s2;
        t[i + 2] = s0 - s1;
        t[i + 3] = s3 - (s2 << 1);
    }
    int w[16];
    for (int c = 0; c < 4; c++) {
        int s0 = t[0 + c] + t[12 + c];
        int s1 = t[4 + c] + t[8 + c];
        int s2 = t[4 + c] - t[8 + c];
        int s3 = t[0 + c] - t[12 + c];
        w[0 + c]  = s0 + s1;
        w[4 + c]  = (s3 << 1) + s2;
        w[8 + c]  = s0 - s1;
        w[12 + c] = s3 - (s2 << 1);
    }
    if (out_dc_raw) *out_dc_raw = (int16_t)w[0];
    if (quant_dc) {
        int v = w[0];
        int av = v < 0 ? -v : v;
        int q = (av * c_MF[qp_mod][0] + f_rnd) >> qbits;
        out_zz[0] = (int16_t)(v < 0 ? -q : q);
    } else {
        out_zz[0] = 0;
    }
    for (int k = 1; k < 16; k++) {
        int rc = c_zz4[k];
        int r = rc >> 2, c = rc & 3;
        int v = w[rc];
        int av = v < 0 ? -v : v;
        int q = (av * c_MF[qp_mod][gcl_pos_cls(r, c)] + f_rnd) >> qbits;
        out_zz[k] = (int16_t)(v < 0 ? -q : q);
    }
}

__device__ __forceinline__ int gcl_clamp_i(int v, int hi) {
    return v < 0 ? 0 : (v > hi ? hi : v);
}

/* One CTA per macroblock, 24 threads (0..15 = 16 Luma 4x4, 16..19 = 4 U 4x4, 20..23 = 4 V 4x4).
 * Computes raw DC sum (invariant up to -16*pred) + exact quantized AC in zigzag order. */
extern "C" __global__ void k_enc_mb_dct_quant(
    const uint8_t *__restrict__ y_plane,
    int y_pitch,
    const uint8_t *__restrict__ uv_plane,
    int uv_pitch,
    int16_t *__restrict__ out_y_ac,
    int16_t *__restrict__ out_y_dc,
    int16_t *__restrict__ out_uv_ac,
    int16_t *__restrict__ out_uv_dc,
    int mb_w,
    int mb_h,
    int w,
    int h,
    int qp) {
    int mb_idx = (int)blockIdx.x;
    int total_mbs = mb_w * mb_h;
    if (mb_idx >= total_mbs) return;
    int t = (int)threadIdx.x;
    if (t >= 24) return;

    int mb_x = mb_idx % mb_w;
    int mb_y = mb_idx / mb_w;

    if (t < 16) {
        int qp_mod = qp % 6;
        int qbits = 15 + (qp / 6);
        int f_rnd = (1 << qbits) / 3;
        int bx = mb_x * 16 + (int)c_blk_x[t];
        int by = mb_y * 16 + (int)c_blk_y[t];
        int x[16];
        for (int r = 0; r < 4; r++) {
            int sy = by + r;
            if (sy >= h) sy = h - 1;
            const uint8_t *row = y_plane + sy * y_pitch;
            for (int c = 0; c < 4; c++) {
                int sx = bx + c;
                if (sx >= w) sx = w - 1;
                x[r * 4 + c] = (int)row[sx];
            }
        }
        int16_t zz[16];
        int16_t dc = 0;
        gcl_fdct4x4_quant(x, zz, &dc, qp_mod, qbits, f_rnd);
        out_y_dc[mb_idx * 16 + t] = dc;
        int16_t *dst = out_y_ac + (size_t)mb_idx * 256 + t * 16;
        for (int k = 0; k < 16; k++) dst[k] = zz[k];
    } else {
        int qpc = (int)c_qpc[qp < 0 ? 0 : (qp > 51 ? 51 : qp)];
        int qp_mod = qpc % 6;
        int qbits = 15 + (qpc / 6);
        int f_rnd = (1 << qbits) / 3;
        int is_v = (t >= 20) ? 1 : 0;
        int cb = (t - 16) & 3;
        int bx = mb_x * 8 + ((cb & 1) * 4);
        int by = mb_y * 8 + ((cb >> 1) * 4);
        int cw = w >> 1, ch = h >> 1;
        int x[16];
        for (int r = 0; r < 4; r++) {
            int sy = by + r;
            if (sy >= ch) sy = ch - 1;
            const uint8_t *row = uv_plane + sy * uv_pitch;
            for (int c = 0; c < 4; c++) {
                int sx = bx + c;
                if (sx >= cw) sx = cw - 1;
                x[r * 4 + c] = (int)row[sx * 2 + is_v];
            }
        }
        int16_t zz[16];
        int16_t dc = 0;
        gcl_fdct4x4_quant(x, zz, &dc, qp_mod, qbits, f_rnd);
        out_uv_dc[mb_idx * 8 + (t - 16)] = dc;
        int16_t *dst = out_uv_ac + (size_t)mb_idx * 128 + (t - 16) * 16;
        for (int k = 0; k < 16; k++) dst[k] = zz[k];
    }
}

/* One CTA per macroblock (32 threads): compute 16x16 Y + 8x8 UV SAD against reference NV12 in VRAM.
 * Marks out_skip[mb_idx] = 1 when SAD <= threshold; otherwise copies current MB into ref in-place. */
extern "C" __global__ void k_enc_mb_sad_skip(
    const uint8_t *__restrict__ cur_y,
    int cur_y_pitch,
    const uint8_t *__restrict__ cur_uv,
    int cur_uv_pitch,
    uint8_t *__restrict__ ref_y,
    int ref_y_pitch,
    uint8_t *__restrict__ ref_uv,
    int ref_uv_pitch,
    uint8_t *__restrict__ out_skip,
    int mb_w,
    int mb_h,
    int w,
    int h,
    int thr_y,
    int thr_uv) {
    int mb_idx = (int)blockIdx.x;
    if (mb_idx >= mb_w * mb_h) return;
    int t = (int)threadIdx.x;
    int mb_x = mb_idx % mb_w;
    int mb_y = mb_idx / mb_w;

    __shared__ int s_sad_y[32];
    __shared__ int s_sad_uv[32];

    int sy_acc = 0;
    if (t < 16) {
        int by = mb_y * 16 + t;
        int cy = by < h ? by : (h - 1);
        const uint8_t *crow = cur_y + cy * cur_y_pitch;
        const uint8_t *rrow = ref_y + cy * ref_y_pitch;
        int bx = mb_x * 16;
        for (int c = 0; c < 16; c++) {
            int cx = bx + c;
            if (cx >= w) cx = w - 1;
            int d = (int)crow[cx] - (int)rrow[cx];
            sy_acc += (d < 0 ? -d : d);
        }
    }
    int suv_acc = 0;
    if (t < 8) {
        int cw = w >> 1, ch = h >> 1;
        int by = mb_y * 8 + t;
        int cy = by < ch ? by : (ch - 1);
        const uint8_t *crow = cur_uv + cy * cur_uv_pitch;
        const uint8_t *rrow = ref_uv + cy * ref_uv_pitch;
        int bx = mb_x * 8;
        for (int c = 0; c < 8; c++) {
            int cx = bx + c;
            if (cx >= cw) cx = cw - 1;
            int du = (int)crow[cx * 2] - (int)rrow[cx * 2];
            int dv = (int)crow[cx * 2 + 1] - (int)rrow[cx * 2 + 1];
            suv_acc += (du < 0 ? -du : du) + (dv < 0 ? -dv : dv);
        }
    }
    s_sad_y[t] = sy_acc;
    s_sad_uv[t] = suv_acc;
    __syncthreads();

    if (t == 0) {
        int ty = 0, tuv = 0;
        for (int i = 0; i < 16; i++) ty += s_sad_y[i];
        for (int i = 0; i < 8; i++) tuv += s_sad_uv[i];
        int is_skip = (ty <= thr_y && tuv <= thr_uv) ? 1 : 0;
        s_sad_y[0] = is_skip;
        if (out_skip) out_skip[mb_idx] = (uint8_t)is_skip;
    }
    __syncthreads();

    if (s_sad_y[0] == 0) {
        if (t < 16) {
            int by = mb_y * 16 + t;
            if (by < h) {
                const uint8_t *crow = cur_y + by * cur_y_pitch;
                uint8_t *rrow = ref_y + by * ref_y_pitch;
                int bx = mb_x * 16;
                for (int c = 0; c < 16 && (bx + c) < w; c++) rrow[bx + c] = crow[bx + c];
            }
        }
        if (t < 8) {
            int cw = w >> 1, ch = h >> 1;
            int by = mb_y * 8 + t;
            if (by < ch) {
                const uint8_t *crow = cur_uv + by * cur_uv_pitch;
                uint8_t *rrow = ref_uv + by * ref_uv_pitch;
                int bx = mb_x * 8;
                for (int c = 0; c < 8 && (bx + c) < cw; c++) {
                    rrow[(bx + c) * 2]     = crow[(bx + c) * 2];
                    rrow[(bx + c) * 2 + 1] = crow[(bx + c) * 2 + 1];
                }
            }
        }
    }
}

/* Phase 4: GPU 3-step Motion Estimation + Inter/Intra Mode Decision + 4x4 Residual FDCT/Quant.
 * One CTA per MB (32 threads). Searches even full-pel offsets in [-16..+16] (quarter-pel MV
 * divisible by 8 -> exact integer pixel offsets in BOTH Y and 4:2:0 UV, zero sub-pel drift!).
 * Outputs:
 *   out_mode[mb_idx]: 0 = I_16x16, 1 = P_Skip candidate (mv=0,0), 2 = P_L0_16x16 (with residual)
 *   out_mv[2*mb_idx + 0..1]: (mvx, mvy) in quarter-pel units
 *   out_y_ac / out_y_dc / out_uv_ac / out_uv_dc: exact quantized coeffs for chosen mode! */
/* ITU-T H.264 Section 8.4.2.2.2 bit-exact 1/8-pel chroma bilinear interpolation.
 * For full-pel luma MVs (mvx = dx<<2, mvy = dy<<2), fx and fy are in {0, 4}. */
__device__ __forceinline__ int gcl_h264_chroma_pred(
    const uint8_t *__restrict__ ref_uv, int ref_uv_pitch,
    int cw, int ch, int bx, int by, int mvx, int mvy, int is_v) {
    int ix = mvx >> 3;
    int iy = mvy >> 3;
    int fx = mvx & 7;
    int fy = mvy & 7;
    int x0 = gcl_clamp_i(bx + ix, cw - 1);
    int y0 = gcl_clamp_i(by + iy, ch - 1);
    if ((fx | fy) == 0) {
        return (int)ref_uv[y0 * ref_uv_pitch + x0 * 2 + is_v];
    }
    int x1 = gcl_clamp_i(bx + ix + 1, cw - 1);
    int y1 = gcl_clamp_i(by + iy + 1, ch - 1);
    int a = (int)ref_uv[y0 * ref_uv_pitch + x0 * 2 + is_v];
    int b = (int)ref_uv[y0 * ref_uv_pitch + x1 * 2 + is_v];
    int c = (int)ref_uv[y1 * ref_uv_pitch + x0 * 2 + is_v];
    int d = (int)ref_uv[y1 * ref_uv_pitch + x1 * 2 + is_v];
    return ((8 - fx) * (8 - fy) * a + fx * (8 - fy) * b +
            (8 - fx) * fy * c + fx * fy * d + 32) >> 6;
}

extern "C" __global__ void k_enc_me_p16x16(
    const uint8_t *__restrict__ cur_y,
    int cur_y_pitch,
    const uint8_t *__restrict__ cur_uv,
    int cur_uv_pitch,
    const uint8_t *__restrict__ ref_y,
    int ref_y_pitch,
    const uint8_t *__restrict__ ref_uv,
    int ref_uv_pitch,
    int16_t *__restrict__ out_y_ac,
    int16_t *__restrict__ out_y_dc,
    int16_t *__restrict__ out_uv_ac,
    int16_t *__restrict__ out_uv_dc,
    uint8_t *__restrict__ out_mode,
    int16_t *__restrict__ out_mv,
    int mb_w,
    int mb_h,
    int w,
    int h,
    int qp,
    int thr_skip_y,
    int thr_skip_uv,
    int me_radius,
    int aq_strength,
    uint32_t *__restrict__ out_stats) {
    int mb_idx = (int)blockIdx.x;
    if (mb_idx >= mb_w * mb_h) return;
    int t = (int)threadIdx.x;
    int mb_x = mb_idx % mb_w;
    int mb_y = mb_idx / mb_w;
    int bx0 = mb_x * 16;
    int by0 = mb_y * 16;
    int cw = w >> 1, ch = h >> 1;

    __shared__ uint8_t s_cur[16][16];
    __shared__ int s_tmp[32];
    __shared__ int s_best_dx, s_best_dy, s_best_sad, s_mode;
    __shared__ int s_mean_y, s_intra_sad, s_aq_rnd_num;

    /* Load 16x16 current luma MB into shared memory */
    if (t < 16) {
        int sy = gcl_clamp_i(by0 + t, h - 1);
        const uint8_t *row = cur_y + sy * cur_y_pitch;
        for (int c = 0; c < 16; c++) {
            s_cur[t][c] = row[gcl_clamp_i(bx0 + c, w - 1)];
        }
    }
    __syncthreads();

    /* Step 0: compute zero-MV SAD (Y + UV) and intra mean/variance for AQ + skip */
    int z_y = 0, z_uv = 0, sum_y = 0;
    if (t < 16) {
        int sy = gcl_clamp_i(by0 + t, h - 1);
        const uint8_t *rrow = ref_y + sy * ref_y_pitch;
        for (int c = 0; c < 16; c++) {
            int cv = (int)s_cur[t][c];
            int rv = (int)rrow[gcl_clamp_i(bx0 + c, w - 1)];
            int d = cv - rv;
            z_y += (d < 0 ? -d : d);
            sum_y += cv;
        }
    }
    if (t < 8) {
        int sy = gcl_clamp_i(mb_y * 8 + t, ch - 1);
        const uint8_t *crow = cur_uv + sy * cur_uv_pitch;
        const uint8_t *rrow = ref_uv + sy * ref_uv_pitch;
        for (int c = 0; c < 8; c++) {
            int cx = gcl_clamp_i(mb_x * 8 + c, cw - 1);
            int du = (int)crow[cx * 2] - (int)rrow[cx * 2];
            int dv = (int)crow[cx * 2 + 1] - (int)rrow[cx * 2 + 1];
            z_uv += (du < 0 ? -du : du) + (dv < 0 ? -dv : dv);
        }
    }
    s_tmp[t] = sum_y;
    __syncthreads();
    if (t == 0) {
        int acc = 0;
        for (int i = 0; i < 16; i++) acc += s_tmp[i];
        s_mean_y = (acc + 128) >> 8;
    }
    __syncthreads();
    int mean_y = s_mean_y;
    int intra_sad_row = 0;
    if (t < 16) {
        for (int c = 0; c < 16; c++) {
            int d = (int)s_cur[t][c] - mean_y;
            intra_sad_row += (d < 0 ? -d : d);
        }
    }
    s_tmp[t] = intra_sad_row;
    __syncthreads();
    if (t == 0) {
        int isad = 0;
        for (int i = 0; i < 16; i++) isad += s_tmp[i];
        s_intra_sad = isad;
    }
    __syncthreads();
    int intra_sad = s_intra_sad;

    s_tmp[t] = z_y;
    __syncthreads();
    if (t == 0) {
        int total_zy = 0;
        for (int i = 0; i < 16; i++) total_zy += s_tmp[i];
        s_best_sad = total_zy;
        s_best_dx = 0;
        s_best_dy = 0;
    }
    __syncthreads();
    s_tmp[t] = z_uv;
    __syncthreads();
    if (t == 0) {
        int total_zuv = 0;
        for (int i = 0; i < 8; i++) total_zuv += s_tmp[i];
        int local_thr_y = thr_skip_y;
        int local_thr_uv = thr_skip_uv;
        int aq_rnd = 8;
        if (aq_strength > 0) {
            int aqs = aq_strength > 15 ? 15 : aq_strength;
            if (intra_sad < 1024 || mean_y < 64) {
                /* Flat/dark MB: tighten skip threshold & rounding deadzone to preserve gradients */
                local_thr_y = (thr_skip_y * (32 - aqs)) >> 5;
                local_thr_uv = (thr_skip_uv * (32 - aqs)) >> 5;
                aq_rnd = 8 + ((aqs + 1) >> 1);
            } else if (intra_sad > 3072) {
                /* Complex/textured MB: loosen skip & widen deadzone to save bits */
                local_thr_y = (thr_skip_y * (32 + aqs)) >> 5;
                local_thr_uv = (thr_skip_uv * (32 + aqs)) >> 5;
                aq_rnd = 8 - ((aqs + 2) >> 2);
            }
        }
        s_aq_rnd_num = aq_rnd;
        s_mode = (s_best_sad <= local_thr_y && total_zuv <= local_thr_uv) ? 1 : 2;
    }
    __syncthreads();

    if (s_mode == 1) {
        if (t == 0) {
            out_mode[mb_idx] = 1;
            out_mv[mb_idx * 2 + 0] = 0;
            out_mv[mb_idx * 2 + 1] = 0;
            if (out_stats) {
                atomicAdd(&out_stats[1], (uint32_t)intra_sad);
                atomicAdd(&out_stats[2], (uint32_t)s_best_sad);
            }
        }
        return;
    }

    /* Multi-step full-pel (1-pixel) Motion Estimation driven by preset me_radius (4..24):
     * Threads 0..8 evaluate the 9 candidates of each step in parallel! */
    const int d_offs[9][2] = {
        { 0, 0 }, { -1, 0 }, { 1, 0 }, { 0, -1 }, { 0, 1 },
        { -1, -1 }, { 1, -1 }, { -1, 1 }, { 1, 1 }
    };
    int r_lim = me_radius < 2 ? 2 : (me_radius > 32 ? 32 : me_radius);
    int init_step = (r_lim >= 20) ? 16 : ((r_lim >= 10) ? 8 : ((r_lim >= 6) ? 4 : 2));
    /* QP-scaled lambda_motion prevents noisy random MVs from breaking P_Skip at high QP */
    int qp_c = qp < 12 ? 12 : (qp > 51 ? 51 : qp);
    int mv_lambda = 1 << ((qp_c - 12) / 6); /* 1 at QP12, 4 at QP24, 16 at QP36, 32 at QP42 */
    for (int step = init_step; step >= 1; step >>= 1) {
        int cand_sad = 0x3fffffff;
        int cdx = s_best_dx, cdy = s_best_dy;
        if (t < 9) {
            cdx = s_best_dx + d_offs[t][0] * step;
            cdy = s_best_dy + d_offs[t][1] * step;
            if (cdx >= -r_lim && cdx <= r_lim && cdy >= -r_lim && cdy <= r_lim) {
                int mv_mag = (cdx < 0 ? -cdx : cdx) + (cdy < 0 ? -cdy : cdy);
                int mv_odd = ((cdx | cdy) & 1);
                int sad = (mv_mag > 0) ? (mv_lambda * (6 + (mv_mag >> 1) + mv_odd * 2)) : 0;
                for (int r = 0; r < 16; r++) {
                    int sy = gcl_clamp_i(by0 + cdy + r, h - 1);
                    const uint8_t *rrow = ref_y + sy * ref_y_pitch;
                    for (int c = 0; c < 16; c++) {
                        int d = (int)s_cur[r][c] - (int)rrow[gcl_clamp_i(bx0 + cdx + c, w - 1)];
                        sad += (d < 0 ? -d : d);
                    }
                }
                cand_sad = sad;
            }
        }
        s_tmp[t] = cand_sad;
        __syncthreads();
        if (t == 0) {
            int bi = -1, bs = s_best_sad;
            for (int i = 0; i < 9; i++) {
                if (s_tmp[i] < bs) { bs = s_tmp[i]; bi = i; }
            }
            if (bi >= 0) {
                s_best_sad = bs;
                s_best_dx += d_offs[bi][0] * step;
                s_best_dy += d_offs[bi][1] * step;
            }
        }
        __syncthreads();
    }

    if (t == 0) {
        if (out_stats) {
            atomicAdd(&out_stats[1], (uint32_t)intra_sad);
            atomicAdd(&out_stats[2], (uint32_t)s_best_sad);
        }
        /* Choose P_L0_16x16 (mode=2) if motion-compensated SAD beats Intra DC SAD (with bias for Inter) */
        if (s_best_sad <= intra_sad + 128) {
            s_mode = 2;
            out_mode[mb_idx] = 2;
            out_mv[mb_idx * 2 + 0] = (int16_t)(s_best_dx << 2); /* quarter-pel */
            out_mv[mb_idx * 2 + 1] = (int16_t)(s_best_dy << 2);
        } else {
            s_mode = 0;
            out_mode[mb_idx] = 0;
            out_mv[mb_idx * 2 + 0] = 0;
            out_mv[mb_idx * 2 + 1] = 0;
        }
    }
    __syncthreads();

    if (t >= 24) return;
    int dx = s_best_dx, dy = s_best_dy;
    int is_inter = (s_mode == 2);
    int aq_rnd = s_aq_rnd_num;

    if (t < 16) {
        int qp_mod = qp % 6;
        int qbits = 15 + (qp / 6);
        int f_rnd = (int)(((int64_t)(1 << qbits) * aq_rnd) / (is_inter ? 48 : 24));
        int bx = bx0 + (int)c_blk_x[t];
        int by = by0 + (int)c_blk_y[t];
        int x[16];
        for (int r = 0; r < 4; r++) {
            int sy = gcl_clamp_i(by + r, h - 1);
            int rsy = gcl_clamp_i(by + dy + r, h - 1);
            const uint8_t *crow = cur_y + sy * cur_y_pitch;
            const uint8_t *rrow = ref_y + rsy * ref_y_pitch;
            for (int c = 0; c < 4; c++) {
                int cv = (int)crow[gcl_clamp_i(bx + c, w - 1)];
                int pv = is_inter ? (int)rrow[gcl_clamp_i(bx + dx + c, w - 1)] : 0;
                x[r * 4 + c] = cv - pv;
            }
        }
        int16_t zz[16];
        int16_t dc_raw = 0;
        if (is_inter) {
            gcl_fdct4x4_quant_inter(x, zz, &dc_raw, qp_mod, qbits, f_rnd, 1);
        } else {
            gcl_fdct4x4_quant(x, zz, &dc_raw, qp_mod, qbits, f_rnd);
        }
        out_y_dc[mb_idx * 16 + t] = dc_raw;
        int16_t *dst = out_y_ac + (size_t)mb_idx * 256 + t * 16;
        for (int k = 0; k < 16; k++) dst[k] = zz[k];
    } else {
        int qpc = (int)c_qpc[qp < 0 ? 0 : (qp > 51 ? 51 : qp)];
        int qp_mod = qpc % 6;
        int qbits = 15 + (qpc / 6);
        int f_rnd = (int)(((int64_t)(1 << qbits) * aq_rnd) / (is_inter ? 48 : 24));
        int is_v = (t >= 20) ? 1 : 0;
        int cb = (t - 16) & 3;
        int bx = mb_x * 8 + ((cb & 1) * 4);
        int by = mb_y * 8 + ((cb >> 1) * 4);
        int cmvx = dx << 2, cmvy = dy << 2; /* H.264 8.4.2.2.2: 1/8-pel chroma MV = luma 1/4-pel MV */
        int x[16];
        for (int r = 0; r < 4; r++) {
            int sy = gcl_clamp_i(by + r, ch - 1);
            const uint8_t *crow = cur_uv + sy * cur_uv_pitch;
            for (int c = 0; c < 4; c++) {
                int cv = (int)crow[gcl_clamp_i(bx + c, cw - 1) * 2 + is_v];
                int pv = is_inter
                    ? gcl_h264_chroma_pred(ref_uv, ref_uv_pitch, cw, ch, bx + c, by + r, cmvx, cmvy, is_v)
                    : 0;
                x[r * 4 + c] = cv - pv;
            }
        }
        int16_t zz[16];
        int16_t dc_raw = 0;
        gcl_fdct4x4_quant_inter(x, zz, &dc_raw, qp_mod, qbits, f_rnd, 0);
        out_uv_dc[mb_idx * 8 + (t - 16)] = dc_raw;
        int16_t *dst = out_uv_ac + (size_t)mb_idx * 128 + (t - 16) * 16;
        for (int k = 0; k < 16; k++) dst[k] = zz[k];
    }
}

/* Decoder GPU kernel: keep the complete coded UV plane after the visible
 * Y rows, then store the remaining coded Y rows in the unused tail. */
__device__ __forceinline__ int gcl_dec_y_row(int y, int display_h, int coded_h) {
    return y < display_h ? y : y + (coded_h >> 1);
}

/* Decoder GPU kernel: supports all 3 MB modes in VRAM:
 *   in_mode[mb_idx] == 0: I_16x16 (Intra DC pred + 4x4 IDCT)
 *   in_mode[mb_idx] == 1: P_Skip (MV-shifted copy from ref_y/ref_uv)
 *   in_mode[mb_idx] == 2: P_L0_16x16 (MV-shifted ref_y/ref_uv + 4x4 residual IDCT) */
extern "C" __global__ void k_dec_mb_idct_recon(
    const int16_t *__restrict__ in_y_q,
    const int16_t *__restrict__ in_uv_q,
    const uint8_t *__restrict__ in_y_pred,
    const uint8_t *__restrict__ in_uv_pred,
    const uint8_t *__restrict__ in_mode,
    const int16_t *__restrict__ in_mv,
    const uint8_t *__restrict__ ref_y,
    int ref_y_pitch,
    const uint8_t *__restrict__ ref_uv,
    int ref_uv_pitch,
    uint8_t *__restrict__ out_y,
    int y_pitch,
    uint8_t *__restrict__ out_uv,
    int uv_pitch,
    int mb_w,
    int mb_h,
    int display_w,
    int display_h,
    int qp) {
    // H.264 prediction uses the coded picture, including the cropped border.
    // NV12's UV plane still starts immediately after display_h visible Y rows.
    const int w = mb_w * 16;
    const int h = mb_h * 16;
    (void)display_w;
    int mb_idx = (int)blockIdx.x;
    if (mb_idx >= mb_w * mb_h) return;
    int t = (int)threadIdx.x;
    if (t >= 24) return;

    int mb_x = mb_idx % mb_w;
    int mb_y = mb_idx / mb_w;
    int mode = in_mode ? (int)in_mode[mb_idx] : 0;
    int mvx = (in_mv && mode != 0) ? (int)in_mv[mb_idx * 2 + 0] : 0;
    int mvy = (in_mv && mode != 0) ? (int)in_mv[mb_idx * 2 + 1] : 0;
    int dx_y = mvx >> 2, dy_y = mvy >> 2;

    if (mode == 1 && ref_y && ref_uv) {
        if (t < 16) {
            int bx = mb_x * 16 + (int)c_blk_x[t];
            int by = mb_y * 16 + (int)c_blk_y[t];
            for (int r = 0; r < 4; r++) {
                int sy = by + r;
                if (sy < h) {
                    int rsy = gcl_clamp_i(sy + dy_y, h - 1);
                    const uint8_t *sr = ref_y + gcl_dec_y_row(rsy, display_h, h) * ref_y_pitch;
                    uint8_t *dr = out_y + gcl_dec_y_row(sy, display_h, h) * y_pitch;
                    for (int c = 0; c < 4 && (bx + c) < w; c++) {
                        dr[bx + c] = sr[gcl_clamp_i(bx + c + dx_y, w - 1)];
                    }
                }
            }
        } else {
            int is_v = (t >= 20) ? 1 : 0;
            int cb = (t - 16) & 3;
            int bx = mb_x * 8 + ((cb & 1) * 4);
            int by = mb_y * 8 + ((cb >> 1) * 4);
            int cw = w >> 1, ch = h >> 1;
            for (int r = 0; r < 4; r++) {
                int sy = by + r;
                if (sy < ch) {
                    uint8_t *dr = out_uv + sy * uv_pitch;
                    for (int c = 0; c < 4 && (bx + c) < cw; c++) {
                        dr[(bx + c) * 2 + is_v] = (uint8_t)gcl_h264_chroma_pred(
                            ref_uv, ref_uv_pitch, cw, ch, bx + c, sy, mvx, mvy, is_v);
                    }
                }
            }
        }
        return;
    }

    int use_qp = (t < 16) ? qp : (int)c_qpc[qp < 0 ? 0 : (qp > 51 ? 51 : qp)];
    int qp_mod = use_qp % 6;
    int qp_div = use_qp / 6;

    const int16_t *src_q = (t < 16)
        ? (in_y_q + (size_t)mb_idx * 256 + t * 16)
        : (in_uv_q + (size_t)mb_idx * 128 + (t - 16) * 16);

    int d[16];
    d[0] = (int)src_q[0]; /* Already scaled by CPU (Hadamard or Inter 4x4 DC) */
    for (int i = 1; i < 16; i++) d[i] = 0;
    for (int k = 1; k < 16; k++) {
        int rc = c_zz4[k];
        int r = rc >> 2, c = rc & 3;
        d[rc] = ((int)src_q[k] * c_V[qp_mod][gcl_pos_cls(r, c)]) << qp_div;
    }

    /* Horizontal IDCT */
    int tmp[16];
    for (int r = 0; r < 4; r++) {
        int i = r * 4;
        int e0 = d[i + 0] + d[i + 2];
        int e1 = d[i + 0] - d[i + 2];
        int e2 = (d[i + 1] >> 1) - d[i + 3];
        int e3 = d[i + 1] + (d[i + 3] >> 1);
        tmp[i + 0] = e0 + e3;
        tmp[i + 1] = e1 + e2;
        tmp[i + 2] = e1 - e2;
        tmp[i + 3] = e0 - e3;
    }

    if (t < 16) {
        int pred_dc = (int)in_y_pred[mb_idx];
        int bx = mb_x * 16 + (int)c_blk_x[t];
        int by = mb_y * 16 + (int)c_blk_y[t];
        for (int c = 0; c < 4; c++) {
            int e0 = tmp[0 + c] + tmp[8 + c];
            int e1 = tmp[0 + c] - tmp[8 + c];
            int e2 = (tmp[4 + c] >> 1) - tmp[12 + c];
            int e3 = tmp[4 + c] + (tmp[12 + c] >> 1);
            int delta[4] = {
                (e0 + e3 + 32) >> 6,
                (e1 + e2 + 32) >> 6,
                (e1 - e2 + 32) >> 6,
                (e0 - e3 + 32) >> 6
            };
            int sx = bx + c;
            if (sx < w) {
                int rsx = gcl_clamp_i(sx + dx_y, w - 1);
                for (int r = 0; r < 4; r++) {
                    int sy = by + r;
                    if (sy < h) {
                        int pval = (mode == 2 && ref_y)
                            ? (int)ref_y[gcl_dec_y_row(gcl_clamp_i(sy + dy_y, h - 1), display_h, h) * ref_y_pitch + rsx]
                            : pred_dc;
                        out_y[gcl_dec_y_row(sy, display_h, h) * y_pitch + sx] = (uint8_t)gcl_clip255(pval + delta[r]);
                    }
                }
            }
        }
    } else {
        int is_v = (t >= 20) ? 1 : 0;
        int cb = (t - 16) & 3;
        int pred_dc = (int)in_uv_pred[mb_idx * 4 + is_v * 2 + (cb >> 1)];
        int bx = mb_x * 8 + ((cb & 1) * 4);
        int by = mb_y * 8 + ((cb >> 1) * 4);
        int cw = w >> 1, ch = h >> 1;
        for (int c = 0; c < 4; c++) {
            int e0 = tmp[0 + c] + tmp[8 + c];
            int e1 = tmp[0 + c] - tmp[8 + c];
            int e2 = (tmp[4 + c] >> 1) - tmp[12 + c];
            int e3 = tmp[4 + c] + (tmp[12 + c] >> 1);
            int delta[4] = {
                (e0 + e3 + 32) >> 6,
                (e1 + e2 + 32) >> 6,
                (e1 - e2 + 32) >> 6,
                (e0 - e3 + 32) >> 6
            };
            int sx = bx + c;
            if (sx < cw) {
                for (int r = 0; r < 4; r++) {
                    int sy = by + r;
                    if (sy < ch) {
                        int pval = (mode == 2 && ref_uv)
                            ? gcl_h264_chroma_pred(ref_uv, ref_uv_pitch, cw, ch, sx, sy, mvx, mvy, is_v)
                            : pred_dc;
                        out_uv[sy * uv_pitch + sx * 2 + is_v] = (uint8_t)gcl_clip255(pval + delta[r]);
                    }
                }
            }
        }
    }
}

/* =========================================================================
 * ITU-T H.264 Section 8.7 In-Loop Deblocking Filter (disable_deblocking_filter_idc = 2)
 *
 * One warp (32 threads) per MB row (gridDim.x = mb_h).
 * Since our encoder uses 1 slice per MB row and disable_deblocking_filter_idc = 2
 * disables filtering across slice boundaries, every MB row is 100% independent
 * (horizontal edge y=0 / cy=0 is skipped). Within each MB row, MBs are processed
 * left-to-right in strict H.264 8.7 raster order:
 *   1. Vertical edges x = 0 (if mb_x > 0), 4, 8, 12 (Luma) & cx = 0, 4 (Cb, Cr)
 *   2. Horizontal edges y = 4, 8, 12 (Luma) & cy = 4 (Cb, Cr)
 * Bit-exact with ITU-T H.264 8.7 / FFmpeg h264 decoder (zero reference drift).
 * ========================================================================= */
__device__ __constant__ uint8_t c_dblk_alpha[52] = {
      0,  0,  0,  0,  0,  0,  0,  0,  0,  0,
      0,  0,  0,  0,  0,  0,  4,  4,  5,  6,
      7,  8,  9, 10, 12, 13, 15, 17, 20, 22,
     25, 28, 32, 36, 40, 45, 50, 56, 63, 71,
     80, 90,101,113,127,144,162,182,203,226,
    255,255
};

__device__ __constant__ uint8_t c_dblk_beta[52] = {
     0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
     0, 0, 0, 0, 0, 0, 2, 2, 2, 3,
     3, 3, 3, 4, 4, 4, 6, 6, 7, 7,
     8, 8, 9, 9,10,10,11,11,12,12,
    13,13,14,14,15,15,16,16,17,17,
    18,18
};

__device__ __constant__ uint8_t c_dblk_tc0[52][3] = {
    { 0, 0, 0},{ 0, 0, 0},{ 0, 0, 0},{ 0, 0, 0},{ 0, 0, 0},{ 0, 0, 0},{ 0, 0, 0},{ 0, 0, 0},
    { 0, 0, 0},{ 0, 0, 0},{ 0, 0, 0},{ 0, 0, 0},{ 0, 0, 0},{ 0, 0, 0},{ 0, 0, 0},{ 0, 0, 0},
    { 0, 0, 0},{ 0, 0, 1},{ 0, 0, 1},{ 0, 0, 1},{ 0, 0, 1},{ 0, 1, 1},{ 0, 1, 1},{ 1, 1, 1},
    { 1, 1, 1},{ 1, 1, 1},{ 1, 1, 1},{ 1, 1, 2},{ 1, 1, 2},{ 1, 1, 2},{ 1, 1, 2},{ 1, 2, 3},
    { 1, 2, 3},{ 2, 2, 3},{ 2, 2, 4},{ 2, 3, 4},{ 2, 3, 4},{ 3, 3, 5},{ 3, 4, 6},{ 3, 4, 6},
    { 4, 5, 7},{ 4, 5, 8},{ 4, 6, 9},{ 5, 7,10},{ 6, 8,11},{ 6, 8,13},{ 7,10,14},{ 8,11,16},
    { 9,12,18},{10,13,20},{11,15,23},{13,17,25}
};

__device__ __forceinline__ int gcl_iabs(int v) { return v < 0 ? -v : v; }

__device__ __forceinline__ int gcl_clip_sym(int v, int lim) {
    return v < -lim ? -lim : (v > lim ? lim : v);
}

__device__ __forceinline__ void gcl_filter_luma_edge(
    int p3, int p2, int p1, int p0,
    int q0, int q1, int q2, int q3,
    int bs, int alpha, int beta, int qp,
    uint8_t &out_p2, uint8_t &out_p1, uint8_t &out_p0,
    uint8_t &out_q0, uint8_t &out_q1, uint8_t &out_q2) {
    if (bs <= 0) return;
    if (gcl_iabs(p0 - q0) >= alpha || gcl_iabs(p1 - p0) >= beta || gcl_iabs(q1 - q0) >= beta)
        return;

    int ap = gcl_iabs(p2 - p0);
    int aq = gcl_iabs(q2 - q0);

    if (bs < 4) {
        int tc0 = (int)c_dblk_tc0[qp][bs - 1];
        int tc = tc0 + (ap < beta ? 1 : 0) + (aq < beta ? 1 : 0);
        int delta = gcl_clip_sym((((q0 - p0) << 2) + (p1 - q1) + 4) >> 3, tc);
        out_p0 = (uint8_t)gcl_clip255(p0 + delta);
        out_q0 = (uint8_t)gcl_clip255(q0 - delta);
        if (ap < beta) {
            int dp1 = gcl_clip_sym((p2 + ((p0 + q0 + 1) >> 1) - (p1 << 1)) >> 1, tc0);
            out_p1 = (uint8_t)(p1 + dp1);
        }
        if (aq < beta) {
            int dq1 = gcl_clip_sym((q2 + ((p0 + q0 + 1) >> 1) - (q1 << 1)) >> 1, tc0);
            out_q1 = (uint8_t)(q1 + dq1);
        }
    } else {
        int small_gap = (gcl_iabs(p0 - q0) < ((alpha >> 2) + 2));
        if (ap < beta && small_gap) {
            out_p0 = (uint8_t)((p2 + 2 * p1 + 2 * p0 + 2 * q0 + q1 + 4) >> 3);
            out_p1 = (uint8_t)((p2 + p1 + p0 + q0 + 2) >> 2);
            out_p2 = (uint8_t)((2 * p3 + 3 * p2 + p1 + p0 + q0 + 4) >> 3);
        } else {
            out_p0 = (uint8_t)((2 * p1 + p0 + q1 + 2) >> 2);
        }
        if (aq < beta && small_gap) {
            out_q0 = (uint8_t)((p1 + 2 * p0 + 2 * q0 + 2 * q1 + q2 + 4) >> 3);
            out_q1 = (uint8_t)((p0 + q0 + q1 + q2 + 2) >> 2);
            out_q2 = (uint8_t)((2 * q3 + 3 * q2 + q1 + q0 + p0 + 4) >> 3);
        } else {
            out_q0 = (uint8_t)((2 * q1 + q0 + p1 + 2) >> 2);
        }
    }
}

__device__ __forceinline__ void gcl_filter_chroma_edge(
    int p1, int p0, int q0, int q1,
    int bs, int alpha, int beta, int qpc,
    uint8_t &out_p0, uint8_t &out_q0) {
    if (bs <= 0) return;
    if (gcl_iabs(p0 - q0) >= alpha || gcl_iabs(p1 - p0) >= beta || gcl_iabs(q1 - q0) >= beta)
        return;

    if (bs < 4) {
        int tc = (int)c_dblk_tc0[qpc][bs - 1] + 1;
        int delta = gcl_clip_sym((((q0 - p0) << 2) + (p1 - q1) + 4) >> 3, tc);
        out_p0 = (uint8_t)gcl_clip255(p0 + delta);
        out_q0 = (uint8_t)gcl_clip255(q0 - delta);
    } else {
        out_p0 = (uint8_t)((2 * p1 + p0 + q1 + 2) >> 2);
        out_q0 = (uint8_t)((2 * q1 + q0 + p1 + 2) >> 2);
    }
}

__device__ __forceinline__ int gcl_bs_v_edge(
    int e, int by4,
    int prev_mode, int prev_mvx, int prev_mvy, uint32_t nz_prev,
    int cur_mode,  int cur_mvx,  int cur_mvy,  uint32_t nz_cur) {
    if (e == 0) {
        if (prev_mode == 0 || cur_mode == 0) return 4;
        if (((nz_prev >> (by4 * 4 + 3)) & 1u) || ((nz_cur >> (by4 * 4 + 0)) & 1u)) return 2;
        if (gcl_iabs(prev_mvx - cur_mvx) >= 4 || gcl_iabs(prev_mvy - cur_mvy) >= 4) return 1;
        return 0;
    } else {
        if (cur_mode == 0) return 3;
        if (((nz_cur >> (by4 * 4 + (e - 1))) & 1u) || ((nz_cur >> (by4 * 4 + e)) & 1u)) return 2;
        return 0;
    }
}

__device__ __forceinline__ int gcl_bs_h_edge(
    int e, int bx4, int cur_mode, uint32_t nz_cur) {
    if (cur_mode == 0) return 3;
    if (((nz_cur >> ((e - 1) * 4 + bx4)) & 1u) || ((nz_cur >> (e * 4 + bx4)) & 1u)) return 2;
    return 0;
}

extern "C" __global__ void k_h264_deblock_row(
    uint8_t *__restrict__ io_y,
    int y_pitch,
    uint8_t *__restrict__ io_uv,
    int uv_pitch,
    const int16_t *__restrict__ in_y_q,
    const uint8_t *__restrict__ in_mode,
    const int16_t *__restrict__ in_mv,
    int mb_w,
    int mb_h,
    int display_h,
    int qp) {
    int mb_y = (int)blockIdx.x;
    if (mb_y >= mb_h) return;
    int qp_c = qp < 0 ? 0 : (qp > 51 ? 51 : qp);
    if (qp_c < 16) return; /* alpha == 0 for both luma and chroma when qp < 16 */

    int qpc = (int)c_qpc[qp_c];
    int alpha_l = (int)c_dblk_alpha[qp_c];
    int beta_l  = (int)c_dblk_beta[qp_c];
    int alpha_c = (int)c_dblk_alpha[qpc];
    int beta_c  = (int)c_dblk_beta[qpc];

    int t = (int)threadIdx.x;
    int coded_h = mb_h * 16;

    __shared__ uint8_t s_y[16][20];
    __shared__ uint8_t s_u[8][12];
    __shared__ uint8_t s_v[8][12];

    uint8_t *y_row_ptr = NULL;
    uint8_t *uv_row_ptr = NULL;
    if (t < 16) {
        y_row_ptr = io_y + (size_t)gcl_dec_y_row(mb_y * 16 + t, display_h, coded_h) * y_pitch;
    } else if (t < 24) {
        uv_row_ptr = io_uv + (size_t)(mb_y * 8 + (t - 16)) * uv_pitch;
    } else {
        uv_row_ptr = io_uv + (size_t)(mb_y * 8 + (t - 24)) * uv_pitch;
    }

    int prev_mode = 0, prev_mvx = 0, prev_mvy = 0;
    uint32_t nz_prev = 0u;

    for (int mb_x = 0; mb_x < mb_w; mb_x++) {
        int mb_idx = mb_y * mb_w + mb_x;
        int cur_mode = in_mode ? (int)in_mode[mb_idx] : 0;
        int cur_mvx = (in_mv && cur_mode == 2) ? (int)in_mv[mb_idx * 2 + 0] : 0;
        int cur_mvy = (in_mv && cur_mode == 2) ? (int)in_mv[mb_idx * 2 + 1] : 0;

        /* Compute 16-bit non-zero luma 4x4 block mask in raster order (by4*4 + bx4) */
        int blk_nz = 0;
        if (cur_mode == 2 && t < 16) {
            int bx4 = t & 3;
            int by4 = t >> 2;
            int blk = ((by4 & 2) << 2) | ((bx4 & 2) << 1) | ((by4 & 1) << 1) | (bx4 & 1);
            const int16_t *bq = in_y_q + (size_t)mb_idx * 256 + blk * 16;
            for (int k = 0; k < 16; k++) {
                if (bq[k] != 0) { blk_nz = 1; break; }
            }
        }
        uint32_t nz_cur = __ballot_sync(0xFFFFFFFFu, blk_nz) & 0xFFFFu;

        /* Load current MB pixels into shared memory cols 4..19 (Y) and 4..11 (U, V) */
        if (t < 16) {
            const uint8_t *src = y_row_ptr + mb_x * 16;
            for (int c = 0; c < 16; c++) s_y[t][4 + c] = src[c];
        } else if (t < 24) {
            int r = t - 16;
            const uint8_t *src = uv_row_ptr + mb_x * 16;
            for (int c = 0; c < 8; c++) s_u[r][4 + c] = src[c * 2 + 0];
        } else {
            int r = t - 24;
            const uint8_t *src = uv_row_ptr + mb_x * 16;
            for (int c = 0; c < 8; c++) s_v[r][4 + c] = src[c * 2 + 1];
        }
        __syncwarp();

        /* 1. Vertical edges (left-to-right): Y x=0,4,8,12; U/V cx=0,4 */
        if (t < 16) {
            int by4 = t >> 2;
            for (int e = (mb_x > 0 ? 0 : 1); e < 4; e++) {
                int bs = gcl_bs_v_edge(e, by4, prev_mode, prev_mvx, prev_mvy, nz_prev,
                                       cur_mode, cur_mvx, cur_mvy, nz_cur);
                if (bs > 0) {
                    int col = 4 + e * 4;
                    gcl_filter_luma_edge(
                        (int)s_y[t][col - 4], (int)s_y[t][col - 3],
                        (int)s_y[t][col - 2], (int)s_y[t][col - 1],
                        (int)s_y[t][col + 0], (int)s_y[t][col + 1],
                        (int)s_y[t][col + 2], (int)s_y[t][col + 3],
                        bs, alpha_l, beta_l, qp_c,
                        s_y[t][col - 3], s_y[t][col - 2], s_y[t][col - 1],
                        s_y[t][col + 0], s_y[t][col + 1], s_y[t][col + 2]);
                }
            }
        } else if (t < 24) {
            int r = t - 16;
            int by4 = r >> 1;
            if (mb_x > 0) {
                int bs0 = gcl_bs_v_edge(0, by4, prev_mode, prev_mvx, prev_mvy, nz_prev,
                                        cur_mode, cur_mvx, cur_mvy, nz_cur);
                gcl_filter_chroma_edge(
                    (int)s_u[r][2], (int)s_u[r][3], (int)s_u[r][4], (int)s_u[r][5],
                    bs0, alpha_c, beta_c, qpc, s_u[r][3], s_u[r][4]);
            }
            int bs2 = gcl_bs_v_edge(2, by4, prev_mode, prev_mvx, prev_mvy, nz_prev,
                                    cur_mode, cur_mvx, cur_mvy, nz_cur);
            gcl_filter_chroma_edge(
                (int)s_u[r][6], (int)s_u[r][7], (int)s_u[r][8], (int)s_u[r][9],
                bs2, alpha_c, beta_c, qpc, s_u[r][7], s_u[r][8]);
        } else {
            int r = t - 24;
            int by4 = r >> 1;
            if (mb_x > 0) {
                int bs0 = gcl_bs_v_edge(0, by4, prev_mode, prev_mvx, prev_mvy, nz_prev,
                                        cur_mode, cur_mvx, cur_mvy, nz_cur);
                gcl_filter_chroma_edge(
                    (int)s_v[r][2], (int)s_v[r][3], (int)s_v[r][4], (int)s_v[r][5],
                    bs0, alpha_c, beta_c, qpc, s_v[r][3], s_v[r][4]);
            }
            int bs2 = gcl_bs_v_edge(2, by4, prev_mode, prev_mvx, prev_mvy, nz_prev,
                                    cur_mode, cur_mvx, cur_mvy, nz_cur);
            gcl_filter_chroma_edge(
                (int)s_v[r][6], (int)s_v[r][7], (int)s_v[r][8], (int)s_v[r][9],
                bs2, alpha_c, beta_c, qpc, s_v[r][7], s_v[r][8]);
        }
        __syncwarp();

        /* Flush finalized left MB right-border (cols 0..3 of shared mem) */
        if (mb_x > 0) {
            if (t < 16) {
                uint8_t *dst = y_row_ptr + (mb_x - 1) * 16 + 12;
                for (int c = 0; c < 4; c++) dst[c] = s_y[t][c];
            } else if (t < 24) {
                int r = t - 16;
                uint8_t *dst = uv_row_ptr + (mb_x - 1) * 16 + 8;
                for (int c = 0; c < 4; c++) dst[c * 2 + 0] = s_u[r][c];
            } else {
                int r = t - 24;
                uint8_t *dst = uv_row_ptr + (mb_x - 1) * 16 + 8;
                for (int c = 0; c < 4; c++) dst[c * 2 + 1] = s_v[r][c];
            }
        }

        /* 2. Horizontal edges (top-to-bottom): Y y=4,8,12; U/V cy=4 (y=0 skipped for idc=2) */
        if (t < 16) {
            int bx4 = t >> 2;
            int sc = 4 + t;
            for (int e = 1; e < 4; e++) {
                int bs = gcl_bs_h_edge(e, bx4, cur_mode, nz_cur);
                if (bs > 0) {
                    int row = e * 4;
                    gcl_filter_luma_edge(
                        (int)s_y[row - 4][sc], (int)s_y[row - 3][sc],
                        (int)s_y[row - 2][sc], (int)s_y[row - 1][sc],
                        (int)s_y[row + 0][sc], (int)s_y[row + 1][sc],
                        (int)s_y[row + 2][sc], (int)s_y[row + 3][sc],
                        bs, alpha_l, beta_l, qp_c,
                        s_y[row - 3][sc], s_y[row - 2][sc], s_y[row - 1][sc],
                        s_y[row + 0][sc], s_y[row + 1][sc], s_y[row + 2][sc]);
                }
            }
        } else if (t < 24) {
            int c = t - 16;
            int bx4 = c >> 1;
            int sc = 4 + c;
            int bs2 = gcl_bs_h_edge(2, bx4, cur_mode, nz_cur);
            gcl_filter_chroma_edge(
                (int)s_u[2][sc], (int)s_u[3][sc], (int)s_u[4][sc], (int)s_u[5][sc],
                bs2, alpha_c, beta_c, qpc, s_u[3][sc], s_u[4][sc]);
        } else {
            int c = t - 24;
            int bx4 = c >> 1;
            int sc = 4 + c;
            int bs2 = gcl_bs_h_edge(2, bx4, cur_mode, nz_cur);
            gcl_filter_chroma_edge(
                (int)s_v[2][sc], (int)s_v[3][sc], (int)s_v[4][sc], (int)s_v[5][sc],
                bs2, alpha_c, beta_c, qpc, s_v[3][sc], s_v[4][sc]);
        }
        __syncwarp();

        /* Store finalized left 12 cols (Y) / 4 cols (UV), and shift right 4 cols into 0..3 */
        if (mb_x + 1 < mb_w) {
            if (t < 16) {
                uint8_t *dst = y_row_ptr + mb_x * 16;
                for (int c = 0; c < 12; c++) dst[c] = s_y[t][4 + c];
                for (int c = 0; c < 4; c++) s_y[t][c] = s_y[t][16 + c];
            } else if (t < 24) {
                int r = t - 16;
                uint8_t *dst = uv_row_ptr + mb_x * 16;
                for (int c = 0; c < 4; c++) dst[c * 2 + 0] = s_u[r][4 + c];
                for (int c = 0; c < 4; c++) s_u[r][c] = s_u[r][8 + c];
            } else {
                int r = t - 24;
                uint8_t *dst = uv_row_ptr + mb_x * 16;
                for (int c = 0; c < 4; c++) dst[c * 2 + 1] = s_v[r][4 + c];
                for (int c = 0; c < 4; c++) s_v[r][c] = s_v[r][8 + c];
            }
        } else {
            if (t < 16) {
                uint8_t *dst = y_row_ptr + mb_x * 16;
                for (int c = 0; c < 16; c++) dst[c] = s_y[t][4 + c];
            } else if (t < 24) {
                int r = t - 16;
                uint8_t *dst = uv_row_ptr + mb_x * 16;
                for (int c = 0; c < 8; c++) dst[c * 2 + 0] = s_u[r][4 + c];
            } else {
                int r = t - 24;
                uint8_t *dst = uv_row_ptr + mb_x * 16;
                for (int c = 0; c < 8; c++) dst[c * 2 + 1] = s_v[r][4 + c];
            }
        }

        prev_mode = cur_mode;
        prev_mvx  = cur_mvx;
        prev_mvy  = cur_mvy;
        nz_prev   = nz_cur;
        __syncwarp();
    }
}

/* Multi-row variant of k_dec_mb_idct_recon using 8-byte per-MB chroma DC prediction
 * ([u00, u10, u01, u11, v00, v10, v01, v11]) for bit-exact H.264 8.3.4.1 top+left Intra DC. */
extern "C" __global__ void k_dec_mb_idct_recon_mr(
    const int16_t *__restrict__ in_y_q,
    const int16_t *__restrict__ in_uv_q,
    const uint8_t *__restrict__ in_y_pred,
    const uint8_t *__restrict__ in_uv_pred8,
    const uint8_t *__restrict__ in_mode,
    const int16_t *__restrict__ in_mv,
    const uint8_t *__restrict__ ref_y,
    int ref_y_pitch,
    const uint8_t *__restrict__ ref_uv,
    int ref_uv_pitch,
    uint8_t *__restrict__ out_y,
    int y_pitch,
    uint8_t *__restrict__ out_uv,
    int uv_pitch,
    int mb_w,
    int mb_h,
    int display_w,
    int display_h,
    int qp) {
    const int w = mb_w * 16;
    const int h = mb_h * 16;
    (void)display_w;
    int mb_idx = (int)blockIdx.x;
    if (mb_idx >= mb_w * mb_h) return;
    int t = (int)threadIdx.x;
    if (t >= 24) return;

    int mb_x = mb_idx % mb_w;
    int mb_y = mb_idx / mb_w;
    int mode = in_mode ? (int)in_mode[mb_idx] : 0;
    int mvx = (in_mv && mode != 0) ? (int)in_mv[mb_idx * 2 + 0] : 0;
    int mvy = (in_mv && mode != 0) ? (int)in_mv[mb_idx * 2 + 1] : 0;
    int dx_y = mvx >> 2, dy_y = mvy >> 2;

    if (mode == 1 && ref_y && ref_uv) {
        if (t < 16) {
            int bx = mb_x * 16 + (int)c_blk_x[t];
            int by = mb_y * 16 + (int)c_blk_y[t];
            for (int r = 0; r < 4; r++) {
                int sy = by + r;
                if (sy < h) {
                    int rsy = gcl_clamp_i(sy + dy_y, h - 1);
                    const uint8_t *sr = ref_y + gcl_dec_y_row(rsy, display_h, h) * ref_y_pitch;
                    uint8_t *dr = out_y + gcl_dec_y_row(sy, display_h, h) * y_pitch;
                    for (int c = 0; c < 4 && (bx + c) < w; c++) {
                        dr[bx + c] = sr[gcl_clamp_i(bx + c + dx_y, w - 1)];
                    }
                }
            }
        } else {
            int is_v = (t >= 20) ? 1 : 0;
            int cb = (t - 16) & 3;
            int bx = mb_x * 8 + ((cb & 1) * 4);
            int by = mb_y * 8 + ((cb >> 1) * 4);
            int cw = w >> 1, ch = h >> 1;
            for (int r = 0; r < 4; r++) {
                int sy = by + r;
                if (sy < ch) {
                    uint8_t *dr = out_uv + sy * uv_pitch;
                    for (int c = 0; c < 4 && (bx + c) < cw; c++) {
                        dr[(bx + c) * 2 + is_v] = (uint8_t)gcl_h264_chroma_pred(
                            ref_uv, ref_uv_pitch, cw, ch, bx + c, sy, mvx, mvy, is_v);
                    }
                }
            }
        }
        return;
    }

    int use_qp = (t < 16) ? qp : (int)c_qpc[qp < 0 ? 0 : (qp > 51 ? 51 : qp)];
    int qp_mod = use_qp % 6;
    int qp_div = use_qp / 6;

    const int16_t *src_q = (t < 16)
        ? (in_y_q + (size_t)mb_idx * 256 + t * 16)
        : (in_uv_q + (size_t)mb_idx * 128 + (t - 16) * 16);

    int d[16];
    d[0] = (int)src_q[0];
    for (int i = 1; i < 16; i++) d[i] = 0;
    for (int k = 1; k < 16; k++) {
        int rc = c_zz4[k];
        int r = rc >> 2, c = rc & 3;
        d[rc] = ((int)src_q[k] * c_V[qp_mod][gcl_pos_cls(r, c)]) << qp_div;
    }

    int tmp[16];
    for (int r = 0; r < 4; r++) {
        int i = r * 4;
        int e0 = d[i + 0] + d[i + 2];
        int e1 = d[i + 0] - d[i + 2];
        int e2 = (d[i + 1] >> 1) - d[i + 3];
        int e3 = d[i + 1] + (d[i + 3] >> 1);
        tmp[i + 0] = e0 + e3;
        tmp[i + 1] = e1 + e2;
        tmp[i + 2] = e1 - e2;
        tmp[i + 3] = e0 - e3;
    }

    if (t < 16) {
        int pred_dc = (int)in_y_pred[mb_idx];
        int bx = mb_x * 16 + (int)c_blk_x[t];
        int by = mb_y * 16 + (int)c_blk_y[t];
        for (int c = 0; c < 4; c++) {
            int e0 = tmp[0 + c] + tmp[8 + c];
            int e1 = tmp[0 + c] - tmp[8 + c];
            int e2 = (tmp[4 + c] >> 1) - tmp[12 + c];
            int e3 = tmp[4 + c] + (tmp[12 + c] >> 1);
            int delta[4] = {
                (e0 + e3 + 32) >> 6,
                (e1 + e2 + 32) >> 6,
                (e1 - e2 + 32) >> 6,
                (e0 - e3 + 32) >> 6
            };
            int sx = bx + c;
            if (sx < w) {
                int rsx = gcl_clamp_i(sx + dx_y, w - 1);
                for (int r = 0; r < 4; r++) {
                    int sy = by + r;
                    if (sy < h) {
                        int pval = (mode == 2 && ref_y)
                            ? (int)ref_y[gcl_dec_y_row(gcl_clamp_i(sy + dy_y, h - 1), display_h, h) * ref_y_pitch + rsx]
                            : pred_dc;
                        out_y[gcl_dec_y_row(sy, display_h, h) * y_pitch + sx] = (uint8_t)gcl_clip255(pval + delta[r]);
                    }
                }
            }
        }
    } else {
        int is_v = (t >= 20) ? 1 : 0;
        int cb = (t - 16) & 3;
        int pred_dc = (int)in_uv_pred8[mb_idx * 8 + is_v * 4 + cb];
        int bx = mb_x * 8 + ((cb & 1) * 4);
        int by = mb_y * 8 + ((cb >> 1) * 4);
        int cw = w >> 1, ch = h >> 1;
        for (int c = 0; c < 4; c++) {
            int e0 = tmp[0 + c] + tmp[8 + c];
            int e1 = tmp[0 + c] - tmp[8 + c];
            int e2 = (tmp[4 + c] >> 1) - tmp[12 + c];
            int e3 = tmp[4 + c] + (tmp[12 + c] >> 1);
            int delta[4] = {
                (e0 + e3 + 32) >> 6,
                (e1 + e2 + 32) >> 6,
                (e1 - e2 + 32) >> 6,
                (e0 - e3 + 32) >> 6
            };
            int sx = bx + c;
            if (sx < cw) {
                for (int r = 0; r < 4; r++) {
                    int sy = by + r;
                    if (sy < ch) {
                        int pval = (mode == 2 && ref_uv)
                            ? gcl_h264_chroma_pred(ref_uv, ref_uv_pitch, cw, ch, sx, sy, mvx, mvy, is_v)
                            : pred_dc;
                        out_uv[sy * uv_pitch + sx * 2 + is_v] = (uint8_t)gcl_clip255(pval + delta[r]);
                    }
                }
            }
        }
    }
}

__device__ __forceinline__ int gcl_bs_h_edge0(
    int bx4,
    int top_mode, int top_mvx, int top_mvy, uint32_t nz_top_bot4,
    int cur_mode, int cur_mvx, int cur_mvy, uint32_t nz_cur) {
    if (top_mode == 0 || cur_mode == 0) return 4;
    if (((nz_top_bot4 >> bx4) & 1u) || ((nz_cur >> bx4) & 1u)) return 2;
    if (gcl_iabs(top_mvx - cur_mvx) >= 4 || gcl_iabs(top_mvy - cur_mvy) >= 4) return 1;
    return 0;
}

/* Multi-row slice H.264 8.7 in-loop deblocking (disable_deblocking_filter_idc = 2).
 * One warp (32 threads) per slice (gridDim.x = num_slices).
 * Filters vertical edges x=0,4,8,12 and horizontal edges y=0 (for mb_y > y0), 4, 8, 12. */
extern "C" __global__ void k_h264_deblock_slice(
    uint8_t *__restrict__ io_y,
    int y_pitch,
    uint8_t *__restrict__ io_uv,
    int uv_pitch,
    const int16_t *__restrict__ in_y_q,
    const uint8_t *__restrict__ in_mode,
    const int16_t *__restrict__ in_mv,
    int mb_w,
    int mb_h,
    int display_h,
    int qp,
    int num_slices) {
    int s = (int)blockIdx.x;
    if (s >= num_slices || num_slices <= 0) return;
    int qp_c = qp < 0 ? 0 : (qp > 51 ? 51 : qp);
    if (qp_c < 16) return;

    int y0 = (s * mb_h) / num_slices;
    int y1 = ((s + 1) * mb_h) / num_slices;
    if (y0 >= y1) return;

    int qpc = (int)c_qpc[qp_c];
    int alpha_l = (int)c_dblk_alpha[qp_c];
    int beta_l  = (int)c_dblk_beta[qp_c];
    int alpha_c = (int)c_dblk_alpha[qpc];
    int beta_c  = (int)c_dblk_beta[qpc];

    int t = (int)threadIdx.x;
    int coded_h = mb_h * 16;

    __shared__ uint8_t s_y[16][20];
    __shared__ uint8_t s_u[8][12];
    __shared__ uint8_t s_v[8][12];
    __shared__ uint8_t s_top_nz4[512];

    for (int mb_y = y0; mb_y < y1; mb_y++) {
        uint8_t *y_row_ptr = NULL;
        uint8_t *uv_row_ptr = NULL;
        if (t < 16) {
            y_row_ptr = io_y + (size_t)gcl_dec_y_row(mb_y * 16 + t, display_h, coded_h) * y_pitch;
        } else if (t < 24) {
            uv_row_ptr = io_uv + (size_t)(mb_y * 8 + (t - 16)) * uv_pitch;
        } else {
            uv_row_ptr = io_uv + (size_t)(mb_y * 8 + (t - 24)) * uv_pitch;
        }

        uint8_t *top_y12 = NULL, *top_y13 = NULL, *top_y14 = NULL, *top_y15 = NULL;
        uint8_t *top_uv6 = NULL, *top_uv7 = NULL;
        if (mb_y > y0) {
            top_y12 = io_y + (size_t)gcl_dec_y_row((mb_y - 1) * 16 + 12, display_h, coded_h) * y_pitch;
            top_y13 = io_y + (size_t)gcl_dec_y_row((mb_y - 1) * 16 + 13, display_h, coded_h) * y_pitch;
            top_y14 = io_y + (size_t)gcl_dec_y_row((mb_y - 1) * 16 + 14, display_h, coded_h) * y_pitch;
            top_y15 = io_y + (size_t)gcl_dec_y_row((mb_y - 1) * 16 + 15, display_h, coded_h) * y_pitch;
            top_uv6 = io_uv + (size_t)((mb_y - 1) * 8 + 6) * uv_pitch;
            top_uv7 = io_uv + (size_t)((mb_y - 1) * 8 + 7) * uv_pitch;
        }

        int prev_mode = 0, prev_mvx = 0, prev_mvy = 0;
        uint32_t nz_prev = 0u;
        int prev_dirty = 0;

        for (int mb_x = 0; mb_x < mb_w; mb_x++) {
            int mb_idx = mb_y * mb_w + mb_x;
            int cur_mode = in_mode ? (int)in_mode[mb_idx] : 0;
            int cur_mvx = (in_mv && cur_mode != 0) ? (int)in_mv[mb_idx * 2 + 0] : 0;
            int cur_mvy = (in_mv && cur_mode != 0) ? (int)in_mv[mb_idx * 2 + 1] : 0;

            int blk_nz = 0;
            if (cur_mode == 2 && t < 16) {
                int bx4 = t & 3;
                int by4 = t >> 2;
                int blk = ((by4 & 2) << 2) | ((bx4 & 2) << 1) | ((by4 & 1) << 1) | (bx4 & 1);
                const int16_t *bq = in_y_q + (size_t)mb_idx * 256 + blk * 16;
                for (int k = 0; k < 16; k++) {
                    if (bq[k] != 0) { blk_nz = 1; break; }
                }
            }
            uint32_t nz_cur = __ballot_sync(0xFFFFFFFFu, blk_nz) & 0xFFFFu;

            int top_mode = 0, top_mvx = 0, top_mvy = 0;
            uint32_t nz_top_bot4 = 0u;
            if (mb_y > y0) {
                int top_idx = (mb_y - 1) * mb_w + mb_x;
                top_mode = in_mode ? (int)in_mode[top_idx] : 0;
                top_mvx = (in_mv && top_mode != 0) ? (int)in_mv[top_idx * 2 + 0] : 0;
                top_mvy = (in_mv && top_mode != 0) ? (int)in_mv[top_idx * 2 + 1] : 0;
                if (mb_x < 512) {
                    nz_top_bot4 = (uint32_t)s_top_nz4[mb_x];
                } else {
                    int t_nz = 0;
                    if (top_mode == 2 && t < 4) {
                        const int b_tbl[4] = { 10, 11, 14, 15 };
                        const int16_t *bq = in_y_q + (size_t)top_idx * 256 + b_tbl[t] * 16;
                        for (int k = 0; k < 16; k++) {
                            if (bq[k] != 0) { t_nz = 1; break; }
                        }
                    }
                    nz_top_bot4 = __ballot_sync(0xFFFFFFFFu, t_nz) & 0xFu;
                }
            }
            if (t == 0 && mb_x < 512) {
                s_top_nz4[mb_x] = (uint8_t)((nz_cur >> 12) & 0xFu);
            }

            /* Fast-skip MBs where every vertical, horizontal, and internal edge has bS == 0 */
            int need_v0 = (mb_x > 0) && (prev_mode == 0 || cur_mode == 0 ||
                (nz_prev & 0x8888u) != 0u || (nz_cur & 0x1111u) != 0u ||
                gcl_iabs(prev_mvx - cur_mvx) >= 4 || gcl_iabs(prev_mvy - cur_mvy) >= 4);
            int need_h0 = (mb_y > y0) && (top_mode == 0 || cur_mode == 0 ||
                nz_top_bot4 != 0u || (nz_cur & 0x000Fu) != 0u ||
                gcl_iabs(top_mvx - cur_mvx) >= 4 || gcl_iabs(top_mvy - cur_mvy) >= 4);
            int need_int = (cur_mode == 0) || (nz_cur != 0u);

            if (!need_v0 && !need_h0 && !need_int) {
                if (mb_x > 0 && prev_dirty) {
                    if (t < 16) {
                        uint8_t *dst = y_row_ptr + (mb_x - 1) * 16 + 12;
                        for (int c = 0; c < 4; c++) dst[c] = s_y[t][c];
                    } else if (t < 24) {
                        int r = t - 16;
                        uint8_t *dst = uv_row_ptr + (mb_x - 1) * 16 + 8;
                        for (int c = 0; c < 4; c++) dst[c * 2 + 0] = s_u[r][c];
                    } else {
                        int r = t - 24;
                        uint8_t *dst = uv_row_ptr + (mb_x - 1) * 16 + 8;
                        for (int c = 0; c < 4; c++) dst[c * 2 + 1] = s_v[r][c];
                    }
                }
                if (mb_x + 1 < mb_w) {
                    if (t < 16) {
                        const uint8_t *src = y_row_ptr + mb_x * 16 + 12;
                        for (int c = 0; c < 4; c++) s_y[t][c] = src[c];
                    } else if (t < 24) {
                        int r = t - 16;
                        const uint8_t *src = uv_row_ptr + mb_x * 16 + 8;
                        for (int c = 0; c < 4; c++) s_u[r][c] = src[c * 2 + 0];
                    } else {
                        int r = t - 24;
                        const uint8_t *src = uv_row_ptr + mb_x * 16 + 8;
                        for (int c = 0; c < 4; c++) s_v[r][c] = src[c * 2 + 1];
                    }
                }
                prev_dirty = 0;
                prev_mode = cur_mode;
                prev_mvx  = cur_mvx;
                prev_mvy  = cur_mvy;
                nz_prev   = nz_cur;
                __syncwarp();
                continue;
            }

            /* Load current MB pixels into shared memory cols 4..19 (Y) and 4..11 (U, V) */
            if (t < 16) {
                const uint8_t *src = y_row_ptr + mb_x * 16;
                for (int c = 0; c < 16; c++) s_y[t][4 + c] = src[c];
            } else if (t < 24) {
                int r = t - 16;
                const uint8_t *src = uv_row_ptr + mb_x * 16;
                for (int c = 0; c < 8; c++) s_u[r][4 + c] = src[c * 2 + 0];
            } else {
                int r = t - 24;
                const uint8_t *src = uv_row_ptr + mb_x * 16;
                for (int c = 0; c < 8; c++) s_v[r][4 + c] = src[c * 2 + 1];
            }
            __syncwarp();

            /* 1. Vertical edges (left-to-right): Y x=0,4,8,12; U/V cx=0,4 */
            if (need_v0 || need_int) {
                int e_end = need_int ? 4 : 1;
                if (t < 16) {
                    int by4 = t >> 2;
                    for (int e = (need_v0 ? 0 : 1); e < e_end; e++) {
                        int bs = gcl_bs_v_edge(e, by4, prev_mode, prev_mvx, prev_mvy, nz_prev,
                                               cur_mode, cur_mvx, cur_mvy, nz_cur);
                        if (bs > 0) {
                            int col = 4 + e * 4;
                            gcl_filter_luma_edge(
                                (int)s_y[t][col - 4], (int)s_y[t][col - 3],
                                (int)s_y[t][col - 2], (int)s_y[t][col - 1],
                                (int)s_y[t][col + 0], (int)s_y[t][col + 1],
                                (int)s_y[t][col + 2], (int)s_y[t][col + 3],
                                bs, alpha_l, beta_l, qp_c,
                                s_y[t][col - 3], s_y[t][col - 2], s_y[t][col - 1],
                                s_y[t][col + 0], s_y[t][col + 1], s_y[t][col + 2]);
                        }
                    }
                } else if (t < 24) {
                    int r = t - 16;
                    int by4 = r >> 1;
                    if (need_v0) {
                        int bs0 = gcl_bs_v_edge(0, by4, prev_mode, prev_mvx, prev_mvy, nz_prev,
                                                cur_mode, cur_mvx, cur_mvy, nz_cur);
                        gcl_filter_chroma_edge(
                            (int)s_u[r][2], (int)s_u[r][3], (int)s_u[r][4], (int)s_u[r][5],
                            bs0, alpha_c, beta_c, qpc, s_u[r][3], s_u[r][4]);
                    }
                    if (need_int) {
                        int bs2 = gcl_bs_v_edge(2, by4, prev_mode, prev_mvx, prev_mvy, nz_prev,
                                                cur_mode, cur_mvx, cur_mvy, nz_cur);
                        gcl_filter_chroma_edge(
                            (int)s_u[r][6], (int)s_u[r][7], (int)s_u[r][8], (int)s_u[r][9],
                            bs2, alpha_c, beta_c, qpc, s_u[r][7], s_u[r][8]);
                    }
                } else {
                    int r = t - 24;
                    int by4 = r >> 1;
                    if (need_v0) {
                        int bs0 = gcl_bs_v_edge(0, by4, prev_mode, prev_mvx, prev_mvy, nz_prev,
                                                cur_mode, cur_mvx, cur_mvy, nz_cur);
                        gcl_filter_chroma_edge(
                            (int)s_v[r][2], (int)s_v[r][3], (int)s_v[r][4], (int)s_v[r][5],
                            bs0, alpha_c, beta_c, qpc, s_v[r][3], s_v[r][4]);
                    }
                    if (need_int) {
                        int bs2 = gcl_bs_v_edge(2, by4, prev_mode, prev_mvx, prev_mvy, nz_prev,
                                                cur_mode, cur_mvx, cur_mvy, nz_cur);
                        gcl_filter_chroma_edge(
                            (int)s_v[r][6], (int)s_v[r][7], (int)s_v[r][8], (int)s_v[r][9],
                            bs2, alpha_c, beta_c, qpc, s_v[r][7], s_v[r][8]);
                    }
                }
                __syncwarp();
            }

            /* Flush finalized left MB right-border (cols 0..3 of shared mem) */
            if (mb_x > 0 && (prev_dirty || need_v0)) {
                if (t < 16) {
                    uint8_t *dst = y_row_ptr + (mb_x - 1) * 16 + 12;
                    for (int c = 0; c < 4; c++) dst[c] = s_y[t][c];
                } else if (t < 24) {
                    int r = t - 16;
                    uint8_t *dst = uv_row_ptr + (mb_x - 1) * 16 + 8;
                    for (int c = 0; c < 4; c++) dst[c * 2 + 0] = s_u[r][c];
                } else {
                    int r = t - 24;
                    uint8_t *dst = uv_row_ptr + (mb_x - 1) * 16 + 8;
                    for (int c = 0; c < 4; c++) dst[c * 2 + 1] = s_v[r][c];
                }
            }

            /* 2a. Horizontal top MB boundary (y=0 / cy=0) when mb_y > y0 */
            if (need_h0) {
                if (t < 16) {
                    int bx4 = t >> 2;
                    int sc = 4 + t;
                    int gx = mb_x * 16 + t;
                    int bs0 = gcl_bs_h_edge0(bx4, top_mode, top_mvx, top_mvy, nz_top_bot4,
                                             cur_mode, cur_mvx, cur_mvy, nz_cur);
                    if (bs0 > 0) {
                        uint8_t op2 = top_y13[gx], op1 = top_y14[gx], op0 = top_y15[gx];
                        gcl_filter_luma_edge(
                            (int)top_y12[gx], (int)op2, (int)op1, (int)op0,
                            (int)s_y[0][sc], (int)s_y[1][sc], (int)s_y[2][sc], (int)s_y[3][sc],
                            bs0, alpha_l, beta_l, qp_c,
                            op2, op1, op0, s_y[0][sc], s_y[1][sc], s_y[2][sc]);
                        top_y13[gx] = op2;
                        top_y14[gx] = op1;
                        top_y15[gx] = op0;
                    }
                } else if (t < 24) {
                    int c = t - 16;
                    int bx4 = c >> 1;
                    int sc = 4 + c;
                    int gx = (mb_x * 8 + c) * 2 + 0;
                    int bs0 = gcl_bs_h_edge0(bx4, top_mode, top_mvx, top_mvy, nz_top_bot4,
                                             cur_mode, cur_mvx, cur_mvy, nz_cur);
                    if (bs0 > 0) {
                        uint8_t op0 = top_uv7[gx];
                        gcl_filter_chroma_edge(
                            (int)top_uv6[gx], (int)op0, (int)s_u[0][sc], (int)s_u[1][sc],
                            bs0, alpha_c, beta_c, qpc, op0, s_u[0][sc]);
                        top_uv7[gx] = op0;
                    }
                } else {
                    int c = t - 24;
                    int bx4 = c >> 1;
                    int sc = 4 + c;
                    int gx = (mb_x * 8 + c) * 2 + 1;
                    int bs0 = gcl_bs_h_edge0(bx4, top_mode, top_mvx, top_mvy, nz_top_bot4,
                                             cur_mode, cur_mvx, cur_mvy, nz_cur);
                    if (bs0 > 0) {
                        uint8_t op0 = top_uv7[gx];
                        gcl_filter_chroma_edge(
                            (int)top_uv6[gx], (int)op0, (int)s_v[0][sc], (int)s_v[1][sc],
                            bs0, alpha_c, beta_c, qpc, op0, s_v[0][sc]);
                        top_uv7[gx] = op0;
                    }
                }
                __syncwarp();
            }

            /* 2b. Internal horizontal edges (top-to-bottom): Y y=4,8,12; U/V cy=4 */
            if (need_int) {
                if (t < 16) {
                    int bx4 = t >> 2;
                    int sc = 4 + t;
                    for (int e = 1; e < 4; e++) {
                        int bs = gcl_bs_h_edge(e, bx4, cur_mode, nz_cur);
                        if (bs > 0) {
                            int row = e * 4;
                            gcl_filter_luma_edge(
                                (int)s_y[row - 4][sc], (int)s_y[row - 3][sc],
                                (int)s_y[row - 2][sc], (int)s_y[row - 1][sc],
                                (int)s_y[row + 0][sc], (int)s_y[row + 1][sc],
                                (int)s_y[row + 2][sc], (int)s_y[row + 3][sc],
                                bs, alpha_l, beta_l, qp_c,
                                s_y[row - 3][sc], s_y[row - 2][sc], s_y[row - 1][sc],
                                s_y[row + 0][sc], s_y[row + 1][sc], s_y[row + 2][sc]);
                        }
                    }
                } else if (t < 24) {
                    int c = t - 16;
                    int bx4 = c >> 1;
                    int sc = 4 + c;
                    int bs2 = gcl_bs_h_edge(2, bx4, cur_mode, nz_cur);
                    gcl_filter_chroma_edge(
                        (int)s_u[2][sc], (int)s_u[3][sc], (int)s_u[4][sc], (int)s_u[5][sc],
                        bs2, alpha_c, beta_c, qpc, s_u[3][sc], s_u[4][sc]);
                } else {
                    int c = t - 24;
                    int bx4 = c >> 1;
                    int sc = 4 + c;
                    int bs2 = gcl_bs_h_edge(2, bx4, cur_mode, nz_cur);
                    gcl_filter_chroma_edge(
                        (int)s_v[2][sc], (int)s_v[3][sc], (int)s_v[4][sc], (int)s_v[5][sc],
                        bs2, alpha_c, beta_c, qpc, s_v[3][sc], s_v[4][sc]);
                }
                __syncwarp();
            }

            /* Store finalized left 12 cols (Y) / 4 cols (UV), and shift right 4 cols into 0..3 */
            if (mb_x + 1 < mb_w) {
                if (t < 16) {
                    uint8_t *dst = y_row_ptr + mb_x * 16;
                    for (int c = 0; c < 12; c++) dst[c] = s_y[t][4 + c];
                    for (int c = 0; c < 4; c++) s_y[t][c] = s_y[t][16 + c];
                } else if (t < 24) {
                    int r = t - 16;
                    uint8_t *dst = uv_row_ptr + mb_x * 16;
                    for (int c = 0; c < 4; c++) dst[c * 2 + 0] = s_u[r][4 + c];
                    for (int c = 0; c < 4; c++) s_u[r][c] = s_u[r][8 + c];
                } else {
                    int r = t - 24;
                    uint8_t *dst = uv_row_ptr + mb_x * 16;
                    for (int c = 0; c < 4; c++) dst[c * 2 + 1] = s_v[r][4 + c];
                    for (int c = 0; c < 4; c++) s_v[r][c] = s_v[r][8 + c];
                }
            } else {
                if (t < 16) {
                    uint8_t *dst = y_row_ptr + mb_x * 16;
                    for (int c = 0; c < 16; c++) dst[c] = s_y[t][4 + c];
                } else if (t < 24) {
                    int r = t - 16;
                    uint8_t *dst = uv_row_ptr + mb_x * 16;
                    for (int c = 0; c < 8; c++) dst[c * 2 + 0] = s_u[r][4 + c];
                } else {
                    int r = t - 24;
                    uint8_t *dst = uv_row_ptr + mb_x * 16;
                    for (int c = 0; c < 8; c++) dst[c * 2 + 1] = s_v[r][4 + c];
                }
            }

            prev_dirty = 1;
            prev_mode = cur_mode;
            prev_mvx  = cur_mvx;
            prev_mvy  = cur_mvy;
            nz_prev   = nz_cur;
            __syncwarp();
        }
    }
}

extern "C" __global__ void k_rgba_to_nv12_v(
    const uchar4 *__restrict__ rgba,
    int rgba_pitch,
    uint8_t *__restrict__ y_plane,
    int y_pitch,
    uint8_t *__restrict__ uv_plane,
    int uv_pitch,
    int w,
    int h) {
    int x = (int)blockIdx.x * blockDim.x + threadIdx.x;
    int y = (int)blockIdx.y * blockDim.y + threadIdx.y;
    if (x >= w || y >= h) return;
    uchar4 p = *(const uchar4 *)((const uint8_t *)rgba + y * rgba_pitch + x * 4);
    float Y = 0.257f * p.x + 0.504f * p.y + 0.098f * p.z + 16.0f;
    y_plane[y * y_pitch + x] = (uint8_t)gcl_clip255((int)(Y + 0.5f));
    if (((x | y) & 1) == 0) {
        float U = -0.148f * p.x - 0.291f * p.y + 0.439f * p.z + 128.0f;
        float V =  0.439f * p.x - 0.368f * p.y - 0.071f * p.z + 128.0f;
        uv_plane[(y >> 1) * uv_pitch + x]     = (uint8_t)gcl_clip255((int)(U + 0.5f));
        uv_plane[(y >> 1) * uv_pitch + x + 1] = (uint8_t)gcl_clip255((int)(V + 0.5f));
    }
}

extern "C" __global__ void k_bgra_to_nv12_v(
    const uchar4 *__restrict__ bgra,
    int bgra_pitch,
    uint8_t *__restrict__ y_plane,
    int y_pitch,
    uint8_t *__restrict__ uv_plane,
    int uv_pitch,
    int w,
    int h) {
    int x = (int)blockIdx.x * blockDim.x + threadIdx.x;
    int y = (int)blockIdx.y * blockDim.y + threadIdx.y;
    if (x >= w || y >= h) return;
    uchar4 p = *(const uchar4 *)((const uint8_t *)bgra + y * bgra_pitch + x * 4);
    float B = (float)p.x, G = (float)p.y, R = (float)p.z;
    float Y = 0.257f * R + 0.504f * G + 0.098f * B + 16.0f;
    y_plane[y * y_pitch + x] = (uint8_t)gcl_clip255((int)(Y + 0.5f));
    if (((x | y) & 1) == 0) {
        float U = -0.148f * R - 0.291f * G + 0.439f * B + 128.0f;
        float V =  0.439f * R - 0.368f * G - 0.071f * B + 128.0f;
        uv_plane[(y >> 1) * uv_pitch + x]     = (uint8_t)gcl_clip255((int)(U + 0.5f));
        uv_plane[(y >> 1) * uv_pitch + x + 1] = (uint8_t)gcl_clip255((int)(V + 0.5f));
    }
}

extern "C" __global__ void k_iyuv_to_nv12_v(
    const uint8_t *__restrict__ src,
    int src_pitch,
    uint8_t *__restrict__ y_plane,
    int y_pitch,
    uint8_t *__restrict__ uv_plane,
    int uv_pitch,
    int w,
    int h,
    int swap_uv) {
    int x = (int)blockIdx.x * blockDim.x + threadIdx.x;
    int y = (int)blockIdx.y * blockDim.y + threadIdx.y;
    if (x >= w || y >= h) return;
    y_plane[y * y_pitch + x] = src[y * src_pitch + x];
    if (((x | y) & 1) == 0) {
        int cw = w >> 1, ch = h >> 1;
        int c_pitch = src_pitch >> 1;
        int cx = x >> 1, cy = y >> 1;
        const uint8_t *p1 = src + (size_t)src_pitch * h;
        const uint8_t *p2 = p1 + (size_t)c_pitch * ch;
        uint8_t u = (swap_uv ? p2 : p1)[cy * c_pitch + cx];
        uint8_t v = (swap_uv ? p1 : p2)[cy * c_pitch + cx];
        if (cx < cw && cy < ch) {
            uv_plane[cy * uv_pitch + x]     = u;
            uv_plane[cy * uv_pitch + x + 1] = v;
        }
    }
}

typedef struct {
    uint32_t mb_idx;
    int16_t  y_ac[256];
    int16_t  y_dc[16];
    int16_t  uv_ac[128];
    int16_t  uv_dc[8];
} gcl_compact_mb_t;
typedef char gcl_compact_mb_size_check[(sizeof(gcl_compact_mb_t) == 820) ? 1 : -1];

extern "C" __global__ void k_enc_zero_u32(uint32_t *__restrict__ ptr) {
    if (blockIdx.x == 0 && threadIdx.x == 0) {
        ptr[0] = 0u;
        ptr[1] = 0u;
        ptr[2] = 0u;
    }
}

/* One CTA per macroblock (32 threads): pack only non-skip MBs (mb_skip[mb_idx] != 1)
 * into a contiguous buffer of 820-byte records so host D2H only transfers active MBs. */
extern "C" __global__ void k_compact_mbs(
    const uint8_t *__restrict__ mb_skip,
    const int16_t *__restrict__ y_ac,
    const int16_t *__restrict__ y_dc,
    const int16_t *__restrict__ uv_ac,
    const int16_t *__restrict__ uv_dc,
    gcl_compact_mb_t *__restrict__ out_compact,
    uint32_t *__restrict__ out_count,
    int total_mbs,
    int max_compact) {
    int mb_idx = (int)blockIdx.x;
    if (mb_idx >= total_mbs) return;
    if (mb_skip[mb_idx] == 1) return;

    int t = (int)threadIdx.x;
    __shared__ uint32_t s_slot;
    if (t == 0) {
        s_slot = atomicAdd(out_count, 1u);
    }
    __syncthreads();

    uint32_t slot = s_slot;
    if ((int)slot >= max_compact) return;

    gcl_compact_mb_t *dst = out_compact + slot;
    if (t == 0) {
        dst->mb_idx = (uint32_t)mb_idx;
    }

    const uint32_t *sy_ac = (const uint32_t *)(y_ac + (size_t)mb_idx * 256);
    uint32_t *dy_ac = (uint32_t *)dst->y_ac;
    for (int i = t; i < 128; i += 32) {
        dy_ac[i] = sy_ac[i];
    }

    const uint32_t *suv_ac = (const uint32_t *)(uv_ac + (size_t)mb_idx * 128);
    uint32_t *duv_ac = (uint32_t *)dst->uv_ac;
    for (int i = t; i < 64; i += 32) {
        duv_ac[i] = suv_ac[i];
    }

    if (t < 8) {
        ((uint32_t *)dst->y_dc)[t] = ((const uint32_t *)(y_dc + (size_t)mb_idx * 16))[t];
    }
    if (t < 4) {
        ((uint32_t *)dst->uv_dc)[t] = ((const uint32_t *)(uv_dc + (size_t)mb_idx * 8))[t];
    }
}

/* ============================================================================
 * HEVC / H.265 Main (8-bit) & Main 10 (10-bit) GPU Kernels
 *   - 16x16 CTU = 4 x 8x8 luma TUs + 4 x 4x4 Cb + 4 x 4x4 Cr TUs
 *   - Exact ITU-T H.265 8x8 & 4x4 DCT-II, Quant, Dequant, IDCT, Intra_DC
 *   - Bit-exact closed-loop VRAM reconstruction (zero drift vs FFmpeg)
 * ============================================================================ */

__device__ __constant__ int c_hevc_quant[6] = { 26214, 23302, 20560, 18396, 16384, 14564 };
__device__ __constant__ int c_hevc_dequant[6] = { 40, 45, 51, 57, 64, 72 };
__device__ __constant__ uint8_t c_hevc_qpc[14] = { 29, 30, 31, 32, 33, 33, 34, 34, 35, 35, 36, 36, 37, 37 };

__device__ __forceinline__ int hevc_clip_bd(int v, int max_val) {
    return v < 0 ? 0 : (v > max_val ? max_val : v);
}

__device__ __forceinline__ int hevc_clip_i16(int v) {
    return v < -32768 ? -32768 : (v > 32767 ? 32767 : v);
}

__device__ __forceinline__ int hevc_chroma_qp(int qp_y, int qp_bd_offset) {
    int qpi = qp_y;
    if (qpi < -qp_bd_offset) qpi = -qp_bd_offset;
    if (qpi > 57) qpi = 57;
    int qpc;
    if (qpi < 30) qpc = qpi;
    else if (qpi > 43) qpc = qpi - 6;
    else qpc = (int)c_hevc_qpc[qpi - 30];
    return qpc + qp_bd_offset;
}

__device__ __forceinline__ int hevc_read_in_sample(
    const uint8_t *plane, int pitch_bytes, int y, int x, int is_10bit, int is_p010_in) {
    if (is_p010_in) {
        const uint16_t *row = (const uint16_t *)(plane + (size_t)y * (size_t)pitch_bytes);
        int v = (int)row[x];
        return is_10bit ? (v >> 6) : (v >> 8);
    }
    int v = (int)plane[(size_t)y * (size_t)pitch_bytes + (size_t)x];
    return is_10bit ? (v << 2) : v;
}

__device__ __forceinline__ int hevc_read_ref_sample(
    const uint8_t *plane, int pitch_bytes, int y, int x, int is_10bit) {
    if (is_10bit) {
        const uint16_t *row = (const uint16_t *)(plane + (size_t)y * (size_t)pitch_bytes);
        return (int)row[x];
    }
    return (int)plane[(size_t)y * (size_t)pitch_bytes + (size_t)x];
}

__device__ __forceinline__ void hevc_write_sample(
    uint8_t *plane, int pitch_bytes, int y, int x, int val, int is_10bit) {
    if (is_10bit) {
        uint16_t *row = (uint16_t *)(plane + (size_t)y * (size_t)pitch_bytes);
        row[x] = (uint16_t)val;
    } else {
        plane[(size_t)y * (size_t)pitch_bytes + (size_t)x] = (uint8_t)val;
    }
}

/* 8x8 forward DCT-II + Quant + Dequant + Inverse DCT-II in shared memory (threads 0..31). */
__device__ __forceinline__ void hevc_block8x8_xform_recon(
    int s_buf[64],      /* in: residual[64], out: recon_residual[64] */
    int s_tmp[64],
    int16_t *out_q,
    int qp_prime,
    int bit_depth,
    int is_inter,
    int aq_rnd_num,
    int t) {
    /* 1. Forward 1D horizontal (threads 0..7) */
    int sh1 = 2 + (bit_depth - 8); /* log2N - 1 + bd - 8 */
    int add1 = 1 << (sh1 - 1);
    if (t < 8) {
        int r = t * 8;
        int e0 = s_buf[r + 0] + s_buf[r + 7];
        int e1 = s_buf[r + 1] + s_buf[r + 6];
        int e2 = s_buf[r + 2] + s_buf[r + 5];
        int e3 = s_buf[r + 3] + s_buf[r + 4];
        int ee0 = e0 + e3, ee1 = e1 + e2;
        int eo0 = e0 - e3, eo1 = e1 - e2;
        int o0 = s_buf[r + 0] - s_buf[r + 7];
        int o1 = s_buf[r + 1] - s_buf[r + 6];
        int o2 = s_buf[r + 2] - s_buf[r + 5];
        int o3 = s_buf[r + 3] - s_buf[r + 4];
        s_tmp[r + 0] = (64 * ee0 + 64 * ee1 + add1) >> sh1;
        s_tmp[r + 4] = (64 * ee0 - 64 * ee1 + add1) >> sh1;
        s_tmp[r + 2] = (83 * eo0 + 36 * eo1 + add1) >> sh1;
        s_tmp[r + 6] = (36 * eo0 - 83 * eo1 + add1) >> sh1;
        s_tmp[r + 1] = (89 * o0 + 75 * o1 + 50 * o2 + 18 * o3 + add1) >> sh1;
        s_tmp[r + 3] = (75 * o0 - 18 * o1 - 89 * o2 - 50 * o3 + add1) >> sh1;
        s_tmp[r + 5] = (50 * o0 - 89 * o1 + 18 * o2 + 75 * o3 + add1) >> sh1;
        s_tmp[r + 7] = (18 * o0 - 50 * o1 + 75 * o2 - 89 * o3 + add1) >> sh1;
    }
    __syncthreads();

    /* 2. Forward 1D vertical (threads 0..7) */
    const int sh2 = 9; /* log2N + 6 */
    const int add2 = 256;
    if (t < 8) {
        int c = t;
        int e0 = s_tmp[0 * 8 + c] + s_tmp[7 * 8 + c];
        int e1 = s_tmp[1 * 8 + c] + s_tmp[6 * 8 + c];
        int e2 = s_tmp[2 * 8 + c] + s_tmp[5 * 8 + c];
        int e3 = s_tmp[3 * 8 + c] + s_tmp[4 * 8 + c];
        int ee0 = e0 + e3, ee1 = e1 + e2;
        int eo0 = e0 - e3, eo1 = e1 - e2;
        int o0 = s_tmp[0 * 8 + c] - s_tmp[7 * 8 + c];
        int o1 = s_tmp[1 * 8 + c] - s_tmp[6 * 8 + c];
        int o2 = s_tmp[2 * 8 + c] - s_tmp[5 * 8 + c];
        int o3 = s_tmp[3 * 8 + c] - s_tmp[4 * 8 + c];
        s_buf[0 * 8 + c] = (64 * ee0 + 64 * ee1 + add2) >> sh2;
        s_buf[4 * 8 + c] = (64 * ee0 - 64 * ee1 + add2) >> sh2;
        s_buf[2 * 8 + c] = (83 * eo0 + 36 * eo1 + add2) >> sh2;
        s_buf[6 * 8 + c] = (36 * eo0 - 83 * eo1 + add2) >> sh2;
        s_buf[1 * 8 + c] = (89 * o0 + 75 * o1 + 50 * o2 + 18 * o3 + add2) >> sh2;
        s_buf[3 * 8 + c] = (75 * o0 - 18 * o1 - 89 * o2 - 50 * o3 + add2) >> sh2;
        s_buf[5 * 8 + c] = (50 * o0 - 89 * o1 + 18 * o2 + 75 * o3 + add2) >> sh2;
        s_buf[7 * 8 + c] = (18 * o0 - 50 * o1 + 75 * o2 - 89 * o3 + add2) >> sh2;
    }
    __syncthreads();

    /* 3. Quantize + Dequantize (all 32 threads, 2 coeffs each) */
    int qmod = qp_prime % 6;
    int qdiv = qp_prime / 6;
    int qbits = 26 - bit_depth + qdiv; /* 29 - 3 - bd + qp/6 */
    int qscale = c_hevc_quant[qmod];
    int f_rnd = (int)(((int64_t)(1 << qbits) * aq_rnd_num) / (is_inter ? 48 : 24));
    int dscale = c_hevc_dequant[qmod];
    int dshift = bit_depth - 6; /* bd + 3 - 9 = 2 (8-bit) or 4 (10-bit) */
    int dadd = 1 << (dshift - 1);

    for (int i = t; i < 64; i += 32) {
        int v = s_buf[i];
        int av = v < 0 ? -v : v;
        int q = (int)(((int64_t)av * qscale + f_rnd) >> qbits);
        if (q > 32767) q = 32767;
        int sq = v < 0 ? -q : q;
        out_q[i] = (int16_t)sq;
        int dq = hevc_clip_i16((((sq * dscale) << qdiv) + dadd) >> dshift);
        s_buf[i] = dq;
    }
    __syncthreads();

    /* 4. Inverse 1D vertical (ITU-T H.265 8.6.4: columns first, shift=7, clip i16) */
    if (t < 8) {
        int c = t;
        int c0 = s_buf[0 * 8 + c], c1 = s_buf[1 * 8 + c];
        int c2 = s_buf[2 * 8 + c], c3 = s_buf[3 * 8 + c];
        int c4 = s_buf[4 * 8 + c], c5 = s_buf[5 * 8 + c];
        int c6 = s_buf[6 * 8 + c], c7 = s_buf[7 * 8 + c];
        int ee0 = 64 * c0 + 64 * c4, ee1 = 64 * c0 - 64 * c4;
        int eo0 = 83 * c2 + 36 * c6, eo1 = 36 * c2 - 83 * c6;
        int e0 = ee0 + eo0, e1 = ee1 + eo1, e2 = ee1 - eo1, e3 = ee0 - eo0;
        int o0 = 89 * c1 + 75 * c3 + 50 * c5 + 18 * c7;
        int o1 = 75 * c1 - 18 * c3 - 89 * c5 - 50 * c7;
        int o2 = 50 * c1 - 89 * c3 + 18 * c5 + 75 * c7;
        int o3 = 18 * c1 - 50 * c3 + 75 * c5 - 89 * c7;
        s_tmp[0 * 8 + c] = hevc_clip_i16((e0 + o0 + 64) >> 7);
        s_tmp[1 * 8 + c] = hevc_clip_i16((e1 + o1 + 64) >> 7);
        s_tmp[2 * 8 + c] = hevc_clip_i16((e2 + o2 + 64) >> 7);
        s_tmp[3 * 8 + c] = hevc_clip_i16((e3 + o3 + 64) >> 7);
        s_tmp[4 * 8 + c] = hevc_clip_i16((e3 - o3 + 64) >> 7);
        s_tmp[5 * 8 + c] = hevc_clip_i16((e2 - o2 + 64) >> 7);
        s_tmp[6 * 8 + c] = hevc_clip_i16((e1 - o1 + 64) >> 7);
        s_tmp[7 * 8 + c] = hevc_clip_i16((e0 - o0 + 64) >> 7);
    }
    __syncthreads();

    /* 5. Inverse 1D horizontal (shift = 20 - bit_depth) */
    int ish2 = 20 - bit_depth;
    int iadd2 = 1 << (ish2 - 1);
    if (t < 8) {
        int r = t * 8;
        int c0 = s_tmp[r + 0], c1 = s_tmp[r + 1];
        int c2 = s_tmp[r + 2], c3 = s_tmp[r + 3];
        int c4 = s_tmp[r + 4], c5 = s_tmp[r + 5];
        int c6 = s_tmp[r + 6], c7 = s_tmp[r + 7];
        int ee0 = 64 * c0 + 64 * c4, ee1 = 64 * c0 - 64 * c4;
        int eo0 = 83 * c2 + 36 * c6, eo1 = 36 * c2 - 83 * c6;
        int e0 = ee0 + eo0, e1 = ee1 + eo1, e2 = ee1 - eo1, e3 = ee0 - eo0;
        int o0 = 89 * c1 + 75 * c3 + 50 * c5 + 18 * c7;
        int o1 = 75 * c1 - 18 * c3 - 89 * c5 - 50 * c7;
        int o2 = 50 * c1 - 89 * c3 + 18 * c5 + 75 * c7;
        int o3 = 18 * c1 - 50 * c3 + 75 * c5 - 89 * c7;
        s_buf[r + 0] = (e0 + o0 + iadd2) >> ish2;
        s_buf[r + 1] = (e1 + o1 + iadd2) >> ish2;
        s_buf[r + 2] = (e2 + o2 + iadd2) >> ish2;
        s_buf[r + 3] = (e3 + o3 + iadd2) >> ish2;
        s_buf[r + 4] = (e3 - o3 + iadd2) >> ish2;
        s_buf[r + 5] = (e2 - o2 + iadd2) >> ish2;
        s_buf[r + 6] = (e1 - o1 + iadd2) >> ish2;
        s_buf[r + 7] = (e0 - o0 + iadd2) >> ish2;
    }
    __syncthreads();
}

/* 4x4 chroma forward DCT-II + Quant + Dequant + Inverse DCT-II (single thread per 4x4 block). */
__device__ __forceinline__ void hevc_block4x4_xform_recon_1t(
    int x[16],
    int16_t *out_q,
    int qp_prime,
    int bit_depth,
    int is_inter,
    int aq_rnd_num) {
    int tmp[16];
    int sh1 = 1 + (bit_depth - 8);
    int add1 = 1 << (sh1 - 1);
    for (int r = 0; r < 4; r++) {
        int i = r * 4;
        int e0 = x[i + 0] + x[i + 3], e1 = x[i + 1] + x[i + 2];
        int o0 = x[i + 0] - x[i + 3], o1 = x[i + 1] - x[i + 2];
        tmp[i + 0] = (64 * e0 + 64 * e1 + add1) >> sh1;
        tmp[i + 2] = (64 * e0 - 64 * e1 + add1) >> sh1;
        tmp[i + 1] = (83 * o0 + 36 * o1 + add1) >> sh1;
        tmp[i + 3] = (36 * o0 - 83 * o1 + add1) >> sh1;
    }
    int coeff[16];
    for (int c = 0; c < 4; c++) {
        int e0 = tmp[0 + c] + tmp[12 + c], e1 = tmp[4 + c] + tmp[8 + c];
        int o0 = tmp[0 + c] - tmp[12 + c], o1 = tmp[4 + c] - tmp[8 + c];
        coeff[0 + c]  = (64 * e0 + 64 * e1 + 128) >> 8;
        coeff[8 + c]  = (64 * e0 - 64 * e1 + 128) >> 8;
        coeff[4 + c]  = (83 * o0 + 36 * o1 + 128) >> 8;
        coeff[12 + c] = (36 * o0 - 83 * o1 + 128) >> 8;
    }

    int qmod = qp_prime % 6;
    int qdiv = qp_prime / 6;
    int qbits = 27 - bit_depth + qdiv; /* 29 - 2 - bd + qp/6 */
    int qscale = c_hevc_quant[qmod];
    int f_rnd = (int)(((int64_t)(1 << qbits) * aq_rnd_num) / (is_inter ? 48 : 24));
    int dscale = c_hevc_dequant[qmod];
    int dshift = bit_depth - 7; /* bd + 2 - 9 = 1 (8-bit) or 3 (10-bit) */
    int dadd = 1 << (dshift - 1);

    for (int i = 0; i < 16; i++) {
        int v = coeff[i];
        int av = v < 0 ? -v : v;
        int q = (int)(((int64_t)av * qscale + f_rnd) >> qbits);
        if (q > 32767) q = 32767;
        int sq = v < 0 ? -q : q;
        out_q[i] = (int16_t)sq;
        coeff[i] = hevc_clip_i16((((sq * dscale) << qdiv) + dadd) >> dshift);
    }

    /* Inverse 1D vertical (shift=7, clip i16) */
    for (int c = 0; c < 4; c++) {
        int c0 = coeff[0 + c], c1 = coeff[4 + c], c2 = coeff[8 + c], c3 = coeff[12 + c];
        int e0 = 64 * c0 + 64 * c2, e1 = 64 * c0 - 64 * c2;
        int o0 = 83 * c1 + 36 * c3, o1 = 36 * c1 - 83 * c3;
        tmp[0 + c]  = hevc_clip_i16((e0 + o0 + 64) >> 7);
        tmp[4 + c]  = hevc_clip_i16((e1 + o1 + 64) >> 7);
        tmp[8 + c]  = hevc_clip_i16((e1 - o1 + 64) >> 7);
        tmp[12 + c] = hevc_clip_i16((e0 - o0 + 64) >> 7);
    }
    /* Inverse 1D horizontal (shift = 20 - bit_depth) */
    int ish2 = 20 - bit_depth;
    int iadd2 = 1 << (ish2 - 1);
    for (int r = 0; r < 4; r++) {
        int i = r * 4;
        int c0 = tmp[i + 0], c1 = tmp[i + 1], c2 = tmp[i + 2], c3 = tmp[i + 3];
        int e0 = 64 * c0 + 64 * c2, e1 = 64 * c0 - 64 * c2;
        int o0 = 83 * c1 + 36 * c3, o1 = 36 * c1 - 83 * c3;
        x[i + 0] = (e0 + o0 + iadd2) >> ish2;
        x[i + 1] = (e1 + o1 + iadd2) >> ish2;
        x[i + 2] = (e1 - o1 + iadd2) >> ish2;
        x[i + 3] = (e0 - o0 + iadd2) >> ish2;
    }
}

/* HEVC Intra row kernel: 1 CTA per CTU row (blockIdx.x = ctu_y, 32 threads).
 * Exact closed-loop HEVC Intra_DC (with luma 8x8 DC boundary filter) + 8x8/4x4 DCT/Quant/IDCT. */
extern "C" __global__ void k_hevc_enc_intra_row(
    const uint8_t *__restrict__ in_y,
    int in_y_pitch,
    const uint8_t *__restrict__ in_uv,
    int in_uv_pitch,
    uint8_t *__restrict__ ref_y,
    int ref_y_pitch,
    uint8_t *__restrict__ ref_uv,
    int ref_uv_pitch,
    int16_t *__restrict__ out_y_q,
    int16_t *__restrict__ out_uv_q,
    int mb_w,
    int mb_h,
    int w,
    int h,
    int qp,
    int bit_depth,
    int is_p010_in) {
    int ctu_y = (int)blockIdx.x;
    if (ctu_y >= mb_h) return;
    int t = (int)threadIdx.x;
    int is_10 = (bit_depth >= 10) ? 1 : 0;
    int max_val = (1 << bit_depth) - 1;
    int mid_val = 1 << (bit_depth - 1);
    int qp_bd_off = (bit_depth - 8) * 6;
    int qp_y_prime = qp + qp_bd_off;
    int qp_c_prime = hevc_chroma_qp(qp, qp_bd_off);
    int cw = w >> 1, ch = h >> 1;

    __shared__ int s_left_y[16];
    __shared__ int s_left_u[8];
    __shared__ int s_left_v[8];
    __shared__ int s_ctu_y[16][16];
    __shared__ int s_buf[64];
    __shared__ int s_tmp[64];
    __shared__ int s_pred[64];

    for (int ctu_x = 0; ctu_x < mb_w; ctu_x++) {
        int ctu_idx = ctu_y * mb_w + ctu_x;
        int bx0 = ctu_x * 16;
        int by0 = ctu_y * 16;

        /* 4 x 8x8 Luma TUs: b=0 (TL), 1 (TR), 2 (BL), 3 (BR) */
        for (int b = 0; b < 4; b++) {
            int ox = (b & 1) * 8;
            int oy = (b >> 1) * 8;
            int has_left = (ox > 0) || (ctu_x > 0);
            int has_top  = (oy > 0); /* above CTU row is always unavailable in independent row slices */

            /* Build exact HEVC Intra_DC prediction (ITU-T H.265 8.4.4.2.5) */
            if (t == 0) {
                int p_left[8], p_top[8];
                int dc = mid_val;
                if (has_left && has_top) {
                    int sum = 0;
                    for (int i = 0; i < 8; i++) {
                        p_left[i] = (ox > 0) ? s_ctu_y[oy + i][ox - 1] : s_left_y[oy + i];
                        p_top[i]  = s_ctu_y[oy - 1][ox + i];
                        sum += p_left[i] + p_top[i];
                    }
                    dc = (sum + 8) >> 4;
                } else if (has_left) {
                    int sum = 0;
                    for (int i = 0; i < 8; i++) {
                        p_left[i] = (ox > 0) ? s_ctu_y[oy + i][ox - 1] : s_left_y[oy + i];
                        p_top[i]  = p_left[0]; /* unused when !has_top, wait: in H.265 unavailable ref samples are substituted! */
                        sum += p_left[i];
                    }
                    /* ITU-T H.265 8.4.4.2.2 Reference sample substitution:
                     * When left is available and top is unavailable, p[-1][-1] and p[0..7][-1] = p[-1][0]! */
                    int sub = p_left[0];
                    for (int i = 0; i < 8; i++) p_top[i] = sub;
                    dc = (sum + 8 * sub + 8) >> 4;
                } else if (has_top) {
                    /* ITU-T H.265 8.4.4.2.2 Reference sample substitution:
                     * When top is available and left is unavailable (ctu_x == 0, b == 2),
                     * first available sample in scan order is p[0][-1] = p_top[0],
                     * so p[-1][0..7] and p[-1][-1] are substituted with p_top[0]! */
                    int sum = 0;
                    for (int i = 0; i < 8; i++) {
                        p_top[i] = s_ctu_y[oy - 1][ox + i];
                        sum += p_top[i];
                    }
                    int sub = p_top[0];
                    for (int i = 0; i < 8; i++) p_left[i] = sub;
                    dc = (sum + 8 * sub + 8) >> 4;
                } else {
                    /* Neither left nor top available: all ref samples = mid_val */
                    for (int i = 0; i < 8; i++) {
                        p_left[i] = mid_val;
                        p_top[i]  = mid_val;
                    }
                    dc = mid_val;
                }

                /* Fill 8x8 prediction with exact HEVC luma DC boundary filter (nTbS = 8 < 32) */
                for (int r = 0; r < 8; r++) {
                    for (int c = 0; c < 8; c++) {
                        s_pred[r * 8 + c] = dc;
                    }
                }
                s_pred[0] = (p_left[0] + 2 * dc + p_top[0] + 2) >> 2;
                for (int c = 1; c < 8; c++) {
                    s_pred[c] = (p_top[c] + 3 * dc + 2) >> 2;
                }
                for (int r = 1; r < 8; r++) {
                    s_pred[r * 8] = (p_left[r] + 3 * dc + 2) >> 2;
                }
            }
            __syncthreads();

            /* Load input 8x8 block & subtract prediction */
            for (int i = t; i < 64; i += 32) {
                int r = i >> 3, c = i & 7;
                int sy = gcl_clamp_i(by0 + oy + r, h - 1);
                int sx = gcl_clamp_i(bx0 + ox + c, w - 1);
                int pix = hevc_read_in_sample(in_y, in_y_pitch, sy, sx, is_10, is_p010_in);
                s_buf[i] = pix - s_pred[i];
            }
            __syncthreads();

            hevc_block8x8_xform_recon(
                s_buf, s_tmp,
                out_y_q + (size_t)ctu_idx * 256 + b * 64,
                qp_y_prime, bit_depth, 0, 8, t);

            /* Reconstruct & store to shared CTU + VRAM ref_y */
            for (int i = t; i < 64; i += 32) {
                int r = i >> 3, c = i & 7;
                int rec = hevc_clip_bd(s_pred[i] + s_buf[i], max_val);
                s_ctu_y[oy + r][ox + c] = rec;
                hevc_write_sample(ref_y, ref_y_pitch, by0 + oy + r, bx0 + ox + c, rec, is_10);
            }
            __syncthreads();
        }

        if (t < 16) {
            s_left_y[t] = s_ctu_y[t][15];
        }

        /* Chroma: 4 x 4x4 Cb (thread 0) and 4 x 4x4 Cr (thread 1) in parallel! */
        if (t < 2) {
            int is_v = t;
            int *s_left_c = is_v ? s_left_v : s_left_u;
            int ctu_c[8][8];
            int cbx0 = ctu_x * 8;
            int cby0 = ctu_y * 8;

            for (int b = 0; b < 4; b++) {
                int ox = (b & 1) * 4;
                int oy = (b >> 1) * 4;
                int has_left = (ox > 0) || (ctu_x > 0);
                int has_top  = (oy > 0);

                int dc = mid_val;
                if (has_left && has_top) {
                    int sum = 0;
                    for (int i = 0; i < 4; i++) {
                        int pl = (ox > 0) ? ctu_c[oy + i][ox - 1] : s_left_c[oy + i];
                        int pt = ctu_c[oy - 1][ox + i];
                        sum += pl + pt;
                    }
                    dc = (sum + 4) >> 3;
                } else if (has_left) {
                    int sum = 0;
                    int p0 = (ox > 0) ? ctu_c[oy][ox - 1] : s_left_c[oy];
                    for (int i = 0; i < 4; i++) {
                        sum += (ox > 0) ? ctu_c[oy + i][ox - 1] : s_left_c[oy + i];
                    }
                    /* Reference substitution: top samples = p_left[0] */
                    dc = (sum + 4 * p0 + 4) >> 3;
                } else if (has_top) {
                    int sum = 0;
                    int p0 = ctu_c[oy - 1][ox];
                    for (int i = 0; i < 4; i++) {
                        sum += ctu_c[oy - 1][ox + i];
                    }
                    /* Reference substitution: left samples = p_top[0] (ctu_x == 0, b == 2) */
                    dc = (sum + 4 * p0 + 4) >> 3;
                }

                int blk[16];
                for (int r = 0; r < 4; r++) {
                    int sy = gcl_clamp_i(cby0 + oy + r, ch - 1);
                    for (int c = 0; c < 4; c++) {
                        int sx = gcl_clamp_i(cbx0 + ox + c, cw - 1);
                        int pix = hevc_read_in_sample(in_uv, in_uv_pitch, sy, sx * 2 + is_v, is_10, is_p010_in);
                        blk[r * 4 + c] = pix - dc;
                    }
                }

                hevc_block4x4_xform_recon_1t(
                    blk,
                    out_uv_q + (size_t)ctu_idx * 128 + is_v * 64 + b * 16,
                    qp_c_prime, bit_depth, 0, 8);

                for (int r = 0; r < 4; r++) {
                    for (int c = 0; c < 4; c++) {
                        int rec = hevc_clip_bd(dc + blk[r * 4 + c], max_val);
                        ctu_c[oy + r][ox + c] = rec;
                        hevc_write_sample(ref_uv, ref_uv_pitch, cby0 + oy + r, (cbx0 + ox + c) * 2 + is_v, rec, is_10);
                    }
                }
            }
            for (int r = 0; r < 8; r++) {
                s_left_c[r] = ctu_c[r][7];
            }
        }
        __syncthreads();
    }
}

/* Approximate HEVC CABAC EG1 bit cost for an integer-pel MV (cdx, cdy) encoded as qpel. */
__device__ __forceinline__ int hevc_est_mv_bits(int cdx, int cdy) {
    int bits = 2;
    int adx = cdx < 0 ? -cdx : cdx;
    int ady = cdy < 0 ? -cdy : cdy;
    if (adx > 0) bits += 1 + ((31 - __clz((unsigned)(adx << 2))) << 1);
    if (ady > 0) bits += 1 + ((31 - __clz((unsigned)(ady << 2))) << 1);
    return bits;
}

/* Exact ITU-T H.265 Section 8.5.3.3.3.3 / Table 8-12 4-tap chroma half-pel MC
 * for full-pel luma MVs (xFracC, yFracC in {0, 4} -> xf, yf in {0, 1}). */
__device__ __forceinline__ int hevc_read_chroma_mc(
    const uint8_t *ref_uv,
    int pitch,
    int cy,
    int cx,
    int is_v,
    int xf,
    int yf,
    int coded_cw,
    int coded_ch,
    int is_10,
    int bit_depth,
    int max_val) {
    if ((xf | yf) == 0) {
        return hevc_read_ref_sample(
            ref_uv, pitch,
            gcl_clamp_i(cy, coded_ch - 1),
            gcl_clamp_i(cx, coded_cw - 1) * 2 + is_v,
            is_10);
    }
    int shift1 = bit_depth - 8;
    int shift3 = 14 - bit_depth;
    int offset3 = 1 << (shift3 - 1);
    if (yf == 0) {
        int cyc = gcl_clamp_i(cy, coded_ch - 1);
        int s0 = hevc_read_ref_sample(ref_uv, pitch, cyc, gcl_clamp_i(cx - 1, coded_cw - 1) * 2 + is_v, is_10);
        int s1 = hevc_read_ref_sample(ref_uv, pitch, cyc, gcl_clamp_i(cx,     coded_cw - 1) * 2 + is_v, is_10);
        int s2 = hevc_read_ref_sample(ref_uv, pitch, cyc, gcl_clamp_i(cx + 1, coded_cw - 1) * 2 + is_v, is_10);
        int s3 = hevc_read_ref_sample(ref_uv, pitch, cyc, gcl_clamp_i(cx + 2, coded_cw - 1) * 2 + is_v, is_10);
        int tmp = (-4 * s0 + 36 * s1 + 36 * s2 - 4 * s3) >> shift1;
        return hevc_clip_bd((tmp + offset3) >> shift3, max_val);
    }
    if (xf == 0) {
        int cxc = gcl_clamp_i(cx, coded_cw - 1) * 2 + is_v;
        int s0 = hevc_read_ref_sample(ref_uv, pitch, gcl_clamp_i(cy - 1, coded_ch - 1), cxc, is_10);
        int s1 = hevc_read_ref_sample(ref_uv, pitch, gcl_clamp_i(cy,     coded_ch - 1), cxc, is_10);
        int s2 = hevc_read_ref_sample(ref_uv, pitch, gcl_clamp_i(cy + 1, coded_ch - 1), cxc, is_10);
        int s3 = hevc_read_ref_sample(ref_uv, pitch, gcl_clamp_i(cy + 2, coded_ch - 1), cxc, is_10);
        int tmp = (-4 * s0 + 36 * s1 + 36 * s2 - 4 * s3) >> shift1;
        return hevc_clip_bd((tmp + offset3) >> shift3, max_val);
    }
    int cxm1 = gcl_clamp_i(cx - 1, coded_cw - 1) * 2 + is_v;
    int cx0  = gcl_clamp_i(cx,     coded_cw - 1) * 2 + is_v;
    int cxp1 = gcl_clamp_i(cx + 1, coded_cw - 1) * 2 + is_v;
    int cxp2 = gcl_clamp_i(cx + 2, coded_cw - 1) * 2 + is_v;
    int t_row[4];
    #pragma unroll
    for (int k = 0; k < 4; k++) {
        int ry = gcl_clamp_i(cy + k - 1, coded_ch - 1);
        int s0 = hevc_read_ref_sample(ref_uv, pitch, ry, cxm1, is_10);
        int s1 = hevc_read_ref_sample(ref_uv, pitch, ry, cx0,  is_10);
        int s2 = hevc_read_ref_sample(ref_uv, pitch, ry, cxp1, is_10);
        int s3 = hevc_read_ref_sample(ref_uv, pitch, ry, cxp2, is_10);
        t_row[k] = (-4 * s0 + 36 * s1 + 36 * s2 - 4 * s3) >> shift1;
    }
    int tmp = (-4 * t_row[0] + 36 * t_row[1] + 36 * t_row[2] - 4 * t_row[3]) >> 6;
    return hevc_clip_bd((tmp + offset3) >> shift3, max_val);
}

/* HEVC Inter P-frame kernel: 1 CTA per 16x16 CTU (full GPU parallelism!).
 * Performs multi-step 1-pel ME with QP-scaled lambda_mv, skip decision, 8x8/4x4 residual
 * DCT/Quant/IDCT, exact H.265 4-tap chroma half-pel MC for odd MVs, and writes bit-exact
 * reconstructed CTU into recon_y / recon_uv in one pass. */
extern "C" __global__ void k_hevc_enc_inter_p16x16(
    const uint8_t *__restrict__ cur_y,
    int cur_y_pitch,
    const uint8_t *__restrict__ cur_uv,
    int cur_uv_pitch,
    const uint8_t *__restrict__ ref_y,
    int ref_y_pitch,
    const uint8_t *__restrict__ ref_uv,
    int ref_uv_pitch,
    uint8_t *__restrict__ recon_y,
    int recon_y_pitch,
    uint8_t *__restrict__ recon_uv,
    int recon_uv_pitch,
    int16_t *__restrict__ out_y_q,
    int16_t *__restrict__ out_uv_q,
    uint8_t *__restrict__ out_mode,
    int16_t *__restrict__ out_mv,
    int mb_w,
    int mb_h,
    int w,
    int h,
    int qp,
    int thr_skip_y,
    int thr_skip_uv,
    int bit_depth,
    int is_p010_in,
    int me_radius,
    int aq_strength,
    uint32_t *__restrict__ out_stats) {
    int ctu_idx = (int)blockIdx.x;
    if (ctu_idx >= mb_w * mb_h) return;
    int t = (int)threadIdx.x;
    int ctu_x = ctu_idx % mb_w;
    int ctu_y = ctu_idx / mb_w;
    int bx0 = ctu_x * 16;
    int by0 = ctu_y * 16;
    int coded_w = mb_w * 16, coded_h = mb_h * 16;
    int cw = w >> 1, ch = h >> 1;
    int coded_cw = coded_w >> 1, coded_ch = coded_h >> 1;
    int is_10 = (bit_depth >= 10) ? 1 : 0;
    int bd_shift = bit_depth - 8;
    int max_val = (1 << bit_depth) - 1;
    int qp_bd_off = (bit_depth - 8) * 6;
    int qp_y_prime = qp + qp_bd_off;
    int qp_c_prime = hevc_chroma_qp(qp, qp_bd_off);

    __shared__ int s_cur[16][16];
    __shared__ int s_tmp_red[32];
    __shared__ int s_buf[64];
    __shared__ int s_tmp[64];
    __shared__ int s_pred[64];
    __shared__ int s_best_dx, s_best_dy, s_best_sad, s_mode;
    __shared__ int s_mean_y8, s_intra_sad8, s_aq_rnd_num;

    /* Load 16x16 current luma into shared memory */
    if (t < 16) {
        int sy = gcl_clamp_i(by0 + t, h - 1);
        for (int c = 0; c < 16; c++) {
            s_cur[t][c] = hevc_read_in_sample(cur_y, cur_y_pitch, sy, gcl_clamp_i(bx0 + c, w - 1), is_10, is_p010_in);
        }
    }
    __syncthreads();

    /* Step 0: Zero-MV SAD (Y + UV) + spatial activity (8-bit normalized) for per-CTU AQ */
    int z_y = 0, z_uv = 0, sum_y = 0;
    if (t < 16) {
        for (int c = 0; c < 16; c++) {
            int cv = s_cur[t][c];
            int rv = hevc_read_ref_sample(ref_y, ref_y_pitch, by0 + t, bx0 + c, is_10);
            int d = cv - rv;
            z_y += (d < 0 ? -d : d);
            sum_y += (cv >> bd_shift);
        }
    }
    if (t < 8) {
        int sy = gcl_clamp_i(ctu_y * 8 + t, ch - 1);
        int rsy = ctu_y * 8 + t;
        for (int c = 0; c < 8; c++) {
            int cx = gcl_clamp_i(ctu_x * 8 + c, cw - 1);
            int rcx = ctu_x * 8 + c;
            int cu = hevc_read_in_sample(cur_uv, cur_uv_pitch, sy, cx * 2 + 0, is_10, is_p010_in);
            int cv = hevc_read_in_sample(cur_uv, cur_uv_pitch, sy, cx * 2 + 1, is_10, is_p010_in);
            int ru = hevc_read_ref_sample(ref_uv, ref_uv_pitch, rsy, rcx * 2 + 0, is_10);
            int rv = hevc_read_ref_sample(ref_uv, ref_uv_pitch, rsy, rcx * 2 + 1, is_10);
            int du = cu - ru, dv = cv - rv;
            z_uv += (du < 0 ? -du : du) + (dv < 0 ? -dv : dv);
        }
    }
    s_tmp_red[t] = sum_y;
    __syncthreads();
    if (t == 0) {
        int acc = 0;
        for (int i = 0; i < 16; i++) acc += s_tmp_red[i];
        s_mean_y8 = (acc + 128) >> 8;
    }
    __syncthreads();
    int mean_y8 = s_mean_y8;
    int isad_row = 0;
    if (t < 16) {
        for (int c = 0; c < 16; c++) {
            int d = (s_cur[t][c] >> bd_shift) - mean_y8;
            isad_row += (d < 0 ? -d : d);
        }
    }
    s_tmp_red[t] = isad_row;
    __syncthreads();
    if (t == 0) {
        int acc = 0;
        for (int i = 0; i < 16; i++) acc += s_tmp_red[i];
        s_intra_sad8 = acc;
    }
    __syncthreads();
    int intra_sad8 = s_intra_sad8;

    s_tmp_red[t] = z_y;
    __syncthreads();
    if (t == 0) {
        int acc = 0;
        for (int i = 0; i < 16; i++) acc += s_tmp_red[i];
        s_best_sad = acc;
        s_best_dx = 0;
        s_best_dy = 0;
    }
    __syncthreads();
    s_tmp_red[t] = z_uv;
    __syncthreads();
    if (t == 0) {
        int acc = 0;
        for (int i = 0; i < 8; i++) acc += s_tmp_red[i];
        int local_thr_y = thr_skip_y;
        int local_thr_uv = thr_skip_uv;
        int aq_rnd = 8;
        if (aq_strength > 0) {
            int aqs = aq_strength > 15 ? 15 : aq_strength;
            if (intra_sad8 < 1024 || mean_y8 < 64) {
                local_thr_y = (thr_skip_y * (32 - aqs)) >> 5;
                local_thr_uv = (thr_skip_uv * (32 - aqs)) >> 5;
                aq_rnd = 8 + ((aqs + 1) >> 1);
            } else if (intra_sad8 > 3072) {
                local_thr_y = (thr_skip_y * (32 + aqs)) >> 5;
                local_thr_uv = (thr_skip_uv * (32 + aqs)) >> 5;
                aq_rnd = 8 - ((aqs + 2) >> 2);
            }
        }
        s_aq_rnd_num = aq_rnd;
        s_mode = (s_best_sad <= local_thr_y && acc <= local_thr_uv) ? 1 : 2;
    }
    __syncthreads();

    if (s_mode == 1) {
        if (t == 0) {
            out_mode[ctu_idx] = 1;
            out_mv[ctu_idx * 2 + 0] = 0;
            out_mv[ctu_idx * 2 + 1] = 0;
            if (out_stats) {
                atomicAdd(&out_stats[1], (uint32_t)intra_sad8);
                atomicAdd(&out_stats[2], (uint32_t)(s_best_sad >> bd_shift));
            }
        }
        /* Copy ref -> recon for skipped CTU */
        if (t < 16) {
            for (int c = 0; c < 16; c++) {
                int v = hevc_read_ref_sample(ref_y, ref_y_pitch, by0 + t, bx0 + c, is_10);
                hevc_write_sample(recon_y, recon_y_pitch, by0 + t, bx0 + c, v, is_10);
            }
        }
        if (t < 8) {
            int rsy = ctu_y * 8 + t;
            for (int c = 0; c < 8; c++) {
                int rcx = ctu_x * 8 + c;
                int u = hevc_read_ref_sample(ref_uv, ref_uv_pitch, rsy, rcx * 2 + 0, is_10);
                int v = hevc_read_ref_sample(ref_uv, ref_uv_pitch, rsy, rcx * 2 + 1, is_10);
                hevc_write_sample(recon_uv, recon_uv_pitch, rsy, rcx * 2 + 0, u, is_10);
                hevc_write_sample(recon_uv, recon_uv_pitch, rsy, rcx * 2 + 1, v, is_10);
            }
        }
        return;
    }

    /* Step 1: Multi-step full-pel Motion Estimation (down to step = 1) with QP-scaled lambda_mv */
    const int d_offs[9][2] = {
        { 0, 0 }, { -1, 0 }, { 1, 0 }, { 0, -1 }, { 0, 1 },
        { -1, -1 }, { 1, -1 }, { -1, 1 }, { 1, 1 }
    };
    const int k_lambda_q4[6] = { 9, 10, 11, 13, 14, 16 }; /* ~0.57 * 2^((qp-12)/6) * 16 */
    int qp_cl = qp < 12 ? 12 : (qp > 51 ? 51 : qp);
    int lambda_mv_q4 = k_lambda_q4[(qp_cl - 12) % 6] << ((qp_cl - 12) / 6);
    int mv_pen_shift = bit_depth - 8;
    int r_lim = me_radius < 2 ? 2 : (me_radius > 32 ? 32 : me_radius);
    int init_step = (r_lim >= 20) ? 16 : ((r_lim >= 10) ? 8 : ((r_lim >= 6) ? 4 : 2));
    for (int step = init_step; step >= 1; step >>= 1) {
        int cand_sad = 0x3fffffff;
        if (t < 9) {
            int cdx = s_best_dx + d_offs[t][0] * step;
            int cdy = s_best_dy + d_offs[t][1] * step;
            if (cdx >= -r_lim && cdx <= r_lim && cdy >= -r_lim && cdy <= r_lim) {
                int sad = (cdx != 0 || cdy != 0)
                    ? (((lambda_mv_q4 * hevc_est_mv_bits(cdx, cdy) + 8) >> 4) << mv_pen_shift)
                    : 0;
                for (int r = 0; r < 16; r++) {
                    int rsy = gcl_clamp_i(by0 + cdy + r, coded_h - 1);
                    for (int c = 0; c < 16; c++) {
                        int rsx = gcl_clamp_i(bx0 + cdx + c, coded_w - 1);
                        int d = s_cur[r][c] - hevc_read_ref_sample(ref_y, ref_y_pitch, rsy, rsx, is_10);
                        sad += (d < 0 ? -d : d);
                    }
                }
                cand_sad = sad;
            }
        }
        s_tmp_red[t] = cand_sad;
        __syncthreads();
        if (t == 0) {
            int bi = -1, bs = s_best_sad;
            for (int i = 0; i < 9; i++) {
                if (s_tmp_red[i] < bs) { bs = s_tmp_red[i]; bi = i; }
            }
            if (bi >= 0) {
                s_best_sad = bs;
                s_best_dx += d_offs[bi][0] * step;
                s_best_dy += d_offs[bi][1] * step;
            }
        }
        __syncthreads();
    }

    int dx = s_best_dx, dy = s_best_dy;
    int aq_rnd = s_aq_rnd_num;
    if (t == 0) {
        out_mode[ctu_idx] = 2;
        out_mv[ctu_idx * 2 + 0] = (int16_t)(dx << 2);
        out_mv[ctu_idx * 2 + 1] = (int16_t)(dy << 2);
        if (out_stats) {
            atomicAdd(&out_stats[1], (uint32_t)intra_sad8);
            atomicAdd(&out_stats[2], (uint32_t)(s_best_sad >> bd_shift));
        }
    }

    /* Step 2: 4 x 8x8 Luma residual DCT/Quant/IDCT + Recon */
    for (int b = 0; b < 4; b++) {
        int ox = (b & 1) * 8;
        int oy = (b >> 1) * 8;
        for (int i = t; i < 64; i += 32) {
            int r = i >> 3, c = i & 7;
            int rsy = gcl_clamp_i(by0 + oy + dy + r, coded_h - 1);
            int rsx = gcl_clamp_i(bx0 + ox + dx + c, coded_w - 1);
            int pv = hevc_read_ref_sample(ref_y, ref_y_pitch, rsy, rsx, is_10);
            s_pred[i] = pv;
            s_buf[i] = s_cur[oy + r][ox + c] - pv;
        }
        __syncthreads();

        hevc_block8x8_xform_recon(
            s_buf, s_tmp,
            out_y_q + (size_t)ctu_idx * 256 + b * 64,
            qp_y_prime, bit_depth, 1, aq_rnd, t);

        for (int i = t; i < 64; i += 32) {
            int r = i >> 3, c = i & 7;
            int rec = hevc_clip_bd(s_pred[i] + s_buf[i], max_val);
            hevc_write_sample(recon_y, recon_y_pitch, by0 + oy + r, bx0 + ox + c, rec, is_10);
        }
        __syncthreads();
    }

    /* Step 3: 4 x 4x4 Cb + 4 x 4x4 Cr (8 threads: t=0..3 Cb, t=4..7 Cr) */
    if (t < 8) {
        int is_v = (t >= 4) ? 1 : 0;
        int b = t & 3;
        int ox = (b & 1) * 4;
        int oy = (b >> 1) * 4;
        int cdx = (dx >= 0) ? (dx / 2) : -((1 - dx) / 2);
        int cdy = (dy >= 0) ? (dy / 2) : -((1 - dy) / 2);
        int xf = dx & 1;
        int yf = dy & 1;
        int cbx0 = ctu_x * 8, cby0 = ctu_y * 8;
        int pred[16], blk[16];
        for (int r = 0; r < 4; r++) {
            int sy = gcl_clamp_i(cby0 + oy + r, ch - 1);
            int rsy = cby0 + oy + cdy + r;
            for (int c = 0; c < 4; c++) {
                int sx = gcl_clamp_i(cbx0 + ox + c, cw - 1);
                int rsx = cbx0 + ox + cdx + c;
                int cv = hevc_read_in_sample(cur_uv, cur_uv_pitch, sy, sx * 2 + is_v, is_10, is_p010_in);
                int pv = hevc_read_chroma_mc(
                    ref_uv, ref_uv_pitch, rsy, rsx, is_v, xf, yf,
                    coded_cw, coded_ch, is_10, bit_depth, max_val);
                pred[r * 4 + c] = pv;
                blk[r * 4 + c] = cv - pv;
            }
        }
        hevc_block4x4_xform_recon_1t(
            blk,
            out_uv_q + (size_t)ctu_idx * 128 + is_v * 64 + b * 16,
            qp_c_prime, bit_depth, 1, aq_rnd);
        for (int r = 0; r < 4; r++) {
            for (int c = 0; c < 4; c++) {
                int rec = hevc_clip_bd(pred[r * 4 + c] + blk[r * 4 + c], max_val);
                hevc_write_sample(recon_uv, recon_uv_pitch, cby0 + oy + r, (cbx0 + ox + c) * 2 + is_v, rec, is_10);
            }
        }
    }
}

/* ============================================================================
 * ITU-T H.265 Section 8.7.2 In-Loop Deblocking Filter (8-bit & 10-bit)
 *   - Two-pass frame-parallel GPU filter:
 *       Pass 1: k_hevc_deblock_ver (all vertical luma 8x8 & chroma 8x8 edges)
 *       Pass 2: k_hevc_deblock_hor (all horizontal luma 8x8 & chroma 8x8 edges)
 *   - 1 warp (32 threads) per 16x16 CTU; adjacent CTU edges are >= 8 samples apart
 *     so all reads [e-4..e+3] and writes [e-3..e+2] are 100% disjoint per pass.
 *   - Bit-exact with ITU-T H.265 8.7.2 / FFmpeg HEVC decoder (0.00 MSE).
 * ============================================================================ */

/* ITU-T H.265 Table 8-10: beta' (QP 0..51) and tC' (QP 0..53) */
__device__ __constant__ uint8_t c_hevc_beta[52] = {
     0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  6,  7,  8,
     9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 20, 22, 24, 26, 28, 30, 32, 34, 36,
    38, 40, 42, 44, 46, 48, 50, 52, 54, 56, 58, 60, 62, 64
};

__device__ __constant__ uint8_t c_hevc_tc[54] = {
     0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  1,
     1,  1,  1,  1,  1,  1,  1,  1,  2,  2,  2,  2,  3,  3,  3,  3,  4,  4,  4,
     5,  5,  6,  6,  7,  8,  9, 10, 11, 13, 14, 16, 18, 20, 22, 24
};

__device__ __forceinline__ int hevc_luma_tc(int qp_c, int bs, int bd_shift) {
    if (bs <= 0) return 0;
    int idxt = qp_c + 2 * (bs - 1);
    if (idxt < 0) idxt = 0;
    if (idxt > 53) idxt = 53;
    return ((int)c_hevc_tc[idxt]) << bd_shift;
}

__device__ __forceinline__ int hevc_chroma_tc(int qp_c, int bd_shift) {
    int qp_i = qp_c < 0 ? 0 : (qp_c > 57 ? 57 : qp_c);
    int qpc = (qp_i < 30) ? qp_i : ((qp_i > 43) ? (qp_i - 6) : (int)c_hevc_qpc[qp_i - 30]);
    int idxt = qpc + 2; /* DEFAULT_INTRA_TC_OFFSET = 2 (chroma filtered iff bS == 2) */
    if (idxt < 0) idxt = 0;
    if (idxt > 53) idxt = 53;
    return ((int)c_hevc_tc[idxt]) << bd_shift;
}

__device__ __forceinline__ int hevc_warp_tu_nz(const int16_t *y_q, int ctu_idx, int b, int t) {
    const int16_t *blk = y_q + (size_t)ctu_idx * 256 + (size_t)b * 64;
    int nz = (blk[t] != 0) || (blk[t + 32] != 0);
    return __any_sync(0xFFFFFFFFu, nz) ? 1 : 0;
}

/* Filter one 4-sample luma edge segment (ITU-T H.265 8.7.2.5.4 / 8.7.2.5.7).
 * is_ver = 1: vertical edge at x = x0, rows y = y0..y0+3.
 * is_ver = 0: horizontal edge at y = y0, cols x = x0..x0+3. */
__device__ __forceinline__ void hevc_dblk_luma_seg4(
    uint8_t *plane,
    int pitch_bytes,
    int is_10,
    int max_val,
    int x0,
    int y0,
    int is_ver,
    int beta,
    int tc) {
    if (beta <= 0 || tc <= 0) return;

    int p3_0, p2_0, p1_0, p0_0, q0_0, q1_0, q2_0, q3_0;
    int p3_3, p2_3, p1_3, p0_3, q0_3, q1_3, q2_3, q3_3;
    if (is_ver) {
        p3_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 0, x0 - 4, is_10);
        p2_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 0, x0 - 3, is_10);
        p1_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 0, x0 - 2, is_10);
        p0_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 0, x0 - 1, is_10);
        q0_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 0, x0 + 0, is_10);
        q1_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 0, x0 + 1, is_10);
        q2_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 0, x0 + 2, is_10);
        q3_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 0, x0 + 3, is_10);

        p3_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 3, x0 - 4, is_10);
        p2_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 3, x0 - 3, is_10);
        p1_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 3, x0 - 2, is_10);
        p0_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 3, x0 - 1, is_10);
        q0_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 3, x0 + 0, is_10);
        q1_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 3, x0 + 1, is_10);
        q2_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 3, x0 + 2, is_10);
        q3_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 3, x0 + 3, is_10);
    } else {
        p3_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 - 4, x0 + 0, is_10);
        p2_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 - 3, x0 + 0, is_10);
        p1_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 - 2, x0 + 0, is_10);
        p0_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 - 1, x0 + 0, is_10);
        q0_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 0, x0 + 0, is_10);
        q1_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 1, x0 + 0, is_10);
        q2_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 2, x0 + 0, is_10);
        q3_0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 3, x0 + 0, is_10);

        p3_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 - 4, x0 + 3, is_10);
        p2_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 - 3, x0 + 3, is_10);
        p1_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 - 2, x0 + 3, is_10);
        p0_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 - 1, x0 + 3, is_10);
        q0_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 0, x0 + 3, is_10);
        q1_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 1, x0 + 3, is_10);
        q2_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 2, x0 + 3, is_10);
        q3_3 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 3, x0 + 3, is_10);
    }

    int dp0 = gcl_iabs(p2_0 - 2 * p1_0 + p0_0);
    int dq0 = gcl_iabs(q2_0 - 2 * q1_0 + q0_0);
    int dp3 = gcl_iabs(p2_3 - 2 * p1_3 + p0_3);
    int dq3 = gcl_iabs(q2_3 - 2 * q1_3 + q0_3);
    int d0 = dp0 + dq0;
    int d3 = dp3 + dq3;
    if (d0 + d3 >= beta) return;

    int beta_3 = beta >> 3;
    int beta_2 = beta >> 2;
    int tc25 = (tc * 5 + 1) >> 1;
    int strong = (gcl_iabs(p3_0 - p0_0) + gcl_iabs(q3_0 - q0_0) < beta_3) &&
                 (gcl_iabs(p0_0 - q0_0) < tc25) &&
                 (gcl_iabs(p3_3 - p0_3) + gcl_iabs(q3_3 - q0_3) < beta_3) &&
                 (gcl_iabs(p0_3 - q0_3) < tc25) &&
                 ((d0 << 1) < beta_2) &&
                 ((d3 << 1) < beta_2);

    if (strong) {
        int tc2 = tc << 1;
        for (int d = 0; d < 4; d++) {
            int p3, p2, p1, p0, q0, q1, q2, q3;
            if (is_ver) {
                p3 = hevc_read_ref_sample(plane, pitch_bytes, y0 + d, x0 - 4, is_10);
                p2 = hevc_read_ref_sample(plane, pitch_bytes, y0 + d, x0 - 3, is_10);
                p1 = hevc_read_ref_sample(plane, pitch_bytes, y0 + d, x0 - 2, is_10);
                p0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + d, x0 - 1, is_10);
                q0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + d, x0 + 0, is_10);
                q1 = hevc_read_ref_sample(plane, pitch_bytes, y0 + d, x0 + 1, is_10);
                q2 = hevc_read_ref_sample(plane, pitch_bytes, y0 + d, x0 + 2, is_10);
                q3 = hevc_read_ref_sample(plane, pitch_bytes, y0 + d, x0 + 3, is_10);
            } else {
                p3 = hevc_read_ref_sample(plane, pitch_bytes, y0 - 4, x0 + d, is_10);
                p2 = hevc_read_ref_sample(plane, pitch_bytes, y0 - 3, x0 + d, is_10);
                p1 = hevc_read_ref_sample(plane, pitch_bytes, y0 - 2, x0 + d, is_10);
                p0 = hevc_read_ref_sample(plane, pitch_bytes, y0 - 1, x0 + d, is_10);
                q0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 0, x0 + d, is_10);
                q1 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 1, x0 + d, is_10);
                q2 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 2, x0 + d, is_10);
                q3 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 3, x0 + d, is_10);
            }
            int np0 = hevc_clip_bd(p0 + gcl_clip_sym(((p2 + 2 * p1 + 2 * p0 + 2 * q0 + q1 + 4) >> 3) - p0, tc2), max_val);
            int np1 = hevc_clip_bd(p1 + gcl_clip_sym(((p2 + p1 + p0 + q0 + 2) >> 2) - p1, tc2), max_val);
            int np2 = hevc_clip_bd(p2 + gcl_clip_sym(((2 * p3 + 3 * p2 + p1 + p0 + q0 + 4) >> 3) - p2, tc2), max_val);
            int nq0 = hevc_clip_bd(q0 + gcl_clip_sym(((p1 + 2 * p0 + 2 * q0 + 2 * q1 + q2 + 4) >> 3) - q0, tc2), max_val);
            int nq1 = hevc_clip_bd(q1 + gcl_clip_sym(((p0 + q0 + q1 + q2 + 2) >> 2) - q1, tc2), max_val);
            int nq2 = hevc_clip_bd(q2 + gcl_clip_sym(((2 * q3 + 3 * q2 + q1 + q0 + p0 + 4) >> 3) - q2, tc2), max_val);
            if (is_ver) {
                hevc_write_sample(plane, pitch_bytes, y0 + d, x0 - 3, np2, is_10);
                hevc_write_sample(plane, pitch_bytes, y0 + d, x0 - 2, np1, is_10);
                hevc_write_sample(plane, pitch_bytes, y0 + d, x0 - 1, np0, is_10);
                hevc_write_sample(plane, pitch_bytes, y0 + d, x0 + 0, nq0, is_10);
                hevc_write_sample(plane, pitch_bytes, y0 + d, x0 + 1, nq1, is_10);
                hevc_write_sample(plane, pitch_bytes, y0 + d, x0 + 2, nq2, is_10);
            } else {
                hevc_write_sample(plane, pitch_bytes, y0 - 3, x0 + d, np2, is_10);
                hevc_write_sample(plane, pitch_bytes, y0 - 2, x0 + d, np1, is_10);
                hevc_write_sample(plane, pitch_bytes, y0 - 1, x0 + d, np0, is_10);
                hevc_write_sample(plane, pitch_bytes, y0 + 0, x0 + d, nq0, is_10);
                hevc_write_sample(plane, pitch_bytes, y0 + 1, x0 + d, nq1, is_10);
                hevc_write_sample(plane, pitch_bytes, y0 + 2, x0 + d, nq2, is_10);
            }
        }
    } else {
        int beta_thr = (beta + (beta >> 1)) >> 3;
        int nd_p = (dp0 + dp3 < beta_thr) ? 2 : 1;
        int nd_q = (dq0 + dq3 < beta_thr) ? 2 : 1;
        int tc_2 = tc >> 1;
        for (int d = 0; d < 4; d++) {
            int p2, p1, p0, q0, q1, q2;
            if (is_ver) {
                p2 = hevc_read_ref_sample(plane, pitch_bytes, y0 + d, x0 - 3, is_10);
                p1 = hevc_read_ref_sample(plane, pitch_bytes, y0 + d, x0 - 2, is_10);
                p0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + d, x0 - 1, is_10);
                q0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + d, x0 + 0, is_10);
                q1 = hevc_read_ref_sample(plane, pitch_bytes, y0 + d, x0 + 1, is_10);
                q2 = hevc_read_ref_sample(plane, pitch_bytes, y0 + d, x0 + 2, is_10);
            } else {
                p2 = hevc_read_ref_sample(plane, pitch_bytes, y0 - 3, x0 + d, is_10);
                p1 = hevc_read_ref_sample(plane, pitch_bytes, y0 - 2, x0 + d, is_10);
                p0 = hevc_read_ref_sample(plane, pitch_bytes, y0 - 1, x0 + d, is_10);
                q0 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 0, x0 + d, is_10);
                q1 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 1, x0 + d, is_10);
                q2 = hevc_read_ref_sample(plane, pitch_bytes, y0 + 2, x0 + d, is_10);
            }
            int delta0 = (9 * (q0 - p0) - 3 * (q1 - p1) + 8) >> 4;
            if (gcl_iabs(delta0) < 10 * tc) {
                delta0 = gcl_clip_sym(delta0, tc);
                int np0 = hevc_clip_bd(p0 + delta0, max_val);
                int nq0 = hevc_clip_bd(q0 - delta0, max_val);
                if (is_ver) {
                    hevc_write_sample(plane, pitch_bytes, y0 + d, x0 - 1, np0, is_10);
                    hevc_write_sample(plane, pitch_bytes, y0 + d, x0 + 0, nq0, is_10);
                } else {
                    hevc_write_sample(plane, pitch_bytes, y0 - 1, x0 + d, np0, is_10);
                    hevc_write_sample(plane, pitch_bytes, y0 + 0, x0 + d, nq0, is_10);
                }
                if (nd_p > 1) {
                    int dp1 = gcl_clip_sym((((p2 + p0 + 1) >> 1) - p1 + delta0) >> 1, tc_2);
                    int np1 = hevc_clip_bd(p1 + dp1, max_val);
                    if (is_ver) hevc_write_sample(plane, pitch_bytes, y0 + d, x0 - 2, np1, is_10);
                    else        hevc_write_sample(plane, pitch_bytes, y0 - 2, x0 + d, np1, is_10);
                }
                if (nd_q > 1) {
                    int dq1 = gcl_clip_sym((((q2 + q0 + 1) >> 1) - q1 - delta0) >> 1, tc_2);
                    int nq1 = hevc_clip_bd(q1 + dq1, max_val);
                    if (is_ver) hevc_write_sample(plane, pitch_bytes, y0 + d, x0 + 1, nq1, is_10);
                    else        hevc_write_sample(plane, pitch_bytes, y0 + 1, x0 + d, nq1, is_10);
                }
            }
        }
    }
}

/* Pass 1: HEVC Vertical Edges Deblocking (Luma 8x8 + Chroma 8x8), 1 warp per CTU. */
extern "C" __global__ void k_hevc_deblock_ver(
    uint8_t *__restrict__ io_y,
    int y_pitch,
    uint8_t *__restrict__ io_uv,
    int uv_pitch,
    const int16_t *__restrict__ in_y_q,
    const uint8_t *__restrict__ in_mode,
    const int16_t *__restrict__ in_mv,
    int mb_w,
    int mb_h,
    int qp,
    int bit_depth,
    int is_intra) {
    int ctu_idx = (int)blockIdx.x;
    if (ctu_idx >= mb_w * mb_h) return;
    int qp_c = qp < 0 ? 0 : (qp > 51 ? 51 : qp);
    if (qp_c < 16) return;

    int t = (int)threadIdx.x;
    int ctu_x = ctu_idx % mb_w;
    int ctu_y = ctu_idx / mb_w;
    int bx0 = ctu_x * 16;
    int by0 = ctu_y * 16;
    int is_10 = (bit_depth >= 10) ? 1 : 0;
    int bd_shift = bit_depth - 8;
    int max_val = (1 << bit_depth) - 1;
    int beta = ((int)c_hevc_beta[qp_c]) << bd_shift;

    int bs_v0[2] = { 0, 0 };
    int bs_v1[2] = { 0, 0 };

    if (is_intra) {
        bs_v0[0] = (ctu_x > 0) ? 2 : 0;
        bs_v0[1] = (ctu_x > 0) ? 2 : 0;
        bs_v1[0] = 2;
        bs_v1[1] = 2;
    } else {
        int cur_mode = in_mode ? (int)in_mode[ctu_idx] : 0;
        int cur_mvx = (in_mv && cur_mode == 2) ? (int)in_mv[ctu_idx * 2 + 0] : 0;
        int cur_mvy = (in_mv && cur_mode == 2) ? (int)in_mv[ctu_idx * 2 + 1] : 0;
        int cur_nz = 0;
        if (cur_mode == 2 && in_y_q) {
            cur_nz |= hevc_warp_tu_nz(in_y_q, ctu_idx, 0, t) << 0;
            cur_nz |= hevc_warp_tu_nz(in_y_q, ctu_idx, 1, t) << 1;
            cur_nz |= hevc_warp_tu_nz(in_y_q, ctu_idx, 2, t) << 2;
            cur_nz |= hevc_warp_tu_nz(in_y_q, ctu_idx, 3, t) << 3;
        }
        /* Internal vertical TU edge x = bx0 + 8 */
        if (cur_mode == 0) {
            bs_v1[0] = 2;
            bs_v1[1] = 2;
        } else {
            bs_v1[0] = ((cur_nz & ((1 << 0) | (1 << 1))) != 0) ? 1 : 0;
            bs_v1[1] = ((cur_nz & ((1 << 2) | (1 << 3))) != 0) ? 1 : 0;
        }
        /* Left CTU boundary vertical edge x = bx0 */
        if (ctu_x > 0) {
            int left_idx = ctu_idx - 1;
            int left_mode = in_mode ? (int)in_mode[left_idx] : 0;
            int left_mvx = (in_mv && left_mode == 2) ? (int)in_mv[left_idx * 2 + 0] : 0;
            int left_mvy = (in_mv && left_mode == 2) ? (int)in_mv[left_idx * 2 + 1] : 0;
            int left_nz = 0;
            if (left_mode == 2 && in_y_q) {
                left_nz |= hevc_warp_tu_nz(in_y_q, left_idx, 1, t) << 1;
                left_nz |= hevc_warp_tu_nz(in_y_q, left_idx, 3, t) << 3;
            }
            if (left_mode == 0 || cur_mode == 0) {
                bs_v0[0] = 2;
                bs_v0[1] = 2;
            } else {
                int mv_diff = (gcl_iabs(left_mvx - cur_mvx) >= 4 || gcl_iabs(left_mvy - cur_mvy) >= 4) ? 1 : 0;
                bs_v0[0] = (mv_diff || ((left_nz & (1 << 1)) != 0) || ((cur_nz & (1 << 0)) != 0)) ? 1 : 0;
                bs_v0[1] = (mv_diff || ((left_nz & (1 << 3)) != 0) || ((cur_nz & (1 << 2)) != 0)) ? 1 : 0;
            }
        }
    }

    if (t < 4) {
        int bs = bs_v0[t >> 1];
        if (bs > 0) {
            int tc = hevc_luma_tc(qp_c, bs, bd_shift);
            hevc_dblk_luma_seg4(io_y, y_pitch, is_10, max_val, bx0, by0 + t * 4, 1, beta, tc);
        }
    } else if (t < 8) {
        int seg = t - 4;
        int bs = bs_v1[seg >> 1];
        if (bs > 0) {
            int tc = hevc_luma_tc(qp_c, bs, bd_shift);
            hevc_dblk_luma_seg4(io_y, y_pitch, is_10, max_val, bx0 + 8, by0 + seg * 4, 1, beta, tc);
        }
    } else if (t < 24 && ctu_x > 0) {
        int is_v = (t >= 16) ? 1 : 0;
        int row = is_v ? (t - 16) : (t - 8);
        int bs = bs_v0[row >> 2];
        if (bs == 2) {
            int tc_c = hevc_chroma_tc(qp_c, bd_shift);
            if (tc_c > 0) {
                int cx = ctu_x * 8;
                int cy = ctu_y * 8 + row;
                int p1 = hevc_read_ref_sample(io_uv, uv_pitch, cy, (cx - 2) * 2 + is_v, is_10);
                int p0 = hevc_read_ref_sample(io_uv, uv_pitch, cy, (cx - 1) * 2 + is_v, is_10);
                int q0 = hevc_read_ref_sample(io_uv, uv_pitch, cy, (cx + 0) * 2 + is_v, is_10);
                int q1 = hevc_read_ref_sample(io_uv, uv_pitch, cy, (cx + 1) * 2 + is_v, is_10);
                int delta0 = gcl_clip_sym((((q0 - p0) << 2) + p1 - q1 + 4) >> 3, tc_c);
                hevc_write_sample(io_uv, uv_pitch, cy, (cx - 1) * 2 + is_v, hevc_clip_bd(p0 + delta0, max_val), is_10);
                hevc_write_sample(io_uv, uv_pitch, cy, (cx + 0) * 2 + is_v, hevc_clip_bd(q0 - delta0, max_val), is_10);
            }
        }
    }
}

/* Pass 2: HEVC Horizontal Edges Deblocking (Luma 8x8 + Chroma 8x8), 1 warp per CTU.
 * Must run AFTER k_hevc_deblock_ver completes. */
extern "C" __global__ void k_hevc_deblock_hor(
    uint8_t *__restrict__ io_y,
    int y_pitch,
    uint8_t *__restrict__ io_uv,
    int uv_pitch,
    const int16_t *__restrict__ in_y_q,
    const uint8_t *__restrict__ in_mode,
    const int16_t *__restrict__ in_mv,
    int mb_w,
    int mb_h,
    int qp,
    int bit_depth,
    int is_intra,
    int across_slices) {
    int ctu_idx = (int)blockIdx.x;
    if (ctu_idx >= mb_w * mb_h) return;
    int qp_c = qp < 0 ? 0 : (qp > 51 ? 51 : qp);
    if (qp_c < 16) return;

    int t = (int)threadIdx.x;
    int ctu_x = ctu_idx % mb_w;
    int ctu_y = ctu_idx / mb_w;
    int bx0 = ctu_x * 16;
    int by0 = ctu_y * 16;
    int is_10 = (bit_depth >= 10) ? 1 : 0;
    int bd_shift = bit_depth - 8;
    int max_val = (1 << bit_depth) - 1;
    int beta = ((int)c_hevc_beta[qp_c]) << bd_shift;
    int do_top = (ctu_y > 0 && across_slices) ? 1 : 0;

    int bs_h0[2] = { 0, 0 };
    int bs_h1[2] = { 0, 0 };

    if (is_intra) {
        bs_h0[0] = do_top ? 2 : 0;
        bs_h0[1] = do_top ? 2 : 0;
        bs_h1[0] = 2;
        bs_h1[1] = 2;
    } else {
        int cur_mode = in_mode ? (int)in_mode[ctu_idx] : 0;
        int cur_mvx = (in_mv && cur_mode == 2) ? (int)in_mv[ctu_idx * 2 + 0] : 0;
        int cur_mvy = (in_mv && cur_mode == 2) ? (int)in_mv[ctu_idx * 2 + 1] : 0;
        int cur_nz = 0;
        if (cur_mode == 2 && in_y_q) {
            cur_nz |= hevc_warp_tu_nz(in_y_q, ctu_idx, 0, t) << 0;
            cur_nz |= hevc_warp_tu_nz(in_y_q, ctu_idx, 1, t) << 1;
            cur_nz |= hevc_warp_tu_nz(in_y_q, ctu_idx, 2, t) << 2;
            cur_nz |= hevc_warp_tu_nz(in_y_q, ctu_idx, 3, t) << 3;
        }
        /* Internal horizontal TU edge y = by0 + 8 */
        if (cur_mode == 0) {
            bs_h1[0] = 2;
            bs_h1[1] = 2;
        } else {
            bs_h1[0] = ((cur_nz & ((1 << 0) | (1 << 2))) != 0) ? 1 : 0;
            bs_h1[1] = ((cur_nz & ((1 << 1) | (1 << 3))) != 0) ? 1 : 0;
        }
        /* Top CTU boundary horizontal edge y = by0 */
        if (do_top) {
            int top_idx = ctu_idx - mb_w;
            int top_mode = in_mode ? (int)in_mode[top_idx] : 0;
            int top_mvx = (in_mv && top_mode == 2) ? (int)in_mv[top_idx * 2 + 0] : 0;
            int top_mvy = (in_mv && top_mode == 2) ? (int)in_mv[top_idx * 2 + 1] : 0;
            int top_nz = 0;
            if (top_mode == 2 && in_y_q) {
                top_nz |= hevc_warp_tu_nz(in_y_q, top_idx, 2, t) << 2;
                top_nz |= hevc_warp_tu_nz(in_y_q, top_idx, 3, t) << 3;
            }
            if (top_mode == 0 || cur_mode == 0) {
                bs_h0[0] = 2;
                bs_h0[1] = 2;
            } else {
                int mv_diff = (gcl_iabs(top_mvx - cur_mvx) >= 4 || gcl_iabs(top_mvy - cur_mvy) >= 4) ? 1 : 0;
                bs_h0[0] = (mv_diff || ((top_nz & (1 << 2)) != 0) || ((cur_nz & (1 << 0)) != 0)) ? 1 : 0;
                bs_h0[1] = (mv_diff || ((top_nz & (1 << 3)) != 0) || ((cur_nz & (1 << 1)) != 0)) ? 1 : 0;
            }
        }
    }

    if (t < 4) {
        int bs = bs_h0[t >> 1];
        if (bs > 0) {
            int tc = hevc_luma_tc(qp_c, bs, bd_shift);
            hevc_dblk_luma_seg4(io_y, y_pitch, is_10, max_val, bx0 + t * 4, by0, 0, beta, tc);
        }
    } else if (t < 8) {
        int seg = t - 4;
        int bs = bs_h1[seg >> 1];
        if (bs > 0) {
            int tc = hevc_luma_tc(qp_c, bs, bd_shift);
            hevc_dblk_luma_seg4(io_y, y_pitch, is_10, max_val, bx0 + seg * 4, by0 + 8, 0, beta, tc);
        }
    } else if (t < 24 && do_top) {
        int is_v = (t >= 16) ? 1 : 0;
        int col = is_v ? (t - 16) : (t - 8);
        int bs = bs_h0[col >> 2];
        if (bs == 2) {
            int tc_c = hevc_chroma_tc(qp_c, bd_shift);
            if (tc_c > 0) {
                int cx = ctu_x * 8 + col;
                int cy = ctu_y * 8;
                int p1 = hevc_read_ref_sample(io_uv, uv_pitch, cy - 2, cx * 2 + is_v, is_10);
                int p0 = hevc_read_ref_sample(io_uv, uv_pitch, cy - 1, cx * 2 + is_v, is_10);
                int q0 = hevc_read_ref_sample(io_uv, uv_pitch, cy + 0, cx * 2 + is_v, is_10);
                int q1 = hevc_read_ref_sample(io_uv, uv_pitch, cy + 1, cx * 2 + is_v, is_10);
                int delta0 = gcl_clip_sym((((q0 - p0) << 2) + p1 - q1 + 4) >> 3, tc_c);
                hevc_write_sample(io_uv, uv_pitch, cy - 1, cx * 2 + is_v, hevc_clip_bd(p0 + delta0, max_val), is_10);
                hevc_write_sample(io_uv, uv_pitch, cy + 0, cx * 2 + is_v, hevc_clip_bd(q0 - delta0, max_val), is_10);
            }
        }
    }
}
