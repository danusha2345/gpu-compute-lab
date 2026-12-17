// SPDX-License-Identifier: GPL-2.0-only
// Unpublished GA102 RM, channel and boot images. A separate, explicit
// hardware-only operation can load one verified FRTS image into Falcon.
#include <linux/delay.h>
#include <linux/iommu.h>
#include <linux/dma-mapping.h>
#include <linux/firmware.h>
#include <linux/io.h>
#include <linux/mutex.h>
#include <linux/pci.h>
#include <linux/sizes.h>
#include <linux/slab.h>
#include <linux/sysfs.h>
#include <asm/processor.h>
#include "gcl_ffi.h"

#define PG 4096U
#define BOOT_LEN (GCL_STAGE_PAGES * PG)
#define LIB_LEN (GSP_PAGES * PG)
#define TEMP_LEN (3 * PG)
#define ALL_PAGES (RX_TOTAL + GCL_STAGE_PAGES + GSP_PAGES)
#define CH_PAGES 11U
#define CH_LEN (CH_PAGES * PG)
static_assert(PAGE_SIZE == PG);
static_assert(ALL_PAGES == 9495);
static_assert(sizeof(struct gcl_wpr_request) == 32 + PG);
extern u32 gcl_ga102_bounds(u32 mib, u32 fuse, u32 vga, u64 *out);
extern int gcl_gsp_host_prefix(u8 *, size_t, u64, u64, const u64 *, u8 *, size_t,
                               u64, u64, u32);
extern int gcl_channel_stage(u8 *, size_t, u64, u64, u32, u32);
extern int gcl_ga10x_link_channels(struct gcl_radix_workspace *, u64, u64, u64,
                                   const __le64 *, const u64 *, u32);

struct gcl_stage {
    struct pci_dev *pci;
    struct mutex lock;
    const struct firmware *image, *loader;
    struct gcl_radix_workspace *w;
    struct gcl_wpr_request *req;
    void **cpu;
    u8 *boot, *lib, *tmp;
    dma_addr_t boot_dma, lib_dma;
    u64 params[5], mask, first;
    size_t off;
    u32 fixture, vga_mode, reads, n, pages;
    u8 *channel[32];
    u64 channel_dma[32];
    u32 count;
    u32 rv, wpr_lo, wpr_hi, frts, sb;
    u32 rom[14], fwsec[32];
    bool rom_checked;
    const struct firmware *booter[2];
    u8 *bios, *sec2[2], *fw_pair;
    u32 desc[2][8], meta[16], sec2_rev, fwsec_rev;
    size_t fw_bytes;
    bool used;
    char result[256];
};

static int stopped(struct gcl_stage *s)
{
    struct pci_dev *p = s->pci;
    u16 cmd;

    if (pci_channel_offline(p) ||
        pci_read_config_word(p, PCI_COMMAND, &cmd) || cmd == 0xffff)
        return -EIO;
    if (cmd & PCI_COMMAND_MASTER)
        return -EBUSY;
    if (!s->fixture && (!(cmd & PCI_COMMAND_MEMORY) || p->current_state != PCI_D0))
        return -ENODEV;
    return 0;
}

/* All offsets are constants fixed by the GA102 profile. Each mapping
 * covers only the requested DWORD and is dropped before the next read. */
static int sample(struct gcl_stage *s, unsigned int off, u32 *out)
{
    void __iomem *reg;

    if (pci_resource_len(s->pci, 0) < (u64)off + sizeof(u32))
        return -ERANGE;
    reg = pci_iomap_range(s->pci, 0, off, sizeof(u32));
    if (!reg)
        return -ENOMEM;
    *out = readl(reg);
    pci_iounmap(s->pci, reg);
    s->reads++;
    return *out == U32_MAX || (*out >> 20) == 0xbad ? -EIO : 0;
}

static int geometry(struct gcl_stage *s)
{
    struct pci_dev *p = s->pci;
    u64 bounds[2];
    u32 mb, fuse, vga = 0;
    int rc;

    if (s->fixture) {
        /* Intentionally different from the old EDU 24 GiB case. */
        mb = 8188;
        fuse = 0;
        vga = ((mb * 4096 - 1024) | 8);
        s->params[0] = 0xc0000000;
        s->params[1] = 0xd0000000;
        s->params[2] = 0xe0000000;
    } else {
        if (pci_domain_nr(p->bus) || !pci_resource_start(p, 1) ||
            !pci_resource_start(p, 3) || pci_resource_len(p, 0) < 0x820c08)
            return -ENODEV;
        s->params[0] = pci_resource_start(p, 0);
        s->params[1] = pci_resource_start(p, 1);
        s->params[2] = pci_resource_start(p, 3);
        rc = pci_request_region(p, 0, "gcl_stage");
        if (rc)
            return rc;
        rc = sample(s, 0x1183a4, &mb);
        if (!rc)
            rc = sample(s, 0x820c04, &fuse);
        if (!rc && !(fuse & 1))
            rc = sample(s, 0x625f04, &vga);
        /* Snapshot the previous owner's state. These fields cannot establish
         * readiness, acknowledge a launch, or prove PCI DMA quiescence. */
        if (!rc)
            rc = sample(s, 0x111388, &s->rv);
        if (!rc)
            rc = sample(s, 0x1fa824, &s->wpr_lo);
        if (!rc)
            rc = sample(s, 0x1fa828, &s->wpr_hi);
        if (!rc)
            rc = sample(s, 0x001438, &s->frts);
        if (!rc)
            rc = sample(s, 0x001454, &s->sb);
        pci_release_region(p, 0);
        if (rc)
            return rc;
    }
    s->params[3] = ((u32)p->bus->number << 8) | p->devfn;
    s->params[4] = TASK_SIZE;
    s->vga_mode = gcl_ga102_bounds(mb, fuse, vga, bounds);
    if (!s->vga_mode || s->vga_mode > 4)
        return -EINVAL;
    s->req->fb = bounds[0];
    s->req->vga_start = bounds[1];
    return 0;
}

/* This is the dedicated 1 MiB GA102 PROM aperture in BAR0. PCI ROM
 * decoding only exposed the first 512 KiB on the test boards. Read-only,
 * no PCI reconfiguration or writes to the shadow-control register. */
extern int gcl_fwsec_plan(const u32 *, const __le64 *, u32 *, u32);
extern int gcl_ga102_rom(const u8 *, size_t, u32, u32 *);
static int inspect_rom(struct gcl_stage *s)
{
    struct pci_dev *p = s->pci;
    void __iomem *window;
    u32 *m = s->rom;
    __le32 *image;
    u32 i;
    int rc;

    if (s->fixture || stopped(s) || pci_resource_len(p, 0) < SZ_4M)
        return -ENODEV;
    image = kvmalloc(SZ_1M, GFP_KERNEL);
    if (!image)
        return -ENOMEM;
    rc = pci_request_region(p, 0, "gcl_prom");
    if (rc)
        goto free;
    window = pci_iomap_range(p, 0, 0x300000, SZ_1M);
    if (!window) {
        rc = -ENOMEM;
        goto release;
    }
    for (i = 0; i < SZ_1M / sizeof(*image); i++) {
        image[i] = cpu_to_le32(readl(window + 4 * i));
        s->reads++;
        if (!(i % 1024))
            cond_resched();
    }
    pci_iounmap(p, window);
    rc = stopped(s) ?: gcl_ga102_rom((const u8 *)image, SZ_1M,
                                         ((u32)p->device << 16) | p->vendor, m);
    dev_info(&p->dev, "GCL_ROM bytes=%u config_writes=0 phase=%u images=%u fwsec=%u header=%u imem=%u dmem=%u slots=%u mapper=%u mapper_size=%u layout=%08x pos=%x detail=%x rc=%d\n",
             SZ_1M, m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8], m[9], m[10], m[11], rc);
    if (!rc) {
        s->rom_checked = true;
        s->bios = (u8 *)image;
        image = NULL;
    }
release:
    pci_release_region(p, 0);
free:
    kvfree(image);
    return rc;
}

/* This profile accepts only the two pinned R535 SEC2 images and a VBIOS
 * which matches the current PCI function. Never turn ROM data into an
 * arbitrary BAR address. No engine has access to these CPU-only copies. */
extern int gcl_ga102_sec2_prepare(u32, const u8 *, size_t, u32, u8 *, size_t, u32 *);
extern int gcl_ga102_sec2_verify(u32, const u8 *, size_t, u32, const u8 *, size_t, const u32 *);
extern int gcl_fwsec_info(const u8 *, size_t, u32, u32 *);
extern int gcl_fwsec_images(const u8 *, size_t, u32, const __le64 *, u32, u8 *, size_t, u32 *, u32);

static u32 board_id(const struct gcl_stage *s)
{
    return ((u32)s->pci->device << 16) | s->pci->vendor;
}

static int read_revisions(struct gcl_stage *s)
{
    u32 *m = s->meta;
    int rc;

    if (s->fixture) {
        s->sec2_rev = s->fixture == 11 ? 2 : 1;
        return 0;
    }
    rc = gcl_fwsec_info(s->bios, SZ_1M, board_id(s), m);
    if (rc) {
        dev_err(&s->pci->dev, "GCL_FWSEC_INFO phase=%u detail=%x engine=%x ucode=%u versions=%x rc=%d\n",
                m[13], m[14], m[1], m[2], m[3], rc);
        return rc;
    }
    if (m[1] != 0x400 || !m[2] || m[2] > 16 ||
        m[0] != 0x8241c0 + 4 * (m[2] - 1) ||
        !m[10] || m[10] > SZ_1M || (m[10] & 255))
        return -EINVAL;
    rc = stopped(s) ?: pci_request_region(s->pci, 0, "gcl_revisions");
    if (rc)
        return rc;
    rc = sample(s, 0x824148, &s->sec2_rev);
    if (!rc)
        rc = sample(s, m[0], &s->fwsec_rev);
    pci_release_region(s->pci, 0);
    if (!rc)
        dev_info(&s->pci->dev, "GCL_REVISIONS sec2=%u fwsec=%u ucode=%u versions=%x slots=%u\n",
                 fls(s->sec2_rev), fls(s->fwsec_rev), m[2], m[3], m[4]);
    return rc ?: stopped(s);
}

static int falcon_images(struct gcl_stage *s, bool build)
{
    static const size_t bytes[] = { 58880, 38656 };
    u32 i;
    int rc;

    if (!s->rom_checked && !s->fixture)
        return 0;
    for (i = 0; i < ARRAY_SIZE(bytes); i++) {
        const struct firmware *fw = s->booter[i];

        if (!fw || fw->size != bytes[i] + 888)
            return -EINVAL;
        if (build) {
            s->sec2[i] = kvzalloc(bytes[i], GFP_KERNEL);
            if (!s->sec2[i])
                return -ENOMEM;
            rc = gcl_ga102_sec2_prepare(i + 1, fw->data, fw->size, s->sec2_rev,
                                        s->sec2[i], bytes[i], s->desc[i]);
        } else {
            rc = gcl_ga102_sec2_verify(i + 1, fw->data, fw->size, s->sec2_rev,
                                       s->sec2[i], bytes[i], s->desc[i]);
        }
        if (rc)
            return rc;
    }
    if (!s->rom_checked)
        return 0;
    if (build) {
        s->fw_bytes = 2 * s->meta[10];
        s->fw_pair = kvzalloc(s->fw_bytes, GFP_KERNEL);
        if (!s->fw_pair)
            return -ENOMEM;
    }
    return gcl_fwsec_images(s->bios, SZ_1M, board_id(s), s->req->metadata,
                            s->fwsec_rev, s->fw_pair, s->fw_bytes, s->meta, build);
}

static int reserve(struct gcl_stage *s)
{
    struct device *dev = &s->pci->dev;

    /* Honour existing platform masks. No changes to the PCI function. */
    s->mask = min_t(u64, dma_get_mask(dev), dev->coherent_dma_mask);
    s->mask = min_t(u64, s->mask, DMA_BIT_MASK(47));
    if (s->mask < DMA_BIT_MASK(32) || (s->mask & (s->mask + 1)))
        return -ERANGE;
    s->lib = dma_alloc_coherent(dev, LIB_LEN, &s->lib_dma, GFP_KERNEL);
    if (!s->lib)
        return -ENOMEM;
    s->pages += GSP_PAGES;
    s->boot = dma_alloc_coherent(dev, BOOT_LEN, &s->boot_dma, GFP_KERNEL);
    if (!s->boot)
        return -ENOMEM;
    s->pages += GCL_STAGE_PAGES;
    for (; s->n < RX_TOTAL; s->n++) {
        dma_addr_t addr;

        if (s->fixture == 2 && s->n == 24)
            return -ENOMEM;
        s->cpu[s->n] = dma_alloc_coherent(dev, PG, &addr, GFP_KERNEL);
        if (!s->cpu[s->n])
            return -ENOMEM;
        s->w->dma[s->n] = addr;
        s->pages++;
        if (!(s->n % 128))
            cond_resched();
    }
    return 0;
}

static int assemble(struct gcl_stage *s)
{
    const struct firmware *img = s->image;
    struct gcl_wpr_request *req = s->req;
    unsigned int i;
    int rc;

    s->off = gcl_ga10x_radix(img->data, img->size, s->w, sizeof(*s->w), s->mask);
    if (!s->off || img->size < RX_IMAGE * PG ||
        s->off > img->size - RX_IMAGE * PG || s->w->signature > img->size - PG ||
        s->loader->size != 108 + 5 * PG)
        return -EINVAL;
    req->staging = s->boot_dma;
    req->mask = s->mask;
    s->first = gcl_ga10x_wpr(s->w, req, s->loader->data, s->loader->size);
    if (!s->first || s->first >= req->vga_start)
        return -ERANGE;
    if (s->rom_checked) {
        rc = gcl_fwsec_plan(s->rom, req->metadata, s->fwsec, 1);
        if (rc)
            return rc;
    }
    for (i = 0; i < RX_TABLES; i++)
        memcpy(s->cpu[i], s->w->tables[i], PG);
    for (i = 0; i < RX_IMAGE; i++)
        memcpy(s->cpu[RX_TABLES + i], img->data + s->off + i * PG, PG);
    memcpy(s->boot, s->loader->data + 108, 5 * PG);
    memcpy(s->boot + 5 * PG, img->data + s->w->signature, PG);
    memcpy(s->boot + 6 * PG, req->metadata, PG);
    rc = gcl_gsp_init(s->lib, LIB_LEN, s->lib_dma, s->mask);
    if (rc)
        return rc;
    /* A committed host prefix in private memory is not a GPU handoff. */
    if (s->fixture == 9)
        s->lib[0x73000 + 16] = 1;
    rc = gcl_gsp_host_prefix(s->lib, LIB_LEN, s->lib_dma, s->mask,
                             s->params, s->tmp, TEMP_LEN, req->fb, s->first, 1);
    if (rc)
        return rc;
    if (s->fixture == 8)
        s->lib[0x33000 + 16] = 1;
    if (s->fixture == 4)
        ((u8 *)s->cpu[RX_TOTAL - 1])[PG - 1] ^= 1;
    if (s->fixture == 5)
        s->lib[LIB_LEN - 1] ^= 1;
    dma_wmb();
    return 0;
}

static int prepare_channels(struct gcl_stage *s, unsigned int requested)
{
    unsigned int i;

    if (!requested || requested > ARRAY_SIZE(s->channel))
        return -EINVAL;
    for (i = 0; i < requested; i++) {
        dma_addr_t dma;
        int rc;

        s->channel[i] = dma_alloc_coherent(&s->pci->dev, CH_LEN, &dma, GFP_KERNEL);
        if (!s->channel[i])
            return -ENOMEM;
        s->channel_dma[i] = dma;
        s->count++;
        rc = gcl_channel_stage(s->channel[i], CH_LEN, dma, s->mask, i, 1);
        if (rc)
            return rc;
        if (s->fixture == 7)
            return -ENOMEM;
    }
    if (s->fixture == 6)
        s->channel[requested - 1][4 * PG + 7 * sizeof(u64)] ^= 1;
    dma_wmb();
    return 0;
}

/* Validate the actual coherent bytes, not just the builder's workspace.
 * No dereference is based on any entry read back from a table. */
static int verify(struct gcl_stage *s)
{
    unsigned int i;
    u64 lib = s->fixture == 3 ? s->boot_dma : s->lib_dma;
    int rc = stopped(s);

    if (rc)
        return rc;
    if (s->n != RX_TOTAL || s->pages != ALL_PAGES)
        return -EIO;
    dma_rmb();
    if (s->count)
        rc = gcl_ga10x_link_channels(s->w, s->boot_dma, lib, s->mask,
                                     s->req->metadata, s->channel_dma, s->count);
    else
        rc = gcl_ga10x_link(s->w, s->boot_dma, lib, s->mask, s->req->metadata);
    if (rc)
        return rc;
    for (i = 0; i < s->count; i++) {
        rc = gcl_channel_stage(s->channel[i], CH_LEN, s->channel_dma[i], s->mask, i, 0);
        if (rc)
            return rc;
    }
    if (s->rom_checked && gcl_fwsec_plan(s->rom, s->req->metadata, s->fwsec, 0))
        return -EILSEQ;
    rc = falcon_images(s, false);
    if (rc)
        return rc;
    if (memcmp(s->boot, s->loader->data + 108, 5 * PG) ||
        memcmp(s->boot + 5 * PG, s->image->data + s->w->signature, PG) ||
        memcmp(s->boot + 6 * PG, s->req->metadata, PG))
        return -EILSEQ;
    for (i = 0; i < RX_TABLES; i++)
        if (memcmp(s->cpu[i], s->w->tables[i], PG))
            return -EILSEQ;
    for (i = 0; i < RX_IMAGE; i++) {
        if (memcmp(s->cpu[i + RX_TABLES], s->image->data + s->off + i * PG, PG))
            return -EILSEQ;
        if (!(i % 128))
            cond_resched();
    }
    rc = gcl_gsp_host_prefix(s->lib, LIB_LEN, s->lib_dma, s->mask,
                             s->params, s->tmp, TEMP_LEN, s->req->fb, s->first, 0);
    return rc ? rc : stopped(s);
}

#ifdef GCL_HARDWARE
/* Only this short-lived mapping reaches the Rust GA102 sequencer.
 * The application cannot supply registers, images or addresses. */
struct gcl_port {
    struct pci_dev *p;
    void __iomem *bar;
    bool master, pending, bad;
    unsigned int reads, writes;
};
extern int gcl_ga102_falcon(struct gcl_port *, u32, const u32 *, u64, u32, u32 *);
u32 gcl_engine_read(struct gcl_port *, u32);
void gcl_engine_write(struct gcl_port *, u32, u32);
int gcl_engine_master(struct gcl_port *, bool);
u64 gcl_engine_time(void);
void gcl_engine_wait(u32);

u32 gcl_engine_read(struct gcl_port *port, u32 reg)
{
    if (port->bad || (reg & 3) || (reg > 0x1668 && reg != 0x730108 && reg != 0xea828))
        return U32_MAX;
    port->reads++;
    return readl(port->bar + 0x110000 + reg);
}

void gcl_engine_write(struct gcl_port *port, u32 reg, u32 value)
{
    if (port->bad)
        return;
    switch (reg) {
    case 0x014: case 0x040: case 0x048: case 0x084: case 0x100:
    case 0x104: case 0x10c: case 0x110: case 0x114: case 0x118:
    case 0x11c: case 0x128: case 0x3c0: case 0x600: case 0x624:
    case 0x1180: case 0x1198: case 0x119c: case 0x1210: case 0x1668:
        port->writes++;
        writel(value, port->bar + 0x110000 + reg);
        return;
    default:
        port->bad = true;
    }
}

u64 gcl_engine_time(void)
{
    return ktime_to_us(ktime_get());
}

void gcl_engine_wait(u32 us)
{
    if (us <= 10)
        udelay(us);
    else
        usleep_range(us, us + 20);
}

int gcl_engine_master(struct gcl_port *port, bool on)
{
    u16 cmd;
    struct pci_dev *p = port->p;

    if (on) {
        if (port->bad || port->master || pci_channel_offline(p))
            return -EIO;
        dma_wmb();
        port->master = true;
        pci_set_master(p);
    } else {
        pci_clear_master(p);
    }
    if (pci_read_config_word(p, PCI_COMMAND, &cmd) || cmd == 0xffff ||
        !!(cmd & PCI_COMMAND_MASTER) != on)
        return -EIO;
    if (!on) {
        port->master = false;
        port->pending = !pci_wait_for_pending_transaction(p);
        if (port->pending)
            return -ETIMEDOUT;
    }
    return 0;
}

/* Invoked once on a named secondary card after verifying its complete
 * private image. In step 3 only the FRTS copy receives a hardware address.
 * SEC2, LibOS, WPR metadata and the SB image are never handed to the GPU. */
int gcl_stage_engine(struct gcl_stage *s, u32 boot0, u32 step)
{
    struct pci_dev *p = s->pci;
    struct gcl_port port = { .p = p };
    u32 stats[12] = {}, rv = U32_MAX, frts = U32_MAX, hi = U32_MAX;
    struct iommu_domain *domain;
    dma_addr_t dma = 0;
    void *copy = NULL;
    size_t bytes = s->meta[10];
    u32 lo = U32_MAX, clean = U32_MAX;
    bool enabled = false;
    int reset_rc = -ENODEV;
    int rc = -EINVAL;

    mutex_lock(&s->lock);
    if (s->used || !s->rom_checked || step < 1 || step > 3 || s->fixture ||
        s->wpr_hi || (s->rv & BIT(7)) || !bytes || bytes > SZ_1M ||
        s->fw_bytes != bytes * 2 || pci_resource_len(p, 0) < SZ_16M)
        goto out;
    s->used = true;
    rc = verify(s);
    if (rc)
        goto out;
    if (step == 3) {
        domain = iommu_get_domain_for_dev(&p->dev);
        rc = -ENODEV;
        if (!domain || !iommu_is_dma_domain(domain) || pcie_reset_flr(p, true))
            goto out;
        rc = pci_enable_device_mem(p);
        if (rc)
            goto out;
        enabled = true;
        rc = stopped(s);
        if (rc)
            goto out;
        copy = dma_alloc_coherent(&p->dev, bytes, &dma, GFP_KERNEL);
        rc = -ENOMEM;
        if (!copy)
            goto out;
        memcpy(copy, s->fw_pair, bytes);
        dma_wmb();
        if (memcmp(copy, s->fw_pair, bytes)) {
            rc = -EILSEQ;
            goto out;
        }
    }
    rc = pci_request_region(p, 0, "gcl_falcon");
    if (rc)
        goto out;
    port.bar = pci_iomap_range(p, 0, 0, SZ_16M);
    if (!port.bar) {
        rc = -ENOMEM;
        goto release;
    }
    rc = stopped(s);
    if (!rc && readl(port.bar) != boot0)
        rc = -ENODEV;
    if (!rc)
        rc = gcl_ga102_falcon(&port, boot0, s->meta, dma, step, stats);
    if (port.master || port.pending)
        rc = gcl_engine_master(&port, false) ?: (rc ?: -EIO);
    if (!rc && (port.bad || port.master || port.pending))
        rc = -EIO;
    if (!rc)
        rc = stopped(s);
    if (!rc) {
        rv = readl(port.bar + 0x111388);
        frts = readl(port.bar + 0x1438) >> 16;
        lo = readl(port.bar + 0x1fa824);
        hi = readl(port.bar + 0x1fa828);
        if ((rv & BIT(7)) || rv >> 20 == 0xbad ||
            (step != 3 && hi) || (step == 3 &&
            (frts || !stats[6] || stats[8] != 5 ||
             ((u64)lo << 8) != le64_to_cpu(s->req->metadata[19]) ||
             ((u64)hi << 8) + SZ_128K != le64_to_cpu(s->req->metadata[21]))))
            rc = -EIO;
    }
    /* FRTS deliberately installs WPR2. Its limit is the last 128 KiB
     * block, not zero. This isolated FWSEC test has no running GSP-RM
     * to unload. Reset only this function, even on an execution error.
     * The runner checks that FLR is first before arming this step. */
    if (step == 3 && port.writes) {
        reset_rc = pci_try_reset_function(p);
        if (!reset_rc)
            reset_rc = stopped(s);
        if (!reset_rc && readl(port.bar) != boot0)
            reset_rc = -ENODEV;
        if (!reset_rc) {
            clean = readl(port.bar + 0x1fa828);
            rv = readl(port.bar + 0x111388);
            if (clean || (rv & BIT(7)) || rv >> 20 == 0xbad)
                reset_rc = -EIO;
        }
        dev_info(&p->dev, "GCL_WPR lo=%08x hi=%08x flr=%d after=%08x\n",
                 lo, hi, reset_rc, clean);
        if (reset_rc)
            rc = reset_rc;
    }
    pci_iounmap(p, port.bar);
release:
    pci_release_region(p, 0);
out:
    if (copy && !port.master && !port.pending)
        dma_free_coherent(&p->dev, bytes, copy, dma);
    else if (copy)
        dev_err(&p->dev, "GCL_ENGINE_QUARANTINE bytes=%zu\n", bytes);
    if (enabled)
        pci_disable_device(p);
    if (!rc)
        rc = stopped(s);
    if (rc) {
        dev_err(&p->dev, "GCL_ENGINE_FAIL step=%u phase=%u gsp=%u,%u sec2=%u,%u reset=%u blocks=%u halted=%u mbox=%x frts=%x hi=%x master=%u pending=%u reads=%u writes=%u rc=%d\n",
                step, stats[8], stats[0], stats[1], stats[2], stats[3], stats[4], stats[5],
                stats[6], stats[9], frts, hi, port.master, port.pending, port.reads, port.writes, rc);
    } else {
        scnprintf(s->result, sizeof(s->result),
                  "GCL_ENGINE bdf=%s step=%u gsp_imem=%u gsp_dmem=%u sec2_imem=%u sec2_dmem=%u reset=%u blocks=%u halted=%u frts_ok=%u bus_master=%u pending=%u riscv=%u rc=0",
                  pci_name(p), step, stats[0], stats[1], stats[2], stats[3], stats[4], stats[5],
                  stats[6], step == 3 && !frts, port.master, port.pending, !!(rv & BIT(7)));
        dev_info(&p->dev, "%s\n", s->result);
    }
    mutex_unlock(&s->lock);
    return rc;
}

ssize_t gcl_stage_result(struct gcl_stage *s, char *buf)
{
    ssize_t rc;

    mutex_lock(&s->lock);
    rc = s->result[0] ? sysfs_emit(buf, "%s\n", s->result) : -ENODATA;
    mutex_unlock(&s->lock);
    return rc;
}
#endif

void gcl_stage_close(struct gcl_stage *s)
{
    struct device *dev;
    unsigned int freed = 0;

    if (!s)
        return;
    dev = &s->pci->dev;
    if (s->count) {
        unsigned int n = s->count;

        while (s->count) {
            unsigned int i = --s->count;

            dma_free_coherent(dev, CH_LEN, s->channel[i], s->channel_dma[i]);
        }
        dev_info(dev, "GCL_CHANNEL_RELEASE channels=%u freed=%u\n", n, n * CH_PAGES);
    }
    while (s->n) {
        unsigned int i = --s->n;

        dma_free_coherent(dev, PG, s->cpu[i], s->w->dma[i]);
        freed++;
        if (!(i % 128))
            cond_resched();
    }
    if (s->boot) {
        dma_free_coherent(dev, BOOT_LEN, s->boot, s->boot_dma);
        freed += GCL_STAGE_PAGES;
    }
    if (s->lib) {
        dma_free_coherent(dev, LIB_LEN, s->lib, s->lib_dma);
        freed += GSP_PAGES;
    }
    kvfree(s->fw_pair);
    kvfree(s->bios);
    kvfree(s->sec2[0]);
    kvfree(s->sec2[1]);
    release_firmware(s->booter[0]);
    release_firmware(s->booter[1]);
    kvfree(s->req);
    kvfree(s->cpu);
    kvfree(s->w);
    kvfree(s->tmp);
    release_firmware(s->loader);
    release_firmware(s->image);
    dev_info(dev, "GCL_STAGE_RELEASE pages=%u freed=%u\n", s->pages, freed);
    kfree(s);
}

int gcl_stage_open(struct pci_dev *p, u32 fixture, u32 channels, bool rom, struct gcl_stage **out)
{
    struct gcl_stage *s = kzalloc(sizeof(*s), GFP_KERNEL);
    int rc;
    const char *phase = "quiesce";

    *out = NULL;
    if (!s)
        return -ENOMEM;
#ifdef GCL_HARDWARE
    if (fixture) {
        kfree(s);
        return -EINVAL;
    }
#endif
    s->pci = p;
    s->fixture = fixture;
    mutex_init(&s->lock);
    rc = stopped(s);
    if (rc)
        goto failed;
    phase = "firmware";
    rc = gcl_ga10x_reference(&p->dev, &s->image, &s->loader, s->booter);
    if (rc)
        goto failed;
    phase = "workspace";
    s->req = kvzalloc(sizeof(*s->req), GFP_KERNEL);
    s->w = kvzalloc(sizeof(*s->w), GFP_KERNEL);
    s->cpu = kvcalloc(RX_TOTAL, sizeof(*s->cpu), GFP_KERNEL);
    s->tmp = kvzalloc(TEMP_LEN, GFP_KERNEL);
    rc = -ENOMEM;
    if (!s->req || !s->w || !s->cpu || !s->tmp)
        goto failed;
    phase = "geometry";
    rc = geometry(s);
    if (rc)
        goto failed;
    if (rom) {
        phase = "rom";
        rc = inspect_rom(s);
        if (rc)
            goto failed;
    }
    if (rom || fixture) {
        phase = "revisions";
        rc = read_revisions(s);
        if (rc)
            goto failed;
    }
    phase = "reserve";
    rc = reserve(s);
    if (rc)
        goto failed;
    phase = "assemble";
    rc = assemble(s);
    if (rc)
        goto failed;
    phase = "falcon";
    rc = falcon_images(s, true);
    if (rc)
        goto failed;
    if (fixture == 10)
        s->sec2[1][38655] ^= 1;
    if (channels) {
        phase = "channels";
        rc = prepare_channels(s, channels);
        if (rc)
            goto failed;
    }
    phase = "verify";
    rc = verify(s);
    if (rc)
        goto failed;
    if (s->rom_checked)
        dev_info(&p->dev, "GCL_FALCON sec2_slots=%u,%u fwsec_slot=%u stride=%u verified=4 executed=0\n",
                 s->desc[0][5], s->desc[1][5], s->meta[13], s->meta[10]);
    *out = s;
    return 0;
failed:
    dev_err(&p->dev, "GCL_STAGE_FAIL phase=%s rc=%d pages=%u\n", phase, rc, s->pages);
    gcl_stage_close(s);
    return rc;
}

unsigned int gcl_stage_reads(struct gcl_stage *s)
{
    return s ? s->reads : 0;
}

ssize_t gcl_stage_show(struct gcl_stage *s, char *buf)
{
    static const char * const modes[] = { "invalid", "no_display", "default", "relocated", "register" };
    int rc;

    if (!s)
        return -ENODATA;
    mutex_lock(&s->lock);
    rc = s->used ? -EALREADY : verify(s);
    if (!rc)
        rc = sysfs_emit(buf,
            "bdf=%s source=%s fb_bytes=%llu vga_start=%llu vga_source=%s first_reserved=%llu mmio_reads=%u mmio_writes=0\n"
            "mask_bits=%u pages=%u tables=%u payload=%u boot=%u libos=%u verified=1 rpc_drafts=2 acpi=omitted\n"
            "bus_master=0 published=0 started=0 compute=0\n",
            pci_name(s->pci), s->fixture ? "fixture" : "hardware",
            s->req->fb, s->req->vga_start, modes[s->vga_mode], s->first,
            s->reads + !s->fixture, fls64(s->mask), s->pages, RX_TABLES, RX_IMAGE,
            GCL_STAGE_PAGES, GSP_PAGES);
    if (rc > 0)
        rc += sysfs_emit_at(buf, rc,
            "host_put=2 host_rx=0 sec2_headers=2 init_done=0 config_reply=0\n");
    if (rc > 0 && !s->fixture)
        rc += sysfs_emit_at(buf, rc,
            "prior_riscv=%u prior_wpr_lo_set=%u prior_wpr_hi_set=%u prior_frts=%u prior_sb=%u\n",
            !!(s->rv & BIT(7)), !!s->wpr_lo, !!s->wpr_hi, s->frts >> 16, s->sb & 0xffff);
    if (rc > 0 && s->rom_checked)
        rc += sysfs_emit_at(buf, rc,
            "rom_checked=1 rom_config_writes=0 rom_images=%u fwsec_version=%u fwsec_imem=%u fwsec_dmem=%u frts_pages=%u fwsec_plans=2 fwsec_started=0\n",
            s->rom[1], s->rom[2], s->rom[4], s->rom[5], s->fwsec[13]);
    if (rc > 0 && (s->fixture || s->rom_checked))
        rc += sysfs_emit_at(buf, rc, "sec2_copies=2 sec2_slots=%u,%u sec2_revision=%u sec2_verified=1\n",
                           s->desc[0][5], s->desc[1][5], fls(s->sec2_rev));
    if (rc > 0 && s->rom_checked)
        rc += sysfs_emit_at(buf, rc,
            "fwsec_copies=2 fwsec_slot=%u fwsec_revision=%u fwsec_stride=%u fwsec_verified=1\n",
            s->meta[13], s->meta[14], s->meta[10]);
    if (rc > 0 && s->count)
        rc += sysfs_emit_at(buf, rc,
            "channels=%u channel_pages=%u channel_verified=1 gpfifo_put=0 root_installed=0\n",
            s->count, s->count * CH_PAGES);
    mutex_unlock(&s->lock);
    return rc;
}
