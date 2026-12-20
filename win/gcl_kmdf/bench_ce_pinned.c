#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef int CUresult;
typedef uint64_t CUdeviceptr;
typedef void *CUcontext;
typedef CUresult (*p_cuInit)(unsigned);
typedef CUresult (*p_cuCtxCreate)(CUcontext*, unsigned, int);
typedef CUresult (*p_cuMemAlloc)(CUdeviceptr*, size_t);
typedef CUresult (*p_cuMemFree)(CUdeviceptr);
typedef CUresult (*p_cuMemAllocHost)(void**, size_t);
typedef CUresult (*p_cuMemFreeHost)(void*);
typedef CUresult (*p_cuMemcpyHtoDAsync)(CUdeviceptr, const void*, size_t, void*);
typedef CUresult (*p_cuMemcpyDtoHAsync)(void*, CUdeviceptr, size_t, void*);
typedef CUresult (*p_cuMemcpyDtoD)(CUdeviceptr, CUdeviceptr, size_t);
typedef CUresult (*p_cuCtxSync)(void);

static double qpc_ms(LARGE_INTEGER a, LARGE_INTEGER b, LARGE_INTEGER f) {
    return (double)(b.QuadPart - a.QuadPart) * 1000.0 / (double)f.QuadPart;
}

int main(void) {
    HMODULE cu = LoadLibraryA("nvcuda.dll");
    if (!cu) { printf("NO_NVCUDA\n"); return 1; }
    p_cuInit cuInit = (p_cuInit)GetProcAddress(cu, "cuInit");
    p_cuCtxCreate cuCtxCreate = (p_cuCtxCreate)GetProcAddress(cu, "cuCtxCreate_v2");
    p_cuMemAlloc cuMemAlloc = (p_cuMemAlloc)GetProcAddress(cu, "cuMemAlloc_v2");
    p_cuMemFree cuMemFree = (p_cuMemFree)GetProcAddress(cu, "cuMemFree_v2");
    p_cuMemAllocHost cuMemAllocHost = (p_cuMemAllocHost)GetProcAddress(cu, "cuMemAllocHost_v2");
    p_cuMemFreeHost cuMemFreeHost = (p_cuMemFreeHost)GetProcAddress(cu, "cuMemFreeHost");
    p_cuMemcpyHtoDAsync h2dA = (p_cuMemcpyHtoDAsync)GetProcAddress(cu, "cuMemcpyHtoDAsync_v2");
    p_cuMemcpyDtoHAsync d2hA = (p_cuMemcpyDtoHAsync)GetProcAddress(cu, "cuMemcpyDtoHAsync_v2");
    p_cuMemcpyDtoD d2d = (p_cuMemcpyDtoD)GetProcAddress(cu, "cuMemcpyDtoD_v2");
    p_cuCtxSync sync = (p_cuCtxSync)GetProcAddress(cu, "cuCtxSynchronize");

    cuInit(0);
    CUcontext ctx = NULL;
    cuCtxCreate(&ctx, 0, 0);

    size_t sz = 64ULL << 20;
    CUdeviceptr d0 = 0, d1 = 0;
    void *hp = NULL;
    cuMemAlloc(&d0, sz);
    cuMemAlloc(&d1, sz);
    cuMemAllocHost(&hp, sz);
    memset(hp, 0x5A, sz);
    for (size_t i = 0; i < sz; i += 4096) ((uint8_t*)hp)[i] = (uint8_t)(i >> 12);

    LARGE_INTEGER f, t0, t1;
    QueryPerformanceFrequency(&f);

    h2dA(d0, hp, sz, NULL); sync();
    d2d(d1, d0, sz); sync();
    memset(hp, 0, sz);
    d2hA(hp, d1, sz, NULL); sync();
    int errs = 0;
    for (size_t i = 0; i < sz; i += 4096) if (((uint8_t*)hp)[i] != (uint8_t)(i >> 12)) errs++;

    uint8_t uin[17] = "HelloGCLCopyEng!", uout[17] = {0};
    CUdeviceptr du0 = 0, du1 = 0;
    cuMemAlloc(&du0, 4096); cuMemAlloc(&du1, 4096);
    h2dA(du0 + 3, uin, 13, NULL); sync();
    d2d(du1 + 5, du0 + 3, 13); sync();
    d2hA(uout, du1 + 5, 13, NULL); sync();
    int uerr = memcmp(uin, uout, 13) != 0;

    int iters = 20;
    QueryPerformanceCounter(&t0);
    for (int i = 0; i < iters; i++) h2dA(d0, hp, sz, NULL);
    sync();
    QueryPerformanceCounter(&t1);
    double h2d_gbs = ((double)sz * iters / 1e9) / (qpc_ms(t0, t1, f) / 1000.0);

    QueryPerformanceCounter(&t0);
    for (int i = 0; i < iters; i++) d2hA(hp, d0, sz, NULL);
    sync();
    QueryPerformanceCounter(&t1);
    double d2h_gbs = ((double)sz * iters / 1e9) / (qpc_ms(t0, t1, f) / 1000.0);

    size_t sz256 = 256ULL << 20;
    CUdeviceptr v0 = 0, v1 = 0;
    cuMemAlloc(&v0, sz256); cuMemAlloc(&v1, sz256);
    d2d(v1, v0, sz256); sync();
    QueryPerformanceCounter(&t0);
    for (int i = 0; i < 10; i++) d2d(v1, v0, sz256);
    sync();
    QueryPerformanceCounter(&t1);
    double d2d_gbs = (2.0 * (double)sz256 * 10 / 1e9) / (qpc_ms(t0, t1, f) / 1000.0);

    printf("CE_BENCH pinned_h2d64=%.2f_GB/s pinned_d2h64=%.2f_GB/s vram_d2d256=%.2f_GB/s errs=%d unaligned13_err=%d\n",
           h2d_gbs, d2h_gbs, d2d_gbs, errs, uerr);
    cuMemFree(v0); cuMemFree(v1); cuMemFree(du0); cuMemFree(du1);
    cuMemFree(d0); cuMemFree(d1); cuMemFreeHost(hp);
    return (errs || uerr) ? 2 : 0;
}
