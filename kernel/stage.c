// SPDX-License-Identifier: GPL-2.0-only
// GA102 staging never publishes DMA addresses by itself. Only a separate
// one-shot operation on the named secondary device may hand images to GSP.
#include <linux/acpi.h>
#include <linux/atomic.h>
#include <linux/unaligned.h>
#include <linux/delay.h>
#include <linux/iommu.h>
#include <linux/dma-mapping.h>
#include <linux/firmware.h>
#include <linux/io.h>
#include <linux/mutex.h>
#include <linux/moduleparam.h>
#include <linux/hex.h>
#include <linux/pci.h>
#include <linux/perf_event.h>
#include <linux/random.h>
#include <linux/sizes.h>
#include <linux/slab.h>
#include <linux/sysfs.h>
#include <asm/processor.h>
#include "gcl_ffi.h"
#include "bar1_linux.h"

#define PG 4096U
#define BOOT_LEN (GCL_STAGE_PAGES * PG)
#define LIB_LEN (GSP_PAGES * PG)
#define TEMP_LEN (3 * PG)
#define ALL_PAGES (RX_TOTAL + GCL_STAGE_PAGES + GSP_PAGES)
#define CH_PAGES 11U
#define CH_LEN (CH_PAGES * PG)
#define GCL_GR_LEN (13U * PG)
#define GCL_GR_FIRST 33U
#define GCL_GR_REPEAT 42U
#define GCL_GR_PROGRAM_FIRST 49U
#define GCL_GR_TABLES (257U * PG)
#define GCL_GR_GOLD (261U * PG)
#define GCL_GR_IMAGE (14U * PG)
#define GCL_GR_TAG 0x9c310086U
#define GCL_GR_ALLOC(r) ((r)->step >= GCL_GR_FIRST ? GCL_GR_TABLES : GCL_GR_LEN)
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
    bool used, quarantine;
    struct gcl_bar1_linux_state bar1;
    void __iomem *bar1_probe;
    char result[768];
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
struct gcl_live;
struct gcl_port {
    struct pci_dev *p;
    struct gcl_live *run;
    struct gcl_stage *stage;
    void __iomem *bar;
    bool master, pending, bad, installed;
    void *flush;
    dma_addr_t flush_dma;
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
    if (port->bad || (reg & 3))
        return U32_MAX;
    if (reg == 0xffef1454 && port->run) {
        port->reads++;
        return readl(port->bar + 0x1454);
    }
    if (reg > 0x1668 && reg != 0x730108 && reg != 0xea828 &&
        !(port->run && (reg == 0xea824 || reg == 0x80f8 || (reg >= 0x730000 && reg <= 0x731668)))) {
        port->bad = true;
        return U32_MAX;
    }
    port->reads++;
    return readl(port->bar + 0x110000 + reg);
}

void gcl_engine_write(struct gcl_port *port, u32 reg, u32 value)
{
    u32 offset = reg;

    if (port->bad)
        return;
    if (port->run && reg >= 0x730000 && reg <= 0x731668)
        offset -= 0x730000;
    switch (offset) {
    case 0x044: case 0x080: case 0x130:
        if (!port->run) {
            port->bad = true;
            return;
        }
        fallthrough;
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

/* IMEM+DMEM DMA sources must remain valid until both PCI and the
 * individual engines are stopped. Keep CPU snapshots out of reach. */
#define GCL_LIVE_WORK (22 * PG)
#define GCL_SAVED (18 * PG)
struct gcl_live {
    u32 boot0, step;
    void *copy[3];
    size_t bytes[3];
    dma_addr_t addr[3];
    u64 dma[8], args[11], mmu[16];
    u32 start[16], stop[16], rpc[24];
    u32 vm[61];
    struct iommu_domain *domain;
    dma_addr_t frts_dma, method_dma;
    size_t frts_len;
    u32 method_bytes;
    void *methods;
    struct {
        u64 addr[2];
        u32 saved, current_window;
        bool active, used, closed, lost;
    } ap;
    u64 *root, binding[12];
    dma_addr_t root_dma;
    /* Separate from all cold drafts and the empty reference root. */
    u8 *image;
    dma_addr_t image_dma;
    size_t image_len;
    struct {
        void *cpu;
        dma_addr_t dma;
        bool sealed;
        u64 pa, bytes, elapsed, minimum, maximum, total;
        u64 ops_pa, cpu_ns;
        u32 naps;
        u32 uploaded, verified;
        u64 data_pa, prepare_ns, submit_ns, wait_ns, check_ns, polls, sleeps;
        u32 seq, done, kicks, wraps, split, payload, digest, src_crc;
        u32 sizes[8], mapped, words, freed, release, checked;
        bool backed, restored, enabled, disabled;
        u8 *saved;
    } gr;
    struct {
        u32 swaps, issued, ack, retired;
    } tlb;
    u32 tag, put, get;
    bool visited, submitted, fenced;
    struct {
        u32 done, fences, wraps, payload, smallest, largest;
        u32 groups, kicks, split, tail;
        u32 src_cross, mid_cross, dst_cross;
        u64 wait_ns, elapsed_ns;
    } stream;
    struct {
        u64 pa;
        u8 *saved;
        u32 page;
        bool backed, first, matched, restored;
    } data;
    u8 *work;
    u64 *leaf;
    bool launched, done;
    u32 seq_count, seq_op, seq_addr, seq_runs;
};

extern int gcl_ga102_booter(struct gcl_port *, u32, const u32 *, const u32 (*)[8],
                             const u64 *, u32, u32 *);
extern int gcl_gsp_live(struct gcl_port *, u8 *, size_t, const u64 *, u8 *, size_t, u32 *);
extern int gcl_mmu_live(const u64 *, const u64 *, u8 *, u64 *, u64 *);
int gcl_live_platform(struct gcl_port *, u64 *);
int gcl_live_launch(struct gcl_port *, u32, u32);
void gcl_live_sync(struct gcl_port *, u32);
void gcl_seq_trace(struct gcl_port *, u32, u32, u32);
int gcl_seq_core(struct gcl_port *, u32);
u32 gcl_seq_reg(struct gcl_port *, u32);
int gcl_seq_put(struct gcl_port *, u32, u32);

extern int gcl_ga102_seq_core(struct gcl_port *, u32, u32, u64, u32);

static bool gcl_seq_owned(struct gcl_port *port)
{
    struct gcl_live *run = port->run;

    return run && run->step >= 5 && run->launched && run->start[0] == 100 &&
           port->master && !port->pending && !port->bad;
}

void gcl_seq_trace(struct gcl_port *port, u32 index, u32 op, u32 addr)
{
    struct gcl_live *run = port->run;

    if (!run)
        return;
    if (!index)
        run->seq_runs++;
    run->seq_op = op;
    run->seq_addr = addr;
    run->seq_count = index + 1;
}

int gcl_seq_core(struct gcl_port *port, u32 op)
{
    struct gcl_live *run = port->run;
    int rc;

    if (!gcl_seq_owned(port) || op < 5 || op > 8)
        return -EPERM;
    rc = gcl_ga102_seq_core(port, op, run->boot0, run->dma[6], run->dma[7]);
    return port->bad ? -EIO : rc;
}

u32 gcl_seq_reg(struct gcl_port *port, u32 addr)
{
    if (!gcl_seq_owned(port) || (addr != 0x110040 && addr != 0x110118))
        return U32_MAX;
    return gcl_engine_read(port, addr - 0x110000);
}

int gcl_seq_put(struct gcl_port *port, u32 addr, u32 value)
{
    if (!gcl_seq_owned(port))
        return -EPERM;
    switch (addr) {
    case 0x110040: case 0x110104: case 0x110110: case 0x110114:
    case 0x110118: case 0x11011c: case 0x110128: case 0x110600:
    case 0x111180: case 0x111198: case 0x11119c: case 0x111210:
        gcl_engine_write(port, addr - 0x110000, value);
        return port->bad ? -EIO : 0;
    default:
        return -EPERM;
    }
}

extern int gcl_mmu_root(const u64 *, u8 *, const u64 *, u64 *);
int gcl_vm_root(struct gcl_port *, u64 *);
void gcl_vm_record(struct gcl_port *, const u32 *);

extern int gcl_ce_image(u8 *, size_t, u64, u64, u32, u32, u64);

extern int gcl_ce_advance(u8 *, size_t, u64, u64, u32, u64, u32, u32, u32);

#define GCL_RING_ENTRIES 512U
#define GCL_STREAM_NS (5ULL * NSEC_PER_SEC)

extern int gcl_ce_tlb_plan(u64, u64, u32, u32, u32, u64 *);
extern int gcl_gr_stage(u8 *, size_t, u64, u64, u32, u32, u32, u32, u64);
extern int gcl_gr_stream(u8 *, size_t, u64, u64, u32, u32, u64);
extern int gcl_gr_batch(u8 *, size_t, u64, u64, u32, u32, u32, u32, u64, u32 *);
extern int gcl_gr_progress(u32, u32, u32, u32, const u32 *);
extern int gcl_gr_program(u8 *, size_t, u64, u64, u32, u32, u64);
extern u32 gcl_gr_digest(const u8 *, size_t, u32);
extern int gcl_gr_pdb(u64 *, size_t, u64, u64, const u32 *);
extern int gcl_gr_tables(u8 *, size_t, u64, u64, const u32 *, u32);
extern int gcl_ce_batch(u8 *, size_t, u64, u64, u32, u64, u32, u32, u32, u32, u8 *, u32);

/* Independent of the Rust packet builder. Width counts contiguous virtual
 * pages per lane. Keep physical extent size separate from queue depth. */
struct gcl_ce_profile {
    u32 jobs, depth, width, payload, smallest, largest;
};

static const struct gcl_ce_profile gcl_ce_profiles[] = {
    [16] = { 1, 1, 1 },
    [17] = { 1, 1, 1 },
    [18] = { 2, 1, 1, 8192, 4096, 4096 },
    [19] = { 16, 1, 1, 20465, 1, 4096 },
    [20] = { 1040, 1, 1, 1330225, 1, 4096 },
    [21] = { 2, 2, 1, 8192, 4096, 4096 },
    [22] = { 16, 8, 1, 20465, 1, 4096 },
    [23] = { 1040, 8, 1, 1330225, 1, 4096 },
    [24] = { 1040, 7, 1, 1330225, 1, 4096 },
    [25] = { 2, 2, 2, 8194, 4097, 4097 },
    [26] = { 16, 4, 2, 24565, 1, 8192 },
    [27] = { 128, 4, 16, 8388608, 65536, 65536 },
    [28] = { 1040, 3, 16, 21632000, 4097, 65536 },
    [29] = { 128, 4, 16, 8388608, 65536, 65536 },
    [30] = { 4, 2, 2, 32768, 8192, 8192 },
    [31] = { 16, 2, 2, 131072, 8192, 8192 },
    [32] = { 1040, 2, 2, 8519680, 8192, 8192 },
    [33 ... 61] = { 0, 1, 1 }, /* GR does not use a CE job profile. */
};

static const struct gcl_ce_profile *gcl_profile(u32 step)
{
    static const struct gcl_ce_profile idle = { 0, 1, 1 };

    return step >= 16 && step < ARRAY_SIZE(gcl_ce_profiles) ? &gcl_ce_profiles[step] : &idle;
}

static u32 gcl_ce_depth(u32 step)
{
    return gcl_profile(step)->depth;
}

static u32 gcl_ce_jobs(u32 step)
{
    return gcl_profile(step)->jobs;
}

static u32 gcl_ce_pages(u32 step)
{
    const struct gcl_ce_profile *profile = gcl_profile(step);

    return profile->depth * profile->width;
}

static int gcl_batch_check(struct gcl_port *port, u32 done, u32 mode)
{
    struct gcl_live *run = port->run;
    u32 depth = gcl_ce_depth(run->step);

    if (depth < 2 || !run->data.pa || !run->data.saved)
        return -EINVAL;
    return gcl_ce_batch(run->image, run->image_len, run->image_dma, port->stage->mask,
                        run->tag, run->data.pa, gcl_ce_jobs(run->step), depth, done, mode,
                        mode == 2 ? run->data.saved + gcl_ce_pages(run->step) * PG : NULL,
                        run->step);
}

static int gcl_stream_check(struct gcl_port *port, u32 done, bool advance)
{
    struct gcl_live *run = port->run;

    return gcl_ce_advance(run->image, CH_LEN, run->image_dma, port->stage->mask,
                          run->tag, run->data.pa, gcl_ce_jobs(run->step), done, advance);
}

/* The GR draft owns a separate coherent allocation. Neither its root nor
 * its ring is ever exported to RM, the CE tree, or a hardware channel. */
static int gcl_gr_check(struct gcl_port *port, bool prepare)
{
    struct gcl_live *run = port->run;
    int rc;

    if (!run->gr.cpu || !run->gr.dma || prepare == run->gr.sealed)
        return -ESTALE;
    rc = gcl_gr_stage(run->gr.cpu, GCL_GR_LEN, run->gr.dma, port->stage->mask,
                      prepare, 1024, 0xfffffffeU, GCL_GR_TAG, 0);
    if (!rc && prepare)
        run->gr.sealed = true;
    return rc;
}

/* This root is distinct from the unpublished CE-side GR draft. A
 * previously unmapped PDE1 slot references the context allocation. */
struct gcl_gr_profile {
    u32 jobs, words, digest, depth;
};

#define GCL_SERIES 53U
#define GCL_CHAIN 54U
#define GCL_RESIDENT 55U
#define GCL_GROUP_FIRST 56U
#define GCL_WAIT_BUSY 59U
#define GCL_WAIT_HYBRID 60U
#define GCL_WAIT_LONG 61U
#define GCL_GROUP_LAST GCL_WAIT_LONG

extern int gcl_series_range(u8 *, size_t, u64, u64, u32, u64, u32, u64,
                            const u32 *, u64, u32, u32, u32);
extern int gcl_gr_range_progress(u32, u32, u32, u32, const u32 *, u32);

static bool gcl_resident(u32 step)
{
    return step >= GCL_RESIDENT && step <= GCL_GROUP_LAST;
}

extern int gcl_series_group(u8 *, size_t, u64, u64, u32, u64, u32, u64,
                            const u32 *, u64, u32, u32);

static bool gcl_is_chain(u32 step)
{
    return step == GCL_CHAIN || gcl_resident(step);
}

static bool gcl_is_series(u32 step)
{
    return step == GCL_SERIES || gcl_is_chain(step);
}

/* Host-only oracle, never published through GPU page tables. */
static u32 chain_expected[2 * PG / sizeof(u32)] __ro_after_init;
static u32 chain_src_crc __ro_after_init;
extern int gcl_chain_reference(u32 *, const u8 *, size_t, u32);
extern int gcl_series_chain(u8 *, size_t, u64, u64, u32, const u8 *, size_t, u64, u32, u64, const u32 *, u64, u32);
extern u64 gcl_gr_ops_pa(u64, u64, const u32 *, u32);

static u32 gcl_chain_crc(const u8 *page)
{
    u32 crc = ~0U, i, bit;

    for (i = 0; i < PG; i++) {
        crc ^= page[i];
        for (bit = 0; bit < 8; ++bit)
            crc = (crc >> 1) ^ (0xedb88320U & -(crc & 1U));
    }
    return ~crc;
}

static unsigned int gr_jobs;
module_param(gr_jobs, uint, 0400);
MODULE_PARM_DESC(gr_jobs, "Step 61 only: 1..4096 launches (zero selects 1031)");
static unsigned int gr_spin_us = 24;
static bool gr_vram;
module_param(gr_spin_us, uint, 0400);
module_param(gr_vram, bool, 0400);
extern u64 gcl_gr_data_pa(u64, u64, const u32 *);
extern int gcl_series_vram(u8 *, size_t, u64, u64, u32, const u8 *, size_t, u64, u32, u64);
#define GCL_SERIES_JOBS 519U
#define GCL_SERIES_MAX 8U
struct gcl_series_code {
    u32 len;
    u8 ops[PG]; /* Zero-padded immutable snapshot, bytecode limited to 2048. */
};

static char series_hex[GCL_SERIES_MAX * 4097] __ro_after_init;
module_param_string(gr_series, series_hex, sizeof(series_hex), 0);
static struct gcl_series_code series_code[GCL_SERIES_MAX] __ro_after_init;
static u32 series_count __ro_after_init;
static u32 series_crc[GCL_SERIES_JOBS] __ro_after_init;
static struct gcl_gr_profile series_profile __ro_after_init = {
    GCL_SERIES_JOBS, GCL_SERIES_JOBS * 129, 0, 1
};
extern int gcl_series_reference(const u8 *, size_t, u32, u32, u32 *);
extern int gcl_series_image(u8 *, size_t, u64, u64, u32, const u8 *, size_t, u64, u32);

/* Decode once before PCI registration. Keep only the bounded immutable
 * snapshots and their expected cumulative CRC at each retirement. */
static int __init gcl_series_init(bool chain)
{
    char *rest = series_hex, *code;
    u32 seq, crc = 0;

    while ((code = strsep(&rest, ":"))) {
        size_t n = strlen(code);
        struct gcl_series_code *slot;

        if (series_count >= GCL_SERIES_MAX || !n || n % 16)
            return -EINVAL;
        slot = &series_code[series_count++];
        if (n > 4096 || hex2bin(slot->ops, code, n / 2))
            return -EINVAL;
        slot->len = n / 2;
    }
    memzero_explicit(series_hex, sizeof(series_hex));
    if (series_count < 2)
        return -EINVAL;
    if (!chain && series_profile.jobs != ARRAY_SIZE(series_crc))
        return -EINVAL;
    for (seq = 0; seq < series_profile.jobs; ++seq) {
        const struct gcl_series_code *slot = &series_code[seq % series_count];

        if (chain) {
            if (gcl_chain_reference(chain_expected, slot->ops, slot->len, seq))
                return -EINVAL;
        } else {
            if (gcl_series_reference(slot->ops, slot->len, seq, crc, &series_crc[seq]))
                return -EINVAL;
            crc = series_crc[seq];
        }
        if (!(seq % 16))
            cond_resched();
    }
    if (chain) {
        chain_src_crc = gcl_chain_crc((const u8 *)chain_expected);
        crc = gcl_chain_crc((const u8 *)chain_expected + PG);
    }
    series_profile.digest = crc;
    return 0;
}

static const struct gcl_gr_profile *gcl_gr_profile(u32 step)
{
    static const struct gcl_gr_profile profiles[] = {
        { 2, 128, 0xc77818e8U, 1 },
        { 16, 5508, 0xa7d30154U, 1 },
        { 519, 178753, 0xce2a3de1U, 1 },
        { 2, 128, 0xc77818e8U, 2 },
        { 16, 5508, 0xa7d30154U, 4 },
        { 519, 178753, 0xce2a3de1U, 8 },
        { 519, 178753, 0xce2a3de1U, 7 },
    };
    u32 index = step - GCL_GR_REPEAT;

    if (gcl_is_series(step))
        return series_count >= 2 ? &series_profile : NULL;
    return index < ARRAY_SIZE(profiles) ? &profiles[index] : NULL;
}

struct gcl_program_profile {
    u32 id, instructions, digest;
};

/* Single-shot PCI test. Decode before binding either endpoint. No writable
 * sysfs parameter or client-supplied launch descriptor survives init. */
static char client_hex[4097] __ro_after_init;
module_param_string(gr_client, client_hex, sizeof(client_hex), 0);
static u8 client_ops[2048] __ro_after_init;
static struct gcl_program_profile client_profile __ro_after_init = { .id = 3 };
extern int gcl_client_reference(const u8 *, size_t, u32 *);
extern int gcl_client_image(u8 *, size_t, u64, u64, u32, const u8 *, size_t, u64);

int __init gcl_client_init(u32 step)
{
    size_t n = strlen(client_hex);

    if ((gr_spin_us != 24 && gr_spin_us != 80) ||
        (!gcl_is_series(step) && (gr_vram || gr_spin_us != 24)))
        return -EINVAL;
    if (gcl_is_chain(step) && (!gr_vram || gr_spin_us != 80))
        return -EINVAL;
    if ((gr_jobs && step != GCL_WAIT_LONG) || gr_jobs > 4096)
        return -EINVAL;
    if (step == GCL_WAIT_LONG) {
        series_profile.jobs = gr_jobs ?: 1031;
        series_profile.words = series_profile.jobs * 129;
    }
    if (step >= GCL_WAIT_BUSY && step <= GCL_WAIT_LONG)
        series_profile.depth = 8;
    else if (step >= GCL_GROUP_FIRST && step < GCL_WAIT_BUSY)
        series_profile.depth = 2U << (step - GCL_GROUP_FIRST);
    if (gcl_is_series(step))
        return n ? -EINVAL : gcl_series_init(gcl_is_chain(step));
    if (series_hex[0])
        return -EINVAL;
    if (step != 52)
        return n ? -EINVAL : 0;
    if (!n || n % 16 || n > sizeof(client_ops) * 2 ||
        hex2bin(client_ops, client_hex, n / 2))
        return -EINVAL;
    client_profile.instructions = n / 16;
    return gcl_client_reference(client_ops, n / 2, &client_profile.digest);
}

static const struct gcl_program_profile *gcl_program_profile(u32 step)
{
    static const struct gcl_program_profile programs[] = {
        { 0, 1, 0x5a5aac70U },
        { 1, 8, 0x38477020U },
        { 2, 256, 0xb0b86072U },
    };
    u32 index = step - GCL_GR_PROGRAM_FIRST;

    if (step == 52)
        return client_profile.instructions ? &client_profile : NULL;
    return index < ARRAY_SIZE(programs) ? &programs[index] : NULL;
}

static u32 gcl_gr_bias(u32 step)
{
    const struct gcl_program_profile *prog = gcl_program_profile(step);

    return prog ? prog->id : 0;
}

static u32 gcl_gr_bytes(u32 step)
{
    const struct gcl_gr_profile *p = gcl_gr_profile(step);

    if (gcl_resident(step) && p)
        return GCL_GR_IMAGE + PG + (p->depth - 1) * 4 * PG;
    if (gcl_is_series(step) || gcl_program_profile(step))
        return GCL_GR_IMAGE + PG;
    /* Each additional lane needs a private push buffer, release, input,
     * output, CB0 and QMD. Tables, ring and program remain shared. */
    return GCL_GR_IMAGE + (p ? p->depth - 1 : 0) * 6 * PG;
}

/* Count ring boundaries strictly inside a group, excluding boundaries
 * reached by the final entry of that group. Depth is fixed per channel. */
static u32 gcl_gr_splits(u32 jobs, u32 depth)
{
    u32 boundary, crossings = 0;

    for (boundary = GCL_RING_ENTRIES; boundary < jobs; boundary += GCL_RING_ENTRIES)
        crossings += boundary % depth != 0;
    return crossings;
}

static u32 gcl_gr_words(u32 seq)
{
    static const u32 lengths[] = { 1, 127, 128, 129, 1023, 1024, 65, 257 };

    return lengths[seq % ARRAY_SIZE(lengths)];
}

static int gcl_gr_image(struct gcl_port *port, u32 mode)
{
    struct gcl_live *run = port->run;
    const struct gcl_gr_profile *p = gcl_gr_profile(run->step);

    if (gcl_is_series(run->step)) {
        const struct gcl_series_code *slot;

        if (!p || run->gr.seq >= p->jobs || series_count < 2)
            return -EINVAL;
        if (run->step == GCL_WAIT_LONG && run->gr.data_pa)
            return gcl_series_range(run->image, run->image_len, run->image_dma, port->stage->mask,
                                    mode, run->gr.dma, run->gr.seq, run->gr.data_pa, chain_expected,
                                    run->gr.ops_pa, series_count, p->depth, p->jobs);
        if (p->depth > 1 && run->gr.data_pa)
            return gcl_series_group(run->image, run->image_len, run->image_dma, port->stage->mask,
                                    mode, run->gr.dma, run->gr.seq, run->gr.data_pa, chain_expected,
                                    run->gr.ops_pa, series_count, p->depth);
        slot = &series_code[run->gr.seq % series_count];
        if (gcl_is_chain(run->step) && run->gr.data_pa)
            return gcl_series_chain(run->image, run->image_len, run->image_dma, port->stage->mask,
                                    mode, slot->ops, slot->len, run->gr.dma, run->gr.seq,
                                    run->gr.data_pa, chain_expected, run->gr.ops_pa,
                                    gcl_resident(run->step) ? series_count : 0);
        if (run->gr.data_pa)
            return gcl_series_vram(run->image, run->image_len, run->image_dma, port->stage->mask,
                                   mode, slot->ops, slot->len, run->gr.dma, run->gr.seq,
                                   run->gr.data_pa);
        /* Before the VRAM lease only the single-lane SYS draft is published to the verifier. */
        return gcl_series_image(run->image, GCL_GR_IMAGE + PG, run->image_dma, port->stage->mask,
                                mode, slot->ops, slot->len, run->gr.dma, run->gr.seq);
    }
    if (run->step == 52)
        return gcl_client_image(run->image, run->image_len, run->image_dma, port->stage->mask,
                                mode, client_ops, client_profile.instructions * 8, run->gr.dma);
    if (gcl_program_profile(run->step))
        return gcl_gr_program(run->image, run->image_len, run->image_dma, port->stage->mask,
                               mode, gcl_gr_bias(run->step), run->gr.dma);
    if (p && p->depth > 1)
        return gcl_gr_batch(run->image, run->image_len, run->image_dma, port->stage->mask,
                            mode, run->gr.seq, p->jobs, p->depth, run->gr.dma,
                            mode == 5 ? &run->gr.digest : NULL);
    if (p)
        return gcl_gr_stream(run->image, run->image_len, run->image_dma, port->stage->mask,
                             mode, run->gr.seq, run->gr.dma);
    return gcl_gr_stage(run->image, run->image_len, run->image_dma, port->stage->mask,
                        mode, run->gr.words ?: 1, 0xfffffffeU, GCL_GR_TAG, run->gr.dma);
}

static int gcl_gr_validate(struct gcl_port *port, bool prepare)
{
    struct gcl_live *run = port->run;
    static const u32 counts[] = { 0, 0, 0, 1, 127, 128, 129, 1023, 1024 };
    u32 index = run->step - GCL_GR_FIRST;
    const struct gcl_program_profile *prog = gcl_program_profile(run->step);
    const struct gcl_gr_profile *p = gcl_gr_profile(run->step);
    u32 words;
    int rc;

    if (!run->gr.cpu || !run->gr.dma || run->image_len != gcl_gr_bytes(run->step) ||
        (!p && !prog && index >= ARRAY_SIZE(counts)))
        return -EINVAL;
    if (p && ((run->fenced && run->gr.done != p->jobs) ||
              (!run->fenced && (run->submitted || run->gr.done)) ||
              run->gr.seq != (run->fenced ? rounddown(p->jobs - 1, p->depth) : 0)))
        return -ESTALE;
    if (prog || gcl_is_series(run->step))
        words = 129;
    else
        words = p ? gcl_gr_words(run->fenced ? p->jobs - 1 : 0) : counts[index];
    if (prepare) {
        if (run->gr.sealed || run->gr.pa)
            return -ESTALE;
        run->gr.words = words;
        memset(run->gr.cpu, 0, GCL_GR_TABLES);
    }
    if (run->gr.words != words)
        return -ESTALE;
    rc = gcl_gr_image(port, prepare ? 1 : run->fenced ? 2 : 0);
    if (rc)
        return rc;
    if (!run->gr.sealed)
        return run->gr.pa || memchr_inv(run->gr.cpu, 0, GCL_GR_TABLES) ? -ESTALE : 0;
    return gcl_gr_tables(run->gr.cpu, GCL_GR_TABLES, run->gr.dma, run->gr.pa, run->gr.sizes, 0);
}

int gcl_gr_prepare(struct gcl_port *, u64, u64, const u32 *, u32);
int gcl_gr_event(struct gcl_port *, u32, u32);
int gcl_gr_prepare(struct gcl_port *port, u64 pa, u64 bytes, const u32 *sizes, u32 mapped)
{
    struct gcl_live *run = port->run;
    u64 limit = port->stage->first;
    int rc;

    lockdep_assert_held(&port->stage->lock);
    if (!gcl_seq_owned(port) || !port->installed || run->step < GCL_GR_FIRST ||
        run->gr.sealed || run->gr.pa || !sizes || !mapped || bytes > SZ_256M ||
        (u64)mapped * PG + GCL_GR_GOLD > bytes || !IS_ALIGNED(pa | bytes, PG) ||
        pa < SZ_1M || bytes > limit || pa > limit - bytes || limit > BIT_ULL(37) ||
        readl(port->bar) != run->boot0 || gcl_gr_validate(port, false))
        return -ESTALE;
    run->gr.pa = pa;
    run->gr.bytes = bytes;
    run->gr.mapped = mapped;
    memcpy(run->gr.sizes, sizes, sizeof(run->gr.sizes));
    rc = gcl_gr_tables(run->gr.cpu, GCL_GR_TABLES, run->gr.dma, pa, sizes, 1);
    if (rc)
        return rc;
    if (gr_vram) {
        u64 data_pa = gcl_gr_data_pa(pa, bytes, sizes);

        if (!gcl_is_series(run->step) || data_pa < pa || !IS_ALIGNED(data_pa, PG) ||
            data_pa > pa + bytes - GCL_GR_GOLD - 2 * PG)
            return -ERANGE;
        /* The first draft used SYS before the lease was known. Replace both
         * PTEs and verify the whole image before publishing this root. */
        if (gcl_resident(run->step)) {
            u64 ops = gcl_gr_ops_pa(pa, bytes, sizes, series_count);
            u64 len = (u64)series_count * PG;

            if (!ops || ops < pa || !IS_ALIGNED(ops, PG) || bytes < GCL_GR_GOLD + len ||
                ops > pa + bytes - GCL_GR_GOLD - len ||
                (ops < data_pa + 2 * PG && data_pa < ops + len))
                return -ERANGE;
            run->gr.ops_pa = ops;
        }
        run->gr.data_pa = data_pa;
        rc = gcl_gr_image(port, 1);
        if (rc)
            return rc;
    }
    run->gr.sealed = true;
    dma_wmb();
    return 0;
}

static int gcl_vm_check(struct gcl_port *port, bool prepare)
{
    struct gcl_live *run = port->run;
    struct gcl_stage *s = port->stage;
    int rc;
    u64 cfg[8] = { run->root_dma, s->channel_dma[0], s->mask, 0,
                   s->params[3] + 1, run->args[10], run->args[10], prepare };

    if (!run->root || !s->count || !run->args[10] ||
        run->args[3] != (((u32)port->p->bus->number << 8) | port->p->devfn))
        return -ESTALE;
    dma_rmb();
    rc = gcl_mmu_root(cfg, s->channel[0], run->root, run->binding);
    if (rc || run->step < 14)
        return rc;
    if (!run->image || !run->tag || (run->submitted && !run->fenced))
        return -ESTALE;
    if (run->step >= GCL_GR_FIRST)
        return gcl_gr_validate(port, prepare);
    if (run->step >= 30) {
        rc = gcl_gr_check(port, prepare);
        if (rc)
            return rc;
    }
    if (run->step >= 21 && run->data.pa) {
        if (prepare || (run->submitted && run->stream.done != gcl_ce_jobs(run->step)))
            return -ESTALE;
        return gcl_batch_check(port, run->stream.done, run->submitted ? 3 : 0);
    }
    if (run->step >= 18 && run->submitted) {
        if (prepare || run->stream.done != gcl_ce_jobs(run->step))
            return -ESTALE;
        rc = gcl_stream_check(port, run->stream.done, false);
        return rc == PG ? 0 : (rc < 0 ? rc : -EIO);
    }
    return gcl_ce_image(run->image, CH_LEN, run->image_dma, s->mask,
                        prepare ? 1 : run->fenced ? 2 : 0, run->tag, run->data.pa);
}

/* Validate each page of every private DMA extent before publication.
 * All coherent objects remain pinned until UNSET and global shutdown. */
static bool gcl_root_overlaps(dma_addr_t root, u64 base, size_t bytes)
{
    return base < root + PG && (base >= root || root - base < bytes);
}

static int gcl_vm_page(struct gcl_port *port, dma_addr_t root)
{
    struct gcl_live *run = port->run;
    struct gcl_stage *s = port->stage;
    unsigned int i;

    if (!root || !IS_ALIGNED(root, PG) || root > s->mask - (PG - 1) ||
        !run->domain || iommu_get_domain_for_dev(&port->p->dev) != run->domain ||
        !iommu_iova_to_phys(run->domain, root) ||
        gcl_root_overlaps(root, port->flush_dma, PG) ||
        gcl_root_overlaps(root, run->frts_dma, run->frts_len) ||
        gcl_root_overlaps(root, s->lib_dma, LIB_LEN) ||
        gcl_root_overlaps(root, s->boot_dma, BOOT_LEN))
        return -ERANGE;
    for (i = 0; i < s->count; i++)
        if (gcl_root_overlaps(root, s->channel_dma[i], CH_LEN))
            return -ERANGE;
    for (i = 0; i < s->n; i++)
        if (root == s->w->dma[i])
            return -ERANGE;
    for (i = 0; i < ARRAY_SIZE(run->copy); i++)
        if (gcl_root_overlaps(root, run->addr[i], run->bytes[i]))
            return -ERANGE;
    return 0;
}

static int gcl_vm_prepare(struct gcl_port *port, dma_addr_t frts, size_t bytes,
                          struct iommu_domain *domain)
{
    struct gcl_live *run = port->run;

    size_t off;
    int rc;

    run->domain = domain;
    run->frts_dma = frts;
    run->frts_len = bytes;
    run->root = dma_alloc_coherent(&port->p->dev, PG, &run->root_dma, GFP_KERNEL);
    if (!run->root)
        return -ENOMEM;
    if (gcl_vm_page(port, run->root_dma))
        return -ERANGE;
    memset(run->root, 0, PG);
    if (run->step >= 14) {
        /* Remap has a fifth output page, initially outside the tree. */
        run->image_len = run->step >= GCL_GR_FIRST ? gcl_gr_bytes(run->step) :
                         run->step >= 30 ? 17 * PG :
                         run->step >= 25 ? (8 + 2 * gcl_ce_pages(run->step)) * PG :
                         run->step >= 21 ? 24 * PG : CH_LEN;
        run->image = dma_alloc_coherent(&port->p->dev, run->image_len,
                                        &run->image_dma, GFP_KERNEL);
        if (!run->image)
            return -ENOMEM;
        if (run->image_dma > port->stage->mask - (run->image_len - 1))
            return -ERANGE;
        for (off = 0; off < run->image_len; off += PG) {
            dma_addr_t page = run->image_dma + off;
            if (page == run->root_dma || gcl_vm_page(port, page))
                return -ERANGE;
        }
        if (run->step >= 30) {
            run->gr.cpu = dma_alloc_coherent(&port->p->dev, GCL_GR_ALLOC(run),
                                             &run->gr.dma, GFP_KERNEL);
            if (!run->gr.cpu)
                return -ENOMEM;
            if (run->gr.dma > port->stage->mask - (GCL_GR_ALLOC(run) - 1))
                return -ERANGE;
            for (off = 0; off < GCL_GR_ALLOC(run); off += PG) {
                dma_addr_t page = run->gr.dma + off;

                if (page == run->root_dma || gcl_vm_page(port, page) ||
                    gcl_root_overlaps(page, run->image_dma, run->image_len))
                    return -ERANGE;
            }
        }
        /* Disjoint low/high tag halves for up to 1040 jobs with two
         * nonzero completions each. The low half never wraps. */
        run->tag = (get_random_u32() & 0x7ffeffffU) ?: 1;
        if (run->step >= 17 && run->step < GCL_GR_FIRST) {
            run->data.saved = kvzalloc(3 * gcl_ce_pages(run->step) * PG, GFP_KERNEL);
            if (!run->data.saved)
                return -ENOMEM;
        }
    }
    rc = gcl_vm_check(port, true);
    dma_wmb();
    return rc;
}

/* Called exactly once, with the allocator's pinned data extent, after
 * discovery and before the first RM allocation for this address space. */
int gcl_ce_data(struct gcl_port *, u64, u32);
int gcl_ce_data(struct gcl_port *port, u64 pa, u32 pages)
{
    struct gcl_live *run = port->run;
    u64 limit = port->stage->first;
    int rc;

    lockdep_assert_held(&port->stage->lock);
    if (!gcl_seq_owned(port) || !port->installed || run->step < 17 ||
        !run->data.saved || run->data.pa || run->ap.used || run->vm[3] ||
        run->done || readl(port->bar) != run->boot0 ||
        pages != gcl_ce_pages(run->step) ||
        limit > BIT_ULL(37) || limit < SZ_1M + pages * PG ||
        !IS_ALIGNED(pa, PG) || pa < SZ_1M || pa > limit - pages * PG)
        return -EPERM;
    rc = gcl_vm_check(port, false);
    if (rc)
        return rc;
    run->data.pa = pa;
    rc = pages > 1 ? gcl_batch_check(port, 0, 1) :
                     gcl_ce_image(run->image, CH_LEN, run->image_dma, port->stage->mask,
                                  1, run->tag, pa);
    dma_wmb();
    return rc;
}

int gcl_vm_root(struct gcl_port *port, u64 *out)
{
    struct gcl_live *run = port->run;
    int rc;

    if (!out || !gcl_seq_owned(port))
        return -EPERM;
    out[0] = out[1] = out[2] = 0;
    if (run->step == 5)
        return 0;
    if (run->step < 6 || !port->installed || readl(port->bar) != run->boot0)
        return -ENODEV;
    rc = gcl_vm_check(port, false);
    if (!rc) {
        out[0] = run->step >= 14 ? run->image_dma : run->binding[0];
        out[1] = run->binding[1];
        out[2] = run->step - 6;
        dma_wmb();
    }
    return rc;
}

/* GA102 PRAMIN, nv50_instmem_set_bar0_window_addr and g84_bar_flush.
 * Stage lock is per PCI function and held through shutdown. No IRQ path
 * in this driver touches the selector. No user-controlled MMIO access. */
#define GCL_WINDOW 0x001700
#define GCL_APERTURE 0x700000
#define GCL_PFLUSH 0x070000
#define GCL_FLUSH_LO 0x100c10
#define GCL_FLUSH_HI 0x100c40

static int gcl_method_check(struct gcl_port *port)
{
    struct gcl_live *run = port->run;
    size_t i;

    if (!run->methods || !run->method_bytes || run->method_bytes > SZ_64K ||
        run->method_dma > port->stage->mask - (PAGE_ALIGN(run->method_bytes) - 1))
        return -EINVAL;
    for (i = 0; i < PAGE_ALIGN(run->method_bytes); i += PG) {
        dma_addr_t pa = run->method_dma + i;
        if (pa == run->root_dma || gcl_vm_page(port, pa) ||
            (run->gr.cpu && gcl_root_overlaps(pa, run->gr.dma, GCL_GR_ALLOC(run))) ||
            (run->image && gcl_root_overlaps(pa, run->image_dma, run->image_len)))
            return -ERANGE;
    }
    dma_rmb();
    return memchr_inv(run->methods, 0, PAGE_ALIGN(run->method_bytes)) ? -EIO : 0;
}

static int gcl_method_prepare(struct gcl_port *port, u32 bytes)
{
    struct gcl_live *run = port->run;

    if (run->methods || !bytes || bytes > SZ_64K)
        return -EINVAL;
    run->method_bytes = bytes;
    run->methods = dma_alloc_coherent(&port->p->dev, PAGE_ALIGN(bytes),
                                      &run->method_dma, GFP_KERNEL);
    if (!run->methods)
        return -ENOMEM;
    memset(run->methods, 0, PAGE_ALIGN(bytes));
    dma_wmb();
    return gcl_method_check(port);
}

int gcl_pramin_open(struct gcl_port *, u64, u64, u32, u32);
int gcl_pramin_io(struct gcl_port *, u32, u32, u8 *);

static bool gcl_pramin_valid(u32 v)
{
    return v != U32_MAX && (v >> 16) != 0xbadf;
}

int gcl_pramin_open(struct gcl_port *port, u64 a, u64 b, u32 write, u32 methods)
{
    struct gcl_live *run = port->run;
    u64 limit = port->stage->first;
    int rc;

    lockdep_assert_held(&port->stage->lock);
    if (!gcl_seq_owned(port) || !port->installed || run->step < 8 ||
        run->step >= ARRAY_SIZE(gcl_ce_profiles) || write != (run->step >= 9) || run->ap.used ||
        (!!methods != (run->step >= 10)) ||
        run->done || !run->root || run->vm[3] || limit > BIT_ULL(37) ||
        limit < SZ_1M + 2 * PG || min(a, b) < SZ_1M || a == b ||
        (run->step >= GCL_GR_FIRST && (!run->gr.pa || a - run->gr.pa < run->gr.bytes ||
                                       b - run->gr.pa < run->gr.bytes)) ||
        (run->step >= 17 && run->step < GCL_GR_FIRST && (!run->data.pa || a - run->data.pa < gcl_ce_pages(run->step) * PG ||
                             b - run->data.pa < gcl_ce_pages(run->step) * PG)) ||
        max(a, b) > limit - PG || !IS_ALIGNED(a | b, PG))
        return -EPERM;
    if (readl(port->bar) != run->boot0 || gcl_vm_check(port, false))
        return -EIO;
    if (methods) {
        rc = gcl_method_prepare(port, methods);
        if (rc)
            return rc;
    }
    run->ap.saved = readl(port->bar + GCL_WINDOW);
    if (!gcl_pramin_valid(run->ap.saved))
        return -ENODEV;
    run->ap.current_window = run->ap.saved;
    run->ap.addr[0] = a;
    run->ap.addr[1] = b;
    run->ap.used = true;
    run->ap.active = true;
    return 0;
}

static int gcl_pramin_flush(struct gcl_port *port)
{
    u64 end = gcl_engine_time() + 2000000;
    u32 value, polls = 0;

    wmb();
    writel(1, port->bar + GCL_PFLUSH);
    do {
        value = readl(port->bar + GCL_PFLUSH);
        if (!gcl_pramin_valid(value))
            return -EIO;
        if (!(value & BIT(1)))
            return 0;
        /* Short drains should not incur a fixed ten-microsecond delay. */
        if (polls++ < 4)
            cpu_relax();
        else
            gcl_engine_wait(10);
    } while (gcl_engine_time() < end);
    return -ETIMEDOUT;
}

/* op 0/1 = exactly one 4 KiB read/write, 2 = drain, 3 = close. The
 * saved pages occupy slots 0 and 1 of private CPU scratch. Only slot 2
 * can be used as a write source, slot 3 holds the independent readback. */
int gcl_pramin_io(struct gcl_port *port, u32 op, u32 slot, u8 *buf)
{
    struct gcl_live *run = port->run;
    void __iomem *mmio = port->bar;
    u32 selector, i, offset;
    u64 pa;

    lockdep_assert_held(&port->stage->lock);
    if (!run || !run->ap.active || op > 3 || slot > 2 ||
        (op >= 2 && (slot || buf)) || ((op == 1 || op == 2) && run->step < 9))
        return -EPERM;
    if (slot == 2) {
        u32 pages = gcl_ce_pages(run->step);
        u8 *saved;

        if (run->step < 17 || !run->data.pa || !run->data.saved ||
            run->data.page >= pages)
            return -EPERM;
        saved = run->data.saved + run->data.page * PG;
        /* Before submission read twice. Never overwrite the backup or the
         * expected page after submission, even during a failed readback. */
        if (op == 0 && (run->data.backed ? buf != saved + 2 * pages * PG :
                        (buf != saved && buf != saved + pages * PG)))
            return -EPERM;
        if (op == 1 && (!run->data.backed || !run->fenced || buf != saved))
            return -EPERM;
    } else if ((op == 0 && buf != run->work + GCL_SAVED + slot * PG &&
                buf != run->work + GCL_SAVED + 3 * PG) ||
               (op == 1 && buf != run->work + GCL_SAVED + 2 * PG)) {
        return -EPERM;
    }
    if (op == 3)
        run->ap.active = false;
    if (!gcl_seq_owned(port) || !port->installed || readl(mmio) != run->boot0 ||
        readl(mmio + GCL_WINDOW) != run->ap.current_window) {
        run->ap.lost = true;
        return -ENODEV;
    }
    if (op == 3) {
        writel(run->ap.saved, mmio + GCL_WINDOW);
        run->ap.closed = readl(mmio + GCL_WINDOW) == run->ap.saved;
        return run->ap.closed ? 0 : -EIO;
    }
    if (run->ap.lost)
        return -EIO;
    if (op == 2)
        return gcl_pramin_flush(port);

    pa = slot == 2 ? run->data.pa + run->data.page * PG : run->ap.addr[slot];
    selector = (pa & ~((u64)SZ_1M - 1)) >> 16;
    offset = GCL_APERTURE + (pa & (SZ_1M - 1));
    writel(selector, mmio + GCL_WINDOW);
    run->ap.current_window = selector;
    if (readl(mmio + GCL_WINDOW) != selector)
        goto lost;
    for (i = 0; i < PG; i += sizeof(u32)) {
        if (op)
            writel(get_unaligned_le32(buf + i), mmio + offset + i);
        else
            put_unaligned_le32(readl(mmio + offset + i), buf + i);
    }
    if (op)
        wmb();
    if (readl(mmio + GCL_WINDOW) == selector && readl(mmio) == run->boot0)
        return 0;
lost:
    run->ap.lost = true;
    return -EIO;
}

int gcl_ce_ready(struct gcl_port *, u64 *);

/* Return the selector to its idle value before firmware can own RAMIN.
 * The private root and method buffer stay pinned through global drain. */
/* A single-use GR lease, held through global shutdown. Back up the
 * entire reserved interval, including alignment gaps. Do not copy any
 * device memory into a log or make it available to the client. */
static int gcl_gr_vram(struct gcl_port *port, bool restore)
{
    struct gcl_live *r = port->run;
    void __iomem *bar = port->bar;
    u32 original, sel;
    size_t off, chunk;
    u8 *scratch;
    int rc = 0;

    if (!r->gr.sealed || !r->gr.bytes || r->gr.restored || r->gr.backed != restore ||
        readl(bar) != r->boot0 || r->ap.lost ||
        !gcl_seq_owned(port) ||
        (restore && (r->vm[2] != 0x3ff || r->vm[42] || r->vm[0] || r->vm[12] ||
                     !r->ap.closed || r->gr.freed != (r->step >= 34) + (r->step >= 35) ||
                     (r->step >= 35 && !r->gr.disabled) || (r->step >= 36 && !r->fenced))))
        return -ESTALE;
    if (r->step == GCL_GR_FIRST) {
        if (restore)
            r->gr.restored = true;
        else
            r->gr.backed = true;
        return 0; /* discovery does not allocate a channel */
    }
    if (!restore) {
        r->gr.saved = kvzalloc(r->gr.bytes + 4 * PG + GCL_GR_GOLD, GFP_KERNEL);
        if (!r->gr.saved)
            return -ENOMEM;
    }
    if (!r->gr.saved)
        return -ESTALE;
    scratch = r->gr.saved + r->gr.bytes;
    original = readl(bar + GCL_WINDOW);
    /* Restore after confirmed channel, VASpace and client release.
     * There must be no slow PCI reads between GSP HALT and SEC2. */
    if (!gcl_pramin_valid(original) || (!restore && original != r->ap.saved) ||
        (restore && !r->ap.closed)) {
        dev_err(&port->p->dev, "GCL_GR_BANK restore=%u valid=%u closed=%u\n",
                restore, gcl_pramin_valid(original), r->ap.closed);
        return -EIO;
    }
    for (off = 0; off < r->gr.bytes; off += chunk) {
        u64 pa = r->gr.pa + off;
        u32 within = pa & (SZ_1M - 1);
        void __iomem *win = bar + GCL_APERTURE + within;

        chunk = min_t(size_t, SZ_1M - within, r->gr.bytes - off);
        sel = (pa - within) >> 16;
        writel(sel, bar + GCL_WINDOW);
        if (readl(bar + GCL_WINDOW) != sel || readl(bar) != r->boot0)
            goto lost;
        if (!restore) {
            memcpy_fromio(r->gr.saved + off, win, chunk);
            memcpy_fromio(scratch, win, chunk);
            if (memcmp(scratch, r->gr.saved + off, chunk)) {
                rc = -EILSEQ;
                break;
            }
        } else {
            memcpy_toio(win, r->gr.saved + off, chunk);
            if (gcl_pramin_flush(port))
                goto lost;
            memcpy_fromio(scratch, win, chunk);
            if (memcmp(scratch, r->gr.saved + off, chunk))
                rc = -EILSEQ;
        }
        if (readl(bar + GCL_WINDOW) != sel || readl(bar) != r->boot0)
            goto lost;
        cond_resched();
    }
    if (!restore && !rc) {
        r->gr.backed = true;
        for (off = 0; off < r->gr.bytes; off += chunk) {
            u64 pa = r->gr.pa + off;
            u32 within = pa & (SZ_1M - 1);

            chunk = min_t(size_t, SZ_1M - within, r->gr.bytes - off);
            sel = (pa - within) >> 16;
            writel(sel, bar + GCL_WINDOW);
            if (readl(bar + GCL_WINDOW) != sel || readl(bar) != r->boot0)
                goto lost;
            memset_io(bar + GCL_APERTURE + within, 0, chunk);
            if (gcl_pramin_flush(port) || readl(bar + GCL_WINDOW) != sel)
                goto lost;
        }
    }
    writel(original, bar + GCL_WINDOW);
    if (readl(bar + GCL_WINDOW) != original)
        goto lost;
    if (!rc && restore)
        r->gr.restored = true;
    return rc;
lost:
    dev_err(&port->p->dev, "GCL_GR_WINDOW restore=%u offset=%zu\n", restore, off);
    r->ap.lost = true;
    return -EIO;
}

int gcl_gr_restore(struct gcl_port *);
int gcl_gr_restore(struct gcl_port *port)
{
    lockdep_assert_held(&port->stage->lock);
    return gcl_gr_vram(port, true);
}

static int gcl_gr_bootstrap(struct gcl_port *, bool);

int gcl_ce_ready(struct gcl_port *port, u64 *method)
{
    struct gcl_live *run = port->run;

    lockdep_assert_held(&port->stage->lock);
    if (!method || !gcl_seq_owned(port) || !port->installed || run->step < 11 ||
        !run->ap.active || run->ap.lost || run->done || run->vm[3] ||
        readl(port->bar) != run->boot0 ||
        readl(port->bar + GCL_WINDOW) != run->ap.current_window ||
        gcl_vm_check(port, false) || gcl_method_check(port))
        return -EIO;
    if (run->step >= 17 && run->step < GCL_GR_FIRST) {
        u32 pages = gcl_ce_pages(run->step), i;

        if (!run->data.saved || run->data.backed)
            return -ESTALE;
        for (i = 0; i < pages; i++) {
            u8 *saved = run->data.saved + i * PG;

            run->data.page = i;
            if (gcl_pramin_io(port, 0, 2, saved) ||
                gcl_pramin_io(port, 0, 2, saved + pages * PG) ||
                memcmp(saved, saved + pages * PG, PG) ||
                !memcmp(saved, run->image + (8 + i) * PG, PG))
                return -ESTALE;
        }
        run->data.page = 0;
        run->data.backed = true;
    }
    writel(run->ap.saved, port->bar + GCL_WINDOW);
    run->ap.current_window = run->ap.saved;
    if (readl(port->bar + GCL_WINDOW) != run->ap.saved) {
        run->ap.lost = true;
        return -EIO;
    }
    if (run->step >= GCL_GR_FIRST) {
        int rc = gcl_gr_vram(port, false);

        if (!rc && run->step >= 34)
            rc = gcl_gr_bootstrap(port, false);
        if (rc)
            return rc;
    }
    dma_wmb();
    *method = run->method_dma;
    return 0;
}

/* Called after STOP and FREE of both the CE object and its channel.
 * Independently compare actual VRAM, then put back all original pages,
 * even if the data did not match. Never restore through a lost window. */
int gcl_ce_restore(struct gcl_port *);
int gcl_ce_restore(struct gcl_port *port)
{
    struct gcl_live *run = port->run;
    u32 pages = gcl_ce_pages(run->step), i;
    u8 *saved, *expected, *actual;
    int rc;

    lockdep_assert_held(&port->stage->lock);
    if (!gcl_seq_owned(port) || !port->installed || run->step < 17 ||
        !run->data.backed || !run->data.saved || !run->submitted ||
        !run->fenced || !run->data.first || run->data.restored ||
        run->stream.done != gcl_ce_jobs(run->step) ||
        run->put != run->stream.done % GCL_RING_ENTRIES ||
        run->get != run->put || run->done || run->vm[3])
        return -EPERM;
    saved = run->data.saved;
    expected = pages == 1 ? run->image + 8 * PG : saved + pages * PG;
    actual = saved + 2 * pages * PG;
    dma_rmb();
    for (i = 0; i < pages; i++) {
        run->data.page = i;
        rc = gcl_pramin_io(port, 0, 2, actual + i * PG);
        if (rc)
            return rc;
    }
    run->data.matched = !memcmp(actual, expected, pages * PG);
    for (i = 0; i < pages; i++) {
        run->data.page = i;
        rc = gcl_pramin_io(port, 1, 2, saved + i * PG);
        if (!rc)
            rc = gcl_pramin_io(port, 2, 0, NULL);
        if (!rc)
            rc = gcl_pramin_io(port, 0, 2, actual + i * PG);
        if (rc)
            return rc;
    }
    run->data.page = 0;
    run->data.restored = !memcmp(saved, actual, pages * PG);
    return run->data.matched && run->data.restored ? 0 : -EIO;
}

/* C56F USERD GP_GET/GP_PUT, GA102 VFN USER + NV_USERMODE_NOTIFY_CHANNEL.
 * The VRAM selector is not shared. Each doorbell publishes a whole group on the
 * private channel after both releases and cursor checks for its predecessor. */
#define GCL_GP_GET 0x88
#define GCL_GP_PUT 0x8c
#define GCL_DOORBELL (0xb80000 + 0x30000 + 0x90)
#define GCL_FENCE_OFFSET (7 * PG)

/* The lock owner has reclaimed the previous group. PUT is the only
 * CPU-written USERD word. GET alone never proves that CE finished DMA. */
/* Save the two verified bootstrap pages before the temporary channel.
 * Reinitialize them only after the C797 and C56F FREE replies. */
static int gcl_gr_bootstrap(struct gcl_port *port, bool restore)
{
    struct gcl_live *r = port->run;
    void __iomem *bar = port->bar;
    u8 *saved;
    u32 i;

    if (!r->gr.saved || !r->gr.backed || !r->ap.active || r->ap.lost ||
        readl(bar + GCL_WINDOW) != r->ap.saved || readl(bar) != r->boot0)
        return -ESTALE;
    saved = r->gr.saved + r->gr.bytes;
    if (!restore) {
        u64 pd = r->gr.pa + r->gr.bytes - GCL_GR_GOLD;
        u8 *staging = saved + 4 * PG;

        if (gcl_gr_pdb((u64 *)staging, GCL_GR_GOLD, pd, r->gr.pa, r->gr.sizes))
            return -EINVAL;
        for (i = 0; i < GCL_GR_GOLD / PG; i++) {
            u64 pa = pd + i * PG;
            u32 sel = (pa & ~(u64)(SZ_1M - 1)) >> 16;
            void __iomem *win = bar + GCL_APERTURE + (pa & (SZ_1M - 1));

            writel(sel, bar + GCL_WINDOW);
            if (readl(bar + GCL_WINDOW) != sel || readl(bar) != r->boot0)
                goto lost;
            memcpy_toio(win, staging + i * PG, PG);
            if (gcl_pramin_flush(port))
                goto lost;
            memcpy_fromio(saved, win, PG);
            if (memcmp(staging + i * PG, saved, PG))
                goto lost;
        }
    }
    for (i = 0; i < 2; i++) {
        u64 pa = r->ap.addr[i];
        u32 selector = (pa & ~(u64)(SZ_1M - 1)) >> 16;
        void __iomem *win = bar + GCL_APERTURE + (pa & (SZ_1M - 1));

        writel(selector, bar + GCL_WINDOW);
        if (readl(bar + GCL_WINDOW) != selector || readl(bar) != r->boot0)
            goto lost;
        if (restore) {
            memcpy_toio(win, saved + i * PG, PG);
            if (gcl_pramin_flush(port))
                goto lost;
        } else {
            memcpy_fromio(saved + i * PG, win, PG);
        }
        memcpy_fromio(saved + 2 * PG, win, PG);
        if (memcmp(saved + i * PG, saved + 2 * PG, PG) ||
            readl(bar + GCL_WINDOW) != selector || readl(bar) != r->boot0)
            goto lost;
        /* Managed VASpace: let RM construct golden RAMIN from zero.
         * Never offer the application SYS root to the temporary channel. */
        if (!restore) {
            memset_io(win, 0, PG);
            if (gcl_pramin_flush(port))
                goto lost;
            memcpy_fromio(saved + 2 * PG, win, PG);
            if (memchr_inv(saved + 2 * PG, 0, PG))
                goto lost;
        }
    }
    writel(r->ap.saved, bar + GCL_WINDOW);
    if (readl(bar + GCL_WINDOW) == r->ap.saved)
        return 0;
lost:
    r->ap.lost = true;
    return -EIO;
}

/* Each release is on a private page of the coherent SYS image. Slot
 * zero preserves the original one-command layout. Slots 1..7 follow
 * the prefetch guard in groups of six consecutive physical pages. */
static u32 gcl_gr_signal(const struct gcl_live *r, u32 lane)
{
    size_t first = gcl_resident(r->step) ? 16 : 15;
    size_t stride = gcl_resident(r->step) ? 4 : 6;
    size_t off = lane ? (first + stride * (lane - 1)) * PG : GCL_FENCE_OFFSET;
    const __le32 *word = (const __le32 *)(r->image + off);

    return le32_to_cpu(READ_ONCE(*word));
}

/* Called only with no in-flight jobs. Each page can be in a different
 * BAR0 window. The SYS data pages remain private verification mirrors. */
static int gcl_gr_transfer(struct gcl_port *port, u32 selector, bool upload)
{
    struct gcl_live *r = port->run;
    void __iomem *bar = port->bar;
    u32 page;

    if (!gr_vram || !gcl_is_series(r->step) || !r->gr.backed || !r->gr.sealed ||
        r->gr.restored || r->ap.lost || !r->ap.active || !gcl_seq_owned(port) ||
        !r->gr.data_pa || r->gr.data_pa != gcl_gr_data_pa(r->gr.pa, r->gr.bytes, r->gr.sizes) ||
        readl(bar + GCL_WINDOW) != selector || readl(bar) != r->boot0)
        return -ESTALE;
    if (gcl_resident(r->step) && (!r->gr.ops_pa ||
        r->gr.ops_pa != gcl_gr_ops_pa(r->gr.pa, r->gr.bytes, r->gr.sizes, series_count)))
        return -ESTALE;
    for (page = 0; page < 2 + (gcl_resident(r->step) ? series_count : 0); page++) {
        bool code = page >= 2;
        u64 pa = code ? r->gr.ops_pa + (u64)(page - 2) * PG : r->gr.data_pa + (u64)page * PG;
        u32 within = pa & (SZ_1M - 1);
        u32 bank = (pa - within) >> 16;
        void __iomem *window = bar + GCL_APERTURE + within;
        u8 *mirror = r->image + (code ? 14 : 8 + page) * PG;
        const u8 *source = code ? series_code[page - 2].ops : mirror;

        writel(bank, bar + GCL_WINDOW);
        if (readl(bar + GCL_WINDOW) != bank || readl(bar) != r->boot0)
            goto lost;
        if (upload) {
            memcpy_toio(window, source, PG);
            if (gcl_pramin_flush(port))
                goto lost;
        }
        if (!upload || code)
            memcpy_fromio(mirror, window, PG);
        if (readl(bar + GCL_WINDOW) != bank || readl(bar) != r->boot0)
            goto lost;
        if (code) {
            if (memcmp(mirror, source, PG)) {
                writel(selector, bar + GCL_WINDOW);
                if (readl(bar + GCL_WINDOW) != selector || readl(bar) != r->boot0)
                    goto lost;
                return -EILSEQ;
            }
            if (upload)
                r->gr.uploaded += PG;
            else
                r->gr.verified += PG;
        }
    }
    writel(selector, bar + GCL_WINDOW);
    if (readl(bar + GCL_WINDOW) != selector || readl(bar) != r->boot0)
        goto lost;
    return 0;
lost:
    r->ap.lost = true;
    return -EIO;
}

static int gcl_gr_group(struct gcl_port *port, void __iomem *userd, u32 selector,
                        u32 runlist, u32 seq, u64 deadline)
{
    struct gcl_live *r = port->run;
    const struct gcl_gr_profile *p = gcl_gr_profile(r->step);
    void __iomem *bar = port->bar;
    u32 depth = p ? p->depth : 1, jobs = p ? p->jobs : 1;
    u32 cursor = seq % GCL_RING_ENTRIES, count, next, lane, snapshot[8];
    u64 start, spin_until, doorbell, prepare = ktime_get_ns();
    int rc;

    if (!depth || depth > ARRAY_SIZE(snapshot) || seq >= jobs || seq % depth ||
        r->image_len != gcl_gr_bytes(r->step) ||
        !gcl_seq_owned(port) || readl(bar + GCL_WINDOW) != selector ||
        readl(bar) != r->boot0 || r->gr.done != seq || r->gr.kicks != seq / depth ||
        r->put != cursor || r->get != cursor ||
        readl(userd + GCL_GP_PUT) != cursor || readl(userd + GCL_GP_GET) != cursor)
        return -ESTALE;
    count = min(depth, jobs - seq);
    next = (seq + count) % GCL_RING_ENTRIES;
    if (seq) {
        /* Only the last group can be short. Confirm the previous full
         * group before Rust verifies its image and prepares successors. */
        if (r->gr.release != GCL_GR_TAG + seq - 1)
            return -ESTALE;
        for (lane = 0; lane < depth; lane++)
            if (gcl_gr_signal(r, lane) != GCL_GR_TAG + seq - depth + lane)
                return -ESTALE;
        dma_rmb();
        if (gcl_is_series(r->step) &&
            (r->gr.seq != seq - depth || (depth == 1 && gcl_gr_image(port, 2))))
            return -ESTALE;
        r->gr.seq = seq;
        rc = gcl_gr_image(port, 4);
        if (rc)
            return rc;
    }
    if (p && !gcl_is_series(r->step))
        r->gr.words = gcl_gr_words(seq + count - 1);
    for (lane = 0; lane < count; lane++)
        if (gcl_gr_signal(r, lane))
            return -ESTALE;

    if (gr_vram && (!gcl_is_chain(r->step) || !seq)) {
        rc = gcl_gr_transfer(port, selector, true);
        if (rc)
            return rc;
    }
    start = ktime_get_ns();
    if (start >= deadline)
        return -ETIMEDOUT;
    r->submitted = true;
    dma_wmb();
    writel(next, userd + GCL_GP_PUT);
    if (gcl_pramin_flush(port)) {
        r->ap.lost = true;
        return -EIO;
    }
    r->put = readl(userd + GCL_GP_PUT);
    if (r->put != next || readl(bar + GCL_WINDOW) != selector || readl(bar) != r->boot0)
        return -EIO;
    wmb();
    writel(runlist << 16, bar + GCL_DOORBELL);
    r->gr.kicks++;
    /* Observe the coherent release locally during the short path. Avoid
     * an MMIO round trip per poll. Once the release arrives, GP_GET,
     * PUT and the complete readback are still required before reuse. */
    doorbell = ktime_get_ns();
    spin_until = doorbell + gr_spin_us * NSEC_PER_USEC;
    if (r->step == GCL_WAIT_HYBRID || r->step == GCL_WAIT_LONG) {
        /* Sleep once per group. Only the diagnostic profile uses this
         * estimate. Preserve the absolute watchdog and every release check. */
        u32 nap_us = 12 * count;

        usleep_range(nap_us, nap_us + 10);
        r->gr.naps++;
        spin_until = ktime_get_ns() + gr_spin_us * NSEC_PER_USEC;
    }
    do {
        for (lane = 0; lane < count; lane++)
            snapshot[lane] = gcl_gr_signal(r, lane);
        r->gr.release = snapshot[count - 1];
        if (r->gr.release || ktime_get_ns() >= spin_until) {
            r->get = readl(userd + GCL_GP_GET);
            r->gr.polls++;
        }
        if (r->step == GCL_WAIT_LONG)
            rc = gcl_gr_range_progress(seq, count, r->get, 0, snapshot, jobs);
        else
            rc = gcl_gr_progress(seq, count, r->get, gcl_gr_bias(r->step), snapshot);
        if (rc < 0)
            return rc;
        if (rc == 1) {
            u64 end, ns;

            dma_rmb();
            end = ktime_get_ns();
            if (end > deadline || end <= start)
                return -ETIMEDOUT;
            if (readl(userd + GCL_GP_PUT) != next || readl(bar + GCL_WINDOW) != selector)
                return -ESTALE;
            if (gr_vram && (!gcl_is_chain(r->step) || seq + count == jobs)) {
                rc = gcl_gr_transfer(port, selector, false);
                if (rc)
                    return rc;
            }
            rc = gcl_gr_image(port, depth > 1 && !gcl_is_chain(r->step) ? 5 : 2);
            if (rc) {
                dev_err(&port->p->dev, "GCL_GR_MISMATCH seq=%u byte=%d rc=%d\n",
                        seq, gcl_gr_image(port, 3), rc);
                return rc;
            }
            if (gcl_is_chain(r->step)) {
                if (seq + count == jobs) {
                    r->gr.src_crc = gcl_chain_crc(r->image + 8 * PG);
                    r->gr.digest = gcl_chain_crc(r->image + 9 * PG);
                    if (r->gr.src_crc != chain_src_crc || r->gr.digest != p->digest)
                        return -EILSEQ;
                }
            } else if (gcl_program_profile(r->step) || (p && depth == 1)) {
                r->gr.digest = gcl_gr_digest(r->image, r->image_len, r->gr.digest);
            }
            if (r->step == GCL_SERIES && r->gr.digest != series_crc[seq])
                return -EILSEQ;
            ns = end - start;
            if (!seq || ns < r->gr.minimum)
                r->gr.minimum = ns;
            r->gr.maximum = max(r->gr.maximum, ns);
            r->gr.elapsed += ns;
            r->gr.checked += r->image_len - (gcl_resident(r->step) ? PG : 0);
            if (gcl_is_chain(r->step) && seq + count < jobs)
                r->gr.checked -= 2 * PG;
            for (lane = 0; lane < count; lane++)
                r->gr.payload += p && !gcl_is_series(r->step) ? gcl_gr_words(seq + lane) : r->gr.words;
            r->gr.wraps += cursor + count >= GCL_RING_ENTRIES;
            r->gr.split += cursor + count > GCL_RING_ENTRIES;
            r->gr.done += count;
            r->gr.prepare_ns += start - prepare;
            r->gr.submit_ns += doorbell - start;
            r->gr.wait_ns += end - doorbell;
            r->gr.check_ns += ktime_get_ns() - end;
            return 0;
        }
        if (ktime_get_ns() < spin_until)
            cpu_relax();
        else {
            r->gr.sleeps++;
            gcl_engine_wait(10);
        }
    } while (ktime_get_ns() < deadline);
    return -ETIMEDOUT;
}

static u64 gcl_task_ns(struct perf_event *clock)
{
    u64 enabled, running;

    return perf_event_read_value(clock, &enabled, &running);
}

extern int gcl_gr_tlb_plan(u64, size_t, u64 *);
static int gcl_gr_invalidate(struct gcl_port *port, u32 selector);

static int gcl_gr_launch(struct gcl_port *port, u32 runlist, struct perf_event *clock)
{
    struct gcl_live *r = port->run;
    void __iomem *bar = port->bar;
    const __le32 *sem = (const __le32 *)(r->image + GCL_FENCE_OFFSET);
    const struct gcl_gr_profile *p = gcl_gr_profile(r->step);
    const struct gcl_program_profile *prog = gcl_program_profile(r->step);
    u32 seq, jobs = p ? p->jobs : 1, depth = p ? p->depth : 1;
    u64 pa = r->ap.addr[1], start, deadline, cpu_start = 0;
    u32 selector = (pa & ~(u64)(SZ_1M - 1)) >> 16;
    void __iomem *userd = bar + GCL_APERTURE + (pa & (SZ_1M - 1));
    int rc = -ESTALE;

    if (r->visited || r->submitted || r->fenced || r->gr.freed != 1 ||
        r->step < 35 || !r->gr.enabled || r->gr.disabled ||
        r->gr.words > 1024 || gcl_vm_check(port, false))
        return rc;
    if (r->step >= GCL_WAIT_BUSY) {
        size_t off;

        /* Confirm that every control page still has an IOMMU translation
         * after GSP context creation, before the first doorbell. */
        if (!r->domain || iommu_get_domain_for_dev(&port->p->dev) != r->domain ||
            !iommu_iova_to_phys(r->domain, r->root_dma) ||
            !iommu_iova_to_phys(r->domain, port->flush_dma))
            return -ESTALE;
        for (off = 0; off < r->image_len; off += PG)
            if (!iommu_iova_to_phys(r->domain, r->image_dma + off))
                return -ESTALE;
        for (off = 0; off < GCL_GR_TABLES; off += PG)
            if (!iommu_iova_to_phys(r->domain, r->gr.dma + off))
                return -ESTALE;
        dev_info(&port->p->dev, "GCL_DMA_CHECK root=1 flush=1 image=%zu context=%u\n",
                 (size_t)r->image_len / PG, GCL_GR_TABLES / PG);
    }
    r->visited = true;
    writel(selector, bar + GCL_WINDOW);
    if (readl(bar + GCL_WINDOW) != selector)
        goto lost;
    r->put = readl(userd + GCL_GP_PUT);
    r->get = readl(userd + GCL_GP_GET);
    if (r->put || r->get || READ_ONCE(*sem))
        goto out;
    if (!r->gr.words) {
        gcl_engine_wait(100);
        if (!readl(userd + GCL_GP_PUT) && !readl(userd + GCL_GP_GET) && !READ_ONCE(*sem))
            rc = 0;
        goto out;
    }
    if (r->step >= GCL_WAIT_BUSY) {
        rc = gcl_gr_invalidate(port, selector);
        if (rc)
            return rc;
        if (readl(userd + GCL_GP_PUT) || readl(userd + GCL_GP_GET) || READ_ONCE(*sem))
            return -ESTALE;
    }
    start = ktime_get_ns();
    if (clock)
        cpu_start = gcl_task_ns(clock);
    deadline = start + 2ULL * NSEC_PER_SEC;
    for (seq = 0; seq < jobs; seq += depth) {
        rc = gcl_gr_group(port, userd, selector, runlist, seq, deadline);
        if (rc) {
            if (r->step >= GCL_WAIT_BUSY) {
                u32 lane;

                for (lane = 0; lane < min_t(u32, depth, jobs - seq); lane++)
                    dev_err(&port->p->dev, "GCL_GR_LANE seq=%u lane=%u value=%08x expected=%08x\n",
                            seq, lane, gcl_gr_signal(r, lane), GCL_GR_TAG + seq + lane);
            }
            dev_err(&port->p->dev, "GCL_GR_ABORT seq=%u put=%u get=%u release=%08x rc=%d\n",
                    seq, r->put, r->get, r->gr.release, rc);
            if (r->ap.lost)
                goto lost;
            goto out;
        }
    }
    if (clock)
        r->gr.cpu_ns = gcl_task_ns(clock) - cpu_start;
    r->gr.total = ktime_get_ns() - start;
    if (r->gr.total > 2ULL * NSEC_PER_SEC || r->gr.total < r->gr.elapsed ||
        r->gr.done != jobs || r->gr.kicks != DIV_ROUND_UP(jobs, depth) ||
        r->gr.wraps != jobs / GCL_RING_ENTRIES || r->gr.split != gcl_gr_splits(jobs, depth) ||
        (prog && (r->gr.payload != 129 || r->gr.digest != prog->digest)) ||
        (p && (p->words != r->gr.payload || p->digest != r->gr.digest))) {
        rc = -EIO;
        goto out;
    }
    r->fenced = true;

out:
    if (readl(bar + GCL_WINDOW) != selector || readl(bar) != r->boot0)
        goto lost;
    writel(r->ap.saved, bar + GCL_WINDOW);
    if (readl(bar + GCL_WINDOW) == r->ap.saved)
        return rc;
lost:
    r->ap.lost = true;
    return -EIO;
}

int gcl_gr_event(struct gcl_port *port, u32 phase, u32 runlist)
{
    struct gcl_live *r = port->run;

    lockdep_assert_held(&port->stage->lock);
    if (phase >= 17 && phase <= 26)
        return 0; /* GRCE, P0 Boost, and dedicated Async LCE (Ce2) telemetry/setup notifications */
    if (!gcl_seq_owned(port) || !port->installed || r->step < 34 || runlist > 255 ||
        !r->ap.active || r->ap.lost || !r->gr.sealed || !r->gr.backed || r->done ||
        r->ap.current_window != r->ap.saved || readl(port->bar + GCL_WINDOW) != r->ap.saved ||
        readl(port->bar) != r->boot0)
        return -ESTALE;
    if (phase == 5 && !r->gr.freed) {
        r->gr.freed = 1;
        if (r->step == 34)
            return 0;
        if (gcl_method_check(port) || gcl_vm_check(port, false))
            return -EIO;
        return gcl_gr_bootstrap(port, true);
    }
    if (phase == 10 && !r->gr.enabled && r->gr.freed == 1) {
        struct perf_event *clock = NULL;
        int rc;

        if (r->step >= GCL_WAIT_BUSY) {
            struct perf_event_attr attr = {
                .type = PERF_TYPE_SOFTWARE,
                .size = sizeof(attr),
                .config = PERF_COUNT_SW_TASK_CLOCK,
            };

            clock = perf_event_create_kernel_counter(&attr, -1, current, NULL, NULL);
            if (IS_ERR(clock))
                return PTR_ERR(clock);
        }
        r->gr.enabled = true;
        rc = gcl_gr_launch(port, runlist, clock);
        if (clock)
            perf_event_release_kernel(clock);
        return rc;
    }
    if (phase == 13 && r->gr.enabled && r->visited && r->gr.freed == 1) {
        r->gr.disabled = true;
        r->gr.freed = 2;
        return gcl_vm_check(port, false);
    }
    return -ESTALE;
}

static int gcl_ce_one(struct gcl_port *port, void __iomem *userd, u32 runlist,
                      u32 selector, u32 seq, u32 count, u64 deadline)
{
    struct gcl_live *run = port->run;
    void __iomem *bar = port->bar;
    const __le32 *sem = (const __le32 *)(run->image + GCL_FENCE_OFFSET);
    u32 tag = run->tag + seq, i;
    u32 cursor = seq % GCL_RING_ENTRIES;
    u32 next = (seq + count) % GCL_RING_ENTRIES;
    u64 spin_until;
    int rc;

    /* Only the lock owner publishes to this channel. The initial zero
     * cursors were read on entry and every later pair was read after
     * the previous release. Never recycle based on the sequence alone. */
    if (!gcl_seq_owned(port) || !port->installed || readl(bar) != run->boot0 ||
        readl(bar + GCL_WINDOW) != selector || !count || count > gcl_ce_depth(run->step) ||
        run->put != cursor || run->get != cursor || run->stream.done != seq)
        return -ESTALE;
    for (i = 0; i < count; i++)
        if (READ_ONCE(sem[4 * i]) || READ_ONCE(sem[4 * i + 2]))
            return -ESTALE;
    if (ktime_get_ns() >= deadline)
        return -ETIMEDOUT;
    run->submitted = true;
    dma_wmb();
    writel(next, userd + GCL_GP_PUT);
    rc = gcl_pramin_flush(port);
    if (rc)
        return rc;
    run->put = readl(userd + GCL_GP_PUT);
    if (run->put != next || readl(bar + GCL_WINDOW) != selector ||
        readl(bar) != run->boot0)
        return -EIO;
    wmb();
    writel(runlist << 16, bar + GCL_DOORBELL); /* fixed channel 0 */
    run->stream.kicks++;
    spin_until = ktime_get_ns() + 32 * NSEC_PER_USEC;
    do {
        u32 value = le32_to_cpu(READ_ONCE(sem[4 * (count - 1)]));

        if (value) {
            if (value != tag + count - 1)
                return -EBADMSG;
            dma_rmb();
            for (i = 0; i < count; i++)
                if (le32_to_cpu(READ_ONCE(sem[4 * i])) != tag + i ||
                    (run->step >= 17 &&
                     le32_to_cpu(READ_ONCE(sem[4 * i + 2])) != ~(tag + i)))
                    return -EBADMSG;
            run->get = readl(userd + GCL_GP_GET);
            if (run->get == next) {
                /* PUT is CPU-owned and was read back after PFLUSH. On
                 * the last entry confirm both cursors again before STOP. */
                if (seq + count == gcl_ce_jobs(run->step)) {
                    run->put = readl(userd + GCL_GP_PUT);
                    if (run->put != next)
                        return -EIO;
                }
                dma_rmb();
                return 0;
            }
            if (run->get >= GCL_RING_ENTRIES ||
                (run->get + GCL_RING_ENTRIES - cursor) % GCL_RING_ENTRIES > count)
                return -EIO;
        }
        /* A time bound is independent of CPU frequency. Block on long
         * waits to cap active polling, retaining the absolute deadline. */
        if (ktime_get_ns() < spin_until)
            cpu_relax();
        else
            gcl_engine_wait(25);
    } while (ktime_get_ns() < deadline);
    return -ETIMEDOUT;
}

/* GA102 VFN privilege window. Same device lease and mutex as the CE
 * doorbell. The independent Rust plan never enables ALL_PDB. */
#define GCL_INV_PDB    0xb830a0
#define GCL_INV_UPPER  0xb830a4
#define GCL_INV_CMD    0xb830b0

static int gcl_tlb_idle(struct gcl_port *port, u64 deadline)
{
    u32 value;

    do {
        if (!gcl_seq_owned(port) || readl(port->bar) != port->run->boot0)
            return -ENODEV;
        value = readl(port->bar + GCL_INV_CMD);
        if (value == U32_MAX || (value >> 20) == 0xbad)
            return -EIO;
        if (!(value & BIT(31)))
            return 0;
        gcl_engine_wait(10);
    } while (ktime_get_ns() < deadline);
    return -ETIMEDOUT;
}

/* After promotion, before the first PUT. The client PDB passed to GSP
 * is the first page of image_dma. Never target the bootstrap root or
 * invalidate unrelated address spaces. */
static int gcl_gr_invalidate(struct gcl_port *port, u32 selector)
{
    struct gcl_live *r = port->run;
    void __iomem *bar = port->bar;
    u64 plan[3], deadline = ktime_get_ns() + 2ULL * NSEC_PER_SEC;
    int rc;

    lockdep_assert_held(&port->stage->lock);
    if (!port->installed || !r->ap.active || r->ap.lost || r->submitted ||
        !r->gr.enabled || !gcl_seq_owned(port) || readl(bar + GCL_WINDOW) != selector)
        return -ESTALE;
    if (readl(bar + GCL_FLUSH_HI) != port->flush_dma >> 40 ||
        readl(bar + GCL_FLUSH_LO) != (u32)(port->flush_dma >> 8) ||
        gcl_method_check(port))
        return -ESTALE;
    rc = gcl_gr_tlb_plan(r->image_dma, r->image_len, plan);
    if (rc || plan[2] != (BIT(31) | BIT(0)) || (plan[0] & 15) != 2 ||
        ((plan[1] << 40) | ((plan[0] & ~15ULL) << 8)) != r->image_dma)
        return rc ?: -EINVAL;
    rc = gcl_tlb_idle(port, deadline);
    if (rc || ktime_get_ns() >= deadline)
        return rc ?: -ETIMEDOUT;
    dma_wmb();
    writel((u32)plan[0], bar + GCL_INV_PDB);
    writel((u32)plan[1], bar + GCL_INV_UPPER);
    if (readl(bar + GCL_INV_PDB) != plan[0] || readl(bar + GCL_INV_UPPER) != plan[1] ||
        readl(bar) != r->boot0 || !gcl_seq_owned(port))
        return -EIO;
    writel((u32)plan[2], bar + GCL_INV_CMD);
    rc = gcl_tlb_idle(port, deadline);
    if (rc || ktime_get_ns() >= deadline)
        return rc ?: -ETIMEDOUT;
    dma_rmb();
    if (readl(bar + GCL_WINDOW) != selector || gcl_vm_check(port, false))
        return -ESTALE;
    dev_info(&port->p->dev,
             "GCL_GR_TLB scope=sys issued=1 idle=1 image=%pad context=%pad root=%pad flush=%pad methods=%pad\n",
             &r->image_dma, &r->gr.dma, &r->root_dma, &port->flush_dma, &r->method_dma);
    return 0;
}

/* Called only after both fences of every entry and the complete readback
 * of the previous group. Keep both pinned until UNSET and global shutdown.
 * A failed swap is terminal: no new PUT, rollback store or page release. */
static int gcl_ce_rebind(struct gcl_port *port, void __iomem *userd,
                         u32 selector, u64 end)
{
    struct gcl_live *run = port->run;
    void __iomem *bar = port->bar;
    u64 deadline = min_t(u64, end, ktime_get_ns() + 2ULL * NSEC_PER_SEC);
    u64 plan[4], old;
    __le64 *leaf;
    u32 done = run->stream.done;
    int rc;

    lockdep_assert_held(&port->stage->lock);
    if (!gcl_seq_owned(port) || !port->installed || !run->submitted ||
        run->done || run->fenced || run->step < 30 || run->image_len != 17 * PG ||
        !run->ap.active || run->ap.lost || readl(bar + GCL_WINDOW) != selector ||
        run->stream.fences != 2 * done || run->tlb.ack != run->tlb.swaps ||
        run->tlb.ack != run->tlb.issued || run->tlb.ack != run->tlb.retired ||
        run->put != done % GCL_RING_ENTRIES || run->get != run->put ||
        readl(userd + GCL_GP_GET) != run->get || readl(userd + GCL_GP_PUT) != run->put)
        return -ESTALE;

    leaf = (__le64 *)(run->image + 4 * PG) + 10;
    old = le64_to_cpu(READ_ONCE(*leaf));
    rc = gcl_ce_tlb_plan(run->image_dma, old, run->step, done, run->tlb.ack, plan);
    if (rc || plan[3] != (BIT(31) | BIT(0)))
        return rc ?: -EINVAL;
    rc = gcl_tlb_idle(port, deadline);
    if (rc)
        return rc;
    if (ktime_get_ns() >= deadline || le64_to_cpu(READ_ONCE(*leaf)) != old)
        return -ESTALE;

    /* x86_64 aligned coherent PTE, one store. Do not edit the directory. */
    WRITE_ONCE(*leaf, cpu_to_le64(plan[0]));
    run->tlb.swaps++;
    dma_wmb();
    writel((u32)plan[1], bar + GCL_INV_PDB);
    writel((u32)plan[2], bar + GCL_INV_UPPER);
    if (readl(bar + GCL_INV_PDB) != plan[1] ||
        readl(bar + GCL_INV_UPPER) != plan[2] || readl(bar) != run->boot0)
        return -EIO;
    writel((u32)plan[3], bar + GCL_INV_CMD);
    run->tlb.issued++;
    rc = gcl_tlb_idle(port, deadline);
    if (rc)
        return rc;
    dma_rmb();
    if (readl(bar + GCL_WINDOW) != selector ||
        le64_to_cpu(READ_ONCE(*leaf)) != plan[0])
        return -ESTALE;
    run->tlb.ack++;
    return gcl_batch_check(port, done, 4);
}

static int gcl_ce_series(struct gcl_port *port, void __iomem *userd, u32 runlist,
                         u32 selector, u32 jobs)
{
    struct gcl_live *run = port->run;
    u64 start = ktime_get_ns();
    u64 deadline = start + (jobs == 1 ? 2ULL * NSEC_PER_SEC : GCL_STREAM_NS);
    u32 depth = gcl_ce_depth(run->step), i, count;
    int rc;

    run->stream.smallest = U32_MAX;
    for (i = 0; i < jobs; i += count) {
        /* Include publication, MMIO drains, completion and cursor checks.
         * Exclude payload checks and preparation of the next slot. */
        u64 submit = ktime_get_ns();

        count = min(depth, jobs - i);
        rc = gcl_ce_one(port, userd, runlist, selector, i, count, deadline);
        if (rc)
            return rc;
        run->stream.wait_ns += ktime_get_ns() - submit;
        run->stream.fences += count * (run->step >= 17 ? 2 : 1);
        if (depth > 1) {
            const __le32 *push = (const __le32 *)(run->image + 6 * PG);
            u32 lane, total = 0;

            /* Read the submitted LINE_LENGTH_IN words before recycling.
             * Rust checks both packets independently, including lengths. */
            for (lane = 0; lane < count; lane++) {
                const __le32 *pb = push + 64 * lane;
                u32 n = le32_to_cpu(READ_ONCE(pb[8]));

                if (!n || n > gcl_profile(run->step)->width * PG)
                    return -EBADMSG;
                if (run->step >= 25) {
                    u32 src = le32_to_cpu(READ_ONCE(pb[4]));
                    u32 mid = le32_to_cpu(READ_ONCE(pb[6]));
                    u32 dst = le32_to_cpu(READ_ONCE(pb[17 + 6]));

                    run->stream.src_cross += (src & (PG - 1)) + n > PG;
                    run->stream.mid_cross += (mid & (PG - 1)) + n > PG;
                    run->stream.dst_cross += (dst & (PG - 1)) + n > PG;
                }
                total += n;
                run->stream.smallest = min(run->stream.smallest, n);
                run->stream.largest = max(run->stream.largest, n);
            }
            rc = gcl_batch_check(port, i + count, 2);
            if (rc < 0 || rc != total)
                return rc < 0 ? rc : -EIO;
            run->stream.payload += total;
        } else if (jobs > 1) {
            /* No outstanding entry. Verify both releases, all payload and
             * guard bytes and the ring history before preparing a successor. */
            rc = gcl_stream_check(port, i + 1, i + 1 < jobs);
            if (rc <= 0 || rc > PG)
                return rc < 0 ? rc : -EIO;
            run->stream.payload += rc;
            run->stream.smallest = min_t(u32, run->stream.smallest, rc);
            run->stream.largest = max_t(u32, run->stream.largest, rc);
        }
        run->stream.done += count;
        run->stream.groups++;
        if (run->step >= 30) {
            /* The just-verified successor proved both the new destination
             * and the retained bytes of the frame no longer mapped. */
            if (i)
                run->tlb.retired++;
            if (run->stream.done < jobs) {
                rc = gcl_ce_rebind(port, userd, selector, deadline);
                if (rc)
                    return rc;
            }
        }
        if (count < depth)
            run->stream.tail = count;
        if (i % GCL_RING_ENTRIES + count >= GCL_RING_ENTRIES) {
            run->stream.wraps++;
            if (run->put)
                run->stream.split++;
        }
        if ((i & 63) + count >= 64)
            cond_resched();
    }
    run->stream.elapsed_ns = ktime_get_ns() - start;
    if (!run->stream.elapsed_ns || run->stream.elapsed_ns > deadline - start)
        return -ETIMEDOUT;
    run->data.first = run->step >= 17;
    run->fenced = true;
    return 0;
}

int gcl_ce_run(struct gcl_port *, u32, u32, u32);
int gcl_ce_run(struct gcl_port *port, u32 runlist, u32 jobs, u32 depth)
{
    struct gcl_live *run = port->run;
    void __iomem *bar = port->bar;
    void __iomem *userd;
    const __le32 *sem;
    u32 selector;
    u64 pa;
    int rc = 0;

    lockdep_assert_held(&port->stage->lock);
    if (!gcl_seq_owned(port) || !port->installed || run->visited ||
        run->step < 15 || run->step >= ARRAY_SIZE(gcl_ce_profiles) || jobs != gcl_ce_jobs(run->step) ||
        depth != gcl_ce_depth(run->step) || (run->step >= 17 && !run->data.backed) ||
        runlist > 255 || run->vm[3] || run->done || !run->image || !run->tag ||
        !run->ap.active || run->ap.lost || run->ap.current_window != run->ap.saved ||
        readl(bar) != run->boot0 || readl(bar + GCL_WINDOW) != run->ap.saved)
        return -EPERM;

    run->visited = true;
    sem = (const __le32 *)(run->image + GCL_FENCE_OFFSET);
    pa = run->ap.addr[1];
    selector = (pa & ~((u64)SZ_1M - 1)) >> 16;
    userd = bar + GCL_APERTURE + (pa & (SZ_1M - 1));
    writel(selector, bar + GCL_WINDOW);
    run->ap.current_window = selector;
    if (readl(bar + GCL_WINDOW) != selector)
        goto lost;
    run->put = readl(userd + GCL_GP_PUT);
    run->get = readl(userd + GCL_GP_GET);
    if (run->put || run->get || READ_ONCE(*sem) || READ_ONCE(sem[2])) {
        rc = -ESTALE;
        goto out;
    }
    if (!jobs) {
        gcl_engine_wait(100);
        run->put = readl(userd + GCL_GP_PUT);
        run->get = readl(userd + GCL_GP_GET);
        if (run->put || run->get || READ_ONCE(*sem))
            rc = -EIO;
        goto out;
    }

    rc = gcl_ce_series(port, userd, runlist, selector, jobs);

out:
    if (readl(bar) != run->boot0 || readl(bar + GCL_WINDOW) != selector)
        goto lost;
    writel(run->ap.saved, bar + GCL_WINDOW);
    run->ap.current_window = run->ap.saved;
    if (readl(bar + GCL_WINDOW) == run->ap.saved)
        return rc;
lost:
    run->ap.lost = true;
    return -EIO;
}

void gcl_vm_record(struct gcl_port *port, const u32 *words)
{
    struct gcl_live *run = port->run;

    if (!run || run->step < 6 || !words || run->vm[3]) {
        port->bad = true;
        return;
    }
    memcpy(run->vm, words, sizeof(run->vm));
}

static int gcl_vm_verify(struct gcl_port *port)
{
    struct gcl_live *run = port->run;
    u32 *t = run->vm;
    int rc = run->done ? gcl_vm_check(port, false) : -EBUSY;
    u32 trip = run->step >= 17;
    const struct gcl_ce_profile *profile = gcl_profile(run->step);
    u32 depth = profile->depth, pages = gcl_ce_pages(run->step);
    u32 pinned = 2 + trip * pages;
    u32 mapped = trip ? 3 + 3 * pages : 5;
    u32 guards = trip ? 4 + 3 * depth : 6;
    u32 expected = 14 + 2 * (run->step >= 7) + 2 * (run->step >= 11) +
                   (run->step >= 12) + 2 * (run->step >= 13) + 2 * (run->step >= 15);

    if (run->step >= GCL_GR_FIRST) {
        const u32 *v = run->gr.sizes;
        u32 held = 2 + run->gr.bytes / PG;
        int restore = run->gr.restored ? 0 : -EBUSY;

        if (!rc && (restore || !run->gr.sealed || t[15] > 255 || !t[16] || t[16] > SZ_64K ||
                    t[17] || t[20] || !t[21] || t[21] != t[23] || t[21] < held ||
                    t[21] - t[22] != held || t[24] != 3))
            rc = restore ?: -EIO;
        dev_info(&port->p->dev, "GCL_GR_INFO engine=1 runlist=%u methods=%u sizes=%u,%u,%u,%u,%u,%u,%u,%u bytes=%llu pages=%u rc=%d\n",
                 t[15], t[16], v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7],
                 run->gr.bytes >= GCL_GR_GOLD ? run->gr.bytes - GCL_GR_GOLD : 0ULL, run->gr.mapped, rc);
    }
    if (run->step >= 7 && run->step < GCL_GR_FIRST) {
        dev_info(&port->p->dev, "GCL_CE_INFO count=%u engine=%u runlist=%u methods=%u scheduled=0 rc=%d\n",
                 t[13], t[14], t[15], t[16], (int)t[17]);
        if (!rc && (!t[13] || t[13] > 10 || t[14] > 9 || t[15] > 255 ||
                    !t[16] || t[16] > SZ_64K || t[17]))
            rc = -EIO;
        dev_info(&port->p->dev, "GCL_CE_VRAM pages=%u bytes=%llu free_before=%llu free_held=%llu free_after=%llu pinned_busy=%u written=%u rc=%d\n",
                 t[21] - min(t[21], t[22]), (u64)(t[21] - min(t[21], t[22])) * PG,
                 (u64)t[21] * PG, (u64)t[22] * PG, (u64)t[23] * PG, t[24], t[31], (int)t[20]);
        if (!rc && (t[20] || t[21] < pinned || (u64)t[21] * PG > port->stage->first ||
                    t[21] - pinned != t[22] || t[21] != t[23] || t[24] != 2 + trip))
            rc = -EIO;
    }

    if (run->step >= 8) {
        u32 write = run->step >= 9;

        dev_info(&port->p->dev, "GCL_PRAMIN pages=%u bytes=%u stable=%u patterns=%u checked=%u restored=%u window=%u flushes=%u scheduled=0 rc=%d\n",
                 run->ap.used * 2U, run->ap.used * (2U * PG),
                 t[25], t[26], t[27], t[28], t[29], t[30], (int)t[32]);
        if (!rc && (!run->ap.used || run->ap.active || run->ap.lost ||
                    !run->ap.closed || t[25] != 1 || t[26] != 2 * write ||
                    t[27] != 4 * PG * write || t[28] != 2 * PG * write ||
                    t[29] != 1 || t[30] != 3 * write + (run->step >= 10) || t[31] != write || t[32]))
            rc = -EIO;
    }

    if (run->step >= GCL_GR_FIRST) {
        u32 golden = run->step >= 34, compute = run->step >= 35;
        u32 submit = run->step >= 36;
        const struct gcl_gr_profile *p = gcl_gr_profile(run->step);
        const struct gcl_program_profile *prog = gcl_program_profile(run->step);
        u32 jobs = p ? p->jobs : submit;
        u32 depth = p ? p->depth : 1;
        u32 kicks = DIV_ROUND_UP(jobs, depth);
        u32 cursor = jobs % GCL_RING_ENTRIES;
        u32 release = jobs ? GCL_GR_TAG + gcl_gr_bias(run->step) + jobs - 1 : 0;
        expected = 17 + 8 * golden + 8 * compute;
        mapped = 9 + (prog || gcl_is_series(run->step)) + run->gr.mapped;
        mapped += (gcl_resident(run->step) ? 4 : 6) * (depth - 1);
        if (gcl_resident(run->step))
            mapped += series_count - 1;
        if (!rc && (gcl_method_check(port) || run->method_bytes != t[16] || t[33] != PG ||
                    t[34] != PG || t[35] != 1 || t[36] != 1 || t[41] || t[42] ||
                    !run->gr.restored || run->gr.freed != golden + compute ||
                    run->gr.enabled != compute || run->gr.disabled != compute ||
                    run->visited != compute || run->submitted != submit || run->fenced != submit ||
                    run->put != cursor || run->get != cursor || run->gr.release != release ||
                    run->gr.done != jobs || run->gr.kicks != kicks || run->gr.split != gcl_gr_splits(jobs, depth) ||
                    run->gr.wraps != jobs / GCL_RING_ENTRIES ||
                    (prog && (run->gr.payload != 129 || run->gr.digest != prog->digest)) ||
                    (p && (run->gr.payload != p->words || run->gr.digest != p->digest)) ||
                    (gcl_resident(run->step) && (run->gr.uploaded != series_count * PG ||
                     run->gr.verified != series_count * PG)) ||
                    run->gr.checked != kicks * (gcl_gr_bytes(run->step) -
                        (gcl_resident(run->step) ? PG : 0)) -
                        (gcl_is_chain(run->step) ? (kicks - 1) * 2 * PG : 0) || !!run->gr.elapsed != submit))
            rc = -EIO;
        dev_info(&port->p->dev, "GCL_GR_CONTEXT golden=%u compute=%u enabled=%u disabled=%u freed=%u restored=%u rc=%d\n",
                 !!run->gr.freed, run->gr.freed == 2, run->gr.enabled, run->gr.disabled,
                 run->gr.freed, run->gr.restored, rc);
        dev_info(&port->p->dev, "GCL_GR_RUN words=%u put=%u get=%u release=%08x checked=%u elapsed_ns=%llu rc=%d\n",
                 run->gr.words, run->put, run->get, run->gr.release, run->gr.checked, run->gr.elapsed, rc);
        if (gcl_is_series(run->step)) {
            if (gcl_is_chain(run->step))
                dev_info(&port->p->dev, "GCL_GR_CHAIN jobs=%u done=%u programs=%u kicks=%u wraps=%u words=%u min_ns=%llu max_ns=%llu total_ns=%llu src_crc32=%08x dst_crc32=%08x rc=%d\n",
                         jobs, run->gr.done, series_count, run->gr.kicks, run->gr.wraps, run->gr.payload,
                         run->gr.minimum, run->gr.maximum, run->gr.total, run->gr.src_crc, run->gr.digest, rc);
            else
                dev_info(&port->p->dev, "GCL_GR_SERIES jobs=%u done=%u programs=%u kicks=%u wraps=%u words=%u min_ns=%llu max_ns=%llu total_ns=%llu dst_crc32=%08x rc=%d\n",
                     jobs, run->gr.done, series_count, run->gr.kicks, run->gr.wraps, run->gr.payload,
                     run->gr.minimum, run->gr.maximum, run->gr.total, run->gr.digest, rc);
            dev_info(&port->p->dev, "GCL_GR_TIMING vram=%u spin_us=%u prepare_ns=%llu submit_ns=%llu wait_ns=%llu check_ns=%llu polls=%llu sleeps=%llu rc=%d\n",
                     !!run->gr.data_pa, gr_spin_us, run->gr.prepare_ns, run->gr.submit_ns,
                     run->gr.wait_ns, run->gr.check_ns, run->gr.polls, run->gr.sleeps, rc);
            if (gcl_resident(run->step))
                dev_info(&port->p->dev, "GCL_GR_RESIDENT pages=%u uploaded=%u verified=%u rc=%d\n",
                         series_count, run->gr.uploaded, run->gr.verified, rc);
            if (run->step >= GCL_WAIT_BUSY)
                dev_info(&port->p->dev, "GCL_GR_WAIT policy=%s cpu_ns=%llu naps=%u rc=%d\n",
                         run->step == GCL_WAIT_BUSY ? "busy" : "hybrid",
                         run->gr.cpu_ns, run->gr.naps, rc);
        } else if (prog)
            dev_info(&port->p->dev, "GCL_GR_PROGRAM id=%u instructions=%u registers=23 text=2048 cb0=384 dst_crc32=%08x rc=%d\n",
                     prog->id, prog->instructions, run->gr.digest, rc);
        else if (depth > 1)
            dev_info(&port->p->dev, "GCL_GR_BATCH jobs=%u done=%u depth=%u kicks=%u wraps=%u split=%u tail=%u words=%u min_ns=%llu max_ns=%llu total_ns=%llu dst_crc32=%08x rc=%d\n",
                     jobs, run->gr.done, depth, run->gr.kicks, run->gr.wraps, run->gr.split,
                     jobs % depth, run->gr.payload, run->gr.minimum, run->gr.maximum,
                     run->gr.total, run->gr.digest, rc);
        else if (p)
            dev_info(&port->p->dev, "GCL_GR_STREAM jobs=%u done=%u kicks=%u wraps=%u words=%u min_ns=%llu max_ns=%llu total_ns=%llu dst_crc32=%08x rc=%d\n",
                     p->jobs, run->gr.done, run->gr.kicks, run->gr.wraps, run->gr.payload,
                     run->gr.minimum, run->gr.maximum, run->gr.total, run->gr.digest, rc);
        goto root_ack;
    }
    if (run->step >= 10) {
        int valid = gcl_method_check(port);
        if (!rc && (valid || run->method_bytes != t[16] || t[33] != PG ||
                    t[34] != PG || t[35] != 1 || t[36] != 1))
            rc = valid ?: -EIO;
        dev_info(&port->p->dev, "GCL_CE_CONTEXT ramin=%u userd=%u pdb=%u put=%d methods=%u mapped=%u submitted=0 rc=%d\n",
                 t[33], t[34], t[35], t[36] ? 0 : -1, run->method_bytes, !valid, rc);
    }

    if (run->step >= 11) {
        dev_info(&port->p->dev, "GCL_ALLOC_DIFF words=%08x,%08x,%08x,%08x status=%x flags=%x cid=%x sub=%x retained=%u\n",
                 t[43], t[44], t[45], t[46], t[47], t[48], t[49], t[50], t[42]);
        dev_info(&port->p->dev, "GCL_CE_CHANNEL class=c56f chid=0 alloc=%u freed=%u alloc_bytes=%u free_bytes=%u bound=%u scheduled=%u rc=%d\n",
                 t[37], t[38], t[39], t[40], t[51], t[57], (int)t[41]);
        if (!rc && (t[37] != 1 || t[38] != 1 || t[39] != 392 || t[40] != 16 ||
                    t[41] || t[42] || t[51] != (run->step >= 12)))
            rc = -EIO;
    }

    if (run->step >= 12) {
        u32 child = run->step >= 13;

        dev_info(&port->p->dev, "GCL_CE_BIND engine=%u bind_bytes=%u object=%u alloc_bytes=%u freed=%u free_bytes=%u submitted=%u rc=%d\n",
                 t[14], t[52], t[53], t[54], t[55], t[56], run->submitted, (int)t[41]);
        if (!rc && (t[52] != 28 || t[53] != child || t[54] != child * 40 ||
                    t[55] != child || t[56] != child * 16))
            rc = -EIO;
    }

    if (run->step >= 14) {
        u32 active = run->step >= 15, copy = run->step >= 16;
        u32 jobs = gcl_ce_jobs(run->step);
        u32 cursor = jobs % GCL_RING_ENTRIES;

        if (!rc && (!run->image || t[57] != active || t[58] != 26 * active ||
                    t[59] != active || t[60] != 26 * active || run->visited != active ||
                    run->submitted != copy || run->fenced != copy ||
                    run->stream.done != jobs || run->stream.fences != jobs * (1 + trip) ||
                    run->get != cursor || run->put != cursor))
            rc = -EIO;
        dev_info(&port->p->dev, "GCL_CE_IMAGE pages=%u guards=%u root=%u scheduled=%u stopped=%u put=%u get=%u fence=%u checked=%u rc=%d\n",
                 mapped, guards, !!(run->image && (t[2] & BIT(4))), t[57], t[59], run->put, run->get,
                 run->fenced, !rc && run->fenced ? pages * PG : 0U, rc ?: (int)t[41]);
        if (trip) {
            if (!rc && (!run->data.backed || !run->data.first ||
                        !run->data.matched || !run->data.restored))
                rc = -EIO;
            dev_info(&port->p->dev, "GCL_CE_TRANSFER legs=%u fences=%u readback=%u restored=%u rc=%d\n",
                     2 * run->stream.done, run->stream.fences, run->data.matched * pages * PG,
                     run->data.restored * pages * PG, rc ?: (int)t[41]);
        }
        if (run->step >= 18) {
            if (!rc && (run->stream.wraps != jobs / GCL_RING_ENTRIES ||
                        run->stream.payload != profile->payload || !run->stream.wait_ns ||
                        run->stream.wait_ns > run->stream.elapsed_ns ||
                        run->stream.elapsed_ns > GCL_STREAM_NS || run->stream.largest != profile->largest ||
                        run->stream.smallest != profile->smallest))
                rc = -EIO;
            dev_info(&port->p->dev, "GCL_CE_STREAM jobs=%u wraps=%u payload=%u checked=%u min=%u max=%u wait_ns=%llu elapsed_ns=%llu rc=%d\n",
                     run->stream.done, run->stream.wraps, run->stream.payload,
                     PG * profile->width * run->stream.done, run->stream.smallest, run->stream.largest,
                     run->stream.wait_ns, run->stream.elapsed_ns, rc ?: (int)t[41]);
        }
        if (depth > 1) {
            if (!rc && (run->stream.groups != DIV_ROUND_UP(jobs, depth) ||
                        run->stream.kicks != run->stream.groups ||
                        run->stream.split != (run->step == 24 || run->step == 28 ? 2 : 0) ||
                        run->stream.tail != jobs % depth))
                rc = -EIO;
            dev_info(&port->p->dev, "GCL_CE_BATCH depth=%u groups=%u kicks=%u split=%u tail=%u rc=%d\n",
                     depth, run->stream.groups, run->stream.kicks, run->stream.split,
                     run->stream.tail, rc ?: (int)t[41]);
        }
        if (run->step >= 25) {
            u32 edges = run->step == 26;

            if (!rc && (run->stream.src_cross != jobs - edges ||
                        run->stream.mid_cross != jobs - 2 * edges ||
                        run->stream.dst_cross != jobs - 3 * edges))
                rc = -EIO;
            dev_info(&port->p->dev, "GCL_CE_SPAN pages=%u striped=%u src_cross=%u mid_cross=%u dst_cross=%u rc=%d\n",
                     profile->width, run->step == 28 || run->step == 29, run->stream.src_cross,
                     run->stream.mid_cross, run->stream.dst_cross, rc ?: (int)t[41]);
        }
        if (run->step >= 30) {
            u32 expected_swaps = jobs / 2 - 1;
            int gr = run->done ? gcl_gr_check(port, false) : -EBUSY;

            if (!rc && (run->tlb.swaps != expected_swaps || run->tlb.issued != expected_swaps ||
                        run->tlb.ack != expected_swaps || run->tlb.retired != expected_swaps))
                rc = -EIO;
            dev_info(&port->p->dev, "GCL_CE_TLB swaps=%u issued=%u ack=%u retired=%u active=%u scope=sys rc=%d\n",
                     run->tlb.swaps, run->tlb.issued, run->tlb.ack, run->tlb.retired,
                     run->tlb.ack & 1, rc ?: (int)t[41]);
            dev_info(&port->p->dev, "GCL_GR_STAGE pages=13 mapped=8 text=512 words=1024 checked=%u published=0 submitted=0 rc=%d\n",
                     gr ? 0U : GCL_GR_LEN, gr);
            if (!rc)
                rc = gr;
        }
        if (rc || t[41])
            dev_info(&port->p->dev, "GCL_CE_ERROR enable_bytes=%u disable_bytes=%u visited=%u submitted=%u\n",
                     t[58], t[60], run->visited, run->submitted);
    }
root_ack:
    dev_info(&port->p->dev, "GCL_ROOT_ACK set_bytes=%u unset_bytes=%u mapped_pages=%u\n",
             t[18], t[19], run->image && (t[2] & BIT(4)) ? mapped : 0U);
    dev_info(&port->p->dev, "GCL_VM failed=%u sent=%x ok=%x checks=%u entries=%u flags=%u rpc=%x rm=%x fn=%u len=%u seq=%u,%u rc=%d post=%d\n",
             t[0],t[1],t[2],t[3],t[4],t[5],t[6],t[7],t[8],t[9],t[10],t[11],(int)t[12],rc);
    if (rc)
        return rc;
    if (t[0] || t[1] != 0x3ff || t[2] != 0x3ff || t[3] != 3 ||
        t[4] != 4 || t[5] != 1 || t[6] || t[7] || t[8] || t[9] ||
        t[10] || t[11] || t[12] || t[18] != 56 || t[19] != 32 ||
        run->rpc[11] != expected || run->rpc[13] != expected || run->rpc[14] != expected)
        return -EIO;
    return 0;
}

static int gcl_live_prepare(struct gcl_port *port, u32 boot0, u32 step)
{
    static atomic64_t epochs = ATOMIC64_INIT(0);
    struct gcl_stage *s = port->stage;
    struct gcl_live *run;
    const u8 *cpu[3] = { s->sec2[0], s->sec2[1], s->fw_pair + s->meta[10] };
    unsigned int i;

    run = kzalloc(sizeof(*run), GFP_KERNEL);
    if (!run)
        return -ENOMEM;
    port->run = run;
    run->step = step;
    run->boot0 = boot0;
    run->bytes[0] = 58880;
    run->bytes[1] = 38656;
    run->bytes[2] = s->meta[10];
    run->dma[4] = le64_to_cpu(s->req->metadata[14]);
    run->dma[5] = le64_to_cpu(s->req->metadata[21]);
    if (step >= 5) {
        /* This system-info encoder only covers PCI devices without
         * ACPI method data. Do not invent a platform description. */
        if (ACPI_HANDLE(&port->p->dev) || !s->count)
            return -EOPNOTSUPP;
        /* Allocate private RX storage before granting DMA. */

        run->work = kvzalloc(GCL_LIVE_WORK, GFP_KERNEL);
        run->leaf = kvzalloc(PG, GFP_KERNEL);
        if (!run->work || !run->leaf)
            return -ENOMEM;
        run->dma[3] = s->boot_dma + 6 * PG;
        run->dma[6] = s->lib_dma;
        /* RM_RISCV_UCODE_DESC v5: header at 24, appVersion at +28. */
        run->dma[7] = get_unaligned_le32(s->loader->data + 52);
        memcpy(run->args, s->params, sizeof(s->params));
        run->args[5] = s->req->fb;
        run->args[6] = s->first;
        run->args[7] = s->lib_dma;
        run->args[8] = s->mask;
        run->args[9] = run->dma[3];
        run->args[10] = atomic64_inc_return(&epochs);
        if (!run->args[10])
            return -EOVERFLOW;
    }
    for (i = step >= 5 ? 0 : 1; i < ARRAY_SIZE(cpu); i++) {
        size_t bytes = run->bytes[i];
        u64 max = min_t(u64, DMA_BIT_MASK(40), s->mask);

        run->copy[i] = dma_alloc_coherent(&port->p->dev, bytes, &run->addr[i], GFP_KERNEL);
        if (!run->copy[i])
            return -ENOMEM;
        if (!run->addr[i] || (run->addr[i] & 255) || run->addr[i] > max - (bytes - 1))
            return -ERANGE;
        run->dma[i] = run->addr[i];
        memcpy(run->copy[i], cpu[i], bytes);
        dma_wmb();
        if (memcmp(run->copy[i], cpu[i], bytes))
            return -EILSEQ;
    }
    return 0;
}

static void gcl_live_release(struct gcl_port *port)
{
    struct gcl_live *run = port->run;
    unsigned int i;

    if (!run)
        return;
    if (!port->stage->quarantine) {
        if (run->methods)
            dma_free_coherent(&port->p->dev, PAGE_ALIGN(run->method_bytes),
                              run->methods, run->method_dma);
        if (run->gr.cpu)
            dma_free_coherent(&port->p->dev, GCL_GR_ALLOC(run), run->gr.cpu, run->gr.dma);
        if (run->image)
            dma_free_coherent(&port->p->dev, run->image_len, run->image, run->image_dma);
        if (run->root)
            dma_free_coherent(&port->p->dev, PG, run->root, run->root_dma);
        for (i = 0; i < ARRAY_SIZE(run->copy); i++)
            if (run->copy[i])
                dma_free_coherent(&port->p->dev, run->bytes[i], run->copy[i], run->addr[i]);
    }
    kvfree(run->leaf);
    if (run->data.saved) {
        memzero_explicit(run->data.saved, 3 * gcl_ce_pages(run->step) * PG);
        kvfree(run->data.saved);
    }
    /* The GR backup belongs to the host, never to the DMA arena.
     * Its lifetime is independent of the copy-engine scratch image. */
    if (run->gr.saved) {
        size_t bytes = run->gr.bytes + 4 * PG + GCL_GR_GOLD;

        memzero_explicit(run->gr.saved, bytes);
        kvfree(run->gr.saved);
        dev_info(&port->p->dev, "GR backup released bytes=%zu\n", bytes);
    }
    if (run->ap.used)
        memzero_explicit(run->work + GCL_SAVED, 4 * PG);
    kvfree(run->work);
    kfree(run);
    port->run = NULL;
}

int gcl_live_platform(struct gcl_port *port, u64 *out)
{
    struct gcl_stage *s = port->stage;
    struct pci_dev *p = port->p;
    struct gcl_live *run = port->run;

    if (!run || run->step < 5 || run->launched || stopped(s) || pci_domain_nr(p->bus) ||
        readl(port->bar) != run->boot0 || !out)
        return -ENODEV;
    out[0] = pci_resource_start(p, 0);
    out[1] = pci_resource_start(p, 1);
    out[2] = pci_resource_start(p, 3);
    out[3] = ((u32)p->bus->number << 8) | p->devfn;
    out[4] = TASK_SIZE;
    out[5] = s->req->fb;
    out[6] = s->first;
    out[7] = s->lib_dma;
    out[8] = s->mask;
    out[9] = s->boot_dma + 6 * PG;
    out[10] = run->args[10];
    return memcmp(run->args, out, sizeof(run->args)) ? -ESTALE : 0;
}

int gcl_live_launch(struct gcl_port *port, u32 lo, u32 hi)
{
    struct gcl_stage *s = port->stage;
    struct gcl_live *run = port->run;
    const u64 metadata = ((u64)hi << 32) | lo;
    u64 check[11];

    if (!run || port->bad || port->master || port->pending ||
        metadata != run->dma[3] || gcl_live_platform(port, check) ||
        memcmp(s->boot + 6 * PG, s->req->metadata, PG))
        return -EIO;
    run->launched = true;
    dma_wmb();
    return gcl_ga102_booter(port, run->boot0, s->meta, s->desc, run->dma, 1, run->start);
}

void gcl_live_sync(struct gcl_port *port, u32 op)
{
    switch (op) {
    case 0:
        dma_rmb();
        break;
    case 1:
        wmb();
        break;
    case 2:
        if (!port->bad && port->master && port->run && port->run->launched) {
            mb();
            writel(0, port->bar + 0x110c00);
            port->writes++;
        } else {
            port->bad = true;
        }
        break;
    case 3:
        mb();
        break;
    default:
        port->bad = true;
    }
}

/* No live page table is written. Exercise one caller-owned channel against
 * a snapshot of the actual firmware ranges after the engine has stopped. */
static int gcl_live_mmu(struct gcl_port *port)
{
    struct gcl_live *run = port->run;
    struct gcl_stage *s = port->stage;
    struct pci_dev *p = port->p;
    const u64 *ranges = (const u64 *)(run->work + 17 * PG);
    u64 cfg[12] = { p->vendor, p->device, p->class, s->params[3] + 1,
                    run->args[10], run->args[10], s->first, run->rpc[10],
                    s->channel_dma[0], s->mask, 0, 1 };
    int rc;

    if (!s->count || !cfg[7] || cfg[7] > 16 || stopped(s))
        return -EINVAL;
    rc = gcl_mmu_live(cfg, ranges, s->channel[0], run->leaf, run->mmu);
    if (!rc) {
        cfg[11] = 0;
        rc = gcl_mmu_live(cfg, ranges, s->channel[0], run->leaf, run->mmu);
    }
    /* Cross-check the independent post-stop reconstruction. */
    if (!rc && run->step >= 7 && (u64)run->vm[23] * PG != run->mmu[0])
        rc = -EIO;
    dev_info(&p->dev, "GCL_MMU regions=%u usable=%llu free=%llu pte_checked=%u published=0 rc=%d\n",
             run->rpc[10], run->mmu[0], run->mmu[1], !rc, rc);
    return rc;
}

static int gcl_live_cycle(struct gcl_port *port)
{
    struct gcl_stage *s = port->stage;
    struct gcl_live *r = port->run;
    struct device *dev = &port->p->dev;
    u32 *q = r->rpc, *a = r->start, *z = r->stop;
    u32 action = 4;
    int rc = 0, end;

    if (r->step >= 5) {
        rc = gcl_gsp_live(port, s->lib, LIB_LEN, r->args, r->work, GCL_LIVE_WORK, q);
        if (s->bar1.active)
            gcl_stage_bar1_restore(s, port->bar);
        if (r->seq_count)
            dev_info(dev, "GCL_SEQ_END commands=%u runs=%u op=%u reg=%08x\n",
                     r->seq_count, r->seq_runs, r->seq_op, r->seq_addr);
        if (r->launched)
            action = rc ? (q[4] && q[2] ? 5 : 3) : 2;
        else
            r->dma[0] = r->dma[3] = r->dma[6] = r->dma[7] = 0;
    }
    /* STARTCPU is write-only. A missing HALT after issuing STARTCPU
     * leaves SEC2 ownership unresolved. Only drain DMA and use FLR. */
    if (action == 3 && a[13] && !a[2])
        end = -EBUSY;
    else
        end = gcl_ga102_booter(port, r->boot0, s->meta, s->desc, r->dma, action, z);
    if (port->master || port->pending)
        end = gcl_engine_master(port, false) ?: (end ?: -EIO);
    if (!end && (port->bad || port->master || port->pending || stopped(s) ||
                 readl(port->bar + 0x1fa828) || (readl(port->bar + 0x111388) & BIT(7))))
        end = -EIO;
    r->done = !end;
    if (r->step >= 6) {
        int vm_rc = gcl_vm_verify(port);

        if (!rc)
            rc = vm_rc;
    }
    if (r->step >= 5) {
        dev_info(dev, "GCL_LIVE phase=%u launch=%u init=%u config=%u unloading=%u ack=%u stopped=%u gpc=%x tpcs=%u regions=%u usable=%u tx=%u rx=%u cmd=%u,%u msg=%u,%u last=%x len=%u result=%x private=%x seq=%u,%u detail=%x rc=%d\n",
                 q[0],q[1],q[2],q[3],q[4],q[5],q[6],q[7],q[8],q[9],q[10],q[11],
                 q[12],q[13],q[14],q[15],q[16],q[17],q[18],q[19],q[20],q[21],q[22],q[23],rc);
        dev_info(dev, "GCL_LOAD phase=%u blocks=%u halted=%u mbox=%x wpr=%08x,%08x riscv=%u started=%u\n",
                 a[0],a[1],a[2],a[3],a[9],a[10],a[11],a[13]);
        if (!rc && (!r->launched || q[0] != 9 || !q[2] || !q[3] || !q[5] || !q[6] ||
                    !a[11] || !a[13] || !z[12] || action != 2))
            rc = -EIO;
    }
    dev_info(dev, "GCL_STOP action=%u phase=%u blocks=%u halted=%u mbox=%x sb_blocks=%u sb_halted=%u sb_mbox=%x sb_status=%x wpr_hi=%08x riscv=%u ack=%u started=%u sb_started=%u drain=%d rc=%d\n",
             action,z[0],z[1],z[2],z[3],z[5],z[6],z[7],z[8],z[10],z[11],z[12],z[13],z[14],(int)z[15],end);
    if (rc || end) {
        dev_err(dev, "GCL_DIAG gsp_ctrl=%08x sec2_ctrl=%08x expected_sb=%u bad=%u\n",
                readl(port->bar + 0x110100), readl(port->bar + 0x840100),
                s->meta[10] / 256, port->bad);
        return rc ?: end;
    }
    if (z[0] != 100 || !z[6] || !z[14] || z[8] || z[10])
        return -EIO;
    return r->step >= 5 ? gcl_live_mmu(port) : 0;
}

/* GA102 PFB sysmem flush target. A previous driver's IOVA may not
 * belong to this device any more. Keep a separate zero page from
 * before the first Falcon reset through the last DMA drain. */


static int gcl_flush_bind(struct gcl_port *port, struct iommu_domain *domain)
{
    void __iomem *bar = port->bar;
    u32 hi = readl(bar + GCL_FLUSH_HI), lo = readl(bar + GCL_FLUSH_LO);
    u64 old = ((u64)hi << 40) | ((u64)lo << 8);
    dma_addr_t addr;

    if (hi > 0x7f || lo == U32_MAX || stopped(port->stage))
        return -EIO;
    port->flush = dma_alloc_coherent(&port->p->dev, PG, &port->flush_dma, GFP_KERNEL);
    if (!port->flush)
        return -ENOMEM;
    addr = port->flush_dma;
    if (!addr || !IS_ALIGNED(addr, PG) || addr > port->stage->mask - (PG - 1) ||
        addr > DMA_BIT_MASK(47) - (PG - 1) || !iommu_iova_to_phys(domain, addr))
        return -ERANGE;
    memset(port->flush, 0, PG);
    dma_wmb();
    port->installed = true;
    writel(addr >> 40, bar + GCL_FLUSH_HI);
    writel((u32)(addr >> 8), bar + GCL_FLUSH_LO);
    port->writes += 2;
    if (readl(bar + GCL_FLUSH_LO) != (u32)(addr >> 8) ||
        readl(bar + GCL_FLUSH_HI) != addr >> 40)
        return -EIO;
    dev_info(&port->p->dev, "GCL_FLUSH bound=1 prior_present=%u prior_mapped=%u verified=1\n",
             !!old, !!iommu_iova_to_phys(domain, old));
    return 0;
}

static int gcl_flush_unbind(struct gcl_port *port)
{
    void __iomem *bar = port->bar;
    u32 hi, lo;

    if (port->master || port->pending || port->stage->quarantine || stopped(port->stage))
        return -EBUSY;
    hi = readl(bar + GCL_FLUSH_HI);
    lo = readl(bar + GCL_FLUSH_LO);
    /* A function reset can already have cleared the target. Never
     * replace a foreign mapping or restore a stale DMA address. */
    if (lo || hi) {
        if (hi != port->flush_dma >> 40 || lo != (u32)(port->flush_dma >> 8))
            return -ESTALE;
        writel(0, bar + GCL_FLUSH_HI);
        writel(0, bar + GCL_FLUSH_LO);
        port->writes += 2;
    }
    if (readl(bar + GCL_FLUSH_LO) || readl(bar + GCL_FLUSH_HI))
        return -EIO;
    port->installed = false;
    dev_info(&port->p->dev, "GCL_FLUSH cleared=1 bus_master=0 pending=0\n");
    return 0;
}

/* Step 3 transfers FRTS only. Step 4 tests shutdown with SB and unload.
 * Steps 5-13 supply R535. Steps 6-13 register and revoke an empty root.
 * Steps 8-13 use PRAMIN. Steps 11-13 own one unscheduled CE channel. */
int gcl_stage_engine(struct gcl_stage *s, u32 boot0, u32 step)
{
    struct pci_dev *p = s->pci;
    struct gcl_port port = { .p = p, .stage = s };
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
    if (s->used || !s->rom_checked || step < 1 || step >= ARRAY_SIZE(gcl_ce_profiles) || s->fixture ||
        s->wpr_hi || (s->rv & BIT(7)) || !bytes || bytes > SZ_1M ||
        s->fw_bytes != bytes * 2 || pci_resource_len(p, 0) < SZ_16M)
        goto out;
    s->used = true;
    rc = verify(s);
    if (rc)
        goto out;
    if (step >= 3) {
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
    if (step >= 4) {
        rc = gcl_live_prepare(&port, boot0, step);
        if (rc)
            goto out;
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
    if (!rc && step >= 3)
        rc = gcl_flush_bind(&port, domain);
    if (!rc && step >= 6)
        rc = gcl_vm_prepare(&port, dma, bytes, domain);
    if (!rc)
        rc = gcl_ga102_falcon(&port, boot0, s->meta, dma, min(step, 3U), stats);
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
            (step < 3 && hi) || (step >= 3 &&
            (frts || !stats[6] || stats[8] != 5 ||
             ((u64)lo << 8) != le64_to_cpu(s->req->metadata[19]) ||
             ((u64)hi << 8) + SZ_128K != le64_to_cpu(s->req->metadata[21]))))
            rc = -EIO;
    }
    if (!rc && port.run) {
        rc = gcl_live_cycle(&port);
        if (port.run->done) {
            clean = readl(port.bar + 0x1fa828);
            rv = readl(port.bar + 0x111388);
            if (clean || (rv & BIT(7)) || rv >> 20 == 0xbad)
                rc = -EIO;
        }
    }
    /* A clean SB / SEC2 unload must stand on its own. Isolated FRTS
     * and failed startups use a distinct, reported FLR recovery path. */
    if (step >= 3 && port.writes && (rc || step == 3)) {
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
        if (reset_rc) {
            if (!rc)
                rc = reset_rc;
            /* FWSEC and SEC2 unload use DMA even without a GSP launch. */
            if (!port.run || !port.run->done)
                s->quarantine = true;
        } else {
            port.master = false;
            port.pending = false;
        }
    } else if (!rc && port.run) {
        dev_info(&p->dev, "GCL_WPR lo=%08x hi=%08x normal_unload=1 after=%08x\n", lo, hi, clean);
    }
    if (port.installed) {
        int flush_rc = gcl_flush_unbind(&port);

        if (flush_rc) {
            rc = rc ?: flush_rc;
            s->quarantine = true;
        }
    }
    if (s->bar1.active)
        gcl_stage_bar1_restore(s, port.bar);
    pci_iounmap(p, port.bar);
release:
    pci_release_region(p, 0);
out:
    if (port.master || port.pending)
        s->quarantine = true;
    if (port.flush && !s->quarantine)
        dma_free_coherent(&p->dev, PG, port.flush, port.flush_dma);
    gcl_live_release(&port);
    if (copy && !s->quarantine)
        dma_free_coherent(&p->dev, bytes, copy, dma);
    else if (copy)
        dev_err(&p->dev, "GCL_ENGINE_QUARANTINE bytes=%zu\n", bytes);
    if (enabled)
        pci_disable_device(p);
    if (!rc)
        rc = stopped(s);
    if (rc) {
        /* Preserve the original error. Only a verified reset followed
         * by complete DMA teardown permits the harness to skip a retry. */
        if (!reset_rc && !s->quarantine && !port.installed && !port.master &&
            !port.pending && !clean && !(rv & BIT(7)) && rv >> 20 != 0xbad &&
            !stopped(s))
            scnprintf(s->result, sizeof(s->result),
                      "GCL_RECOVERED bdf=%s step=%u flr=1 wpr=0 bus_master=0 pending=0 riscv=0",
                      pci_name(p), step);
        dev_err(&p->dev, "GCL_ENGINE_FAIL step=%u phase=%u gsp=%u,%u sec2=%u,%u reset=%u blocks=%u halted=%u mbox=%x frts=%x hi=%x master=%u pending=%u reads=%u writes=%u rc=%d\n",
                step, stats[8], stats[0], stats[1], stats[2], stats[3], stats[4], stats[5],
                stats[6], stats[9], frts, hi, port.master, port.pending, port.reads, port.writes, rc);
    } else {
        scnprintf(s->result, sizeof(s->result),
                  "GCL_ENGINE bdf=%s step=%u gsp_imem=%u gsp_dmem=%u sec2_imem=%u sec2_dmem=%u reset=%u blocks=%u halted=%u frts_ok=%u bus_master=%u pending=%u riscv=%u rc=0",
                  pci_name(p), step, stats[0], stats[1], stats[2], stats[3], stats[4], stats[5],
                  stats[6], step >= 3 && !frts, port.master, port.pending, !!(rv & BIT(7)));
        dev_info(&p->dev, "%s\n", s->result);
    }
    mutex_unlock(&s->lock);
    return rc;
}

int gcl_stage_bar1_setup(struct gcl_stage *s, void __iomem *bar0, u32 boot0,
                         u64 vram_free_base, u64 vram_free_limit)
{
    struct pci_dev *p;
    u64 bar1_len, vram_bytes;
    int rc;

    if (!s || !bar0 || s->fixture)
        return -EINVAL;
    p = s->pci;
    bar1_len = pci_resource_len(p, 1);
    vram_bytes = s->req ? s->req->fb : 0;
    if (!bar1_len || !vram_bytes)
        return -ENODEV;
    if (!s->bar1_probe) {
        s->bar1_probe = ioremap(pci_resource_start(p, 1), PG);
        if (!s->bar1_probe)
            return -ENOMEM;
    }
    rc = gcl_bar1_linux_setup(bar0, s->bar1_probe, bar1_len, boot0, vram_bytes,
                              vram_free_base, vram_free_limit, &s->bar1);
    if (!rc) {
        s->bar1.bar1_phys = pci_resource_start(p, 1);
        dev_info(&p->dev, "GCL_BAR1_WINDOW active=1 base=%llx bytes=%llu diag=%llx\n",
                 s->bar1.mapped_base_pa, s->bar1.mapped_bytes, s->bar1.diag);
    } else {
        iounmap(s->bar1_probe);
        s->bar1_probe = NULL;
    }
    return rc;
}

int gcl_stage_bar1_slide(struct gcl_stage *s, void __iomem *bar0,
                         u64 target_pa, u64 len)
{
    if (!s || !bar0)
        return -EINVAL;
    return gcl_bar1_linux_slide(bar0, &s->bar1, target_pa, len);
}

void gcl_stage_bar1_restore(struct gcl_stage *s, void __iomem *bar0)
{
    if (!s)
        return;
    if (bar0 && s->bar1.active)
        gcl_bar1_linux_restore(bar0, &s->bar1);
    if (s->bar1_probe) {
        iounmap(s->bar1_probe);
        s->bar1_probe = NULL;
    }
}

int gcl_stage_bar1_info(struct gcl_stage *s, struct gcl_bar1_info *info)
{
    if (!s || !info)
        return -EINVAL;
    gcl_bar1_linux_fill_info(&s->bar1, info);
    return 0;
}

int gcl_stage_bar1_ioctl_slide(struct gcl_stage *s, void __iomem *bar0,
                               struct gcl_bar1_slide_req *req)
{
    if (!s || !bar0 || !req)
        return -EINVAL;
    return gcl_bar1_linux_ioctl_slide(bar0, &s->bar1, req);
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
    if (s->quarantine) {
        dev_err(dev, "GCL_STAGE_QUARANTINE pages=%u channels=%u\n", s->pages, s->count);
        goto cpu_only;
    }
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
cpu_only:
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
    if (s->bar1_probe) {
        iounmap(s->bar1_probe);
        s->bar1_probe = NULL;
    }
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
    mutex_init(&s->bar1.lock);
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

int gcl_rm_take(struct gcl_port *port, u32 *cmd, u8 **buf, u32 *len);
void gcl_rm_done(struct gcl_port *port, int rc, u32 nv_status, u32 out_len);

int gcl_rm_take(struct gcl_port *port, u32 *cmd, u8 **buf, u32 *len)
{
	(void)port; (void)cmd; (void)buf; (void)len;
	return 0;
}

void gcl_rm_done(struct gcl_port *port, int rc, u32 nv_status, u32 out_len)
{
	(void)port; (void)rc; (void)nv_status; (void)out_len;
}
