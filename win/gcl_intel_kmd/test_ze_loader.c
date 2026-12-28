#ifdef _WIN32
#define _CRT_SECURE_NO_WARNINGS
#include <windows.h>
typedef HMODULE gcl_lib_t;
#define GCL_LIB_OPEN(p)       LoadLibraryA(p)
#define GCL_LIB_SYM(m, n)     ((void *)(uintptr_t)GetProcAddress((m), (n)))
#define GCL_LIB_CLOSE(m)      FreeLibrary(m)
#define GCL_SET_ENV(k, v)     _putenv(k "=" v)
#else
#define _POSIX_C_SOURCE 200809L
#include <dlfcn.h>
typedef void *gcl_lib_t;
#define GCL_LIB_OPEN(p)       dlopen((p), RTLD_NOW)
#define GCL_LIB_SYM(m, n)     dlsym((m), (n))
#define GCL_LIB_CLOSE(m)      dlclose(m)
#define GCL_SET_ENV(k, v)     setenv((k), (v), 1)
#endif
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef uint32_t ze_result_t;
#define ZE_RESULT_SUCCESS 0x00000000u

typedef void *ze_driver_handle_t;
typedef void *ze_device_handle_t;
typedef void *ze_context_handle_t;
typedef void *ze_command_queue_handle_t;
typedef void *ze_command_list_handle_t;
typedef void *ze_fence_handle_t;
typedef void *ze_event_handle_t;

#define ZE_STRUCTURE_TYPE_DEVICE_PROPERTIES            0x3u
#define ZE_STRUCTURE_TYPE_CONTEXT_DESC                 0xDu
#define ZE_STRUCTURE_TYPE_COMMAND_QUEUE_DESC           0xEu
#define ZE_STRUCTURE_TYPE_COMMAND_LIST_DESC            0xFu
#define ZE_STRUCTURE_TYPE_FENCE_DESC                   0x12u
#define ZE_STRUCTURE_TYPE_DEVICE_MEM_ALLOC_DESC        0x16u
#define ZE_STRUCTURE_TYPE_HOST_MEM_ALLOC_DESC          0x17u
#define ZE_STRUCTURE_TYPE_MEMORY_ALLOCATION_PROPERTIES 0x18u
#define ZE_STRUCTURE_TYPE_DEVICE_P2P_PROPERTIES        0x1Eu

#define ZE_MEMORY_TYPE_HOST   1u
#define ZE_MEMORY_TYPE_DEVICE 2u

#define ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS  (1u << 0)
#define ZE_DEVICE_P2P_PROPERTY_FLAG_ATOMICS (1u << 1)
#define ZE_DEVICE_P2P_PROPERTY_FLAG_XELINK  (1u << 2)

typedef struct _ze_device_uuid_t {
    uint8_t id[16];
} ze_device_uuid_t;

typedef struct _ze_device_properties_t {
    uint32_t stype;
    void *pNext;
    uint32_t type;
    uint32_t vendorId;
    uint32_t deviceId;
    uint32_t flags;
    uint32_t subdeviceId;
    uint32_t coreClockRate;
    uint64_t maxMemAllocSize;
    uint32_t maxHardwareContexts;
    uint32_t maxCommandQueuePriority;
    uint32_t numThreadsPerEU;
    uint32_t physicalEUSimdWidth;
    uint32_t numEUsPerSubslice;
    uint32_t numSubslicesPerSlice;
    uint32_t numSlices;
    uint64_t timerResolution;
    uint32_t timestampValidBits;
    uint32_t kernelTimestampValidBits;
    ze_device_uuid_t uuid;
    char name[256];
} ze_device_properties_t;

typedef struct _ze_device_p2p_properties_t {
    uint32_t stype;
    void *pNext;
    uint32_t flags;
} ze_device_p2p_properties_t;

typedef struct _ze_context_desc_t {
    uint32_t stype;
    const void *pNext;
    uint32_t flags;
} ze_context_desc_t;

typedef struct _ze_command_queue_desc_t {
    uint32_t stype;
    const void *pNext;
    uint32_t ordinal;
    uint32_t index;
    uint32_t flags;
    uint32_t mode;
    uint32_t priority;
} ze_command_queue_desc_t;

typedef struct _ze_command_list_desc_t {
    uint32_t stype;
    const void *pNext;
    uint32_t commandQueueGroupOrdinal;
    uint32_t flags;
} ze_command_list_desc_t;

typedef struct _ze_fence_desc_t {
    uint32_t stype;
    const void *pNext;
    uint32_t flags;
} ze_fence_desc_t;

typedef struct _ze_device_mem_alloc_desc_t {
    uint32_t stype;
    const void *pNext;
    uint32_t flags;
    uint32_t ordinal;
} ze_device_mem_alloc_desc_t;

typedef struct _ze_host_mem_alloc_desc_t {
    uint32_t stype;
    const void *pNext;
    uint32_t flags;
} ze_host_mem_alloc_desc_t;

typedef struct _ze_memory_allocation_properties_t {
    uint32_t stype;
    void *pNext;
    uint32_t type;
    uint64_t id;
    uint64_t pageSize;
} ze_memory_allocation_properties_t;

typedef ze_result_t (*pfn_zeInit)(uint32_t flags);
typedef ze_result_t (*pfn_zeDriverGet)(uint32_t *pCount, ze_driver_handle_t *phDrivers);
typedef ze_result_t (*pfn_zeDeviceGet)(ze_driver_handle_t hDriver, uint32_t *pCount, ze_device_handle_t *phDevices);
typedef ze_result_t (*pfn_zeDeviceGetProperties)(ze_device_handle_t hDevice, ze_device_properties_t *pDeviceProperties);
typedef ze_result_t (*pfn_zeDeviceCanAccessPeer)(ze_device_handle_t hDevice, ze_device_handle_t hPeerDevice, uint8_t *pValue);
typedef ze_result_t (*pfn_zeDeviceGetP2PProperties)(ze_device_handle_t hDevice, ze_device_handle_t hPeerDevice, ze_device_p2p_properties_t *pP2PProperties);
typedef ze_result_t (*pfn_zeContextCreate)(ze_driver_handle_t hDriver, const ze_context_desc_t *desc, ze_context_handle_t *phContext);
typedef ze_result_t (*pfn_zeContextDestroy)(ze_context_handle_t hContext);
typedef ze_result_t (*pfn_zeMemAllocDevice)(ze_context_handle_t hContext, const ze_device_mem_alloc_desc_t *device_desc, size_t size, size_t alignment, ze_device_handle_t hDevice, void **pptr);
typedef ze_result_t (*pfn_zeMemAllocHost)(ze_context_handle_t hContext, const ze_host_mem_alloc_desc_t *host_desc, size_t size, size_t alignment, void **pptr);
typedef ze_result_t (*pfn_zeMemGetAllocProperties)(ze_context_handle_t hContext, const void *ptr, ze_memory_allocation_properties_t *pMemAllocProperties, ze_device_handle_t *phDevice);
typedef ze_result_t (*pfn_zeMemFree)(ze_context_handle_t hContext, void *ptr);
typedef ze_result_t (*pfn_zeCommandQueueCreate)(ze_context_handle_t hContext, ze_device_handle_t hDevice, const ze_command_queue_desc_t *desc, ze_command_queue_handle_t *phCommandQueue);
typedef ze_result_t (*pfn_zeCommandQueueDestroy)(ze_command_queue_handle_t hCommandQueue);
typedef ze_result_t (*pfn_zeCommandQueueExecuteCommandLists)(ze_command_queue_handle_t hCommandQueue, uint32_t numCommandLists, ze_command_list_handle_t *phCommandLists, ze_fence_handle_t hFence);
typedef ze_result_t (*pfn_zeCommandListCreate)(ze_context_handle_t hContext, ze_device_handle_t hDevice, const ze_command_list_desc_t *desc, ze_command_list_handle_t *phCommandList);
typedef ze_result_t (*pfn_zeCommandListDestroy)(ze_command_list_handle_t hCommandList);
typedef ze_result_t (*pfn_zeCommandListClose)(ze_command_list_handle_t hCommandList);
typedef ze_result_t (*pfn_zeCommandListReset)(ze_command_list_handle_t hCommandList);
typedef ze_result_t (*pfn_zeCommandListAppendMemoryCopy)(ze_command_list_handle_t hCommandList, void *dstptr, const void *srcptr, size_t size, ze_event_handle_t hSignalEvent, uint32_t numWaitEvents, ze_event_handle_t *phWaitEvents);
typedef ze_result_t (*pfn_zeCommandListAppendMemoryFill)(ze_command_list_handle_t hCommandList, void *ptr, const void *pattern, size_t pattern_size, size_t size, ze_event_handle_t hSignalEvent, uint32_t numWaitEvents, ze_event_handle_t *phWaitEvents);
typedef ze_result_t (*pfn_zeCommandListAppendBarrier)(ze_command_list_handle_t hCommandList, ze_event_handle_t hSignalEvent, uint32_t numWaitEvents, ze_event_handle_t *phWaitEvents);
typedef ze_result_t (*pfn_zeFenceCreate)(ze_command_queue_handle_t hCommandQueue, const ze_fence_desc_t *desc, ze_fence_handle_t *phFence);
typedef ze_result_t (*pfn_zeFenceHostSynchronize)(ze_fence_handle_t hFence, uint64_t timeout);
typedef ze_result_t (*pfn_zeFenceReset)(ze_fence_handle_t hFence);
typedef ze_result_t (*pfn_zeFenceDestroy)(ze_fence_handle_t hFence);

#define CHECK_ZE(expr) do { \
    ze_result_t _rc = (expr); \
    if (_rc != ZE_RESULT_SUCCESS) { \
        fprintf(stderr, "FAIL: %s returned 0x%08x\n", #expr, _rc); \
        return 1; \
    } \
} while (0)

#define LOAD_FN(mod, name) \
    pfn_##name name = (pfn_##name)(uintptr_t)GCL_LIB_SYM((mod), #name); \
    if (!(name)) { \
        fprintf(stderr, "FAIL: missing export %s\n", #name); \
        return 1; \
    }

static gcl_lib_t load_intel_lib(const char *explicitPath)
{
    if (explicitPath && explicitPath[0] != '\0') {
        gcl_lib_t h = GCL_LIB_OPEN(explicitPath);
        if (h) {
            printf("Loaded Level Zero runtime: %s\n", explicitPath);
            return h;
        }
    }
    const char *candidates[] = {
#ifdef _WIN32
        "..\\..\\target\\release\\gcl_intel_rs.dll",
        "..\\..\\target\\debug\\gcl_intel_rs.dll",
        "..\\gcl_intel_rs\\target\\release\\gcl_intel_rs.dll",
        "..\\gcl_intel_rs\\target\\debug\\gcl_intel_rs.dll",
        "gcl_intel_rs.dll",
#else
        "../../target/release/libgcl_intel_rs.so",
        "../../target/debug/libgcl_intel_rs.so",
        "../gcl_intel_rs/target/release/libgcl_intel_rs.so",
        "../gcl_intel_rs/target/debug/libgcl_intel_rs.so",
        "./libgcl_intel_rs.so",
        "libgcl_intel_rs.so",
#endif
    };
    for (size_t i = 0; i < sizeof(candidates) / sizeof(candidates[0]); ++i) {
        gcl_lib_t h = GCL_LIB_OPEN(candidates[i]);
        if (h) {
            printf("Loaded Level Zero runtime: %s\n", candidates[i]);
            return h;
        }
    }
    return NULL;
}

int main(int argc, char **argv)
{
    const char *libPath = (argc > 1) ? argv[1] : NULL;
    gcl_lib_t dll;
    uint32_t drvCount = 0, devCount = 0, i;
    ze_driver_handle_t drv = NULL;
    ze_device_handle_t devs[32];
    ze_device_properties_t d270Props, b580Props;
    ze_context_desc_t ctxDesc;
    ze_context_handle_t ctx = NULL;
    ze_host_mem_alloc_desc_t hdesc;
    ze_device_mem_alloc_desc_t ddesc;
    void *hostIn = NULL, *hostOut = NULL, *devBuf = NULL;
    uint32_t *hIn = NULL, *hOut = NULL;
    ze_command_queue_desc_t qdesc;
    ze_command_queue_handle_t queue = NULL;
    ze_command_list_desc_t ldesc;
    ze_command_list_handle_t cmdList = NULL;
    ze_fence_desc_t fdesc;
    ze_fence_handle_t fence = NULL;
    ze_memory_allocation_properties_t allocProps;
    ze_device_handle_t ownerDev = NULL;
    uint8_t canPeer = 0;
    ze_device_p2p_properties_t p2pProps;
    const size_t nWords = 256;
    const size_t bufBytes = nWords * sizeof(uint32_t);
    const uint32_t fillPat = 0xCAFEBABEu;

    GCL_SET_ENV("GCL_INTEL_VIRTUAL_XE", "1");
    GCL_SET_ENV("GCL_INTEL_BACKEND", "virtual");

    dll = load_intel_lib(libPath);
    if (!dll) {
#ifdef _WIN32
        fprintf(stderr, "FAIL: LoadLibraryA(gcl_intel_rs.dll) failed (err=%lu)\n", GetLastError());
#else
        fprintf(stderr, "FAIL: dlopen(libgcl_intel_rs.so) failed: %s\n", dlerror());
#endif
        return 1;
    }

    LOAD_FN(dll, zeInit);
    LOAD_FN(dll, zeDriverGet);
    LOAD_FN(dll, zeDeviceGet);
    LOAD_FN(dll, zeDeviceGetProperties);
    LOAD_FN(dll, zeDeviceCanAccessPeer);
    LOAD_FN(dll, zeDeviceGetP2PProperties);
    LOAD_FN(dll, zeContextCreate);
    LOAD_FN(dll, zeContextDestroy);
    LOAD_FN(dll, zeMemAllocDevice);
    LOAD_FN(dll, zeMemAllocHost);
    LOAD_FN(dll, zeMemGetAllocProperties);
    LOAD_FN(dll, zeMemFree);
    LOAD_FN(dll, zeCommandQueueCreate);
    LOAD_FN(dll, zeCommandQueueDestroy);
    LOAD_FN(dll, zeCommandQueueExecuteCommandLists);
    LOAD_FN(dll, zeCommandListCreate);
    LOAD_FN(dll, zeCommandListDestroy);
    LOAD_FN(dll, zeCommandListClose);
    LOAD_FN(dll, zeCommandListReset);
    LOAD_FN(dll, zeCommandListAppendMemoryCopy);
    LOAD_FN(dll, zeCommandListAppendMemoryFill);
    LOAD_FN(dll, zeCommandListAppendBarrier);
    LOAD_FN(dll, zeFenceCreate);
    LOAD_FN(dll, zeFenceHostSynchronize);
    LOAD_FN(dll, zeFenceReset);
    LOAD_FN(dll, zeFenceDestroy);

    CHECK_ZE(zeInit(0));

    CHECK_ZE(zeDriverGet(&drvCount, NULL));
    if (drvCount != 1) {
        fprintf(stderr, "FAIL: expected 1 driver, got %u\n", drvCount);
        return 1;
    }
    CHECK_ZE(zeDriverGet(&drvCount, &drv));

    CHECK_ZE(zeDeviceGet(drv, &devCount, NULL));
    if (devCount != 16) {
        fprintf(stderr, "FAIL: expected 16 virtual Intel GPUs, got %u\n", devCount);
        return 1;
    }
    memset(devs, 0, sizeof(devs));
    CHECK_ZE(zeDeviceGet(drv, &devCount, devs));

    memset(&d270Props, 0, sizeof(d270Props));
    d270Props.stype = ZE_STRUCTURE_TYPE_DEVICE_PROPERTIES;
    CHECK_ZE(zeDeviceGetProperties(devs[1], &d270Props));
    if (d270Props.vendorId != 0x8086u || d270Props.deviceId != 0xD271u ||
        d270Props.maxMemAllocSize != (480ULL * 1024ULL * 1024ULL * 1024ULL)) {
        fprintf(stderr, "FAIL: D270 480GiB mismatch: vid=0x%x did=0x%x vram=%llu\n",
                d270Props.vendorId, d270Props.deviceId, (unsigned long long)d270Props.maxMemAllocSize);
        return 1;
    }

    memset(&b580Props, 0, sizeof(b580Props));
    b580Props.stype = ZE_STRUCTURE_TYPE_DEVICE_PROPERTIES;
    CHECK_ZE(zeDeviceGetProperties(devs[4], &b580Props));
    if (b580Props.vendorId != 0x8086u || b580Props.deviceId != 0xE20Bu ||
        b580Props.maxMemAllocSize != (12ULL * 1024ULL * 1024ULL * 1024ULL)) {
        fprintf(stderr, "FAIL: B580 mismatch: vid=0x%x did=0x%x vram=%llu\n",
                b580Props.vendorId, b580Props.deviceId, (unsigned long long)b580Props.maxMemAllocSize);
        return 1;
    }
    printf("PASS devices=%u D270='%s' B580='%s'\n", devCount, d270Props.name, b580Props.name);

    memset(&ctxDesc, 0, sizeof(ctxDesc));
    ctxDesc.stype = ZE_STRUCTURE_TYPE_CONTEXT_DESC;
    CHECK_ZE(zeContextCreate(drv, &ctxDesc, &ctx));

    memset(&hdesc, 0, sizeof(hdesc));
    hdesc.stype = ZE_STRUCTURE_TYPE_HOST_MEM_ALLOC_DESC;
    CHECK_ZE(zeMemAllocHost(ctx, &hdesc, 4096, 64, &hostIn));
    CHECK_ZE(zeMemAllocHost(ctx, &hdesc, 4096, 64, &hostOut));

    memset(&ddesc, 0, sizeof(ddesc));
    ddesc.stype = ZE_STRUCTURE_TYPE_DEVICE_MEM_ALLOC_DESC;
    CHECK_ZE(zeMemAllocDevice(ctx, &ddesc, 4096, 64, devs[1], &devBuf));

    memset(&allocProps, 0, sizeof(allocProps));
    allocProps.stype = ZE_STRUCTURE_TYPE_MEMORY_ALLOCATION_PROPERTIES;
    CHECK_ZE(zeMemGetAllocProperties(ctx, hostIn, &allocProps, &ownerDev));
    if (allocProps.type != ZE_MEMORY_TYPE_HOST) {
        fprintf(stderr, "FAIL: expected host alloc type, got %u\n", allocProps.type);
        return 1;
    }

    hIn = (uint32_t *)hostIn;
    hOut = (uint32_t *)hostOut;
    for (i = 0; i < nWords; i++) {
        hIn[i] = (i * 0x9E3779B9u) ^ 0x13572468u;
        hOut[i] = 0u;
    }

    memset(&qdesc, 0, sizeof(qdesc));
    qdesc.stype = ZE_STRUCTURE_TYPE_COMMAND_QUEUE_DESC;
    qdesc.ordinal = 1; /* BCS copy engine */
    CHECK_ZE(zeCommandQueueCreate(ctx, devs[1], &qdesc, &queue));

    memset(&ldesc, 0, sizeof(ldesc));
    ldesc.stype = ZE_STRUCTURE_TYPE_COMMAND_LIST_DESC;
    CHECK_ZE(zeCommandListCreate(ctx, devs[1], &ldesc, &cmdList));

    memset(&fdesc, 0, sizeof(fdesc));
    fdesc.stype = ZE_STRUCTURE_TYPE_FENCE_DESC;
    CHECK_ZE(zeFenceCreate(queue, &fdesc, &fence));

    /* H2D -> barrier -> D2H */
    CHECK_ZE(zeCommandListAppendMemoryCopy(cmdList, devBuf, hostIn, bufBytes, NULL, 0, NULL));
    CHECK_ZE(zeCommandListAppendBarrier(cmdList, NULL, 0, NULL));
    CHECK_ZE(zeCommandListAppendMemoryCopy(cmdList, hostOut, devBuf, bufBytes, NULL, 0, NULL));
    CHECK_ZE(zeCommandListClose(cmdList));
    CHECK_ZE(zeCommandQueueExecuteCommandLists(queue, 1, &cmdList, fence));
    CHECK_ZE(zeFenceHostSynchronize(fence, UINT64_MAX));

    for (i = 0; i < nWords; i++) {
        uint32_t expected = (i * 0x9E3779B9u) ^ 0x13572468u;
        if (hOut[i] != expected) {
            fprintf(stderr, "FAIL: H2D->D2H mismatch at word %u: got=0x%08x exp=0x%08x\n",
                    i, hOut[i], expected);
            return 1;
        }
    }

    /* MemoryFill -> barrier -> D2H */
    CHECK_ZE(zeFenceReset(fence));
    CHECK_ZE(zeCommandListReset(cmdList));
    CHECK_ZE(zeCommandListAppendMemoryFill(cmdList, devBuf, &fillPat, sizeof(fillPat), bufBytes, NULL, 0, NULL));
    CHECK_ZE(zeCommandListAppendBarrier(cmdList, NULL, 0, NULL));
    CHECK_ZE(zeCommandListAppendMemoryCopy(cmdList, hostOut, devBuf, bufBytes, NULL, 0, NULL));
    CHECK_ZE(zeCommandListClose(cmdList));
    CHECK_ZE(zeCommandQueueExecuteCommandLists(queue, 1, &cmdList, fence));
    CHECK_ZE(zeFenceHostSynchronize(fence, UINT64_MAX));

    for (i = 0; i < nWords; i++) {
        if (hOut[i] != fillPat) {
            fprintf(stderr, "FAIL: MemoryFill mismatch at word %u: got=0x%08x exp=0x%08x\n",
                    i, hOut[i], fillPat);
            return 1;
        }
    }

    /* P2P checks */
    CHECK_ZE(zeDeviceCanAccessPeer(devs[0], devs[1], &canPeer));
    if (!canPeer) {
        fprintf(stderr, "FAIL: expected D270[0] <-> D270[1] peer access\n");
        return 1;
    }
    memset(&p2pProps, 0, sizeof(p2pProps));
    p2pProps.stype = ZE_STRUCTURE_TYPE_DEVICE_P2P_PROPERTIES;
    CHECK_ZE(zeDeviceGetP2PProperties(devs[0], devs[1], &p2pProps));
    if ((p2pProps.flags & ZE_DEVICE_P2P_PROPERTY_FLAG_XELINK) == 0u) {
        fprintf(stderr, "FAIL: expected XeLink P2P flag between D270 devices, got 0x%x\n", p2pProps.flags);
        return 1;
    }

    CHECK_ZE(zeDeviceCanAccessPeer(devs[1], devs[4], &canPeer));
    if (!canPeer) {
        fprintf(stderr, "FAIL: expected D270 <-> B580 peer access\n");
        return 1;
    }
    memset(&p2pProps, 0, sizeof(p2pProps));
    p2pProps.stype = ZE_STRUCTURE_TYPE_DEVICE_P2P_PROPERTIES;
    CHECK_ZE(zeDeviceGetP2PProperties(devs[1], devs[4], &p2pProps));
    if ((p2pProps.flags & ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS) == 0u) {
        fprintf(stderr, "FAIL: expected ACCESS P2P flag between D270 and B580\n");
        return 1;
    }

    CHECK_ZE(zeFenceDestroy(fence));
    CHECK_ZE(zeCommandListDestroy(cmdList));
    CHECK_ZE(zeCommandQueueDestroy(queue));
    CHECK_ZE(zeMemFree(ctx, devBuf));
    CHECK_ZE(zeMemFree(ctx, hostIn));
    CHECK_ZE(zeMemFree(ctx, hostOut));
    CHECK_ZE(zeContextDestroy(ctx));
    GCL_LIB_CLOSE(dll);

    printf("PASS test_ze_loader (16 GPUs, D270 480GiB, B580, host bridge H2D/D2H, fill, P2P)\n");
    printf("TEST_ZE_LOADER_PASS\n");
    return 0;
}
