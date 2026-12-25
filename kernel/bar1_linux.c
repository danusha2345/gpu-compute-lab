// SPDX-License-Identifier: GPL-2.0-only
/*
 * Linux kernel GSP-RM-safe sliding BAR1 VRAM window manager.
 *
 * Uses the panic-free no_std Rust FFI planners in kernel/mmu_pte.rs and
 * kernel/bar1_window.rs to carve PD2/PD1/PD0 from top of free VRAM, rebind
 * GSP-RM's BAR1 instance block, verify bidirectional PRAMIN <-> BAR1 I/O,
 * slide the 256 MiB..32 GiB window on demand, and cleanly restore the original
 * BAR1 root on teardown.
 */
#include <linux/bits.h>
#include <linux/delay.h>
#include <linux/errno.h>
#include <linux/io.h>
#include <linux/limits.h>
#include <linux/mutex.h>
#include <linux/processor.h>
#include <linux/sizes.h>
#include <linux/string.h>
#include <asm/barrier.h>
#include "bar1_linux.h"

#define GCL_BAR1_WINDOW_REG       0x001700U
#define GCL_BAR1_APERTURE         0x700000U
#define GCL_BAR1_PFLUSH_REG       0x070000U
#define GCL_BAR1_BLOCK_REG        0xb80f40U
#define GCL_BAR1_BIND_STATUS_REG  0xb80f50U
#define GCL_BAR1_INV_PDB_REG      0xb830a0U
#define GCL_BAR1_INV_UPPER_REG    0xb830a4U
#define GCL_BAR1_INV_CMD_REG      0xb830b0U

#define GCL_BAR1_PROBE_WR         0x6a102b1aU
#define GCL_BAR1_PROBE_RD         0x51de0ba1U
#define GCL_BAR1_PAGE_BYTES       4096ULL

#define GCL_BAR1_SLIDE_INVALID    0U
#define GCL_BAR1_SLIDE_HIT        1U
#define GCL_BAR1_SLIDE_NEEDED     2U

static inline bool bar1_val_valid(u32 v)
{
	return v != U32_MAX && (v >> 16) != 0xbadfU;
}

static inline u32 bar1_pramin_set(void __iomem *bar0, u64 pa)
{
	u32 sel = (u32)((pa & ~((u64)SZ_1M - 1)) >> 16);

	writel(sel, bar0 + GCL_BAR1_WINDOW_REG);
	(void)readl(bar0 + GCL_BAR1_WINDOW_REG);
	return GCL_BAR1_APERTURE + (u32)(pa & ((u64)SZ_1M - 1));
}

static u32 bar1_pramin_r32(void __iomem *bar0, u64 pa)
{
	u32 off = bar1_pramin_set(bar0, pa);

	return readl(bar0 + off);
}

static void bar1_pramin_w32(void __iomem *bar0, u64 pa, u32 val)
{
	u32 off = bar1_pramin_set(bar0, pa);

	writel(val, bar0 + off);
}

static u64 bar1_pramin_r64(void __iomem *bar0, u64 pa)
{
	u32 lo = bar1_pramin_r32(bar0, pa);
	u32 hi = bar1_pramin_r32(bar0, pa + 4ULL);

	return ((u64)hi << 32) | (u64)lo;
}

static void bar1_pramin_w64(void __iomem *bar0, u64 pa, u64 val)
{
	bar1_pramin_w32(bar0, pa, (u32)(val & 0xffffffffULL));
	bar1_pramin_w32(bar0, pa + 4ULL, (u32)(val >> 32));
}

static int bar1_pramin_flush(void __iomem *bar0)
{
	unsigned int i;

	wmb();
	writel(1U, bar0 + GCL_BAR1_PFLUSH_REG);
	for (i = 0; i < 200000U; i++) {
		u32 v = readl(bar0 + GCL_BAR1_PFLUSH_REG);

		if (!bar1_val_valid(v))
			return -EIO;
		if (!(v & BIT(1)))
			return 0;
		if (i < 64U)
			cpu_relax();
		else
			udelay(1);
	}
	return -ETIMEDOUT;
}

static int bar1_wait_bind_idle(void __iomem *bar0)
{
	unsigned int i;

	for (i = 0; i < 100000U; i++) {
		u32 st = readl(bar0 + GCL_BAR1_BIND_STATUS_REG);

		if (!bar1_val_valid(st))
			return -EIO;
		if ((st & 3U) == 0U)
			return 0;
		if (i < 64U)
			cpu_relax();
		else
			udelay(1);
	}
	return -ETIMEDOUT;
}

static int bar1_tlb_wait_idle(void __iomem *bar0)
{
	unsigned int i;

	for (i = 0; i < 40000U; i++) {
		u32 v = readl(bar0 + GCL_BAR1_INV_CMD_REG);

		if (!bar1_val_valid(v))
			return -EIO;
		if (!(v & BIT(31)))
			return 0;
		if (i < 64U)
			cpu_relax();
		else
			udelay(1);
	}
	return -ETIMEDOUT;
}

static int bar1_tlb_invalidate(void __iomem *bar0,
			       const struct gcl_bar1_rebind_seq *seq)
{
	int rc;

	rc = bar1_tlb_wait_idle(bar0);
	if (rc)
		return rc;
	mb();
	if (seq->write_pdb_regs) {
		writel(seq->inv_pdb, bar0 + GCL_BAR1_INV_PDB_REG);
		writel(seq->inv_upper, bar0 + GCL_BAR1_INV_UPPER_REG);
	}
	writel(seq->inv_cmd, bar0 + GCL_BAR1_INV_CMD_REG);
	rc = bar1_tlb_wait_idle(bar0);
	mb();
	return rc;
}

static int bar1_update_root(void __iomem *bar0,
			    const struct gcl_bar1_rebind_seq *seq,
			    u64 root_pa, u64 entry, u32 blk_reg)
{
	int rc;

	bar1_pramin_w64(bar0, root_pa, entry);
	rc = bar1_pramin_flush(bar0);
	if (rc)
		return rc;
	if (seq->write_pdb_regs && bar1_pramin_r64(bar0, root_pa) != entry)
		return -EIO;
	if (seq->needs_ampere_rebind) {
		rc = bar1_wait_bind_idle(bar0);
		if (rc)
			return rc;
		writel(blk_reg, bar0 + GCL_BAR1_BLOCK_REG);
		rc = bar1_pramin_flush(bar0);
		if (rc)
			return rc;
		rc = bar1_wait_bind_idle(bar0);
		if (rc)
			return rc;
	}
	return bar1_tlb_invalidate(bar0, seq);
}

int gcl_bar1_linux_setup(void __iomem *bar0, void __iomem *bar1_iomem,
			 u64 bar1_len, u32 boot0, u64 vram_bytes,
			 u64 vram_free_base, u64 vram_free_limit,
			 struct gcl_bar1_linux_state *state)
{
	struct gcl_bar1_plan plan;
	struct gcl_bar1_rebind_seq seq;
	u64 inst_pa, root_pa, old_root, new_root;
	u64 span_start_page, span_pages, i;
	u32 blk_reg, saved_win, lo, hi;
	u32 orig0, orig1, got = 0, back = 0;
	int rc = 0;

	if (!bar0 || !bar1_iomem || !state)
		return -EINVAL;

	memset(state, 0, sizeof(*state));
	mutex_init(&state->lock);
	state->bar1_len = bar1_len;
	state->vram_bytes = vram_bytes;
	state->vram_free_base = vram_free_base;
	state->vram_free_limit = vram_free_limit;
	state->boot0 = boot0;

	blk_reg = readl(bar0 + GCL_BAR1_BLOCK_REG);
	inst_pa = gcl_bar1_rebind_check(blk_reg, vram_bytes);
	if (!inst_pa) {
		state->diag = ((u64)blk_reg << 32) | 2ULL;
		return -ENODEV;
	}

	saved_win = readl(bar0 + GCL_BAR1_WINDOW_REG);
	if (!bar1_val_valid(saved_win)) {
		state->diag = 3ULL;
		return -EIO;
	}

	lo = bar1_pramin_r32(bar0, inst_pa + 0x200ULL);
	hi = bar1_pramin_r32(bar0, inst_pa + 0x204ULL);
	root_pa = ((u64)hi << 32) | ((u64)lo & 0xfffff000ULL);
	if (!gcl_bar1_rebind_seq(boot0, blk_reg, vram_bytes, root_pa, &seq)) {
		state->diag = ((u64)lo << 32) | 3ULL;
		rc = -EIO;
		goto out_win;
	}

	old_root = bar1_pramin_r64(bar0, root_pa);
	if ((u32)old_root == U32_MAX || (u32)(old_root >> 32) == U32_MAX) {
		state->diag = 4ULL;
		rc = -EIO;
		goto out_win;
	}

	if (vram_free_limit <= vram_free_base) {
		state->diag = 5ULL;
		rc = -ENOSPC;
		goto out_win;
	}
	span_start_page = vram_free_base >> 12;
	span_pages = (vram_free_limit - vram_free_base) >> 12;
	if (!gcl_bar1_plan(bar1_len, vram_bytes, vram_free_base, vram_free_limit,
			   span_start_page, span_pages, &plan)) {
		state->diag = 5ULL;
		rc = -ENOSPC;
		goto out_win;
	}

	/* Zero PD2 + PD1 + PD0[0..n_pd0-1] via PRAMIN. */
	for (i = 0; i < plan.total_pages * GCL_BAR1_PAGE_BYTES; i += 4ULL)
		bar1_pramin_w32(bar0, plan.pd2_pa + i, 0U);

	/* Populate PD0 with 2 MiB VRAM leaf PTEs. */
	for (i = 0; i < (plan.map_bytes >> 21); i++) {
		u64 pte = gcl_mmu_bar1_pte_vid(plan.map_base + (i << 21));
		u64 slot_off = gcl_bar1_pd0_slot_offset(i);

		bar1_pramin_w64(bar0, plan.pd0_pa + slot_off, pte);
	}

	/* Populate PD1 -> PD0[0..n_pd0-1]. */
	for (i = 0; i < plan.n_pd0; i++)
		bar1_pramin_w64(bar0, plan.pd1_pa + i * 8ULL,
				gcl_mmu_pde_vid(plan.pd0_pa + i * GCL_BAR1_PAGE_BYTES));

	/* Populate PD2[0] -> PD1. */
	bar1_pramin_w64(bar0, plan.pd2_pa, gcl_mmu_pde_vid(plan.pd1_pa));

	rc = bar1_pramin_flush(bar0);
	if (rc) {
		state->diag = 7ULL;
		goto out_win;
	}

	new_root = gcl_mmu_pde_vid(plan.pd2_pa);
	rc = bar1_update_root(bar0, &seq, root_pa, new_root, blk_reg);
	if (rc) {
		(void)bar1_update_root(bar0, &seq, root_pa, old_root, blk_reg);
		state->diag = 7ULL;
		goto out_win;
	}

	/* Bidirectional PRAMIN <-> BAR1 probe with automatic rollback on mismatch. */
	orig0 = bar1_pramin_r32(bar0, plan.map_base + 0ULL);
	orig1 = bar1_pramin_r32(bar0, plan.map_base + 4ULL);
	bar1_pramin_w32(bar0, plan.map_base + 0ULL, GCL_BAR1_PROBE_WR);
	bar1_pramin_w32(bar0, plan.map_base + 4ULL, 0U);
	(void)bar1_pramin_flush(bar0);

	got = readl(bar1_iomem + 0);
	writel(GCL_BAR1_PROBE_RD, bar1_iomem + 4);
	(void)readl(bar1_iomem + 4);
	back = bar1_pramin_r32(bar0, plan.map_base + 4ULL);

	bar1_pramin_w32(bar0, plan.map_base + 0ULL, orig0);
	bar1_pramin_w32(bar0, plan.map_base + 4ULL, orig1);
	(void)bar1_pramin_flush(bar0);

	if (got == GCL_BAR1_PROBE_WR && back == GCL_BAR1_PROBE_RD) {
		state->vram_free_limit = plan.new_free_limit;
		state->mapped_base_pa = plan.map_base;
		state->mapped_bytes = plan.map_bytes;
		state->root_pa = root_pa;
		state->pd2_pa = plan.pd2_pa;
		state->pd1_pa = plan.pd1_pa;
		state->pd0_pa = plan.pd0_pa;
		state->n_pd0 = plan.n_pd0;
		state->total_pages = plan.total_pages;
		state->saved_root = old_root;
		state->block_reg = blk_reg;
		state->active = true;
		state->diag = 0x100ULL;
		rc = 0;
	} else {
		(void)bar1_update_root(bar0, &seq, root_pa, old_root, blk_reg);
		state->diag = ((u64)got << 32) | ((u64)(back & 0xffffU) << 16) | 8ULL;
		rc = -EILSEQ;
	}

out_win:
	writel(saved_win, bar0 + GCL_BAR1_WINDOW_REG);
	(void)readl(bar0 + GCL_BAR1_WINDOW_REG);
	return rc;
}

int gcl_bar1_linux_slide(void __iomem *bar0, struct gcl_bar1_linux_state *state,
			 u64 target_pa, u64 len)
{
	struct gcl_bar1_rebind_seq seq;
	u64 new_base = 0, i;
	u32 res, saved_win;
	int rc;

	if (!bar0 || !state)
		return -EINVAL;

	mutex_lock(&state->lock);
	if (!state->active || !state->pd0_pa || !state->mapped_bytes) {
		mutex_unlock(&state->lock);
		return -ENODEV;
	}

	res = gcl_bar1_slide_base(state->mapped_base_pa, state->mapped_bytes,
				  state->vram_free_limit, target_pa, len,
				  &new_base);
	if (res == GCL_BAR1_SLIDE_INVALID) {
		mutex_unlock(&state->lock);
		return -ERANGE;
	}
	if (res == GCL_BAR1_SLIDE_HIT) {
		mutex_unlock(&state->lock);
		return 0;
	}

	if (!gcl_bar1_rebind_seq(state->boot0, state->block_reg,
				 state->vram_bytes, state->root_pa, &seq)) {
		mutex_unlock(&state->lock);
		return -EIO;
	}

	saved_win = readl(bar0 + GCL_BAR1_WINDOW_REG);
	if (!bar1_val_valid(saved_win)) {
		mutex_unlock(&state->lock);
		return -EIO;
	}

	for (i = 0; i < (state->mapped_bytes >> 21); i++) {
		u64 pte = gcl_mmu_bar1_pte_vid(new_base + (i << 21));
		u64 slot_off = gcl_bar1_pd0_slot_offset(i);

		bar1_pramin_w64(bar0, state->pd0_pa + slot_off, pte);
	}

	rc = bar1_pramin_flush(bar0);
	if (!rc)
		rc = bar1_tlb_invalidate(bar0, &seq);

	writel(saved_win, bar0 + GCL_BAR1_WINDOW_REG);
	(void)readl(bar0 + GCL_BAR1_WINDOW_REG);

	if (!rc)
		state->mapped_base_pa = new_base;
	mutex_unlock(&state->lock);
	return rc;
}

void gcl_bar1_linux_restore(void __iomem *bar0, struct gcl_bar1_linux_state *state)
{
	struct gcl_bar1_rebind_seq seq;
	u32 blk_reg, saved_win;

	if (!bar0 || !state)
		return;

	mutex_lock(&state->lock);
	if (!state->active || !state->root_pa) {
		mutex_unlock(&state->lock);
		return;
	}
	state->active = false;

	blk_reg = readl(bar0 + GCL_BAR1_BLOCK_REG);
	if (!bar1_val_valid(blk_reg))
		blk_reg = state->block_reg;

	saved_win = readl(bar0 + GCL_BAR1_WINDOW_REG);
	if (bar1_val_valid(saved_win) &&
	    gcl_bar1_rebind_seq(state->boot0, blk_reg, state->vram_bytes,
				state->root_pa, &seq)) {
		(void)bar1_update_root(bar0, &seq, state->root_pa,
				       state->saved_root, blk_reg);
		writel(saved_win, bar0 + GCL_BAR1_WINDOW_REG);
		(void)readl(bar0 + GCL_BAR1_WINDOW_REG);
	}
	mutex_unlock(&state->lock);
}

void gcl_bar1_linux_fill_info(struct gcl_bar1_linux_state *state,
			      struct gcl_bar1_info *info)
{
	if (!state || !info)
		return;
	memset(info, 0, sizeof(*info));
	mutex_lock(&state->lock);
	info->bar1_phys = state->bar1_phys;
	info->bar1_len = state->bar1_len;
	info->mapped_base_pa = state->mapped_base_pa;
	info->mapped_bytes = state->mapped_bytes;
	info->vram_bytes = state->vram_bytes;
	info->vram_free_limit = state->vram_free_limit;
	info->diag = state->diag;
	info->active = state->active ? 1U : 0U;
	mutex_unlock(&state->lock);
}

int gcl_bar1_linux_ioctl_slide(void __iomem *bar0, struct gcl_bar1_linux_state *state,
			       struct gcl_bar1_slide_req *req)
{
	int rc;

	if (!bar0 || !state || !req)
		return -EINVAL;
	rc = gcl_bar1_linux_slide(bar0, state, req->target_pa, req->length);
	if (rc)
		return rc;
	mutex_lock(&state->lock);
	req->mapped_base_pa = state->mapped_base_pa;
	req->bar1_offset = req->target_pa - state->mapped_base_pa;
	mutex_unlock(&state->lock);
	return 0;
}
