#include <windows.h>
#include <setupapi.h>
#include <cfgmgr32.h>
#pragma comment(lib, "setupapi.lib")
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>
#include "gcl_wddm_transport.h"

#define NVML_SUCCESS 0
#define NVML_ERROR_UNINITIALIZED 1
#define NVML_ERROR_INVALID_ARGUMENT 2
#define NVML_ERROR_NOT_SUPPORTED 3
#define NVML_ERROR_NOT_FOUND 6
#define GCL_CUDA_DRIVER_VERSION 13050
#define GCL_NVML_DRIVER_VERSION "621.47"

typedef int nvmlReturn_t;
typedef void *nvmlDevice_t;

typedef struct {
    unsigned long long total;
    unsigned long long free;
    unsigned long long used;
} nvmlMemory_t;

typedef struct {
    unsigned int version;
    unsigned long long total;
    unsigned long long reserved;
    unsigned long long free;
    unsigned long long used;
} nvmlMemory_v2_t;

typedef struct {
    char busIdLegacy[16];
    unsigned int domain;
    unsigned int bus;
    unsigned int device;
    unsigned int pciDeviceId;
    unsigned int pciSubSystemId;
    char busId[32];
} nvmlPciInfo_t;

typedef struct { unsigned int gpu; unsigned int memory; } nvmlUtilization_t;

typedef int (*pfn_cuInit)(unsigned int);
typedef int (*pfn_cuDeviceGetCount)(int *);
typedef int (*pfn_cuDeviceGetName)(char *, int, int);
typedef int (*pfn_cuDeviceGetPCIBusId)(char *, int, int);
typedef int (*pfn_cuDeviceTotalMem_v2)(size_t *, int);
typedef int (*pfn_cuMemGetInfo_v2)(size_t *, size_t *);
typedef int (*pfn_cuDeviceGetUuid)(uint8_t *, int);
typedef int (*pfn_cuDeviceGetAttribute)(int *, int, int);
typedef int (*pfn_cuDevicePrimaryCtxRetain)(void **, int);
typedef int (*pfn_cuCtxSetCurrent)(void *);
typedef int (*pfn_cuCtxGetCurrent)(void **);
typedef int (*pfn_gclQueryTelemetry)(int, uint64_t[6]);
typedef int (*pfn_gclQueryPciIds)(int, uint32_t *, uint32_t *);
typedef int (*pfn_gclRmControl)(int, uint32_t, void *, uint32_t, uint32_t *);

static int g_inited = 0;
static pfn_cuInit f_init;
static pfn_cuDeviceGetCount f_cnt;
static pfn_cuDeviceGetName f_name;
static pfn_cuDeviceGetPCIBusId f_pci;
static pfn_cuDeviceTotalMem_v2 f_tot;
static pfn_cuMemGetInfo_v2 f_info;
static pfn_cuDeviceGetUuid f_uuid;
static pfn_cuDeviceGetAttribute f_attr;
static pfn_cuDevicePrimaryCtxRetain f_retain;
static int (*f_release)(int);
static int (*f_peer)(int *,int,int);
static pfn_cuCtxSetCurrent f_setctx;
static pfn_cuCtxGetCurrent f_getctx;
static pfn_gclQueryTelemetry f_telem;
static pfn_gclQueryPciIds f_pciids;
static pfn_gclRmControl f_rmctrl;
static int (*f_pcielink)(int, uint32_t *, uint32_t *);
static void ensure_cu_loaded(void);

/* WDDM fallback state when \\.\GclKmdf / nvcuda.dll has 0 devices or lacks a WDDM query */
static GCL_WDDM_ADAPTER_DESC g_wddm_devs[16];
static int g_wddm_ndevs = 0;
static int g_wddm_probed = 0;

static int ensure_wddm_fallback(void) {
    if (!g_wddm_probed) {
        g_wddm_probed = 1;
        g_wddm_ndevs = gcl_wddm_transport_enum(g_wddm_devs, 16);
        for (int i = 0; i < g_wddm_ndevs; i++) {
            gcl_wddm_transport_close(g_wddm_devs[i].hAdapter);
            g_wddm_devs[i].hAdapter = 0u;
        }
    }
    return g_wddm_ndevs;
}

static void wddm_format_gpu_name(uint16_t device_id, char *out, unsigned int len) {
    const char *nm = NULL;
    switch (device_id) {
    case 0x2204U: nm = "NVIDIA GeForce RTX 3090"; break;
    case 0x2203U: nm = "NVIDIA GeForce RTX 3090 Ti"; break;
    case 0x2206U:
    case 0x2216U: nm = "NVIDIA GeForce RTX 3080"; break;
    case 0x2208U: nm = "NVIDIA GeForce RTX 3080 Ti"; break;
    case 0x2484U: nm = "NVIDIA GeForce RTX 3070"; break;
    case 0x2684U: nm = "NVIDIA GeForce RTX 4090"; break;
    case 0x2704U: nm = "NVIDIA GeForce RTX 4080"; break;
    case 0x2B85U: nm = "NVIDIA GeForce RTX 5090"; break;
    default: break;
    }
    if (nm) {
        snprintf(out, (size_t)len, "%s", nm);
    } else {
        snprintf(out, (size_t)len, "NVIDIA GPU (0x%04X)", (unsigned)device_id);
    }
}

/* Universal per-device GSP-RM capabilities (dynamically discovered in Rust, zero GPU hardcodes). */
#define GCL_NVML_MAX_DEVS 16
#define RM_CMD_THERM_CH_INFO    0x2080853aU
#define RM_CMD_THERM_CH_STATUS  0x2080853bU
#define RM_SZ_FAN_CTRL          912U

typedef struct {
    int has_therm;
    uint32_t therm_mask;
    uint8_t therm_core_ch;
    uint8_t therm_mem_ch;
    int has_fan;
    uint32_t fan_mask;
    uint32_t num_fans;
    int has_pwr_mon;
    uint32_t pwr_mon_mask;
    int has_pwr_pol;
    uint8_t pwr_pol_idx;
    uint32_t pwr_min_mw;
    uint32_t pwr_def_mw;
    uint32_t pwr_max_mw;
    int has_clk_dom;
    uint32_t clk_prog_mask;
    int32_t gpc_idx;
    int32_t mem_idx;
    int32_t gpc_min_khz;
    int32_t gpc_max_khz;
    int32_t mem_min_khz;
    int32_t mem_max_khz;
    int has_volt;
    uint32_t volt_mask;
    uint8_t volt_rail_idx;
} gcl_nvml_probed_caps;

typedef struct {
    int probed;
    gcl_nvml_probed_caps p;
    int has_fan_saved;
    uint8_t fan_saved_ctrl[RM_SZ_FAN_CTRL];
    uint32_t gpc_lock_min;
    uint32_t gpc_lock_max;
    uint32_t mem_lock_min;
    uint32_t mem_lock_max;
} gcl_nvml_caps;

static gcl_nvml_caps g_caps[GCL_NVML_MAX_DEVS];
static CRITICAL_SECTION g_rm_cs;
static INIT_ONCE g_rm_cs_once = INIT_ONCE_STATIC_INIT;
static uint8_t g_rm_buf[90112];
static int nvml_log_on(void);

/* Rust-first implementation linked from win/gcl_nvml_rs (gcl_nvml_rs.lib) */
typedef int (*gcl_rs_rm_fn)(int, uint32_t, uint8_t *, uint32_t, uint32_t *);
typedef void (*gcl_rs_retain_fn)(int);
typedef int (*gcl_rs_fan_fn)(int, uint32_t, int, uint32_t);
typedef int (*gcl_rs_get_off_fn)(int, int32_t *);
typedef int (*gcl_rs_set_off_fn)(int, int32_t);
typedef int (*gcl_rs_set_lock_fn)(int, uint32_t, uint32_t);
extern int gcl_nvml_rs_set_gpu_locked_clocks(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t min_mhz, uint32_t max_mhz);
extern int gcl_nvml_rs_set_mem_locked_clocks(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t min_mhz, uint32_t max_mhz);
extern int gcl_nvml_rs_set_voltage_cap_uv(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t volt_uv);
extern int gcl_nvml_rs_get_core_voltage_mv(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t volt_mask, uint8_t rail_idx, uint32_t *out_mv);
extern int gcl_nvml_rs_get_pstate(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t *out_pstate);
extern int gcl_nvml_rs_get_temp_threshold(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t thr_type, uint32_t *out_c);
extern int gcl_nvml_rs_get_fan_rpm(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t fan_mask, uint32_t fan_idx, uint32_t *out_rpm);
extern int gcl_nvml_rs_get_fan_policy(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t fan_mask, uint32_t fan_idx, uint32_t *out_policy);
extern int gcl_nvml_rs_rigel_fan_slot8(int dev, uint32_t num_fans, uint64_t min_pct, uint64_t max_pct, uint64_t mode, gcl_rs_fan_fn set_fan);
extern int gcl_nvml_rs_rigel_rm_slot32(int dev, gcl_rs_rm_fn rm, uint8_t *scratch, uint32_t cap, uint32_t rm_cmd, uint8_t *user_buf, uint32_t user_sz, uint32_t cached_therm_mask);
extern int gcl_nvml_rs_rigel_clk_public_domain_info(uint8_t *entries, size_t entries_bytes, uint32_t count);
extern int gcl_nvml_rs_rigel_fan_slot9(int dev, uint32_t num_fans, gcl_rs_fan_fn set_fan);
extern int gcl_nvml_rs_rigel_clk_offset_get(int dev, uint8_t *clocks_buf, size_t clocks_len, gcl_rs_get_off_fn get_gpc, gcl_rs_get_off_fn get_mem);
extern int gcl_nvml_rs_rigel_clk_offset_set(int dev, const uint8_t *clocks_buf, size_t clocks_len, gcl_rs_set_off_fn set_gpc, gcl_rs_set_off_fn set_mem);
extern int gcl_nvml_rs_rigel_locked_clocks_get(uint8_t *entries, size_t entries_len, uint32_t count, uint32_t gpc_min, uint32_t gpc_max, uint32_t mem_min, uint32_t mem_max);
extern int gcl_nvml_rs_rigel_locked_clocks_set(int dev, const uint8_t *entries, size_t entries_len, uint32_t count, gcl_rs_set_lock_fn set_gpc, gcl_rs_set_lock_fn set_mem);
extern int gcl_nvml_rs_parse_bdf_tail(const uint8_t *s, size_t len, uint32_t *out_dom, uint32_t *out_bus, uint32_t *out_dev, uint32_t *out_fn);
extern int gcl_nvml_rs_format_uuid(const uint8_t *raw16, uint8_t *out_buf, size_t out_len);
extern int gcl_nvml_rs_uuid_eq_ci(const uint8_t *a, size_t a_max, const uint8_t *b, size_t b_max);
extern int gcl_nvml_rs_format_pci_bus_ids(uint32_t dom, uint32_t bus, uint32_t dev, uint32_t func, uint8_t *out_legacy, size_t legacy_cap, uint8_t *out_v3, size_t v3_cap);
extern uint32_t gcl_nvml_rs_parse_pci_instance_subsys(const wchar_t *wide_id, size_t max_wchars, uint32_t expected_did);
extern const char *gcl_nvml_rs_error_string(int code);
extern uint64_t gcl_nvml_rs_current_throttle_reasons(void);
extern uint64_t gcl_nvml_rs_supported_throttle_reasons(void);
extern int gcl_nvml_rs_topology_common_ancestor(int dev1, int dev2, int *out_path);
extern int gcl_nvml_rs_p2p_status(int p2p_index, int can_access, int *out_status);
extern int gcl_nvml_rs_format_driver_version(const uint8_t *override_cstr, size_t override_max, uint8_t *out_buf, size_t out_len);
extern int gcl_nvml_rs_validate_mem_v2_version(uint32_t version, size_t struct_size);
extern int gcl_nvml_rs_parse_pcie_sysfs(const uint8_t *line, size_t len, int is_speed, uint32_t *out_val);
extern int gcl_nvml_rs_probe_caps(int dev, gcl_rs_rm_fn rm, gcl_rs_retain_fn retain_ctx, uint8_t *buf, uint32_t cap, gcl_nvml_probed_caps *out_caps);
extern int gcl_nvml_rs_get_therm_temp(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t therm_mask, uint8_t ch, uint32_t *out_c);
extern int gcl_nvml_rs_get_power_usage(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t pwr_mon_mask, uint32_t *out_mw);
extern int gcl_nvml_rs_get_power_limit(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint8_t pwr_pol_idx, uint32_t *out_mw);
extern int gcl_nvml_rs_set_power_limit(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint8_t pwr_pol_idx, uint32_t min_mw, uint32_t max_mw, uint32_t limit_mw);
extern int gcl_nvml_rs_get_utilization(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t *out_gpu, uint32_t *out_mem);
extern int gcl_nvml_rs_get_clock_info(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, int clk_type, uint32_t *out_mhz);
extern int gcl_nvml_rs_get_fan_speed_pct(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t fan_mask, uint32_t num_fans, uint32_t fan, uint32_t *out_pct);
extern int gcl_nvml_rs_apply_fan_ctrl(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t fan_mask, uint32_t num_fans, uint32_t fan, int set_manual, int set_speed, uint32_t speed_pct, int *has_saved, uint8_t *saved_ctrl, uint32_t saved_cap);
extern int gcl_nvml_rs_get_vf_offset_mhz(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, int32_t dom_idx, uint32_t prog_mask, int32_t khz_per_mhz, int32_t *out_mhz);
extern int gcl_nvml_rs_set_vf_offset_mhz(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, int32_t dom_idx, uint32_t prog_mask, int32_t min_khz, int32_t max_khz, int32_t khz_per_mhz, int32_t offset_mhz);
extern int gcl_nvml_rs_get_clock_offsets(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, const gcl_nvml_probed_caps *caps, void *info);
extern int gcl_nvml_rs_get_field_values(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, const gcl_nvml_probed_caps *caps, void *values, int count);

static int rs_rm_cb(int dev, uint32_t cmd, uint8_t *buf, uint32_t len, uint32_t *out_nv) {
    if (!f_rmctrl) return -1;
    int rc = f_rmctrl(dev, cmd, buf, len, out_nv);
    if ((rc != 0 || (out_nv && *out_nv != 0U)) && nvml_log_on()) {
        fprintf(stderr, "[nvml] rs_rm_cb FAIL dev=%d cmd=0x%08x len=%u rc=%d nv=0x%08x\n",
                dev, cmd, len, rc, out_nv ? *out_nv : 0xFFFFFFFFU);
        fflush(stderr);
    }
    return rc;
}

static void rs_retain_cb(int dev) {
    if (f_retain) {
        void *ctx = NULL;
        f_retain(&ctx, dev);
    }
}

static BOOL CALLBACK init_rm_cs(PINIT_ONCE o, PVOID p, PVOID *c) {
    (void)o; (void)p; (void)c;
    InitializeCriticalSection(&g_rm_cs);
    return TRUE;
}
static inline uint32_t rm_rd32(const uint8_t *b, size_t off) {
    uint32_t v = 0; memcpy(&v, b + off, 4); return v;
}

static gcl_nvml_caps *nvml_get_caps(int idx) {
    if (idx < 0 || idx >= GCL_NVML_MAX_DEVS) return NULL;
    ensure_cu_loaded();
    if (!f_rmctrl) return NULL;
    InitOnceExecuteOnce(&g_rm_cs_once, init_rm_cs, NULL, NULL);
    gcl_nvml_caps *c = &g_caps[idx];
    if (c->probed) return c;
    EnterCriticalSection(&g_rm_cs);
    if (!c->probed) {
        if (gcl_nvml_rs_probe_caps(idx, rs_rm_cb, rs_retain_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), &c->p) == NVML_SUCCESS) {
            c->probed = 1;
        }
    }
    LeaveCriticalSection(&g_rm_cs);
    return c;
}

static int nvml_log_on(void) {
    static int v = -1;
    if (v < 0) v = getenv("GCL6_NVCUDA_LOG") ? 1 : 0;
    return v;
}

static INIT_ONCE cu_once = INIT_ONCE_STATIC_INIT;
static BOOL CALLBACK resolve_cuda(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    (void)once; (void)param; (void)ctx;
    /* Both the system CUDA DLL and GCL can be present in a mining process.
       Resolve the copy next to this NVML module, never by basename. */
    wchar_t file[32768];
    HMODULE self = NULL;
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                            GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            (LPCWSTR)&cu_once,&self)) return FALSE;
    DWORD len=GetModuleFileNameW(self,file,32768);
    if (!len || len>=32768) return FALSE;
    wchar_t *base=wcsrchr(file,L'\\');
    if (!base || wcscpy_s(base+1,32768-(base+1-file),L"nvcuda.dll")) return FALSE;
    HMODULE h=GetModuleHandleW(file);
    if (!h) h=LoadLibraryExW(file,NULL,LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!h || !GetProcAddress(h,"gclQueryPciIds")) return FALSE;
    f_init   = (pfn_cuInit)GetProcAddress(h, "cuInit");
    f_cnt    = (pfn_cuDeviceGetCount)GetProcAddress(h, "cuDeviceGetCount");
    f_name   = (pfn_cuDeviceGetName)GetProcAddress(h, "cuDeviceGetName");
    f_pci    = (pfn_cuDeviceGetPCIBusId)GetProcAddress(h, "cuDeviceGetPCIBusId");
    f_tot    = (pfn_cuDeviceTotalMem_v2)GetProcAddress(h, "cuDeviceTotalMem_v2");
    f_info   = (pfn_cuMemGetInfo_v2)GetProcAddress(h, "cuMemGetInfo_v2");
    f_uuid   = (pfn_cuDeviceGetUuid)GetProcAddress(h, "cuDeviceGetUuid");
    f_attr   = (pfn_cuDeviceGetAttribute)GetProcAddress(h, "cuDeviceGetAttribute");
    f_retain = (pfn_cuDevicePrimaryCtxRetain)GetProcAddress(h, "cuDevicePrimaryCtxRetain");
    f_setctx = (pfn_cuCtxSetCurrent)GetProcAddress(h, "cuCtxSetCurrent");
    f_getctx = (pfn_cuCtxGetCurrent)GetProcAddress(h, "cuCtxGetCurrent");
    f_telem  = (pfn_gclQueryTelemetry)GetProcAddress(h, "gclQueryTelemetry");
    f_pciids = (pfn_gclQueryPciIds)GetProcAddress(h, "gclQueryPciIds");
    f_rmctrl = (pfn_gclRmControl)GetProcAddress(h, "gclRmControl");
    f_pcielink = (int (*)(int, uint32_t *, uint32_t *))GetProcAddress(h, "gclQueryPcieLink");
    f_release = (int (*)(int))GetProcAddress(h, "cuDevicePrimaryCtxRelease_v2");
    if (!f_release) f_release = (int (*)(int))GetProcAddress(h, "cuDevicePrimaryCtxRelease");
    f_peer = (int (*)(int *,int,int))GetProcAddress(h, "cuDeviceCanAccessPeer");
    return f_init && f_cnt;
}
static void ensure_cu_loaded(void) {
    InitOnceExecuteOnce(&cu_once,resolve_cuda,NULL,NULL);
}

static nvmlReturn_t nvml_inv(const char *fn, unsigned long long a, unsigned long long b) {
    if (nvml_log_on()) {
        fprintf(stderr, "[nvml] INVALID_ARG in %s (a=0x%llx b=0x%llx)\n", fn, a, b);
        fflush(stderr);
    }
    return NVML_ERROR_INVALID_ARGUMENT;
}
#define RET_INV(a,b) return nvml_inv(__FUNCTION__, (unsigned long long)(uintptr_t)(a), (unsigned long long)(uintptr_t)(b))

static int dev_from_handle(nvmlDevice_t d) {
    uintptr_t v = (uintptr_t)d;
    return (v >= 1 && v <= 64) ? (int)(v - 1) : -1;
}

__declspec(dllexport) nvmlReturn_t nvmlInit_v2(void) {
    ensure_cu_loaded();
    if (f_init && f_init(0) == 0) {
        g_inited = 1;
        return NVML_SUCCESS;
    }
    if (ensure_wddm_fallback() > 0) {
        g_inited = 1;
        return NVML_SUCCESS;
    }
    return NVML_ERROR_UNINITIALIZED;
}
__declspec(dllexport) nvmlReturn_t nvmlInit(void) { return nvmlInit_v2(); }
__declspec(dllexport) nvmlReturn_t nvmlInitWithFlags(unsigned int flags) { (void)flags; return nvmlInit_v2(); }
__declspec(dllexport) nvmlReturn_t nvmlShutdown(void) { g_inited = 0; return NVML_SUCCESS; }

__declspec(dllexport) const char *nvmlErrorString(nvmlReturn_t r) {
    return gcl_nvml_rs_error_string(r);
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetCount_v2(unsigned int *count) {
    if (!count) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    int c = 0;
    if (f_cnt && f_cnt(&c) == 0 && c > 0) {
        *count = (unsigned int)c;
        return NVML_SUCCESS;
    }
    int nw = ensure_wddm_fallback();
    if (nw > 0) {
        *count = (unsigned int)nw;
        return NVML_SUCCESS;
    }
    if (f_cnt && f_cnt(&c) == 0 && c >= 0) {
        *count = (unsigned int)c;
        return NVML_SUCCESS;
    }
    return NVML_ERROR_UNINITIALIZED;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetCount(unsigned int *count) { return nvmlDeviceGetCount_v2(count); }

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetHandleByIndex_v2(unsigned int idx, nvmlDevice_t *dev) {
    if (!dev) RET_INV(idx, 0);
    unsigned int c = 0;
    nvmlReturn_t rc = nvmlDeviceGetCount_v2(&c);
    if (rc != NVML_SUCCESS) return rc;
    if (idx >= c) RET_INV(idx, c);
    *dev = (nvmlDevice_t)(uintptr_t)(idx + 1);
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetHandleByIndex(unsigned int idx, nvmlDevice_t *dev) {
    return nvmlDeviceGetHandleByIndex_v2(idx, dev);
}

static int parse_bdf_tail(const char *s, unsigned int *dom, unsigned int *bus, unsigned int *devfn_d, unsigned int *devfn_f) {
    if (!s) return -1;
    return gcl_nvml_rs_parse_bdf_tail((const uint8_t *)s, strlen(s), dom, bus, devfn_d, devfn_f);
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetHandleByPciBusId_v2(const char *pciBusId, nvmlDevice_t *dev) {
    if (!pciBusId || !dev) RET_INV(pciBusId, dev);
    if (nvml_log_on()) {
        fprintf(stderr, "[nvml] getHandleByPciBusId('%s')\n", pciBusId);
        fflush(stderr);
    }
    ensure_cu_loaded();
    unsigned int c = 0;
    nvmlReturn_t rc = nvmlDeviceGetCount_v2(&c);
    if (rc != NVML_SUCCESS) return rc;
    unsigned int td = 0, tb = 0, tv = 0, tf = 0;
    if (parse_bdf_tail(pciBusId, &td, &tb, &tv, &tf) != 0) {
        if (nvml_log_on()) { fprintf(stderr, "[nvml] parse_bdf_tail FAIL '%s'\n", pciBusId); fflush(stderr); }
        RET_INV(pciBusId, 0);
    }
    for (unsigned int i = 0; i < c; i++) {
        char buf[64] = {0};
        if (f_pci && f_pci(buf, sizeof(buf), (int)i) == 0) {
            unsigned int cd = 0, cb = 0, cv = 0, cf = 0;
            if (parse_bdf_tail(buf, &cd, &cb, &cv, &cf) == 0 && cd == td && cb == tb && cv == tv && cf == tf) {
                *dev = (nvmlDevice_t)(uintptr_t)(i + 1);
                return NVML_SUCCESS;
            }
        } else if ((int)i < ensure_wddm_fallback()) {
            const GCL_WDDM_ADAPTER_DESC *wd = &g_wddm_devs[i];
            if (wd->pci_domain == td && wd->pci_bus == tb && wd->pci_dev == tv && wd->pci_func == tf) {
                *dev = (nvmlDevice_t)(uintptr_t)(i + 1);
                return NVML_SUCCESS;
            }
        }
    }
    return NVML_ERROR_NOT_FOUND;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetHandleByPciBusId(const char *pciBusId, nvmlDevice_t *dev) {
    return nvmlDeviceGetHandleByPciBusId_v2(pciBusId, dev);
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetMemoryInfo(nvmlDevice_t dev, nvmlMemory_t *mem) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !mem) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    size_t fre = 0, tot = 0;
    void *prev = NULL, *target = NULL;
    if (f_info && f_getctx && f_retain && f_setctx && f_release &&
        f_getctx(&prev) == 0 && f_retain(&target, idx) == 0) {
        int changed = prev != target;
        int failed = !target || (changed && f_setctx(target));
        if (!failed) {
            failed = f_info(&fre, &tot);
            if (changed && f_setctx(prev)) failed = 1;
        }
        if (f_release(idx)) failed = 1;
        if (!failed && tot > 0 && fre <= tot) {
            mem->total = tot;
            mem->free = fre;
            mem->used = tot - fre;
            return NVML_SUCCESS;
        }
    }
    if (f_tot && f_tot(&tot, idx) == 0 && tot > 0) {
        mem->total = tot;
        mem->free = tot;
        mem->used = 0ULL;
        return NVML_SUCCESS;
    }
    if (idx < ensure_wddm_fallback() && g_wddm_devs[idx].vram_bytes > 0ULL) {
        mem->total = g_wddm_devs[idx].vram_bytes;
        mem->free = g_wddm_devs[idx].vram_bytes;
        mem->used = 0ULL;
        return NVML_SUCCESS;
    }
    return NVML_ERROR_UNINITIALIZED;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetMemoryInfo_v2(nvmlDevice_t dev, nvmlMemory_v2_t *mem) {
    if (!mem || !gcl_nvml_rs_validate_mem_v2_version(mem->version, sizeof(*mem))) return NVML_ERROR_INVALID_ARGUMENT;
    nvmlMemory_t m = {0};
    nvmlReturn_t r = nvmlDeviceGetMemoryInfo(dev, &m);
    if (r != NVML_SUCCESS) return r;
    mem->total = m.total;
    mem->reserved = 0ULL;
    mem->free = m.free;
    mem->used = m.used;
    return NVML_SUCCESS;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetComputeRunningProcesses_v2(nvmlDevice_t dev, unsigned int *cnt, void *infos) {
    (void)dev; (void)infos;
    if (!cnt) return NVML_ERROR_INVALID_ARGUMENT;
    *cnt = 0;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetComputeRunningProcesses_v3(nvmlDevice_t dev, unsigned int *cnt, void *infos) {
    return nvmlDeviceGetComputeRunningProcesses_v2(dev, cnt, infos);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetGraphicsRunningProcesses_v2(nvmlDevice_t dev, unsigned int *cnt, void *infos) {
    return nvmlDeviceGetComputeRunningProcesses_v2(dev, cnt, infos);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetGraphicsRunningProcesses_v3(nvmlDevice_t dev, unsigned int *cnt, void *infos) {
    return nvmlDeviceGetComputeRunningProcesses_v2(dev, cnt, infos);
}

__declspec(dllexport) nvmlReturn_t nvmlSystemGetProcessName(unsigned int pid, char *name, unsigned int len) {
    if (!name || !len) return NVML_ERROR_INVALID_ARGUMENT;
    name[0] = '\0';
    HANDLE hp = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, (DWORD)pid);
    if (!hp) return NVML_ERROR_NOT_FOUND;
    DWORD sz = (DWORD)len;
    BOOL ok = QueryFullProcessImageNameA(hp, 0, name, &sz);
    CloseHandle(hp);
    return ok ? NVML_SUCCESS : NVML_ERROR_NOT_FOUND;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetName(nvmlDevice_t dev, char *name, unsigned int len) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !name || !len) RET_INV(idx, len);
    ensure_cu_loaded();
    if (f_name && f_name(name, (int)len, idx) == 0) return NVML_SUCCESS;
    if (idx < ensure_wddm_fallback()) {
        wddm_format_gpu_name(g_wddm_devs[idx].device_id, name, len);
        return NVML_SUCCESS;
    }
    return NVML_ERROR_UNINITIALIZED;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetUUID(nvmlDevice_t dev, char *uuid, unsigned int len) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !uuid || len < 41) RET_INV(idx, len);
    ensure_cu_loaded();
    uint8_t u[16] = {0};
    if (f_uuid && f_uuid(u, idx) == 0) {
        return gcl_nvml_rs_format_uuid(u, (uint8_t *)uuid, (size_t)len);
    }
    if (idx < ensure_wddm_fallback()) {
        const GCL_WDDM_ADAPTER_DESC *wd = &g_wddm_devs[idx];
        uint32_t bdf = ((wd->pci_domain & 0xFFFFU) << 16) |
                       ((wd->pci_bus & 0xFFU) << 8) |
                       ((wd->pci_dev & 0x1FU) << 3) |
                       (wd->pci_func & 0x7U);
        memcpy(u, "GCL6WIN-", 8);
        u[14] = (uint8_t)(bdf >> 8);
        u[15] = (uint8_t)bdf;
        return gcl_nvml_rs_format_uuid(u, (uint8_t *)uuid, (size_t)len);
    }
    return f_uuid ? NVML_ERROR_INVALID_ARGUMENT : NVML_ERROR_NOT_SUPPORTED;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetHandleByUUID(const char *uuid, nvmlDevice_t *dev) {
    if (!uuid || !*uuid || !dev) return NVML_ERROR_INVALID_ARGUMENT;
    size_t ulen = strlen(uuid) + 1U;
    unsigned int count = 0;
    nvmlReturn_t rc = nvmlDeviceGetCount_v2(&count);
    if (rc != NVML_SUCCESS) return rc;
    for (unsigned int i = 0; i < count; ++i) {
        nvmlDevice_t candidate = (nvmlDevice_t)(uintptr_t)(i + 1);
        char id[41];
        rc = nvmlDeviceGetUUID(candidate, id, sizeof(id));
        if (rc != NVML_SUCCESS) return rc;
        if (gcl_nvml_rs_uuid_eq_ci((const uint8_t *)id, sizeof(id), (const uint8_t *)uuid, ulen)) {
            *dev = candidate;
            return NVML_SUCCESS;
        }
    }
    return NVML_ERROR_NOT_FOUND;
}

/* Some KMDF revisions expose the device ID but not the subsystem ID.
   Use bus + slot + function, independent of CUDA enumeration order. */
static unsigned pci_subsystem(unsigned domain, unsigned bus, unsigned slot, unsigned fn, unsigned did) {
    if (domain || !did) return 0;
    HDEVINFO devices=SetupDiGetClassDevsW(NULL,L"PCI",NULL,DIGCF_ALLCLASSES|DIGCF_PRESENT);
    if (devices==INVALID_HANDLE_VALUE) return 0;
    SP_DEVINFO_DATA info={sizeof(info)};
    unsigned result=0;
    for (DWORD i=0; SetupDiEnumDeviceInfo(devices,i,&info); ++i) {
        DWORD b=0,addr=0,type=0;
        wchar_t id[MAX_DEVICE_ID_LEN];
        if (!SetupDiGetDeviceRegistryPropertyW(devices,&info,SPDRP_BUSNUMBER,&type,
                (BYTE *)&b,sizeof(b),NULL) || type!=REG_DWORD || b!=bus) continue;
        if (!SetupDiGetDeviceRegistryPropertyW(devices,&info,SPDRP_ADDRESS,&type,
                (BYTE *)&addr,sizeof(addr),NULL) || type!=REG_DWORD ||
                (addr>>16)!=slot || (addr&65535U)!=fn) continue;
        if (!SetupDiGetDeviceInstanceIdW(devices,&info,id,MAX_DEVICE_ID_LEN,NULL)) continue;
        uint32_t sub = gcl_nvml_rs_parse_pci_instance_subsys(id, MAX_DEVICE_ID_LEN, did);
        if (sub) { result = sub; break; }
    }
    SetupDiDestroyDeviceInfoList(devices);
    return result;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPciInfo_v3(nvmlDevice_t dev, nvmlPciInfo_t *pci) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !pci) RET_INV(idx, pci);
    pci->pciDeviceId = pci->pciSubSystemId = 0;
    ensure_cu_loaded();
    char buf[64] = {0};
    if (f_pci && f_pci(buf, sizeof(buf), idx) == 0) {
        unsigned int d = 0, b = 0, dv = 0, fn = 0;
        if (parse_bdf_tail(buf, &d, &b, &dv, &fn)) return NVML_ERROR_NOT_FOUND;
        pci->domain = d; pci->bus = b; pci->device = dv;
        gcl_nvml_rs_format_pci_bus_ids(d, b, dv, fn, (uint8_t *)pci->busIdLegacy, sizeof(pci->busIdLegacy), (uint8_t *)pci->busId, sizeof(pci->busId));
        if (f_pciids) {
            uint32_t did = 0, sub = 0;
            if (f_pciids(idx, &did, &sub) == 0) {
                pci->pciDeviceId = did;
                pci->pciSubSystemId = sub;
                if (!sub) {
                    if (idx < ensure_wddm_fallback() && g_wddm_devs[idx].subsys_id != 0U) {
                        pci->pciSubSystemId = g_wddm_devs[idx].subsys_id;
                    } else {
                        pci->pciSubSystemId = pci_subsystem(d, b, dv, fn, did);
                    }
                }
            }
        }
    } else if (idx < ensure_wddm_fallback()) {
        const GCL_WDDM_ADAPTER_DESC *wd = &g_wddm_devs[idx];
        pci->domain = wd->pci_domain;
        pci->bus = wd->pci_bus;
        pci->device = wd->pci_dev;
        gcl_nvml_rs_format_pci_bus_ids(
            wd->pci_domain, wd->pci_bus, wd->pci_dev, wd->pci_func,
            (uint8_t *)pci->busIdLegacy, sizeof(pci->busIdLegacy),
            (uint8_t *)pci->busId, sizeof(pci->busId));
        pci->pciDeviceId = ((uint32_t)wd->device_id << 16) | (uint32_t)wd->vendor_id;
        pci->pciSubSystemId = wd->subsys_id;
        if (!pci->pciSubSystemId) {
            pci->pciSubSystemId = pci_subsystem(wd->pci_domain, wd->pci_bus, wd->pci_dev, wd->pci_func, pci->pciDeviceId);
        }
    } else {
        return NVML_ERROR_NOT_FOUND;
    }
    if (nvml_log_on()) {
        fprintf(stderr, "[nvml] getPciInfo(%d) busId='%s' did=0x%08x\n", idx, pci->busId, pci->pciDeviceId);
        fflush(stderr);
    }
    return NVML_SUCCESS;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetCudaComputeCapability(nvmlDevice_t dev, int *major, int *minor) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !major || !minor) RET_INV(idx, major);
    ensure_cu_loaded();
    if (f_attr && f_attr(major, 75, idx) == 0 && f_attr(minor, 76, idx) == 0) {
        return NVML_SUCCESS;
    }
    if (idx < ensure_wddm_fallback()) {
        *major = 8;
        *minor = 6;
        return NVML_SUCCESS;
    }
    return f_attr ? NVML_ERROR_INVALID_ARGUMENT : NVML_ERROR_UNINITIALIZED;
}

static int rm_read_therm_ch(int idx, uint8_t ch, unsigned int *out_c) {
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_therm) return -1;
    EnterCriticalSection(&g_rm_cs);
    int rc = gcl_nvml_rs_get_therm_temp(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), c->p.therm_mask, ch, out_c);
    LeaveCriticalSection(&g_rm_cs);
    return rc;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetTemperature(nvmlDevice_t dev, int sensor, unsigned int *temp) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !temp) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (c && c->p.has_therm) {
        uint8_t ch = (sensor == 0) ? c->p.therm_core_ch : c->p.therm_mem_ch;
        if (ch != 0xFFU && rm_read_therm_ch(idx, ch, temp) == 0) return NVML_SUCCESS;
    }
    if (sensor != 0) return NVML_ERROR_NOT_SUPPORTED;
    ensure_cu_loaded();
    uint64_t t[6] = { 0 };
    if (f_telem && f_telem(idx, t) == 0 && (t[0] & 0xffffU) > 0U) {
        *temp = (unsigned int)(t[0] & 0xffffU);
        return NVML_SUCCESS;
    }
    return NVML_ERROR_NOT_SUPPORTED;
}
typedef struct { unsigned int version; int sensorType; int temperature; } gcl_nvml_temp_v1;
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetTemperatureV(nvmlDevice_t dev, gcl_nvml_temp_v1 *temp) {
    unsigned int val = 0;
    if (!temp) return NVML_ERROR_INVALID_ARGUMENT;
    nvmlReturn_t rc = nvmlDeviceGetTemperature(dev, temp->sensorType, &val);
    if (rc == NVML_SUCCESS) temp->temperature = (int)val;
    return rc;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetFanSpeed_v2(nvmlDevice_t dev, unsigned int fan, unsigned int *speed);
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetFanSpeed(nvmlDevice_t dev, unsigned int *speed) {
    return nvmlDeviceGetFanSpeed_v2(dev, 0U, speed);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPerformanceState(nvmlDevice_t dev, unsigned int *pState) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !pState) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (c && f_rmctrl) {
        uint32_t ps = 0U;
        EnterCriticalSection(&g_rm_cs);
        int r = gcl_nvml_rs_get_pstate(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), &ps);
        LeaveCriticalSection(&g_rm_cs);
        if (r == NVML_SUCCESS) { *pState = ps; return NVML_SUCCESS; }
    }
    return NVML_ERROR_NOT_SUPPORTED;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetTemperatureThreshold(nvmlDevice_t dev, int thresholdType, unsigned int *temp) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !temp || thresholdType < 0) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !f_rmctrl) return NVML_ERROR_NOT_SUPPORTED;
    uint32_t deg = 0U;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_get_temp_threshold(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), (uint32_t)thresholdType, &deg);
    LeaveCriticalSection(&g_rm_cs);
    if (r == NVML_SUCCESS) *temp = deg;
    return r;
}
__declspec(dllexport) nvmlReturn_t gclNvmlGetCoreVoltageMv(nvmlDevice_t dev, unsigned int *outMv) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !outMv) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_volt || !f_rmctrl) return NVML_ERROR_NOT_SUPPORTED;
    uint32_t mv = 0U;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_get_core_voltage_mv(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), c->p.volt_mask, c->p.volt_rail_idx, &mv);
    LeaveCriticalSection(&g_rm_cs);
    if (r == NVML_SUCCESS) *outMv = mv;
    return r;
}
__declspec(dllexport) nvmlReturn_t gclNvmlSetVoltageCapUv(nvmlDevice_t dev, unsigned int voltUv) {
    int idx = dev_from_handle(dev);
    if (idx < 0) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !f_rmctrl) return NVML_ERROR_NOT_SUPPORTED;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_set_voltage_cap_uv(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), voltUv);
    LeaveCriticalSection(&g_rm_cs);
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPowerUsage(nvmlDevice_t dev, unsigned int *power) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !power) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_pwr_mon) return NVML_ERROR_NOT_SUPPORTED;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_get_power_usage(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), c->p.pwr_mon_mask, power);
    LeaveCriticalSection(&g_rm_cs);
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetUtilizationRates(nvmlDevice_t dev, nvmlUtilization_t *util) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !util) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (c) {
        uint32_t g = 0, m = 0;
        EnterCriticalSection(&g_rm_cs);
        int ok = gcl_nvml_rs_get_utilization(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), &g, &m);
        LeaveCriticalSection(&g_rm_cs);
        if (ok == 0) { util->gpu = g; util->memory = m; return NVML_SUCCESS; }
    }
    ensure_cu_loaded();
    uint64_t t[6] = { 0 };
    if (f_telem && f_telem(idx, t) == 0) {
        util->gpu = (unsigned int)(t[2] & 0xffffffffU);
        util->memory = (unsigned int)(t[2] >> 32);
        return NVML_SUCCESS;
    }
    util->gpu = 0; util->memory = 0;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlSystemGetDriverVersion(char *ver, unsigned int len) {
    if (!ver || !len) return NVML_ERROR_INVALID_ARGUMENT;
    const char *ovr = getenv("GCL6_DRIVER_VERSION");
    return gcl_nvml_rs_format_driver_version((const uint8_t *)ovr, ovr ? strlen(ovr) + 1U : 0U, (uint8_t *)ver, (size_t)len);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetClockInfo(nvmlDevice_t dev, int type, unsigned int *clockMHz) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !clockMHz) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (c) {
        uint32_t mhz = 0;
        EnterCriticalSection(&g_rm_cs);
        int ok = gcl_nvml_rs_get_clock_info(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), type, &mhz);
        LeaveCriticalSection(&g_rm_cs);
        if (ok == 0) { *clockMHz = mhz; return NVML_SUCCESS; }
    }
    ensure_cu_loaded();
    uint64_t t[6] = { 0 };
    if (f_telem && f_telem(idx, t) == 0) {
        unsigned int gpc = (unsigned int)(t[1] & 0xffffffffU);
        unsigned int mem = (unsigned int)(t[1] >> 32);
        if ((type == 0 || type == 1 || type == 3) && gpc > 0U) { *clockMHz = gpc; return NVML_SUCCESS; }
        if (type == 2 && mem > 0U) { *clockMHz = mem; return NVML_SUCCESS; }
    }
    int khz = 0;
    if (f_attr) {
        if (type == 0 /* GRAPHICS */ || type == 1 /* SM */ || type == 3 /* VIDEO */) {
            if (f_attr(&khz, 13 /* CLOCK_RATE */, idx) == 0 && khz > 0) { *clockMHz = (unsigned int)(khz / 1000); return NVML_SUCCESS; }
        } else if (type == 2 /* MEM */) {
            if (f_attr(&khz, 36 /* MEMORY_CLOCK_RATE */, idx) == 0 && khz > 0) { *clockMHz = (unsigned int)(khz / 1000); return NVML_SUCCESS; }
        }
    }
    return 3 /* NVML_ERROR_NOT_SUPPORTED */;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetMaxClockInfo(nvmlDevice_t dev, int type, unsigned int *clockMHz) {
    return nvmlDeviceGetClockInfo(dev, type, clockMHz);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetApplicationsClock(nvmlDevice_t dev, int type, unsigned int *clockMHz) {
    return nvmlDeviceGetClockInfo(dev, type, clockMHz);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetDefaultApplicationsClock(nvmlDevice_t dev, int type, unsigned int *clockMHz) {
    return nvmlDeviceGetClockInfo(dev, type, clockMHz);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPowerManagementLimit(nvmlDevice_t dev, unsigned int *limit) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !limit) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_pwr_pol) return NVML_ERROR_NOT_SUPPORTED;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_get_power_limit(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), c->p.pwr_pol_idx, limit);
    LeaveCriticalSection(&g_rm_cs);
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPowerManagementDefaultLimit(nvmlDevice_t dev, unsigned int *limit) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !limit) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_pwr_pol || !c->p.pwr_def_mw) return NVML_ERROR_NOT_SUPPORTED;
    *limit = c->p.pwr_def_mw;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetEnforcedPowerLimit(nvmlDevice_t dev, unsigned int *limit) {
    return nvmlDeviceGetPowerManagementLimit(dev, limit);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPowerManagementLimitConstraints(nvmlDevice_t dev, unsigned int *minLimit, unsigned int *maxLimit) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !minLimit || !maxLimit) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_pwr_pol || !c->p.pwr_max_mw) return NVML_ERROR_NOT_SUPPORTED;
    *minLimit = c->p.pwr_min_mw;
    *maxLimit = c->p.pwr_max_mw;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetCurrentClocksThrottleReasons(nvmlDevice_t dev, unsigned long long *reasons) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !reasons) return NVML_ERROR_INVALID_ARGUMENT;
    *reasons = gcl_nvml_rs_current_throttle_reasons();
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetCurrentClocksEventReasons(nvmlDevice_t dev, unsigned long long *reasons) {
    return nvmlDeviceGetCurrentClocksThrottleReasons(dev, reasons);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetSupportedClocksThrottleReasons(nvmlDevice_t dev, unsigned long long *reasons) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !reasons) return NVML_ERROR_INVALID_ARGUMENT;
    *reasons = gcl_nvml_rs_supported_throttle_reasons();
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetSupportedClocksEventReasons(nvmlDevice_t dev, unsigned long long *reasons) {
    return nvmlDeviceGetSupportedClocksThrottleReasons(dev, reasons);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetFanSpeed_v2(nvmlDevice_t dev, unsigned int fan, unsigned int *speed) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !speed) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (c && c->p.has_fan) {
        if (c->p.num_fans == 0U || fan >= c->p.num_fans) return (c->p.num_fans == 0U) ? NVML_ERROR_NOT_SUPPORTED : NVML_ERROR_INVALID_ARGUMENT;
        EnterCriticalSection(&g_rm_cs);
        int r = gcl_nvml_rs_get_fan_speed_pct(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), c->p.fan_mask, c->p.num_fans, fan, speed);
        LeaveCriticalSection(&g_rm_cs);
        if (r == NVML_SUCCESS) return NVML_SUCCESS;
    }
    ensure_cu_loaded();
    uint64_t t[6] = { 0 };
    if (f_telem && f_telem(idx, t) == 0) {
        *speed = (unsigned int)((t[0] >> 16) & 0xffffU);
        return NVML_SUCCESS;
    }
    return NVML_ERROR_NOT_SUPPORTED;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetFanSpeedRPM(nvmlDevice_t dev, void *fanSpeed) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !fanSpeed) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_fan || !f_rmctrl) return NVML_ERROR_NOT_SUPPORTED;
    /* nvmlFanSpeedInfo_t: { u32 version; u32 fan; u32 speed; } */
    uint32_t *p = (uint32_t *)fanSpeed;
    uint32_t rpm = 0U;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_get_fan_rpm(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), c->p.fan_mask, p[1], &rpm);
    LeaveCriticalSection(&g_rm_cs);
    if (r == NVML_SUCCESS) p[2] = rpm;
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetFanControlPolicy_v2(nvmlDevice_t dev, unsigned int fan, unsigned int *policy) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !policy) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_fan || !f_rmctrl) return NVML_ERROR_NOT_SUPPORTED;
    uint32_t pol = 0U;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_get_fan_policy(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), c->p.fan_mask, fan, &pol);
    LeaveCriticalSection(&g_rm_cs);
    if (r == NVML_SUCCESS) *policy = pol;
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetNumFans(nvmlDevice_t dev, unsigned int *numFans) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !numFans) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_fan) return NVML_ERROR_NOT_SUPPORTED;
    *numFans = c->p.num_fans;
    return NVML_SUCCESS;
}
static nvmlReturn_t rm_get_vf_offset_mhz(int idx, int32_t dom_idx, uint32_t prog_mask, int32_t scale, int *out_mhz) {
    int32_t v = 0;
    EnterCriticalSection(&g_rm_cs);
    nvmlReturn_t rc = (nvmlReturn_t)gcl_nvml_rs_get_vf_offset_mhz(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), dom_idx, prog_mask, scale, &v);
    LeaveCriticalSection(&g_rm_cs);
    if (rc == NVML_SUCCESS) *out_mhz = (int)v;
    return rc;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetGpcClkVfOffset(nvmlDevice_t dev, int *offset) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !offset) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_clk_dom) return NVML_ERROR_NOT_SUPPORTED;
    return rm_get_vf_offset_mhz(idx, c->p.gpc_idx, c->p.clk_prog_mask, 1000, offset);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetMemClkVfOffset(nvmlDevice_t dev, int *offset) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !offset) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_clk_dom) return NVML_ERROR_NOT_SUPPORTED;
    nvmlReturn_t r = rm_get_vf_offset_mhz(idx, c->p.mem_idx, c->p.clk_prog_mask, 500, offset); /* effective MHz = 2x real MCLK */
    if (nvml_log_on()) { fprintf(stderr, "[nvml] GetMemClkVfOffset(dev=%d) -> rc=%d val=%d\n", idx, r, *offset); fflush(stderr); }
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetIndex(nvmlDevice_t dev, unsigned int *index) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !index) return NVML_ERROR_INVALID_ARGUMENT;
    *index = (unsigned int)idx;
    return NVML_SUCCESS;
}
/* Older PCI layouts have neither the new 32-byte identifier nor, in v1,
   the subsystem ID. Never pass a legacy caller's buffer to v3. */
static nvmlReturn_t legacy_pci(nvmlDevice_t dev, void *out, size_t end) {
    if (!out) return NVML_ERROR_INVALID_ARGUMENT;
    nvmlPciInfo_t tmp = {0};
    nvmlReturn_t rc = nvmlDeviceGetPciInfo_v3(dev, &tmp);
    if (rc) return rc;
    memcpy(out, tmp.busIdLegacy, strlen(tmp.busIdLegacy)+1);
    size_t off = offsetof(nvmlPciInfo_t,domain);
    memcpy((char *)out+off,(char *)&tmp+off,end-off);
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPciInfo(nvmlDevice_t dev, nvmlPciInfo_t *pci) {
    return legacy_pci(dev,pci,offsetof(nvmlPciInfo_t,pciSubSystemId));
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPciInfo_v2(nvmlDevice_t dev, nvmlPciInfo_t *pci) {
    return legacy_pci(dev,pci,offsetof(nvmlPciInfo_t,busId));
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetTotalEnergyConsumption(nvmlDevice_t dev, unsigned long long *energy) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !energy) return NVML_ERROR_INVALID_ARGUMENT;
    return NVML_ERROR_NOT_SUPPORTED;
}
__declspec(dllexport) nvmlReturn_t nvmlSystemGetCudaDriverVersion_v2(int *ver) {
    if (!ver) return NVML_ERROR_INVALID_ARGUMENT;
    *ver = GCL_CUDA_DRIVER_VERSION;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlSystemGetCudaDriverVersion(int *ver) {
    return nvmlSystemGetCudaDriverVersion_v2(ver);
}

typedef struct {
    unsigned int fieldId;
    unsigned int scopeId;
    long long timestamp;
    long long latencyUsec;
    int valueType;
    nvmlReturn_t nvmlReturn;
    unsigned long long value;
} nvmlFieldValue_t;
typedef char field_layout_check[(sizeof(nvmlFieldValue_t)==40 &&
    offsetof(nvmlFieldValue_t,nvmlReturn)==28 && offsetof(nvmlFieldValue_t,value)==32) ? 1 : -1];

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetFieldValues(nvmlDevice_t dev, int valuesCount, nvmlFieldValue_t *values) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || valuesCount < 0 || (valuesCount > 0 && !values)) RET_INV(idx, valuesCount);
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c) {
        gcl_nvml_probed_caps empty = {0};
        return gcl_nvml_rs_get_field_values(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), &empty, values, valuesCount);
    }
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_get_field_values(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), &c->p, values, valuesCount);
    LeaveCriticalSection(&g_rm_cs);
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetTotalEccErrors(nvmlDevice_t dev, int errorType, int counterType, unsigned long long *eccCount) {
    (void)errorType; (void)counterType;
    int idx = dev_from_handle(dev);
    if (idx < 0 || !eccCount) return NVML_ERROR_INVALID_ARGUMENT;
    *eccCount = 0ULL;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetRemappedRows(nvmlDevice_t dev, unsigned int *corrRows, unsigned int *uncRows, unsigned int *isPending, unsigned int *failureOccurred) {
    int idx = dev_from_handle(dev);
    if (idx < 0) return NVML_ERROR_INVALID_ARGUMENT;
    if (corrRows) *corrRows = 0U;
    if (uncRows) *uncRows = 0U;
    if (isPending) *isPending = 0U;
    if (failureOccurred) *failureOccurred = 0U;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetGpcClkMinMaxVfOffset(nvmlDevice_t dev, int *minOffset, int *maxOffset) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !minOffset || !maxOffset) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_clk_dom || c->p.gpc_idx < 0) return NVML_ERROR_NOT_SUPPORTED;
    *minOffset = c->p.gpc_min_khz / 1000;
    *maxOffset = c->p.gpc_max_khz / 1000;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetMemClkMinMaxVfOffset(nvmlDevice_t dev, int *minOffset, int *maxOffset) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !minOffset || !maxOffset) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_clk_dom || c->p.mem_idx < 0) return NVML_ERROR_NOT_SUPPORTED;
    *minOffset = c->p.mem_min_khz / 500;
    *maxOffset = c->p.mem_max_khz / 500;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetPersistenceMode(nvmlDevice_t dev, int mode) {
    (void)mode;
    return dev_from_handle(dev) < 0 ? NVML_ERROR_INVALID_ARGUMENT : NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetGpuLockedClocks(nvmlDevice_t dev, unsigned int minGpuClockMHz, unsigned int maxGpuClockMHz) {
    int idx = dev_from_handle(dev);
    if (idx < 0) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !f_rmctrl) return NVML_ERROR_NOT_SUPPORTED;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_set_gpu_locked_clocks(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), minGpuClockMHz, maxGpuClockMHz);
    LeaveCriticalSection(&g_rm_cs);
    if (r == NVML_SUCCESS) { c->gpc_lock_min = minGpuClockMHz; c->gpc_lock_max = maxGpuClockMHz; }
    if (nvml_log_on()) { fprintf(stderr, "[nvml] SetGpuLockedClocks(dev=%d, %u, %u) -> rc=%d\n", idx, minGpuClockMHz, maxGpuClockMHz, r); fflush(stderr); }
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceResetGpuLockedClocks(nvmlDevice_t dev) {
    if (nvml_log_on()) { fprintf(stderr, "[nvml] ResetGpuLockedClocks()\n"); fflush(stderr); }
    return nvmlDeviceSetGpuLockedClocks(dev, 0U, 0U);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetMemoryLockedClocks(nvmlDevice_t dev, unsigned int minMemClockMHz, unsigned int maxMemClockMHz) {
    int idx = dev_from_handle(dev);
    if (idx < 0) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !f_rmctrl) return NVML_ERROR_NOT_SUPPORTED;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_set_mem_locked_clocks(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), minMemClockMHz, maxMemClockMHz);
    LeaveCriticalSection(&g_rm_cs);
    if (r == NVML_SUCCESS) { c->mem_lock_min = minMemClockMHz; c->mem_lock_max = maxMemClockMHz; }
    if (nvml_log_on()) { fprintf(stderr, "[nvml] SetMemoryLockedClocks(dev=%d, %u, %u) -> rc=%d\n", idx, minMemClockMHz, maxMemClockMHz, r); fflush(stderr); }
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceResetMemoryLockedClocks(nvmlDevice_t dev) {
    return nvmlDeviceSetMemoryLockedClocks(dev, 0U, 0U);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetPowerManagementLimit(nvmlDevice_t dev, unsigned int limit) {
    int idx = dev_from_handle(dev);
    if (idx < 0) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_pwr_pol) return NVML_ERROR_NOT_SUPPORTED;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_set_power_limit(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), c->p.pwr_pol_idx, c->p.pwr_min_mw, c->p.pwr_max_mw, limit);
    LeaveCriticalSection(&g_rm_cs);
    if (nvml_log_on()) { fprintf(stderr, "[nvml] SetPowerManagementLimit(dev=%d, %u) -> rc=%d\n", idx, limit, r); fflush(stderr); }
    return r;
}
static nvmlReturn_t rm_fan_apply(int idx, unsigned int fan, int set_manual, int set_speed, unsigned int speed) {
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_fan) return NVML_ERROR_NOT_SUPPORTED;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_apply_fan_ctrl(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf),
        c->p.fan_mask, c->p.num_fans, fan, set_manual, set_speed, speed,
        &c->has_fan_saved, c->fan_saved_ctrl, (uint32_t)sizeof(c->fan_saved_ctrl));
    LeaveCriticalSection(&g_rm_cs);
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetFanControlPolicy(nvmlDevice_t dev, unsigned int fan, unsigned int policy) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || policy > 1U) return NVML_ERROR_INVALID_ARGUMENT;
    return rm_fan_apply(idx, fan, (int)policy, 0, 0U);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetFanSpeed_v2(nvmlDevice_t dev, unsigned int fan, unsigned int speed) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || speed > 100U) return NVML_ERROR_INVALID_ARGUMENT;
    return rm_fan_apply(idx, fan, 1, 1, speed);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetDefaultFanSpeed_v2(nvmlDevice_t dev, unsigned int fan) {
    int idx = dev_from_handle(dev);
    if (idx < 0) return NVML_ERROR_INVALID_ARGUMENT;
    nvmlReturn_t r = rm_fan_apply(idx, fan, 0, 0, 0U);
    if (nvml_log_on()) { fprintf(stderr, "[nvml] SetDefaultFanSpeed_v2(dev=%d, fan=%u) -> rc=%d\n", idx, fan, r); fflush(stderr); }
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetGpcClkVfOffset(nvmlDevice_t dev, int offset) {
    int idx = dev_from_handle(dev);
    if (idx < 0) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_clk_dom) return NVML_ERROR_NOT_SUPPORTED;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_set_vf_offset_mhz(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf),
        c->p.gpc_idx, c->p.clk_prog_mask, c->p.gpc_min_khz, c->p.gpc_max_khz, 1000, offset);
    LeaveCriticalSection(&g_rm_cs);
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetMemClkVfOffset(nvmlDevice_t dev, int offset) {
    int idx = dev_from_handle(dev);
    if (idx < 0) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_clk_dom) return NVML_ERROR_NOT_SUPPORTED;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_set_vf_offset_mhz(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf),
        c->p.mem_idx, c->p.clk_prog_mask, c->p.mem_min_khz, c->p.mem_max_khz, 500, offset);
    LeaveCriticalSection(&g_rm_cs);
    if (nvml_log_on()) { fprintf(stderr, "[nvml] SetMemClkVfOffset(dev=%d, %d) -> rc=%d\n", idx, offset, r); fflush(stderr); }
    return r;
}
typedef struct {
    unsigned int version;
    int type;
    int pstate;
    int clockOffsetMHz;
    int minClockOffsetMHz;
    int maxClockOffsetMHz;
} gcl_nvml_clock_offset_t;
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetClockOffsets(nvmlDevice_t dev, void *info) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !info) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->p.has_clk_dom) return NVML_ERROR_NOT_SUPPORTED;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_get_clock_offsets(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), &c->p, info);
    LeaveCriticalSection(&g_rm_cs);
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetClockOffsets(nvmlDevice_t dev, void *info) {
    if (!info) return NVML_ERROR_INVALID_ARGUMENT;
    const gcl_nvml_clock_offset_t *o = (const gcl_nvml_clock_offset_t *)info;
    nvmlReturn_t r = NVML_ERROR_NOT_SUPPORTED;
    if (o->type == 0 || o->type == 1) r = nvmlDeviceSetGpcClkVfOffset(dev, o->clockOffsetMHz);
    else if (o->type == 2) r = nvmlDeviceSetMemClkVfOffset(dev, o->clockOffsetMHz);
    if (nvml_log_on()) { fprintf(stderr, "[nvml] SetClockOffsets(ver=0x%x type=%d pstate=%d off=%d) -> rc=%d\n", o->version, o->type, o->pstate, o->clockOffsetMHz, r); fflush(stderr); }
    return r;
}
static int rs_set_fan_cb(int dev, uint32_t fan, int manual, uint32_t speed_pct) {
    return rm_fan_apply(dev, fan, manual, manual == 1 ? 1 : 0, speed_pct);
}
static int rs_get_gpc_off_cb(int dev, int32_t *out_mhz) {
    int v = 0;
    nvmlReturn_t r = nvmlDeviceGetGpcClkVfOffset((nvmlDevice_t)(uintptr_t)(dev + 1), &v);
    if (r == NVML_SUCCESS && out_mhz) *out_mhz = (int32_t)v;
    return (int)r;
}
static int rs_get_mem_off_cb(int dev, int32_t *out_mhz) {
    int v = 0;
    nvmlReturn_t r = nvmlDeviceGetMemClkVfOffset((nvmlDevice_t)(uintptr_t)(dev + 1), &v);
    if (r == NVML_SUCCESS && out_mhz) *out_mhz = (int32_t)v;
    return (int)r;
}
static int rs_set_gpc_off_cb(int dev, int32_t mhz) {
    return (int)nvmlDeviceSetGpcClkVfOffset((nvmlDevice_t)(uintptr_t)(dev + 1), (int)mhz);
}
static int rs_set_mem_off_cb(int dev, int32_t mhz) {
    return (int)nvmlDeviceSetMemClkVfOffset((nvmlDevice_t)(uintptr_t)(dev + 1), (int)mhz);
}
static int rs_set_gpc_lock_cb(int dev, uint32_t min_mhz, uint32_t max_mhz) {
    return (int)nvmlDeviceSetGpuLockedClocks((nvmlDevice_t)(uintptr_t)(dev + 1), min_mhz, max_mhz);
}
static int rs_set_mem_lock_cb(int dev, uint32_t min_mhz, uint32_t max_mhz) {
    return (int)nvmlDeviceSetMemoryLockedClocks((nvmlDevice_t)(uintptr_t)(dev + 1), min_mhz, max_mhz);
}
static nvmlReturn_t nvml_et_stub_generic(int slot, unsigned long long a0, unsigned long long a1, unsigned long long a2, unsigned long long a3) {
    if (slot == 8) {
        int idx = dev_from_handle((nvmlDevice_t)(uintptr_t)a0);
        if (idx >= 0) {
            gcl_nvml_caps *c = nvml_get_caps(idx);
            if (c && c->p.has_fan) {
                int r = gcl_nvml_rs_rigel_fan_slot8(idx, c->p.num_fans, a1, a2, a3, rs_set_fan_cb);
                if (nvml_log_on()) {
                    fprintf(stderr, "[nvml] et_slot[8](dev=%d, %llu, %llu, %llu) -> %d\n", idx, a1, a2, a3, r);
                    fflush(stderr);
                }
                return r;
            }
        }
    }
    if (slot == 9) {
        int idx = dev_from_handle((nvmlDevice_t)(uintptr_t)a0);
        int r = NVML_ERROR_NOT_SUPPORTED;
        if (idx >= 0) {
            gcl_nvml_caps *c = nvml_get_caps(idx);
            if (c && c->p.has_fan) {
                r = gcl_nvml_rs_rigel_fan_slot9(idx, c->p.num_fans, rs_set_fan_cb);
            }
        }
        if (nvml_log_on()) {
            fprintf(stderr, "[nvml] et_slot[9] dev=%d -> %d\n", idx, r);
            fflush(stderr);
        }
        return r;
    }
    if (slot == 32 && a2 > 0x10000ULL && a3 > 0 && a3 <= 4096) {
        int idx = dev_from_handle((nvmlDevice_t)(uintptr_t)a0);
        uint32_t rm_cmd = (uint32_t)a1;
        if (idx >= 0 && (rm_cmd == RM_CMD_THERM_CH_INFO || rm_cmd == RM_CMD_THERM_CH_STATUS)) {
            gcl_nvml_caps *c = nvml_get_caps(idx);
            if (c && f_rmctrl) {
                EnterCriticalSection(&g_rm_cs);
                int r = gcl_nvml_rs_rigel_rm_slot32(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), rm_cmd, (uint8_t *)(uintptr_t)a2, (uint32_t)a3, c->p.therm_mask);
                LeaveCriticalSection(&g_rm_cs);
                if (nvml_log_on()) {
                    fprintf(stderr, "[nvml] et_slot[32] bridge dev=%d cmd=0x%08x sz=%llu -> %d\n", idx, rm_cmd, a3, r);
                    fflush(stderr);
                }
                if (r == NVML_SUCCESS) return NVML_SUCCESS;
            }
        }
        if (idx >= 0 && rm_cmd == 0x2080900aU && a3 >= 16U) {
            int r = NVML_ERROR_NOT_SUPPORTED;
            __try {
                const uint8_t *p = (const uint8_t *)(uintptr_t)a2;
                uint32_t cnt = rm_rd32(p, 4);
                uint64_t sub = 0ULL;
                memcpy(&sub, p + 8, 8);
                if (cnt >= 1U && cnt <= 32U && sub > 0x10000ULL) {
                    r = gcl_nvml_rs_rigel_clk_public_domain_info((uint8_t *)(uintptr_t)sub, (size_t)cnt * 32U, cnt);
                }
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                r = NVML_ERROR_INVALID_ARGUMENT;
            }
            if (nvml_log_on()) {
                fprintf(stderr, "[nvml] et_slot[32] clk_pub_dom dev=%d -> %d\n", idx, r);
                fflush(stderr);
            }
            if (r == NVML_SUCCESS) return NVML_SUCCESS;
        }
        if (idx >= 0 && (rm_cmd == 0x2080a06aU || rm_cmd == 0x2080e06bU) && a3 >= 0x28U) {
            int r = NVML_ERROR_NOT_SUPPORTED;
            __try {
                const uint8_t *p = (const uint8_t *)(uintptr_t)a2;
                uint64_t ptr_clocks = 0ULL;
                memcpy(&ptr_clocks, p + 0x18, 8);
                if (ptr_clocks > 0x10000ULL) {
                    if (rm_cmd == 0x2080a06aU) {
                        r = gcl_nvml_rs_rigel_clk_offset_get(idx, (uint8_t *)(uintptr_t)ptr_clocks, 0x40U, rs_get_gpc_off_cb, rs_get_mem_off_cb);
                    } else {
                        r = gcl_nvml_rs_rigel_clk_offset_set(idx, (const uint8_t *)(uintptr_t)ptr_clocks, 0x40U, rs_set_gpc_off_cb, rs_set_mem_off_cb);
                    }
                }
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                r = NVML_ERROR_INVALID_ARGUMENT;
            }
            if (nvml_log_on()) {
                fprintf(stderr, "[nvml] et_slot[32] clk_off cmd=0x%08x dev=%d -> %d\n", rm_cmd, idx, r);
                fflush(stderr);
            }
            return r;
        }
        if (idx >= 0 && rm_cmd == 0x2080a077U && a3 >= 16U) {
            int r = NVML_ERROR_NOT_SUPPORTED;
            gcl_nvml_caps *c = nvml_get_caps(idx);
            if (c) {
                __try {
                    const uint8_t *p = (const uint8_t *)(uintptr_t)a2;
                    uint32_t cnt = rm_rd32(p, 0);
                    uint64_t ptr = 0ULL;
                    memcpy(&ptr, p + 8, 8);
                    if (cnt >= 1U && cnt <= 8U && ptr > 0x10000ULL) {
                        r = gcl_nvml_rs_rigel_locked_clocks_get((uint8_t *)(uintptr_t)ptr, (size_t)cnt * 0x148U, cnt, c->gpc_lock_min, c->gpc_lock_max, c->mem_lock_min, c->mem_lock_max);
                    }
                } __except (EXCEPTION_EXECUTE_HANDLER) {
                    r = NVML_ERROR_INVALID_ARGUMENT;
                }
            }
            if (nvml_log_on()) {
                fprintf(stderr, "[nvml] et_slot[32] lock_get dev=%d -> %d\n", idx, r);
                fflush(stderr);
            }
            return r;
        }
        if (idx >= 0 && rm_cmd == 0x2080e078U && a3 >= 16U) {
            int r = NVML_ERROR_NOT_SUPPORTED;
            __try {
                const uint8_t *p = (const uint8_t *)(uintptr_t)a2;
                uint32_t cnt = rm_rd32(p, 0);
                uint64_t ptr = 0ULL;
                memcpy(&ptr, p + 8, 8);
                if (cnt >= 1U && cnt <= 8U && ptr > 0x10000ULL) {
                    r = gcl_nvml_rs_rigel_locked_clocks_set(idx, (const uint8_t *)(uintptr_t)ptr, (size_t)cnt * 0x13cU, cnt, rs_set_gpc_lock_cb, rs_set_mem_lock_cb);
                }
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                r = NVML_ERROR_INVALID_ARGUMENT;
            }
            if (nvml_log_on()) {
                fprintf(stderr, "[nvml] et_slot[32] lock_set dev=%d -> %d\n", idx, r);
                fflush(stderr);
            }
            return r;
        }
    }
    if (nvml_log_on()) {
        fprintf(stderr, "[nvml] et_slot[%d](0x%llx, 0x%llx, 0x%llx, 0x%llx)\n", slot, a0, a1, a2, a3);
        if (slot == 32 && a2 > 0x10000ULL && a3 > 0 && a3 <= 4096) {
            const uint8_t *p = (const uint8_t *)(uintptr_t)a2;
            uint32_t rm_cmd = (uint32_t)a1;
            uint32_t dump = (a3 < 64U) ? (uint32_t)a3 : 64U;
            fprintf(stderr, "[nvml]   rm_cmd=0x%08x sz=%llu in[0..%u]:", rm_cmd, a3, dump);
            for (uint32_t i = 0; i < dump; i++) fprintf(stderr, " %02x", p[i]);
            fprintf(stderr, "\n");
            __try {
                uint64_t sub = 0ULL;
                if (rm_cmd == 0x2080900aU && a3 >= 16U) memcpy(&sub, p + 8, 8);
                else if (rm_cmd == 0x20800122U && a3 >= 32U) memcpy(&sub, p + 24, 8);
                if (sub > 0x10000ULL) {
                    const uint8_t *sp = (const uint8_t *)(uintptr_t)sub;
                    fprintf(stderr, "[nvml]   sub@0x%llx[0..32]:", (unsigned long long)sub);
                    for (uint32_t i = 0; i < 32U; i++) fprintf(stderr, " %02x", sp[i]);
                    fprintf(stderr, "\n");
                }
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                fprintf(stderr, "[nvml]   sub deref fault\n");
            }
        }
        fflush(stderr);
    }
    return NVML_ERROR_NOT_SUPPORTED;
}
#define ET_DEF(n) static nvmlReturn_t nvml_et_s##n(unsigned long long a0, unsigned long long a1, unsigned long long a2, unsigned long long a3) { return nvml_et_stub_generic(n, a0, a1, a2, a3); }
#define ET_DEF10(p) ET_DEF(p##0) ET_DEF(p##1) ET_DEF(p##2) ET_DEF(p##3) ET_DEF(p##4) ET_DEF(p##5) ET_DEF(p##6) ET_DEF(p##7) ET_DEF(p##8) ET_DEF(p##9)
ET_DEF(0) ET_DEF(1) ET_DEF(2) ET_DEF(3) ET_DEF(4) ET_DEF(5) ET_DEF(6) ET_DEF(7) ET_DEF(8) ET_DEF(9)
ET_DEF10(1) ET_DEF10(2) ET_DEF10(3) ET_DEF10(4) ET_DEF10(5) ET_DEF10(6) ET_DEF10(7) ET_DEF10(8) ET_DEF10(9)
static nvmlReturn_t nvml_et_def(unsigned long long a0, unsigned long long a1, unsigned long long a2, unsigned long long a3) { return nvml_et_stub_generic(-1, a0, a1, a2, a3); }

static void *g_nvml_et_table[311];
static int g_nvml_et_init = 0;

static void init_nvml_et_table(void) {
    if (g_nvml_et_init) return;
    g_nvml_et_init = 1;
    g_nvml_et_table[0] = (void *)(uintptr_t)sizeof(g_nvml_et_table);
    g_nvml_et_table[1] = NULL;
    g_nvml_et_table[2] = NULL;
    void *s[100] = {
        nvml_et_s0,nvml_et_s1,nvml_et_s2,nvml_et_s3,nvml_et_s4,nvml_et_s5,nvml_et_s6,nvml_et_s7,nvml_et_s8,nvml_et_s9,
        nvml_et_s10,nvml_et_s11,nvml_et_s12,nvml_et_s13,nvml_et_s14,nvml_et_s15,nvml_et_s16,nvml_et_s17,nvml_et_s18,nvml_et_s19,
        nvml_et_s20,nvml_et_s21,nvml_et_s22,nvml_et_s23,nvml_et_s24,nvml_et_s25,nvml_et_s26,nvml_et_s27,nvml_et_s28,nvml_et_s29,
        nvml_et_s30,nvml_et_s31,nvml_et_s32,nvml_et_s33,nvml_et_s34,nvml_et_s35,nvml_et_s36,nvml_et_s37,nvml_et_s38,nvml_et_s39,
        nvml_et_s40,nvml_et_s41,nvml_et_s42,nvml_et_s43,nvml_et_s44,nvml_et_s45,nvml_et_s46,nvml_et_s47,nvml_et_s48,nvml_et_s49,
        nvml_et_s50,nvml_et_s51,nvml_et_s52,nvml_et_s53,nvml_et_s54,nvml_et_s55,nvml_et_s56,nvml_et_s57,nvml_et_s58,nvml_et_s59,
        nvml_et_s60,nvml_et_s61,nvml_et_s62,nvml_et_s63,nvml_et_s64,nvml_et_s65,nvml_et_s66,nvml_et_s67,nvml_et_s68,nvml_et_s69,
        nvml_et_s70,nvml_et_s71,nvml_et_s72,nvml_et_s73,nvml_et_s74,nvml_et_s75,nvml_et_s76,nvml_et_s77,nvml_et_s78,nvml_et_s79,
        nvml_et_s80,nvml_et_s81,nvml_et_s82,nvml_et_s83,nvml_et_s84,nvml_et_s85,nvml_et_s86,nvml_et_s87,nvml_et_s88,nvml_et_s89,
        nvml_et_s90,nvml_et_s91,nvml_et_s92,nvml_et_s93,nvml_et_s94,nvml_et_s95,nvml_et_s96,nvml_et_s97,nvml_et_s98,nvml_et_s99
    };
    for (int i = 3; i < 311; i++) g_nvml_et_table[i] = (i < 100) ? s[i] : (void *)nvml_et_def;
}

__declspec(dllexport) nvmlReturn_t nvmlInternalGetExportTable(const void **ppExportTable, const void *pExportTableId) {
    if (nvml_log_on() && pExportTableId) {
        const unsigned char *g = (const unsigned char *)pExportTableId;
        fprintf(stderr, "[nvml] InternalGetExportTable GUID=%02x%02x%02x%02x-%02x%02x-%02x%02x-%02x%02x-%02x%02x%02x%02x%02x%02x\n",
                g[3],g[2],g[1],g[0], g[5],g[4], g[7],g[6], g[8],g[9], g[10],g[11],g[12],g[13],g[14],g[15]);
        fflush(stderr);
    }
    if (!ppExportTable || !pExportTableId) RET_INV(ppExportTable, pExportTableId);
    init_nvml_et_table();
    *ppExportTable = g_nvml_et_table;
    return NVML_SUCCESS;
}

static int nvml_query_sysfs_pcie(int idx, const char *leaf, int is_speed, uint32_t *out_val) {
#ifdef __linux__
    if (!out_val) return -1;
    ensure_cu_loaded();
    char bdf_buf[64] = {0};
    if (!f_pci || f_pci(bdf_buf, sizeof(bdf_buf), idx) != 0) return -1;
    unsigned int dom = 0U, bus = 0U, slot = 0U, fn = 0U;
    if (parse_bdf_tail(bdf_buf, &dom, &bus, &slot, &fn) != 0) return -1;
    char path[256];
    snprintf(path, sizeof(path), "/sys/bus/pci/devices/%04x:%02x:%02x.%u/%s", dom, bus, slot, fn, leaf);
    FILE *fp = fopen(path, "r");
    if (!fp) return -1;
    char line[64] = {0};
    size_t n = fread(line, 1, sizeof(line) - 1U, fp);
    fclose(fp);
    if (n == 0U) return -1;
    line[n] = '\0';
    return gcl_nvml_rs_parse_pcie_sysfs((const uint8_t *)line, n, is_speed, out_val);
#else
    (void)idx; (void)leaf; (void)is_speed; (void)out_val;
    return -1;
#endif
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetCurrPcieLinkGeneration(nvmlDevice_t dev, unsigned int *currLinkGen) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !currLinkGen) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    uint32_t gen = 0U, width = 0U;
    if (!f_pcielink || f_pcielink(idx, &gen, &width) != 0 || gen == 0U) {
        if (nvml_query_sysfs_pcie(idx, "current_link_speed", 1, &gen) != 0 || gen == 0U) {
            if (idx < ensure_wddm_fallback()) {
                *currLinkGen = 4U;
                return NVML_SUCCESS;
            }
            return NVML_ERROR_NOT_SUPPORTED;
        }
    }
    *currLinkGen = gen;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetCurrPcieLinkWidth(nvmlDevice_t dev, unsigned int *currLinkWidth) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !currLinkWidth) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    uint32_t gen = 0U, width = 0U;
    if (!f_pcielink || f_pcielink(idx, &gen, &width) != 0 || width == 0U) {
        if (nvml_query_sysfs_pcie(idx, "current_link_width", 0, &width) != 0 || width == 0U) {
            if (idx < ensure_wddm_fallback()) {
                *currLinkWidth = 16U;
                return NVML_SUCCESS;
            }
            return NVML_ERROR_NOT_SUPPORTED;
        }
    }
    *currLinkWidth = width;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetMaxPcieLinkGeneration(nvmlDevice_t dev, unsigned int *maxLinkGen) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !maxLinkGen) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    uint32_t max_gen = 0U, cur_gen = 0U, cur_width = 0U;
    (void)nvml_query_sysfs_pcie(idx, "max_link_speed", 1, &max_gen);
    if (f_pcielink && f_pcielink(idx, &cur_gen, &cur_width) == 0 && cur_gen > max_gen)
        max_gen = cur_gen;
    if (max_gen == 0U) {
        if (idx < ensure_wddm_fallback()) {
            *maxLinkGen = 4U;
            return NVML_SUCCESS;
        }
        return NVML_ERROR_NOT_SUPPORTED;
    }
    *maxLinkGen = max_gen;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetMaxPcieLinkWidth(nvmlDevice_t dev, unsigned int *maxLinkWidth) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !maxLinkWidth) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    uint32_t max_width = 0U, cur_gen = 0U, cur_width = 0U;
    (void)nvml_query_sysfs_pcie(idx, "max_link_width", 0, &max_width);
    if (f_pcielink && f_pcielink(idx, &cur_gen, &cur_width) == 0 && cur_width > max_width)
        max_width = cur_width;
    if (max_width == 0U) {
        if (idx < ensure_wddm_fallback()) {
            *maxLinkWidth = 16U;
            return NVML_SUCCESS;
        }
        return NVML_ERROR_NOT_SUPPORTED;
    }
    *maxLinkWidth = max_width;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetVbiosVersion(nvmlDevice_t dev, char *version, unsigned int length) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !version || !length) return NVML_ERROR_INVALID_ARGUMENT;
    snprintf(version, (size_t)length, "94.02.42.00.GCL6");
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetNvLinkVersion(nvmlDevice_t dev, unsigned int link, unsigned int *version) {
    (void)link;
    int idx = dev_from_handle(dev);
    if (idx < 0 || !version) return NVML_ERROR_INVALID_ARGUMENT;
    return NVML_ERROR_NOT_SUPPORTED;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetNvLinkRemotePciInfo_v2(nvmlDevice_t dev, unsigned int link, nvmlPciInfo_t *pci) {
    (void)link;
    int idx = dev_from_handle(dev);
    if (idx < 0 || !pci) return NVML_ERROR_INVALID_ARGUMENT;
    return NVML_ERROR_NOT_SUPPORTED;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetMemoryBusWidth(nvmlDevice_t dev, unsigned int *busWidth) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !busWidth) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    int bw = 0;
    if (!f_attr || f_attr(&bw, 37 /* GLOBAL_MEMORY_BUS_WIDTH */, idx) != 0 || bw <= 0)
        return NVML_ERROR_NOT_SUPPORTED;
    *busWidth = (unsigned int)bw;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetTopologyCommonAncestor(nvmlDevice_t dev1, nvmlDevice_t dev2, int *pathInfo) {
    return gcl_nvml_rs_topology_common_ancestor(dev_from_handle(dev1), dev_from_handle(dev2), pathInfo);
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetP2PStatus(nvmlDevice_t dev1, nvmlDevice_t dev2, int p2pIndex, int *p2pStatus) {
    int a = dev_from_handle(dev1), b = dev_from_handle(dev2);
    if (a < 0 || b < 0 || !p2pStatus || p2pIndex < 0 || p2pIndex > 4)
        return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    int can = 0;
    if (!f_peer || f_peer(&can, a, b)) return NVML_ERROR_NOT_SUPPORTED;
    /* Copying through host storage gives no peer access to device pointers. */
    return gcl_nvml_rs_p2p_status(p2pIndex, can, p2pStatus);
}