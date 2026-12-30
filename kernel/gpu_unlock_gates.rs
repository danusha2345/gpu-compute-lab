// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `no_std` silicon unlock gate planners, safety evaluators, and
//! read-only telemetry decoders for GCL6 v3.4.0.
//!
//! Covers verified silicon register layouts from `nv-uefi-unlocker` v2.3.0-rc7:
//! - Quadro hardware graphics unlock (Ampere GA10x, Ada AD10x, Turing TU10x)
//! - Upstream PCI bridge Bus-Master Enable (`BridgeMaster`) planner/restore
//! - Deterministic safe TPC / SM floorsweep unlock (never clears DEFECTIVE/DISABLE_CP)
//! - BAR1 aperture expansion preflight (AD102 64 GiB SEC2 + Turing XVE ReBAR)
//! - Blackwell GB20x read-only telemetry decoder (always `can_unlock_from_host = 0`)
//!
//! Exported with `gcl_rs_ugate_*` C ABI symbols (`kernel/gpu_unlock_gates.h`)
//! and compiled into `gcl_policy.obj` / `gcl_policy.o` with zero `panic_` symbols.

/* Uniform status codes */
pub const GCL_RS_UGATE_OK: u32 = 0;
pub const GCL_RS_UGATE_ERR_NULL: u32 = 1;
pub const GCL_RS_UGATE_SKIP_UNSUPPORTED: u32 = 2;
pub const GCL_RS_UGATE_ERR_INACCESSIBLE: u32 = 3;
pub const GCL_RS_UGATE_ERR_PLM_LOCKED: u32 = 4;
pub const GCL_RS_UGATE_ERR_MASTER_DIS: u32 = 5;
pub const GCL_RS_UGATE_ERR_LAYOUT_MISMATCH: u32 = 6;
pub const GCL_RS_UGATE_ERR_WINDOW_TOO_SMALL: u32 = 7;
pub const GCL_RS_UGATE_ERR_INVALID_SIZE: u32 = 8;

/* PCI Command Bus-Master Enable bit */
pub const GCL_RS_UGATE_PCI_CMD_MASTER: u16 = 0x0004;

/* Quadro unlock constants (Ampere/Ada & Turing TU10x) */
pub const GCL_RS_UGATE_QUADRO_WRITE_VAL: u32 = 0x0390_0888;
pub const GCL_RS_UGATE_QUADRO_READOUT_LOW_MASK: u32 = 0x0000_003f;
pub const GCL_RS_UGATE_QUADRO_READOUT_TFQ_BIT: u32 = 0x0000_0100;

pub const GCL_RS_UGATE_GA_AD_FEAT_PLM: u32 = 0x0082_3804;
pub const GCL_RS_UGATE_GA_AD_QUADRO_REG: u32 = 0x0082_3808;
pub const GCL_RS_UGATE_GA_AD_READOUT_REG: u32 = 0x0082_3814;
pub const GCL_RS_UGATE_GA_AD_MASTER_DIS_REG: u32 = 0x0082_03f0;

pub const GCL_RS_UGATE_TU10X_FEAT_PLM: u32 = 0x0040_9650;
pub const GCL_RS_UGATE_TU10X_QUADRO_REG: u32 = 0x0040_9654;
pub const GCL_RS_UGATE_TU10X_READOUT_REG: u32 = 0x0040_9660;
pub const GCL_RS_UGATE_TU10X_MASTER_DIS_REG: u32 = 0x0002_13f0;

/* Deterministic TPC / SM floorsweep constants */
pub const GCL_RS_UGATE_TPC_FAMILY_NONE: u32 = 0;
pub const GCL_RS_UGATE_TPC_FAMILY_TURING: u32 = 1;
pub const GCL_RS_UGATE_TPC_FAMILY_AMPERE_ADA: u32 = 2;

pub const GCL_RS_UGATE_GA_AD_RECONFIG_PLM: u32 = 0x0082_00d8;
pub const GCL_RS_UGATE_GA_AD_GPC_OVR_BASE: u32 = 0x0082_0a40;
pub const GCL_RS_UGATE_GA_AD_CTRL_OPT_TPC_BASE: u32 = 0x0082_0838;
pub const GCL_RS_UGATE_GA_AD_STATUS_OPT_TPC_BASE: u32 = 0x0082_0c38;
pub const GCL_RS_UGATE_GA_AD_TPC_STRIDE: u32 = 4;

pub const GCL_RS_UGATE_TU_FLOORSWEEP_PLM: u32 = 0x0002_10dc;
pub const GCL_RS_UGATE_TU_EN_SW_OVERRIDE: u32 = 0x0002_1040;
pub const GCL_RS_UGATE_TU_OPT_TPC_GPC0_DIS: u32 = 0x0002_1760;

/* BAR1 aperture expansion constants */
pub const GCL_RS_UGATE_BAR1_MODE_NONE: u32 = 0;
pub const GCL_RS_UGATE_BAR1_MODE_AD102_SEC2_64G: u32 = 1;
pub const GCL_RS_UGATE_BAR1_MODE_TURING_XVE_REBAR: u32 = 2;

pub const GCL_RS_UGATE_AD102_RTX4090_DEVID: u16 = 0x2684;
pub const GCL_RS_UGATE_AD102_CYA_REG: u32 = 0x0008_8724;
pub const GCL_RS_UGATE_AD102_CYA_EXPECT: u32 = 0x0000_0028;
pub const GCL_RS_UGATE_AD102_CYA_TARGET: u32 = 0x0000_0030;
pub const GCL_RS_UGATE_AD102_CFG_REG: u32 = 0x0008_8dcc;
pub const GCL_RS_UGATE_AD102_CFG_EXPECT: u32 = 0x8000_0009;
pub const GCL_RS_UGATE_AD102_CFG_TARGET: u32 = 0x8000_000a;

pub const GCL_RS_UGATE_TU_XVE_CAP_REG: u32 = 0x0008_8610;
pub const GCL_RS_UGATE_TU_XVE_CTRL_REG: u32 = 0x0008_8bc0;

/* Blackwell GB20x read-only telemetry registers & markers */
pub const GCL_RS_UGATE_BW_FEAT_OVR_PLM_REG: u32 = 0x0082_3804;
pub const GCL_RS_UGATE_BW_FEAT_READOUT_1_REG: u32 = 0x0082_3818;
pub const GCL_RS_UGATE_BW_FUSE_SS_FMLA32_REG: u32 = 0x0082_07d8;
pub const GCL_RS_UGATE_BW_FUSE_FEAT_OVR_DIS_REG: u32 = 0x0082_03f0;
pub const GCL_RS_UGATE_BW_CLAMPED_READOUT_1: u32 = 0x00c3_6180;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUgateQuadroPlan {
    pub supported: u32,
    pub can_write: u32,
    pub reason: u32,
    pub arch: u32,
    pub feat_plm_reg: u32,
    pub quadro_reg: u32,
    pub readout_reg: u32,
    pub master_dis_reg: u32,
    pub write_val: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUgateBmePlan {
    pub orig_cmd: u16,
    pub new_cmd: u16,
    pub need_enable: u32,
    pub valid: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUgateTpcRegs {
    pub supported: u32,
    pub family_kind: u32,
    pub plm_reg: u32,
    pub gpc_ovr_base: u32,
    pub gpc_ovr_stride: u32,
    pub ctrl_opt_tpc_base: u32,
    pub ctrl_opt_tpc_stride: u32,
    pub status_opt_tpc_base: u32,
    pub status_opt_tpc_stride: u32,
    pub en_sw_override_reg: u32,
    pub opt_tpc_gpc0_dis_reg: u32,
    pub max_gpcs: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUgateBar1In {
    pub boot0: u32,
    pub dev_id: u16,
    pub _pad0: u16,
    pub cya_0x88724: u32,
    pub cfg_0x88dcc: u32,
    pub target_bar1_gib: u32,
    pub _pad1: u32,
    pub parent_pref_window_bytes: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUgateBar1Out {
    pub supported: u32,
    pub can_expand: u32,
    pub mode: u32,
    pub reason: u32,
    pub target_bar1_gib: u32,
    pub cya_reg: u32,
    pub cya_target: u32,
    pub cfg_reg: u32,
    pub cfg_target: u32,
    pub xve_cap_reg: u32,
    pub xve_0x610_mask: u32,
    pub xve_ctrl_reg: u32,
    pub xve_0xbc0_size_idx: u32,
    pub _pad0: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUgateBlackwellTelemetry {
    pub is_blackwell: u32,
    pub chip: u32,
    pub arch: u32,
    pub is_clamped: u32,
    pub is_pl3_only: u32,
    pub override_path_open: u32,
    pub can_unlock_from_host: u32,
    pub regs_valid: u32,
}

const _: () = assert!(core::mem::size_of::<GclRsUgateQuadroPlan>() == 36);
const _: () = assert!(core::mem::size_of::<GclRsUgateBmePlan>() == 12);
const _: () = assert!(core::mem::size_of::<GclRsUgateTpcRegs>() == 48);
const _: () = assert!(core::mem::size_of::<GclRsUgateBar1In>() == 32);
const _: () = assert!(core::mem::size_of::<GclRsUgateBar1Out>() == 56);
const _: () = assert!(core::mem::size_of::<GclRsUgateBlackwellTelemetry>() == 32);

#[inline]
const fn is_badf(value: u32) -> bool {
    (value & 0xffff_0000) == 0xbadf_0000
}

#[inline]
const fn is_inaccessible(value: u32) -> bool {
    value == u32::MAX || is_badf(value)
}

#[inline]
const fn boot0_valid(boot0: u32) -> bool {
    boot0 != 0 && !is_inaccessible(boot0)
}

/// Extract 8-bit architecture ID from `NV_PMC_BOOT_0` (bits `[29:24]` / `[31:24]`).
#[inline]
pub const fn arch_from_boot0(boot0: u32) -> u32 {
    let hi8 = (boot0 >> 24) & 0xff;
    if hi8 == 0x21 {
        0x21
    } else {
        hi8 & 0x1f
    }
}

/// Extract chip ID (architecture + implementation) from `NV_PMC_BOOT_0` (handles GA102 foundry bits e.g. `0xb72000a1`).
#[inline]
pub const fn chip_from_boot0(boot0: u32) -> u32 {
    let hi8 = (boot0 >> 24) & 0xff;
    if hi8 == 0x21 {
        (boot0 >> 20) & 0xfff
    } else {
        (boot0 >> 20) & 0x1ff
    }
}

#[inline]
const fn is_blackwell_arch(arch: u32) -> bool {
    arch == 0x1b || arch == 0x21
}

/// True for Turing TU10x (TU102=0x162, TU104=0x164, TU106=0x166), excluding TU11x (GTX 16xx).
#[inline]
const fn is_turing_tu10x(chip: u32) -> bool {
    matches!(chip, 0x162 | 0x164 | 0x166)
}

/// True when a PLM register allows PL0 host writes (`0xffff_ffff` or write-mask bits `[7:4] == 0xf`).
#[inline]
pub const fn plm_allows_pl0_write(plm: u32) -> bool {
    !is_badf(plm) && (plm == u32::MAX || (plm & 0x0000_00f0) == 0x0000_00f0)
}

/* ===================== 1. Quadro Hardware Graphics Unlock ===================== */

/// Populate Quadro unlock register addresses for `boot0` without evaluating live PLM values.
pub const fn quadro_regs_for_boot0(boot0: u32) -> GclRsUgateQuadroPlan {
    let mut plan = GclRsUgateQuadroPlan {
        supported: 0,
        can_write: 0,
        reason: GCL_RS_UGATE_SKIP_UNSUPPORTED,
        arch: 0,
        feat_plm_reg: 0,
        quadro_reg: 0,
        readout_reg: 0,
        master_dis_reg: 0,
        write_val: 0,
    };
    if !boot0_valid(boot0) {
        plan.reason = GCL_RS_UGATE_ERR_INACCESSIBLE;
        return plan;
    }
    let arch = arch_from_boot0(boot0);
    let chip = chip_from_boot0(boot0);
    plan.arch = arch;

    if is_blackwell_arch(arch) {
        plan.reason = GCL_RS_UGATE_SKIP_UNSUPPORTED;
        return plan;
    }
    if arch == 0x17 || arch == 0x19 {
        plan.supported = 1;
        plan.reason = GCL_RS_UGATE_OK;
        plan.feat_plm_reg = GCL_RS_UGATE_GA_AD_FEAT_PLM;
        plan.quadro_reg = GCL_RS_UGATE_GA_AD_QUADRO_REG;
        plan.readout_reg = GCL_RS_UGATE_GA_AD_READOUT_REG;
        plan.master_dis_reg = GCL_RS_UGATE_GA_AD_MASTER_DIS_REG;
        plan.write_val = GCL_RS_UGATE_QUADRO_WRITE_VAL;
        return plan;
    }
    if arch == 0x16 && is_turing_tu10x(chip) {
        plan.supported = 1;
        plan.reason = GCL_RS_UGATE_OK;
        plan.feat_plm_reg = GCL_RS_UGATE_TU10X_FEAT_PLM;
        plan.quadro_reg = GCL_RS_UGATE_TU10X_QUADRO_REG;
        plan.readout_reg = GCL_RS_UGATE_TU10X_READOUT_REG;
        plan.master_dis_reg = GCL_RS_UGATE_TU10X_MASTER_DIS_REG;
        plan.write_val = GCL_RS_UGATE_QUADRO_WRITE_VAL;
        return plan;
    }
    /* TU11x (0x167/0x168/0x169 GTX 16xx) and other unsupported chips skip safely. */
    plan
}

/// # Safety
/// `out` must point to a valid writable `GclRsUgateQuadroPlan` when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ugate_quadro_regs(
    boot0: u32,
    out: *mut GclRsUgateQuadroPlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_UGATE_ERR_NULL;
    }
    let plan = quadro_regs_for_boot0(boot0);
    unsafe {
        *out = plan;
    }
    plan.reason
}

/// Plan a Quadro hardware graphics unlock write after reading `feat_plm` and `master_dis`.
///
/// # Safety
/// `out` must point to a valid writable `GclRsUgateQuadroPlan` when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ugate_quadro_plan(
    boot0: u32,
    feat_plm_val: u32,
    master_dis_val: u32,
    out: *mut GclRsUgateQuadroPlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_UGATE_ERR_NULL;
    }
    let mut plan = quadro_regs_for_boot0(boot0);
    if plan.supported == 0 {
        unsafe {
            *out = plan;
        }
        return plan.reason;
    }
    if is_badf(feat_plm_val) || is_inaccessible(master_dis_val) {
        plan.can_write = 0;
        plan.reason = GCL_RS_UGATE_ERR_INACCESSIBLE;
        unsafe {
            *out = plan;
        }
        return plan.reason;
    }
    if !plm_allows_pl0_write(feat_plm_val) {
        plan.can_write = 0;
        plan.reason = GCL_RS_UGATE_ERR_PLM_LOCKED;
        unsafe {
            *out = plan;
        }
        return plan.reason;
    }
    if master_dis_val != 0 {
        plan.can_write = 0;
        plan.reason = GCL_RS_UGATE_ERR_MASTER_DIS;
        unsafe {
            *out = plan;
        }
        return plan.reason;
    }
    plan.can_write = 1;
    plan.reason = GCL_RS_UGATE_OK;
    unsafe {
        *out = plan;
    }
    GCL_RS_UGATE_OK
}

/// Verify post-write Quadro register and feature readout (`1` = verified, `0` = failed).
/// On GA102: `readout` `0x233 -> 0x300`; on TU10x: `0x2f3 -> 0x3c0`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ugate_quadro_verify(quadro_after: u32, readout_after: u32) -> u32 {
    if is_inaccessible(quadro_after) || is_inaccessible(readout_after) {
        return 0;
    }
    let ok = quadro_after == GCL_RS_UGATE_QUADRO_WRITE_VAL
        && (readout_after & GCL_RS_UGATE_QUADRO_READOUT_LOW_MASK) == 0
        && (readout_after & GCL_RS_UGATE_QUADRO_READOUT_TFQ_BIT) != 0;
    u32::from(ok)
}

/* ===================== 2. Upstream PCI Bridge Bus-Master Enable ===================== */

/// Plan whether an upstream PCI bridge needs `PCI_COMMAND_MASTER` (`0x0004`) enabled.
///
/// # Safety
/// `out` must point to a valid writable `GclRsUgateBmePlan` when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ugate_bme_plan(
    cmd: u16,
    out: *mut GclRsUgateBmePlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_UGATE_ERR_NULL;
    }
    if cmd == u16::MAX {
        unsafe {
            *out = GclRsUgateBmePlan {
                orig_cmd: cmd,
                new_cmd: cmd,
                need_enable: 0,
                valid: 0,
            };
        }
        return GCL_RS_UGATE_ERR_INACCESSIBLE;
    }
    let need = (cmd & GCL_RS_UGATE_PCI_CMD_MASTER) == 0;
    let new_cmd = if need {
        cmd | GCL_RS_UGATE_PCI_CMD_MASTER
    } else {
        cmd
    };
    unsafe {
        *out = GclRsUgateBmePlan {
            orig_cmd: cmd,
            new_cmd,
            need_enable: u32::from(need),
            valid: 1,
        };
    }
    GCL_RS_UGATE_OK
}

/// Compute the PCI_COMMAND word needed to restore only the BME bit to match `orig_cmd`.
///
/// # Safety
/// `out_restore_cmd` and `out_need_write` must be valid writable pointers when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ugate_bme_restore_plan(
    orig_cmd: u16,
    cur_cmd: u16,
    out_restore_cmd: *mut u16,
    out_need_write: *mut u32,
) -> u32 {
    if out_restore_cmd.is_null() || out_need_write.is_null() {
        return GCL_RS_UGATE_ERR_NULL;
    }
    if orig_cmd == u16::MAX || cur_cmd == u16::MAX {
        unsafe {
            *out_restore_cmd = cur_cmd;
            *out_need_write = 0;
        }
        return GCL_RS_UGATE_ERR_INACCESSIBLE;
    }
    let desired = (cur_cmd & !GCL_RS_UGATE_PCI_CMD_MASTER)
        | (orig_cmd & GCL_RS_UGATE_PCI_CMD_MASTER);
    let need_write = u32::from(desired != cur_cmd);
    unsafe {
        *out_restore_cmd = desired;
        *out_need_write = need_write;
    }
    GCL_RS_UGATE_OK
}

/// Check that the bridge's `PCI_COMMAND_MASTER` bit matches `orig_cmd` after restoration.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ugate_bme_verify_restored(orig_cmd: u16, after_cmd: u16) -> u32 {
    if orig_cmd == u16::MAX || after_cmd == u16::MAX {
        return 0;
    }
    u32::from((orig_cmd & GCL_RS_UGATE_PCI_CMD_MASTER) == (after_cmd & GCL_RS_UGATE_PCI_CMD_MASTER))
}

/* ===================== 3. Deterministic Safe TPC / SM Unlock ===================== */

/// Return TPC floorsweep/reconfig register geometry for Turing / Ampere / Ada.
///
/// # Safety
/// `out` must point to a valid writable `GclRsUgateTpcRegs` when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ugate_tpc_regs(
    boot0: u32,
    out: *mut GclRsUgateTpcRegs,
) -> u32 {
    if out.is_null() {
        return GCL_RS_UGATE_ERR_NULL;
    }
    let mut regs = GclRsUgateTpcRegs::default();
    if !boot0_valid(boot0) {
        unsafe {
            *out = regs;
        }
        return GCL_RS_UGATE_ERR_INACCESSIBLE;
    }
    let arch = arch_from_boot0(boot0);
    if arch == 0x17 || arch == 0x19 {
        regs.supported = 1;
        regs.family_kind = GCL_RS_UGATE_TPC_FAMILY_AMPERE_ADA;
        regs.plm_reg = GCL_RS_UGATE_GA_AD_RECONFIG_PLM;
        regs.gpc_ovr_base = GCL_RS_UGATE_GA_AD_GPC_OVR_BASE;
        regs.gpc_ovr_stride = GCL_RS_UGATE_GA_AD_TPC_STRIDE;
        regs.ctrl_opt_tpc_base = GCL_RS_UGATE_GA_AD_CTRL_OPT_TPC_BASE;
        regs.ctrl_opt_tpc_stride = GCL_RS_UGATE_GA_AD_TPC_STRIDE;
        regs.status_opt_tpc_base = GCL_RS_UGATE_GA_AD_STATUS_OPT_TPC_BASE;
        regs.status_opt_tpc_stride = GCL_RS_UGATE_GA_AD_TPC_STRIDE;
        regs.max_gpcs = if arch == 0x19 { 12 } else { 8 };
        unsafe {
            *out = regs;
        }
        return GCL_RS_UGATE_OK;
    }
    if arch == 0x16 {
        regs.supported = 1;
        regs.family_kind = GCL_RS_UGATE_TPC_FAMILY_TURING;
        regs.plm_reg = GCL_RS_UGATE_TU_FLOORSWEEP_PLM;
        regs.en_sw_override_reg = GCL_RS_UGATE_TU_EN_SW_OVERRIDE;
        regs.opt_tpc_gpc0_dis_reg = GCL_RS_UGATE_TU_OPT_TPC_GPC0_DIS;
        regs.max_gpcs = 6;
        unsafe {
            *out = regs;
        }
        return GCL_RS_UGATE_OK;
    }
    unsafe {
        *out = regs;
    }
    GCL_RS_UGATE_SKIP_UNSUPPORTED
}

/// Check if `RECONFIG_PLM` or `FLOORSWEEP_PLM` allows PL0 writes (`1` = open, `0` = locked/bad).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ugate_tpc_plm_is_open(plm_val: u32) -> u32 {
    u32::from(plm_allows_pl0_write(plm_val))
}

/// Compute the deterministic safe TPC enable bitmask.
///
/// Safety invariant:
/// `safe_enable_mask = reconf_mask & !(defective_mask | disable_cp_mask) & status_disabled_mask`.
/// Never enables any bit set in `defective_mask` or `disable_cp_mask`, never enables
/// plain `opt_fuse` disabled bits without `reconf_mask`, and returns `0` if any input
/// register readback is inaccessible (`0xffff_ffff` or `0xbadf_xxxx`).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ugate_tpc_safe_mask(
    reconf_mask: u32,
    defective_mask: u32,
    disable_cp_mask: u32,
    status_disabled_mask: u32,
) -> u32 {
    if is_inaccessible(reconf_mask)
        || is_inaccessible(defective_mask)
        || is_inaccessible(disable_cp_mask)
        || is_inaccessible(status_disabled_mask)
    {
        return 0;
    }
    reconf_mask & !(defective_mask | disable_cp_mask) & status_disabled_mask
}

/* ===================== 4. BAR1 Aperture Expansion Preflight ===================== */

/// Evaluate AD102 (RTX 4090) 64 GiB BAR1 expansion or Turing XVE ReBAR preflight.
///
/// # Safety
/// `input` and `out` must be valid pointers when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ugate_bar1_preflight(
    input: *const GclRsUgateBar1In,
    out: *mut GclRsUgateBar1Out,
) -> u32 {
    if input.is_null() || out.is_null() {
        return GCL_RS_UGATE_ERR_NULL;
    }
    let inp = unsafe { *input };
    let mut res = GclRsUgateBar1Out::default();

    if !boot0_valid(inp.boot0) {
        res.reason = GCL_RS_UGATE_ERR_INACCESSIBLE;
        unsafe {
            *out = res;
        }
        return res.reason;
    }

    let arch = arch_from_boot0(inp.boot0);
    let chip = chip_from_boot0(inp.boot0);

    /* Path A: AD102 RTX 4090 (dev_id == 0x2684) 32 GiB -> 64 GiB via SEC2 write */
    if arch == 0x19 && chip == 0x192 && inp.dev_id == GCL_RS_UGATE_AD102_RTX4090_DEVID {
        res.supported = 1;
        res.mode = GCL_RS_UGATE_BAR1_MODE_AD102_SEC2_64G;
        res.cya_reg = GCL_RS_UGATE_AD102_CYA_REG;
        res.cfg_reg = GCL_RS_UGATE_AD102_CFG_REG;
        let target_gib = if inp.target_bar1_gib == 0 {
            64
        } else {
            inp.target_bar1_gib
        };
        if target_gib != 64 {
            res.reason = GCL_RS_UGATE_ERR_INVALID_SIZE;
            unsafe {
                *out = res;
            }
            return res.reason;
        }
        if is_inaccessible(inp.cya_0x88724) || is_inaccessible(inp.cfg_0x88dcc) {
            res.reason = GCL_RS_UGATE_ERR_INACCESSIBLE;
            unsafe {
                *out = res;
            }
            return res.reason;
        }
        if inp.cya_0x88724 != GCL_RS_UGATE_AD102_CYA_EXPECT
            || inp.cfg_0x88dcc != GCL_RS_UGATE_AD102_CFG_EXPECT
        {
            res.reason = GCL_RS_UGATE_ERR_LAYOUT_MISMATCH;
            unsafe {
                *out = res;
            }
            return res.reason;
        }
        let target_bytes = 64u64 << 30;
        if inp.parent_pref_window_bytes < target_bytes {
            res.reason = GCL_RS_UGATE_ERR_WINDOW_TOO_SMALL;
            unsafe {
                *out = res;
            }
            return res.reason;
        }
        res.can_expand = 1;
        res.reason = GCL_RS_UGATE_OK;
        res.target_bar1_gib = 64;
        res.cya_target = GCL_RS_UGATE_AD102_CYA_TARGET;
        res.cfg_target = GCL_RS_UGATE_AD102_CFG_TARGET;
        unsafe {
            *out = res;
        }
        return GCL_RS_UGATE_OK;
    }

    /* Path B: Turing (TU10x / TU11x) XVE ReBAR (1..=64 GiB power of two) */
    if arch == 0x16 {
        res.supported = 1;
        res.mode = GCL_RS_UGATE_BAR1_MODE_TURING_XVE_REBAR;
        res.xve_cap_reg = GCL_RS_UGATE_TU_XVE_CAP_REG;
        res.xve_ctrl_reg = GCL_RS_UGATE_TU_XVE_CTRL_REG;

        let gib = inp.target_bar1_gib;
        if gib == 0 || gib > 64 || !gib.is_power_of_two() {
            res.reason = GCL_RS_UGATE_ERR_INVALID_SIZE;
            unsafe {
                *out = res;
            }
            return res.reason;
        }
        let target_bytes = (gib as u64) << 30;
        if inp.parent_pref_window_bytes < target_bytes {
            res.reason = GCL_RS_UGATE_ERR_WINDOW_TOO_SMALL;
            unsafe {
                *out = res;
            }
            return res.reason;
        }
        /* idx = log2(size_mb) = log2(gib) + 10 (e.g. 1 GiB -> 10, 32 GiB -> 15, 64 GiB -> 16) */
        let idx = gib.trailing_zeros() + 10;
        /* PCIe ReBAR Cap bits [23:4]: advertise 1 MiB (bit 4) through target size (bit 4 + idx). */
        let advertise_mask = ((1u32 << (idx + 1)) - 1) << 4;

        res.can_expand = 1;
        res.reason = GCL_RS_UGATE_OK;
        res.target_bar1_gib = gib;
        res.xve_0x610_mask = advertise_mask;
        res.xve_0xbc0_size_idx = idx;
        unsafe {
            *out = res;
        }
        return GCL_RS_UGATE_OK;
    }

    res.reason = GCL_RS_UGATE_SKIP_UNSUPPORTED;
    unsafe {
        *out = res;
    }
    GCL_RS_UGATE_SKIP_UNSUPPORTED
}

/* ===================== 5. Blackwell GB20x Read-Only Telemetry Decoder ===================== */

/// Decode Blackwell GB20x feature/PLM telemetry strictly read-only (`can_unlock_from_host` is
/// always `0`).
///
/// # Safety
/// `out` must point to a valid writable `GclRsUgateBlackwellTelemetry` when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ugate_blackwell_decode(
    boot0: u32,
    feat_ovr_plm: u32,
    feat_readout_1: u32,
    fuse_ss_fmla32: u32,
    fuse_feat_ovr_dis: u32,
    out: *mut GclRsUgateBlackwellTelemetry,
) -> u32 {
    if out.is_null() {
        return GCL_RS_UGATE_ERR_NULL;
    }
    let mut tel = GclRsUgateBlackwellTelemetry {
        is_blackwell: 0,
        chip: 0,
        arch: 0,
        is_clamped: 0,
        is_pl3_only: 0,
        override_path_open: 0,
        can_unlock_from_host: 0,
        regs_valid: 0,
    };
    if !boot0_valid(boot0) {
        unsafe {
            *out = tel;
        }
        return GCL_RS_UGATE_ERR_INACCESSIBLE;
    }
    let arch = arch_from_boot0(boot0);
    let chip = chip_from_boot0(boot0);
    tel.arch = arch;
    tel.chip = chip;

    if !is_blackwell_arch(arch) {
        unsafe {
            *out = tel;
        }
        return GCL_RS_UGATE_SKIP_UNSUPPORTED;
    }

    tel.is_blackwell = 1;
    let plm_ok = !is_inaccessible(feat_ovr_plm);
    let r1_ok = !is_inaccessible(feat_readout_1);
    let fmla_ok = !is_inaccessible(fuse_ss_fmla32);
    let dis_ok = !is_inaccessible(fuse_feat_ovr_dis);
    tel.regs_valid = u32::from(plm_ok && r1_ok && fmla_ok && dis_ok);

    let clamped = (fmla_ok && fuse_ss_fmla32 != 0)
        || (r1_ok && feat_readout_1 == GCL_RS_UGATE_BW_CLAMPED_READOUT_1);
    let pl3_only = plm_ok && (feat_ovr_plm & 0x0000_00f0) == 0x0000_0080;
    let ovr_open = dis_ok && fuse_feat_ovr_dis == 0;

    tel.is_clamped = u32::from(clamped);
    tel.is_pl3_only = u32::from(pl3_only);
    tel.override_path_open = u32::from(ovr_open);
    tel.can_unlock_from_host = 0;

    unsafe {
        *out = tel;
    }
    GCL_RS_UGATE_OK
}

/* ===================== Comprehensive Unit Tests ===================== */

#[cfg(test)]
mod tests {
    use super::*;

    const BOOT0_TU106: u32 = 0x1660_00a1;
    const BOOT0_TU116: u32 = 0x1680_00a1;
    const BOOT0_TU11X_169: u32 = 0x1690_00a1;
    const BOOT0_TU117: u32 = 0x1670_00a1;
    const BOOT0_GA102: u32 = 0x1720_00a1;
    const BOOT0_AD102: u32 = 0x1920_00a1;
    const BOOT0_AD103: u32 = 0x1930_00a1;
    const BOOT0_GB202: u32 = 0x1b20_00a1;
    const BOOT0_GB206: u32 = 0x1b60_00a1;
    const BOOT0_GB21X: u32 = 0x2120_00a1;

    #[test]
    fn quadro_plan_ga102_open_plm_allows_write() {
        let mut plan = GclRsUgateQuadroPlan::default();
        let rc = unsafe { gcl_rs_ugate_quadro_plan(BOOT0_GA102, 0xffff_ffff, 0, &mut plan) };
        assert_eq!(rc, GCL_RS_UGATE_OK);
        assert_eq!(plan.supported, 1);
        assert_eq!(plan.can_write, 1);
        assert_eq!(plan.arch, 0x17);
        assert_eq!(plan.feat_plm_reg, 0x0082_3804);
        assert_eq!(plan.quadro_reg, 0x0082_3808);
        assert_eq!(plan.readout_reg, 0x0082_3814);
        assert_eq!(plan.master_dis_reg, 0x0082_03f0);
        assert_eq!(plan.write_val, 0x0390_0888);
    }

    #[test]
    fn quadro_plan_ad102_and_ad103_open_plm() {
        let mut plan = GclRsUgateQuadroPlan::default();
        let rc_102 = unsafe { gcl_rs_ugate_quadro_plan(BOOT0_AD102, 0x0000_00ff, 0, &mut plan) };
        assert_eq!(rc_102, GCL_RS_UGATE_OK);
        assert_eq!(plan.can_write, 1);
        assert_eq!(plan.arch, 0x19);
        assert_eq!(plan.quadro_reg, 0x0082_3808);

        let rc_103 = unsafe { gcl_rs_ugate_quadro_plan(BOOT0_AD103, 0xffff_ffff, 0, &mut plan) };
        assert_eq!(rc_103, GCL_RS_UGATE_OK);
        assert_eq!(plan.can_write, 1);
        assert_eq!(plan.master_dis_reg, 0x0082_03f0);
        assert_eq!(plan.write_val, 0x0390_0888);
    }

    #[test]
    fn quadro_plan_tu106_turing_registers() {
        let mut plan = GclRsUgateQuadroPlan::default();
        let rc = unsafe { gcl_rs_ugate_quadro_plan(BOOT0_TU106, 0xffff_ffff, 0, &mut plan) };
        assert_eq!(rc, GCL_RS_UGATE_OK);
        assert_eq!(plan.supported, 1);
        assert_eq!(plan.can_write, 1);
        assert_eq!(plan.arch, 0x16);
        assert_eq!(plan.feat_plm_reg, 0x0040_9650);
        assert_eq!(plan.quadro_reg, 0x0040_9654);
        assert_eq!(plan.readout_reg, 0x0040_9660);
        assert_eq!(plan.master_dis_reg, 0x0002_13f0);
        assert_eq!(plan.write_val, 0x0390_0888);
    }

    #[test]
    fn quadro_plan_skips_tu116_and_tu11x() {
        for boot0 in [BOOT0_TU116, BOOT0_TU11X_169, BOOT0_TU117] {
            let mut plan = GclRsUgateQuadroPlan::default();
            let rc = unsafe { gcl_rs_ugate_quadro_plan(boot0, 0xffff_ffff, 0, &mut plan) };
            assert_eq!(rc, GCL_RS_UGATE_SKIP_UNSUPPORTED);
            assert_eq!(plan.supported, 0);
            assert_eq!(plan.can_write, 0);
        }
    }

    #[test]
    fn quadro_plan_skips_blackwell_gb202_gb206_and_arch21() {
        for boot0 in [BOOT0_GB202, BOOT0_GB206, BOOT0_GB21X] {
            let mut plan = GclRsUgateQuadroPlan::default();
            let rc = unsafe { gcl_rs_ugate_quadro_plan(boot0, 0xffff_ffff, 0, &mut plan) };
            assert_eq!(rc, GCL_RS_UGATE_SKIP_UNSUPPORTED);
            assert_eq!(plan.supported, 0);
            assert_eq!(plan.can_write, 0);
        }
    }

    #[test]
    fn quadro_plan_blocks_locked_plm_and_master_dis() {
        let mut plan = GclRsUgateQuadroPlan::default();
        let rc_plm = unsafe { gcl_rs_ugate_quadro_plan(BOOT0_GA102, 0x0000_008f, 0, &mut plan) };
        assert_eq!(rc_plm, GCL_RS_UGATE_ERR_PLM_LOCKED);
        assert_eq!(plan.supported, 1);
        assert_eq!(plan.can_write, 0);

        let rc_dis = unsafe { gcl_rs_ugate_quadro_plan(BOOT0_GA102, 0xffff_ffff, 1, &mut plan) };
        assert_eq!(rc_dis, GCL_RS_UGATE_ERR_MASTER_DIS);
        assert_eq!(plan.supported, 1);
        assert_eq!(plan.can_write, 0);
    }

    #[test]
    fn quadro_plan_rejects_inaccessible_and_null() {
        let mut plan = GclRsUgateQuadroPlan::default();
        assert_eq!(
            unsafe { gcl_rs_ugate_quadro_plan(BOOT0_GA102, 0xffff_ffff, 0, core::ptr::null_mut()) },
            GCL_RS_UGATE_ERR_NULL
        );
        assert_eq!(
            unsafe { gcl_rs_ugate_quadro_plan(0xffff_ffff, 0xffff_ffff, 0, &mut plan) },
            GCL_RS_UGATE_ERR_INACCESSIBLE
        );
        assert_eq!(
            unsafe { gcl_rs_ugate_quadro_plan(BOOT0_GA102, 0xbadf_00ff, 0, &mut plan) },
            GCL_RS_UGATE_ERR_INACCESSIBLE
        );
        assert_eq!(
            unsafe { gcl_rs_ugate_quadro_plan(BOOT0_GA102, 0xffff_ffff, 0xffff_ffff, &mut plan) },
            GCL_RS_UGATE_ERR_INACCESSIBLE
        );
        assert_eq!(
            unsafe { gcl_rs_ugate_quadro_plan(BOOT0_GA102, 0xffff_ffff, 0xbadf_0000, &mut plan) },
            GCL_RS_UGATE_ERR_INACCESSIBLE
        );
    }

    #[test]
    fn quadro_verify_ga102_and_tu10x_transitions() {
        // Pre-write readouts must fail verification
        assert_eq!(gcl_rs_ugate_quadro_verify(0x0390_0888, 0x0000_0233), 0);
        assert_eq!(gcl_rs_ugate_quadro_verify(0x0390_0888, 0x0000_02f3), 0);
        // Post-write GA102 (0x233 -> 0x300) and TU10x (0x2f3 -> 0x3c0) must pass
        assert_eq!(gcl_rs_ugate_quadro_verify(0x0390_0888, 0x0000_0300), 1);
        assert_eq!(gcl_rs_ugate_quadro_verify(0x0390_0888, 0x0000_03c0), 1);
    }

    #[test]
    fn quadro_verify_rejects_bad_values_and_pri_faults() {
        assert_eq!(gcl_rs_ugate_quadro_verify(0x0000_0000, 0x0000_0300), 0);
        assert_eq!(gcl_rs_ugate_quadro_verify(0x0390_0888, 0x0000_0301), 0);
        assert_eq!(gcl_rs_ugate_quadro_verify(0x0390_0888, 0x0000_0200), 0);
        assert_eq!(gcl_rs_ugate_quadro_verify(0xffff_ffff, 0x0000_0300), 0);
        assert_eq!(gcl_rs_ugate_quadro_verify(0x0390_0888, 0xbadf_0300), 0);
        assert_eq!(gcl_rs_ugate_quadro_verify(0x0390_0888, 0xffff_ffff), 0);
    }

    #[test]
    fn bridge_master_enables_when_bme_clear() {
        let mut plan = GclRsUgateBmePlan::default();
        let rc = unsafe { gcl_rs_ugate_bme_plan(0x0003, &mut plan) };
        assert_eq!(rc, GCL_RS_UGATE_OK);
        assert_eq!(plan.valid, 1);
        assert_eq!(plan.need_enable, 1);
        assert_eq!(plan.orig_cmd, 0x0003);
        assert_eq!(plan.new_cmd, 0x0007);
    }

    #[test]
    fn bridge_master_noop_when_bme_already_set() {
        let mut plan = GclRsUgateBmePlan::default();
        let rc = unsafe { gcl_rs_ugate_bme_plan(0x0007, &mut plan) };
        assert_eq!(rc, GCL_RS_UGATE_OK);
        assert_eq!(plan.valid, 1);
        assert_eq!(plan.need_enable, 0);
        assert_eq!(plan.new_cmd, 0x0007);
    }

    #[test]
    fn bridge_master_rejects_0xffff_and_null() {
        let mut plan = GclRsUgateBmePlan::default();
        assert_eq!(
            unsafe { gcl_rs_ugate_bme_plan(0x0003, core::ptr::null_mut()) },
            GCL_RS_UGATE_ERR_NULL
        );
        let rc = unsafe { gcl_rs_ugate_bme_plan(0xffff, &mut plan) };
        assert_eq!(rc, GCL_RS_UGATE_ERR_INACCESSIBLE);
        assert_eq!(plan.valid, 0);
        assert_eq!(plan.need_enable, 0);
    }

    #[test]
    fn bridge_master_restore_plan_preserves_other_bits() {
        let mut restore_cmd = 0u16;
        let mut need_write = 0u32;
        let rc = unsafe {
            gcl_rs_ugate_bme_restore_plan(0x0002, 0x0146, &mut restore_cmd, &mut need_write)
        };
        assert_eq!(rc, GCL_RS_UGATE_OK);
        assert_eq!(need_write, 1);
        assert_eq!(restore_cmd, 0x0142);
        assert_eq!(gcl_rs_ugate_bme_verify_restored(0x0002, restore_cmd), 1);
        assert_eq!(gcl_rs_ugate_bme_verify_restored(0x0002, 0x0146), 0);
        assert_eq!(gcl_rs_ugate_bme_verify_restored(0x0002, 0xffff), 0);
    }

    #[test]
    fn tpc_regs_ampere_ada_turing_and_blackwell() {
        let mut r = GclRsUgateTpcRegs::default();
        assert_eq!(unsafe { gcl_rs_ugate_tpc_regs(BOOT0_GA102, &mut r) }, GCL_RS_UGATE_OK);
        assert_eq!(r.family_kind, GCL_RS_UGATE_TPC_FAMILY_AMPERE_ADA);
        assert_eq!(r.plm_reg, 0x0082_00d8);
        assert_eq!(r.gpc_ovr_base, 0x0082_0a40);
        assert_eq!(r.ctrl_opt_tpc_base, 0x0082_0838);
        assert_eq!(r.status_opt_tpc_base, 0x0082_0c38);
        assert_eq!(r.gpc_ovr_stride, 4);
        assert_eq!(r.max_gpcs, 8);

        assert_eq!(unsafe { gcl_rs_ugate_tpc_regs(BOOT0_AD102, &mut r) }, GCL_RS_UGATE_OK);
        assert_eq!(r.max_gpcs, 12);

        for tu in [BOOT0_TU106, BOOT0_TU116] {
            assert_eq!(unsafe { gcl_rs_ugate_tpc_regs(tu, &mut r) }, GCL_RS_UGATE_OK);
            assert_eq!(r.family_kind, GCL_RS_UGATE_TPC_FAMILY_TURING);
            assert_eq!(r.plm_reg, 0x0002_10dc);
            assert_eq!(r.en_sw_override_reg, 0x0002_1040);
            assert_eq!(r.opt_tpc_gpc0_dis_reg, 0x0002_1760);
        }

        assert_eq!(
            unsafe { gcl_rs_ugate_tpc_regs(BOOT0_GB202, &mut r) },
            GCL_RS_UGATE_SKIP_UNSUPPORTED
        );
        assert_eq!(r.supported, 0);
    }

    #[test]
    fn tpc_safe_mask_only_enables_clean_reconf_disabled_bits() {
        let mask = gcl_rs_ugate_tpc_safe_mask(0x0000_003f, 0, 0, 0x0000_000c);
        assert_eq!(mask, 0x0000_000c);
        assert_eq!(gcl_rs_ugate_tpc_plm_is_open(0xffff_ffff), 1);
        assert_eq!(gcl_rs_ugate_tpc_plm_is_open(0x0000_00ff), 1);
        assert_eq!(gcl_rs_ugate_tpc_plm_is_open(0x0000_008f), 0);
        assert_eq!(gcl_rs_ugate_tpc_plm_is_open(0xbadf_00ff), 0);
    }

    #[test]
    fn tpc_safe_mask_never_clears_defective_or_disable_cp_bits() {
        let reconf = 0x0000_00ff;
        let defective = 0x0000_0005;   // bits 0 and 2 physically defective
        let disable_cp = 0x0000_0012;  // bits 1 and 4 checkpoint-disabled
        let status_dis = 0x0000_00ff;
        let safe = gcl_rs_ugate_tpc_safe_mask(reconf, defective, disable_cp, status_dis);
        assert_eq!(safe, 0x0000_00e8);
        assert_eq!(safe & defective, 0);
        assert_eq!(safe & disable_cp, 0);
    }

    #[test]
    fn tpc_safe_mask_never_enables_plain_opt_fuse_without_reconf() {
        // Plain opt_fuse disabled bits 0..5, but only bit 1 is in reconf_mask
        let safe = gcl_rs_ugate_tpc_safe_mask(0x0000_0002, 0, 0, 0x0000_003f);
        assert_eq!(safe, 0x0000_0002);
        // Zero reconf_mask must always return 0 even when status_disabled != 0
        assert_eq!(gcl_rs_ugate_tpc_safe_mask(0, 0, 0, 0x0000_00ff), 0);
    }

    #[test]
    fn tpc_safe_mask_rejects_inaccessible_pri_readbacks() {
        assert_eq!(gcl_rs_ugate_tpc_safe_mask(0xffff_ffff, 0, 0, 0x0f), 0);
        assert_eq!(gcl_rs_ugate_tpc_safe_mask(0x0f, 0xbadf_0000, 0, 0x0f), 0);
        assert_eq!(gcl_rs_ugate_tpc_safe_mask(0x0f, 0, 0xffff_ffff, 0x0f), 0);
        assert_eq!(gcl_rs_ugate_tpc_safe_mask(0x0f, 0, 0, 0xbadf_000f), 0);
    }

    #[test]
    fn bar1_preflight_ad102_rtx4090_accepts_exact_64g_layout() {
        let inp = GclRsUgateBar1In {
            boot0: BOOT0_AD102,
            dev_id: 0x2684,
            _pad0: 0,
            cya_0x88724: 0x28,
            cfg_0x88dcc: 0x8000_0009,
            target_bar1_gib: 64,
            _pad1: 0,
            parent_pref_window_bytes: 64u64 << 30,
        };
        let mut out = GclRsUgateBar1Out::default();
        let rc = unsafe { gcl_rs_ugate_bar1_preflight(&inp, &mut out) };
        assert_eq!(rc, GCL_RS_UGATE_OK);
        assert_eq!(out.supported, 1);
        assert_eq!(out.can_expand, 1);
        assert_eq!(out.mode, GCL_RS_UGATE_BAR1_MODE_AD102_SEC2_64G);
        assert_eq!(out.cya_reg, 0x0008_8724);
        assert_eq!(out.cya_target, 0x30);
        assert_eq!(out.cfg_reg, 0x0008_8dcc);
        assert_eq!(out.cfg_target, 0x8000_000a);
        assert_eq!(out.target_bar1_gib, 64);
    }

    #[test]
    fn bar1_preflight_ad102_strictly_rejects_unknown_layout_or_small_window() {
        let base = GclRsUgateBar1In {
            boot0: BOOT0_AD102,
            dev_id: 0x2684,
            _pad0: 0,
            cya_0x88724: 0x28,
            cfg_0x88dcc: 0x8000_0009,
            target_bar1_gib: 64,
            _pad1: 0,
            parent_pref_window_bytes: 64u64 << 30,
        };
        let mut out = GclRsUgateBar1Out::default();

        // Wrong CYA
        let mut bad_cya = base;
        bad_cya.cya_0x88724 = 0x30;
        assert_eq!(
            unsafe { gcl_rs_ugate_bar1_preflight(&bad_cya, &mut out) },
            GCL_RS_UGATE_ERR_LAYOUT_MISMATCH
        );
        assert_eq!(out.can_expand, 0);

        // Wrong CFG
        let mut bad_cfg = base;
        bad_cfg.cfg_0x88dcc = 0x8000_0008;
        assert_eq!(
            unsafe { gcl_rs_ugate_bar1_preflight(&bad_cfg, &mut out) },
            GCL_RS_UGATE_ERR_LAYOUT_MISMATCH
        );

        // Parent bridge window too small (32 GiB < 64 GiB)
        let mut small_win = base;
        small_win.parent_pref_window_bytes = 32u64 << 30;
        assert_eq!(
            unsafe { gcl_rs_ugate_bar1_preflight(&small_win, &mut out) },
            GCL_RS_UGATE_ERR_WINDOW_TOO_SMALL
        );

        // AD103 is not AD102 RTX 4090
        let mut ad103 = base;
        ad103.boot0 = BOOT0_AD103;
        ad103.dev_id = 0x2704;
        assert_eq!(
            unsafe { gcl_rs_ugate_bar1_preflight(&ad103, &mut out) },
            GCL_RS_UGATE_SKIP_UNSUPPORTED
        );
    }

    #[test]
    fn bar1_preflight_turing_rebar_window_fit_and_masks() {
        for (boot0, gib, expected_idx, expected_mask) in [
            (BOOT0_TU106, 1u32, 10u32, 0x0000_7ff0u32),
            (BOOT0_TU106, 16u32, 14u32, 0x0007_fff0u32),
            (BOOT0_TU106, 32u32, 15u32, 0x000f_fff0u32),
            (BOOT0_TU116, 64u32, 16u32, 0x001f_fff0u32),
        ] {
            let inp = GclRsUgateBar1In {
                boot0,
                dev_id: 0x1f08,
                _pad0: 0,
                cya_0x88724: 0,
                cfg_0x88dcc: 0,
                target_bar1_gib: gib,
                _pad1: 0,
                parent_pref_window_bytes: (gib as u64) << 30,
            };
            let mut out = GclRsUgateBar1Out::default();
            let rc = unsafe { gcl_rs_ugate_bar1_preflight(&inp, &mut out) };
            assert_eq!(rc, GCL_RS_UGATE_OK);
            assert_eq!(out.can_expand, 1);
            assert_eq!(out.mode, GCL_RS_UGATE_BAR1_MODE_TURING_XVE_REBAR);
            assert_eq!(out.xve_cap_reg, 0x0008_8610);
            assert_eq!(out.xve_ctrl_reg, 0x0008_8bc0);
            assert_eq!(out.xve_0xbc0_size_idx, expected_idx);
            assert_eq!(out.xve_0x610_mask, expected_mask);
            assert_ne!(out.xve_0x610_mask & (1u32 << (expected_idx + 4)), 0);
        }

        // Window smaller than target (16 GiB window for 32 GiB target) must fail
        let too_small = GclRsUgateBar1In {
            boot0: BOOT0_TU106,
            dev_id: 0x1f08,
            _pad0: 0,
            cya_0x88724: 0,
            cfg_0x88dcc: 0,
            target_bar1_gib: 32,
            _pad1: 0,
            parent_pref_window_bytes: 16u64 << 30,
        };
        let mut out = GclRsUgateBar1Out::default();
        assert_eq!(
            unsafe { gcl_rs_ugate_bar1_preflight(&too_small, &mut out) },
            GCL_RS_UGATE_ERR_WINDOW_TOO_SMALL
        );
        assert_eq!(out.can_expand, 0);

        // Non-power-of-two (12 GiB) or > 64 GiB (128 GiB) must fail
        let mut bad_size = too_small;
        bad_size.parent_pref_window_bytes = 256u64 << 30;
        for invalid in [0u32, 12u32, 128u32] {
            bad_size.target_bar1_gib = invalid;
            assert_eq!(
                unsafe { gcl_rs_ugate_bar1_preflight(&bad_size, &mut out) },
                GCL_RS_UGATE_ERR_INVALID_SIZE
            );
        }
    }

    #[test]
    fn blackwell_decode_gb202_clamped_pl3_and_open_override() {
        let mut tel = GclRsUgateBlackwellTelemetry::default();
        let rc = unsafe {
            gcl_rs_ugate_blackwell_decode(
                BOOT0_GB202,
                0x0000_008f, // PL3-only write mask
                0x00c3_6180, // clamped readout1
                0x0000_0001, // fmla32 fuse set
                0x0000_0000, // feat_ovr_dis == 0 -> override path open
                &mut tel,
            )
        };
        assert_eq!(rc, GCL_RS_UGATE_OK);
        assert_eq!(tel.is_blackwell, 1);
        assert_eq!(tel.arch, 0x1b);
        assert_eq!(tel.chip, 0x1b2);
        assert_eq!(tel.is_clamped, 1);
        assert_eq!(tel.is_pl3_only, 1);
        assert_eq!(tel.override_path_open, 1);
        assert_eq!(tel.can_unlock_from_host, 0);
        assert_eq!(tel.regs_valid, 1);
    }

    #[test]
    fn blackwell_decode_gb206_unclamped_and_arch_0x21() {
        let mut tel = GclRsUgateBlackwellTelemetry::default();
        let rc = unsafe {
            gcl_rs_ugate_blackwell_decode(
                BOOT0_GB206,
                0x0000_00ff, // not PL3-only
                0x0000_0000, // not clamped readout
                0x0000_0000, // fmla32 clear
                0x0000_0001, // override path disabled
                &mut tel,
            )
        };
        assert_eq!(rc, GCL_RS_UGATE_OK);
        assert_eq!(tel.is_blackwell, 1);
        assert_eq!(tel.chip, 0x1b6);
        assert_eq!(tel.is_clamped, 0);
        assert_eq!(tel.is_pl3_only, 0);
        assert_eq!(tel.override_path_open, 0);
        assert_eq!(tel.can_unlock_from_host, 0);

        let rc21 = unsafe {
            gcl_rs_ugate_blackwell_decode(
                BOOT0_GB21X,
                0x0000_0080,
                0x00c3_6180,
                0x0000_0000,
                0x0000_0000,
                &mut tel,
            )
        };
        assert_eq!(rc21, GCL_RS_UGATE_OK);
        assert_eq!(tel.is_blackwell, 1);
        assert_eq!(tel.arch, 0x21);
        assert_eq!(tel.is_clamped, 1);
        assert_eq!(tel.is_pl3_only, 1);
        assert_eq!(tel.override_path_open, 1);
        assert_eq!(tel.can_unlock_from_host, 0);
    }

    #[test]
    fn blackwell_decode_non_blackwell_ga102_returns_skip_and_readonly() {
        let mut tel = GclRsUgateBlackwellTelemetry::default();
        let rc = unsafe {
            gcl_rs_ugate_blackwell_decode(
                BOOT0_GA102,
                0x0000_0080,
                0x00c3_6180,
                1,
                0,
                &mut tel,
            )
        };
        assert_eq!(rc, GCL_RS_UGATE_SKIP_UNSUPPORTED);
        assert_eq!(tel.is_blackwell, 0);
        assert_eq!(tel.can_unlock_from_host, 0);
        assert_eq!(tel.arch, 0x17);
        assert_eq!(tel.chip, 0x172);
    }
}
