// SPDX-License-Identifier: GPL-2.0-only
/* Ephemeral GA102 PCI owner. One initiator, optionally one explicit peer. */
#include <crypto/sha2.h>
#include <linux/module.h>
#include <linux/io.h>
#include <linux/sizes.h>
#include <linux/hex.h>
#include <linux/debugfs.h>
#include <linux/vgaarb.h>
#include <linux/iommu.h>
#include <linux/firmware.h>
#include <core/pci.h>
#include <core/falcon.h>
#include <subdev/gsp.h>
#include <nvif/class.h>
#include <nvif/log.h>
NVIF_LOGS_DECLARE(gsp_logs);
#include <nvif/driver.h>
#include "direct.h"

static char *bdf, *peer_bdf, *mode;
static bool bar1_slide;
module_param(bdf, charp, 0400);
module_param(peer_bdf, charp, 0400);
module_param(mode, charp, 0400);
module_param(bar1_slide, bool, 0400);
struct dentry *nouveau_debugfs_root; /* NVKM expects its own directory. */
static DEFINE_MUTEX(pair_lock);
static struct gcl_gpu *initiator, *provider;
static enum { BOOT, MMU, COPY, PEER, BENCH } level;
static bool accepting;
static const char cfg[] = "NvGspRm=1,NvGspFw=0";
static void __printf(2, 3) quiet(struct nvif_object *obj, const char *fmt, ...) {}
static void __printf(2, 3) report(struct nvif_object *obj, const char *fmt, ...)
{
	struct va_format vaf;
	va_list args;

	va_start(args, fmt);
	vaf.fmt = fmt;
	vaf.va = &args;
	pr_err("GCL nvif %pV", &vaf);
	va_end(args);
}
static const struct nvif_parent_func log_ops = { .debugf = quiet, .errorf = report };

static bool pinned(const struct firmware *fw, const char *hex)
{
	u8 digest[SHA256_DIGEST_SIZE], expected[SHA256_DIGEST_SIZE];
	if (!fw || !fw->data || !fw->size || hex2bin(expected, hex, sizeof(expected)))
		return false;
	sha256(fw->data, fw->size, digest);
	return !memcmp(digest, expected, sizeof(expected));
}

static bool firmware_ok(struct nvkm_gsp *s)
{
	return s && s->rm &&
	    pinned(s->fws.rm, "e30231ec0d317021770e16c81ae2c0553f728d0344248827582f78132c9447d4") &&
	    pinned(s->fws.bl, "076d2a0675131ad8a8de215c611ce4271289adcc03e2cf39995f9b29079e2136") &&
	    pinned(s->fws.booter.load, "3ab46bf4c70d72e8fc89d98e6bdc9b83a61954a586629d26b8b5653a620237e0") &&
	    pinned(s->fws.booter.unload, "09240c83595856a0fe70d2ab3ec7325455cd8adfc48ec7b47f6fced1e5431beb");
}

static ssize_t gcl_result_show(struct device *d, struct device_attribute *a, char *buf)
{
	struct gcl_gpu *g = dev_get_drvdata(d);

	if (!g || !g->ready || !g->hw->gsp->running)
		return -EIO;
	return sysfs_emit(buf, "mode=%s gsp=1 mmu=%d copy=%d peer=%d\n", mode,
			  level >= MMU, level >= COPY, level >= PEER);
}
static DEVICE_ATTR_RO(gcl_result);

static void close_gpu(struct gcl_gpu *g)
{
	struct pci_dev *p = g->pci;

	if (g->published)
		device_remove_file(&p->dev, &dev_attr_gcl_result);
	if (g->bar0 && g->bar1.active)
		gcl_bar1_linux_restore(g->bar0, &g->bar1);
	if (g->bar1_probe) {
		iounmap(g->bar1_probe);
		g->bar1_probe = NULL;
	}
	if (g->bar0) {
		pci_iounmap(p, g->bar0);
		g->bar0 = NULL;
	}
	nvif_vmm_dtor(&g->vmm);
	nvif_mmu_dtor(&g->mmu);
	nvif_device_dtor(&g->dev);
	nvif_client_dtor(&g->cli);
	if (g->hw && g->hw->gsp)
		dev_info(&p->dev, "GCL shutdown gsp_running=%d\n", g->hw->gsp->running);
	/* BAR teardown performs its own final bus transactions. The NVKM PCI
	 * destructor disables the device only after all BAR mappings are gone. */
	nvkm_device_del(&g->hw);
	if (g->master) {
		pci_clear_master(p);
		pci_wait_for_pending_transaction(p);
	}
	pci_set_drvdata(p, NULL);
	kfree(g);
}

static int open_gpu(struct gcl_gpu *g)
{
	struct pci_dev *p = g->pci;
	struct nvkm_gsp *s;
	int ret;

	ret = nvkm_device_pci_new(p, cfg, "info", &g->hw);
	if (ret)
		return ret;
	s = g->hw->gsp;
	if (g->hw->chipset != 0x172 || !firmware_ok(s))
		return -EKEYREJECTED;
	dev_info(&p->dev, "GCL GA102 pinned=4 firmware=535.113.01\n");
	pci_set_master(p);
	g->master = true;
	nvif_parent_ctor(&log_ops, &g->parent);
	g->cli.object.parent = &g->parent;
	ret = nvif_driver_init(NULL, cfg, "info", "gcl", g->hw->handle, &g->cli);
	if (ret)
		return ret;
	ret = nvif_device_ctor(&g->cli, "gclDevice", &g->dev);
	if (ret)
		return ret;
	if (!s->running || !nvkm_falcon_riscv_active(&s->falcon) ||
	    !g->dev.info.ram_size)
		return -EPROTO;
	dev_info(&p->dev, "GCL gsp_running=1 riscv=1 init_done=1 ram=%llu\n", g->dev.info.ram_size);
	if (level == BOOT)
		return 0;
	if (bar1_slide && g->dev.info.ram_size > (SZ_512M + SZ_256M)) {
		u32 boot0;

		g->bar0 = pci_iomap_range(p, 0, 0, SZ_16M);
		g->bar1_probe = ioremap(pci_resource_start(p, 1), PAGE_SIZE);
		if (!g->bar0 || !g->bar1_probe)
			return -ENOMEM;
		boot0 = readl(g->bar0);
		ret = gcl_bar1_linux_setup(g->bar0, g->bar1_probe,
					   pci_resource_len(p, 1), boot0,
					   g->dev.info.ram_size, SZ_512M,
					   g->dev.info.ram_size - SZ_256M,
					   &g->bar1);
		if (ret) {
			dev_err(&p->dev, "GCL BAR1 setup failed diag=%llx rc=%d\n",
				g->bar1.diag, ret);
			return ret;
		}
		g->bar1.bar1_phys = pci_resource_start(p, 1);
		dev_info(&p->dev, "GCL BAR1 active=1 base=%llx bytes=%llu diag=%llx\n",
			 g->bar1.mapped_base_pa, g->bar1.mapped_bytes, g->bar1.diag);
	}
	ret = nvif_mmu_ctor(&g->dev.object, "gclMMU", NVIF_CLASS_MMU_GF100, &g->mmu);
	if (ret)
		return ret;
	ret = nvif_vmm_ctor(&g->mmu, "gclVMM", NVIF_CLASS_VMM_GP100,
			    UNMANAGED, PAGE_SIZE, 0, NULL, 0, &g->vmm);
	if (ret)
		return ret;
	dev_info(&p->dev, "GCL MMU bits=%u start=%llx limit=%llx\n",
		 g->mmu.dmabits, g->vmm.start, g->vmm.limit);
	if (level >= COPY) {
		ret = nvif_user_ctor(&g->dev, "gclDoorbell");
		if (ret || !g->dev.user.object.map.ptr)
			return ret ?: -ENODEV;
	}
	return gcl_test(g, NULL, level >= COPY);
}

static int probe(struct pci_dev *p, const struct pci_device_id *id)
{
	struct gcl_gpu **slot, *g;
	struct iommu_domain *dom;
	int ret;

	if (!strcmp(pci_name(p), bdf))
		slot = &initiator;
	else if (peer_bdf && !strcmp(pci_name(p), peer_bdf))
		slot = &provider;
	else
		return -ENODEV;
	dom = iommu_get_domain_for_dev(&p->dev);
	if (!dom || !(dom->type & __IOMMU_DOMAIN_DMA_API) || !vga_default_device() ||
	    p == vga_default_device() || p->is_virtfn || PCI_FUNC(p->devfn) ||
	    (pci_resource_flags(p, PCI_ROM_RESOURCE) & IORESOURCE_ROM_SHADOW) ||
	    pci_resource_len(p, 0) < SZ_16M || !pci_resource_len(p, 1) || !pci_resource_len(p, 3))
		return -ENODEV;
	mutex_lock(&pair_lock);
	ret = -ENODEV;
	if (!accepting || *slot)
		goto out;
	g = kzalloc(sizeof(*g), GFP_KERNEL);
	if (!g) {
		ret = -ENOMEM;
		goto out;
	}
	g->pci = p;
	mutex_init(&g->bar1.lock);
	pci_set_drvdata(p, g);
	ret = open_gpu(g);
	if (ret) {
		dev_err(&p->dev, "GCL open mode=%s rc=%d\n", mode, ret);
		close_gpu(g);
	} else {
		*slot = g;
	}
out:
	mutex_unlock(&pair_lock);
	return ret;
}

static void detach(struct pci_dev *p)
{
	struct gcl_gpu *g = pci_get_drvdata(p);

	mutex_lock(&pair_lock);
	if (initiator == g)
		initiator = NULL;
	if (provider == g)
		provider = NULL;
	close_gpu(g);
	mutex_unlock(&pair_lock);
}

static const struct pci_device_id ids[] = { { PCI_DEVICE(0x10de, 0x2204) }, {} };
static struct pci_driver owner = {
	.name = "gcl_direct", .id_table = ids, .probe = probe, .remove = detach,
	.driver = { .probe_type = PROBE_FORCE_SYNCHRONOUS },
};

static int publish(struct gcl_gpu *g)
{
	int ret;

	g->ready = true;
	ret = device_create_file(&g->pci->dev, &dev_attr_gcl_result);
	g->published = !ret;
	return ret;
}

static void stop(void)
{
	pci_unregister_driver(&owner);
	nvif_log_shutdown(&gsp_logs);
	debugfs_remove_recursive(nouveau_debugfs_root);
}

static int __init start(void)
{
	int ret;

	if (!mode || !bdf)
		return -EINVAL;
	if (!strcmp(mode, "boot"))
		level = BOOT;
	else if (!strcmp(mode, "mmu"))
		level = MMU;
	else if (!strcmp(mode, "copy"))
		level = COPY;
	else if (!strcmp(mode, "peer"))
		level = PEER;
	else if (!strcmp(mode, "bench"))
		level = BENCH;
	else
		return -EINVAL;
	if ((level >= PEER) != !!peer_bdf || (peer_bdf && !strcmp(bdf, peer_bdf)))
		return -EINVAL;
	nouveau_debugfs_root = debugfs_create_dir("gcl_direct", NULL);
	accepting = true;
	ret = pci_register_driver(&owner);
	if (ret) {
		debugfs_remove_recursive(nouveau_debugfs_root);
		return ret;
	}
	mutex_lock(&pair_lock);
	accepting = false;
	if (!initiator || (peer_bdf && !provider))
		ret = -ENODEV;
	if (!ret && provider)
		ret = level == BENCH ? gcl_bench(initiator, provider) :
				       gcl_test(initiator, provider, true);
	if (!ret)
		ret = publish(initiator);
	if (!ret && provider)
		ret = publish(provider);
	mutex_unlock(&pair_lock);
	if (ret) {
		pr_err("GCL direct mode=%s rc=%d\n", mode, ret);
		stop();
	}
	return ret;
}
module_init(start);
module_exit(stop);
MODULE_LICENSE("GPL");
MODULE_DESCRIPTION("GCL GA102 direct laboratory PCI driver with Linux NVKM");
