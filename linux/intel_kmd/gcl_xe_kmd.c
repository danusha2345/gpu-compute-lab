// SPDX-License-Identifier: GPL-2.0
/*
 * GCL6 Intel Xe Linux Kernel Mode Driver Skeleton (gcl_xe_kmd.ko)
 * Supports Intel Xe2 (Battlemage), Xe3P (Crescent Island D270 / Server / Pro),
 * Xe-HPC (Max), Flex (ATS-M), and Xe-HPG (Alchemist) PCI devices (VEN_8086).
 */

#include <linux/atomic.h>
#include <linux/firmware.h>
#include <linux/fs.h>
#include <linux/io.h>
#include <linux/ioctl.h>
#include <linux/miscdevice.h>
#include <linux/module.h>
#include <linux/pci.h>
#include <linux/slab.h>
#include <linux/uaccess.h>

#define GCL_XE_SLOT_COUNT 10U
#define GCL_XE_INFO_MAGIC 0x47435845U

struct gcl_xe_info {
	u32 magic;
	u16 vendor_id;
	u16 device_id;
	u32 pci_bdf;
	u32 fw_loaded;
	u64 bar0_pa;
	u64 bar0_len;
	u64 bar2_pa;
	u64 bar2_len;
	u64 fw_size;
	char guc_fw[64];
};

#define GCL_XE_IOCTL_INFO _IOR('X', 0x01, struct gcl_xe_info)

struct gcl_xe_dev {
	struct pci_dev *pdev;
	struct miscdevice misc;
	char dev_name[16];
	u32 slot;
	bool owns_slot;
	void __iomem *bar0;
	resource_size_t bar0_pa;
	resource_size_t bar0_len;
	void __iomem *bar2;
	resource_size_t bar2_pa;
	resource_size_t bar2_len;
	const char *guc_fw_name;
	size_t fw_size;
	bool fw_loaded;
};

static atomic_t g_xe_slots[GCL_XE_SLOT_COUNT];

static u32 gcl_xe_claim_slot(void)
{
	u32 s;

	for (s = 0; s < GCL_XE_SLOT_COUNT; s++) {
		if (atomic_cmpxchg(&g_xe_slots[s], 0, 1) == 0)
			return s;
	}
	return GCL_XE_SLOT_COUNT;
}

static void gcl_xe_release_slot(u32 slot)
{
	if (slot < GCL_XE_SLOT_COUNT)
		atomic_set(&g_xe_slots[slot], 0);
}

static const char *gcl_xe_select_guc_fw(u16 device_id)
{
	if (device_id >= 0xE202U && device_id <= 0xE223U)
		return "xe/bmg_guc_70.bin";
	if ((device_id >= 0xD270U && device_id <= 0xD29FU) ||
	    (device_id >= 0xE380U && device_id <= 0xE3FFU))
		return "xe/xe3p_guc_70.bin";
	if (device_id >= 0x0BD0U && device_id <= 0x0BDFU)
		return "xe/pvc_guc_70.bin";
	if (device_id >= 0x5690U && device_id <= 0x56CFU)
		return "xe/dg2_guc_70.bin";
	return "xe/bmg_guc_70.bin";
}

static int gcl_xe_open(struct inode *inode, struct file *filp)
{
	struct gcl_xe_dev *xdev = container_of(filp->private_data, struct gcl_xe_dev, misc);

	filp->private_data = xdev;
	return 0;
}

static int gcl_xe_release(struct inode *inode, struct file *filp)
{
	return 0;
}

static long gcl_xe_ioctl(struct file *filp, unsigned int cmd, unsigned long arg)
{
	struct gcl_xe_dev *xdev = filp->private_data;
	struct gcl_xe_info info;

	if (!xdev)
		return -ENODEV;

	if (cmd == GCL_XE_IOCTL_INFO) {
		memset(&info, 0, sizeof(info));
		info.magic = GCL_XE_INFO_MAGIC;
		info.vendor_id = xdev->pdev->vendor;
		info.device_id = xdev->pdev->device;
		info.pci_bdf = ((u32)xdev->pdev->bus->number << 8) | (u32)xdev->pdev->devfn;
		info.fw_loaded = xdev->fw_loaded ? 1U : 0U;
		info.bar0_pa = (u64)xdev->bar0_pa;
		info.bar0_len = (u64)xdev->bar0_len;
		info.bar2_pa = (u64)xdev->bar2_pa;
		info.bar2_len = (u64)xdev->bar2_len;
		info.fw_size = (u64)xdev->fw_size;
		strscpy(info.guc_fw, xdev->guc_fw_name, sizeof(info.guc_fw));
		if (copy_to_user((void __user *)arg, &info, sizeof(info)))
			return -EFAULT;
		return 0;
	}

	return -ENOTTY;
}

static const struct file_operations gcl_xe_fops = {
	.owner = THIS_MODULE,
	.open = gcl_xe_open,
	.release = gcl_xe_release,
	.unlocked_ioctl = gcl_xe_ioctl,
};

static int gcl_xe_probe(struct pci_dev *pdev, const struct pci_device_id *id)
{
	struct gcl_xe_dev *xdev;
	const struct firmware *fw = NULL;
	u32 slot;
	int rc;

	slot = gcl_xe_claim_slot();
	if (slot >= GCL_XE_SLOT_COUNT)
		return -ENOSPC;

	xdev = kzalloc(sizeof(*xdev), GFP_KERNEL);
	if (!xdev) {
		gcl_xe_release_slot(slot);
		return -ENOMEM;
	}

	xdev->pdev = pdev;
	xdev->slot = slot;
	xdev->owns_slot = true;
	xdev->guc_fw_name = gcl_xe_select_guc_fw(pdev->device);

	rc = pci_enable_device(pdev);
	if (rc)
		goto err_free;

	pci_set_master(pdev);

	rc = dma_set_mask_and_coherent(&pdev->dev, DMA_BIT_MASK(57));
	if (rc) {
		rc = dma_set_mask_and_coherent(&pdev->dev, DMA_BIT_MASK(48));
		if (rc) {
			rc = dma_set_mask_and_coherent(&pdev->dev, DMA_BIT_MASK(32));
			if (rc)
				goto err_disable;
		}
	}

	xdev->bar0_pa = pci_resource_start(pdev, 0);
	xdev->bar0_len = pci_resource_len(pdev, 0);
	if (xdev->bar0_len > 0) {
		xdev->bar0 = pci_ioremap_bar(pdev, 0);
		if (!xdev->bar0) {
			rc = -ENOMEM;
			goto err_disable;
		}
	}

	xdev->bar2_pa = pci_resource_start(pdev, 2);
	xdev->bar2_len = pci_resource_len(pdev, 2);
	if (xdev->bar2_len > 0)
		xdev->bar2 = pci_ioremap_wc_bar(pdev, 2);

	rc = request_firmware(&fw, xdev->guc_fw_name, &pdev->dev);
	if (rc == 0 && fw) {
		xdev->fw_loaded = true;
		xdev->fw_size = fw->size;
		release_firmware(fw);
	} else {
		dev_info(&pdev->dev,
			 "gcl_xe_kmd: GuC firmware '%s' not loaded in skeleton mode (rc=%d)\n",
			 xdev->guc_fw_name, rc);
	}

	snprintf(xdev->dev_name, sizeof(xdev->dev_name), "gcl_xe%u", slot);
	xdev->misc.minor = MISC_DYNAMIC_MINOR;
	xdev->misc.name = xdev->dev_name;
	xdev->misc.fops = &gcl_xe_fops;
	xdev->misc.mode = 0666;

	rc = misc_register(&xdev->misc);
	if (rc)
		goto err_unmap;

	pci_set_drvdata(pdev, xdev);
	dev_info(&pdev->dev,
		 "gcl_xe_kmd: bound %04x:%04x -> /dev/%s (BAR0=0x%llx len=0x%llx BAR2=0x%llx len=0x%llx fw=%s)\n",
		 pdev->vendor, pdev->device, xdev->dev_name,
		 (u64)xdev->bar0_pa, (u64)xdev->bar0_len,
		 (u64)xdev->bar2_pa, (u64)xdev->bar2_len,
		 xdev->guc_fw_name);
	return 0;

err_unmap:
	if (xdev->bar2)
		iounmap(xdev->bar2);
	if (xdev->bar0)
		iounmap(xdev->bar0);
err_disable:
	pci_disable_device(pdev);
err_free:
	gcl_xe_release_slot(slot);
	kfree(xdev);
	return rc;
}

static void gcl_xe_remove(struct pci_dev *pdev)
{
	struct gcl_xe_dev *xdev = pci_get_drvdata(pdev);

	if (!xdev)
		return;

	misc_deregister(&xdev->misc);
	if (xdev->bar2)
		iounmap(xdev->bar2);
	if (xdev->bar0)
		iounmap(xdev->bar0);
	pci_disable_device(pdev);
	if (xdev->owns_slot)
		gcl_xe_release_slot(xdev->slot);
	kfree(xdev);
}

static const struct pci_device_id gcl_xe_pci_ids[] = {
	/* Battlemage (Xe2) */
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0xE20B) },
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0xE20C) },
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0xE211) },
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0xE212) },
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0xE221) },
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0xE223) },
	/* Xe3P D270 / Server / Pro */
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0xD270) },
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0xD271) },
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0xE3C0) },
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0xE3D0) },
	/* Xe-HPC Max */
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0x0BD5) },
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0x0BD6) },
	/* Flex (ATS-M) */
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0x56C0) },
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0x56C1) },
	/* Alchemist (Xe-HPG) */
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0x56A0) },
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0x56A1) },
	{ PCI_DEVICE(PCI_VENDOR_ID_INTEL, 0x56B1) },
	{ 0, }
};
MODULE_DEVICE_TABLE(pci, gcl_xe_pci_ids);

static struct pci_driver gcl_xe_pci_driver = {
	.name = "gcl_xe_kmd",
	.id_table = gcl_xe_pci_ids,
	.probe = gcl_xe_probe,
	.remove = gcl_xe_remove,
};

module_pci_driver(gcl_xe_pci_driver);

MODULE_LICENSE("GPL");
MODULE_AUTHOR("GPU Compute Lab");
MODULE_DESCRIPTION("GCL6 Intel Xe2/Xe3P Linux KMD Skeleton (VEN_8086, GuC v70)");
MODULE_FIRMWARE("xe/bmg_guc_70.bin");
MODULE_FIRMWARE("xe/xe3p_guc_70.bin");
