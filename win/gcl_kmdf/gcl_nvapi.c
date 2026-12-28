#include <windows.h>
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>

#define NVAPI_OK                           0
#define NVAPI_ERROR                       -1
#define NVAPI_API_NOT_INITIALIZED         -4
#define NVAPI_INVALID_ARGUMENT            -5
#define NVAPI_NVIDIA_DEVICE_NOT_FOUND     -6
#define NVAPI_END_ENUMERATION             -7
#define NVAPI_INVALID_HANDLE              -8
#define NVAPI_INCOMPATIBLE_STRUCT_VERSION -9

#define NVAPI_SHORT_STRING_MAX            64
#define NVAPI_MAX_PHYSICAL_GPUS           64
#define NVAPI_MAX_LOGICAL_GPUS            64
#define GCL_NVAPI_MAX_DEVS                16

/* WDDM / D3DKMT + GCL6 Escape definitions for live gcl_wddm.sys discovery & LUID sync */
#define GCL_WDDM_ESC_MAGIC                0x364C4347u /* 'GCL6' */
#define GCL_WDDM_ESC_QUERY_INFO           1u
#define GCL_WDDM_ESC_PCI_IDENTITY         7u
#define GCL_WDDM_ESC_QUERY_INFO_FULL      80u
#define GCL_WDDM_ESC_PCI_IDENTITY_FULL    96u
#define GCL_WDDM_MAX_ENUM_ADAPTERS        16u
#define D3DKMT_ESCAPE_DRIVERPRIVATE       0u
#define KMTQAITYPE_ADAPTERADDRESS         6u

#define NV_GPU_BUS_TYPE_PCI_EXPRESS       3u
#define NV_GPU_TYPE_DISCRETE              2u

typedef UINT D3DKMT_HANDLE;

typedef struct _GCL_D3DKMT_ADAPTERINFO {
    D3DKMT_HANDLE hAdapter;
    LUID          AdapterLuid;
    ULONG         NumOfSources;
    BOOL          bPresentMoveRegionsPreferred;
} GCL_D3DKMT_ADAPTERINFO;

typedef struct _GCL_D3DKMT_ENUMADAPTERS {
    ULONG                  NumAdapters;
    GCL_D3DKMT_ADAPTERINFO Adapters[GCL_WDDM_MAX_ENUM_ADAPTERS];
} GCL_D3DKMT_ENUMADAPTERS;

typedef struct _GCL_D3DKMT_ENUMADAPTERS2 {
    ULONG                   NumAdapters;
    GCL_D3DKMT_ADAPTERINFO *pAdapters;
} GCL_D3DKMT_ENUMADAPTERS2;

typedef struct _GCL_D3DKMT_CLOSEADAPTER {
    D3DKMT_HANDLE hAdapter;
} GCL_D3DKMT_CLOSEADAPTER;

typedef struct _GCL_D3DDDI_ESCAPEFLAGS {
    UINT Value;
} GCL_D3DDDI_ESCAPEFLAGS;

typedef struct _GCL_D3DKMT_ESCAPE {
    D3DKMT_HANDLE          hAdapter;
    D3DKMT_HANDLE          hDevice;
    UINT                   Type;
    GCL_D3DDDI_ESCAPEFLAGS Flags;
    VOID                  *pPrivateDriverData;
    UINT                   PrivateDriverDataSize;
    D3DKMT_HANDLE          hContext;
} GCL_D3DKMT_ESCAPE;

typedef struct _GCL_D3DKMT_QUERYADAPTERINFO {
    D3DKMT_HANDLE hAdapter;
    UINT          Type;
    VOID         *pPrivateDriverData;
    UINT          PrivateDriverDataSize;
} GCL_D3DKMT_QUERYADAPTERINFO;

typedef struct _GCL_D3DKMT_ADAPTERADDRESS {
    UINT BusNumber;
    UINT DeviceNumber;
    UINT FunctionNumber;
} GCL_D3DKMT_ADAPTERADDRESS;

typedef LONG (WINAPI *PFN_D3DKMTEnumAdapters2)(GCL_D3DKMT_ENUMADAPTERS2 *pData);
typedef LONG (WINAPI *PFN_D3DKMTEnumAdapters)(GCL_D3DKMT_ENUMADAPTERS *pData);
typedef LONG (WINAPI *PFN_D3DKMTCloseAdapter)(const GCL_D3DKMT_CLOSEADAPTER *pData);
typedef LONG (WINAPI *PFN_D3DKMTEscape)(const GCL_D3DKMT_ESCAPE *pData);
typedef LONG (WINAPI *PFN_D3DKMTQueryAdapterInfo)(const GCL_D3DKMT_QUERYADAPTERINFO *pData);

typedef struct _GCL_WDDM_ESC_HEADER {
    uint32_t magic;
    uint32_t opcode;
    uint32_t arg0;
    uint32_t status;
} GCL_WDDM_ESC_HEADER;

typedef struct _GCL_WDDM_ESC_ADAPTER_INFO {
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
} GCL_WDDM_ESC_ADAPTER_INFO;

typedef struct _GCL_WDDM_ESC_PCI_IDENTITY_REP {
    uint32_t pci_domain;
    uint32_t pci_bus;
    uint32_t pci_dev;
    uint32_t pci_func;
    uint16_t vendor_id;
    uint16_t device_id;
    uint32_t subsys_id;
    uint32_t boot0;
    uint32_t reserved;
    uint64_t adapter_luid;
    uint64_t vram_bytes;
    uint64_t bar0_phys;
    uint64_t bar0_len;
    uint64_t bar1_phys;
    uint64_t bar1_len;
} GCL_WDDM_ESC_PCI_IDENTITY_REP;

typedef char gcl_nvapi_assert_hdr_sz[(sizeof(GCL_WDDM_ESC_HEADER) == 16u) ? 1 : -1];
typedef char gcl_nvapi_assert_info_sz[(sizeof(GCL_WDDM_ESC_ADAPTER_INFO) == 64u) ? 1 : -1];
typedef char gcl_nvapi_assert_pciid_sz[(sizeof(GCL_WDDM_ESC_PCI_IDENTITY_REP) == 80u) ? 1 : -1];

typedef int NvAPI_Status;
typedef unsigned int NvU32;
typedef void *NvPhysicalGpuHandle;
typedef void *NvLogicalGpuHandle;
typedef void *NvDisplayHandle;
typedef char NvAPI_ShortString[NVAPI_SHORT_STRING_MAX];

/* Rust FFI imports from gcl_nvapi_rs.lib */
extern const void *gcl_nvapi_dispatch(uint32_t id, const void *const *table, size_t table_len);
extern int32_t gcl_nvapi_error_message(int32_t status, uint8_t *out_buf);
extern int32_t gcl_nvapi_interface_version(uint8_t *out_buf);
extern int32_t gcl_nvapi_driver_branch(uint32_t *out_ver, uint8_t *out_branch);
extern int32_t gcl_nvapi_format_short_string(uint8_t *dst, const uint8_t *src, size_t src_len);
extern size_t  gcl_nvapi_encode_phys_handle(uint32_t idx);
extern int32_t gcl_nvapi_decode_phys_handle(size_t handle, uint32_t count, uint32_t *out_idx);
extern size_t  gcl_nvapi_encode_logic_handle(uint32_t idx);
extern size_t  gcl_nvapi_encode_disp_handle(uint32_t idx);
extern int32_t gcl_nvapi_decode_disp_handle(size_t handle, uint32_t count, uint32_t *out_idx);
extern int32_t gcl_nvapi_parse_pci_bus_id(const uint8_t *s, size_t len, uint32_t *out_domain, uint32_t *out_bus, uint32_t *out_slot);
extern int32_t gcl_nvapi_pack_pci_ids(uint32_t raw_dev_id, uint32_t raw_subsys_id, uint32_t raw_rev_id, uint32_t *out_dev, uint32_t *out_subsys, uint32_t *out_rev, uint32_t *out_ext);
extern uint32_t gcl_nvapi_compute_core_count(uint32_t cc_major, uint32_t cc_minor, uint32_t sm_count);
extern uint32_t gcl_nvapi_bytes_to_kb_u32(uint64_t bytes);
extern int32_t gcl_nvapi_fill_memory_info(uint8_t *raw_ptr, uint64_t total_bytes, uint64_t free_bytes);
extern int32_t gcl_nvapi_fill_memory_info_ex(uint8_t *raw_ptr, uint64_t total_bytes, uint64_t free_bytes);
extern int32_t gcl_nvapi_fill_thermal_settings(uint8_t *raw_ptr, uint32_t sensor_index, int32_t temp_c);
extern int32_t gcl_nvapi_fill_dynamic_pstates(uint8_t *raw_ptr, uint32_t gpu_util, uint32_t mem_util, uint32_t vid_util, uint32_t bus_util);
extern int32_t gcl_nvapi_default_vbios(uint32_t cc_major, uint32_t cc_minor, uint8_t *out_buf);

/* Dynamic nvcuda.dll function pointers */
typedef int (*pfn_cuInit)(unsigned int);
typedef int (*pfn_cuDeviceGetCount)(int *);
typedef int (*pfn_cuDeviceGetName)(char *, int, int);
typedef int (*pfn_cuDeviceGetPCIBusId)(char *, int, int);
typedef int (*pfn_cuDeviceTotalMem_v2)(size_t *, int);
typedef int (*pfn_cuMemGetInfo_v2)(size_t *, size_t *);
typedef int (*pfn_cuDeviceGetAttribute)(int *, int, int);
typedef int (*pfn_cuDevicePrimaryCtxRetain)(void **, int);
typedef int (*pfn_cuDevicePrimaryCtxRelease)(int);
typedef int (*pfn_cuCtxSetCurrent)(void *);
typedef int (*pfn_cuCtxGetCurrent)(void **);
typedef int (*pfn_gclQueryTelemetry)(int, uint64_t[6]);
typedef int (*pfn_gclQueryPciIds)(int, uint32_t *, uint32_t *);

static HMODULE g_cu_mod = NULL;
static pfn_cuInit f_cuInit = NULL;
static pfn_cuDeviceGetCount f_cuDeviceGetCount = NULL;
static pfn_cuDeviceGetName f_cuDeviceGetName = NULL;
static pfn_cuDeviceGetPCIBusId f_cuDeviceGetPCIBusId = NULL;
static pfn_cuDeviceTotalMem_v2 f_cuDeviceTotalMem = NULL;
static pfn_cuMemGetInfo_v2 f_cuMemGetInfo = NULL;
static pfn_cuDeviceGetAttribute f_cuDeviceGetAttribute = NULL;
static pfn_cuDevicePrimaryCtxRetain f_cuPrimaryRetain = NULL;
static pfn_cuDevicePrimaryCtxRelease f_cuPrimaryRelease = NULL;
static pfn_cuCtxSetCurrent f_cuCtxSetCurrent = NULL;
static pfn_cuCtxGetCurrent f_cuCtxGetCurrent = NULL;
static pfn_gclQueryTelemetry f_gclQueryTelemetry = NULL;
static pfn_gclQueryPciIds f_gclQueryPciIds = NULL;

typedef struct {
    char name[NVAPI_SHORT_STRING_MAX];
    uint32_t domain;
    uint32_t bus;
    uint32_t slot;
    uint32_t pci_dev_id;
    uint32_t pci_subsys_id;
    uint32_t pci_rev_id;
    uint32_t cc_major;
    uint32_t cc_minor;
    uint32_t sm_count;
    uint64_t total_mem_bytes;
    uint64_t free_mem_bytes;
    uint64_t luid;
    uint32_t boot0;
    int32_t  temp_c;
    uint32_t gpu_util;
    uint32_t mem_util;
    int      is_virtual;
} gcl_nvapi_dev;

static INIT_ONCE g_probe_once = INIT_ONCE_STATIC_INIT;
static LONG g_init_refs = 0;
static uint32_t g_dev_count = 0;
static gcl_nvapi_dev g_devs[GCL_NVAPI_MAX_DEVS];

static void load_nvcuda_sibling(void) {
    if (g_cu_mod) return;
    HMODULE self = NULL;
    if (GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            (LPCWSTR)&load_nvcuda_sibling,
            &self) && self) {
        wchar_t path[MAX_PATH];
        DWORD n = GetModuleFileNameW(self, path, MAX_PATH);
        if (n > 0 && n < MAX_PATH) {
            wchar_t *slash = wcsrchr(path, L'\\');
            if (slash && (size_t)(slash - path + 12) < MAX_PATH) {
                wcscpy_s(slash + 1, MAX_PATH - (size_t)(slash + 1 - path), L"nvcuda.dll");
                g_cu_mod = GetModuleHandleW(path);
                if (!g_cu_mod) {
                    g_cu_mod = LoadLibraryExW(
                        path, NULL,
                        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
                }
            }
        }
    }
    if (!g_cu_mod) {
        g_cu_mod = LoadLibraryA("nvcuda.dll");
    }
    if (!g_cu_mod) return;

    f_cuInit = (pfn_cuInit)GetProcAddress(g_cu_mod, "cuInit");
    f_cuDeviceGetCount = (pfn_cuDeviceGetCount)GetProcAddress(g_cu_mod, "cuDeviceGetCount");
    f_cuDeviceGetName = (pfn_cuDeviceGetName)GetProcAddress(g_cu_mod, "cuDeviceGetName");
    f_cuDeviceGetPCIBusId = (pfn_cuDeviceGetPCIBusId)GetProcAddress(g_cu_mod, "cuDeviceGetPCIBusId");
    f_cuDeviceTotalMem = (pfn_cuDeviceTotalMem_v2)GetProcAddress(g_cu_mod, "cuDeviceTotalMem_v2");
    if (!f_cuDeviceTotalMem) {
        f_cuDeviceTotalMem = (pfn_cuDeviceTotalMem_v2)GetProcAddress(g_cu_mod, "cuDeviceTotalMem");
    }
    f_cuMemGetInfo = (pfn_cuMemGetInfo_v2)GetProcAddress(g_cu_mod, "cuMemGetInfo_v2");
    f_cuDeviceGetAttribute = (pfn_cuDeviceGetAttribute)GetProcAddress(g_cu_mod, "cuDeviceGetAttribute");
    f_cuPrimaryRetain = (pfn_cuDevicePrimaryCtxRetain)GetProcAddress(g_cu_mod, "cuDevicePrimaryCtxRetain");
    f_cuPrimaryRelease = (pfn_cuDevicePrimaryCtxRelease)GetProcAddress(g_cu_mod, "cuDevicePrimaryCtxRelease");
    f_cuCtxSetCurrent = (pfn_cuCtxSetCurrent)GetProcAddress(g_cu_mod, "cuCtxSetCurrent");
    f_cuCtxGetCurrent = (pfn_cuCtxGetCurrent)GetProcAddress(g_cu_mod, "cuCtxGetCurrent");
    f_gclQueryTelemetry = (pfn_gclQueryTelemetry)GetProcAddress(g_cu_mod, "gclQueryTelemetry");
    f_gclQueryPciIds = (pfn_gclQueryPciIds)GetProcAddress(g_cu_mod, "gclQueryPciIds");
}

static uint64_t luid_to_u64(LUID luid) {
    return ((uint64_t)(uint32_t)luid.HighPart << 32) | (uint64_t)luid.LowPart;
}

static int wddm_query_adapter_pci_addr(
    PFN_D3DKMTQueryAdapterInfo pQuery,
    D3DKMT_HANDLE hAdapter,
    uint32_t *out_bus,
    uint32_t *out_slot)
{
    if (!pQuery || hAdapter == 0u) return 0;
    GCL_D3DKMT_ADAPTERADDRESS addr;
    GCL_D3DKMT_QUERYADAPTERINFO qai;
    memset(&addr, 0, sizeof(addr));
    memset(&qai, 0, sizeof(qai));
    qai.hAdapter = hAdapter;
    qai.Type = KMTQAITYPE_ADAPTERADDRESS;
    qai.pPrivateDriverData = &addr;
    qai.PrivateDriverDataSize = (UINT)sizeof(addr);
    if (pQuery(&qai) != 0) return 0;
    if (addr.BusNumber == 0xFFFFFFFFu || addr.DeviceNumber == 0xFFFFu) return 0;
    if (out_bus) *out_bus = (uint32_t)addr.BusNumber;
    if (out_slot) *out_slot = (uint32_t)addr.DeviceNumber;
    return 1;
}

static void wddm_fill_gpu_profile(
    uint16_t device_id,
    char *out_name,
    size_t out_name_cap,
    uint32_t *out_cc_maj,
    uint32_t *out_cc_min,
    uint32_t *out_sm)
{
    const char *known = NULL;
    uint32_t maj = 8u, min = 6u, sm = 68u;
    switch (device_id) {
        case 0x2206u: known = "NVIDIA GeForce RTX 3080 (GCL6 WDDM)"; maj = 8u; min = 6u; sm = 68u; break;
        case 0x2204u: known = "NVIDIA GeForce RTX 3090 (GCL6 WDDM)"; maj = 8u; min = 6u; sm = 82u; break;
        case 0x2208u: known = "NVIDIA GeForce RTX 3080 Ti (GCL6 WDDM)"; maj = 8u; min = 6u; sm = 80u; break;
        case 0x2684u: known = "NVIDIA GeForce RTX 4090 (GCL6 WDDM)"; maj = 8u; min = 9u; sm = 128u; break;
        case 0x2704u: known = "NVIDIA GeForce RTX 4080 (GCL6 WDDM)"; maj = 8u; min = 9u; sm = 76u; break;
        case 0x2B85u: known = "NVIDIA GeForce RTX 5090 (GCL6 WDDM)"; maj = 12u; min = 0u; sm = 170u; break;
        case 0x1B80u: known = "NVIDIA GeForce GTX 1080 (GCL6 WDDM)"; maj = 6u; min = 1u; sm = 20u; break;
        case 0x1B06u: known = "NVIDIA GeForce GTX 1080 Ti (GCL6 WDDM)"; maj = 6u; min = 1u; sm = 28u; break;
        default: break;
    }
    if (known) {
        snprintf(out_name, out_name_cap, "%s", known);
    } else {
        snprintf(out_name, out_name_cap, "NVIDIA GPU 0x%04X (GCL6 WDDM)", (unsigned int)device_id);
    }
    *out_cc_maj = maj;
    *out_cc_min = min;
    *out_sm = sm;
}

static ULONG wddm_enumerate_adapters(
    HMODULE gdi32,
    GCL_D3DKMT_ADAPTERINFO **out_list,
    int *out_heap_alloc)
{
    PFN_D3DKMTEnumAdapters2 pEnum2 = (PFN_D3DKMTEnumAdapters2)(FARPROC)GetProcAddress(gdi32, "D3DKMTEnumAdapters2");
    PFN_D3DKMTEnumAdapters pEnum1 = (PFN_D3DKMTEnumAdapters)(FARPROC)GetProcAddress(gdi32, "D3DKMTEnumAdapters");
    *out_list = NULL;
    *out_heap_alloc = 0;

    if (pEnum2) {
        GCL_D3DKMT_ENUMADAPTERS2 ea2;
        memset(&ea2, 0, sizeof(ea2));
        if (pEnum2(&ea2) == 0 && ea2.NumAdapters > 0u) {
            GCL_D3DKMT_ADAPTERINFO *buf = (GCL_D3DKMT_ADAPTERINFO *)HeapAlloc(
                GetProcessHeap(), HEAP_ZERO_MEMORY,
                (SIZE_T)ea2.NumAdapters * sizeof(GCL_D3DKMT_ADAPTERINFO));
            if (buf) {
                ea2.pAdapters = buf;
                if (pEnum2(&ea2) == 0 && ea2.NumAdapters > 0u) {
                    *out_list = buf;
                    *out_heap_alloc = 1;
                    return ea2.NumAdapters;
                }
                HeapFree(GetProcessHeap(), 0, buf);
            }
        }
    }
    if (pEnum1) {
        GCL_D3DKMT_ENUMADAPTERS ea1;
        memset(&ea1, 0, sizeof(ea1));
        if (pEnum1(&ea1) == 0 && ea1.NumAdapters > 0u) {
            ULONG cnt = ea1.NumAdapters;
            if (cnt > GCL_WDDM_MAX_ENUM_ADAPTERS) cnt = GCL_WDDM_MAX_ENUM_ADAPTERS;
            GCL_D3DKMT_ADAPTERINFO *buf = (GCL_D3DKMT_ADAPTERINFO *)HeapAlloc(
                GetProcessHeap(), HEAP_ZERO_MEMORY,
                (SIZE_T)cnt * sizeof(GCL_D3DKMT_ADAPTERINFO));
            if (buf) {
                memcpy(buf, ea1.Adapters, (SIZE_T)cnt * sizeof(GCL_D3DKMT_ADAPTERINFO));
                *out_list = buf;
                *out_heap_alloc = 1;
                return cnt;
            }
        }
    }
    return 0u;
}

static int wddm_query_pci_identity(
    PFN_D3DKMTEscape pEscape,
    D3DKMT_HANDLE hAdapter,
    GCL_WDDM_ESC_PCI_IDENTITY_REP *out_pci)
{
    uint8_t buf[GCL_WDDM_ESC_PCI_IDENTITY_FULL];
    GCL_WDDM_ESC_HEADER hdr;
    GCL_WDDM_ESC_PCI_IDENTITY_REP pci;
    GCL_D3DKMT_ESCAPE esc;

    if (!pEscape || hAdapter == 0u || !out_pci) return 0;

    memset(buf, 0, sizeof(buf));
    hdr.magic = GCL_WDDM_ESC_MAGIC;
    hdr.opcode = GCL_WDDM_ESC_PCI_IDENTITY;
    hdr.arg0 = 0u;
    hdr.status = 0xFFFFFFFFu;
    memcpy(buf, &hdr, sizeof(hdr));

    memset(&esc, 0, sizeof(esc));
    esc.hAdapter = hAdapter;
    esc.Type = D3DKMT_ESCAPE_DRIVERPRIVATE;
    esc.pPrivateDriverData = buf;
    esc.PrivateDriverDataSize = (UINT)sizeof(buf);

    if (pEscape(&esc) != 0) return 0;

    memcpy(&hdr, buf, sizeof(hdr));
    memcpy(&pci, buf + sizeof(hdr), sizeof(pci));
    if (hdr.magic != GCL_WDDM_ESC_MAGIC ||
        hdr.status != 0u ||
        pci.vendor_id == 0u || pci.vendor_id == 0xFFFFu ||
        pci.device_id == 0u || pci.device_id == 0xFFFFu) {
        return 0;
    }

    *out_pci = pci;
    return 1;
}

static void sync_wddm_luids_for_discovered_devs(void) {
    if (g_dev_count == 0u) return;
    HMODULE gdi32 = LoadLibraryA("gdi32.dll");
    if (!gdi32) return;

    PFN_D3DKMTCloseAdapter pClose = (PFN_D3DKMTCloseAdapter)(FARPROC)GetProcAddress(gdi32, "D3DKMTCloseAdapter");
    PFN_D3DKMTEscape pEscape = (PFN_D3DKMTEscape)(FARPROC)GetProcAddress(gdi32, "D3DKMTEscape");
    PFN_D3DKMTQueryAdapterInfo pQuery = (PFN_D3DKMTQueryAdapterInfo)(FARPROC)GetProcAddress(gdi32, "D3DKMTQueryAdapterInfo");

    GCL_D3DKMT_ADAPTERINFO *list = NULL;
    int heap_alloc = 0;
    ULONG count = wddm_enumerate_adapters(gdi32, &list, &heap_alloc);
    for (ULONG i = 0; i < count; ++i) {
        if (list[i].hAdapter != 0u) {
            uint32_t bus = 0u, slot = 0u;
            GCL_WDDM_ESC_PCI_IDENTITY_REP pci;
            int has_pci = wddm_query_pci_identity(pEscape, list[i].hAdapter, &pci);
            int has_addr = wddm_query_adapter_pci_addr(pQuery, list[i].hAdapter, &bus, &slot);
            if (!has_addr && has_pci) {
                bus = pci.pci_bus;
                slot = pci.pci_dev;
                has_addr = 1;
            }
            if (has_addr) {
                uint64_t luid64 = luid_to_u64(list[i].AdapterLuid);
                if (luid64 == 0ULL && has_pci) luid64 = pci.adapter_luid;
                for (uint32_t j = 0; j < g_dev_count; ++j) {
                    if (g_devs[j].bus == bus && g_devs[j].slot == slot) {
                        g_devs[j].luid = luid64;
                        if (has_pci) {
                            if (pci.subsys_id != 0u &&
                                (g_devs[j].pci_subsys_id == 0u || g_devs[j].pci_subsys_id == 0x10DEu)) {
                                g_devs[j].pci_subsys_id = pci.subsys_id;
                            }
                            if (pci.boot0 != 0u) {
                                g_devs[j].boot0 = pci.boot0;
                                g_devs[j].pci_rev_id = pci.boot0 & 0xFFu;
                            }
                        }
                    }
                }
            }
            if (pClose) {
                GCL_D3DKMT_CLOSEADAPTER ca;
                ca.hAdapter = list[i].hAdapter;
                (void)pClose(&ca);
            }
        }
    }
    if (heap_alloc && list) HeapFree(GetProcessHeap(), 0, list);
    FreeLibrary(gdi32);
}

static uint32_t probe_wddm_gcl6_adapters(void) {
    HMODULE gdi32 = LoadLibraryA("gdi32.dll");
    if (!gdi32) return 0u;

    PFN_D3DKMTCloseAdapter pClose = (PFN_D3DKMTCloseAdapter)(FARPROC)GetProcAddress(gdi32, "D3DKMTCloseAdapter");
    PFN_D3DKMTEscape pEscape = (PFN_D3DKMTEscape)(FARPROC)GetProcAddress(gdi32, "D3DKMTEscape");
    PFN_D3DKMTQueryAdapterInfo pQuery = (PFN_D3DKMTQueryAdapterInfo)(FARPROC)GetProcAddress(gdi32, "D3DKMTQueryAdapterInfo");

    if (!pEscape) {
        FreeLibrary(gdi32);
        return 0u;
    }

    GCL_D3DKMT_ADAPTERINFO *list = NULL;
    int heap_alloc = 0;
    ULONG count = wddm_enumerate_adapters(gdi32, &list, &heap_alloc);
    uint32_t found = 0u;

    for (ULONG i = 0; i < count; ++i) {
        D3DKMT_HANDLE hAdapter = list[i].hAdapter;
        if (hAdapter != 0u && found < GCL_NVAPI_MAX_DEVS) {
            uint8_t buf[GCL_WDDM_ESC_QUERY_INFO_FULL];
            GCL_WDDM_ESC_HEADER hdr;
            GCL_WDDM_ESC_ADAPTER_INFO info;
            GCL_D3DKMT_ESCAPE esc;

            memset(buf, 0, sizeof(buf));
            hdr.magic = GCL_WDDM_ESC_MAGIC;
            hdr.opcode = GCL_WDDM_ESC_QUERY_INFO;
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
                memcpy(&info, buf + sizeof(hdr), sizeof(info));
                if (hdr.magic == GCL_WDDM_ESC_MAGIC &&
                    hdr.status == 0u &&
                    info.magic == GCL_WDDM_ESC_MAGIC &&
                    info.vendor_id != 0u && info.vendor_id != 0xFFFFu &&
                    info.device_id != 0u && info.device_id != 0xFFFFu)
                {
                    gcl_nvapi_dev *d = &g_devs[found];
                    char raw_name[NVAPI_SHORT_STRING_MAX];
                    uint32_t bus = 0u, slot = 0u;
                    GCL_WDDM_ESC_PCI_IDENTITY_REP pci;
                    int has_pci = wddm_query_pci_identity(pEscape, hAdapter, &pci);

                    memset(d, 0, sizeof(*d));
                    wddm_fill_gpu_profile(info.device_id, raw_name, sizeof(raw_name),
                                          &d->cc_major, &d->cc_minor, &d->sm_count);
                    gcl_nvapi_format_short_string((uint8_t *)d->name, (const uint8_t *)raw_name, strlen(raw_name));

                    d->domain = has_pci ? pci.pci_domain : 0u;
                    if (wddm_query_adapter_pci_addr(pQuery, hAdapter, &bus, &slot)) {
                        d->bus = bus;
                        d->slot = slot;
                    } else if (has_pci) {
                        d->bus = pci.pci_bus;
                        d->slot = pci.pci_dev;
                    } else {
                        d->bus = found + 1u;
                        d->slot = 0u;
                    }
                    d->pci_dev_id = ((uint32_t)info.device_id << 16) | (uint32_t)info.vendor_id;
                    if (has_pci && pci.subsys_id != 0u) {
                        d->pci_subsys_id = pci.subsys_id;
                    } else {
                        d->pci_subsys_id = ((uint32_t)info.device_id << 16) | (uint32_t)info.vendor_id;
                    }
                    d->boot0 = (has_pci && pci.boot0 != 0u) ? pci.boot0 : info.boot0;
                    d->pci_rev_id = (d->boot0 != 0u) ? (d->boot0 & 0xFFu) : 0xA1u;
                    d->luid = (info.luid != 0ULL)
                        ? info.luid
                        : ((has_pci && pci.adapter_luid != 0ULL) ? pci.adapter_luid : luid_to_u64(list[i].AdapterLuid));
                    d->total_mem_bytes = (info.vram_bytes > 0ULL)
                        ? info.vram_bytes
                        : ((has_pci && pci.vram_bytes > 0ULL)
                            ? pci.vram_bytes
                            : (8ULL * 1024ULL * 1024ULL * 1024ULL));
                    d->free_mem_bytes = (d->total_mem_bytes * 9ULL) / 10ULL;
                    d->temp_c = 42;
                    d->gpu_util = 0u;
                    d->mem_util = 0u;
                    d->is_virtual = 1;
                    found++;
                }
            }
        }
        if (pClose && hAdapter != 0u) {
            GCL_D3DKMT_CLOSEADAPTER ca;
            ca.hAdapter = hAdapter;
            (void)pClose(&ca);
        }
    }

    if (heap_alloc && list) HeapFree(GetProcessHeap(), 0, list);
    FreeLibrary(gdi32);
    if (found > 0u) {
        g_dev_count = found;
    }
    return found;
}

static void populate_virtual_fallback(void) {
    gcl_nvapi_dev *d = &g_devs[0];
    memset(d, 0, sizeof(*d));
    const char *vname = "NVIDIA GeForce RTX 3080 (GCL6 Virtual)";
    gcl_nvapi_format_short_string((uint8_t *)d->name, (const uint8_t *)vname, strlen(vname));
    d->domain = 0;
    d->bus = 1;
    d->slot = 0;
    d->pci_dev_id = 0x220610DEU;
    d->pci_subsys_id = 0x146710DEU;
    d->pci_rev_id = 0xA1U;
    d->cc_major = 8;
    d->cc_minor = 6;
    d->sm_count = 68;
    d->total_mem_bytes = 10ULL * 1024ULL * 1024ULL * 1024ULL;
    d->free_mem_bytes = 9ULL * 1024ULL * 1024ULL * 1024ULL;
    d->temp_c = 42;
    d->gpu_util = 5;
    d->mem_util = 10;
    d->is_virtual = 1;
    g_dev_count = 1;
}

static BOOL CALLBACK probe_devices_once(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    (void)once; (void)param; (void)ctx;
    load_nvcuda_sibling();
    int cnt = 0;
    if (f_cuInit && f_cuDeviceGetCount && f_cuInit(0) == 0 && f_cuDeviceGetCount(&cnt) == 0 && cnt > 0) {
        if (cnt > GCL_NVAPI_MAX_DEVS) cnt = GCL_NVAPI_MAX_DEVS;
        for (int i = 0; i < cnt; i++) {
            gcl_nvapi_dev *d = &g_devs[i];
            memset(d, 0, sizeof(*d));
            char raw_name[128] = {0};
            if (f_cuDeviceGetName && f_cuDeviceGetName(raw_name, sizeof(raw_name), i) == 0 && raw_name[0]) {
                gcl_nvapi_format_short_string((uint8_t *)d->name, (const uint8_t *)raw_name, strlen(raw_name));
            } else {
                const char *def = "NVIDIA GCL6 GPU";
                gcl_nvapi_format_short_string((uint8_t *)d->name, (const uint8_t *)def, strlen(def));
            }
            char bdf[64] = {0};
            if (f_cuDeviceGetPCIBusId && f_cuDeviceGetPCIBusId(bdf, sizeof(bdf), i) == 0) {
                gcl_nvapi_parse_pci_bus_id((const uint8_t *)bdf, strlen(bdf), &d->domain, &d->bus, &d->slot);
            } else {
                d->bus = (uint32_t)(i + 1);
            }
            size_t tot = 0;
            if (f_cuDeviceTotalMem && f_cuDeviceTotalMem(&tot, i) == 0 && tot > 0) {
                d->total_mem_bytes = (uint64_t)tot;
                d->free_mem_bytes = (uint64_t)tot;
            } else {
                d->total_mem_bytes = 8ULL * 1024ULL * 1024ULL * 1024ULL;
                d->free_mem_bytes = d->total_mem_bytes;
            }
            int sm = 0, maj = 0, min = 0;
            if (f_cuDeviceGetAttribute) {
                if (f_cuDeviceGetAttribute(&sm, 16, i) == 0 && sm > 0) d->sm_count = (uint32_t)sm;
                if (f_cuDeviceGetAttribute(&maj, 75, i) == 0 && maj > 0) d->cc_major = (uint32_t)maj;
                if (f_cuDeviceGetAttribute(&min, 76, i) == 0 && min >= 0) d->cc_minor = (uint32_t)min;
            }
            if (d->cc_major == 0) { d->cc_major = 8; d->cc_minor = 6; }
            if (d->sm_count == 0) { d->sm_count = 68; }

            uint32_t pid = 0, sub = 0;
            if (f_gclQueryPciIds && f_gclQueryPciIds(i, &pid, &sub) == 0 && pid != 0) {
                d->pci_dev_id = pid;
                d->pci_subsys_id = sub;
            } else {
                d->pci_dev_id = 0x220610DEU;
                d->pci_subsys_id = 0x10DEU;
            }
            d->pci_rev_id = 0xA1U;
            d->temp_c = 40;
            d->gpu_util = 0;
            d->mem_util = 0;
            d->is_virtual = 0;
        }
        g_dev_count = (uint32_t)cnt;
        sync_wddm_luids_for_discovered_devs();
    } else if (probe_wddm_gcl6_adapters() == 0u) {
        populate_virtual_fallback();
    }
    return TRUE;
}

static void ensure_probed(void) {
    InitOnceExecuteOnce(&g_probe_once, probe_devices_once, NULL, NULL);
}

static void query_live_memory(uint32_t idx, uint64_t *out_total, uint64_t *out_free) {
    gcl_nvapi_dev *d = &g_devs[idx];
    *out_total = d->total_mem_bytes;
    *out_free = d->free_mem_bytes;
    if (!d->is_virtual && f_cuPrimaryRetain && f_cuPrimaryRelease && f_cuCtxSetCurrent && f_cuCtxGetCurrent && f_cuMemGetInfo) {
        void *prev = NULL;
        void *pctx = NULL;
        f_cuCtxGetCurrent(&prev);
        if (f_cuPrimaryRetain(&pctx, (int)idx) == 0 && pctx) {
            if (f_cuCtxSetCurrent(pctx) == 0) {
                size_t free_b = 0, tot_b = 0;
                if (f_cuMemGetInfo(&free_b, &tot_b) == 0 && tot_b > 0) {
                    *out_total = (uint64_t)tot_b;
                    *out_free = (uint64_t)free_b;
                }
                f_cuCtxSetCurrent(prev);
            }
            f_cuPrimaryRelease((int)idx);
        }
    }
}

static void query_live_telemetry(uint32_t idx, int32_t *out_temp, uint32_t *out_gpu, uint32_t *out_mem) {
    gcl_nvapi_dev *d = &g_devs[idx];
    *out_temp = d->temp_c;
    *out_gpu = d->gpu_util;
    *out_mem = d->mem_util;
    if (!d->is_virtual && f_gclQueryTelemetry) {
        uint64_t t[6] = {0};
        if (f_gclQueryTelemetry((int)idx, t) == 0) {
            uint32_t tc = (uint32_t)(t[0] & 0xFFFFU);
            if (tc > 0U && tc < 150U) *out_temp = (int32_t)tc;
            *out_gpu = (uint32_t)(t[2] & 0xFFFFFFFFU);
            *out_mem = (uint32_t)(t[2] >> 32);
        }
    }
}

/* ==================== NVAPI Endpoints (order matches NvApiEndpoint 0..20) ==================== */

static NvAPI_Status __cdecl nvapi_Initialize(void) {
    ensure_probed();
    InterlockedIncrement(&g_init_refs);
    return NVAPI_OK;
}

static NvAPI_Status __cdecl nvapi_Unload(void) {
    LONG v = InterlockedDecrement(&g_init_refs);
    if (v < 0) InterlockedExchange(&g_init_refs, 0);
    return NVAPI_OK;
}

static NvAPI_Status __cdecl nvapi_GetErrorMessage(NvAPI_Status nr, NvAPI_ShortString szDesc) {
    return gcl_nvapi_error_message(nr, (uint8_t *)szDesc);
}

static NvAPI_Status __cdecl nvapi_GetInterfaceVersionString(NvAPI_ShortString szDesc) {
    return gcl_nvapi_interface_version((uint8_t *)szDesc);
}

static NvAPI_Status __cdecl nvapi_SYS_GetDriverAndBranchVersion(NvU32 *pDriverVersion, NvAPI_ShortString szBuildBranchString) {
    return gcl_nvapi_driver_branch(pDriverVersion, (uint8_t *)szBuildBranchString);
}

static NvAPI_Status __cdecl nvapi_EnumPhysicalGPUs(NvPhysicalGpuHandle nvGPUHandle[NVAPI_MAX_PHYSICAL_GPUS], NvU32 *pGpuCount) {
    if (!nvGPUHandle || !pGpuCount) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    if (g_dev_count == 0) {
        *pGpuCount = 0;
        return NVAPI_NVIDIA_DEVICE_NOT_FOUND;
    }
    for (uint32_t i = 0; i < g_dev_count && i < NVAPI_MAX_PHYSICAL_GPUS; i++) {
        nvGPUHandle[i] = (NvPhysicalGpuHandle)gcl_nvapi_encode_phys_handle(i);
    }
    *pGpuCount = g_dev_count;
    return NVAPI_OK;
}

static NvAPI_Status __cdecl nvapi_EnumLogicalGPUs(NvLogicalGpuHandle nvGPUHandle[NVAPI_MAX_LOGICAL_GPUS], NvU32 *pGpuCount) {
    if (!nvGPUHandle || !pGpuCount) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    if (g_dev_count == 0) {
        *pGpuCount = 0;
        return NVAPI_NVIDIA_DEVICE_NOT_FOUND;
    }
    for (uint32_t i = 0; i < g_dev_count && i < NVAPI_MAX_LOGICAL_GPUS; i++) {
        nvGPUHandle[i] = (NvLogicalGpuHandle)gcl_nvapi_encode_logic_handle(i);
    }
    *pGpuCount = g_dev_count;
    return NVAPI_OK;
}

static NvAPI_Status __cdecl nvapi_GPU_GetFullName(NvPhysicalGpuHandle hPhysicalGpu, NvAPI_ShortString szName) {
    if (!szName) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_phys_handle((size_t)hPhysicalGpu, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    return gcl_nvapi_format_short_string((uint8_t *)szName, (const uint8_t *)g_devs[idx].name, strlen(g_devs[idx].name));
}

static NvAPI_Status __cdecl nvapi_GPU_GetPCIIdentifiers(
    NvPhysicalGpuHandle hPhysicalGpu,
    NvU32 *pDeviceId,
    NvU32 *pSubSystemId,
    NvU32 *pRevisionId,
    NvU32 *pExtDeviceId)
{
    if (!pDeviceId || !pSubSystemId || !pRevisionId || !pExtDeviceId) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_phys_handle((size_t)hPhysicalGpu, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    return gcl_nvapi_pack_pci_ids(
        g_devs[idx].pci_dev_id,
        g_devs[idx].pci_subsys_id,
        g_devs[idx].pci_rev_id,
        pDeviceId, pSubSystemId, pRevisionId, pExtDeviceId);
}

static NvAPI_Status __cdecl nvapi_GPU_GetBusId(NvPhysicalGpuHandle hPhysicalGpu, NvU32 *pBusId) {
    if (!pBusId) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_phys_handle((size_t)hPhysicalGpu, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    *pBusId = g_devs[idx].bus;
    return NVAPI_OK;
}

static NvAPI_Status __cdecl nvapi_GPU_GetBusSlotId(NvPhysicalGpuHandle hPhysicalGpu, NvU32 *pBusSlotId) {
    if (!pBusSlotId) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_phys_handle((size_t)hPhysicalGpu, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    *pBusSlotId = g_devs[idx].slot;
    return NVAPI_OK;
}

static NvAPI_Status __cdecl nvapi_GPU_GetMemoryInfo(NvPhysicalGpuHandle hPhysicalGpu, void *pMemoryInfo) {
    if (!pMemoryInfo) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_phys_handle((size_t)hPhysicalGpu, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    uint64_t total_b = 0, free_b = 0;
    query_live_memory(idx, &total_b, &free_b);
    return gcl_nvapi_fill_memory_info((uint8_t *)pMemoryInfo, total_b, free_b);
}

static NvAPI_Status __cdecl nvapi_GPU_GetMemoryInfoEx(NvPhysicalGpuHandle hPhysicalGpu, void *pMemoryInfo) {
    if (!pMemoryInfo) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_phys_handle((size_t)hPhysicalGpu, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    uint64_t total_b = 0, free_b = 0;
    query_live_memory(idx, &total_b, &free_b);
    return gcl_nvapi_fill_memory_info_ex((uint8_t *)pMemoryInfo, total_b, free_b);
}

static NvAPI_Status __cdecl nvapi_GPU_GetGpuCoreCount(NvPhysicalGpuHandle hPhysicalGpu, NvU32 *pCount) {
    if (!pCount) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_phys_handle((size_t)hPhysicalGpu, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    *pCount = gcl_nvapi_compute_core_count(g_devs[idx].cc_major, g_devs[idx].cc_minor, g_devs[idx].sm_count);
    return NVAPI_OK;
}

static NvAPI_Status __cdecl nvapi_EnumNvidiaDisplayHandle(NvU32 thisEnum, NvDisplayHandle *pNvDispHandle) {
    if (!pNvDispHandle) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    if (thisEnum >= g_dev_count) return NVAPI_END_ENUMERATION;
    *pNvDispHandle = (NvDisplayHandle)gcl_nvapi_encode_disp_handle(thisEnum);
    return NVAPI_OK;
}

static NvAPI_Status __cdecl nvapi_GetPhysicalGPUsFromDisplay(
    NvDisplayHandle hNvDisp,
    NvPhysicalGpuHandle nvGPUHandle[NVAPI_MAX_PHYSICAL_GPUS],
    NvU32 *pGpuCount)
{
    if (!nvGPUHandle || !pGpuCount) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_disp_handle((size_t)hNvDisp, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    nvGPUHandle[0] = (NvPhysicalGpuHandle)gcl_nvapi_encode_phys_handle(idx);
    *pGpuCount = 1;
    return NVAPI_OK;
}

static NvAPI_Status __cdecl nvapi_GPU_GetThermalSettings(
    NvPhysicalGpuHandle hPhysicalGpu,
    NvU32 sensorIndex,
    void *pThermalSettings)
{
    if (!pThermalSettings) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_phys_handle((size_t)hPhysicalGpu, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    int32_t temp_c = 40;
    uint32_t gu = 0, mu = 0;
    query_live_telemetry(idx, &temp_c, &gu, &mu);
    return gcl_nvapi_fill_thermal_settings((uint8_t *)pThermalSettings, sensorIndex, temp_c);
}

static NvAPI_Status __cdecl nvapi_GPU_GetDynamicPstatesInfoEx(
    NvPhysicalGpuHandle hPhysicalGpu,
    void *pDynamicPstatesInfoEx)
{
    if (!pDynamicPstatesInfoEx) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_phys_handle((size_t)hPhysicalGpu, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    int32_t temp_c = 40;
    uint32_t gu = 0, mu = 0;
    query_live_telemetry(idx, &temp_c, &gu, &mu);
    return gcl_nvapi_fill_dynamic_pstates((uint8_t *)pDynamicPstatesInfoEx, gu, mu, 0, 0);
}

static NvAPI_Status __cdecl nvapi_GPU_GetVbiosVersionString(
    NvPhysicalGpuHandle hPhysicalGpu,
    NvAPI_ShortString szBiosRevision)
{
    if (!szBiosRevision) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_phys_handle((size_t)hPhysicalGpu, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    return gcl_nvapi_default_vbios(g_devs[idx].cc_major, g_devs[idx].cc_minor, (uint8_t *)szBiosRevision);
}

static NvAPI_Status __cdecl nvapi_GPU_GetPhysicalFrameBufferSize(
    NvPhysicalGpuHandle hPhysicalGpu,
    NvU32 *pSize)
{
    if (!pSize) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_phys_handle((size_t)hPhysicalGpu, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    uint64_t total_b = 0, free_b = 0;
    query_live_memory(idx, &total_b, &free_b);
    *pSize = gcl_nvapi_bytes_to_kb_u32(total_b);
    return NVAPI_OK;
}

static NvAPI_Status __cdecl nvapi_GPU_GetVirtualFrameBufferSize(
    NvPhysicalGpuHandle hPhysicalGpu,
    NvU32 *pSize)
{
    if (!pSize) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_phys_handle((size_t)hPhysicalGpu, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    uint64_t total_b = 0, free_b = 0;
    query_live_memory(idx, &total_b, &free_b);
    *pSize = gcl_nvapi_bytes_to_kb_u32(total_b);
    return NVAPI_OK;
}

static NvAPI_Status __cdecl nvapi_GPU_GetAdapterIdFromPhysicalGpu(
    NvPhysicalGpuHandle hGpu,
    void *pOSAdapterId)
{
    if (!pOSAdapterId) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_phys_handle((size_t)hGpu, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    LUID luid;
    luid.LowPart = (DWORD)(g_devs[idx].luid & 0xFFFFFFFFULL);
    luid.HighPart = (LONG)((g_devs[idx].luid >> 32) & 0xFFFFFFFFULL);
    memcpy(pOSAdapterId, &luid, sizeof(luid));
    return NVAPI_OK;
}

static NvAPI_Status __cdecl nvapi_GPU_GetBusType(
    NvPhysicalGpuHandle hPhysicalGpu,
    NvU32 *pBusType)
{
    if (!pBusType) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_phys_handle((size_t)hPhysicalGpu, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    *pBusType = NV_GPU_BUS_TYPE_PCI_EXPRESS;
    return NVAPI_OK;
}

static NvAPI_Status __cdecl nvapi_GPU_GetGPUType(
    NvPhysicalGpuHandle hPhysicalGpu,
    NvU32 *pGpuType)
{
    if (!pGpuType) return NVAPI_INVALID_ARGUMENT;
    ensure_probed();
    uint32_t idx = 0;
    if (gcl_nvapi_decode_phys_handle((size_t)hPhysicalGpu, g_dev_count, &idx) != NVAPI_OK) {
        return NVAPI_INVALID_HANDLE;
    }
    *pGpuType = NV_GPU_TYPE_DISCRETE;
    return NVAPI_OK;
}

static const void *const g_dispatch_table[24] = {
    (const void *)&nvapi_Initialize,
    (const void *)&nvapi_Unload,
    (const void *)&nvapi_GetErrorMessage,
    (const void *)&nvapi_GetInterfaceVersionString,
    (const void *)&nvapi_SYS_GetDriverAndBranchVersion,
    (const void *)&nvapi_EnumPhysicalGPUs,
    (const void *)&nvapi_EnumLogicalGPUs,
    (const void *)&nvapi_GPU_GetFullName,
    (const void *)&nvapi_GPU_GetPCIIdentifiers,
    (const void *)&nvapi_GPU_GetBusId,
    (const void *)&nvapi_GPU_GetBusSlotId,
    (const void *)&nvapi_GPU_GetMemoryInfo,
    (const void *)&nvapi_GPU_GetMemoryInfoEx,
    (const void *)&nvapi_GPU_GetGpuCoreCount,
    (const void *)&nvapi_EnumNvidiaDisplayHandle,
    (const void *)&nvapi_GetPhysicalGPUsFromDisplay,
    (const void *)&nvapi_GPU_GetThermalSettings,
    (const void *)&nvapi_GPU_GetDynamicPstatesInfoEx,
    (const void *)&nvapi_GPU_GetVbiosVersionString,
    (const void *)&nvapi_GPU_GetPhysicalFrameBufferSize,
    (const void *)&nvapi_GPU_GetVirtualFrameBufferSize,
    (const void *)&nvapi_GPU_GetAdapterIdFromPhysicalGpu,
    (const void *)&nvapi_GPU_GetBusType,
    (const void *)&nvapi_GPU_GetGPUType,
};

__declspec(dllexport) void * __cdecl nvapi_QueryInterface(unsigned int id) {
    return (void *)gcl_nvapi_dispatch(id, g_dispatch_table, sizeof(g_dispatch_table) / sizeof(g_dispatch_table[0]));
}

BOOL WINAPI DllMain(HINSTANCE hinstDLL, DWORD fdwReason, LPVOID lpvReserved) {
    (void)hinstDLL; (void)fdwReason; (void)lpvReserved;
    return TRUE;
}
