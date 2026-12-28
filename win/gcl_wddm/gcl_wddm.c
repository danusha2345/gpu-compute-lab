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

#define GCL_WDDM_TAG            'WLCG'
#define GCL_WDDM_ESCAPE_MAGIC   0x364C4347u /* 'GCL6' */
#define GCL_WDDM_ESC_QUERY_INFO 1u
#define GCL_WDDM_ESC_QUERY_NODE 2u

#define GCL_DEFAULT_VRAM_BYTES  (24ULL * 1024ULL * 1024ULL * 1024ULL)
#define GCL_DEFAULT_BAR1_BYTES  (256ULL * 1024ULL * 1024ULL)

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
    PHYSICAL_ADDRESS             Bar1Phys;
    SIZE_T                       Bar1Len;
    ULONGLONG                    VramBytes;
    ULONGLONG                    Bar1Bytes;
    ULONGLONG                    SynthesizedLuid;
    struct gcl_rs_wddm_adapter_caps Caps;
    struct gcl_rs_wddm_segment_plan SegPlan;
    volatile LONG                LastSubmittedFence;
    volatile LONG                CompletedFence;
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
    ULONGLONG Luid;
    ULONGLONG VramBytes;
} GCL_WDDM_UMD_PRIVATE, *PGCL_WDDM_UMD_PRIVATE;

typedef struct _GCL_WDDM_ESCAPE_PACKET {
    ULONG Magic;
    ULONG Opcode;
    ULONG Arg0;
    ULONG Status;
    union {
        GCL_WDDM_UMD_PRIVATE         AdapterInfo;
        struct gcl_rs_wddm_node_meta NodeMeta;
    } Data;
} GCL_WDDM_ESCAPE_PACKET, *PGCL_WDDM_ESCAPE_PACKET;

static VOID
GclWddmQueryPciResources(
    _Inout_ PGCL_WDDM_ADAPTER Adapter
    )
{
    DXGK_DEVICE_INFO devInfo;
    NTSTATUS status;
    ULONG pciHeader[2] = { 0, 0 };
    ULONG bytesRead = 0;

    RtlZeroMemory(&devInfo, sizeof(devInfo));
    status = Adapter->DxgkInterface.DxgkCbGetDeviceInformation(
        Adapter->DxgkInterface.DeviceHandle,
        &devInfo);
    if (NT_SUCCESS(status) && devInfo.TranslatedResourceList != NULL) {
        ULONG i;
        ULONG memIdx = 0;
        PCM_FULL_RESOURCE_DESCRIPTOR fullDesc = &devInfo.TranslatedResourceList->List[0];
        for (i = 0; i < fullDesc->PartialResourceList.Count; ++i) {
            PCM_PARTIAL_RESOURCE_DESCRIPTOR desc =
                &fullDesc->PartialResourceList.PartialDescriptors[i];
            if (desc->Type == CmResourceTypeMemory || desc->Type == CmResourceTypeMemoryLarge) {
                ULONGLONG len = desc->u.Memory.Length;
                if (desc->Type == CmResourceTypeMemoryLarge) {
                    len = RtlCmDecodeMemIoResource(desc, NULL);
                }
                if (memIdx == 0) {
                    Adapter->Bar0Phys = desc->u.Memory.Start;
                    Adapter->Bar0Len = (SIZE_T)len;
                } else if (memIdx == 1) {
                    Adapter->Bar1Phys = desc->u.Memory.Start;
                    Adapter->Bar1Len = (SIZE_T)len;
                    if (len >= GCL_RS_WDDM_PAGE_64K) {
                        Adapter->Bar1Bytes = len;
                    }
                }
                memIdx++;
            }
        }
    }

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

    GclWddmQueryPciResources(adapter);

    rc = gcl_rs_wddm_plan_segments(
        adapter->VramBytes,
        adapter->Bar1Bytes,
        &adapter->SegPlan);
    if (rc != GCL_RS_WDDM_OK) {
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
            return STATUS_UNSUCCESSFUL;
        }
    }

    *NumberOfVideoPresentSources = adapter->Caps.mcdm_compute_only ? 0u : 1u;
    *NumberOfChildren = 0u;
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
        adapter->Started = FALSE;
    }
    return STATUS_SUCCESS;
}

static NTSTATUS
GclWddmRemoveDevice(
    _In_ CONST PVOID MiniportDeviceContext
    )
{
    if (MiniportDeviceContext != NULL) {
        ExFreePoolWithTag(MiniportDeviceContext, GCL_WDDM_TAG);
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
        GCL_WDDM_UMD_PRIVATE *priv;
        if (pQueryAdapterInfo->OutputDataSize < sizeof(GCL_WDDM_UMD_PRIVATE)) {
            return STATUS_BUFFER_TOO_SMALL;
        }
        priv = (GCL_WDDM_UMD_PRIVATE *)pQueryAdapterInfo->pOutputData;
        RtlZeroMemory(priv, sizeof(*priv));
        priv->Magic = GCL_WDDM_ESCAPE_MAGIC;
        priv->WddmVersion = adapter->Caps.wddm_version;
        priv->VendorId = adapter->Caps.vendor_id;
        priv->DeviceId = adapter->Caps.device_id;
        priv->NodeCount = adapter->Caps.node_count;
        priv->SegmentCount = adapter->Caps.segment_count;
        priv->GpuVaBits = adapter->Caps.gpuva_bits;
        priv->McdmComputeOnly = adapter->Caps.mcdm_compute_only;
        priv->Luid = adapter->SynthesizedLuid;
        priv->VramBytes = adapter->Caps.vram_bytes;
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
    UNREFERENCED_PARAMETER(MiniportDeviceContext);
    if (ChildRelations != NULL && ChildRelationsSize >= sizeof(DXGK_CHILD_DESCRIPTOR)) {
        RtlZeroMemory(ChildRelations, ChildRelationsSize);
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
    UNREFERENCED_PARAMETER(MiniportDeviceContext);
    UNREFERENCED_PARAMETER(NonDestructiveOnly);
    if (ChildStatus == NULL) {
        return STATUS_INVALID_PARAMETER;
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
    UNREFERENCED_PARAMETER(MiniportDeviceContext);
    UNREFERENCED_PARAMETER(ChildUid);
    UNREFERENCED_PARAMETER(DeviceDescriptor);
    return STATUS_MONITOR_NO_MORE_DESCRIPTOR_DATA;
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

    if (adapter == NULL || pEscape == NULL || pEscape->pPrivateDriverData == NULL) {
        return STATUS_INVALID_PARAMETER;
    }
    if (pEscape->PrivateDriverDataSize < sizeof(GCL_WDDM_ESCAPE_PACKET)) {
        return STATUS_BUFFER_TOO_SMALL;
    }

    pkt = (PGCL_WDDM_ESCAPE_PACKET)pEscape->pPrivateDriverData;
    if (pkt->Magic != GCL_WDDM_ESCAPE_MAGIC) {
        return STATUS_INVALID_PARAMETER;
    }

    switch (pkt->Opcode) {
    case GCL_WDDM_ESC_QUERY_INFO:
        RtlZeroMemory(&pkt->Data.AdapterInfo, sizeof(pkt->Data.AdapterInfo));
        pkt->Data.AdapterInfo.Magic = GCL_WDDM_ESCAPE_MAGIC;
        pkt->Data.AdapterInfo.WddmVersion = adapter->Caps.wddm_version;
        pkt->Data.AdapterInfo.VendorId = adapter->Caps.vendor_id;
        pkt->Data.AdapterInfo.DeviceId = adapter->Caps.device_id;
        pkt->Data.AdapterInfo.NodeCount = adapter->Caps.node_count;
        pkt->Data.AdapterInfo.SegmentCount = adapter->Caps.segment_count;
        pkt->Data.AdapterInfo.GpuVaBits = adapter->Caps.gpuva_bits;
        pkt->Data.AdapterInfo.McdmComputeOnly = adapter->Caps.mcdm_compute_only;
        pkt->Data.AdapterInfo.Luid = adapter->SynthesizedLuid;
        pkt->Data.AdapterInfo.VramBytes = adapter->Caps.vram_bytes;
        pkt->Status = GCL_RS_WDDM_OK;
        return STATUS_SUCCESS;

    case GCL_WDDM_ESC_QUERY_NODE:
        pkt->Status = gcl_rs_wddm_node_meta(pkt->Arg0, &pkt->Data.NodeMeta);
        return (pkt->Status == GCL_RS_WDDM_OK) ? STATUS_SUCCESS : STATUS_INVALID_PARAMETER;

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
    initData.DxgkDdiDpcRoutine            = GclWddmDpcRoutine;
    initData.DxgkDdiInterruptRoutine      = GclWddmInterruptRoutine;
    initData.DxgkDdiUnload                = GclWddmUnload;
    initData.DxgkDdiEscape                = GclWddmEscape;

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

