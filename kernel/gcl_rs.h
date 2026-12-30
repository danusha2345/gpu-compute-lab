/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef GCL_RS_H
#define GCL_RS_H

/* Freestanding Rust FFI declarations shared with Windows KMDF (gcl_policy.obj)
 * and host C callers. Avoids Linux-only headers so it compiles cleanly under
 * WDK /kernel, Linux kbuild, and userspace C. */
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ===================== GPU Unlock Policy FFI (kernel/unlock_policy.rs) ===================== */

#define GCL_RS_UNLOCK_VENDOR_NVIDIA          0x10deu
#define GCL_RS_UNLOCK_MIN_BAR0_LEN           0x00842000ULL
#define GCL_RS_UNLOCK_MAX_CARDS              128u
#define GCL_RS_UNLOCK_MAX_WRITES             8u
#define GCL_RS_UNLOCK_MAX_PAYLOAD_SIZE       0x00010000u
#define GCL_RS_UNLOCK_SS0_UNLOCKED           0x88888888u
#define GCL_RS_UNLOCK_SS1_UNLOCKED           0x00000008u
#define GCL_RS_UNLOCK_BOOTER_MAGIC           0x314c5442u

/* Architecture IDs */
#define GCL_RS_UNLOCK_ARCH_UNKNOWN           0u
#define GCL_RS_UNLOCK_ARCH_TURING            1u
#define GCL_RS_UNLOCK_ARCH_AMPERE            2u
#define GCL_RS_UNLOCK_ARCH_HOPPER            3u
#define GCL_RS_UNLOCK_ARCH_ADA               4u
#define GCL_RS_UNLOCK_ARCH_BLACKWELL         5u

/* Recipe family IDs */
#define GCL_RS_UNLOCK_FAMILY_NONE            0u
#define GCL_RS_UNLOCK_FAMILY_TU102           1u
#define GCL_RS_UNLOCK_FAMILY_GA100           2u
#define GCL_RS_UNLOCK_FAMILY_GA10X           3u
#define GCL_RS_UNLOCK_FAMILY_AD10X           4u

/* SEC2 launch modes */
#define GCL_RS_UNLOCK_LAUNCH_DIRECT          0u
#define GCL_RS_UNLOCK_LAUNCH_HS              1u

/* Pre-unlock safety policy decisions */
#define GCL_RS_UNLOCK_DECISION_PROCEED            0u
#define GCL_RS_UNLOCK_DECISION_ALREADY_UNLOCKED   1u
#define GCL_RS_UNLOCK_DECISION_INVALID_VENDOR     2u
#define GCL_RS_UNLOCK_DECISION_INVALID_DEVICE     3u
#define GCL_RS_UNLOCK_DECISION_INVALID_BAR0       4u
#define GCL_RS_UNLOCK_DECISION_INVALID_BOOT0      5u
#define GCL_RS_UNLOCK_DECISION_UNSUPPORTED_ARCH   6u
#define GCL_RS_UNLOCK_DECISION_UNSUPPORTED_DEVICE 7u
#define GCL_RS_UNLOCK_DECISION_CHIP_MISMATCH      8u

/* Validation status codes */
#define GCL_RS_UNLOCK_OK                     0u
#define GCL_RS_UNLOCK_ERR_NULL               1u
#define GCL_RS_UNLOCK_ERR_SIZE               2u
#define GCL_RS_UNLOCK_ERR_ALIGNMENT          3u
#define GCL_RS_UNLOCK_ERR_BOUNDS             4u
#define GCL_RS_UNLOCK_ERR_MAGIC              5u
#define GCL_RS_UNLOCK_ERR_FAMILY             6u
#define GCL_RS_UNLOCK_ERR_GEOMETRY           7u

struct gcl_rs_unlock_card {
	uint16_t device;
	uint16_t _pad0;
	uint32_t chip;
	uint32_t family_id;
	uint32_t arch_id;
	uint32_t card_index;
	uint32_t supported;
};

struct gcl_rs_unlock_booter_expect {
	uint32_t image_size;
	uint32_t num_sigs;
	uint32_t sig_bytes;
	uint32_t os_data_off;
	uint32_t os_data_size;
	uint32_t app_code_size;
	uint32_t patch_loc;
	uint32_t ucode_id;
};

struct gcl_rs_unlock_family_policy {
	uint32_t family_id;
	uint32_t arch_id;
	uint32_t launch_mode;
	uint32_t fwsec_version;
	uint32_t feat_plm;
	uint32_t feat_ss0;
	uint32_t feat_ss1;
	uint32_t boot_size;
	uint32_t turing_layout;
	uint32_t has_loader;
	struct gcl_rs_unlock_booter_expect booter_expect;
};

struct gcl_rs_unlock_payload_slot {
	uint32_t value_off;
	uint32_t address_off;
};

struct gcl_rs_unlock_payload_word {
	uint32_t offset;
	uint32_t value;
};

struct gcl_rs_unlock_booter_hdr {
	uint32_t magic;
	uint32_t version;
	uint32_t ucode_id;
	uint32_t engine_id;
	uint32_t num_apps;
	uint32_t num_sigs;
	uint32_t sig_bytes;
	uint32_t hdr_sig_bytes;
	uint32_t image_size;
	uint32_t os_code_off;
	uint32_t os_code_size;
	uint32_t os_data_off;
	uint32_t os_data_size;
	uint32_t app_code_off;
	uint32_t app_code_size;
	uint32_t app_data_off;
	uint32_t app_data_size;
	uint32_t patch_loc;
};

struct gcl_rs_unlock_decision {
	uint32_t decision;
	uint32_t arch_id;
	uint32_t family_id;
	uint32_t expected_chip;
	uint32_t actual_chip;
	uint32_t card_index;
	uint32_t needs_pre_flr;
	uint32_t _pad0;
};

uint32_t gcl_rs_unlock_card_count(void);
uint32_t gcl_rs_unlock_find_card(uint16_t device, struct gcl_rs_unlock_card *out);
uint32_t gcl_rs_unlock_classify_arch(uint32_t boot0, uint16_t device);
uint32_t gcl_rs_unlock_family_policy(uint32_t family_id,
				     struct gcl_rs_unlock_family_policy *out);
uint32_t gcl_rs_unlock_validate_payload(uint32_t image_size,
					const struct gcl_rs_unlock_payload_slot *slots,
					uint32_t writes,
					const struct gcl_rs_unlock_payload_word *words,
					uint32_t word_count);
uint32_t gcl_rs_unlock_validate_booter_hdr(uint32_t family_id,
					   const struct gcl_rs_unlock_booter_hdr *hdr,
					   uint64_t fw_size);
uint32_t gcl_rs_unlock_check_safety(uint16_t vendor_id, uint16_t device_id,
				    uint32_t boot0, uint64_t bar0_len,
				    uint32_t ss0, uint32_t ss1, uint32_t wpr2_hi,
				    struct gcl_rs_unlock_decision *out);

/* ===================== VBIOS & Layout Parser FFI (kernel/vbios_610.rs) ===================== */

#define GCL_RS_VBIOS_OK                      0u
#define GCL_RS_VBIOS_ERR_EINVAL              1u
#define GCL_RS_VBIOS_ERR_EOPNOTSUPP          2u
#define GCL_RS_VBIOS_ERR_ENOENT              3u
#define GCL_RS_VBIOS_ERR_ERANGE              4u
#define GCL_RS_VBIOS_ERR_EOVERFLOW           5u

#define GCL_RS_VBIOS_MAX_ROM_LEN             (1024u * 1024u)
#define GCL_RS_VBIOS_DEFAULT_FWSEC_APP       0x85u

struct gcl_rs_vbios_fwsec {
	uint32_t version;
	uint32_t image_off;
	uint32_t image_size;
	uint32_t imem_pa;
	uint32_t imem_size;
	uint32_t imem_va;
	uint32_t imem_ns_size;
	uint32_t imem_sec_pa;
	uint32_t imem_sec_size;
	uint32_t dmem_pa;
	uint32_t data_off;
	uint32_t dmem_size;
	uint32_t pkc_off;
	uint32_t interface_off;
	uint32_t ucode_id;
	uint32_t engine_mask;
	uint32_t sig_count;
	uint32_t sig_versions;
	uint32_t sig_off;
	uint32_t sig_bytes;
};

struct gcl_rs_layout_in {
	uint64_t usable_fb;
	uint64_t vga_base;
	uint32_t mmu_lock_valid;
	uint32_t _pad0;
	uint64_t mmu_lock_low;
	uint64_t frts_size;
	uint64_t boot_size;
	uint64_t image_size;
	uint64_t nonwpr_size;
	uint64_t heap_request;
};

struct gcl_rs_layout_out {
	uint64_t reserved_top;
	uint64_t wpr_end;
	uint64_t frts_offset;
	uint64_t boot_offset;
	uint64_t gsp_offset;
	uint64_t heap_offset;
	uint64_t heap_size;
	uint64_t wpr_start;
	uint64_t nonwpr_start;
};

uint32_t gcl_rs_vbios_parse_fwsec(const uint8_t *rom, size_t length,
				  uint8_t app_id,
				  struct gcl_rs_vbios_fwsec *out);
uint32_t gcl_rs_fwsec_sig_offset(uint32_t versions, uint32_t fuse_version,
				 uint32_t sig_size, uint32_t *offset);
uint32_t gcl_rs_fwsec_patch_frts(uint8_t *image, size_t image_len,
				 const struct gcl_rs_vbios_fwsec *fw,
				 uint64_t frts_offset);
uint32_t gcl_rs_layout_compute(const struct gcl_rs_layout_in *input,
			       struct gcl_rs_layout_out *out);

/* ===================== Firmware & Prep Parser FFI (kernel/fw_prep_610.rs) ===================== */

#define GCL_RS_FW_OK                         0u
#define GCL_RS_FW_ERR_EINVAL                 1u
#define GCL_RS_FW_ERR_EOPNOTSUPP             2u
#define GCL_RS_FW_ERR_ENOENT                 3u
#define GCL_RS_FW_ERR_ERANGE                 4u
#define GCL_RS_FW_ERR_EOVERFLOW              5u

#define GCL_RS_FW_WPR_META_SIZE              256u
#define GCL_RS_FW_WPR_META_MAGIC             0xdc3aae21371a60b3ull
#define GCL_RS_FW_RADIX_PAGE                 4096u
#define GCL_RS_FW_BOOTER_MAGIC               0x314c5442u
#define GCL_RS_FW_LOADER_SIZE                768u
#define GCL_RS_FW_MAX_GSP_IMAGE              (128ull << 20)
#define GCL_RS_FW_SIG_SPAN_SIZE              4096u

struct gcl_rs_booter_hdr {
	uint32_t os_code_off;
	uint32_t os_code_size;
	uint32_t os_data_off;
	uint32_t os_data_size;
	uint32_t num_apps;
	uint32_t app_code_off;
	uint32_t app_code_size;
	uint32_t app_data_off;
	uint32_t app_data_size;
	uint32_t patch_loc;
	uint32_t ucode_id;
	uint32_t engine_id;
	uint32_t num_sigs;
	uint32_t sig_bytes;
};

struct gcl_rs_span {
	uint64_t offset;
	uint64_t size;
};

struct gcl_rs_radix_plan {
	uint64_t pages[4];
	uint64_t table_pages;
	uint64_t table_bytes;
	uint64_t data_bytes;
};

struct gcl_rs_boot_desc {
	uint32_t code_offset;
	uint32_t data_offset;
	uint32_t manifest_offset;
	uint32_t image_size;
};

struct gcl_rs_wpr_args {
	uint64_t fb_size;
	uint64_t vga_offset;
	uint64_t frts_size;
	uint64_t signature_dma;
	uint64_t signature_size;
	uint64_t radix_dma;
	uint64_t image_size;
	uint64_t boot_dma;
	struct gcl_rs_boot_desc boot;
};

uint32_t gcl_rs_fw_fuse_version(uint32_t raw);
uint32_t gcl_rs_fw_booter_patch(uint8_t *image, uint32_t image_size,
				const struct gcl_rs_booter_hdr *hdr,
				const uint8_t *signatures, uint32_t sig_bytes,
				uint32_t fuse_ver);
uint32_t gcl_rs_fw_elf_section(const uint8_t *elf, size_t length,
			       const uint8_t *name, size_t name_len,
			       struct gcl_rs_span *span);
uint32_t gcl_rs_fw_radix_plan(uint64_t size, struct gcl_rs_radix_plan *plan);
uint32_t gcl_rs_fw_boot_desc_parse(const uint8_t *data, size_t size,
				   uint32_t image_size,
				   struct gcl_rs_boot_desc *out);
uint32_t gcl_rs_fw_radix_page(uint8_t *out, size_t out_len,
			      const uint64_t *children, size_t count);
uint32_t gcl_rs_fw_wpr_meta_pack(uint8_t *out, size_t out_len,
				 const struct gcl_rs_layout_out *layout,
				 const struct gcl_rs_wpr_args *args);
uint32_t gcl_rs_fw_dma_cmd(uint32_t imem, uint32_t secure);
uint32_t gcl_rs_fw_validate_booter(const uint8_t *data, size_t size,
				   const struct gcl_rs_unlock_booter_expect *expect,
				   struct gcl_rs_booter_hdr *out);
uint32_t gcl_rs_fw_parse_gsp_elf(const uint8_t *elf, size_t length,
				 const uint8_t *sig_section,
				 size_t sig_section_len,
				 struct gcl_rs_span *image_span,
				 struct gcl_rs_span *sig_span,
				 struct gcl_rs_radix_plan *radix);

/* ===================== Hardware Packet & Descriptor Builders (kernel/hw_packets.rs) ===================== */

#define GCL_RS_PKT_SUBCH_HOST                0u
#define GCL_RS_PKT_SUBCH_COMPUTE             1u
#define GCL_RS_PKT_SUBCH_COPY                4u

#define GCL_RS_PKT_PB_OP_INC                 1u
#define GCL_RS_PKT_PB_OP_NON_INC             2u
#define GCL_RS_PKT_PB_OP_ONE_INC             3u
#define GCL_RS_PKT_PB_OP_IMMD                4u

#define GCL_RS_PKT_GPFIFO_FLAG_WAIT          1u

#define GCL_RS_PKT_QMD_V2_2                  2u
#define GCL_RS_PKT_QMD_V3_0                  3u
#define GCL_RS_PKT_QMD_V4_0                  4u

#define GCL_RS_PKT_GSP_PAGE_BYTES            4096u
#define GCL_RS_PKT_GSP_MQ_HDR_BYTES          48u
#define GCL_RS_PKT_GSP_RPC_HDR_BYTES         32u
#define GCL_RS_PKT_GSP_RPC_VERSION           0x03000000u
#define GCL_RS_PKT_GSP_RPC_SIGNATURE         0x43505256u
#define GCL_RS_PKT_GSP_RPC_REQUEST_RESULT    0xffffffffu

struct gcl_rs_ce2_copy_desc {
	uint32_t copy_class;
	uint32_t launch_flags;
	uint64_t src_va;
	uint64_t dst_va;
	uint32_t line_length;
	uint32_t line_count;
	uint32_t src_pitch;
	uint32_t dst_pitch;
	uint64_t sem_va;
	uint32_t sem_payload;
	uint32_t sem_flags;
};

uint64_t gcl_rs_pkt_gpfifo_entry(uint64_t va, uint32_t words, uint32_t flags);
uint32_t gcl_rs_pkt_gpfifo_push(uint64_t *ring, uint32_t ring_entries,
				uint32_t put, uint64_t va, uint32_t words,
				uint32_t flags);
uint32_t gcl_rs_pkt_pramin_window(uint64_t pa, uint32_t aperture_base,
				  uint32_t *out_sel, uint32_t *out_off);

uint32_t gcl_rs_pkt_pb_hdr(uint32_t op, uint32_t subch, uint32_t mthd,
			   uint32_t count);
uint32_t gcl_rs_pkt_pb_hdr_inc(uint32_t subch, uint32_t mthd, uint32_t count);
uint32_t gcl_rs_pkt_pb_hdr_non_inc(uint32_t subch, uint32_t mthd,
				   uint32_t count);
uint32_t gcl_rs_pkt_pb_hdr_immd(uint32_t subch, uint32_t mthd, uint32_t data);
uint32_t gcl_rs_pkt_media_submit_pb(uint32_t *out, uint32_t out_cap,
				    const uint32_t *words, uint32_t word_count,
				    uint64_t sem_va, uint32_t tag,
				    uint32_t sem_flags);

uint32_t gcl_rs_pkt_ce2_copy_build(uint32_t *out, uint32_t out_cap,
				   const struct gcl_rs_ce2_copy_desc *desc);
uint32_t gcl_rs_pkt_ce2_doorbell_tokens(uint32_t runlist, uint32_t chid,
					uint32_t *out_tokens,
					uint32_t max_tokens);
uint32_t gcl_rs_pkt_sm_copy_u4_params(uint64_t src_va, uint64_t dst_va,
				      uint64_t copy_bytes, uint32_t max_blocks,
				      uint32_t *out_blocks, uint8_t *out_params,
				      uint32_t params_cap);

uint32_t gcl_rs_pkt_qmd_set_cta_dims(uint32_t *qmd, uint32_t qmd_words,
				     uint32_t version, uint32_t gx, uint32_t gy,
				     uint32_t gz, uint32_t bx, uint32_t by,
				     uint32_t bz);
uint32_t gcl_rs_pkt_qmd_set_resources(uint32_t *qmd, uint32_t qmd_words,
				      uint32_t version, uint32_t boot0,
				      uint32_t shared_bytes,
				      uint32_t regs_packed, uint32_t bx,
				      uint32_t by, uint32_t bz);
uint32_t gcl_rs_pkt_qmd_set_cb(uint32_t *qmd, uint32_t qmd_words,
			       uint32_t version, uint32_t slot, uint64_t va,
			       uint32_t size_bytes, uint32_t valid,
			       uint32_t invalidate);
uint32_t gcl_rs_pkt_qmd_set_release_sem(uint32_t *qmd, uint32_t qmd_words,
					uint32_t version, uint32_t slot,
					uint64_t sem_va, uint32_t payload,
					uint32_t enable, uint32_t wfi);
uint32_t gcl_rs_pkt_qmd_select_qmd5(uint32_t is_first, uint32_t data_dirty,
				    uint32_t use_meta, uint32_t code_changed);

uint32_t gcl_rs_pkt_gsp_checksum(const uint8_t *data, size_t len);
uint32_t gcl_rs_pkt_gsp_rpc_hdr_pack(uint8_t *out, size_t out_len,
				     uint32_t func, uint32_t payload_len,
				     uint32_t result, uint32_t rpc_seq);
size_t gcl_rs_pkt_gsp_frame_wire_len(size_t payload_len);
uint32_t gcl_rs_pkt_gsp_msg_frame_pack(uint8_t *out, size_t out_len,
				       uint32_t mq_seq, uint32_t func,
				       uint32_t rpc_seq, uint32_t result,
				       const uint8_t *payload,
				       size_t payload_len);
uint32_t gcl_rs_pkt_gsp_msg_frame_verify(const uint8_t *frame, size_t frame_len,
					 uint32_t *out_func,
					 uint32_t *out_payload_len,
					 uint32_t *out_rpc_result);

/* ===================== GPU Unlock Transaction FSM FFI (kernel/unlock_fsm.rs) ===================== */

#define GCL_RS_UFSM_OK                       0u
#define GCL_RS_UFSM_ERR_EINVAL               1u
#define GCL_RS_UFSM_ERR_ENODEV               2u
#define GCL_RS_UFSM_ERR_EIO                  3u
#define GCL_RS_UFSM_ERR_EBUSY                4u
#define GCL_RS_UFSM_ERR_EALREADY             5u
#define GCL_RS_UFSM_ERR_ERANGE               6u
#define GCL_RS_UFSM_ERR_EOPNOTSUPP           7u
#define GCL_RS_UFSM_ERR_EPROTO               8u

#define GCL_RS_UFSM_STATE_ALLOCATED          0u
#define GCL_RS_UFSM_STATE_PUBLISHED          1u
#define GCL_RS_UFSM_STATE_ACTIVE             2u
#define GCL_RS_UFSM_STATE_STOCK              3u
#define GCL_RS_UFSM_STATE_QUIESCED           4u

#define GCL_RS_UFSM_COMPLETION_HALT_RESET_PLM 0u
#define GCL_RS_UFSM_COMPLETION_ECHO          1u
#define GCL_RS_UFSM_COMPLETION_MARKER        2u
#define GCL_RS_UFSM_COMPLETION_ZERO          3u

#define GCL_RS_UFSM_RB_MATCH                 0u
#define GCL_RS_UFSM_RB_OPTIONAL_MISMATCH     1u
#define GCL_RS_UFSM_RB_MISMATCH              2u
#define GCL_RS_UFSM_RB_INACCESSIBLE          3u

struct gcl_rs_ufsm_plm_fields {
	uint32_t rd;
	uint32_t wr;
	uint32_t src;
	uint32_t rv;
	uint32_t wv;
};

struct gcl_rs_ufsm_layout_decoded {
	struct gcl_rs_layout_in layout_in;
	uint64_t mmu_hi;
	uint64_t mmu_top;
	uint32_t top_lock;
	uint32_t _pad0;
};

struct gcl_rs_ufsm_fwsec_result {
	uint32_t frts_lo;
	uint32_t frts_hi;
	uint64_t frts_end;
};

struct gcl_rs_ufsm_boot_eval_in {
	uint32_t identity;
	uint32_t expected_identity;
	uint32_t ctl;
	uint32_t engine;
	uint32_t reset_plm;
	uint32_t mailbox0;
	uint32_t mailbox1;
	uint32_t completion_mode;
	uint32_t marker;
	uint32_t reset_asserted;
	uint32_t reset_released;
	uint32_t reloaded;
	uint32_t started;
	uint32_t _pad0;
	uint64_t meta_dma;
};

struct gcl_rs_ufsm_boot_eval_out {
	uint32_t invocation_halted;
	uint32_t fresh;
	uint32_t cleanup_complete;
	uint32_t _pad0;
};

struct gcl_rs_ufsm_quiesce_in {
	uint32_t devsta_ok;
	uint32_t devsta;
	uint32_t cpuctl;
	uint32_t wpr_lo;
	uint32_t wpr_hi;
	uint32_t ss0;
	uint32_t ss1;
	uint32_t plm;
};

uint32_t gcl_rs_ufsm_inaccessible(uint32_t value);
uint32_t gcl_rs_ufsm_is_badf(uint32_t value);
uint32_t gcl_rs_ufsm_pci_identity(uint16_t vendor, uint16_t device);
uint32_t gcl_rs_ufsm_booter_image_bytes(uint32_t os_data_off, uint32_t os_data_size);
uint32_t gcl_rs_ufsm_wpr2_decode(uint32_t wpr_lo, uint32_t wpr_hi,
				 uint64_t *out_start, uint64_t *out_end);
uint32_t gcl_rs_ufsm_decode_plm(uint32_t plm, struct gcl_rs_ufsm_plm_fields *out);
uint32_t gcl_rs_ufsm_check_chip_id(uint32_t pmc_boot_0, uint32_t expected_chip);

uint32_t gcl_rs_ufsm_should_retain_dma(uint32_t firmware_started, uint32_t state);
uint32_t gcl_rs_ufsm_needs_stock_restore(int32_t err, uint32_t state);
uint32_t gcl_rs_ufsm_can_publish(uint32_t state, uint64_t meta_dma,
				 uint64_t sig_dma, uint64_t stock_dma,
				 uint32_t pages_allocated);
uint32_t gcl_rs_ufsm_can_restore_stock(uint32_t state);
uint32_t gcl_rs_ufsm_wpr_meta_patch_sig(uint8_t *meta, size_t meta_len,
					uint64_t sig_dma, uint64_t sig_size);

uint32_t gcl_rs_ufsm_turing_fb_range_ready(uint32_t range);
uint32_t gcl_rs_ufsm_decode_turing_layout(uint32_t range, uint32_t vga_reg,
					  uint64_t boot_size, uint64_t image_size,
					  struct gcl_rs_ufsm_layout_decoded *out);
uint32_t gcl_rs_ufsm_decode_ampere_layout(uint32_t mb, uint32_t vga,
					  uint32_t plm, uint32_t lo, uint32_t hi,
					  uint64_t boot_size, uint64_t image_size,
					  struct gcl_rs_ufsm_layout_decoded *out);
uint32_t gcl_rs_ufsm_check_scrub_floor(uint32_t turing_layout, uint64_t usable_fb,
				       uint64_t nonwpr_start);

uint32_t gcl_rs_ufsm_radix_leaf_slice(uint64_t table_pages, uint32_t page_index,
				      uint64_t image_size, uint64_t *out_offset,
				      size_t *out_len);
uint32_t gcl_rs_ufsm_radix_child_slice(const uint64_t *pages, uint32_t level,
				       uint32_t node_index,
				       uint32_t *out_child_start,
				       uint32_t *out_child_count);

uint32_t gcl_rs_ufsm_check_claim_power_flr(uint32_t current_state_is_d0,
					   uint32_t current_state_is_unknown,
					   uint32_t pm_cap, uint32_t pmcsr_ok,
					   uint16_t pmcsr, uint32_t no_flr_reset,
					   uint32_t is_pcie, uint32_t devcap_ok,
					   uint32_t devcap);
uint32_t gcl_rs_ufsm_eval_gfw_entry(uint32_t plm, uint32_t ss0, uint32_t ss1,
				    uint32_t wpr_hi);
uint32_t gcl_rs_ufsm_eval_resume_entry(uint32_t wpr_hi, uint32_t ss0, uint32_t ss1);

uint32_t gcl_rs_ufsm_check_fwsec_compat(uint32_t fw_version,
					uint32_t expected_version,
					uint32_t engine_mask);
uint32_t gcl_rs_ufsm_eval_fwsec_result(uint32_t scratch, uint32_t wpr_lo,
				       uint32_t wpr_hi, uint64_t frts_offset,
				       uint64_t frts_size, uint64_t wpr_end,
				       struct gcl_rs_ufsm_fwsec_result *out);

uint32_t gcl_rs_ufsm_eval_boot_completion(const struct gcl_rs_ufsm_boot_eval_in *input,
					  struct gcl_rs_ufsm_boot_eval_out *out);

uint32_t gcl_rs_ufsm_pack_write_batch(size_t total, size_t start_idx,
				      size_t per_launch, size_t *out_indices,
				      size_t *out_count);
uint32_t gcl_rs_ufsm_check_prelaunch(uint32_t state, uint32_t has_prior,
				     uint32_t invocation_halted, uint32_t before,
				     uint32_t engine);
uint32_t gcl_rs_ufsm_eval_write_readback(uint32_t value, uint32_t expect,
					 uint32_t optional, uint32_t observed,
					 uint32_t *out_expected);

uint32_t gcl_rs_ufsm_check_pre_flr_selectors(uint32_t state, uint32_t ss0,
					     uint32_t ss1);
uint32_t gcl_rs_ufsm_check_pre_flr_bme_chip(uint16_t cmd, uint32_t chip);
uint32_t gcl_rs_ufsm_check_post_flr_pci(uint32_t identity,
					uint32_t expected_identity, uint16_t cmd,
					const uint32_t *saved_bars,
					const uint32_t *live_bars,
					uint32_t *out_bad_bar);
uint32_t gcl_rs_ufsm_eval_post_flr_quiesce(const struct gcl_rs_ufsm_quiesce_in *input,
					   uint32_t *out_quiesced);

/* ===================== Falcon / RISC-V / SEC2 Transport FFI (kernel/falcon_610.rs) ===================== */

#define GCL_RS_FALCON_OK                         0u
#define GCL_RS_FALCON_ERR_EINVAL                 1u
#define GCL_RS_FALCON_ERR_ERANGE                 2u

#define GCL_RS_FALCON_POLL_MATCH                 0u
#define GCL_RS_FALCON_POLL_PENDING               1u
#define GCL_RS_FALCON_POLL_INACCESSIBLE          2u

#define GCL_RS_FALCON_PMC_BOOT_0                 0x00000000u
#define GCL_RS_FALCON_REG_MAILBOX0               0x00000040u
#define GCL_RS_FALCON_REG_MAILBOX1               0x00000044u
#define GCL_RS_FALCON_REG_RM                     0x00000084u
#define GCL_RS_FALCON_REG_HWCFG2                 0x000000f4u
#define GCL_RS_FALCON_REG_CPUCTL                 0x00000100u
#define GCL_RS_FALCON_REG_BOOTVEC                0x00000104u
#define GCL_RS_FALCON_REG_HWCFG                  0x00000108u
#define GCL_RS_FALCON_REG_DMACTL                 0x0000010cu
#define GCL_RS_FALCON_REG_DMATRFBASE             0x00000110u
#define GCL_RS_FALCON_REG_DMATRFMOFFS            0x00000114u
#define GCL_RS_FALCON_REG_DMATRFCMD              0x00000118u
#define GCL_RS_FALCON_REG_DMATRFFBOFFS           0x0000011cu
#define GCL_RS_FALCON_REG_DMATRFBASE1            0x00000128u
#define GCL_RS_FALCON_REG_CPUCTL_ALIAS           0x00000130u
#define GCL_RS_FALCON_REG_IMEMC                  0x00000180u
#define GCL_RS_FALCON_REG_IMEMD                  0x00000184u
#define GCL_RS_FALCON_REG_IMEMT                  0x00000188u
#define GCL_RS_FALCON_REG_DMEMC                  0x000001c0u
#define GCL_RS_FALCON_REG_DMEMD                  0x000001c4u
#define GCL_RS_FALCON_REG_ENGINE                 0x000003c0u

#define GCL_RS_FBIF_REG_CTL                      0x00000024u
#define GCL_RS_FALCON2_REG_MOD_SEL               0x00000180u
#define GCL_RS_FALCON2_REG_BROM_CURR_UCODE_ID    0x00000198u
#define GCL_RS_FALCON2_REG_BROM_ENGIDMASK        0x0000019cu
#define GCL_RS_FALCON2_REG_BROM_PARAADDR         0x00000210u
#define GCL_RS_RISCV_REG_BCR_CTRL                0x00000668u

#define GCL_RS_FALCON_ENGINE_RESET_BIT           (1u << 0)
#define GCL_RS_FALCON_ENGINE_PROPAGATION_CYCLES  10u
#define GCL_RS_FALCON_HWCFG2_RISCV_BIT           (1u << 10)
#define GCL_RS_FALCON_HWCFG2_MEM_SCRUBBING_BIT   (1u << 12)
#define GCL_RS_FALCON_HWCFG2_RESET_READY_BIT     (1u << 31)
#define GCL_RS_RISCV_BCR_CTRL_FALCON_MASK        0x11u
#define GCL_RS_RISCV_BCR_CTRL_FALCON_EXPECT      0x01u
#define GCL_RS_FALCON_CPUCTL_STARTCPU_BIT        (1u << 1)
#define GCL_RS_FALCON_CPUCTL_HALTED_BIT          (1u << 4)
#define GCL_RS_FALCON_DMATRFCMD_FULL_BIT         (1u << 0)
#define GCL_RS_FALCON_DMATRFCMD_IDLE_BIT         (1u << 1)
#define GCL_RS_FALCON_DMA_CHUNK_BYTES            256u
#define GCL_RS_FALCON_LOADER_CODE_BYTES          512u
#define GCL_RS_FALCON_LOADER_DESC_WORDS          21u
#define GCL_RS_FALCON_LOADER_BOOTVEC             0xfd00u

struct gcl_rs_falcon_dma_plan {
	uint32_t base_lo;
	uint32_t base_hi;
	uint32_t chunks;
	uint32_t rounded_size;
};

struct gcl_rs_falcon_hs_in {
	uint64_t dma;
	uint32_t code_off;
	uint32_t code_size;
	uint32_t code_va;
	uint32_t code_pa;
	uint32_t os_code_off;
	uint32_t os_code_size;
	uint32_t data_off;
	uint32_t data_size;
	uint32_t data_pa;
	uint32_t sig_dmem;
	uint32_t engine_mask;
	uint32_t ucode_id;
};

struct gcl_rs_falcon_hs_plan {
	uint64_t code_src;
	uint64_t os_code_src;
	uint64_t data_src;
	uint32_t os_dma_cmd;
	uint32_t code_dma_cmd;
	uint32_t data_dma_cmd;
	uint32_t brom_paraaddr;
	uint32_t brom_engidmask;
	uint32_t brom_curr_ucode_id;
	uint32_t brom_mod_sel;
	uint32_t bootvec;
};

struct gcl_rs_falcon_loader_in {
	uint64_t dma;
	uint64_t loader_size;
	uint32_t has_loader;
	uint32_t data_off;
	uint32_t imem_pa;
	uint32_t imem_ns_size;
	uint32_t imem_sec_pa;
	uint32_t imem_sec_size;
	uint32_t dmem_size;
	uint32_t _pad0;
};

uint32_t gcl_rs_falcon_inaccessible(uint32_t value);
uint32_t gcl_rs_falcon_poll_eval(uint32_t read_err, uint32_t value,
				 uint32_t mask, uint32_t expect);
uint32_t gcl_rs_falcon_reg_addr(uint32_t base, uint32_t reg_offset);
uint32_t gcl_rs_falcon_fbif_transcfg_addr(uint32_t fbif_base, uint32_t index);
uint32_t gcl_rs_falcon_engine_reset_val(uint32_t engine, uint32_t assert_reset);
uint32_t gcl_rs_falcon_has_riscv(uint32_t hwcfg2);
uint32_t gcl_rs_falcon_riscv_needs_switch(uint32_t bcr_ctrl);
uint32_t gcl_rs_falcon_cpuctl_is_halted(uint32_t cpuctl);
uint32_t gcl_rs_falcon_cpuctl_start_addr(uint32_t base, uint32_t cpuctl);
uint32_t gcl_rs_falcon_fbif_ctl_enable_phys(uint32_t ctl);
uint32_t gcl_rs_falcon_fbif_transcfg_phys_coh(uint32_t transcfg);
uint32_t gcl_rs_falcon_dmactl_disable_ctx_req(uint32_t dmactl);
uint32_t gcl_rs_falcon_dma_valid(uint32_t dest, uint32_t mem_off,
				 uint64_t src, uint32_t size);
uint32_t gcl_rs_falcon_dma_plan(uint32_t dest, uint32_t mem_off,
				uint64_t src, uint32_t size,
				struct gcl_rs_falcon_dma_plan *out);
uint32_t gcl_rs_falcon_hs_plan(const struct gcl_rs_falcon_hs_in *input,
			       struct gcl_rs_falcon_hs_plan *out);
uint32_t gcl_rs_falcon_loader_validate(const struct gcl_rs_falcon_loader_in *input);
uint32_t gcl_rs_falcon_loader_imem_dst(uint32_t hwcfg, uint32_t *out_dst);
uint32_t gcl_rs_falcon_loader_pack_desc(const struct gcl_rs_falcon_loader_in *input,
					uint32_t *out_desc, uint32_t desc_words);
uint32_t gcl_rs_falcon_dmemc_cmd(uint32_t offset, uint32_t auto_inc_write);
uint32_t gcl_rs_falcon_imemc_cmd(uint32_t offset, uint32_t auto_inc_write,
				 uint32_t secure);
uint32_t gcl_rs_falcon_imem_tag(uint32_t addr);
uint32_t gcl_rs_falcon_loader_imem_tag(uint32_t byte_off);
uint32_t gcl_rs_falcon_dma_cmd(uint32_t imem, uint32_t secure);

/* ===================== IOCTL Validation & Framing Policy FFI (kernel/ioctl_policy.rs) ===================== */

#define GCL_RS_IOCTL_OK                         0u
#define GCL_RS_IOCTL_ERR_NULL                   1u
#define GCL_RS_IOCTL_ERR_BUFFER_TOO_SMALL       2u
#define GCL_RS_IOCTL_ERR_INVALID_MAGIC          3u
#define GCL_RS_IOCTL_ERR_INVALID_PARAM          4u
#define GCL_RS_IOCTL_ERR_OVERFLOW               5u
#define GCL_RS_IOCTL_ERR_OUT_OF_RANGE           6u

#define GCL_RS_IOCTL_PREPROC_NONE               0u
#define GCL_RS_IOCTL_PREPROC_READ_BOOT0         1u
#define GCL_RS_IOCTL_PREPROC_MEM_INFO           2u

#define GCL_RS_XFER_KIND_INVALID                0u
#define GCL_RS_XFER_KIND_D2D_BATCH              1u
#define GCL_RS_XFER_KIND_D2D_2D                 2u
#define GCL_RS_XFER_KIND_D2D_VRAM_TO_UVA        3u
#define GCL_RS_XFER_KIND_D2D_UVA_TO_VRAM        4u
#define GCL_RS_XFER_KIND_ASYNC_UVA_TO_VRAM      5u
#define GCL_RS_XFER_KIND_ASYNC_VRAM_TO_UVA      6u
#define GCL_RS_XFER_KIND_HOST_GPU_VRAM          7u
#define GCL_RS_XFER_KIND_HOST_SYSMEM_CHUNKS     8u
#define GCL_RS_XFER_KIND_HOST_STAGE_BUF         9u
#define GCL_RS_XFER_KIND_NOOP                   10u

struct gcl_rs_ioctl_load_plan {
	uint32_t text_len;
	uint32_t c2_len;
	uint32_t cb3_bytes;
	uint32_t cb4_bytes;
	uint32_t is_native;
	uint32_t _pad0;
};

struct gcl_rs_ioctl_load_batch_plan {
	uint32_t count;
	uint32_t table_bytes;
	uint32_t cb3_bytes;
	uint32_t cb4_bytes;
};

struct gcl_rs_ioctl_graph_plan {
	uint32_t is_update;
	uint32_t in_handle;
	uint32_t count;
	uint32_t _pad0;
	uint64_t items_bytes;
};

struct gcl_rs_ioctl_pin_uva_plan {
	uint64_t base;
	uint64_t page_off;
	uint64_t total_bytes;
	uint64_t total_pages;
	uint32_t cached_pin;
	uint32_t _pad0;
};

struct gcl_rs_ioctl_alloc_vram_plan {
	uint64_t aligned_len;
	uint32_t prefer_bar1;
	uint32_t force_multi_gpu;
	uint32_t try_gpu_vram;
	uint32_t try_sysmem;
	uint32_t sysmem_pages;
	uint32_t sysmem_chunks;
};

struct gcl_rs_ioctl_mmio_view_plan {
	uint64_t aligned_pa;
	size_t offset_in_view;
	size_t view_size;
};

struct gcl_rs_ioctl_launch_batch_plan {
	uint32_t count;
	uint32_t is_sync;
	uint64_t items_bytes;
};

struct gcl_rs_ioctl_xfer_plan {
	uint32_t kind;
	uint32_t requires_buf;
	uint32_t is_write_dir;
	uint32_t needs_wait_pending;
	uint32_t bumps_seq;
	uint32_t _pad0;
	uint64_t copy_bytes;
};

uint32_t gcl_rs_ioctl_validate_req_pkt(size_t input_len, uint64_t hdr_ptr,
				       uint32_t hdr_bytes, uint64_t rep_ptr,
				       uint32_t rep_bytes);
uint32_t gcl_rs_ioctl_validate_req_hdr(const uint64_t *hdr);
uint32_t gcl_rs_ioctl_classify_preprocess_req(uint32_t is_req_ioctl,
					      size_t input_len,
					      uint32_t is_user_mode,
					      uint32_t is_passive_level,
					      uint32_t has_sys_buf,
					      uint32_t hw_ready,
					      uint64_t hdr_ptr,
					      uint32_t hdr_bytes,
					      uint64_t rep_ptr,
					      uint32_t rep_bytes);
uint32_t gcl_rs_ioctl_classify_preprocess_op(const uint64_t *hdr);
uint32_t gcl_rs_ioctl_pack_reply_hdr(uint64_t *rep, uint64_t opcode);
uint32_t gcl_rs_ioctl_pack_boot0_reply(uint64_t *rep, uint32_t boot0,
				       uint32_t board_id, uint32_t sm_count,
				       uint64_t l2_bytes, uint32_t bus_bits,
				       uint64_t packed_counts);
uint32_t gcl_rs_ioctl_pack_mem_info_reply(uint64_t *rep, uint64_t total_vram,
					  uint32_t vram_ready,
					  uint64_t hw_free_vram,
					  uint64_t pool_off);
uint32_t gcl_rs_ioctl_plan_load(uint64_t put_ptr, uint32_t put_bytes,
				uint64_t native_flag, uint64_t raw_c2_len,
				uint64_t raw_cb3_bytes, uint64_t raw_cb4_bytes,
				struct gcl_rs_ioctl_load_plan *out);
uint32_t gcl_rs_ioctl_plan_load_batch(uint64_t raw_count, uint64_t put_ptr,
				      uint32_t put_bytes,
				      uint64_t raw_cb3_bytes,
				      uint64_t raw_cb4_bytes,
				      struct gcl_rs_ioctl_load_batch_plan *out);
uint32_t gcl_rs_ioctl_validate_load_batch_item(uint32_t text_off,
					       uint32_t text_len,
					       uint32_t c2_off,
					       uint32_t c2_len,
					       uint32_t blob_bytes);
uint32_t gcl_rs_ioctl_validate_prog_id(uint64_t raw_id,
				       uint32_t *out_slot_0based);
uint32_t gcl_rs_ioctl_validate_unload_batch(uint64_t put_ptr,
					    uint32_t put_bytes,
					    uint32_t *out_count);
uint32_t gcl_rs_ioctl_validate_cb_upload(uint32_t slot, uint64_t put_ptr,
					 uint32_t put_bytes);
uint32_t gcl_rs_ioctl_plan_graph_op(uint64_t opcode, uint64_t hdr2,
				    uint64_t hdr3, uint64_t put_ptr,
				    uint32_t put_bytes,
				    struct gcl_rs_ioctl_graph_plan *out);
uint32_t gcl_rs_ioctl_validate_graph_handle(uint64_t raw_handle,
					    uint32_t *out_slot_0based);
uint32_t gcl_rs_ioctl_validate_pin_user(uint64_t uaddr, uint64_t len);
uint32_t gcl_rs_ioctl_plan_pin_uva(uint64_t uaddr, uint64_t raw_len_flags,
				   struct gcl_rs_ioctl_pin_uva_plan *out);
uint32_t gcl_rs_ioctl_validate_media_submit(uint64_t put_ptr,
					    uint32_t put_bytes,
					    uint32_t *out_word_count);
uint32_t gcl_rs_ioctl_validate_tex_set(uint64_t put_ptr, uint32_t put_bytes);
uint32_t gcl_rs_ioctl_validate_rm_control(uint64_t raw_bytes, uint64_t put_ptr,
					  uint32_t put_bytes,
					  uint32_t *out_rm_bytes);
uint32_t gcl_rs_ioctl_plan_alloc_vram(uint64_t req_bytes, uint64_t flags,
				      uint32_t hw_ready, uint32_t vram_ready,
				      uint32_t has_dma_enabler,
				      uint64_t vram_free_base,
				      uint64_t vram_free_limit,
				      struct gcl_rs_ioctl_alloc_vram_plan *out);
uint32_t gcl_rs_ioctl_vram_pool_fits(uint64_t pool_off, uint64_t alen,
				     uint64_t total_vram);
uint32_t gcl_rs_ioctl_vmm_bytes_to_pages(uint64_t size_bytes,
					 uint32_t *out_pages);
uint32_t gcl_rs_ioctl_validate_vmm_phys_handle(uint64_t raw_handle,
					       uint32_t *out_slot_0based);
uint32_t gcl_rs_ioctl_plan_mmio_view(uint64_t phys_addr, size_t bytes,
				     uint64_t bar0_pa, size_t bar0_len,
				     struct gcl_rs_ioctl_mmio_view_plan *out);
uint32_t gcl_rs_ioctl_validate_launch_req(size_t input_len, uint64_t magic,
					  uint32_t prog_id,
					  uint32_t *out_slot_0based);
uint32_t gcl_rs_ioctl_clamp_launch_param_bytes(uint32_t param_bytes);
uint32_t gcl_rs_ioctl_plan_launch_batch(size_t input_len, uint64_t magic,
					uint32_t count, uint32_t pad,
					struct gcl_rs_ioctl_launch_batch_plan *out);
uint32_t gcl_rs_ioctl_plan_vram_xfer(size_t input_len, uint64_t magic,
				     uint32_t buf_id, uint32_t is_write,
				     uint64_t offset, uint64_t len,
				     uint64_t user_ptr, uint32_t buf_used,
				     uint32_t buf_is_gpu_vram,
				     uint32_t buf_has_chunks, uint64_t buf_len,
				     uint32_t has_xfer_cpu,
				     struct gcl_rs_ioctl_xfer_plan *out);


/* ===================== WDDM 3.x / MCDM Policy FFI (kernel/wddm_policy.rs) ===================== */

#define GCL_RS_WDDM_OK                         0u
#define GCL_RS_WDDM_ERR_NULL                   1u
#define GCL_RS_WDDM_ERR_RANGE                  2u
#define GCL_RS_WDDM_ERR_UNSUPPORTED            3u
#define GCL_RS_WDDM_ERR_OVERFLOW               4u

#define GCL_RS_WDDM_VENDOR_NVIDIA              0x10deu
#define GCL_RS_WDDM_VENDOR_AMD                 0x1002u
#define GCL_RS_WDDM_VENDOR_INTEL               0x8086u

#define GCL_RS_WDDM_ARCH_UNKNOWN               0u
#define GCL_RS_WDDM_ARCH_NV_TURING             1u
#define GCL_RS_WDDM_ARCH_NV_AMPERE             2u
#define GCL_RS_WDDM_ARCH_NV_ADA                3u
#define GCL_RS_WDDM_ARCH_NV_HOPPER             4u
#define GCL_RS_WDDM_ARCH_NV_BLACKWELL          5u
#define GCL_RS_WDDM_ARCH_INTEL_XE              10u
#define GCL_RS_WDDM_ARCH_AMD_GFX               20u

#define GCL_RS_WDDM_VER_3_0                    0x3000u
#define GCL_RS_WDDM_VER_3_1                    0x3100u
#define GCL_RS_WDDM_VER_3_2                    0x3200u

#define GCL_RS_WDDM_PAGE_4K                    4096ULL
#define GCL_RS_WDDM_PAGE_64K                   65536ULL
#define GCL_RS_WDDM_PAGE_2M                    2097152ULL

#define GCL_RS_WDDM_MAX_SEGMENTS               4u
#define GCL_RS_WDDM_SEG_LOCAL_CPU_VISIBLE      1u
#define GCL_RS_WDDM_SEG_LOCAL_NON_VISIBLE      2u
#define GCL_RS_WDDM_SEG_SYSTEM_APERTURE        3u

#define GCL_RS_WDDM_SEG_FLAG_CPU_VISIBLE           (1u << 0)
#define GCL_RS_WDDM_SEG_FLAG_APERTURE              (1u << 1)
#define GCL_RS_WDDM_SEG_FLAG_CACHE_COHERENT        (1u << 2)
#define GCL_RS_WDDM_SEG_FLAG_POPULATED_FROM_SYSTEM (1u << 3)
#define GCL_RS_WDDM_SEG_FLAG_PRESERVED_STANDBY     (1u << 4)

#define GCL_RS_WDDM_NODE_COUNT                 4u
#define GCL_RS_WDDM_ENGINE_3D                  1u
#define GCL_RS_WDDM_ENGINE_VIDEO_DECODE        2u
#define GCL_RS_WDDM_ENGINE_VIDEO_ENCODE        3u
#define GCL_RS_WDDM_ENGINE_COPY                6u

#define GCL_RS_WDDM_ALLOC_CPU_VISIBLE          (1u << 0)
#define GCL_RS_WDDM_ALLOC_SYSTEM_ONLY          (1u << 1)
#define GCL_RS_WDDM_ALLOC_LARGE_PAGE           (1u << 2)
#define GCL_RS_WDDM_ALLOC_PRIMARY              (1u << 3)
#define GCL_RS_WDDM_ALLOC_SHARED               (1u << 4)
#define GCL_RS_WDDM_ALLOC_CACHED               (1u << 5)

struct gcl_rs_wddm_segment_desc {
	uint32_t segment_id;
	uint32_t kind;
	uint32_t flags;
	uint32_t page_align_bytes;
	uint64_t base_offset;
	uint64_t size_bytes;
	uint64_t commit_limit_bytes;
};

struct gcl_rs_wddm_segment_plan {
	uint32_t segment_count;
	uint32_t paging_segment_id;
	uint32_t paging_buffer_size;
	uint32_t reserved;
	uint64_t total_vram_bytes;
	uint64_t cpu_visible_vram_bytes;
	uint64_t non_visible_vram_bytes;
	uint64_t aperture_commit_limit;
	struct gcl_rs_wddm_segment_desc segments[GCL_RS_WDDM_MAX_SEGMENTS];
};

struct gcl_rs_wddm_node_meta {
	uint32_t node_index;
	uint32_t engine_type;
	uint32_t engine_ordinal;
	uint32_t is_paging_node;
	uint32_t preemptable;
	uint32_t paging_companion_node;
	uint8_t  friendly_name[32];
};

struct gcl_rs_wddm_alloc_plan {
	uint64_t aligned_size;
	uint32_t alignment;
	uint32_t preferred_segment_id;
	uint32_t fallback_segment_id;
	uint32_t supported_read_segments;
	uint32_t supported_write_segments;
	uint32_t eviction_segments;
	uint32_t cpu_visible;
	uint32_t cached;
};

struct gcl_rs_wddm_adapter_caps {
	uint16_t vendor_id;
	uint16_t device_id;
	uint32_t arch_family;
	uint32_t wddm_version;
	uint32_t mcdm_compute_only;
	uint32_t gpuva_bits;
	uint32_t phys_addr_bits;
	uint32_t node_count;
	uint32_t segment_count;
	uint32_t max_alloc_list_slots;
	uint32_t support_gpu_mmu;
	uint32_t support_hw_scheduling;
	uint32_t support_native_fence;
	uint32_t support_per_engine_tdr;
	uint64_t vram_bytes;
	uint64_t aperture_commit_limit;
};

uint64_t gcl_rs_wddm_make_luid(uint32_t domain, uint32_t bus, uint32_t dev,
			       uint32_t fn_num);
uint32_t gcl_rs_wddm_plan_segments(uint64_t vram_bytes, uint64_t bar1_bytes,
				   struct gcl_rs_wddm_segment_plan *out);
uint32_t gcl_rs_wddm_node_count(void);
uint32_t gcl_rs_wddm_node_meta(uint32_t node_idx,
			       struct gcl_rs_wddm_node_meta *out);
uint32_t gcl_rs_wddm_plan_allocation(uint64_t bytes, uint32_t flags,
				     uint64_t vram_bytes,
				     struct gcl_rs_wddm_alloc_plan *out);
uint32_t gcl_rs_wddm_adapter_caps(uint16_t vendor_id, uint16_t device_id,
				  uint64_t vram_bytes,
				  struct gcl_rs_wddm_adapter_caps *out);

/* ===================== WDDM 3.x VidPN, EDID 1.4 & Escape FFI (kernel/wddm_vidpn.rs) ===================== */

#define GCL_RS_VIDPN_OK                        0u
#define GCL_RS_VIDPN_ERR_NULL                  1u
#define GCL_RS_VIDPN_ERR_RANGE                 2u
#define GCL_RS_VIDPN_ERR_UNSUPPORTED           3u
#define GCL_RS_VIDPN_ERR_BUFFER_TOO_SMALL      4u
#define GCL_RS_VIDPN_ERR_BAD_MAGIC             5u

#define GCL_RS_VIDPN_FMT_R8G8B8A8_UNORM        1u
#define GCL_RS_VIDPN_FMT_B8G8R8A8_UNORM        2u
#define GCL_RS_VIDPN_FMT_R10G10B10A2_UNORM     3u
#define GCL_RS_VIDPN_FMT_R16G16B16A16_FLOAT    4u

#define GCL_RS_VIDPN_PITCH_ALIGN               256u
#define GCL_RS_VIDPN_EDID_BYTES                128u
#define GCL_RS_VIDPN_MODE_COUNT                6u

#define GCL_RS_WDDM_ESCAPE_MAGIC               0x364C4347u /* 'GCL6' */
#define GCL_RS_WDDM_ESC_QUERY_INFO             1u
#define GCL_RS_WDDM_ESC_QUERY_NODE             2u
#define GCL_RS_WDDM_ESC_COMPUTE_SUBMIT         3u
#define GCL_RS_WDDM_ESC_SYNC_FENCE             4u
#define GCL_RS_WDDM_ESC_QUERY_VIDPN            5u
#define GCL_RS_WDDM_ESC_COMPUTE_IOCTL          6u
#define GCL_RS_WDDM_ESC_PCI_IDENTITY           7u

#define GCL_RS_WDDM_ROUTE_QUERY                1u
#define GCL_RS_WDDM_ROUTE_COMPUTE              2u
#define GCL_RS_WDDM_ROUTE_SYNC                 3u
#define GCL_RS_WDDM_ROUTE_VIDPN                4u

struct gcl_rs_vidpn_mode_plan {
	uint32_t width;
	uint32_t height;
	uint32_t refresh_hz;
	uint32_t pixel_format;
	uint32_t bytes_per_pixel;
	uint32_t pitch_bytes;
	uint32_t pixel_clock_khz;
	uint32_t htotal;
	uint32_t vtotal;
	uint32_t reserved;
	uint64_t surface_bytes;
	uint64_t aligned_vram_bytes;
};

struct gcl_rs_wddm_escape_route {
	uint32_t opcode;
	uint32_t route_kind;
	uint32_t min_in_bytes;
	uint32_t min_out_bytes;
	uint32_t requires_privileged;
	uint32_t valid;
};

struct gcl_rs_vidpn_vsync_state {
	uint32_t source_id;
	uint32_t target_id;
	uint32_t visible;
	uint32_t vsync_enabled;
	uint64_t present_count;
	uint64_t flip_fence;
	uint64_t vsync_sequence;
	uint64_t primary_phys_addr;
};

uint32_t gcl_rs_vidpn_mode_count(void);
uint32_t gcl_rs_vidpn_get_mode(uint32_t mode_idx, uint32_t pixel_format,
			       struct gcl_rs_vidpn_mode_plan *out);
uint32_t gcl_rs_vidpn_plan_mode(uint32_t width, uint32_t height,
				uint32_t refresh_hz, uint32_t pixel_format,
				struct gcl_rs_vidpn_mode_plan *out);
uint32_t gcl_rs_vidpn_validate_path(uint32_t source_id, uint32_t target_id,
				    uint32_t max_sources, uint32_t max_targets,
				    uint32_t width, uint32_t height,
				    uint32_t refresh_hz, uint32_t pixel_format,
				    struct gcl_rs_vidpn_mode_plan *out);
uint32_t gcl_rs_vidpn_build_edid(uint32_t width, uint32_t height,
				 uint32_t refresh_hz, uint8_t *out_edid,
				 uint32_t out_len);
uint32_t gcl_rs_wddm_escape_classify(uint32_t magic, uint32_t opcode,
				     uint32_t in_bytes, uint32_t out_bytes,
				     struct gcl_rs_wddm_escape_route *out);
uint32_t gcl_rs_vidpn_record_flip(struct gcl_rs_vidpn_vsync_state *state,
				  uint64_t primary_phys_addr,
				  uint32_t advance_vsync);

/* ===================== Wave 50/52: Freestanding HW Ops & Channel/CE/GSP FFI (kernel/hw_init_rs.rs, kernel/hw_chan_rs.rs) ===================== */

typedef struct _GCL_RS_HW_OPS {
	uint32_t (*mmio_r32)(void *ctx, uint32_t off);
	void (*mmio_w32)(void *ctx, uint32_t off, uint32_t val);
	uint32_t (*bar1_r32)(void *ctx, uint32_t off);
	void (*bar1_w32)(void *ctx, uint32_t off, uint32_t val);
	uint32_t (*pci_cfg_rw)(void *ctx, uint32_t is_write, uint32_t off, uint8_t *buf, uint32_t len);
	uint64_t (*qpc_now)(void);
	void (*delay_us)(uint32_t us, uint32_t allow_sleep);
	void (*barrier_yield)(uint32_t op);
} GCL_RS_HW_OPS;

typedef struct _GCL_RS_CHAN_STATE {
	uint64_t bar0_len;
	uint64_t qpc_freq;
	uint64_t image_pa;
	uint64_t ap_addr1;
	uint64_t ce2_userd_pa;
	uint64_t local_mem_va;
	uint64_t local_mem_per_tpc;
	uint64_t tex_pool_pa;
	uint64_t channel_state_lmem_va;
	uint64_t channel_state_lmem_tpc;
	uint64_t last_code_va;
	uint64_t pending_sem_val;

	uint32_t boot0;
	uint32_t compute_class;
	uint32_t copy_class;
	uint32_t runlist;
	uint32_t ce2_runlist;
	uint32_t ce2_chid;
	uint32_t ce2_doorbell;
	uint32_t tex_pool_gen;
	uint32_t channel_state_tex_gen;
	uint32_t cb3_bytes;
	uint32_t cb4_bytes;
	uint32_t local_mem_max_sm_count;
	uint32_t channel_state_lmem_sm;

	uint32_t hw_ready;
	uint32_t ce_ready;
	uint32_t ce_disabled;
	uint32_t ce2_ready;
	uint32_t ce2_disabled;
	uint32_t allow_sleep;
	uint32_t last_window;
	uint32_t tlb_dirty;
	uint32_t data_dirty;
	uint32_t push_init;
	uint32_t qmd0_init;
	uint32_t channel_state_init;
	uint32_t last_release_wfi;
	uint32_t reset_graphs_flag;

	uint32_t put;
	uint32_t next_tag;
	uint32_t pending_tag;
	uint32_t bank_tag[2];
	uint32_t next_bank;
	uint32_t last_graph_handle;

	uint32_t ce2_put;
	uint32_t ce2_next_tag;
	uint32_t ce2_pending_tag;
	uint32_t ce2_synced_on_gr_tag;
	uint32_t ce_ring_idx;
	uint32_t ce2_ring_idx;
	uint32_t graph_ring_next;
	int32_t  pending_rc;

	uint8_t  *sem_cpu;
	uint64_t *gr_ring;
	uint64_t *ce2_ring;
	uint8_t  *push_cpu;
	uint32_t *ce_ring_tag;
	uint32_t *ce2_ring_tag;
	uint32_t *graph_ring_tag;
	uint32_t *seq_diag;
	uint32_t *vm_words;
	uint32_t *hang_diag;
	uint32_t *hang_mmu;
	uint64_t *hang_ring;
	uint32_t *hang_push;
} GCL_RS_CHAN_STATE;

typedef struct _GCL_RS_KERNEL_EXEC_IN {
	const void *items;
	const void *metas;
	const uint8_t *pending_code;
	const uint8_t *last_code_ptr;
	const uint8_t *pending_cb2;
	const uint8_t *last_cb2_ptr;
	uint8_t  *code_cpu;
	uint8_t  *cb2_cpu;
	uint32_t *cb_cpu;
	uint32_t *qmd_cpu;
	uint32_t count;
	uint32_t use_meta;
	uint32_t pending_async;
	uint32_t pending_code_bytes;
	uint32_t last_code_bytes;
	uint32_t pending_cb2_bytes;
	uint32_t last_cb2_bytes;
	uint32_t pad0;
} GCL_RS_KERNEL_EXEC_IN;

typedef struct _GCL_RS_GRAPH_EXEC_IN {
	uint64_t start_qmd_va;
	uint64_t push_va;
	uint64_t dag_sem_va;
	uint64_t built_local_mem_va;
	uint64_t built_local_mem_per_tpc;
	const uint32_t *push_cpu;
	uint32_t handle;
	uint32_t is_dag;
	uint32_t push_words;
	uint32_t lmem_patch_off;
	uint32_t built_tex_gen;
	uint32_t last_tag;
} GCL_RS_GRAPH_EXEC_IN;

typedef struct _GCL_RS_BOOT_STAGE_IN {
	const void *rx_chunks_base;
	uint32_t dma_stride;
	uint32_t cpu_off;
	uint32_t rx_chunk_count;
	uint32_t pad0;
	const uint8_t *rx_tables_src;
	const uint8_t *fw_gsp;
	size_t   fw_gsp_len;
	size_t   gsp_off;
	size_t   gsp_sig_off;
	const uint8_t *fw_loader;
	size_t   fw_loader_len;
	const uint64_t *wpr_metadata;
	uint8_t  *boot_buf_cpu;
	uint64_t boot_buf_pa;
	uint64_t copy_pa[3];
	uint64_t lib_pa;
	uint64_t flush_pa;
	uint64_t wpr_fb;
	uint64_t wpr_first;
	uint64_t mask;
	uint64_t params5[5];
} GCL_RS_BOOT_STAGE_IN;

int32_t  gcl_rs_chan_wait_ce2_tag(const GCL_RS_HW_OPS *ops, GCL_RS_CHAN_STATE *cs, uint32_t wait_tag);
int32_t  gcl_rs_chan_wait_gr_tag(const GCL_RS_HW_OPS *ops, void *ctx, GCL_RS_CHAN_STATE *cs, uint32_t wait_tag, uint32_t reset_graph_ring);
int32_t  gcl_rs_chan_wait_pending(const GCL_RS_HW_OPS *ops, void *ctx, GCL_RS_CHAN_STATE *cs);
uint32_t gcl_rs_chan_is_pending(GCL_RS_CHAN_STATE *cs);
int32_t  gcl_rs_chan_reset(const GCL_RS_HW_OPS *ops, void *ctx, GCL_RS_CHAN_STATE *cs);
int32_t  gcl_rs_chan_ce_copy_ex(const GCL_RS_HW_OPS *ops, void *ctx, GCL_RS_CHAN_STATE *cs, uint64_t src_va, uint64_t dst_va, uint64_t bytes, uint32_t async_mode, uint32_t wait_gr, uint32_t *out_tag);
int32_t  gcl_rs_chan_ce_copy_batch(const GCL_RS_HW_OPS *ops, void *ctx, GCL_RS_CHAN_STATE *cs, const void *items, uint32_t count);
int32_t  gcl_rs_chan_ce_copy2d(const GCL_RS_HW_OPS *ops, void *ctx, GCL_RS_CHAN_STATE *cs, const void *desc, uint32_t async_mode);
int32_t  gcl_rs_chan_exec_pending_kernel(const GCL_RS_HW_OPS *ops, void *ctx, GCL_RS_CHAN_STATE *cs, GCL_RS_KERNEL_EXEC_IN *inp);
int32_t  gcl_rs_chan_fast_launch(const GCL_RS_HW_OPS *ops, void *ctx, GCL_RS_CHAN_STATE *cs, const void *launch, uint32_t *cb_cpu, uint32_t *qmd_cpu);
int32_t  gcl_rs_chan_graph_exec(const GCL_RS_HW_OPS *ops, void *ctx, GCL_RS_CHAN_STATE *cs, const GCL_RS_GRAPH_EXEC_IN *g, uint32_t *out_graph_last_tag);
void     gcl_rs_hw_read_telemetry(const GCL_RS_HW_OPS *ops, void *ctx, uint64_t bar0_len, uint32_t pending, uint32_t boost_word, uint32_t vm_word44, uint64_t *out6);
uint32_t gcl_rs_hw_stage_copy_code(uint8_t *stage_cpu, uint32_t stage_cap, const uint8_t *sass, uint32_t sass_len, uint64_t src_va, uint64_t dst_va, uint32_t regs, void *out_launch);
uint32_t gcl_rs_boot_probe_regs(const GCL_RS_HW_OPS *ops, void *ctx, uint32_t has_bus_if, uint32_t *out_boot0, uint32_t *out_compute_class, uint32_t *out_copy_class, uint32_t *out_mb, uint32_t *out_fuse, uint32_t *out_vga);
uint32_t gcl_rs_boot_dump_vbios(const GCL_RS_HW_OPS *ops, void *ctx, uint32_t *bios_out, uint32_t bios_len_bytes);
uint32_t gcl_rs_boot_stage_gsp_and_bind_flush(const GCL_RS_HW_OPS *ops, void *ctx, const GCL_RS_BOOT_STAGE_IN *inp, uint64_t *out_dma8, uint64_t *out_args11);
uint32_t gcl_rs_boot_teardown_plan(const GCL_RS_HW_OPS *ops, void *ctx, uint32_t launched, int32_t live_rc, const uint32_t *rpc, uint32_t *out_seq_diag4);
uint32_t gcl_rs_mmu_fill_big_sys_pfns(const void *big_pde0_base, const void *const *big_pts_arr, uint32_t dma_stride, uint32_t cpu_off, uint32_t pde1_count, const uint64_t *pfns, uint32_t n_pfn, uint32_t total_pages, uint32_t cached, uint64_t *io_slot, uint32_t *io_mapped);
/* ===================== Shared HW/VMM/MMU FFI (kernel/hw_vmm_rs.rs & gcl_hw.c) ===================== */

#define GCL_RS_MMU_MODE_CLEAR      0U
#define GCL_RS_MMU_MODE_VID        1U
#define GCL_RS_MMU_MODE_SYS        2U
#define GCL_RS_MMU_MODE_SYS_CACHED 3U
#define GCL_RS_MMU_MODE_PFN_SYS    4U
#define GCL_MMU_TARGET_CLEAR       0U
#define GCL_MMU_TARGET_VID         1U
#define GCL_MMU_TARGET_SYS         2U
#define GCL_MMU_FLAG_CACHED        1U

typedef struct _GCL_RS_CODE_ARENA_PLAN {
	uint64_t out_code_va;
	uint64_t out_cb2_va;
	uint64_t dst_base_va;
	uint32_t text_aligned;
	uint32_t c2_aligned;
	uint32_t need;
	uint32_t alloc_chunk;
	uint32_t alloc_off;
	uint32_t next_chunk;
	uint32_t next_off;
	uint32_t valid;
} GCL_RS_CODE_ARENA_PLAN;

typedef struct _GCL_RS_CTRL_PT_PA_IN {
	uint64_t image_pa;
	uint64_t gr_pa;
	uint64_t ce2_ring_pa;
	uint64_t nvdec_ring_pa;
	uint64_t nvenc_ring_pa;
	uint64_t user_pt0_pa;
	uint64_t sem_pa;
	uint64_t cb_pa;
	uint64_t qmd_pa;
	uint64_t push_pa;
	uint64_t ctrl_ext_pde0_pa;
	uint64_t ctrl_ext_pt0_pa;
	uint64_t ctrl_ext_pt1_pa;
	uint64_t ctrl_ext_pt2_pa;
	uint64_t code_pa;
	uint64_t cb2_pa;
	uint64_t cb3_pa;
	uint64_t cb4_pa;
	uint64_t tex_pool_pa;
} GCL_RS_CTRL_PT_PA_IN;

typedef struct _GCL_RS_GRAPH_PACK_CTX {
	uint64_t first_rep2;
	uint64_t base_va;
	uint64_t dag_sem_base;
	uint64_t fallback_cb3_va;
	uint64_t fallback_cb4_va;
	uint32_t boot0;
	uint32_t is_dag;
	uint32_t fallback_cb3_bytes;
	uint32_t fallback_cb4_bytes;
	uint32_t total_count;
	uint32_t pad;
} GCL_RS_GRAPH_PACK_CTX;

typedef struct _GCL_RS_VASPACE_LAYOUT_INPUT {
	uint64_t vram_bytes;
	uint64_t wpr2_first;
	uint64_t gr_pa;
	uint64_t gr_bytes;
	uint32_t va_ordinal;
	uint32_t va_partitions;
	uint32_t max_code_chunks;
	uint32_t max_user_pts;
	uint32_t user_pool_start_page;
	uint32_t big_pde1_count;
	uint32_t has_arena_backing;
	uint32_t pad;
} GCL_RS_VASPACE_LAYOUT_INPUT;

typedef struct _GCL_RS_VASPACE_LAYOUT_PLAN {
	uint64_t code_arena_vid_pa;
	uint64_t cb_const_vid_pa;
	uint64_t graph_arena_vid_pa;
	uint64_t vram_free_base;
	uint64_t vram_free_limit;
	uint64_t vram_start_page;
	uint64_t vram_count_pages;
	uint64_t big_va_start_page;
	uint64_t big_va_count_pages;
	uint32_t code_arena_max_chunks;
	uint32_t graph_arena_chunks;
	uint32_t graph_arena_bytes;
	uint32_t small_va_start_page;
	uint32_t small_va_count_pages;
	uint32_t arenas_ready;
	uint32_t vram_ready;
	uint32_t va_slot;
} GCL_RS_VASPACE_LAYOUT_PLAN;

typedef struct _GCL_RS_VA_RANGE_PLAN {
	uint32_t kind;
	uint32_t page_count;
	uint64_t start_page;
	uint64_t first_pt;
	uint64_t last_pt;
} GCL_RS_VA_RANGE_PLAN;

typedef struct _GCL_RS_CE_VRAM_CHUNK_PLAN {
	uint64_t xfer_bytes;
	uint32_t n_pages;
	uint32_t next_cursor;
	uint64_t base_slot;
	uint64_t next_half_idx;
	uint64_t src_va;
	uint64_t dst_va;
} GCL_RS_CE_VRAM_CHUNK_PLAN;

typedef struct _GCL_RS_UM_STATE_PACK_IN {
	uint64_t local_mem_va;
	uint64_t local_mem_per_tpc;
	uint64_t copy_ext_va;
	uint64_t tex_pool_pa;
	uint64_t channel_state_lmem_va;
	uint64_t channel_state_lmem_tpc;
	uint32_t next_tag;
	uint32_t put;
	uint32_t last_window;
	uint32_t tlb_dirty;
	uint32_t data_dirty;
	uint32_t next_bank;
	uint32_t bank_tag_0;
	uint32_t bank_tag_1;
	uint32_t pending_tag;
	uint32_t cb3_bytes;
	uint32_t cb4_bytes;
	uint32_t ce_ready;
	uint32_t ce_disabled;
	uint32_t local_mem_per_thread;
	uint32_t ce2_pending_tag;
	uint32_t ce2_synced_on_gr_tag;
	uint32_t ce2_ready;
	uint32_t ce2_disabled;
	uint32_t ce2_runlist;
	uint32_t compute_class;
	uint32_t copy_code_ready;
	uint32_t copy_regs;
	uint32_t tex_pool_gen;
	uint32_t nvdec_ready;
	uint32_t nvdec_runlist;
	uint32_t nvdec_class;
	uint32_t nvdec_db;
	uint32_t nvenc_ready;
	uint32_t nvenc_runlist;
	uint32_t nvenc_class;
	uint32_t nvenc_db;
	uint32_t boot0;
	uint32_t channel_state_init;
	uint32_t channel_state_tex_gen;
	uint32_t last_release_wfi;
	uint32_t pad;
} GCL_RS_UM_STATE_PACK_IN;

typedef struct _GCL_RS_UM_STATE_SYNC {
	uint32_t next_tag;
	uint32_t put;
	uint32_t next_bank;
	uint32_t bank_tag_0;
	uint32_t bank_tag_1;
	uint32_t pending_tag;
	uint32_t ce2_synced_on_gr_tag;
	uint32_t data_dirty;
	uint32_t channel_state_valid;
	uint32_t last_release_wfi;
	uint32_t invalidate_caches;
	uint32_t pad;
} GCL_RS_UM_STATE_SYNC;

typedef struct _GCL_RS_BAR1_SETUP_OUT {
	uint64_t mapped_base_pa;
	uint64_t mapped_bytes;
	uint64_t root_pa;
	uint64_t pd0_pa;
	uint64_t saved_root;
	uint64_t diag;
	uint64_t new_span_pages;
	uint64_t new_free_limit;
	uint32_t window_active;
	uint32_t span_updated;
} GCL_RS_BAR1_SETUP_OUT;

typedef struct _GCL_RS_GR_EVENT_PATCH {
	uint32_t mask;
	uint32_t runlist;
	uint32_t inst_or_idx;
	uint32_t cls_or_chid;
	uint32_t db_or_ce;
	uint32_t pad0;
	uint64_t ce2_userd_pa;
} GCL_RS_GR_EVENT_PATCH;

typedef struct _GCL_RS_MEDIA_CHAN_IO {
	uint32_t is_enc;
	uint32_t runlist;
	uint32_t boot0;
	uint32_t tlb_dirty;
	uint32_t last_window;
	uint32_t db_val;
	uint32_t put_val;
	uint32_t next_tag;
	uint32_t allow_sleep;
	uint32_t pad0;
	uint64_t qpc_freq;
	uint64_t image_pa;
	uint64_t ap_addr1;
	uint64_t userd_pa;
	uint64_t media_mode;
	uint32_t *sem_ptr;
	uint64_t *ring_ptr;
	uint32_t *push_ptr;
	const uint8_t *lib_cpu;
	const uint32_t *vm_words;
	uint32_t vm_words_len;
	uint32_t pad1;
} GCL_RS_MEDIA_CHAN_IO;

typedef struct _GCL_RS_DMA_BUF {
	void    *handle;
	uint8_t *cpu;
	uint64_t pa;
	size_t   bytes;
} GCL_RS_DMA_BUF;

typedef struct _GCL_RS_VMM_OPS {
	void    *(*alloc_pool)(uint64_t bytes, uint32_t tag);
	void     (*free_pool)(void *ptr, uint32_t tag);
	uint32_t (*alloc_dma)(void *ctx, uint64_t bytes, GCL_RS_DMA_BUF *out);
	void     (*free_dma)(GCL_RS_DMA_BUF *buf);
	void     (*lock_acquire)(void *ctx);
	void     (*lock_release)(void *ctx);
	int32_t  (*wait_pending)(void *ctx);
	void     (*tlb_invalidate)(void *ctx);
	void     (*publish_um)(void *ctx);
	void     (*mem_barrier)(void);
} GCL_RS_VMM_OPS;

typedef struct _GCL_RS_VMM_STATE {
	GCL_RS_DMA_BUF  *user_pts;
	GCL_RS_DMA_BUF  *big_pde0;
	GCL_RS_DMA_BUF **big_pts;
	void            *vram_spans;
	void            *big_va_spans;
	void            *free_spans;
	uint64_t        *pde0_user;
	uint64_t        *pde1;
	uint64_t        *total_mapped_pages;
	uint32_t        *last_window;
	uint8_t         *tlb_dirty;
	uint8_t         *data_dirty;
	uint64_t         staging_va;
	uint64_t         bar1_mapped_base_pa;
	uint64_t         bar1_mapped_bytes;
	uint64_t         user_va_base;
	uint64_t         big_va_base;
	uint64_t         big_max_pages;
	uint32_t         max_user_pts;
	uint32_t         big_pde1_start;
	uint32_t         big_pde1_count;
	uint32_t         max_vram_spans;
	uint32_t         max_va_spans;
	uint32_t         user_pool_start_page;
	uint32_t         max_user_pages;
	uint8_t          hw_ready;
	uint8_t          vram_ready;
	uint8_t          bar1_window_active;
	uint8_t          multi_gpu;
} GCL_RS_VMM_STATE;

typedef struct _GCL_RS_SLM_ALIASED_PLAN {
	uint32_t use_aliased;
	uint32_t max_sm_count;
	uint32_t backing_2m_slots;
	uint32_t pde2_start;
	uint32_t pde2_count;
	uint32_t pad0;
	uint64_t backing_bytes;
	uint64_t per_tpc;
	uint64_t total_va_bytes;
	uint64_t alias_va_base;
} GCL_RS_SLM_ALIASED_PLAN;

typedef struct _GCL_RS_LMEM_CHUNK {
	uint64_t phys_base;
	uint32_t pages;
	uint8_t  is_sys;
	uint8_t  pad[3];
	GCL_RS_DMA_BUF dma;
} GCL_RS_LMEM_CHUNK;

typedef struct _GCL_RS_SLM_STATE {
	uint64_t          *pde2;
	uint64_t           local_mem_va;
	uint64_t           local_mem_phys;
	uint64_t           local_mem_per_tpc;
	GCL_RS_LMEM_CHUNK *local_mem_chunks;
	uint32_t           local_mem_pages;
	uint32_t           local_mem_per_thread;
	uint32_t           local_mem_chunk_count;
	uint32_t           boot0;
	uint32_t           hw_tpcs;
	uint32_t           alias_active;
	uint32_t           need_sm_restore;
	uint32_t           pde2_start;
	uint32_t           pde2_count;
	uint32_t           max_sm_count;
	uint32_t           backing_2m_slots;
	uint32_t           state_changed;
	GCL_RS_DMA_BUF     alias_pde1;
	GCL_RS_DMA_BUF     alias_pde0;
} GCL_RS_SLM_STATE;

typedef struct _GCL_RS_PREBUILT_GRAPH {
	uint8_t   valid;
	uint8_t   is_dag;
	uint8_t   pad0[2];
	uint32_t  count;
	uint32_t  arena_off;
	uint32_t  arena_bytes;
	uint64_t  start_qmd_va;
	uint64_t  push_va;
	uint64_t  dag_sem_va;
	uint32_t  push_words;
	uint32_t  pad1;
	uint32_t *push_cpu;
	uint32_t  lmem_patch_off;
	uint32_t  pad2;
	uint64_t  built_local_mem_va;
	uint64_t  built_local_mem_per_tpc;
	uint32_t  built_tex_gen;
	uint32_t  last_tag;
	uint32_t  tail_qmd[64];
} GCL_RS_PREBUILT_GRAPH;

typedef struct _GCL_RS_GRAPH_CTX GCL_RS_GRAPH_CTX;

typedef struct _GCL_RS_GRAPH_OPS {
	void    *(*alloc_pool)(uint64_t bytes, uint32_t tag);
	void     (*free_pool)(void *ptr, uint32_t tag);
	int32_t  (*wait_pending)(void *ctx);
	int32_t  (*ensure_copy_code)(void *ctx);
	int32_t  (*ensure_lmem)(void *ctx, GCL_RS_GRAPH_CTX *gc, uint32_t max_lmem);
	int32_t  (*copy_d2d)(void *ctx, uint64_t src_va, uint64_t dst_va, uint64_t bytes, uint32_t prefer_ce);
	int32_t  (*ce_copy_ex)(void *ctx, uint64_t src_va, uint64_t dst_va, uint64_t bytes);
	int32_t  (*submit_copy_batch)(void *ctx, const void *launch, const uint8_t *sass, uint32_t sass_len);
	uint64_t (*query_free_vram)(void *ctx);
	void     (*publish_um)(void *ctx);
	void     (*mem_barrier)(void);
} GCL_RS_GRAPH_OPS;

struct _GCL_RS_GRAPH_CTX {
	GCL_RS_PREBUILT_GRAPH *graphs;
	uint32_t *arena_bits;
	uint64_t *build_diag;
	uint8_t  *stage_cpu;
	uint32_t *arena_used;
	uint32_t *arena_hint;
	uint32_t *last_graph_handle;
	uint8_t  *data_dirty;
	uint64_t  graph_arena_vid_pa;
	uint64_t  graph_arena_va_base;
	uint64_t  stage_va;
	uint64_t  cb3_ext_va;
	uint64_t  cb4_ext_va;
	uint64_t  tsc_va;
	uint64_t  tic_va;
	uint64_t  local_mem_va;
	uint64_t  local_mem_per_tpc;
	uint64_t  channel_state_lmem_va;
	uint64_t  channel_state_lmem_tpc;
	uint32_t  max_graphs;
	uint32_t  bit_words;
	uint32_t  arena_bytes;
	uint32_t  boot0;
	uint32_t  compute_class;
	uint32_t  cb3_bytes;
	uint32_t  cb4_bytes;
	uint32_t  tex_pool_gen;
	uint32_t  channel_state_tex_gen;
	uint32_t  lmem_max_sm_count;
	uint8_t   hw_ready;
	uint8_t   has_stage_pt;
	uint8_t   ce_avail;
	uint8_t   channel_state_init;
	uint8_t   has_tex_pool;
	uint8_t   pad[3];
};

typedef struct _GCL_RS_ARENA_CTX {
	const GCL_RS_DMA_BUF *code_arena_buf;
	const GCL_RS_DMA_BUF *code_arena_pts;
	uint8_t  *stage_cpu;
	uint8_t  *cb3_sys_cpu;
	uint8_t  *cb4_sys_cpu;
	uint32_t *code_arena_chunk;
	uint32_t *code_arena_off;
	uint32_t *cb3_bytes;
	uint32_t *cb4_bytes;
	uint8_t  *copy_code_ready;
	uint8_t  *data_dirty;
	uint64_t  vram_bytes;
	uint64_t  code_arena_vid_pa;
	uint64_t  code_arena_va_base;
	uint64_t  stage_va;
	uint64_t  cb3_ext_va;
	uint64_t  cb4_ext_va;
	uint64_t  copy_ext_va;
	uint64_t  copy2d_ext_va;
	uint32_t  boot0;
	uint32_t  code_arena_max_chunks;
	uint8_t   hw_ready;
	uint8_t   has_stage_pt;
	uint8_t   ce_avail;
	uint8_t   direct_ce2;
	uint32_t  pad;
} GCL_RS_ARENA_CTX;

typedef struct _GCL_RS_DMA_SPEC {
	GCL_RS_DMA_BUF *buf;
	uint64_t        bytes;
} GCL_RS_DMA_SPEC;

typedef struct _GCL_RS_INSTALL_VASPACE_IN {
	uint8_t               *image_cpu;
	uint64_t              *user_pt0_cpu;
	uint64_t              *epde0_cpu;
	uint64_t              *ept0_cpu;
	uint64_t              *ept1_cpu;
	uint64_t              *ept2_cpu;
	uint64_t              *stage_pt_cpu;
	const GCL_RS_DMA_BUF  *code_arena_buf;
	const GCL_RS_DMA_BUF  *code_arena_pts;
	const GCL_RS_DMA_BUF  *user_pts;
	void                  *vram_spans;
	void                  *big_va_spans;
	void                  *free_spans;
	uint32_t              *graph_arena_bits;
	GCL_RS_CTRL_PT_PA_IN   pt_in;
	GCL_RS_VASPACE_LAYOUT_INPUT layout_in;
	uint64_t               stage_pt_pa;
	uint64_t               code_arena_buf0_pa;
	uint32_t               image_len;
	uint32_t               staging_pt_start;
	uint32_t               staging_pt_count;
	uint32_t               max_vram_spans;
	uint32_t               max_va_spans;
	uint32_t               graph_bits_words;
} GCL_RS_INSTALL_VASPACE_IN;

typedef struct _GCL_RS_POOL_ALLOC_SPEC {
	void   **slot;
	uint64_t bytes;
	uint32_t tag;
	uint32_t required;
} GCL_RS_POOL_ALLOC_SPEC;

typedef struct _GCL_RS_POOL_SLOT {
	void   **slot;
	uint32_t tag;
	uint32_t pad;
} GCL_RS_POOL_SLOT;

#ifdef C_ASSERT
C_ASSERT(sizeof(GCL_RS_CODE_ARENA_PLAN) == 56);
C_ASSERT(sizeof(GCL_RS_CTRL_PT_PA_IN) == 152);
C_ASSERT(sizeof(GCL_RS_GRAPH_PACK_CTX) == 64);
C_ASSERT(sizeof(GCL_RS_VASPACE_LAYOUT_INPUT) == 64);
C_ASSERT(sizeof(GCL_RS_VASPACE_LAYOUT_PLAN) == 104);
C_ASSERT(sizeof(GCL_RS_UM_STATE_PACK_IN) == 192);
C_ASSERT(sizeof(GCL_RS_UM_STATE_SYNC) == 48);
C_ASSERT(sizeof(GCL_RS_DMA_BUF) == 32);
C_ASSERT(sizeof(GCL_RS_VMM_OPS) == 80);
C_ASSERT(sizeof(GCL_RS_VMM_STATE) == 176);
C_ASSERT(sizeof(GCL_RS_SLM_ALIASED_PLAN) == 56);
C_ASSERT(sizeof(GCL_RS_LMEM_CHUNK) == 48);
C_ASSERT(sizeof(GCL_RS_SLM_STATE) == 152);
C_ASSERT(sizeof(GCL_RS_PREBUILT_GRAPH) == 344);
C_ASSERT(sizeof(GCL_RS_GRAPH_OPS) == 88);
C_ASSERT(sizeof(GCL_RS_GRAPH_CTX) == 200);
C_ASSERT(sizeof(GCL_RS_ARENA_CTX) == 168);
C_ASSERT(sizeof(GCL_RS_DMA_SPEC) == 16);
#endif

extern uint32_t gcl_rs_qmd_lmem_high_size(uint32_t lmem_bytes);
extern uint32_t gcl_rs_qmd_code_arena_plan(uint32_t text_len, uint32_t c2_len, uint32_t cur_chunk, uint32_t cur_off, uint32_t max_chunks, uint32_t chunk_bytes, uint32_t max_need_bytes, uint32_t vram_backed, uint64_t code_arena_va_base, GCL_RS_CODE_ARENA_PLAN *out_plan);
extern uint32_t gcl_rs_qmd_code_arena_stage_slice(const uint8_t *code, uint32_t text_len, uint32_t c2_len, uint32_t text_aligned, uint32_t copied, uint32_t step, uint8_t *dst, uint32_t dst_cap);
extern uint32_t gcl_rs_qmd_fill_ctrl_pagetables(const GCL_RS_CTRL_PT_PA_IN *inp, uint64_t *image_u64, uint64_t *pt0, uint64_t *epde0, uint64_t *ept0, uint64_t *ept1, uint64_t *ept2);
extern uint32_t gcl_rs_qmd_fill_arena_pagetables(uint64_t *epde0, uint64_t *spt, uint64_t *ept2, uint64_t stage_pt_pa, uint64_t stage_buf_pa, uint64_t code_arena_vid_pa, uint32_t code_max_chunks, uint64_t graph_arena_vid_pa, uint32_t graph_chunks, uint64_t cb_vid_pa);
extern uint32_t gcl_rs_plan_vaspace_layout(const GCL_RS_VASPACE_LAYOUT_INPUT *input, GCL_RS_VASPACE_LAYOUT_PLAN *out);
extern uint32_t gcl_rs_ce_mmu_classify_va_range(uint64_t gpu_va, uint64_t size_bytes, uint32_t require_aligned, uint64_t user_base, uint32_t max_user_pts, uint64_t big_base, uint64_t big_max_pages, GCL_RS_VA_RANGE_PLAN *out);
extern uint32_t gcl_rs_ce_mmu_big_slot_is_full_2m(uint64_t pt_abs, uint64_t start_page, uint64_t end_page, uint64_t base_pa);
extern uint32_t gcl_rs_ce_mmu_fill_user_pts(const void *user_pts_base, uint32_t dma_stride, uint32_t cpu_off, uint32_t max_user_pts, uint32_t start_page, uint32_t page_count, const uint64_t *pas_or_pfns, uint64_t base_pa, uint32_t mode);
extern uint32_t gcl_rs_ce_mmu_fill_big_range(const void *big_pde0_base, const void *const *big_pts_arr, uint32_t dma_stride, uint32_t cpu_off, uint32_t pde1_count, uint64_t start_page, uint32_t page_count, uint64_t base_pa, uint32_t mode);
extern uint32_t gcl_rs_ce_plan_vram_copy_chunk(uint64_t total_bytes, uint64_t done, uint32_t use_ce_pipe, uint32_t use_ce, uint64_t max_chunk, uint64_t half_pages, uint32_t total_pages, uint32_t cur_cursor, uint64_t half_idx, uint64_t staging_va_base, uint64_t gpu_va, uint64_t gpu_off, uint32_t page_off, uint32_t is_write, GCL_RS_CE_VRAM_CHUNK_PLAN *out);
extern uint32_t gcl_rs_ce_should_use_hw_ce(uint32_t boot0, uint32_t ce_ready, uint32_t ce_disabled, uint32_t prefer_ce, uint64_t src_va, uint64_t dst_va, uint64_t bytes);
extern uint32_t gcl_rs_um_state_pack(const GCL_RS_UM_STATE_PACK_IN *input, uint32_t *out_words);
extern uint32_t gcl_rs_um_state_reconcile(const uint32_t *words, GCL_RS_UM_STATE_SYNC *km);
extern uint32_t gcl_hw_compute_class_for_boot0(uint32_t boot0);
extern uint32_t gcl_hw_copy_class_for_boot0(uint32_t boot0);
extern uint32_t gcl_hw_slm_pool_layout(uint32_t boot0, uint32_t per_thread, uint32_t min_per_thread, uint32_t hw_tpcs, uint64_t *out_per_tpc, uint64_t *out_total_bytes);
extern uint64_t gcl_mmu_pte_sys(uint64_t pa);
extern uint64_t gcl_mmu_pte_sys_cached(uint64_t pa);
extern uint64_t gcl_mmu_pte_vid(uint64_t pa);
extern uint64_t gcl_mmu_pde_sys(uint64_t pa);
extern uint64_t gcl_mmu_pde_vid(uint64_t pa);
extern uint64_t gcl_mmu_bar1_pte_vid(uint64_t pa);
extern uint64_t gcl_bar1_rebind_check(uint32_t block_reg, uint64_t fb_len);
extern uint32_t gcl_bar1_is_ampere(uint32_t boot0);
extern uint32_t gcl_bar1_inv_cmd(uint32_t boot0);
extern uint32_t gcl_bar1_slide_base(uint64_t cur_base, uint64_t map_bytes, uint64_t vram_free_limit, uint64_t target_pa, uint64_t length, uint64_t *out_new_base);
extern uint32_t gcl_rs_bar1_diff_slide_range(uint64_t old_base_2m, uint64_t new_base_2m, uint32_t slot_count, uint32_t force_all, uint32_t *out_dirty_start, uint32_t *out_dirty_count);
extern uint32_t gcl_rs_bar1_slot_needs_write(uint64_t cached_slot_pa, uint64_t new_slot_pa, uint32_t force_all);
extern uint64_t gcl_bar1_pd0_slot_offset(uint64_t page_2m_index);
extern void     gcl_mmu_fill_split_pt(uint64_t *pt, uint64_t leaf_pte);
extern uint32_t gcl_rs_mmu_fill_pt0_contig(uint64_t *pt0_base, uint32_t slot_start, uint32_t count, uint64_t pa_start, uint32_t target, uint32_t aperture_flags);
extern uint32_t gcl_rs_mmu_pfn_run_is_2m_contig(const uint64_t *pfns, size_t offset);
extern uint32_t gcl_hw_code_arena_chunks(uint64_t vram_bytes);
extern uint64_t gcl_hw_max_warps_per_sm(uint32_t boot0);
extern uint32_t gcl_ga102_bounds(uint32_t mib, uint32_t fuse, uint32_t vga, uint64_t *out);
extern int32_t  gcl_ga102_falcon(void *port, uint32_t boot0, const uint32_t *meta, uint64_t dma, uint32_t step, uint32_t *stats);
extern int32_t  gcl_gsp_live(void *port, uint8_t *lib, size_t len, const uint64_t *args, uint8_t *work, size_t work_len, uint32_t *rpc);
extern int32_t  gcl_ga102_booter(void *port, uint32_t boot0, const uint32_t *meta, const uint32_t (*desc)[8], const uint64_t *dma, uint32_t action, uint32_t *out);
extern int32_t  gcl_ga102_seq_core(void *port, uint32_t op, uint32_t boot0, uint64_t lib_dma, uint32_t loader_ver);
extern int32_t  gcl_gr_tables(uint8_t *gr_cpu, size_t gr_len, uint64_t gr_dma, uint64_t pa, const uint32_t *sizes, uint32_t mode);
extern int32_t  gcl_gr_pdb(uint64_t *staging, size_t len, uint64_t pd, uint64_t pa, const uint32_t *sizes);
extern int32_t  gcl_gr_tlb_plan(uint64_t dma, size_t len, uint64_t *plan);
extern int32_t  gcl_gsp_init(uint8_t *lib, size_t len, uint64_t dma, uint64_t mask);
extern int32_t  gcl_gsp_host_prefix(uint8_t *lib, size_t len, uint64_t dma, uint64_t mask, const uint64_t *params, uint8_t *tmp, size_t tmp_len, uint64_t fb, uint64_t first, uint32_t check);
extern int32_t  gcl_ga102_rom(const uint8_t *rom, size_t len, uint32_t board_id, uint32_t *out);
extern int32_t  gcl_fwsec_info(const uint8_t *rom, size_t len, uint32_t board_id, uint32_t *meta);
extern int32_t  gcl_ga102_sec2_prepare(uint32_t kind, const uint8_t *fw, size_t len, uint32_t rev, uint8_t *out, size_t out_len, uint32_t *desc);
extern int32_t  gcl_fwsec_images(const uint8_t *rom, size_t len, uint32_t board_id, const uint64_t *meta64, uint32_t rev, uint8_t *out, size_t out_len, uint32_t *meta, uint32_t build);
extern int32_t  gcl_fwsec_plan(const uint32_t *rom, const uint64_t *meta64, uint32_t *fwsec, uint32_t check);
extern uint32_t gcl_rs_hw_query_total_tpcs(const GCL_RS_HW_OPS *ops, void *ctx, uint64_t bar0_len);
extern void     gcl_rs_hw_pci_flr(const GCL_RS_HW_OPS *ops, void *ctx, uint32_t boot0);
extern uint32_t gcl_rs_hw_pramin_valid(uint32_t val);
extern int32_t  gcl_rs_hw_pramin_flush(const GCL_RS_HW_OPS *ops, void *ctx, uint64_t qpc_freq);
extern uint32_t gcl_rs_hw_tlb_invalidate(const GCL_RS_HW_OPS *ops, void *ctx, uint64_t pdb_pa, uint32_t boot0, uint32_t is_bar1, uint32_t blk_reg, uint64_t vram_bytes);
extern int32_t  gcl_rs_hw_pramin_io(const GCL_RS_HW_OPS *ops, void *ctx, uint64_t qpc_freq, uint32_t op, uint64_t pa, uint32_t ap_saved, uint8_t *buf, uint32_t *out_cur_win, uint32_t *out_closed);
extern int32_t  gcl_rs_hw_gr_vram_xfer(const GCL_RS_HW_OPS *ops, void *ctx, uint64_t qpc_freq, uint64_t gr_pa, uint64_t gr_bytes, uint8_t *gr_saved, uint32_t restore);
extern int32_t  gcl_rs_hw_gr_bootstrap_xfer(const GCL_RS_HW_OPS *ops, void *ctx, uint64_t qpc_freq, uint64_t gr_pa, uint64_t gr_bytes, uint8_t *saved, uint64_t ap_addr0, uint64_t ap_addr1, uint32_t ap_saved, uint32_t restore);
extern uint32_t gcl_rs_hw_bar1_setup_window(const GCL_RS_HW_OPS *ops, void *ctx, uint64_t qpc_freq, uint32_t boot0, uint32_t vram_ready, uint32_t has_bar1, uint64_t bar1_len, uint64_t vram_bytes, uint64_t vram_free_base, uint64_t vram_free_limit, uint32_t span0_used, uint64_t span0_start, uint64_t span0_count, GCL_RS_BAR1_SETUP_OUT *out);
extern void     gcl_rs_hw_bar1_restore_window(const GCL_RS_HW_OPS *ops, void *ctx, uint64_t qpc_freq, uint32_t boot0, uint64_t vram_bytes, uint64_t root_pa, uint64_t saved_root);
extern uint32_t gcl_rs_hw_bar1_slide_window(const GCL_RS_HW_OPS *ops, void *ctx, uint64_t qpc_freq, uint32_t boot0, uint64_t vram_bytes, uint64_t vram_free_limit, uint64_t root_pa, uint64_t pd0_pa, uint64_t cur_base, uint64_t map_bytes, uint32_t window_valid, uint64_t target_pa, uint64_t length, uint64_t *out_new_base);
extern int32_t  gcl_rs_hw_decode_gr_event(uint32_t phase, uint32_t runlist, uint64_t ap_addr1, uint32_t *vm_words, uint32_t vm_words_len, GCL_RS_GR_EVENT_PATCH *out_patch);
extern int32_t  gcl_rs_hw_media_ping(const GCL_RS_HW_OPS *ops, void *ctx, GCL_RS_MEDIA_CHAN_IO *io, uint32_t *out_tag, uint32_t *out_db);
extern int32_t  gcl_rs_hw_media_submit(const GCL_RS_HW_OPS *ops, void *ctx, GCL_RS_MEDIA_CHAN_IO *io, const uint32_t *words, uint32_t word_count, uint32_t *out_tag, uint64_t *out_diag);

extern int32_t  gcl_rs_vmm_ensure_user_pts(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint32_t first_pt, uint32_t last_pt);
extern void     gcl_rs_vmm_flush_free_pts(const GCL_RS_VMM_OPS *ops, void *ctx, GCL_RS_DMA_BUF *free_pts, uint32_t free_count);
extern int32_t  gcl_rs_vmm_prep_big_pt_slot(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint32_t p1, uint32_t p0, uint32_t full_2m, GCL_RS_DMA_BUF **io_free_pts, uint32_t *io_free_count);
extern int32_t  gcl_rs_vmm_map_pages(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, const uint64_t *page_pas, uint64_t vid_base_pa, uint32_t page_count, uint64_t *out_gpu_va);
extern int32_t  gcl_rs_vmm_unmap_pages(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint64_t gpu_va, uint32_t page_count);
extern int32_t  gcl_rs_vmm_map_big_contig(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint64_t base_pa, uint32_t page_count, uint32_t is_sys, uint64_t *out_gpu_va);
extern int32_t  gcl_rs_vmm_map_sys_at_va(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint64_t target_gpu_va, uint64_t peer_bar1_pa, uint64_t size_bytes, uint32_t cached, uint32_t defer_tlb);
extern void     gcl_rs_vmm_unmap_peer_at_va(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint64_t target_gpu_va, uint64_t size_bytes, uint32_t defer_tlb);
extern int32_t  gcl_rs_vmm_map_peer_bar1(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint64_t peer_bar1_pa, uint64_t size_bytes, uint64_t *out_gpu_va, uint32_t *out_pages);
extern int32_t  gcl_rs_vmm_unmap_big_vram(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint64_t gpu_va, uint32_t page_count, uint32_t force);
extern int32_t  gcl_rs_vmm_alloc_vram(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint64_t size_bytes, uint32_t prefer_bar1, uint64_t *out_gpu_va, uint64_t *out_phys_base, uint32_t *out_page_count);
extern int32_t  gcl_rs_vmm_alloc_vram_top(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint64_t size_bytes, uint64_t *out_gpu_va, uint64_t *out_phys_base, uint32_t *out_page_count);
extern void     gcl_rs_vmm_free_vram(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint64_t gpu_va, uint64_t phys_base, uint32_t page_count);
extern int32_t  gcl_rs_vmm_reserve_va(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint64_t size_bytes, uint64_t *out_gpu_va, uint32_t *out_pages);
extern void     gcl_rs_vmm_unmap(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint64_t gpu_va, uint32_t page_count);
extern void     gcl_rs_vmm_free_va(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint64_t gpu_va, uint32_t page_count);
extern int32_t  gcl_rs_vmm_alloc_phys(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint64_t size_bytes, uint64_t *out_phys_base, uint32_t *out_pages);
extern void     gcl_rs_vmm_free_phys(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint64_t phys_base, uint32_t page_count);
extern int32_t  gcl_rs_vmm_map(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, uint64_t gpu_va, uint64_t phys_base, uint32_t page_count);
extern void     gcl_rs_vmm_flush_tlb(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st);
extern uint64_t gcl_rs_vmm_query_free_bytes(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st);
extern void     gcl_rs_vmm_release_all_big_pts(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st);
extern uint32_t gcl_rs_vmm_plan_slm_aliased(uint32_t boot0, uint32_t min_per_thread, uint32_t hw_tpcs, uint64_t free_vram, GCL_RS_SLM_ALIASED_PLAN *out);
extern uint32_t gcl_rs_vmm_fill_aliased_slm_tables(uint64_t *pde2, uint64_t *pde1_cpu, uint64_t pde1_pa, uint64_t *pde0_cpu, uint64_t pde0_pa, uint32_t pde2_start, uint32_t pde2_count, const uint64_t *chunk_pas_2m, const uint8_t *chunk_is_sys, uint32_t chunk_count_2m);
extern void     gcl_rs_vmm_clear_aliased_slm_pde2(uint64_t *pde2, uint32_t pde2_start, uint32_t pde2_count);
extern void     gcl_rs_vmm_slm_free_backing(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, GCL_RS_SLM_STATE *slm);
extern int32_t  gcl_rs_vmm_slm_release(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, GCL_RS_SLM_STATE *slm);
extern int32_t  gcl_rs_vmm_slm_ensure(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_VMM_STATE *st, GCL_RS_SLM_STATE *slm, uint32_t max_lmem_bytes);
extern void     gcl_rs_vmm_graphs_reset(const GCL_RS_GRAPH_OPS *ops, void *ctx, const GCL_RS_GRAPH_CTX *gc);
extern int32_t  gcl_rs_vmm_graph_destroy(const GCL_RS_GRAPH_OPS *ops, void *ctx, const GCL_RS_GRAPH_CTX *gc, uint32_t handle);
extern int32_t  gcl_rs_vmm_graph_build(const GCL_RS_GRAPH_OPS *ops, void *ctx, GCL_RS_GRAPH_CTX *gc, const void *items, const void *metas, uint32_t count, uint32_t *out_handle);
extern int32_t  gcl_rs_vmm_graph_update(const GCL_RS_GRAPH_OPS *ops, void *ctx, GCL_RS_GRAPH_CTX *gc, uint32_t handle, const void *items, const void *metas, uint32_t count);
extern uint32_t gcl_rs_vmm_arena_alloc(const GCL_RS_GRAPH_OPS *ops, void *ctx, const GCL_RS_ARENA_CTX *ac, const uint8_t *code, uint32_t text_len, uint32_t c2_len, uint64_t *out_code_va, uint64_t *out_cb2_va);
extern int32_t  gcl_rs_vmm_set_const_buf(const GCL_RS_GRAPH_OPS *ops, void *ctx, const GCL_RS_ARENA_CTX *ac, uint32_t slot, const uint8_t *data, uint32_t bytes);
extern int32_t  gcl_rs_vmm_ensure_copy_code(const GCL_RS_GRAPH_OPS *ops, void *ctx, const GCL_RS_ARENA_CTX *ac, const uint8_t *copy_u4_sass, uint32_t copy_u4_bytes, uint32_t copy_u4_regs, const uint8_t *copy_2d_sass, uint32_t copy_2d_bytes);
extern uint32_t gcl_rs_vmm_alloc_dma_table(const GCL_RS_VMM_OPS *ops, void *ctx, const GCL_RS_DMA_SPEC *specs, uint32_t count);
extern void     gcl_rs_vmm_free_dma_table(const GCL_RS_VMM_OPS *ops, GCL_RS_DMA_BUF *const *bufs, uint32_t count);
extern uint32_t gcl_rs_vmm_prepare_sm_copy_u4(uint64_t src_va, uint64_t dst_va, uint64_t copy_bytes, uint32_t max_blocks, uint32_t regs, uint64_t magic, void *out_launch);
extern int32_t  gcl_rs_vmm_install_user_vaspace(const GCL_RS_INSTALL_VASPACE_IN *inp, GCL_RS_VASPACE_LAYOUT_PLAN *out_plan);
extern uint32_t gcl_rs_vmm_alloc_pool_table(const GCL_RS_VMM_OPS *ops, const GCL_RS_POOL_ALLOC_SPEC *specs, uint32_t count);
extern uint32_t gcl_rs_vmm_alloc_boot_rings(const GCL_RS_VMM_OPS *ops, void *ctx, GCL_RS_DMA_BUF *user_pts, uint32_t staging_pt_count, GCL_RS_DMA_BUF *rx_chunks, uint32_t *rx_chunk_count, uint64_t *rx_dma, uint32_t rx_total);
extern void     gcl_rs_vmm_free_pool_table(const GCL_RS_VMM_OPS *ops, const GCL_RS_POOL_SLOT *slots, uint32_t count);
extern void     gcl_rs_vmm_stop_free_arrays(const GCL_RS_VMM_OPS *ops, GCL_RS_DMA_BUF **big_pts, GCL_RS_DMA_BUF *big_pde0, uint32_t big_pde1_count, GCL_RS_DMA_BUF *rx_chunks, uint32_t rx_chunk_count, GCL_RS_DMA_BUF *user_pts, uint32_t max_user_pts, GCL_RS_DMA_BUF *code_arena_buf, GCL_RS_DMA_BUF *code_arena_pts, uint32_t code_arena_chunks, GCL_RS_PREBUILT_GRAPH *graphs, uint32_t max_graphs);
extern int32_t  gcl_rs_vmm_set_tex_entry(const GCL_RS_VMM_OPS *ops, void *ctx, uint8_t *tex_cpu, uint32_t tic_idx, uint32_t tsc_idx, const uint8_t *tic, const uint8_t *tsc, uint32_t *tex_pool_gen, uint8_t *ch_state_init, uint8_t *last_rel_wfi, uint8_t *data_dirty);
extern int32_t  gcl_rs_vmm_copy_d2d_ex(const GCL_RS_VMM_OPS *ops, void *ctx, uint32_t boot0, uint32_t hw_ready, uint32_t ce_ready, uint32_t ce_disabled, uint32_t prefer_ce, uint64_t src_va, uint64_t dst_va, uint64_t bytes, uint8_t *data_dirty, int32_t (*ce_copy_fn)(void *, uint64_t, uint64_t, uint64_t), int32_t (*sm_copy_fn)(void *, uint64_t, uint64_t, uint64_t, uint32_t));

#ifdef __cplusplus
}
#endif

#endif /* GCL_RS_H */
