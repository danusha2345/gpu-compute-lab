/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef GCL_BAR1_LINUX_H
#define GCL_BAR1_LINUX_H

#include <linux/mutex.h>
#include <linux/types.h>
#include "gcl_uapi.h"

#ifndef GCL_BAR1_FFI_DECLARED
#define GCL_BAR1_FFI_DECLARED
/* GSP-RM-safe sliding BAR1 VRAM window helpers (kernel/mmu_pte.rs + kernel/bar1_window.rs). */
struct gcl_bar1_plan {
	u64 map_base;
	u64 map_bytes;
	u64 n_pd0;
	u64 total_pages;
	u64 pd2_pa;
	u64 pd1_pa;
	u64 pd0_pa;
	u64 new_free_limit;
	u64 new_span_pages;
};

struct gcl_bar1_rebind_seq {
	u64 inst_pa;
	u32 needs_ampere_rebind;
	u32 inv_cmd;
	u32 inv_pdb;
	u32 inv_upper;
	u32 write_pdb_regs;
	u32 _pad;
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
#endif /* GCL_BAR1_FFI_DECLARED */

struct gcl_bar1_linux_state {
	struct mutex lock;
	u64 bar1_phys;
	u64 bar1_len;
	u64 vram_bytes;
	u64 vram_free_base;
	u64 vram_free_limit;
	u64 mapped_base_pa;
	u64 mapped_bytes;
	u64 root_pa;
	u64 pd2_pa;
	u64 pd1_pa;
	u64 pd0_pa;
	u64 n_pd0;
	u64 total_pages;
	u64 saved_root;
	u64 diag;
	u32 boot0;
	u32 block_reg;
	bool active;
};

int gcl_bar1_linux_setup(void __iomem *bar0, void __iomem *bar1_iomem,
			 u64 bar1_len, u32 boot0, u64 vram_bytes,
			 u64 vram_free_base, u64 vram_free_limit,
			 struct gcl_bar1_linux_state *state);
int gcl_bar1_linux_slide(void __iomem *bar0, struct gcl_bar1_linux_state *state,
			 u64 target_pa, u64 len);
void gcl_bar1_linux_restore(void __iomem *bar0, struct gcl_bar1_linux_state *state);
void gcl_bar1_linux_fill_info(struct gcl_bar1_linux_state *state,
			      struct gcl_bar1_info *info);
int gcl_bar1_linux_ioctl_slide(void __iomem *bar0, struct gcl_bar1_linux_state *state,
			       struct gcl_bar1_slide_req *req);

#endif /* GCL_BAR1_LINUX_H */
