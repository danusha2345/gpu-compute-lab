// SPDX-License-Identifier: GPL-2.0-only
// EDU PCI transport. Only registered on the isolated lab bus by explicit opt-in.
#include <linux/completion.h>
#include <linux/dma-mapping.h>
#include <linux/fs.h>
#include <linux/firmware.h>
#include <linux/interrupt.h>
#include <linux/iopoll.h>
#include <linux/kref.h>
#include <linux/miscdevice.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/pci.h>
#include <linux/random.h>
#include <linux/slab.h>
#include <linux/sizes.h>
#include <linux/uaccess.h>
#include "gcl_ffi.h"

#ifndef PCI_IRQ_INTX
#define PCI_IRQ_INTX PCI_IRQ_LEGACY
#endif

#define BLOCK 4096
#define GUARD 128
#define ALLOC (BLOCK + 2 * GUARD)
#define RUN 0x98
#define IRQ_DMA 0x100

static bool boot_lab;
module_param(boot_lab, bool, 0444);
MODULE_PARM_DESC(boot_lab, "EDU guest only: integrated image and queue lifetime");
static unsigned int gsp_lab;
module_param(gsp_lab, uint, 0444);
MODULE_PARM_DESC(gsp_lab, "EDU guest only: 1 exchange, 2 checksum fault, 3 late reply");
static bool edu, edu_timeout, radix_lab, radix_partial;
static bool edu_peer;
module_param(edu_peer, bool, 0444);
MODULE_PARM_DESC(edu_peer, "QEMU only: VGA BAR0 -> EDU local memory -> disjoint VGA BAR0");
bool gcl_edu_peer_requested(void)
{
    return edu_peer;
}
module_param(radix_lab, bool, 0444);
module_param(radix_partial, bool, 0444);
MODULE_PARM_DESC(radix_lab, "Read back pinned GSP pages as inert data on the virtual EDU device");
MODULE_PARM_DESC(radix_partial, "Stop EDU radix page allocation after 24 pages");
module_param(edu, bool, 0444);
module_param(edu_timeout, bool, 0444);
MODULE_PARM_DESC(edu, "Enable only the QEMU EDU DMA controller in slot 05 with lab=1");
MODULE_PARM_DESC(edu_timeout, "Simulate a lost wait after the first EDU command");
extern int gcl_edu_run(void *, const u64 *, size_t, u64, u64, u64, u64 *);

struct edu_buffer {
    u8 *cpu;
    dma_addr_t dma;
};
struct edu_device {
    struct kref refs;
    struct miscdevice misc;
    void __iomem *bar;
    struct edu_buffer tx, rx;
    struct mutex lock;
    struct completion done;
    atomic_t irqs;
    u64 issued, verified;
    int status;
    bool live, lost_wait;
};
struct edu_file {
    struct edu_device *device;
    struct mutex lock;
    u64 previous;
    size_t pending;
    loff_t pos;
    struct {
        u64 header[4];
        u8 payload[BLOCK];
    } reply;
};

static irqreturn_t edu_irq(int irq, void *data)
{
    struct edu_device *d = data;
    u32 bits = readl(d->bar + 0x24);

    if (!(bits & IRQ_DMA))
        return IRQ_NONE;
    writel(IRQ_DMA, d->bar + 0x64);
    readl(d->bar + 0x24);
    atomic_inc(&d->irqs);
    complete(&d->done);
    return IRQ_HANDLED;
}

int gcl_edu_transfer(void *ctx, u64 src, u64 dst, u64 bytes, u32 cmd)
{
    struct edu_device *d = ctx;

    if (readl(d->bar + RUN) & 1)
        return -EIO;
    reinit_completion(&d->done);
    writeq(src, d->bar + 0x80);
    writeq(dst, d->bar + 0x88);
    writeq(bytes, d->bar + 0x90);
    d->issued++;
    dma_wmb();
    writel(cmd, d->bar + RUN);
    readl(d->bar + RUN);
    if (edu_timeout || d->lost_wait || !wait_for_completion_timeout(&d->done, msecs_to_jiffies(1500)))
        return -ETIMEDOUT;
    if ((readl(d->bar + RUN) & 1) || (u64)atomic_read(&d->irqs) != d->issued)
        return -EIO;
    dma_rmb();
    return 0;
}

extern int gcl_edu_peer_span(u32 which, u64 *out);
extern int gcl_edu_peer_submit(void *ctx, u64 page, u32 which);

/* The EDU default 28-bit address mask silently aliases high addresses.
 * Before any outbound peer write, prove that a high-address read sees a
 * fresh challenge. The scratch destination of this separate probe is below
 * 256 MiB even with the smaller mask. Never accept a remapped VGA address.
 * During the actual paired commands only the two devices carry the data. */
int gcl_edu_peer_test(struct pci_dev *p, void *ctx, void __iomem *page, u64 phys)
{
    struct edu_device *d = ctx;
    u8 *saved, *want = d->tx.cpu + GUARD, *got = d->rx.cpu + GUARD;
    dma_addr_t scratch = d->rx.dma + GUARD, addr;
    unsigned int i, j;
    u32 busy;
    u64 total = 0;
    int rc = -EIO;

    if (scratch > SZ_256M - 64)
        return -ERANGE;
    saved = kmalloc(BLOCK, GFP_KERNEL);
    if (!saved)
        return -ENOMEM;
    addr = dma_map_resource(&p->dev, phys, BLOCK, DMA_BIDIRECTIONAL, 0);
    if (dma_mapping_error(&p->dev, addr))
        goto free;
    if (addr != phys)
        goto unmap;
    memcpy_fromio(saved, page, BLOCK);
    get_random_bytes(want, 64);
    memset(got, 0, 64);
    memcpy_toio(page, want, 64);
    readl(page);
    rc = gcl_edu_transfer(ctx, addr, 0x40000, 64, 5);
    if (!rc)
        rc = gcl_edu_transfer(ctx, 0x40000, scratch, 64, 7);
    if (rc)
        goto restore;
    if (memcmp(want, got, 64)) {
        dev_err(&p->dev, "GCL_EDU_PEER_REJECT address_probe peer_writes=0\n");
        rc = -ERANGE;
        goto restore;
    }
    for (i = 0; i < 4; i++) {
        u64 span[4];

        rc = gcl_edu_peer_span(i, span);
        if (rc)
            goto restore;
        /* Poison the destination with the inverse of every source byte.
         * Check both payloads and every untouched byte after each pair. */
        get_random_bytes(want, BLOCK);
        for (j = 0; j < span[3]; j++)
            want[span[2] + j] = ~want[span[0] + j];
        memcpy_toio(page, want, BLOCK);
        readl(page);
        rc = gcl_edu_peer_submit(ctx, addr, i);
        if (rc)
            goto restore;
        memcpy_fromio(got, page, BLOCK);
        memcpy(want + span[2], want + span[0], span[3]);
        if (memcmp(got, want, BLOCK)) {
            rc = -EIO;
            goto restore;
        }
        total += span[3];
    }
restore:
    if (rc) {
        pci_clear_master(p);
        if (readl_poll_timeout(d->bar + RUN, busy, !(busy & 1), 500, 2000000)) {
            dev_err(&p->dev, "GCL_EDU_PEER_STALLED discard virtual machine\n");
            kfree(saved);
            return -ETIMEDOUT;
        }
    }
    memcpy_toio(page, saved, BLOCK);
    memcpy_fromio(got, page, BLOCK);
    if (memcmp(saved, got, BLOCK))
        rc = -EIO;
    if (!rc) {
        d->verified = total;
        dev_info(&p->dev, "GCL_EDU_PEER_OK cases=4 bytes=%llu descriptors=%llu restored=1 host_staging=0\n",
                 total, d->issued - 2);
    }
unmap:
    dma_unmap_resource(&p->dev, addr, BLOCK, DMA_BIDIRECTIONAL, 0);
free:
    kfree(saved);
    return rc;
}

/* Test real Linux DMA mappings with a virtual device. The opaque GSP file
 * is test data. The EDU driver never executes it, and never binds a GPU. */
#define RX_TABLES 21
#define RX_IMAGE 9288
#define RX_TOTAL (RX_TABLES + RX_IMAGE)
struct gcl_radix_workspace {
    u64 dma[RX_TOTAL];
    __le64 tables[RX_TABLES][512];
    u64 seen[32768];
    size_t signature;
};
#define GCL_STAGE_PAGES 7
struct gcl_wpr_request {
    u64 fb, vga_start, staging, mask;
    __le64 metadata[512];
};
extern size_t gcl_ga10x_radix(const u8 *, size_t, struct gcl_radix_workspace *, size_t, u64);
extern u64 gcl_ga10x_wpr(const struct gcl_radix_workspace *, struct gcl_wpr_request *,
                         const u8 *, size_t);

/* Compare virtual DMA readback against independent host memory. The pages
 * have already been allocated and indexed by the kernel. No value obtained
 * from device memory is ever used as a DMA command address. */
static int edu_check_page(struct edu_device *d, dma_addr_t src, const void *expected)
{
    int rc;
    u8 *rx = d->rx.cpu + GUARD;

    memset(rx, 0xa5, BLOCK);
    dma_wmb();
    rc = gcl_edu_transfer(d, src, 0x40000, BLOCK, 5);
    if (!rc)
        rc = gcl_edu_transfer(d, 0x40000, d->rx.dma + GUARD, BLOCK, 7);
    if (!rc && memcmp(rx, expected, BLOCK))
        rc = -EILSEQ;
    return rc;
}

/* R535 guest transport. One coherent allocation per fixture. Rust never
 * borrows it across an external operation. All offsets are checked here,
 * including those generated by our own queue planner. */
#define GSP_PAGES 179
#define GSP_BYTES (GSP_PAGES * BLOCK)
#define GSP_CMD (51 * BLOCK)
#define GSP_MSG (115 * BLOCK)
#define GSP_SCRATCH (22 * BLOCK)

struct edu_bus {
    struct edu_device *device;
    bool corrupt;
    bool launched;
    u32 fault, mask, tpcs, regions;
    u64 candidate, free_bytes, table_pages, copied;
    u64 posted, retired, payload, fence;
    unsigned int snapshots;
    dma_addr_t metadata;
    u8 *cpu;
    dma_addr_t dma;
};

extern int gcl_gsp_init(u8 *, size_t, u64, u64);
extern int gcl_gsp_lab(void *, u32, u8 *, size_t);

static bool gsp_cursor(size_t pos)
{
    return pos == GSP_CMD + 16 || pos == GSP_CMD + 32 ||
           pos == GSP_MSG + 16 || pos == GSP_MSG + 32;
}

u32 gcl_gsp_load(void *ctx, size_t pos)
{
    struct edu_bus *b = ctx;
    u32 value;

    if (!IS_ALIGNED(pos, sizeof(u32)) ||
        !((pos >= GSP_CMD && pos <= GSP_CMD + 32) ||
          (pos >= GSP_MSG && pos <= GSP_MSG + 32)))
        return U32_MAX;
    value = le32_to_cpu(READ_ONCE(*(__le32 *)(b->cpu + pos)));
    dma_rmb();
    return value;
}

void gcl_gsp_publish(void *ctx, size_t pos, u32 value)
{
    struct edu_bus *b = ctx;

    if (!gsp_cursor(pos) || value >= 63)
        return;
    /* Finish writes before advancing a producer and finish reads before
     * giving consumed pages back. No physical GPU doorbell in this lab. */
    mb();
    WRITE_ONCE(*(__le32 *)(b->cpu + pos), cpu_to_le32(value));
}

u64 gcl_gsp_time(void)
{
    return ktime_get_ns();
}

/* CPU prepares CMD and consumes MSG. The guest firmware stand-in does
 * the opposite through two EDU transfers per page. Cursor access remains
 * on the CPU for both endpoints. No DMA address comes from a packet. */
int gcl_gsp_copy(void *ctx, size_t off, u8 *data, bool write)
{
    struct edu_bus *b = ctx;
    struct edu_device *d = b->device;
    int rc;

    if (!IS_ALIGNED(off, BLOCK) || off <= GSP_CMD || off == GSP_MSG ||
        off > GSP_BYTES - BLOCK)
        return -EINVAL;
    if (write && off < GSP_MSG) {
        if (b->fault == 12 && off == GSP_CMD + 2 * BLOCK)
            return -EIO;
        memcpy(b->cpu + off, data, BLOCK);
        return 0;
    }
    if (!write && off > GSP_MSG) {
        memcpy(data, b->cpu + off, BLOCK);
        return 0;
    }
    if (write) {
        memcpy(d->tx.cpu + GUARD, data, BLOCK);
        if (b->corrupt)
            d->tx.cpu[GUARD + 80] ^= 1;
        rc = gcl_edu_transfer(d, d->tx.dma + GUARD, 0x40000, BLOCK, 5);
        if (!rc)
            rc = gcl_edu_transfer(d, 0x40000, b->dma + off, BLOCK, 7);
        return rc;
    }
    memset(d->rx.cpu + GUARD, 0xa5, BLOCK);
    rc = gcl_edu_transfer(d, b->dma + off, 0x40000, BLOCK, 5);
    if (!rc)
        rc = gcl_edu_transfer(d, 0x40000, d->rx.dma + GUARD, BLOCK, 7);
    if (!rc)
        memcpy(data, d->rx.cpu + GUARD, BLOCK);
    return rc;
}

/* One owner per EDU PCI function. The cold image, staging and queue
 * allocations remain live together until Rust has confirmed an idle bus.
 * Only the two small command bounce buffers belong to the outer probe. */
struct edu_boot {
    struct pci_dev *pdev;
    struct edu_device *d;
    struct edu_bus bus;
    const struct firmware *fw, *loader;
    struct gcl_radix_workspace *w;
    struct gcl_wpr_request *req;
    void **cpu;
    u8 *stage, *scratch;
    dma_addr_t stage_dma;
    size_t offset;
    unsigned int n, pages, released;
    u64 first_reserved, before;
    bool quarantine;
};

extern int gcl_boot_lab(void *);
extern int gcl_ga10x_link(struct gcl_radix_workspace *, u64, u64, u64, const __le64 *);
extern int gcl_gsp_exchange(void *, u8 *, size_t, u64, u32, u64);

static int edu_image(struct edu_boot *s, bool partial)
{
    int rc = gcl_ga10x_reference(&s->pdev->dev, &s->fw, &s->loader);

    if (rc)
        return rc;
    s->w = kvzalloc(sizeof(*s->w), GFP_KERNEL);
    s->cpu = kvcalloc(RX_TOTAL, sizeof(*s->cpu), GFP_KERNEL);
    s->req = kvzalloc(sizeof(*s->req), GFP_KERNEL);
    if (!s->w || !s->cpu || !s->req)
        return -ENOMEM;
    for (; s->n < RX_TOTAL; s->n++) {
        dma_addr_t addr;

        if (partial && s->n == RX_TABLES + 3)
            return -ENOMEM;
        s->cpu[s->n] = dma_alloc_coherent(&s->pdev->dev, BLOCK, &addr, GFP_KERNEL);
        if (!s->cpu[s->n])
            return -ENOMEM;
        s->w->dma[s->n] = addr;
        s->pages++;
    }
    return 0;
}

static int edu_stage(struct edu_boot *s)
{
    struct gcl_radix_workspace *w = s->w;
    const struct firmware *fw = s->fw, *loader = s->loader;
    struct gcl_wpr_request *req = s->req;
    void **cpu = s->cpu;
    size_t offset;
    unsigned int i;
    u64 first_reserved;
    int rc;
    u8 *stage = dma_alloc_coherent(&s->pdev->dev, GCL_STAGE_PAGES * BLOCK,
                                   &s->stage_dma, GFP_KERNEL);
    if (!stage)
        return -ENOMEM;
    s->stage = stage;
    s->pages += GCL_STAGE_PAGES;
    rc = -EINVAL;
    offset = gcl_ga10x_radix(fw->data, fw->size, w, sizeof(*w), DMA_BIT_MASK(32));
    if (!offset || fw->size < RX_IMAGE * BLOCK || offset > fw->size - RX_IMAGE * BLOCK)
        return rc;
    /* Guest fixture only. A physical adapter needs measured VRAM and VGA
     * bounds. Never infer these from BAR length or a host GPU model. */
    req->fb = 24ULL << 30;
    req->vga_start = req->fb - SZ_1M;
    req->staging = s->stage_dma;
    req->mask = DMA_BIT_MASK(32);
    first_reserved = gcl_ga10x_wpr(w, req, loader->data, loader->size);
    if (first_reserved != 0x5f5800000ULL || w->signature > fw->size - BLOCK ||
        loader->size != 108 + 5 * BLOCK ||
        le64_to_cpu(req->metadata[2]) != w->dma[0] ||
        le64_to_cpu(req->metadata[4]) != s->stage_dma ||
        le64_to_cpu(req->metadata[9]) != s->stage_dma + 5 * BLOCK ||
        le64_to_cpu(req->metadata[16]) != 127 * SZ_1M ||
        le64_to_cpu(req->metadata[31]))
        return rc;
    memcpy(stage, loader->data + 108, 5 * BLOCK);
    memcpy(stage + 5 * BLOCK, fw->data + w->signature, BLOCK);
    memcpy(stage + 6 * BLOCK, req->metadata, BLOCK);
    for (i = 0; i < RX_TABLES; i++)
        memcpy(cpu[i], w->tables[i], BLOCK);
    for (i = 0; i < RX_IMAGE; i++)
        memcpy(cpu[RX_TABLES + i], fw->data + offset + i * BLOCK, BLOCK);
    dma_wmb();

    /* Independent full traversal before the first submission. */
    rc = -EILSEQ;
    if (le64_to_cpup(cpu[0]) != w->dma[1])
        return rc;
    for (i = 0; i < RX_IMAGE; i++) {
        unsigned int leaf = 2 + i / 512;
        const __le64 *directory = cpu[1], *entries = cpu[leaf];

        if (le64_to_cpu(directory[i / 512]) != w->dma[leaf] ||
            le64_to_cpu(entries[i % 512]) != w->dma[RX_TABLES + i] ||
            memcmp(cpu[RX_TABLES + i], fw->data + offset + i * BLOCK, BLOCK))
            return rc;
    }
    s->offset = offset;
    s->first_reserved = first_reserved;
    return 0;
}

static int edu_image_readback(struct edu_boot *s)
{
    static const unsigned int samples[] = { 0, 511, 512, RX_IMAGE - 1 };
    struct edu_device *d = s->d;
    struct gcl_radix_workspace *w = s->w;
    const struct firmware *fw = s->fw, *loader = s->loader;
    struct gcl_wpr_request *req = s->req;
    size_t offset = s->offset;
    unsigned int i;
    int rc;

    for (i = 0; i < RX_TABLES; i++) {
        rc = edu_check_page(d, w->dma[i], w->tables[i]);
        if (rc)
            return rc;
    }
    for (i = 0; i < ARRAY_SIZE(samples); i++) {
        unsigned int page = samples[i];

        rc = edu_check_page(d, w->dma[RX_TABLES + page],
                            fw->data + offset + page * BLOCK);
        if (rc)
            return rc;
    }
    for (i = 0; i < GCL_STAGE_PAGES; i++) {
        const void *expected;

        if (i < 5)
            expected = loader->data + 108 + i * BLOCK;
        else if (i == 5)
            expected = fw->data + w->signature;
        else
            expected = req->metadata;
        rc = edu_check_page(d, s->stage_dma + i * BLOCK, expected);
        if (rc)
            return rc;
    }
    return 0;
}

static int edu_queues(struct edu_boot *s)
{
    struct edu_bus *b = &s->bus;

    s->scratch = kvzalloc(GSP_SCRATCH, GFP_KERNEL);
    if (!s->scratch)
        return -ENOMEM;
    b->device = s->d;
    b->cpu = dma_alloc_coherent(&s->pdev->dev, GSP_BYTES, &b->dma, GFP_KERNEL);
    if (!b->cpu)
        return -ENOMEM;
    s->pages += GSP_PAGES;
    return gcl_gsp_init(b->cpu, GSP_BYTES, b->dma, DMA_BIT_MASK(32));
}

static int edu_queue_readback(struct edu_boot *s)
{
    static const unsigned int headers[] = { 0, 1, 17, 33, 49, 50, 51, 115 };
    unsigned int i;

    for (i = 0; i < ARRAY_SIZE(headers); i++) {
        size_t off = headers[i] * BLOCK;
        int rc = edu_check_page(s->d, s->bus.dma + off, s->bus.cpu + off);

        if (rc)
            return rc;
    }
    return 0;
}

/* This fixture supplies the peer header only after verifying cold MSG. */
static void edu_peer_ready(struct edu_bus *b)
{
    /* Copy geometry only. CMD already has two entries on cold launch.
     * The producer index at +16 belongs exclusively to the MSG peer. */
    memcpy(b->cpu + GSP_MSG, b->cpu + GSP_CMD, 16);
    memcpy(b->cpu + GSP_MSG + 20, b->cpu + GSP_CMD + 20, 12);
    dma_wmb();
}

/* Never map or dereference the synthetic BAR1/BAR3 or user VA. Only
 * BAR0 and PCI identity come from the guest's isolated EDU function. */
int gcl_gsp_platform(void *ctx, u64 *words)
{
    struct edu_bus *b = ctx;
    struct edu_boot *s = container_of(b, struct edu_boot, bus);
    struct pci_dev *p = s->pdev;

    if (!b->metadata || !s->req || pci_domain_nr(p->bus))
        return -EINVAL;
    words[0] = pci_resource_start(p, 0);
    words[1] = 0x1000000000ULL;
    words[2] = 0x2000000000ULL;
    words[3] = ((u32)p->bus->number << 8) | p->devfn;
    words[4] = 0x7ffffffff000ULL;
    words[5] = s->req->fb;
    words[6] = s->first_reserved;
    if (++b->snapshots == 2 && b->fault == 13)
        words[1] += BLOCK;
    return 0;
}

void gcl_gsp_record(void *ctx, u32 mask, u32 tpcs, u32 regions, u64 bytes, const u64 *memory)
{
    struct edu_bus *b = ctx;

    b->mask = mask;
    b->tpcs = tpcs;
    b->regions = regions;
    b->candidate = bytes;
    b->free_bytes = memory[0];
    b->table_pages = memory[1];
    b->copied = memory[2];
    b->posted = memory[3];
    b->retired = memory[4];
    b->payload = memory[5];
    b->fence = memory[6];
}

/* Model the two cold-start mailbox words without any physical mailbox
 * I/O. Never use the message as a DMA address. A valid handoff may only
 * initialize the peer header once for this particular allocation. */
int gcl_gsp_begin(void *ctx, u32 low, u32 high)
{
    struct edu_bus *b = ctx;
    u64 value = ((u64)high << 32) | low;

    if (!b->metadata || b->metadata != value || b->launched ||
        b->snapshots != 2 || gcl_gsp_load(b, GSP_CMD + 16) != 2 ||
        gcl_gsp_load(b, GSP_MSG + 16) || gcl_gsp_load(b, GSP_MSG + 32))
        return -EINVAL;
    b->launched = true;
    edu_peer_ready(b);
    return 0;
}

static int edu_link(struct edu_boot *s, bool overlap)
{
    /* Deliberately alias only a validation input. Descriptors used for
     * transfer and release always retain the original kernel DMA addresses. */
    u64 queues = overlap ? s->stage_dma + 6 * BLOCK : s->bus.dma;

    if (s->pages != RX_TOTAL + GCL_STAGE_PAGES + GSP_PAGES ||
        memcmp(s->stage + 6 * BLOCK, s->req->metadata, BLOCK))
        return -EINVAL;
    return gcl_ga10x_link(s->w, s->stage_dma, queues, DMA_BIT_MASK(32),
                          s->req->metadata);
}

static int edu_recheck(struct edu_boot *s)
{
    int rc = edu_link(s, false);

    /* Keep all three mappings accessible after the synthetic reply. */
    if (!rc)
        rc = edu_check_page(s->d, s->w->dma[0], s->w->tables[0]);
    if (!rc)
        rc = edu_check_page(s->d, s->stage_dma + 6 * BLOCK, s->req->metadata);
    if (!rc)
        rc = edu_check_page(s->d, s->bus.dma, s->bus.cpu);
    return rc;
}

/* Stable step values match kernel/bootstrap.rs. No callbacks from a
 * physical profile and no userspace-controlled steps or DMA addresses. */
enum boot_step {
    BOOT_IMAGE = 1, BOOT_STAGING, BOOT_QUEUES, BOOT_LINK,
    BOOT_READBACK, BOOT_HANDSHAKE, BOOT_RECHECK,
};

int gcl_boot_step(void *ctx, u32 step, u64 epoch, u32 fault)
{
    struct edu_boot *s = ctx;
    struct edu_device *d = s->d;
    u32 mode;
    int rc;

    switch (step) {
    case BOOT_IMAGE:
        if (s->pages != s->released || s->quarantine)
            return -EBUSY;
        s->before = d->issued;
        s->pages = s->released = 0;
        return edu_image(s, fault == 1);
    case BOOT_STAGING:
        return fault == 2 ? -ENOMEM : edu_stage(s);
    case BOOT_QUEUES:
        return fault == 3 ? -ENOMEM : edu_queues(s);
    case BOOT_LINK:
        return edu_link(s, fault == 4);
    case BOOT_READBACK:
        dma_wmb();
        d->lost_wait = fault == 5;
        rc = edu_image_readback(s);
        d->lost_wait = false;
        return rc ? rc : edu_queue_readback(s);
    case BOOT_HANDSHAKE:
        s->bus.metadata = s->stage_dma + 6 * BLOCK;
        s->bus.fault = fault;
        mode = fault >= 6 && fault <= 11 ? fault - 5 : (fault == 14 ? 8 : 7);
        s->bus.corrupt = mode == 1;
        rc = gcl_gsp_exchange(&s->bus, s->scratch, GSP_SCRATCH, epoch, mode,
                              s->stage_dma + (GCL_STAGE_PAGES - 1) * BLOCK);
        if ((fault == 12 || fault == 13) &&
            (s->bus.launched || gcl_gsp_load(&s->bus, GSP_CMD + 16) ||
             s->bus.snapshots != fault - 11))
            return -EILSEQ;
        if (rc && (s->bus.mask || s->bus.tpcs || s->bus.regions || s->bus.candidate ||
                   s->bus.free_bytes || s->bus.table_pages || s->bus.copied ||
                   s->bus.posted || s->bus.retired || s->bus.payload || s->bus.fence))
            return -EILSEQ;
        if (!rc) {
            dev_info(&s->pdev->dev, "GCL_INFO epoch=%llu mask=%u tpcs=%u regions=%u candidate=%llu\n",
                     epoch, s->bus.mask, s->bus.tpcs, s->bus.regions, s->bus.candidate);
            dev_info(&s->pdev->dev, "GCL_MMU epoch=%llu tables=%llu copied=%llu free=%llu\n",
                     epoch, s->bus.table_pages, s->bus.copied, s->bus.free_bytes);
            dev_info(&s->pdev->dev, "GCL_CE epoch=%llu posted=%llu retired=%llu bytes=%llu fence=%llu\n",
                     epoch, s->bus.posted, s->bus.retired, s->bus.payload, s->bus.fence);
        }
        return rc;
    case BOOT_RECHECK:
        return edu_recheck(s);
    default:
        return -EINVAL;
    }
}

/* After a lost wait the RUN bit can clear before the pending interrupt
 * reaches us. Do not let a completion from this generation wake the next. */
int gcl_boot_drain(void *ctx)
{
    struct edu_boot *s = ctx;
    struct edu_device *d = s->d;
    u32 cmd;

    if (d->issued == s->before)
        return 0;
    if (readl_poll_timeout(d->bar + RUN, cmd, !(cmd & 1), 500, 2000000))
        goto retain;
    if (atomic_read(&d->irqs) != d->issued &&
        !wait_for_completion_timeout(&d->done, msecs_to_jiffies(1500)))
        goto retain;
    synchronize_irq(pci_irq_vector(s->pdev, 0));
    if ((readl(d->bar + RUN) & 1) || atomic_read(&d->irqs) != d->issued)
        goto retain;
    dma_rmb();
    return 0;
retain:
    s->quarantine = true;
    dev_err(&s->pdev->dev, "GCL_EDU_DRAIN_FAILED pages quarantined\n");
    return -EBUSY;
}

static void edu_private_release(struct edu_boot *s)
{
    kvfree(s->scratch);
    kvfree(s->req);
    kvfree(s->cpu);
    kvfree(s->w);
    release_firmware(s->loader);
    release_firmware(s->fw);
    s->scratch = NULL;
    s->req = NULL;
    s->cpu = NULL;
    s->w = NULL;
    s->loader = NULL;
    s->fw = NULL;
}

void gcl_boot_release(void *ctx, u32 step)
{
    struct edu_boot *s = ctx;
    struct device *dev = &s->pdev->dev;

    if (s->quarantine)
        return;
    switch (step) {
    case BOOT_QUEUES:
        if (s->bus.cpu) {
            dma_free_coherent(dev, GSP_BYTES, s->bus.cpu, s->bus.dma);
            s->released += GSP_PAGES;
        }
        s->bus = (struct edu_bus){};
        kvfree(s->scratch);
        s->scratch = NULL;
        break;
    case BOOT_STAGING:
        if (s->stage) {
            dma_free_coherent(dev, GCL_STAGE_PAGES * BLOCK, s->stage, s->stage_dma);
            s->released += GCL_STAGE_PAGES;
        }
        s->stage = NULL;
        s->stage_dma = 0;
        break;
    case BOOT_IMAGE:
        while (s->n) {
            unsigned int i = --s->n;

            dma_free_coherent(dev, BLOCK, s->cpu[i], s->w->dma[i]);
            s->released++;
        }
        edu_private_release(s);
        break;
    }
}

int gcl_boot_report(void *ctx, u64 epoch, u32 fault, int rc, u32 retained)
{
    struct edu_boot *s = ctx;
    u64 commands = s->d->issued - s->before;
    u64 irqs = (u64)atomic_read(&s->d->irqs) - s->before;

    dev_info(&s->pdev->dev, "GCL_BOOT epoch=%llu fault=%u rc=%d pages=%u released=%u commands=%llu irq=%llu quarantine=%u\n",
             epoch, fault, rc, s->pages, s->released, commands, irqs, s->quarantine);
    if (retained || s->quarantine || s->pages != s->released ||
        commands != irqs || s->stage || s->bus.cpu || s->n || s->cpu ||
        s->w || s->scratch || s->fw || s->loader || s->req)
        return -EIO;
    return 0;
}

static int edu_boot_lab(struct pci_dev *p, struct edu_device *d, bool *quarantine)
{
    struct edu_boot s = { .pdev = p, .d = d };
    int rc = gcl_boot_lab(&s);

    *quarantine = s.quarantine;
    if (s.quarantine)
        edu_private_release(&s); /* CPU only. No DMA allocation may be recycled. */
    return rc;
}

static int edu_gsp(struct pci_dev *p, struct edu_device *d, bool *quarantine)
{
    struct edu_boot s = { .pdev = p, .d = d };
    int rc = edu_queues(&s);

    if (!rc && gsp_lab == 1)
        rc = edu_queue_readback(&s);
    if (!rc) {
        edu_peer_ready(&s.bus);
        s.bus.corrupt = gsp_lab == 2;
        rc = gcl_gsp_lab(&s.bus, gsp_lab, s.scratch, GSP_SCRATCH);
    }
    if (gcl_boot_drain(&s)) {
        *quarantine = true;
        rc = -EBUSY;
        edu_private_release(&s);
    } else {
        gcl_boot_release(&s, BOOT_QUEUES);
    }
    dev_info(&p->dev, "GCL_GSP mode=%u rc=%d pages=%u released=%u commands=%llu irq=%d quarantine=%u\n",
             gsp_lab, rc, s.pages, s.released, d->issued,
             atomic_read(&d->irqs), *quarantine);
    return rc;
}

static int edu_radix(struct pci_dev *p, struct edu_device *d, bool *quarantine)
{
    struct edu_boot s = { .pdev = p, .d = d };
    int rc = edu_image(&s, radix_partial);

    if (rc && !s.fw) {
        dev_info(&p->dev, "GCL_RADIX_REJECT rc=%d allocated=0\n", rc);
        return rc;
    }
    if (!rc)
        rc = edu_stage(&s);
    if (!rc)
        rc = edu_image_readback(&s);
    if (!rc) {
        dev_info(&p->dev, "GCL_RADIX_WPR fixture_mib=%llu reserved_mib=%llu heap_mib=%llu boot=20480 signature=4096 metadata=256 verified=0\n",
                 s.req->fb >> 20, (s.req->fb - s.first_reserved) >> 20,
                 le64_to_cpu(s.req->metadata[16]) >> 20);
        dev_info(&p->dev, "GCL_RADIX_OK digest=4 offset=%zu pages=%u cpu_bytes=%u dma_tables=%u dma_data=4 irq=%d gsp_started=0\n",
                 s.offset, RX_IMAGE, RX_IMAGE * BLOCK, RX_TABLES, atomic_read(&d->irqs));
    }
    if (gcl_boot_drain(&s)) {
        *quarantine = true;
        rc = -EBUSY;
        edu_private_release(&s);
    } else {
        gcl_boot_release(&s, BOOT_STAGING);
        gcl_boot_release(&s, BOOT_IMAGE);
    }
    dev_info(&p->dev, "GCL_RADIX_RELEASE rc=%d allocated=%u released=%u commands=%llu quarantine=%u\n",
             rc, s.pages, s.released, d->issued, *quarantine);
    return rc;
}

static void edu_free(struct kref *ref)
{
    kfree(container_of(ref, struct edu_device, refs));
}

static int edu_open(struct inode *inode, struct file *file)
{
    struct edu_device *d = container_of(file->private_data, struct edu_device, misc);
    struct edu_file *s = kzalloc(sizeof(*s), GFP_KERNEL);

    if (!s)
        return -ENOMEM;
    mutex_init(&s->lock);
    s->device = d;
    kref_get(&d->refs);
    file->private_data = s;
    return nonseekable_open(inode, file);
}

static int edu_close(struct inode *inode, struct file *file)
{
    struct edu_file *s = file->private_data;
    kref_put(&s->device->refs, edu_free);
    kfree(s);
    return 0;
}

static ssize_t edu_read(struct file *file, char __user *buf, size_t len, loff_t *pos)
{
    struct edu_file *s = file->private_data;
    ssize_t n;

    mutex_lock(&s->lock);
    n = simple_read_from_buffer(buf, len, &s->pos, &s->reply, s->pending);
    if (s->pos == s->pending)
        s->pending = 0;
    mutex_unlock(&s->lock);
    return n;
}

static ssize_t edu_write(struct file *file, const char __user *buf, size_t len, loff_t *pos)
{
    struct edu_file *s = file->private_data;
    struct edu_device *d = s->device;
    u64 *req;
    size_t bytes;
    int rc;

    if (len < 32 || len > BLOCK + 32)
        return -EINVAL;
    req = memdup_user(buf, len);
    if (IS_ERR(req))
        return PTR_ERR(req);
    bytes = len - 32;
    mutex_lock(&s->lock);
    mutex_lock(&d->lock);
    if (!d->live)
        rc = -ENODEV;
    else if (d->status)
        rc = d->status;
    else if (s->pending)
        rc = -EBUSY;
    else if (d->issued > INT_MAX - 2)
        rc = -EOVERFLOW;
    else {
        memset(d->tx.cpu, 0x5a, ALLOC);
        memset(d->rx.cpu, 0xa5, ALLOC);
        memcpy(d->tx.cpu + GUARD, req + 4, bytes);
        rc = gcl_edu_run(d, req, len, s->previous, d->tx.dma + GUARD,
                          d->rx.dma + GUARD, s->reply.header);
        if (!rc && (memcmp(d->rx.cpu + GUARD, req + 4, bytes) ||
                    memcmp(d->tx.cpu + GUARD, req + 4, bytes) ||
                    memchr_inv(d->rx.cpu, 0xa5, GUARD) ||
                    memchr_inv(d->rx.cpu + GUARD + bytes, 0xa5, ALLOC - GUARD - bytes) ||
                    memchr_inv(d->tx.cpu, 0x5a, GUARD) ||
                    memchr_inv(d->tx.cpu + GUARD + bytes, 0x5a, ALLOC - GUARD - bytes)))
            rc = -EIO;
        if (!rc) {
            memcpy(s->reply.payload, d->rx.cpu + GUARD, bytes);
            d->verified += bytes;
            s->previous = req[1];
            s->pending = len;
            s->pos = 0;
        } else if (rc != -EINVAL) {
            d->status = rc;
        }
    }
    mutex_unlock(&d->lock);
    mutex_unlock(&s->lock);
    kfree(req);
    return rc ? (ssize_t)rc : (ssize_t)len;
}

static const struct file_operations edu_ops = {
    .owner = THIS_MODULE,
    .open = edu_open,
    .read = edu_read,
    .write = edu_write,
    .release = edu_close,
};

static ssize_t gcl_dma_show(struct device *dev, struct device_attribute *attr, char *buf)
{
    struct edu_device *d = dev_get_drvdata(dev);
    ssize_t rc;

    mutex_lock(&d->lock);
    rc = sysfs_emit(buf, "status=%d issued=%llu irq=%d verified=%llu busy=%u\n",
                    d->status, d->issued, atomic_read(&d->irqs), d->verified,
                    readl(d->bar + RUN) & 1);
    mutex_unlock(&d->lock);
    return rc;
}
static DEVICE_ATTR_RO(gcl_dma);

static int edu_probe(struct pci_dev *p, const struct pci_device_id *id)
{
    struct edu_device *d;
    int rc;
    bool quarantine = false;

    if (strcmp(pci_name(p), "0000:00:05.0") ||
        !(pci_resource_flags(p, 0) & IORESOURCE_MEM) || pci_resource_len(p, 0) != SZ_1M)
        return -ENODEV;
    rc = pcim_enable_device(p);
    if (rc)
        return rc;
    rc = dma_set_mask_and_coherent(&p->dev, DMA_BIT_MASK(32));
    if (rc)
        return rc;
    rc = pcim_iomap_regions(p, BIT(0), "gcl_edu");
    if (rc)
        return rc;
    d = kzalloc(sizeof(*d), GFP_KERNEL);
    if (!d)
        return -ENOMEM;
    mutex_init(&d->lock);
    kref_init(&d->refs);
    init_completion(&d->done);
    d->bar = pcim_iomap_table(p)[0];
    rc = -ENODEV;
    if (readl(d->bar) != 0x010000ed || (readl(d->bar + RUN) & 1))
        goto free;
    rc = -ENOMEM;
    d->tx.cpu = dma_alloc_coherent(&p->dev, ALLOC, &d->tx.dma, GFP_KERNEL);
    if (!d->tx.cpu)
        goto free;
    d->rx.cpu = dma_alloc_coherent(&p->dev, ALLOC, &d->rx.dma, GFP_KERNEL);
    if (!d->rx.cpu)
        goto tx;
    rc = pci_alloc_irq_vectors(p, 1, 1, PCI_IRQ_MSI | PCI_IRQ_INTX);
    if (rc < 0)
        goto rx;
    rc = request_irq(pci_irq_vector(p, 0), edu_irq, p->msi_enabled ? 0 : IRQF_SHARED,
                     "gcl_edu", d);
    if (rc)
        goto vectors;
    d->misc = (struct miscdevice) {
        .minor = MISC_DYNAMIC_MINOR, .name = "gcl-dma", .fops = &edu_ops,
        .mode = 0600, .parent = &p->dev,
    };
    pci_set_drvdata(p, d);
    rc = device_create_file(&p->dev, &dev_attr_gcl_dma);
    if (rc)
        goto irq;
    pci_set_master(p);
    if (edu_peer) {
        rc = gcl_lab_peer(p, d);
        if (rc == -ETIMEDOUT)
            quarantine = true;
    } else if (boot_lab)
        rc = edu_boot_lab(p, d, &quarantine);
    else if (gsp_lab)
        rc = edu_gsp(p, d, &quarantine);
    else if (radix_lab)
        rc = edu_radix(p, d, &quarantine);
    else
        rc = 0;
    if (!rc) {
        d->live = true;
        rc = misc_register(&d->misc);
    }
    if (!rc)
        return 0;
    pci_clear_master(p);
    device_remove_file(&p->dev, &dev_attr_gcl_dma);
irq:
    free_irq(pci_irq_vector(p, 0), d);
vectors:
    pci_free_irq_vectors(p);
rx:
    if (quarantine)
        goto free;
    dma_free_coherent(&p->dev, ALLOC, d->rx.cpu, d->rx.dma);
tx:
    dma_free_coherent(&p->dev, ALLOC, d->tx.cpu, d->tx.dma);
free:
    kref_put(&d->refs, edu_free);
    return rc;
}

static void edu_remove(struct pci_dev *p)
{
    struct edu_device *d = pci_get_drvdata(p);
    u32 cmd;
    int rc;

    misc_deregister(&d->misc);
    device_remove_file(&p->dev, &dev_attr_gcl_dma);
    mutex_lock(&d->lock);
    d->live = false;
    rc = readl_poll_timeout(d->bar + RUN, cmd, !(cmd & 1), 500, 2000000);
    pci_clear_master(p);
    free_irq(pci_irq_vector(p, 0), d);
    pci_free_irq_vectors(p);
    // No documented abort command. Never recycle pages while ownership
    // remains ambiguous. A stalled controller requires discarding the VM.
    if (rc) {
        dev_err(&p->dev, "GCL_EDU_DRAIN_FAILED pages quarantined\n");
    } else {
        dma_free_coherent(&p->dev, ALLOC, d->rx.cpu, d->rx.dma);
        dma_free_coherent(&p->dev, ALLOC, d->tx.cpu, d->tx.dma);
    }
    mutex_unlock(&d->lock);
    kref_put(&d->refs, edu_free);
}

static const struct pci_device_id edu_ids[] = {
    { PCI_DEVICE(0x1234, 0x11e8) }, { }
};
static struct pci_driver edu_driver = {
    .name = "gcl_edu",
    .probe = edu_probe,
    .remove = edu_remove,
    .id_table = edu_ids,
};

int gcl_edu_register(void)
{
    if (edu_peer && (!edu || boot_lab || gsp_lab || edu_timeout || radix_lab || radix_partial))
        return -EINVAL;
    if (boot_lab && (!edu || gsp_lab || edu_timeout || radix_lab || radix_partial))
        return -EINVAL;
    if (gsp_lab && (!edu || gsp_lab > 3 || edu_timeout || radix_lab || radix_partial))
        return -EINVAL;
    return edu ? pci_register_driver(&edu_driver) : 0;
}

void gcl_edu_unregister(void)
{
    if (edu)
        pci_unregister_driver(&edu_driver);
}
