#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#define NVAPI_OK                           0
#define NVAPI_END_ENUMERATION             -7
#define NVAPI_INCOMPATIBLE_STRUCT_VERSION -9
#define NVAPI_SHORT_STRING_MAX            64
#define NVAPI_MAX_PHYSICAL_GPUS           64
#define NVAPI_MAX_LOGICAL_GPUS            64
#define NVAPI_MAX_THERMAL_SENSORS_PER_GPU  3
#define NVAPI_MAX_GPU_UTILIZATIONS         8
#define NVAPI_THERMAL_TARGET_ALL          15

#define MAKE_NVAPI_VERSION(typeName, ver) ((uint32_t)(sizeof(typeName) | ((ver) << 16)))

typedef int NvAPI_Status;
typedef uint32_t NvU32;
typedef uint64_t NvU64;
typedef void *NvPhysicalGpuHandle;
typedef void *NvLogicalGpuHandle;
typedef void *NvDisplayHandle;
typedef char NvAPI_ShortString[NVAPI_SHORT_STRING_MAX];

typedef struct {
    NvU32 version;
    NvU32 dedicatedVideoMemory;
    NvU32 availableDedicatedVideoMemory;
    NvU32 systemVideoMemory;
    NvU32 sharedSystemMemory;
} NV_DISPLAY_DRIVER_MEMORY_INFO_V1;

typedef struct {
    NvU32 version;
    NvU32 dedicatedVideoMemory;
    NvU32 availableDedicatedVideoMemory;
    NvU32 systemVideoMemory;
    NvU32 sharedSystemMemory;
    NvU32 curAvailableDedicatedVideoMemory;
} NV_DISPLAY_DRIVER_MEMORY_INFO_V2;

typedef struct {
    NvU32 version;
    NvU32 dedicatedVideoMemory;
    NvU32 availableDedicatedVideoMemory;
    NvU32 systemVideoMemory;
    NvU32 sharedSystemMemory;
    NvU32 curAvailableDedicatedVideoMemory;
    NvU32 dedicatedVideoMemoryEvictionsSize;
    NvU32 dedicatedVideoMemoryEvictionCount;
} NV_DISPLAY_DRIVER_MEMORY_INFO_V3;

typedef struct {
    NvU32 version;
    NvU32 dedicatedVideoMemory;
    NvU32 availableDedicatedVideoMemory;
    NvU32 systemVideoMemory;
    NvU32 sharedSystemMemory;
    NvU32 curAvailableDedicatedVideoMemory;
    NvU32 dedicatedVideoMemoryEvictionsSize;
    NvU32 dedicatedVideoMemoryEvictionCount;
    NvU32 dedicatedVideoMemoryPromotionsSize;
    NvU32 dedicatedVideoMemoryPromotionCount;
} NV_DISPLAY_DRIVER_MEMORY_INFO_V4;

typedef struct {
    NvU32 version;
    NvU64 dedicatedVideoMemory;
    NvU64 availableDedicatedVideoMemory;
    NvU64 systemVideoMemory;
    NvU64 sharedSystemMemory;
    NvU64 curAvailableDedicatedVideoMemory;
    NvU64 dedicatedVideoMemoryEvictionsSize;
    NvU64 dedicatedVideoMemoryEvictionCount;
    NvU64 dedicatedVideoMemoryPromotionsSize;
    NvU64 dedicatedVideoMemoryPromotionCount;
} NV_GPU_MEMORY_INFO_EX;

typedef struct {
    NvU32 version;
    NvU32 count;
    struct {
        int32_t controller;
        NvU32 defaultMinTemp;
        NvU32 defaultMaxTemp;
        NvU32 currentTemp;
        int32_t target;
    } sensor[NVAPI_MAX_THERMAL_SENSORS_PER_GPU];
} NV_GPU_THERMAL_SETTINGS_V1;

typedef struct {
    NvU32 version;
    NvU32 count;
    struct {
        int32_t controller;
        int32_t defaultMinTemp;
        int32_t defaultMaxTemp;
        int32_t currentTemp;
        int32_t target;
    } sensor[NVAPI_MAX_THERMAL_SENSORS_PER_GPU];
} NV_GPU_THERMAL_SETTINGS_V2;

typedef struct {
    NvU32 version;
    NvU32 flags;
    struct {
        NvU32 bIsPresent;
        NvU32 percentage;
    } utilization[NVAPI_MAX_GPU_UTILIZATIONS];
} NV_GPU_DYNAMIC_PSTATES_INFO_EX;

typedef void *(__cdecl *PFN_QueryInterface)(unsigned int);
typedef NvAPI_Status (__cdecl *PFN_Initialize)(void);
typedef NvAPI_Status (__cdecl *PFN_Unload)(void);
typedef NvAPI_Status (__cdecl *PFN_GetErrorMessage)(NvAPI_Status, NvAPI_ShortString);
typedef NvAPI_Status (__cdecl *PFN_GetInterfaceVersionString)(NvAPI_ShortString);
typedef NvAPI_Status (__cdecl *PFN_SYS_GetDriverAndBranchVersion)(NvU32 *, NvAPI_ShortString);
typedef NvAPI_Status (__cdecl *PFN_EnumPhysicalGPUs)(NvPhysicalGpuHandle[NVAPI_MAX_PHYSICAL_GPUS], NvU32 *);
typedef NvAPI_Status (__cdecl *PFN_EnumLogicalGPUs)(NvLogicalGpuHandle[NVAPI_MAX_LOGICAL_GPUS], NvU32 *);
typedef NvAPI_Status (__cdecl *PFN_GPU_GetFullName)(NvPhysicalGpuHandle, NvAPI_ShortString);
typedef NvAPI_Status (__cdecl *PFN_GPU_GetPCIIdentifiers)(NvPhysicalGpuHandle, NvU32 *, NvU32 *, NvU32 *, NvU32 *);
typedef NvAPI_Status (__cdecl *PFN_GPU_GetBusId)(NvPhysicalGpuHandle, NvU32 *);
typedef NvAPI_Status (__cdecl *PFN_GPU_GetBusSlotId)(NvPhysicalGpuHandle, NvU32 *);
typedef NvAPI_Status (__cdecl *PFN_GPU_GetBusType)(NvPhysicalGpuHandle, NvU32 *);
typedef NvAPI_Status (__cdecl *PFN_GPU_GetGPUType)(NvPhysicalGpuHandle, NvU32 *);
typedef NvAPI_Status (__cdecl *PFN_GPU_GetMemoryInfo)(NvPhysicalGpuHandle, void *);
typedef NvAPI_Status (__cdecl *PFN_GPU_GetMemoryInfoEx)(NvPhysicalGpuHandle, void *);
typedef NvAPI_Status (__cdecl *PFN_GPU_GetPhysicalFrameBufferSize)(NvPhysicalGpuHandle, NvU32 *);
typedef NvAPI_Status (__cdecl *PFN_GPU_GetVirtualFrameBufferSize)(NvPhysicalGpuHandle, NvU32 *);
typedef NvAPI_Status (__cdecl *PFN_GPU_GetGpuCoreCount)(NvPhysicalGpuHandle, NvU32 *);
typedef NvAPI_Status (__cdecl *PFN_EnumNvidiaDisplayHandle)(NvU32, NvDisplayHandle *);
typedef NvAPI_Status (__cdecl *PFN_GetPhysicalGPUsFromDisplay)(NvDisplayHandle, NvPhysicalGpuHandle[NVAPI_MAX_PHYSICAL_GPUS], NvU32 *);
typedef NvAPI_Status (__cdecl *PFN_GPU_GetThermalSettings)(NvPhysicalGpuHandle, NvU32, void *);
typedef NvAPI_Status (__cdecl *PFN_GPU_GetDynamicPstatesInfoEx)(NvPhysicalGpuHandle, void *);
typedef NvAPI_Status (__cdecl *PFN_GPU_GetVbiosVersionString)(NvPhysicalGpuHandle, NvAPI_ShortString);

#define CHECK(cond, msg) do { if (!(cond)) { fprintf(stderr, "FAIL: %s (line %d)\n", msg, __LINE__); return 1; } } while (0)

int main(void) {
    HMODULE lib = LoadLibraryA("nvapi64.dll");
    CHECK(lib != NULL, "LoadLibraryA(nvapi64.dll)");

    PFN_QueryInterface qi = (PFN_QueryInterface)GetProcAddress(lib, "nvapi_QueryInterface");
    CHECK(qi != NULL, "GetProcAddress(nvapi_QueryInterface)");

    CHECK(qi(0xDEAD1234U) == NULL, "unknown ID must return NULL");

    PFN_Initialize pInitialize = (PFN_Initialize)qi(0x0150E828U);
    PFN_Unload pUnload = (PFN_Unload)qi(0xD22BDD7EU);
    PFN_GetErrorMessage pGetErrorMessage = (PFN_GetErrorMessage)qi(0x6C2D048CU);
    PFN_GetInterfaceVersionString pGetIfaceVer = (PFN_GetInterfaceVersionString)qi(0x01053FA5U);
    PFN_SYS_GetDriverAndBranchVersion pGetDrvBranch = (PFN_SYS_GetDriverAndBranchVersion)qi(0x2926AAADU);
    PFN_EnumPhysicalGPUs pEnumPhys = (PFN_EnumPhysicalGPUs)qi(0xE5AC921FU);
    PFN_EnumLogicalGPUs pEnumLog = (PFN_EnumLogicalGPUs)qi(0x48B3EA59U);
    PFN_GPU_GetFullName pGetFullName = (PFN_GPU_GetFullName)qi(0xCEEE8E9FU);
    PFN_GPU_GetPCIIdentifiers pGetPciIds = (PFN_GPU_GetPCIIdentifiers)qi(0x2DDFB66EU);
    PFN_GPU_GetBusId pGetBusId = (PFN_GPU_GetBusId)qi(0x1BE0B8E5U);
    PFN_GPU_GetBusSlotId pGetBusSlotId = (PFN_GPU_GetBusSlotId)qi(0x2A0A1BBAU);
    PFN_GPU_GetBusSlotId pGetBusSlotIdLegacy = (PFN_GPU_GetBusSlotId)qi(0xE1D5D5A0U);
    PFN_GPU_GetBusType pGetBusType = (PFN_GPU_GetBusType)qi(0x1BB18724U);
    PFN_GPU_GetGPUType pGetGpuType = (PFN_GPU_GetGPUType)qi(0xC33BAEB1U);
    PFN_GPU_GetMemoryInfo pGetMemInfo = (PFN_GPU_GetMemoryInfo)qi(0x07F9B368U);
    PFN_GPU_GetMemoryInfo pGetMemInfoLegacy = (PFN_GPU_GetMemoryInfo)qi(0x0774AA98U);
    PFN_GPU_GetMemoryInfoEx pGetMemInfoEx = (PFN_GPU_GetMemoryInfoEx)qi(0xC0599498U);
    PFN_GPU_GetPhysicalFrameBufferSize pGetPhysFb = (PFN_GPU_GetPhysicalFrameBufferSize)qi(0x46FBEB03U);
    PFN_GPU_GetVirtualFrameBufferSize pGetVirtFb = (PFN_GPU_GetVirtualFrameBufferSize)qi(0x5A04B644U);
    PFN_GPU_GetGpuCoreCount pGetCoreCount = (PFN_GPU_GetGpuCoreCount)qi(0xC7026A87U);
    PFN_GPU_GetGpuCoreCount pGetCoreCountLegacy = (PFN_GPU_GetGpuCoreCount)qi(0x4B708B54U);
    PFN_EnumNvidiaDisplayHandle pEnumDisp = (PFN_EnumNvidiaDisplayHandle)qi(0x9ABDD40DU);
    PFN_GetPhysicalGPUsFromDisplay pPhysFromDisp = (PFN_GetPhysicalGPUsFromDisplay)qi(0x34EF9506U);
    PFN_GPU_GetThermalSettings pGetTherm = (PFN_GPU_GetThermalSettings)qi(0xE3640A56U);
    PFN_GPU_GetDynamicPstatesInfoEx pGetPstates = (PFN_GPU_GetDynamicPstatesInfoEx)qi(0x60DED2EDU);
    PFN_GPU_GetDynamicPstatesInfoEx pGetPstatesLegacy = (PFN_GPU_GetDynamicPstatesInfoEx)qi(0x189A1FDFU);
    PFN_GPU_GetVbiosVersionString pGetVbios = (PFN_GPU_GetVbiosVersionString)qi(0xA561FD7DU);
    PFN_GPU_GetVbiosVersionString pGetVbiosLegacy = (PFN_GPU_GetVbiosVersionString)qi(0x014B6139U);

    CHECK(pInitialize && pUnload && pGetErrorMessage && pGetIfaceVer && pGetDrvBranch, "core sys IDs resolved");
    CHECK(pEnumPhys && pEnumLog && pGetFullName && pGetPciIds && pGetBusId &&
          pGetBusSlotId && pGetBusSlotIdLegacy == pGetBusSlotId &&
          pGetBusType && pGetGpuType, "core enum/pci/bus/gpu-type IDs resolved");
    CHECK(pGetMemInfo && pGetMemInfoLegacy == pGetMemInfo && pGetMemInfoEx && pGetPhysFb && pGetVirtFb &&
          pGetCoreCount && pGetCoreCountLegacy == pGetCoreCount && pEnumDisp && pPhysFromDisp,
          "core mem/fb/disp IDs resolved");
    CHECK(pGetTherm && pGetPstates && pGetPstatesLegacy == pGetPstates &&
          pGetVbios && pGetVbiosLegacy == pGetVbios, "core therm/pstates/vbios IDs resolved");

    CHECK(pInitialize() == NVAPI_OK, "NvAPI_Initialize");

    NvAPI_ShortString errStr = {0};
    CHECK(pGetErrorMessage(NVAPI_OK, errStr) == NVAPI_OK && strcmp(errStr, "NVAPI_OK") == 0, "NvAPI_GetErrorMessage(OK)");
    CHECK(pGetErrorMessage(NVAPI_INCOMPATIBLE_STRUCT_VERSION, errStr) == NVAPI_OK &&
          strcmp(errStr, "NVAPI_INCOMPATIBLE_STRUCT_VERSION") == 0, "NvAPI_GetErrorMessage(INCOMPATIBLE)");

    NvAPI_ShortString ifaceVer = {0};
    CHECK(pGetIfaceVer(ifaceVer) == NVAPI_OK && strlen(ifaceVer) > 0, "NvAPI_GetInterfaceVersionString");

    NvU32 drvVer = 0;
    NvAPI_ShortString branch = {0};
    CHECK(pGetDrvBranch(&drvVer, branch) == NVAPI_OK && drvVer > 0 && strlen(branch) > 0, "NvAPI_SYS_GetDriverAndBranchVersion");
    printf("NVAPI iface=\"%s\" driver=%u branch=\"%s\"\n", ifaceVer, drvVer, branch);

    NvPhysicalGpuHandle phys[NVAPI_MAX_PHYSICAL_GPUS] = {0};
    NvU32 physCount = 0;
    CHECK(pEnumPhys(phys, &physCount) == NVAPI_OK && physCount >= 1, "NvAPI_EnumPhysicalGPUs");

    NvLogicalGpuHandle logGpus[NVAPI_MAX_LOGICAL_GPUS] = {0};
    NvU32 logCount = 0;
    CHECK(pEnumLog(logGpus, &logCount) == NVAPI_OK && logCount == physCount, "NvAPI_EnumLogicalGPUs");

    for (NvU32 i = 0; i < physCount; i++) {
        NvAPI_ShortString name = {0}, vbios = {0};
        NvU32 devId = 0, subsys = 0, rev = 0, extId = 0, bus = 0, slot = 0, cores = 0;
        NvU32 busType = 0, gpuType = 0;
        CHECK(pGetFullName(phys[i], name) == NVAPI_OK && strlen(name) > 0, "NvAPI_GPU_GetFullName");
        CHECK(pGetPciIds(phys[i], &devId, &subsys, &rev, &extId) == NVAPI_OK, "NvAPI_GPU_GetPCIIdentifiers");
        CHECK((devId & 0xFFFFU) == 0x10DEU && extId == (devId >> 16), "PCI vendor/ext match");
        CHECK(subsys != 0U && rev != 0U, "PCI subsys and rev non-zero");
        CHECK(pGetBusId(phys[i], &bus) == NVAPI_OK, "NvAPI_GPU_GetBusId");
        CHECK(pGetBusSlotId(phys[i], &slot) == NVAPI_OK, "NvAPI_GPU_GetBusSlotId");
        CHECK(pGetBusType(phys[i], &busType) == NVAPI_OK && busType == 3U, "NvAPI_GPU_GetBusType PCIe");
        CHECK(pGetGpuType(phys[i], &gpuType) == NVAPI_OK && gpuType == 2U, "NvAPI_GPU_GetGPUType discrete");
        CHECK(pGetCoreCount(phys[i], &cores) == NVAPI_OK && cores > 0, "NvAPI_GPU_GetGpuCoreCount");
        CHECK(pGetVbios(phys[i], vbios) == NVAPI_OK && strlen(vbios) > 0, "NvAPI_GPU_GetVbiosVersionString");

        NV_DISPLAY_DRIVER_MEMORY_INFO_V1 m1 = {0};
        m1.version = MAKE_NVAPI_VERSION(NV_DISPLAY_DRIVER_MEMORY_INFO_V1, 1);
        CHECK(pGetMemInfo(phys[i], &m1) == NVAPI_OK && m1.dedicatedVideoMemory > 0, "GetMemoryInfo V1");

        NV_DISPLAY_DRIVER_MEMORY_INFO_V2 m2 = {0};
        m2.version = MAKE_NVAPI_VERSION(NV_DISPLAY_DRIVER_MEMORY_INFO_V2, 2);
        CHECK(pGetMemInfo(phys[i], &m2) == NVAPI_OK && m2.curAvailableDedicatedVideoMemory > 0, "GetMemoryInfo V2");

        NV_DISPLAY_DRIVER_MEMORY_INFO_V3 m3 = {0};
        m3.version = MAKE_NVAPI_VERSION(NV_DISPLAY_DRIVER_MEMORY_INFO_V3, 3);
        CHECK(pGetMemInfo(phys[i], &m3) == NVAPI_OK && m3.dedicatedVideoMemory == m1.dedicatedVideoMemory, "GetMemoryInfo V3");

        NV_DISPLAY_DRIVER_MEMORY_INFO_V4 m4 = {0};
        m4.version = MAKE_NVAPI_VERSION(NV_DISPLAY_DRIVER_MEMORY_INFO_V4, 4);
        CHECK(pGetMemInfo(phys[i], &m4) == NVAPI_OK && m4.dedicatedVideoMemory == m1.dedicatedVideoMemory, "GetMemoryInfo V4");

        m3.version = 0xDEADBEEFU;
        CHECK(pGetMemInfo(phys[i], &m3) == NVAPI_INCOMPATIBLE_STRUCT_VERSION, "GetMemoryInfo bad version");

        NV_GPU_MEMORY_INFO_EX mex = {0};
        mex.version = MAKE_NVAPI_VERSION(NV_GPU_MEMORY_INFO_EX, 1);
        CHECK(pGetMemInfoEx(phys[i], &mex) == NVAPI_OK && mex.dedicatedVideoMemory > 0, "GetMemoryInfoEx V1");
        CHECK(mex.dedicatedVideoMemory / 1024ULL == (uint64_t)m1.dedicatedVideoMemory, "GetMemoryInfoEx matches GetMemoryInfo KiB");
        mex.version = 0x00020050U;
        CHECK(pGetMemInfoEx(phys[i], &mex) == NVAPI_INCOMPATIBLE_STRUCT_VERSION, "GetMemoryInfoEx bad version");

        NvU32 physFbKb = 0, virtFbKb = 0;
        CHECK(pGetPhysFb(phys[i], &physFbKb) == NVAPI_OK && physFbKb == m1.dedicatedVideoMemory && physFbKb > 0,
              "GetPhysicalFrameBufferSize");
        CHECK(pGetVirtFb(phys[i], &virtFbKb) == NVAPI_OK && virtFbKb == physFbKb && virtFbKb > 0,
              "GetVirtualFrameBufferSize");
        CHECK(pGetPhysFb(phys[i], NULL) == -5, "GetPhysicalFrameBufferSize NULL arg");
        CHECK(pGetVirtFb((NvPhysicalGpuHandle)0x1234, &virtFbKb) == -8, "GetVirtualFrameBufferSize bad handle");

        NV_GPU_THERMAL_SETTINGS_V1 t1 = {0};
        t1.version = MAKE_NVAPI_VERSION(NV_GPU_THERMAL_SETTINGS_V1, 1);
        CHECK(pGetTherm(phys[i], NVAPI_THERMAL_TARGET_ALL, &t1) == NVAPI_OK && t1.count == 1, "GetThermalSettings V1");

        NV_GPU_THERMAL_SETTINGS_V2 t2 = {0};
        t2.version = MAKE_NVAPI_VERSION(NV_GPU_THERMAL_SETTINGS_V2, 2);
        CHECK(pGetTherm(phys[i], 0, &t2) == NVAPI_OK && t2.count == 1, "GetThermalSettings V2");
        t2.version = 0x00090044U;
        CHECK(pGetTherm(phys[i], 0, &t2) == NVAPI_INCOMPATIBLE_STRUCT_VERSION, "GetThermalSettings bad version");

        NV_GPU_DYNAMIC_PSTATES_INFO_EX ps = {0};
        ps.version = MAKE_NVAPI_VERSION(NV_GPU_DYNAMIC_PSTATES_INFO_EX, 1);
        CHECK(pGetPstates(phys[i], &ps) == NVAPI_OK && ps.flags == 1 && ps.utilization[0].bIsPresent == 1, "GetDynamicPstatesInfoEx");

        printf("GPU[%u] name=\"%s\" pci=0x%08X subsys=0x%08X rev=0x%02X bus=%u slot=%u busType=%u gpuType=%u cores=%u vram_mb=%llu temp=%dC vbios=%s\n",
               i, name, devId, subsys, rev, bus, slot, busType, gpuType, cores,
               (unsigned long long)(mex.dedicatedVideoMemory / (1024ULL * 1024ULL)),
               t2.sensor[0].currentTemp, vbios);
    }

    NvDisplayHandle disp = NULL;
    CHECK(pEnumDisp(0, &disp) == NVAPI_OK && disp != NULL, "EnumNvidiaDisplayHandle(0)");
    NvPhysicalGpuHandle dispPhys[NVAPI_MAX_PHYSICAL_GPUS] = {0};
    NvU32 dispPhysCount = 0;
    CHECK(pPhysFromDisp(disp, dispPhys, &dispPhysCount) == NVAPI_OK && dispPhysCount == 1 && dispPhys[0] == phys[0],
          "GetPhysicalGPUsFromDisplay");
    CHECK(pEnumDisp(physCount, &disp) == NVAPI_END_ENUMERATION, "EnumNvidiaDisplayHandle end");

    CHECK(pUnload() == NVAPI_OK, "NvAPI_Unload");
    FreeLibrary(lib);
    printf("TEST_NVAPI_PASS\n");
    return 0;
}
