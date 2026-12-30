/* SPDX-License-Identifier: GPL-2.0-only */
/*
 * GCL6 WDDM -> gcl_hw.c Lazy Compute Engine Bridge (Wave 29B)
 *
 * Keeps GclWddmStartDevice 100% untouched (0-BSOD WDDM 1.3 display/MCDM boot).
 * Lazily allocates GCL_WDDM_HW_STATE and boots GSP/CE2/GR0 via gcl_hw.c on
 * first compute IOCTL, and tears down cleanly in StopDevice / RemoveDevice /
 * NotifySurpriseRemoval.
 */

#include <ntifs.h>
#include <dispmprt.h>
#include "../gcl_kmdf/gcl_hw.h"
#include "../../kernel/gcl_rs.h"

#define GCL_WDDM_HW_TAG        'HLCG'
#define GCL_WDDM_MAX_BUFS      16384U
#define GCL_WDDM_MAX_PROGS     16384U
#define GCL_WDDM_MAX_VMM_PHYS  4096U
#define GCL_WDDM_MAX_UVA_PINS  256U
#define GCL_WDDM_MAX_UVA_MDLS  256U
#define GCL_WDDM_UVA_CHUNK     (256ULL * 1024ULL * 1024ULL)
#define GCL_WDDM_DMA_CHUNK     (2ULL * 1024ULL * 1024ULL)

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

/* Layout-compatible with kernel/gcl_rs buf helpers (88 bytes) */
typedef struct _GCL_WDDM_BUF {
    BOOLEAN   Used;
    BOOLEAN   IsVram;
    PVOID     Owner;
    ULONGLONG Va;
    ULONGLONG Off;
    ULONGLONG Len;
    PVOID    *Chunks;
    PUCHAR   *ChunkCpu;
    ULONG     ChunkCount;
    BOOLEAN   MappedInGpu;
    BOOLEAN   IsGpuVram;
    BOOLEAN   IsVmm;
    BOOLEAN   IsPeerBar1;
    BOOLEAN   IsIpcImport;
    ULONG     IpcSlot;
    ULONGLONG VramPa;
    ULONG     VramPages;
} GCL_WDDM_BUF;
C_ASSERT(sizeof(GCL_WDDM_BUF) == 88);

typedef struct _GCL_WDDM_PROG {
    BOOLEAN   Used;
    BOOLEAN   Native;
    PUCHAR    Code;
    ULONG     TextLen;
    ULONG     C2Len;
    ULONGLONG CodeVa;
    ULONGLONG Cb2Va;
    ULONGLONG Cb3Va;
    ULONG     Cb3Bytes;
    ULONGLONG Cb4Va;
    ULONG     Cb4Bytes;
} GCL_WDDM_PROG;

typedef struct _GCL_WDDM_VMM_PHYS {
    BOOLEAN   Used;
    ULONGLONG PhysPa;
    ULONG     Pages;
} GCL_WDDM_VMM_PHYS;

/* Layout-compatible with kernel/gcl_rs uva_pin helpers (2088 bytes) */
typedef struct _GCL_WDDM_UVA_PIN {
    BOOLEAN   Used;
    PVOID     Owner;
    ULONGLONG GpuVaBase;
    ULONGLONG PageCount;
    ULONG     MdlCount;
    PMDL      Mdls[GCL_WDDM_MAX_UVA_MDLS];
} GCL_WDDM_UVA_PIN;
C_ASSERT(sizeof(GCL_WDDM_UVA_PIN) == 2088);
C_ASSERT(FIELD_OFFSET(GCL_WDDM_UVA_PIN, Used) == 0);
C_ASSERT(FIELD_OFFSET(GCL_WDDM_UVA_PIN, Owner) == 8);
C_ASSERT(FIELD_OFFSET(GCL_WDDM_UVA_PIN, GpuVaBase) == 16);
C_ASSERT(FIELD_OFFSET(GCL_WDDM_UVA_PIN, PageCount) == 24);
C_ASSERT(FIELD_OFFSET(GCL_WDDM_UVA_PIN, MdlCount) == 32);
C_ASSERT(FIELD_OFFSET(GCL_WDDM_UVA_PIN, Mdls) == 40);

static volatile LONG64 g_GclWddmOrdinalMask = 0LL;
static volatile LONG   g_GclWddmActiveBridges = 0L;

typedef struct _GCL_WDDM_HW_STATE {
    KMUTEX                     Lock;
    DXGKRNL_INTERFACE          DxgkInterface;
    SIZE_T                     Bar0Len;
    PUCHAR                     Bar1Va;
    SIZE_T                     Bar1MappedLen;
    ULONGLONG                  FallbackVramBytes;
    ULONGLONG                  VramPoolOff;
    ULONGLONG                  Seq;
    ULONG                      NextProgSlot;
    GCL_WDDM_BUF              *Bufs;
    GCL_WDDM_PROG             *Progs;
    GCL_WDDM_VMM_PHYS         *VmmPhys;
    GCL_WDDM_UVA_PIN          *UvaPins;
    volatile LONG              ActiveUvaPinCount;
    PVOID                     *GraphOwners;
    volatile LONG              ActiveGraphCount;
    GCL6_LAUNCH_EX            *BatchItems;
    PMDL                       UmMdls[7];
    PVOID                      UmVas[7];
    PVOID                      UmSecBases[7];
    PEPROCESS                  UmProcess;
    BOOLEAN                    UmMapped;
    volatile LONG              UmMappedFlag;
    LONG64                     OrdinalBit;
    BOOLEAN                    OrdinalOwned;
    GCL_HW_CTX                 Hw;
} GCL_WDDM_HW_STATE, *PGCL_WDDM_HW_STATE;

/* External Rust buffer & UVA pin helpers from gcl_policy.obj */
#define GCL_RS_BUF_NOT_FOUND 0xFFFFFFFFU
extern UINT32 gcl_rs_buf_find_slot_by_handle(const GCL_WDDM_BUF *bufs, UINT32 max_bufs, ULONGLONG handle_1based);
extern UINT32 gcl_rs_buf_find_free_slot(const GCL_WDDM_BUF *bufs, UINT32 max_bufs);
extern UINT32 gcl_rs_uva_pin_find_by_va(const GCL_WDDM_UVA_PIN *pins, UINT32 max_pins, ULONGLONG va);
extern UINT32 gcl_rs_uva_pin_find_free_slot(const GCL_WDDM_UVA_PIN *pins, UINT32 max_pins);
extern UINT32 gcl_rs_ce_media_validate_submit(ULONGLONG engine, ULONGLONG mode, const UINT32 *words, UINT32 word_count);

static ULONG NTAPI
GclWddmHwPciGetBusData(
    _In_ PVOID Context,
    _In_ ULONG DataType,
    _Out_writes_bytes_(Length) PVOID Buffer,
    _In_ ULONG Offset,
    _In_ ULONG Length
    )
{
    PGCL_WDDM_HW_STATE st = (PGCL_WDDM_HW_STATE)Context;
    ULONG bytesRead = 0u;
    NTSTATUS status;

    if (st == NULL || DataType != PCI_WHICHSPACE_CONFIG ||
        st->DxgkInterface.DxgkCbReadDeviceSpace == NULL ||
        st->DxgkInterface.DeviceHandle == NULL) {
        return 0u;
    }
    status = st->DxgkInterface.DxgkCbReadDeviceSpace(
        st->DxgkInterface.DeviceHandle,
        DXGK_WHICHSPACE_CONFIG,
        Buffer,
        Offset,
        Length,
        &bytesRead);
    return NT_SUCCESS(status) ? bytesRead : 0u;
}

static ULONG NTAPI
GclWddmHwPciSetBusData(
    _In_ PVOID Context,
    _In_ ULONG DataType,
    _In_reads_bytes_(Length) PVOID Buffer,
    _In_ ULONG Offset,
    _In_ ULONG Length
    )
{
    PGCL_WDDM_HW_STATE st = (PGCL_WDDM_HW_STATE)Context;
    ULONG bytesWritten = 0u;
    NTSTATUS status;

    if (st == NULL || DataType != PCI_WHICHSPACE_CONFIG ||
        st->DxgkInterface.DxgkCbWriteDeviceSpace == NULL ||
        st->DxgkInterface.DeviceHandle == NULL) {
        return 0u;
    }
    status = st->DxgkInterface.DxgkCbWriteDeviceSpace(
        st->DxgkInterface.DeviceHandle,
        DXGK_WHICHSPACE_CONFIG,
        Buffer,
        Offset,
        Length,
        &bytesWritten);
    return NT_SUCCESS(status) ? bytesWritten : 0u;
}

static BOOLEAN
GclWddmHwIsUvaAddr(
    _In_ CONST GCL_WDDM_HW_STATE *State,
    _In_ ULONGLONG Va
    )
{
    ULONG i;
    if (State == NULL || State->UvaPins == NULL || Va == 0ULL) {
        return FALSE;
    }
    for (i = 0u; i < GCL_WDDM_MAX_UVA_PINS; ++i) {
        CONST GCL_WDDM_UVA_PIN *p = &State->UvaPins[i];
        ULONGLONG span;
        if (!p->Used || p->GpuVaBase == 0ULL || p->PageCount == 0ULL) {
            continue;
        }
        span = p->PageCount * 4096ULL;
        if (Va >= p->GpuVaBase && (Va - p->GpuVaBase) < span) {
            return TRUE;
        }
    }
    return FALSE;
}

static VOID
GclWddmHwFreeUvaPin(
    _Inout_ PGCL_WDDM_HW_STATE State,
    _In_ ULONG Idx,
    _In_ BOOLEAN ForceUnlock
    )
{
    ULONG m;
    GCL_WDDM_UVA_PIN *p;

    if (State == NULL || State->UvaPins == NULL || Idx >= GCL_WDDM_MAX_UVA_PINS) {
        return;
    }
    p = &State->UvaPins[Idx];
    if (!p->Used) {
        return;
    }
    if (p->GpuVaBase != 0ULL && p->PageCount != 0ULL) {
        if (ForceUnlock) {
            (VOID)GclHwForceUnmapBigSys(&State->Hw, p->GpuVaBase, (ULONG)p->PageCount);
        } else {
            NTSTATUS ust = GclHwUnmapBigSys(&State->Hw, p->GpuVaBase, (ULONG)p->PageCount);
            if (!NT_SUCCESS(ust)) {
                return;
            }
        }
    }
    for (m = 0u; m < p->MdlCount; ++m) {
        if (p->Mdls[m] != NULL) {
            MmUnlockPages(p->Mdls[m]);
            IoFreeMdl(p->Mdls[m]);
            p->Mdls[m] = NULL;
        }
    }
    InterlockedDecrement(&State->ActiveUvaPinCount);
    RtlZeroMemory(p, sizeof(*p));
}

static VOID
GclWddmHwUnmapUmDoorbell(
    _Inout_ PGCL_WDDM_HW_STATE State
    )
{
    ULONG i;
    PEPROCESS owner;
    BOOLEAN attached = FALSE;
    BOOLEAN canUnmap = FALSE;
    KAPC_STATE apcState;

    if (State == NULL || !State->UmMapped) {
        return;
    }

    owner = State->UmProcess;
    if (owner != NULL) {
        if (PsGetCurrentProcess() == owner) {
            canUnmap = TRUE;
        } else if (KeGetCurrentIrql() < DISPATCH_LEVEL &&
                   PsGetProcessExitStatus(owner) == STATUS_PENDING) {
            KeStackAttachProcess(owner, &apcState);
            attached = TRUE;
            canUnmap = TRUE;
        }
    } else {
        canUnmap = TRUE;
    }

    for (i = 0u; i < 7u; ++i) {
        if (State->UmSecBases[i] != NULL) {
            if (canUnmap && KeGetCurrentIrql() == PASSIVE_LEVEL) {
                (VOID)ZwUnmapViewOfSection(ZwCurrentProcess(), State->UmSecBases[i]);
            }
            State->UmSecBases[i] = NULL;
            State->UmVas[i] = NULL;
        } else {
            if (canUnmap && State->UmVas[i] != NULL && State->UmMdls[i] != NULL) {
                MmUnmapLockedPages(State->UmVas[i], State->UmMdls[i]);
            }
            if (State->UmMdls[i] != NULL) {
                IoFreeMdl(State->UmMdls[i]);
            }
            State->UmVas[i] = NULL;
            State->UmMdls[i] = NULL;
        }
    }

    if (attached) {
        KeUnstackDetachProcess(&apcState);
    }
    if (owner != NULL) {
        ObDereferenceObject(owner);
        State->UmProcess = NULL;
    }
    State->UmMapped = FALSE;
    InterlockedExchange(&State->UmMappedFlag, 0);
}

static PVOID
GclWddmHwMapMmioRegion(
    _In_ ULONGLONG PhysAddr,
    _In_ SIZE_T Bytes,
    _In_ ULONGLONG Bar0Pa,
    _In_ SIZE_T Bar0Len,
    _Out_ PVOID *BaseOut
    )
{
    UNICODE_STRING physName;
    OBJECT_ATTRIBUTES oa;
    HANDLE hPhys = NULL;
    NTSTATUS st;
    ULONGLONG alignedPa;
    SIZE_T offsetInView;
    SIZE_T viewSize;
    LARGE_INTEGER secOff;
    PVOID base = NULL;
    struct gcl_rs_ioctl_mmio_view_plan viewPlan;

    *BaseOut = NULL;
    if (KeGetCurrentIrql() != PASSIVE_LEVEL) {
        return NULL;
    }
    if (gcl_rs_ioctl_plan_mmio_view(PhysAddr, Bytes, Bar0Pa, Bar0Len, &viewPlan) != GCL_RS_IOCTL_OK) {
        return NULL;
    }
    alignedPa = viewPlan.aligned_pa;
    offsetInView = viewPlan.offset_in_view;
    viewSize = viewPlan.view_size;

    RtlInitUnicodeString(&physName, L"\\Device\\PhysicalMemory");
    InitializeObjectAttributes(&oa, &physName, OBJ_CASE_INSENSITIVE | OBJ_KERNEL_HANDLE, NULL, NULL);
    st = ZwOpenSection(&hPhys, SECTION_MAP_READ | SECTION_MAP_WRITE, &oa);
    if (!NT_SUCCESS(st)) {
        return NULL;
    }

    secOff.QuadPart = (LONGLONG)alignedPa;
    st = ZwMapViewOfSection(
        hPhys,
        ZwCurrentProcess(),
        &base,
        0,
        0,
        &secOff,
        &viewSize,
        ViewUnmap,
        0,
        PAGE_READWRITE | PAGE_NOCACHE);
    ZwClose(hPhys);
    if (!NT_SUCCESS(st) || base == NULL) {
        return NULL;
    }

    if ((ULONGLONG)secOff.QuadPart > PhysAddr ||
        (PhysAddr - (ULONGLONG)secOff.QuadPart) + Bytes > viewSize) {
        (VOID)ZwUnmapViewOfSection(ZwCurrentProcess(), base);
        return NULL;
    }
    offsetInView = (SIZE_T)(PhysAddr - (ULONGLONG)secOff.QuadPart);
    *BaseOut = base;
    return (PUCHAR)base + offsetInView;
}

static PVOID
GclWddmHwMapRegion(
    _In_ PVOID Kva,
    _In_ SIZE_T Bytes,
    _In_ MEMORY_CACHING_TYPE CacheType,
    _Out_ PMDL *MdlOut
    )
{
    PMDL mdl;
    PVOID uva = NULL;

    *MdlOut = NULL;
    if (Kva == NULL || Bytes == 0u) {
        return NULL;
    }
    mdl = IoAllocateMdl(Kva, (ULONG)Bytes, FALSE, FALSE, NULL);
    if (mdl == NULL) {
        return NULL;
    }
    MmBuildMdlForNonPagedPool(mdl);
    __try {
        uva = MmMapLockedPagesSpecifyCache(mdl, UserMode, CacheType, NULL, FALSE, NormalPagePriority);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        uva = NULL;
    }
    if (uva == NULL) {
        IoFreeMdl(mdl);
        return NULL;
    }
    *MdlOut = mdl;
    return uva;
}

static VOID
GclWddmHwFreeState(
    _In_ _Post_invalid_ PGCL_WDDM_HW_STATE State
    )
{
    ULONG i;

    if (State == NULL) {
        return;
    }

    if (State->Hw.HwReady && (State->UvaPins != NULL || State->UmMapped)) {
        (VOID)GclHwWaitPending(&State->Hw);
    }

    if (State->UmMapped) {
        GclWddmHwUnmapUmDoorbell(State);
    }

    if (State->UvaPins != NULL) {
        for (i = 0u; i < GCL_WDDM_MAX_UVA_PINS; ++i) {
            if (State->UvaPins[i].Used) {
                GclWddmHwFreeUvaPin(State, i, TRUE);
            }
        }
        ExFreePoolWithTag(State->UvaPins, GCL_WDDM_HW_TAG);
        State->UvaPins = NULL;
    }

    GclHwStop(&State->Hw);

    if (State->Bufs != NULL) {
        for (i = 0u; i < GCL_WDDM_MAX_BUFS; ++i) {
            if (State->Bufs[i].Chunks != NULL) {
                ULONG c;
                for (c = 0u; c < State->Bufs[i].ChunkCount; ++c) {
                    if (State->Bufs[i].Chunks[c] != NULL) {
                        MmFreeContiguousMemory(State->Bufs[i].Chunks[c]);
                    }
                }
                ExFreePoolWithTag(State->Bufs[i].Chunks, 'cBlW');
                State->Bufs[i].Chunks = NULL;
            }
            if (State->Bufs[i].ChunkCpu != NULL) {
                ExFreePoolWithTag(State->Bufs[i].ChunkCpu, 'cPlW');
                State->Bufs[i].ChunkCpu = NULL;
            }
        }
        ExFreePoolWithTag(State->Bufs, GCL_WDDM_HW_TAG);
        State->Bufs = NULL;
    }

    if (State->Progs != NULL) {
        for (i = 0u; i < GCL_WDDM_MAX_PROGS; ++i) {
            if (State->Progs[i].Code != NULL) {
                ExFreePoolWithTag(State->Progs[i].Code, GCL_WDDM_HW_TAG);
                State->Progs[i].Code = NULL;
            }
        }
        ExFreePoolWithTag(State->Progs, GCL_WDDM_HW_TAG);
        State->Progs = NULL;
    }

    if (State->VmmPhys != NULL) {
        ExFreePoolWithTag(State->VmmPhys, GCL_WDDM_HW_TAG);
        State->VmmPhys = NULL;
    }

    if (State->GraphOwners != NULL) {
        ExFreePoolWithTag(State->GraphOwners, GCL_WDDM_HW_TAG);
        State->GraphOwners = NULL;
    }

    if (State->BatchItems != NULL) {
        ExFreePoolWithTag(State->BatchItems, GCL_WDDM_HW_TAG);
        State->BatchItems = NULL;
    }

    if (State->Bar1Va != NULL &&
        State->DxgkInterface.DxgkCbUnmapMemory != NULL &&
        State->DxgkInterface.DeviceHandle != NULL) {
        (VOID)State->DxgkInterface.DxgkCbUnmapMemory(State->DxgkInterface.DeviceHandle, State->Bar1Va);
        State->Bar1Va = NULL;
        State->Bar1MappedLen = 0u;
    }

    if (State->OrdinalOwned) {
        InterlockedAnd64(&g_GclWddmOrdinalMask, ~State->OrdinalBit);
        InterlockedDecrement(&g_GclWddmActiveBridges);
        State->OrdinalBit = 0LL;
        State->OrdinalOwned = FALSE;
    }

    ExFreePoolWithTag(State, GCL_WDDM_HW_TAG);
}

static NTSTATUS
GclWddmHwEnsureState(
    _Inout_ PVOID *BridgeCtxPtr,
    _In_ CONST GCL_WDDM_HW_INIT_INFO *InitInfo,
    _Outptr_ PGCL_WDDM_HW_STATE *OutState
    )
{
    PGCL_WDDM_HW_STATE existing;
    PGCL_WDDM_HW_STATE state;
    PVOID prev;

    *OutState = NULL;
    if (BridgeCtxPtr == NULL || InitInfo == NULL) {
        return STATUS_INVALID_PARAMETER;
    }

    existing = (PGCL_WDDM_HW_STATE)InterlockedCompareExchangePointer(BridgeCtxPtr, NULL, NULL);
    if (existing != NULL) {
        *OutState = existing;
        return STATUS_SUCCESS;
    }

    state = (PGCL_WDDM_HW_STATE)ExAllocatePool2(
        POOL_FLAG_NON_PAGED,
        sizeof(GCL_WDDM_HW_STATE),
        GCL_WDDM_HW_TAG);
    if (state == NULL) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    KeInitializeMutex(&state->Lock, 0u);
    state->DxgkInterface     = InitInfo->DxgkInterface;
    state->Bar0Len           = InitInfo->Bar0Len ? InitInfo->Bar0Len : (SIZE_T)InitInfo->Bar0MappedLen;
    state->FallbackVramBytes = InitInfo->VramBytes;

    state->Bufs = (GCL_WDDM_BUF *)ExAllocatePool2(
        POOL_FLAG_NON_PAGED,
        sizeof(GCL_WDDM_BUF) * GCL_WDDM_MAX_BUFS,
        GCL_WDDM_HW_TAG);
    state->Progs = (GCL_WDDM_PROG *)ExAllocatePool2(
        POOL_FLAG_NON_PAGED,
        sizeof(GCL_WDDM_PROG) * GCL_WDDM_MAX_PROGS,
        GCL_WDDM_HW_TAG);
    state->VmmPhys = (GCL_WDDM_VMM_PHYS *)ExAllocatePool2(
        POOL_FLAG_NON_PAGED,
        sizeof(GCL_WDDM_VMM_PHYS) * GCL_WDDM_MAX_VMM_PHYS,
        GCL_WDDM_HW_TAG);
    state->UvaPins = (GCL_WDDM_UVA_PIN *)ExAllocatePool2(
        POOL_FLAG_NON_PAGED,
        sizeof(GCL_WDDM_UVA_PIN) * GCL_WDDM_MAX_UVA_PINS,
        GCL_WDDM_HW_TAG);
    state->GraphOwners = (PVOID *)ExAllocatePool2(
        POOL_FLAG_NON_PAGED,
        sizeof(PVOID) * GCL_MAX_GRAPHS,
        GCL_WDDM_HW_TAG);
    state->BatchItems = (GCL6_LAUNCH_EX *)ExAllocatePool2(
        POOL_FLAG_NON_PAGED,
        sizeof(GCL6_LAUNCH_EX) * GCL_BATCH_SLOTS,
        GCL_WDDM_HW_TAG);
    if (state->Bufs == NULL || state->Progs == NULL ||
        state->VmmPhys == NULL || state->UvaPins == NULL ||
        state->GraphOwners == NULL || state->BatchItems == NULL) {
        GclWddmHwFreeState(state);
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    /* Populate GCL_HW_CTX from WDDM adapter's already-discovered PCI resources */
    state->Hw.Bar0    = (PUCHAR)InitInfo->Bar0Va;
    state->Hw.Bar0Len = (SIZE_T)InitInfo->Bar0MappedLen;
    state->Hw.Bar0Pa  = (ULONGLONG)InitInfo->Bar0Phys.QuadPart;
    state->Hw.Bar1Pa  = (ULONGLONG)InitInfo->Bar1Phys.QuadPart;
    state->Hw.Bar1Len = InitInfo->Bar1Len;
    state->Hw.Bar3Pa  = (ULONGLONG)InitInfo->Bar3Phys.QuadPart;
    state->Hw.Boot0   = InitInfo->Boot0;
    state->Hw.BoardId = ((UINT32)InitInfo->DeviceId << 16) | (UINT32)InitInfo->VendorId;
    state->Hw.PciBdf  = ((InitInfo->PciBus & 0xFFu) << 8) |
                        ((InitInfo->PciDev & 0x1Fu) << 3) |
                        (InitInfo->PciFunc & 0x07u);
    {
        ULONG bitIdx;
        state->OrdinalBit = 0LL;
        state->OrdinalOwned = FALSE;
        state->Hw.VaOrdinal = 0u;
        for (bitIdx = 0u; bitIdx < 64u; ++bitIdx) {
            LONG64 bit = (LONG64)(1ULL << bitIdx);
            LONG64 cur = InterlockedCompareExchange64(&g_GclWddmOrdinalMask, 0LL, 0LL);
            while ((cur & bit) == 0LL) {
                LONG64 prevMask = InterlockedCompareExchange64(&g_GclWddmOrdinalMask, cur | bit, cur);
                if (prevMask == cur) {
                    state->OrdinalBit = bit;
                    state->OrdinalOwned = TRUE;
                    state->Hw.VaOrdinal = bitIdx % GCL_VA_PARTITIONS;
                    InterlockedIncrement(&g_GclWddmActiveBridges);
                    break;
                }
                cur = prevMask;
            }
            if (state->OrdinalOwned) {
                break;
            }
        }
        state->Hw.MultiGpu = (InterlockedCompareExchange(&g_GclWddmActiveBridges, 0, 0) > 1);
    }

    /* Wire PCI config space access through DXGKRNL callbacks (no WDF/IRP needed) */
    state->Hw.BusIf.Size       = sizeof(BUS_INTERFACE_STANDARD);
    state->Hw.BusIf.Version    = 1u;
    state->Hw.BusIf.Context    = state;
    state->Hw.BusIf.GetBusData = GclWddmHwPciGetBusData;
    state->Hw.BusIf.SetBusData = GclWddmHwPciSetBusData;
    state->Hw.HasBusIf         = (InitInfo->DxgkInterface.DxgkCbReadDeviceSpace != NULL &&
                                  InitInfo->DxgkInterface.DxgkCbWriteDeviceSpace != NULL) ? TRUE : FALSE;

    /* Lazily map BAR1 window (same 4 KiB cap for >256 MiB BAR1 as gcl_kmdf) */
    if (InitInfo->Bar1Phys.QuadPart != 0LL &&
        InitInfo->Bar1Len > 0u &&
        InitInfo->DxgkInterface.DxgkCbMapMemory != NULL &&
        InitInfo->DxgkInterface.DeviceHandle != NULL) {
        SIZE_T mapBytes = (InitInfo->Bar1Len > (256ULL << 20)) ? 4096u : InitInfo->Bar1Len;
        PVOID bar1Va = NULL;
        if (NT_SUCCESS(InitInfo->DxgkInterface.DxgkCbMapMemory(
                InitInfo->DxgkInterface.DeviceHandle,
                InitInfo->Bar1Phys,
                (ULONG)mapBytes,
                FALSE,
                FALSE,
                MmNonCached,
                &bar1Va)) &&
            bar1Va != NULL) {
            state->Bar1Va = (PUCHAR)bar1Va;
            state->Bar1MappedLen = mapBytes;
            state->Hw.Bar1 = state->Bar1Va;
        }
    }

    prev = InterlockedCompareExchangePointer(BridgeCtxPtr, state, NULL);
    if (prev != NULL) {
        GclWddmHwFreeState(state);
        *OutState = (PGCL_WDDM_HW_STATE)prev;
        return STATUS_SUCCESS;
    }

    *OutState = state;
    return STATUS_SUCCESS;
}

static VOID
GclWddmHwEnsureBootedIfNeeded(
    _Inout_ PGCL_WDDM_HW_STATE State
    )
{
    State->Hw.MultiGpu = (InterlockedCompareExchange(&g_GclWddmActiveBridges, 0, 0) > 1);
    if (!State->Hw.HwReady && !State->Hw.HwFailed && !State->Hw.BootStarted &&
        State->Hw.Bar0 != NULL) {
        (VOID)GclHwWaitReady(&State->Hw, 25000u);
    }
}

BOOLEAN
GclWddmHwBridgeIsReady(
    _In_opt_ PVOID BridgeCtx
    )
{
    PGCL_WDDM_HW_STATE state = (PGCL_WDDM_HW_STATE)BridgeCtx;
    return (state != NULL && state->Hw.HwReady) ? TRUE : FALSE;
}

ULONGLONG
GclWddmHwBridgeGetVramBytes(
    _In_opt_ PVOID BridgeCtx
    )
{
    PGCL_WDDM_HW_STATE state = (PGCL_WDDM_HW_STATE)BridgeCtx;
    if (state == NULL) {
        return 0ULL;
    }
    return state->Hw.VramBytes;
}

VOID
GclWddmHwCleanupProcess(
    _In_opt_ PVOID BridgeCtx,
    _In_opt_ PEPROCESS ExitingProc
    )
{
    PGCL_WDDM_HW_STATE state = (PGCL_WDDM_HW_STATE)BridgeCtx;
    ULONG i;
    BOOLEAN hasUvaMatch = FALSE;
    BOOLEAN hasGraphMatch = FALSE;
    BOOLEAN hasUmMatch = FALSE;

    if (state == NULL || ExitingProc == NULL) {
        return;
    }
    if (InterlockedCompareExchange(&state->ActiveUvaPinCount, 0, 0) <= 0 &&
        InterlockedCompareExchange(&state->ActiveGraphCount, 0, 0) <= 0 &&
        InterlockedCompareExchange(&state->UmMappedFlag, 0, 0) == 0) {
        return;
    }

    KeWaitForSingleObject(&state->Lock, Executive, KernelMode, FALSE, NULL);
    if (state->UmMapped && state->UmProcess == ExitingProc) {
        hasUmMatch = TRUE;
    }
    if (state->UvaPins != NULL) {
        for (i = 0u; i < GCL_WDDM_MAX_UVA_PINS; ++i) {
            if (state->UvaPins[i].Used && state->UvaPins[i].Owner == (PVOID)ExitingProc) {
                hasUvaMatch = TRUE;
                break;
            }
        }
    }
    if (state->GraphOwners != NULL) {
        for (i = 0u; i < GCL_MAX_GRAPHS; ++i) {
            if (state->GraphOwners[i] == (PVOID)ExitingProc) {
                hasGraphMatch = TRUE;
                break;
            }
        }
    }
    if (hasUvaMatch || hasGraphMatch || hasUmMatch) {
        BOOLEAN dmaQuiesced = TRUE;
        if (state->Hw.HwReady) {
            if (!NT_SUCCESS(GclHwWaitPending(&state->Hw))) {
                dmaQuiesced = FALSE;
            }
        }
        if (hasUmMatch) {
            GclWddmHwUnmapUmDoorbell(state);
        }
        if (hasUvaMatch && state->UvaPins != NULL) {
            for (i = 0u; i < GCL_WDDM_MAX_UVA_PINS; ++i) {
                if (state->UvaPins[i].Used && state->UvaPins[i].Owner == (PVOID)ExitingProc) {
                    GclWddmHwFreeUvaPin(state, i, TRUE);
                }
            }
        }
        if (hasGraphMatch && state->GraphOwners != NULL) {
            for (i = 0u; i < GCL_MAX_GRAPHS; ++i) {
                if (state->GraphOwners[i] == (PVOID)ExitingProc) {
                    if (dmaQuiesced && !NT_SUCCESS(GclHwGraphDestroy(&state->Hw, i + 1u))) {
                        dmaQuiesced = FALSE;
                    }
                    state->GraphOwners[i] = NULL;
                    InterlockedDecrement(&state->ActiveGraphCount);
                }
            }
        }
    }
    KeReleaseMutex(&state->Lock, FALSE);
}

VOID
GclWddmHwBridgeTeardown(
    _Inout_ PVOID *BridgeCtxPtr
    )
{
    PGCL_WDDM_HW_STATE state;

    if (BridgeCtxPtr == NULL) {
        return;
    }
    state = (PGCL_WDDM_HW_STATE)InterlockedExchangePointer(BridgeCtxPtr, NULL);
    if (state != NULL) {
        GclWddmHwFreeState(state);
    }
}

static NTSTATUS
GclWddmHwHandleReq(
    _Inout_ PGCL_WDDM_HW_STATE State,
    _In_ CONST GCL6_REQ_PKT *Req
    )
{
    ULONGLONG hdr[8];
    ULONGLONG rep[8];
    NTSTATUS status = STATUS_SUCCESS;

    RtlZeroMemory(hdr, sizeof(hdr));
    RtlZeroMemory(rep, sizeof(rep));

    __try {
        ProbeForRead((PVOID)(ULONG_PTR)Req->hdr_ptr, sizeof(hdr), 1);
        RtlCopyMemory(hdr, (PVOID)(ULONG_PTR)Req->hdr_ptr, sizeof(hdr));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return STATUS_ACCESS_VIOLATION;
    }

    if (gcl_rs_ioctl_validate_req_hdr(hdr) != GCL_RS_IOCTL_OK) {
        return STATUS_INVALID_PARAMETER;
    }

    (VOID)gcl_rs_ioctl_pack_reply_hdr(rep, hdr[1]);

    switch (hdr[1]) {
    case GCL6_OP_INIT:
    case GCL6_OP_ALLOC_PINNED:
        rep[2] = 0ULL;
        break;

    case GCL6_OP_PIN_UVA: {
        struct gcl_rs_ioctl_pin_uva_plan uvaPlan;
        ULONG slot;
        GclWddmHwEnsureBootedIfNeeded(State);
        slot = gcl_rs_uva_pin_find_free_slot(State->UvaPins, GCL_WDDM_MAX_UVA_PINS);
        if (gcl_rs_ioctl_plan_pin_uva(hdr[2], hdr[3], &uvaPlan) != GCL_RS_IOCTL_OK ||
            !State->Hw.HwReady || slot >= GCL_WDDM_MAX_UVA_PINS) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        {
            BOOLEAN cachedPin = (uvaPlan.cached_pin != 0u);
            ULONGLONG base = uvaPlan.base;
            ULONGLONG pageOff = uvaPlan.page_off;
            ULONGLONG totalBytes = uvaPlan.total_bytes;
            ULONGLONG totalPages = uvaPlan.total_pages;
            GCL_WDDM_UVA_PIN *p = &State->UvaPins[slot];
            ULONGLONG mapped = 0ULL;
            NTSTATUS pinSt = STATUS_SUCCESS;
            BOOLEAN isWritable = cachedPin ? FALSE : TRUE;

            RtlZeroMemory(p, sizeof(*p));
            while (mapped < totalBytes && p->MdlCount < GCL_WDDM_MAX_UVA_MDLS) {
                ULONGLONG rem = totalBytes - mapped;
                ULONG chunk = (ULONG)(rem > GCL_WDDM_UVA_CHUNK ? GCL_WDDM_UVA_CHUNK : rem);
                PMDL mdl = IoAllocateMdl((PVOID)(ULONG_PTR)(base + mapped), chunk, FALSE, FALSE, NULL);
                if (mdl == NULL) {
                    pinSt = STATUS_INSUFFICIENT_RESOURCES;
                    break;
                }
                if (cachedPin) {
                    __try {
                        MmProbeAndLockPages(mdl, UserMode, IoReadAccess);
                    } __except (EXCEPTION_EXECUTE_HANDLER) {
                        IoFreeMdl(mdl);
                        mdl = NULL;
                        pinSt = STATUS_ACCESS_VIOLATION;
                    }
                } else {
                    __try {
                        MmProbeAndLockPages(mdl, UserMode, IoModifyAccess);
                    } __except (EXCEPTION_EXECUTE_HANDLER) {
                        isWritable = FALSE;
                        __try {
                            MmProbeAndLockPages(mdl, UserMode, IoReadAccess);
                        } __except (EXCEPTION_EXECUTE_HANDLER) {
                            IoFreeMdl(mdl);
                            mdl = NULL;
                            pinSt = STATUS_ACCESS_VIOLATION;
                        }
                    }
                }
                if (mdl == NULL) {
                    break;
                }
                p->Mdls[p->MdlCount++] = mdl;
                mapped += chunk;
            }
            if (NT_SUCCESS(pinSt) && mapped == totalBytes) {
                ULONGLONG gpuVa = 0ULL;
                pinSt = GclHwMapBigSys(
                    &State->Hw, p->Mdls, p->MdlCount, (ULONG)totalPages,
                    (cachedPin && !isWritable), &gpuVa);
                if (NT_SUCCESS(pinSt)) {
                    p->Used = TRUE;
                    p->Owner = (PVOID)PsGetCurrentProcess();
                    p->GpuVaBase = gpuVa;
                    p->PageCount = totalPages;
                    InterlockedIncrement(&State->ActiveUvaPinCount);
                    rep[2] = gpuVa + pageOff;
                }
            } else if (NT_SUCCESS(pinSt)) {
                pinSt = STATUS_INSUFFICIENT_RESOURCES;
            }
            if (!NT_SUCCESS(pinSt)) {
                ULONG m;
                for (m = 0u; m < p->MdlCount; ++m) {
                    if (p->Mdls[m] != NULL) {
                        MmUnlockPages(p->Mdls[m]);
                        IoFreeMdl(p->Mdls[m]);
                        p->Mdls[m] = NULL;
                    }
                }
                RtlZeroMemory(p, sizeof(*p));
                status = pinSt;
            }
        }
        break;
    }

    case GCL6_OP_UNPIN_UVA: {
        ULONGLONG gpuVa = hdr[2];
        NTSTATUS wst = GclHwWaitPending(&State->Hw);
        if (!NT_SUCCESS(wst)) {
            status = wst;
            rep[2] = 0ULL;
            break;
        }
        {
            ULONG k = gcl_rs_uva_pin_find_by_va(State->UvaPins, GCL_WDDM_MAX_UVA_PINS, gpuVa);
            if (k < GCL_WDDM_MAX_UVA_PINS) {
                GclWddmHwFreeUvaPin(State, k, FALSE);
            }
            rep[2] = 0ULL;
        }
        break;
    }

    case GCL6_OP_HW_INFO:
        if (hdr[2] == 1ULL) {
            rep[2] = State->Hw.Bar1MappedBasePa;
            rep[3] = State->Hw.Bar1MappedBytes;
            rep[4] = State->Hw.Bar1RootPa;
            rep[5] = State->Hw.Bar1WindowActive ? 1ULL : 0ULL;
            rep[6] = State->Hw.Bar1Diag;
            rep[7] = State->Hw.VramFreeBase;
        } else if (hdr[2] == 2ULL) {
            BOOLEAN ok = GclBar1SlideWindow(&State->Hw, hdr[3], hdr[4]);
            rep[2] = State->Hw.Bar1MappedBasePa;
            rep[3] = State->Hw.Bar1MappedBytes;
            rep[5] = ok ? 1ULL : 0ULL;
        } else {
            rep[2] = State->Hw.Bar0Pa;
            rep[3] = (ULONGLONG)State->Hw.Bar0Len;
            rep[4] = (ULONGLONG)State->Hw.Boot0;
            rep[5] = State->Hw.Bar1Pa;
            rep[6] = (ULONGLONG)State->Hw.Bar1Len;
            rep[7] = (ULONGLONG)State->Hw.PciBdf;
        }
        break;

    case GCL6_OP_READ_BOOT0: {
        UINT32 boot0 = State->Hw.Boot0;
        if (State->Hw.Bar0 != NULL && State->Hw.Bar0Len >= 4u) {
            boot0 = READ_REGISTER_ULONG((volatile ULONG *)State->Hw.Bar0);
        }
        (VOID)gcl_rs_ioctl_pack_boot0_reply(
            rep, boot0, State->Hw.BoardId, 0u, 0ULL, 0u, 0ULL);
        break;
    }

    case GCL6_OP_MEM_INFO: {
        ULONGLONG totalVram = State->Hw.VramBytes ? State->Hw.VramBytes : State->FallbackVramBytes;
        ULONGLONG hwFreeVram = State->Hw.VramReady ? GclHwQueryFreeVram(&State->Hw) : 0ULL;
        (VOID)gcl_rs_ioctl_pack_mem_info_reply(
            rep, totalVram, State->Hw.VramReady ? 1u : 0u, hwFreeVram, State->VramPoolOff);
        break;
    }

    case GCL6_OP_HW_BOOT: {
        NTSTATUS bst;
        State->Hw.MultiGpu = (InterlockedCompareExchange(&g_GclWddmActiveBridges, 0, 0) > 1);
        bst = (State->Hw.Bar0 != NULL)
            ? GclHwWaitReady(&State->Hw, 25000u)
            : STATUS_DEVICE_NOT_READY;
        rep[2] = State->Hw.HwReady ? 1ULL : 0ULL;
        rep[3] = ((ULONGLONG)State->Hw.BootStage << 32) | (ULONGLONG)(UINT32)(LONG)State->Hw.LastRc;
        rep[4] = State->Hw.HwReady
            ? State->Hw.Runlist
            : ((ULONGLONG)State->Hw.Rpc[0] | ((ULONGLONG)State->Hw.Rpc[23] << 32));
        rep[5] = State->Hw.HwReady
            ? (ULONGLONG)(LONG)bst
            : ((ULONGLONG)State->Hw.Rpc[2] | ((ULONGLONG)State->Hw.Rpc[3] << 32));
        rep[6] = (ULONGLONG)State->Hw.VmWords[33] | ((ULONGLONG)State->Hw.VmWords[34] << 32);
        rep[7] = (ULONGLONG)(State->Hw.GrBacked | (State->Hw.GrFreed << 4) | (State->Hw.GrEnabled << 8)) |
                 ((ULONGLONG)State->Hw.VmWords[37] << 32);
        break;
    }

    case GCL6_OP_HW_STATUS:
        if (hdr[2] == 2ULL) {
            rep[2] = ((ULONGLONG)State->Hw.HangDiag[0])  | ((ULONGLONG)State->Hw.HangDiag[1]  << 32);
            rep[3] = ((ULONGLONG)State->Hw.HangDiag[2])  | ((ULONGLONG)State->Hw.HangDiag[3]  << 32);
            rep[4] = ((ULONGLONG)State->Hw.HangDiag[4])  | ((ULONGLONG)State->Hw.HangDiag[5]  << 32);
            rep[5] = ((ULONGLONG)State->Hw.HangDiag[6])  | ((ULONGLONG)State->Hw.HangDiag[7]  << 32);
            rep[6] = ((ULONGLONG)State->Hw.HangDiag[8])  | ((ULONGLONG)State->Hw.HangDiag[9]  << 32);
            rep[7] = ((ULONGLONG)State->Hw.HangDiag[10]) | ((ULONGLONG)State->Hw.HangDiag[11] << 32);
        } else if (hdr[2] == 9ULL) {
            ULONG lnksta = 0u, lnkcap = 0u;
            if (State->Hw.Bar0 != NULL && State->Hw.Bar0Len >= 0x89000u) {
                lnksta = READ_REGISTER_ULONG((volatile ULONG *)(State->Hw.Bar0 + 0x88088u)) >> 16;
                lnkcap = READ_REGISTER_ULONG((volatile ULONG *)(State->Hw.Bar0 + 0x88084u));
            }
            rep[2] = (ULONGLONG)(lnksta & 0xFu);
            rep[3] = (ULONGLONG)((lnksta >> 4) & 0x3Fu);
            rep[4] = (ULONGLONG)(lnkcap & 0xFu);
            rep[5] = (ULONGLONG)((lnkcap >> 4) & 0x3Fu);
        } else {
            rep[2] = (State->Hw.HwReady ? 1ULL : 0ULL) |
                     (GclHwIsPending(&State->Hw) ? 2ULL : 0ULL) |
                     (State->Hw.Ce2Ready ? 4ULL : 0ULL) |
                     ((ULONGLONG)State->Hw.Ce2Runlist << 8) |
                     ((ULONGLONG)State->Hw.Ce2EngineIdx << 16) |
                     ((ULONGLONG)State->Hw.VmWords[45] << 32);
            rep[3] = (ULONGLONG)(UINT32)State->Hw.PendingRc;
            rep[4] = State->Hw.PendingSemVal;
            rep[5] = ((ULONGLONG)State->Hw.Put) | ((ULONGLONG)State->Hw.Runlist << 32);
            rep[6] = (hdr[2] == 1ULL)
                ? (((ULONGLONG)State->Hw.Ce2Chid) | ((ULONGLONG)State->Hw.Ce2Doorbell << 32))
                : (((ULONGLONG)State->Hw.SeqDiag[0]) | ((ULONGLONG)State->Hw.SeqDiag[1] << 32));
            rep[7] = ((ULONGLONG)State->Hw.SeqDiag[2]) | ((ULONGLONG)State->Hw.SeqDiag[3] << 32);
        }
        break;

    case GCL6_OP_TELEMETRY:
        GclHwReadTelemetry(&State->Hw, &rep[2]);
        break;

    case GCL6_OP_ALLOC_VRAM: {
        struct gcl_rs_ioctl_alloc_vram_plan avPlan;
        GclWddmHwEnsureBootedIfNeeded(State);
        if (gcl_rs_ioctl_plan_alloc_vram(
                hdr[2], hdr[3],
                State->Hw.HwReady ? 1u : 0u,
                State->Hw.VramReady ? 1u : 0u,
                1u, /* WDDM contiguous DMA allocator available */
                State->Hw.VramFreeBase, State->Hw.VramFreeLimit,
                &avPlan) != GCL_RS_IOCTL_OK) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        {
            ULONGLONG alen = avPlan.aligned_len;
            PVOID *chunks = NULL;
            PUCHAR *chunkCpu = NULL;
            ULONG chunkCount = 0u;
            ULONGLONG gpuVa = 0ULL;
            ULONGLONG vramPa = 0ULL;
            ULONG vramPages = 0u;
            BOOLEAN mapped = FALSE;
            BOOLEAN isGpuVram = FALSE;
            ULONG slot;

            State->Hw.MultiGpu = (InterlockedCompareExchange(&g_GclWddmActiveBridges, 0, 0) > 1) || (avPlan.force_multi_gpu != 0u);
            if (avPlan.try_gpu_vram) {
                BOOLEAN preferBar1 = (avPlan.prefer_bar1 != 0u);
                if (NT_SUCCESS(GclHwAllocVramEx(&State->Hw, alen, preferBar1, &gpuVa, &vramPa, &vramPages))) {
                    mapped = TRUE;
                    isGpuVram = TRUE;
                }
            }
            if (!isGpuVram && avPlan.try_sysmem && State->Hw.HwReady) {
                ULONG nPages = avPlan.sysmem_pages;
                ULONG nChunks = avPlan.sysmem_chunks;
                ULONGLONG *pas = (ULONGLONG *)ExAllocatePool2(POOL_FLAG_NON_PAGED, nPages * sizeof(ULONGLONG), 'pAlW');
                chunks = (PVOID *)ExAllocatePool2(POOL_FLAG_NON_PAGED, nChunks * sizeof(PVOID), 'cBlW');
                chunkCpu = (PUCHAR *)ExAllocatePool2(POOL_FLAG_NON_PAGED, nChunks * sizeof(PUCHAR), 'cPlW');
                if (pas != NULL && chunks != NULL && chunkCpu != NULL) {
                    ULONG c, pageCur = 0u;
                    BOOLEAN ok = TRUE;
                    ULONGLONG rem = alen;
                    PHYSICAL_ADDRESS lowA, highA, bndA;
                    lowA.QuadPart = 0LL;
                    highA.QuadPart = 0x00007FFFFFFFFFFFLL;
                    bndA.QuadPart = 0LL;
                    for (c = 0u; c < nChunks; ++c) {
                        SIZE_T csz = (SIZE_T)((rem < GCL_WDDM_DMA_CHUNK) ? rem : GCL_WDDM_DMA_CHUNK);
                        PVOID cpu = MmAllocateContiguousMemorySpecifyCache(csz, lowA, highA, bndA, MmCached);
                        if (cpu == NULL) {
                            ok = FALSE;
                            break;
                        }
                        chunks[c] = cpu;
                        chunkCpu[c] = (PUCHAR)cpu;
                        chunkCount++;
                        RtlZeroMemory(cpu, csz);
                        {
                            PHYSICAL_ADDRESS la = MmGetPhysicalAddress(cpu);
                            ULONG cp = (ULONG)(csz / 4096ULL), p;
                            for (p = 0u; p < cp; ++p) {
                                pas[pageCur++] = (ULONGLONG)la.QuadPart + (ULONGLONG)p * 4096ULL;
                            }
                        }
                        rem -= csz;
                    }
                    if (ok && NT_SUCCESS(GclHwMapPages(&State->Hw, pas, nPages, &gpuVa))) {
                        mapped = TRUE;
                    } else {
                        for (c = 0u; c < chunkCount; ++c) {
                            if (chunks[c] != NULL) MmFreeContiguousMemory(chunks[c]);
                        }
                        chunkCount = 0u;
                        gpuVa = 0ULL;
                        ExFreePoolWithTag(chunks, 'cBlW'); chunks = NULL;
                        ExFreePoolWithTag(chunkCpu, 'cPlW'); chunkCpu = NULL;
                    }
                } else {
                    if (chunks != NULL) { ExFreePoolWithTag(chunks, 'cBlW'); chunks = NULL; }
                    if (chunkCpu != NULL) { ExFreePoolWithTag(chunkCpu, 'cPlW'); chunkCpu = NULL; }
                }
                if (pas != NULL) ExFreePoolWithTag(pas, 'pAlW');
            }
            if (!mapped) {
                status = STATUS_INSUFFICIENT_RESOURCES;
                break;
            }

            slot = gcl_rs_buf_find_free_slot(State->Bufs, GCL_WDDM_MAX_BUFS);
            if (slot >= GCL_WDDM_MAX_BUFS) {
                if (isGpuVram && gpuVa && vramPages) {
                    GclHwFreeVram(&State->Hw, gpuVa, vramPa, vramPages);
                } else if (gpuVa && alen) {
                    (VOID)GclHwUnmapPages(&State->Hw, gpuVa, (ULONG)(alen / 4096ULL));
                    if (chunks != NULL) {
                        ULONG c;
                        for (c = 0u; c < chunkCount; ++c) {
                            if (chunks[c] != NULL) MmFreeContiguousMemory(chunks[c]);
                        }
                        ExFreePoolWithTag(chunks, 'cBlW');
                    }
                    if (chunkCpu != NULL) ExFreePoolWithTag(chunkCpu, 'cPlW');
                }
                status = STATUS_INSUFFICIENT_RESOURCES;
                break;
            }

            RtlZeroMemory(&State->Bufs[slot], sizeof(State->Bufs[slot]));
            State->Bufs[slot].Used = TRUE;
            State->Bufs[slot].IsVram = isGpuVram;
            State->Bufs[slot].Va = gpuVa;
            State->Bufs[slot].Len = alen;
            State->Bufs[slot].Chunks = chunks;
            State->Bufs[slot].ChunkCpu = chunkCpu;
            State->Bufs[slot].ChunkCount = chunkCount;
            State->Bufs[slot].MappedInGpu = TRUE;
            State->Bufs[slot].IsGpuVram = isGpuVram;
            State->Bufs[slot].VramPa = vramPa;
            State->Bufs[slot].VramPages = vramPages;
            if (!isGpuVram) State->VramPoolOff += alen;

            rep[2] = (ULONGLONG)(slot + 1u);
            rep[3] = gpuVa;
            rep[4] = vramPa;
        }
        break;
    }

    case GCL6_OP_FREE: {
        ULONG slot;
        if (hdr[2] < 1ULL || hdr[2] > GCL_WDDM_MAX_BUFS) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        status = GclHwWaitPending(&State->Hw);
        if (!NT_SUCCESS(status)) {
            rep[2] = 0ULL;
            break;
        }
        slot = gcl_rs_buf_find_slot_by_handle(State->Bufs, GCL_WDDM_MAX_BUFS, hdr[2]);
        if (slot < GCL_WDDM_MAX_BUFS && !State->Bufs[slot].IsVmm) {
            GCL_WDDM_BUF *b = &State->Bufs[slot];
            if (b->IsPeerBar1) {
                if (b->MappedInGpu && b->Va && b->VramPages) {
                    GclHwUnmapPeerBar1(&State->Hw, b->Va, b->VramPages);
                }
                RtlZeroMemory(b, sizeof(*b));
                break;
            }
            if (b->MappedInGpu && b->IsGpuVram && b->Va && b->VramPages) {
                GclHwFreeVram(&State->Hw, b->Va, b->VramPa, b->VramPages);
            } else if (b->MappedInGpu && b->Va && b->Len) {
                (VOID)GclHwUnmapPages(&State->Hw, b->Va, (ULONG)(b->Len / 4096ULL));
            }
            if (b->Chunks != NULL) {
                ULONG c;
                for (c = 0u; c < b->ChunkCount; ++c) {
                    if (b->Chunks[c] != NULL) MmFreeContiguousMemory(b->Chunks[c]);
                }
                ExFreePoolWithTag(b->Chunks, 'cBlW');
            }
            if (b->ChunkCpu != NULL) ExFreePoolWithTag(b->ChunkCpu, 'cPlW');
            if (!b->IsGpuVram) {
                if (State->VramPoolOff >= b->Len) State->VramPoolOff -= b->Len;
                else State->VramPoolOff = 0ULL;
            }
            RtlZeroMemory(b, sizeof(*b));
        }
        break;
    }

    case GCL6_OP_BUF_VA: {
        ULONG slot;
        if (hdr[2] < 1ULL || hdr[2] > GCL_WDDM_MAX_BUFS) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        slot = gcl_rs_buf_find_slot_by_handle(State->Bufs, GCL_WDDM_MAX_BUFS, hdr[2]);
        if (slot < GCL_WDDM_MAX_BUFS) {
            rep[2] = State->Bufs[slot].Va;
        }
        break;
    }

    case GCL6_OP_LOAD: {
        struct gcl_rs_ioctl_load_plan lp;
        ULONG putLen = Req->put_bytes;
        GclWddmHwEnsureBootedIfNeeded(State);
        if (gcl_rs_ioctl_plan_load(
                Req->put_ptr, putLen, hdr[2], hdr[3], hdr[5], hdr[7], &lp) != GCL_RS_IOCTL_OK) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        {
            PUCHAR kcode = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, putLen, GCL_WDDM_HW_TAG);
            if (kcode == NULL) {
                status = STATUS_INSUFFICIENT_RESOURCES;
                break;
            }
            __try {
                ProbeForRead((PVOID)(ULONG_PTR)Req->put_ptr, putLen, 1);
                RtlCopyMemory(kcode, (PVOID)(ULONG_PTR)Req->put_ptr, putLen);
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                status = STATUS_ACCESS_VIOLATION;
            }
            if (NT_SUCCESS(status)) {
                ULONG slot = State->NextProgSlot % GCL_WDDM_MAX_PROGS;
                ULONGLONG codeVa = 0ULL, cb2Va = 0ULL;
                State->NextProgSlot++;
                if (State->Hw.HwReady) {
                    (VOID)GclHwArenaAlloc(&State->Hw, kcode, lp.text_len, lp.c2_len, &codeVa, &cb2Va);
                }
                if (State->Progs[slot].Code != NULL) {
                    ExFreePoolWithTag(State->Progs[slot].Code, GCL_WDDM_HW_TAG);
                }
                State->Progs[slot].Code     = kcode;
                State->Progs[slot].TextLen  = lp.text_len;
                State->Progs[slot].C2Len    = lp.c2_len;
                State->Progs[slot].CodeVa   = codeVa;
                State->Progs[slot].Cb2Va    = cb2Va;
                State->Progs[slot].Cb3Va    = hdr[4];
                State->Progs[slot].Cb3Bytes = lp.cb3_bytes;
                State->Progs[slot].Cb4Va    = hdr[6];
                State->Progs[slot].Cb4Bytes = lp.cb4_bytes;
                State->Progs[slot].Native   = (lp.is_native != 0u);
                State->Progs[slot].Used     = TRUE;
                rep[2] = (ULONGLONG)(slot + 1u);
                rep[3] = codeVa;
                rep[4] = cb2Va;
            } else {
                ExFreePoolWithTag(kcode, GCL_WDDM_HW_TAG);
            }
        }
        break;
    }

    case GCL6_OP_UNLOAD: {
        uint32_t slot = 0u;
        if (gcl_rs_ioctl_validate_prog_id(hdr[2], &slot) != GCL_RS_IOCTL_OK) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        (VOID)GclHwWaitPending(&State->Hw);
        if (State->Progs[slot].Code != NULL) {
            ExFreePoolWithTag(State->Progs[slot].Code, GCL_WDDM_HW_TAG);
            State->Progs[slot].Code = NULL;
        }
        RtlZeroMemory(&State->Progs[slot], sizeof(State->Progs[slot]));
        rep[2] = 1ULL;
        break;
    }

    case GCL6_OP_SET_CB3:
    case GCL6_OP_SET_CB4: {
        ULONG cbSlot = (hdr[1] == GCL6_OP_SET_CB3) ? 3u : 4u;
        GclWddmHwEnsureBootedIfNeeded(State);
        if (gcl_rs_ioctl_validate_cb_upload(cbSlot, Req->put_ptr, Req->put_bytes) != GCL_RS_IOCTL_OK) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        {
            PUCHAR kcb = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, Req->put_bytes, GCL_WDDM_HW_TAG);
            if (kcb == NULL) {
                status = STATUS_INSUFFICIENT_RESOURCES;
                break;
            }
            __try {
                ProbeForRead((PVOID)(ULONG_PTR)Req->put_ptr, Req->put_bytes, 1);
                RtlCopyMemory(kcb, (PVOID)(ULONG_PTR)Req->put_ptr, Req->put_bytes);
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                status = STATUS_ACCESS_VIOLATION;
            }
            if (NT_SUCCESS(status)) {
                status = GclHwSetConstBuf(&State->Hw, cbSlot, kcb, Req->put_bytes);
                rep[2] = NT_SUCCESS(status) ? 1ULL : 0ULL;
            }
            ExFreePoolWithTag(kcb, GCL_WDDM_HW_TAG);
        }
        break;
    }

    case GCL6_OP_VMM_RESERVE_VA: {
        ULONGLONG va = 0ULL;
        ULONG pages = 0u;
        GclWddmHwEnsureBootedIfNeeded(State);
        State->Hw.MultiGpu = (InterlockedCompareExchange(&g_GclWddmActiveBridges, 0, 0) > 1);
        status = GclHwVmmReserveVa(&State->Hw, hdr[2], &va, &pages);
        if (NT_SUCCESS(status)) {
            rep[2] = va;
            rep[3] = (ULONGLONG)pages * 4096ULL;
        }
        break;
    }

    case GCL6_OP_VMM_FREE_VA: {
        uint32_t pages = 0u;
        if (gcl_rs_ioctl_vmm_bytes_to_pages(hdr[3], &pages) != GCL_RS_IOCTL_OK) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        (VOID)GclHwWaitPending(&State->Hw);
        GclHwVmmFreeVa(&State->Hw, hdr[2], pages);
        rep[2] = 1ULL;
        break;
    }

    case GCL6_OP_VMM_ALLOC_PHYS: {
        ULONGLONG pa = 0ULL;
        ULONG pages = 0u, slot = GCL_WDDM_MAX_VMM_PHYS, i;
        GclWddmHwEnsureBootedIfNeeded(State);
        for (i = 0u; i < GCL_WDDM_MAX_VMM_PHYS; ++i) {
            if (!State->VmmPhys[i].Used) { slot = i; break; }
        }
        if (slot >= GCL_WDDM_MAX_VMM_PHYS) {
            status = STATUS_INSUFFICIENT_RESOURCES;
            break;
        }
        State->Hw.MultiGpu = (InterlockedCompareExchange(&g_GclWddmActiveBridges, 0, 0) > 1) || ((hdr[3] & 2ULL) != 0ULL);
        status = GclHwVmmAllocPhys(&State->Hw, hdr[2], &pa, &pages);
        if (NT_SUCCESS(status)) {
            State->VmmPhys[slot].Used = TRUE;
            State->VmmPhys[slot].PhysPa = pa;
            State->VmmPhys[slot].Pages = pages;
            rep[2] = (ULONGLONG)(slot + 1u);
            rep[3] = pa;
            rep[4] = (ULONGLONG)pages * 4096ULL;
        }
        break;
    }

    case GCL6_OP_VMM_FREE_PHYS: {
        uint32_t slot = 0u;
        if (gcl_rs_ioctl_validate_vmm_phys_handle(hdr[2], &slot) != GCL_RS_IOCTL_OK ||
            slot >= GCL_WDDM_MAX_VMM_PHYS || !State->VmmPhys[slot].Used) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        (VOID)GclHwWaitPending(&State->Hw);
        GclHwVmmFreePhys(&State->Hw, State->VmmPhys[slot].PhysPa, State->VmmPhys[slot].Pages);
        RtlZeroMemory(&State->VmmPhys[slot], sizeof(State->VmmPhys[slot]));
        rep[2] = 1ULL;
        break;
    }

    case GCL6_OP_VMM_MAP: {
        uint32_t slot = 0u, pages = 0u;
        if (gcl_rs_ioctl_validate_vmm_phys_handle(hdr[3], &slot) != GCL_RS_IOCTL_OK ||
            slot >= GCL_WDDM_MAX_VMM_PHYS || !State->VmmPhys[slot].Used ||
            gcl_rs_ioctl_vmm_bytes_to_pages(hdr[4], &pages) != GCL_RS_IOCTL_OK) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        status = GclHwVmmMap(&State->Hw, hdr[2], State->VmmPhys[slot].PhysPa, pages);
        rep[2] = NT_SUCCESS(status) ? 1ULL : 0ULL;
        break;
    }

    case GCL6_OP_VMM_UNMAP: {
        uint32_t pages = 0u;
        if (gcl_rs_ioctl_vmm_bytes_to_pages(hdr[3], &pages) != GCL_RS_IOCTL_OK) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        (VOID)GclHwWaitPending(&State->Hw);
        GclHwVmmUnmap(&State->Hw, hdr[2], pages);
        rep[2] = 1ULL;
        break;
    }

    case GCL6_OP_SYNC:
        status = GclHwWaitPending(&State->Hw);
        rep[2] = 0ULL;
        break;

    case GCL6_OP_RESET_CHANNEL:
        status = GclHwResetChannel(&State->Hw);
        if (NT_SUCCESS(status)) {
            GclHwPublishUmState(&State->Hw);
        }
        rep[2] = NT_SUCCESS(status) ? 1ULL : 0ULL;
        break;

    case GCL6_OP_TEX_SET: {
        UCHAR tmpTex[64];
        GclWddmHwEnsureBootedIfNeeded(State);
        if (gcl_rs_ioctl_validate_tex_set(Req->put_ptr, Req->put_bytes) != GCL_RS_IOCTL_OK) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        __try {
            ProbeForRead((PVOID)(ULONG_PTR)Req->put_ptr, sizeof(tmpTex), 1);
            RtlCopyMemory(tmpTex, (PVOID)(ULONG_PTR)Req->put_ptr, sizeof(tmpTex));
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            status = STATUS_ACCESS_VIOLATION;
        }
        if (NT_SUCCESS(status)) {
            status = GclHwSetTexEntry(&State->Hw, (ULONG)hdr[2], (ULONG)hdr[3], tmpTex, tmpTex + 32);
            rep[2] = NT_SUCCESS(status) ? 1ULL : 0ULL;
        }
        break;
    }

    case GCL6_OP_MEDIA_PING: {
        ULONG mTag = 0u, mDb = 0u;
        GclWddmHwEnsureBootedIfNeeded(State);
        status = GclHwMediaPing(&State->Hw, hdr[2] != 0ULL, &mTag, &mDb);
        rep[2] = NT_SUCCESS(status) ? 1ULL : 0ULL;
        rep[3] = ((ULONGLONG)mDb << 32) | (ULONGLONG)mTag;
        break;
    }

    case GCL6_OP_MEDIA_SUBMIT: {
        uint32_t wcU32 = 0u;
        ULONG words[512];
        ULONG mTag = 0u;
        ULONGLONG mDiag[4] = { hdr[3], 0ULL, 0ULL, 0ULL };
        BOOLEAN isEnc = (hdr[2] != 0ULL);
        BOOLEAN mediaReady;
        GclWddmHwEnsureBootedIfNeeded(State);
        if (hdr[2] > 1ULL || hdr[3] > 3ULL ||
            gcl_rs_ioctl_validate_media_submit(Req->put_ptr, Req->put_bytes, &wcU32) != GCL_RS_IOCTL_OK ||
            wcU32 == 0u || wcU32 > 512u || (ULONGLONG)wcU32 * sizeof(ULONG) != Req->put_bytes) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        __try {
            ProbeForRead((PVOID)(ULONG_PTR)Req->put_ptr, Req->put_bytes, 4);
            RtlCopyMemory(words, (PVOID)(ULONG_PTR)Req->put_ptr, Req->put_bytes);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            status = STATUS_ACCESS_VIOLATION;
        }
        if (NT_SUCCESS(status)) {
            if (!gcl_rs_ce_media_validate_submit(hdr[2], hdr[3], (const UINT32 *)words, wcU32)) {
                status = STATUS_INVALID_PARAMETER;
                break;
            }
            mediaReady = isEnc ? State->Hw.NvencReady : State->Hw.NvdecReady;
            if (!State->Hw.HwReady || !mediaReady) {
                /* Safe fallback when signed Falcon firmware / media engine is absent */
                NTSTATUS fbStatus = State->Hw.HwReady ? STATUS_NOT_SUPPORTED : STATUS_DEVICE_NOT_READY;
                rep[2] = 0ULL;
                rep[3] = ((ULONGLONG)(ULONG)fbStatus << 32);
                rep[4] = 0ULL;
                rep[5] = 0ULL;
                rep[6] = 0ULL;
                rep[7] = 0ULL;
                status = fbStatus;
                break;
            }
            status = GclHwMediaSubmit(&State->Hw, isEnc, words, wcU32, &mTag, mDiag);
            rep[2] = NT_SUCCESS(status) ? 1ULL : 0ULL;
            rep[3] = ((ULONGLONG)(ULONG)status << 32) | (ULONGLONG)mTag;
            rep[4] = mDiag[0];
            rep[5] = mDiag[1];
            rep[6] = mDiag[2];
            rep[7] = mDiag[3];
            if (status == STATUS_IO_TIMEOUT) status = STATUS_SUCCESS;
        }
        break;
    }

    case GCL6_OP_RM_CONTROL: {
        ULONG rmCmd = (ULONG)hdr[2];
        uint32_t rmBytesU32 = 0u;
        PUCHAR kbuf = NULL;
        GclWddmHwEnsureBootedIfNeeded(State);
        if (gcl_rs_ioctl_validate_rm_control(
                hdr[3], Req->put_ptr, Req->put_bytes, &rmBytesU32) != GCL_RS_IOCTL_OK) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        if (rmBytesU32 > 0u) {
            kbuf = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, rmBytesU32, 'rMcW');
            if (kbuf == NULL) {
                status = STATUS_INSUFFICIENT_RESOURCES;
                break;
            }
            __try {
                ProbeForRead((PVOID)(ULONG_PTR)Req->put_ptr, rmBytesU32, 1);
                RtlCopyMemory(kbuf, (PVOID)(ULONG_PTR)Req->put_ptr, rmBytesU32);
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                status = STATUS_ACCESS_VIOLATION;
            }
        }
        if (NT_SUCCESS(status)) {
            ULONG nvSt = 0u, outLen = 0u;
            NTSTATUS rSt = GclHwRmControl(&State->Hw, rmCmd, kbuf, rmBytesU32, &nvSt, &outLen);
            if (NT_SUCCESS(rSt) && rmBytesU32 > 0u && outLen > 0u) {
                ULONG cp = (outLen < rmBytesU32) ? outLen : rmBytesU32;
                __try {
                    ProbeForWrite((PVOID)(ULONG_PTR)Req->put_ptr, cp, 1);
                    RtlCopyMemory((PVOID)(ULONG_PTR)Req->put_ptr, kbuf, cp);
                } __except (EXCEPTION_EXECUTE_HANDLER) {
                    rSt = STATUS_ACCESS_VIOLATION;
                }
            }
            rep[2] = NT_SUCCESS(rSt) ? 1ULL : 0ULL;
            rep[3] = ((ULONGLONG)(ULONG)rSt << 32) | (ULONGLONG)nvSt;
            rep[4] = (ULONGLONG)outLen;
            status = STATUS_SUCCESS;
        }
        if (kbuf != NULL) ExFreePoolWithTag(kbuf, 'rMcW');
        break;
    }

    case GCL6_OP_GRAPH_BUILD:
    case GCL6_OP_GRAPH_UPDATE: {
        struct gcl_rs_ioctl_graph_plan gp;
        GclWddmHwEnsureBootedIfNeeded(State);
        if (gcl_rs_ioctl_plan_graph_op(
                hdr[1], hdr[2], hdr[3], Req->put_ptr, Req->put_bytes, &gp) != GCL_RS_IOCTL_OK) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        if (gp.is_update != 0u &&
            (gp.in_handle < 1u || gp.in_handle > GCL_MAX_GRAPHS ||
             State->GraphOwners == NULL ||
             State->GraphOwners[gp.in_handle - 1u] != (PVOID)PsGetCurrentProcess())) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        {
            BOOLEAN isUpd = (gp.is_update != 0u);
            ULONG inHandle = gp.in_handle;
            ULONG count = gp.count;
            GCL6_LAUNCH_EX *items = (GCL6_LAUNCH_EX *)ExAllocatePool2(
                POOL_FLAG_NON_PAGED, (SIZE_T)gp.items_bytes, 'g6GB');
            GCL_BATCH_META *metas = (GCL_BATCH_META *)ExAllocatePool2(
                POOL_FLAG_NON_PAGED, (SIZE_T)count * sizeof(GCL_BATCH_META), 'g6GM');
            if (items == NULL || metas == NULL) {
                status = STATUS_INSUFFICIENT_RESOURCES;
            } else {
                ULONG k, handle = 0u;
                __try {
                    ProbeForRead((PVOID)(ULONG_PTR)Req->put_ptr, (SIZE_T)count * sizeof(GCL6_LAUNCH_EX), 1);
                    RtlCopyMemory(items, (PVOID)(ULONG_PTR)Req->put_ptr, (SIZE_T)count * sizeof(GCL6_LAUNCH_EX));
                } __except (EXCEPTION_EXECUTE_HANDLER) {
                    status = STATUS_ACCESS_VIOLATION;
                }
                if (NT_SUCCESS(status)) {
                    for (k = 0u; k < count; ++k) {
                        ULONG pid = items[k].prog_id;
                        if (pid == 0xFFFFu || pid == 0xFFFEu) {
                            status = GclHwEnsureCopyCode(&State->Hw);
                            if (!NT_SUCCESS(status)) break;
                            items[k].regs = (pid == 0xFFFEu) ? GclHwCopy2DRegs() : GclHwCopyRegs();
                            RtlZeroMemory(&metas[k], sizeof(metas[k]));
                            metas[k].CodeVa = (pid == 0xFFFEu) ? GCL_COPY2D_EXT_VA : GCL_COPY_EXT_VA;
                            continue;
                        }
                        if (pid == 0u || pid > GCL_WDDM_MAX_PROGS ||
                            !State->Progs[pid - 1u].Used || !State->Progs[pid - 1u].CodeVa) {
                            status = STATUS_INVALID_PARAMETER;
                            break;
                        }
                        RtlZeroMemory(&metas[k], sizeof(metas[k]));
                        metas[k].CodeVa    = State->Progs[pid - 1u].CodeVa;
                        metas[k].CodeBytes = State->Progs[pid - 1u].TextLen;
                        metas[k].Cb2Va     = State->Progs[pid - 1u].Cb2Va;
                        metas[k].Cb2Bytes  = State->Progs[pid - 1u].C2Len;
                        metas[k].Cb3Va     = State->Progs[pid - 1u].Cb3Va;
                        metas[k].Cb3Bytes  = State->Progs[pid - 1u].Cb3Bytes;
                        metas[k].Cb4Va     = State->Progs[pid - 1u].Cb4Va;
                        metas[k].Cb4Bytes  = State->Progs[pid - 1u].Cb4Bytes;
                    }
                }
                if (NT_SUCCESS(status)) {
                    if (isUpd) {
                        status = GclHwGraphUpdate(&State->Hw, inHandle, items, metas, count);
                        if (NT_SUCCESS(status)) {
                            rep[2] = 1ULL;
                            if (inHandle >= 1u && inHandle <= GCL_MAX_GRAPHS && !State->Hw.Graphs[inHandle - 1u].IsDag) {
                                rep[6] = State->Hw.Graphs[inHandle - 1u].StartQmdVa;
                                rep[7] = 0ULL;
                            }
                        }
                    } else {
                        status = GclHwGraphBuild(&State->Hw, items, metas, count, &handle);
                        if (NT_SUCCESS(status)) {
                            if (handle >= 1u && handle <= GCL_MAX_GRAPHS) {
                                GCL_PREBUILT_GRAPH *bg = &State->Hw.Graphs[handle - 1u];
                                if (State->GraphOwners != NULL) {
                                    if (State->GraphOwners[handle - 1u] == NULL) {
                                        InterlockedIncrement(&State->ActiveGraphCount);
                                    }
                                    State->GraphOwners[handle - 1u] = (PVOID)PsGetCurrentProcess();
                                }
                                rep[3] = State->Hw.GraphArenaUsed;
                                rep[4] = bg->ArenaOff;
                                rep[5] = bg->ArenaBytes;
                                if (!bg->IsDag) {
                                    rep[6] = bg->StartQmdVa;
                                    rep[7] = 0ULL;
                                } else if (bg->PushVa != 0ULL && bg->PushWords > 0u &&
                                           (bg->LmemPatchOff == 0u ||
                                            (bg->BuiltLocalMemVa == State->Hw.LocalMemVa &&
                                             bg->BuiltLocalMemPerTpc == State->Hw.LocalMemPerTpc)) &&
                                           bg->BuiltTexGen == State->Hw.TexPoolGen) {
                                    rep[6] = bg->PushVa;
                                    rep[7] = (ULONGLONG)bg->PushWords;
                                } else {
                                    rep[6] = 0ULL;
                                    rep[7] = 0ULL;
                                }
                            }
                            rep[2] = (ULONGLONG)handle;
                        } else {
                            rep[2] = 0ULL;
                            rep[3] = (ULONGLONG)(ULONG)status;
                            rep[4] = State->Hw.GraphBuildDiag[0];
                            rep[5] = State->Hw.GraphBuildDiag[1];
                            rep[6] = State->Hw.GraphBuildDiag[2];
                            rep[7] = State->Hw.GraphBuildDiag[3];
                            status = STATUS_SUCCESS;
                        }
                    }
                }
            }
            if (metas != NULL) ExFreePoolWithTag(metas, 'g6GM');
            if (items != NULL) ExFreePoolWithTag(items, 'g6GB');
        }
        break;
    }

    case GCL6_OP_GRAPH_EXEC: {
        uint32_t gSlot = 0u;
        GclWddmHwEnsureBootedIfNeeded(State);
        if (gcl_rs_ioctl_validate_graph_handle(hdr[2], &gSlot) != GCL_RS_IOCTL_OK ||
            gSlot >= GCL_MAX_GRAPHS ||
            State->GraphOwners == NULL ||
            State->GraphOwners[gSlot] != (PVOID)PsGetCurrentProcess()) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        status = GclHwGraphExec(&State->Hw, gSlot + 1u);
        rep[2] = NT_SUCCESS(status) ? 0ULL : (ULONGLONG)(ULONG)status;
        rep[3] = NT_SUCCESS(status) ? (ULONGLONG)State->Hw.PendingTag : 0ULL;
        break;
    }

    case GCL6_OP_GRAPH_DESTROY: {
        uint32_t gSlot = 0u;
        if (gcl_rs_ioctl_validate_graph_handle(hdr[2], &gSlot) != GCL_RS_IOCTL_OK ||
            gSlot >= GCL_MAX_GRAPHS ||
            State->GraphOwners == NULL ||
            State->GraphOwners[gSlot] != (PVOID)PsGetCurrentProcess()) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        status = GclHwGraphDestroy(&State->Hw, gSlot + 1u);
        if (NT_SUCCESS(status)) {
            State->GraphOwners[gSlot] = NULL;
            InterlockedDecrement(&State->ActiveGraphCount);
            rep[2] = 1ULL;
        }
        break;
    }

    case GCL6_OP_MAP_PEER_BAR1: {
        ULONGLONG peerPa = hdr[2];
        ULONGLONG sizeBytes = hdr[3];
        ULONGLONG targetVa = hdr[4];
        ULONGLONG gpuVa = 0ULL;
        ULONG pages = 0u, slot = GCL_RS_BUF_NOT_FOUND;
        GclWddmHwEnsureBootedIfNeeded(State);
        if (targetVa != 0ULL) {
            BOOLEAN deferTlb = (hdr[5] & 1ULL) != 0ULL;
            if (peerPa != 0ULL) {
                status = GclHwMapPeerAtVaEx(&State->Hw, targetVa, peerPa, sizeBytes, deferTlb);
                rep[2] = NT_SUCCESS(status) ? targetVa : 0ULL;
                rep[3] = 0ULL;
            } else {
                GclHwUnmapPeerAtVaEx(&State->Hw, targetVa, sizeBytes, deferTlb);
                status = STATUS_SUCCESS;
                rep[2] = 0ULL;
                rep[3] = 0ULL;
            }
        } else if (peerPa == 0ULL && hdr[5] == 2ULL) {
            GclHwFlushTlb(&State->Hw);
            status = STATUS_SUCCESS;
            rep[2] = 1ULL;
            rep[3] = 0ULL;
        } else {
            status = GclHwMapPeerBar1(&State->Hw, peerPa, sizeBytes, &gpuVa, &pages);
            if (NT_SUCCESS(status)) {
                slot = gcl_rs_buf_find_free_slot(State->Bufs, GCL_WDDM_MAX_BUFS);
                if (slot < GCL_WDDM_MAX_BUFS) {
                    RtlZeroMemory(&State->Bufs[slot], sizeof(State->Bufs[slot]));
                    State->Bufs[slot].Used = TRUE;
                    State->Bufs[slot].IsPeerBar1 = TRUE;
                    State->Bufs[slot].MappedInGpu = TRUE;
                    State->Bufs[slot].Va = gpuVa;
                    State->Bufs[slot].Len = (ULONGLONG)pages * 4096ULL;
                    State->Bufs[slot].VramPa = peerPa;
                    State->Bufs[slot].VramPages = pages;
                    rep[2] = gpuVa;
                    rep[3] = (ULONGLONG)(slot + 1u);
                } else {
                    GclHwUnmapPeerBar1(&State->Hw, gpuVa, pages);
                    status = STATUS_INSUFFICIENT_RESOURCES;
                }
            }
        }
        break;
    }

    case GCL6_OP_UNMAP_PEER_BAR1: {
        ULONG slot;
        if (hdr[2] < 1ULL || hdr[2] > GCL_WDDM_MAX_BUFS) {
            status = STATUS_INVALID_PARAMETER;
            break;
        }
        slot = gcl_rs_buf_find_slot_by_handle(State->Bufs, GCL_WDDM_MAX_BUFS, hdr[2]);
        if (slot < GCL_WDDM_MAX_BUFS && State->Bufs[slot].IsPeerBar1) {
            ULONGLONG va = State->Bufs[slot].Va;
            ULONG pages = State->Bufs[slot].VramPages;
            RtlZeroMemory(&State->Bufs[slot], sizeof(State->Bufs[slot]));
            if (va && pages) {
                GclHwUnmapPeerBar1(&State->Hw, va, pages);
                rep[2] = 1ULL;
            }
        }
        break;
    }

    default:
        status = STATUS_NOT_SUPPORTED;
        break;
    }

    if (NT_SUCCESS(status)) {
        __try {
            ProbeForWrite((PVOID)(ULONG_PTR)Req->rep_ptr, sizeof(rep), 1);
            RtlCopyMemory((PVOID)(ULONG_PTR)Req->rep_ptr, rep, sizeof(rep));
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            status = STATUS_ACCESS_VIOLATION;
        }
    }

    return status;
}

static NTSTATUS
GclWddmHwHandleLaunchEx(
    _Inout_ PGCL_WDDM_HW_STATE State,
    _Inout_ GCL6_LAUNCH_EX *Ex,
    _In_ ULONG InBytes
    )
{
    uint32_t progSlot = 0u;
    PUCHAR codePtr;
    ULONG codeBytes, cb2Bytes;

    GclWddmHwEnsureBootedIfNeeded(State);
    if (gcl_rs_ioctl_validate_launch_req(InBytes, Ex->magic, Ex->prog_id, &progSlot) != GCL_RS_IOCTL_OK ||
        progSlot >= GCL_WDDM_MAX_PROGS || !State->Progs[progSlot].Used) {
        return STATUS_INVALID_PARAMETER;
    }

    State->Seq++;
    Ex->rep[0] = 1ULL;
    Ex->rep[1] = State->Seq;
    codePtr   = State->Progs[progSlot].Code;
    codeBytes = State->Progs[progSlot].TextLen;
    cb2Bytes  = State->Progs[progSlot].C2Len;

    if (State->Hw.HwReady && codePtr != NULL && codeBytes > 0u) {
        NTSTATUS kst = GclHwSubmitKernel(
            &State->Hw, Ex, codePtr, codeBytes,
            cb2Bytes ? (codePtr + codeBytes) : NULL, cb2Bytes);
        Ex->rep[2] = State->Hw.PendingSemVal;
        Ex->rep[3] = ((ULONGLONG)(UINT32)State->Hw.PendingRc) | ((ULONGLONG)State->Hw.Put << 32);
        return kst;
    }

    return State->Hw.HwReady ? STATUS_SUCCESS : STATUS_DEVICE_NOT_READY;
}

static NTSTATUS
GclWddmHwHandleLaunchBatch(
    _Inout_ PGCL_WDDM_HW_STATE State,
    _Inout_ GCL6_LAUNCH_BATCH *Batch,
    _In_ ULONG InBytes
    )
{
    struct gcl_rs_ioctl_launch_batch_plan lbp;
    NTSTATUS status = STATUS_SUCCESS;

    GclWddmHwEnsureBootedIfNeeded(State);
    if (gcl_rs_ioctl_plan_launch_batch(InBytes, Batch->magic, Batch->count, Batch->pad, &lbp) != GCL_RS_IOCTL_OK) {
        return STATUS_INVALID_PARAMETER;
    }
    if (!State->Hw.HwReady) {
        return STATUS_DEVICE_NOT_READY;
    }
    if (!Batch->items_ptr || lbp.count == 0u || lbp.count > GCL_BATCH_SLOTS) {
        return STATUS_INVALID_PARAMETER;
    }

    __try {
        ProbeForRead((PVOID)(ULONG_PTR)Batch->items_ptr, (SIZE_T)lbp.items_bytes, 1);
        RtlCopyMemory(State->BatchItems, (PVOID)(ULONG_PTR)Batch->items_ptr, (SIZE_T)lbp.items_bytes);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return STATUS_ACCESS_VIOLATION;
    }

    {
        ULONG idx = 0u;
        GCL_BATCH_META meta[GCL_BATCH_SLOTS];
        while (idx < lbp.count && NT_SUCCESS(status)) {
            ULONG pid = State->BatchItems[idx].prog_id;
            if (pid != 0xFFFFu && pid != 0xFFFEu &&
                (pid < 1u || pid > GCL_WDDM_MAX_PROGS || !State->Progs[pid - 1u].Used)) {
                status = STATUS_INVALID_PARAMETER;
                break;
            }
            if (pid == 0xFFFFu || pid == 0xFFFEu || State->Progs[pid - 1u].CodeVa != 0ULL) {
                ULONG run = 0u;
                while (idx + run < lbp.count && run < GCL_BATCH_SLOTS) {
                    ULONG npid = State->BatchItems[idx + run].prog_id;
                    if (npid == 0xFFFFu || npid == 0xFFFEu) {
                        if (!NT_SUCCESS(GclHwEnsureCopyCode(&State->Hw))) {
                            status = STATUS_NOT_SUPPORTED;
                            break;
                        }
                        State->BatchItems[idx + run].regs =
                            (npid == 0xFFFEu) ? GclHwCopy2DRegs() : GclHwCopyRegs();
                        RtlZeroMemory(&meta[run], sizeof(meta[run]));
                        meta[run].CodeVa = (npid == 0xFFFEu) ? GCL_COPY2D_EXT_VA : GCL_COPY_EXT_VA;
                        run++;
                        continue;
                    }
                    if (npid < 1u || npid > GCL_WDDM_MAX_PROGS || !State->Progs[npid - 1u].Used) {
                        status = STATUS_INVALID_PARAMETER;
                        break;
                    }
                    if (State->Progs[npid - 1u].CodeVa == 0ULL) break;
                    RtlZeroMemory(&meta[run], sizeof(meta[run]));
                    meta[run].CodeVa    = State->Progs[npid - 1u].CodeVa;
                    meta[run].Cb2Va     = State->Progs[npid - 1u].Cb2Va;
                    meta[run].Cb2Bytes  = State->Progs[npid - 1u].C2Len;
                    meta[run].Cb3Va     = State->Progs[npid - 1u].Cb3Va;
                    meta[run].Cb3Bytes  = State->Progs[npid - 1u].Cb3Bytes;
                    meta[run].Cb4Va     = State->Progs[npid - 1u].Cb4Va;
                    meta[run].Cb4Bytes  = State->Progs[npid - 1u].Cb4Bytes;
                    meta[run].CodeBytes = State->Progs[npid - 1u].TextLen;
                    run++;
                }
                if (NT_SUCCESS(status) && run > 0u) {
                    status = GclHwSubmitBatchMeta(&State->Hw, &State->BatchItems[idx], meta, run);
                    idx += run;
                }
            } else {
                ULONG run = 1u;
                GCL_WDDM_PROG *pr = &State->Progs[pid - 1u];
                while (idx + run < lbp.count && run < GCL_BATCH_SLOTS &&
                       State->BatchItems[idx + run].prog_id == pid) {
                    run++;
                }
                status = GclHwSubmitBatch(
                    &State->Hw, &State->BatchItems[idx], run,
                    pr->Code, pr->TextLen,
                    pr->C2Len ? (pr->Code + pr->TextLen) : NULL, pr->C2Len);
                idx += run;
            }
        }
    }

    if (NT_SUCCESS(status) && lbp.is_sync) {
        status = GclHwWaitPending(&State->Hw);
    }
    State->Seq += lbp.count;
    Batch->rep[0] = NT_SUCCESS(status) ? 1ULL : 0ULL;
    Batch->rep[1] = State->Seq;
    Batch->rep[2] = State->Hw.PendingSemVal;
    Batch->rep[3] = ((ULONGLONG)(UINT32)State->Hw.PendingRc) | ((ULONGLONG)State->Hw.Put << 32);
    return status;
}

static NTSTATUS
GclWddmHwHandleVramXfer(
    _Inout_ PGCL_WDDM_HW_STATE State,
    _Inout_ GCL6_VRAM_XFER *Xf,
    _In_ ULONG InBytes
    )
{
    GCL_WDDM_BUF *binfo;
    struct gcl_rs_ioctl_xfer_plan xp;
    ULONGLONG done = 0ULL;
    NTSTATUS status = STATUS_SUCCESS;

    GclWddmHwEnsureBootedIfNeeded(State);
    binfo = (Xf->buf_id >= 1u && Xf->buf_id <= GCL_WDDM_MAX_BUFS)
        ? &State->Bufs[Xf->buf_id - 1u]
        : NULL;

    if (gcl_rs_ioctl_plan_vram_xfer(
            InBytes, Xf->magic, Xf->buf_id, Xf->is_write,
            Xf->offset, Xf->len, Xf->user_ptr,
            (binfo != NULL && binfo->Used) ? 1u : 0u,
            (binfo != NULL && binfo->Used && binfo->IsGpuVram) ? 1u : 0u,
            (binfo != NULL && binfo->Used && binfo->ChunkCpu != NULL && binfo->ChunkCount > 0u) ? 1u : 0u,
            (binfo != NULL && binfo->Used) ? binfo->Len : 0ULL,
            0u, /* no separate xfer stage buf in WDDM bridge */
            &xp) != GCL_RS_IOCTL_OK) {
        return STATUS_INVALID_PARAMETER;
    }

    if (xp.needs_wait_pending && (State->Hw.PendingTag || State->Hw.Ce2PendingTag)) {
        status = GclHwWaitPending(&State->Hw);
        if (!NT_SUCCESS(status)) {
            return status;
        }
    }

    if (xp.kind == GCL_RS_XFER_KIND_D2D_BATCH) {
        GCL6_D2D_ITEM *ditems = (GCL6_D2D_ITEM *)ExAllocatePool2(
            POOL_FLAG_NON_PAGED, (SIZE_T)xp.copy_bytes, 'd2DW');
        if (ditems == NULL) return STATUS_INSUFFICIENT_RESOURCES;
        __try {
            ProbeForRead((PVOID)(ULONG_PTR)Xf->user_ptr, (SIZE_T)xp.copy_bytes, 1);
            RtlCopyMemory(ditems, (PVOID)(ULONG_PTR)Xf->user_ptr, (SIZE_T)xp.copy_bytes);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            status = STATUS_ACCESS_VIOLATION;
        }
        if (NT_SUCCESS(status)) {
            status = GclHwCeCopyBatch(&State->Hw, ditems, (ULONG)Xf->len);
            if (NT_SUCCESS(status)) done = Xf->len;
        }
        ExFreePoolWithTag(ditems, 'd2DW');
    } else if (xp.kind == GCL_RS_XFER_KIND_D2D_2D) {
        GCL6_D2D_2D d2d;
        __try {
            ProbeForRead((PVOID)(ULONG_PTR)Xf->user_ptr, sizeof(d2d), 1);
            RtlCopyMemory(&d2d, (PVOID)(ULONG_PTR)Xf->user_ptr, sizeof(d2d));
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            status = STATUS_ACCESS_VIOLATION;
        }
        if (NT_SUCCESS(status)) {
            status = GclHwCeCopy2D(&State->Hw, &d2d, (Xf->offset & 1ULL) != 0ULL);
            if (NT_SUCCESS(status)) done = sizeof(d2d);
        }
    } else if (xp.kind == GCL_RS_XFER_KIND_D2D_VRAM_TO_UVA && binfo != NULL) {
        BOOLEAN dstIsSys = GclWddmHwIsUvaAddr(State, Xf->user_ptr);
        status = GclHwCopyD2DEx(&State->Hw, binfo->Va + Xf->offset, Xf->user_ptr, xp.copy_bytes, dstIsSys);
        if (NT_SUCCESS(status)) done = xp.copy_bytes;
    } else if (xp.kind == GCL_RS_XFER_KIND_D2D_UVA_TO_VRAM && binfo != NULL) {
        status = GclHwCopyD2DEx(&State->Hw, Xf->user_ptr, binfo->Va + Xf->offset, xp.copy_bytes, TRUE);
        if (NT_SUCCESS(status)) done = xp.copy_bytes;
    } else if (xp.kind == GCL_RS_XFER_KIND_ASYNC_UVA_TO_VRAM && binfo != NULL) {
        ULONG ceTag = 0u;
        status = GclHwCeCopyAsync(&State->Hw, Xf->user_ptr, binfo->Va + Xf->offset, xp.copy_bytes, &ceTag);
        if (NT_SUCCESS(status)) { done = xp.copy_bytes; Xf->offset = (ULONGLONG)ceTag; }
    } else if (xp.kind == GCL_RS_XFER_KIND_ASYNC_VRAM_TO_UVA && binfo != NULL) {
        ULONG ceTag = 0u;
        status = GclHwCeCopyAsync(&State->Hw, binfo->Va + Xf->offset, Xf->user_ptr, xp.copy_bytes, &ceTag);
        if (NT_SUCCESS(status)) { done = xp.copy_bytes; Xf->offset = (ULONGLONG)ceTag; }
    } else if (xp.kind == GCL_RS_XFER_KIND_HOST_GPU_VRAM && binfo != NULL) {
        status = GclHwCopyVram(
            &State->Hw, binfo->Va, Xf->offset,
            (PVOID)(ULONG_PTR)Xf->user_ptr, xp.copy_bytes, (xp.is_write_dir != 0u));
        if (NT_SUCCESS(status)) done = xp.copy_bytes;
    } else if (xp.kind == GCL_RS_XFER_KIND_HOST_SYSMEM_CHUNKS && binfo != NULL) {
        ULONGLONG total = xp.copy_bytes;
        ULONGLONG curOff = Xf->offset;
        ULONGLONG copied = 0ULL;
        BOOLEAN isWrite = (xp.is_write_dir != 0u);
        __try {
            if (isWrite) ProbeForRead((PVOID)(ULONG_PTR)Xf->user_ptr, (SIZE_T)total, 1);
            else         ProbeForWrite((PVOID)(ULONG_PTR)Xf->user_ptr, (SIZE_T)total, 1);
            while (copied < total) {
                ULONG cIdx = (ULONG)(curOff / GCL_WDDM_DMA_CHUNK);
                ULONG cOff = (ULONG)(curOff % GCL_WDDM_DMA_CHUNK);
                ULONGLONG rem = total - copied;
                ULONGLONG chunkRem = GCL_WDDM_DMA_CHUNK - (ULONGLONG)cOff;
                SIZE_T take = (SIZE_T)((rem < chunkRem) ? rem : chunkRem);
                if (cIdx >= binfo->ChunkCount || binfo->ChunkCpu[cIdx] == NULL) {
                    status = STATUS_INVALID_PARAMETER;
                    break;
                }
                if (isWrite) {
                    RtlCopyMemory(binfo->ChunkCpu[cIdx] + cOff, (PUCHAR)(ULONG_PTR)Xf->user_ptr + copied, take);
                } else {
                    RtlCopyMemory((PUCHAR)(ULONG_PTR)Xf->user_ptr + copied, binfo->ChunkCpu[cIdx] + cOff, take);
                }
                copied += take;
                curOff += take;
            }
            if (NT_SUCCESS(status)) done = copied;
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            status = STATUS_ACCESS_VIOLATION;
        }
    } else if (xp.kind == GCL_RS_XFER_KIND_NOOP) {
        done = 0ULL;
    } else {
        status = STATUS_NOT_SUPPORTED;
    }

    if (NT_SUCCESS(status)) {
        Xf->rep = done;
    }
    return status;
}

static NTSTATUS
GclWddmHwHandleMapDoorbell(
    _Inout_ PGCL_WDDM_HW_STATE State,
    _Out_ GCL6_UM_DOORBELL *Um
    )
{
    ULONGLONG paUserd;
    ULONG selUserd;
    ULONG userdPageOff;
    ULONG gpPutOff;
    ULONG dbPageOff;
    ULONG dbOff;
    SIZE_T bar0Len;
    PVOID kvas[7];
    SIZE_T lens[7];
    MEMORY_CACHING_TYPE cts[7];
    ULONG i;
    BOOLEAN ok = TRUE;
    PEPROCESS curProc = PsGetCurrentProcess();

    GclWddmHwEnsureBootedIfNeeded(State);
    if (!State->Hw.HwReady || State->Hw.Bar0 == NULL) {
        return STATUS_DEVICE_NOT_READY;
    }

    if (State->UmMapped) {
        if (State->UmProcess == curProc) {
            paUserd = State->Hw.ApAddr[1];
            selUserd = (ULONG)((paUserd & ~(ULONGLONG)(1048576ULL - 1ULL)) >> 16);
            gpPutOff = (ULONG)(paUserd & 0xFFFULL) + GCL_GP_PUT;
            dbOff = GCL_DOORBELL & 0xFFFULL;
            GclHwPublishUmState(&State->Hw);
            RtlZeroMemory(Um, sizeof(*Um));
            Um->magic = GCL6_MAGIC;
            Um->cb0_va = (ULONGLONG)(ULONG_PTR)State->UmVas[0];
            Um->qmd0_va = (ULONGLONG)(ULONG_PTR)State->UmVas[1];
            Um->sem_va = (ULONGLONG)(ULONG_PTR)State->UmVas[2];
            Um->ring_va = (ULONGLONG)(ULONG_PTR)State->UmVas[3];
            Um->userd_va = (ULONGLONG)(ULONG_PTR)State->UmVas[4];
            Um->doorbell_va = (ULONGLONG)(ULONG_PTR)State->UmVas[5];
            Um->userd_sel = selUserd;
            Um->gp_put_off = gpPutOff;
            Um->doorbell_off = dbOff;
            Um->runlist = State->Hw.Runlist;
            Um->last_window = State->Hw.LastWindow;
            Um->status = 1u;
            Um->push_va = (ULONGLONG)(ULONG_PTR)State->UmVas[6];
            Um->cb_bytes = (ULONG)((SIZE_T)GCL_BATCH_SLOTS * GCL_CB_SLOT_BYTES);
            Um->qmd_bytes = (ULONG)((SIZE_T)GCL_BATCH_SLOTS * GCL_PG);
            Um->push_bytes = (ULONG)(32u * PAGE_SIZE);
            Um->ce_ready = (State->Hw.CeReady && !State->Hw.CeDisabled) ? 1u : 0u;
            return STATUS_SUCCESS;
        }
        if (State->UmProcess != NULL && PsGetProcessExitStatus(State->UmProcess) != STATUS_PENDING) {
            (VOID)GclHwWaitPending(&State->Hw);
            GclWddmHwUnmapUmDoorbell(State);
        } else {
            return STATUS_DEVICE_BUSY;
        }
    }

    (VOID)GclHwEnsureCopyCode(&State->Hw);
    paUserd = State->Hw.ApAddr[1];
    selUserd = (ULONG)((paUserd & ~(ULONGLONG)(1048576ULL - 1ULL)) >> 16);
    userdPageOff = GCL_APERTURE + (ULONG)(paUserd & (1048576ULL - 1ULL) & ~0xFFFULL);
    gpPutOff = (ULONG)(paUserd & 0xFFFULL) + GCL_GP_PUT;
    dbPageOff = GCL_DOORBELL & ~0xFFFULL;
    dbOff = GCL_DOORBELL & 0xFFFULL;
    bar0Len = State->Bar0Len ? State->Bar0Len : State->Hw.Bar0Len;

    kvas[0] = State->Hw.KernelCbBuf.Cpu;
    kvas[1] = State->Hw.KernelQmdBuf.Cpu;
    kvas[2] = State->Hw.KernelSemBuf.Cpu;
    kvas[3] = State->Hw.ImageBuf.Cpu + 5u * GCL_PG;
    kvas[4] = NULL;
    kvas[5] = NULL;
    kvas[6] = State->Hw.KernelPushBuf.Cpu;
    lens[0] = (SIZE_T)GCL_BATCH_SLOTS * GCL_CB_SLOT_BYTES;
    lens[1] = (SIZE_T)GCL_BATCH_SLOTS * GCL_PG;
    lens[2] = PAGE_SIZE;
    lens[3] = PAGE_SIZE;
    lens[4] = PAGE_SIZE;
    lens[5] = PAGE_SIZE;
    lens[6] = 32u * PAGE_SIZE;
    cts[0] = MmCached; cts[1] = MmCached; cts[2] = MmCached; cts[3] = MmCached;
    cts[4] = MmNonCached; cts[5] = MmNonCached; cts[6] = MmCached;

    if (State->UmProcess != NULL) {
        ObDereferenceObject(State->UmProcess);
        State->UmProcess = NULL;
    }
    State->UmProcess = curProc;
    ObReferenceObject(State->UmProcess);

    for (i = 0u; i < 7u; ++i) {
        if (i == 4u || i == 5u) {
            ULONGLONG pageOff = (i == 4u) ? (ULONGLONG)userdPageOff : (ULONGLONG)dbPageOff;
            if (!State->Hw.Bar0Pa || pageOff > bar0Len || lens[i] > bar0Len - pageOff) {
                ok = FALSE;
                break;
            }
            State->UmVas[i] = GclWddmHwMapMmioRegion(
                State->Hw.Bar0Pa + pageOff,
                lens[i],
                State->Hw.Bar0Pa,
                bar0Len,
                &State->UmSecBases[i]);
        } else {
            State->UmVas[i] = GclWddmHwMapRegion(kvas[i], lens[i], cts[i], &State->UmMdls[i]);
        }
        if (State->UmVas[i] == NULL) {
            ok = FALSE;
            break;
        }
    }

    if (ok) {
        GclHwPublishUmState(&State->Hw);
        State->UmMapped = TRUE;
        InterlockedExchange(&State->UmMappedFlag, 1);
        RtlZeroMemory(Um, sizeof(*Um));
        Um->magic = GCL6_MAGIC;
        Um->cb0_va = (ULONGLONG)(ULONG_PTR)State->UmVas[0];
        Um->qmd0_va = (ULONGLONG)(ULONG_PTR)State->UmVas[1];
        Um->sem_va = (ULONGLONG)(ULONG_PTR)State->UmVas[2];
        Um->ring_va = (ULONGLONG)(ULONG_PTR)State->UmVas[3];
        Um->userd_va = (ULONGLONG)(ULONG_PTR)State->UmVas[4];
        Um->doorbell_va = (ULONGLONG)(ULONG_PTR)State->UmVas[5];
        Um->userd_sel = selUserd;
        Um->gp_put_off = gpPutOff;
        Um->doorbell_off = dbOff;
        Um->runlist = State->Hw.Runlist;
        Um->last_window = State->Hw.LastWindow;
        Um->status = 1u;
        Um->push_va = (ULONGLONG)(ULONG_PTR)State->UmVas[6];
        Um->cb_bytes = (ULONG)lens[0];
        Um->qmd_bytes = (ULONG)lens[1];
        Um->push_bytes = (ULONG)lens[6];
        Um->ce_ready = (State->Hw.CeReady && !State->Hw.CeDisabled) ? 1u : 0u;
        return STATUS_SUCCESS;
    }

    State->UmMapped = TRUE;
    GclWddmHwUnmapUmDoorbell(State);
    return STATUS_INSUFFICIENT_RESOURCES;
}

NTSTATUS
GclWddmHwBridgeDispatch(
    _Inout_ PVOID *BridgeCtxPtr,
    _In_ CONST GCL_WDDM_HW_INIT_INFO *InitInfo,
    _In_ ULONG IoctlCode,
    _In_reads_bytes_opt_(InBytes) CONST VOID *InBuf,
    _In_ ULONG InBytes,
    _Out_writes_bytes_opt_(OutBytes) PVOID OutBuf,
    _In_ ULONG OutBytes,
    _Out_ PULONG BytesWritten
    )
{
    PGCL_WDDM_HW_STATE state = NULL;
    NTSTATUS status;

    if (BytesWritten != NULL) {
        *BytesWritten = 0u;
    }

    switch (IoctlCode) {
    case IOCTL_GCL6_REQ:
    case IOCTL_GCL6_LAUNCH_EX:
    case IOCTL_GCL6_LAUNCH_FAST:
    case IOCTL_GCL6_LAUNCH_BATCH:
    case IOCTL_GCL6_VRAM_XFER:
    case IOCTL_GCL6_MAP_DOORBELL:
        break;
    default:
        return STATUS_NOT_SUPPORTED;
    }

    status = GclWddmHwEnsureState(BridgeCtxPtr, InitInfo, &state);
    if (!NT_SUCCESS(status)) {
        return status;
    }

    KeWaitForSingleObject(&state->Lock, Executive, KernelMode, FALSE, NULL);

    switch (IoctlCode) {
    case IOCTL_GCL6_REQ: {
        CONST GCL6_REQ_PKT *req = (CONST GCL6_REQ_PKT *)InBuf;
        if (req == NULL || InBytes < sizeof(GCL6_REQ_PKT)) {
            status = STATUS_BUFFER_TOO_SMALL;
        } else if (gcl_rs_ioctl_validate_req_pkt(
                       InBytes, req->hdr_ptr, req->hdr_bytes,
                       req->rep_ptr, req->rep_bytes) != GCL_RS_IOCTL_OK) {
            status = STATUS_INVALID_PARAMETER;
        } else {
            status = GclWddmHwHandleReq(state, req);
        }
        break;
    }

    case IOCTL_GCL6_LAUNCH_EX:
    case IOCTL_GCL6_LAUNCH_FAST: {
        GCL6_LAUNCH_EX *ex = (GCL6_LAUNCH_EX *)OutBuf;
        if (ex == NULL || InBytes < sizeof(GCL6_LAUNCH_EX) || OutBytes < sizeof(GCL6_LAUNCH_EX)) {
            status = STATUS_BUFFER_TOO_SMALL;
        } else {
            status = GclWddmHwHandleLaunchEx(state, ex, InBytes);
            if (BytesWritten != NULL) {
                *BytesWritten = (ULONG)sizeof(GCL6_LAUNCH_EX);
            }
        }
        break;
    }

    case IOCTL_GCL6_LAUNCH_BATCH: {
        GCL6_LAUNCH_BATCH *batch = (GCL6_LAUNCH_BATCH *)OutBuf;
        if (batch == NULL || InBytes < sizeof(GCL6_LAUNCH_BATCH) || OutBytes < sizeof(GCL6_LAUNCH_BATCH)) {
            status = STATUS_BUFFER_TOO_SMALL;
        } else {
            status = GclWddmHwHandleLaunchBatch(state, batch, InBytes);
            if (BytesWritten != NULL) {
                *BytesWritten = (ULONG)sizeof(GCL6_LAUNCH_BATCH);
            }
        }
        break;
    }

    case IOCTL_GCL6_VRAM_XFER: {
        GCL6_VRAM_XFER *xf = (GCL6_VRAM_XFER *)OutBuf;
        if (xf == NULL || InBytes < sizeof(GCL6_VRAM_XFER) || OutBytes < sizeof(GCL6_VRAM_XFER)) {
            status = STATUS_BUFFER_TOO_SMALL;
        } else {
            status = GclWddmHwHandleVramXfer(state, xf, InBytes);
            if (BytesWritten != NULL) {
                *BytesWritten = (ULONG)sizeof(GCL6_VRAM_XFER);
            }
        }
        break;
    }

    case IOCTL_GCL6_MAP_DOORBELL: {
        GCL6_UM_DOORBELL *um = (GCL6_UM_DOORBELL *)OutBuf;
        if (um == NULL || OutBytes < sizeof(GCL6_UM_DOORBELL)) {
            status = STATUS_BUFFER_TOO_SMALL;
        } else {
            status = GclWddmHwHandleMapDoorbell(state, um);
            if (NT_SUCCESS(status) && BytesWritten != NULL) {
                *BytesWritten = (ULONG)sizeof(GCL6_UM_DOORBELL);
            }
        }
        break;
    }

    default:
        status = STATUS_NOT_SUPPORTED;
        break;
    }

    KeReleaseMutex(&state->Lock, FALSE);
    return status;
}
