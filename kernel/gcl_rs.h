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

#ifdef __cplusplus
}
#endif

#endif /* GCL_RS_H */
