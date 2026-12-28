/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef GCL_FFI_H
#define GCL_FFI_H

#include <linux/types.h>
#include "gcl_uapi.h"

struct device;
struct firmware;
struct pci_dev;
struct gcl_stage;

/* R535.113.01 GA102. Shared with Rust ga10x_boot and ga10x_wpr. */
#define RX_TABLES 21
#define RX_IMAGE 9288
#define RX_TOTAL (RX_TABLES + RX_IMAGE)
#define GCL_STAGE_PAGES 7
#define GSP_PAGES 179
struct gcl_radix_workspace {
    u64 dma[RX_TOTAL];
    __le64 tables[RX_TABLES][512];
    u64 seen[32768];
    size_t signature;
};
struct gcl_wpr_request {
    u64 fb, vga_start, staging, mask;
    __le64 metadata[512];
};
size_t gcl_ga10x_radix(const u8 *, size_t, struct gcl_radix_workspace *, size_t, u64);
u64 gcl_ga10x_wpr(const struct gcl_radix_workspace *, struct gcl_wpr_request *,
                   const u8 *, size_t);
int gcl_ga10x_link(struct gcl_radix_workspace *, u64, u64, u64, const __le64 *);
int gcl_gsp_init(u8 *, size_t, u64, u64);
int gcl_stage_open(struct pci_dev *p, u32 fixture, u32 channels, bool rom, struct gcl_stage **out);
void gcl_stage_close(struct gcl_stage *s);
#ifdef GCL_HARDWARE
int gcl_client_init(u32 step);
int gcl_stage_engine(struct gcl_stage *s, u32 boot0, u32 step);
ssize_t gcl_stage_result(struct gcl_stage *s, char *buf);
int gcl_stage_bar1_setup(struct gcl_stage *s, void __iomem *bar0, u32 boot0,
                         u64 vram_free_base, u64 vram_free_limit);
int gcl_stage_bar1_slide(struct gcl_stage *s, void __iomem *bar0,
                         u64 target_pa, u64 len);
void gcl_stage_bar1_restore(struct gcl_stage *s, void __iomem *bar0);
int gcl_stage_bar1_info(struct gcl_stage *s, struct gcl_bar1_info *info);
int gcl_stage_bar1_ioctl_slide(struct gcl_stage *s, void __iomem *bar0,
                               struct gcl_bar1_slide_req *req);
#endif
ssize_t gcl_stage_show(struct gcl_stage *s, char *buf);
unsigned int gcl_stage_reads(struct gcl_stage *s);

/* C entry points shared by the module's PCI, virtio and Rust code. */
u32 gcl_read32(void __iomem *page, u32 index);
void gcl_write32(void __iomem *page, u32 index, u32 value);
int gcl_ga10x_reference(struct device *dev, const struct firmware **image,
                         const struct firmware **loader, const struct firmware **booters);

void *gcl_vzalloc(size_t bytes);
void gcl_dep_put(void *dep);
int gcl_dep_poll(void *dep, u64 id);
void gcl_exchange_put(void *dep);
void *gcl_exchange_info(void *dep, u64 *job, u64 *len, u8 **data);
int gcl_vq_submit(void *context, u32 slot, u32 op, u32 resource_id,
                  u32 page, u64 fence);
int gcl_vq_kick(void *context);
int gcl_vq_wait(void *context, u32 *slot, u64 *fence);
void *gcl_vq_page(void *context, u32 page);
int gcl_virtio_register(void);
void gcl_virtio_unregister(void);

int gcl_edu_transfer(void *ctx, u64 src, u64 dst, u64 bytes, u32 cmd);
int gcl_lab_peer(struct pci_dev *edu_dev, void *ctx);
int gcl_edu_peer_test(struct pci_dev *p, void *ctx, void __iomem *page, u64 phys);
bool gcl_edu_peer_requested(void);
u32 gcl_gsp_load(void *ctx, size_t pos);
void gcl_gsp_publish(void *ctx, size_t pos, u32 value);
u64 gcl_gsp_time(void);
int gcl_gsp_copy(void *ctx, size_t off, u8 *data, bool write);
int gcl_gsp_platform(void *ctx, u64 *words);
void gcl_gsp_record(void *ctx, u32 mask, u32 tpcs, u32 regions, u64 bytes, const u64 *memory);
int gcl_gsp_begin(void *ctx, u32 low, u32 high);
int gcl_boot_step(void *ctx, u32 step, u64 epoch, u32 fault);
int gcl_boot_drain(void *ctx);
void gcl_boot_release(void *ctx, u32 step);
int gcl_boot_report(void *ctx, u64 epoch, u32 fault, int rc, u32 retained);
int gcl_edu_register(void);
void gcl_edu_unregister(void);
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
u64 gcl_mmu_pde_vid(u64 pa);
u64 gcl_mmu_bar1_pte_vid(u64 pa);
u64 gcl_bar1_rebind_check(u32 block_reg, u64 fb_len);
u32 gcl_bar1_is_ampere(u32 boot0);
u32 gcl_bar1_inv_cmd(u32 boot0);
u64 gcl_bar1_pd0_slot_offset(u64 page_2m_index);
u32 gcl_bar1_plan(u64 bar1_len, u64 vram_bytes, u64 vram_free_base,
                  u64 vram_free_limit, u64 span_start_page, u64 span_pages,
                  struct gcl_bar1_plan *out);
u32 gcl_bar1_slide_base(u64 cur_base, u64 map_bytes, u64 vram_free_limit,
                        u64 target_pa, u64 length, u64 *out_new_base);
u32 gcl_rs_bar1_diff_slide_range(u64 old_base_2m, u64 new_base_2m, u32 slot_count,
                                 u32 force_all, u32 *out_dirty_start,
                                 u32 *out_dirty_count);
u32 gcl_rs_bar1_slot_needs_write(u64 cached_slot_pa, u64 new_slot_pa,
                                 u32 force_all);
u32 gcl_bar1_rebind_seq(u32 boot0, u32 block_reg, u64 fb_len, u64 root_pa,
                        struct gcl_bar1_rebind_seq *out);
u32 gcl_bar1_build_tables(const struct gcl_bar1_plan *plan, u64 *pd2_out,
                          u64 *pd1_out, u64 *pd0_out, size_t pd0_cap_u64);
u32 gcl_hw_code_arena_chunks(u64 vram_bytes);
#ifndef GCL_SPAN_FFI_DECLARED
#define GCL_SPAN_FFI_DECLARED
struct gcl_vram_span {
    u64 start_page;
    u64 count_pages;
    u8 used;
};
u8 gcl_rs_span_alloc(struct gcl_vram_span *spans, u32 max_spans, u64 need_pages,
                     u64 align_2m_threshold, u8 allow_unaligned_fallback,
                     u64 *out_start_page);
u8 gcl_rs_span_alloc_top(struct gcl_vram_span *spans, u32 max_spans,
                         u64 need_pages, u64 *out_start_page);
void gcl_rs_span_return_coalesced(struct gcl_vram_span *spans, u32 max_spans,
                                  u64 start_page, u64 page_count);
u8 gcl_rs_vram_alloc_plan(struct gcl_vram_span *spans, u32 max_spans,
                          u64 need_pages, u64 bar1_mapped_base_pa,
                          u64 bar1_mapped_bytes, u8 prefer_bar1,
                          u8 bar1_active, u8 is_vmm, u8 multi_gpu,
                          u64 *out_start_page);
#endif /* GCL_SPAN_FFI_DECLARED */
#endif /* GCL_BAR1_FFI_DECLARED */

#endif
