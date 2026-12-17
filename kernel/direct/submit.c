// SPDX-License-Identifier: GPL-2.0-only
/* One private, unprivileged GA10x copy channel per diagnostic batch.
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

int gcl_submit(struct gcl_gpu *g, const u32 *words, u32 count,
	       void __iomem *sem, u32 tag)
{
	DEFINE_RAW_FLEX(struct nvif_chan_v0, args, name, 16);
	struct nvif_user *user = &g->dev.user;
	struct device *dev = &g->pci->dev;
	struct nvif_object channel = {}, copy = {};
	struct nvif_mem userd = {};
	u64 entry;
	struct gcl_mem push = {};
	void __iomem *base, *ctrl;
	const char *phase = "packet";
	u32 bytes, value;
	u64 mask;
	int ret = -EINVAL;

	if (!sem || !gcl_ce_batch(words, count, tag) || readl(sem) == tag)
		goto failed;
	bytes = GCL_PREFIX + count * sizeof(*words);

	phase = "doorbell";
	ret = -ENODEV;
	if (!user->func || !user->func->doorbell || !user->object.map.ptr)
		goto failed;

	phase = "runlist";
	mask = nvif_fifo_runlist_ce(&g->dev);
	if (!mask)
		goto failed;

	phase = "push-alloc";
	ret = gcl_alloc(g, &push, GCL_TOTAL_BYTES);
	if (ret)
		goto failed;
	base = push.mem.object.map.ptr;
	phase = "push-range";
	ret = -ERANGE;
	if (!base || push.va.size < GCL_TOTAL_BYTES ||
	    push.mem.size < GCL_TOTAL_BYTES || !IS_ALIGNED(push.va.addr, SZ_4K) ||
	    push.va.addr > BIT_ULL(40) - GCL_TOTAL_BYTES)
		goto done;

	/* All ring entries are initially invalid. The packet occupies the first
	 * page. Keep a separate scratch page for the NVIF FIFO bookkeeping.
	 */
	memset_io(base, 0, GCL_TOTAL_BYTES);
	memcpy_toio(base + GCL_PREFIX, words, count * sizeof(*words));
	wmb();
	phase = "userd-alloc";
	ret = nvif_mem_ctor(&g->mmu, "gclUserd", NVIF_CLASS_MEM_GF100,
			    NVIF_MEM_VRAM | NVIF_MEM_COHERENT | NVIF_MEM_MAPPABLE,
			    0, PAGE_SIZE, NULL, 0, &userd);
	if (ret)
		goto done;

	args->namelen = __member_size(args->name);
	strscpy(args->name, "gcl-copy", args->namelen);
	args->runlist = __ffs64(mask);
	args->devm = BIT(0);
	args->vmm = nvif_handle(&g->vmm.object);
	args->huserd = nvif_handle(&userd.object);
	args->offset = push.va.addr + GCL_PUSH_BYTES;
	args->length = GCL_RING_BYTES;
	phase = "channel";
	ret = nvif_object_ctor(&g->dev.object, "gclFifo", 0,
			       AMPERE_CHANNEL_GPFIFO_A, args, __struct_size(args),
			       &channel);
	if (ret)
		goto done;
	dev_info(dev, "GCL CE runlist=%u chid=%u class=%04x priv=0\n",
		 args->runlist, args->chid, channel.oclass);

	phase = "userd-map";
	ret = nvif_object_map(&userd.object, NULL, 0);
	if (ret)
		goto done;
	ctrl = userd.object.map.ptr;
	ret = -EIO;
	if (!ctrl || args->token == U32_MAX || readl(ctrl + 0x8c) ||
	    readl(ctrl + 0x88))
		goto done;
	phase = "copy-object";
	ret = nvif_object_ctor(&channel, "gclCopy", (4U << 16) | AMPERE_DMA_COPY_B,
			       AMPERE_DMA_COPY_B, NULL, 0, &copy);
	if (ret)
		goto done;

	phase = "ring";
	/* GCL encodes the only GPFIFO entry. Order the coherent ring before
	 * PUT and drain the USERD BAR write before the doorbell. */
	entry = gcl_rs_fifo(push.va.addr, bytes);
	if (!entry) {
		ret = -ERANGE;
		goto done;
	}
	writel(lower_32_bits(entry), base + GCL_PUSH_BYTES);
	writel(upper_32_bits(entry), base + GCL_PUSH_BYTES + 4);
	wmb();
	writel(1, ctrl + 0x8c);
	wmb();
	readl(ctrl);
	user->func->doorbell(user, args->token);
	phase = "ce-release";
	ret = readl_poll_timeout(sem, value, value == tag, 100, 3000000);
	if (!ret) {
		u32 get;
		dma_rmb();
		ret = readl_poll_timeout(ctrl + 0x88, get, get == 1, 50, 100000);
		if (!ret && readl(ctrl + 0x8c) != 1)
			ret = -EIO;
	}
	dev_info(dev, "GCL CE chid=%u dwords=%u put=%u get=%u release=%08x expected=%08x rc=%d\n",
		 args->chid, count, readl(ctrl + 0x8c), readl(ctrl + 0x88),
		 value, tag, ret);
done:
	/* NVKM removes the channel from its runlist before USERD and the VA
	 * containing the ring can be released, including on a timeout.
	 */
	nvif_object_dtor(&copy);
	nvif_object_dtor(&channel);
	nvif_mem_dtor(&userd);
	gcl_free(g, &push);
failed:
	if (ret)
		dev_err(dev, "GCL CE phase=%s rc=%d\n", phase, ret);
	return ret;
}
