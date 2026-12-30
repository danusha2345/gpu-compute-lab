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

#define HIP_LAUNCH_PARAM_BUFFER_POINTER ((void *)(uintptr_t)0x01)
#define HIP_LAUNCH_PARAM_BUFFER_SIZE    ((void *)(uintptr_t)0x02)
#define HIP_LAUNCH_PARAM_END            ((void *)(uintptr_t)0x03)

typedef void *hipStream_t;
typedef void *hipModule_t;
typedef void *hipFunction_t;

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
typedef hipError_t (*pfn_hipMemcpyAsync)(void *dst, const void *src, size_t sizeBytes, int32_t kind, hipStream_t stream);
typedef hipError_t (*pfn_hipMemset)(void *dst, int32_t value, size_t sizeBytes);
typedef hipError_t (*pfn_hipDeviceCanAccessPeer)(int32_t *canAccessPeer, int32_t deviceId, int32_t peerDeviceId);
typedef hipError_t (*pfn_hipMemcpyPeer)(void *dst, int32_t dstDeviceId, const void *src, int32_t srcDeviceId, size_t sizeBytes);
typedef hipError_t (*pfn_hipStreamCreate)(hipStream_t *stream);
typedef hipError_t (*pfn_hipStreamSynchronize)(hipStream_t stream);
typedef hipError_t (*pfn_hipStreamDestroy)(hipStream_t stream);
typedef hipError_t (*pfn_hipModuleLoadData)(hipModule_t *module, const void *image);
typedef hipError_t (*pfn_hipModuleUnload)(hipModule_t module);
typedef hipError_t (*pfn_hipModuleGetFunction)(hipFunction_t *func, hipModule_t module, const char *name);
typedef hipError_t (*pfn_hipModuleLaunchKernel)(hipFunction_t f, uint32_t gridDimX, uint32_t gridDimY, uint32_t gridDimZ, uint32_t blockDimX, uint32_t blockDimY, uint32_t blockDimZ, uint32_t sharedMemBytes, hipStream_t stream, void **kernelParams, void **extra);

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

static void put_u16_le(uint8_t *p, uint16_t v) {
    p[0] = (uint8_t)(v & 0xFFu);
    p[1] = (uint8_t)((v >> 8) & 0xFFu);
}

static void put_u32_le(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)(v & 0xFFu);
    p[1] = (uint8_t)((v >> 8) & 0xFFu);
    p[2] = (uint8_t)((v >> 16) & 0xFFu);
    p[3] = (uint8_t)((v >> 24) & 0xFFu);
}

static void put_u64_le(uint8_t *p, uint64_t v) {
    put_u32_le(p, (uint32_t)(v & 0xFFFFFFFFu));
    put_u32_le(p + 4, (uint32_t)(v >> 32));
}

/* Builds a minimal valid AMDGPU HSACO ELF64 (EM_AMDGPU = 0x00E0) containing
 * `.text` and `.amdgpu_metadata` for the built-in `gcl_step` kernel. */
static size_t build_gcl_step_hsaco(uint8_t *buf, size_t cap) {
    static const char meta[] =
        "# AMDGPU HSACO v1\n"
        "kernel:gcl_step wave=64 lds=0 scratch=0 kernarg=16 sgpr=32 vgpr=32 off=0\n";
    static const char shstrtab[] = "\0.text\0.amdgpu_metadata\0.shstrtab";
    const size_t text_size = 16;
    const size_t meta_size = sizeof(meta) - 1;
    const size_t shstr_size = sizeof(shstrtab);

    const size_t off_text = 64;
    const size_t off_meta = off_text + text_size;
    const size_t off_shstr = off_meta + meta_size;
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
    put_u16_le(buf + 16, 3u);      /* ET_DYN */
    put_u16_le(buf + 18, 0x00E0u); /* EM_AMDGPU */
    put_u32_le(buf + 20, 1u);      /* EV_CURRENT */
    put_u64_le(buf + 40, (uint64_t)shoff);
    put_u16_le(buf + 52, 64u);     /* e_ehsize */
    put_u16_le(buf + 58, 64u);     /* e_shentsize */
    put_u16_le(buf + 60, 4u);      /* e_shnum */
    put_u16_le(buf + 62, 3u);      /* e_shstrndx */

    /* Section data */
    memset(buf + off_text, 0xBF, text_size);
    memcpy(buf + off_meta, meta, meta_size);
    memcpy(buf + off_shstr, shstrtab, shstr_size);

    /* Section 0: NULL */
    /* Section 1: .text (sh_name = 1) */
    sh = buf + shoff + 1u * 64u;
    put_u32_le(sh + 0, 1u);
    put_u32_le(sh + 4, 1u); /* SHT_PROGBITS */
    put_u64_le(sh + 8, 6u); /* SHF_ALLOC | SHF_EXECINSTR */
    put_u64_le(sh + 24, (uint64_t)off_text);
    put_u64_le(sh + 32, (uint64_t)text_size);

    /* Section 2: .amdgpu_metadata (sh_name = 7) */
    sh = buf + shoff + 2u * 64u;
    put_u32_le(sh + 0, 7u);
    put_u32_le(sh + 4, 7u); /* SHT_NOTE */
    put_u64_le(sh + 24, (uint64_t)off_meta);
    put_u64_le(sh + 32, (uint64_t)meta_size);

    /* Section 3: .shstrtab (sh_name = 24) */
    sh = buf + shoff + 3u * 64u;
    put_u32_le(sh + 0, 24u);
    put_u32_le(sh + 4, 3u); /* SHT_STRTAB */
    put_u64_le(sh + 24, (uint64_t)off_shstr);
    put_u64_le(sh + 32, (uint64_t)shstr_size);

    return total;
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
    LOAD_SYM(dll, hipMemcpyAsync);
    LOAD_SYM(dll, hipMemset);
    LOAD_SYM(dll, hipDeviceCanAccessPeer);
    LOAD_SYM(dll, hipMemcpyPeer);
    LOAD_SYM(dll, hipStreamCreate);
    LOAD_SYM(dll, hipStreamSynchronize);
    LOAD_SYM(dll, hipStreamDestroy);
    LOAD_SYM(dll, hipModuleLoadData);
    LOAD_SYM(dll, hipModuleUnload);
    LOAD_SYM(dll, hipModuleGetFunction);
    LOAD_SYM(dll, hipModuleLaunchKernel);

    CHECK_HIP(hipInit(0));

    int32_t devCount = 0;
    CHECK_HIP(hipGetDeviceCount(&devCount));
    printf("HIP device count: %d\n", devCount);
    if (devCount != 16) {
        fprintf(stderr, "FAIL: expected 16 virtual AMD GPUs, got %d\n", devCount);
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

    /* 4. Pure C ABI compute kernel launch (`gcl_step` via HSACO on MI300X) */
    {
        uint8_t hsacoBuf[512];
        size_t hsacoLen = build_gcl_step_hsaco(hsacoBuf, sizeof(hsacoBuf));
        hipModule_t mod = NULL;
        hipFunction_t fn = NULL;
        hipStream_t stream = NULL;
        const uint32_t nWords = 256u;
        const size_t kernelBytes = (size_t)nWords * sizeof(uint32_t);
        const uint32_t steps = 7u;
        uint8_t kernarg[16];
        size_t kaSize = sizeof(kernarg);
        void *extra[5];

        if (hsacoLen == 0) {
            fprintf(stderr, "FAIL: build_gcl_step_hsaco failed\n");
            return 1;
        }

        CHECK_HIP(hipSetDevice(mi300xIdx));
        for (uint32_t i = 0; i < nWords; ++i) {
            inWords[i] = (uint32_t)(i * 0x27D4EB2Du) ^ 0x55AA1234u;
            outWords[i] = 0u;
        }

        CHECK_HIP(hipModuleLoadData(&mod, hsacoBuf));
        CHECK_HIP(hipModuleGetFunction(&fn, mod, "gcl_step"));
        CHECK_HIP(hipStreamCreate(&stream));

        CHECK_HIP(hipMemcpyAsync(dMi300x, hIn, kernelBytes, hipMemcpyHostToDevice, stream));

        put_u64_le(kernarg + 0, (uint64_t)(uintptr_t)dMi300x);
        put_u32_le(kernarg + 8, nWords);
        put_u32_le(kernarg + 12, steps);

        extra[0] = HIP_LAUNCH_PARAM_BUFFER_POINTER;
        extra[1] = kernarg;
        extra[2] = HIP_LAUNCH_PARAM_BUFFER_SIZE;
        extra[3] = &kaSize;
        extra[4] = HIP_LAUNCH_PARAM_END;

        CHECK_HIP(hipModuleLaunchKernel(fn, nWords / 64u, 1u, 1u, 64u, 1u, 1u, 0u, stream, NULL, extra));
        CHECK_HIP(hipStreamSynchronize(stream));
        CHECK_HIP(hipMemcpy(hOut, dMi300x, kernelBytes, hipMemcpyDeviceToHost));

        for (uint32_t i = 0; i < nWords; ++i) {
            uint32_t expected = (uint32_t)(i * 0x27D4EB2Du) ^ 0x55AA1234u;
            for (uint32_t s = 0; s < steps; ++s) {
                expected = (uint32_t)(expected * 1664525u + 1013904223u) ^ i;
            }
            if (outWords[i] != expected) {
                fprintf(stderr, "FAIL: gcl_step kernel mismatch at word %u: got=0x%08X exp=0x%08X\n",
                        i, outWords[i], expected);
                return 1;
            }
        }
        printf("Verified compute kernel launch: gcl_step on MI300X (%u words, %u steps, bit-exact)\n",
               nWords, steps);

        CHECK_HIP(hipStreamDestroy(stream));
        CHECK_HIP(hipModuleUnload(mod));
    }

    CHECK_HIP(hipFree(dMi325x));
    CHECK_HIP(hipFree(dMi300x));
    CHECK_HIP(hipHostFree(hIn));
    CHECK_HIP(hipHostFree(hOut));
    GCL_LIB_CLOSE(dll);

    printf("TEST_HIP_LOADER_PASS\n");
    return 0;
}
