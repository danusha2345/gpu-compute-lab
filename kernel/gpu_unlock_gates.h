/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef GCL_RS_GPU_UNLOCK_GATES_H
#define GCL_RS_GPU_UNLOCK_GATES_H

/* Freestanding Rust FFI declarations for kernel/gpu_unlock_gates.rs.
 * Compiles cleanly under Windows WDK (/kernel + /D__KERNEL__), Linux kbuild,
 * and host C/C++ callers. */
#if defined(__KERNEL__) && !defined(_WIN32) && !defined(_WIN64)
#include <linux/types.h>
#else
#include <stddef.h>
#include <stdint.h>
#endif

#ifdef __cplusplus
extern "C" {
#endif

/* Uniform status codes */
#define GCL_RS_UGATE_OK                     0u
#define GCL_RS_UGATE_ERR_NULL               1u
#define GCL_RS_UGATE_SKIP_UNSUPPORTED       2u
#define GCL_RS_UGATE_ERR_INACCESSIBLE       3u
#define GCL_RS_UGATE_ERR_PLM_LOCKED         4u
#define GCL_RS_UGATE_ERR_MASTER_DIS         5u
#define GCL_RS_UGATE_ERR_LAYOUT_MISMATCH    6u
#define GCL_RS_UGATE_ERR_WINDOW_TOO_SMALL   7u
#define GCL_RS_UGATE_ERR_INVALID_SIZE       8u

/* PCI Command Bus-Master Enable bit */
#define GCL_RS_UGATE_PCI_CMD_MASTER         0x0004u

/* Quadro unlock constants (Ampere/Ada & Turing TU10x) */
#define GCL_RS_UGATE_QUADRO_WRITE_VAL       0x03900888u
#define GCL_RS_UGATE_GA_AD_FEAT_PLM         0x00823804u
#define GCL_RS_UGATE_GA_AD_QUADRO_REG       0x00823808u
#define GCL_RS_UGATE_GA_AD_READOUT_REG      0x00823814u
#define GCL_RS_UGATE_GA_AD_MASTER_DIS_REG   0x008203f0u
#define GCL_RS_UGATE_TU10X_FEAT_PLM         0x00409650u
#define GCL_RS_UGATE_TU10X_QUADRO_REG       0x00409654u
#define GCL_RS_UGATE_TU10X_READOUT_REG      0x00409660u
#define GCL_RS_UGATE_TU10X_MASTER_DIS_REG   0x000213f0u

/* Deterministic TPC / SM floorsweep constants */
#define GCL_RS_UGATE_TPC_FAMILY_NONE        0u
#define GCL_RS_UGATE_TPC_FAMILY_TURING      1u
#define GCL_RS_UGATE_TPC_FAMILY_AMPERE_ADA  2u

#define GCL_RS_UGATE_GA_AD_RECONFIG_PLM        0x008200d8u
#define GCL_RS_UGATE_GA_AD_GPC_OVR_BASE        0x00820a40u
#define GCL_RS_UGATE_GA_AD_CTRL_OPT_TPC_BASE   0x00820838u
#define GCL_RS_UGATE_GA_AD_STATUS_OPT_TPC_BASE 0x00820c38u
#define GCL_RS_UGATE_GA_AD_TPC_STRIDE          4u

#define GCL_RS_UGATE_TU_FLOORSWEEP_PLM      0x000210dcu
#define GCL_RS_UGATE_TU_EN_SW_OVERRIDE      0x00021040u
#define GCL_RS_UGATE_TU_OPT_TPC_GPC0_DIS    0x00021760u

/* BAR1 aperture expansion constants */
#define GCL_RS_UGATE_BAR1_MODE_NONE             0u
#define GCL_RS_UGATE_BAR1_MODE_AD102_SEC2_64G   1u
#define GCL_RS_UGATE_BAR1_MODE_TURING_XVE_REBAR 2u

#define GCL_RS_UGATE_AD102_RTX4090_DEVID    0x2684u
#define GCL_RS_UGATE_AD102_CYA_REG          0x00088724u
#define GCL_RS_UGATE_AD102_CYA_EXPECT       0x00000028u
#define GCL_RS_UGATE_AD102_CYA_TARGET       0x00000030u
#define GCL_RS_UGATE_AD102_CFG_REG          0x00088dccu
#define GCL_RS_UGATE_AD102_CFG_EXPECT       0x80000009u
#define GCL_RS_UGATE_AD102_CFG_TARGET       0x8000000au
#define GCL_RS_UGATE_TU_XVE_CAP_REG         0x00088610u
#define GCL_RS_UGATE_TU_XVE_CTRL_REG        0x00088bc0u

/* Blackwell GB20x read-only telemetry registers & markers */
#define GCL_RS_UGATE_BW_FEAT_OVR_PLM_REG      0x00823804u
#define GCL_RS_UGATE_BW_FEAT_READOUT_1_REG    0x00823818u
#define GCL_RS_UGATE_BW_FUSE_SS_FMLA32_REG    0x008207d8u
#define GCL_RS_UGATE_BW_FUSE_FEAT_OVR_DIS_REG 0x008203f0u
#define GCL_RS_UGATE_BW_CLAMPED_READOUT_1     0x00c36180u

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

struct gcl_rs_ugate_bme_plan {
	uint16_t orig_cmd;
	uint16_t new_cmd;
	uint32_t need_enable;
	uint32_t valid;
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

struct gcl_rs_ugate_bar1_in {
	uint32_t boot0;
	uint16_t dev_id;
	uint16_t _pad0;
	uint32_t cya_0x88724;
	uint32_t cfg_0x88dcc;
	uint32_t target_bar1_gib;
	uint32_t _pad1;
	uint64_t parent_pref_window_bytes;
};

struct gcl_rs_ugate_bar1_out {
	uint32_t supported;
	uint32_t can_expand;
	uint32_t mode;
	uint32_t reason;
	uint32_t target_bar1_gib;
	uint32_t cya_reg;
	uint32_t cya_target;
	uint32_t cfg_reg;
	uint32_t cfg_target;
	uint32_t xve_cap_reg;
	uint32_t xve_0x610_mask;
	uint32_t xve_ctrl_reg;
	uint32_t xve_0xbc0_size_idx;
	uint32_t _pad0;
};

struct gcl_rs_ugate_blackwell_telemetry {
	uint32_t is_blackwell;
	uint32_t chip;
	uint32_t arch;
	uint32_t is_clamped;
	uint32_t is_pl3_only;
	uint32_t override_path_open;
	uint32_t can_unlock_from_host;
	uint32_t regs_valid;
};

extern uint32_t gcl_rs_ugate_quadro_regs(uint32_t boot0,
					 struct gcl_rs_ugate_quadro_plan *out);
extern uint32_t gcl_rs_ugate_quadro_plan(uint32_t boot0,
					 uint32_t feat_plm_val,
					 uint32_t master_dis_val,
					 struct gcl_rs_ugate_quadro_plan *out);
extern uint32_t gcl_rs_ugate_quadro_verify(uint32_t quadro_after,
					   uint32_t readout_after);

extern uint32_t gcl_rs_ugate_bme_plan(uint16_t cmd,
				      struct gcl_rs_ugate_bme_plan *out);
extern uint32_t gcl_rs_ugate_bme_restore_plan(uint16_t orig_cmd,
					      uint16_t cur_cmd,
					      uint16_t *out_restore_cmd,
					      uint32_t *out_need_write);
extern uint32_t gcl_rs_ugate_bme_verify_restored(uint16_t orig_cmd,
						 uint16_t after_cmd);

extern uint32_t gcl_rs_ugate_tpc_regs(uint32_t boot0,
				      struct gcl_rs_ugate_tpc_regs *out);
extern uint32_t gcl_rs_ugate_tpc_plm_is_open(uint32_t plm_val);
extern uint32_t gcl_rs_ugate_tpc_safe_mask(uint32_t reconf_mask,
					   uint32_t defective_mask,
					   uint32_t disable_cp_mask,
					   uint32_t status_disabled_mask);

extern uint32_t gcl_rs_ugate_bar1_preflight(const struct gcl_rs_ugate_bar1_in *input,
					    struct gcl_rs_ugate_bar1_out *out);

extern uint32_t gcl_rs_ugate_blackwell_decode(uint32_t boot0,
					      uint32_t feat_ovr_plm,
					      uint32_t feat_readout_1,
					      uint32_t fuse_ss_fmla32,
					      uint32_t fuse_feat_ovr_dis,
					      struct gcl_rs_ugate_blackwell_telemetry *out);

#ifdef __cplusplus
}
#endif

#endif /* GCL_RS_GPU_UNLOCK_GATES_H */
