#include "gcl_hw.h"
#include "gcl_copy_sass.h"
#include "gcl_copy2d_sass.h"

typedef UINT8  u8;
typedef UINT32 u32;
typedef UINT64 u64;

/* External Rust policy entry points in gcl_policy.obj */
extern int  gcl_ga102_rom(const u8 *rom, size_t len, u32 board_id, u32 *out);
extern int  gcl_fwsec_info(const u8 *rom, size_t len, u32 board_id, u32 *meta);
extern int  gcl_ga102_sec2_prepare(u32 kind, const u8 *fw, size_t len, u32 rev, u8 *out, size_t out_len, u32 *desc);
extern int  gcl_fwsec_images(const u8 *rom, size_t len, u32 board_id, const u64 *meta64, u32 rev, u8 *out, size_t out_len, u32 *meta, u32 build);
extern int  gcl_fwsec_plan(const u32 *rom, const u64 *meta64, u32 *fwsec, u32 check);
extern size_t gcl_ga10x_radix(const u8 *img, size_t len, GCL_RADIX_WORKSPACE *ws, size_t ws_len, u64 mask);
extern u64  gcl_ga10x_wpr(const GCL_RADIX_WORKSPACE *ws, GCL_WPR_REQUEST *req, const u8 *loader, size_t loader_len);
extern int  gcl_gsp_init(u8 *lib, size_t len, u64 dma, u64 mask);
extern int  gcl_gsp_host_prefix(u8 *lib, size_t len, u64 dma, u64 mask, const u64 *params, u8 *tmp, size_t tmp_len, u64 fb, u64 first, u32 check);
extern u32  gcl_ga102_bounds(u32 mib, u32 fuse, u32 vga, u64 *out);
extern int  gcl_ga102_falcon(void *port, u32 boot0, const u32 *meta, u64 dma, u32 step, u32 *stats);
extern int  gcl_gsp_live(void *port, u8 *lib, size_t len, const u64 *args, u8 *work, size_t work_len, u32 *rpc);
extern int  gcl_ga102_booter(void *port, u32 boot0, const u32 *meta, const u32 (*desc)[8], const u64 *dma, u32 action, u32 *out);
extern int  gcl_ga102_seq_core(void *port, u32 op, u32 boot0, u64 lib_dma, u32 loader_ver);
extern int  gcl_gr_tables(u8 *gr_cpu, size_t gr_len, u64 gr_dma, u64 pa, const u32 *sizes, u32 mode);
extern int  gcl_gr_pdb(u64 *staging, size_t len, u64 pd, u64 pa, const u32 *sizes);
extern int  gcl_gr_tlb_plan(u64 dma, size_t len, u64 *plan);

static __inline u32 MmioR32(_In_ const GCL_HW_CTX *Hw, _In_ u32 Off)
{
    return READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + Off));
}

static __inline VOID MmioW32(_In_ const GCL_HW_CTX *Hw, _In_ u32 Off, _In_ u32 Val)
{
    WRITE_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + Off), Val);
}

static BOOLEAN GclAllocDma(_In_ GCL_HW_CTX *Hw, _In_ SIZE_T Bytes, _Out_ GCL_DMA_BUF *Out)
{
    NTSTATUS st;
    PHYSICAL_ADDRESS la;
    RtlZeroMemory(Out, sizeof(*Out));
    st = WdfCommonBufferCreate(Hw->DmaEnabler, Bytes, WDF_NO_OBJECT_ATTRIBUTES, &Out->Handle);
    if (!NT_SUCCESS(st)) return FALSE;
    Out->Cpu = (PUCHAR)WdfCommonBufferGetAlignedVirtualAddress(Out->Handle);
    la = WdfCommonBufferGetAlignedLogicalAddress(Out->Handle);
    Out->Pa = (ULONGLONG)la.QuadPart;
    Out->Bytes = Bytes;
    RtlZeroMemory(Out->Cpu, Bytes);
    return TRUE;
}

static VOID GclFreeDma(_Inout_ GCL_DMA_BUF *Buf)
{
    if (Buf->Handle) {
        WdfObjectDelete(Buf->Handle);
    }
    RtlZeroMemory(Buf, sizeof(*Buf));
}

static BOOLEAN GclLoadFile(_In_ PCWSTR NtPath, _Out_ PUCHAR *DataOut, _Out_ SIZE_T *LenOut)
{
    UNICODE_STRING us;
    OBJECT_ATTRIBUTES oa;
    IO_STATUS_BLOCK iosb;
    FILE_STANDARD_INFORMATION fsi;
    HANDLE h = NULL;
    NTSTATUS st;
    PUCHAR buf = NULL;
    SIZE_T len;

    *DataOut = NULL;
    *LenOut = 0;
    RtlInitUnicodeString(&us, NtPath);
    InitializeObjectAttributes(&oa, &us, OBJ_CASE_INSENSITIVE | OBJ_KERNEL_HANDLE, NULL, NULL);
    st = ZwCreateFile(&h, GENERIC_READ, &oa, &iosb, NULL, FILE_ATTRIBUTE_NORMAL,
                      FILE_SHARE_READ, FILE_OPEN, FILE_SYNCHRONOUS_IO_NONALERT, NULL, 0);
    if (!NT_SUCCESS(st)) return FALSE;

    st = ZwQueryInformationFile(h, &iosb, &fsi, sizeof(fsi), FileStandardInformation);
    if (!NT_SUCCESS(st) || fsi.EndOfFile.QuadPart <= 0 || fsi.EndOfFile.QuadPart > (64LL * 1024LL * 1024LL)) {
        ZwClose(h);
        return FALSE;
    }
    len = (SIZE_T)fsi.EndOfFile.QuadPart;
    buf = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, len, 'wFlG');
    if (!buf) {
        ZwClose(h);
        return FALSE;
    }
    st = ZwReadFile(h, NULL, NULL, NULL, &iosb, buf, (ULONG)len, NULL, NULL);
    ZwClose(h);
    if (!NT_SUCCESS(st) || iosb.Information != len) {
        ExFreePoolWithTag(buf, 'wFlG');
        return FALSE;
    }
    *DataOut = buf;
    *LenOut = len;
    return TRUE;
}

static VOID GclPciFlr(_In_ GCL_HW_CTX *Hw)
{
    u32 cfg[16] = {0};
    u8 cap = 0, next = 0;
    USHORT status = 0, devctl = 0;
    u32 i;
    LARGE_INTEGER dt;

    if (!Hw->HasBusIf) return;
    Hw->BusIf.GetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &status, 6, sizeof(status));
    if (!(status & 0x0010U)) return;
    Hw->BusIf.GetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &cap, 0x34, 1);
    cap &= 0xFCU;
    for (i = 0; i < 48U && cap >= 0x40U; i++) {
        u8 hdr[2] = {0, 0};
        Hw->BusIf.GetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, hdr, cap, 2);
        if (hdr[0] == 0x10U) break;
        next = hdr[1] & 0xFCU;
        if (next == cap) { cap = 0; break; }
        cap = next;
    }
    if (cap < 0x40U) return;

    for (i = 0; i < 16U; i++) {
        Hw->BusIf.GetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &cfg[i], i * 4U, 4);
    }
    Hw->BusIf.GetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &devctl, cap + 8U, sizeof(devctl));
    devctl |= 0x8000U;
    Hw->BusIf.SetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &devctl, cap + 8U, sizeof(devctl));

    dt.QuadPart = -2500000LL; /* 250 ms */
    KeDelayExecutionThread(KernelMode, FALSE, &dt);

    for (i = 4U; i <= 9U; i++) {
        Hw->BusIf.SetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &cfg[i], i * 4U, 4);
    }
    Hw->BusIf.SetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &cfg[15], 15U * 4U, 4);
    Hw->BusIf.SetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &cfg[1], 4U, 4);

    for (i = 0; i < 40U; i++) {
        u32 b0 = MmioR32(Hw, 0x0);
        u32 mb = MmioR32(Hw, 0x1183a4U);
        if (b0 == Hw->Boot0 && (mb >> 20) != 0xbadU && mb != 0) break;
        dt.QuadPart = -250000LL; /* 25 ms */
        KeDelayExecutionThread(KernelMode, FALSE, &dt);
    }
}

static BOOLEAN GclPraminValid(_In_ u32 V)
{
    return V != 0xFFFFFFFFu && ((V >> 20) != 0xbadU);
}

static int GclPraminFlush(_In_ GCL_HW_CTX *Hw)
{
    u32 val, polls = 0;

    KeMemoryBarrier();
    MmioW32(Hw, GCL_PFLUSH, 1);
    val = MmioR32(Hw, GCL_PFLUSH);
    if (!GclPraminValid(val)) return -5;
    if (!(val & 2U)) return 0;

    {
        u64 freq = Hw->QpcFreq ? (u64)Hw->QpcFreq : 10000000ULL;
        u64 deadline = (u64)KeQueryPerformanceCounter(NULL).QuadPart + (freq * 2ULL);
        do {
            val = MmioR32(Hw, GCL_PFLUSH);
            if (!GclPraminValid(val)) return -5;
            if (!(val & 2U)) return 0;
            if (polls++ < 16) YieldProcessor();
            else KeStallExecutionProcessor(1);
        } while ((u64)KeQueryPerformanceCounter(NULL).QuadPart < deadline);
    }
    return -110;
}

static u64 GclMakePteSys(_In_ u64 Pa)
{
    return (6ULL << 56) | ((Pa >> 4) | 4ULL) | (1ULL << 3) | 1ULL;
}

static u64 GclMakePteSysCached(_In_ u64 Pa)
{
    /* L2-cached sysmem (no VOL bit 3) for read-only CodeArena & UVA model/expert tables */
    return (6ULL << 56) | ((Pa >> 4) | 4ULL) | 1ULL;
}

static u64 GclMakePteVid(_In_ u64 Pa)
{
    /* GA102 MMU v2 local VRAM leaf (matches kernel/nv_mmu.rs::pte):
     * GENERIC_MEMORY (6<<56), Aperture::Vram, Access::Atomic, L2-cached (no VOL), valid */
    const u64 vidMask = ((1ULL << 25) - 1ULL) << 8;
    u64 loc = ((Pa >> 4) & vidMask) | ((Pa >> 37) << 36);
    return (6ULL << 56) | loc | 1ULL;
}

static u64 GclMakePdeSys(_In_ u64 Pa)
{
    return (Pa >> 4) | (1ULL << 3) | 4ULL;
}

static NTSTATUS GclLaunchCopyKernel(_Inout_ GCL_HW_CTX *Hw, _In_ const GCL6_LAUNCH_EX *CopyEx);
static VOID GclSyncFromUmState(_Inout_ GCL_HW_CTX *Hw);
static VOID GclPublishUmState(_Inout_ GCL_HW_CTX *Hw);
static ULONG GclGraphArenaChunksForVram(ULONGLONG vramBytes)
{
    ULONGLONG gib = vramBytes >> 30;
    if (gib <= 6ULL) return 24U;
    if (gib <= 12ULL) return 32U;
    if (gib <= 20ULL) return 48U;
    return GCL_GRAPH_ARENA_MAX_CHUNKS; /* 64U = 128 MiB */
}
static VOID GclTlbInvalidate(_In_ GCL_HW_CTX *Hw)
{
    /* GA102 VFN invalidate: one PDB, all VAs (matches ce_tlb.rs::sys_invalidate).
     * Do NOT pass GCL_GR_IMAGE (14 pages) to gcl_gr_tlb_plan which requires 43 pages. */
    u64 dma = Hw->ImageBuf.Pa;
    u64 number = dma >> 12;
    u32 lo = (u32)(((number & 0x0fffffffULL) << 4) | 2ULL);
    u32 hi = (u32)(number >> 28);
    u32 cmd = 0x80000001U;
    u32 i;
    if (!dma || (dma & (GCL_PG - 1ULL))) {
        return;
    }
    /* Bit 31 (0x80000000) is TRIGGER (self-clearing when HW completes);
     * Bit 0 (1U) is ALL_VA (stays 1!). Previously polling bit 0 spun all 100,000 PCIe reads (~94 ms)! */
    for (i = 0; i < 40000; i++) {
        if ((MmioR32(Hw, GCL_INV_CMD) & 0x80000000U) == 0) break;
        YieldProcessor();
    }
    KeMemoryBarrier();
    MmioW32(Hw, GCL_INV_PDB, lo);
    MmioW32(Hw, GCL_INV_UPPER, hi);
    MmioW32(Hw, GCL_INV_CMD, cmd);
    for (i = 0; i < 40000; i++) {
        if ((MmioR32(Hw, GCL_INV_CMD) & 0x80000000U) == 0) break;
        YieldProcessor();
    }
    KeMemoryBarrier();
}

static int GclInstallUserVaspace(_In_ GCL_HW_CTX *Hw)
{
    u64 va = 0x8040200000ULL; /* WINDOW */
    u32 p0 = (u32)(va >> 47);
    u32 p1 = (u32)((va >> 38) & 511ULL);
    u32 p2 = (u32)((va >> 29) & 511ULL);
    u64 *pde3 = (u64 *)(Hw->ImageBuf.Cpu + 0U * GCL_PG);
    u64 *pde2 = (u64 *)(Hw->ImageBuf.Cpu + 1U * GCL_PG);
    u64 *pde1 = (u64 *)(Hw->ImageBuf.Cpu + 2U * GCL_PG);
    u64 *pde0 = (u64 *)(Hw->ImageBuf.Cpu + 3U * GCL_PG);
    u64 *ptw  = (u64 *)(Hw->ImageBuf.Cpu + 4U * GCL_PG);
    u64 *pt0  = (u64 *)Hw->UserPts[0].Cpu;
    u32 i;

    RtlZeroMemory(Hw->ImageBuf.Cpu, GCL_GR_IMAGE);
    pde3[p0] = GclMakePdeSys(Hw->ImageBuf.Pa + 1ULL * GCL_PG);
    pde2[p1] = GclMakePdeSys(Hw->ImageBuf.Pa + 2ULL * GCL_PG);
    pde1[p2] = GclMakePdeSys(Hw->ImageBuf.Pa + 3ULL * GCL_PG);
    /* Link GR context tables (GCL_GR_TABLES) at 0x80_6000_0000 */
    pde1[(u32)((0x8060000000ULL >> 29) & 511ULL)] = GclMakePdeSys(Hw->GrBuf.Pa);

    /* WINDOW (0x8040200000): slot 1 -> GR0 GPFIFO ring, slot 2 -> Dedicated Async LCE (Ce2) GPFIFO ring */
    pde0[1U * 2U + 1U] = GclMakePdeSys(Hw->ImageBuf.Pa + 4ULL * GCL_PG);
    ptw[1] = GclMakePteSys(Hw->ImageBuf.Pa + 5ULL * GCL_PG);
    if (Hw->Ce2RingBuf.Pa) {
        ptw[2] = GclMakePteSys(Hw->Ce2RingBuf.Pa);
    }
    if (Hw->NvdecRingBuf.Pa) {
        ptw[3] = GclMakePteSys(Hw->NvdecRingBuf.Pa);
    }
    if (Hw->NvencRingBuf.Pa) {
        ptw[4] = GclMakePteSys(Hw->NvencRingBuf.Pa);
    }

    /* Install PT[0] (PT[1..253] allocated lazily on demand in GclHwMapPages) */
    pde0[2U * 2U + 1U] = GclMakePdeSys(Hw->UserPts[0].Pa);

    /* Map static control pages in PT[0]:
     *   12       : Release semaphore
     *   16..143  : CB0 batch ring (64 x 8 KiB = full 4096B CUDA param bank)
     *   144..207 : QMDV03_00 batch ring (64 x 4 KiB)
     *   208..271 : Pushbuffer batch ring (64 x 4 KiB)
     * Map extended control pages at GCL_CTRL_EXT_VA_BASE (PDE1[508]):
     *   PT[0..1] : Kernel code (4 MiB = 1024 x 4 KiB)
     *   PT[2]    : CB2 (64 KiB) + CB3 (64 KiB) */
    pt0[12] = GclMakePteSys(Hw->KernelSemBuf.Pa);
    for (i = 0; i < GCL_BATCH_SLOTS; i++) {
        pt0[16U  + i * 2U]      = GclMakePteSys(Hw->KernelCbBuf.Pa + (u64)(i * 2U) * GCL_PG);
        pt0[16U  + i * 2U + 1U] = GclMakePteSys(Hw->KernelCbBuf.Pa + (u64)(i * 2U + 1U) * GCL_PG);
        pt0[144U + i]           = GclMakePteSys(Hw->KernelQmdBuf.Pa  + (u64)i * GCL_PG);
        pt0[208U + i]           = GclMakePteSys(Hw->KernelPushBuf.Pa + (u64)i * GCL_PG);
    }
    {
        u64 *epde0 = (u64 *)Hw->CtrlExtPde0.Cpu;
        u64 *ept0  = (u64 *)Hw->CtrlExtPts[0].Cpu;
        u64 *ept1  = (u64 *)Hw->CtrlExtPts[1].Cpu;
        u64 *ept2  = (u64 *)Hw->CtrlExtPts[2].Cpu;
        pde1[GCL_CTRL_EXT_PDE1] = GclMakePdeSys(Hw->CtrlExtPde0.Pa);
        epde0[0U * 2U + 1U] = GclMakePdeSys(Hw->CtrlExtPts[0].Pa);
        epde0[1U * 2U + 1U] = GclMakePdeSys(Hw->CtrlExtPts[1].Pa);
        epde0[2U * 2U + 1U] = GclMakePdeSys(Hw->CtrlExtPts[2].Pa);
        for (i = 0; i < 512U; i++) {
            ept0[i] = GclMakePteSys(Hw->KernelCodeBuf.Pa + (u64)i * GCL_PG);
            ept1[i] = GclMakePteSys(Hw->KernelCodeBuf.Pa + (u64)(512U + i) * GCL_PG);
        }
        for (i = 0; i < GCL_CB2_PAGES; i++) {
            ept2[i] = GclMakePteSys(Hw->KernelCb2Buf.Pa + (u64)i * GCL_PG);
        }
        for (i = 0; i < GCL_CB3_PAGES; i++) {
            ept2[16U + i] = GclMakePteSys(Hw->KernelCb3Buf.Pa + (u64)i * GCL_PG);
        }
        for (i = 0; i < GCL_CB4_PAGES; i++) {
            ept2[32U + i] = GclMakePteSys(Hw->KernelCb4Buf.Pa + (u64)i * GCL_PG);
        }
        if (Hw->TexPoolBuf.Pa) {
            for (i = 0; i < GCL_TEX_POOL_PAGES; i++) {
                ept2[64U + i] = GclMakePteSys(Hw->TexPoolBuf.Pa + (u64)i * GCL_PG);
            }
        }
        for (i = 0; i < GCL_CODE_ARENA_CHUNKS; i++) {
            if (Hw->CodeArenaBuf[i].Pa && Hw->CodeArenaPts[i].Cpu) {
                u64 *apt = (u64 *)Hw->CodeArenaPts[i].Cpu;
                ULONG p;
                epde0[(3U + i) * 2U + 1U] = GclMakePdeSys(Hw->CodeArenaPts[i].Pa);
                for (p = 0; p < 512U; p++) {
                    apt[p] = GclMakePteSys(Hw->CodeArenaBuf[i].Pa + (u64)p * GCL_PG);
                }
            }
        }
    }

    /* Install PT[1..8] for zero-copy MDL DMA window (16 MiB) */
    {
        ULONG p;
        for (p = 0; p < GCL_STAGING_PT_COUNT; p++) {
            ULONG ptIdx = GCL_STAGING_PT_START + p;
            pde0[(2U + ptIdx) * 2U + 1U] = GclMakePdeSys(Hw->UserPts[ptIdx].Pa);
        }
        Hw->StagingVa = GCL_STAGING_VA_BASE;
    }

    /* Initialize GDDR6X VRAM physical free-list dynamically from GPU bounds & WPR2 top */
    RtlZeroMemory(Hw->VramSpans, sizeof(Hw->VramSpans));
    Hw->VramReady = FALSE;
    Hw->CodeArenaVidPa = 0ULL;
    Hw->GraphArenaVidPa = 0ULL;
    Hw->GraphArenaChunks = 0U;
    Hw->GraphArenaBytes = 0U;
    if (Hw->First > (256ULL << 20)) {
        ULONGLONG align2m = (2ULL << 20);
        ULONGLONG base = (256ULL << 20);
        ULONGLONG grEnd = (Hw->GrPa + Hw->GrBytes + (64ULL << 20) + (align2m - 1ULL)) & ~(align2m - 1ULL);
        ULONGLONG limit = (Hw->First & ~(align2m - 1ULL)) - (64ULL << 20);
        const ULONGLONG arenaBytes = (ULONGLONG)GCL_CODE_ARENA_CHUNKS * (ULONGLONG)GCL_CODE_ARENA_CHUNK_BYTES;
        const ULONGLONG cbConstBytes = (2ULL << 20); /* 2 MiB VRAM chunk for CB3 + CB4 */
        ULONG gChunks = GclGraphArenaChunksForVram(Hw->VramBytes);
        ULONGLONG graphBytes = (ULONGLONG)gChunks * (2ULL << 20); /* prebuilt QMD+CB0 */
        if (grEnd > base && grEnd < limit) base = grEnd;
        while (gChunks > 0U && limit <= base + arenaBytes + cbConstBytes + graphBytes + (16ULL << 20)) {
            gChunks = (gChunks > 32U) ? (gChunks - 32U) : 0U;
            graphBytes = (ULONGLONG)gChunks * (2ULL << 20);
        }
        if (gChunks > 0U && limit > base + arenaBytes + cbConstBytes + graphBytes + (16ULL << 20) && Hw->CtrlExtPde0.Cpu && Hw->CodeArenaStagePt.Cpu && Hw->CodeArenaBuf[0].Pa) {
            u64 *epde0 = (u64 *)Hw->CtrlExtPde0.Cpu;
            u64 *spt = (u64 *)Hw->CodeArenaStagePt.Cpu;
            u64 cbVidPa;
            ULONG ci, cp;
            Hw->CodeArenaVidPa = base;
            base += arenaBytes;
            cbVidPa = base;
            base += cbConstBytes;
            Hw->GraphArenaVidPa = base;
            Hw->GraphArenaChunks = gChunks;
            Hw->GraphArenaBytes = gChunks * (2U * 1024U * 1024U);
            base += graphBytes;
            Hw->GraphArenaHint = Hw->GraphArenaUsed = 0U;
            RtlZeroMemory(Hw->GraphArenaBits, sizeof(Hw->GraphArenaBits));
            epde0[19U * 2U + 1U] = GclMakePdeSys(Hw->CodeArenaStagePt.Pa);
            for (cp = 0; cp < 512U; cp++) {
                spt[cp] = GclMakePteSys(Hw->CodeArenaBuf[0].Pa + (u64)cp * GCL_PG);
            }
            for (ci = 0; ci < GCL_CODE_ARENA_CHUNKS; ci++) {
                u64 chunkPa = Hw->CodeArenaVidPa + (u64)ci * (u64)GCL_CODE_ARENA_CHUNK_BYTES;
                /* 2 MiB huge-page leaf directly in PDE0 (IS_PTE=1, zero 4K PT walks) */
                epde0[(3U + ci) * 2U + 0U] = GclMakePteVid(chunkPa);
                epde0[(3U + ci) * 2U + 1U] = 0ULL;
            }
            for (ci = 0; ci < Hw->GraphArenaChunks; ci++) {
                u64 chunkPa = Hw->GraphArenaVidPa + (u64)ci * (2ULL * 1024ULL * 1024ULL);
                /* 2 MiB huge-page leaf directly in PDE0 (IS_PTE=1, zero 4K PT walks) */
                epde0[(20U + ci) * 2U + 0U] = GclMakePteVid(chunkPa);
                epde0[(20U + ci) * 2U + 1U] = 0ULL;
            }
            if (Hw->CtrlExtPts[2].Cpu) {
                u64 *ept2 = (u64 *)Hw->CtrlExtPts[2].Cpu;
                for (cp = 0; cp < GCL_CB3_PAGES; cp++) {
                    ept2[16U + cp] = GclMakePteVid(cbVidPa + (u64)cp * GCL_PG);
                }
                for (cp = 0; cp < GCL_CB4_PAGES; cp++) {
                    ept2[32U + cp] = GclMakePteVid(cbVidPa + (u64)(GCL_CB3_MAX_BYTES) + (u64)cp * GCL_PG);
                }
                for (cp = 0; cp < 16U; cp++) {
                    ept2[48U + cp] = GclMakePteVid(cbVidPa + (u64)(GCL_CB3_MAX_BYTES + GCL_CB4_MAX_BYTES) + (u64)cp * GCL_PG);
                }
                Hw->CopyCodeReady = FALSE;
            }
        }
        if (limit > base + (16ULL << 20)) {
            Hw->VramFreeBase = base;
            Hw->VramFreeLimit = limit;
            Hw->VramSpans[0].StartPage = base / GCL_PG;
            Hw->VramSpans[0].CountPages = (limit - base) / GCL_PG;
            Hw->VramSpans[0].Used = TRUE;
            Hw->VramReady = TRUE;
        }
    }

    /* Split dynamic VA only, leaving physical VRAM and fixed control VAs
       unchanged. Use absolute page numbers in both allocators. Each
       boundary is a whole PDE1 (big) or PT (small). This reserves space
       for peer imports but does not establish a remote mapping. */
    {
    const ULONG slot = Hw->VaOrdinal % GCL_VA_PARTITIONS;
    const ULONG firstPt = GCL_USER_POOL_START_PAGE / 512U;
    const ULONG pts = GCL_MAX_USER_PTS - firstPt;
    const ULONG loPt = firstPt + pts * slot / GCL_VA_PARTITIONS;
    const ULONG hiPt = firstPt + pts * (slot + 1U) / GCL_VA_PARTITIONS;
    const ULONGLONG loBig = GCL_BIG_PDE1_COUNT * slot / GCL_VA_PARTITIONS;
    const ULONGLONG hiBig = GCL_BIG_PDE1_COUNT * (slot + 1U) / GCL_VA_PARTITIONS;
    RtlZeroMemory(Hw->BigVaSpans, sizeof(Hw->BigVaSpans));
    Hw->BigVaSpans[0].StartPage = loBig * 256ULL * 512ULL;
    Hw->BigVaSpans[0].CountPages = (hiBig - loBig) * 256ULL * 512ULL;
    Hw->BigVaSpans[0].Used = TRUE;

    /* Dynamic small-page range for this GPU. */
    RtlZeroMemory(Hw->FreeSpans, sizeof(Hw->FreeSpans));
    Hw->FreeSpans[0].Start = loPt * 512U;
    Hw->FreeSpans[0].Count = (hiPt - loPt) * 512U;
    }
    Hw->FreeSpans[0].Used  = TRUE;
    Hw->FreeSpanCount = 1;
    Hw->TotalMappedPages = 0;

    Hw->LastWindow = 0xFFFFFFFFU;
    Hw->DataDirty = TRUE;
    Hw->TlbDirty = TRUE;
    GclPublishUmState(Hw);
    {
        LARGE_INTEGER fq;
        KeQueryPerformanceCounter(&fq);
        Hw->QpcFreq = fq.QuadPart ? fq.QuadPart : 10000000LL;
    }
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);
    return 0;
}

#define GCL_LMEM_STACK_HEADROOM 0x240U /* cb[10] = 0x00fffdc0 = 0x01000000 - 0x240 */
static __inline u32 GclLmemHighSize(_In_ ULONG LmemBytes)
{
    if (LmemBytes == 0U) return 0U;
    return ((LmemBytes + GCL_LMEM_STACK_HEADROOM + 31U) & ~31U);
}

static __inline u32 GclMaxSmemBytesForBoot0(_In_ u32 Boot0)
{
    u32 chip = (Boot0 >> 20) & 0x1FFU;
    if (chip == 0x170U) return 167936U;                     /* GA100 (sm_80): 164 KiB */
    if (chip >= 0x180U && chip <= 0x18FU) return 233472U;   /* Hopper (sm_90): 228 KiB */
    if (chip >= 0x160U && chip <= 0x16FU) return 65536U;    /* Turing (sm_75): 64 KiB */
    return 102400U;                                         /* Ampere/Ada/Blackwell: 100 KiB */
}

static __inline u32 GclSassVersionForBoot0(_In_ u32 Boot0)
{
    u32 chip = (Boot0 >> 20) & 0x1FFU;
    if (chip >= 0x160U && chip <= 0x16FU) return 0x75U; /* Turing */
    if (chip == 0x170U) return 0x80U;                   /* GA100 */
    if (chip >= 0x172U && chip <= 0x17FU) return 0x86U; /* Ampere GA10x */
    if (chip >= 0x180U && chip <= 0x18FU) return 0x90U; /* Hopper */
    if (chip >= 0x190U && chip <= 0x19FU) return 0x89U; /* Ada Lovelace */
    if (chip >= 0x1B0U && chip <= 0x1BFU) return 0xC0U; /* Blackwell */
    return 0x86U;
}

static __inline u32 GclSmemCfgForBytes(_In_ u32 Bytes)
{
    if (Bytes > 167936U) return 58U; /* 228 KiB (Hopper) */
    if (Bytes > 102400U) return 42U; /* 164 KiB (GA100) */
    if (Bytes > 65536U)  return 26U; /* 100 KiB */
    if (Bytes > 32768U)  return 17U; /* 64 KiB */
    if (Bytes > 16384U)  return 9U;  /* 32 KiB */
    if (Bytes > 8192U)   return 5U;  /* 16 KiB */
    if (Bytes > 0U)      return 3U;  /* 8 KiB */
    return 1U;                       /* 0 KiB */
}

static __inline u32 GclUnpackRegs(_In_ u32 Packed, _Out_ u32 *OutBarriers, _Out_ u32 *OutCarveHint)
{
    u32 r = Packed & 0xFFU;
    u32 bar = (Packed >> 8) & 0x1FU;
    if (r < 16U) r = 16U;
    if (bar == 0U) bar = 1U;
    if (bar > 16U) bar = 16U;
    if (OutBarriers) *OutBarriers = bar;
    if (OutCarveHint) *OutCarveHint = (Packed >> 13) & 0x7U;
    return r;
}

static __inline void GclApplyQmdPrefetch(_Inout_ u32 *Qmd, _In_ u64 CodeVa, _In_ u32 CodeBytes)
{
    if (CodeVa != 0ULL && CodeBytes > 0U) {
        u32 pfUnits = (CodeBytes + 255U) >> 8;
        if (pfUnits > 0x1FFU) pfUnits = 0x1FFU;
        Qmd[8] = (u32)(CodeVa >> 8);              /* PROGRAM_PREFETCH_ADDR_LOWER_SHIFTED (287:256) */
        Qmd[51] |= ((u32)(CodeVa >> 40) & 0x1FFU) /* PROGRAM_PREFETCH_ADDR_UPPER_SHIFTED (1640:1632) */
                | ((pfUnits & 0x1FFU) << 9);      /* PROGRAM_PREFETCH_SIZE (1649:1641), TYPE=0 LAUNCH */
    }
}


static __inline u32 GclCalcSmemTargetCfgEx(_In_ u32 Boot0, _In_ u32 SmemAligned, _In_ u32 Regs, _In_ u32 Bx, _In_ u32 By, _In_ u32 Bz, _In_ u32 CarveHint)
{
    u32 chip = (Boot0 >> 20) & 0x1FFU;
    u32 maxSmem = GclMaxSmemBytesForBoot0(Boot0);
    u32 maxThr = 1536U, maxBlk = 16U;
    u32 threads, ctasByThr, regsPerCta, ctasByReg, maxCtas, wantBytes, minCfg, hintCfg;
    if (chip == 0x170U || (chip >= 0x180U && chip <= 0x18FU)) { maxThr = 2048U; maxBlk = 32U; }
    else if ((chip >= 0x192U && chip <= 0x197U) || (chip >= 0x1B0U && chip <= 0x1BFU)) { maxThr = 1536U; maxBlk = 24U; }
    else if (chip >= 0x160U && chip <= 0x16FU) { maxThr = 1024U; maxBlk = 16U; }
    minCfg = GclSmemCfgForBytes(SmemAligned);
    if (CarveHint >= 1U && CarveHint <= 6U) {
        switch (CarveHint) {
            case 1U: hintCfg = 1U; break;
            case 2U: hintCfg = 3U; break;
            case 3U: hintCfg = 5U; break;
            case 4U: hintCfg = 9U; break;
            case 5U: hintCfg = 17U; break;
            default: hintCfg = GclSmemCfgForBytes(maxSmem); break;
        }
        return (hintCfg >= minCfg) ? hintCfg : minCfg;
    }
    {
        u32 floorCfg = (maxSmem >= 102400U) ? 17U : ((maxSmem >= 65536U) ? 9U : 1U);
        u32 maxCfg = GclSmemCfgForBytes(maxSmem);
        u32 resCfg;
        if (SmemAligned == 0U) {
            resCfg = floorCfg;
        } else {
            threads = (Bx ? Bx : 1U) * (By ? By : 1U) * (Bz ? Bz : 1U);
            if (threads == 0U) threads = 1U;
            ctasByThr = maxThr / threads;
            if (ctasByThr < 1U) ctasByThr = 1U;
            if (ctasByThr > maxBlk) ctasByThr = maxBlk;
            regsPerCta = ((Regs + 7U) & ~7U) * ((threads + 31U) & ~31U);
            ctasByReg = regsPerCta ? (65536U / regsPerCta) : maxBlk;
            if (ctasByReg < 1U) ctasByReg = 1U;
            maxCtas = (ctasByThr < ctasByReg) ? ctasByThr : ctasByReg;
            wantBytes = SmemAligned * maxCtas;
            if (wantBytes > maxSmem) wantBytes = maxSmem;
            resCfg = GclSmemCfgForBytes(wantBytes);
        }
        if (resCfg < floorCfg) resCfg = floorCfg;
        if (resCfg > maxCfg) resCfg = maxCfg;
        return resCfg;
    }
}

static NTSTATUS GclHwAllocVramTop(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONGLONG *PhysBaseOut,
    _Out_ ULONG *PageCountOut);

VOID GclHwReleaseLocalMem(_Inout_ GCL_HW_CTX *Hw)
{
    NTSTATUS wst;
    if (!Hw || !Hw->HwReady || Hw->LocalMemVa == 0ULL || Hw->LocalMemPages == 0U) return;
    wst = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(wst)) return;
    GclHwFreeVram(Hw, Hw->LocalMemVa, Hw->LocalMemPhys, Hw->LocalMemPages);
    Hw->LocalMemVa = 0ULL;
    Hw->LocalMemPhys = 0ULL;
    Hw->LocalMemPages = 0U;
    Hw->LocalMemPerTpc = 0ULL;
    Hw->LocalMemPerThread = 0U;
    Hw->PushInit = FALSE;
    Hw->Qmd0Init = FALSE;
    Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
    Hw->LastGraphHandle = 0U;
    GclPublishUmState(Hw);
}

static ULONG GclQueryTotalTpcs(_In_ const GCL_HW_CTX *Hw)
{
    if (Hw && Hw->Bar0 && Hw->Bar0Len >= 0x100000U) {
        u32 numGpcs = MmioR32((GCL_HW_CTX *)Hw, 0x022430U) & 0x1fU;
        u32 tpcPerGpc = MmioR32((GCL_HW_CTX *)Hw, 0x022434U) & 0x1fU;
        if (numGpcs > 0U && numGpcs <= 16U && tpcPerGpc > 0U && tpcPerGpc <= 16U) {
            return numGpcs * tpcPerGpc;
        }
    }
    return 0U;
}

static ULONGLONG GclMaxWarpsPerSmForBoot0(_In_ u32 Boot0)
{
    u32 chip = (Boot0 >> 20) & 0x1ffU;
    if (chip == 0x170U || (chip >= 0x180U && chip <= 0x18fU)) return 64ULL; /* GA100 / Hopper: 2048 thr */
    if (chip >= 0x160U && chip <= 0x16fU) return 32ULL;                    /* Turing: 1024 thr */
    return 48ULL;                                                          /* Ampere GA10x / Ada / Blackwell: 1536 thr */
}

static NTSTATUS GclHwEnsureLocalMem(_Inout_ GCL_HW_CTX *Hw, _In_ ULONG MaxLmemBytes)
{
    ULONG perThread;
    ULONGLONG perWarp, perTpc, warpsPerSm, needTpcs, totalBytes;
    ULONGLONG newVa = 0ULL, newPhys = 0ULL;
    ULONG newPages = 0U;
    ULONG hwTpcs;
    NTSTATUS st = STATUS_INSUFFICIENT_RESOURCES;
    NTSTATUS wst;
    BOOLEAN freedOld = FALSE;

    if (MaxLmemBytes == 0U) return STATUS_SUCCESS;
    if (MaxLmemBytes > 0x00fffda0U) return STATUS_INVALID_PARAMETER;
    ULONG minPerThread = GclLmemHighSize(MaxLmemBytes);
    if (Hw->LocalMemVa != 0ULL && Hw->LocalMemPerThread >= minPerThread) {
        return STATUS_SUCCESS;
    }
    /* Pre-size initial SLM pool to >=1536 B/thread (~189 MiB on 42 TPCs, < old 64-TPC
     * 1024 B pool of 192 MiB) so subsequent larger-frame kernels stay on async UM GPFIFO
     * instead of stalling live non-blocking spin-wait graphs during reallocation.
     * Under tight VRAM pressure, fall back to exact minPerThread (>=2 MiB aligned). */
    perThread = (minPerThread < 1536U) ? 1536U : minPerThread;
    if (!Hw->HwReady || !Hw->VramReady) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    wst = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(wst)) return wst;

    /* 32 threads/warp (512B aligned), arch warps/SM, 2 SM/TPC (1 on Turing), 32 KiB aligned */
    warpsPerSm = GclMaxWarpsPerSmForBoot0(Hw->Boot0);
    hwTpcs = GclQueryTotalTpcs(Hw);
    needTpcs = hwTpcs ? (ULONGLONG)hwTpcs : 64ULL;
    for (;;) {
        u32 chip = (Hw->Boot0 >> 20) & 0x1ffU;
        ULONGLONG smPerTpc = (chip >= 0x160U) ? 2ULL : 1ULL;
        perWarp = ((ULONGLONG)perThread * 32ULL + 0x1ffULL) & ~0x1ffULL;
        perTpc = (perWarp * warpsPerSm * smPerTpc + 0x7fffULL) & ~0x7fffULL;
        totalBytes = (perTpc * needTpcs + 0x1fffffULL) & ~0x1fffffULL;
        /* Keep LocalMemVa 2 MiB aligned; use 18 MiB minimum for pre-sized pool, 2 MiB under tight VRAM. */
        if (perThread > minPerThread) {
            if (totalBytes < 0x01200000ULL) totalBytes = 0x01200000ULL;
        } else {
            if (totalBytes < 0x00200000ULL) totalBytes = 0x00200000ULL;
        }
        /* Allocate new backing BEFORE freeing old so failure preserves existing LocalMemVa. */
        st = GclHwAllocVramTop(Hw, totalBytes, &newVa, &newPhys, &newPages);
        if (!NT_SUCCESS(st) && perThread > minPerThread) {
            perThread = minPerThread;
            continue;
        }
        {
            ULONG exactPerThread = (MaxLmemBytes + 255U) & ~255U;
            if (exactPerThread < 256U) exactPerThread = 256U;
            if (!NT_SUCCESS(st) && perThread > exactPerThread) {
                perThread = exactPerThread;
                continue;
            }
        }
        if (!NT_SUCCESS(st) && Hw->LocalMemVa != 0ULL && Hw->LocalMemPages != 0U && !freedOld) {
            GclHwFreeVram(Hw, Hw->LocalMemVa, Hw->LocalMemPhys, Hw->LocalMemPages);
            Hw->LocalMemVa = 0ULL;
            Hw->LocalMemPhys = 0ULL;
            Hw->LocalMemPages = 0U;
            Hw->LocalMemPerTpc = 0ULL;
            Hw->LocalMemPerThread = 0U;
            Hw->PushInit = FALSE;
            Hw->Qmd0Init = FALSE;
            Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
            Hw->LastGraphHandle = 0U;
            freedOld = TRUE;
            st = GclHwAllocVramTop(Hw, totalBytes, &newVa, &newPhys, &newPages);
        }
        break;
    }
    if (!NT_SUCCESS(st)) {
        if (freedOld) GclPublishUmState(Hw);
        return st;
    }
    if (!freedOld && Hw->LocalMemVa != 0ULL && Hw->LocalMemPages != 0U) {
        GclHwFreeVram(Hw, Hw->LocalMemVa, Hw->LocalMemPhys, Hw->LocalMemPages);
    }

    Hw->LocalMemVa = newVa;
    Hw->LocalMemPhys = newPhys;
    Hw->LocalMemPages = newPages;
    Hw->LocalMemPerTpc = perTpc;
    Hw->LocalMemPerThread = perThread;
    Hw->PushInit = FALSE;
    Hw->Qmd0Init = FALSE;
    Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
    Hw->LastGraphHandle = 0U;
    Hw->DataDirty = TRUE;
    GclPublishUmState(Hw);
    return STATUS_SUCCESS;
}

static __inline u32 GclComputeClassForBoot0(_In_ u32 Boot0)
{
    u32 arch = (Boot0 >> 20) & 0x1ffU;
    if (arch >= 0x1b0U) return 0xcdc0U; /* Blackwell */
    if (arch >= 0x190U) return 0xc9c0U; /* Ada Lovelace */
    if (arch >= 0x180U) return 0xcbc0U; /* Hopper */
    if (arch == 0x170U) return 0xc6c0U; /* Ampere GA100 */
    if (arch >= 0x171U) return 0xc7c0U; /* Ampere GA10x */
    if (arch >= 0x160U) return 0xc5c0U; /* Turing */
    return 0xc7c0U;
}
static __inline u32 GclCopyClassForBoot0(_In_ u32 Boot0)
{
    u32 arch = (Boot0 >> 20) & 0x1ffU;
    if (arch >= 0x1b0U) return 0xc9b5U; /* Blackwell */
    if (arch >= 0x190U) return 0xc7b5U; /* Ada Lovelace */
    if (arch >= 0x180U) return 0xc8b5U; /* Hopper */
    if (arch == 0x170U) return 0xc6b5U; /* Ampere GA100 */
    if (arch >= 0x171U) return 0xc7b5U; /* Ampere GA10x */
    if (arch >= 0x160U) return 0xc5b5U; /* Turing */
    return 0xc7b5U;
}
static VOID GclEmitCe2Acquire(_Inout_ GCL_HW_CTX *Hw, _Inout_ u32 *Push, _Inout_ ULONG *Nw)
{
    if (Hw->Ce2Ready && Hw->Ce2PendingTag != 0U && (INT32)(Hw->Ce2PendingTag - Hw->Ce2SyncedOnGrTag) > 0 && Hw->KernelSemBuf.Cpu) {
        volatile u32 *ce2Sem = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380);
        if ((INT32)(*ce2Sem - Hw->Ce2PendingTag) >= 0) {
            Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
            Hw->Ce2PendingTag = 0U;
        } else {
            u64 vaCe2Sem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + 0x380ULL;
            ULONG n = *Nw;
            Push[n++] = (1U << 29) | (5U << 16) | (0U << 13) | (0x5cU >> 2);
            Push[n++] = (u32)vaCe2Sem;
            Push[n++] = (u32)(vaCe2Sem >> 32) & 0xFFU;
            Push[n++] = Hw->Ce2PendingTag;
            Push[n++] = 0U;
            Push[n++] = 0x00001003U;
            *Nw = n;
            Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
        }
    }
}

static ULONG GclEmitComputePush(_Inout_ GCL_HW_CTX *Hw, _Out_writes_(64) u32 *Push, _In_ u64 VaQmd)
{
    ULONG nw = 0U;
    BOOLEAN needState = (!Hw->ChannelStateInit ||
                         Hw->ChannelStateLmemVa != Hw->LocalMemVa ||
                         Hw->ChannelStateLmemTpc != Hw->LocalMemPerTpc ||
                         Hw->ChannelStateTexGen != Hw->TexPoolGen) ? TRUE : FALSE;
    GclEmitCe2Acquire(Hw, Push, &nw);
    if (needState) {
        Push[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x000U >> 2);
        Push[nw++] = Hw->ComputeClass ? Hw->ComputeClass : 0xc7c0U;
        Push[nw++] = (1U << 29) | (2U << 16) | (1U << 13) | (0x2a0U >> 2);
        Push[nw++] = 0U;
        Push[nw++] = 0xfe000000U;
        Push[nw++] = (1U << 29) | (2U << 16) | (1U << 13) | (0x7b0U >> 2);
        Push[nw++] = 0U;
        Push[nw++] = 0xff000000U;
        if (Hw->LocalMemVa != 0ULL) {
            Push[nw++] = (1U << 29) | (2U << 16) | (1U << 13) | (0x790U >> 2);
            Push[nw++] = (u32)(Hw->LocalMemVa >> 32) & 0x1ffffU;
            Push[nw++] = (u32)Hw->LocalMemVa;
            Push[nw++] = (1U << 29) | (3U << 16) | (1U << 13) | (0x2e4U >> 2);
            Push[nw++] = (u32)(Hw->LocalMemPerTpc >> 32) & 0xffU;
            Push[nw++] = (u32)Hw->LocalMemPerTpc;
            Push[nw++] = 0xffU;
        }
        if (Hw->TexPoolBuf.Pa) {
            /* NVC7C0_SET_TEX_SAMPLER_POOL_A (0x155c) & NVC7C0_SET_TEX_HEADER_POOL_A (0x1574) */
            Push[nw++] = (1U << 29) | (3U << 16) | (1U << 13) | (0x155cU >> 2);
            Push[nw++] = (u32)(GCL_TSC_VA >> 32);
            Push[nw++] = (u32)GCL_TSC_VA;
            Push[nw++] = 255U;
            Push[nw++] = (1U << 29) | (3U << 16) | (1U << 13) | (0x1574U >> 2);
            Push[nw++] = (u32)(GCL_TIC_VA >> 32);
            Push[nw++] = (u32)GCL_TIC_VA;
            Push[nw++] = 1023U;
            Push[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x0244U >> 2);
            Push[nw++] = 0U;
            Push[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x1424U >> 2);
            Push[nw++] = 0U;
        }
        Hw->ChannelStateInit = TRUE;
        Hw->ChannelStateLmemVa = Hw->LocalMemVa;
        Hw->ChannelStateLmemTpc = Hw->LocalMemPerTpc;
        Hw->ChannelStateTexGen = Hw->TexPoolGen;
    }
    Push[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x2b4U >> 2);
    Push[nw++] = (u32)(VaQmd >> 8);
    Push[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x2c0U >> 2);
    Push[nw++] = 3U;
    return nw;
}

static ULONG GclEmitChannelState(_Inout_ GCL_HW_CTX *Hw, _Out_writes_(32) u32 *Push)
{
    ULONG nw = 0U;
    Push[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x000U >> 2);
    Push[nw++] = Hw->ComputeClass ? Hw->ComputeClass : 0xc7c0U;
    Push[nw++] = (1U << 29) | (2U << 16) | (1U << 13) | (0x2a0U >> 2);
    Push[nw++] = 0U;
    Push[nw++] = 0xfe000000U;
    Push[nw++] = (1U << 29) | (2U << 16) | (1U << 13) | (0x7b0U >> 2);
    Push[nw++] = 0U;
    Push[nw++] = 0xff000000U;
    if (Hw->LocalMemVa != 0ULL) {
        Push[nw++] = (1U << 29) | (2U << 16) | (1U << 13) | (0x790U >> 2);
        Push[nw++] = (u32)(Hw->LocalMemVa >> 32) & 0x1ffffU;
        Push[nw++] = (u32)Hw->LocalMemVa;
        Push[nw++] = (1U << 29) | (3U << 16) | (1U << 13) | (0x2e4U >> 2);
        Push[nw++] = (u32)(Hw->LocalMemPerTpc >> 32) & 0xffU;
        Push[nw++] = (u32)Hw->LocalMemPerTpc;
        Push[nw++] = 0xffU;
    }
    if (Hw->TexPoolBuf.Pa) {
        Push[nw++] = (1U << 29) | (3U << 16) | (1U << 13) | (0x155cU >> 2);
        Push[nw++] = (u32)(GCL_TSC_VA >> 32);
        Push[nw++] = (u32)GCL_TSC_VA;
        Push[nw++] = 255U;
        Push[nw++] = (1U << 29) | (3U << 16) | (1U << 13) | (0x1574U >> 2);
        Push[nw++] = (u32)(GCL_TIC_VA >> 32);
        Push[nw++] = (u32)GCL_TIC_VA;
        Push[nw++] = 1023U;
        Push[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x0244U >> 2);
        Push[nw++] = 0U;
        Push[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x1424U >> 2);
        Push[nw++] = 0U;
    }
    Hw->ChannelStateInit = TRUE;
    Hw->ChannelStateLmemVa = Hw->LocalMemVa;
    Hw->ChannelStateLmemTpc = Hw->LocalMemPerTpc;
    Hw->ChannelStateTexGen = Hw->TexPoolGen;
    return nw;
}

static VOID GclPublishUmState(_Inout_ GCL_HW_CTX *Hw);
VOID GclHwPublishUmState(_Inout_ GCL_HW_CTX *Hw)
{
    GclPublishUmState(Hw);
}

static VOID GclPublishUmState(_Inout_ GCL_HW_CTX *Hw)
{
    GclSyncFromUmState(Hw);
    if (Hw->KernelSemBuf.Cpu) {
        volatile u32 *umState = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x100);
        u32 blocked = (Hw->TlbDirty ? 1U : 0U) |
                      (Hw->DataDirty ? 2U : 0U);
        if (Hw->HwReady && Hw->ApAddr[1] != 0ULL && Hw->LastWindow == 0xFFFFFFFFU) {
            u32 selUserd = (u32)((Hw->ApAddr[1] & ~(u64)(1048576ULL - 1ULL)) >> 16);
            MmioW32(Hw, GCL_WINDOW, selUserd);
            if (MmioR32(Hw, GCL_WINDOW) == selUserd) {
                Hw->LastWindow = selUserd;
            }
        }
        umState[0] = Hw->NextTag;
        umState[1] = Hw->Put;
        umState[3] = Hw->LastWindow;
        umState[4] = blocked;
        umState[5] = Hw->NextBank & 1U;
        umState[6] = Hw->BankTag[0];
        umState[7] = Hw->BankTag[1];
        umState[8] = Hw->PendingTag;
        umState[9] = Hw->Cb3Bytes;
        umState[10] = Hw->Cb4Bytes;
        umState[11] = (Hw->CeReady && !Hw->CeDisabled) ? 1U : 0U;
        umState[12] = (u32)Hw->LocalMemVa;
        umState[13] = (u32)(Hw->LocalMemVa >> 32);
        umState[14] = (u32)Hw->LocalMemPerTpc;
        umState[15] = (u32)(Hw->LocalMemPerTpc >> 32);
        umState[16] = Hw->LocalMemPerThread;
        umState[17] = Hw->Ce2PendingTag;
        umState[18] = Hw->Ce2SyncedOnGrTag;
        umState[19] = (Hw->Ce2Ready && !Hw->Ce2Disabled) ? (1U | (Hw->Ce2Runlist << 8)) : 0U;
        umState[20] = Hw->ComputeClass ? Hw->ComputeClass : 0xc7c0U;
        umState[21] = Hw->CopyCodeReady ? GclHwCopyRegs() : 0U;
        umState[22] = (u32)GCL_COPY_EXT_VA;
        umState[23] = (u32)(GCL_COPY_EXT_VA >> 32);
        umState[24] = Hw->TexPoolBuf.Pa ? (1U | (Hw->TexPoolGen << 1)) : 0U;
        umState[25] = Hw->NvdecReady ? (1U | ((Hw->NvdecRunlist & 0xffU) << 8) | ((Hw->NvdecClass & 0xffffU) << 16)) : 0U;
        umState[26] = Hw->NvdecDb;
        umState[27] = Hw->NvencReady ? (1U | ((Hw->NvencRunlist & 0xffU) << 8) | ((Hw->NvencClass & 0xffffU) << 16)) : 0U;
        umState[28] = Hw->NvencDb;
        umState[29] = GclMaxSmemBytesForBoot0(Hw->Boot0);
        umState[30] = (Hw->ChannelStateInit &&
                       Hw->ChannelStateLmemVa == Hw->LocalMemVa &&
                       Hw->ChannelStateLmemTpc == Hw->LocalMemPerTpc &&
                       Hw->ChannelStateTexGen == Hw->TexPoolGen) ? 1U : 0U;
        umState[31] = Hw->LastReleaseWfi ? 1U : 0U;
        KeMemoryBarrier();
        umState[2] = 0U;
    }
}

static VOID GclSyncFromUmState(_Inout_ GCL_HW_CTX *Hw)
{
    if (Hw->KernelSemBuf.Cpu) {
        volatile u32 *umState = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x100);
        if (umState[4] & 2U) Hw->DataDirty = TRUE;
        if (umState[2] == 1U) {
            u32 umTag = umState[0];
            u32 umPend = umState[8];
            KeMemoryBarrier();
            if ((INT32)(umTag - Hw->NextTag) > 0) Hw->NextTag = umTag;
            Hw->Put = umState[1] & 511U;
            Hw->NextBank = umState[5] & 1U;
            Hw->BankTag[0] = umState[6];
            Hw->BankTag[1] = umState[7];
            if (umState[4] & 2U) Hw->DataDirty = TRUE;
            if (umState[18] && (!Hw->Ce2SyncedOnGrTag || (INT32)(umState[18] - Hw->Ce2SyncedOnGrTag) > 0)) {
                Hw->Ce2SyncedOnGrTag = umState[18];
            }
            if (umPend && (!Hw->PendingTag || (INT32)(umPend - Hw->PendingTag) > 0)) {
                Hw->PendingTag = umPend;
            }
            if (umState[30] == 1U && !Hw->ChannelStateInit) {
                Hw->ChannelStateInit = TRUE;
                Hw->ChannelStateLmemVa = Hw->LocalMemVa;
                Hw->ChannelStateLmemTpc = Hw->LocalMemPerTpc;
                Hw->ChannelStateTexGen = Hw->TexPoolGen;
            }
            Hw->LastReleaseWfi = (umState[31] == 1U) ? TRUE : FALSE;
            Hw->Qmd0Init = FALSE;
            Hw->PushInit = FALSE;
            Hw->LastGraphHandle = 0U;
            KeMemoryBarrier();
            umState[2] = 0U;
        }
    }
}

static VOID GclCaptureHangDiag(_Inout_ GCL_HW_CTX *Hw, _In_ u32 WaitTag, _In_ u32 SemVal)
{
    u64 paUserd = Hw->ApAddr[1];
    u32 selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    u32 offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    u32 gpGet = 0U, gpPut = 0U;
    if (Hw->Bar0 && Hw->Bar0Len >= 0x410000U) {
        if (Hw->LastWindow != selUserd) {
            MmioW32(Hw, GCL_WINDOW, selUserd);
            Hw->LastWindow = selUserd;
        }
        gpGet = MmioR32(Hw, offUserd + GCL_GP_GET);
        gpPut = MmioR32(Hw, offUserd + GCL_GP_PUT);
        Hw->HangDiag[0] = MmioR32(Hw, 0x100cf8U); /* GA102 NV_PFB_PRI_MMU_FAULT_STATUS */
        Hw->HangDiag[1] = MmioR32(Hw, 0x100e30U); /* NR_FAULT_PUT */
        Hw->HangDiag[2] = MmioR32(Hw, 0x100e2cU); /* NR_FAULT_GET */
        Hw->HangDiag[3] = MmioR32(Hw, 0x100e24U); /* NR_FAULT_LO */
        Hw->HangDiag[4] = MmioR32(Hw, 0x100e28U); /* NR_FAULT_HI */
        Hw->HangDiag[5] = MmioR32(Hw, 0x100e34U); /* NR_FAULT_SIZE */
        Hw->HangDiag[6] = MmioR32(Hw, 0x400100U); /* PGRAPH_INTR */
        Hw->HangDiag[7] = MmioR32(Hw, 0x400700U); /* PGRAPH_STATUS */
        {
            ULONG mi;
            for (mi = 0U; mi < 16U; mi++) {
                Hw->HangMmu[mi] = MmioR32(Hw, 0x100e20U + mi * 4U);
            }
            for (mi = 0U; mi < 8U; mi++) {
                Hw->HangMmu[16U + mi] = MmioR32(Hw, 0x100cf0U + mi * 4U);
            }
        }
    }
    Hw->HangDiag[8]  = WaitTag;
    Hw->HangDiag[9]  = SemVal;
    Hw->HangDiag[10] = (gpGet & 0xFFFFU) | ((gpPut & 0xFFFFU) << 16);
    Hw->HangDiag[11] = (Hw->Put & 0xFFFFU) | ((Hw->LastGraphHandle & 0xFFFFU) << 16);
    Hw->HangDiag[12] = Hw->BankTag[0];
    Hw->HangDiag[13] = Hw->BankTag[1];
    Hw->HangDiag[14] = Hw->Ce2PendingTag;
    Hw->HangDiag[15] = Hw->KernelSemBuf.Cpu ? *(volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380) : 0U;
    Hw->PendingSemVal = ((u64)gpGet << 32) | (u64)SemVal;
    if (Hw->ImageBuf.Cpu) {
        u64 *ring = (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
        u32 gi = gpGet & 511U;
        Hw->HangRing[0] = ring[(gi + 511U) & 511U];
        Hw->HangRing[1] = ring[gi];
        Hw->HangRing[2] = ring[(gi + 1U) & 511U];
        RtlZeroMemory(Hw->HangPush, sizeof(Hw->HangPush));
        if (Hw->KernelPushBuf.Cpu) {
            /* When gpGet == gpPut, the last fetched entry is HangRing[0] (gpGet - 1), not HangRing[1]. */
            u64 targetRing = (gpGet == gpPut) ? Hw->HangRing[0] : Hw->HangRing[1];
            u64 pva = targetRing & 0x000000ffffffffffULL;
            u64 pbase = GCL_CTRL_VA_BASE + 208ULL * GCL_PG;
            u64 pend = pbase + (u64)GCL_BATCH_SLOTS * GCL_PG;
            if (pva >= pbase && (pva + 32ULL) <= pend) {
                RtlCopyMemory(Hw->HangPush, Hw->KernelPushBuf.Cpu + (SIZE_T)(pva - pbase), sizeof(Hw->HangPush));
            }
        }
    }
}

static NTSTATUS GclWaitTagLocked(_Inout_ GCL_HW_CTX *Hw, _In_ u32 WaitTag);
static NTSTATUS GclWaitPendingLocked(_Inout_ GCL_HW_CTX *Hw);
static LONG GclExecutePendingKernel(_In_ GCL_HW_CTX *Hw)
{
    ULONG count = Hw->PendingBatchCount ? Hw->PendingBatchCount : 1U;
    u64 vaCode = GCL_CODE_EXT_VA;
    u64 vaCb2  = GCL_CB2_EXT_VA;
    u64 vaSem  = GCL_CTRL_VA_BASE + 12ULL * GCL_PG;
    volatile u32 *sem = (volatile u32 *)Hw->KernelSemBuf.Cpu;
    u64 *ring = (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
    u32 tag;
    u32 nextPut;
    BOOLEAN useMeta = (Hw->PendingMeta != NULL);
    ULONG bank = 0U;
    ULONG slotBase = 0U;
    if (count > GCL_BATCH_SLOTS) count = GCL_BATCH_SLOTS;
    GclSyncFromUmState(Hw);
    if (!Hw->PendingLaunch) {
        return -22;
    }
    if (useMeta && count <= (GCL_BATCH_SLOTS / 2U)) {
        bank = Hw->NextBank & 1U;
        Hw->NextBank = bank ^ 1U;
        slotBase = bank * (GCL_BATCH_SLOTS / 2U);
        if (Hw->BankTag[bank]) {
            NTSTATUS wst = GclWaitTagLocked(Hw, Hw->BankTag[bank]);
            if (!NT_SUCCESS(wst)) return -110;
            Hw->BankTag[bank] = 0U;
            if (Hw->PendingTag && (INT32)(*sem - Hw->PendingTag) >= 0) {
                Hw->PendingTag = 0U;
            }
        }
    } else if (Hw->PendingTag) {
        NTSTATUS wst = GclWaitTagLocked(Hw, Hw->PendingTag);
        if (!NT_SUCCESS(wst)) return -110;
        Hw->PendingTag = 0U;
        Hw->BankTag[0] = 0U;
        Hw->BankTag[1] = 0U;
    }
    Hw->LastGraphHandle = 0U;
    u32 prevTag = Hw->PendingTag;
    tag = ++Hw->NextTag;
    nextPut = Hw->Put;
    u64 paUserd = Hw->ApAddr[1];
    u32 selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    u32 offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    u64 deadline;
    u64 qpcFreq = Hw->QpcFreq ? (u64)Hw->QpcFreq : 10000000ULL;
    ULONG s, spins = 0U;
    u32 *push = (u32 *)(Hw->KernelPushBuf.Cpu + (SIZE_T)bank * GCL_PG);
    ULONG pushWords = 12U;

    if (!tag) tag = ++Hw->NextTag;
    BOOLEAN codeChanged = FALSE;
    {
        ULONG maxLmem = 0U;
        for (s = 0; s < count; s++) {
            if (Hw->PendingLaunch[s].lmem_bytes > maxLmem) {
                maxLmem = Hw->PendingLaunch[s].lmem_bytes;
            }
        }
        if (maxLmem > 0U && !NT_SUCCESS(GclHwEnsureLocalMem(Hw, maxLmem))) {
            return -12;
        }
    }
    if (!useMeta) {
        if (!Hw->PendingCode || Hw->PendingCodeBytes == 0 || Hw->PendingCodeBytes > GCL_CODE_MAX_BYTES) {
            return -22;
        }
        codeChanged = (Hw->PendingCode != Hw->LastCodePtr || Hw->PendingCodeBytes != Hw->LastCodeBytes);
        if (codeChanged) {
            RtlCopyMemory(Hw->KernelCodeBuf.Cpu, Hw->PendingCode, Hw->PendingCodeBytes);
            if (Hw->PendingCodeBytes < Hw->LastCodeBytes) {
                RtlZeroMemory(Hw->KernelCodeBuf.Cpu + Hw->PendingCodeBytes, Hw->LastCodeBytes - Hw->PendingCodeBytes);
            }
            Hw->LastCodePtr = Hw->PendingCode;
            Hw->LastCodeBytes = Hw->PendingCodeBytes;
        }
        if (Hw->PendingCb2 && Hw->PendingCb2Bytes > 0 && Hw->PendingCb2Bytes <= GCL_CB2_MAX_BYTES) {
            if (Hw->PendingCb2 != Hw->LastCb2Ptr || Hw->PendingCb2Bytes != Hw->LastCb2Bytes) {
                RtlZeroMemory(Hw->KernelCb2Buf.Cpu, GCL_CB2_MAX_BYTES);
                RtlCopyMemory(Hw->KernelCb2Buf.Cpu, Hw->PendingCb2, Hw->PendingCb2Bytes);
                Hw->LastCb2Ptr = Hw->PendingCb2;
                Hw->LastCb2Bytes = Hw->PendingCb2Bytes;
            }
        }
    }

    for (s = 0; s < count; s++) {
        const GCL6_LAUNCH_EX *l = &Hw->PendingLaunch[s];
        ULONG slot = slotBase + s;
        u64 vaCb   = GCL_CTRL_VA_BASE + (16ULL  + (u64)slot * GCL_CB_SLOT_PAGES) * GCL_PG;
        u64 vaQmd  = GCL_CTRL_VA_BASE + (144ULL + (u64)slot) * GCL_PG;
        u32 *cb   = (u32 *)(Hw->KernelCbBuf.Cpu   + (SIZE_T)slot * GCL_CB_SLOT_BYTES);
        u32 *qmd  = (u32 *)(Hw->KernelQmdBuf.Cpu  + (SIZE_T)slot * GCL_PG);
        u32 barriers = 1U, carveHint = 0U;
        u32 regs = GclUnpackRegs(l->regs, &barriers, &carveHint);
        u32 maxSmemCfg = GclSmemCfgForBytes(GclMaxSmemBytesForBoot0(Hw->Boot0));
        u32 smemAligned = (l->shared_bytes + 255U) & ~255U;
        u32 lmemAligned = GclLmemHighSize(l->lmem_bytes);
        u32 smemCfg = GclSmemCfgForBytes(smemAligned);
        u32 targetSmemCfg = GclCalcSmemTargetCfgEx(Hw->Boot0, smemAligned, regs, l->block[0], l->block[1], l->block[2], carveHint);
        BOOLEAN fastQmd0 = (bank == 0U && count == 1U && s == 0U && Hw->Qmd0Init &&
            l->lmem_bytes == 0U &&
            (!useMeta ? !codeChanged
                      : (Hw->PendingMeta[0].Cb2Va == 0ULL && Hw->LastCb2Bytes == 0U &&
                         Hw->LastCodeVa != 0ULL && Hw->LastCodeVa == Hw->PendingMeta[0].CodeVa)));

        RtlZeroMemory(cb, 0x160);
        cb[0] = l->block[0] ? l->block[0] : 1U;
        cb[1] = l->block[1] ? l->block[1] : 1U;
        cb[2] = l->block[2] ? l->block[2] : 1U;
        cb[3] = l->grid[0] ? l->grid[0] : 1U;
        cb[4] = l->grid[1] ? l->grid[1] : 1U;
        cb[5] = l->grid[2] ? l->grid[2] : 1U;
        cb[6] = 0xfe000000U;
        cb[7] = 0U;
        cb[8] = 0xff000000U;
        cb[9] = 0U;
        cb[10] = 0x00fffdc0U;
        cb[11] = 0U;
        cb[16] = (u32)vaCb;
        cb[17] = (u32)(vaCb >> 32);
        if (l->param_bytes && l->param_bytes <= sizeof(l->params)) {
            RtlCopyMemory((PUCHAR)cb + 0x160, l->params, l->param_bytes);
        }

        if (!fastQmd0) {
            RtlZeroMemory(qmd, 64 * sizeof(u32));
            qmd[4] = 1U << 6;
            /* Only issue expensive L1_SYSMEMBAR on the final QMD before semaphore release */
            qmd[11] = ((s + 1U == count) ? (1U << 16) : 0U) | (1U << 26);
            if (s + 1U == count) {
                /* Release semaphore on the final QMD in the batch */
                qmd[24] = (u32)vaSem;
                qmd[25] = (u32)(vaSem >> 32) | (1U << 19) | (1U << 23) | (1U << 30);
            }
            qmd[32] = (u32)vaCb;
            qmd[33] = (u32)(vaCb >> 32) | (1U << 18) | (((0x160U + 4096U) / 16U) << 19);
            u64 sCodeVa = useMeta ? Hw->PendingMeta[s].CodeVa : vaCode;
            qmd[48] = (u32)sCodeVa;
            qmd[49] = (u32)(sCodeVa >> 32);
            qmd[51] = GclSassVersionForBoot0(Hw->Boot0) << 24;
            GclApplyQmdPrefetch(qmd, sCodeVa, useMeta ? Hw->PendingMeta[s].CodeBytes : Hw->PendingCodeBytes);
        }
        qmd[23] = (barriers << 27); /* NVC7C0_QMDV03_00_BARRIER_COUNT MW(767:763) from EIATTR_NUM_BARRIERS */
        qmd[5] = (s == 0 && Hw->DataDirty) ? (0x3fU << 26)
               : (useMeta ? (s == 0 ? (0x28U << 26) : (0x08U << 26))
               : (codeChanged ? (0x3fU << 26) : 0U));
        if (s + 1U < count) {
            u64 nextVaQmd = GCL_CTRL_VA_BASE + (144ULL + (u64)(slot + 1U)) * GCL_PG;
            qmd[15] = (u32)(nextVaQmd >> 8);
            qmd[16] = 1U | (1U << 1) | (1U << 4); /* DEPENDENT_QMD0: ENABLE | ACTION_SCHEDULE | PREFETCH */
        }
        qmd[12] = cb[3];
        qmd[13] = cb[4];
        qmd[14] = cb[5];
        qmd[17] = (smemAligned & 0x3ffffU) | (smemCfg << 18) | (maxSmemCfg << 25);
        qmd[18] = (3U << 4) | (cb[0] << 16);
        qmd[19] = cb[1] | (cb[2] << 16);
        qmd[20] = 1U | (regs << 8) | (targetSmemCfg << 17);
        qmd[50] = lmemAligned & 0x00ffffffU; /* NVC6C0_QMDV03_00_SHADER_LOCAL_MEMORY_HIGH_SIZE */
        if (s + 1U == count) {
            qmd[26] = tag;
        }
        if (useMeta) {
            if (Hw->PendingMeta[s].Cb2Va && Hw->PendingMeta[s].Cb2Bytes > 0 && Hw->PendingMeta[s].Cb2Bytes <= GCL_CB2_MAX_BYTES) {
                u64 sCb2Va = Hw->PendingMeta[s].Cb2Va;
                u32 c2Units = (Hw->PendingMeta[s].Cb2Bytes + 15U) / 16U;
                qmd[20] |= (1U << 2); /* CB2 valid */
                qmd[36] = (u32)sCb2Va;
                qmd[37] = (u32)(sCb2Va >> 32) | (1U << 18) | (c2Units << 19);
            }
        } else if (Hw->PendingCb2 && Hw->PendingCb2Bytes > 0 && Hw->PendingCb2Bytes <= GCL_CB2_MAX_BYTES) {
            u32 c2Units = (Hw->PendingCb2Bytes + 15U) / 16U;
            qmd[20] |= (1U << 2); /* CB2 valid */
            qmd[36] = (u32)vaCb2;
            qmd[37] = (u32)(vaCb2 >> 32) | (1U << 18) | (c2Units << 19);
        }
        {
            u64 vaCb3 = (useMeta && Hw->PendingMeta[s].Cb3Va && Hw->PendingMeta[s].Cb3Bytes) ? Hw->PendingMeta[s].Cb3Va : GCL_CB3_EXT_VA;
            u32 lenCb3 = (useMeta && Hw->PendingMeta[s].Cb3Va && Hw->PendingMeta[s].Cb3Bytes) ? Hw->PendingMeta[s].Cb3Bytes : Hw->Cb3Bytes;
            if (lenCb3 > 0 && lenCb3 <= GCL_CB3_MAX_BYTES) {
                u32 c3Units = (lenCb3 + 15U) / 16U;
                qmd[20] |= (1U << 3); /* CB3 valid */
                qmd[38] = (u32)vaCb3;
                qmd[39] = (u32)(vaCb3 >> 32) | (1U << 18) | (c3Units << 19);
            }
        }
        {
            u64 vaCb4 = (useMeta && Hw->PendingMeta[s].Cb4Va && Hw->PendingMeta[s].Cb4Bytes) ? Hw->PendingMeta[s].Cb4Va : GCL_CB4_EXT_VA;
            u32 lenCb4 = (useMeta && Hw->PendingMeta[s].Cb4Va && Hw->PendingMeta[s].Cb4Bytes) ? Hw->PendingMeta[s].Cb4Bytes : Hw->Cb4Bytes;
            if (lenCb4 > 0 && lenCb4 <= GCL_CB4_MAX_BYTES) {
                u32 c4Units = (lenCb4 + 15U) / 16U;
                qmd[20] |= (1U << 4); /* CB4 valid */
                qmd[40] = (u32)vaCb4;
                qmd[41] = (u32)(vaCb4 >> 32) | (1U << 18) | (c4Units << 19);
            }
        }

        if (s == 0U) {
            ULONG preNw = 0U;
            if (!Hw->LastReleaseWfi && prevTag != 0U && tag != 1U && (INT32)(*sem - prevTag) < 0) {
                push[preNw++] = (1U << 29) | (5U << 16) | (0U << 13) | (0x5cU >> 2);
                push[preNw++] = (u32)vaSem;
                push[preNw++] = (u32)(vaSem >> 32) & 0xFFU;
                push[preNw++] = prevTag;
                push[preNw++] = 0U;
                push[preNw++] = 0x00000003U; /* ACQ_CIRC_GEQ (same-channel vaSem, no TSG yield) */
            }
            pushWords = preNw + GclEmitComputePush(Hw, push + preNw, vaQmd);
            if (bank == 0U) Hw->PushInit = TRUE;
        }
    }
    if (bank == 0U) {
        Hw->Qmd0Init = (count == 1U && (!useMeta ? (Hw->PendingCb2Bytes == 0U) : (Hw->PendingMeta[0].Cb2Va == 0ULL)));
        if (Hw->Qmd0Init) {
            Hw->LastCodeVa = useMeta ? Hw->PendingMeta[0].CodeVa : vaCode;
            Hw->LastCb2Bytes = 0U;
        } else {
            Hw->LastCodeVa = 0ULL;
        }
    }

    {
        u64 vaPush = GCL_CTRL_VA_BASE + (208ULL + (u64)bank) * GCL_PG;
        ring[nextPut] = vaPush | ((u64)pushWords << 42);
        nextPut = (nextPut + 1U) % 512U;
    }

    if (tag == 1U) *sem = 0;
    if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
    KeMemoryBarrier();

    if (Hw->LastWindow != selUserd) {
        MmioW32(Hw, GCL_WINDOW, selUserd);
        if (MmioR32(Hw, GCL_WINDOW) != selUserd) return -5;
        Hw->LastWindow = selUserd;
    }
    MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
    _ReadWriteBarrier();
    MmioW32(Hw, GCL_DOORBELL, Hw->Runlist << 16);
    Hw->Put = nextPut;

    Hw->DataDirty = FALSE;
    Hw->LastReleaseWfi = FALSE;
    if (Hw->PendingAsync) {
        Hw->PendingAsync = FALSE;
        Hw->PendingTag = tag;
        if (useMeta && count <= (GCL_BATCH_SLOTS / 2U)) {
            Hw->BankTag[bank] = tag;
        } else {
            Hw->BankTag[0] = tag;
            Hw->BankTag[1] = tag;
        }
        GclPublishUmState(Hw);
        return 0;
    }
    deadline = 0ULL;
    while ((INT32)(*sem - tag) < 0) {
        if ((++spins & 511U) == 0U) {
            u64 now = (u64)KeQueryPerformanceCounter(NULL).QuadPart;
            if (!deadline) deadline = now + (qpcFreq * 3ULL);
            else if (now >= deadline) {
                if (Hw->LastWindow != selUserd) {
                    MmioW32(Hw, GCL_WINDOW, selUserd);
                    Hw->LastWindow = selUserd;
                }
                GclCaptureHangDiag(Hw, tag, *sem);
                Hw->SeqDiag[0] = MmioR32(Hw, 0x400100U); /* PGRAPH_INTR */
                Hw->SeqDiag[1] = MmioR32(Hw, 0x400108U); /* PGRAPH_EXCEPTION */
                Hw->SeqDiag[2] = MmioR32(Hw, 0x400700U); /* PGRAPH_STATUS */
                Hw->SeqDiag[3] = MmioR32(Hw, 0x400704U); /* PGRAPH_TRAPPED_ADDR */
                Hw->PendingTag = 0U;
                Hw->BankTag[0] = 0U;
                Hw->BankTag[1] = 0U;
                Hw->NextBank = 0U;
                Hw->PushInit = FALSE;
                Hw->Qmd0Init = FALSE;
                Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
                Hw->LastGraphHandle = 0U;
                Hw->LastWindow = 0xFFFFFFFFU;
                Hw->TlbDirty = TRUE;
                GclPublishUmState(Hw);
                return -110;
            }
            if (spins >= 512U) YieldProcessor();
        }
    }
    Hw->PendingSemVal = *sem;
    GclPublishUmState(Hw);
    return 0;
}

/* ===== 23 C callbacks for gcl_policy.obj ===== */

u32 GclWinEngineRead(void *p, u32 reg)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (Hw->Bad || (reg & 3U)) return 0xFFFFFFFFu;
    if (reg == 0xffef1454U) {
        Hw->Reads++;
        return MmioR32(Hw, 0x1454U);
    }
    Hw->Reads++;
    return MmioR32(Hw, 0x110000U + reg);
}

void GclWinEngineWrite(void *p, u32 reg, u32 value)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (Hw->Bad) return;
    Hw->Writes++;
    MmioW32(Hw, 0x110000U + reg, value);
}

int GclWinEngineMaster(void *p, UCHAR on)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    USHORT cmd = 0;
    ULONG rw;

    if (!Hw->HasBusIf) return -5;
    if (on) {
        KeMemoryBarrier();
        Hw->Master = TRUE;
    }
    rw = Hw->BusIf.GetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &cmd, 4, sizeof(cmd));
    if (rw != sizeof(cmd) || cmd == 0xFFFFU) return -5;
    if (on) cmd |= 0x0004U;
    else    cmd &= (USHORT)~0x0004U;
    rw = Hw->BusIf.SetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &cmd, 4, sizeof(cmd));
    if (rw != sizeof(cmd)) return -5;
    if (!on) {
        Hw->Master = FALSE;
        KeStallExecutionProcessor(50);
    }
    return 0;
}

u64 GclWinEngineTime(void)
{
    LARGE_INTEGER freq, cnt;
    u64 q, f;
    cnt = KeQueryPerformanceCounter(&freq);
    q = (u64)cnt.QuadPart;
    f = (u64)freq.QuadPart;
    return (q / f) * 1000000ULL + ((q % f) * 1000000ULL) / f;
}

void GclWinEngineWait(u32 us)
{
    if (us <= 2000) {
        KeStallExecutionProcessor(us);
    } else {
        LARGE_INTEGER dt;
        dt.QuadPart = -10LL * (LONGLONG)us;
        KeDelayExecutionThread(KernelMode, FALSE, &dt);
    }
}

int GclWinLivePlatform(void *p, u64 *out)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (!out) return -19;
    RtlCopyMemory(out, Hw->Args, sizeof(Hw->Args));
    return 0;
}

int GclWinLiveLaunch(void *p, u32 lo, u32 hi)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    u64 metadata = ((u64)hi << 32) | lo;
    if (metadata != Hw->Dma[3] || Hw->Bad || Hw->Master) return -5;
    Hw->Launched = TRUE;
    KeMemoryBarrier();
    return gcl_ga102_booter(Hw, Hw->Boot0, Hw->Meta, (const u32 (*)[8])Hw->Desc, Hw->Dma, 1, Hw->StartStats);
}

void GclWinLiveSync(void *p, u32 op)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (op == 2) {
        KeMemoryBarrier();
        MmioW32(Hw, 0x110c00U, 0);
        Hw->Writes++;
    } else {
        KeMemoryBarrier();
    }
}

void GclWinSeqTrace(void *p, u32 index, u32 op, u32 addr)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (!index) { Hw->SeqRuns++; Hw->SeqT0 = GclWinEngineTime(); }
    Hw->SeqT1 = GclWinEngineTime();
    Hw->SeqOp = op;
    Hw->SeqAddr = addr;
    Hw->SeqCount = index + 1;
}

int GclWinSeqCore(void *p, u32 op)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    int rc;
    if (op < 5 || op > 8) return -1;
    rc = gcl_ga102_seq_core(Hw, op, Hw->Boot0, Hw->Dma[6], (u32)Hw->Dma[7]);
    if (rc != 0) {
        Hw->SeqDiag[0] = MmioR32(Hw, 0x840100U); /* SEC2 CPUCTL */
        Hw->SeqDiag[1] = MmioR32(Hw, 0x840040U); /* SEC2 MBOX0 */
        Hw->SeqDiag[2] = MmioR32(Hw, 0x111388U); /* GSP RISCV */
        Hw->SeqDiag[3] = MmioR32(Hw, 0x110040U); /* GSP MBOX0 */
    }
    return rc;
}

u32 GclWinSeqReg(void *p, u32 addr)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (addr != 0x110040U && addr != 0x110118U) return 0xFFFFFFFFu;
    return GclWinEngineRead(Hw, addr - 0x110000U);
}

int GclWinSeqPut(void *p, u32 addr, u32 value)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    GclWinEngineWrite(Hw, addr - 0x110000U, value);
    return Hw->Bad ? -5 : 0;
}

int GclWinVmRoot(void *p, u64 *out)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (!out) return -1;
    out[0] = Hw->ImageBuf.Pa;
    out[1] = 4ULL;
    out[2] = GCL_GR_STEP - 6U;
    KeMemoryBarrier();
    return 0;
}

void GclWinVmRecord(void *p, const u32 *words)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (words) RtlCopyMemory(Hw->VmWords, words, sizeof(Hw->VmWords));
}

int GclWinPraminOpen(void *p, u64 a, u64 b, u32 write, u32 methods)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    UNREFERENCED_PARAMETER(write);
    UNREFERENCED_PARAMETER(methods);
    Hw->ApSaved = MmioR32(Hw, GCL_WINDOW);
    if (!GclPraminValid(Hw->ApSaved)) return -19;
    Hw->ApCurWin = Hw->ApSaved;
    Hw->ApAddr[0] = a;
    Hw->ApAddr[1] = b;
    Hw->ApUsed = TRUE;
    Hw->ApActive = TRUE;
    return 0;
}

int GclWinPraminIo(void *p, u32 op, u32 slot, u8 *buf)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    u64 pa;
    u32 sel, off, i;

    if (!Hw->ApActive || op > 3 || slot > 2) return -1;
    if (op == 3) {
        Hw->ApActive = FALSE;
        MmioW32(Hw, GCL_WINDOW, Hw->ApSaved);
        Hw->ApClosed = (MmioR32(Hw, GCL_WINDOW) == Hw->ApSaved);
        return Hw->ApClosed ? 0 : -5;
    }
    if (op == 2) return GclPraminFlush(Hw);
    pa = Hw->ApAddr[slot];
    sel = (u32)((pa & ~(u64)(1048576ULL - 1ULL)) >> 16);
    off = GCL_APERTURE + (u32)(pa & (1048576ULL - 1ULL));
    MmioW32(Hw, GCL_WINDOW, sel);
    Hw->ApCurWin = sel;
    if (MmioR32(Hw, GCL_WINDOW) != sel) return -5;
    for (i = 0; i < GCL_PG; i += 4U) {
        if (op) MmioW32(Hw, off + i, *(const u32 *)(buf + i));
        else    *(u32 *)(buf + i) = MmioR32(Hw, off + i);
    }
    return 0;
}

int GclWinGrPrepare(void *p, u64 pa, u64 bytes, const u32 *sizes, u32 mapped)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    int rc;
    Hw->GrPa = pa;
    Hw->GrBytes = bytes;
    Hw->GrMapped = mapped;
    RtlCopyMemory(Hw->GrSizes, sizes, sizeof(Hw->GrSizes));
    rc = gcl_gr_tables(Hw->GrBuf.Cpu, GCL_GR_TABLES, Hw->GrBuf.Pa, pa, sizes, 1);
    if (rc == 0) Hw->GrSealed = TRUE;
    return rc;
}

static int GclGrVram(_In_ GCL_HW_CTX *Hw, _In_ BOOLEAN Restore)
{
    u32 orig = MmioR32(Hw, GCL_WINDOW), sel;
    size_t off, chunk;

    if (!Hw->GrSealed || !Hw->GrBytes) return -5;
    if (!Restore && !Hw->GrSaved) {
        Hw->GrSaved = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, (SIZE_T)(Hw->GrBytes + 4 * GCL_PG + GCL_GR_GOLD), 'rGlG');
        if (!Hw->GrSaved) return -12;
    }
    for (off = 0; off < (size_t)Hw->GrBytes; off += chunk) {
        u64 pa = Hw->GrPa + off;
        u32 within = (u32)(pa & (1048576ULL - 1ULL));
        u32 i;
        chunk = (size_t)(1048576ULL - within);
        if (chunk > (size_t)Hw->GrBytes - off) chunk = (size_t)Hw->GrBytes - off;
        sel = (u32)((pa - within) >> 16);
        MmioW32(Hw, GCL_WINDOW, sel);
        if (MmioR32(Hw, GCL_WINDOW) != sel) return -5;
        for (i = 0; i < (u32)chunk; i += 4U) {
            if (!Restore) *(u32 *)(Hw->GrSaved + off + i) = MmioR32(Hw, GCL_APERTURE + within + i);
            else          MmioW32(Hw, GCL_APERTURE + within + i, *(const u32 *)(Hw->GrSaved + off + i));
        }
        if (Restore && GclPraminFlush(Hw) != 0) return -5;
    }
    if (!Restore) {
        Hw->GrBacked = TRUE;
        for (off = 0; off < (size_t)Hw->GrBytes; off += chunk) {
            u64 pa = Hw->GrPa + off;
            u32 within = (u32)(pa & (1048576ULL - 1ULL));
            u32 i;
            chunk = (size_t)(1048576ULL - within);
            if (chunk > (size_t)Hw->GrBytes - off) chunk = (size_t)Hw->GrBytes - off;
            sel = (u32)((pa - within) >> 16);
            MmioW32(Hw, GCL_WINDOW, sel);
            for (i = 0; i < (u32)chunk; i += 4U) MmioW32(Hw, GCL_APERTURE + within + i, 0);
            if (GclPraminFlush(Hw) != 0) return -5;
        }
    } else {
        Hw->GrRestored = TRUE;
    }
    MmioW32(Hw, GCL_WINDOW, orig);
    return 0;
}

static int GclGrBootstrap(_In_ GCL_HW_CTX *Hw, _In_ BOOLEAN Restore)
{
    PUCHAR saved = Hw->GrSaved + Hw->GrBytes;
    u32 i, j;

    if (!Restore) {
        u64 pd = Hw->GrPa + Hw->GrBytes - GCL_GR_GOLD;
        PUCHAR staging = saved + 4 * GCL_PG;
        if (gcl_gr_pdb((u64 *)staging, GCL_GR_GOLD, pd, Hw->GrPa, Hw->GrSizes) != 0) return -22;
        for (i = 0; i < GCL_GR_GOLD / GCL_PG; i++) {
            u64 pa = pd + (u64)i * GCL_PG;
            u32 sel = (u32)((pa & ~(u64)(1048576ULL - 1ULL)) >> 16);
            u32 off = GCL_APERTURE + (u32)(pa & (1048576ULL - 1ULL));
            MmioW32(Hw, GCL_WINDOW, sel);
            for (j = 0; j < GCL_PG; j += 4U) {
                MmioW32(Hw, off + j, *(const u32 *)(staging + (size_t)i * GCL_PG + j));
            }
            if (GclPraminFlush(Hw) != 0) return -5;
        }
    }
    for (i = 0; i < 2; i++) {
        u64 pa = Hw->ApAddr[i];
        u32 sel = (u32)((pa & ~(u64)(1048576ULL - 1ULL)) >> 16);
        u32 off = GCL_APERTURE + (u32)(pa & (1048576ULL - 1ULL));
        MmioW32(Hw, GCL_WINDOW, sel);
        for (j = 0; j < GCL_PG; j += 4U) {
            if (Restore) MmioW32(Hw, off + j, *(const u32 *)(saved + (size_t)i * GCL_PG + j));
            else         *(u32 *)(saved + (size_t)i * GCL_PG + j) = MmioR32(Hw, off + j);
        }
        if (Restore && GclPraminFlush(Hw) != 0) return -5;
        if (!Restore) {
            for (j = 0; j < GCL_PG; j += 4U) MmioW32(Hw, off + j, 0);
            if (GclPraminFlush(Hw) != 0) return -5;
        }
    }
    if (!Restore && Hw->ApAddr[1] != 0ULL) {
        for (i = 1U; i <= 7U; i++) {
            u64 pa = Hw->ApAddr[1] + (u64)i * GCL_PG;
            u32 sel = (u32)((pa & ~(u64)(1048576ULL - 1ULL)) >> 16);
            u32 off = GCL_APERTURE + (u32)(pa & (1048576ULL - 1ULL));
            MmioW32(Hw, GCL_WINDOW, sel);
            for (j = 0; j < GCL_PG; j += 4U) MmioW32(Hw, off + j, 0);
            if (GclPraminFlush(Hw) != 0) return -5;
        }
    }
    MmioW32(Hw, GCL_WINDOW, Hw->ApSaved);
    return 0;
}

int GclWinGrRestore(void *p) { return GclGrVram((GCL_HW_CTX *)p, TRUE); }
int GclWinCeData(void *p, u64 pa, u32 pg) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(pa); UNREFERENCED_PARAMETER(pg); return 0; }
int GclWinCeRun(void *p, u32 rl, u32 j, u32 d) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(rl); UNREFERENCED_PARAMETER(j); UNREFERENCED_PARAMETER(d); return 0; }
int GclWinCeRestore(void *p) { UNREFERENCED_PARAMETER(p); return 0; }

int GclWinCeReady(void *p, u64 *method)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    int rc;
    if (!method || !Hw->MethodBuf.Pa) return -22;
    rc = GclGrVram(Hw, FALSE);
    if (rc == 0) rc = GclGrBootstrap(Hw, FALSE);
    if (rc == 0) {
        KeMemoryBarrier();
        *method = Hw->MethodBuf.Pa;
    }
    return rc;
}

int GclWinGrEvent(void *p, u32 phase, u32 runlist)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (phase == 5) {
        Hw->GrFreed = 1;
        return GclGrBootstrap(Hw, TRUE);
    }
    if (phase == 18) { Hw->VmWords[43] = runlist; return 0; }
    if (phase == 19) { Hw->VmWords[44] = runlist; return 0; }
        if (phase == 23) {
        Hw->NvdecRunlist = runlist & 0xffU;
        Hw->NvdecInst = (runlist >> 8) & 0xffU;
        Hw->NvdecClass = (runlist >> 16) & 0xffffU;
        Hw->NvdecReady = TRUE;
        return 0;
    }
    if (phase == 24) {
        Hw->NvdecDb = runlist;
        return 0;
    }
    if (phase == 25) {
        Hw->NvencRunlist = runlist & 0xffU;
        Hw->NvencInst = (runlist >> 8) & 0xffU;
        Hw->NvencClass = (runlist >> 16) & 0xffffU;
        Hw->NvencReady = TRUE;
        return 0;
    }
    if (phase == 26) {
        Hw->NvencDb = runlist;
        return 0;
    }
    if (phase == 20) {
        Hw->Ce2Runlist = runlist & 0xffU;
        Hw->Ce2EngineIdx = (runlist >> 8) & 0xffU;
        Hw->Ce2Chid = (runlist >> 16) & 0xffffU;
        Hw->Ce2UserdPa = Hw->ApAddr[1] + 8192ULL;
        Hw->Ce2Put = 0U;
        Hw->Ce2NextTag = 0U;
        Hw->Ce2PendingTag = 0U;
        Hw->Ce2SyncedOnGrTag = 0U;
    Hw->Ce2Doorbell = 0U;
        Hw->Ce2RingIdx = 0U;
        RtlZeroMemory(Hw->Ce2RingTag, sizeof(Hw->Ce2RingTag));
        if (Hw->KernelSemBuf.Cpu) *(volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380) = 0U;
        Hw->Ce2Ready = TRUE;
        return 0;
    }
    if (phase == 21) { Hw->VmWords[45] = runlist; return 0; }
    if (phase == 22) { Hw->Ce2Doorbell = runlist; return 0; }
    if (phase == 27) {
        Hw->VmWords[46]++;
        Hw->VmWords[47] = runlist;
        return 0;
    }
    if (phase == 28) {
        Hw->VmWords[48]++;
        Hw->VmWords[49] = runlist & 0xffffU;
        Hw->VmWords[50] = (runlist >> 16) & 0xffffU;
        return 0;
    }
    if (phase >= 30 && phase <= 42) {
        Hw->VmWords[51 + (phase - 30)] = runlist;
        return 0;
    }
    if (phase == 29) {
        PVOID events[2] = { &Hw->WorkEvent, &Hw->StopEvent };
        LARGE_INTEGER to;
        NTSTATUS wst;
        to.QuadPart = -2000000LL; /* 200 ms idle poll for GSP-RM async event drain */
        wst = KeWaitForMultipleObjects(2, events, WaitAny, Executive, KernelMode, FALSE, &to, NULL);
        if (wst == STATUS_WAIT_1 || Hw->StopRequested) {
            Hw->HwReady = FALSE;
            if (InterlockedCompareExchange(&Hw->RmPending, 0, 1) == 1) {
                Hw->RmRc = -19;
                Hw->RmNvStatus = 0U;
                Hw->RmOutLen = 0U;
                KeSetEvent(&Hw->RmDoneEvent, IO_NO_INCREMENT, FALSE);
            }
            return 0;
        }
        if (Hw->HasPendingWork) {
            Hw->PendingRc = GclExecutePendingKernel(Hw);
            Hw->HasPendingWork = FALSE;
            KeSetEvent(&Hw->DoneEvent, IO_NO_INCREMENT, FALSE);
        }
        return 2; /* Re-drain GSP-RM MSG queue and continue waiting */
    }
    if (phase == 10) {
        int rc;
        Hw->GrEnabled = TRUE;
        Hw->Runlist = runlist;
        rc = GclInstallUserVaspace(Hw);
        if (rc != 0) return rc;
        Hw->HwReady = TRUE;
        KeSetEvent(&Hw->ReadyEvent, IO_NO_INCREMENT, FALSE);
        return 0; /* Enter Rust drain + phase 29 wait loop */
    }
    if (phase == 17) {
        Hw->CeIndex = runlist;
        Hw->CeReady = TRUE;
        return 0;
    }
    if (phase == 13) {
        Hw->GrDisabled = TRUE;
        Hw->GrFreed = 2;
        return 0;
    }
    return -5;
}

/* ===== Worker thread: full GA102 FWSEC -> Booter -> GSP -> GR boot ===== */

static VOID GclHwWorkerThread(_In_ PVOID Context)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)Context;
    u64 bounds[2] = {0, 0};
    u32 mb, fuse, vga = 0;
    u32 i;
    int rc = -19;
    size_t off;
    u32 rxPage = 0, chunkIdx;
    u32 action = 4;

    Hw->Boot0 = MmioR32(Hw, 0x0);
    Hw->ComputeClass = GclComputeClassForBoot0(Hw->Boot0);
    Hw->CopyClass = GclCopyClassForBoot0(Hw->Boot0);
    GclPciFlr(Hw);
    mb = MmioR32(Hw, 0x1183a4U);
    fuse = MmioR32(Hw, 0x820c04U);
    if (!(fuse & 1U)) vga = MmioR32(Hw, 0x625f04U);
    if (!gcl_ga102_bounds(mb, fuse, vga, bounds)) goto fail;
    Hw->VramBytes = bounds[0];
    if (!Hw->BoardId) Hw->BoardId = 0x220410deU;

    Hw->Bios = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, 1048576ULL, 'sBoG');
    if (!Hw->Bios) goto fail;
    for (i = 0; i < 1048576U / 4U; i++) {
        ((u32 *)Hw->Bios)[i] = MmioR32(Hw, 0x300000U + i * 4U);
    }

    if (!GclLoadFile(L"\\??\\E:\\gpu-compute-lab\\win\\gcl_kmdf\\fw\\gsp-535.113.01.bin", &Hw->FwGsp, &Hw->FwGspLen)) goto fail;
    if (!GclLoadFile(L"\\??\\E:\\gpu-compute-lab\\win\\gcl_kmdf\\fw\\bootloader-535.113.01.bin", &Hw->FwLoader, &Hw->FwLoaderLen)) goto fail;
    if (!GclLoadFile(L"\\??\\E:\\gpu-compute-lab\\win\\gcl_kmdf\\fw\\booter_load-535.113.01.bin", &Hw->FwBooter[0], &Hw->FwBooterLen[0])) goto fail;
    if (!GclLoadFile(L"\\??\\E:\\gpu-compute-lab\\win\\gcl_kmdf\\fw\\booter_unload-535.113.01.bin", &Hw->FwBooter[1], &Hw->FwBooterLen[1])) goto fail;

    Hw->BootStage = 1;
    rc = gcl_ga102_rom(Hw->Bios, 1048576ULL, Hw->BoardId, Hw->RomInfo);
    if (rc != 0) goto fail;
    Hw->BootStage = 2;
    rc = gcl_fwsec_info(Hw->Bios, 1048576ULL, Hw->BoardId, Hw->Meta);
    if (rc != 0) goto fail;
    Hw->Sec2Rev = MmioR32(Hw, 0x824148U);
    Hw->FwsecRev = MmioR32(Hw, Hw->Meta[0]);

    Hw->WprReq = (GCL_WPR_REQUEST *)ExAllocatePool2(POOL_FLAG_NON_PAGED, sizeof(GCL_WPR_REQUEST), 'wRpW');
    Hw->RxWs = (GCL_RADIX_WORKSPACE *)ExAllocatePool2(POOL_FLAG_NON_PAGED, sizeof(GCL_RADIX_WORKSPACE), 'wRxG');
    Hw->Sec2[0] = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, 58880, 's2G0');
    Hw->Sec2[1] = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, 38656, 's2G1');
    Hw->FwPairLen = (SIZE_T)Hw->Meta[10] * 2U;
    Hw->FwPair = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, Hw->FwPairLen, 'wFpG');
    Hw->WorkCpu = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, GCL_LIVE_WORK, 'wLkG');
    Hw->LeafCpu = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, GCL_PG, 'fLkG');
    Hw->TmpCpu = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, GCL_TEMP_LEN, 'tMpG');
    Hw->RmReqBuf = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, 24U + GCL6_RM_MAX_PARAMS, 'mRmG');
    if (!Hw->WprReq || !Hw->RxWs || !Hw->Sec2[0] || !Hw->Sec2[1] || !Hw->FwPair ||
        !Hw->WorkCpu || !Hw->LeafCpu || !Hw->TmpCpu || !Hw->RmReqBuf) goto fail;

    Hw->BootStage = 3;
    rc = gcl_ga102_sec2_prepare(1, Hw->FwBooter[0], Hw->FwBooterLen[0], Hw->Sec2Rev, Hw->Sec2[0], 58880, Hw->Desc[0]);
    if (rc != 0) goto fail;
    Hw->BootStage = 4;
    rc = gcl_ga102_sec2_prepare(2, Hw->FwBooter[1], Hw->FwBooterLen[1], Hw->Sec2Rev, Hw->Sec2[1], 38656, Hw->Desc[1]);
    if (rc != 0) goto fail;

    Hw->Mask = (1ULL << 40) - 1ULL;
    if (!GclAllocDma(Hw, GCL_LIB_LEN, &Hw->LibBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_BOOT_LEN, &Hw->BootBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->FlushBuf)) goto fail;
    if (!GclAllocDma(Hw, Hw->Meta[10], &Hw->FrtsBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->RootBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_GR_IMAGE, &Hw->ImageBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_GR_TABLES, &Hw->GrBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->ChannelBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->Ce2RingBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->NvdecRingBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->NvencRingBuf)) goto fail;
    if (!GclAllocDma(Hw, 131072ULL, &Hw->MethodBuf)) goto fail;
    if (!GclAllocDma(Hw, 58880, &Hw->CopyBuf[0])) goto fail;
    if (!GclAllocDma(Hw, 38656, &Hw->CopyBuf[1])) goto fail;
    if (!GclAllocDma(Hw, Hw->Meta[10], &Hw->CopyBuf[2])) goto fail;
    if (!GclAllocDma(Hw, GCL_CODE_MAX_BYTES, &Hw->KernelCodeBuf)) goto fail;
    if (!GclAllocDma(Hw, (SIZE_T)GCL_BATCH_SLOTS * GCL_CB_SLOT_BYTES, &Hw->KernelCbBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_CB2_MAX_BYTES, &Hw->KernelCb2Buf)) goto fail;
    if (!GclAllocDma(Hw, GCL_CB3_MAX_BYTES, &Hw->KernelCb3Buf)) goto fail;
    if (!GclAllocDma(Hw, GCL_CB4_MAX_BYTES, &Hw->KernelCb4Buf)) goto fail;
    if (!GclAllocDma(Hw, GCL_TEX_POOL_PAGES * GCL_PG, &Hw->TexPoolBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->CtrlExtPde0)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->CtrlExtPts[0])) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->CtrlExtPts[1])) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->CtrlExtPts[2])) goto fail;
    for (i = 0; i < GCL_CODE_ARENA_CHUNKS; i++) {
        if (!GclAllocDma(Hw, GCL_CODE_ARENA_CHUNK_BYTES, &Hw->CodeArenaBuf[i])) break;
        if (!GclAllocDma(Hw, GCL_PG, &Hw->CodeArenaPts[i])) { GclFreeDma(&Hw->CodeArenaBuf[i]); break; }
    }
    if (!GclAllocDma(Hw, GCL_PG, &Hw->CodeArenaStagePt)) goto fail;
    if (!GclAllocDma(Hw, (SIZE_T)GCL_BATCH_SLOTS * GCL_PG, &Hw->KernelQmdBuf)) goto fail;
    if (!GclAllocDma(Hw, (SIZE_T)GCL_BATCH_SLOTS * GCL_PG, &Hw->KernelPushBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->KernelSemBuf)) goto fail;
    /* Remove unused 16 MiB StagingCpu allocation (zero-copy MDL DMA maps user pages directly into PT[1..8]) */
    for (i = 0; i <= GCL_STAGING_PT_COUNT; i++) {
        if (!GclAllocDma(Hw, GCL_PG, &Hw->UserPts[i])) goto fail;
    }

    /* 37 x 1 MiB DMA chunks = 9472 x 4 KiB pages (>= GCL_RX_TOTAL = 9309) */
    for (chunkIdx = 0; chunkIdx < 37U && rxPage < GCL_RX_TOTAL; chunkIdx++) {
        u32 p;
        if (!GclAllocDma(Hw, 1048576ULL, &Hw->RxChunks[chunkIdx])) goto fail;
        Hw->RxChunkCount++;
        for (p = 0; p < 256U && rxPage < GCL_RX_TOTAL; p++) {
            Hw->RxWs->Dma[rxPage++] = Hw->RxChunks[chunkIdx].Pa + (u64)p * GCL_PG;
        }
    }

    Hw->BootStage = 6;
    off = gcl_ga10x_radix(Hw->FwGsp, Hw->FwGspLen, Hw->RxWs, sizeof(*Hw->RxWs), Hw->Mask);
    if (!off) { rc = -22; goto fail; }

    Hw->WprReq->Fb = bounds[0];
    Hw->WprReq->VgaStart = bounds[1];
    Hw->WprReq->Staging = Hw->BootBuf.Pa;
    Hw->WprReq->Mask = Hw->Mask;
    Hw->BootStage = 7;
    Hw->First = gcl_ga10x_wpr(Hw->RxWs, Hw->WprReq, Hw->FwLoader, Hw->FwLoaderLen);
    if (!Hw->First || Hw->First >= Hw->WprReq->VgaStart) { rc = -34; goto fail; }

    Hw->BootStage = 8;
    rc = gcl_fwsec_plan(Hw->RomInfo, Hw->WprReq->Metadata, Hw->FwsecPlan, 1);
    if (rc != 0) goto fail;
    Hw->BootStage = 5;
    rc = gcl_fwsec_images(Hw->Bios, 1048576ULL, Hw->BoardId, Hw->WprReq->Metadata, Hw->FwsecRev, Hw->FwPair, Hw->FwPairLen, Hw->Meta, 1);
    if (rc != 0) goto fail;

    /* Populate RX_TABLES + RX_IMAGE DMA pages */
    rxPage = 0;
    for (chunkIdx = 0; chunkIdx < Hw->RxChunkCount && rxPage < GCL_RX_TOTAL; chunkIdx++) {
        u32 p;
        for (p = 0; p < 256U && rxPage < GCL_RX_TOTAL; p++) {
            PUCHAR dst = Hw->RxChunks[chunkIdx].Cpu + (size_t)p * GCL_PG;
            if (rxPage < GCL_RX_TABLES) {
                RtlCopyMemory(dst, Hw->RxWs->Tables[rxPage], GCL_PG);
            } else {
                RtlCopyMemory(dst, Hw->FwGsp + off + (size_t)(rxPage - GCL_RX_TABLES) * GCL_PG, GCL_PG);
            }
            rxPage++;
        }
    }

    RtlCopyMemory(Hw->BootBuf.Cpu, Hw->FwLoader + 108, 5 * GCL_PG);
    RtlCopyMemory(Hw->BootBuf.Cpu + 5 * GCL_PG, Hw->FwGsp + Hw->RxWs->Signature, GCL_PG);
    RtlCopyMemory(Hw->BootBuf.Cpu + 6 * GCL_PG, Hw->WprReq->Metadata, GCL_PG);

    Hw->Params[0] = Hw->Bar0Pa;
    Hw->Params[1] = Hw->Bar1Pa;
    Hw->Params[2] = Hw->Bar3Pa;
    Hw->Params[3] = Hw->PciBdf;
    Hw->Params[4] = 0x00007ffffffff000ULL;

    Hw->BootStage = 9;
    rc = gcl_gsp_init(Hw->LibBuf.Cpu, GCL_LIB_LEN, Hw->LibBuf.Pa, Hw->Mask);
    if (rc != 0) goto fail;
    Hw->BootStage = 10;
    rc = gcl_gsp_host_prefix(Hw->LibBuf.Cpu, GCL_LIB_LEN, Hw->LibBuf.Pa, Hw->Mask,
                             Hw->Params, Hw->TmpCpu, GCL_TEMP_LEN, Hw->WprReq->Fb, Hw->First, 1);
    if (rc != 0) goto fail;

    RtlCopyMemory(Hw->FrtsBuf.Cpu, Hw->FwPair, Hw->Meta[10]);
    RtlCopyMemory(Hw->CopyBuf[0].Cpu, Hw->Sec2[0], 58880);
    RtlCopyMemory(Hw->CopyBuf[1].Cpu, Hw->Sec2[1], 38656);
    RtlCopyMemory(Hw->CopyBuf[2].Cpu, Hw->FwPair + Hw->Meta[10], Hw->Meta[10]);

    Hw->Dma[0] = Hw->CopyBuf[0].Pa;
    Hw->Dma[1] = Hw->CopyBuf[1].Pa;
    Hw->Dma[2] = Hw->CopyBuf[2].Pa;
    Hw->Dma[3] = Hw->BootBuf.Pa + 6ULL * GCL_PG;
    Hw->Dma[4] = Hw->WprReq->Metadata[14];
    Hw->Dma[5] = Hw->WprReq->Metadata[21];
    Hw->Dma[6] = Hw->LibBuf.Pa;
    Hw->Dma[7] = *(const u32 *)(Hw->FwLoader + 52);

    RtlCopyMemory(Hw->Args, Hw->Params, sizeof(Hw->Params));
    Hw->Args[5] = Hw->WprReq->Fb;
    Hw->Args[6] = Hw->First;
    Hw->Args[7] = Hw->LibBuf.Pa;
    Hw->Args[8] = Hw->Mask;
    Hw->Args[9] = Hw->Dma[3];
    Hw->Args[10] = 1ULL;
    Hw->Tag = 0x12345678U;

    /* Bind PFB sysmem flush page */
    Hw->Installed = TRUE;
    MmioW32(Hw, GCL_FLUSH_HI, (u32)(Hw->FlushBuf.Pa >> 40));
    MmioW32(Hw, GCL_FLUSH_LO, (u32)(Hw->FlushBuf.Pa >> 8));
    KeMemoryBarrier();

    /* Step 1: FWSEC -> WPR2 */
    Hw->BootStage = 11;
    {
        u32 fstats[16] = {0};
        rc = gcl_ga102_falcon(Hw, Hw->Boot0, Hw->Meta, Hw->FrtsBuf.Pa, 3U, fstats);
        RtlCopyMemory(Hw->StartStats, fstats, sizeof(fstats));
    }
    if (Hw->Master) GclWinEngineMaster(Hw, FALSE);
    if (rc != 0) goto fail;

    /* Step 2: GSP-RM live boot + GR channel + work loop inside GclWinGrEvent(10) */
    RtlZeroMemory(Hw->StartStats, sizeof(Hw->StartStats));
    Hw->BootStage = 12;
    rc = gcl_gsp_live(Hw, Hw->LibBuf.Cpu, GCL_LIB_LEN, Hw->Args, Hw->WorkCpu, GCL_LIVE_WORK, Hw->Rpc);
    Hw->SeqDiag[0] = MmioR32(Hw, 0x110040U);
    Hw->SeqDiag[1] = MmioR32(Hw, 0x110044U);
    Hw->SeqDiag[2] = MmioR32(Hw, 0x111388U);
    Hw->SeqDiag[3] = MmioR32(Hw, 0x110100U);
    if (Hw->Launched) {
        action = (rc != 0) ? ((Hw->Rpc[4] && Hw->Rpc[2]) ? 5U : 3U) : 2U;
    }
    gcl_ga102_booter(Hw, Hw->Boot0, Hw->Meta, (const u32 (*)[8])Hw->Desc, Hw->Dma, action, Hw->StopStats);
    if (Hw->Master) GclWinEngineMaster(Hw, FALSE);
    if (MmioR32(Hw, 0x1fa828U) != 0) GclPciFlr(Hw);

    Hw->LastRc = rc;
    KeSetEvent(&Hw->ReadyEvent, IO_NO_INCREMENT, FALSE);
    PsTerminateSystemThread(STATUS_SUCCESS);
    return;

fail:
    if (Hw->Master) GclWinEngineMaster(Hw, FALSE);
    if (Hw->Bar0 && MmioR32(Hw, 0x1fa828U) != 0) GclPciFlr(Hw);
    Hw->LastRc = rc;
    Hw->HwFailed = TRUE;
    KeSetEvent(&Hw->ReadyEvent, IO_NO_INCREMENT, FALSE);
    PsTerminateSystemThread(STATUS_UNSUCCESSFUL);
}

NTSTATUS GclHwStart(_Inout_ GCL_HW_CTX *Hw)
{
    HANDLE th = NULL;
    NTSTATUS st;

    if (Hw->BootStarted) return STATUS_SUCCESS;
    Hw->BootStarted = TRUE;
    Hw->StagingCursor = GCL_STAGING_PT_COUNT * 512U;
    Hw->LastCodeVa = 0ULL;
    KeInitializeEvent(&Hw->ReadyEvent, NotificationEvent, FALSE);
    KeInitializeEvent(&Hw->WorkEvent, SynchronizationEvent, FALSE);
    KeInitializeEvent(&Hw->DoneEvent, SynchronizationEvent, FALSE);
    KeInitializeEvent(&Hw->StopEvent, NotificationEvent, FALSE);
    KeInitializeEvent(&Hw->RmDoneEvent, SynchronizationEvent, FALSE);
    ExInitializeFastMutex(&Hw->SubmitLock);

    st = PsCreateSystemThread(&th, THREAD_ALL_ACCESS, NULL, NULL, NULL, GclHwWorkerThread, Hw);
    if (!NT_SUCCESS(st)) {
        Hw->BootStarted = FALSE;
        return st;
    }
    ObReferenceObjectByHandle(th, THREAD_ALL_ACCESS, NULL, KernelMode, (PVOID *)&Hw->WorkerThread, NULL);
    ZwClose(th);
    return STATUS_SUCCESS;
}

NTSTATUS GclHwWaitReady(_Inout_ GCL_HW_CTX *Hw, _In_ ULONG TimeoutMs)
{
    LARGE_INTEGER to;
    NTSTATUS st;
    if (!Hw->BootStarted) {
        st = GclHwStart(Hw);
        if (!NT_SUCCESS(st)) return st;
    }
    to.QuadPart = -10000LL * (LONGLONG)TimeoutMs;
    st = KeWaitForSingleObject(&Hw->ReadyEvent, Executive, KernelMode, FALSE, &to);
    if (st == STATUS_TIMEOUT) return STATUS_IO_TIMEOUT;
    return Hw->HwReady ? STATUS_SUCCESS : STATUS_UNSUCCESSFUL;
}

static NTSTATUS GclHwMapPagesInternal(
    _Inout_ GCL_HW_CTX *Hw,
    _In_opt_ const ULONGLONG *PagePas,
    _In_ ULONGLONG VidBasePa,
    _In_ ULONG PageCount,
    _Out_ ULONGLONG *GpuVaOut)
{
    ULONG i, startPage = 0;
    BOOLEAN found = FALSE;
    u64 *pde0 = (u64 *)(Hw->ImageBuf.Cpu + 3U * GCL_PG);

    if (!PageCount || !GpuVaOut || (!PagePas && !VidBasePa)) return STATUS_INVALID_PARAMETER;

    ExAcquireFastMutex(&Hw->SubmitLock);
    if (!Hw->HwReady) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_DEVICE_NOT_READY;
    }

    /* Lowest-address first-fit scan over free VA spans (prevents fragmentation, reuses freed low VA) */
    {
        ULONG bestIdx = GCL_MAX_VA_SPANS;
        ULONG bestStart = 0xFFFFFFFFU;
        for (i = 0; i < GCL_MAX_VA_SPANS; i++) {
            if (Hw->FreeSpans[i].Used && Hw->FreeSpans[i].Count >= PageCount &&
                Hw->FreeSpans[i].Start < bestStart) {
                bestStart = Hw->FreeSpans[i].Start;
                bestIdx = i;
            }
        }
        if (bestIdx < GCL_MAX_VA_SPANS) {
            startPage = Hw->FreeSpans[bestIdx].Start;
            Hw->FreeSpans[bestIdx].Start += PageCount;
            Hw->FreeSpans[bestIdx].Count -= PageCount;
            if (Hw->FreeSpans[bestIdx].Count == 0) {
                Hw->FreeSpans[bestIdx].Used = FALSE;
            }
            found = TRUE;
        }
    }
    if (!found) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    /* Ensure all required PT pages are lazily allocated at PASSIVE_LEVEL before writing PDE0/PTEs */
    {
        ULONG firstPt = startPage / 512U;
        ULONG lastPt = (startPage + PageCount - 1U) / 512U;
        ULONG p;
        if (lastPt >= GCL_MAX_USER_PTS) {
            ExReleaseFastMutex(&Hw->SubmitLock);
            return STATUS_INSUFFICIENT_RESOURCES;
        }
        ExReleaseFastMutex(&Hw->SubmitLock);
        for (p = firstPt; p <= lastPt; p++) {
            if (!Hw->UserPts[p].Cpu) {
                GCL_DMA_BUF newPt;
                if (!GclAllocDma(Hw, GCL_PG, &newPt)) {
                    return STATUS_INSUFFICIENT_RESOURCES;
                }
                ExAcquireFastMutex(&Hw->SubmitLock);
                if (!Hw->UserPts[p].Cpu) {
                    Hw->UserPts[p] = newPt;
                    pde0[(2U + p) * 2U + 1U] = GclMakePdeSys(Hw->UserPts[p].Pa);
                } else {
                    GclFreeDma(&newPt);
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
            }
        }
        ExAcquireFastMutex(&Hw->SubmitLock);
    }
    for (i = 0; i < PageCount; i++) {
        ULONG slot = startPage + i;
        ULONG ptIdx = slot / 512U;
        if (ptIdx >= GCL_MAX_USER_PTS || !Hw->UserPts[ptIdx].Cpu) {
            ExReleaseFastMutex(&Hw->SubmitLock);
            return STATUS_INSUFFICIENT_RESOURCES;
        }
        ((u64 *)Hw->UserPts[ptIdx].Cpu)[slot % 512U] =
            PagePas ? GclMakePteSys(PagePas[i]) : GclMakePteVid(VidBasePa + (ULONGLONG)i * GCL_PG);
    }
    Hw->TotalMappedPages += PageCount;
    Hw->LastWindow = 0xFFFFFFFFU;
    Hw->DataDirty = TRUE;
    Hw->TlbDirty = TRUE;
    GclPublishUmState(Hw);
    {
        LARGE_INTEGER fq;
        KeQueryPerformanceCounter(&fq);
        Hw->QpcFreq = fq.QuadPart ? fq.QuadPart : 10000000LL;
    }
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);
    *GpuVaOut = GCL_USER_VA_BASE + (ULONGLONG)startPage * GCL_PG;
    return STATUS_SUCCESS;
}

NTSTATUS GclHwMapPages(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(PageCount) const ULONGLONG *PagePas,
    _In_ ULONG PageCount,
    _Out_ ULONGLONG *GpuVaOut)
{
    return GclHwMapPagesInternal(Hw, PagePas, 0ULL, PageCount, GpuVaOut);
}

static NTSTATUS GclHwMapBigContig(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG VidBasePa,
    _In_ ULONG PageCount,
    _In_ BOOLEAN IsSysBar1,
    _Out_ ULONGLONG *GpuVaOut)
{
    ULONGLONG startPage = 0, bestCand = ~0ULL;
    ULONG i, bestIdx = GCL_MAX_VA_SPANS;
    u64 *pde1 = (u64 *)(Hw->ImageBuf.Cpu + 2U * GCL_PG);

    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < GCL_MAX_VA_SPANS; i++) {
        ULONGLONG sStart, sEnd, cand;
        if (!Hw->BigVaSpans[i].Used || Hw->BigVaSpans[i].CountPages < PageCount) continue;
        sStart = Hw->BigVaSpans[i].StartPage;
        sEnd = sStart + Hw->BigVaSpans[i].CountPages;
        cand = (PageCount >= 512U) ? ((sStart + 511ULL) & ~511ULL) : sStart;
        if (cand < sEnd && (sEnd - cand) >= PageCount && cand < bestCand) {
            bestCand = cand;
            bestIdx = i;
        }
    }
    if (bestIdx >= GCL_MAX_VA_SPANS && PageCount >= 512U) {
        /* Fallback: unaligned VA if no 2 MiB-aligned span is free */
        for (i = 0; i < GCL_MAX_VA_SPANS; i++) {
            if (Hw->BigVaSpans[i].Used && Hw->BigVaSpans[i].CountPages >= PageCount &&
                Hw->BigVaSpans[i].StartPage < bestCand) {
                bestCand = Hw->BigVaSpans[i].StartPage;
                bestIdx = i;
            }
        }
    }
    if (bestIdx >= GCL_MAX_VA_SPANS) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    {
        ULONGLONG sStart = Hw->BigVaSpans[bestIdx].StartPage;
        ULONGLONG sEnd = sStart + Hw->BigVaSpans[bestIdx].CountPages;
        if (bestCand > sStart) {
            ULONG freeSlot = GCL_MAX_VA_SPANS;
            for (i = 0; i < GCL_MAX_VA_SPANS; i++) {
                if (!Hw->BigVaSpans[i].Used) { freeSlot = i; break; }
            }
            if (freeSlot < GCL_MAX_VA_SPANS) {
                Hw->BigVaSpans[freeSlot].StartPage = sStart;
                Hw->BigVaSpans[freeSlot].CountPages = bestCand - sStart;
                Hw->BigVaSpans[freeSlot].Used = TRUE;
            } else {
                bestCand = sStart;
            }
        }
        startPage = bestCand;
        Hw->BigVaSpans[bestIdx].StartPage = bestCand + PageCount;
        Hw->BigVaSpans[bestIdx].CountPages = sEnd - (bestCand + PageCount);
        if (Hw->BigVaSpans[bestIdx].CountPages == 0ULL) Hw->BigVaSpans[bestIdx].Used = FALSE;
    }
    ExReleaseFastMutex(&Hw->SubmitLock);

    /* Lazily allocate PDE0 (and 4K PTs ONLY for non-2M-huge slots) at PASSIVE_LEVEL */
    {
        ULONGLONG endPage = startPage + PageCount;
        ULONGLONG firstPtAbs = startPage / 512ULL;
        ULONGLONG lastPtAbs = (endPage - 1ULL) / 512ULL;
        ULONGLONG ptAbs;
        GCL_DMA_BUF freePts[32];
        ULONG nFreePts = 0U, fi;
        NTSTATUS prepStatus = STATUS_SUCCESS;
        for (ptAbs = firstPtAbs; ptAbs <= lastPtAbs; ptAbs++) {
            ULONG p1 = (ULONG)(ptAbs / 256ULL);
            ULONG p0 = (ULONG)(ptAbs % 256ULL);
            ULONGLONG ptStart = ptAbs * 512ULL;
            ULONGLONG ptEnd = ptStart + 512ULL;
            BOOLEAN full2M = (ptStart >= startPage && ptEnd <= endPage &&
                              (((VidBasePa + (ptStart - startPage) * GCL_PG) & 0x1FFFFFULL) == 0ULL));
            if (p1 >= GCL_BIG_PDE1_COUNT) { prepStatus = STATUS_INSUFFICIENT_RESOURCES; break; }
            if (!Hw->BigPde0[p1].Cpu) {
                GCL_DMA_BUF newPde0;
                GCL_DMA_BUF *ptArr = (GCL_DMA_BUF *)ExAllocatePool2(
                    POOL_FLAG_NON_PAGED, 256ULL * sizeof(GCL_DMA_BUF), 'tPgB');
                if (!ptArr) { prepStatus = STATUS_INSUFFICIENT_RESOURCES; break; }
                if (!GclAllocDma(Hw, GCL_PG, &newPde0)) {
                    ExFreePoolWithTag(ptArr, 'tPgB');
                    prepStatus = STATUS_INSUFFICIENT_RESOURCES;
                    break;
                }
                ExAcquireFastMutex(&Hw->SubmitLock);
                if (!Hw->BigPde0[p1].Cpu) {
                    Hw->BigPde0[p1] = newPde0;
                    Hw->BigPts[p1] = ptArr;
                    pde1[GCL_BIG_PDE1_START + p1] = GclMakePdeSys(newPde0.Pa);
                    newPde0.Handle = NULL;
                    ptArr = NULL;
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
                if (newPde0.Handle) GclFreeDma(&newPde0);
                if (ptArr) ExFreePoolWithTag(ptArr, 'tPgB');
            }
            if (full2M && Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
                if (nFreePts == 32U) {
                    GclHwWaitPending(Hw);
                    ExAcquireFastMutex(&Hw->SubmitLock);
                    KeMemoryBarrier();
                    GclTlbInvalidate(Hw);
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    for (fi = 0U; fi < nFreePts; fi++) GclFreeDma(&freePts[fi]);
                    nFreePts = 0U;
                }
                ExAcquireFastMutex(&Hw->SubmitLock);
                if (Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
                    ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = 0ULL;
                    freePts[nFreePts++] = Hw->BigPts[p1][p0];
                    RtlZeroMemory(&Hw->BigPts[p1][p0], sizeof(GCL_DMA_BUF));
                    Hw->TlbDirty = TRUE;
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
            } else if (!full2M && !Hw->BigPts[p1][p0].Cpu) {
                GCL_DMA_BUF newPt;
                if (!GclAllocDma(Hw, GCL_PG, &newPt)) { prepStatus = STATUS_INSUFFICIENT_RESOURCES; break; }
                ExAcquireFastMutex(&Hw->SubmitLock);
                if (!Hw->BigPts[p1][p0].Cpu) {
                    Hw->BigPts[p1][p0] = newPt;
                    ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] = 0ULL;
                    ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = GclMakePdeSys(newPt.Pa);
                    newPt.Handle = NULL;
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
                if (newPt.Handle) GclFreeDma(&newPt);
            }
        }
        if (nFreePts > 0U) {
            GclHwWaitPending(Hw);
            ExAcquireFastMutex(&Hw->SubmitLock);
            KeMemoryBarrier();
            GclTlbInvalidate(Hw);
            ExReleaseFastMutex(&Hw->SubmitLock);
            for (fi = 0U; fi < nFreePts; fi++) GclFreeDma(&freePts[fi]);
        }
        if (!NT_SUCCESS(prepStatus)) return prepStatus;
    }

    GclHwWaitPending(Hw);
    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < PageCount; ) {
        ULONGLONG slot = startPage + i;
        ULONGLONG ptAbs = slot / 512ULL;
        ULONG p1 = (ULONG)(ptAbs / 256ULL);
        ULONG p0 = (ULONG)(ptAbs % 256ULL);
        ULONGLONG pa = VidBasePa + (ULONGLONG)i * GCL_PG;
        if ((slot & 511ULL) == 0ULL && (PageCount - i) >= 512U &&
            (pa & 0x1FFFFFULL) == 0ULL && !Hw->BigPts[p1][p0].Cpu) {
            /* 2 MiB huge-page leaf in PDE0: 512x GPU TLB coverage, zero 4K PT walks! */
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] = IsSysBar1 ? GclMakePteSys(pa) : GclMakePteVid(pa);
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = 0ULL;
            i += 512U;
        } else {
            ((u64 *)Hw->BigPts[p1][p0].Cpu)[(ULONG)(slot % 512ULL)] = IsSysBar1 ? GclMakePteSys(pa) : GclMakePteVid(pa);
            i++;
        }
    }
    Hw->LastWindow = 0xFFFFFFFFU;
    Hw->DataDirty = TRUE;
    Hw->TlbDirty = TRUE;
    GclPublishUmState(Hw);
    {
        LARGE_INTEGER fq;
        KeQueryPerformanceCounter(&fq);
        Hw->QpcFreq = fq.QuadPart ? fq.QuadPart : 10000000LL;
    }
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);

    *GpuVaOut = GCL_BIG_VA_BASE + startPage * GCL_PG;
    return STATUS_SUCCESS;
}

static NTSTATUS GclHwMapBigVram(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG VidBasePa,
    _In_ ULONG PageCount,
    _Out_ ULONGLONG *GpuVaOut)
{
    return GclHwMapBigContig(Hw, VidBasePa, PageCount, FALSE, GpuVaOut);
}

NTSTATUS GclHwMapPeerBar1(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG PeerBar1Pa,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONG *PagesOut)
{
    ULONGLONG alignedPa = PeerBar1Pa & ~(ULONGLONG)(GCL_PG - 1ULL);
    ULONGLONG off = PeerBar1Pa - alignedPa;
    ULONGLONG total = (off + SizeBytes + GCL_PG - 1ULL) & ~(ULONGLONG)(GCL_PG - 1ULL);
    ULONG pages;
    ULONGLONG va = 0ULL;
    NTSTATUS st;
    *GpuVaOut = 0ULL;
    *PagesOut = 0U;
    if (!Hw->HwReady || !PeerBar1Pa || !SizeBytes || total > (32ULL << 30)) {
        return STATUS_INVALID_PARAMETER;
    }
    pages = (ULONG)(total / GCL_PG);
    st = GclHwMapBigContig(Hw, alignedPa, pages, TRUE, &va);
    if (!NT_SUCCESS(st)) return st;
    *GpuVaOut = va + off;
    *PagesOut = pages;
    return STATUS_SUCCESS;
}

VOID GclHwUnmapPeerBar1(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount)
{
    GclHwUnmapBigSys(Hw, GpuVa & ~(ULONGLONG)(GCL_PG - 1ULL), PageCount);
}

/* Coalesce [StartPage, StartPage + PageCount) back into a span table (caller holds SubmitLock). */
static VOID GclReturnSpanCoalesced(
    _Inout_updates_(MaxSpans) GCL_VRAM_SPAN *Spans,
    _In_ ULONG MaxSpans,
    _In_ ULONGLONG StartPage,
    _In_ ULONGLONG PageCount);

static VOID GclReturnBigVaSpanLocked(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG StartPage,
    _In_ ULONGLONG PageCount)
{
    GclReturnSpanCoalesced(Hw->BigVaSpans, GCL_MAX_VA_SPANS, StartPage, PageCount);
}

/* Populate a freshly allocated 4 KiB PT from a GA102 MMU v2 2 MiB leaf PTE, preserving
 * exact PA and all flag bits (aperture/vol/cache/kind/RO/atomic/priv) for untouched entries. */
static VOID GclFillSplitPt(_Out_writes_(512) u64 *Pt, _In_ u64 LeafPte)
{
    u64 basePte = LeafPte & ~(0x1FFULL << 8);
    ULONG k;
    for (k = 0; k < 512U; k++) {
        Pt[k] = basePte | ((u64)k << 8);
    }
}

/* Split a 2 MiB PDE0 leaf into 512 x 4 KiB PTEs at PASSIVE_LEVEL (must NOT hold SubmitLock). */
static NTSTATUS GclSplitBigLeafPt(_Inout_ GCL_HW_CTX *Hw, _In_ ULONG p1, _In_ ULONG p0)
{
    GCL_DMA_BUF newPt;
    BOOLEAN needSplit = FALSE;
    u64 *pde0;
    u64 leafPte;

    if (!Hw || p1 >= GCL_BIG_PDE1_COUNT || p0 >= 256U) return STATUS_INVALID_PARAMETER;

    ExAcquireFastMutex(&Hw->SubmitLock);
    if (Hw->BigPde0[p1].Cpu && Hw->BigPts[p1] && !Hw->BigPts[p1][p0].Cpu) {
        pde0 = (u64 *)Hw->BigPde0[p1].Cpu;
        if ((pde0[p0 * 2U + 0U] & 1ULL) != 0ULL) {
            needSplit = TRUE;
        }
    }
    ExReleaseFastMutex(&Hw->SubmitLock);

    if (!needSplit) return STATUS_SUCCESS;

    if (!GclAllocDma(Hw, GCL_PG, &newPt)) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    if (Hw->BigPde0[p1].Cpu && Hw->BigPts[p1] && !Hw->BigPts[p1][p0].Cpu) {
        pde0 = (u64 *)Hw->BigPde0[p1].Cpu;
        leafPte = pde0[p0 * 2U + 0U];
        if ((leafPte & 1ULL) != 0ULL) {
            GclFillSplitPt((u64 *)newPt.Cpu, leafPte);
            KeMemoryBarrier();
            Hw->BigPts[p1][p0] = newPt;
            pde0[p0 * 2U + 1U] = GclMakePdeSys(newPt.Pa);
            KeMemoryBarrier();
            pde0[p0 * 2U + 0U] = 0ULL;
            newPt.Handle = NULL;
        }
    }
    ExReleaseFastMutex(&Hw->SubmitLock);

    if (newPt.Handle) {
        GclFreeDma(&newPt);
    }
    return STATUS_SUCCESS;
}

NTSTATUS GclHwMapBigSys(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(MdlCount) PMDL *Mdls,
    _In_ ULONG MdlCount,
    _In_ ULONG TotalPages,
    _In_ BOOLEAN Cached,
    _Out_ ULONGLONG *GpuVaOut)
{
    ULONGLONG startPage = 0, bestStart = ~0ULL;
    ULONG i, m, bestIdx = GCL_MAX_VA_SPANS;
    u64 *pde1 = (u64 *)(Hw->ImageBuf.Cpu + 2U * GCL_PG);
    NTSTATUS wst;
    NTSTATUS failSt = STATUS_INSUFFICIENT_RESOURCES;

    if (!Hw->HwReady || !TotalPages || !MdlCount || !Mdls || !GpuVaOut) {
        return STATUS_INVALID_PARAMETER;
    }

    wst = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(wst)) {
        return wst;
    }
    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < GCL_MAX_VA_SPANS; i++) {
        if (Hw->BigVaSpans[i].Used && Hw->BigVaSpans[i].CountPages >= TotalPages &&
            Hw->BigVaSpans[i].StartPage < bestStart) {
            bestStart = Hw->BigVaSpans[i].StartPage;
            bestIdx = i;
        }
    }
    if (bestIdx >= GCL_MAX_VA_SPANS) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    startPage = Hw->BigVaSpans[bestIdx].StartPage;
    Hw->BigVaSpans[bestIdx].StartPage += TotalPages;
    Hw->BigVaSpans[bestIdx].CountPages -= TotalPages;
    if (Hw->BigVaSpans[bestIdx].CountPages == 0) Hw->BigVaSpans[bestIdx].Used = FALSE;
    ExReleaseFastMutex(&Hw->SubmitLock);

    {
        ULONGLONG endPage;
        ULONGLONG firstPtAbs;
        ULONGLONG lastPtAbs;
        ULONGLONG ptAbs;
        if (startPage >= GCL_BIG_MAX_PAGES || TotalPages > GCL_BIG_MAX_PAGES - startPage) {
            failSt = STATUS_INSUFFICIENT_RESOURCES;
            goto fail_span;
        }
        endPage = startPage + TotalPages;
        firstPtAbs = startPage / 512ULL;
        lastPtAbs = (endPage - 1ULL) / 512ULL;
        for (ptAbs = firstPtAbs; ptAbs <= lastPtAbs; ptAbs++) {
            ULONG p1 = (ULONG)(ptAbs / 256ULL);
            ULONG p0 = (ULONG)(ptAbs % 256ULL);
            if (p1 >= GCL_BIG_PDE1_COUNT) {
                failSt = STATUS_INSUFFICIENT_RESOURCES;
                goto fail_span;
            }
            if (!Hw->BigPde0[p1].Cpu) {
                GCL_DMA_BUF newPde0;
                GCL_DMA_BUF *ptArr = (GCL_DMA_BUF *)ExAllocatePool2(
                    POOL_FLAG_NON_PAGED, 256ULL * sizeof(GCL_DMA_BUF), 'tPgB');
                if (!ptArr) {
                    failSt = STATUS_INSUFFICIENT_RESOURCES;
                    goto fail_span;
                }
                if (!GclAllocDma(Hw, GCL_PG, &newPde0)) {
                    ExFreePoolWithTag(ptArr, 'tPgB');
                    failSt = STATUS_INSUFFICIENT_RESOURCES;
                    goto fail_span;
                }
                ExAcquireFastMutex(&Hw->SubmitLock);
                if (!Hw->BigPde0[p1].Cpu) {
                    Hw->BigPde0[p1] = newPde0;
                    Hw->BigPts[p1] = ptArr;
                    pde1[GCL_BIG_PDE1_START + p1] = GclMakePdeSys(newPde0.Pa);
                    newPde0.Handle = NULL;
                    ptArr = NULL;
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
                if (newPde0.Handle) GclFreeDma(&newPde0);
                if (ptArr) ExFreePoolWithTag(ptArr, 'tPgB');
            }
            if (!Hw->BigPts[p1]) {
                failSt = STATUS_INSUFFICIENT_RESOURCES;
                goto fail_span;
            }
            if (!Hw->BigPts[p1][p0].Cpu) {
                GCL_DMA_BUF newPt;
                if (!GclAllocDma(Hw, GCL_PG, &newPt)) {
                    failSt = STATUS_INSUFFICIENT_RESOURCES;
                    goto fail_span;
                }
                ExAcquireFastMutex(&Hw->SubmitLock);
                if (!Hw->BigPts[p1][p0].Cpu) {
                    Hw->BigPts[p1][p0] = newPt;
                    ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] = 0ULL;
                    ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = GclMakePdeSys(newPt.Pa);
                    newPt.Handle = NULL;
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
                if (newPt.Handle) GclFreeDma(&newPt);
            }
        }
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    {
        ULONGLONG slot = startPage;
        for (m = 0; m < MdlCount; m++) {
            PMDL mdl = Mdls[m];
            ULONG nPfn = ADDRESS_AND_SIZE_TO_SPAN_PAGES(MmGetMdlVirtualAddress(mdl), MmGetMdlByteCount(mdl));
            PPFN_NUMBER pfns = MmGetMdlPfnArray(mdl);
            for (i = 0; i < nPfn && (slot - startPage) < TotalPages; i++, slot++) {
                ULONGLONG ptAbs = slot / 512ULL;
                ULONG p1 = (ULONG)(ptAbs / 256ULL);
                ULONG p0 = (ULONG)(ptAbs % 256ULL);
                ((u64 *)Hw->BigPts[p1][p0].Cpu)[(ULONG)(slot % 512ULL)] =
                    Cached ? GclMakePteSysCached((u64)pfns[i] << 12)
                           : GclMakePteSys((u64)pfns[i] << 12);
            }
        }
    }
    Hw->LastWindow = 0xFFFFFFFFU;
    Hw->DataDirty = TRUE;
    Hw->TlbDirty = TRUE;
    GclPublishUmState(Hw);
    {
        LARGE_INTEGER fq;
        KeQueryPerformanceCounter(&fq);
        Hw->QpcFreq = fq.QuadPart ? fq.QuadPart : 10000000LL;
    }
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);

    *GpuVaOut = GCL_BIG_VA_BASE + startPage * GCL_PG;
    return STATUS_SUCCESS;

fail_span:
    ExAcquireFastMutex(&Hw->SubmitLock);
    GclReturnBigVaSpanLocked(Hw, startPage, TotalPages);
    ExReleaseFastMutex(&Hw->SubmitLock);
    return failSt;
}

/* Coalesce [StartPage, StartPage + PageCount) back into a span table (caller holds SubmitLock). */
static VOID GclReturnSpanCoalesced(
    _Inout_updates_(MaxSpans) GCL_VRAM_SPAN *Spans,
    _In_ ULONG MaxSpans,
    _In_ ULONGLONG StartPage,
    _In_ ULONGLONG PageCount)
{
    ULONG i, leftIdx = MaxSpans, rightIdx = MaxSpans;
    ULONGLONG endPage = StartPage + PageCount;
    if (!PageCount) return;
    for (i = 0; i < MaxSpans; i++) {
        if (!Spans[i].Used) continue;
        if (Spans[i].StartPage + Spans[i].CountPages == StartPage) leftIdx = i;
        else if (endPage == Spans[i].StartPage) rightIdx = i;
    }
    if (leftIdx < MaxSpans && rightIdx < MaxSpans && leftIdx != rightIdx) {
        Spans[leftIdx].CountPages += PageCount + Spans[rightIdx].CountPages;
        Spans[rightIdx].Used = FALSE;
        Spans[rightIdx].StartPage = 0ULL;
        Spans[rightIdx].CountPages = 0ULL;
    } else if (leftIdx < MaxSpans) {
        Spans[leftIdx].CountPages += PageCount;
    } else if (rightIdx < MaxSpans) {
        Spans[rightIdx].StartPage = StartPage;
        Spans[rightIdx].CountPages += PageCount;
    } else {
        for (i = 0; i < MaxSpans; i++) {
            if (!Spans[i].Used) {
                Spans[i].StartPage = StartPage;
                Spans[i].CountPages = PageCount;
                Spans[i].Used = TRUE;
                break;
            }
        }
    }
}

static NTSTATUS GclHwUnmapBigVramEx(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount,
    _In_ BOOLEAN Force)
{
    ULONGLONG startPage, endPage, firstPtAbs, lastPtAbs, ptAbs;
    ULONG i;
    NTSTATUS wst;

    if (!PageCount || GpuVa < GCL_BIG_VA_BASE) return STATUS_SUCCESS;
    startPage = (GpuVa - GCL_BIG_VA_BASE) / GCL_PG;
    if (startPage >= GCL_BIG_MAX_PAGES || PageCount > GCL_BIG_MAX_PAGES - startPage) return STATUS_INVALID_PARAMETER;
    endPage = startPage + PageCount;

    wst = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(wst) && !Force) return wst;

    /* Split any partially covered 2 MiB PDE0 leaves at PASSIVE_LEVEL before acquiring SubmitLock. */
    firstPtAbs = startPage / 512ULL;
    lastPtAbs = (endPage - 1ULL) / 512ULL;
    for (ptAbs = firstPtAbs; ptAbs <= lastPtAbs; ptAbs++) {
        ULONGLONG ptStart = ptAbs * 512ULL;
        ULONGLONG ptEnd = ptStart + 512ULL;
        if (ptStart < startPage || ptEnd > endPage) {
            ULONG p1 = (ULONG)(ptAbs / 256ULL);
            ULONG p0 = (ULONG)(ptAbs % 256ULL);
            if (p1 < GCL_BIG_PDE1_COUNT) {
                NTSTATUS sst = GclSplitBigLeafPt(Hw, p1, p0);
                if (!NT_SUCCESS(sst) && !Force) return sst;
            }
        }
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < PageCount; ) {
        ULONGLONG slot = startPage + i;
        ULONGLONG pta = slot / 512ULL;
        ULONG p1 = (ULONG)(pta / 256ULL);
        ULONG p0 = (ULONG)(pta % 256ULL);
        if (p1 < GCL_BIG_PDE1_COUNT && Hw->BigPde0[p1].Cpu &&
            (slot & 511ULL) == 0ULL && (PageCount - i) >= 512U &&
            ((((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] & 1ULL) != 0ULL)) {
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] = 0ULL;
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = 0ULL;
            i += 512U;
        } else {
            if (p1 < GCL_BIG_PDE1_COUNT && Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
                ((u64 *)Hw->BigPts[p1][p0].Cpu)[(ULONG)(slot % 512ULL)] = 0ULL;
            }
            i++;
        }
    }
    Hw->LastWindow = 0xFFFFFFFFU;
    Hw->DataDirty = TRUE;
    Hw->TlbDirty = TRUE;
    GclPublishUmState(Hw);
    {
        LARGE_INTEGER fq;
        KeQueryPerformanceCounter(&fq);
        Hw->QpcFreq = fq.QuadPart ? fq.QuadPart : 10000000LL;
    }
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);

    GclReturnBigVaSpanLocked(Hw, startPage, PageCount);
    ExReleaseFastMutex(&Hw->SubmitLock);
    return STATUS_SUCCESS;
}

static NTSTATUS GclHwUnmapBigVram(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount)
{
    return GclHwUnmapBigVramEx(Hw, GpuVa, PageCount, FALSE);
}

NTSTATUS GclHwUnmapBigSys(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount)
{
    return GclHwUnmapBigVramEx(Hw, GpuVa, PageCount, FALSE);
}

NTSTATUS GclHwForceUnmapBigSys(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount)
{
    return GclHwUnmapBigVramEx(Hw, GpuVa, PageCount, TRUE);
}

NTSTATUS GclHwAllocVram(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONGLONG *PhysBaseOut,
    _Out_ ULONG *PageCountOut)
{
    ULONGLONG needPages = (SizeBytes + GCL_PG - 1ULL) / GCL_PG;
    ULONGLONG startPage = 0, bestStart = ~0ULL;
    ULONG i, bestIdx = GCL_MAX_VRAM_SPANS;
    NTSTATUS st;

    if (!Hw->HwReady || !Hw->VramReady || !Hw->StagingVa || needPages == 0 || needPages > GCL_BIG_MAX_PAGES) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < GCL_MAX_VRAM_SPANS; i++) {
        ULONGLONG sStart, sEnd, cand;
        if (!Hw->VramSpans[i].Used || Hw->VramSpans[i].CountPages < needPages) continue;
        sStart = Hw->VramSpans[i].StartPage;
        sEnd = sStart + Hw->VramSpans[i].CountPages;
        cand = (needPages >= 512ULL) ? ((sStart + 511ULL) & ~511ULL) : sStart;
        if (cand < sEnd && (sEnd - cand) >= needPages && cand < bestStart) {
            bestStart = cand;
            bestIdx = i;
        }
    }
    if (bestIdx >= GCL_MAX_VRAM_SPANS && needPages >= 512ULL) {
        for (i = 0; i < GCL_MAX_VRAM_SPANS; i++) {
            if (Hw->VramSpans[i].Used && Hw->VramSpans[i].CountPages >= needPages &&
                Hw->VramSpans[i].StartPage < bestStart) {
                bestStart = Hw->VramSpans[i].StartPage;
                bestIdx = i;
            }
        }
    }
    if (bestIdx >= GCL_MAX_VRAM_SPANS) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    {
        ULONGLONG sStart = Hw->VramSpans[bestIdx].StartPage;
        ULONGLONG sEnd = sStart + Hw->VramSpans[bestIdx].CountPages;
        if (bestStart > sStart) {
            ULONG freeSlot = GCL_MAX_VRAM_SPANS;
            for (i = 0; i < GCL_MAX_VRAM_SPANS; i++) {
                if (!Hw->VramSpans[i].Used) { freeSlot = i; break; }
            }
            if (freeSlot < GCL_MAX_VRAM_SPANS) {
                Hw->VramSpans[freeSlot].StartPage = sStart;
                Hw->VramSpans[freeSlot].CountPages = bestStart - sStart;
                Hw->VramSpans[freeSlot].Used = TRUE;
            } else {
                bestStart = sStart;
            }
        }
        startPage = bestStart;
        Hw->VramSpans[bestIdx].StartPage = bestStart + needPages;
        Hw->VramSpans[bestIdx].CountPages = sEnd - (bestStart + needPages);
        if (Hw->VramSpans[bestIdx].CountPages == 0) Hw->VramSpans[bestIdx].Used = FALSE;
    }
    ExReleaseFastMutex(&Hw->SubmitLock);

    /* Route >= 2 MiB allocations into multi-PDE1 VASpace to get 2 MiB PDE0 huge pages! */
    if (needPages >= 512ULL) {
        st = GclHwMapBigVram(Hw, startPage * GCL_PG, (ULONG)needPages, GpuVaOut);
    } else {
        st = GclHwMapPagesInternal(Hw, NULL, startPage * GCL_PG, (ULONG)needPages, GpuVaOut);
        if (!NT_SUCCESS(st)) {
            st = GclHwMapBigVram(Hw, startPage * GCL_PG, (ULONG)needPages, GpuVaOut);
        }
    }
    if (!NT_SUCCESS(st)) {
        ExAcquireFastMutex(&Hw->SubmitLock);
        for (i = 0; i < GCL_MAX_VRAM_SPANS; i++) {
            if (!Hw->VramSpans[i].Used) {
                Hw->VramSpans[i].StartPage = startPage;
                Hw->VramSpans[i].CountPages = needPages;
                Hw->VramSpans[i].Used = TRUE;
                break;
            }
        }
        ExReleaseFastMutex(&Hw->SubmitLock);
        return st;
    }
    *PhysBaseOut = startPage * GCL_PG;
    *PageCountOut = (ULONG)needPages;
    return STATUS_SUCCESS;
}

static NTSTATUS GclHwAllocVramTop(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONGLONG *PhysBaseOut,
    _Out_ ULONG *PageCountOut)
{
    ULONGLONG needPages = (SizeBytes + GCL_PG - 1ULL) / GCL_PG;
    ULONGLONG startPage = 0, bestStart = 0;
    ULONG i, bestIdx = GCL_MAX_VRAM_SPANS;
    NTSTATUS st;

    if (!Hw->HwReady || !Hw->VramReady || !Hw->StagingVa || needPages == 0 || needPages > GCL_BIG_MAX_PAGES) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < GCL_MAX_VRAM_SPANS; i++) {
        ULONGLONG sStart, sEnd, cand;
        if (!Hw->VramSpans[i].Used || Hw->VramSpans[i].CountPages < needPages) continue;
        sStart = Hw->VramSpans[i].StartPage;
        sEnd = sStart + Hw->VramSpans[i].CountPages;
        cand = (sEnd - needPages) & ~511ULL;
        if (cand >= sStart && (sEnd - cand) >= needPages && (bestIdx >= GCL_MAX_VRAM_SPANS || cand > bestStart)) {
            bestStart = cand;
            bestIdx = i;
        }
    }
    if (bestIdx >= GCL_MAX_VRAM_SPANS) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return GclHwAllocVram(Hw, SizeBytes, GpuVaOut, PhysBaseOut, PageCountOut);
    }
    {
        ULONGLONG sStart = Hw->VramSpans[bestIdx].StartPage;
        ULONGLONG sEnd = sStart + Hw->VramSpans[bestIdx].CountPages;
        ULONGLONG tail = sEnd - (bestStart + needPages);
        startPage = bestStart;
        Hw->VramSpans[bestIdx].CountPages = bestStart - sStart;
        if (Hw->VramSpans[bestIdx].CountPages == 0ULL) Hw->VramSpans[bestIdx].Used = FALSE;
        if (tail > 0ULL) {
            GclReturnSpanCoalesced(Hw->VramSpans, GCL_MAX_VRAM_SPANS, bestStart + needPages, tail);
        }
    }
    ExReleaseFastMutex(&Hw->SubmitLock);

    st = GclHwMapBigVram(Hw, startPage * GCL_PG, (ULONG)needPages, GpuVaOut);
    if (!NT_SUCCESS(st)) {
        ExAcquireFastMutex(&Hw->SubmitLock);
        GclReturnSpanCoalesced(Hw->VramSpans, GCL_MAX_VRAM_SPANS, startPage, needPages);
        ExReleaseFastMutex(&Hw->SubmitLock);
        return st;
    }
    *PhysBaseOut = startPage * GCL_PG;
    *PageCountOut = (ULONG)needPages;
    return STATUS_SUCCESS;
}

VOID GclHwFreeVram(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONGLONG PhysBase,
    _In_ ULONG PageCount)
{
    ULONGLONG startPage = PhysBase / GCL_PG;
    NTSTATUS ust = STATUS_SUCCESS;

    if (GpuVa >= GCL_BIG_VA_BASE) {
        ust = GclHwUnmapBigVram(Hw, GpuVa, PageCount);
    } else {
        ust = GclHwUnmapPages(Hw, GpuVa, PageCount);
    }
    if (!NT_SUCCESS(ust)) return;

    ExAcquireFastMutex(&Hw->SubmitLock);
    GclReturnSpanCoalesced(Hw->VramSpans, GCL_MAX_VRAM_SPANS, startPage, PageCount);
    ExReleaseFastMutex(&Hw->SubmitLock);
}

NTSTATUS GclHwVmmReserveVa(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONG *PagesOut)
{
    ULONGLONG needPages = (SizeBytes + GCL_PG - 1ULL) / GCL_PG;
    ULONGLONG bestCand = ~0ULL;
    ULONG i, bestIdx = GCL_MAX_VA_SPANS;

    if (!Hw->HwReady || needPages == 0ULL || needPages > GCL_BIG_MAX_PAGES) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < GCL_MAX_VA_SPANS; i++) {
        ULONGLONG sStart, sEnd, cand;
        if (!Hw->BigVaSpans[i].Used || Hw->BigVaSpans[i].CountPages < needPages) continue;
        sStart = Hw->BigVaSpans[i].StartPage;
        sEnd = sStart + Hw->BigVaSpans[i].CountPages;
        cand = (needPages >= 512ULL) ? ((sStart + 511ULL) & ~511ULL) : sStart;
        if (cand < sEnd && (sEnd - cand) >= needPages && cand < bestCand) {
            bestCand = cand;
            bestIdx = i;
        }
    }
    if (bestIdx >= GCL_MAX_VA_SPANS) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    {
        ULONGLONG sStart = Hw->BigVaSpans[bestIdx].StartPage;
        ULONGLONG sEnd = sStart + Hw->BigVaSpans[bestIdx].CountPages;
        if (bestCand > sStart) {
            ULONG freeSlot = GCL_MAX_VA_SPANS;
            for (i = 0; i < GCL_MAX_VA_SPANS; i++) {
                if (!Hw->BigVaSpans[i].Used) { freeSlot = i; break; }
            }
            if (freeSlot >= GCL_MAX_VA_SPANS) {
                ExReleaseFastMutex(&Hw->SubmitLock);
                return STATUS_INSUFFICIENT_RESOURCES;
            }
            Hw->BigVaSpans[freeSlot].StartPage = sStart;
            Hw->BigVaSpans[freeSlot].CountPages = bestCand - sStart;
            Hw->BigVaSpans[freeSlot].Used = TRUE;
        }
        Hw->BigVaSpans[bestIdx].StartPage = bestCand + needPages;
        Hw->BigVaSpans[bestIdx].CountPages = sEnd - (bestCand + needPages);
        if (Hw->BigVaSpans[bestIdx].CountPages == 0ULL) Hw->BigVaSpans[bestIdx].Used = FALSE;
    }
    ExReleaseFastMutex(&Hw->SubmitLock);

    *GpuVaOut = GCL_BIG_VA_BASE + bestCand * GCL_PG;
    *PagesOut = (ULONG)needPages;
    return STATUS_SUCCESS;
}

VOID GclHwVmmUnmap(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount)
{
    ULONGLONG startPage, endPage, firstPtAbs, lastPtAbs, ptAbs;
    ULONG i;
    NTSTATUS wst;

    if (!PageCount || GpuVa < GCL_BIG_VA_BASE) return;
    startPage = (GpuVa - GCL_BIG_VA_BASE) / GCL_PG;
    if (startPage >= GCL_BIG_MAX_PAGES || PageCount > GCL_BIG_MAX_PAGES - startPage) return;
    endPage = startPage + PageCount;

    wst = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(wst)) return;

    /* Split any partially covered 2 MiB PDE0 leaves at PASSIVE_LEVEL before acquiring SubmitLock. */
    firstPtAbs = startPage / 512ULL;
    lastPtAbs = (endPage - 1ULL) / 512ULL;
    for (ptAbs = firstPtAbs; ptAbs <= lastPtAbs; ptAbs++) {
        ULONGLONG ptStart = ptAbs * 512ULL;
        ULONGLONG ptEnd = ptStart + 512ULL;
        if (ptStart < startPage || ptEnd > endPage) {
            ULONG p1 = (ULONG)(ptAbs / 256ULL);
            ULONG p0 = (ULONG)(ptAbs % 256ULL);
            if (p1 < GCL_BIG_PDE1_COUNT) {
                if (!NT_SUCCESS(GclSplitBigLeafPt(Hw, p1, p0))) return;
            }
        }
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < PageCount; ) {
        ULONGLONG slot = startPage + i;
        ULONGLONG pta = slot / 512ULL;
        ULONG p1 = (ULONG)(pta / 256ULL);
        ULONG p0 = (ULONG)(pta % 256ULL);
        if (p1 < GCL_BIG_PDE1_COUNT && Hw->BigPde0[p1].Cpu &&
            (slot & 511ULL) == 0ULL && (PageCount - i) >= 512U &&
            ((((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] & 1ULL) != 0ULL)) {
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] = 0ULL;
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = 0ULL;
            i += 512U;
        } else {
            if (p1 < GCL_BIG_PDE1_COUNT && Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
                ((u64 *)Hw->BigPts[p1][p0].Cpu)[(ULONG)(slot % 512ULL)] = 0ULL;
            }
            i++;
        }
    }
    Hw->LastWindow = 0xFFFFFFFFU;
    Hw->DataDirty = TRUE;
    Hw->TlbDirty = TRUE;
    GclPublishUmState(Hw);
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);
}

VOID GclHwVmmFreeVa(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount)
{
    ULONGLONG startPage;
    if (!PageCount || GpuVa < GCL_BIG_VA_BASE) return;
    GclHwVmmUnmap(Hw, GpuVa, PageCount);
    startPage = (GpuVa - GCL_BIG_VA_BASE) / GCL_PG;
    ExAcquireFastMutex(&Hw->SubmitLock);
    GclReturnSpanCoalesced(Hw->BigVaSpans, GCL_MAX_VA_SPANS, startPage, PageCount);
    ExReleaseFastMutex(&Hw->SubmitLock);
}

NTSTATUS GclHwVmmAllocPhys(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *PhysBaseOut,
    _Out_ ULONG *PagesOut)
{
    ULONGLONG needPages = (SizeBytes + GCL_PG - 1ULL) / GCL_PG;
    ULONGLONG startPage = 0, bestStart = ~0ULL;
    ULONG i, bestIdx = GCL_MAX_VRAM_SPANS;

    if (!Hw->HwReady || !Hw->VramReady || needPages == 0ULL || needPages > GCL_BIG_MAX_PAGES) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < GCL_MAX_VRAM_SPANS; i++) {
        ULONGLONG sStart, sEnd, cand;
        if (!Hw->VramSpans[i].Used || Hw->VramSpans[i].CountPages < needPages) continue;
        sStart = Hw->VramSpans[i].StartPage;
        sEnd = sStart + Hw->VramSpans[i].CountPages;
        cand = (needPages >= 512ULL) ? ((sStart + 511ULL) & ~511ULL) : sStart;
        if (cand < sEnd && (sEnd - cand) >= needPages && cand < bestStart) {
            bestStart = cand;
            bestIdx = i;
        }
    }
    if (bestIdx >= GCL_MAX_VRAM_SPANS && needPages >= 512ULL) {
        for (i = 0; i < GCL_MAX_VRAM_SPANS; i++) {
            if (Hw->VramSpans[i].Used && Hw->VramSpans[i].CountPages >= needPages &&
                Hw->VramSpans[i].StartPage < bestStart) {
                bestStart = Hw->VramSpans[i].StartPage;
                bestIdx = i;
            }
        }
    }
    if (bestIdx >= GCL_MAX_VRAM_SPANS) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    {
        ULONGLONG sStart = Hw->VramSpans[bestIdx].StartPage;
        ULONGLONG sEnd = sStart + Hw->VramSpans[bestIdx].CountPages;
        if (bestStart > sStart) {
            ULONG freeSlot = GCL_MAX_VRAM_SPANS;
            for (i = 0; i < GCL_MAX_VRAM_SPANS; i++) {
                if (!Hw->VramSpans[i].Used) { freeSlot = i; break; }
            }
            if (freeSlot < GCL_MAX_VRAM_SPANS) {
                Hw->VramSpans[freeSlot].StartPage = sStart;
                Hw->VramSpans[freeSlot].CountPages = bestStart - sStart;
                Hw->VramSpans[freeSlot].Used = TRUE;
            } else {
                bestStart = sStart;
            }
        }
        startPage = bestStart;
        Hw->VramSpans[bestIdx].StartPage = bestStart + needPages;
        Hw->VramSpans[bestIdx].CountPages = sEnd - (bestStart + needPages);
        if (Hw->VramSpans[bestIdx].CountPages == 0ULL) Hw->VramSpans[bestIdx].Used = FALSE;
    }
    ExReleaseFastMutex(&Hw->SubmitLock);

    *PhysBaseOut = startPage * GCL_PG;
    *PagesOut = (ULONG)needPages;
    return STATUS_SUCCESS;
}

VOID GclHwVmmFreePhys(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG PhysBase,
    _In_ ULONG PageCount)
{
    if (!PageCount) return;
    ExAcquireFastMutex(&Hw->SubmitLock);
    GclReturnSpanCoalesced(Hw->VramSpans, GCL_MAX_VRAM_SPANS, PhysBase / GCL_PG, PageCount);
    ExReleaseFastMutex(&Hw->SubmitLock);
}

NTSTATUS GclHwVmmMap(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONGLONG PhysBase,
    _In_ ULONG PageCount)
{
    ULONGLONG startPage, endPage, firstPtAbs, lastPtAbs, ptAbs;
    ULONG i;
    u64 *pde1 = (u64 *)(Hw->ImageBuf.Cpu + 2U * GCL_PG);

    if (!Hw->HwReady || !Hw->VramReady || !PageCount || GpuVa < GCL_BIG_VA_BASE) {
        return STATUS_INVALID_PARAMETER;
    }
    startPage = (GpuVa - GCL_BIG_VA_BASE) / GCL_PG;
    if (startPage >= GCL_BIG_MAX_PAGES || PageCount > GCL_BIG_MAX_PAGES - startPage) {
        return STATUS_INVALID_PARAMETER;
    }
    endPage = startPage + PageCount;

    {
        NTSTATUS wst = GclHwWaitPending(Hw);
        if (!NT_SUCCESS(wst)) return wst;
    }

    firstPtAbs = startPage / 512ULL;
    lastPtAbs = (endPage - 1ULL) / 512ULL;
    {
        GCL_DMA_BUF freePts[32];
        ULONG nFreePts = 0U, fi;
        NTSTATUS prepStatus = STATUS_SUCCESS;
        for (ptAbs = firstPtAbs; ptAbs <= lastPtAbs; ptAbs++) {
        ULONG p1 = (ULONG)(ptAbs / 256ULL);
        ULONG p0 = (ULONG)(ptAbs % 256ULL);
        ULONGLONG ptStart = ptAbs * 512ULL;
        ULONGLONG ptEnd = ptStart + 512ULL;
        BOOLEAN full2M = (ptStart >= startPage && ptEnd <= endPage &&
                          (((PhysBase + (ptStart - startPage) * GCL_PG) & 0x1FFFFFULL) == 0ULL));
        if (p1 >= GCL_BIG_PDE1_COUNT) { prepStatus = STATUS_INSUFFICIENT_RESOURCES; break; }
        if (!Hw->BigPde0[p1].Cpu) {
            GCL_DMA_BUF newPde0;
            GCL_DMA_BUF *ptArr = (GCL_DMA_BUF *)ExAllocatePool2(
                POOL_FLAG_NON_PAGED, 256ULL * sizeof(GCL_DMA_BUF), 'tPgB');
            if (!ptArr) { prepStatus = STATUS_INSUFFICIENT_RESOURCES; break; }
            if (!GclAllocDma(Hw, GCL_PG, &newPde0)) {
                ExFreePoolWithTag(ptArr, 'tPgB');
                prepStatus = STATUS_INSUFFICIENT_RESOURCES;
                break;
            }
            ExAcquireFastMutex(&Hw->SubmitLock);
            if (!Hw->BigPde0[p1].Cpu) {
                Hw->BigPde0[p1] = newPde0;
                Hw->BigPts[p1] = ptArr;
                pde1[GCL_BIG_PDE1_START + p1] = GclMakePdeSys(newPde0.Pa);
                newPde0.Handle = NULL;
                ptArr = NULL;
            }
            ExReleaseFastMutex(&Hw->SubmitLock);
            if (newPde0.Handle) GclFreeDma(&newPde0);
            if (ptArr) ExFreePoolWithTag(ptArr, 'tPgB');
        }
        if (full2M && Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
            if (nFreePts == 32U) {
                GclHwWaitPending(Hw);
                ExAcquireFastMutex(&Hw->SubmitLock);
                KeMemoryBarrier();
                GclTlbInvalidate(Hw);
                ExReleaseFastMutex(&Hw->SubmitLock);
                for (fi = 0U; fi < nFreePts; fi++) GclFreeDma(&freePts[fi]);
                nFreePts = 0U;
            }
            ExAcquireFastMutex(&Hw->SubmitLock);
            if (Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
                ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = 0ULL;
                freePts[nFreePts++] = Hw->BigPts[p1][p0];
                RtlZeroMemory(&Hw->BigPts[p1][p0], sizeof(GCL_DMA_BUF));
                Hw->TlbDirty = TRUE;
            }
            ExReleaseFastMutex(&Hw->SubmitLock);
        } else if (!full2M && Hw->BigPts[p1] && !Hw->BigPts[p1][p0].Cpu) {
            NTSTATUS sst = GclSplitBigLeafPt(Hw, p1, p0);
            if (!NT_SUCCESS(sst)) { prepStatus = sst; break; }
            if (!Hw->BigPts[p1][p0].Cpu) {
                GCL_DMA_BUF newPt;
                if (!GclAllocDma(Hw, GCL_PG, &newPt)) { prepStatus = STATUS_INSUFFICIENT_RESOURCES; break; }
                ExAcquireFastMutex(&Hw->SubmitLock);
                if (!Hw->BigPts[p1][p0].Cpu) {
                    u64 *pde0 = (u64 *)Hw->BigPde0[p1].Cpu;
                    u64 leafPte = pde0[p0 * 2U + 0U];
                    if ((leafPte & 1ULL) != 0ULL) {
                        /* Preserve existing 2 MiB leaf entries if installed concurrently. */
                        GclFillSplitPt((u64 *)newPt.Cpu, leafPte);
                        KeMemoryBarrier();
                    }
                    Hw->BigPts[p1][p0] = newPt;
                    pde0[p0 * 2U + 1U] = GclMakePdeSys(newPt.Pa);
                    KeMemoryBarrier();
                    pde0[p0 * 2U + 0U] = 0ULL;
                    newPt.Handle = NULL;
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
                if (newPt.Handle) GclFreeDma(&newPt);
            }
        }
        }
        if (nFreePts > 0U) {
            GclHwWaitPending(Hw);
            ExAcquireFastMutex(&Hw->SubmitLock);
            KeMemoryBarrier();
            GclTlbInvalidate(Hw);
            ExReleaseFastMutex(&Hw->SubmitLock);
            for (fi = 0U; fi < nFreePts; fi++) GclFreeDma(&freePts[fi]);
        }
        if (!NT_SUCCESS(prepStatus)) return prepStatus;
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < PageCount; ) {
        ULONGLONG slot = startPage + i;
        ULONGLONG pta = slot / 512ULL;
        ULONG p1 = (ULONG)(pta / 256ULL);
        ULONG p0 = (ULONG)(pta % 256ULL);
        ULONGLONG pa = PhysBase + (ULONGLONG)i * GCL_PG;
        if ((slot & 511ULL) == 0ULL && (PageCount - i) >= 512U &&
            (pa & 0x1FFFFFULL) == 0ULL && !Hw->BigPts[p1][p0].Cpu) {
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] = GclMakePteVid(pa);
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = 0ULL;
            i += 512U;
        } else {
            if (Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
                ((u64 *)Hw->BigPts[p1][p0].Cpu)[(ULONG)(slot % 512ULL)] = GclMakePteVid(pa);
            }
            i++;
        }
    }
    Hw->LastWindow = 0xFFFFFFFFU;
    Hw->DataDirty = TRUE;
    Hw->TlbDirty = TRUE;
    GclPublishUmState(Hw);
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);
    return STATUS_SUCCESS;
}

/* Hardware Copy Engine (NVC7B5 / GRCE subchannel 4) direct 1-byte granular DMA.
 * Zero SM occupancy, full PCIe Gen4 line rate, automatic fallback if CE unavailable. */
static NTSTATUS GclWaitCe2TagLocked(_Inout_ GCL_HW_CTX *Hw, _In_ u32 WaitTag)
{
    volatile u32 *ce2Sem;
    u64 qpcFreq = Hw->QpcFreq ? (u64)Hw->QpcFreq : 10000000ULL;
    u64 deadline = 0ULL;
    u32 spins = 0U;
    if (!WaitTag || !Hw->KernelSemBuf.Cpu) return STATUS_SUCCESS;
    ce2Sem = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380);
    while ((INT32)(*ce2Sem - WaitTag) < 0) {
        if ((++spins & 511U) == 0U) {
            u64 now = (u64)KeQueryPerformanceCounter(NULL).QuadPart;
            if (!deadline) deadline = now + (qpcFreq * 3ULL);
            else if (now >= deadline) {
                Hw->PendingRc = -110;
                return STATUS_IO_TIMEOUT;
            }
            KeStallExecutionProcessor(1U);
        } else {
            YieldProcessor();
        }
    }
    return STATUS_SUCCESS;
}

static NTSTATUS GclHwCeCopyEx(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SrcVa,
    _In_ ULONGLONG DstVa,
    _In_ ULONGLONG Bytes,
    _In_ BOOLEAN Async,
    _Out_opt_ ULONG *OutTag)
{
    BOOLEAN useCe2 = (Hw->Ce2Ready && !Hw->Ce2Disabled && Hw->Ce2RingBuf.Cpu != NULL && Hw->Ce2UserdPa != 0ULL);
    volatile u32 *sem = useCe2 ? (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380) : (volatile u32 *)Hw->KernelSemBuf.Cpu;
    u64 *ring = useCe2 ? (u64 *)Hw->Ce2RingBuf.Cpu : (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
    ULONG ceSlot = 0U;
    u32 *push = (u32 *)(Hw->KernelPushBuf.Cpu + 2U * GCL_PG);
    u64 vaPush = GCL_CTRL_VA_BASE + 210ULL * GCL_PG;
    u64 vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + (useCe2 ? 0x380ULL : 0ULL);
    u64 paUserd = useCe2 ? Hw->Ce2UserdPa : Hw->ApAddr[1];
    u32 selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    u32 offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    u32 rl = useCe2 ? Hw->Ce2Runlist : Hw->Runlist;
    u64 done = 0ULL;
    NTSTATUS st = STATUS_SUCCESS;

    if (!Hw->HwReady || (!useCe2 && (!Hw->CeReady || Hw->CeDisabled)) || !SrcVa || !DstVa || !Bytes) {
        return STATUS_NOT_SUPPORTED;
    }
    if (OutTag) *OutTag = 0U;
    ExAcquireFastMutex(&Hw->SubmitLock);
    GclSyncFromUmState(Hw);
    if (!Async && (Hw->PendingTag || Hw->Ce2PendingTag)) {
        st = GclWaitPendingLocked(Hw);
        if (!NT_SUCCESS(st)) {
            ExReleaseFastMutex(&Hw->SubmitLock);
            return st;
        }
    }

    if (Async && Bytes > (64ULL * 1024ULL * 1024ULL)) Async = FALSE;
    while (done < Bytes) {
        ULONG nw = 0U;
        u32 tag;
        u32 nextPut;
        if (Async) {
            if (useCe2) {
                ceSlot = Hw->Ce2RingIdx & 255U;
                Hw->Ce2RingIdx = (ceSlot + 1U) & 255U;
                if (Hw->Ce2RingTag[ceSlot]) {
                    st = GclWaitCe2TagLocked(Hw, Hw->Ce2RingTag[ceSlot]);
                    if (!NT_SUCCESS(st)) { ExReleaseFastMutex(&Hw->SubmitLock); return st; }
                }
            } else {
                ceSlot = Hw->CeRingIdx & 255U;
                Hw->CeRingIdx = (ceSlot + 1U) & 255U;
                if (Hw->CeRingTag[ceSlot]) {
                    st = GclWaitTagLocked(Hw, Hw->CeRingTag[ceSlot]);
                    if (!NT_SUCCESS(st)) { ExReleaseFastMutex(&Hw->SubmitLock); return st; }
                }
            }
            push = (u32 *)(Hw->KernelPushBuf.Cpu + 2U * GCL_PG + (SIZE_T)ceSlot * 256U);
            vaPush = GCL_CTRL_VA_BASE + 210ULL * GCL_PG + (u64)ceSlot * 256ULL;
        } else {
            push = (u32 *)(Hw->KernelPushBuf.Cpu + 18U * GCL_PG);
            vaPush = GCL_CTRL_VA_BASE + 226ULL * GCL_PG;
        }
        if (useCe2) {
            tag = ++Hw->Ce2NextTag;
            nextPut = Hw->Ce2Put;
            if (!tag) {
                if (Hw->Ce2PendingTag) {
                    st = GclWaitCe2TagLocked(Hw, Hw->Ce2PendingTag);
                    if (!NT_SUCCESS(st)) {
                        Hw->Ce2Disabled = TRUE;
                        Hw->Ce2Ready = FALSE;
                        GclPublishUmState(Hw);
                        ExReleaseFastMutex(&Hw->SubmitLock);
                        return st;
                    }
                    Hw->Ce2PendingTag = 0U;
                }
                Hw->Ce2SyncedOnGrTag = 0U;
                tag = ++Hw->Ce2NextTag;
                *sem = 0U;
                if (Hw->KernelSemBuf.Cpu) {
                    volatile u32 *umState = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x100);
                    umState[17] = 0U;
                    umState[18] = 0U;
                    KeMemoryBarrier();
                }
            }
        } else {
            tag = ++Hw->NextTag;
            nextPut = Hw->Put;
            if (!tag) { tag = ++Hw->NextTag; *sem = 0U; }
        }

        push[nw++] = (1U << 29) | (1U << 16) | (4U << 13) | (0x000U >> 2);
        push[nw++] = Hw->CopyClass ? Hw->CopyClass : 0xc7b5U;

        {
            ULONG maxWords = Async ? 64U : 1020U;
            while (done < Bytes && nw + 16U < maxWords) {
            u64 rem = Bytes - done;
            u32 chunk = (rem > (64ULL << 20)) ? (64U << 20) : (u32)rem;
            u64 sVa = SrcVa + done;
            u64 dVa = DstVa + done;
            push[nw++] = (1U << 29) | (4U << 16) | (4U << 13) | (0x400U >> 2);
            push[nw++] = (u32)(sVa >> 32);
            push[nw++] = (u32)sVa;
            push[nw++] = (u32)(dVa >> 32);
            push[nw++] = (u32)dVa;
            push[nw++] = (1U << 29) | (1U << 16) | (4U << 13) | (0x418U >> 2);
            push[nw++] = chunk;
            push[nw++] = (1U << 29) | (1U << 16) | (4U << 13) | (0x300U >> 2);
            push[nw++] = 2U | 4U | (1U << 7) | (1U << 8);
            done += (u64)chunk;
        }
        }

        push[nw++] = (1U << 29) | (3U << 16) | (4U << 13) | (0x240U >> 2);
        push[nw++] = (u32)(vaSem >> 32);
        push[nw++] = (u32)vaSem;
        push[nw++] = tag;
        push[nw++] = (1U << 29) | (1U << 16) | (4U << 13) | (0x300U >> 2);
        push[nw++] = 4U | 8U;
        if (Async && !useCe2) {
            push[nw++] = (1U << 29) | (1U << 16) | (0U << 13) | (0x78U >> 2);
            push[nw++] = 1U;
        }

        ring[nextPut] = vaPush | ((u64)nw << 42);
        nextPut = (nextPut + 1U) % 512U;

        if (tag == 1U) *sem = 0U;
        if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
        KeMemoryBarrier();
        if (Hw->LastWindow != selUserd) {
            MmioW32(Hw, GCL_WINDOW, selUserd);
            if (MmioR32(Hw, GCL_WINDOW) != selUserd) {
                if (useCe2) Hw->Ce2Disabled = TRUE; else Hw->CeDisabled = TRUE;
                GclPublishUmState(Hw);
                ExReleaseFastMutex(&Hw->SubmitLock);
                return STATUS_DEVICE_HARDWARE_ERROR;
            }
            Hw->LastWindow = selUserd;
        }
        if (useCe2 && (Hw->Ce2Doorbell & 0x80000000U) == 0U) {
            /* One-time hardware doorbell & USERD slot calibration on first Ce2 kick */
            u32 toks[6];
            u32 uoffs[2] = { 0U, 512U };
            u32 ui, ti, found = 0U;
            u32 prevPut = Hw->Ce2Put;
            toks[0] = (rl << 16) | 1U;
            toks[1] = (rl << 16) | (Hw->Ce2Chid & 0xffffU);
            toks[2] = (rl << 16) | 0U;
            toks[3] = (rl << 16) | 2U;
            toks[4] = (Hw->Ce2Chid & 0xffffU);
            toks[5] = 1U;
            GclTlbInvalidate(Hw);
            for (ui = 0U; ui < 2U && !found; ui++) {
                u32 uo = uoffs[ui];
                MmioW32(Hw, offUserd + uo + GCL_GP_PUT, nextPut);
                (void)MmioR32(Hw, offUserd + uo + GCL_GP_PUT);
                _ReadWriteBarrier();
                for (ti = 0U; ti < 6U && !found; ti++) {
                    u32 sp;
                    MmioW32(Hw, GCL_DOORBELL, toks[ti]);
                    for (sp = 0U; sp < 4000U; sp++) {
                        if ((INT32)(*sem - tag) >= 0) {
                            Hw->Ce2UserdPa += (u64)uo;
                            Hw->Ce2Doorbell = 0x80000000U | toks[ti];
                            found = 1U;
                            break;
                        }
                        KeStallExecutionProcessor(5U);
                    }
                }
                if (!found) {
                    MmioW32(Hw, offUserd + uo + GCL_GP_PUT, prevPut);
                }
            }
            if (!found) {
                Hw->Ce2Disabled = TRUE;
                Hw->Ce2Ready = FALSE;
                GclPublishUmState(Hw);
                ExReleaseFastMutex(&Hw->SubmitLock);
                return GclHwCeCopyEx(Hw, SrcVa, DstVa, Bytes, Async, OutTag);
            }
        } else {
            MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
            _ReadWriteBarrier();
            MmioW32(Hw, GCL_DOORBELL, useCe2 ? (Hw->Ce2Doorbell & 0x7FFFFFFFU) : (rl << 16));
        }
        if (useCe2) Hw->Ce2Put = nextPut; else Hw->Put = nextPut;

        if (Async) {
            if (useCe2) Hw->Ce2RingTag[ceSlot] = tag; else Hw->CeRingTag[ceSlot] = tag;
        }
        if (Async && done >= Bytes) {
            if (useCe2) {
                Hw->Ce2PendingTag = tag;
                Hw->PushInit = FALSE;
            } else {
                Hw->PendingTag = tag;
                Hw->BankTag[0] = tag;
                Hw->BankTag[1] = tag;
            }
            Hw->DataDirty = TRUE;
            if (OutTag) *OutTag = tag;
            GclPublishUmState(Hw);
            ExReleaseFastMutex(&Hw->SubmitLock);
            return STATUS_SUCCESS;
        }
        st = useCe2 ? GclWaitCe2TagLocked(Hw, tag) : GclWaitTagLocked(Hw, tag);
        if (!NT_SUCCESS(st)) {
            if (useCe2) {
                u32 gpGet = MmioR32(Hw, offUserd + GCL_GP_GET);
                u32 gpPut = MmioR32(Hw, offUserd + GCL_GP_PUT);
                Hw->VmWords[45] = 0xDEAD0000U | ((gpPut & 0xffU) << 8) | (gpGet & 0xffU);
                Hw->Ce2Disabled = TRUE;
                Hw->Ce2Ready = FALSE;
            } else {
                Hw->CeDisabled = TRUE;
                Hw->CeReady = FALSE;
            }
            GclPublishUmState(Hw);
            ExReleaseFastMutex(&Hw->SubmitLock);
            return st;
        }
        if (Async) {
            if (useCe2) Hw->Ce2RingTag[ceSlot] = 0U; else Hw->CeRingTag[ceSlot] = 0U;
        }
        if (useCe2 && Hw->Ce2PendingTag && (INT32)(tag - Hw->Ce2PendingTag) >= 0) {
            Hw->Ce2SyncedOnGrTag = tag;
            Hw->Ce2PendingTag = 0U;
        }
    }
    Hw->DataDirty = TRUE;
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);
    return STATUS_SUCCESS;
}
static NTSTATUS GclHwCeCopy(_Inout_ GCL_HW_CTX *Hw, _In_ ULONGLONG SrcVa, _In_ ULONGLONG DstVa, _In_ ULONGLONG Bytes)
{
    return GclHwCeCopyEx(Hw, SrcVa, DstVa, Bytes, FALSE, NULL);
}

NTSTATUS GclHwCeCopyAsync(_Inout_ GCL_HW_CTX *Hw, _In_ ULONGLONG SrcVa, _In_ ULONGLONG DstVa, _In_ ULONGLONG Bytes, _Out_opt_ ULONG *OutTag)
{
    return GclHwCeCopyEx(Hw, SrcVa, DstVa, Bytes, TRUE, OutTag);
}

NTSTATUS GclHwCopyVram(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONGLONG Offset,
    _In_ PVOID UserBuf,
    _In_ ULONGLONG Bytes,
    _In_ BOOLEAN IsWrite)
{
    ULONGLONG done = 0;
    NTSTATUS st = STATUS_SUCCESS;
    /* Alternate across a circular 32 MiB staging ring (PT[1..16]) so consecutive chunks never
     * share a GPU VA until wraparound, eliminating ~13x redundant GPU MMU TLB flushes. */
    const ULONG totalPages = GCL_STAGING_PT_COUNT * 512U;
    const ULONGLONG halfPages = totalPages / 2U;
    const ULONGLONG maxChunk = (halfPages - 1ULL) * GCL_PG;

    if (!Hw->HwReady || !Hw->StagingVa || !UserBuf || !Bytes) {
        return STATUS_INVALID_PARAMETER;
    }
    st = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(st)) return st;

    /* Fast zero-MDL / zero-TLB-invalidate path for small copies (<= 64 KiB) via permanently mapped
     * PDE0[19] (GCL_CODE_ARENA_STAGE_VA -> Hw->CodeArenaBuf[0]). Eliminates ~1 ms MDL + double-TLB stall! */
    if (Bytes <= (64ULL * 1024ULL) && Hw->CodeArenaVidPa && Hw->CodeArenaBuf[0].Cpu && Hw->CodeArenaStagePt.Cpu) {
        BOOLEAN useCe = (Hw->CeReady && !Hw->CeDisabled);
        ULONGLONG copyLen = useCe ? Bytes : (Bytes & ~15ULL);
        if (copyLen == 0ULL) return STATUS_INVALID_PARAMETER;
        {
            ULONGLONG srcVa = IsWrite ? GCL_CODE_ARENA_STAGE_VA : (GpuVa + Offset);
            ULONGLONG dstVa = IsWrite ? (GpuVa + Offset) : GCL_CODE_ARENA_STAGE_VA;
            if (IsWrite) {
                __try {
                    ProbeForRead(UserBuf, (SIZE_T)copyLen, 1);
                    RtlCopyMemory(Hw->CodeArenaBuf[0].Cpu, UserBuf, (SIZE_T)copyLen);
                } __except (EXCEPTION_EXECUTE_HANDLER) {
                    return STATUS_ACCESS_VIOLATION;
                }
                KeMemoryBarrier();
            }
            if (useCe) {
                st = GclHwCeCopy(Hw, srcVa, dstVa, copyLen);
                if (!NT_SUCCESS(st)) {
                    /* Automatic fallback to SM copy kernel if CE failed */
                    useCe = FALSE;
                    copyLen = Bytes & ~15ULL;
                    if (copyLen == 0ULL) return st;
                }
            }
            if (!useCe) {
                GCL6_LAUNCH_EX copyEx;
                ULONGLONG nVec = copyLen / 16ULL;
                ULONG blocks = (ULONG)((nVec + 255ULL) / 256ULL);
                UINT32 n32 = (UINT32)nVec;
                if (blocks == 0U) blocks = 1U;
                if (blocks > 4096U) blocks = 4096U;
                RtlZeroMemory(&copyEx, sizeof(copyEx));
                copyEx.magic = GCL6_MAGIC;
                copyEx.grid[0] = blocks; copyEx.grid[1] = 1U; copyEx.grid[2] = 1U;
                copyEx.block[0] = 256U; copyEx.block[1] = 1U; copyEx.block[2] = 1U;
                copyEx.regs = GCL_COPY_U4_REGS;
                copyEx.param_bytes = 20U;
                RtlCopyMemory(copyEx.params + 0, &srcVa, 8);
                RtlCopyMemory(copyEx.params + 8, &dstVa, 8);
                RtlCopyMemory(copyEx.params + 16, &n32, 4);
                if (IsWrite) Hw->DataDirty = TRUE;
                KeMemoryBarrier();
                st = GclLaunchCopyKernel(Hw, &copyEx);
                if (!NT_SUCCESS(st)) return st;
            }
            if (!IsWrite) {
                KeMemoryBarrier();
                __try {
                    ProbeForWrite(UserBuf, (SIZE_T)copyLen, 1);
                    RtlCopyMemory(UserBuf, Hw->CodeArenaBuf[0].Cpu, (SIZE_T)copyLen);
                } __except (EXCEPTION_EXECUTE_HANDLER) {
                    return STATUS_ACCESS_VIOLATION;
                }
            } else {
                Hw->DataDirty = TRUE;
                GclPublishUmState(Hw);
            }
            return STATUS_SUCCESS;
        }
    }

    /* Double-buffered pipelined MDL -> PT[1..16] -> Async Ce2 DMA staging!
     * Overlaps OS MmProbeAndLockPages/MmUnlockPages + PTE mapping of chunk k+1
     * directly behind PCIe Gen4 DMA of chunk k using alternating 16 MiB ring halves. */
    {
        BOOLEAN useCePipe = (Hw->Ce2Ready && !Hw->Ce2Disabled && Hw->Ce2RingBuf.Cpu != NULL && Hw->Ce2UserdPa != 0ULL && Bytes > maxChunk);
        PMDL prevMdl = NULL;
        ULONG prevTag = 0U;
        ULONGLONG halfIdx = 0ULL;
        const ULONGLONG pipeChunk = (Bytes >= (16ULL * 1024ULL * 1024ULL) && useCePipe) ? (8ULL * 1024ULL * 1024ULL) : maxChunk;
        (void)pipeChunk;

        while (done < Bytes) {
            ULONGLONG rem = Bytes - done;
            const ULONGLONG effMax = useCePipe ? (8ULL * 1024ULL * 1024ULL) : maxChunk; ULONGLONG chunk = (rem > effMax) ? effMax : rem;
            BOOLEAN useCe = (Hw->CeReady && !Hw->CeDisabled);
            ULONGLONG xferBytes = useCe ? chunk : (chunk & ~15ULL);
            PUCHAR uptr = (PUCHAR)UserBuf + done;
            ULONG pageOff = (ULONG)((ULONG_PTR)uptr & (GCL_PG - 1ULL));
            ULONG nPages = (ULONG)((pageOff + xferBytes + GCL_PG - 1ULL) / GCL_PG);
            PMDL mdl = NULL;
            BOOLEAN locked = FALSE;

            if (xferBytes == 0 || nPages > halfPages) {
                st = STATUS_INVALID_PARAMETER;
                break;
            }

            mdl = IoAllocateMdl(uptr, (ULONG)xferBytes, FALSE, FALSE, NULL);
            if (!mdl) { st = STATUS_INSUFFICIENT_RESOURCES; break; }

            __try {
                MmProbeAndLockPages(mdl, UserMode, IsWrite ? IoReadAccess : IoWriteAccess);
                locked = TRUE;
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                IoFreeMdl(mdl);
                st = STATUS_ACCESS_VIOLATION;
                break;
            }

            {
                PPFN_NUMBER pfns = MmGetMdlPfnArray(mdl);
                ULONG i;
                ULONGLONG baseSlot;
                ULONGLONG hostVa;
                ULONGLONG srcVa;
                ULONGLONG dstVa;

                ExAcquireFastMutex(&Hw->SubmitLock);
                if (useCePipe) {
                    /* Alternate strictly between lower half (0..halfPages) and upper half (halfPages..totalPages)
                     * so chunk k+1 never aliases chunk k's in-flight GPU VA. */
                    baseSlot = (halfIdx & 1ULL) * halfPages;
                    halfIdx++;
                } else {
                    if (Hw->StagingCursor + nPages > totalPages) {
                        Hw->StagingCursor = 0U;
                    }
                    baseSlot = Hw->StagingCursor;
                    Hw->StagingCursor += nPages;
                }
                for (i = 0; i < nPages; i++) {
                    ULONG slot = (ULONG)baseSlot + i;
                    ULONG ptIdx = GCL_STAGING_PT_START + (slot / 512U);
                    ((u64 *)Hw->UserPts[ptIdx].Cpu)[slot % 512U] = GclMakePteSys((u64)pfns[i] << 12);
                }
                Hw->DataDirty = TRUE;
                GclTlbInvalidate(Hw);
                Hw->TlbDirty = FALSE;
                GclPublishUmState(Hw);
                KeMemoryBarrier();
                ExReleaseFastMutex(&Hw->SubmitLock);

                hostVa = GCL_STAGING_VA_BASE + baseSlot * GCL_PG + (ULONGLONG)pageOff;
                srcVa = IsWrite ? hostVa : (GpuVa + Offset + done);
                dstVa = IsWrite ? (GpuVa + Offset + done) : hostVa;

                if (prevMdl && prevTag && (useCePipe && useCe)) {
                    /*Wait for previous chunk ONLY after we already locked & mapped the next chunk!*/
                    ExAcquireFastMutex(&Hw->SubmitLock);
                    st = GclWaitCe2TagLocked(Hw, prevTag);
                    if (NT_SUCCESS(st) && Hw->Ce2PendingTag && (INT32)(prevTag - Hw->Ce2PendingTag) >= 0) {
                        Hw->Ce2SyncedOnGrTag = prevTag;
                        Hw->Ce2PendingTag = 0U;
                    }
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    MmUnlockPages(prevMdl);
                    IoFreeMdl(prevMdl);
                    prevMdl = NULL;
                    prevTag = 0U;
                    if (!NT_SUCCESS(st)) {
                        MmUnlockPages(mdl);
                        IoFreeMdl(mdl);
                        break;
                    }
                } else if (prevMdl && prevTag) {
                    ExAcquireFastMutex(&Hw->SubmitLock);
                    (void)GclWaitCe2TagLocked(Hw, prevTag);
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    MmUnlockPages(prevMdl);
                    IoFreeMdl(prevMdl);
                    prevMdl = NULL;
                    prevTag = 0U;
                }
                if (useCePipe && useCe) {
                    {
                        ULONG curTag = 0U;
                        st = GclHwCeCopyEx(Hw, srcVa, dstVa, xferBytes, TRUE, &curTag);
                        if (NT_SUCCESS(st) && curTag != 0U) {
                            prevMdl = mdl;
                            prevTag = curTag;
                            done += xferBytes;
                            continue;
                        }
                        /* Fallback to synchronous CE if async kick failed */
                        useCePipe = FALSE;
                    }
                }

                if (useCe) {
                    st = GclHwCeCopy(Hw, srcVa, dstVa, xferBytes);
                    if (!NT_SUCCESS(st)) {
                        useCe = FALSE;
                        xferBytes = chunk & ~15ULL;
                    }
                }
                if (!useCe) {
                    GCL6_LAUNCH_EX copyEx;
                    ULONGLONG nVec = xferBytes / 16ULL;
                    ULONG blocks = (ULONG)((nVec + 255ULL) / 256ULL);
                    UINT32 n32 = (UINT32)nVec;
                    if (xferBytes == 0ULL) {
                        st = STATUS_INVALID_PARAMETER;
                    } else {
                        if (blocks > 656U) blocks = 656U;
                        if (blocks == 0U) blocks = 1U;
                        RtlZeroMemory(&copyEx, sizeof(copyEx));
                        copyEx.magic = GCL6_MAGIC;
                        copyEx.grid[0] = blocks; copyEx.grid[1] = 1U; copyEx.grid[2] = 1U;
                        copyEx.block[0] = 256U; copyEx.block[1] = 1U; copyEx.block[2] = 1U;
                        copyEx.regs = GCL_COPY_U4_REGS;
                        copyEx.param_bytes = 20U;
                        RtlCopyMemory(copyEx.params + 0, &srcVa, 8);
                        RtlCopyMemory(copyEx.params + 8, &dstVa, 8);
                        RtlCopyMemory(copyEx.params + 16, &n32, 4);
                        st = GclLaunchCopyKernel(Hw, &copyEx);
                    }
                }
            }

            if (locked) MmUnlockPages(mdl);
            IoFreeMdl(mdl);
            if (!NT_SUCCESS(st)) break;
            done += xferBytes;
        }

        /* Guaranteed drain + unlock for last in-flight pipelined chunk (even on error path!) */
        if (prevMdl) {
            NTSTATUS wst = STATUS_SUCCESS;
            if (prevTag) {
                ExAcquireFastMutex(&Hw->SubmitLock);
                wst = GclWaitCe2TagLocked(Hw, prevTag);
                if (NT_SUCCESS(wst) && Hw->Ce2PendingTag && (INT32)(prevTag - Hw->Ce2PendingTag) >= 0) {
                    Hw->Ce2SyncedOnGrTag = prevTag;
                    Hw->Ce2PendingTag = 0U;
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
            }
            MmUnlockPages(prevMdl);
            IoFreeMdl(prevMdl);
            if (NT_SUCCESS(st) && !NT_SUCCESS(wst)) st = wst;
        }
        if (!NT_SUCCESS(st)) return st;
    }
    if (IsWrite) {
        Hw->DataDirty = TRUE;
        GclPublishUmState(Hw);
    }
    return STATUS_SUCCESS;
}

NTSTATUS GclHwUnmapPages(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount)
{
    ULONG startPage, endPage, i;
    BOOLEAN merged = FALSE;
    NTSTATUS wst;

    if (!PageCount || GpuVa < GCL_USER_VA_BASE) return STATUS_SUCCESS;
    startPage = (ULONG)((GpuVa - GCL_USER_VA_BASE) / GCL_PG);
    if (startPage < GCL_USER_POOL_START_PAGE || startPage + PageCount > GCL_MAX_USER_PAGES) return STATUS_INVALID_PARAMETER;
    endPage = startPage + PageCount;

    wst = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(wst)) return wst;
    ExAcquireFastMutex(&Hw->SubmitLock);
    if (!Hw->HwReady) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_DEVICE_NOT_READY;
    }

    /* Clear PTEs so stale DMA cannot hit freed memory */
    for (i = 0; i < PageCount; i++) {
        ULONG slot = startPage + i;
        ULONG ptIdx = slot / 512U;
        if (Hw->UserPts[ptIdx].Cpu) {
            ((u64 *)Hw->UserPts[ptIdx].Cpu)[slot % 512U] = 0ULL;
        }
    }
    if (Hw->TotalMappedPages >= PageCount) Hw->TotalMappedPages -= PageCount;
    Hw->LastWindow = 0xFFFFFFFFU;
    Hw->DataDirty = TRUE;
    Hw->TlbDirty = TRUE;
    GclPublishUmState(Hw);
    {
        LARGE_INTEGER fq;
        KeQueryPerformanceCounter(&fq);
        Hw->QpcFreq = fq.QuadPart ? fq.QuadPart : 10000000LL;
    }
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);

    /* Insert back into free-list with neighbor coalescing */
    for (i = 0; i < GCL_MAX_VA_SPANS; i++) {
        if (!Hw->FreeSpans[i].Used) continue;
        if (Hw->FreeSpans[i].Start + Hw->FreeSpans[i].Count == startPage) {
            Hw->FreeSpans[i].Count += PageCount;
            startPage = Hw->FreeSpans[i].Start;
            endPage = startPage + Hw->FreeSpans[i].Count;
            merged = TRUE;
            break;
        } else if (endPage == Hw->FreeSpans[i].Start) {
            Hw->FreeSpans[i].Start = startPage;
            Hw->FreeSpans[i].Count += PageCount;
            endPage = startPage + Hw->FreeSpans[i].Count;
            merged = TRUE;
            break;
        }
    }
    if (!merged) {
        for (i = 0; i < GCL_MAX_VA_SPANS; i++) {
            if (!Hw->FreeSpans[i].Used) {
                Hw->FreeSpans[i].Start = startPage;
                Hw->FreeSpans[i].Count = PageCount;
                Hw->FreeSpans[i].Used = TRUE;
                break;
            }
        }
    }
    ExReleaseFastMutex(&Hw->SubmitLock);
    return STATUS_SUCCESS;
}

ULONGLONG GclHwQueryFreeVram(_Inout_ GCL_HW_CTX *Hw)
{
    ULONGLONG pages = 0;
    ULONG i;
    if (!Hw->VramReady) return 0ULL;
    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < GCL_MAX_VRAM_SPANS; i++) {
        if (Hw->VramSpans[i].Used) pages += Hw->VramSpans[i].CountPages;
    }
    ExReleaseFastMutex(&Hw->SubmitLock);
    return pages * GCL_PG;
}

NTSTATUS GclHwEnsureCopyCode(_Inout_ GCL_HW_CTX *Hw)
{
    GCL6_LAUNCH_EX copyEx;
    ULONGLONG srcVa = GCL_CODE_ARENA_STAGE_VA;
    ULONGLONG dstVa = GCL_COPY_EXT_VA;
    ULONG aligned = (GCL_COPY_U4_BYTES + 255U) & ~255U;
    UINT32 nVec = (UINT32)(aligned / 16U);
    NTSTATUS st;
    if (Hw->CopyCodeReady) return STATUS_SUCCESS;
    if (!Hw->CodeArenaVidPa || !Hw->CodeArenaBuf[0].Cpu || !Hw->CodeArenaStagePt.Cpu || aligned > 65536U) {
        return STATUS_NOT_SUPPORTED;
    }
    RtlZeroMemory(Hw->CodeArenaBuf[0].Cpu, aligned);
    RtlCopyMemory(Hw->CodeArenaBuf[0].Cpu, g_GclCopyU4Sass, GCL_COPY_U4_BYTES);
    KeMemoryBarrier();
    RtlZeroMemory(&copyEx, sizeof(copyEx));
    copyEx.magic = GCL6_MAGIC;
    copyEx.grid[0] = (ULONG)((nVec + 255U) / 256U);
    if (!copyEx.grid[0]) copyEx.grid[0] = 1U;
    copyEx.grid[1] = 1U; copyEx.grid[2] = 1U;
    copyEx.block[0] = 256U; copyEx.block[1] = 1U; copyEx.block[2] = 1U;
    copyEx.regs = GCL_COPY_U4_REGS;
    copyEx.param_bytes = 20U;
    RtlCopyMemory(copyEx.params + 0, &srcVa, 8);
    RtlCopyMemory(copyEx.params + 8, &dstVa, 8);
    RtlCopyMemory(copyEx.params + 16, &nVec, 4);
    st = GclHwSubmitBatch(Hw, &copyEx, 1U, g_GclCopyU4Sass, GCL_COPY_U4_BYTES, NULL, 0U);
    if (NT_SUCCESS(st)) {
        ULONG aligned2 = (GCL_COPY2D_BYTES + 255U) & ~255U;
        UINT32 nVec2 = (UINT32)(aligned2 / 16U);
        ULONGLONG dst2 = GCL_COPY2D_EXT_VA;
        if (aligned2 <= 32768U) {
            RtlZeroMemory(Hw->CodeArenaBuf[0].Cpu, aligned2);
            RtlCopyMemory(Hw->CodeArenaBuf[0].Cpu, g_GclCopy2DSass, GCL_COPY2D_BYTES);
            KeMemoryBarrier();
            copyEx.grid[0] = (ULONG)((nVec2 + 255U) / 256U);
            if (!copyEx.grid[0]) copyEx.grid[0] = 1U;
            RtlCopyMemory(copyEx.params + 0, &srcVa, 8);
            RtlCopyMemory(copyEx.params + 8, &dst2, 8);
            RtlCopyMemory(copyEx.params + 16, &nVec2, 4);
            st = GclHwSubmitBatch(Hw, &copyEx, 1U, g_GclCopyU4Sass, GCL_COPY_U4_BYTES, NULL, 0U);
        } else {
            st = STATUS_NOT_SUPPORTED;
        }
    }
    if (NT_SUCCESS(st)) {
        Hw->CopyCodeReady = TRUE;
        Hw->DataDirty = TRUE;
    }
    return st;
}

ULONG GclHwCopyRegs(VOID) { return GCL_COPY_U4_REGS; }
ULONG GclHwCopy2DRegs(VOID) { return GCL_COPY2D_REGS; }

static NTSTATUS GclLaunchCopyKernel(_Inout_ GCL_HW_CTX *Hw, _In_ const GCL6_LAUNCH_EX *CopyEx)
{
    if (Hw->CodeArenaVidPa && NT_SUCCESS(GclHwEnsureCopyCode(Hw))) {
        GCL_BATCH_META m;
        RtlZeroMemory(&m, sizeof(m));
        m.CodeVa = GCL_COPY_EXT_VA;
        return GclHwSubmitBatchMeta(Hw, CopyEx, &m, 1U);
    }
    return GclHwSubmitBatch(Hw, CopyEx, 1U, g_GclCopyU4Sass, GCL_COPY_U4_BYTES, NULL, 0U);
}

NTSTATUS GclHwCeCopyBatch(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(Count) const GCL6_D2D_ITEM *Items,
    _In_ ULONG Count)
{
    BOOLEAN useCe2 = (Hw->Ce2Ready && !Hw->Ce2Disabled && Hw->Ce2RingBuf.Cpu != NULL && Hw->Ce2UserdPa != 0ULL);
    volatile u32 *sem;
    u64 *ring;
    u32 *push;
    u64 vaPush, vaSem, paUserd;
    u32 selUserd, offUserd, rl;
    ULONG idx = 0U;
    NTSTATUS st = STATUS_SUCCESS;

    if (!Hw->HwReady || (!useCe2 && (!Hw->CeReady || Hw->CeDisabled)) || !Items || !Count) {
        return STATUS_NOT_SUPPORTED;
    }
    sem = useCe2 ? (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380) : (volatile u32 *)Hw->KernelSemBuf.Cpu;
    ring = useCe2 ? (u64 *)Hw->Ce2RingBuf.Cpu : (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
    push = (u32 *)(Hw->KernelPushBuf.Cpu + 18U * GCL_PG);
    vaPush = GCL_CTRL_VA_BASE + 226ULL * GCL_PG;
    vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + (useCe2 ? 0x380ULL : 0ULL);
    paUserd = useCe2 ? Hw->Ce2UserdPa : Hw->ApAddr[1];
    selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    rl = useCe2 ? Hw->Ce2Runlist : Hw->Runlist;

    ExAcquireFastMutex(&Hw->SubmitLock);
    GclSyncFromUmState(Hw);
    if (Hw->PendingTag || Hw->Ce2PendingTag) {
        st = GclWaitPendingLocked(Hw);
        if (!NT_SUCCESS(st)) {
            ExReleaseFastMutex(&Hw->SubmitLock);
            return st;
        }
    }
    if (useCe2 && (Hw->Ce2Doorbell & 0x80000000U) == 0U) {
        while (idx < Count && !(Items[idx].SrcVa && Items[idx].DstVa && Items[idx].Len)) idx++;
        if (idx >= Count) {
            ExReleaseFastMutex(&Hw->SubmitLock);
            return STATUS_SUCCESS;
        }
        ExReleaseFastMutex(&Hw->SubmitLock);
        st = GclHwCeCopy(Hw, Items[idx].SrcVa, Items[idx].DstVa, Items[idx].Len);
        if (!NT_SUCCESS(st)) return st;
        idx++;
        if (idx >= Count) return STATUS_SUCCESS;
        ExAcquireFastMutex(&Hw->SubmitLock);
        GclSyncFromUmState(Hw);
        if (Hw->PendingTag || Hw->Ce2PendingTag) {
            st = GclWaitPendingLocked(Hw);
            if (!NT_SUCCESS(st)) {
                ExReleaseFastMutex(&Hw->SubmitLock);
                return st;
            }
        }
        useCe2 = (Hw->Ce2Ready && !Hw->Ce2Disabled && Hw->Ce2RingBuf.Cpu != NULL && (Hw->Ce2Doorbell & 0x80000000U) != 0U);
        if (!useCe2) {
            ExReleaseFastMutex(&Hw->SubmitLock);
            while (idx < Count) {
                st = GclHwCeCopy(Hw, Items[idx].SrcVa, Items[idx].DstVa, Items[idx].Len);
                if (!NT_SUCCESS(st)) return st;
                idx++;
            }
            return STATUS_SUCCESS;
        }
        paUserd = Hw->Ce2UserdPa;
        selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
        offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    }

    if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
    if (Hw->LastWindow != selUserd) {
        MmioW32(Hw, GCL_WINDOW, selUserd);
        if (MmioR32(Hw, GCL_WINDOW) != selUserd) {
            ExReleaseFastMutex(&Hw->SubmitLock);
            return STATUS_DEVICE_HARDWARE_ERROR;
        }
        Hw->LastWindow = selUserd;
    }

    while (idx < Count) {
        ULONG nw = 0U;
        u32 tag, nextPut;
        if (useCe2) {
            tag = ++Hw->Ce2NextTag;
            nextPut = Hw->Ce2Put;
            if (!tag) {
                if (Hw->Ce2PendingTag) {
                    st = GclWaitCe2TagLocked(Hw, Hw->Ce2PendingTag);
                    if (!NT_SUCCESS(st)) {
                        Hw->Ce2Disabled = TRUE;
                        Hw->Ce2Ready = FALSE;
                        GclPublishUmState(Hw);
                        ExReleaseFastMutex(&Hw->SubmitLock);
                        return st;
                    }
                    Hw->Ce2PendingTag = 0U;
                }
                Hw->Ce2SyncedOnGrTag = 0U;
                tag = ++Hw->Ce2NextTag;
                *sem = 0U;
                if (Hw->KernelSemBuf.Cpu) {
                    volatile u32 *umState = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x100);
                    umState[17] = 0U;
                    umState[18] = 0U;
                    KeMemoryBarrier();
                }
            }
        } else {
            tag = ++Hw->NextTag;
            nextPut = Hw->Put;
            if (!tag) { tag = ++Hw->NextTag; *sem = 0U; }
        }
        push[nw++] = (1U << 29) | (1U << 16) | (4U << 13) | (0x000U >> 2);
        push[nw++] = Hw->CopyClass ? Hw->CopyClass : 0xc7b5U;
        while (idx < Count && nw + 16U < 1020U) {
            u64 sVa = Items[idx].SrcVa;
            u64 dVa = Items[idx].DstVa;
            u32 len = Items[idx].Len;
            if (sVa && dVa && len) {
                push[nw++] = (1U << 29) | (4U << 16) | (4U << 13) | (0x400U >> 2);
                push[nw++] = (u32)(sVa >> 32);
                push[nw++] = (u32)sVa;
                push[nw++] = (u32)(dVa >> 32);
                push[nw++] = (u32)dVa;
                push[nw++] = (1U << 29) | (1U << 16) | (4U << 13) | (0x418U >> 2);
                push[nw++] = len;
                push[nw++] = (1U << 29) | (1U << 16) | (4U << 13) | (0x300U >> 2);
                push[nw++] = 2U | 4U | (1U << 7) | (1U << 8);
            }
            idx++;
        }
        push[nw++] = (1U << 29) | (3U << 16) | (4U << 13) | (0x240U >> 2);
        push[nw++] = (u32)(vaSem >> 32);
        push[nw++] = (u32)vaSem;
        push[nw++] = tag;
        push[nw++] = (1U << 29) | (1U << 16) | (4U << 13) | (0x300U >> 2);
        push[nw++] = 4U | 8U;
        ring[nextPut] = vaPush | ((u64)nw << 42);
        nextPut = (nextPut + 1U) % 512U;
        if (tag == 1U) *sem = 0U;
        KeMemoryBarrier();
        MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
        _ReadWriteBarrier();
        MmioW32(Hw, GCL_DOORBELL, useCe2 ? (Hw->Ce2Doorbell & 0x7FFFFFFFU) : (rl << 16));
        if (useCe2) Hw->Ce2Put = nextPut; else Hw->Put = nextPut;
        st = useCe2 ? GclWaitCe2TagLocked(Hw, tag) : GclWaitTagLocked(Hw, tag);
        if (!NT_SUCCESS(st)) {
            if (useCe2) {
                u32 gpGet = MmioR32(Hw, offUserd + GCL_GP_GET);
                u32 gpPut = MmioR32(Hw, offUserd + GCL_GP_PUT);
                Hw->VmWords[45] = 0xDEAD0000U | ((gpPut & 0xffU) << 8) | (gpGet & 0xffU);
                Hw->Ce2Disabled = TRUE;
                Hw->Ce2Ready = FALSE;
            } else {
                GclCaptureHangDiag(Hw, tag, *sem);
                Hw->CeDisabled = TRUE;
                Hw->CeReady = FALSE;
            }
            GclPublishUmState(Hw);
            break;
        }
        if (useCe2 && Hw->Ce2PendingTag && (INT32)(tag - Hw->Ce2PendingTag) >= 0) {
            Hw->Ce2SyncedOnGrTag = tag;
            Hw->Ce2PendingTag = 0U;
        }
    }
    if (NT_SUCCESS(st)) {
        Hw->DataDirty = TRUE;
        GclPublishUmState(Hw);
    }
    ExReleaseFastMutex(&Hw->SubmitLock);
    return st;
}

NTSTATUS GclHwCeCopy2D(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ const GCL6_D2D_2D *Desc,
    _In_ BOOLEAN Async)
{
    BOOLEAN useCe2 = (Hw->Ce2Ready && !Hw->Ce2Disabled && Hw->Ce2RingBuf.Cpu != NULL && Hw->Ce2UserdPa != 0ULL);
    volatile u32 *sem;
    u64 *ring;
    u32 *push;
    u64 vaPush, vaSem, paUserd;
    u32 selUserd, offUserd, rl, tag, nextPut;
    ULONG nw = 0U, ceSlot = 0U;
    NTSTATUS st = STATUS_SUCCESS;

    GCL6_D2D_2D d;
    if (!Hw->HwReady || (!useCe2 && (!Hw->CeReady || Hw->CeDisabled)) || !Desc ||
        !Desc->SrcVa || !Desc->DstVa || !Desc->WidthInBytes || !Desc->Height ||
        Desc->SrcPitch > 0x7fffffffU || Desc->DstPitch > 0x7fffffffU ||
        Desc->WidthInBytes > Desc->SrcPitch || Desc->WidthInBytes > Desc->DstPitch) {
        return STATUS_INVALID_PARAMETER;
    }
    d = *Desc;
    sem = useCe2 ? (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380) : (volatile u32 *)Hw->KernelSemBuf.Cpu;
    ring = useCe2 ? (u64 *)Hw->Ce2RingBuf.Cpu : (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
    vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + (useCe2 ? 0x380ULL : 0ULL);
    paUserd = useCe2 ? Hw->Ce2UserdPa : Hw->ApAddr[1];
    selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    rl = useCe2 ? Hw->Ce2Runlist : Hw->Runlist;

    ExAcquireFastMutex(&Hw->SubmitLock);
    GclSyncFromUmState(Hw);
    if (useCe2 && (Hw->Ce2Doorbell & 0x80000000U) == 0U) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        st = GclHwCeCopy(Hw, d.SrcVa, d.DstVa, d.WidthInBytes);
        if (!NT_SUCCESS(st)) return st;
        if (d.Height == 1U) return STATUS_SUCCESS;
        d.SrcVa += d.SrcPitch;
        d.DstVa += d.DstPitch;
        d.Height -= 1U;
        useCe2 = (Hw->Ce2Ready && !Hw->Ce2Disabled && Hw->Ce2RingBuf.Cpu != NULL && (Hw->Ce2Doorbell & 0x80000000U) != 0U);
        if (!useCe2 && (!Hw->CeReady || Hw->CeDisabled)) return STATUS_NOT_SUPPORTED;
        sem = useCe2 ? (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380) : (volatile u32 *)Hw->KernelSemBuf.Cpu;
        ring = useCe2 ? (u64 *)Hw->Ce2RingBuf.Cpu : (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
        vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + (useCe2 ? 0x380ULL : 0ULL);
        paUserd = useCe2 ? Hw->Ce2UserdPa : Hw->ApAddr[1];
        selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
        offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
        rl = useCe2 ? Hw->Ce2Runlist : Hw->Runlist;
        ExAcquireFastMutex(&Hw->SubmitLock);
        GclSyncFromUmState(Hw);
    }
    if (Hw->PendingTag) {
        /* If GR0 may still be producing SrcVa, wait for GR0 before CE reads SrcVa */
        st = GclWaitTagLocked(Hw, Hw->PendingTag);
        if (!NT_SUCCESS(st)) { ExReleaseFastMutex(&Hw->SubmitLock); return st; }
        Hw->PendingTag = 0U;
        Hw->BankTag[0] = 0U;
        Hw->BankTag[1] = 0U;
    }
    if (!Async && Hw->Ce2PendingTag) {
        st = GclWaitCe2TagLocked(Hw, Hw->Ce2PendingTag);
        if (!NT_SUCCESS(st)) { ExReleaseFastMutex(&Hw->SubmitLock); return st; }
        Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
        Hw->Ce2PendingTag = 0U;
    }
    if (Async) {
        if (useCe2) {
            ceSlot = Hw->Ce2RingIdx & 255U;
            Hw->Ce2RingIdx = (ceSlot + 1U) & 255U;
            if (Hw->Ce2RingTag[ceSlot]) {
                st = GclWaitCe2TagLocked(Hw, Hw->Ce2RingTag[ceSlot]);
                if (!NT_SUCCESS(st)) { ExReleaseFastMutex(&Hw->SubmitLock); return st; }
            }
        } else {
            ceSlot = Hw->CeRingIdx & 255U;
            Hw->CeRingIdx = (ceSlot + 1U) & 255U;
            if (Hw->CeRingTag[ceSlot]) {
                st = GclWaitTagLocked(Hw, Hw->CeRingTag[ceSlot]);
                if (!NT_SUCCESS(st)) { ExReleaseFastMutex(&Hw->SubmitLock); return st; }
            }
        }
        push = (u32 *)(Hw->KernelPushBuf.Cpu + 2U * GCL_PG + (SIZE_T)ceSlot * 256U);
        vaPush = GCL_CTRL_VA_BASE + 210ULL * GCL_PG + (u64)ceSlot * 256ULL;
    } else {
        push = (u32 *)(Hw->KernelPushBuf.Cpu + 18U * GCL_PG);
        vaPush = GCL_CTRL_VA_BASE + 226ULL * GCL_PG;
    }
    if (useCe2) {
        tag = ++Hw->Ce2NextTag;
        nextPut = Hw->Ce2Put;
        if (!tag) {
            if (Hw->Ce2PendingTag) {
                st = GclWaitCe2TagLocked(Hw, Hw->Ce2PendingTag);
                if (!NT_SUCCESS(st)) {
                    Hw->Ce2Disabled = TRUE;
                    Hw->Ce2Ready = FALSE;
                    GclPublishUmState(Hw);
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    return st;
                }
                Hw->Ce2PendingTag = 0U;
            }
            Hw->Ce2SyncedOnGrTag = 0U;
            tag = ++Hw->Ce2NextTag;
            *sem = 0U;
            if (Hw->KernelSemBuf.Cpu) {
                volatile u32 *umState = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x100);
                umState[17] = 0U;
                umState[18] = 0U;
                KeMemoryBarrier();
            }
        }
    } else {
        tag = ++Hw->NextTag;
        nextPut = Hw->Put;
        if (!tag) { tag = ++Hw->NextTag; *sem = 0U; }
    }
    push[nw++] = (1U << 29) | (1U << 16) | (4U << 13) | (0x000U >> 2);
    push[nw++] = Hw->CopyClass ? Hw->CopyClass : 0xc7b5U;
    push[nw++] = (1U << 29) | (4U << 16) | (4U << 13) | (0x400U >> 2);
    push[nw++] = (u32)(d.SrcVa >> 32);
    push[nw++] = (u32)d.SrcVa;
    push[nw++] = (u32)(d.DstVa >> 32);
    push[nw++] = (u32)d.DstVa;
    push[nw++] = (1U << 29) | (4U << 16) | (4U << 13) | (0x410U >> 2);
    push[nw++] = d.SrcPitch;
    push[nw++] = d.DstPitch;
    push[nw++] = d.WidthInBytes;
    push[nw++] = d.Height;
    push[nw++] = (1U << 29) | (1U << 16) | (4U << 13) | (0x300U >> 2);
    /* NON_PIPELINED(2) | FLUSH_ENABLE(4) | SRC_PITCH(1<<7) | DST_PITCH(1<<8) | MULTI_LINE_ENABLE(1<<9) */
    push[nw++] = 2U | 4U | (1U << 7) | (1U << 8) | (1U << 9);
    push[nw++] = (1U << 29) | (3U << 16) | (4U << 13) | (0x240U >> 2);
    push[nw++] = (u32)(vaSem >> 32);
    push[nw++] = (u32)vaSem;
    push[nw++] = tag;
    push[nw++] = (1U << 29) | (1U << 16) | (4U << 13) | (0x300U >> 2);
    push[nw++] = 4U | 8U;
    ring[nextPut] = vaPush | ((u64)nw << 42);
    nextPut = (nextPut + 1U) % 512U;
    if (tag == 1U) *sem = 0U;
    if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
    KeMemoryBarrier();
    if (Hw->LastWindow != selUserd) {
        MmioW32(Hw, GCL_WINDOW, selUserd);
        if (MmioR32(Hw, GCL_WINDOW) != selUserd) {
            ExReleaseFastMutex(&Hw->SubmitLock);
            return STATUS_DEVICE_HARDWARE_ERROR;
        }
        Hw->LastWindow = selUserd;
    }
    MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
    _ReadWriteBarrier();
    MmioW32(Hw, GCL_DOORBELL, useCe2 ? (Hw->Ce2Doorbell & 0x7FFFFFFFU) : (rl << 16));
    if (useCe2) Hw->Ce2Put = nextPut; else Hw->Put = nextPut;
    if (Async) {
        if (useCe2) {
            Hw->Ce2RingTag[ceSlot] = tag;
            Hw->Ce2PendingTag = tag;
        } else {
            Hw->CeRingTag[ceSlot] = tag;
            Hw->PendingTag = tag;
            Hw->BankTag[0] = tag;
            Hw->BankTag[1] = tag;
        }
    } else {
        st = useCe2 ? GclWaitCe2TagLocked(Hw, tag) : GclWaitTagLocked(Hw, tag);
        if (!NT_SUCCESS(st)) {
            if (useCe2) {
                GclCaptureHangDiag(Hw, tag, *sem);
                Hw->Ce2Disabled = TRUE;
                Hw->Ce2Ready = FALSE;
                Hw->Ce2PendingTag = 0U;
            }
            GclPublishUmState(Hw);
        } else if (useCe2 && Hw->Ce2PendingTag && (INT32)(tag - Hw->Ce2PendingTag) >= 0) {
            Hw->Ce2SyncedOnGrTag = tag;
            Hw->Ce2PendingTag = 0U;
        }
    }
    if (NT_SUCCESS(st)) {
        Hw->DataDirty = TRUE;
        GclPublishUmState(Hw);
    }
    ExReleaseFastMutex(&Hw->SubmitLock);
    return st;
}

NTSTATUS GclHwCopyD2DEx(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SrcVa,
    _In_ ULONGLONG DstVa,
    _In_ ULONGLONG Bytes,
    _In_ BOOLEAN PreferCe)
{
    ULONGLONG vecBytes = Bytes & ~15ULL;
    GCL6_LAUNCH_EX copyEx;
    ULONGLONG nVec;
    ULONG blocks;
    UINT32 n32;

    if (!Hw->HwReady || !SrcVa || !DstVa || !Bytes) {
        return STATUS_INVALID_PARAMETER;
    }
    /* Use hardware Copy Engine (NVC7B5) for PCIe/UVA transfers, small D2D (<= 256 KiB),
     * or any unaligned/1-byte transfer; keep SM copy kernel for large 16B-aligned VRAM D2D (858 GB/s). */
    if (Hw->CeReady && !Hw->CeDisabled &&
        (PreferCe || Bytes <= (256ULL * 1024ULL) || ((SrcVa | DstVa | Bytes) & 15ULL) != 0ULL)) {
        NTSTATUS cst = GclHwCeCopy(Hw, SrcVa, DstVa, Bytes);
        if (NT_SUCCESS(cst)) {
            Hw->DataDirty = TRUE;
            GclPublishUmState(Hw);
            return STATUS_SUCCESS;
        }
        /* Fallback to SM copy kernel if CE failed and transfer is 16B-compatible */
    }
    if (!vecBytes) {
        return STATUS_INVALID_PARAMETER;
    }
    {
        NTSTATUS wst = GclHwWaitPending(Hw);
        if (!NT_SUCCESS(wst)) return wst;
    }
    nVec = vecBytes / 16ULL;
    blocks = (ULONG)((nVec + 255ULL) / 256ULL);
    if (blocks > 656U) blocks = 656U;
    if (blocks == 0U) blocks = 1U;
    n32 = (UINT32)nVec;

    RtlZeroMemory(&copyEx, sizeof(copyEx));
    copyEx.magic = GCL6_MAGIC;
    copyEx.grid[0] = blocks; copyEx.grid[1] = 1U; copyEx.grid[2] = 1U;
    copyEx.block[0] = 256U; copyEx.block[1] = 1U; copyEx.block[2] = 1U;
    copyEx.regs = GCL_COPY_U4_REGS;
    copyEx.param_bytes = 20U;
    RtlCopyMemory(copyEx.params + 0, &SrcVa, 8);
    RtlCopyMemory(copyEx.params + 8, &DstVa, 8);
    RtlCopyMemory(copyEx.params + 16, &n32, 4);

    {
        NTSTATUS st = GclLaunchCopyKernel(Hw, &copyEx);
        Hw->DataDirty = TRUE;
        GclPublishUmState(Hw);
        return st;
    }
}

NTSTATUS GclHwCopyD2D(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SrcVa,
    _In_ ULONGLONG DstVa,
    _In_ ULONGLONG Bytes)
{
    return GclHwCopyD2DEx(Hw, SrcVa, DstVa, Bytes, FALSE);
}

BOOLEAN GclHwArenaAlloc(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_bytes_(TextLen + C2Len) const UCHAR *Code,
    _In_ ULONG TextLen,
    _In_ ULONG C2Len,
    _Out_ ULONGLONG *OutCodeVa,
    _Out_ ULONGLONG *OutCb2Va)
{
    ULONG textAligned = (TextLen + 255U) & ~255U;
    ULONG c2Aligned = (C2Len + 255U) & ~255U;
    ULONG need = textAligned + c2Aligned;
    *OutCodeVa = 0ULL;
    *OutCb2Va = 0ULL;
    if (!Code || TextLen == 0 || need > GCL_CODE_ARENA_CHUNK_BYTES) return FALSE;
    while (Hw->CodeArenaChunk < GCL_CODE_ARENA_CHUNKS) {
        ULONG c = Hw->CodeArenaChunk;
        ULONG chunkLimit = (c + 1U == GCL_CODE_ARENA_CHUNKS)
            ? (GCL_CODE_ARENA_CHUNK_BYTES - 4096U) : GCL_CODE_ARENA_CHUNK_BYTES;
        if (!Hw->CodeArenaPts[c].Cpu) return FALSE;
        if (Hw->CodeArenaOff + need <= chunkLimit) {
            ULONG off = Hw->CodeArenaOff;
            ULONGLONG baseVa = GCL_CODE_ARENA_VA_BASE + (ULONGLONG)c * GCL_CODE_ARENA_CHUNK_BYTES;
            if (Hw->CodeArenaVidPa && Hw->HwReady && Hw->CodeArenaBuf[0].Cpu && Hw->CodeArenaStagePt.Cpu) {
                PUCHAR dst = Hw->CodeArenaBuf[0].Cpu;
                NTSTATUS cst = GclHwEnsureCopyCode(Hw);
                if (!NT_SUCCESS(cst)) return FALSE;
                RtlCopyMemory(dst, Code, TextLen);
                if (textAligned > TextLen) {
                    RtlZeroMemory(dst + TextLen, textAligned - TextLen);
                }
                if (C2Len > 0) {
                    RtlCopyMemory(dst + textAligned, Code + TextLen, C2Len);
                    if (c2Aligned > C2Len) {
                        RtlZeroMemory(dst + textAligned + C2Len, c2Aligned - C2Len);
                    }
                }
                KeMemoryBarrier();
                cst = GclHwCopyD2DEx(Hw, GCL_CODE_ARENA_STAGE_VA, baseVa + off, need, TRUE);
                if (!NT_SUCCESS(cst)) return FALSE;
                *OutCodeVa = baseVa + off;
                if (C2Len > 0) *OutCb2Va = baseVa + off + textAligned;
                Hw->CodeArenaOff = off + need;
                Hw->DataDirty = TRUE;
                KeMemoryBarrier();
                return TRUE;
            }
            if (!Hw->CodeArenaBuf[c].Cpu) return FALSE;
            RtlCopyMemory(Hw->CodeArenaBuf[c].Cpu + off, Code, TextLen);
            if (textAligned > TextLen) {
                RtlZeroMemory(Hw->CodeArenaBuf[c].Cpu + off + TextLen, textAligned - TextLen);
            }
            *OutCodeVa = baseVa + off;
            if (C2Len > 0) {
                RtlCopyMemory(Hw->CodeArenaBuf[c].Cpu + off + textAligned, Code + TextLen, C2Len);
                if (c2Aligned > C2Len) {
                    RtlZeroMemory(Hw->CodeArenaBuf[c].Cpu + off + textAligned + C2Len, c2Aligned - C2Len);
                }
                *OutCb2Va = baseVa + off + textAligned;
            }
            Hw->CodeArenaOff = off + need;
            Hw->DataDirty = TRUE;
            KeMemoryBarrier();
            GclPublishUmState(Hw);
            return TRUE;
        }
        Hw->CodeArenaChunk++;
        Hw->CodeArenaOff = 0U;
    }
    return FALSE;
}

static NTSTATUS GclWaitTagLocked(_Inout_ GCL_HW_CTX *Hw, _In_ u32 WaitTag)
{
    volatile u32 *sem;
    u64 qpcFreq = Hw->QpcFreq ? (u64)Hw->QpcFreq : 10000000ULL;
    u64 deadline = 0ULL;
    u32 spins = 0U;

    if (!WaitTag) return STATUS_SUCCESS;
    sem = (volatile u32 *)Hw->KernelSemBuf.Cpu;
    if (!sem) return STATUS_SUCCESS;
    while ((INT32)(*sem - WaitTag) < 0) {
        if ((++spins & 511U) == 0U) {
            u64 now = (u64)KeQueryPerformanceCounter(NULL).QuadPart;
            if (!deadline) deadline = now + (qpcFreq * 3ULL);
            else if (now >= deadline) {
                GclCaptureHangDiag(Hw, WaitTag, *sem);
                Hw->SeqDiag[0] = MmioR32(Hw, 0x400108U);
                Hw->SeqDiag[1] = MmioR32(Hw, 0x400700U);
                Hw->SeqDiag[2] = MmioR32(Hw, 0x400704U);
                Hw->SeqDiag[3] = MmioR32(Hw, 0x400708U);
                Hw->PendingTag = 0U;
                Hw->BankTag[0] = 0U;
                Hw->BankTag[1] = 0U;
                Hw->NextBank = 0U;
                RtlZeroMemory(Hw->GraphRingTag, sizeof(Hw->GraphRingTag));
                Hw->GraphRingNext = 0U;
                {
                    ULONG gi;
                    for (gi = 0U; gi < GCL_MAX_GRAPHS; gi++) Hw->Graphs[gi].LastTag = 0U;
                }
                Hw->PendingRc = -110;
                Hw->PushInit = FALSE;
                Hw->Qmd0Init = FALSE;
                Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
                Hw->LastGraphHandle = 0U;
                Hw->LastWindow = 0xFFFFFFFFU;
                Hw->TlbDirty = TRUE;
                GclPublishUmState(Hw);
                return STATUS_IO_TIMEOUT;
            }
            YieldProcessor();
        }
    }
    Hw->PendingSemVal = *sem;
    Hw->PendingRc = 0;
    return STATUS_SUCCESS;
}

static NTSTATUS GclWaitPendingLocked(_Inout_ GCL_HW_CTX *Hw)
{
    NTSTATUS st = STATUS_SUCCESS;
    if (Hw->Ce2PendingTag) {
        st = GclWaitCe2TagLocked(Hw, Hw->Ce2PendingTag);
        if (!NT_SUCCESS(st)) return st;
        Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
        Hw->Ce2PendingTag = 0U;
    }
    if (!Hw->PendingTag) return STATUS_SUCCESS;
    st = GclWaitTagLocked(Hw, Hw->PendingTag);
    if (NT_SUCCESS(st)) {
        Hw->PendingTag = 0U;
        Hw->BankTag[0] = 0U;
        Hw->BankTag[1] = 0U;
    }
    return st;
}

NTSTATUS GclHwWaitPending(_Inout_ GCL_HW_CTX *Hw)
{
    NTSTATUS st;
    BOOLEAN umDirty = (Hw->KernelSemBuf.Cpu && ((volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x100))[2] == 1U);
    if (!Hw->PendingTag && !Hw->Ce2PendingTag && !umDirty) return STATUS_SUCCESS;
    ExAcquireFastMutex(&Hw->SubmitLock);
    GclSyncFromUmState(Hw);
    st = GclWaitPendingLocked(Hw);
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);
    return st;
}

BOOLEAN GclHwIsPending(_Inout_ GCL_HW_CTX *Hw)
{
    u32 waitTag;
    BOOLEAN locked = FALSE;
    BOOLEAN res = FALSE;
    if (!Hw || !Hw->HwReady) return FALSE;
    if (KeGetCurrentIrql() <= APC_LEVEL) {
        ExAcquireFastMutex(&Hw->SubmitLock);
        locked = TRUE;
    }
    waitTag = Hw->PendingTag;
    if (Hw->KernelSemBuf.Cpu) {
        volatile u32 *umState = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x100);
        if (umState[2] == 1U && umState[8]) waitTag = umState[8];
    }
    if (Hw->Ce2PendingTag && Hw->KernelSemBuf.Cpu) {
        volatile u32 *ce2Sem = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380);
        if ((INT32)(*ce2Sem - Hw->Ce2PendingTag) < 0) { res = TRUE; goto out; }
        Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
        Hw->Ce2PendingTag = 0U;
    }
    if (!waitTag) { res = FALSE; goto out; }
    if (!Hw->KernelSemBuf.Cpu) {
        Hw->PendingTag = 0U;
        res = FALSE;
        goto out;
    }
    if ((INT32)(*(volatile u32 *)Hw->KernelSemBuf.Cpu - waitTag) >= 0) {
        Hw->PendingSemVal = *(volatile u32 *)Hw->KernelSemBuf.Cpu;
        Hw->PendingTag = 0U;
        Hw->BankTag[0] = 0U;
        Hw->BankTag[1] = 0U;
        Hw->PendingRc = 0;
        res = FALSE;
        goto out;
    }
    res = TRUE;
out:
    if (locked) ExReleaseFastMutex(&Hw->SubmitLock);
    return res;
}

VOID GclHwGraphsReset(_Inout_ GCL_HW_CTX *Hw)
{
    ULONG i;
    if (!NT_SUCCESS(GclHwWaitPending(Hw))) return;
    for (i = 0; i < GCL_MAX_GRAPHS; i++) {
        if (Hw->Graphs[i].PushCpu) { ExFreePoolWithTag(Hw->Graphs[i].PushCpu, 'g6DP'); Hw->Graphs[i].PushCpu = NULL; }
    }
    RtlZeroMemory(Hw->Graphs, sizeof(Hw->Graphs));
    Hw->GraphArenaHint = Hw->GraphArenaUsed = 0U;
    RtlZeroMemory(Hw->GraphArenaBits, sizeof(Hw->GraphArenaBits));
    Hw->LastGraphHandle = 0U;
}

/* Per-device sequential queue. Graph entries are 256-byte aligned.
 * Only commit after successful upload, so a failed relocation keeps the
 * previous allocation live and a failed build consumes no arena space. */
static BOOLEAN GclGraphFindSpace(GCL_HW_CTX *Hw, ULONG bytes, ULONG *off)
{
    RTL_BITMAP map;
    ULONG index;
    if (!Hw->GraphArenaBytes || !bytes || (bytes & 255U) || bytes > Hw->GraphArenaBytes - Hw->GraphArenaUsed)
        return FALSE;
    RtlInitializeBitMap(&map, Hw->GraphArenaBits, Hw->GraphArenaBytes / 256U);
    index = RtlFindClearBits(&map, bytes / 256U, Hw->GraphArenaHint);
    if (index == MAXULONG && Hw->GraphArenaHint)
        index = RtlFindClearBits(&map, bytes / 256U, 0U);
    if (index == MAXULONG) return FALSE;
    *off = index * 256U;
    return TRUE;
}

static VOID GclGraphCommitSpace(GCL_HW_CTX *Hw, ULONG off, ULONG bytes)
{
    RTL_BITMAP map;
    RtlInitializeBitMap(&map, Hw->GraphArenaBits, Hw->GraphArenaBytes / 256U);
    RtlSetBits(&map, off / 256U, bytes / 256U);
    Hw->GraphArenaUsed += bytes;
    Hw->GraphArenaHint = (off + bytes >= Hw->GraphArenaBytes) ? 0U : (off + bytes) / 256U;
}

static VOID GclGraphFreeSpace(GCL_HW_CTX *Hw, ULONG off, ULONG bytes)
{
    RTL_BITMAP map;
    RtlInitializeBitMap(&map, Hw->GraphArenaBits, Hw->GraphArenaBytes / 256U);
    RtlClearBits(&map, off / 256U, bytes / 256U);
    Hw->GraphArenaUsed -= bytes;
    Hw->GraphArenaHint = Hw->GraphArenaUsed ? off / 256U : 0U;
}

NTSTATUS GclHwGraphBuild(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(Count) const GCL6_LAUNCH_EX *Items,
    _In_reads_(Count) const GCL_BATCH_META *Metas,
    _In_ ULONG Count,
    _Out_ ULONG *OutHandle)
{
    ULONG *pendingPush = NULL;
    ULONG slot = GCL_MAX_GRAPHS;
    ULONG i, s;
    ULONG curOff;
    ULONG totalBytes = 0U;
    ULONG *nodeCbOff = NULL;
    ULONG *nodeCbSize = NULL;
    ULONG *nodeQmdOff = NULL;
    u64 vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG;
    u64 vaTailQmd = GCL_CTRL_VA_BASE + 144ULL * GCL_PG;
    u64 baseVa;
    PUCHAR stage = Hw->CodeArenaBuf[0].Cpu;
    ULONG chunkStartOff = 0U;
    ULONG chunkUsed = 0U;
    BOOLEAN isDag = FALSE;
    ULONG pushOff = 0U;
    ULONG dagSemOff = 0U;
    ULONG pushWords = 0U;
    ULONG pushBytes = 0U;
    ULONG usedSemMask = 0U;
    ULONG numUsedSems = 0U;
    u64 dagSemBase = 0ULL;
    NTSTATUS status = STATUS_SUCCESS;

    *OutHandle = 0U;
    RtlZeroMemory(Hw->GraphBuildDiag, sizeof(Hw->GraphBuildDiag));
    Hw->GraphBuildDiag[1] = GclHwQueryFreeVram(Hw);
    Hw->GraphBuildDiag[2] = (ULONGLONG)Hw->GraphArenaUsed;
    if (!Hw->HwReady || !Hw->GraphArenaVidPa || !Hw->GraphArenaBytes || !stage || !Hw->CodeArenaStagePt.Cpu) {
        Hw->GraphBuildDiag[3] = 10ULL;
        return STATUS_NOT_SUPPORTED;
    }
    if (!NT_SUCCESS(GclHwEnsureCopyCode(Hw))) {
        Hw->GraphBuildDiag[3] = 11ULL;
        return STATUS_NOT_SUPPORTED;
    }
    status = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(status)) { Hw->GraphBuildDiag[3] = 12ULL; return status; }
    Hw->LastGraphHandle = 0U;
    if (!Items || !Metas || Count < 2U || Count > 2048U) {
        Hw->GraphBuildDiag[3] = 13ULL;
        return STATUS_INVALID_PARAMETER;
    }
    {
        ULONG maxLmem = 0U;
        for (s = 0; s < Count; s++) {
            if (Items[s].lmem_bytes > maxLmem) maxLmem = Items[s].lmem_bytes;
        }
        Hw->GraphBuildDiag[0] = (ULONGLONG)maxLmem;
        if (maxLmem > 0U) {
            status = GclHwEnsureLocalMem(Hw, maxLmem);
            if (!NT_SUCCESS(status)) { Hw->GraphBuildDiag[3] = 1ULL; return status; }
        }
    }
    for (i = 0; i < GCL_MAX_GRAPHS; i++) {
        if (!Hw->Graphs[i].Valid) { slot = i; break; }
    }
    if (slot == GCL_MAX_GRAPHS) { Hw->GraphBuildDiag[3] = 2ULL; return STATUS_INSUFFICIENT_RESOURCES; }

    nodeCbOff = (ULONG *)ExAllocatePool2(POOL_FLAG_NON_PAGED, (SIZE_T)Count * 3U * sizeof(ULONG), 'g6LG');
    if (!nodeCbOff) { Hw->GraphBuildDiag[3] = 3ULL; return STATUS_INSUFFICIENT_RESOURCES; }
    nodeCbSize = nodeCbOff + Count;
    nodeQmdOff = nodeCbSize + Count;

    isDag = (Count >= 2U && (Items[0].rep[3] & GCL6_DAG_FLAG_VALID) != 0ULL) ? TRUE : FALSE;
    for (s = 0; s < Count; s++) {
        ULONG pbytes = Items[s].param_bytes;
        if (pbytes > sizeof(Items[s].params)) { status = STATUS_INVALID_PARAMETER; goto out; }
        ULONG cbSz = (0x160U + pbytes + 255U) & ~255U;
        if (cbSz > ((0x160U + 4096U + 255U) & ~255U)) { status = STATUS_INVALID_PARAMETER; goto out; }
        nodeCbOff[s] = totalBytes;
        nodeCbSize[s] = cbSz;
        totalBytes += cbSz;
        nodeQmdOff[s] = totalBytes;
        totalBytes += 256U;
    }
    if (isDag) {
        ULONG numHeads = 0U, numJoins = 0U, depResetNodes = 0U;
        BOOLEAN emitDagState = (!Hw->ChannelStateInit ||
                                Hw->ChannelStateLmemVa != Hw->LocalMemVa ||
                                Hw->ChannelStateLmemTpc != Hw->LocalMemPerTpc ||
                                Hw->ChannelStateTexGen != Hw->TexPoolGen) ? TRUE : FALSE;
        ULONG hdrWords = emitDagState
            ? (8U + (Hw->LocalMemVa != 0ULL ? 7U : 0U) + (Hw->TexPoolBuf.Pa != 0ULL ? (Hw->TexPoolGen ? 12U : 8U) : 0U))
            : 0U;
        for (s = 0; s < Count; s++) {
            if (Items[s].rep[3] & GCL6_DAG_FLAG_HEAD) numHeads++;
            if (((Items[s].rep[3] >> GCL6_DAG_DEP_CNT_SHIFT) & GCL6_DAG_DEP_CNT_MASK) > 0ULL) depResetNodes++;
            if (s + 1U < Count && (Items[s].rep[3] & GCL6_DAG_FLAG_TAIL_SEM)) {
                ULONG semSlot = (ULONG)((Items[s].rep[3] >> GCL6_DAG_SEM_SHIFT) & GCL6_DAG_SEM_MASK);
                usedSemMask |= (1U << (semSlot & 15U));
            }
            if (Items[s].rep[3] & GCL6_DAG_FLAG_WAVE_JOIN) {
                ULONG bankBase = (Items[s].rep[3] & GCL6_DAG_BANK_BIT) ? 8U : 0U;
                ULONG nb = (ULONG)((Items[s].rep[3] >> GCL6_DAG_NBRANCH_SHIFT) & GCL6_DAG_NBRANCH_MASK);
                ULONG b;
                if (nb > 8U) { isDag = FALSE; break; }
                for (b = 0U; b < nb && b < 8U; b++) {
                    usedSemMask |= (1U << ((bankBase + b) & 15U));
                }
                numJoins += nb;
            }
        }
        for (s = 0U; s < 16U; s++) {
            if (usedSemMask & (1U << s)) numUsedSems++;
        }
        if (numHeads == 0U) {
            isDag = FALSE;
        } else {
            pushWords = hdrWords + 4U * depResetNodes + 6U * numUsedSems + 4U * numHeads + 6U * numJoins;
            pushBytes = (pushWords * 4U + 255U) & ~255U;
            if (pushBytes + 256U > GCL_CODE_ARENA_CHUNK_BYTES) {
                isDag = FALSE;
                pushWords = 0U;
                pushBytes = 0U;
            } else {
                pushOff = totalBytes;
                totalBytes += pushBytes;
                dagSemOff = totalBytes;
                totalBytes += 256U;
            }
        }
    }
    if (!GclGraphFindSpace(Hw, totalBytes, &curOff)) {
        Hw->GraphBuildDiag[2] = (ULONGLONG)Hw->GraphArenaUsed;
        Hw->GraphBuildDiag[3] = 4ULL;
        status = STATUS_INSUFFICIENT_RESOURCES;
        goto out;
    }

    baseVa = GCL_GRAPH_ARENA_VA_BASE + (ULONGLONG)curOff;
    /* Place DAG semaphores in per-graph VRAM (L2-local, zero PCIe traffic) */
    dagSemBase = isDag ? (baseVa + (ULONGLONG)dagSemOff) : 0ULL;
    chunkStartOff = 0U;
    chunkUsed = 0U;

    ULONG waveIdx = 0U;
    u64 prevCb2Va = 0ULL, prevCb3Va = 0ULL, prevCb4Va = 0ULL;
    for (s = 0; s < Count; s++) {
        const GCL6_LAUNCH_EX *l = &Items[s];
        const GCL_BATCH_META *m = &Metas[s];
        ULONG cbSz = nodeCbSize[s];
        ULONG need = cbSz + 256U;
        u32 barriers = 1U, carveHint = 0U;
        u32 regs = GclUnpackRegs(l->regs, &barriers, &carveHint);
        u32 maxSmemCfg = GclSmemCfgForBytes(GclMaxSmemBytesForBoot0(Hw->Boot0));
        u32 smemAligned = (l->shared_bytes + 255U) & ~255U;
        u32 lmemAligned = GclLmemHighSize(l->lmem_bytes);
        u32 smemCfg = GclSmemCfgForBytes(smemAligned);
        u32 targetSmemCfg = GclCalcSmemTargetCfgEx(Hw->Boot0, smemAligned, regs, l->block[0], l->block[1], l->block[2], carveHint);
        u32 *cb;
        u32 *qmd;
        u64 vaCb = baseVa + (ULONGLONG)nodeCbOff[s];
        u64 sCodeVa = m->CodeVa;

        if (!sCodeVa) { Hw->GraphBuildDiag[3] = 14ULL; status = STATUS_INVALID_PARAMETER; goto out; }
        if (chunkUsed + need > GCL_CODE_ARENA_CHUNK_BYTES) {
            KeMemoryBarrier();
            status = GclHwCopyD2DEx(Hw, GCL_CODE_ARENA_STAGE_VA, baseVa + (ULONGLONG)chunkStartOff, chunkUsed, TRUE);
            if (!NT_SUCCESS(status)) { Hw->GraphBuildDiag[3] = 5ULL; goto out; }
            chunkStartOff += chunkUsed;
            chunkUsed = 0U;
        }

        cb = (u32 *)(stage + chunkUsed);
        RtlZeroMemory(cb, cbSz);
        cb[0] = l->block[0] ? l->block[0] : 1U;
        cb[1] = l->block[1] ? l->block[1] : 1U;
        cb[2] = l->block[2] ? l->block[2] : 1U;
        cb[3] = l->grid[0] ? l->grid[0] : 1U;
        cb[4] = l->grid[1] ? l->grid[1] : 1U;
        cb[5] = l->grid[2] ? l->grid[2] : 1U;
        cb[6] = 0xfe000000U;
        cb[7] = 0U;
        cb[8] = 0xff000000U;
        cb[9] = 0U;
        cb[10] = 0x00fffdc0U;
        cb[11] = 0U;
        cb[16] = (u32)vaCb;
        cb[17] = (u32)(vaCb >> 32);
        if (l->param_bytes && l->param_bytes <= sizeof(l->params)) {
            RtlCopyMemory((PUCHAR)cb + 0x160, l->params, l->param_bytes);
        }
        chunkUsed += cbSz;

        qmd = (u32 *)(stage + chunkUsed);
        chunkUsed += 256U;
        RtlZeroMemory(qmd, 64 * sizeof(u32));
        ULONG depCnt = isDag ? (ULONG)((l->rep[3] >> GCL6_DAG_DEP_CNT_SHIFT) & GCL6_DAG_DEP_CNT_MASK) : 0U;
        qmd[4] = (1U << 6) | ((depCnt & 0xFFFFU) << 14);
        qmd[5] = (s == 0U) ? (0x28U << 26) : (0x08U << 26);
        {
            BOOLEAN hasTailSem = (isDag && (s + 1U < Count) && ((l->rep[3] & GCL6_DAG_FLAG_TAIL_SEM) != 0ULL)) ? TRUE : FALSE;
            qmd[11] = ((s + 1U == Count) ? (1U << 16) : 0U) | (1U << 26);
            qmd[12] = cb[3];
            qmd[13] = cb[4];
            qmd[14] = cb[5];
            if (isDag) {
                ULONG nextIdx = (ULONG)(l->rep[3] & GCL6_DAG_NEXT_MASK);
                if (nextIdx < Count && nextIdx != s) {
                    u64 nextVa = baseVa + (ULONGLONG)nodeQmdOff[nextIdx];
                    u32 depAction = ((l->rep[3] & GCL6_DAG_FLAG_DEP_DECR) != 0ULL) ? 4U : 1U;
                    qmd[15] = (u32)(nextVa >> 8);
                    qmd[16] = (depAction == 4U) ? (1U | (4U << 1)) : (1U | (1U << 1) | (1U << 4));
                }
            } else if (s + 1U < Count) {
                u64 nextVa = baseVa + (ULONGLONG)nodeQmdOff[s + 1U];
                qmd[15] = (u32)(nextVa >> 8);
                qmd[16] = 1U | (1U << 1) | (1U << 4);
            }
            qmd[17] = (smemAligned & 0x3ffffU) | (smemCfg << 18) | (maxSmemCfg << 25);
            qmd[18] = (3U << 4) | (cb[0] << 16);
            qmd[19] = cb[1] | (cb[2] << 16);
            qmd[20] = 1U | (regs << 8) | (targetSmemCfg << 17);
            qmd[23] = (barriers << 27);
            if (hasTailSem) {
                ULONG semSlot = (ULONG)((l->rep[3] >> GCL6_DAG_SEM_SHIFT) & GCL6_DAG_SEM_MASK);
                u64 vaDagSem = dagSemBase + (u64)(semSlot & 15U) * 16ULL;
                qmd[24] = (u32)vaDagSem;
                qmd[25] = (u32)(vaDagSem >> 32) | (1U << 23) | (1U << 30);
                qmd[26] = (waveIdx >> 1) + 1U;
            }
        }
        qmd[32] = (u32)vaCb;
        qmd[33] = (u32)(vaCb >> 32) | (1U << 17) | (1U << 18) | ((cbSz / 16U) << 19);
        if (m->Cb2Va && m->Cb2Bytes > 0U && m->Cb2Bytes <= GCL_CB2_MAX_BYTES) {
            u32 c2Units = (m->Cb2Bytes + 15U) / 16U;
            u32 cb2Flags = (s == 0U || m->Cb2Va != prevCb2Va) ? ((1U << 17) | (1U << 18)) : 0U;
            qmd[20] |= (1U << 2);
            qmd[36] = (u32)m->Cb2Va;
            qmd[37] = (u32)(m->Cb2Va >> 32) | cb2Flags | (c2Units << 19);
            prevCb2Va = m->Cb2Va;
        }
        {
            u64 vaCb3 = (m->Cb3Va && m->Cb3Bytes) ? m->Cb3Va : GCL_CB3_EXT_VA;
            u32 lenCb3 = (m->Cb3Va && m->Cb3Bytes) ? m->Cb3Bytes : Hw->Cb3Bytes;
            if (lenCb3 > 0U && lenCb3 <= GCL_CB3_MAX_BYTES) {
                u32 c3Units = (lenCb3 + 15U) / 16U;
                u32 cb3Flags = (s == 0U || vaCb3 != prevCb3Va) ? ((1U << 17) | (1U << 18)) : 0U;
                qmd[20] |= (1U << 3);
                qmd[38] = (u32)vaCb3;
                qmd[39] = (u32)(vaCb3 >> 32) | cb3Flags | (c3Units << 19);
                prevCb3Va = vaCb3;
            }
        }
        {
            u64 vaCb4 = (m->Cb4Va && m->Cb4Bytes) ? m->Cb4Va : GCL_CB4_EXT_VA;
            u32 lenCb4 = (m->Cb4Va && m->Cb4Bytes) ? m->Cb4Bytes : Hw->Cb4Bytes;
            if (lenCb4 > 0U && lenCb4 <= GCL_CB4_MAX_BYTES) {
                u32 c4Units = (lenCb4 + 15U) / 16U;
                u32 cb4Flags = (s == 0U || vaCb4 != prevCb4Va) ? ((1U << 17) | (1U << 18)) : 0U;
                qmd[20] |= (1U << 4);
                qmd[40] = (u32)vaCb4;
                qmd[41] = (u32)(vaCb4 >> 32) | cb4Flags | (c4Units << 19);
                prevCb4Va = vaCb4;
            }
        }
        qmd[48] = (u32)sCodeVa;
        qmd[49] = (u32)(sCodeVa >> 32);
        qmd[50] = lmemAligned & 0x00ffffffU;
        qmd[51] = GclSassVersionForBoot0(Hw->Boot0) << 24;
        GclApplyQmdPrefetch(qmd, sCodeVa, m->CodeBytes);
        if (isDag && (l->rep[3] & GCL6_DAG_FLAG_WAVE_JOIN)) waveIdx++;
    }

    if (isDag && pushBytes > 0U) {
        u32 *pb;
        ULONG nw = 0U;
        if (chunkUsed + pushBytes + 256U > GCL_CODE_ARENA_CHUNK_BYTES) {
            KeMemoryBarrier();
            status = GclHwCopyD2DEx(Hw, GCL_CODE_ARENA_STAGE_VA, baseVa + (ULONGLONG)chunkStartOff, chunkUsed, TRUE);
            if (!NT_SUCCESS(status)) goto out;
            chunkStartOff += chunkUsed;
            chunkUsed = 0U;
        }
        pb = (u32 *)(stage + chunkUsed);
        RtlZeroMemory(pb, pushBytes + 256U);
        Hw->Graphs[slot].LmemPatchOff = 0U;
        if (!Hw->ChannelStateInit ||
            Hw->ChannelStateLmemVa != Hw->LocalMemVa ||
            Hw->ChannelStateLmemTpc != Hw->LocalMemPerTpc ||
            Hw->ChannelStateTexGen != Hw->TexPoolGen) {
            pb[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x000U >> 2);
            pb[nw++] = Hw->ComputeClass ? Hw->ComputeClass : 0xc7c0U;
            pb[nw++] = (1U << 29) | (2U << 16) | (1U << 13) | (0x2a0U >> 2);
            pb[nw++] = 0U;
            pb[nw++] = 0xfe000000U;
            pb[nw++] = (1U << 29) | (2U << 16) | (1U << 13) | (0x7b0U >> 2);
            pb[nw++] = 0U;
            pb[nw++] = 0xff000000U;
            if (Hw->LocalMemVa != 0ULL) {
                Hw->Graphs[slot].LmemPatchOff = nw;
                pb[nw++] = (1U << 29) | (2U << 16) | (1U << 13) | (0x790U >> 2);
                pb[nw++] = (u32)(Hw->LocalMemVa >> 32) & 0x1ffffU;
                pb[nw++] = (u32)Hw->LocalMemVa;
                pb[nw++] = (1U << 29) | (3U << 16) | (1U << 13) | (0x2e4U >> 2);
                pb[nw++] = (u32)(Hw->LocalMemPerTpc >> 32) & 0xffU;
                pb[nw++] = (u32)Hw->LocalMemPerTpc;
                pb[nw++] = 0xffU;
            }
            if (Hw->TexPoolBuf.Pa) {
                pb[nw++] = (1U << 29) | (3U << 16) | (1U << 13) | (0x155cU >> 2);
                pb[nw++] = (u32)(GCL_TSC_VA >> 32);
                pb[nw++] = (u32)GCL_TSC_VA;
                pb[nw++] = 255U;
                pb[nw++] = (1U << 29) | (3U << 16) | (1U << 13) | (0x1574U >> 2);
                pb[nw++] = (u32)(GCL_TIC_VA >> 32);
                pb[nw++] = (u32)GCL_TIC_VA;
                pb[nw++] = 1023U;
                if (Hw->TexPoolGen) {
                    pb[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x0244U >> 2);
                    pb[nw++] = 0U;
                    pb[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x1424U >> 2);
                    pb[nw++] = 0U;
                }
            }
        }
        {
            ULONG sb, lastDepPrelaunch = 0xFFFFFFFFU;
            ULONG pbWaveIdx = 0U;
            for (sb = 0U; sb < 16U; sb++) {
                u64 vaDagSem;
                if (!(usedSemMask & (1U << sb))) continue;
                vaDagSem = dagSemBase + (u64)sb * 16ULL;
                pb[nw++] = (1U << 29) | (5U << 16) | (0U << 13) | (0x5cU >> 2);
                pb[nw++] = (u32)vaDagSem;
                pb[nw++] = (u32)(vaDagSem >> 32) & 0xFFU;
                pb[nw++] = 0U;
                pb[nw++] = 0U;
                pb[nw++] = 0x00000001U; /* OP_RELEASE | ONE_WORD (zero VRAM sem before wave 0) */
            }
            for (s = 0; s < Count; s++) {
                u64 d = Items[s].rep[3];
                if (d & GCL6_DAG_FLAG_HEAD) {
                    ULONG j;
                    for (j = s; j < Count; j++) {
                        u64 dj = Items[j].rep[3];
                        if (dj & GCL6_DAG_FLAG_DEP_DECR) {
                            ULONG tgt = (ULONG)(dj & GCL6_DAG_NEXT_MASK);
                            if (tgt < Count && tgt != lastDepPrelaunch) {
                                u64 tva = baseVa + (ULONGLONG)nodeQmdOff[tgt];
                                pb[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x2b4U >> 2);
                                pb[nw++] = (u32)(tva >> 8);
                                pb[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x2c0U >> 2);
                                pb[nw++] = 3U; /* Pre-register DEPENDENCE_COUNTER QMD in SKED */
                                lastDepPrelaunch = tgt;
                            }
                            break;
                        }
                        if (dj & GCL6_DAG_FLAG_WAVE_JOIN) break;
                    }
                    u64 qva = baseVa + (ULONGLONG)nodeQmdOff[s];
                    pb[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x2b4U >> 2);
                    pb[nw++] = (u32)(qva >> 8);
                    pb[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x2c0U >> 2);
                    pb[nw++] = 3U;
                }
                if (d & GCL6_DAG_FLAG_WAVE_JOIN) {
                    ULONG bankBase = (d & GCL6_DAG_BANK_BIT) ? 8U : 0U;
                    ULONG nb = (ULONG)((d >> GCL6_DAG_NBRANCH_SHIFT) & GCL6_DAG_NBRANCH_MASK);
                    u32 waveVal = (pbWaveIdx >> 1) + 1U;
                    ULONG b;
                    for (b = 0; b < nb && b < 8U; b++) {
                        u64 vaDagSem = dagSemBase + (u64)(bankBase + b) * 16ULL;
                        pb[nw++] = (1U << 29) | (5U << 16) | (0U << 13) | (0x5cU >> 2);
                        pb[nw++] = (u32)vaDagSem;
                        pb[nw++] = (u32)(vaDagSem >> 32) & 0xFFU;
                        pb[nw++] = waveVal;
                        pb[nw++] = 0U;
                        pb[nw++] = 0x00000003U; /* ACQ_CIRC_GEQ (L2-local VRAM DAG join, no TSG yield) */
                    }
                    pbWaveIdx++;
                }
            }
        }
        pushWords = nw;
        if (nw > 0U) {
            if (nw > 30U * 1024U || nw > pushBytes / sizeof(ULONG)) {
                status = STATUS_INVALID_PARAMETER;
                goto out;
            }
            pendingPush = (ULONG *)ExAllocatePool2(POOL_FLAG_NON_PAGED, (SIZE_T)nw * sizeof(ULONG), 'g6DP');
            if (!pendingPush) { status = STATUS_INSUFFICIENT_RESOURCES; goto out; }
            RtlCopyMemory(pendingPush, pb, (SIZE_T)nw * sizeof(ULONG));
        }
        chunkUsed += pushBytes + 256U;
    }

    if (chunkUsed > 0U) {
        KeMemoryBarrier();
        status = GclHwCopyD2DEx(Hw, GCL_CODE_ARENA_STAGE_VA, baseVa + (ULONGLONG)chunkStartOff, chunkUsed, TRUE);
        if (!NT_SUCCESS(status)) goto out;
    }

    Hw->Graphs[slot].PushCpu = pendingPush;
    pendingPush = NULL;
    Hw->Graphs[slot].Valid = TRUE;
    Hw->Graphs[slot].IsDag = isDag;
    Hw->Graphs[slot].Count = Count;
    Hw->Graphs[slot].ArenaOff = curOff;
    Hw->Graphs[slot].ArenaBytes = totalBytes;
    Hw->Graphs[slot].StartQmdVa = baseVa + (ULONGLONG)nodeQmdOff[0];
    Hw->Graphs[slot].PushVa = isDag ? (baseVa + (ULONGLONG)pushOff) : 0ULL;
    Hw->Graphs[slot].DagSemVa = dagSemBase;
    Hw->Graphs[slot].PushWords = isDag ? pushWords : 0U;
    Hw->Graphs[slot].BuiltLocalMemVa = Hw->LocalMemVa;
    Hw->Graphs[slot].BuiltLocalMemPerTpc = Hw->LocalMemPerTpc;
    Hw->Graphs[slot].BuiltTexGen = Hw->TexPoolGen;
    Hw->Graphs[slot].LastTag = 0U;
    (void)vaSem; (void)vaTailQmd;
    GclGraphCommitSpace(Hw, curOff, totalBytes);
    Hw->DataDirty = TRUE;
    GclPublishUmState(Hw);
    *OutHandle = slot + 1U;
out:
    if (pendingPush) ExFreePoolWithTag(pendingPush, 'g6DP');
    if (nodeCbOff) ExFreePoolWithTag(nodeCbOff, 'g6LG');
    return status;
}

NTSTATUS GclHwGraphUpdate(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONG Handle,
    _In_reads_(Count) const GCL6_LAUNCH_EX *Items,
    _In_reads_(Count) const GCL_BATCH_META *Metas,
    _In_ ULONG Count)
{
    GCL_PREBUILT_GRAPH *g;
    u32 pendingTail[64];
    ULONG slot, i, s, curOff, totalBytes = 0U;
    ULONG *nodeCbOff = NULL, *nodeCbSize = NULL, *nodeQmdOff = NULL;
    u64 vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG;
    u64 vaTailQmd = GCL_CTRL_VA_BASE + 144ULL * GCL_PG;
    u64 baseVa;
    PUCHAR stage = Hw->CodeArenaBuf[0].Cpu;
    ULONG chunkStartOff = 0U, chunkUsed = 0U;
    NTSTATUS status = STATUS_SUCCESS;

    if (!Hw->HwReady || !Hw->GraphArenaVidPa || !Hw->GraphArenaBytes || !stage || !Hw->CodeArenaStagePt.Cpu) {
        return STATUS_NOT_SUPPORTED;
    }
    if (!Items || !Metas || Count < 2U || Count > 2048U || Handle == 0U || Handle > GCL_MAX_GRAPHS) {
        return STATUS_INVALID_PARAMETER;
    }
    slot = Handle - 1U;
    g = &Hw->Graphs[slot];
    if (!g->Valid) return STATUS_INVALID_PARAMETER;
    if (g->IsDag) return STATUS_NOT_SUPPORTED;
    if (!NT_SUCCESS(GclHwEnsureCopyCode(Hw))) return STATUS_NOT_SUPPORTED;
    status = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(status)) return status;
    Hw->LastGraphHandle = 0U;
    {
        ULONG maxLmem = 0U;
        for (s = 0; s < Count; s++) {
            if (Items[s].lmem_bytes > maxLmem) maxLmem = Items[s].lmem_bytes;
        }
        if (maxLmem > 0U) {
            status = GclHwEnsureLocalMem(Hw, maxLmem);
            if (!NT_SUCCESS(status)) return status;
        }
    }

    nodeCbOff = (ULONG *)ExAllocatePool2(POOL_FLAG_NON_PAGED, (SIZE_T)Count * 3U * sizeof(ULONG), 'g6GU');
    if (!nodeCbOff) return STATUS_INSUFFICIENT_RESOURCES;
    nodeCbSize = nodeCbOff + Count;
    nodeQmdOff = nodeCbSize + Count;

    for (s = 0; s < Count; s++) {
        ULONG pbytes = Items[s].param_bytes;
        if (pbytes > sizeof(Items[s].params)) { status = STATUS_INVALID_PARAMETER; goto out; }
        ULONG cbSz = (0x160U + pbytes + 255U) & ~255U;
        if (cbSz > ((0x160U + 4096U + 255U) & ~255U)) { status = STATUS_INVALID_PARAMETER; goto out; }
        nodeCbOff[s] = totalBytes;
        nodeCbSize[s] = cbSz;
        totalBytes += cbSz;
        nodeQmdOff[s] = totalBytes;
        totalBytes += 256U;
    }

    if (totalBytes <= g->ArenaBytes) {
        curOff = g->ArenaOff; /* Rewrite IN-PLACE: zero arena leak! */
    } else if (!GclGraphFindSpace(Hw, totalBytes, &curOff)) {
        status = STATUS_INSUFFICIENT_RESOURCES;
        goto out;
    }

    baseVa = GCL_GRAPH_ARENA_VA_BASE + (ULONGLONG)curOff;
    ULONG waveIdx = 0U;
    u64 prevCb2Va = 0ULL, prevCb3Va = 0ULL, prevCb4Va = 0ULL;
    for (s = 0; s < Count; s++) {
        const GCL6_LAUNCH_EX *l = &Items[s];
        const GCL_BATCH_META *m = &Metas[s];
        ULONG cbSz = nodeCbSize[s];
        ULONG need = cbSz + 256U;
        u32 barriers = 1U, carveHint = 0U;
        u32 regs = GclUnpackRegs(l->regs, &barriers, &carveHint);
        u32 maxSmemCfg = GclSmemCfgForBytes(GclMaxSmemBytesForBoot0(Hw->Boot0));
        u32 smemAligned = (l->shared_bytes + 255U) & ~255U;
        u32 lmemAligned = GclLmemHighSize(l->lmem_bytes);
        u32 smemCfg = GclSmemCfgForBytes(smemAligned);
        u32 targetSmemCfg = GclCalcSmemTargetCfgEx(Hw->Boot0, smemAligned, regs, l->block[0], l->block[1], l->block[2], carveHint);
        u32 *cb, *qmd;
        u64 vaCb = baseVa + (ULONGLONG)nodeCbOff[s];
        u64 sCodeVa = m->CodeVa;
        if (!sCodeVa) { status = STATUS_INVALID_PARAMETER; goto out; }
        if (chunkUsed + need > GCL_CODE_ARENA_CHUNK_BYTES) {
            KeMemoryBarrier();
            status = GclHwCopyD2DEx(Hw, GCL_CODE_ARENA_STAGE_VA, baseVa + (ULONGLONG)chunkStartOff, chunkUsed, TRUE);
            if (!NT_SUCCESS(status)) goto out;
            chunkStartOff += chunkUsed;
            chunkUsed = 0U;
        }

        cb = (u32 *)(stage + chunkUsed);
        RtlZeroMemory(cb, cbSz);
        cb[0] = l->block[0] ? l->block[0] : 1U;
        cb[1] = l->block[1] ? l->block[1] : 1U;
        cb[2] = l->block[2] ? l->block[2] : 1U;
        cb[3] = l->grid[0] ? l->grid[0] : 1U;
        cb[4] = l->grid[1] ? l->grid[1] : 1U;
        cb[5] = l->grid[2] ? l->grid[2] : 1U;
        cb[6] = 0xfe000000U; cb[7] = 0U; cb[8] = 0xff000000U; cb[9] = 0U;
        cb[10] = 0x00fffdc0U; cb[11] = 0U;
        cb[16] = (u32)vaCb; cb[17] = (u32)(vaCb >> 32);
        if (l->param_bytes && l->param_bytes <= sizeof(l->params)) {
            RtlCopyMemory((PUCHAR)cb + 0x160, l->params, l->param_bytes);
        }
        chunkUsed += cbSz;

        qmd = (u32 *)(stage + chunkUsed);
        chunkUsed += 256U;
        RtlZeroMemory(qmd, 64 * sizeof(u32));
        qmd[4] = 1U << 6;
        qmd[5] = (s == 0U) ? (0x28U << 26) : (0x08U << 26);
        {
            BOOLEAN hasTailSem = (g->IsDag && (s + 1U < Count) && ((l->rep[3] & GCL6_DAG_FLAG_TAIL_SEM) != 0ULL)) ? TRUE : FALSE;
            qmd[11] = ((s + 1U == Count) ? (1U << 16) : 0U) | (1U << 26);
            qmd[12] = cb[3]; qmd[13] = cb[4]; qmd[14] = cb[5];
            if (g->IsDag) {
                ULONG nextIdx = (ULONG)(l->rep[3] & GCL6_DAG_NEXT_MASK);
                if (nextIdx < Count && nextIdx != s) {
                    u64 nextVa = baseVa + (ULONGLONG)nodeQmdOff[nextIdx];
                    qmd[15] = (u32)(nextVa >> 8);
                    qmd[16] = 1U | (1U << 1) | (1U << 4);
                }
            } else if (s + 1U < Count) {
                u64 nextVa = baseVa + (ULONGLONG)nodeQmdOff[s + 1U];
                qmd[15] = (u32)(nextVa >> 8);
                qmd[16] = 1U | (1U << 1) | (1U << 4);
            }
            qmd[17] = (smemAligned & 0x3ffffU) | (smemCfg << 18) | (maxSmemCfg << 25);
            qmd[18] = (3U << 4) | (cb[0] << 16);
            qmd[19] = cb[1] | (cb[2] << 16);
            qmd[20] = 1U | (regs << 8) | (targetSmemCfg << 17);
            qmd[23] = (barriers << 27);
            if (hasTailSem) {
                ULONG semSlot = (ULONG)((l->rep[3] >> GCL6_DAG_SEM_SHIFT) & GCL6_DAG_SEM_MASK);
                u64 vaDagSem = g->DagSemVa + (u64)(semSlot & 15U) * 16ULL;
                qmd[24] = (u32)vaDagSem;
                qmd[25] = (u32)(vaDagSem >> 32) | (1U << 23) | (1U << 30);
                qmd[26] = (waveIdx >> 1) + 1U;
            }
        }
        qmd[32] = (u32)vaCb;
        qmd[33] = (u32)(vaCb >> 32) | (1U << 17) | (1U << 18) | ((cbSz / 16U) << 19);
        if (m->Cb2Va && m->Cb2Bytes > 0U && m->Cb2Bytes <= GCL_CB2_MAX_BYTES) {
            u32 c2Units = (m->Cb2Bytes + 15U) / 16U;
            u32 cb2Flags = (s == 0U || m->Cb2Va != prevCb2Va) ? ((1U << 17) | (1U << 18)) : 0U;
            qmd[20] |= (1U << 2);
            qmd[36] = (u32)m->Cb2Va;
            qmd[37] = (u32)(m->Cb2Va >> 32) | cb2Flags | (c2Units << 19);
            prevCb2Va = m->Cb2Va;
        }
        {
            u64 vaCb3 = (m->Cb3Va && m->Cb3Bytes) ? m->Cb3Va : GCL_CB3_EXT_VA;
            u32 lenCb3 = (m->Cb3Va && m->Cb3Bytes) ? m->Cb3Bytes : Hw->Cb3Bytes;
            if (lenCb3 > 0U && lenCb3 <= GCL_CB3_MAX_BYTES) {
                u32 c3Units = (lenCb3 + 15U) / 16U;
                u32 cb3Flags = (s == 0U || vaCb3 != prevCb3Va) ? ((1U << 17) | (1U << 18)) : 0U;
                qmd[20] |= (1U << 3);
                qmd[38] = (u32)vaCb3;
                qmd[39] = (u32)(vaCb3 >> 32) | cb3Flags | (c3Units << 19);
                prevCb3Va = vaCb3;
            }
        }
        {
            u64 vaCb4 = (m->Cb4Va && m->Cb4Bytes) ? m->Cb4Va : GCL_CB4_EXT_VA;
            u32 lenCb4 = (m->Cb4Va && m->Cb4Bytes) ? m->Cb4Bytes : Hw->Cb4Bytes;
            if (lenCb4 > 0U && lenCb4 <= GCL_CB4_MAX_BYTES) {
                u32 c4Units = (lenCb4 + 15U) / 16U;
                u32 cb4Flags = (s == 0U || vaCb4 != prevCb4Va) ? ((1U << 17) | (1U << 18)) : 0U;
                qmd[20] |= (1U << 4);
                qmd[40] = (u32)vaCb4;
                qmd[41] = (u32)(vaCb4 >> 32) | cb4Flags | (c4Units << 19);
                prevCb4Va = vaCb4;
            }
        }
        qmd[48] = (u32)sCodeVa;
        qmd[49] = (u32)(sCodeVa >> 32);
        qmd[50] = lmemAligned & 0x00ffffffU;
        qmd[51] = GclSassVersionForBoot0(Hw->Boot0) << 24;
        GclApplyQmdPrefetch(qmd, sCodeVa, m->CodeBytes);
        if (g->IsDag && (l->rep[3] & GCL6_DAG_FLAG_WAVE_JOIN)) waveIdx++;
    }
    if (chunkUsed > 0U) {
        KeMemoryBarrier();
        status = GclHwCopyD2DEx(Hw, GCL_CODE_ARENA_STAGE_VA, baseVa + (ULONGLONG)chunkStartOff, chunkUsed, TRUE);
        if (!NT_SUCCESS(status)) goto out;
    }
    (void)pendingTail; (void)vaSem; (void)vaTailQmd;
    g->Count = Count;
    if (curOff != g->ArenaOff) {
        GclGraphCommitSpace(Hw, curOff, totalBytes);
        GclGraphFreeSpace(Hw, g->ArenaOff, g->ArenaBytes);
        g->ArenaOff = curOff;
    } else if (totalBytes < g->ArenaBytes) {
        GclGraphFreeSpace(Hw, curOff + totalBytes, g->ArenaBytes - totalBytes);
    }
    g->ArenaBytes = totalBytes;
    g->StartQmdVa = baseVa + (ULONGLONG)nodeQmdOff[0];
    Hw->DataDirty = TRUE;
    GclPublishUmState(Hw);
    (void)i;
out:
    if (nodeCbOff) ExFreePoolWithTag(nodeCbOff, 'g6GU');
    return status;
}

NTSTATUS GclHwGraphDestroy(_Inout_ GCL_HW_CTX *Hw, _In_ ULONG Handle)
{
    GCL_PREBUILT_GRAPH *g;
    NTSTATUS st;
    if (Handle == 0U || Handle > GCL_MAX_GRAPHS) return STATUS_INVALID_PARAMETER;
    g = &Hw->Graphs[Handle - 1U];
    if (!g->Valid) return STATUS_INVALID_PARAMETER;
    st = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(st)) return st;
    GclGraphFreeSpace(Hw, g->ArenaOff, g->ArenaBytes);
    if (Hw->Graphs[Handle - 1U].PushCpu) { ExFreePoolWithTag(Hw->Graphs[Handle - 1U].PushCpu, 'g6DP'); Hw->Graphs[Handle - 1U].PushCpu = NULL; }
    Hw->Graphs[Handle - 1U].Valid = FALSE;
    Hw->Graphs[Handle - 1U].LastTag = 0U;
    if (Hw->LastGraphHandle == Handle) Hw->LastGraphHandle = 0U;
    return STATUS_SUCCESS;
}

NTSTATUS GclHwGraphExec(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONG Handle)
{
    GCL_PREBUILT_GRAPH *g;
    volatile u32 *sem = (volatile u32 *)Hw->KernelSemBuf.Cpu;
    u64 *ring = (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
    u64 paUserd = Hw->ApAddr[1];
    u32 selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    u32 offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    u32 nextPut;
    u32 tag;
    u64 vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG;
    u64 qpcFreq = Hw->QpcFreq ? (u64)Hw->QpcFreq : 10000000ULL;
    u64 deadline = 0ULL;
    u32 spins = 0U;
    BOOLEAN useVramPush;
    BOOLEAN isPipelined;
    ULONG rslot;
    u32 *gslot;
    u64 vaSlot;

    if (!Hw->HwReady || Handle == 0U || Handle > GCL_MAX_GRAPHS) return STATUS_INVALID_PARAMETER;
    g = &Hw->Graphs[Handle - 1U];
    if (!g->Valid || !g->StartQmdVa) return STATUS_INVALID_PARAMETER;

    ExAcquireFastMutex(&Hw->SubmitLock);
    GclSyncFromUmState(Hw);

    useVramPush = (g->IsDag && g->PushVa && g->PushWords > 0U &&
        g->BuiltTexGen == Hw->TexPoolGen &&
        (g->LmemPatchOff == 0U ||
         (g->BuiltLocalMemVa == Hw->LocalMemVa && g->BuiltLocalMemPerTpc == Hw->LocalMemPerTpc))) ? TRUE : FALSE;
    isPipelined = (!g->IsDag || useVramPush) ? TRUE : FALSE;
    rslot = Hw->GraphRingNext & 15U;

    if (!isPipelined) {
        ULONG bk;
        for (bk = 0U; bk < 2U; bk++) {
            if (Hw->BankTag[bk]) {
                NTSTATUS wst = GclWaitTagLocked(Hw, Hw->BankTag[bk]);
                if (!NT_SUCCESS(wst)) {
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    return wst;
                }
                Hw->BankTag[bk] = 0U;
            }
        }
        if (Hw->PendingTag) {
            NTSTATUS wst = GclWaitTagLocked(Hw, Hw->PendingTag);
            if (!NT_SUCCESS(wst)) {
                ExReleaseFastMutex(&Hw->SubmitLock);
                return wst;
            }
            Hw->PendingTag = 0U;
        }
    } else {
        if (g->LastTag != 0U && (INT32)(*sem - g->LastTag) < 0) {
            NTSTATUS wst = GclWaitTagLocked(Hw, g->LastTag);
            if (!NT_SUCCESS(wst)) {
                ExReleaseFastMutex(&Hw->SubmitLock);
                return wst;
            }
        }
        if (Hw->GraphRingTag[rslot] != 0U && (INT32)(*sem - Hw->GraphRingTag[rslot]) < 0) {
            NTSTATUS wst = GclWaitTagLocked(Hw, Hw->GraphRingTag[rslot]);
            if (!NT_SUCCESS(wst)) {
                ExReleaseFastMutex(&Hw->SubmitLock);
                return wst;
            }
        }
    }

    Hw->GraphRingNext = (rslot + 1U) & 15U;
    u32 prevTag = Hw->PendingTag;
    tag = ++Hw->NextTag;
    if (!tag) tag = ++Hw->NextTag;
    nextPut = Hw->Put;
    BOOLEAN needPrevWait = (isPipelined && !Hw->LastReleaseWfi && prevTag != 0U && tag != 1U && (INT32)(*sem - prevTag) < 0) ? TRUE : FALSE;

    gslot = (u32 *)(Hw->KernelPushBuf.Cpu + (SIZE_T)GCL_GRAPH_RING_PAGE * GCL_PG + (SIZE_T)rslot * 256U);
    vaSlot = GCL_CTRL_VA_BASE + (208ULL + (u64)GCL_GRAPH_RING_PAGE) * GCL_PG + (u64)rslot * 256ULL;

    if (!g->IsDag) {
        ULONG preNw = 0U;
        if (needPrevWait) {
            gslot[preNw++] = (1U << 29) | (5U << 16) | (0U << 13) | (0x5cU >> 2);
            gslot[preNw++] = (u32)vaSem;
            gslot[preNw++] = (u32)(vaSem >> 32) & 0xFFU;
            gslot[preNw++] = prevTag;
            gslot[preNw++] = 0U;
            gslot[preNw++] = 0x00000003U; /* ACQ_CIRC_GEQ (same-channel vaSem, no TSG yield) */
        }
        ULONG gnw = preNw + GclEmitComputePush(Hw, gslot + preNw, g->StartQmdVa);
        gslot[gnw++] = (1U << 29) | (5U << 16) | (0U << 13) | (0x5cU >> 2);
        gslot[gnw++] = (u32)vaSem;
        gslot[gnw++] = (u32)(vaSem >> 32) & 0xFFU;
        gslot[gnw++] = tag;
        gslot[gnw++] = 0U;
        gslot[gnw++] = 0x00100001U; /* OPERATION_RELEASE | RELEASE_WFI_EN */
        ring[nextPut] = vaSlot | ((u64)gnw << 42);
        nextPut = (nextPut + 1U) % 512U;
    } else {
        if (!useVramPush && Hw->LastGraphHandle != Handle && g->PushCpu && g->PushWords > 0U && g->PushWords <= (30U * 1024U)) {
            u32 *dstPb = (u32 *)(Hw->KernelPushBuf.Cpu + 34U * GCL_PG);
            RtlCopyMemory(dstPb, g->PushCpu, (SIZE_T)g->PushWords * sizeof(ULONG));
            if (g->LmemPatchOff != 0U && (g->LmemPatchOff + 7U) <= g->PushWords) {
                if (Hw->LocalMemVa == 0ULL) {
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    return STATUS_INSUFFICIENT_RESOURCES;
                }
                dstPb[g->LmemPatchOff + 1U] = (u32)(Hw->LocalMemVa >> 32) & 0x1ffffU;
                dstPb[g->LmemPatchOff + 2U] = (u32)Hw->LocalMemVa;
                dstPb[g->LmemPatchOff + 4U] = (u32)(Hw->LocalMemPerTpc >> 32) & 0xffU;
                dstPb[g->LmemPatchOff + 5U] = (u32)Hw->LocalMemPerTpc;
            }
            Hw->LastGraphHandle = Handle;
        }
        if (Hw->KernelSemBuf.Cpu && g->DagSemVa == (GCL_CTRL_VA_BASE + 12ULL * GCL_PG + 0x200ULL)) {
            RtlZeroMemory(Hw->KernelSemBuf.Cpu + 0x200, 256);
        }
        if (needPrevWait) {
            gslot[16] = (1U << 29) | (5U << 16) | (0U << 13) | (0x5cU >> 2);
            gslot[17] = (u32)vaSem;
            gslot[18] = (u32)(vaSem >> 32) & 0xFFU;
            gslot[19] = prevTag;
            gslot[20] = 0U;
            gslot[21] = 0x00000003U; /* ACQ_CIRC_GEQ (same-channel vaSem, no TSG yield) */
            ring[nextPut] = (vaSlot + 64ULL) | (6ULL << 42);
            nextPut = (nextPut + 1U) % 512U;
        }
        if (Hw->Ce2Ready && Hw->Ce2PendingTag != 0U && (INT32)(Hw->Ce2PendingTag - Hw->Ce2SyncedOnGrTag) > 0 && Hw->KernelSemBuf.Cpu) {
            volatile u32 *ce2Sem = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380);
            if ((INT32)(*ce2Sem - Hw->Ce2PendingTag) >= 0) {
                Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
                Hw->Ce2PendingTag = 0U;
            } else {
                u64 vaCe2Sem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + 0x380ULL;
                gslot[0] = (1U << 29) | (5U << 16) | (0U << 13) | (0x5cU >> 2);
                gslot[1] = (u32)vaCe2Sem;
                gslot[2] = (u32)(vaCe2Sem >> 32) & 0xFFU;
                gslot[3] = Hw->Ce2PendingTag;
                gslot[4] = 0U;
                gslot[5] = 0x00001003U;
                ring[nextPut] = vaSlot | (6ULL << 42);
                nextPut = (nextPut + 1U) % 512U;
                Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
            }
        }
        if (useVramPush && (!Hw->ChannelStateInit ||
                            Hw->ChannelStateLmemVa != Hw->LocalMemVa ||
                            Hw->ChannelStateLmemTpc != Hw->LocalMemPerTpc ||
                            Hw->ChannelStateTexGen != Hw->TexPoolGen)) {
            ULONG snw = GclEmitChannelState(Hw, gslot + 24);
            if (snw > 0U) {
                ring[nextPut] = (vaSlot + 96ULL) | ((u64)snw << 42);
                nextPut = (nextPut + 1U) % 512U;
            }
        }
        if (useVramPush) {
            ring[nextPut] = g->PushVa | ((u64)g->PushWords << 42);
        } else {
            ring[nextPut] = (GCL_CTRL_VA_BASE + 242ULL * GCL_PG) | ((u64)g->PushWords << 42);
        }
        nextPut = (nextPut + 1U) % 512U;
        gslot[8]  = (1U << 29) | (5U << 16) | (0U << 13) | (0x5cU >> 2);
        gslot[9]  = (u32)vaSem;
        gslot[10] = (u32)(vaSem >> 32) & 0xFFU;
        gslot[11] = tag;
        gslot[12] = 0U;
        gslot[13] = 0x00100001U; /* OPERATION_RELEASE | RELEASE_WFI_EN */
        ring[nextPut] = (vaSlot + 32ULL) | (6ULL << 42);
        nextPut = (nextPut + 1U) % 512U;
    }

    if (tag == 1U) *sem = 0;
    if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
    KeMemoryBarrier();
    if (Hw->LastWindow != selUserd) {
        MmioW32(Hw, GCL_WINDOW, selUserd);
        if (MmioR32(Hw, GCL_WINDOW) != selUserd) { ExReleaseFastMutex(&Hw->SubmitLock); return STATUS_DEVICE_HARDWARE_ERROR; }
        Hw->LastWindow = selUserd;
    }
    MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
    _ReadWriteBarrier();
    MmioW32(Hw, GCL_DOORBELL, Hw->Runlist << 16);
    Hw->Put = nextPut;
    Hw->DataDirty = FALSE;
    Hw->LastReleaseWfi = TRUE;
    Hw->PendingTag = tag;
    g->LastTag = tag;
    Hw->GraphRingTag[rslot] = tag;
    if (!isPipelined) {
        Hw->Qmd0Init = FALSE;
        Hw->LastCodeVa = 0ULL;
        Hw->PushInit = FALSE;
        Hw->BankTag[0] = tag;
        Hw->NextBank = 1U;
    }
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);
    (void)qpcFreq; (void)deadline; (void)spins;
    return STATUS_SUCCESS;
}

VOID GclHwArenaReset(_Inout_ GCL_HW_CTX *Hw)
{
    if (!NT_SUCCESS(GclHwWaitPending(Hw))) return;
    Hw->CodeArenaChunk = 0U;
    Hw->CodeArenaOff = 0U;
    Hw->LastGraphHandle = 0U;
    Hw->LastCodeVa = 0ULL;
    Hw->LastCodePtr = NULL;
    Hw->LastCodeBytes = 0U;
    Hw->Qmd0Init = FALSE;
    Hw->PushInit = FALSE;
    Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
    Hw->DataDirty = TRUE;
}

NTSTATUS GclHwSetConstBuf(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONG Slot,
    _In_reads_bytes_(Bytes) const VOID *Data,
    _In_ ULONG Bytes)
{
    ULONG maxBytes = (Slot == 3U) ? GCL_CB3_MAX_BYTES : GCL_CB4_MAX_BYTES;
    ULONGLONG dstVa = (Slot == 3U) ? GCL_CB3_EXT_VA : GCL_CB4_EXT_VA;
    PUCHAR sysCpu = (Slot == 3U) ? Hw->KernelCb3Buf.Cpu : Hw->KernelCb4Buf.Cpu;
    if (!Data || Bytes == 0U || Bytes > maxBytes) return STATUS_INVALID_PARAMETER;
    {
        NTSTATUS wst = GclHwWaitPending(Hw);
        if (!NT_SUCCESS(wst)) return wst;
    }
    if (Hw->CodeArenaVidPa && Hw->HwReady && Hw->CodeArenaBuf[0].Cpu && Hw->CodeArenaStagePt.Cpu) {
        PUCHAR dst = Hw->CodeArenaBuf[0].Cpu;
        NTSTATUS cst = GclHwEnsureCopyCode(Hw);
        if (!NT_SUCCESS(cst)) return cst;
        RtlZeroMemory(dst, maxBytes);
        RtlCopyMemory(dst, Data, Bytes);
        KeMemoryBarrier();
        cst = GclHwCopyD2DEx(Hw, GCL_CODE_ARENA_STAGE_VA, dstVa, maxBytes, TRUE);
        if (!NT_SUCCESS(cst)) return cst;
    } else if (sysCpu) {
        RtlZeroMemory(sysCpu, maxBytes);
        RtlCopyMemory(sysCpu, Data, Bytes);
    } else {
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    if (Slot == 3U) Hw->Cb3Bytes = Bytes;
    else Hw->Cb4Bytes = Bytes;
    Hw->DataDirty = TRUE;
    GclPublishUmState(Hw);
    KeMemoryBarrier();
    return STATUS_SUCCESS;
}

NTSTATUS GclHwSubmitBatchMeta(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(Count) const GCL6_LAUNCH_EX *Items,
    _In_reads_(Count) const GCL_BATCH_META *Meta,
    _In_ ULONG Count)
{
    LONG rc;
    if (!Hw->HwReady) return STATUS_DEVICE_NOT_READY;
    if (!Items || !Meta || Count == 0 || Count > GCL_BATCH_SLOTS) return STATUS_INVALID_PARAMETER;
    Hw->LastGraphHandle = 0U;
    Hw->PendingLaunch = Items;
    Hw->PendingMeta = Meta;
    Hw->PendingBatchCount = Count;
    Hw->PendingCode = NULL;
    Hw->PendingCodeBytes = 0;
    Hw->PendingCb2 = NULL;
    Hw->PendingCb2Bytes = 0;
    rc = GclExecutePendingKernel(Hw);
    Hw->PendingMeta = NULL;
    Hw->PendingRc = rc;
    return (rc == 0) ? STATUS_SUCCESS : STATUS_UNSUCCESSFUL;
}

NTSTATUS GclHwSubmitBatch(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(Count) const GCL6_LAUNCH_EX *Items,
    _In_ ULONG Count,
    _In_reads_bytes_(CodeBytes) const UCHAR *Code,
    _In_ ULONG CodeBytes,
    _In_reads_bytes_opt_(Cb2Bytes) const UCHAR *Cb2,
    _In_ ULONG Cb2Bytes)
{
    LONG rc;
    if (!Hw->HwReady) return STATUS_DEVICE_NOT_READY;
    if (!Items || Count == 0 || Count > GCL_BATCH_SLOTS) return STATUS_INVALID_PARAMETER;
    {
        NTSTATUS wst = GclHwWaitPending(Hw);
        if (!NT_SUCCESS(wst)) return wst;
    }
    Hw->LastGraphHandle = 0U;

    /* WdfIoQueueDispatchSequential serializes all IOCTLs on this device; no FastMutex
     * IRQL raise/lower needed on the hot launch path. */
    Hw->PendingLaunch = Items;
    Hw->PendingMeta = NULL;
    Hw->PendingBatchCount = Count;
    Hw->PendingCode = Code;
    Hw->PendingCodeBytes = CodeBytes;
    Hw->PendingCb2 = Cb2;
    Hw->PendingCb2Bytes = Cb2Bytes;
    rc = GclExecutePendingKernel(Hw);
    Hw->PendingRc = rc;

    return (rc == 0) ? STATUS_SUCCESS : STATUS_UNSUCCESSFUL;
}

NTSTATUS GclHwFastLaunch(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ const GCL6_LAUNCH_EX *Launch,
    _In_reads_bytes_(CodeBytes) const UCHAR *Code,
    _In_ ULONG CodeBytes)
{
    u32 *cb  = (u32 *)Hw->KernelCbBuf.Cpu;
    u32 *qmd = (u32 *)Hw->KernelQmdBuf.Cpu;
    volatile u32 *sem = (volatile u32 *)Hw->KernelSemBuf.Cpu;
    u64 *ring = (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
    u32 tag;
    u32 nextPut;
    if (Hw->PendingTag || Hw->Ce2PendingTag) {
        NTSTATUS wst = GclHwWaitPending(Hw);
        if (!NT_SUCCESS(wst)) return wst;
    }
    Hw->LastGraphHandle = 0U;
    GclSyncFromUmState(Hw);
    tag = ++Hw->NextTag;
    nextPut = Hw->Put;
    u64 paUserd = Hw->ApAddr[1];
    u32 selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    u32 offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    u32 gx = Launch->grid[0] ? Launch->grid[0] : 1U;
    u32 gy = Launch->grid[1] ? Launch->grid[1] : 1U;
    u32 gz = Launch->grid[2] ? Launch->grid[2] : 1U;
    u32 bx = Launch->block[0] ? Launch->block[0] : 1U;
    u32 by = Launch->block[1] ? Launch->block[1] : 1U;
    u32 bz = Launch->block[2] ? Launch->block[2] : 1U;
    u32 barriers = 1U, carveHint = 0U;
    u32 regs = GclUnpackRegs(Launch->regs, &barriers, &carveHint);
    u32 pb = Launch->param_bytes;
    u64 deadline = 0ULL;
    u64 qpcFreq = Hw->QpcFreq ? (u64)Hw->QpcFreq : 10000000ULL;
    ULONG spins = 0U;

    if (!tag) { tag = ++Hw->NextTag; *sem = 0; }
    if (cb[0] != bx || cb[1] != by || cb[2] != bz) {
        cb[0] = bx; cb[1] = by; cb[2] = bz;
        qmd[18] = (3U << 4) | (bx << 16);
        qmd[19] = by | (bz << 16);
    }
    if (cb[3] != gx || cb[4] != gy || cb[5] != gz) {
        cb[3] = gx; cb[4] = gy; cb[5] = gz;
        qmd[12] = gx; qmd[13] = gy; qmd[14] = gz;
    }
    {
        u64 vaCb = GCL_CTRL_VA_BASE + 16ULL * GCL_PG;
        if (cb[16] != (u32)vaCb || cb[17] != (u32)(vaCb >> 32)) {
            cb[16] = (u32)vaCb;
            cb[17] = (u32)(vaCb >> 32);
        }
    }
    qmd[5]  = 0U;
    qmd[17] = (1U << 18) | (GclSmemCfgForBytes(GclMaxSmemBytesForBoot0(Hw->Boot0)) << 25);
    qmd[23] = (barriers << 27);
    qmd[20] = 1U | (regs << 8) | (1U << 17) | (Hw->Cb3Bytes ? (1U << 3) : 0U) | (Hw->Cb4Bytes ? (1U << 4) : 0U);
    qmd[26] = tag;
    if (pb && pb <= sizeof(Launch->params)) {
        RtlCopyMemory((PUCHAR)cb + 0x160, Launch->params, pb);
    }
    (void)Code; (void)CodeBytes;

    {
        ULONG fnw = GclEmitComputePush(Hw, (u32 *)Hw->KernelPushBuf.Cpu, GCL_CTRL_VA_BASE + 144ULL * GCL_PG);
        Hw->PushInit = FALSE;
        ring[nextPut] = (GCL_CTRL_VA_BASE + 208ULL * GCL_PG) | ((u64)fnw << 42);
    }
    nextPut = (nextPut + 1U) & 511U;

    if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
    KeMemoryBarrier();
    if (Hw->LastWindow != selUserd) {
        MmioW32(Hw, GCL_WINDOW, selUserd);
        if (MmioR32(Hw, GCL_WINDOW) != selUserd) return STATUS_DEVICE_HARDWARE_ERROR;
        Hw->LastWindow = selUserd;
    }
    MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
    _ReadWriteBarrier();
    MmioW32(Hw, GCL_DOORBELL, Hw->Runlist << 16);
    Hw->Put = nextPut;

    while ((INT32)(*sem - tag) < 0) {
        if ((++spins & 511U) == 0U) {
            u64 now = (u64)KeQueryPerformanceCounter(NULL).QuadPart;
            if (!deadline) deadline = now + (qpcFreq * 3ULL);
            else if (now >= deadline) {
                GclCaptureHangDiag(Hw, tag, *sem);
                Hw->PendingRc = -110;
                Hw->PushInit = FALSE;
                Hw->Qmd0Init = FALSE;
                Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
                Hw->LastGraphHandle = 0U;
                Hw->LastWindow = 0xFFFFFFFFU;
                Hw->TlbDirty = TRUE;
                GclPublishUmState(Hw);
                return STATUS_UNSUCCESSFUL;
            }
            if (spins >= 512U) YieldProcessor();
        }
    }
    Hw->PendingSemVal = tag;
    Hw->PendingRc = 0;
    GclPublishUmState(Hw);
    return STATUS_SUCCESS;
}

NTSTATUS GclHwSubmitKernel(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ const GCL6_LAUNCH_EX *Launch,
    _In_reads_bytes_(CodeBytes) const UCHAR *Code,
    _In_ ULONG CodeBytes,
    _In_reads_bytes_opt_(Cb2Bytes) const UCHAR *Cb2,
    _In_ ULONG Cb2Bytes)
{
    return GclHwSubmitBatch(Hw, Launch, 1U, Code, CodeBytes, Cb2, Cb2Bytes);
}

VOID GclHwReadTelemetry(_Inout_ GCL_HW_CTX *Hw, _Out_writes_(6) ULONGLONG Out[6])
{
    ULONG tempC = 0U, fanPct = 0U, gpcMhz = 0U, memMhz = 0U, gpuUtil = 0U, memUtil = 0U, powerMw = 0U;
    ULONG rawTsens = 0U, rawGpcPll = 0U, rawPgraph = 0U, rawPwm = 0U;
    ULONG boostWord = Hw->VmWords[43];
    RtlZeroMemory(Out, 6U * sizeof(ULONGLONG));
    if (Hw->Bar0 && Hw->Bar0Len >= 0x410000U) {
        /* 1. Die Temperature: NV_THERM_TEMPENC (0x020460, Pascal/Turing/Ampere/Ada/Blackwell) + fallback 0x020400 */
        rawTsens = READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + 0x020460U));
        if ((rawTsens & 0x20000000U) != 0U) {
            tempC = (rawTsens & 0x0001fff8U) >> 8;
        } else {
            ULONG t0 = READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + 0x020400U));
            if ((t0 & 0xffU) > 0U && (t0 & 0xffU) < 125U) tempC = t0 & 0xffU;
        }
        /* 2. Fan PWM duty cycle (NV_THERM_PWM0/1 at 0x0200d8 / 0x0200dc) */
        {
            ULONG pwmDiv = READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + 0x0200d8U)) & 0x0000ffffU;
            ULONG pwmAct = READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + 0x0200dcU)) & 0x0000ffffU;
            rawPwm = (pwmDiv & 0xffffU) | ((pwmAct & 0xffffU) << 16);
            if (pwmDiv > 0U && pwmAct <= pwmDiv) {
                fanPct = (pwmAct * 100U) / pwmDiv;
            }
        }
        /* 3. Live GPC/SM Clock from NV_PTRIM_SYS_GPCPLL_COEFF (0x00137004) */
        rawGpcPll = READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + 0x00137004U));
        {
            ULONG mdiv = rawGpcPll & 0xffU;
            ULONG ndiv = (rawGpcPll >> 8) & 0xffU;
            ULONG pldiv = (rawGpcPll >> 16) & 0x3fU;
            if (pldiv == 0U) pldiv = 1U;
            if (mdiv > 0U && ndiv >= 10U) {
                ULONG mhz = (27U * ndiv) / (mdiv * pldiv);
                if (mhz >= 200U && mhz <= 3500U && (mhz != 864U)) gpcMhz = mhz;
            }
        }
        /* 4. Live Memory Clock from NV_PTRIM_SYS_MPLL_COEFF (0x00132004) */
        {
            ULONG mpll = READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + 0x00132004U));
            ULONG mdiv = mpll & 0xffU;
            ULONG ndiv = (mpll >> 8) & 0xffU;
            ULONG pldiv = (mpll >> 16) & 0x3fU;
            if (pldiv == 0U) pldiv = 1U;
            if (mdiv > 0U && ndiv >= 10U) {
                ULONG mhz = (27U * ndiv) / (mdiv * pldiv);
                if (mhz >= 400U && mhz <= 15000U) memMhz = mhz;
            }
        }
        /* 5. Live GPU busy state via NV_PGRAPH_STATUS (0x00400700) + pending hardware work */
        rawPgraph = READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + 0x00400700U));
        {
            BOOLEAN pending = GclHwIsPending(Hw);
            if (rawPgraph != 0U || pending) {
                gpuUtil = (rawPgraph != 0U) ? 100U : 50U;
                memUtil = (rawPgraph != 0U) ? 75U : 25U;
            }
        }
        /* Estimate power from live thermal/clock/load if board sensor isn't directly exposed */
        powerMw = 30000U + (gpuUtil * 2500U) + (tempC > 40U ? (tempC - 40U) * 1500U : 0U);
    }
    Out[0] = (ULONGLONG)(tempC & 0xffffU) | ((ULONGLONG)(fanPct & 0xffffU) << 16) | ((ULONGLONG)boostWord << 32);
    Out[1] = (ULONGLONG)gpcMhz | ((ULONGLONG)memMhz << 32);
    Out[2] = (ULONGLONG)gpuUtil | ((ULONGLONG)memUtil << 32);
    Out[3] = (ULONGLONG)powerMw;
    Out[4] = (ULONGLONG)rawTsens | ((ULONGLONG)rawGpcPll << 32);
    Out[5] = (ULONGLONG)rawPgraph | ((ULONGLONG)Hw->VmWords[44] << 32);
}

int GclWinRmTake(void *port, u32 *cmd, u8 **buf, u32 *len)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)port;
    if (!Hw || !Hw->RmReqBuf || Hw->StopRequested) return 0;
    if (InterlockedCompareExchange(&Hw->RmPending, 2, 1) != 1) return 0;
    if (cmd) *cmd = Hw->RmCmd;
    if (buf) *buf = Hw->RmReqBuf;
    if (len) *len = Hw->RmLen;
    return 1;
}

void GclWinRmDone(void *port, INT32 rc, u32 nv_status, u32 out_len)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)port;
    if (!Hw) return;
    Hw->RmRc = rc;
    Hw->RmNvStatus = nv_status;
    Hw->RmOutLen = out_len;
    KeMemoryBarrier();
    InterlockedExchange(&Hw->RmPending, 0);
    KeSetEvent(&Hw->RmDoneEvent, IO_NO_INCREMENT, FALSE);
}

NTSTATUS GclHwRmControl(_Inout_ GCL_HW_CTX *Hw, _In_ ULONG Cmd, _Inout_updates_bytes_opt_(ParamBytes) PVOID Params, _In_ ULONG ParamBytes, _Out_ ULONG *OutNvStatus, _Out_opt_ ULONG *OutLen)
{
    LARGE_INTEGER to;
    NTSTATUS wst;
    if (OutNvStatus) *OutNvStatus = 0U;
    if (OutLen) *OutLen = 0U;
    if (!Hw || !Hw->HwReady || Hw->StopRequested || !Hw->RmReqBuf) return STATUS_DEVICE_NOT_READY;
    if (ParamBytes > GCL6_RM_MAX_PARAMS) return STATUS_INVALID_PARAMETER;
    if (ParamBytes > 0U && !Params) return STATUS_INVALID_PARAMETER;
    if (InterlockedCompareExchange(&Hw->RmPending, 1, 0) != 0) return STATUS_DEVICE_BUSY;
    KeClearEvent(&Hw->RmDoneEvent);
    Hw->RmCmd = Cmd;
    Hw->RmLen = ParamBytes;
    Hw->RmOutLen = 0U;
    Hw->RmNvStatus = 0U;
    Hw->RmRc = 0;
    if (ParamBytes > 0U) RtlCopyMemory(Hw->RmReqBuf + 24U, Params, ParamBytes);
    KeMemoryBarrier();
    KeSetEvent(&Hw->WorkEvent, IO_NO_INCREMENT, FALSE);
    to.QuadPart = -70000000LL; /* 7s wait > 4s kernel RM deadline */
    wst = KeWaitForSingleObject(&Hw->RmDoneEvent, Executive, KernelMode, FALSE, &to);
    if (wst != STATUS_SUCCESS) {
        if (InterlockedCompareExchange(&Hw->RmPending, 0, 1) == 1) {
            return STATUS_IO_TIMEOUT;
        }
        wst = KeWaitForSingleObject(&Hw->RmDoneEvent, Executive, KernelMode, FALSE, &to);
        if (wst != STATUS_SUCCESS) return STATUS_IO_TIMEOUT;
    }
    if (OutNvStatus) *OutNvStatus = Hw->RmNvStatus;
    if (OutLen) *OutLen = Hw->RmOutLen;
    if (Hw->RmRc != 0) return (Hw->RmRc == -110) ? STATUS_IO_TIMEOUT : STATUS_UNSUCCESSFUL;
    if (ParamBytes > 0U && Hw->RmOutLen > 0U) {
        ULONG cp = (Hw->RmOutLen < ParamBytes) ? Hw->RmOutLen : ParamBytes;
        RtlCopyMemory(Params, Hw->RmReqBuf + 24U, cp);
    }
    return STATUS_SUCCESS;
}

NTSTATUS GclHwMediaPing(_Inout_ GCL_HW_CTX *Hw, _In_ BOOLEAN IsEnc, _Out_opt_ ULONG *OutTag, _Out_opt_ ULONG *OutDb)
{
    BOOLEAN ready = IsEnc ? Hw->NvencReady : Hw->NvdecReady;
    u32 rl = IsEnc ? Hw->NvencRunlist : Hw->NvdecRunlist;
    u32 cls = IsEnc ? (Hw->NvencClass ? Hw->NvencClass : 0xc7b7U) : (Hw->NvdecClass ? Hw->NvdecClass : 0xc7b0U);
    u32 *dbPtr = IsEnc ? &Hw->NvencDb : &Hw->NvdecDb;
    u32 *putPtr = IsEnc ? &Hw->NvencPut : &Hw->NvdecPut;
    u32 *tagPtr = IsEnc ? &Hw->NvencNextTag : &Hw->NvdecNextTag;
    u64 *userdPtr = IsEnc ? &Hw->NvencUserdPa : &Hw->NvdecUserdPa;
    GCL_DMA_BUF *ringBuf = IsEnc ? &Hw->NvencRingBuf : &Hw->NvdecRingBuf;
    ULONG semOff = IsEnc ? 0x3e0U : 0x3c0U;
    ULONG pushOff = IsEnc ? (21U * GCL_PG) : (20U * GCL_PG);
    u64 vaPush = GCL_CTRL_VA_BASE + (IsEnc ? 229ULL : 228ULL) * GCL_PG;
    u64 vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + (u64)semOff;
    volatile u32 *sem;
    u64 *ring;
    u32 *push;
    u32 nw = 0U, tag, nextPut;
    u64 paUserd;
    u32 selUserd, offUserd;

    if (!Hw || !Hw->HwReady || !ready || !ringBuf->Cpu || !Hw->KernelSemBuf.Cpu || !Hw->KernelPushBuf.Cpu) {
        return STATUS_NOT_SUPPORTED;
    }
    if (OutTag) *OutTag = 0U;
    if (OutDb) *OutDb = 0U;
    ExAcquireFastMutex(&Hw->SubmitLock);
    if (*userdPtr == 0ULL) {
        *userdPtr = Hw->ApAddr[1] + (IsEnc ? 24576ULL : 16384ULL);
    }
    paUserd = *userdPtr;
    selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    sem = (volatile u32 *)(Hw->KernelSemBuf.Cpu + semOff);
    ring = (u64 *)ringBuf->Cpu;
    push = (u32 *)(Hw->KernelPushBuf.Cpu + pushOff);
    tag = ++(*tagPtr);
    if (!tag) { tag = ++(*tagPtr); *sem = 0U; }
    nextPut = *putPtr;

    (void)cls;
    /* Pure C56F host SEM_EXECUTE RELEASE | WFI_EN (works on any channel/runlist) */
    push[nw++] = (1U << 29) | (5U << 16) | (0U << 13) | (0x05cU >> 2);
    push[nw++] = (u32)(vaSem & 0xFFFFFFFFULL);
    push[nw++] = (u32)((vaSem >> 32) & 0xFFULL);
    push[nw++] = tag;
    push[nw++] = 0U;
    push[nw++] = 0x00100001U; /* OPERATION_RELEASE | RELEASE_WFI_EN */

    ring[nextPut] = vaPush | ((u64)nw << 42);
    nextPut = (nextPut + 1U) % 512U;
    if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
    KeMemoryBarrier();
    if (Hw->LastWindow != selUserd) {
        MmioW32(Hw, GCL_WINDOW, selUserd);
        Hw->LastWindow = selUserd;
    }

    if ((*dbPtr & 0x80000000U) == 0U) {
        u32 uoffs[2] = { 0U, 512U };
        u32 ui, ci, found = 0U;
        GclTlbInvalidate(Hw);
        for (ui = 0U; ui < 2U && !found; ui++) {
            u32 uo = uoffs[ui];
            MmioW32(Hw, offUserd + uo + GCL_GP_PUT, nextPut);
            (void)MmioR32(Hw, offUserd + uo + GCL_GP_PUT);
            _ReadWriteBarrier();
            for (ci = 0U; ci < 8U && !found; ci++) {
                u32 tok = (rl << 16) | ci;
                u32 sp;
                MmioW32(Hw, GCL_DOORBELL, tok);
                for (sp = 0U; sp < 1500U; sp++) {
                    if ((INT32)(*sem - tag) >= 0) {
                        *userdPtr += (u64)uo;
                        *dbPtr = 0x80000000U | tok;
                        found = 1U;
                        break;
                    }
                    KeStallExecutionProcessor(5U);
                }
            }
            if (!found) {
                /* Pack gpGet/gpPut/rl into OutDb for instant hardware diagnostics */
                u32 gget = MmioR32(Hw, offUserd + uo + GCL_GP_GET);
                u32 gput = MmioR32(Hw, offUserd + uo + GCL_GP_PUT);
                if (OutDb && ui == 0U) *OutDb = ((rl & 0xffU) << 24) | ((gput & 0xffU) << 16) | ((gget & 0xffU) << 8) | (*sem & 0xffU);
                MmioW32(Hw, offUserd + uo + GCL_GP_PUT, 0U);
            }
        }
        *putPtr = nextPut;
        if (OutTag) *OutTag = *sem;
        if (found && OutDb) *OutDb = *dbPtr;
        ExReleaseFastMutex(&Hw->SubmitLock);
        return found ? STATUS_SUCCESS : STATUS_IO_TIMEOUT;
    } else {
        u32 sp;
        MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
        _ReadWriteBarrier();
        MmioW32(Hw, GCL_DOORBELL, *dbPtr & 0x7FFFFFFFU);
        *putPtr = nextPut;
        for (sp = 0U; sp < 50000U; sp++) {
            if ((INT32)(*sem - tag) >= 0) {
                if (OutTag) *OutTag = *sem;
                if (OutDb) *OutDb = *dbPtr;
                ExReleaseFastMutex(&Hw->SubmitLock);
                return STATUS_SUCCESS;
            }
            KeStallExecutionProcessor(5U);
        }
        if (OutTag) *OutTag = *sem;
        if (OutDb) *OutDb = *dbPtr;
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_IO_TIMEOUT;
    }
}

NTSTATUS GclHwMediaSubmit(_Inout_ GCL_HW_CTX *Hw, _In_ BOOLEAN IsEnc, _In_reads_(WordCount) const ULONG *Words, _In_ ULONG WordCount, _Out_opt_ ULONG *OutTag, _Out_writes_opt_(4) ULONGLONG *OutDiag)
{
    BOOLEAN ready = IsEnc ? Hw->NvencReady : Hw->NvdecReady;
    u32 *dbPtr = IsEnc ? &Hw->NvencDb : &Hw->NvdecDb;
    u32 *putPtr = IsEnc ? &Hw->NvencPut : &Hw->NvdecPut;
    u32 *tagPtr = IsEnc ? &Hw->NvencNextTag : &Hw->NvdecNextTag;
    u64 *userdPtr = IsEnc ? &Hw->NvencUserdPa : &Hw->NvdecUserdPa;
    GCL_DMA_BUF *ringBuf = IsEnc ? &Hw->NvencRingBuf : &Hw->NvdecRingBuf;
    ULONG semOff = IsEnc ? 0x3e0U : 0x3c0U;
    ULONG pushOff = IsEnc ? (21U * GCL_PG) : (20U * GCL_PG);
    u64 vaPush = GCL_CTRL_VA_BASE + (IsEnc ? 229ULL : 228ULL) * GCL_PG;
    u64 vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + (u64)semOff;
    volatile u32 *sem;
    u64 *ring;
    u32 *push;
    u32 nw = 0U, tag, nextPut, sp;
    u64 paUserd;
    u32 selUserd, offUserd;

    if (!Hw || !Hw->HwReady || !ready || !Words || WordCount == 0U || WordCount > 512U || !ringBuf->Cpu || !Hw->KernelSemBuf.Cpu || !Hw->KernelPushBuf.Cpu) {
        return STATUS_INVALID_PARAMETER;
    }
    /* Ensure doorbell is calibrated first using proven C56F host ping */
    if ((*dbPtr & 0x80000000U) == 0U) {
        NTSTATUS pst = GclHwMediaPing(Hw, IsEnc, NULL, NULL);
        if (!NT_SUCCESS(pst)) return pst;
    }
    if (OutTag) *OutTag = 0U;
    u64 mediaMode = OutDiag ? OutDiag[0] : 0ULL;
    if (OutDiag) { OutDiag[0] = 0ULL; OutDiag[1] = 0ULL; OutDiag[2] = 0ULL; OutDiag[3] = 0ULL; }
    ExAcquireFastMutex(&Hw->SubmitLock);
    paUserd = *userdPtr;
    selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    sem = (volatile u32 *)(Hw->KernelSemBuf.Cpu + semOff);
    ring = (u64 *)ringBuf->Cpu;
    push = (u32 *)(Hw->KernelPushBuf.Cpu + pushOff);
    tag = ++(*tagPtr);
    if (!tag) { tag = ++(*tagPtr); *sem = 0U; }
    nextPut = *putPtr;

    RtlCopyMemory(push, Words, (SIZE_T)WordCount * sizeof(ULONG));
    nw = WordCount;
    /* Append guaranteed host-coherent C56F_SEM_EXECUTE completion release */
    push[nw++] = (1U << 29) | (5U << 16) | (0U << 13) | (0x05cU >> 2);
    push[nw++] = (u32)(vaSem & 0xFFFFFFFFULL);
    push[nw++] = (u32)((vaSem >> 32) & 0xFFULL);
    push[nw++] = tag;
    push[nw++] = 0U;
    push[nw++] = (mediaMode == 1ULL) ? 0x00000001U : 0x00100001U;

    ring[nextPut] = vaPush | ((u64)nw << 42);
    nextPut = (nextPut + 1U) % 512U;
    if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
    KeMemoryBarrier();
    if (Hw->LastWindow != selUserd) {
        MmioW32(Hw, GCL_WINDOW, selUserd);
        Hw->LastWindow = selUserd;
    }
    MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
    _ReadWriteBarrier();
    MmioW32(Hw, GCL_DOORBELL, *dbPtr & 0x7FFFFFFFU);
    *putPtr = nextPut;

    for (sp = 0U; sp < 100000U; sp++) {
        if ((INT32)(*sem - tag) >= 0) {
            if (OutTag) *OutTag = *sem;
            if (OutDiag && mediaMode == 1ULL) {
                u32 flcBase = IsEnc ? 0x1c8000U : 0x848000U;
                KeStallExecutionProcessor(5000U);
                OutDiag[0] = ((u64)MmioR32(Hw, offUserd + GCL_GP_GET) << 32) | (u64)MmioR32(Hw, offUserd + GCL_GP_PUT);
                OutDiag[1] = ((u64)MmioR32(Hw, 0x000200U) << 32) | (u64)MmioR32(Hw, 0x000600U);
                OutDiag[2] = ((u64)MmioR32(Hw, flcBase + 0x040U) << 32) | (u64)MmioR32(Hw, flcBase + 0x104U);
                OutDiag[3] = ((u64)MmioR32(Hw, flcBase + 0x100U) << 32) | (u64)MmioR32(Hw, flcBase + 0x008U);
            }
            ExReleaseFastMutex(&Hw->SubmitLock);
            return STATUS_SUCCESS;
        }
        KeStallExecutionProcessor(5U);
    }
    if (OutTag) *OutTag = *sem;
    if (OutDiag) {
        u32 gpGet = MmioR32(Hw, offUserd + GCL_GP_GET);
        u32 gpPut = MmioR32(Hw, offUserd + GCL_GP_PUT);
        u32 dPut  = MmioR32(Hw, offUserd + 0x40U);
        u32 dGet  = MmioR32(Hw, offUserd + 0x44U);
        u32 pfifo = MmioR32(Hw, 0x002100U);
        u32 pbdma = 0U;
        u32 pi;
        u32 flcBase = IsEnc ? 0x1c8000U : 0x848000U;
        u32 flcCpu = MmioR32(Hw, flcBase + 0x100U);
        u32 flcMbox0 = MmioR32(Hw, flcBase + 0x040U);
        u32 flcBootv = MmioR32(Hw, flcBase + 0x104U);
        u32 pmcEn = MmioR32(Hw, 0x000200U);
        u32 pmcDev = MmioR32(Hw, 0x000600U);
        u32 decProbe = 0U;
        (void)pi; (void)dPut; (void)dGet; (void)pfifo; (void)pbdma;
        if (!IsEnc) {
            static const u32 bases[6] = { 0x848000U, 0x84c000U, 0x838000U, 0x820000U, 0x1c0000U, 0x1c4000U };
            u32 bi;
            for (bi = 0U; bi < 6U; bi++) {
                u32 v = MmioR32(Hw, bases[bi] + 0x100U);
                if ((v & 0xffff0000U) != 0xbadf0000U) {
                    decProbe = (bases[bi] & 0x00fff000U) | (v & 0x00000fffU);
                    flcCpu = v;
                    flcMbox0 = MmioR32(Hw, bases[bi] + 0x040U);
                    flcBootv = MmioR32(Hw, bases[bi] + 0x104U);
                    break;
                }
            }
        }
        if (mediaMode == 3ULL && Hw->LibBuf.Cpu) {
            const u8 *msgQ = Hw->LibBuf.Cpu + (115U * GCL_PG);
            u32 msgW = *(const volatile u32 *)(msgQ + 16U);
            u32 msgR = *(const volatile u32 *)(msgQ + 32U);
            OutDiag[0] = ((u64)msgW << 32) | (u64)msgR;
            OutDiag[1] = ((u64)Hw->VmWords[47] << 32) | (u64)Hw->VmWords[46]; /* lastFn | asyncCnt */
            OutDiag[2] = ((u64)Hw->VmWords[49] << 32) | (u64)Hw->VmWords[48]; /* lastXid | rcCnt */
            OutDiag[3] = (u64)Hw->VmWords[50];                                /* lastChid */
        } else if (mediaMode == 2ULL && Hw->LibBuf.Cpu) {
            const u8 *msgQ = Hw->LibBuf.Cpu + (115U * GCL_PG);
            u32 msgW = *(const volatile u32 *)(msgQ + 16U);
            u32 msgR = *(const volatile u32 *)(msgQ + 32U);
            u32 last = (msgW + 62U) % 63U;
            const u32 *sl = (const u32 *)(msgQ + ((1U + last) * GCL_PG));
            /* Dump last unread VRPC event: sl[15]=fn, sl[14]=len, sl[19..24]=payload */
            OutDiag[0] = ((u64)msgW << 32) | (u64)msgR;
            OutDiag[1] = ((u64)sl[14] << 32) | (u64)sl[15];
            OutDiag[2] = ((u64)sl[20] << 32) | (u64)sl[21];
            OutDiag[3] = ((u64)sl[22] << 32) | (u64)sl[23];
        } else {
            OutDiag[0] = ((u64)gpGet << 32) | (u64)gpPut;
            OutDiag[1] = ((u64)pmcEn << 32) | (u64)pmcDev;
            OutDiag[2] = ((u64)flcMbox0 << 32) | (u64)flcBootv;
            OutDiag[3] = ((u64)flcCpu << 32) | (u64)decProbe;
        }
    }
    ExReleaseFastMutex(&Hw->SubmitLock);
    return STATUS_IO_TIMEOUT;
}

NTSTATUS GclHwSetTexEntry(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONG TicIdx,
    _In_ ULONG TscIdx,
    _In_reads_bytes_(32) const VOID *Tic,
    _In_reads_bytes_(32) const VOID *Tsc)
{
    if (!Hw || !Hw->TexPoolBuf.Cpu || TicIdx >= 1024U || TscIdx >= 256U) return STATUS_INVALID_PARAMETER;
    ExAcquireFastMutex(&Hw->SubmitLock);
    if (Tic) RtlCopyMemory(Hw->TexPoolBuf.Cpu + (SIZE_T)TicIdx * 32U, Tic, 32U);
    if (Tsc) RtlCopyMemory(Hw->TexPoolBuf.Cpu + 0x8000U + (SIZE_T)TscIdx * 32U, Tsc, 32U);
    KeMemoryBarrier();
    Hw->TexPoolGen++;
    Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
    Hw->DataDirty = TRUE;
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);
    return STATUS_SUCCESS;
}
NTSTATUS GclHwResetChannel(_Inout_ GCL_HW_CTX *Hw)
{
    BOOLEAN needFullRestart = FALSE;
    if (!Hw) return STATUS_INVALID_PARAMETER;
    ExAcquireFastMutex(&Hw->SubmitLock);
    GclSyncFromUmState(Hw);
    if (Hw->Bar0 && Hw->Bar0Len >= 0x410000U) {
        ULONG grSt = MmioR32(Hw, 0x400700U);
        ULONG grExc = MmioR32(Hw, 0x400100U);
        if (grExc) MmioW32(Hw, 0x400100U, grExc);
        /* Preserve PGRAPH INTR_EN (0x400138) & FIFO (0x400500); only clear active exception latches */
        if (grSt != 0U || Hw->PendingRc == -110) {
            needFullRestart = TRUE;
        }
    }
    if (!needFullRestart && Hw->KernelSemBuf.Cpu) {
        *(volatile u32 *)Hw->KernelSemBuf.Cpu = Hw->NextTag;
        *(volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380) = Hw->Ce2NextTag;
    }
    Hw->PendingTag = 0U;
    Hw->NextBank = 0U;
    Hw->BankTag[0] = 0U;
    Hw->BankTag[1] = 0U;
    Hw->Ce2PendingTag = 0U;
    if (!needFullRestart) Hw->Ce2SyncedOnGrTag = Hw->Ce2NextTag;
    Hw->PendingRc = 0;
    Hw->Qmd0Init = FALSE;
    Hw->PushInit = FALSE;
    Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
    Hw->LastGraphHandle = 0U;
    RtlZeroMemory(Hw->CeRingTag, sizeof(Hw->CeRingTag));
    RtlZeroMemory(Hw->Ce2RingTag, sizeof(Hw->Ce2RingTag));
    RtlZeroMemory(Hw->GraphRingTag, sizeof(Hw->GraphRingTag));
    Hw->GraphRingNext = 0U;
    {
        ULONG gi;
        for (gi = 0U; gi < GCL_MAX_GRAPHS; gi++) Hw->Graphs[gi].LastTag = 0U;
    }
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);

    if (needFullRestart) {
        /* Safe non-destructive reset: never free DMA buffers while user-mode UM GPFIFO mappings exist */
        ExAcquireFastMutex(&Hw->SubmitLock);
        GclTlbInvalidate(Hw);
        Hw->TlbDirty = FALSE;
        Hw->CeDisabled = FALSE;
        Hw->Ce2Disabled = FALSE;
        GclPublishUmState(Hw);
        ExReleaseFastMutex(&Hw->SubmitLock);
    }
    return STATUS_SUCCESS;
}

VOID GclHwStop(_Inout_ GCL_HW_CTX *Hw)
{
    ULONG i;
    GclHwWaitPending(Hw);
    if (Hw->BootStarted && Hw->WorkerThread) {
        Hw->StopRequested = TRUE;
        KeSetEvent(&Hw->StopEvent, IO_NO_INCREMENT, FALSE);
        KeWaitForSingleObject(Hw->WorkerThread, Executive, KernelMode, FALSE, NULL);
        ObDereferenceObject(Hw->WorkerThread);
        Hw->WorkerThread = NULL;
    }
    if (Hw->LocalMemVa && Hw->LocalMemPages) {
        GclHwFreeVram(Hw, Hw->LocalMemVa, Hw->LocalMemPhys, Hw->LocalMemPages);
        Hw->LocalMemVa = 0ULL;
        Hw->LocalMemPhys = 0ULL;
        Hw->LocalMemPages = 0U;
        Hw->LocalMemPerTpc = 0ULL;
        Hw->LocalMemPerThread = 0U;
    }
    for (i = 0; i < GCL_BIG_PDE1_COUNT; i++) {
        if (Hw->BigPts[i]) {
            ULONG j;
            for (j = 0; j < 256U; j++) GclFreeDma(&Hw->BigPts[i][j]);
            ExFreePoolWithTag(Hw->BigPts[i], 'tPgB');
            Hw->BigPts[i] = NULL;
        }
        GclFreeDma(&Hw->BigPde0[i]);
    }
    for (i = 0; i < Hw->RxChunkCount; i++) GclFreeDma(&Hw->RxChunks[i]);
    for (i = 0; i < GCL_MAX_USER_PTS; i++) GclFreeDma(&Hw->UserPts[i]);
    for (i = 0; i < 3; i++) GclFreeDma(&Hw->CopyBuf[i]);
    GclFreeDma(&Hw->KernelCodeBuf);
    GclFreeDma(&Hw->KernelCbBuf);
    GclFreeDma(&Hw->KernelCb2Buf);
    GclFreeDma(&Hw->KernelCb3Buf);
    GclFreeDma(&Hw->KernelCb4Buf);
    GclFreeDma(&Hw->TexPoolBuf);
    GclFreeDma(&Hw->CtrlExtPde0);
    GclFreeDma(&Hw->CtrlExtPts[0]);
    GclFreeDma(&Hw->CtrlExtPts[1]);
    for (i = 0; i < GCL_CODE_ARENA_CHUNKS; i++) {
        GclFreeDma(&Hw->CodeArenaBuf[i]);
        GclFreeDma(&Hw->CodeArenaPts[i]);
    }
    GclFreeDma(&Hw->CodeArenaStagePt);
    GclFreeDma(&Hw->CtrlExtPts[2]);
    GclFreeDma(&Hw->KernelQmdBuf);
    GclFreeDma(&Hw->KernelPushBuf);
    GclFreeDma(&Hw->KernelSemBuf);
    GclFreeDma(&Hw->NvencRingBuf);
    GclFreeDma(&Hw->NvdecRingBuf);
    GclFreeDma(&Hw->Ce2RingBuf);
    GclFreeDma(&Hw->ChannelBuf);
    GclFreeDma(&Hw->MethodBuf);
    GclFreeDma(&Hw->GrBuf);
    GclFreeDma(&Hw->ImageBuf);
    GclFreeDma(&Hw->RootBuf);
    GclFreeDma(&Hw->FrtsBuf);
    GclFreeDma(&Hw->FlushBuf);
    GclFreeDma(&Hw->BootBuf);
    GclFreeDma(&Hw->LibBuf);

    for (i = 0; i < GCL_MAX_GRAPHS; i++) {
        if (Hw->Graphs[i].PushCpu) { ExFreePoolWithTag(Hw->Graphs[i].PushCpu, 'g6DP'); Hw->Graphs[i].PushCpu = NULL; }
    }
    if (Hw->StagingCpu) { ExFreePoolWithTag(Hw->StagingCpu, 'gStG'); Hw->StagingCpu = NULL; }
    if (Hw->GrSaved)  ExFreePoolWithTag(Hw->GrSaved, 'rGlG');
    if (Hw->RmReqBuf) { ExFreePoolWithTag(Hw->RmReqBuf, 'mRmG'); Hw->RmReqBuf = NULL; }
    if (Hw->TmpCpu)   ExFreePoolWithTag(Hw->TmpCpu, 'tMpG');
    if (Hw->LeafCpu)  ExFreePoolWithTag(Hw->LeafCpu, 'fLkG');
    if (Hw->WorkCpu)  ExFreePoolWithTag(Hw->WorkCpu, 'wLkG');
    if (Hw->FwPair)   ExFreePoolWithTag(Hw->FwPair, 'wFpG');
    if (Hw->Sec2[1])  ExFreePoolWithTag(Hw->Sec2[1], 's2G1');
    if (Hw->Sec2[0])  ExFreePoolWithTag(Hw->Sec2[0], 's2G0');
    if (Hw->RxWs)     ExFreePoolWithTag(Hw->RxWs, 'wRxG');
    if (Hw->WprReq)   ExFreePoolWithTag(Hw->WprReq, 'wRpW');
    if (Hw->FwBooter[1]) ExFreePoolWithTag(Hw->FwBooter[1], 'wFlG');
    if (Hw->FwBooter[0]) ExFreePoolWithTag(Hw->FwBooter[0], 'wFlG');
    if (Hw->FwLoader) ExFreePoolWithTag(Hw->FwLoader, 'wFlG');
    if (Hw->FwGsp)    ExFreePoolWithTag(Hw->FwGsp, 'wFlG');
    if (Hw->Bios)     ExFreePoolWithTag(Hw->Bios, 'sBoG');
}