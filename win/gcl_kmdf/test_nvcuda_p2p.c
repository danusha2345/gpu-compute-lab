#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef int CUresult;
typedef int CUdevice;
typedef uint64_t CUdeviceptr;
typedef void *CUcontext;

extern CUresult cuInit(unsigned int);
extern CUresult cuDeviceGetCount(int *);
extern CUresult cuDevicePrimaryCtxRetain(CUcontext *, CUdevice);
extern CUresult cuCtxSetCurrent(CUcontext);
extern CUresult cuDeviceCanAccessPeer(int *, CUdevice, CUdevice);
extern CUresult cuDeviceGetP2PAttribute(int *, int, CUdevice, CUdevice);
extern CUresult cuMemAlloc_v2(CUdeviceptr *, size_t);
extern CUresult cuMemFree_v2(CUdeviceptr);
extern CUresult cuMemcpyHtoD_v2(CUdeviceptr, const void *, size_t);
extern CUresult cuMemcpyDtoH_v2(void *, CUdeviceptr, size_t);
extern CUresult cuMemcpyPeer(CUdeviceptr, CUcontext, CUdeviceptr, CUcontext, size_t);

int main(void) {
    if (cuInit(0) != 0) { printf("P2P_FAIL init\n"); return 1; }
    int n = 0;
    cuDeviceGetCount(&n);
    if (n < 2) { printf("P2P_SKIP devs=%d\n", n); return 0; }
    CUcontext c0 = NULL, c1 = NULL;
    cuDevicePrimaryCtxRetain(&c0, 0);
    cuDevicePrimaryCtxRetain(&c1, 1);
    int can = 0, rank = -1, acc = 0, atom = 0;
    cuDeviceCanAccessPeer(&can, 0, 1);
    cuDeviceGetP2PAttribute(&rank, 1, 0, 1);
    cuDeviceGetP2PAttribute(&acc, 2, 0, 1);
    cuDeviceGetP2PAttribute(&atom, 3, 0, 1);

    const size_t sz = 128ULL << 20;
    uint8_t *h_src = (uint8_t *)_aligned_malloc(sz, 4096);
    uint8_t *h_dst = (uint8_t *)_aligned_malloc(sz, 4096);
    for (size_t i = 0; i < sz; i += 4) *(uint32_t *)(h_src + i) = (uint32_t)(i * 2654435761u ^ 0xA55A1234u);
    memset(h_dst, 0, sz);

    CUdeviceptr d0 = 0, d1 = 0;
    cuCtxSetCurrent(c0);
    if (cuMemAlloc_v2(&d0, sz) != 0) { printf("P2P_FAIL alloc0\n"); return 2; }
    cuCtxSetCurrent(c1);
    if (cuMemAlloc_v2(&d1, sz) != 0) { printf("P2P_FAIL alloc1\n"); return 3; }

    cuCtxSetCurrent(c0);
    cuMemcpyHtoD_v2(d0, h_src, sz);
    /* Warmup */
    cuMemcpyPeer(d1, c1, d0, c0, sz);

    LARGE_INTEGER fq, t0, t1;
    QueryPerformanceFrequency(&fq);
    QueryPerformanceCounter(&t0);
    CUresult r = cuMemcpyPeer(d1, c1, d0, c0, sz);
    QueryPerformanceCounter(&t1);
    double ms = (double)(t1.QuadPart - t0.QuadPart) * 1000.0 / (double)fq.QuadPart;
    double gbs = ((double)sz / (1024.0 * 1024.0 * 1024.0)) / (ms / 1000.0);

    cuCtxSetCurrent(c1);
    cuMemcpyDtoH_v2(h_dst, d1, sz);
    int err = 0;
    for (size_t i = 0; i < sz; i += 4) {
        uint32_t g = *(uint32_t *)(h_dst + i), e = *(uint32_t *)(h_src + i);
        if (g != e) {
            if (!err) printf("P2P_MISMATCH off=0x%zx got=0x%08x exp=0x%08x\n", i, g, e);
            err++;
            if (err >= 4) break;
        }
    }
    printf("NVCUDA_P2P devs=%d can=%d rank=%d acc=%d atom=%d rc=%d 128MiB=%.3f_ms bw=%.2f_GB/s err=%d\n",
           n, can, rank, acc, atom, r, ms, gbs, err);
    cuMemFree_v2(d1);
    cuMemFree_v2(d0);
    _aligned_free(h_dst);
    _aligned_free(h_src);
    return (r == 0 && err == 0) ? 0 : 4;
}
