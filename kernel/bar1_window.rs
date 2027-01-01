// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `no_std` GSP-RM-safe sliding BAR1 VRAM window planner and page-table builder.
//!
//! Shared between the Linux kernel modules (`gcl_pci.ko`, `gcl_direct.ko`) and host tests.
//! Mirrors the verified GA10x/Ada/Hopper/Blackwell BAR1 P2P algorithm (commit `74380b5`):
//! - Reads GSP-RM's `BAR1_BLOCK` register (`0xb80f40`), validates the instance block via
//!   `gcl_bar1_rebind_check`, and locates the `bar1_pde` root at `inst_pa + 0x200`.
//! - Carves PD2 + PD1 + PD0[0..n_pd0] from the top of free VRAM and populates 2 MiB VRAM
//!   leaf PTEs via `gcl_mmu_pde_vid` and `gcl_mmu_bar1_pte_vid`.
//! - Slides the 256 MiB (or Resizable BAR) window on demand with 2 MiB alignment and
//!   architecture-exact HUBTLB invalidation (`gcl_bar1_is_ampere`, `gcl_bar1_inv_cmd`).

use crate::mmu_pte::{
    gcl_bar1_inv_cmd, gcl_bar1_is_ampere, gcl_bar1_rebind_check, gcl_mmu_bar1_pte_vid,
    gcl_mmu_pde_vid,
};

#[allow(dead_code)]
pub const GCL_BAR1_BLOCK_REG: u32 = 0x00b8_0f40;
#[allow(dead_code)]
pub const GCL_BAR1_BIND_STATUS_REG: u32 = 0x00b8_0f50;
pub const GCL_BAR1_PAGE_BYTES: u64 = 4096;
pub const GCL_BAR1_HUGE_PAGE_BYTES: u64 = 2 << 20;
pub const GCL_BAR1_HUGE_PAGE_MASK: u64 = GCL_BAR1_HUGE_PAGE_BYTES - 1;
pub const GCL_BAR1_PD0_SPAN_BYTES: u64 = 512 << 20;
pub const GCL_BAR1_MIN_WINDOW_BYTES: u64 = 4 << 20;
pub const GCL_BAR1_MAX_WINDOW_BYTES: u64 = 32 << 30;
pub const GCL_BAR1_MIN_VRAM_BYTES: u64 = 64 << 20;
pub const GCL_BAR1_GUARD_PAGES: u64 = 1024;
pub const GCL_BAR1_INV_CMD_ALL_NO_PDB: u32 = 0x8000_0003;

/// Result of `gcl_bar1_slide_base`.
pub const GCL_BAR1_SLIDE_INVALID: u32 = 0;
pub const GCL_BAR1_SLIDE_HIT: u32 = 1;
pub const GCL_BAR1_SLIDE_NEEDED: u32 = 2;

/// Planned VRAM page-directory and initial BAR1 window layout.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclBar1Plan {
    pub map_base: u64,
    pub map_bytes: u64,
    pub n_pd0: u64,
    pub total_pages: u64,
    pub pd2_pa: u64,
    pub pd1_pa: u64,
    pub pd0_pa: u64,
    pub new_free_limit: u64,
    pub new_span_pages: u64,
}

/// Architecture-specific BAR1 root rebind and HUBTLB invalidation parameters.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclBar1RebindSeq {
    pub inst_pa: u64,
    pub needs_ampere_rebind: u32,
    pub inv_cmd: u32,
    pub inv_pdb: u32,
    pub inv_upper: u32,
    pub write_pdb_regs: u32,
    pub _pad: u32,
}

/// Byte offset inside the contiguous PD0 page array for 2 MiB leaf `page_2m_index`.
/// Each 4 KiB PD0 page holds 256 dual-format 16-byte slots (covering 512 MiB).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_bar1_pd0_slot_offset(page_2m_index: u64) -> u64 {
    let pd0_page = page_2m_index >> 8;
    let slot = page_2m_index & 0xff;
    pd0_page
        .saturating_mul(GCL_BAR1_PAGE_BYTES)
        .saturating_add(slot << 4)
}

/// Plan the initial BAR1 sliding window and carve PD2/PD1/PD0 from the top of `span_pages`.
/// Returns 1 on success and writes `*out`, or 0 on invalid/insufficient VRAM or BAR1.
///
/// # Safety
/// `out` must be a valid aligned writable pointer to `GclBar1Plan`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_bar1_plan(
    bar1_len: u64,
    vram_bytes: u64,
    vram_free_base: u64,
    vram_free_limit: u64,
    span_start_page: u64,
    span_pages: u64,
    out: *mut GclBar1Plan,
) -> u32 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    if bar1_len < GCL_BAR1_MIN_WINDOW_BYTES || vram_bytes < GCL_BAR1_MIN_VRAM_BYTES {
        return 0;
    }
    let Some(map_base) = vram_free_base
        .checked_add(GCL_BAR1_HUGE_PAGE_MASK)
        .map(|v| v & !GCL_BAR1_HUGE_PAGE_MASK)
    else {
        return 0;
    };
    let Some(min_end) = map_base.checked_add(GCL_BAR1_MIN_WINDOW_BYTES) else {
        return 0;
    };
    if vram_free_limit <= min_end {
        return 0;
    }
    let avail = (vram_free_limit - min_end) & !GCL_BAR1_HUGE_PAGE_MASK;
    let mut map_bytes = bar1_len & !GCL_BAR1_HUGE_PAGE_MASK;
    if map_bytes > avail {
        map_bytes = avail;
    }
    if map_bytes > GCL_BAR1_MAX_WINDOW_BYTES {
        map_bytes = GCL_BAR1_MAX_WINDOW_BYTES;
    }
    if map_bytes < GCL_BAR1_MIN_WINDOW_BYTES {
        return 0;
    }
    let n_pd0 = match map_bytes.checked_add(GCL_BAR1_PD0_SPAN_BYTES - 1) {
        Some(v) => v / GCL_BAR1_PD0_SPAN_BYTES,
        None => return 0,
    };
    let Some(total_pages) = 2u64.checked_add(n_pd0) else {
        return 0;
    };
    let Some(min_span_pages) = total_pages.checked_add(GCL_BAR1_GUARD_PAGES) else {
        return 0;
    };
    if span_pages <= min_span_pages {
        return 0;
    }
    let new_span_pages = span_pages - total_pages;
    let Some(pd_page) = span_start_page.checked_add(new_span_pages) else {
        return 0;
    };
    let Some(pd2_pa) = pd_page.checked_mul(GCL_BAR1_PAGE_BYTES) else {
        return 0;
    };
    let Some(pd1_pa) = pd2_pa.checked_add(GCL_BAR1_PAGE_BYTES) else {
        return 0;
    };
    let Some(pd0_pa) = pd2_pa.checked_add(2 * GCL_BAR1_PAGE_BYTES) else {
        return 0;
    };
    let Some(tables_end) = pd2_pa.checked_add(total_pages.saturating_mul(GCL_BAR1_PAGE_BYTES))
    else {
        return 0;
    };
    if tables_end > vram_bytes || map_base.saturating_add(map_bytes) > pd2_pa {
        return 0;
    }
    unsafe {
        out.write(GclBar1Plan {
            map_base,
            map_bytes,
            n_pd0,
            total_pages,
            pd2_pa,
            pd1_pa,
            pd0_pa,
            new_free_limit: pd2_pa,
            new_span_pages,
        });
    }
    1
}

/// Decide whether `[target_pa, target_pa + length)` is covered by the current BAR1 window,
/// or compute the new 2 MiB-aligned sliding window base.
/// Returns `GCL_BAR1_SLIDE_INVALID` (0), `GCL_BAR1_SLIDE_HIT` (1), or `GCL_BAR1_SLIDE_NEEDED` (2).
///
/// # Safety
/// `out_new_base` must be a valid aligned writable pointer to `u64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_bar1_slide_base(
    cur_base: u64,
    map_bytes: u64,
    vram_free_limit: u64,
    target_pa: u64,
    length: u64,
    out_new_base: *mut u64,
) -> u32 {
    if out_new_base.is_null()
        || !out_new_base.is_aligned()
        || map_bytes < GCL_BAR1_MIN_WINDOW_BYTES
        || (map_bytes & GCL_BAR1_HUGE_PAGE_MASK) != 0
        || length == 0
        || length > map_bytes
    {
        return GCL_BAR1_SLIDE_INVALID;
    }
    if target_pa >= cur_base
        && cur_base
            .checked_add(map_bytes)
            .is_some_and(|cur_end| cur_end <= vram_free_limit)
    {
        if let Some(end_off) = (target_pa - cur_base).checked_add(length) {
            if end_off <= map_bytes {
                unsafe {
                    out_new_base.write(cur_base);
                }
                return GCL_BAR1_SLIDE_HIT;
            }
        }
    }
    let mut new_base = target_pa & !GCL_BAR1_HUGE_PAGE_MASK;
    let Some(new_end) = new_base.checked_add(map_bytes) else {
        return GCL_BAR1_SLIDE_INVALID;
    };
    if new_end > vram_free_limit {
        if vram_free_limit < map_bytes {
            return GCL_BAR1_SLIDE_INVALID;
        }
        new_base = (vram_free_limit - map_bytes) & !GCL_BAR1_HUGE_PAGE_MASK;
    }
    if target_pa < new_base {
        return GCL_BAR1_SLIDE_INVALID;
    }
    let Some(end_off) = (target_pa - new_base).checked_add(length) else {
        return GCL_BAR1_SLIDE_INVALID;
    };
    if end_off > map_bytes {
        return GCL_BAR1_SLIDE_INVALID;
    }
    unsafe {
        out_new_base.write(new_base);
    }
    GCL_BAR1_SLIDE_NEEDED
}

/// Validate `BAR1_BLOCK` (`0xb80f40`) and compute the architecture-specific rebind and
/// `VF_MMU_INVALIDATE` register sequence for updating `root_pa`.
/// Returns 1 on success, 0 if `block_reg` or `root_pa` is invalid.
///
/// # Safety
/// `out` must be a valid aligned writable pointer to `GclBar1RebindSeq`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_bar1_rebind_seq(
    boot0: u32,
    block_reg: u32,
    fb_len: u64,
    root_pa: u64,
    out: *mut GclBar1RebindSeq,
) -> u32 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let inst_pa = gcl_bar1_rebind_check(block_reg, fb_len);
    if inst_pa == 0 || root_pa == 0 {
        return 0;
    }
    match root_pa.checked_add(0x20) {
        Some(end) if end <= fb_len => {}
        _ => return 0,
    }
    let inv_cmd = gcl_bar1_inv_cmd(boot0);
    let write_pdb_regs = if inv_cmd != GCL_BAR1_INV_CMD_ALL_NO_PDB {
        1
    } else {
        0
    };
    let inv_pdb = (((root_pa >> 12) & 0x0fff_ffff) << 4) as u32;
    let inv_upper = ((root_pa >> 40) & 0x000f_ffff) as u32;
    unsafe {
        out.write(GclBar1RebindSeq {
            inst_pa,
            needs_ampere_rebind: gcl_bar1_is_ampere(boot0),
            inv_cmd,
            inv_pdb,
            inv_upper,
            write_pdb_regs,
            _pad: 0,
        });
    }
    1
}

/// Build the PD2, PD1, and PD0 tables in caller-provided buffers for a planned BAR1 window.
/// `pd2_out` must hold 512 `u64`s (4 KiB), `pd1_out` 512 `u64`s (4 KiB), and `pd0_out` at
/// least `plan.n_pd0 * 512` `u64`s. Returns 1 on success, 0 on invalid arguments.
///
/// # Safety
/// All output pointers must be non-null, aligned, non-overlapping, and large enough for
/// the requested page directory counts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_bar1_build_tables(
    plan: *const GclBar1Plan,
    pd2_out: *mut u64,
    pd1_out: *mut u64,
    pd0_out: *mut u64,
    pd0_cap_u64: usize,
) -> u32 {
    if plan.is_null()
        || !plan.is_aligned()
        || pd2_out.is_null()
        || !pd2_out.is_aligned()
        || pd1_out.is_null()
        || !pd1_out.is_aligned()
        || pd0_out.is_null()
        || !pd0_out.is_aligned()
    {
        return 0;
    }
    let p = unsafe { *plan };
    if p.n_pd0 == 0
        || p.n_pd0 > 512
        || p.map_bytes < GCL_BAR1_MIN_WINDOW_BYTES
        || (p.map_bytes & GCL_BAR1_HUGE_PAGE_MASK) != 0
    {
        return 0;
    }
    let need_pd0_u64 = match (p.n_pd0 as usize).checked_mul(512) {
        Some(v) if v <= pd0_cap_u64 => v,
        _ => return 0,
    };
    let n_2m = p.map_bytes >> 21;
    if n_2m > p.n_pd0.saturating_mul(256) {
        return 0;
    }

    let mut idx = 0usize;
    while idx < 512 {
        unsafe {
            pd2_out.add(idx).write(0);
            pd1_out.add(idx).write(0);
        }
        idx += 1;
    }
    idx = 0;
    while idx < need_pd0_u64 {
        unsafe {
            pd0_out.add(idx).write(0);
        }
        idx += 1;
    }

    let mut i = 0u64;
    while i < n_2m {
        let pte = gcl_mmu_bar1_pte_vid(p.map_base.saturating_add(i << 21));
        let u64_index = (gcl_bar1_pd0_slot_offset(i) >> 3) as usize;
        if u64_index >= need_pd0_u64 {
            return 0;
        }
        unsafe {
            pd0_out.add(u64_index).write(pte);
        }
        i += 1;
    }
    i = 0;
    while i < p.n_pd0 {
        let pde = gcl_mmu_pde_vid(
            p.pd0_pa
                .saturating_add(i.saturating_mul(GCL_BAR1_PAGE_BYTES)),
        );
        unsafe {
            pd1_out.add(i as usize).write(pde);
        }
        i += 1;
    }
    unsafe {
        pd2_out.write(gcl_mmu_pde_vid(p.pd1_pa));
    }
    1
}

/// Plan the minimal dirty 2 MiB slot range for sliding a BAR1 window from `old_base_2m`
/// to `new_base_2m` across `slot_count` 2 MiB PD0 slots (scales across 256 MiB..480 GiB ReBAR/VRAM).
///
/// - Both `old_base_2m` and `new_base_2m` are rounded down to 2 MiB boundaries.
/// - Returns `0` (`*out_dirty_start = 0`, `*out_dirty_count = 0`) if `slot_count == 0`
///   or if `force_all == 0` and the 2 MiB-aligned bases match (zero PRAMIN writes,
///   zero MMIO flush, zero TLB invalidation).
/// - Returns `1` (`*out_dirty_start = 0`, `*out_dirty_count = slot_count`) when
///   `force_all != 0` or the 2 MiB-aligned bases differ.
/// - Returns `0` without dereferencing if either output pointer is null or unaligned.
///
/// # Safety
/// `out_dirty_start` and `out_dirty_count` must be valid, aligned, writable pointers to `u32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_bar1_diff_slide_range(
    old_base_2m: u64,
    new_base_2m: u64,
    slot_count: u32,
    force_all: u32,
    out_dirty_start: *mut u32,
    out_dirty_count: *mut u32,
) -> u32 {
    if out_dirty_start.is_null()
        || !out_dirty_start.is_aligned()
        || out_dirty_count.is_null()
        || !out_dirty_count.is_aligned()
    {
        return 0;
    }
    if slot_count == 0 {
        unsafe {
            out_dirty_start.write(0);
            out_dirty_count.write(0);
        }
        return 0;
    }
    let old_aligned = old_base_2m & !GCL_BAR1_HUGE_PAGE_MASK;
    let new_aligned = new_base_2m & !GCL_BAR1_HUGE_PAGE_MASK;
    if force_all == 0 && old_aligned == new_aligned {
        unsafe {
            out_dirty_start.write(0);
            out_dirty_count.write(0);
        }
        return 0;
    }
    unsafe {
        out_dirty_start.write(0);
        out_dirty_count.write(slot_count);
    }
    1
}

/// Per-slot differential check for a 2 MiB BAR1 PD0 leaf entry.
///
/// Returns `1` if the slot must be written (`force_all != 0` or the 2 MiB-aligned
/// physical addresses differ), or `0` if the cached slot already maps `new_slot_pa`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_bar1_slot_needs_write(
    cached_slot_pa: u64,
    new_slot_pa: u64,
    force_all: u32,
) -> u32 {
    if force_all != 0 {
        return 1;
    }
    let cached_aligned = cached_slot_pa & !GCL_BAR1_HUGE_PAGE_MASK;
    let new_aligned = new_slot_pa & !GCL_BAR1_HUGE_PAGE_MASK;
    if cached_aligned != new_aligned {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_rtx3090_256m_bar1_and_build_tables() {
        let vram = 24u64 << 30;
        let bar1 = 256u64 << 20;
        let free_base = 512u64 << 20;
        let free_limit = 23u64 << 30;
        let span_start_page = free_base / GCL_BAR1_PAGE_BYTES;
        let span_pages = (free_limit - free_base) / GCL_BAR1_PAGE_BYTES;

        let mut plan = GclBar1Plan::default();
        let ok = unsafe {
            gcl_bar1_plan(
                bar1,
                vram,
                free_base,
                free_limit,
                span_start_page,
                span_pages,
                &mut plan,
            )
        };
        assert_eq!(ok, 1);
        assert_eq!(plan.map_base, free_base);
        assert_eq!(plan.map_bytes, bar1);
        assert_eq!(plan.n_pd0, 1);
        assert_eq!(plan.total_pages, 3);
        assert_eq!(plan.new_free_limit, free_limit - 3 * GCL_BAR1_PAGE_BYTES);
        assert_eq!(plan.pd2_pa, plan.new_free_limit);
        assert_eq!(plan.pd1_pa, plan.pd2_pa + GCL_BAR1_PAGE_BYTES);
        assert_eq!(plan.pd0_pa, plan.pd2_pa + 2 * GCL_BAR1_PAGE_BYTES);

        let mut pd2 = [0u64; 512];
        let mut pd1 = [0u64; 512];
        let mut pd0 = [0u64; 512];
        let built = unsafe {
            gcl_bar1_build_tables(
                &plan,
                pd2.as_mut_ptr(),
                pd1.as_mut_ptr(),
                pd0.as_mut_ptr(),
                pd0.len(),
            )
        };
        assert_eq!(built, 1);
        assert_eq!(pd2[0], gcl_mmu_pde_vid(plan.pd1_pa));
        assert_eq!(pd2[1], 0);
        assert_eq!(pd1[0], gcl_mmu_pde_vid(plan.pd0_pa));
        assert_eq!(pd1[1], 0);
        for i in 0u64..128 {
            let slot = (i * 2) as usize;
            assert_eq!(pd0[slot], gcl_mmu_bar1_pte_vid(free_base + (i << 21)));
            assert_eq!(pd0[slot + 1], 0);
        }
        assert_eq!(pd0[256], 0);
    }

    #[test]
    fn slide_window_hit_miss_clamp_and_reject() {
        let cur = 512u64 << 20;
        let map_bytes = 256u64 << 20;
        let limit = 23u64 << 30;
        let mut next = 0u64;

        assert_eq!(
            unsafe {
                gcl_bar1_slide_base(cur, map_bytes, limit, cur + (16 << 20), 4 << 20, &mut next)
            },
            GCL_BAR1_SLIDE_HIT
        );
        assert_eq!(next, cur);

        let target = (4u64 << 30) + 0x3_4000;
        assert_eq!(
            unsafe { gcl_bar1_slide_base(cur, map_bytes, limit, target, 16 << 20, &mut next) },
            GCL_BAR1_SLIDE_NEEDED
        );
        assert_eq!(next, 4u64 << 30);

        let near_top = limit - (16 << 20);
        assert_eq!(
            unsafe { gcl_bar1_slide_base(cur, map_bytes, limit, near_top, 16 << 20, &mut next) },
            GCL_BAR1_SLIDE_NEEDED
        );
        assert_eq!(next, (limit - map_bytes) & !GCL_BAR1_HUGE_PAGE_MASK);

        assert_eq!(
            unsafe { gcl_bar1_slide_base(cur, map_bytes, limit, cur, 0, &mut next) },
            GCL_BAR1_SLIDE_INVALID
        );
        assert_eq!(
            unsafe {
                gcl_bar1_slide_base(cur, map_bytes, limit, cur, map_bytes + 4096, &mut next)
            },
            GCL_BAR1_SLIDE_INVALID
        );
    }

    #[test]
    fn rebind_sequence_matches_ga102_and_ga100() {
        let vram = 24u64 << 30;
        let blk_reg = 0x8000_0000u32 | 0x005f_f000u32;
        let root_pa = 0x0000_0005_ffe0_1000u64;
        let mut seq = GclBar1RebindSeq::default();

        assert_eq!(
            unsafe { gcl_bar1_rebind_seq(0x1720_00a1, blk_reg, vram, root_pa, &mut seq) },
            1
        );
        assert_eq!(seq.inst_pa, 0x05ff_0000_00u64);
        assert_eq!(seq.needs_ampere_rebind, 1);
        assert_eq!(seq.inv_cmd, 0x8001_0005);
        assert_eq!(seq.write_pdb_regs, 1);
        assert_eq!(seq.inv_pdb, (((root_pa >> 12) & 0x0fff_ffff) << 4) as u32);
        assert_eq!(seq.inv_upper, ((root_pa >> 40) & 0x000f_ffff) as u32);

        assert_eq!(
            unsafe { gcl_bar1_rebind_seq(0x1700_00a1, blk_reg, vram, root_pa, &mut seq) },
            1
        );
        assert_eq!(seq.needs_ampere_rebind, 0);
        assert_eq!(seq.inv_cmd, 0x8000_0003);
        assert_eq!(seq.write_pdb_regs, 0);

        assert_eq!(
            unsafe {
                gcl_bar1_rebind_seq(0x1720_00a1, blk_reg & !0x8000_0000, vram, root_pa, &mut seq)
            },
            0
        );
    }

    #[test]
    fn pd0_slot_offset_crosses_512m_boundary() {
        assert_eq!(gcl_bar1_pd0_slot_offset(0), 0);
        assert_eq!(gcl_bar1_pd0_slot_offset(1), 16);
        assert_eq!(gcl_bar1_pd0_slot_offset(255), 255 * 16);
        assert_eq!(gcl_bar1_pd0_slot_offset(256), 4096);
        assert_eq!(gcl_bar1_pd0_slot_offset(257), 4096 + 16);
    }

    #[test]
    fn diff_slide_same_base_is_noop() {
        let base = 512u64 << 20;
        let mut start = 99u32;
        let mut count = 99u32;
        assert_eq!(
            unsafe { gcl_rs_bar1_diff_slide_range(base, base, 128, 0, &mut start, &mut count) },
            0
        );
        assert_eq!(start, 0);
        assert_eq!(count, 0);
        assert_eq!(gcl_rs_bar1_slot_needs_write(base, base, 0), 0);

        // Zero slot_count is always a no-op even with force_all=1 and differing bases.
        start = 7;
        count = 7;
        assert_eq!(
            unsafe {
                gcl_rs_bar1_diff_slide_range(base, base + (2 << 20), 0, 1, &mut start, &mut count)
            },
            0
        );
        assert_eq!(start, 0);
        assert_eq!(count, 0);
    }

    #[test]
    fn diff_slide_256m_16g_480g_rebar_scales() {
        let mut start = 0u32;
        let mut count = 0u32;

        // 256 MiB BAR1 (128 x 2 MiB slots)
        assert_eq!(
            unsafe {
                gcl_rs_bar1_diff_slide_range(
                    512u64 << 20,
                    4u64 << 30,
                    128,
                    0,
                    &mut start,
                    &mut count,
                )
            },
            1
        );
        assert_eq!(start, 0);
        assert_eq!(count, 128);

        // 16 GiB ReBAR (8,192 x 2 MiB slots)
        let slots_16g = ((16u64 << 30) >> 21) as u32;
        assert_eq!(slots_16g, 8192);
        assert_eq!(
            unsafe {
                gcl_rs_bar1_diff_slide_range(
                    0,
                    16u64 << 30,
                    slots_16g,
                    0,
                    &mut start,
                    &mut count,
                )
            },
            1
        );
        assert_eq!(start, 0);
        assert_eq!(count, slots_16g);

        // 480 GiB ReBAR/VRAM (245,760 x 2 MiB slots)
        let base_480g = 480u64 << 30;
        let slots_480g = (base_480g >> 21) as u32;
        assert_eq!(slots_480g, 245_760);
        assert_eq!(
            unsafe {
                gcl_rs_bar1_diff_slide_range(
                    0,
                    base_480g,
                    slots_480g,
                    0,
                    &mut start,
                    &mut count,
                )
            },
            1
        );
        assert_eq!(start, 0);
        assert_eq!(count, slots_480g);

        // Same 480 GiB base is a no-op.
        assert_eq!(
            unsafe {
                gcl_rs_bar1_diff_slide_range(
                    base_480g,
                    base_480g,
                    slots_480g,
                    0,
                    &mut start,
                    &mut count,
                )
            },
            0
        );
        assert_eq!(start, 0);
        assert_eq!(count, 0);

        // Per-slot check at 480 GiB scale.
        let slot_pa = base_480g + (100u64 << 21);
        assert_eq!(gcl_rs_bar1_slot_needs_write(slot_pa, slot_pa, 0), 0);
        assert_eq!(
            gcl_rs_bar1_slot_needs_write(slot_pa, slot_pa + GCL_BAR1_HUGE_PAGE_BYTES, 0),
            1
        );
    }

    #[test]
    fn diff_slide_force_all_overrides_same_base() {
        let base = 2u64 << 30;
        let mut start = 123u32;
        let mut count = 456u32;
        assert_eq!(
            unsafe { gcl_rs_bar1_diff_slide_range(base, base, 512, 1, &mut start, &mut count) },
            1
        );
        assert_eq!(start, 0);
        assert_eq!(count, 512);
        assert_eq!(gcl_rs_bar1_slot_needs_write(base, base, 1), 1);
    }

    #[test]
    fn diff_slide_unaligned_rounding() {
        let base = 512u64 << 20;
        let mut start = 1u32;
        let mut count = 1u32;

        // Different sub-2MiB offsets within the same 2 MiB frame round to the same base.
        assert_eq!(
            unsafe {
                gcl_rs_bar1_diff_slide_range(
                    base + 0x1234,
                    base + 0x1f_fff0,
                    128,
                    0,
                    &mut start,
                    &mut count,
                )
            },
            0
        );
        assert_eq!(start, 0);
        assert_eq!(count, 0);
        assert_eq!(
            gcl_rs_bar1_slot_needs_write(base + 0x1234, base + 0x1f_fff0, 0),
            0
        );

        // Crossing a 2 MiB boundary triggers a full differential update.
        assert_eq!(
            unsafe {
                gcl_rs_bar1_diff_slide_range(
                    base + 0x1f_ffff,
                    base + 0x20_0000,
                    128,
                    0,
                    &mut start,
                    &mut count,
                )
            },
            1
        );
        assert_eq!(start, 0);
        assert_eq!(count, 128);
        assert_eq!(
            gcl_rs_bar1_slot_needs_write(base + 0x1f_ffff, base + 0x20_0000, 0),
            1
        );
    }

    #[test]
    fn diff_slide_ffi_null_and_unaligned_safety() {
        let mut start = 0u32;
        let mut count = 0u32;
        assert_eq!(
            unsafe {
                gcl_rs_bar1_diff_slide_range(
                    0,
                    2 << 20,
                    128,
                    1,
                    core::ptr::null_mut(),
                    &mut count,
                )
            },
            0
        );
        assert_eq!(
            unsafe {
                gcl_rs_bar1_diff_slide_range(
                    0,
                    2 << 20,
                    128,
                    1,
                    &mut start,
                    core::ptr::null_mut(),
                )
            },
            0
        );
        assert_eq!(
            unsafe {
                gcl_rs_bar1_diff_slide_range(
                    0,
                    2 << 20,
                    128,
                    1,
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                )
            },
            0
        );

        let mut raw = [0u8; 16];
        let unaligned_ptr = unsafe { raw.as_mut_ptr().add(1) as *mut u32 };
        assert_eq!(
            unsafe {
                gcl_rs_bar1_diff_slide_range(0, 2 << 20, 128, 1, unaligned_ptr, &mut count)
            },
            0
        );
        assert_eq!(
            unsafe {
                gcl_rs_bar1_diff_slide_range(0, 2 << 20, 128, 1, &mut start, unaligned_ptr)
            },
            0
        );
    }
}
