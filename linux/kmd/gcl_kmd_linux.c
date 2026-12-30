/*
 * GCL Linux Kernel Mode Driver (gcl_kmd.ko)
 * Exposes /dev/gcl0, /dev/gcl1, ... with the exact GCL6 IOCTL ABI + zero-syscall mmap doorbell.
 */

#include "gcl_linux_pal.h"
#include "gcl_uapi_ioctl.h"
#include "gcl_hw.h"
#include "gcl_drm_kms.h"

#include <linux/miscdevice.h>
#include <linux/fs.h>
#include <linux/mm.h>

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
_Static_assert(sizeof(GCL_RS_GPU_TOPO_INPUT) == 104, "GCL_RS_GPU_TOPO_INPUT ABI mismatch");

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
_Static_assert(sizeof(GCL_RS_GPU_TOPO) == 56, "GCL_RS_GPU_TOPO ABI mismatch");

extern UINT32 gcl_rs_gpu_topo_fuse_base(UINT32 boot0, ULONGLONG bar0_len);
extern UINT32 gcl_rs_decode_gpu_topo(const GCL_RS_GPU_TOPO_INPUT *input, GCL_RS_GPU_TOPO *out);

#define GCL6_MAX_BUFS        16384U
#define GCL6_MAX_PROGS       16384U
#define GCL6_MAX_UVA_PINS    256U
#define GCL6_MAX_UVA_MDLS    256U
#define GCL6_UVA_CHUNK_BYTES (256ULL * 1024ULL * 1024ULL)
#define GCL6_PROG_ALLOC_BYTES (GCL_CODE_MAX_BYTES + GCL_CB2_MAX_BYTES)
#define GCL6_VRAM_POOL_VA    0x8080000000ULL
#define GCL6_PIN_VA          0x804c800000ULL
#define GCL6_DMA_CHUNK_BYTES (2ULL * 1024ULL * 1024ULL)
#define GCL6_MAX_IPC         128U
#define GCL6_MAX_VMM_PHYS    4096U
#define GCL_SLOT_COUNT       10U

static char *bdf = "";
module_param(bdf, charp, 0444);
MODULE_PARM_DESC(bdf, "Optional PCI BDF filter (e.g. 0000:c1:00.0 or comma-separated list)");

static char *peer_bdf = "";
module_param(peer_bdf, charp, 0444);
MODULE_PARM_DESC(peer_bdf, "Optional second PCI BDF filter");

struct device *g_gcl_fw_dev;

typedef struct _GCL6_UVA_PIN {
    BOOLEAN Used;
    struct file *Owner;
    ULONGLONG GpuVaBase;
    ULONGLONG PageCount;
    ULONG MdlCount;
    PMDL Mdls[GCL6_MAX_UVA_MDLS];
} GCL6_UVA_PIN;

typedef struct _GCL6_BUF {
    BOOLEAN Used;
    BOOLEAN IsVram;
    struct file *Owner;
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
    BOOLEAN IsPeerAtVa;
    dma_addr_t PeerDma;
    SIZE_T PeerDmaLen;
    BOOLEAN IsIpcImport;
    ULONG IpcSlot;
    ULONGLONG VramPa;
    ULONG VramPages;
} GCL6_BUF;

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

typedef struct _GCL6_VMM_PHYS {
    BOOLEAN Used;
    struct file *Owner;
    ULONGLONG PhysPa;
    ULONG Pages;
} GCL6_VMM_PHYS;

typedef struct _GCL6_PROG {
    BOOLEAN Used;
    BOOLEAN Native;
    struct file *Owner;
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

typedef struct _GCL6_DEV_EXT {
    struct pci_dev *pdev;
    struct miscdevice misc;
    char dev_name[16];
    ULONG DevIdx;
    BOOLEAN OwnsSlot;

    struct mutex ioctl_lock;
    spinlock_t hw_lock;

    PUCHAR Bar0;
    SIZE_T Bar0Len;
    PUCHAR Bar1;
    SIZE_T Bar1Len;

    PMDL PinMdl;
    struct file *PinOwner;
    ULONGLONG PinUaddr;
    ULONGLONG PinLen;

    UCHAR Cb3[GCL_CB3_MAX_BYTES];
    BOOLEAN HasCb3;
    UCHAR Cb4[GCL_CB4_MAX_BYTES];
    BOOLEAN HasCb4;

    GCL6_LAUNCH_EX BatchItems[GCL_BATCH_SLOTS];
    ULONGLONG VramBytes;
    ULONGLONG VramPoolOff;
    ULONG Seq;
    ULONG NextProgSlot;

    struct file *GraphOwners[GCL_MAX_GRAPHS];
    GCL6_PROG Progs[GCL6_MAX_PROGS];
    GCL6_BUF Bufs[GCL6_MAX_BUFS];
    GCL6_VMM_PHYS VmmPhys[GCL6_MAX_VMM_PHYS];
    GCL6_UVA_PIN UvaPins[GCL6_MAX_UVA_PINS];
    ULONGLONG NextIpcToken;
    GCL6_IPC_ENTRY IpcTable[GCL6_MAX_IPC];

    GCL_HW_CTX Hw;
    struct gcl_drm_device *DrmDev;
} GCL6_DEV_EXT;

static atomic_t g_GclSlots[GCL_SLOT_COUNT];

static ULONG GclClaimSlot(void)
{
    ULONG s;
    for (s = 0; s < GCL_SLOT_COUNT; s++) {
        if (atomic_cmpxchg(&g_GclSlots[s], 0, 1) == 0)
            return s;
    }
    return GCL_SLOT_COUNT;
}

static void GclReleaseSlot(ULONG s)
{
    if (s < GCL_SLOT_COUNT)
        atomic_set(&g_GclSlots[s], 0);
}

static ULONG GclActiveDeviceCount(void)
{
    ULONG s, cnt = 0U;
    for (s = 0; s < GCL_SLOT_COUNT; s++) {
        if (atomic_read(&g_GclSlots[s]) != 0)
            cnt++;
    }
    return cnt;
}

static bool gcl_bdf_matches_filter(const char *dev_bdf, const char *filter)
{
    const char *p = filter;
    size_t dlen = strlen(dev_bdf);

    if (!filter || !*filter)
        return false;

    while (*p) {
        const char *comma = strchr(p, ',');
        size_t flen = comma ? (size_t)(comma - p) : strlen(p);
        if (flen == dlen && strncasecmp(dev_bdf, p, flen) == 0)
            return true;
        if (!comma)
            break;
        p = comma + 1;
    }
    return false;
}

static bool gcl_should_bind(struct pci_dev *pdev)
{
    const char *name = pci_name(pdev);
    bool has_filter = (bdf && *bdf) || (peer_bdf && *peer_bdf);

    if (!has_filter)
        return true;
    if (gcl_bdf_matches_filter(name, bdf))
        return true;
    if (gcl_bdf_matches_filter(name, peer_bdf))
        return true;
    return false;
}

static void Gcl6FreeUvaPin(GCL6_DEV_EXT *ext, ULONG idx, BOOLEAN force)
{
    GCL6_UVA_PIN *p = &ext->UvaPins[idx];
    ULONG m;

    if (!p->Used)
        return;

    if (p->GpuVaBase && p->PageCount) {
        if (force)
            (void)GclHwForceUnmapBigSys(&ext->Hw, p->GpuVaBase, (ULONG)p->PageCount);
        else
            (void)GclHwUnmapBigSys(&ext->Hw, p->GpuVaBase, (ULONG)p->PageCount);
    }
    for (m = 0; m < p->MdlCount; m++) {
        if (p->Mdls[m]) {
            MmUnlockPages(p->Mdls[m]);
            IoFreeMdl(p->Mdls[m]);
            p->Mdls[m] = NULL;
        }
    }
    memset(p, 0, sizeof(*p));
}

static void Gcl6UnpinUser(GCL6_DEV_EXT *ext)
{
    if (ext->PinMdl) {
        MmUnlockPages(ext->PinMdl);
        IoFreeMdl(ext->PinMdl);
        ext->PinMdl = NULL;
    }
    ext->PinOwner = NULL;
    ext->PinUaddr = 0ULL;
    ext->PinLen = 0ULL;
}

static int gcl_ntstatus_to_errno(NTSTATUS st)
{
    if (NT_SUCCESS(st))
        return 0;
    if (st < 0 && st >= -4095)
        return (int)st;
    return -EIO;
}

/* =========================================================================
 * IOCTL_GCL6_MAP_DOORBELL
 * ========================================================================= */
static long gcl_ioctl_map_doorbell(GCL6_DEV_EXT *ext, void __user *argp)
{
    GCL6_UM_DOORBELL um;
    ULONGLONG paUserd;
    ULONG selUserd, gpPutOff, dbOff;

    if (!ext->Hw.HwReady || !ext->Bar0)
        return -EAGAIN;

    (void)GclHwEnsureCopyCode(&ext->Hw);
    GclHwPublishUmState(&ext->Hw);

    paUserd = ext->Hw.ApAddr[1];
    selUserd = (ULONG)((paUserd & ~(ULONGLONG)(1048576ULL - 1ULL)) >> 16);
    gpPutOff = (ULONG)(paUserd & 0xFFFULL) + GCL_GP_PUT;
    dbOff = GCL_DOORBELL & 0xFFFULL;

    memset(&um, 0, sizeof(um));
    um.magic        = GCL6_MAGIC;
    um.cb0_va       = GCL6_MMAP_CB0_OFF;
    um.qmd0_va      = GCL6_MMAP_QMD0_OFF;
    um.sem_va       = GCL6_MMAP_SEM_OFF;
    um.ring_va      = GCL6_MMAP_RING_OFF;
    um.userd_va     = GCL6_MMAP_USERD_OFF;
    um.doorbell_va  = GCL6_MMAP_DOORBELL_OFF;
    um.userd_sel    = selUserd;
    um.gp_put_off   = gpPutOff;
    um.doorbell_off = dbOff;
    um.runlist      = ext->Hw.Runlist;
    um.last_window  = ext->Hw.LastWindow;
    um.status       = 1U;
    um.push_va      = GCL6_MMAP_PUSH_OFF;
    um.cb_bytes     = (ULONG)((SIZE_T)GCL_BATCH_SLOTS * GCL_CB_SLOT_BYTES);
    um.qmd_bytes    = (ULONG)((SIZE_T)GCL_BATCH_SLOTS * GCL_PG);
    um.push_bytes   = (ULONG)(32U * PAGE_SIZE);
    um.ce_ready     = (ext->Hw.CeReady && !ext->Hw.CeDisabled) ? 1U : 0U;

    if (copy_to_user(argp, &um, sizeof(um)))
        return -EFAULT;
    return 0;
}

/* =========================================================================
 * IOCTL_GCL6_REQ (All GCL6_OP_* handlers)
 * ========================================================================= */
static long gcl_ioctl_req(GCL6_DEV_EXT *ext, struct file *filp, void __user *argp)
{
    GCL6_REQ_PKT req;
    ULONGLONG hdr[8] = {0};
    ULONGLONG rep[8] = {0};
    NTSTATUS status = STATUS_SUCCESS;

    if (copy_from_user(&req, argp, sizeof(req)))
        return -EFAULT;
    if (req.hdr_bytes < 64U || req.rep_bytes < 64U || !req.hdr_ptr || !req.rep_ptr)
        return -EINVAL;
    if (copy_from_user(hdr, (const void __user *)(uintptr_t)req.hdr_ptr, sizeof(hdr)))
        return -EFAULT;
    if (hdr[0] != GCL6_MAGIC)
        return -EINVAL;

    rep[0] = 1ULL;
    rep[1] = hdr[1];

    if (hdr[1] == GCL6_OP_ALLOC_VRAM) {
        ULONGLONG alen = (hdr[2] + 4095ULL) & ~4095ULL;
        WDFCOMMONBUFFER *chunks = NULL;
        PUCHAR *chunkCpu = NULL;
        ULONG chunkCount = 0;
        ULONGLONG gpuVa = 0, vramPa = 0;
        ULONG vramPages = 0, i;
        BOOLEAN mapped = FALSE, isGpuVram = FALSE;

        if (ext->Hw.HwReady && ext->Hw.VramReady && alen > 0 &&
            alen <= (ext->Hw.VramFreeLimit - ext->Hw.VramFreeBase)) {
            BOOLEAN preferBar1 = ((hdr[3] & 1ULL) != 0ULL) ? TRUE : FALSE;
            ext->Hw.MultiGpu = (GclActiveDeviceCount() > 1U) || ((hdr[3] & 2ULL) != 0ULL);
            if (NT_SUCCESS(GclHwAllocVramEx(&ext->Hw, alen, preferBar1, &gpuVa, &vramPa, &vramPages))) {
                mapped = TRUE;
                isGpuVram = TRUE;
            }
        }
        if (!isGpuVram && ext->Hw.HwReady && ext->Hw.DmaEnabler && alen > 0 &&
            alen <= ((ULONGLONG)GCL_MAX_USER_PAGES * 4096ULL)) {
            ULONG nPages = (ULONG)(alen / 4096ULL);
            ULONG nChunks = (ULONG)((alen + GCL6_DMA_CHUNK_BYTES - 1ULL) / GCL6_DMA_CHUNK_BYTES);
            ULONGLONG *pas = kvcalloc(nPages, sizeof(ULONGLONG), GFP_KERNEL);
            chunks = kvcalloc(nChunks, sizeof(WDFCOMMONBUFFER), GFP_KERNEL);
            chunkCpu = kvcalloc(nChunks, sizeof(PUCHAR), GFP_KERNEL);
            if (pas && chunks && chunkCpu) {
                ULONG c, pageCur = 0;
                BOOLEAN ok = TRUE;
                ULONGLONG rem = alen;
                for (c = 0; c < nChunks; c++) {
                    SIZE_T csz = (SIZE_T)((rem < GCL6_DMA_CHUNK_BYTES) ? rem : GCL6_DMA_CHUNK_BYTES);
                    if (!NT_SUCCESS(WdfCommonBufferCreate(ext->Hw.DmaEnabler, csz, NULL, &chunks[c]))) {
                        ok = FALSE;
                        break;
                    }
                    chunkCount++;
                    chunkCpu[c] = (PUCHAR)WdfCommonBufferGetAlignedVirtualAddress(chunks[c]);
                    memset(chunkCpu[c], 0, csz);
                    {
                        PHYSICAL_ADDRESS la = WdfCommonBufferGetAlignedLogicalAddress(chunks[c]);
                        ULONG cp = (ULONG)(csz / 4096ULL), p;
                        for (p = 0; p < cp; p++)
                            pas[pageCur++] = (ULONGLONG)la.QuadPart + (ULONGLONG)p * 4096ULL;
                    }
                    rem -= csz;
                }
                if (ok && NT_SUCCESS(GclHwMapPages(&ext->Hw, pas, nPages, &gpuVa))) {
                    mapped = TRUE;
                } else {
                    for (c = 0; c < chunkCount; c++)
                        if (chunks[c]) WdfObjectDelete(chunks[c]);
                    chunkCount = 0;
                    gpuVa = 0;
                    kvfree(chunks); chunks = NULL;
                    kvfree(chunkCpu); chunkCpu = NULL;
                }
            } else {
                kvfree(chunks); chunks = NULL;
                kvfree(chunkCpu); chunkCpu = NULL;
            }
            kvfree(pas);
        }

        if (!ext->Hw.HwReady || isGpuVram || chunkCount > 0) {
            spin_lock(&ext->hw_lock);
            for (i = 0; i < GCL6_MAX_BUFS; i++) {
                ULONGLONG totalVram = ext->Hw.VramBytes ? ext->Hw.VramBytes : ext->VramBytes;
                BOOLEAN fits = isGpuVram ? TRUE : (ext->VramPoolOff + alen <= totalVram);
                if (!ext->Bufs[i].Used && fits) {
                    ext->Bufs[i].Used = TRUE;
                    ext->Bufs[i].IsVram = TRUE;
                    ext->Bufs[i].Owner = filp;
                    ext->Bufs[i].Off = isGpuVram ? 0ULL : ext->VramPoolOff;
                    ext->Bufs[i].Va = gpuVa ? gpuVa : (GCL6_VRAM_POOL_VA + ext->VramPoolOff);
                    ext->Bufs[i].Len = alen;
                    ext->Bufs[i].Chunks = chunks;
                    ext->Bufs[i].ChunkCpu = chunkCpu;
                    ext->Bufs[i].ChunkCount = chunkCount;
                    ext->Bufs[i].MappedInGpu = mapped;
                    ext->Bufs[i].IsGpuVram = isGpuVram;
                    ext->Bufs[i].VramPa = vramPa;
                    ext->Bufs[i].VramPages = vramPages;
                    if (!isGpuVram)
                        ext->VramPoolOff += alen;
                    chunks = NULL;
                    chunkCpu = NULL;
                    rep[2] = (ULONGLONG)(i + 1U);
                    rep[3] = ext->Bufs[i].Va;
                    rep[4] = vramPa;
                    break;
                }
            }
            spin_unlock(&ext->hw_lock);
        }
        if (chunks) {
            ULONG c;
            for (c = 0; c < chunkCount; c++)
                if (chunks[c]) WdfObjectDelete(chunks[c]);
            kvfree(chunks);
        }
        kvfree(chunkCpu);

    } else if (hdr[1] == GCL6_OP_FREE && hdr[2] >= 1ULL && hdr[2] <= GCL6_MAX_BUFS) {
        NTSTATUS wst = GclHwWaitPending(&ext->Hw);
        if (!NT_SUCCESS(wst)) {
            status = wst;
            rep[2] = 0ULL;
        } else {
            WDFCOMMONBUFFER *oldChunks = NULL;
            PUCHAR *oldCpu = NULL;
            ULONG oldCnt = 0, oldVramPages = 0;
            ULONGLONG oldVa = 0, oldLen = 0, oldVramPa = 0;
            BOOLEAN wasMapped = FALSE, wasGpuVram = FALSE;
            GCL6_BUF *b = &ext->Bufs[hdr[2] - 1ULL];

            spin_lock(&ext->hw_lock);
            if (b->Used && !b->IsVmm) {
                ULONG islot = b->IpcSlot;
                BOOLEAN isImp = b->IsIpcImport;
                oldChunks = b->Chunks;
                oldCpu = b->ChunkCpu;
                oldCnt = b->ChunkCount;
                oldVa = b->Va;
                oldLen = b->Len;
                oldVramPa = b->VramPa;
                oldVramPages = b->VramPages;
                wasMapped = b->MappedInGpu;
                wasGpuVram = b->IsGpuVram;

                if (islot >= 1U && islot <= GCL6_MAX_IPC) {
                    GCL6_IPC_ENTRY *ie = &ext->IpcTable[islot - 1U];
                    if (ie->Used) {
                        if (isImp) {
                            if (ie->RefCount > 0U) ie->RefCount--;
                            if (ie->OwnerFreed && ie->RefCount == 0U) {
                                oldVa = ie->Va; oldVramPa = ie->VramPa; oldVramPages = ie->VramPages;
                                memset(ie, 0, sizeof(*ie));
                            } else {
                                wasMapped = FALSE;
                            }
                        } else {
                            if (ie->RefCount > 0U) {
                                ie->OwnerFreed = TRUE;
                                wasMapped = FALSE;
                            } else {
                                memset(ie, 0, sizeof(*ie));
                            }
                        }
                    } else if (isImp) {
                        wasMapped = FALSE;
                    }
                }
                if (!wasGpuVram) {
                    if (ext->VramPoolOff >= oldLen) ext->VramPoolOff -= oldLen;
                    else ext->VramPoolOff = 0ULL;
                }
                memset(b, 0, sizeof(*b));
            }
            spin_unlock(&ext->hw_lock);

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
                for (c = 0; c < oldCnt; c++)
                    if (oldChunks[c]) WdfObjectDelete(oldChunks[c]);
                kvfree(oldChunks);
            }
            kvfree(oldCpu);
        }

    } else if (hdr[1] == GCL6_OP_BUF_VA && hdr[2] >= 1ULL && hdr[2] <= GCL6_MAX_BUFS) {
        rep[2] = ext->Bufs[hdr[2] - 1ULL].Va;

    } else if (hdr[1] == GCL6_OP_MEM_INFO) {
        rep[2] = ext->Hw.VramBytes ? ext->Hw.VramBytes : ext->VramBytes;
        rep[3] = ext->Hw.VramReady
            ? GclHwQueryFreeVram(&ext->Hw)
            : ((rep[2] > ext->VramPoolOff) ? (rep[2] - ext->VramPoolOff) : 0ULL);

    } else if (hdr[1] == GCL6_OP_LOAD) {
        ULONG c2Len = (ULONG)hdr[3];
        ULONG putLen = req.put_bytes;
        if (putLen > 0 && putLen <= GCL6_PROG_ALLOC_BYTES &&
            c2Len <= GCL_CB2_MAX_BYTES && c2Len < putLen && req.put_ptr) {
            PUCHAR kcode = kvzalloc(putLen, GFP_KERNEL);
            if (!kcode) {
                status = STATUS_INSUFFICIENT_RESOURCES;
            } else if (copy_from_user(kcode, (const void __user *)(uintptr_t)req.put_ptr, putLen)) {
                kvfree(kcode);
                status = STATUS_ACCESS_VIOLATION;
            } else {
                ULONG slot;
                PUCHAR oldCode = NULL;
                ULONGLONG codeVa = 0ULL, cb2Va = 0ULL;
                if (ext->Hw.HwReady)
                    GclHwArenaAlloc(&ext->Hw, kcode, putLen - c2Len, c2Len, &codeVa, &cb2Va);
                spin_lock(&ext->hw_lock);
                slot = ext->NextProgSlot % GCL6_MAX_PROGS;
                ext->NextProgSlot++;
                oldCode = ext->Progs[slot].Code;
                ext->Progs[slot].Code = kcode;
                ext->Progs[slot].TextLen = putLen - c2Len;
                ext->Progs[slot].C2Len = c2Len;
                ext->Progs[slot].CodeVa = codeVa;
                ext->Progs[slot].Cb2Va = cb2Va;
                ext->Progs[slot].Cb3Va = hdr[4];
                ext->Progs[slot].Cb3Bytes = (hdr[5] <= GCL_CB3_MAX_BYTES) ? (ULONG)hdr[5] : 0U;
                ext->Progs[slot].Cb4Va = hdr[6];
                ext->Progs[slot].Cb4Bytes = (hdr[7] <= GCL_CB4_MAX_BYTES) ? (ULONG)hdr[7] : 0U;
                ext->Progs[slot].Native = (hdr[2] == 1ULL);
                ext->Progs[slot].Owner = filp;
                ext->Progs[slot].Used = TRUE;
                spin_unlock(&ext->hw_lock);
                kvfree(oldCode);
                rep[2] = (ULONGLONG)(slot + 1U);
                rep[3] = codeVa;
                rep[4] = cb2Va;
            }
        } else {
            status = STATUS_INVALID_PARAMETER;
        }

    } else if (hdr[1] == GCL6_OP_LOAD_BATCH) {
        ULONG count = (ULONG)hdr[2];
        ULONG tableBytes = count * (ULONG)sizeof(GCL6_LOAD_BATCH_ITEM);
        if (count >= 1U && count <= 64U && req.put_ptr &&
            req.put_bytes > tableBytes && req.put_bytes <= (32U << 20)) {
            PUCHAR blob = kvzalloc(req.put_bytes, GFP_KERNEL);
            if (!blob) {
                status = STATUS_INSUFFICIENT_RESOURCES;
            } else if (copy_from_user(blob, (const void __user *)(uintptr_t)req.put_ptr, req.put_bytes)) {
                status = STATUS_ACCESS_VIOLATION;
            } else {
                GCL6_LOAD_BATCH_ITEM *items = (GCL6_LOAD_BATCH_ITEM *)blob;
                ULONG k, loaded = 0U;
                for (k = 0; k < count; k++) {
                    ULONG tOff = items[k].text_off, tLen = items[k].text_len;
                    ULONG c2Off = items[k].c2_off, c2Len = items[k].c2_len;
                    PUCHAR kcode, oldCode = NULL;
                    ULONGLONG codeVa = 0ULL, cb2Va = 0ULL;
                    ULONG slot;

                    if (tLen == 0U || tLen > GCL_CODE_MAX_BYTES || c2Len > GCL_CB2_MAX_BYTES ||
                        (ULONGLONG)tOff + tLen > req.put_bytes ||
                        (c2Len > 0U && (ULONGLONG)c2Off + c2Len > req.put_bytes)) {
                        status = STATUS_INVALID_PARAMETER;
                        break;
                    }
                    kcode = kvzalloc((SIZE_T)tLen + c2Len, GFP_KERNEL);
                    if (!kcode) { status = STATUS_INSUFFICIENT_RESOURCES; break; }
                    memcpy(kcode, blob + tOff, tLen);
                    if (c2Len > 0U) memcpy(kcode + tLen, blob + c2Off, c2Len);
                    if (ext->Hw.HwReady)
                        GclHwArenaAlloc(&ext->Hw, kcode, tLen, c2Len, &codeVa, &cb2Va);
                    spin_lock(&ext->hw_lock);
                    slot = ext->NextProgSlot % GCL6_MAX_PROGS;
                    ext->NextProgSlot++;
                    oldCode = ext->Progs[slot].Code;
                    ext->Progs[slot].Code = kcode;
                    ext->Progs[slot].TextLen = tLen;
                    ext->Progs[slot].C2Len = c2Len;
                    ext->Progs[slot].CodeVa = codeVa;
                    ext->Progs[slot].Cb2Va = cb2Va;
                    ext->Progs[slot].Cb3Va = hdr[4];
                    ext->Progs[slot].Cb3Bytes = (hdr[5] <= GCL_CB3_MAX_BYTES) ? (ULONG)hdr[5] : 0U;
                    ext->Progs[slot].Cb4Va = hdr[6];
                    ext->Progs[slot].Cb4Bytes = (hdr[7] <= GCL_CB4_MAX_BYTES) ? (ULONG)hdr[7] : 0U;
                    ext->Progs[slot].Native = TRUE;
                    ext->Progs[slot].Owner = filp;
                    ext->Progs[slot].Used = TRUE;
                    spin_unlock(&ext->hw_lock);
                    kvfree(oldCode);
                    items[k].prog_id = slot + 1U;
                    items[k].code_va = codeVa;
                    items[k].cb2_va = cb2Va;
                    loaded++;
                }
                if (NT_SUCCESS(status)) {
                    if (copy_to_user((void __user *)(uintptr_t)req.put_ptr, items, tableBytes))
                        status = STATUS_ACCESS_VIOLATION;
                    rep[2] = (ULONGLONG)loaded;
                }
            }
            kvfree(blob);
        } else {
            status = STATUS_INVALID_PARAMETER;
        }

    } else if (hdr[1] == GCL6_OP_MAP_PEER_BAR1) {
        ULONGLONG peerPa = hdr[2], sizeBytes = hdr[3], targetVa = hdr[4];
        ULONGLONG gpuVa = 0ULL;
        ULONG pages = 0U, bi, slot = GCL6_MAX_BUFS;

        if (targetVa != 0ULL) {
            BOOLEAN deferTlb = (hdr[5] & 1ULL) != 0ULL;
            if (peerPa != 0ULL) {
                dma_addr_t oldDma = 0;
                SIZE_T oldDmaLen = 0;
                ULONGLONG oldLen = 0ULL;
                ULONG existingSlot = GCL6_MAX_BUFS;
                BOOLEAN reuseDma = FALSE;
                dma_addr_t peerDma = 0;

                spin_lock(&ext->hw_lock);
                for (bi = 0; bi < GCL6_MAX_BUFS; bi++) {
                    if (ext->Bufs[bi].Used && ext->Bufs[bi].IsPeerAtVa && ext->Bufs[bi].Va == targetVa) {
                        existingSlot = bi;
                        if (ext->Bufs[bi].VramPa == peerPa && ext->Bufs[bi].PeerDmaLen == (SIZE_T)sizeBytes &&
                            ext->Bufs[bi].PeerDmaLen != 0U) {
                            reuseDma = TRUE;
                            peerDma = ext->Bufs[bi].PeerDma;
                        } else {
                            oldDma = ext->Bufs[bi].PeerDma;
                            oldDmaLen = ext->Bufs[bi].PeerDmaLen;
                            oldLen = ext->Bufs[bi].Len;
                        }
                        break;
                    }
                }
                spin_unlock(&ext->hw_lock);

                if (!reuseDma) {
                    peerDma = dma_map_resource(&ext->pdev->dev, (phys_addr_t)peerPa,
                                               (size_t)sizeBytes, DMA_BIDIRECTIONAL,
                                               DMA_ATTR_SKIP_CPU_SYNC);
                }
                if (!reuseDma && dma_mapping_error(&ext->pdev->dev, peerDma)) {
                    status = STATUS_INSUFFICIENT_RESOURCES;
                    rep[2] = 0ULL;
                    rep[3] = 0ULL;
                } else {
                    if (existingSlot < GCL6_MAX_BUFS && oldLen > sizeBytes) {
                        GclHwUnmapPeerAtVaEx(&ext->Hw, targetVa + sizeBytes, oldLen - sizeBytes, deferTlb);
                    }
                    status = GclHwMapPeerAtVaEx(&ext->Hw, targetVa, (ULONGLONG)peerDma, sizeBytes, deferTlb);
                    if (NT_SUCCESS(status)) {
                        spin_lock(&ext->hw_lock);
                        if (existingSlot < GCL6_MAX_BUFS) {
                            slot = existingSlot;
                        } else {
                            for (bi = 0; bi < GCL6_MAX_BUFS; bi++) {
                                if (!ext->Bufs[bi].Used) {
                                    slot = bi;
                                    break;
                                }
                            }
                        }
                        if (slot < GCL6_MAX_BUFS) {
                            ext->Bufs[slot].Used = TRUE;
                            ext->Bufs[slot].IsPeerAtVa = TRUE;
                            ext->Bufs[slot].MappedInGpu = TRUE;
                            ext->Bufs[slot].Owner = filp;
                            ext->Bufs[slot].Va = targetVa;
                            ext->Bufs[slot].Len = sizeBytes;
                            ext->Bufs[slot].VramPa = peerPa;
                            ext->Bufs[slot].PeerDma = peerDma;
                            ext->Bufs[slot].PeerDmaLen = (SIZE_T)sizeBytes;
                        }
                        spin_unlock(&ext->hw_lock);
                        if (slot < GCL6_MAX_BUFS) {
                            if (!reuseDma && oldDmaLen)
                                dma_unmap_resource(&ext->pdev->dev, oldDma, oldDmaLen,
                                                   DMA_BIDIRECTIONAL, DMA_ATTR_SKIP_CPU_SYNC);
                            rep[2] = targetVa;
                            rep[3] = 0ULL;
                        } else {
                            GclHwUnmapPeerAtVaEx(&ext->Hw, targetVa, sizeBytes, deferTlb);
                            if (!reuseDma)
                                dma_unmap_resource(&ext->pdev->dev, peerDma, (size_t)sizeBytes,
                                                   DMA_BIDIRECTIONAL, DMA_ATTR_SKIP_CPU_SYNC);
                            status = STATUS_INSUFFICIENT_RESOURCES;
                            rep[2] = 0ULL;
                            rep[3] = 0ULL;
                        }
                    } else {
                        if (!reuseDma)
                            dma_unmap_resource(&ext->pdev->dev, peerDma, (size_t)sizeBytes,
                                               DMA_BIDIRECTIONAL, DMA_ATTR_SKIP_CPU_SYNC);
                        rep[2] = 0ULL;
                        rep[3] = 0ULL;
                    }
                }
            } else {
                dma_addr_t oldDma = 0;
                SIZE_T oldDmaLen = 0;
                GclHwUnmapPeerAtVaEx(&ext->Hw, targetVa, sizeBytes, deferTlb);
                spin_lock(&ext->hw_lock);
                for (bi = 0; bi < GCL6_MAX_BUFS; bi++) {
                    if (ext->Bufs[bi].Used && ext->Bufs[bi].IsPeerAtVa && ext->Bufs[bi].Va == targetVa) {
                        oldDma = ext->Bufs[bi].PeerDma;
                        oldDmaLen = ext->Bufs[bi].PeerDmaLen;
                        memset(&ext->Bufs[bi], 0, sizeof(GCL6_BUF));
                        break;
                    }
                }
                spin_unlock(&ext->hw_lock);
                if (oldDmaLen)
                    dma_unmap_resource(&ext->pdev->dev, oldDma, oldDmaLen,
                                       DMA_BIDIRECTIONAL, DMA_ATTR_SKIP_CPU_SYNC);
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
            dma_addr_t peerDma = dma_map_resource(&ext->pdev->dev, (phys_addr_t)peerPa,
                                                  (size_t)sizeBytes, DMA_BIDIRECTIONAL,
                                                  DMA_ATTR_SKIP_CPU_SYNC);
            if (dma_mapping_error(&ext->pdev->dev, peerDma)) {
                status = STATUS_INSUFFICIENT_RESOURCES;
            } else {
                status = GclHwMapPeerBar1(&ext->Hw, (ULONGLONG)peerDma, sizeBytes, &gpuVa, &pages);
                if (NT_SUCCESS(status)) {
                    spin_lock(&ext->hw_lock);
                    for (bi = 0; bi < GCL6_MAX_BUFS; bi++) {
                        if (!ext->Bufs[bi].Used) {
                            ext->Bufs[bi].Used = TRUE;
                            ext->Bufs[bi].IsPeerBar1 = TRUE;
                            ext->Bufs[bi].MappedInGpu = TRUE;
                            ext->Bufs[bi].Owner = filp;
                            ext->Bufs[bi].Va = gpuVa;
                            ext->Bufs[bi].Len = (ULONGLONG)pages * 4096ULL;
                            ext->Bufs[bi].VramPa = peerPa;
                            ext->Bufs[bi].PeerDma = peerDma;
                            ext->Bufs[bi].PeerDmaLen = (SIZE_T)sizeBytes;
                            ext->Bufs[bi].VramPages = pages;
                            slot = bi;
                            break;
                        }
                    }
                    spin_unlock(&ext->hw_lock);
                    if (slot < GCL6_MAX_BUFS) {
                        rep[2] = gpuVa;
                        rep[3] = (ULONGLONG)(slot + 1U);
                    } else {
                        GclHwUnmapPeerBar1(&ext->Hw, gpuVa, pages);
                        dma_unmap_resource(&ext->pdev->dev, peerDma, (size_t)sizeBytes,
                                           DMA_BIDIRECTIONAL, DMA_ATTR_SKIP_CPU_SYNC);
                        status = STATUS_INSUFFICIENT_RESOURCES;
                    }
                } else {
                    dma_unmap_resource(&ext->pdev->dev, peerDma, (size_t)sizeBytes,
                                       DMA_BIDIRECTIONAL, DMA_ATTR_SKIP_CPU_SYNC);
                }
            }
        }

    } else if (hdr[1] == GCL6_OP_UNMAP_PEER_BAR1) {
        ULONGLONG bid = hdr[2], va = 0ULL;
        ULONG pages = 0U;
        dma_addr_t oldDma = 0;
        SIZE_T oldDmaLen = 0;
        if (bid >= 1ULL && bid <= GCL6_MAX_BUFS) {
            spin_lock(&ext->hw_lock);
            if (ext->Bufs[bid - 1ULL].Used && ext->Bufs[bid - 1ULL].IsPeerBar1) {
                va = ext->Bufs[bid - 1ULL].Va;
                pages = ext->Bufs[bid - 1ULL].VramPages;
                oldDma = ext->Bufs[bid - 1ULL].PeerDma;
                oldDmaLen = ext->Bufs[bid - 1ULL].PeerDmaLen;
                memset(&ext->Bufs[bid - 1ULL], 0, sizeof(GCL6_BUF));
            }
            spin_unlock(&ext->hw_lock);
            if (va && pages) {
                GclHwUnmapPeerBar1(&ext->Hw, va, pages);
                if (oldDmaLen)
                    dma_unmap_resource(&ext->pdev->dev, oldDma, oldDmaLen,
                                       DMA_BIDIRECTIONAL, DMA_ATTR_SKIP_CPU_SYNC);
                rep[2] = 1ULL;
            }
        } else {
            status = STATUS_INVALID_PARAMETER;
        }

    } else if (hdr[1] == GCL6_OP_UNLOAD) {
        ULONG id = (ULONG)hdr[2];
        PUCHAR old = NULL;
        if (!id || id > GCL6_MAX_PROGS || id != hdr[2] ||
            !ext->Progs[id - 1U].Used || ext->Progs[id - 1U].Owner != filp) {
            status = STATUS_INVALID_PARAMETER;
        } else if (NT_SUCCESS(status = GclHwWaitPending(&ext->Hw))) {
            ULONG i;
            old = ext->Progs[id - 1U].Code;
            memset(&ext->Progs[id - 1U], 0, sizeof(ext->Progs[0]));
            if (ext->Hw.LastCodePtr == old) {
                ext->Hw.LastCodePtr = NULL;
                ext->Hw.LastCodeBytes = 0U;
                ext->Hw.Qmd0Init = FALSE;
                ext->Hw.PushInit = FALSE;
            }
            kvfree(old);
            if (!ext->Hw.GraphArenaUsed) {
                for (i = 0; i < GCL6_MAX_PROGS && !ext->Progs[i].Used; ++i) {}
                if (i == GCL6_MAX_PROGS)
                    GclHwArenaReset(&ext->Hw);
            }
            rep[2] = 0ULL;
        }

    } else if (hdr[1] == GCL6_OP_UNLOAD_BATCH) {
        ULONG putLen = req.put_bytes;
        ULONG count = putLen / (ULONG)sizeof(ULONGLONG);
        if (req.put_ptr && (putLen % (ULONG)sizeof(ULONGLONG)) == 0U &&
            count >= 1U && count <= 1024U) {
            ULONGLONG *ids = kmalloc(putLen, GFP_KERNEL);
            if (!ids) {
                status = STATUS_INSUFFICIENT_RESOURCES;
            } else {
                if (copy_from_user(ids, (const void __user *)(uintptr_t)req.put_ptr, putLen)) {
                    status = STATUS_ACCESS_VIOLATION;
                } else {
                    status = GclHwWaitPending(&ext->Hw);
                }
                if (NT_SUCCESS(status)) {
                    ULONG k, i, unloaded = 0U;
                    for (k = 0U; k < count; k++) {
                        ULONGLONG rawId = ids[k];
                        ULONG id = (ULONG)rawId;
                        PUCHAR old = NULL;
                        if (id >= 1U && id <= GCL6_MAX_PROGS && (ULONGLONG)id == rawId) {
                            spin_lock(&ext->hw_lock);
                            if (ext->Progs[id - 1U].Used && ext->Progs[id - 1U].Owner == filp) {
                                old = ext->Progs[id - 1U].Code;
                                memset(&ext->Progs[id - 1U], 0, sizeof(ext->Progs[0]));
                                if (ext->Hw.LastCodePtr == old) {
                                    ext->Hw.LastCodePtr = NULL;
                                    ext->Hw.LastCodeBytes = 0U;
                                    ext->Hw.Qmd0Init = FALSE;
                                    ext->Hw.PushInit = FALSE;
                                }
                                unloaded++;
                            }
                            spin_unlock(&ext->hw_lock);
                            if (old)
                                kvfree(old);
                        }
                    }
                    if (unloaded > 0U && !ext->Hw.GraphArenaUsed) {
                        BOOLEAN anyUsed = FALSE;
                        spin_lock(&ext->hw_lock);
                        for (i = 0U; i < GCL6_MAX_PROGS; ++i) {
                            if (ext->Progs[i].Used) {
                                anyUsed = TRUE;
                                break;
                            }
                        }
                        spin_unlock(&ext->hw_lock);
                        if (!anyUsed)
                            GclHwArenaReset(&ext->Hw);
                    }
                    rep[2] = (ULONGLONG)unloaded;
                }
                kfree(ids);
            }
        } else {
            status = STATUS_INVALID_PARAMETER;
        }

    } else if (hdr[1] == GCL6_OP_SET_CB3 && req.put_ptr && req.put_bytes > 0 && req.put_bytes <= GCL_CB3_MAX_BYTES) {
        if (copy_from_user(ext->Cb3, (const void __user *)(uintptr_t)req.put_ptr, req.put_bytes)) {
            status = STATUS_ACCESS_VIOLATION;
        } else {
            ext->HasCb3 = TRUE;
            status = GclHwSetConstBuf(&ext->Hw, 3U, ext->Cb3, req.put_bytes);
            rep[2] = NT_SUCCESS(status) ? req.put_bytes : 0ULL;
        }

    } else if (hdr[1] == GCL6_OP_SET_CB4 && req.put_ptr && req.put_bytes > 0 && req.put_bytes <= GCL_CB4_MAX_BYTES) {
        if (copy_from_user(ext->Cb4, (const void __user *)(uintptr_t)req.put_ptr, req.put_bytes)) {
            status = STATUS_ACCESS_VIOLATION;
        } else {
            ext->HasCb4 = TRUE;
            status = GclHwSetConstBuf(&ext->Hw, 4U, ext->Cb4, req.put_bytes);
            rep[2] = NT_SUCCESS(status) ? req.put_bytes : 0ULL;
        }

    } else if ((hdr[1] == GCL6_OP_GRAPH_BUILD || hdr[1] == GCL6_OP_GRAPH_UPDATE) && req.put_ptr) {
        BOOLEAN isUpd = (hdr[1] == GCL6_OP_GRAPH_UPDATE);
        ULONG inHandle = isUpd ? (ULONG)hdr[2] : 0U;
        ULONG count = isUpd ? (ULONG)hdr[3] : (ULONG)hdr[2];
        if (count < 2U || count > 2048U || req.put_bytes < (ULONGLONG)count * sizeof(GCL6_LAUNCH_EX)) {
            status = STATUS_INVALID_PARAMETER;
        } else {
            GCL6_LAUNCH_EX *items = kvcalloc(count, sizeof(GCL6_LAUNCH_EX), GFP_KERNEL);
            GCL_BATCH_META *metas = kvcalloc(count, sizeof(GCL_BATCH_META), GFP_KERNEL);
            if (!items || !metas) {
                status = STATUS_INSUFFICIENT_RESOURCES;
            } else if (copy_from_user(items, (const void __user *)(uintptr_t)req.put_ptr,
                                      (SIZE_T)count * sizeof(GCL6_LAUNCH_EX))) {
                status = STATUS_ACCESS_VIOLATION;
            } else {
                ULONG k, handle = 0U;
                spin_lock(&ext->hw_lock);
                for (k = 0; k < count; k++) {
                    ULONG pid = items[k].prog_id;
                    if (pid == 0xFFFFU || pid == 0xFFFEU) {
                        spin_unlock(&ext->hw_lock);
                        status = GclHwEnsureCopyCode(&ext->Hw);
                        spin_lock(&ext->hw_lock);
                        if (!NT_SUCCESS(status)) break;
                        items[k].regs = (pid == 0xFFFEU) ? GclHwCopy2DRegs() : GclHwCopyRegs();
                        memset(&metas[k], 0, sizeof(metas[k]));
                        metas[k].CodeVa = (pid == 0xFFFEU) ? GCL_COPY2D_EXT_VA : GCL_COPY_EXT_VA;
                        continue;
                    }
                    if (pid == 0U || pid > GCL6_MAX_PROGS ||
                        !ext->Progs[pid - 1U].Used || !ext->Progs[pid - 1U].CodeVa) {
                        status = STATUS_INVALID_PARAMETER;
                        break;
                    }
                    memset(&metas[k], 0, sizeof(metas[k]));
                    metas[k].CodeVa    = ext->Progs[pid - 1U].CodeVa;
                    metas[k].CodeBytes = ext->Progs[pid - 1U].TextLen;
                    metas[k].Cb2Va     = ext->Progs[pid - 1U].Cb2Va;
                    metas[k].Cb2Bytes  = ext->Progs[pid - 1U].C2Len;
                    metas[k].Cb3Va     = ext->Progs[pid - 1U].Cb3Va;
                    metas[k].Cb3Bytes  = ext->Progs[pid - 1U].Cb3Bytes;
                    metas[k].Cb4Va     = ext->Progs[pid - 1U].Cb4Va;
                    metas[k].Cb4Bytes  = ext->Progs[pid - 1U].Cb4Bytes;
                }
                spin_unlock(&ext->hw_lock);

                if (NT_SUCCESS(status)) {
                    if (isUpd) {
                        status = GclHwGraphUpdate(&ext->Hw, inHandle, items, metas, count);
                        if (NT_SUCCESS(status)) {
                            rep[2] = 1ULL;
                            if (inHandle >= 1U && inHandle <= GCL_MAX_GRAPHS &&
                                !ext->Hw.Graphs[inHandle - 1U].IsDag) {
                                rep[6] = ext->Hw.Graphs[inHandle - 1U].StartQmdVa;
                                rep[7] = 0ULL;
                            }
                        }
                    } else {
                        status = GclHwGraphBuild(&ext->Hw, items, metas, count, &handle);
                        if (NT_SUCCESS(status)) {
                            if (handle >= 1U && handle <= GCL_MAX_GRAPHS) {
                                GCL_PREBUILT_GRAPH *bg = &ext->Hw.Graphs[handle - 1U];
                                ext->GraphOwners[handle - 1U] = filp;
                                rep[3] = ext->Hw.GraphArenaUsed;
                                rep[4] = bg->ArenaOff;
                                rep[5] = bg->ArenaBytes;
                                if (!bg->IsDag) {
                                    rep[6] = bg->StartQmdVa;
                                    rep[7] = 0ULL;
                                } else if (bg->PushVa != 0ULL && bg->PushWords > 0U &&
                                           (bg->LmemPatchOff == 0U ||
                                            (bg->BuiltLocalMemVa == ext->Hw.LocalMemVa &&
                                             bg->BuiltLocalMemPerTpc == ext->Hw.LocalMemPerTpc)) &&
                                           bg->BuiltTexGen == ext->Hw.TexPoolGen) {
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
                            rep[4] = ext->Hw.GraphBuildDiag[0];
                            rep[5] = ext->Hw.GraphBuildDiag[1];
                            rep[6] = ext->Hw.GraphBuildDiag[2];
                            rep[7] = ext->Hw.GraphBuildDiag[3];
                            status = STATUS_SUCCESS;
                        }
                    }
                }
            }
            kvfree(metas);
            kvfree(items);
        }

    } else if (hdr[1] == GCL6_OP_GRAPH_DESTROY) {
        ULONG gh = (ULONG)hdr[2];
        if (!gh || gh > GCL_MAX_GRAPHS || gh != hdr[2] || ext->GraphOwners[gh - 1U] != filp) {
            status = STATUS_INVALID_PARAMETER;
        } else {
            status = GclHwGraphDestroy(&ext->Hw, gh);
            if (NT_SUCCESS(status)) {
                ext->GraphOwners[gh - 1U] = NULL;
                rep[2] = 1ULL;
            }
        }

    } else if (hdr[1] == GCL6_OP_VMM_RESERVE_VA) {
        ULONGLONG gpuVa = 0ULL;
        ULONG pages = 0U, bi, slot = GCL6_MAX_BUFS;
        status = GclHwVmmReserveVa(&ext->Hw, hdr[2], &gpuVa, &pages);
        if (NT_SUCCESS(status)) {
            spin_lock(&ext->hw_lock);
            for (bi = 0; bi < GCL6_MAX_BUFS; bi++) {
                if (!ext->Bufs[bi].Used) {
                    ext->Bufs[bi].Used = TRUE;
                    ext->Bufs[bi].IsVram = TRUE;
                    ext->Bufs[bi].IsGpuVram = TRUE;
                    ext->Bufs[bi].IsVmm = TRUE;
                    ext->Bufs[bi].MappedInGpu = TRUE;
                    ext->Bufs[bi].Owner = filp;
                    ext->Bufs[bi].Va = gpuVa;
                    ext->Bufs[bi].Len = (ULONGLONG)pages * 4096ULL;
                    ext->Bufs[bi].VramPa = 0ULL;
                    ext->Bufs[bi].VramPages = pages;
                    slot = bi;
                    break;
                }
            }
            spin_unlock(&ext->hw_lock);
            if (slot < GCL6_MAX_BUFS) {
                rep[2] = gpuVa;
                rep[3] = (ULONGLONG)(slot + 1U);
            } else {
                GclHwVmmFreeVa(&ext->Hw, gpuVa, pages);
                status = STATUS_INSUFFICIENT_RESOURCES;
            }
        }

    } else if (hdr[1] == GCL6_OP_VMM_FREE_VA) {
        ULONG bi, pages = 0U;
        ULONGLONG va = 0ULL;
        spin_lock(&ext->hw_lock);
        for (bi = 0; bi < GCL6_MAX_BUFS; bi++) {
            if (ext->Bufs[bi].Used && ext->Bufs[bi].IsVmm && ext->Bufs[bi].Va == hdr[2]) {
                va = ext->Bufs[bi].Va;
                pages = ext->Bufs[bi].VramPages;
                memset(&ext->Bufs[bi], 0, sizeof(ext->Bufs[bi]));
                break;
            }
        }
        spin_unlock(&ext->hw_lock);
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
            spin_lock(&ext->hw_lock);
            for (pi = 0; pi < GCL6_MAX_VMM_PHYS; pi++) {
                if (!ext->VmmPhys[pi].Used) {
                    ext->VmmPhys[pi].Used = TRUE;
                    ext->VmmPhys[pi].Owner = filp;
                    ext->VmmPhys[pi].PhysPa = physPa;
                    ext->VmmPhys[pi].Pages = pages;
                    slot = pi;
                    break;
                }
            }
            spin_unlock(&ext->hw_lock);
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
        if (hdr[2] >= 1ULL && hdr[2] <= GCL6_MAX_VMM_PHYS) {
            spin_lock(&ext->hw_lock);
            if (ext->VmmPhys[hdr[2] - 1ULL].Used) {
                physPa = ext->VmmPhys[hdr[2] - 1ULL].PhysPa;
                pages = ext->VmmPhys[hdr[2] - 1ULL].Pages;
                memset(&ext->VmmPhys[hdr[2] - 1ULL], 0, sizeof(GCL6_VMM_PHYS));
            }
            spin_unlock(&ext->hw_lock);
            if (pages) {
                GclHwVmmFreePhys(&ext->Hw, physPa, pages);
                rep[2] = 1ULL;
            }
        } else {
            status = STATUS_INVALID_PARAMETER;
        }

    } else if (hdr[1] == GCL6_OP_VMM_MAP) {
        ULONG pages = (ULONG)((hdr[4] + 4095ULL) / 4096ULL);
        status = GclHwVmmMap(&ext->Hw, hdr[2], hdr[3], pages);
        rep[2] = NT_SUCCESS(status) ? 1ULL : 0ULL;

    } else if (hdr[1] == GCL6_OP_VMM_UNMAP) {
        ULONG pages = (ULONG)((hdr[3] + 4095ULL) / 4096ULL);
        NTSTATUS wst = GclHwWaitPending(&ext->Hw);
        if (!NT_SUCCESS(wst)) {
            status = wst;
            rep[2] = 0ULL;
        } else {
            GclHwVmmUnmap(&ext->Hw, hdr[2], pages);
            rep[2] = 1ULL;
        }

    } else if (hdr[1] == GCL6_OP_GRAPH_EXEC) {
        ULONG handle = (ULONG)hdr[2];
        status = GclHwGraphExec(&ext->Hw, handle);
        rep[2] = NT_SUCCESS(status) ? 0ULL : (ULONGLONG)(ULONG)status;
        rep[3] = NT_SUCCESS(status) ? (ULONGLONG)ext->Hw.PendingTag : 0ULL;

    } else if (hdr[1] == GCL6_OP_PIN_USER) {
        ULONGLONG uaddr = hdr[2], len = hdr[3];
        if (uaddr && len >= 4096ULL && len <= (64ULL << 20)) {
            PMDL mdl = IoAllocateMdl((PVOID)(ULONG_PTR)uaddr, (ULONG)len, FALSE, FALSE, NULL);
            if (!mdl) {
                status = STATUS_INSUFFICIENT_RESOURCES;
            } else {
                status = gcl_pal_lock_mdl(ext->Hw.DmaEnabler, mdl, IoModifyAccess);
                if (NT_SUCCESS(status)) {
                    Gcl6UnpinUser(ext);
                    ext->PinMdl = mdl;
                    ext->PinOwner = filp;
                    ext->PinUaddr = uaddr;
                    ext->PinLen = len;
                    rep[2] = GCL6_PIN_VA;
                } else {
                    IoFreeMdl(mdl);
                }
            }
        } else {
            status = STATUS_INVALID_PARAMETER;
        }

    } else if (hdr[1] == GCL6_OP_UNPIN_USER) {
        Gcl6UnpinUser(ext);
        rep[2] = 0ULL;

    } else if (hdr[1] == GCL6_OP_PIN_UVA) {
        ULONGLONG uaddr = hdr[2];
        BOOLEAN cachedPin = ((hdr[3] & (1ULL << 63)) != 0ULL);
        ULONGLONG len = hdr[3] & ~(1ULL << 63);
        ULONGLONG base = uaddr & ~(ULONGLONG)(GCL_PG - 1ULL);
        ULONGLONG pageOff = uaddr - base;
        ULONGLONG totalBytes = (pageOff + len + GCL_PG - 1ULL) & ~(ULONGLONG)(GCL_PG - 1ULL);
        ULONGLONG totalPages = totalBytes / GCL_PG;
        ULONG slot = GCL6_MAX_UVA_PINS, k;

        for (k = 0; k < GCL6_MAX_UVA_PINS; k++) {
            if (!ext->UvaPins[k].Used) { slot = k; break; }
        }
        if (!uaddr || !len || !ext->Hw.HwReady || slot >= GCL6_MAX_UVA_PINS ||
            totalBytes > ((ULONGLONG)GCL6_MAX_UVA_MDLS * GCL6_UVA_CHUNK_BYTES)) {
            status = STATUS_INVALID_PARAMETER;
        } else {
            GCL6_UVA_PIN *p = &ext->UvaPins[slot];
            ULONGLONG mapped = 0;
            NTSTATUS pinSt = STATUS_SUCCESS;
            BOOLEAN isWritable = cachedPin ? FALSE : TRUE;
            memset(p, 0, sizeof(*p));
            while (mapped < totalBytes && p->MdlCount < GCL6_MAX_UVA_MDLS) {
                ULONGLONG rem = totalBytes - mapped;
                ULONG chunk = (ULONG)(rem > GCL6_UVA_CHUNK_BYTES ? GCL6_UVA_CHUNK_BYTES : rem);
                PMDL mdl = IoAllocateMdl((PVOID)(ULONG_PTR)(base + mapped), chunk, FALSE, FALSE, NULL);
                if (!mdl) { pinSt = STATUS_INSUFFICIENT_RESOURCES; break; }
                if (cachedPin) {
                    pinSt = gcl_pal_lock_mdl(ext->Hw.DmaEnabler, mdl, IoReadAccess);
                } else {
                    pinSt = gcl_pal_lock_mdl(ext->Hw.DmaEnabler, mdl, IoModifyAccess);
                    if (!NT_SUCCESS(pinSt)) {
                        isWritable = FALSE;
                        pinSt = gcl_pal_lock_mdl(ext->Hw.DmaEnabler, mdl, IoReadAccess);
                    }
                }
                if (!NT_SUCCESS(pinSt)) {
                    IoFreeMdl(mdl);
                    break;
                }
                p->Mdls[p->MdlCount++] = mdl;
                mapped += chunk;
            }
            if (NT_SUCCESS(pinSt) && mapped == totalBytes) {
                ULONGLONG gpuVa = 0;
                pinSt = GclHwMapBigSys(&ext->Hw, p->Mdls, p->MdlCount, (ULONG)totalPages,
                                       (cachedPin && !isWritable), &gpuVa);
                if (NT_SUCCESS(pinSt)) {
                    p->Used = TRUE;
                    p->Owner = filp;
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
                memset(p, 0, sizeof(*p));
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
            for (k = 0; k < GCL6_MAX_UVA_PINS; k++) {
                if (ext->UvaPins[k].Used && gpuVa >= ext->UvaPins[k].GpuVaBase &&
                    gpuVa < ext->UvaPins[k].GpuVaBase + ext->UvaPins[k].PageCount * GCL_PG) {
                    Gcl6FreeUvaPin(ext, k, FALSE);
                    break;
                }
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
            rep[3] = 0ULL;
            rep[4] = 0ULL;
            rep[5] = ext->Hw.Bar1Pa;
            rep[6] = (ULONGLONG)(ext->Hw.Bar1Len ? ext->Hw.Bar1Len : ext->Bar1Len);
            rep[7] = (ULONGLONG)ext->Hw.PciBdf;
        }

    } else if (hdr[1] == GCL6_OP_READ_BOOT0) {
        UINT32 boot0 = ext->Bar0 ? READ_REGISTER_ULONG((volatile ULONG *)ext->Bar0) : 0U;
        GCL_RS_GPU_TOPO_INPUT topoIn;
        GCL_RS_GPU_TOPO topoOut;
        memset(&topoIn, 0, sizeof(topoIn));
        memset(&topoOut, 0, sizeof(topoOut));
        topoIn.boot0 = boot0;
        topoIn.bar0_len = (ULONGLONG)ext->Bar0Len;
        if (ext->Bar0 && ext->Bar0Len >= 0x100000U) {
            UINT32 fuseBase = gcl_rs_gpu_topo_fuse_base(boot0, (ULONGLONG)ext->Bar0Len);
            UINT32 numGpcs, g;
            topoIn.num_gpcs_reg = READ_REGISTER_ULONG((volatile ULONG *)(ext->Bar0 + 0x022430U));
            topoIn.tpc_per_gpc_reg = READ_REGISTER_ULONG((volatile ULONG *)(ext->Bar0 + 0x022434U));
            topoIn.num_fbps_reg = READ_REGISTER_ULONG((volatile ULONG *)(ext->Bar0 + 0x022438U));
            topoIn.ltc_per_fbp_reg = READ_REGISTER_ULONG((volatile ULONG *)(ext->Bar0 + 0x022450U));
            topoIn.gpc_disable_mask = READ_REGISTER_ULONG((volatile ULONG *)(ext->Bar0 + fuseBase + 0x1cU));
            topoIn.fbp_disable_mask = READ_REGISTER_ULONG((volatile ULONG *)(ext->Bar0 + fuseBase + 0x14U));
            numGpcs = topoIn.num_gpcs_reg & 0x1FU;
            if (numGpcs > 0U && numGpcs <= 16U) {
                for (g = 0; g < numGpcs; g++) {
                    if (topoIn.gpc_disable_mask & (1U << g)) continue;
                    topoIn.tpc_disable_masks[g] = READ_REGISTER_ULONG((volatile ULONG *)(ext->Bar0 + fuseBase + 0x38U + g * 4U));
                }
            }
            gcl_rs_decode_gpu_topo(&topoIn, &topoOut);
        }
        rep[2] = (ULONGLONG)boot0;
        rep[3] = (ULONGLONG)ext->Hw.BoardId;
        rep[4] = (ULONGLONG)topoOut.sm_count;
        rep[5] = topoOut.l2_bytes;
        rep[6] = (ULONGLONG)topoOut.bus_bits;
        rep[7] = topoOut.packed_counts;

    } else if (hdr[1] == GCL6_OP_HW_BOOT) {
        NTSTATUS bst = GclHwWaitReady(&ext->Hw, 25000U);
        rep[2] = ext->Hw.HwReady ? 1ULL : 0ULL;
        rep[3] = ((ULONGLONG)ext->Hw.BootStage << 32) | (ULONGLONG)(UINT32)(LONG)ext->Hw.LastRc;
        rep[4] = ext->Hw.HwReady ? ext->Hw.Runlist
            : ((ULONGLONG)ext->Hw.Rpc[0] | ((ULONGLONG)ext->Hw.Rpc[23] << 32));
        rep[5] = ext->Hw.HwReady ? (ULONGLONG)(LONG)bst
            : ((ULONGLONG)ext->Hw.Rpc[2] | ((ULONGLONG)ext->Hw.Rpc[3] << 32));
        rep[6] = ((ULONGLONG)ext->Hw.VmWords[33] | ((ULONGLONG)ext->Hw.VmWords[34] << 32));
        rep[7] = ((ULONGLONG)(ext->Hw.GrBacked | (ext->Hw.GrFreed << 4) | (ext->Hw.GrEnabled << 8)) |
                  ((ULONGLONG)ext->Hw.VmWords[37] << 32));

    } else if (hdr[1] == GCL6_OP_MEDIA_SUBMIT && req.put_ptr &&
               req.put_bytes >= 4U && req.put_bytes <= 2048U && (req.put_bytes & 3U) == 0U) {
        ULONG *words = kmalloc(req.put_bytes, GFP_KERNEL);
        ULONG wc = (ULONG)(req.put_bytes >> 2);
        ULONG mTag = 0U;
        if (!words) {
            status = STATUS_INSUFFICIENT_RESOURCES;
        } else if (copy_from_user(words, (const void __user *)(uintptr_t)req.put_ptr, req.put_bytes)) {
            status = STATUS_ACCESS_VIOLATION;
        } else {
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
        kfree(words);

    } else if (hdr[1] == GCL6_OP_MEDIA_PING) {
        ULONG mTag = 0U, mDb = 0U;
        status = GclHwMediaPing(&ext->Hw, hdr[2] != 0ULL, &mTag, &mDb);
        rep[2] = NT_SUCCESS(status) ? 1ULL : 0ULL;
        rep[3] = ((ULONGLONG)mDb << 32) | (ULONGLONG)mTag;

    } else if (hdr[1] == GCL6_OP_TEX_SET && req.put_ptr && req.put_bytes >= 64U) {
        UCHAR tmpTex[64];
        if (copy_from_user(tmpTex, (const void __user *)(uintptr_t)req.put_ptr, 64)) {
            status = STATUS_ACCESS_VIOLATION;
        } else {
            status = GclHwSetTexEntry(&ext->Hw, (ULONG)hdr[2], (ULONG)hdr[3], tmpTex, tmpTex + 32);
            rep[2] = NT_SUCCESS(status) ? 1ULL : 0ULL;
        }

    } else if (hdr[1] == GCL6_OP_RESET_CHANNEL) {
        status = GclHwResetChannel(&ext->Hw);
        rep[2] = NT_SUCCESS(status) ? 1ULL : 0ULL;

    } else if (hdr[1] == GCL6_OP_IPC_EXPORT && hdr[2] >= 1ULL && hdr[2] <= GCL6_MAX_BUFS) {
        spin_lock(&ext->hw_lock);
        {
            GCL6_BUF *b = &ext->Bufs[hdr[2] - 1ULL];
            if (b->Used && b->IsGpuVram && b->Va && b->VramPages) {
                ULONG slot = b->IpcSlot;
                if (slot >= 1U && slot <= GCL6_MAX_IPC && ext->IpcTable[slot - 1U].Used) {
                    GCL6_IPC_ENTRY *ie = &ext->IpcTable[slot - 1U];
                    rep[2] = ie->Token; rep[3] = ie->Va; rep[4] = ie->Len; rep[5] = ie->VramPa;
                    status = STATUS_SUCCESS;
                } else {
                    ULONG s;
                    status = STATUS_INSUFFICIENT_RESOURCES;
                    for (s = 0U; s < GCL6_MAX_IPC; s++) {
                        if (!ext->IpcTable[s].Used) {
                            GCL6_IPC_ENTRY *ie = &ext->IpcTable[s];
                            ext->NextIpcToken++;
                            ie->Used = TRUE;
                            ie->OwnerFreed = FALSE;
                            ie->Token = (0x47434C49ULL << 32) | (ext->NextIpcToken & 0xffffffffULL);
                            ie->Va = b->Va;
                            ie->Len = b->Len;
                            ie->VramPa = b->VramPa;
                            ie->VramPages = b->VramPages;
                            ie->RefCount = 0U;
                            b->IpcSlot = s + 1U;
                            rep[2] = ie->Token; rep[3] = ie->Va; rep[4] = ie->Len; rep[5] = ie->VramPa;
                            status = STATUS_SUCCESS;
                            break;
                        }
                    }
                }
            } else {
                status = STATUS_INVALID_PARAMETER;
            }
        }
        spin_unlock(&ext->hw_lock);

    } else if (hdr[1] == GCL6_OP_IPC_IMPORT && hdr[2] != 0ULL) {
        spin_lock(&ext->hw_lock);
        {
            ULONG s, bidx;
            status = STATUS_NOT_FOUND;
            for (s = 0U; s < GCL6_MAX_IPC; s++) {
                GCL6_IPC_ENTRY *ie = &ext->IpcTable[s];
                if (ie->Used && ie->Token == hdr[2]) {
                    status = STATUS_INSUFFICIENT_RESOURCES;
                    for (bidx = 0U; bidx < GCL6_MAX_BUFS; bidx++) {
                        if (!ext->Bufs[bidx].Used) {
                            GCL6_BUF *nb = &ext->Bufs[bidx];
                            memset(nb, 0, sizeof(*nb));
                            nb->Used = TRUE;
                            nb->IsVram = TRUE;
                            nb->IsGpuVram = TRUE;
                            nb->MappedInGpu = TRUE;
                            nb->IsIpcImport = TRUE;
                            nb->IpcSlot = s + 1U;
                            nb->Owner = filp;
                            nb->Va = ie->Va;
                            nb->Len = ie->Len;
                            nb->VramPa = ie->VramPa;
                            nb->VramPages = ie->VramPages;
                            ie->RefCount++;
                            rep[2] = (ULONGLONG)(bidx + 1U);
                            rep[3] = ie->Va;
                            rep[4] = ie->Len;
                            rep[5] = ie->VramPa;
                            status = STATUS_SUCCESS;
                            break;
                        }
                    }
                    break;
                }
            }
        }
        spin_unlock(&ext->hw_lock);

    } else if (hdr[1] == GCL6_OP_IPC_CLOSE && hdr[2] >= 1ULL && hdr[2] <= GCL6_MAX_BUFS) {
        BOOLEAN doFree = FALSE;
        ULONGLONG fVa = 0, fPa = 0;
        ULONG fPg = 0;
        spin_lock(&ext->hw_lock);
        {
            GCL6_BUF *b = &ext->Bufs[hdr[2] - 1ULL];
            if (b->Used && b->IsIpcImport) {
                ULONG islot = b->IpcSlot;
                if (islot >= 1U && islot <= GCL6_MAX_IPC) {
                    GCL6_IPC_ENTRY *ie = &ext->IpcTable[islot - 1U];
                    if (ie->Used) {
                        if (ie->RefCount > 0U) ie->RefCount--;
                        if (ie->OwnerFreed && ie->RefCount == 0U) {
                            fVa = ie->Va; fPa = ie->VramPa; fPg = ie->VramPages;
                            memset(ie, 0, sizeof(*ie));
                            doFree = TRUE;
                        }
                    }
                }
                memset(b, 0, sizeof(*b));
                rep[2] = 1ULL;
                status = STATUS_SUCCESS;
            } else {
                status = STATUS_INVALID_PARAMETER;
            }
        }
        spin_unlock(&ext->hw_lock);
        if (doFree && fVa && fPg)
            GclHwFreeVram(&ext->Hw, fVa, fPa, fPg);

    } else if (hdr[1] == GCL6_OP_TELEMETRY) {
        GclHwReadTelemetry(&ext->Hw, &rep[2]);

    } else if (hdr[1] == GCL6_OP_RM_CONTROL) {
        ULONG rmCmd = (ULONG)hdr[2], rmBytes = (ULONG)hdr[3];
        if (rmBytes > GCL6_RM_MAX_PARAMS || (rmBytes > 0U && (!req.put_ptr || req.put_bytes < rmBytes))) {
            status = STATUS_INVALID_PARAMETER;
        } else {
            PUCHAR kbuf = NULL;
            if (rmBytes > 0U) {
                kbuf = kvzalloc(rmBytes, GFP_KERNEL);
                if (!kbuf)
                    status = STATUS_INSUFFICIENT_RESOURCES;
                else if (copy_from_user(kbuf, (const void __user *)(uintptr_t)req.put_ptr, rmBytes))
                    status = STATUS_ACCESS_VIOLATION;
            }
            if (NT_SUCCESS(status)) {
                ULONG nvSt = 0U, outLen = 0U;
                NTSTATUS rSt = GclHwRmControl(&ext->Hw, rmCmd, kbuf, rmBytes, &nvSt, &outLen);
                if (NT_SUCCESS(rSt) && rmBytes > 0U && outLen > 0U) {
                    ULONG cp = (outLen < rmBytes) ? outLen : rmBytes;
                    if (copy_to_user((void __user *)(uintptr_t)req.put_ptr, kbuf, cp))
                        rSt = STATUS_ACCESS_VIOLATION;
                }
                rep[2] = NT_SUCCESS(rSt) ? 1ULL : 0ULL;
                rep[3] = ((ULONGLONG)(ULONG)rSt << 32) | (ULONGLONG)nvSt;
                rep[4] = (ULONGLONG)outLen;
                status = STATUS_SUCCESS;
            }
            kvfree(kbuf);
        }

    } else if (hdr[1] == GCL6_OP_HW_STATUS) {
        if (hdr[2] == 2ULL) {
            rep[2] = ((ULONGLONG)ext->Hw.HangDiag[0])  | ((ULONGLONG)ext->Hw.HangDiag[1]  << 32);
            rep[3] = ((ULONGLONG)ext->Hw.HangDiag[2])  | ((ULONGLONG)ext->Hw.HangDiag[3]  << 32);
            rep[4] = ((ULONGLONG)ext->Hw.HangDiag[4])  | ((ULONGLONG)ext->Hw.HangDiag[5]  << 32);
            rep[5] = ((ULONGLONG)ext->Hw.HangDiag[6])  | ((ULONGLONG)ext->Hw.HangDiag[7]  << 32);
            rep[6] = ((ULONGLONG)ext->Hw.HangDiag[8])  | ((ULONGLONG)ext->Hw.HangDiag[9]  << 32);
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
            rep[7] = ((ULONGLONG)ext->Hw.Ce2SyncedOnGrTag)  | ((ULONGLONG)ext->Hw.NextTag << 32);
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
            rep[2] = (ext->Hw.HwReady ? 1ULL : 0ULL) |
                     (GclHwIsPending(&ext->Hw) ? 2ULL : 0ULL) |
                     (ext->Hw.Ce2Ready ? 4ULL : 0ULL) |
                     ((ULONGLONG)ext->Hw.Ce2Runlist << 8) |
                     ((ULONGLONG)ext->Hw.Ce2EngineIdx << 16) |
                     ((ULONGLONG)ext->Hw.VmWords[45] << 32);
            rep[3] = (ULONGLONG)(UINT32)ext->Hw.PendingRc;
            rep[4] = ext->Hw.PendingSemVal;
            rep[5] = ((ULONGLONG)ext->Hw.Put) | ((ULONGLONG)ext->Hw.Runlist << 32);
            rep[6] = (hdr[2] == 1ULL)
                ? (((ULONGLONG)ext->Hw.Ce2Chid) | ((ULONGLONG)ext->Hw.Ce2Doorbell << 32))
                : (((ULONGLONG)ext->Hw.SeqDiag[0]) | ((ULONGLONG)ext->Hw.SeqDiag[1] << 32));
            rep[7] = ((ULONGLONG)ext->Hw.SeqDiag[2]) | ((ULONGLONG)ext->Hw.SeqDiag[3] << 32);
        }

    } else if (hdr[1] == GCL6_OP_SYNC) {
        status = GclHwWaitPending(&ext->Hw);
        rep[2] = 0ULL;

    } else if (hdr[1] == GCL6_OP_INIT || hdr[1] == GCL6_OP_ALLOC_PINNED) {
        rep[2] = 0ULL;
    }

    if (NT_SUCCESS(status)) {
        if (copy_to_user((void __user *)(uintptr_t)req.rep_ptr, rep, sizeof(rep)))
            return -EFAULT;
        return 0;
    }
    return gcl_ntstatus_to_errno(status);
}

/* =========================================================================
 * IOCTL_GCL6_LAUNCH_EX / LAUNCH_FAST
 * ========================================================================= */
static long gcl_ioctl_launch_ex(GCL6_DEV_EXT *ext, void __user *argp, bool fast)
{
    GCL6_LAUNCH_EX *ex;
    NTSTATUS status = STATUS_SUCCESS;
    PUCHAR codePtr = NULL;
    ULONG codeBytes = 0, cb2Bytes = 0;

    ex = kvzalloc(sizeof(*ex), GFP_KERNEL);
    if (!ex)
        return -ENOMEM;

    if (copy_from_user(ex, argp, sizeof(*ex))) {
        kvfree(ex);
        return -EFAULT;
    }

    if (ex->magic != GCL6_MAGIC || ex->prog_id < 1U || ex->prog_id > GCL6_MAX_PROGS ||
        !ext->Progs[ex->prog_id - 1U].Used) {
        kvfree(ex);
        return -EINVAL;
    }

    ext->Seq++;
    ex->rep[0] = 1ULL;
    ex->rep[1] = ext->Seq;
    codePtr   = ext->Progs[ex->prog_id - 1U].Code;
    codeBytes = ext->Progs[ex->prog_id - 1U].TextLen;
    cb2Bytes  = ext->Progs[ex->prog_id - 1U].C2Len;

    if (ext->Hw.HwReady && codePtr && codeBytes > 0U) {
        if (fast && cb2Bytes == 0U) {
            status = GclHwFastLaunch(&ext->Hw, ex, codePtr, codeBytes);
        } else {
            status = GclHwSubmitKernel(&ext->Hw, ex, codePtr, codeBytes,
                                       cb2Bytes ? (codePtr + codeBytes) : NULL, cb2Bytes);
        }
        ex->rep[2] = ext->Hw.PendingSemVal;
        ex->rep[3] = ((ULONGLONG)(UINT32)ext->Hw.PendingRc) | ((ULONGLONG)ext->Hw.Put << 32);
    }

    if (copy_to_user(argp, ex, sizeof(*ex))) {
        kvfree(ex);
        return -EFAULT;
    }
    kvfree(ex);
    return gcl_ntstatus_to_errno(status);
}

/* =========================================================================
 * IOCTL_GCL6_LAUNCH_BATCH
 * ========================================================================= */
static long gcl_ioctl_launch_batch(GCL6_DEV_EXT *ext, void __user *argp)
{
    GCL6_LAUNCH_BATCH b;
    NTSTATUS status = STATUS_SUCCESS;

    if (copy_from_user(&b, argp, sizeof(b)))
        return -EFAULT;
    if (b.magic != GCL6_MAGIC || b.count < 1U || b.count > GCL_BATCH_SLOTS)
        return -EINVAL;

    if (ext->Hw.HwReady && b.items_ptr) {
        GCL6_LAUNCH_EX *items = ext->BatchItems;
        GCL_BATCH_META *meta;
        ULONG idx = 0;

        if (copy_from_user(items, (const void __user *)(uintptr_t)b.items_ptr,
                           (SIZE_T)b.count * sizeof(GCL6_LAUNCH_EX)))
            return -EFAULT;

        meta = kvcalloc(GCL_BATCH_SLOTS, sizeof(*meta), GFP_KERNEL);
        if (!meta)
            return -ENOMEM;

        while (idx < b.count && NT_SUCCESS(status)) {
            ULONG pid = items[idx].prog_id;
            if (pid != 0xFFFFU && pid != 0xFFFEU &&
                (pid < 1U || pid > GCL6_MAX_PROGS || !ext->Progs[pid - 1U].Used)) {
                status = STATUS_INVALID_PARAMETER;
                break;
            }
            if (pid == 0xFFFFU || pid == 0xFFFEU || ext->Progs[pid - 1U].CodeVa != 0ULL) {
                ULONG run = 0U;
                while (idx + run < b.count && run < GCL_BATCH_SLOTS) {
                    ULONG npid = items[idx + run].prog_id;
                    if (npid == 0xFFFFU || npid == 0xFFFEU) {
                        if (!NT_SUCCESS(GclHwEnsureCopyCode(&ext->Hw))) {
                            status = STATUS_NOT_SUPPORTED;
                            break;
                        }
                        items[idx + run].regs = (npid == 0xFFFEU) ? GclHwCopy2DRegs() : GclHwCopyRegs();
                        memset(&meta[run], 0, sizeof(meta[run]));
                        meta[run].CodeVa = (npid == 0xFFFEU) ? GCL_COPY2D_EXT_VA : GCL_COPY_EXT_VA;
                        run++;
                        continue;
                    }
                    if (npid < 1U || npid > GCL6_MAX_PROGS || !ext->Progs[npid - 1U].Used) {
                        status = STATUS_INVALID_PARAMETER;
                        break;
                    }
                    if (ext->Progs[npid - 1U].CodeVa == 0ULL)
                        break;
                    memset(&meta[run], 0, sizeof(meta[run]));
                    meta[run].CodeVa    = ext->Progs[npid - 1U].CodeVa;
                    meta[run].CodeBytes = ext->Progs[npid - 1U].TextLen;
                    meta[run].Cb2Va     = ext->Progs[npid - 1U].Cb2Va;
                    meta[run].Cb2Bytes  = ext->Progs[npid - 1U].C2Len;
                    meta[run].Cb3Va     = ext->Progs[npid - 1U].Cb3Va;
                    meta[run].Cb3Bytes  = ext->Progs[npid - 1U].Cb3Bytes;
                    meta[run].Cb4Va     = ext->Progs[npid - 1U].Cb4Va;
                    meta[run].Cb4Bytes  = ext->Progs[npid - 1U].Cb4Bytes;
                    run++;
                }
                if (!NT_SUCCESS(status)) break;
                ext->Seq += run;
                if (!(b.pad & GCL6_LAUNCH_BATCH_SYNC) && (idx + run == b.count))
                    ext->Hw.PendingAsync = TRUE;
                status = GclHwSubmitBatchMeta(&ext->Hw, &items[idx], meta, run);
                ext->Hw.PendingAsync = FALSE;
                idx += run;
            } else {
                ULONG run = 1U;
                PUCHAR codePtr = ext->Progs[pid - 1U].Code;
                ULONG codeBytes = ext->Progs[pid - 1U].TextLen;
                ULONG cb2Bytes = ext->Progs[pid - 1U].C2Len;
                while (idx + run < b.count && items[idx + run].prog_id == pid) run++;
                ext->Seq += run;
                if (codePtr && codeBytes > 0U) {
                    if (!(b.pad & GCL6_LAUNCH_BATCH_SYNC) && (idx + run == b.count))
                        ext->Hw.PendingAsync = TRUE;
                    status = GclHwSubmitBatch(&ext->Hw, &items[idx], run, codePtr, codeBytes,
                                              cb2Bytes ? (codePtr + codeBytes) : NULL, cb2Bytes);
                    ext->Hw.PendingAsync = FALSE;
                }
                idx += run;
            }
        }
        kvfree(meta);

        b.rep[0] = 1ULL;
        b.rep[1] = ext->Seq;
        b.rep[2] = (b.pad & GCL6_LAUNCH_BATCH_SYNC) ? 1ULL : 0ULL;
        b.rep[3] = (ULONGLONG)ext->Hw.PendingTag;
    } else {
        ext->Seq += b.count;
        b.rep[0] = 1ULL;
        b.rep[1] = ext->Seq;
        b.rep[2] = (b.pad & GCL6_LAUNCH_BATCH_SYNC) ? 1ULL : 0ULL;
    }

    if (copy_to_user(argp, &b, sizeof(b)))
        return -EFAULT;
    return gcl_ntstatus_to_errno(status);
}

/* =========================================================================
 * IOCTL_GCL6_VRAM_XFER
 * ========================================================================= */
static long gcl_ioctl_vram_xfer(GCL6_DEV_EXT *ext, void __user *argp)
{
    GCL6_VRAM_XFER xf;
    GCL6_BUF *binfo;
    NTSTATUS status = STATUS_SUCCESS;
    ULONGLONG done = 0;
    BOOLEAN isWrite;

    if (copy_from_user(&xf, argp, sizeof(xf)))
        return -EFAULT;
    if (xf.magic != GCL6_MAGIC)
        return -EINVAL;
    if (!(xf.is_write == GCL6_XFER_STAGE_WAIT || xf.is_write == 9U || xf.is_write == 10U ||
          (xf.buf_id >= 1U && xf.buf_id <= GCL6_MAX_BUFS && ext->Bufs[xf.buf_id - 1U].Used)))
        return -EINVAL;

    binfo = (xf.buf_id >= 1U && xf.buf_id <= GCL6_MAX_BUFS) ? &ext->Bufs[xf.buf_id - 1U] : NULL;

    if (xf.is_write != 7U && xf.is_write != 8U &&
        (ext->Hw.PendingTag || ext->Hw.Ce2PendingTag ||
         (ext->Hw.KernelSemBuf.Cpu && ((volatile ULONG *)(ext->Hw.KernelSemBuf.Cpu + 0x100))[2] == 1U))) {
        status = GclHwWaitPending(&ext->Hw);
        if (!NT_SUCCESS(status))
            return gcl_ntstatus_to_errno(status);
    }

    isWrite = (xf.is_write == 1U || (xf.is_write & ~GCL6_XFER_STAGE_WAIT_OTHER) == GCL6_XFER_STAGE_H2D);

    if (xf.is_write == 9U && xf.user_ptr && xf.len >= 1ULL && xf.len <= 1024ULL) {
        GCL6_D2D_ITEM *ditems = kvcalloc((size_t)xf.len, sizeof(GCL6_D2D_ITEM), GFP_KERNEL);
        if (!ditems) {
            status = STATUS_INSUFFICIENT_RESOURCES;
        } else if (copy_from_user(ditems, (const void __user *)(uintptr_t)xf.user_ptr,
                                  (size_t)xf.len * sizeof(GCL6_D2D_ITEM))) {
            status = STATUS_ACCESS_VIOLATION;
        } else {
            status = GclHwCeCopyBatch(&ext->Hw, ditems, (ULONG)xf.len);
            if (NT_SUCCESS(status)) done = xf.len;
        }
        kvfree(ditems);
    } else if (xf.is_write == 10U && xf.user_ptr && xf.len == sizeof(GCL6_D2D_2D)) {
        GCL6_D2D_2D d2d;
        if (copy_from_user(&d2d, (const void __user *)(uintptr_t)xf.user_ptr, sizeof(d2d))) {
            status = STATUS_ACCESS_VIOLATION;
        } else {
            BOOLEAN async2d = (xf.offset & 1ULL) != 0ULL;
            status = GclHwCeCopy2D(&ext->Hw, &d2d, async2d);
            if (NT_SUCCESS(status)) done = sizeof(d2d);
        }
    } else if (xf.is_write == 5U && binfo && binfo->IsGpuVram && xf.user_ptr && xf.len) {
        BOOLEAN dstIsSys = FALSE;
        ULONG ui;
        for (ui = 0; ui < GCL6_MAX_UVA_PINS; ui++) {
            if (ext->UvaPins[ui].Used && xf.user_ptr >= ext->UvaPins[ui].GpuVaBase &&
                xf.user_ptr < ext->UvaPins[ui].GpuVaBase + ext->UvaPins[ui].PageCount * GCL_PG) {
                dstIsSys = TRUE;
                break;
            }
        }
        status = GclHwCopyD2DEx(&ext->Hw, binfo->Va + xf.offset, xf.user_ptr, xf.len, dstIsSys);
        if (NT_SUCCESS(status)) done = xf.len;
    } else if (xf.is_write == 6U && binfo && binfo->IsGpuVram && xf.user_ptr && xf.len) {
        status = GclHwCopyD2DEx(&ext->Hw, xf.user_ptr, binfo->Va + xf.offset, xf.len, TRUE);
        if (NT_SUCCESS(status)) done = xf.len;
    } else if (xf.is_write == 7U && binfo && binfo->IsGpuVram && xf.user_ptr && xf.len) {
        ULONG ceTag = 0U;
        status = GclHwCeCopyAsync(&ext->Hw, xf.user_ptr, binfo->Va + xf.offset, xf.len, &ceTag);
        if (NT_SUCCESS(status)) { done = xf.len; xf.offset = (ULONGLONG)ceTag; }
    } else if (xf.is_write == 8U && binfo && binfo->IsGpuVram && xf.user_ptr && xf.len) {
        ULONG ceTag = 0U;
        status = GclHwCeCopyAsync(&ext->Hw, binfo->Va + xf.offset, xf.user_ptr, xf.len, &ceTag);
        if (NT_SUCCESS(status)) { done = xf.len; xf.offset = (ULONGLONG)ceTag; }
    } else if (xf.user_ptr && xf.len &&
               (xf.is_write == 0U || xf.is_write == 1U ||
                (xf.is_write & ~GCL6_XFER_STAGE_WAIT_OTHER) == GCL6_XFER_STAGE_H2D ||
                (xf.is_write & ~GCL6_XFER_STAGE_WAIT_OTHER) == GCL6_XFER_STAGE_D2H) &&
               binfo && binfo->IsGpuVram) {
        ULONGLONG maxLen = (binfo->Len > xf.offset) ? (binfo->Len - xf.offset) : 0ULL;
        ULONGLONG total = (xf.len < maxLen) ? xf.len : maxLen;
        status = GclHwCopyVram(&ext->Hw, binfo->Va, xf.offset, (PVOID)(ULONG_PTR)xf.user_ptr, total, isWrite);
        if (NT_SUCCESS(status)) done = total;
    } else if (xf.user_ptr && xf.len &&
               (xf.is_write == 0U || xf.is_write == 1U ||
                (xf.is_write & ~GCL6_XFER_STAGE_WAIT_OTHER) == GCL6_XFER_STAGE_H2D ||
                (xf.is_write & ~GCL6_XFER_STAGE_WAIT_OTHER) == GCL6_XFER_STAGE_D2H) &&
               binfo && binfo->ChunkCpu && binfo->ChunkCount) {
        ULONGLONG maxLen = (binfo->Len > xf.offset) ? (binfo->Len - xf.offset) : 0ULL;
        ULONGLONG total = (xf.len < maxLen) ? xf.len : maxLen;
        ULONGLONG curOff = xf.offset, copied = 0;
        while (copied < total) {
            ULONG cIdx = (ULONG)(curOff / GCL6_DMA_CHUNK_BYTES);
            SIZE_T cOff = (SIZE_T)(curOff % GCL6_DMA_CHUNK_BYTES);
            SIZE_T cAvail = (SIZE_T)(GCL6_DMA_CHUNK_BYTES - cOff);
            SIZE_T step = (SIZE_T)((total - copied) < cAvail ? (total - copied) : cAvail);
            if (cIdx >= binfo->ChunkCount || !binfo->ChunkCpu[cIdx]) break;
            if (isWrite) {
                if (copy_from_user(binfo->ChunkCpu[cIdx] + cOff,
                                   (const void __user *)(uintptr_t)(xf.user_ptr + copied), step)) {
                    status = STATUS_ACCESS_VIOLATION;
                    break;
                }
            } else {
                if (copy_to_user((void __user *)(uintptr_t)(xf.user_ptr + copied),
                                 binfo->ChunkCpu[cIdx] + cOff, step)) {
                    status = STATUS_ACCESS_VIOLATION;
                    break;
                }
            }
            curOff += step;
            copied += step;
        }
        done = copied;
    } else {
        done = xf.len;
    }

    if (NT_SUCCESS(status)) {
        if (xf.is_write != GCL6_XFER_STAGE_WAIT &&
            ((xf.is_write & ~GCL6_XFER_STAGE_WAIT_OTHER) == GCL6_XFER_STAGE_D2H ||
             (xf.is_write & ~GCL6_XFER_STAGE_WAIT_OTHER) == GCL6_XFER_STAGE_H2D)) {
            ext->Seq++;
        }
        xf.rep = done;
        if (copy_to_user(argp, &xf, sizeof(xf)))
            return -EFAULT;
        return 0;
    }
    return gcl_ntstatus_to_errno(status);
}

/* =========================================================================
 * File operations: open, release, unlocked_ioctl, mmap
 * ========================================================================= */
static int gcl_kmd_open(struct inode *inode, struct file *filp)
{
    struct miscdevice *misc = filp->private_data;
    GCL6_DEV_EXT *ext = container_of(misc, GCL6_DEV_EXT, misc);
    filp->private_data = ext;
    return 0;
}

static int gcl_kmd_release(struct inode *inode, struct file *filp)
{
    GCL6_DEV_EXT *ext = filp->private_data;
    BOOLEAN dmaQuiesced;
    ULONG i;

    if (!ext)
        return 0;

    mutex_lock(&ext->ioctl_lock);

    dmaQuiesced = NT_SUCCESS(GclHwWaitPending(&ext->Hw));

    if (ext->PinOwner == filp)
        Gcl6UnpinUser(ext);

    for (i = 0; i < GCL6_MAX_UVA_PINS; i++) {
        if (ext->UvaPins[i].Used && ext->UvaPins[i].Owner == filp)
            Gcl6FreeUvaPin(ext, i, TRUE);
    }

    for (i = 0; i < GCL6_MAX_BUFS; i++) {
        GCL6_BUF *b = &ext->Bufs[i];
        if (!b->Used || b->Owner != filp)
            continue;
        if (b->IsVmm) {
            GclHwVmmFreeVa(&ext->Hw, b->Va, b->VramPages);
        } else if (b->IsPeerBar1) {
            GclHwUnmapPeerBar1(&ext->Hw, b->Va, b->VramPages);
            if (b->PeerDmaLen)
                dma_unmap_resource(&ext->pdev->dev, b->PeerDma, b->PeerDmaLen,
                                   DMA_BIDIRECTIONAL, DMA_ATTR_SKIP_CPU_SYNC);
        } else if (b->IsPeerAtVa) {
            GclHwUnmapPeerAtVa(&ext->Hw, b->Va, b->Len);
            if (b->PeerDmaLen)
                dma_unmap_resource(&ext->pdev->dev, b->PeerDma, b->PeerDmaLen,
                                   DMA_BIDIRECTIONAL, DMA_ATTR_SKIP_CPU_SYNC);
        } else if (b->MappedInGpu && b->IsGpuVram && b->Va && b->VramPages) {
            BOOLEAN doFree = TRUE;
            if (b->IpcSlot >= 1U && b->IpcSlot <= GCL6_MAX_IPC) {
                GCL6_IPC_ENTRY *ie = &ext->IpcTable[b->IpcSlot - 1U];
                if (ie->Used) {
                    if (b->IsIpcImport) {
                        if (ie->RefCount > 0U) ie->RefCount--;
                        if (ie->OwnerFreed && ie->RefCount == 0U)
                            memset(ie, 0, sizeof(*ie));
                        else
                            doFree = FALSE;
                    } else if (ie->RefCount > 0U) {
                        ie->OwnerFreed = TRUE;
                        doFree = FALSE;
                    } else {
                        memset(ie, 0, sizeof(*ie));
                    }
                } else if (b->IsIpcImport) {
                    doFree = FALSE;
                }
            }
            if (doFree)
                GclHwFreeVram(&ext->Hw, b->Va, b->VramPa, b->VramPages);
        } else if (b->MappedInGpu && b->Va && b->Len) {
            (void)GclHwUnmapPages(&ext->Hw, b->Va, (ULONG)(b->Len / 4096ULL));
        }
        if (b->Chunks) {
            ULONG c;
            for (c = 0; c < b->ChunkCount; c++)
                if (b->Chunks[c]) WdfObjectDelete(b->Chunks[c]);
            kvfree(b->Chunks);
        }
        kvfree(b->ChunkCpu);
        memset(b, 0, sizeof(*b));
    }

    for (i = 0; i < GCL6_MAX_VMM_PHYS; i++) {
        if (ext->VmmPhys[i].Used && ext->VmmPhys[i].Owner == filp) {
            if (!dmaQuiesced) {
                ext->VmmPhys[i].Owner = NULL;
                continue;
            }
            GclHwVmmFreePhys(&ext->Hw, ext->VmmPhys[i].PhysPa, ext->VmmPhys[i].Pages);
            memset(&ext->VmmPhys[i], 0, sizeof(GCL6_VMM_PHYS));
        }
    }

    {
        BOOLEAN anyUsed = FALSE;
        spin_lock(&ext->hw_lock);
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
        spin_unlock(&ext->hw_lock);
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
        if (ext->GraphOwners[i] == filp) {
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
            spin_lock(&ext->hw_lock);
            if (ext->Progs[i].Used) {
                if (ext->Progs[i].Owner == filp) {
                    if (dmaQuiesced) {
                        oldCode = ext->Progs[i].Code;
                        if (ext->Hw.LastCodePtr == oldCode) {
                            ext->Hw.LastCodePtr = NULL;
                            ext->Hw.LastCodeBytes = 0U;
                            ext->Hw.Qmd0Init = FALSE;
                            ext->Hw.PushInit = FALSE;
                        }
                        memset(&ext->Progs[i], 0, sizeof(GCL6_PROG));
                        freedAnyProg = TRUE;
                    } else {
                        ext->Progs[i].Owner = NULL;
                        anyProgLeft = TRUE;
                    }
                } else {
                    anyProgLeft = TRUE;
                }
            }
            spin_unlock(&ext->hw_lock);
            kvfree(oldCode);
        }
        if (dmaQuiesced && freedAnyProg && !anyProgLeft && !ext->Hw.GraphArenaUsed) {
            GclHwArenaReset(&ext->Hw);
        }
        if (dmaQuiesced && !anyProgLeft && !ext->Hw.GraphArenaUsed) {
            BOOLEAN anyAllocLeft = FALSE;
            spin_lock(&ext->hw_lock);
            for (i = 0; i < GCL6_MAX_BUFS; i++) if (ext->Bufs[i].Used) { anyAllocLeft = TRUE; break; }
            if (!anyAllocLeft) for (i = 0; i < GCL6_MAX_UVA_PINS; i++) if (ext->UvaPins[i].Used) { anyAllocLeft = TRUE; break; }
            if (!anyAllocLeft) for (i = 0; i < GCL6_MAX_VMM_PHYS; i++) if (ext->VmmPhys[i].Used) { anyAllocLeft = TRUE; break; }
            spin_unlock(&ext->hw_lock);
            if (!anyAllocLeft) {
                ext->Hw.Cb3Bytes = 0U;
                ext->Hw.Cb4Bytes = 0U;
                GclHwResetChannel(&ext->Hw);
                GclHwArenaReset(&ext->Hw);
                GclHwPublishUmState(&ext->Hw);
            }
        }
    }

    mutex_unlock(&ext->ioctl_lock);
    return 0;
}

static long gcl_kmd_ioctl(struct file *filp, unsigned int cmd, unsigned long arg)
{
    GCL6_DEV_EXT *ext = filp->private_data;
    void __user *argp = (void __user *)arg;
    long ret;

    if (!ext)
        return -ENODEV;

    mutex_lock(&ext->ioctl_lock);
    switch (cmd) {
    case GCL6_LINUX_IOCTL_MAP_DOORBELL:
        ret = gcl_ioctl_map_doorbell(ext, argp);
        break;
    case GCL6_LINUX_IOCTL_REQ:
        ret = gcl_ioctl_req(ext, filp, argp);
        break;
    case GCL6_LINUX_IOCTL_LAUNCH_EX:
        ret = gcl_ioctl_launch_ex(ext, argp, false);
        break;
    case GCL6_LINUX_IOCTL_LAUNCH_FAST:
        ret = gcl_ioctl_launch_ex(ext, argp, true);
        break;
    case GCL6_LINUX_IOCTL_LAUNCH_BATCH:
        ret = gcl_ioctl_launch_batch(ext, argp);
        break;
    case GCL6_LINUX_IOCTL_VRAM_XFER:
        ret = gcl_ioctl_vram_xfer(ext, argp);
        break;
    default:
        ret = -ENOTTY;
        break;
    }
    mutex_unlock(&ext->ioctl_lock);
    return ret;
}

static int gcl_mmap_dma_buf(struct device *dev, struct vm_area_struct *vma,
                            const GCL_DMA_BUF *buf, unsigned long page_off, size_t max_bytes)
{
    unsigned long req_size = vma->vm_end - vma->vm_start;
    if (!buf->Cpu || !buf->Bytes || req_size == 0 || req_size > max_bytes ||
        (page_off << PAGE_SHIFT) + req_size > buf->Bytes)
        return -EINVAL;
    vma->vm_pgoff = page_off;
    return dma_mmap_coherent(dev, vma, buf->Cpu, (dma_addr_t)buf->Pa, buf->Bytes);
}

static int gcl_mmap_bar0_page(GCL6_DEV_EXT *ext, struct vm_area_struct *vma, ULONGLONG bar0_off)
{
    unsigned long req_size = vma->vm_end - vma->vm_start;
    unsigned long pfn;

    if (!ext->Hw.Bar0Pa || bar0_off > ext->Bar0Len || req_size > ext->Bar0Len - bar0_off)
        return -EINVAL;

    vma->vm_page_prot = pgprot_noncached(vma->vm_page_prot);
    pfn = (unsigned long)((ext->Hw.Bar0Pa + bar0_off) >> PAGE_SHIFT);
    return io_remap_pfn_range(vma, vma->vm_start, pfn, req_size, vma->vm_page_prot);
}

static int gcl_kmd_mmap(struct file *filp, struct vm_area_struct *vma)
{
    GCL6_DEV_EXT *ext = filp->private_data;
    u64 off = (u64)vma->vm_pgoff << PAGE_SHIFT;

    if (!ext || !ext->Hw.HwReady)
        return -EAGAIN;

    switch (off) {
    case GCL6_MMAP_CB0_OFF:
        return gcl_mmap_dma_buf(&ext->pdev->dev, vma, &ext->Hw.KernelCbBuf, 0,
                                (size_t)GCL_BATCH_SLOTS * GCL_CB_SLOT_BYTES);
    case GCL6_MMAP_QMD0_OFF:
        return gcl_mmap_dma_buf(&ext->pdev->dev, vma, &ext->Hw.KernelQmdBuf, 0,
                                (size_t)GCL_BATCH_SLOTS * GCL_PG);
    case GCL6_MMAP_SEM_OFF:
        return gcl_mmap_dma_buf(&ext->pdev->dev, vma, &ext->Hw.KernelSemBuf, 0, PAGE_SIZE);
    case GCL6_MMAP_RING_OFF:
        return gcl_mmap_dma_buf(&ext->pdev->dev, vma, &ext->Hw.ImageBuf, 5, PAGE_SIZE);
    case GCL6_MMAP_PUSH_OFF:
        return gcl_mmap_dma_buf(&ext->pdev->dev, vma, &ext->Hw.KernelPushBuf, 0, 32U * PAGE_SIZE);
    case GCL6_MMAP_USERD_OFF: {
        ULONGLONG paUserd = ext->Hw.ApAddr[1];
        ULONGLONG pageOff = GCL_APERTURE + (paUserd & (1048576ULL - 1ULL) & ~0xFFFULL);
        return gcl_mmap_bar0_page(ext, vma, pageOff);
    }
    case GCL6_MMAP_DOORBELL_OFF:
        return gcl_mmap_bar0_page(ext, vma, (ULONGLONG)(GCL_DOORBELL & ~0xFFFU));
    case GCL6_MMAP_USERMODE_OFF:
        return gcl_mmap_bar0_page(ext, vma, 0x810000ULL);
    default:
        return -EINVAL;
    }
}

static const struct file_operations gcl_kmd_fops = {
    .owner          = THIS_MODULE,
    .open           = gcl_kmd_open,
    .release        = gcl_kmd_release,
    .unlocked_ioctl = gcl_kmd_ioctl,
    .mmap           = gcl_kmd_mmap,
};

/* =========================================================================
 * PCI Driver probe / remove
 * ========================================================================= */
extern void gcl_linux_try_gpu_unlock(struct pci_dev *pdev);
static int gcl_kmd_probe(struct pci_dev *pdev, const struct pci_device_id *id)
{
    GCL6_DEV_EXT *ext;
    ULONG slot;
    int rc;
    u32 cls = pdev->class >> 8;

    if (cls != 0x0300U && cls != 0x0302U)
        return -ENODEV;
    if (!gcl_should_bind(pdev))
        return -ENODEV;

    gcl_linux_try_gpu_unlock(pdev);

    slot = GclClaimSlot();
    if (slot >= GCL_SLOT_COUNT) {
        dev_err(&pdev->dev, "gcl_kmd: no free /dev/gclN slots\n");
        return -ENOSPC;
    }

    ext = kvzalloc(sizeof(*ext), GFP_KERNEL);
    if (!ext) {
        GclReleaseSlot(slot);
        return -ENOMEM;
    }

    ext->pdev = pdev;
    ext->DevIdx = slot;
    ext->OwnsSlot = TRUE;
    mutex_init(&ext->ioctl_lock);
    spin_lock_init(&ext->hw_lock);

    rc = pci_enable_device(pdev);
    if (rc)
        goto err_free;

    pci_set_master(pdev);

    rc = dma_set_mask_and_coherent(&pdev->dev, DMA_BIT_MASK(40));
    if (rc) {
        rc = dma_set_mask_and_coherent(&pdev->dev, DMA_BIT_MASK(32));
        if (rc)
            goto err_disable;
    }

    ext->Bar0Len = (SIZE_T)pci_resource_len(pdev, 0);
    ext->Bar0 = (PUCHAR)pci_ioremap_bar(pdev, 0);
    if (!ext->Bar0 || ext->Bar0Len < 0x100000U) {
        rc = -ENOMEM;
        goto err_unmap;
    }

    ext->Bar1Len = (SIZE_T)pci_resource_len(pdev, 1);
    if (ext->Bar1Len >= (4ULL << 20))
        ext->Bar1 = (PUCHAR)pci_ioremap_wc_bar(pdev, 1);

    /* Populate GCL_HW_CTX */
    ext->Hw.Device        = pdev;
    ext->Hw.DmaEnabler    = &pdev->dev;
    ext->Hw.BusIf.Context = pdev;
    ext->Hw.BusIf.GetBusData = gcl_pal_pci_get_bus_data;
    ext->Hw.BusIf.SetBusData = gcl_pal_pci_set_bus_data;
    ext->Hw.HasBusIf      = TRUE;
    ext->Hw.Bar0          = ext->Bar0;
    ext->Hw.Bar0Len       = ext->Bar0Len;
    ext->Hw.Bar0Pa        = (ULONGLONG)pci_resource_start(pdev, 0);
    ext->Hw.Bar1          = ext->Bar1;
    ext->Hw.Bar1Len       = ext->Bar1Len;
    ext->Hw.Bar1Pa        = (ULONGLONG)pci_resource_start(pdev, 1);
    ext->Hw.Bar3Pa        = (ULONGLONG)pci_resource_start(pdev, 3);
    ext->Hw.PciBdf        = ((ULONG)pdev->bus->number << 8) | (ULONG)pdev->devfn;
    ext->Hw.VaOrdinal     = slot;
    ext->Hw.BoardId       = ((UINT32)pdev->device << 16) | (UINT32)pdev->vendor;

    if (!g_gcl_fw_dev)
        g_gcl_fw_dev = &pdev->dev;

    snprintf(ext->dev_name, sizeof(ext->dev_name), "gcl%u", slot);
    ext->misc.minor = MISC_DYNAMIC_MINOR;
    ext->misc.name  = ext->dev_name;
    ext->misc.fops  = &gcl_kmd_fops;
    ext->misc.mode  = 0666;

    rc = misc_register(&ext->misc);
    if (rc)
        goto err_unmap;

    if (gcl_drm_kms_register(pdev, ext, &ext->DrmDev) != 0)
        dev_warn(&pdev->dev, "gcl_kmd: optional DRM/KMS registration failed; continuing in compute-only mode\n");

    pci_set_drvdata(pdev, ext);
    dev_info(&pdev->dev, "gcl_kmd: bound %s -> /dev/%s (BAR0=0x%llx len=0x%zx BAR1=0x%llx len=0x%zx)\n",
             pci_name(pdev), ext->dev_name,
             ext->Hw.Bar0Pa, ext->Bar0Len, ext->Hw.Bar1Pa, ext->Bar1Len);
    return 0;

err_unmap:
    if (ext->Bar1)
        iounmap((void __iomem *)ext->Bar1);
    if (ext->Bar0)
        iounmap((void __iomem *)ext->Bar0);
err_disable:
    pci_disable_device(pdev);
err_free:
    GclReleaseSlot(slot);
    kvfree(ext);
    return rc;
}

static void gcl_kmd_remove(struct pci_dev *pdev)
{
    GCL6_DEV_EXT *ext = pci_get_drvdata(pdev);
    ULONG i;

    if (!ext)
        return;

    gcl_drm_kms_unregister(ext->DrmDev);
    ext->DrmDev = NULL;

    misc_deregister(&ext->misc);

    mutex_lock(&ext->ioctl_lock);
    Gcl6UnpinUser(ext);
    for (i = 0; i < GCL6_MAX_UVA_PINS; i++)
        if (ext->UvaPins[i].Used)
            Gcl6FreeUvaPin(ext, i, TRUE);
    for (i = 0; i < GCL6_MAX_PROGS; i++) {
        kvfree(ext->Progs[i].Code);
        ext->Progs[i].Code = NULL;
    }
    GclHwStop(&ext->Hw);
    mutex_unlock(&ext->ioctl_lock);

    if (g_gcl_fw_dev == &pdev->dev)
        g_gcl_fw_dev = NULL;

    if (ext->Bar1)
        iounmap((void __iomem *)ext->Bar1);
    if (ext->Bar0)
        iounmap((void __iomem *)ext->Bar0);

    pci_disable_device(pdev);
    if (ext->OwnsSlot)
        GclReleaseSlot(ext->DevIdx);
    kvfree(ext);
}

static const struct pci_device_id gcl_kmd_ids[] = {
    { PCI_DEVICE_CLASS((PCI_CLASS_DISPLAY_VGA << 8), 0xffff00), .vendor = PCI_VENDOR_ID_NVIDIA, .device = PCI_ANY_ID, .subvendor = PCI_ANY_ID, .subdevice = PCI_ANY_ID },
    { PCI_DEVICE_CLASS((PCI_CLASS_DISPLAY_3D  << 8), 0xffff00), .vendor = PCI_VENDOR_ID_NVIDIA, .device = PCI_ANY_ID, .subvendor = PCI_ANY_ID, .subdevice = PCI_ANY_ID },
    { 0, }
};
MODULE_DEVICE_TABLE(pci, gcl_kmd_ids);

static struct pci_driver gcl_kmd_pci_driver = {
    .name     = "gcl_kmd",
    .id_table = gcl_kmd_ids,
    .probe    = gcl_kmd_probe,
    .remove   = gcl_kmd_remove,
};

module_pci_driver(gcl_kmd_pci_driver);

MODULE_LICENSE("GPL");
MODULE_VERSION("3.2.0");
MODULE_AUTHOR("GPU Compute Lab");
MODULE_DESCRIPTION("GCL6 Linux Kernel Mode Driver (GA102 GSP-RM + Compute + CE + Direct BAR1 P2P)");
