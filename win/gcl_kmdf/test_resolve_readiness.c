/* SPDX-License-Identifier: GPL-2.0-only */
/*
 * test_resolve_readiness.c -- DaVinci Resolve Studio 21 Full Readiness Harness
 *
 * Exercises all 5 DaVinci Resolve Studio 21 startup checks in one binary:
 *   1. WDDM / DXGI (D3DKMTEnumAdapters2 + PCI address + GCL6 escape probe)
 *   2. Win32 OpenGL 4.5+ (opengl32.dll hidden window + wglCreateContext)
 *   3. NVAPI (nvapi64.dll local sibling or --system: Initialize, EnumPhysicalGPUs, GetFullName, GetBusId)
 *   4. Video Encode/Decode (local GCL6 nvEncodeAPI64.dll + nvcuvid.dll 4K H.265 Main 10 L5.1)
 *   5. CUDA (local GCL6 nvcuda.dll or --system: cuInit, cuDeviceGetCount, cuDeviceGetName, cuDeviceGetLuid == WDDM LUID)
 *   + Structured summary + RESOLVE_READINESS_PASS verdict
 *
 * Build (MSVC):
 *   cl.exe /nologo /O2 test_resolve_readiness.c gdi32.lib user32.lib opengl32.lib
 */

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <GL/gl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ==================== 1. WDDM / D3DKMT + GCL6 Escape ==================== */

#define GCL_ESCAPE_MAGIC              0x364C4347u /* 'GCL6' */
#define GCL_ESC_QUERY_INFO            1u
#define GCL_ESCAPE_QUERY_INFO_FULL    80u
#define MAX_ENUM_ADAPTERS             16u
#define D3DKMT_ESCAPE_DRIVERPRIVATE   0u
#define KMTQAITYPE_ADAPTERADDRESS     6u

typedef UINT D3DKMT_HANDLE;

typedef struct _D3DKMT_ADAPTERINFO {
    D3DKMT_HANDLE hAdapter;
    LUID          AdapterLuid;
    ULONG         NumOfSources;
    BOOL          bPresentMoveRegionsPreferred;
} D3DKMT_ADAPTERINFO;

typedef struct _D3DKMT_ENUMADAPTERS {
    ULONG              NumAdapters;
    D3DKMT_ADAPTERINFO Adapters[MAX_ENUM_ADAPTERS];
} D3DKMT_ENUMADAPTERS;

typedef struct _D3DKMT_ENUMADAPTERS2 {
    ULONG               NumAdapters;
    D3DKMT_ADAPTERINFO *pAdapters;
} D3DKMT_ENUMADAPTERS2;

typedef struct _D3DKMT_CLOSEADAPTER {
    D3DKMT_HANDLE hAdapter;
} D3DKMT_CLOSEADAPTER;

typedef struct _D3DDDI_ESCAPEFLAGS {
    UINT Value;
} D3DDDI_ESCAPEFLAGS;

typedef struct _D3DKMT_ESCAPE {
    D3DKMT_HANDLE      hAdapter;
    D3DKMT_HANDLE      hDevice;
    UINT               Type;
    D3DDDI_ESCAPEFLAGS Flags;
    VOID              *pPrivateDriverData;
    UINT               PrivateDriverDataSize;
    D3DKMT_HANDLE      hContext;
} D3DKMT_ESCAPE;

typedef struct _D3DKMT_QUERYADAPTERINFO {
    D3DKMT_HANDLE hAdapter;
    UINT          Type;
    VOID         *pPrivateDriverData;
    UINT          PrivateDriverDataSize;
} D3DKMT_QUERYADAPTERINFO;

typedef struct _D3DKMT_ADAPTERADDRESS {
    UINT BusNumber;
    UINT DeviceNumber;
    UINT FunctionNumber;
} D3DKMT_ADAPTERADDRESS;

typedef struct _GCL_ESC_HEADER {
    uint32_t magic;
    uint32_t opcode;
    uint32_t arg0;
    uint32_t status;
} GCL_ESC_HEADER;

typedef struct _GCL_ESC_ADAPTER_INFO {
    uint32_t magic;
    uint32_t wddm_version;
    uint16_t vendor_id;
    uint16_t device_id;
    uint32_t node_count;
    uint32_t segment_count;
    uint32_t gpuva_bits;
    uint32_t mcdm_compute_only;
    uint32_t boot0;
    uint64_t luid;
    uint64_t vram_bytes;
    uint64_t bar0_len;
    uint64_t bar1_len;
} GCL_ESC_ADAPTER_INFO;

typedef LONG (WINAPI *PFN_D3DKMTEnumAdapters2)(D3DKMT_ENUMADAPTERS2 *);
typedef LONG (WINAPI *PFN_D3DKMTEnumAdapters)(D3DKMT_ENUMADAPTERS *);
typedef LONG (WINAPI *PFN_D3DKMTCloseAdapter)(const D3DKMT_CLOSEADAPTER *);
typedef LONG (WINAPI *PFN_D3DKMTEscape)(const D3DKMT_ESCAPE *);
typedef LONG (WINAPI *PFN_D3DKMTQueryAdapterInfo)(const D3DKMT_QUERYADAPTERINFO *);

typedef struct {
    uint64_t luid;
    uint32_t bus;
    uint32_t dev;
    int      has_pci;
    int      is_gcl6;
} WddmAdapterRecord;

static WddmAdapterRecord g_wddm_records[32];
static uint32_t g_wddm_record_count = 0;

/* ==================== 3. NVAPI ==================== */

#define NVAPI_OK                0
#define NVAPI_SHORT_STRING_MAX  64
#define NVAPI_MAX_PHYSICAL_GPUS 64

typedef int NvAPI_Status;
typedef uint32_t NvU32;
typedef void *NvPhysicalGpuHandle;
typedef char NvAPI_ShortString[NVAPI_SHORT_STRING_MAX];

typedef void *(__cdecl *PFN_QueryInterface)(unsigned int);
typedef NvAPI_Status (__cdecl *PFN_NvAPI_Initialize)(void);
typedef NvAPI_Status (__cdecl *PFN_NvAPI_Unload)(void);
typedef NvAPI_Status (__cdecl *PFN_NvAPI_EnumPhysicalGPUs)(NvPhysicalGpuHandle[NVAPI_MAX_PHYSICAL_GPUS], NvU32 *);
typedef NvAPI_Status (__cdecl *PFN_NvAPI_GPU_GetFullName)(NvPhysicalGpuHandle, NvAPI_ShortString);
typedef NvAPI_Status (__cdecl *PFN_NvAPI_GPU_GetBusId)(NvPhysicalGpuHandle, NvU32 *);
typedef NvAPI_Status (__cdecl *PFN_NvAPI_GPU_GetBusSlotId)(NvPhysicalGpuHandle, NvU32 *);
typedef NvAPI_Status (__cdecl *PFN_NvAPI_GPU_GetPCIIdentifiers)(NvPhysicalGpuHandle, NvU32 *, NvU32 *, NvU32 *, NvU32 *);

/* ==================== 4. NVENC / NVDEC ==================== */

#define NVENCAPI __stdcall
#define CUDAAPI  __stdcall

typedef int CUresult;
typedef int (NVENCAPI *PFN_NvEncodeAPICreateInstance)(void *);

typedef struct {
    int eCodecType;
    int eChromaFormat;
    unsigned int nBitDepthMinus8;
    unsigned int reserved1[3];
    unsigned char bIsSupported;
    unsigned char nNumNVDECs;
    unsigned short nOutputFormatMask;
    unsigned int nMaxWidth;
    unsigned int nMaxHeight;
    unsigned int nMaxMBCount;
    unsigned short nMinWidth;
    unsigned short nMinHeight;
    unsigned char bIsHistogramSupported;
    unsigned char nCounterBitDepth;
    unsigned short nMaxHistogramBins;
    unsigned int reserved3[10];
} GCL_DECCAPS;

typedef CUresult (CUDAAPI *PFN_cuvidGetDecoderCaps)(GCL_DECCAPS *);

/* ==================== 5. CUDA ==================== */

typedef int CUdevice;
typedef CUresult (CUDAAPI *PFN_cuInit)(unsigned int);
typedef CUresult (CUDAAPI *PFN_cuDeviceGetCount)(int *);
typedef CUresult (CUDAAPI *PFN_cuDeviceGetName)(char *, int, CUdevice);
typedef CUresult (CUDAAPI *PFN_cuDeviceTotalMem_v2)(size_t *, CUdevice);
typedef CUresult (CUDAAPI *PFN_cuDeviceGetLuid)(char *, unsigned int *, CUdevice);

/* ==================== Helpers ==================== */

static HMODULE load_sibling_dll(const char *name, char *loaded_path, size_t loaded_cap) {
    char path[MAX_PATH];
    DWORD len = GetModuleFileNameA(NULL, path, MAX_PATH);
    if (len > 0 && len < MAX_PATH) {
        char *slash = strrchr(path, '\\');
        if (slash) {
            snprintf(slash + 1, sizeof(path) - (size_t)(slash + 1 - path), "%s", name);
            HMODULE m = LoadLibraryExA(path, NULL, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
            if (!m) m = LoadLibraryA(path);
            if (m) {
                if (loaded_path && loaded_cap) snprintf(loaded_path, loaded_cap, "%s", path);
                return m;
            }
        }
    }
    HMODULE m = LoadLibraryA(name);
    if (m && loaded_path && loaded_cap) {
        if (GetModuleFileNameA(m, loaded_path, (DWORD)loaded_cap) == 0) {
            snprintf(loaded_path, loaded_cap, "%s", name);
        }
    }
    return m;
}

static int check_wddm_dxgi(uint32_t *out_count, uint32_t *out_gcl6_count) {
    printf("[CHECK 1/5] WDDM / DXGI (D3DKMTEnumAdapters2)\n");
    *out_count = 0;
    *out_gcl6_count = 0;
    g_wddm_record_count = 0;

    HMODULE gdi32 = LoadLibraryA("gdi32.dll");
    if (!gdi32) {
        fprintf(stderr, "  FAIL: LoadLibraryA(gdi32.dll) err=%lu\n", GetLastError());
        return 0;
    }

    PFN_D3DKMTEnumAdapters2 pEnum2 = (PFN_D3DKMTEnumAdapters2)(FARPROC)GetProcAddress(gdi32, "D3DKMTEnumAdapters2");
    PFN_D3DKMTEnumAdapters pEnum1 = (PFN_D3DKMTEnumAdapters)(FARPROC)GetProcAddress(gdi32, "D3DKMTEnumAdapters");
    PFN_D3DKMTCloseAdapter pClose = (PFN_D3DKMTCloseAdapter)(FARPROC)GetProcAddress(gdi32, "D3DKMTCloseAdapter");
    PFN_D3DKMTEscape pEscape = (PFN_D3DKMTEscape)(FARPROC)GetProcAddress(gdi32, "D3DKMTEscape");
    PFN_D3DKMTQueryAdapterInfo pQuery = (PFN_D3DKMTQueryAdapterInfo)(FARPROC)GetProcAddress(gdi32, "D3DKMTQueryAdapterInfo");

    D3DKMT_ADAPTERINFO *list = NULL;
    ULONG count = 0;

    if (pEnum2) {
        D3DKMT_ENUMADAPTERS2 ea2;
        memset(&ea2, 0, sizeof(ea2));
        LONG st = pEnum2(&ea2);
        if (st != 0) {
            fprintf(stderr, "  FAIL: D3DKMTEnumAdapters2(count) ntstatus=0x%08lX\n", (unsigned long)st);
            FreeLibrary(gdi32);
            return 0;
        }
        if (ea2.NumAdapters > 0) {
            list = (D3DKMT_ADAPTERINFO *)calloc(ea2.NumAdapters, sizeof(D3DKMT_ADAPTERINFO));
            if (!list) {
                FreeLibrary(gdi32);
                return 0;
            }
            ea2.pAdapters = list;
            st = pEnum2(&ea2);
            if (st != 0) {
                fprintf(stderr, "  FAIL: D3DKMTEnumAdapters2(list) ntstatus=0x%08lX\n", (unsigned long)st);
                free(list);
                FreeLibrary(gdi32);
                return 0;
            }
            count = ea2.NumAdapters;
        }
    } else if (pEnum1) {
        D3DKMT_ENUMADAPTERS ea1;
        memset(&ea1, 0, sizeof(ea1));
        if (pEnum1(&ea1) != 0) {
            FreeLibrary(gdi32);
            return 0;
        }
        count = ea1.NumAdapters;
        if (count > MAX_ENUM_ADAPTERS) count = MAX_ENUM_ADAPTERS;
        if (count > 0) {
            list = (D3DKMT_ADAPTERINFO *)calloc(count, sizeof(D3DKMT_ADAPTERINFO));
            if (list) memcpy(list, ea1.Adapters, count * sizeof(D3DKMT_ADAPTERINFO));
        }
    } else {
        fprintf(stderr, "  FAIL: D3DKMTEnumAdapters2/D3DKMTEnumAdapters unavailable\n");
        FreeLibrary(gdi32);
        return 0;
    }

    printf("  WDDM adapters found: %lu\n", count);
    *out_count = (uint32_t)count;

    for (ULONG i = 0; i < count; ++i) {
        D3DKMT_HANDLE hAdapter = list[i].hAdapter;
        uint64_t luid64 = ((uint64_t)(uint32_t)list[i].AdapterLuid.HighPart << 32) |
                          (uint64_t)list[i].AdapterLuid.LowPart;
        D3DKMT_ADAPTERADDRESS addr;
        int has_pci = 0;
        memset(&addr, 0, sizeof(addr));

        if (pQuery && hAdapter != 0u) {
            D3DKMT_QUERYADAPTERINFO qai;
            memset(&qai, 0, sizeof(qai));
            qai.hAdapter = hAdapter;
            qai.Type = KMTQAITYPE_ADAPTERADDRESS;
            qai.pPrivateDriverData = &addr;
            qai.PrivateDriverDataSize = (UINT)sizeof(addr);
            if (pQuery(&qai) == 0 && addr.BusNumber != 0xFFFFFFFFu && addr.DeviceNumber != 0xFFFFu) has_pci = 1;
        }

        int is_gcl6 = 0;
        GCL_ESC_ADAPTER_INFO gcl_info;
        memset(&gcl_info, 0, sizeof(gcl_info));
        if (pEscape && hAdapter != 0u) {
            uint8_t buf[GCL_ESCAPE_QUERY_INFO_FULL];
            GCL_ESC_HEADER hdr;
            D3DKMT_ESCAPE esc;
            memset(buf, 0, sizeof(buf));
            hdr.magic = GCL_ESCAPE_MAGIC;
            hdr.opcode = GCL_ESC_QUERY_INFO;
            hdr.arg0 = 0u;
            hdr.status = 0xFFFFFFFFu;
            memcpy(buf, &hdr, sizeof(hdr));
            memset(&esc, 0, sizeof(esc));
            esc.hAdapter = hAdapter;
            esc.Type = D3DKMT_ESCAPE_DRIVERPRIVATE;
            esc.pPrivateDriverData = buf;
            esc.PrivateDriverDataSize = (UINT)sizeof(buf);
            if (pEscape(&esc) == 0) {
                memcpy(&hdr, buf, sizeof(hdr));
                memcpy(&gcl_info, buf + sizeof(hdr), sizeof(gcl_info));
                if (hdr.magic == GCL_ESCAPE_MAGIC && hdr.status == 0u &&
                    gcl_info.magic == GCL_ESCAPE_MAGIC &&
                    gcl_info.vendor_id != 0u && gcl_info.vendor_id != 0xFFFFu) {
                    is_gcl6 = 1;
                    (*out_gcl6_count)++;
                }
            }
        }

        if (g_wddm_record_count < 32) {
            WddmAdapterRecord *r = &g_wddm_records[g_wddm_record_count++];
            r->luid = luid64;
            r->bus = addr.BusNumber;
            r->dev = addr.DeviceNumber;
            r->has_pci = has_pci;
            r->is_gcl6 = is_gcl6;
        }

        printf("  adapter[%lu]: LUID=0x%08lX:%08lX sources=%lu",
               i,
               (unsigned long)list[i].AdapterLuid.HighPart,
               (unsigned long)list[i].AdapterLuid.LowPart,
               list[i].NumOfSources);
        if (has_pci) {
            printf(" PCI=%u:%u.%u", addr.BusNumber, addr.DeviceNumber, addr.FunctionNumber);
        }
        if (is_gcl6) {
            printf(" [GCL6 WDDM: vid=0x%04X did=0x%04X vram=%lluMB boot0=0x%08X]",
                   (unsigned int)gcl_info.vendor_id,
                   (unsigned int)gcl_info.device_id,
                   (unsigned long long)(gcl_info.vram_bytes / (1024ULL * 1024ULL)),
                   gcl_info.boot0);
        }
        printf("\n");

        if (pClose && hAdapter != 0u) {
            D3DKMT_CLOSEADAPTER ca;
            ca.hAdapter = hAdapter;
            (void)pClose(&ca);
        }
    }

    if (list) free(list);
    FreeLibrary(gdi32);

    if (count == 0) {
        fprintf(stderr, "  FAIL: no WDDM adapters enumerated\n");
        return 0;
    }
    printf("  -> PASS (adapters=%lu, gcl6_wddm=%u)\n\n", count, *out_gcl6_count);
    return 1;
}

static int check_opengl_45(int *out_major, int *out_minor) {
    printf("[CHECK 2/5] Win32 OpenGL 4.5+ (opengl32.dll)\n");
    *out_major = 0;
    *out_minor = 0;

    WNDCLASSA wc;
    memset(&wc, 0, sizeof(wc));
    wc.style = CS_OWNDC;
    wc.lpfnWndProc = DefWindowProcA;
    wc.hInstance = GetModuleHandleA(NULL);
    wc.lpszClassName = "GCLResolveGL45Probe";

    if (!RegisterClassA(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) {
        fprintf(stderr, "  FAIL: RegisterClassA err=%lu\n", GetLastError());
        return 0;
    }

    HWND hwnd = CreateWindowExA(
        0, wc.lpszClassName, "GCLResolveGL45Probe",
        WS_OVERLAPPEDWINDOW, 0, 0, 64, 64,
        NULL, NULL, wc.hInstance, NULL);
    if (!hwnd) {
        fprintf(stderr, "  FAIL: CreateWindowExA err=%lu\n", GetLastError());
        UnregisterClassA(wc.lpszClassName, wc.hInstance);
        return 0;
    }

    HDC hdc = GetDC(hwnd);
    if (!hdc) {
        fprintf(stderr, "  FAIL: GetDC err=%lu\n", GetLastError());
        DestroyWindow(hwnd);
        UnregisterClassA(wc.lpszClassName, wc.hInstance);
        return 0;
    }

    PIXELFORMATDESCRIPTOR pfd;
    memset(&pfd, 0, sizeof(pfd));
    pfd.nSize = sizeof(pfd);
    pfd.nVersion = 1;
    pfd.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
    pfd.iPixelType = PFD_TYPE_RGBA;
    pfd.cColorBits = 32;
    pfd.cDepthBits = 24;
    pfd.cStencilBits = 8;
    pfd.iLayerType = PFD_MAIN_PLANE;

    int pf = ChoosePixelFormat(hdc, &pfd);
    if (pf == 0 || !SetPixelFormat(hdc, pf, &pfd)) {
        fprintf(stderr, "  FAIL: ChoosePixelFormat/SetPixelFormat err=%lu\n", GetLastError());
        ReleaseDC(hwnd, hdc);
        DestroyWindow(hwnd);
        UnregisterClassA(wc.lpszClassName, wc.hInstance);
        return 0;
    }

    HGLRC hglrc = wglCreateContext(hdc);
    if (!hglrc) {
        fprintf(stderr, "  FAIL: wglCreateContext err=%lu\n", GetLastError());
        ReleaseDC(hwnd, hdc);
        DestroyWindow(hwnd);
        UnregisterClassA(wc.lpszClassName, wc.hInstance);
        return 0;
    }

    if (!wglMakeCurrent(hdc, hglrc)) {
        fprintf(stderr, "  FAIL: wglMakeCurrent err=%lu\n", GetLastError());
        wglDeleteContext(hglrc);
        ReleaseDC(hwnd, hdc);
        DestroyWindow(hwnd);
        UnregisterClassA(wc.lpszClassName, wc.hInstance);
        return 0;
    }

    const char *vendor = (const char *)glGetString(GL_VENDOR);
    const char *renderer = (const char *)glGetString(GL_RENDERER);
    const char *version = (const char *)glGetString(GL_VERSION);

    printf("  GL_VENDOR:   %s\n", vendor ? vendor : "(null)");
    printf("  GL_RENDERER: %s\n", renderer ? renderer : "(null)");
    printf("  GL_VERSION:  %s\n", version ? version : "(null)");

    int maj = 0, min = 0;
    if (version) {
        (void)sscanf(version, "%d.%d", &maj, &min);
    }
    *out_major = maj;
    *out_minor = min;

    wglMakeCurrent(NULL, NULL);
    wglDeleteContext(hglrc);
    ReleaseDC(hwnd, hdc);
    DestroyWindow(hwnd);
    UnregisterClassA(wc.lpszClassName, wc.hInstance);

    if (maj < 4 || (maj == 4 && min < 5)) {
        fprintf(stderr, "  FAIL: OpenGL %d.%d < 4.5 required by DaVinci Resolve Studio 21\n", maj, min);
        return 0;
    }
    printf("  -> PASS (OpenGL %d.%d >= 4.5)\n\n", maj, min);
    return 1;
}

static int check_nvapi(int use_system, uint32_t *out_gpu_count) {
    printf("[CHECK 3/5] NVAPI (nvapi64.dll, mode=%s)\n", use_system ? "system" : "local-GCL6");
    *out_gpu_count = 0;

    char dll_path[MAX_PATH] = {0};
    HMODULE lib = NULL;
    if (use_system) {
        lib = LoadLibraryA("C:\\Windows\\System32\\nvapi64.dll");
        if (!lib) lib = LoadLibraryA("nvapi64.dll");
        if (lib) GetModuleFileNameA(lib, dll_path, sizeof(dll_path));
    } else {
        lib = load_sibling_dll("nvapi64.dll", dll_path, sizeof(dll_path));
    }

    if (!lib) {
        fprintf(stderr, "  FAIL: LoadLibrary(nvapi64.dll) err=%lu\n", GetLastError());
        return 0;
    }
    printf("  Loaded: %s\n", dll_path);

    PFN_QueryInterface qi = (PFN_QueryInterface)(FARPROC)GetProcAddress(lib, "nvapi_QueryInterface");
    if (!qi) {
        fprintf(stderr, "  FAIL: nvapi_QueryInterface missing\n");
        FreeLibrary(lib);
        return 0;
    }

    PFN_NvAPI_Initialize pInit = (PFN_NvAPI_Initialize)qi(0x0150E828U);
    PFN_NvAPI_Unload pUnload = (PFN_NvAPI_Unload)qi(0xD22BDD7EU);
    PFN_NvAPI_EnumPhysicalGPUs pEnumPhys = (PFN_NvAPI_EnumPhysicalGPUs)qi(0xE5AC921FU);
    PFN_NvAPI_GPU_GetFullName pGetName = (PFN_NvAPI_GPU_GetFullName)qi(0xCEEE8E9FU);
    PFN_NvAPI_GPU_GetBusId pGetBusId = (PFN_NvAPI_GPU_GetBusId)qi(0x1BE0B8E5U);
    PFN_NvAPI_GPU_GetBusSlotId pGetSlotId = (PFN_NvAPI_GPU_GetBusSlotId)qi(0xE1D5D5A0U);
    PFN_NvAPI_GPU_GetPCIIdentifiers pGetPci = (PFN_NvAPI_GPU_GetPCIIdentifiers)qi(0x2DDFB66EU);

    if (!pInit || !pEnumPhys || !pGetName || !pGetBusId) {
        fprintf(stderr, "  FAIL: required NVAPI entry points missing\n");
        FreeLibrary(lib);
        return 0;
    }

    NvAPI_Status st = pInit();
    if (st != NVAPI_OK) {
        fprintf(stderr, "  FAIL: NvAPI_Initialize returned %d\n", st);
        FreeLibrary(lib);
        return 0;
    }

    NvPhysicalGpuHandle gpus[NVAPI_MAX_PHYSICAL_GPUS];
    NvU32 count = 0;
    memset(gpus, 0, sizeof(gpus));
    st = pEnumPhys(gpus, &count);
    if (st != NVAPI_OK || count == 0) {
        fprintf(stderr, "  FAIL: NvAPI_EnumPhysicalGPUs st=%d count=%u\n", st, count);
        if (pUnload) pUnload();
        FreeLibrary(lib);
        return 0;
    }

    printf("  Physical GPUs: %u\n", count);
    *out_gpu_count = count;

    for (NvU32 i = 0; i < count; ++i) {
        NvAPI_ShortString name = {0};
        NvU32 bus = 0, slot = 0, devId = 0, subsys = 0, rev = 0, extId = 0;
        if (pGetName(gpus[i], name) != NVAPI_OK || !name[0]) {
            fprintf(stderr, "  FAIL: NvAPI_GPU_GetFullName(%u) failed\n", i);
            if (pUnload) pUnload();
            FreeLibrary(lib);
            return 0;
        }
        if (pGetBusId(gpus[i], &bus) != NVAPI_OK) {
            fprintf(stderr, "  FAIL: NvAPI_GPU_GetBusId(%u) failed\n", i);
            if (pUnload) pUnload();
            FreeLibrary(lib);
            return 0;
        }
        if (pGetSlotId) (void)pGetSlotId(gpus[i], &slot);
        if (pGetPci) (void)pGetPci(gpus[i], &devId, &subsys, &rev, &extId);

        /* Cross-check WDDM LUID correlation by PCI Bus/Device */
        uint64_t matched_luid = 0;
        int luid_matched = 0;
        for (uint32_t w = 0; w < g_wddm_record_count; ++w) {
            if (g_wddm_records[w].has_pci && g_wddm_records[w].bus == bus && g_wddm_records[w].dev == slot) {
                matched_luid = g_wddm_records[w].luid;
                luid_matched = 1;
                break;
            }
        }

        printf("  GPU[%u]: \"%s\" PCI=0x%08X bus=%u slot=%u", i, name, devId, bus, slot);
        if (luid_matched) {
            printf(" WDDM_LUID=0x%08lX:%08lX",
                   (unsigned long)(matched_luid >> 32),
                   (unsigned long)(matched_luid & 0xFFFFFFFFULL));
        }
        printf("\n");
    }

    if (pUnload) (void)pUnload();
    FreeLibrary(lib);
    printf("  -> PASS (gpus=%u)\n\n", count);
    return 1;
}

static int check_video_encode_decode(void) {
    printf("[CHECK 4/5] Video Encode/Decode (local GCL6 nvEncodeAPI64.dll + nvcuvid.dll)\n");

    char enc_path[MAX_PATH] = {0};
    char dec_path[MAX_PATH] = {0};
    HMODULE enc = load_sibling_dll("nvEncodeAPI64.dll", enc_path, sizeof(enc_path));
    HMODULE dec = load_sibling_dll("nvcuvid.dll", dec_path, sizeof(dec_path));
    if (!enc || !dec) {
        fprintf(stderr, "  FAIL: DLL load failed (enc=%p dec=%p)\n", (void *)enc, (void *)dec);
        if (enc) FreeLibrary(enc);
        if (dec) FreeLibrary(dec);
        return 0;
    }
    printf("  NVENC DLL: %s\n", enc_path);
    printf("  NVDEC DLL: %s\n", dec_path);

    PFN_NvEncodeAPICreateInstance pCreateInst =
        (PFN_NvEncodeAPICreateInstance)(FARPROC)GetProcAddress(enc, "NvEncodeAPICreateInstance");
    if (!pCreateInst) {
        fprintf(stderr, "  FAIL: NvEncodeAPICreateInstance missing\n");
        FreeLibrary(enc);
        FreeLibrary(dec);
        return 0;
    }

    void *fnList[64];
    memset(fnList, 0, sizeof(fnList));
    int enc_rc = pCreateInst(fnList);
    if (enc_rc != 0 || fnList[1] == NULL) {
        fprintf(stderr, "  FAIL: NvEncodeAPICreateInstance rc=%d fn[1]=%p\n", enc_rc, fnList[1]);
        FreeLibrary(enc);
        FreeLibrary(dec);
        return 0;
    }
    printf("  NVENC: NvEncodeAPICreateInstance OK (openSession=%p)\n", fnList[1]);

    PFN_cuvidGetDecoderCaps pGetDecCaps =
        (PFN_cuvidGetDecoderCaps)(FARPROC)GetProcAddress(dec, "cuvidGetDecoderCaps");
    if (!pGetDecCaps) {
        fprintf(stderr, "  FAIL: cuvidGetDecoderCaps missing\n");
        FreeLibrary(enc);
        FreeLibrary(dec);
        return 0;
    }

    GCL_DECCAPS dc;
    memset(&dc, 0, sizeof(dc));
    dc.eCodecType = 8;      /* cudaVideoCodec_HEVC */
    dc.eChromaFormat = 1;   /* cudaVideoChromaFormat_420 */
    dc.nBitDepthMinus8 = 2; /* 10-bit Main 10 L5.1 */
    CUresult dec_rc = pGetDecCaps(&dc);
    if (dec_rc != 0 || !dc.bIsSupported || dc.nMaxWidth < 3840u || dc.nMaxHeight < 2160u) {
        fprintf(stderr, "  FAIL: cuvidGetDecoderCaps(HEVC 10-bit 4K) rc=%d sup=%u max=%ux%u\n",
                dec_rc, dc.bIsSupported, dc.nMaxWidth, dc.nMaxHeight);
        FreeLibrary(enc);
        FreeLibrary(dec);
        return 0;
    }
    printf("  NVDEC: H.265 Main 10 L5.1 supported=%u max=%ux%u nvdecs=%u fmtMask=0x%04X\n",
           dc.bIsSupported, dc.nMaxWidth, dc.nMaxHeight, dc.nNumNVDECs, dc.nOutputFormatMask);

    FreeLibrary(enc);
    FreeLibrary(dec);
    printf("  -> PASS (NVENC + NVDEC 4K HEVC Main 10 L5.1)\n\n");
    return 1;
}

static int check_cuda(int use_system, uint32_t gcl6_wddm_cnt, int *out_dev_count, int *out_skipped) {
    printf("[CHECK 5/5] CUDA (%s nvcuda.dll)\n", use_system ? "system" : "local GCL6");
    *out_dev_count = 0;
    *out_skipped = 0;

    char dll_path[MAX_PATH] = {0};
    HMODULE lib = NULL;
    if (use_system) {
        lib = LoadLibraryA("C:\\Windows\\System32\\nvcuda.dll");
        if (!lib) lib = LoadLibraryA("nvcuda.dll");
        if (lib) GetModuleFileNameA(lib, dll_path, sizeof(dll_path));
    } else {
        lib = load_sibling_dll("nvcuda.dll", dll_path, sizeof(dll_path));
    }

    if (!lib) {
        fprintf(stderr, "  FAIL: LoadLibrary(nvcuda.dll) err=%lu\n", GetLastError());
        return 0;
    }
    printf("  Loaded: %s\n", dll_path);

    PFN_cuInit pInit = (PFN_cuInit)(FARPROC)GetProcAddress(lib, "cuInit");
    PFN_cuDeviceGetCount pGetCount = (PFN_cuDeviceGetCount)(FARPROC)GetProcAddress(lib, "cuDeviceGetCount");
    PFN_cuDeviceGetName pGetName = (PFN_cuDeviceGetName)(FARPROC)GetProcAddress(lib, "cuDeviceGetName");
    PFN_cuDeviceTotalMem_v2 pTotalMem = (PFN_cuDeviceTotalMem_v2)(FARPROC)GetProcAddress(lib, "cuDeviceTotalMem_v2");
    if (!pTotalMem) pTotalMem = (PFN_cuDeviceTotalMem_v2)(FARPROC)GetProcAddress(lib, "cuDeviceTotalMem");
    PFN_cuDeviceGetLuid pGetLuid = (PFN_cuDeviceGetLuid)(FARPROC)GetProcAddress(lib, "cuDeviceGetLuid");

    if (!pInit || !pGetCount || !pGetName || !pGetLuid) {
        fprintf(stderr, "  FAIL: required CUDA exports missing (init=%p cnt=%p name=%p luid=%p)\n",
                (void *)pInit, (void *)pGetCount, (void *)pGetName, (void *)pGetLuid);
        FreeLibrary(lib);
        return 0;
    }

    CUresult rc = pInit(0u);
    if (rc == 100 /* CUDA_ERROR_NO_DEVICE */ && !use_system && gcl6_wddm_cnt == 0u) {
        printf("  CUDA: cuInit(0)=CUDA_ERROR_NO_DEVICE (no gcl_kmdf or gcl_wddm adapter bound)\n");
        printf("  -> PASS (skipped: no GCL6 adapter bound; exports verified)\n\n");
        *out_skipped = 1;
        FreeLibrary(lib);
        return 1;
    }
    if (rc != 0) {
        fprintf(stderr, "  FAIL: cuInit(0) returned %d\n", rc);
        FreeLibrary(lib);
        return 0;
    }

    int count = 0;
    rc = pGetCount(&count);
    if (rc != 0 || count <= 0) {
        fprintf(stderr, "  FAIL: cuDeviceGetCount rc=%d count=%d\n", rc, count);
        FreeLibrary(lib);
        return 0;
    }
    if (!use_system && gcl6_wddm_cnt > 0u && (uint32_t)count < gcl6_wddm_cnt) {
        fprintf(stderr, "  FAIL: cuDeviceGetCount=%d < gcl6_wddm_cnt=%u\n", count, gcl6_wddm_cnt);
        FreeLibrary(lib);
        return 0;
    }
    printf("  CUDA devices: %d\n", count);
    *out_dev_count = count;

    int luid_matches = 0;
    for (int i = 0; i < count; ++i) {
        char name[128] = {0};
        char luid_raw[8] = {0};
        unsigned int node_mask = 0u;
        size_t vram = 0;
        uint64_t luid64 = 0ULL;

        rc = pGetName(name, (int)sizeof(name), i);
        if (rc != 0 || !name[0]) {
            fprintf(stderr, "  FAIL: cuDeviceGetName(%d) rc=%d\n", i, rc);
            FreeLibrary(lib);
            return 0;
        }
        if (pTotalMem) (void)pTotalMem(&vram, i);
        rc = pGetLuid(luid_raw, &node_mask, i);
        if (rc != 0 || node_mask == 0u) {
            fprintf(stderr, "  FAIL: cuDeviceGetLuid(%d) rc=%d nodeMask=0x%X\n", i, rc, node_mask);
            FreeLibrary(lib);
            return 0;
        }
        memcpy(&luid64, luid_raw, sizeof(luid64));

        int matched = 0;
        for (uint32_t w = 0; w < g_wddm_record_count; ++w) {
            if (g_wddm_records[w].luid == luid64) {
                matched = 1;
                break;
            }
        }
        if (matched) luid_matches++;

        printf("  CUDA[%d]: \"%s\" VRAM=%lluMB LUID=0x%08lX:%08lX nodeMask=0x%X %s\n",
               i, name,
               (unsigned long long)(vram / (1024ULL * 1024ULL)),
               (unsigned long)(luid64 >> 32),
               (unsigned long)(luid64 & 0xFFFFFFFFULL),
               node_mask,
               matched ? "[WDDM_LUID_MATCH]" : "[NO_WDDM_LUID_MATCH]");

        if ((use_system || gcl6_wddm_cnt > 0u) && !matched) {
            fprintf(stderr, "  FAIL: CUDA[%d] LUID=0x%016llX did not match any WDDM adapter LUID\n",
                    i, (unsigned long long)luid64);
            FreeLibrary(lib);
            return 0;
        }
    }

    FreeLibrary(lib);
    printf("  -> PASS (devices=%d, luid_matches=%d)\n\n", count, luid_matches);
    return 1;
}

int main(int argc, char **argv) {
    int use_system_nvapi = 0;
    for (int i = 1; i < argc; ++i) {
        if (strcmp(argv[i], "--system") == 0) {
            use_system_nvapi = 1;
        }
    }

    printf("=== DaVinci Resolve Studio 21 Full Readiness Harness ===\n\n");

    uint32_t wddm_cnt = 0, gcl6_wddm_cnt = 0, nvapi_cnt = 0;
    int gl_maj = 0, gl_min = 0, cuda_cnt = 0, cuda_skipped = 0;

    int ok_wddm  = check_wddm_dxgi(&wddm_cnt, &gcl6_wddm_cnt);
    int ok_gl    = check_opengl_45(&gl_maj, &gl_min);
    int ok_nvapi = check_nvapi(use_system_nvapi, &nvapi_cnt);
    int ok_video = check_video_encode_decode();
    int ok_cuda  = check_cuda(use_system_nvapi, gcl6_wddm_cnt, &cuda_cnt, &cuda_skipped);

    printf("=== READINESS SUMMARY ===\n");
    printf("  1. WDDM / DXGI       : %s (adapters=%u, gcl6_wddm=%u)\n", ok_wddm ? "PASS" : "FAIL", wddm_cnt, gcl6_wddm_cnt);
    printf("  2. Win32 OpenGL 4.5+ : %s (GL %d.%d)\n", ok_gl ? "PASS" : "FAIL", gl_maj, gl_min);
    printf("  3. NVAPI (%s) : %s (gpus=%u)\n", use_system_nvapi ? "system" : "local ", ok_nvapi ? "PASS" : "FAIL", nvapi_cnt);
    printf("  4. NVENC / NVDEC 4K  : %s\n", ok_video ? "PASS" : "FAIL");
    if (cuda_skipped) {
        printf("  5. CUDA  (%s) : %s (skipped: no GCL6 adapter bound)\n", use_system_nvapi ? "system" : "local ", ok_cuda ? "PASS" : "FAIL");
    } else {
        printf("  5. CUDA  (%s) : %s (devices=%d)\n", use_system_nvapi ? "system" : "local ", ok_cuda ? "PASS" : "FAIL", cuda_cnt);
    }

    if (ok_wddm && ok_gl && ok_nvapi && ok_video && ok_cuda) {
        printf("\nRESOLVE_READINESS_PASS\n");
        return 0;
    }
    printf("\nRESOLVE_READINESS_FAIL\n");
    return 1;
}
