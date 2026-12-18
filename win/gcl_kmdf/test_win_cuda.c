#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>
#include <windows.h>
#include "gcl6_uapi.h"

typedef int cudaError_t;
struct cudaDeviceProp_min {
    char name[256]; char uuid[16]; char luid[8]; unsigned int luidMask;
    size_t totalGlobalMem; size_t sharedMemPerBlock; int regsPerBlock; int warpSize;
    size_t memPitch; int maxThreadsPerBlock; int maxThreadsDim[3]; int maxGridSize[3];
    int clockRate; size_t totalConstMem; int major; int minor; uint8_t pad[768];
};

__declspec(dllimport) cudaError_t cudaGetDeviceCount(int *count);
__declspec(dllimport) cudaError_t cudaGetDeviceProperties(struct cudaDeviceProp_min *prop, int dev);
__declspec(dllimport) cudaError_t cudaMemGetInfo(size_t *freeB, size_t *totalB);
__declspec(dllimport) cudaError_t cudaMalloc(void **devPtr, size_t size);
__declspec(dllimport) cudaError_t cudaFree(void *devPtr);
__declspec(dllimport) cudaError_t cudaMallocHost(void **ptr, size_t size);
__declspec(dllimport) cudaError_t cudaFreeHost(void *ptr);
__declspec(dllimport) cudaError_t cudaMemcpy(void *dst, const void *src, size_t count, int kind);
__declspec(dllimport) cudaError_t cudaDeviceSynchronize(void);

static double now_s(void) {
    LARGE_INTEGER f, t;
    QueryPerformanceFrequency(&f);
    QueryPerformanceCounter(&t);
    return (double)t.QuadPart / (double)f.QuadPart;
}

int main(void) {
    int cnt = 0;
    if (cudaGetDeviceCount(&cnt) != 0 || cnt < 1) return 1;
    struct cudaDeviceProp_min prop;
    if (cudaGetDeviceProperties(&prop, 0) != 0) return 2;
    size_t fre = 0, tot = 0;
    cudaMemGetInfo(&fre, &tot);

    size_t sz = 64ULL << 20;
    void *d_buf = NULL, *h_pin = NULL;
    if (cudaMalloc(&d_buf, sz) != 0) return 3;
    if (cudaMallocHost(&h_pin, sz) != 0) return 4;
    memset(h_pin, 0x5a, sz);

    // Benchmark 64 MB H2D/D2H via 4 MB common-buffer staging IOCTLs
    cudaMemcpy(d_buf, h_pin, sz, 1);
    double t0 = now_s();
    for (int i = 0; i < 8; i++) cudaMemcpy(d_buf, h_pin, sz, 1);
    double t1 = now_s();
    double h2d_gbs = ((double)sz * 8.0) / ((t1 - t0) * 1e9);

    t0 = now_s();
    for (int i = 0; i < 8; i++) cudaMemcpy(h_pin, d_buf, sz, 2);
    t1 = now_s();
    double d2h_gbs = ((double)sz * 8.0) / ((t1 - t0) * 1e9);

    cudaDeviceSynchronize();
    cudaFreeHost(h_pin);
    cudaFree(d_buf);

    // Benchmark 1000x 64-kernel IOCTL_GCL6_LAUNCH_BATCH
    HANDLE h = CreateFileA("\\\\.\\GclKmdf", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    GCL6_LAUNCH_BATCH batch;
    memset(&batch, 0, sizeof(batch));
    batch.magic = GCL6_MAGIC;
    batch.count = 64;
    batch.pad = GCL6_LAUNCH_BATCH_SYNC;
    DWORD ret = 0;
    t0 = now_s();
    for (int i = 0; i < 1000; i++) {
        if (!DeviceIoControl(h, IOCTL_GCL6_LAUNCH_BATCH, &batch, sizeof(batch), &batch, sizeof(batch), &ret, NULL)) return 5;
    }
    t1 = now_s();
    double us_per_k = ((t1 - t0) * 1e6) / (1000.0 * 64.0);
    CloseHandle(h);

    printf("WIN_CUDART_PASS dev='%s' sm=%d.%d vram_gb=%.1f h2d_stg=%.1f GB/s d2h_stg=%.1f GB/s batch64=%.3f us/k\n",
           prop.name, prop.major, prop.minor, (double)tot / (1024.0 * 1024.0 * 1024.0),
           h2d_gbs, d2h_gbs, us_per_k);
    return 0;
}
