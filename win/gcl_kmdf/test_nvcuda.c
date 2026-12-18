#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <math.h>

typedef int CUresult;
typedef int CUdevice;
typedef uint64_t CUdeviceptr;
typedef void *CUcontext, *CUmodule, *CUfunction;

extern CUresult cuInit(unsigned int);
extern CUresult cuDriverGetVersion(int *);
extern CUresult cuDeviceGetCount(int *);
extern CUresult cuDeviceGet(CUdevice *, int);
extern CUresult cuDeviceGetName(char *, int, CUdevice);
extern CUresult cuDeviceTotalMem_v2(size_t *, CUdevice);
extern CUresult cuCtxCreate_v2(CUcontext *, unsigned int, CUdevice);
extern CUresult cuMemAlloc_v2(CUdeviceptr *, size_t);
extern CUresult cuMemFree_v2(CUdeviceptr);
extern CUresult cuMemGetInfo_v2(size_t *, size_t *);
extern CUresult cuMemcpyHtoD_v2(CUdeviceptr, const void *, size_t);
extern CUresult cuMemcpyDtoH_v2(void *, CUdeviceptr, size_t);
extern CUresult cuMemsetD8_v2(CUdeviceptr, unsigned char, size_t);
extern CUresult cuModuleLoadData(CUmodule *, const void *);
extern CUresult cuModuleGetFunction(CUfunction *, CUmodule, const char *);
extern CUresult cuLaunchKernel(CUfunction, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, void *, void **, void **);
extern CUresult cuGetProcAddress_v2(const char *, void **, int, uint64_t, int *);

int main(void) {
    if (cuInit(0) != 0) return 1;
    int ver = 0, cnt = 0;
    cuDriverGetVersion(&ver);
    cuDeviceGetCount(&cnt);
    if (cnt < 1) return 2;

    CUdevice dev = 0;
    cuDeviceGet(&dev, 0);
    char name[128] = {0};
    size_t tot = 0, fre = 0, tot2 = 0;
    cuDeviceGetName(name, sizeof(name), dev);
    cuDeviceTotalMem_v2(&tot, dev);

    CUcontext ctx = NULL;
    if (cuCtxCreate_v2(&ctx, 0, dev) != 0) return 3;
    cuMemGetInfo_v2(&fre, &tot2);

    /* Load gcl_copy_u4_k cubin via cuModuleLoadData (pure CUDA Driver API) */
    FILE *f = fopen("E:\\gpu-compute-lab\\win\\gcl_kmdf\\gcl_copy_k.cubin", "rb");
    if (!f) return 4;
    fseek(f, 0, SEEK_END);
    size_t csz = (size_t)ftell(f);
    fseek(f, 0, SEEK_SET);
    uint8_t *cubin = (uint8_t *)malloc(csz);
    if (!cubin || fread(cubin, 1, csz, f) != csz) return 5;
    fclose(f);

    CUmodule mod = NULL;
    CUfunction fn = NULL;
    if (cuModuleLoadData(&mod, cubin) != 0) return 6;
    if (cuModuleGetFunction(&fn, mod, "_Z13gcl_copy_u4_kPK5uint4PS_j") != 0) return 7;

    const unsigned int nVec = 262144U; /* 4 MiB */
    const size_t sz = (size_t)nVec * 16ULL;
    CUdeviceptr d_src = 0, d_dst = 0;
    if (cuMemAlloc_v2(&d_src, sz) != 0 || cuMemAlloc_v2(&d_dst, sz) != 0) return 8;
    uint8_t *h = (uint8_t *)malloc(sz);
    if (!h) return 9;
    for (size_t i = 0; i < sz; i++) h[i] = (uint8_t)((i * 73 + 5) & 0xff);
    if (cuMemcpyHtoD_v2(d_src, h, sz) != 0) return 10;
    if (cuMemsetD8_v2(d_dst, 0, sz) != 0) return 11;

    void *params[] = { &d_src, &d_dst, (void *)&nVec };
    if (cuLaunchKernel(fn, 1024, 1, 1, 256, 1, 1, 0, NULL, params, NULL) != 0) return 12;

    memset(h, 0, sz);
    if (cuMemcpyDtoH_v2(h, d_dst, sz) != 0) return 13;
    for (size_t i = 0; i < sz; i++) {
        if (h[i] != (uint8_t)((i * 73 + 5) & 0xff)) return 14;
    }

    void *pfn = NULL;
    int st = -1;
    if (cuGetProcAddress_v2("cuLaunchKernel", &pfn, 12080, 0, &st) != 0 || !pfn || st != 0) return 15;

    cuMemFree_v2(d_src);
    cuMemFree_v2(d_dst);
    free(h);
    free(cubin);

    printf("WIN_NVCUDA_PASS ver=%d devs=%d dev='%s' vram_gb=%.1f free_gb=%.1f cubin_copy_err=0 getproc=OK\n",
           ver, cnt, name, (double)tot / (1024.0 * 1024.0 * 1024.0), (double)fre / (1024.0 * 1024.0 * 1024.0));
    return 0;
}
