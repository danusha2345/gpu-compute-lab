#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "gcl6_uapi.h"

#define DLLEXPORT __declspec(dllexport)
typedef int cudaError_t;
#define cudaSuccess 0
#define cudaErrorInvalidValue 1
#define cudaErrorMemoryAllocation 2

struct cudaDeviceProp_min {
    char name[256];
    char uuid[16];
    char luid[8];
    unsigned int luidDeviceNodeMask;
    size_t totalGlobalMem;
    size_t sharedMemPerBlock;
    int regsPerBlock;
    int warpSize;
    size_t memPitch;
    int maxThreadsPerBlock;
    int maxThreadsDim[3];
    int maxGridSize[3];
    int clockRate;
    size_t totalConstMem;
    int major;
    int minor;
    uint8_t pad[768];
};

struct gcl_win_buf {
    uint32_t id;
    uint64_t va;
    size_t len;
    int used;
};

static HANDLE g_h = INVALID_HANDLE_VALUE;
static CRITICAL_SECTION g_cs;
static int g_cs_init = 0;
static struct gcl_win_buf g_bufs[64];

static void ensure_cs(void) {
    if (!g_cs_init) { InitializeCriticalSection(&g_cs); g_cs_init = 1; }
}

static int win_req(uint64_t op, uint64_t a0, uint64_t *v2, uint64_t *v3) {
    uint64_t hdr[8] = { GCL6_MAGIC, op, a0, 0, 0, 0, 0, 0 };
    uint64_t rep[8] = { 0 };
    GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0 };
    DWORD ret = 0;
    if (!DeviceIoControl(g_h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL))
        return -1;
    if (v2) *v2 = rep[2];
    if (v3) *v3 = rep[3];
    return 0;
}

static int ensure_open(void) {
    ensure_cs();
    EnterCriticalSection(&g_cs);
    if (g_h == INVALID_HANDLE_VALUE) {
        g_h = CreateFileA("\\\\.\\GclKmdf", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
        if (g_h != INVALID_HANDLE_VALUE) win_req(GCL6_OP_INIT, 65536, NULL, NULL);
    }
    LeaveCriticalSection(&g_cs);
    return g_h != INVALID_HANDLE_VALUE ? 0 : -1;
}

static struct gcl_win_buf *find_buf(const void *p, uint64_t *off) {
    uint64_t a = (uint64_t)(uintptr_t)p;
    for (int i = 0; i < 64; i++) {
        if (g_bufs[i].used && a >= g_bufs[i].va && a < g_bufs[i].va + g_bufs[i].len) {
            if (off) *off = a - g_bufs[i].va;
            return &g_bufs[i];
        }
    }
    return NULL;
}

DLLEXPORT cudaError_t cudaGetDeviceCount(int *count) {
    if (!count) return cudaErrorInvalidValue;
    *count = (ensure_open() == 0) ? 1 : 0;
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaSetDevice(int dev) { (void)dev; return ensure_open() == 0 ? cudaSuccess : cudaErrorInvalidValue; }
DLLEXPORT cudaError_t cudaGetDevice(int *dev) { if (!dev) return cudaErrorInvalidValue; *dev = 0; return cudaSuccess; }
DLLEXPORT cudaError_t cudaDeviceSynchronize(void) {
    if (ensure_open() != 0) return cudaErrorInvalidValue;
    return win_req(GCL6_OP_SYNC, 0, NULL, NULL) == 0 ? cudaSuccess : cudaErrorInvalidValue;
}
DLLEXPORT cudaError_t cudaMemGetInfo(size_t *freeB, size_t *totalB) {
    if (ensure_open() != 0) return cudaErrorInvalidValue;
    uint64_t tot = 0, fre = 0;
    if (win_req(GCL6_OP_MEM_INFO, 0, &tot, &fre) != 0) return cudaErrorInvalidValue;
    if (freeB) *freeB = (size_t)fre;
    if (totalB) *totalB = (size_t)tot;
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaGetDeviceProperties(struct cudaDeviceProp_min *prop, int dev) {
    (void)dev;
    if (!prop || ensure_open() != 0) return cudaErrorInvalidValue;
    memset(prop, 0, sizeof(*prop));
    snprintf(prop->name, sizeof(prop->name), "NVIDIA GeForce RTX 3090 (GCL6-Win)");
    uint64_t tot = 0, fre = 0;
    win_req(GCL6_OP_MEM_INFO, 0, &tot, &fre);
    prop->totalGlobalMem = (size_t)tot;
    prop->sharedMemPerBlock = 49152;
    prop->regsPerBlock = 65536;
    prop->warpSize = 32;
    prop->maxThreadsPerBlock = 1024;
    prop->maxThreadsDim[0] = 1024; prop->maxThreadsDim[1] = 1024; prop->maxThreadsDim[2] = 64;
    prop->maxGridSize[0] = 0x7fffffff; prop->maxGridSize[1] = 65535; prop->maxGridSize[2] = 65535;
    prop->totalConstMem = 65536;
    prop->major = 8; prop->minor = 6;
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaMalloc(void **devPtr, size_t size) {
    if (!devPtr || ensure_open() != 0) return cudaErrorInvalidValue;
    if (!size) size = 16;
    uint64_t bid = 0, va = 0;
    EnterCriticalSection(&g_cs);
    if (win_req(GCL6_OP_ALLOC_VRAM, (uint64_t)size, &bid, NULL) != 0 || !bid ||
        win_req(GCL6_OP_BUF_VA, bid, &va, NULL) != 0) {
        LeaveCriticalSection(&g_cs);
        return cudaErrorMemoryAllocation;
    }
    for (int i = 0; i < 64; i++) {
        if (!g_bufs[i].used) {
            g_bufs[i].id = (uint32_t)bid;
            g_bufs[i].va = va;
            g_bufs[i].len = size;
            g_bufs[i].used = 1;
            *devPtr = (void *)(uintptr_t)va;
            LeaveCriticalSection(&g_cs);
            return cudaSuccess;
        }
    }
    LeaveCriticalSection(&g_cs);
    return cudaErrorMemoryAllocation;
}
DLLEXPORT cudaError_t cudaFree(void *devPtr) {
    if (!devPtr || ensure_open() != 0) return cudaSuccess;
    uint64_t off = 0;
    EnterCriticalSection(&g_cs);
    struct gcl_win_buf *b = find_buf(devPtr, &off);
    if (b && off == 0) {
        win_req(GCL6_OP_FREE, b->id, NULL, NULL);
        b->used = 0;
    }
    LeaveCriticalSection(&g_cs);
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaMallocHost(void **ptr, size_t size) {
    if (!ptr) return cudaErrorInvalidValue;
    void *p = _aligned_malloc(size ? size : 16, 4096);
    if (!p) return cudaErrorMemoryAllocation;
    *ptr = p;
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaFreeHost(void *ptr) { _aligned_free(ptr); return cudaSuccess; }
DLLEXPORT cudaError_t cudaMemcpy(void *dst, const void *src, size_t count, int kind) {
    (void)kind;
    if (!count || ensure_open() != 0) return count ? cudaErrorInvalidValue : cudaSuccess;
    uint64_t od = 0, os = 0;
    struct gcl_win_buf *bd = find_buf(dst, &od);
    struct gcl_win_buf *bs = find_buf(src, &os);
    if (bd && !bs) {
        size_t done = 0;
        while (done < count) {
            size_t ch = (count - done) > (4ULL << 20) ? (4ULL << 20) : (count - done);
            GCL6_VRAM_XFER xf = { GCL6_MAGIC, bd->id, GCL6_XFER_STAGE_H2D, od + done, ch, (uint64_t)(uintptr_t)((const uint8_t *)src + done), 0 };
            DWORD ret = 0;
            if (!DeviceIoControl(g_h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL))
                return cudaErrorInvalidValue;
            done += ch;
        }
        return cudaSuccess;
    }
    if (bs && !bd) {
        size_t done = 0;
        while (done < count) {
            size_t ch = (count - done) > (4ULL << 20) ? (4ULL << 20) : (count - done);
            GCL6_VRAM_XFER xf = { GCL6_MAGIC, bs->id, GCL6_XFER_STAGE_D2H, os + done, ch, (uint64_t)(uintptr_t)((uint8_t *)dst + done), 0 };
            DWORD ret = 0;
            if (!DeviceIoControl(g_h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL))
                return cudaErrorInvalidValue;
            done += ch;
        }
        return cudaSuccess;
    }
    memcpy(dst, src, count);
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaMemcpyAsync(void *dst, const void *src, size_t count, int kind, void *stream) {
    (void)stream;
    return cudaMemcpy(dst, src, count, kind);
}
