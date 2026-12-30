/*
 * GCL6 Universal Vulkan 1.3 Installable Client Driver (ICD v5) — Thin Win32 Probe Shim
 *
 * All Vulkan 1.3 / WSI / Descriptor / Graphics / Ray-Tracing C-ABI entry points
 * and procedure dispatch tables are exported directly by the #![no_std] Rust
 * static library (gcl_vk_rs.lib :: icd_abi).
 *
 * This C unit exists solely to probe live GCL6 GPUs via nvcuda.dll on first
 * vkCreateInstance and wire the live CUDA VRAM/PTX vtable into Rust, falling
 * back cleanly to virtual multi-vendor adapters when nvcuda.dll is absent.
 */

#include <windows.h>
#include <stdint.h>
#include <stddef.h>

typedef int32_t  VkResult;
typedef uint64_t CUdeviceptr;
typedef int      CUdevice;
typedef void*    CUcontext;
typedef void*    CUmodule;
typedef void*    CUfunction;
typedef void*    CUstream;

#define VK_SUCCESS 0

typedef int (*pfn_cuInit)(unsigned int);
typedef int (*pfn_cuDeviceGetCount)(int*);
typedef int (*pfn_cuDeviceGet)(CUdevice*, int);
typedef int (*pfn_cuDeviceGetName)(char*, int, int);
typedef int (*pfn_cuDeviceGetPCIBusId)(char*, int, int);
typedef int (*pfn_cuDeviceTotalMem_v2)(size_t*, int);
typedef int (*pfn_gclQueryPciIds)(int, uint32_t*, uint32_t*);
typedef int (*pfn_cuDevicePrimaryCtxRetain)(CUcontext*, CUdevice);
typedef int (*pfn_cuCtxCreate_v2)(CUcontext*, unsigned int, CUdevice);
typedef int (*pfn_cuCtxSetCurrent)(CUcontext);
typedef int (*pfn_cuCtxGetCurrent)(CUcontext*);
typedef int (*pfn_cuCtxSynchronize)(void);
typedef int (*pfn_cuMemAlloc_v2)(CUdeviceptr*, size_t);
typedef int (*pfn_cuMemFree_v2)(CUdeviceptr);
typedef int (*pfn_cuMemcpyHtoD_v2)(CUdeviceptr, const void*, size_t);
typedef int (*pfn_cuMemcpyDtoH_v2)(void*, CUdeviceptr, size_t);
typedef int (*pfn_cuMemcpyDtoD_v2)(CUdeviceptr, CUdeviceptr, size_t);
typedef int (*pfn_cuModuleLoadData)(CUmodule*, const void*);
typedef int (*pfn_cuModuleUnload)(CUmodule);
typedef int (*pfn_cuModuleGetFunction)(CUfunction*, CUmodule, const char*);
typedef int (*pfn_cuLaunchKernel)(CUfunction, unsigned int, unsigned int, unsigned int,
                                  unsigned int, unsigned int, unsigned int,
                                  unsigned int, CUstream, void**, void**);

typedef struct GclCudaVtable {
    CUdevice                dev;
    CUcontext               ctx;
    pfn_cuCtxSetCurrent     f_ctx_set_current;
    pfn_cuCtxGetCurrent     f_ctx_get_current;
    pfn_cuCtxSynchronize    f_ctx_sync;
    pfn_cuMemAlloc_v2       f_mem_alloc;
    pfn_cuMemFree_v2        f_mem_free;
    pfn_cuMemcpyHtoD_v2     f_memcpy_htod;
    pfn_cuMemcpyDtoH_v2     f_memcpy_dtoh;
    pfn_cuMemcpyDtoD_v2     f_memcpy_dtod;
    pfn_cuModuleLoadData    f_mod_load_data;
    pfn_cuModuleUnload      f_mod_unload;
    pfn_cuModuleGetFunction f_mod_get_func;
    pfn_cuLaunchKernel      f_launch_kernel;
} GclCudaVtable;

typedef BOOL (WINAPI *pfn_IsWindow)(HWND);
typedef BOOL (WINAPI *pfn_GetClientRect)(HWND, LPRECT);
typedef HDC  (WINAPI *pfn_GetDC)(HWND);
typedef int  (WINAPI *pfn_ReleaseDC)(HWND, HDC);
typedef int  (WINAPI *pfn_StretchDIBits)(HDC, int, int, int, int, int, int, int, int,
                                         const void*, const BITMAPINFO*, UINT, DWORD);
typedef int  (WINAPI *pfn_SetDIBitsToDevice)(HDC, int, int, DWORD, DWORD, int, int,
                                             UINT, UINT, const void*, const BITMAPINFO*, UINT);

typedef struct GclWsiVtable {
    pfn_IsWindow          f_is_window;
    pfn_GetClientRect     f_get_client_rect;
    pfn_GetDC             f_get_dc;
    pfn_ReleaseDC         f_release_dc;
    pfn_StretchDIBits     f_stretch_dibits;
    pfn_SetDIBitsToDevice f_set_dibits_to_device;
} GclWsiVtable;

/* Rust FFI imports from gcl_vk_rs.lib */
extern void     gcl_vk_clear_adapters(void);
extern void     gcl_vk_init_virtual_adapters(void);
extern VkResult gcl_vk_register_adapter(uint32_t vendor_id, uint32_t device_id, const char* name_cstr,
                                        uint64_t vram_bytes, uint32_t pci_domain, uint32_t pci_bus,
                                        uint32_t pci_device, uint32_t pci_function, uint32_t ordinal,
                                        uint32_t is_virtual);
extern VkResult gcl_vk_parse_pci_bdf(const char* bdf_cstr, uint32_t* out_domain, uint32_t* out_bus,
                                     uint32_t* out_device, uint32_t* out_function);
extern uint32_t gcl_vk_cuda_init(const GclCudaVtable* vtable);
extern uint32_t gcl_vk_set_wsi_vtable(const GclWsiVtable* vtable);
extern void     gcl_vk_set_probe_hook(void (*hook)(void));

static INIT_ONCE g_probe_once = INIT_ONCE_STATIC_INIT;

static void init_wsi_vtable(void) {
    HMODULE huser32 = LoadLibraryA("user32.dll");
    HMODULE hgdi32  = LoadLibraryA("gdi32.dll");
    if (!huser32 || !hgdi32) {
        return;
    }
    GclWsiVtable wsi;
    wsi.f_is_window            = (pfn_IsWindow)GetProcAddress(huser32, "IsWindow");
    wsi.f_get_client_rect      = (pfn_GetClientRect)GetProcAddress(huser32, "GetClientRect");
    wsi.f_get_dc               = (pfn_GetDC)GetProcAddress(huser32, "GetDC");
    wsi.f_release_dc           = (pfn_ReleaseDC)GetProcAddress(huser32, "ReleaseDC");
    wsi.f_stretch_dibits       = (pfn_StretchDIBits)GetProcAddress(hgdi32, "StretchDIBits");
    wsi.f_set_dibits_to_device = (pfn_SetDIBitsToDevice)GetProcAddress(hgdi32, "SetDIBitsToDevice");
    if (wsi.f_get_dc && wsi.f_release_dc && (wsi.f_stretch_dibits || wsi.f_set_dibits_to_device)) {
        gcl_vk_set_wsi_vtable(&wsi);
    }
}

static BOOL CALLBACK probe_adapters_once(PINIT_ONCE init_once, PVOID param, PVOID* ctx) {
    (void)init_once;
    (void)param;
    (void)ctx;

    int registered = 0;
    HMODULE hcu = LoadLibraryA("nvcuda.dll");
    if (hcu != NULL) {
        pfn_cuInit f_init = (pfn_cuInit)GetProcAddress(hcu, "cuInit");
        pfn_cuDeviceGetCount f_cnt = (pfn_cuDeviceGetCount)GetProcAddress(hcu, "cuDeviceGetCount");
        pfn_cuDeviceGetName f_name = (pfn_cuDeviceGetName)GetProcAddress(hcu, "cuDeviceGetName");
        pfn_cuDeviceGetPCIBusId f_bdf = (pfn_cuDeviceGetPCIBusId)GetProcAddress(hcu, "cuDeviceGetPCIBusId");
        pfn_cuDeviceTotalMem_v2 f_mem = (pfn_cuDeviceTotalMem_v2)GetProcAddress(hcu, "cuDeviceTotalMem_v2");
        pfn_gclQueryPciIds f_pci = (pfn_gclQueryPciIds)GetProcAddress(hcu, "gclQueryPciIds");

        int count = 0;
        if (f_init && f_cnt && f_init(0) == 0 && f_cnt(&count) == 0 && count > 0) {
            gcl_vk_clear_adapters();
            if (count > 16) count = 16;
            for (int i = 0; i < count; i++) {
                char name[256] = "GCL6 Live NVIDIA GPU";
                char bdf[64] = "";
                size_t total_mem = (size_t)8ULL * 1024ULL * 1024ULL * 1024ULL;
                uint32_t dom = 0, bus = (uint32_t)(i + 1), dev = 0, fn = 0;
                uint32_t pci_dev_id = 0x2684;
                uint32_t pci_subsys = 0;

                if (f_name) f_name(name, (int)sizeof(name), i);
                if (f_mem) f_mem(&total_mem, i);
                if (f_bdf && f_bdf(bdf, (int)sizeof(bdf), i) == 0) {
                    gcl_vk_parse_pci_bdf(bdf, &dom, &bus, &dev, &fn);
                }
                if (f_pci) {
                    f_pci(i, &pci_dev_id, &pci_subsys);
                }
                if (gcl_vk_register_adapter(0x10DE, pci_dev_id & 0xFFFF, name, (uint64_t)total_mem,
                                            dom, bus, dev, fn, (uint32_t)i, 0) == VK_SUCCESS) {
                    registered++;
                }
            }

            /* Wire live CUDA context for DEVICE_LOCAL VRAM backing & D2D copies */
            pfn_cuDeviceGet f_dev_get = (pfn_cuDeviceGet)GetProcAddress(hcu, "cuDeviceGet");
            pfn_cuDevicePrimaryCtxRetain f_pctx = (pfn_cuDevicePrimaryCtxRetain)GetProcAddress(hcu, "cuDevicePrimaryCtxRetain");
            pfn_cuCtxCreate_v2 f_ctx_create = (pfn_cuCtxCreate_v2)GetProcAddress(hcu, "cuCtxCreate_v2");
            pfn_cuCtxSetCurrent f_ctx_set = (pfn_cuCtxSetCurrent)GetProcAddress(hcu, "cuCtxSetCurrent");
            pfn_cuCtxGetCurrent f_ctx_get = (pfn_cuCtxGetCurrent)GetProcAddress(hcu, "cuCtxGetCurrent");
            pfn_cuCtxSynchronize f_ctx_sync = (pfn_cuCtxSynchronize)GetProcAddress(hcu, "cuCtxSynchronize");
            pfn_cuMemAlloc_v2 f_alloc = (pfn_cuMemAlloc_v2)GetProcAddress(hcu, "cuMemAlloc_v2");
            pfn_cuMemFree_v2 f_free = (pfn_cuMemFree_v2)GetProcAddress(hcu, "cuMemFree_v2");
            pfn_cuMemcpyHtoD_v2 f_htod = (pfn_cuMemcpyHtoD_v2)GetProcAddress(hcu, "cuMemcpyHtoD_v2");
            pfn_cuMemcpyDtoH_v2 f_dtoh = (pfn_cuMemcpyDtoH_v2)GetProcAddress(hcu, "cuMemcpyDtoH_v2");
            pfn_cuMemcpyDtoD_v2 f_dtod = (pfn_cuMemcpyDtoD_v2)GetProcAddress(hcu, "cuMemcpyDtoD_v2");
            pfn_cuModuleLoadData f_mod_load = (pfn_cuModuleLoadData)GetProcAddress(hcu, "cuModuleLoadData");
            pfn_cuModuleUnload f_mod_unload = (pfn_cuModuleUnload)GetProcAddress(hcu, "cuModuleUnload");
            pfn_cuModuleGetFunction f_mod_func = (pfn_cuModuleGetFunction)GetProcAddress(hcu, "cuModuleGetFunction");
            pfn_cuLaunchKernel f_launch = (pfn_cuLaunchKernel)GetProcAddress(hcu, "cuLaunchKernel");

            if (f_dev_get && (f_pctx || f_ctx_create) && f_ctx_set && f_ctx_sync &&
                f_alloc && f_free && f_htod && f_dtoh && f_dtod) {
                CUdevice cu_dev = 0;
                if (f_dev_get(&cu_dev, 0) == 0) {
                    CUcontext cu_ctx = NULL;
                    if (f_pctx && f_pctx(&cu_ctx, cu_dev) != 0) {
                        cu_ctx = NULL;
                    }
                    if (!cu_ctx && f_ctx_create && f_ctx_create(&cu_ctx, 0, cu_dev) != 0) {
                        cu_ctx = NULL;
                    }
                    if (cu_ctx && f_ctx_set(cu_ctx) == 0) {
                        GclCudaVtable vt;
                        vt.dev = cu_dev;
                        vt.ctx = cu_ctx;
                        vt.f_ctx_set_current = f_ctx_set;
                        vt.f_ctx_get_current = f_ctx_get;
                        vt.f_ctx_sync = f_ctx_sync;
                        vt.f_mem_alloc = f_alloc;
                        vt.f_mem_free = f_free;
                        vt.f_memcpy_htod = f_htod;
                        vt.f_memcpy_dtoh = f_dtoh;
                        vt.f_memcpy_dtod = f_dtod;
                        vt.f_mod_load_data = f_mod_load;
                        vt.f_mod_unload = f_mod_unload;
                        vt.f_mod_get_func = f_mod_func;
                        vt.f_launch_kernel = f_launch;
                        gcl_vk_cuda_init(&vt);
                    }
                }
            }
        }
    }

    if (registered == 0) {
        gcl_vk_init_virtual_adapters();
    }
    init_wsi_vtable();
    return TRUE;
}

static void ensure_probed(void) {
    InitOnceExecuteOnce(&g_probe_once, probe_adapters_once, NULL, NULL);
}

BOOL WINAPI DllMain(HINSTANCE hinst, DWORD reason, LPVOID reserved) {
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(hinst);
        gcl_vk_set_probe_hook(ensure_probed);
    }
    return TRUE;
}
