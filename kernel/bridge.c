// SPDX-License-Identifier: GPL-2.0-only
// Physical adapters are discovery-only. Active I/O is limited to QEMU devices.
#include <linux/module.h>
#include <linux/firmware.h>
#include <crypto/sha2.h>
#include <linux/iommu.h>
#include <linux/pci.h>
#include <linux/io.h>
#include <linux/mutex.h>
#include <linux/vgaarb.h>

extern u32 gcl_profile(u16 vendor, u16 device, u32 class, bool lab, bool selected);
extern u32 gcl_bar_bit(u32 index, u64 start, u64 bytes, bool memory);
extern u64 gcl_lab_offset(u32 profile, u32 mask, u64 bytes, u16 id);
extern u32 gcl_transaction(void __iomem *page, u32 seed);
extern int gcl_edu_register(void);
extern void gcl_edu_unregister(void);
extern int gcl_virtio_register(void);
extern void gcl_virtio_unregister(void);
extern u32 gcl_ga10x_start_selftest(void);

static struct pci_driver gcl_driver;
static u32 bar_mask(struct pci_dev *pdev);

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
static char bdf[16];
module_param_string(bdf, bdf, sizeof(bdf), 0444);
MODULE_PARM_DESC(bdf, "Exact PCI address of an already unbound lab GPU");

static u32 profile(struct pci_dev *pdev)
{
    return gcl_profile(pdev->vendor, pdev->device, pdev->class, lab,
                       bdf[0] && !strcmp(bdf, pci_name(pdev)));
}

/* Preflight for the pinned Nouveau R535 reference. Diagnostics only.
 * The request is explicit and reads from the local firmware store.
 * No execution, MMIO, bus mastering or fallback to a userspace loader. */
extern u32 gcl_ga10x_chip(u16 vendor, u16 device, u32 class);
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

/* Byte identity against the reference manifest, independent of hardware
 * authentication. Never hash a file whose structure or size was rejected. */
static bool gcl_pinned_digest(unsigned int kind, const struct firmware *fw)
{
    static const char * const hashes[] = {
        "e30231ec0d317021770e16c81ae2c0553f728d0344248827582f78132c9447d4",
        "3ab46bf4c70d72e8fc89d98e6bdc9b83a61954a586629d26b8b5653a620237e0",
        "09240c83595856a0fe70d2ab3ec7325455cd8adfc48ec7b47f6fced1e5431beb",
        "076d2a0675131ad8a8de215c611ce4271289adcc03e2cf39995f9b29079e2136",
    };
    u8 digest[SHA256_DIGEST_SIZE], expected[SHA256_DIGEST_SIZE];

    if (kind >= ARRAY_SIZE(hashes) || hex2bin(expected, hashes[kind], sizeof(expected)))
        return false;
    sha256(fw->data, fw->size, digest);
    return !memcmp(expected, digest, sizeof(expected));
}

/* Only used by the opt-in EDU test on a virtual PCI device. Verify all four
 * files, keeping the same immutable RM allocation for DMA preparation. */
int gcl_ga10x_reference(struct device *dev, const struct firmware **image,
                         const struct firmware **loader)
{
    unsigned int i;

    *image = NULL;
    *loader = NULL;
    /* Keep both payloads in their verified allocations. Acquire the
     * loader last so a failed request can always release the image. */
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
        else
            release_firmware(fw);
    }
    return 0;
}

static ssize_t gcl_firmware_show(struct device *dev, struct device_attribute *attr, char *buf)
{
    struct pci_dev *pdev = to_pci_dev(dev);
    u32 chip = gcl_ga10x_chip(pdev->vendor, pdev->device, pdev->class);
    int i, pos, rc;
    u32 headers = 0, pinned = 0;

    if (profile(pdev) != 2 || !chip)
        return -ENODEV;
    pos = sysfs_emit(buf, "bdf=%s chip=ga%u reference=535.113.01\n", pci_name(pdev), chip);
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

static ssize_t gcl_info_show(struct device *dev,
                             struct device_attribute *attr, char *buf)
{
    struct pci_dev *pdev = to_pci_dev(dev);

    return sysfs_emit(buf, "vendor=%04x device=%04x bdf=%s class=%06x profile=%u mem_bars=0x%02x compute=0\n",
                      pdev->vendor, pdev->device, pci_name(pdev),
                      pdev->class, profile(pdev), bar_mask(pdev));
}
static DEVICE_ATTR_RO(gcl_info);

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
    rc = pcim_enable_device(pdev);
    if (rc)
        return rc;
    rc = pci_request_selected_regions(pdev, BIT(0) | BIT(2), "gcl_pci");
    if (rc)
        return rc;
    // Managed PCI enable tracks requested regions until detach (Linux 6.1).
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
    if (rc)
        pci_iounmap(pdev, ld->page);
    return rc;
}

static int gcl_probe(struct pci_dev *pdev, const struct pci_device_id *id)
{
    int rc;

    if (!profile(pdev) || !bar_mask(pdev))
        return -ENODEV;
    rc = device_create_file(&pdev->dev, &dev_attr_gcl_info);
    if (rc)
        return rc;
    if (profile(pdev) == 1)
        rc = attach_lab(pdev);
    else if (gcl_ga10x_chip(pdev->vendor, pdev->device, pdev->class))
        rc = device_create_file(&pdev->dev, &dev_attr_gcl_firmware);
    if (rc)
        device_remove_file(&pdev->dev, &dev_attr_gcl_info);
    return rc;
}

static void gcl_remove(struct pci_dev *pdev)
{
    struct lab_device *ld = pci_get_drvdata(pdev);

    if (profile(pdev) == 2 && gcl_ga10x_chip(pdev->vendor, pdev->device, pdev->class))
        device_remove_file(&pdev->dev, &dev_attr_gcl_firmware);
    if (profile(pdev) == 1 && ld) {
        device_remove_file(&pdev->dev, &dev_attr_gcl_test);
        pci_iounmap(pdev, ld->page);
    }
    device_remove_file(&pdev->dev, &dev_attr_gcl_info);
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

static int __init gcl_init(void)
{
    int rc;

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
    if (rc || !lab)
        return rc;
    rc = gcl_virtio_register();
    if (!rc) {
        rc = gcl_edu_register();
        if (rc)
            gcl_virtio_unregister();
    }
    if (rc)
        pci_unregister_driver(&gcl_driver);
    return rc;
}
static void __exit gcl_exit(void)
{
    if (lab) {
        gcl_edu_unregister();
        gcl_virtio_unregister();
    }
    pci_unregister_driver(&gcl_driver);
}
module_init(gcl_init);
module_exit(gcl_exit);
MODULE_LICENSE("GPL");
MODULE_DESCRIPTION("GPU Compute Lab discovery, QEMU VGA and virtio GPU lab transport");
