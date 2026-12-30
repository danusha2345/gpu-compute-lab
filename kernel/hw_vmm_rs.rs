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
    gcl_rs_ce_mmu_fill_big_range, gcl_rs_ce_mmu_fill_user_pts,
};
use crate::mmu_pte::{gcl_mmu_fill_split_pt, gcl_mmu_pde_sys};
use crate::span_alloc::{
    GclSpan, GclVaSpan, gcl_rs_span_alloc, gcl_rs_span_alloc_top, gcl_rs_span_return_coalesced,
    gcl_rs_span_total_free_pages, gcl_rs_va_span_alloc, gcl_rs_va_span_return_coalesced,
    gcl_rs_vram_alloc_plan,
};

pub const GCL_VMM_PG: u64 = 4096;
pub const GCL_VMM_RC_OK: i32 = 0;
pub const GCL_VMM_RC_NOMEM: i32 = -12;
pub const GCL_VMM_RC_NODEV: i32 = -19;
pub const GCL_VMM_RC_INVAL: i32 = -22;

const TAG_BIG_PT_ARR: u32 = u32::from_le_bytes(*b"BgPt");
const TAG_FREE_PT_BUF: u32 = u32::from_le_bytes(*b"GtPf");
const BIG_PT_ENTRIES: u64 = 256;
const BIG_PAGES_PER_PT: u64 = 512;
const FREE_PT_BATCH: usize = 32;
const MAX_PEER_BAR1_BYTES: u64 = 32u64 << 30;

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
}
