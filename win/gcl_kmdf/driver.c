#include <ntifs.h>
#include <wdf.h>
#include <wdmguid.h>

static const GUID GCL_BUS_IF_GUID = { 0x496B8280L, 0x6F25, 0x11D0, { 0xBE, 0xAF, 0x08, 0x00, 0x2B, 0xE2, 0x09, 0x2F } };
#include "gcl6_uapi.h"
#include "../../kernel/gcl_rs.h"
typedef struct _GCL_RS_GPU_TOPO_INPUT {
    UINT32 boot0;
    UINT32 num_gpcs_reg;
    UINT32 tpc_per_gpc_reg;
    UINT32 num_fbps_reg;
    UINT32 ltc_per_fbp_reg;
    UINT32 gpc_disable_mask;
    UINT32 fbp_disable_mask;
    UINT32 pad;
    ULONGLONG bar0_len;
    UINT32 tpc_disable_masks[16];
} GCL_RS_GPU_TOPO_INPUT;
C_ASSERT(sizeof(GCL_RS_GPU_TOPO_INPUT) == 104);

typedef struct _GCL_RS_GPU_TOPO {
    UINT32 chip_id;
    UINT32 fuse_base;
    UINT32 sm_per_tpc;
    UINT32 sm_count;
    UINT32 bus_bits;
    UINT32 active_gpcs;
    UINT32 active_tpcs;
    UINT32 active_fbps;
    UINT32 active_ltcs;
    UINT32 pad;
    ULONGLONG l2_bytes;
    ULONGLONG packed_counts;
} GCL_RS_GPU_TOPO;
C_ASSERT(sizeof(GCL_RS_GPU_TOPO) == 56);

extern UINT32 gcl_rs_gpu_topo_fuse_base(UINT32 boot0, ULONGLONG bar0_len);
extern UINT32 gcl_rs_decode_gpu_topo(const GCL_RS_GPU_TOPO_INPUT *input, GCL_RS_GPU_TOPO *out);
#include "gcl_hw.h"
VOID Gcl6TryGpuUnlock(GCL_HW_CTX *hw);

#define GCL6_MAX_BUFS 16384
#define GCL6_MAX_PROGS 16384
#define GCL6_MAX_UVA_PINS 256
#define GCL6_MAX_UVA_MDLS 256
#define GCL6_UVA_CHUNK_BYTES (256ULL * 1024ULL * 1024ULL)

typedef struct _GCL6_UVA_PIN {
    BOOLEAN Used;
    WDFFILEOBJECT Owner;
    ULONGLONG GpuVaBase;
    ULONGLONG PageCount;
    ULONG MdlCount;
    PMDL Mdls[GCL6_MAX_UVA_MDLS];
} GCL6_UVA_PIN;
C_ASSERT(sizeof(GCL6_UVA_PIN) == 2088);
C_ASSERT(FIELD_OFFSET(GCL6_UVA_PIN, Used) == 0);
C_ASSERT(FIELD_OFFSET(GCL6_UVA_PIN, Owner) == 8);
C_ASSERT(FIELD_OFFSET(GCL6_UVA_PIN, GpuVaBase) == 16);
C_ASSERT(FIELD_OFFSET(GCL6_UVA_PIN, PageCount) == 24);
C_ASSERT(FIELD_OFFSET(GCL6_UVA_PIN, MdlCount) == 32);
C_ASSERT(FIELD_OFFSET(GCL6_UVA_PIN, Mdls) == 40);
#define GCL6_PROG_CODE_OFF GCL_CODE_MAX_BYTES
#define GCL6_PROG_ALLOC_BYTES (GCL_CODE_MAX_BYTES + GCL_CB2_MAX_BYTES)
#define GCL6_VRAM_POOL_VA 0x8080000000ULL
#define GCL6_PIN_VA       0x804c800000ULL
#define GCL6_XFER_BYTES   (4ULL * 1024ULL * 1024ULL)
#define GCL6_RING_BYTES   (512ULL * 1024ULL)
#define GCL6_DMA_CHUNK_BYTES (2ULL * 1024ULL * 1024ULL)

typedef struct _GCL6_BUF {
    BOOLEAN Used;
    BOOLEAN IsVram;
    WDFFILEOBJECT Owner;
    ULONGLONG Va;
    ULONGLONG Off;
    ULONGLONG Len;
    WDFCOMMONBUFFER *Chunks;
    PUCHAR *ChunkCpu;
    ULONG ChunkCount;
    BOOLEAN MappedInGpu;
    BOOLEAN IsGpuVram;
    BOOLEAN IsVmm;
    BOOLEAN IsPeerBar1;
    BOOLEAN IsIpcImport;
    ULONG IpcSlot;
    ULONGLONG VramPa;
    ULONG VramPages;
} GCL6_BUF;
C_ASSERT(sizeof(GCL6_BUF) == 88);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, Used) == 0);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, IsVram) == 1);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, Owner) == 8);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, Va) == 16);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, Off) == 24);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, Len) == 32);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, Chunks) == 40);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, ChunkCpu) == 48);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, ChunkCount) == 56);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, MappedInGpu) == 60);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, IsGpuVram) == 61);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, IsVmm) == 62);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, IsPeerBar1) == 63);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, IsIpcImport) == 64);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, IpcSlot) == 68);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, VramPa) == 72);
C_ASSERT(FIELD_OFFSET(GCL6_BUF, VramPages) == 80);

#define GCL_RS_BUF_NOT_FOUND 0xFFFFFFFFU
extern UINT32 gcl_rs_buf_find_slot_by_handle(const GCL6_BUF *bufs, UINT32 max_bufs, ULONGLONG handle_1based);
extern UINT32 gcl_rs_buf_find_free_slot(const GCL6_BUF *bufs, UINT32 max_bufs);
extern UINT32 gcl_rs_buf_find_by_va_range(const GCL6_BUF *bufs, UINT32 max_bufs, ULONGLONG va, ULONGLONG len);
extern UINT32 gcl_rs_uva_pin_find_by_va(const GCL6_UVA_PIN *pins, UINT32 max_pins, ULONGLONG va);
extern UINT32 gcl_rs_uva_pin_find_free_slot(const GCL6_UVA_PIN *pins, UINT32 max_pins);

#define GCL6_MAX_IPC 128
typedef struct _GCL6_IPC_ENTRY {
    BOOLEAN Used;
    BOOLEAN OwnerFreed;
    ULONGLONG Token;
    ULONGLONG Va;
    ULONGLONG Len;
    ULONGLONG VramPa;
    ULONG VramPages;
    ULONG RefCount;
} GCL6_IPC_ENTRY;
C_ASSERT(sizeof(GCL6_IPC_ENTRY) == 48);
C_ASSERT(FIELD_OFFSET(GCL6_IPC_ENTRY, Used) == 0);
C_ASSERT(FIELD_OFFSET(GCL6_IPC_ENTRY, OwnerFreed) == 1);
C_ASSERT(FIELD_OFFSET(GCL6_IPC_ENTRY, Token) == 8);
C_ASSERT(FIELD_OFFSET(GCL6_IPC_ENTRY, Va) == 16);
C_ASSERT(FIELD_OFFSET(GCL6_IPC_ENTRY, Len) == 24);
C_ASSERT(FIELD_OFFSET(GCL6_IPC_ENTRY, VramPa) == 32);
C_ASSERT(FIELD_OFFSET(GCL6_IPC_ENTRY, VramPages) == 40);
C_ASSERT(FIELD_OFFSET(GCL6_IPC_ENTRY, RefCount) == 44);

#define GCL_RS_IPC_OK            0U
#define GCL_RS_IPC_ERR_INVALID   1U
#define GCL_RS_IPC_ERR_FULL      2U
#define GCL_RS_IPC_ERR_NOT_FOUND 3U

typedef struct _GCL_RS_IPC_SLOT_INFO {
    UINT32 slot_1based;
    UINT32 vram_pages;
    ULONGLONG token;
    ULONGLONG va;
    ULONGLONG len;
    ULONGLONG vram_pa;
} GCL_RS_IPC_SLOT_INFO;
C_ASSERT(sizeof(GCL_RS_IPC_SLOT_INFO) == 40);

typedef struct _GCL_RS_IPC_FREE_ACTION {
    UINT32 should_free_vram;
    UINT32 vram_pages;
    ULONGLONG va;
    ULONGLONG vram_pa;
} GCL_RS_IPC_FREE_ACTION;
C_ASSERT(sizeof(GCL_RS_IPC_FREE_ACTION) == 24);

extern UINT32 gcl_rs_ipc_export(
    GCL6_IPC_ENTRY *table, UINT32 max_slots, ULONGLONG *io_next_token,
    UINT32 existing_slot_1based, ULONGLONG va, ULONGLONG len, ULONGLONG vram_pa,
    UINT32 vram_pages, GCL_RS_IPC_SLOT_INFO *out_info);
extern UINT32 gcl_rs_ipc_import(
    GCL6_IPC_ENTRY *table, UINT32 max_slots, ULONGLONG token,
    GCL_RS_IPC_SLOT_INFO *out_info);
extern UINT32 gcl_rs_ipc_close(
    GCL6_IPC_ENTRY *table, UINT32 max_slots, UINT32 slot_1based,
    GCL_RS_IPC_FREE_ACTION *out_action);
extern UINT32 gcl_rs_ipc_owner_free(
    GCL6_IPC_ENTRY *table, UINT32 max_slots, UINT32 slot_1based,
    GCL_RS_IPC_FREE_ACTION *out_action);

#define GCL6_MAX_VMM_PHYS 4096
typedef struct _GCL6_VMM_PHYS {
    BOOLEAN Used;
    WDFFILEOBJECT Owner;
    ULONGLONG PhysPa;
    ULONG Pages;
} GCL6_VMM_PHYS;

typedef struct _GCL6_PROG {
    BOOLEAN Used;
    BOOLEAN Native;
    WDFFILEOBJECT Owner;
    PUCHAR Code;
    ULONG TextLen;
    ULONG C2Len;
    ULONGLONG CodeVa;
    ULONGLONG Cb2Va;
    ULONGLONG Cb3Va;
    ULONG Cb3Bytes;
    ULONGLONG Cb4Va;
    ULONG Cb4Bytes;
} GCL6_PROG;

/* Keep a device's number across prepare/release cycles. A new
 * device may reuse the number only after the old object has gone. */
#define GCL_SLOT_COUNT 10U
static volatile LONG g_GclSlots[GCL_SLOT_COUNT];
static ULONG GclClaimSlot(VOID)
{
    ULONG slot;
    for (slot = 0; slot < GCL_SLOT_COUNT; ++slot) {
        if (InterlockedCompareExchange(&g_GclSlots[slot], 1, 0) == 0) break;
    }
    return slot;
}
static VOID GclReleaseSlot(ULONG slot)
{
    if (slot < GCL_SLOT_COUNT) InterlockedExchange(&g_GclSlots[slot], 0);
}
static ULONG GclActiveDeviceCount(VOID)
{
    ULONG slot, cnt = 0U;
    for (slot = 0; slot < GCL_SLOT_COUNT; ++slot) {
        if (InterlockedCompareExchange(&g_GclSlots[slot], 0, 0) != 0) cnt++;
    }
    return cnt;
}

typedef struct _GCL6_DEV_EXT {
    volatile LONG FastActive;
    WDFSPINLOCK HwLock;
    PMDL UmMdls[7];
    PVOID UmVas[7];
    PVOID UmSecBases[7];
    PEPROCESS UmProcess;
    BOOLEAN UmMapped;
    WDFFILEOBJECT UmOwner;
    WDFFILEOBJECT GraphOwners[GCL_MAX_GRAPHS];
    ULONG DevIdx;
    BOOLEAN OwnsSlot;
    BOOLEAN HasLegacyLink;
    PUCHAR Bar0;
    SIZE_T Bar0Len;
    PUCHAR Bar1;
    SIZE_T Bar1Len;
    WDFDMAENABLER DmaEnabler;
    WDFCOMMONBUFFER RingCb;
    WDFCOMMONBUFFER XferCb;
    PUCHAR RingCpu;
    ULONGLONG RingPa;
    PUCHAR XferCpu;
    ULONGLONG XferPa;
    BOOLEAN XferIsPool;
    PMDL PinMdl;
    WDFFILEOBJECT PinOwner;
    ULONGLONG PinUaddr;
    ULONGLONG PinLen;
    UCHAR Cb3[GCL_CB3_MAX_BYTES];
    BOOLEAN HasCb3;
    UCHAR Cb4[GCL_CB4_MAX_BYTES];
    BOOLEAN HasCb4;
    GCL6_LAUNCH_EX FastLex;
    GCL6_LAUNCH_EX BatchItems[GCL_BATCH_SLOTS];
    ULONGLONG VramBytes;
    ULONGLONG VramPoolOff;
    ULONG Seq;
    ULONG NextProgSlot;
    GCL6_PROG Progs[GCL6_MAX_PROGS];
    GCL6_BUF Bufs[GCL6_MAX_BUFS];
    GCL6_VMM_PHYS VmmPhys[GCL6_MAX_VMM_PHYS];
    GCL6_UVA_PIN UvaPins[GCL6_MAX_UVA_PINS];
    ULONGLONG NextIpcToken;
    GCL6_IPC_ENTRY IpcTable[GCL6_MAX_IPC];
    GCL_HW_CTX Hw;
} GCL6_DEV_EXT;

WDF_DECLARE_CONTEXT_TYPE_WITH_NAME(GCL6_DEV_EXT, Gcl6GetDevExt)

EVT_WDF_DRIVER_DEVICE_ADD Gcl6EvtDeviceAdd;
EVT_WDF_DEVICE_PREPARE_HARDWARE Gcl6EvtPrepareHardware;
EVT_WDF_DEVICE_RELEASE_HARDWARE Gcl6EvtReleaseHardware;
EVT_WDF_IO_QUEUE_IO_DEVICE_CONTROL Gcl6EvtIoDeviceControl;
EVT_WDFDEVICE_WDM_IRP_PREPROCESS Gcl6WdmIoctlPreprocess;
EVT_WDF_FILE_CLEANUP Gcl6EvtFileCleanup;

static VOID Gcl6UnmapUmDoorbell(_Inout_ GCL6_DEV_EXT *ext)
{
    ULONG i;
    PEPROCESS owner = ext->UmProcess;
    BOOLEAN attached = FALSE;
    BOOLEAN canUnmap = FALSE;
    KAPC_STATE apcState;

    if (!ext->UmMapped) return;

    if (owner) {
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

    for (i = 0; i < 7U; i++) {
        if (ext->UmSecBases[i]) {
            if (canUnmap && KeGetCurrentIrql() == PASSIVE_LEVEL) {
                (void)ZwUnmapViewOfSection(ZwCurrentProcess(), ext->UmSecBases[i]);
            }
            ext->UmSecBases[i] = NULL;
            ext->UmVas[i] = NULL;
        } else {
            if (canUnmap && ext->UmVas[i] && ext->UmMdls[i]) {
                MmUnmapLockedPages(ext->UmVas[i], ext->UmMdls[i]);
            }
            if (ext->UmMdls[i]) {
                IoFreeMdl(ext->UmMdls[i]);
            }
            ext->UmVas[i] = NULL;
            ext->UmMdls[i] = NULL;
        }
    }

    if (attached) {
        KeUnstackDetachProcess(&apcState);
    }
    if (owner) {
        ObDereferenceObject(owner);
        ext->UmProcess = NULL;
    }
    ext->UmMapped = FALSE;
    ext->UmOwner = NULL;
}

static PVOID Gcl6MapMmioRegion(
    _In_ ULONGLONG PhysAddr,
    _In_ SIZE_T Bytes,
    _In_ ULONGLONG Bar0Pa,
    _In_ SIZE_T Bar0Len,
    _Out_ PVOID *BaseOut)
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
    if (KeGetCurrentIrql() != PASSIVE_LEVEL) return NULL;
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
    if (!NT_SUCCESS(st) || !base) {
        return NULL;
    }

    /* Recompute offset against actual SectionOffset returned by ZwMapViewOfSection. */
    if ((ULONGLONG)secOff.QuadPart > PhysAddr || (PhysAddr - (ULONGLONG)secOff.QuadPart) + Bytes > viewSize) {
        (void)ZwUnmapViewOfSection(ZwCurrentProcess(), base);
        return NULL;
    }
    offsetInView = (SIZE_T)(PhysAddr - (ULONGLONG)secOff.QuadPart);
    *BaseOut = base;
    return (PUCHAR)base + offsetInView;
}

static PVOID Gcl6MapRegion(_In_ PVOID Kva, _In_ SIZE_T Bytes, _In_ MEMORY_CACHING_TYPE CacheType, _Out_ PMDL *MdlOut)
{
    PMDL mdl;
    PVOID uva = NULL;
    *MdlOut = NULL;
    if (!Kva || !Bytes) return NULL;
    mdl = IoAllocateMdl(Kva, (ULONG)Bytes, FALSE, FALSE, NULL);
    if (!mdl) return NULL;
    MmBuildMdlForNonPagedPool(mdl);
    __try {
        uva = MmMapLockedPagesSpecifyCache(mdl, UserMode, CacheType, NULL, FALSE, NormalPagePriority);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        uva = NULL;
    }
    if (!uva) {
        IoFreeMdl(mdl);
        return NULL;
    }
    *MdlOut = mdl;
    return uva;
}

static VOID Gcl6FreeUvaPin(_Inout_ GCL6_DEV_EXT *ext, _In_ ULONG idx, _In_ BOOLEAN ForceUnlock)
{
    ULONG m;
    GCL6_UVA_PIN *p = &ext->UvaPins[idx];
    if (!p->Used) return;
    if (p->GpuVaBase && p->PageCount) {
        if (ForceUnlock) {
            GclHwForceUnmapBigSys(&ext->Hw, p->GpuVaBase, (ULONG)p->PageCount);
        } else {
            NTSTATUS ust = GclHwUnmapBigSys(&ext->Hw, p->GpuVaBase, (ULONG)p->PageCount);
            if (!NT_SUCCESS(ust)) return;
        }
    }
    for (m = 0; m < p->MdlCount; m++) {
        if (p->Mdls[m]) {
            MmUnlockPages(p->Mdls[m]);
            IoFreeMdl(p->Mdls[m]);
            p->Mdls[m] = NULL;
        }
    }
    RtlZeroMemory(p, sizeof(*p));
}

/* Serialize cleanup with both dispatch paths. The WDM fast path already
 * falls back to the sequential queue while FastActive is occupied. */
static BOOLEAN Gcl6EnterDevice(GCL6_DEV_EXT *ext)
{
    LARGE_INTEGER delay;
    delay.QuadPart = -10000LL;
    while (InterlockedCompareExchange(&ext->FastActive, 1, 0) != 0) {
        if (KeGetCurrentIrql() <= APC_LEVEL) KeDelayExecutionThread(KernelMode, FALSE, &delay);
        else return FALSE;
    }
    return TRUE;
}

VOID Gcl6EvtFileCleanup(_In_ WDFFILEOBJECT FileObject)
{
    WDFDEVICE dev = WdfFileObjectGetDevice(FileObject);
    GCL6_DEV_EXT *ext = Gcl6GetDevExt(dev);
    ULONG i;
    BOOLEAN dmaQuiesced = TRUE;
    NTSTATUS wst;
    /* File cleanup runs at PASSIVE_LEVEL. */
    if (!Gcl6EnterDevice(ext)) return;
    {
        BOOLEAN ownsCompute = FALSE;
        if ((ext->UmMapped && ext->UmOwner == FileObject) || (ext->PinMdl && ext->PinOwner == FileObject)) {
            ownsCompute = TRUE;
        }
        if (!ownsCompute) {
            for (i = 0; i < GCL6_MAX_UVA_PINS; i++) {
                if (ext->UvaPins[i].Used && ext->UvaPins[i].Owner == FileObject) { ownsCompute = TRUE; break; }
            }
        }
        if (!ownsCompute) {
            for (i = 0; i < GCL6_MAX_BUFS; i++) {
                if (ext->Bufs[i].Used && ext->Bufs[i].Owner == FileObject) { ownsCompute = TRUE; break; }
            }
        }
        if (!ownsCompute) {
            for (i = 0; i < GCL6_MAX_VMM_PHYS; i++) {
                if (ext->VmmPhys[i].Used && ext->VmmPhys[i].Owner == FileObject) { ownsCompute = TRUE; break; }
            }
        }
        if (!ownsCompute) {
            for (i = 0; i < GCL_MAX_GRAPHS; i++) {
                if (ext->GraphOwners[i] == FileObject) { ownsCompute = TRUE; break; }
            }
        }
        if (!ownsCompute) {
            for (i = 0; i < GCL6_MAX_PROGS; i++) {
                if (ext->Progs[i].Used && ext->Progs[i].Owner == FileObject) { ownsCompute = TRUE; break; }
            }
        }
        if (!ownsCompute) {
            InterlockedExchange(&ext->FastActive, 0);
            return;
        }
    }
    wst = GclHwWaitPending(&ext->Hw);
    if (!NT_SUCCESS(wst)) {
        ULONG prevGrTag = ext->Hw.PendingTag;
        ULONG prevCe2Tag = ext->Hw.Ce2PendingTag;
        NTSTATUS rst = GclHwResetChannel(&ext->Hw);
        wst = GclHwWaitPending(&ext->Hw);
        if (!NT_SUCCESS(rst) || !NT_SUCCESS(wst) || GclHwIsPending(&ext->Hw)) {
            dmaQuiesced = FALSE;
        } else if (!prevGrTag && !prevCe2Tag) {
            dmaQuiesced = FALSE;
        } else if (prevGrTag && ext->Hw.KernelSemBuf.Cpu &&
                   (INT32)(*(volatile ULONG *)ext->Hw.KernelSemBuf.Cpu - prevGrTag) < 0) {
            /* GclHwResetChannel cleared PendingTag on timeout without retiring the GR semaphore. */
            dmaQuiesced = FALSE;
        } else if (prevCe2Tag && ext->Hw.KernelSemBuf.Cpu &&
                   (INT32)(*(volatile ULONG *)(ext->Hw.KernelSemBuf.Cpu + 0x380) - prevCe2Tag) < 0) {
            dmaQuiesced = FALSE;
        } else if (ext->Bar0 && ext->Bar0Len >= 0x410000U &&
                   READ_REGISTER_ULONG((volatile ULONG *)(ext->Bar0 + 0x400700U)) != 0U) {
            dmaQuiesced = FALSE;
        }
    }
    if (ext->UmMapped && ext->UmOwner == FileObject) {
        Gcl6UnmapUmDoorbell(ext);
    }
    for (i = 0; i < GCL6_MAX_UVA_PINS; i++) {
        if (ext->UvaPins[i].Used && ext->UvaPins[i].Owner == FileObject) {
            Gcl6FreeUvaPin(ext, i, !dmaQuiesced);
        }
    }
    {
        PMDL pinMdl = NULL;
        WdfSpinLockAcquire(ext->HwLock);
        if (ext->PinMdl && ext->PinOwner == FileObject) {
            pinMdl = ext->PinMdl;
            ext->PinMdl = NULL;
            ext->PinOwner = NULL;
            ext->PinUaddr = 0;
            ext->PinLen = 0;
        }
        WdfSpinLockRelease(ext->HwLock);
        if (pinMdl) {
            MmUnlockPages(pinMdl);
            IoFreeMdl(pinMdl);
        }
    }
    for (i = 0; i < GCL6_MAX_BUFS; i++) {
        GCL6_BUF *b = &ext->Bufs[i];
        if (!b->Used || b->Owner != FileObject) continue;
        if (!dmaQuiesced) {
            /* Quarantine buffer/DMA mapping rather than freeing/unmapping during live DMA. */
            b->Owner = NULL;
            continue;
        }
        if (b->IsVram && !b->IsVmm) {
            WdfSpinLockAcquire(ext->HwLock);
            if (!b->IsGpuVram) {
                if (ext->VramPoolOff >= b->Len) ext->VramPoolOff -= b->Len;
                else ext->VramPoolOff = 0ULL;
            }
            WdfSpinLockRelease(ext->HwLock);
        }
        if (b->IsPeerBar1) {
            GclHwUnmapPeerBar1(&ext->Hw, b->Va, b->VramPages);
        } else if (b->IsVmm) {
            GclHwVmmFreeVa(&ext->Hw, b->Va, b->VramPages);
        } else if (b->IsGpuVram) {
            BOOLEAN doFree = TRUE;
            ULONGLONG fVa = b->Va, fPa = b->VramPa;
            ULONG fPg = b->VramPages;
            if (b->IpcSlot >= 1U && b->IpcSlot <= GCL6_MAX_IPC) {
                GCL_RS_IPC_FREE_ACTION act;
                WdfSpinLockAcquire(ext->HwLock);
                if (b->IsIpcImport) {
                    (void)gcl_rs_ipc_close(ext->IpcTable, GCL6_MAX_IPC, b->IpcSlot, &act);
                    if (act.should_free_vram) {
                        fVa = act.va; fPa = act.vram_pa; fPg = act.vram_pages;
                        doFree = TRUE;
                    } else {
                        doFree = FALSE;
                    }
                } else {
                    (void)gcl_rs_ipc_owner_free(ext->IpcTable, GCL6_MAX_IPC, b->IpcSlot, &act);
                    doFree = act.should_free_vram ? TRUE : FALSE;
                }
                WdfSpinLockRelease(ext->HwLock);
            }
            if (doFree) {
                GclHwFreeVram(&ext->Hw, fVa, fPa, fPg);
            }
        } else {
            BOOLEAN canDelete = TRUE;
            if (b->MappedInGpu) {
                if (!NT_SUCCESS(GclHwUnmapPages(&ext->Hw, b->Va, (ULONG)(b->Len / 4096ULL)))) {
                    canDelete = FALSE;
                }
            }
            if (canDelete && b->Chunks) {
                ULONG c;
                for (c = 0; c < b->ChunkCount; c++) {
                    if (b->Chunks[c]) WdfObjectDelete(b->Chunks[c]);
                }
                ExFreePoolWithTag(b->Chunks, 'hClG');
            }
            if (canDelete && b->ChunkCpu) ExFreePoolWithTag(b->ChunkCpu, 'pClG');
        }
        RtlZeroMemory(b, sizeof(*b));
    }
    for (i = 0; i < GCL6_MAX_VMM_PHYS; i++) {
        GCL6_VMM_PHYS *vp = &ext->VmmPhys[i];
        if (!vp->Used || vp->Owner != FileObject) continue;
        if (!dmaQuiesced) {
            vp->Owner = NULL;
            continue;
        }
        GclHwVmmFreePhys(&ext->Hw, vp->PhysPa, vp->Pages);
        RtlZeroMemory(vp, sizeof(*vp));
    }
    {
        BOOLEAN anyUsed = FALSE;
        WdfSpinLockAcquire(ext->HwLock);
        for (i = 0; i < GCL6_MAX_BUFS; i++) {
            if (ext->Bufs[i].Used) { anyUsed = TRUE; break; }
        }
        if (!anyUsed) {
            for (i = 0; i < GCL6_MAX_UVA_PINS; i++) {
                if (ext->UvaPins[i].Used) { anyUsed = TRUE; break; }
            }
        }
        if (!anyUsed) {
            for (i = 0; i < GCL6_MAX_VMM_PHYS; i++) {
                if (ext->VmmPhys[i].Used) { anyUsed = TRUE; break; }
            }
        }
        WdfSpinLockRelease(ext->HwLock);
        if (dmaQuiesced && !anyUsed) {
            GclHwReleaseLocalMem(&ext->Hw);
            GclHwReleaseAllBigPts(&ext->Hw);
            if (ext->Hw.Bar1WindowActive && ext->Hw.Bar1MappedBytes > 0ULL &&
                ext->Hw.Bar1MappedBytes < (1ULL << 30) &&
                ext->Hw.Bar1MappedBasePa != ext->Hw.VramFreeBase) {
                GclBar1SlideWindow(&ext->Hw, ext->Hw.VramFreeBase, ext->Hw.Bar1MappedBytes);
            }
        }
    }
    for (i = 0; i < GCL_MAX_GRAPHS; i++) {
        /* Leave an unsynchronized graph reserved until device restart.
         * Its file object must never be dereferenced once cleanup returns. */
        if (ext->GraphOwners[i] == FileObject) {
            if (dmaQuiesced && !NT_SUCCESS(GclHwGraphDestroy(&ext->Hw, i + 1U)))
                dmaQuiesced = FALSE;
            ext->GraphOwners[i] = NULL;
        }
    }
    {
        BOOLEAN anyProgLeft = FALSE;
        BOOLEAN freedAnyProg = FALSE;
        for (i = 0; i < GCL6_MAX_PROGS; i++) {
            PUCHAR oldCode = NULL;
            WdfSpinLockAcquire(ext->HwLock);
            if (ext->Progs[i].Used) {
                if (ext->Progs[i].Owner == FileObject) {
                    if (dmaQuiesced) {
                        oldCode = ext->Progs[i].Code;
                        RtlZeroMemory(&ext->Progs[i], sizeof(ext->Progs[i]));
                        freedAnyProg = TRUE;
                    } else {
                        ext->Progs[i].Owner = NULL;
                        anyProgLeft = TRUE;
                    }
                } else {
                    anyProgLeft = TRUE;
                }
            }
            WdfSpinLockRelease(ext->HwLock);
            if (oldCode) ExFreePoolWithTag(oldCode, '6LCG');
        }
        if (dmaQuiesced && freedAnyProg && !anyProgLeft && !ext->Hw.GraphArenaUsed) {
            GclHwArenaReset(&ext->Hw);
        }
        if (dmaQuiesced && !anyProgLeft && !ext->Hw.GraphArenaUsed) {
            BOOLEAN anyAllocLeft = FALSE;
            WdfSpinLockAcquire(ext->HwLock);
            for (i = 0; i < GCL6_MAX_BUFS; i++) if (ext->Bufs[i].Used) { anyAllocLeft = TRUE; break; }
            if (!anyAllocLeft) for (i = 0; i < GCL6_MAX_UVA_PINS; i++) if (ext->UvaPins[i].Used) { anyAllocLeft = TRUE; break; }
            if (!anyAllocLeft) for (i = 0; i < GCL6_MAX_VMM_PHYS; i++) if (ext->VmmPhys[i].Used) { anyAllocLeft = TRUE; break; }
            WdfSpinLockRelease(ext->HwLock);
            if (!anyAllocLeft) {
                ext->Hw.Cb3Bytes = 0U;
                ext->Hw.Cb4Bytes = 0U;
                GclHwResetChannel(&ext->Hw);
                GclHwArenaReset(&ext->Hw);
                GclHwPublishUmState(&ext->Hw);
            }
        }
    }
    InterlockedExchange(&ext->FastActive, 0);
}

static VOID Gcl6UnpinUserLocked(_Inout_ GCL6_DEV_EXT *ext)
{
    if (ext->PinMdl) {
        MmUnlockPages(ext->PinMdl);
        IoFreeMdl(ext->PinMdl);
        ext->PinMdl = NULL;
    }
    ext->PinOwner = NULL;
    ext->PinUaddr = 0;
    ext->PinLen = 0;
}

NTSTATUS DriverEntry(_In_ PDRIVER_OBJECT DriverObject, _In_ PUNICODE_STRING RegistryPath)
{
    WDF_DRIVER_CONFIG cfg;
    WDF_DRIVER_CONFIG_INIT(&cfg, Gcl6EvtDeviceAdd);
    return WdfDriverCreate(DriverObject, RegistryPath, WDF_NO_OBJECT_ATTRIBUTES, &cfg, WDF_NO_HANDLE);
}

NTSTATUS Gcl6EvtPrepareHardware(
    _In_ WDFDEVICE Device,
    _In_ WDFCMRESLIST ResourcesRaw,
    _In_ WDFCMRESLIST ResourcesTranslated)
{
    GCL6_DEV_EXT *ext = Gcl6GetDevExt(Device);
    ULONG i, cnt = WdfCmResourceListGetCount(ResourcesTranslated);
    ULONG memIdx = 0;
    WDF_DMA_ENABLER_CONFIG dmaCfg;
    NTSTATUS st;
    UNREFERENCED_PARAMETER(ResourcesRaw);

    for (i = 0; i < cnt; i++) {
        PCM_PARTIAL_RESOURCE_DESCRIPTOR desc = WdfCmResourceListGetDescriptor(ResourcesTranslated, i);
        if (desc->Type == CmResourceTypeMemory) {
            SIZE_T len = (SIZE_T)desc->u.Memory.Length;
            if (memIdx == 0) {
                ext->Hw.Bar0Pa = (ULONGLONG)desc->u.Memory.Start.QuadPart;
                ext->Bar0 = (PUCHAR)MmMapIoSpaceEx(desc->u.Memory.Start, len, PAGE_READWRITE | PAGE_NOCACHE);
                if (ext->Bar0) ext->Bar0Len = len;
            } else if (memIdx == 1) {
                SIZE_T mapBytes = (len > (256ULL << 20)) ? 4096U : len;
                ext->Hw.Bar1Pa = (ULONGLONG)desc->u.Memory.Start.QuadPart;
                ext->Hw.Bar1Len = len;
                ext->Bar1 = (PUCHAR)MmMapIoSpaceEx(desc->u.Memory.Start, mapBytes, PAGE_READWRITE | PAGE_NOCACHE);
                if (ext->Bar1) ext->Bar1Len = mapBytes;
                ext->Hw.Bar1 = ext->Bar1;
            } else if (memIdx == 2) {
                ext->Hw.Bar3Pa = (ULONGLONG)desc->u.Memory.Start.QuadPart;
            }
            memIdx++;
        }
    }

    WdfDeviceSetAlignmentRequirement(Device, FILE_64_BYTE_ALIGNMENT);
    WDF_DMA_ENABLER_CONFIG_INIT(&dmaCfg, WdfDmaProfileScatterGather64Duplex, GCL6_XFER_BYTES);
    st = WdfDmaEnablerCreate(Device, &dmaCfg, WDF_NO_OBJECT_ATTRIBUTES, &ext->DmaEnabler);
    if (NT_SUCCESS(st)) {
        PHYSICAL_ADDRESS pa;
        if (NT_SUCCESS(WdfCommonBufferCreate(ext->DmaEnabler, GCL6_RING_BYTES, WDF_NO_OBJECT_ATTRIBUTES, &ext->RingCb))) {
            ext->RingCpu = (PUCHAR)WdfCommonBufferGetAlignedVirtualAddress(ext->RingCb);
            pa = WdfCommonBufferGetAlignedLogicalAddress(ext->RingCb);
            ext->RingPa = (ULONGLONG)pa.QuadPart;
        }
        if (NT_SUCCESS(WdfCommonBufferCreate(ext->DmaEnabler, GCL6_XFER_BYTES, WDF_NO_OBJECT_ATTRIBUTES, &ext->XferCb))) {
            ext->XferCpu = (PUCHAR)WdfCommonBufferGetAlignedVirtualAddress(ext->XferCb);
            pa = WdfCommonBufferGetAlignedLogicalAddress(ext->XferCb);
            ext->XferPa = (ULONGLONG)pa.QuadPart;
        }
    }
    if (!ext->XferCpu) {
        ext->XferCpu = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, GCL6_XFER_BYTES, '6LCG');
        if (ext->XferCpu) {
            PHYSICAL_ADDRESS pa = MmGetPhysicalAddress(ext->XferCpu);
            ext->XferPa = (ULONGLONG)pa.QuadPart;
            ext->XferIsPool = TRUE;
        }
    }
    if (!ext->RingCpu) {
        ext->RingCpu = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, GCL6_RING_BYTES, '6LCG');
        if (ext->RingCpu) {
            PHYSICAL_ADDRESS pa = MmGetPhysicalAddress(ext->RingCpu);
            ext->RingPa = (ULONGLONG)pa.QuadPart;
        }
    }
    ext->Hw.Device = Device;
    ext->Hw.DmaEnabler = ext->DmaEnabler;
    ext->Hw.Bar0 = ext->Bar0;
    ext->Hw.Bar0Len = ext->Bar0Len;
    {
        ULONG bus = 0, addr = 0, lenOut = 0;
        if (NT_SUCCESS(WdfDeviceQueryProperty(Device, DevicePropertyBusNumber, sizeof(bus), &bus, &lenOut)) &&
            NT_SUCCESS(WdfDeviceQueryProperty(Device, DevicePropertyAddress, sizeof(addr), &addr, &lenOut))) {
            ULONG dev = (addr >> 16) & 0x1F;
            ULONG fn = addr & 0x7;
            ext->Hw.PciBdf = ((bus & 0xFF) << 8) | (dev << 3) | fn;
        }
        if (NT_SUCCESS(WdfFdoQueryForInterface(Device, &GCL_BUS_IF_GUID,
                                               (PINTERFACE)&ext->Hw.BusIf, sizeof(BUS_INTERFACE_STANDARD), 1, NULL))) {
            UINT32 id = 0;
            ext->Hw.HasBusIf = TRUE;
            if (ext->Hw.BusIf.GetBusData(ext->Hw.BusIf.Context, PCI_WHICHSPACE_CONFIG, &id, 0, sizeof(id)) == sizeof(id) &&
                id != 0 && id != 0xFFFFFFFFU) {
                ext->Hw.BoardId = id;
            }
        }
    }
    Gcl6TryGpuUnlock(&ext->Hw);
    if (ext->DevIdx == 0U && !ext->HasLegacyLink) {
        DECLARE_CONST_UNICODE_STRING(legacyNt, L"\\Device\\GclKmdf0");
        DECLARE_CONST_UNICODE_STRING(legacyDos, L"\\DosDevices\\GclKmdf");
        if (NT_SUCCESS(IoCreateSymbolicLink((PUNICODE_STRING)&legacyDos, (PUNICODE_STRING)&legacyNt))) {
            ext->HasLegacyLink = TRUE;
        }
    }

    return STATUS_SUCCESS;
}

NTSTATUS Gcl6EvtReleaseHardware(_In_ WDFDEVICE Device, _In_ WDFCMRESLIST ResourcesTranslated)
{
    GCL6_DEV_EXT *ext = Gcl6GetDevExt(Device);
    ULONG i;
    UNREFERENCED_PARAMETER(ResourcesTranslated);
    Gcl6UnmapUmDoorbell(ext);
    GclHwStop(&ext->Hw);
    if (ext->Hw.HasBusIf && ext->Hw.BusIf.InterfaceDereference) {
        ext->Hw.BusIf.InterfaceDereference(ext->Hw.BusIf.Context);
        ext->Hw.HasBusIf = FALSE;
    }
    for (i = 0; i < GCL6_MAX_BUFS; i++) {
        if (ext->Bufs[i].Chunks) {
            ULONG c;
            for (c = 0; c < ext->Bufs[i].ChunkCount; c++) {
                if (ext->Bufs[i].Chunks[c]) WdfObjectDelete(ext->Bufs[i].Chunks[c]);
            }
            ExFreePoolWithTag(ext->Bufs[i].Chunks, 'cBlG');
            if (ext->Bufs[i].ChunkCpu) ExFreePoolWithTag(ext->Bufs[i].ChunkCpu, 'cPlG');
            ext->Bufs[i].Chunks = NULL;
            ext->Bufs[i].ChunkCpu = NULL;
            ext->Bufs[i].ChunkCount = 0;
        }
    }
    Gcl6UnpinUserLocked(ext);
    for (i = 0; i < GCL6_MAX_PROGS; i++) {
        if (ext->Progs[i].Code) {
            ExFreePoolWithTag(ext->Progs[i].Code, '6LCG');
            ext->Progs[i].Code = NULL;
        }
        ext->Progs[i].Used = FALSE;
    }
    if (ext->HasLegacyLink) {
        DECLARE_CONST_UNICODE_STRING(legacyDos, L"\\DosDevices\\GclKmdf");
        IoDeleteSymbolicLink((PUNICODE_STRING)&legacyDos);
        ext->HasLegacyLink = FALSE;
    }
    if (ext->Bar0) { MmUnmapIoSpace(ext->Bar0, ext->Bar0Len); ext->Bar0 = NULL; ext->Bar0Len = 0; }
    if (ext->Bar1) { MmUnmapIoSpace(ext->Bar1, ext->Bar1Len); ext->Bar1 = NULL; ext->Bar1Len = 0; ext->Hw.Bar1 = NULL; ext->Hw.Bar1Len = 0; }
    if (ext->XferIsPool && ext->XferCpu) { ExFreePoolWithTag(ext->XferCpu, '6LCG'); ext->XferCpu = NULL; }
    if (!ext->RingCb && ext->RingCpu) { ExFreePoolWithTag(ext->RingCpu, '6LCG'); ext->RingCpu = NULL; }
    return STATUS_SUCCESS;
}

static EVT_WDF_OBJECT_CONTEXT_DESTROY Gcl6DestroyDevice;
static VOID Gcl6DestroyDevice(_In_ WDFOBJECT Object)
{
    GCL6_DEV_EXT *ext = Gcl6GetDevExt(Object);
    if (ext && ext->OwnsSlot) {
        ext->OwnsSlot = FALSE;
        GclReleaseSlot(ext->DevIdx);
    }
}

NTSTATUS Gcl6EvtDeviceAdd(_In_ WDFDRIVER Driver, _Inout_ PWDFDEVICE_INIT DeviceInit)
{
    NTSTATUS st;
    WDF_PNPPOWER_EVENT_CALLBACKS pnp;
    WDF_OBJECT_ATTRIBUTES attrs;
    WDFDEVICE dev;
    WDF_IO_QUEUE_CONFIG qcfg;
    GCL6_DEV_EXT *ext;
    ULONG devIdx = GclClaimSlot();
    WCHAR ntBuf[]  = L"\\Device\\GclKmdf0";
    WCHAR dosBuf[] = L"\\DosDevices\\GclKmdf0";
    UNICODE_STRING ntName, dosName;
    UNREFERENCED_PARAMETER(Driver);

    if (devIdx >= GCL_SLOT_COUNT) return STATUS_INSUFFICIENT_RESOURCES;
    ntBuf[15] = (WCHAR)(L'0' + devIdx);
    dosBuf[19] = (WCHAR)(L'0' + devIdx);
    RtlInitUnicodeString(&ntName, ntBuf);
    RtlInitUnicodeString(&dosName, dosBuf);

    st = WdfDeviceInitAssignName(DeviceInit, &ntName);
    if (!NT_SUCCESS(st)) { GclReleaseSlot(devIdx); return st; }

    WDF_PNPPOWER_EVENT_CALLBACKS_INIT(&pnp);
    pnp.EvtDevicePrepareHardware = Gcl6EvtPrepareHardware;
    pnp.EvtDeviceReleaseHardware = Gcl6EvtReleaseHardware;
    WdfDeviceInitSetPnpPowerEventCallbacks(DeviceInit, &pnp);
    st = WdfDeviceInitAssignWdmIrpPreprocessCallback(DeviceInit, Gcl6WdmIoctlPreprocess, IRP_MJ_DEVICE_CONTROL, NULL, 0);
    if (!NT_SUCCESS(st)) { GclReleaseSlot(devIdx); return st; }
    {
        WDF_FILEOBJECT_CONFIG fcfg;
        WDF_FILEOBJECT_CONFIG_INIT(&fcfg, NULL, NULL, Gcl6EvtFileCleanup);
        WdfDeviceInitSetFileObjectConfig(DeviceInit, &fcfg, WDF_NO_OBJECT_ATTRIBUTES);
    }

    WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&attrs, GCL6_DEV_EXT);
    attrs.EvtDestroyCallback = Gcl6DestroyDevice;
    st = WdfDeviceCreate(&DeviceInit, &attrs, &dev);
    if (!NT_SUCCESS(st)) { GclReleaseSlot(devIdx); return st; }

    ext = Gcl6GetDevExt(dev);
    RtlZeroMemory(ext, sizeof(*ext));
    ext->DevIdx = devIdx;
    ext->OwnsSlot = TRUE;
    ext->Hw.VaOrdinal = devIdx;
    ext->VramBytes = 24ULL * 1024ULL * 1024ULL * 1024ULL;
    WDF_OBJECT_ATTRIBUTES_INIT(&attrs);
    attrs.ParentObject = dev;
    st = WdfSpinLockCreate(&attrs, &ext->HwLock);
    if (!NT_SUCCESS(st)) return st;

    st = WdfDeviceCreateSymbolicLink(dev, &dosName);
    if (!NT_SUCCESS(st)) return st;

    WDF_IO_QUEUE_CONFIG_INIT_DEFAULT_QUEUE(&qcfg, WdfIoQueueDispatchSequential);
    qcfg.EvtIoDeviceControl = Gcl6EvtIoDeviceControl;
    return WdfIoQueueCreate(dev, &qcfg, WDF_NO_OBJECT_ATTRIBUTES, WDF_NO_HANDLE);
}

static VOID Gcl6FillReadBoot0Reply(_In_ GCL6_DEV_EXT *ext, _Inout_updates_(8) ULONGLONG rep[8])
{
    UINT32 boot0 = ext->Bar0 ? READ_REGISTER_ULONG((volatile ULONG *)ext->Bar0) : 0U;
    GCL_RS_GPU_TOPO_INPUT topoIn;
    GCL_RS_GPU_TOPO topoOut;
    RtlZeroMemory(&topoIn, sizeof(topoIn));
    RtlZeroMemory(&topoOut, sizeof(topoOut));
    topoIn.boot0 = boot0;
    topoIn.bar0_len = (ULONGLONG)ext->Bar0Len;
    if (ext->Bar0 && ext->Bar0Len >= 0x100000U) {
        UINT32 fuseBase = gcl_rs_gpu_topo_fuse_base(boot0, (ULONGLONG)ext->Bar0Len);
        UINT32 numGpcs, g;
        topoIn.num_gpcs_reg = READ_REGISTER_ULONG((volatile ULONG *)((PUCHAR)ext->Bar0 + 0x022430U));
        topoIn.tpc_per_gpc_reg = READ_REGISTER_ULONG((volatile ULONG *)((PUCHAR)ext->Bar0 + 0x022434U));
        topoIn.num_fbps_reg = READ_REGISTER_ULONG((volatile ULONG *)((PUCHAR)ext->Bar0 + 0x022438U));
        topoIn.ltc_per_fbp_reg = READ_REGISTER_ULONG((volatile ULONG *)((PUCHAR)ext->Bar0 + 0x022450U));
        topoIn.gpc_disable_mask = READ_REGISTER_ULONG((volatile ULONG *)((PUCHAR)ext->Bar0 + fuseBase + 0x1cU));
        topoIn.fbp_disable_mask = READ_REGISTER_ULONG((volatile ULONG *)((PUCHAR)ext->Bar0 + fuseBase + 0x14U));
        numGpcs = topoIn.num_gpcs_reg & 0x1FU;
        if (numGpcs > 0U && numGpcs <= 16U) {
            for (g = 0; g < numGpcs; g++) {
                if (topoIn.gpc_disable_mask & (1U << g)) continue;
                topoIn.tpc_disable_masks[g] = READ_REGISTER_ULONG((volatile ULONG *)((PUCHAR)ext->Bar0 + fuseBase + 0x38U + g * 4U));
            }
        }
        gcl_rs_decode_gpu_topo(&topoIn, &topoOut);
    }
    (void)gcl_rs_ioctl_pack_boot0_reply(
        rep, boot0, ext->Hw.BoardId, topoOut.sm_count,
        topoOut.l2_bytes, topoOut.bus_bits, topoOut.packed_counts);
}

static VOID Gcl6FillMemInfoReply(_Inout_ GCL6_DEV_EXT *ext, _Inout_updates_(8) ULONGLONG rep[8])
{
    ULONGLONG totalVram = ext->Hw.VramBytes ? ext->Hw.VramBytes : ext->VramBytes;
    ULONGLONG hwFreeVram = 0ULL;
    ULONGLONG poolOff = 0ULL;
    if (ext->Hw.VramReady) {
        /* GclHwQueryFreeVram acquires SubmitLock (FAST_MUTEX); caller must be at <= APC_LEVEL with no spinlock held. */
        hwFreeVram = GclHwQueryFreeVram(&ext->Hw);
    } else {
        WdfSpinLockAcquire(ext->HwLock);
        poolOff = ext->VramPoolOff;
        WdfSpinLockRelease(ext->HwLock);
    }
    (void)gcl_rs_ioctl_pack_mem_info_reply(
        rep, totalVram, ext->Hw.VramReady ? 1U : 0U, hwFreeVram, poolOff);
}

NTSTATUS Gcl6WdmIoctlPreprocess(_In_ WDFDEVICE Device, _Inout_ PIRP Irp)
{
    PIO_STACK_LOCATION sp = IoGetCurrentIrpStackLocation(Irp);
    if (sp->Parameters.DeviceIoControl.IoControlCode == IOCTL_GCL6_REQ &&
        sp->Parameters.DeviceIoControl.InputBufferLength >= sizeof(GCL6_REQ_PKT) &&
        Irp->AssociatedIrp.SystemBuffer != NULL) {
        GCL6_DEV_EXT *ext = Gcl6GetDevExt(Device);
        GCL6_REQ_PKT *req = (GCL6_REQ_PKT *)Irp->AssociatedIrp.SystemBuffer;
        if (gcl_rs_ioctl_classify_preprocess_req(
                1U,
                sp->Parameters.DeviceIoControl.InputBufferLength,
                (Irp->RequestorMode == UserMode) ? 1U : 0U,
                (KeGetCurrentIrql() == PASSIVE_LEVEL) ? 1U : 0U,
                1U,
                ext->Hw.HwReady ? 1U : 0U,
                req->hdr_ptr,
                req->hdr_bytes,
                req->rep_ptr,
                req->rep_bytes) != 0U) {
            ULONGLONG hdr[8] = {0};
            BOOLEAN hdrOk = FALSE;
            uint32_t preOp = GCL_RS_IOCTL_PREPROC_NONE;
            __try {
                ProbeForRead((PVOID)(ULONG_PTR)req->hdr_ptr, 64, 1);
                RtlCopyMemory(hdr, (PVOID)(ULONG_PTR)req->hdr_ptr, 64);
                hdrOk = TRUE;
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                hdrOk = FALSE;
            }
            if (hdrOk) {
                preOp = gcl_rs_ioctl_classify_preprocess_op(hdr);
            }
            if (preOp != GCL_RS_IOCTL_PREPROC_NONE &&
                InterlockedCompareExchange(&ext->FastActive, 1, 0) == 0) {
                if (ext->Hw.HwReady) {
                    ULONGLONG rep[8] = {0};
                    NTSTATUS status = STATUS_SUCCESS;
                    (void)gcl_rs_ioctl_pack_reply_hdr(rep, hdr[1]);
                    if (preOp == GCL_RS_IOCTL_PREPROC_READ_BOOT0) {
                        Gcl6FillReadBoot0Reply(ext, rep);
                    } else {
                        Gcl6FillMemInfoReply(ext, rep);
                    }
                    __try {
                        ProbeForWrite((PVOID)(ULONG_PTR)req->rep_ptr, 64, 1);
                        RtlCopyMemory((PVOID)(ULONG_PTR)req->rep_ptr, rep, sizeof(rep));
                    } __except (EXCEPTION_EXECUTE_HANDLER) {
                        status = STATUS_ACCESS_VIOLATION;
                    }
                    InterlockedExchange(&ext->FastActive, 0);
                    Irp->IoStatus.Status = status;
                    Irp->IoStatus.Information = 0;
                    IoCompleteRequest(Irp, IO_NO_INCREMENT);
                    return status;
                }
                InterlockedExchange(&ext->FastActive, 0);
            }
        }
    }
    if (sp->Parameters.DeviceIoControl.IoControlCode == IOCTL_GCL6_LAUNCH_FAST &&
        sp->Parameters.DeviceIoControl.InputBufferLength >= sizeof(GCL6_LAUNCH_EX)) {
        GCL6_DEV_EXT *ext = Gcl6GetDevExt(Device);
        PVOID ubuf = sp->Parameters.DeviceIoControl.Type3InputBuffer;
        if (ubuf && ext->Hw.HwReady && InterlockedCompareExchange(&ext->FastActive, 1, 0) == 0) {
            NTSTATUS status = STATUS_INVALID_PARAMETER;
            GCL6_LAUNCH_EX *lex = &ext->FastLex;
            __try {
                uint32_t copyParamBytes;
                ProbeForRead(ubuf, sizeof(GCL6_LAUNCH_EX), 1);
                RtlCopyMemory(lex, ubuf, FIELD_OFFSET(GCL6_LAUNCH_EX, params));
                copyParamBytes = gcl_rs_ioctl_clamp_launch_param_bytes(lex->param_bytes);
                if (copyParamBytes != 0U) {
                    RtlCopyMemory(lex->params, (PUCHAR)ubuf + FIELD_OFFSET(GCL6_LAUNCH_EX, params), copyParamBytes);
                }
                status = STATUS_SUCCESS;
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                status = STATUS_ACCESS_VIOLATION;
            }
            if (NT_SUCCESS(status)) {
                uint32_t progSlot = 0U;
                if (gcl_rs_ioctl_validate_launch_req(
                        sp->Parameters.DeviceIoControl.InputBufferLength,
                        lex->magic, lex->prog_id, &progSlot) == GCL_RS_IOCTL_OK &&
                    ext->Progs[progSlot].Used) {
                    PUCHAR codePtr = ext->Progs[progSlot].Code;
                    ULONG codeBytes = ext->Progs[progSlot].TextLen;
                    ULONG cb2Bytes = ext->Progs[progSlot].C2Len;
                    ext->Seq++;
                    if (codePtr && codeBytes > 0) {
                        if (ext->Progs[progSlot].CodeVa != 0ULL) {
                            GCL_BATCH_META m;
                            RtlZeroMemory(&m, sizeof(m));
                            m.CodeVa = ext->Progs[progSlot].CodeVa;
                            m.CodeBytes = codeBytes;
                            m.Cb2Va = ext->Progs[progSlot].Cb2Va;
                            m.Cb2Bytes = cb2Bytes;
                            m.Cb3Va = ext->Progs[progSlot].Cb3Va;
                            m.Cb3Bytes = ext->Progs[progSlot].Cb3Bytes;
                            m.Cb4Va = ext->Progs[progSlot].Cb4Va;
                            m.Cb4Bytes = ext->Progs[progSlot].Cb4Bytes;
                            status = GclHwSubmitBatchMeta(&ext->Hw, lex, &m, 1U);
                        } else if (ext->Hw.Qmd0Init && ext->Hw.PushInit && !ext->Hw.DataDirty &&
                            !cb2Bytes && !lex->shared_bytes && !lex->lmem_bytes &&
                            codePtr == ext->Hw.LastCodePtr && codeBytes == ext->Hw.LastCodeBytes) {
                            status = GclHwFastLaunch(&ext->Hw, lex, codePtr, codeBytes);
                        } else {
                            status = GclHwSubmitKernel(&ext->Hw, lex, codePtr, codeBytes,
                                                       cb2Bytes ? (codePtr + codeBytes) : NULL, cb2Bytes);
                        }
                    }
                } else {
                    status = STATUS_INVALID_PARAMETER;
                }
            }
            InterlockedExchange(&ext->FastActive, 0);
            Irp->IoStatus.Status = status;
            Irp->IoStatus.Information = 0;
            IoCompleteRequest(Irp, IO_NO_INCREMENT);
            return status;
        }
    }
    IoSkipCurrentIrpStackLocation(Irp);
    return WdfDeviceWdmDispatchPreprocessedIrp(Device, Irp);
}

VOID Gcl6EvtIoDeviceControl(
    _In_ WDFQUEUE Queue,
    _In_ WDFREQUEST Request,
    _In_ size_t OutputBufferLength,
    _In_ size_t InputBufferLength,
    _In_ ULONG IoControlCode)
{
    WDFDEVICE dev = WdfIoQueueGetDevice(Queue);
    GCL6_DEV_EXT *ext = Gcl6GetDevExt(dev);
    NTSTATUS status = STATUS_INVALID_DEVICE_REQUEST;
    ULONG_PTR info = 0;
    PVOID buf = NULL;
    UNREFERENCED_PARAMETER(OutputBufferLength);

    if (!Gcl6EnterDevice(ext)) {
        WdfRequestCompleteWithInformation(Request, STATUS_DEVICE_BUSY, 0);
        return;
    }
    PEPROCESS reqProc = IoGetRequestorProcess(WdfRequestWdmGetIrp(Request));
    BOOLEAN attached = FALSE;
    KAPC_STATE apcState;
    if (reqProc && reqProc != PsGetCurrentProcess() && KeGetCurrentIrql() < DISPATCH_LEVEL) {
        KeStackAttachProcess(reqProc, &apcState);
        attached = TRUE;
    }

    if (IoControlCode == IOCTL_GCL6_MAP_DOORBELL && OutputBufferLength >= sizeof(GCL6_UM_DOORBELL)) {
        GCL6_UM_DOORBELL *um = NULL;
        status = WdfRequestRetrieveOutputBuffer(Request, sizeof(GCL6_UM_DOORBELL), (PVOID *)&um, NULL);
        if (NT_SUCCESS(status) && ext->Hw.HwReady && ext->Bar0 && !ext->UmMapped) {
            (void)GclHwEnsureCopyCode(&ext->Hw);
            ULONGLONG paUserd = ext->Hw.ApAddr[1];
            ULONG selUserd = (ULONG)((paUserd & ~(ULONGLONG)(1048576ULL - 1ULL)) >> 16);
            ULONG userdPageOff = GCL_APERTURE + (ULONG)(paUserd & (1048576ULL - 1ULL) & ~0xFFFULL);
            ULONG gpPutOff = (ULONG)(paUserd & 0xFFFULL) + GCL_GP_PUT;
            ULONG dbPageOff = GCL_DOORBELL & ~0xFFFULL;
            ULONG dbOff = GCL_DOORBELL & 0xFFFULL;
            PVOID kvas[7];
            SIZE_T lens[7];
            MEMORY_CACHING_TYPE cts[7];
            ULONG i;
            BOOLEAN ok = TRUE;
            kvas[0] = ext->Hw.KernelCbBuf.Cpu;
            kvas[1] = ext->Hw.KernelQmdBuf.Cpu;
            kvas[2] = ext->Hw.KernelSemBuf.Cpu;
            kvas[3] = ext->Hw.ImageBuf.Cpu + 5U * GCL_PG;
            kvas[4] = NULL;
            kvas[5] = NULL;
            kvas[6] = ext->Hw.KernelPushBuf.Cpu;
            lens[0] = (SIZE_T)GCL_BATCH_SLOTS * GCL_CB_SLOT_BYTES; /* 512 KiB: all 64 CB0 slots */
            lens[1] = (SIZE_T)GCL_BATCH_SLOTS * GCL_PG;            /* 256 KiB: all 64 QMD slots */
            lens[2] = PAGE_SIZE;
            lens[3] = PAGE_SIZE;
            lens[4] = PAGE_SIZE;
            lens[5] = PAGE_SIZE;
            lens[6] = 32U * PAGE_SIZE;                             /* 96 KiB: PushBuf Bank 0..1 + UM graph ring page 23 */
            cts[0] = MmCached; cts[1] = MmCached; cts[2] = MmCached; cts[3] = MmCached;
            cts[4] = MmNonCached; cts[5] = MmNonCached; cts[6] = MmCached;
            if (ext->UmProcess) {
                ObDereferenceObject(ext->UmProcess);
                ext->UmProcess = NULL;
            }
            ext->UmProcess = PsGetCurrentProcess();
            ObReferenceObject(ext->UmProcess);
            for (i = 0; i < 7U; i++) {
                if (i == 4U || i == 5U) {
                    ULONGLONG pageOff = (i == 4U) ? (ULONGLONG)userdPageOff : (ULONGLONG)dbPageOff;
                    if (!ext->Hw.Bar0Pa || pageOff > ext->Bar0Len || lens[i] > ext->Bar0Len - pageOff) {
                        ok = FALSE;
                        break;
                    }
                    ext->UmVas[i] = Gcl6MapMmioRegion(
                        ext->Hw.Bar0Pa + pageOff,
                        lens[i],
                        ext->Hw.Bar0Pa,
                        ext->Bar0Len,
                        &ext->UmSecBases[i]);
                } else {
                    ext->UmVas[i] = Gcl6MapRegion(kvas[i], lens[i], cts[i], &ext->UmMdls[i]);
                }
                if (!ext->UmVas[i]) { ok = FALSE; break; }
            }
            if (ok) {
                GclHwPublishUmState(&ext->Hw);
                ext->UmMapped = TRUE;
                ext->UmOwner = WdfRequestGetFileObject(Request);
                RtlZeroMemory(um, sizeof(*um));
                um->magic = GCL6_MAGIC;
                um->cb0_va = (ULONGLONG)(ULONG_PTR)ext->UmVas[0];
                um->qmd0_va = (ULONGLONG)(ULONG_PTR)ext->UmVas[1];
                um->sem_va = (ULONGLONG)(ULONG_PTR)ext->UmVas[2];
                um->ring_va = (ULONGLONG)(ULONG_PTR)ext->UmVas[3];
                um->userd_va = (ULONGLONG)(ULONG_PTR)ext->UmVas[4];
                um->doorbell_va = (ULONGLONG)(ULONG_PTR)ext->UmVas[5];
                um->userd_sel = selUserd;
                um->gp_put_off = gpPutOff;
                um->doorbell_off = dbOff;
                um->runlist = ext->Hw.Runlist;
                um->last_window = ext->Hw.LastWindow;
                um->status = 1U;
                um->push_va = (ULONGLONG)(ULONG_PTR)ext->UmVas[6];
                um->cb_bytes = (ULONG)lens[0];
                um->qmd_bytes = (ULONG)lens[1];
                um->push_bytes = (ULONG)lens[6];
                um->ce_ready = (ext->Hw.CeReady && !ext->Hw.CeDisabled) ? 1U : 0U;
                info = sizeof(GCL6_UM_DOORBELL);
                status = STATUS_SUCCESS;
            } else {
                ext->UmMapped = TRUE;
                Gcl6UnmapUmDoorbell(ext);
                status = STATUS_INSUFFICIENT_RESOURCES;
            }
        } else if (NT_SUCCESS(status)) {
            status = (ext->UmMapped && ext->UmOwner != NULL && ext->UmOwner != WdfRequestGetFileObject(Request))
                ? STATUS_DEVICE_BUSY : STATUS_DEVICE_NOT_READY;
        }
        if (attached) KeUnstackDetachProcess(&apcState);
        InterlockedExchange(&ext->FastActive, 0);
        WdfRequestCompleteWithInformation(Request, status, info);
        return;
    }

    if (IoControlCode == IOCTL_GCL6_REQ && InputBufferLength >= sizeof(GCL6_REQ_PKT)) {
        status = WdfRequestRetrieveInputBuffer(Request, sizeof(GCL6_REQ_PKT), &buf, NULL);
        if (NT_SUCCESS(status)) {
            GCL6_REQ_PKT *req = (GCL6_REQ_PKT *)buf;
            if (gcl_rs_ioctl_validate_req_pkt(
                    InputBufferLength, req->hdr_ptr, req->hdr_bytes,
                    req->rep_ptr, req->rep_bytes) == GCL_RS_IOCTL_OK) {
                ULONGLONG hdr[8] = {0};
                ULONGLONG rep[8] = {0};
                __try {
                    ProbeForRead((PVOID)(ULONG_PTR)req->hdr_ptr, 64, 1);
                    RtlCopyMemory(hdr, (PVOID)(ULONG_PTR)req->hdr_ptr, 64);
                } __except (EXCEPTION_EXECUTE_HANDLER) {
                    status = STATUS_ACCESS_VIOLATION;
                }
                if (NT_SUCCESS(status) && gcl_rs_ioctl_validate_req_hdr(hdr) == GCL_RS_IOCTL_OK) {
                    (void)gcl_rs_ioctl_pack_reply_hdr(rep, hdr[1]);
                    if (hdr[1] == GCL6_OP_ALLOC_VRAM) {
                        struct gcl_rs_ioctl_alloc_vram_plan avPlan;
                        if (gcl_rs_ioctl_plan_alloc_vram(
                                hdr[2], hdr[3],
                                ext->Hw.HwReady ? 1U : 0U,
                                ext->Hw.VramReady ? 1U : 0U,
                                ext->DmaEnabler ? 1U : 0U,
                                ext->Hw.VramFreeBase, ext->Hw.VramFreeLimit,
                                &avPlan) != GCL_RS_IOCTL_OK) {
                            status = STATUS_INVALID_PARAMETER;
                        } else {
                        ULONGLONG alen = avPlan.aligned_len;
                        WDFCOMMONBUFFER *chunks = NULL;
                        PUCHAR *chunkCpu = NULL;
                        ULONG chunkCount = 0;
                        ULONGLONG gpuVa = 0;
                        ULONGLONG vramPa = 0;
                        ULONG vramPages = 0;
                        BOOLEAN mapped = FALSE;
                        BOOLEAN isGpuVram = FALSE;
                        ULONG slot;

                        if (avPlan.try_gpu_vram) {
                            BOOLEAN preferBar1 = (avPlan.prefer_bar1 != 0U);
                            ext->Hw.MultiGpu = (GclActiveDeviceCount() > 1U) || (avPlan.force_multi_gpu != 0U);
                            if (NT_SUCCESS(GclHwAllocVramEx(&ext->Hw, alen, preferBar1, &gpuVa, &vramPa, &vramPages))) {
                                mapped = TRUE;
                                isGpuVram = TRUE;
                            }
                        }
                        if (!isGpuVram && avPlan.try_sysmem) {
                            ULONG nPages = avPlan.sysmem_pages;
                            ULONG nChunks = avPlan.sysmem_chunks;
                            ULONGLONG *pas = (ULONGLONG *)ExAllocatePool2(POOL_FLAG_NON_PAGED, nPages * sizeof(ULONGLONG), 'pAlG');
                            chunks = (WDFCOMMONBUFFER *)ExAllocatePool2(POOL_FLAG_NON_PAGED, nChunks * sizeof(WDFCOMMONBUFFER), 'cBlG');
                            chunkCpu = (PUCHAR *)ExAllocatePool2(POOL_FLAG_NON_PAGED, nChunks * sizeof(PUCHAR), 'cPlG');
                            if (pas && chunks && chunkCpu) {
                                ULONG c, pageCur = 0;
                                BOOLEAN ok = TRUE;
                                ULONGLONG rem = alen;
                                for (c = 0; c < nChunks; c++) {
                                    SIZE_T csz = (SIZE_T)((rem < GCL6_DMA_CHUNK_BYTES) ? rem : GCL6_DMA_CHUNK_BYTES);
                                    if (!NT_SUCCESS(WdfCommonBufferCreate(ext->DmaEnabler, csz, WDF_NO_OBJECT_ATTRIBUTES, &chunks[c]))) {
                                        ok = FALSE;
                                        break;
                                    }
                                    chunkCount++;
                                    chunkCpu[c] = (PUCHAR)WdfCommonBufferGetAlignedVirtualAddress(chunks[c]);
                                    RtlZeroMemory(chunkCpu[c], csz);
                                    {
                                        PHYSICAL_ADDRESS la = WdfCommonBufferGetAlignedLogicalAddress(chunks[c]);
                                        ULONG cp = (ULONG)(csz / 4096ULL), p;
                                        for (p = 0; p < cp; p++) pas[pageCur++] = (ULONGLONG)la.QuadPart + (ULONGLONG)p * 4096ULL;
                                    }
                                    rem -= csz;
                                }
                                if (ok && NT_SUCCESS(GclHwMapPages(&ext->Hw, pas, nPages, &gpuVa))) {
                                    mapped = TRUE;
                                } else {
                                    for (c = 0; c < chunkCount; c++) {
                                        if (chunks[c]) WdfObjectDelete(chunks[c]);
                                    }
                                    chunkCount = 0;
                                    gpuVa = 0;
                                    ExFreePoolWithTag(chunks, 'cBlG'); chunks = NULL;
                                    ExFreePoolWithTag(chunkCpu, 'cPlG'); chunkCpu = NULL;
                                }
                            } else {
                                if (chunks) { ExFreePoolWithTag(chunks, 'cBlG'); chunks = NULL; }
                                if (chunkCpu) { ExFreePoolWithTag(chunkCpu, 'cPlG'); chunkCpu = NULL; }
                            }
                            if (pas) ExFreePoolWithTag(pas, 'pAlG');
                        }

                        if (!ext->Hw.HwReady || isGpuVram || chunkCount > 0) {
                            WdfSpinLockAcquire(ext->HwLock);
                            {
                                ULONGLONG totalVram = ext->Hw.VramBytes ? ext->Hw.VramBytes : ext->VramBytes;
                                BOOLEAN fits = isGpuVram ? TRUE : (gcl_rs_ioctl_vram_pool_fits(ext->VramPoolOff, alen, totalVram) != 0U);
                                slot = fits ? gcl_rs_buf_find_free_slot(ext->Bufs, GCL6_MAX_BUFS) : GCL_RS_BUF_NOT_FOUND;
                                if (slot < GCL6_MAX_BUFS) {
                                    ext->Bufs[slot].Used = TRUE;
                                    ext->Bufs[slot].IsVram = TRUE;
                                    ext->Bufs[slot].Owner = WdfRequestGetFileObject(Request);
                                    ext->Bufs[slot].Off = isGpuVram ? 0ULL : ext->VramPoolOff;
                                    ext->Bufs[slot].Va = gpuVa ? gpuVa : (GCL6_VRAM_POOL_VA + ext->VramPoolOff);
                                    ext->Bufs[slot].Len = alen;
                                    ext->Bufs[slot].Chunks = chunks;
                                    ext->Bufs[slot].ChunkCpu = chunkCpu;
                                    ext->Bufs[slot].ChunkCount = chunkCount;
                                    ext->Bufs[slot].MappedInGpu = mapped;
                                    ext->Bufs[slot].IsGpuVram = isGpuVram;
                                    ext->Bufs[slot].VramPa = vramPa;
                                    ext->Bufs[slot].VramPages = vramPages;
                                    if (!isGpuVram) ext->VramPoolOff += alen;
                                    chunks = NULL;
                                    chunkCpu = NULL;
                                    rep[2] = (ULONGLONG)(slot + 1U);
                                    rep[3] = ext->Bufs[slot].Va;
                                    rep[4] = vramPa;
                                }
                            }
                            WdfSpinLockRelease(ext->HwLock);
                        }
                        if (chunks) {
                            ULONG c;
                            for (c = 0; c < chunkCount; c++) if (chunks[c]) WdfObjectDelete(chunks[c]);
                            ExFreePoolWithTag(chunks, 'cBlG');
                        }
                        if (chunkCpu) ExFreePoolWithTag(chunkCpu, 'cPlG');
                        }
                    } else if (hdr[1] == GCL6_OP_FREE && hdr[2] >= 1 && hdr[2] <= GCL6_MAX_BUFS) {
                        NTSTATUS wst = GclHwWaitPending(&ext->Hw);
                        if (!NT_SUCCESS(wst)) {
                            status = wst;
                            rep[2] = 0ULL;
                        } else {
                        WDFCOMMONBUFFER *oldChunks = NULL;
                        PUCHAR *oldCpu = NULL;
                        ULONG oldCnt = 0;
                        ULONGLONG oldVa = 0, oldLen = 0, oldVramPa = 0;
                        ULONG oldVramPages = 0;
                        BOOLEAN wasMapped = FALSE, wasGpuVram = FALSE;
                        ULONG slot;
                        WdfSpinLockAcquire(ext->HwLock);
                        slot = gcl_rs_buf_find_slot_by_handle(ext->Bufs, GCL6_MAX_BUFS, hdr[2]);
                        if (slot < GCL6_MAX_BUFS && !ext->Bufs[slot].IsVmm) {
                            GCL6_BUF *b = &ext->Bufs[slot];
                            oldChunks = b->Chunks;
                            oldCpu = b->ChunkCpu;
                            oldCnt = b->ChunkCount;
                            oldVa = b->Va;
                            oldLen = b->Len;
                            oldVramPa = b->VramPa;
                            oldVramPages = b->VramPages;
                            wasMapped = b->MappedInGpu;
                            wasGpuVram = b->IsGpuVram;
                            {
                                ULONG islot = b->IpcSlot;
                                BOOLEAN isImp = b->IsIpcImport;
                                if (islot >= 1U && islot <= GCL6_MAX_IPC) {
                                    GCL_RS_IPC_FREE_ACTION act;
                                    if (isImp) {
                                        (void)gcl_rs_ipc_close(ext->IpcTable, GCL6_MAX_IPC, islot, &act);
                                        if (act.should_free_vram) {
                                            oldVa = act.va; oldVramPa = act.vram_pa; oldVramPages = act.vram_pages;
                                        } else {
                                            wasMapped = FALSE;
                                        }
                                    } else {
                                        (void)gcl_rs_ipc_owner_free(ext->IpcTable, GCL6_MAX_IPC, islot, &act);
                                        if (!act.should_free_vram) {
                                            wasMapped = FALSE;
                                        }
                                    }
                                }
                                b->IpcSlot = 0U;
                                b->IsIpcImport = FALSE;
                            }
                            if (!wasGpuVram) { if (ext->VramPoolOff >= oldLen) ext->VramPoolOff -= oldLen; else ext->VramPoolOff = 0ULL; }
                            b->Chunks = NULL;
                            b->ChunkCpu = NULL;
                            b->ChunkCount = 0;
                            b->MappedInGpu = FALSE;
                            b->IsGpuVram = FALSE;
                            b->VramPa = 0;
                            b->VramPages = 0;
                            b->Used = FALSE;
                            b->Len = 0;
                            b->Va = 0;
                        }
                        WdfSpinLockRelease(ext->HwLock);
                        if (wasMapped && wasGpuVram && oldVa && oldVramPages) {
                            GclHwFreeVram(&ext->Hw, oldVa, oldVramPa, oldVramPages);
                        } else if (wasMapped && oldVa && oldLen) {
                            if (!NT_SUCCESS(GclHwUnmapPages(&ext->Hw, oldVa, (ULONG)(oldLen / 4096ULL)))) {
                                oldChunks = NULL;
                                oldCpu = NULL;
                            }
                        }
                        if (oldChunks) {
                            ULONG c;
                            for (c = 0; c < oldCnt; c++) if (oldChunks[c]) WdfObjectDelete(oldChunks[c]);
                            ExFreePoolWithTag(oldChunks, 'cBlG');
                        }
                        if (oldCpu) ExFreePoolWithTag(oldCpu, 'cPlG');
                        }
                    } else if (hdr[1] == GCL6_OP_BUF_VA && hdr[2] >= 1 && hdr[2] <= GCL6_MAX_BUFS) {
                        ULONG slot;
                        WdfSpinLockAcquire(ext->HwLock);
                        slot = gcl_rs_buf_find_slot_by_handle(ext->Bufs, GCL6_MAX_BUFS, hdr[2]);
                        if (slot < GCL6_MAX_BUFS) rep[2] = ext->Bufs[slot].Va;
                        WdfSpinLockRelease(ext->HwLock);
                    } else if (hdr[1] == GCL6_OP_MEM_INFO) {
                        Gcl6FillMemInfoReply(ext, rep);
                    } else if (hdr[1] == GCL6_OP_LOAD) {
                        struct gcl_rs_ioctl_load_plan lp;
                        ULONG putLen = req->put_bytes;
                        if (gcl_rs_ioctl_plan_load(
                                req->put_ptr, putLen, hdr[2], hdr[3], hdr[5], hdr[7], &lp) == GCL_RS_IOCTL_OK) {
                            PUCHAR kcode = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, putLen, '6LCG');
                            if (kcode) {
                                __try {
                                    ProbeForRead((PVOID)(ULONG_PTR)req->put_ptr, putLen, 1);
                                    RtlCopyMemory(kcode, (PVOID)(ULONG_PTR)req->put_ptr, putLen);
                                } __except (EXCEPTION_EXECUTE_HANDLER) {
                                    status = STATUS_ACCESS_VIOLATION;
                                }
                                if (NT_SUCCESS(status)) {
                                    ULONG slot;
                                    PUCHAR oldCode = NULL;
                                    ULONGLONG codeVa = 0ULL, cb2Va = 0ULL;
                                    if (ext->Hw.HwReady) {
                                        GclHwArenaAlloc(&ext->Hw, kcode, lp.text_len, lp.c2_len, &codeVa, &cb2Va);
                                    }
                                    WdfSpinLockAcquire(ext->HwLock);
                                    slot = ext->NextProgSlot % GCL6_MAX_PROGS;
                                    ext->NextProgSlot++;
                                    oldCode = ext->Progs[slot].Code;
                                    ext->Progs[slot].Code = kcode;
                                    ext->Progs[slot].TextLen = lp.text_len;
                                    ext->Progs[slot].C2Len = lp.c2_len;
                                    ext->Progs[slot].CodeVa = codeVa;
                                    ext->Progs[slot].Cb2Va = cb2Va;
                                    ext->Progs[slot].Cb3Va = hdr[4];
                                    ext->Progs[slot].Cb3Bytes = lp.cb3_bytes;
                                    ext->Progs[slot].Cb4Va = hdr[6];
                                    ext->Progs[slot].Cb4Bytes = lp.cb4_bytes;
                                    ext->Progs[slot].Native = (lp.is_native != 0U);
                                    ext->Progs[slot].Owner = WdfRequestGetFileObject(Request);
                                    ext->Progs[slot].Used = TRUE;
                                    WdfSpinLockRelease(ext->HwLock);
                                    if (oldCode) ExFreePoolWithTag(oldCode, '6LCG');
                                    rep[2] = (ULONGLONG)(slot + 1U);
                                    rep[3] = codeVa;
                                    rep[4] = cb2Va;
                                } else {
                                    ExFreePoolWithTag(kcode, '6LCG');
                                }
                            } else {
                                status = STATUS_INSUFFICIENT_RESOURCES;
                            }
                        } else {
                            status = STATUS_INVALID_PARAMETER;
                        }
                    } else if (hdr[1] == GCL6_OP_LOAD_BATCH) {
                        struct gcl_rs_ioctl_load_batch_plan lbp;
                        if (gcl_rs_ioctl_plan_load_batch(
                                hdr[2], req->put_ptr, req->put_bytes, hdr[5], hdr[7], &lbp) == GCL_RS_IOCTL_OK) {
                            ULONG count = lbp.count;
                            ULONG tableBytes = lbp.table_bytes;
                            PUCHAR blob = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, req->put_bytes, 'b6LG');
                            if (!blob) {
                                status = STATUS_INSUFFICIENT_RESOURCES;
                            } else {
                                __try {
                                    ProbeForRead((PVOID)(ULONG_PTR)req->put_ptr, req->put_bytes, 1);
                                    RtlCopyMemory(blob, (PVOID)(ULONG_PTR)req->put_ptr, req->put_bytes);
                                } __except (EXCEPTION_EXECUTE_HANDLER) {
                                    status = STATUS_ACCESS_VIOLATION;
                                }
                                if (NT_SUCCESS(status)) {
                                    GCL6_LOAD_BATCH_ITEM *items = (GCL6_LOAD_BATCH_ITEM *)blob;
                                    ULONG k, loaded = 0U;
                                    WDFFILEOBJECT owner = WdfRequestGetFileObject(Request);
                                    for (k = 0; k < count; k++) {
                                        ULONG tOff = items[k].text_off;
                                        ULONG tLen = items[k].text_len;
                                        ULONG c2Off = items[k].c2_off;
                                        ULONG c2Len = items[k].c2_len;
                                        PUCHAR kcode;
                                        ULONGLONG codeVa = 0ULL, cb2Va = 0ULL;
                                        ULONG slot;
                                        PUCHAR oldCode = NULL;
                                        if (gcl_rs_ioctl_validate_load_batch_item(
                                                tOff, tLen, c2Off, c2Len, req->put_bytes) != GCL_RS_IOCTL_OK) {
                                            status = STATUS_INVALID_PARAMETER;
                                            break;
                                        }
                                        kcode = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, (SIZE_T)tLen + c2Len, '6LCG');
                                        if (!kcode) { status = STATUS_INSUFFICIENT_RESOURCES; break; }
                                        RtlCopyMemory(kcode, blob + tOff, tLen);
                                        if (c2Len > 0U) RtlCopyMemory(kcode + tLen, blob + c2Off, c2Len);
                                        if (ext->Hw.HwReady) {
                                            GclHwArenaAlloc(&ext->Hw, kcode, tLen, c2Len, &codeVa, &cb2Va);
                                        }
                                        WdfSpinLockAcquire(ext->HwLock);
                                        slot = ext->NextProgSlot % GCL6_MAX_PROGS;
                                        ext->NextProgSlot++;
                                        oldCode = ext->Progs[slot].Code;
                                        ext->Progs[slot].Code = kcode;
                                        ext->Progs[slot].TextLen = tLen;
                                        ext->Progs[slot].C2Len = c2Len;
                                        ext->Progs[slot].CodeVa = codeVa;
                                        ext->Progs[slot].Cb2Va = cb2Va;
                                        ext->Progs[slot].Cb3Va = hdr[4];
                                        ext->Progs[slot].Cb3Bytes = lbp.cb3_bytes;
                                        ext->Progs[slot].Cb4Va = hdr[6];
                                        ext->Progs[slot].Cb4Bytes = lbp.cb4_bytes;
                                        ext->Progs[slot].Native = TRUE;
                                        ext->Progs[slot].Owner = owner;
                                        ext->Progs[slot].Used = TRUE;
                                        WdfSpinLockRelease(ext->HwLock);
                                        if (oldCode) ExFreePoolWithTag(oldCode, '6LCG');
                                        items[k].prog_id = slot + 1U;
                                        items[k].code_va = codeVa;
                                        items[k].cb2_va = cb2Va;
                                        loaded++;
                                    }
                                    if (NT_SUCCESS(status)) {
                                        /* Write populated item table back to caller's put_ptr header! */
                                        __try {
                                            ProbeForWrite((PVOID)(ULONG_PTR)req->put_ptr, tableBytes, 1);
                                            RtlCopyMemory((PVOID)(ULONG_PTR)req->put_ptr, items, tableBytes);
                                        } __except (EXCEPTION_EXECUTE_HANDLER) {
                                            status = STATUS_ACCESS_VIOLATION;
                                        }
                                        rep[2] = (ULONGLONG)loaded;
                                    }
                                }
                                ExFreePoolWithTag(blob, 'b6LG');
                            }
                        } else {
                            status = STATUS_INVALID_PARAMETER;
                        }
                    } else if (hdr[1] == GCL6_OP_MAP_PEER_BAR1) {
                        ULONGLONG peerPa = hdr[2];
                        ULONGLONG sizeBytes = hdr[3];
                        ULONGLONG targetVa = hdr[4];
                        ULONGLONG gpuVa = 0ULL;
                        ULONG pages = 0U, slot = GCL_RS_BUF_NOT_FOUND;
                        if (targetVa != 0ULL) {
                            BOOLEAN deferTlb = (hdr[5] & 1ULL) != 0ULL;
                            if (peerPa != 0ULL) {
                                status = GclHwMapPeerAtVaEx(&ext->Hw, targetVa, peerPa, sizeBytes, deferTlb);
                                rep[2] = NT_SUCCESS(status) ? targetVa : 0ULL;
                                rep[3] = 0ULL;
                            } else {
                                GclHwUnmapPeerAtVaEx(&ext->Hw, targetVa, sizeBytes, deferTlb);
                                status = STATUS_SUCCESS;
                                rep[2] = 0ULL;
                                rep[3] = 0ULL;
                            }
                        } else if (peerPa == 0ULL && hdr[5] == 2ULL) {
                            GclHwFlushTlb(&ext->Hw);
                            status = STATUS_SUCCESS;
                            rep[2] = 1ULL;
                            rep[3] = 0ULL;
                        } else {
                        status = GclHwMapPeerBar1(&ext->Hw, peerPa, sizeBytes, &gpuVa, &pages);
                        if (NT_SUCCESS(status)) {
                            WdfSpinLockAcquire(ext->HwLock);
                            slot = gcl_rs_buf_find_free_slot(ext->Bufs, GCL6_MAX_BUFS);
                            if (slot < GCL6_MAX_BUFS) {
                                ext->Bufs[slot].Used = TRUE;
                                ext->Bufs[slot].IsPeerBar1 = TRUE;
                                ext->Bufs[slot].MappedInGpu = TRUE;
                                ext->Bufs[slot].Owner = WdfRequestGetFileObject(Request);
                                ext->Bufs[slot].Va = gpuVa;
                                ext->Bufs[slot].Len = (ULONGLONG)pages * 4096ULL;
                                ext->Bufs[slot].VramPa = peerPa;
                                ext->Bufs[slot].VramPages = pages;
                            }
                            WdfSpinLockRelease(ext->HwLock);
                            if (slot < GCL6_MAX_BUFS) {
                                rep[2] = gpuVa;
                                rep[3] = (ULONGLONG)(slot + 1U);
                            } else {
                                GclHwUnmapPeerBar1(&ext->Hw, gpuVa, pages);
                                status = STATUS_INSUFFICIENT_RESOURCES;
                            }
                        }
                        }
                    } else if (hdr[1] == GCL6_OP_UNMAP_PEER_BAR1) {
                        ULONGLONG bid = hdr[2];
                        ULONGLONG va = 0ULL;
                        ULONG pages = 0U;
                        if (bid >= 1ULL && bid <= GCL6_MAX_BUFS) {
                            ULONG slot;
                            WdfSpinLockAcquire(ext->HwLock);
                            slot = gcl_rs_buf_find_slot_by_handle(ext->Bufs, GCL6_MAX_BUFS, bid);
                            if (slot < GCL6_MAX_BUFS && ext->Bufs[slot].IsPeerBar1) {
                                va = ext->Bufs[slot].Va;
                                pages = ext->Bufs[slot].VramPages;
                                RtlZeroMemory(&ext->Bufs[slot], sizeof(GCL6_BUF));
                            }
                            WdfSpinLockRelease(ext->HwLock);
                            if (va && pages) {
                                GclHwUnmapPeerBar1(&ext->Hw, va, pages);
                                rep[2] = 1ULL;
                            }
                        } else {
                            status = STATUS_INVALID_PARAMETER;
                        }
                    } else if (hdr[1] == GCL6_OP_UNLOAD) {
                        /* Each request names one program, not all modules. */
                        uint32_t progSlot = 0U;
                        PUCHAR old = NULL;
                        if (gcl_rs_ioctl_validate_prog_id(hdr[2], &progSlot) != GCL_RS_IOCTL_OK ||
                            !ext->Progs[progSlot].Used ||
                            ext->Progs[progSlot].Owner != WdfRequestGetFileObject(Request)) {
                            status = STATUS_INVALID_PARAMETER;
                        } else if (NT_SUCCESS(status = GclHwWaitPending(&ext->Hw))) {
                            ULONG i;
                            old = ext->Progs[progSlot].Code;
                            RtlZeroMemory(&ext->Progs[progSlot], sizeof(ext->Progs[0]));
                            if (ext->Hw.LastCodePtr == old) {
                                ext->Hw.LastCodePtr = NULL;
                                ext->Hw.LastCodeBytes = 0U;
                                ext->Hw.Qmd0Init = FALSE;
                                ext->Hw.PushInit = FALSE;
                            }
                            if (old) ExFreePoolWithTag(old, '6LCG');
                            if (!ext->Hw.GraphArenaUsed) {
                                for (i = 0; i < GCL6_MAX_PROGS && !ext->Progs[i].Used; ++i) {}
                                if (i == GCL6_MAX_PROGS) GclHwArenaReset(&ext->Hw);
                            }
                            rep[2] = 0ULL;
                        }
                    } else if (hdr[1] == GCL6_OP_UNLOAD_BATCH) {
                        ULONG putLen = req->put_bytes;
                        uint32_t countU32 = 0U;
                        if (gcl_rs_ioctl_validate_unload_batch(req->put_ptr, putLen, &countU32) == GCL_RS_IOCTL_OK) {
                            ULONG count = countU32;
                            ULONGLONG *ids = (ULONGLONG *)ExAllocatePool2(POOL_FLAG_NON_PAGED, putLen, 'u6LG');
                            if (!ids) {
                                status = STATUS_INSUFFICIENT_RESOURCES;
                            } else {
                                __try {
                                    ProbeForRead((PVOID)(ULONG_PTR)req->put_ptr, putLen, 1);
                                    RtlCopyMemory(ids, (PVOID)(ULONG_PTR)req->put_ptr, putLen);
                                } __except (EXCEPTION_EXECUTE_HANDLER) {
                                    status = STATUS_ACCESS_VIOLATION;
                                }
                                if (NT_SUCCESS(status)) {
                                    status = GclHwWaitPending(&ext->Hw);
                                }
                                if (NT_SUCCESS(status)) {
                                    WDFFILEOBJECT owner = WdfRequestGetFileObject(Request);
                                    ULONG k, i, unloaded = 0U;
                                    for (k = 0U; k < count; k++) {
                                        uint32_t progSlot = 0U;
                                        PUCHAR old = NULL;
                                        if (gcl_rs_ioctl_validate_prog_id(ids[k], &progSlot) == GCL_RS_IOCTL_OK) {
                                            WdfSpinLockAcquire(ext->HwLock);
                                            if (ext->Progs[progSlot].Used && ext->Progs[progSlot].Owner == owner) {
                                                old = ext->Progs[progSlot].Code;
                                                RtlZeroMemory(&ext->Progs[progSlot], sizeof(ext->Progs[0]));
                                                if (ext->Hw.LastCodePtr == old) {
                                                    ext->Hw.LastCodePtr = NULL;
                                                    ext->Hw.LastCodeBytes = 0U;
                                                    ext->Hw.Qmd0Init = FALSE;
                                                    ext->Hw.PushInit = FALSE;
                                                }
                                                unloaded++;
                                            }
                                            WdfSpinLockRelease(ext->HwLock);
                                            if (old) ExFreePoolWithTag(old, '6LCG');
                                        }
                                    }
                                    if (unloaded > 0U && !ext->Hw.GraphArenaUsed) {
                                        BOOLEAN anyUsed = FALSE;
                                        WdfSpinLockAcquire(ext->HwLock);
                                        for (i = 0U; i < GCL6_MAX_PROGS; ++i) {
                                            if (ext->Progs[i].Used) { anyUsed = TRUE; break; }
                                        }
                                        WdfSpinLockRelease(ext->HwLock);
                                        if (!anyUsed) GclHwArenaReset(&ext->Hw);
                                    }
                                    rep[2] = (ULONGLONG)unloaded;
                                }
                                ExFreePoolWithTag(ids, 'u6LG');
                            }
                        } else {
                            status = STATUS_INVALID_PARAMETER;
                        }
                    } else if (hdr[1] == GCL6_OP_SET_CB3 &&
                               gcl_rs_ioctl_validate_cb_upload(3U, req->put_ptr, req->put_bytes) == GCL_RS_IOCTL_OK) {
                        __try {
                            ProbeForRead((PVOID)(ULONG_PTR)req->put_ptr, req->put_bytes, 1);
                            RtlCopyMemory(ext->Cb3, (PVOID)(ULONG_PTR)req->put_ptr, req->put_bytes);
                            ext->HasCb3 = TRUE;
                            status = GclHwSetConstBuf(&ext->Hw, 3U, ext->Cb3, req->put_bytes);
                            rep[2] = NT_SUCCESS(status) ? req->put_bytes : 0ULL;
                        } __except (EXCEPTION_EXECUTE_HANDLER) {
                            status = STATUS_ACCESS_VIOLATION;
                        }
                    } else if (hdr[1] == GCL6_OP_SET_CB4 &&
                               gcl_rs_ioctl_validate_cb_upload(4U, req->put_ptr, req->put_bytes) == GCL_RS_IOCTL_OK) {
                        __try {
                            ProbeForRead((PVOID)(ULONG_PTR)req->put_ptr, req->put_bytes, 1);
                            RtlCopyMemory(ext->Cb4, (PVOID)(ULONG_PTR)req->put_ptr, req->put_bytes);
                            ext->HasCb4 = TRUE;
                            status = GclHwSetConstBuf(&ext->Hw, 4U, ext->Cb4, req->put_bytes);
                            rep[2] = NT_SUCCESS(status) ? req->put_bytes : 0ULL;
                        } __except (EXCEPTION_EXECUTE_HANDLER) {
                            status = STATUS_ACCESS_VIOLATION;
                        }
                    } else if ((hdr[1] == GCL6_OP_GRAPH_BUILD || hdr[1] == GCL6_OP_GRAPH_UPDATE) && req->put_ptr) {
                        struct gcl_rs_ioctl_graph_plan gp;
                        if (gcl_rs_ioctl_plan_graph_op(
                                hdr[1], hdr[2], hdr[3], req->put_ptr, req->put_bytes, &gp) != GCL_RS_IOCTL_OK) {
                            status = STATUS_INVALID_PARAMETER;
                        } else {
                            BOOLEAN isUpd = (gp.is_update != 0U);
                            ULONG inHandle = gp.in_handle;
                            ULONG count = gp.count;
                            GCL6_LAUNCH_EX *items = (GCL6_LAUNCH_EX *)ExAllocatePool2(POOL_FLAG_NON_PAGED, (SIZE_T)gp.items_bytes, 'g6GB');
                            GCL_BATCH_META *metas = (GCL_BATCH_META *)ExAllocatePool2(POOL_FLAG_NON_PAGED, (SIZE_T)count * sizeof(GCL_BATCH_META), 'g6GM');
                            if (!items || !metas) {
                                status = STATUS_INSUFFICIENT_RESOURCES;
                            } else {
                                ULONG k, handle = 0U;
                                __try {
                                    ProbeForRead((PVOID)(ULONG_PTR)req->put_ptr, (SIZE_T)count * sizeof(GCL6_LAUNCH_EX), 1);
                                    RtlCopyMemory(items, (PVOID)(ULONG_PTR)req->put_ptr, (SIZE_T)count * sizeof(GCL6_LAUNCH_EX));
                                } __except (EXCEPTION_EXECUTE_HANDLER) {
                                    status = STATUS_ACCESS_VIOLATION;
                                }
                                if (NT_SUCCESS(status)) {
                                    WdfSpinLockAcquire(ext->HwLock);
                                    for (k = 0; k < count; k++) {
                                        ULONG pid = items[k].prog_id;
                                        if (pid == 0xFFFFU || pid == 0xFFFEU) {
                                            WdfSpinLockRelease(ext->HwLock);
                                            status = GclHwEnsureCopyCode(&ext->Hw);
                                            WdfSpinLockAcquire(ext->HwLock);
                                            if (!NT_SUCCESS(status)) break;
                                            items[k].regs = (pid == 0xFFFEU) ? GclHwCopy2DRegs() : GclHwCopyRegs();
                                            RtlZeroMemory(&metas[k], sizeof(metas[k]));
                                            metas[k].CodeVa = (pid == 0xFFFEU) ? GCL_COPY2D_EXT_VA : GCL_COPY_EXT_VA;
                                            continue;
                                        }
                                        if (pid == 0U || pid > GCL6_MAX_PROGS || !ext->Progs[pid - 1U].Used || !ext->Progs[pid - 1U].CodeVa) {
                                            status = STATUS_INVALID_PARAMETER;
                                            break;
                                        }
                                        RtlZeroMemory(&metas[k], sizeof(metas[k]));
                                        metas[k].CodeVa = ext->Progs[pid - 1U].CodeVa;
                                        metas[k].CodeBytes = ext->Progs[pid - 1U].TextLen;
                                        metas[k].Cb2Va = ext->Progs[pid - 1U].Cb2Va;
                                        metas[k].Cb2Bytes = ext->Progs[pid - 1U].C2Len;
                                        metas[k].Cb3Va = ext->Progs[pid - 1U].Cb3Va;
                                        metas[k].Cb3Bytes = ext->Progs[pid - 1U].Cb3Bytes;
                                        metas[k].Cb4Va = ext->Progs[pid - 1U].Cb4Va;
                                        metas[k].Cb4Bytes = ext->Progs[pid - 1U].Cb4Bytes;
                                    }
                                    WdfSpinLockRelease(ext->HwLock);
                                }
                                if (NT_SUCCESS(status)) {
                                    if (isUpd) {
                                        status = GclHwGraphUpdate(&ext->Hw, inHandle, items, metas, count);
                                        if (NT_SUCCESS(status)) {
                                            rep[2] = 1ULL;
                                            if (inHandle >= 1U && inHandle <= GCL_MAX_GRAPHS && !ext->Hw.Graphs[inHandle - 1U].IsDag) {
                                                rep[6] = ext->Hw.Graphs[inHandle - 1U].StartQmdVa;
                                                rep[7] = 0ULL;
                                            }
                                        }
                                    } else {
                                        status = GclHwGraphBuild(&ext->Hw, items, metas, count, &handle);
                                        if (NT_SUCCESS(status)) {
                                            if (handle >= 1U && handle <= GCL_MAX_GRAPHS) {
                                                ext->GraphOwners[handle - 1U] = WdfRequestGetFileObject(Request);
                                                rep[3] = ext->Hw.GraphArenaUsed;
                                                rep[4] = ext->Hw.Graphs[handle - 1U].ArenaOff;
                                                rep[5] = ext->Hw.Graphs[handle - 1U].ArenaBytes;
                                                {
                                                    GCL_PREBUILT_GRAPH *bg = &ext->Hw.Graphs[handle - 1U];
                                                    if (!bg->IsDag) {
                                                        rep[6] = bg->StartQmdVa;
                                                        rep[7] = 0ULL;
                                                    } else if (bg->PushVa != 0ULL && bg->PushWords > 0U &&
                                                               (bg->LmemPatchOff == 0U ||
                                                                (bg->BuiltLocalMemVa == ext->Hw.LocalMemVa && bg->BuiltLocalMemPerTpc == ext->Hw.LocalMemPerTpc)) &&
                                                               bg->BuiltTexGen == ext->Hw.TexPoolGen) {
                                                        rep[6] = bg->PushVa;
                                                        rep[7] = (ULONGLONG)bg->PushWords;
                                                    } else {
                                                        rep[6] = 0ULL;
                                                        rep[7] = 0ULL;
                                                    }
                                                }
                                            }
                                            rep[2] = (ULONGLONG)handle;
                                        } else {
                                            rep[2] = 0ULL;
                                            rep[3] = (ULONGLONG)(ULONG)status;
                                            rep[4] = ext->Hw.GraphBuildDiag[0];
                                            rep[5] = ext->Hw.GraphBuildDiag[1];
                                            rep[6] = ext->Hw.GraphBuildDiag[2];
                                            rep[7] = ext->Hw.GraphBuildDiag[3];
                                            status = STATUS_SUCCESS;
                                        }
                                    }
                                }
                            }
                            if (metas) ExFreePoolWithTag(metas, 'g6GM');
                            if (items) ExFreePoolWithTag(items, 'g6GB');
                        }
                    } else if (hdr[1] == GCL6_OP_GRAPH_DESTROY) {
                        uint32_t gSlot = 0U;
                        if (gcl_rs_ioctl_validate_graph_handle(hdr[2], &gSlot) != GCL_RS_IOCTL_OK ||
                            ext->GraphOwners[gSlot] != WdfRequestGetFileObject(Request)) {
                            status = STATUS_INVALID_PARAMETER;
                        } else {
                            status = GclHwGraphDestroy(&ext->Hw, gSlot + 1U);
                            if (NT_SUCCESS(status)) {
                                ext->GraphOwners[gSlot] = NULL;
                                rep[2] = 1ULL;
                            }
                        }
                    } else if (hdr[1] == GCL6_OP_VMM_RESERVE_VA) {
                        ULONGLONG gpuVa = 0ULL;
                        ULONG pages = 0U;
                        status = GclHwVmmReserveVa(&ext->Hw, hdr[2], &gpuVa, &pages);
                        if (NT_SUCCESS(status)) {
                            ULONG slot;
                            WdfSpinLockAcquire(ext->HwLock);
                            slot = gcl_rs_buf_find_free_slot(ext->Bufs, GCL6_MAX_BUFS);
                            if (slot < GCL6_MAX_BUFS) {
                                ext->Bufs[slot].Used = TRUE;
                                ext->Bufs[slot].IsVram = TRUE;
                                ext->Bufs[slot].IsGpuVram = TRUE;
                                ext->Bufs[slot].IsVmm = TRUE;
                                ext->Bufs[slot].MappedInGpu = TRUE;
                                ext->Bufs[slot].Owner = WdfRequestGetFileObject(Request);
                                ext->Bufs[slot].Va = gpuVa;
                                ext->Bufs[slot].Len = (ULONGLONG)pages * 4096ULL;
                                ext->Bufs[slot].VramPa = 0ULL;
                                ext->Bufs[slot].VramPages = pages;
                            }
                            WdfSpinLockRelease(ext->HwLock);
                            if (slot < GCL6_MAX_BUFS) {
                                rep[2] = gpuVa;
                                rep[3] = (ULONGLONG)(slot + 1U);
                            } else {
                                GclHwVmmFreeVa(&ext->Hw, gpuVa, pages);
                                status = STATUS_INSUFFICIENT_RESOURCES;
                            }
                        }
                    } else if (hdr[1] == GCL6_OP_VMM_FREE_VA) {
                        ULONG slot, pages = 0U;
                        ULONGLONG va = 0ULL;
                        WdfSpinLockAcquire(ext->HwLock);
                        slot = gcl_rs_buf_find_by_va_range(ext->Bufs, GCL6_MAX_BUFS, hdr[2], 0ULL);
                        if (slot < GCL6_MAX_BUFS && ext->Bufs[slot].IsVmm && ext->Bufs[slot].Va == hdr[2]) {
                            va = ext->Bufs[slot].Va;
                            pages = ext->Bufs[slot].VramPages;
                            RtlZeroMemory(&ext->Bufs[slot], sizeof(ext->Bufs[slot]));
                        }
                        WdfSpinLockRelease(ext->HwLock);
                        if (va && pages) {
                            GclHwVmmFreeVa(&ext->Hw, va, pages);
                            rep[2] = 1ULL;
                        } else {
                            status = STATUS_INVALID_PARAMETER;
                        }
                    } else if (hdr[1] == GCL6_OP_VMM_ALLOC_PHYS) {
                        ULONGLONG physPa = 0ULL;
                        ULONG pages = 0U, pi, slot = GCL6_MAX_VMM_PHYS;
                        ext->Hw.MultiGpu = (GclActiveDeviceCount() > 1U) || ((hdr[3] & 2ULL) != 0ULL);
                        status = GclHwVmmAllocPhys(&ext->Hw, hdr[2], &physPa, &pages);
                        if (NT_SUCCESS(status)) {
                            WdfSpinLockAcquire(ext->HwLock);
                            for (pi = 0; pi < GCL6_MAX_VMM_PHYS; pi++) {
                                if (!ext->VmmPhys[pi].Used) {
                                    ext->VmmPhys[pi].Used = TRUE;
                                    ext->VmmPhys[pi].Owner = WdfRequestGetFileObject(Request);
                                    ext->VmmPhys[pi].PhysPa = physPa;
                                    ext->VmmPhys[pi].Pages = pages;
                                    slot = pi;
                                    break;
                                }
                            }
                            WdfSpinLockRelease(ext->HwLock);
                            if (slot < GCL6_MAX_VMM_PHYS) {
                                rep[2] = (ULONGLONG)(slot + 1U);
                                rep[3] = physPa;
                            } else {
                                GclHwVmmFreePhys(&ext->Hw, physPa, pages);
                                status = STATUS_INSUFFICIENT_RESOURCES;
                            }
                        }
                    } else if (hdr[1] == GCL6_OP_VMM_FREE_PHYS) {
                        ULONGLONG physPa = 0ULL;
                        ULONG pages = 0U;
                        uint32_t vmmSlot = 0U;
                        if (gcl_rs_ioctl_validate_vmm_phys_handle(hdr[2], &vmmSlot) == GCL_RS_IOCTL_OK) {
                            WdfSpinLockAcquire(ext->HwLock);
                            if (ext->VmmPhys[vmmSlot].Used) {
                                physPa = ext->VmmPhys[vmmSlot].PhysPa;
                                pages = ext->VmmPhys[vmmSlot].Pages;
                                RtlZeroMemory(&ext->VmmPhys[vmmSlot], sizeof(GCL6_VMM_PHYS));
                            }
                            WdfSpinLockRelease(ext->HwLock);
                            if (pages) {
                                GclHwVmmFreePhys(&ext->Hw, physPa, pages);
                                rep[2] = 1ULL;
                            }
                        } else {
                            status = STATUS_INVALID_PARAMETER;
                        }
                    } else if (hdr[1] == GCL6_OP_VMM_MAP) {
                        uint32_t pagesU32 = 0U;
                        if (gcl_rs_ioctl_vmm_bytes_to_pages(hdr[4], &pagesU32) != GCL_RS_IOCTL_OK) {
                            status = STATUS_INVALID_PARAMETER;
                            rep[2] = 0ULL;
                        } else {
                            status = GclHwVmmMap(&ext->Hw, hdr[2], hdr[3], pagesU32);
                            rep[2] = NT_SUCCESS(status) ? 1ULL : 0ULL;
                        }
                    } else if (hdr[1] == GCL6_OP_VMM_UNMAP) {
                        uint32_t pagesU32 = 0U;
                        if (gcl_rs_ioctl_vmm_bytes_to_pages(hdr[3], &pagesU32) != GCL_RS_IOCTL_OK) {
                            status = STATUS_INVALID_PARAMETER;
                            rep[2] = 0ULL;
                        } else {
                            NTSTATUS wst = GclHwWaitPending(&ext->Hw);
                            if (!NT_SUCCESS(wst)) {
                                status = wst;
                                rep[2] = 0ULL;
                            } else {
                                GclHwVmmUnmap(&ext->Hw, hdr[2], pagesU32);
                                rep[2] = 1ULL;
                            }
                        }
                    } else if (hdr[1] == GCL6_OP_GRAPH_EXEC) {
                        ULONG handle = (ULONG)hdr[2];
                        status = GclHwGraphExec(&ext->Hw, handle);
                        rep[2] = NT_SUCCESS(status) ? 0ULL : (ULONGLONG)(ULONG)status;
                        rep[3] = NT_SUCCESS(status) ? (ULONGLONG)ext->Hw.PendingTag : 0ULL;
                    } else if (hdr[1] == GCL6_OP_PIN_USER) {
                        ULONGLONG uaddr = hdr[2];
                        ULONGLONG len = hdr[3];
                        if (gcl_rs_ioctl_validate_pin_user(uaddr, len) == GCL_RS_IOCTL_OK) {
                            PMDL mdl = IoAllocateMdl((PVOID)(ULONG_PTR)uaddr, (ULONG)len, FALSE, FALSE, NULL);
                            if (mdl) {
                                __try {
                                    MmProbeAndLockPages(mdl, UserMode, IoModifyAccess);
                                } __except (EXCEPTION_EXECUTE_HANDLER) {
                                    IoFreeMdl(mdl);
                                    mdl = NULL;
                                    status = STATUS_ACCESS_VIOLATION;
                                }
                                if (mdl) {
                                    WdfSpinLockAcquire(ext->HwLock);
                                    Gcl6UnpinUserLocked(ext);
                                    ext->PinMdl = mdl;
                                    ext->PinOwner = WdfRequestGetFileObject(Request);
                                    ext->PinUaddr = uaddr;
                                    ext->PinLen = len;
                                    WdfSpinLockRelease(ext->HwLock);
                                    rep[2] = GCL6_PIN_VA;
                                }
                            } else {
                                status = STATUS_INSUFFICIENT_RESOURCES;
                            }
                        } else {
                            status = STATUS_INVALID_PARAMETER;
                        }
                    } else if (hdr[1] == GCL6_OP_UNPIN_USER) {
                        WdfSpinLockAcquire(ext->HwLock);
                        Gcl6UnpinUserLocked(ext);
                        WdfSpinLockRelease(ext->HwLock);
                        rep[2] = 0ULL;
                    } else if (hdr[1] == GCL6_OP_PIN_UVA) {
                        struct gcl_rs_ioctl_pin_uva_plan uvaPlan;
                        ULONG slot;
                        WdfSpinLockAcquire(ext->HwLock);
                        slot = gcl_rs_uva_pin_find_free_slot(ext->UvaPins, GCL6_MAX_UVA_PINS);
                        WdfSpinLockRelease(ext->HwLock);
                        if (gcl_rs_ioctl_plan_pin_uva(hdr[2], hdr[3], &uvaPlan) != GCL_RS_IOCTL_OK ||
                            !ext->Hw.HwReady || slot >= GCL6_MAX_UVA_PINS) {
                            status = STATUS_INVALID_PARAMETER;
                        } else {
                            BOOLEAN cachedPin = (uvaPlan.cached_pin != 0U);
                            ULONGLONG base = uvaPlan.base;
                            ULONGLONG pageOff = uvaPlan.page_off;
                            ULONGLONG totalBytes = uvaPlan.total_bytes;
                            ULONGLONG totalPages = uvaPlan.total_pages;
                            GCL6_UVA_PIN *p = &ext->UvaPins[slot];
                            ULONGLONG mapped = 0;
                            NTSTATUS pinSt = STATUS_SUCCESS;
                            BOOLEAN isWritable = cachedPin ? FALSE : TRUE;
                            RtlZeroMemory(p, sizeof(*p));
                            while (mapped < totalBytes && p->MdlCount < GCL6_MAX_UVA_MDLS) {
                                ULONGLONG rem = totalBytes - mapped;
                                ULONG chunk = (ULONG)(rem > GCL6_UVA_CHUNK_BYTES ? GCL6_UVA_CHUNK_BYTES : rem);
                                PMDL mdl = IoAllocateMdl((PVOID)(ULONG_PTR)(base + mapped), chunk, FALSE, FALSE, NULL);
                                if (!mdl) { pinSt = STATUS_INSUFFICIENT_RESOURCES; break; }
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
                                if (!mdl) break;
                                p->Mdls[p->MdlCount++] = mdl;
                                mapped += chunk;
                            }
                            if (NT_SUCCESS(pinSt) && mapped == totalBytes) {
                                ULONGLONG gpuVa = 0;
                                pinSt = GclHwMapBigSys(&ext->Hw, p->Mdls, p->MdlCount, (ULONG)totalPages,
                                                       (cachedPin && !isWritable), &gpuVa);
                                if (NT_SUCCESS(pinSt)) {
                                    p->Used = TRUE;
                                    p->Owner = WdfRequestGetFileObject(Request);
                                    p->GpuVaBase = gpuVa;
                                    p->PageCount = totalPages;
                                    rep[2] = gpuVa + pageOff;
                                }
                            }
                            if (!NT_SUCCESS(pinSt)) {
                                ULONG m;
                                for (m = 0; m < p->MdlCount; m++) {
                                    if (p->Mdls[m]) {
                                        MmUnlockPages(p->Mdls[m]);
                                        IoFreeMdl(p->Mdls[m]);
                                        p->Mdls[m] = NULL;
                                    }
                                }
                                RtlZeroMemory(p, sizeof(*p));
                                status = pinSt;
                            }
                        }
                    } else if (hdr[1] == GCL6_OP_UNPIN_UVA) {
                        ULONGLONG gpuVa = hdr[2];
                        NTSTATUS wst = GclHwWaitPending(&ext->Hw);
                        if (!NT_SUCCESS(wst)) {
                            status = wst;
                            rep[2] = 0ULL;
                        } else {
                            ULONG k;
                            WdfSpinLockAcquire(ext->HwLock);
                            k = gcl_rs_uva_pin_find_by_va(ext->UvaPins, GCL6_MAX_UVA_PINS, gpuVa);
                            WdfSpinLockRelease(ext->HwLock);
                            if (k < GCL6_MAX_UVA_PINS) {
                                Gcl6FreeUvaPin(ext, k, FALSE);
                            }
                            rep[2] = 0ULL;
                        }
                    } else if (hdr[1] == GCL6_OP_HW_INFO) {
                        if (hdr[2] == 1ULL) {
                            rep[2] = ext->Hw.Bar1MappedBasePa;
                            rep[3] = ext->Hw.Bar1MappedBytes;
                            rep[4] = ext->Hw.Bar1RootPa;
                            rep[5] = ext->Hw.Bar1WindowActive ? 1ULL : 0ULL;
                            rep[6] = ext->Hw.Bar1Diag;
                            rep[7] = ext->Hw.VramFreeBase;
                        } else if (hdr[2] == 2ULL) {
                            BOOLEAN ok = GclBar1SlideWindow(&ext->Hw, hdr[3], hdr[4]);
                            rep[2] = ext->Hw.Bar1MappedBasePa;
                            rep[3] = ext->Hw.Bar1MappedBytes;
                            rep[5] = ok ? 1ULL : 0ULL;
                        } else if (hdr[2] == 3ULL) {
                            ULONG p1, p0, bigPtCnt = 0U, userPtCnt = 0U, vramSpCnt = 0U, bigSpCnt = 0U, freeSpCnt = 0U, bi;
                            ULONGLONG vramPages = 0ULL, bigPages = 0ULL, freePages = 0ULL;
                            for (p1 = 0U; p1 < GCL_BIG_PDE1_COUNT; p1++) {
                                if (ext->Hw.BigPts[p1]) {
                                    for (p0 = 0U; p0 < 256U; p0++) {
                                        if (ext->Hw.BigPts[p1][p0].Cpu) bigPtCnt++;
                                    }
                                }
                            }
                            for (bi = 0U; bi < GCL_MAX_USER_PTS; bi++) if (ext->Hw.UserPts[bi].Cpu) userPtCnt++;
                            for (bi = 0U; bi < GCL_MAX_VRAM_SPANS; bi++) if (ext->Hw.VramSpans[bi].Used) { vramSpCnt++; vramPages += ext->Hw.VramSpans[bi].CountPages; }
                            for (bi = 0U; bi < GCL_MAX_VA_SPANS; bi++) if (ext->Hw.BigVaSpans[bi].Used) { bigSpCnt++; bigPages += ext->Hw.BigVaSpans[bi].CountPages; }
                            for (bi = 0U; bi < GCL_MAX_VA_SPANS; bi++) if (ext->Hw.FreeSpans[bi].Used) { freeSpCnt++; freePages += ext->Hw.FreeSpans[bi].Count; }
                            rep[2] = (ULONGLONG)vramSpCnt | (vramPages << 16);
                            rep[3] = (ULONGLONG)bigSpCnt | (bigPages << 16);
                            rep[4] = (ULONGLONG)freeSpCnt | (freePages << 16);
                            rep[5] = (ULONGLONG)bigPtCnt | ((ULONGLONG)userPtCnt << 24) | ((ULONGLONG)ext->Hw.Cb3Bytes << 40);
                            rep[6] = (ULONGLONG)ext->Hw.NextTag | ((ULONGLONG)ext->Hw.Put << 32);
                            rep[7] = (ULONGLONG)ext->Hw.Ce2NextTag | ((ULONGLONG)ext->Hw.Ce2SyncedOnGrTag << 32);
                        } else {
                            rep[2] = (ULONGLONG)ext->Bar0Len;
                            rep[3] = ext->XferPa;
                            rep[4] = ext->RingPa;
                            rep[5] = ext->Hw.Bar1Pa;
                            rep[6] = (ULONGLONG)(ext->Hw.Bar1Len ? ext->Hw.Bar1Len : ext->Bar1Len);
                            rep[7] = (ULONGLONG)ext->Hw.PciBdf;
                        }
                    } else if (hdr[1] == GCL6_OP_READ_BOOT0) {
                        Gcl6FillReadBoot0Reply(ext, rep);
                    } else if (hdr[1] == GCL6_OP_HW_BOOT) {
                        NTSTATUS bst = GclHwWaitReady(&ext->Hw, 25000U);
                        rep[2] = ext->Hw.HwReady ? 1ULL : 0ULL;
                        rep[3] = ((ULONGLONG)ext->Hw.BootStage << 32) | (ULONGLONG)(UINT32)(LONG)ext->Hw.LastRc;
                        rep[4] = ext->Hw.HwReady ? ext->Hw.Runlist : ((ULONGLONG)ext->Hw.Rpc[0] | ((ULONGLONG)ext->Hw.Rpc[23] << 32));
                        rep[5] = ext->Hw.HwReady ? (ULONGLONG)(LONG)bst : ((ULONGLONG)ext->Hw.Rpc[2] | ((ULONGLONG)ext->Hw.Rpc[3] << 32));
                        rep[6] = ((ULONGLONG)ext->Hw.VmWords[33] | ((ULONGLONG)ext->Hw.VmWords[34] << 32));
                        rep[7] = ((ULONGLONG)(ext->Hw.GrBacked | (ext->Hw.GrFreed << 4) | (ext->Hw.GrEnabled << 8)) | ((ULONGLONG)ext->Hw.VmWords[37] << 32));
                    } else if (hdr[1] == GCL6_OP_MEDIA_SUBMIT) {
                        uint32_t wcU32 = 0U;
                        if (gcl_rs_ioctl_validate_media_submit(req->put_ptr, req->put_bytes, &wcU32) == GCL_RS_IOCTL_OK) {
                            ULONG words[512];
                            ULONG wc = wcU32;
                            ULONG mTag = 0U;
                            __try {
                                ProbeForRead((PVOID)(ULONG_PTR)req->put_ptr, req->put_bytes, 4);
                                RtlCopyMemory(words, (PVOID)(ULONG_PTR)req->put_ptr, req->put_bytes);
                                status = STATUS_SUCCESS;
                            } __except (EXCEPTION_EXECUTE_HANDLER) {
                                status = STATUS_ACCESS_VIOLATION;
                            }
                            if (NT_SUCCESS(status)) {
                                ULONGLONG mDiag[4] = { hdr[3], 0ULL, 0ULL, 0ULL };
                                status = GclHwMediaSubmit(&ext->Hw, hdr[2] != 0ULL, words, wc, &mTag, mDiag);
                                rep[2] = NT_SUCCESS(status) ? 1ULL : 0ULL;
                                rep[3] = ((ULONGLONG)(ULONG)status << 32) | (ULONGLONG)mTag;
                                rep[4] = mDiag[0];
                                rep[5] = mDiag[1];
                                rep[6] = mDiag[2];
                                rep[7] = mDiag[3];
                                if (status == STATUS_IO_TIMEOUT) status = STATUS_SUCCESS;
                            }
                        }
                    } else if (hdr[1] == GCL6_OP_MEDIA_PING) {
                        ULONG mTag = 0U, mDb = 0U;
                        status = GclHwMediaPing(&ext->Hw, hdr[2] != 0ULL, &mTag, &mDb);
                        rep[2] = NT_SUCCESS(status) ? 1ULL : 0ULL;
                        rep[3] = ((ULONGLONG)mDb << 32) | (ULONGLONG)mTag;
                    } else if (hdr[1] == GCL6_OP_TEX_SET &&
                               gcl_rs_ioctl_validate_tex_set(req->put_ptr, req->put_bytes) == GCL_RS_IOCTL_OK) {
                        UCHAR tmpTex[64];
                        __try {
                            ProbeForRead((PVOID)(ULONG_PTR)req->put_ptr, 64, 1);
                            RtlCopyMemory(tmpTex, (PVOID)(ULONG_PTR)req->put_ptr, 64);
                            status = STATUS_SUCCESS;
                        } __except (EXCEPTION_EXECUTE_HANDLER) {
                            status = STATUS_ACCESS_VIOLATION;
                        }
                        if (NT_SUCCESS(status)) {
                            status = GclHwSetTexEntry(&ext->Hw, (ULONG)hdr[2], (ULONG)hdr[3], tmpTex, tmpTex + 32);
                            rep[2] = NT_SUCCESS(status) ? 1ULL : 0ULL;
                        }
                    } else if (hdr[1] == GCL6_OP_RESET_CHANNEL) {
                        status = GclHwResetChannel(&ext->Hw);
                        rep[2] = NT_SUCCESS(status) ? 1ULL : 0ULL;
                    } else if (hdr[1] == GCL6_OP_IPC_EXPORT && hdr[2] >= 1 && hdr[2] <= GCL6_MAX_BUFS) {
                        WdfSpinLockAcquire(ext->HwLock);
                        {
                            ULONG slot = gcl_rs_buf_find_slot_by_handle(ext->Bufs, GCL6_MAX_BUFS, hdr[2]);
                            GCL6_BUF *b = (slot < GCL6_MAX_BUFS) ? &ext->Bufs[slot] : NULL;
                            if (b && b->IsGpuVram && b->Va && b->VramPages) {
                                GCL_RS_IPC_SLOT_INFO ipcInfo;
                                UINT32 rc = gcl_rs_ipc_export(
                                    ext->IpcTable, GCL6_MAX_IPC, &ext->NextIpcToken,
                                    b->IpcSlot, b->Va, b->Len, b->VramPa, b->VramPages, &ipcInfo);
                                if (rc == GCL_RS_IPC_OK) {
                                    b->IpcSlot = ipcInfo.slot_1based;
                                    rep[2] = ipcInfo.token; rep[3] = ipcInfo.va; rep[4] = ipcInfo.len; rep[5] = ipcInfo.vram_pa;
                                    status = STATUS_SUCCESS;
                                } else if (rc == GCL_RS_IPC_ERR_FULL) {
                                    status = STATUS_INSUFFICIENT_RESOURCES;
                                } else {
                                    status = STATUS_INVALID_PARAMETER;
                                }
                            } else {
                                status = STATUS_INVALID_PARAMETER;
                            }
                        }
                        WdfSpinLockRelease(ext->HwLock);
                    } else if (hdr[1] == GCL6_OP_IPC_IMPORT && hdr[2] != 0ULL) {
                        WdfSpinLockAcquire(ext->HwLock);
                        {
                            GCL_RS_IPC_SLOT_INFO ipcInfo;
                            UINT32 rc = gcl_rs_ipc_import(ext->IpcTable, GCL6_MAX_IPC, hdr[2], &ipcInfo);
                            if (rc == GCL_RS_IPC_OK) {
                                ULONG bidx = gcl_rs_buf_find_free_slot(ext->Bufs, GCL6_MAX_BUFS);
                                if (bidx < GCL6_MAX_BUFS) {
                                    GCL6_BUF *nb = &ext->Bufs[bidx];
                                    RtlZeroMemory(nb, sizeof(*nb));
                                    nb->Used = TRUE;
                                    nb->IsVram = TRUE;
                                    nb->IsGpuVram = TRUE;
                                    nb->MappedInGpu = TRUE;
                                    nb->IsIpcImport = TRUE;
                                    nb->IpcSlot = ipcInfo.slot_1based;
                                    nb->Owner = WdfRequestGetFileObject(Request);
                                    nb->Va = ipcInfo.va;
                                    nb->Len = ipcInfo.len;
                                    nb->VramPa = ipcInfo.vram_pa;
                                    nb->VramPages = ipcInfo.vram_pages;
                                    rep[2] = (ULONGLONG)(bidx + 1U);
                                    rep[3] = ipcInfo.va;
                                    rep[4] = ipcInfo.len;
                                    rep[5] = ipcInfo.vram_pa;
                                    status = STATUS_SUCCESS;
                                } else {
                                    GCL_RS_IPC_FREE_ACTION dummy;
                                    (void)gcl_rs_ipc_close(ext->IpcTable, GCL6_MAX_IPC, ipcInfo.slot_1based, &dummy);
                                    status = STATUS_INSUFFICIENT_RESOURCES;
                                }
                            } else if (rc == GCL_RS_IPC_ERR_FULL) {
                                status = STATUS_INSUFFICIENT_RESOURCES;
                            } else {
                                status = STATUS_NOT_FOUND;
                            }
                        }
                        WdfSpinLockRelease(ext->HwLock);
                    } else if (hdr[1] == GCL6_OP_IPC_CLOSE && hdr[2] >= 1 && hdr[2] <= GCL6_MAX_BUFS) {
                        BOOLEAN doFree = FALSE;
                        ULONGLONG fVa = 0, fPa = 0;
                        ULONG fPg = 0;
                        WdfSpinLockAcquire(ext->HwLock);
                        {
                            ULONG slot = gcl_rs_buf_find_slot_by_handle(ext->Bufs, GCL6_MAX_BUFS, hdr[2]);
                            GCL6_BUF *b = (slot < GCL6_MAX_BUFS) ? &ext->Bufs[slot] : NULL;
                            if (b && b->IsIpcImport) {
                                ULONG islot = b->IpcSlot;
                                if (islot >= 1U && islot <= GCL6_MAX_IPC) {
                                    GCL_RS_IPC_FREE_ACTION act;
                                    (void)gcl_rs_ipc_close(ext->IpcTable, GCL6_MAX_IPC, islot, &act);
                                    if (act.should_free_vram) {
                                        fVa = act.va; fPa = act.vram_pa; fPg = act.vram_pages;
                                        doFree = TRUE;
                                    }
                                }
                                RtlZeroMemory(b, sizeof(*b));
                                rep[2] = 1ULL;
                                status = STATUS_SUCCESS;
                            } else {
                                status = STATUS_INVALID_PARAMETER;
                            }
                        }
                        WdfSpinLockRelease(ext->HwLock);
                        if (doFree && fVa && fPg) {
                            GclHwFreeVram(&ext->Hw, fVa, fPa, fPg);
                        }
                    } else if (hdr[1] == GCL6_OP_TELEMETRY) {
                        GclHwReadTelemetry(&ext->Hw, &rep[2]);
                    } else if (hdr[1] == GCL6_OP_RM_CONTROL) {
                        ULONG rmCmd = (ULONG)hdr[2];
                        uint32_t rmBytesU32 = 0U;
                        if (gcl_rs_ioctl_validate_rm_control(
                                hdr[3], req->put_ptr, req->put_bytes, &rmBytesU32) != GCL_RS_IOCTL_OK) {
                            status = STATUS_INVALID_PARAMETER;
                        } else {
                            ULONG rmBytes = rmBytesU32;
                            PUCHAR kbuf = NULL;
                            if (rmBytes > 0U) {
                                kbuf = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, rmBytes, 'rMcG');
                                if (!kbuf) status = STATUS_INSUFFICIENT_RESOURCES;
                                else {
                                    __try {
                                        ProbeForRead((PVOID)(ULONG_PTR)req->put_ptr, rmBytes, 1);
                                        RtlCopyMemory(kbuf, (PVOID)(ULONG_PTR)req->put_ptr, rmBytes);
                                        status = STATUS_SUCCESS;
                                    } __except (EXCEPTION_EXECUTE_HANDLER) {
                                        status = STATUS_ACCESS_VIOLATION;
                                    }
                                }
                            }
                            if (NT_SUCCESS(status)) {
                                ULONG nvSt = 0U, outLen = 0U;
                                NTSTATUS rSt = GclHwRmControl(&ext->Hw, rmCmd, kbuf, rmBytes, &nvSt, &outLen);
                                if (NT_SUCCESS(rSt) && rmBytes > 0U && outLen > 0U) {
                                    ULONG cp = (outLen < rmBytes) ? outLen : rmBytes;
                                    __try {
                                        ProbeForWrite((PVOID)(ULONG_PTR)req->put_ptr, cp, 1);
                                        RtlCopyMemory((PVOID)(ULONG_PTR)req->put_ptr, kbuf, cp);
                                    } __except (EXCEPTION_EXECUTE_HANDLER) {
                                        rSt = STATUS_ACCESS_VIOLATION;
                                    }
                                }
                                rep[2] = NT_SUCCESS(rSt) ? 1ULL : 0ULL;
                                rep[3] = ((ULONGLONG)(ULONG)rSt << 32) | (ULONGLONG)nvSt;
                                rep[4] = (ULONGLONG)outLen;
                                status = STATUS_SUCCESS;
                            }
                            if (kbuf) ExFreePoolWithTag(kbuf, 'rMcG');
                        }
                    } else if (hdr[1] == GCL6_OP_HW_STATUS) {
                        if (hdr[2] == 2ULL) {
                            rep[2] = ((ULONGLONG)ext->Hw.HangDiag[0]) | ((ULONGLONG)ext->Hw.HangDiag[1] << 32);
                            rep[3] = ((ULONGLONG)ext->Hw.HangDiag[2]) | ((ULONGLONG)ext->Hw.HangDiag[3] << 32);
                            rep[4] = ((ULONGLONG)ext->Hw.HangDiag[4]) | ((ULONGLONG)ext->Hw.HangDiag[5] << 32);
                            rep[5] = ((ULONGLONG)ext->Hw.HangDiag[6]) | ((ULONGLONG)ext->Hw.HangDiag[7] << 32);
                            rep[6] = ((ULONGLONG)ext->Hw.HangDiag[8]) | ((ULONGLONG)ext->Hw.HangDiag[9] << 32);
                            rep[7] = ((ULONGLONG)ext->Hw.HangDiag[10]) | ((ULONGLONG)ext->Hw.HangDiag[11] << 32);
                        } else if (hdr[2] == 3ULL) {
                            rep[2] = ext->Hw.HangRing[0];
                            rep[3] = ext->Hw.HangRing[1];
                            rep[4] = ext->Hw.HangRing[2];
                            rep[5] = ((ULONGLONG)ext->Hw.HangDiag[12]) | ((ULONGLONG)ext->Hw.HangDiag[13] << 32);
                            rep[6] = ((ULONGLONG)ext->Hw.HangDiag[14]) | ((ULONGLONG)ext->Hw.HangDiag[15] << 32);
                            rep[7] = ext->Hw.LocalMemVa;
                        } else if (hdr[2] == 4ULL) {
                            rep[2] = ((ULONGLONG)ext->Hw.HangPush[0]) | ((ULONGLONG)ext->Hw.HangPush[1] << 32);
                            rep[3] = ((ULONGLONG)ext->Hw.HangPush[2]) | ((ULONGLONG)ext->Hw.HangPush[3] << 32);
                            rep[4] = ((ULONGLONG)ext->Hw.HangPush[4]) | ((ULONGLONG)ext->Hw.HangPush[5] << 32);
                            rep[5] = ((ULONGLONG)ext->Hw.HangPush[6]) | ((ULONGLONG)ext->Hw.HangPush[7] << 32);
                            rep[6] = ((ULONGLONG)ext->Hw.LocalMemPerThread) | ((ULONGLONG)ext->Hw.Ce2NextTag << 32);
                            rep[7] = ((ULONGLONG)ext->Hw.Ce2SyncedOnGrTag) | ((ULONGLONG)ext->Hw.NextTag << 32);
                        } else if (hdr[2] == 5ULL) {
                            rep[2] = ((ULONGLONG)ext->Hw.VmWords[46]) | ((ULONGLONG)ext->Hw.VmWords[47] << 32);
                            rep[3] = ((ULONGLONG)ext->Hw.VmWords[48]) | ((ULONGLONG)ext->Hw.VmWords[49] << 32);
                            rep[4] = ((ULONGLONG)ext->Hw.VmWords[50]);
                            rep[5] = ((ULONGLONG)ext->Hw.NextBank) | ((ULONGLONG)(ext->Hw.TlbDirty ? 1U : 0U) << 32);
                            rep[6] = ((ULONGLONG)ext->Hw.PendingTag) | ((ULONGLONG)ext->Hw.Ce2PendingTag << 32);
                            rep[7] = ((ULONGLONG)ext->Hw.VmWords[63]);
                        } else if (hdr[2] == 6ULL) {
                            rep[2] = ((ULONGLONG)ext->Hw.VmWords[51]) | ((ULONGLONG)ext->Hw.VmWords[52] << 32);
                            rep[3] = ((ULONGLONG)ext->Hw.VmWords[53]) | ((ULONGLONG)ext->Hw.VmWords[54] << 32);
                            rep[4] = ((ULONGLONG)ext->Hw.VmWords[55]) | ((ULONGLONG)ext->Hw.VmWords[56] << 32);
                            rep[5] = ((ULONGLONG)ext->Hw.VmWords[57]) | ((ULONGLONG)ext->Hw.VmWords[58] << 32);
                            rep[6] = ((ULONGLONG)ext->Hw.VmWords[59]) | ((ULONGLONG)ext->Hw.VmWords[60] << 32);
                            rep[7] = ((ULONGLONG)ext->Hw.VmWords[61]) | ((ULONGLONG)ext->Hw.VmWords[62] << 32);
                        } else if (hdr[2] == 7ULL) {
                            rep[2] = ((ULONGLONG)ext->Hw.HangMmu[0])  | ((ULONGLONG)ext->Hw.HangMmu[1]  << 32);
                            rep[3] = ((ULONGLONG)ext->Hw.HangMmu[2])  | ((ULONGLONG)ext->Hw.HangMmu[3]  << 32);
                            rep[4] = ((ULONGLONG)ext->Hw.HangMmu[4])  | ((ULONGLONG)ext->Hw.HangMmu[5]  << 32);
                            rep[5] = ((ULONGLONG)ext->Hw.HangMmu[6])  | ((ULONGLONG)ext->Hw.HangMmu[7]  << 32);
                            rep[6] = ((ULONGLONG)ext->Hw.HangMmu[8])  | ((ULONGLONG)ext->Hw.HangMmu[9]  << 32);
                            rep[7] = ((ULONGLONG)ext->Hw.HangMmu[10]) | ((ULONGLONG)ext->Hw.HangMmu[11] << 32);
                        } else if (hdr[2] == 8ULL) {
                            rep[2] = ((ULONGLONG)ext->Hw.HangMmu[12]) | ((ULONGLONG)ext->Hw.HangMmu[13] << 32);
                            rep[3] = ((ULONGLONG)ext->Hw.HangMmu[14]) | ((ULONGLONG)ext->Hw.HangMmu[15] << 32);
                            rep[4] = ((ULONGLONG)ext->Hw.HangMmu[16]) | ((ULONGLONG)ext->Hw.HangMmu[17] << 32);
                            rep[5] = ((ULONGLONG)ext->Hw.HangMmu[18]) | ((ULONGLONG)ext->Hw.HangMmu[19] << 32);
                            rep[6] = ((ULONGLONG)ext->Hw.HangMmu[20]) | ((ULONGLONG)ext->Hw.HangMmu[21] << 32);
                            rep[7] = ((ULONGLONG)ext->Hw.HangMmu[22]) | ((ULONGLONG)ext->Hw.HangMmu[23] << 32);
                        } else if (hdr[2] == 9ULL) {
                            ULONG lnksta = 0U, lnkcap = 0U;
                            if (ext->Bar0 && ext->Bar0Len >= 0x89000U) {
                                lnksta = READ_REGISTER_ULONG((volatile ULONG *)(ext->Bar0 + 0x88088U)) >> 16;
                                lnkcap = READ_REGISTER_ULONG((volatile ULONG *)(ext->Bar0 + 0x88084U));
                            }
                            rep[2] = (ULONGLONG)(lnksta & 0xFU);
                            rep[3] = (ULONGLONG)((lnksta >> 4) & 0x3FU);
                            rep[4] = (ULONGLONG)(lnkcap & 0xFU);
                            rep[5] = (ULONGLONG)((lnkcap >> 4) & 0x3FU);
                        } else {
                            rep[2] = (ext->Hw.HwReady ? 1ULL : 0ULL) | (GclHwIsPending(&ext->Hw) ? 2ULL : 0ULL) |
                                     (ext->Hw.Ce2Ready ? 4ULL : 0ULL) | ((ULONGLONG)ext->Hw.Ce2Runlist << 8) |
                                     ((ULONGLONG)ext->Hw.Ce2EngineIdx << 16) | ((ULONGLONG)ext->Hw.VmWords[45] << 32);
                            rep[3] = (ULONGLONG)(UINT32)ext->Hw.PendingRc;
                            rep[4] = ext->Hw.PendingSemVal;
                            rep[5] = ((ULONGLONG)ext->Hw.Put) | ((ULONGLONG)ext->Hw.Runlist << 32);
                            rep[6] = (hdr[2] == 1ULL) ? (((ULONGLONG)ext->Hw.Ce2Chid) | ((ULONGLONG)ext->Hw.Ce2Doorbell << 32)) : (((ULONGLONG)ext->Hw.SeqDiag[0]) | ((ULONGLONG)ext->Hw.SeqDiag[1] << 32));
                            rep[7] = ((ULONGLONG)ext->Hw.SeqDiag[2]) | ((ULONGLONG)ext->Hw.SeqDiag[3] << 32);
                        }
                    } else if (hdr[1] == GCL6_OP_SYNC) {
                        status = GclHwWaitPending(&ext->Hw);
                        rep[2] = 0ULL;
                    } else if (hdr[1] == GCL6_OP_INIT || hdr[1] == GCL6_OP_ALLOC_PINNED) {
                        rep[2] = 0ULL;
                    }
                    if (NT_SUCCESS(status)) {
                        __try {
                            ProbeForWrite((PVOID)(ULONG_PTR)req->rep_ptr, 64, 1);
                            RtlCopyMemory((PVOID)(ULONG_PTR)req->rep_ptr, rep, sizeof(rep));
                            status = STATUS_SUCCESS;
                        } __except (EXCEPTION_EXECUTE_HANDLER) {
                            status = STATUS_ACCESS_VIOLATION;
                        }
                    }
                } else if (NT_SUCCESS(status)) {
                    status = STATUS_INVALID_PARAMETER;
                }
            } else {
                status = STATUS_BUFFER_TOO_SMALL;
            }
        }
    } else if (IoControlCode == IOCTL_GCL6_LAUNCH_EX && InputBufferLength >= sizeof(GCL6_LAUNCH_EX)) {
        status = WdfRequestRetrieveInputBuffer(Request, sizeof(GCL6_LAUNCH_EX), &buf, NULL);
        if (NT_SUCCESS(status)) {
            GCL6_LAUNCH_EX *ex = (GCL6_LAUNCH_EX *)buf;
            uint32_t progSlot = 0U;
            if (gcl_rs_ioctl_validate_launch_req(InputBufferLength, ex->magic, ex->prog_id, &progSlot) == GCL_RS_IOCTL_OK &&
                ext->Progs[progSlot].Used) {
                PUCHAR codePtr = NULL;
                ULONG codeBytes = 0, cb2Bytes = 0;
                BOOLEAN hwReady = ext->Hw.HwReady;

                ext->Seq++;
                ex->rep[0] = 1ULL;
                ex->rep[1] = ext->Seq;
                codePtr = ext->Progs[progSlot].Code;
                codeBytes = ext->Progs[progSlot].TextLen;
                cb2Bytes = ext->Progs[progSlot].C2Len;

                if (hwReady && codePtr && codeBytes > 0) {
                    NTSTATUS kst = GclHwSubmitKernel(&ext->Hw, ex, codePtr, codeBytes,
                                                     cb2Bytes ? (codePtr + codeBytes) : NULL, cb2Bytes);
                    ex->rep[2] = ext->Hw.PendingSemVal;
                    ex->rep[3] = ((ULONGLONG)(UINT32)ext->Hw.PendingRc) | ((ULONGLONG)ext->Hw.Put << 32);
                    if (!NT_SUCCESS(kst)) {
                        status = kst;
                    } else {
                        status = STATUS_SUCCESS;
                    }
                } else {
                    status = STATUS_SUCCESS;
                }
                info = (OutputBufferLength >= sizeof(GCL6_LAUNCH_EX)) ? sizeof(GCL6_LAUNCH_EX) : 0;
            } else {
                status = STATUS_INVALID_PARAMETER;
            }
        }
    } else if (IoControlCode == IOCTL_GCL6_LAUNCH_BATCH && InputBufferLength >= sizeof(GCL6_LAUNCH_BATCH)) {
        status = WdfRequestRetrieveInputBuffer(Request, sizeof(GCL6_LAUNCH_BATCH), &buf, NULL);
        if (NT_SUCCESS(status)) {
            GCL6_LAUNCH_BATCH *b = (GCL6_LAUNCH_BATCH *)buf;
            struct gcl_rs_ioctl_launch_batch_plan lbp;
            if (gcl_rs_ioctl_plan_launch_batch(InputBufferLength, b->magic, b->count, b->pad, &lbp) == GCL_RS_IOCTL_OK) {
                BOOLEAN hwReady = ext->Hw.HwReady;
                if (hwReady && b->items_ptr) {
                    GCL6_LAUNCH_EX *items = ext->BatchItems;
                    {
                        __try {
                            ProbeForRead((PVOID)(ULONG_PTR)b->items_ptr, (SIZE_T)lbp.items_bytes, 1);
                            RtlCopyMemory(items, (PVOID)(ULONG_PTR)b->items_ptr, (SIZE_T)lbp.items_bytes);
                            status = STATUS_SUCCESS;
                        } __except (EXCEPTION_EXECUTE_HANDLER) {
                            status = STATUS_ACCESS_VIOLATION;
                        }
                        if (NT_SUCCESS(status)) {
                            ULONG idx = 0;
                            GCL_BATCH_META meta[GCL_BATCH_SLOTS];
                            while (idx < b->count && NT_SUCCESS(status)) {
                                ULONG pid = items[idx].prog_id;
                                if (pid != 0xFFFFU && pid != 0xFFFEU && (pid < 1 || pid > GCL6_MAX_PROGS || !ext->Progs[pid - 1].Used)) {
                                    status = STATUS_INVALID_PARAMETER;
                                    break;
                                }
                                if (pid == 0xFFFFU || pid == 0xFFFEU || ext->Progs[pid - 1].CodeVa != 0ULL) {
                                    /* Hardware DEPENDENT_QMD0 chain: up to 64 heterogeneous kernels
                                     * with 1 pushbuffer launch + 1 doorbell + 1 semaphore wait! */
                                    ULONG run = 0U;
                                    while (idx + run < b->count && run < GCL_BATCH_SLOTS) {
                                        ULONG npid = items[idx + run].prog_id;
                                        if (npid == 0xFFFFU || npid == 0xFFFEU) {
                                            if (!NT_SUCCESS(GclHwEnsureCopyCode(&ext->Hw))) { status = STATUS_NOT_SUPPORTED; break; }
                                            items[idx + run].regs = (npid == 0xFFFEU) ? GclHwCopy2DRegs() : GclHwCopyRegs();
                                            RtlZeroMemory(&meta[run], sizeof(meta[run]));
                                            meta[run].CodeVa = (npid == 0xFFFEU) ? GCL_COPY2D_EXT_VA : GCL_COPY_EXT_VA;
                                            run++;
                                            continue;
                                        }
                                        if (npid < 1 || npid > GCL6_MAX_PROGS || !ext->Progs[npid - 1].Used) {
                                            status = STATUS_INVALID_PARAMETER;
                                            break;
                                        }
                                        if (ext->Progs[npid - 1].CodeVa == 0ULL) break;
                                        RtlZeroMemory(&meta[run], sizeof(meta[run]));
                                        meta[run].CodeVa = ext->Progs[npid - 1].CodeVa;
                                        meta[run].CodeBytes = ext->Progs[npid - 1].TextLen;
                                        meta[run].Cb2Va = ext->Progs[npid - 1].Cb2Va;
                                        meta[run].Cb2Bytes = ext->Progs[npid - 1].C2Len;
                                        meta[run].Cb3Va = ext->Progs[npid - 1].Cb3Va;
                                        meta[run].Cb3Bytes = ext->Progs[npid - 1].Cb3Bytes;
                                        meta[run].Cb4Va = ext->Progs[npid - 1].Cb4Va;
                                        meta[run].Cb4Bytes = ext->Progs[npid - 1].Cb4Bytes;
                                        run++;
                                    }
                                    if (!NT_SUCCESS(status)) break;
                                    ext->Seq += run;
                                    if (!(b->pad & GCL6_LAUNCH_BATCH_SYNC) && (idx + run == b->count)) {
                                        ext->Hw.PendingAsync = TRUE;
                                    }
                                    status = GclHwSubmitBatchMeta(&ext->Hw, &items[idx], meta, run);
                                    ext->Hw.PendingAsync = FALSE;
                                    idx += run;
                                } else {
                                    ULONG run = 1U;
                                    PUCHAR codePtr = ext->Progs[pid - 1].Code;
                                    ULONG codeBytes = ext->Progs[pid - 1].TextLen;
                                    ULONG cb2Bytes = ext->Progs[pid - 1].C2Len;
                                    while (idx + run < b->count && items[idx + run].prog_id == pid) run++;
                                    ext->Seq += run;
                                    if (codePtr && codeBytes > 0) {
                                        if (!(b->pad & GCL6_LAUNCH_BATCH_SYNC) && (idx + run == b->count)) {
                                            ext->Hw.PendingAsync = TRUE;
                                        }
                                        status = GclHwSubmitBatch(&ext->Hw, &items[idx], run, codePtr, codeBytes,
                                                                  cb2Bytes ? (codePtr + codeBytes) : NULL, cb2Bytes);
                                        ext->Hw.PendingAsync = FALSE;
                                    }
                                    idx += run;
                                }
                            }
                            b->rep[0] = 1ULL;
                            b->rep[1] = ext->Seq;
                            b->rep[2] = (b->pad & GCL6_LAUNCH_BATCH_SYNC) ? 1ULL : 0ULL;
                            b->rep[3] = (ULONGLONG)ext->Hw.PendingTag;
                        }
                    }
                    info = sizeof(GCL6_LAUNCH_BATCH);
                } else {
                    WdfSpinLockAcquire(ext->HwLock);
                    ext->Seq += b->count;
                    b->rep[0] = 1ULL;
                    b->rep[1] = ext->Seq;
                    b->rep[2] = (b->pad & GCL6_LAUNCH_BATCH_SYNC) ? 1ULL : 0ULL;
                    WdfSpinLockRelease(ext->HwLock);
                    info = sizeof(GCL6_LAUNCH_BATCH);
                    status = STATUS_SUCCESS;
                }
            } else {
                status = STATUS_INVALID_PARAMETER;
            }
        }
    } else if (IoControlCode == IOCTL_GCL6_VRAM_XFER && InputBufferLength >= sizeof(GCL6_VRAM_XFER)) {
        status = WdfRequestRetrieveInputBuffer(Request, sizeof(GCL6_VRAM_XFER), &buf, NULL);
        if (NT_SUCCESS(status)) {
            GCL6_VRAM_XFER *xf = (GCL6_VRAM_XFER *)buf;
            GCL6_BUF *binfo = (xf->buf_id >= 1 && xf->buf_id <= GCL6_MAX_BUFS) ? &ext->Bufs[xf->buf_id - 1] : NULL;
            struct gcl_rs_ioctl_xfer_plan xp;
            if (gcl_rs_ioctl_plan_vram_xfer(
                    InputBufferLength,
                    xf->magic,
                    xf->buf_id,
                    xf->is_write,
                    xf->offset,
                    xf->len,
                    xf->user_ptr,
                    (binfo && binfo->Used) ? 1U : 0U,
                    (binfo && binfo->Used && binfo->IsGpuVram) ? 1U : 0U,
                    (binfo && binfo->Used && binfo->ChunkCpu && binfo->ChunkCount) ? 1U : 0U,
                    (binfo && binfo->Used) ? binfo->Len : 0ULL,
                    ext->XferCpu ? 1U : 0U,
                    &xp) == GCL_RS_IOCTL_OK) {
                ULONGLONG done = 0;
                BOOLEAN isWrite = (xp.is_write_dir != 0U);
                if (xp.needs_wait_pending &&
                    (ext->Hw.PendingTag || ext->Hw.Ce2PendingTag ||
                     (ext->Hw.KernelSemBuf.Cpu && ((volatile ULONG *)(ext->Hw.KernelSemBuf.Cpu + 0x100))[2] == 1U))) {
                    status = GclHwWaitPending(&ext->Hw);
                    if (!NT_SUCCESS(status)) {
                        InterlockedExchange(&ext->FastActive, 0);
                        WdfRequestCompleteWithInformation(Request, status, 0);
                        return;
                    }
                }
                if (xp.kind == GCL_RS_XFER_KIND_D2D_BATCH) {
                    GCL6_D2D_ITEM *ditems = (GCL6_D2D_ITEM *)ExAllocatePool2(
                        POOL_FLAG_NON_PAGED, (SIZE_T)xp.copy_bytes, 'g6DB');
                    if (!ditems) {
                        status = STATUS_INSUFFICIENT_RESOURCES;
                    } else {
                        __try {
                            ProbeForRead((PVOID)(ULONG_PTR)xf->user_ptr, (SIZE_T)xp.copy_bytes, 1);
                            RtlCopyMemory(ditems, (PVOID)(ULONG_PTR)xf->user_ptr, (SIZE_T)xp.copy_bytes);
                            status = STATUS_SUCCESS;
                        } __except (EXCEPTION_EXECUTE_HANDLER) {
                            status = STATUS_ACCESS_VIOLATION;
                        }
                        if (NT_SUCCESS(status)) {
                            status = GclHwCeCopyBatch(&ext->Hw, ditems, (ULONG)xf->len);
                            if (NT_SUCCESS(status)) done = xf->len;
                        }
                        ExFreePoolWithTag(ditems, 'g6DB');
                    }
                } else if (xp.kind == GCL_RS_XFER_KIND_D2D_2D) {
                    GCL6_D2D_2D d2d;
                    __try {
                        ProbeForRead((PVOID)(ULONG_PTR)xf->user_ptr, sizeof(d2d), 1);
                        RtlCopyMemory(&d2d, (PVOID)(ULONG_PTR)xf->user_ptr, sizeof(d2d));
                        status = STATUS_SUCCESS;
                    } __except (EXCEPTION_EXECUTE_HANDLER) {
                        status = STATUS_ACCESS_VIOLATION;
                    }
                    if (NT_SUCCESS(status)) {
                        BOOLEAN async2d = (xf->offset & 1ULL) != 0ULL;
                        status = GclHwCeCopy2D(&ext->Hw, &d2d, async2d);
                        if (NT_SUCCESS(status)) done = sizeof(d2d);
                    }
                } else if (xp.kind == GCL_RS_XFER_KIND_D2D_VRAM_TO_UVA && binfo) {
                    /* Device-to-Device / VRAM-to-UVA GPU copy: buf_id+offset -> user_ptr (dst GPU VA) */
                    BOOLEAN dstIsSys;
                    WdfSpinLockAcquire(ext->HwLock);
                    dstIsSys = (gcl_rs_uva_pin_find_by_va(ext->UvaPins, GCL6_MAX_UVA_PINS, xf->user_ptr) < GCL6_MAX_UVA_PINS) ? TRUE : FALSE;
                    WdfSpinLockRelease(ext->HwLock);
                    status = GclHwCopyD2DEx(&ext->Hw, binfo->Va + xf->offset, xf->user_ptr, xp.copy_bytes, dstIsSys);
                    if (NT_SUCCESS(status)) done = xp.copy_bytes;
                } else if (xp.kind == GCL_RS_XFER_KIND_D2D_UVA_TO_VRAM && binfo) {
                    /* UVA-to-VRAM zero-MDL GPU copy via hardware CE DMA: user_ptr (src GPU VA) -> buf_id+offset */
                    status = GclHwCopyD2DEx(&ext->Hw, xf->user_ptr, binfo->Va + xf->offset, xp.copy_bytes, TRUE);
                    if (NT_SUCCESS(status)) done = xp.copy_bytes;
                } else if (xp.kind == GCL_RS_XFER_KIND_ASYNC_UVA_TO_VRAM && binfo) {
                    /* Async UVA-to-VRAM hardware CE DMA (zero CPU wait; returns tag in xf->offset) */
                    ULONG ceTag = 0U;
                    status = GclHwCeCopyAsync(&ext->Hw, xf->user_ptr, binfo->Va + xf->offset, xp.copy_bytes, &ceTag);
                    if (NT_SUCCESS(status)) { done = xp.copy_bytes; xf->offset = (ULONGLONG)ceTag; }
                } else if (xp.kind == GCL_RS_XFER_KIND_ASYNC_VRAM_TO_UVA && binfo) {
                    /* Async VRAM-to-UVA hardware CE DMA (zero CPU wait; returns tag in xf->offset) */
                    ULONG ceTag = 0U;
                    status = GclHwCeCopyAsync(&ext->Hw, binfo->Va + xf->offset, xf->user_ptr, xp.copy_bytes, &ceTag);
                    if (NT_SUCCESS(status)) { done = xp.copy_bytes; xf->offset = (ULONGLONG)ceTag; }
                } else if (xp.kind == GCL_RS_XFER_KIND_HOST_GPU_VRAM && binfo) {
                    ULONGLONG total = xp.copy_bytes;
                    status = GclHwCopyVram(&ext->Hw, binfo->Va, xf->offset, (PVOID)(ULONG_PTR)xf->user_ptr, total, isWrite);
                    if (NT_SUCCESS(status)) done = total;
                } else if (xp.kind == GCL_RS_XFER_KIND_HOST_SYSMEM_CHUNKS && binfo) {
                    ULONGLONG total = xp.copy_bytes;
                    ULONGLONG curOff = xf->offset;
                    ULONGLONG copied = 0;
                    __try {
                        if (isWrite) ProbeForRead((PVOID)(ULONG_PTR)xf->user_ptr, (SIZE_T)total, 1);
                        else         ProbeForWrite((PVOID)(ULONG_PTR)xf->user_ptr, (SIZE_T)total, 1);
                        while (copied < total) {
                            ULONG cIdx = (ULONG)(curOff / GCL6_DMA_CHUNK_BYTES);
                            SIZE_T cOff = (SIZE_T)(curOff % GCL6_DMA_CHUNK_BYTES);
                            SIZE_T cAvail = (SIZE_T)(GCL6_DMA_CHUNK_BYTES - cOff);
                            SIZE_T step = (SIZE_T)((total - copied) < cAvail ? (total - copied) : cAvail);
                            if (cIdx >= binfo->ChunkCount || !binfo->ChunkCpu[cIdx]) break;
                            if (isWrite) RtlCopyMemory(binfo->ChunkCpu[cIdx] + cOff, (PUCHAR)(ULONG_PTR)xf->user_ptr + copied, step);
                            else         RtlCopyMemory((PUCHAR)(ULONG_PTR)xf->user_ptr + copied, binfo->ChunkCpu[cIdx] + cOff, step);
                            curOff += step;
                            copied += step;
                        }
                        done = copied;
                    } __except (EXCEPTION_EXECUTE_HANDLER) {
                        status = STATUS_ACCESS_VIOLATION;
                    }
                } else if (xp.kind == GCL_RS_XFER_KIND_HOST_STAGE_BUF && ext->XferCpu) {
                    ULONGLONG chunk = xp.copy_bytes;
                    __try {
                        if (isWrite) {
                            ProbeForRead((PVOID)(ULONG_PTR)xf->user_ptr, (SIZE_T)chunk, 1);
                            RtlCopyMemory(ext->XferCpu, (PVOID)(ULONG_PTR)xf->user_ptr, (SIZE_T)chunk);
                        } else {
                            ProbeForWrite((PVOID)(ULONG_PTR)xf->user_ptr, (SIZE_T)chunk, 1);
                            RtlCopyMemory((PVOID)(ULONG_PTR)xf->user_ptr, ext->XferCpu, (SIZE_T)chunk);
                        }
                        done = chunk;
                    } __except (EXCEPTION_EXECUTE_HANDLER) {
                        status = STATUS_ACCESS_VIOLATION;
                    }
                } else {
                    done = xp.copy_bytes;
                }
                if (NT_SUCCESS(status)) {
                    WdfSpinLockAcquire(ext->HwLock);
                    if (xp.bumps_seq) {
                        ext->Seq++;
                    }
                    xf->rep = done;
                    WdfSpinLockRelease(ext->HwLock);
                    info = sizeof(GCL6_VRAM_XFER);
                    status = STATUS_SUCCESS;
                }
            } else {
                status = STATUS_INVALID_PARAMETER;
            }
        }
    }
    if (attached) KeUnstackDetachProcess(&apcState);
    InterlockedExchange(&ext->FastActive, 0);
    WdfRequestCompleteWithInformation(Request, status, info);
}
