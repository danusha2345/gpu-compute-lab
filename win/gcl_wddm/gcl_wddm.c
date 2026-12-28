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

#define GCL_DEFAULT_VRAM_BYTES  (24ULL * 1024ULL * 1024ULL * 1024ULL)
#define GCL_DEFAULT_BAR1_BYTES  (256ULL * 1024ULL * 1024ULL)
#define GCL_BAR0_MAX_MAP_BYTES  (16u * 1024u * 1024u)
#define GCL_BAR1_MIN_VRAM_BYTES (128ULL * 1024ULL * 1024ULL)

typedef struct _GCL_WDDM_ADAPTER {
    PDEVICE_OBJECT               Pdo;
    DXGKRNL_INTERFACE            DxgkInterface;
    DXGK_START_INFO              StartInfo;
    USHORT                       VendorId;
    USHORT                       DeviceId;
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
    volatile LONG64              NodeSubmittedFence[GCL_RS_WDDM_NODE_COUNT];
    volatile LONG64              NodeCompletedFence[GCL_RS_WDDM_NODE_COUNT];
    volatile LONG64              NodeSubmitCount[GCL_RS_WDDM_NODE_COUNT];
    volatile LONG64              NodeLastSubmitQpc[GCL_RS_WDDM_NODE_COUNT];
    BOOLEAN                      Started;
} GCL_WDDM_ADAPTER, *PGCL_WDDM_ADAPTER;

typedef struct _GCL_WDDM_DEVICE {
    PGCL_WDDM_ADAPTER Adapter;
    HANDLE            DxgkHandle;
    BOOLEAN           SystemDevice;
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
    } Data;
} GCL_WDDM_ESCAPE_PACKET, *PGCL_WDDM_ESCAPE_PACKET;

C_ASSERT(FIELD_OFFSET(GCL_WDDM_ESCAPE_PACKET, Data) == 16u);
C_ASSERT(sizeof(GCL_WDDM_ESC_COMPUTE_REQ) == 32u);
C_ASSERT(sizeof(GCL_WDDM_ESC_COMPUTE_REP) == 32u);
C_ASSERT(sizeof(GCL_WDDM_ESC_SYNC_REQ) == 24u);
C_ASSERT(sizeof(GCL_WDDM_ESC_SYNC_REP) == 24u);
C_ASSERT(sizeof(GCL_WDDM_ESC_VIDPN_REP) == 48u);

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
    return STATUS_SUCCESS;
}

static NTSTATUS
GclWddmStopDevice(
    _In_ CONST PVOID MiniportDeviceContext
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)MiniportDeviceContext;
    if (adapter != NULL) {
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
        caps->GpuEngineTopology.NbAsymetricProcessingNodes = gcl_rs_wddm_node_count();
        caps->WDDMVersion = (DXGK_WDDMVERSION)adapter->Caps.wddm_version;
        caps->SupportPerEngineTDR = (BOOLEAN)(adapter->Caps.support_per_engine_tdr != 0u);
        caps->SupportNonVGA = TRUE;
        caps->SupportSurpriseRemoval = TRUE;
        caps->MemoryManagementCaps.PagingNode = 1u;
        caps->MemoryManagementCaps.VirtualAddressingSupported =
            (adapter->Caps.support_gpu_mmu != 0u) ? 1u : 0u;
        caps->MemoryManagementCaps.GpuMmuSupported =
            (adapter->Caps.support_gpu_mmu != 0u) ? 1u : 0u;
        caps->MiscCaps.ComputeOnly =
            (adapter->Caps.mcdm_compute_only != 0u) ? 1u : 0u;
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

    if (adapter == NULL || pCreateDevice == NULL) {
        return STATUS_INVALID_PARAMETER;
    }

    dev = (PGCL_WDDM_DEVICE)ExAllocatePool2(
        POOL_FLAG_NON_PAGED,
        sizeof(GCL_WDDM_DEVICE),
        GCL_WDDM_TAG);
    if (dev == NULL) {
        return STATUS_NO_MEMORY;
    }

    dev->Adapter = adapter;
    dev->DxgkHandle = pCreateDevice->hDevice;
    dev->SystemDevice = (BOOLEAN)(pCreateDevice->Flags.SystemDevice != 0u);

    pCreateDevice->hDevice = (HANDLE)dev;
    if (pCreateDevice->pInfo != NULL) {
        RtlZeroMemory(pCreateDevice->pInfo, sizeof(*pCreateDevice->pInfo));
        pCreateDevice->pInfo->DmaBufferSize = 64u * 1024u;
        pCreateDevice->pInfo->DmaBufferSegmentSet = 1u << (adapter->SegPlan.paging_segment_id - 1u);
        pCreateDevice->pInfo->DmaBufferPrivateDataSize = 64u;
        pCreateDevice->pInfo->AllocationListSize = 256u;
        pCreateDevice->pInfo->PatchLocationListSize = 256u;
    }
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

    if (adapter == NULL || pCreateAllocation == NULL) {
        return STATUS_INVALID_PARAMETER;
    }

    for (i = 0; i < pCreateAllocation->NumAllocations; ++i) {
        DXGK_ALLOCATIONINFO *info = &pCreateAllocation->pAllocationInfo[i];
        PGCL_WDDM_ALLOCATION alloc;
        ULONGLONG reqBytes = (info->Size != 0) ? (ULONGLONG)info->Size : GCL_RS_WDDM_PAGE_64K;
        ULONG allocFlags = 0u;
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
            return STATUS_NO_MEMORY;
        }

        rc = gcl_rs_wddm_plan_allocation(
            reqBytes,
            allocFlags,
            adapter->VramBytes,
            &alloc->Plan);
        if (rc != GCL_RS_WDDM_OK) {
            ExFreePoolWithTag(alloc, GCL_WDDM_TAG);
            return STATUS_INVALID_PARAMETER;
        }

        alloc->Adapter = adapter;
        alloc->Flags = allocFlags;

        info->Alignment = alloc->Plan.alignment;
        info->Size = (SIZE_T)alloc->Plan.aligned_size;
        info->PitchAlignedSize = 0;
        info->PreferredSegment.Value = 0;
        info->PreferredSegment.SegmentId0 = alloc->Plan.preferred_segment_id;
        info->PreferredSegment.SegmentId1 = alloc->Plan.fallback_segment_id;
        info->SupportedReadSegmentSet = alloc->Plan.supported_read_segments;
        info->SupportedWriteSegmentSet = alloc->Plan.supported_write_segments;
        info->EvictionSegmentSet = alloc->Plan.eviction_segments;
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
        1u << (dev->Adapter->SegPlan.paging_segment_id - 1u);
    pCreateContext->ContextInfo.DmaBufferPrivateDataSize = 64u;
    pCreateContext->ContextInfo.AllocationListSize = 256u;
    pCreateContext->ContextInfo.PatchLocationListSize = 256u;
    pCreateContext->ContextInfo.PagingCompanionNodeId = meta.paging_companion_node;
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

static NTSTATUS
APIENTRY
GclWddmSubmitCommand(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_SUBMITCOMMAND *pSubmitCommand
    )
{
    PGCL_WDDM_ADAPTER adapter = (PGCL_WDDM_ADAPTER)hAdapter;
    if (adapter == NULL || pSubmitCommand == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    InterlockedExchange(&adapter->LastSubmittedFence, (LONG)pSubmitCommand->SubmissionFenceId);
    InterlockedExchange(&adapter->CompletedFence, (LONG)pSubmitCommand->SubmissionFenceId);
    return STATUS_SUCCESS;
}

static NTSTATUS
APIENTRY
GclWddmPreemptCommand(
    _In_ CONST HANDLE hAdapter,
    _In_ CONST DXGKARG_PREEMPTCOMMAND *pPreemptCommand
    )
{
    UNREFERENCED_PARAMETER(hAdapter);
    if (pPreemptCommand == NULL) {
        return STATUS_INVALID_PARAMETER;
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
            ChildRelations[0].ChildUid = 0u;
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
            (adapter->NumVidPnTargets > 0u && ChildStatus->ChildUid == 0u) ? TRUE : FALSE;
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
    if (ChildUid != 0u || !adapter->EdidValid ||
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
        adapter->VsyncState.target_id,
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
    struct gcl_rs_vidpn_mode_plan plan;

    if (adapter == NULL || pRecommendFunctionalVidPn == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (adapter->NumVidPnSources == 0u || adapter->NumVidPnTargets == 0u) {
        return STATUS_GRAPHICS_NO_RECOMMENDED_FUNCTIONAL_VIDPN;
    }

    if (gcl_rs_vidpn_plan_mode(
            1920u,
            1080u,
            60u,
            GCL_RS_VIDPN_FMT_B8G8R8A8_UNORM,
            &plan) != GCL_RS_VIDPN_OK) {
        return STATUS_GRAPHICS_NO_RECOMMENDED_FUNCTIONAL_VIDPN;
    }
    adapter->ActiveMode = plan;
    return STATUS_SUCCESS;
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
        adapter->VsyncState.target_id,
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
    UNREFERENCED_PARAMETER(MiniportDeviceContext);
}

static VOID
GclWddmUnload(
    VOID
    )
{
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
    initData.DxgkDdiQueryAdapterInfo      = GclWddmQueryAdapterInfo;
    initData.DxgkDdiCreateDevice          = GclWddmCreateDevice;
    initData.DxgkDdiDestroyDevice         = GclWddmDestroyDevice;
    initData.DxgkDdiCreateAllocation      = GclWddmCreateAllocation;
    initData.DxgkDdiDestroyAllocation     = GclWddmDestroyAllocation;
    initData.DxgkDdiCreateContext         = GclWddmCreateContext;
    initData.DxgkDdiDestroyContext        = GclWddmDestroyContext;
    initData.DxgkDdiBuildPagingBuffer     = GclWddmBuildPagingBuffer;
    initData.DxgkDdiSubmitCommand         = GclWddmSubmitCommand;
    initData.DxgkDdiPreemptCommand        = GclWddmPreemptCommand;
    initData.DxgkDdiResetFromTimeout      = GclWddmResetFromTimeout;
    initData.DxgkDdiRestartFromTimeout    = GclWddmRestartFromTimeout;
    initData.DxgkDdiQueryChildRelations   = GclWddmQueryChildRelations;
    initData.DxgkDdiQueryChildStatus      = GclWddmQueryChildStatus;
    initData.DxgkDdiQueryDeviceDescriptor = GclWddmQueryDeviceDescriptor;
    initData.DxgkDdiSetPowerState         = GclWddmSetPowerState;
    initData.DxgkDdiNotifyAcpiEvent       = GclWddmNotifyAcpiEvent;
    initData.DxgkDdiDpcRoutine                   = GclWddmDpcRoutine;
    initData.DxgkDdiInterruptRoutine             = GclWddmInterruptRoutine;
    initData.DxgkDdiUnload                       = GclWddmUnload;
    initData.DxgkDdiEscape                       = GclWddmEscape;
    initData.DxgkDdiIsSupportedVidPn             = GclWddmIsSupportedVidPn;
    initData.DxgkDdiRecommendFunctionalVidPn     = GclWddmRecommendFunctionalVidPn;
    initData.DxgkDdiEnumVidPnCofuncModality      = GclWddmEnumVidPnCofuncModality;
    initData.DxgkDdiSetVidPnSourceAddress        = GclWddmSetVidPnSourceAddress;
    initData.DxgkDdiSetVidPnSourceVisibility     = GclWddmSetVidPnSourceVisibility;
    initData.DxgkDdiCommitVidPn                  = GclWddmCommitVidPn;
    initData.DxgkDdiUpdateActiveVidPnPresentPath = GclWddmUpdateActiveVidPnPresentPath;
    initData.DxgkDdiPresent                      = GclWddmPresent;
    initData.DxgkDdiRender                       = GclWddmRender;
    initData.DxgkDdiControlInterrupt             = GclWddmControlInterrupt;

    return DxgkInitialize(DriverObject, RegistryPath, &initData);
}

/*
 * Unused host-callback stubs required to link the unified freestanding
 * kernel/policy.rs object (gcl_policy.obj) into the standalone WDDM miniport.
 * None of these GSP/CE/GR Linux-shim entrypoints are invoked by gcl_wddm.sys.
 */
#define GCL_WDDM_POLICY_STUB(name) \
    INT64 name(VOID) { return 0; }

GCL_WDDM_POLICY_STUB(gcl_live_sync)
GCL_WDDM_POLICY_STUB(gcl_engine_time)
GCL_WDDM_POLICY_STUB(gcl_engine_read)
GCL_WDDM_POLICY_STUB(gcl_engine_wait)
GCL_WDDM_POLICY_STUB(gcl_engine_write)
GCL_WDDM_POLICY_STUB(gcl_engine_master)
GCL_WDDM_POLICY_STUB(gcl_seq_trace)
GCL_WDDM_POLICY_STUB(gcl_seq_core)
GCL_WDDM_POLICY_STUB(gcl_seq_reg)
GCL_WDDM_POLICY_STUB(gcl_seq_put)
GCL_WDDM_POLICY_STUB(gcl_pramin_io)
GCL_WDDM_POLICY_STUB(gcl_pramin_open)
GCL_WDDM_POLICY_STUB(gcl_gr_prepare)
GCL_WDDM_POLICY_STUB(gcl_ce_data)
GCL_WDDM_POLICY_STUB(gcl_ce_ready)
GCL_WDDM_POLICY_STUB(gcl_ce_run)
GCL_WDDM_POLICY_STUB(gcl_ce_restore)
GCL_WDDM_POLICY_STUB(gcl_vm_root)
GCL_WDDM_POLICY_STUB(gcl_vm_record)
GCL_WDDM_POLICY_STUB(gcl_gr_restore)
GCL_WDDM_POLICY_STUB(gcl_live_platform)
GCL_WDDM_POLICY_STUB(gcl_live_launch)
GCL_WDDM_POLICY_STUB(gcl_gr_event)
GCL_WDDM_POLICY_STUB(gcl_rm_take)
GCL_WDDM_POLICY_STUB(gcl_rm_done)

