/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef GCL_DIRECT_H
#define GCL_DIRECT_H
#include <linux/pci.h>
#include <nvif/parent.h>
#include <nvif/client.h>
#include <nvif/device.h>
#include <nvif/mmu.h>
#include <nvif/mem.h>
#include <nvif/vmm.h>

struct gcl_gpu {
	struct pci_dev *pci;
	struct nvkm_device *hw;
	struct nvif_parent parent;
	struct nvif_client cli;
	struct nvif_device dev;
	struct nvif_mmu mmu;
	struct nvif_vmm vmm;
	bool master, ready, published;
};

struct gcl_mem {
	struct nvif_mem mem;
	struct nvif_vma va;
	dma_addr_t *pages, dma;
	void *cpu;
	u64 len;
};

int gcl_map(struct gcl_gpu *, struct gcl_mem *, bool, bool);
int gcl_import(struct gcl_gpu *, struct gcl_mem *, dma_addr_t, bool);
int gcl_alloc(struct gcl_gpu *, struct gcl_mem *, u64);
void gcl_free(struct gcl_gpu *, struct gcl_mem *);
int gcl_submit(struct gcl_gpu *, const u32 *, u32, void __iomem *, u32);
int gcl_test(struct gcl_gpu *, struct gcl_gpu *, bool);
u64 gcl_direct_leaf(const dma_addr_t *, u64);
extern u64 gcl_rs_leaf(u64 addr, u64 flags);
u64 gcl_direct_vram(u64);
extern u64 gcl_rs_fifo(u64, u32);
extern int gcl_rs_batch(u64 src, u64 dst, u64 sem, u32 len, u32 tag, u32 *out);
extern u32 gcl_rs_pattern(u32 tag, u32 index);
#endif
