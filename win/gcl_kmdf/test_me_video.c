#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>

typedef int CUresult;
typedef uint64_t CUdeviceptr;
typedef void *CUcontext;
typedef CUresult (*p_cuInit)(unsigned);
typedef CUresult (*p_cuCtxCreate)(CUcontext*, unsigned, int);
typedef CUresult (*p_cuMemcpyDtoH)(void*, CUdeviceptr, size_t);

#define NVENCAPI __stdcall
#define CUDAAPI __stdcall
typedef struct { uint32_t Data1; uint16_t Data2, Data3; uint8_t Data4[8]; } GCL_GUID;
static const GCL_GUID GUID_H264 = { 0x6bc82762, 0x4e63, 0x4ca4, { 0xaa,0x85,0x1e,0x50,0xf3,0x21,0xf6,0xbf } };

typedef int (NVENCAPI *p_NvEncodeAPICreateInstance)(void*);
typedef int (NVENCAPI *p_openEx)(void*, void**);
typedef int (NVENCAPI *p_init)(void*, void*);
typedef int (NVENCAPI *p_createIn)(void*, void*);
typedef int (NVENCAPI *p_lockIn)(void*, void*);
typedef int (NVENCAPI *p_unlockIn)(void*, void*);
typedef int (NVENCAPI *p_createBs)(void*, void*);
typedef int (NVENCAPI *p_encode)(void*, void*);
typedef int (NVENCAPI *p_lockBs)(void*, void*);
typedef int (NVENCAPI *p_unlockBs)(void*, void*);
typedef int (NVENCAPI *p_destroy)(void*);

typedef struct {
    unsigned long flags, payload_size;
    const unsigned char *payload;
    int64_t timestamp;
} PKT;
typedef struct {
    int codec;
    struct { unsigned int n, d; } fr;
    unsigned char prog, bdl, bdc, min_surf;
    unsigned int cw, ch;
    struct { int l, t, r, b; } da;
    int cf; unsigned int br;
    struct { int x, y; } dar;
    unsigned char vsd[4];
    unsigned int seqlen;
} VFMT;
typedef struct {
    int pw, ph, idx, fp, bf, sf;
    unsigned int bs_len; const unsigned char *bs;
    unsigned int n_slices; const unsigned int *offs;
    int ref_f, intra_f;
    unsigned int res[30]; uint8_t cs[1024];
} PICP;
typedef int (CUDAAPI *p_seq_cb)(void*, VFMT*);
typedef int (CUDAAPI *p_dec_cb)(void*, PICP*);
typedef int (CUDAAPI *p_disp_cb)(void*, void*);
typedef struct {
    int CodecType; unsigned int maxS, clk, errT, maxD;
    unsigned int bAnnexb : 1; unsigned int uRes : 31;
    unsigned int uRes1[4];
    void *pUserData;
    p_seq_cb pfnSeq; p_dec_cb pfnDec; p_disp_cb pfnDisp;
    void *res[10];
} PPARMS;
typedef struct {
    unsigned long w, h, ns; int ct, cf;
    unsigned long fl, bd, intra, mw, mh, r1;
    struct { short l, t, r, b; } da;
    int of, dm; unsigned long tw, th, nos;
    void *vl; struct { short l, t, r, b; } tr;
    unsigned long eh, ed, r2[3];
} DINFO;

typedef CUresult (CUDAAPI *p_cuvidCreateParser)(void**, PPARMS*);
typedef CUresult (CUDAAPI *p_cuvidParse)(void*, PKT*);
typedef CUresult (CUDAAPI *p_cuvidDestroyParser)(void*);
typedef CUresult (CUDAAPI *p_cuvidCreateDec)(void**, DINFO*);
typedef CUresult (CUDAAPI *p_cuvidDecPic)(void*, PICP*);
typedef CUresult (CUDAAPI *p_cuvidMap64)(void*, int, uint64_t*, unsigned int*, void*);
typedef CUresult (CUDAAPI *p_cuvidUnmap64)(void*, uint64_t);
typedef CUresult (CUDAAPI *p_cuvidDestroyDec)(void*);

static p_cuMemcpyDtoH g_d2h;
static p_cuvidCreateDec g_cdec;
static p_cuvidDecPic g_dpic;
static p_cuvidMap64 g_map64;
static p_cuvidUnmap64 g_unmap64;
static void *g_dec = NULL;
static uint8_t *g_ref_y[10];
static int g_W = 1920, g_H = 1080, g_dec_cnt = 0;
static double g_psnr_sum = 0, g_psnr_min = 999.0;

static int CUDAAPI on_seq(void *u, VFMT *f) {
    (void)u;
    DINFO di; memset(&di, 0, sizeof(di));
    di.w = f->cw; di.h = f->ch; di.tw = f->cw; di.th = f->ch; di.ns = 4; di.ct = 4; di.cf = 1;
    if (!g_dec) g_cdec(&g_dec, &di);
    return 4;
}
static int CUDAAPI on_dec(void *u, PICP *p) { (void)u; return g_dpic(g_dec, p) == 0 ? 1 : 0; }
static int CUDAAPI on_disp(void *u, void *di) {
    (void)u;
    if (!di || g_dec_cnt >= 10) return 1;
    int idx = *(int*)di;
    uint64_t va = 0; unsigned int pitch = 0;
    if (g_map64(g_dec, idx, &va, &pitch, NULL) == 0 && va) {
        uint8_t *buf = (uint8_t*)malloc((size_t)pitch * g_H);
        g_d2h(buf, va, (size_t)pitch * g_H);
        g_unmap64(g_dec, va);
        double mse = 0;
        const uint8_t *ref = g_ref_y[g_dec_cnt];
        for (int y = 0; y < g_H; y++)
            for (int x = 0; x < g_W; x++) {
                double d = (double)buf[y * pitch + x] - (double)ref[y * g_W + x];
                mse += d * d;
            }
        mse /= (double)g_W * g_H;
        double psnr = (mse < 1e-9) ? 99.0 : (10.0 * log10(255.0 * 255.0 / mse));
        g_psnr_sum += psnr;
        if (psnr < g_psnr_min) g_psnr_min = psnr;
        g_dec_cnt++;
        free(buf);
    }
    return 1;
}

static void gen_panning_nv12(uint8_t *y, uint8_t *uv, int w, int h, int frame) {
    int shift_x = frame * 6; /* 6 px/frame horizontal pan (hits P_L0_16x16 Motion Estimation!) */
    int shift_y = frame * 4; /* 4 px/frame vertical pan */
    for (int r = 0; r < h; r++) {
        for (int c = 0; c < w; c++) {
            int sx = (c - shift_x + 4096) & 255;
            int sy = (r - shift_y + 4096) & 255;
            int checker = (((sx >> 4) ^ (sy >> 4)) & 1) ? 190 : 60;
            int grad = (sx + sy) >> 3;
            int v = (checker + grad) & 255;
            if (v < 16) v = 16;
            if (v > 235) v = 235;
            y[r * w + c] = (uint8_t)v;
        }
    }
    for (int r = 0; r < h / 2; r++) {
        for (int c = 0; c < w / 2; c++) {
            int sx = (c * 2 - shift_x + 4096) & 255;
            int sy = (r * 2 - shift_y + 4096) & 255;
            uv[r * w + c * 2 + 0] = (uint8_t)(96 + (sx >> 2));
            uv[r * w + c * 2 + 1] = (uint8_t)(96 + (sy >> 2));
        }
    }
}

int main(void) {
    HMODULE cu = LoadLibraryA("nvcuda.dll");
    HMODULE enc = LoadLibraryA("nvEncodeAPI64.dll");
    HMODULE dec = LoadLibraryA("nvcuvid.dll");
    if (!cu || !enc || !dec) { printf("LOAD_FAIL\n"); return 1; }
    p_cuInit cuInit = (p_cuInit)GetProcAddress(cu, "cuInit");
    p_cuCtxCreate cuCtxCreate = (p_cuCtxCreate)GetProcAddress(cu, "cuCtxCreate_v2");
    g_d2h = (p_cuMemcpyDtoH)GetProcAddress(cu, "cuMemcpyDtoH_v2");
    cuInit(0);
    CUcontext ctx = NULL;
    cuCtxCreate(&ctx, 0, 0);

    void *fnList[64] = {0};
    p_NvEncodeAPICreateInstance createInst = (p_NvEncodeAPICreateInstance)GetProcAddress(enc, "NvEncodeAPICreateInstance");
    createInst(fnList);
    void **t = fnList + 1;
    p_openEx openEx = (p_openEx)t[29];
    p_init initEnc = (p_init)t[11];
    p_createIn createIn = (p_createIn)t[12];
    p_createBs createBs = (p_createBs)t[14];
    p_encode encPic = (p_encode)t[16];
    p_lockBs lockBs = (p_lockBs)t[17];
    p_unlockBs unlockBs = (p_unlockBs)t[18];
    p_lockIn lockIn = (p_lockIn)t[19];
    p_unlockIn unlockIn = (p_unlockIn)t[20];
    p_destroy destroyEnc = (p_destroy)t[27];

    uint8_t openP[64] = {0};
    *(uint32_t*)(openP + 0x04) = 1;
    *(void**)(openP + 0x08) = ctx;
    void *encoder = NULL;
    if (openEx(openP, &encoder) != 0) { printf("OPEN_ENC_FAIL\n"); return 2; }

    uint8_t cfg[512] = {0};
    *(uint32_t*)(cfg + 0x14) = 10; /* gopLength = 10 */
    *(uint32_t*)(cfg + 0x24) = 0;  /* CONSTQP */
    *(uint32_t*)(cfg + 0x30) = 24; /* constQP = 24 */
    uint8_t ip[256] = {0};
    memcpy(ip + 0x04, &GUID_H264, 16);
    *(uint32_t*)(ip + 0x24) = g_W;
    *(uint32_t*)(ip + 0x28) = g_H;
    *(uint32_t*)(ip + 0x34) = 30;
    *(uint32_t*)(ip + 0x38) = 1;
    *(void**)(ip + 0x58) = cfg;
    if (initEnc(encoder, ip) != 0) { printf("INIT_ENC_FAIL\n"); return 3; }

    uint8_t cin[64] = {0};
    *(uint32_t*)(cin + 0x04) = g_W; *(uint32_t*)(cin + 0x08) = g_H; *(uint32_t*)(cin + 0x10) = 1; /* NV12 */
    createIn(encoder, cin);
    void *inBuf = *(void**)(cin + 0x18);

    uint8_t cbs[64] = {0};
    createBs(encoder, cbs);
    void *bsBuf = *(void**)(cbs + 0x10);

    p_cuvidCreateParser cpar = (p_cuvidCreateParser)GetProcAddress(dec, "cuvidCreateVideoParser");
    p_cuvidParse pdata = (p_cuvidParse)GetProcAddress(dec, "cuvidParseVideoData");
    p_cuvidDestroyParser dpar = (p_cuvidDestroyParser)GetProcAddress(dec, "cuvidDestroyVideoParser");
    g_cdec = (p_cuvidCreateDec)GetProcAddress(dec, "cuvidCreateDecoder");
    g_dpic = (p_cuvidDecPic)GetProcAddress(dec, "cuvidDecodePicture");
    g_map64 = (p_cuvidMap64)GetProcAddress(dec, "cuvidMapVideoFrame64");
    g_unmap64 = (p_cuvidUnmap64)GetProcAddress(dec, "cuvidUnmapVideoFrame64");
    p_cuvidDestroyDec ddec = (p_cuvidDestroyDec)GetProcAddress(dec, "cuvidDestroyDecoder");

    PPARMS pp; memset(&pp, 0, sizeof(pp));
    pp.CodecType = 4; pp.maxS = 4; pp.bAnnexb = 1;
    pp.pfnSeq = on_seq; pp.pfnDec = on_dec; pp.pfnDisp = on_disp;
    void *parser = NULL;
    cpar(&parser, &pp);

    FILE *fp = fopen("pan_1080p.h264", "wb");
    size_t idr_sz = 0, p_sum = 0;
    LARGE_INTEGER f, t0, t1;
    QueryPerformanceFrequency(&f);
    double enc_ms = 0, dec_ms = 0;

    for (int fr = 0; fr < 10; fr++) {
        uint8_t li[64] = {0};
        *(void**)(li + 0x08) = inBuf;
        lockIn(encoder, li);
        uint8_t *nv = *(uint8_t**)(li + 0x10);
        gen_panning_nv12(nv, nv + (size_t)g_W * g_H, g_W, g_H, fr);
        g_ref_y[fr] = (uint8_t*)malloc((size_t)g_W * g_H);
        memcpy(g_ref_y[fr], nv, (size_t)g_W * g_H);
        unlockIn(encoder, inBuf);

        uint8_t ep[256] = {0};
        *(uint32_t*)(ep + 0x04) = g_W; *(uint32_t*)(ep + 0x08) = g_H; *(uint32_t*)(ep + 0x0c) = g_W;
        *(uint32_t*)(ep + 0x14) = (uint32_t)fr;
        *(void**)(ep + 0x28) = inBuf; *(void**)(ep + 0x30) = bsBuf;
        *(uint32_t*)(ep + 0x40) = 1; /* NV12 */

        QueryPerformanceCounter(&t0);
        encPic(encoder, ep);
        QueryPerformanceCounter(&t1);
        enc_ms += (double)(t1.QuadPart - t0.QuadPart) * 1000.0 / (double)f.QuadPart;

        uint8_t lb[128] = {0};
        *(void**)(lb + 0x08) = bsBuf;
        lockBs(encoder, lb);
        uint32_t bsz = *(uint32_t*)(lb + 0x24);
        uint8_t *bptr = *(uint8_t**)(lb + 0x38);
        if (fp) fwrite(bptr, 1, bsz, fp);
        if (fr == 0) idr_sz = bsz; else p_sum += bsz;

        PKT pkt = {0};
        pkt.payload = bptr; pkt.payload_size = bsz; pkt.timestamp = fr;
        QueryPerformanceCounter(&t0);
        pdata(parser, &pkt);
        QueryPerformanceCounter(&t1);
        dec_ms += (double)(t1.QuadPart - t0.QuadPart) * 1000.0 / (double)f.QuadPart;
        unlockBs(encoder, bsBuf);
    }
    if (fp) fclose(fp);

    double p_avg = (double)p_sum / 9.0;
    printf("PAN_ME_1080P frames=10 decoded=%d idr=%zuB p_avg=%.0fB savings=%.2fx enc_fps=%.1f dec_fps=%.1f psnr_avg=%.2fdB psnr_min=%.2fdB\n",
           g_dec_cnt, idr_sz, p_avg, (double)idr_sz / (p_avg > 1 ? p_avg : 1),
           10000.0 / enc_ms, 10000.0 / dec_ms, g_psnr_sum / (g_dec_cnt ? g_dec_cnt : 1), g_psnr_min);
    dpar(parser);
    if (g_dec) ddec(g_dec);
    destroyEnc(encoder);
    for (int i = 0; i < 10; i++) free(g_ref_y[i]);
    return (g_dec_cnt == 10 && g_psnr_min > 32.0) ? 0 : 4;
}
