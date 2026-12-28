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

/* Universal per-device GSP-RM capabilities (dynamically discovered, zero GPU hardcodes). */
#define GCL_NVML_MAX_DEVS 16
#define RM_CMD_THERM_CH_INFO    0x2080853aU
#define RM_SZ_THERM_CH_INFO     1168U
#define RM_CMD_THERM_CH_STATUS  0x2080853bU
#define RM_SZ_THERM_CH_STATUS   264U
#define RM_CMD_FAN_INFO         0x2080852eU
#define RM_SZ_FAN_INFO          528U
#define RM_CMD_FAN_STATUS       0x2080852fU
#define RM_SZ_FAN_STATUS        776U
#define RM_CMD_FAN_GET_CTRL     0x20808530U
#define RM_CMD_FAN_SET_CTRL     0x2080c531U
#define RM_SZ_FAN_CTRL          912U
#define RM_CMD_PWR_MON_INFO     0x2080a612U
#define RM_SZ_PWR_MON_INFO      3608U
#define RM_CMD_PWR_MON_STATUS   0x2080a613U
#define RM_SZ_PWR_MON_STATUS    3092U
#define RM_CMD_PWR_POL_INFO     0x2080a618U
#define RM_SZ_PWR_POL_INFO      6944U
#define RM_CMD_PWR_POL_LIM_GET  0x2080a61fU
#define RM_SZ_PWR_POL_LIM_GET   8U
#define RM_CMD_PWR_POL_LIM_SET  0x2080e61eU
#define RM_SZ_PWR_POL_LIM_SET   12U
#define RM_CMD_CLK_INFO_V2      0x20809004U
#define RM_SZ_CLK_INFO_V2       1544U
#define RM_CMD_CLK_DOM_INFO     0x20809029U
#define RM_SZ_CLK_DOM_INFO      904U
#define RM_CMD_CLK_DOM_GET_CTRL 0x20809030U
#define RM_CMD_CLK_DOM_SET_CTRL 0x2080d031U
#define RM_SZ_CLK_DOM_CTRL      1032U
#define RM_CMD_PERF_UTIL_V2     0x2080a097U
#define RM_SZ_PERF_UTIL_V2      1168U
#define RM_CMD_VOLT_RAILS_INFO  0x2080b201U
#define RM_SZ_VOLT_RAILS_INFO   1676U
#define RM_CMD_VOLT_RAILS_STAT  0x2080b202U
#define RM_SZ_VOLT_RAILS_STAT   2208U

typedef struct {
    int probed;
    int has_therm;
    uint32_t therm_mask;
    uint8_t therm_core_ch;
    uint8_t therm_mem_ch;
    int has_fan;
    uint32_t fan_mask;
    unsigned int num_fans;
    int has_fan_saved;
    uint8_t fan_saved_ctrl[RM_SZ_FAN_CTRL];
    int has_pwr_mon;
    uint32_t pwr_mon_mask;
    int has_pwr_pol;
    uint8_t pwr_pol_idx;
    uint32_t pwr_min_mw;
    uint32_t pwr_def_mw;
    uint32_t pwr_max_mw;
    int has_clk_dom;
    uint32_t clk_prog_mask;
    int gpc_idx;
    int mem_idx;
    int32_t gpc_min_khz;
    int32_t gpc_max_khz;
    int32_t mem_min_khz;
    int32_t mem_max_khz;
    int has_volt;
    uint32_t volt_mask;
    uint8_t volt_rail_idx;
    uint32_t gpc_lock_min;
    uint32_t gpc_lock_max;
    uint32_t mem_lock_min;
    uint32_t mem_lock_max;
} gcl_nvml_caps;

static gcl_nvml_caps g_caps[GCL_NVML_MAX_DEVS];
static CRITICAL_SECTION g_rm_cs;
static INIT_ONCE g_rm_cs_once = INIT_ONCE_STATIC_INIT;
static uint8_t g_rm_buf[90112];

/* Rust-first implementation linked from win/gcl_nvml_rs (gcl_nvml_rs.lib) */
typedef int (*gcl_rs_rm_fn)(int, uint32_t, uint8_t *, uint32_t, uint32_t *);
typedef int (*gcl_rs_fan_fn)(int, uint32_t, int, uint32_t);
typedef int (*gcl_rs_get_off_fn)(int, int32_t *);
typedef int (*gcl_rs_set_off_fn)(int, int32_t);
typedef int (*gcl_rs_set_lock_fn)(int, uint32_t, uint32_t);
extern int gcl_nvml_rs_set_gpu_locked_clocks(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t min_mhz, uint32_t max_mhz);
extern int gcl_nvml_rs_set_mem_locked_clocks(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t min_mhz, uint32_t max_mhz);
extern int gcl_nvml_rs_set_voltage_cap_uv(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t volt_uv);
extern int gcl_nvml_rs_decode_volt_info(const uint8_t *buf, uint32_t len, uint32_t *out_mask, uint8_t *out_rail_idx);
extern int gcl_nvml_rs_get_core_voltage_mv(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t volt_mask, uint8_t rail_idx, uint32_t *out_mv);
extern int gcl_nvml_rs_get_pstate(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t *out_pstate);
extern int gcl_nvml_rs_get_temp_threshold(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t thr_type, uint32_t *out_c);
extern int gcl_nvml_rs_get_fan_rpm(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t fan_mask, uint32_t fan_idx, uint32_t *out_rpm);
extern int gcl_nvml_rs_get_fan_policy(int dev, gcl_rs_rm_fn rm, uint8_t *buf, uint32_t cap, uint32_t fan_mask, uint32_t fan_idx, uint32_t *out_policy);
extern int gcl_nvml_rs_encode_fan_ctrl(uint8_t *buf, uint32_t len, uint32_t slot, int set_manual, int set_speed, uint32_t speed_pct, const uint8_t *saved_entry, uint32_t saved_len);
extern int gcl_nvml_rs_encode_fan_ctrl_cal(uint8_t *buf, uint32_t len, uint32_t slot, int set_manual, int set_speed, uint32_t speed_pct, const uint8_t *saved_entry, uint32_t saved_len, uint32_t min_fxp, uint32_t max_fxp);
extern int gcl_nvml_rs_rigel_fan_slot8(int dev, uint32_t num_fans, uint64_t min_pct, uint64_t max_pct, uint64_t mode, gcl_rs_fan_fn set_fan);
extern int gcl_nvml_rs_rigel_rm_slot32(int dev, gcl_rs_rm_fn rm, uint8_t *scratch, uint32_t cap, uint32_t rm_cmd, uint8_t *user_buf, uint32_t user_sz, uint32_t cached_therm_mask);
extern int gcl_nvml_rs_rigel_clk_public_domain_info(uint8_t *entries, size_t entries_bytes, uint32_t count);
extern int gcl_nvml_rs_rigel_fan_slot9(int dev, uint32_t num_fans, gcl_rs_fan_fn set_fan);
extern int gcl_nvml_rs_rigel_clk_offset_get(int dev, uint8_t *clocks_buf, size_t clocks_len, gcl_rs_get_off_fn get_gpc, gcl_rs_get_off_fn get_mem);
extern int gcl_nvml_rs_rigel_clk_offset_set(int dev, const uint8_t *clocks_buf, size_t clocks_len, gcl_rs_set_off_fn set_gpc, gcl_rs_set_off_fn set_mem);
extern int gcl_nvml_rs_rigel_locked_clocks_get(uint8_t *entries, size_t entries_len, uint32_t count, uint32_t gpc_min, uint32_t gpc_max, uint32_t mem_min, uint32_t mem_max);
extern int gcl_nvml_rs_rigel_locked_clocks_set(int dev, const uint8_t *entries, size_t entries_len, uint32_t count, gcl_rs_set_lock_fn set_gpc, gcl_rs_set_lock_fn set_mem);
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

static BOOL CALLBACK init_rm_cs(PINIT_ONCE o, PVOID p, PVOID *c) {
    (void)o; (void)p; (void)c;
    InitializeCriticalSection(&g_rm_cs);
    return TRUE;
}
static inline uint32_t rm_rd32(const uint8_t *b, size_t off) {
    uint32_t v = 0; memcpy(&v, b + off, 4); return v;
}
static inline void rm_wr32(uint8_t *b, size_t off, uint32_t v) {
    memcpy(b + off, &v, 4);
}
extern int gcl_nvml_rs_bit_nth(uint32_t mask, uint32_t nth);
extern uint32_t gcl_nvml_rs_popcount(uint32_t mask);
extern int gcl_nvml_rs_parse_bdf_tail(const uint8_t *s, size_t len, uint32_t *out_dom, uint32_t *out_bus, uint32_t *out_dev, uint32_t *out_fn);
extern int gcl_nvml_rs_decode_therm_ch_info(const uint8_t *buf, size_t len, uint32_t *out_mask, uint8_t *out_core_ch, uint8_t *out_mem_ch);
extern int gcl_nvml_rs_decode_fan_info(const uint8_t *buf, size_t len, uint32_t *out_mask, uint32_t *out_num_fans);
extern int gcl_nvml_rs_decode_pwr_mon_info(const uint8_t *buf, size_t len, uint32_t *out_mask);
extern int gcl_nvml_rs_decode_pwr_pol_limits(const uint8_t *saved, size_t len, uint32_t active_mw, uint32_t *out_min, uint32_t *out_def, uint32_t *out_max);
extern int gcl_nvml_rs_decode_clk_dom_info(const uint8_t *buf, size_t len, uint32_t *out_prog_mask, int32_t *out_gpc_idx, int32_t *out_gpc_min_khz, int32_t *out_gpc_max_khz, int32_t *out_mem_idx, int32_t *out_mem_min_khz, int32_t *out_mem_max_khz);
extern int gcl_nvml_rs_decode_therm_channel_temp(const uint8_t *buf, size_t len, uint8_t ch, uint32_t *out_temp_c);
extern int gcl_nvml_rs_decode_vf_offset_khz(const uint8_t *buf, size_t len, int32_t dom_idx, int32_t *out_khz);
extern int gcl_nvml_rs_encode_vf_offset_khz(uint8_t *buf, size_t len, int32_t dom_idx, int32_t min_khz, int32_t max_khz, int32_t target_khz);
extern int gcl_nvml_rs_format_uuid(const uint8_t *raw16, uint8_t *out_buf, size_t out_len);
extern int gcl_nvml_rs_uuid_eq_ci(const uint8_t *a, size_t a_max, const uint8_t *b, size_t b_max);
extern int gcl_nvml_rs_format_pci_bus_ids(uint32_t dom, uint32_t bus, uint32_t dev, uint32_t func, uint8_t *out_legacy, size_t legacy_cap, uint8_t *out_v3, size_t v3_cap);
extern uint32_t gcl_nvml_rs_parse_pci_instance_subsys(const wchar_t *wide_id, size_t max_wchars, uint32_t expected_did);
extern int gcl_nvml_rs_decode_perf_util_v2(const uint8_t *buf, size_t len, uint32_t *out_gpu, uint32_t *out_mem);
extern void gcl_nvml_rs_decode_clk_info_v2(const uint8_t *buf, size_t len, uint32_t *out_gpc_mhz, uint32_t *out_mem_mhz);
static unsigned int rm_popcount(uint32_t x) { return gcl_nvml_rs_popcount(x); }
static int rm_bit_nth(uint32_t mask, unsigned int nth) { return gcl_nvml_rs_bit_nth(mask, nth); }
static int rm_call_locked(int dev, uint32_t cmd, uint32_t len, uint32_t *out_nv) {
    if (!f_rmctrl || len > sizeof(g_rm_buf)) return -1;
    uint32_t nv = 0xFFFFFFFFU;
    int rc = f_rmctrl(dev, cmd, g_rm_buf, len, &nv);
    if (out_nv) *out_nv = nv;
    if ((rc != 0 || nv != 0U) && nvml_log_on()) {
        fprintf(stderr, "[nvml] rm_call FAIL dev=%d cmd=0x%08x len=%u rc=%d nv=0x%08x\n", dev, cmd, len, rc, nv);
        fflush(stderr);
    }
    return (rc == 0 && nv == 0U) ? 0 : -1;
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
        uint32_t nv = 0;
        /* 1. Thermal channels (defer primary ctx retain so telemetry-only monitors avoid grabbing MAP_DOORBELL) */
        memset(g_rm_buf, 0, RM_SZ_THERM_CH_INFO);
        int therm_rc = rm_call_locked(idx, RM_CMD_THERM_CH_INFO, RM_SZ_THERM_CH_INFO, &nv);
        if (therm_rc != 0 && f_retain) {
            void *ctx = NULL;
            f_retain(&ctx, idx);
            memset(g_rm_buf, 0, RM_SZ_THERM_CH_INFO);
            therm_rc = rm_call_locked(idx, RM_CMD_THERM_CH_INFO, RM_SZ_THERM_CH_INFO, &nv);
        }
        if (therm_rc == 0) {
            uint32_t mask = 0; uint8_t core_ch = 0xFFU, mem_ch = 0xFFU;
            if (gcl_nvml_rs_decode_therm_ch_info(g_rm_buf, RM_SZ_THERM_CH_INFO, &mask, &core_ch, &mem_ch) == 0) {
                c->has_therm = 1; c->therm_mask = mask; c->therm_core_ch = core_ch; c->therm_mem_ch = mem_ch;
            }
        }
        /* 2. Fan coolers (0..N dynamically discovered; 0 on passive/datacenter boards) */
        memset(g_rm_buf, 0, RM_SZ_FAN_INFO);
        if (rm_call_locked(idx, RM_CMD_FAN_INFO, RM_SZ_FAN_INFO, &nv) == 0) {
            uint32_t fmask = 0, nfans = 0;
            if (gcl_nvml_rs_decode_fan_info(g_rm_buf, RM_SZ_FAN_INFO, &fmask, &nfans) == 0) {
                c->has_fan = 1; c->fan_mask = fmask; c->num_fans = nfans;
            }
        }
        /* 3. Power monitor channels */
        memset(g_rm_buf, 0, RM_SZ_PWR_MON_INFO);
        if (rm_call_locked(idx, RM_CMD_PWR_MON_INFO, RM_SZ_PWR_MON_INFO, &nv) == 0) {
            uint32_t pm = 0;
            if (gcl_nvml_rs_decode_pwr_mon_info(g_rm_buf, RM_SZ_PWR_MON_INFO, &pm) == 0) {
                c->has_pwr_mon = 1; c->pwr_mon_mask = pm;
            }
        }
        /* 4. Power policy limits (dynamic min/default/max mW matching active policy) */
        memset(g_rm_buf, 0, RM_SZ_PWR_POL_INFO);
        if (rm_call_locked(idx, RM_CMD_PWR_POL_INFO, RM_SZ_PWR_POL_INFO, &nv) == 0) {
            uint8_t p0 = g_rm_buf[0x28], p2 = g_rm_buf[0x2a];
            uint8_t pol_idx = (p0 != 0xFFU) ? 1U : ((p2 != 0xFFU) ? 8U : 0xFFU);
            if (pol_idx != 0xFFU) {
                uint8_t saved[RM_SZ_PWR_POL_INFO];
                memcpy(saved, g_rm_buf, RM_SZ_PWR_POL_INFO);
                uint32_t active_mw = 0U;
                memset(g_rm_buf, 0, RM_SZ_PWR_POL_LIM_GET);
                g_rm_buf[0] = pol_idx;
                if (rm_call_locked(idx, RM_CMD_PWR_POL_LIM_GET, RM_SZ_PWR_POL_LIM_GET, &nv) == 0) {
                    active_mw = rm_rd32(g_rm_buf, 4);
                }
                uint32_t mn = 0, df = 0, mx = 0;
                gcl_nvml_rs_decode_pwr_pol_limits(saved, RM_SZ_PWR_POL_INFO, active_mw, &mn, &df, &mx);
                c->has_pwr_pol = 1; c->pwr_pol_idx = pol_idx;
                c->pwr_min_mw = mn; c->pwr_def_mw = df; c->pwr_max_mw = mx;
            }
        }
        /* 5. Programmable clock domains & VBIOS VF offset ranges */
        c->gpc_idx = -1; c->mem_idx = -1;
        memset(g_rm_buf, 0, RM_SZ_CLK_DOM_INFO);
        if (rm_call_locked(idx, RM_CMD_CLK_DOM_INFO, RM_SZ_CLK_DOM_INFO, &nv) == 0) {
            uint32_t pm = 0;
            if (gcl_nvml_rs_decode_clk_dom_info(g_rm_buf, RM_SZ_CLK_DOM_INFO, &pm,
                    &c->gpc_idx, &c->gpc_min_khz, &c->gpc_max_khz,
                    &c->mem_idx, &c->mem_min_khz, &c->mem_max_khz) == 0) {
                c->has_clk_dom = 1; c->clk_prog_mask = pm;
            }
        }
        /* 6. Voltage rails */
        memset(g_rm_buf, 0, RM_SZ_VOLT_RAILS_INFO);
        if (rm_call_locked(idx, RM_CMD_VOLT_RAILS_INFO, RM_SZ_VOLT_RAILS_INFO, &nv) == 0) {
            uint32_t vm = 0; uint8_t ri = 0;
            if (gcl_nvml_rs_decode_volt_info(g_rm_buf, RM_SZ_VOLT_RAILS_INFO, &vm, &ri) == 0) {
                c->has_volt = 1; c->volt_mask = vm; c->volt_rail_idx = ri;
            }
        }
        c->probed = 1;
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
    if (!f_init || f_init(0) != 0) return NVML_ERROR_UNINITIALIZED;
    g_inited = 1;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlInit(void) { return nvmlInit_v2(); }
__declspec(dllexport) nvmlReturn_t nvmlInitWithFlags(unsigned int flags) { (void)flags; return nvmlInit_v2(); }
__declspec(dllexport) nvmlReturn_t nvmlShutdown(void) { g_inited = 0; return NVML_SUCCESS; }

__declspec(dllexport) const char *nvmlErrorString(nvmlReturn_t r) {
    switch (r) {
        case NVML_SUCCESS: return "Success";
        case NVML_ERROR_UNINITIALIZED: return "Uninitialized";
        case NVML_ERROR_INVALID_ARGUMENT: return "Invalid Argument";
        case NVML_ERROR_NOT_SUPPORTED: return "Not Supported";
        case NVML_ERROR_NOT_FOUND: return "Not Found";
        default: return "Unknown Error";
    }
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetCount_v2(unsigned int *count) {
    if (!count) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    int c = 0;
    if (!f_cnt || f_cnt(&c) != 0 || c < 0) return NVML_ERROR_UNINITIALIZED;
    *count = (unsigned int)c;
    return NVML_SUCCESS;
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
    if (!f_info || !f_getctx || !f_retain || !f_setctx || !f_release ||
        f_getctx(&prev) || f_retain(&target, idx)) return NVML_ERROR_UNINITIALIZED;
    int changed = prev != target;
    int failed = !target || (changed && f_setctx(target));
    if (!failed) {
        failed = f_info(&fre, &tot);
        if (changed && f_setctx(prev)) failed = 1;
    }
    if (f_release(idx)) failed = 1;
    if (failed || !tot || fre > tot) return NVML_ERROR_UNINITIALIZED;
    mem->total = tot;
    mem->free = fre;
    mem->used = tot - fre;
    return NVML_SUCCESS;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetMemoryInfo_v2(nvmlDevice_t dev, nvmlMemory_v2_t *mem) {
    if (!mem || mem->version != ((2U << 24) | sizeof(*mem))) return NVML_ERROR_INVALID_ARGUMENT;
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
    return NVML_ERROR_UNINITIALIZED;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetUUID(nvmlDevice_t dev, char *uuid, unsigned int len) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !uuid || len < 41) RET_INV(idx, len);
    ensure_cu_loaded();
    uint8_t u[16] = {0};
    if (!f_uuid) return NVML_ERROR_NOT_SUPPORTED;
    if (f_uuid(u, idx) != 0) return NVML_ERROR_INVALID_ARGUMENT;
    return gcl_nvml_rs_format_uuid(u, (uint8_t *)uuid, (size_t)len);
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
    } else return NVML_ERROR_NOT_FOUND;
    if (f_pciids) {
        uint32_t did = 0, sub = 0;
        if (f_pciids(idx, &did, &sub) == 0) {
            pci->pciDeviceId = did;
            pci->pciSubSystemId = sub;
            if (!sub) {
                unsigned dom=0, bus=0, slot=0, fn=0;
                if (!parse_bdf_tail(buf,&dom,&bus,&slot,&fn))
                    pci->pciSubSystemId=pci_subsystem(dom,bus,slot,fn,did);
            }
        }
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
    if (!f_attr) return NVML_ERROR_UNINITIALIZED;
    if (f_attr(major, 75, idx) != 0 || f_attr(minor, 76, idx) != 0) RET_INV(idx, 0);
    return NVML_SUCCESS;
}

static int rm_read_therm_ch(int idx, uint8_t ch, unsigned int *out_c) {
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->has_therm || ch >= 32 || !(c->therm_mask & (1U << ch))) return -1;
    EnterCriticalSection(&g_rm_cs);
    memset(g_rm_buf, 0, RM_SZ_THERM_CH_STATUS);
    rm_wr32(g_rm_buf, 0, 1U);
    rm_wr32(g_rm_buf, 4, c->therm_mask);
    int ok = rm_call_locked(idx, RM_CMD_THERM_CH_STATUS, RM_SZ_THERM_CH_STATUS, NULL);
    int rc = (ok == 0) ? gcl_nvml_rs_decode_therm_channel_temp(g_rm_buf, RM_SZ_THERM_CH_STATUS, ch, out_c) : -1;
    LeaveCriticalSection(&g_rm_cs);
    return rc;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetTemperature(nvmlDevice_t dev, int sensor, unsigned int *temp) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !temp) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (c && c->has_therm) {
        uint8_t ch = (sensor == 0) ? c->therm_core_ch : c->therm_mem_ch;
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
    if (!c || !c->has_volt || !f_rmctrl) return NVML_ERROR_NOT_SUPPORTED;
    uint32_t mv = 0U;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_get_core_voltage_mv(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), c->volt_mask, c->volt_rail_idx, &mv);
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
    if (c && c->has_pwr_mon) {
        EnterCriticalSection(&g_rm_cs);
        memset(g_rm_buf, 0, RM_SZ_PWR_MON_STATUS);
        rm_wr32(g_rm_buf, 0, 0xFFU);
        rm_wr32(g_rm_buf, 4, c->pwr_mon_mask);
        int ok = rm_call_locked(idx, RM_CMD_PWR_MON_STATUS, RM_SZ_PWR_MON_STATUS, NULL);
        uint32_t mw = (ok == 0) ? rm_rd32(g_rm_buf, 8) : 0U;
        LeaveCriticalSection(&g_rm_cs);
        if (ok == 0 && mw >= 1U && mw <= 2000000U) { *power = mw; return NVML_SUCCESS; }
    }
    return NVML_ERROR_NOT_SUPPORTED;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetUtilizationRates(nvmlDevice_t dev, nvmlUtilization_t *util) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !util) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (c) {
        EnterCriticalSection(&g_rm_cs);
        memset(g_rm_buf, 0, RM_SZ_PERF_UTIL_V2);
        rm_wr32(g_rm_buf, 0, 2U);
        rm_wr32(g_rm_buf, 4, 1U);
        rm_wr32(g_rm_buf, 0x14, 0x10U);
        int ok = rm_call_locked(idx, RM_CMD_PERF_UTIL_V2, RM_SZ_PERF_UTIL_V2, NULL);
        uint32_t g = 0, m = 0;
        int valid = (ok == 0 && gcl_nvml_rs_decode_perf_util_v2(g_rm_buf, RM_SZ_PERF_UTIL_V2, &g, &m) == 0);
        LeaveCriticalSection(&g_rm_cs);
        if (valid) { util->gpu = g; util->memory = m; return NVML_SUCCESS; }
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
    const char *s = (ovr && ovr[0]) ? ovr : GCL_NVML_DRIVER_VERSION;
    snprintf(ver, len, "%s", s);
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetClockInfo(nvmlDevice_t dev, int type, unsigned int *clockMHz) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !clockMHz) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (c) {
        EnterCriticalSection(&g_rm_cs);
        memset(g_rm_buf, 0, RM_SZ_CLK_INFO_V2);
        rm_wr32(g_rm_buf, 4, 2U);
        rm_wr32(g_rm_buf, 12, 0x01U);
        rm_wr32(g_rm_buf, 60, 0x10U);
        int ok = rm_call_locked(idx, RM_CMD_CLK_INFO_V2, RM_SZ_CLK_INFO_V2, NULL);
        uint32_t gpc = 0, mem = 0;
        if (ok == 0) gcl_nvml_rs_decode_clk_info_v2(g_rm_buf, RM_SZ_CLK_INFO_V2, &gpc, &mem);
        LeaveCriticalSection(&g_rm_cs);
        if ((type == 0 || type == 1 || type == 3) && gpc > 0U) { *clockMHz = gpc; return NVML_SUCCESS; }
        if (type == 2 && mem > 0U) { *clockMHz = mem; return NVML_SUCCESS; }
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
    if (!c || !c->has_pwr_pol) return NVML_ERROR_NOT_SUPPORTED;
    EnterCriticalSection(&g_rm_cs);
    memset(g_rm_buf, 0, RM_SZ_PWR_POL_LIM_GET);
    g_rm_buf[0] = c->pwr_pol_idx;
    int ok = rm_call_locked(idx, RM_CMD_PWR_POL_LIM_GET, RM_SZ_PWR_POL_LIM_GET, NULL);
    uint32_t mw = (ok == 0) ? rm_rd32(g_rm_buf, 4) : 0U;
    LeaveCriticalSection(&g_rm_cs);
    if (ok == 0 && mw > 0U) { *limit = mw; return NVML_SUCCESS; }
    return NVML_ERROR_NOT_SUPPORTED;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPowerManagementDefaultLimit(nvmlDevice_t dev, unsigned int *limit) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !limit) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->has_pwr_pol || !c->pwr_def_mw) return NVML_ERROR_NOT_SUPPORTED;
    *limit = c->pwr_def_mw;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetEnforcedPowerLimit(nvmlDevice_t dev, unsigned int *limit) {
    return nvmlDeviceGetPowerManagementLimit(dev, limit);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPowerManagementLimitConstraints(nvmlDevice_t dev, unsigned int *minLimit, unsigned int *maxLimit) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !minLimit || !maxLimit) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->has_pwr_pol || !c->pwr_max_mw) return NVML_ERROR_NOT_SUPPORTED;
    *minLimit = c->pwr_min_mw;
    *maxLimit = c->pwr_max_mw;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetCurrentClocksThrottleReasons(nvmlDevice_t dev, unsigned long long *reasons) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !reasons) return NVML_ERROR_INVALID_ARGUMENT;
    *reasons = 0ULL;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetCurrentClocksEventReasons(nvmlDevice_t dev, unsigned long long *reasons) {
    return nvmlDeviceGetCurrentClocksThrottleReasons(dev, reasons);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetSupportedClocksThrottleReasons(nvmlDevice_t dev, unsigned long long *reasons) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !reasons) return NVML_ERROR_INVALID_ARGUMENT;
    *reasons = 0x1FFULL;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetSupportedClocksEventReasons(nvmlDevice_t dev, unsigned long long *reasons) {
    return nvmlDeviceGetSupportedClocksThrottleReasons(dev, reasons);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetFanSpeed_v2(nvmlDevice_t dev, unsigned int fan, unsigned int *speed) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !speed) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (c && c->has_fan) {
        if (c->num_fans == 0U || fan >= c->num_fans) return (c->num_fans == 0U) ? NVML_ERROR_NOT_SUPPORTED : NVML_ERROR_INVALID_ARGUMENT;
        int slot = rm_bit_nth(c->fan_mask, fan);
        if (slot < 0) return NVML_ERROR_NOT_SUPPORTED;
        EnterCriticalSection(&g_rm_cs);
        memset(g_rm_buf, 0, RM_SZ_FAN_STATUS);
        rm_wr32(g_rm_buf, 4, c->fan_mask);
        int ok = rm_call_locked(idx, RM_CMD_FAN_STATUS, RM_SZ_FAN_STATUS, NULL);
        uint32_t lvl = (ok == 0) ? rm_rd32(g_rm_buf, 8U + (size_t)slot * 0x30U + 0x10U) : 0U;
        LeaveCriticalSection(&g_rm_cs);
        if (ok == 0) {
            unsigned int pct = (lvl * 100U + 32768U) / 65536U;
            if (pct > 100U) pct = 100U;
            *speed = pct;
            return NVML_SUCCESS;
        }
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
    if (!c || !c->has_fan || !f_rmctrl) return NVML_ERROR_NOT_SUPPORTED;
    /* nvmlFanSpeedInfo_t: { u32 version; u32 fan; u32 speed; } */
    uint32_t *p = (uint32_t *)fanSpeed;
    uint32_t rpm = 0U;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_get_fan_rpm(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), c->fan_mask, p[1], &rpm);
    LeaveCriticalSection(&g_rm_cs);
    if (r == NVML_SUCCESS) p[2] = rpm;
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetFanControlPolicy_v2(nvmlDevice_t dev, unsigned int fan, unsigned int *policy) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !policy) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->has_fan || !f_rmctrl) return NVML_ERROR_NOT_SUPPORTED;
    uint32_t pol = 0U;
    EnterCriticalSection(&g_rm_cs);
    int r = gcl_nvml_rs_get_fan_policy(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), c->fan_mask, fan, &pol);
    LeaveCriticalSection(&g_rm_cs);
    if (r == NVML_SUCCESS) *policy = pol;
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetNumFans(nvmlDevice_t dev, unsigned int *numFans) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !numFans) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->has_fan) return NVML_ERROR_NOT_SUPPORTED;
    *numFans = c->num_fans;
    return NVML_SUCCESS;
}
static nvmlReturn_t rm_get_vf_offset_khz(int idx, int dom_idx, uint32_t prog_mask, int32_t *out_khz) {
    if (dom_idx < 0) return NVML_ERROR_NOT_SUPPORTED;
    EnterCriticalSection(&g_rm_cs);
    memset(g_rm_buf, 0, RM_SZ_CLK_DOM_CTRL);
    rm_wr32(g_rm_buf, 4, prog_mask);
    int ok = rm_call_locked(idx, RM_CMD_CLK_DOM_GET_CTRL, RM_SZ_CLK_DOM_CTRL, NULL);
    nvmlReturn_t rc = (ok == 0) ? (nvmlReturn_t)gcl_nvml_rs_decode_vf_offset_khz(g_rm_buf, RM_SZ_CLK_DOM_CTRL, dom_idx, out_khz) : NVML_ERROR_NOT_SUPPORTED;
    LeaveCriticalSection(&g_rm_cs);
    return rc;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetGpcClkVfOffset(nvmlDevice_t dev, int *offset) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !offset) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    int32_t khz = 0;
    if (!c || !c->has_clk_dom) return NVML_ERROR_NOT_SUPPORTED;
    nvmlReturn_t r = rm_get_vf_offset_khz(idx, c->gpc_idx, c->clk_prog_mask, &khz);
    if (r == NVML_SUCCESS) *offset = khz / 1000;
    return r;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetMemClkVfOffset(nvmlDevice_t dev, int *offset) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !offset) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    int32_t khz = 0;
    if (!c || !c->has_clk_dom) return NVML_ERROR_NOT_SUPPORTED;
    nvmlReturn_t r = rm_get_vf_offset_khz(idx, c->mem_idx, c->clk_prog_mask, &khz);
    if (r == NVML_SUCCESS) *offset = khz / 500; /* effective MHz = 2x real MCLK */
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
    for (int i = 0; i < valuesCount; i++) {
        values[i].timestamp = 0;
        values[i].latencyUsec = 0;
        values[i].valueType = 1; /* NVML_VALUE_TYPE_UNSIGNED_INT */
        values[i].value = 0ULL;
        values[i].nvmlReturn = NVML_ERROR_NOT_SUPPORTED;
        if (values[i].fieldId == 82U /* NVML_FI_DEV_MEMORY_TEMP */ && c && c->has_therm && c->therm_mem_ch != 0xFFU) {
            unsigned int tc = 0;
            if (rm_read_therm_ch(idx, c->therm_mem_ch, &tc) == 0) {
                values[i].value = (unsigned long long)tc;
                values[i].nvmlReturn = NVML_SUCCESS;
            }
        } else if (values[i].fieldId == 186U /* NVML_FI_DEV_POWER_INSTANT */) {
            unsigned int mw = 0;
            if (nvmlDeviceGetPowerUsage(dev, &mw) == NVML_SUCCESS) {
                values[i].value = (unsigned long long)mw;
                values[i].nvmlReturn = NVML_SUCCESS;
            }
        }
    }
    return NVML_SUCCESS;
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
    if (!c || !c->has_clk_dom || c->gpc_idx < 0) return NVML_ERROR_NOT_SUPPORTED;
    *minOffset = c->gpc_min_khz / 1000;
    *maxOffset = c->gpc_max_khz / 1000;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetMemClkMinMaxVfOffset(nvmlDevice_t dev, int *minOffset, int *maxOffset) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !minOffset || !maxOffset) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->has_clk_dom || c->mem_idx < 0) return NVML_ERROR_NOT_SUPPORTED;
    *minOffset = c->mem_min_khz / 500;
    *maxOffset = c->mem_max_khz / 500;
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
    if (!c || !c->has_pwr_pol) return NVML_ERROR_NOT_SUPPORTED;
    if (c->pwr_max_mw > 0U && (limit < c->pwr_min_mw || limit > c->pwr_max_mw)) return NVML_ERROR_INVALID_ARGUMENT;
    EnterCriticalSection(&g_rm_cs);
    memset(g_rm_buf, 0, RM_SZ_PWR_POL_LIM_SET);
    g_rm_buf[0] = c->pwr_pol_idx;
    g_rm_buf[1] = 1U;
    rm_wr32(g_rm_buf, 4, limit);
    int ok = rm_call_locked(idx, RM_CMD_PWR_POL_LIM_SET, RM_SZ_PWR_POL_LIM_SET, NULL);
    LeaveCriticalSection(&g_rm_cs);
    if (nvml_log_on()) { fprintf(stderr, "[nvml] SetPowerManagementLimit(dev=%d, %u) -> ok=%d\n", idx, limit, ok); fflush(stderr); }
    return (ok == 0) ? NVML_SUCCESS : NVML_ERROR_NOT_SUPPORTED;
}
static nvmlReturn_t rm_fan_apply(int idx, unsigned int fan, int set_manual, int set_speed, unsigned int speed) {
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->has_fan || c->num_fans == 0U) return NVML_ERROR_NOT_SUPPORTED;
    if (fan >= c->num_fans) return NVML_ERROR_INVALID_ARGUMENT;
    int slot = rm_bit_nth(c->fan_mask, fan);
    if (slot < 0) return NVML_ERROR_NOT_SUPPORTED;
    EnterCriticalSection(&g_rm_cs);
    uint32_t min_fxp = 0U, max_fxp = 65536U;
    if (set_speed) {
        memset(g_rm_buf, 0, RM_SZ_FAN_STATUS);
        rm_wr32(g_rm_buf, 4, c->fan_mask);
        if (rm_call_locked(idx, RM_CMD_FAN_STATUS, RM_SZ_FAN_STATUS, NULL) == 0) {
            size_t se = 8U + (size_t)slot * 0x30U;
            uint32_t mn = rm_rd32(g_rm_buf, se + 0x08U);
            uint32_t mx = rm_rd32(g_rm_buf, se + 0x0cU);
            if (mx > mn && mx <= 65536U) { min_fxp = mn; max_fxp = mx; }
        }
    }
    memset(g_rm_buf, 0, RM_SZ_FAN_CTRL);
    rm_wr32(g_rm_buf, 4, c->fan_mask);
    int ok = rm_call_locked(idx, RM_CMD_FAN_GET_CTRL, RM_SZ_FAN_CTRL, NULL);
    if (ok == 0) {
        if (!c->has_fan_saved) { memcpy(c->fan_saved_ctrl, g_rm_buf, RM_SZ_FAN_CTRL); c->has_fan_saved = 1; }
        size_t e = 8U + (size_t)slot * 0x38U;
        const uint8_t *sv = c->has_fan_saved ? (c->fan_saved_ctrl + e) : NULL;
        if (gcl_nvml_rs_encode_fan_ctrl_cal(g_rm_buf, RM_SZ_FAN_CTRL, (uint32_t)slot, set_manual, set_speed, speed, sv, sv ? 0x38U : 0U, min_fxp, max_fxp) == NVML_SUCCESS) {
            ok = rm_call_locked(idx, RM_CMD_FAN_SET_CTRL, RM_SZ_FAN_CTRL, NULL);
        } else {
            ok = -1;
        }
    }
    LeaveCriticalSection(&g_rm_cs);
    return (ok == 0) ? NVML_SUCCESS : NVML_ERROR_NOT_SUPPORTED;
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
static nvmlReturn_t rm_set_vf_offset_khz(int idx, int dom_idx, uint32_t prog_mask, int32_t min_khz, int32_t max_khz, int32_t target_khz) {
    if (dom_idx < 0) return NVML_ERROR_NOT_SUPPORTED;
    if (target_khz < min_khz || target_khz > max_khz) return NVML_ERROR_INVALID_ARGUMENT;
    EnterCriticalSection(&g_rm_cs);
    memset(g_rm_buf, 0, RM_SZ_CLK_DOM_CTRL);
    rm_wr32(g_rm_buf, 4, prog_mask);
    int ok = rm_call_locked(idx, RM_CMD_CLK_DOM_GET_CTRL, RM_SZ_CLK_DOM_CTRL, NULL);
    if (ok == 0 && gcl_nvml_rs_encode_vf_offset_khz(g_rm_buf, RM_SZ_CLK_DOM_CTRL, dom_idx, min_khz, max_khz, target_khz) == NVML_SUCCESS) {
        ok = rm_call_locked(idx, RM_CMD_CLK_DOM_SET_CTRL, RM_SZ_CLK_DOM_CTRL, NULL);
    } else {
        ok = -1;
    }
    LeaveCriticalSection(&g_rm_cs);
    return (ok == 0) ? NVML_SUCCESS : NVML_ERROR_NOT_SUPPORTED;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetGpcClkVfOffset(nvmlDevice_t dev, int offset) {
    int idx = dev_from_handle(dev);
    if (idx < 0) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->has_clk_dom) return NVML_ERROR_NOT_SUPPORTED;
    int64_t khz = (int64_t)offset * 1000LL;
    if (khz < (int64_t)c->gpc_min_khz || khz > (int64_t)c->gpc_max_khz) return NVML_ERROR_INVALID_ARGUMENT;
    return rm_set_vf_offset_khz(idx, c->gpc_idx, c->clk_prog_mask, c->gpc_min_khz, c->gpc_max_khz, (int32_t)khz);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetMemClkVfOffset(nvmlDevice_t dev, int offset) {
    int idx = dev_from_handle(dev);
    if (idx < 0) return NVML_ERROR_INVALID_ARGUMENT;
    gcl_nvml_caps *c = nvml_get_caps(idx);
    if (!c || !c->has_clk_dom) return NVML_ERROR_NOT_SUPPORTED;
    int64_t khz = (int64_t)offset * 500LL;
    if (khz < (int64_t)c->mem_min_khz || khz > (int64_t)c->mem_max_khz) return NVML_ERROR_INVALID_ARGUMENT;
    nvmlReturn_t r = rm_set_vf_offset_khz(idx, c->mem_idx, c->clk_prog_mask, c->mem_min_khz, c->mem_max_khz, (int32_t)khz);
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
    if (!c || !c->has_clk_dom) return NVML_ERROR_NOT_SUPPORTED;
    gcl_nvml_clock_offset_t *o = (gcl_nvml_clock_offset_t *)info;
    int32_t khz = 0;
    if (o->type == 0 || o->type == 1) {
        if (c->gpc_idx < 0) return NVML_ERROR_NOT_SUPPORTED;
        nvmlReturn_t r = rm_get_vf_offset_khz(idx, c->gpc_idx, c->clk_prog_mask, &khz);
        if (r != NVML_SUCCESS) return r;
        o->clockOffsetMHz = khz / 1000;
        o->minClockOffsetMHz = c->gpc_min_khz / 1000;
        o->maxClockOffsetMHz = c->gpc_max_khz / 1000;
        return NVML_SUCCESS;
    }
    if (o->type == 2) {
        if (c->mem_idx < 0) return NVML_ERROR_NOT_SUPPORTED;
        nvmlReturn_t r = rm_get_vf_offset_khz(idx, c->mem_idx, c->clk_prog_mask, &khz);
        if (r != NVML_SUCCESS) return r;
        o->clockOffsetMHz = khz / 500;
        o->minClockOffsetMHz = c->mem_min_khz / 500;
        o->maxClockOffsetMHz = c->mem_max_khz / 500;
        return NVML_SUCCESS;
    }
    return NVML_ERROR_NOT_SUPPORTED;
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
            if (c && c->has_fan) {
                int r = gcl_nvml_rs_rigel_fan_slot8(idx, c->num_fans, a1, a2, a3, rs_set_fan_cb);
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
            if (c && c->has_fan) {
                r = gcl_nvml_rs_rigel_fan_slot9(idx, c->num_fans, rs_set_fan_cb);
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
                int r = gcl_nvml_rs_rigel_rm_slot32(idx, rs_rm_cb, g_rm_buf, (uint32_t)sizeof(g_rm_buf), rm_cmd, (uint8_t *)(uintptr_t)a2, (uint32_t)a3, c->therm_mask);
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
    if (is_speed) {
        if (strncmp(line, "2.5", 3) == 0) { *out_val = 1U; return 0; }
        unsigned long gts = strtoul(line, NULL, 10);
        if (gts == 5UL)  { *out_val = 2U; return 0; }
        if (gts == 8UL)  { *out_val = 3U; return 0; }
        if (gts == 16UL) { *out_val = 4U; return 0; }
        if (gts == 32UL) { *out_val = 5U; return 0; }
        if (gts == 64UL) { *out_val = 6U; return 0; }
        return -1;
    } else {
        unsigned long w = strtoul(line, NULL, 10);
        if (w == 0UL || w > 64UL) return -1;
        *out_val = (uint32_t)w;
        return 0;
    }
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
        if (nvml_query_sysfs_pcie(idx, "current_link_speed", 1, &gen) != 0 || gen == 0U)
            return NVML_ERROR_NOT_SUPPORTED;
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
        if (nvml_query_sysfs_pcie(idx, "current_link_width", 0, &width) != 0 || width == 0U)
            return NVML_ERROR_NOT_SUPPORTED;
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
    if (max_gen == 0U) return NVML_ERROR_NOT_SUPPORTED;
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
    if (max_width == 0U) return NVML_ERROR_NOT_SUPPORTED;
    *maxLinkWidth = max_width;
    return NVML_SUCCESS;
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
    int d1 = dev_from_handle(dev1), d2 = dev_from_handle(dev2);
    if (d1 < 0 || d2 < 0 || !pathInfo) return NVML_ERROR_INVALID_ARGUMENT;
    *pathInfo = (d1 == d2) ? 0 /* INTERNAL */ : 20 /* PHB/PCIE */;
    return NVML_SUCCESS;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetP2PStatus(nvmlDevice_t dev1, nvmlDevice_t dev2, int p2pIndex, int *p2pStatus) {
    int a = dev_from_handle(dev1), b = dev_from_handle(dev2);
    if (a < 0 || b < 0 || !p2pStatus || p2pIndex < 0 || p2pIndex > 4)
        return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    int can = 0;
    if (!f_peer || f_peer(&can,a,b)) return NVML_ERROR_NOT_SUPPORTED;
    /* Copying through host storage gives no peer access to device pointers. */
    if (p2pIndex <= 1) *p2pStatus = can ? 0 : 2;
    else *p2pStatus = 5; /* NVML_P2P_STATUS_NOT_SUPPORTED */
    return NVML_SUCCESS;
}