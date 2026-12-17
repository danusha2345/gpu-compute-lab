// SPDX-License-Identifier: GPL-2.0-only
/* Private, unprivileged GA10x channel. One batch outstanding at a time.
 * The caller owns the GPU VA mappings until this function returns. No
 * userspace command stream, physical addressing or shared hardware ring.
 */
#include <linux/iopoll.h>
#include <linux/sizes.h>
#include <nvif/chan.h>
#include <nvif/class.h>
#include <nvif/fifo.h>
#include <nvif/if0020.h>
#include <nvif/mem.h>

#include "direct.h"

#define GCL_PUSH_BYTES  SZ_64K
#define GCL_RING_BYTES  SZ_8K
#define GCL_TOTAL_BYTES (GCL_PUSH_BYTES + GCL_RING_BYTES)
#define GCL_CE_WORDS    17
#define GCL_PREFIX      128

/* Restrict even kernel-generated input to the fixed, virtual, pitch-to-pitch
 * packets in kernel/ce.rs. The last CE release is the completion signal.
 */
static bool gcl_ce_batch(const u32 *words, u32 count, u32 tag)
{
	u32 i;

	if (!words || !count || count % GCL_CE_WORDS ||
	    count > (SZ_4K - GCL_PREFIX) / sizeof(*words))
		return false;
	for (i = 0; i < count; i += GCL_CE_WORDS) {
		const u32 *p = words + i;

		if (p[0] != 0x20018000 || p[1] != AMPERE_DMA_COPY_B ||
		    p[2] != 0x20048100 || p[3] > 0xff || p[5] > 0xff ||
		    p[7] != 0x20018106 || !p[8] || p[8] > SZ_4K ||
		    p[9] != 0x200180c0 || p[10] != 0x186 ||
		    p[11] != 0x20038090 || p[12] > 0xff || (p[13] & 3) ||
		    p[15] != 0x200180c0 || p[16] != 0x0c)
			return false;
		/* An earlier release must never satisfy the final wait. */
		if ((p[14] == tag) != (i + GCL_CE_WORDS == count))
			return false;
	}
	return true;
}

void gcl_queue_close(struct gcl_queue *q)
{
	if (!q->g)
		return;
	/* On error remove the channel from the runlist before unmapping its
	 * data, USERD, command buffer or peer window. */
	nvif_object_dtor(&q->copy);
	nvif_object_dtor(&q->channel);
	nvif_mem_dtor(&q->userd);
	gcl_free(q->g, &q->push);
	memset(q, 0, sizeof(*q));
}

int gcl_queue_open(struct gcl_gpu *g, struct gcl_queue *q)
{
	DEFINE_RAW_FLEX(struct nvif_chan_v0, args, name, 16);
	struct nvif_user *user = &g->dev.user;
	struct device *dev = &g->pci->dev;
	void __iomem *base, *ctrl;
	const char *phase;
	u64 mask;
	int ret;

	q->g = g;
	phase = "doorbell";
	ret = -ENODEV;
	if (!user->func || !user->func->doorbell || !user->object.map.ptr)
		goto done;

	phase = "runlist";
	mask = nvif_fifo_runlist_ce(&g->dev);
	if (!mask)
		goto done;

	phase = "push-alloc";
	ret = gcl_alloc(g, &q->push, GCL_TOTAL_BYTES);
	if (ret)
		goto done;
	base = q->push.mem.object.map.ptr;
	phase = "push-range";
	ret = -ERANGE;
	if (!base || q->push.va.size < GCL_TOTAL_BYTES ||
	    q->push.mem.size < GCL_TOTAL_BYTES || !IS_ALIGNED(q->push.va.addr, SZ_4K) ||
	    q->push.va.addr > BIT_ULL(40) - GCL_TOTAL_BYTES)
		goto done;

	/* Private coherent push area and ring. Only reuse after completion. */
	memset_io(base, 0, GCL_TOTAL_BYTES);
	wmb();
	phase = "userd-alloc";
	ret = nvif_mem_ctor(&g->mmu, "gclUserd", NVIF_CLASS_MEM_GF100,
			    NVIF_MEM_VRAM | NVIF_MEM_COHERENT | NVIF_MEM_MAPPABLE,
			    0, PAGE_SIZE, NULL, 0, &q->userd);
	if (ret)
		goto done;

	args->namelen = __member_size(args->name);
	strscpy(args->name, "gcl-copy", args->namelen);
	args->runlist = __ffs64(mask);
	args->devm = BIT(0);
	args->vmm = nvif_handle(&g->vmm.object);
	args->huserd = nvif_handle(&q->userd.object);
	args->offset = q->push.va.addr + GCL_PUSH_BYTES;
	args->length = GCL_RING_BYTES;
	phase = "channel";
	ret = nvif_object_ctor(&g->dev.object, "gclFifo", 0,
			       AMPERE_CHANNEL_GPFIFO_A, args, __struct_size(args),
			       &q->channel);
	if (ret)
		goto done;
	dev_info(dev, "GCL CE runlist=%u chid=%u class=%04x priv=0\n",
		 args->runlist, args->chid, q->channel.oclass);

	phase = "userd-map";
	ret = nvif_object_map(&q->userd.object, NULL, 0);
	if (ret)
		goto done;
	ctrl = q->userd.object.map.ptr;
	ret = -EIO;
	if (!ctrl || args->token == U32_MAX || readl(ctrl + 0x8c) ||
	    readl(ctrl + 0x88))
		goto done;
	phase = "copy-object";
	ret = nvif_object_ctor(&q->channel, "gclCopy", (4U << 16) | AMPERE_DMA_COPY_B,
			       AMPERE_DMA_COPY_B, NULL, 0, &q->copy);
	if (ret)
		goto done;
	q->ctrl = ctrl;
	q->token = args->token;
	q->chid = args->chid;
	return 0;
done:
	dev_err(dev, "GCL CE phase=%s rc=%d\n", phase, ret);
	gcl_queue_close(q);
	return ret;
}

/* Called only with output from one of the two bounded Rust encoders. */
int gcl_arm(struct gcl_queue *q, const u32 *words, u32 count,
	    void __iomem *sem, u32 tag)
{
	void __iomem *base, *slot;
	u64 entry;

	if (!q->ctrl || q->armed || q->busy || !words || !count ||
	    count > (GCL_PUSH_BYTES - GCL_PREFIX) / sizeof(*words) ||
	    !sem || !tag || readl(sem) == tag ||
	    readl(q->ctrl + 0x88) != q->put || readl(q->ctrl + 0x8c) != q->put)
		return -EINVAL;
	entry = gcl_rs_fifo(q->push.va.addr, GCL_PREFIX + count * sizeof(*words));
	if (!entry)
		return -ERANGE;
	base = q->push.mem.object.map.ptr;
	slot = base + GCL_PUSH_BYTES + q->put * 8;
	memcpy_toio(base + GCL_PREFIX, words, count * sizeof(*words));
	writel(lower_32_bits(entry), slot);
	writel(upper_32_bits(entry), slot + 4);
	wmb();
	q->put = (q->put + 1) & (GCL_RING_BYTES / 8 - 1);
	q->tag = tag;
	q->sem = sem;
	q->armed = true;
	return 0;
}

void gcl_kick(struct gcl_queue *q)
{
	struct nvif_user *user = &q->g->dev.user;

	q->armed = false;
	q->busy = true;
	writel(q->put, q->ctrl + 0x8c);
	wmb();
	readl(q->ctrl);
	user->func->doorbell(user, q->token);
}

int gcl_wait(struct gcl_queue *q)
{
	u64 deadline = ktime_get_ns() + 3ULL * NSEC_PER_SEC;
	u32 spin = 0;

	if (!q->busy)
		return -EINVAL;
	/* This word is coherent RAM, not a read across the PCIe link. */
	while (readl(q->sem) != q->tag) {
		cpu_relax();
		if (!(++spin & 1023)) {
			if (ktime_get_ns() >= deadline)
				return -ETIMEDOUT;
			cond_resched();
		}
	}
	dma_rmb();
	return 0;
}

int gcl_drain(struct gcl_queue *q)
{
	u32 get;
	int ret = readl_poll_timeout(q->ctrl + 0x88, get, get == q->put, 50, 100000);

	if (ret || readl(q->ctrl + 0x8c) != q->put || readl(q->sem) != q->tag)
		return ret ?: -EIO;
	q->busy = false;
	return 0;
}

int gcl_submit(struct gcl_gpu *g, const u32 *words, u32 count,
	       void __iomem *sem, u32 tag)
{
	struct gcl_queue q = {};
	int ret;

	if (!gcl_ce_batch(words, count, tag))
		return -EINVAL;
	ret = gcl_queue_open(g, &q);
	if (ret)
		return ret;
	ret = gcl_arm(&q, words, count, sem, tag);
	if (!ret) {
		gcl_kick(&q);
		ret = gcl_wait(&q) ?: gcl_drain(&q);
		dev_info(&g->pci->dev,
			 "GCL CE chid=%u dwords=%u put=%u get=%u release=%08x expected=%08x rc=%d\n",
			 q.chid, count, readl(q.ctrl + 0x8c), readl(q.ctrl + 0x88),
			 readl(sem), tag, ret);
	}
	gcl_queue_close(&q);
	return ret;
}
