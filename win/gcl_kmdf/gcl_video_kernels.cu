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
    int thr_skip_uv) {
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

    /* Load 16x16 current luma MB into shared memory */
    if (t < 16) {
        int sy = gcl_clamp_i(by0 + t, h - 1);
        const uint8_t *row = cur_y + sy * cur_y_pitch;
        for (int c = 0; c < 16; c++) {
            s_cur[t][c] = row[gcl_clamp_i(bx0 + c, w - 1)];
        }
    }
    __syncthreads();

    /* Step 0: compute zero-MV SAD (Y + UV) and intra mean/SAD */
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
    s_tmp[t] = z_y;
    __syncthreads();
    int total_zy = 0;
    if (t == 0) {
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
        s_mode = (s_best_sad <= thr_skip_y && total_zuv <= thr_skip_uv) ? 1 : 2;
    }
    __syncthreads();

    if (s_mode == 1) {
        if (t == 0) {
            out_mode[mb_idx] = 1;
            out_mv[mb_idx * 2 + 0] = 0;
            out_mv[mb_idx * 2 + 1] = 0;
        }
        return;
    }

    /* Compute Intra DC variance estimate (SAD vs MB mean) to decide Inter vs Intra */
    s_tmp[t] = sum_y;
    __syncthreads();
    int mean_y = 128;
    if (t == 0) {
        int acc = 0;
        for (int i = 0; i < 16; i++) acc += s_tmp[i];
        s_tmp[31] = (acc + 128) >> 8;
    }
    __syncthreads();
    mean_y = s_tmp[31];
    int intra_sad_row = 0;
    if (t < 16) {
        for (int c = 0; c < 16; c++) {
            int d = (int)s_cur[t][c] - mean_y;
            intra_sad_row += (d < 0 ? -d : d);
        }
    }
    s_tmp[t] = intra_sad_row;
    __syncthreads();
    int intra_sad = 0;
    if (t == 0) {
        for (int i = 0; i < 16; i++) intra_sad += s_tmp[i];
        s_tmp[30] = intra_sad;
    }
    __syncthreads();
    intra_sad = s_tmp[30];

    /* 3-step even-pel Motion Estimation: step = 8, 4, 2 (27 candidates in [-14..+14], plus (0,0))
     * Threads 0..8 evaluate the 9 candidates of each step in parallel! */
    const int d_offs[9][2] = {
        { 0, 0 }, { -1, 0 }, { 1, 0 }, { 0, -1 }, { 0, 1 },
        { -1, -1 }, { 1, -1 }, { -1, 1 }, { 1, 1 }
    };
    for (int step = 8; step >= 2; step >>= 1) {
        int cand_sad = 0x3fffffff;
        int cdx = s_best_dx, cdy = s_best_dy;
        if (t < 9) {
            cdx = s_best_dx + d_offs[t][0] * step;
            cdy = s_best_dy + d_offs[t][1] * step;
            if (cdx >= -16 && cdx <= 16 && cdy >= -16 && cdy <= 16) {
                int sad = (cdx != 0 || cdy != 0) ? (8 + ((cdx < 0 ? -cdx : cdx) + (cdy < 0 ? -cdy : cdy))) : 0;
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

    if (t < 16) {
        int qp_mod = qp % 6;
        int qbits = 15 + (qp / 6);
        int f_rnd = is_inter ? ((1 << qbits) / 6) : ((1 << qbits) / 3);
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
        int f_rnd = is_inter ? ((1 << qbits) / 6) : ((1 << qbits) / 3);
        int is_v = (t >= 20) ? 1 : 0;
        int cb = (t - 16) & 3;
        int bx = mb_x * 8 + ((cb & 1) * 4);
        int by = mb_y * 8 + ((cb >> 1) * 4);
        int cdx = dx >> 1, cdy = dy >> 1; /* Exact integer UV offset because dx, dy are even! */
        int x[16];
        for (int r = 0; r < 4; r++) {
            int sy = gcl_clamp_i(by + r, ch - 1);
            int rsy = gcl_clamp_i(by + cdy + r, ch - 1);
            const uint8_t *crow = cur_uv + sy * cur_uv_pitch;
            const uint8_t *rrow = ref_uv + rsy * ref_uv_pitch;
            for (int c = 0; c < 4; c++) {
                int cv = (int)crow[gcl_clamp_i(bx + c, cw - 1) * 2 + is_v];
                int pv = is_inter ? (int)rrow[gcl_clamp_i(bx + cdx + c, cw - 1) * 2 + is_v] : 0;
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
    int dx_c = mvx >> 3, dy_c = mvy >> 3;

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
                    int rsy = gcl_clamp_i(sy + dy_c, ch - 1);
                    const uint8_t *sr = ref_uv + rsy * ref_uv_pitch;
                    uint8_t *dr = out_uv + sy * uv_pitch;
                    for (int c = 0; c < 4 && (bx + c) < cw; c++) {
                        dr[(bx + c) * 2 + is_v] = sr[gcl_clamp_i(bx + c + dx_c, cw - 1) * 2 + is_v];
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
                int rsx = gcl_clamp_i(sx + dx_c, cw - 1);
                for (int r = 0; r < 4; r++) {
                    int sy = by + r;
                    if (sy < ch) {
                        int pval = (mode == 2 && ref_uv)
                            ? (int)ref_uv[gcl_clamp_i(sy + dy_c, ch - 1) * ref_uv_pitch + rsx * 2 + is_v]
                            : pred_dc;
                        out_uv[sy * uv_pitch + sx * 2 + is_v] = (uint8_t)gcl_clip255(pval + delta[r]);
                    }
                }
            }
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
        *ptr = 0u;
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
