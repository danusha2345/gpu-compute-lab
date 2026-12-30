// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `#![no_std]` GR/CE2/Compute channel execution, semaphore wait,
//! hang recovery, channel reset, CE linear/batch/2D submission & doorbell probe,
//! GSP boot staging/teardown, telemetry MMIO, and BigSys PFN mapping helpers
//! for `gcl_kmdf.sys` and `gcl_wddm.sys`.
//!
//! Zero panicking indexing, `copy_from_slice`, unchecked division, or `unwrap()`
//! (`PANIC_SYMS=0` guaranteed in freestanding `gcl_policy.obj`).

use core::ffi::c_void;

use crate::ce_mmu_rs::{
    GclRsCeChannelIn, GclRsCeChannelOut, gcl_rs_ce_build_copy2d_desc, gcl_rs_ce_build_linear_desc,
    gcl_rs_ce_select_channel, gcl_rs_ce_validate_copy2d,
};
use crate::ce_pushbuf::{CeBatchItem, gcl_hw_emit_ce_batch, gcl_hw_emit_compute_push_ex};
use crate::hw_init_rs::{
    GclRsHangDiagIn, GclRsHwOps, gcl_rs_hw_capture_hang_diag, gcl_rs_hw_pci_flr,
    gcl_rs_hw_tlb_invalidate, gcl_rs_hw_wait_sem,
};
use crate::hw_packets::{
    gcl_rs_pkt_ce2_doorbell_tokens, gcl_rs_pkt_gpfifo_push, gcl_rs_pkt_pramin_window,
};
use crate::mmu_pte::{
    gcl_hw_compute_class_for_boot0, gcl_hw_copy_class_for_boot0, gcl_mmu_pte_sys,
    gcl_mmu_pte_sys_cached,
};
use crate::mmu_walk::{
    gcl_rs_mmu_fill_pt0_pfns, gcl_rs_mmu_pfn_run_is_2m_contig, gcl_rs_mmu_va_indices,
};
use crate::qmd_graph::{
    GclBatchMeta, GclLaunchEx, gcl_rs_hw_decode_telemetry, gcl_rs_pb_emit_sem_execute,
    gcl_rs_pb_patch_dag_lmem_ex,
};
use crate::qmd_rs::{
    GclGraphExecEmitIn, GclQmdBatchCtx, gcl_rs_qmd_emit_graph_exec, gcl_rs_qmd_pack_batch,
    gcl_rs_qmd_patch_fast_universal,
};

const GCL_PG: u64 = 4096;
const GCL_WINDOW: u32 = 0x001700;
const GCL_APERTURE: u32 = 0x0070_0000;
const GCL_GP_GET: u32 = 0x88;
const GCL_GP_PUT: u32 = 0x8c;
const GCL_DOORBELL: u32 = 0x00bb_0090;
const GCL_FLUSH_LO: u32 = 0x100c10;
const GCL_FLUSH_HI: u32 = 0x100c40;

const GCL_CTRL_VA_BASE: u64 = 0x80_4040_0000;
const GCL_CTRL_EXT_VA_BASE: u64 = 0xbf_8000_0000;
const GCL_CODE_EXT_VA: u64 = GCL_CTRL_EXT_VA_BASE;
const GCL_CB2_EXT_VA: u64 = GCL_CTRL_EXT_VA_BASE + 0x40_0000;
const GCL_CB3_EXT_VA: u64 = GCL_CTRL_EXT_VA_BASE + 0x41_0000;
const GCL_CB4_EXT_VA: u64 = GCL_CTRL_EXT_VA_BASE + 0x42_0000;
const GCL_TEX_POOL_VA: u64 = GCL_CTRL_EXT_VA_BASE + 0x44_0000;
const GCL_TIC_VA: u64 = GCL_TEX_POOL_VA;
const GCL_TSC_VA: u64 = GCL_TEX_POOL_VA + 0x8000;

const GCL_BATCH_SLOTS: u32 = 64;
const GCL_CB_SLOT_BYTES: usize = 8192;
const GCL_CODE_MAX_BYTES: u32 = 1024 * 4096;
const GCL_CB2_MAX_BYTES: u32 = 16 * 4096;
const GCL_GRAPH_RING_PAGE: usize = 22;
const GCL_RX_TABLES: usize = 21;
const GCL_RX_IMAGE: usize = 9288;
const GCL_RX_TOTAL: usize = GCL_RX_TABLES + GCL_RX_IMAGE;
const GCL6_MAGIC: u64 = 0x5950_4f43_364c_4347;

pub const GCL_RS_RC_OK: i32 = 0;
pub const GCL_RS_RC_IO: i32 = -5;
pub const GCL_RS_RC_NOMEM: i32 = -12;
pub const GCL_RS_RC_INVAL: i32 = -22;
pub const GCL_RS_RC_NOTSUPP: i32 = -95;
pub const GCL_RS_RC_TIMEDOUT: i32 = -110;

/// Mutable GR0 + CE2 channel state marshalled across the C/Rust boundary.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GclRsChanState {
    pub bar0_len: u64,
    pub qpc_freq: u64,
    pub image_pa: u64,
    pub ap_addr1: u64,
    pub ce2_userd_pa: u64,
    pub local_mem_va: u64,
    pub local_mem_per_tpc: u64,
    pub tex_pool_pa: u64,
    pub channel_state_lmem_va: u64,
    pub channel_state_lmem_tpc: u64,
    pub last_code_va: u64,
    pub pending_sem_val: u64,

    pub boot0: u32,
    pub compute_class: u32,
    pub copy_class: u32,
    pub runlist: u32,
    pub ce2_runlist: u32,
    pub ce2_chid: u32,
    pub ce2_doorbell: u32,
    pub tex_pool_gen: u32,
    pub channel_state_tex_gen: u32,
    pub cb3_bytes: u32,
    pub cb4_bytes: u32,
    pub local_mem_max_sm_count: u32,
    pub channel_state_lmem_sm: u32,

    pub hw_ready: u32,
    pub ce_ready: u32,
    pub ce_disabled: u32,
    pub ce2_ready: u32,
    pub ce2_disabled: u32,
    pub allow_sleep: u32,
    pub last_window: u32,
    pub tlb_dirty: u32,
    pub data_dirty: u32,
    pub push_init: u32,
    pub qmd0_init: u32,
    pub channel_state_init: u32,
    pub last_release_wfi: u32,
    pub reset_graphs_flag: u32,

    pub put: u32,
    pub next_tag: u32,
    pub pending_tag: u32,
    pub bank_tag: [u32; 2],
    pub next_bank: u32,
    pub last_graph_handle: u32,

    pub ce2_put: u32,
    pub ce2_next_tag: u32,
    pub ce2_pending_tag: u32,
    pub ce2_synced_on_gr_tag: u32,
    pub ce_ring_idx: u32,
    pub ce2_ring_idx: u32,
    pub graph_ring_next: u32,
    pub pending_rc: i32,

    pub sem_cpu: *mut u8,
    pub gr_ring: *mut u64,
    pub ce2_ring: *mut u64,
    pub push_cpu: *mut u8,
    pub ce_ring_tag: *mut u32,
    pub ce2_ring_tag: *mut u32,
    pub graph_ring_tag: *mut u32,
    pub seq_diag: *mut u32,
    pub vm_words: *mut u32,
    pub hang_diag: *mut u32,
    pub hang_mmu: *mut u32,
    pub hang_ring: *mut u64,
    pub hang_push: *mut u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclRsChanState>() == 368);
};

/// 2D copy descriptor mirroring `GCL6_D2D_2D`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclRsD2d2d {
    pub src_va: u64,
    pub dst_va: u64,
    pub src_pitch: u32,
    pub dst_pitch: u32,
    pub width_in_bytes: u32,
    pub height: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclRsD2d2d>() == 32);
};

/// Input descriptor for `gcl_rs_chan_exec_pending_kernel`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GclRsKernelExecIn {
    pub items: *const GclLaunchEx,
    pub metas: *const GclBatchMeta,
    pub pending_code: *const u8,
    pub last_code_ptr: *const u8,
    pub pending_cb2: *const u8,
    pub last_cb2_ptr: *const u8,
    pub code_cpu: *mut u8,
    pub cb2_cpu: *mut u8,
    pub cb_cpu: *mut u32,
    pub qmd_cpu: *mut u32,
    pub count: u32,
    pub use_meta: u32,
    pub pending_async: u32,
    pub pending_code_bytes: u32,
    pub last_code_bytes: u32,
    pub pending_cb2_bytes: u32,
    pub last_cb2_bytes: u32,
    pub pad0: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclRsKernelExecIn>() == 112);
};

/// Input descriptor for `gcl_rs_chan_graph_exec`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GclRsGraphExecIn {
    pub start_qmd_va: u64,
    pub push_va: u64,
    pub dag_sem_va: u64,
    pub built_local_mem_va: u64,
    pub built_local_mem_per_tpc: u64,
    pub push_cpu: *const u32,
    pub handle: u32,
    pub is_dag: u32,
    pub push_words: u32,
    pub lmem_patch_off: u32,
    pub built_tex_gen: u32,
    pub last_tag: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclRsGraphExecIn>() == 72);
};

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
unsafe fn sem_gr_ptr(cs: &GclRsChanState) -> *mut u32 {
    cs.sem_cpu as *mut u32
}

#[inline]
unsafe fn sem_ce2_ptr(cs: &GclRsChanState) -> *mut u32 {
    if cs.sem_cpu.is_null() {
        core::ptr::null_mut()
    } else {
        unsafe { cs.sem_cpu.add(0x380) as *mut u32 }
    }
}

#[inline]
unsafe fn um_state_ptr(cs: &GclRsChanState) -> *mut u32 {
    if cs.sem_cpu.is_null() {
        core::ptr::null_mut()
    } else {
        unsafe { cs.sem_cpu.add(0x100) as *mut u32 }
    }
}

#[inline]
unsafe fn capture_hang_diag_inner(
    ops: &GclRsHwOps,
    ctx: *mut c_void,
    cs: &mut GclRsChanState,
    wait_tag: u32,
    sem_val: u32,
) {
    let ce2_sem_val = if !cs.sem_cpu.is_null() {
        unsafe { core::ptr::read_volatile(sem_ce2_ptr(cs)) }
    } else {
        0
    };
    let inp = GclRsHangDiagIn {
        bar0_len: cs.bar0_len,
        ap_addr1: cs.ap_addr1,
        last_window: cs.last_window,
        wait_tag,
        sem_val,
        hw_put: cs.put,
        last_graph_handle: cs.last_graph_handle,
        bank_tag_0: cs.bank_tag[0],
        bank_tag_1: cs.bank_tag[1],
        ce2_pending_tag: cs.ce2_pending_tag,
        ce2_sem_val,
        batch_slots: GCL_BATCH_SLOTS,
        image_ring_ptr: cs.gr_ring as *const u64,
        kernel_push_ptr: cs.push_cpu as *const u8,
    };
    let mut last_win = cs.last_window;
    let mut psem = cs.pending_sem_val;
    unsafe {
        gcl_rs_hw_capture_hang_diag(
            ops as *const GclRsHwOps,
            ctx,
            &inp as *const GclRsHangDiagIn,
            cs.hang_diag,
            cs.hang_mmu,
            cs.hang_ring,
            cs.hang_push,
            &mut last_win,
            &mut psem,
        );
    }
    cs.last_window = last_win;
    cs.pending_sem_val = psem;
}

#[inline]
unsafe fn reset_hang_state_inner(cs: &mut GclRsChanState, reset_graph_ring: bool) {
    cs.pending_tag = 0;
    cs.bank_tag[0] = 0;
    cs.bank_tag[1] = 0;
    cs.next_bank = 0;
    if reset_graph_ring {
        if !cs.graph_ring_tag.is_null() {
            unsafe { core::ptr::write_bytes(cs.graph_ring_tag, 0, 16) };
        }
        cs.graph_ring_next = 0;
        cs.reset_graphs_flag = 1;
    }
    cs.pending_rc = GCL_RS_RC_TIMEDOUT;
    cs.push_init = 0;
    cs.qmd0_init = 0;
    cs.channel_state_init = 0;
    cs.last_release_wfi = 0;
    cs.last_graph_handle = 0;
    cs.last_window = 0xffff_ffff;
    cs.tlb_dirty = 1;
}

#[inline]
unsafe fn wait_ce2_tag_inner(ops: &GclRsHwOps, cs: &mut GclRsChanState, wait_tag: u32) -> i32 {
    if wait_tag == 0 || cs.sem_cpu.is_null() {
        return GCL_RS_RC_OK;
    }
    let ce2_sem = unsafe { sem_ce2_ptr(cs) };
    let ok = unsafe {
        gcl_rs_hw_wait_sem(
            ops as *const GclRsHwOps,
            ce2_sem as *const u32,
            wait_tag,
            cs.qpc_freq,
            3_000_000,
            50_000, // qpcFreq/20 = 50ms spin before yielding (matches original C)
            cs.allow_sleep,
        )
    };
    if ok != 0 {
        GCL_RS_RC_OK
    } else {
        cs.pending_rc = GCL_RS_RC_TIMEDOUT;
        GCL_RS_RC_TIMEDOUT
    }
}

#[inline]
unsafe fn wait_gr_tag_inner(
    ops: &GclRsHwOps,
    ctx: *mut c_void,
    cs: &mut GclRsChanState,
    wait_tag: u32,
    reset_graph_ring: bool,
) -> i32 {
    if wait_tag == 0 || cs.sem_cpu.is_null() {
        return GCL_RS_RC_OK;
    }
    let sem = unsafe { sem_gr_ptr(cs) };
    let ok = unsafe {
        gcl_rs_hw_wait_sem(
            ops as *const GclRsHwOps,
            sem as *const u32,
            wait_tag,
            cs.qpc_freq,
            3_000_000,
            50_000,
            cs.allow_sleep,
        )
    };
    let cur = unsafe { core::ptr::read_volatile(sem) };
    if ok != 0 {
        cs.pending_sem_val = cur as u64;
        cs.pending_rc = 0;
        return GCL_RS_RC_OK;
    }
    unsafe {
        capture_hang_diag_inner(ops, ctx, cs, wait_tag, cur);
        if !cs.seq_diag.is_null() {
            *cs.seq_diag.add(0) = ops_r32(ops, ctx, 0x400108);
            *cs.seq_diag.add(1) = ops_r32(ops, ctx, 0x400700);
            *cs.seq_diag.add(2) = ops_r32(ops, ctx, 0x400704);
            *cs.seq_diag.add(3) = ops_r32(ops, ctx, 0x400708);
        }
        reset_hang_state_inner(cs, reset_graph_ring);
    }
    GCL_RS_RC_TIMEDOUT
}

#[inline]
unsafe fn wait_pending_inner(ops: &GclRsHwOps, ctx: *mut c_void, cs: &mut GclRsChanState) -> i32 {
    if cs.ce2_pending_tag != 0 {
        let rc = unsafe { wait_ce2_tag_inner(ops, cs, cs.ce2_pending_tag) };
        if rc != 0 {
            return rc;
        }
        cs.ce2_synced_on_gr_tag = cs.ce2_pending_tag;
        cs.ce2_pending_tag = 0;
    }
    if cs.pending_tag == 0 {
        return GCL_RS_RC_OK;
    }
    let rc = unsafe { wait_gr_tag_inner(ops, ctx, cs, cs.pending_tag, true) };
    if rc == 0 {
        cs.pending_tag = 0;
        cs.bank_tag[0] = 0;
        cs.bank_tag[1] = 0;
    }
    rc
}

#[inline]
unsafe fn select_ce_channel_inner(
    cs: &GclRsChanState,
    async_mode: u32,
    ring_slot: u32,
    out: &mut GclRsCeChannelOut,
) -> bool {
    let inp = GclRsCeChannelIn {
        hw_ready: cs.hw_ready,
        ce_ready: cs.ce_ready,
        ce_disabled: cs.ce_disabled,
        ce2_ready: cs.ce2_ready,
        ce2_disabled: cs.ce2_disabled,
        ce2_ring_ready: u32::from(!cs.ce2_ring.is_null()),
        ce2_doorbell: cs.ce2_doorbell,
        boot0: cs.boot0,
        copy_class: cs.copy_class,
        ce2_runlist: cs.ce2_runlist,
        gr_runlist: cs.runlist,
        async_mode,
        ring_slot,
        pad0: 0,
        ce2_userd_pa: cs.ce2_userd_pa,
        gr_userd_pa: cs.ap_addr1,
    };
    unsafe { gcl_rs_ce_select_channel(&inp, out) != 0 }
}

#[inline]
unsafe fn ce_acquire_push_slot_inner(
    ops: &GclRsHwOps,
    ctx: *mut c_void,
    cs: &mut GclRsChanState,
    use_ce2: bool,
    async_mode: bool,
) -> Result<(u32, *mut u32, u64), i32> {
    if cs.push_cpu.is_null() {
        return Err(GCL_RS_RC_INVAL);
    }
    if !async_mode {
        let push = unsafe { cs.push_cpu.add(18 * (GCL_PG as usize)) as *mut u32 };
        let va_push = GCL_CTRL_VA_BASE + 226 * GCL_PG;
        return Ok((0, push, va_push));
    }
    let slot = if use_ce2 {
        cs.ce2_ring_idx & 255
    } else {
        cs.ce_ring_idx & 255
    };
    if use_ce2 {
        cs.ce2_ring_idx = slot.wrapping_add(1) & 255;
        if !cs.ce2_ring_tag.is_null() {
            let old_tag = unsafe { *cs.ce2_ring_tag.add(slot as usize) };
            if old_tag != 0 {
                let rc = unsafe { wait_ce2_tag_inner(ops, cs, old_tag) };
                if rc != 0 {
                    return Err(rc);
                }
            }
        }
    } else {
        cs.ce_ring_idx = slot.wrapping_add(1) & 255;
        if !cs.ce_ring_tag.is_null() {
            let old_tag = unsafe { *cs.ce_ring_tag.add(slot as usize) };
            if old_tag != 0 {
                let rc = unsafe { wait_gr_tag_inner(ops, ctx, cs, old_tag, true) };
                if rc != 0 {
                    return Err(rc);
                }
            }
        }
    }
    let push = unsafe {
        cs.push_cpu
            .add(2 * (GCL_PG as usize) + (slot as usize) * 256) as *mut u32
    };
    let va_push = GCL_CTRL_VA_BASE + 210 * GCL_PG + (slot as u64) * 256;
    Ok((slot, push, va_push))
}

#[inline]
unsafe fn ce_alloc_tag_inner(
    ops: &GclRsHwOps,
    cs: &mut GclRsChanState,
    use_ce2: bool,
    sem: *mut u32,
) -> Result<(u32, u32), i32> {
    if use_ce2 {
        cs.ce2_next_tag = cs.ce2_next_tag.wrapping_add(1);
        let mut tag = cs.ce2_next_tag;
        if tag == 0 {
            if cs.ce2_pending_tag != 0 {
                let rc = unsafe { wait_ce2_tag_inner(ops, cs, cs.ce2_pending_tag) };
                if rc != 0 {
                    cs.ce2_disabled = 1;
                    cs.ce2_ready = 0;
                    return Err(rc);
                }
                cs.ce2_pending_tag = 0;
            }
            cs.ce2_synced_on_gr_tag = 0;
            cs.ce2_next_tag = cs.ce2_next_tag.wrapping_add(1);
            tag = cs.ce2_next_tag;
            unsafe { core::ptr::write_volatile(sem, 0) };
            if !cs.sem_cpu.is_null() {
                let um = unsafe { um_state_ptr(cs) };
                unsafe {
                    core::ptr::write_volatile(um.add(17), 0);
                    core::ptr::write_volatile(um.add(18), 0);
                    ops_mb(ops);
                }
            }
        }
        Ok((tag, cs.ce2_put))
    } else {
        cs.next_tag = cs.next_tag.wrapping_add(1);
        let mut tag = cs.next_tag;
        if tag == 0 {
            cs.next_tag = cs.next_tag.wrapping_add(1);
            tag = cs.next_tag;
            unsafe { core::ptr::write_volatile(sem, 0) };
        }
        Ok((tag, cs.put))
    }
}

#[inline]
unsafe fn switch_pramin_window(
    ops: &GclRsHwOps,
    ctx: *mut c_void,
    cs: &mut GclRsChanState,
    sel_userd: u32,
) -> bool {
    if cs.last_window != sel_userd {
        unsafe { ops_w32(ops, ctx, GCL_WINDOW, sel_userd) };
        if unsafe { ops_r32(ops, ctx, GCL_WINDOW) } != sel_userd {
            return false;
        }
        cs.last_window = sel_userd;
    }
    true
}

#[inline]
unsafe fn flush_tlb_if_dirty(ops: &GclRsHwOps, ctx: *mut c_void, cs: &mut GclRsChanState) {
    if cs.tlb_dirty != 0 {
        unsafe {
            gcl_rs_hw_tlb_invalidate(
                ops as *const GclRsHwOps,
                ctx,
                cs.image_pa,
                cs.boot0,
                0,
                0,
                0,
            );
        }
        cs.tlb_dirty = 0;
    }
}

#[inline]
unsafe fn emit_compute_push_inner(
    cs: &mut GclRsChanState,
    push: *mut u32,
    cap: usize,
    va_qmd: u64,
) -> u32 {
    let need_state = cs.channel_state_init == 0
        || cs.channel_state_lmem_va != cs.local_mem_va
        || cs.channel_state_lmem_tpc != cs.local_mem_per_tpc
        || cs.channel_state_lmem_sm != cs.local_mem_max_sm_count
        || cs.channel_state_tex_gen != cs.tex_pool_gen;

    let mut need_ce2 = 0u32;
    let mut ce2_tag = 0u32;
    if cs.ce2_ready != 0
        && cs.ce2_pending_tag != 0
        && (cs.ce2_pending_tag.wrapping_sub(cs.ce2_synced_on_gr_tag) as i32) > 0
        && !cs.sem_cpu.is_null()
    {
        let ce2_sem = unsafe { core::ptr::read_volatile(sem_ce2_ptr(cs)) };
        if (ce2_sem.wrapping_sub(cs.ce2_pending_tag) as i32) >= 0 {
            cs.ce2_synced_on_gr_tag = cs.ce2_pending_tag;
            cs.ce2_pending_tag = 0;
        } else {
            need_ce2 = 1;
            ce2_tag = cs.ce2_pending_tag;
            cs.ce2_synced_on_gr_tag = cs.ce2_pending_tag;
        }
    }

    let nw = unsafe {
        gcl_hw_emit_compute_push_ex(
            push,
            cap,
            need_ce2,
            GCL_CTRL_VA_BASE + 12 * GCL_PG + 0x380,
            ce2_tag,
            u32::from(need_state),
            cs.compute_class,
            cs.local_mem_va,
            cs.local_mem_per_tpc,
            cs.local_mem_max_sm_count,
            u32::from(cs.tex_pool_pa != 0),
            GCL_TSC_VA,
            GCL_TIC_VA,
            va_qmd,
        )
    };
    if need_state {
        cs.channel_state_init = 1;
        cs.channel_state_lmem_va = cs.local_mem_va;
        cs.channel_state_lmem_tpc = cs.local_mem_per_tpc;
        if cs.local_mem_va == 0 && cs.local_mem_max_sm_count == 0xff {
            cs.local_mem_max_sm_count = 0;
            cs.channel_state_lmem_sm = 0;
        } else {
            cs.channel_state_lmem_sm = cs.local_mem_max_sm_count;
        }
        cs.channel_state_tex_gen = cs.tex_pool_gen;
    }
    nw
}

#[inline]
unsafe fn ce_copy_ex_inner(
    ops: &GclRsHwOps,
    ctx: *mut c_void,
    cs: &mut GclRsChanState,
    src_va: u64,
    dst_va: u64,
    bytes: u64,
    async_req: u32,
    wait_gr: u32,
    out_tag: *mut u32,
) -> i32 {
    if !out_tag.is_null() {
        unsafe { *out_tag = 0 };
    }
    if src_va == 0 || dst_va == 0 || bytes == 0 || cs.sem_cpu.is_null() || cs.push_cpu.is_null() {
        return GCL_RS_RC_NOTSUPP;
    }

    let mut attempt = 0u32;
    while attempt < 2 {
        attempt += 1;
        let mut async_mode = async_req != 0;
        let mut ch = GclRsCeChannelOut::default();
        if !unsafe { select_ce_channel_inner(cs, u32::from(async_mode), 0, &mut ch) } {
            return GCL_RS_RC_NOTSUPP;
        }
        let use_ce2 = ch.use_ce2 != 0;
        let sem = unsafe { cs.sem_cpu.add(ch.sem_off as usize) as *mut u32 };
        let ring = if use_ce2 { cs.ce2_ring } else { cs.gr_ring };
        if ring.is_null() {
            return GCL_RS_RC_NOTSUPP;
        }

        if !async_mode {
            if wait_gr != 0 {
                if cs.pending_tag != 0 || cs.ce2_pending_tag != 0 {
                    let rc = unsafe { wait_pending_inner(ops, ctx, cs) };
                    if rc != 0 {
                        return rc;
                    }
                }
            } else if use_ce2 && cs.ce2_pending_tag != 0 {
                let rc = unsafe { wait_ce2_tag_inner(ops, cs, cs.ce2_pending_tag) };
                if rc != 0 {
                    return rc;
                }
            }
        }

        if async_mode && bytes > (64u64 << 20) {
            async_mode = false;
        }

        let mut done = 0u64;
        let mut fallback_to_grce = false;
        while done < bytes {
            let (ce_slot, push, va_push) =
                match unsafe { ce_acquire_push_slot_inner(ops, ctx, cs, use_ce2, async_mode) } {
                    Ok(v) => v,
                    Err(e) => return e,
                };
            let (tag, cur_put) = match unsafe { ce_alloc_tag_inner(ops, cs, use_ce2, sem) } {
                Ok(v) => v,
                Err(e) => return e,
            };
            let mut need_gr_acq = 0u32;
            if done == 0 && async_mode && use_ce2 && wait_gr != 0 && cs.pending_tag != 0 {
                let gr_sem = unsafe { core::ptr::read_volatile(sem_gr_ptr(cs)) };
                if (gr_sem.wrapping_sub(cs.pending_tag) as i32) < 0 {
                    need_gr_acq = 1;
                }
            }
            let mut next_done = done;
            let nw = unsafe {
                gcl_rs_ce_build_linear_desc(
                    push,
                    if async_mode { 64 } else { 1024 },
                    cs.boot0,
                    ch.copy_class,
                    src_va,
                    dst_va,
                    bytes,
                    done,
                    if async_mode { 64 } else { 1020 },
                    ch.va_sem,
                    tag,
                    u32::from(async_mode && !use_ce2),
                    need_gr_acq,
                    GCL_CTRL_VA_BASE + 12 * GCL_PG,
                    cs.pending_tag,
                    &mut next_done,
                )
            };
            done = next_done;

            let next_put = unsafe { gcl_rs_pkt_gpfifo_push(ring, 512, cur_put, va_push, nw, 0) };
            if tag == 1 {
                unsafe { core::ptr::write_volatile(sem, 0) };
            }
            unsafe {
                flush_tlb_if_dirty(ops, ctx, cs);
                ops_mb(ops);
            }
            if !unsafe { switch_pramin_window(ops, ctx, cs, ch.sel_userd) } {
                if use_ce2 {
                    cs.ce2_disabled = 1;
                } else {
                    cs.ce_disabled = 1;
                }
                return GCL_RS_RC_IO;
            }

            if use_ce2 && (cs.ce2_doorbell & 0x8000_0000) == 0 {
                let mut toks = [0u32; 6];
                let uoffs = [0u32, 512u32];
                let prev_put = cs.ce2_put;
                let mut found = false;
                unsafe {
                    gcl_rs_pkt_ce2_doorbell_tokens(
                        ch.runlist,
                        cs.ce2_chid,
                        toks.as_mut_ptr(),
                        6,
                    );
                    gcl_rs_hw_tlb_invalidate(
                        ops as *const GclRsHwOps,
                        ctx,
                        cs.image_pa,
                        cs.boot0,
                        0,
                        0,
                        0,
                    );
                }
                let mut ui = 0usize;
                while ui < 2 && !found {
                    let uo = uoffs.get(ui).copied().unwrap_or(0);
                    unsafe {
                        ops_w32(ops, ctx, ch.off_userd.wrapping_add(uo).wrapping_add(GCL_GP_PUT), next_put);
                        let _ = ops_r32(ops, ctx, ch.off_userd.wrapping_add(uo).wrapping_add(GCL_GP_PUT));
                        ops_mb(ops);
                    }
                    let mut ti = 0usize;
                    while ti < 6 && !found {
                        let tok = toks.get(ti).copied().unwrap_or(0);
                        unsafe { ops_w32(ops, ctx, GCL_DOORBELL, tok) };
                        let mut sp = 0u32;
                        while sp < 4000 {
                            let cur = unsafe { core::ptr::read_volatile(sem) };
                            if (cur.wrapping_sub(tag) as i32) >= 0 {
                                cs.ce2_userd_pa = cs.ce2_userd_pa.wrapping_add(uo as u64);
                                cs.ce2_doorbell = 0x8000_0000 | tok;
                                found = true;
                                break;
                            }
                            unsafe { ops_delay(ops, 5, 0) };
                            sp += 1;
                        }
                        ti += 1;
                    }
                    if !found {
                        unsafe {
                            ops_w32(
                                ops,
                                ctx,
                                ch.off_userd.wrapping_add(uo).wrapping_add(GCL_GP_PUT),
                                prev_put,
                            );
                        }
                    }
                    ui += 1;
                }
                if !found {
                    cs.ce2_disabled = 1;
                    cs.ce2_ready = 0;
                    fallback_to_grce = true;
                    break;
                }
            } else {
                let db_val = if use_ce2 {
                    cs.ce2_doorbell & 0x7fff_ffff
                } else {
                    ch.doorbell_val
                };
                unsafe {
                    ops_w32(ops, ctx, ch.off_userd.wrapping_add(GCL_GP_PUT), next_put);
                    ops_mb(ops);
                    ops_w32(ops, ctx, GCL_DOORBELL, db_val);
                }
            }

            if use_ce2 {
                cs.ce2_put = next_put;
            } else {
                cs.put = next_put;
            }
            if async_mode {
                if use_ce2 {
                    if !cs.ce2_ring_tag.is_null() {
                        unsafe { *cs.ce2_ring_tag.add(ce_slot as usize) = tag };
                    }
                } else if !cs.ce_ring_tag.is_null() {
                    unsafe { *cs.ce_ring_tag.add(ce_slot as usize) = tag };
                }
            }
            if async_mode && done >= bytes {
                if use_ce2 {
                    cs.ce2_pending_tag = tag;
                    cs.push_init = 0;
                } else {
                    cs.pending_tag = tag;
                    cs.bank_tag[0] = tag;
                    cs.bank_tag[1] = tag;
                }
                cs.data_dirty = 1;
                if !out_tag.is_null() {
                    unsafe { *out_tag = tag };
                }
                return GCL_RS_RC_OK;
            }

            let rc = if use_ce2 {
                unsafe { wait_ce2_tag_inner(ops, cs, tag) }
            } else {
                unsafe { wait_gr_tag_inner(ops, ctx, cs, tag, true) }
            };
            if rc != 0 {
                if use_ce2 {
                    let gp_get = unsafe { ops_r32(ops, ctx, ch.off_userd.wrapping_add(GCL_GP_GET)) };
                    let gp_put = unsafe { ops_r32(ops, ctx, ch.off_userd.wrapping_add(GCL_GP_PUT)) };
                    if !cs.vm_words.is_null() {
                        unsafe {
                            *cs.vm_words.add(45) =
                                0xdead_0000 | ((gp_put & 0xff) << 8) | (gp_get & 0xff);
                        }
                    }
                    cs.ce2_disabled = 1;
                    cs.ce2_ready = 0;
                } else {
                    cs.ce_disabled = 1;
                    cs.ce_ready = 0;
                }
                return rc;
            }
            if async_mode {
                if use_ce2 {
                    if !cs.ce2_ring_tag.is_null() {
                        unsafe { *cs.ce2_ring_tag.add(ce_slot as usize) = 0 };
                    }
                } else if !cs.ce_ring_tag.is_null() {
                    unsafe { *cs.ce_ring_tag.add(ce_slot as usize) = 0 };
                }
            }
            if use_ce2
                && cs.ce2_pending_tag != 0
                && (tag.wrapping_sub(cs.ce2_pending_tag) as i32) >= 0
            {
                cs.ce2_synced_on_gr_tag = tag;
                cs.ce2_pending_tag = 0;
            }
        }

        if !fallback_to_grce {
            cs.data_dirty = 1;
            return GCL_RS_RC_OK;
        }
    }
    GCL_RS_RC_NOTSUPP
}

/* =========================== Exported C FFI Functions =========================== */

/// Wait for a CE2 semaphore tag with 50 ms spin then 100 us yield (3 s timeout).
///
/// # Safety
/// `ops` and `cs` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_chan_wait_ce2_tag(
    ops: *const GclRsHwOps,
    cs: *mut GclRsChanState,
    wait_tag: u32,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() || cs.is_null() || !cs.is_aligned() {
        return GCL_RS_RC_INVAL;
    }
    unsafe { wait_ce2_tag_inner(&*ops, &mut *cs, wait_tag) }
}

/// Wait for a GR0 semaphore tag; captures full hang diagnostics and resets hang state on timeout.
///
/// # Safety
/// `ops` and `cs` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_chan_wait_gr_tag(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    cs: *mut GclRsChanState,
    wait_tag: u32,
    reset_graph_ring: u32,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() || cs.is_null() || !cs.is_aligned() {
        return GCL_RS_RC_INVAL;
    }
    unsafe { wait_gr_tag_inner(&*ops, ctx, &mut *cs, wait_tag, reset_graph_ring != 0) }
}

/// Drain any in-flight CE2 and GR0 tags sequentially.
///
/// # Safety
/// `ops` and `cs` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_chan_wait_pending(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    cs: *mut GclRsChanState,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() || cs.is_null() || !cs.is_aligned() {
        return GCL_RS_RC_INVAL;
    }
    unsafe { wait_pending_inner(&*ops, ctx, &mut *cs) }
}

/// Non-blocking poll for pending GR0 or CE2 work (reconciles UM state tag + semaphores).
/// Returns `1` if work is still pending, `0` if idle.
///
/// # Safety
/// `cs` must be a valid aligned pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_chan_is_pending(cs: *mut GclRsChanState) -> u32 {
    if cs.is_null() || !cs.is_aligned() {
        return 0;
    }
    let st = unsafe { &mut *cs };
    if st.hw_ready == 0 {
        return 0;
    }
    let mut wait_tag = st.pending_tag;
    if !st.sem_cpu.is_null() {
        let um = unsafe { um_state_ptr(st) };
        let um_dirty = unsafe { core::ptr::read_volatile(um.add(2)) };
        let um_pend = unsafe { core::ptr::read_volatile(um.add(8)) };
        if um_dirty == 1 && um_pend != 0 {
            wait_tag = um_pend;
        }
    }
    if st.ce2_pending_tag != 0 && !st.sem_cpu.is_null() {
        let ce2_val = unsafe { core::ptr::read_volatile(sem_ce2_ptr(st)) };
        if (ce2_val.wrapping_sub(st.ce2_pending_tag) as i32) < 0 {
            return 1;
        }
        st.ce2_synced_on_gr_tag = st.ce2_pending_tag;
        st.ce2_pending_tag = 0;
    }
    if wait_tag == 0 {
        return 0;
    }
    if st.sem_cpu.is_null() {
        st.pending_tag = 0;
        return 0;
    }
    let gr_val = unsafe { core::ptr::read_volatile(sem_gr_ptr(st)) };
    if (gr_val.wrapping_sub(wait_tag) as i32) >= 0 {
        st.pending_sem_val = gr_val as u64;
        st.pending_tag = 0;
        st.bank_tag[0] = 0;
        st.bank_tag[1] = 0;
        st.pending_rc = 0;
        return 0;
    }
    1
}

/// Non-destructive channel reset (`GclHwResetChannel`): clears PGRAPH exception latches,
/// resets ring tags & pending state, and invalidates TLB + re-enables CE engines on fault.
///
/// # Safety
/// `ops` and `cs` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_chan_reset(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    cs: *mut GclRsChanState,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() || cs.is_null() || !cs.is_aligned() {
        return GCL_RS_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let st = unsafe { &mut *cs };
    let mut need_full_restart = false;
    if st.bar0_len >= 0x41_0000 {
        let gr_st = unsafe { ops_r32(ops_ref, ctx, 0x400700) };
        let gr_exc = unsafe { ops_r32(ops_ref, ctx, 0x400100) };
        if gr_exc != 0 && gr_exc != 0xffff_ffff {
            unsafe { ops_w32(ops_ref, ctx, 0x400100, gr_exc) };
        }
        if gr_st != 0 || st.pending_rc == GCL_RS_RC_TIMEDOUT {
            need_full_restart = true;
            // Drain unread non-replayable MMU fault ring entries (nr_get = nr_put)
            // using only verified registers (never touch 0x400138 or 0x400500).
            let nr_put = unsafe { ops_r32(ops_ref, ctx, 0x10_0e30) };
            let nr_get = unsafe { ops_r32(ops_ref, ctx, 0x10_0e2c) };
            if nr_put != 0xffff_ffff
                && nr_get != 0xffff_ffff
                && (nr_put & 0x000f_ffff) != (nr_get & 0x000f_ffff)
            {
                unsafe { ops_w32(ops_ref, ctx, 0x10_0e2c, nr_put & 0x000f_ffff) };
            }
        }
    }
    // Always advance GR/CE2 semaphores and sync tag to current next_tag so a
    // subsequent process never inherits a permanently wedged gpGet/sem mismatch.
    if !st.sem_cpu.is_null() {
        unsafe {
            core::ptr::write_volatile(sem_gr_ptr(st), st.next_tag);
            core::ptr::write_volatile(sem_ce2_ptr(st), st.ce2_next_tag);
        }
    }
    st.pending_tag = 0;
    st.next_bank = 0;
    st.bank_tag[0] = 0;
    st.bank_tag[1] = 0;
    st.ce2_pending_tag = 0;
    st.ce2_synced_on_gr_tag = st.ce2_next_tag;
    st.pending_rc = 0;
    st.qmd0_init = 0;
    st.push_init = 0;
    st.channel_state_init = 0;
    st.last_release_wfi = 0;
    st.last_graph_handle = 0;
    if !st.ce_ring_tag.is_null() {
        unsafe { core::ptr::write_bytes(st.ce_ring_tag, 0, 256) };
    }
    if !st.ce2_ring_tag.is_null() {
        unsafe { core::ptr::write_bytes(st.ce2_ring_tag, 0, 256) };
    }
    if !st.graph_ring_tag.is_null() {
        unsafe { core::ptr::write_bytes(st.graph_ring_tag, 0, 16) };
    }
    st.graph_ring_next = 0;
    st.reset_graphs_flag = 1;

    if need_full_restart {
        st.last_window = 0xffff_ffff;
        unsafe {
            gcl_rs_hw_tlb_invalidate(
                ops,
                ctx,
                st.image_pa,
                st.boot0,
                0,
                0,
                0,
            );
        }
        st.tlb_dirty = 0;
        st.ce_disabled = 0;
        st.ce2_disabled = 0;
    }
    GCL_RS_RC_OK
}

/// Full hardware Copy Engine (CE2 / GRCE) linear copy with automatic doorbell probe & GRCE fallback.
///
/// # Safety
/// `ops` and `cs` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_chan_ce_copy_ex(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    cs: *mut GclRsChanState,
    src_va: u64,
    dst_va: u64,
    bytes: u64,
    async_mode: u32,
    wait_gr: u32,
    out_tag: *mut u32,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() || cs.is_null() || !cs.is_aligned() {
        return GCL_RS_RC_INVAL;
    }
    unsafe {
        ce_copy_ex_inner(
            &*ops,
            ctx,
            &mut *cs,
            src_va,
            dst_va,
            bytes,
            async_mode,
            wait_gr,
            out_tag,
        )
    }
}

/// Batched CE linear D2D copies (`GclHwCeCopyBatch`).
///
/// # Safety
/// `ops`, `cs`, and `items` (of length `count`) must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_chan_ce_copy_batch(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    cs: *mut GclRsChanState,
    items: *const CeBatchItem,
    count: u32,
) -> i32 {
    if ops.is_null()
        || !ops.is_aligned()
        || cs.is_null()
        || !cs.is_aligned()
        || items.is_null()
        || !items.is_aligned()
        || count == 0
    {
        return GCL_RS_RC_NOTSUPP;
    }
    let ops_ref = unsafe { &*ops };
    let st = unsafe { &mut *cs };
    if st.sem_cpu.is_null() || st.push_cpu.is_null() {
        return GCL_RS_RC_NOTSUPP;
    }

    let mut ch = GclRsCeChannelOut::default();
    if !unsafe { select_ce_channel_inner(st, 0, 0, &mut ch) } {
        return GCL_RS_RC_NOTSUPP;
    }
    if st.pending_tag != 0 || st.ce2_pending_tag != 0 {
        let rc = unsafe { wait_pending_inner(ops_ref, ctx, st) };
        if rc != 0 {
            return rc;
        }
    }

    let mut idx = 0u32;
    if ch.needs_db_probe != 0 {
        while idx < count {
            let it = unsafe { *items.add(idx as usize) };
            if it.src_va != 0 && it.dst_va != 0 && it.len != 0 {
                break;
            }
            idx += 1;
        }
        if idx >= count {
            return GCL_RS_RC_OK;
        }
        let first = unsafe { *items.add(idx as usize) };
        let rc = unsafe {
            ce_copy_ex_inner(
                ops_ref,
                ctx,
                st,
                first.src_va,
                first.dst_va,
                first.len as u64,
                0,
                1,
                core::ptr::null_mut(),
            )
        };
        if rc != 0 {
            return rc;
        }
        idx += 1;
        if idx >= count {
            return GCL_RS_RC_OK;
        }
        if st.pending_tag != 0 || st.ce2_pending_tag != 0 {
            let wrc = unsafe { wait_pending_inner(ops_ref, ctx, st) };
            if wrc != 0 {
                return wrc;
            }
        }
        if !unsafe { select_ce_channel_inner(st, 0, 0, &mut ch) }
            || ch.use_ce2 == 0
            || ch.needs_db_probe != 0
        {
            while idx < count {
                let it = unsafe { *items.add(idx as usize) };
                let r = unsafe {
                    ce_copy_ex_inner(
                        ops_ref,
                        ctx,
                        st,
                        it.src_va,
                        it.dst_va,
                        it.len as u64,
                        0,
                        1,
                        core::ptr::null_mut(),
                    )
                };
                if r != 0 {
                    return r;
                }
                idx += 1;
            }
            return GCL_RS_RC_OK;
        }
    }

    let use_ce2 = ch.use_ce2 != 0;
    let sem = unsafe { st.sem_cpu.add(ch.sem_off as usize) as *mut u32 };
    let ring = if use_ce2 { st.ce2_ring } else { st.gr_ring };
    let push = unsafe { st.push_cpu.add(ch.push_off as usize) as *mut u32 };
    if ring.is_null() {
        return GCL_RS_RC_NOTSUPP;
    }

    unsafe { flush_tlb_if_dirty(ops_ref, ctx, st) };
    if !unsafe { switch_pramin_window(ops_ref, ctx, st, ch.sel_userd) } {
        return GCL_RS_RC_IO;
    }

    while idx < count {
        let (tag, cur_put) = match unsafe { ce_alloc_tag_inner(ops_ref, st, use_ce2, sem) } {
            Ok(v) => v,
            Err(e) => return e,
        };
        let mut next_idx = idx;
        let nw = unsafe {
            gcl_hw_emit_ce_batch(
                push,
                1024,
                ch.copy_class,
                items,
                count,
                idx,
                1020,
                ch.va_sem,
                tag,
                &mut next_idx,
            )
        };
        idx = next_idx;
        let next_put = unsafe { gcl_rs_pkt_gpfifo_push(ring, 512, cur_put, ch.va_push, nw, 0) };
        if tag == 1 {
            unsafe { core::ptr::write_volatile(sem, 0) };
        }
        unsafe {
            ops_mb(ops_ref);
            ops_w32(ops_ref, ctx, ch.off_userd.wrapping_add(GCL_GP_PUT), next_put);
            ops_mb(ops_ref);
            ops_w32(ops_ref, ctx, GCL_DOORBELL, ch.doorbell_val);
        }
        if use_ce2 {
            st.ce2_put = next_put;
        } else {
            st.put = next_put;
        }
        let rc = if use_ce2 {
            unsafe { wait_ce2_tag_inner(ops_ref, st, tag) }
        } else {
            unsafe { wait_gr_tag_inner(ops_ref, ctx, st, tag, true) }
        };
        if rc != 0 {
            if use_ce2 {
                let gp_get = unsafe { ops_r32(ops_ref, ctx, ch.off_userd.wrapping_add(GCL_GP_GET)) };
                let gp_put = unsafe { ops_r32(ops_ref, ctx, ch.off_userd.wrapping_add(GCL_GP_PUT)) };
                if !st.vm_words.is_null() {
                    unsafe {
                        *st.vm_words.add(45) =
                            0xdead_0000 | ((gp_put & 0xff) << 8) | (gp_get & 0xff);
                    }
                }
                st.ce2_disabled = 1;
                st.ce2_ready = 0;
            } else {
                let cur = unsafe { core::ptr::read_volatile(sem) };
                unsafe { capture_hang_diag_inner(ops_ref, ctx, st, tag, cur) };
                st.ce_disabled = 1;
                st.ce_ready = 0;
            }
            return rc;
        }
        if use_ce2
            && st.ce2_pending_tag != 0
            && (tag.wrapping_sub(st.ce2_pending_tag) as i32) >= 0
        {
            st.ce2_synced_on_gr_tag = tag;
            st.ce2_pending_tag = 0;
        }
    }

    st.data_dirty = 1;
    GCL_RS_RC_OK
}

/// Hardware 2D pitch copy (`GclHwCeCopy2D`).
///
/// # Safety
/// `ops`, `cs`, and `desc` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_chan_ce_copy2d(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    cs: *mut GclRsChanState,
    desc: *const GclRsD2d2d,
    async_mode: u32,
) -> i32 {
    if ops.is_null()
        || !ops.is_aligned()
        || cs.is_null()
        || !cs.is_aligned()
        || desc.is_null()
        || !desc.is_aligned()
    {
        return GCL_RS_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let st = unsafe { &mut *cs };
    let mut d = unsafe { *desc };
    if gcl_rs_ce_validate_copy2d(
        d.src_va,
        d.dst_va,
        d.src_pitch,
        d.dst_pitch,
        d.width_in_bytes,
        d.height,
    ) == 0
    {
        return GCL_RS_RC_INVAL;
    }
    let mut ch = GclRsCeChannelOut::default();
    if !unsafe { select_ce_channel_inner(st, async_mode, 0, &mut ch) } {
        return GCL_RS_RC_INVAL;
    }
    if ch.needs_db_probe != 0 {
        let rc = unsafe {
            ce_copy_ex_inner(
                ops_ref,
                ctx,
                st,
                d.src_va,
                d.dst_va,
                d.width_in_bytes as u64,
                0,
                1,
                core::ptr::null_mut(),
            )
        };
        if rc != 0 {
            return rc;
        }
        if d.height == 1 {
            return GCL_RS_RC_OK;
        }
        d.src_va = d.src_va.wrapping_add(d.src_pitch as u64);
        d.dst_va = d.dst_va.wrapping_add(d.dst_pitch as u64);
        d.height = d.height.wrapping_sub(1);
        if !unsafe { select_ce_channel_inner(st, async_mode, 0, &mut ch) } {
            return GCL_RS_RC_NOTSUPP;
        }
    }

    let use_ce2 = ch.use_ce2 != 0;
    let is_async = async_mode != 0;
    if st.sem_cpu.is_null() {
        return GCL_RS_RC_NOTSUPP;
    }
    let sem = unsafe { st.sem_cpu.add(ch.sem_off as usize) as *mut u32 };
    let ring = if use_ce2 { st.ce2_ring } else { st.gr_ring };
    if ring.is_null() {
        return GCL_RS_RC_NOTSUPP;
    }
    if st.pending_tag != 0 {
        let rc = unsafe { wait_gr_tag_inner(ops_ref, ctx, st, st.pending_tag, true) };
        if rc != 0 {
            return rc;
        }
        st.pending_tag = 0;
        st.bank_tag[0] = 0;
        st.bank_tag[1] = 0;
    }
    if !is_async && st.ce2_pending_tag != 0 {
        let rc = unsafe { wait_ce2_tag_inner(ops_ref, st, st.ce2_pending_tag) };
        if rc != 0 {
            return rc;
        }
        st.ce2_synced_on_gr_tag = st.ce2_pending_tag;
        st.ce2_pending_tag = 0;
    }

    let (ce_slot, push, va_push) =
        match unsafe { ce_acquire_push_slot_inner(ops_ref, ctx, st, use_ce2, is_async) } {
            Ok(v) => v,
            Err(e) => return e,
        };
    let (tag, cur_put) = match unsafe { ce_alloc_tag_inner(ops_ref, st, use_ce2, sem) } {
        Ok(v) => v,
        Err(e) => return e,
    };
    let nw = unsafe {
        gcl_rs_ce_build_copy2d_desc(
            push,
            64,
            st.boot0,
            ch.copy_class,
            d.src_va,
            d.dst_va,
            d.src_pitch,
            d.dst_pitch,
            d.width_in_bytes,
            d.height,
            ch.va_sem,
            tag,
        )
    };
    let next_put = unsafe { gcl_rs_pkt_gpfifo_push(ring, 512, cur_put, va_push, nw, 0) };
    if tag == 1 {
        unsafe { core::ptr::write_volatile(sem, 0) };
    }
    unsafe {
        flush_tlb_if_dirty(ops_ref, ctx, st);
        ops_mb(ops_ref);
    }
    if !unsafe { switch_pramin_window(ops_ref, ctx, st, ch.sel_userd) } {
        return GCL_RS_RC_IO;
    }
    unsafe {
        ops_w32(ops_ref, ctx, ch.off_userd.wrapping_add(GCL_GP_PUT), next_put);
        ops_mb(ops_ref);
        ops_w32(ops_ref, ctx, GCL_DOORBELL, ch.doorbell_val);
    }
    if use_ce2 {
        st.ce2_put = next_put;
    } else {
        st.put = next_put;
    }
    if is_async {
        if use_ce2 {
            if !st.ce2_ring_tag.is_null() {
                unsafe { *st.ce2_ring_tag.add(ce_slot as usize) = tag };
            }
            st.ce2_pending_tag = tag;
        } else {
            if !st.ce_ring_tag.is_null() {
                unsafe { *st.ce_ring_tag.add(ce_slot as usize) = tag };
            }
            st.pending_tag = tag;
            st.bank_tag[0] = tag;
            st.bank_tag[1] = tag;
        }
        st.data_dirty = 1;
        return GCL_RS_RC_OK;
    }

    let rc = if use_ce2 {
        unsafe { wait_ce2_tag_inner(ops_ref, st, tag) }
    } else {
        unsafe { wait_gr_tag_inner(ops_ref, ctx, st, tag, true) }
    };
    if rc != 0 {
        if use_ce2 {
            let cur = unsafe { core::ptr::read_volatile(sem) };
            unsafe { capture_hang_diag_inner(ops_ref, ctx, st, tag, cur) };
            st.ce2_disabled = 1;
            st.ce2_ready = 0;
            st.ce2_pending_tag = 0;
        }
        return rc;
    }
    if use_ce2
        && st.ce2_pending_tag != 0
        && (tag.wrapping_sub(st.ce2_pending_tag) as i32) >= 0
    {
        st.ce2_synced_on_gr_tag = tag;
        st.ce2_pending_tag = 0;
    }
    st.data_dirty = 1;
    GCL_RS_RC_OK
}

/// Full compute batch execution (`GclExecutePendingKernel`), excluding VRAM SLM allocation.
///
/// # Safety
/// `ops`, `cs`, `inp`, and output pointers must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_chan_exec_pending_kernel(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    cs: *mut GclRsChanState,
    inp: *mut GclRsKernelExecIn,
) -> i32 {
    if ops.is_null()
        || !ops.is_aligned()
        || cs.is_null()
        || !cs.is_aligned()
        || inp.is_null()
        || !inp.is_aligned()
    {
        return GCL_RS_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let st = unsafe { &mut *cs };
    let ex = unsafe { &mut *inp };
    if ex.items.is_null() || st.sem_cpu.is_null() || st.gr_ring.is_null() || st.push_cpu.is_null() {
        return GCL_RS_RC_INVAL;
    }

    let mut count = if ex.count != 0 { ex.count } else { 1 };
    if count > GCL_BATCH_SLOTS {
        count = GCL_BATCH_SLOTS;
    }
    let use_meta = ex.use_meta != 0 && !ex.metas.is_null();
    let sem = unsafe { sem_gr_ptr(st) };

    let mut bank = 0u32;
    let mut slot_base = 0u32;
    if use_meta && count <= (GCL_BATCH_SLOTS / 2) {
        bank = st.next_bank & 1;
        st.next_bank = bank ^ 1;
        slot_base = bank * (GCL_BATCH_SLOTS / 2);
        let btag = st.bank_tag.get(bank as usize).copied().unwrap_or(0);
        if btag != 0 {
            let rc = unsafe { wait_gr_tag_inner(ops_ref, ctx, st, btag, true) };
            if rc != 0 {
                return rc;
            }
            if let Some(s) = st.bank_tag.get_mut(bank as usize) {
                *s = 0;
            }
            if st.pending_tag != 0 {
                let cur = unsafe { core::ptr::read_volatile(sem) };
                if (cur.wrapping_sub(st.pending_tag) as i32) >= 0 {
                    st.pending_tag = 0;
                }
            }
        }
    } else if st.pending_tag != 0 {
        let rc = unsafe { wait_gr_tag_inner(ops_ref, ctx, st, st.pending_tag, true) };
        if rc != 0 {
            return rc;
        }
        st.pending_tag = 0;
        st.bank_tag[0] = 0;
        st.bank_tag[1] = 0;
    }

    st.last_graph_handle = 0;
    let prev_tag = st.pending_tag;
    st.next_tag = st.next_tag.wrapping_add(1);
    if st.next_tag == 0 {
        st.next_tag = st.next_tag.wrapping_add(1);
    }
    let tag = st.next_tag;
    let mut sel_userd = 0u32;
    let mut off_userd = 0u32;
    unsafe { gcl_rs_pkt_pramin_window(st.ap_addr1, GCL_APERTURE, &mut sel_userd, &mut off_userd) };

    let mut code_changed = false;
    if !use_meta {
        if ex.pending_code.is_null()
            || ex.pending_code_bytes == 0
            || ex.pending_code_bytes > GCL_CODE_MAX_BYTES
            || ex.code_cpu.is_null()
        {
            return GCL_RS_RC_INVAL;
        }
        code_changed =
            ex.pending_code != ex.last_code_ptr || ex.pending_code_bytes != ex.last_code_bytes;
        if code_changed {
            unsafe {
                core::ptr::copy_nonoverlapping(
                    ex.pending_code,
                    ex.code_cpu,
                    ex.pending_code_bytes as usize,
                );
                if ex.pending_code_bytes < ex.last_code_bytes {
                    core::ptr::write_bytes(
                        ex.code_cpu.add(ex.pending_code_bytes as usize),
                        0,
                        (ex.last_code_bytes - ex.pending_code_bytes) as usize,
                    );
                }
            }
            ex.last_code_ptr = ex.pending_code;
            ex.last_code_bytes = ex.pending_code_bytes;
        }
        if !ex.pending_cb2.is_null()
            && ex.pending_cb2_bytes > 0
            && ex.pending_cb2_bytes <= GCL_CB2_MAX_BYTES
            && !ex.cb2_cpu.is_null()
            && (ex.pending_cb2 != ex.last_cb2_ptr || ex.pending_cb2_bytes != ex.last_cb2_bytes)
        {
            unsafe {
                core::ptr::write_bytes(ex.cb2_cpu, 0, GCL_CB2_MAX_BYTES as usize);
                core::ptr::copy_nonoverlapping(
                    ex.pending_cb2,
                    ex.cb2_cpu,
                    ex.pending_cb2_bytes as usize,
                );
            }
            ex.last_cb2_ptr = ex.pending_cb2;
            ex.last_cb2_bytes = ex.pending_cb2_bytes;
        }
    }

    let bctx = GclQmdBatchCtx {
        ctrl_va_base: GCL_CTRL_VA_BASE,
        code_ext_va: GCL_CODE_EXT_VA,
        cb2_ext_va: GCL_CB2_EXT_VA,
        cb3_ext_va: GCL_CB3_EXT_VA,
        cb4_ext_va: GCL_CB4_EXT_VA,
        last_code_va: st.last_code_va,
        boot0: st.boot0,
        count,
        slot_base,
        bank,
        use_meta: u32::from(use_meta),
        code_changed: u32::from(code_changed),
        data_dirty: st.data_dirty,
        qmd0_init: st.qmd0_init,
        tag,
        pending_code_bytes: ex.pending_code_bytes,
        pending_cb2_bytes: ex.pending_cb2_bytes,
        last_cb2_bytes: ex.last_cb2_bytes,
        cb3_bytes: st.cb3_bytes,
        cb4_bytes: st.cb4_bytes,
        has_pending_cb2: u32::from(!ex.pending_cb2.is_null()),
        _pad: 0,
    };
    let ok = unsafe {
        gcl_rs_qmd_pack_batch(
            &bctx,
            ex.items,
            if use_meta { ex.metas } else { core::ptr::null() },
            ex.cb_cpu,
            ((GCL_BATCH_SLOTS as usize) * GCL_CB_SLOT_BYTES / 4) as u32,
            ex.qmd_cpu,
            ((GCL_BATCH_SLOTS as usize) * (GCL_PG as usize) / 4) as u32,
        )
    };
    if ok == 0 {
        return GCL_RS_RC_INVAL;
    }

    let push = unsafe { st.push_cpu.add((bank as usize) * (GCL_PG as usize)) as *mut u32 };
    let va_sem = GCL_CTRL_VA_BASE + 12 * GCL_PG;
    let va_qmd0 = GCL_CTRL_VA_BASE + (144u64 + slot_base as u64) * GCL_PG;
    let mut pre_nw = 0u32;
    if st.last_release_wfi == 0 && prev_tag != 0 && tag != 1 {
        let cur = unsafe { core::ptr::read_volatile(sem) };
        if (cur.wrapping_sub(prev_tag) as i32) < 0 {
            pre_nw = unsafe { gcl_rs_pb_emit_sem_execute(push, 6, va_sem, prev_tag, 0x0000_0003) };
        }
    }
    let push_words = pre_nw.wrapping_add(unsafe {
        emit_compute_push_inner(st, push.add(pre_nw as usize), 64, va_qmd0)
    });
    if bank == 0 {
        st.push_init = 1;
        let qmd0_ok = if count == 1 {
            if !use_meta {
                ex.pending_cb2_bytes == 0
            } else {
                unsafe { (*ex.metas).cb2_va == 0 }
            }
        } else {
            false
        };
        st.qmd0_init = u32::from(qmd0_ok);
        st.last_code_va = if qmd0_ok {
            if use_meta {
                unsafe { (*ex.metas).code_va }
            } else {
                GCL_CODE_EXT_VA
            }
        } else {
            0
        };
        if qmd0_ok {
            ex.last_cb2_bytes = 0;
        }
    }

    let next_put = unsafe {
        gcl_rs_pkt_gpfifo_push(
            st.gr_ring,
            512,
            st.put,
            GCL_CTRL_VA_BASE + (208u64 + bank as u64) * GCL_PG,
            push_words,
            0,
        )
    };
    if tag == 1 {
        unsafe { core::ptr::write_volatile(sem, 0) };
    }
    unsafe {
        flush_tlb_if_dirty(ops_ref, ctx, st);
        ops_mb(ops_ref);
    }
    if !unsafe { switch_pramin_window(ops_ref, ctx, st, sel_userd) } {
        return GCL_RS_RC_IO;
    }
    unsafe {
        ops_w32(ops_ref, ctx, off_userd.wrapping_add(GCL_GP_PUT), next_put);
        ops_mb(ops_ref);
        ops_w32(ops_ref, ctx, GCL_DOORBELL, st.runlist << 16);
    }
    st.put = next_put;
    st.data_dirty = 0;
    st.last_release_wfi = 0;

    if ex.pending_async != 0 {
        ex.pending_async = 0;
        st.pending_tag = tag;
        if use_meta && count <= (GCL_BATCH_SLOTS / 2) {
            if let Some(s) = st.bank_tag.get_mut(bank as usize) {
                *s = tag;
            }
        } else {
            st.bank_tag[0] = tag;
            st.bank_tag[1] = tag;
        }
        return GCL_RS_RC_OK;
    }

    let freq = if st.qpc_freq != 0 { st.qpc_freq } else { 10_000_000 };
    let mut deadline = 0u64;
    let mut spins = 0u32;
    loop {
        let cur = unsafe { core::ptr::read_volatile(sem) };
        if (cur.wrapping_sub(tag) as i32) >= 0 {
            st.pending_sem_val = cur as u64;
            return GCL_RS_RC_OK;
        }
        spins = spins.wrapping_add(1);
        if (spins & 511) == 0 {
            let now = unsafe { ops_qpc(ops_ref) };
            if deadline == 0 {
                deadline = now.wrapping_add(freq.saturating_mul(3));
            } else if now >= deadline {
                if st.last_window != sel_userd {
                    unsafe { ops_w32(ops_ref, ctx, GCL_WINDOW, sel_userd) };
                    st.last_window = sel_userd;
                }
                let final_cur = unsafe { core::ptr::read_volatile(sem) };
                unsafe {
                    capture_hang_diag_inner(ops_ref, ctx, st, tag, final_cur);
                    if !st.seq_diag.is_null() {
                        *st.seq_diag.add(0) = ops_r32(ops_ref, ctx, 0x400100);
                        *st.seq_diag.add(1) = ops_r32(ops_ref, ctx, 0x400108);
                        *st.seq_diag.add(2) = ops_r32(ops_ref, ctx, 0x400700);
                        *st.seq_diag.add(3) = ops_r32(ops_ref, ctx, 0x400704);
                    }
                    reset_hang_state_inner(st, false);
                }
                return GCL_RS_RC_TIMEDOUT;
            }
            if spins >= 512 {
                unsafe { ops_yield(ops_ref) };
            }
        }
    }
}

/// Fast single-kernel launch (`GclHwFastLaunch`).
///
/// # Safety
/// `ops`, `cs`, `launch`, `cb_cpu`, and `qmd_cpu` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_chan_fast_launch(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    cs: *mut GclRsChanState,
    launch: *const GclLaunchEx,
    cb_cpu: *mut u32,
    qmd_cpu: *mut u32,
) -> i32 {
    if ops.is_null()
        || !ops.is_aligned()
        || cs.is_null()
        || !cs.is_aligned()
        || launch.is_null()
        || !launch.is_aligned()
        || cb_cpu.is_null()
        || qmd_cpu.is_null()
    {
        return GCL_RS_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let st = unsafe { &mut *cs };
    let l = unsafe { &*launch };
    if st.sem_cpu.is_null() || st.gr_ring.is_null() || st.push_cpu.is_null() {
        return GCL_RS_RC_INVAL;
    }
    if st.pending_tag != 0 || st.ce2_pending_tag != 0 {
        let rc = unsafe { wait_pending_inner(ops_ref, ctx, st) };
        if rc != 0 {
            return rc;
        }
    }
    st.last_graph_handle = 0;
    let sem = unsafe { sem_gr_ptr(st) };
    st.next_tag = st.next_tag.wrapping_add(1);
    if st.next_tag == 0 {
        st.next_tag = st.next_tag.wrapping_add(1);
        unsafe { core::ptr::write_volatile(sem, 0) };
    }
    let tag = st.next_tag;
    let mut sel_userd = 0u32;
    let mut off_userd = 0u32;
    unsafe { gcl_rs_pkt_pramin_window(st.ap_addr1, GCL_APERTURE, &mut sel_userd, &mut off_userd) };

    unsafe {
        gcl_rs_qmd_patch_fast_universal(
            cb_cpu,
            20,
            qmd_cpu,
            64,
            l.block.as_ptr(),
            l.grid.as_ptr(),
            GCL_CTRL_VA_BASE + 16 * GCL_PG,
            st.boot0,
            l.regs,
            st.cb3_bytes,
            st.cb4_bytes,
            tag,
        );
    }
    let pb = l.param_bytes as usize;
    if pb > 0 && pb <= l.params.len() {
        unsafe {
            core::ptr::copy_nonoverlapping(
                l.params.as_ptr(),
                (cb_cpu as *mut u8).add(0x160),
                pb,
            );
        }
    }

    let fnw = unsafe {
        emit_compute_push_inner(st, st.push_cpu as *mut u32, 64, GCL_CTRL_VA_BASE + 144 * GCL_PG)
    };
    st.push_init = 0;
    let next_put = unsafe {
        gcl_rs_pkt_gpfifo_push(st.gr_ring, 512, st.put, GCL_CTRL_VA_BASE + 208 * GCL_PG, fnw, 0)
    };

    unsafe {
        flush_tlb_if_dirty(ops_ref, ctx, st);
        ops_mb(ops_ref);
    }
    if !unsafe { switch_pramin_window(ops_ref, ctx, st, sel_userd) } {
        return GCL_RS_RC_IO;
    }
    unsafe {
        ops_w32(ops_ref, ctx, off_userd.wrapping_add(GCL_GP_PUT), next_put);
        ops_mb(ops_ref);
        ops_w32(ops_ref, ctx, GCL_DOORBELL, st.runlist << 16);
    }
    st.put = next_put;

    let freq = if st.qpc_freq != 0 { st.qpc_freq } else { 10_000_000 };
    let mut deadline = 0u64;
    let mut spins = 0u32;
    loop {
        let cur = unsafe { core::ptr::read_volatile(sem) };
        if (cur.wrapping_sub(tag) as i32) >= 0 {
            st.pending_sem_val = tag as u64;
            st.pending_rc = 0;
            return GCL_RS_RC_OK;
        }
        spins = spins.wrapping_add(1);
        if (spins & 511) == 0 {
            let now = unsafe { ops_qpc(ops_ref) };
            if deadline == 0 {
                deadline = now.wrapping_add(freq.saturating_mul(3));
            } else if now >= deadline {
                let final_cur = unsafe { core::ptr::read_volatile(sem) };
                unsafe {
                    capture_hang_diag_inner(ops_ref, ctx, st, tag, final_cur);
                    reset_hang_state_inner(st, false);
                }
                return GCL_RS_RC_TIMEDOUT;
            }
            if spins >= 512 {
                unsafe { ops_yield(ops_ref) };
            }
        }
    }
}

/// Prebuilt linear/DAG graph execution (`GclHwGraphExec`).
///
/// # Safety
/// `ops`, `cs`, `g`, and `out_graph_last_tag` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_chan_graph_exec(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    cs: *mut GclRsChanState,
    g: *const GclRsGraphExecIn,
    out_graph_last_tag: *mut u32,
) -> i32 {
    if ops.is_null()
        || !ops.is_aligned()
        || cs.is_null()
        || !cs.is_aligned()
        || g.is_null()
        || !g.is_aligned()
    {
        return GCL_RS_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let st = unsafe { &mut *cs };
    let gi = unsafe { &*g };
    if st.hw_ready == 0
        || gi.start_qmd_va == 0
        || st.sem_cpu.is_null()
        || st.gr_ring.is_null()
        || st.push_cpu.is_null()
    {
        return GCL_RS_RC_INVAL;
    }

    let sem = unsafe { sem_gr_ptr(st) };
    let is_dag = gi.is_dag != 0;
    let use_vram_push = is_dag
        && gi.push_va != 0
        && gi.push_words > 0
        && gi.built_tex_gen == st.tex_pool_gen
        && st.local_mem_max_sm_count == 0
        && st.channel_state_lmem_sm == 0
        && (gi.lmem_patch_off == 0
            || (gi.built_local_mem_va == st.local_mem_va
                && gi.built_local_mem_per_tpc == st.local_mem_per_tpc));
    let is_pipelined = !is_dag || use_vram_push;
    let rslot = st.graph_ring_next & 15;

    if !is_pipelined {
        let mut bk = 0usize;
        while bk < 2 {
            let btag = st.bank_tag.get(bk).copied().unwrap_or(0);
            if btag != 0 {
                let rc = unsafe { wait_gr_tag_inner(ops_ref, ctx, st, btag, true) };
                if rc != 0 {
                    return rc;
                }
                if let Some(s) = st.bank_tag.get_mut(bk) {
                    *s = 0;
                }
            }
            bk += 1;
        }
        if st.pending_tag != 0 {
            let rc = unsafe { wait_gr_tag_inner(ops_ref, ctx, st, st.pending_tag, true) };
            if rc != 0 {
                return rc;
            }
            st.pending_tag = 0;
        }
    } else {
        if gi.last_tag != 0 {
            let cur = unsafe { core::ptr::read_volatile(sem) };
            if (cur.wrapping_sub(gi.last_tag) as i32) < 0 {
                let rc = unsafe { wait_gr_tag_inner(ops_ref, ctx, st, gi.last_tag, true) };
                if rc != 0 {
                    return rc;
                }
            }
        }
        if !st.graph_ring_tag.is_null() {
            let rtag = unsafe { *st.graph_ring_tag.add(rslot as usize) };
            if rtag != 0 {
                let cur = unsafe { core::ptr::read_volatile(sem) };
                if (cur.wrapping_sub(rtag) as i32) < 0 {
                    let rc = unsafe { wait_gr_tag_inner(ops_ref, ctx, st, rtag, true) };
                    if rc != 0 {
                        return rc;
                    }
                }
            }
        }
    }

    st.graph_ring_next = rslot.wrapping_add(1) & 15;
    let prev_tag = st.pending_tag;
    st.next_tag = st.next_tag.wrapping_add(1);
    if st.next_tag == 0 {
        st.next_tag = st.next_tag.wrapping_add(1);
    }
    let tag = st.next_tag;
    let mut next_put = st.put;
    let need_prev_wait = if is_pipelined && st.last_release_wfi == 0 && prev_tag != 0 && tag != 1 {
        let cur = unsafe { core::ptr::read_volatile(sem) };
        (cur.wrapping_sub(prev_tag) as i32) < 0
    } else {
        false
    };

    let gslot = unsafe {
        st.push_cpu
            .add(GCL_GRAPH_RING_PAGE * (GCL_PG as usize) + (rslot as usize) * 256)
            as *mut u32
    };
    let va_slot = GCL_CTRL_VA_BASE + (208u64 + GCL_GRAPH_RING_PAGE as u64) * GCL_PG + (rslot as u64) * 256;
    let va_sem = GCL_CTRL_VA_BASE + 12 * GCL_PG;

    if is_dag {
        if !use_vram_push
            && st.last_graph_handle != gi.handle
            && !gi.push_cpu.is_null()
            && gi.push_words > 0
            && gi.push_words <= 30 * 1024
        {
            let dst_pb = unsafe { st.push_cpu.add(34 * (GCL_PG as usize)) as *mut u32 };
            unsafe { core::ptr::copy_nonoverlapping(gi.push_cpu, dst_pb, gi.push_words as usize) };
            if gi.lmem_patch_off != 0 && gi.lmem_patch_off.saturating_add(7) <= gi.push_words {
                if st.local_mem_va == 0 {
                    return GCL_RS_RC_NOMEM;
                }
                unsafe {
                    gcl_rs_pb_patch_dag_lmem_ex(
                        dst_pb,
                        gi.push_words,
                        gi.lmem_patch_off,
                        st.local_mem_va,
                        st.local_mem_per_tpc,
                        st.local_mem_max_sm_count,
                    );
                }
            }
            st.last_graph_handle = gi.handle;
        }
        if gi.dag_sem_va == (va_sem + 0x200) {
            unsafe { core::ptr::write_bytes(st.sem_cpu.add(0x200), 0, 256) };
        }
    }

    let mut need_ce2 = 0u32;
    let mut ce2_tag = 0u32;
    if st.ce2_ready != 0
        && st.ce2_pending_tag != 0
        && (st.ce2_pending_tag.wrapping_sub(st.ce2_synced_on_gr_tag) as i32) > 0
    {
        let ce2_val = unsafe { core::ptr::read_volatile(sem_ce2_ptr(st)) };
        if (ce2_val.wrapping_sub(st.ce2_pending_tag) as i32) >= 0 {
            st.ce2_synced_on_gr_tag = st.ce2_pending_tag;
            st.ce2_pending_tag = 0;
        } else {
            need_ce2 = 1;
            ce2_tag = st.ce2_pending_tag;
            st.ce2_synced_on_gr_tag = st.ce2_pending_tag;
        }
    }

    let need_state = st.channel_state_init == 0
        || st.channel_state_lmem_va != st.local_mem_va
        || st.channel_state_lmem_tpc != st.local_mem_per_tpc
        || st.channel_state_lmem_sm != st.local_mem_max_sm_count
        || st.channel_state_tex_gen != st.tex_pool_gen;
    let ge_in = GclGraphExecEmitIn {
        va_slot,
        va_sem,
        va_ce2_sem: va_sem + 0x380,
        start_qmd_va: gi.start_qmd_va,
        push_va: if use_vram_push {
            gi.push_va
        } else {
            GCL_CTRL_VA_BASE + 242 * GCL_PG
        },
        lmem_va: st.local_mem_va,
        lmem_per_tpc: st.local_mem_per_tpc,
        tsc_va: GCL_TSC_VA,
        tic_va: GCL_TIC_VA,
        is_dag: u32::from(is_dag),
        use_vram_push: u32::from(use_vram_push),
        need_prev_wait: u32::from(need_prev_wait),
        prev_tag,
        tag,
        need_ce2_acq: need_ce2,
        ce2_tag,
        need_state: u32::from(need_state),
        compute_class: st.compute_class,
        has_tex_pool: u32::from(st.tex_pool_pa != 0),
        push_words: gi.push_words,
        cur_put: next_put,
        lmem_max_sm_count: st.local_mem_max_sm_count,
    };
    let mut emitted_state = 0u32;
    unsafe {
        gcl_rs_qmd_emit_graph_exec(
            &ge_in,
            gslot,
            64,
            st.gr_ring,
            512,
            &mut next_put,
            &mut emitted_state,
        );
    }
    if emitted_state != 0 {
        st.channel_state_init = 1;
        st.channel_state_lmem_va = st.local_mem_va;
        st.channel_state_lmem_tpc = st.local_mem_per_tpc;
        if st.local_mem_va == 0 && st.local_mem_max_sm_count == 0xff {
            st.local_mem_max_sm_count = 0;
            st.channel_state_lmem_sm = 0;
        } else {
            st.channel_state_lmem_sm = st.local_mem_max_sm_count;
        }
        st.channel_state_tex_gen = st.tex_pool_gen;
    }

    if tag == 1 {
        unsafe { core::ptr::write_volatile(sem, 0) };
    }
    unsafe {
        flush_tlb_if_dirty(ops_ref, ctx, st);
        ops_mb(ops_ref);
    }
    let mut sel_userd = 0u32;
    let mut off_userd = 0u32;
    unsafe { gcl_rs_pkt_pramin_window(st.ap_addr1, GCL_APERTURE, &mut sel_userd, &mut off_userd) };
    if !unsafe { switch_pramin_window(ops_ref, ctx, st, sel_userd) } {
        return GCL_RS_RC_IO;
    }
    unsafe {
        ops_w32(ops_ref, ctx, off_userd.wrapping_add(GCL_GP_PUT), next_put);
        ops_mb(ops_ref);
        ops_w32(ops_ref, ctx, GCL_DOORBELL, st.runlist << 16);
    }
    st.put = next_put;
    st.data_dirty = 0;
    st.last_release_wfi = 1;
    st.pending_tag = tag;
    if !out_graph_last_tag.is_null() {
        unsafe { *out_graph_last_tag = tag };
    }
    if !st.graph_ring_tag.is_null() {
        unsafe { *st.graph_ring_tag.add(rslot as usize) = tag };
    }
    if !is_pipelined {
        st.qmd0_init = 0;
        st.last_code_va = 0;
        st.push_init = 0;
        st.bank_tag[0] = tag;
        st.next_bank = 1;
    }
    GCL_RS_RC_OK
}

/* ==================== Telemetry, Copy-Code Staging, Boot & MMU Helpers ==================== */

/// Read GPU thermal/clock/PGRAPH telemetry registers via `GclRsHwOps` and decode into 6 `u64` words.
///
/// # Safety
/// `ops` and `out6` (6 `u64`s) must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_read_telemetry(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    bar0_len: u64,
    pending: u32,
    boost_word: u32,
    vm_word44: u32,
    out6: *mut u64,
) {
    if out6.is_null() || !out6.is_aligned() {
        return;
    }
    unsafe { core::ptr::write_bytes(out6, 0, 6) };
    if !ops.is_null() && ops.is_aligned() && bar0_len >= 0x41_0000 {
        let ops_ref = unsafe { &*ops };
        let raw_tsens = unsafe { ops_r32(ops_ref, ctx, 0x02_0460) };
        let raw_t0 = unsafe { ops_r32(ops_ref, ctx, 0x02_0400) };
        let pwm_div = unsafe { ops_r32(ops_ref, ctx, 0x02_00d8) };
        let pwm_act = unsafe { ops_r32(ops_ref, ctx, 0x02_00dc) };
        let raw_gpc_pll = unsafe { ops_r32(ops_ref, ctx, 0x13_7004) };
        let raw_mpll = unsafe { ops_r32(ops_ref, ctx, 0x13_2004) };
        let raw_pgraph = unsafe { ops_r32(ops_ref, ctx, 0x40_0700) };
        unsafe {
            gcl_rs_hw_decode_telemetry(
                raw_tsens,
                raw_t0,
                pwm_div,
                pwm_act,
                raw_gpc_pll,
                raw_mpll,
                raw_pgraph,
                pending,
                boost_word,
                vm_word44,
                out6,
            );
        }
    } else {
        unsafe {
            *out6.add(0) = (boost_word as u64) << 32;
            *out6.add(5) = (vm_word44 as u64) << 32;
        }
    }
}

/// Stage SASS micro-kernel bytes into `stage_cpu` (256 B aligned) and populate `GclLaunchEx`
/// for `GclHwEnsureCopyCode`. Returns `1` on success, `0` on invalid bounds.
///
/// # Safety
/// Pointers must be valid for their declared capacities.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_stage_copy_code(
    stage_cpu: *mut u8,
    stage_cap: u32,
    sass: *const u8,
    sass_len: u32,
    src_va: u64,
    dst_va: u64,
    regs: u32,
    out_launch: *mut GclLaunchEx,
) -> u32 {
    if stage_cpu.is_null()
        || sass.is_null()
        || out_launch.is_null()
        || !out_launch.is_aligned()
        || sass_len == 0
    {
        return 0;
    }
    let aligned = sass_len.saturating_add(255) & !255;
    if aligned == 0 || aligned > stage_cap {
        return 0;
    }
    let n_vec = aligned / 16;
    let mut grid_x = n_vec.saturating_add(255) / 256;
    if grid_x == 0 {
        grid_x = 1;
    }
    unsafe {
        core::ptr::write_bytes(stage_cpu, 0, aligned as usize);
        core::ptr::copy_nonoverlapping(sass, stage_cpu, sass_len as usize);
        let l = &mut *out_launch;
        l.magic = GCL6_MAGIC;
        l.grid = [grid_x, 1, 1];
        l.block = [256, 1, 1];
        l.regs = regs;
        l.param_bytes = 20;
        let src_b = src_va.to_le_bytes();
        let dst_b = dst_va.to_le_bytes();
        let cnt_b = n_vec.to_le_bytes();
        core::ptr::copy_nonoverlapping(src_b.as_ptr(), l.params.as_mut_ptr(), 8);
        core::ptr::copy_nonoverlapping(dst_b.as_ptr(), l.params.as_mut_ptr().add(8), 8);
        core::ptr::copy_nonoverlapping(cnt_b.as_ptr(), l.params.as_mut_ptr().add(16), 4);
    }
    1
}

/// Probe `PMC_BOOT_0`, classify compute/copy classes, execute PCI FLR (if `has_bus_if != 0`),
/// read VRAM bounds registers (`mb`/`fuse`/`vga`), and optionally dump the 1 MiB VBIOS PROM.
///
/// # Safety
/// Pointers must be valid aligned buffers (`bios_out` may be null to skip VBIOS dump).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_boot_probe_regs(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    has_bus_if: u32,
    out_boot0: *mut u32,
    out_compute_class: *mut u32,
    out_copy_class: *mut u32,
    out_mb: *mut u32,
    out_fuse: *mut u32,
    out_vga: *mut u32,
) -> u32 {
    if ops.is_null()
        || !ops.is_aligned()
        || out_boot0.is_null()
        || out_compute_class.is_null()
        || out_copy_class.is_null()
        || out_mb.is_null()
        || out_fuse.is_null()
        || out_vga.is_null()
    {
        return 0;
    }
    let ops_ref = unsafe { &*ops };
    let boot0 = unsafe { ops_r32(ops_ref, ctx, 0x0) };
    let compute_cls = gcl_hw_compute_class_for_boot0(boot0);
    let copy_cls = gcl_hw_copy_class_for_boot0(boot0);
    if has_bus_if != 0 {
        unsafe { gcl_rs_hw_pci_flr(ops, ctx, boot0) };
    }
    let mb = unsafe { ops_r32(ops_ref, ctx, 0x11_83a4) };
    let fuse = unsafe { ops_r32(ops_ref, ctx, 0x82_0c04) };
    let vga = if (fuse & 1) == 0 {
        unsafe { ops_r32(ops_ref, ctx, 0x62_5f04) }
    } else {
        0
    };
    unsafe {
        *out_boot0 = boot0;
        *out_compute_class = compute_cls;
        *out_copy_class = copy_cls;
        *out_mb = mb;
        *out_fuse = fuse;
        *out_vga = vga;
    }
    1
}

/// Dump GPU PROM VBIOS (`0x300000..0x300000+len`) via MMIO 32-bit reads.
///
/// # Safety
/// `ops` and `bios_out` (`bios_len` bytes, multiple of 4) must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_boot_dump_vbios(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    bios_out: *mut u32,
    bios_len_bytes: u32,
) -> u32 {
    if ops.is_null()
        || !ops.is_aligned()
        || bios_out.is_null()
        || !bios_out.is_aligned()
        || (bios_len_bytes & 3) != 0
    {
        return 0;
    }
    let ops_ref = unsafe { &*ops };
    let words = bios_len_bytes / 4;
    let mut i = 0u32;
    while i < words {
        let val = unsafe { ops_r32(ops_ref, ctx, 0x30_0000u32.wrapping_add(i.wrapping_mul(4))) };
        unsafe { *bios_out.add(i as usize) = val };
        i += 1;
    }
    1
}

/// Populate GSP RX DMA pages (`RxTables` + `FwGsp` image) across 1 MiB DMA chunks,
/// populate `BootBuf` (loader + signature + WPR metadata), build `Dma[0..8]` and `Args[0..11]`,
/// and bind the PFB sysmem flush register (`GCL_FLUSH_HI`/`GCL_FLUSH_LO`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GclRsBootStageIn {
    pub rx_chunks_base: *const c_void,
    pub dma_stride: u32,
    pub cpu_off: u32,
    pub rx_chunk_count: u32,
    pub pad0: u32,
    pub rx_tables_src: *const u8,
    pub fw_gsp: *const u8,
    pub fw_gsp_len: usize,
    pub gsp_off: usize,
    pub gsp_sig_off: usize,
    pub fw_loader: *const u8,
    pub fw_loader_len: usize,
    pub wpr_metadata: *const u64,
    pub boot_buf_cpu: *mut u8,
    pub boot_buf_pa: u64,
    pub copy_pa: [u64; 3],
    pub lib_pa: u64,
    pub flush_pa: u64,
    pub wpr_fb: u64,
    pub wpr_first: u64,
    pub mask: u64,
    pub params5: [u64; 5],
}

const _: () = {
    assert!(core::mem::size_of::<GclRsBootStageIn>() == 208);
};

/// Stage GSP firmware RX chunks, boot buffer, DMA/Args tables, and PFB flush page.
/// Returns `1` on success, `0` on invalid input/bounds.
///
/// # Safety
/// All pointers in `inp`, `out_dma8`, and `out_args11` must be valid for their declared sizes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_boot_stage_gsp_and_bind_flush(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    inp: *const GclRsBootStageIn,
    out_dma8: *mut u64,
    out_args11: *mut u64,
) -> u32 {
    if ops.is_null()
        || !ops.is_aligned()
        || inp.is_null()
        || !inp.is_aligned()
        || out_dma8.is_null()
        || out_args11.is_null()
    {
        return 0;
    }
    let st = unsafe { &*inp };
    if st.rx_chunks_base.is_null()
        || st.dma_stride == 0
        || st.rx_tables_src.is_null()
        || st.fw_gsp.is_null()
        || st.fw_loader.is_null()
        || st.wpr_metadata.is_null()
        || st.boot_buf_cpu.is_null()
    {
        return 0;
    }
    let pg = GCL_PG as usize;
    if st.fw_loader_len < 108 + 5 * pg {
        return 0;
    }
    if st.gsp_sig_off.saturating_add(pg) > st.fw_gsp_len {
        return 0;
    }
    if st.gsp_off.saturating_add(GCL_RX_IMAGE * pg) > st.fw_gsp_len {
        return 0;
    }

    let mut rx_page = 0usize;
    let mut chunk_idx = 0u32;
    while chunk_idx < st.rx_chunk_count && rx_page < GCL_RX_TOTAL {
        let chunk_cpu = unsafe {
            *((st.rx_chunks_base as *const u8)
                .add((chunk_idx as usize) * (st.dma_stride as usize))
                .add(st.cpu_off as usize) as *const *mut u8)
        };
        if chunk_cpu.is_null() {
            return 0;
        }
        let mut p = 0usize;
        while p < 256 && rx_page < GCL_RX_TOTAL {
            let dst = unsafe { chunk_cpu.add(p * pg) };
            let src = if rx_page < GCL_RX_TABLES {
                unsafe { st.rx_tables_src.add(rx_page * pg) }
            } else {
                unsafe { st.fw_gsp.add(st.gsp_off + (rx_page - GCL_RX_TABLES) * pg) }
            };
            unsafe { core::ptr::copy_nonoverlapping(src, dst, pg) };
            rx_page += 1;
            p += 1;
        }
        chunk_idx += 1;
    }
    if rx_page < GCL_RX_TOTAL {
        return 0;
    }

    unsafe {
        core::ptr::copy_nonoverlapping(st.fw_loader.add(108), st.boot_buf_cpu, 5 * pg);
        core::ptr::copy_nonoverlapping(
            st.fw_gsp.add(st.gsp_sig_off),
            st.boot_buf_cpu.add(5 * pg),
            pg,
        );
        core::ptr::copy_nonoverlapping(
            st.wpr_metadata as *const u8,
            st.boot_buf_cpu.add(6 * pg),
            pg,
        );
    }

    let loader_ver = unsafe {
        let mut b = [0u8; 4];
        core::ptr::copy_nonoverlapping(st.fw_loader.add(52), b.as_mut_ptr(), 4);
        u32::from_le_bytes(b) as u64
    };
    let meta14 = unsafe { *st.wpr_metadata.add(14) };
    let meta21 = unsafe { *st.wpr_metadata.add(21) };
    let metadata_pa = st.boot_buf_pa.wrapping_add(6 * GCL_PG);

    let dma = [
        st.copy_pa[0],
        st.copy_pa[1],
        st.copy_pa[2],
        metadata_pa,
        meta14,
        meta21,
        st.lib_pa,
        loader_ver,
    ];
    let args = [
        st.params5[0],
        st.params5[1],
        st.params5[2],
        st.params5[3],
        st.params5[4],
        st.wpr_fb,
        st.wpr_first,
        st.lib_pa,
        st.mask,
        metadata_pa,
        1u64,
    ];
    unsafe {
        core::ptr::copy_nonoverlapping(dma.as_ptr(), out_dma8, 8);
        core::ptr::copy_nonoverlapping(args.as_ptr(), out_args11, 11);
        let ops_ref = &*ops;
        ops_w32(ops_ref, ctx, GCL_FLUSH_HI, (st.flush_pa >> 40) as u32);
        ops_w32(ops_ref, ctx, GCL_FLUSH_LO, (st.flush_pa >> 8) as u32);
        ops_mb(ops_ref);
    }
    1
}

/// Capture post-GSP-live mailbox/RISCV diagnostics and compute the booter unload action code.
///
/// # Safety
/// `ops`, `out_seq_diag4`, and `rpc` (at least 5 `u32`s) must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_boot_teardown_plan(
    ops: *const GclRsHwOps,
    ctx: *mut c_void,
    launched: u32,
    live_rc: i32,
    rpc: *const u32,
    out_seq_diag4: *mut u32,
) -> u32 {
    if !ops.is_null() && ops.is_aligned() && !out_seq_diag4.is_null() && out_seq_diag4.is_aligned()
    {
        let ops_ref = unsafe { &*ops };
        unsafe {
            *out_seq_diag4.add(0) = ops_r32(ops_ref, ctx, 0x11_0040);
            *out_seq_diag4.add(1) = ops_r32(ops_ref, ctx, 0x11_0044);
            *out_seq_diag4.add(2) = ops_r32(ops_ref, ctx, 0x11_1388);
            *out_seq_diag4.add(3) = ops_r32(ops_ref, ctx, 0x11_0100);
        }
    }
    if launched == 0 {
        return 4;
    }
    if live_rc != 0 {
        let has_rpc = if !rpc.is_null() && rpc.is_aligned() {
            unsafe { *rpc.add(4) != 0 && *rpc.add(2) != 0 }
        } else {
            false
        };
        if has_rpc { 5 } else { 3 }
    } else {
        2
    }
}

/// Fill BigVASpace PDE0/PT0 entries for one MDL's PFN array, promoting 2 MiB contiguous runs
/// to 2 MiB leaf PTEs when `BigPts[p1][p0].Cpu == null`.
///
/// # Safety
/// `big_pde0_base`, `big_pts_arr`, `pfns`, `io_slot`, and `io_mapped` must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_mmu_fill_big_sys_pfns(
    big_pde0_base: *const c_void,
    big_pts_arr: *const *const c_void,
    dma_stride: u32,
    cpu_off: u32,
    pde1_count: u32,
    pfns: *const u64,
    n_pfn: u32,
    total_pages: u32,
    cached: u32,
    io_slot: *mut u64,
    io_mapped: *mut u32,
) -> u32 {
    if big_pde0_base.is_null()
        || big_pts_arr.is_null()
        || pfns.is_null()
        || io_slot.is_null()
        || io_mapped.is_null()
        || dma_stride == 0
    {
        return 0;
    }
    let mut slot = unsafe { *io_slot };
    let mut mapped = unsafe { *io_mapped };
    let mut i = 0u32;
    let ap_flags = if cached != 0 { 1u32 } else { 0u32 };

    while i < n_pfn && mapped < total_pages {
        let mut p1 = 0u32;
        let mut p0 = 0u32;
        let mut slot_idx = 0u32;
        if unsafe { gcl_rs_mmu_va_indices(slot, &mut p1, &mut p0, &mut slot_idx) } == 0
            || p1 >= pde1_count
            || p0 >= 256
        {
            break;
        }
        let rem_total = total_pages - mapped;
        let rem_mdl = n_pfn - i;
        let pts_p1 = unsafe { *big_pts_arr.add(p1 as usize) as *const u8 };
        if pts_p1.is_null() {
            break;
        }
        let pt_cpu = unsafe {
            *(pts_p1
                .add((p0 as usize) * (dma_stride as usize))
                .add(cpu_off as usize) as *const *mut u64)
        };
        if slot_idx == 0
            && rem_total >= 512
            && rem_mdl >= 512
            && pt_cpu.is_null()
            && unsafe { gcl_rs_mmu_pfn_run_is_2m_contig(pfns, i as usize) } != 0
        {
            let pde0_cpu = unsafe {
                *((big_pde0_base as *const u8)
                    .add((p1 as usize) * (dma_stride as usize))
                    .add(cpu_off as usize) as *const *mut u64)
            };
            if pde0_cpu.is_null() {
                break;
            }
            let pa = unsafe { (*pfns.add(i as usize)) << 12 };
            let leaf = if cached != 0 {
                gcl_mmu_pte_sys_cached(pa)
            } else {
                gcl_mmu_pte_sys(pa)
            };
            let idx0 = (p0 as usize) * 2;
            unsafe {
                *pde0_cpu.add(idx0) = leaf;
                *pde0_cpu.add(idx0 + 1) = 0;
            }
            i += 512;
            slot += 512;
            mapped += 512;
        } else {
            if pt_cpu.is_null() {
                break;
            }
            let mut chunk = 512u32.saturating_sub(slot_idx);
            if chunk > rem_mdl {
                chunk = rem_mdl;
            }
            if chunk > rem_total {
                chunk = rem_total;
            }
            unsafe {
                gcl_rs_mmu_fill_pt0_pfns(pt_cpu, slot_idx, chunk, pfns, i as usize, ap_flags);
            }
            i += chunk;
            slot += chunk as u64;
            mapped += chunk;
        }
    }

    unsafe {
        *io_slot = slot;
        *io_mapped = mapped;
    }
    1
}

/* =================================== Unit Tests =================================== */
#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct MockHw {
        regs: std::collections::BTreeMap<u32, u32>,
        writes: Vec<(u32, u32)>,
        doorbells: Vec<u32>,
        flr_count: u32,
        auto_sem: Option<(*mut u32, u32)>,
        auto_sem_on_db: Option<u32>,
    }

    impl MockHw {
        fn new() -> Self {
            let mut regs = std::collections::BTreeMap::new();
            regs.insert(0x0, 0x1720_00a1); // GA102 Ampere
            regs.insert(0x11_83a4, 24 * 1024); // 24 GiB
            regs.insert(0x82_0c04, 1); // fuse bit0 set -> skip vga read
            Self {
                regs,
                writes: Vec::new(),
                doorbells: Vec::new(),
                flr_count: 0,
                auto_sem: None,
                auto_sem_on_db: None,
            }
        }
    }

    thread_local! {
        static MOCK_QPC: RefCell<(u64, u64)> = const { RefCell::new((1000, 100_000)) };
    }

    unsafe extern "C" fn mock_r32(ctx: *mut c_void, off: u32) -> u32 {
        let hw = unsafe { &*(ctx as *const MockHw) };
        hw.regs.get(&off).copied().unwrap_or(0)
    }

    unsafe extern "C" fn mock_w32(ctx: *mut c_void, off: u32, val: u32) {
        let hw = unsafe { &mut *(ctx as *mut MockHw) };
        hw.writes.push((off, val));
        hw.regs.insert(off, val);
        if off == GCL_DOORBELL {
            hw.doorbells.push(val);
            if let Some((ptr, tag)) = hw.auto_sem {
                let trigger = match hw.auto_sem_on_db {
                    Some(expect) => val == expect,
                    None => true,
                };
                if trigger {
                    unsafe { core::ptr::write_volatile(ptr, tag) };
                }
            }
        }
    }

    unsafe extern "C" fn mock_pci_cfg(
        ctx: *mut c_void,
        is_write: u32,
        off: u32,
        buf: *mut u8,
        len: u32,
    ) -> u32 {
        let hw = unsafe { &mut *(ctx as *mut MockHw) };
        if is_write != 0 {
            hw.flr_count += 1;
        } else if !buf.is_null() {
            unsafe { core::ptr::write_bytes(buf, 0, len as usize) };
            if off == 6 && len >= 2 {
                unsafe { *buf = 0x10 }; // PCI Status: Capabilities List
            } else if off == 0x34 && len >= 1 {
                unsafe { *buf = 0x78 }; // PCI Cap Ptr -> 0x78
            } else if off == 0x78 && len >= 2 {
                unsafe { *buf = 0x10 }; // PCIe Capability ID = 0x10
            }
        }
        len
    }

    unsafe extern "C" fn mock_qpc() -> u64 {
        MOCK_QPC.with(|c| {
            let mut m = c.borrow_mut();
            m.0 = m.0.wrapping_add(m.1);
            m.0
        })
    }

    unsafe extern "C" fn mock_delay(_us: u32, _allow_sleep: u32) {}
    unsafe extern "C" fn mock_barrier(_op: u32) {}

    fn mock_ops() -> GclRsHwOps {
        GclRsHwOps {
            mmio_r32: Some(mock_r32),
            mmio_w32: Some(mock_w32),
            bar1_r32: None,
            bar1_w32: None,
            pci_cfg_rw: Some(mock_pci_cfg),
            qpc_now: Some(mock_qpc),
            delay_us: Some(mock_delay),
            barrier_yield: Some(mock_barrier),
        }
    }

    struct ChanFixture {
        sem: Vec<u8>,
        gr_ring: Vec<u64>,
        ce2_ring: Vec<u64>,
        push: Vec<u8>,
        ce_ring_tag: Vec<u32>,
        ce2_ring_tag: Vec<u32>,
        graph_ring_tag: Vec<u32>,
        seq_diag: [u32; 4],
        vm_words: [u32; 64],
        hang_diag: [u32; 16],
        hang_mmu: [u32; 24],
        hang_ring: [u64; 3],
        hang_push: [u32; 8],
    }

    impl ChanFixture {
        fn new() -> Self {
            Self {
                sem: vec![0u8; 4096],
                gr_ring: vec![0u64; 512],
                ce2_ring: vec![0u64; 512],
                push: vec![0u8; 64 * 4096],
                ce_ring_tag: vec![0u32; 256],
                ce2_ring_tag: vec![0u32; 256],
                graph_ring_tag: vec![0u32; 16],
                seq_diag: [0; 4],
                vm_words: [0; 64],
                hang_diag: [0; 16],
                hang_mmu: [0; 24],
                hang_ring: [0; 3],
                hang_push: [0; 8],
            }
        }

        fn state(&mut self) -> GclRsChanState {
            GclRsChanState {
                bar0_len: 0x0100_0000,
                qpc_freq: 10_000_000,
                image_pa: 0x1000_0000,
                ap_addr1: 0x0020_0000,
                ce2_userd_pa: 0x0030_0000,
                local_mem_va: 0x80_8000_0000,
                local_mem_per_tpc: 0x40_0000,
                tex_pool_pa: 0x2000_0000,
                channel_state_lmem_va: 0,
                channel_state_lmem_tpc: 0,
                last_code_va: 0,
                pending_sem_val: 0,
                boot0: 0x1720_00a1,
                compute_class: 0xc7c0,
                copy_class: 0xc7b5,
                runlist: 0,
                ce2_runlist: 2,
                ce2_chid: 5,
                ce2_doorbell: 0x8002_0005,
                tex_pool_gen: 1,
                channel_state_tex_gen: 0,
                cb3_bytes: 0,
                cb4_bytes: 0,
                local_mem_max_sm_count: 0,
                channel_state_lmem_sm: 0,
                hw_ready: 1,
                ce_ready: 1,
                ce_disabled: 0,
                ce2_ready: 1,
                ce2_disabled: 0,
                allow_sleep: 0,
                last_window: 0xffff_ffff,
                tlb_dirty: 0,
                data_dirty: 0,
                push_init: 0,
                qmd0_init: 0,
                channel_state_init: 0,
                last_release_wfi: 0,
                reset_graphs_flag: 0,
                put: 0,
                next_tag: 0,
                pending_tag: 0,
                bank_tag: [0; 2],
                next_bank: 0,
                last_graph_handle: 0,
                ce2_put: 0,
                ce2_next_tag: 0,
                ce2_pending_tag: 0,
                ce2_synced_on_gr_tag: 0,
                ce_ring_idx: 0,
                ce2_ring_idx: 0,
                graph_ring_next: 0,
                pending_rc: 0,
                sem_cpu: self.sem.as_mut_ptr(),
                gr_ring: self.gr_ring.as_mut_ptr(),
                ce2_ring: self.ce2_ring.as_mut_ptr(),
                push_cpu: self.push.as_mut_ptr(),
                ce_ring_tag: self.ce_ring_tag.as_mut_ptr(),
                ce2_ring_tag: self.ce2_ring_tag.as_mut_ptr(),
                graph_ring_tag: self.graph_ring_tag.as_mut_ptr(),
                seq_diag: self.seq_diag.as_mut_ptr(),
                vm_words: self.vm_words.as_mut_ptr(),
                hang_diag: self.hang_diag.as_mut_ptr(),
                hang_mmu: self.hang_mmu.as_mut_ptr(),
                hang_ring: self.hang_ring.as_mut_ptr(),
                hang_push: self.hang_push.as_mut_ptr(),
            }
        }
    }

    #[test]
    fn test_is_pending_reconciles_gr_and_ce2() {
        let mut fx = ChanFixture::new();
        let mut cs = fx.state();
        cs.pending_tag = 7;
        cs.ce2_pending_tag = 4;
        unsafe {
            assert_eq!(gcl_rs_chan_is_pending(&mut cs), 1);
            // Complete CE2, GR still pending
            *(cs.sem_cpu.add(0x380) as *mut u32) = 4;
            assert_eq!(gcl_rs_chan_is_pending(&mut cs), 1);
            assert_eq!(cs.ce2_pending_tag, 0);
            assert_eq!(cs.ce2_synced_on_gr_tag, 4);
            // Complete GR
            *(cs.sem_cpu as *mut u32) = 7;
            assert_eq!(gcl_rs_chan_is_pending(&mut cs), 0);
            assert_eq!(cs.pending_tag, 0);
            assert_eq!(cs.pending_sem_val, 7);
        }
    }

    #[test]
    fn test_chan_reset_normal_and_fault_recovery() {
        let ops = mock_ops();
        let mut hw = MockHw::new();
        let mut fx = ChanFixture::new();
        let mut cs = fx.state();
        cs.next_tag = 12;
        cs.ce2_next_tag = 5;
        cs.pending_tag = 12;
        cs.ce2_pending_tag = 5;
        cs.ce_disabled = 1;
        cs.ce2_disabled = 1;
        cs.tlb_dirty = 1;

        // Clean PGRAPH -> normal soft reset updates semaphores to next_tag
        unsafe {
            assert_eq!(
                gcl_rs_chan_reset(&ops, &mut hw as *mut MockHw as *mut c_void, &mut cs),
                0
            );
            assert_eq!(*(cs.sem_cpu as *const u32), 12);
            assert_eq!(*(cs.sem_cpu.add(0x380) as *const u32), 5);
            assert_eq!(cs.ce2_synced_on_gr_tag, 5);
            assert_eq!(cs.reset_graphs_flag, 1);
            assert_eq!(cs.ce_disabled, 1); // unchanged on non-fault reset
        }

        // Faulty PGRAPH / timeout -> clears 0x400100, drains nr_get = nr_put,
        // advances semaphores & ce2_synced_on_gr_tag, resets last_window,
        // invalidates TLB, re-enables CE/CE2, never writes 0x400138/0x400500.
        hw.writes.clear();
        hw.regs.insert(0x400700, 1);
        hw.regs.insert(0x400100, 0x10);
        hw.regs.insert(0x10_0e30, 0x8000_0003); // PUT=3 with overflow bit set
        hw.regs.insert(0x10_0e2c, 0x0000_0001); // GET=1
        cs.next_tag = 21;
        cs.ce2_next_tag = 9;
        cs.ce2_synced_on_gr_tag = 4;
        cs.pending_rc = GCL_RS_RC_TIMEDOUT;
        cs.last_window = 0x55;
        cs.tlb_dirty = 1;
        cs.ce_disabled = 1;
        cs.ce2_disabled = 1;
        unsafe {
            assert_eq!(
                gcl_rs_chan_reset(&ops, &mut hw as *mut MockHw as *mut c_void, &mut cs),
                0
            );
            assert_eq!(*(cs.sem_cpu as *const u32), 21);
            assert_eq!(*(cs.sem_cpu.add(0x380) as *const u32), 9);
            assert_eq!(cs.ce2_synced_on_gr_tag, 9);
            assert_eq!(cs.last_window, 0xffff_ffff);
            assert_eq!(cs.tlb_dirty, 0);
            assert_eq!(cs.ce_disabled, 0);
            assert_eq!(cs.ce2_disabled, 0);
            assert!(hw.writes.iter().any(|&(o, v)| o == 0x400100 && v == 0x10));
            assert!(hw.writes.iter().any(|&(o, v)| o == 0x10_0e2c && v == 3));
            assert!(!hw.writes.iter().any(|&(o, _)| o == 0x400138 || o == 0x400500));
        }

        // Bus-lost sentinel (0xffffffff) must NOT trigger writes to 0x400100 or 0x10_0e2c.
        hw.writes.clear();
        hw.regs.insert(0x400100, 0xffff_ffff);
        hw.regs.insert(0x10_0e30, 0xffff_ffff);
        hw.regs.insert(0x10_0e2c, 0);
        cs.pending_rc = GCL_RS_RC_TIMEDOUT;
        unsafe {
            assert_eq!(
                gcl_rs_chan_reset(&ops, &mut hw as *mut MockHw as *mut c_void, &mut cs),
                0
            );
            assert!(!hw.writes.iter().any(|&(o, _)| o == 0x400100 || o == 0x10_0e2c));
        }
    }

    #[test]
    fn test_ce_copy_ex_sync_async_and_doorbell_probe() {
        MOCK_QPC.with(|c| *c.borrow_mut() = (1000, 100));
        let ops = mock_ops();
        let mut hw = MockHw::new();
        let mut fx = ChanFixture::new();
        let mut cs = fx.state();

        // Calibrated CE2 sync copy
        hw.auto_sem = Some((unsafe { cs.sem_cpu.add(0x380) as *mut u32 }, 1));
        unsafe {
            let rc = gcl_rs_chan_ce_copy_ex(
                &ops,
                &mut hw as *mut MockHw as *mut c_void,
                &mut cs,
                0x80_8000_0000,
                0x80_9000_0000,
                4096,
                0,
                1,
                core::ptr::null_mut(),
            );
            assert_eq!(rc, 0);
            assert_eq!(cs.ce2_put, 1);
            assert_eq!(cs.ce2_next_tag, 1);
            assert_eq!(hw.doorbells.last().copied(), Some(0x0002_0005));
        }

        // Uncalibrated CE2 doorbell probe discovers token and caches high bit
        cs.ce2_doorbell = 0;
        let mut toks = [0u32; 6];
        unsafe { gcl_rs_pkt_ce2_doorbell_tokens(cs.ce2_runlist, cs.ce2_chid, toks.as_mut_ptr(), 6) };
        hw.auto_sem = Some((unsafe { cs.sem_cpu.add(0x380) as *mut u32 }, 2));
        hw.auto_sem_on_db = Some(toks[2]);
        unsafe {
            let rc = gcl_rs_chan_ce_copy_ex(
                &ops,
                &mut hw as *mut MockHw as *mut c_void,
                &mut cs,
                0x80_8000_0000,
                0x80_9000_0000,
                4096,
                0,
                0,
                core::ptr::null_mut(),
            );
            assert_eq!(rc, 0);
            assert_eq!(cs.ce2_doorbell, 0x8000_0000 | toks[2]);
        }

        // Async copy returns tag immediately without waiting
        let mut out_tag = 0u32;
        hw.auto_sem = None;
        unsafe {
            let rc = gcl_rs_chan_ce_copy_ex(
                &ops,
                &mut hw as *mut MockHw as *mut c_void,
                &mut cs,
                0x80_8000_0000,
                0x80_9000_0000,
                8192,
                1,
                1,
                &mut out_tag,
            );
            assert_eq!(rc, 0);
            assert_eq!(out_tag, 3);
            assert_eq!(cs.ce2_pending_tag, 3);
        }
    }

    #[test]
    fn test_ce_copy_batch_and_copy2d() {
        MOCK_QPC.with(|c| *c.borrow_mut() = (1000, 100));
        let ops = mock_ops();
        let mut hw = MockHw::new();
        let mut fx = ChanFixture::new();
        let mut cs = fx.state();

        let items = [
            CeBatchItem { src_va: 0x80_8000_0000, dst_va: 0x80_9000_0000, len: 4096, pad: 0 },
            CeBatchItem { src_va: 0x80_8001_0000, dst_va: 0x80_9001_0000, len: 8192, pad: 0 },
        ];
        hw.auto_sem = Some((unsafe { cs.sem_cpu.add(0x380) as *mut u32 }, 1));
        unsafe {
            let rc = gcl_rs_chan_ce_copy_batch(
                &ops,
                &mut hw as *mut MockHw as *mut c_void,
                &mut cs,
                items.as_ptr(),
                2,
            );
            assert_eq!(rc, 0);
            assert_eq!(cs.ce2_put, 1);
            assert_eq!(cs.data_dirty, 1);
        }

        let d2d = GclRsD2d2d {
            src_va: 0x80_8000_0000,
            dst_va: 0x80_9000_0000,
            src_pitch: 512,
            dst_pitch: 512,
            width_in_bytes: 256,
            height: 4,
        };
        hw.auto_sem = Some((unsafe { cs.sem_cpu.add(0x380) as *mut u32 }, 2));
        unsafe {
            let rc = gcl_rs_chan_ce_copy2d(
                &ops,
                &mut hw as *mut MockHw as *mut c_void,
                &mut cs,
                &d2d,
                0,
            );
            assert_eq!(rc, 0);
            assert_eq!(cs.ce2_put, 2);
        }
    }

    #[test]
    fn test_fast_launch_and_graph_exec() {
        MOCK_QPC.with(|c| *c.borrow_mut() = (1000, 100));
        let ops = mock_ops();
        let mut hw = MockHw::new();
        let mut fx = ChanFixture::new();
        let mut cs = fx.state();

        let mut cb = vec![0u32; 2048];
        let mut qmd = vec![0u32; 1024];
        let mut launch = GclLaunchEx {
            magic: GCL6_MAGIC,
            grid: [4, 1, 1],
            block: [128, 1, 1],
            shared_bytes: 0,
            regs: 32,
            lmem_bytes: 0,
            prog_id: 1,
            buf_count: 0,
            param_bytes: 16,
            buf_ids: [0; 8],
            buf_offs: [0; 8],
            params: [0; 4096],
            rep: [0; 4],
        };
        launch.params[0] = 0xab;
        launch.params[15] = 0xcd;

        hw.auto_sem = Some((cs.sem_cpu as *mut u32, 1));
        unsafe {
            let rc = gcl_rs_chan_fast_launch(
                &ops,
                &mut hw as *mut MockHw as *mut c_void,
                &mut cs,
                &launch,
                cb.as_mut_ptr(),
                qmd.as_mut_ptr(),
            );
            assert_eq!(rc, 0);
            assert_eq!(cs.put, 1);
            assert_eq!(cs.channel_state_init, 1);
            assert_eq!(*((cb.as_ptr() as *const u8).add(0x160)), 0xab);
            assert_eq!(*((cb.as_ptr() as *const u8).add(0x16f)), 0xcd);
        }

        // Pipelined linear graph exec
        let ge = GclRsGraphExecIn {
            start_qmd_va: 0xbf_9000_0000,
            push_va: 0,
            dag_sem_va: 0,
            built_local_mem_va: cs.local_mem_va,
            built_local_mem_per_tpc: cs.local_mem_per_tpc,
            push_cpu: core::ptr::null(),
            handle: 1,
            is_dag: 0,
            push_words: 0,
            lmem_patch_off: 0,
            built_tex_gen: cs.tex_pool_gen,
            last_tag: 0,
        };
        let mut out_last_tag = 0u32;
        unsafe {
            let rc = gcl_rs_chan_graph_exec(
                &ops,
                &mut hw as *mut MockHw as *mut c_void,
                &mut cs,
                &ge,
                &mut out_last_tag,
            );
            assert_eq!(rc, 0);
            assert_eq!(out_last_tag, 2);
            assert_eq!(cs.pending_tag, 2);
            assert_eq!(cs.last_release_wfi, 1);
            assert_eq!(cs.graph_ring_next, 1);
        }
    }

    #[test]
    fn test_exec_pending_kernel_sync_and_async() {
        MOCK_QPC.with(|c| *c.borrow_mut() = (1000, 100));
        let ops = mock_ops();
        let mut hw = MockHw::new();
        let mut fx = ChanFixture::new();
        let mut cs = fx.state();

        let code = [0x11u8; 256];
        let mut code_cpu = vec![0u8; 4096];
        let mut cb2_cpu = vec![0u8; 65536];
        let mut cb_cpu = vec![0u32; 64 * 2048];
        let mut qmd_cpu = vec![0u32; 64 * 1024];
        let item = GclLaunchEx {
            magic: GCL6_MAGIC,
            grid: [2, 1, 1],
            block: [64, 1, 1],
            shared_bytes: 0,
            regs: 32,
            lmem_bytes: 0,
            prog_id: 1,
            buf_count: 0,
            param_bytes: 8,
            buf_ids: [0; 8],
            buf_offs: [0; 8],
            params: [0; 4096],
            rep: [0; 4],
        };
        let mut exec_in = GclRsKernelExecIn {
            items: &item,
            metas: core::ptr::null(),
            pending_code: code.as_ptr(),
            last_code_ptr: core::ptr::null(),
            pending_cb2: core::ptr::null(),
            last_cb2_ptr: core::ptr::null(),
            code_cpu: code_cpu.as_mut_ptr(),
            cb2_cpu: cb2_cpu.as_mut_ptr(),
            cb_cpu: cb_cpu.as_mut_ptr(),
            qmd_cpu: qmd_cpu.as_mut_ptr(),
            count: 1,
            use_meta: 0,
            pending_async: 0,
            pending_code_bytes: 256,
            last_code_bytes: 0,
            pending_cb2_bytes: 0,
            last_cb2_bytes: 0,
            pad0: 0,
        };
        hw.auto_sem = Some((cs.sem_cpu as *mut u32, 1));
        unsafe {
            let rc = gcl_rs_chan_exec_pending_kernel(
                &ops,
                &mut hw as *mut MockHw as *mut c_void,
                &mut cs,
                &mut exec_in,
            );
            assert_eq!(rc, 0);
            assert_eq!(code_cpu[0], 0x11);
            assert_eq!(cs.qmd0_init, 1);
            assert_eq!(cs.last_code_va, GCL_CODE_EXT_VA);
            assert_eq!(cs.pending_sem_val, 1);
        }
    }

    #[test]
    fn test_boot_probe_vbios_stage_and_teardown() {
        let ops = mock_ops();
        let mut hw = MockHw::new();
        hw.regs.insert(0x30_0000, 0xaa55_1234);
        hw.regs.insert(0x30_0004, 0xdead_beef);
        let (mut boot0, mut ccls, mut cpcls, mut mb, mut fuse, mut vga) = (0, 0, 0, 0, 0, 0);
        unsafe {
            assert_eq!(
                gcl_rs_boot_probe_regs(
                    &ops,
                    &mut hw as *mut MockHw as *mut c_void,
                    1,
                    &mut boot0,
                    &mut ccls,
                    &mut cpcls,
                    &mut mb,
                    &mut fuse,
                    &mut vga,
                ),
                1
            );
            assert_eq!(boot0, 0x1720_00a1);
            assert_eq!(ccls, 0xc7c0);
            assert_eq!(cpcls, 0xc7b5);
            assert_eq!(mb, 24 * 1024);
            assert_eq!(vga, 0);
            assert!(hw.flr_count > 0);

            let mut vbios = [0u32; 2];
            assert_eq!(
                gcl_rs_boot_dump_vbios(&ops, &mut hw as *mut MockHw as *mut c_void, vbios.as_mut_ptr(), 8),
                1
            );
            assert_eq!(vbios, [0xaa55_1234, 0xdead_beef]);

            let mut diag = [0u32; 4];
            let rpc = [0u32, 0, 1, 0, 1];
            assert_eq!(
                gcl_rs_boot_teardown_plan(&ops, &mut hw as *mut MockHw as *mut c_void, 1, -110, rpc.as_ptr(), diag.as_mut_ptr()),
                5
            );
            assert_eq!(
                gcl_rs_boot_teardown_plan(&ops, &mut hw as *mut MockHw as *mut c_void, 1, 0, rpc.as_ptr(), diag.as_mut_ptr()),
                2
            );
            assert_eq!(
                gcl_rs_boot_teardown_plan(&ops, &mut hw as *mut MockHw as *mut c_void, 0, -5, rpc.as_ptr(), diag.as_mut_ptr()),
                4
            );
        }
    }

    #[test]
    fn test_stage_copy_code_and_telemetry() {
        let sass = [0x42u8; 300];
        let mut stage = vec![0xffu8; 1024];
        let mut launch = GclLaunchEx {
            magic: 0,
            grid: [0; 3],
            block: [0; 3],
            shared_bytes: 0,
            regs: 0,
            lmem_bytes: 0,
            prog_id: 0,
            buf_count: 0,
            param_bytes: 0,
            buf_ids: [0; 8],
            buf_offs: [0; 8],
            params: [0; 4096],
            rep: [0; 4],
        };
        unsafe {
            assert_eq!(
                gcl_rs_hw_stage_copy_code(
                    stage.as_mut_ptr(),
                    1024,
                    sass.as_ptr(),
                    300,
                    0x1000,
                    0x2000,
                    16,
                    &mut launch,
                ),
                1
            );
            assert_eq!(stage[0], 0x42);
            assert_eq!(stage[299], 0x42);
            assert_eq!(stage[300], 0);
            assert_eq!(stage[511], 0);
            assert_eq!(launch.magic, GCL6_MAGIC);
            assert_eq!(launch.param_bytes, 20);
            assert_eq!(launch.regs, 16);
            assert_eq!(launch.grid[0], 1);
            assert_eq!(u64::from_le_bytes(launch.params[0..8].try_into().unwrap()), 0x1000);
            assert_eq!(u64::from_le_bytes(launch.params[8..16].try_into().unwrap()), 0x2000);
            assert_eq!(u32::from_le_bytes(launch.params[16..20].try_into().unwrap()), 32);
        }

        let ops = mock_ops();
        let mut hw = MockHw::new();
        let mut out6 = [0u64; 6];
        unsafe {
            gcl_rs_hw_read_telemetry(&ops, &mut hw as *mut MockHw as *mut c_void, 0x1000, 0, 7, 9, out6.as_mut_ptr());
            assert_eq!(out6[0], 7u64 << 32);
            assert_eq!(out6[5], 9u64 << 32);
        }
    }

    #[test]
    fn test_mmu_fill_big_sys_pfns_2m_and_4k() {
        #[repr(C)]
        struct FakeDma {
            handle: usize,
            cpu: *mut u64,
            pa: u64,
            bytes: usize,
        }
        let mut pde0 = vec![0u64; 512];
        let mut pt1 = vec![0u64; 512];
        let pde0_dma = [FakeDma { handle: 1, cpu: pde0.as_mut_ptr(), pa: 0x1000, bytes: 4096 }];
        let mut pts_p0 = Vec::with_capacity(256);
        for i in 0..256 {
            pts_p0.push(FakeDma {
                handle: 0,
                cpu: if i == 1 { pt1.as_mut_ptr() } else { core::ptr::null_mut() },
                pa: 0,
                bytes: 0,
            });
        }
        let pts_arr = [pts_p0.as_ptr() as *const c_void];

        // 512 contiguous 2 MiB-aligned PFNs + 4 scattered PFNs
        let mut pfns = Vec::with_capacity(516);
        for i in 0u64..512 {
            pfns.push(0x1000 + i);
        }
        pfns.extend_from_slice(&[0x5000, 0x5005, 0x5009, 0x500f]);

        let mut slot = 0u64;
        let mut mapped = 0u32;
        unsafe {
            assert_eq!(
                gcl_rs_mmu_fill_big_sys_pfns(
                    pde0_dma.as_ptr() as *const c_void,
                    pts_arr.as_ptr(),
                    core::mem::size_of::<FakeDma>() as u32,
                    core::mem::offset_of!(FakeDma, cpu) as u32,
                    1,
                    pfns.as_ptr(),
                    516,
                    516,
                    1,
                    &mut slot,
                    &mut mapped,
                ),
                1
            );
        }
        assert_eq!(slot, 516);
        assert_eq!(mapped, 516);
        assert_eq!(pde0[0], gcl_mmu_pte_sys_cached(0x1000u64 << 12));
        assert_eq!(pde0[1], 0);
        assert_eq!(pt1[0], gcl_mmu_pte_sys_cached(0x5000u64 << 12));
        assert_eq!(pt1[3], gcl_mmu_pte_sys_cached(0x500fu64 << 12));
    }

    #[test]
    fn test_wait_gr_tag_timeout_captures_hang_and_resets_state() {
        MOCK_QPC.with(|c| *c.borrow_mut() = (1000, 10_000_000));
        let ops = mock_ops();
        let mut hw = MockHw::new();
        hw.regs.insert(0x400108, 0x1111);
        hw.regs.insert(0x400700, 0x2222);
        hw.regs.insert(0x400704, 0x3333);
        hw.regs.insert(0x400708, 0x4444);
        let mut fx = ChanFixture::new();
        let mut cs = fx.state();
        cs.pending_tag = 9;
        cs.bank_tag = [8, 9];
        cs.push_init = 1;
        cs.qmd0_init = 1;
        cs.channel_state_init = 1;
        cs.graph_ring_next = 5;
        unsafe {
            let rc = gcl_rs_chan_wait_gr_tag(
                &ops,
                &mut hw as *mut MockHw as *mut c_void,
                &mut cs,
                9,
                1,
            );
            assert_eq!(rc, GCL_RS_RC_TIMEDOUT);
            assert_eq!(cs.pending_tag, 0);
            assert_eq!(cs.bank_tag, [0, 0]);
            assert_eq!(cs.push_init, 0);
            assert_eq!(cs.qmd0_init, 0);
            assert_eq!(cs.channel_state_init, 0);
            assert_eq!(cs.tlb_dirty, 1);
            assert_eq!(cs.last_window, 0xffff_ffff);
            assert_eq!(cs.reset_graphs_flag, 1);
            assert_eq!(cs.graph_ring_next, 0);
            assert_eq!(fx.seq_diag, [0x1111, 0x2222, 0x3333, 0x4444]);
        }
    }

    #[test]
    fn test_ce_copy_ex_probe_failure_falls_back_to_grce() {
        MOCK_QPC.with(|c| *c.borrow_mut() = (1000, 100));
        let ops = mock_ops();
        let mut hw = MockHw::new();
        let mut fx = ChanFixture::new();
        let mut cs = fx.state();
        cs.ce2_doorbell = 0; // force probe; no sem completion on CE2 tokens -> fallback to GRCE!
        hw.auto_sem = Some((cs.sem_cpu as *mut u32, 1)); // GR sem completes on GR doorbell (0 << 16)
        hw.auto_sem_on_db = Some(0);
        unsafe {
            let rc = gcl_rs_chan_ce_copy_ex(
                &ops,
                &mut hw as *mut MockHw as *mut c_void,
                &mut cs,
                0x80_8000_0000,
                0x80_9000_0000,
                4096,
                0,
                1,
                core::ptr::null_mut(),
            );
            assert_eq!(rc, 0);
            assert_eq!(cs.ce2_disabled, 1);
            assert_eq!(cs.ce2_ready, 0);
            assert_eq!(cs.put, 1);
            assert_eq!(cs.next_tag, 1);
        }
    }

    #[test]
    fn test_graph_exec_dag_non_pipelined_patches_lmem_and_zeros_dag_sem() {
        MOCK_QPC.with(|c| *c.borrow_mut() = (1000, 100));
        let ops = mock_ops();
        let mut hw = MockHw::new();
        let mut fx = ChanFixture::new();
        let mut cs = fx.state();
        cs.tex_pool_gen = 2; // mismatch with built_tex_gen=1 -> non-pipelined host PB copy!

        let mut dag_pb = [0u32; 32];
        // Place a valid LMEM patch site at offset 4 (needs >= offset+7 <= push_words)
        dag_pb[4] = 0x2002_01e4;
        dag_pb[7] = 0x2003_00b9;
        unsafe {
            core::ptr::write_bytes(cs.sem_cpu.add(0x200), 0xaa, 256);
        }
        let ge = GclRsGraphExecIn {
            start_qmd_va: 0xbf_9000_0000,
            push_va: 0xbf_9010_0000,
            dag_sem_va: GCL_CTRL_VA_BASE + 12 * GCL_PG + 0x200,
            built_local_mem_va: 0x80_8000_0000,
            built_local_mem_per_tpc: 0x40_0000,
            push_cpu: dag_pb.as_ptr(),
            handle: 7,
            is_dag: 1,
            push_words: 32,
            lmem_patch_off: 4,
            built_tex_gen: 1,
            last_tag: 0,
        };
        let mut out_last_tag = 0u32;
        unsafe {
            let rc = gcl_rs_chan_graph_exec(
                &ops,
                &mut hw as *mut MockHw as *mut c_void,
                &mut cs,
                &ge,
                &mut out_last_tag,
            );
            assert_eq!(rc, 0);
            assert_eq!(cs.last_graph_handle, 7);
            assert_eq!(cs.bank_tag[0], out_last_tag);
            assert_eq!(cs.next_bank, 1);
            assert_eq!(*cs.sem_cpu.add(0x200), 0);
            assert_eq!(*cs.sem_cpu.add(0x2ff), 0);
        }
    }

    #[test]
    fn test_null_guards() {
        let ops = mock_ops();
        unsafe {
            assert_eq!(gcl_rs_chan_wait_ce2_tag(core::ptr::null(), core::ptr::null_mut(), 1), GCL_RS_RC_INVAL);
            assert_eq!(gcl_rs_chan_wait_gr_tag(core::ptr::null(), core::ptr::null_mut(), core::ptr::null_mut(), 1, 0), GCL_RS_RC_INVAL);
            assert_eq!(gcl_rs_chan_wait_pending(core::ptr::null(), core::ptr::null_mut(), core::ptr::null_mut()), GCL_RS_RC_INVAL);
            assert_eq!(gcl_rs_chan_is_pending(core::ptr::null_mut()), 0);
            assert_eq!(gcl_rs_chan_reset(&ops, core::ptr::null_mut(), core::ptr::null_mut()), GCL_RS_RC_INVAL);
            assert_eq!(gcl_rs_chan_ce_copy_ex(core::ptr::null(), core::ptr::null_mut(), core::ptr::null_mut(), 0, 0, 0, 0, 0, core::ptr::null_mut()), GCL_RS_RC_INVAL);
            assert_eq!(gcl_rs_chan_ce_copy_batch(core::ptr::null(), core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null(), 0), GCL_RS_RC_NOTSUPP);
            assert_eq!(gcl_rs_chan_ce_copy2d(core::ptr::null(), core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null(), 0), GCL_RS_RC_INVAL);
            assert_eq!(gcl_rs_chan_exec_pending_kernel(core::ptr::null(), core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut()), GCL_RS_RC_INVAL);
            assert_eq!(gcl_rs_chan_fast_launch(core::ptr::null(), core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null(), core::ptr::null_mut(), core::ptr::null_mut()), GCL_RS_RC_INVAL);
            assert_eq!(gcl_rs_chan_graph_exec(core::ptr::null(), core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null(), core::ptr::null_mut()), GCL_RS_RC_INVAL);
            assert_eq!(gcl_rs_hw_stage_copy_code(core::ptr::null_mut(), 0, core::ptr::null(), 0, 0, 0, 0, core::ptr::null_mut()), 0);
            assert_eq!(gcl_rs_boot_stage_gsp_and_bind_flush(core::ptr::null(), core::ptr::null_mut(), core::ptr::null(), core::ptr::null_mut(), core::ptr::null_mut()), 0);
        }
    }

    #[test]
    fn test_boot_stage_gsp_and_bind_flush_full_rx() {
        #[repr(C)]
        struct FakeDma {
            handle: usize,
            cpu: *mut u8,
            pa: u64,
            bytes: usize,
        }
        let ops = mock_ops();
        let mut hw = MockHw::new();
        let pg = GCL_PG as usize;
        // 37 x 1 MiB RX chunks = 9472 pages (>= GCL_RX_TOTAL = 9309)
        let mut chunk_bufs: Vec<Vec<u8>> = (0..37).map(|_| vec![0u8; 256 * pg]).collect();
        let dmas: Vec<FakeDma> = chunk_bufs
            .iter_mut()
            .enumerate()
            .map(|(i, b)| FakeDma {
                handle: i + 1,
                cpu: b.as_mut_ptr(),
                pa: 0x1000_0000 + (i as u64) * 0x10_0000,
                bytes: 256 * pg,
            })
            .collect();
        let mut rx_tables = vec![0x5au8; GCL_RX_TABLES * pg];
        rx_tables[0] = 0x77;
        let mut fw_gsp = vec![0u8; (GCL_RX_IMAGE + 4) * pg];
        fw_gsp[2 * pg] = 0x99; // gsp_off = 2 * pg
        fw_gsp[pg] = 0xee; // sig_off = pg
        let mut fw_loader = vec![0u8; 108 + 5 * pg];
        fw_loader[52..56].copy_from_slice(&0x0001_0002u32.to_le_bytes());
        fw_loader[108] = 0x33;
        let mut wpr_meta = [0u64; 512];
        wpr_meta[0] = 0x1234_5678_9abc_def0;
        wpr_meta[14] = 0xaaa0;
        wpr_meta[21] = 0xbbb0;
        let mut boot_buf = vec![0u8; 7 * pg];

        let inp = GclRsBootStageIn {
            rx_chunks_base: dmas.as_ptr() as *const c_void,
            dma_stride: core::mem::size_of::<FakeDma>() as u32,
            cpu_off: core::mem::offset_of!(FakeDma, cpu) as u32,
            rx_chunk_count: dmas.len() as u32,
            pad0: 0,
            rx_tables_src: rx_tables.as_ptr(),
            fw_gsp: fw_gsp.as_ptr(),
            fw_gsp_len: fw_gsp.len(),
            gsp_off: 2 * pg,
            gsp_sig_off: pg,
            fw_loader: fw_loader.as_ptr(),
            fw_loader_len: fw_loader.len(),
            wpr_metadata: wpr_meta.as_ptr(),
            boot_buf_cpu: boot_buf.as_mut_ptr(),
            boot_buf_pa: 0x2000_0000,
            copy_pa: [0x1110, 0x2220, 0x3330],
            lib_pa: 0x4440,
            flush_pa: 0x0000_0123_4567_8900,
            wpr_fb: 0x6_0000_0000,
            wpr_first: 0x5_f000_0000,
            mask: 0xff_ffff_ffff,
            params5: [1, 2, 3, 4, 5],
        };
        let mut out_dma = [0u64; 8];
        let mut out_args = [0u64; 11];
        unsafe {
            assert_eq!(
                gcl_rs_boot_stage_gsp_and_bind_flush(
                    &ops,
                    &mut hw as *mut MockHw as *mut c_void,
                    &inp,
                    out_dma.as_mut_ptr(),
                    out_args.as_mut_ptr(),
                ),
                1
            );
        }
        assert_eq!(chunk_bufs[0][0], 0x77);
        assert_eq!(chunk_bufs[0][GCL_RX_TABLES * pg], 0x99);
        assert_eq!(boot_buf[0], 0x33);
        assert_eq!(boot_buf[5 * pg], 0xee);
        assert_eq!(out_dma[0], 0x1110);
        assert_eq!(out_dma[3], 0x2000_0000 + 6 * GCL_PG);
        assert_eq!(out_dma[4], 0xaaa0);
        assert_eq!(out_dma[5], 0xbbb0);
        assert_eq!(out_dma[7], 0x0001_0002);
        assert_eq!(out_args[5], 0x6_0000_0000);
        assert_eq!(out_args[9], out_dma[3]);
        assert_eq!(out_args[10], 1);
        assert_eq!(hw.regs.get(&GCL_FLUSH_HI).copied(), Some(0x1));
        assert_eq!(hw.regs.get(&GCL_FLUSH_LO).copied(), Some(0x2345_6789));
    }
}
