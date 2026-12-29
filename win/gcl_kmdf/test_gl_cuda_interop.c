/*
 * test_gl_cuda_interop.c -- Wave 35A verification for DaVinci Resolve Studio 21 4K24 fixes:
 *   1. WDDM cuMemHostAlloc(8294400 & 33177600) + cuMemHostGetDevicePointer_v2
 *      + cuMemcpyHtoDAsync_v2 + cuMemcpyDtoHAsync_v2 + cuMemFreeHost.
 *   2. OpenGL <-> CUDA interop: cuGraphicsGLRegisterImage (GL_TEXTURE_2D,
 *      GL_TEXTURE_RECTANGLE=0x84F5, GL_RENDERBUFFER=0x8D41, GL_TEXTURE_3D,
 *      GL_TEXTURE_2D_ARRAY, GL_TEXTURE_CUBE_MAP; flags 0..0xF including SURFACE_LDST=4),
 *      cuGraphicsGLRegisterBuffer, cuGraphicsMapResources,
 *      cuGraphicsSubResourceGetMappedArray, cuGraphicsResourceGetMappedMipmappedArray,
 *      cuGraphicsResourceGetMappedPointer_v2, cuMemcpy2D_v2, cuSurfObjectCreate,
 *      cuTexObjectCreate, cuGraphicsUnmapResources, cuGraphicsUnregisterResource.
 */

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef int CUresult;
typedef int CUdevice;
typedef uint64_t CUdeviceptr;
typedef void *CUcontext;
typedef void *CUstream;
typedef void *CUarray;
typedef void *CUmipmappedArray;
typedef void *CUgraphicsResource;
typedef unsigned long long CUsurfObject;
typedef unsigned long long CUtexObject;

#define CUDA_SUCCESS                    0
#define CUDA_ERROR_INVALID_VALUE        1
#define CUDA_ERROR_NO_DEVICE            100
#define CUDA_ERROR_ALREADY_MAPPED       208
#define CUDA_ERROR_NOT_MAPPED           211
#define CUDA_ERROR_INVALID_HANDLE       400

#define CU_MEMHOSTALLOC_PORTABLE        0x01U
#define CU_MEMHOSTALLOC_DEVICEMAP       0x02U
#define CU_MEMHOSTALLOC_WRITECOMBINED   0x04U

#define CU_GRAPHICS_REGISTER_FLAGS_NONE           0x00U
#define CU_GRAPHICS_REGISTER_FLAGS_READ_ONLY      0x01U
#define CU_GRAPHICS_REGISTER_FLAGS_WRITE_DISCARD  0x02U
#define CU_GRAPHICS_REGISTER_FLAGS_SURFACE_LDST   0x04U
#define CU_GRAPHICS_REGISTER_FLAGS_TEXTURE_GATHER 0x08U

#define CU_GRAPHICS_MAP_RESOURCE_FLAGS_NONE          0x00U
#define CU_GRAPHICS_MAP_RESOURCE_FLAGS_READ_ONLY     0x01U
#define CU_GRAPHICS_MAP_RESOURCE_FLAGS_WRITE_DISCARD 0x02U

#define GL_TEXTURE_2D                   0x0DE1U
#define GL_TEXTURE_3D                   0x806FU
#define GL_TEXTURE_RECTANGLE            0x84F5U
#define GL_TEXTURE_CUBE_MAP             0x8513U
#define GL_TEXTURE_2D_ARRAY             0x8C1AU
#define GL_RENDERBUFFER                 0x8D41U
#define GL_ARRAY_BUFFER_INVALID_IMG     0x8892U

#define CU_MEMORYTYPE_HOST              1
#define CU_MEMORYTYPE_DEVICE            2
#define CU_MEMORYTYPE_ARRAY             3

typedef struct CUDA_MEMCPY2D_st {
    size_t srcXInBytes;
    size_t srcY;
    int srcMemoryType;
    const void *srcHost;
    CUdeviceptr srcDevice;
    CUarray srcArray;
    size_t srcPitch;

    size_t dstXInBytes;
    size_t dstY;
    int dstMemoryType;
    void *dstHost;
    CUdeviceptr dstDevice;
    CUarray dstArray;
    size_t dstPitch;

    size_t WidthInBytes;
    size_t Height;
} CUDA_MEMCPY2D;

extern CUresult cuInit(unsigned int Flags);
extern CUresult cuDeviceGetCount(int *count);
extern CUresult cuDeviceGet(CUdevice *device, int ordinal);
extern CUresult cuDeviceGetName(char *name, int len, CUdevice dev);
extern CUresult cuCtxCreate_v2(CUcontext *pctx, unsigned int flags, CUdevice dev);
extern CUresult cuCtxDestroy_v2(CUcontext ctx);
extern CUresult cuCtxSynchronize(void);
extern CUresult cuStreamCreate(CUstream *phStream, unsigned int Flags);
extern CUresult cuStreamDestroy_v2(CUstream hStream);
extern CUresult cuStreamSynchronize(CUstream hStream);

extern CUresult cuMemAlloc_v2(CUdeviceptr *dptr, size_t bytesize);
extern CUresult cuMemFree_v2(CUdeviceptr dptr);
extern CUresult cuMemAllocHost_v2(void **pp, size_t bytesize);
extern CUresult cuMemHostAlloc(void **pp, size_t bytesize, unsigned int flags);
extern CUresult cuMemFreeHost(void *p);
extern CUresult cuMemHostGetDevicePointer_v2(CUdeviceptr *pdptr, void *p, unsigned int flags);
extern CUresult cuMemHostGetFlags(unsigned int *pFlags, void *p);
extern CUresult cuMemHostRegister_v2(void *p, size_t bytesize, unsigned int flags);
extern CUresult cuMemHostUnregister(void *p);

extern CUresult cuMemcpyHtoDAsync_v2(CUdeviceptr dstDevice, const void *srcHost, size_t ByteCount, CUstream hStream);
extern CUresult cuMemcpyDtoHAsync_v2(void *dstHost, CUdeviceptr srcDevice, size_t ByteCount, CUstream hStream);
extern CUresult cuMemcpy2D_v2(const void *pCopy);

extern CUresult cuGLInit(void);
extern CUresult cuGLGetDevices_v2(unsigned *pCudaDeviceCount, CUdevice *pCudaDevices, unsigned cudaDeviceCount, int deviceList);
extern CUresult cuGraphicsGLRegisterBuffer(CUgraphicsResource *pCudaResource, unsigned buffer, unsigned Flags);
extern CUresult cuGraphicsGLRegisterImage(CUgraphicsResource *pCudaResource, unsigned image, unsigned target, unsigned Flags);
extern CUresult cuGraphicsResourceSetMapFlags_v2(CUgraphicsResource resource, unsigned flags);
extern CUresult cuGraphicsMapResources(unsigned count, CUgraphicsResource *resources, CUstream hStream);
extern CUresult cuGraphicsUnmapResources(unsigned count, CUgraphicsResource *resources, CUstream hStream);
extern CUresult cuGraphicsUnregisterResource(CUgraphicsResource resource);
extern CUresult cuGraphicsResourceGetMappedPointer_v2(CUdeviceptr *pDevPtr, size_t *pSize, CUgraphicsResource resource);
extern CUresult cuGraphicsSubResourceGetMappedArray(CUarray *pArray, CUgraphicsResource resource, unsigned arrayIndex, unsigned mipLevel);
extern CUresult cuGraphicsResourceGetMappedMipmappedArray(CUmipmappedArray *pMipmappedArray, CUgraphicsResource resource);
extern CUresult cuMipmappedArrayGetLevel(CUarray *pLevelArray, CUmipmappedArray hMipmappedArray, unsigned int level);
extern CUresult cuArrayGetDescriptor_v2(void *pArrayDescriptor, CUarray hArray);
extern CUresult cuArray3DGetDescriptor_v2(void *pArrayDescriptor, CUarray hArray);
extern CUresult cuSurfObjectCreate(CUsurfObject *pSurfObject, const void *pResDesc);
extern CUresult cuSurfObjectDestroy(CUsurfObject surfObject);
extern CUresult cuTexObjectCreate(CUtexObject *pTexObject, const void *pResDesc, const void *pTexDesc, const void *pResViewDesc);
extern CUresult cuTexObjectDestroy(CUtexObject texObject);
extern CUresult cuGetProcAddress_v2(const char *symbol, void **pfn, int cudaVersion, uint64_t flags, int *symbolStatus);

#define CHECK_CU(expr) do { \
    CUresult _rc = (expr); \
    if (_rc != CUDA_SUCCESS) { \
        fprintf(stderr, "FAIL line %d: %s -> rc=%d\n", __LINE__, #expr, (int)_rc); \
        return 1; \
    } \
} while (0)

#define CHECK_COND(cond, msg) do { \
    if (!(cond)) { \
        fprintf(stderr, "FAIL line %d: %s (%s)\n", __LINE__, msg, #cond); \
        return 1; \
    } \
} while (0)

static int test_pinned_size(size_t sz, unsigned int flags, CUstream stream) {
    uint8_t *h_src = NULL;
    uint8_t *h_dst = NULL;
    CUdeviceptr d_src_host_va = 0, d_src_off_va = 0;
    CUdeviceptr d_vram = 0;
    unsigned int got_flags = 0xFFFFFFFFU;

    CHECK_CU(cuMemHostAlloc((void **)&h_src, sz, flags));
    CHECK_CU(cuMemHostAlloc((void **)&h_dst, sz, flags));
    CHECK_COND(h_src != NULL && h_dst != NULL, "cuMemHostAlloc returned non-null");
    CHECK_COND((((uintptr_t)h_src) & 4095U) == 0U, "h_src 4KB page aligned");
    CHECK_COND((((uintptr_t)h_dst) & 4095U) == 0U, "h_dst 4KB page aligned");

    CHECK_CU(cuMemHostGetFlags(&got_flags, h_src));
    CHECK_COND(got_flags == flags, "cuMemHostGetFlags matches allocation flags");

    for (size_t i = 0; i < sz; i += 4096) {
        h_src[i] = (uint8_t)(((i >> 12) * 37U + 0x5AU) & 0xFFU);
    }
    h_src[0] = 0xA5U;
    h_src[sz - 1] = 0x3CU;
    memset(h_dst, 0xEE, sz);

    CHECK_CU(cuMemHostGetDevicePointer_v2(&d_src_host_va, h_src, 0));
    CHECK_COND(d_src_host_va != 0ULL, "cuMemHostGetDevicePointer_v2 non-zero");
    CHECK_CU(cuMemHostGetDevicePointer_v2(&d_src_off_va, h_src + 256, 0));
    CHECK_COND(d_src_off_va == d_src_host_va + 256ULL, "interior offset device pointer matches");

    CHECK_CU(cuMemAlloc_v2(&d_vram, sz));
    CHECK_COND(d_vram != 0ULL, "cuMemAlloc_v2 non-zero");

    CHECK_CU(cuMemcpyHtoDAsync_v2(d_vram, h_src, sz, stream));
    CHECK_CU(cuMemcpyDtoHAsync_v2(h_dst, d_vram, sz, stream));
    CHECK_CU(cuStreamSynchronize(stream));

    CHECK_COND(h_dst[0] == 0xA5U && h_dst[sz - 1] == 0x3CU, "boundary bytes match after H2D+D2H async");
    for (size_t i = 4096; i < sz; i += 4096) {
        uint8_t exp = (uint8_t)(((i >> 12) * 37U + 0x5AU) & 0xFFU);
        if (h_dst[i] != exp) {
            fprintf(stderr, "FAIL mismatch at byte %zu: got 0x%02x want 0x%02x\n", i, h_dst[i], exp);
            return 1;
        }
    }

    CHECK_CU(cuMemFree_v2(d_vram));
    CHECK_CU(cuMemFreeHost(h_dst));
    CHECK_CU(cuMemFreeHost(h_src));
    return 0;
}

int main(void) {
    int mock_mode = 0;
    CUresult init_rc = cuInit(0);
    if (init_rc == CUDA_ERROR_NO_DEVICE) {
        SetEnvironmentVariableA("GCL6_MOCK_WDDM", "1");
        mock_mode = 1;
        init_rc = cuInit(0);
    }
    CHECK_CU(init_rc);

    int ndevs = 0;
    CHECK_CU(cuDeviceGetCount(&ndevs));
    CHECK_COND(ndevs >= 1, "at least 1 CUDA device");

    CUdevice dev = 0;
    char dev_name[128] = {0};
    CHECK_CU(cuDeviceGet(&dev, 0));
    CHECK_CU(cuDeviceGetName(dev_name, sizeof(dev_name), dev));
    printf("[test] device 0: '%s' (mock_wddm=%d)\n", dev_name, mock_mode);

    CUcontext ctx = NULL;
    CUstream stream = NULL;
    CHECK_CU(cuCtxCreate_v2(&ctx, 0, dev));
    CHECK_CU(cuStreamCreate(&stream, 0));

    /* Verify cuGetProcAddress_v2 exports all OpenGL interop entry points */
    const char *req_syms[] = {
        "cuGLInit",
        "cuGLGetDevices",
        "cuGLGetDevices_v2",
        "cuGraphicsGLRegisterImage",
        "cuGraphicsGLRegisterBuffer",
        "cuGraphicsResourceSetMapFlags",
        "cuGraphicsMapResources",
        "cuGraphicsSubResourceGetMappedArray",
        "cuGraphicsResourceGetMappedMipmappedArray",
        "cuGraphicsResourceGetMappedPointer_v2",
        "cuGraphicsUnmapResources",
        "cuGraphicsUnregisterResource",
        "cuMemHostAlloc",
        "cuMemHostGetDevicePointer_v2",
        "cuMemFreeHost"
    };
    for (size_t i = 0; i < sizeof(req_syms) / sizeof(req_syms[0]); i++) {
        void *fn = NULL;
        int st = -1;
        CHECK_CU(cuGetProcAddress_v2(req_syms[i], &fn, 12000, 0, &st));
        CHECK_COND(fn != NULL && st == 0, req_syms[i]);
    }

    /* 1. Verify DaVinci Resolve BtSimpleMemory.cpp:109 pinned sizes:
     *    8,294,400 B (1920x1080 RGBA8) and 33,177,600 B (3840x2160 4K RGBA8) */
    if (test_pinned_size(8294400ULL, CU_MEMHOSTALLOC_PORTABLE | CU_MEMHOSTALLOC_DEVICEMAP, stream) != 0)
        return 1;
    if (test_pinned_size(33177600ULL, CU_MEMHOSTALLOC_PORTABLE | CU_MEMHOSTALLOC_DEVICEMAP, stream) != 0)
        return 1;
    if (test_pinned_size(8294400ULL, CU_MEMHOSTALLOC_WRITECOMBINED, stream) != 0)
        return 1;

    /* Also verify cuMemHostRegister_v2 + cuMemHostGetDevicePointer_v2 + cuMemHostUnregister */
    {
        void *caller_buf = VirtualAlloc(NULL, 65536, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        CHECK_COND(caller_buf != NULL, "VirtualAlloc caller_buf");
        memset(caller_buf, 0x7B, 65536);
        CHECK_CU(cuMemHostRegister_v2(caller_buf, 65536, CU_MEMHOSTALLOC_PORTABLE | CU_MEMHOSTALLOC_DEVICEMAP));
        CUdeviceptr reg_dptr = 0;
        CHECK_CU(cuMemHostGetDevicePointer_v2(&reg_dptr, caller_buf, 0));
        CHECK_COND(reg_dptr != 0ULL, "registered host buf device ptr");
        CHECK_CU(cuMemHostUnregister(caller_buf));
        VirtualFree(caller_buf, 0, MEM_RELEASE);
    }
    printf("[test] pinned memory 8,294,400 B & 33,177,600 B H2D/D2H async PASS\n");

    /* 2. Verify cuGLInit & cuGLGetDevices_v2 */
    CHECK_CU(cuGLInit());
    {
        unsigned gl_cnt = 0;
        CUdevice gl_devs[8] = { -1 };
        CHECK_CU(cuGLGetDevices_v2(&gl_cnt, gl_devs, 8, 1 /* CU_GL_DEVICE_LIST_ALL */));
        CHECK_COND(gl_cnt >= 1U && gl_devs[0] == 0, "cuGLGetDevices_v2 returned device 0");
    }

    /* 3. Verify cuGraphicsGLRegisterImage across GL_TEXTURE_2D, GL_TEXTURE_RECTANGLE (0x84F5),
     *    GL_RENDERBUFFER (0x8D41), GL_TEXTURE_3D, GL_TEXTURE_2D_ARRAY, GL_TEXTURE_CUBE_MAP
     *    and all CU_GRAPHICS_REGISTER_FLAGS_* masks 0..0xF */
    {
        const unsigned targets[] = {
            GL_TEXTURE_2D,
            GL_TEXTURE_RECTANGLE,
            GL_RENDERBUFFER,
            GL_TEXTURE_3D,
            GL_TEXTURE_2D_ARRAY,
            GL_TEXTURE_CUBE_MAP
        };
        for (size_t ti = 0; ti < sizeof(targets) / sizeof(targets[0]); ti++) {
            for (unsigned fl = 0U; fl <= 0x0FU; fl++) {
                CUgraphicsResource res = NULL;
                CUresult rc = cuGraphicsGLRegisterImage(&res, (unsigned)(100 + ti * 16 + fl), targets[ti], fl);
                if ((fl & 0x03U) == 0x03U) {
                    CHECK_COND(rc == CUDA_ERROR_INVALID_VALUE, "READ_ONLY|WRITE_DISCARD rejected with INVALID_VALUE");
                    continue;
                }
                CHECK_COND(rc == CUDA_SUCCESS && res != NULL, "cuGraphicsGLRegisterImage valid target+flags");
                CHECK_CU(cuGraphicsMapResources(1, &res, stream));
                CUarray arr = NULL;
                CHECK_CU(cuGraphicsSubResourceGetMappedArray(&arr, res, 0, 0));
                CHECK_COND(arr != NULL, "mapped CUarray is non-null");
                if (targets[ti] == GL_TEXTURE_CUBE_MAP) {
                    CUarray face5 = NULL;
                    CHECK_CU(cuGraphicsSubResourceGetMappedArray(&face5, res, 5, 0));
                    CHECK_COND(face5 == arr, "cubemap face 5 mapped array");
                }
                CUmipmappedArray mip = NULL;
                CUarray lvl0 = NULL;
                CHECK_CU(cuGraphicsResourceGetMappedMipmappedArray(&mip, res));
                CHECK_COND(mip != NULL, "mapped CUmipmappedArray non-null");
                CHECK_CU(cuMipmappedArrayGetLevel(&lvl0, mip, 0));
                CHECK_COND(lvl0 == arr, "mip level 0 matches subresource array");
                CHECK_CU(cuGraphicsUnmapResources(1, &res, stream));
                CHECK_COND(cuGraphicsUnmapResources(1, &res, stream) == CUDA_ERROR_NOT_MAPPED, "double unmap returns NOT_MAPPED");
                CHECK_CU(cuGraphicsUnregisterResource(res));
            }
        }
        /* Reject invalid GL target (e.g. GL_ARRAY_BUFFER = 0x8892) with INVALID_VALUE, never UNKNOWN */
        CUgraphicsResource bad_res = NULL;
        CHECK_COND(
            cuGraphicsGLRegisterImage(&bad_res, 1, GL_ARRAY_BUFFER_INVALID_IMG, CU_GRAPHICS_REGISTER_FLAGS_SURFACE_LDST) == CUDA_ERROR_INVALID_VALUE,
            "invalid GL image target returns CUDA_ERROR_INVALID_VALUE");
    }

    /* 4. Full DVIP Packer workflow: cuMemHostAlloc(8294400) + cuGraphicsGLRegisterImage(GL_TEXTURE_2D &
     *    GL_TEXTURE_RECTANGLE, flags=SURFACE_LDST) + cuGraphicsMapResources +
     *    cuGraphicsSubResourceGetMappedArray + cuSurfObjectCreate + cuTexObjectCreate +
     *    cuMemcpy2D (Host -> CUarray -> Host) + cuGraphicsUnmapResources + cuGraphicsUnregisterResource */
    {
        const size_t frame_bytes = 8294400ULL; /* 1920 x 1080 RGBA8 */
        const size_t row_bytes = 1920ULL * 4ULL;
        const size_t height = 1080ULL;
        uint8_t *h_in = NULL, *h_out = NULL;
        CHECK_CU(cuMemHostAlloc((void **)&h_in, frame_bytes, CU_MEMHOSTALLOC_PORTABLE));
        CHECK_CU(cuMemHostAlloc((void **)&h_out, frame_bytes, CU_MEMHOSTALLOC_PORTABLE));
        for (size_t i = 0; i < frame_bytes; i++) {
            h_in[i] = (uint8_t)((i * 131U + 19U) & 0xFFU);
        }

        const unsigned dvip_targets[2] = { GL_TEXTURE_2D, GL_TEXTURE_RECTANGLE };
        for (int t = 0; t < 2; t++) {
            memset(h_out, 0, frame_bytes);
            CUgraphicsResource tex_res = NULL;
            CHECK_CU(cuGraphicsGLRegisterImage(&tex_res, (unsigned)(501 + t), dvip_targets[t], CU_GRAPHICS_REGISTER_FLAGS_SURFACE_LDST));
            CHECK_CU(cuGraphicsResourceSetMapFlags_v2(tex_res, CU_GRAPHICS_MAP_RESOURCE_FLAGS_NONE));
            CHECK_CU(cuGraphicsMapResources(1, &tex_res, stream));

            CUarray mapped_arr = NULL;
            CHECK_CU(cuGraphicsSubResourceGetMappedArray(&mapped_arr, tex_res, 0, 0));
            CHECK_COND(mapped_arr != NULL, "DVIP mapped CUarray non-null");

            struct { size_t w, h, d; int fmt; unsigned int chans, flags; } adesc = {0};
            CHECK_CU(cuArray3DGetDescriptor_v2(&adesc, mapped_arr));
            CHECK_COND(adesc.w >= 1920U && adesc.h >= 1080U && adesc.chans == 4U, "mapped CUarray 4K descriptor");

            /* Create surface & texture objects on the mapped interop CUarray */
            uint8_t res_desc[80] = {0};
            uint8_t tex_desc[80] = {0};
            *(uint32_t *)(res_desc + 0) = 0U; /* CU_RESOURCE_TYPE_ARRAY */
            *(CUarray *)(res_desc + 8) = mapped_arr;
            CUsurfObject surf = 0;
            CUtexObject tex = 0;
            CHECK_CU(cuSurfObjectCreate(&surf, res_desc));
            CHECK_COND(surf != 0ULL, "cuSurfObjectCreate on GL interop CUarray");
            CHECK_CU(cuTexObjectCreate(&tex, res_desc, tex_desc, NULL));
            CHECK_COND(tex != 0ULL, "cuTexObjectCreate on GL interop CUarray");

            /* 2D copy 1920x1080 RGBA8 (8,294,400 B) Host -> GL Mapped CUarray -> Host */
            CUDA_MEMCPY2D up = {0};
            up.srcMemoryType = CU_MEMORYTYPE_HOST;
            up.srcHost = h_in;
            up.srcPitch = row_bytes;
            up.dstMemoryType = CU_MEMORYTYPE_ARRAY;
            up.dstArray = mapped_arr;
            up.WidthInBytes = row_bytes;
            up.Height = height;
            CHECK_CU(cuMemcpy2D_v2(&up));

            CUDA_MEMCPY2D dn = {0};
            dn.srcMemoryType = CU_MEMORYTYPE_ARRAY;
            dn.srcArray = mapped_arr;
            dn.dstMemoryType = CU_MEMORYTYPE_HOST;
            dn.dstHost = h_out;
            dn.dstPitch = row_bytes;
            dn.WidthInBytes = row_bytes;
            dn.Height = height;
            CHECK_CU(cuMemcpy2D_v2(&dn));

            CHECK_COND(memcmp(h_in, h_out, frame_bytes) == 0, "cuMemcpy2D 8,294,400 B roundtrip through GL interop CUarray");

            CHECK_CU(cuTexObjectDestroy(tex));
            CHECK_CU(cuSurfObjectDestroy(surf));
            CHECK_CU(cuGraphicsUnmapResources(1, &tex_res, stream));
            CHECK_CU(cuGraphicsUnregisterResource(tex_res));
        }

        /* 5. Verify cuGraphicsGLRegisterBuffer -> cuGraphicsResourceGetMappedPointer_v2 + H2D/D2H */
        {
            CUgraphicsResource pbo_res = NULL;
            CUdeviceptr pbo_dptr = 0;
            size_t pbo_sz = 0;
            memset(h_out, 0, frame_bytes);
            CHECK_CU(cuGraphicsGLRegisterBuffer(&pbo_res, 777U, CU_GRAPHICS_REGISTER_FLAGS_WRITE_DISCARD));
            CHECK_CU(cuGraphicsMapResources(1, &pbo_res, stream));
            CHECK_CU(cuGraphicsResourceGetMappedPointer_v2(&pbo_dptr, &pbo_sz, pbo_res));
            CHECK_COND(pbo_dptr != 0ULL && pbo_sz >= frame_bytes, "mapped GL PBO/VBO device pointer & size");
            CHECK_CU(cuMemcpyHtoDAsync_v2(pbo_dptr, h_in, frame_bytes, stream));
            CHECK_CU(cuMemcpyDtoHAsync_v2(h_out, pbo_dptr, frame_bytes, stream));
            CHECK_CU(cuStreamSynchronize(stream));
            CHECK_COND(memcmp(h_in, h_out, frame_bytes) == 0, "GL PBO/VBO 8,294,400 B H2D/D2H roundtrip");
            CHECK_CU(cuGraphicsUnmapResources(1, &pbo_res, stream));
            CHECK_CU(cuGraphicsUnregisterResource(pbo_res));
        }

        CHECK_CU(cuMemFreeHost(h_out));
        CHECK_CU(cuMemFreeHost(h_in));
    }

    /* 6. Live Win32 OpenGL context test (dynamically via user32/gdi32/opengl32 if available):
     *    Verify GL_RGBA8 -> CU_AD_FORMAT_UNSIGNED_INT8 (0x01, 4ch), GL_RGBA16 -> UNSIGNED_INT16 (0x02, 4ch),
     *    GL_LUMINANCE8 -> UNSIGNED_INT8 (0x01, 1ch), and (when GL >= 3.0) GL_RGBA16F -> HALF (0x10, 4ch)
     *    & GL_RGBA32F -> FLOAT (0x20, 4ch), plus previous binding preservation! */
    {
        HMODULE hUser = LoadLibraryA("user32.dll");
        HMODULE hGdi  = LoadLibraryA("gdi32.dll");
        HMODULE hGl   = LoadLibraryA("opengl32.dll");
        if (hUser && hGdi && hGl) {
            typedef HWND  (WINAPI *pfn_CreateWindowExA)(DWORD, LPCSTR, LPCSTR, DWORD, int, int, int, int, HWND, HMENU, HINSTANCE, LPVOID);
            typedef BOOL  (WINAPI *pfn_DestroyWindow)(HWND);
            typedef HDC   (WINAPI *pfn_GetDC)(HWND);
            typedef int   (WINAPI *pfn_ReleaseDC)(HWND, HDC);
            typedef int   (WINAPI *pfn_ChoosePixelFormat)(HDC, const PIXELFORMATDESCRIPTOR *);
            typedef BOOL  (WINAPI *pfn_SetPixelFormat)(HDC, int, const PIXELFORMATDESCRIPTOR *);
            typedef HGLRC (WINAPI *pfn_wglCreateContext)(HDC);
            typedef BOOL  (WINAPI *pfn_wglMakeCurrent)(HDC, HGLRC);
            typedef BOOL  (WINAPI *pfn_wglDeleteContext)(HGLRC);
            typedef void  (WINAPI *pfn_glGenTextures)(int, unsigned int *);
            typedef void  (WINAPI *pfn_glDeleteTextures)(int, const unsigned int *);
            typedef void  (WINAPI *pfn_glBindTexture)(unsigned int, unsigned int);
            typedef void  (WINAPI *pfn_glTexImage2D)(unsigned int, int, int, int, int, int, unsigned int, unsigned int, const void *);
            typedef void  (WINAPI *pfn_glGetIntegerv)(unsigned int, int *);
            typedef unsigned int (WINAPI *pfn_glGetError)(void);

            pfn_CreateWindowExA pCreateWindowExA = (pfn_CreateWindowExA)(void *)GetProcAddress(hUser, "CreateWindowExA");
            pfn_DestroyWindow pDestroyWindow = (pfn_DestroyWindow)(void *)GetProcAddress(hUser, "DestroyWindow");
            pfn_GetDC pGetDC = (pfn_GetDC)(void *)GetProcAddress(hUser, "GetDC");
            pfn_ReleaseDC pReleaseDC = (pfn_ReleaseDC)(void *)GetProcAddress(hUser, "ReleaseDC");
            pfn_ChoosePixelFormat pChoosePF = (pfn_ChoosePixelFormat)(void *)GetProcAddress(hGdi, "ChoosePixelFormat");
            pfn_SetPixelFormat pSetPF = (pfn_SetPixelFormat)(void *)GetProcAddress(hGdi, "SetPixelFormat");
            pfn_wglCreateContext pwglCreate = (pfn_wglCreateContext)(void *)GetProcAddress(hGl, "wglCreateContext");
            pfn_wglMakeCurrent pwglMakeCurrent = (pfn_wglMakeCurrent)(void *)GetProcAddress(hGl, "wglMakeCurrent");
            pfn_wglDeleteContext pwglDelete = (pfn_wglDeleteContext)(void *)GetProcAddress(hGl, "wglDeleteContext");
            pfn_glGenTextures pglGenTextures = (pfn_glGenTextures)(void *)GetProcAddress(hGl, "glGenTextures");
            pfn_glDeleteTextures pglDeleteTextures = (pfn_glDeleteTextures)(void *)GetProcAddress(hGl, "glDeleteTextures");
            pfn_glBindTexture pglBindTexture = (pfn_glBindTexture)(void *)GetProcAddress(hGl, "glBindTexture");
            pfn_glTexImage2D pglTexImage2D = (pfn_glTexImage2D)(void *)GetProcAddress(hGl, "glTexImage2D");
            pfn_glGetIntegerv pglGetIntegerv = (pfn_glGetIntegerv)(void *)GetProcAddress(hGl, "glGetIntegerv");
            pfn_glGetError pglGetError = (pfn_glGetError)(void *)GetProcAddress(hGl, "glGetError");

            HWND hwnd = pCreateWindowExA ? pCreateWindowExA(0, "STATIC", "gcl_gl_test", WS_POPUP, 0, 0, 32, 32, NULL, NULL, NULL, NULL) : NULL;
            HDC hdc = (hwnd && pGetDC) ? pGetDC(hwnd) : NULL;
            PIXELFORMATDESCRIPTOR pfd = {0};
            pfd.nSize = sizeof(pfd);
            pfd.nVersion = 1;
            pfd.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
            pfd.iPixelType = PFD_TYPE_RGBA;
            pfd.cColorBits = 32;
            int pf = (hdc && pChoosePF) ? pChoosePF(hdc, &pfd) : 0;
            HGLRC hglrc = (pf && pSetPF(hdc, pf, &pfd) && pwglCreate) ? pwglCreate(hdc) : NULL;
            if (hglrc && pwglMakeCurrent(hdc, hglrc)) {
                unsigned int tex[5] = {0};
                pglGenTextures(5, tex);

                /* Case A: GL_RGBA8 (0x8058) 640x360 -> Format=0x01 (UINT8), NumChannels=4 */
                pglBindTexture(GL_TEXTURE_2D, tex[0]);
                pglTexImage2D(GL_TEXTURE_2D, 0, 0x8058 /* GL_RGBA8 */, 640, 360, 0, 0x1908 /* GL_RGBA */, 0x1401 /* GL_UNSIGNED_BYTE */, NULL);
                (void)pglGetError();

                /* Case B: GL_RGBA16 (0x805B) 320x180 -> Format=0x02 (UINT16), NumChannels=4 */
                pglBindTexture(GL_TEXTURE_2D, tex[1]);
                pglTexImage2D(GL_TEXTURE_2D, 0, 0x805B /* GL_RGBA16 */, 320, 180, 0, 0x1908 /* GL_RGBA */, 0x1403 /* GL_UNSIGNED_SHORT */, NULL);
                (void)pglGetError();

                /* Case C: GL_LUMINANCE8 (0x8040) 128x64 -> Format=0x01 (UINT8), NumChannels=1 */
                pglBindTexture(GL_TEXTURE_2D, tex[2]);
                pglTexImage2D(GL_TEXTURE_2D, 0, 0x8040 /* GL_LUMINANCE8 */, 128, 64, 0, 0x1909 /* GL_LUMINANCE */, 0x1401 /* GL_UNSIGNED_BYTE */, NULL);
                (void)pglGetError();

                /* Bind tex[2] before registering tex[0] to verify previous binding restoration! */
                pglBindTexture(GL_TEXTURE_2D, tex[2]);

                struct { unsigned int id; size_t w, h; int fmt; unsigned int ch; } exp3[3] = {
                    { tex[0], 640U, 360U, 0x01, 4U },
                    { tex[1], 320U, 180U, 0x02, 4U },
                    { tex[2], 128U,  64U, 0x01, 1U }
                };
                for (int k = 0; k < 3; k++) {
                    CUgraphicsResource gr = NULL;
                    CUarray ga = NULL;
                    struct { size_t Width, Height; int Format; unsigned int NumChannels; } d2 = {0};
                    CHECK_CU(cuGraphicsGLRegisterImage(&gr, exp3[k].id, GL_TEXTURE_2D, CU_GRAPHICS_REGISTER_FLAGS_NONE));
                    int cur_bound = 0;
                    pglGetIntegerv(0x8069 /* GL_TEXTURE_BINDING_2D */, &cur_bound);
                    CHECK_COND((unsigned int)cur_bound == tex[2], "GL_TEXTURE_BINDING_2D preserved across cuGraphicsGLRegisterImage");
                    CHECK_CU(cuGraphicsMapResources(1, &gr, stream));
                    CHECK_CU(cuGraphicsSubResourceGetMappedArray(&ga, gr, 0, 0));
                    CHECK_CU(cuArrayGetDescriptor_v2(&d2, ga));
                    CHECK_COND(d2.Width == exp3[k].w && d2.Height == exp3[k].h &&
                               d2.Format == exp3[k].fmt && d2.NumChannels == exp3[k].ch,
                               "live GL texture descriptor matches exact Width/Height/Format/NumChannels");
                    CHECK_CU(cuGraphicsUnmapResources(1, &gr, stream));
                    CHECK_CU(cuGraphicsUnregisterResource(gr));
                }

                /* Case D & E (if GL 3.0+ float textures supported by active ICD): GL_RGBA16F & GL_RGBA32F */
                pglBindTexture(GL_TEXTURE_2D, tex[3]);
                (void)pglGetError();
                pglTexImage2D(GL_TEXTURE_2D, 0, 0x881A /* GL_RGBA16F */, 512, 256, 0, 0x1908 /* GL_RGBA */, 0x1406 /* GL_FLOAT */, NULL);
                if (pglGetError() == 0U) {
                    CUgraphicsResource gr = NULL;
                    CUarray ga = NULL;
                    struct { size_t Width, Height; int Format; unsigned int NumChannels; } d2 = {0};
                    CHECK_CU(cuGraphicsGLRegisterImage(&gr, tex[3], GL_TEXTURE_2D, CU_GRAPHICS_REGISTER_FLAGS_SURFACE_LDST));
                    CHECK_CU(cuGraphicsMapResources(1, &gr, stream));
                    CHECK_CU(cuGraphicsSubResourceGetMappedArray(&ga, gr, 0, 0));
                    CHECK_CU(cuArrayGetDescriptor_v2(&d2, ga));
                    CHECK_COND(d2.Width == 512U && d2.Height == 256U && d2.Format == 0x10 && d2.NumChannels == 4U,
                               "GL_RGBA16F mapped to CU_AD_FORMAT_HALF (0x10)");
                    CHECK_CU(cuGraphicsUnmapResources(1, &gr, stream));
                    CHECK_CU(cuGraphicsUnregisterResource(gr));
                }

                pglBindTexture(GL_TEXTURE_2D, tex[4]);
                (void)pglGetError();
                pglTexImage2D(GL_TEXTURE_2D, 0, 0x8814 /* GL_RGBA32F */, 256, 128, 0, 0x1908 /* GL_RGBA */, 0x1406 /* GL_FLOAT */, NULL);
                if (pglGetError() == 0U) {
                    CUgraphicsResource gr = NULL;
                    CUarray ga = NULL;
                    struct { size_t Width, Height; int Format; unsigned int NumChannels; } d2 = {0};
                    CHECK_CU(cuGraphicsGLRegisterImage(&gr, tex[4], GL_TEXTURE_2D, CU_GRAPHICS_REGISTER_FLAGS_SURFACE_LDST));
                    CHECK_CU(cuGraphicsMapResources(1, &gr, stream));
                    CHECK_CU(cuGraphicsSubResourceGetMappedArray(&ga, gr, 0, 0));
                    CHECK_CU(cuArrayGetDescriptor_v2(&d2, ga));
                    CHECK_COND(d2.Width == 256U && d2.Height == 128U && d2.Format == 0x20 && d2.NumChannels == 4U,
                               "GL_RGBA32F mapped to CU_AD_FORMAT_FLOAT (0x20)");
                    CHECK_CU(cuGraphicsUnmapResources(1, &gr, stream));
                    CHECK_CU(cuGraphicsUnregisterResource(gr));
                }

                printf("[test] live WGL texture internalFormat -> CUarray descriptor matching PASS\n");
                pglBindTexture(GL_TEXTURE_2D, 0);
                pglDeleteTextures(5, tex);
                pwglMakeCurrent(NULL, NULL);
                pwglDelete(hglrc);
            }
            if (hdc && pReleaseDC) pReleaseDC(hwnd, hdc);
            if (hwnd && pDestroyWindow) pDestroyWindow(hwnd);
        }
    }

    CHECK_CU(cuStreamDestroy_v2(stream));
    CHECK_CU(cuCtxDestroy_v2(ctx));
    printf("TEST_GL_CUDA_INTEROP_PASS\n");
    return 0;
}
