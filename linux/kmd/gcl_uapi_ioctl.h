#ifndef GCL_UAPI_IOCTL_H
#define GCL_UAPI_IOCTL_H

#ifdef __KERNEL__
#include <linux/types.h>
#include <linux/ioctl.h>
#else
#include <stdint.h>
#include <sys/ioctl.h>
#ifndef __u8
typedef uint8_t __u8;
#endif
#ifndef __u32
typedef uint32_t __u32;
#endif
#ifndef __u64
typedef uint64_t __u64;
#endif
#endif

#define GCL6_MAGIC 0x59504f43364c4347ULL

#define GCL6_OP_INIT            1ULL
#define GCL6_OP_ALLOC_SYS       2ULL
#define GCL6_OP_FREE            3ULL
#define GCL6_OP_LOAD            13ULL
#define GCL6_OP_UNLOAD          14ULL
#define GCL6_OP_UNLOAD_BATCH    15ULL
#define GCL6_OP_ALLOC_VRAM      22ULL
#define GCL6_OP_BUF_VA          23ULL
#define GCL6_OP_VRAM_COPY       24ULL
#define GCL6_OP_SET_CB3         25ULL
#define GCL6_OP_MEM_INFO        26ULL
#define GCL6_OP_ALLOC_PINNED    27ULL
#define GCL6_OP_SYNC            28ULL
#define GCL6_OP_PIN_USER        29ULL
#define GCL6_OP_UNPIN_USER      30ULL
#define GCL6_OP_HW_INFO         31ULL
#define GCL6_OP_READ_BOOT0      32ULL
#define GCL6_OP_HW_BOOT         33ULL
#define GCL6_OP_HW_STATUS       34ULL
#define GCL6_OP_PIN_UVA         35ULL
#define GCL6_OP_UNPIN_UVA       36ULL
#define GCL6_OP_SET_CB4         37ULL
#define GCL6_OP_GRAPH_BUILD     38ULL
#define GCL6_OP_GRAPH_EXEC      39ULL
#define GCL6_OP_VMM_RESERVE_VA  40ULL
#define GCL6_OP_VMM_FREE_VA     41ULL
#define GCL6_OP_VMM_ALLOC_PHYS  42ULL
#define GCL6_OP_VMM_FREE_PHYS   43ULL
#define GCL6_OP_VMM_MAP         44ULL
#define GCL6_OP_VMM_UNMAP       45ULL
#define GCL6_OP_GRAPH_UPDATE    46ULL
#define GCL6_OP_GRAPH_DESTROY   47ULL
#define GCL6_OP_LOAD_BATCH      48ULL
#define GCL6_OP_MAP_PEER_BAR1   49ULL
#define GCL6_OP_UNMAP_PEER_BAR1 50ULL
#define GCL6_OP_TELEMETRY       51ULL
#define GCL6_OP_RESET_CHANNEL   52ULL
#define GCL6_OP_IPC_EXPORT      53ULL
#define GCL6_OP_IPC_IMPORT      54ULL
#define GCL6_OP_IPC_CLOSE       55ULL
#define GCL6_OP_TEX_SET         56ULL
#define GCL6_OP_MEDIA_PING      57ULL
#define GCL6_OP_MEDIA_SUBMIT    58ULL
#define GCL6_OP_RM_CONTROL      59ULL
#define GCL6_RM_MAX_PARAMS      90112U

#define GCL6_LAUNCH_BATCH_SYNC     1U
#define GCL6_XFER_STAGE_D2H        2U
#define GCL6_XFER_STAGE_H2D        3U
#define GCL6_XFER_STAGE_WAIT       4U
#define GCL6_XFER_STAGE_WAIT_OTHER 8U

/* Optional per-node hardware semaphore DAG descriptor packed in GCL6_LAUNCH_EX.rep[3] */
#define GCL6_DAG_NEXT_MASK      0xFFFFULL
#define GCL6_DAG_NEXT_NONE      0xFFFFULL
#define GCL6_DAG_SEM_SHIFT      16U
#define GCL6_DAG_SEM_MASK       0x1FULL
#define GCL6_DAG_BANK_BIT       (1ULL << 21)
#define GCL6_DAG_NBRANCH_SHIFT  22U
#define GCL6_DAG_NBRANCH_MASK   0xFULL
#define GCL6_DAG_FLAG_VALID     (1ULL << 31)
#define GCL6_DAG_FLAG_HEAD      (1ULL << 32)
#define GCL6_DAG_FLAG_TAIL_SEM  (1ULL << 33)
#define GCL6_DAG_FLAG_WAVE_JOIN (1ULL << 34)
#define GCL6_DAG_FLAG_DEP_DECR  (1ULL << 35)
#define GCL6_DAG_DEP_CNT_SHIFT  36U
#define GCL6_DAG_DEP_CNT_MASK   0xFFULL

/* Linux mmap() page-aligned offsets for zero-syscall UM doorbell regions */
#define GCL6_MMAP_CB0_OFF       0x000000ULL /* 512 KiB (128 pages): 64 x 8 KiB CB0 slots */
#define GCL6_MMAP_QMD0_OFF      0x100000ULL /* 256 KiB (64 pages):  64 x 4 KiB QMD slots */
#define GCL6_MMAP_SEM_OFF       0x200000ULL /* 4 KiB   (1 page):    Release semaphore + UM state */
#define GCL6_MMAP_RING_OFF      0x210000ULL /* 4 KiB   (1 page):    GPFIFO ring */
#define GCL6_MMAP_USERD_OFF     0x220000ULL /* 4 KiB   (1 page):    PRAMIN USERD BAR0 page (uncached) */
#define GCL6_MMAP_DOORBELL_OFF  0x230000ULL /* 4 KiB   (1 page):    Doorbell BAR0 page 0xbb0000 (uncached) */
#define GCL6_MMAP_USERMODE_OFF  0x240000ULL /* 4 KiB   (1 page):    USERMODE BAR0 page 0x810000 (uncached) */
#define GCL6_MMAP_PUSH_OFF      0x300000ULL /* 128 KiB (32 pages):  PushBuf Bank 0..1 + UM graph ring */

typedef struct _GCL6_UM_DOORBELL {
    __u64 magic;
    __u64 cb0_va;
    __u64 qmd0_va;
    __u64 sem_va;
    __u64 ring_va;
    __u64 userd_va;
    __u64 doorbell_va;
    __u32 userd_sel;
    __u32 gp_put_off;
    __u32 doorbell_off;
    __u32 runlist;
    __u32 last_window;
    __u32 status;
    /* v2 zero-syscall multi-kernel GPFIFO fields */
    __u64 push_va;
    __u32 cb_bytes;
    __u32 qmd_bytes;
    __u32 push_bytes;
    __u32 ce_ready;
} GCL6_UM_DOORBELL;

typedef struct _GCL6_LOAD_BATCH_ITEM {
    __u32 text_off;
    __u32 text_len;
    __u32 c2_off;
    __u32 c2_len;
    __u32 prog_id;
    __u32 pad;
    __u64 code_va;
    __u64 cb2_va;
} GCL6_LOAD_BATCH_ITEM;

typedef struct _GCL6_REQ_PKT {
    __u64 hdr_ptr;
    __u32 hdr_bytes;
    __u32 pad0;
    __u64 rep_ptr;
    __u32 rep_bytes;
    __u32 pad1;
    __u64 put_ptr;
    __u32 put_bytes;
    __u32 pad2;
} GCL6_REQ_PKT;

typedef struct _GCL6_LAUNCH_EX {
    __u64 magic;
    __u32 grid[3];
    __u32 block[3];
    __u32 shared_bytes;
    __u32 regs;
    __u32 lmem_bytes;
    __u32 prog_id;
    __u32 buf_count;
    __u32 param_bytes;
    __u32 buf_ids[8];
    __u64 buf_offs[8];
    __u8  params[4096];
    __u64 rep[4];
} GCL6_LAUNCH_EX;

typedef struct _GCL6_LAUNCH_BATCH {
    __u64 magic;
    __u32 count;
    __u32 pad;
    __u64 items_ptr;
    __u64 rep[4];
} GCL6_LAUNCH_BATCH;

typedef struct _GCL6_VRAM_XFER {
    __u64 magic;
    __u32 buf_id;
    __u32 is_write;
    __u64 offset;
    __u64 len;
    __u64 user_ptr;
    __u64 rep;
} GCL6_VRAM_XFER;

#define GCL6_LINUX_IOCTL_REQ          _IOWR('G', 0x01, GCL6_REQ_PKT)
#define GCL6_LINUX_IOCTL_LAUNCH_EX    _IOWR('G', 0x03, GCL6_LAUNCH_EX)
#define GCL6_LINUX_IOCTL_LAUNCH_BATCH _IOWR('G', 0x04, GCL6_LAUNCH_BATCH)
#define GCL6_LINUX_IOCTL_VRAM_XFER    _IOWR('G', 0x05, GCL6_VRAM_XFER)
#define GCL6_LINUX_IOCTL_LAUNCH_FAST  _IOWR('G', 0x06, GCL6_LAUNCH_EX)
#define GCL6_LINUX_IOCTL_MAP_DOORBELL _IOWR('G', 0x07, GCL6_UM_DOORBELL)

#ifndef IOCTL_GCL6_REQ
#define IOCTL_GCL6_REQ          GCL6_LINUX_IOCTL_REQ
#define IOCTL_GCL6_LAUNCH_EX    GCL6_LINUX_IOCTL_LAUNCH_EX
#define IOCTL_GCL6_LAUNCH_BATCH GCL6_LINUX_IOCTL_LAUNCH_BATCH
#define IOCTL_GCL6_VRAM_XFER    GCL6_LINUX_IOCTL_VRAM_XFER
#define IOCTL_GCL6_LAUNCH_FAST  GCL6_LINUX_IOCTL_LAUNCH_FAST
#define IOCTL_GCL6_MAP_DOORBELL GCL6_LINUX_IOCTL_MAP_DOORBELL
#endif

#endif /* GCL_UAPI_IOCTL_H */
