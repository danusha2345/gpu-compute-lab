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
        out_skip[mb_idx] = (uint8_t)is_skip;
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

/* Decoder GPU kernel: inverse scale AC (already dequantized DC placed at slot 0 by CPU Hadamard),
 * 4x4 inverse integer IDCT, add Intra_16x16 DC pred, clip [0,255], write NV12 directly in VRAM.
 * For P_Skip macroblocks (in_skip[mb_idx] != 0), copies directly from (ref_y, ref_uv) in VRAM. */
extern "C" __global__ void k_dec_mb_idct_recon(
    const int16_t *__restrict__ in_y_q,
    const int16_t *__restrict__ in_uv_q,
    const uint8_t *__restrict__ in_y_pred,
    const uint8_t *__restrict__ in_uv_pred,
    const uint8_t *__restrict__ in_skip,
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
    int w,
    int h,
    int qp) {
    int mb_idx = (int)blockIdx.x;
    if (mb_idx >= mb_w * mb_h) return;
    int t = (int)threadIdx.x;
    if (t >= 24) return;

    int mb_x = mb_idx % mb_w;
    int mb_y = mb_idx / mb_w;

    if (in_skip && ref_y && ref_uv && in_skip[mb_idx] != 0) {
        if (t < 16) {
            int bx = mb_x * 16 + (int)c_blk_x[t];
            int by = mb_y * 16 + (int)c_blk_y[t];
            for (int r = 0; r < 4; r++) {
                int sy = by + r;
                if (sy < h) {
                    const uint8_t *sr = ref_y + sy * ref_y_pitch;
                    uint8_t *dr = out_y + sy * y_pitch;
                    for (int c = 0; c < 4 && (bx + c) < w; c++) dr[bx + c] = sr[bx + c];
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
                    const uint8_t *sr = ref_uv + sy * ref_uv_pitch;
                    uint8_t *dr = out_uv + sy * uv_pitch;
                    for (int c = 0; c < 4 && (bx + c) < cw; c++) dr[(bx + c) * 2 + is_v] = sr[(bx + c) * 2 + is_v];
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
    d[0] = (int)src_q[0]; /* Already inverse-Hadamard + scaled by CPU */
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
        int pred = (int)in_y_pred[mb_idx];
        int bx = mb_x * 16 + (int)c_blk_x[t];
        int by = mb_y * 16 + (int)c_blk_y[t];
        for (int c = 0; c < 4; c++) {
            int e0 = tmp[0 + c] + tmp[8 + c];
            int e1 = tmp[0 + c] - tmp[8 + c];
            int e2 = (tmp[4 + c] >> 1) - tmp[12 + c];
            int e3 = tmp[4 + c] + (tmp[12 + c] >> 1);
            int res[4];
            res[0] = gcl_clip255(pred + ((e0 + e3 + 32) >> 6));
            res[1] = gcl_clip255(pred + ((e1 + e2 + 32) >> 6));
            res[2] = gcl_clip255(pred + ((e1 - e2 + 32) >> 6));
            res[3] = gcl_clip255(pred + ((e0 - e3 + 32) >> 6));
            int sx = bx + c;
            if (sx < w) {
                for (int r = 0; r < 4; r++) {
                    int sy = by + r;
                    if (sy < h) out_y[sy * y_pitch + sx] = (uint8_t)res[r];
                }
            }
        }
    } else {
        int is_v = (t >= 20) ? 1 : 0;
        int cb = (t - 16) & 3;
        int pred = (int)in_uv_pred[mb_idx * 4 + is_v * 2 + (cb >> 1)];
        int bx = mb_x * 8 + ((cb & 1) * 4);
        int by = mb_y * 8 + ((cb >> 1) * 4);
        int cw = w >> 1, ch = h >> 1;
        for (int c = 0; c < 4; c++) {
            int e0 = tmp[0 + c] + tmp[8 + c];
            int e1 = tmp[0 + c] - tmp[8 + c];
            int e2 = (tmp[4 + c] >> 1) - tmp[12 + c];
            int e3 = tmp[4 + c] + (tmp[12 + c] >> 1);
            int res[4];
            res[0] = gcl_clip255(pred + ((e0 + e3 + 32) >> 6));
            res[1] = gcl_clip255(pred + ((e1 + e2 + 32) >> 6));
            res[2] = gcl_clip255(pred + ((e1 - e2 + 32) >> 6));
            res[3] = gcl_clip255(pred + ((e0 - e3 + 32) >> 6));
            int sx = bx + c;
            if (sx < cw) {
                for (int r = 0; r < 4; r++) {
                    int sy = by + r;
                    if (sy < ch) out_uv[sy * uv_pitch + sx * 2 + is_v] = (uint8_t)res[r];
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
