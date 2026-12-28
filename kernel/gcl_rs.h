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

#ifdef __cplusplus
}
#endif

#endif /* GCL_RS_H */
