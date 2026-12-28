#ifdef _WIN32
#define _CRT_SECURE_NO_WARNINGS
#include <windows.h>
typedef HMODULE gcl_lib_t;
#define GCL_LIB_OPEN(p)    LoadLibraryA(p)
#define GCL_LIB_SYM(m, n)  ((void *)(uintptr_t)GetProcAddress((m), (n)))
#define GCL_LIB_CLOSE(m)   FreeLibrary(m)
#else
#include <dlfcn.h>
typedef void *gcl_lib_t;
#define GCL_LIB_OPEN(p)    dlopen((p), RTLD_NOW)
#define GCL_LIB_SYM(m, n)  dlsym((m), (n))
#define GCL_LIB_CLOSE(m)   dlclose(m)
#endif
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef int32_t hipError_t;
#define hipSuccess 0

#define hipMemcpyHostToHost     0
#define hipMemcpyHostToDevice   1
#define hipMemcpyDeviceToHost   2
#define hipMemcpyDeviceToDevice 3
#define hipMemcpyDefault        4

#define GIB_U64 (1024ULL * 1024ULL * 1024ULL)

typedef struct hipDeviceProp_t {
    char     name[256];
    uint64_t totalGlobalMem;
    size_t   sharedMemPerBlock;
    int32_t  regsPerBlock;
    int32_t  warpSize;
    int32_t  maxThreadsPerBlock;
    int32_t  maxThreadsDim[3];
    int32_t  maxGridSize[3];
    int32_t  clockRate;
    int32_t  multiProcessorCount;
    int32_t  pciVendorId;
    int32_t  pciDeviceId;
    int32_t  gcnArch;
    char     gcnArchName[256];
    int32_t  isMultiGpuBoard;
} hipDeviceProp_t;

typedef hipError_t (*pfn_hipInit)(uint32_t flags);
typedef hipError_t (*pfn_hipGetDeviceCount)(int32_t *count);
typedef hipError_t (*pfn_hipGetDeviceProperties)(hipDeviceProp_t *prop, int32_t deviceId);
typedef hipError_t (*pfn_hipDeviceGetName)(char *name, int32_t len, int32_t deviceId);
typedef hipError_t (*pfn_hipSetDevice)(int32_t deviceId);
typedef hipError_t (*pfn_hipGetDevice)(int32_t *deviceId);
typedef hipError_t (*pfn_hipMalloc)(void **ptr, size_t size);
typedef hipError_t (*pfn_hipHostMalloc)(void **ptr, size_t size, uint32_t flags);
typedef hipError_t (*pfn_hipFree)(void *ptr);
typedef hipError_t (*pfn_hipHostFree)(void *ptr);
typedef hipError_t (*pfn_hipMemcpy)(void *dst, const void *src, size_t sizeBytes, int32_t kind);
typedef hipError_t (*pfn_hipMemset)(void *dst, int32_t value, size_t sizeBytes);
typedef hipError_t (*pfn_hipDeviceCanAccessPeer)(int32_t *canAccessPeer, int32_t deviceId, int32_t peerDeviceId);
typedef hipError_t (*pfn_hipMemcpyPeer)(void *dst, int32_t dstDeviceId, const void *src, int32_t srcDeviceId, size_t sizeBytes);

#define CHECK_HIP(expr)                                                          \
    do {                                                                         \
        hipError_t _res = (expr);                                                \
        if (_res != hipSuccess) {                                                \
            fprintf(stderr, "FAIL: %s returned hipError_t=%d\n", #expr, _res);   \
            return 1;                                                            \
        }                                                                        \
    } while (0)

#define LOAD_SYM(dll, fn)                                                        \
    pfn_##fn fn = (pfn_##fn)(uintptr_t)GCL_LIB_SYM((dll), #fn);                  \
    if (!(fn)) {                                                                 \
        fprintf(stderr, "FAIL: missing export %s\n", #fn);                       \
        return 1;                                                                \
    }

static gcl_lib_t load_amd_lib(const char *explicitPath) {
    if (explicitPath && explicitPath[0] != '\0') {
        gcl_lib_t h = GCL_LIB_OPEN(explicitPath);
        if (h) {
            printf("Loaded HIP runtime: %s\n", explicitPath);
            return h;
        }
    }
    const char *candidates[] = {
#ifdef _WIN32
        "..\\..\\target\\release\\gcl_amd_rs.dll",
        "..\\..\\target\\debug\\gcl_amd_rs.dll",
        "..\\gcl_amd_rs\\target\\release\\gcl_amd_rs.dll",
        "..\\gcl_amd_rs\\target\\debug\\gcl_amd_rs.dll",
        "gcl_amd_rs.dll",
#else
        "../../target/release/libgcl_amd_rs.so",
        "../../target/debug/libgcl_amd_rs.so",
        "../gcl_amd_rs/target/release/libgcl_amd_rs.so",
        "../gcl_amd_rs/target/debug/libgcl_amd_rs.so",
        "./libgcl_amd_rs.so",
        "libgcl_amd_rs.so",
#endif
    };
    for (size_t i = 0; i < sizeof(candidates) / sizeof(candidates[0]); ++i) {
        gcl_lib_t h = GCL_LIB_OPEN(candidates[i]);
        if (h) {
            printf("Loaded HIP runtime: %s\n", candidates[i]);
            return h;
        }
    }
    return NULL;
}

int main(int argc, char **argv) {
    const char *dllPath = (argc > 1) ? argv[1] : NULL;
    gcl_lib_t dll = load_amd_lib(dllPath);
    if (!dll) {
#ifdef _WIN32
        fprintf(stderr, "FAIL: LoadLibraryA(gcl_amd_rs.dll) failed (err=%lu)\n", GetLastError());
#else
        fprintf(stderr, "FAIL: dlopen(libgcl_amd_rs.so) failed: %s\n", dlerror());
#endif
        return 1;
    }

    LOAD_SYM(dll, hipInit);
    LOAD_SYM(dll, hipGetDeviceCount);
    LOAD_SYM(dll, hipGetDeviceProperties);
    LOAD_SYM(dll, hipDeviceGetName);
    LOAD_SYM(dll, hipSetDevice);
    LOAD_SYM(dll, hipGetDevice);
    LOAD_SYM(dll, hipMalloc);
    LOAD_SYM(dll, hipHostMalloc);
    LOAD_SYM(dll, hipFree);
    LOAD_SYM(dll, hipHostFree);
    LOAD_SYM(dll, hipMemcpy);
    LOAD_SYM(dll, hipMemset);
    LOAD_SYM(dll, hipDeviceCanAccessPeer);
    LOAD_SYM(dll, hipMemcpyPeer);

    CHECK_HIP(hipInit(0));

    int32_t devCount = 0;
    CHECK_HIP(hipGetDeviceCount(&devCount));
    printf("HIP device count: %d\n", devCount);
    if (devCount != 8) {
        fprintf(stderr, "FAIL: expected 8 virtual AMD GPUs, got %d\n", devCount);
        return 1;
    }

    int32_t rx7900xtxIdx = -1;
    int32_t rx9070xtIdx  = -1;
    int32_t mi300xIdx    = -1;
    int32_t mi325xIdx    = -1;

    for (int32_t i = 0; i < devCount; ++i) {
        hipDeviceProp_t prop;
        char nameBuf[256];
        memset(&prop, 0, sizeof(prop));
        memset(nameBuf, 0, sizeof(nameBuf));

        CHECK_HIP(hipGetDeviceProperties(&prop, i));
        CHECK_HIP(hipDeviceGetName(nameBuf, (int32_t)sizeof(nameBuf), i));

        if (strcmp(prop.name, nameBuf) != 0) {
            fprintf(stderr, "FAIL: dev[%d] hipDeviceGetName='%s' != prop.name='%s'\n",
                    i, nameBuf, prop.name);
            return 1;
        }
        if (prop.pciVendorId != 0x1002) {
            fprintf(stderr, "FAIL: dev[%d] unexpected vendor 0x%x\n", i, prop.pciVendorId);
            return 1;
        }

        uint64_t vramGiB = prop.totalGlobalMem / GIB_U64;
        printf("  [%d] %-24s  dev=0x%04X  arch=%-7s  VRAM=%3llu GiB  CUs=%3d  wave=%d\n",
               i, prop.name, (unsigned)prop.pciDeviceId, prop.gcnArchName,
               (unsigned long long)vramGiB, prop.multiProcessorCount, prop.warpSize);

        if (strstr(prop.name, "RX 7900 XTX") != NULL && vramGiB == 24ULL) {
            rx7900xtxIdx = i;
        } else if (strstr(prop.name, "RX 9070 XT") != NULL && vramGiB == 16ULL) {
            rx9070xtIdx = i;
        } else if (strstr(prop.name, "MI300X") != NULL && vramGiB == 192ULL) {
            mi300xIdx = i;
        } else if (strstr(prop.name, "MI325X") != NULL && vramGiB == 256ULL) {
            mi325xIdx = i;
        }
    }

    if (rx7900xtxIdx < 0 || rx9070xtIdx < 0 || mi300xIdx < 0 || mi325xIdx < 0) {
        fprintf(stderr, "FAIL: missing expected AMD fleet GPUs (7900XTX=%d 9070XT=%d MI300X=%d MI325X=%d)\n",
                rx7900xtxIdx, rx9070xtIdx, mi300xIdx, mi325xIdx);
        return 1;
    }

    /* 1. Host -> Device -> Host verified roundtrip on MI300X */
    const size_t kBytes = 64 * 1024;
    const size_t kWords = kBytes / sizeof(uint32_t);
    int32_t curDev = -1;

    CHECK_HIP(hipSetDevice(mi300xIdx));
    CHECK_HIP(hipGetDevice(&curDev));
    if (curDev != mi300xIdx) {
        fprintf(stderr, "FAIL: hipGetDevice returned %d, expected %d\n", curDev, mi300xIdx);
        return 1;
    }

    void *dMi300x = NULL;
    void *hIn = NULL;
    void *hOut = NULL;
    CHECK_HIP(hipMalloc(&dMi300x, kBytes));
    CHECK_HIP(hipHostMalloc(&hIn, kBytes, 0));
    CHECK_HIP(hipHostMalloc(&hOut, kBytes, 0));

    uint32_t *inWords = (uint32_t *)hIn;
    uint32_t *outWords = (uint32_t *)hOut;
    for (size_t i = 0; i < kWords; ++i) {
        inWords[i] = (uint32_t)((i * 0x9E3779B9u) ^ 0xA55A1337u);
        outWords[i] = 0;
    }

    CHECK_HIP(hipMemcpy(dMi300x, hIn, kBytes, hipMemcpyHostToDevice));
    CHECK_HIP(hipMemcpy(hOut, dMi300x, kBytes, hipMemcpyDeviceToHost));
    for (size_t i = 0; i < kWords; ++i) {
        if (outWords[i] != inWords[i]) {
            fprintf(stderr, "FAIL: H2D/D2H mismatch at word %zu: got=0x%08X exp=0x%08X\n",
                    i, outWords[i], inWords[i]);
            return 1;
        }
    }
    printf("Verified H2D -> D2H roundtrip on MI300X (%zu bytes)\n", kBytes);

    /* 2. hipMemset verification */
    CHECK_HIP(hipMemset(dMi300x, 0x5A, 4096));
    CHECK_HIP(hipMemcpy(hOut, dMi300x, 4096, hipMemcpyDeviceToHost));
    for (size_t i = 0; i < 4096 / sizeof(uint32_t); ++i) {
        if (outWords[i] != 0x5A5A5A5Au) {
            fprintf(stderr, "FAIL: hipMemset mismatch at word %zu: got=0x%08X\n", i, outWords[i]);
            return 1;
        }
    }

    /* 3. 2-GPU MI300X -> MI325X xGMI P2P copy */
    int32_t canPeer = 0;
    CHECK_HIP(hipDeviceCanAccessPeer(&canPeer, mi300xIdx, mi325xIdx));
    if (!canPeer) {
        fprintf(stderr, "FAIL: expected MI300X[%d] -> MI325X[%d] peer access\n",
                mi300xIdx, mi325xIdx);
        return 1;
    }

    /* Refill MI300X buffer with distinct P2P pattern */
    for (size_t i = 0; i < kWords; ++i) {
        inWords[i] = (uint32_t)((i * 0x27D4EB2Du) ^ 0xC0DEFACEu);
        outWords[i] = 0;
    }
    CHECK_HIP(hipSetDevice(mi300xIdx));
    CHECK_HIP(hipMemcpy(dMi300x, hIn, kBytes, hipMemcpyHostToDevice));

    void *dMi325x = NULL;
    CHECK_HIP(hipSetDevice(mi325xIdx));
    CHECK_HIP(hipMalloc(&dMi325x, kBytes));

    CHECK_HIP(hipMemcpyPeer(dMi325x, mi325xIdx, dMi300x, mi300xIdx, kBytes));
    CHECK_HIP(hipMemcpy(hOut, dMi325x, kBytes, hipMemcpyDeviceToHost));
    for (size_t i = 0; i < kWords; ++i) {
        if (outWords[i] != inWords[i]) {
            fprintf(stderr, "FAIL: P2P MI300X->MI325X mismatch at word %zu: got=0x%08X exp=0x%08X\n",
                    i, outWords[i], inWords[i]);
            return 1;
        }
    }
    printf("Verified 2-GPU P2P copy: MI300X[%d] -> MI325X[%d] (%zu bytes)\n",
           mi300xIdx, mi325xIdx, kBytes);

    CHECK_HIP(hipFree(dMi325x));
    CHECK_HIP(hipFree(dMi300x));
    CHECK_HIP(hipHostFree(hIn));
    CHECK_HIP(hipHostFree(hOut));
    GCL_LIB_CLOSE(dll);

    printf("TEST_HIP_LOADER_PASS\n");
    return 0;
}
