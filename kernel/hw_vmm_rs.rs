//! Freestanding `#![no_std]` VMM, VRAM span, user/big page-table, PDE0 split,
//! and peer BAR1 mapping engine migrated from `win/gcl_kmdf/gcl_hw.c`.
//!
//! All platform primitives (pool alloc/free, DMA alloc/free, mutex, wait_pending,
//! TLB invalidate, UM-state publish, memory barrier) are injected through
//! [`GclRsVmmOps`] so the module compiles identically for WDDM, KMDF, and host tests.

use core::ffi::c_void;
use core::ptr;

use crate::ce_mmu_rs::{
    GCL_RS_MMU_MODE_CLEAR, GCL_RS_MMU_MODE_SYS, GCL_RS_MMU_MODE_SYS_CACHED, GCL_RS_MMU_MODE_VID,
    GclRsVaRangePlan, gcl_rs_ce_mmu_big_slot_is_full_2m, gcl_rs_ce_mmu_classify_va_range,
    gcl_rs_ce_mmu_fill_big_range, gcl_rs_ce_mmu_fill_user_pts, gcl_rs_ce_should_use_hw_ce,
};
use crate::hw_chan_rs::gcl_rs_hw_stage_copy_code;
use crate::hw_packets::gcl_rs_pkt_sm_copy_u4_params;
use crate::mmu_pte::{
    gcl_bar1_is_ampere, gcl_hw_code_arena_chunks, gcl_hw_max_warps_per_sm, gcl_hw_slm_pool_layout,
    gcl_mmu_fill_split_pt, gcl_mmu_pde_sys, gcl_mmu_pte_sys_cached, gcl_mmu_pte_vid,
};
use crate::mmu_walk::{GCL_MMU_TARGET_SYS, gcl_rs_mmu_fill_pt0_contig};
use crate::qmd_graph::{
    GclBatchMeta, GclGraphPackCtx, GclLaunchEx, gcl_rs_dag_emit_pushbuf_ex,
    gcl_rs_dag_scan_header, gcl_rs_graph_commit_space, gcl_rs_graph_find_space,
    gcl_rs_graph_free_space, gcl_rs_graph_layout_nodes, gcl_rs_graph_pack_chunk,
};
use crate::qmd_rs::{
    GclCodeArenaPlan, GclCtrlPtPaIn, gcl_rs_qmd_code_arena_plan,
    gcl_rs_qmd_code_arena_stage_slice, gcl_rs_qmd_fill_arena_pagetables,
    gcl_rs_qmd_fill_ctrl_pagetables, gcl_rs_qmd_scan_max_lmem,
};
use crate::qmd_v3::lmem_high_size;
use crate::span_alloc::{
    GclSpan, GclVaSpan, gcl_rs_span_alloc, gcl_rs_span_alloc_top, gcl_rs_span_return_coalesced,
    gcl_rs_span_total_free_pages, gcl_rs_va_span_alloc, gcl_rs_va_span_return_coalesced,
    gcl_rs_vram_alloc_plan,
};
use crate::vaspace_layout::{
    GclVaspaceLayoutInput, GclVaspaceLayoutPlan, gcl_rs_plan_vaspace_layout,
};

pub const GCL_VMM_PG: u64 = 4096;
pub const GCL_VMM_RC_OK: i32 = 0;
pub const GCL_VMM_RC_NOMEM: i32 = -12;
pub const GCL_VMM_RC_NODEV: i32 = -19;
pub const GCL_VMM_RC_INVAL: i32 = -22;
pub const GCL_VMM_RC_NOTSUPP: i32 = -95;

const TAG_BIG_PT_ARR: u32 = u32::from_le_bytes(*b"BgPt");
const TAG_FREE_PT_BUF: u32 = u32::from_le_bytes(*b"GtPf");
const TAG_LMEM_CHUNK: u32 = u32::from_be_bytes(*b"mLcG");
const TAG_GRAPH_TMP: u32 = u32::from_be_bytes(*b"g6LG");
const TAG_GRAPH_UPD: u32 = u32::from_be_bytes(*b"g6GU");
const TAG_GRAPH_PUSH: u32 = u32::from_be_bytes(*b"g6DP");
const TAG_COPY_LAUNCH: u32 = u32::from_be_bytes(*b"xCpG");
const BIG_PT_ENTRIES: u64 = 256;
const BIG_PAGES_PER_PT: u64 = 512;
const FREE_PT_BATCH: usize = 32;
const MAX_PEER_BAR1_BYTES: u64 = 32u64 << 30;

/// Dedicated 3-level aliased High-LMEM VA region under PDE3[0]:
/// PDE2[16..80) = 4 TiB .. 20 TiB (16 TiB virtual span, well outside BigVa/CtrlExt).
pub const GCL_ALIAS_LMEM_PDE2_START: u32 = 16;
pub const GCL_ALIAS_LMEM_MAX_PDE2: u32 = 64;
pub const GCL_ALIAS_LMEM_VA_BASE: u64 = (GCL_ALIAS_LMEM_PDE2_START as u64) << 38;
const GCL_PDE2_SPAN_BYTES: u64 = 1u64 << 38; // 256 GiB per PDE2 entry
const GCL_HUGE_2M_BYTES: u64 = 0x20_0000;
const GCL_ALIAS_MAX_BACKING_BYTES: u64 = 512u64 << 20; // 512 MiB = 1 full PDE0 (256 x 2 MiB)
const GCL_MAX_LMEM_RAW_BYTES: u32 = 0x00ff_fda0;
const GCL6_DAG_FLAG_VALID: u64 = 1u64 << 31;
const GCL_CODE_ARENA_CHUNKS_MAX: u32 = 64;
const GCL_CODE_ARENA_CHUNK_BYTES: u32 = 2 * 1024 * 1024;
const GCL_CODE_MAX_PLUS_CB2: u32 = (1024 + 16) * 4096;
const GCL_CB3_MAX_BYTES: u32 = 16 * 4096;
const GCL_CB4_MAX_BYTES: u32 = 16 * 4096;

/// Layout-compatible with `GCL_DMA_BUF` (`sizeof == 32` on x64).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GclRsDmaBuf {
    pub handle: *mut c_void,
    pub cpu: *mut u8,
    pub pa: u64,
    pub bytes: usize,
}

impl GclRsDmaBuf {
    #[inline]
    pub const fn zeroed() -> Self {
        Self {
            handle: ptr::null_mut(),
            cpu: ptr::null_mut(),
            pa: 0,
            bytes: 0,
        }
    }
}

/// Platform hooks for VMM/MMU/VRAM management.
#[repr(C)]
pub struct GclRsVmmOps {
    pub alloc_pool: Option<unsafe extern "C" fn(bytes: u64, tag: u32) -> *mut c_void>,
    pub free_pool: Option<unsafe extern "C" fn(ptr: *mut c_void, tag: u32)>,
    pub alloc_dma:
        Option<unsafe extern "C" fn(ctx: *mut c_void, bytes: u64, out: *mut GclRsDmaBuf) -> u32>,
    pub free_dma: Option<unsafe extern "C" fn(buf: *mut GclRsDmaBuf)>,
    pub lock_acquire: Option<unsafe extern "C" fn(ctx: *mut c_void)>,
    pub lock_release: Option<unsafe extern "C" fn(ctx: *mut c_void)>,
    pub wait_pending: Option<unsafe extern "C" fn(ctx: *mut c_void) -> i32>,
    pub tlb_invalidate: Option<unsafe extern "C" fn(ctx: *mut c_void)>,
    pub publish_um: Option<unsafe extern "C" fn(ctx: *mut c_void)>,
    pub mem_barrier: Option<unsafe extern "C" fn()>,
}

/// Mutable view into the active device's page-table and span allocator state.
#[repr(C)]
pub struct GclRsVmmState {
    pub user_pts: *mut GclRsDmaBuf,
    pub big_pde0: *mut GclRsDmaBuf,
    pub big_pts: *mut *mut GclRsDmaBuf,
    pub vram_spans: *mut GclSpan,
    pub big_va_spans: *mut GclSpan,
    pub free_spans: *mut GclVaSpan,
    pub pde0_user: *mut u64,
    pub pde1: *mut u64,
    pub total_mapped_pages: *mut u64,
    pub last_window: *mut u32,
    pub tlb_dirty: *mut u8,
    pub data_dirty: *mut u8,
    pub staging_va: u64,
    pub bar1_mapped_base_pa: u64,
    pub bar1_mapped_bytes: u64,
    pub user_va_base: u64,
    pub big_va_base: u64,
    pub big_max_pages: u64,
    pub max_user_pts: u32,
    pub big_pde1_start: u32,
    pub big_pde1_count: u32,
    pub max_vram_spans: u32,
    pub max_va_spans: u32,
    pub user_pool_start_page: u32,
    pub max_user_pages: u32,
    pub hw_ready: u8,
    pub vram_ready: u8,
    pub bar1_window_active: u8,
    pub multi_gpu: u8,
}

#[inline]
unsafe fn vmm_barrier(ops: &GclRsVmmOps) {
    if let Some(f) = ops.mem_barrier {
        unsafe { f() };
    }
}

#[inline]
unsafe fn vmm_lock(ops: &GclRsVmmOps, ctx: *mut c_void) {
    if let Some(f) = ops.lock_acquire {
        unsafe { f(ctx) };
    }
}

#[inline]
unsafe fn vmm_unlock(ops: &GclRsVmmOps, ctx: *mut c_void) {
    if let Some(f) = ops.lock_release {
        unsafe { f(ctx) };
    }
}

#[inline]
unsafe fn vmm_wait_pending(ops: &GclRsVmmOps, ctx: *mut c_void) -> i32 {
    if let Some(f) = ops.wait_pending {
        unsafe { f(ctx) }
    } else {
        GCL_VMM_RC_OK
    }
}

#[inline]
unsafe fn vmm_tlb_inv(ops: &GclRsVmmOps, ctx: *mut c_void) {
    if let Some(f) = ops.tlb_invalidate {
        unsafe { f(ctx) };
    }
}

#[inline]
unsafe fn vmm_publish_um(ops: &GclRsVmmOps, ctx: *mut c_void) {
    if let Some(f) = ops.publish_um {
        unsafe { f(ctx) };
    }
}

#[inline]
unsafe fn vmm_alloc_dma(ops: &GclRsVmmOps, ctx: *mut c_void, bytes: u64) -> Option<GclRsDmaBuf> {
    let f = ops.alloc_dma?;
    let mut buf = GclRsDmaBuf::zeroed();
    if unsafe { f(ctx, bytes, &mut buf) } != 0 {
        Some(buf)
    } else {
        None
    }
}

#[inline]
unsafe fn vmm_free_dma(ops: &GclRsVmmOps, buf: &mut GclRsDmaBuf) {
    if let Some(f) = ops.free_dma {
        unsafe { f(buf) };
    }
}

#[inline]
unsafe fn vmm_alloc_pool(ops: &GclRsVmmOps, bytes: u64, tag: u32) -> *mut c_void {
    if let Some(f) = ops.alloc_pool {
        unsafe { f(bytes, tag) }
    } else {
        ptr::null_mut()
    }
}

#[inline]
unsafe fn vmm_free_pool(ops: &GclRsVmmOps, p: *mut c_void, tag: u32) {
    if !p.is_null() {
        if let Some(f) = ops.free_pool {
            unsafe { f(p, tag) };
        }
    }
}

#[inline]
unsafe fn set_u8_flag(p: *mut u8, val: u8) {
    if !p.is_null() {
        unsafe { ptr::write(p, val) };
    }
}

#[inline]
unsafe fn set_u32_val(p: *mut u32, val: u32) {
    if !p.is_null() && p.is_aligned() {
        unsafe { ptr::write(p, val) };
    }
}

#[inline]
unsafe fn valid_ops_state(ops: *const GclRsVmmOps, st: *const GclRsVmmState) -> bool {
    !ops.is_null() && ops.is_aligned() && !st.is_null() && st.is_aligned()
}

#[inline]
fn ceil_pages(size_bytes: u64) -> Option<u64> {
    if size_bytes == 0 {
        return Some(0);
    }
    size_bytes
        .checked_add(GCL_VMM_PG - 1)
        .map(|x| x / GCL_VMM_PG)
}

#[inline]
unsafe fn fill_big_range_raw(
    st: &GclRsVmmState,
    start_page: u64,
    page_count: u32,
    base_pa: u64,
    mode: u32,
) {
    unsafe {
        let _ = gcl_rs_ce_mmu_fill_big_range(
            st.big_pde0 as *const u8,
            st.big_pts as *const *const u8,
            core::mem::size_of::<GclRsDmaBuf>() as u32,
            core::mem::offset_of!(GclRsDmaBuf, cpu) as u32,
            st.big_pde1_count,
            start_page,
            page_count,
            base_pa,
            mode,
        );
    }
}

#[inline]
unsafe fn fill_user_pts_raw(
    st: &GclRsVmmState,
    start_page: u32,
    page_count: u32,
    pas_or_pfns: *const u64,
    base_pa: u64,
    mode: u32,
) -> u32 {
    unsafe {
        gcl_rs_ce_mmu_fill_user_pts(
            st.user_pts as *const u8,
            core::mem::size_of::<GclRsDmaBuf>() as u32,
            core::mem::offset_of!(GclRsDmaBuf, cpu) as u32,
            st.max_user_pts,
            start_page,
            page_count,
            pas_or_pfns,
            base_pa,
            mode,
        )
    }
}

#[inline]
unsafe fn commit_tlb_and_publish(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    clear_last_window: bool,
    defer_tlb: bool,
) {
    unsafe {
        if clear_last_window {
            set_u32_val(st.last_window, 0xffff_ffff);
        }
        set_u8_flag(st.data_dirty, 1);
        set_u8_flag(st.tlb_dirty, 1);
        if !defer_tlb {
            vmm_publish_um(ops, ctx);
            vmm_barrier(ops);
            vmm_tlb_inv(ops, ctx);
            set_u8_flag(st.tlb_dirty, 0);
        }
        vmm_publish_um(ops, ctx);
    }
}

unsafe fn ensure_user_pts_inner(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    first_pt: u32,
    last_pt: u32,
) -> i32 {
    if st.user_pts.is_null() || st.pde0_user.is_null() || last_pt >= st.max_user_pts {
        return GCL_VMM_RC_NOMEM;
    }
    let mut p = first_pt;
    while p <= last_pt {
        let slot = unsafe { &*st.user_pts.add(p as usize) };
        if slot.cpu.is_null() {
            let Some(mut new_pt) = (unsafe { vmm_alloc_dma(ops, ctx, GCL_VMM_PG) }) else {
                return GCL_VMM_RC_NOMEM;
            };
            unsafe {
                vmm_lock(ops, ctx);
                let slot_mut = &mut *st.user_pts.add(p as usize);
                if slot_mut.cpu.is_null() {
                    let pa = new_pt.pa;
                    *slot_mut = new_pt;
                    let pde_idx = (2usize).saturating_add(p as usize).saturating_mul(2).saturating_add(1);
                    ptr::write(st.pde0_user.add(pde_idx), gcl_mmu_pde_sys(pa));
                    new_pt.handle = ptr::null_mut();
                }
                vmm_unlock(ops, ctx);
                if !new_pt.handle.is_null() {
                    vmm_free_dma(ops, &mut new_pt);
                }
            }
        }
        match p.checked_add(1) {
            Some(next) => p = next,
            None => break,
        }
    }
    GCL_VMM_RC_OK
}

unsafe fn flush_free_pts_inner(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    free_pts: *mut GclRsDmaBuf,
    free_count: u32,
) {
    if free_count > 0 && !free_pts.is_null() {
        unsafe {
            let _ = vmm_wait_pending(ops, ctx);
            vmm_lock(ops, ctx);
            vmm_barrier(ops);
            vmm_tlb_inv(ops, ctx);
            vmm_unlock(ops, ctx);
            let mut i = 0u32;
            while i < free_count {
                let b = &mut *free_pts.add(i as usize);
                vmm_free_dma(ops, b);
                i += 1;
            }
        }
    }
    if !free_pts.is_null() {
        unsafe { vmm_free_pool(ops, free_pts as *mut c_void, TAG_FREE_PT_BUF) };
    }
}

unsafe fn split_big_leaf_pt_inner(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    p1: u32,
    p0: u32,
) -> i32 {
    if st.big_pde0.is_null()
        || st.big_pts.is_null()
        || p1 >= st.big_pde1_count
        || p0 >= BIG_PT_ENTRIES as u32
    {
        return GCL_VMM_RC_INVAL;
    }
    let mut need_split = false;
    unsafe {
        vmm_lock(ops, ctx);
        let pde0_buf = &*st.big_pde0.add(p1 as usize);
        let pts_arr = *st.big_pts.add(p1 as usize);
        if !pde0_buf.cpu.is_null() && !pts_arr.is_null() && (*pts_arr.add(p0 as usize)).cpu.is_null()
        {
            let pde0 = pde0_buf.cpu as *const u64;
            if (ptr::read(pde0.add((p0 as usize) * 2)) & 1) != 0 {
                need_split = true;
            }
        }
        vmm_unlock(ops, ctx);
    }
    if !need_split {
        return GCL_VMM_RC_OK;
    }
    let Some(mut new_pt) = (unsafe { vmm_alloc_dma(ops, ctx, GCL_VMM_PG) }) else {
        return GCL_VMM_RC_NOMEM;
    };
    unsafe {
        vmm_lock(ops, ctx);
        let pde0_buf = &*st.big_pde0.add(p1 as usize);
        let pts_arr = *st.big_pts.add(p1 as usize);
        if !pde0_buf.cpu.is_null() && !pts_arr.is_null() && (*pts_arr.add(p0 as usize)).cpu.is_null()
        {
            let pde0 = pde0_buf.cpu as *mut u64;
            let leaf_pte = ptr::read(pde0.add((p0 as usize) * 2));
            if (leaf_pte & 1) != 0 {
                gcl_mmu_fill_split_pt(new_pt.cpu as *mut u64, leaf_pte);
                vmm_barrier(ops);
                let pa = new_pt.pa;
                ptr::write(pts_arr.add(p0 as usize), new_pt);
                ptr::write(pde0.add((p0 as usize) * 2 + 1), gcl_mmu_pde_sys(pa));
                vmm_barrier(ops);
                ptr::write(pde0.add((p0 as usize) * 2), 0);
                new_pt.handle = ptr::null_mut();
            }
        }
        vmm_unlock(ops, ctx);
        if !new_pt.handle.is_null() {
            vmm_free_dma(ops, &mut new_pt);
        }
    }
    GCL_VMM_RC_OK
}

unsafe fn prep_big_pt_slot_inner(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    p1: u32,
    p0: u32,
    full_2m: bool,
    io_free_pts: &mut *mut GclRsDmaBuf,
    io_free_count: &mut u32,
) -> i32 {
    if st.big_pde0.is_null()
        || st.big_pts.is_null()
        || st.pde1.is_null()
        || p1 >= st.big_pde1_count
        || p0 >= BIG_PT_ENTRIES as u32
    {
        return GCL_VMM_RC_NOMEM;
    }

    let pde0_cpu = unsafe { (*st.big_pde0.add(p1 as usize)).cpu };
    if pde0_cpu.is_null() {
        let arr_bytes = BIG_PT_ENTRIES.saturating_mul(core::mem::size_of::<GclRsDmaBuf>() as u64);
        let mut pt_arr = unsafe { vmm_alloc_pool(ops, arr_bytes, TAG_BIG_PT_ARR) as *mut GclRsDmaBuf };
        if pt_arr.is_null() {
            return GCL_VMM_RC_NOMEM;
        }
        let Some(mut new_pde0) = (unsafe { vmm_alloc_dma(ops, ctx, GCL_VMM_PG) }) else {
            unsafe { vmm_free_pool(ops, pt_arr as *mut c_void, TAG_BIG_PT_ARR) };
            return GCL_VMM_RC_NOMEM;
        };
        unsafe {
            vmm_lock(ops, ctx);
            let dst_pde0 = &mut *st.big_pde0.add(p1 as usize);
            if dst_pde0.cpu.is_null() {
                let pa = new_pde0.pa;
                *dst_pde0 = new_pde0;
                ptr::write(st.big_pts.add(p1 as usize), pt_arr);
                let pde1_idx = st.big_pde1_start.saturating_add(p1) as usize;
                ptr::write(st.pde1.add(pde1_idx), gcl_mmu_pde_sys(pa));
                new_pde0.handle = ptr::null_mut();
                pt_arr = ptr::null_mut();
            }
            vmm_unlock(ops, ctx);
            if !new_pde0.handle.is_null() {
                vmm_free_dma(ops, &mut new_pde0);
            }
            if !pt_arr.is_null() {
                vmm_free_pool(ops, pt_arr as *mut c_void, TAG_BIG_PT_ARR);
            }
        }
    }

    let pts_arr = unsafe { *st.big_pts.add(p1 as usize) };
    if pts_arr.is_null() {
        return GCL_VMM_RC_NOMEM;
    }

    if full_2m {
        if !unsafe { (*pts_arr.add(p0 as usize)).cpu }.is_null() {
            if (*io_free_pts).is_null() {
                let buf_bytes =
                    (FREE_PT_BATCH as u64).saturating_mul(core::mem::size_of::<GclRsDmaBuf>() as u64);
                *io_free_pts =
                    unsafe { vmm_alloc_pool(ops, buf_bytes, TAG_FREE_PT_BUF) as *mut GclRsDmaBuf };
                if (*io_free_pts).is_null() {
                    return GCL_VMM_RC_NOMEM;
                }
            }
            if *io_free_count == FREE_PT_BATCH as u32 {
                unsafe {
                    let _ = vmm_wait_pending(ops, ctx);
                    vmm_lock(ops, ctx);
                    vmm_barrier(ops);
                    vmm_tlb_inv(ops, ctx);
                    vmm_unlock(ops, ctx);
                    let mut fi = 0u32;
                    while fi < *io_free_count {
                        vmm_free_dma(ops, &mut *(*io_free_pts).add(fi as usize));
                        fi += 1;
                    }
                }
                *io_free_count = 0;
            }
            unsafe {
                vmm_lock(ops, ctx);
                let cur_arr = *st.big_pts.add(p1 as usize);
                if !cur_arr.is_null() && !(*cur_arr.add(p0 as usize)).cpu.is_null() {
                    let pde0 = (*st.big_pde0.add(p1 as usize)).cpu as *mut u64;
                    ptr::write(pde0.add((p0 as usize) * 2 + 1), 0);
                    ptr::write(
                        (*io_free_pts).add(*io_free_count as usize),
                        *cur_arr.add(p0 as usize),
                    );
                    *io_free_count += 1;
                    ptr::write(cur_arr.add(p0 as usize), GclRsDmaBuf::zeroed());
                    set_u8_flag(st.tlb_dirty, 1);
                }
                vmm_unlock(ops, ctx);
            }
        }
    } else if unsafe { (*pts_arr.add(p0 as usize)).cpu }.is_null() {
        let sst = unsafe { split_big_leaf_pt_inner(ops, ctx, st, p1, p0) };
        if sst != GCL_VMM_RC_OK {
            return sst;
        }
        if unsafe { (*pts_arr.add(p0 as usize)).cpu }.is_null() {
            let Some(mut new_pt) = (unsafe { vmm_alloc_dma(ops, ctx, GCL_VMM_PG) }) else {
                return GCL_VMM_RC_NOMEM;
            };
            unsafe {
                vmm_lock(ops, ctx);
                let cur_arr = *st.big_pts.add(p1 as usize);
                if !cur_arr.is_null() && (*cur_arr.add(p0 as usize)).cpu.is_null() {
                    let pde0 = (*st.big_pde0.add(p1 as usize)).cpu as *mut u64;
                    let leaf_pte = ptr::read(pde0.add((p0 as usize) * 2));
                    if (leaf_pte & 1) != 0 {
                        gcl_mmu_fill_split_pt(new_pt.cpu as *mut u64, leaf_pte);
                        vmm_barrier(ops);
                    }
                    let pa = new_pt.pa;
                    ptr::write(cur_arr.add(p0 as usize), new_pt);
                    ptr::write(pde0.add((p0 as usize) * 2 + 1), gcl_mmu_pde_sys(pa));
                    vmm_barrier(ops);
                    ptr::write(pde0.add((p0 as usize) * 2), 0);
                    new_pt.handle = ptr::null_mut();
                }
                vmm_unlock(ops, ctx);
                if !new_pt.handle.is_null() {
                    vmm_free_dma(ops, &mut new_pt);
                }
            }
        }
    }
    GCL_VMM_RC_OK
}

unsafe fn prep_big_range_contig_inner(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    start_page: u64,
    page_count: u32,
    base_pa: u64,
) -> i32 {
    if page_count == 0 {
        return GCL_VMM_RC_OK;
    }
    let Some(end_page) = start_page.checked_add(page_count as u64) else {
        return GCL_VMM_RC_INVAL;
    };
    let mut pt_abs = start_page / BIG_PAGES_PER_PT;
    let last_pt_abs = (end_page - 1) / BIG_PAGES_PER_PT;
    let mut free_pts: *mut GclRsDmaBuf = ptr::null_mut();
    let mut free_count: u32 = 0;
    let mut rc = GCL_VMM_RC_OK;

    while pt_abs <= last_pt_abs {
        let full_2m = gcl_rs_ce_mmu_big_slot_is_full_2m(pt_abs, start_page, end_page, base_pa) != 0;
        let p1 = (pt_abs / BIG_PT_ENTRIES) as u32;
        let p0 = (pt_abs % BIG_PT_ENTRIES) as u32;
        rc = unsafe {
            prep_big_pt_slot_inner(
                ops,
                ctx,
                st,
                p1,
                p0,
                full_2m,
                &mut free_pts,
                &mut free_count,
            )
        };
        if rc != GCL_VMM_RC_OK {
            break;
        }
        pt_abs += 1;
    }
    unsafe { flush_free_pts_inner(ops, ctx, free_pts, free_count) };
    rc
}

unsafe fn split_partial_big_range_inner(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    start_page: u64,
    page_count: u32,
    force: bool,
) -> i32 {
    if page_count == 0 {
        return GCL_VMM_RC_OK;
    }
    let Some(end_page) = start_page.checked_add(page_count as u64) else {
        return GCL_VMM_RC_INVAL;
    };
    let mut pt_abs = start_page / BIG_PAGES_PER_PT;
    let last_pt_abs = (end_page - 1) / BIG_PAGES_PER_PT;
    while pt_abs <= last_pt_abs {
        let pt_start = pt_abs * BIG_PAGES_PER_PT;
        let pt_end = pt_start + BIG_PAGES_PER_PT;
        if pt_start < start_page || pt_end > end_page {
            let p1 = (pt_abs / BIG_PT_ENTRIES) as u32;
            let p0 = (pt_abs % BIG_PT_ENTRIES) as u32;
            let sst = unsafe { split_big_leaf_pt_inner(ops, ctx, st, p1, p0) };
            if sst != GCL_VMM_RC_OK && !force {
                return sst;
            }
        }
        pt_abs += 1;
    }
    GCL_VMM_RC_OK
}

unsafe fn map_pages_inner(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    page_pas: *const u64,
    vid_base_pa: u64,
    page_count: u32,
    out_gpu_va: *mut u64,
) -> i32 {
    if page_count == 0 || out_gpu_va.is_null() || (page_pas.is_null() && vid_base_pa == 0) {
        return GCL_VMM_RC_INVAL;
    }
    if st.hw_ready == 0 {
        return GCL_VMM_RC_NODEV;
    }
    let mut start_page: u32 = 0;
    unsafe {
        vmm_lock(ops, ctx);
        if st.hw_ready == 0 {
            vmm_unlock(ops, ctx);
            return GCL_VMM_RC_NODEV;
        }
        if gcl_rs_va_span_alloc(st.free_spans, st.max_va_spans, page_count, &mut start_page) == 0 {
            vmm_unlock(ops, ctx);
            return GCL_VMM_RC_NOMEM;
        }
        vmm_unlock(ops, ctx);
    }
    let first_pt = start_page / 512;
    let last_pt = start_page.saturating_add(page_count - 1) / 512;
    let pst = unsafe { ensure_user_pts_inner(ops, ctx, st, first_pt, last_pt) };
    if pst != GCL_VMM_RC_OK {
        unsafe {
            vmm_lock(ops, ctx);
            gcl_rs_va_span_return_coalesced(st.free_spans, st.max_va_spans, start_page, page_count);
            vmm_unlock(ops, ctx);
        }
        return pst;
    }
    let mode = if !page_pas.is_null() {
        GCL_RS_MMU_MODE_SYS
    } else {
        GCL_RS_MMU_MODE_VID
    };
    unsafe {
        vmm_lock(ops, ctx);
        if fill_user_pts_raw(st, start_page, page_count, page_pas, vid_base_pa, mode) == 0 {
            gcl_rs_va_span_return_coalesced(st.free_spans, st.max_va_spans, start_page, page_count);
            vmm_unlock(ops, ctx);
            return GCL_VMM_RC_NOMEM;
        }
        if !st.total_mapped_pages.is_null() {
            let cur = ptr::read(st.total_mapped_pages);
            ptr::write(st.total_mapped_pages, cur.saturating_add(page_count as u64));
        }
        commit_tlb_and_publish(ops, ctx, st, false, false);
        vmm_unlock(ops, ctx);
        ptr::write(
            out_gpu_va,
            st.user_va_base.wrapping_add((start_page as u64).wrapping_mul(GCL_VMM_PG)),
        );
    }
    GCL_VMM_RC_OK
}

unsafe fn unmap_pages_inner(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    gpu_va: u64,
    page_count: u32,
) -> i32 {
    if page_count == 0 || gpu_va < st.user_va_base {
        return GCL_VMM_RC_OK;
    }
    let start_page64 = (gpu_va - st.user_va_base) / GCL_VMM_PG;
    if start_page64 < st.user_pool_start_page as u64
        || page_count > st.max_user_pages
        || start_page64 > (st.max_user_pages - page_count) as u64
    {
        return GCL_VMM_RC_INVAL;
    }
    let start_page = start_page64 as u32;
    let wst = unsafe { vmm_wait_pending(ops, ctx) };
    if wst != GCL_VMM_RC_OK {
        return wst;
    }
    unsafe {
        vmm_lock(ops, ctx);
        if st.hw_ready == 0 {
            vmm_unlock(ops, ctx);
            return GCL_VMM_RC_NODEV;
        }
        let _ = fill_user_pts_raw(
            st,
            start_page,
            page_count,
            ptr::null(),
            0,
            GCL_RS_MMU_MODE_CLEAR,
        );
        if !st.total_mapped_pages.is_null() {
            let cur = ptr::read(st.total_mapped_pages);
            if cur >= page_count as u64 {
                ptr::write(st.total_mapped_pages, cur - page_count as u64);
            }
        }
        commit_tlb_and_publish(ops, ctx, st, false, false);
        gcl_rs_va_span_return_coalesced(st.free_spans, st.max_va_spans, start_page, page_count);
        vmm_unlock(ops, ctx);
    }
    GCL_VMM_RC_OK
}

unsafe fn map_big_contig_inner(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    base_pa: u64,
    page_count: u32,
    is_sys: bool,
    out_gpu_va: *mut u64,
) -> i32 {
    if page_count == 0 || out_gpu_va.is_null() {
        return GCL_VMM_RC_INVAL;
    }
    let mut start_page: u64 = 0;
    unsafe {
        vmm_lock(ops, ctx);
        if gcl_rs_span_alloc(
            st.big_va_spans,
            st.max_va_spans,
            page_count as u64,
            BIG_PAGES_PER_PT,
            1,
            &mut start_page,
        ) == 0
        {
            vmm_unlock(ops, ctx);
            return GCL_VMM_RC_NOMEM;
        }
        vmm_unlock(ops, ctx);
    }
    let prep = unsafe { prep_big_range_contig_inner(ops, ctx, st, start_page, page_count, base_pa) };
    if prep != GCL_VMM_RC_OK {
        unsafe {
            vmm_lock(ops, ctx);
            gcl_rs_span_return_coalesced(
                st.big_va_spans,
                st.max_va_spans,
                start_page,
                page_count as u64,
            );
            vmm_unlock(ops, ctx);
        }
        return prep;
    }
    unsafe {
        let _ = vmm_wait_pending(ops, ctx);
        vmm_lock(ops, ctx);
        let mode = if is_sys {
            GCL_RS_MMU_MODE_SYS
        } else {
            GCL_RS_MMU_MODE_VID
        };
        fill_big_range_raw(st, start_page, page_count, base_pa, mode);
        commit_tlb_and_publish(ops, ctx, st, false, false);
        vmm_unlock(ops, ctx);
        ptr::write(
            out_gpu_va,
            st.big_va_base.wrapping_add(start_page.wrapping_mul(GCL_VMM_PG)),
        );
    }
    GCL_VMM_RC_OK
}

unsafe fn unmap_big_vram_inner(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    gpu_va: u64,
    page_count: u32,
    force: bool,
) -> i32 {
    if page_count == 0 || gpu_va < st.big_va_base {
        return GCL_VMM_RC_OK;
    }
    let start_page = (gpu_va - st.big_va_base) / GCL_VMM_PG;
    if start_page >= st.big_max_pages || (page_count as u64) > st.big_max_pages - start_page {
        return GCL_VMM_RC_INVAL;
    }
    let wst = unsafe { vmm_wait_pending(ops, ctx) };
    if wst != GCL_VMM_RC_OK && !force {
        return wst;
    }
    let sst = unsafe { split_partial_big_range_inner(ops, ctx, st, start_page, page_count, force) };
    if sst != GCL_VMM_RC_OK && !force {
        return sst;
    }
    unsafe {
        vmm_lock(ops, ctx);
        fill_big_range_raw(st, start_page, page_count, 0, GCL_RS_MMU_MODE_CLEAR);
        commit_tlb_and_publish(ops, ctx, st, false, false);
        gcl_rs_span_return_coalesced(
            st.big_va_spans,
            st.max_va_spans,
            start_page,
            page_count as u64,
        );
        vmm_unlock(ops, ctx);
    }
    GCL_VMM_RC_OK
}

unsafe fn alloc_vram_inner(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    size_bytes: u64,
    prefer_bar1: bool,
    out_gpu_va: *mut u64,
    out_phys_base: *mut u64,
    out_page_count: *mut u32,
) -> i32 {
    let Some(need_pages) = ceil_pages(size_bytes) else {
        return GCL_VMM_RC_NOMEM;
    };
    if st.hw_ready == 0
        || st.vram_ready == 0
        || st.staging_va == 0
        || need_pages == 0
        || need_pages > st.big_max_pages
        || out_gpu_va.is_null()
        || out_phys_base.is_null()
        || out_page_count.is_null()
    {
        return GCL_VMM_RC_NOMEM;
    }
    let mut start_page: u64 = 0;
    unsafe {
        vmm_lock(ops, ctx);
        if gcl_rs_vram_alloc_plan(
            st.vram_spans,
            st.max_vram_spans,
            need_pages,
            st.bar1_mapped_base_pa,
            st.bar1_mapped_bytes,
            u8::from(prefer_bar1),
            st.bar1_window_active,
            0,
            st.multi_gpu,
            &mut start_page,
        ) == 0
        {
            vmm_unlock(ops, ctx);
            return GCL_VMM_RC_NOMEM;
        }
        vmm_unlock(ops, ctx);
    }
    let phys = start_page.wrapping_mul(GCL_VMM_PG);
    let pages = need_pages as u32;
    let map_rc = if need_pages >= BIG_PAGES_PER_PT {
        unsafe { map_big_contig_inner(ops, ctx, st, phys, pages, false, out_gpu_va) }
    } else {
        let small =
            unsafe { map_pages_inner(ops, ctx, st, ptr::null(), phys, pages, out_gpu_va) };
        if small != GCL_VMM_RC_OK {
            unsafe { map_big_contig_inner(ops, ctx, st, phys, pages, false, out_gpu_va) }
        } else {
            small
        }
    };
    if map_rc != GCL_VMM_RC_OK {
        unsafe {
            vmm_lock(ops, ctx);
            gcl_rs_span_return_coalesced(st.vram_spans, st.max_vram_spans, start_page, need_pages);
            vmm_unlock(ops, ctx);
        }
        return map_rc;
    }
    unsafe {
        ptr::write(out_phys_base, phys);
        ptr::write(out_page_count, pages);
    }
    GCL_VMM_RC_OK
}

/* ==================== Exported C ABI Entry Points ==================== */

/// # Safety
/// `ops`, `st`, and non-null output pointers must be valid and properly aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_ensure_user_pts(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    first_pt: u32,
    last_pt: u32,
) -> i32 {
    if !unsafe { valid_ops_state(ops, st) } {
        return GCL_VMM_RC_INVAL;
    }
    unsafe { ensure_user_pts_inner(&*ops, ctx, &*st, first_pt, last_pt) }
}

/// # Safety
/// `ops` must be valid; `free_pts` must hold at least `free_count` entries if non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_flush_free_pts(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    free_pts: *mut GclRsDmaBuf,
    free_count: u32,
) {
    if ops.is_null() || !ops.is_aligned() {
        return;
    }
    unsafe { flush_free_pts_inner(&*ops, ctx, free_pts, free_count) };
}

/// # Safety
/// `ops`, `st`, `io_free_pts`, and `io_free_count` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_prep_big_pt_slot(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    p1: u32,
    p0: u32,
    full_2m: u32,
    io_free_pts: *mut *mut GclRsDmaBuf,
    io_free_count: *mut u32,
) -> i32 {
    if !unsafe { valid_ops_state(ops, st) }
        || io_free_pts.is_null()
        || !io_free_pts.is_aligned()
        || io_free_count.is_null()
        || !io_free_count.is_aligned()
    {
        return GCL_VMM_RC_INVAL;
    }
    unsafe {
        prep_big_pt_slot_inner(
            &*ops,
            ctx,
            &*st,
            p1,
            p0,
            full_2m != 0,
            &mut *io_free_pts,
            &mut *io_free_count,
        )
    }
}

/// # Safety
/// `ops`, `st`, and `out_gpu_va` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_map_pages(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    page_pas: *const u64,
    vid_base_pa: u64,
    page_count: u32,
    out_gpu_va: *mut u64,
) -> i32 {
    if !unsafe { valid_ops_state(ops, st) } {
        return GCL_VMM_RC_INVAL;
    }
    unsafe { map_pages_inner(&*ops, ctx, &*st, page_pas, vid_base_pa, page_count, out_gpu_va) }
}

/// # Safety
/// `ops` and `st` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_unmap_pages(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    gpu_va: u64,
    page_count: u32,
) -> i32 {
    if !unsafe { valid_ops_state(ops, st) } {
        return GCL_VMM_RC_INVAL;
    }
    unsafe { unmap_pages_inner(&*ops, ctx, &*st, gpu_va, page_count) }
}

/// # Safety
/// `ops`, `st`, and `out_gpu_va` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_map_big_contig(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    base_pa: u64,
    page_count: u32,
    is_sys: u32,
    out_gpu_va: *mut u64,
) -> i32 {
    if !unsafe { valid_ops_state(ops, st) } {
        return GCL_VMM_RC_INVAL;
    }
    unsafe {
        map_big_contig_inner(
            &*ops,
            ctx,
            &*st,
            base_pa,
            page_count,
            is_sys != 0,
            out_gpu_va,
        )
    }
}

/// # Safety
/// `ops` and `st` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_map_sys_at_va(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    target_gpu_va: u64,
    peer_bar1_pa: u64,
    size_bytes: u64,
    cached: u32,
    defer_tlb: u32,
) -> i32 {
    if !unsafe { valid_ops_state(ops, st) } {
        return GCL_VMM_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let st_ref = unsafe { &*st };
    if st_ref.hw_ready == 0 || peer_bar1_pa == 0 || (peer_bar1_pa & (GCL_VMM_PG - 1)) != 0 {
        return GCL_VMM_RC_INVAL;
    }
    let mut vp = GclRsVaRangePlan::default();
    if unsafe {
        gcl_rs_ce_mmu_classify_va_range(
            target_gpu_va,
            size_bytes,
            1,
            st_ref.user_va_base,
            st_ref.max_user_pts,
            st_ref.big_va_base,
            st_ref.big_max_pages,
            &mut vp,
        )
    } == 0
    {
        return GCL_VMM_RC_INVAL;
    }
    let mode = if cached != 0 {
        GCL_RS_MMU_MODE_SYS_CACHED
    } else {
        GCL_RS_MMU_MODE_SYS
    };
    if vp.kind == 1 {
        let pst = unsafe {
            ensure_user_pts_inner(ops_ref, ctx, st_ref, vp.first_pt as u32, vp.last_pt as u32)
        };
        if pst != GCL_VMM_RC_OK {
            return pst;
        }
        unsafe {
            vmm_lock(ops_ref, ctx);
            if fill_user_pts_raw(
                st_ref,
                vp.start_page as u32,
                vp.page_count,
                ptr::null(),
                peer_bar1_pa,
                mode,
            ) == 0
            {
                vmm_unlock(ops_ref, ctx);
                return GCL_VMM_RC_NOMEM;
            }
        }
    } else {
        let prep = unsafe {
            prep_big_range_contig_inner(
                ops_ref,
                ctx,
                st_ref,
                vp.start_page,
                vp.page_count,
                peer_bar1_pa,
            )
        };
        if prep != GCL_VMM_RC_OK {
            return prep;
        }
        unsafe {
            vmm_lock(ops_ref, ctx);
            fill_big_range_raw(st_ref, vp.start_page, vp.page_count, peer_bar1_pa, mode);
        }
    }
    unsafe {
        set_u8_flag(st_ref.tlb_dirty, 1);
        vmm_barrier(ops_ref);
        if defer_tlb == 0 {
            vmm_tlb_inv(ops_ref, ctx);
            set_u8_flag(st_ref.tlb_dirty, 0);
        }
        vmm_publish_um(ops_ref, ctx);
        vmm_unlock(ops_ref, ctx);
    }
    GCL_VMM_RC_OK
}

/// # Safety
/// `ops` and `st` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_unmap_peer_at_va(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    target_gpu_va: u64,
    size_bytes: u64,
    defer_tlb: u32,
) {
    if !unsafe { valid_ops_state(ops, st) } {
        return;
    }
    let ops_ref = unsafe { &*ops };
    let st_ref = unsafe { &*st };
    if st_ref.hw_ready == 0 {
        return;
    }
    let mut vp = GclRsVaRangePlan::default();
    if unsafe {
        gcl_rs_ce_mmu_classify_va_range(
            target_gpu_va,
            size_bytes,
            0,
            st_ref.user_va_base,
            st_ref.max_user_pts,
            st_ref.big_va_base,
            st_ref.big_max_pages,
            &mut vp,
        )
    } == 0
    {
        return;
    }
    unsafe {
        vmm_lock(ops_ref, ctx);
        if vp.kind == 1 {
            let _ = fill_user_pts_raw(
                st_ref,
                vp.start_page as u32,
                vp.page_count,
                ptr::null(),
                0,
                GCL_RS_MMU_MODE_CLEAR,
            );
        } else {
            fill_big_range_raw(
                st_ref,
                vp.start_page,
                vp.page_count,
                0,
                GCL_RS_MMU_MODE_CLEAR,
            );
        }
        set_u8_flag(st_ref.tlb_dirty, 1);
        vmm_barrier(ops_ref);
        if defer_tlb == 0 {
            vmm_tlb_inv(ops_ref, ctx);
            set_u8_flag(st_ref.tlb_dirty, 0);
        }
        vmm_publish_um(ops_ref, ctx);
        vmm_unlock(ops_ref, ctx);
    }
}

/// # Safety
/// `ops`, `st`, `out_gpu_va`, and `out_pages` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_map_peer_bar1(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    peer_bar1_pa: u64,
    size_bytes: u64,
    out_gpu_va: *mut u64,
    out_pages: *mut u32,
) -> i32 {
    if !unsafe { valid_ops_state(ops, st) }
        || out_gpu_va.is_null()
        || !out_gpu_va.is_aligned()
        || out_pages.is_null()
        || !out_pages.is_aligned()
    {
        return GCL_VMM_RC_INVAL;
    }
    unsafe {
        ptr::write(out_gpu_va, 0);
        ptr::write(out_pages, 0);
    }
    let st_ref = unsafe { &*st };
    let aligned_pa = peer_bar1_pa & !(GCL_VMM_PG - 1);
    let off = peer_bar1_pa - aligned_pa;
    let Some(total_raw) = off.checked_add(size_bytes).and_then(|x| x.checked_add(GCL_VMM_PG - 1))
    else {
        return GCL_VMM_RC_INVAL;
    };
    let total = total_raw & !(GCL_VMM_PG - 1);
    if st_ref.hw_ready == 0 || peer_bar1_pa == 0 || size_bytes == 0 || total > MAX_PEER_BAR1_BYTES {
        return GCL_VMM_RC_INVAL;
    }
    let pages = (total / GCL_VMM_PG) as u32;
    let mut va = 0u64;
    let rc = unsafe { map_big_contig_inner(&*ops, ctx, st_ref, aligned_pa, pages, true, &mut va) };
    if rc != GCL_VMM_RC_OK {
        return rc;
    }
    unsafe {
        ptr::write(out_gpu_va, va.wrapping_add(off));
        ptr::write(out_pages, pages);
    }
    GCL_VMM_RC_OK
}

/// # Safety
/// `ops` and `st` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_unmap_big_vram(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    gpu_va: u64,
    page_count: u32,
    force: u32,
) -> i32 {
    if !unsafe { valid_ops_state(ops, st) } {
        return GCL_VMM_RC_INVAL;
    }
    unsafe { unmap_big_vram_inner(&*ops, ctx, &*st, gpu_va, page_count, force != 0) }
}

/// # Safety
/// `ops`, `st`, `out_gpu_va`, `out_phys_base`, and `out_page_count` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_alloc_vram(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    size_bytes: u64,
    prefer_bar1: u32,
    out_gpu_va: *mut u64,
    out_phys_base: *mut u64,
    out_page_count: *mut u32,
) -> i32 {
    if !unsafe { valid_ops_state(ops, st) } {
        return GCL_VMM_RC_INVAL;
    }
    unsafe {
        alloc_vram_inner(
            &*ops,
            ctx,
            &*st,
            size_bytes,
            prefer_bar1 != 0,
            out_gpu_va,
            out_phys_base,
            out_page_count,
        )
    }
}

/// # Safety
/// `ops`, `st`, `out_gpu_va`, `out_phys_base`, and `out_page_count` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_alloc_vram_top(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    size_bytes: u64,
    out_gpu_va: *mut u64,
    out_phys_base: *mut u64,
    out_page_count: *mut u32,
) -> i32 {
    if !unsafe { valid_ops_state(ops, st) } {
        return GCL_VMM_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let st_ref = unsafe { &*st };
    let Some(need_pages) = ceil_pages(size_bytes) else {
        return GCL_VMM_RC_NOMEM;
    };
    if st_ref.hw_ready == 0
        || st_ref.vram_ready == 0
        || st_ref.staging_va == 0
        || need_pages == 0
        || need_pages > st_ref.big_max_pages
        || out_gpu_va.is_null()
        || out_phys_base.is_null()
        || out_page_count.is_null()
    {
        return GCL_VMM_RC_NOMEM;
    }
    let mut start_page: u64 = 0;
    let got_top = unsafe {
        vmm_lock(ops_ref, ctx);
        let ok = gcl_rs_span_alloc_top(
            st_ref.vram_spans,
            st_ref.max_vram_spans,
            need_pages,
            &mut start_page,
        ) != 0;
        vmm_unlock(ops_ref, ctx);
        ok
    };
    if !got_top {
        return unsafe {
            alloc_vram_inner(
                ops_ref,
                ctx,
                st_ref,
                size_bytes,
                true,
                out_gpu_va,
                out_phys_base,
                out_page_count,
            )
        };
    }
    let phys = start_page.wrapping_mul(GCL_VMM_PG);
    let pages = need_pages as u32;
    let rc = unsafe { map_big_contig_inner(ops_ref, ctx, st_ref, phys, pages, false, out_gpu_va) };
    if rc != GCL_VMM_RC_OK {
        unsafe {
            vmm_lock(ops_ref, ctx);
            gcl_rs_span_return_coalesced(
                st_ref.vram_spans,
                st_ref.max_vram_spans,
                start_page,
                need_pages,
            );
            vmm_unlock(ops_ref, ctx);
        }
        return rc;
    }
    unsafe {
        ptr::write(out_phys_base, phys);
        ptr::write(out_page_count, pages);
    }
    GCL_VMM_RC_OK
}

/// # Safety
/// `ops` and `st` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_free_vram(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    gpu_va: u64,
    phys_base: u64,
    page_count: u32,
) {
    if !unsafe { valid_ops_state(ops, st) } || page_count == 0 {
        return;
    }
    let ops_ref = unsafe { &*ops };
    let st_ref = unsafe { &*st };
    let ust = if gpu_va >= st_ref.big_va_base {
        unsafe { unmap_big_vram_inner(ops_ref, ctx, st_ref, gpu_va, page_count, false) }
    } else {
        unsafe { unmap_pages_inner(ops_ref, ctx, st_ref, gpu_va, page_count) }
    };
    if ust != GCL_VMM_RC_OK {
        return;
    }
    let start_page = phys_base / GCL_VMM_PG;
    unsafe {
        vmm_lock(ops_ref, ctx);
        gcl_rs_span_return_coalesced(
            st_ref.vram_spans,
            st_ref.max_vram_spans,
            start_page,
            page_count as u64,
        );
        vmm_unlock(ops_ref, ctx);
    }
}

/// # Safety
/// `ops`, `st`, `out_gpu_va`, and `out_pages` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_reserve_va(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    size_bytes: u64,
    out_gpu_va: *mut u64,
    out_pages: *mut u32,
) -> i32 {
    if !unsafe { valid_ops_state(ops, st) } || out_gpu_va.is_null() || out_pages.is_null() {
        return GCL_VMM_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let st_ref = unsafe { &*st };
    let Some(need_pages) = ceil_pages(size_bytes) else {
        return GCL_VMM_RC_NOMEM;
    };
    if st_ref.hw_ready == 0 || need_pages == 0 || need_pages > st_ref.big_max_pages {
        return GCL_VMM_RC_NOMEM;
    }
    let mut best_cand: u64 = u64::MAX;
    unsafe {
        vmm_lock(ops_ref, ctx);
        if gcl_rs_span_alloc(
            st_ref.big_va_spans,
            st_ref.max_va_spans,
            need_pages,
            BIG_PAGES_PER_PT,
            0,
            &mut best_cand,
        ) == 0
        {
            vmm_unlock(ops_ref, ctx);
            return GCL_VMM_RC_NOMEM;
        }
        vmm_unlock(ops_ref, ctx);
        ptr::write(
            out_gpu_va,
            st_ref.big_va_base.wrapping_add(best_cand.wrapping_mul(GCL_VMM_PG)),
        );
        ptr::write(out_pages, need_pages as u32);
    }
    GCL_VMM_RC_OK
}

/// # Safety
/// `ops` and `st` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_unmap(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    gpu_va: u64,
    page_count: u32,
) {
    if !unsafe { valid_ops_state(ops, st) } || page_count == 0 {
        return;
    }
    let ops_ref = unsafe { &*ops };
    let st_ref = unsafe { &*st };
    if gpu_va < st_ref.big_va_base {
        return;
    }
    let start_page = (gpu_va - st_ref.big_va_base) / GCL_VMM_PG;
    if start_page >= st_ref.big_max_pages || (page_count as u64) > st_ref.big_max_pages - start_page {
        return;
    }
    if unsafe { vmm_wait_pending(ops_ref, ctx) } != GCL_VMM_RC_OK {
        return;
    }
    if unsafe { split_partial_big_range_inner(ops_ref, ctx, st_ref, start_page, page_count, false) }
        != GCL_VMM_RC_OK
    {
        return;
    }
    unsafe {
        vmm_lock(ops_ref, ctx);
        fill_big_range_raw(st_ref, start_page, page_count, 0, GCL_RS_MMU_MODE_CLEAR);
        commit_tlb_and_publish(ops_ref, ctx, st_ref, true, false);
        vmm_unlock(ops_ref, ctx);
    }
}

/// # Safety
/// `ops` and `st` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_free_va(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    gpu_va: u64,
    page_count: u32,
) {
    if !unsafe { valid_ops_state(ops, st) } || page_count == 0 {
        return;
    }
    let ops_ref = unsafe { &*ops };
    let st_ref = unsafe { &*st };
    if gpu_va < st_ref.big_va_base {
        return;
    }
    unsafe { gcl_rs_vmm_unmap(ops, ctx, st, gpu_va, page_count) };
    let start_page = (gpu_va - st_ref.big_va_base) / GCL_VMM_PG;
    unsafe {
        vmm_lock(ops_ref, ctx);
        gcl_rs_span_return_coalesced(
            st_ref.big_va_spans,
            st_ref.max_va_spans,
            start_page,
            page_count as u64,
        );
        vmm_unlock(ops_ref, ctx);
    }
}

/// # Safety
/// `ops`, `st`, `out_phys_base`, and `out_pages` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_alloc_phys(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    size_bytes: u64,
    out_phys_base: *mut u64,
    out_pages: *mut u32,
) -> i32 {
    if !unsafe { valid_ops_state(ops, st) } || out_phys_base.is_null() || out_pages.is_null() {
        return GCL_VMM_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let st_ref = unsafe { &*st };
    let Some(need_pages) = ceil_pages(size_bytes) else {
        return GCL_VMM_RC_NOMEM;
    };
    if st_ref.hw_ready == 0
        || st_ref.vram_ready == 0
        || need_pages == 0
        || need_pages > st_ref.big_max_pages
    {
        return GCL_VMM_RC_NOMEM;
    }
    let mut start_page: u64 = 0;
    unsafe {
        vmm_lock(ops_ref, ctx);
        if gcl_rs_vram_alloc_plan(
            st_ref.vram_spans,
            st_ref.max_vram_spans,
            need_pages,
            st_ref.bar1_mapped_base_pa,
            st_ref.bar1_mapped_bytes,
            0,
            st_ref.bar1_window_active,
            1,
            st_ref.multi_gpu,
            &mut start_page,
        ) == 0
        {
            vmm_unlock(ops_ref, ctx);
            return GCL_VMM_RC_NOMEM;
        }
        vmm_unlock(ops_ref, ctx);
        ptr::write(out_phys_base, start_page.wrapping_mul(GCL_VMM_PG));
        ptr::write(out_pages, need_pages as u32);
    }
    GCL_VMM_RC_OK
}

/// # Safety
/// `ops` and `st` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_free_phys(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    phys_base: u64,
    page_count: u32,
) {
    if !unsafe { valid_ops_state(ops, st) } || page_count == 0 {
        return;
    }
    let ops_ref = unsafe { &*ops };
    let st_ref = unsafe { &*st };
    unsafe {
        vmm_lock(ops_ref, ctx);
        gcl_rs_span_return_coalesced(
            st_ref.vram_spans,
            st_ref.max_vram_spans,
            phys_base / GCL_VMM_PG,
            page_count as u64,
        );
        vmm_unlock(ops_ref, ctx);
    }
}

/// # Safety
/// `ops` and `st` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_map(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    gpu_va: u64,
    phys_base: u64,
    page_count: u32,
) -> i32 {
    if !unsafe { valid_ops_state(ops, st) } {
        return GCL_VMM_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let st_ref = unsafe { &*st };
    if st_ref.hw_ready == 0
        || st_ref.vram_ready == 0
        || page_count == 0
        || gpu_va < st_ref.big_va_base
    {
        return GCL_VMM_RC_INVAL;
    }
    let start_page = (gpu_va - st_ref.big_va_base) / GCL_VMM_PG;
    if start_page >= st_ref.big_max_pages || (page_count as u64) > st_ref.big_max_pages - start_page {
        return GCL_VMM_RC_INVAL;
    }
    let wst = unsafe { vmm_wait_pending(ops_ref, ctx) };
    if wst != GCL_VMM_RC_OK {
        return wst;
    }
    let prep =
        unsafe { prep_big_range_contig_inner(ops_ref, ctx, st_ref, start_page, page_count, phys_base) };
    if prep != GCL_VMM_RC_OK {
        return prep;
    }
    unsafe {
        vmm_lock(ops_ref, ctx);
        fill_big_range_raw(st_ref, start_page, page_count, phys_base, GCL_RS_MMU_MODE_VID);
        commit_tlb_and_publish(ops_ref, ctx, st_ref, true, false);
        vmm_unlock(ops_ref, ctx);
    }
    GCL_VMM_RC_OK
}

/// # Safety
/// `ops` and `st` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_flush_tlb(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
) {
    if !unsafe { valid_ops_state(ops, st) } {
        return;
    }
    let ops_ref = unsafe { &*ops };
    let st_ref = unsafe { &*st };
    if st_ref.hw_ready == 0 || st_ref.tlb_dirty.is_null() {
        return;
    }
    unsafe {
        vmm_lock(ops_ref, ctx);
        if ptr::read(st_ref.tlb_dirty) != 0 {
            vmm_barrier(ops_ref);
            vmm_tlb_inv(ops_ref, ctx);
            ptr::write(st_ref.tlb_dirty, 0);
            vmm_publish_um(ops_ref, ctx);
        }
        vmm_unlock(ops_ref, ctx);
    }
}

/// # Safety
/// `ops` and `st` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_query_free_bytes(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
) -> u64 {
    if !unsafe { valid_ops_state(ops, st) } {
        return 0;
    }
    let ops_ref = unsafe { &*ops };
    let st_ref = unsafe { &*st };
    if st_ref.vram_ready == 0 || st_ref.vram_spans.is_null() {
        return 0;
    }
    unsafe {
        vmm_lock(ops_ref, ctx);
        let pages = gcl_rs_span_total_free_pages(st_ref.vram_spans, st_ref.max_vram_spans);
        vmm_unlock(ops_ref, ctx);
        pages.wrapping_mul(GCL_VMM_PG)
    }
}

/// # Safety
/// `ops` and `st` must be valid and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_release_all_big_pts(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
) {
    if !unsafe { valid_ops_state(ops, st) } {
        return;
    }
    let ops_ref = unsafe { &*ops };
    let st_ref = unsafe { &*st };
    if st_ref.hw_ready == 0 || st_ref.big_pde0.is_null() || st_ref.big_pts.is_null() {
        return;
    }
    if unsafe { vmm_wait_pending(ops_ref, ctx) } != GCL_VMM_RC_OK {
        return;
    }
    let mut any_freed = false;
    let mut p1 = 0u32;
    while p1 < st_ref.big_pde1_count {
        let pts_arr = unsafe { *st_ref.big_pts.add(p1 as usize) };
        let pde0_cpu = unsafe { (*st_ref.big_pde0.add(p1 as usize)).cpu };
        if !pts_arr.is_null() && !pde0_cpu.is_null() {
            let mut p0 = 0usize;
            while p0 < BIG_PT_ENTRIES as usize {
                let mut old_pt = GclRsDmaBuf::zeroed();
                unsafe {
                    vmm_lock(ops_ref, ctx);
                    let cur_arr = *st_ref.big_pts.add(p1 as usize);
                    if !cur_arr.is_null() && !(*cur_arr.add(p0)).cpu.is_null() {
                        let pde0 = (*st_ref.big_pde0.add(p1 as usize)).cpu as *mut u64;
                        ptr::write(pde0.add(p0 * 2), 0);
                        ptr::write(pde0.add(p0 * 2 + 1), 0);
                        old_pt = *cur_arr.add(p0);
                        ptr::write(cur_arr.add(p0), GclRsDmaBuf::zeroed());
                        set_u8_flag(st_ref.tlb_dirty, 1);
                        any_freed = true;
                    }
                    vmm_unlock(ops_ref, ctx);
                    if !old_pt.handle.is_null() {
                        vmm_free_dma(ops_ref, &mut old_pt);
                    }
                }
                p0 += 1;
            }
        }
        p1 += 1;
    }
    if any_freed {
        unsafe {
            vmm_lock(ops_ref, ctx);
            vmm_barrier(ops_ref);
            vmm_tlb_inv(ops_ref, ctx);
            set_u8_flag(st_ref.tlb_dirty, 0);
            vmm_publish_um(ops_ref, ctx);
            vmm_unlock(ops_ref, ctx);
        }
    }
}

/* ==================== Throttled + 3-Level-Aliased High-LMEM Pool & SLM Manager ==================== */

/// Pure layout plan for normal unthrottled SLM vs throttled + 3-level PDE2/PDE1/PDE0 aliased High-LMEM.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct GclRsSlmAliasedPlan {
    pub use_aliased: u32,
    pub max_sm_count: u32,
    pub backing_2m_slots: u32,
    pub pde2_start: u32,
    pub pde2_count: u32,
    pub pad0: u32,
    pub backing_bytes: u64,
    pub per_tpc: u64,
    pub total_va_bytes: u64,
    pub alias_va_base: u64,
}

const _: () = {
    assert!(core::mem::size_of::<GclRsSlmAliasedPlan>() == 56);
};

/// Layout-compatible mirror of `GCL_LMEM_CHUNK` (`win/gcl_kmdf/gcl_hw.h`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GclRsLmemChunk {
    pub phys_base: u64,
    pub pages: u32,
    pub is_sys: u8,
    pub _pad: [u8; 3],
    pub dma: GclRsDmaBuf,
}

const _: () = {
    assert!(core::mem::size_of::<GclRsLmemChunk>() == 48);
    assert!(core::mem::offset_of!(GclRsLmemChunk, pages) == 8);
    assert!(core::mem::offset_of!(GclRsLmemChunk, is_sys) == 12);
    assert!(core::mem::offset_of!(GclRsLmemChunk, dma) == 16);
};

/// Mutable SLM + aliased High-LMEM state marshalled between `gcl_hw.c` and `hw_vmm_rs.rs`.
#[repr(C)]
pub struct GclRsSlmState {
    pub pde2: *mut u64,
    pub local_mem_va: u64,
    pub local_mem_phys: u64,
    pub local_mem_per_tpc: u64,
    pub local_mem_chunks: *mut GclRsLmemChunk,
    pub local_mem_pages: u32,
    pub local_mem_per_thread: u32,
    pub local_mem_chunk_count: u32,
    pub boot0: u32,
    pub hw_tpcs: u32,
    pub alias_active: u32,
    pub need_sm_restore: u32,
    pub pde2_start: u32,
    pub pde2_count: u32,
    pub max_sm_count: u32,
    pub backing_2m_slots: u32,
    pub state_changed: u32,
    pub alias_pde1: GclRsDmaBuf,
    pub alias_pde0: GclRsDmaBuf,
}

const _: () = {
    assert!(core::mem::size_of::<GclRsSlmState>() == 152);
};

#[inline]
const fn next_pow2_clamped(val: u64, min_pow2: u64, max_pow2: u64) -> u64 {
    let mut p = min_pow2;
    while p < val && p < max_pow2 {
        p <<= 1;
    }
    if p > max_pow2 {
        max_pow2
    } else {
        p
    }
}

/// Plans whether `min_per_thread` fits on the normal unthrottled VRAM path (`use_aliased = 0`)
/// or requires the Throttled + 3-Level-Aliased High-LMEM Pool (`use_aliased = 1`, `max_sm_count = 1`).
///
/// Mathematical guarantee: because the single 4 KiB `PDE0` maps `[0, 512 MiB)` periodically
/// modulo `backing_bytes` (a power-of-2 divisor of `512 MiB`), and all 512 entries of `PDE1`
/// point to that `PDE0` while `PDE2[16..16+pde2_count)` all point to that `PDE1`, every VA
/// offset `x` in `[0, total_va_bytes)` maps to `backing[x mod backing_bytes]`. For any
/// contiguous range `[a, a + L)` with `L <= backing_bytes`, `x -> x mod backing_bytes` is a
/// strict bijection regardless of TPC/SM/warp alignment, giving zero collisions and zero page faults.
///
/// # Safety
/// `out` must be a valid aligned writable pointer to `GclRsSlmAliasedPlan`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_plan_slm_aliased(
    boot0: u32,
    min_per_thread: u32,
    hw_tpcs: u32,
    free_vram: u64,
    out: *mut GclRsSlmAliasedPlan,
) -> u32 {
    if out.is_null() || !out.is_aligned() || min_per_thread == 0 {
        return 0;
    }
    let mut per_tpc = 0u64;
    let mut std_total = 0u64;
    if unsafe {
        gcl_hw_slm_pool_layout(
            boot0,
            min_per_thread,
            min_per_thread,
            hw_tpcs,
            &mut per_tpc,
            &mut std_total,
        )
    } == 0
    {
        return 0;
    }

    // Keep the normal unthrottled fast path 100% untouched whenever standard SLM fits
    // comfortably in VRAM (or is <= 64 KiB/thread and <= 2 GiB so existing chunked SysMem works).
    let fits_normal = std_total <= (free_vram >> 1) && std_total <= (8u64 << 30);
    let keep_chunked = min_per_thread <= 65_536 && std_total <= (2u64 << 30);
    if fits_normal || keep_chunked {
        unsafe {
            out.write(GclRsSlmAliasedPlan {
                use_aliased: 0,
                max_sm_count: 0,
                backing_2m_slots: 0,
                pde2_start: 0,
                pde2_count: 0,
                pad0: 0,
                backing_bytes: std_total,
                per_tpc,
                total_va_bytes: std_total,
                alias_va_base: 0,
            });
        }
        return 1;
    }

    let per_warp_raw = ((min_per_thread as u64)
        .saturating_mul(32)
        .saturating_add(0x1ff))
        & !0x1ffu64;
    let min_2m = (per_warp_raw.saturating_add(GCL_HUGE_2M_BYTES - 1)) & !(GCL_HUGE_2M_BYTES - 1);
    if min_2m > GCL_ALIAS_MAX_BACKING_BYTES {
        return 0;
    }
    let min_backing = next_pow2_clamped(min_2m, GCL_HUGE_2M_BYTES, GCL_ALIAS_MAX_BACKING_BYTES);
    let warps_per_sm = gcl_hw_max_warps_per_sm(boot0);
    let sm_bytes = per_warp_raw.saturating_mul(warps_per_sm);
    let desired_2m = (sm_bytes.saturating_add(GCL_HUGE_2M_BYTES - 1)) & !(GCL_HUGE_2M_BYTES - 1);
    let mut backing = next_pow2_clamped(desired_2m, min_backing, GCL_ALIAS_MAX_BACKING_BYTES);
    let half_free = free_vram >> 1;
    while backing > min_backing && half_free > 0 && backing > half_free {
        backing >>= 1;
    }
    let backing_2m_slots = (backing >> 21) as u32;
    let need_tpcs = if hw_tpcs != 0 { hw_tpcs as u64 } else { 64 };
    let need_va = per_tpc.saturating_mul(need_tpcs);
    let pde2_count_u64 = (need_va.saturating_add(GCL_PDE2_SPAN_BYTES - 1) >> 38).max(1);
    if pde2_count_u64 > GCL_ALIAS_LMEM_MAX_PDE2 as u64 {
        return 0;
    }
    let pde2_count = pde2_count_u64 as u32;
    unsafe {
        out.write(GclRsSlmAliasedPlan {
            use_aliased: 1,
            max_sm_count: 1,
            backing_2m_slots,
            pde2_start: GCL_ALIAS_LMEM_PDE2_START,
            pde2_count,
            pad0: 0,
            backing_bytes: backing,
            per_tpc,
            total_va_bytes: (pde2_count as u64) << 38,
            alias_va_base: GCL_ALIAS_LMEM_VA_BASE,
        });
    }
    1
}

/// Populates the 3-level aliased High-LMEM page tables (`PDE0`, `PDE1`, and `PDE2[start..start+count)`).
///
/// # Safety
/// `pde2`, `pde1_cpu`, and `pde0_cpu` must each point to 512 writable aligned `u64` entries.
/// `chunk_pas_2m` and `chunk_is_sys` must have at least `chunk_count_2m` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_fill_aliased_slm_tables(
    pde2: *mut u64,
    pde1_cpu: *mut u64,
    pde1_pa: u64,
    pde0_cpu: *mut u64,
    pde0_pa: u64,
    pde2_start: u32,
    pde2_count: u32,
    chunk_pas_2m: *const u64,
    chunk_is_sys: *const u8,
    chunk_count_2m: u32,
) -> u32 {
    if pde2.is_null()
        || !pde2.is_aligned()
        || pde1_cpu.is_null()
        || !pde1_cpu.is_aligned()
        || pde0_cpu.is_null()
        || !pde0_cpu.is_aligned()
        || chunk_pas_2m.is_null()
        || !chunk_pas_2m.is_aligned()
        || chunk_is_sys.is_null()
        || pde1_pa == 0
        || pde0_pa == 0
        || pde2_count == 0
        || pde2_start.saturating_add(pde2_count) > 512
        || chunk_count_2m == 0
        || chunk_count_2m > 256
        || (chunk_count_2m & (chunk_count_2m - 1)) != 0
    {
        return 0;
    }

    let mask = (chunk_count_2m - 1) as usize;
    let mut k = 0usize;
    while k < chunk_count_2m as usize {
        let pa = unsafe { ptr::read(chunk_pas_2m.add(k)) };
        if pa == 0 || (pa & (GCL_HUGE_2M_BYTES - 1)) != 0 {
            return 0;
        }
        k += 1;
    }

    // Fill all 256 x 2 MiB huge-page leaf slots in the single 4 KiB PDE0 (wrapping mod chunk_count_2m).
    let mut p0 = 0usize;
    while p0 < 256 {
        let slot = p0 & mask;
        let pa = unsafe { ptr::read(chunk_pas_2m.add(slot)) };
        let is_sys = unsafe { ptr::read(chunk_is_sys.add(slot)) };
        let pte = if is_sys != 0 {
            gcl_mmu_pte_sys_cached(pa)
        } else {
            gcl_mmu_pte_vid(pa)
        };
        unsafe {
            ptr::write(pde0_cpu.add(p0 * 2), pte);
            ptr::write(pde0_cpu.add(p0 * 2 + 1), 0);
        }
        p0 += 1;
    }

    // Point all 512 entries of the single 4 KiB PDE1 (256 GiB) to the single PDE0.
    let pde1_entry = gcl_mmu_pde_sys(pde0_pa);
    let mut p1 = 0usize;
    while p1 < 512 {
        unsafe {
            ptr::write(pde1_cpu.add(p1), pde1_entry);
        }
        p1 += 1;
    }

    // Point PDE2[pde2_start .. pde2_start + pde2_count) to the single PDE1.
    let pde2_entry = gcl_mmu_pde_sys(pde1_pa);
    let mut i = 0u32;
    while i < pde2_count {
        let idx = (pde2_start + i) as usize;
        unsafe {
            ptr::write(pde2.add(idx), pde2_entry);
        }
        i += 1;
    }
    1
}

/// Clears `pde2[pde2_start .. pde2_start + pde2_count)` to 0.
///
/// # Safety
/// If `pde2` is non-null, it must point to 512 writable aligned `u64` entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_clear_aliased_slm_pde2(
    pde2: *mut u64,
    pde2_start: u32,
    pde2_count: u32,
) {
    if pde2.is_null()
        || !pde2.is_aligned()
        || pde2_count == 0
        || pde2_start.saturating_add(pde2_count) > 512
    {
        return;
    }
    let mut i = 0u32;
    while i < pde2_count {
        unsafe {
            ptr::write(pde2.add((pde2_start + i) as usize), 0);
        }
        i += 1;
    }
}

unsafe fn free_lmem_chunks_inner(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    chunks: *mut GclRsLmemChunk,
    chunk_count: u32,
) {
    if chunks.is_null() {
        return;
    }
    let mut i = 0u32;
    while i < chunk_count {
        let ch = unsafe { &mut *chunks.add(i as usize) };
        if ch.is_sys != 0 {
            unsafe { vmm_free_dma(ops, &mut ch.dma) };
        } else if ch.pages != 0 {
            unsafe { gcl_rs_vmm_free_phys(ops, ctx, st, ch.phys_base, ch.pages) };
        }
        i += 1;
    }
    unsafe { vmm_free_pool(ops, chunks as *mut c_void, TAG_LMEM_CHUNK) };
}

unsafe fn slm_free_backing_inner(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    slm: &mut GclRsSlmState,
) {
    if slm.alias_active != 0 {
        // 1. Unmap PDE2 entries and flush GPU MMU TLB BEFORE freeing aliased PTs or physical VRAM!
        unsafe {
            vmm_lock(ops, ctx);
            gcl_rs_vmm_clear_aliased_slm_pde2(slm.pde2, slm.pde2_start, slm.pde2_count);
            vmm_barrier(ops);
            if st.hw_ready != 0 {
                vmm_tlb_inv(ops, ctx);
            }
            set_u8_flag(st.tlb_dirty, 0);
            vmm_unlock(ops, ctx);
        }
        // 2. Free the two 4 KiB aliased page tables.
        unsafe {
            vmm_free_dma(ops, &mut slm.alias_pde1);
            vmm_free_dma(ops, &mut slm.alias_pde0);
        }
        // 3. Free physical backing EXACTLY ONCE (never touch BigVaSpans for 0x0400_0000_0000!).
        if !slm.local_mem_chunks.is_null() {
            unsafe {
                free_lmem_chunks_inner(ops, ctx, st, slm.local_mem_chunks, slm.local_mem_chunk_count)
            };
        } else if slm.local_mem_phys != 0 && slm.local_mem_pages != 0 {
            unsafe { gcl_rs_vmm_free_phys(ops, ctx, st, slm.local_mem_phys, slm.local_mem_pages) };
        }
        slm.alias_active = 0;
        slm.max_sm_count = 0;
        slm.need_sm_restore = 1;
        slm.pde2_start = 0;
        slm.pde2_count = 0;
        slm.backing_2m_slots = 0;
    } else if !slm.local_mem_chunks.is_null() {
        if slm.local_mem_va != 0 && slm.local_mem_pages != 0 {
            unsafe { gcl_rs_vmm_unmap(ops, ctx, st, slm.local_mem_va, slm.local_mem_pages) };
        }
        unsafe {
            free_lmem_chunks_inner(ops, ctx, st, slm.local_mem_chunks, slm.local_mem_chunk_count)
        };
        if slm.local_mem_va != 0 && slm.local_mem_pages != 0 {
            unsafe { gcl_rs_vmm_free_va(ops, ctx, st, slm.local_mem_va, slm.local_mem_pages) };
        }
    } else if slm.local_mem_va != 0 && slm.local_mem_pages != 0 {
        unsafe {
            gcl_rs_vmm_free_vram(
                ops,
                ctx,
                st,
                slm.local_mem_va,
                slm.local_mem_phys,
                slm.local_mem_pages,
            )
        };
    }

    slm.local_mem_va = 0;
    slm.local_mem_phys = 0;
    slm.local_mem_pages = 0;
    slm.local_mem_chunks = ptr::null_mut();
    slm.local_mem_chunk_count = 0;
    slm.local_mem_per_tpc = 0;
    slm.local_mem_per_thread = 0;
}

unsafe fn slm_alloc_chunked_inner(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    total_bytes: u64,
    vram_reserve_bytes: u64,
    out_va: &mut u64,
    out_pages: &mut u32,
    out_chunks: &mut *mut GclRsLmemChunk,
    out_chunk_count: &mut u32,
) -> i32 {
    let mut va = 0u64;
    let mut total_pages = 0u32;
    let rc = unsafe { gcl_rs_vmm_reserve_va(ops, ctx, st, total_bytes, &mut va, &mut total_pages) };
    if rc != GCL_VMM_RC_OK {
        return rc;
    }

    let max_chunks = (total_pages.saturating_add(15) / 16).max(64);
    let alloc_bytes = (max_chunks as u64).saturating_mul(core::mem::size_of::<GclRsLmemChunk>() as u64);
    let chunks = unsafe { vmm_alloc_pool(ops, alloc_bytes, TAG_LMEM_CHUNK) as *mut GclRsLmemChunk };
    if chunks.is_null() {
        unsafe { gcl_rs_vmm_free_va(ops, ctx, st, va, total_pages) };
        return GCL_VMM_RC_NOMEM;
    }
    unsafe { ptr::write_bytes(chunks as *mut u8, 0, alloc_bytes as usize) };

    let mut n_chunks = 0u32;
    let mut off = 0u64;
    let mut fail_rc = GCL_VMM_RC_OK;

    while off < total_bytes {
        let step = (total_bytes - off).min(GCL_HUGE_2M_BYTES);
        let free_now = unsafe { gcl_rs_vmm_query_free_bytes(ops, ctx, st) };
        let mut phys = 0u64;
        let mut pages = 0u32;
        let vram_rc = if free_now >= step.saturating_add(vram_reserve_bytes) {
            unsafe { gcl_rs_vmm_alloc_phys(ops, ctx, st, step, &mut phys, &mut pages) }
        } else {
            GCL_VMM_RC_NOMEM
        };

        if vram_rc == GCL_VMM_RC_OK {
            if n_chunks >= max_chunks {
                unsafe { gcl_rs_vmm_free_phys(ops, ctx, st, phys, pages) };
                fail_rc = GCL_VMM_RC_NOMEM;
                break;
            }
            let mrc = unsafe { gcl_rs_vmm_map(ops, ctx, st, va.wrapping_add(off), phys, pages) };
            if mrc != GCL_VMM_RC_OK {
                unsafe { gcl_rs_vmm_free_phys(ops, ctx, st, phys, pages) };
                fail_rc = mrc;
                break;
            }
            unsafe {
                let dst = &mut *chunks.add(n_chunks as usize);
                dst.phys_base = phys;
                dst.pages = pages;
                dst.is_sys = 0;
            }
            n_chunks += 1;
            off += step;
        } else {
            let mut sub_off = 0u64;
            while sub_off < step {
                let mut seg = (step - sub_off).min(0x4_0000); // 256 KiB
                let mut dma = match unsafe { vmm_alloc_dma(ops, ctx, seg) } {
                    Some(d) => d,
                    None => {
                        if seg > 0x1_0000 {
                            seg = 0x1_0000; // 64 KiB fallback
                            match unsafe { vmm_alloc_dma(ops, ctx, seg) } {
                                Some(d) => d,
                                None => {
                                    fail_rc = GCL_VMM_RC_NOMEM;
                                    break;
                                }
                            }
                        } else {
                            fail_rc = GCL_VMM_RC_NOMEM;
                            break;
                        }
                    }
                };
                if n_chunks >= max_chunks {
                    unsafe { vmm_free_dma(ops, &mut dma) };
                    fail_rc = GCL_VMM_RC_NOMEM;
                    break;
                }
                let mrc = unsafe {
                    gcl_rs_vmm_map_sys_at_va(
                        ops,
                        ctx,
                        st,
                        va.wrapping_add(off).wrapping_add(sub_off),
                        dma.pa,
                        seg,
                        1,
                        0,
                    )
                };
                if mrc != GCL_VMM_RC_OK {
                    unsafe { vmm_free_dma(ops, &mut dma) };
                    fail_rc = mrc;
                    break;
                }
                unsafe {
                    let dst = &mut *chunks.add(n_chunks as usize);
                    dst.phys_base = dma.pa;
                    dst.pages = (seg / GCL_VMM_PG) as u32;
                    dst.is_sys = 1;
                    dst.dma = dma;
                }
                n_chunks += 1;
                sub_off += seg;
            }
            if fail_rc != GCL_VMM_RC_OK {
                break;
            }
            off += step;
        }
    }

    if fail_rc != GCL_VMM_RC_OK {
        unsafe {
            gcl_rs_vmm_unmap(ops, ctx, st, va, total_pages);
            free_lmem_chunks_inner(ops, ctx, st, chunks, n_chunks);
            gcl_rs_vmm_free_va(ops, ctx, st, va, total_pages);
        }
        return fail_rc;
    }

    *out_va = va;
    *out_pages = total_pages;
    *out_chunks = chunks;
    *out_chunk_count = n_chunks;
    GCL_VMM_RC_OK
}

unsafe fn alloc_vram_2m_aligned_phys(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    need_pages: u64,
) -> Option<u64> {
    if st.vram_ready == 0 || st.vram_spans.is_null() || need_pages == 0 {
        return None;
    }
    let mut start_page = 0u64;
    let ok = unsafe {
        vmm_lock(ops, ctx);
        let r = gcl_rs_span_alloc(
            st.vram_spans,
            st.max_vram_spans,
            need_pages,
            BIG_PAGES_PER_PT,
            0, // Strictly 2 MiB aligned for PDE0 huge-page leaves!
            &mut start_page,
        );
        vmm_unlock(ops, ctx);
        r != 0
    };
    if ok {
        let pa = start_page.wrapping_mul(GCL_VMM_PG);
        if (pa & (GCL_HUGE_2M_BYTES - 1)) == 0 {
            Some(pa)
        } else {
            unsafe { gcl_rs_vmm_free_phys(ops, ctx, st, pa, need_pages as u32) };
            None
        }
    } else {
        None
    }
}

unsafe fn slm_alloc_aliased_inner(
    ops: &GclRsVmmOps,
    ctx: *mut c_void,
    st: &GclRsVmmState,
    slm: &mut GclRsSlmState,
    plan: &GclRsSlmAliasedPlan,
    min_per_thread: u32,
) -> i32 {
    if slm.pde2.is_null() || plan.backing_2m_slots == 0 || plan.backing_2m_slots > 256 {
        return GCL_VMM_RC_NOMEM;
    }
    let slots = plan.backing_2m_slots as usize;
    let total_pages = (plan.backing_bytes / GCL_VMM_PG) as u32;

    let mut pas_2m = [0u64; 256];
    let mut is_sys_2m = [0u8; 256];
    let mut contig_phys = 0u64;
    let mut chunks: *mut GclRsLmemChunk = ptr::null_mut();
    let mut chunk_count = 0u32;
    let mut freed_old = false;

    // 1. Try single contiguous 2 MiB-aligned VRAM allocation first (fast path: 1 span).
    if let Some(pa) = unsafe { alloc_vram_2m_aligned_phys(ops, ctx, st, total_pages as u64) } {
        contig_phys = pa;
    } else if slm.local_mem_va != 0 || !slm.local_mem_chunks.is_null() {
        // Reclaim existing SLM backing and retry contiguous allocation.
        unsafe { slm_free_backing_inner(ops, ctx, st, slm) };
        freed_old = true;
        if let Some(pa) = unsafe { alloc_vram_2m_aligned_phys(ops, ctx, st, total_pages as u64) } {
            contig_phys = pa;
        }
    }

    if contig_phys != 0 {
        let mut i = 0usize;
        while i < slots {
            if let Some(p) = pas_2m.get_mut(i) {
                *p = contig_phys.wrapping_add((i as u64) * GCL_HUGE_2M_BYTES);
            }
            if let Some(s) = is_sys_2m.get_mut(i) {
                *s = 0;
            }
            i += 1;
        }
    } else {
        // 2. Fragmented VRAM fallback: allocate `slots` individual 2 MiB-aligned VRAM/SysMem chunks.
        let arr_bytes = (slots as u64).saturating_mul(core::mem::size_of::<GclRsLmemChunk>() as u64);
        chunks = unsafe { vmm_alloc_pool(ops, arr_bytes, TAG_LMEM_CHUNK) as *mut GclRsLmemChunk };
        if chunks.is_null() {
            return GCL_VMM_RC_NOMEM;
        }
        unsafe { ptr::write_bytes(chunks as *mut u8, 0, arr_bytes as usize) };

        let mut i = 0usize;
        while i < slots {
            if let Some(pa) = unsafe { alloc_vram_2m_aligned_phys(ops, ctx, st, BIG_PAGES_PER_PT) } {
                unsafe {
                    let dst = &mut *chunks.add(i);
                    dst.phys_base = pa;
                    dst.pages = BIG_PAGES_PER_PT as u32;
                    dst.is_sys = 0;
                }
                if let Some(p) = pas_2m.get_mut(i) {
                    *p = pa;
                }
                if let Some(s) = is_sys_2m.get_mut(i) {
                    *s = 0;
                }
                chunk_count += 1;
            } else {
                // SysMem 2 MiB huge-page DMA fallback (must be 2 MiB physically aligned).
                let Some(mut dma) = (unsafe { vmm_alloc_dma(ops, ctx, GCL_HUGE_2M_BYTES) }) else {
                    unsafe { free_lmem_chunks_inner(ops, ctx, st, chunks, chunk_count) };
                    return GCL_VMM_RC_NOMEM;
                };
                if (dma.pa & (GCL_HUGE_2M_BYTES - 1)) != 0 {
                    unsafe {
                        vmm_free_dma(ops, &mut dma);
                        free_lmem_chunks_inner(ops, ctx, st, chunks, chunk_count);
                    }
                    return GCL_VMM_RC_NOMEM;
                }
                unsafe {
                    let dst = &mut *chunks.add(i);
                    dst.phys_base = dma.pa;
                    dst.pages = BIG_PAGES_PER_PT as u32;
                    dst.is_sys = 1;
                    dst.dma = dma;
                }
                if let Some(p) = pas_2m.get_mut(i) {
                    *p = dma.pa;
                }
                if let Some(s) = is_sys_2m.get_mut(i) {
                    *s = 1;
                }
                chunk_count += 1;
            }
            i += 1;
        }
    }

    // 3. Allocate the two 4 KiB aliased page tables (1 x PDE1 + 1 x PDE0 = 8 KiB total!).
    let Some(mut new_pde1) = (unsafe { vmm_alloc_dma(ops, ctx, GCL_VMM_PG) }) else {
        if !chunks.is_null() {
            unsafe { free_lmem_chunks_inner(ops, ctx, st, chunks, chunk_count) };
        } else if contig_phys != 0 {
            unsafe { gcl_rs_vmm_free_phys(ops, ctx, st, contig_phys, total_pages) };
        }
        return GCL_VMM_RC_NOMEM;
    };
    let Some(mut new_pde0) = (unsafe { vmm_alloc_dma(ops, ctx, GCL_VMM_PG) }) else {
        unsafe { vmm_free_dma(ops, &mut new_pde1) };
        if !chunks.is_null() {
            unsafe { free_lmem_chunks_inner(ops, ctx, st, chunks, chunk_count) };
        } else if contig_phys != 0 {
            unsafe { gcl_rs_vmm_free_phys(ops, ctx, st, contig_phys, total_pages) };
        }
        return GCL_VMM_RC_NOMEM;
    };

    // 4. Release old SLM backing (if not already freed) before installing new PDE2 entries.
    if !freed_old && (slm.local_mem_va != 0 || !slm.local_mem_chunks.is_null()) {
        unsafe { slm_free_backing_inner(ops, ctx, st, slm) };
    }

    // 5. Install aliased PDE0 -> PDE1 -> PDE2[pde2_start..+pde2_count) and flush TLB.
    let ok = unsafe {
        vmm_lock(ops, ctx);
        let r = gcl_rs_vmm_fill_aliased_slm_tables(
            slm.pde2,
            new_pde1.cpu as *mut u64,
            new_pde1.pa,
            new_pde0.cpu as *mut u64,
            new_pde0.pa,
            plan.pde2_start,
            plan.pde2_count,
            pas_2m.as_ptr(),
            is_sys_2m.as_ptr(),
            plan.backing_2m_slots,
        );
        if r != 0 {
            set_u8_flag(st.data_dirty, 1);
            set_u8_flag(st.tlb_dirty, 1);
            vmm_barrier(ops);
            vmm_tlb_inv(ops, ctx);
            set_u8_flag(st.tlb_dirty, 0);
        }
        vmm_unlock(ops, ctx);
        r
    };
    if ok == 0 {
        unsafe {
            vmm_free_dma(ops, &mut new_pde0);
            vmm_free_dma(ops, &mut new_pde1);
            if !chunks.is_null() {
                free_lmem_chunks_inner(ops, ctx, st, chunks, chunk_count);
            } else if contig_phys != 0 {
                gcl_rs_vmm_free_phys(ops, ctx, st, contig_phys, total_pages);
            }
        }
        return GCL_VMM_RC_NOMEM;
    }

    slm.local_mem_va = plan.alias_va_base;
    slm.local_mem_phys = contig_phys;
    slm.local_mem_pages = total_pages;
    slm.local_mem_chunks = chunks;
    slm.local_mem_chunk_count = chunk_count;
    slm.local_mem_per_tpc = plan.per_tpc;
    slm.local_mem_per_thread = min_per_thread;
    slm.alias_active = 1;
    slm.need_sm_restore = 0;
    slm.pde2_start = plan.pde2_start;
    slm.pde2_count = plan.pde2_count;
    slm.max_sm_count = plan.max_sm_count;
    slm.backing_2m_slots = plan.backing_2m_slots;
    slm.alias_pde1 = new_pde1;
    slm.alias_pde0 = new_pde0;
    slm.state_changed = 1;
    GCL_VMM_RC_OK
}

/// Frees active SLM backing (both normal VRAM/chunked and 3-level aliased High-LMEM).
///
/// # Safety
/// `ops`, `st`, and `slm` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_slm_free_backing(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    slm: *mut GclRsSlmState,
) {
    if !unsafe { valid_ops_state(ops, st) } || slm.is_null() || !slm.is_aligned() {
        return;
    }
    unsafe { slm_free_backing_inner(&*ops, ctx, &*st, &mut *slm) };
}

/// Waits for pending GPU work and releases SLM backing (`GclHwReleaseLocalMem`).
///
/// # Safety
/// `ops`, `st`, and `slm` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_slm_release(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    slm: *mut GclRsSlmState,
) -> i32 {
    if !unsafe { valid_ops_state(ops, st) } || slm.is_null() || !slm.is_aligned() {
        return GCL_VMM_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let st_ref = unsafe { &*st };
    let slm_ref = unsafe { &mut *slm };
    slm_ref.state_changed = 0;
    if st_ref.hw_ready == 0 || (slm_ref.local_mem_va == 0 && slm_ref.local_mem_chunks.is_null()) {
        return GCL_VMM_RC_OK;
    }
    let wst = unsafe { vmm_wait_pending(ops_ref, ctx) };
    if wst != GCL_VMM_RC_OK {
        return wst;
    }
    unsafe { slm_free_backing_inner(ops_ref, ctx, st_ref, slm_ref) };
    slm_ref.state_changed = 1;
    GCL_VMM_RC_OK
}

/// Ensures SLM backing for `max_lmem_bytes` (`GclHwEnsureLocalMem`), automatically choosing
/// between the normal unthrottled VRAM/chunked fast path and the Throttled + 3-Level-Aliased
/// High-LMEM Pool (and automatically restoring full SMs when returning to low/zero LMEM).
///
/// # Safety
/// `ops`, `st`, and `slm` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_slm_ensure(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    st: *const GclRsVmmState,
    slm: *mut GclRsSlmState,
    max_lmem_bytes: u32,
) -> i32 {
    if !unsafe { valid_ops_state(ops, st) } || slm.is_null() || !slm.is_aligned() {
        return GCL_VMM_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let st_ref = unsafe { &*st };
    let slm_ref = unsafe { &mut *slm };
    slm_ref.state_changed = 0;

    if max_lmem_bytes == 0 {
        // Returning from throttled High-LMEM mode to a 0-LMEM kernel: reclaim 512 MiB and restore all SMs!
        if slm_ref.alias_active != 0 {
            let wst = unsafe { vmm_wait_pending(ops_ref, ctx) };
            if wst != GCL_VMM_RC_OK {
                return wst;
            }
            unsafe { slm_free_backing_inner(ops_ref, ctx, st_ref, slm_ref) };
            slm_ref.state_changed = 1;
        }
        return GCL_VMM_RC_OK;
    }
    if max_lmem_bytes > GCL_MAX_LMEM_RAW_BYTES {
        return GCL_VMM_RC_INVAL;
    }

    let min_per_thread = lmem_high_size(max_lmem_bytes);
    if st_ref.hw_ready == 0 || st_ref.vram_ready == 0 {
        return GCL_VMM_RC_NOMEM;
    }

    let free_vram = unsafe { gcl_rs_vmm_query_free_bytes(ops_ref, ctx, st_ref) };
    let mut plan = GclRsSlmAliasedPlan::default();
    if unsafe {
        gcl_rs_vmm_plan_slm_aliased(slm_ref.boot0, min_per_thread, slm_ref.hw_tpcs, free_vram, &mut plan)
    } == 0
    {
        return GCL_VMM_RC_NOMEM;
    }

    // Fast reuse checks before waiting or reallocating.
    if plan.use_aliased != 0 {
        if slm_ref.alias_active != 0
            && slm_ref.local_mem_va != 0
            && slm_ref.local_mem_per_thread >= min_per_thread
            && slm_ref.backing_2m_slots >= plan.backing_2m_slots
        {
            return GCL_VMM_RC_OK;
        }
        let wst = unsafe { vmm_wait_pending(ops_ref, ctx) };
        if wst != GCL_VMM_RC_OK {
            return wst;
        }
        return unsafe { slm_alloc_aliased_inner(ops_ref, ctx, st_ref, slm_ref, &plan, min_per_thread) };
    }

    // Normal unthrottled path.
    if slm_ref.alias_active == 0
        && slm_ref.local_mem_va != 0
        && slm_ref.local_mem_per_thread >= min_per_thread
    {
        return GCL_VMM_RC_OK;
    }
    let wst = unsafe { vmm_wait_pending(ops_ref, ctx) };
    if wst != GCL_VMM_RC_OK {
        return wst;
    }

    let mut per_thread = if min_per_thread < 1536 { 1536 } else { min_per_thread };
    let mut per_tpc = 0u64;
    let mut total_bytes = 0u64;
    let mut new_va = 0u64;
    let mut new_phys = 0u64;
    let mut new_pages = 0u32;
    let mut new_chunks: *mut GclRsLmemChunk = ptr::null_mut();
    let mut new_chunk_count = 0u32;
    let mut freed_old = false;
    let mut rc;

    loop {
        if unsafe {
            gcl_hw_slm_pool_layout(
                slm_ref.boot0,
                per_thread,
                min_per_thread,
                slm_ref.hw_tpcs,
                &mut per_tpc,
                &mut total_bytes,
            )
        } == 0
        {
            rc = GCL_VMM_RC_NOMEM;
            break;
        }

        let vram_reserve = if total_bytes >= (112u64 << 20) {
            256u64 << 20
        } else {
            64u64 << 20
        };
        let cur_free = unsafe { gcl_rs_vmm_query_free_bytes(ops_ref, ctx, st_ref) };
        if cur_free < total_bytes.saturating_add(vram_reserve) {
            if per_thread > min_per_thread {
                per_thread = min_per_thread;
                continue;
            }
            rc = unsafe {
                slm_alloc_chunked_inner(
                    ops_ref,
                    ctx,
                    st_ref,
                    total_bytes,
                    vram_reserve,
                    &mut new_va,
                    &mut new_pages,
                    &mut new_chunks,
                    &mut new_chunk_count,
                )
            };
            if rc == GCL_VMM_RC_OK {
                new_phys = 0;
                break;
            }
        }

        rc = unsafe {
            gcl_rs_vmm_alloc_vram_top(
                ops_ref,
                ctx,
                st_ref,
                total_bytes,
                &mut new_va,
                &mut new_phys,
                &mut new_pages,
            )
        };
        if rc != GCL_VMM_RC_OK {
            rc = unsafe {
                gcl_rs_vmm_alloc_vram(
                    ops_ref,
                    ctx,
                    st_ref,
                    total_bytes,
                    1,
                    &mut new_va,
                    &mut new_phys,
                    &mut new_pages,
                )
            };
        }
        if rc != GCL_VMM_RC_OK && per_thread > min_per_thread {
            per_thread = min_per_thread;
            continue;
        }
        if rc != GCL_VMM_RC_OK
            && (slm_ref.local_mem_va != 0 || !slm_ref.local_mem_chunks.is_null())
            && !freed_old
        {
            unsafe { slm_free_backing_inner(ops_ref, ctx, st_ref, slm_ref) };
            freed_old = true;
            slm_ref.state_changed = 1;
            rc = unsafe {
                gcl_rs_vmm_alloc_vram_top(
                    ops_ref,
                    ctx,
                    st_ref,
                    total_bytes,
                    &mut new_va,
                    &mut new_phys,
                    &mut new_pages,
                )
            };
            if rc != GCL_VMM_RC_OK {
                rc = unsafe {
                    gcl_rs_vmm_alloc_vram(
                        ops_ref,
                        ctx,
                        st_ref,
                        total_bytes,
                        1,
                        &mut new_va,
                        &mut new_phys,
                        &mut new_pages,
                    )
                };
            }
        }
        if rc != GCL_VMM_RC_OK {
            rc = unsafe {
                slm_alloc_chunked_inner(
                    ops_ref,
                    ctx,
                    st_ref,
                    total_bytes,
                    vram_reserve,
                    &mut new_va,
                    &mut new_pages,
                    &mut new_chunks,
                    &mut new_chunk_count,
                )
            };
            if rc == GCL_VMM_RC_OK {
                new_phys = 0;
            }
        }
        break;
    }

    if rc != GCL_VMM_RC_OK {
        return rc;
    }
    if !freed_old && (slm_ref.local_mem_va != 0 || !slm_ref.local_mem_chunks.is_null()) {
        unsafe { slm_free_backing_inner(ops_ref, ctx, st_ref, slm_ref) };
    }

    slm_ref.local_mem_va = new_va;
    slm_ref.local_mem_phys = new_phys;
    slm_ref.local_mem_pages = new_pages;
    slm_ref.local_mem_chunks = new_chunks;
    slm_ref.local_mem_chunk_count = new_chunk_count;
    slm_ref.local_mem_per_tpc = per_tpc;
    slm_ref.local_mem_per_thread = per_thread;
    slm_ref.alias_active = 0;
    slm_ref.max_sm_count = 0;
    slm_ref.need_sm_restore = 0; // Non-zero local_mem_va will emit 0x02ec = 0xff directly.
    slm_ref.state_changed = 1;
    unsafe { set_u8_flag(st_ref.data_dirty, 1) };
    GCL_VMM_RC_OK
}

/* ==================== Prebuilt Graph Arena Manager (migrated from gcl_hw.c) ==================== */

/// Layout-compatible mirror of `GCL_PREBUILT_GRAPH` (`win/gcl_kmdf/gcl_hw.h`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GclRsPrebuiltGraph {
    pub valid: u8,
    pub is_dag: u8,
    pub _pad0: [u8; 2],
    pub count: u32,
    pub arena_off: u32,
    pub arena_bytes: u32,
    pub start_qmd_va: u64,
    pub push_va: u64,
    pub dag_sem_va: u64,
    pub push_words: u32,
    pub _pad1: u32,
    pub push_cpu: *mut u32,
    pub lmem_patch_off: u32,
    pub _pad2: u32,
    pub built_local_mem_va: u64,
    pub built_local_mem_per_tpc: u64,
    pub built_tex_gen: u32,
    pub last_tag: u32,
    pub tail_qmd: [u32; 64],
}

const _: () = {
    assert!(core::mem::size_of::<GclRsPrebuiltGraph>() == 344);
    assert!(core::mem::offset_of!(GclRsPrebuiltGraph, start_qmd_va) == 16);
    assert!(core::mem::offset_of!(GclRsPrebuiltGraph, push_cpu) == 48);
    assert!(core::mem::offset_of!(GclRsPrebuiltGraph, built_local_mem_va) == 64);
    assert!(core::mem::offset_of!(GclRsPrebuiltGraph, tail_qmd) == 88);
};

/// Platform hooks for prebuilt graph & arena orchestration.
#[repr(C)]
pub struct GclRsGraphOps {
    pub alloc_pool: Option<unsafe extern "C" fn(bytes: u64, tag: u32) -> *mut c_void>,
    pub free_pool: Option<unsafe extern "C" fn(ptr: *mut c_void, tag: u32)>,
    pub wait_pending: Option<unsafe extern "C" fn(ctx: *mut c_void) -> i32>,
    pub ensure_copy_code: Option<unsafe extern "C" fn(ctx: *mut c_void) -> i32>,
    pub ensure_lmem: Option<
        unsafe extern "C" fn(ctx: *mut c_void, gc: *mut GclRsGraphCtx, max_lmem: u32) -> i32,
    >,
    pub copy_d2d: Option<
        unsafe extern "C" fn(ctx: *mut c_void, src_va: u64, dst_va: u64, bytes: u64, prefer_ce: u32) -> i32,
    >,
    pub ce_copy_ex: Option<
        unsafe extern "C" fn(ctx: *mut c_void, src_va: u64, dst_va: u64, bytes: u64) -> i32,
    >,
    pub submit_copy_batch: Option<
        unsafe extern "C" fn(ctx: *mut c_void, launch: *const GclLaunchEx, sass: *const u8, sass_len: u32) -> i32,
    >,
    pub query_free_vram: Option<unsafe extern "C" fn(ctx: *mut c_void) -> u64>,
    pub publish_um: Option<unsafe extern "C" fn(ctx: *mut c_void)>,
    pub mem_barrier: Option<unsafe extern "C" fn()>,
}

/// Mutable graph-arena context passed to `gcl_rs_vmm_graph_*`.
#[repr(C)]
pub struct GclRsGraphCtx {
    pub graphs: *mut GclRsPrebuiltGraph,
    pub arena_bits: *mut u32,
    pub build_diag: *mut u64,
    pub stage_cpu: *mut u8,
    pub arena_used: *mut u32,
    pub arena_hint: *mut u32,
    pub last_graph_handle: *mut u32,
    pub data_dirty: *mut u8,
    pub graph_arena_vid_pa: u64,
    pub graph_arena_va_base: u64,
    pub stage_va: u64,
    pub cb3_ext_va: u64,
    pub cb4_ext_va: u64,
    pub tsc_va: u64,
    pub tic_va: u64,
    pub local_mem_va: u64,
    pub local_mem_per_tpc: u64,
    pub channel_state_lmem_va: u64,
    pub channel_state_lmem_tpc: u64,
    pub max_graphs: u32,
    pub bit_words: u32,
    pub arena_bytes: u32,
    pub boot0: u32,
    pub compute_class: u32,
    pub cb3_bytes: u32,
    pub cb4_bytes: u32,
    pub tex_pool_gen: u32,
    pub channel_state_tex_gen: u32,
    pub lmem_max_sm_count: u32,
    pub hw_ready: u8,
    pub has_stage_pt: u8,
    pub ce_avail: u8,
    pub channel_state_init: u8,
    pub has_tex_pool: u8,
    pub _pad: [u8; 3],
}

const _: () = {
    assert!(core::mem::size_of::<GclRsGraphOps>() == 88);
    assert!(core::mem::size_of::<GclRsGraphCtx>() == 200);
};

#[inline]
unsafe fn gops_barrier(ops: &GclRsGraphOps) {
    if let Some(f) = ops.mem_barrier {
        unsafe { f() };
    }
}

#[inline]
unsafe fn gops_alloc(ops: &GclRsGraphOps, bytes: u64, tag: u32) -> *mut c_void {
    if let Some(f) = ops.alloc_pool {
        unsafe { f(bytes, tag) }
    } else {
        ptr::null_mut()
    }
}

#[inline]
unsafe fn gops_free(ops: &GclRsGraphOps, p: *mut c_void, tag: u32) {
    if !p.is_null() {
        if let Some(f) = ops.free_pool {
            unsafe { f(p, tag) };
        }
    }
}

#[inline]
unsafe fn gops_wait(ops: &GclRsGraphOps, ctx: *mut c_void) -> i32 {
    if let Some(f) = ops.wait_pending {
        unsafe { f(ctx) }
    } else {
        GCL_VMM_RC_OK
    }
}

#[inline]
unsafe fn gops_copy_d2d(
    ops: &GclRsGraphOps,
    ctx: *mut c_void,
    src_va: u64,
    dst_va: u64,
    bytes: u64,
    prefer_ce: u32,
) -> i32 {
    if let Some(f) = ops.copy_d2d {
        unsafe { f(ctx, src_va, dst_va, bytes, prefer_ce) }
    } else {
        GCL_VMM_RC_NOTSUPP
    }
}

#[inline]
unsafe fn gops_publish(ops: &GclRsGraphOps, ctx: *mut c_void) {
    if let Some(f) = ops.publish_um {
        unsafe { f(ctx) };
    }
}

unsafe fn set_diag(diag: *mut u64, idx: usize, val: u64) {
    if !diag.is_null() && idx < 4 {
        unsafe { ptr::write(diag.add(idx), val) };
    }
}

unsafe fn upload_graph_chunks_inner(
    ops: &GclRsGraphOps,
    ctx: *mut c_void,
    gc: &GclRsGraphCtx,
    items: *const GclLaunchEx,
    metas: *const GclBatchMeta,
    count: u32,
    node_cb_off: *const u32,
    node_cb_size: *const u32,
    node_qmd_off: *const u32,
    base_va: u64,
    dag_sem_base: u64,
    is_dag: bool,
    io_chunk_start_off: &mut u32,
    io_chunk_used: &mut u32,
    set_build_diag: bool,
) -> i32 {
    let first_rep2 = unsafe { (*items).rep[2] };
    let pack_ctx = GclGraphPackCtx {
        first_rep2,
        base_va,
        dag_sem_base,
        fallback_cb3_va: gc.cb3_ext_va,
        fallback_cb4_va: gc.cb4_ext_va,
        boot0: gc.boot0,
        is_dag: u32::from(is_dag),
        fallback_cb3_bytes: gc.cb3_bytes,
        fallback_cb4_bytes: gc.cb4_bytes,
        total_count: count,
        _pad: 0,
    };
    let mut wave_idx = 0u32;
    let mut next_idx = 0u32;
    let mut s = 0u32;
    while s < count {
        let mut packed_bytes = 0u32;
        if unsafe {
            gcl_rs_graph_pack_chunk(
                &pack_ctx,
                items,
                metas,
                node_cb_off,
                node_cb_size,
                node_qmd_off,
                s,
                &mut wave_idx,
                gc.stage_cpu as *mut u32,
                GCL_CODE_ARENA_CHUNK_BYTES,
                &mut next_idx,
                &mut packed_bytes,
            )
        } == 0
        {
            if set_build_diag {
                unsafe { set_diag(gc.build_diag, 3, 14) };
            }
            return GCL_VMM_RC_INVAL;
        }
        *io_chunk_used = packed_bytes;
        s = next_idx;
        if s < count {
            unsafe { gops_barrier(ops) };
            let st = unsafe {
                gops_copy_d2d(
                    ops,
                    ctx,
                    gc.stage_va,
                    base_va.wrapping_add(*io_chunk_start_off as u64),
                    *io_chunk_used as u64,
                    1,
                )
            };
            if st != GCL_VMM_RC_OK {
                if set_build_diag {
                    unsafe { set_diag(gc.build_diag, 3, 5) };
                }
                return st;
            }
            *io_chunk_start_off = io_chunk_start_off.wrapping_add(*io_chunk_used);
            *io_chunk_used = 0;
        }
    }
    GCL_VMM_RC_OK
}

/// Resets all prebuilt graphs and clears the graph arena bitmap (`GclHwGraphsReset`).
///
/// # Safety
/// `ops` and `gc` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_graphs_reset(
    ops: *const GclRsGraphOps,
    ctx: *mut c_void,
    gc: *const GclRsGraphCtx,
) {
    if ops.is_null() || !ops.is_aligned() || gc.is_null() || !gc.is_aligned() {
        return;
    }
    let ops_ref = unsafe { &*ops };
    let gc_ref = unsafe { &*gc };
    if unsafe { gops_wait(ops_ref, ctx) } != GCL_VMM_RC_OK {
        return;
    }
    if !gc_ref.graphs.is_null() {
        let mut i = 0u32;
        while i < gc_ref.max_graphs {
            let g = unsafe { &mut *gc_ref.graphs.add(i as usize) };
            if !g.push_cpu.is_null() {
                unsafe { gops_free(ops_ref, g.push_cpu as *mut c_void, TAG_GRAPH_PUSH) };
                g.push_cpu = ptr::null_mut();
            }
            i += 1;
        }
        let total = (gc_ref.max_graphs as usize)
            .saturating_mul(core::mem::size_of::<GclRsPrebuiltGraph>());
        unsafe { ptr::write_bytes(gc_ref.graphs as *mut u8, 0, total) };
    }
    unsafe {
        set_u32_val(gc_ref.arena_hint, 0);
        set_u32_val(gc_ref.arena_used, 0);
        set_u32_val(gc_ref.last_graph_handle, 0);
    }
    if !gc_ref.arena_bits.is_null() && gc_ref.bit_words > 0 {
        unsafe {
            ptr::write_bytes(
                gc_ref.arena_bits as *mut u8,
                0,
                (gc_ref.bit_words as usize).saturating_mul(4),
            );
        }
    }
}

/// Destroys a single prebuilt graph handle (`GclHwGraphDestroy`).
///
/// # Safety
/// `ops` and `gc` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_graph_destroy(
    ops: *const GclRsGraphOps,
    ctx: *mut c_void,
    gc: *const GclRsGraphCtx,
    handle: u32,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() || gc.is_null() || !gc.is_aligned() {
        return GCL_VMM_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let gc_ref = unsafe { &*gc };
    if handle == 0 || handle > gc_ref.max_graphs || gc_ref.graphs.is_null() {
        return GCL_VMM_RC_INVAL;
    }
    let g = unsafe { &mut *gc_ref.graphs.add((handle - 1) as usize) };
    if g.valid == 0 {
        return GCL_VMM_RC_INVAL;
    }
    let wst = unsafe { gops_wait(ops_ref, ctx) };
    if wst != GCL_VMM_RC_OK {
        return wst;
    }
    unsafe {
        gcl_rs_graph_free_space(
            gc_ref.arena_bits,
            gc_ref.bit_words,
            gc_ref.arena_used,
            gc_ref.arena_hint,
            g.arena_off,
            g.arena_bytes,
        );
    }
    if !g.push_cpu.is_null() {
        unsafe { gops_free(ops_ref, g.push_cpu as *mut c_void, TAG_GRAPH_PUSH) };
        g.push_cpu = ptr::null_mut();
    }
    g.valid = 0;
    g.last_tag = 0;
    if !gc_ref.last_graph_handle.is_null() && unsafe { ptr::read(gc_ref.last_graph_handle) } == handle
    {
        unsafe { ptr::write(gc_ref.last_graph_handle, 0) };
    }
    GCL_VMM_RC_OK
}

/// Builds a prebuilt linear or DAG graph into VRAM GraphArena (`GclHwGraphBuild`).
///
/// # Safety
/// `ops`, `gc`, `items`, `metas`, and `out_handle` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_graph_build(
    ops: *const GclRsGraphOps,
    ctx: *mut c_void,
    gc: *mut GclRsGraphCtx,
    items: *const GclLaunchEx,
    metas: *const GclBatchMeta,
    count: u32,
    out_handle: *mut u32,
) -> i32 {
    if ops.is_null()
        || !ops.is_aligned()
        || gc.is_null()
        || !gc.is_aligned()
        || out_handle.is_null()
        || !out_handle.is_aligned()
    {
        return GCL_VMM_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let gc_ref = unsafe { &mut *gc };
    unsafe { ptr::write(out_handle, 0) };
    if !gc_ref.build_diag.is_null() {
        unsafe { ptr::write_bytes(gc_ref.build_diag as *mut u8, 0, 32) };
        let free_vram = if let Some(f) = ops_ref.query_free_vram {
            unsafe { f(ctx) }
        } else {
            0
        };
        let used = if !gc_ref.arena_used.is_null() {
            unsafe { ptr::read(gc_ref.arena_used) as u64 }
        } else {
            0
        };
        unsafe {
            set_diag(gc_ref.build_diag, 1, free_vram);
            set_diag(gc_ref.build_diag, 2, used);
        }
    }
    if gc_ref.hw_ready == 0
        || gc_ref.graph_arena_vid_pa == 0
        || gc_ref.arena_bytes == 0
        || gc_ref.stage_cpu.is_null()
        || gc_ref.has_stage_pt == 0
        || gc_ref.graphs.is_null()
    {
        unsafe { set_diag(gc_ref.build_diag, 3, 10) };
        return GCL_VMM_RC_NOTSUPP;
    }
    if gc_ref.ce_avail == 0 {
        let crc = if let Some(f) = ops_ref.ensure_copy_code {
            unsafe { f(ctx) }
        } else {
            GCL_VMM_RC_NOTSUPP
        };
        if crc != GCL_VMM_RC_OK {
            unsafe { set_diag(gc_ref.build_diag, 3, 11) };
            return GCL_VMM_RC_NOTSUPP;
        }
    }
    let wst = unsafe { gops_wait(ops_ref, ctx) };
    if wst != GCL_VMM_RC_OK {
        unsafe { set_diag(gc_ref.build_diag, 3, 12) };
        return wst;
    }
    unsafe { set_u32_val(gc_ref.last_graph_handle, 0) };
    if items.is_null() || metas.is_null() || count < 2 || count > 2048 {
        unsafe { set_diag(gc_ref.build_diag, 3, 13) };
        return GCL_VMM_RC_INVAL;
    }

    let max_lmem = unsafe { gcl_rs_qmd_scan_max_lmem(items, count) };
    unsafe { set_diag(gc_ref.build_diag, 0, max_lmem as u64) };
    if let Some(f) = ops_ref.ensure_lmem {
        let lrc = unsafe { f(ctx, gc_ref as *mut GclRsGraphCtx, max_lmem) };
        if lrc != GCL_VMM_RC_OK {
            unsafe { set_diag(gc_ref.build_diag, 3, 1) };
            return lrc;
        }
    }

    let mut slot = gc_ref.max_graphs;
    let mut i = 0u32;
    while i < gc_ref.max_graphs {
        if unsafe { (*gc_ref.graphs.add(i as usize)).valid } == 0 {
            slot = i;
            break;
        }
        i += 1;
    }
    if slot == gc_ref.max_graphs {
        unsafe { set_diag(gc_ref.build_diag, 3, 2) };
        return GCL_VMM_RC_NOMEM;
    }

    let tmp_bytes = (count as u64).saturating_mul(8 + 16);
    let rep3_arr = unsafe { gops_alloc(ops_ref, tmp_bytes, TAG_GRAPH_TMP) as *mut u64 };
    if rep3_arr.is_null() {
        unsafe { set_diag(gc_ref.build_diag, 3, 3) };
        return GCL_VMM_RC_NOMEM;
    }
    let node_cb_off = unsafe { rep3_arr.add(count as usize) as *mut u32 };
    let node_cb_size = unsafe { node_cb_off.add(count as usize) };
    let node_qmd_off = unsafe { node_cb_size.add(count as usize) };
    let param_bytes_arr = unsafe { node_qmd_off.add(count as usize) };

    let mut s = 0u32;
    while s < count {
        unsafe {
            let it = &*items.add(s as usize);
            ptr::write(rep3_arr.add(s as usize), it.rep[3]);
            ptr::write(param_bytes_arr.add(s as usize), it.param_bytes);
        }
        s += 1;
    }
    let mut is_dag = unsafe { ((*items).rep[3] & GCL6_DAG_FLAG_VALID) != 0 };
    let mut total_bytes = 0u32;
    if unsafe {
        gcl_rs_graph_layout_nodes(
            param_bytes_arr,
            count,
            node_cb_off,
            node_cb_size,
            node_qmd_off,
            &mut total_bytes,
        )
    } == 0
    {
        unsafe { gops_free(ops_ref, rep3_arr as *mut c_void, TAG_GRAPH_TMP) };
        return GCL_VMM_RC_INVAL;
    }

    let mut emit_dag_state = false;
    let mut used_sem_mask = 0u32;
    let mut push_words = 0u32;
    let mut push_bytes = 0u32;
    let mut push_off = 0u32;
    let mut dag_sem_off = 0u32;
    if is_dag {
        emit_dag_state = gc_ref.channel_state_init == 0
            || gc_ref.channel_state_lmem_va != gc_ref.local_mem_va
            || gc_ref.channel_state_lmem_tpc != gc_ref.local_mem_per_tpc
            || gc_ref.channel_state_tex_gen != gc_ref.tex_pool_gen
            || gc_ref.lmem_max_sm_count != 0;
        if unsafe {
            gcl_rs_dag_scan_header(
                rep3_arr,
                count,
                u32::from(emit_dag_state),
                u32::from(gc_ref.local_mem_va != 0),
                u32::from(gc_ref.has_tex_pool != 0),
                gc_ref.tex_pool_gen,
                GCL_CODE_ARENA_CHUNK_BYTES,
                &mut used_sem_mask,
                &mut push_words,
                &mut push_bytes,
            )
        } == 0
        {
            is_dag = false;
            push_words = 0;
            push_bytes = 0;
        } else {
            push_off = total_bytes;
            total_bytes = total_bytes.saturating_add(push_bytes);
            dag_sem_off = total_bytes;
            total_bytes = total_bytes.saturating_add(256);
        }
    }

    let used_now = if !gc_ref.arena_used.is_null() {
        unsafe { ptr::read(gc_ref.arena_used) }
    } else {
        0
    };
    let hint_now = if !gc_ref.arena_hint.is_null() {
        unsafe { ptr::read(gc_ref.arena_hint) }
    } else {
        0
    };
    let mut cur_off = 0u32;
    if unsafe {
        gcl_rs_graph_find_space(
            gc_ref.arena_bits,
            gc_ref.bit_words,
            gc_ref.arena_bytes,
            used_now,
            hint_now,
            total_bytes,
            &mut cur_off,
        )
    } == 0
    {
        unsafe {
            set_diag(gc_ref.build_diag, 2, used_now as u64);
            set_diag(gc_ref.build_diag, 3, 4);
            gops_free(ops_ref, rep3_arr as *mut c_void, TAG_GRAPH_TMP);
        }
        return GCL_VMM_RC_NOMEM;
    }

    let base_va = gc_ref.graph_arena_va_base.wrapping_add(cur_off as u64);
    let dag_sem_base = if is_dag {
        base_va.wrapping_add(dag_sem_off as u64)
    } else {
        0
    };
    let mut chunk_start_off = 0u32;
    let mut chunk_used = 0u32;
    let mut status = unsafe {
        upload_graph_chunks_inner(
            ops_ref,
            ctx,
            gc_ref,
            items,
            metas,
            count,
            node_cb_off,
            node_cb_size,
            node_qmd_off,
            base_va,
            dag_sem_base,
            is_dag,
            &mut chunk_start_off,
            &mut chunk_used,
            true,
        )
    };
    let mut pending_push: *mut u32 = ptr::null_mut();
    let mut lmem_patch_off = 0u32;

    if status == GCL_VMM_RC_OK && is_dag && push_bytes > 0 {
        if chunk_used.saturating_add(push_bytes).saturating_add(256) > GCL_CODE_ARENA_CHUNK_BYTES {
            unsafe { gops_barrier(ops_ref) };
            status = unsafe {
                gops_copy_d2d(
                    ops_ref,
                    ctx,
                    gc_ref.stage_va,
                    base_va.wrapping_add(chunk_start_off as u64),
                    chunk_used as u64,
                    1,
                )
            };
            if status == GCL_VMM_RC_OK {
                chunk_start_off = chunk_start_off.wrapping_add(chunk_used);
                chunk_used = 0;
            }
        }
        if status == GCL_VMM_RC_OK {
            let pb = unsafe { gc_ref.stage_cpu.add(chunk_used as usize) as *mut u32 };
            unsafe { ptr::write_bytes(pb as *mut u8, 0, (push_bytes + 256) as usize) };
            let nw = unsafe {
                gcl_rs_dag_emit_pushbuf_ex(
                    pb,
                    push_bytes / 4,
                    rep3_arr,
                    node_qmd_off,
                    count,
                    base_va,
                    dag_sem_base,
                    used_sem_mask,
                    u32::from(emit_dag_state),
                    gc_ref.compute_class,
                    gc_ref.local_mem_va,
                    gc_ref.local_mem_per_tpc,
                    gc_ref.lmem_max_sm_count,
                    u32::from(gc_ref.has_tex_pool != 0),
                    gc_ref.tex_pool_gen,
                    gc_ref.tsc_va,
                    gc_ref.tic_va,
                    &mut lmem_patch_off,
                )
            };
            push_words = nw;
            if nw > 0 {
                if nw > 30 * 1024 || nw > push_bytes / 4 {
                    status = GCL_VMM_RC_INVAL;
                } else {
                    pending_push =
                        unsafe { gops_alloc(ops_ref, (nw as u64) * 4, TAG_GRAPH_PUSH) as *mut u32 };
                    if pending_push.is_null() {
                        status = GCL_VMM_RC_NOMEM;
                    } else {
                        unsafe { ptr::copy_nonoverlapping(pb, pending_push, nw as usize) };
                    }
                }
            }
            chunk_used = chunk_used.saturating_add(push_bytes).saturating_add(256);
        }
    }

    if status == GCL_VMM_RC_OK && chunk_used > 0 {
        unsafe { gops_barrier(ops_ref) };
        status = unsafe {
            gops_copy_d2d(
                ops_ref,
                ctx,
                gc_ref.stage_va,
                base_va.wrapping_add(chunk_start_off as u64),
                chunk_used as u64,
                1,
            )
        };
    }

    if status == GCL_VMM_RC_OK {
        let g = unsafe { &mut *gc_ref.graphs.add(slot as usize) };
        g.push_cpu = pending_push;
        pending_push = ptr::null_mut();
        g.valid = 1;
        g.is_dag = u8::from(is_dag);
        g.count = count;
        g.arena_off = cur_off;
        g.arena_bytes = total_bytes;
        g.start_qmd_va = base_va.wrapping_add(unsafe { ptr::read(node_qmd_off) } as u64);
        g.push_va = if is_dag {
            base_va.wrapping_add(push_off as u64)
        } else {
            0
        };
        g.dag_sem_va = dag_sem_base;
        g.push_words = if is_dag { push_words } else { 0 };
        g.lmem_patch_off = lmem_patch_off;
        g.built_local_mem_va = gc_ref.local_mem_va;
        g.built_local_mem_per_tpc = gc_ref.local_mem_per_tpc;
        g.built_tex_gen = gc_ref.tex_pool_gen;
        g.last_tag = 0;
        unsafe {
            gcl_rs_graph_commit_space(
                gc_ref.arena_bits,
                gc_ref.bit_words,
                gc_ref.arena_bytes,
                gc_ref.arena_used,
                gc_ref.arena_hint,
                cur_off,
                total_bytes,
            );
            set_u8_flag(gc_ref.data_dirty, 1);
            gops_publish(ops_ref, ctx);
            ptr::write(out_handle, slot + 1);
        }
    }

    if !pending_push.is_null() {
        unsafe { gops_free(ops_ref, pending_push as *mut c_void, TAG_GRAPH_PUSH) };
    }
    unsafe { gops_free(ops_ref, rep3_arr as *mut c_void, TAG_GRAPH_TMP) };
    status
}

/// Updates an existing non-DAG prebuilt graph in place or relocates it (`GclHwGraphUpdate`).
///
/// # Safety
/// `ops`, `gc`, `items`, and `metas` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_graph_update(
    ops: *const GclRsGraphOps,
    ctx: *mut c_void,
    gc: *mut GclRsGraphCtx,
    handle: u32,
    items: *const GclLaunchEx,
    metas: *const GclBatchMeta,
    count: u32,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() || gc.is_null() || !gc.is_aligned() {
        return GCL_VMM_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let gc_ref = unsafe { &mut *gc };
    if gc_ref.hw_ready == 0
        || gc_ref.graph_arena_vid_pa == 0
        || gc_ref.arena_bytes == 0
        || gc_ref.stage_cpu.is_null()
        || gc_ref.has_stage_pt == 0
        || gc_ref.graphs.is_null()
    {
        return GCL_VMM_RC_NOTSUPP;
    }
    if items.is_null()
        || metas.is_null()
        || count < 2
        || count > 2048
        || handle == 0
        || handle > gc_ref.max_graphs
    {
        return GCL_VMM_RC_INVAL;
    }
    let g = unsafe { &mut *gc_ref.graphs.add((handle - 1) as usize) };
    if g.valid == 0 {
        return GCL_VMM_RC_INVAL;
    }
    if g.is_dag != 0 {
        return GCL_VMM_RC_NOTSUPP;
    }
    if gc_ref.ce_avail == 0 {
        let crc = if let Some(f) = ops_ref.ensure_copy_code {
            unsafe { f(ctx) }
        } else {
            GCL_VMM_RC_NOTSUPP
        };
        if crc != GCL_VMM_RC_OK {
            return GCL_VMM_RC_NOTSUPP;
        }
    }
    let wst = unsafe { gops_wait(ops_ref, ctx) };
    if wst != GCL_VMM_RC_OK {
        return wst;
    }
    unsafe { set_u32_val(gc_ref.last_graph_handle, 0) };
    let max_lmem = unsafe { gcl_rs_qmd_scan_max_lmem(items, count) };
    if let Some(f) = ops_ref.ensure_lmem {
        let lrc = unsafe { f(ctx, gc_ref as *mut GclRsGraphCtx, max_lmem) };
        if lrc != GCL_VMM_RC_OK {
            return lrc;
        }
    }

    let node_cb_off =
        unsafe { gops_alloc(ops_ref, (count as u64) * 16, TAG_GRAPH_UPD) as *mut u32 };
    if node_cb_off.is_null() {
        return GCL_VMM_RC_NOMEM;
    }
    let node_cb_size = unsafe { node_cb_off.add(count as usize) };
    let node_qmd_off = unsafe { node_cb_size.add(count as usize) };
    let param_bytes_arr = unsafe { node_qmd_off.add(count as usize) };

    let mut s = 0u32;
    while s < count {
        unsafe { ptr::write(param_bytes_arr.add(s as usize), (*items.add(s as usize)).param_bytes) };
        s += 1;
    }
    let mut total_bytes = 0u32;
    if unsafe {
        gcl_rs_graph_layout_nodes(
            param_bytes_arr,
            count,
            node_cb_off,
            node_cb_size,
            node_qmd_off,
            &mut total_bytes,
        )
    } == 0
    {
        unsafe { gops_free(ops_ref, node_cb_off as *mut c_void, TAG_GRAPH_UPD) };
        return GCL_VMM_RC_INVAL;
    }

    let mut cur_off = 0u32;
    if total_bytes <= g.arena_bytes {
        cur_off = g.arena_off;
    } else {
        let used_now = if !gc_ref.arena_used.is_null() {
            unsafe { ptr::read(gc_ref.arena_used) }
        } else {
            0
        };
        let hint_now = if !gc_ref.arena_hint.is_null() {
            unsafe { ptr::read(gc_ref.arena_hint) }
        } else {
            0
        };
        if unsafe {
            gcl_rs_graph_find_space(
                gc_ref.arena_bits,
                gc_ref.bit_words,
                gc_ref.arena_bytes,
                used_now,
                hint_now,
                total_bytes,
                &mut cur_off,
            )
        } == 0
        {
            unsafe { gops_free(ops_ref, node_cb_off as *mut c_void, TAG_GRAPH_UPD) };
            return GCL_VMM_RC_NOMEM;
        }
    }

    let base_va = gc_ref.graph_arena_va_base.wrapping_add(cur_off as u64);
    let mut chunk_start_off = 0u32;
    let mut chunk_used = 0u32;
    let mut status = unsafe {
        upload_graph_chunks_inner(
            ops_ref,
            ctx,
            gc_ref,
            items,
            metas,
            count,
            node_cb_off,
            node_cb_size,
            node_qmd_off,
            base_va,
            g.dag_sem_va,
            g.is_dag != 0,
            &mut chunk_start_off,
            &mut chunk_used,
            false,
        )
    };
    if status == GCL_VMM_RC_OK && chunk_used > 0 {
        unsafe { gops_barrier(ops_ref) };
        status = unsafe {
            gops_copy_d2d(
                ops_ref,
                ctx,
                gc_ref.stage_va,
                base_va.wrapping_add(chunk_start_off as u64),
                chunk_used as u64,
                1,
            )
        };
    }
    if status == GCL_VMM_RC_OK {
        g.count = count;
        if cur_off != g.arena_off {
            unsafe {
                gcl_rs_graph_commit_space(
                    gc_ref.arena_bits,
                    gc_ref.bit_words,
                    gc_ref.arena_bytes,
                    gc_ref.arena_used,
                    gc_ref.arena_hint,
                    cur_off,
                    total_bytes,
                );
                gcl_rs_graph_free_space(
                    gc_ref.arena_bits,
                    gc_ref.bit_words,
                    gc_ref.arena_used,
                    gc_ref.arena_hint,
                    g.arena_off,
                    g.arena_bytes,
                );
            }
            g.arena_off = cur_off;
        } else if total_bytes < g.arena_bytes {
            unsafe {
                gcl_rs_graph_free_space(
                    gc_ref.arena_bits,
                    gc_ref.bit_words,
                    gc_ref.arena_used,
                    gc_ref.arena_hint,
                    cur_off.wrapping_add(total_bytes),
                    g.arena_bytes - total_bytes,
                );
            }
        }
        g.arena_bytes = total_bytes;
        g.start_qmd_va = base_va.wrapping_add(unsafe { ptr::read(node_qmd_off) } as u64);
        unsafe {
            set_u8_flag(gc_ref.data_dirty, 1);
            gops_publish(ops_ref, ctx);
        }
    }
    unsafe { gops_free(ops_ref, node_cb_off as *mut c_void, TAG_GRAPH_UPD) };
    status
}

/* ==================== CodeArena, ConstBuf & CopyCode Helpers (migrated from gcl_hw.c) ==================== */

/// Context for CodeArena upload, constant buffer staging, and SM-copy SASS staging.
#[repr(C)]
pub struct GclRsArenaCtx {
    pub code_arena_buf: *const GclRsDmaBuf,
    pub code_arena_pts: *const GclRsDmaBuf,
    pub stage_cpu: *mut u8,
    pub cb3_sys_cpu: *mut u8,
    pub cb4_sys_cpu: *mut u8,
    pub code_arena_chunk: *mut u32,
    pub code_arena_off: *mut u32,
    pub cb3_bytes: *mut u32,
    pub cb4_bytes: *mut u32,
    pub copy_code_ready: *mut u8,
    pub data_dirty: *mut u8,
    pub vram_bytes: u64,
    pub code_arena_vid_pa: u64,
    pub code_arena_va_base: u64,
    pub stage_va: u64,
    pub cb3_ext_va: u64,
    pub cb4_ext_va: u64,
    pub copy_ext_va: u64,
    pub copy2d_ext_va: u64,
    pub boot0: u32,
    pub code_arena_max_chunks: u32,
    pub hw_ready: u8,
    pub has_stage_pt: u8,
    pub ce_avail: u8,
    pub direct_ce2: u8,
    pub _pad: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclRsArenaCtx>() == 168);
};

/// Allocates and uploads kernel SASS + CB2 into VRAM or SysMem CodeArena (`GclHwArenaAlloc`).
///
/// # Safety
/// `ops`, `ac`, `code`, `out_code_va`, and `out_cb2_va` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_arena_alloc(
    ops: *const GclRsGraphOps,
    ctx: *mut c_void,
    ac: *const GclRsArenaCtx,
    code: *const u8,
    text_len: u32,
    c2_len: u32,
    out_code_va: *mut u64,
    out_cb2_va: *mut u64,
) -> u32 {
    if ops.is_null()
        || !ops.is_aligned()
        || ac.is_null()
        || !ac.is_aligned()
        || out_code_va.is_null()
        || !out_code_va.is_aligned()
        || out_cb2_va.is_null()
        || !out_cb2_va.is_aligned()
    {
        return 0;
    }
    unsafe {
        ptr::write(out_code_va, 0);
        ptr::write(out_cb2_va, 0);
    }
    if code.is_null() {
        return 0;
    }
    let ops_ref = unsafe { &*ops };
    let ac_ref = unsafe { &*ac };
    let mut max_chunks = ac_ref.code_arena_max_chunks;
    if max_chunks == 0 || max_chunks > GCL_CODE_ARENA_CHUNKS_MAX {
        max_chunks = gcl_hw_code_arena_chunks(ac_ref.vram_bytes).min(GCL_CODE_ARENA_CHUNKS_MAX);
    }
    let vram_backed = ac_ref.code_arena_vid_pa != 0
        && ac_ref.hw_ready != 0
        && !ac_ref.stage_cpu.is_null()
        && ac_ref.has_stage_pt != 0;
    let cur_chunk = if !ac_ref.code_arena_chunk.is_null() {
        unsafe { ptr::read(ac_ref.code_arena_chunk) }
    } else {
        0
    };
    let cur_off = if !ac_ref.code_arena_off.is_null() {
        unsafe { ptr::read(ac_ref.code_arena_off) }
    } else {
        0
    };
    let mut plan = GclCodeArenaPlan::default();
    if unsafe {
        gcl_rs_qmd_code_arena_plan(
            text_len,
            c2_len,
            cur_chunk,
            cur_off,
            max_chunks,
            GCL_CODE_ARENA_CHUNK_BYTES,
            GCL_CODE_MAX_PLUS_CB2,
            u32::from(vram_backed),
            ac_ref.code_arena_va_base,
            &mut plan,
        )
    } == 0
    {
        return 0;
    }

    if vram_backed {
        if ac_ref.direct_ce2 == 0 && ac_ref.ce_avail == 0 {
            let crc = if let Some(f) = ops_ref.ensure_copy_code {
                unsafe { f(ctx) }
            } else {
                GCL_VMM_RC_NOTSUPP
            };
            if crc != GCL_VMM_RC_OK {
                return 0;
            }
        }
        let mut copied = 0u32;
        while copied < plan.need {
            let step = (plan.need - copied).min(GCL_CODE_ARENA_CHUNK_BYTES);
            if unsafe {
                gcl_rs_qmd_code_arena_stage_slice(
                    code,
                    text_len,
                    c2_len,
                    plan.text_aligned,
                    copied,
                    step,
                    ac_ref.stage_cpu,
                    GCL_CODE_ARENA_CHUNK_BYTES,
                )
            } == 0
            {
                return 0;
            }
            unsafe { gops_barrier(ops_ref) };
            let dst_va = plan.dst_base_va.wrapping_add(copied as u64);
            let cst = if ac_ref.direct_ce2 != 0 {
                if let Some(f) = ops_ref.ce_copy_ex {
                    unsafe { f(ctx, ac_ref.stage_va, dst_va, step as u64) }
                } else {
                    GCL_VMM_RC_NOTSUPP
                }
            } else {
                unsafe { gops_copy_d2d(ops_ref, ctx, ac_ref.stage_va, dst_va, step as u64, 1) }
            };
            if cst != GCL_VMM_RC_OK {
                return 0;
            }
            copied = copied.wrapping_add(step);
        }
    } else {
        let c = plan.alloc_chunk as usize;
        if ac_ref.code_arena_buf.is_null()
            || ac_ref.code_arena_pts.is_null()
            || c >= GCL_CODE_ARENA_CHUNKS_MAX as usize
        {
            return 0;
        }
        let buf_cpu = unsafe { (*ac_ref.code_arena_buf.add(c)).cpu };
        let pt_cpu = unsafe { (*ac_ref.code_arena_pts.add(c)).cpu };
        if buf_cpu.is_null() || pt_cpu.is_null() {
            return 0;
        }
        if unsafe {
            gcl_rs_qmd_code_arena_stage_slice(
                code,
                text_len,
                c2_len,
                plan.text_aligned,
                0,
                plan.need,
                buf_cpu.add(plan.alloc_off as usize),
                GCL_CODE_ARENA_CHUNK_BYTES.saturating_sub(plan.alloc_off),
            )
        } == 0
        {
            return 0;
        }
    }

    unsafe {
        ptr::write(out_code_va, plan.out_code_va);
        ptr::write(out_cb2_va, plan.out_cb2_va);
        set_u32_val(ac_ref.code_arena_chunk, plan.next_chunk);
        set_u32_val(ac_ref.code_arena_off, plan.next_off);
        set_u8_flag(ac_ref.data_dirty, 1);
        gops_barrier(ops_ref);
        if !vram_backed {
            gops_publish(ops_ref, ctx);
        }
    }
    1
}

/// Uploads constant buffer CB3 or CB4 into VRAM or SysMem (`GclHwSetConstBuf`).
///
/// # Safety
/// `ops`, `ac`, and `data` must be valid pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_set_const_buf(
    ops: *const GclRsGraphOps,
    ctx: *mut c_void,
    ac: *const GclRsArenaCtx,
    slot: u32,
    data: *const u8,
    bytes: u32,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() || ac.is_null() || !ac.is_aligned() || data.is_null() {
        return GCL_VMM_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let ac_ref = unsafe { &*ac };
    let max_bytes = if slot == 3 { GCL_CB3_MAX_BYTES } else { GCL_CB4_MAX_BYTES };
    let dst_va = if slot == 3 { ac_ref.cb3_ext_va } else { ac_ref.cb4_ext_va };
    let sys_cpu = if slot == 3 { ac_ref.cb3_sys_cpu } else { ac_ref.cb4_sys_cpu };
    if bytes == 0 || bytes > max_bytes {
        return GCL_VMM_RC_INVAL;
    }
    let wst = unsafe { gops_wait(ops_ref, ctx) };
    if wst != GCL_VMM_RC_OK {
        return wst;
    }
    if ac_ref.code_arena_vid_pa != 0
        && ac_ref.hw_ready != 0
        && !ac_ref.stage_cpu.is_null()
        && ac_ref.has_stage_pt != 0
    {
        if ac_ref.ce_avail == 0 {
            let crc = if let Some(f) = ops_ref.ensure_copy_code {
                unsafe { f(ctx) }
            } else {
                GCL_VMM_RC_NOTSUPP
            };
            if crc != GCL_VMM_RC_OK {
                return crc;
            }
        }
        unsafe {
            ptr::write_bytes(ac_ref.stage_cpu, 0, max_bytes as usize);
            ptr::copy_nonoverlapping(data, ac_ref.stage_cpu, bytes as usize);
            gops_barrier(ops_ref);
        }
        let cst = unsafe { gops_copy_d2d(ops_ref, ctx, ac_ref.stage_va, dst_va, max_bytes as u64, 1) };
        if cst != GCL_VMM_RC_OK {
            return cst;
        }
    } else if !sys_cpu.is_null() {
        unsafe {
            ptr::write_bytes(sys_cpu, 0, max_bytes as usize);
            ptr::copy_nonoverlapping(data, sys_cpu, bytes as usize);
        }
    } else {
        return GCL_VMM_RC_NOMEM;
    }
    unsafe {
        if slot == 3 {
            set_u32_val(ac_ref.cb3_bytes, bytes);
        } else {
            set_u32_val(ac_ref.cb4_bytes, bytes);
        }
        set_u8_flag(ac_ref.data_dirty, 1);
        gops_publish(ops_ref, ctx);
        gops_barrier(ops_ref);
    }
    GCL_VMM_RC_OK
}

/// Uploads resident SM copy kernels (`CopyU4` + `Copy2D`) into VRAM (`GclHwEnsureCopyCode`).
///
/// # Safety
/// `ops`, `ac`, `copy_u4_sass`, and `copy_2d_sass` must be valid pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_ensure_copy_code(
    ops: *const GclRsGraphOps,
    ctx: *mut c_void,
    ac: *const GclRsArenaCtx,
    copy_u4_sass: *const u8,
    copy_u4_bytes: u32,
    copy_u4_regs: u32,
    copy_2d_sass: *const u8,
    copy_2d_bytes: u32,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() || ac.is_null() || !ac.is_aligned() {
        return GCL_VMM_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    let ac_ref = unsafe { &*ac };
    if gcl_bar1_is_ampere(ac_ref.boot0) == 0 {
        unsafe { set_u8_flag(ac_ref.copy_code_ready, 0) };
        return GCL_VMM_RC_NOTSUPP;
    }
    if !ac_ref.copy_code_ready.is_null() && unsafe { ptr::read(ac_ref.copy_code_ready) } != 0 {
        return GCL_VMM_RC_OK;
    }
    if ac_ref.code_arena_vid_pa == 0 || ac_ref.stage_cpu.is_null() || ac_ref.has_stage_pt == 0 {
        return GCL_VMM_RC_NOTSUPP;
    }
    let Some(submit_fn) = ops_ref.submit_copy_batch else {
        return GCL_VMM_RC_NOTSUPP;
    };
    let launch = unsafe {
        gops_alloc(
            ops_ref,
            core::mem::size_of::<GclLaunchEx>() as u64,
            TAG_COPY_LAUNCH,
        ) as *mut GclLaunchEx
    };
    if launch.is_null() {
        return GCL_VMM_RC_NOMEM;
    }
    unsafe { ptr::write_bytes(launch as *mut u8, 0, core::mem::size_of::<GclLaunchEx>()) };

    let mut st = GCL_VMM_RC_NOTSUPP;
    if unsafe {
        gcl_rs_hw_stage_copy_code(
            ac_ref.stage_cpu,
            65_536,
            copy_u4_sass,
            copy_u4_bytes,
            ac_ref.stage_va,
            ac_ref.copy_ext_va,
            copy_u4_regs,
            launch,
        )
    } != 0
    {
        unsafe { gops_barrier(ops_ref) };
        st = unsafe { submit_fn(ctx, launch, copy_u4_sass, copy_u4_bytes) };
        if st == GCL_VMM_RC_OK {
            if unsafe {
                gcl_rs_hw_stage_copy_code(
                    ac_ref.stage_cpu,
                    32_768,
                    copy_2d_sass,
                    copy_2d_bytes,
                    ac_ref.stage_va,
                    ac_ref.copy2d_ext_va,
                    copy_u4_regs,
                    launch,
                )
            } != 0
            {
                unsafe { gops_barrier(ops_ref) };
                st = unsafe { submit_fn(ctx, launch, copy_u4_sass, copy_u4_bytes) };
            } else {
                st = GCL_VMM_RC_NOTSUPP;
            }
        }
    }
    unsafe { gops_free(ops_ref, launch as *mut c_void, TAG_COPY_LAUNCH) };
    if st == GCL_VMM_RC_OK {
        unsafe {
            set_u8_flag(ac_ref.copy_code_ready, 1);
            set_u8_flag(ac_ref.data_dirty, 1);
        }
    }
    st
}

/* ==================== User VASpace Installer, SM-Copy Builder & DMA Table Helpers ==================== */

/// Descriptor for table-driven DMA buffer allocation/release (`GclHwWorkerThread` / `GclHwStop`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GclRsDmaSpec {
    pub buf: *mut GclRsDmaBuf,
    pub bytes: u64,
}

const _: () = {
    assert!(core::mem::size_of::<GclRsDmaSpec>() == 16);
};

/// Input/output context for installing the user VASpace (`GclInstallUserVaspace`).
#[repr(C)]
pub struct GclRsInstallVaspaceIn {
    pub image_cpu: *mut u8,
    pub user_pt0_cpu: *mut u64,
    pub epde0_cpu: *mut u64,
    pub ept0_cpu: *mut u64,
    pub ept1_cpu: *mut u64,
    pub ept2_cpu: *mut u64,
    pub stage_pt_cpu: *mut u64,
    pub code_arena_buf: *const GclRsDmaBuf,
    pub code_arena_pts: *const GclRsDmaBuf,
    pub user_pts: *const GclRsDmaBuf,
    pub vram_spans: *mut GclSpan,
    pub big_va_spans: *mut GclSpan,
    pub free_spans: *mut GclVaSpan,
    pub graph_arena_bits: *mut u32,
    pub pt_in: GclCtrlPtPaIn,
    pub layout_in: GclVaspaceLayoutInput,
    pub stage_pt_pa: u64,
    pub code_arena_buf0_pa: u64,
    pub image_len: u32,
    pub staging_pt_start: u32,
    pub staging_pt_count: u32,
    pub max_vram_spans: u32,
    pub max_va_spans: u32,
    pub graph_bits_words: u32,
}

/// Allocates a table of DMA buffers via `ops.alloc_dma`; returns 1 if all succeeded, 0 on first failure.
///
/// # Safety
/// `ops` must be valid; `specs` must contain `count` valid `GclRsDmaSpec` entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_alloc_dma_table(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    specs: *const GclRsDmaSpec,
    count: u32,
) -> u32 {
    if ops.is_null() || !ops.is_aligned() || specs.is_null() || !specs.is_aligned() {
        return 0;
    }
    let ops_ref = unsafe { &*ops };
    let mut i = 0u32;
    while i < count {
        let sp = unsafe { &*specs.add(i as usize) };
        if sp.buf.is_null() || sp.bytes == 0 {
            return 0;
        }
        let Some(buf) = (unsafe { vmm_alloc_dma(ops_ref, ctx, sp.bytes) }) else {
            return 0;
        };
        unsafe { ptr::write(sp.buf, buf) };
        i += 1;
    }
    1
}

/// Frees a table of DMA buffers via `ops.free_dma`.
///
/// # Safety
/// `ops` must be valid; `bufs` must contain `count` pointers to `GclRsDmaBuf`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_free_dma_table(
    ops: *const GclRsVmmOps,
    bufs: *const *mut GclRsDmaBuf,
    count: u32,
) {
    if ops.is_null() || !ops.is_aligned() || bufs.is_null() || !bufs.is_aligned() {
        return;
    }
    let ops_ref = unsafe { &*ops };
    let mut i = 0u32;
    while i < count {
        let bp = unsafe { ptr::read(bufs.add(i as usize)) };
        if !bp.is_null() {
            unsafe { vmm_free_dma(ops_ref, &mut *bp) };
        }
        i += 1;
    }
}

/// Populates a `GclLaunchEx` descriptor for the resident SM-copy U4 fallback kernel.
///
/// # Safety
/// `out_launch` must point to a valid aligned `GclLaunchEx`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_prepare_sm_copy_u4(
    src_va: u64,
    dst_va: u64,
    copy_bytes: u64,
    max_blocks: u32,
    regs: u32,
    magic: u64,
    out_launch: *mut GclLaunchEx,
) -> u32 {
    if out_launch.is_null() || !out_launch.is_aligned() || copy_bytes == 0 {
        return 0;
    }
    unsafe { ptr::write_bytes(out_launch as *mut u8, 0, core::mem::size_of::<GclLaunchEx>()) };
    let ex = unsafe { &mut *out_launch };
    let mut blocks = 1u32;
    ex.param_bytes = unsafe {
        gcl_rs_pkt_sm_copy_u4_params(
            src_va,
            dst_va,
            copy_bytes,
            max_blocks,
            &mut blocks,
            ex.params.as_mut_ptr(),
            ex.params.len() as u32,
        )
    };
    ex.magic = magic;
    ex.grid = [blocks, 1, 1];
    ex.block = [256, 1, 1];
    ex.regs = regs;
    1
}

/// Installs the static control, staging, CodeArena, GraphArena, and VRAM/VA span tables
/// (`GclInstallUserVaspace`), outputting the computed `GclVaspaceLayoutPlan`.
///
/// # Safety
/// `inp` and `out_plan` must be valid aligned pointers with non-null page-table buffers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_install_user_vaspace(
    inp: *const GclRsInstallVaspaceIn,
    out_plan: *mut GclVaspaceLayoutPlan,
) -> i32 {
    if inp.is_null() || !inp.is_aligned() || out_plan.is_null() || !out_plan.is_aligned() {
        return -1;
    }
    let i_ref = unsafe { &*inp };
    if i_ref.image_cpu.is_null()
        || i_ref.user_pt0_cpu.is_null()
        || i_ref.epde0_cpu.is_null()
        || i_ref.ept0_cpu.is_null()
        || i_ref.ept1_cpu.is_null()
        || i_ref.ept2_cpu.is_null()
        || i_ref.vram_spans.is_null()
        || i_ref.big_va_spans.is_null()
        || i_ref.free_spans.is_null()
        || i_ref.image_len < (5 * GCL_VMM_PG as u32)
    {
        return -1;
    }

    unsafe { ptr::write_bytes(i_ref.image_cpu, 0, i_ref.image_len as usize) };
    if unsafe {
        gcl_rs_qmd_fill_ctrl_pagetables(
            &i_ref.pt_in,
            i_ref.image_cpu as *mut u64,
            i_ref.user_pt0_cpu,
            i_ref.epde0_cpu,
            i_ref.ept0_cpu,
            i_ref.ept1_cpu,
            i_ref.ept2_cpu,
        )
    } == 0
    {
        return -1;
    }

    if !i_ref.code_arena_buf.is_null() && !i_ref.code_arena_pts.is_null() {
        let max_c = i_ref.layout_in.max_code_chunks.min(GCL_CODE_ARENA_CHUNKS_MAX);
        let mut idx = 0u32;
        while idx < max_c {
            let b = unsafe { &*i_ref.code_arena_buf.add(idx as usize) };
            let pt = unsafe { &*i_ref.code_arena_pts.add(idx as usize) };
            if b.pa != 0 && !pt.cpu.is_null() {
                unsafe {
                    ptr::write(
                        i_ref.epde0_cpu.add(((3 + idx) as usize) * 2 + 1),
                        gcl_mmu_pde_sys(pt.pa),
                    );
                    gcl_rs_mmu_fill_pt0_contig(
                        pt.cpu as *mut u64,
                        0,
                        512,
                        b.pa,
                        GCL_MMU_TARGET_SYS,
                        0,
                    );
                }
            }
            idx += 1;
        }
    }

    if !i_ref.user_pts.is_null() {
        let pde0 = unsafe { i_ref.image_cpu.add(3 * GCL_VMM_PG as usize) as *mut u64 };
        let mut s = 0u32;
        while s < i_ref.staging_pt_count {
            let pt_idx = i_ref.staging_pt_start.saturating_add(s);
            if pt_idx < i_ref.layout_in.max_user_pts {
                let pa = unsafe { (*i_ref.user_pts.add(pt_idx as usize)).pa };
                unsafe {
                    ptr::write(pde0.add(((2 + pt_idx) as usize) * 2 + 1), gcl_mmu_pde_sys(pa));
                }
            }
            s += 1;
        }
    }

    unsafe {
        ptr::write_bytes(
            i_ref.vram_spans as *mut u8,
            0,
            (i_ref.max_vram_spans as usize).saturating_mul(core::mem::size_of::<GclSpan>()),
        );
    }

    let mut plan = GclVaspaceLayoutPlan::default();
    if unsafe { gcl_rs_plan_vaspace_layout(&i_ref.layout_in, &mut plan) } == 0 {
        return -1;
    }

    if plan.arenas_ready != 0 {
        if !i_ref.graph_arena_bits.is_null() && i_ref.graph_bits_words > 0 {
            unsafe {
                ptr::write_bytes(
                    i_ref.graph_arena_bits as *mut u8,
                    0,
                    (i_ref.graph_bits_words as usize).saturating_mul(4),
                );
            }
        }
        unsafe {
            gcl_rs_qmd_fill_arena_pagetables(
                i_ref.epde0_cpu,
                i_ref.stage_pt_cpu,
                i_ref.ept2_cpu,
                i_ref.stage_pt_pa,
                i_ref.code_arena_buf0_pa,
                plan.code_arena_vid_pa,
                plan.code_arena_max_chunks,
                plan.graph_arena_vid_pa,
                plan.graph_arena_chunks,
                plan.cb_const_vid_pa,
            );
        }
    }

    if plan.vram_ready != 0 && i_ref.max_vram_spans > 0 {
        unsafe {
            ptr::write(
                i_ref.vram_spans,
                GclSpan {
                    start_page: plan.vram_start_page,
                    count_pages: plan.vram_count_pages,
                    used: 1,
                },
            );
        }
    }

    if i_ref.max_va_spans > 0 {
        unsafe {
            ptr::write_bytes(
                i_ref.big_va_spans as *mut u8,
                0,
                (i_ref.max_va_spans as usize).saturating_mul(core::mem::size_of::<GclSpan>()),
            );
            ptr::write(
                i_ref.big_va_spans,
                GclSpan {
                    start_page: plan.big_va_start_page,
                    count_pages: plan.big_va_count_pages,
                    used: 1,
                },
            );
            ptr::write_bytes(
                i_ref.free_spans as *mut u8,
                0,
                (i_ref.max_va_spans as usize).saturating_mul(core::mem::size_of::<GclVaSpan>()),
            );
            ptr::write(
                i_ref.free_spans,
                GclVaSpan {
                    start: plan.small_va_start_page,
                    count: plan.small_va_count_pages,
                    used: 1,
                },
            );
        }
    }

    unsafe { ptr::write(out_plan, plan) };
    0
}

/// Pool allocation descriptor for table-driven boot allocation (`GclHwWorkerThread`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GclRsPoolAllocSpec {
    pub slot: *mut *mut c_void,
    pub bytes: u64,
    pub tag: u32,
    pub required: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclRsPoolAllocSpec>() == 24);
};

/// Allocates a table of non-paged pool buffers via `ops.alloc_pool`; returns 1 if all required succeeded.
///
/// # Safety
/// `ops` must be valid; `specs` must contain `count` valid `GclRsPoolAllocSpec` entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_alloc_pool_table(
    ops: *const GclRsVmmOps,
    specs: *const GclRsPoolAllocSpec,
    count: u32,
) -> u32 {
    if ops.is_null() || !ops.is_aligned() || specs.is_null() || !specs.is_aligned() {
        return 0;
    }
    let ops_ref = unsafe { &*ops };
    let mut i = 0u32;
    while i < count {
        let sp = unsafe { &*specs.add(i as usize) };
        if sp.slot.is_null() || sp.bytes == 0 {
            return 0;
        }
        let p = unsafe { vmm_alloc_pool(ops_ref, sp.bytes, sp.tag) };
        unsafe { ptr::write(sp.slot, p) };
        if p.is_null() && sp.required != 0 {
            return 0;
        }
        i += 1;
    }
    1
}

/// Allocates `UserPts[0..=staging_pt_count]` and `RxChunks[0..37]` (filling `rx_dma[0..rx_total]`).
///
/// # Safety
/// `ops`, `user_pts`, `rx_chunks`, `rx_chunk_count`, and `rx_dma` must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_alloc_boot_rings(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    user_pts: *mut GclRsDmaBuf,
    staging_pt_count: u32,
    rx_chunks: *mut GclRsDmaBuf,
    rx_chunk_count: *mut u32,
    rx_dma: *mut u64,
    rx_total: u32,
) -> u32 {
    if ops.is_null()
        || !ops.is_aligned()
        || user_pts.is_null()
        || rx_chunks.is_null()
        || rx_chunk_count.is_null()
        || rx_dma.is_null()
    {
        return 0;
    }
    let ops_ref = unsafe { &*ops };
    let mut i = 0u32;
    while i <= staging_pt_count {
        let Some(b) = (unsafe { vmm_alloc_dma(ops_ref, ctx, GCL_VMM_PG) }) else {
            return 0;
        };
        unsafe { ptr::write(user_pts.add(i as usize), b) };
        i += 1;
    }
    let mut rx_page = 0u32;
    let mut c = 0u32;
    while c < 37 && rx_page < rx_total {
        let Some(b) = (unsafe { vmm_alloc_dma(ops_ref, ctx, 1024 * 1024) }) else {
            return 0;
        };
        let pa = b.pa;
        unsafe {
            ptr::write(rx_chunks.add(c as usize), b);
            ptr::write(rx_chunk_count, ptr::read(rx_chunk_count).wrapping_add(1));
        }
        let mut p = 0u32;
        while p < 256 && rx_page < rx_total {
            unsafe { ptr::write(rx_dma.add(rx_page as usize), pa.wrapping_add((p as u64) * GCL_VMM_PG)) };
            rx_page += 1;
            p += 1;
        }
        c += 1;
    }
    1
}

/// Pool allocation/free pair for table-driven teardown (`GclHwStop`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GclRsPoolSlot {
    pub slot: *mut *mut c_void,
    pub tag: u32,
    pub pad: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclRsPoolSlot>() == 16);
};

/// Frees and nulls a table of non-paged pool allocations via `ops.free_pool`.
///
/// # Safety
/// `ops` must be valid; `slots` must contain `count` valid `GclRsPoolSlot` entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_free_pool_table(
    ops: *const GclRsVmmOps,
    slots: *const GclRsPoolSlot,
    count: u32,
) {
    if ops.is_null() || !ops.is_aligned() || slots.is_null() || !slots.is_aligned() {
        return;
    }
    let ops_ref = unsafe { &*ops };
    let mut i = 0u32;
    while i < count {
        let s = unsafe { &*slots.add(i as usize) };
        if !s.slot.is_null() {
            let p = unsafe { ptr::read(s.slot) };
            if !p.is_null() {
                unsafe {
                    vmm_free_pool(ops_ref, p, s.tag);
                    ptr::write(s.slot, ptr::null_mut());
                }
            }
        }
        i += 1;
    }
}

/// Frees `BigPts`/`BigPde0`, `RxChunks`, `UserPts`, `CodeArena`, and `Graphs[].PushCpu` during `GclHwStop`.
///
/// # Safety
/// All non-null array pointers must have the exact capacities passed in.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_stop_free_arrays(
    ops: *const GclRsVmmOps,
    big_pts: *mut *mut GclRsDmaBuf,
    big_pde0: *mut GclRsDmaBuf,
    big_pde1_count: u32,
    rx_chunks: *mut GclRsDmaBuf,
    rx_chunk_count: u32,
    user_pts: *mut GclRsDmaBuf,
    max_user_pts: u32,
    code_arena_buf: *mut GclRsDmaBuf,
    code_arena_pts: *mut GclRsDmaBuf,
    code_arena_chunks: u32,
    graphs: *mut GclRsPrebuiltGraph,
    max_graphs: u32,
) {
    if ops.is_null() || !ops.is_aligned() {
        return;
    }
    let ops_ref = unsafe { &*ops };
    if !big_pts.is_null() && !big_pde0.is_null() {
        let mut i = 0u32;
        while i < big_pde1_count {
            let pts = unsafe { ptr::read(big_pts.add(i as usize)) };
            if !pts.is_null() {
                let mut j = 0usize;
                while j < BIG_PT_ENTRIES as usize {
                    unsafe { vmm_free_dma(ops_ref, &mut *pts.add(j)) };
                    j += 1;
                }
                unsafe {
                    vmm_free_pool(ops_ref, pts as *mut c_void, TAG_BIG_PT_ARR);
                    ptr::write(big_pts.add(i as usize), ptr::null_mut());
                }
            }
            unsafe { vmm_free_dma(ops_ref, &mut *big_pde0.add(i as usize)) };
            i += 1;
        }
    }
    if !rx_chunks.is_null() {
        let mut i = 0u32;
        while i < rx_chunk_count {
            unsafe { vmm_free_dma(ops_ref, &mut *rx_chunks.add(i as usize)) };
            i += 1;
        }
    }
    if !user_pts.is_null() {
        let mut i = 0u32;
        while i < max_user_pts {
            unsafe { vmm_free_dma(ops_ref, &mut *user_pts.add(i as usize)) };
            i += 1;
        }
    }
    if !code_arena_buf.is_null() && !code_arena_pts.is_null() {
        let mut i = 0u32;
        while i < code_arena_chunks {
            unsafe {
                vmm_free_dma(ops_ref, &mut *code_arena_buf.add(i as usize));
                vmm_free_dma(ops_ref, &mut *code_arena_pts.add(i as usize));
            }
            i += 1;
        }
    }
    if !graphs.is_null() {
        let mut i = 0u32;
        while i < max_graphs {
            let g = unsafe { &mut *graphs.add(i as usize) };
            if !g.push_cpu.is_null() {
                unsafe { vmm_free_pool(ops_ref, g.push_cpu as *mut c_void, TAG_GRAPH_PUSH) };
                g.push_cpu = ptr::null_mut();
            }
            i += 1;
        }
    }
}

/// Updates a TIC/TSC entry inside `TexPoolBuf` under lock and bumps `TexPoolGen` (`GclHwSetTexEntry`).
///
/// # Safety
/// `ops`, `tex_cpu`, `tex_pool_gen`, `ch_state_init`, `last_rel_wfi`, and `data_dirty` must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_set_tex_entry(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    tex_cpu: *mut u8,
    tic_idx: u32,
    tsc_idx: u32,
    tic: *const u8,
    tsc: *const u8,
    tex_pool_gen: *mut u32,
    ch_state_init: *mut u8,
    last_rel_wfi: *mut u8,
    data_dirty: *mut u8,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() || tex_cpu.is_null() || tic_idx >= 1024 || tsc_idx >= 256
    {
        return GCL_VMM_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    unsafe {
        vmm_lock(ops_ref, ctx);
        if !tic.is_null() {
            ptr::copy_nonoverlapping(tic, tex_cpu.add((tic_idx as usize) * 32), 32);
        }
        if !tsc.is_null() {
            ptr::copy_nonoverlapping(tsc, tex_cpu.add(0x8000 + (tsc_idx as usize) * 32), 32);
        }
        vmm_barrier(ops_ref);
        if !tex_pool_gen.is_null() && tex_pool_gen.is_aligned() {
            ptr::write(tex_pool_gen, ptr::read(tex_pool_gen).wrapping_add(1));
        }
        set_u8_flag(ch_state_init, 0);
        set_u8_flag(last_rel_wfi, 0);
        set_u8_flag(data_dirty, 1);
        vmm_publish_um(ops_ref, ctx);
        vmm_unlock(ops_ref, ctx);
    }
    GCL_VMM_RC_OK
}

/// Routes a D2D copy between hardware CE and SM-copy U4 fallback (`GclHwCopyD2DEx`).
///
/// # Safety
/// `ce_copy_fn` and `sm_copy_fn` may be called when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vmm_copy_d2d_ex(
    ops: *const GclRsVmmOps,
    ctx: *mut c_void,
    boot0: u32,
    hw_ready: u32,
    ce_ready: u32,
    ce_disabled: u32,
    prefer_ce: u32,
    src_va: u64,
    dst_va: u64,
    bytes: u64,
    data_dirty: *mut u8,
    ce_copy_fn: Option<unsafe extern "C" fn(ctx: *mut c_void, s: u64, d: u64, n: u64) -> i32>,
    sm_copy_fn: Option<unsafe extern "C" fn(ctx: *mut c_void, s: u64, d: u64, n: u64, max_blk: u32) -> i32>,
) -> i32 {
    if ops.is_null() || !ops.is_aligned() || hw_ready == 0 || src_va == 0 || dst_va == 0 || bytes == 0
    {
        return GCL_VMM_RC_INVAL;
    }
    let ops_ref = unsafe { &*ops };
    if gcl_rs_ce_should_use_hw_ce(boot0, ce_ready, ce_disabled, prefer_ce, src_va, dst_va, bytes) != 0
    {
        if let Some(f) = ce_copy_fn {
            if unsafe { f(ctx, src_va, dst_va, bytes) } == GCL_VMM_RC_OK {
                unsafe {
                    set_u8_flag(data_dirty, 1);
                    vmm_publish_um(ops_ref, ctx);
                }
                return GCL_VMM_RC_OK;
            }
        }
    }
    if gcl_bar1_is_ampere(boot0) == 0 {
        return GCL_VMM_RC_NOTSUPP;
    }
    let vec_bytes = bytes & !15u64;
    if vec_bytes == 0 {
        return GCL_VMM_RC_INVAL;
    }
    let wst = unsafe { vmm_wait_pending(ops_ref, ctx) };
    if wst != GCL_VMM_RC_OK {
        return wst;
    }
    let rc = if let Some(f) = sm_copy_fn {
        unsafe { f(ctx, src_va, dst_va, vec_bytes, 656) }
    } else {
        GCL_VMM_RC_NOTSUPP
    };
    unsafe {
        set_u8_flag(data_dirty, 1);
        vmm_publish_um(ops_ref, ctx);
    }
    rc
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::boxed::Box;
    use std::vec;
    use std::vec::Vec;

    struct MockVmmCtx {
        allocs: Vec<Box<[u8; 4096]>>,
        free_count: usize,
        tlb_inv_count: usize,
        publish_count: usize,
        next_pa: u64,
        locks: usize,
    }

    impl MockVmmCtx {
        fn new() -> Self {
            Self {
                allocs: Vec::new(),
                free_count: 0,
                tlb_inv_count: 0,
                publish_count: 0,
                next_pa: 0x0010_0000,
                locks: 0,
            }
        }
    }

    unsafe extern "C" fn mock_alloc_pool(bytes: u64, _tag: u32) -> *mut c_void {
        let layout = std::alloc::Layout::from_size_align(bytes as usize, 8).unwrap();
        let p = unsafe { std::alloc::alloc_zeroed(layout) };
        p as *mut c_void
    }

    unsafe extern "C" fn mock_free_pool(p: *mut c_void, _tag: u32) {
        if !p.is_null() {
            // Tests keep fixed max sizes; record via no-op or leak-free dealloc in dedicated harness.
            let _ = p;
        }
    }

    unsafe extern "C" fn mock_alloc_dma(
        ctx: *mut c_void,
        bytes: u64,
        out: *mut GclRsDmaBuf,
    ) -> u32 {
        assert_eq!(bytes, GCL_VMM_PG);
        let m = unsafe { &mut *(ctx as *mut MockVmmCtx) };
        let mut page = Box::new([0u8; 4096]);
        let cpu = page.as_mut_ptr();
        let pa = m.next_pa;
        m.next_pa += 0x1000;
        let handle = Box::into_raw(page) as *mut c_void;
        unsafe {
            ptr::write(
                out,
                GclRsDmaBuf {
                    handle,
                    cpu,
                    pa,
                    bytes: bytes as usize,
                },
            );
        }
        let _ = &m.allocs;
        1
    }

    unsafe extern "C" fn mock_free_dma(buf: *mut GclRsDmaBuf) {
        let b = unsafe { &mut *buf };
        if !b.handle.is_null() {
            let _ = unsafe { Box::from_raw(b.handle as *mut [u8; 4096]) };
            b.handle = ptr::null_mut();
            b.cpu = ptr::null_mut();
            b.pa = 0;
            b.bytes = 0;
        }
    }

    unsafe extern "C" fn mock_lock(ctx: *mut c_void) {
        unsafe { (*(ctx as *mut MockVmmCtx)).locks += 1 };
    }

    unsafe extern "C" fn mock_unlock(ctx: *mut c_void) {
        let m = unsafe { &mut *(ctx as *mut MockVmmCtx) };
        assert!(m.locks > 0);
        m.locks -= 1;
    }

    unsafe extern "C" fn mock_wait(_ctx: *mut c_void) -> i32 {
        GCL_VMM_RC_OK
    }

    unsafe extern "C" fn mock_tlb(ctx: *mut c_void) {
        unsafe { (*(ctx as *mut MockVmmCtx)).tlb_inv_count += 1 };
    }

    unsafe extern "C" fn mock_pub(ctx: *mut c_void) {
        unsafe { (*(ctx as *mut MockVmmCtx)).publish_count += 1 };
    }

    unsafe extern "C" fn mock_bar() {}

    fn mock_ops() -> GclRsVmmOps {
        GclRsVmmOps {
            alloc_pool: Some(mock_alloc_pool),
            free_pool: Some(mock_free_pool),
            alloc_dma: Some(mock_alloc_dma),
            free_dma: Some(mock_free_dma),
            lock_acquire: Some(mock_lock),
            lock_release: Some(mock_unlock),
            wait_pending: Some(mock_wait),
            tlb_invalidate: Some(mock_tlb),
            publish_um: Some(mock_pub),
            mem_barrier: Some(mock_bar),
        }
    }

    #[test]
    fn vmm_struct_layout_matches_c_abi() {
        assert_eq!(core::mem::size_of::<GclRsDmaBuf>(), 32);
        assert_eq!(core::mem::offset_of!(GclRsDmaBuf, handle), 0);
        assert_eq!(core::mem::offset_of!(GclRsDmaBuf, cpu), 8);
        assert_eq!(core::mem::offset_of!(GclRsDmaBuf, pa), 16);
        assert_eq!(core::mem::offset_of!(GclRsDmaBuf, bytes), 24);
    }

    #[test]
    fn vmm_alloc_map_unmap_free_roundtrip() {
        let ops = mock_ops();
        let mut ctx = MockVmmCtx::new();
        let mut user_pts = [GclRsDmaBuf::zeroed(); 32];
        let mut big_pde0 = [GclRsDmaBuf::zeroed(); 4];
        let mut big_pts = [ptr::null_mut::<GclRsDmaBuf>(); 4];
        let mut pde0_user = vec![0u64; 512];
        let mut pde1 = vec![0u64; 512];
        let mut vram_spans = [GclSpan {
            start_page: 0,
            count_pages: 0,
            used: 0,
        }; 16];
        vram_spans[0] = GclSpan {
            start_page: 0x2000,
            count_pages: 4096,
            used: 1,
        };
        let mut big_va_spans = [GclSpan {
            start_page: 0,
            count_pages: 0,
            used: 0,
        }; 16];
        big_va_spans[0] = GclSpan {
            start_page: 0,
            count_pages: 4 * 256 * 512,
            used: 1,
        };
        let mut free_spans = [GclVaSpan {
            start: 0,
            count: 0,
            used: 0,
        }; 16];
        free_spans[0] = GclVaSpan {
            start: 17 * 512,
            count: 10 * 512,
            used: 1,
        };
        let mut total_mapped = 0u64;
        let mut last_win = 0u32;
        let mut tlb_dirty = 0u8;
        let mut data_dirty = 0u8;
        let st = GclRsVmmState {
            user_pts: user_pts.as_mut_ptr(),
            big_pde0: big_pde0.as_mut_ptr(),
            big_pts: big_pts.as_mut_ptr(),
            vram_spans: vram_spans.as_mut_ptr(),
            big_va_spans: big_va_spans.as_mut_ptr(),
            free_spans: free_spans.as_mut_ptr(),
            pde0_user: pde0_user.as_mut_ptr(),
            pde1: pde1.as_mut_ptr(),
            total_mapped_pages: &mut total_mapped,
            last_window: &mut last_win,
            tlb_dirty: &mut tlb_dirty,
            data_dirty: &mut data_dirty,
            staging_va: 0x80_4060_0000,
            bar1_mapped_base_pa: 0,
            bar1_mapped_bytes: 0,
            user_va_base: 0x80_4040_0000,
            big_va_base: 0x80_8000_0000,
            big_max_pages: 4 * 256 * 512,
            max_user_pts: 32,
            big_pde1_start: 4,
            big_pde1_count: 4,
            max_vram_spans: 16,
            max_va_spans: 16,
            user_pool_start_page: 17 * 512,
            max_user_pages: 32 * 512,
            hw_ready: 1,
            vram_ready: 1,
            bar1_window_active: 0,
            multi_gpu: 1,
        };
        let mut va = 0u64;
        let mut pa = 0u64;
        let mut pages = 0u32;
        let cptr = &mut ctx as *mut MockVmmCtx as *mut c_void;
        unsafe {
            assert_eq!(
                gcl_rs_vmm_alloc_vram(&ops, cptr, &st, 2 << 20, 0, &mut va, &mut pa, &mut pages),
                GCL_VMM_RC_OK
            );
            assert!(va >= st.big_va_base);
            assert_eq!(pages, 512);
            assert_eq!(gcl_rs_vmm_query_free_bytes(&ops, cptr, &st), (4096 - 512) * 4096);
            // VMM reserve + alloc phys + map + unmap + free
            let mut vva = 0u64;
            let mut vpages = 0u32;
            let mut ppa = 0u64;
            let mut ppages = 0u32;
            assert_eq!(
                gcl_rs_vmm_reserve_va(&ops, cptr, &st, 4 << 20, &mut vva, &mut vpages),
                GCL_VMM_RC_OK
            );
            assert_eq!(vpages, 1024);
            assert_eq!(
                gcl_rs_vmm_alloc_phys(&ops, cptr, &st, 4 << 20, &mut ppa, &mut ppages),
                GCL_VMM_RC_OK
            );
            assert_eq!(gcl_rs_vmm_map(&ops, cptr, &st, vva, ppa, ppages), GCL_VMM_RC_OK);
            assert_eq!(last_win, 0xffff_ffff);
            gcl_rs_vmm_free_va(&ops, cptr, &st, vva, vpages);
            gcl_rs_vmm_free_phys(&ops, cptr, &st, ppa, ppages);
            gcl_rs_vmm_free_vram(&ops, cptr, &st, va, pa, pages);
            assert_eq!(gcl_rs_vmm_query_free_bytes(&ops, cptr, &st), 4096 * 4096);
            // Peer BAR1 map/unmap
            let mut pva = 0u64;
            let mut bpages = 0u32;
            assert_eq!(
                gcl_rs_vmm_map_peer_bar1(&ops, cptr, &st, 0x40_0000_0080, 8192, &mut pva, &mut bpages),
                GCL_VMM_RC_OK
            );
            assert_eq!(pva & 0xfff, 0x80);
            assert_eq!(bpages, 3);
            gcl_rs_vmm_unmap_big_vram(&ops, cptr, &st, pva & !0xfff, bpages, 0);
            gcl_rs_vmm_release_all_big_pts(&ops, cptr, &st);
            // Cleanup remaining DMA pages created during test
            for u in &mut user_pts {
                mock_free_dma(u);
            }
            for b in &mut big_pde0 {
                mock_free_dma(b);
            }
        }
        assert_eq!(ctx.locks, 0);
        assert!(ctx.tlb_inv_count >= 5);
        assert!(ctx.publish_count >= 5);
        let _ = ctx.free_count;
    }

    #[test]
    fn slm_aliased_plan_handles_normal_and_16m_gpucc() {
        let mut plan = GclRsSlmAliasedPlan::default();
        // Normal 1536 B/thread on RTX 3090 (GA102, 41 TPCs, 22 GiB free): unthrottled!
        unsafe {
            assert_eq!(
                gcl_rs_vmm_plan_slm_aliased(0x1720_00a1, 1536, 41, 22u64 << 30, &mut plan),
                1
            );
        }
        assert_eq!(plan.use_aliased, 0);
        assert_eq!(plan.max_sm_count, 0);

        // gpucc k_pp_build_template: 0x00fffda0 (~16 MiB/thread) on RTX 3090 (41 TPCs, 22 GiB free)
        let per_thr_16m = lmem_high_size(0x00ff_fda0);
        unsafe {
            assert_eq!(
                gcl_rs_vmm_plan_slm_aliased(0x1720_00a1, per_thr_16m, 41, 22u64 << 30, &mut plan),
                1
            );
        }
        assert_eq!(plan.use_aliased, 1);
        assert_eq!(plan.max_sm_count, 1);
        assert_eq!(plan.backing_bytes, 512u64 << 20); // 512 MiB physical VRAM instead of 1.92 TiB!
        assert_eq!(plan.backing_2m_slots, 256);
        assert_eq!(plan.pde2_start, GCL_ALIAS_LMEM_PDE2_START);
        assert_eq!(plan.pde2_count, 8); // 41 * ~48 GiB = 1.92 TiB -> 8 x 256 GiB = 2 TiB VA
        assert_eq!(plan.alias_va_base, 0x0400_0000_0000);
        assert_eq!(plan.total_va_bytes, 8u64 << 38);

        // 16 MiB/thread on Hopper GH100 (128 TPCs, 64 warps/SM): 128 * 64 GiB = 8 TiB -> 32 PDE2 entries
        unsafe {
            assert_eq!(
                gcl_rs_vmm_plan_slm_aliased(0x1800_00a1, per_thr_16m, 128, 72u64 << 30, &mut plan),
                1
            );
        }
        assert_eq!(plan.use_aliased, 1);
        assert_eq!(plan.max_sm_count, 1);
        assert_eq!(plan.backing_bytes, 512u64 << 20);
        assert_eq!(plan.pde2_count, 32);

        // 256 KiB/thread on RTX 3090 (30.75 GiB unthrottled > 8 GiB): backs full 1 SM (512 MiB)
        unsafe {
            assert_eq!(
                gcl_rs_vmm_plan_slm_aliased(0x1720_00a1, 256 * 1024, 41, 22u64 << 30, &mut plan),
                1
            );
        }
        assert_eq!(plan.use_aliased, 1);
        assert_eq!(plan.max_sm_count, 1);
        assert_eq!(plan.backing_bytes, 512u64 << 20);
        assert_eq!(plan.pde2_count, 1);
    }

    #[test]
    fn slm_aliased_ensure_16m_reuse_and_teardown_zero_double_free() {
        let ops = mock_ops();
        let mut ctx = MockVmmCtx::new();
        let mut user_pts = [GclRsDmaBuf::zeroed(); 32];
        let mut big_pde0 = [GclRsDmaBuf::zeroed(); 8];
        let mut big_pts = [ptr::null_mut::<GclRsDmaBuf>(); 8];
        let mut pde0_user = vec![0u64; 512];
        let mut pde1 = vec![0u64; 512];
        let mut pde2 = vec![0u64; 512];
        let mut vram_spans = [GclSpan {
            start_page: 0,
            count_pages: 0,
            used: 0,
        }; 32];
        // 2 GiB free VRAM starting at 2 MiB-aligned PA 0x2000_0000 (page 0x20000)
        let init_vram_pages = (2u64 << 30) / 4096;
        vram_spans[0] = GclSpan {
            start_page: 0x20000,
            count_pages: init_vram_pages,
            used: 1,
        };
        let mut big_va_spans = [GclSpan {
            start_page: 0,
            count_pages: 0,
            used: 0,
        }; 32];
        big_va_spans[0] = GclSpan {
            start_page: 0,
            count_pages: 8 * 256 * 512,
            used: 1,
        };
        let mut free_spans = [GclVaSpan {
            start: 0,
            count: 0,
            used: 0,
        }; 16];
        free_spans[0] = GclVaSpan {
            start: 17 * 512,
            count: 10 * 512,
            used: 1,
        };
        let mut total_mapped = 0u64;
        let mut last_win = 0u32;
        let mut tlb_dirty = 0u8;
        let mut data_dirty = 0u8;
        let st = GclRsVmmState {
            user_pts: user_pts.as_mut_ptr(),
            big_pde0: big_pde0.as_mut_ptr(),
            big_pts: big_pts.as_mut_ptr(),
            vram_spans: vram_spans.as_mut_ptr(),
            big_va_spans: big_va_spans.as_mut_ptr(),
            free_spans: free_spans.as_mut_ptr(),
            pde0_user: pde0_user.as_mut_ptr(),
            pde1: pde1.as_mut_ptr(),
            total_mapped_pages: &mut total_mapped,
            last_window: &mut last_win,
            tlb_dirty: &mut tlb_dirty,
            data_dirty: &mut data_dirty,
            staging_va: 0x80_4060_0000,
            bar1_mapped_base_pa: 0,
            bar1_mapped_bytes: 0,
            user_va_base: 0x80_4040_0000,
            big_va_base: 0x80_8000_0000,
            big_max_pages: 8 * 256 * 512,
            max_user_pts: 32,
            big_pde1_start: 4,
            big_pde1_count: 8,
            max_vram_spans: 32,
            max_va_spans: 32,
            user_pool_start_page: 17 * 512,
            max_user_pages: 32 * 512,
            hw_ready: 1,
            vram_ready: 1,
            bar1_window_active: 0,
            multi_gpu: 0,
        };
        let mut slm = GclRsSlmState {
            pde2: pde2.as_mut_ptr(),
            local_mem_va: 0,
            local_mem_phys: 0,
            local_mem_per_tpc: 0,
            local_mem_chunks: ptr::null_mut(),
            local_mem_pages: 0,
            local_mem_per_thread: 0,
            local_mem_chunk_count: 0,
            boot0: 0x1720_00a1,
            hw_tpcs: 41,
            alias_active: 0,
            need_sm_restore: 0,
            pde2_start: 0,
            pde2_count: 0,
            max_sm_count: 0,
            backing_2m_slots: 0,
            state_changed: 0,
            alias_pde1: GclRsDmaBuf::zeroed(),
            alias_pde0: GclRsDmaBuf::zeroed(),
        };
        let cptr = &mut ctx as *mut MockVmmCtx as *mut c_void;

        unsafe {
            // 1. Allocate 16 MiB/thread (0x00fffda0) aliased High-LMEM pool
            assert_eq!(gcl_rs_vmm_slm_ensure(&ops, cptr, &st, &mut slm, 0x00ff_fda0), GCL_VMM_RC_OK);
            assert_eq!(slm.alias_active, 1);
            assert_eq!(slm.max_sm_count, 1);
            assert_eq!(slm.local_mem_va, GCL_ALIAS_LMEM_VA_BASE);
            assert_eq!(slm.pde2_start, GCL_ALIAS_LMEM_PDE2_START);
            assert_eq!(slm.pde2_count, 8);
            assert_eq!(slm.backing_2m_slots, 256);
            assert_eq!(slm.state_changed, 1);
            // Only 512 MiB of physical VRAM consumed (not 1.92 TiB!)
            assert_eq!(
                gcl_rs_vmm_query_free_bytes(&ops, cptr, &st),
                (2u64 << 30) - (512u64 << 20)
            );
            // Verify PDE2[16..24] populated and PDE2[15], PDE2[24] untouched
            assert_eq!(pde2[15], 0);
            for k in 16..24 {
                assert_eq!(pde2[k], gcl_mmu_pde_sys(slm.alias_pde1.pa));
            }
            assert_eq!(pde2[24], 0);
            // Verify PDE1[0..512] all point to alias_pde0
            let p1_slice = core::slice::from_raw_parts(slm.alias_pde1.cpu as *const u64, 512);
            assert_eq!(p1_slice[0], gcl_mmu_pde_sys(slm.alias_pde0.pa));
            assert_eq!(p1_slice[511], gcl_mmu_pde_sys(slm.alias_pde0.pa));
            // Verify PDE0[0..256] map contiguous 2 MiB VRAM leaves
            let p0_slice = core::slice::from_raw_parts(slm.alias_pde0.cpu as *const u64, 512);
            assert_eq!(p0_slice[0], gcl_mmu_pte_vid(slm.local_mem_phys));
            assert_eq!(
                p0_slice[255 * 2],
                gcl_mmu_pte_vid(slm.local_mem_phys + 255 * GCL_HUGE_2M_BYTES)
            );
            assert_eq!(p0_slice[1], 0);

            // 2. Second 16 MiB launch reuses existing aliased pool without reallocating
            let tlb_before = ctx.tlb_inv_count;
            assert_eq!(gcl_rs_vmm_slm_ensure(&ops, cptr, &st, &mut slm, 0x00ff_fda0), GCL_VMM_RC_OK);
            assert_eq!(slm.state_changed, 0);
            assert_eq!(ctx.tlb_inv_count, tlb_before);

            // 3. Returning to 0-LMEM normal kernel tears down aliased pool & flags SM restore!
            assert_eq!(gcl_rs_vmm_slm_ensure(&ops, cptr, &st, &mut slm, 0), GCL_VMM_RC_OK);
            assert_eq!(slm.alias_active, 0);
            assert_eq!(slm.need_sm_restore, 1);
            assert_eq!(slm.max_sm_count, 0);
            assert_eq!(slm.local_mem_va, 0);
            assert_eq!(slm.state_changed, 1);
            for k in 16..24 {
                assert_eq!(pde2[k], 0);
            }
            // Exact 2 GiB VRAM restored with ZERO leak and ZERO double-free!
            assert_eq!(gcl_rs_vmm_query_free_bytes(&ops, cptr, &st), 2u64 << 30);

            // 4. Subsequent normal low-LMEM kernel allocates normal unthrottled pool
            assert_eq!(gcl_rs_vmm_slm_ensure(&ops, cptr, &st, &mut slm, 256), GCL_VMM_RC_OK);
            assert_eq!(slm.alias_active, 0);
            assert_eq!(slm.max_sm_count, 0);
            assert_eq!(slm.need_sm_restore, 0);
            assert!(slm.local_mem_va >= st.big_va_base);

            // 5. Cleanup
            gcl_rs_vmm_slm_free_backing(&ops, cptr, &st, &mut slm);
            assert_eq!(gcl_rs_vmm_query_free_bytes(&ops, cptr, &st), 2u64 << 30);
            for b in &mut big_pde0 {
                mock_free_dma(b);
            }
        }
        assert_eq!(ctx.locks, 0);
    }
}
