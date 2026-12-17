// SPDX-License-Identifier: GPL-2.0-only
// Exclusive diagnostic binding. Optional one-shot GA102 FWSEC test.
#include <linux/module.h>
#include <linux/proc_fs.h>
#include <linux/seq_file.h>
#include <linux/firmware.h>
#include <crypto/sha2.h>
#include <linux/iommu.h>
#include <linux/pci.h>
#include <linux/pci-p2pdma.h>
#include <linux/dma-mapping.h>
#include <linux/io.h>
#include <linux/mutex.h>
#include <linux/vgaarb.h>
#include "gcl_ffi.h"

extern u32 gcl_profile(u16 vendor, u16 device, u32 class, bool lab, bool selected);
extern u32 gcl_bar_bit(u32 index, u64 start, u64 bytes, bool memory);
extern u64 gcl_lab_offset(u32 profile, u32 mask, u64 bytes, u16 id);
extern u32 gcl_transaction(void __iomem *page, u32 seed);
extern u32 gcl_ga10x_start_selftest(void);

static struct pci_driver gcl_driver;
static u32 bar_mask(struct pci_dev *pdev);

#ifndef GCL_HARDWARE
u32 gcl_read32(void __iomem *page, u32 index)
{
    return readl(page + index * sizeof(u32));
}

void gcl_write32(void __iomem *page, u32 index, u32 value)
{
    writel(value, page + index * sizeof(u32));
}

static bool lab;
module_param(lab, bool, 0444);
MODULE_PARM_DESC(lab, "Enable the isolated QEMU lab bus");
#else
static const bool lab;
#endif
static bool inventory;
module_param(inventory, bool, 0444);
MODULE_PARM_DESC(inventory, "Enumerate all PCI display and accelerator candidates without claiming devices");
static struct proc_dir_entry *inventory_file;
extern u32 gcl_inventory_kind(u16 vendor, u16 device, u32 class);

/* No BAR mapping, firmware access, driver registration or fixed pair.
 * seq_file can grow past one page. A new read sees hotplug changes. */
static int inventory_show(struct seq_file *seq, void *data)
{
    struct pci_dev *p = NULL;

    for_each_pci_dev(p) {
        u32 kind = gcl_inventory_kind(p->vendor, p->device, p->class);

        if (!kind)
            continue;
        seq_printf(seq, "bdf=%s vendor=%04x device=%04x class=%06x subsystem=%04x:%04x kind=%s ga10x=%u claimed=0\n",
                   pci_name(p), p->vendor, p->device, p->class,
                   p->subsystem_vendor, p->subsystem_device,
                   (kind & 0xff) == 1 ? "display" : "accelerator", kind >> 8);
        if (seq_has_overflowed(seq)) {
            pci_dev_put(p);
            break;
        }
    }
    return 0;
}

static bool observe;
module_param(observe, bool, 0444);
MODULE_PARM_DESC(observe, "Snapshot one display function without registering a bus driver");
static bool boot_id;
module_param(boot_id, bool, 0444);
MODULE_PARM_DESC(boot_id, "Read PMC_BOOT_0 once on a selected, secondary, GCL-owned GA10x");
static bool stage;
module_param(stage, bool, 0444);
MODULE_PARM_DESC(stage, "Prepare a private GA102 R535 image on a stopped boot_id target");
#ifdef GCL_HARDWARE
static const unsigned int stage_test;
#else
static unsigned int stage_test;
module_param(stage_test, uint, 0444);
MODULE_PARM_DESC(stage_test, "Isolated VGA only: 1 prepare, 2 allocation failure, 3 alias, 4 image, 5 LibOS, 6 PTE, 7 partial channels, 8 prefix corruption, 9 prefilled RX, 10 damaged booter, 11 wrong revision");
#endif
static bool stage_rom;
static unsigned int falcon_step;
#ifdef GCL_HARDWARE
module_param(falcon_step, uint, 0400);
MODULE_PARM_DESC(falcon_step, "Enable one explicit BDF-only Falcon operation (1 limits, 2 reset, 3 FRTS, 4 shutdown, 5 GSP-RM round trip, 6 register/revoke empty VM, 7 query CE and test VM, 8 read pinned VRAM, 9 test and restore pinned VRAM, 10 stage CE context, 11 allocate/free CE channel, 12 bind CE, 13 create/free CE, 14 mapped VM, 15 schedule idle CE, 16 copy one SYS page, 17 round trip through VRAM, 18 reuse CE, 19 byte ranges, 20 wrap CE twice, 21 pair, 22 batch, 23 batched wrap, 24 split batch, 25 cross pages, 26 edge sizes, 27 large copy, 28 scattered ranges, 29 striped pages, 30 replace SYS page, 31 rotate SYS pages, 32 TLB wrap, 33 GR buffers, 34 golden, 35 GR context, 36..41 SM86, 42..44 GR reuse/stream/wrap, 45..48 GR pair/batch/wrap/cross, 49..51 SM86 interpreter, 52 verified client bytecode, 53 external program series, 54 VRAM chain, 55 resident programs, 56..58 dependent groups, 59 busy, 60 hybrid, 61 long chain)");
#endif
#ifdef GCL_HARDWARE
module_param(stage_rom, bool, 0444);
MODULE_PARM_DESC(stage_rom, "Read the GA102 PROM aperture, never execute FWSEC");
#endif
static unsigned int stage_channels;
module_param(stage_channels, uint, 0444);
MODULE_PARM_DESC(stage_channels, "Prepare 1..32 independent unpublished SYS page trees and copy channel drafts per staged device");
struct gcl_card {
    u32 raw;
    struct gcl_stage *cold;
};
static char bdf[16];
module_param_string(bdf, bdf, sizeof(bdf), 0444);
MODULE_PARM_DESC(bdf, "Exact PCI address. Without observe, use an already unbound lab GPU");
static char peer_bdf[16];
module_param_string(peer_bdf, peer_bdf, sizeof(peer_bdf), 0444);
MODULE_PARM_DESC(peer_bdf, "Second exact PCI address for observe or a two-device BOOT0 test");

static u32 profile(struct pci_dev *pdev)
{
    return gcl_profile(pdev->vendor, pdev->device, pdev->class, lab,
                       (bdf[0] && !strcmp(bdf, pci_name(pdev))) ||
                       (boot_id && peer_bdf[0] && !strcmp(peer_bdf, pci_name(pdev))));
}

/* Preflight for the pinned Nouveau R535 reference. Diagnostics only.
 * The request is explicit and reads from the local firmware store.
 * No execution, MMIO, bus mastering or fallback to a userspace loader. */
extern u32 gcl_ga10x_chip(u16 vendor, u16 device, u32 class);
extern u32 gcl_ga10x_boot_chip(u32 pci_chip, u32 boot0);
extern u32 gcl_ga10x_fw(u32 chip, u32 kind, const u8 *blob, u64 size);

/* This is a diagnostic snapshot, not an activation request. Keep the
 * fixed-width layout synchronized with kernel/ga10x_start.rs. */
struct gcl_ga10x_snapshot {
    u32 bdf, class, revision;
    u16 vendor, device, subvendor, subdevice;
    u32 profile, owner, display, bars;
    s32 iommu_group;
    u32 headers;
};
static_assert(sizeof(struct gcl_ga10x_snapshot) == 44);
extern u32 gcl_ga10x_blockers(const struct gcl_ga10x_snapshot *snapshot);

static int gcl_ga10x_report(struct pci_dev *pdev, u32 headers, char *buf, int pos)
{
    static const char * const reasons[] = {
        "selection", "chip", "owner", "primary_or_unknown", "bar0_or_bar1",
        "iommu_group", "firmware_headers", "diagnostic_only", "board_pin",
        "recovery", "dma_isolation", "firmware_trust", "gsp_protocol",
        "service_layout", "transport"
    };
    struct pci_dev *primary = vga_default_device();
    struct iommu_group *group = iommu_group_get(&pdev->dev);
    struct gcl_ga10x_snapshot s = {
        .bdf = ((u32)pci_domain_nr(pdev->bus) << 16) |
               (pdev->bus->number << 8) | pdev->devfn,
        .class = pdev->class,
        .revision = pdev->revision,
        .vendor = pdev->vendor,
        .device = pdev->device,
        .subvendor = pdev->subsystem_vendor,
        .subdevice = pdev->subsystem_device,
        .profile = profile(pdev),
        .owner = pdev->driver == &gcl_driver,
        .bars = bar_mask(pdev),
        .iommu_group = group ? iommu_group_id(group) : -1,
        .headers = headers,
    };
    u32 mask;
    int i;

    if (group)
        iommu_group_put(group);
    /* No primary device and no ROM shadow is inconclusive. A different
     * boot adapter alone does not guarantee a GPU is free of display use. */
    if (primary == pdev ||
        (pdev->resource[PCI_ROM_RESOURCE].flags & IORESOURCE_ROM_SHADOW))
        s.display = 1;
    else if (primary)
        s.display = 2;
    mask = gcl_ga10x_blockers(&s);
    pos += sysfs_emit_at(buf, pos,
        "mode=diagnostic start_authorized=0 vendor=%04x device=%04x class=%06x revision=%02x subsystem=%04x:%04x owner_gcl=%u boot_display=%s iommu_group=%d\n",
        s.vendor, s.device, s.class, s.revision, s.subvendor, s.subdevice, s.owner,
        s.display == 1 ? "primary" : (s.display == 2 ? "secondary" : "unknown"),
        s.iommu_group);
    pos += sysfs_emit_at(buf, pos,
        "mem_bars=0x%02x bar0_bytes=%llu bar1_bytes=%llu headers_mask=0x%x blockers=0x%x\n",
        s.bars, (unsigned long long)pci_resource_len(pdev, 0),
        (unsigned long long)pci_resource_len(pdev, 1), headers, mask);
    for (i = 0; i < ARRAY_SIZE(reasons); i++)
        if (mask & BIT(i))
            pos += sysfs_emit_at(buf, pos, "blocked=%s\n", reasons[i]);
    return pos;
}

static const char * const names[] = { "gsp", "booter_load", "booter_unload", "bootloader" };
extern const u8 gcl_ga10x_sha256[4][SHA256_DIGEST_SIZE];
static_assert(ARRAY_SIZE(names) == ARRAY_SIZE(gcl_ga10x_sha256));

/* Byte identity against the reference manifest, independent of hardware
 * authentication. Never hash a file whose structure or size was rejected. */
static bool gcl_pinned_digest(unsigned int kind, const struct firmware *fw)
{
    u8 digest[SHA256_DIGEST_SIZE];

    if (kind >= ARRAY_SIZE(gcl_ga10x_sha256))
        return false;
    sha256(fw->data, fw->size, digest);
    return !memcmp(gcl_ga10x_sha256[kind], digest, sizeof(digest));
}

extern int gcl_ga102_sec2(u32 kind, const u8 *bytes, size_t len, u32 *out);

/* Verify all four GA102 files, keeping the same immutable RM allocation
 * for the isolated transport or private cold preparation. */
int gcl_ga10x_reference(struct device *dev, const struct firmware **image,
                         const struct firmware **loader, const struct firmware **booters)
{
    unsigned int i;

    *image = NULL;
    *loader = NULL;
    /* Optional zeroed booter slots are owned by the stage and released
     * by gcl_stage_close even after a partially successful request. */
    for (i = 0; i < ARRAY_SIZE(names); i++) {
        const struct firmware *fw;
        char name[96];
        int rc;

        snprintf(name, sizeof(name), "nvidia/ga102/gsp/%s-535.113.01.bin", names[i]);
        rc = request_firmware_direct(&fw, name, dev);
        if (rc) {
            release_firmware(*image);
            *image = NULL;
            return rc;
        }
        if (gcl_ga10x_fw(102, i, fw->data, fw->size))
            rc = -EINVAL;
        else if (!gcl_pinned_digest(i, fw))
            rc = -EBADMSG;
        else if (i == 1 || i == 2) {
            u32 desc[4];

            rc = gcl_ga102_sec2(i, fw->data, fw->size, desc);
            if (!rc)
                dev_info(dev, "GCL_SEC2 kind=%u imem=%u dmem=%u slots=%u signature_bytes=%u executed=0\n",
                         i, desc[0], desc[1], desc[2], desc[3]);
        }
        if (rc) {
            release_firmware(fw);
            release_firmware(*image);
            *image = NULL;
            return rc;
        }
        if (i == 0)
            *image = fw;
        else if (i == 3)
            *loader = fw;
        else if (booters)
            booters[i - 1] = fw;
        else
            release_firmware(fw);
    }
    return 0;
}

static int gcl_firmware_report(struct pci_dev *pdev, char *buf, int pos)
{
    struct device *dev = &pdev->dev;
    u32 chip = gcl_ga10x_chip(pdev->vendor, pdev->device, pdev->class);
    int i, rc;
    u32 headers = 0, pinned = 0;

    if (profile(pdev) != 2 || !chip)
        return -ENODEV;
    pos += sysfs_emit_at(buf, pos, "bdf=%s chip=ga%u reference=535.113.01\n", pci_name(pdev), chip);
    for (i = 0; i < ARRAY_SIZE(names); i++) {
        const struct firmware *fw = NULL;
        char name[96];
        u32 code;
        size_t bytes;

        snprintf(name, sizeof(name), "nvidia/ga%u/gsp/%s-535.113.01.bin", chip, names[i]);
        rc = request_firmware_direct(&fw, name, dev);
        bytes = rc ? 0 : fw->size;
        code = gcl_ga10x_fw(chip, i, rc ? NULL : fw->data, bytes);
        if (!rc && !code) {
            headers |= BIT(i);
            if (gcl_pinned_digest(i, fw))
                pinned |= BIT(i);
        }
        pos += sysfs_emit_at(buf, pos, "%s rc=%d bytes=%zu format=%u\n", name, rc, bytes, code);
        if (!rc)
            release_firmware(fw);
    }
    pos += sysfs_emit_at(buf, pos, "reference_sha256_mask=0x%x reference_match=%u\n",
                         pinned, pinned == GENMASK(3, 0));
    pos = gcl_ga10x_report(pdev, headers, buf, pos);
    return pos + sysfs_emit_at(buf, pos, "headers_ok=%u authenticated=0 started=0 compute=0\n",
                               headers == 0xf);
}
static ssize_t gcl_firmware_show(struct device *dev, struct device_attribute *attr, char *buf)
{
    return gcl_firmware_report(to_pci_dev(dev), buf, 0);
}
static struct device_attribute dev_attr_gcl_firmware = __ATTR(gcl_firmware, 0400, gcl_firmware_show, NULL);

static u32 bar_mask(struct pci_dev *pdev)
{
    int i;
    u32 mask = 0;

    for (i = 0; i < PCI_STD_NUM_BARS; ++i) {
        unsigned long flags = pci_resource_flags(pdev, i);
        mask |= gcl_bar_bit(i, pci_resource_start(pdev, i),
                            pci_resource_len(pdev, i),
                            (flags & IORESOURCE_MEM) && !(flags & IORESOURCE_UNSET));
    }
    return mask;
}

static int gcl_info_report(struct pci_dev *pdev, char *buf, int pos)
{
    return pos + sysfs_emit_at(buf, pos, "vendor=%04x device=%04x bdf=%s class=%06x profile=%u mem_bars=0x%02x compute=0\n",
                      pdev->vendor, pdev->device, pci_name(pdev),
                      pdev->class, profile(pdev), bar_mask(pdev));
}
static ssize_t gcl_info_show(struct device *dev, struct device_attribute *attr, char *buf)
{
    struct pci_dev *pdev = to_pci_dev(dev);
    int pos = gcl_info_report(pdev, buf, 0);

    if (boot_id) {
        const struct gcl_card *card = pci_get_drvdata(pdev);
        u32 chip = gcl_ga10x_chip(pdev->vendor, pdev->device, pdev->class);

        if (!card || !gcl_ga10x_boot_chip(chip, card->raw))
            return -ENODEV;
        pos += sysfs_emit_at(buf, pos,
            "boot0=0x%08x chipset=0x%03x revision=0x%02x match=ga%u reads=1 writes=0 compute=0\n",
            card->raw, (card->raw >> 20) & 0x1ff, card->raw & 0xff, chip);
    }
    return pos;
}
static DEVICE_ATTR_RO(gcl_info);

static ssize_t stage_show(struct device *dev, struct device_attribute *attr, char *buf)
{
    struct gcl_card *card = dev_get_drvdata(dev);

    return card ? gcl_stage_show(card->cold, buf) : -ENODEV;
}
static DEVICE_ATTR(gcl_stage, 0400, stage_show, NULL);

#ifndef GCL_HARDWARE
struct lab_device {
    struct mutex lock;
    void __iomem *page;
    u16 dispi;
    u32 seed;
    u32 completed;
    bool failed;
};

static ssize_t gcl_test_show(struct device *dev, struct device_attribute *attr, char *buf)
{
    struct lab_device *ld = dev_get_drvdata(dev);
    ssize_t n;

    mutex_lock(&ld->lock);
    n = sysfs_emit(buf, "dispi=0x%04x seed=%u completed=%u failed=%u\n",
                   ld->dispi, ld->seed, ld->completed, ld->failed);
    mutex_unlock(&ld->lock);
    return n;
}

// Two complementary writes and restoration per word. Posted writes are
// flushed by the following read from the same device. No DMA or bus mastering.
static ssize_t gcl_test_store(struct device *dev, struct device_attribute *attr,
                              const char *buf, size_t count)
{
    struct lab_device *ld = dev_get_drvdata(dev);
    u32 seed;
    int rc = kstrtou32(buf, 10, &seed);

    if (rc)
        return rc;
    mutex_lock(&ld->lock);
    if (!ld->failed) {
        ld->seed = seed;
        ld->completed = gcl_transaction(ld->page, seed);
        ld->failed = ld->completed != 1024;
    }
    rc = ld->failed ? -EIO : 0;
    mutex_unlock(&ld->lock);
    if (rc)
        return rc;
    return count;
}
static DEVICE_ATTR_RW(gcl_test);

#define GCL_LAB_BARS (BIT(0) | BIT(2))

/* Keep the same ownership model on kernels that no longer auto-track
 * pci_request_selected_regions() after pcim_enable_device(). */
static void release_lab_bars(void *data)
{
    struct pci_dev *pdev = data;

    pci_release_selected_regions(pdev, GCL_LAB_BARS);
    pci_disable_device(pdev);
}

static int attach_lab(struct pci_dev *pdev)
{
    struct lab_device *ld;
    void __iomem *regs;
    u64 offset;
    int rc;

    if (profile(pdev) != 1 || (bar_mask(pdev) & 5) != 5 ||
        pci_resource_len(pdev, 2) < 0x502)
        return -ENODEV;
    ld = devm_kzalloc(&pdev->dev, sizeof(*ld), GFP_KERNEL);
    if (!ld)
        return -ENOMEM;
    rc = pci_enable_device(pdev);
    if (rc)
        return rc;
    rc = pci_request_selected_regions(pdev, GCL_LAB_BARS, "gcl_pci");
    if (rc) {
        pci_disable_device(pdev);
        return rc;
    }
    rc = devm_add_action_or_reset(&pdev->dev, release_lab_bars, pdev);
    if (rc)
        return rc;
    regs = pci_iomap(pdev, 2, 0x502);
    if (!regs)
        return -ENOMEM;
    ld->dispi = readw(regs + 0x500);
    pci_iounmap(pdev, regs);
    offset = gcl_lab_offset(profile(pdev), bar_mask(pdev),
                            pci_resource_len(pdev, 0), ld->dispi);
    if (!offset)
        return -ENODEV;
    ld->page = pci_iomap_range(pdev, 0, offset, 4096);
    if (!ld->page)
        return -ENOMEM;
    mutex_init(&ld->lock);
    pci_set_drvdata(pdev, ld);
    rc = device_create_file(&pdev->dev, &dev_attr_gcl_test);
    if (rc) {
        pci_set_drvdata(pdev, NULL);
        pci_iounmap(pdev, ld->page);
    }
    return rc;
}

#endif
static bool boot_id_target(struct pci_dev *pdev)
{
    struct pci_dev *primary = vga_default_device();

    return profile(pdev) == 2 && primary && primary != pdev &&
           !(pdev->resource[PCI_ROM_RESOURCE].flags & IORESOURCE_ROM_SHADOW) &&
           gcl_ga10x_chip(pdev->vendor, pdev->device, pdev->class) &&
           (!stage || (gcl_ga10x_chip(pdev->vendor, pdev->device, pdev->class) == 102 &&
                       (bar_mask(pdev) & 0xb) == 0xb && !pdev->is_virtfn));
}

// Only the documented identity DWORD. Leave PCI command bits, power state,
// engines, bus mastering and interrupts untouched. No user-defined offset.
static int read_boot_id(struct pci_dev *pdev, u32 *raw)
{
    struct iommu_group *group;
    void __iomem *reg;
    u32 chip;
    u16 command;
    int rc;

    if (!boot_id_target(pdev) || pdev->driver != &gcl_driver ||
        pci_channel_offline(pdev) || pdev->current_state != PCI_D0 ||
        !(bar_mask(pdev) & BIT(0)) || pci_resource_len(pdev, 0) < sizeof(u32) ||
        (pci_resource_flags(pdev, 0) & IORESOURCE_PREFETCH))
        return -ENODEV;
    group = iommu_group_get(&pdev->dev);
    if (!group)
        return -ENODEV;
    iommu_group_put(group);
    if (pci_read_config_word(pdev, PCI_COMMAND, &command) ||
        command == 0xffff || !(command & PCI_COMMAND_MEMORY) ||
        (stage && (command & PCI_COMMAND_MASTER)))
        return -EIO;
    rc = pci_request_region(pdev, 0, "gcl_boot_id");
    if (rc)
        return rc;
    reg = pci_iomap_range(pdev, 0, 0, sizeof(*raw));
    if (!reg) {
        pci_release_region(pdev, 0);
        return -ENOMEM;
    }
    *raw = readl(reg);
    pci_iounmap(pdev, reg);
    pci_release_region(pdev, 0);
    chip = gcl_ga10x_chip(pdev->vendor, pdev->device, pdev->class);
    if (!gcl_ga10x_boot_chip(chip, *raw))
        return -ENODEV;
    return 0;
}

#ifdef GCL_HARDWARE
static ssize_t falcon_show(struct device *dev, struct device_attribute *attr, char *buf)
{
    struct gcl_card *card = dev_get_drvdata(dev);

    return gcl_stage_result(card->cold, buf);
}

static ssize_t falcon_store(struct device *dev, struct device_attribute *attr,
                            const char *buf, size_t count)
{
    struct gcl_card *card = dev_get_drvdata(dev);
    struct pci_dev *pdev = to_pci_dev(dev);
    int rc;

    if (!capable(CAP_SYS_RAWIO) || !boot_id_target(pdev) ||
        pdev->driver != &gcl_driver || strcmp(bdf, pci_name(pdev)) ||
        count != strlen(bdf) || memcmp(buf, bdf, count))
        return -EPERM;
    rc = gcl_stage_engine(card->cold, card->raw, falcon_step);
    return rc ? rc : count;
}

static struct device_attribute dev_attr_gcl_falcon =
    __ATTR(gcl_falcon, 0600, falcon_show, falcon_store);
#endif

static int gcl_probe(struct pci_dev *pdev, const struct pci_device_id *id)
{
    struct gcl_card *card = NULL;
    int rc;

    if (!profile(pdev) || !bar_mask(pdev))
        return -ENODEV;
    if (stage_test && (profile(pdev) != 1 || strcmp(pci_name(pdev), "0000:00:02.0")))
        return -ENODEV;
    if (boot_id || stage_test) {
        card = devm_kzalloc(&pdev->dev, sizeof(*card), GFP_KERNEL);
        if (!card)
            return -ENOMEM;
        if (boot_id) {
            rc = read_boot_id(pdev, &card->raw);
            if (rc)
                return rc;
        }
        if (stage || stage_test) {
            rc = gcl_stage_open(pdev, stage_test, stage_channels, stage_rom, &card->cold);
            if (rc)
                return rc;
        }
        pci_set_drvdata(pdev, card);
    }
    rc = device_create_file(&pdev->dev, &dev_attr_gcl_info);
    if (rc)
        goto failed;
    if (card && card->cold) {
        rc = device_create_file(&pdev->dev, &dev_attr_gcl_stage);
        if (rc) {
            device_remove_file(&pdev->dev, &dev_attr_gcl_info);
            goto failed;
        }
    }
#ifndef GCL_HARDWARE
    if (profile(pdev) == 1 && !stage_test)
        rc = attach_lab(pdev);
    else
#endif
    if (gcl_ga10x_chip(pdev->vendor, pdev->device, pdev->class))
        rc = device_create_file(&pdev->dev, &dev_attr_gcl_firmware);
#ifdef GCL_HARDWARE
    if (!rc && falcon_step && !strcmp(bdf, pci_name(pdev))) {
        rc = device_create_file(&pdev->dev, &dev_attr_gcl_falcon);
        if (rc)
            device_remove_file(&pdev->dev, &dev_attr_gcl_firmware);
    }
#endif
    if (rc) {
        if (card && card->cold)
            device_remove_file(&pdev->dev, &dev_attr_gcl_stage);
        device_remove_file(&pdev->dev, &dev_attr_gcl_info);
    }
failed:
    if (rc && card) {
        gcl_stage_close(card->cold);
        pci_set_drvdata(pdev, NULL);
    }
    return rc;
}

static void gcl_remove(struct pci_dev *pdev)
{
#ifndef GCL_HARDWARE
    struct lab_device *ld = pci_get_drvdata(pdev);
#endif

#ifdef GCL_HARDWARE
    if (falcon_step && !strcmp(bdf, pci_name(pdev)))
        device_remove_file(&pdev->dev, &dev_attr_gcl_falcon);
#endif
    if (profile(pdev) == 2 && gcl_ga10x_chip(pdev->vendor, pdev->device, pdev->class))
        device_remove_file(&pdev->dev, &dev_attr_gcl_firmware);
#ifndef GCL_HARDWARE
    if (profile(pdev) == 1 && !stage_test && ld) {
        device_remove_file(&pdev->dev, &dev_attr_gcl_test);
        pci_set_drvdata(pdev, NULL);
        pci_iounmap(pdev, ld->page);
    }
#endif
    device_remove_file(&pdev->dev, &dev_attr_gcl_info);
    if (boot_id || stage_test) {
        struct gcl_card *card = pci_get_drvdata(pdev);

        if (card->cold) {
            device_remove_file(&pdev->dev, &dev_attr_gcl_stage);
            gcl_stage_close(card->cold);
        }
        pci_set_drvdata(pdev, NULL);
    }
}

// No modalias autoload or forced unbinding.
static const struct pci_device_id lab_ids[] = {
    { PCI_DEVICE(0x1234, 0x1111) }, { }
};
static const struct pci_device_id physical_ids[] = {
    { PCI_DEVICE(0x10de, PCI_ANY_ID) },
    { PCI_DEVICE(0x1002, PCI_ANY_ID) },
    { PCI_DEVICE(0x8086, PCI_ANY_ID) }, { }
};
static const struct pci_device_id inert_ids[] = { { } };
static struct pci_driver gcl_driver = {
    .name = "gcl_pci",
    .probe = gcl_probe,
    .remove = gcl_remove,
};

#ifndef GCL_HARDWARE
/* Fixture only. Both functions must be on the same virtual root bus.
 * The provider owns the entire VGA BAR and already mapped its last page.
 * No physical-profile GPU, caller-selected address or driver-private
 * pointer from outside this module can reach the EDU requester. */
int gcl_lab_peer(struct pci_dev *edu_dev, void *ctx)
{
    struct pci_dev *vga;
    struct lab_device *ld;
    u64 offset, phys;
    int rc = -ENODEV;

    if (!lab || bdf[0] || peer_bdf[0] || observe || boot_id ||
        edu_dev->vendor != 0x1234 || edu_dev->device != 0x11e8 ||
        strcmp(pci_name(edu_dev), "0000:00:05.0") ||
        device_iommu_mapped(&edu_dev->dev))
        return -ENODEV;
    vga = pci_get_domain_bus_and_slot(0, 0, PCI_DEVFN(2, 0));
    if (!vga)
        return -ENODEV;
    if (!device_trylock(&vga->dev)) {
        pci_dev_put(vga);
        return -EBUSY;
    }
    if (vga->driver != &gcl_driver || vga->bus != edu_dev->bus ||
        !pci_is_root_bus(vga->bus) || profile(vga) != 1 ||
        pci_channel_offline(vga) || pci_channel_offline(edu_dev) ||
        pci_resource_start(vga, 0) != pci_bus_address(vga, 0))
        goto out;
    ld = pci_get_drvdata(vga);
    if (!ld || !ld->page)
        goto out;
    mutex_lock(&ld->lock);
    offset = gcl_lab_offset(1, bar_mask(vga), pci_resource_len(vga, 0), ld->dispi);
    phys = pci_resource_start(vga, 0) + offset;
    if (!ld->failed && offset && phys >= SZ_256M && phys <= U32_MAX - 4095 &&
        IS_ALIGNED(phys, 4096) && pci_resource_end(vga, 0) == phys + 4095) {
        rc = gcl_edu_peer_test(edu_dev, ctx, ld->page, phys);
        if (rc)
            ld->failed = true;
    }
    mutex_unlock(&ld->lock);
out:
    device_unlock(&vga->dev);
    pci_dev_put(vga);
    return rc;
}

#endif
// A one-shot metadata snapshot. No driver registration, device attribute,
// PCI enable, reservation, BAR mapping or access to the owner's private data.
static char observed[PAGE_SIZE] __aligned(PAGE_SIZE);
static int observed_len;

static int gcl_get_report(char *buf, const struct kernel_param *kp)
{
    int n = smp_load_acquire(&observed_len);

    if (!n)
        return -ENODATA;
    memcpy(buf, observed, n);
    return n;
}
static const struct kernel_param_ops report_ops = { .get = gcl_get_report };
module_param_cb(report, &report_ops, NULL, 0400);
MODULE_PARM_DESC(report, "Immutable PCI metadata captured by observe or an owned pair");

/* Gather the kernel's existing PCI tree. No BAR address ever becomes a
 * peer mapping. In observe mode even the ACS configuration reads performed
 * internally by Linux P2PDMA are excluded. */
extern u32 gcl_peer_path(const u32 *a, u32 n, const u32 *b, u32 m);
struct gcl_path {
    u32 hop[256];
    u32 count;
};

static int peer_walk(struct pci_dev *p, struct gcl_path *path)
{
    for (; p; p = pci_upstream_bridge(p)) {
        if (path->count == ARRAY_SIZE(path->hop))
            return -EOVERFLOW;
        path->hop[path->count++] = ((u32)pci_domain_nr(p->bus) << 16) |
                                   (p->bus->number << 8) | p->devfn;
    }
    return 0;
}

static struct pci_dev *find_display(const char *address)
{
    struct pci_dev *p = NULL;

    for_each_pci_dev(p) {
        if (!strcmp(address, pci_name(p)) &&
            ((p->class >> 8) == PCI_CLASS_DISPLAY_VGA ||
             (p->class >> 8) == PCI_CLASS_DISPLAY_3D))
            return p;
    }
    return NULL;
}

static int peer_direction(int pos, struct pci_dev *req, struct pci_dev *provider,
                          u32 path)
{
    int distance = -1, dma_ops = -1;
    const char *status = "NOT_QUERIED";
    u32 hops = path & 0xffff;

    if (!observe) {
        status = "DISABLED";
        if (IS_ENABLED(CONFIG_PCI_P2PDMA)) {
            distance = pci_p2pdma_distance(provider, &req->dev, false);
            dma_ops = dma_pci_p2pdma_supported(&req->dev);
            status = distance < 0 ? "REJECTED" :
                     distance != (int)hops ? "MISMATCH" : "COMPATIBLE";
        }
    }
    return pos + sysfs_emit_at(observed, pos,
        "route requester=%s provider=%s hops=%u shared_bridge=%u linux_p2pdma=%s distance=%d dma_ops=%d peer_memory=0 host_fallback=0 transfer=NOT_RUN\n",
        pci_name(req), pci_name(provider), hops, !!(path & BIT(16)),
        status, distance, dma_ops);
}

static int __init peer_report(void)
{
    struct gcl_path *p;
    struct pci_dev *a, *b;
    int pos, rc = -ENODEV;
    u32 path, reads = 0;

    p = kcalloc(2, sizeof(*p), GFP_KERNEL);
    if (!p)
        return -ENOMEM;
    pci_lock_rescan_remove();
    a = find_display(bdf);
    b = find_display(peer_bdf);
    if (!a || !b || a == b)
        goto out;
    if (!device_trylock(&a->dev)) {
        rc = -EBUSY;
        goto out;
    }
    if (!device_trylock(&b->dev)) {
        rc = -EBUSY;
        goto unlock_a;
    }
    /* A successful registration need not mean either probe succeeded. */
    if (!observe && (a->driver != &gcl_driver || b->driver != &gcl_driver ||
                     !pci_get_drvdata(a) || !pci_get_drvdata(b) ||
                     pci_channel_offline(a) || pci_channel_offline(b)))
        goto unlock;
    if (!observe) {
        struct gcl_card *ca = pci_get_drvdata(a), *cb = pci_get_drvdata(b);

        if (stage && (!ca->cold || !cb->cold))
            goto unlock;
        reads = 2 + gcl_stage_reads(ca->cold) + gcl_stage_reads(cb->cold);
    }
    rc = peer_walk(a, &p[0]);
    if (!rc)
        rc = peer_walk(b, &p[1]);
    if (rc)
        goto unlock;
    path = gcl_peer_path(p[0].hop, p[0].count, p[1].hop, p[1].count);
    if (!path) {
        rc = -EINVAL;
        goto unlock;
    }
    pos = sysfs_emit(observed,
        "mode=%s bdf=%s peer_bdf=%s binding_changed=%u mmio=%u dma=0 compute=0\n",
        observe ? "peer" : "peer_owned", bdf, peer_bdf, !observe, reads);
    pos = peer_direction(pos, a, b, path);
    pos = peer_direction(pos, b, a, path);
    if (pos >= PAGE_SIZE - 1)
        rc = -EOVERFLOW;
    else
        smp_store_release(&observed_len, pos);
unlock:
    device_unlock(&b->dev);
unlock_a:
    device_unlock(&a->dev);
out:
    pci_dev_put(b);
    pci_dev_put(a);
    pci_unlock_rescan_remove();
    kfree(p);
    return rc;
}

static int __init gcl_observe(void)
{
    struct pci_dev *pdev = NULL;
    int pos;

    if (lab || !bdf[0])
        return -EINVAL;
    for_each_pci_dev(pdev) {
        if (strcmp(bdf, pci_name(pdev)))
            continue;
        if ((pdev->class >> 8) != PCI_CLASS_DISPLAY_VGA &&
            (pdev->class >> 8) != PCI_CLASS_DISPLAY_3D) {
            pci_dev_put(pdev);
            return -ENODEV;
        }
        pos = sysfs_emit(observed, "mode=observe bdf=%s binding_changed=0 mmio=0 dma=0 compute=0\n", bdf);
        pos = gcl_info_report(pdev, observed, pos);
        if (gcl_ga10x_chip(pdev->vendor, pdev->device, pdev->class))
            pos = gcl_firmware_report(pdev, observed, pos);
        pci_dev_put(pdev);
        if (pos < 0)
            return pos;
        if (pos >= PAGE_SIZE - 1)
            return -EOVERFLOW;
        smp_store_release(&observed_len, pos);
        return 0;
    }
    return -ENODEV;
}

static int __init gcl_init(void)
{
    int rc;

    if (falcon_step && (falcon_step > 61 || !stage_rom || inventory))
        return -EINVAL;
#ifdef GCL_HARDWARE
    rc = gcl_client_init(falcon_step);
    if (rc)
        return rc;
#endif
    if (inventory) {
        if (stage || stage_rom || stage_test || stage_channels || observe ||
            lab || boot_id || bdf[0] || peer_bdf[0])
            return -EINVAL;
#ifndef GCL_HARDWARE
        if (gcl_edu_peer_requested())
            return -EINVAL;
#endif
        inventory_file = proc_create_single("gcl_pci_inventory", 0400, NULL, inventory_show);
        return inventory_file ? 0 : -ENOMEM;
    }
    if (stage_rom && !stage)
        return -EINVAL;
    if (stage && (!boot_id || observe || lab || stage_test || !bdf[0]))
        return -EINVAL;
    if (stage_channels > 32 || (stage_channels && !stage && !stage_test) ||
        (stage_test >= 6 && !stage_channels))
        return -EINVAL;
#ifndef GCL_HARDWARE
    if (stage_test && (stage_test > 11 || !lab || observe || boot_id ||
                       bdf[0] || peer_bdf[0] || gcl_edu_peer_requested()))
        return -EINVAL;
    if (!lab && gcl_edu_peer_requested())
        return -EINVAL;
#endif
    if (peer_bdf[0]) {
        if (lab || !bdf[0] || !strcmp(peer_bdf, bdf) || observe == boot_id)
            return -EINVAL;
        if (observe)
            return peer_report();
    }
    if (boot_id) {
        unsigned int i;
        const char *targets[] = { bdf, peer_bdf };

        if (observe || lab || !bdf[0])
            return -EINVAL;
        for (i = 0; i < ARRAY_SIZE(targets) && targets[i][0]; i++) {
            struct pci_dev *pdev = find_display(targets[i]);
            bool eligible = pdev && !READ_ONCE(pdev->driver) && boot_id_target(pdev);

            pci_dev_put(pdev);
            if (!eligible)
                return -ENODEV;
        }
    }
    if (observe)
        return gcl_observe();
    if (lab && bdf[0])
        return -EINVAL;
    if (lab) {
        u32 test = gcl_ga10x_start_selftest();

        if (test) {
            pr_err("gcl_pci: GA10X_MODEL_FAIL case=0x%x hardware=0\n", test);
            return -EIO;
        }
        pr_info("gcl_pci: GA10X_MODEL_OK stages=6 refusals=6 quarantine=18 cycles=10 hardware=0\n");
    }
    gcl_driver.id_table = lab ? lab_ids : (bdf[0] ? physical_ids : inert_ids);
    rc = pci_register_driver(&gcl_driver);
    if (!rc && boot_id && peer_bdf[0]) {
        rc = peer_report();
        if (rc)
            pci_unregister_driver(&gcl_driver);
        return rc;
    }
#ifndef GCL_HARDWARE
    if (rc || !lab || stage_test)
        return rc;
    rc = gcl_virtio_register();
    if (!rc) {
        rc = gcl_edu_register();
        if (rc)
            gcl_virtio_unregister();
    }
    if (rc)
        pci_unregister_driver(&gcl_driver);
#endif
    return rc;
}
static void __exit gcl_exit(void)
{
    if (inventory_file) {
        proc_remove(inventory_file);
        return;
    }
    if (observe)
        return;
#ifndef GCL_HARDWARE
    if (lab && !stage_test) {
        gcl_edu_unregister();
        gcl_virtio_unregister();
    }
#endif
    pci_unregister_driver(&gcl_driver);
}
module_init(gcl_init);
module_exit(gcl_exit);
MODULE_LICENSE("GPL");
#ifdef GCL_HARDWARE
MODULE_DESCRIPTION("GPU Compute Lab native PCI hardware profile");
#else
MODULE_DESCRIPTION("GPU Compute Lab discovery, QEMU VGA and virtio GPU lab transport");
#endif
