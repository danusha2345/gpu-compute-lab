// SPDX-License-Identifier: GPL-2.0-only
// Physical adapters are discovery-only. Active I/O is limited to QEMU devices.
#include <linux/module.h>
#include <linux/firmware.h>
#include <linux/pci.h>
#include <linux/io.h>
#include <linux/mutex.h>

extern u32 gcl_profile(u16 vendor, u16 device, u32 class, bool lab, bool selected);
extern u32 gcl_bar_bit(u32 index, u64 start, u64 bytes, bool memory);
extern u64 gcl_lab_offset(u32 profile, u32 mask, u64 bytes, u16 id);
extern u32 gcl_transaction(void __iomem *page, u32 seed);
extern int gcl_edu_register(void);
extern void gcl_edu_unregister(void);
extern int gcl_virtio_register(void);
extern void gcl_virtio_unregister(void);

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
static ssize_t gcl_firmware_show(struct device *dev, struct device_attribute *attr, char *buf)
{
    static const char * const names[] = { "gsp", "booter_load", "booter_unload", "bootloader" };
    struct pci_dev *pdev = to_pci_dev(dev);
    u32 chip = gcl_ga10x_chip(pdev->vendor, pdev->device, pdev->class);
    int i, pos, rc;
    bool valid = true;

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
        if (rc || code)
            valid = false;
        pos += sysfs_emit_at(buf, pos, "%s rc=%d bytes=%zu format=%u\n", name, rc, bytes, code);
        if (!rc)
            release_firmware(fw);
    }
    return pos + sysfs_emit_at(buf, pos, "headers_ok=%u authenticated=0 started=0 compute=0\n",
                               valid);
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
