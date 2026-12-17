// SPDX-License-Identifier: GPL-2.0-only
/* Non-destructive sweeps over private VRAM. All VA setup, source writes,
 * guard checks and BAR1 reads are outside the timed interval. */
#include <linux/dma-mapping.h>
#include <linux/ktime.h>
#include <linux/pci-p2pdma.h>
#include <linux/random.h>
#include <linux/sizes.h>
#include "direct.h"

#define WORDS (9 * 512 + 8)
/* Let automatic PCIe power management respond to sustained traffic.
 * No link writes, frequency controls or discarding slow timed samples. */
#define WARM_NS (500ULL * NSEC_PER_MSEC)
#define WARM_LIMIT 4096
#define TRIALS 7
enum operation { LOCAL, PUSH, PULL, DUPLEX };
static const char * const names[] = { "LOCAL", "PUSH", "PULL", "DUPLEX" };
struct sweep { u32 bytes, reps, extent; };
static const struct sweep sizes[] = {
	{ SZ_4K, 512, SZ_512K }, { SZ_128K, 128, SZ_1M },
	{ SZ_1M, 32, SZ_4M }, { SZ_8M, 8, SZ_8M },
};

struct span {
	struct window a, b;
	struct gcl_gpu *owner;
	struct gcl_mem peer;
	dma_addr_t dma;
	enum dma_data_direction dir;
	u64 src, dst;
	u32 seed;
	bool mapped, imported, pull;
};

struct lane {
	struct gcl_gpu *gpu;
	struct gcl_queue queue;
	struct gcl_mem sem;
	struct span span;
	u32 *words, *scratch;
	u32 tag;
};

static int open_lane(struct lane *l, struct gcl_gpu *g)
{
	int ret;

	l->gpu = g;
	l->words = kvcalloc(WORDS, sizeof(u32), GFP_KERNEL);
	l->scratch = kvmalloc(SZ_64K, GFP_KERNEL);
	if (!l->words || !l->scratch)
		return -ENOMEM;
	ret = gcl_alloc(g, &l->sem, PAGE_SIZE);
	if (ret)
		return ret;
	l->tag = (get_random_u32() & 0x7ffff000) | 1;
	writel(0, l->sem.mem.object.map.ptr);
	return gcl_queue_open(g, &l->queue);
}

static void close_lane(struct lane *l)
{
	if (!l->gpu)
		return;
	gcl_queue_close(&l->queue);
	gcl_free(l->gpu, &l->sem);
	kvfree(l->scratch);
	kvfree(l->words);
}

/* Read back the entire source, destination and four guard pages after
 * the sweep. Each tile has a fresh sample stamp in its first dword. */
static int image(struct lane *l, const struct sweep *s, bool dst, bool check)
{
	struct span *v = &l->span;
	struct window *w = (dst ^ v->pull) ? &v->b : &v->a;
	u32 len = s->extent + 2 * PAGE_SIZE, off, i;

	for (off = 0; off < len; off += SZ_64K) {
		u32 n = min_t(u32, len - off, SZ_64K);
		if (check)
			memcpy_fromio(l->scratch, w->io + off, n);
		for (i = 0; i < n / 4; i++) {
			u32 at = off + 4 * i;
			u32 val = gcl_rs_pattern(v->seed, at / 4);
			bool interior = at >= PAGE_SIZE && at < len - PAGE_SIZE;
			if (dst && (!check || !interior))
				val = ~val;
			if (check && interior && !((at - PAGE_SIZE) % s->bytes))
				val = l->tag ^ ((at - PAGE_SIZE) / s->bytes);
			if (!check)
				l->scratch[i] = val;
			else if (val != l->scratch[i]) {
				dev_err(&l->gpu->pci->dev, "GCL image mismatch dst=%d at=%u\n", dst, at);
				return -EILSEQ;
			}
		}
		if (!check)
			memcpy_toio(w->io + off, l->scratch, n);
		cond_resched();
	}
	if (!check) {
		wmb();
		readl(w->io);
	}
	return 0;
}

static int setup(struct lane *l, struct gcl_gpu *owner, enum operation op,
		 const struct sweep *s)
{
	struct span *v = &l->span;
	struct gcl_gpu *g = l->gpu;
	struct device *d = &g->pci->dev;
	u32 total = s->extent + 2 * PAGE_SIZE;
	int ret;

	v->owner = owner;
	v->pull = op == PULL;
	v->seed = get_random_u32();
	if (g != owner && (pci_p2pdma_distance(owner->pci, d, false) < 0 ||
	    !dma_pci_p2pdma_supported(d) || s->extent > dma_max_mapping_size(d)))
		return -EXDEV;
	ret = gcl_window_open(g, &v->a, true, total);
	if (!ret)
		ret = gcl_window_open(owner, &v->b, g == owner, total);
	if (ret)
		return ret;
	v->src = v->a.buf.va.addr + PAGE_SIZE;
	v->dst = v->b.buf.va.addr + PAGE_SIZE;
	ret = image(l, s, false, false) ?: image(l, s, true, false);
	if (ret || g == owner)
		return ret;

	v->dir = v->pull ? DMA_TO_DEVICE : DMA_FROM_DEVICE;
	v->peer.len = s->extent;
	v->dma = dma_map_resource(d, v->b.bar + PAGE_SIZE, s->extent, v->dir, 0);
	if (dma_mapping_error(d, v->dma))
		return -EIO;
	v->mapped = true;
	ret = gcl_import(g, &v->peer, v->dma, v->pull);
	if (ret)
		return ret;
	v->imported = true;
	v->dst = v->peer.va.addr;
	if (v->pull)
		swap(v->src, v->dst);
	return 0;
}

static int finish(struct lane *l, const struct sweep *s, bool check)
{
	struct span *v = &l->span;
	struct gcl_gpu *g = l->gpu;
	int ret = 0;

	if (!v->owner)
		return 0;
	if (v->mapped) {
		if (v->imported) {
			ret = nvif_vmm_unmap(&g->vmm, v->peer.va.addr);
			if (!ret && nvif_vmm_unmap(&g->vmm, v->peer.va.addr) != -EINVAL)
				ret = -EIO;
		}
		gcl_free(g, &v->peer);
		dma_unmap_resource(&g->pci->dev, v->dma, s->extent, v->dir, 0);
	}
	if (check && !ret)
		ret = image(l, s, false, true) ?: image(l, s, true, true);
	gcl_window_close(v->owner, &v->b);
	gcl_window_close(g, &v->a);
	memset(v, 0, sizeof(*v));
	return ret;
}

static int prepare(struct lane *l, const struct sweep *s)
{
	struct span *v = &l->span;
	void __iomem *src = (v->pull ? v->b.io : v->a.io) + PAGE_SIZE;
	u32 off;
	int n;

	l->tag += 2;
	for (off = 0; off < s->extent; off += s->bytes)
		writel(l->tag ^ (off / s->bytes), src + off);
	wmb();
	if (readl(src) != l->tag)
		return -EILSEQ;
	n = gcl_rs_stream(v->src, v->dst, l->sem.va.addr, s->extent,
			  s->bytes, s->reps, l->tag, l->words, WORDS);
	if (n < 0)
		return n;
	return gcl_arm(&l->queue, l->words, n, l->sem.mem.object.map.ptr, l->tag);
}

static int stamps(struct lane *l, const struct sweep *s)
{
	struct span *v = &l->span;
	void __iomem *dst = (v->pull ? v->a.io : v->b.io) + PAGE_SIZE;
	u32 off;

	for (off = 0; off < s->extent; off += s->bytes)
		if (readl(dst + off) != (l->tag ^ (off / s->bytes)))
			return -EILSEQ;
	return 0;
}

static int link_status(struct pci_dev *p, u32 *gen, u32 *width)
{
	u16 status;

	if (pcie_capability_read_word(p, PCI_EXP_LNKSTA, &status) || status == U16_MAX)
		return -EIO;
	*gen = status & PCI_EXP_LNKSTA_CLS;
	*width = (status & PCI_EXP_LNKSTA_NLW) >> PCI_EXP_LNKSTA_NLW_SHIFT;
	return *gen && *width ? 0 : -ENOLINK;
}

static int measure(struct lane *lanes, enum operation op, const struct sweep *s)
{
	struct gcl_gpu *g = lanes[0].gpu;
	struct gcl_gpu *other = op == LOCAL ? g : lanes[1].gpu;
	struct device *d = &g->pci->dev;
	/* During preparation only, run the reverse transfer in disjoint windows.
	 * Drain both channels, then time exactly one for PUSH and PULL. */
	/* Balance bytes in each direction during conditioning. Otherwise the
	 * smaller primary transfer sits idle behind a 64 MiB remote batch. */
	u32 helper_bytes = min_t(u32, s->bytes, SZ_1M);
	const struct sweep probe = { helper_bytes, s->bytes * s->reps / helper_bytes, SZ_1M };
	bool assist = op == PUSH || op == PULL;
	const struct sweep *work[] = { s, assist ? &probe : s };
	u32 allocated = op == LOCAL ? 1 : 2;
	u32 n = allocated, i, run = 0, gen, width, rgen, rwidth;
	u64 t0, elapsed, begin;
	u32 warm = 0, sample = 0;
	int ret;

	ret = setup(&lanes[0], other, op, s);
	if (!ret && n == 2)
		ret = setup(&lanes[1], g, op, work[1]);
	begin = ktime_get_ns();
	for (run = 0; sample < TRIALS && !ret; run++) {
		for (i = 0; i < n; i++) {
			ret = prepare(&lanes[i], work[i]);
			if (ret)
				goto done;
		}
		/* Two independent queues in duplex mode. Start before the first
		 * PUT and stop after BOTH coherent release tags are observed. */
		t0 = ktime_get_ns();
		for (i = 0; i < n; i++)
			gcl_kick(&lanes[i].queue);
		for (i = 0; i < n; i++) {
			ret = gcl_wait(&lanes[i].queue);
			if (ret)
				goto done;
		}
		elapsed = ktime_get_ns() - t0;
		ret = link_status(g->pci, &gen, &width) ?:
		      link_status(other->pci, &rgen, &rwidth);
		if (ret || !elapsed) {
			ret = ret ?: -ERANGE;
			goto done;
		}
		for (i = 0; i < n; i++) {
			ret = gcl_drain(&lanes[i].queue) ?: stamps(&lanes[i], work[i]);
			if (ret)
				goto done;
		}
		if (!warm) {
			u64 dt = ktime_get_ns() - begin;
			if (run + 1 >= 2 && dt >= WARM_NS) {
				warm = run + 1;
				if (assist)
					n = 1;
				dev_info(d, "GCL PREP op=%s bytes=%u rounds=%u ns=%llu assist=%u helper_bytes=%u gen=%u width=%u remote_gen=%u remote_width=%u\n",
					 names[op], s->bytes, warm, dt, assist ? 3 : 0,
					 assist ? probe.bytes * probe.reps : 0, gen, width, rgen, rwidth);
			} else if (run + 1 >= WARM_LIMIT) {
				ret = -ETIMEDOUT;
				goto done;
			}
			cond_resched();
			continue;
		}
		dev_info(d, "GCL RATE op=%s provider=%s bytes=%u reps=%u sample=%u ns=%llu tag=%08x get=%u gen=%u width=%u remote_gen=%u remote_width=%u\n",
				 names[op], pci_name(other->pci), s->bytes, s->reps, sample,
				 elapsed, lanes[0].tag, lanes[0].queue.put, gen, width, rgen, rwidth);
		sample++;
	}
done:
	n = allocated;
	if (ret) {
		dev_err(d, "GCL bench op=%s bytes=%u round=%u rc=%d\n", names[op], s->bytes, run, ret);
		for (i = 0; i < n; i++)
			gcl_queue_close(&lanes[i].queue);
	}
	for (i = 0; i < n; i++) {
		int rc = finish(&lanes[i], work[i], !ret);
		if (!ret)
			ret = rc;
	}
	if (!ret)
		dev_info(d, "GCL VERIFIED op=%s provider=%s bytes=%u checked=%lu helper=%lu warm=%u revoked=%d rc=0\n",
			 names[op], pci_name(other->pci), s->bytes, (op == DUPLEX ? 4 : 2) * (s->extent + 2 * PAGE_SIZE),
			 assist ? 2 * (probe.extent + 2 * PAGE_SIZE) : 0UL, warm, op != LOCAL);
	return ret;
}

int gcl_bench(struct gcl_gpu *g, struct gcl_gpu *peer)
{
	struct lane *lanes;
	int ret;
	u32 i, op;

	lanes = kcalloc(2, sizeof(*lanes), GFP_KERNEL);
	if (!lanes)
		return -ENOMEM;
	ret = open_lane(&lanes[0], g) ?: open_lane(&lanes[1], peer);
	for (op = LOCAL; op <= PULL && !ret; op++)
		for (i = 0; i < ARRAY_SIZE(sizes) && !ret; i++)
			ret = measure(lanes, op, &sizes[i]);
	if (!ret)
		ret = measure(lanes, DUPLEX, &sizes[ARRAY_SIZE(sizes) - 1]);
	close_lane(&lanes[1]);
	close_lane(&lanes[0]);
	kfree(lanes);
	if (!ret)
		dev_info(&g->pci->dev, "GCL BENCH_DONE provider=%s verified=1 host_fallback=0 rc=0\n",
			 pci_name(peer->pci));
	return ret;
}
