#ifndef GCL_HW_H
#define GCL_HW_H

#include <ntddk.h>
#ifndef GCL_WDDM_HOST
#include <wdf.h>
#endif
#include <wdmguid.h>
#include "gcl6_uapi.h"

#define GCL_PG 4096U
#define GCL_RX_TABLES 21U
#define GCL_RX_IMAGE 9288U
#define GCL_RX_TOTAL (GCL_RX_TABLES + GCL_RX_IMAGE)
#define GCL_STAGE_PAGES 7U
#define GCL_GSP_PAGES 179U
#define GCL_BOOT_LEN (GCL_STAGE_PAGES * GCL_PG)
#define GCL_LIB_LEN (GCL_GSP_PAGES * GCL_PG)
#define GCL_TEMP_LEN (3U * GCL_PG)
#define GCL_LIVE_WORK (22U * GCL_PG)
#define GCL_SAVED_OFF (18U * GCL_PG)
#define GCL_GR_TABLES (257U * GCL_PG)
#define GCL_GR_GOLD (261U * GCL_PG)
#define GCL_GR_IMAGE (14U * GCL_PG)
#define GCL_GR_TAG 0x9c310086U
#define GCL_GR_STEP 49U

#define GCL_WINDOW 0x001700U
#define GCL_APERTURE 0x700000U
#define GCL_PFLUSH 0x070000U
#define GCL_FLUSH_LO 0x100c10U
#define GCL_FLUSH_HI 0x100c40U
#define GCL_GP_GET 0x88U
#define GCL_GP_PUT 0x8cU
#define GCL_DOORBELL (0xb80000U + 0x30000U + 0x90U)
#define GCL_INV_PDB 0xb830a0U
#define GCL_INV_UPPER 0xb830a4U
#define GCL_INV_CMD 0xb830b0U

/*
 * Dynamic GPU VASpace layout (under PDE1[2] = 0x80_4000_0000..0x80_5fff_ffff,
 * leaving PDE1[3] = 0x80_6000_0000 untouched for GR context tables):
 *   PT[0] slot 0..7    : Kernel code (32 KiB)
 *   PT[0] slot 9       : CB2 (.nv.constant2)
 *   PT[0] slot 12      : Release semaphore
 *   PT[0] slot 16..79  : CB0 batch ring (64 x 4 KiB)
 *   PT[0] slot 80..143 : QMDV03_00 batch ring (64 x 4 KiB)
 *   PT[0] slot 144..207: Pushbuffer batch ring (64 x 4 KiB)
 *   PT[1..8]           : Cached sysmem staging buffer (16 MiB, always mapped for GPU copy DMA)
 *   PT[9..253]         : Dynamic user VRAM pages (490 MiB in PDE1[2]; expanded in Cycle 10)
 */
#ifndef GCL_VA_PARTITIONS
#define GCL_VA_PARTITIONS 2
#endif
#if GCL_VA_PARTITIONS < 1 || GCL_VA_PARTITIONS > 10
#error Invalid GCL_VA_PARTITIONS
#endif
#define GCL_MAX_USER_PTS 254U
#define GCL_BATCH_SLOTS 64U
#define GCL_CB_SLOT_PAGES 2U
#define GCL_CB_SLOT_BYTES (GCL_CB_SLOT_PAGES * GCL_PG) /* 8 KiB: full 4096B CUDA param bank */
#define GCL_STAGING_PT_START 1U
#define GCL_STAGING_PT_COUNT 16U
#define GCL_STAGING_BYTES (GCL_STAGING_PT_COUNT * 512ULL * GCL_PG) /* 32 MiB */
#define GCL_STAGING_VA_BASE (GCL_USER_VA_BASE + (ULONGLONG)GCL_STAGING_PT_START * 512ULL * GCL_PG)
#define GCL_USER_VA_BASE 0x8040400000ULL
#define GCL_CTRL_VA_BASE GCL_USER_VA_BASE
#define GCL_CTRL_EXT_VA_BASE 0xBF80000000ULL /* PDE1[508]: 4 MiB code + CB2/3/4 + 32 MiB resident code arena */
#define GCL_CTRL_EXT_PDE1 508U
#define GCL_USER_POOL_START_PAGE ((GCL_STAGING_PT_START + GCL_STAGING_PT_COUNT) * 512U) /* PT[9] */
#define GCL_MAX_USER_PAGES (GCL_MAX_USER_PTS * 512U)
#define GCL_CODE_PAGES 1024U
#define GCL_CODE_MAX_BYTES (GCL_CODE_PAGES * GCL_PG) /* 4 MiB */
#define GCL_CB2_PAGES 16U
#define GCL_CB2_MAX_BYTES (GCL_CB2_PAGES * GCL_PG)   /* 64 KiB (CUDA hw max) */
#define GCL_CB3_PAGES 16U
#define GCL_CB3_MAX_BYTES (GCL_CB3_PAGES * GCL_PG)   /* 64 KiB (CUDA hw max) */
#define GCL_CB4_PAGES 16U
#define GCL_CB4_MAX_BYTES (GCL_CB4_PAGES * GCL_PG)   /* 64 KiB (CUDA hw max) */
#define GCL_CODE_EXT_VA GCL_CTRL_EXT_VA_BASE
#define GCL_CB2_EXT_VA  (GCL_CTRL_EXT_VA_BASE + 0x400000ULL)
#define GCL_CB3_EXT_VA  (GCL_CTRL_EXT_VA_BASE + 0x410000ULL)
#define GCL_CB4_EXT_VA  (GCL_CTRL_EXT_VA_BASE + 0x420000ULL)
#define GCL_COPY_EXT_VA (GCL_CTRL_EXT_VA_BASE + 0x430000ULL) /* 64 KiB permanent VRAM slot for g_GclCopyU4Sass + g_GclCopy2DSass */
#define GCL_COPY2D_EXT_VA (GCL_COPY_EXT_VA + 0x8000ULL)
#define GCL_TEX_POOL_PAGES 16U
#define GCL_TEX_POOL_VA (GCL_CTRL_EXT_VA_BASE + 0x440000ULL) /* 64 KiB: 1024 TIC (32 KiB) + 256 TSC (8 KiB) */
#define GCL_TIC_VA      (GCL_TEX_POOL_VA)
#define GCL_TSC_VA      (GCL_TEX_POOL_VA + 0x8000ULL)
#define GCL_CODE_ARENA_PDE0_BASE 3U
#define GCL_CODE_ARENA_CHUNKS 64U
#define GCL_CODE_ARENA_CHUNK_BYTES (2U * 1024U * 1024U) /* 2 MiB per chunk = 128 MiB total */
#define GCL_CODE_ARENA_VA_BASE (GCL_CTRL_EXT_VA_BASE + (ULONGLONG)GCL_CODE_ARENA_PDE0_BASE * 0x200000ULL) /* PDE0[3..66] */
#define GCL_CODE_ARENA_STAGE_PDE0 (GCL_CODE_ARENA_PDE0_BASE + GCL_CODE_ARENA_CHUNKS)
#define GCL_CODE_ARENA_STAGE_VA (GCL_CTRL_EXT_VA_BASE + (ULONGLONG)GCL_CODE_ARENA_STAGE_PDE0 * 0x200000ULL) /* PDE0[67] sysmem staging -> VRAM copy */
#define GCL_GRAPH_ARENA_PDE0_BASE (GCL_CODE_ARENA_STAGE_PDE0 + 1U)
#define GCL_GRAPH_ARENA_MAX_CHUNKS 64U
#if (GCL_GRAPH_ARENA_PDE0_BASE + GCL_GRAPH_ARENA_MAX_CHUNKS) > (GCL_PG / 16U)
#error Graph arena exceeds CtrlExtPde0
#endif
#define GCL_GRAPH_ARENA_MAX_BYTES (GCL_GRAPH_ARENA_MAX_CHUNKS * 2U * 1024U * 1024U) /* up to 128 MiB VRAM prebuilt QMD+CB0 */
#define GCL_GRAPH_ARENA_VA_BASE (GCL_CTRL_EXT_VA_BASE + (ULONGLONG)GCL_GRAPH_ARENA_PDE0_BASE * 0x200000ULL) /* PDE0[68..131] */
#define GCL_GRAPH_RING_PAGE 22U /* 16 x 256 B slots in unused KernelPushBuf page 22 */
#define GCL_MAX_GRAPHS 16384U
#define GCL_MAX_VA_SPANS 8192U
#define GCL_MAX_VRAM_SPANS 8192U

typedef struct _GCL_VA_SPAN {
    ULONG Start;
    ULONG Count;
    BOOLEAN Used;
} GCL_VA_SPAN;

typedef struct _GCL_VRAM_SPAN {
    ULONGLONG StartPage;
    ULONGLONG CountPages;
    BOOLEAN Used;
} GCL_VRAM_SPAN;

typedef struct _GCL_DMA_BUF {
#ifndef GCL_WDDM_HOST
    WDFCOMMONBUFFER Handle;
#else
    PVOID Handle;
#endif
    PUCHAR Cpu;
    ULONGLONG Pa;
    SIZE_T Bytes;
} GCL_DMA_BUF;

typedef struct _GCL_RADIX_WORKSPACE {
    ULONGLONG Dma[GCL_RX_TOTAL];
    ULONGLONG Tables[GCL_RX_TABLES][512];
    ULONGLONG Seen[32768];
    SIZE_T Signature;
} GCL_RADIX_WORKSPACE;

typedef struct _GCL_WPR_REQUEST {
    ULONGLONG Fb;
    ULONGLONG VgaStart;
    ULONGLONG Staging;
    ULONGLONG Mask;
    ULONGLONG Metadata[512];
} GCL_WPR_REQUEST;

typedef struct _GCL_BATCH_META {
    ULONGLONG CodeVa;
    ULONGLONG Cb2Va;
    ULONG Cb2Bytes;
    ULONG Cb3Bytes;
    ULONGLONG Cb3Va;
    ULONGLONG Cb4Va;
    ULONG Cb4Bytes;
    ULONG CodeBytes;
} GCL_BATCH_META;

typedef struct _GCL_PREBUILT_GRAPH {
    BOOLEAN Valid;
    BOOLEAN IsDag;
    ULONG Count;
    ULONG ArenaOff;
    ULONG ArenaBytes;
    ULONGLONG StartQmdVa;
    ULONGLONG PushVa;
    ULONGLONG DagSemVa;
    ULONG PushWords;
    ULONG *PushCpu;
    ULONG LmemPatchOff;
    ULONGLONG BuiltLocalMemVa;
    ULONGLONG BuiltLocalMemPerTpc;
    ULONG BuiltTexGen;
    ULONG LastTag;
    ULONG TailQmd[64];
} GCL_PREBUILT_GRAPH;

typedef struct _GCL_LMEM_CHUNK {
    ULONGLONG PhysBase;
    ULONG Pages;
    BOOLEAN IsSys;
    GCL_DMA_BUF Dma;
} GCL_LMEM_CHUNK;

typedef struct _GCL_HW_CTX {
#ifndef GCL_WDDM_HOST
    WDFDEVICE Device;
    WDFDMAENABLER DmaEnabler;
#else
    PVOID Device;
    PVOID DmaEnabler;
#endif
    BUS_INTERFACE_STANDARD BusIf;
    BOOLEAN HasBusIf;

    PUCHAR Bar0;
    SIZE_T Bar0Len;
    ULONGLONG Bar0Pa;
    PUCHAR Bar1;
    SIZE_T Bar1Len;
    ULONGLONG Bar1Pa;
    ULONGLONG Bar1MappedBasePa;
    ULONGLONG Bar1MappedBytes;
    ULONGLONG Bar1RootPa;
    ULONGLONG Bar1Pd0Pa;
    ULONGLONG Bar1SavedRoot;
    ULONGLONG Bar1Diag;
    BOOLEAN Bar1WindowActive;
    BOOLEAN Bar1WindowValid;
    BOOLEAN MultiGpu;
    ULONGLONG Bar3Pa;
    ULONG PciBdf;
    ULONG VaOrdinal;
    UINT32 BoardId;       /* ((DeviceId << 16) | VendorId) read from PCI config */
    ULONGLONG VramBytes;  /* Detected VRAM size from GPU bounds register */

    KEVENT ReadyEvent;
    KEVENT WorkEvent;
    KEVENT DoneEvent;
    KEVENT StopEvent;
    PKTHREAD WorkerThread;
    FAST_MUTEX SubmitLock;

    volatile BOOLEAN BootStarted;
    volatile BOOLEAN HwReady;
    volatile BOOLEAN HwFailed;
    volatile LONG LastRc;
    volatile ULONG BootStage;
    volatile BOOLEAN StopRequested;

    /* Firmware host copies */
    PUCHAR Bios;
    PUCHAR FwGsp;
    SIZE_T FwGspLen;
    PUCHAR FwLoader;
    SIZE_T FwLoaderLen;
    PUCHAR FwBooter[2];
    SIZE_T FwBooterLen[2];
    PUCHAR Sec2[2];
    PUCHAR FwPair;
    SIZE_T FwPairLen;
    UINT32 Meta[32];
    UINT32 RomInfo[32];
    UINT32 FwsecPlan[32];
    UINT32 Desc[2][8];
    UINT32 Sec2Rev;
    UINT32 FwsecRev;
    UINT32 Boot0;
    ULONGLONG Mask;
    ULONGLONG First;

    /* DMA buffers */
    GCL_RADIX_WORKSPACE *RxWs;
    GCL_WPR_REQUEST *WprReq;
    GCL_DMA_BUF RxChunks[40];
    ULONG RxChunkCount;
    GCL_DMA_BUF BootBuf;
    GCL_DMA_BUF LibBuf;
    GCL_DMA_BUF FlushBuf;
    GCL_DMA_BUF FrtsBuf;
    GCL_DMA_BUF CopyBuf[3];
    GCL_DMA_BUF RootBuf;
    GCL_DMA_BUF ImageBuf;
    GCL_DMA_BUF GrBuf;
    GCL_DMA_BUF ChannelBuf;
    GCL_DMA_BUF     Ce2RingBuf;
    GCL_DMA_BUF     NvdecRingBuf;
    GCL_DMA_BUF     NvencRingBuf;
    GCL_DMA_BUF MethodBuf;
    GCL_DMA_BUF UserPts[GCL_MAX_USER_PTS]; /* Allocated lazily on demand */
    GCL_DMA_BUF KernelCodeBuf;             /* 32 KiB = 8 pages */
    GCL_DMA_BUF KernelCbBuf;               /* 64 x 4 KiB CB0 batch ring */
    GCL_DMA_BUF KernelCb2Buf;
    GCL_DMA_BUF KernelCb3Buf;
    GCL_DMA_BUF KernelCb4Buf;
    GCL_DMA_BUF     TexPoolBuf;
    ULONG           TexPoolGen;
    GCL_DMA_BUF CtrlExtPde0;
    GCL_DMA_BUF CtrlExtPts[3]; /* PT[0..1]: 4 MiB code, PT[2]: 64 KiB CB2 + 64 KiB CB3 + 64 KiB CB4 */
    GCL_DMA_BUF CodeArenaBuf[GCL_CODE_ARENA_CHUNKS];
    GCL_DMA_BUF CodeArenaPts[GCL_CODE_ARENA_CHUNKS];
    GCL_DMA_BUF CodeArenaStagePt;
    ULONGLONG CodeArenaVidPa;
    ULONG CodeArenaMaxChunks;
    BOOLEAN CopyCodeReady;
    ULONGLONG GraphArenaVidPa;
    ULONG GraphArenaChunks;
    ULONG GraphArenaBytes;
    ULONG GraphArenaUsed;
    ULONG GraphArenaHint;
    ULONGLONG GraphBuildDiag[4];
    ULONG GraphArenaBits[GCL_GRAPH_ARENA_MAX_BYTES / 256U / 32U];
    GCL_PREBUILT_GRAPH Graphs[GCL_MAX_GRAPHS];
    ULONG GraphRingTag[16];
    ULONG GraphRingNext;
    ULONG CodeArenaChunk;
    ULONG CodeArenaOff;
    ULONG Cb3Bytes;              /* CB3 (.nv.constant3) */
    ULONG Cb4Bytes;              /* CB4 (.nv.constant4) */
    GCL_DMA_BUF KernelQmdBuf;              /* 64 x 4 KiB QMDV03_00 batch ring */
    GCL_DMA_BUF KernelPushBuf;             /* 64 x 4 KiB pushbuffer batch ring */
    GCL_DMA_BUF KernelSemBuf;              /* 4 KiB release semaphore */

    PUCHAR WorkCpu;
    PUCHAR LeafCpu;
    PUCHAR TmpCpu;
    PUCHAR GrSaved;

    /* Port / Live state */
    BOOLEAN Bad;
    BOOLEAN Master;
    BOOLEAN Pending;
    BOOLEAN Installed;
    ULONG Reads;
    ULONG Writes;

    ULONGLONG Params[11];
    ULONGLONG Args[11];
    ULONGLONG Dma[8];
    UINT32 Rpc[32];
    UINT32 StartStats[16];
    UINT32 StopStats[16];
    UINT32 VmWords[64];
    ULONGLONG Binding[2];
    UINT32 Tag;
    UINT32 Runlist;
    UINT32 Put;
    UINT32 Get;
    UINT32 SeqRuns;
    UINT32 SeqCount;
    UINT32 SeqOp;
    UINT32 SeqAddr;
    UINT32 SeqDiag[4];
    UINT32 HangDiag[16];
    UINT32 HangMmu[24];
    ULONGLONG HangRing[3];
    UINT32 HangPush[8];
    ULONGLONG SeqT0;
    ULONGLONG SeqT1;
    BOOLEAN Launched;
    BOOLEAN Done;

    /* PRAMIN & GR state */
    UINT32 ApSaved;
    UINT32 ApCurWin;
    ULONGLONG ApAddr[2];
    BOOLEAN ApUsed;
    BOOLEAN ApActive;
    BOOLEAN ApLost;
    BOOLEAN ApClosed;

    ULONGLONG GrPa;
    ULONGLONG GrBytes;
    UINT32 GrMapped;
    UINT32 GrSizes[8];
    BOOLEAN GrSealed;
    BOOLEAN GrBacked;
    BOOLEAN GrRestored;
    UINT32 GrFreed;
    BOOLEAN GrEnabled;
    BOOLEAN GrDisabled;
    BOOLEAN CeReady;
    BOOLEAN CeDisabled;
    ULONG CeIndex;
    ULONG CeRingIdx;
    ULONG CeRingTag[256];
    BOOLEAN         Ce2Ready;
    BOOLEAN         NvdecReady;
    ULONG             NvdecRunlist;
    ULONG             NvdecInst;
    ULONG             NvdecClass;
    ULONG             NvdecDb;
    BOOLEAN         NvencReady;
    ULONG             NvencRunlist;
    ULONG             NvencInst;
    ULONG             NvencClass;
    ULONG             NvencDb;
    ULONG             NvdecPut;
    ULONG             NvdecNextTag;
    ULONGLONG         NvdecUserdPa;
    ULONG             NvencPut;
    ULONG             NvencNextTag;
    ULONGLONG         NvencUserdPa;
    BOOLEAN Ce2Disabled;
    ULONG Ce2Runlist;
    ULONG Ce2EngineIdx; ULONG Ce2Chid; ULONG Ce2Doorbell; ULONG ComputeClass; ULONG CopyClass;
    ULONGLONG Ce2UserdPa;
    UINT32 Ce2Put;
    UINT32 Ce2NextTag;
    UINT32 Ce2PendingTag;
    UINT32 Ce2SyncedOnGrTag;
    ULONG Ce2RingIdx;
    ULONG Ce2RingTag[256];

    /* Dynamic VA allocator with free-list & coalescing */
    GCL_VA_SPAN FreeSpans[GCL_MAX_VA_SPANS];
    ULONG FreeSpanCount;
    ULONG TotalMappedPages;
    UINT32 NextTag;
    UINT32 PendingTag;
    UINT32 BankTag[2];
    ULONG NextBank;
    BOOLEAN PendingAsync;
    ULONG LastGraphHandle;

    /* Dynamic multi-PDE1 VASpace: up to 64 PDE1 entries x 512 MiB = 32 GiB virtual space
     * under PDE1[4..67] (0x80_8000_0000 .. 0x88_7fff_ffff), in addition to PDE1[2]
     * (ctrl + 16 MiB MDL staging window). Each PDE0 & PT is allocated lazily on demand. */
#define GCL_BIG_PDE1_START 4U
#define GCL_BIG_PDE1_COUNT 504U
#define GCL_BIG_VA_BASE    0x8080000000ULL
#define GCL_BIG_MAX_PAGES  ((ULONGLONG)GCL_BIG_PDE1_COUNT * 256ULL * 512ULL) /* 252 GiB */
    GCL_DMA_BUF BigPde0[GCL_BIG_PDE1_COUNT];
    GCL_DMA_BUF *BigPts[GCL_BIG_PDE1_COUNT]; /* Each points to array of 256 GCL_DMA_BUF */
    GCL_VRAM_SPAN BigVaSpans[GCL_MAX_VA_SPANS];
    GCL_VRAM_SPAN VramSpans[GCL_MAX_VRAM_SPANS];
    ULONGLONG VramFreeBase;
    ULONGLONG VramFreeLimit;
    BOOLEAN VramReady;

    /* Cached coherent host staging buffer for GPU copy kernel H2D/D2H DMA */
    PUCHAR StagingCpu;
    ULONGLONG StagingBytes;
    ULONGLONG StagingVa;

    /* Lazy-allocated Shader Local Memory (SLM / stack spill backing in VRAM or chunked VRAM+SysMem) */
    ULONGLONG LocalMemVa;
    ULONGLONG LocalMemPhys;
    ULONG LocalMemPages;
    ULONGLONG LocalMemPerTpc;
    ULONG LocalMemPerThread;
    struct _GCL_LMEM_CHUNK *LocalMemChunks;
    ULONG LocalMemChunkCount;

    /* Last loaded kernel cache (skip redundant 32 KiB zero+copy on repeated launches) */
    const UCHAR *LastCodePtr;
    ULONG LastCodeBytes;
    const UCHAR *LastCb2Ptr;
    ULONG LastCb2Bytes;
    ULONGLONG LastCodeVa;
    ULONG StagingCursor;
    UINT32 LastWindow;
    BOOLEAN DataDirty;
    BOOLEAN TlbDirty;
    BOOLEAN PushInit;
    BOOLEAN Qmd0Init;
    BOOLEAN ChannelStateInit;
    BOOLEAN LastReleaseWfi;
    ULONGLONG ChannelStateLmemVa;
    ULONGLONG ChannelStateLmemTpc;
    ULONG ChannelStateTexGen;
    LONGLONG QpcFreq;

    /* Pending kernel submission (1..GCL_BATCH_SLOTS sharing Code/Cb2) */
    volatile BOOLEAN HasPendingWork;
    const GCL6_LAUNCH_EX *PendingLaunch;
    ULONG PendingBatchCount;
    const GCL_BATCH_META *PendingMeta;
    const UCHAR *PendingCode;
    ULONG PendingCodeBytes;
    const UCHAR *PendingCb2;
    ULONG PendingCb2Bytes;
    LONG PendingRc;
    ULONGLONG PendingSemVal;

    /* Synchronous GSP-RM control RPC slot (dispatched on GSP worker thread) */
    KEVENT RmDoneEvent;
    volatile LONG RmPending;
    ULONG RmCmd;
    ULONG RmLen;
    ULONG RmOutLen;
    ULONG RmNvStatus;
    LONG RmRc;
    PUCHAR RmReqBuf;

    /* Reusable scratch descriptor for SM-copy fallback (avoids per-call 4.3 KiB pool alloc) */
    GCL6_LAUNCH_EX *SmCopyScratch;
    volatile LONG SmCopyScratchBusy;
} GCL_HW_CTX;

NTSTATUS GclHwStart(_Inout_ GCL_HW_CTX *Hw);
VOID GclHwReleaseAllBigPts(_Inout_ GCL_HW_CTX *Hw);
VOID GclHwStop(_Inout_ GCL_HW_CTX *Hw);
VOID GclHwReadTelemetry(_Inout_ GCL_HW_CTX *Hw, _Out_writes_(6) ULONGLONG Out[6]);
NTSTATUS GclHwRmControl(_Inout_ GCL_HW_CTX *Hw, _In_ ULONG Cmd, _Inout_updates_bytes_opt_(ParamBytes) PVOID Params, _In_ ULONG ParamBytes, _Out_ ULONG *OutNvStatus, _Out_opt_ ULONG *OutLen);
NTSTATUS GclHwMediaPing(_Inout_ GCL_HW_CTX *Hw, _In_ BOOLEAN IsEnc, _Out_opt_ ULONG *OutTag, _Out_opt_ ULONG *OutDb);
NTSTATUS GclHwMediaSubmit(_Inout_ GCL_HW_CTX *Hw, _In_ BOOLEAN IsEnc, _In_reads_(WordCount) const ULONG *Words, _In_ ULONG WordCount, _Out_opt_ ULONG *OutTag, _Out_writes_opt_(4) ULONGLONG *OutDiag);
NTSTATUS GclHwResetChannel(_Inout_ GCL_HW_CTX *Hw);
NTSTATUS GclHwWaitReady(_Inout_ GCL_HW_CTX *Hw, _In_ ULONG TimeoutMs);
NTSTATUS GclHwMapPages(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(PageCount) const ULONGLONG *PagePas,
    _In_ ULONG PageCount,
    _Out_ ULONGLONG *GpuVaOut);
NTSTATUS GclHwUnmapPages(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount);
NTSTATUS GclHwMapBigSys(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(MdlCount) PMDL *Mdls,
    _In_ ULONG MdlCount,
    _In_ ULONG TotalPages,
    _In_ BOOLEAN Cached,
    _Out_ ULONGLONG *GpuVaOut);
NTSTATUS GclHwUnmapBigSys(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount);
NTSTATUS GclHwForceUnmapBigSys(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount);
VOID GclHwPublishUmState(_Inout_ GCL_HW_CTX *Hw);
ULONGLONG GclHwQueryFreeVram(_Inout_ GCL_HW_CTX *Hw);
NTSTATUS GclHwCopyD2D(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SrcVa,
    _In_ ULONGLONG DstVa,
    _In_ ULONGLONG Bytes);
NTSTATUS GclHwCeCopyAsync(_Inout_ GCL_HW_CTX *Hw, _In_ ULONGLONG SrcVa, _In_ ULONGLONG DstVa, _In_ ULONGLONG Bytes, _Out_opt_ ULONG *OutTag);

typedef struct _GCL6_D2D_ITEM {
    ULONGLONG SrcVa;
    ULONGLONG DstVa;
    ULONG Len;
    ULONG Pad;
} GCL6_D2D_ITEM;
NTSTATUS GclHwCeCopyBatch(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(Count) const GCL6_D2D_ITEM *Items,
    _In_ ULONG Count);
typedef struct _GCL6_D2D_2D {
    ULONGLONG SrcVa;
    ULONGLONG DstVa;
    ULONG SrcPitch;
    ULONG DstPitch;
    ULONG WidthInBytes;
    ULONG Height;
} GCL6_D2D_2D;
NTSTATUS GclHwCeCopy2D(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ const GCL6_D2D_2D *Desc,
    _In_ BOOLEAN Async);
NTSTATUS GclHwCopyD2DEx(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SrcVa,
    _In_ ULONGLONG DstVa,
    _In_ ULONGLONG Bytes,
    _In_ BOOLEAN PreferCe);
typedef struct _GCL_BAR1_PLAN {
    ULONGLONG MapBase;
    ULONGLONG MapBytes;
    ULONGLONG NPd0;
    ULONGLONG TotalPages;
    ULONGLONG Pd2Pa;
    ULONGLONG Pd1Pa;
    ULONGLONG Pd0Pa;
    ULONGLONG NewFreeLimit;
    ULONGLONG NewSpanPages;
} GCL_BAR1_PLAN;
C_ASSERT(sizeof(GCL_BAR1_PLAN) == 72);

typedef struct _GCL_BAR1_REBIND_SEQ {
    ULONGLONG InstPa;
    UINT32 NeedsAmpereRebind;
    UINT32 InvCmd;
    UINT32 InvPdb;
    UINT32 InvUpper;
    UINT32 WritePdbRegs;
    UINT32 Pad;
} GCL_BAR1_REBIND_SEQ;
C_ASSERT(sizeof(GCL_BAR1_REBIND_SEQ) == 32);

BOOLEAN GclBar1SlideWindow(_Inout_ GCL_HW_CTX *Hw, _In_ ULONGLONG TargetPa, _In_ ULONGLONG Length);
NTSTATUS GclHwMapPeerAtVaEx(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG TargetGpuVa,
    _In_ ULONGLONG PeerBar1Pa,
    _In_ ULONGLONG SizeBytes,
    _In_ BOOLEAN DeferTlb);
VOID GclHwUnmapPeerAtVaEx(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG TargetGpuVa,
    _In_ ULONGLONG SizeBytes,
    _In_ BOOLEAN DeferTlb);
VOID GclHwFlushTlb(_Inout_ GCL_HW_CTX *Hw);
NTSTATUS GclHwMapPeerAtVa(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG TargetGpuVa,
    _In_ ULONGLONG PeerBar1Pa,
    _In_ ULONGLONG SizeBytes);
VOID GclHwUnmapPeerAtVa(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG TargetGpuVa,
    _In_ ULONGLONG SizeBytes);
NTSTATUS GclHwMapPeerBar1(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG PeerBar1Pa,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONG *PagesOut);
VOID GclHwUnmapPeerBar1(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount);
NTSTATUS GclHwAllocVramEx(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SizeBytes,
    _In_ BOOLEAN PreferBar1,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONGLONG *PhysBaseOut,
    _Out_ ULONG *PageCountOut);
NTSTATUS GclHwAllocVram(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONGLONG *PhysBaseOut,
    _Out_ ULONG *PageCountOut);
VOID GclHwReleaseLocalMem(_Inout_ GCL_HW_CTX *Hw);
VOID GclHwFreeVram(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONGLONG PhysBase,
    _In_ ULONG PageCount);
NTSTATUS GclHwVmmReserveVa(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONG *PagesOut);
VOID GclHwVmmFreeVa(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount);
NTSTATUS GclHwVmmAllocPhys(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *PhysBaseOut,
    _Out_ ULONG *PagesOut);
VOID GclHwVmmFreePhys(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG PhysBase,
    _In_ ULONG PageCount);
NTSTATUS GclHwVmmMap(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONGLONG PhysBase,
    _In_ ULONG PageCount);
VOID GclHwVmmUnmap(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount);
NTSTATUS GclHwCopyVram(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONGLONG Offset,
    _In_ PVOID UserBuf,
    _In_ ULONGLONG Bytes,
    _In_ BOOLEAN IsWrite);
NTSTATUS GclHwSubmitKernel(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ const GCL6_LAUNCH_EX *Launch,
    _In_reads_bytes_(CodeBytes) const UCHAR *Code,
    _In_ ULONG CodeBytes,
    _In_reads_bytes_opt_(Cb2Bytes) const UCHAR *Cb2,
    _In_ ULONG Cb2Bytes);

NTSTATUS GclHwFastLaunch(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ const GCL6_LAUNCH_EX *Launch,
    _In_reads_bytes_(CodeBytes) const UCHAR *Code,
    _In_ ULONG CodeBytes);
BOOLEAN GclHwArenaAlloc(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_bytes_(TextLen + C2Len) const UCHAR *Code,
    _In_ ULONG TextLen,
    _In_ ULONG C2Len,
    _Out_ ULONGLONG *OutCodeVa,
    _Out_ ULONGLONG *OutCb2Va);
VOID GclHwArenaReset(_Inout_ GCL_HW_CTX *Hw);
NTSTATUS GclHwSetConstBuf(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONG Slot,
    _In_reads_bytes_(Bytes) const VOID *Data,
    _In_ ULONG Bytes);
NTSTATUS GclHwEnsureCopyCode(_Inout_ GCL_HW_CTX *Hw);
ULONG GclHwCopyRegs(VOID);
ULONG GclHwCopy2DRegs(VOID);
NTSTATUS GclHwSetTexEntry(_Inout_ GCL_HW_CTX *Hw, _In_ ULONG TicIdx, _In_ ULONG TscIdx, _In_reads_bytes_(32) const VOID *Tic, _In_reads_bytes_(32) const VOID *Tsc);
NTSTATUS GclHwWaitPending(_Inout_ GCL_HW_CTX *Hw);
BOOLEAN GclHwIsPending(_Inout_ GCL_HW_CTX *Hw);
VOID GclHwGraphsReset(_Inout_ GCL_HW_CTX *Hw);
NTSTATUS GclHwGraphBuild(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(Count) const GCL6_LAUNCH_EX *Items,
    _In_reads_(Count) const GCL_BATCH_META *Metas,
    _In_ ULONG Count,
    _Out_ ULONG *OutHandle);
NTSTATUS GclHwGraphExec(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONG Handle);
NTSTATUS GclHwGraphUpdate(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONG Handle,
    _In_reads_(Count) const GCL6_LAUNCH_EX *Items,
    _In_reads_(Count) const GCL_BATCH_META *Metas,
    _In_ ULONG Count);
NTSTATUS GclHwGraphDestroy(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONG Handle);
NTSTATUS GclHwSubmitBatchMeta(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(Count) const GCL6_LAUNCH_EX *Items,
    _In_reads_(Count) const GCL_BATCH_META *Meta,
    _In_ ULONG Count);
NTSTATUS GclHwSubmitBatch(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(Count) const GCL6_LAUNCH_EX *Items,
    _In_ ULONG Count,
    _In_reads_bytes_(CodeBytes) const UCHAR *Code,
    _In_ ULONG CodeBytes,
    _In_reads_bytes_opt_(Cb2Bytes) const UCHAR *Cb2,
    _In_ ULONG Cb2Bytes);

#endif
