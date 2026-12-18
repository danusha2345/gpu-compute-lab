#include <windows.h>
#include <stdio.h>
#include <stdint.h>

typedef int CUresult;
typedef int CUdevice;
typedef uint64_t CUdeviceptr;
typedef void *CUcontext;
typedef void *CUmodule;
typedef void *CUfunction;
typedef void *CUstream;
typedef void *CUmemoryPool;
typedef void *CUgraph;
typedef void *CUgraphExec;

int main(void) {
    HMODULE h = LoadLibraryA("E:\\gpu-compute-lab\\win\\gcl_kmdf\\nvcuda.dll");
    if (!h) { printf("FAIL LoadLibrary\n"); return 1; }

    CUresult (*cuInit)(unsigned int) = (void *)GetProcAddress(h, "cuInit");
    CUresult (*cuDeviceGet)(CUdevice *, int) = (void *)GetProcAddress(h, "cuDeviceGet");
    CUresult (*cuCtxCreate)(CUcontext *, unsigned int, CUdevice) = (void *)GetProcAddress(h, "cuCtxCreate_v2");
    CUresult (*cuDeviceGetDefaultMemPool)(CUmemoryPool *, CUdevice) = (void *)GetProcAddress(h, "cuDeviceGetDefaultMemPool");
    CUresult (*cuMemPoolSetAttribute)(CUmemoryPool, int, void *) = (void *)GetProcAddress(h, "cuMemPoolSetAttribute");
    CUresult (*cuMemPoolGetAttribute)(CUmemoryPool, int, void *) = (void *)GetProcAddress(h, "cuMemPoolGetAttribute");
    CUresult (*cuMemAllocAsync)(CUdeviceptr *, size_t, CUstream) = (void *)GetProcAddress(h, "cuMemAllocAsync");
    CUresult (*cuMemFreeAsync)(CUdeviceptr, CUstream) = (void *)GetProcAddress(h, "cuMemFreeAsync");
    CUresult (*cuStreamBeginCapture)(CUstream, int) = (void *)GetProcAddress(h, "cuStreamBeginCapture_v2");
    CUresult (*cuStreamEndCapture)(CUstream, CUgraph *) = (void *)GetProcAddress(h, "cuStreamEndCapture");
    CUresult (*cuStreamIsCapturing)(CUstream, int *) = (void *)GetProcAddress(h, "cuStreamIsCapturing");
    CUresult (*cuGraphInstantiate)(CUgraphExec *, CUgraph, unsigned long long) = (void *)GetProcAddress(h, "cuGraphInstantiate");
    CUresult (*cuGraphLaunch)(CUgraphExec, CUstream) = (void *)GetProcAddress(h, "cuGraphLaunch");
    CUresult (*cuGraphExecDestroy)(CUgraphExec) = (void *)GetProcAddress(h, "cuGraphExecDestroy");
    CUresult (*cuGraphDestroy)(CUgraph) = (void *)GetProcAddress(h, "cuGraphDestroy");

    if (!cuInit || !cuDeviceGetDefaultMemPool || !cuMemAllocAsync || !cuStreamBeginCapture || !cuGraphInstantiate || !cuGraphLaunch) {
        printf("FAIL missing exports\n");
        return 2;
    }

    CUdevice dev = 0;
    CUcontext ctx = NULL;
    if (cuInit(0) != 0 || cuDeviceGet(&dev, 0) != 0 || cuCtxCreate(&ctx, 0, dev) != 0) {
        printf("FAIL init\n");
        return 3;
    }

    CUmemoryPool pool = NULL;
    uint64_t thr = 16ULL << 20, got = 0;
    CUdeviceptr d = 0;
    if (cuDeviceGetDefaultMemPool(&pool, dev) != 0 || !pool) { printf("FAIL mempool\n"); return 4; }
    if (cuMemPoolSetAttribute(pool, 4, &thr) != 0 || cuMemPoolGetAttribute(pool, 4, &got) != 0 || got != thr) {
        printf("FAIL mempool attr got=%llu\n", (unsigned long long)got); return 5;
    }
    if (cuMemAllocAsync(&d, 4096, NULL) != 0 || !d) { printf("FAIL allocAsync\n"); return 6; }
    if (cuMemFreeAsync(d, NULL) != 0) { printf("FAIL freeAsync\n"); return 7; }

    int cap = 0;
    CUgraph g = NULL;
    CUgraphExec gx = NULL;
    if (cuStreamBeginCapture(NULL, 0) != 0) { printf("FAIL beginCapture\n"); return 8; }
    if (cuStreamIsCapturing(NULL, &cap) != 0 || cap != 1) { printf("FAIL isCapturing=%d\n", cap); return 9; }
    if (cuStreamEndCapture(NULL, &g) != 0 || !g) { printf("FAIL endCapture\n"); return 10; }
    if (cuGraphInstantiate(&gx, g, 0) != 0 || !gx) { printf("FAIL instantiate\n"); return 11; }
    if (cuGraphLaunch(gx, NULL) != 0) { printf("FAIL graphLaunch\n"); return 12; }
    cuGraphExecDestroy(gx);
    cuGraphDestroy(g);

    printf("GRAPHS_MEMPOOL_OK pool_thr=%llu dptr=0x%llx cap=%d\n",
           (unsigned long long)got, (unsigned long long)d, cap);
    return 0;
}
