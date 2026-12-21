/* Compare ordered VMM63 records between fresh NVIDIA and GCL processes.
 * Each state shows operation status then GetAccess rc:flags for the two
 * halves of a single map. No data transfers outside explicitly granted RW.
 */
#include <cuda.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CHECK(call) do { CUresult status_ = (call); if (status_ != CUDA_SUCCESS) { \
    fprintf(stderr, "VMM63_ERROR line=%d rc=%d %s\n", __LINE__, (int)status_, #call); \
    exit(2); } } while (0)

static CUdevice dev[2];
static int failed;

static CUmemAccessDesc desc(int i, CUmemAccess_flags flags) {
    CUmemAccessDesc d = {0};
    d.location.type = CU_MEM_LOCATION_TYPE_DEVICE;
    d.location.id = dev[i];
    d.flags = flags;
    return d;
}

static void state(int i, CUdeviceptr base, size_t unit, const char *op, CUresult rc) {
    printf("VMM63 gpu=%d op=%s rc=%d", i, op, (int)rc);
    for (int k = 0; k < 2; k++) {
        for (int peer = 0; peer < 2; peer++) {
            CUmemAccessDesc d = desc(i ^ peer, CU_MEM_ACCESS_FLAGS_PROT_NONE);
            unsigned long long flags = 99;
            CUresult r = cuMemGetAccess(&flags, &d.location, base + k * unit);
            printf(" %c_%s=%d:%d", 'A'+k, peer ? "peer" : "local",
                   (int)r, r == CUDA_SUCCESS ? (int)flags : -1);
        }
    }
    putchar('\n');
}

static unsigned data_check(int i, CUdeviceptr base, size_t unit, CUresult grant, int write, unsigned valid) {
    unsigned passed = 0;
    unsigned char src[4096], dst[4096];
    CUmemAccessDesc d = desc(i, CU_MEM_ACCESS_FLAGS_PROT_READWRITE);
    CUdevice current = -1;
    CHECK(cuCtxGetDevice(&current));
    for (int k = 0; k < 2; k++) {
        CUdeviceptr ptr = base + k * unit;
        unsigned long long first = 0, last = 0;
        const char *status = "skip";
        if ((valid & (1u << k)) && grant == CUDA_SUCCESS && current == dev[i] &&
            cuMemGetAccess(&first, &d.location, ptr) == CUDA_SUCCESS &&
            cuMemGetAccess(&last, &d.location, ptr + sizeof(src) - 1) == CUDA_SUCCESS &&
            first == CU_MEM_ACCESS_FLAGS_PROT_READWRITE && last == first) {
            for (size_t j = 0; j < sizeof(src); ++j)
                src[j] = (unsigned char)(j*31u + (j >> 8) + 71*i + 101*k);
            if (write) CHECK(cuMemcpyHtoD(ptr, src, sizeof(src)));
            memset(dst, 0, sizeof(dst));
            CHECK(cuMemcpyDtoH(dst, ptr, sizeof(dst)));
            CHECK(cuCtxSynchronize());
            status = memcmp(src, dst, sizeof(src)) == 0 ? "ok" : "mismatch";
        }
        if (strcmp(status, "ok") != 0) failed = 1;
        else passed |= 1u << k;
        printf("VMM63 gpu=%d check=%s half=%c bytes=4096 result=%s\n",
               i, write ? "roundtrip" : "preserved", 'A'+k, status);
    }
    return passed;
}

static void probe(int i) {
    CUmemAllocationProp prop = {0};
    CUmemGenericAllocationHandle handle;
    CUdeviceptr base = 0;
    size_t unit = 0;
    CUmemAccessDesc rw = desc(i, CU_MEM_ACCESS_FLAGS_PROT_READWRITE);
    CUmemAccessDesc peer = desc(1-i, CU_MEM_ACCESS_FLAGS_PROT_READWRITE);
    CUmemAccessDesc off = desc(i, CU_MEM_ACCESS_FLAGS_PROT_NONE);
    CUmemAccessDesc peer_off = desc(1-i, CU_MEM_ACCESS_FLAGS_PROT_NONE);
    prop.type = CU_MEM_ALLOCATION_TYPE_PINNED;
    prop.location = rw.location;
    CHECK(cuMemGetAllocationGranularity(&unit, &prop, CU_MEM_ALLOC_GRANULARITY_MINIMUM));
    if (unit < 4096 || unit > 64u*1024u*1024u) exit(2);
    const size_t total = 2*unit;
    printf("VMM63 gpu=%d granularity=%llu\n", i, (unsigned long long)unit);
    CHECK(cuMemCreate(&handle, total, &prop, 0));
    CHECK(cuMemAddressReserve(&base, total, 0, 0, 0));
    state(i, base, unit, "reserved", CUDA_SUCCESS);
    CHECK(cuMemMap(base, total, 0, handle, 0));
    state(i, base, unit, "mapped", CUDA_SUCCESS);

    CUresult grant = cuMemSetAccess(base, total, &rw, 1);
    state(i, base, unit, "local_rw", grant);
    unsigned written = data_check(i, base, unit, grant, 1, 3u);
    state(i, base, unit, "remote_rw", cuMemSetAccess(base, total, &peer, 1));
    state(i, base, unit, "remote_reset", cuMemSetAccess(base, total, &peer_off, 1));
    state(i, base, unit, "reset_B", cuMemSetAccess(base+unit, unit, &off, 1));
    state(i, base, unit, "restore_B", cuMemSetAccess(base+unit, unit, &rw, 1));
    state(i, base, unit, "reset_all", cuMemSetAccess(base, total, &off, 1));
    state(i, base, unit, "restore_A", cuMemSetAccess(base, unit, &rw, 1));
    CUresult restore = cuMemSetAccess(base, total, &rw, 1);
    state(i, base, unit, "restore_all", restore);
    data_check(i, base, unit, restore, 0, written);

    CHECK(cuMemUnmap(base, total));
    state(i, base, unit, "unmapped", CUDA_SUCCESS);
    state(i, base, unit, "unmapped_set", cuMemSetAccess(base, total, &rw, 1));
    CHECK(cuMemMap(base, total, 0, handle, 0));
    state(i, base, unit, "remapped", CUDA_SUCCESS);
    CHECK(cuMemUnmap(base, total));
    CHECK(cuMemRelease(handle));
    CHECK(cuMemAddressFree(base, total));
}

int main(void) {
    int count = 0;
    CUcontext ctx[2];
    setvbuf(stdout, NULL, _IONBF, 0);
    CHECK(cuInit(0));
    CHECK(cuDeviceGetCount(&count));
    if (count < 2) {
        fprintf(stderr, "VMM63_ERROR need two visible GPUs, got %d\n", count);
        return 2;
    }
    for (int i = 0; i < 2; ++i) {
        char pci[32];
        int supported = 0;
        CHECK(cuDeviceGet(&dev[i], i));
        CHECK(cuDeviceGetPCIBusId(pci, sizeof pci, dev[i]));
        CHECK(cuDeviceGetAttribute(&supported, CU_DEVICE_ATTRIBUTE_VIRTUAL_MEMORY_MANAGEMENT_SUPPORTED, dev[i]));
        printf("VMM63 gpu=%d pci=%s vmm=%d\n", i, pci, supported);
        if (!supported) return 2;
        CHECK(cuDevicePrimaryCtxRetain(&ctx[i], dev[i]));
    }
    for (int i = 0; i < 2; ++i) {
        CHECK(cuCtxSetCurrent(ctx[i]));
        probe(i);
    }
    CHECK(cuCtxSetCurrent(NULL));
    for (int i = 0; i < 2; ++i) CHECK(cuDevicePrimaryCtxRelease(dev[i]));
    printf("VMM63 complete data_errors=%d\n", failed);
    return failed;
}
