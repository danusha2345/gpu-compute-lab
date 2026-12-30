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
typedef void *ze_module_handle_t;
typedef void *ze_kernel_handle_t;
typedef void *ze_module_build_log_handle_t;

#define ZE_STRUCTURE_TYPE_DEVICE_PROPERTIES            0x3u
#define ZE_STRUCTURE_TYPE_CONTEXT_DESC                 0xDu
#define ZE_STRUCTURE_TYPE_COMMAND_QUEUE_DESC           0xEu
#define ZE_STRUCTURE_TYPE_COMMAND_LIST_DESC            0xFu
#define ZE_STRUCTURE_TYPE_FENCE_DESC                   0x12u
#define ZE_STRUCTURE_TYPE_DEVICE_MEM_ALLOC_DESC        0x16u
#define ZE_STRUCTURE_TYPE_HOST_MEM_ALLOC_DESC          0x17u
#define ZE_STRUCTURE_TYPE_MEMORY_ALLOCATION_PROPERTIES 0x18u
#define ZE_STRUCTURE_TYPE_MODULE_DESC                  0x1Au
#define ZE_STRUCTURE_TYPE_KERNEL_DESC                  0x1Cu
#define ZE_STRUCTURE_TYPE_DEVICE_P2P_PROPERTIES        0x1Eu

#define ZE_MODULE_FORMAT_NATIVE 1u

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

typedef struct _ze_module_desc_t {
    uint32_t stype;
    const void *pNext;
    uint32_t format;
    size_t inputSize;
    const uint8_t *pInputModule;
    const char *pBuildFlags;
    const void *pConstants;
} ze_module_desc_t;

typedef struct _ze_kernel_desc_t {
    uint32_t stype;
    const void *pNext;
    uint32_t flags;
    const char *pKernelName;
} ze_kernel_desc_t;

typedef struct _ze_group_count_t {
    uint32_t groupCountX;
    uint32_t groupCountY;
    uint32_t groupCountZ;
} ze_group_count_t;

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
typedef ze_result_t (*pfn_zeModuleCreate)(ze_context_handle_t hContext, ze_device_handle_t hDevice, const ze_module_desc_t *desc, ze_module_handle_t *phModule, ze_module_build_log_handle_t *phBuildLog);
typedef ze_result_t (*pfn_zeModuleDestroy)(ze_module_handle_t hModule);
typedef ze_result_t (*pfn_zeKernelCreate)(ze_module_handle_t hModule, const ze_kernel_desc_t *desc, ze_kernel_handle_t *phKernel);
typedef ze_result_t (*pfn_zeKernelDestroy)(ze_kernel_handle_t hKernel);
typedef ze_result_t (*pfn_zeKernelSetGroupSize)(ze_kernel_handle_t hKernel, uint32_t groupSizeX, uint32_t groupSizeY, uint32_t groupSizeZ);
typedef ze_result_t (*pfn_zeKernelSetArgumentValue)(ze_kernel_handle_t hKernel, uint32_t argIndex, size_t argSize, const void *pArgValue);
typedef ze_result_t (*pfn_zeCommandListAppendLaunchKernel)(ze_command_list_handle_t hCommandList, ze_kernel_handle_t hKernel, const ze_group_count_t *pLaunchFuncArgs, ze_event_handle_t hSignalEvent, uint32_t numWaitEvents, ze_event_handle_t *phWaitEvents);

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

static void put_u16_le(uint8_t *p, uint16_t v)
{
    p[0] = (uint8_t)(v & 0xFFu);
    p[1] = (uint8_t)((v >> 8) & 0xFFu);
}

static void put_u32_le(uint8_t *p, uint32_t v)
{
    p[0] = (uint8_t)(v & 0xFFu);
    p[1] = (uint8_t)((v >> 8) & 0xFFu);
    p[2] = (uint8_t)((v >> 16) & 0xFFu);
    p[3] = (uint8_t)((v >> 24) & 0xFFu);
}

static void put_u64_le(uint8_t *p, uint64_t v)
{
    put_u32_le(p, (uint32_t)(v & 0xFFFFFFFFu));
    put_u32_le(p + 4, (uint32_t)(v >> 32));
}

/* Builds a minimal valid Intel ZEBin ELF64 (EM_INTELGT = 0x00B6) containing
 * `.text.gcl_step` and `.ze_info` metadata for the built-in `gcl_step` kernel. */
static size_t build_gcl_step_zebin(uint8_t *buf, size_t cap)
{
    static const char ze_info[] =
        "version: '1.30'\n"
        "kernels:\n"
        "  - name: gcl_step\n"
        "    execution_env:\n"
        "      grf_count: 128\n"
        "      simd_size: 32\n"
        "    payload_arguments:\n"
        "      - arg_index: 0\n"
        "        offset: 0\n"
        "        size: 8\n"
        "        addrmode: stateless\n"
        "        arg_type: arg_bypointer\n"
        "      - arg_index: 1\n"
        "        offset: 8\n"
        "        size: 4\n"
        "        addrmode: stateless\n"
        "        arg_type: arg_byvalue\n"
        "      - arg_index: 2\n"
        "        offset: 12\n"
        "        size: 4\n"
        "        addrmode: stateless\n"
        "        arg_type: arg_byvalue\n";
    static const char shstrtab[] = "\0.text.gcl_step\0.ze_info\0.shstrtab";
    const size_t text_size = 16;
    const size_t info_size = sizeof(ze_info) - 1;
    const size_t shstr_size = sizeof(shstrtab);

    const size_t off_text = 64;
    const size_t off_info = off_text + text_size;
    const size_t off_shstr = off_info + info_size;
    const size_t shoff = (off_shstr + shstr_size + 7u) & ~(size_t)7u;
    const size_t total = shoff + 4u * 64u;
    uint8_t *sh;

    if (total > cap) {
        return 0;
    }
    memset(buf, 0, total);

    /* ELF64 header */
    buf[0] = 0x7Fu;
    buf[1] = 'E';
    buf[2] = 'L';
    buf[3] = 'F';
    buf[4] = 2u; /* ELFCLASS64 */
    buf[5] = 1u; /* ELFDATA2LSB */
    buf[6] = 1u; /* EV_CURRENT */
    put_u16_le(buf + 16, 1u);      /* ET_REL */
    put_u16_le(buf + 18, 0x00B6u); /* EM_INTELGT */
    put_u32_le(buf + 20, 1u);      /* EV_CURRENT */
    put_u64_le(buf + 40, (uint64_t)shoff);
    put_u16_le(buf + 52, 64u);     /* e_ehsize */
    put_u16_le(buf + 58, 64u);     /* e_shentsize */
    put_u16_le(buf + 60, 4u);      /* e_shnum */
    put_u16_le(buf + 62, 3u);      /* e_shstrndx */

    /* Section data */
    memset(buf + off_text, 0x61, text_size);
    memcpy(buf + off_info, ze_info, info_size);
    memcpy(buf + off_shstr, shstrtab, shstr_size);

    /* Section 0: NULL (already zeroed) */
    /* Section 1: .text.gcl_step (sh_name = 1) */
    sh = buf + shoff + 1u * 64u;
    put_u32_le(sh + 0, 1u);
    put_u32_le(sh + 4, 1u); /* SHT_PROGBITS */
    put_u64_le(sh + 24, (uint64_t)off_text);
    put_u64_le(sh + 32, (uint64_t)text_size);

    /* Section 2: .ze_info (sh_name = 16) */
    sh = buf + shoff + 2u * 64u;
    put_u32_le(sh + 0, 16u);
    put_u32_le(sh + 4, 0xFF000011u); /* SHT_ZEBIN_ZEINFO */
    put_u64_le(sh + 24, (uint64_t)off_info);
    put_u64_le(sh + 32, (uint64_t)info_size);

    /* Section 3: .shstrtab (sh_name = 25) */
    sh = buf + shoff + 3u * 64u;
    put_u32_le(sh + 0, 25u);
    put_u32_le(sh + 4, 3u); /* SHT_STRTAB */
    put_u64_le(sh + 24, (uint64_t)off_shstr);
    put_u64_le(sh + 32, (uint64_t)shstr_size);

    return total;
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
    LOAD_FN(dll, zeModuleCreate);
    LOAD_FN(dll, zeModuleDestroy);
    LOAD_FN(dll, zeKernelCreate);
    LOAD_FN(dll, zeKernelDestroy);
    LOAD_FN(dll, zeKernelSetGroupSize);
    LOAD_FN(dll, zeKernelSetArgumentValue);
    LOAD_FN(dll, zeCommandListAppendLaunchKernel);

    CHECK_ZE(zeInit(0));

    CHECK_ZE(zeDriverGet(&drvCount, NULL));
    if (drvCount != 1) {
        fprintf(stderr, "FAIL: expected 1 driver, got %u\n", drvCount);
        return 1;
    }
    CHECK_ZE(zeDriverGet(&drvCount, &drv));

    CHECK_ZE(zeDeviceGet(drv, &devCount, NULL));
    if (devCount != 19) {
        fprintf(stderr, "FAIL: expected 19 virtual Intel GPUs, got %u\n", devCount);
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

    /* Pure C ABI compute kernel launch (`gcl_step` via ZEBin + CCS queue) */
    {
        uint8_t zebinBuf[1024];
        size_t zebinLen = build_gcl_step_zebin(zebinBuf, sizeof(zebinBuf));
        ze_module_desc_t mdesc;
        ze_module_handle_t module = NULL;
        ze_kernel_desc_t kdesc;
        ze_kernel_handle_t kernel = NULL;
        ze_command_queue_desc_t ccsQDesc;
        ze_command_queue_handle_t ccsQueue = NULL;
        ze_command_list_desc_t ccsLDesc;
        ze_command_list_handle_t ccsList = NULL;
        ze_fence_desc_t ccsFDesc;
        ze_fence_handle_t ccsFence = NULL;
        ze_group_count_t groupCount;
        uint32_t lenWords = (uint32_t)nWords;
        uint32_t steps = 7u;
        uint32_t s;

        if (zebinLen == 0) {
            fprintf(stderr, "FAIL: build_gcl_step_zebin failed\n");
            return 1;
        }

        for (i = 0; i < nWords; i++) {
            hIn[i] = (i * 0x27D4EB2Du) ^ 0x55AA1234u;
            hOut[i] = 0u;
        }

        memset(&mdesc, 0, sizeof(mdesc));
        mdesc.stype = ZE_STRUCTURE_TYPE_MODULE_DESC;
        mdesc.format = ZE_MODULE_FORMAT_NATIVE;
        mdesc.inputSize = zebinLen;
        mdesc.pInputModule = zebinBuf;
        CHECK_ZE(zeModuleCreate(ctx, devs[1], &mdesc, &module, NULL));

        memset(&kdesc, 0, sizeof(kdesc));
        kdesc.stype = ZE_STRUCTURE_TYPE_KERNEL_DESC;
        kdesc.pKernelName = "gcl_step";
        CHECK_ZE(zeKernelCreate(module, &kdesc, &kernel));

        CHECK_ZE(zeKernelSetGroupSize(kernel, 64u, 1u, 1u));
        CHECK_ZE(zeKernelSetArgumentValue(kernel, 0u, sizeof(devBuf), &devBuf));
        CHECK_ZE(zeKernelSetArgumentValue(kernel, 1u, sizeof(lenWords), &lenWords));
        CHECK_ZE(zeKernelSetArgumentValue(kernel, 2u, sizeof(steps), &steps));

        memset(&ccsQDesc, 0, sizeof(ccsQDesc));
        ccsQDesc.stype = ZE_STRUCTURE_TYPE_COMMAND_QUEUE_DESC;
        ccsQDesc.ordinal = 0u; /* CCS compute engine */
        CHECK_ZE(zeCommandQueueCreate(ctx, devs[1], &ccsQDesc, &ccsQueue));

        memset(&ccsLDesc, 0, sizeof(ccsLDesc));
        ccsLDesc.stype = ZE_STRUCTURE_TYPE_COMMAND_LIST_DESC;
        ccsLDesc.commandQueueGroupOrdinal = 0u;
        CHECK_ZE(zeCommandListCreate(ctx, devs[1], &ccsLDesc, &ccsList));

        memset(&ccsFDesc, 0, sizeof(ccsFDesc));
        ccsFDesc.stype = ZE_STRUCTURE_TYPE_FENCE_DESC;
        CHECK_ZE(zeFenceCreate(ccsQueue, &ccsFDesc, &ccsFence));

        groupCount.groupCountX = (uint32_t)(nWords / 64u);
        groupCount.groupCountY = 1u;
        groupCount.groupCountZ = 1u;

        CHECK_ZE(zeCommandListAppendMemoryCopy(ccsList, devBuf, hostIn, bufBytes, NULL, 0, NULL));
        CHECK_ZE(zeCommandListAppendBarrier(ccsList, NULL, 0, NULL));
        CHECK_ZE(zeCommandListAppendLaunchKernel(ccsList, kernel, &groupCount, NULL, 0, NULL));
        CHECK_ZE(zeCommandListAppendBarrier(ccsList, NULL, 0, NULL));
        CHECK_ZE(zeCommandListAppendMemoryCopy(ccsList, hostOut, devBuf, bufBytes, NULL, 0, NULL));
        CHECK_ZE(zeCommandListClose(ccsList));
        CHECK_ZE(zeCommandQueueExecuteCommandLists(ccsQueue, 1u, &ccsList, ccsFence));
        CHECK_ZE(zeFenceHostSynchronize(ccsFence, UINT64_MAX));

        for (i = 0; i < nWords; i++) {
            uint32_t expected = (i * 0x27D4EB2Du) ^ 0x55AA1234u;
            for (s = 0; s < steps; s++) {
                expected = (uint32_t)(expected * 1664525u + 1013904223u) ^ i;
            }
            if (hOut[i] != expected) {
                fprintf(stderr, "FAIL: gcl_step kernel mismatch at word %u: got=0x%08x exp=0x%08x\n",
                        i, hOut[i], expected);
                return 1;
            }
        }
        printf("PASS compute kernel launch: gcl_step on D270 (%zu words, %u steps, bit-exact)\n",
               nWords, steps);

        CHECK_ZE(zeFenceDestroy(ccsFence));
        CHECK_ZE(zeCommandListDestroy(ccsList));
        CHECK_ZE(zeCommandQueueDestroy(ccsQueue));
        CHECK_ZE(zeKernelDestroy(kernel));
        CHECK_ZE(zeModuleDestroy(module));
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

    printf("PASS test_ze_loader (19 GPUs, D270 480GiB, B580, host bridge H2D/D2H, fill, P2P)\n");
    printf("TEST_ZE_LOADER_PASS\n");
    return 0;
}
