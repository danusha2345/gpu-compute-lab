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
    while (*s == ' ' || *s == '\t') s++;
    unsigned int d = 0, b = 0, dv = 0, fn = 0;
    if (sscanf(s, "%x:%x:%x.%x", &d, &b, &dv, &fn) == 4) {
        *dom = d; *bus = b; *devfn_d = dv; *devfn_f = fn; return 0;
    }
    if (sscanf(s, "%x:%x:%x", &d, &b, &dv) == 3) {
        *dom = d; *bus = b; *devfn_d = dv; *devfn_f = 0; return 0;
    }
    if (sscanf(s, "%x:%x.%x", &b, &dv, &fn) == 3) {
        *dom = 0; *bus = b; *devfn_d = dv; *devfn_f = fn; return 0;
    }
    if (sscanf(s, "%x:%x", &b, &dv) == 2) {
        *dom = 0; *bus = b; *devfn_d = dv; *devfn_f = 0; return 0;
    }
    return -1;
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
    snprintf(uuid, len, "GPU-%02x%02x%02x%02x-%02x%02x-%02x%02x-%02x%02x-%02x%02x%02x%02x%02x%02x",
             u[0],u[1],u[2],u[3],u[4],u[5],u[6],u[7],u[8],u[9],u[10],u[11],u[12],u[13],u[14],u[15]);
    return NVML_SUCCESS;
}

__declspec(dllexport) nvmlReturn_t nvmlDeviceGetHandleByUUID(const char *uuid, nvmlDevice_t *dev) {
    if (!uuid || !*uuid || !dev) return NVML_ERROR_INVALID_ARGUMENT;
    unsigned int count = 0;
    nvmlReturn_t rc = nvmlDeviceGetCount_v2(&count);
    if (rc != NVML_SUCCESS) return rc;
    for (unsigned int i = 0; i < count; ++i) {
        nvmlDevice_t candidate = (nvmlDevice_t)(uintptr_t)(i + 1);
        char id[41];
        rc = nvmlDeviceGetUUID(candidate, id, sizeof(id));
        if (rc != NVML_SUCCESS) return rc;
        if (_stricmp(id, uuid) == 0) {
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
        unsigned ven=0,device=0,sub=0;
        if (swscanf_s(id,L"PCI\\VEN_%4x&DEV_%4x&SUBSYS_%8x",&ven,&device,&sub)==3 &&
            ((device<<16)|ven)==did) {result=sub;break;}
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
        snprintf(pci->busIdLegacy, sizeof(pci->busIdLegacy), "%04X:%02X:%02X.%X", d, b, dv, fn);
        snprintf(pci->busId, sizeof(pci->busId), "%08X:%02X:%02X.%X", d, b, dv, fn);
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
    return NVML_ERROR_NOT_SUPPORTED;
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
    return NVML_ERROR_NOT_SUPPORTED;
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
    /* The current KMDF telemetry slot contains a load-based estimate,
       not a board power measurement. Do not expose it as sensor data. */
    return NVML_ERROR_NOT_SUPPORTED;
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
    snprintf(ver, len, "590.00");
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
    return NVML_ERROR_NOT_SUPPORTED;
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
    return NVML_ERROR_NOT_SUPPORTED;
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
    *ver = 13050;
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
    for (int i = 0; i < valuesCount; i++) {
        values[i].timestamp = 0;
        values[i].latencyUsec = 0;
        values[i].valueType = 1; /* NVML_VALUE_TYPE_UNSIGNED_INT */
        values[i].value = 0ULL;
        values[i].nvmlReturn = NVML_ERROR_NOT_SUPPORTED;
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
    *minOffset = 0; *maxOffset = 0;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceGetMemClkMinMaxVfOffset(nvmlDevice_t dev, int *minOffset, int *maxOffset) {
    int idx = dev_from_handle(dev);
    if (idx < 0 || !minOffset || !maxOffset) return NVML_ERROR_INVALID_ARGUMENT;
    *minOffset = 0; *maxOffset = 0;
    return NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetPersistenceMode(nvmlDevice_t dev, int mode) {
    (void)mode;
    return dev_from_handle(dev) < 0 ? NVML_ERROR_INVALID_ARGUMENT : NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceResetGpuLockedClocks(nvmlDevice_t dev) {
    return dev_from_handle(dev) < 0 ? NVML_ERROR_INVALID_ARGUMENT : NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceResetMemoryLockedClocks(nvmlDevice_t dev) {
    return dev_from_handle(dev) < 0 ? NVML_ERROR_INVALID_ARGUMENT : NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetGpuLockedClocks(nvmlDevice_t dev, unsigned int minGpuClockMHz, unsigned int maxGpuClockMHz) {
    (void)minGpuClockMHz; (void)maxGpuClockMHz;
    return dev_from_handle(dev) < 0 ? NVML_ERROR_INVALID_ARGUMENT : NVML_ERROR_NOT_SUPPORTED;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetMemoryLockedClocks(nvmlDevice_t dev, unsigned int minMemClockMHz, unsigned int maxMemClockMHz) {
    (void)minMemClockMHz; (void)maxMemClockMHz;
    return dev_from_handle(dev) < 0 ? NVML_ERROR_INVALID_ARGUMENT : NVML_ERROR_NOT_SUPPORTED;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetPowerManagementLimit(nvmlDevice_t dev, unsigned int limit) {
    (void)limit;
    return dev_from_handle(dev) < 0 ? NVML_ERROR_INVALID_ARGUMENT : NVML_ERROR_NOT_SUPPORTED;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetFanControlPolicy(nvmlDevice_t dev, unsigned int fan, unsigned int policy) {
    (void)fan; (void)policy;
    return dev_from_handle(dev) < 0 ? NVML_ERROR_INVALID_ARGUMENT : NVML_ERROR_NOT_SUPPORTED;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetFanSpeed_v2(nvmlDevice_t dev, unsigned int fan, unsigned int speed) {
    (void)fan; (void)speed;
    return dev_from_handle(dev) < 0 ? NVML_ERROR_INVALID_ARGUMENT : NVML_ERROR_NOT_SUPPORTED;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetDefaultFanSpeed_v2(nvmlDevice_t dev, unsigned int fan) {
    (void)fan;
    return dev_from_handle(dev) < 0 ? NVML_ERROR_INVALID_ARGUMENT : NVML_SUCCESS;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetGpcClkVfOffset(nvmlDevice_t dev, int offset) {
    (void)offset;
    return dev_from_handle(dev) < 0 ? NVML_ERROR_INVALID_ARGUMENT : NVML_ERROR_NOT_SUPPORTED;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetMemClkVfOffset(nvmlDevice_t dev, int offset) {
    (void)offset;
    return dev_from_handle(dev) < 0 ? NVML_ERROR_INVALID_ARGUMENT : NVML_ERROR_NOT_SUPPORTED;
}
__declspec(dllexport) nvmlReturn_t nvmlDeviceSetClockOffsets(nvmlDevice_t dev, void *info) {
    (void)info;
    return dev_from_handle(dev) < 0 ? NVML_ERROR_INVALID_ARGUMENT : NVML_ERROR_NOT_SUPPORTED;
}
static nvmlReturn_t nvml_et_stub_generic(int slot) {
    if (nvml_log_on()) {
        fprintf(stderr, "[nvml] et_slot[%d] called -> NOT_SUPPORTED\n", slot);
        fflush(stderr);
    }
    return NVML_ERROR_NOT_SUPPORTED;
}
#define ET_DEF(n) static nvmlReturn_t nvml_et_s##n(void) { return nvml_et_stub_generic(n); }
#define ET_DEF10(p) ET_DEF(p##0) ET_DEF(p##1) ET_DEF(p##2) ET_DEF(p##3) ET_DEF(p##4) ET_DEF(p##5) ET_DEF(p##6) ET_DEF(p##7) ET_DEF(p##8) ET_DEF(p##9)
static nvmlReturn_t nvml_et_s0(void) { return nvml_et_stub_generic(0); }
static nvmlReturn_t nvml_et_s1(void) { return nvml_et_stub_generic(1); }
static nvmlReturn_t nvml_et_s2(void) { return nvml_et_stub_generic(2); }
static nvmlReturn_t nvml_et_s3(void) { return nvml_et_stub_generic(3); }
static nvmlReturn_t nvml_et_s4(void) { return nvml_et_stub_generic(4); }
static nvmlReturn_t nvml_et_s5(void) { return nvml_et_stub_generic(5); }
static nvmlReturn_t nvml_et_s6(void) { return nvml_et_stub_generic(6); }
static nvmlReturn_t nvml_et_s7(void) { return nvml_et_stub_generic(7); }
static nvmlReturn_t nvml_et_s8(void) { return nvml_et_stub_generic(8); }
static nvmlReturn_t nvml_et_s9(void) { return nvml_et_stub_generic(9); }
ET_DEF10(1) ET_DEF10(2) ET_DEF10(3) ET_DEF10(4) ET_DEF10(5) ET_DEF10(6) ET_DEF10(7) ET_DEF10(8) ET_DEF10(9)
static nvmlReturn_t nvml_et_def(void) { return nvml_et_stub_generic(-1); }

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