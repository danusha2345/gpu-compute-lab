#ifndef GCL_HW_H
#define GCL_HW_H

#include <ntddk.h>
#include <wdf.h>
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

#define GCL_USER_PT_COUNT 16U
#define GCL_USER_VA_BASE 0x8040400000ULL
#define GCL_USER_VA_STRIDE (2ULL * 1024ULL * 1024ULL)

typedef struct _GCL_DMA_BUF {
    WDFCOMMONBUFFER Handle;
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

typedef struct _GCL_HW_CTX {
    WDFDEVICE Device;
    WDFDMAENABLER DmaEnabler;
    BUS_INTERFACE_STANDARD BusIf;
    BOOLEAN HasBusIf;

    PUCHAR Bar0;
    SIZE_T Bar0Len;
    ULONGLONG Bar0Pa;
    ULONGLONG Bar1Pa;
    ULONGLONG Bar3Pa;
    ULONG PciBdf;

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
    GCL_DMA_BUF MethodBuf;
    GCL_DMA_BUF UserPts[GCL_USER_PT_COUNT];
    GCL_DMA_BUF KernelCodeBuf;
    GCL_DMA_BUF KernelCbBuf;
    GCL_DMA_BUF KernelQmdBuf;
    GCL_DMA_BUF KernelPushBuf;
    GCL_DMA_BUF KernelSemBuf;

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

    /* User VA allocator & pending work */
    ULONG NextUserPage;
    UINT32 NextTag;
    volatile BOOLEAN HasPendingWork;
    const GCL6_LAUNCH_EX *PendingLaunch;
    const UCHAR *PendingCode;
    ULONG PendingCodeBytes;
    LONG PendingRc;
    ULONGLONG PendingSemVal;
} GCL_HW_CTX;

NTSTATUS GclHwStart(_Inout_ GCL_HW_CTX *Hw);
VOID GclHwStop(_Inout_ GCL_HW_CTX *Hw);
NTSTATUS GclHwWaitReady(_Inout_ GCL_HW_CTX *Hw, _In_ ULONG TimeoutMs);
NTSTATUS GclHwMapPages(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(PageCount) const ULONGLONG *PagePas,
    _In_ ULONG PageCount,
    _Out_ ULONGLONG *GpuVaOut);
NTSTATUS GclHwSubmitKernel(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ const GCL6_LAUNCH_EX *Launch,
    _In_reads_bytes_(CodeBytes) const UCHAR *Code,
    _In_ ULONG CodeBytes);

#endif
