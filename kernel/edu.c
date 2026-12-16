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
#include <linux/slab.h>
#include <linux/sizes.h>
#include <linux/uaccess.h>

#define BLOCK 4096
#define GUARD 128
#define ALLOC (BLOCK + 2 * GUARD)
#define RUN 0x98
#define IRQ_DMA 0x100

static bool edu, edu_timeout, radix_lab, radix_partial;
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
    bool live;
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
    if (edu_timeout || !wait_for_completion_timeout(&d->done, msecs_to_jiffies(1500)))
        return -ETIMEDOUT;
    if ((readl(d->bar + RUN) & 1) || (u64)atomic_read(&d->irqs) != d->issued)
        return -EIO;
    dma_rmb();
    return 0;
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
extern int gcl_ga10x_reference(struct device *, const struct firmware **,
                               const struct firmware **);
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

static int edu_radix(struct pci_dev *p, struct edu_device *d, bool *quarantine)
{
    static const unsigned int samples[] = { 0, 511, 512, RX_IMAGE - 1 };
    struct gcl_radix_workspace *w;
    const struct firmware *fw, *loader;
    struct gcl_wpr_request *req;
    dma_addr_t stage_dma = 0;
    u8 *stage = NULL;
    u64 first_reserved;
    unsigned int n = 0, i, released = 0;
    void **cpu;
    size_t offset;
    u32 cmd;
    int rc = gcl_ga10x_reference(&p->dev, &fw, &loader);

    if (rc) {
        dev_info(&p->dev, "GCL_RADIX_REJECT rc=%d allocated=0\n", rc);
        return rc;
    }
    rc = -ENOMEM;
    w = kvzalloc(sizeof(*w), GFP_KERNEL);
    cpu = kvcalloc(RX_TOTAL, sizeof(*cpu), GFP_KERNEL);
    req = kvzalloc(sizeof(*req), GFP_KERNEL);
    if (!w || !cpu || !req)
        goto out;
    for (; n < RX_TOTAL; n++) {
        dma_addr_t addr;

        if (radix_partial && n == RX_TABLES + 3)
            goto out;
        cpu[n] = dma_alloc_coherent(&p->dev, BLOCK, &addr, GFP_KERNEL);
        if (!cpu[n])
            goto out;
        w->dma[n] = addr;
    }
    stage = dma_alloc_coherent(&p->dev, GCL_STAGE_PAGES * BLOCK, &stage_dma, GFP_KERNEL);
    if (!stage)
        goto out;
    rc = -EINVAL;
    offset = gcl_ga10x_radix(fw->data, fw->size, w, sizeof(*w), DMA_BIT_MASK(32));
    if (!offset || fw->size < RX_IMAGE * BLOCK || offset > fw->size - RX_IMAGE * BLOCK)
        goto out;
    /* Guest fixture only. A physical adapter needs measured VRAM and VGA
     * bounds. Never infer these from BAR length or a host GPU model. */
    req->fb = 24ULL << 30;
    req->vga_start = req->fb - SZ_1M;
    req->staging = stage_dma;
    req->mask = DMA_BIT_MASK(32);
    first_reserved = gcl_ga10x_wpr(w, req, loader->data, loader->size);
    if (first_reserved != 0x5f5800000ULL || w->signature > fw->size - BLOCK ||
        loader->size != 108 + 5 * BLOCK ||
        le64_to_cpu(req->metadata[2]) != w->dma[0] ||
        le64_to_cpu(req->metadata[4]) != stage_dma ||
        le64_to_cpu(req->metadata[9]) != stage_dma + 5 * BLOCK ||
        le64_to_cpu(req->metadata[16]) != 127 * SZ_1M ||
        le64_to_cpu(req->metadata[31]))
        goto out;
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
        goto out;
    for (i = 0; i < RX_IMAGE; i++) {
        unsigned int leaf = 2 + i / 512;
        const __le64 *directory = cpu[1], *entries = cpu[leaf];

        if (le64_to_cpu(directory[i / 512]) != w->dma[leaf] ||
            le64_to_cpu(entries[i % 512]) != w->dma[RX_TABLES + i] ||
            memcmp(cpu[RX_TABLES + i], fw->data + offset + i * BLOCK, BLOCK))
            goto out;
    }
    for (i = 0; i < RX_TABLES; i++) {
        rc = edu_check_page(d, w->dma[i], w->tables[i]);
        if (rc)
            goto out;
    }
    for (i = 0; i < ARRAY_SIZE(samples); i++) {
        unsigned int page = samples[i];

        rc = edu_check_page(d, w->dma[RX_TABLES + page],
                            fw->data + offset + page * BLOCK);
        if (rc)
            goto out;
    }
    for (i = 0; i < GCL_STAGE_PAGES; i++) {
        const void *expected;

        if (i < 5)
            expected = loader->data + 108 + i * BLOCK;
        else if (i == 5)
            expected = fw->data + w->signature;
        else
            expected = req->metadata;
        rc = edu_check_page(d, stage_dma + i * BLOCK, expected);
        if (rc)
            goto out;
    }
    dev_info(&p->dev, "GCL_RADIX_WPR fixture_mib=%llu reserved_mib=%llu heap_mib=%llu boot=20480 signature=4096 metadata=256 verified=0\n",
             req->fb >> 20, (req->fb - first_reserved) >> 20,
             le64_to_cpu(req->metadata[16]) >> 20);
    dev_info(&p->dev, "GCL_RADIX_OK digest=4 offset=%zu pages=%u cpu_bytes=%u dma_tables=%u dma_data=%zu irq=%d gsp_started=0\n",
             offset, RX_IMAGE, RX_IMAGE * BLOCK, RX_TABLES, ARRAY_SIZE(samples),
             atomic_read(&d->irqs));
out:
    /* A timed-out controller may still own a coherent page. Drain before
     * releasing any of the pages, including the common TX/RX buffers. */
    if (d->issued && readl_poll_timeout(d->bar + RUN, cmd, !(cmd & 1), 500, 2000000)) {
        *quarantine = true;
        rc = -EBUSY;
    } else {
        if (stage)
            dma_free_coherent(&p->dev, GCL_STAGE_PAGES * BLOCK, stage, stage_dma);
        for (; released < n; released++) {
            i = n - released - 1;
            dma_free_coherent(&p->dev, BLOCK, cpu[i], w->dma[i]);
        }
    }
    dev_info(&p->dev, "GCL_RADIX_RELEASE rc=%d allocated=%u released=%u commands=%llu quarantine=%u\n",
             rc, n + (stage ? GCL_STAGE_PAGES : 0),
             released + ((stage && !*quarantine) ? GCL_STAGE_PAGES : 0),
             d->issued, *quarantine);
    kvfree(req);
    release_firmware(loader);
    kvfree(cpu);
    kvfree(w);
    release_firmware(fw);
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
    rc = pci_alloc_irq_vectors(p, 1, 1, PCI_IRQ_MSI | PCI_IRQ_LEGACY);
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
    rc = radix_lab ? edu_radix(p, d, &quarantine) : 0;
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
    return edu ? pci_register_driver(&edu_driver) : 0;
}

void gcl_edu_unregister(void)
{
    if (edu)
        pci_unregister_driver(&edu_driver);
}
