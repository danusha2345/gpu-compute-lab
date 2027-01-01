// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `no_std` universal VASpace & VRAM/Arena partition planner
//! (Turing..Blackwell, 4..480 GiB VRAM, 1..8+ GPUs).
//!
//! Computes physical VRAM arena bounds (`CodeArena`, `CbConst`, `GraphArena`)
//! with automatic shrink against `WPR2`/`First` headroom, plus multi-GPU
//! dynamic big-VA and small-VA partition slicing.

use core::mem::{align_of, offset_of, size_of};

use crate::mmu_pte::{gcl_hw_code_arena_chunks, gcl_hw_graph_arena_chunks};

pub const GCL_VASPACE_PAGE_BYTES: u64 = 4096;
pub const GCL_VASPACE_ALIGN_2M: u64 = 2 << 20;
pub const GCL_VASPACE_VRAM_MIN_BASE: u64 = 256 << 20;
pub const GCL_VASPACE_GR_GUARD_BYTES: u64 = 64 << 20;
pub const GCL_VASPACE_WPR_GUARD_BYTES: u64 = 64 << 20;
pub const GCL_VASPACE_MIN_HEADROOM: u64 = 16 << 20;
pub const GCL_VASPACE_CB_CONST_BYTES: u64 = 2 << 20;
pub const GCL_VASPACE_PAGES_PER_PT: u64 = 512;
pub const GCL_VASPACE_PTS_PER_PDE1: u64 = 256;
pub const GCL_VASPACE_MAX_PARTITIONS: u32 = 16;

/// Input parameters for planning one GPU's VRAM arenas and dynamic VA partitions.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclVaspaceLayoutInput {
    pub vram_bytes: u64,
    pub wpr2_first: u64,
    pub gr_pa: u64,
    pub gr_bytes: u64,
    pub va_ordinal: u32,
    pub va_partitions: u32,
    pub max_code_chunks: u32,
    pub max_user_pts: u32,
    pub user_pool_start_page: u32,
    pub big_pde1_count: u32,
    pub has_arena_backing: u32,
    pub _pad: u32,
}

const _: () = {
    assert!(size_of::<GclVaspaceLayoutInput>() == 64);
    assert!(align_of::<GclVaspaceLayoutInput>() == 8);
    assert!(offset_of!(GclVaspaceLayoutInput, vram_bytes) == 0);
    assert!(offset_of!(GclVaspaceLayoutInput, wpr2_first) == 8);
    assert!(offset_of!(GclVaspaceLayoutInput, gr_pa) == 16);
    assert!(offset_of!(GclVaspaceLayoutInput, gr_bytes) == 24);
    assert!(offset_of!(GclVaspaceLayoutInput, va_ordinal) == 32);
    assert!(offset_of!(GclVaspaceLayoutInput, va_partitions) == 36);
    assert!(offset_of!(GclVaspaceLayoutInput, has_arena_backing) == 56);
};

/// Planned VRAM arena addresses, physical VRAM free span, and dynamic VA slices.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclVaspaceLayoutPlan {
    pub code_arena_vid_pa: u64,
    pub cb_const_vid_pa: u64,
    pub graph_arena_vid_pa: u64,
    pub vram_free_base: u64,
    pub vram_free_limit: u64,
    pub vram_start_page: u64,
    pub vram_count_pages: u64,
    pub big_va_start_page: u64,
    pub big_va_count_pages: u64,
    pub code_arena_max_chunks: u32,
    pub graph_arena_chunks: u32,
    pub graph_arena_bytes: u32,
    pub small_va_start_page: u32,
    pub small_va_count_pages: u32,
    pub arenas_ready: u32,
    pub vram_ready: u32,
    pub va_slot: u32,
}

const _: () = {
    assert!(size_of::<GclVaspaceLayoutPlan>() == 104);
    assert!(align_of::<GclVaspaceLayoutPlan>() == 8);
    assert!(offset_of!(GclVaspaceLayoutPlan, code_arena_vid_pa) == 0);
    assert!(offset_of!(GclVaspaceLayoutPlan, vram_free_base) == 24);
    assert!(offset_of!(GclVaspaceLayoutPlan, big_va_start_page) == 56);
    assert!(offset_of!(GclVaspaceLayoutPlan, code_arena_max_chunks) == 72);
    assert!(offset_of!(GclVaspaceLayoutPlan, va_slot) == 100);
};

/// Plans VRAM arena layout (`CodeArena`, `CbConst`, `GraphArena` + shrink loop)
/// and multi-GPU VA partition slices (`big_va` and `small_va`).
pub fn plan_vaspace_layout(input: &GclVaspaceLayoutInput) -> Option<GclVaspaceLayoutPlan> {
    if input.va_partitions == 0 || input.va_partitions > GCL_VASPACE_MAX_PARTITIONS {
        return None;
    }
    let first_pt = input.user_pool_start_page / (GCL_VASPACE_PAGES_PER_PT as u32);
    if input.max_user_pts < first_pt {
        return None;
    }

    let raw_code_chunks = gcl_hw_code_arena_chunks(input.vram_bytes);
    let c_chunks = if input.max_code_chunks > 0 && raw_code_chunks > input.max_code_chunks {
        input.max_code_chunks
    } else {
        raw_code_chunks
    };

    let mut out = GclVaspaceLayoutPlan {
        code_arena_max_chunks: c_chunks,
        ..GclVaspaceLayoutPlan::default()
    };

    if input.wpr2_first > GCL_VASPACE_VRAM_MIN_BASE {
        let mut base = GCL_VASPACE_VRAM_MIN_BASE;
        let gr_end = input
            .gr_pa
            .saturating_add(input.gr_bytes)
            .saturating_add(GCL_VASPACE_GR_GUARD_BYTES)
            .saturating_add(GCL_VASPACE_ALIGN_2M - 1)
            & !(GCL_VASPACE_ALIGN_2M - 1);
        let limit_aligned = input.wpr2_first & !(GCL_VASPACE_ALIGN_2M - 1);
        let limit = limit_aligned.saturating_sub(GCL_VASPACE_WPR_GUARD_BYTES);
        if gr_end > base && gr_end < limit {
            base = gr_end;
        }

        let arena_bytes = (c_chunks as u64).saturating_mul(GCL_VASPACE_ALIGN_2M);
        let mut g_chunks = gcl_hw_graph_arena_chunks(input.vram_bytes);
        let mut graph_bytes = (g_chunks as u64).saturating_mul(GCL_VASPACE_ALIGN_2M);

        while g_chunks > 0
            && limit
                <= base
                    .saturating_add(arena_bytes)
                    .saturating_add(GCL_VASPACE_CB_CONST_BYTES)
                    .saturating_add(graph_bytes)
                    .saturating_add(GCL_VASPACE_MIN_HEADROOM)
        {
            g_chunks = if g_chunks > 32 { g_chunks - 32 } else { 0 };
            graph_bytes = (g_chunks as u64).saturating_mul(GCL_VASPACE_ALIGN_2M);
        }

        let required_with_arenas = base
            .saturating_add(arena_bytes)
            .saturating_add(GCL_VASPACE_CB_CONST_BYTES)
            .saturating_add(graph_bytes)
            .saturating_add(GCL_VASPACE_MIN_HEADROOM);

        if g_chunks > 0 && input.has_arena_backing != 0 && limit > required_with_arenas {
            out.code_arena_vid_pa = base;
            base = base.saturating_add(arena_bytes);
            out.cb_const_vid_pa = base;
            base = base.saturating_add(GCL_VASPACE_CB_CONST_BYTES);
            out.graph_arena_vid_pa = base;
            out.graph_arena_chunks = g_chunks;
            out.graph_arena_bytes = g_chunks.saturating_mul(GCL_VASPACE_ALIGN_2M as u32);
            base = base.saturating_add(graph_bytes);
            out.arenas_ready = 1;
        }

        if limit > base.saturating_add(GCL_VASPACE_MIN_HEADROOM) {
            out.vram_free_base = base;
            out.vram_free_limit = limit;
            out.vram_start_page = base / GCL_VASPACE_PAGE_BYTES;
            out.vram_count_pages = (limit - base) / GCL_VASPACE_PAGE_BYTES;
            out.vram_ready = 1;
        }
    }

    // Multi-GPU VA partition slicing (whole PDE1 for big VA, whole PT for small VA).
    let parts = input.va_partitions as u64;
    let slot = (input.va_ordinal as u64) % parts;
    let first_pt_u64 = first_pt as u64;
    let pts = (input.max_user_pts as u64).saturating_sub(first_pt_u64);
    let lo_pt = first_pt_u64.saturating_add(pts.saturating_mul(slot) / parts);
    let hi_pt = first_pt_u64.saturating_add(pts.saturating_mul(slot.saturating_add(1)) / parts);

    let big_cnt = input.big_pde1_count as u64;
    let lo_big = big_cnt.saturating_mul(slot) / parts;
    let hi_big = big_cnt.saturating_mul(slot.saturating_add(1)) / parts;
    let pages_per_pde1 = GCL_VASPACE_PTS_PER_PDE1 * GCL_VASPACE_PAGES_PER_PT;

    let small_start = lo_pt.checked_mul(GCL_VASPACE_PAGES_PER_PT)?;
    let small_count = hi_pt
        .saturating_sub(lo_pt)
        .checked_mul(GCL_VASPACE_PAGES_PER_PT)?;
    out.va_slot = slot as u32;
    out.big_va_start_page = lo_big.saturating_mul(pages_per_pde1);
    out.big_va_count_pages = hi_big.saturating_sub(lo_big).saturating_mul(pages_per_pde1);
    out.small_va_start_page = u32::try_from(small_start).ok()?;
    out.small_va_count_pages = u32::try_from(small_count).ok()?;

    Some(out)
}

/// FFI entry point called by `GclInstallUserVaspace` in `gcl_hw.c`.
/// Returns 1 on success and writes `*out`, or 0 on invalid inputs/pointers.
///
/// # Safety
/// `input` and `out` must be valid, aligned, non-overlapping pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_plan_vaspace_layout(
    input: *const GclVaspaceLayoutInput,
    out: *mut GclVaspaceLayoutPlan,
) -> u32 {
    if input.is_null() || out.is_null() || !input.is_aligned() || !out.is_aligned() {
        return 0;
    }
    let inp = unsafe { &*input };
    match plan_vaspace_layout(inp) {
        Some(plan) => {
            unsafe {
                out.write(plan);
            }
            1
        }
        None => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1u64 << 30;
    const MIB: u64 = 1u64 << 20;

    fn default_input(vram_gib: u64, va_ordinal: u32, va_partitions: u32) -> GclVaspaceLayoutInput {
        let vram_bytes = vram_gib * GIB;
        // Realistic WPR2 top: ~512 MiB below top of VRAM.
        let wpr2_first = vram_bytes - 512 * MIB;
        GclVaspaceLayoutInput {
            vram_bytes,
            wpr2_first,
            gr_pa: 64 * MIB,
            gr_bytes: 4 * MIB,
            va_ordinal,
            va_partitions,
            max_code_chunks: 64,
            max_user_pts: 254,
            user_pool_start_page: 17 * 512,
            big_pde1_count: 504,
            has_arena_backing: 1,
            _pad: 0,
        }
    }

    #[test]
    fn universal_vram_tiers_4gib_to_480gib() {
        let cases = [
            // (vram_gib, expected_code_chunks, expected_graph_chunks)
            (4u64, 32u32, 24u32),
            (8u64, 32u32, 32u32),
            (24u64, 64u32, 64u32),
            (80u64, 64u32, 64u32),
            (160u64, 64u32, 64u32),
            (480u64, 64u32, 64u32),
        ];
        for (gib, exp_code, exp_graph) in cases {
            let inp = default_input(gib, 0, 1);
            let plan = plan_vaspace_layout(&inp).expect("valid layout");
            assert_eq!(plan.arenas_ready, 1, "{gib} GiB arenas_ready");
            assert_eq!(plan.vram_ready, 1, "{gib} GiB vram_ready");
            assert_eq!(plan.code_arena_max_chunks, exp_code, "{gib} GiB code chunks");
            assert_eq!(plan.graph_arena_chunks, exp_graph, "{gib} GiB graph chunks");
            assert_eq!(
                plan.graph_arena_bytes,
                exp_graph * (2 * MIB as u32),
                "{gib} GiB graph bytes"
            );
            // Verify contiguous non-overlapping arena placement:
            // [256 MiB] -> CodeArena -> CbConst (2 MiB) -> GraphArena -> VramFreeBase .. VramFreeLimit
            assert_eq!(plan.code_arena_vid_pa, 256 * MIB);
            assert_eq!(
                plan.cb_const_vid_pa,
                plan.code_arena_vid_pa + (exp_code as u64) * 2 * MIB
            );
            assert_eq!(plan.graph_arena_vid_pa, plan.cb_const_vid_pa + 2 * MIB);
            assert_eq!(
                plan.vram_free_base,
                plan.graph_arena_vid_pa + (exp_graph as u64) * 2 * MIB
            );
            assert_eq!(plan.vram_free_limit, (gib * GIB - 512 * MIB) - 64 * MIB);
            assert_eq!(plan.vram_start_page, plan.vram_free_base / 4096);
            assert_eq!(
                plan.vram_count_pages,
                (plan.vram_free_limit - plan.vram_free_base) / 4096
            );
            assert!(plan.vram_count_pages > 0);
        }
    }

    #[test]
    fn multi_gpu_va_partitions_1_2_4_8() {
        let total_big_pages = 504u64 * 256 * 512;
        let first_small_page = 17u32 * 512;
        let total_small_pages = (254u32 - 17) * 512;

        for parts in [1u32, 2, 4, 8] {
            let mut prev_big_end = 0u64;
            let mut prev_small_end = first_small_page;
            for ord in 0..parts {
                let inp = default_input(24, ord, parts);
                let plan = plan_vaspace_layout(&inp).expect("partition layout");
                assert_eq!(plan.va_slot, ord);
                assert_eq!(plan.big_va_start_page, prev_big_end);
                assert!(plan.big_va_count_pages > 0);
                // Every big boundary is a whole PDE1 (256 * 512 pages)
                assert_eq!(plan.big_va_start_page % (256 * 512), 0);
                assert_eq!(plan.big_va_count_pages % (256 * 512), 0);
                prev_big_end += plan.big_va_count_pages;

                assert_eq!(plan.small_va_start_page, prev_small_end);
                assert!(plan.small_va_count_pages > 0);
                // Every small boundary is a whole PT (512 pages)
                assert_eq!(plan.small_va_start_page % 512, 0);
                assert_eq!(plan.small_va_count_pages % 512, 0);
                prev_small_end += plan.small_va_count_pages;
            }
            assert_eq!(prev_big_end, total_big_pages, "parts={parts} big coverage");
            assert_eq!(
                prev_small_end,
                first_small_page + total_small_pages,
                "parts={parts} small coverage"
            );

            // Ordinal wrap-around (va_ordinal >= va_partitions) maps identically to ordinal % parts
            let wrapped = plan_vaspace_layout(&default_input(24, parts + 1, parts)).unwrap();
            let base_slot = plan_vaspace_layout(&default_input(24, 1 % parts, parts)).unwrap();
            assert_eq!(wrapped.big_va_start_page, base_slot.big_va_start_page);
            assert_eq!(wrapped.big_va_count_pages, base_slot.big_va_count_pages);
            assert_eq!(wrapped.small_va_start_page, base_slot.small_va_start_page);
            assert_eq!(wrapped.small_va_count_pages, base_slot.small_va_count_pages);
        }
    }

    #[test]
    fn tight_headroom_shrink_and_edge_cases() {
        // 24 GiB wants 64 code chunks (128 MiB) + 2 MiB cbConst + 64 graph chunks (128 MiB) + 16 MiB headroom = 274 MiB above 256 MiB base.
        // Set limit = 256 + 128 + 2 + 64 + 20 = 470 MiB -> wpr2_first = limit + 64 MiB = 534 MiB.
        // 64 graph chunks needs 530 MiB (fails: 470 <= 530), shrinks to 32 chunks (needs 466 MiB < 470 MiB -> succeeds!).
        let mut inp = default_input(24, 0, 2);
        inp.wpr2_first = (470 + 64) * MIB;
        let plan = plan_vaspace_layout(&inp).unwrap();
        assert_eq!(plan.arenas_ready, 1);
        assert_eq!(plan.graph_arena_chunks, 32);
        assert_eq!(plan.graph_arena_bytes, 32 * 2 * MIB as u32);
        assert_eq!(plan.vram_ready, 1);
        assert_eq!(plan.vram_free_limit - plan.vram_free_base, 20 * MIB);

        // Even tighter: limit = 256 + 100 = 356 MiB -> cannot fit even 32 graph chunks + 128 MiB code arena.
        // Graph shrinks to 0, arenas_ready=0, but base stays 256 MiB so 100 MiB VRAM free pool still succeeds!
        inp.wpr2_first = (356 + 64) * MIB;
        let plan_no_arena = plan_vaspace_layout(&inp).unwrap();
        assert_eq!(plan_no_arena.arenas_ready, 0);
        assert_eq!(plan_no_arena.graph_arena_chunks, 0);
        assert_eq!(plan_no_arena.code_arena_vid_pa, 0);
        assert_eq!(plan_no_arena.vram_ready, 1);
        assert_eq!(plan_no_arena.vram_free_base, 256 * MIB);
        assert_eq!(plan_no_arena.vram_free_limit, 356 * MIB);

        // GR context pushing base upward past 256 MiB:
        let mut inp_gr = default_input(24, 0, 1);
        inp_gr.gr_pa = 300 * MIB;
        inp_gr.gr_bytes = 5 * MIB; // + 64 MiB guard = 369 MiB -> 2 MiB aligned = 370 MiB
        let plan_gr = plan_vaspace_layout(&inp_gr).unwrap();
        assert_eq!(plan_gr.code_arena_vid_pa, 370 * MIB);

        // Missing arena backing -> arenas_ready=0, VRAM still starts at 256 MiB
        let mut inp_noback = default_input(24, 0, 1);
        inp_noback.has_arena_backing = 0;
        let plan_noback = plan_vaspace_layout(&inp_noback).unwrap();
        assert_eq!(plan_noback.arenas_ready, 0);
        assert_eq!(plan_noback.vram_ready, 1);
        assert_eq!(plan_noback.vram_free_base, 256 * MIB);

        // wpr2_first <= 256 MiB -> vram_ready=0, arenas_ready=0, VA partitions still planned
        let mut inp_small = default_input(4, 1, 2);
        inp_small.wpr2_first = 256 * MIB;
        let plan_small = plan_vaspace_layout(&inp_small).unwrap();
        assert_eq!(plan_small.arenas_ready, 0);
        assert_eq!(plan_small.vram_ready, 0);
        assert!(plan_small.big_va_count_pages > 0);

        // Invalid va_partitions = 0 or > 16 rejected
        let mut bad = default_input(24, 0, 0);
        assert!(plan_vaspace_layout(&bad).is_none());
        bad.va_partitions = 17;
        assert!(plan_vaspace_layout(&bad).is_none());
    }

    #[test]
    fn ffi_null_and_valid_roundtrip() {
        let inp = default_input(80, 3, 8);
        let mut out = GclVaspaceLayoutPlan::default();
        unsafe {
            assert_eq!(gcl_rs_plan_vaspace_layout(core::ptr::null(), &mut out), 0);
            assert_eq!(gcl_rs_plan_vaspace_layout(&inp, core::ptr::null_mut()), 0);
            assert_eq!(gcl_rs_plan_vaspace_layout(&inp, &mut out), 1);
        }
        assert_eq!(out, plan_vaspace_layout(&inp).unwrap());
    }
}
