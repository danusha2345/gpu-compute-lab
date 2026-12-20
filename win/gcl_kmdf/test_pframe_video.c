#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>

typedef int (*pfn_cuInit)(unsigned);
typedef int (*pfn_cuDeviceGet)(int *, int);
typedef int (*pfn_cuCtxCreate)(void **, unsigned, int);
typedef int (*pfn_cuMemcpyDtoH)(void *, uint64_t, size_t);

typedef int (__stdcall *pfn_nvEncCreateInst)(void *);
typedef int (__stdcall *pfn_nvEncOpenEx)(void *, void **);
typedef int (__stdcall *pfn_nvEncInit)(void *, void *);
typedef int (__stdcall *pfn_nvEncCreateIn)(void *, void *);
typedef int (__stdcall *pfn_nvEncCreateBs)(void *, void *);
typedef int (__stdcall *pfn_nvEncLockIn)(void *, void *);
typedef int (__stdcall *pfn_nvEncUnlockIn)(void *, void *);
typedef int (__stdcall *pfn_nvEncEncode)(void *, void *);
typedef int (__stdcall *pfn_nvEncLockBs)(void *, void *);
typedef int (__stdcall *pfn_nvEncUnlockBs)(void *, void *);
typedef int (__stdcall *pfn_nvEncDestroyIn)(void *, void *);
typedef int (__stdcall *pfn_nvEncDestroyBs)(void *, void *);
typedef int (__stdcall *pfn_nvEncDestroy)(void *);

typedef int (__stdcall *pfn_cuvidCreateParser)(void **, void *);
typedef int (__stdcall *pfn_cuvidParse)(void *, void *);
typedef int (__stdcall *pfn_cuvidDestroyParser)(void *);
typedef int (__stdcall *pfn_cuvidCreateDec)(void **, void *);
typedef int (__stdcall *pfn_cuvidDecode)(void *, void *);
typedef int (__stdcall *pfn_cuvidDestroyDec)(void *);
typedef int (__stdcall *pfn_cuvidMap64)(void *, int, uint64_t *, unsigned int *, void *);
typedef int (__stdcall *pfn_cuvidUnmap64)(void *, uint64_t);

static pfn_cuvidCreateDec g_cuvidCreateDec;
static pfn_cuvidDecode g_cuvidDecode;
static pfn_cuvidMap64 g_cuvidMap64;
static pfn_cuvidUnmap64 g_cuvidUnmap64;
static pfn_cuMemcpyDtoH g_d2h;

typedef struct {
    void *dec;
    int w, h;
    int decoded_cnt;
    uint8_t *last_y;
    uint8_t *last_uv;
} dec_ctx_t;

static int __stdcall on_seq(void *ud, void *fmt_p) {
    dec_ctx_t *c = (dec_ctx_t *)ud;
    (void)fmt_p;
    if (!c->dec) {
        uint8_t ci[256] = {0};
        *(unsigned long *)(ci + 0) = (unsigned long)c->w;
        *(unsigned long *)(ci + 4) = (unsigned long)c->h;
        *(unsigned long *)(ci + 8) = 8;
        *(int *)(ci + 12) = 4; /* H264 */
        *(int *)(ci + 16) = 1; /* 420 */
        g_cuvidCreateDec(&c->dec, ci);
    }
    return 8;
}
static int __stdcall on_dec(void *ud, void *pp) {
    dec_ctx_t *c = (dec_ctx_t *)ud;
    if (c->dec) g_cuvidDecode(c->dec, pp);
    return 1;
}
static int __stdcall on_disp(void *ud, void *di) {
    dec_ctx_t *c = (dec_ctx_t *)ud;
    if (!di || !c->dec) return 1;
    int pic_idx = *(int *)di;
    uint64_t devp = 0; unsigned int pitch = 0;
    if (g_cuvidMap64(c->dec, pic_idx, &devp, &pitch, NULL) == 0 && devp) {
        uint8_t *tmp = (uint8_t *)malloc((size_t)pitch * c->h * 3 / 2);
        if (tmp) {
            g_d2h(tmp, devp, (size_t)pitch * c->h * 3 / 2);
            for (int y = 0; y < c->h; y++) memcpy(c->last_y + (size_t)y * c->w, tmp + (size_t)y * pitch, c->w);
            for (int y = 0; y < c->h / 2; y++) memcpy(c->last_uv + (size_t)y * c->w, tmp + (size_t)pitch * c->h + (size_t)y * pitch, c->w);
            free(tmp);
        }
        g_cuvidUnmap64(c->dec, devp);
    }
    c->decoded_cnt++;
    return 1;
}

static void fill_frame(uint8_t *y, uint8_t *uv, int w, int h, int f) {
    /* Static gradient background + moving 192x192 box (88% static MBs -> tests real P_Skip + I_16x16!) */
    for (int r = 0; r < h; r++) {
        for (int c = 0; c < w; c++) {
            int val = 32 + ((c * 140) / w) + ((r * 60) / h);
            int bx = 128 + f * 32, by = 128 + f * 16;
            if (c >= bx && c < bx + 192 && r >= by && r < by + 192) val = 220;
            y[r * w + c] = (uint8_t)val;
        }
    }
    for (int r = 0; r < h / 2; r++) {
        for (int c = 0; c < w / 2; c++) {
            uv[r * w + c * 2]     = (uint8_t)(96 + (c * 64) / (w / 2));
            uv[r * w + c * 2 + 1] = (uint8_t)(160 - (r * 64) / (h / 2));
        }
    }
}

int main(void) {
    HMODULE hcu = LoadLibraryA("nvcuda.dll");
    HMODULE henc = LoadLibraryA("nvEncodeAPI64.dll");
    HMODULE hdec = LoadLibraryA("nvcuvid.dll");
    if (!hcu || !henc || !hdec) { printf("LOAD_FAIL\n"); return 1; }
    ((pfn_cuInit)GetProcAddress(hcu, "cuInit"))(0);
    int dev = 0; ((pfn_cuDeviceGet)GetProcAddress(hcu, "cuDeviceGet"))(&dev, 0);
    void *ctx = NULL; ((pfn_cuCtxCreate)GetProcAddress(hcu, "cuCtxCreate_v2"))(&ctx, 0, dev);
    g_d2h = (pfn_cuMemcpyDtoH)GetProcAddress(hcu, "cuMemcpyDtoH_v2");

    uint8_t fl[512] = {0};
    ((pfn_nvEncCreateInst)GetProcAddress(henc, "NvEncodeAPICreateInstance"))(fl);
    void **t = (void **)(fl + 8);
    uint8_t op[64] = {0}; *(uint32_t *)(op + 4) = 1; *(void **)(op + 8) = ctx;
    void *enc = NULL;
    if (((pfn_nvEncOpenEx)t[29])(op, &enc) != 0) { printf("OPEN_FAIL\n"); return 2; }

    int W = 1920, H = 1080;
    uint8_t cfg[256] = {0};
    *(uint32_t *)(cfg + 0x14) = 10; /* gopLength = 10 -> 1 IDR + 9 P-frames! */
    *(uint32_t *)(cfg + 0x24) = 0;  /* CONSTQP */
    *(uint32_t *)(cfg + 0x30) = 24; /* QP=24 */

    uint8_t ip[256] = {0};
    *(uint32_t *)(ip + 0x24) = W; *(uint32_t *)(ip + 0x28) = H;
    *(uint32_t *)(ip + 0x34) = 30; *(uint32_t *)(ip + 0x38) = 1;
    *(void **)(ip + 0x58) = cfg;
    if (((pfn_nvEncInit)t[11])(enc, ip) != 0) { printf("INIT_FAIL\n"); return 3; }

    uint8_t cin[64] = {0}; *(uint32_t *)(cin + 4) = W; *(uint32_t *)(cin + 8) = H; *(uint32_t *)(cin + 16) = 1;
    ((pfn_nvEncCreateIn)t[12])(enc, cin); void *inBuf = *(void **)(cin + 0x18);
    uint8_t cbs[64] = {0}; ((pfn_nvEncCreateBs)t[14])(enc, cbs); void *bsBuf = *(void **)(cbs + 0x10);

    g_cuvidCreateDec = (pfn_cuvidCreateDec)GetProcAddress(hdec, "cuvidCreateDecoder");
    g_cuvidDecode    = (pfn_cuvidDecode)GetProcAddress(hdec, "cuvidDecodePicture");
    g_cuvidMap64     = (pfn_cuvidMap64)GetProcAddress(hdec, "cuvidMapVideoFrame64");
    g_cuvidUnmap64   = (pfn_cuvidUnmap64)GetProcAddress(hdec, "cuvidUnmapVideoFrame64");
    dec_ctx_t dctx = { NULL, W, H, 0, (uint8_t *)malloc((size_t)W * H), (uint8_t *)malloc((size_t)W * H / 2) };
    struct {
        int codec; unsigned maxs, clk, err, delay, flags; unsigned r1[4];
        void *ud; void *cb_seq, *cb_dec, *cb_disp; void *r2[10];
    } pp = { 4, 8, 10000000, 0, 0, 1, {0}, &dctx, (void *)on_seq, (void *)on_dec, (void *)on_disp, {0} };
    void *parser = NULL;
    ((pfn_cuvidCreateParser)GetProcAddress(hdec, "cuvidCreateVideoParser"))(&parser, &pp);

    uint8_t *ref_y = (uint8_t *)malloc((size_t)W * H);
    uint8_t *ref_uv = (uint8_t *)malloc((size_t)W * H / 2);
    size_t idr_bytes = 0, p_bytes_sum = 0; int p_cnt = 0;
    double psnr_min = 999.0, psnr_sum = 0.0;
    LARGE_INTEGER fq, t0, t1; QueryPerformanceFrequency(&fq);
    double enc_ms = 0.0, dec_ms = 0.0;

    int N = 10;
    for (int f = 0; f < N; f++) {
        fill_frame(ref_y, ref_uv, W, H, f);
        uint8_t lk[64] = {0}; *(void **)(lk + 8) = inBuf;
        ((pfn_nvEncLockIn)t[19])(enc, lk);
        uint8_t *dst = *(uint8_t **)(lk + 0x10);
        memcpy(dst, ref_y, (size_t)W * H);
        memcpy(dst + (size_t)W * H, ref_uv, (size_t)W * H / 2);
        ((pfn_nvEncUnlockIn)t[20])(enc, inBuf);

        uint8_t ep[128] = {0};
        *(uint32_t *)(ep + 4) = W; *(uint32_t *)(ep + 8) = H; *(uint32_t *)(ep + 12) = W;
        *(uint32_t *)(ep + 0x14) = f;
        *(void **)(ep + 0x28) = inBuf; *(void **)(ep + 0x30) = bsBuf; *(uint32_t *)(ep + 0x40) = 1;
        QueryPerformanceCounter(&t0);
        ((pfn_nvEncEncode)t[16])(enc, ep);
        QueryPerformanceCounter(&t1);
        enc_ms += (double)(t1.QuadPart - t0.QuadPart) * 1000.0 / (double)fq.QuadPart;

        uint8_t lbs[128] = {0}; *(void **)(lbs + 8) = bsBuf;
        ((pfn_nvEncLockBs)t[17])(enc, lbs);
        uint32_t bsz = *(uint32_t *)(lbs + 0x24);
        const uint8_t *bptr = *(const uint8_t **)(lbs + 0x38);
        uint32_t ptype = *(uint32_t *)(lbs + 0x40);
        if (ptype == 3) idr_bytes = bsz; else { p_bytes_sum += bsz; p_cnt++; }

        struct { unsigned long flags, sz; const unsigned char *p; int64_t ts; } pkt = { 0, bsz, bptr, f };
        QueryPerformanceCounter(&t0);
        ((pfn_cuvidParse)GetProcAddress(hdec, "cuvidParseVideoData"))(parser, &pkt);
        QueryPerformanceCounter(&t1);
        dec_ms += (double)(t1.QuadPart - t0.QuadPart) * 1000.0 / (double)fq.QuadPart;
        ((pfn_nvEncUnlockBs)t[18])(enc, bsBuf);

        double mse = 0.0;
        for (int k = 0; k < W * H; k++) { double d = (double)ref_y[k] - (double)dctx.last_y[k]; mse += d * d; }
        mse /= (double)(W * H);
        double psnr = (mse > 1e-9) ? (10.0 * log10(255.0 * 255.0 / mse)) : 99.0;
        if (psnr < psnr_min) psnr_min = psnr;
        psnr_sum += psnr;
    }
    double p_avg = p_cnt ? ((double)p_bytes_sum / (double)p_cnt) : 0.0;
    double ratio = (p_avg > 0.0) ? ((double)idr_bytes / p_avg) : 0.0;
    printf("PFRAME_1080P frames=%d decoded=%d idr=%zuB p_avg=%.0fB savings=%.2fx enc_fps=%.1f dec_fps=%.1f psnr_avg=%.2fdB psnr_min=%.2fdB\n",
           N, dctx.decoded_cnt, idr_bytes, p_avg, ratio,
           (double)N * 1000.0 / enc_ms, (double)N * 1000.0 / dec_ms,
           psnr_sum / (double)N, psnr_min);

    ((pfn_cuvidDestroyParser)GetProcAddress(hdec, "cuvidDestroyVideoParser"))(parser);
    if (dctx.dec) ((pfn_cuvidDestroyDec)GetProcAddress(hdec, "cuvidDestroyDecoder"))(dctx.dec);
    ((pfn_nvEncDestroyIn)t[13])(enc, inBuf);
    ((pfn_nvEncDestroyBs)t[15])(enc, bsBuf);
    ((pfn_nvEncDestroy)t[27])(enc);
    free(dctx.last_y); free(dctx.last_uv); free(ref_y); free(ref_uv);
    return (dctx.decoded_cnt == N && p_cnt == N - 1 && ratio > 3.0 && psnr_min > 38.0) ? 0 : 4;
}
