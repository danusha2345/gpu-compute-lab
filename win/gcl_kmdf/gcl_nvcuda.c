/*
 * gcl_nvcuda.c — Drop-in Windows CUDA Driver API (nvcuda.dll) backed directly by GCL6 KMDF (gcl_kmdf.sys).
 * Enables unmodified CUDA Driver API & statically-linked cudart applications to run on bare-metal GCL6
 * without recompilation.
 */
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "gcl6_uapi.h"

#define DLLEXPORT __declspec(dllexport)

typedef int CUresult;
typedef int CUdevice;
typedef uint64_t CUdeviceptr;
typedef void *CUcontext;
typedef void *CUmodule;
typedef void *CUfunction;
typedef void *CUstream;
typedef void *CUevent;

#define CUDA_SUCCESS 0
#define CUDA_ERROR_INVALID_VALUE 1
#define CUDA_ERROR_OUT_OF_MEMORY 2
#define CUDA_ERROR_NOT_INITIALIZED 3
#define CUDA_ERROR_NO_DEVICE 100
#define CUDA_ERROR_INVALID_DEVICE 101
#define CUDA_ERROR_INVALID_IMAGE 200
#define CUDA_ERROR_INVALID_CONTEXT 201
#define CUDA_ERROR_NOT_FOUND 500
#define CUDA_ERROR_NOT_READY 600
#define CUDA_ERROR_UNKNOWN 999

#pragma pack(push, 1)
typedef struct {
    uint8_t  e_ident[16];
    uint16_t e_type, e_machine;
    uint32_t e_version;
    uint64_t e_entry, e_phoff, e_shoff;
    uint32_t e_flags;
    uint16_t e_ehsize, e_phentsize, e_phnum, e_shentsize, e_shnum, e_shstrndx;
} Elf64_Ehdr;
typedef struct {
    uint32_t sh_name, sh_type;
    uint64_t sh_flags, sh_addr, sh_offset, sh_size;
    uint32_t sh_link, sh_info;
    uint64_t sh_addralign, sh_entsize;
} Elf64_Shdr;
#pragma pack(pop)

#define GCL_MAX_DEVS 8
#define GCL_MAX_BUFS 2048

typedef struct {
    HANDLE h;
    uint64_t hw_ready;
    uint64_t vram_bytes;
    uint64_t bar1_pa;
    uint64_t bar1_len;
    uint64_t bdf;
    int ctx_marker;
} gcl_drv_dev;

typedef struct {
    uint32_t id;
    uint64_t va;
    size_t len;
    int dev;
    int used;
} gcl_drv_buf;

typedef struct {
    const uint8_t *cubin;
    size_t cubin_len;
    int owns_mem;
} gcl_drv_mod;

typedef struct { uint16_t ord, off, sz; } gcl_kparam;

typedef struct {
    gcl_drv_mod *mod;
    char name[512];
    uint32_t prog_id;
    uint32_t regs, shmem, lmem, param_bytes;
    int nparams;
    gcl_kparam kp[64];
    int dev;
} gcl_drv_func;

typedef struct {
    LARGE_INTEGER ts;
    int recorded;
} gcl_drv_event;

static CRITICAL_SECTION g_cs;
static int g_cs_init = 0;
static int g_inited = 0;
static gcl_drv_dev g_devs[GCL_MAX_DEVS];
static int g_ndevs = 0;
static int g_cur_dev = 0;
static gcl_drv_buf g_bufs[GCL_MAX_BUFS];

static void ensure_cs(void) {
    if (!g_cs_init) {
        InitializeCriticalSection(&g_cs);
        g_cs_init = 1;
    }
}

static int drv_req(HANDLE h, uint64_t op, uint64_t a0, uint64_t a1,
                   const void *put, uint32_t put_len, uint64_t *v2, uint64_t *v3) {
    uint64_t hdr[8] = { GCL6_MAGIC, op, a0, a1, 0, 0, 0, 0 };
    uint64_t rep[8] = { 0 };
    GCL6_REQ_PKT pkt = {
        (uint64_t)(uintptr_t)hdr, 64, 0,
        (uint64_t)(uintptr_t)rep, 64, 0,
        (uint64_t)(uintptr_t)put, put_len, 0
    };
    DWORD ret = 0;
    if (!DeviceIoControl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL))
        return -1;
    if (v2) *v2 = rep[2];
    if (v3) *v3 = rep[3];
    return 0;
}

static gcl_drv_buf *find_buf_dev(uint64_t va, int dev, uint64_t *off) {
    for (int i = 0; i < GCL_MAX_BUFS; i++) {
        if (g_bufs[i].used && (dev < 0 || g_bufs[i].dev == dev) &&
            va >= g_bufs[i].va && va < g_bufs[i].va + g_bufs[i].len) {
            if (off) *off = va - g_bufs[i].va;
            return &g_bufs[i];
        }
    }
    return NULL;
}

static int gcl_lz4_decompress(const uint8_t *src, size_t src_len, uint8_t *dst, size_t dst_len) {
    size_t sp = 0, dp = 0;
    while (sp < src_len) {
        uint8_t tok = src[sp++];
        size_t lit = tok >> 4;
        if (lit == 15) {
            uint8_t b;
            do { if (sp >= src_len) return -1; b = src[sp++]; lit += b; } while (b == 255);
        }
        if (sp + lit > src_len || dp + lit > dst_len) return -1;
        if (lit) { memcpy(dst + dp, src + sp, lit); sp += lit; dp += lit; }
        if (dp == dst_len || sp >= src_len) break;
        if (sp + 2 > src_len) return -1;
        uint32_t off = (uint32_t)src[sp] | ((uint32_t)src[sp + 1] << 8);
        sp += 2;
        if (off == 0 || off > dp) return -1;
        size_t mlen = (tok & 0x0fU) + 4U;
        if ((tok & 0x0fU) == 15U) {
            uint8_t b;
            do { if (sp >= src_len) return -1; b = src[sp++]; mlen += b; } while (b == 255);
        }
        if (dp + mlen > dst_len) return -1;
        for (size_t i = 0; i < mlen; ++i) dst[dp + i] = dst[dp - off + i];
        dp += mlen;
    }
    return dp == dst_len ? 0 : -1;
}

static const uint8_t *extract_cubin_from_fatbin(const uint8_t *fb, size_t *out_len, int *out_owned) {
    *out_owned = 0;
    if (!fb) return NULL;
    if (memcmp(fb, "\x7f""ELF", 4) == 0) {
        return fb;
    }
    if (*(const uint32_t *)fb != 0xba55ed50U) return NULL;
    uint16_t hsz = *(const uint16_t *)(fb + 6);
    uint64_t fsz = *(const uint64_t *)(fb + 8);
    const uint8_t *cur = fb + hsz, *end = cur + fsz;
    const uint8_t *best = NULL;
    uint32_t best_ehsz = 0, best_sm = 0;
    size_t best_psz = 0, best_uncomp = 0;
    while (cur + 64 <= end) {
        uint16_t kind = *(const uint16_t *)cur;
        uint32_t ehsz = *(const uint32_t *)(cur + 4);
        uint64_t psz = *(const uint64_t *)(cur + 8);
        if (!ehsz) break;
        if (kind == 2 && cur + ehsz + psz <= end && psz >= 64) {
            uint32_t arch = *(const uint32_t *)(cur + 28);
            uint64_t uncomp = *(const uint64_t *)(cur + 56);
            if (arch <= 86U && arch >= best_sm) {
                best_sm = arch; best = cur; best_ehsz = ehsz;
                best_psz = (size_t)psz; best_uncomp = (size_t)uncomp;
            }
        }
        cur += ehsz + psz;
    }
    if (!best) return NULL;
    const uint8_t *payload = best + best_ehsz;
    if (best_uncomp > 0 && memcmp(payload, "\x7f""ELF", 4) != 0) {
        uint8_t *dec = (uint8_t *)malloc(best_uncomp);
        if (dec && gcl_lz4_decompress(payload, best_psz, dec, best_uncomp) == 0 &&
            memcmp(dec, "\x7f""ELF", 4) == 0) {
            *out_len = best_uncomp;
            *out_owned = 1;
            return dec;
        }
        free(dec);
        return NULL;
    }
    if (memcmp(payload, "\x7f""ELF", 4) == 0) {
        *out_len = best_psz;
        return payload;
    }
    return NULL;
}

/* ===== Core Driver API ===== */

DLLEXPORT CUresult cuInit(unsigned int Flags) {
    (void)Flags;
    if (getenv("GCL6_NVCUDA_LOG")) {
        fprintf(stderr, "[nvcuda] cuInit called\n");
        fflush(stderr);
    }
    ensure_cs();
    EnterCriticalSection(&g_cs);
    if (!g_inited) {
        const char *noboot = getenv("GCL6_NO_HW_BOOT");
        for (int i = 0; i < GCL_MAX_DEVS; i++) {
            char path[32];
            snprintf(path, sizeof(path), "\\\\.\\GclKmdf%d", i);
            HANDLE h = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
            if (h == INVALID_HANDLE_VALUE && i == 0) {
                h = CreateFileA("\\\\.\\GclKmdf", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
            }
            if (h == INVALID_HANDLE_VALUE) break;
            gcl_drv_dev *dc = &g_devs[g_ndevs];
            memset(dc, 0, sizeof(*dc));
            dc->h = h;
            drv_req(h, GCL6_OP_INIT, 65536, 0, NULL, 0, NULL, NULL);
            if (!noboot || noboot[0] != '1') {
                drv_req(h, GCL6_OP_HW_BOOT, 0, 0, NULL, 0, &dc->hw_ready, NULL);
            }
            drv_req(h, GCL6_OP_MEM_INFO, 0, 0, NULL, 0, &dc->vram_bytes, NULL);
            {
                uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_INFO, 0, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
                GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
                DWORD ret = 0;
                if (DeviceIoControl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL)) {
                    dc->bar1_pa = rep[5];
                    dc->bar1_len = rep[6];
                    dc->bdf = rep[7];
                }
            }
            g_ndevs++;
        }
        g_inited = 1;
    }
    LeaveCriticalSection(&g_cs);
    return g_ndevs > 0 ? CUDA_SUCCESS : CUDA_ERROR_NO_DEVICE;
}

DLLEXPORT CUresult cuDriverGetVersion(int *driverVersion) {
    if (!driverVersion) return CUDA_ERROR_INVALID_VALUE;
    *driverVersion = 12080;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetCount(int *count) {
    if (!count) return CUDA_ERROR_INVALID_VALUE;
    if (!g_inited) cuInit(0);
    *count = g_ndevs;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGet(CUdevice *device, int ordinal) {
    if (!device) return CUDA_ERROR_INVALID_VALUE;
    if (!g_inited) cuInit(0);
    if (ordinal < 0 || ordinal >= g_ndevs) return CUDA_ERROR_INVALID_DEVICE;
    *device = ordinal;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetName(char *name, int len, CUdevice dev) {
    if (!name || len <= 0 || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    snprintf(name, (size_t)len, "NVIDIA GeForce RTX 3090 (GCL6-nvcuda)");
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceTotalMem_v2(size_t *bytes, CUdevice dev) {
    if (!bytes || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    *bytes = (size_t)g_devs[dev].vram_bytes;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceTotalMem(size_t *bytes, CUdevice dev) { return cuDeviceTotalMem_v2(bytes, dev); }
DLLEXPORT CUresult cuDeviceComputeCapability(int *major, int *minor, CUdevice dev) {
    if (dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    if (major) *major = 8;
    if (minor) *minor = 6;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetAttribute(int *pi, int attrib, CUdevice dev) {
    if (!pi || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    switch (attrib) {
        case 1:  *pi = 1024; break;   /* MAX_THREADS_PER_BLOCK */
        case 2:  *pi = 1024; break;   /* MAX_BLOCK_DIM_X */
        case 3:  *pi = 1024; break;   /* MAX_BLOCK_DIM_Y */
        case 4:  *pi = 64; break;     /* MAX_BLOCK_DIM_Z */
        case 5:  *pi = 0x7fffffff; break;
        case 6:  *pi = 65535; break;
        case 7:  *pi = 65535; break;
        case 8:  *pi = 49152; break;  /* MAX_SHARED_MEMORY_PER_BLOCK */
        case 10: *pi = 32; break;     /* WARP_SIZE */
        case 12: *pi = 65536; break;  /* MAX_REGISTERS_PER_BLOCK */
        case 13: *pi = 1700000; break;/* CLOCK_RATE */
        case 16: *pi = 82; break;     /* MULTIPROCESSOR_COUNT */
        case 36: *pi = 1395000; break;
        case 37: *pi = 384; break;
        case 38: *pi = 6291456; break;/* L2_CACHE_SIZE */
        case 39: *pi = 1536; break;   /* MAX_THREADS_PER_MULTIPROCESSOR */
        case 75: *pi = 8; break;      /* COMPUTE_CAPABILITY_MAJOR */
        case 76: *pi = 6; break;      /* COMPUTE_CAPABILITY_MINOR */
        case 81: *pi = 102400; break; /* MAX_SHARED_MEMORY_PER_MULTIPROCESSOR */
        case 82: *pi = 65536; break;
        case 97: *pi = 101376; break; /* MAX_SHARED_MEMORY_PER_BLOCK_OPTIN */
        default: *pi = 0; break;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetPCIBusId(char *pciBusId, int len, CUdevice dev) {
    if (!pciBusId || len <= 0 || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    uint32_t bdf = (uint32_t)g_devs[dev].bdf;
    snprintf(pciBusId, (size_t)len, "0000:%02X:%02X.%X", (bdf >> 8) & 0xff, (bdf >> 3) & 0x1f, bdf & 7);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetUuid(uint8_t *uuid, CUdevice dev) {
    if (!uuid || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    memset(uuid, 0, 16);
    memcpy(uuid, "GCL6WIN-", 8);
    uuid[15] = (uint8_t)dev;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetUuid_v2(uint8_t *uuid, CUdevice dev) { return cuDeviceGetUuid(uuid, dev); }
DLLEXPORT CUresult cuDevicePrimaryCtxRetain(CUcontext *pctx, CUdevice dev) {
    if (!pctx || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_DEVICE;
    *pctx = &g_devs[dev].ctx_marker;
    g_cur_dev = dev;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDevicePrimaryCtxRelease(CUdevice dev) { (void)dev; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuDevicePrimaryCtxReset(CUdevice dev) { (void)dev; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuDevicePrimaryCtxSetFlags(CUdevice dev, unsigned int flags) { (void)dev; (void)flags; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuDevicePrimaryCtxGetState(CUdevice dev, unsigned int *flags, int *active) {
    (void)dev;
    if (flags) *flags = 0;
    if (active) *active = 1;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxCreate_v2(CUcontext *pctx, unsigned int flags, CUdevice dev) {
    (void)flags;
    return cuDevicePrimaryCtxRetain(pctx, dev);
}
DLLEXPORT CUresult cuCtxCreate_v3(CUcontext *pctx, void *params, int nparams, unsigned int flags, CUdevice dev) {
    (void)params; (void)nparams; (void)flags;
    return cuDevicePrimaryCtxRetain(pctx, dev);
}
DLLEXPORT CUresult cuCtxDestroy_v2(CUcontext ctx) { (void)ctx; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuCtxGetCurrent(CUcontext *pctx) {
    if (!pctx) return CUDA_ERROR_INVALID_VALUE;
    *pctx = g_ndevs > 0 ? &g_devs[g_cur_dev].ctx_marker : NULL;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxSetCurrent(CUcontext ctx) {
    if (!ctx) return CUDA_SUCCESS;
    for (int i = 0; i < g_ndevs; i++) {
        if (ctx == &g_devs[i].ctx_marker) { g_cur_dev = i; return CUDA_SUCCESS; }
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxPushCurrent_v2(CUcontext ctx) { return cuCtxSetCurrent(ctx); }
DLLEXPORT CUresult cuCtxPopCurrent_v2(CUcontext *pctx) { return cuCtxGetCurrent(pctx); }
DLLEXPORT CUresult cuCtxGetDevice(CUdevice *dev) {
    if (!dev) return CUDA_ERROR_INVALID_VALUE;
    *dev = g_cur_dev;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxGetApiVersion(CUcontext ctx, unsigned int *version) {
    (void)ctx;
    if (version) *version = 3020;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxSynchronize(void) { return CUDA_SUCCESS; }
DLLEXPORT CUresult cuCtxGetLimit(size_t *pvalue, int limit) { (void)limit; if (pvalue) *pvalue = 0; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuCtxSetLimit(int limit, size_t value) { (void)limit; (void)value; return CUDA_SUCCESS; }

/* ===== Memory API ===== */
DLLEXPORT CUresult cuMemGetInfo_v2(size_t *freeB, size_t *totalB) {
    uint64_t tot = 0, fre = 0;
    if (!g_ndevs) return CUDA_ERROR_NO_DEVICE;
    if (drv_req(g_devs[g_cur_dev].h, GCL6_OP_MEM_INFO, 0, 0, NULL, 0, &tot, &fre) != 0) return CUDA_ERROR_UNKNOWN;
    if (freeB) *freeB = (size_t)fre;
    if (totalB) *totalB = (size_t)tot;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemAlloc_v2(CUdeviceptr *dptr, size_t bytesize) {
    if (!dptr || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    if (!bytesize) bytesize = 16;
    uint64_t bid = 0, va = 0;
    EnterCriticalSection(&g_cs);
    HANDLE h = g_devs[g_cur_dev].h;
    if (drv_req(h, GCL6_OP_ALLOC_VRAM, bytesize, 0, NULL, 0, &bid, NULL) != 0 || !bid ||
        drv_req(h, GCL6_OP_BUF_VA, bid, 0, NULL, 0, &va, NULL) != 0) {
        LeaveCriticalSection(&g_cs);
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    for (int i = 0; i < GCL_MAX_BUFS; i++) {
        if (!g_bufs[i].used) {
            g_bufs[i] = (gcl_drv_buf){ (uint32_t)bid, va, bytesize, g_cur_dev, 1 };
            *dptr = va;
            LeaveCriticalSection(&g_cs);
            return CUDA_SUCCESS;
        }
    }
    LeaveCriticalSection(&g_cs);
    return CUDA_ERROR_OUT_OF_MEMORY;
}
DLLEXPORT CUresult cuMemFree_v2(CUdeviceptr dptr) {
    if (!dptr) return CUDA_SUCCESS;
    EnterCriticalSection(&g_cs);
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_dev(dptr, -1, &off);
    if (b && off == 0) {
        drv_req(g_devs[b->dev].h, GCL6_OP_FREE, b->id, 0, NULL, 0, NULL, NULL);
        b->used = 0;
    }
    LeaveCriticalSection(&g_cs);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemcpyHtoD_v2(CUdeviceptr dstDevice, const void *srcHost, size_t ByteCount) {
    if (!ByteCount) return CUDA_SUCCESS;
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_dev(dstDevice, -1, &off);
    if (!b) return CUDA_ERROR_INVALID_VALUE;
    GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, GCL6_XFER_STAGE_H2D, off, ByteCount, (uint64_t)(uintptr_t)srcHost, 0 };
    DWORD ret = 0;
    return DeviceIoControl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL)
        ? CUDA_SUCCESS : CUDA_ERROR_UNKNOWN;
}
DLLEXPORT CUresult cuMemcpyDtoH_v2(void *dstHost, CUdeviceptr srcDevice, size_t ByteCount) {
    if (!ByteCount) return CUDA_SUCCESS;
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_dev(srcDevice, -1, &off);
    if (!b) return CUDA_ERROR_INVALID_VALUE;
    GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, GCL6_XFER_STAGE_D2H, off, ByteCount, (uint64_t)(uintptr_t)dstHost, 0 };
    DWORD ret = 0;
    return DeviceIoControl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL)
        ? CUDA_SUCCESS : CUDA_ERROR_UNKNOWN;
}
DLLEXPORT CUresult cuMemcpyDtoD_v2(CUdeviceptr dstDevice, CUdeviceptr srcDevice, size_t ByteCount) {
    if (!ByteCount) return CUDA_SUCCESS;
    uint64_t os = 0, od = 0;
    gcl_drv_buf *bs = find_buf_dev(srcDevice, -1, &os);
    gcl_drv_buf *bd = find_buf_dev(dstDevice, -1, &od);
    if (!bs || !bd) return CUDA_ERROR_INVALID_VALUE;
    if (bs->dev == bd->dev) {
        GCL6_VRAM_XFER xf = { GCL6_MAGIC, bs->id, 5U, os, ByteCount, dstDevice, 0 };
        DWORD ret = 0;
        return DeviceIoControl(g_devs[bs->dev].h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL)
            ? CUDA_SUCCESS : CUDA_ERROR_UNKNOWN;
    }
    size_t bufSz = (ByteCount < (15ULL << 20)) ? ByteCount : (15ULL << 20);
    uint8_t *stg = (uint8_t *)_aligned_malloc((bufSz + 4095) & ~(size_t)4095, 4096);
    if (!stg) return CUDA_ERROR_OUT_OF_MEMORY;
    size_t done = 0;
    CUresult rc = CUDA_SUCCESS;
    while (done < ByteCount) {
        size_t ch = ((ByteCount - done) > bufSz) ? bufSz : (ByteCount - done);
        GCL6_VRAM_XFER xd = { GCL6_MAGIC, bs->id, GCL6_XFER_STAGE_D2H, os + done, ch, (uint64_t)(uintptr_t)stg, 0 };
        GCL6_VRAM_XFER xh = { GCL6_MAGIC, bd->id, GCL6_XFER_STAGE_H2D, od + done, ch, (uint64_t)(uintptr_t)stg, 0 };
        DWORD r1 = 0, r2 = 0;
        if (!DeviceIoControl(g_devs[bs->dev].h, IOCTL_GCL6_VRAM_XFER, &xd, sizeof(xd), &xd, sizeof(xd), &r1, NULL) ||
            !DeviceIoControl(g_devs[bd->dev].h, IOCTL_GCL6_VRAM_XFER, &xh, sizeof(xh), &xh, sizeof(xh), &r2, NULL)) {
            rc = CUDA_ERROR_UNKNOWN; break;
        }
        done += ch;
    }
    _aligned_free(stg);
    return rc;
}
DLLEXPORT CUresult cuMemcpyHtoDAsync_v2(CUdeviceptr d, const void *s, size_t n, CUstream st) { (void)st; return cuMemcpyHtoD_v2(d, s, n); }
DLLEXPORT CUresult cuMemcpyDtoHAsync_v2(void *d, CUdeviceptr s, size_t n, CUstream st) { (void)st; return cuMemcpyDtoH_v2(d, s, n); }
DLLEXPORT CUresult cuMemcpyDtoDAsync_v2(CUdeviceptr d, CUdeviceptr s, size_t n, CUstream st) { (void)st; return cuMemcpyDtoD_v2(d, s, n); }
DLLEXPORT CUresult cuMemcpyPeer(CUdeviceptr d, CUcontext dc, CUdeviceptr s, CUcontext sc, size_t n) { (void)dc; (void)sc; return cuMemcpyDtoD_v2(d, s, n); }
DLLEXPORT CUresult cuMemcpyPeerAsync(CUdeviceptr d, CUcontext dc, CUdeviceptr s, CUcontext sc, size_t n, CUstream st) { (void)st; return cuMemcpyPeer(d, dc, s, sc, n); }
DLLEXPORT CUresult cuMemsetD8_v2(CUdeviceptr dstDevice, unsigned char uc, size_t N) {
    if (!N) return CUDA_SUCCESS;
    size_t seed = (N < 4096) ? (N & ~(size_t)15) : 4096;
    if (!seed) {
        uint8_t *tmp = (uint8_t *)malloc(N);
        if (!tmp) return CUDA_ERROR_OUT_OF_MEMORY;
        memset(tmp, uc, N);
        CUresult r = cuMemcpyHtoD_v2(dstDevice, tmp, N);
        free(tmp);
        return r;
    }
    uint8_t *tmp = (uint8_t *)malloc(seed);
    if (!tmp) return CUDA_ERROR_OUT_OF_MEMORY;
    memset(tmp, uc, seed);
    CUresult r = cuMemcpyHtoD_v2(dstDevice, tmp, seed);
    free(tmp);
    if (r != CUDA_SUCCESS) return r;
    size_t filled = seed;
    while (filled < N) {
        size_t step = ((N - filled) < filled) ? (N - filled) : filled;
        step &= ~(size_t)15;
        if (!step) break;
        r = cuMemcpyDtoD_v2(dstDevice + filled, dstDevice, step);
        if (r != CUDA_SUCCESS) return r;
        filled += step;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemsetD8Async(CUdeviceptr d, unsigned char uc, size_t N, CUstream st) { (void)st; return cuMemsetD8_v2(d, uc, N); }
DLLEXPORT CUresult cuMemAllocHost_v2(void **pp, size_t bytesize) {
    if (!pp) return CUDA_ERROR_INVALID_VALUE;
    *pp = _aligned_malloc((bytesize ? bytesize : 4096), 4096);
    return *pp ? CUDA_SUCCESS : CUDA_ERROR_OUT_OF_MEMORY;
}
DLLEXPORT CUresult cuMemFreeHost(void *p) { _aligned_free(p); return CUDA_SUCCESS; }

/* ===== Module / Function / Launch API ===== */
DLLEXPORT CUresult cuModuleLoadData(CUmodule *module, const void *image) {
    if (!module || !image) return CUDA_ERROR_INVALID_VALUE;
    size_t clen = 0; int owned = 0;
    const uint8_t *cubin = extract_cubin_from_fatbin((const uint8_t *)image, &clen, &owned);
    if (!cubin) return CUDA_ERROR_INVALID_IMAGE;
    gcl_drv_mod *m = (gcl_drv_mod *)calloc(1, sizeof(*m));
    if (!m) { if (owned) free((void *)cubin); return CUDA_ERROR_OUT_OF_MEMORY; }
    m->cubin = cubin;
    m->cubin_len = clen;
    m->owns_mem = owned;
    *module = m;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuModuleLoadDataEx(CUmodule *m, const void *img, unsigned int numOpt, void *opt, void **optVal) {
    (void)numOpt; (void)opt; (void)optVal;
    return cuModuleLoadData(m, img);
}
DLLEXPORT CUresult cuModuleLoadFatBinary(CUmodule *m, const void *fatCubin) { return cuModuleLoadData(m, fatCubin); }
DLLEXPORT CUresult cuModuleUnload(CUmodule hmod) {
    if (!hmod) return CUDA_SUCCESS;
    gcl_drv_mod *m = (gcl_drv_mod *)hmod;
    if (m->owns_mem) free((void *)m->cubin);
    free(m);
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuModuleGetFunction(CUfunction *hfunc, CUmodule hmod, const char *name) {
    if (!hfunc || !hmod || !name || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_mod *m = (gcl_drv_mod *)hmod;
    const uint8_t *b = m->cubin;
    const Elf64_Ehdr *eh = (const Elf64_Ehdr *)b;
    const Elf64_Shdr *sh = (const Elf64_Shdr *)(b + eh->e_shoff);
    const char *shstr = (const char *)(b + sh[eh->e_shstrndx].sh_offset);
    char tname[540], sname[540], iname[540], c2name[540];
    snprintf(tname, sizeof(tname), ".text.%s", name);
    snprintf(sname, sizeof(sname), ".nv.shared.%s", name);
    snprintf(iname, sizeof(iname), ".nv.info.%s", name);
    snprintf(c2name, sizeof(c2name), ".nv.constant2.%s", name);

    gcl_drv_func *fn = (gcl_drv_func *)calloc(1, sizeof(*fn));
    if (!fn) return CUDA_ERROR_OUT_OF_MEMORY;
    fn->mod = m;
    fn->dev = g_cur_dev;
    snprintf(fn->name, sizeof(fn->name), "%s", name);

    const uint8_t *text = NULL, *c2 = NULL;
    size_t text_sz = 0, c2_sz = 0;
    for (int i = 0; i < eh->e_shnum; ++i) {
        const char *nm = shstr + sh[i].sh_name;
        if (strcmp(nm, tname) == 0) {
            text = b + sh[i].sh_offset; text_sz = (size_t)sh[i].sh_size;
            fn->regs = sh[i].sh_info >> 24;
        } else if (strcmp(nm, sname) == 0) {
            fn->shmem = (uint32_t)sh[i].sh_size;
        } else if (strcmp(nm, c2name) == 0) {
            c2 = b + sh[i].sh_offset; c2_sz = (size_t)sh[i].sh_size;
        } else if (strcmp(nm, iname) == 0) {
            const uint8_t *d = b + sh[i].sh_offset;
            size_t p = 0;
            while (p + 4 <= sh[i].sh_size) {
                uint8_t fmt = d[p], attr = d[p + 1];
                uint16_t asz = *(const uint16_t *)(d + p + 2);
                p += 4;
                if (fmt == 4 && attr == 0x17 && asz == 12 && fn->nparams < 64) {
                    uint16_t ord = *(const uint16_t *)(d + p + 4);
                    uint16_t off = *(const uint16_t *)(d + p + 6);
                    uint32_t flags = *(const uint32_t *)(d + p + 8);
                    uint16_t psz = (uint16_t)(flags >> 18);
                    fn->kp[fn->nparams++] = (gcl_kparam){ ord, off, psz };
                    if (off + psz > fn->param_bytes) fn->param_bytes = off + psz;
                }
                if (fmt == 4) p += asz;
            }
        }
    }
    if (!text) { free(fn); return CUDA_ERROR_NOT_FOUND; }
    uint64_t slot = 0;
    int rc;
    if (c2 && c2_sz > 0 && c2_sz <= 4096 && text_sz <= 28672) {
        uint8_t *tmp = (uint8_t *)malloc(text_sz + c2_sz);
        if (!tmp) { free(fn); return CUDA_ERROR_OUT_OF_MEMORY; }
        memcpy(tmp, text, text_sz);
        memcpy(tmp + text_sz, c2, c2_sz);
        rc = drv_req(g_devs[fn->dev].h, GCL6_OP_LOAD, 1, c2_sz, tmp, (uint32_t)(text_sz + c2_sz), &slot, NULL);
        free(tmp);
    } else {
        rc = drv_req(g_devs[fn->dev].h, GCL6_OP_LOAD, 1, 0, text, (uint32_t)text_sz, &slot, NULL);
    }
    if (rc != 0 || !slot) { free(fn); return CUDA_ERROR_UNKNOWN; }
    fn->prog_id = (uint32_t)slot;
    *hfunc = fn;
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuLaunchKernel(
    CUfunction f, unsigned int gx, unsigned int gy, unsigned int gz,
    unsigned int bx, unsigned int by, unsigned int bz,
    unsigned int sharedMemBytes, CUstream hStream, void **kernelParams, void **extra) {
    (void)hStream; (void)extra;
    if (!f) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_func *fn = (gcl_drv_func *)f;
    GCL6_LAUNCH_EX ex;
    memset(&ex, 0, sizeof(ex));
    ex.magic = GCL6_MAGIC;
    ex.grid[0] = gx; ex.grid[1] = gy; ex.grid[2] = gz;
    ex.block[0] = bx; ex.block[1] = by; ex.block[2] = bz;
    ex.shared_bytes = sharedMemBytes ? sharedMemBytes : fn->shmem;
    ex.regs = fn->regs;
    ex.lmem_bytes = fn->lmem;
    ex.prog_id = fn->prog_id;
    ex.param_bytes = fn->param_bytes;
    for (int i = 0; i < fn->nparams; ++i) {
        if (fn->kp[i].off + fn->kp[i].sz <= 384 && kernelParams && kernelParams[fn->kp[i].ord]) {
            memcpy(ex.params + fn->kp[i].off, kernelParams[fn->kp[i].ord], fn->kp[i].sz);
        }
    }
    DWORD ret = 0;
    return DeviceIoControl(g_devs[fn->dev].h, IOCTL_GCL6_LAUNCH_EX, &ex, sizeof(ex), &ex, sizeof(ex), &ret, NULL)
        ? CUDA_SUCCESS : CUDA_ERROR_UNKNOWN;
}

/* ===== Streams / Events / Peer / Errors ===== */
DLLEXPORT CUresult cuStreamCreate(CUstream *phStream, unsigned int Flags) { (void)Flags; if (phStream) *phStream = NULL; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuStreamDestroy_v2(CUstream hStream) { (void)hStream; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuStreamSynchronize(CUstream hStream) { (void)hStream; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuStreamQuery(CUstream hStream) { (void)hStream; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuEventCreate(CUevent *phEvent, unsigned int Flags) {
    (void)Flags;
    if (!phEvent) return CUDA_ERROR_INVALID_VALUE;
    *phEvent = calloc(1, sizeof(gcl_drv_event));
    return *phEvent ? CUDA_SUCCESS : CUDA_ERROR_OUT_OF_MEMORY;
}
DLLEXPORT CUresult cuEventDestroy_v2(CUevent hEvent) { free(hEvent); return CUDA_SUCCESS; }
DLLEXPORT CUresult cuEventRecord(CUevent hEvent, CUstream hStream) {
    (void)hStream;
    if (!hEvent) return CUDA_ERROR_INVALID_VALUE;
    QueryPerformanceCounter(&((gcl_drv_event *)hEvent)->ts);
    ((gcl_drv_event *)hEvent)->recorded = 1;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuEventSynchronize(CUevent hEvent) { (void)hEvent; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuEventQuery(CUevent hEvent) { (void)hEvent; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuEventElapsedTime(float *pMilliseconds, CUevent hStart, CUevent hEnd) {
    if (!pMilliseconds || !hStart || !hEnd) return CUDA_ERROR_INVALID_VALUE;
    LARGE_INTEGER f; QueryPerformanceFrequency(&f);
    *pMilliseconds = (float)((double)(((gcl_drv_event *)hEnd)->ts.QuadPart - ((gcl_drv_event *)hStart)->ts.QuadPart) * 1000.0 / (double)f.QuadPart);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceCanAccessPeer(int *canAccessPeer, CUdevice dev, CUdevice peerDev) {
    if (!canAccessPeer || dev < 0 || dev >= g_ndevs || peerDev < 0 || peerDev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    *canAccessPeer = (dev != peerDev) ? 1 : 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxEnablePeerAccess(CUcontext peerCtx, unsigned int Flags) { (void)peerCtx; (void)Flags; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuCtxDisablePeerAccess(CUcontext peerCtx) { (void)peerCtx; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuGetErrorName(CUresult error, const char **pStr) { if (pStr) *pStr = error == 0 ? "CUDA_SUCCESS" : "CUDA_ERROR"; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuGetErrorString(CUresult error, const char **pStr) { if (pStr) *pStr = error == 0 ? "no error" : "GCL6-nvcuda error"; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuGetExportTable(const void **ppExportTable, const void *pExportTableId) {
    if (getenv("GCL6_NVCUDA_LOG") && pExportTableId) {
        const uint8_t *u = (const uint8_t *)pExportTableId;
        fprintf(stderr, "[nvcuda] cuGetExportTable uuid=%02x%02x%02x%02x-%02x%02x-%02x%02x-%02x%02x-%02x%02x%02x%02x%02x%02x\n",
                u[0],u[1],u[2],u[3],u[4],u[5],u[6],u[7],u[8],u[9],u[10],u[11],u[12],u[13],u[14],u[15]);
        fflush(stderr);
    }
    if (ppExportTable) *ppExportTable = NULL;
    return CUDA_ERROR_NOT_FOUND;
}

/* ===== CUDA 12 Library / Kernel wrappers (forward to cuModule* / cuModuleGetFunction) ===== */
DLLEXPORT CUresult cuLibraryLoadData(CUmodule *lib, const void *code, void *jitOpts, void *jitVals, unsigned int nJit, void *libOpts, void *libVals, unsigned int nLib) {
    (void)jitOpts; (void)jitVals; (void)nJit; (void)libOpts; (void)libVals; (void)nLib;
    return cuModuleLoadData(lib, code);
}
DLLEXPORT CUresult cuLibraryUnload(CUmodule lib) { return cuModuleUnload(lib); }
DLLEXPORT CUresult cuLibraryGetKernel(CUfunction *pKernel, CUmodule lib, const char *name) {
    return cuModuleGetFunction(pKernel, lib, name);
}
DLLEXPORT CUresult cuLibraryGetModule(CUmodule *pMod, CUmodule lib) {
    if (!pMod || !lib) return CUDA_ERROR_INVALID_VALUE;
    *pMod = lib;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuKernelGetFunction(CUfunction *pFunc, CUfunction kernel) {
    if (!pFunc || !kernel) return CUDA_ERROR_INVALID_VALUE;
    *pFunc = kernel;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuKernelGetAttribute(int *pi, int attrib, CUfunction kernel, CUdevice dev) {
    (void)attrib; (void)kernel; (void)dev;
    if (pi) *pi = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuKernelSetAttribute(int attrib, int val, CUfunction kernel, CUdevice dev) {
    (void)attrib; (void)val; (void)kernel; (void)dev;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuKernelSetCacheConfig(CUfunction kernel, int config, CUdevice dev) {
    (void)kernel; (void)config; (void)dev;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuModuleGetLoadingMode(int *mode) {
    if (mode) *mode = 1; /* CU_MODULE_EAGER_LOADING */
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxGetFlags(unsigned int *flags) { if (flags) *flags = 0; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuCtxGetCacheConfig(int *cfg) { if (cfg) *cfg = 0; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuCtxSetCacheConfig(int cfg) { (void)cfg; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuCtxGetSharedMemConfig(int *cfg) { if (cfg) *cfg = 0; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuCtxSetSharedMemConfig(int cfg) { (void)cfg; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuCtxGetStreamPriorityRange(int *least, int *greatest) {
    if (least) *least = 0;
    if (greatest) *greatest = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetLuid(char *luid, unsigned int *nodeMask, CUdevice dev) {
    if (!luid || !nodeMask || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    memset(luid, 0, 8);
    luid[0] = (char)(dev + 1);
    *nodeMask = 1U;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetByPCIBusId(CUdevice *dev, const char *pciBusId) {
    (void)pciBusId;
    if (!dev || !g_ndevs) return CUDA_ERROR_INVALID_DEVICE;
    *dev = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetP2PAttribute(int *value, int attrib, CUdevice src, CUdevice dst) {
    (void)attrib;
    if (!value) return CUDA_ERROR_INVALID_VALUE;
    *value = (src != dst) ? 1 : 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemcpy(CUdeviceptr dst, CUdeviceptr src, size_t n) {
    uint64_t os = 0, od = 0;
    gcl_drv_buf *bs = find_buf_dev(src, -1, &os);
    gcl_drv_buf *bd = find_buf_dev(dst, -1, &od);
    if (bs && bd) return cuMemcpyDtoD_v2(dst, src, n);
    if (bd && !bs) return cuMemcpyHtoD_v2(dst, (const void *)(uintptr_t)src, n);
    if (bs && !bd) return cuMemcpyDtoH_v2((void *)(uintptr_t)dst, src, n);
    memcpy((void *)(uintptr_t)dst, (const void *)(uintptr_t)src, n);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemcpyAsync(CUdeviceptr dst, CUdeviceptr src, size_t n, CUstream st) {
    (void)st;
    return cuMemcpy(dst, src, n);
}
DLLEXPORT CUresult cuPointerGetAttribute(void *data, int attrib, CUdeviceptr ptr) {
    if (!data) return CUDA_ERROR_INVALID_VALUE;
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_dev(ptr, -1, &off);
    switch (attrib) {
        case 2: /* MEMORY_TYPE: 2=DEVICE, 1=HOST */
            *(int *)data = b ? 2 : 1;
            break;
        case 3: /* DEVICE_POINTER */
            *(CUdeviceptr *)data = ptr;
            break;
        case 4: /* HOST_POINTER */
            *(void **)data = b ? NULL : (void *)(uintptr_t)ptr;
            break;
        case 8: /* DEVICE_ORDINAL */
            *(int *)data = b ? b->dev : g_cur_dev;
            break;
        default:
            *(uint64_t *)data = 0;
            break;
    }
    return CUDA_SUCCESS;
}

/* ===== Dynamic symbol lookup for CUDA 11.3-12.8 ===== */
DLLEXPORT CUresult cuGetProcAddress(const char *symbol, void **pfn, int cudaVersion, uint64_t flags);
DLLEXPORT CUresult cuGetProcAddress_v2(const char *symbol, void **pfn, int cudaVersion, uint64_t flags, int *symbolStatus);
struct gcl_sym { const char *name; void *fn; };
static const struct gcl_sym g_syms[] = {
    { "cuGetProcAddress", (void *)cuGetProcAddress },
    { "cuGetProcAddress_v2", (void *)cuGetProcAddress_v2 },
    { "cuGetExportTable", (void *)cuGetExportTable },
    { "cuLibraryLoadData", (void *)cuLibraryLoadData },
    { "cuLibraryUnload", (void *)cuLibraryUnload },
    { "cuLibraryGetKernel", (void *)cuLibraryGetKernel },
    { "cuLibraryGetModule", (void *)cuLibraryGetModule },
    { "cuKernelGetFunction", (void *)cuKernelGetFunction },
    { "cuKernelGetAttribute", (void *)cuKernelGetAttribute },
    { "cuKernelSetAttribute", (void *)cuKernelSetAttribute },
    { "cuKernelSetCacheConfig", (void *)cuKernelSetCacheConfig },
    { "cuModuleGetLoadingMode", (void *)cuModuleGetLoadingMode },
    { "cuCtxGetFlags", (void *)cuCtxGetFlags },
    { "cuCtxGetCacheConfig", (void *)cuCtxGetCacheConfig },
    { "cuCtxSetCacheConfig", (void *)cuCtxSetCacheConfig },
    { "cuCtxGetSharedMemConfig", (void *)cuCtxGetSharedMemConfig },
    { "cuCtxSetSharedMemConfig", (void *)cuCtxSetSharedMemConfig },
    { "cuCtxGetStreamPriorityRange", (void *)cuCtxGetStreamPriorityRange },
    { "cuDeviceGetLuid", (void *)cuDeviceGetLuid },
    { "cuDeviceGetByPCIBusId", (void *)cuDeviceGetByPCIBusId },
    { "cuDeviceGetP2PAttribute", (void *)cuDeviceGetP2PAttribute },
    { "cuMemcpy", (void *)cuMemcpy },
    { "cuMemcpyAsync", (void *)cuMemcpyAsync },
    { "cuPointerGetAttribute", (void *)cuPointerGetAttribute },
    { "cuInit", (void *)cuInit },
    { "cuDriverGetVersion", (void *)cuDriverGetVersion },
    { "cuDeviceGetCount", (void *)cuDeviceGetCount },
    { "cuDeviceGet", (void *)cuDeviceGet },
    { "cuDeviceGetName", (void *)cuDeviceGetName },
    { "cuDeviceTotalMem", (void *)cuDeviceTotalMem_v2 },
    { "cuDeviceComputeCapability", (void *)cuDeviceComputeCapability },
    { "cuDeviceGetAttribute", (void *)cuDeviceGetAttribute },
    { "cuDeviceGetPCIBusId", (void *)cuDeviceGetPCIBusId },
    { "cuDeviceGetUuid", (void *)cuDeviceGetUuid_v2 },
    { "cuDevicePrimaryCtxRetain", (void *)cuDevicePrimaryCtxRetain },
    { "cuDevicePrimaryCtxRelease", (void *)cuDevicePrimaryCtxRelease },
    { "cuDevicePrimaryCtxReset", (void *)cuDevicePrimaryCtxReset },
    { "cuDevicePrimaryCtxSetFlags", (void *)cuDevicePrimaryCtxSetFlags },
    { "cuDevicePrimaryCtxGetState", (void *)cuDevicePrimaryCtxGetState },
    { "cuCtxCreate", (void *)cuCtxCreate_v2 },
    { "cuCtxDestroy", (void *)cuCtxDestroy_v2 },
    { "cuCtxGetCurrent", (void *)cuCtxGetCurrent },
    { "cuCtxSetCurrent", (void *)cuCtxSetCurrent },
    { "cuCtxPushCurrent", (void *)cuCtxPushCurrent_v2 },
    { "cuCtxPopCurrent", (void *)cuCtxPopCurrent_v2 },
    { "cuCtxGetDevice", (void *)cuCtxGetDevice },
    { "cuCtxGetApiVersion", (void *)cuCtxGetApiVersion },
    { "cuCtxSynchronize", (void *)cuCtxSynchronize },
    { "cuMemGetInfo", (void *)cuMemGetInfo_v2 },
    { "cuMemAlloc", (void *)cuMemAlloc_v2 },
    { "cuMemFree", (void *)cuMemFree_v2 },
    { "cuMemcpyHtoD", (void *)cuMemcpyHtoD_v2 },
    { "cuMemcpyDtoH", (void *)cuMemcpyDtoH_v2 },
    { "cuMemcpyDtoD", (void *)cuMemcpyDtoD_v2 },
    { "cuMemcpyHtoDAsync", (void *)cuMemcpyHtoDAsync_v2 },
    { "cuMemcpyDtoHAsync", (void *)cuMemcpyDtoHAsync_v2 },
    { "cuMemcpyDtoDAsync", (void *)cuMemcpyDtoDAsync_v2 },
    { "cuMemcpyPeer", (void *)cuMemcpyPeer },
    { "cuMemcpyPeerAsync", (void *)cuMemcpyPeerAsync },
    { "cuMemsetD8", (void *)cuMemsetD8_v2 },
    { "cuMemsetD8Async", (void *)cuMemsetD8Async },
    { "cuMemAllocHost", (void *)cuMemAllocHost_v2 },
    { "cuMemFreeHost", (void *)cuMemFreeHost },
    { "cuModuleLoadData", (void *)cuModuleLoadData },
    { "cuModuleLoadDataEx", (void *)cuModuleLoadDataEx },
    { "cuModuleLoadFatBinary", (void *)cuModuleLoadFatBinary },
    { "cuModuleUnload", (void *)cuModuleUnload },
    { "cuModuleGetFunction", (void *)cuModuleGetFunction },
    { "cuLaunchKernel", (void *)cuLaunchKernel },
    { "cuStreamCreate", (void *)cuStreamCreate },
    { "cuStreamDestroy", (void *)cuStreamDestroy_v2 },
    { "cuStreamSynchronize", (void *)cuStreamSynchronize },
    { "cuStreamQuery", (void *)cuStreamQuery },
    { "cuEventCreate", (void *)cuEventCreate },
    { "cuEventDestroy", (void *)cuEventDestroy_v2 },
    { "cuEventRecord", (void *)cuEventRecord },
    { "cuEventSynchronize", (void *)cuEventSynchronize },
    { "cuEventQuery", (void *)cuEventQuery },
    { "cuEventElapsedTime", (void *)cuEventElapsedTime },
    { "cuDeviceCanAccessPeer", (void *)cuDeviceCanAccessPeer },
    { "cuCtxEnablePeerAccess", (void *)cuCtxEnablePeerAccess },
    { "cuCtxDisablePeerAccess", (void *)cuCtxDisablePeerAccess },
    { "cuGetErrorName", (void *)cuGetErrorName },
    { "cuGetErrorString", (void *)cuGetErrorString },
    { NULL, NULL }
};

DLLEXPORT CUresult cuGetProcAddress(const char *symbol, void **pfn, int cudaVersion, uint64_t flags) {
    (void)cudaVersion; (void)flags;
    if (!symbol || !pfn) return CUDA_ERROR_INVALID_VALUE;
    for (int i = 0; g_syms[i].name; i++) {
        if (strcmp(g_syms[i].name, symbol) == 0) {
            *pfn = g_syms[i].fn;
            return CUDA_SUCCESS;
        }
    }
    if (getenv("GCL6_NVCUDA_LOG")) {
        fprintf(stderr, "[nvcuda] MISS sym=%s ver=%d flags=0x%llx\n",
                symbol, cudaVersion, (unsigned long long)flags);
        fflush(stderr);
    }
    *pfn = NULL;
    return CUDA_ERROR_NOT_FOUND;
}
DLLEXPORT CUresult cuGetProcAddress_v2(const char *symbol, void **pfn, int cudaVersion, uint64_t flags, int *symbolStatus) {
    CUresult r = cuGetProcAddress(symbol, pfn, cudaVersion, flags);
    if (symbolStatus) *symbolStatus = (r == CUDA_SUCCESS) ? 0 : 1;
    return r;
}
