#ifndef GCL_LINUX_PAL_H
#define GCL_LINUX_PAL_H

#include <linux/kernel.h>
#include <linux/module.h>
#include <linux/types.h>
#include <linux/stddef.h>
#include <linux/string.h>
#include <linux/slab.h>
#include <linux/vmalloc.h>
#include <linux/mm.h>
#include <linux/highmem.h>
#include <linux/io.h>
#include <linux/pci.h>
#include <linux/dma-mapping.h>
#include <linux/mutex.h>
#include <linux/spinlock.h>
#include <linux/completion.h>
#include <linux/wait.h>
#include <linux/kthread.h>
#include <linux/delay.h>
#include <linux/ktime.h>
#include <linux/firmware.h>
#include <linux/uaccess.h>
#include <linux/atomic.h>
#include <linux/sched.h>
#include <linux/scatterlist.h>
#include <asm/barrier.h>

/* SAL annotation stubs */
#define _In_
#define _Out_
#define _Inout_
#define _In_opt_
#define _Out_opt_
#define _Inout_opt_
#define _In_reads_(x)
#define _In_reads_bytes_(x)
#define _In_reads_bytes_opt_(x)
#define _Out_writes_(x)
#define _Out_writes_opt_(x)
#define _Inout_updates_(x)
#define _Inout_updates_bytes_opt_(x)

/* GCC natively supports __inline; do not redefine it (breaks asm_inline). */

#define C_ASSERT(expr)       _Static_assert((expr), #expr)
#define FIELD_OFFSET(t, f)   offsetof(t, f)
#define ARRAYSIZE(a)         ARRAY_SIZE(a)
#define UNREFERENCED_PARAMETER(x) ((void)(x))

/* Windows base types mapped to Linux kernel types */
typedef void                 VOID;
typedef void                *PVOID;
typedef const void          *PCVOID;
typedef u8                   UCHAR;
typedef u8                  *PUCHAR;
typedef s8                   CHAR;
typedef u16                  USHORT;
typedef u32                  ULONG;
typedef s32                  LONG;
typedef u64                  ULONGLONG;
typedef s64                  LONGLONG;
typedef u8                   UINT8;
typedef u16                  UINT16;
typedef u32                  UINT32;
typedef u64                  UINT64;
typedef s32                  INT32;
typedef s64                  INT64;
typedef size_t               SIZE_T;
typedef unsigned long        ULONG_PTR;
typedef u8                   BOOLEAN;
typedef s32                  NTSTATUS;
typedef void                *HANDLE;
typedef const __WCHAR_TYPE__ *PCWSTR;
typedef u64                  PFN_NUMBER;
typedef u64                 *PPFN_NUMBER;

#ifndef TRUE
#define TRUE  ((BOOLEAN)1)
#endif
#ifndef FALSE
#define FALSE ((BOOLEAN)0)
#endif

typedef union _LARGE_INTEGER {
    struct {
        u32 LowPart;
        s32 HighPart;
    };
    s64 QuadPart;
} LARGE_INTEGER, PHYSICAL_ADDRESS;

/* NTSTATUS codes (negative errno for errors, >= 0 for success/wait codes) */
#define STATUS_SUCCESS                ((NTSTATUS)0)
#define STATUS_WAIT_0                 ((NTSTATUS)0)
#define STATUS_WAIT_1                 ((NTSTATUS)1)
#define STATUS_TIMEOUT                ((NTSTATUS)258)
#define STATUS_UNSUCCESSFUL           ((NTSTATUS)-EIO)
#define STATUS_INVALID_PARAMETER      ((NTSTATUS)-EINVAL)
#define STATUS_INSUFFICIENT_RESOURCES ((NTSTATUS)-ENOMEM)
#define STATUS_DEVICE_NOT_READY       ((NTSTATUS)-EAGAIN)
#define STATUS_DEVICE_BUSY            ((NTSTATUS)-EBUSY)
#define STATUS_DEVICE_HARDWARE_ERROR  ((NTSTATUS)-EIO)
#define STATUS_NOT_SUPPORTED          ((NTSTATUS)-EOPNOTSUPP)
#define STATUS_ACCESS_VIOLATION       ((NTSTATUS)-EFAULT)
#define STATUS_IO_TIMEOUT             ((NTSTATUS)-ETIMEDOUT)
#define STATUS_BUFFER_TOO_SMALL       ((NTSTATUS)-EINVAL)
#define STATUS_NOT_FOUND              ((NTSTATUS)-ENOENT)

#define NT_SUCCESS(st) ((NTSTATUS)(st) >= 0)

/* Memory helpers */
#define RtlZeroMemory(dst, len)      memset((dst), 0, (len))
#define RtlCopyMemory(dst, src, len) memcpy((dst), (src), (len))

#define POOL_FLAG_NON_PAGED 0U

static inline PVOID ExAllocatePool2(ULONG flags, SIZE_T bytes, ULONG tag)
{
    (void)flags;
    (void)tag;
    if (!bytes)
        return NULL;
    return kvzalloc(bytes, GFP_KERNEL);
}

static inline VOID ExFreePoolWithTag(PVOID ptr, ULONG tag)
{
    (void)tag;
    kvfree(ptr);
}

/* MMIO & barriers */
static inline ULONG READ_REGISTER_ULONG(volatile ULONG *reg)
{
    return readl((const volatile void __iomem *)reg);
}

static inline VOID WRITE_REGISTER_ULONG(volatile ULONG *reg, ULONG val)
{
    writel(val, (volatile void __iomem *)reg);
}

#define KeMemoryBarrier()   mb()
#define _ReadWriteBarrier() barrier()
#define YieldProcessor()    cpu_relax()

/* Atomics */
static inline LONG InterlockedExchange(volatile LONG *target, LONG val)
{
    return xchg(target, val);
}

static inline LONG InterlockedCompareExchange(volatile LONG *dest, LONG exch, LONG comp)
{
    return cmpxchg(dest, comp, exch);
}

/* FAST_MUTEX -> struct mutex */
typedef struct mutex FAST_MUTEX;

static inline VOID ExInitializeFastMutex(FAST_MUTEX *m)
{
    mutex_init(m);
}

static inline VOID ExAcquireFastMutex(FAST_MUTEX *m)
{
    mutex_lock(m);
}

static inline VOID ExReleaseFastMutex(FAST_MUTEX *m)
{
    mutex_unlock(m);
}

/* IRQL & timing */
#define PASSIVE_LEVEL 0
#define APC_LEVEL     1
#define DISPATCH_LEVEL 2
#define KernelMode    0
#define UserMode      1
#define Executive     0
#define IO_NO_INCREMENT 0

static inline ULONG KeGetCurrentIrql(VOID)
{
    return PASSIVE_LEVEL;
}

static inline LARGE_INTEGER KeQueryPerformanceCounter(LARGE_INTEGER *freq)
{
    LARGE_INTEGER ret;
    if (freq)
        freq->QuadPart = 1000000000LL; /* 1 GHz (ns) */
    ret.QuadPart = (s64)ktime_get_ns();
    return ret;
}

static inline VOID KeStallExecutionProcessor(ULONG us)
{
    if (us > 2000U)
        mdelay(us / 1000U);
    else if (us > 0U)
        udelay(us);
}

static inline NTSTATUS KeDelayExecutionThread(int mode, BOOLEAN alertable, const LARGE_INTEGER *interval)
{
    s64 us;
    (void)mode;
    (void)alertable;
    if (!interval)
        return STATUS_SUCCESS;
    us = (interval->QuadPart < 0) ? (-interval->QuadPart / 10LL) : (interval->QuadPart / 10LL);
    if (us <= 0)
        return STATUS_SUCCESS;
    if (us >= 20000)
        msleep((unsigned int)((us + 999) / 1000));
    else
        usleep_range((unsigned long)us, (unsigned long)(us + 250));
    return STATUS_SUCCESS;
}

/* KEVENT & PKTHREAD with magic tags so KeWaitForSingleObject handles both */
#define GCL_PAL_MAGIC_EVENT  0x45564E54U
#define GCL_PAL_MAGIC_THREAD 0x54485244U
#define GCL_PAL_MAGIC_FW     0x4657494DU

typedef enum _EVENT_TYPE {
    NotificationEvent = 0,
    SynchronizationEvent = 1
} EVENT_TYPE;

typedef enum _WAIT_TYPE {
    WaitAll = 0,
    WaitAny = 1
} WAIT_TYPE;

typedef struct _KEVENT {
    u32 magic;
    bool manual_reset;
    bool signaled;
    spinlock_t lock;
    wait_queue_head_t wq;
} KEVENT;

typedef struct _GCL_KTHREAD {
    u32 magic;
    struct task_struct *task;
    struct completion exited;
    VOID (*fn)(PVOID);
    PVOID ctx;
    atomic_t refcnt;
} GCL_KTHREAD, *PKTHREAD;

static inline VOID KeInitializeEvent(KEVENT *ev, EVENT_TYPE type, BOOLEAN state)
{
    ev->magic = GCL_PAL_MAGIC_EVENT;
    ev->manual_reset = (type == NotificationEvent);
    ev->signaled = (state != FALSE);
    spin_lock_init(&ev->lock);
    init_waitqueue_head(&ev->wq);
}

static inline LONG KeSetEvent(KEVENT *ev, LONG inc, BOOLEAN wait)
{
    unsigned long flags;
    LONG prev;
    (void)inc;
    (void)wait;
    spin_lock_irqsave(&ev->lock, flags);
    prev = ev->signaled ? 1 : 0;
    ev->signaled = true;
    spin_unlock_irqrestore(&ev->lock, flags);
    if (ev->manual_reset)
        wake_up_all(&ev->wq);
    else
        wake_up(&ev->wq);
    return prev;
}

static inline VOID KeClearEvent(KEVENT *ev)
{
    unsigned long flags;
    spin_lock_irqsave(&ev->lock, flags);
    ev->signaled = false;
    spin_unlock_irqrestore(&ev->lock, flags);
}

static inline bool gcl_pal_try_consume_event(KEVENT *ev)
{
    unsigned long flags;
    bool hit = false;
    spin_lock_irqsave(&ev->lock, flags);
    if (ev->signaled) {
        hit = true;
        if (!ev->manual_reset)
            ev->signaled = false;
    }
    spin_unlock_irqrestore(&ev->lock, flags);
    return hit;
}

static inline unsigned long gcl_pal_timeout_jiffies(const LARGE_INTEGER *to)
{
    s64 us;
    if (!to)
        return MAX_SCHEDULE_TIMEOUT;
    if (to->QuadPart == 0)
        return 0;
    us = (to->QuadPart < 0) ? (-to->QuadPart / 10LL) : (to->QuadPart / 10LL);
    if (us <= 0)
        return 0;
    return usecs_to_jiffies((unsigned int)min_t(s64, us, (s64)UINT_MAX));
}

static inline NTSTATUS KeWaitForSingleObject(
    PVOID obj,
    int reason,
    int mode,
    BOOLEAN alertable,
    const LARGE_INTEGER *timeout)
{
    u32 magic;
    unsigned long jiff;
    (void)reason;
    (void)mode;
    (void)alertable;

    if (!obj)
        return STATUS_INVALID_PARAMETER;

    magic = *(const u32 *)obj;
    jiff = gcl_pal_timeout_jiffies(timeout);

    if (magic == GCL_PAL_MAGIC_THREAD) {
        GCL_KTHREAD *kt = (GCL_KTHREAD *)obj;
        if (!timeout) {
            wait_for_completion(&kt->exited);
            return STATUS_SUCCESS;
        }
        return wait_for_completion_timeout(&kt->exited, jiff) ? STATUS_SUCCESS : STATUS_TIMEOUT;
    }

    if (magic == GCL_PAL_MAGIC_EVENT) {
        KEVENT *ev = (KEVENT *)obj;
        if (gcl_pal_try_consume_event(ev))
            return STATUS_SUCCESS;
        if (timeout && timeout->QuadPart == 0)
            return STATUS_TIMEOUT;
        if (!timeout) {
            wait_event(ev->wq, gcl_pal_try_consume_event(ev));
            return STATUS_SUCCESS;
        }
        return wait_event_timeout(ev->wq, gcl_pal_try_consume_event(ev), jiff)
            ? STATUS_SUCCESS : STATUS_TIMEOUT;
    }

    return STATUS_INVALID_PARAMETER;
}

static inline NTSTATUS KeWaitForMultipleObjects(
    ULONG count,
    PVOID objects[],
    WAIT_TYPE waitType,
    int reason,
    int mode,
    BOOLEAN alertable,
    const LARGE_INTEGER *timeout,
    PVOID waitBlockArray)
{
    unsigned long deadline;
    bool has_to = (timeout != NULL);
    (void)waitType;
    (void)reason;
    (void)mode;
    (void)alertable;
    (void)waitBlockArray;

    if (count == 0 || !objects)
        return STATUS_INVALID_PARAMETER;

    deadline = has_to ? (jiffies + gcl_pal_timeout_jiffies(timeout)) : 0;

    for (;;) {
        ULONG i;
        /* Check StopEvent (index 1) first if count >= 2, then WorkEvent (index 0) */
        for (i = 0; i < count; i++) {
            KEVENT *ev = (KEVENT *)objects[i];
            if (ev && ev->magic == GCL_PAL_MAGIC_EVENT && gcl_pal_try_consume_event(ev))
                return (NTSTATUS)(STATUS_WAIT_0 + i);
        }
        if (has_to && time_after_eq(jiffies, deadline))
            return STATUS_TIMEOUT;

        /* Wait briefly on event 0 (WorkEvent) so StopEvent is also noticed promptly */
        {
            KEVENT *ev0 = (KEVENT *)objects[0];
            KEVENT *ev1 = (count > 1) ? (KEVENT *)objects[1] : NULL;
            unsigned long slice = msecs_to_jiffies(10);
            if (has_to) {
                long rem = (long)(deadline - jiffies);
                if (rem <= 0)
                    return STATUS_TIMEOUT;
                if ((unsigned long)rem < slice)
                    slice = (unsigned long)rem;
            }
            if (ev0 && ev0->magic == GCL_PAL_MAGIC_EVENT) {
                wait_event_timeout(ev0->wq,
                    READ_ONCE(ev0->signaled) || (ev1 && READ_ONCE(ev1->signaled)),
                    slice);
            } else {
                schedule_timeout_uninterruptible(slice);
            }
        }
    }
}

/* System threads */
#define THREAD_ALL_ACCESS 0U

static inline int gcl_pal_kthread_trampoline(void *arg)
{
    GCL_KTHREAD *kt = (GCL_KTHREAD *)arg;
    kt->fn(kt->ctx);
    complete_all(&kt->exited);
    if (atomic_dec_and_test(&kt->refcnt))
        kfree(kt);
    return 0;
}

static inline NTSTATUS PsCreateSystemThread(
    HANDLE *threadHandle,
    ULONG desiredAccess,
    PVOID objAttr,
    HANDLE procHandle,
    PVOID clientId,
    VOID (*startRoutine)(PVOID),
    PVOID startContext)
{
    GCL_KTHREAD *kt;
    struct task_struct *t;
    (void)desiredAccess;
    (void)objAttr;
    (void)procHandle;
    (void)clientId;

    kt = kzalloc(sizeof(*kt), GFP_KERNEL);
    if (!kt)
        return STATUS_INSUFFICIENT_RESOURCES;

    kt->magic = GCL_PAL_MAGIC_THREAD;
    kt->fn = startRoutine;
    kt->ctx = startContext;
    init_completion(&kt->exited);
    atomic_set(&kt->refcnt, 2); /* 1 for handle + 1 for running thread */

    t = kthread_run(gcl_pal_kthread_trampoline, kt, "gcl_hw_worker");
    if (IS_ERR(t)) {
        kfree(kt);
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    kt->task = t;
    *threadHandle = (HANDLE)kt;
    return STATUS_SUCCESS;
}

static inline VOID PsTerminateSystemThread(NTSTATUS exitStatus)
{
    (void)exitStatus;
    /* Trampoline completes kt->exited right after StartRoutine returns */
}

static inline NTSTATUS ObReferenceObjectByHandle(
    HANDLE handle,
    ULONG access,
    PVOID objType,
    int mode,
    PVOID *objectOut,
    PVOID handleInfo)
{
    GCL_KTHREAD *kt = (GCL_KTHREAD *)handle;
    (void)access;
    (void)objType;
    (void)mode;
    (void)handleInfo;
    if (!kt || kt->magic != GCL_PAL_MAGIC_THREAD)
        return STATUS_INVALID_PARAMETER;
    atomic_inc(&kt->refcnt);
    *objectOut = kt;
    return STATUS_SUCCESS;
}

static inline VOID ObDereferenceObject(PVOID obj)
{
    GCL_KTHREAD *kt = (GCL_KTHREAD *)obj;
    if (!kt)
        return;
    if (kt->magic == GCL_PAL_MAGIC_THREAD) {
        if (atomic_dec_and_test(&kt->refcnt))
            kfree(kt);
    }
}

/* WDF DMA & Device stubs */
typedef struct pci_dev *WDFDEVICE;
typedef struct device  *WDFDMAENABLER;
#define WDF_NO_OBJECT_ATTRIBUTES NULL

typedef struct _GCL_DMA_HANDLE {
    struct device *dev;
    void *cpu;
    dma_addr_t dma;
    size_t bytes;
} GCL_DMA_HANDLE, *WDFCOMMONBUFFER;

static inline NTSTATUS WdfCommonBufferCreate(
    WDFDMAENABLER enabler,
    SIZE_T length,
    PVOID attrs,
    WDFCOMMONBUFFER *out)
{
    GCL_DMA_HANDLE *h;
    (void)attrs;
    if (!enabler || !length || !out)
        return STATUS_INVALID_PARAMETER;
    h = kzalloc(sizeof(*h), GFP_KERNEL);
    if (!h)
        return STATUS_INSUFFICIENT_RESOURCES;
    h->dev = enabler;
    h->bytes = length;
    h->cpu = dma_alloc_coherent(enabler, length, &h->dma, GFP_KERNEL);
    if (!h->cpu) {
        kfree(h);
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    *out = h;
    return STATUS_SUCCESS;
}

static inline PVOID WdfCommonBufferGetAlignedVirtualAddress(WDFCOMMONBUFFER h)
{
    return h ? h->cpu : NULL;
}

static inline PHYSICAL_ADDRESS WdfCommonBufferGetAlignedLogicalAddress(WDFCOMMONBUFFER h)
{
    PHYSICAL_ADDRESS pa;
    pa.QuadPart = h ? (s64)h->dma : 0LL;
    return pa;
}

static inline VOID WdfObjectDelete(WDFCOMMONBUFFER h)
{
    if (!h)
        return;
    if (h->cpu && h->dev)
        dma_free_coherent(h->dev, h->bytes, h->cpu, h->dma);
    kfree(h);
}

/* PCI Bus Interface */
#define PCI_WHICHSPACE_CONFIG 0U

typedef struct _BUS_INTERFACE_STANDARD {
    void *Context;
    ULONG (*GetBusData)(void *ctx, ULONG which, void *buf, ULONG offset, ULONG len);
    ULONG (*SetBusData)(void *ctx, ULONG which, void *buf, ULONG offset, ULONG len);
} BUS_INTERFACE_STANDARD;

static inline ULONG gcl_pal_pci_get_bus_data(void *ctx, ULONG which, void *buf, ULONG offset, ULONG len)
{
    struct pci_dev *pdev = (struct pci_dev *)ctx;
    u8 *p = (u8 *)buf;
    ULONG done = 0;
    (void)which;
    if (!pdev || !buf)
        return 0;
    while (done < len) {
        ULONG rem = len - done;
        ULONG pos = offset + done;
        if (rem >= 4 && (pos & 3) == 0) {
            u32 v = 0;
            if (pci_read_config_dword(pdev, (int)pos, &v))
                return done;
            memcpy(p + done, &v, 4);
            done += 4;
        } else if (rem >= 2 && (pos & 1) == 0) {
            u16 v = 0;
            if (pci_read_config_word(pdev, (int)pos, &v))
                return done;
            memcpy(p + done, &v, 2);
            done += 2;
        } else {
            u8 v = 0;
            if (pci_read_config_byte(pdev, (int)pos, &v))
                return done;
            p[done] = v;
            done += 1;
        }
    }
    return done;
}

static inline ULONG gcl_pal_pci_set_bus_data(void *ctx, ULONG which, void *buf, ULONG offset, ULONG len)
{
    struct pci_dev *pdev = (struct pci_dev *)ctx;
    const u8 *p = (const u8 *)buf;
    ULONG done = 0;
    (void)which;
    if (!pdev || !buf)
        return 0;
    while (done < len) {
        ULONG rem = len - done;
        ULONG pos = offset + done;
        if (rem >= 4 && (pos & 3) == 0) {
            u32 v;
            memcpy(&v, p + done, 4);
            if (pci_write_config_dword(pdev, (int)pos, v))
                return done;
            done += 4;
        } else if (rem >= 2 && (pos & 1) == 0) {
            u16 v;
            memcpy(&v, p + done, 2);
            if (pci_write_config_word(pdev, (int)pos, v))
                return done;
            done += 2;
        } else {
            if (pci_write_config_byte(pdev, (int)pos, p[done]))
                return done;
            done += 1;
        }
    }
    return done;
}

/* MDL / User page pinning for UVA & pipelined H2D/D2H */
#define IoReadAccess   0
#define IoWriteAccess  1
#define IoModifyAccess 2

typedef struct _GCL_LINUX_MDL {
    struct device *dev;
    unsigned long uaddr;
    size_t bytes;
    unsigned long nr_pages;
    struct page **pages;
    u64 *pfns;
    dma_addr_t *dma_addrs;
    bool locked;
    bool write;
    enum dma_data_direction dir;
} GCL_LINUX_MDL, MDL, *PMDL;

#define ADDRESS_AND_SIZE_TO_SPAN_PAGES(va, len) \
    ((ULONG)(((((unsigned long)(va)) & ~PAGE_MASK) + (size_t)(len) + PAGE_SIZE - 1UL) >> PAGE_SHIFT))

static inline PVOID MmGetMdlVirtualAddress(PMDL mdl)
{
    return mdl ? (PVOID)mdl->uaddr : NULL;
}

static inline ULONG MmGetMdlByteCount(PMDL mdl)
{
    return mdl ? (ULONG)mdl->bytes : 0U;
}

static inline PPFN_NUMBER MmGetMdlPfnArray(PMDL mdl)
{
    return mdl ? mdl->pfns : NULL;
}

static inline PMDL IoAllocateMdl(PVOID va, ULONG len, BOOLEAN sec, BOOLEAN charge, PVOID irp)
{
    GCL_LINUX_MDL *m;
    (void)sec;
    (void)charge;
    (void)irp;
    if (!len)
        return NULL;
    m = kzalloc(sizeof(*m), GFP_KERNEL);
    if (!m)
        return NULL;
    m->uaddr = (unsigned long)va;
    m->bytes = (size_t)len;
    m->nr_pages = ADDRESS_AND_SIZE_TO_SPAN_PAGES(va, len);
    return m;
}

static inline NTSTATUS gcl_pal_lock_mdl(struct device *dev, PMDL mdl, int access)
{
    unsigned long start;
    long pinned;
    unsigned long i;
    unsigned int gup_flags;

    if (!mdl || !mdl->nr_pages)
        return STATUS_INVALID_PARAMETER;

    mdl->pages = kvcalloc(mdl->nr_pages, sizeof(struct page *), GFP_KERNEL);
    mdl->pfns = kvcalloc(mdl->nr_pages, sizeof(u64), GFP_KERNEL);
    mdl->dma_addrs = kvcalloc(mdl->nr_pages, sizeof(dma_addr_t), GFP_KERNEL);
    if (!mdl->pages || !mdl->pfns || !mdl->dma_addrs) {
        kvfree(mdl->pages);
        kvfree(mdl->pfns);
        kvfree(mdl->dma_addrs);
        mdl->pages = NULL;
        mdl->pfns = NULL;
        mdl->dma_addrs = NULL;
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    mdl->dev = dev;
    mdl->write = (access != IoReadAccess);
    mdl->dir = (access == IoReadAccess) ? DMA_TO_DEVICE :
               (access == IoWriteAccess) ? DMA_FROM_DEVICE : DMA_BIDIRECTIONAL;
    gup_flags = mdl->write ? FOLL_WRITE : 0U;
    start = mdl->uaddr & PAGE_MASK;

    pinned = pin_user_pages_fast(start, (int)mdl->nr_pages, gup_flags, mdl->pages);
    if (pinned < 0 || (unsigned long)pinned != mdl->nr_pages) {
        if (pinned > 0)
            unpin_user_pages(mdl->pages, (unsigned long)pinned);
        kvfree(mdl->pages);
        kvfree(mdl->pfns);
        kvfree(mdl->dma_addrs);
        mdl->pages = NULL;
        mdl->pfns = NULL;
        mdl->dma_addrs = NULL;
        return STATUS_ACCESS_VIOLATION;
    }

    for (i = 0; i < mdl->nr_pages; i++) {
        if (dev) {
            dma_addr_t da = dma_map_page(dev, mdl->pages[i], 0, PAGE_SIZE, mdl->dir);
            if (dma_mapping_error(dev, da)) {
                while (i-- > 0)
                    dma_unmap_page(dev, mdl->dma_addrs[i], PAGE_SIZE, mdl->dir);
                unpin_user_pages(mdl->pages, mdl->nr_pages);
                kvfree(mdl->pages);
                kvfree(mdl->pfns);
                kvfree(mdl->dma_addrs);
                mdl->pages = NULL;
                mdl->pfns = NULL;
                mdl->dma_addrs = NULL;
                return STATUS_INSUFFICIENT_RESOURCES;
            }
            mdl->dma_addrs[i] = da;
            mdl->pfns[i] = ((u64)da) >> PAGE_SHIFT;
        } else {
            mdl->pfns[i] = (u64)page_to_pfn(mdl->pages[i]);
        }
    }

    mdl->locked = true;
    return STATUS_SUCCESS;
}

static inline VOID MmUnlockPages(PMDL mdl)
{
    unsigned long i;
    if (!mdl || !mdl->locked)
        return;
    if (mdl->dev && mdl->dma_addrs) {
        for (i = 0; i < mdl->nr_pages; i++)
            dma_unmap_page(mdl->dev, mdl->dma_addrs[i], PAGE_SIZE, mdl->dir);
    }
    if (mdl->pages)
        unpin_user_pages_dirty_lock(mdl->pages, mdl->nr_pages, mdl->write);
    mdl->locked = false;
}

static inline VOID IoFreeMdl(PMDL mdl)
{
    if (!mdl)
        return;
    if (mdl->locked)
        MmUnlockPages(mdl);
    kvfree(mdl->pages);
    kvfree(mdl->pfns);
    kvfree(mdl->dma_addrs);
    kfree(mdl);
}

/* Safe userspace copy helpers for GclHwCopyVram */
static inline NTSTATUS gcl_pal_copy_from_user(void *dst, const void *user_src, size_t len)
{
    if (copy_from_user(dst, (const void __user *)user_src, len) != 0)
        return STATUS_ACCESS_VIOLATION;
    return STATUS_SUCCESS;
}

static inline NTSTATUS gcl_pal_copy_to_user(void *user_dst, const void *src, size_t len)
{
    if (copy_to_user((void __user *)user_dst, src, len) != 0)
        return STATUS_ACCESS_VIOLATION;
    return STATUS_SUCCESS;
}

/* Firmware loading via request_firmware() backing ZwCreateFile/Query/Read/Close */
extern struct device *g_gcl_fw_dev;

typedef struct _UNICODE_STRING {
    PCWSTR Buffer;
} UNICODE_STRING;

typedef struct _OBJECT_ATTRIBUTES {
    UNICODE_STRING *ObjectName;
} OBJECT_ATTRIBUTES;

typedef struct _IO_STATUS_BLOCK {
    NTSTATUS Status;
    SIZE_T Information;
} IO_STATUS_BLOCK;

typedef struct _FILE_STANDARD_INFORMATION {
    LARGE_INTEGER EndOfFile;
} FILE_STANDARD_INFORMATION;

typedef struct _GCL_FW_HANDLE {
    u32 magic;
    const struct firmware *fw;
} GCL_FW_HANDLE;

#define OBJ_CASE_INSENSITIVE        0U
#define OBJ_KERNEL_HANDLE           0U
#define GENERIC_READ                0U
#define FILE_ATTRIBUTE_NORMAL       0U
#define FILE_SHARE_READ             0U
#define FILE_OPEN                   0U
#define FILE_SYNCHRONOUS_IO_NONALERT 0U
#define FileStandardInformation     0U

static inline VOID RtlInitUnicodeString(UNICODE_STRING *us, PCWSTR str)
{
    us->Buffer = str;
}

static inline VOID InitializeObjectAttributes(OBJECT_ATTRIBUTES *oa, UNICODE_STRING *name, ULONG attrs, HANDLE root, PVOID sd)
{
    (void)attrs;
    (void)root;
    (void)sd;
    oa->ObjectName = name;
}

static inline NTSTATUS ZwCreateFile(
    HANDLE *fileHandle,
    ULONG access,
    OBJECT_ATTRIBUTES *oa,
    IO_STATUS_BLOCK *iosb,
    LARGE_INTEGER *allocSize,
    ULONG fileAttrs,
    ULONG shareAccess,
    ULONG createDisp,
    ULONG createOpts,
    PVOID eaBuf,
    ULONG eaLen)
{
    const __WCHAR_TYPE__ *wpath;
    const __WCHAR_TYPE__ *base;
    char fw_name[128];
    size_t i = 0;
    GCL_FW_HANDLE *fh;
    int rc;

    (void)access; (void)allocSize; (void)fileAttrs;
    (void)shareAccess; (void)createDisp; (void)createOpts;
    (void)eaBuf; (void)eaLen;

    if (!fileHandle || !oa || !oa->ObjectName || !oa->ObjectName->Buffer || !g_gcl_fw_dev)
        return STATUS_INVALID_PARAMETER;

    wpath = oa->ObjectName->Buffer;
    base = wpath;
    while (*wpath) {
        if (*wpath == (__WCHAR_TYPE__)'\\' || *wpath == (__WCHAR_TYPE__)'/')
            base = wpath + 1;
        wpath++;
    }

    i = strscpy(fw_name, "nvidia/ga102/gsp/", sizeof(fw_name));
    while (*base && i + 1 < sizeof(fw_name)) {
        fw_name[i++] = (char)(*base & 0x7f);
        base++;
    }
    fw_name[i] = '\0';

    fh = kzalloc(sizeof(*fh), GFP_KERNEL);
    if (!fh)
        return STATUS_INSUFFICIENT_RESOURCES;
    fh->magic = GCL_PAL_MAGIC_FW;

    rc = request_firmware(&fh->fw, fw_name, g_gcl_fw_dev);
    if (rc != 0 || !fh->fw) {
        pr_err("gcl_kmd: request_firmware(%s) failed: %d\n", fw_name, rc);
        kfree(fh);
        return STATUS_NOT_FOUND;
    }

    if (iosb) {
        iosb->Status = STATUS_SUCCESS;
        iosb->Information = 0;
    }
    *fileHandle = (HANDLE)fh;
    return STATUS_SUCCESS;
}

static inline NTSTATUS ZwQueryInformationFile(
    HANDLE h,
    IO_STATUS_BLOCK *iosb,
    PVOID fileInfo,
    ULONG len,
    int infoClass)
{
    GCL_FW_HANDLE *fh = (GCL_FW_HANDLE *)h;
    FILE_STANDARD_INFORMATION *fsi = (FILE_STANDARD_INFORMATION *)fileInfo;
    (void)len;
    (void)infoClass;
    if (!fh || fh->magic != GCL_PAL_MAGIC_FW || !fh->fw || !fsi)
        return STATUS_INVALID_PARAMETER;
    fsi->EndOfFile.QuadPart = (s64)fh->fw->size;
    if (iosb) {
        iosb->Status = STATUS_SUCCESS;
        iosb->Information = sizeof(*fsi);
    }
    return STATUS_SUCCESS;
}

static inline NTSTATUS ZwReadFile(
    HANDLE h,
    HANDLE ev,
    PVOID apc,
    PVOID apcCtx,
    IO_STATUS_BLOCK *iosb,
    PVOID buf,
    ULONG len,
    LARGE_INTEGER *byteOff,
    ULONG *key)
{
    GCL_FW_HANDLE *fh = (GCL_FW_HANDLE *)h;
    size_t cp;
    (void)ev; (void)apc; (void)apcCtx; (void)byteOff; (void)key;
    if (!fh || fh->magic != GCL_PAL_MAGIC_FW || !fh->fw || !buf)
        return STATUS_INVALID_PARAMETER;
    cp = min_t(size_t, (size_t)len, fh->fw->size);
    memcpy(buf, fh->fw->data, cp);
    if (iosb) {
        iosb->Status = STATUS_SUCCESS;
        iosb->Information = cp;
    }
    return STATUS_SUCCESS;
}

static inline NTSTATUS ZwClose(HANDLE h)
{
    u32 magic;
    if (!h)
        return STATUS_SUCCESS;
    magic = *(const u32 *)h;
    if (magic == GCL_PAL_MAGIC_FW) {
        GCL_FW_HANDLE *fh = (GCL_FW_HANDLE *)h;
        if (fh->fw)
            release_firmware(fh->fw);
        kfree(fh);
    } else if (magic == GCL_PAL_MAGIC_THREAD) {
        GCL_KTHREAD *kt = (GCL_KTHREAD *)h;
        if (atomic_dec_and_test(&kt->refcnt))
            kfree(kt);
    }
    return STATUS_SUCCESS;
}

#endif /* GCL_LINUX_PAL_H */
