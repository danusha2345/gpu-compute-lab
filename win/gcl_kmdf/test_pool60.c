/* Run once per driver, in a fresh process. Compare all POOL60 lines in order.
 * Exit 0 means the probe completed, not that the two drivers agreed.
 * No dereference of peer pointers. Only private pools are modified.
 */
#include <cuda.h>
#include <stdio.h>
#include <stdlib.h>

#define CHECK(call) do { CUresult status_ = (call); if (status_ != CUDA_SUCCESS) { \
    fprintf(stderr, "POOL60_ERROR line=%d rc=%d %s\n", __LINE__, (int)status_, #call); \
    exit(2); } } while (0)

static CUdevice dev[2];
static CUcontext ctx[2];

static CUmemAccessDesc descriptor(int gpu, CUmemAccess_flags flags) {
    CUmemAccessDesc d = {0};
    d.location.type = CU_MEM_LOCATION_TYPE_DEVICE;
    d.location.id = dev[gpu];
    d.flags = flags;
    return d;
}

static void snapshot(CUmemoryPool pool, int owner, int current, const char *kind,
                     const char *step, CUresult set_rc) {
    int rc[2], value[2];
    for (int i = 0; i < 2; ++i) {
        CUmemAccessDesc d = descriptor(i, CU_MEM_ACCESS_FLAGS_PROT_NONE);
        CUmemAccess_flags flags = (CUmemAccess_flags)99;
        rc[i] = (int)cuMemPoolGetAccess(&flags, pool, &d.location);
        value[i] = rc[i] == 0 ? (int)flags : -1;
    }
    printf("POOL60 owner=%d ctx=%d pool=%s op=%s rc=%d get0=%d:%d get1=%d:%d\n",
           owner, current, kind, step, (int)set_rc, rc[0], value[0], rc[1], value[1]);
}

static void probe(int owner, int live) {
    const int peer = 1 - owner;
    const char *kind = live ? "live" : "empty";
    CUmemPoolProps props = {0};
    CUstream stream = NULL;
    CUdeviceptr ptr = 0;
    CUmemoryPool pool;
    props.allocType = CU_MEM_ALLOCATION_TYPE_PINNED;
    props.location.type = CU_MEM_LOCATION_TYPE_DEVICE;
    props.location.id = dev[owner];
    CHECK(cuMemPoolCreate(&pool, &props));
    for (int i=1;i<=3;i++) {
        struct { int value; unsigned guard; } slot={-1,0xdeadbeefU};
        CUmemPool_attribute attr=(CUmemPool_attribute)i;
        CHECK(cuMemPoolGetAttribute(pool,attr,&slot.value));
        printf("POOL60 owner=%d pool=%s attr=%d value=%d guard=%x\n",
               owner,kind,i,slot.value,slot.guard);
        if(slot.guard!=0xdeadbeefU)exit(3);
        int saved=slot.value, next=!saved;
        CHECK(cuMemPoolSetAttribute(pool,attr,&next));
        CHECK(cuMemPoolGetAttribute(pool,attr,&slot.value));
        if(slot.value!=next || slot.guard!=0xdeadbeefU)exit(4);
        CHECK(cuMemPoolSetAttribute(pool,attr,&saved));
    }
    unsigned char src[4096], dst[4096];
    for(int k=0;k<4096;k++){src[k]=(unsigned char)(k*17+owner+3);dst[k]=0;}
    if (live) {
        CHECK(cuStreamCreate(&stream, CU_STREAM_NON_BLOCKING));
        CHECK(cuMemAllocFromPoolAsync(&ptr, 4096, pool, stream));
        CHECK(cuStreamSynchronize(stream));
    }
    if(live) CHECK(cuMemcpyHtoD(ptr,src,sizeof(src)));
    snapshot(pool, owner, owner, kind, "initial", CUDA_SUCCESS);
    CHECK(cuCtxSetCurrent(ctx[peer]));
    snapshot(pool, owner, peer, kind, "foreign_ctx", CUDA_SUCCESS);
    CHECK(cuCtxSetCurrent(ctx[owner]));

    CUmemAccessDesc local = descriptor(owner, CU_MEM_ACCESS_FLAGS_PROT_READWRITE);
    CUmemAccessDesc none = descriptor(peer, CU_MEM_ACCESS_FLAGS_PROT_NONE);
    CUmemAccessDesc rw = descriptor(peer, CU_MEM_ACCESS_FLAGS_PROT_READWRITE);
    CUmemAccessDesc ro = descriptor(peer, CU_MEM_ACCESS_FLAGS_PROT_READ);
    CUmemAccessDesc both[2] = {local, none};
    CUmemAccessDesc revoke = descriptor(owner, CU_MEM_ACCESS_FLAGS_PROT_NONE);
#define SET(label, desc, count) snapshot(pool, owner, owner, kind, label, \
                                       cuMemPoolSetAccess(pool, desc, count))
    SET("local_rw", &local, 1);
    SET("peer_none", &none, 1);
    SET("both", both, 2);
    SET("peer_ro", &ro, 1);
    SET("peer_rw", &rw, 1);
    SET("peer_revoke", &none, 1);
    SET("local_revoke", &revoke, 1);
    SET("local_restore", &local, 1);
#undef SET
    if (live) {
        CHECK(cuMemcpyDtoH(dst,ptr,sizeof(dst)));
        for(int k=0;k<4096;k++)if(dst[k]!=src[k]){fprintf(stderr,"mismatch at %d\n",k);exit(5);}
        printf("POOL60 owner=%d roundtrip=4096\n",owner);
        CHECK(cuMemFreeAsync(ptr, stream));
        CHECK(cuStreamSynchronize(stream));
        CHECK(cuStreamDestroy(stream));
    }
    CHECK(cuMemPoolDestroy(pool));
}

int main(void) {
    int count = 0;
    CHECK(cuInit(0));
    CHECK(cuDeviceGetCount(&count));
    if (count < 2) {
        fprintf(stderr, "POOL60_ERROR need two visible GPUs, got %d\n", count);
        return 2;
    }
    for (int i = 0; i < 2; ++i) {
        char pci[32];
        int supported = 0;
        CHECK(cuDeviceGet(&dev[i], i));
        CHECK(cuDeviceGetPCIBusId(pci, sizeof pci, dev[i]));
        CHECK(cuDeviceGetAttribute(&supported, CU_DEVICE_ATTRIBUTE_MEMORY_POOLS_SUPPORTED, dev[i]));
        printf("POOL60 gpu=%d pci=%s pools=%d\n", i, pci, supported);
        if (!supported) return 2;
        CHECK(cuDevicePrimaryCtxRetain(&ctx[i], dev[i]));
    }
    for (int i = 0; i < 2; ++i) {
        int access = -1, attr = -1;
        CUmemoryPool pool;
        CHECK(cuCtxSetCurrent(ctx[i]));
        CHECK(cuDeviceCanAccessPeer(&access, dev[1-i], dev[i]));
        CHECK(cuDeviceGetP2PAttribute(&attr, CU_DEVICE_P2P_ATTRIBUTE_ACCESS_SUPPORTED,
                                      dev[1-i], dev[i]));
        printf("POOL60 owner=%d accessor=%d can=%d attr=%d\n", i, 1-i, access, attr);
        CHECK(cuDeviceGetDefaultMemPool(&pool, dev[i]));
        snapshot(pool, i, i, "default", "before", CUDA_SUCCESS);
        probe(i, 0);
        probe(i, 1);
        snapshot(pool, i, i, "default", "after", CUDA_SUCCESS);
    }
    CHECK(cuCtxSetCurrent(NULL));
    for (int i = 0; i < 2; ++i) CHECK(cuDevicePrimaryCtxRelease(dev[i]));
    puts("POOL60 complete");
    return 0;
}
