// SPDX-License-Identifier: GPL-2.0-only
#include <linux/dma-mapping.h>
#include <linux/sizes.h>
#include <nvif/if000a.h>
#include <nvif/if900d.h>
#include "direct.h"

/* Arm only the exact DMA vector being imported by this thread. NVKM owns
 * its internal mappings, hierarchy, invalidation and GSP root registration. */
static DEFINE_MUTEX(import_lock);
static DEFINE_SPINLOCK(leaf_lock);
static struct {
	struct task_struct *task;
	const dma_addr_t *next;
	u64 vram;
	size_t left;
	bool failed;
} cursor;

u64 gcl_direct_leaf(const dma_addr_t *page, u64 flags)
{
	unsigned long irq;
	u64 raw = (*page >> 4) | flags;

	spin_lock_irqsave(&leaf_lock, irq);
	if (cursor.task == current && cursor.left && page == cursor.next) {
		raw = gcl_rs_leaf(*page, flags);
		if (!raw)
			cursor.failed = true;
		cursor.next++;
		cursor.left--;
	}
	spin_unlock_irqrestore(&leaf_lock, irq);
	return raw;
}

/* One contiguous region allocated by the VRAM manager. The address and
 * the complete incoming format must match, even across a PT boundary. */
u64 gcl_direct_vram(u64 raw)
{
	unsigned long irq;
	const u64 kind = 0x0600000000000001ULL;

	spin_lock_irqsave(&leaf_lock, irq);
	if (cursor.task == current && !cursor.next && cursor.left &&
	    raw == (kind | (cursor.vram >> 4))) {
		raw = gcl_rs_leaf(cursor.vram, kind);
		if (!raw)
			cursor.failed = true;
		cursor.vram += PAGE_SIZE;
		cursor.left--;
	}
	spin_unlock_irqrestore(&leaf_lock, irq);
	return raw;
}

int gcl_map(struct gcl_gpu *g, struct gcl_mem *m, bool sys, bool ro)
{
	struct gf100_vmm_map_v0 attr = { .vol = sys, .kind = 6, .ro = ro };
	unsigned long irq;
	int ret;

	if (!m->len || m->len != m->mem.size || m->mem.page != PAGE_SHIFT)
		return -EINVAL;
	ret = nvif_vmm_get(&g->vmm, LAZY, false, PAGE_SHIFT, 0, m->len, &m->va);
	if (ret)
		return ret;
	if (!m->va.addr || !PAGE_ALIGNED(m->va.addr) || m->va.size != m->len ||
	    m->va.addr > BIT_ULL(40) - m->len)
		return -ERANGE;
	if (!sys && (!PAGE_ALIGNED(m->mem.addr) || m->mem.addr > BIT_ULL(37) - m->len))
		return -ERANGE;
	mutex_lock(&import_lock);
	spin_lock_irqsave(&leaf_lock, irq);
	cursor.task = current;
	cursor.next = m->pages;
	cursor.vram = m->mem.addr;
	cursor.left = m->len >> PAGE_SHIFT;
	cursor.failed = false;
	spin_unlock_irqrestore(&leaf_lock, irq);
	ret = nvif_vmm_map(&g->vmm, m->va.addr, m->len, &attr, sizeof(attr), &m->mem, 0);
	spin_lock_irqsave(&leaf_lock, irq);
	if (!ret && (cursor.failed || cursor.left))
		ret = -EILSEQ;
	memset(&cursor, 0, sizeof(cursor));
	spin_unlock_irqrestore(&leaf_lock, irq);
	mutex_unlock(&import_lock);
	dev_info(&g->pci->dev, "GCL MAP va=%llx bytes=%llu sys=%d ro=%d rust_leaves=%llu rc=%d\n",
		 m->va.addr, m->len, sys, ro, !ret ? m->len >> PAGE_SHIFT : 0, ret);
	return ret;
}

int gcl_import(struct gcl_gpu *g, struct gcl_mem *m, dma_addr_t start, bool ro)
{
	struct nvif_mem_ram_v0 arg = {};
	u32 i, n = m->len >> PAGE_SHIFT;
	int ret;

	if (!n || m->len > SZ_8M || !PAGE_ALIGNED(start) || !PAGE_ALIGNED(m->len) ||
	    start > BIT_ULL(47) - m->len)
		return -ERANGE;
	m->pages = kvcalloc(n, sizeof(*m->pages), GFP_KERNEL);
	if (!m->pages)
		return -ENOMEM;
	for (i = 0; i < n; i++)
		m->pages[i] = start + i * PAGE_SIZE;
	arg.dma = m->pages;
	ret = nvif_mem_ctor(&g->mmu, "gclDMA", g->mmu.mem, NVIF_MEM_HOST | NVIF_MEM_COHERENT,
			    PAGE_SHIFT, m->len, &arg, sizeof(arg), &m->mem);
	return ret ?: gcl_map(g, m, true, ro);
}

void gcl_free(struct gcl_gpu *g, struct gcl_mem *m)
{
	if (m->va.size)
		nvif_vmm_put(&g->vmm, &m->va);
	if (m->cpu)
		m->mem.object.map.ptr = NULL; /* GCL owns the coherent allocation. */
	nvif_mem_dtor(&m->mem);
	if (m->cpu)
		dma_free_coherent(&g->pci->dev, m->len, m->cpu, m->dma);
	kvfree(m->pages);
	memset(m, 0, sizeof(*m));
}

int gcl_alloc(struct gcl_gpu *g, struct gcl_mem *m, u64 len)
{
	int ret;

	if (!len || len > 64 * PAGE_SIZE || !PAGE_ALIGNED(len))
		return -EINVAL;
	m->len = len;
	m->cpu = dma_alloc_coherent(&g->pci->dev, len, &m->dma, GFP_KERNEL);
	if (!m->cpu)
		return -ENOMEM;
	ret = gcl_import(g, m, m->dma, false);
	if (ret)
		gcl_free(g, m);
	else
		m->mem.object.map.ptr = (void __iomem *)m->cpu;
	return ret;
}
