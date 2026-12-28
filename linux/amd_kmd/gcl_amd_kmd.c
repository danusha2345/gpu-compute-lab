// SPDX-License-Identifier: GPL-2.0
/*
 * GCL6 AMD GFX Linux Kernel Mode Driver Skeleton (gcl_amd_kmd.ko)
 * Supports AMD RDNA3 (gfx1100/gfx1101), RDNA4 (gfx1201), and CDNA3 (gfx942:
 * MI300A / MI300X / MI325X) PCI devices (VEN_1002).
 */

#include <linux/atomic.h>
#include <linux/firmware.h>
#include <linux/fs.h>
#include <linux/io.h>
#include <linux/ioctl.h>
#include <linux/minmax.h>
#include <linux/miscdevice.h>
#include <linux/module.h>
#include <linux/pci.h>
#include <linux/slab.h>
#include <linux/uaccess.h>

#define GCL_AMD_SLOT_COUNT 10U
#define GCL_AMD_INFO_MAGIC 0x4743414DU
#define GCL_AMD_MAX_BAR_MAP 0x10000ULL

struct gcl_amd_info {
	u32 magic;
	u16 vendor_id;
	u16 device_id;
	u32 pci_bdf;
	u32 fw_loaded;
	u64 bar0_pa;
	u64 bar0_len;
	u64 bar2_pa;
	u64 bar2_len;
	u64 bar5_pa;
	u64 bar5_len;
	u64 fw_size;
	char arch_name[16];
	char family_name[16];
	char fw_name[64];
};

#define GCL_AMD_IOCTL_INFO _IOR('A', 0x01, struct gcl_amd_info)

struct gcl_amd_dev {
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
	void __iomem *bar5;
	resource_size_t bar5_pa;
	resource_size_t bar5_len;
	const char *arch_name;
	const char *family_name;
	const char *fw_name;
	size_t fw_size;
	bool fw_loaded;
};

static atomic_t g_amd_slots[GCL_AMD_SLOT_COUNT];

static u32 gcl_amd_claim_slot(void)
{
	u32 s;

	for (s = 0; s < GCL_AMD_SLOT_COUNT; s++) {
		if (atomic_cmpxchg(&g_amd_slots[s], 0, 1) == 0)
			return s;
	}
	return GCL_AMD_SLOT_COUNT;
}

static void gcl_amd_release_slot(u32 slot)
{
	if (slot < GCL_AMD_SLOT_COUNT)
		atomic_set(&g_amd_slots[slot], 0);
}

static void gcl_amd_classify_device(u16 device_id,
				    const char **arch_name,
				    const char **family_name,
				    const char **fw_name)
{
	switch (device_id) {
	case 0x744CU: /* Radeon RX 7900 XTX / XT */
	case 0x7448U: /* Radeon PRO W7900 */
		*arch_name = "gfx1100";
		*family_name = "RDNA3";
		*fw_name = "amdgpu/gc_11_0_0_mec.bin";
		break;
	case 0x747EU: /* Radeon RX 7800 XT / 7700 XT */
		*arch_name = "gfx1101";
		*family_name = "RDNA3";
		*fw_name = "amdgpu/gc_11_0_1_mec.bin";
		break;
	case 0x7550U: /* Radeon RX 9070 XT / 9070 */
	case 0x7551U: /* Radeon PRO R9700 / Navi 48 Pro */
		*arch_name = "gfx1201";
		*family_name = "RDNA4";
		*fw_name = "amdgpu/gc_12_0_1_mec.bin";
		break;
	case 0x74A0U: /* Instinct MI300A */
	case 0x74A1U: /* Instinct MI300X */
	case 0x74A5U: /* Instinct MI325X */
		*arch_name = "gfx942";
		*family_name = "CDNA3";
		*fw_name = "amdgpu/gc_9_4_3_mec.bin";
		break;
	default:
		*arch_name = "gfx_unknown";
		*family_name = "AMD_GFX";
		*fw_name = "amdgpu/gc_11_0_0_mec.bin";
		break;
	}
}

static int gcl_amd_open(struct inode *inode, struct file *filp)
{
	struct gcl_amd_dev *adev = container_of(filp->private_data, struct gcl_amd_dev, misc);

	filp->private_data = adev;
	return 0;
}

static int gcl_amd_release(struct inode *inode, struct file *filp)
{
	return 0;
}

static long gcl_amd_ioctl(struct file *filp, unsigned int cmd, unsigned long arg)
{
	struct gcl_amd_dev *adev = filp->private_data;
	struct gcl_amd_info info;

	if (!adev)
		return -ENODEV;

	if (cmd == GCL_AMD_IOCTL_INFO) {
		memset(&info, 0, sizeof(info));
		info.magic = GCL_AMD_INFO_MAGIC;
		info.vendor_id = adev->pdev->vendor;
		info.device_id = adev->pdev->device;
		info.pci_bdf = ((u32)adev->pdev->bus->number << 8) | (u32)adev->pdev->devfn;
		info.fw_loaded = adev->fw_loaded ? 1U : 0U;
		info.bar0_pa = (u64)adev->bar0_pa;
		info.bar0_len = (u64)adev->bar0_len;
		info.bar2_pa = (u64)adev->bar2_pa;
		info.bar2_len = (u64)adev->bar2_len;
		info.bar5_pa = (u64)adev->bar5_pa;
		info.bar5_len = (u64)adev->bar5_len;
		info.fw_size = (u64)adev->fw_size;
		strscpy(info.arch_name, adev->arch_name, sizeof(info.arch_name));
		strscpy(info.family_name, adev->family_name, sizeof(info.family_name));
		strscpy(info.fw_name, adev->fw_name, sizeof(info.fw_name));
		if (copy_to_user((void __user *)arg, &info, sizeof(info)))
			return -EFAULT;
		return 0;
	}

	return -ENOTTY;
}

static const struct file_operations gcl_amd_fops = {
	.owner = THIS_MODULE,
	.open = gcl_amd_open,
	.release = gcl_amd_release,
	.unlocked_ioctl = gcl_amd_ioctl,
};

static int gcl_amd_probe(struct pci_dev *pdev, const struct pci_device_id *id)
{
	struct gcl_amd_dev *adev;
	const struct firmware *fw = NULL;
	u32 slot;
	int rc;

	slot = gcl_amd_claim_slot();
	if (slot >= GCL_AMD_SLOT_COUNT)
		return -ENOSPC;

	adev = kzalloc(sizeof(*adev), GFP_KERNEL);
	if (!adev) {
		gcl_amd_release_slot(slot);
		return -ENOMEM;
	}

	adev->pdev = pdev;
	adev->slot = slot;
	adev->owns_slot = true;
	gcl_amd_classify_device(pdev->device, &adev->arch_name, &adev->family_name, &adev->fw_name);

	rc = pci_enable_device(pdev);
	if (rc)
		goto err_free;

	pci_set_master(pdev);

	rc = dma_set_mask_and_coherent(&pdev->dev, DMA_BIT_MASK(48));
	if (rc) {
		rc = dma_set_mask_and_coherent(&pdev->dev, DMA_BIT_MASK(44));
		if (rc) {
			rc = dma_set_mask_and_coherent(&pdev->dev, DMA_BIT_MASK(32));
			if (rc)
				goto err_disable;
		}
	}

	/* BAR0: VRAM aperture (map small probe window to stay safe with large ReBAR) */
	adev->bar0_pa = pci_resource_start(pdev, 0);
	adev->bar0_len = pci_resource_len(pdev, 0);
	if (adev->bar0_len > 0) {
		resource_size_t map_len = min_t(resource_size_t, adev->bar0_len, GCL_AMD_MAX_BAR_MAP);

		adev->bar0 = ioremap_wc(adev->bar0_pa, map_len);
	}

	/* BAR2: Doorbell aperture */
	adev->bar2_pa = pci_resource_start(pdev, 2);
	adev->bar2_len = pci_resource_len(pdev, 2);
	if (adev->bar2_len > 0) {
		resource_size_t map_len = min_t(resource_size_t, adev->bar2_len, GCL_AMD_MAX_BAR_MAP);

		adev->bar2 = ioremap_wc(adev->bar2_pa, map_len);
	}

	/* BAR5: MMIO register aperture */
	adev->bar5_pa = pci_resource_start(pdev, 5);
	adev->bar5_len = pci_resource_len(pdev, 5);
	if (adev->bar5_len > 0) {
		resource_size_t map_len = min_t(resource_size_t, adev->bar5_len, GCL_AMD_MAX_BAR_MAP);

		adev->bar5 = ioremap(adev->bar5_pa, map_len);
		if (!adev->bar5) {
			rc = -ENOMEM;
			goto err_unmap;
		}
	}

	rc = request_firmware(&fw, adev->fw_name, &pdev->dev);
	if (rc == 0 && fw) {
		adev->fw_loaded = true;
		adev->fw_size = fw->size;
		release_firmware(fw);
	} else {
		dev_info(&pdev->dev,
			 "gcl_amd_kmd: MEC firmware '%s' not loaded in skeleton mode (rc=%d)\n",
			 adev->fw_name, rc);
	}

	snprintf(adev->dev_name, sizeof(adev->dev_name), "gcl_amd%u", slot);
	adev->misc.minor = MISC_DYNAMIC_MINOR;
	adev->misc.name = adev->dev_name;
	adev->misc.fops = &gcl_amd_fops;
	adev->misc.mode = 0666;

	rc = misc_register(&adev->misc);
	if (rc)
		goto err_unmap;

	pci_set_drvdata(pdev, adev);
	dev_info(&pdev->dev,
		 "gcl_amd_kmd: bound %04x:%04x (%s/%s) -> /dev/%s (BAR0=0x%llx len=0x%llx BAR2=0x%llx len=0x%llx BAR5=0x%llx len=0x%llx)\n",
		 pdev->vendor, pdev->device, adev->family_name, adev->arch_name, adev->dev_name,
		 (u64)adev->bar0_pa, (u64)adev->bar0_len,
		 (u64)adev->bar2_pa, (u64)adev->bar2_len,
		 (u64)adev->bar5_pa, (u64)adev->bar5_len);
	return 0;

err_unmap:
	if (adev->bar5)
		iounmap(adev->bar5);
	if (adev->bar2)
		iounmap(adev->bar2);
	if (adev->bar0)
		iounmap(adev->bar0);
err_disable:
	pci_disable_device(pdev);
err_free:
	gcl_amd_release_slot(slot);
	kfree(adev);
	return rc;
}

static void gcl_amd_remove(struct pci_dev *pdev)
{
	struct gcl_amd_dev *adev = pci_get_drvdata(pdev);

	if (!adev)
		return;

	misc_deregister(&adev->misc);
	if (adev->bar5)
		iounmap(adev->bar5);
	if (adev->bar2)
		iounmap(adev->bar2);
	if (adev->bar0)
		iounmap(adev->bar0);
	pci_disable_device(pdev);
	if (adev->owns_slot)
		gcl_amd_release_slot(adev->slot);
	kfree(adev);
}

static const struct pci_device_id gcl_amd_pci_ids[] = {
	/* RDNA3 (gfx1100 / gfx1101) */
	{ PCI_DEVICE(PCI_VENDOR_ID_ATI, 0x744C) },
	{ PCI_DEVICE(PCI_VENDOR_ID_ATI, 0x7448) },
	{ PCI_DEVICE(PCI_VENDOR_ID_ATI, 0x747E) },
	/* RDNA4 (gfx1201) */
	{ PCI_DEVICE(PCI_VENDOR_ID_ATI, 0x7550) },
	{ PCI_DEVICE(PCI_VENDOR_ID_ATI, 0x7551) },
	/* CDNA3 (gfx942: MI300A / MI300X / MI325X) */
	{ PCI_DEVICE(PCI_VENDOR_ID_ATI, 0x74A0) },
	{ PCI_DEVICE(PCI_VENDOR_ID_ATI, 0x74A1) },
	{ PCI_DEVICE(PCI_VENDOR_ID_ATI, 0x74A5) },
	{ 0, }
};
MODULE_DEVICE_TABLE(pci, gcl_amd_pci_ids);

static struct pci_driver gcl_amd_pci_driver = {
	.name = "gcl_amd_kmd",
	.id_table = gcl_amd_pci_ids,
	.probe = gcl_amd_probe,
	.remove = gcl_amd_remove,
};

module_pci_driver(gcl_amd_pci_driver);

MODULE_LICENSE("GPL");
MODULE_AUTHOR("GPU Compute Lab");
MODULE_DESCRIPTION("GCL6 AMD RDNA3/RDNA4/CDNA3 Linux KMD Skeleton (VEN_1002)");
MODULE_FIRMWARE("amdgpu/gc_11_0_0_mec.bin");
MODULE_FIRMWARE("amdgpu/gc_11_0_1_mec.bin");
MODULE_FIRMWARE("amdgpu/gc_12_0_1_mec.bin");
MODULE_FIRMWARE("amdgpu/gc_9_4_3_mec.bin");
