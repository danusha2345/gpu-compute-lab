// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `no_std` GPU unlock transaction state machine, register/status
//! decoders, layout input decoders (Turing / Ampere / Ada), FWSEC-FRTS & WPR2
//! evaluators, SEC2 Booter completion evaluator, write-batch packer, and
//! pre/post-FLR verification logic.
//!
//! Shared between the Windows KMDF driver (`win/gcl_kmdf/gpu_unlock/unlock_610.c`,
//! linked via `gcl_policy.obj`) and host `cargo test --test pci_policy`.

use core::slice;

use super::vbios_610::GclRsLayoutIn;

/* Hardware constants mirrored from win/gcl_kmdf/gpu_unlock/registers.h & gfw_eval.h */
pub const GCL_RS_UFSM_WPR2_ALIGN: u64 = 0x0002_0000;
pub const GCL_RS_UFSM_WPR_META_SIZE: usize = 256;
pub const GCL_RS_UFSM_WPR_META_SIG_DMA_OFF: usize = 72;
pub const GCL_RS_UFSM_WPR_META_SIG_SIZE_OFF: usize = 80;
pub const GCL_RS_UFSM_RADIX_PAGE: u64 = 4096;
pub const GCL_RS_UFSM_RADIX_ENTRIES_PER_PAGE: u64 = 4096 / 8;
pub const GCL_RS_UFSM_MIN_FB_BYTES: u64 = 256u64 << 20;
pub const GCL_RS_UFSM_FRTS_SIZE: u64 = 1u64 << 20;
pub const GCL_RS_UFSM_NONWPR_SIZE: u64 = 1u64 << 20;
pub const GCL_RS_UFSM_HEAP_REQUEST: u64 = 88u64 << 20;
pub const GCL_RS_UFSM_SS0_UNLOCK: u32 = 0x8888_8888;
pub const GCL_RS_UFSM_SS1_UNLOCK: u32 = 0x0000_0008;
pub const GCL_RS_UFSM_GFW_CPUCTL_HALTED: u32 = 0x0000_0010;
pub const GCL_RS_UFSM_PCI_CMD_MEMORY: u16 = 0x0002;
pub const GCL_RS_UFSM_PCI_CMD_MASTER: u16 = 0x0004;
pub const GCL_RS_UFSM_PCI_PM_STATE_MASK: u16 = 0x0003;
pub const GCL_RS_UFSM_PCI_EXP_DEVCAP_FLR: u32 = 0x1000_0000;
pub const GCL_RS_UFSM_PCI_EXP_DEVSTA_TRPND: u32 = 0x0020;
pub const GCL_RS_UFSM_FWSEC_V3_ENGINE_MASK: u32 = 0x0400;
pub const GCL_RS_UFSM_MAX_WRITES: usize = 8;

/* Uniform return codes mapped to errno in C */
pub const GCL_RS_UFSM_OK: u32 = 0;
pub const GCL_RS_UFSM_ERR_EINVAL: u32 = 1;
pub const GCL_RS_UFSM_ERR_ENODEV: u32 = 2;
pub const GCL_RS_UFSM_ERR_EIO: u32 = 3;
pub const GCL_RS_UFSM_ERR_EBUSY: u32 = 4;
pub const GCL_RS_UFSM_ERR_EALREADY: u32 = 5;
pub const GCL_RS_UFSM_ERR_ERANGE: u32 = 6;
pub const GCL_RS_UFSM_ERR_EOPNOTSUPP: u32 = 7;
pub const GCL_RS_UFSM_ERR_EPROTO: u32 = 8;

/* Lifecycle states matching enum gu_lifecycle */
pub const GCL_RS_UFSM_STATE_ALLOCATED: u32 = 0;
pub const GCL_RS_UFSM_STATE_PUBLISHED: u32 = 1;
pub const GCL_RS_UFSM_STATE_ACTIVE: u32 = 2;
pub const GCL_RS_UFSM_STATE_STOCK: u32 = 3;
pub const GCL_RS_UFSM_STATE_QUIESCED: u32 = 4;

/* Payload completion modes matching enum gu_payload_completion */
pub const GCL_RS_UFSM_COMPLETION_HALT_RESET_PLM: u32 = 0;
pub const GCL_RS_UFSM_COMPLETION_ECHO: u32 = 1;
pub const GCL_RS_UFSM_COMPLETION_MARKER: u32 = 2;
pub const GCL_RS_UFSM_COMPLETION_ZERO: u32 = 3;

/* Privileged write readback outcomes */
pub const GCL_RS_UFSM_RB_MATCH: u32 = 0;
pub const GCL_RS_UFSM_RB_OPTIONAL_MISMATCH: u32 = 1;
pub const GCL_RS_UFSM_RB_MISMATCH: u32 = 2;
pub const GCL_RS_UFSM_RB_INACCESSIBLE: u32 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUfsmPlmFields {
    pub rd: u32,
    pub wr: u32,
    pub src: u32,
    pub rv: u32,
    pub wv: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUfsmLayoutDecoded {
    pub layout_in: GclRsLayoutIn,
    pub mmu_hi: u64,
    pub mmu_top: u64,
    pub top_lock: u32,
    pub _pad0: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUfsmFwsecResult {
    pub frts_lo: u32,
    pub frts_hi: u32,
    pub frts_end: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUfsmBootEvalIn {
    pub identity: u32,
    pub expected_identity: u32,
    pub ctl: u32,
    pub engine: u32,
    pub reset_plm: u32,
    pub mailbox0: u32,
    pub mailbox1: u32,
    pub completion_mode: u32,
    pub marker: u32,
    pub reset_asserted: u32,
    pub reset_released: u32,
    pub reloaded: u32,
    pub started: u32,
    pub _pad0: u32,
    pub meta_dma: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUfsmBootEvalOut {
    pub invocation_halted: u32,
    pub fresh: u32,
    pub cleanup_complete: u32,
    pub _pad0: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUfsmQuiesceIn {
    pub devsta_ok: u32,
    pub devsta: u32,
    pub cpuctl: u32,
    pub wpr_lo: u32,
    pub wpr_hi: u32,
    pub ss0: u32,
    pub ss1: u32,
    pub plm: u32,
}

#[inline]
fn is_badf_u32(value: u32) -> bool {
    (value & 0xffff_0000) == 0xbadf_0000
}

#[inline]
fn is_inaccessible_u32(value: u32) -> bool {
    value == u32::MAX || is_badf_u32(value)
}

#[inline]
fn decode_vga_base(usable_fb: u64, vga_reg: u32) -> Option<u64> {
    if usable_fb < GCL_RS_UFSM_MIN_FB_BYTES {
        return None;
    }
    let mut vga_base = usable_fb - (1u64 << 20);
    if (vga_reg & (1u32 << 3)) != 0 {
        vga_base = ((vga_reg >> 8) as u64) << 16;
        if vga_base < usable_fb - (1u64 << 20) {
            vga_base = usable_fb - 0x20000;
        }
    }
    if vga_base >= usable_fb {
        return None;
    }
    Some(vga_base)
}

/* ===================== Register & Address Decoders ===================== */

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_inaccessible(value: u32) -> u32 {
    u32::from(is_inaccessible_u32(value))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_is_badf(value: u32) -> u32 {
    u32::from(is_badf_u32(value))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_pci_identity(vendor: u16, device: u16) -> u32 {
    ((device as u32) << 16) | (vendor as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_booter_image_bytes(os_data_off: u32, os_data_size: u32) -> u32 {
    os_data_off.checked_add(os_data_size).unwrap_or(0)
}

/// # Safety
/// `out_start` and `out_end` must be valid writable pointers when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ufsm_wpr2_decode(
    wpr_lo: u32,
    wpr_hi: u32,
    out_start: *mut u64,
    out_end: *mut u64,
) -> u32 {
    if out_start.is_null() || out_end.is_null() {
        return GCL_RS_UFSM_ERR_EINVAL;
    }
    let start = ((wpr_lo >> 4) as u64) << 12;
    let end = (((wpr_hi >> 4) as u64) << 12).saturating_add(GCL_RS_UFSM_WPR2_ALIGN);
    unsafe {
        *out_start = start;
        *out_end = end;
    }
    GCL_RS_UFSM_OK
}

/// # Safety
/// `out` must be a valid writable pointer when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ufsm_decode_plm(plm: u32, out: *mut GclRsUfsmPlmFields) -> u32 {
    if out.is_null() {
        return GCL_RS_UFSM_ERR_EINVAL;
    }
    unsafe {
        *out = GclRsUfsmPlmFields {
            rd: plm & 0xf,
            wr: (plm >> 4) & 0xf,
            src: plm >> 12,
            rv: (plm >> 8) & 1,
            wv: (plm >> 9) & 1,
        };
    }
    GCL_RS_UFSM_OK
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_check_chip_id(pmc_boot_0: u32, expected_chip: u32) -> u32 {
    if is_inaccessible_u32(pmc_boot_0) || ((pmc_boot_0 >> 20) & 0x1ff) != expected_chip {
        return GCL_RS_UFSM_ERR_ENODEV;
    }
    GCL_RS_UFSM_OK
}

/* ===================== Lifecycle FSM & WPR Meta Patching ===================== */

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_should_retain_dma(firmware_started: u32, state: u32) -> u32 {
    u32::from(firmware_started != 0 && state != GCL_RS_UFSM_STATE_QUIESCED)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_needs_stock_restore(err: i32, state: u32) -> u32 {
    u32::from(
        err != 0
            && (state == GCL_RS_UFSM_STATE_PUBLISHED || state == GCL_RS_UFSM_STATE_ACTIVE),
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_can_publish(
    state: u32,
    meta_dma: u64,
    sig_dma: u64,
    stock_dma: u64,
    pages_allocated: u32,
) -> u32 {
    if state != GCL_RS_UFSM_STATE_ALLOCATED
        || pages_allocated == 0
        || ((sig_dma | stock_dma | meta_dma) & 255) != 0
    {
        return GCL_RS_UFSM_ERR_EINVAL;
    }
    GCL_RS_UFSM_OK
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_can_restore_stock(state: u32) -> u32 {
    if state == GCL_RS_UFSM_STATE_PUBLISHED || state == GCL_RS_UFSM_STATE_ACTIVE {
        GCL_RS_UFSM_OK
    } else {
        GCL_RS_UFSM_ERR_EINVAL
    }
}

/// # Safety
/// `meta` must point to at least `meta_len` writable bytes when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ufsm_wpr_meta_patch_sig(
    meta: *mut u8,
    meta_len: usize,
    sig_dma: u64,
    sig_size: u64,
) -> u32 {
    if meta.is_null() || meta_len < GCL_RS_UFSM_WPR_META_SIZE {
        return GCL_RS_UFSM_ERR_EINVAL;
    }
    let buf = unsafe { slice::from_raw_parts_mut(meta, meta_len) };
    buf[GCL_RS_UFSM_WPR_META_SIG_DMA_OFF..GCL_RS_UFSM_WPR_META_SIG_DMA_OFF + 8]
        .copy_from_slice(&sig_dma.to_le_bytes());
    buf[GCL_RS_UFSM_WPR_META_SIG_SIZE_OFF..GCL_RS_UFSM_WPR_META_SIG_SIZE_OFF + 8]
        .copy_from_slice(&sig_size.to_le_bytes());
    GCL_RS_UFSM_OK
}

/* ===================== Layout Input Decoders (Turing & Ampere/Ada) ===================== */

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_turing_fb_range_ready(range: u32) -> u32 {
    u32::from(!is_inaccessible_u32(range) && ((range >> 4) & 0x3f) != 0)
}

/// # Safety
/// `out` must be a valid writable pointer when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ufsm_decode_turing_layout(
    range: u32,
    vga_reg: u32,
    boot_size: u64,
    image_size: u64,
    out: *mut GclRsUfsmLayoutDecoded,
) -> u32 {
    if out.is_null() {
        return GCL_RS_UFSM_ERR_EINVAL;
    }
    let mag = ((range >> 4) & 0x3f) as u64;
    let scale = (range & 0xf) as u32;
    let mut fb_bytes = mag << (scale + 20);
    if (range & (1u32 << 30)) != 0 {
        fb_bytes = (fb_bytes / 16) * 15;
    }
    let Some(vga_base) = decode_vga_base(fb_bytes, vga_reg) else {
        return GCL_RS_UFSM_ERR_ERANGE;
    };
    unsafe {
        *out = GclRsUfsmLayoutDecoded {
            layout_in: GclRsLayoutIn {
                usable_fb: fb_bytes,
                vga_base,
                mmu_lock_valid: 0,
                _pad0: 0,
                mmu_lock_low: 0,
                frts_size: GCL_RS_UFSM_FRTS_SIZE,
                boot_size,
                image_size,
                nonwpr_size: GCL_RS_UFSM_NONWPR_SIZE,
                heap_request: GCL_RS_UFSM_HEAP_REQUEST,
            },
            mmu_hi: 0,
            mmu_top: 0,
            top_lock: 0,
            _pad0: 0,
        };
    }
    GCL_RS_UFSM_OK
}

/// # Safety
/// `out` must be a valid writable pointer when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ufsm_decode_ampere_layout(
    mb: u32,
    vga: u32,
    plm: u32,
    lo: u32,
    hi: u32,
    boot_size: u64,
    image_size: u64,
    out: *mut GclRsUfsmLayoutDecoded,
) -> u32 {
    if out.is_null() {
        return GCL_RS_UFSM_ERR_EINVAL;
    }
    if mb == 0
        || mb == u32::MAX
        || vga == u32::MAX
        || plm == u32::MAX
        || (plm & 1) == 0
        || lo == u32::MAX
        || hi == u32::MAX
    {
        return GCL_RS_UFSM_ERR_ENODEV;
    }
    let usable_fb = (mb as u64) << 20;
    let Some(vga_base) = decode_vga_base(usable_fb, vga) else {
        return GCL_RS_UFSM_ERR_ERANGE;
    };
    let mmu_lock_low = ((lo >> 4) as u64) << 12;
    let mmu_hi = ((hi >> 4) as u64) << 12;
    let mmu_top = if mmu_hi > u64::MAX - 0xffff {
        u64::MAX
    } else {
        (mmu_hi + 0xffff) & !0xffff
    };
    let top_lock = mmu_hi >= mmu_lock_low && (mmu_top >> 20) == (usable_fb >> 20);
    unsafe {
        *out = GclRsUfsmLayoutDecoded {
            layout_in: GclRsLayoutIn {
                usable_fb,
                vga_base,
                mmu_lock_valid: u32::from(top_lock),
                _pad0: 0,
                mmu_lock_low,
                frts_size: GCL_RS_UFSM_FRTS_SIZE,
                boot_size,
                image_size,
                nonwpr_size: GCL_RS_UFSM_NONWPR_SIZE,
                heap_request: GCL_RS_UFSM_HEAP_REQUEST,
            },
            mmu_hi,
            mmu_top,
            top_lock: u32::from(top_lock),
            _pad0: 0,
        };
    }
    GCL_RS_UFSM_OK
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_check_scrub_floor(
    turing_layout: u32,
    usable_fb: u64,
    nonwpr_start: u64,
) -> u32 {
    if turing_layout != 0 {
        return GCL_RS_UFSM_OK;
    }
    let Some(floor) = usable_fb.checked_sub(GCL_RS_UFSM_MIN_FB_BYTES) else {
        return GCL_RS_UFSM_ERR_ERANGE;
    };
    if nonwpr_start < floor {
        return GCL_RS_UFSM_ERR_ERANGE;
    }
    GCL_RS_UFSM_OK
}

/* ===================== Radix Tree Slicing Helpers ===================== */

/// # Safety
/// `out_offset` and `out_len` must be valid writable pointers when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ufsm_radix_leaf_slice(
    table_pages: u64,
    page_index: u32,
    image_size: u64,
    out_offset: *mut u64,
    out_len: *mut usize,
) -> u32 {
    if out_offset.is_null() || out_len.is_null() {
        return GCL_RS_UFSM_ERR_EINVAL;
    }
    let idx = page_index as u64;
    if idx < table_pages {
        unsafe {
            *out_offset = 0;
            *out_len = 0;
        }
        return GCL_RS_UFSM_OK;
    }
    let Some(offset) = (idx - table_pages).checked_mul(GCL_RS_UFSM_RADIX_PAGE) else {
        return GCL_RS_UFSM_ERR_ERANGE;
    };
    if offset >= image_size {
        return GCL_RS_UFSM_ERR_ERANGE;
    }
    let rem = image_size - offset;
    let copy_len = if rem < GCL_RS_UFSM_RADIX_PAGE {
        rem as usize
    } else {
        GCL_RS_UFSM_RADIX_PAGE as usize
    };
    unsafe {
        *out_offset = offset;
        *out_len = copy_len;
    }
    GCL_RS_UFSM_OK
}

/// # Safety
/// `pages` must point to 4 readable `u64` entries; `out_child_start` and
/// `out_child_count` must be valid writable pointers when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ufsm_radix_child_slice(
    pages: *const u64,
    level: u32,
    node_index: u32,
    out_child_start: *mut u32,
    out_child_count: *mut u32,
) -> u32 {
    if pages.is_null() || out_child_start.is_null() || out_child_count.is_null() || level >= 3 {
        return GCL_RS_UFSM_ERR_EINVAL;
    }
    let p = unsafe { slice::from_raw_parts(pages, 4) };
    let lvl = level as usize;
    if (node_index as u64) >= p[lvl] {
        return GCL_RS_UFSM_ERR_ERANGE;
    }
    let Some(at) = (node_index as u64).checked_mul(GCL_RS_UFSM_RADIX_ENTRIES_PER_PAGE) else {
        return GCL_RS_UFSM_ERR_ERANGE;
    };
    if at >= p[lvl + 1] {
        return GCL_RS_UFSM_ERR_ERANGE;
    }
    let rem = p[lvl + 1] - at;
    let count = if rem < GCL_RS_UFSM_RADIX_ENTRIES_PER_PAGE {
        rem
    } else {
        GCL_RS_UFSM_RADIX_ENTRIES_PER_PAGE
    };
    if at > u32::MAX as u64 || count > u32::MAX as u64 {
        return GCL_RS_UFSM_ERR_ERANGE;
    }
    unsafe {
        *out_child_start = at as u32;
        *out_child_count = count as u32;
    }
    GCL_RS_UFSM_OK
}

/* ===================== Claim, GFW & Resume Entry Gates ===================== */

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_check_claim_power_flr(
    current_state_is_d0: u32,
    current_state_is_unknown: u32,
    pm_cap: u32,
    pmcsr_ok: u32,
    pmcsr: u16,
    no_flr_reset: u32,
    is_pcie: u32,
    devcap_ok: u32,
    devcap: u32,
) -> u32 {
    if current_state_is_d0 == 0 && (current_state_is_unknown == 0 || pm_cap == 0) {
        return GCL_RS_UFSM_ERR_EOPNOTSUPP;
    }
    if pm_cap != 0 && (pmcsr_ok == 0 || (pmcsr & GCL_RS_UFSM_PCI_PM_STATE_MASK) != 0) {
        return GCL_RS_UFSM_ERR_EOPNOTSUPP;
    }
    if no_flr_reset != 0
        || is_pcie == 0
        || devcap_ok == 0
        || (devcap & GCL_RS_UFSM_PCI_EXP_DEVCAP_FLR) == 0
    {
        return GCL_RS_UFSM_ERR_EOPNOTSUPP;
    }
    GCL_RS_UFSM_OK
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_eval_gfw_entry(
    plm: u32,
    ss0: u32,
    ss1: u32,
    wpr_hi: u32,
) -> u32 {
    if ss0 == u32::MAX || ss1 == u32::MAX || is_inaccessible_u32(wpr_hi) {
        return GCL_RS_UFSM_ERR_ENODEV;
    }
    if plm == u32::MAX {
        return GCL_RS_UFSM_ERR_EALREADY;
    }
    if (wpr_hi >> 4) != 0 {
        return GCL_RS_UFSM_ERR_EBUSY;
    }
    GCL_RS_UFSM_OK
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_eval_resume_entry(wpr_hi: u32, ss0: u32, ss1: u32) -> u32 {
    if !is_inaccessible_u32(wpr_hi) && (wpr_hi >> 4) != 0 {
        return GCL_RS_UFSM_ERR_EBUSY;
    }
    if ss0 == GCL_RS_UFSM_SS0_UNLOCK && ss1 == GCL_RS_UFSM_SS1_UNLOCK {
        return GCL_RS_UFSM_ERR_EALREADY;
    }
    GCL_RS_UFSM_OK
}

/* ===================== FWSEC-FRTS & WPR2 Booter Restore ===================== */

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_check_fwsec_compat(
    fw_version: u32,
    expected_version: u32,
    engine_mask: u32,
) -> u32 {
    if fw_version != expected_version
        || (fw_version == 3 && engine_mask != GCL_RS_UFSM_FWSEC_V3_ENGINE_MASK)
    {
        return GCL_RS_UFSM_ERR_EOPNOTSUPP;
    }
    GCL_RS_UFSM_OK
}

/// # Safety
/// `out` must be a valid writable pointer when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ufsm_eval_fwsec_result(
    scratch: u32,
    wpr_lo: u32,
    wpr_hi: u32,
    frts_offset: u64,
    frts_size: u64,
    wpr_end: u64,
    out: *mut GclRsUfsmFwsecResult,
) -> u32 {
    if out.is_null() {
        return GCL_RS_UFSM_ERR_EINVAL;
    }
    if (scratch >> 16) != 0 {
        return GCL_RS_UFSM_ERR_EIO;
    }
    if wpr_lo == u32::MAX || wpr_hi == u32::MAX {
        return GCL_RS_UFSM_ERR_EIO;
    }
    let hi_page = wpr_hi >> 4;
    let lo_page = wpr_lo >> 4;
    if hi_page == 0
        || hi_page < lo_page
        || ((hi_page as u64) << 12) >= wpr_end
        || lo_page != (frts_offset >> 12) as u32
    {
        return GCL_RS_UFSM_ERR_EIO;
    }
    let Some(frts_end) = frts_offset.checked_add(frts_size) else {
        return GCL_RS_UFSM_ERR_EINVAL;
    };
    if frts_end < GCL_RS_UFSM_WPR2_ALIGN || (frts_end & (GCL_RS_UFSM_WPR2_ALIGN - 1)) != 0 {
        return GCL_RS_UFSM_ERR_EINVAL;
    }
    let hi_pages = (frts_end - GCL_RS_UFSM_WPR2_ALIGN) >> 12;
    if hi_pages > 0x0fff_ffff {
        return GCL_RS_UFSM_ERR_ERANGE;
    }
    let booter_hi = (hi_pages << 4) as u32;
    unsafe {
        *out = GclRsUfsmFwsecResult {
            frts_lo: wpr_lo,
            frts_hi: booter_hi,
            frts_end,
        };
    }
    GCL_RS_UFSM_OK
}

/* ===================== SEC2 Booter Completion Evaluator ===================== */

/// # Safety
/// `input` and `out` must be valid pointers when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ufsm_eval_boot_completion(
    input: *const GclRsUfsmBootEvalIn,
    out: *mut GclRsUfsmBootEvalOut,
) -> u32 {
    if input.is_null() || out.is_null() {
        return GCL_RS_UFSM_ERR_EINVAL;
    }
    let i = unsafe { &*input };
    unsafe {
        *out = GclRsUfsmBootEvalOut::default();
    }
    if i.identity != i.expected_identity
        || is_inaccessible_u32(i.ctl)
        || is_inaccessible_u32(i.engine)
    {
        return GCL_RS_UFSM_ERR_ENODEV;
    }
    let invocation_halted = (i.ctl & GCL_RS_UFSM_GFW_CPUCTL_HALTED) != 0;
    let fresh = i.reset_asserted != 0
        && i.reset_released != 0
        && i.reloaded != 0
        && i.started != 0
        && invocation_halted;
    let mut cleanup_complete = fresh && (i.reset_plm & 0xff) == 0xff;
    if cleanup_complete {
        match i.completion_mode {
            GCL_RS_UFSM_COMPLETION_HALT_RESET_PLM => {}
            GCL_RS_UFSM_COMPLETION_ECHO => {
                let lo = i.meta_dma as u32;
                let hi = (i.meta_dma >> 32) as u32;
                cleanup_complete = i.mailbox0 == lo && i.mailbox1 == hi;
            }
            GCL_RS_UFSM_COMPLETION_MARKER => {
                cleanup_complete = i.mailbox0 == i.marker;
            }
            GCL_RS_UFSM_COMPLETION_ZERO => {
                cleanup_complete = i.mailbox0 == 0;
            }
            _ => {
                cleanup_complete = false;
            }
        }
    }
    unsafe {
        *out = GclRsUfsmBootEvalOut {
            invocation_halted: u32::from(invocation_halted),
            fresh: u32::from(fresh),
            cleanup_complete: u32::from(cleanup_complete),
            _pad0: 0,
        };
    }
    if cleanup_complete {
        GCL_RS_UFSM_OK
    } else {
        GCL_RS_UFSM_ERR_EIO
    }
}

/* ===================== Privileged Write Batch & Readback ===================== */

/// # Safety
/// `out_indices` must point to at least `per_launch` writable `usize` entries,
/// and `out_count` must be a valid writable pointer when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ufsm_pack_write_batch(
    total: usize,
    start_idx: usize,
    per_launch: usize,
    out_indices: *mut usize,
    out_count: *mut usize,
) -> u32 {
    if out_indices.is_null()
        || out_count.is_null()
        || per_launch == 0
        || per_launch > GCL_RS_UFSM_MAX_WRITES
        || start_idx >= total
    {
        return GCL_RS_UFSM_ERR_EINVAL;
    }
    let rem = total - start_idx;
    let count = if rem > per_launch { per_launch } else { rem };
    let indices = unsafe { slice::from_raw_parts_mut(out_indices, per_launch) };
    for j in 0..per_launch {
        let off = if j < count { j } else { count - 1 };
        indices[j] = start_idx + off;
    }
    unsafe {
        *out_count = count;
    }
    GCL_RS_UFSM_OK
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_check_prelaunch(
    state: u32,
    has_prior: u32,
    invocation_halted: u32,
    before: u32,
    engine: u32,
) -> u32 {
    if state != GCL_RS_UFSM_STATE_PUBLISHED && state != GCL_RS_UFSM_STATE_ACTIVE {
        return GCL_RS_UFSM_ERR_EPROTO;
    }
    if has_prior != 0 && invocation_halted == 0 {
        return GCL_RS_UFSM_ERR_EBUSY;
    }
    if is_badf_u32(before) || is_inaccessible_u32(engine) {
        return GCL_RS_UFSM_ERR_ENODEV;
    }
    GCL_RS_UFSM_OK
}

/// # Safety
/// `out_expected` may be null or a valid writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ufsm_eval_write_readback(
    value: u32,
    expect: u32,
    optional: u32,
    observed: u32,
    out_expected: *mut u32,
) -> u32 {
    let expected = if expect != 0 { expect } else { value };
    if !out_expected.is_null() {
        unsafe {
            *out_expected = expected;
        }
    }
    if is_badf_u32(observed) {
        return GCL_RS_UFSM_RB_INACCESSIBLE;
    }
    if observed == expected {
        return GCL_RS_UFSM_RB_MATCH;
    }
    if optional != 0 {
        GCL_RS_UFSM_RB_OPTIONAL_MISMATCH
    } else {
        GCL_RS_UFSM_RB_MISMATCH
    }
}

/* ===================== Pre-FLR & Post-FLR Verification ===================== */

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_check_pre_flr_selectors(state: u32, ss0: u32, ss1: u32) -> u32 {
    if state != GCL_RS_UFSM_STATE_STOCK {
        return GCL_RS_UFSM_ERR_EPROTO;
    }
    if ss0 == u32::MAX || ss1 == u32::MAX {
        return GCL_RS_UFSM_ERR_ENODEV;
    }
    if ss0 != GCL_RS_UFSM_SS0_UNLOCK || ss1 != GCL_RS_UFSM_SS1_UNLOCK {
        return GCL_RS_UFSM_ERR_EIO;
    }
    GCL_RS_UFSM_OK
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ufsm_check_pre_flr_bme_chip(cmd: u16, chip: u32) -> u32 {
    if cmd == u16::MAX || (cmd & GCL_RS_UFSM_PCI_CMD_MASTER) != 0 {
        return GCL_RS_UFSM_ERR_EIO;
    }
    if chip == 0 || is_inaccessible_u32(chip) {
        return GCL_RS_UFSM_ERR_ENODEV;
    }
    GCL_RS_UFSM_OK
}

/// # Safety
/// `saved_bars` and `live_bars` must point to 6 readable `u32`s; `out_bad_bar`
/// may be null or a valid writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ufsm_check_post_flr_pci(
    identity: u32,
    expected_identity: u32,
    cmd: u16,
    saved_bars: *const u32,
    live_bars: *const u32,
    out_bad_bar: *mut u32,
) -> u32 {
    if saved_bars.is_null() || live_bars.is_null() {
        return GCL_RS_UFSM_ERR_EINVAL;
    }
    if identity != expected_identity
        || cmd == u16::MAX
        || (cmd & GCL_RS_UFSM_PCI_CMD_MASTER) != 0
        || (cmd & GCL_RS_UFSM_PCI_CMD_MEMORY) == 0
    {
        return GCL_RS_UFSM_ERR_ENODEV;
    }
    let saved = unsafe { slice::from_raw_parts(saved_bars, 6) };
    let live = unsafe { slice::from_raw_parts(live_bars, 6) };
    for i in 0..6 {
        if live[i] != saved[i] {
            if !out_bad_bar.is_null() {
                unsafe {
                    *out_bad_bar = i as u32;
                }
            }
            return GCL_RS_UFSM_ERR_EIO;
        }
    }
    GCL_RS_UFSM_OK
}

/// # Safety
/// `input` and `out_quiesced` must be valid pointers when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ufsm_eval_post_flr_quiesce(
    input: *const GclRsUfsmQuiesceIn,
    out_quiesced: *mut u32,
) -> u32 {
    if input.is_null() || out_quiesced.is_null() {
        return GCL_RS_UFSM_ERR_EINVAL;
    }
    unsafe {
        *out_quiesced = 0;
    }
    let i = unsafe { &*input };
    if i.devsta_ok == 0
        || i.devsta == 0xffff
        || (i.devsta & GCL_RS_UFSM_PCI_EXP_DEVSTA_TRPND) != 0
    {
        return GCL_RS_UFSM_ERR_EBUSY;
    }
    if is_inaccessible_u32(i.cpuctl)
        || (i.cpuctl & GCL_RS_UFSM_GFW_CPUCTL_HALTED) == 0
        || is_inaccessible_u32(i.wpr_lo)
        || is_inaccessible_u32(i.wpr_hi)
        || is_inaccessible_u32(i.ss0)
        || is_inaccessible_u32(i.ss1)
        || is_badf_u32(i.plm)
    {
        return GCL_RS_UFSM_ERR_ENODEV;
    }
    if (i.wpr_hi >> 4) != 0 {
        return GCL_RS_UFSM_ERR_EBUSY;
    }
    unsafe {
        *out_quiesced = 1;
    }
    if i.ss0 != GCL_RS_UFSM_SS0_UNLOCK || i.ss1 != GCL_RS_UFSM_SS1_UNLOCK {
        return GCL_RS_UFSM_ERR_EIO;
    }
    GCL_RS_UFSM_OK
}

/* ===================== Unit Tests ===================== */

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_and_plm_decoders() {
        assert_eq!(gcl_rs_ufsm_inaccessible(0xffff_ffff), 1);
        assert_eq!(gcl_rs_ufsm_inaccessible(0xbadf_5620), 1);
        assert_eq!(gcl_rs_ufsm_inaccessible(0x0000_0000), 0);
        assert_eq!(gcl_rs_ufsm_is_badf(0xbadf_0001), 1);
        assert_eq!(gcl_rs_ufsm_is_badf(0xffff_ffff), 0);

        assert_eq!(gcl_rs_ufsm_pci_identity(0x10de, 0x2204), 0x2204_10de);
        assert_eq!(gcl_rs_ufsm_booter_image_bytes(0x1000, 0x2000), 0x3000);
        assert_eq!(gcl_rs_ufsm_booter_image_bytes(u32::MAX, 1), 0);

        assert_eq!(gcl_rs_ufsm_check_chip_id(0x1720_00a1, 0x172), GCL_RS_UFSM_OK);
        assert_eq!(gcl_rs_ufsm_check_chip_id(0x1720_00a1, 0x192), GCL_RS_UFSM_ERR_ENODEV);
        assert_eq!(gcl_rs_ufsm_check_chip_id(0xbadf_0000, 0x172), GCL_RS_UFSM_ERR_ENODEV);

        let mut start = 0u64;
        let mut end = 0u64;
        assert_eq!(
            unsafe { gcl_rs_ufsm_wpr2_decode(0x0001_0000, 0x0002_0000, &mut start, &mut end) },
            GCL_RS_UFSM_OK
        );
        assert_eq!(start, 0x0100_0000);
        assert_eq!(end, 0x0200_0000 + GCL_RS_UFSM_WPR2_ALIGN);

        let mut plm = GclRsUfsmPlmFields::default();
        assert_eq!(unsafe { gcl_rs_ufsm_decode_plm(0x0001_23ab, &mut plm) }, GCL_RS_UFSM_OK);
        assert_eq!(plm.rd, 0xb);
        assert_eq!(plm.wr, 0xa);
        assert_eq!(plm.rv, 1);
        assert_eq!(plm.wv, 1);
        assert_eq!(plm.src, 0x12);
    }

    #[test]
    fn turing_layout_decoder() {
        assert_eq!(gcl_rs_ufsm_turing_fb_range_ready(0xffff_ffff), 0);
        assert_eq!(gcl_rs_ufsm_turing_fb_range_ready(0xbadf_0010), 0);
        assert_eq!(gcl_rs_ufsm_turing_fb_range_ready(0x0000_0000), 0);
        assert_eq!(gcl_rs_ufsm_turing_fb_range_ready(0x0000_0089), 1);

        // 8 GiB Turing: mag=8 (0x80), scale=10 (0xa) => 8 << 30 = 8 GiB
        let range_8g = (8u32 << 4) | 10u32;
        let mut dec = GclRsUfsmLayoutDecoded::default();
        assert_eq!(
            unsafe { gcl_rs_ufsm_decode_turing_layout(range_8g, 0, 0x10000, 0x2000000, &mut dec) },
            GCL_RS_UFSM_OK
        );
        assert_eq!(dec.layout_in.usable_fb, 8u64 << 30);
        assert_eq!(dec.layout_in.vga_base, (8u64 << 30) - (1u64 << 20));
        assert_eq!(dec.layout_in.mmu_lock_valid, 0);
        assert_eq!(dec.layout_in.heap_request, 88u64 << 20);

        // Bit 30 set => 15/16ths of FB
        let range_15_16 = range_8g | (1u32 << 30);
        assert_eq!(
            unsafe { gcl_rs_ufsm_decode_turing_layout(range_15_16, 0, 0x10000, 0x2000000, &mut dec) },
            GCL_RS_UFSM_OK
        );
        assert_eq!(dec.layout_in.usable_fb, ((8u64 << 30) / 16) * 15);

        // Below 256 MiB rejected
        let range_small = (1u32 << 4) | 7u32; // 128 MiB
        assert_eq!(
            unsafe { gcl_rs_ufsm_decode_turing_layout(range_small, 0, 0x10000, 0x2000000, &mut dec) },
            GCL_RS_UFSM_ERR_ERANGE
        );
    }

    #[test]
    fn ampere_ada_layout_decoder_and_scrub_floor() {
        let mut dec = GclRsUfsmLayoutDecoded::default();
        // 24 GiB RTX 3090 (24576 MiB), valid top MMU lock at 24 GiB - 2 MiB .. 24 GiB - 4 KiB
        let fb_mb = 24576u32;
        let lo = (((24u64 << 30) - (2u64 << 20)) >> 12) as u32;
        let hi = (((24u64 << 30) - 0x1000) >> 12) as u32;
        assert_eq!(
            unsafe {
                gcl_rs_ufsm_decode_ampere_layout(
                    fb_mb,
                    0,
                    0x1,
                    lo << 4,
                    hi << 4,
                    0x10000,
                    0x3000000,
                    &mut dec,
                )
            },
            GCL_RS_UFSM_OK
        );
        assert_eq!(dec.layout_in.usable_fb, 24u64 << 30);
        assert_eq!(dec.layout_in.mmu_lock_valid, 1);
        assert_eq!(dec.top_lock, 1);

        // Non-top MMU lock ignored
        let mid_hi = (((12u64 << 30) - 0x10000) >> 12) as u32;
        let mid_lo = (((12u64 << 30) - (2u64 << 20)) >> 12) as u32;
        assert_eq!(
            unsafe {
                gcl_rs_ufsm_decode_ampere_layout(
                    fb_mb,
                    0,
                    0x1,
                    mid_lo << 4,
                    mid_hi << 4,
                    0x10000,
                    0x3000000,
                    &mut dec,
                )
            },
            GCL_RS_UFSM_OK
        );
        assert_eq!(dec.layout_in.mmu_lock_valid, 0);
        assert_eq!(dec.top_lock, 0);

        // Invalid PLM bit 0 -> ENODEV
        assert_eq!(
            unsafe { gcl_rs_ufsm_decode_ampere_layout(fb_mb, 0, 0x0, 0, 0, 0, 0, &mut dec) },
            GCL_RS_UFSM_ERR_ENODEV
        );

        // Scrub floor check
        let fb = 24u64 << 30;
        assert_eq!(gcl_rs_ufsm_check_scrub_floor(0, fb, fb - (200u64 << 20)), GCL_RS_UFSM_OK);
        assert_eq!(
            gcl_rs_ufsm_check_scrub_floor(0, fb, fb - (300u64 << 20)),
            GCL_RS_UFSM_ERR_ERANGE
        );
        assert_eq!(gcl_rs_ufsm_check_scrub_floor(1, fb, fb - (300u64 << 20)), GCL_RS_UFSM_OK);
    }

    #[test]
    fn fwsec_and_wpr2_booter_encoding() {
        assert_eq!(gcl_rs_ufsm_check_fwsec_compat(3, 3, 0x400), GCL_RS_UFSM_OK);
        assert_eq!(gcl_rs_ufsm_check_fwsec_compat(3, 3, 0x100), GCL_RS_UFSM_ERR_EOPNOTSUPP);
        assert_eq!(gcl_rs_ufsm_check_fwsec_compat(2, 2, 0x0), GCL_RS_UFSM_OK);
        assert_eq!(gcl_rs_ufsm_check_fwsec_compat(2, 3, 0x400), GCL_RS_UFSM_ERR_EOPNOTSUPP);

        let frts_off = 0x5ff0_0000u64;
        let frts_size = 0x0010_0000u64;
        let wpr_end = 0x6000_0000u64;
        let wpr_lo = ((frts_off >> 12) as u32) << 4;
        let wpr_hi = (((frts_off + 0xe_0000) >> 12) as u32) << 4;
        let mut res = GclRsUfsmFwsecResult::default();
        assert_eq!(
            unsafe {
                gcl_rs_ufsm_eval_fwsec_result(0x0000_00ff, wpr_lo, wpr_hi, frts_off, frts_size, wpr_end, &mut res)
            },
            GCL_RS_UFSM_OK
        );
        assert_eq!(res.frts_lo, wpr_lo);
        assert_eq!(res.frts_end, 0x6000_0000);
        assert_eq!(res.frts_hi, (((0x6000_0000u64 - 0x20000) >> 12) << 4) as u32);

        // Nonzero scratch hi16 fails
        assert_eq!(
            unsafe {
                gcl_rs_ufsm_eval_fwsec_result(0x0001_0000, wpr_lo, wpr_hi, frts_off, frts_size, wpr_end, &mut res)
            },
            GCL_RS_UFSM_ERR_EIO
        );
    }

    #[test]
    fn boot_completion_all_modes() {
        let base = GclRsUfsmBootEvalIn {
            identity: 0x2204_10de,
            expected_identity: 0x2204_10de,
            ctl: 0x10,
            engine: 0x1,
            reset_plm: 0x0000_00ff,
            mailbox0: 0xdead_beef,
            mailbox1: 0x0000_0001,
            completion_mode: GCL_RS_UFSM_COMPLETION_ECHO,
            marker: 0x1234_5678,
            reset_asserted: 1,
            reset_released: 1,
            reloaded: 1,
            started: 1,
            _pad0: 0,
            meta_dma: 0x0000_0001_dead_beef,
        };
        let mut out = GclRsUfsmBootEvalOut::default();

        // ECHO match
        assert_eq!(unsafe { gcl_rs_ufsm_eval_boot_completion(&base, &mut out) }, GCL_RS_UFSM_OK);
        assert_eq!(out.invocation_halted, 1);
        assert_eq!(out.fresh, 1);
        assert_eq!(out.cleanup_complete, 1);

        // ECHO mismatch
        let mut bad_echo = base;
        bad_echo.mailbox0 = 0x1111_2222;
        assert_eq!(unsafe { gcl_rs_ufsm_eval_boot_completion(&bad_echo, &mut out) }, GCL_RS_UFSM_ERR_EIO);
        assert_eq!(out.cleanup_complete, 0);

        // MARKER match
        let mut marker = base;
        marker.completion_mode = GCL_RS_UFSM_COMPLETION_MARKER;
        marker.mailbox0 = 0x1234_5678;
        assert_eq!(unsafe { gcl_rs_ufsm_eval_boot_completion(&marker, &mut out) }, GCL_RS_UFSM_OK);

        // ZERO match
        let mut zero = base;
        zero.completion_mode = GCL_RS_UFSM_COMPLETION_ZERO;
        zero.mailbox0 = 0;
        assert_eq!(unsafe { gcl_rs_ufsm_eval_boot_completion(&zero, &mut out) }, GCL_RS_UFSM_OK);

        // Identity mismatch -> ENODEV
        let mut bad_id = base;
        bad_id.identity = 0xffff_ffff;
        assert_eq!(unsafe { gcl_rs_ufsm_eval_boot_completion(&bad_id, &mut out) }, GCL_RS_UFSM_ERR_ENODEV);
    }

    #[test]
    fn write_batch_packing_and_readback() {
        let mut idx = [0usize; 4];
        let mut count = 0usize;
        // 5 total entries, start at 3, per_launch = 4 => count=2, indices=[3, 4, 4, 4]
        assert_eq!(
            unsafe { gcl_rs_ufsm_pack_write_batch(5, 3, 4, idx.as_mut_ptr(), &mut count) },
            GCL_RS_UFSM_OK
        );
        assert_eq!(count, 2);
        assert_eq!(idx, [3, 4, 4, 4]);

        let mut exp = 0u32;
        assert_eq!(
            unsafe { gcl_rs_ufsm_eval_write_readback(0x55, 0, 0, 0x55, &mut exp) },
            GCL_RS_UFSM_RB_MATCH
        );
        assert_eq!(exp, 0x55);
        assert_eq!(
            unsafe { gcl_rs_ufsm_eval_write_readback(0x55, 0x77, 1, 0x55, &mut exp) },
            GCL_RS_UFSM_RB_OPTIONAL_MISMATCH
        );
        assert_eq!(exp, 0x77);
        assert_eq!(
            unsafe { gcl_rs_ufsm_eval_write_readback(0x55, 0, 0, 0xbadf_0001, &mut exp) },
            GCL_RS_UFSM_RB_INACCESSIBLE
        );
    }

    #[test]
    fn lifecycle_meta_patch_and_flr_quiesce() {
        assert_eq!(gcl_rs_ufsm_should_retain_dma(1, GCL_RS_UFSM_STATE_ACTIVE), 1);
        assert_eq!(gcl_rs_ufsm_should_retain_dma(1, GCL_RS_UFSM_STATE_QUIESCED), 0);
        assert_eq!(gcl_rs_ufsm_needs_stock_restore(-5, GCL_RS_UFSM_STATE_PUBLISHED), 1);
        assert_eq!(gcl_rs_ufsm_needs_stock_restore(0, GCL_RS_UFSM_STATE_PUBLISHED), 0);
        assert_eq!(gcl_rs_ufsm_can_publish(GCL_RS_UFSM_STATE_ALLOCATED, 0x100, 0x200, 0x300, 4), GCL_RS_UFSM_OK);
        assert_eq!(gcl_rs_ufsm_can_publish(GCL_RS_UFSM_STATE_ALLOCATED, 0x104, 0x200, 0x300, 4), GCL_RS_UFSM_ERR_EINVAL);

        let mut meta = [0u8; GCL_RS_UFSM_WPR_META_SIZE];
        assert_eq!(
            unsafe { gcl_rs_ufsm_wpr_meta_patch_sig(meta.as_mut_ptr(), meta.len(), 0x1122_3344_5566_7700, 0x1000) },
            GCL_RS_UFSM_OK
        );
        assert_eq!(u64::from_le_bytes(meta[72..80].try_into().unwrap()), 0x1122_3344_5566_7700);
        assert_eq!(u64::from_le_bytes(meta[80..88].try_into().unwrap()), 0x1000);

        let saved = [0xa000_0000, 0xb000_000c, 0, 0xc000_000c, 0, 0xe001];
        let mut live = saved;
        let mut bad = 99u32;
        assert_eq!(
            unsafe {
                gcl_rs_ufsm_check_post_flr_pci(0x2204_10de, 0x2204_10de, 0x0002, saved.as_ptr(), live.as_ptr(), &mut bad)
            },
            GCL_RS_UFSM_OK
        );
        live[3] = 0;
        assert_eq!(
            unsafe {
                gcl_rs_ufsm_check_post_flr_pci(0x2204_10de, 0x2204_10de, 0x0002, saved.as_ptr(), live.as_ptr(), &mut bad)
            },
            GCL_RS_UFSM_ERR_EIO
        );
        assert_eq!(bad, 3);

        let q = GclRsUfsmQuiesceIn {
            devsta_ok: 1,
            devsta: 0,
            cpuctl: GCL_RS_UFSM_GFW_CPUCTL_HALTED,
            wpr_lo: 0,
            wpr_hi: 0,
            ss0: GCL_RS_UFSM_SS0_UNLOCK,
            ss1: GCL_RS_UFSM_SS1_UNLOCK,
            plm: 0x0000_00ff,
        };
        let mut quiesced = 0u32;
        assert_eq!(unsafe { gcl_rs_ufsm_eval_post_flr_quiesce(&q, &mut quiesced) }, GCL_RS_UFSM_OK);
        assert_eq!(quiesced, 1);

        // WPR2 still enabled -> EBUSY and NOT quiesced
        let mut q_wpr = q;
        q_wpr.wpr_hi = 0x1000;
        assert_eq!(unsafe { gcl_rs_ufsm_eval_post_flr_quiesce(&q_wpr, &mut quiesced) }, GCL_RS_UFSM_ERR_EBUSY);
        assert_eq!(quiesced, 0);

        // Selectors lost after FLR -> quiesced=1, returns EIO
        let mut q_ss = q;
        q_ss.ss0 = 0x1111_1111;
        assert_eq!(unsafe { gcl_rs_ufsm_eval_post_flr_quiesce(&q_ss, &mut quiesced) }, GCL_RS_UFSM_ERR_EIO);
        assert_eq!(quiesced, 1);
    }

    #[test]
    fn radix_slicing_and_null_guards() {
        let mut off = 0u64;
        let mut len = 0usize;
        assert_eq!(unsafe { gcl_rs_ufsm_radix_leaf_slice(5, 5, 5000, &mut off, &mut len) }, GCL_RS_UFSM_OK);
        assert_eq!((off, len), (0, 4096));
        assert_eq!(unsafe { gcl_rs_ufsm_radix_leaf_slice(5, 6, 5000, &mut off, &mut len) }, GCL_RS_UFSM_OK);
        assert_eq!((off, len), (4096, 904));

        let pages = [1u64, 1, 2, 700];
        let mut start = 0u32;
        let mut count = 0u32;
        assert_eq!(unsafe { gcl_rs_ufsm_radix_child_slice(pages.as_ptr(), 2, 1, &mut start, &mut count) }, GCL_RS_UFSM_OK);
        assert_eq!((start, count), (512, 188));

        // Null pointer guards
        assert_eq!(unsafe { gcl_rs_ufsm_wpr2_decode(0, 0, core::ptr::null_mut(), core::ptr::null_mut()) }, GCL_RS_UFSM_ERR_EINVAL);
        assert_eq!(unsafe { gcl_rs_ufsm_decode_plm(0, core::ptr::null_mut()) }, GCL_RS_UFSM_ERR_EINVAL);
        assert_eq!(unsafe { gcl_rs_ufsm_wpr_meta_patch_sig(core::ptr::null_mut(), 256, 0, 0) }, GCL_RS_UFSM_ERR_EINVAL);
        assert_eq!(unsafe { gcl_rs_ufsm_decode_turing_layout(0, 0, 0, 0, core::ptr::null_mut()) }, GCL_RS_UFSM_ERR_EINVAL);
        assert_eq!(unsafe { gcl_rs_ufsm_decode_ampere_layout(0, 0, 0, 0, 0, 0, 0, core::ptr::null_mut()) }, GCL_RS_UFSM_ERR_EINVAL);
        assert_eq!(unsafe { gcl_rs_ufsm_eval_fwsec_result(0, 0, 0, 0, 0, 0, core::ptr::null_mut()) }, GCL_RS_UFSM_ERR_EINVAL);
        assert_eq!(unsafe { gcl_rs_ufsm_eval_boot_completion(core::ptr::null(), core::ptr::null_mut()) }, GCL_RS_UFSM_ERR_EINVAL);
        assert_eq!(unsafe { gcl_rs_ufsm_eval_post_flr_quiesce(core::ptr::null(), core::ptr::null_mut()) }, GCL_RS_UFSM_ERR_EINVAL);
    }
}
