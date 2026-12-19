#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>

#define NVML_SUCCESS 0
#define NVML_ERROR_UNINITIALIZED 1
#define NVML_ERROR_INVALID_ARGUMENT 2
#define NVML_ERROR_NOT_SUPPORTED 3
#define NVML_ERROR_NOT_FOUND 6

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
static pfn_cuCtxSetCurrent f_setctx;
static pfn_cuCtxGetCurrent f_getctx;
static pfn_gclQueryTelemetry f_telem;

static void ensure_cu_loaded(void) {
    if (f_init) return;
    HMODULE h = GetModuleHandleA("nvcuda.dll");
    if (!h) h = LoadLibraryA("nvcuda.dll");
    if (!h) return;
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
}

static int dev_from_handle(nvmlDevice_t d) {
    uintptr_t v = (uintptr_t)d;
    return (v >= 1 && v <= 64) ? (int)(v - 1) : -1;
}

__declspec(dllexport) nvmlReturn_t nvmlInit_v2(void) {
    ensure_cu_loaded();
    if (f_init) f_init(0);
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
    if (f_cnt && f_cnt(&c) == 0) *count = (unsigned int)c;
    else *count = 0;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetCount(unsigned int *count) { return nvmlDeviceGetCount_v2(count); }

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetHandleByIndex_v2(unsigned int idx, nvmlDevice_t *dev) {
    if (!dev) return NVML_ERROR_INVALID_ARGUMENT;
    unsigned int c = 0;
    nvmlDeviceGetCount_v2(&c);
    if (idx >= c) return NVML_ERROR_INVALID_ARGUMENT;
    *dev = (nvmlDevice_t)(uintptr_t)(idx + 1);
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetHandleByIndex(unsigned int idx, nvmlDevice_t *dev) {
    return nvmlDeviceGetHandleByIndex_v2(idx, dev);
}

static int parse_bdf_tail(const char *s, unsigned int *dom, unsigned int *bus, unsigned int *devfn_d, unsigned int *devfn_f) {
    if (!s) return -1;
    unsigned int d = 0, b = 0, dv = 0, fn = 0;
    if (sscanf(s, "%x:%x:%x.%x", &d, &b, &dv, &fn) == 4) {
        *dom = d; *bus = b; *devfn_d = dv; *devfn_f = fn; return 0;
    }
    if (sscanf(s, "%x:%x.%x", &b, &dv, &fn) == 3) {
        *dom = 0; *bus = b; *devfn_d = dv; *devfn_f = fn; return 0;
    }
    return -1;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetHandleByPciBusId_v2(const char *pciBusId, nvmlDevice_t *dev) {
    if (!pciBusId || !dev) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    unsigned int c = 0;
    nvmlDeviceGetCount_v2(&c);
    unsigned int td = 0, tb = 0, tv = 0, tf = 0;
    if (parse_bdf_tail(pciBusId, &td, &tb, &tv, &tf) != 0) return NVML_ERROR_INVALID_ARGUMENT;
    for (unsigned int i = 0; i < c; i++) {
        char buf[64] = {0};
        if (f_pci && f_pci(buf, sizeof(buf), (int)i) == 0) {
            unsigned int cd = 0, cb = 0, cv = 0, cf = 0;
            if (parse_bdf_tail(buf, &cd, &cb, &cv, &cf) == 0 && cb == tb && cv == tv && cf == tf) {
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
    void *prev = NULL;
    if (f_getctx) f_getctx(&prev);
    if (!prev && f_retain && f_setctx) {
        void *ctx = NULL;
        if (f_retain(&ctx, idx) == 0 && ctx) f_setctx(ctx);
    }
    if (f_info && f_info(&fre, &tot) == 0 && tot > 0) {
        mem->total = (unsigned long long)tot;
        mem->free  = (unsigned long long)fre;
        mem->used  = (unsigned long long)(tot >= fre ? (tot - fre) : 0);
        return NVML_SUCCESS;
    }
    if (f_tot && f_tot(&tot, idx) == 0) {
        mem->total = (unsigned long long)tot;
        mem->free  = (unsigned long long)tot;
        mem->used  = 0ULL;
        return NVML_SUCCESS;
    }
    return NVML_ERROR_UNINITIALIZED;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetMemoryInfo_v2(nvmlDevice_t dev, nvmlMemory_v2_t *mem) {
    if (!mem) return NVML_ERROR_INVALID_ARGUMENT;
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
    if (idx < 0 || !name || !len) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    if (f_name && f_name(name, (int)len, idx) == 0) return NVML_SUCCESS;
    return NVML_ERROR_UNINITIALIZED;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetUUID(nvmlDevice_t dev, char *uuid, unsigned int len) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !uuid || len < 41) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    uint8_t u[16] = {0};
    if (f_uuid) f_uuid(u, idx);
    snprintf(uuid, len, "GPU-%02x%02x%02x%02x-%02x%02x-%02x%02x-%02x%02x-%02x%02x%02x%02x%02x%02x",
             u[0],u[1],u[2],u[3],u[4],u[5],u[6],u[7],u[8],u[9],u[10],u[11],u[12],u[13],u[14],u[15]);
    return NVML_SUCCESS;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPciInfo_v3(nvmlDevice_t dev, nvmlPciInfo_t *pci) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !pci) return NVML_ERROR_INVALID_ARGUMENT;
    memset(pci, 0, sizeof(*pci));
    ensure_cu_loaded();
    char buf[64] = {0};
    if (f_pci && f_pci(buf, sizeof(buf), idx) == 0) {
        unsigned int d = 0, b = 0, dv = 0, fn = 0;
        parse_bdf_tail(buf, &d, &b, &dv, &fn);
        pci->domain = d; pci->bus = b; pci->device = dv;
        snprintf(pci->busIdLegacy, sizeof(pci->busIdLegacy), "%04X:%02X:%02X.%X", d, b, dv, fn);
        snprintf(pci->busId, sizeof(pci->busId), "%08X:%02X:%02X.%X", d, b, dv, fn);
    }
    return NVML_SUCCESS;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetCudaComputeCapability(nvmlDevice_t dev, int *major, int *minor) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !major || !minor) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    if (f_attr) { f_attr(major, 75, idx); f_attr(minor, 76, idx); return NVML_SUCCESS; }
    *major = 8; *minor = 6;
    return NVML_SUCCESS;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetTemperature(nvmlDevice_t dev, int sensor, unsigned int *temp) {
    int idx = dev_from_handle(dev);
    (void)sensor;
    if (idx < 0 || !temp) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    uint64_t t[6] = { 0 };
    if (f_telem && f_telem(idx, t) == 0 && (t[0] & 0xffffU) > 0U) {
        *temp = (unsigned int)(t[0] & 0xffffU);
        return NVML_SUCCESS;
    }
    *temp = 45U;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetFanSpeed(nvmlDevice_t dev, unsigned int *speed) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !speed) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    uint64_t t[6] = { 0 };
    if (f_telem && f_telem(idx, t) == 0) {
        *speed = (unsigned int)((t[0] >> 16) & 0xffffU);
        return NVML_SUCCESS;
    }
    *speed = 0U;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPerformanceState(nvmlDevice_t dev, unsigned int *pState) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !pState) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    uint64_t t[6] = { 0 };
    if (f_telem && f_telem(idx, t) == 0 && (uint32_t)(t[1] & 0xffffffffU) >= 1200U) {
        *pState = 0U;
        return NVML_SUCCESS;
    }
    *pState = 0U;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPowerUsage(nvmlDevice_t dev, unsigned int *power) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !power) return NVML_ERROR_INVALID_ARGUMENT;
    ensure_cu_loaded();
    uint64_t t[6] = { 0 };
    if (f_telem && f_telem(idx, t) == 0 && t[3] > 0ULL) {
        *power = (unsigned int)t[3];
        return NVML_SUCCESS;
    }
    *power = 120000U;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetUtilizationRates(nvmlDevice_t dev, nvmlUtilization_t *util) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !util) return NVML_ERROR_INVALID_ARGUMENT;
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
    snprintf(ver, len, "590.00-gcl6");
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetClockInfo(nvmlDevice_t dev, int type, unsigned int *clockMHz) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !clockMHz) return NVML_ERROR_INVALID_ARGUMENT;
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
    *limit = 350000U;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPowerManagementDefaultLimit(nvmlDevice_t dev, unsigned int *limit) {
    return nvmlDeviceGetPowerManagementLimit(dev, limit);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetEnforcedPowerLimit(nvmlDevice_t dev, unsigned int *limit) {
    return nvmlDeviceGetPowerManagementLimit(dev, limit);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPowerManagementLimitConstraints(nvmlDevice_t dev, unsigned int *minLimit, unsigned int *maxLimit) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !minLimit || !maxLimit) return NVML_ERROR_INVALID_ARGUMENT;
    *minLimit = 100000U;
    *maxLimit = 450000U;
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
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetFanSpeed_v2(nvmlDevice_t dev, unsigned int fan, unsigned int *speed) {
    (void)fan;
    return nvmlDeviceGetFanSpeed(dev, speed);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetNumFans(nvmlDevice_t dev, unsigned int *numFans) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !numFans) return NVML_ERROR_INVALID_ARGUMENT;
    *numFans = 2U;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetGpcClkVfOffset(nvmlDevice_t dev, int *offset) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !offset) return NVML_ERROR_INVALID_ARGUMENT;
    *offset = 0;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetMemClkVfOffset(nvmlDevice_t dev, int *offset) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !offset) return NVML_ERROR_INVALID_ARGUMENT;
    *offset = 0;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetIndex(nvmlDevice_t dev, unsigned int *index) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !index) return NVML_ERROR_INVALID_ARGUMENT;
    *index = (unsigned int)idx;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPciInfo(nvmlDevice_t dev, nvmlPciInfo_t *pci) {
    return nvmlDeviceGetPciInfo_v3(dev, pci);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetPciInfo_v2(nvmlDevice_t dev, nvmlPciInfo_t *pci) {
    return nvmlDeviceGetPciInfo_v3(dev, pci);
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetTotalEnergyConsumption(nvmlDevice_t dev, unsigned long long *energy) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !energy) return NVML_ERROR_INVALID_ARGUMENT;
    *energy = 0ULL;
    return 3 /* NVML_ERROR_NOT_SUPPORTED */;
}
__declspec(dllexport) nvmlReturn_t nvmlSystemGetCudaDriverVersion_v2(int *ver) {
    if (!ver) return NVML_ERROR_INVALID_ARGUMENT;
    *ver = 13050;
    return NVML_SUCCESS;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetTopologyCommonAncestor(nvmlDevice_t dev1, nvmlDevice_t dev2, int *pathInfo) {
    int d1 = dev_from_handle(dev1), d2 = dev_from_handle(dev2);
    if (d1 < 0 || d2 < 0 || !pathInfo) return NVML_ERROR_INVALID_ARGUMENT;
    *pathInfo = (d1 == d2) ? 0 /* INTERNAL */ : 20 /* PHB/PCIE */;
    return NVML_SUCCESS;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetP2PStatus(nvmlDevice_t dev1, nvmlDevice_t dev2, int p2pIndex, int *p2pStatus) {
    (void)p2pIndex;
    int d1 = dev_from_handle(dev1), d2 = dev_from_handle(dev2);
    if (d1 < 0 || d2 < 0 || !p2pStatus) return NVML_ERROR_INVALID_ARGUMENT;
    *p2pStatus = 0; /* NVML_P2P_STATUS_OK */
    return NVML_SUCCESS;
}