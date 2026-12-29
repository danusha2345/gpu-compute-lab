/* SPDX-License-Identifier: GPL-2.0-only */
/*
 * GCL6 Universal WDDM 3.x / MCDM Kernel-Mode Display/Compute Miniport Driver
 *
 * Bridges Windows Display Driver Model (dxgkrnl / DxgkInitialize) to the
 * freestanding Rust policy engine (kernel/wddm_policy.rs -> gcl_policy.obj).
 */

#include <ntddk.h>
#include <dispmprt.h>
#include "../../kernel/gcl_rs.h"

#define GCL_WDDM_TAG                'WLCG'
#define GCL_WDDM_ESCAPE_MAGIC       GCL_RS_WDDM_ESCAPE_MAGIC
#define GCL_WDDM_ESC_QUERY_INFO     GCL_RS_WDDM_ESC_QUERY_INFO
#define GCL_WDDM_ESC_QUERY_NODE     GCL_RS_WDDM_ESC_QUERY_NODE
#define GCL_WDDM_ESC_COMPUTE_SUBMIT GCL_RS_WDDM_ESC_COMPUTE_SUBMIT
#define GCL_WDDM_ESC_SYNC_FENCE     GCL_RS_WDDM_ESC_SYNC_FENCE
#define GCL_WDDM_ESC_QUERY_VIDPN    GCL_RS_WDDM_ESC_QUERY_VIDPN
#define GCL_WDDM_ESC_COMPUTE_IOCTL  GCL_RS_WDDM_ESC_COMPUTE_IOCTL
#define GCL_WDDM_ESC_PCI_IDENTITY   GCL_RS_WDDM_ESC_PCI_IDENTITY

/* GCL6 unified compute IOCTL codes (compatible with win/gcl_kmdf/gcl6_uapi.h) */
#define IOCTL_GCL6_REQ          CTL_CODE(FILE_DEVICE_UNKNOWN, 0x801, METHOD_BUFFERED, FILE_ANY_ACCESS)
#define IOCTL_GCL6_GET_INFO     CTL_CODE(FILE_DEVICE_UNKNOWN, 0x802, METHOD_BUFFERED, FILE_ANY_ACCESS)
#define IOCTL_GCL6_LAUNCH_EX    CTL_CODE(FILE_DEVICE_UNKNOWN, 0x803, METHOD_BUFFERED, FILE_ANY_ACCESS)
#define IOCTL_GCL6_LAUNCH_BATCH CTL_CODE(FILE_DEVICE_UNKNOWN, 0x804, METHOD_BUFFERED, FILE_ANY_ACCESS)
#define IOCTL_GCL6_VRAM_XFER    CTL_CODE(FILE_DEVICE_UNKNOWN, 0x805, METHOD_BUFFERED, FILE_ANY_ACCESS)
#define IOCTL_GCL6_LAUNCH_FAST  CTL_CODE(FILE_DEVICE_UNKNOWN, 0x806, METHOD_NEITHER,  FILE_ANY_ACCESS)
#define IOCTL_GCL6_MAP_DOORBELL CTL_CODE(FILE_DEVICE_UNKNOWN, 0x807, METHOD_BUFFERED, FILE_ANY_ACCESS)

#define GCL_DEFAULT_VRAM_BYTES  (24ULL * 1024ULL * 1024ULL * 1024ULL)
#define GCL_DEFAULT_BAR1_BYTES  (256ULL * 1024ULL * 1024ULL)
#define GCL_BAR0_MAX_MAP_BYTES  (16u * 1024u * 1024u)
#define GCL_BAR1_MIN_VRAM_BYTES (128ULL * 1024ULL * 1024ULL)
#define GCL_WDDM_CHILD_UID      0x100u

typedef struct _GCL_WDDM_ADAPTER {
    PDEVICE_OBJECT               Pdo;
    DXGKRNL_INTERFACE            DxgkInterface;
    DXGK_START_INFO              StartInfo;
    USHORT                       VendorId;
    USHORT                       DeviceId;
    ULONG                        SubsysId;
    ULONG                        PciDomain;
    ULONG                        PciBus;
    ULONG                        PciDev;
    ULONG                        PciFunc;
    PHYSICAL_ADDRESS             Bar0Phys;
    SIZE_T                       Bar0Len;
    PVOID                        Bar0Va;
    ULONG                        Bar0MappedLen;
    ULONG                        Boot0;
    PHYSICAL_ADDRESS             Bar1Phys;
    SIZE_T                       Bar1Len;
    PHYSICAL_ADDRESS             Bar3Phys;
    ULONGLONG                    VramBytes;
    ULONGLONG                    Bar1Bytes;
    ULONGLONG                    SynthesizedLuid;
    ULONGLONG                    AdapterLuid;
    struct gcl_rs_wddm_adapter_caps Caps;
    struct gcl_rs_wddm_segment_plan SegPlan;
    ULONG                        NumVidPnSources;
    ULONG                        NumVidPnTargets;
    struct gcl_rs_vidpn_mode_plan   ActiveMode;
    struct gcl_rs_vidpn_vsync_state VsyncState;
    UCHAR                        EdidBlock[GCL_RS_VIDPN_EDID_BYTES];
    BOOLEAN                      EdidValid;
    volatile LONG                LastSubmittedFence;
    volatile LONG                CompletedFence;
    volatile LONG                DmaNodeCompletedFence[GCL_RS_WDDM_NODE_COUNT];
    volatile LONG64              NodeSubmittedFence[GCL_RS_WDDM_NODE_COUNT];
    volatile LONG64              NodeCompletedFence[GCL_RS_WDDM_NODE_COUNT];
    volatile LONG64              NodeSubmitCount[GCL_RS_WDDM_NODE_COUNT];
    volatile LONG64              NodeLastSubmitQpc[GCL_RS_WDDM_NODE_COUNT];
    PVOID                        HwBridge;
    BOOLEAN                      Started;
} GCL_WDDM_ADAPTER, *PGCL_WDDM_ADAPTER;

typedef struct _GCL_WDDM_HW_INIT_INFO {
    DXGKRNL_INTERFACE          DxgkInterface;
    PHYSICAL_ADDRESS           Bar0Phys;
    SIZE_T                     Bar0Len;
    PVOID                      Bar0Va;
    ULONG                      Bar0MappedLen;
    PHYSICAL_ADDRESS           Bar1Phys;
    SIZE_T                     Bar1Len;
    PHYSICAL_ADDRESS           Bar3Phys;
    USHORT                     VendorId;
    USHORT                     DeviceId;
    ULONG                      Boot0;
    ULONG                      PciBus;
    ULONG                      PciDev;
    ULONG                      PciFunc;
    ULONGLONG                  VramBytes;
} GCL_WDDM_HW_INIT_INFO;

BOOLEAN GclWddmHwBridgeIsReady(_In_opt_ PVOID BridgeCtx);
ULONGLONG GclWddmHwBridgeGetVramBytes(_In_opt_ PVOID BridgeCtx);
VOID GclWddmHwCleanupProcess(_In_opt_ PVOID BridgeCtx, _In_opt_ PEPROCESS ExitingProc);
VOID GclWddmHwBridgeTeardown(_Inout_ PVOID *BridgeCtxPtr);
NTSTATUS GclWddmHwBridgeDispatch(
    _Inout_ PVOID *BridgeCtxPtr,
    _In_ CONST GCL_WDDM_HW_INIT_INFO *InitInfo,
    _In_ ULONG IoctlCode,
    _In_reads_bytes_opt_(InBytes) CONST VOID *InBuf,
    _In_ ULONG InBytes,
    _Out_writes_bytes_opt_(OutBytes) PVOID OutBuf,
    _In_ ULONG OutBytes,
    _Out_ PULONG BytesWritten);

typedef struct _GCL_WDDM_DEVICE {
    PGCL_WDDM_ADAPTER Adapter;
    HANDLE            DxgkHandle;
    BOOLEAN           SystemDevice;
    DXGK_DEVICEINFO   DeviceInfo;
} GCL_WDDM_DEVICE, *PGCL_WDDM_DEVICE;

typedef struct _GCL_WDDM_ALLOCATION {
    PGCL_WDDM_ADAPTER           Adapter;
    struct gcl_rs_wddm_alloc_plan Plan;
    ULONG                       Flags;
} GCL_WDDM_ALLOCATION, *PGCL_WDDM_ALLOCATION;

typedef struct _GCL_WDDM_CONTEXT {
    PGCL_WDDM_DEVICE           Device;
    ULONG                      NodeOrdinal;
    struct gcl_rs_wddm_node_meta NodeMeta;
} GCL_WDDM_CONTEXT, *PGCL_WDDM_CONTEXT;

typedef struct _GCL_WDDM_UMD_PRIVATE {
    ULONG     Magic;
    ULONG     WddmVersion;
    USHORT    VendorId;
    USHORT    DeviceId;
    ULONG     NodeCount;
    ULONG     SegmentCount;
    ULONG     GpuVaBits;
    ULONG     McdmComputeOnly;
    ULONG     Boot0;
    ULONGLONG Luid;
    ULONGLONG VramBytes;
    ULONGLONG Bar0Len;
    ULONGLONG Bar1Len;
} GCL_WDDM_UMD_PRIVATE, *PGCL_WDDM_UMD_PRIVATE;

typedef struct _GCL_WDDM_ESC_COMPUTE_REQ {
    ULONG     NodeOrdinal;
    ULONG     Flags;
    ULONGLONG CmdGpuVa;
    ULONGLONG CmdBytes;
    ULONGLONG FenceValue;
} GCL_WDDM_ESC_COMPUTE_REQ, *PGCL_WDDM_ESC_COMPUTE_REQ;

typedef struct _GCL_WDDM_ESC_COMPUTE_REP {
    ULONG     NodeOrdinal;
    ULONG     Flags;
    ULONGLONG LastSubmitQpc;
    ULONGLONG NodeSubmitCount;
    ULONGLONG CompletedFence;
} GCL_WDDM_ESC_COMPUTE_REP, *PGCL_WDDM_ESC_COMPUTE_REP;

typedef struct _GCL_WDDM_ESC_SYNC_REQ {
    ULONG     NodeOrdinal;
    ULONG     WaitFlags;
    ULONGLONG FenceValue;
    ULONGLONG TimeoutNs;
} GCL_WDDM_ESC_SYNC_REQ, *PGCL_WDDM_ESC_SYNC_REQ;

typedef struct _GCL_WDDM_ESC_SYNC_REP {
    ULONGLONG SubmittedFence;
    ULONGLONG CompletedFence;
    ULONGLONG QpcNow;
} GCL_WDDM_ESC_SYNC_REP, *PGCL_WDDM_ESC_SYNC_REP;

typedef struct _GCL_WDDM_ESC_VIDPN_REP {
    ULONG     Width;
    ULONG     Height;
    ULONG     RefreshHz;
    ULONG     PixelFormat;
    ULONG     Visible;
    ULONG     VsyncEnabled;
    ULONGLONG FlipCount;
    ULONGLONG VsyncCount;
    ULONGLONG PrimaryPhysAddr;
} GCL_WDDM_ESC_VIDPN_REP, *PGCL_WDDM_ESC_VIDPN_REP;

typedef struct _GCL_WDDM_ESC_COMPUTE_IOCTL_HDR {
    ULONG     IoctlCode;
    ULONG     InBytes;
    ULONG     OutBytes;
    LONG      Status;
} GCL_WDDM_ESC_COMPUTE_IOCTL_HDR, *PGCL_WDDM_ESC_COMPUTE_IOCTL_HDR;

typedef struct _GCL6_WDDM_DEVICE_INFO {
    ULONG     Magic;
    ULONG     WddmUnified;
    USHORT    VendorId;
    USHORT    DeviceId;
    ULONG     SubsysId;
    ULONG     Boot0;
    ULONG     PciDomain;
    ULONG     PciBus;
    ULONG     PciDev;
    ULONG     PciFunc;
    ULONG     HwReady;
    ULONGLONG VramBytes;
    ULONGLONG Bar0Len;
    ULONGLONG Bar1Len;
    ULONGLONG Luid;
} GCL6_WDDM_DEVICE_INFO, *PGCL6_WDDM_DEVICE_INFO;

typedef struct _GCL_WDDM_ESC_PCI_IDENTITY_REP {
    ULONG     PciDomain;
    ULONG     PciBus;
    ULONG     PciDev;
    ULONG     PciFunc;
    USHORT    VendorId;
    USHORT    DeviceId;
    ULONG     SubsysId;
    ULONG     Boot0;
    ULONG     Reserved;
    ULONGLONG AdapterLuid;
    ULONGLONG VramBytes;
    ULONGLONG Bar0Phys;
    ULONGLONG Bar0Len;
    ULONGLONG Bar1Phys;
    ULONGLONG Bar1Len;
} GCL_WDDM_ESC_PCI_IDENTITY_REP, *PGCL_WDDM_ESC_PCI_IDENTITY_REP;

typedef struct _GCL_WDDM_ESCAPE_PACKET {
    ULONG Magic;
    ULONG Opcode;
    ULONG Arg0;
    ULONG Status;
    union {
        GCL_WDDM_UMD_PRIVATE            AdapterInfo;
        struct gcl_rs_wddm_node_meta    NodeMeta;
        GCL_WDDM_ESC_COMPUTE_REQ        Compute;
        GCL_WDDM_ESC_COMPUTE_REP        ComputeRep;
        GCL_WDDM_ESC_SYNC_REQ           SyncReq;
        GCL_WDDM_ESC_SYNC_REP           SyncRep;
        GCL_WDDM_ESC_VIDPN_REP          VidpnRep;
        GCL_WDDM_ESC_COMPUTE_IOCTL_HDR  ComputeIoctl;
        GCL_WDDM_ESC_PCI_IDENTITY_REP   PciIdentity;
    } Data;
} GCL_WDDM_ESCAPE_PACKET, *PGCL_WDDM_ESCAPE_PACKET;

C_ASSERT(FIELD_OFFSET(GCL_WDDM_ESCAPE_PACKET, Data) == 16u);
C_ASSERT(sizeof(GCL_WDDM_ESC_COMPUTE_REQ) == 32u);
C_ASSERT(sizeof(GCL_WDDM_ESC_COMPUTE_REP) == 32u);
C_ASSERT(sizeof(GCL_WDDM_ESC_SYNC_REQ) == 24u);
C_ASSERT(sizeof(GCL_WDDM_ESC_SYNC_REP) == 24u);
C_ASSERT(sizeof(GCL_WDDM_ESC_VIDPN_REP) == 48u);
C_ASSERT(sizeof(GCL_WDDM_ESC_COMPUTE_IOCTL_HDR) == 16u);
C_ASSERT(sizeof(GCL6_WDDM_DEVICE_INFO) == 72u);
C_ASSERT(sizeof(GCL_WDDM_ESC_PCI_IDENTITY_REP) == 80u);

static VOID
GclWddmFillAdapterInfo(
    _In_ CONST GCL_WDDM_ADAPTER *Adapter,
    _Out_ PGCL_WDDM_UMD_PRIVATE Info
    )
{
    RtlZeroMemory(Info, sizeof(*Info));
    Info->Magic = GCL_WDDM_ESCAPE_MAGIC;
    Info->WddmVersion = Adapter->Caps.wddm_version;
    Info->VendorId = Adapter->VendorId;
    Info->DeviceId = Adapter->DeviceId;
    Info->NodeCount = Adapter->Caps.node_count;
    Info->SegmentCount = Adapter->SegPlan.segment_count;
    Info->GpuVaBits = Adapter->Caps.gpuva_bits;
    Info->McdmComputeOnly = Adapter->Caps.mcdm_compute_only;
    Info->Boot0 = Adapter->Boot0;
    Info->Luid = (Adapter->AdapterLuid != 0ULL) ? Adapter->AdapterLuid : Adapter->SynthesizedLuid;
    Info->VramBytes = Adapter->Caps.vram_bytes;
    Info->Bar0Len = (ULONGLONG)Adapter->Bar0Len;
    Info->Bar1Len = (ULONGLONG)Adapter->Bar1Len;
}

static VOID
GclWddmUnmapBar0(
    _Inout_ PGCL_WDDM_ADAPTER Adapter
    )
{
    if (Adapter != NULL &&
        Adapter->Bar0Va != NULL &&
        Adapter->DxgkInterface.DxgkCbUnmapMemory != NULL) {
        (VOID)Adapter->DxgkInterface.DxgkCbUnmapMemory(
            Adapter->DxgkInterface.DeviceHandle,
            Adapter->Bar0Va);
        Adapter->Bar0Va = NULL;
        Adapter->Bar0MappedLen = 0u;
    }
}

static VOID
GclWddmQueryPciResources(
    _Inout_ PGCL_WDDM_ADAPTER Adapter
    )
{
    DXGK_DEVICE_INFO devInfo;
    NTSTATUS status;
    ULONG pciHeader[2] = { 0, 0 };
    ULONG bytesRead = 0;

    status = Adapter->DxgkInterface.DxgkCbReadDeviceSpace(
        Adapter->DxgkInterface.DeviceHandle,
        DXGK_WHICHSPACE_CONFIG,
        pciHeader,
        0,
        sizeof(pciHeader),
        &bytesRead);
    if (NT_SUCCESS(status) && bytesRead >= sizeof(ULONG)) {
        USHORT vid = (USHORT)(pciHeader[0] & 0xFFFFu);
        USHORT did = (USHORT)((pciHeader[0] >> 16) & 0xFFFFu);
        if (vid != 0xFFFFu && vid != 0u && did != 0xFFFFu && did != 0u) {
            Adapter->VendorId = vid;
            Adapter->DeviceId = did;
        }
    }

    {
        ULONG subsysReg = 0u;
        bytesRead = 0u;
        status = Adapter->DxgkInterface.DxgkCbReadDeviceSpace(
            Adapter->DxgkInterface.DeviceHandle,
            DXGK_WHICHSPACE_CONFIG,
            &subsysReg,
            0x2Cu,
            sizeof(subsysReg),
            &bytesRead);
        if (NT_SUCCESS(status) && bytesRead >= sizeof(ULONG) && subsysReg != 0xFFFFFFFFu) {
            Adapter->SubsysId = subsysReg;
        }
    }

    RtlZeroMemory(&devInfo, sizeof(devInfo));
    status = Adapter->DxgkInterface.DxgkCbGetDeviceInformation(
        Adapter->DxgkInterface.DeviceHandle,
        &devInfo);
    if (NT_SUCCESS(status) &&
        devInfo.TranslatedResourceList != NULL &&
        devInfo.TranslatedResourceList->Count > 0u) {
        ULONG listIdx;
        ULONG memIdx = 0u;
        PCM_FULL_RESOURCE_DESCRIPTOR fullDesc = &devInfo.TranslatedResourceList->List[0];
        for (listIdx = 0u; listIdx < devInfo.TranslatedResourceList->Count; ++listIdx) {
            ULONG i;
            for (i = 0u; i < fullDesc->PartialResourceList.Count; ++i) {
                PCM_PARTIAL_RESOURCE_DESCRIPTOR desc =
                    &fullDesc->PartialResourceList.PartialDescriptors[i];
                if (desc->Type == CmResourceTypeMemory ||
                    desc->Type == CmResourceTypeMemoryLarge) {
                    ULONGLONG startAddr = 0ULL;
                    ULONGLONG len = RtlCmDecodeMemIoResource(desc, &startAddr);
                    PHYSICAL_ADDRESS phys;
                    phys.QuadPart = (LONGLONG)startAddr;

                    if (memIdx == 0u) {
                        Adapter->Bar0Phys = phys;
                        Adapter->Bar0Len = (SIZE_T)len;
                    } else if (memIdx == 1u) {
                        Adapter->Bar1Phys = phys;
                        Adapter->Bar1Len = (SIZE_T)len;
                        if (len >= GCL_RS_WDDM_PAGE_64K) {
                            Adapter->Bar1Bytes = len;
                        }
                    } else if (memIdx == 2u) {
                        Adapter->Bar3Phys = phys;
                        if ((ULONGLONG)Adapter->Bar1Len < GCL_BAR1_MIN_VRAM_BYTES &&
                            len > (ULONGLONG)Adapter->Bar1Len) {
                            Adapter->Bar1Phys = phys;
                            Adapter->Bar1Len = (SIZE_T)len;
                            Adapter->Bar1Bytes = len;
                        }
                    } else if ((ULONGLONG)Adapter->Bar1Len < GCL_BAR1_MIN_VRAM_BYTES &&
                               len > (ULONGLONG)Adapter->Bar1Len) {
                        Adapter->Bar1Phys = phys;
                        Adapter->Bar1Len = (SIZE_T)len;
                        Adapter->Bar1Bytes = len;
                    }
                    memIdx++;
                }
            }
            fullDesc = (PCM_FULL_RESOURCE_DESCRIPTOR)(
                &fullDesc->PartialResourceList.PartialDescriptors[
                    fullDesc->PartialResourceList.Count]);
        }
    }

    Adapter->Boot0 = 0u;
    if (Adapter->Bar0Phys.QuadPart != 0LL &&
        Adapter->Bar0Len >= sizeof(ULONG) &&
        Adapter->DxgkInterface.DxgkCbMapMemory != NULL) {
        ULONG mapLen = (Adapter->Bar0Len > (SIZE_T)GCL_BAR0_MAX_MAP_BYTES)
            ? GCL_BAR0_MAX_MAP_BYTES
            : (ULONG)Adapter->Bar0Len;
        PVOID bar0Va = NULL;

        status = Adapter->DxgkInterface.DxgkCbMapMemory(
            Adapter->DxgkInterface.DeviceHandle,
            Adapter->Bar0Phys,
            mapLen,
            FALSE,
            FALSE,
            MmNonCached,
            &bar0Va);
        if (NT_SUCCESS(status) && bar0Va != NULL) {
            Adapter->Bar0Va = bar0Va;
            Adapter->Bar0MappedLen = mapLen;
            if (Adapter->VendorId == GCL_RS_WDDM_VENDOR_NVIDIA) {
                ULONG boot0 = READ_REGISTER_ULONG(
                    (volatile ULONG *)((PUCHAR)Adapter->Bar0Va + GCL_RS_FALCON_PMC_BOOT_0));
                if (boot0 != 0xFFFFFFFFu) {
                    Adapter->Boot0 = boot0;
                }
            }
        }
    }
}

static NTSTATUS
GclWddmAddDevice(
    _In_ CONST PDEVICE_OBJECT PhysicalDeviceObject,
    _Outptr_ PVOID *MiniportDeviceContext
    )
{
    PGCL_WDDM_ADAPTER adapter;
    ULONG busNumber = 0;
    ULONG addr = 0;
    ULONG resultLen = 0;

    if (PhysicalDeviceObject == NULL || MiniportDeviceContext == NULL) {
        return STATUS_INVALID_PARAMETER;
    }

    adapter = (PGCL_WDDM_ADAPTER)ExAllocatePool2(
        POOL_FLAG_NON_PAGED,
        sizeof(GCL_WDDM_ADAPTER),
        GCL_WDDM_TAG);
    if (adapter == NULL) {
        return STATUS_NO_MEMORY;
    }

    adapter->Pdo = PhysicalDeviceObject;
    adapter->VendorId = GCL_RS_WDDM_VENDOR_NVIDIA;
    adapter->DeviceId = 0x2204u; /* Default GA102 RTX 3090 until PCI config read */
    adapter->VramBytes = GCL_DEFAULT_VRAM_BYTES;
    adapter->Bar1Bytes = GCL_DEFAULT_BAR1_BYTES;

    if (NT_SUCCESS(IoGetDeviceProperty(
            PhysicalDeviceObject,
            DevicePropertyBusNumber,
            sizeof(busNumber),
            &busNumber,
            &resultLen))) {
        adapter->PciBus = busNumber;
    }
    if (NT_SUCCESS(IoGetDeviceProperty(
            PhysicalDeviceObject,
            DevicePropertyAddress,
            sizeof(addr),
            &addr,
            &resultLen))) {
        adapter->PciDev = (addr >> 16) & 0x1Fu;
        adapter->PciFunc = addr & 0x07u;
    }

    adapter->SynthesizedLuid = gcl_rs_wddm_make_luid(
        adapter->PciDomain,
        adapter->PciBus,
        adapter->PciDev,
        adapter->PciFunc);

    *MiniportDeviceContext = adapter;
    return STATUS_SUCCESS;
}

#define GCL_WDDM_MAX_ADAPTERS 16U
static KMUTEX            g_GclWddmAdaptersLock;
static PGCL_WDDM_ADAPTER g_GclWddmAdapters[GCL_WDDM_MAX_ADAPTERS];
static BOOLEAN           g_GclWddmAdaptersLockInit = FALSE;
static BOOLEAN           g_GclWddmProcNotifyRegistered = FALSE;

static VOID
GclWddmRegisterAdapter(
    _In_ PGCL_WDDM_ADAPTER Adapter
    )
{
    ULONG i;
    ULONG freeSlot = GCL_WDDM_MAX_ADAPTERS;

    if (Adapter == NULL || !g_GclWddmAdaptersLockInit) {
        return;
    }
    KeWaitForSingleObject(&g_GclWddmAdaptersLock, Executive, KernelMode, FALSE, NULL);
    for (i = 0u; i < GCL_WDDM_MAX_ADAPTERS; ++i) {
        if (g_GclWddmAdapters[i] == Adapter) {
            KeReleaseMutex(&g_GclWddmAdaptersLock, FALSE);
            return;
        }
        if (g_GclWddmAdapters[i] == NULL && freeSlot == GCL_WDDM_MAX_ADAPTERS) {
            freeSlot = i;
        }
    }
    if (freeSlot < GCL_WDDM_MAX_ADAPTERS) {
        g_GclWddmAdapters[freeSlot] = Adapter;
    }
    KeReleaseMutex(&g_GclWddmAdaptersLock, FALSE);
}

static VOID
GclWddmUnregisterAdapter(
    _In_ PGCL_WDDM_ADAPTER Adapter
    )
{
    ULONG i;

    if (Adapter == NULL || !g_GclWddmAdaptersLockInit) {
        return;
    }
    KeWaitForSingleObject(&g_GclWddmAdaptersLock, Executive, KernelMode, FALSE, NULL);
    for (i = 0u; i < GCL_WDDM_MAX_ADAPTERS; ++i) {
        if (g_GclWddmAdapters[i] == Adapter) {
            g_GclWddmAdapters[i] = NULL;
        }
    }
    KeReleaseMutex(&g_GclWddmAdaptersLock, FALSE);
}

NTKERNELAPI NTSTATUS NTAPI PsLookupProcessByProcessId(_In_ HANDLE ProcessId, _Outptr_ PEPROCESS *Process);

static VOID
GclWddmProcessNotifyCallback(
    _In_ HANDLE ParentId,
    _In_ HANDLE ProcessId,
    _In_ BOOLEAN Create
    )
{
    PEPROCESS exitingProc;
    BOOLEAN deref = FALSE;
    ULONG i;

    UNREFERENCED_PARAMETER(ParentId);
    if (Create || !g_GclWddmAdaptersLockInit) {
        return;
    }

    exitingProc = PsGetCurrentProcess();
    if (PsGetCurrentProcessId() != ProcessId) {
        if (!NT_SUCCESS(PsLookupProcessByProcessId(ProcessId, &exitingProc))) {
            return;
        }
        deref = TRUE;
    }

    KeWaitForSingleObject(&g_GclWddmAdaptersLock, Executive, KernelMode, FALSE, NULL);
    for (i = 0u; i < GCL_WDDM_MAX_ADAPTERS; ++i) {
        PGCL_WDDM_ADAPTER adapter = g_GclWddmAdapters[i];
        if (adapter != NULL && adapter->HwBridge != NULL) {
            GclWddmHwCleanupProcess(adapter->HwBridge, exitingProc);
        }
    }
    KeReleaseMutex(&g_GclWddmAdaptersLock, FALSE);

    if (deref) {
        ObDereferenceObject(exitingProc);
    }
}

static NTSTATUS
GclWddmStartDevice(
    _In_ CONST PVOID MiniportDeviceContext,
    _In_ PDXGK_START_INFO DxgkStartInfo,
    _In_ PDXGKRNL_INTERFACE DxgkInterface,
    _Out_ PULONG NumberOfVideoPresentSources,
    _Out_ PULONG NumberOfChildren
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)MiniportDeviceContext;
    uint32_t rc;

    if (adapter == NULL || DxgkStartInfo == NULL || DxgkInterface == NULL ||
        NumberOfVideoPresentSources == NULL || NumberOfChildren == NULL) {
        return STATUS_INVALID_PARAMETER;
    }

    adapter->StartInfo = *DxgkStartInfo;
    adapter->DxgkInterface = *DxgkInterface;

    if (DxgkStartInfo->AdapterLuid.LowPart != 0u ||
        DxgkStartInfo->AdapterLuid.HighPart != 0) {
        adapter->AdapterLuid =
            (((ULONGLONG)(ULONG)DxgkStartInfo->AdapterLuid.HighPart) << 32) |
            (ULONGLONG)DxgkStartInfo->AdapterLuid.LowPart;
    } else {
        adapter->AdapterLuid = adapter->SynthesizedLuid;
    }

    GclWddmQueryPciResources(adapter);

    rc = gcl_rs_wddm_plan_segments(
        adapter->VramBytes,
        adapter->Bar1Bytes,
        &adapter->SegPlan);
    if (rc != GCL_RS_WDDM_OK) {
        GclWddmUnmapBar0(adapter);
        return STATUS_UNSUCCESSFUL;
    }

    rc = gcl_rs_wddm_adapter_caps(
        adapter->VendorId,
        adapter->DeviceId,
        adapter->VramBytes,
        &adapter->Caps);
    if (rc != GCL_RS_WDDM_OK) {
        /* Fallback to default NVIDIA Ampere caps if PCI ID is unknown */
        rc = gcl_rs_wddm_adapter_caps(
            GCL_RS_WDDM_VENDOR_NVIDIA,
            0x2204u,
            adapter->VramBytes,
            &adapter->Caps);
        if (rc != GCL_RS_WDDM_OK) {
            GclWddmUnmapBar0(adapter);
            return STATUS_UNSUCCESSFUL;
        }
    }

    adapter->Caps.segment_count = adapter->SegPlan.segment_count;
    adapter->Caps.aperture_commit_limit = adapter->SegPlan.aperture_commit_limit;

    *NumberOfVideoPresentSources = adapter->Caps.mcdm_compute_only ? 0u : 1u;
    *NumberOfChildren = adapter->Caps.mcdm_compute_only ? 0u : 1u;
    adapter->NumVidPnSources = *NumberOfVideoPresentSources;
    adapter->NumVidPnTargets = *NumberOfChildren;

    RtlZeroMemory(&adapter->VsyncState, sizeof(adapter->VsyncState));
    adapter->VsyncState.visible = 1u;

    if (gcl_rs_vidpn_plan_mode(
            1920u,
            1080u,
            60u,
            GCL_RS_VIDPN_FMT_B8G8R8A8_UNORM,
            &adapter->ActiveMode) == GCL_RS_VIDPN_OK) {
        rc = gcl_rs_vidpn_build_edid(
            adapter->ActiveMode.width,
            adapter->ActiveMode.height,
            adapter->ActiveMode.refresh_hz,
            adapter->EdidBlock,
            sizeof(adapter->EdidBlock));
        adapter->EdidValid = (rc == GCL_RS_VIDPN_OK) ? TRUE : FALSE;
    } else {
        adapter->EdidValid = FALSE;
    }

    adapter->Started = TRUE;
    GclWddmRegisterAdapter(adapter);
    return STATUS_SUCCESS;
}

static NTSTATUS
GclWddmStopDevice(
    _In_ CONST PVOID MiniportDeviceContext
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)MiniportDeviceContext;
    if (adapter != NULL) {
        GclWddmUnregisterAdapter(adapter);
        GclWddmHwBridgeTeardown(&adapter->HwBridge);
        GclWddmUnmapBar0(adapter);
        adapter->Started = FALSE;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
GclWddmRemoveDevice(
    _In_ CONST PVOID MiniportDeviceContext
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)MiniportDeviceContext;
    if (adapter != NULL) {
        GclWddmUnregisterAdapter(adapter);
        GclWddmHwBridgeTeardown(&adapter->HwBridge);
        GclWddmUnmapBar0(adapter);
        ExFreePoolWithTag(adapter, GCL_WDDM_TAG);
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmQueryAdapterInfo(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_QUERYADAPTERINFO *pQueryAdapterInfo
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;

    if (adapter == NULL || pQueryAdapterInfo == NULL ||
        pQueryAdapterInfo->pOutputData == NULL) {
        return STATUS_INVALID_PARAMETER;
    }

    switch (pQueryAdapterInfo->Type) {
    case DXGKQAITYPE_DRIVERCAPS: {
        DXGK_DRIVERCAPS *caps;
        if (pQueryAdapterInfo->OutputDataSize < sizeof(DXGK_DRIVERCAPS)) {
            return STATUS_BUFFER_TOO_SMALL;
        }
        caps = (DXGK_DRIVERCAPS *)pQueryAdapterInfo->pOutputData;
        RtlZeroMemory(caps, sizeof(*caps));
        caps->HighestAcceptableAddress.QuadPart =
            (adapter->Caps.phys_addr_bits >= 64u)
                ? (LONGLONG)0x7FFFFFFFFFFFFFFFLL
                : (LONGLONG)((1ULL << adapter->Caps.phys_addr_bits) - 1ULL);
        caps->MaxAllocationListSlotId = adapter->Caps.max_alloc_list_slots;
        caps->ApertureSegmentCommitLimit = (SIZE_T)adapter->Caps.aperture_commit_limit;
        caps->MaxPointerWidth = 64u;
        caps->MaxPointerHeight = 64u;
        caps->FlipCaps.FlipOnVSyncMmIo = 1u;
        caps->FlipCaps.FlipImmediateMmIo = 1u;
        caps->SchedulingCaps.MultiEngineAware = 1u;
        caps->GpuEngineTopology.NbAsymetricProcessingNodes = gcl_rs_wddm_node_count();
#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WDDM2_0)
        caps->WDDMVersion = (DXGK_WDDMVERSION)adapter->Caps.wddm_version;
#else
        caps->WDDMVersion = DXGKDDI_WDDMv1_3;
#endif
#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WIN8)
        caps->PreemptionCaps.GraphicsPreemptionGranularity =
            D3DKMDT_GRAPHICS_PREEMPTION_DMA_BUFFER_BOUNDARY;
        caps->PreemptionCaps.ComputePreemptionGranularity =
            D3DKMDT_COMPUTE_PREEMPTION_DMA_BUFFER_BOUNDARY;
#endif
        caps->SupportPerEngineTDR = (BOOLEAN)(adapter->Caps.support_per_engine_tdr != 0u);
        caps->SupportNonVGA = TRUE;
#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WDDM2_0)
        caps->SupportSurpriseRemoval = TRUE;
#endif
        caps->MemoryManagementCaps.PagingNode = 1u;
#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WDDM2_0)
        caps->MemoryManagementCaps.VirtualAddressingSupported =
            (adapter->Caps.support_gpu_mmu != 0u) ? 1u : 0u;
        caps->MemoryManagementCaps.GpuMmuSupported =
            (adapter->Caps.support_gpu_mmu != 0u) ? 1u : 0u;
#endif
#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WDDM2_6)
        caps->MiscCaps.ComputeOnly =
            (adapter->Caps.mcdm_compute_only != 0u) ? 1u : 0u;
#endif
        return STATUS_SUCCESS;
    }

    case DXGKQAITYPE_QUERYSEGMENT: {
        DXGK_QUERYSEGMENTOUT *segOut;
        ULONG i;
        if (pQueryAdapterInfo->OutputDataSize < sizeof(DXGK_QUERYSEGMENTOUT)) {
            return STATUS_BUFFER_TOO_SMALL;
        }
        segOut = (DXGK_QUERYSEGMENTOUT *)pQueryAdapterInfo->pOutputData;
        segOut->NbSegment = adapter->SegPlan.segment_count;
        segOut->PagingBufferSegmentId = adapter->SegPlan.paging_segment_id;
        segOut->PagingBufferSize = adapter->SegPlan.paging_buffer_size;
        segOut->PagingBufferPrivateDataSize = 64u;

        if (segOut->pSegmentDescriptor != NULL) {
            for (i = 0; i < adapter->SegPlan.segment_count; ++i) {
                const struct gcl_rs_wddm_segment_desc *src = &adapter->SegPlan.segments[i];
                DXGK_SEGMENTDESCRIPTOR *dst = &segOut->pSegmentDescriptor[i];
                RtlZeroMemory(dst, sizeof(*dst));
                dst->BaseAddress.QuadPart = (LONGLONG)src->base_offset;
                if (src->kind == GCL_RS_WDDM_SEG_LOCAL_CPU_VISIBLE) {
                    dst->CpuTranslatedAddress = adapter->Bar1Phys;
                }
                dst->Size = (SIZE_T)src->size_bytes;
                dst->CommitLimit = (SIZE_T)src->commit_limit_bytes;
                dst->Flags.CpuVisible =
                    (src->flags & GCL_RS_WDDM_SEG_FLAG_CPU_VISIBLE) ? 1u : 0u;
                dst->Flags.Aperture =
                    (src->flags & GCL_RS_WDDM_SEG_FLAG_APERTURE) ? 1u : 0u;
                dst->Flags.CacheCoherent =
                    (src->flags & GCL_RS_WDDM_SEG_FLAG_CACHE_COHERENT) ? 1u : 0u;
                dst->Flags.PopulatedFromSystemMemory =
                    (src->flags & GCL_RS_WDDM_SEG_FLAG_POPULATED_FROM_SYSTEM) ? 1u : 0u;
                dst->Flags.PreservedDuringStandby =
                    (src->flags & GCL_RS_WDDM_SEG_FLAG_PRESERVED_STANDBY) ? 1u : 0u;
            }
        }
        return STATUS_SUCCESS;
    }

#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WIN8)
    case DXGKQAITYPE_QUERYSEGMENT3: {
        DXGK_QUERYSEGMENTOUT3 *segOut;
        ULONG i;
        if (pQueryAdapterInfo->OutputDataSize < sizeof(DXGK_QUERYSEGMENTOUT3)) {
            return STATUS_BUFFER_TOO_SMALL;
        }
        segOut = (DXGK_QUERYSEGMENTOUT3 *)pQueryAdapterInfo->pOutputData;
        segOut->NbSegment = adapter->SegPlan.segment_count;
        segOut->PagingBufferSegmentId = adapter->SegPlan.paging_segment_id;
        segOut->PagingBufferSize = adapter->SegPlan.paging_buffer_size;
        segOut->PagingBufferPrivateDataSize = 64u;

        if (segOut->pSegmentDescriptor != NULL) {
            for (i = 0; i < adapter->SegPlan.segment_count; ++i) {
                const struct gcl_rs_wddm_segment_desc *src = &adapter->SegPlan.segments[i];
                DXGK_SEGMENTDESCRIPTOR3 *dst = &segOut->pSegmentDescriptor[i];
                RtlZeroMemory(dst, sizeof(*dst));
                dst->BaseAddress.QuadPart = (LONGLONG)src->base_offset;
                if (src->kind == GCL_RS_WDDM_SEG_LOCAL_CPU_VISIBLE) {
                    dst->CpuTranslatedAddress = adapter->Bar1Phys;
                }
                dst->Size = (SIZE_T)src->size_bytes;
                dst->CommitLimit = (SIZE_T)src->commit_limit_bytes;
                dst->SystemMemoryEndAddress = 0;
                dst->Flags.CpuVisible =
                    (src->flags & GCL_RS_WDDM_SEG_FLAG_CPU_VISIBLE) ? 1u : 0u;
                dst->Flags.Aperture =
                    (src->flags & GCL_RS_WDDM_SEG_FLAG_APERTURE) ? 1u : 0u;
                dst->Flags.CacheCoherent =
                    (src->flags & GCL_RS_WDDM_SEG_FLAG_CACHE_COHERENT) ? 1u : 0u;
                dst->Flags.PopulatedFromSystemMemory =
                    (src->flags & GCL_RS_WDDM_SEG_FLAG_POPULATED_FROM_SYSTEM) ? 1u : 0u;
                dst->Flags.PreservedDuringStandby =
                    (src->flags & GCL_RS_WDDM_SEG_FLAG_PRESERVED_STANDBY) ? 1u : 0u;
            }
        }
        return STATUS_SUCCESS;
    }

    case DXGKQAITYPE_NUMPOWERCOMPONENTS: {
        if (pQueryAdapterInfo->OutputDataSize < sizeof(UINT)) {
            return STATUS_BUFFER_TOO_SMALL;
        }
        *(UINT *)pQueryAdapterInfo->pOutputData = 0u;
        return STATUS_SUCCESS;
    }
#endif

#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WDDM1_3)
    case DXGKQAITYPE_HISTORYBUFFERPRECISION: {
        DXGKARG_HISTORYBUFFERPRECISION *prec;
        if (pQueryAdapterInfo->OutputDataSize < sizeof(DXGKARG_HISTORYBUFFERPRECISION)) {
            return STATUS_BUFFER_TOO_SMALL;
        }
        prec = (DXGKARG_HISTORYBUFFERPRECISION *)pQueryAdapterInfo->pOutputData;
        prec->PrecisionBits = 64u;
        return STATUS_SUCCESS;
    }
#endif

#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WDDM2_0)
    case DXGKQAITYPE_GPUMMUCAPS: {
        DXGK_GPUMMUCAPS *mmu;
        if (pQueryAdapterInfo->OutputDataSize < sizeof(DXGK_GPUMMUCAPS)) {
            return STATUS_BUFFER_TOO_SMALL;
        }
        mmu = (DXGK_GPUMMUCAPS *)pQueryAdapterInfo->pOutputData;
        RtlZeroMemory(mmu, sizeof(*mmu));
        mmu->VirtualAddressBitCount = adapter->Caps.gpuva_bits;
        mmu->PageTableLevelCount = 4u;
        return STATUS_SUCCESS;
    }
#endif

    case DXGKQAITYPE_UMDRIVERPRIVATE: {
        GCL_WDDM_UMD_PRIVATE info;
        if (pQueryAdapterInfo->OutputDataSize < sizeof(GCL_WDDM_UMD_PRIVATE)) {
            return STATUS_BUFFER_TOO_SMALL;
        }
        GclWddmFillAdapterInfo(adapter, &info);
        RtlCopyMemory(pQueryAdapterInfo->pOutputData, &info, sizeof(info));
        return STATUS_SUCCESS;
    }

    default:
        return STATUS_NOT_SUPPORTED;
    }
}

static NTSTATUS
APIENTRY
GclWddmCreateDevice(
    _In_ CONST HANDLE hAdapter,
    _Inout_ DXGKARG_CREATEDEVICE *pCreateDevice
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    PGCL_WDDM_DEVICE dev;
    BOOLEAN isSystemDevice;

    if (adapter == NULL || pCreateDevice == NULL) {
        return STATUS_INVALID_PARAMETER;
    }

    /*
     * DXGKARG_CREATEDEVICE overlays [in] Flags and [out] pInfo in a union.
     * Read Flags BEFORE writing pInfo, and NEVER dereference incoming pInfo.
     */
    isSystemDevice = (BOOLEAN)(pCreateDevice->Flags.SystemDevice != 0u);

    dev = (PGCL_WDDM_DEVICE)ExAllocatePool2(
        POOL_FLAG_NON_PAGED,
        sizeof(GCL_WDDM_DEVICE),
        GCL_WDDM_TAG);
    if (dev == NULL) {
        return STATUS_NO_MEMORY;
    }

    dev->Adapter = adapter;
    dev->DxgkHandle = pCreateDevice->hDevice;
    dev->SystemDevice = isSystemDevice;

    RtlZeroMemory(&dev->DeviceInfo, sizeof(dev->DeviceInfo));
    dev->DeviceInfo.DmaBufferSize = 64u * 1024u;
    dev->DeviceInfo.DmaBufferSegmentSet =
        (adapter->SegPlan.paging_segment_id > 0u)
            ? (1u << (adapter->SegPlan.paging_segment_id - 1u))
            : 1u;
    dev->DeviceInfo.DmaBufferPrivateDataSize = 64u;
    dev->DeviceInfo.AllocationListSize = 256u;
    dev->DeviceInfo.PatchLocationListSize = 256u;

    pCreateDevice->hDevice = (HANDLE)dev;
    pCreateDevice->pInfo = &dev->DeviceInfo;
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmDestroyDevice(
    _In_ CONST HANDLE hDevice
    )
{
    if (hDevice != NULL) {
        ExFreePoolWithTag(hDevice, GCL_WDDM_TAG);
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmCreateAllocation(
    _In_ CONST HANDLE hAdapter,
    _Inout_ DXGKARG_CREATEALLOCATION *pCreateAllocation
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    ULONG i;
    ULONG segCount;
    ULONG validSegMask;

    if (adapter == NULL || pCreateAllocation == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (pCreateAllocation->NumAllocations > 0u &&
        pCreateAllocation->pAllocationInfo == NULL) {
        return STATUS_INVALID_PARAMETER;
    }

    segCount = (adapter->SegPlan.segment_count > 0u) ? adapter->SegPlan.segment_count : 1u;
    validSegMask = (segCount < 32u) ? ((1u << segCount) - 1u) : 0xFFFFFFFFu;

    for (i = 0; i < pCreateAllocation->NumAllocations; ++i) {
        DXGK_ALLOCATIONINFO *info = &pCreateAllocation->pAllocationInfo[i];
        PGCL_WDDM_ALLOCATION alloc;
        ULONGLONG reqBytes = (info->Size != 0) ? (ULONGLONG)info->Size : GCL_RS_WDDM_PAGE_64K;
        ULONG allocFlags = 0u;
        ULONG pref0;
        ULONG pref1;
        ULONG readSet;
        ULONG writeSet;
        ULONG evictSet;
        uint32_t rc;

        if (info->Flags.CpuVisible) {
            allocFlags |= GCL_RS_WDDM_ALLOC_CPU_VISIBLE;
        }
        if (info->Flags.Cached) {
            allocFlags |= GCL_RS_WDDM_ALLOC_CACHED;
        }
        if (info->Flags.Overlay) {
            allocFlags |= GCL_RS_WDDM_ALLOC_PRIMARY;
        }

        alloc = (PGCL_WDDM_ALLOCATION)ExAllocatePool2(
            POOL_FLAG_NON_PAGED,
            sizeof(GCL_WDDM_ALLOCATION),
            GCL_WDDM_TAG);
        if (alloc == NULL) {
            while (i > 0u) {
                --i;
                if (pCreateAllocation->pAllocationInfo[i].hAllocation != NULL) {
                    ExFreePoolWithTag(pCreateAllocation->pAllocationInfo[i].hAllocation, GCL_WDDM_TAG);
                    pCreateAllocation->pAllocationInfo[i].hAllocation = NULL;
                }
            }
            return STATUS_NO_MEMORY;
        }

        rc = gcl_rs_wddm_plan_allocation(
            reqBytes,
            allocFlags,
            adapter->VramBytes,
            &alloc->Plan);
        if (rc != GCL_RS_WDDM_OK) {
            ExFreePoolWithTag(alloc, GCL_WDDM_TAG);
            while (i > 0u) {
                --i;
                if (pCreateAllocation->pAllocationInfo[i].hAllocation != NULL) {
                    ExFreePoolWithTag(pCreateAllocation->pAllocationInfo[i].hAllocation, GCL_WDDM_TAG);
                    pCreateAllocation->pAllocationInfo[i].hAllocation = NULL;
                }
            }
            return STATUS_INVALID_PARAMETER;
        }

        alloc->Adapter = adapter;
        alloc->Flags = allocFlags;

        pref0 = (alloc->Plan.preferred_segment_id <= segCount) ? alloc->Plan.preferred_segment_id : 1u;
        pref1 = (alloc->Plan.fallback_segment_id <= segCount) ? alloc->Plan.fallback_segment_id : segCount;
        readSet = alloc->Plan.supported_read_segments & validSegMask;
        writeSet = alloc->Plan.supported_write_segments & validSegMask;
        evictSet = alloc->Plan.eviction_segments & validSegMask;
        if (readSet == 0u) {
            readSet = validSegMask;
        }
        if (writeSet == 0u) {
            writeSet = validSegMask;
        }

        info->Alignment = alloc->Plan.alignment;
        info->Size = (SIZE_T)alloc->Plan.aligned_size;
        info->PitchAlignedSize = 0;
        info->PreferredSegment.Value = 0;
        info->PreferredSegment.SegmentId0 = pref0;
        info->PreferredSegment.SegmentId1 = pref1;
        info->SupportedReadSegmentSet = readSet;
        info->SupportedWriteSegmentSet = writeSet;
        info->EvictionSegmentSet = evictSet;
        info->Flags.CpuVisible = alloc->Plan.cpu_visible ? 1u : 0u;
        info->Flags.Cached = alloc->Plan.cached ? 1u : 0u;
        info->hAllocation = (HANDLE)alloc;
    }

    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmDestroyAllocation(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_DESTROYALLOCATION *pDestroyAllocation
    )
{
    ULONG i;
    UNREFERENCED_PARAMETER(hAdapter);

    if (pDestroyAllocation == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (pDestroyAllocation->pAllocationList == NULL) {
        return STATUS_SUCCESS;
    }

    for (i = 0; i < pDestroyAllocation->NumAllocations; ++i) {
        if (pDestroyAllocation->pAllocationList[i] != NULL) {
            ExFreePoolWithTag(pDestroyAllocation->pAllocationList[i], GCL_WDDM_TAG);
        }
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmCreateContext(
    _In_ CONST HANDLE hDevice,
    _Inout_ DXGKARG_CREATECONTEXT *pCreateContext
    )
{
    PGCL_WDDM_DEVICE dev = (PGCL_WDDM_DEVICE)hDevice;
    PGCL_WDDM_CONTEXT ctx;
    struct gcl_rs_wddm_node_meta meta;

    if (dev == NULL || pCreateContext == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (gcl_rs_wddm_node_meta(pCreateContext->NodeOrdinal, &meta) != GCL_RS_WDDM_OK) {
        return STATUS_INVALID_PARAMETER;
    }

    ctx = (PGCL_WDDM_CONTEXT)ExAllocatePool2(
        POOL_FLAG_NON_PAGED,
        sizeof(GCL_WDDM_CONTEXT),
        GCL_WDDM_TAG);
    if (ctx == NULL) {
        return STATUS_NO_MEMORY;
    }

    ctx->Device = dev;
    ctx->NodeOrdinal = pCreateContext->NodeOrdinal;
    ctx->NodeMeta = meta;

    pCreateContext->hContext = (HANDLE)ctx;
    RtlZeroMemory(&pCreateContext->ContextInfo, sizeof(pCreateContext->ContextInfo));
    pCreateContext->ContextInfo.DmaBufferSize = 64u * 1024u;
    pCreateContext->ContextInfo.DmaBufferSegmentSet =
        (dev->Adapter != NULL && dev->Adapter->SegPlan.paging_segment_id > 0u)
            ? (1u << (dev->Adapter->SegPlan.paging_segment_id - 1u))
            : 1u;
    pCreateContext->ContextInfo.DmaBufferPrivateDataSize = 64u;
    pCreateContext->ContextInfo.AllocationListSize = 256u;
    pCreateContext->ContextInfo.PatchLocationListSize = 256u;
#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WDDM2_0)
    pCreateContext->ContextInfo.PagingCompanionNodeId = meta.paging_companion_node;
#endif
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmDestroyContext(
    _In_ CONST HANDLE hContext
    )
{
    if (hContext != NULL) {
        ExFreePoolWithTag(hContext, GCL_WDDM_TAG);
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmBuildPagingBuffer(
    _In_ CONST HANDLE hAdapter,
    _In_ DXGKARG_BUILDPAGINGBUFFER *pBuildPagingBuffer
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pBuildPagingBuffer == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}

typedef struct _GCL_WDDM_FENCE_SYNC_CTX {
    PGCL_WDDM_ADAPTER               Adapter;
    DXGKARGCB_NOTIFY_INTERRUPT_DATA NotifyData;
} GCL_WDDM_FENCE_SYNC_CTX, *PGCL_WDDM_FENCE_SYNC_CTX;

static BOOLEAN
GclWddmSignalFenceSync(
    _In_ PVOID SynchronizeContext
    )
{
    PGCL_WDDM_FENCE_SYNC_CTX ctx = (PGCL_WDDM_FENCE_SYNC_CTX)SynchronizeContext;

    if (ctx == NULL || ctx->Adapter == NULL ||
        ctx->Adapter->DxgkInterface.DeviceHandle == NULL) {
        return FALSE;
    }

    if (ctx->Adapter->DxgkInterface.DxgkCbNotifyInterrupt != NULL) {
        ctx->Adapter->DxgkInterface.DxgkCbNotifyInterrupt(
            ctx->Adapter->DxgkInterface.DeviceHandle,
            &ctx->NotifyData);
    }
    if (ctx->Adapter->DxgkInterface.DxgkCbQueueDpc != NULL) {
        (VOID)ctx->Adapter->DxgkInterface.DxgkCbQueueDpc(
            ctx->Adapter->DxgkInterface.DeviceHandle);
    }
    return TRUE;
}

static NTSTATUS
APIENTRY
GclWddmSubmitCommand(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_SUBMITCOMMAND *pSubmitCommand
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    UINT nodeOrdinal;

    if (adapter == NULL || pSubmitCommand == NULL) {
        return STATUS_INVALID_PARAMETER;
    }

    if (pSubmitCommand->hContext != NULL) {
        nodeOrdinal = ((PGCL_WDDM_CONTEXT)pSubmitCommand->hContext)->NodeOrdinal;
    } else {
        nodeOrdinal = pSubmitCommand->NodeOrdinal;
    }

    InterlockedExchange(&adapter->LastSubmittedFence, (LONG)pSubmitCommand->SubmissionFenceId);
    InterlockedExchange(&adapter->CompletedFence, (LONG)pSubmitCommand->SubmissionFenceId);
    if (nodeOrdinal < GCL_RS_WDDM_NODE_COUNT) {
        InterlockedExchange(
            &adapter->DmaNodeCompletedFence[nodeOrdinal],
            (LONG)pSubmitCommand->SubmissionFenceId);
    }

    /*
     * DxgkDdiSubmitCommand runs at DISPATCH_LEVEL, while DxgkCbNotifyInterrupt
     * must run at DIRQL. Synchronize with the ISR via DxgkCbSynchronizeExecution
     * so dxgkrnl receives immediate DMA completion instead of hitting TDR.
     */
    if (adapter->DxgkInterface.DxgkCbSynchronizeExecution != NULL &&
        adapter->DxgkInterface.DeviceHandle != NULL) {
        GCL_WDDM_FENCE_SYNC_CTX syncCtx;
        BOOLEAN syncRet = FALSE;

        RtlZeroMemory(&syncCtx, sizeof(syncCtx));
        syncCtx.Adapter = adapter;
        syncCtx.NotifyData.InterruptType = DXGK_INTERRUPT_DMA_COMPLETED;
        syncCtx.NotifyData.DmaCompleted.SubmissionFenceId = pSubmitCommand->SubmissionFenceId;
        syncCtx.NotifyData.DmaCompleted.NodeOrdinal = nodeOrdinal;
        syncCtx.NotifyData.DmaCompleted.EngineOrdinal = pSubmitCommand->EngineOrdinal;

        (VOID)adapter->DxgkInterface.DxgkCbSynchronizeExecution(
            adapter->DxgkInterface.DeviceHandle,
            GclWddmSignalFenceSync,
            &syncCtx,
            0u,
            &syncRet);
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmPreemptCommand(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_PREEMPTCOMMAND *pPreemptCommand
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    UINT lastCompleted;

    if (adapter == NULL || pPreemptCommand == NULL) {
        return STATUS_INVALID_PARAMETER;
    }

    if (pPreemptCommand->NodeOrdinal < GCL_RS_WDDM_NODE_COUNT) {
        lastCompleted = (UINT)InterlockedCompareExchange(
            &adapter->DmaNodeCompletedFence[pPreemptCommand->NodeOrdinal], 0, 0);
    } else {
        lastCompleted = (UINT)InterlockedCompareExchange(&adapter->CompletedFence, 0, 0);
    }

    if (adapter->DxgkInterface.DxgkCbSynchronizeExecution != NULL &&
        adapter->DxgkInterface.DeviceHandle != NULL) {
        GCL_WDDM_FENCE_SYNC_CTX syncCtx;
        BOOLEAN syncRet = FALSE;

        RtlZeroMemory(&syncCtx, sizeof(syncCtx));
        syncCtx.Adapter = adapter;
        syncCtx.NotifyData.InterruptType = DXGK_INTERRUPT_DMA_PREEMPTED;
        syncCtx.NotifyData.DmaPreempted.PreemptionFenceId = pPreemptCommand->PreemptionFenceId;
        syncCtx.NotifyData.DmaPreempted.LastCompletedFenceId = lastCompleted;
        syncCtx.NotifyData.DmaPreempted.NodeOrdinal = pPreemptCommand->NodeOrdinal;
        syncCtx.NotifyData.DmaPreempted.EngineOrdinal = pPreemptCommand->EngineOrdinal;

        (VOID)adapter->DxgkInterface.DxgkCbSynchronizeExecution(
            adapter->DxgkInterface.DeviceHandle,
            GclWddmSignalFenceSync,
            &syncCtx,
            0u,
            &syncRet);
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmResetFromTimeout(
    _In_ CONST HANDLE hAdapter
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmRestartFromTimeout(
    _In_ CONST HANDLE hAdapter
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    return STATUS_SUCCESS;
}

static NTSTATUS
GclWddmQueryChildRelations(
    _In_ CONST PVOID MiniportDeviceContext,
    _Inout_updates_bytes_(ChildRelationsSize) PDXGK_CHILD_DESCRIPTOR ChildRelations,
    _In_ ULONG ChildRelationsSize
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)MiniportDeviceContext;
    if (adapter == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (ChildRelations != NULL && ChildRelationsSize >= sizeof(DXGK_CHILD_DESCRIPTOR)) {
        RtlZeroMemory(ChildRelations, ChildRelationsSize);
        if (adapter->NumVidPnTargets > 0u) {
            ChildRelations[0].ChildDeviceType = TypeVideoOutput;
            ChildRelations[0].ChildCapabilities.Type.VideoOutput.InterfaceTechnology =
                D3DKMDT_VOT_DISPLAYPORT_EXTERNAL;
            ChildRelations[0].ChildCapabilities.Type.VideoOutput.MonitorOrientationAwareness =
                D3DKMDT_MOA_NONE;
            ChildRelations[0].ChildCapabilities.Type.VideoOutput.SupportsSdtvModes = FALSE;
            ChildRelations[0].ChildCapabilities.HpdAwareness = HpdAwarenessAlwaysConnected;
            ChildRelations[0].AcpiUid = 0u;
            ChildRelations[0].ChildUid = GCL_WDDM_CHILD_UID;
        }
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
GclWddmQueryChildStatus(
    _In_ CONST PVOID MiniportDeviceContext,
    _Inout_ PDXGK_CHILD_STATUS ChildStatus,
    _In_ BOOLEAN NonDestructiveOnly
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)MiniportDeviceContext;
    UNREFERENCED_PARAMETER(NonDestructiveOnly);
    if (adapter == NULL || ChildStatus == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (ChildStatus->Type == StatusConnection) {
        ChildStatus->HotPlug.Connected =
            (adapter->NumVidPnTargets > 0u && ChildStatus->ChildUid == GCL_WDDM_CHILD_UID)
                ? TRUE
                : FALSE;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
GclWddmQueryDeviceDescriptor(
    _In_ CONST PVOID MiniportDeviceContext,
    _In_ ULONG ChildUid,
    _Inout_ PDXGK_DEVICE_DESCRIPTOR DeviceDescriptor
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)MiniportDeviceContext;
    ULONG remaining;
    ULONG toCopy;

    if (adapter == NULL || DeviceDescriptor == NULL || DeviceDescriptor->DescriptorBuffer == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (ChildUid != GCL_WDDM_CHILD_UID || !adapter->EdidValid ||
        DeviceDescriptor->DescriptorOffset >= GCL_RS_VIDPN_EDID_BYTES) {
        return STATUS_MONITOR_NO_MORE_DESCRIPTOR_DATA;
    }

    remaining = GCL_RS_VIDPN_EDID_BYTES - DeviceDescriptor->DescriptorOffset;
    toCopy = (DeviceDescriptor->DescriptorLength < remaining)
        ? DeviceDescriptor->DescriptorLength
        : remaining;
    RtlCopyMemory(
        DeviceDescriptor->DescriptorBuffer,
        &adapter->EdidBlock[DeviceDescriptor->DescriptorOffset],
        toCopy);
    DeviceDescriptor->DescriptorLength = toCopy;
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmIsSupportedVidPn(
    _In_ CONST HANDLE hAdapter,
    _Inout_ DXGKARG_ISSUPPORTEDVIDPN *pIsSupportedVidPn
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    struct gcl_rs_vidpn_mode_plan plan;
    uint32_t rc;

    if (adapter == NULL || pIsSupportedVidPn == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (adapter->NumVidPnSources == 0u || adapter->NumVidPnTargets == 0u) {
        pIsSupportedVidPn->IsVidPnSupported = FALSE;
        return STATUS_SUCCESS;
    }

    rc = gcl_rs_vidpn_validate_path(
        adapter->VsyncState.source_id,
        (adapter->VsyncState.target_id == GCL_WDDM_CHILD_UID) ? 0u : adapter->VsyncState.target_id,
        adapter->NumVidPnSources,
        adapter->NumVidPnTargets,
        adapter->ActiveMode.width,
        adapter->ActiveMode.height,
        adapter->ActiveMode.refresh_hz,
        adapter->ActiveMode.pixel_format,
        &plan);
    pIsSupportedVidPn->IsVidPnSupported = (rc == GCL_RS_VIDPN_OK) ? TRUE : FALSE;
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmRecommendFunctionalVidPn(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_RECOMMENDFUNCTIONALVIDPN *CONST pRecommendFunctionalVidPn
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;

    if (adapter == NULL || pRecommendFunctionalVidPn == NULL) {
        return STATUS_INVALID_PARAMETER;
    }

    /*
     * Do not return STATUS_SUCCESS without populating hRecommendedFunctionalVidPn
     * via pDxgkVidPnInterface, as an empty functional VidPn confuses VidPnMgr.
     */
    return STATUS_GRAPHICS_NO_RECOMMENDED_FUNCTIONAL_VIDPN;
}

static NTSTATUS
APIENTRY
GclWddmEnumVidPnCofuncModality(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_ENUMVIDPNCOFUNCMODALITY *CONST pEnumCofuncModality
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    struct gcl_rs_vidpn_mode_plan plan;
    uint32_t i;
    uint32_t count;

    if (adapter == NULL || pEnumCofuncModality == NULL) {
        return STATUS_INVALID_PARAMETER;
    }

    count = gcl_rs_vidpn_mode_count();
    for (i = 0; i < count; ++i) {
        if (gcl_rs_vidpn_get_mode(i, GCL_RS_VIDPN_FMT_B8G8R8A8_UNORM, &plan) != GCL_RS_VIDPN_OK) {
            return STATUS_UNSUCCESSFUL;
        }
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmSetVidPnSourceAddress(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_SETVIDPNSOURCEADDRESS *pSetVidPnSourceAddress
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    if (adapter == NULL || pSetVidPnSourceAddress == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (adapter->NumVidPnSources > 0u &&
        pSetVidPnSourceAddress->VidPnSourceId >= adapter->NumVidPnSources) {
        return STATUS_INVALID_PARAMETER;
    }

    gcl_rs_vidpn_record_flip(
        &adapter->VsyncState,
        (uint64_t)pSetVidPnSourceAddress->PrimaryAddress.QuadPart,
        1u);
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmSetVidPnSourceVisibility(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_SETVIDPNSOURCEVISIBILITY *pSetVidPnSourceVisibility
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    if (adapter == NULL || pSetVidPnSourceVisibility == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (adapter->NumVidPnSources > 0u &&
        pSetVidPnSourceVisibility->VidPnSourceId >= adapter->NumVidPnSources) {
        return STATUS_INVALID_PARAMETER;
    }

    adapter->VsyncState.visible = pSetVidPnSourceVisibility->Visible ? 1u : 0u;
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmCommitVidPn(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_COMMITVIDPN *CONST pCommitVidPn
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    struct gcl_rs_vidpn_mode_plan plan;
    uint32_t rc;

    if (adapter == NULL || pCommitVidPn == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (adapter->NumVidPnSources == 0u || adapter->NumVidPnTargets == 0u) {
        return STATUS_SUCCESS;
    }

    rc = gcl_rs_vidpn_validate_path(
        adapter->VsyncState.source_id,
        (adapter->VsyncState.target_id == GCL_WDDM_CHILD_UID) ? 0u : adapter->VsyncState.target_id,
        adapter->NumVidPnSources,
        adapter->NumVidPnTargets,
        adapter->ActiveMode.width,
        adapter->ActiveMode.height,
        adapter->ActiveMode.refresh_hz,
        adapter->ActiveMode.pixel_format,
        &plan);
    if (rc != GCL_RS_VIDPN_OK) {
        return STATUS_GRAPHICS_INVALID_VIDPN_TOPOLOGY;
    }

    adapter->ActiveMode = plan;
    rc = gcl_rs_vidpn_build_edid(
        plan.width,
        plan.height,
        plan.refresh_hz,
        adapter->EdidBlock,
        sizeof(adapter->EdidBlock));
    adapter->EdidValid = (rc == GCL_RS_VIDPN_OK) ? TRUE : FALSE;
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmUpdateActiveVidPnPresentPath(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_UPDATEACTIVEVIDPNPRESENTPATH *CONST pUpdateActiveVidPnPresentPath
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    if (adapter == NULL || pUpdateActiveVidPnPresentPath == NULL) {
        return STATUS_INVALID_PARAMETER;
    }

    adapter->VsyncState.source_id =
        pUpdateActiveVidPnPresentPath->VidPnPresentPathInfo.VidPnSourceId;
    adapter->VsyncState.target_id =
        pUpdateActiveVidPnPresentPath->VidPnPresentPathInfo.VidPnTargetId;
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmPresent(
    _In_ CONST HANDLE hContext,
    _Inout_ DXGKARG_PRESENT *pPresent
    )
{
    PGCL_WDDM_CONTEXT ctx = (PGCL_WDDM_CONTEXT)hContext;
    PGCL_WDDM_ADAPTER adapter;

    if (ctx == NULL || ctx->Device == NULL || ctx->Device->Adapter == NULL || pPresent == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    adapter = ctx->Device->Adapter;
    gcl_rs_vidpn_record_flip(
        &adapter->VsyncState,
        adapter->VsyncState.primary_phys_addr,
        0u);
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmRender(
    _In_ CONST HANDLE hContext,
    _Inout_ DXGKARG_RENDER *pRender
    )
{
    PGCL_WDDM_CONTEXT ctx = (PGCL_WDDM_CONTEXT)hContext;
    PGCL_WDDM_ADAPTER adapter;
    LONG fence;

    if (ctx == NULL || ctx->Device == NULL || ctx->Device->Adapter == NULL || pRender == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    adapter = ctx->Device->Adapter;
    fence = InterlockedIncrement(&adapter->LastSubmittedFence);
    InterlockedExchange(&adapter->CompletedFence, fence);
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmControlInterrupt(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGK_INTERRUPT_TYPE InterruptType,
    _In_ BOOLEAN EnableInterrupt
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    if (adapter == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (InterruptType == DXGK_INTERRUPT_CRTC_VSYNC) {
        adapter->VsyncState.vsync_enabled = EnableInterrupt ? 1u : 0u;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
GclWddmSetPowerState(
    _In_ CONST PVOID MiniportDeviceContext,
    _In_ ULONG DeviceUid,
    _In_ DEVICE_POWER_STATE DevicePowerState,
    _In_ POWER_ACTION ActionType
    )
{
    UNREFERENCED_PARAMETER(MiniportDeviceContext);
    UNREFERENCED_PARAMETER(DeviceUid);
    UNREFERENCED_PARAMETER(DevicePowerState);
    UNREFERENCED_PARAMETER(ActionType);
    return STATUS_SUCCESS;
}

static NTSTATUS
GclWddmNotifyAcpiEvent(
    _In_ CONST PVOID MiniportDeviceContext,
    _In_ DXGK_EVENT_TYPE EventType,
    _In_ ULONG Event,
    _In_ PVOID Argument,
    _Out_ PULONG AcpiFlags
    )
{
    UNREFERENCED_PARAMETER(MiniportDeviceContext);
    UNREFERENCED_PARAMETER(EventType);
    UNREFERENCED_PARAMETER(Event);
    UNREFERENCED_PARAMETER(Argument);
    if (AcpiFlags != NULL) {
        *AcpiFlags = 0u;
    }
    return STATUS_SUCCESS;
}

static BOOLEAN
GclWddmInterruptRoutine(
    _In_ CONST PVOID MiniportDeviceContext,
    _In_ ULONG MessageNumber
    )
{
    UNREFERENCED_PARAMETER(MiniportDeviceContext);
    UNREFERENCED_PARAMETER(MessageNumber);
    return FALSE;
}

static VOID
GclWddmDpcRoutine(
    _In_ CONST PVOID MiniportDeviceContext
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)MiniportDeviceContext;
    if (adapter != NULL &&
        adapter->DxgkInterface.DxgkCbNotifyDpc != NULL &&
        adapter->DxgkInterface.DeviceHandle != NULL) {
        adapter->DxgkInterface.DxgkCbNotifyDpc(adapter->DxgkInterface.DeviceHandle);
    }
}

static VOID
GclWddmUnload(
    VOID
    )
{
    if (g_GclWddmProcNotifyRegistered) {
        (VOID)PsSetCreateProcessNotifyRoutine(GclWddmProcessNotifyCallback, TRUE);
        g_GclWddmProcNotifyRegistered = FALSE;
    }
}

static NTSTATUS
GclWddmDispatchIoRequest(
    _In_ CONST PVOID MiniportDeviceContext,
    _In_ ULONG VidPnSourceId,
    _In_ PVIDEO_REQUEST_PACKET VideoRequestPacket
    )
{
    UNREFERENCED_PARAMETER(MiniportDeviceContext);
    UNREFERENCED_PARAMETER(VidPnSourceId);
    UNREFERENCED_PARAMETER(VideoRequestPacket);
    return STATUS_NOT_SUPPORTED;
}

static VOID
GclWddmResetDevice(
    _In_ CONST PVOID MiniportDeviceContext
    )
{
    UNREFERENCED_PARAMETER(MiniportDeviceContext);
}

static NTSTATUS
GclWddmQueryInterface(
    _In_ CONST PVOID MiniportDeviceContext,
    _In_ PQUERY_INTERFACE QueryInterface
    )
{
    UNREFERENCED_PARAMETER(MiniportDeviceContext);
    UNREFERENCED_PARAMETER(QueryInterface);
    return STATUS_NOT_SUPPORTED;
}

static VOID
GclWddmControlEtwLogging(
    _In_ BOOLEAN Enable,
    _In_ ULONG Flags,
    _In_ UCHAR Level
    )
{
    UNREFERENCED_PARAMETER(Enable);
    UNREFERENCED_PARAMETER(Flags);
    UNREFERENCED_PARAMETER(Level);
}

static NTSTATUS
APIENTRY
GclWddmDescribeAllocation(
    _In_ CONST HANDLE hAdapter,
    _Inout_ DXGKARG_DESCRIBEALLOCATION *pDescribeAllocation
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    if (adapter == NULL || pDescribeAllocation == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    pDescribeAllocation->Width = (adapter->ActiveMode.width != 0u) ? adapter->ActiveMode.width : 1920u;
    pDescribeAllocation->Height = (adapter->ActiveMode.height != 0u) ? adapter->ActiveMode.height : 1080u;
    pDescribeAllocation->Format = D3DDDIFMT_A8R8G8B8;
    pDescribeAllocation->MultisampleMethod.NumSamples = 0u;
    pDescribeAllocation->MultisampleMethod.NumQualityLevels = 0u;
    pDescribeAllocation->RefreshRate.Numerator =
        (adapter->ActiveMode.refresh_hz != 0u) ? adapter->ActiveMode.refresh_hz : 60u;
    pDescribeAllocation->RefreshRate.Denominator = 1u;
    pDescribeAllocation->PrivateDriverFormatAttribute = 0u;
#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WIN8)
    pDescribeAllocation->Flags.Value = 0u;
    pDescribeAllocation->Rotation = D3DDDI_ROTATION_IDENTITY;
#endif
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmGetStandardAllocationDriverData(
    _In_ CONST HANDLE hAdapter,
    _Inout_ DXGKARG_GETSTANDARDALLOCATIONDRIVERDATA *pGetStandardAllocationDriverData
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pGetStandardAllocationDriverData == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (pGetStandardAllocationDriverData->pAllocationPrivateDriverData == NULL) {
        pGetStandardAllocationDriverData->AllocationPrivateDriverDataSize = 0u;
    }
    if (pGetStandardAllocationDriverData->pResourcePrivateDriverData == NULL) {
        pGetStandardAllocationDriverData->ResourcePrivateDriverDataSize = 0u;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmAcquireSwizzlingRange(
    _In_ CONST HANDLE hAdapter,
    _Inout_ DXGKARG_ACQUIRESWIZZLINGRANGE *pAcquireSwizzlingRange
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pAcquireSwizzlingRange == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmReleaseSwizzlingRange(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_RELEASESWIZZLINGRANGE *pReleaseSwizzlingRange
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pReleaseSwizzlingRange == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmPatch(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_PATCH *pPatch
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pPatch == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmSetPalette(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_SETPALETTE *pSetPalette
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pSetPalette == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmSetPointerPosition(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_SETPOINTERPOSITION *pSetPointerPosition
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pSetPointerPosition == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmSetPointerShape(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_SETPOINTERSHAPE *pSetPointerShape
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pSetPointerShape == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmCollectDbgInfo(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_COLLECTDBGINFO *pCollectDbgInfo
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pCollectDbgInfo == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmQueryCurrentFence(
    _In_ CONST HANDLE hAdapter,
    _Inout_ DXGKARG_QUERYCURRENTFENCE *pCurrentFence
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    if (adapter == NULL || pCurrentFence == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (pCurrentFence->NodeOrdinal < GCL_RS_WDDM_NODE_COUNT) {
        pCurrentFence->CurrentFence = (UINT)InterlockedCompareExchange(
            &adapter->DmaNodeCompletedFence[pCurrentFence->NodeOrdinal], 0, 0);
    } else {
        pCurrentFence->CurrentFence = (UINT)InterlockedCompareExchange(
            &adapter->CompletedFence, 0, 0);
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmRecommendMonitorModes(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_RECOMMENDMONITORMODES *CONST pRecommendMonitorModes
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pRecommendMonitorModes == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmRecommendVidPnTopology(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_RECOMMENDVIDPNTOPOLOGY *CONST pRecommendVidPnTopology
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pRecommendVidPnTopology == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_GRAPHICS_NO_RECOMMENDED_VIDPN_TOPOLOGY;
}

static NTSTATUS
APIENTRY
GclWddmGetScanLine(
    _In_ CONST HANDLE hAdapter,
    _Inout_ DXGKARG_GETSCANLINE *pGetScanLine
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pGetScanLine == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    pGetScanLine->InVerticalBlank = TRUE;
    pGetScanLine->ScanLine = 0u;
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmStopCapture(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_STOPCAPTURE *pStopCapture
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pStopCapture == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmOpenAllocation(
    _In_ CONST HANDLE hDevice,
    _In_ CONST DXGKARG_OPENALLOCATION *pOpenAllocation
    )
{
    ULONG i;
    UNREFERENCED_PARAMETER(hDevice);
    if (pOpenAllocation == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    for (i = 0u; i < pOpenAllocation->NumAllocations; ++i) {
        if (pOpenAllocation->pOpenAllocation != NULL) {
            pOpenAllocation->pOpenAllocation[i].hDeviceSpecificAllocation =
                (HANDLE)(ULONG_PTR)pOpenAllocation->pOpenAllocation[i].hAllocation;
        }
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmCloseAllocation(
    _In_ CONST HANDLE hDevice,
    _In_ CONST DXGKARG_CLOSEALLOCATION *pCloseAllocation
    )
{
    UNREFERENCED_PARAMETER(hDevice);
    if (pCloseAllocation == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmSetDisplayPrivateDriverFormat(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_SETDISPLAYPRIVATEDRIVERFORMAT *pSetDisplayPrivateDriverFormat
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pSetDisplayPrivateDriverFormat == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}

#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WIN7)
static NTSTATUS
APIENTRY
GclWddmQueryVidPnHWCapability(
    _In_ CONST HANDLE hAdapter,
    _Inout_ DXGKARG_QUERYVIDPNHWCAPABILITY *pVidPnHWCaps
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pVidPnHWCaps == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    RtlZeroMemory(&pVidPnHWCaps->VidPnHWCaps, sizeof(pVidPnHWCaps->VidPnHWCaps));
    return STATUS_SUCCESS;
}
#endif

#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WIN8)
static NTSTATUS
APIENTRY
GclWddmSetPowerComponentFState(
    _In_ CONST HANDLE DriverContext,
    _In_ UINT ComponentIndex,
    _In_ UINT FState
    )
{
    UNREFERENCED_PARAMETER(DriverContext);
    UNREFERENCED_PARAMETER(ComponentIndex);
    UNREFERENCED_PARAMETER(FState);
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmQueryDependentEngineGroup(
    _In_ CONST HANDLE hAdapter,
    _Inout_ DXGKARG_QUERYDEPENDENTENGINEGROUP *pQueryDependentEngineGroup
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pQueryDependentEngineGroup == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    pQueryDependentEngineGroup->DependentNodeOrdinalMask =
        (pQueryDependentEngineGroup->NodeOrdinal < 64u)
            ? (1ULL << pQueryDependentEngineGroup->NodeOrdinal)
            : 1ULL;
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmQueryEngineStatus(
    _In_ CONST HANDLE hAdapter,
    _Inout_ DXGKARG_QUERYENGINESTATUS *pQueryEngineStatus
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pQueryEngineStatus == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    pQueryEngineStatus->EngineStatus.Value = 0u;
    pQueryEngineStatus->EngineStatus.Responsive = 1u;
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmResetEngine(
    _In_ CONST HANDLE hAdapter,
    _Inout_ DXGKARG_RESETENGINE *pResetEngine
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pResetEngine == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    pResetEngine->LastAbortedFenceId = 0u;
    return STATUS_SUCCESS;
}

static NTSTATUS
GclWddmStopDeviceAndReleasePostDisplayOwnership(
    _In_ PVOID MiniportDeviceContext,
    _In_ D3DDDI_VIDEO_PRESENT_TARGET_ID TargetId,
    _Out_ PDXGK_DISPLAY_INFORMATION DisplayInfo
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)MiniportDeviceContext;
    if (DisplayInfo != NULL) {
        RtlZeroMemory(DisplayInfo, sizeof(*DisplayInfo));
        if (adapter != NULL) {
            DisplayInfo->Width = (adapter->ActiveMode.width != 0u) ? adapter->ActiveMode.width : 1920u;
            DisplayInfo->Height = (adapter->ActiveMode.height != 0u) ? adapter->ActiveMode.height : 1080u;
            DisplayInfo->Pitch = DisplayInfo->Width * 4u;
            DisplayInfo->ColorFormat = D3DDDIFMT_A8R8G8B8;
            DisplayInfo->PhysicAddress = adapter->Bar1Phys;
            DisplayInfo->TargetId = (TargetId != 0u) ? TargetId : GCL_WDDM_CHILD_UID;
            DisplayInfo->AcpiId = 0u;
        }
    }
    if (adapter != NULL) {
        GclWddmUnregisterAdapter(adapter);
        GclWddmHwBridgeTeardown(&adapter->HwBridge);
        GclWddmUnmapBar0(adapter);
        adapter->Started = FALSE;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
GclWddmSystemDisplayEnable(
    _In_ PVOID MiniportDeviceContext,
    _In_ D3DDDI_VIDEO_PRESENT_TARGET_ID TargetId,
    _In_ PDXGKARG_SYSTEM_DISPLAY_ENABLE_FLAGS Flags,
    _Out_ UINT *Width,
    _Out_ UINT *Height,
    _Out_ D3DDDIFORMAT *ColorFormat
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)MiniportDeviceContext;
    UNREFERENCED_PARAMETER(TargetId);
    UNREFERENCED_PARAMETER(Flags);
    if (Width != NULL) {
        *Width = (adapter != NULL && adapter->ActiveMode.width != 0u) ? adapter->ActiveMode.width : 1920u;
    }
    if (Height != NULL) {
        *Height = (adapter != NULL && adapter->ActiveMode.height != 0u) ? adapter->ActiveMode.height : 1080u;
    }
    if (ColorFormat != NULL) {
        *ColorFormat = D3DDDIFMT_A8R8G8B8;
    }
    return STATUS_SUCCESS;
}

static VOID
GclWddmSystemDisplayWrite(
    _In_ PVOID MiniportDeviceContext,
    _In_reads_bytes_(SourceHeight * SourceStride) PVOID Source,
    _In_ UINT SourceWidth,
    _In_ UINT SourceHeight,
    _In_ UINT SourceStride,
    _In_ UINT PositionX,
    _In_ UINT PositionY
    )
{
    UNREFERENCED_PARAMETER(MiniportDeviceContext);
    UNREFERENCED_PARAMETER(Source);
    UNREFERENCED_PARAMETER(SourceWidth);
    UNREFERENCED_PARAMETER(SourceHeight);
    UNREFERENCED_PARAMETER(SourceStride);
    UNREFERENCED_PARAMETER(PositionX);
    UNREFERENCED_PARAMETER(PositionY);
}

static NTSTATUS
APIENTRY
GclWddmCancelCommand(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_CANCELCOMMAND *pCancelCommand
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pCancelCommand == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
GclWddmGetChildContainerId(
    _In_ PVOID MiniportDeviceContext,
    _In_ ULONG ChildUid,
    _Inout_ PDXGK_CHILD_CONTAINER_ID ContainerId
    )
{
    UNREFERENCED_PARAMETER(MiniportDeviceContext);
    UNREFERENCED_PARAMETER(ChildUid);
    UNREFERENCED_PARAMETER(ContainerId);
    return STATUS_NOT_SUPPORTED;
}

static NTSTATUS
APIENTRY
GclWddmPowerRuntimeControlRequest(
    _In_ CONST HANDLE DriverContext,
    _In_ LPCGUID PowerControlCode,
    _In_opt_ PVOID InBuffer,
    _In_ SIZE_T InBufferSize,
    _Out_opt_ PVOID OutBuffer,
    _In_ SIZE_T OutBufferSize,
    _Out_opt_ PSIZE_T BytesReturned
    )
{
    UNREFERENCED_PARAMETER(DriverContext);
    UNREFERENCED_PARAMETER(PowerControlCode);
    UNREFERENCED_PARAMETER(InBuffer);
    UNREFERENCED_PARAMETER(InBufferSize);
    UNREFERENCED_PARAMETER(OutBuffer);
    UNREFERENCED_PARAMETER(OutBufferSize);
    if (BytesReturned != NULL) {
        *BytesReturned = 0u;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
GclWddmNotifySurpriseRemoval(
    _In_ PVOID MiniportDeviceContext,
    _In_ DXGK_SURPRISE_REMOVAL_TYPE RemovalType
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)MiniportDeviceContext;
    UNREFERENCED_PARAMETER(RemovalType);
    if (adapter != NULL) {
        GclWddmHwBridgeTeardown(&adapter->HwBridge);
        GclWddmUnmapBar0(adapter);
        adapter->Started = FALSE;
    }
    return STATUS_SUCCESS;
}
#endif

#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WDDM1_3)
static NTSTATUS
APIENTRY
GclWddmGetNodeMetadata(
    _In_ CONST HANDLE hAdapter,
    _In_ UINT NodeOrdinalAndAdapterIndex,
    _Out_ DXGKARG_GETNODEMETADATA *pGetNodeMetadata
    )
{
    struct gcl_rs_wddm_node_meta meta;
    UINT nodeOrdinal = NodeOrdinalAndAdapterIndex & 0xFFFFu;
    UNREFERENCED_PARAMETER(hAdapter);
    if (pGetNodeMetadata == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    RtlZeroMemory(pGetNodeMetadata, sizeof(*pGetNodeMetadata));
    if (gcl_rs_wddm_node_meta(nodeOrdinal, &meta) != GCL_RS_WDDM_OK) {
        return STATUS_INVALID_PARAMETER;
    }
    pGetNodeMetadata->EngineType = (DXGK_ENGINE_TYPE)meta.engine_type;
    if (meta.engine_type == 1u) {
        RtlCopyMemory(pGetNodeMetadata->FriendlyName, L"GCL6 3D", sizeof(L"GCL6 3D"));
    } else if (meta.engine_type == 4u) {
        RtlCopyMemory(pGetNodeMetadata->FriendlyName, L"GCL6 Copy", sizeof(L"GCL6 Copy"));
    } else {
        RtlCopyMemory(pGetNodeMetadata->FriendlyName, L"GCL6 Compute", sizeof(L"GCL6 Compute"));
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmSetPowerPState(
    _In_ CONST HANDLE DriverContext,
    _In_ UINT ComponentIndex,
    _In_ UINT RequestedComponentPState
    )
{
    UNREFERENCED_PARAMETER(DriverContext);
    UNREFERENCED_PARAMETER(ComponentIndex);
    UNREFERENCED_PARAMETER(RequestedComponentPState);
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmControlInterrupt2(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_CONTROLINTERRUPT2 InterruptControl
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    if (adapter == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (InterruptControl.InterruptType == DXGK_INTERRUPT_CRTC_VSYNC) {
        adapter->VsyncState.vsync_enabled =
            (InterruptControl.InterruptState == DXGK_INTERRUPT_ENABLE) ? 1u : 0u;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmCalibrateGpuClock(
    _In_ CONST HANDLE hAdapter,
    _In_ UINT32 NodeOrdinal,
    _In_ UINT32 EngineOrdinal,
    _Out_ DXGKARG_CALIBRATEGPUCLOCK *pClockCalibration
    )
{
    LARGE_INTEGER qpcNow;
    UNREFERENCED_PARAMETER(hAdapter);
    UNREFERENCED_PARAMETER(NodeOrdinal);
    UNREFERENCED_PARAMETER(EngineOrdinal);
    if (pClockCalibration == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    qpcNow = KeQueryPerformanceCounter(NULL);
    pClockCalibration->GpuClockCounter = (ULONGLONG)qpcNow.QuadPart;
    pClockCalibration->CpuClockCounter = (ULONGLONG)qpcNow.QuadPart;
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmFormatHistoryBuffer(
    _In_ CONST HANDLE hContext,
    _In_ DXGKARG_FORMATHISTORYBUFFER *pFormatData
    )
{
    UNREFERENCED_PARAMETER(hContext);
    if (pFormatData == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}
#endif

static NTSTATUS
GclWddmDispatchComputeIoctl(
    _In_ PGCL_WDDM_ADAPTER Adapter,
    _In_ ULONG IoctlCode,
    _In_reads_bytes_opt_(InBytes) CONST VOID *InBuf,
    _In_ ULONG InBytes,
    _Out_writes_bytes_opt_(OutBytes) PVOID OutBuf,
    _In_ ULONG OutBytes,
    _Out_ PULONG BytesWritten
    )
{
    if (BytesWritten != NULL) {
        *BytesWritten = 0u;
    }
    if (Adapter == NULL) {
        return STATUS_INVALID_PARAMETER;
    }

    switch (IoctlCode) {
    case IOCTL_GCL6_GET_INFO: {
        GCL6_WDDM_DEVICE_INFO info;
        ULONGLONG hwVram;
        if (OutBuf == NULL || OutBytes < sizeof(GCL6_WDDM_DEVICE_INFO)) {
            return STATUS_BUFFER_TOO_SMALL;
        }
        RtlZeroMemory(&info, sizeof(info));
        info.Magic = GCL_WDDM_ESCAPE_MAGIC;
        info.WddmUnified = 1u;
        info.VendorId = Adapter->VendorId;
        info.DeviceId = Adapter->DeviceId;
        info.SubsysId = Adapter->SubsysId;
        info.Boot0 = Adapter->Boot0;
        info.PciDomain = Adapter->PciDomain;
        info.PciBus = Adapter->PciBus;
        info.PciDev = Adapter->PciDev;
        info.PciFunc = Adapter->PciFunc;
        info.HwReady = GclWddmHwBridgeIsReady(Adapter->HwBridge) ? 1u : 0u;
        hwVram = GclWddmHwBridgeGetVramBytes(Adapter->HwBridge);
        info.VramBytes = (hwVram != 0ULL) ? hwVram : Adapter->Caps.vram_bytes;
        info.Bar0Len = (ULONGLONG)Adapter->Bar0Len;
        info.Bar1Len = (ULONGLONG)Adapter->Bar1Len;
        info.Luid = (Adapter->AdapterLuid != 0ULL) ? Adapter->AdapterLuid : Adapter->SynthesizedLuid;
        RtlCopyMemory(OutBuf, &info, sizeof(info));
        if (BytesWritten != NULL) {
            *BytesWritten = (ULONG)sizeof(info);
        }
        return STATUS_SUCCESS;
    }

    default: {
        GCL_WDDM_HW_INIT_INFO initInfo;
        RtlZeroMemory(&initInfo, sizeof(initInfo));
        initInfo.DxgkInterface    = Adapter->DxgkInterface;
        initInfo.Bar0Phys         = Adapter->Bar0Phys;
        initInfo.Bar0Len          = Adapter->Bar0Len;
        initInfo.Bar0Va           = Adapter->Bar0Va;
        initInfo.Bar0MappedLen    = Adapter->Bar0MappedLen;
        initInfo.Bar1Phys         = Adapter->Bar1Phys;
        initInfo.Bar1Len          = Adapter->Bar1Len;
        initInfo.Bar3Phys         = Adapter->Bar3Phys;
        initInfo.VendorId         = Adapter->VendorId;
        initInfo.DeviceId         = Adapter->DeviceId;
        initInfo.Boot0            = Adapter->Boot0;
        initInfo.PciBus           = Adapter->PciBus;
        initInfo.PciDev           = Adapter->PciDev;
        initInfo.PciFunc          = Adapter->PciFunc;
        initInfo.VramBytes        = Adapter->Caps.vram_bytes;
        return GclWddmHwBridgeDispatch(
            &Adapter->HwBridge,
            &initInfo,
            IoctlCode,
            InBuf,
            InBytes,
            OutBuf,
            OutBytes,
            BytesWritten);
    }
    }
}

static NTSTATUS
APIENTRY
GclWddmEscape(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_ESCAPE *pEscape
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    PGCL_WDDM_ESCAPE_PACKET pkt;
    struct gcl_rs_wddm_escape_route route;
    uint32_t rc;

    if (adapter == NULL || pEscape == NULL || pEscape->pPrivateDriverData == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (pEscape->PrivateDriverDataSize < (sizeof(ULONG) * 4u)) {
        return STATUS_BUFFER_TOO_SMALL;
    }

    pkt = (PGCL_WDDM_ESCAPE_PACKET)pEscape->pPrivateDriverData;
    rc = gcl_rs_wddm_escape_classify(
        pkt->Magic,
        pkt->Opcode,
        pEscape->PrivateDriverDataSize,
        pEscape->PrivateDriverDataSize,
        &route);
    if (rc != GCL_RS_VIDPN_OK) {
        pkt->Status = rc;
        if (rc == GCL_RS_VIDPN_ERR_BUFFER_TOO_SMALL) {
            return STATUS_BUFFER_TOO_SMALL;
        }
        if (rc == GCL_RS_VIDPN_ERR_UNSUPPORTED) {
            return STATUS_NOT_SUPPORTED;
        }
        return STATUS_INVALID_PARAMETER;
    }

    switch (route.opcode) {
    case GCL_RS_WDDM_ESC_QUERY_INFO: {
        GCL_WDDM_UMD_PRIVATE info;
        ULONG payloadAvail = pEscape->PrivateDriverDataSize -
            (ULONG)FIELD_OFFSET(GCL_WDDM_ESCAPE_PACKET, Data);
        ULONG copyBytes = (payloadAvail < (ULONG)sizeof(info))
            ? payloadAvail
            : (ULONG)sizeof(info);
        GclWddmFillAdapterInfo(adapter, &info);
        RtlCopyMemory(&pkt->Data.AdapterInfo, &info, copyBytes);
        pkt->Status = GCL_RS_WDDM_OK;
        return STATUS_SUCCESS;
    }

    case GCL_RS_WDDM_ESC_QUERY_NODE:
        pkt->Status = gcl_rs_wddm_node_meta(pkt->Arg0, &pkt->Data.NodeMeta);
        return (pkt->Status == GCL_RS_WDDM_OK) ? STATUS_SUCCESS : STATUS_INVALID_PARAMETER;

    case GCL_WDDM_ESC_COMPUTE_SUBMIT: {
        struct gcl_rs_wddm_node_meta meta;
        ULONG nodeOrdinal = pkt->Data.Compute.NodeOrdinal;
        ULONG flags = pkt->Data.Compute.Flags;
        LARGE_INTEGER qpcNow;
        LONG64 nodeFence;
        LONG64 submitCount;
        LONG globalFence;

        if (nodeOrdinal >= GCL_RS_WDDM_NODE_COUNT ||
            gcl_rs_wddm_node_meta(nodeOrdinal, &meta) != GCL_RS_WDDM_OK) {
            pkt->Status = GCL_RS_WDDM_ERR_RANGE;
            return STATUS_INVALID_PARAMETER;
        }

        qpcNow = KeQueryPerformanceCounter(NULL);
        nodeFence = InterlockedIncrement64(&adapter->NodeSubmittedFence[nodeOrdinal]);
        submitCount = InterlockedIncrement64(&adapter->NodeSubmitCount[nodeOrdinal]);
        InterlockedExchange64(&adapter->NodeLastSubmitQpc[nodeOrdinal], qpcNow.QuadPart);
        InterlockedExchange64(&adapter->NodeCompletedFence[nodeOrdinal], nodeFence);

        globalFence = InterlockedIncrement(&adapter->LastSubmittedFence);
        InterlockedExchange(&adapter->CompletedFence, globalFence);

        pkt->Data.ComputeRep.NodeOrdinal = nodeOrdinal;
        pkt->Data.ComputeRep.Flags = flags;
        pkt->Data.ComputeRep.LastSubmitQpc = (ULONGLONG)qpcNow.QuadPart;
        pkt->Data.ComputeRep.NodeSubmitCount = (ULONGLONG)submitCount;
        pkt->Data.ComputeRep.CompletedFence = (ULONGLONG)nodeFence;
        pkt->Status = GCL_RS_WDDM_OK;
        return STATUS_SUCCESS;
    }

    case GCL_WDDM_ESC_SYNC_FENCE: {
        ULONG nodeOrdinal = pkt->Data.SyncReq.NodeOrdinal;
        LARGE_INTEGER qpcNow;
        LONG64 submittedFence;
        LONG64 completedFence;

        if (nodeOrdinal >= GCL_RS_WDDM_NODE_COUNT) {
            pkt->Status = GCL_RS_WDDM_ERR_RANGE;
            return STATUS_INVALID_PARAMETER;
        }

        qpcNow = KeQueryPerformanceCounter(NULL);
        submittedFence = InterlockedCompareExchange64(&adapter->NodeSubmittedFence[nodeOrdinal], 0, 0);
        completedFence = InterlockedCompareExchange64(&adapter->NodeCompletedFence[nodeOrdinal], 0, 0);

        pkt->Data.SyncRep.SubmittedFence = (ULONGLONG)submittedFence;
        pkt->Data.SyncRep.CompletedFence = (ULONGLONG)completedFence;
        pkt->Data.SyncRep.QpcNow = (ULONGLONG)qpcNow.QuadPart;
        pkt->Status = GCL_RS_WDDM_OK;
        return STATUS_SUCCESS;
    }

    case GCL_WDDM_ESC_QUERY_VIDPN:
        pkt->Data.VidpnRep.Width           = adapter->ActiveMode.width;
        pkt->Data.VidpnRep.Height          = adapter->ActiveMode.height;
        pkt->Data.VidpnRep.RefreshHz       = adapter->ActiveMode.refresh_hz;
        pkt->Data.VidpnRep.PixelFormat     = adapter->ActiveMode.pixel_format;
        pkt->Data.VidpnRep.Visible         = adapter->VsyncState.visible;
        pkt->Data.VidpnRep.VsyncEnabled    = adapter->VsyncState.vsync_enabled;
        pkt->Data.VidpnRep.FlipCount       = adapter->VsyncState.present_count;
        pkt->Data.VidpnRep.VsyncCount      = adapter->VsyncState.vsync_sequence;
        pkt->Data.VidpnRep.PrimaryPhysAddr = adapter->VsyncState.primary_phys_addr;
        pkt->Status = GCL_RS_WDDM_OK;
        return STATUS_SUCCESS;

    case GCL_WDDM_ESC_COMPUTE_IOCTL: {
        ULONG payloadOffset = (ULONG)FIELD_OFFSET(GCL_WDDM_ESCAPE_PACKET, Data) +
            (ULONG)sizeof(GCL_WDDM_ESC_COMPUTE_IOCTL_HDR);
        ULONG payloadAvail = pEscape->PrivateDriverDataSize - payloadOffset;
        PUCHAR payloadPtr = (payloadAvail > 0u) ? (((PUCHAR)pkt) + payloadOffset) : NULL;
        ULONG reqInBytes = pkt->Data.ComputeIoctl.InBytes;
        ULONG reqOutBytes = pkt->Data.ComputeIoctl.OutBytes;
        ULONG written = 0u;
        NTSTATUS ioctlStatus;

        if (reqInBytes > payloadAvail || reqOutBytes > payloadAvail) {
            pkt->Data.ComputeIoctl.Status = (LONG)STATUS_BUFFER_TOO_SMALL;
            pkt->Data.ComputeIoctl.OutBytes = 0u;
            pkt->Status = GCL_RS_VIDPN_ERR_BUFFER_TOO_SMALL;
            return STATUS_BUFFER_TOO_SMALL;
        }

        ioctlStatus = GclWddmDispatchComputeIoctl(
            adapter,
            pkt->Data.ComputeIoctl.IoctlCode,
            payloadPtr,
            reqInBytes,
            payloadPtr,
            reqOutBytes,
            &written);
        pkt->Data.ComputeIoctl.Status = (LONG)ioctlStatus;
        pkt->Data.ComputeIoctl.OutBytes = written;
        if (NT_SUCCESS(ioctlStatus)) {
            pkt->Status = GCL_RS_WDDM_OK;
            return STATUS_SUCCESS;
        }
        if (ioctlStatus == STATUS_BUFFER_TOO_SMALL) {
            pkt->Status = GCL_RS_VIDPN_ERR_BUFFER_TOO_SMALL;
        } else if (ioctlStatus == STATUS_NOT_SUPPORTED) {
            pkt->Status = GCL_RS_WDDM_ERR_UNSUPPORTED;
        } else {
            pkt->Status = GCL_RS_WDDM_ERR_RANGE;
        }
        return ioctlStatus;
    }

    case GCL_WDDM_ESC_PCI_IDENTITY: {
        GCL_WDDM_ESC_PCI_IDENTITY_REP pci;
        RtlZeroMemory(&pci, sizeof(pci));
        pci.PciDomain = adapter->PciDomain;
        pci.PciBus = adapter->PciBus;
        pci.PciDev = adapter->PciDev;
        pci.PciFunc = adapter->PciFunc;
        pci.VendorId = adapter->VendorId;
        pci.DeviceId = adapter->DeviceId;
        pci.SubsysId = adapter->SubsysId;
        pci.Boot0 = adapter->Boot0;
        pci.Reserved = 0u;
        pci.AdapterLuid =
            (adapter->AdapterLuid != 0ULL) ? adapter->AdapterLuid : adapter->SynthesizedLuid;
        pci.VramBytes = adapter->Caps.vram_bytes;
        pci.Bar0Phys = (ULONGLONG)adapter->Bar0Phys.QuadPart;
        pci.Bar0Len = (ULONGLONG)adapter->Bar0Len;
        pci.Bar1Phys = (ULONGLONG)adapter->Bar1Phys.QuadPart;
        pci.Bar1Len = (ULONGLONG)adapter->Bar1Len;
        RtlCopyMemory(&pkt->Data.PciIdentity, &pci, sizeof(pci));
        pkt->Status = GCL_RS_WDDM_OK;
        return STATUS_SUCCESS;
    }

    default:
        pkt->Status = GCL_RS_WDDM_ERR_UNSUPPORTED;
        return STATUS_NOT_SUPPORTED;
    }
}

NTSTATUS
DriverEntry(
    _In_ PDRIVER_OBJECT DriverObject,
    _In_ PUNICODE_STRING RegistryPath
    )
{
    DRIVER_INITIALIZATION_DATA initData;

    if (DriverObject == NULL || RegistryPath == NULL) {
        return STATUS_INVALID_PARAMETER;
    }

    RtlZeroMemory(&initData, sizeof(initData));
    initData.Version = DXGKDDI_INTERFACE_VERSION;

    initData.DxgkDdiAddDevice             = GclWddmAddDevice;
    initData.DxgkDdiStartDevice           = GclWddmStartDevice;
    initData.DxgkDdiStopDevice            = GclWddmStopDevice;
    initData.DxgkDdiRemoveDevice          = GclWddmRemoveDevice;
    initData.DxgkDdiDispatchIoRequest     = GclWddmDispatchIoRequest;
    initData.DxgkDdiInterruptRoutine      = GclWddmInterruptRoutine;
    initData.DxgkDdiDpcRoutine            = GclWddmDpcRoutine;
    initData.DxgkDdiQueryChildRelations   = GclWddmQueryChildRelations;
    initData.DxgkDdiQueryChildStatus      = GclWddmQueryChildStatus;
    initData.DxgkDdiQueryDeviceDescriptor = GclWddmQueryDeviceDescriptor;
    initData.DxgkDdiSetPowerState         = GclWddmSetPowerState;
    initData.DxgkDdiNotifyAcpiEvent       = GclWddmNotifyAcpiEvent;
    initData.DxgkDdiResetDevice           = GclWddmResetDevice;
    initData.DxgkDdiUnload                = GclWddmUnload;
    initData.DxgkDdiQueryInterface        = GclWddmQueryInterface;
    initData.DxgkDdiControlEtwLogging     = GclWddmControlEtwLogging;

    initData.DxgkDdiQueryAdapterInfo               = GclWddmQueryAdapterInfo;
    initData.DxgkDdiCreateDevice                   = GclWddmCreateDevice;
    initData.DxgkDdiCreateAllocation               = GclWddmCreateAllocation;
    initData.DxgkDdiDestroyAllocation              = GclWddmDestroyAllocation;
    initData.DxgkDdiDescribeAllocation             = GclWddmDescribeAllocation;
    initData.DxgkDdiGetStandardAllocationDriverData = GclWddmGetStandardAllocationDriverData;
    initData.DxgkDdiAcquireSwizzlingRange          = GclWddmAcquireSwizzlingRange;
    initData.DxgkDdiReleaseSwizzlingRange          = GclWddmReleaseSwizzlingRange;
    initData.DxgkDdiPatch                          = GclWddmPatch;
    initData.DxgkDdiSubmitCommand                  = GclWddmSubmitCommand;
    initData.DxgkDdiPreemptCommand                 = GclWddmPreemptCommand;
    initData.DxgkDdiBuildPagingBuffer              = GclWddmBuildPagingBuffer;
    initData.DxgkDdiSetPalette                     = GclWddmSetPalette;
    initData.DxgkDdiSetPointerPosition             = GclWddmSetPointerPosition;
    initData.DxgkDdiSetPointerShape                = GclWddmSetPointerShape;
    initData.DxgkDdiResetFromTimeout               = GclWddmResetFromTimeout;
    initData.DxgkDdiRestartFromTimeout             = GclWddmRestartFromTimeout;
    initData.DxgkDdiEscape                         = GclWddmEscape;
    initData.DxgkDdiCollectDbgInfo                 = GclWddmCollectDbgInfo;
    initData.DxgkDdiQueryCurrentFence              = GclWddmQueryCurrentFence;
    initData.DxgkDdiIsSupportedVidPn               = GclWddmIsSupportedVidPn;
    initData.DxgkDdiRecommendFunctionalVidPn       = GclWddmRecommendFunctionalVidPn;
    initData.DxgkDdiEnumVidPnCofuncModality        = GclWddmEnumVidPnCofuncModality;
    initData.DxgkDdiSetVidPnSourceAddress          = GclWddmSetVidPnSourceAddress;
    initData.DxgkDdiSetVidPnSourceVisibility       = GclWddmSetVidPnSourceVisibility;
    initData.DxgkDdiCommitVidPn                    = GclWddmCommitVidPn;
    initData.DxgkDdiUpdateActiveVidPnPresentPath   = GclWddmUpdateActiveVidPnPresentPath;
    initData.DxgkDdiRecommendMonitorModes          = GclWddmRecommendMonitorModes;
    initData.DxgkDdiRecommendVidPnTopology         = GclWddmRecommendVidPnTopology;
    initData.DxgkDdiGetScanLine                    = GclWddmGetScanLine;
    initData.DxgkDdiStopCapture                    = GclWddmStopCapture;
    initData.DxgkDdiControlInterrupt               = GclWddmControlInterrupt;

    initData.DxgkDdiDestroyDevice                  = GclWddmDestroyDevice;
    initData.DxgkDdiOpenAllocation                 = GclWddmOpenAllocation;
    initData.DxgkDdiCloseAllocation                = GclWddmCloseAllocation;
    initData.DxgkDdiRender                         = GclWddmRender;
    initData.DxgkDdiPresent                        = GclWddmPresent;
    initData.DxgkDdiCreateContext                  = GclWddmCreateContext;
    initData.DxgkDdiDestroyContext                 = GclWddmDestroyContext;
    initData.DxgkDdiLinkDevice                     = NULL; /* Non-LDA: do not register LinkDevice */
    initData.DxgkDdiSetDisplayPrivateDriverFormat  = GclWddmSetDisplayPrivateDriverFormat;

#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WIN7)
    initData.DxgkDdiQueryVidPnHWCapability         = GclWddmQueryVidPnHWCapability;
#endif

#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WIN8)
    initData.DxgkDdiSetPowerComponentFState        = GclWddmSetPowerComponentFState;
    initData.DxgkDdiQueryDependentEngineGroup      = GclWddmQueryDependentEngineGroup;
    initData.DxgkDdiQueryEngineStatus              = GclWddmQueryEngineStatus;
    initData.DxgkDdiResetEngine                    = GclWddmResetEngine;
    initData.DxgkDdiStopDeviceAndReleasePostDisplayOwnership =
        GclWddmStopDeviceAndReleasePostDisplayOwnership;
    initData.DxgkDdiSystemDisplayEnable            = GclWddmSystemDisplayEnable;
    initData.DxgkDdiSystemDisplayWrite             = GclWddmSystemDisplayWrite;
    initData.DxgkDdiCancelCommand                  = GclWddmCancelCommand;
    initData.DxgkDdiGetChildContainerId            = GclWddmGetChildContainerId;
    initData.DxgkDdiPowerRuntimeControlRequest     = GclWddmPowerRuntimeControlRequest;
    initData.DxgkDdiNotifySurpriseRemoval          = GclWddmNotifySurpriseRemoval;
#endif

#if (DXGKDDI_INTERFACE_VERSION >= DXGKDDI_INTERFACE_VERSION_WDDM1_3)
    initData.DxgkDdiGetNodeMetadata                = GclWddmGetNodeMetadata;
    initData.DxgkDdiSetPowerPState                 = GclWddmSetPowerPState;
    initData.DxgkDdiControlInterrupt2              = GclWddmControlInterrupt2;
    initData.DxgkDdiCalibrateGpuClock              = GclWddmCalibrateGpuClock;
    initData.DxgkDdiFormatHistoryBuffer            = GclWddmFormatHistoryBuffer;
#endif

    KeInitializeMutex(&g_GclWddmAdaptersLock, 0);
    RtlZeroMemory(g_GclWddmAdapters, sizeof(g_GclWddmAdapters));
    g_GclWddmAdaptersLockInit = TRUE;

    {
        NTSTATUS initSt = DxgkInitialize(DriverObject, RegistryPath, &initData);
        if (NT_SUCCESS(initSt)) {
            if (NT_SUCCESS(PsSetCreateProcessNotifyRoutine(GclWddmProcessNotifyCallback, FALSE))) {
                g_GclWddmProcNotifyRegistered = TRUE;
            }
        }
        return initSt;
    }
}

