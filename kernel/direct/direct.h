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

/* One in-flight batch per channel. Producer advances only after the
 * previous tag and USERD GET are both observed. No shared command pages. */
struct gcl_queue {
	struct gcl_gpu *g;
	struct nvif_object channel, copy;
	struct nvif_mem userd;
	struct gcl_mem push;
	void __iomem *ctrl, *sem;
	u32 token, chid, put, tag;
	bool armed, busy;
};

struct window {
	struct gcl_mem buf;
	u64 bar;
	void __iomem *io;
	bool mapped;
};

int gcl_window_open(struct gcl_gpu *, struct window *, bool, u64);
void gcl_window_close(struct gcl_gpu *, struct window *);
int gcl_queue_open(struct gcl_gpu *, struct gcl_queue *);
void gcl_queue_close(struct gcl_queue *);
int gcl_arm(struct gcl_queue *, const u32 *, u32, void __iomem *, u32);
void gcl_kick(struct gcl_queue *);
int gcl_wait(struct gcl_queue *);
int gcl_drain(struct gcl_queue *);
int gcl_bench(struct gcl_gpu *, struct gcl_gpu *);
extern int gcl_rs_stream(u64, u64, u64, u32, u32, u32, u32, u32 *, u32);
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
/* GSP-RM-safe sliding BAR1 VRAM window helpers (kernel/mmu_pte.rs + kernel/bar1_window.rs). */
struct gcl_bar1_plan {
	u64 map_base, map_bytes, n_pd0, total_pages;
	u64 pd2_pa, pd1_pa, pd0_pa, new_free_limit, new_span_pages;
};
struct gcl_bar1_rebind_seq {
	u64 inst_pa;
	u32 needs_ampere_rebind, inv_cmd, inv_pdb, inv_upper, write_pdb_regs, _pad;
};
extern u64 gcl_mmu_pde_vid(u64 pa);
extern u64 gcl_mmu_bar1_pte_vid(u64 pa);
extern u64 gcl_bar1_rebind_check(u32 block_reg, u64 fb_len);
extern u32 gcl_bar1_is_ampere(u32 boot0);
extern u32 gcl_bar1_inv_cmd(u32 boot0);
extern u64 gcl_bar1_pd0_slot_offset(u64 page_2m_index);
extern u32 gcl_bar1_plan(u64 bar1_len, u64 vram_bytes, u64 vram_free_base,
			 u64 vram_free_limit, u64 span_start_page, u64 span_pages,
			 struct gcl_bar1_plan *out);
extern u32 gcl_bar1_slide_base(u64 cur_base, u64 map_bytes, u64 vram_free_limit,
			       u64 target_pa, u64 length, u64 *out_new_base);
extern u32 gcl_bar1_rebind_seq(u32 boot0, u32 block_reg, u64 fb_len, u64 root_pa,
			       struct gcl_bar1_rebind_seq *out);
extern u32 gcl_bar1_build_tables(const struct gcl_bar1_plan *plan, u64 *pd2_out,
				 u64 *pd1_out, u64 *pd0_out, size_t pd0_cap_u64);
#endif
