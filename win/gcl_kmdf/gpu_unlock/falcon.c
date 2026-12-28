// SPDX-License-Identifier: GPL-2.0-only
/* Thin Falcon MMIO transport wrapper around freestanding Rust logic
 * (`kernel/falcon_610.rs`, linked via `gcl_policy.obj`).
 * Keeps only MMIO reads/writes, DMA barriers, logging, and poll delay loops in C.
 */
#include <linux/delay.h>
#include <linux/dma-mapping.h>
#include <linux/device.h>
#include <linux/string.h>
#include <linux/timekeeping.h>

#include "falcon.h"
#include "../../../kernel/gcl_rs.h"

static int falcon_r(const struct gu_falcon_io *io, u32 base, u32 reg, u32 *value)
{
	return io->read(io->context, gcl_rs_falcon_reg_addr(base, reg), value);
}

static void falcon_w(const struct gu_falcon_io *io, u32 base, u32 reg, u32 value)
{
	io->write(io->context, gcl_rs_falcon_reg_addr(base, reg), value);
}

static bool inaccessible(u32 value)
{
	return gcl_rs_falcon_inaccessible(value) != 0;
}

static int falcon_rc_to_errno(u32 rc)
{
	if (rc == GCL_RS_FALCON_OK)
		return 0;
	return rc == GCL_RS_FALCON_ERR_ERANGE ? -ERANGE : -EINVAL;
}

int gu_falcon_poll(const struct gu_falcon_io *io, u32 offset, u32 mask, u32 expect,
		   unsigned int budget_us, bool timeout_is_failure, u32 *last)
{
	ktime_t deadline = ktime_add_us(ktime_get(), budget_us);
	u32 value = 0;

	for (;;) {
		int ret = io->read(io->context, offset, &value);
		u32 eval;

		if (last)
			*last = value;
		eval = gcl_rs_falcon_poll_eval(ret != 0, value, mask, expect);
		if (eval == GCL_RS_FALCON_POLL_INACCESSIBLE) {
			dev_err(io->dev, "poll inaccessible: reg=%#x last=%#x mask=%#x expected=%#x budget_us=%u\n",
				offset, value, mask, expect, budget_us);
			return -EIO;
		}
		if (eval == GCL_RS_FALCON_POLL_MATCH)
			return 0;
		if (ktime_compare(ktime_get(), deadline) >= 0) {
			if (!timeout_is_failure) {
				dev_dbg(io->dev, "poll timeout tolerated: reg=%#x last=%#x mask=%#x expected=%#x budget_us=%u\n",
					offset, value, mask, expect, budget_us);
				return -ETIMEDOUT;
			}
			dev_err(io->dev, "poll timeout: reg=%#x last=%#x mask=%#x expected=%#x budget_us=%u\n",
				offset, value, mask, expect, budget_us);
			return -ETIMEDOUT;
		}
		usleep_range(50, 100);
	}
}

int gu_falcon_engine_reset(const struct gu_falcon_io *io, u32 base,
			   const char *phase, u32 *hwcfg_out,
			   struct gu_falcon_evidence *evidence)
{
	u32 eng_reg = gcl_rs_falcon_reg_addr(base, GCL_RS_FALCON_REG_ENGINE);
	u32 engine, before, write_val, first = 0, hwcfg, last = 0;
	unsigned int j;
	int ret;

	memset(evidence, 0, sizeof(*evidence));
	if (falcon_r(io, base, GCL_RS_FALCON_REG_ENGINE, &engine) || inaccessible(engine))
		return -ENODEV;
	before = engine;
	write_val = gcl_rs_falcon_engine_reset_val(engine, 1);
	dev_dbg(io->dev, "engine reset assert: phase=%s base=%#x before=%#x write=%#x\n",
		phase, base, before, write_val);
	falcon_w(io, base, GCL_RS_FALCON_REG_ENGINE, write_val);
	for (j = 0; j < GCL_RS_FALCON_ENGINE_PROPAGATION_CYCLES; j++) {
		if (falcon_r(io, base, GCL_RS_FALCON_REG_ENGINE, &engine) || inaccessible(engine)) {
			dev_err(io->dev, "engine reset inaccessible: phase=%s base=%#x cycle=%u value=%#x\n",
				phase, base, j + 1, engine);
			return -EIO;
		}
		if (!j)
			first = engine;
	}
	dev_dbg(io->dev, "engine reset propagation: phase=%s base=%#x first=%#x tenth=%#x\n",
		phase, base, first, engine);
	ret = gu_falcon_poll(io, eng_reg, GCL_RS_FALCON_ENGINE_RESET_BIT,
			     GCL_RS_FALCON_ENGINE_RESET_BIT, 1000, true, &last);
	dev_dbg(io->dev, "engine reset asserted: phase=%s base=%#x error=%d last=%#x\n",
		phase, base, ret, last);
	if (ret)
		return ret;
	evidence->reset_asserted = true;
	if (falcon_r(io, base, GCL_RS_FALCON_REG_ENGINE, &engine) || inaccessible(engine))
		return -EIO;
	write_val = gcl_rs_falcon_engine_reset_val(engine, 0);
	dev_dbg(io->dev, "engine reset release: phase=%s base=%#x before=%#x write=%#x\n",
		phase, base, engine, write_val);
	falcon_w(io, base, GCL_RS_FALCON_REG_ENGINE, write_val);
	for (j = 0; j < GCL_RS_FALCON_ENGINE_PROPAGATION_CYCLES; j++) {
		if (falcon_r(io, base, GCL_RS_FALCON_REG_ENGINE, &engine) || inaccessible(engine)) {
			dev_err(io->dev, "engine reset release inaccessible: phase=%s base=%#x cycle=%u value=%#x\n",
				phase, base, j + 1, engine);
			return -EIO;
		}
	}
	ret = gu_falcon_poll(io, eng_reg, GCL_RS_FALCON_ENGINE_RESET_BIT, 0, 1000, true, NULL);
	if (ret)
		return ret;
	evidence->reset_released = true;
	ret = gu_falcon_poll(io, gcl_rs_falcon_reg_addr(base, GCL_RS_FALCON_REG_HWCFG2),
			     GCL_RS_FALCON_HWCFG2_MEM_SCRUBBING_BIT, 0, 1000000, true, NULL);
	if (ret)
		return ret;
	if (falcon_r(io, base, GCL_RS_FALCON_REG_HWCFG2, &hwcfg) || inaccessible(hwcfg))
		return -EIO;
	dev_dbg(io->dev, "engine reset released: phase=%s base=%#x engine=%#x hwcfg2=%#x\n",
		phase, base, engine, hwcfg);
	if (hwcfg_out)
		*hwcfg_out = hwcfg;
	return 0;
}

int gu_falcon_reset(const struct gu_falcon_io *io, const struct gu_falcon_engine *eng,
		    struct gu_falcon_evidence *evidence)
{
	u32 hwcfg, bcr, chip;
	int ret;

	memset(evidence, 0, sizeof(*evidence));
	dev_dbg(io->dev, "Falcon reset begin: base=%#x\n", eng->base);
	ret = gu_falcon_poll(io, gcl_rs_falcon_reg_addr(eng->base, GCL_RS_FALCON_REG_HWCFG2),
			     GCL_RS_FALCON_HWCFG2_RESET_READY_BIT,
			     GCL_RS_FALCON_HWCFG2_RESET_READY_BIT, 1000, false, NULL);
	if (ret && ret != -ETIMEDOUT)
		return ret;
	if (ret)
		dev_dbg(io->dev, "Falcon pre-reset timeout tolerated per HW bug 3419321\n");
	ret = gu_falcon_engine_reset(io, eng->base, "pre-launch", &hwcfg, evidence);
	if (ret)
		return ret;
	if (gcl_rs_falcon_has_riscv(hwcfg)) {
		if (falcon_r(io, eng->falcon2, GCL_RS_RISCV_REG_BCR_CTRL, &bcr) || inaccessible(bcr))
			return -ENODEV;
		if (gcl_rs_falcon_riscv_needs_switch(bcr)) {
			falcon_w(io, eng->falcon2, GCL_RS_RISCV_REG_BCR_CTRL, 0);
			ret = gu_falcon_poll(io, gcl_rs_falcon_reg_addr(eng->falcon2,
									GCL_RS_RISCV_REG_BCR_CTRL),
					     GCL_RS_RISCV_BCR_CTRL_FALCON_MASK,
					     GCL_RS_RISCV_BCR_CTRL_FALCON_EXPECT,
					     1000000, true, NULL);
			if (ret)
				return ret;
		}
	}
	if (falcon_r(io, 0, GCL_RS_FALCON_PMC_BOOT_0, &chip) || inaccessible(chip))
		return -ENODEV;
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_RM, chip);
	dev_dbg(io->dev, "Falcon reset done: base=%#x hwcfg=%#x chip=%#x\n", eng->base, hwcfg, chip);
	return 0;
}

int gu_falcon_dma(const struct gu_falcon_io *io, u32 base, u32 dest, u32 mem_off,
		  dma_addr_t src, u32 size, u32 cmd)
{
	struct gcl_rs_falcon_dma_plan plan;
	u32 cmd_reg = gcl_rs_falcon_reg_addr(base, GCL_RS_FALCON_REG_DMATRFCMD);
	u32 chunk;
	int ret;

	dev_dbg(io->dev, "Falcon DMA: base=%#x dest=%#x offset=%#x src=%#llx size=%#x cmd=%#x\n",
		base, dest, mem_off, (unsigned long long)src, size, cmd);
	if (gcl_rs_falcon_dma_plan(dest, mem_off, (uint64_t)src, size, &plan) != GCL_RS_FALCON_OK)
		return -EINVAL;
	ret = gu_falcon_poll(io, cmd_reg, GCL_RS_FALCON_DMATRFCMD_FULL_BIT, 0, 1000000, true, NULL);
	if (ret)
		return ret;
	falcon_w(io, base, GCL_RS_FALCON_REG_DMATRFBASE, plan.base_lo);
	falcon_w(io, base, GCL_RS_FALCON_REG_DMATRFBASE1, plan.base_hi);
	for (chunk = 0; chunk < plan.chunks; chunk++) {
		ret = gu_falcon_poll(io, cmd_reg, GCL_RS_FALCON_DMATRFCMD_FULL_BIT, 0,
				     1000000, true, NULL);
		if (ret) {
			dev_err(io->dev, "Falcon DMA progress: done=%u total=%u\n",
				chunk * GCL_RS_FALCON_DMA_CHUNK_BYTES, size);
			return ret;
		}
		falcon_w(io, base, GCL_RS_FALCON_REG_DMATRFMOFFS, dest);
		falcon_w(io, base, GCL_RS_FALCON_REG_DMATRFFBOFFS, mem_off);
		falcon_w(io, base, GCL_RS_FALCON_REG_DMATRFCMD, cmd);
		dest += GCL_RS_FALCON_DMA_CHUNK_BYTES;
		mem_off += GCL_RS_FALCON_DMA_CHUNK_BYTES;
	}
	return gu_falcon_poll(io, cmd_reg, GCL_RS_FALCON_DMATRFCMD_IDLE_BIT,
			      GCL_RS_FALCON_DMATRFCMD_IDLE_BIT, 1000000, true, NULL);
}

int gu_falcon_hs(const struct gu_falcon_io *io, const struct gu_falcon_engine *eng,
		 const struct gu_falcon_hs_image *program,
		 struct gu_falcon_evidence *evidence)
{
	struct gcl_rs_falcon_hs_in hs_in = {
		(uint64_t)program->dma, program->code_off, program->code_size,
		program->code_va, program->code_pa, program->os_code_off,
		program->os_code_size, program->data_off, program->data_size,
		program->data_pa, program->sig_dmem, program->engine_mask,
		program->ucode_id
	};
	struct gcl_rs_falcon_hs_plan plan;
	u32 transcfg0 = gcl_rs_falcon_fbif_transcfg_addr(eng->fbif, 0);
	u32 cpuctl_reg = gcl_rs_falcon_reg_addr(eng->base, GCL_RS_FALCON_REG_CPUCTL);
	u32 trans, cpuctl, rc;
	int ret;

	memset(evidence, 0, sizeof(*evidence));
	rc = gcl_rs_falcon_hs_plan(&hs_in, &plan);
	if (rc != GCL_RS_FALCON_OK)
		return falcon_rc_to_errno(rc);

	ret = gu_falcon_reset(io, eng, evidence);
	if (ret)
		return ret;
	ret = gu_falcon_poll(io, cpuctl_reg, GCL_RS_FALCON_CPUCTL_HALTED_BIT, 0, 1000,
			     !program->stale_halt_ok, NULL);
	if (ret && !(ret == -ETIMEDOUT && program->stale_halt_ok))
		return ret;
	if (falcon_r(io, eng->fbif, GCL_RS_FBIF_REG_CTL, &trans) || inaccessible(trans))
		return -EIO;
	falcon_w(io, eng->fbif, GCL_RS_FBIF_REG_CTL, gcl_rs_falcon_fbif_ctl_enable_phys(trans));
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_DMACTL, 0);
	if (io->read(io->context, transcfg0, &trans) || inaccessible(trans))
		return -ENODEV;
	io->write(io->context, transcfg0, gcl_rs_falcon_fbif_transcfg_phys_coh(trans));
	dma_wmb();
	if (program->os_code_size) {
		ret = gu_falcon_dma(io, eng->base, 0, 0, (dma_addr_t)plan.os_code_src,
				    program->os_code_size, plan.os_dma_cmd);
		if (ret)
			return ret;
	}
	ret = gu_falcon_dma(io, eng->base, program->code_pa, program->code_va,
			    (dma_addr_t)plan.code_src, program->code_size, plan.code_dma_cmd);
	if (ret)
		return ret;
	if (program->data_size) {
		ret = gu_falcon_dma(io, eng->base, program->data_pa, 0,
				    (dma_addr_t)plan.data_src, program->data_size,
				    plan.data_dma_cmd);
		if (ret)
			return ret;
	}
	evidence->reloaded = true;
	falcon_w(io, eng->falcon2, GCL_RS_FALCON2_REG_BROM_PARAADDR, plan.brom_paraaddr);
	falcon_w(io, eng->falcon2, GCL_RS_FALCON2_REG_BROM_ENGIDMASK, plan.brom_engidmask);
	falcon_w(io, eng->falcon2, GCL_RS_FALCON2_REG_BROM_CURR_UCODE_ID, plan.brom_curr_ucode_id);
	falcon_w(io, eng->falcon2, GCL_RS_FALCON2_REG_MOD_SEL, plan.brom_mod_sel);
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_BOOTVEC, plan.bootvec);
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_MAILBOX0, program->mailbox0);
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_MAILBOX1, program->mailbox1);
	if (falcon_r(io, eng->base, GCL_RS_FALCON_REG_CPUCTL, &cpuctl) || inaccessible(cpuctl))
		return -EIO;
	dev_dbg(io->dev, "Falcon start: base=%#x cpuctl=%#x code_va=%#x sig_dmem=%#x engine_mask=%#x ucode=%u mailbox=%#x:%#x\n",
		eng->base, cpuctl, program->code_va, program->sig_dmem, program->engine_mask,
		program->ucode_id, program->mailbox1, program->mailbox0);
	evidence->started = true;
	io->write(io->context, gcl_rs_falcon_cpuctl_start_addr(eng->base, cpuctl),
		  GCL_RS_FALCON_CPUCTL_STARTCPU_BIT);
	ret = gu_falcon_poll(io, cpuctl_reg, GCL_RS_FALCON_CPUCTL_HALTED_BIT,
			     GCL_RS_FALCON_CPUCTL_HALTED_BIT, 5000000, true, NULL);
	if (ret)
		return ret;
	evidence->halted = true;
	return 0;
}

int gu_falcon_loader(const struct gu_falcon_io *io, const struct gu_falcon_engine *eng,
		     const struct gu_falcon_loader_image *program,
		     struct gu_falcon_evidence *evidence)
{
	struct gcl_rs_falcon_loader_in ld_in = {
		(uint64_t)program->dma, (uint64_t)program->loader_size,
		program->loader ? 1u : 0u, program->data_off, program->imem_pa,
		program->imem_ns_size, program->imem_sec_pa, program->imem_sec_size,
		program->dmem_size, 0u
	};
	u32 desc[GCL_RS_FALCON_LOADER_DESC_WORDS];
	u32 transcfg4 = gcl_rs_falcon_fbif_transcfg_addr(eng->fbif, 4);
	u32 cpuctl_reg = gcl_rs_falcon_reg_addr(eng->base, GCL_RS_FALCON_REG_CPUCTL);
	u32 hwcfg, trans, ctl, i, dst, rc;
	const u32 *code;
	int ret;

	memset(evidence, 0, sizeof(*evidence));
	if (gcl_rs_falcon_loader_validate(&ld_in) != GCL_RS_FALCON_OK)
		return -EINVAL;
	code = program->loader;
	ret = gu_falcon_reset(io, eng, evidence);
	if (ret)
		return ret;
	if (falcon_r(io, eng->base, GCL_RS_FALCON_REG_CPUCTL, &ctl) || inaccessible(ctl) ||
	    gcl_rs_falcon_cpuctl_is_halted(ctl) ||
	    falcon_r(io, eng->base, GCL_RS_FALCON_REG_HWCFG, &hwcfg) || inaccessible(hwcfg) ||
	    falcon_r(io, eng->base, GCL_RS_FALCON_REG_DMACTL, &trans) || inaccessible(trans))
		return -ENODEV;
	rc = gcl_rs_falcon_loader_imem_dst(hwcfg, &dst);
	if (rc != GCL_RS_FALCON_OK)
		return falcon_rc_to_errno(rc);
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_DMACTL,
		 gcl_rs_falcon_dmactl_disable_ctx_req(trans));
	if (io->read(io->context, transcfg4, &trans) || inaccessible(trans))
		return -ENODEV;
	io->write(io->context, transcfg4, gcl_rs_falcon_fbif_transcfg_phys_coh(trans));
	if (gcl_rs_falcon_loader_pack_desc(&ld_in, desc, GCL_RS_FALCON_LOADER_DESC_WORDS) !=
	    GCL_RS_FALCON_OK)
		return -EINVAL;
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_DMEMC, gcl_rs_falcon_dmemc_cmd(0, 1));
	for (i = 0; i < GCL_RS_FALCON_LOADER_DESC_WORDS; i++)
		falcon_w(io, eng->base, GCL_RS_FALCON_REG_DMEMD, desc[i]);
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_IMEMC, gcl_rs_falcon_imemc_cmd(dst, 1, 0));
	for (i = 0; i < GCL_RS_FALCON_LOADER_CODE_BYTES; i += 4) {
		if (!(i & 255))
			falcon_w(io, eng->base, GCL_RS_FALCON_REG_IMEMT,
				 gcl_rs_falcon_loader_imem_tag(i));
		falcon_w(io, eng->base, GCL_RS_FALCON_REG_IMEMD, code[i / 4]);
	}
	evidence->reloaded = true;
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_BOOTVEC, GCL_RS_FALCON_LOADER_BOOTVEC);
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_MAILBOX0, 0);
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_MAILBOX1, 0);
	dma_wmb();
	evidence->started = true;
	io->write(io->context, gcl_rs_falcon_cpuctl_start_addr(eng->base, ctl),
		  GCL_RS_FALCON_CPUCTL_STARTCPU_BIT);
	ret = gu_falcon_poll(io, cpuctl_reg, GCL_RS_FALCON_CPUCTL_HALTED_BIT,
			     GCL_RS_FALCON_CPUCTL_HALTED_BIT, 5000000, true, NULL);
	evidence->halted = !ret;
	return ret;
}

static void falcon_pio_imem(const struct gu_falcon_io *io, u32 base, const u32 *image,
			    u32 offset, u32 size, bool secure)
{
	u32 i;

	falcon_w(io, base, GCL_RS_FALCON_REG_IMEMC,
		 gcl_rs_falcon_imemc_cmd(offset, 1, secure ? 1u : 0u));
	for (i = 0; i < size; i += 4) {
		if (!(i & 255))
			falcon_w(io, base, GCL_RS_FALCON_REG_IMEMT,
				 gcl_rs_falcon_imem_tag(offset + i));
		falcon_w(io, base, GCL_RS_FALCON_REG_IMEMD, image[(offset + i) / 4]);
	}
}

int gu_falcon_direct(const struct gu_falcon_io *io, const struct gu_falcon_engine *eng,
		     const struct gu_falcon_direct_image *program,
		     struct gu_falcon_evidence *evidence)
{
	const u32 *image = program->words;
	u32 cpuctl_reg = gcl_rs_falcon_reg_addr(eng->base, GCL_RS_FALCON_REG_CPUCTL);
	u32 i, ctl;
	int ret;

	memset(evidence, 0, sizeof(*evidence));
	ret = gu_falcon_reset(io, eng, evidence);
	if (ret)
		return ret;
	ret = gu_falcon_poll(io, cpuctl_reg, GCL_RS_FALCON_CPUCTL_HALTED_BIT, 0, 1000, true, NULL);
	if (ret)
		return ret;
	if (falcon_r(io, eng->base, GCL_RS_FALCON_REG_DMACTL, &ctl) || inaccessible(ctl))
		return -ENODEV;
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_DMACTL,
		 gcl_rs_falcon_dmactl_disable_ctx_req(ctl));
	falcon_pio_imem(io, eng->base, image, program->os_code_off, program->os_code_size, false);
	falcon_pio_imem(io, eng->base, image, program->app_code_off, program->app_code_size, true);
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_DMEMC, gcl_rs_falcon_dmemc_cmd(0, 1));
	for (i = 0; i < program->os_data_size; i += 4)
		falcon_w(io, eng->base, GCL_RS_FALCON_REG_DMEMD, image[(program->os_data_off + i) / 4]);
	evidence->reloaded = true;
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_BOOTVEC, 0);
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_MAILBOX0, program->mailbox0);
	falcon_w(io, eng->base, GCL_RS_FALCON_REG_MAILBOX1, program->mailbox1);
	if (falcon_r(io, eng->base, GCL_RS_FALCON_REG_CPUCTL, &ctl) || inaccessible(ctl))
		return -ENODEV;
	dma_wmb();
	evidence->started = true;
	io->write(io->context, gcl_rs_falcon_cpuctl_start_addr(eng->base, ctl),
		  GCL_RS_FALCON_CPUCTL_STARTCPU_BIT);
	ret = gu_falcon_poll(io, cpuctl_reg, GCL_RS_FALCON_CPUCTL_HALTED_BIT,
			     GCL_RS_FALCON_CPUCTL_HALTED_BIT, 5000000, true, NULL);
	evidence->halted = !ret;
	return ret;
}
