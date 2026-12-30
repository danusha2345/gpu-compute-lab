// SPDX-License-Identifier: GPL-2.0-only
/*
 * Thin OS MMIO/DMA/PCI wrapper for the pre-driver V67 GPU unlock transaction.
 * All pure state-machine, register-table, layout, FWSEC/Booter/Radix bounds,
 * and pre/post-FLR verification logic lives in freestanding no_std Rust:
 *   - kernel/unlock_fsm.rs    (gcl_rs_ufsm_*)
 *   - kernel/unlock_610_rs.rs (gcl_rs_u610_*)
 * Shared verbatim between win/gcl_kmdf/gpu_unlock/unlock_610.c and
 * linux/kmd/gpu_unlock/unlock_610.c.
 */
#include <linux/version.h>
#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 0, 0)
#include <linux/aperture.h>
#else
#include <linux/fb.h>
#endif
#include <linux/delay.h>
#include <linux/dma-mapping.h>
#include <linux/firmware.h>
#include <linux/io.h>
#include <linux/module.h>
#include <linux/pci.h>
#include <linux/slab.h>
#include <linux/timekeeping.h>

#include "diagnostic.h"
#include "falcon.h"
#include "gfw_eval.h"
#include "prep_610.h"
#include "recipes.h"
#include "registers.h"
#include "unlock_610.h"
#include "vbios_610.h"
#include "../../../kernel/gcl_rs.h"
#if defined(__has_include)
#if __has_include("../../../kernel/gpu_unlock_gates.h")
#include "../../../kernel/gpu_unlock_gates.h"
#elif __has_include("../gpu_unlock_gates.h")
#include "../gpu_unlock_gates.h"
#endif
#endif
#ifndef GCL_RS_GPU_UNLOCK_GATES_H
#define GCL_RS_GPU_UNLOCK_GATES_H
#define GCL_RS_UGATE_OK                     0u
#define GCL_RS_UGATE_TPC_FAMILY_AMPERE_ADA  2u
struct gcl_rs_ugate_quadro_plan {
	uint32_t supported;
	uint32_t can_write;
	uint32_t reason;
	uint32_t arch;
	uint32_t feat_plm_reg;
	uint32_t quadro_reg;
	uint32_t readout_reg;
	uint32_t master_dis_reg;
	uint32_t write_val;
};
struct gcl_rs_ugate_tpc_regs {
	uint32_t supported;
	uint32_t family_kind;
	uint32_t plm_reg;
	uint32_t gpc_ovr_base;
	uint32_t gpc_ovr_stride;
	uint32_t ctrl_opt_tpc_base;
	uint32_t ctrl_opt_tpc_stride;
	uint32_t status_opt_tpc_base;
	uint32_t status_opt_tpc_stride;
	uint32_t en_sw_override_reg;
	uint32_t opt_tpc_gpc0_dis_reg;
	uint32_t max_gpcs;
};
extern uint32_t gcl_rs_ugate_quadro_regs(uint32_t boot0, struct gcl_rs_ugate_quadro_plan *out);
extern uint32_t gcl_rs_ugate_quadro_plan(uint32_t boot0, uint32_t feat_plm_val,
					 uint32_t master_dis_val,
					 struct gcl_rs_ugate_quadro_plan *out);
extern uint32_t gcl_rs_ugate_quadro_verify(uint32_t quadro_after, uint32_t readout_after);
extern uint32_t gcl_rs_ugate_tpc_regs(uint32_t boot0, struct gcl_rs_ugate_tpc_regs *out);
extern uint32_t gcl_rs_ugate_tpc_safe_mask(uint32_t reconf_mask, uint32_t defective_mask,
					   uint32_t disable_cp_mask, uint32_t status_disabled_mask);
#endif

static bool gu_unlock_quadro = true;
#if !defined(_WIN32) && !defined(_WIN64)
module_param_named(unlock_quadro, gu_unlock_quadro, bool, 0644);
MODULE_PARM_DESC(unlock_quadro, "Enable Quadro hardware graphics unlock while FEAT_OVR_PLM is open (default: 1)");
#endif

/* Freestanding Rust FFI from kernel/unlock_610_rs.rs */
#define GCL_RS_U610_USE_ASSETS_ERR 10u
extern uint32_t gcl_rs_u610_bar_bounds_ok(uint64_t bar_len, uint32_t offset, uint32_t width);
extern uint32_t gcl_rs_u610_check_bar0_window(uint64_t bar_len);
extern uint32_t gcl_rs_u610_boot_state_offsets(uint32_t *out_offsets, uint32_t max_count);
extern uint32_t gcl_rs_u610_fuse_reg_offset(uint32_t is_gsp, uint32_t ucode_id, uint32_t *out_offset);
extern uint32_t gcl_rs_u610_prom_map_len(uint64_t bar_len, size_t *out_len);
extern uint32_t gcl_rs_u610_eval_claim_bme(uint16_t cmd, uint32_t resume, uint16_t *out_new_cmd,
					   uint16_t *out_orig_cmd, uint32_t *out_need_clear);
extern uint32_t gcl_rs_u610_check_bme_cleared(uint16_t cmd);
extern uint32_t gcl_rs_u610_check_bme_enabled(uint16_t cmd);
extern uint32_t gcl_rs_u610_check_suspended_cmd(uint16_t cmd);
extern uint32_t gcl_rs_u610_verify_cmd_restored(uint16_t now, uint16_t original);
extern uint32_t gcl_rs_u610_radix_total_pages(uint64_t table_pages, uint64_t leaf_pages, uint32_t *out_total);
extern uint32_t gcl_rs_u610_booter_sig_offset(uint32_t image_bytes, size_t *out_sig_off);
extern uint32_t gcl_rs_u610_fwsec_v3_sig_copy(uint32_t data_off, uint32_t pkc_off, uint32_t image_size,
					      uint32_t sig_off, uint32_t sig_at, size_t rom_len,
					      size_t *out_dst_off, size_t *out_src_off);
extern uint32_t gcl_rs_u610_check_boot_entry(uint32_t state, uint32_t master, uint32_t firmware_started);
extern uint32_t gcl_rs_u610_post_flr_gfw_should_read_boot(uint32_t plm);
extern uint32_t gcl_rs_u610_post_flr_gfw_any_inaccessible(uint32_t plm, uint32_t boot, uint32_t cpuctl);
extern uint32_t gcl_rs_u610_check_frts_restored(uint32_t lo, uint32_t hi, uint32_t expected_lo, uint32_t expected_hi);
extern uint32_t gcl_rs_u610_eval_selector_pre(uint32_t value);
extern uint32_t gcl_rs_u610_eval_selector_post(uint32_t value, uint32_t unlock);
extern uint32_t gcl_rs_u610_priv_attempt_plan(size_t write_index, uint32_t attempt,
					      uint32_t invocation_halted, uint32_t *out_need_frts_restore);
extern uint32_t gcl_rs_u610_check_entry_assets(uint32_t has_recipe, uint32_t has_family,
					       uint32_t has_assets, uint32_t assets_prepared,
					       int32_t assets_error, uint32_t has_booter,
					       uint32_t has_booter_fw, uint32_t has_payload,
					       uint32_t payload_ok, uint32_t needs_loader,
					       uint32_t has_loader);
extern uint32_t gcl_rs_u610_wpr2_hi_active(uint32_t wpr_hi);
extern uint32_t gcl_rs_u610_prom_sig_u16(uint8_t b0, uint8_t b1);

enum gu_lifecycle { GU_ALLOCATED, GU_PUBLISHED, GU_ACTIVE, GU_STOCK, GU_QUIESCED };

#ifdef C_ASSERT
C_ASSERT(GU_ALLOCATED == GCL_RS_UFSM_STATE_ALLOCATED);
C_ASSERT(GU_PUBLISHED == GCL_RS_UFSM_STATE_PUBLISHED);
C_ASSERT(GU_ACTIVE == GCL_RS_UFSM_STATE_ACTIVE);
C_ASSERT(GU_STOCK == GCL_RS_UFSM_STATE_STOCK);
C_ASSERT(GU_QUIESCED == GCL_RS_UFSM_STATE_QUIESCED);
C_ASSERT(GU_PAYLOAD_HALT_RESET_PLM == GCL_RS_UFSM_COMPLETION_HALT_RESET_PLM);
C_ASSERT(GU_PAYLOAD_HALT_RESET_PLM_ECHO == GCL_RS_UFSM_COMPLETION_ECHO);
C_ASSERT(GU_PAYLOAD_HALT_RESET_PLM_MARKER == GCL_RS_UFSM_COMPLETION_MARKER);
C_ASSERT(GU_PAYLOAD_HALT_RESET_PLM_ZERO == GCL_RS_UFSM_COMPLETION_ZERO);
C_ASSERT(sizeof(struct gcl_rs_ufsm_plm_fields) == 20);
C_ASSERT(sizeof(struct gcl_rs_ufsm_fwsec_result) == 16);
C_ASSERT(sizeof(struct gcl_rs_ufsm_boot_eval_in) == 64);
C_ASSERT(sizeof(struct gcl_rs_ufsm_boot_eval_out) == 16);
C_ASSERT(sizeof(struct gcl_rs_ufsm_quiesce_in) == 32);
C_ASSERT(sizeof(struct gcl_rs_ugate_quadro_plan) == 36);
C_ASSERT(sizeof(struct gcl_rs_ugate_tpc_regs) == 48);
#endif

static int ufsm_rc_to_errno(u32 rc)
{
	switch (rc) {
	case GCL_RS_UFSM_OK: return 0;
	case GCL_RS_UFSM_ERR_ENODEV: return -ENODEV;
	case GCL_RS_UFSM_ERR_EIO: return -EIO;
	case GCL_RS_UFSM_ERR_EBUSY: return -EBUSY;
	case GCL_RS_UFSM_ERR_EALREADY: return -EALREADY;
	case GCL_RS_UFSM_ERR_ERANGE: return -ERANGE;
	case GCL_RS_UFSM_ERR_EOPNOTSUPP: return -EOPNOTSUPP;
	case GCL_RS_UFSM_ERR_EPROTO: return -EPROTO;
	default: return -EINVAL;
	}
}

struct unlock_transaction_page { void *cpu; dma_addr_t dma; };
struct unlock_dma { void *cpu; dma_addr_t dma; size_t size; };

struct unlock_transaction_work {
	struct pci_dev *pdev;
	bool resume;
	u8 __iomem *bar;
	resource_size_t bar_len;
	u16 original_cmd;
	bool cmd_valid, enabled, region, master;
	const struct gpu_unlock_610_firmware *bundle;
	const struct gpu_unlock_610_booter *booter;
	const struct gu_payload *payload;
	const struct firmware *loader_fw;
	u64 usable_fb, vga_base, frts_size;
	struct gpu_unlock_layout_out layout;
	struct unlock_transaction_page *pages;
	u32 page_count, pages_allocated;
	struct unlock_dma boot, booter_buf, buffer, stock, meta, fwsec;
	u64 *streaming_ptr;
	u64 streaming_before, coherent_before;
	bool coherent_set;
	enum gu_lifecycle state;
	const struct gu_card *card;
	size_t write_index;
	unsigned int attempt;
	u32 frts_lo, frts_hi;
	bool frts_saved, invocation_halted, firmware_started, retained, error_reported;
	u32 bars[6];
	u32 last_offset, last_value;
	bool last_valid;
	u32 last_pci_offset, last_pci_value;
	int last_pci_error;
	bool last_pci_cap;
	u32 target_addr, target_value;
};

struct gu_boot_state {
	union {
		struct {
			u32 ctl, engine, reset_plm, mailbox0, mailbox1;
			u32 acr, csberr, fhstate, wpr_lo, wpr_hi;
		};
		u32 regs[10];
	};
	bool ok;
};

static void gu_snapshot(struct unlock_transaction_work *work, const char *fn, unsigned int line, int err);

static int unlock_transaction_result(struct unlock_transaction_work *work, int err,
				     const char *fn, unsigned int line)
{
	if (err && !work->error_reported) {
		work->error_reported = true;
		gu_snapshot(work, fn, line, err);
	}
	return err;
}
#define GU_RESULT(result) unlock_transaction_result(work, (result), __func__, __LINE__)

static int diag_pci_word(struct unlock_transaction_work *work, bool cap, int off, u16 *val)
{
	int ret;
	*val = 0xffff;
	ret = cap ? pcie_capability_read_word(work->pdev, off, val) :
		    pci_read_config_word(work->pdev, off, val);
	work->last_pci_cap = cap;
	work->last_pci_offset = off;
	work->last_pci_value = *val;
	work->last_pci_error = ret;
	return ret;
}

static int diag_pci_dword(struct unlock_transaction_work *work, bool cap, int off, u32 *val)
{
	int ret;
	*val = ~0u;
	ret = cap ? pcie_capability_read_dword(work->pdev, off, val) :
		    pci_read_config_dword(work->pdev, off, val);
	work->last_pci_cap = cap;
	work->last_pci_offset = off;
	work->last_pci_value = *val;
	work->last_pci_error = ret;
	return ret;
}

static u32 pci_identity(const struct pci_dev *pdev)
{
	return gcl_rs_ufsm_pci_identity(pdev->vendor, pdev->device);
}

static void *diag_dma_alloc(struct unlock_transaction_work *work, const char *name,
			    size_t size, dma_addr_t *dma, gfp_t flags)
{
	void *mem = dma_alloc_coherent(&work->pdev->dev, size, dma, flags);
	if (!mem)
		dev_err(&work->pdev->dev,
			"DMA allocation failed: asset=%s bytes=%zu pages_allocated=%u requested=%u\n",
			name, size, work->pages_allocated, work->page_count);
	return mem;
}

static int check_devres_empty(struct unlock_transaction_work *work, const char *phase)
{
	struct device *dev = &work->pdev->dev;
	unsigned long flags;
	bool empty;

	spin_lock_irqsave(&dev->devres_lock, flags);
	empty = list_empty(&dev->devres_head);
	spin_unlock_irqrestore(&dev->devres_lock, flags);
	dev_dbg(dev, "driver probe resources: phase=%s empty=%u\n", phase, empty);
	return GU_RESULT(empty ? 0 : -EBUSY);
}

static int read_bar(struct unlock_transaction_work *work, u32 off, u32 *val)
{
	work->last_offset = off;
	work->last_valid = false;
	if (!work->bar || !gcl_rs_u610_bar_bounds_ok((u64)work->bar_len, off, 4))
		return GU_RESULT(-EINVAL);
	*val = readl(work->bar + off);
	work->last_value = *val;
	work->last_valid = true;
	return 0;
}

static void write_bar(struct unlock_transaction_work *work, u32 off, u32 val)
{
	writel(val, work->bar + off);
}

static int transport_read(void *ctx, u32 off, u32 *val) { return read_bar(ctx, off, val); }
static void transport_write(void *ctx, u32 off, u32 val) { write_bar(ctx, off, val); }

static struct gu_falcon_io falcon_io(struct unlock_transaction_work *work)
{
	return (struct gu_falcon_io) {
		.dev = &work->pdev->dev, .context = work,
		.read = transport_read, .write = transport_write,
	};
}

static u32 booter_image_bytes(const struct gpu_unlock_booter_hdr *hdr)
{
	return gcl_rs_ufsm_booter_image_bytes(hdr->os_data_off, hdr->os_data_size);
}

static void gu_read_boot_state(struct unlock_transaction_work *work, struct gu_boot_state *state)
{
	u32 offs[10], i;

	memset(state, 0, sizeof(*state));
	if (!work->bar || gcl_rs_u610_boot_state_offsets(offs, 10) != 10)
		return;
	state->ok = true;
	for (i = 0; i < 10; i++)
		if (read_bar(work, offs[i], &state->regs[i]))
			state->ok = false;
}

static void gu_snapshot(struct unlock_transaction_work *work, const char *fn, unsigned int line, int err)
{
	const char *family = (work->card && work->card->family) ? work->card->family->name : "?";
	const char *payload = work->payload ? work->payload->name : "?";
	struct gu_boot_state b;
	u32 last_off = work->last_offset, last_val = work->last_value;
	bool last_valid = work->last_valid, last_pci_cap = work->last_pci_cap;
	u32 last_pci_off = work->last_pci_offset, last_pci_val = work->last_pci_value;
	int last_pci_err = work->last_pci_error;
	u32 feat = 0, wpr_cfg = 0, wpr = 0, lock = 0, ss0 = 0, ss1 = 0;
	u16 command = 0xffff, devsta = 0xffff;
	u64 start = 0, end = 0;
	u32 dma_now = work->streaming_ptr ? (u32)*work->streaming_ptr : 0;
	u32 coherent_now = (u32)work->pdev->dev.coherent_dma_mask;
	struct gcl_rs_ufsm_plm_fields pf = { 0 };

	gu_read_boot_state(work, &b);
	if (work->card && work->card->family) {
		read_bar(work, work->card->family->feat_plm, &feat);
		read_bar(work, work->card->family->feat_ss0, &ss0);
		read_bar(work, work->card->family->feat_ss1, &ss1);
	}
	read_bar(work, GU_WPR_CFG_PLM_OFFSET, &wpr_cfg);
	read_bar(work, GU_WPR_PLM_OFFSET, &wpr);
	read_bar(work, GU_MMU_LOCK_CFG_PLM_OFFSET, &lock);
	diag_pci_word(work, false, PCI_COMMAND, &command);
	diag_pci_word(work, true, PCI_EXP_DEVSTA, &devsta);
	gcl_rs_ufsm_wpr2_decode(b.wpr_lo, b.wpr_hi, &start, &end);
	gcl_rs_ufsm_decode_plm(feat, &pf);

	dev_err(&work->pdev->dev,
		"gpu_unlock: failure %s:%u error=%d family=%s payload=%s state=%u index=%zu attempt=%u target=%#x value=%#x last_mmio=%#x:%#x valid=%u bar=%u\n",
		fn, line, err, family, payload, work->state, work->write_index, work->attempt,
		work->target_addr, work->target_value, last_off, last_val, last_valid, !!work->bar);
	dev_err(&work->pdev->dev,
		"gpu_unlock: boot reset_plm=%#x ctl=%#x engine=%#x fhstate=%#x mbox=%#x:%#x acr=%#x csberr=%#x ok=%u\n",
		b.reset_plm, b.ctl, b.engine, b.fhstate, b.mailbox1, b.mailbox0, b.acr, b.csberr, b.ok);
	dev_err(&work->pdev->dev,
		"gpu_unlock: wpr2 lo=%#x hi=%#x start=%#llx end=%#llx frts=%#x:%#x saved=%u\n",
		b.wpr_lo, b.wpr_hi, (unsigned long long)start, (unsigned long long)end,
		work->frts_lo, work->frts_hi, work->frts_saved);
	dev_err(&work->pdev->dev,
		"gpu_unlock: plm feat=%#x rd=%#x wr=%#x src=%#x rv=%u wv=%u wpr_cfg=%#x wpr=%#x lock=%#x ss0=%#x ss1=%#x\n",
		feat, pf.rd, pf.wr, pf.src, pf.rv, pf.wv, wpr_cfg, wpr, lock, ss0, ss1);
	dev_err(&work->pdev->dev,
		"gpu_unlock: pci cmd=%#x original=%#x pm=%d devsta=%#x trpnd=%u bars=%#x,%#x,%#x,%#x,%#x,%#x last_pci=%u:%#x:%#x:%d\n",
		command, work->original_cmd, work->pdev->current_state, devsta,
		!!(devsta & PCI_EXP_DEVSTA_TRPND), work->bars[0], work->bars[1], work->bars[2],
		work->bars[3], work->bars[4], work->bars[5], last_pci_cap, last_pci_off,
		last_pci_val, last_pci_err);
	dev_err(&work->pdev->dev,
		"gpu_unlock: resources retained=%u pages=%u/%u dma_saved=%#llx/%#llx dma_now=%#x/%#x firmware_started=%u master=%u quiesced=%u\n",
		work->retained, work->pages_allocated, work->page_count,
		(unsigned long long)work->streaming_before, (unsigned long long)work->coherent_before,
		dma_now, coherent_now, work->firmware_started, work->master, work->state == GU_QUIESCED);
}

static int alloc_dma(struct unlock_transaction_work *work, const char *name,
		     struct unlock_dma *buf, size_t size)
{
	buf->cpu = diag_dma_alloc(work, name, size, &buf->dma, GFP_KERNEL);
	if (!buf->cpu)
		return -ENOMEM;
	buf->size = size;
	return 0;
}

static void free_dma(struct device *dev, struct unlock_dma *buf)
{
	if (!buf->cpu)
		return;
	dma_free_coherent(dev, buf->size, buf->cpu, buf->dma);
	*buf = (struct unlock_dma){ };
}

static int patch_booter(struct unlock_transaction_work *work)
{
	const struct gpu_unlock_booter_hdr *hdr = &work->booter->hdr;
	const u8 *data = work->booter->fw->data;
	u32 image = booter_image_bytes(hdr), fuse_reg = 0, fuse_raw = 0, fuse_ver;
	size_t sig_off = 0;

	if (gcl_rs_u610_fuse_reg_offset(0, hdr->ucode_id, &fuse_reg) != GCL_RS_UFSM_OK ||
	    read_bar(work, fuse_reg, &fuse_raw) ||
	    gcl_rs_u610_booter_sig_offset(image, &sig_off) != GCL_RS_UFSM_OK)
		return GU_RESULT(-EIO);
	fuse_ver = gpu_unlock_fuse_version(fuse_raw);
	dev_dbg(&work->pdev->dev, "Booter signature: fuse_raw=%#x version=%u signatures=%u size=%u\n",
		fuse_raw, fuse_ver, hdr->num_sigs, hdr->sig_bytes);
	return GU_RESULT(gpu_unlock_booter_patch(work->booter_buf.cpu, image, hdr,
						 data + sig_off, hdr->sig_bytes, fuse_ver));
}

static void free_coherent(struct unlock_transaction_work *work)
{
	struct unlock_dma *bufs[] = {
		&work->boot, &work->fwsec, &work->booter_buf,
		&work->buffer, &work->stock, &work->meta,
	};
	u32 i;

	for (i = 0; i < work->pages_allocated; i++)
		dma_free_coherent(&work->pdev->dev, GU_RADIX_PAGE,
				  work->pages[i].cpu, work->pages[i].dma);
	kvfree(work->pages);
	work->pages = NULL;
	work->pages_allocated = 0;
	for (i = 0; i < ARRAY_SIZE(bufs); i++)
		free_dma(&work->pdev->dev, bufs[i]);
}

static int unlock_transaction_unwind(struct unlock_transaction_work *work)
{
	u16 now, want;
	int ret = 0;

	if (gcl_rs_ufsm_should_retain_dma(work->firmware_started ? 1u : 0u, (u32)work->state)) {
		pci_clear_master(work->pdev);
		work->master = false;
		work->retained = true;
		ret = diag_pci_word(work, false, PCI_COMMAND, &now);
		dev_err(&work->pdev->dev,
			"handover refused: incomplete transaction; BME_off=%u command=%#x config_result=%d; BAR ownership and DMA buffers retained until power off\n",
			!ret && now != 0xffff && !(now & PCI_COMMAND_MASTER), now, ret);
		return GU_RESULT(-EBUSY);
	}
	if (work->master) { pci_clear_master(work->pdev); work->master = false; }
	if (work->bar) { pci_iounmap(work->pdev, work->bar); work->bar = NULL; }
	if (work->region) { pci_release_region(work->pdev, 0); work->region = false; }
	if (work->enabled) { pci_disable_device(work->pdev); work->enabled = false; }
	free_coherent(work);
	if (!work->resume && check_devres_empty(work, "handoff"))
		ret = -EBUSY;
	if (work->streaming_ptr) {
		if (work->pdev->dev.dma_mask != work->streaming_ptr)
			return GU_RESULT(-EIO);
		if (dma_set_mask(&work->pdev->dev, work->streaming_before) ||
		    *work->streaming_ptr != work->streaming_before)
			ret = -EIO;
	}
	if (work->coherent_set &&
	    (dma_set_coherent_mask(&work->pdev->dev, work->coherent_before) ||
	     work->pdev->dev.coherent_dma_mask != work->coherent_before))
		ret = -EIO;
	if (!work->cmd_valid)
		return GU_RESULT(ret);
	if (diag_pci_word(work, false, PCI_COMMAND, &now) || now == 0xffff)
		return GU_RESULT(-ENODEV);
	want = gpu_unlock_command_restore(work->original_cmd, now);
	if (want != now && pci_write_config_word(work->pdev, PCI_COMMAND, want))
		return GU_RESULT(-EIO);
	if (work->resume && (want & PCI_COMMAND_MASTER))
		pci_set_master(work->pdev);
	if (diag_pci_word(work, false, PCI_COMMAND, &now) ||
	    gcl_rs_u610_verify_cmd_restored(now, work->original_cmd) != GCL_RS_UFSM_OK)
		return GU_RESULT(-EIO);
	return GU_RESULT(ret);
}

static int unlock_transaction_layout(struct unlock_transaction_work *work)
{
	struct gcl_rs_ufsm_layout_decoded dec = { 0 };
	struct gpu_unlock_layout_in input = { };
	u32 mb, vga, lo, hi, plm, rc;
	int ret;

	if (work->card->family->turing_layout) {
		ktime_t deadline = ktime_add_us(ktime_get(), 3000000);
		u32 range = 0, vga_reg = 0;

		for (;;) {
			if (read_bar(work, GU_TU102_FB_RANGE_OFFSET, &range) ||
			    read_bar(work, GU_VGA_WORKSPACE_BASE_OFFSET, &vga_reg))
				return GU_RESULT(-ENODEV);
			if (gcl_rs_ufsm_turing_fb_range_ready(range))
				break;
			if (ktime_compare(ktime_get(), deadline) >= 0) {
				dev_err(&work->pdev->dev, "layout rejected: Turing FB range not ready (%#x)\n", range);
				return GU_RESULT(-ETIMEDOUT);
			}
			usleep_range(20000, 21000);
		}
		rc = gcl_rs_ufsm_decode_turing_layout(range, vga_reg,
						      work->bundle->boot_desc.image_size,
						      work->bundle->image_span.size, &dec);
		if (rc != GCL_RS_UFSM_OK) {
			dev_err(&work->pdev->dev, "layout rejected: Turing FB/VGA out of range\n");
			return GU_RESULT(ufsm_rc_to_errno(rc));
		}
	} else {
		if (read_bar(work, GU_GFW_FB_SIZE_OFFSET, &mb) ||
		    read_bar(work, GU_VGA_WORKSPACE_BASE_OFFSET, &vga) ||
		    read_bar(work, GU_MMU_LOCK_CFG_PLM_OFFSET, &plm) ||
		    read_bar(work, GU_MMU_LOCK_ADDR_LO_OFFSET, &lo) ||
		    read_bar(work, GU_MMU_LOCK_ADDR_HI_OFFSET, &hi))
			return GU_RESULT(-ENODEV);
		rc = gcl_rs_ufsm_decode_ampere_layout(mb, vga, plm, lo, hi,
						      work->bundle->boot_desc.image_size,
						      work->bundle->image_span.size, &dec);
		if (rc != GCL_RS_UFSM_OK) {
			dev_err(&work->pdev->dev, "layout rejected: FB/VGA/MMU decode failed (%u)\n", rc);
			return GU_RESULT(ufsm_rc_to_errno(rc));
		}
	}
	input.usable_fb = dec.layout_in.usable_fb;
	input.vga_base = dec.layout_in.vga_base;
	input.mmu_lock_valid = dec.layout_in.mmu_lock_valid != 0;
	input.mmu_lock_low = dec.layout_in.mmu_lock_low;
	input.frts_size = dec.layout_in.frts_size;
	input.boot_size = dec.layout_in.boot_size;
	input.image_size = dec.layout_in.image_size;
	input.nonwpr_size = dec.layout_in.nonwpr_size;
	input.heap_request = dec.layout_in.heap_request;
	ret = gpu_unlock_layout(&input, &work->layout);
	if (ret) {
		dev_err(&work->pdev->dev, "layout rejected: reservation calculation (%d)\n", ret);
		return GU_RESULT(ret);
	}
	rc = gcl_rs_ufsm_check_scrub_floor(work->card->family->turing_layout ? 1u : 0u,
					   input.usable_fb, work->layout.nonwpr_start);
	if (rc != GCL_RS_UFSM_OK) {
		dev_err(&work->pdev->dev, "layout rejected: reservations below pre-scrubbed top 256 MiB\n");
		return GU_RESULT(ufsm_rc_to_errno(rc));
	}
	work->usable_fb = input.usable_fb;
	work->vga_base = input.vga_base;
	work->frts_size = input.frts_size;
	dev_info(&work->pdev->dev,
		 "gpu_unlock: stage=layout fb=%#llx vga=%#llx frts=%#llx wpr=%#llx..%#llx boot=%#llx gsp=%#llx heap=%#llx\n",
		 (unsigned long long)work->usable_fb, (unsigned long long)work->vga_base,
		 (unsigned long long)work->frts_size, (unsigned long long)work->layout.wpr_start,
		 (unsigned long long)work->layout.wpr_end, (unsigned long long)work->layout.boot_offset,
		 (unsigned long long)work->layout.gsp_offset, (unsigned long long)work->layout.heap_offset);
	return 0;
}

static int unlock_transaction_radix(struct unlock_transaction_work *work)
{
	const struct gpu_unlock_radix_plan *r = &work->bundle->radix;
	u64 *addresses;
	u32 i, level, first = 0, rc;
	int ret = 0;

	rc = gcl_rs_u610_radix_total_pages(r->table_pages, r->pages[3], &work->page_count);
	if (rc != GCL_RS_UFSM_OK)
		return GU_RESULT(ufsm_rc_to_errno(rc));
	work->pages = kvcalloc(work->page_count, sizeof(*work->pages), GFP_KERNEL);
	addresses = kvcalloc(work->page_count, sizeof(*addresses), GFP_KERNEL);
	if (!work->pages || !addresses) {
		kvfree(addresses);
		return GU_RESULT(-ENOMEM);
	}
	for (i = 0; i < work->page_count; i++) {
		struct unlock_transaction_page *page = &work->pages[i];

		page->cpu = diag_dma_alloc(work, "radix-page", GU_RADIX_PAGE, &page->dma, GFP_KERNEL);
		if (!page->cpu) { ret = -ENOMEM; goto out; }
		work->pages_allocated++;
		addresses[i] = page->dma;
		memset(page->cpu, 0, GU_RADIX_PAGE);
		if (i >= r->table_pages) {
			u64 offset = 0;
			size_t n = 0;
			rc = gcl_rs_ufsm_radix_leaf_slice(r->table_pages, i,
							  work->bundle->image_span.size, &offset, &n);
			if (rc != GCL_RS_UFSM_OK) { ret = ufsm_rc_to_errno(rc); goto out; }
			memcpy(page->cpu, work->bundle->gsp->data + work->bundle->image_span.offset + offset, n);
		}
	}
	for (level = 0; level < 3; level++) {
		u32 child = first + (u32)r->pages[level];
		for (i = 0; i < r->pages[level]; i++) {
			u32 at = 0, n = 0;
			rc = gcl_rs_ufsm_radix_child_slice(r->pages, level, i, &at, &n);
			if (rc != GCL_RS_UFSM_OK) { ret = ufsm_rc_to_errno(rc); goto out; }
			ret = gpu_unlock_radix_page(work->pages[first + i].cpu, addresses + child + at, n);
			if (ret) goto out;
		}
		first = child;
	}
out:
	kvfree(addresses);
	return GU_RESULT(ret);
}

static int unlock_transaction_claim(struct unlock_transaction_work *work)
{
	u16 command, new_cmd = 0, orig_cmd = 0, pmcsr = 0xffff;
	u32 cap = 0, need_clear = 0, rc;
	bool pmcsr_ok = false, devcap_ok = false;
	unsigned int i;
	int ret;

	if (work->pdev->pm_cap)
		pmcsr_ok = !diag_pci_word(work, false, work->pdev->pm_cap + PCI_PM_CTRL, &pmcsr);
	if (pci_is_pcie(work->pdev))
		devcap_ok = !diag_pci_dword(work, true, PCI_EXP_DEVCAP, &cap);
	rc = gcl_rs_ufsm_check_claim_power_flr(
		work->pdev->current_state == PCI_D0 ? 1u : 0u,
		work->pdev->current_state == PCI_UNKNOWN ? 1u : 0u,
		work->pdev->pm_cap ? 1u : 0u, pmcsr_ok ? 1u : 0u, pmcsr,
		(work->pdev->dev_flags & PCI_DEV_FLAGS_NO_FLR_RESET) ? 1u : 0u,
		pci_is_pcie(work->pdev) ? 1u : 0u, devcap_ok ? 1u : 0u, cap);
	if (rc != GCL_RS_UFSM_OK)
		return GU_RESULT(ufsm_rc_to_errno(rc));
	if (diag_pci_word(work, false, PCI_COMMAND, &command))
		return GU_RESULT(-ENODEV);
	rc = gcl_rs_u610_eval_claim_bme(command, work->resume ? 1u : 0u,
					&new_cmd, &orig_cmd, &need_clear);
	if (rc != GCL_RS_UFSM_OK)
		return GU_RESULT(ufsm_rc_to_errno(rc));
	work->original_cmd = command;
	work->cmd_valid = true;
	if (need_clear) {
		if (pci_write_config_word(work->pdev, PCI_COMMAND, new_cmd) ||
		    diag_pci_word(work, false, PCI_COMMAND, &command) ||
		    gcl_rs_u610_check_bme_cleared(command) != GCL_RS_UFSM_OK)
			return GU_RESULT(-EBUSY);
		work->original_cmd = orig_cmd;
	}
	if (!work->resume) {
		ret = pci_request_region(work->pdev, 0, "gpu_unlock");
		if (ret) return GU_RESULT(ret);
		work->region = true;
	}
	if (!(command & PCI_COMMAND_MEMORY)) {
		ret = pci_enable_device_mem(work->pdev);
		if (ret) return GU_RESULT(ret);
		work->enabled = true;
	}
	work->bar_len = pci_resource_len(work->pdev, 0);
	rc = gcl_rs_u610_check_bar0_window((u64)work->bar_len);
	if (rc != GCL_RS_UFSM_OK)
		return GU_RESULT(ufsm_rc_to_errno(rc));
	for (i = 0; i < ARRAY_SIZE(work->bars); i++)
		if (diag_pci_dword(work, false, PCI_BASE_ADDRESS_0 + i * 4, &work->bars[i]))
			return GU_RESULT(-EIO);
	ret = pci_save_state(work->pdev);
	if (ret)
		return GU_RESULT(ret);
	if (work->bar)
		return 0;
	work->bar = pci_iomap(work->pdev, 0, 0);
	if (!work->bar)
		return GU_RESULT(-ENOMEM);
	dev_info(&work->pdev->dev,
		 "gpu_unlock: stage=claim device=%#x family=%s cmd=%#x original=%#x bar_len=%#llx region=%u enabled=%u master=%u\n",
		 work->pdev->device, work->card->family->name, command, work->original_cmd,
		 (unsigned long long)work->bar_len, work->region, work->enabled, work->master);
	return 0;
}

static int unlock_transaction_dma(struct unlock_transaction_work *work)
{
	struct device *dev = &work->pdev->dev;
	int ret;

	if (!dev->dma_mask || work->streaming_ptr)
		return GU_RESULT(-EINVAL);
	work->streaming_ptr = dev->dma_mask;
	work->streaming_before = *dev->dma_mask;
	work->coherent_before = dev->coherent_dma_mask;
	if (GU_DIAG(dma_set_mask(dev, DMA_BIT_MASK(32))))
		return GU_RESULT(-EIO);
	work->coherent_set = true;
	if (GU_DIAG(dma_set_coherent_mask(dev, DMA_BIT_MASK(32))))
		return GU_RESULT(-EIO);
	if (alloc_dma(work, "booter", &work->booter_buf, booter_image_bytes(&work->booter->hdr)) ||
	    alloc_dma(work, "buffer", &work->buffer, work->payload->size) ||
	    alloc_dma(work, "metadata", &work->meta, GU_WPR_META_SIZE) ||
	    alloc_dma(work, "stock-signature", &work->stock, work->bundle->sig_span.size) ||
	    alloc_dma(work, "boot-image", &work->boot, work->bundle->boot_desc.image_size))
		return GU_RESULT(-ENOMEM);
	memcpy(work->booter_buf.cpu, work->booter->fw->data + 72, work->booter_buf.size);
	ret = gu_payload_build(work->payload, work->buffer.cpu, NULL, 0);
	if (ret)
		return GU_RESULT(ret);
	memcpy(work->stock.cpu, work->bundle->gsp->data + work->bundle->sig_span.offset, work->stock.size);
	memcpy(work->boot.cpu, work->bundle->boot->data, work->boot.size);
	ret = patch_booter(work);
	ret = ret ? ret : unlock_transaction_radix(work);
	if (!ret)
		dev_info(&work->pdev->dev,
			 "gpu_unlock: stage=dma booter=%zu payload=%#x pages=%u meta=%#llx sig=%#llx stock=%#llx boot=%#llx\n",
			 work->booter_buf.size, work->payload->size, work->page_count,
			 (unsigned long long)work->meta.dma, (unsigned long long)work->buffer.dma,
			 (unsigned long long)work->stock.dma, (unsigned long long)work->boot.dma);
	return GU_RESULT(ret);
}

static int unlock_transaction_fwsec(struct unlock_transaction_work *work)
{
	static const struct gu_falcon_engine gsp = {
		.base = GU_GSP_BASE, .fbif = GU_GSP_FBIF_BASE, .falcon2 = GU_GSP_FALCON2_BASE,
	};
	struct gu_falcon_io io = falcon_io(work);
	struct gcl_rs_ufsm_fwsec_result fres = { 0 };
	struct gu_falcon_evidence launch = { };
	struct gpu_unlock_fwsec fw;
	u32 fuse_raw = 0, version = 0, scratch = 0, wpr_lo = 0, wpr_hi = 0, rc;
	u64 frts = work->layout.frts_offset;
	size_t mapped = 0;
	u8 *rom = NULL;
	u16 command;
	int ret;

	rc = gcl_rs_u610_prom_map_len((u64)work->bar_len, &mapped);
	if (rc != GCL_RS_UFSM_OK)
		return GU_RESULT(ufsm_rc_to_errno(rc));
	rom = kvmalloc(mapped, GFP_KERNEL);
	if (!rom)
		return GU_RESULT(-ENOMEM);
	memcpy_fromio(rom, work->bar + GU_PROM_DATA_OFFSET, mapped);
	dev_dbg(&work->pdev->dev, "FWSEC: PROM bytes=%zu signature=%#x\n",
		mapped, gcl_rs_u610_prom_sig_u16(rom[0], rom[1]));
	ret = gpu_unlock_vbios_fwsec(rom, mapped, &fw);
	if (ret) {
		dev_err(&work->pdev->dev, "FWSEC-FRTS not found in board ROM (%d)\n", ret);
		goto out;
	}
	if (gcl_rs_ufsm_check_fwsec_compat(fw.version, work->card->family->fwsec_version,
					   fw.engine_mask) != GCL_RS_UFSM_OK) {
		dev_err(&work->pdev->dev, "FWSEC: unsupported GSP engine mask=%#x\n", fw.engine_mask);
		ret = -EOPNOTSUPP;
		goto out;
	}
	if (alloc_dma(work, "fwsec", &work->fwsec, fw.image_size)) { ret = -ENOMEM; goto out; }
	memcpy(work->fwsec.cpu, rom + fw.image_off, fw.image_size);
	ret = gpu_unlock_fwsec_patch_frts(work->fwsec.cpu, &fw, frts);
	if (ret) goto out;
	if (fw.version == 3) {
		u32 fuse_reg = 0, sig_at = 0;
		size_t dst_off = 0, src_off = 0;
		if (gcl_rs_u610_fuse_reg_offset(1, fw.ucode_id, &fuse_reg) != GCL_RS_UFSM_OK ||
		    read_bar(work, fuse_reg, &fuse_raw)) {
			ret = -EIO;
			goto out;
		}
		version = gpu_unlock_fuse_version(fuse_raw);
		ret = gpu_unlock_fwsec_sig_offset(fw.sig_versions, version, 384, &sig_at);
		if (ret) goto out;
		rc = gcl_rs_u610_fwsec_v3_sig_copy(fw.data_off, fw.pkc_off, fw.image_size,
						   fw.sig_off, sig_at, mapped, &dst_off, &src_off);
		if (rc != GCL_RS_UFSM_OK) { ret = ufsm_rc_to_errno(rc); goto out; }
		memcpy((u8 *)work->fwsec.cpu + dst_off, rom + src_off, 384);
	}
	pci_set_master(work->pdev);
	work->master = true;
	if (diag_pci_word(work, false, PCI_COMMAND, &command) ||
	    gcl_rs_u610_check_bme_enabled(command) != GCL_RS_UFSM_OK) {
		ret = -EIO;
		goto out;
	}
	work->firmware_started = true;
	if (fw.version == 2) {
		const struct gu_falcon_loader_image prog = {
			.loader = work->loader_fw ? (const u32 *)work->loader_fw->data : NULL,
			.loader_size = work->loader_fw ? work->loader_fw->size : 0,
			.dma = work->fwsec.dma, .data_off = fw.data_off,
			.imem_pa = fw.imem_pa, .imem_ns_size = fw.imem_ns_size,
			.imem_sec_pa = fw.imem_sec_pa, .imem_sec_size = fw.imem_sec_size,
			.dmem_size = fw.dmem_size,
		};
		ret = gu_falcon_loader(&io, &gsp, &prog, &launch);
	} else {
		const struct gu_falcon_hs_image prog = {
			.dma = work->fwsec.dma, .code_off = 0, .code_size = fw.imem_size,
			.code_va = fw.imem_va, .code_pa = fw.imem_pa,
			.data_off = fw.data_off, .data_size = fw.dmem_size,
			.data_pa = fw.dmem_pa, .sig_dmem = fw.pkc_off,
			.engine_mask = fw.engine_mask, .ucode_id = fw.ucode_id,
			.stale_halt_ok = true,
		};
		ret = gu_falcon_hs(&io, &gsp, &prog, &launch);
	}
	if (ret) goto out;
	if (read_bar(work, GU_ACR_SCRATCH_OFFSET, &scratch) ||
	    read_bar(work, GU_WPR2_ADDR_LO_OFFSET, &wpr_lo) ||
	    read_bar(work, GU_WPR2_ADDR_HI_OFFSET, &wpr_hi)) {
		ret = -EIO;
		goto out;
	}
	rc = gcl_rs_ufsm_eval_fwsec_result(scratch, wpr_lo, wpr_hi, frts,
					   work->frts_size, work->layout.wpr_end, &fres);
	if (rc != GCL_RS_UFSM_OK) {
		ret = ufsm_rc_to_errno(rc);
	} else {
		work->frts_lo = fres.frts_lo;
		work->frts_hi = fres.frts_hi;
		work->frts_saved = true;
	}
out:
	if (!ret)
		dev_info(&work->pdev->dev,
			 "gpu_unlock: stage=fwsec version=%u fuse=%#x ver=%u scratch=%#x wpr2_raw=%#x:%#x frts=%#x:%#x\n",
			 fw.version, fuse_raw, version, scratch, wpr_lo, wpr_hi,
			 work->frts_lo, work->frts_hi);
	kvfree(rom);
	return GU_RESULT(ret);
}

static int unlock_transaction_gfw(struct unlock_transaction_work *work)
{
	ktime_t deadline = ktime_add_us(ktime_get(), GU_GFW_TIMEOUT_US);
	int assessed = -EAGAIN;

	for (;;) {
		struct gpu_unlock_gfw_sample sample = { };
		u16 vendor = 0xffff;

		if (read_bar(work, GU_GFW_PLM_OFFSET, &sample.plm) ||
		    read_bar(work, GU_GFW_BOOT_OFFSET, &sample.boot) ||
		    read_bar(work, GU_GFW_CPUCTL_OFFSET, &sample.cpuctl))
			return GU_RESULT(-EIO);
		if (!diag_pci_word(work, false, PCI_VENDOR_ID, &vendor) && vendor != 0xffff)
			sample.config_ok = true;
		assessed = gpu_unlock_gfw_assess(&sample);
		if (!assessed) {
			u32 ss0, ss1, wpr_hi, plm, rc;

			if (read_bar(work, work->card->family->feat_plm, &plm) ||
			    read_bar(work, work->card->family->feat_ss0, &ss0) ||
			    read_bar(work, work->card->family->feat_ss1, &ss1) ||
			    read_bar(work, GU_WPR2_ADDR_HI_OFFSET, &wpr_hi))
				return GU_RESULT(-ENODEV);
			dev_info(&work->pdev->dev,
				 "gpu_unlock: stage=gfw plm=%#x ss0=%#x ss1=%#x wpr2_hi=%#x\n",
				 plm, ss0, ss1, wpr_hi);
			rc = gcl_rs_ufsm_eval_gfw_entry(plm, ss0, ss1, wpr_hi);
			if (rc == GCL_RS_UFSM_ERR_EBUSY)
				dev_err(&work->pdev->dev,
					"card already initialised since power on (WPR2 enabled); power off first\n");
			return rc == GCL_RS_UFSM_OK ? 0 : GU_RESULT(ufsm_rc_to_errno(rc));
		}
		if (assessed != -EAGAIN)
			return GU_RESULT(assessed);
		if (ktime_compare(ktime_get(), deadline) >= 0)
			return GU_RESULT(-ETIMEDOUT);
		usleep_range(1000, 2000);
	}
}

static int unlock_transaction_suspended(struct unlock_transaction_work *work)
{
	u32 wpr_hi, ss0, ss1, rc;
	u16 command;

	if (diag_pci_word(work, false, PCI_COMMAND, &command) ||
	    gcl_rs_u610_check_suspended_cmd(command) != GCL_RS_UFSM_OK)
		return GU_RESULT(-ENODEV);
	work->bar_len = pci_resource_len(work->pdev, 0);
	rc = gcl_rs_u610_check_bar0_window((u64)work->bar_len);
	if (rc != GCL_RS_UFSM_OK)
		return GU_RESULT(ufsm_rc_to_errno(rc));
	work->bar = pci_iomap(work->pdev, 0, 0);
	if (!work->bar)
		return GU_RESULT(-ENOMEM);
	if (read_bar(work, GU_WPR2_ADDR_HI_OFFSET, &wpr_hi) ||
	    read_bar(work, work->card->family->feat_ss0, &ss0) ||
	    read_bar(work, work->card->family->feat_ss1, &ss1))
		return GU_RESULT(-EIO);
	dev_info(&work->pdev->dev,
		 "gpu_unlock: stage=resume-entry wpr2_hi=%#x ss0=%#x ss1=%#x cmd=%#x\n",
		 wpr_hi, ss0, ss1, command);
	rc = gcl_rs_ufsm_eval_resume_entry(wpr_hi, ss0, ss1);
	if (rc != GCL_RS_UFSM_OK)
		return ufsm_rc_to_errno(rc);
	return unlock_transaction_gfw(work);
}

static int unlock_transaction_boot(struct unlock_transaction_work *work)
{
	static const struct gu_falcon_engine sec2 = {
		.base = GU_SEC2_BASE, .fbif = GU_SEC2_FBIF_BASE, .falcon2 = GU_SEC2_FALCON2_BASE,
	};
	const struct gpu_unlock_booter_hdr *h = &work->booter->hdr;
	struct gu_falcon_io io = falcon_io(work);
	struct gu_falcon_evidence launch = { };
	struct gcl_rs_ufsm_boot_eval_in bin = { 0 };
	struct gcl_rs_ufsm_boot_eval_out bout = { 0 };
	u32 ctl, reset_plm, engine, scratch, identity, mailbox0, mailbox1, brc;
	u32 wpr_lo = 0, wpr_hi = 0, feat = 0, wpr_cfg = 0, csberr = 0, fhstate = 0;
	int ret;

	if (gcl_rs_u610_check_boot_entry((u32)work->state, work->master ? 1u : 0u,
					 work->firmware_started ? 1u : 0u) != GCL_RS_UFSM_OK)
		return GU_RESULT(-EINVAL);
	if (work->card->family->booter->launch == GU_SEC2_DIRECT) {
		const struct gu_falcon_direct_image prog = {
			.words = work->booter_buf.cpu,
			.os_code_off = h->os_code_off, .os_code_size = h->os_code_size,
			.app_code_off = h->app_code_off, .app_code_size = h->app_code_size,
			.os_data_off = h->os_data_off, .os_data_size = h->os_data_size,
			.mailbox0 = lower_32_bits(work->meta.dma),
			.mailbox1 = upper_32_bits(work->meta.dma),
		};
		ret = gu_falcon_direct(&io, &sec2, &prog, &launch);
	} else {
		const struct gu_falcon_hs_image prog = {
			.dma = work->booter_buf.dma,
			.code_off = h->app_code_off, .code_size = h->app_code_size,
			.code_va = h->app_code_off, .code_pa = 0,
			.os_code_off = h->os_code_off, .os_code_size = h->os_code_size,
			.data_off = h->os_data_off, .data_size = h->os_data_size, .data_pa = 0,
			.sig_dmem = h->patch_loc - h->os_data_off,
			.engine_mask = h->engine_id, .ucode_id = h->ucode_id,
			.mailbox0 = lower_32_bits(work->meta.dma),
			.mailbox1 = upper_32_bits(work->meta.dma),
			.stale_halt_ok = true,
		};
		ret = gu_falcon_hs(&io, &sec2, &prog, &launch);
	}
	if (diag_pci_dword(work, false, PCI_VENDOR_ID, &identity) ||
	    read_bar(work, GU_SEC2_BASE + GU_FALCON_CPUCTL_OFFSET, &ctl) ||
	    read_bar(work, GU_SEC2_BASE + GU_FALCON_MAILBOX0_OFFSET, &mailbox0) ||
	    read_bar(work, GU_SEC2_BASE + GU_FALCON_MAILBOX1_OFFSET, &mailbox1) ||
	    read_bar(work, GU_SEC2_RESET_PLM_OFFSET, &reset_plm) ||
	    read_bar(work, GU_SEC2_BASE + GU_FALCON_ENGINE_OFFSET, &engine) ||
	    read_bar(work, GU_ACR_SCRATCH_OFFSET, &scratch))
		return GU_RESULT(-ENODEV);
	bin.identity = identity;
	bin.expected_identity = pci_identity(work->pdev);
	bin.ctl = ctl;
	bin.engine = engine;
	bin.reset_plm = reset_plm;
	bin.mailbox0 = mailbox0;
	bin.mailbox1 = mailbox1;
	bin.completion_mode = (u32)work->payload->completion;
	bin.marker = work->payload->marker;
	bin.reset_asserted = launch.reset_asserted ? 1u : 0u;
	bin.reset_released = launch.reset_released ? 1u : 0u;
	bin.reloaded = launch.reloaded ? 1u : 0u;
	bin.started = launch.started ? 1u : 0u;
	bin.meta_dma = (u64)work->meta.dma;
	brc = gcl_rs_ufsm_eval_boot_completion(&bin, &bout);
	if (brc == GCL_RS_UFSM_ERR_ENODEV)
		return GU_RESULT(-ENODEV);
	read_bar(work, GU_WPR2_ADDR_LO_OFFSET, &wpr_lo);
	read_bar(work, GU_WPR2_ADDR_HI_OFFSET, &wpr_hi);
	read_bar(work, work->card->family->feat_plm, &feat);
	read_bar(work, GU_WPR_CFG_PLM_OFFSET, &wpr_cfg);
	read_bar(work, GU_SEC2_BASE + GU_SEC2_CSBERRSTAT_OFFSET, &csberr);
	read_bar(work, GU_SEC2_BASE + GU_FALCON_FHSTATE_OFFSET, &fhstate);
	work->invocation_halted = bout.invocation_halted != 0;
	if (ret || !bout.cleanup_complete)
		dev_err(&work->pdev->dev,
			"invocation failed: index=%zu attempt=%u cpuctl=%#x engine=%#x reset_plm=%#x mailbox=%#x:%#x acr=%#x csberr=%#x fhstate=%#x wpr2=%#x:%#x plm_feat=%#x plm_wpr_cfg=%#x target=%#x:%#x reset=%u/%u reload=%u start=%u fresh=%u cleanup=%u error=%d\n",
			work->write_index, work->attempt, ctl, engine, reset_plm, mailbox1, mailbox0,
			scratch, csberr, fhstate, wpr_hi, wpr_lo, feat, wpr_cfg, work->target_addr,
			work->target_value, launch.reset_asserted, launch.reset_released,
			launch.reloaded, launch.started, bout.fresh, bout.cleanup_complete,
			ret ? ret : -EIO);
	return GU_RESULT(ret ? ret : bout.cleanup_complete ? 0 : -EIO);
}

static int publish_signature(struct unlock_transaction_work *work)
{
	struct gpu_unlock_wpr_args args = {
		.fb_size = work->usable_fb, .vga_offset = work->vga_base,
		.frts_size = work->frts_size, .signature_dma = work->buffer.dma,
		.signature_size = work->payload->size, .image_size = work->bundle->image_span.size,
		.boot_dma = work->boot.dma, .boot = work->bundle->boot_desc,
	};
	int ret;

	if (!work->meta.cpu || !work->stock.cpu ||
	    gcl_rs_ufsm_can_publish((u32)work->state, (u64)work->meta.dma,
				    (u64)work->buffer.dma, (u64)work->stock.dma,
				    work->pages_allocated) != GCL_RS_UFSM_OK)
		return GU_RESULT(-EINVAL);
	args.radix_dma = work->pages[0].dma;
	ret = gpu_unlock_wpr_meta_pack(work->meta.cpu, &work->layout, &args);
	if (ret)
		return GU_RESULT(ret);
	dma_wmb();
	work->state = GU_PUBLISHED;
	dev_info(&work->pdev->dev,
		 "gpu_unlock: stage=publish meta=%#llx sig=%#llx size=%#x radix=%#llx\n",
		 (unsigned long long)work->meta.dma, (unsigned long long)work->buffer.dma,
		 work->payload->size, (unsigned long long)work->pages[0].dma);
	return 0;
}

static int restore_stock_signature(struct unlock_transaction_work *work)
{
	if (!work->meta.cpu || !work->stock.cpu ||
	    gcl_rs_ufsm_can_restore_stock((u32)work->state) != GCL_RS_UFSM_OK ||
	    gcl_rs_ufsm_wpr_meta_patch_sig((u8 *)work->meta.cpu, work->meta.size,
					   (u64)work->stock.dma,
					   work->bundle->sig_span.size) != GCL_RS_UFSM_OK)
		return GU_RESULT(-EINVAL);
	dma_wmb();
	work->state = GU_STOCK;
	return 0;
}

static int restore_frts(struct unlock_transaction_work *work)
{
	u32 lo = 0, hi = 0;

	if (!work->frts_saved)
		return GU_RESULT(-EPROTO);
	write_bar(work, GU_WPR2_ADDR_LO_OFFSET, work->frts_lo);
	write_bar(work, GU_WPR2_ADDR_HI_OFFSET, work->frts_hi);
	if (read_bar(work, GU_WPR2_ADDR_LO_OFFSET, &lo) ||
	    read_bar(work, GU_WPR2_ADDR_HI_OFFSET, &hi))
		return GU_RESULT(-EIO);
	return GU_RESULT(ufsm_rc_to_errno(
		gcl_rs_u610_check_frts_restored(lo, hi, work->frts_lo, work->frts_hi)));
}

static int table_failure(struct unlock_transaction_work *work, const char *phase,
			 const struct gu_reg_write *entry, u32 observed, int ret)
{
	dev_err(&work->pdev->dev,
		"table failure: family=%s payload=%s phase=%s index=%zu attempt=%u address=%#x expected=%#x observed=%#x error=%d\n",
		work->card->family->name, work->payload->name, phase, work->write_index,
		work->attempt, entry->addr, entry->value, observed, ret);
	return GU_RESULT(ret);
}

static int run_privileged_writes(struct unlock_transaction_work *work,
				 const struct gu_write_table *table)
{
	const size_t per_launch = work->payload->writes;
	struct gu_reg_write batch[GU_PAYLOAD_MAX_WRITES];
	size_t i, j, count;
	u32 after = 0;
	bool matched;
	int ret;

	if (work->state != GU_PUBLISHED && work->state != GU_ACTIVE)
		return GU_RESULT(-EPROTO);
	if (!table->count)
		return 0;
	work->state = GU_ACTIVE;
	for (i = 0; i < table->count; i += per_launch) {
		const struct gu_reg_write *entry;
		size_t batch_idx[GU_PAYLOAD_MAX_WRITES];
		u32 brc = gcl_rs_ufsm_pack_write_batch(table->count, i, per_launch, batch_idx, &count);

		if (brc != GCL_RS_UFSM_OK)
			return GU_RESULT(ufsm_rc_to_errno(brc));
		for (j = 0; j < per_launch; j++)
			batch[j] = table->entries[batch_idx[j]];
		entry = &batch[0];
		matched = false;
		work->write_index = i;
		for (work->attempt = 1; work->attempt <= 2; work->attempt++) {
			u32 before, lo = 0, hi = 0, ctl = 0, engine = 0, prc, need_restore = 0;
			struct gu_boot_state st;

			work->error_reported = false;
			work->target_addr = entry->addr;
			work->target_value = entry->value;
			after = 0;
			prc = gcl_rs_u610_priv_attempt_plan(i, work->attempt,
							    work->invocation_halted ? 1u : 0u,
							    &need_restore);
			if (prc != GCL_RS_UFSM_OK)
				return table_failure(work, "prior-halt", entry, after, ufsm_rc_to_errno(prc));
			if (need_restore) {
				ret = restore_frts(work);
				if (ret) return table_failure(work, "restore", entry, after, ret);
			}
			if (read_bar(work, entry->addr, &before) ||
			    read_bar(work, GU_SEC2_BASE + GU_FALCON_CPUCTL_OFFSET, &ctl) ||
			    read_bar(work, GU_SEC2_BASE + GU_FALCON_ENGINE_OFFSET, &engine))
				return table_failure(work, "prelaunch", entry, after, -ENODEV);
			prc = gcl_rs_ufsm_check_prelaunch((u32)work->state, need_restore,
							  work->invocation_halted ? 1u : 0u, before, engine);
			if (prc != GCL_RS_UFSM_OK)
				return table_failure(work, "prelaunch", entry, after, ufsm_rc_to_errno(prc));
			ret = gu_payload_build(work->payload, work->buffer.cpu, batch, per_launch);
			if (ret)
				return table_failure(work, "payload", entry, after, ret);
			if (gcl_rs_ufsm_wpr_meta_patch_sig((u8 *)work->meta.cpu, work->meta.size,
							   (u64)work->buffer.dma,
							   work->payload->size) != GCL_RS_UFSM_OK)
				return table_failure(work, "payload", entry, after, -EINVAL);
			dma_wmb();
			ret = unlock_transaction_boot(work);
			if (ret)
				return table_failure(work, "completion", entry, after, ret);
			if (read_bar(work, GU_WPR2_ADDR_LO_OFFSET, &lo) ||
			    read_bar(work, GU_WPR2_ADDR_HI_OFFSET, &hi))
				return table_failure(work, "result-inaccessible", entry, after, -ENODEV);
			gu_read_boot_state(work, &st);
			matched = true;
			for (j = 0; j < count; j++) {
				const struct gu_reg_write *w = &table->entries[i + j];
				u32 expected = 0, observed = 0, rb;

				if (read_bar(work, w->addr, &observed)) {
					work->target_addr = w->addr;
					work->target_value = w->value;
					return table_failure(work, "result-inaccessible", w, observed, -ENODEV);
				}
				rb = gcl_rs_ufsm_eval_write_readback(w->value, w->expect,
								     w->optional ? 1u : 0u, observed, &expected);
				if (rb == GCL_RS_UFSM_RB_INACCESSIBLE) {
					work->target_addr = w->addr;
					work->target_value = w->value;
					return table_failure(work, "result-inaccessible", w, observed, -ENODEV);
				}
				if (rb == GCL_RS_UFSM_RB_OPTIONAL_MISMATCH) {
					dev_info(&work->pdev->dev,
						 "gpu_unlock: optional write %zu/%zu target=%#x wrote=%#x expected=%#x observed=%#x\n",
						 i + j + 1, table->count, w->addr, w->value, expected, observed);
					continue;
				}
				if (rb == GCL_RS_UFSM_RB_MISMATCH) {
					matched = false;
					after = observed;
					work->target_addr = w->addr;
					work->target_value = w->value;
					table_failure(work, "readback", w, observed, -EIO);
					continue;
				}
				dev_info(&work->pdev->dev,
					 "gpu_unlock: pass=%zu/%zu attempt=%u target=%#x value=%#x before=%#x after=%#x wpr2=%#x:%#x reset_plm=%#x mbox=%#x:%#x ret=0\n",
					 i + j + 1, table->count, work->attempt, w->addr, w->value,
					 before, observed, lo, hi, st.reset_plm, st.mailbox1, st.mailbox0);
			}
			if (matched)
				break;
		}
		if (!matched)
			return table_failure(work, "readback-exhausted",
					     &table->entries[i + count - 1], after, -EIO);
	}
	ret = restore_frts(work);
	return ret && table->count ?
		table_failure(work, "final-FRTS", &table->entries[table->count - 1], after, ret) : ret;
}

static int write_selector(struct unlock_transaction_work *work, u32 off, u32 unlock)
{
	u32 val, rc;

	if (read_bar(work, off, &val) ||
	    gcl_rs_u610_eval_selector_pre(val) != GCL_RS_UFSM_OK)
		return GU_RESULT(-ENODEV);
	write_bar(work, off, unlock);
	if (read_bar(work, off, &val))
		return GU_RESULT(-ENODEV);
	rc = gcl_rs_u610_eval_selector_post(val, unlock);
	return GU_RESULT(ufsm_rc_to_errno(rc));
}

static int run_host_writes(struct unlock_transaction_work *work, const struct gu_write_table *table)
{
	u32 ss0 = 0, ss1 = 0, feat = 0, wpr_cfg = 0;
	size_t i;

	for (i = 0; i < table->count; i++) {
		const struct gu_reg_write *entry = &table->entries[i];
		u32 observed = 0;
		int ret;
		work->write_index = i;
		ret = write_selector(work, entry->addr, entry->value);
		if (ret) {
			read_bar(work, entry->addr, &observed);
			return table_failure(work, "host", entry, observed, ret);
		}
	}
	read_bar(work, work->card->family->feat_ss0, &ss0);
	read_bar(work, work->card->family->feat_ss1, &ss1);
	read_bar(work, work->card->family->feat_plm, &feat);
	read_bar(work, GU_WPR_CFG_PLM_OFFSET, &wpr_cfg);
	dev_info(&work->pdev->dev,
		 "gpu_unlock: stage=host ss0=%#x ss1=%#x plm_feat=%#x plm_wpr_cfg=%#x\n",
		 ss0, ss1, feat, wpr_cfg);
	return 0;
}

static void run_quadro_and_tpc_gates(struct unlock_transaction_work *work)
{
	struct gcl_rs_ugate_quadro_plan qplan = { 0 };
	struct gcl_rs_ugate_tpc_regs tregs = { 0 };
	u32 boot0 = 0;

	if (read_bar(work, GU_PMC_BOOT_0_OFFSET, &boot0))
		return;

	if (gu_unlock_quadro) {
		(void)gcl_rs_ugate_quadro_regs(boot0, &qplan);
		if (!qplan.supported) {
			dev_info(&work->pdev->dev,
				 "gpu_unlock: stage=quadro skipped boot0=%#x reason=%u\n",
				 boot0, qplan.reason);
		} else {
			u32 feat_plm = 0xffffffffu, master_dis = 0xffffffffu;

			(void)read_bar(work, qplan.feat_plm_reg, &feat_plm);
			(void)read_bar(work, qplan.master_dis_reg, &master_dis);
			(void)gcl_rs_ugate_quadro_plan(boot0, feat_plm, master_dis, &qplan);
			if (!qplan.can_write ||
			    !gcl_rs_u610_bar_bounds_ok((u64)work->bar_len, qplan.quadro_reg, 4) ||
			    !gcl_rs_u610_bar_bounds_ok((u64)work->bar_len, qplan.readout_reg, 4)) {
				dev_info(&work->pdev->dev,
					 "gpu_unlock: stage=quadro skipped reg=%#x plm=%#x master_dis=%#x reason=%u\n",
					 qplan.quadro_reg, feat_plm, master_dis, qplan.reason);
			} else {
				u32 before = 0, after = 0, r_before = 0, r_after = 0, ok = 0;

				(void)read_bar(work, qplan.quadro_reg, &before);
				(void)read_bar(work, qplan.readout_reg, &r_before);
				write_bar(work, qplan.quadro_reg, qplan.write_val);
				(void)read_bar(work, qplan.quadro_reg, &after);
				(void)read_bar(work, qplan.readout_reg, &r_after);
				ok = gcl_rs_ugate_quadro_verify(after, r_after);
				dev_info(&work->pdev->dev,
					 "gpu_unlock: stage=quadro reg=%#x before=%#x after=%#x readout=%#x->%#x ok=%u\n",
					 qplan.quadro_reg, before, after, r_before, r_after, ok);
			}
		}
	}

	if (gcl_rs_ugate_tpc_regs(boot0, &tregs) == GCL_RS_UGATE_OK &&
	    tregs.supported &&
	    tregs.family_kind == GCL_RS_UGATE_TPC_FAMILY_AMPERE_ADA &&
	    gcl_rs_u610_bar_bounds_ok((u64)work->bar_len, tregs.plm_reg, 4)) {
		u32 reconfig_plm = 0;

		if (!read_bar(work, tregs.plm_reg, &reconfig_plm)) {
			if (reconfig_plm == 0xffffffffu &&
			    gcl_rs_u610_bar_bounds_ok((u64)work->bar_len, tregs.status_opt_tpc_base, 4) &&
			    gcl_rs_u610_bar_bounds_ok((u64)work->bar_len, tregs.ctrl_opt_tpc_base, 4) &&
			    gcl_rs_u610_bar_bounds_ok((u64)work->bar_len, tregs.gpc_ovr_base, 4)) {
				u32 status0 = 0, ctrl0 = 0, ovr0 = 0;
				u32 reconf_mask = 0, defective = 0, disable_cp = 0;
				u32 safe_mask;

				(void)read_bar(work, tregs.status_opt_tpc_base, &status0);
				(void)read_bar(work, tregs.ctrl_opt_tpc_base, &ctrl0);
				(void)read_bar(work, tregs.gpc_ovr_base, &ovr0);
				safe_mask = gcl_rs_ugate_tpc_safe_mask(reconf_mask, defective,
								       disable_cp, status0);
				if (safe_mask != 0u && defective == 0u) {
					write_bar(work, tregs.ctrl_opt_tpc_base, status0 & ~safe_mask);
					write_bar(work, tregs.gpc_ovr_base, ovr0 | 1u);
					dev_info(&work->pdev->dev,
						 "gpu_unlock: stage=tpc reconfig_plm=%#x safe_mask=%#x status0=%#x applied=1\n",
						 reconfig_plm, safe_mask, status0);
				} else {
					dev_info(&work->pdev->dev,
						 "gpu_unlock: stage=tpc reconfig_plm=%#x status0=%#x ctrl0=%#x ovr0=%#x tpc_reconf=0 (read-only)\n",
						 reconfig_plm, status0, ctrl0, ovr0);
				}
			} else {
				dev_info(&work->pdev->dev,
					 "gpu_unlock: stage=tpc reconfig_plm=%#x tpc_reconf=0 (read-only)\n",
					 reconfig_plm);
			}
		}
	}
}

static int wait_post_flr_bar(struct unlock_transaction_work *work, u32 chip)
{
	ktime_t deadline = ktime_add_us(ktime_get(), 1000000);
	u32 value = 0;

	for (;;) {
		if (read_bar(work, GU_PMC_BOOT_0_OFFSET, &value))
			return GU_RESULT(-EIO);
		if (value == chip)
			return 0;
		if (ktime_compare(ktime_get(), deadline) >= 0) {
			dev_err(&work->pdev->dev,
				"post-FLR BAR timeout: chip=%#x expected=%#x budget_us=1000000\n",
				value, chip);
			return GU_RESULT(-ETIMEDOUT);
		}
		usleep_range(1000, 2000);
	}
}

static int wait_post_flr_gfw(struct unlock_transaction_work *work)
{
	ktime_t deadline = ktime_add_us(ktime_get(), GU_GFW_TIMEOUT_US);
	struct gpu_unlock_gfw_sample sample = { };
	u32 identity = 0;
	int ret;

	for (;;) {
		sample = (struct gpu_unlock_gfw_sample){ };
		ret = diag_pci_dword(work, false, PCI_VENDOR_ID, &identity);
		sample.config_ok = !ret && identity == pci_identity(work->pdev);
		if (!sample.config_ok) { ret = -ENODEV; break; }
		if (read_bar(work, GU_GFW_CPUCTL_OFFSET, &sample.cpuctl) ||
		    read_bar(work, GU_GFW_PLM_OFFSET, &sample.plm)) {
			ret = -EIO;
			break;
		}
		if (gcl_rs_u610_post_flr_gfw_should_read_boot(sample.plm) &&
		    read_bar(work, GU_GFW_BOOT_OFFSET, &sample.boot)) {
			ret = -EIO;
			break;
		}
		ret = gcl_rs_u610_post_flr_gfw_any_inaccessible(sample.plm, sample.boot, sample.cpuctl)
			? -EAGAIN : gpu_unlock_gfw_assess(&sample);
		if (!ret) break;
		if (ktime_compare(ktime_get(), deadline) >= 0) { ret = -ETIMEDOUT; break; }
		usleep_range(1000, 2000);
	}
	return GU_RESULT(ret);
}

static int unlock_transaction_reset(struct unlock_transaction_work *work)
{
	u32 identity, live_bars[6], lo, hi, ss0, ss1, plm, chip, cpuctl, rc, bad_bar = 0, quiesced = 0;
	struct gcl_rs_ufsm_quiesce_in qin = { 0 };
	struct gu_falcon_io io = falcon_io(work);
	struct gu_falcon_evidence reset;
	u16 command, pending;
	unsigned int i;
	int ret;

	if (work->state != GU_STOCK)
		return GU_RESULT(-EPROTO);
	if (read_bar(work, work->card->family->feat_ss0, &ss0) ||
	    read_bar(work, work->card->family->feat_ss1, &ss1))
		return GU_RESULT(-ENODEV);
	rc = gcl_rs_ufsm_check_pre_flr_selectors((u32)work->state, ss0, ss1);
	if (rc != GCL_RS_UFSM_OK)
		return GU_RESULT(ufsm_rc_to_errno(rc));
	pci_clear_master(work->pdev);
	work->master = false;
	if (diag_pci_word(work, false, PCI_COMMAND, &command))
		return GU_RESULT(-EIO);
	if (read_bar(work, GU_PMC_BOOT_0_OFFSET, &chip))
		return GU_RESULT(-ENODEV);
	rc = gcl_rs_ufsm_check_pre_flr_bme_chip(command, chip);
	if (rc != GCL_RS_UFSM_OK)
		return GU_RESULT(ufsm_rc_to_errno(rc));
	if (!work->resume) {
#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 0, 0)
		ret = aperture_remove_conflicting_pci_devices(work->pdev, "gpu_unlock");
#else
		ret = remove_conflicting_pci_framebuffers(work->pdev, "gpu_unlock");
#endif
		if (ret) return GU_RESULT(ret);
	}
	ret = pcie_flr(work->pdev);
	if (ret)
		return GU_RESULT(ret);
	pci_restore_state(work->pdev);
	if (diag_pci_dword(work, false, PCI_VENDOR_ID, &identity) ||
	    diag_pci_word(work, false, PCI_COMMAND, &command))
		return GU_RESULT(-ENODEV);
	for (i = 0; i < ARRAY_SIZE(work->bars); i++)
		if (diag_pci_dword(work, false, PCI_BASE_ADDRESS_0 + i * 4, &live_bars[i]))
			return GU_RESULT(-EIO);
	rc = gcl_rs_ufsm_check_post_flr_pci(identity, pci_identity(work->pdev),
					    command, work->bars, live_bars, &bad_bar);
	if (rc != GCL_RS_UFSM_OK) {
		if (rc == GCL_RS_UFSM_ERR_EIO && bad_bar < 6)
			dev_err(&work->pdev->dev, "post-FLR BAR%u: actual=%#x expected=%#x\n",
				bad_bar, live_bars[bad_bar], work->bars[bad_bar]);
		return GU_RESULT(ufsm_rc_to_errno(rc));
	}
	ret = wait_post_flr_bar(work, chip);
	if (ret) return GU_RESULT(ret);
	ret = wait_post_flr_gfw(work);
	if (ret) return GU_RESULT(ret);
	ret = gu_falcon_engine_reset(&io, GU_SEC2_BASE, "post-FLR", NULL, &reset);
	if (ret) return GU_RESULT(ret);
	qin.devsta_ok = !diag_pci_word(work, true, PCI_EXP_DEVSTA, &pending) ? 1u : 0u;
	if (read_bar(work, GU_GFW_CPUCTL_OFFSET, &cpuctl) ||
	    read_bar(work, GU_WPR2_ADDR_LO_OFFSET, &lo) ||
	    read_bar(work, GU_WPR2_ADDR_HI_OFFSET, &hi) ||
	    read_bar(work, work->card->family->feat_ss0, &ss0) ||
	    read_bar(work, work->card->family->feat_ss1, &ss1) ||
	    read_bar(work, work->card->family->feat_plm, &plm))
		return GU_RESULT(-ENODEV);
	qin.devsta = pending;
	qin.cpuctl = cpuctl;
	qin.wpr_lo = lo;
	qin.wpr_hi = hi;
	qin.ss0 = ss0;
	qin.ss1 = ss1;
	qin.plm = plm;
	rc = gcl_rs_ufsm_eval_post_flr_quiesce(&qin, &quiesced);
	if (quiesced)
		work->state = GU_QUIESCED;
	if (rc == GCL_RS_UFSM_ERR_EBUSY && gcl_rs_u610_wpr2_hi_active(hi))
		dev_err(&work->pdev->dev,
			"post-FLR WPR2 remains enabled: lo=%#x hi=%#x; stock driver requires HI.VAL=0\n",
			lo, hi);
	if (rc != GCL_RS_UFSM_OK)
		return GU_RESULT(ufsm_rc_to_errno(rc));
	dev_info(&work->pdev->dev,
		 "gpu_unlock: stage=flr post_wpr2=%#x:%#x ss0=%#x ss1=%#x plm=%#x cmd=%#x devsta=%#x chip=%#x\n",
		 lo, hi, ss0, ss1, plm, command, pending, chip);
	return 0;
}

int gpu_unlock_610_unlock(const struct gu_device *device, const struct gpu_unlock_610_shared *shared,
			  bool resume)
{
	struct pci_dev *pdev = device->pdev;
	struct unlock_transaction_work *work;
	const struct gpu_unlock_610_firmware *assets = NULL;
	const struct gpu_unlock_610_booter *booter = NULL;
	const struct gu_family *fam = device->recipe ? device->recipe->family : NULL;
	u32 erc;
	int ret, cleanup;

	if (fam) {
		assets = gpu_unlock_610_bundle_find(shared, fam->fw);
		booter = gpu_unlock_610_booter_find(shared, fam->booter);
	}
	erc = gcl_rs_u610_check_entry_assets(
		device->recipe ? 1u : 0u, fam ? 1u : 0u,
		assets ? 1u : 0u, (assets && assets->prepared) ? 1u : 0u,
		assets ? assets->error : 0,
		booter ? 1u : 0u, (booter && booter->fw) ? 1u : 0u,
		(fam && fam->booter && fam->booter->payload) ? 1u : 0u,
		(fam && fam->booter && fam->booter->payload && !gu_payload_check(fam->booter->payload)) ? 1u : 0u,
		(fam && fam->loader) ? 1u : 0u, shared->loader ? 1u : 0u);
	if (erc != GCL_RS_UFSM_OK)
		return erc == GCL_RS_U610_USE_ASSETS_ERR ? assets->error : ufsm_rc_to_errno(erc);
	work = kzalloc(sizeof(*work), GFP_KERNEL);
	if (!work)
		return -ENOMEM;
	work->pdev = pci_dev_get(pdev);
	work->card = device->recipe;
	work->bundle = assets;
	work->booter = booter;
	work->payload = fam->booter->payload;
	work->loader_fw = fam->loader ? shared->loader : NULL;
	work->resume = resume;

	ret = resume ? unlock_transaction_suspended(work) : 0;
	if (!ret && !resume)
		ret = check_devres_empty(work, "entry");
	if (!ret)
		ret = unlock_transaction_claim(work);
	if (!ret) {
		u32 chip;
		if (read_bar(work, GU_PMC_BOOT_0_OFFSET, &chip) ||
		    gcl_rs_ufsm_check_chip_id(chip, work->card->chip) != GCL_RS_UFSM_OK)
			ret = GU_RESULT(-ENODEV);
	}
	if (!ret) {
		size_t i;
		for (i = 0; i < fam->privileged.count; i++)
			if (!gcl_rs_u610_bar_bounds_ok((u64)work->bar_len, fam->privileged.entries[i].addr, 4))
				ret = GU_RESULT(-ERANGE);
	}
	if (!ret) ret = unlock_transaction_layout(work);
	if (!ret) ret = unlock_transaction_dma(work);
	if (!ret) ret = unlock_transaction_gfw(work);
	if (!ret) ret = unlock_transaction_fwsec(work);
	if (!ret) ret = publish_signature(work);
	if (!ret) ret = run_privileged_writes(work, &fam->privileged);
	if (!ret) ret = restore_stock_signature(work);
	if (!ret) ret = run_host_writes(work, &fam->host);
	if (!ret) run_quadro_and_tpc_gates(work);
	if (!ret) ret = unlock_transaction_reset(work);
	if (gcl_rs_ufsm_needs_stock_restore(ret, (u32)work->state))
		restore_stock_signature(work);
	work->error_reported = false;
	cleanup = unlock_transaction_unwind(work);
	if (!ret)
		ret = cleanup;
	dev_info(&pdev->dev,
		 "gpu_unlock: stage=handoff ret=%d state=%u retained=%u pages=%u/%u cleanup=%d\n",
		 ret, work->state, work->retained, work->pages_allocated, work->page_count, cleanup);
	if (work->retained) {
		dev_err(&pdev->dev, "firmware did not stop; keeping its DMA buffers until power off\n");
		__module_get(THIS_MODULE);
		return ret;
	}
	pci_dev_put(work->pdev);
	kfree(work);
	return ret;
}
