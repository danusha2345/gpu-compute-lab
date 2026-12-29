//! Panic-free `#![no_std]` GPU hardware boot, arch/class, BAR0/PRAMIN/BAR1,
//! PCI FLR, TLB, GR VRAM/bootstrap, GSP-RM event dispatch, hang diagnostics,
//! and media channel helpers for `gcl_kmdf.sys` and `gcl_wddm.sys`.
//!
//! Universal across NVIDIA Turing (`0x160..=0x16f`), Ampere (`0x170..=0x17f`),
//! Hopper (`0x180..=0x18f`), Ada (`0x190..=0x19f`), and Blackwell (`0x1a0..=0x1af`).
//! Zero panicking indexing, unchecked division, or `unwrap()` (`PANIC_SYMS=0`).

use core::ffi::c_void;

use crate::bar1_window::{
    GclBar1Plan, GclBar1RebindSeq, gcl_bar1_pd0_slot_offset, gcl_bar1_plan, gcl_bar1_rebind_seq,
    gcl_bar1_slide_base, gcl_rs_bar1_diff_slide_range, gcl_rs_bar1_slot_needs_write,
};
use crate::ce_mmu_rs::{GclRsTlbInvPlan, gcl_rs_ce_mmu_tlb_inv_plan};
use crate::hw_packets::{
    gcl_rs_pkt_gpfifo_push, gcl_rs_pkt_media_submit_pb, gcl_rs_pkt_pramin_window,
};
use crate::mmu_pte::{
    gcl_bar1_is_ampere, gcl_bar1_rebind_check, gcl_hw_compute_class_for_boot0,
    gcl_hw_copy_class_for_boot0, gcl_hw_max_warps_per_sm, gcl_mmu_bar1_pte_vid, gcl_mmu_pde_vid,
};

pub const GCL_RS_ARCH_UNKNOWN: u32 = 0;
pub const GCL_RS_ARCH_TURING: u32 = 1;
pub const GCL_RS_ARCH_AMPERE: u32 = 2;
pub const GCL_RS_ARCH_HOPPER: u32 = 3;
pub const GCL_RS_ARCH_ADA: u32 = 4;
pub const GCL_RS_ARCH_BLACKWELL: u32 = 5;

const GCL_PG: u64 = 4096;
const GCL_WINDOW: u32 = 0x001700;
const GCL_APERTURE: u32 = 0x0070_0000;
const GCL_PFLUSH: u32 = 0x070000;
const GCL_GP_GET: u32 = 0x88;
const GCL_GP_PUT: u32 = 0x8c;
const GCL_DOORBELL: u32 = 0x00bb_0090;
const GCL_INV_PDB: u32 = 0x00b8_30a0;
const GCL_INV_UPPER: u32 = 0x00b8_30a4;
const GCL_INV_CMD: u32 = 0x00b8_30b0;
const GCL_BAR1_BLOCK_REG: u32 = 0x00b8_0f40;
const GCL_BAR1_BIND_ST_REG: u32 = 0x00b8_0f50;
const GCL_CTRL_VA_BASE: u64 = 0x80_4040_0000;
const GCL_GR_GOLD_BYTES: u64 = 261 * GCL_PG;

/// Hardware I/O callback vtable supplied by the Windows/Linux kernel host (or mock in tests).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GclRsHwOps {
    pub mmio_r32: Option<unsafe extern "C" fn(ctx: *mut c_void, off: u32) -> u32>,
    pub mmio_w32: Option<unsafe extern "C" fn(ctx: *mut c_void, off: u32, val: u32)>,
    pub bar1_r32: Option<unsafe extern "C" fn(ctx: *mut c_void, off: u32) -> u32>,
    pub bar1_w32: Option<unsafe extern "C" fn(ctx: *mut c_void, off: u32, val: u32)>,
    pub pci_cfg_rw: Option<
        unsafe extern "C" fn(
            ctx: *mut c_void,
            is_write: u32,
            off: u32,
            buf: *mut u8,
            len: u32,
        ) -> u32,
    >,
    pub qpc_now: Option<unsafe extern "C" fn() -> u64>,
    pub delay_us: Option<unsafe extern "C" fn(us: u32, allow_sleep: u32)>,
    pub barrier_yield: Option<unsafe extern "C" fn(op: u32)>, // 0 = yield, 1 = memory barrier
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclRsArchInfo {
    pub arch_id: u32,
    pub chip: u32,
    pub compute_class: u32,
    pub copy_class: u32,
    pub max_warps_per_sm: u32,
    pub is_ampere_ga10x: u32,
    pub nvdec_default_class: u32,
    pub nvenc_default_class: u32,
    pub nvdec_flc_base: u32,
    pub nvenc_flc_base: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclRsBar1SetupOut {
    pub mapped_base_pa: u64,
    pub mapped_bytes: u64,
    pub root_pa: u64,
    pub pd0_pa: u64,
    pub saved_root: u64,
    pub diag: u64,
    pub new_span_pages: u64,
    pub new_free_limit: u64,
    pub window_active: u32,
    pub span_updated: u32,
}

/// Decoded action from `gcl_rs_hw_decode_gr_event`.
pub const GCL_RS_GREV_HANDLED: i32 = 0;
pub const GCL_RS_GREV_PHASE5_RESTORE: i32 = 1;
pub const GCL_RS_GREV_PHASE10_READY: i32 = 2;
pub const GCL_RS_GREV_PHASE29_WAIT: i32 = 3;
pub const GCL_RS_GREV_UNKNOWN: i32 = -5;

/// Sub-patch flags in `GclRsGrEventPatch::mask`.
pub const GCL_RS_GREV_F_NVDEC_INFO: u32 = 1 << 0;
pub const GCL_RS_GREV_F_NVDEC_DB: u32 = 1 << 1;
pub const GCL_RS_GREV_F_NVENC_INFO: u32 = 1 << 2;
pub const GCL_RS_GREV_F_NVENC_DB: u32 = 1 << 3;
pub const GCL_RS_GREV_F_CE2_INIT: u32 = 1 << 4;
pub const GCL_RS_GREV_F_CE2_DB: u32 = 1 << 5;
pub const GCL_RS_GREV_F_CE_READY: u32 = 1 << 6;
pub const GCL_RS_GREV_F_GR_DISABLED: u32 = 1 << 7;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclRsGrEventPatch {
    pub mask: u32,
    pub runlist: u32,
    pub inst_or_idx: u32,
    pub cls_or_chid: u32,
    pub db_or_ce: u32,
    pub pad0: u32,
    pub ce2_userd_pa: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclRsHangDiagIn {
    pub bar0_len: u64,
    pub ap_addr1: u64,
    pub last_window: u32,
    pub wait_tag: u32,
    pub sem_val: u32,
    pub hw_put: u32,
    pub last_graph_handle: u32,
    pub bank_tag_0: u32,
    pub bank_tag_1: u32,
    pub ce2_pending_tag: u32,
    pub ce2_sem_val: u32,
    pub batch_slots: u32,
    pub image_ring_ptr: *const u64,
    pub kernel_push_ptr: *const u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclRsMediaChanIo {
    pub is_enc: u32,
    pub runlist: u32,
    pub boot0: u32,
    pub tlb_dirty: u32,
    pub last_window: u32,
    pub db_val: u32,
    pub put_val: u32,
    pub next_tag: u32,
    pub allow_sleep: u32,
    pub pad0: u32,
    pub qpc_freq: u64,
    pub image_pa: u64,
    pub ap_addr1: u64,
    pub userd_pa: u64,
    pub media_mode: u64,
    pub sem_ptr: *mut u32,
    pub ring_ptr: *mut u64,
    pub push_ptr: *mut u32,
    pub lib_cpu: *const u8,
    pub vm_words: *const u32,
    pub vm_words_len: u32,
    pub pad1: u32,
}

#[inline]
unsafe fn ops_r32(ops: &GclRsHwOps, ctx: *mut c_void, off: u32) -> u32 {
    if let Some(f) = ops.mmio_r32 {
        unsafe { f(ctx, off) }
    } else {
        0xffff_ffff
    }
}

#[inline]
unsafe fn ops_w32(ops: &GclRsHwOps, ctx: *mut c_void, off: u32, val: u32) {
    if let Some(f) = ops.mmio_w32 {
        unsafe { f(ctx, off, val) };
    }
}

#[inline]
unsafe fn ops_bar1_r32(ops: &GclRsHwOps, ctx: *mut c_void, off: u32) -> u32 {
    if let Some(f) = ops.bar1_r32 {
        unsafe { f(ctx, off) }
    } else {
        0xffff_ffff
    }
}

#[inline]
unsafe fn ops_bar1_w32(ops: &GclRsHwOps, ctx: *mut c_void, off: u32, val: u32) {
    if let Some(f) = ops.bar1_w32 {
        unsafe { f(ctx, off, val) };
    }
}

#[inline]
unsafe fn ops_qpc(ops: &GclRsHwOps) -> u64 {
    if let Some(f) = ops.qpc_now {
        unsafe { f() }
    } else {
        0
    }
}

#[inline]
unsafe fn ops_delay(ops: &GclRsHwOps, us: u32, allow_sleep: u32) {
    if let Some(f) = ops.delay_us {
        unsafe { f(us, allow_sleep) };
    }
}

#[inline]
unsafe fn ops_yield(ops: &GclRsHwOps) {
    if let Some(f) = ops.barrier_yield {
        unsafe { f(0) };
    }
}

#[inline]
unsafe fn ops_mb(ops: &GclRsHwOps) {
    if let Some(f) = ops.barrier_yield {
        unsafe { f(1) };
    }
}

#[inline]
fn pramin_valid_val(v: u32) -> bool {
    v != 0xffff_ffff && (v >> 20) != 0xbad
}

#[inline]
unsafe fn pramin_r32(ops: &GclRsHwOps, ctx: *mut c_void, pa: u64) -> u32 {
    let sel = ((pa & !0xf_ffffu64) >> 16) as u32;
    let off = GCL_APERTURE.wrapping_add((pa & 0xf_ffffu64) as u32);
    unsafe {
        ops_w32(ops, ctx, GCL_WINDOW, sel);
        let _ = ops_r32(ops, ctx, GCL_WINDOW);
        ops_r32(ops, ctx, off)
    }
}

#[inline]
unsafe fn pramin_w32(ops: &GclRsHwOps, ctx: *mut c_void, pa: u64, val: u32) {
    let sel = ((pa & !0xf_ffffu64) >> 16) as u32;
    let off = GCL_APERTURE.wrapping_add((pa & 0xf_ffffu64) as u32);
    unsafe {
        ops_w32(ops, ctx, GCL_WINDOW, sel);
        let _ = ops_r32(ops, ctx, GCL_WINDOW);
        ops_w32(ops, ctx, off, val);
    }
}

#[inline]
unsafe fn pramin_r64(ops: &GclRsHwOps, ctx: *mut c_void, pa: u64) -> u64 {
    unsafe {
        let lo = pramin_r32(ops, ctx, pa);
        let hi = pramin_r32(ops, ctx, pa.wrapping_add(4));
        ((hi as u64) << 32) | (lo as u64)
    }
}

#[inline]
unsafe fn pramin_w64(ops: &GclRsHwOps, ctx: *mut c_void, pa: u64, val: u64) {
    unsafe {
        pramin_w32(ops, ctx, pa, (val & 0xffff_ffff) as u32);
        pramin_w32(ops, ctx, pa.wrapping_add(4), (val >> 32) as u32);
    }
}

/// Fast PRAMIN 64-bit write that caches the active 1 MiB window selector to avoid redundant
/// `GCL_WINDOW` BAR0 round-trips when zeroing/populating contiguous page tables.
#[inline]
unsafe fn pramin_w64_cached(
    ops: &GclRsHwOps,
    ctx: *mut c_void,
    pa: u64,
    val: u64,
    cur_sel: &mut u32,
) {
    let sel = ((pa & !0xf_ffffu64) >> 16) as u32;
    let off = GCL_APERTURE.wrapping_add((pa & 0xf_ffffu64) as u32);
    unsafe {
        if *cur_sel != sel {
            ops_w32(ops, ctx, GCL_WINDOW, sel);
            let _ = ops_r32(ops, ctx, GCL_WINDOW);
            *cur_sel = sel;
        }
        ops_w32(ops, ctx, off, (val & 0xffff_ffff) as u32);
        ops_w32(ops, ctx, off.wrapping_add(4), (val >> 32) as u32);
    }
}

#[inline]
unsafe fn exec_tlb_inv_plan(ops: &GclRsHwOps, ctx: *mut c_void, plan: &GclRsTlbInvPlan) {
    unsafe {
        for _ in 0..40_000u32 {
            if (ops_r32(ops, ctx, GCL_INV_CMD) & 0x8000_0000) == 0 {
                break;
            }
            ops_yield(ops);
        }
        ops_mb(ops);
        if plan.write_pdb != 0 {
            ops_w32(ops, ctx, GCL_INV_PDB, plan.inv_pdb);
            ops_w32(ops, ctx, GCL_INV_UPPER, plan.inv_upper);
        }
        ops_w32(ops, ctx, GCL_INV_CMD, plan.inv_cmd);
        for _ in 0..40_000u32 {
            if (ops_r32(ops, ctx, GCL_INV_CMD) & 0x8000_0000) == 0 {
                break;
            }
            ops_yield(ops);
        }
        ops_mb(ops);
    }
}

#[inline]
unsafe fn bar1_wait_bind_idle(ops: &GclRsHwOps, ctx: *mut c_void) -> bool {
    unsafe {
        for i in 0..100_000u32 {
            let st = ops_r32(ops, ctx, GCL_BAR1_BIND_ST_REG);
            if !pramin_valid_val(st) {
                return false;
            }
            if (st & 3) == 0 {
                return true;
            }
            if i < 64 {
                ops_yield(ops);
            } else {
                ops_delay(ops, 1, 0);
            }
        }
    }
    false
}

#[inline]
unsafe fn bar1_update_root(
    ops: &GclRsHwOps,
    ctx: *mut c_void,
    qpc_freq: u64,
    boot0: u32,
    vram_bytes: u64,
    root_pa: u64,
    entry: u64,
    blk_reg: u32,
) -> bool {
    let mut inv = GclRsTlbInvPlan::default();
    unsafe {
        if gcl_rs_ce_mmu_tlb_inv_plan(root_pa, boot0, 1, blk_reg, vram_bytes, &mut inv) == 0 {
            return false;
        }
        pramin_w64(ops, ctx, root_pa, entry);
        if gcl_rs_hw_pramin_flush(ops, ctx, qpc_freq) != 0 {
            return false;
        }
        if inv.write_pdb != 0 && pramin_r64(ops, ctx, root_pa) != entry {
            return false;
        }
        if inv.ampere_rebind != 0 {
            if !bar1_wait_bind_idle(ops, ctx) {
                return false;
            }
            ops_w32(ops, ctx, GCL_BAR1_BLOCK_REG, blk_reg);
            if gcl_rs_hw_pramin_flush(ops, ctx, qpc_freq) != 0 || !bar1_wait_bind_idle(ops, ctx) {
                return false;
            }
        }
        exec_tlb_inv_plan(ops, ctx, &inv);
    }
    true
}

/// Universal NVIDIA Turing..Blackwell architecture & engine class classifier from `PMC_BOOT_0`.
///
/// # Safety
/// `out` must be a valid aligned writable pointer to `GclRsArchInfo`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_arch_info(boot0: u32, out: *mut GclRsArchInfo) -> u32 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let chip = (boot0 >> 20) & 0x1ff;
    let (arch_id, nvdec_cls, nvenc_cls) = match chip {
        0x160..=0x16f => (GCL_RS_ARCH_TURING, 0xc4b0u32, 0xc4b7u32),
        0x170..=0x17f => (GCL_RS_ARCH_AMPERE, 0xc7b0u32, 0xc7b7u32),
        0x180..=0x18f => (GCL_RS_ARCH_HOPPER, 0xc9b0u32, 0xc9b7u32),
        0x190..=0x19f => (GCL_RS_ARCH_ADA, 0xc9b0u32, 0xc9b7u32),
        0x1a0..=0x1af => (GCL_RS_ARCH_BLACKWELL, 0xc9b0u32, 0xc9b7u32),
        _ => (GCL_RS_ARCH_UNKNOWN, 0xc7b0u32, 0xc7b7u32),
    };
    let info = GclRsArchInfo {
        arch_id,
        chip,
        compute_class: gcl_hw_compute_class_for_boot0(boot0),
        copy_class: gcl_hw_copy_class_for_boot0(boot0),
        max_warps_per_sm: gcl_hw_max_warps_per_sm(boot0) as u32,
        is_ampere_ga10x: gcl_bar1_is_ampere(boot0),
        nvdec_default_class: nvdec_cls,
        nvenc_default_class: nvenc_cls,
        nvdec_flc_base: 0x0084_8000,
        nvenc_flc_base: 0x001c_8000,
    };
    unsafe { core::ptr::write(out, info) };
    1
}

/// Query total TPC count (`NV_PTOP_SCAL_NUM_GPCS * NV_PTOP_SCAL_NUM_TPC_PER_GPC`).
///
/// # Safety
/// `ops` must be a valid aligned pointer to `GclRsHwOps`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_query_total_tpcs(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    bar0_len: u64,
) -> u32 {
    if ops.is_null() || !ops.is_aligned() || bar0_len < 0x10_0000 {
        return 0;
    }
    let ops_ref = unsafe { &*ops };
    let num_gpcs = unsafe { ops_r32(ops_ref, ctx, 0x02_2430) } & 0x1f;
    let tpc_per_gpc = unsafe { ops_r32(ops_ref, ctx, 0x02_2434) } & 0x1f;
    if (1..=16).contains(&num_gpcs) && (1..=16).contains(&tpc_per_gpc) {
        num_gpcs.wrapping_mul(tpc_per_gpc)
    } else {
        0
    }
}

/// Perform PCIe Function-Level Reset (FLR) saving/restoring standard PCI config header
/// and waiting for `PMC_BOOT_0` + FB bounds register recovery.
///
/// # Safety
/// `ops` must be a valid aligned pointer to `GclRsHwOps`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_pci_flr(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    boot0: u32,
) {
    if ops.is_null() || !ops.is_aligned() {
        return;
    }
    let ops_ref = unsafe { &*ops };
    let pci_rw = match ops_ref.pci_cfg_rw {
        Some(f) => f,
        None => return,
    };

    let mut status_bytes = [0u8; 2];
    unsafe { pci_rw(ctx, 0, 6, status_bytes.as_mut_ptr(), 2) };
    let status = u16::from_le_bytes(status_bytes);
    if (status & 0x0010) == 0 {
        return;
    }

    let mut cap = 0u8;
    unsafe { pci_rw(ctx, 0, 0x34, &mut cap, 1) };
    cap &= 0xfc;
    for _ in 0..48u32 {
        if cap < 0x40 {
            break;
        }
        let mut hdr = [0u8; 2];
        unsafe { pci_rw(ctx, 0, cap as u32, hdr.as_mut_ptr(), 2) };
        if hdr[0] == 0x10 {
            break;
        }
        let next = hdr[1] & 0xfc;
        if next == cap {
            cap = 0;
            break;
        }
        cap = next;
    }
    if cap < 0x40 {
        return;
    }

    let mut cfg = [0u32; 16];
    let mut i = 0usize;
    while i < 16 {
        let mut raw = [0u8; 4];
        unsafe { pci_rw(ctx, 0, (i as u32) * 4, raw.as_mut_ptr(), 4) };
        unsafe { core::ptr::write(cfg.as_mut_ptr().add(i), u32::from_le_bytes(raw)) };
        i += 1;
    }

    let mut devctl_bytes = [0u8; 2];
    unsafe { pci_rw(ctx, 0, (cap as u32) + 8, devctl_bytes.as_mut_ptr(), 2) };
    let devctl = u16::from_le_bytes(devctl_bytes) | 0x8000;
    let mut devctl_out = devctl.to_le_bytes();
    unsafe { pci_rw(ctx, 1, (cap as u32) + 8, devctl_out.as_mut_ptr(), 2) };

    unsafe { ops_delay(ops_ref, 250_000, 1) };

    let mut r = 4usize;
    while r <= 9 {
        let mut raw = unsafe { core::ptr::read(cfg.as_ptr().add(r)) }.to_le_bytes();
        unsafe { pci_rw(ctx, 1, (r as u32) * 4, raw.as_mut_ptr(), 4) };
        r += 1;
    }
    let mut raw15 = unsafe { core::ptr::read(cfg.as_ptr().add(15)) }.to_le_bytes();
    unsafe { pci_rw(ctx, 1, 15 * 4, raw15.as_mut_ptr(), 4) };
    let mut raw1 = unsafe { core::ptr::read(cfg.as_ptr().add(1)) }.to_le_bytes();
    unsafe { pci_rw(ctx, 1, 4, raw1.as_mut_ptr(), 4) };

    for _ in 0..40u32 {
        let b0 = unsafe { ops_r32(ops_ref, ctx, 0x0) };
        let mb = unsafe { ops_r32(ops_ref, ctx, 0x11_83a4) };
        if b0 == boot0 && (mb >> 20) != 0xbad && mb != 0 {
            break;
        }
        unsafe { ops_delay(ops_ref, 25_000, 1) };
    }
}

/// Check whether a BAR0/PRAMIN register read value is valid (not `0xffffffff` or `0xbadxxxxx`).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_hw_pramin_valid(val: u32) -> u32 {
    u32::from(pramin_valid_val(val))
}

/// Flush GPU PFB/PRAMIN writes (`NV_UFLUSH_FB_FLUSH`, `0x070000`) with 2-second timeout.
///
/// # Safety
/// `ops` must be a valid aligned pointer to `GclRsHwOps`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_pramin_flush(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    qpc_freq: u64,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() {
        return -5;
    }
    let ops_ref = unsafe { &*ops };
    unsafe {
        ops_mb(ops_ref);
        ops_w32(ops_ref, ctx, GCL_PFLUSH, 1);
        let val = ops_r32(ops_ref, ctx, GCL_PFLUSH);
        if !pramin_valid_val(val) {
            return -5;
        }
        if (val & 2) == 0 {
            return 0;
        }
        let freq = if qpc_freq != 0 { qpc_freq } else { 10_000_000 };
        let deadline = ops_qpc(ops_ref).wrapping_add(freq.wrapping_mul(2));
        let mut polls = 0u32;
        loop {
            let v = ops_r32(ops_ref, ctx, GCL_PFLUSH);
            if !pramin_valid_val(v) {
                return -5;
            }
            if (v & 2) == 0 {
                return 0;
            }
            if polls < 16 {
                ops_yield(ops_ref);
            } else {
                ops_delay(ops_ref, 1, 0);
            }
            polls = polls.wrapping_add(1);
            if ops_qpc(ops_ref) >= deadline {
                return -110;
            }
        }
    }
}

/// Execute universal Turing..Blackwell MMU/HUBTLB invalidation on BAR0.
///
/// # Safety
/// `ops` must be a valid aligned pointer to `GclRsHwOps`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_tlb_invalidate(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    pdb_pa: u64,
    boot0: u32,
    is_bar1: u32,
    blk_reg: u32,
    vram_bytes: u64,
) -> u32 {
    if ops.is_null() || !ops.is_aligned() {
        return 0;
    }
    let ops_ref = unsafe { &*ops };
    let mut plan = GclRsTlbInvPlan::default();
    if unsafe { gcl_rs_ce_mmu_tlb_inv_plan(pdb_pa, boot0, is_bar1, blk_reg, vram_bytes, &mut plan) }
        == 0
    {
        return 0;
    }
    unsafe { exec_tlb_inv_plan(ops_ref, ctx, &plan) };
    1
}

/// Perform PRAMIN 4 KiB page read/write/flush/close (`GclWinPraminIo`).
///
/// # Safety
/// `ops` must be valid; `buf` must point to 4096 bytes when `op` is 0 or 1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_pramin_io(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    qpc_freq: u64,
    op: u32,
    pa: u64,
    ap_saved: u32,
    buf: *mut u8,
    out_cur_win: *mut u32,
    out_closed: *mut u32,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() || op > 3 {
        return -1;
    }
    let ops_ref = unsafe { &*ops };
    if op == 3 {
        unsafe {
            ops_w32(ops_ref, ctx, GCL_WINDOW, ap_saved);
            let ok = ops_r32(ops_ref, ctx, GCL_WINDOW) == ap_saved;
            if !out_closed.is_null() && out_closed.is_aligned() {
                core::ptr::write(out_closed, u32::from(ok));
            }
            return if ok { 0 } else { -5 };
        }
    }
    if op == 2 {
        return unsafe { gcl_rs_hw_pramin_flush(ops, ctx, qpc_freq) };
    }
    if buf.is_null() {
        return -1;
    }
    let sel = ((pa & !0xf_ffffu64) >> 16) as u32;
    let off = GCL_APERTURE.wrapping_add((pa & 0xf_ffffu64) as u32);
    unsafe {
        ops_w32(ops_ref, ctx, GCL_WINDOW, sel);
        if !out_cur_win.is_null() && out_cur_win.is_aligned() {
            core::ptr::write(out_cur_win, sel);
        }
        if ops_r32(ops_ref, ctx, GCL_WINDOW) != sel {
            return -5;
        }
        let mut i = 0u32;
        while i < (GCL_PG as u32) {
            let p = buf.add(i as usize) as *mut u32;
            if op != 0 {
                let w = core::ptr::read_unaligned(p);
                ops_w32(ops_ref, ctx, off.wrapping_add(i), w);
            } else {
                let w = ops_r32(ops_ref, ctx, off.wrapping_add(i));
                core::ptr::write_unaligned(p, w);
            }
            i = i.wrapping_add(4);
        }
    }
    0
}

/// Backup + zero (when `restore == 0`) or restore (when `restore != 0`) the GR VRAM region
/// via sliding 1 MiB PRAMIN windows.
///
/// # Safety
/// `ops` must be valid; `gr_saved` must point to at least `gr_bytes` writable/readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_gr_vram_xfer(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    qpc_freq: u64,
    gr_pa: u64,
    gr_bytes: u64,
    gr_saved: *mut u8,
    restore: u32,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() || gr_saved.is_null() || gr_bytes == 0 {
        return -5;
    }
    let ops_ref = unsafe { &*ops };
    let orig = unsafe { ops_r32(ops_ref, ctx, GCL_WINDOW) };
    let total = gr_bytes as usize;
    let mut off = 0usize;
    while off < total {
        let pa = gr_pa.wrapping_add(off as u64);
        let within = (pa & 0xf_ffffu64) as u32;
        let mut chunk = (0x10_0000u32.wrapping_sub(within)) as usize;
        let rem = total.wrapping_sub(off);
        if chunk > rem {
            chunk = rem;
        }
        let sel = (pa.wrapping_sub(within as u64) >> 16) as u32;
        unsafe {
            ops_w32(ops_ref, ctx, GCL_WINDOW, sel);
            if ops_r32(ops_ref, ctx, GCL_WINDOW) != sel {
                return -5;
            }
            let mut i = 0u32;
            while (i as usize) < chunk {
                let p = gr_saved.add(off.wrapping_add(i as usize)) as *mut u32;
                let reg = GCL_APERTURE.wrapping_add(within).wrapping_add(i);
                if restore == 0 {
                    core::ptr::write_unaligned(p, ops_r32(ops_ref, ctx, reg));
                } else {
                    ops_w32(ops_ref, ctx, reg, core::ptr::read_unaligned(p));
                }
                i = i.wrapping_add(4);
            }
            if restore != 0 && gcl_rs_hw_pramin_flush(ops, ctx, qpc_freq) != 0 {
                return -5;
            }
        }
        off = off.wrapping_add(chunk);
    }

    if restore == 0 {
        let mut zoff = 0usize;
        while zoff < total {
            let pa = gr_pa.wrapping_add(zoff as u64);
            let within = (pa & 0xf_ffffu64) as u32;
            let mut chunk = (0x10_0000u32.wrapping_sub(within)) as usize;
            let rem = total.wrapping_sub(zoff);
            if chunk > rem {
                chunk = rem;
            }
            let sel = (pa.wrapping_sub(within as u64) >> 16) as u32;
            unsafe {
                ops_w32(ops_ref, ctx, GCL_WINDOW, sel);
                let mut i = 0u32;
                while (i as usize) < chunk {
                    ops_w32(ops_ref, ctx, GCL_APERTURE.wrapping_add(within).wrapping_add(i), 0);
                    i = i.wrapping_add(4);
                }
                if gcl_rs_hw_pramin_flush(ops, ctx, qpc_freq) != 0 {
                    return -5;
                }
            }
            zoff = zoff.wrapping_add(chunk);
        }
    }

    unsafe { ops_w32(ops_ref, ctx, GCL_WINDOW, orig) };
    0
}

/// Upload staged GR golden PDB pages (when `restore == 0`), save/zero or restore `ap_addr[0..2]`
/// and clear `ap_addr1 + 1..=7` pages via PRAMIN.
///
/// # Safety
/// `ops` must be valid; `saved` must point to `4 * 4096 + GCL_GR_GOLD_BYTES` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_gr_bootstrap_xfer(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    qpc_freq: u64,
    gr_pa: u64,
    gr_bytes: u64,
    saved: *mut u8,
    ap_addr0: u64,
    ap_addr1: u64,
    ap_saved: u32,
    restore: u32,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() || saved.is_null() {
        return -5;
    }
    let ops_ref = unsafe { &*ops };
    if restore == 0 {
        let pd = gr_pa.wrapping_add(gr_bytes).wrapping_sub(GCL_GR_GOLD_BYTES);
        let staging = unsafe { saved.add((4 * GCL_PG) as usize) };
        let n_pages = (GCL_GR_GOLD_BYTES / GCL_PG) as u32;
        for i in 0..n_pages {
            let pa = pd.wrapping_add((i as u64).wrapping_mul(GCL_PG));
            let sel = ((pa & !0xf_ffffu64) >> 16) as u32;
            let off = GCL_APERTURE.wrapping_add((pa & 0xf_ffffu64) as u32);
            unsafe {
                ops_w32(ops_ref, ctx, GCL_WINDOW, sel);
                let mut j = 0u32;
                while j < (GCL_PG as u32) {
                    let src = staging.add((i as usize) * (GCL_PG as usize) + (j as usize)) as *const u32;
                    ops_w32(ops_ref, ctx, off.wrapping_add(j), core::ptr::read_unaligned(src));
                    j = j.wrapping_add(4);
                }
                if gcl_rs_hw_pramin_flush(ops, ctx, qpc_freq) != 0 {
                    return -5;
                }
            }
        }
    }

    let addrs = [ap_addr0, ap_addr1];
    for idx in 0..2usize {
        let pa = unsafe { core::ptr::read(addrs.as_ptr().add(idx)) };
        let sel = ((pa & !0xf_ffffu64) >> 16) as u32;
        let off = GCL_APERTURE.wrapping_add((pa & 0xf_ffffu64) as u32);
        unsafe {
            ops_w32(ops_ref, ctx, GCL_WINDOW, sel);
            let mut j = 0u32;
            while j < (GCL_PG as u32) {
                let slot = saved.add(idx * (GCL_PG as usize) + (j as usize)) as *mut u32;
                if restore != 0 {
                    ops_w32(ops_ref, ctx, off.wrapping_add(j), core::ptr::read_unaligned(slot));
                } else {
                    core::ptr::write_unaligned(slot, ops_r32(ops_ref, ctx, off.wrapping_add(j)));
                }
                j = j.wrapping_add(4);
            }
            if restore != 0 {
                if gcl_rs_hw_pramin_flush(ops, ctx, qpc_freq) != 0 {
                    return -5;
                }
            } else {
                let mut j = 0u32;
                while j < (GCL_PG as u32) {
                    ops_w32(ops_ref, ctx, off.wrapping_add(j), 0);
                    j = j.wrapping_add(4);
                }
                if gcl_rs_hw_pramin_flush(ops, ctx, qpc_freq) != 0 {
                    return -5;
                }
            }
        }
    }

    if restore == 0 && ap_addr1 != 0 {
        for i in 1..=7u32 {
            let pa = ap_addr1.wrapping_add((i as u64).wrapping_mul(GCL_PG));
            let sel = ((pa & !0xf_ffffu64) >> 16) as u32;
            let off = GCL_APERTURE.wrapping_add((pa & 0xf_ffffu64) as u32);
            unsafe {
                ops_w32(ops_ref, ctx, GCL_WINDOW, sel);
                let mut j = 0u32;
                while j < (GCL_PG as u32) {
                    ops_w32(ops_ref, ctx, off.wrapping_add(j), 0);
                    j = j.wrapping_add(4);
                }
                if gcl_rs_hw_pramin_flush(ops, ctx, qpc_freq) != 0 {
                    return -5;
                }
            }
        }
    }

    unsafe { ops_w32(ops_ref, ctx, GCL_WINDOW, ap_saved) };
    0
}

/// Set up GSP-RM-safe direct BAR1 VRAM sliding window (`GclBar1SetupWindow`).
///
/// # Safety
/// `ops` and `out` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_bar1_setup_window(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    qpc_freq: u64,
    boot0: u32,
    vram_ready: u32,
    has_bar1: u32,
    bar1_len: u64,
    vram_bytes: u64,
    vram_free_base: u64,
    vram_free_limit: u64,
    span0_used: u32,
    span0_start: u64,
    span0_count: u64,
    out: *mut GclRsBar1SetupOut,
) -> u32 {
    if ops.is_null() || !ops.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let ops_ref = unsafe { &*ops };
    let mut res = GclRsBar1SetupOut::default();

    if vram_ready == 0 || has_bar1 == 0 || bar1_len < (4u64 << 20) || vram_bytes < (64u64 << 20) {
        res.diag = 1;
        unsafe { core::ptr::write(out, res) };
        return 0;
    }

    let blk_reg = unsafe { ops_r32(ops_ref, ctx, GCL_BAR1_BLOCK_REG) };
    let inst_pa = gcl_bar1_rebind_check(blk_reg, vram_bytes);
    if inst_pa == 0 {
        res.diag = ((blk_reg as u64) << 32) | 2;
        unsafe { core::ptr::write(out, res) };
        return 0;
    }

    let saved_win = unsafe { ops_r32(ops_ref, ctx, GCL_WINDOW) };
    if !pramin_valid_val(saved_win) {
        res.diag = 3;
        unsafe { core::ptr::write(out, res) };
        return 0;
    }

    let mut active = 0u32;
    'setup: {
        let lo = unsafe { pramin_r32(ops_ref, ctx, inst_pa.wrapping_add(0x200)) };
        let hi = unsafe { pramin_r32(ops_ref, ctx, inst_pa.wrapping_add(0x204)) };
        let root_pa = ((hi as u64) << 32) | ((lo as u64) & 0xffff_f000);
        let mut seq = GclBar1RebindSeq::default();
        if root_pa == 0
            || unsafe { gcl_bar1_rebind_seq(boot0, blk_reg, vram_bytes, root_pa, &mut seq) } == 0
        {
            res.diag = ((lo as u64) << 32) | 3;
            break 'setup;
        }

        let old_root = unsafe { pramin_r64(ops_ref, ctx, root_pa) };
        if (old_root as u32) == 0xffff_ffff || ((old_root >> 32) as u32) == 0xffff_ffff {
            res.diag = 4;
            break 'setup;
        }

        let mut plan = GclBar1Plan::default();
        if span0_used == 0
            || unsafe {
                gcl_bar1_plan(
                    bar1_len,
                    vram_bytes,
                    vram_free_base,
                    vram_free_limit,
                    span0_start,
                    span0_count,
                    &mut plan,
                )
            } == 0
        {
            res.diag = 5;
            break 'setup;
        }

        res.new_span_pages = plan.new_span_pages;
        res.new_free_limit = plan.new_free_limit;
        res.span_updated = 1;

        let mut cur_sel = 0xffff_ffffu32;
        let total_u64 = plan.total_pages.wrapping_mul(512);
        for i in 0..total_u64 {
            unsafe {
                pramin_w64_cached(
                    ops_ref,
                    ctx,
                    plan.pd2_pa.wrapping_add(i.wrapping_mul(8)),
                    0,
                    &mut cur_sel,
                );
            }
        }
        let n_leaves = plan.map_bytes >> 21;
        for i in 0..n_leaves {
            let pte = gcl_mmu_bar1_pte_vid(plan.map_base.wrapping_add(i << 21));
            let slot_off = gcl_bar1_pd0_slot_offset(i);
            unsafe {
                pramin_w64_cached(
                    ops_ref,
                    ctx,
                    plan.pd0_pa.wrapping_add(slot_off),
                    pte,
                    &mut cur_sel,
                );
            }
        }
        for i in 0..plan.n_pd0 {
            let pde = gcl_mmu_pde_vid(plan.pd0_pa.wrapping_add(i.wrapping_mul(GCL_PG)));
            unsafe {
                pramin_w64_cached(
                    ops_ref,
                    ctx,
                    plan.pd1_pa.wrapping_add(i.wrapping_mul(8)),
                    pde,
                    &mut cur_sel,
                );
            }
        }
        unsafe {
            pramin_w64_cached(
                ops_ref,
                ctx,
                plan.pd2_pa,
                gcl_mmu_pde_vid(plan.pd1_pa),
                &mut cur_sel,
            );
        }

        if unsafe { gcl_rs_hw_pramin_flush(ops, ctx, qpc_freq) } != 0 {
            res.diag = 7;
            break 'setup;
        }

        let new_root = gcl_mmu_pde_vid(plan.pd2_pa);
        if !unsafe {
            bar1_update_root(ops_ref, ctx, qpc_freq, boot0, vram_bytes, root_pa, new_root, blk_reg)
        } {
            let _ = unsafe {
                bar1_update_root(ops_ref, ctx, qpc_freq, boot0, vram_bytes, root_pa, old_root, blk_reg)
            };
            res.diag = 7;
            break 'setup;
        }

        // Bidirectional BAR1 <-> PRAMIN verification before publishing
        let got: u32;
        let back: u32;
        unsafe {
            pramin_w32(ops_ref, ctx, plan.map_base, 0x6a10_2b1a);
            pramin_w32(ops_ref, ctx, plan.map_base.wrapping_add(4), 0);
            let _ = gcl_rs_hw_pramin_flush(ops, ctx, qpc_freq);
            got = ops_bar1_r32(ops_ref, ctx, 0);
            ops_bar1_w32(ops_ref, ctx, 4, 0x51de_0ba1);
            let _ = ops_bar1_r32(ops_ref, ctx, 4);
            back = pramin_r32(ops_ref, ctx, plan.map_base.wrapping_add(4));
            pramin_w32(ops_ref, ctx, plan.map_base, 0);
            pramin_w32(ops_ref, ctx, plan.map_base.wrapping_add(4), 0);
            let _ = gcl_rs_hw_pramin_flush(ops, ctx, qpc_freq);
        }

        if got == 0x6a10_2b1a && back == 0x51de_0ba1 {
            res.mapped_base_pa = plan.map_base;
            res.mapped_bytes = plan.map_bytes;
            res.root_pa = root_pa;
            res.pd0_pa = plan.pd0_pa;
            res.saved_root = old_root;
            res.window_active = 1;
            res.diag = 0x100;
            active = 1;
        } else {
            let _ = unsafe {
                bar1_update_root(ops_ref, ctx, qpc_freq, boot0, vram_bytes, root_pa, old_root, blk_reg)
            };
            res.diag = ((got as u64) << 32) | (((back & 0xffff) as u64) << 16) | 8;
        }
    }

    unsafe {
        ops_w32(ops_ref, ctx, GCL_WINDOW, saved_win);
        let _ = ops_r32(ops_ref, ctx, GCL_WINDOW);
        core::ptr::write(out, res);
    }
    active
}

/// Restore original GSP-RM BAR1 root PDE (`GclBar1RestoreWindow`).
///
/// # Safety
/// `ops` must be a valid aligned pointer to `GclRsHwOps`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_bar1_restore_window(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    qpc_freq: u64,
    boot0: u32,
    vram_bytes: u64,
    root_pa: u64,
    saved_root: u64,
) {
    if ops.is_null() || !ops.is_aligned() || root_pa == 0 {
        return;
    }
    let ops_ref = unsafe { &*ops };
    let blk_reg = unsafe { ops_r32(ops_ref, ctx, GCL_BAR1_BLOCK_REG) };
    let saved_win = unsafe { ops_r32(ops_ref, ctx, GCL_WINDOW) };
    if pramin_valid_val(saved_win) {
        let _ = unsafe {
            bar1_update_root(ops_ref, ctx, qpc_freq, boot0, vram_bytes, root_pa, saved_root, blk_reg)
        };
        unsafe {
            ops_w32(ops_ref, ctx, GCL_WINDOW, saved_win);
            let _ = ops_r32(ops_ref, ctx, GCL_WINDOW);
        }
    }
}

/// Slide BAR1 2 MiB PD0 window under lock (`GclBar1SlideWindow`).
/// Returns `0` on failure, `1` if already mapped (no-op), `2` if slid and flushed.
///
/// # Safety
/// `ops` and `out_new_base` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_bar1_slide_window(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    qpc_freq: u64,
    boot0: u32,
    vram_bytes: u64,
    vram_free_limit: u64,
    root_pa: u64,
    pd0_pa: u64,
    cur_base: u64,
    map_bytes: u64,
    window_valid: u32,
    target_pa: u64,
    length: u64,
    out_new_base: *mut u64,
) -> u32 {
    if ops.is_null()
        || !ops.is_aligned()
        || out_new_base.is_null()
        || !out_new_base.is_aligned()
        || pd0_pa == 0
        || map_bytes == 0
    {
        return 0;
    }
    let ops_ref = unsafe { &*ops };
    let slot_count = (map_bytes >> 21) as u32;
    let force_all = if window_valid != 0 { 0u32 } else { 1u32 };
    let mut new_base = 0u64;
    if unsafe { gcl_bar1_slide_base(cur_base, map_bytes, vram_free_limit, target_pa, length, &mut new_base) }
        == 0
    {
        return 0;
    }
    let mut dirty_start = 0u32;
    let mut dirty_count = 0u32;
    if unsafe {
        gcl_rs_bar1_diff_slide_range(
            cur_base,
            new_base,
            slot_count,
            force_all,
            &mut dirty_start,
            &mut dirty_count,
        )
    } == 0
        || dirty_count == 0
    {
        return 1;
    }

    let saved_win = unsafe { ops_r32(ops_ref, ctx, GCL_WINDOW) };
    if !pramin_valid_val(saved_win) {
        return 0;
    }

    let mut written = 0u32;
    let mut cur_sel = 0xffff_ffffu32;
    for i in 0..dirty_count {
        let slot_idx = dirty_start.wrapping_add(i);
        let old_slot_pa = cur_base.wrapping_add((slot_idx as u64) << 21);
        let new_slot_pa = new_base.wrapping_add((slot_idx as u64) << 21);
        if gcl_rs_bar1_slot_needs_write(old_slot_pa, new_slot_pa, force_all) != 0 {
            let pte = gcl_mmu_bar1_pte_vid(new_slot_pa);
            let slot_off = gcl_bar1_pd0_slot_offset(slot_idx as u64);
            unsafe {
                pramin_w64_cached(
                    ops_ref,
                    ctx,
                    pd0_pa.wrapping_add(slot_off),
                    pte,
                    &mut cur_sel,
                );
            }
            written = written.wrapping_add(1);
        }
    }

    if written > 0 {
        unsafe {
            let _ = gcl_rs_hw_pramin_flush(ops, ctx, qpc_freq);
            let blk_reg = ops_r32(ops_ref, ctx, GCL_BAR1_BLOCK_REG);
            let _ = gcl_rs_hw_tlb_invalidate(ops, ctx, root_pa, boot0, 1, blk_reg, vram_bytes);
        }
    }

    unsafe {
        ops_w32(ops_ref, ctx, GCL_WINDOW, saved_win);
        let _ = ops_r32(ops_ref, ctx, GCL_WINDOW);
        core::ptr::write(out_new_base, new_base);
    }
    2
}

/// Decode GSP-RM `GclWinGrEvent(phase, runlist)` event, updating `vm_words[43..64]` directly
/// and emitting structured channel/engine patches.
///
/// # Safety
/// `vm_words` (if non-null) must point to `vm_words_len` writable `u32` elements; `out_patch`
/// must be a valid aligned writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_decode_gr_event(
    phase: u32,
    runlist: u32,
    ap_addr1: u64,
    vm_words: *mut u32,
    vm_words_len: u32,
    out_patch: *mut GclRsGrEventPatch,
) -> i32 {
    if out_patch.is_null() || !out_patch.is_aligned() {
        return GCL_RS_GREV_UNKNOWN;
    }
    let mut patch = GclRsGrEventPatch::default();
    let set_vm = |idx: u32, val: u32| {
        if !vm_words.is_null() && idx < vm_words_len {
            unsafe { core::ptr::write(vm_words.add(idx as usize), val) };
        }
    };
    let inc_vm = |idx: u32| {
        if !vm_words.is_null() && idx < vm_words_len {
            unsafe {
                let p = vm_words.add(idx as usize);
                core::ptr::write(p, core::ptr::read(p).wrapping_add(1));
            }
        }
    };

    let action = match phase {
        5 => GCL_RS_GREV_PHASE5_RESTORE,
        10 => GCL_RS_GREV_PHASE10_READY,
        29 => GCL_RS_GREV_PHASE29_WAIT,
        13 => {
            patch.mask = GCL_RS_GREV_F_GR_DISABLED;
            GCL_RS_GREV_HANDLED
        }
        17 => {
            patch.mask = GCL_RS_GREV_F_CE_READY;
            patch.db_or_ce = runlist;
            GCL_RS_GREV_HANDLED
        }
        18 => {
            set_vm(43, runlist);
            GCL_RS_GREV_HANDLED
        }
        19 => {
            set_vm(44, runlist);
            GCL_RS_GREV_HANDLED
        }
        20 => {
            patch.mask = GCL_RS_GREV_F_CE2_INIT;
            patch.runlist = runlist & 0xff;
            patch.inst_or_idx = (runlist >> 8) & 0xff;
            patch.cls_or_chid = (runlist >> 16) & 0xffff;
            patch.ce2_userd_pa = ap_addr1.wrapping_add(8192);
            GCL_RS_GREV_HANDLED
        }
        21 => {
            set_vm(45, runlist);
            GCL_RS_GREV_HANDLED
        }
        22 => {
            patch.mask = GCL_RS_GREV_F_CE2_DB;
            patch.db_or_ce = runlist;
            GCL_RS_GREV_HANDLED
        }
        23 => {
            patch.mask = GCL_RS_GREV_F_NVDEC_INFO;
            patch.runlist = runlist & 0xff;
            patch.inst_or_idx = (runlist >> 8) & 0xff;
            patch.cls_or_chid = (runlist >> 16) & 0xffff;
            GCL_RS_GREV_HANDLED
        }
        24 => {
            patch.mask = GCL_RS_GREV_F_NVDEC_DB;
            patch.db_or_ce = runlist;
            GCL_RS_GREV_HANDLED
        }
        25 => {
            patch.mask = GCL_RS_GREV_F_NVENC_INFO;
            patch.runlist = runlist & 0xff;
            patch.inst_or_idx = (runlist >> 8) & 0xff;
            patch.cls_or_chid = (runlist >> 16) & 0xffff;
            GCL_RS_GREV_HANDLED
        }
        26 => {
            patch.mask = GCL_RS_GREV_F_NVENC_DB;
            patch.db_or_ce = runlist;
            GCL_RS_GREV_HANDLED
        }
        27 => {
            inc_vm(46);
            set_vm(47, runlist);
            GCL_RS_GREV_HANDLED
        }
        28 => {
            inc_vm(48);
            set_vm(49, runlist & 0xffff);
            set_vm(50, (runlist >> 16) & 0xffff);
            GCL_RS_GREV_HANDLED
        }
        30..=42 => {
            set_vm(51 + (phase - 30), runlist);
            GCL_RS_GREV_HANDLED
        }
        _ => GCL_RS_GREV_UNKNOWN,
    };

    unsafe { core::ptr::write(out_patch, patch) };
    action
}

/// Capture MMU fault, PGRAPH interrupt/status, GPFIFO ring, and pushbuffer hang diagnostics
/// (`GclCaptureHangDiag`).
///
/// # Safety
/// All non-null output arrays must have the documented lengths (`hang_diag[16]`, `hang_mmu[24]`,
/// `hang_ring[3]`, `hang_push[8]`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_capture_hang_diag(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    inp: *const GclRsHangDiagIn,
    hang_diag: *mut u32,
    hang_mmu: *mut u32,
    hang_ring: *mut u64,
    hang_push: *mut u32,
    out_last_window: *mut u32,
    out_pending_sem: *mut u64,
) {
    if ops.is_null()
        || !ops.is_aligned()
        || inp.is_null()
        || !inp.is_aligned()
        || hang_diag.is_null()
        || hang_mmu.is_null()
    {
        return;
    }
    let ops_ref = unsafe { &*ops };
    let d = unsafe { &*inp };
    let mut sel_userd = 0u32;
    let mut off_userd = 0u32;
    unsafe {
        gcl_rs_pkt_pramin_window(d.ap_addr1, GCL_APERTURE, &mut sel_userd, &mut off_userd);
    }

    let mut last_win = d.last_window;
    let mut gp_get = 0u32;
    let mut gp_put = 0u32;

    if d.bar0_len >= 0x41_0000 {
        unsafe {
            if last_win != sel_userd {
                ops_w32(ops_ref, ctx, GCL_WINDOW, sel_userd);
                last_win = sel_userd;
            }
            gp_get = ops_r32(ops_ref, ctx, off_userd.wrapping_add(GCL_GP_GET));
            gp_put = ops_r32(ops_ref, ctx, off_userd.wrapping_add(GCL_GP_PUT));
            core::ptr::write(hang_diag.add(0), ops_r32(ops_ref, ctx, 0x10_0cf8));
            core::ptr::write(hang_diag.add(1), ops_r32(ops_ref, ctx, 0x10_0e30));
            core::ptr::write(hang_diag.add(2), ops_r32(ops_ref, ctx, 0x10_0e2c));
            core::ptr::write(hang_diag.add(3), ops_r32(ops_ref, ctx, 0x10_0e24));
            core::ptr::write(hang_diag.add(4), ops_r32(ops_ref, ctx, 0x10_0e28));
            core::ptr::write(hang_diag.add(5), ops_r32(ops_ref, ctx, 0x10_0e34));
            core::ptr::write(hang_diag.add(6), ops_r32(ops_ref, ctx, 0x40_0100));
            core::ptr::write(hang_diag.add(7), ops_r32(ops_ref, ctx, 0x40_0700));
            for mi in 0..16u32 {
                core::ptr::write(
                    hang_mmu.add(mi as usize),
                    ops_r32(ops_ref, ctx, 0x10_0e20u32.wrapping_add(mi.wrapping_mul(4))),
                );
            }
            for mi in 0..8u32 {
                core::ptr::write(
                    hang_mmu.add(16 + mi as usize),
                    ops_r32(ops_ref, ctx, 0x10_0cf0u32.wrapping_add(mi.wrapping_mul(4))),
                );
            }
        }
    }

    unsafe {
        core::ptr::write(hang_diag.add(8), d.wait_tag);
        core::ptr::write(hang_diag.add(9), d.sem_val);
        core::ptr::write(
            hang_diag.add(10),
            (gp_get & 0xffff) | ((gp_put & 0xffff) << 16),
        );
        core::ptr::write(
            hang_diag.add(11),
            (d.hw_put & 0xffff) | ((d.last_graph_handle & 0xffff) << 16),
        );
        core::ptr::write(hang_diag.add(12), d.bank_tag_0);
        core::ptr::write(hang_diag.add(13), d.bank_tag_1);
        core::ptr::write(hang_diag.add(14), d.ce2_pending_tag);
        core::ptr::write(hang_diag.add(15), d.ce2_sem_val);
        if !out_last_window.is_null() && out_last_window.is_aligned() {
            core::ptr::write(out_last_window, last_win);
        }
        if !out_pending_sem.is_null() && out_pending_sem.is_aligned() {
            core::ptr::write(out_pending_sem, ((gp_get as u64) << 32) | (d.sem_val as u64));
        }
    }

    if !d.image_ring_ptr.is_null() && !hang_ring.is_null() {
        let gi = (gp_get & 511) as usize;
        let r0 = unsafe { core::ptr::read(d.image_ring_ptr.add((gi + 511) & 511)) };
        let r1 = unsafe { core::ptr::read(d.image_ring_ptr.add(gi)) };
        let r2 = unsafe { core::ptr::read(d.image_ring_ptr.add((gi + 1) & 511)) };
        unsafe {
            core::ptr::write(hang_ring.add(0), r0);
            core::ptr::write(hang_ring.add(1), r1);
            core::ptr::write(hang_ring.add(2), r2);
        }
        if !hang_push.is_null() {
            for k in 0..8usize {
                unsafe { core::ptr::write(hang_push.add(k), 0) };
            }
            if !d.kernel_push_ptr.is_null() {
                let target_ring = if gp_get == gp_put { r0 } else { r1 };
                let pva = target_ring & 0x0000_00ff_ffff_ffffu64;
                let pbase = GCL_CTRL_VA_BASE.wrapping_add(208 * GCL_PG);
                let pend = pbase.wrapping_add((d.batch_slots as u64).wrapping_mul(GCL_PG));
                if pva >= pbase && pva.wrapping_add(32) <= pend {
                    let byte_off = (pva - pbase) as usize;
                    for k in 0..8usize {
                        let w = unsafe {
                            core::ptr::read_unaligned(
                                d.kernel_push_ptr.add(byte_off + k * 4) as *const u32,
                            )
                        };
                        unsafe { core::ptr::write(hang_push.add(k), w) };
                    }
                }
            }
        }
    }
}

/// Spin-then-yield semaphore poll (`*sem >= tag` with signed wraparound).
/// Returns `1` if reached, `0` on timeout.
///
/// # Safety
/// `ops` and `sem_ptr` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_wait_sem(
    ops: *const GclRsHwOps,
    sem_ptr: *const u32,
    tag: u32,
    qpc_freq: u64,
    timeout_us: u64,
    spin_us: u64,
    allow_sleep: u32,
) -> u32 {
    if ops.is_null() || !ops.is_aligned() || sem_ptr.is_null() || !sem_ptr.is_aligned() {
        return 0;
    }
    let ops_ref = unsafe { &*ops };
    let freq = if qpc_freq != 0 { qpc_freq } else { 10_000_000 };
    let timeout_ticks = freq.saturating_mul(timeout_us) / 1_000_000;
    let timeout_ticks = if timeout_ticks == 0 { 1 } else { timeout_ticks };
    let spin_ticks = freq.saturating_mul(spin_us) / 1_000_000;

    let mut t0 = 0u64;
    let mut deadline = 0u64;
    let mut spins = 0u32;
    let mut yielding = false;

    loop {
        let cur = unsafe { core::ptr::read_volatile(sem_ptr) };
        if (cur.wrapping_sub(tag) as i32) >= 0 {
            return 1;
        }
        spins = spins.wrapping_add(1);
        if yielding || (spins & 255) == 0 {
            let now = unsafe { ops_qpc(ops_ref) };
            if t0 == 0 {
                t0 = now;
                deadline = now.wrapping_add(timeout_ticks);
            } else if now >= deadline {
                let final_cur = unsafe { core::ptr::read_volatile(sem_ptr) };
                return u32::from((final_cur.wrapping_sub(tag) as i32) >= 0);
            }
            if !yielding && now.wrapping_sub(t0) >= spin_ticks {
                yielding = true;
            }
            if yielding {
                if allow_sleep != 0 {
                    unsafe { ops_delay(ops_ref, 100, 1) };
                } else {
                    unsafe { ops_delay(ops_ref, 5, 0) };
                }
            } else {
                unsafe { ops_yield(ops_ref) };
            }
        } else {
            unsafe { ops_yield(ops_ref) };
        }
    }
}

/// Calibrate/ping NVDEC or NVENC media channel via C56F host `SEM_EXECUTE` (`GclHwMediaPing`).
/// Returns `0` on success, `-110` on timeout, `-22` on invalid args.
///
/// # Safety
/// `ops` and `io` must be valid aligned pointers with live DMA buffers in `io`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_media_ping(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    io: *mut GclRsMediaChanIo,
    out_tag: *mut u32,
    out_db: *mut u32,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() || io.is_null() || !io.is_aligned() {
        return -22;
    }
    let ops_ref = unsafe { &*ops };
    let m = unsafe { &mut *io };
    if m.sem_ptr.is_null() || m.ring_ptr.is_null() || m.push_ptr.is_null() {
        return -22;
    }

    if m.userd_pa == 0 {
        m.userd_pa = m.ap_addr1.wrapping_add(if m.is_enc != 0 { 24576 } else { 16384 });
    }
    let mut sel_userd = 0u32;
    let mut off_userd = 0u32;
    unsafe { gcl_rs_pkt_pramin_window(m.userd_pa, GCL_APERTURE, &mut sel_userd, &mut off_userd) };

    m.next_tag = m.next_tag.wrapping_add(1);
    if m.next_tag == 0 {
        m.next_tag = 1;
        unsafe { core::ptr::write_volatile(m.sem_ptr, 0) };
    }
    let tag = m.next_tag;
    let va_push = GCL_CTRL_VA_BASE.wrapping_add((if m.is_enc != 0 { 229 } else { 228 }) * GCL_PG);
    let sem_off = if m.is_enc != 0 { 0x3e0u64 } else { 0x3c0u64 };
    let va_sem = GCL_CTRL_VA_BASE.wrapping_add(12 * GCL_PG).wrapping_add(sem_off);

    let nw = unsafe {
        gcl_rs_pkt_media_submit_pb(m.push_ptr, 64, core::ptr::null(), 0, va_sem, tag, 0x0010_0001)
    };
    let next_put = unsafe { gcl_rs_pkt_gpfifo_push(m.ring_ptr, 512, m.put_val, va_push, nw, 0) };

    if m.tlb_dirty != 0 {
        let _ = unsafe { gcl_rs_hw_tlb_invalidate(ops, ctx, m.image_pa, m.boot0, 0, 0, 0) };
        m.tlb_dirty = 0;
    }
    unsafe {
        ops_mb(ops_ref);
        if m.last_window != sel_userd {
            ops_w32(ops_ref, ctx, GCL_WINDOW, sel_userd);
            m.last_window = sel_userd;
        }
    }

    if (m.db_val & 0x8000_0000) == 0 {
        let uoffs = [0u32, 512u32];
        let mut found = false;
        let _ = unsafe { gcl_rs_hw_tlb_invalidate(ops, ctx, m.image_pa, m.boot0, 0, 0, 0) };
        for ui in 0..2usize {
            let uo = unsafe { core::ptr::read(uoffs.as_ptr().add(ui)) };
            unsafe {
                ops_w32(ops_ref, ctx, off_userd.wrapping_add(uo).wrapping_add(GCL_GP_PUT), next_put);
                let _ = ops_r32(ops_ref, ctx, off_userd.wrapping_add(uo).wrapping_add(GCL_GP_PUT));
                ops_mb(ops_ref);
            }
            for ci in 0..8u32 {
                let tok = (m.runlist << 16) | ci;
                unsafe { ops_w32(ops_ref, ctx, GCL_DOORBELL, tok) };
                if unsafe {
                    gcl_rs_hw_wait_sem(ops, m.sem_ptr, tag, m.qpc_freq, 7500, 500, m.allow_sleep)
                } != 0
                {
                    m.userd_pa = m.userd_pa.wrapping_add(uo as u64);
                    m.db_val = 0x8000_0000 | tok;
                    found = true;
                    break;
                }
            }
            if found {
                break;
            }
            unsafe {
                let gget = ops_r32(ops_ref, ctx, off_userd.wrapping_add(uo).wrapping_add(GCL_GP_GET));
                let gput = ops_r32(ops_ref, ctx, off_userd.wrapping_add(uo).wrapping_add(GCL_GP_PUT));
                let cur_sem = core::ptr::read_volatile(m.sem_ptr);
                if !out_db.is_null() && out_db.is_aligned() && ui == 0 {
                    let diag = ((m.runlist & 0xff) << 24)
                        | ((gput & 0xff) << 16)
                        | ((gget & 0xff) << 8)
                        | (cur_sem & 0xff);
                    core::ptr::write(out_db, diag);
                }
                ops_w32(ops_ref, ctx, off_userd.wrapping_add(uo).wrapping_add(GCL_GP_PUT), 0);
            }
        }
        m.put_val = next_put;
        unsafe {
            if !out_tag.is_null() && out_tag.is_aligned() {
                core::ptr::write(out_tag, core::ptr::read_volatile(m.sem_ptr));
            }
            if found && !out_db.is_null() && out_db.is_aligned() {
                core::ptr::write(out_db, m.db_val);
            }
        }
        return if found { 0 } else { -110 };
    }

    unsafe {
        ops_w32(ops_ref, ctx, off_userd.wrapping_add(GCL_GP_PUT), next_put);
        ops_mb(ops_ref);
        ops_w32(ops_ref, ctx, GCL_DOORBELL, m.db_val & 0x7fff_ffff);
    }
    m.put_val = next_put;
    let ok = unsafe {
        gcl_rs_hw_wait_sem(ops, m.sem_ptr, tag, m.qpc_freq, 250_000, 500, m.allow_sleep)
    };
    unsafe {
        if !out_tag.is_null() && out_tag.is_aligned() {
            core::ptr::write(out_tag, core::ptr::read_volatile(m.sem_ptr));
        }
        if !out_db.is_null() && out_db.is_aligned() {
            core::ptr::write(out_db, m.db_val);
        }
    }
    if ok != 0 { 0 } else { -110 }
}

/// Submit NVDEC/NVENC pushbuffer words with host-coherent completion semaphore & diagnostics
/// (`GclHwMediaSubmit`). Returns `0` on success, `-110` on timeout, `-22` on invalid args.
///
/// # Safety
/// `ops`, `io`, and `words` (`word_count` u32s) must be valid pointers; `out_diag` if non-null
/// must point to 4 writable `u64`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_media_submit(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    io: *mut GclRsMediaChanIo,
    words: *const u32,
    word_count: u32,
    out_tag: *mut u32,
    out_diag: *mut u64,
) -> i32 {
    if ops.is_null()
        || !ops.is_aligned()
        || io.is_null()
        || !io.is_aligned()
        || words.is_null()
        || word_count == 0
        || word_count > 512
    {
        return -22;
    }
    let ops_ref = unsafe { &*ops };
    let m = unsafe { &mut *io };
    if m.sem_ptr.is_null() || m.ring_ptr.is_null() || m.push_ptr.is_null() {
        return -22;
    }

    let mut sel_userd = 0u32;
    let mut off_userd = 0u32;
    unsafe { gcl_rs_pkt_pramin_window(m.userd_pa, GCL_APERTURE, &mut sel_userd, &mut off_userd) };

    m.next_tag = m.next_tag.wrapping_add(1);
    if m.next_tag == 0 {
        m.next_tag = 1;
        unsafe { core::ptr::write_volatile(m.sem_ptr, 0) };
    }
    let tag = m.next_tag;
    let va_push = GCL_CTRL_VA_BASE.wrapping_add((if m.is_enc != 0 { 229 } else { 228 }) * GCL_PG);
    let sem_off = if m.is_enc != 0 { 0x3e0u64 } else { 0x3c0u64 };
    let va_sem = GCL_CTRL_VA_BASE.wrapping_add(12 * GCL_PG).wrapping_add(sem_off);
    let sem_flags = if m.media_mode == 1 { 0x0000_0001u32 } else { 0x0010_0001u32 };

    let nw = unsafe {
        gcl_rs_pkt_media_submit_pb(m.push_ptr, 520, words, word_count, va_sem, tag, sem_flags)
    };
    let next_put = unsafe { gcl_rs_pkt_gpfifo_push(m.ring_ptr, 512, m.put_val, va_push, nw, 0) };

    if m.tlb_dirty != 0 {
        let _ = unsafe { gcl_rs_hw_tlb_invalidate(ops, ctx, m.image_pa, m.boot0, 0, 0, 0) };
        m.tlb_dirty = 0;
    }
    unsafe {
        ops_mb(ops_ref);
        if m.last_window != sel_userd {
            ops_w32(ops_ref, ctx, GCL_WINDOW, sel_userd);
            m.last_window = sel_userd;
        }
        ops_w32(ops_ref, ctx, off_userd.wrapping_add(GCL_GP_PUT), next_put);
        ops_mb(ops_ref);
        ops_w32(ops_ref, ctx, GCL_DOORBELL, m.db_val & 0x7fff_ffff);
    }
    m.put_val = next_put;

    let flc_base = if m.is_enc != 0 { 0x001c_8000u32 } else { 0x0084_8000u32 };
    if unsafe { gcl_rs_hw_wait_sem(ops, m.sem_ptr, tag, m.qpc_freq, 500_000, 500, m.allow_sleep) }
        != 0
    {
        unsafe {
            if !out_tag.is_null() && out_tag.is_aligned() {
                core::ptr::write(out_tag, core::ptr::read_volatile(m.sem_ptr));
            }
            if !out_diag.is_null() && out_diag.is_aligned() && m.media_mode == 1 {
                ops_delay(ops_ref, 5000, m.allow_sleep);
                let gget = ops_r32(ops_ref, ctx, off_userd.wrapping_add(GCL_GP_GET));
                let gput = ops_r32(ops_ref, ctx, off_userd.wrapping_add(GCL_GP_PUT));
                core::ptr::write(out_diag.add(0), ((gget as u64) << 32) | (gput as u64));
                core::ptr::write(
                    out_diag.add(1),
                    ((ops_r32(ops_ref, ctx, 0x00_0200) as u64) << 32)
                        | (ops_r32(ops_ref, ctx, 0x00_0600) as u64),
                );
                core::ptr::write(
                    out_diag.add(2),
                    ((ops_r32(ops_ref, ctx, flc_base + 0x040) as u64) << 32)
                        | (ops_r32(ops_ref, ctx, flc_base + 0x104) as u64),
                );
                core::ptr::write(
                    out_diag.add(3),
                    ((ops_r32(ops_ref, ctx, flc_base + 0x100) as u64) << 32)
                        | (ops_r32(ops_ref, ctx, flc_base + 0x008) as u64),
                );
            }
        }
        return 0;
    }

    unsafe {
        if !out_tag.is_null() && out_tag.is_aligned() {
            core::ptr::write(out_tag, core::ptr::read_volatile(m.sem_ptr));
        }
        if !out_diag.is_null() && out_diag.is_aligned() {
            if m.media_mode == 3 && !m.lib_cpu.is_null() && !m.vm_words.is_null() && m.vm_words_len >= 51
            {
                let msg_q = m.lib_cpu.add((115 * GCL_PG) as usize);
                let msg_w = core::ptr::read_volatile(msg_q.add(16) as *const u32);
                let msg_r = core::ptr::read_volatile(msg_q.add(32) as *const u32);
                let w46 = core::ptr::read(m.vm_words.add(46));
                let w47 = core::ptr::read(m.vm_words.add(47));
                let w48 = core::ptr::read(m.vm_words.add(48));
                let w49 = core::ptr::read(m.vm_words.add(49));
                let w50 = core::ptr::read(m.vm_words.add(50));
                core::ptr::write(out_diag.add(0), ((msg_w as u64) << 32) | (msg_r as u64));
                core::ptr::write(out_diag.add(1), ((w47 as u64) << 32) | (w46 as u64));
                core::ptr::write(out_diag.add(2), ((w49 as u64) << 32) | (w48 as u64));
                core::ptr::write(out_diag.add(3), w50 as u64);
            } else if m.media_mode == 2 && !m.lib_cpu.is_null() {
                let msg_q = m.lib_cpu.add((115 * GCL_PG) as usize);
                let msg_w = core::ptr::read_volatile(msg_q.add(16) as *const u32);
                let msg_r = core::ptr::read_volatile(msg_q.add(32) as *const u32);
                let last = msg_w.wrapping_add(62) % 63;
                let sl = msg_q.add(((1 + last) as usize) * (GCL_PG as usize)) as *const u32;
                let s14 = core::ptr::read_unaligned(sl.add(14));
                let s15 = core::ptr::read_unaligned(sl.add(15));
                let s20 = core::ptr::read_unaligned(sl.add(20));
                let s21 = core::ptr::read_unaligned(sl.add(21));
                let s22 = core::ptr::read_unaligned(sl.add(22));
                let s23 = core::ptr::read_unaligned(sl.add(23));
                core::ptr::write(out_diag.add(0), ((msg_w as u64) << 32) | (msg_r as u64));
                core::ptr::write(out_diag.add(1), ((s14 as u64) << 32) | (s15 as u64));
                core::ptr::write(out_diag.add(2), ((s20 as u64) << 32) | (s21 as u64));
                core::ptr::write(out_diag.add(3), ((s22 as u64) << 32) | (s23 as u64));
            } else {
                let gp_get = ops_r32(ops_ref, ctx, off_userd.wrapping_add(GCL_GP_GET));
                let gp_put = ops_r32(ops_ref, ctx, off_userd.wrapping_add(GCL_GP_PUT));
                let mut flc_cpu = ops_r32(ops_ref, ctx, flc_base + 0x100);
                let mut flc_mbox0 = ops_r32(ops_ref, ctx, flc_base + 0x040);
                let mut flc_bootv = ops_r32(ops_ref, ctx, flc_base + 0x104);
                let pmc_en = ops_r32(ops_ref, ctx, 0x00_0200);
                let pmc_dev = ops_r32(ops_ref, ctx, 0x00_0600);
                let mut dec_probe = 0u32;
                if m.is_enc == 0 {
                    let bases: [u32; 6] = [
                        0x84_8000, 0x84_c000, 0x83_8000, 0x82_0000, 0x1c_0000, 0x1c_4000,
                    ];
                    for bi in 0..6usize {
                        let b = core::ptr::read(bases.as_ptr().add(bi));
                        let v = ops_r32(ops_ref, ctx, b + 0x100);
                        if (v & 0xffff_0000) != 0xbadf_0000 {
                            dec_probe = (b & 0x00ff_f000) | (v & 0x0000_0fff);
                            flc_cpu = v;
                            flc_mbox0 = ops_r32(ops_ref, ctx, b + 0x040);
                            flc_bootv = ops_r32(ops_ref, ctx, b + 0x104);
                            break;
                        }
                    }
                }
                core::ptr::write(out_diag.add(0), ((gp_get as u64) << 32) | (gp_put as u64));
                core::ptr::write(out_diag.add(1), ((pmc_en as u64) << 32) | (pmc_dev as u64));
                core::ptr::write(out_diag.add(2), ((flc_mbox0 as u64) << 32) | (flc_bootv as u64));
                core::ptr::write(out_diag.add(3), ((flc_cpu as u64) << 32) | (dec_probe as u64));
            }
        }
    }
    -110
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockHw {
        regs: std::collections::HashMap<u32, u32>,
        pci: [u8; 256],
        flr_triggered: bool,
        bar1_0: u32,
        bar1_4: u32,
    }

    impl MockHw {
        fn new() -> Self {
            Self {
                regs: std::collections::HashMap::new(),
                pci: [0u8; 256],
                flr_triggered: false,
                bar1_0: 0,
                bar1_4: 0,
            }
        }
    }

    unsafe extern "C" fn mock_r32(ctx: *mut c_void, off: u32) -> u32 {
        let hw = unsafe { &*(ctx as *const MockHw) };
        *hw.regs.get(&off).unwrap_or(&0)
    }

    unsafe extern "C" fn mock_w32(ctx: *mut c_void, off: u32, val: u32) {
        let hw = unsafe { &mut *(ctx as *mut MockHw) };
        if off == GCL_PFLUSH {
            // Immediately clear pending bit 1
            hw.regs.insert(off, 0);
        } else if off == GCL_INV_CMD {
            // Immediately clear busy bit 31
            hw.regs.insert(off, val & 0x7fff_ffff);
        } else {
            hw.regs.insert(off, val);
        }
    }

    unsafe extern "C" fn mock_bar1_r32(ctx: *mut c_void, off: u32) -> u32 {
        let hw = unsafe { &*(ctx as *const MockHw) };
        if off == 0 { hw.bar1_0 } else { hw.bar1_4 }
    }

    unsafe extern "C" fn mock_bar1_w32(ctx: *mut c_void, off: u32, val: u32) {
        let hw = unsafe { &mut *(ctx as *mut MockHw) };
        if off == 0 {
            hw.bar1_0 = val;
        } else {
            hw.bar1_4 = val;
        }
    }

    unsafe extern "C" fn mock_pci_rw(
        ctx: *mut c_void,
        is_write: u32,
        off: u32,
        buf: *mut u8,
        len: u32,
    ) -> u32 {
        let hw = unsafe { &mut *(ctx as *mut MockHw) };
        let start = off as usize;
        let n = len as usize;
        if start + n > hw.pci.len() {
            return 0;
        }
        if is_write != 0 {
            for i in 0..n {
                hw.pci[start + i] = unsafe { *buf.add(i) };
            }
            if off == 0x68 && n == 2 && (hw.pci[0x69] & 0x80) != 0 {
                hw.flr_triggered = true;
            }
        } else {
            for i in 0..n {
                unsafe { *buf.add(i) = hw.pci[start + i] };
            }
        }
        len
    }

    unsafe extern "C" fn mock_qpc() -> u64 {
        1_000_000
    }

    unsafe extern "C" fn mock_delay(_us: u32, _allow_sleep: u32) {}
    unsafe extern "C" fn mock_barrier_yield(_op: u32) {}

    fn mock_ops() -> GclRsHwOps {
        GclRsHwOps {
            mmio_r32: Some(mock_r32),
            mmio_w32: Some(mock_w32),
            bar1_r32: Some(mock_bar1_r32),
            bar1_w32: Some(mock_bar1_w32),
            pci_cfg_rw: Some(mock_pci_rw),
            qpc_now: Some(mock_qpc),
            delay_us: Some(mock_delay),
            barrier_yield: Some(mock_barrier_yield),
        }
    }

    #[test]
    fn arch_info_universal_turing_to_blackwell() {
        let cases = [
            (0x1620_00a1u32, GCL_RS_ARCH_TURING, 0xc5c0u32, 0xc5b5u32, 0u32),
            (0x1720_00a1u32, GCL_RS_ARCH_AMPERE, 0xc7c0u32, 0xc7b5u32, 1u32),
            (0x1800_00a1u32, GCL_RS_ARCH_HOPPER, 0xcbc0u32, 0xc8b5u32, 0u32),
            (0x1920_00a1u32, GCL_RS_ARCH_ADA, 0xc9c0u32, 0xc7b5u32, 0u32),
            (0x1a00_00a1u32, GCL_RS_ARCH_BLACKWELL, 0xcdc0u32, 0xc9b5u32, 0u32),
        ];
        for (boot0, exp_arch, exp_comp, exp_copy, exp_amp) in cases {
            let mut info = GclRsArchInfo::default();
            assert_eq!(unsafe { gcl_rs_hw_arch_info(boot0, &mut info) }, 1);
            assert_eq!(info.arch_id, exp_arch);
            assert_eq!(info.compute_class, exp_comp);
            assert_eq!(info.copy_class, exp_copy);
            assert_eq!(info.is_ampere_ga10x, exp_amp);
        }
    }

    #[test]
    fn pci_flr_and_tpc_and_pramin_flush() {
        let mut hw = MockHw::new();
        hw.regs.insert(0x0, 0x1720_00a1);
        hw.regs.insert(0x11_83a4, 0x6000);
        hw.regs.insert(0x02_2430, 7);
        hw.regs.insert(0x02_2434, 6);
        hw.pci[6] = 0x10; // cap list present
        hw.pci[0x34] = 0x60;
        hw.pci[0x60] = 0x10; // PCIe cap ID
        hw.pci[0x61] = 0x00;
        let ops = mock_ops();
        let ctx = (&mut hw as *mut MockHw) as *mut c_void;
        unsafe {
            assert_eq!(gcl_rs_hw_query_total_tpcs(&ops, ctx, 0x100_0000), 42);
            gcl_rs_hw_pci_flr(&ops, ctx, 0x1720_00a1);
            assert!(hw.flr_triggered);
            assert_eq!(gcl_rs_hw_pramin_flush(&ops, ctx, 10_000_000), 0);
            assert_eq!(
                gcl_rs_hw_tlb_invalidate(&ops, ctx, 0x1000_0000, 0x1720_00a1, 0, 0, 0),
                1
            );
        }
    }

    #[test]
    fn gr_event_decoder_all_phases() {
        let mut vm = [0u32; 64];
        let mut patch = GclRsGrEventPatch::default();
        unsafe {
            assert_eq!(
                gcl_rs_hw_decode_gr_event(20, 0x0003_0201, 0x5000_0000, vm.as_mut_ptr(), 64, &mut patch),
                GCL_RS_GREV_HANDLED
            );
            assert_eq!(patch.mask, GCL_RS_GREV_F_CE2_INIT);
            assert_eq!(patch.runlist, 1);
            assert_eq!(patch.inst_or_idx, 2);
            assert_eq!(patch.cls_or_chid, 3);
            assert_eq!(patch.ce2_userd_pa, 0x5000_2000);

            assert_eq!(
                gcl_rs_hw_decode_gr_event(23, 0xc7b0_0104, 0, vm.as_mut_ptr(), 64, &mut patch),
                GCL_RS_GREV_HANDLED
            );
            assert_eq!(patch.mask, GCL_RS_GREV_F_NVDEC_INFO);
            assert_eq!(patch.cls_or_chid, 0xc7b0);

            assert_eq!(
                gcl_rs_hw_decode_gr_event(28, 0x0007_001f, 0, vm.as_mut_ptr(), 64, &mut patch),
                GCL_RS_GREV_HANDLED
            );
            assert_eq!(vm[48], 1);
            assert_eq!(vm[49], 0x1f);
            assert_eq!(vm[50], 0x07);

            assert_eq!(
                gcl_rs_hw_decode_gr_event(35, 0xdead_beef, 0, vm.as_mut_ptr(), 64, &mut patch),
                GCL_RS_GREV_HANDLED
            );
            assert_eq!(vm[56], 0xdead_beef);

            assert_eq!(
                gcl_rs_hw_decode_gr_event(10, 0, 0, vm.as_mut_ptr(), 64, &mut patch),
                GCL_RS_GREV_PHASE10_READY
            );
            assert_eq!(
                gcl_rs_hw_decode_gr_event(999, 0, 0, vm.as_mut_ptr(), 64, &mut patch),
                GCL_RS_GREV_UNKNOWN
            );
        }
    }

    #[test]
    fn hang_diag_and_sem_wait_and_media_ping() {
        let mut hw = MockHw::new();
        hw.regs.insert(0x40_0100, 0x1234);
        hw.regs.insert(0x40_0700, 0x5678);
        let ops = mock_ops();
        let ctx = (&mut hw as *mut MockHw) as *mut c_void;

        let ring = [0x80_404d_0000u64; 512];
        let push = [0x55u8; 4096 * 2];
        let inp = GclRsHangDiagIn {
            bar0_len: 0x100_0000,
            ap_addr1: 0x20_0000,
            last_window: 0xffff_ffff,
            wait_tag: 7,
            sem_val: 6,
            hw_put: 12,
            last_graph_handle: 3,
            bank_tag_0: 5,
            bank_tag_1: 6,
            ce2_pending_tag: 2,
            ce2_sem_val: 1,
            batch_slots: 64,
            image_ring_ptr: ring.as_ptr(),
            kernel_push_ptr: push.as_ptr(),
        };
        let mut diag = [0u32; 16];
        let mut mmu = [0u32; 24];
        let mut hring = [0u64; 3];
        let mut hpush = [0u32; 8];
        let mut last_win = 0u32;
        let mut psem = 0u64;
        unsafe {
            gcl_rs_hw_capture_hang_diag(
                &ops,
                ctx,
                &inp,
                diag.as_mut_ptr(),
                mmu.as_mut_ptr(),
                hring.as_mut_ptr(),
                hpush.as_mut_ptr(),
                &mut last_win,
                &mut psem,
            );
        }
        assert_eq!(diag[6], 0x1234);
        assert_eq!(diag[7], 0x5678);
        assert_eq!(diag[8], 7);
        assert_eq!(diag[11], (12 & 0xffff) | (3 << 16));
        assert_eq!(hpush[0], 0x5555_5555);

        // Semaphore already reached
        let sem_val = 42u32;
        assert_eq!(
            unsafe { gcl_rs_hw_wait_sem(&ops, &sem_val, 42, 10_000_000, 1000, 100, 0) },
            1
        );

        // Media ping with pre-completed semaphore
        let mut sem = 10u32;
        let mut mring = [0u64; 512];
        let mut mpush = [0u32; 64];
        let mut mio = GclRsMediaChanIo {
            is_enc: 0,
            runlist: 4,
            boot0: 0x1720_00a1,
            tlb_dirty: 0,
            last_window: 0xffff_ffff,
            db_val: 0x8004_0001,
            put_val: 0,
            next_tag: 5,
            allow_sleep: 0,
            pad0: 0,
            qpc_freq: 10_000_000,
            image_pa: 0x1000_0000,
            ap_addr1: 0x20_0000,
            userd_pa: 0x20_4000,
            media_mode: 0,
            sem_ptr: &mut sem,
            ring_ptr: mring.as_mut_ptr(),
            push_ptr: mpush.as_mut_ptr(),
            lib_cpu: core::ptr::null(),
            vm_words: core::ptr::null(),
            vm_words_len: 0,
            pad1: 0,
        };
        let mut out_tag = 0u32;
        let mut out_db = 0u32;
        assert_eq!(
            unsafe { gcl_rs_hw_media_ping(&ops, ctx, &mut mio, &mut out_tag, &mut out_db) },
            0
        );
        assert_eq!(mio.put_val, 1);
        assert_eq!(out_tag, 10);
        assert_eq!(out_db, 0x8004_0001);
    }
}
