// SPDX-License-Identifier: GPL-2.0-only
/* Two VRAM objects with guard pages. CPU access is limited to generating
 * the test inputs and reading the result. There is no bounce-copy path. */
#include <linux/dma-mapping.h>
#include <linux/pci-p2pdma.h>
#include <linux/random.h>
#include <linux/sizes.h>
#include <nvif/if900b.h>
#include "direct.h"

#define PAYLOAD (32 * PAGE_SIZE)
#define SPAN (PAYLOAD + 2 * PAGE_SIZE)
#define MAX_WORDS (17 * 33)

int gcl_peer_bar1_map(struct gcl_gpu *peer, u64 vram_pa, u64 len,
		      phys_addr_t *bar1_addr)
{
	int ret;

	if (!peer || !peer->bar0 || !bar1_addr)
		return -EINVAL;
	ret = gcl_bar1_linux_slide(peer->bar0, &peer->bar1, vram_pa, len);
	if (ret)
		return ret;
	mutex_lock(&peer->bar1.lock);
	if (!peer->bar1.active || vram_pa < peer->bar1.mapped_base_pa ||
	    (vram_pa - peer->bar1.mapped_base_pa) + len > peer->bar1.mapped_bytes) {
		mutex_unlock(&peer->bar1.lock);
		return -ERANGE;
	}
	*bar1_addr = peer->bar1.bar1_phys + (vram_pa - peer->bar1.mapped_base_pa);
	mutex_unlock(&peer->bar1.lock);
	return 0;
}

int gcl_window_open(struct gcl_gpu *g, struct window *w, bool local, u64 span)
{
	struct gf100_mem_v0 args = { .contig = 1 };
	struct gf100_mem_map_v0 map = { .kind = 6 };
	struct gcl_mem *m = &w->buf;
	u64 len, base = pci_resource_start(g->pci, 1);
	int ret;

	if (span < 3 * PAGE_SIZE || span > SZ_8M + 2 * PAGE_SIZE || !PAGE_ALIGNED(span))
		return -EINVAL;
	m->len = span;
	ret = nvif_mem_ctor(&g->mmu, "gclVram", g->mmu.mem,
			    NVIF_MEM_VRAM | NVIF_MEM_COHERENT | NVIF_MEM_MAPPABLE,
			    PAGE_SHIFT, span, &args, sizeof(args), &m->mem);
	if (ret)
		return ret;
	if (!(m->mem.type & NVIF_MEM_VRAM) || m->mem.size != span)
		return -EINVAL;
	if (g->bar1.active) {
		phys_addr_t bar_addr = 0;

		ret = gcl_peer_bar1_map(g, m->mem.addr, span, &bar_addr);
		if (ret)
			return ret;
		w->bar = bar_addr;
		w->mapped = false;
	} else {
		ret = nvif_object_map_handle(&m->mem.object, &map, sizeof(map), &w->bar, &len);
		if (ret < 0)
			return ret;
		w->mapped = true;
		if (ret != 1 || len != span || !PAGE_ALIGNED(w->bar) || w->bar < base ||
		    pci_resource_len(g->pci, 1) < span || w->bar - base > pci_resource_len(g->pci, 1) - span)
			return -ERANGE;
	}
	w->io = ioremap(w->bar, span);
	if (!w->io)
		return -ENOMEM;
	return local ? gcl_map(g, m, false, false) : 0;
}

void gcl_window_close(struct gcl_gpu *g, struct window *w)
{
	if (w->io)
		iounmap(w->io);
	if (w->mapped)
		nvif_object_unmap_handle(&w->buf.mem.object);
	gcl_free(g, &w->buf);
}

static int verify(struct window *w, u8 *expected, u8 *actual, const char *role)
{
	memcpy_fromio(actual, w->io, SPAN);
	if (memcmp(actual, expected, SPAN)) {
		size_t i = 0;
		while (i < SPAN && actual[i] == expected[i])
			i++;
		pr_err("GCL verification role=%s mismatch at %zu\n", role, i);
		return -EILSEQ;
	}
	return 0;
}

static int exercise(struct gcl_gpu *g, struct gcl_gpu *peer,
		    struct window *a, struct window *b, struct gcl_mem *sem,
		    u8 *scratch, u32 *packet, bool pull, u32 offset, u32 len)
{
	struct window *src = pull ? b : a, *dst = pull ? a : b;
	struct gcl_mem remote = {};
	struct device *d = &g->pci->dev;
	u8 *in = scratch, *out = in + SPAN, *actual = out + SPAN;
	u32 tag = get_random_u32() | 1;
	u64 av = a->buf.va.addr + PAGE_SIZE, bv = b->buf.va.addr + PAGE_SIZE;
	enum dma_data_direction dir = pull ? DMA_TO_DEVICE : DMA_FROM_DEVICE;
	dma_addr_t dma = DMA_MAPPING_ERROR;
	int ret, i, words;
	bool mapped = false;

	if (!len || len > PAYLOAD || offset > PAYLOAD - len)
		return -EINVAL;
	for (i = 0; i < SPAN / 4; i++) {
		((u32 *)in)[i] = gcl_rs_pattern(tag, i);
		((u32 *)out)[i] = ~((u32 *)in)[i];
	}
	memcpy_toio(src->io, in, SPAN);
	memcpy_toio(dst->io, out, SPAN);
	writel(0, sem->mem.object.map.ptr);
	wmb();
	ret = verify(src, in, actual, "pre-src") ?: verify(dst, out, actual, "pre-dst");
	if (ret)
		return ret;
	if (peer) {
		phys_addr_t peer_bar = b->bar + PAGE_SIZE;

		/* Only the requested interior BAR1 pages of the provider.
		 * Never publish a host address or identity-map a PCI BAR. */
		remote.len = PAGE_ALIGN(offset + len);
		if (peer->bar1.active) {
			ret = gcl_peer_bar1_map(peer, b->buf.mem.addr + PAGE_SIZE,
						remote.len, &peer_bar);
			if (ret)
				return ret;
		}
		dma = dma_map_resource(d, peer_bar, remote.len, dir, 0);
		if (dma_mapping_error(d, dma))
			return -EIO;
		ret = gcl_import(g, &remote, dma, pull);
		if (ret)
			goto revoke;
		mapped = true;
		bv = remote.va.addr;
	}
	words = gcl_rs_batch((pull ? bv : av) + offset, (pull ? av : bv) + offset,
			    sem->va.addr, len, tag, packet);
	ret = words < 0 ? words : gcl_submit(g, packet, words, sem->mem.object.map.ptr, tag);
revoke:
	if (peer) {
		size_t len_dma = remote.len;
		if (mapped) {
			int rc = nvif_vmm_unmap(&g->vmm, remote.va.addr);
			/* The reservation remains, but must have no backing now. */
			if (!rc && nvif_vmm_unmap(&g->vmm, remote.va.addr) != -EINVAL)
				rc = -EIO;
			if (!ret)
				ret = rc;
		}
		gcl_free(g, &remote);
		dma_unmap_resource(d, dma, len_dma, dir, 0);
	}
	if (ret)
		return ret;
	/* CPU oracle, allocated separately from every GPU-visible mapping. */
	for (i = PAGE_SIZE + offset; i < PAGE_SIZE + offset + len; i++)
		out[i] = in[i];
	ret = verify(src, in, actual, "post-src") ?: verify(dst, out, actual, "post-dst");
	dev_info(d, "GCL %s provider=%s bytes=%u offset=%u tag=%08x checked=%lu host_fallback=0 revoked=%d rc=%d\n",
		 peer ? (pull ? "PULL" : "PUSH") : "LOCAL",
		 pci_name(peer ? peer->pci : g->pci), len, offset, tag, 2 * SPAN, !!peer, ret);
	return ret;
}

int gcl_test(struct gcl_gpu *g, struct gcl_gpu *peer, bool copy)
{
	struct gcl_gpu *other = peer ?: g;
	struct gcl_mem sem = {};
	struct window a = {}, b = {};
	struct device *d = &g->pci->dev;
	static const struct { u32 off, len; } spans[] = {
		{0, 4096}, {4095, 1}, {1, 3}, {1, 4095}, {3, 4097},
		{0, 65536}, {7, 131065}, {0, 131072},
	};
	unsigned char *scratch;
	u32 *packet;
	size_t i;
	const char *phase = "semaphore";
	int ret;

	if (peer) {
		int distance = pci_p2pdma_distance(peer->pci, d, false);
		dev_info(d, "GCL peer=%s distance=%d dma_ops=%d\n",
			 pci_name(peer->pci), distance, dma_pci_p2pdma_supported(d));
		if (distance < 0 || !dma_pci_p2pdma_supported(d))
			return -EXDEV;
	}
	scratch = kvzalloc(3 * SPAN + MAX_WORDS * sizeof(u32), GFP_KERNEL);
	if (!scratch)
		return -ENOMEM;
	packet = (u32 *)(scratch + 3 * SPAN);
	ret = gcl_alloc(g, &sem, PAGE_SIZE);
	if (ret)
		goto out;
	phase = "source";
	ret = gcl_window_open(g, &a, true, SPAN);
	if (ret)
		goto out;
	phase = "destination";
	ret = gcl_window_open(other, &b, !peer, SPAN);
	if (ret)
		goto out;
	if (copy) {
		phase = "transfer";
		for (i = 0; i < ARRAY_SIZE(spans) && !ret; i++) {
			ret = exercise(g, peer, &a, &b, &sem, scratch, packet, false,
				       spans[i].off, spans[i].len);
			if (!ret && peer)
				ret = exercise(g, peer, &a, &b, &sem, scratch, packet, true,
					       spans[i].off, spans[i].len);
		}
	}
out:
	if (ret)
		dev_err(d, "GCL test phase=%s rc=%d\n", phase, ret);
	gcl_window_close(other, &b);
	gcl_window_close(g, &a);
	gcl_free(g, &sem);
	kvfree(scratch);
	return ret;
}
