// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `no_std` register offset tables, BAR0/PROM/FWSEC/Booter bounds
//! planners, PCI command/BME evaluators, and transaction entry/step validators
//! shared between `win/gcl_kmdf/gpu_unlock/unlock_610.c` and
//! `linux/kmd/gpu_unlock/unlock_610.c`.
//!
//! Exported with `gcl_rs_u610_*` C ABI symbols and compiled into
//! `gcl_policy.obj` / `gcl_policy.o` with zero `panic_` symbols.

use core::slice;

/* Register offsets mirrored from gpu_unlock/registers.h */
pub const GCL_RS_U610_PROM_DATA: u32 = 0x0030_0000;
pub const GCL_RS_U610_PROM_MIN_HEADER: u64 = 0x1a;
pub const GCL_RS_U610_PROM_MAX_MAP: u64 = 1024 * 1024;
pub const GCL_RS_U610_ACR_SCRATCH: u32 = 0x0000_1400 + 14 * 4;

pub const GCL_RS_U610_SEC2_BASE: u32 = 0x0084_0000;
pub const GCL_RS_U610_SEC2_FALCON2_BASE: u32 = 0x0084_1000;
pub const GCL_RS_U610_FALCON2_WINDOW_SIZE: u64 = 0x0000_1000;
pub const GCL_RS_U610_MIN_BAR0_LEN: u64 =
    GCL_RS_U610_SEC2_FALCON2_BASE as u64 + GCL_RS_U610_FALCON2_WINDOW_SIZE;

pub const GCL_RS_U610_FALCON_MAILBOX0: u32 = 0x0000_0040;
pub const GCL_RS_U610_FALCON_MAILBOX1: u32 = 0x0000_0044;
pub const GCL_RS_U610_FALCON_FHSTATE: u32 = 0x0000_005c;
pub const GCL_RS_U610_FALCON_CPUCTL: u32 = 0x0000_0100;
pub const GCL_RS_U610_SEC2_CSBERRSTAT: u32 = 0x0000_0244;
pub const GCL_RS_U610_FALCON_ENGINE: u32 = 0x0000_03c0;
pub const GCL_RS_U610_FALCON_RESET_PLM: u32 = 0x0000_03c4;

pub const GCL_RS_U610_WPR2_ADDR_LO: u32 = 0x001f_a824;
pub const GCL_RS_U610_WPR2_ADDR_HI: u32 = 0x001f_a828;

pub const GCL_RS_U610_FUSE_SEC2_UCODE1: u32 = 0x0082_4140;
pub const GCL_RS_U610_FUSE_GSP_UCODE1: u32 = 0x0082_41c0;
pub const GCL_RS_U610_MAX_UCODE_ID: u32 = 16;

pub const GCL_RS_U610_BOOTER_HDR_BYTES: u32 = 72;
pub const GCL_RS_U610_FWSEC_V3_SIG_BYTES: u32 = 384;

pub const GCL_RS_U610_GFW_PLM_LEVEL0: u32 = 0x1;
pub const GCL_RS_U610_PCI_CMD_MEMORY: u16 = 0x0002;
pub const GCL_RS_U610_PCI_CMD_MASTER: u16 = 0x0004;

pub const GCL_RS_U610_BOOT_STATE_REG_COUNT: usize = 10;

/* Uniform return codes matching GCL_RS_UFSM_* */
pub const GCL_RS_U610_OK: u32 = 0;
pub const GCL_RS_U610_ERR_EINVAL: u32 = 1;
pub const GCL_RS_U610_ERR_ENODEV: u32 = 2;
pub const GCL_RS_U610_ERR_EIO: u32 = 3;
pub const GCL_RS_U610_ERR_EBUSY: u32 = 4;
pub const GCL_RS_U610_ERR_ERANGE: u32 = 6;
pub const GCL_RS_U610_USE_ASSETS_ERR: u32 = 10;

/* Lifecycle states matching enum gu_lifecycle / GCL_RS_UFSM_STATE_* */
const STATE_PUBLISHED: u32 = 1;
const STATE_ACTIVE: u32 = 2;

/// Ordered BAR0 register offsets for `struct gu_boot_state`.
const BOOT_STATE_OFFSETS: [u32; GCL_RS_U610_BOOT_STATE_REG_COUNT] = [
    GCL_RS_U610_SEC2_BASE + GCL_RS_U610_FALCON_CPUCTL,
    GCL_RS_U610_SEC2_BASE + GCL_RS_U610_FALCON_ENGINE,
    GCL_RS_U610_SEC2_BASE + GCL_RS_U610_FALCON_RESET_PLM,
    GCL_RS_U610_SEC2_BASE + GCL_RS_U610_FALCON_MAILBOX0,
    GCL_RS_U610_SEC2_BASE + GCL_RS_U610_FALCON_MAILBOX1,
    GCL_RS_U610_ACR_SCRATCH,
    GCL_RS_U610_SEC2_BASE + GCL_RS_U610_SEC2_CSBERRSTAT,
    GCL_RS_U610_SEC2_BASE + GCL_RS_U610_FALCON_FHSTATE,
    GCL_RS_U610_WPR2_ADDR_LO,
    GCL_RS_U610_WPR2_ADDR_HI,
];

#[inline]
const fn is_inaccessible(value: u32) -> bool {
    value == u32::MAX || (value & 0xffff_0000) == 0xbadf_0000
}

/* ===================== BAR0 & Register Offset Helpers ===================== */

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_u610_bar_bounds_ok(bar_len: u64, offset: u32, width: u32) -> u32 {
    let off = offset as u64;
    let w = width as u64;
    u32::from(w > 0 && off <= bar_len && (bar_len - off) >= w)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_u610_check_bar0_window(bar_len: u64) -> u32 {
    if bar_len < GCL_RS_U610_MIN_BAR0_LEN {
        GCL_RS_U610_ERR_EINVAL
    } else {
        GCL_RS_U610_OK
    }
}

/// # Safety
/// `out_offsets` must point to at least `max_count` writable `u32` entries when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_u610_boot_state_offsets(
    out_offsets: *mut u32,
    max_count: u32,
) -> u32 {
    if out_offsets.is_null() || (max_count as usize) < BOOT_STATE_OFFSETS.len() {
        return 0;
    }
    let dst = unsafe { slice::from_raw_parts_mut(out_offsets, BOOT_STATE_OFFSETS.len()) };
    dst.copy_from_slice(&BOOT_STATE_OFFSETS);
    BOOT_STATE_OFFSETS.len() as u32
}

/// # Safety
/// `out_offset` must be a valid writable pointer when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_u610_fuse_reg_offset(
    is_gsp: u32,
    ucode_id: u32,
    out_offset: *mut u32,
) -> u32 {
    if out_offset.is_null() || ucode_id == 0 || ucode_id > GCL_RS_U610_MAX_UCODE_ID {
        return GCL_RS_U610_ERR_EIO;
    }
    let base = if is_gsp != 0 {
        GCL_RS_U610_FUSE_GSP_UCODE1
    } else {
        GCL_RS_U610_FUSE_SEC2_UCODE1
    };
    let Some(delta) = (ucode_id - 1).checked_mul(4) else {
        return GCL_RS_U610_ERR_EIO;
    };
    let Some(reg) = base.checked_add(delta) else {
        return GCL_RS_U610_ERR_EIO;
    };
    unsafe {
        *out_offset = reg;
    }
    GCL_RS_U610_OK
}

/// # Safety
/// `out_len` must be a valid writable pointer when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_u610_prom_map_len(bar_len: u64, out_len: *mut usize) -> u32 {
    if out_len.is_null() {
        return GCL_RS_U610_ERR_EINVAL;
    }
    let prom_base = GCL_RS_U610_PROM_DATA as u64;
    if bar_len < prom_base + GCL_RS_U610_PROM_MIN_HEADER {
        return GCL_RS_U610_ERR_ENODEV;
    }
    let avail = bar_len - prom_base;
    let mapped = if avail < GCL_RS_U610_PROM_MAX_MAP {
        avail
    } else {
        GCL_RS_U610_PROM_MAX_MAP
    };
    unsafe {
        *out_len = mapped as usize;
    }
    GCL_RS_U610_OK
}

/// # Safety
/// `addrs` must point to at least `count` readable `u32` entries when `count > 0`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_u610_validate_priv_addrs(
    addrs: *const u32,
    count: usize,
    bar_len: u64,
) -> u32 {
    if count == 0 {
        return GCL_RS_U610_OK;
    }
    if addrs.is_null() {
        return GCL_RS_U610_ERR_EINVAL;
    }
    let slice = unsafe { slice::from_raw_parts(addrs, count) };
    let mut i = 0usize;
    while i < slice.len() {
        let Some(end) = (slice[i] as u64).checked_add(4) else {
            return GCL_RS_U610_ERR_ERANGE;
        };
        if end > bar_len {
            return GCL_RS_U610_ERR_ERANGE;
        }
        i += 1;
    }
    GCL_RS_U610_OK
}

/* ===================== PCI Command & BME Validators ===================== */

/// # Safety
/// Output pointers must be valid writable pointers when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_u610_eval_claim_bme(
    cmd: u16,
    resume: u32,
    out_new_cmd: *mut u16,
    out_orig_cmd: *mut u16,
    out_need_clear: *mut u32,
) -> u32 {
    if out_new_cmd.is_null() || out_orig_cmd.is_null() || out_need_clear.is_null() {
        return GCL_RS_U610_ERR_EINVAL;
    }
    if cmd == u16::MAX {
        return GCL_RS_U610_ERR_ENODEV;
    }
    if (cmd & GCL_RS_U610_PCI_CMD_MASTER) != 0 {
        let cleared = cmd & !GCL_RS_U610_PCI_CMD_MASTER;
        let orig = if resume != 0 { cmd } else { cleared };
        unsafe {
            *out_new_cmd = cleared;
            *out_orig_cmd = orig;
            *out_need_clear = 1;
        }
    } else {
        unsafe {
            *out_new_cmd = cmd;
            *out_orig_cmd = cmd;
            *out_need_clear = 0;
        }
    }
    GCL_RS_U610_OK
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_u610_check_bme_cleared(cmd: u16) -> u32 {
    if cmd == u16::MAX || (cmd & GCL_RS_U610_PCI_CMD_MASTER) != 0 {
        GCL_RS_U610_ERR_EBUSY
    } else {
        GCL_RS_U610_OK
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_u610_check_bme_enabled(cmd: u16) -> u32 {
    if cmd == u16::MAX || (cmd & GCL_RS_U610_PCI_CMD_MASTER) == 0 {
        GCL_RS_U610_ERR_EIO
    } else {
        GCL_RS_U610_OK
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_u610_check_suspended_cmd(cmd: u16) -> u32 {
    if cmd == u16::MAX || (cmd & GCL_RS_U610_PCI_CMD_MEMORY) == 0 {
        GCL_RS_U610_ERR_ENODEV
    } else {
        GCL_RS_U610_OK
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_u610_verify_cmd_restored(now: u16, original: u16) -> u32 {
    let mask = GCL_RS_U610_PCI_CMD_MEMORY | GCL_RS_U610_PCI_CMD_MASTER;
    if (now & mask) != (original & mask) {
        GCL_RS_U610_ERR_EIO
    } else {
        GCL_RS_U610_OK
    }
}

/* ===================== Radix, Booter & FWSEC Planners ===================== */

/// # Safety
/// `out_total` must be a valid writable pointer when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_u610_radix_total_pages(
    table_pages: u64,
    leaf_pages: u64,
    out_total: *mut u32,
) -> u32 {
    if out_total.is_null() {
        return GCL_RS_U610_ERR_EINVAL;
    }
    let Some(total) = table_pages.checked_add(leaf_pages) else {
        return GCL_RS_U610_ERR_ERANGE;
    };
    if total == 0 || total > u32::MAX as u64 {
        return GCL_RS_U610_ERR_ERANGE;
    }
    unsafe {
        *out_total = total as u32;
    }
    GCL_RS_U610_OK
}

/// # Safety
/// `out_sig_off` must be a valid writable pointer when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_u610_booter_sig_offset(
    image_bytes: u32,
    out_sig_off: *mut usize,
) -> u32 {
    if out_sig_off.is_null() {
        return GCL_RS_U610_ERR_EINVAL;
    }
    let Some(off) = (GCL_RS_U610_BOOTER_HDR_BYTES as usize).checked_add(image_bytes as usize) else {
        return GCL_RS_U610_ERR_ERANGE;
    };
    unsafe {
        *out_sig_off = off;
    }
    GCL_RS_U610_OK
}

/// # Safety
/// `out_dst_off` and `out_src_off` must be valid writable pointers when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_u610_fwsec_v3_sig_copy(
    data_off: u32,
    pkc_off: u32,
    image_size: u32,
    sig_off: u32,
    sig_at: u32,
    rom_len: usize,
    out_dst_off: *mut usize,
    out_src_off: *mut usize,
) -> u32 {
    if out_dst_off.is_null() || out_src_off.is_null() {
        return GCL_RS_U610_ERR_EINVAL;
    }
    let sig_len = GCL_RS_U610_FWSEC_V3_SIG_BYTES as usize;
    let Some(dst_off) = (data_off as usize).checked_add(pkc_off as usize) else {
        return GCL_RS_U610_ERR_ERANGE;
    };
    let Some(dst_end) = dst_off.checked_add(sig_len) else {
        return GCL_RS_U610_ERR_ERANGE;
    };
    if dst_end > image_size as usize {
        return GCL_RS_U610_ERR_ERANGE;
    }
    let Some(src_off) = (sig_off as usize).checked_add(sig_at as usize) else {
        return GCL_RS_U610_ERR_ERANGE;
    };
    let Some(src_end) = src_off.checked_add(sig_len) else {
        return GCL_RS_U610_ERR_ERANGE;
    };
    if src_end > rom_len {
        return GCL_RS_U610_ERR_ERANGE;
    }
    unsafe {
        *out_dst_off = dst_off;
        *out_src_off = src_off;
    }
    GCL_RS_U610_OK
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_u610_check_boot_entry(
    state: u32,
    master: u32,
    firmware_started: u32,
) -> u32 {
    if (state != STATE_PUBLISHED && state != STATE_ACTIVE) || master == 0 || firmware_started == 0 {
        GCL_RS_U610_ERR_EINVAL
    } else {
        GCL_RS_U610_OK
    }
}

/* ===================== GFW, FRTS, Selector & Step Validators ===================== */

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_u610_post_flr_gfw_should_read_boot(plm: u32) -> u32 {
    u32::from(!is_inaccessible(plm) && (plm & GCL_RS_U610_GFW_PLM_LEVEL0) != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_u610_post_flr_gfw_any_inaccessible(
    plm: u32,
    boot: u32,
    cpuctl: u32,
) -> u32 {
    u32::from(is_inaccessible(plm) || is_inaccessible(boot) || is_inaccessible(cpuctl))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_u610_check_frts_restored(
    lo: u32,
    hi: u32,
    expected_lo: u32,
    expected_hi: u32,
) -> u32 {
    if lo == expected_lo && hi == expected_hi {
        GCL_RS_U610_OK
    } else {
        GCL_RS_U610_ERR_EIO
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_u610_eval_selector_pre(value: u32) -> u32 {
    if is_inaccessible(value) {
        GCL_RS_U610_ERR_ENODEV
    } else {
        GCL_RS_U610_OK
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_u610_eval_selector_post(value: u32, unlock: u32) -> u32 {
    if value == u32::MAX {
        return GCL_RS_U610_ERR_ENODEV;
    }
    if value == unlock {
        GCL_RS_U610_OK
    } else {
        GCL_RS_U610_ERR_EIO
    }
}

/// # Safety
/// `out_need_frts_restore` must be a valid writable pointer when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_u610_priv_attempt_plan(
    write_index: usize,
    attempt: u32,
    invocation_halted: u32,
    out_need_frts_restore: *mut u32,
) -> u32 {
    if out_need_frts_restore.is_null() {
        return GCL_RS_U610_ERR_EINVAL;
    }
    let has_prior = write_index != 0 || attempt > 1;
    if has_prior && invocation_halted == 0 {
        unsafe {
            *out_need_frts_restore = 0;
        }
        return GCL_RS_U610_ERR_EBUSY;
    }
    unsafe {
        *out_need_frts_restore = u32::from(has_prior);
    }
    GCL_RS_U610_OK
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_u610_check_entry_assets(
    has_recipe: u32,
    has_family: u32,
    has_assets: u32,
    assets_prepared: u32,
    assets_error: i32,
    has_booter: u32,
    has_booter_fw: u32,
    has_payload: u32,
    payload_ok: u32,
    needs_loader: u32,
    has_loader: u32,
) -> u32 {
    if has_recipe == 0 || has_family == 0 {
        return GCL_RS_U610_ERR_ENODEV;
    }
    let missing_or_bad = has_assets == 0
        || assets_prepared == 0
        || assets_error != 0
        || has_booter == 0
        || has_booter_fw == 0
        || has_payload == 0
        || payload_ok == 0
        || (needs_loader != 0 && has_loader == 0);
    if !missing_or_bad {
        return GCL_RS_U610_OK;
    }
    if has_assets != 0 && assets_prepared != 0 && assets_error != 0 {
        GCL_RS_U610_USE_ASSETS_ERR
    } else {
        GCL_RS_U610_ERR_EINVAL
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_u610_wpr2_hi_active(wpr_hi: u32) -> u32 {
    u32::from((wpr_hi >> 4) != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_u610_prom_sig_u16(b0: u8, b1: u8) -> u32 {
    (b0 as u32) | ((b1 as u32) << 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_bounds_and_window_checks() {
        assert_eq!(gcl_rs_u610_bar_bounds_ok(0x0100_0000, 0, 4), 1);
        assert_eq!(gcl_rs_u610_bar_bounds_ok(0x0100_0000, 0x00ff_fffc, 4), 1);
        assert_eq!(gcl_rs_u610_bar_bounds_ok(0x0100_0000, 0x00ff_fffd, 4), 0);
        assert_eq!(gcl_rs_u610_bar_bounds_ok(0x0100_0000, 0x0100_0000, 4), 0);
        assert_eq!(gcl_rs_u610_bar_bounds_ok(0x0100_0000, 0, 0), 0);

        assert_eq!(gcl_rs_u610_check_bar0_window(0x0084_2000), GCL_RS_U610_OK);
        assert_eq!(
            gcl_rs_u610_check_bar0_window(0x0084_1fff),
            GCL_RS_U610_ERR_EINVAL
        );
    }

    #[test]
    fn boot_state_offset_table_matches_registers_h() {
        let mut offs = [0u32; GCL_RS_U610_BOOT_STATE_REG_COUNT];
        assert_eq!(
            unsafe { gcl_rs_u610_boot_state_offsets(core::ptr::null_mut(), 10) },
            0
        );
        assert_eq!(
            unsafe { gcl_rs_u610_boot_state_offsets(offs.as_mut_ptr(), 9) },
            0
        );
        assert_eq!(
            unsafe { gcl_rs_u610_boot_state_offsets(offs.as_mut_ptr(), 10) },
            10
        );
        assert_eq!(offs[0], 0x0084_0100); // SEC2 CPUCTL
        assert_eq!(offs[1], 0x0084_03c0); // SEC2 ENGINE
        assert_eq!(offs[2], 0x0084_03c4); // SEC2 RESET_PLM
        assert_eq!(offs[3], 0x0084_0040); // SEC2 MAILBOX0
        assert_eq!(offs[4], 0x0084_0044); // SEC2 MAILBOX1
        assert_eq!(offs[5], 0x0000_1438); // ACR_SCRATCH (SW_SCRATCH 14)
        assert_eq!(offs[6], 0x0084_0244); // SEC2 CSBERRSTAT
        assert_eq!(offs[7], 0x0084_005c); // SEC2 FHSTATE
        assert_eq!(offs[8], 0x001f_a824); // WPR2_ADDR_LO
        assert_eq!(offs[9], 0x001f_a828); // WPR2_ADDR_HI
    }

    #[test]
    fn fuse_reg_offset_and_prom_map_len() {
        let mut reg = 0u32;
        assert_eq!(
            unsafe { gcl_rs_u610_fuse_reg_offset(0, 3, &mut reg) },
            GCL_RS_U610_OK
        );
        assert_eq!(reg, GCL_RS_U610_FUSE_SEC2_UCODE1 + 8);

        assert_eq!(
            unsafe { gcl_rs_u610_fuse_reg_offset(1, 1, &mut reg) },
            GCL_RS_U610_OK
        );
        assert_eq!(reg, GCL_RS_U610_FUSE_GSP_UCODE1);

        assert_eq!(
            unsafe { gcl_rs_u610_fuse_reg_offset(1, 0, &mut reg) },
            GCL_RS_U610_ERR_EIO
        );
        assert_eq!(
            unsafe { gcl_rs_u610_fuse_reg_offset(0, 99, &mut reg) },
            GCL_RS_U610_ERR_EIO
        );

        let mut mapped = 0usize;
        assert_eq!(
            unsafe { gcl_rs_u610_prom_map_len(0x0030_0019, &mut mapped) },
            GCL_RS_U610_ERR_ENODEV
        );
        assert_eq!(
            unsafe { gcl_rs_u610_prom_map_len(0x0030_001a, &mut mapped) },
            GCL_RS_U610_OK
        );
        assert_eq!(mapped, 0x1a);
        assert_eq!(
            unsafe { gcl_rs_u610_prom_map_len(0x0100_0000, &mut mapped) },
            GCL_RS_U610_OK
        );
        assert_eq!(mapped, 1024 * 1024);
    }

    #[test]
    fn priv_addr_validation_and_pci_cmd_bme() {
        let addrs = [0x0082_3804u32, 0x001f_a7cc, 0x009a_0148];
        assert_eq!(
            unsafe { gcl_rs_u610_validate_priv_addrs(addrs.as_ptr(), addrs.len(), 0x0100_0000) },
            GCL_RS_U610_OK
        );
        assert_eq!(
            unsafe { gcl_rs_u610_validate_priv_addrs(addrs.as_ptr(), addrs.len(), 0x009a_014b) },
            GCL_RS_U610_ERR_ERANGE
        );
        assert_eq!(
            unsafe { gcl_rs_u610_validate_priv_addrs(core::ptr::null(), 0, 0) },
            GCL_RS_U610_OK
        );

        let (mut new_cmd, mut orig_cmd, mut need_clear) = (0u16, 0u16, 0u32);
        // Cold boot with firmware BME set: cleared and original_cmd updated
        assert_eq!(
            unsafe {
                gcl_rs_u610_eval_claim_bme(0x0006, 0, &mut new_cmd, &mut orig_cmd, &mut need_clear)
            },
            GCL_RS_U610_OK
        );
        assert_eq!((new_cmd, orig_cmd, need_clear), (0x0002, 0x0002, 1));

        // Resume with driver BME set: cleared for claim, original_cmd preserved
        assert_eq!(
            unsafe {
                gcl_rs_u610_eval_claim_bme(0x0006, 1, &mut new_cmd, &mut orig_cmd, &mut need_clear)
            },
            GCL_RS_U610_OK
        );
        assert_eq!((new_cmd, orig_cmd, need_clear), (0x0002, 0x0006, 1));

        // Invalid 0xffff
        assert_eq!(
            unsafe {
                gcl_rs_u610_eval_claim_bme(0xffff, 0, &mut new_cmd, &mut orig_cmd, &mut need_clear)
            },
            GCL_RS_U610_ERR_ENODEV
        );

        assert_eq!(gcl_rs_u610_check_bme_cleared(0x0002), GCL_RS_U610_OK);
        assert_eq!(gcl_rs_u610_check_bme_cleared(0x0006), GCL_RS_U610_ERR_EBUSY);
        assert_eq!(gcl_rs_u610_check_bme_enabled(0x0006), GCL_RS_U610_OK);
        assert_eq!(gcl_rs_u610_check_bme_enabled(0x0002), GCL_RS_U610_ERR_EIO);
        assert_eq!(gcl_rs_u610_check_suspended_cmd(0x0002), GCL_RS_U610_OK);
        assert_eq!(gcl_rs_u610_check_suspended_cmd(0x0000), GCL_RS_U610_ERR_ENODEV);
        assert_eq!(gcl_rs_u610_verify_cmd_restored(0x0106, 0x0006), GCL_RS_U610_OK);
        assert_eq!(gcl_rs_u610_verify_cmd_restored(0x0002, 0x0006), GCL_RS_U610_ERR_EIO);
    }

    #[test]
    fn radix_booter_and_fwsec_v3_planners() {
        let mut total = 0u32;
        assert_eq!(
            unsafe { gcl_rs_u610_radix_total_pages(10, 4096, &mut total) },
            GCL_RS_U610_OK
        );
        assert_eq!(total, 4106);
        assert_eq!(
            unsafe { gcl_rs_u610_radix_total_pages(0, 0, &mut total) },
            GCL_RS_U610_ERR_ERANGE
        );
        assert_eq!(
            unsafe { gcl_rs_u610_radix_total_pages(u64::MAX, 1, &mut total) },
            GCL_RS_U610_ERR_ERANGE
        );

        let mut sig_off = 0usize;
        assert_eq!(
            unsafe { gcl_rs_u610_booter_sig_offset(60416, &mut sig_off) },
            GCL_RS_U610_OK
        );
        assert_eq!(sig_off, 60488);

        let (mut dst, mut src) = (0usize, 0usize);
        assert_eq!(
            unsafe {
                gcl_rs_u610_fwsec_v3_sig_copy(
                    0x4000, 0x100, 0x8000, 0x1000, 384, 0x2000, &mut dst, &mut src,
                )
            },
            GCL_RS_U610_OK
        );
        assert_eq!((dst, src), (0x4100, 0x1180));
        // Out of bounds dst
        assert_eq!(
            unsafe {
                gcl_rs_u610_fwsec_v3_sig_copy(
                    0x7f00, 0x100, 0x8000, 0x1000, 0, 0x2000, &mut dst, &mut src,
                )
            },
            GCL_RS_U610_ERR_ERANGE
        );
        // Out of bounds src
        assert_eq!(
            unsafe {
                gcl_rs_u610_fwsec_v3_sig_copy(
                    0x4000, 0x100, 0x8000, 0x1f00, 0, 0x2000, &mut dst, &mut src,
                )
            },
            GCL_RS_U610_ERR_ERANGE
        );
    }

    #[test]
    fn gfw_frts_selector_priv_attempt_and_entry_assets() {
        assert_eq!(gcl_rs_u610_check_boot_entry(STATE_PUBLISHED, 1, 1), GCL_RS_U610_OK);
        assert_eq!(gcl_rs_u610_check_boot_entry(STATE_ACTIVE, 1, 1), GCL_RS_U610_OK);
        assert_eq!(gcl_rs_u610_check_boot_entry(0, 1, 1), GCL_RS_U610_ERR_EINVAL);
        assert_eq!(gcl_rs_u610_check_boot_entry(STATE_ACTIVE, 0, 1), GCL_RS_U610_ERR_EINVAL);

        assert_eq!(gcl_rs_u610_post_flr_gfw_should_read_boot(0x0000_0001), 1);
        assert_eq!(gcl_rs_u610_post_flr_gfw_should_read_boot(0x0000_0000), 0);
        assert_eq!(gcl_rs_u610_post_flr_gfw_should_read_boot(0xbadf_5621), 0);
        assert_eq!(gcl_rs_u610_post_flr_gfw_should_read_boot(u32::MAX), 0);

        assert_eq!(gcl_rs_u610_post_flr_gfw_any_inaccessible(1, 0xff, 0x10), 0);
        assert_eq!(gcl_rs_u610_post_flr_gfw_any_inaccessible(0xbadf_0001, 0xff, 0x10), 1);
        assert_eq!(gcl_rs_u610_post_flr_gfw_any_inaccessible(1, u32::MAX, 0x10), 1);

        assert_eq!(gcl_rs_u610_check_frts_restored(0x1230, 0x4560, 0x1230, 0x4560), GCL_RS_U610_OK);
        assert_eq!(gcl_rs_u610_check_frts_restored(0x1230, 0x4561, 0x1230, 0x4560), GCL_RS_U610_ERR_EIO);

        assert_eq!(gcl_rs_u610_eval_selector_pre(0x1111_1111), GCL_RS_U610_OK);
        assert_eq!(gcl_rs_u610_eval_selector_pre(0xbadf_1234), GCL_RS_U610_ERR_ENODEV);
        assert_eq!(gcl_rs_u610_eval_selector_post(0x8888_8888, 0x8888_8888), GCL_RS_U610_OK);
        assert_eq!(gcl_rs_u610_eval_selector_post(u32::MAX, 0x8888_8888), GCL_RS_U610_ERR_ENODEV);
        assert_eq!(gcl_rs_u610_eval_selector_post(0x1111_1111, 0x8888_8888), GCL_RS_U610_ERR_EIO);

        let mut need_restore = 99u32;
        assert_eq!(
            unsafe { gcl_rs_u610_priv_attempt_plan(0, 1, 0, &mut need_restore) },
            GCL_RS_U610_OK
        );
        assert_eq!(need_restore, 0);
        assert_eq!(
            unsafe { gcl_rs_u610_priv_attempt_plan(0, 2, 0, &mut need_restore) },
            GCL_RS_U610_ERR_EBUSY
        );
        assert_eq!(
            unsafe { gcl_rs_u610_priv_attempt_plan(2, 1, 1, &mut need_restore) },
            GCL_RS_U610_OK
        );
        assert_eq!(need_restore, 1);

        assert_eq!(gcl_rs_u610_check_entry_assets(0, 1, 1, 1, 0, 1, 1, 1, 1, 0, 0), GCL_RS_U610_ERR_ENODEV);
        assert_eq!(gcl_rs_u610_check_entry_assets(1, 1, 1, 1, 0, 1, 1, 1, 1, 0, 0), GCL_RS_U610_OK);
        assert_eq!(gcl_rs_u610_check_entry_assets(1, 1, 1, 1, -2, 1, 1, 1, 1, 0, 0), GCL_RS_U610_USE_ASSETS_ERR);
        assert_eq!(gcl_rs_u610_check_entry_assets(1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 0), GCL_RS_U610_ERR_EINVAL);

        assert_eq!(gcl_rs_u610_wpr2_hi_active(0x0000_000f), 0);
        assert_eq!(gcl_rs_u610_wpr2_hi_active(0x0000_0010), 1);
        assert_eq!(gcl_rs_u610_prom_sig_u16(0x55, 0xaa), 0xaa55);
    }
}
