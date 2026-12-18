#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "gcl6_uapi.h"

static int gcl_req(HANDLE h, uint64_t op, uint64_t a0, uint64_t *v2, uint64_t *v3, uint64_t *v4) {
    uint64_t hdr[8] = { GCL6_MAGIC, op, a0, 0, 0, 0, 0, 0 };
    uint64_t rep[8] = { 0 };
    GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0 };
    DWORD ret = 0;
    if (!DeviceIoControl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL)) {
        printf("IOCTL_GCL6_REQ op=%llu failed err=%lu\n", (unsigned long long)op, GetLastError());
        return -1;
    }
    if (v2) *v2 = rep[2];
    if (v3) *v3 = rep[3];
    if (v4) *v4 = rep[4];
    return 0;
}

int main(void) {
    HANDLE h = CreateFileA("\\\\.\\GclKmdf", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) {
        printf("CreateFile \\\\.\\GclKmdf failed err=%lu\n", GetLastError());
        return 1;
    }
    uint64_t tot = 0, fre = 0, bid = 0, va = 0, bar0 = 0, xfer_pa = 0, ring_pa = 0, boot0 = 0;
    if (gcl_req(h, GCL6_OP_INIT, 65536, NULL, NULL, NULL) != 0) return 2;
    if (gcl_req(h, GCL6_OP_MEM_INFO, 0, &tot, &fre, NULL) != 0) return 3;
    if (gcl_req(h, GCL6_OP_HW_INFO, 0, &bar0, &xfer_pa, &ring_pa) != 0) return 4;
    if (gcl_req(h, GCL6_OP_READ_BOOT0, 0, &boot0, NULL, NULL) != 0) return 5;
    if (gcl_req(h, GCL6_OP_ALLOC_VRAM, 64ULL << 20, &bid, NULL, NULL) != 0) return 6;
    if (gcl_req(h, GCL6_OP_BUF_VA, bid, &va, NULL, NULL) != 0) return 7;

    GCL6_LAUNCH_BATCH batch;
    memset(&batch, 0, sizeof(batch));
    batch.magic = GCL6_MAGIC;
    batch.count = 64;
    batch.pad = GCL6_LAUNCH_BATCH_SYNC;
    DWORD ret = 0;
    if (!DeviceIoControl(h, IOCTL_GCL6_LAUNCH_BATCH, &batch, sizeof(batch), &batch, sizeof(batch), &ret, NULL)) {
        printf("LAUNCH_BATCH failed err=%lu\n", GetLastError());
        return 8;
    }

    size_t sz = 4ULL << 20;
    uint8_t *src = (uint8_t *)malloc(sz);
    uint8_t *dst = (uint8_t *)malloc(sz);
    for (size_t i = 0; i < sz; i++) src[i] = (uint8_t)(i * 131U + 7U);
    memset(dst, 0, sz);

    GCL6_VRAM_XFER xf = { GCL6_MAGIC, (uint32_t)bid, GCL6_XFER_STAGE_H2D, 0, sz, (uint64_t)(uintptr_t)src, 0 };
    if (!DeviceIoControl(h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL)) return 9;
    GCL6_VRAM_XFER xf2 = { GCL6_MAGIC, (uint32_t)bid, GCL6_XFER_STAGE_D2H, 0, sz, (uint64_t)(uintptr_t)dst, 0 };
    if (!DeviceIoControl(h, IOCTL_GCL6_VRAM_XFER, &xf2, sizeof(xf2), &xf2, sizeof(xf2), &ret, NULL)) return 10;
    if (memcmp(src, dst, sz) != 0) { printf("XFER roundtrip mismatch!\n"); return 11; }

    gcl_req(h, GCL6_OP_FREE, bid, NULL, NULL, NULL);
    printf("WIN_KMDF_C1_PASS bar0=%llu xfer_pa=0x%llx ring_pa=0x%llx boot0=0x%llx roundtrip=4MB_OK batch_seq=%llu\n",
           (unsigned long long)bar0, (unsigned long long)xfer_pa, (unsigned long long)ring_pa,
           (unsigned long long)boot0, (unsigned long long)batch.rep[1]);
    free(src); free(dst);
    CloseHandle(h);
    return 0;
}
