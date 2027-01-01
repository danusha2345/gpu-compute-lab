//! Panic-free `no_std` GA10x/Ada/Hopper/Blackwell MMU v2 PTE/PDE builders and GPU limits.
//! Matches `win/gcl_kmdf/gcl_hw.c` bit-for-bit without any panicking bounds checks.

const GCL_GRAPH_ARENA_MAX_CHUNKS: u32 = 64;
const VID_MASK: u64 = ((1u64 << 25) - 1u64) << 8;

const SYS_PA_MASK: u64 = 0x000f_ffff_ffff_f000;

/// Uncached coherent system-memory leaf PTE (`VOL` bit 3 set).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_mmu_pte_sys(pa: u64) -> u64 {
    (6u64 << 56) | (((pa & SYS_PA_MASK) >> 4) | 4u64) | (1u64 << 3) | 1u64
}

/// L2-cached system-memory leaf PTE (no `VOL` bit) for read-only CodeArena & UVA tables.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_mmu_pte_sys_cached(pa: u64) -> u64 {
    (6u64 << 56) | (((pa & SYS_PA_MASK) >> 4) | 4u64) | 1u64
}

/// L2-cached local VRAM leaf PTE matching `kernel/nv_mmu.rs::pte`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_mmu_pte_vid(pa: u64) -> u64 {
    let loc = ((pa >> 4) & VID_MASK) | (((pa >> 37) & 0xf) << 36);
    (6u64 << 56) | loc | 1u64
}

/// System-memory PDE pointing to a page table at physical address `pa`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_mmu_pde_sys(pa: u64) -> u64 {
    (pa >> 4) | (1u64 << 3) | 4u64
}

/// Video-memory PDE pointing to a page table in VRAM at physical address `pa` (MMU v2).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_mmu_pde_vid(pa: u64) -> u64 {
    (pa >> 4) | 0x2u64
}

/// BAR1 2 MiB video-memory leaf PTE (MMU v2: valid=1, aperture=0 VRAM, kind=0 pitch).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_mmu_bar1_pte_vid(pa: u64) -> u64 {
    (pa >> 4) | 1u64
}

/// Validate GA10x BAR1_BLOCK register (0xb80f40) and return VRAM instance-block PA, or 0.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_bar1_rebind_check(block_reg: u32, fb_len: u64) -> u64 {
    if (block_reg >> 31) != 1 || ((block_reg >> 28) & 3) != 0 {
        return 0;
    }
    let block = ((block_reg & 0x0fff_ffff) as u64) << 12;
    match block.checked_add(0x208) {
        Some(end) if end <= fb_len => block,
        _ => 0,
    }
}

/// Return 1 if BOOT0 indicates a GA10x (Ampere non-GA100) GPU requiring BAR1 rebind + HUBTLB invalidate.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_bar1_is_ampere(boot0: u32) -> u32 {
    let chip = (boot0 >> 20) & 0x1ff;
    if (0x172..=0x17f).contains(&chip) { 1 } else { 0 }
}

/// Return VF_MMU_INVALIDATE command word for BAR1 root update on this GPU architecture.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_bar1_inv_cmd(boot0: u32) -> u32 {
    let chip = (boot0 >> 20) & 0x1ff;
    if (0x172..=0x17f).contains(&chip) {
        0x8000_0001u32 | (1u32 << 2) | (2u32 << 15)
    } else if (0x160..=0x16f).contains(&chip) {
        0x8000_0001u32 | (1u32 << 2) | (1u32 << 6) | (1u32 << 9)
    } else {
        0x8000_0001u32 | (1u32 << 1)
    }
}

/// Populate 512 x 4 KiB leaf PTEs from a 2 MiB leaf PTE, preserving all flag bits.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_mmu_fill_split_pt(pt: *mut u64, leaf_pte: u64) {
    if pt.is_null() {
        return;
    }
    let base_pte = leaf_pte & !(0x1ffu64 << 8);
    let mut k = 0usize;
    while k < 512 {
        unsafe {
            pt.add(k).write(base_pte | ((k as u64) << 8));
        }
        k += 1;
    }
}

/// Choose GraphArena chunk count (2 MiB chunks) proportionally to GPU VRAM size.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_hw_graph_arena_chunks(vram_bytes: u64) -> u32 {
    let gib = vram_bytes >> 30;
    if gib <= 6 {
        24
    } else if gib <= 12 {
        32
    } else if gib <= 20 {
        48
    } else {
        GCL_GRAPH_ARENA_MAX_CHUNKS
    }
}

const GCL_CODE_ARENA_CHUNKS: u32 = 64;

/// Choose CodeArena chunk count (2 MiB chunks) proportionally to GPU VRAM size.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_hw_code_arena_chunks(vram_bytes: u64) -> u32 {
    if vram_bytes >= (12u64 << 30) {
        GCL_CODE_ARENA_CHUNKS
    } else if vram_bytes >= (4u64 << 30) {
        32
    } else {
        16
    }
}
/// Maximum concurrent warps per SM derived from `PMC_BOOT_0`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_hw_max_warps_per_sm(boot0: u32) -> u64 {
    let chip = (boot0 >> 20) & 0x1ff;
    if chip == 0x170 || (chip >= 0x180 && chip <= 0x18f) || (chip >= 0x1a0 && chip <= 0x1af) {
        64 // GA100 (sm_80), Hopper (sm_90), Blackwell DC (sm_100)
    } else if chip >= 0x160 && chip <= 0x16f {
        32 // Turing (sm_75)
    } else {
        48 // Ampere GA10x, Ada, Blackwell GB20x
    }
}

/// Compute engine class ID derived from `PMC_BOOT_0`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_hw_compute_class_for_boot0(boot0: u32) -> u32 {
    let arch = (boot0 >> 20) & 0x1ff;
    if arch >= 0x1a0 {
        0xcdc0 // Blackwell DC & GB20x
    } else if arch >= 0x190 {
        0xc9c0 // Ada Lovelace
    } else if arch >= 0x180 {
        0xcbc0 // Hopper
    } else if arch == 0x170 {
        0xc6c0 // Ampere GA100
    } else if arch >= 0x171 {
        0xc7c0 // Ampere GA10x
    } else if arch >= 0x160 {
        0xc5c0 // Turing
    } else {
        0xc7c0
    }
}

/// Copy engine (DMA) class ID derived from `PMC_BOOT_0`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_hw_copy_class_for_boot0(boot0: u32) -> u32 {
    let arch = (boot0 >> 20) & 0x1ff;
    if arch >= 0x1a0 {
        0xc9b5 // Blackwell DC & GB20x
    } else if arch >= 0x190 {
        0xc7b5 // Ada Lovelace
    } else if arch >= 0x180 {
        0xc8b5 // Hopper
    } else if arch == 0x170 {
        0xc6b5 // Ampere GA100
    } else if arch >= 0x171 {
        0xc7b5 // Ampere GA10x
    } else if arch >= 0x160 {
        0xc5b5 // Turing
    } else {
        0xc7b5
    }
}

/// Compute per-TPC and total Shader Local Memory pool sizes (2 MiB aligned).
/// Matches `GclHwEnsureLocalMem` lines 584-598 bit-for-bit.
///
/// # Safety
/// Non-null `out_per_tpc` and `out_total_bytes` must be valid aligned `u64` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hw_slm_pool_layout(
    boot0: u32,
    per_thread: u32,
    min_per_thread: u32,
    hw_tpcs: u32,
    out_per_tpc: *mut u64,
    out_total_bytes: *mut u64,
) -> u32 {
    if out_per_tpc.is_null()
        || !out_per_tpc.is_aligned()
        || out_total_bytes.is_null()
        || !out_total_bytes.is_aligned()
    {
        return 0;
    }
    let chip = (boot0 >> 20) & 0x1ff;
    let warps_per_sm = gcl_hw_max_warps_per_sm(boot0);
    let sm_per_tpc = if chip >= 0x160 { 2u64 } else { 1u64 };
    let need_tpcs = if hw_tpcs != 0 { hw_tpcs as u64 } else { 64u64 };
    let per_warp = ((per_thread as u64).saturating_mul(32).saturating_add(0x1ff)) & !0x1ffu64;
    let per_tpc = (per_warp
        .saturating_mul(warps_per_sm)
        .saturating_mul(sm_per_tpc)
        .saturating_add(0x7fff))
        & !0x7fffu64;
    let mut total_bytes = (per_tpc.saturating_mul(need_tpcs).saturating_add(0x1fffff)) & !0x1fffffu64;
    let min_floor = if per_thread > min_per_thread {
        0x0120_0000u64 // 18 MiB for pre-sized pool
    } else {
        0x0020_0000u64 // 2 MiB under tight VRAM
    };
    if total_bytes < min_floor {
        total_bytes = min_floor;
    }
    unsafe {
        out_per_tpc.write(per_tpc);
        out_total_bytes.write(total_bytes);
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sys_and_cached_pte_match_c() {
        let pa = 0x0000_0001_2345_6000u64;
        assert_eq!(
            gcl_mmu_pte_sys(pa),
            (6u64 << 56) | ((pa >> 4) | 4u64) | (1u64 << 3) | 1u64
        );
        assert_eq!(
            gcl_mmu_pte_sys_cached(pa),
            (6u64 << 56) | ((pa >> 4) | 4u64) | 1u64
        );
        assert_eq!(gcl_mmu_pte_sys(pa) ^ gcl_mmu_pte_sys_cached(pa), 1u64 << 3);
    }

    #[test]
    fn vid_pte_handles_low_and_high_pa() {
        let pa_low = 0x0000_0005_0020_0000u64;
        let expected_low = (6u64 << 56) | (((pa_low >> 4) & VID_MASK) | ((pa_low >> 37) << 36)) | 1u64;
        assert_eq!(gcl_mmu_pte_vid(pa_low), expected_low);

        let pa_high = 0x0000_0040_8000_0000u64;
        let expected_high =
            (6u64 << 56) | (((pa_high >> 4) & VID_MASK) | ((pa_high >> 37) << 36)) | 1u64;
        assert_eq!(gcl_mmu_pte_vid(pa_high), expected_high);
        assert_ne!((gcl_mmu_pte_vid(pa_high) >> 36) & 0xf, 0);
    }

    #[test]
    fn bar1_helpers_match_ga10x_spec() {
        assert_eq!(gcl_mmu_pde_vid(0x0000_0005_ffe0_1000u64), (0x0000_0005_ffe0_1000u64 >> 4) | 2);
        assert_eq!(gcl_mmu_bar1_pte_vid(0x2020_0000u64), (0x2020_0000u64 >> 4) | 1);
        let reg = 0x8000_0000u32 | 0x005f_f000u32;
        assert_eq!(gcl_bar1_rebind_check(reg, 24u64 << 30), 0x05ff_0000_00u64);
        assert_eq!(gcl_bar1_rebind_check(reg & !0x8000_0000u32, 24u64 << 30), 0);
        assert_eq!(gcl_bar1_rebind_check(reg | (1u32 << 28), 24u64 << 30), 0);
        assert_eq!(gcl_bar1_rebind_check(reg, 0x1000_0000u64), 0);
        assert_eq!(gcl_bar1_is_ampere(0x1720_00a1u32), 1);
        assert_eq!(gcl_bar1_inv_cmd(0x1720_00a1u32), 0x8001_0005u32);
        assert_eq!(gcl_bar1_is_ampere(0x1700_00a1u32), 0);
        assert_eq!(gcl_bar1_inv_cmd(0x1700_00a1u32), 0x8000_0003u32);
    }

    #[test]
    fn pde_sys_matches_c() {
        let pa = 0x0000_0000_8000_1000u64;
        assert_eq!(gcl_mmu_pde_sys(pa), (pa >> 4) | (1u64 << 3) | 4u64);
    }

    #[test]
    fn fill_split_pt_preserves_flags_and_null_safe() {
        unsafe { gcl_mmu_fill_split_pt(core::ptr::null_mut(), 0) };
        let mut pt = [0u64; 512];
        let leaf = gcl_mmu_pte_vid(0x0000_0005_0020_0000u64) | (0x155u64 << 8);
        unsafe { gcl_mmu_fill_split_pt(pt.as_mut_ptr(), leaf) };
        let base = leaf & !(0x1ffu64 << 8);
        assert_eq!(pt[0], base);
        assert_eq!(pt[1], base | (1u64 << 8));
        assert_eq!(pt[255], base | (255u64 << 8));
        assert_eq!(pt[511], base | (511u64 << 8));
    }

    #[test]
    fn graph_arena_chunks_scale_with_vram() {
        assert_eq!(gcl_hw_graph_arena_chunks(4u64 << 30), 24);
        assert_eq!(gcl_hw_graph_arena_chunks(6u64 << 30), 24);
        assert_eq!(gcl_hw_graph_arena_chunks(8u64 << 30), 32);
        assert_eq!(gcl_hw_graph_arena_chunks(12u64 << 30), 32);
        assert_eq!(gcl_hw_graph_arena_chunks(16u64 << 30), 48);
        assert_eq!(gcl_hw_graph_arena_chunks(20u64 << 30), 48);
        assert_eq!(gcl_hw_graph_arena_chunks(24u64 << 30), 64);
        assert_eq!(gcl_hw_graph_arena_chunks(80u64 << 30), 64);
    }

    #[test]
    fn max_warps_per_sm_universal() {
        assert_eq!(gcl_hw_max_warps_per_sm(0x1620_00a1), 32); // Turing TU102
        assert_eq!(gcl_hw_max_warps_per_sm(0x1700_00a1), 64); // Ampere GA100
        assert_eq!(gcl_hw_max_warps_per_sm(0x1720_00a1), 48); // Ampere GA102
        assert_eq!(gcl_hw_max_warps_per_sm(0xb720_00a1), 48); // Ampere GA102 (high bit)
        assert_eq!(gcl_hw_max_warps_per_sm(0x1800_00a1), 64); // Hopper GH100
        assert_eq!(gcl_hw_max_warps_per_sm(0x1920_00a1), 48); // Ada AD102
        assert_eq!(gcl_hw_max_warps_per_sm(0x1a00_00a1), 64); // Blackwell DC GB100
        assert_eq!(gcl_hw_max_warps_per_sm(0x1b20_00a1), 48); // Blackwell GB202
    }

    #[test]
    fn compute_copy_classes_and_slm_layout() {
        assert_eq!(gcl_hw_compute_class_for_boot0(0x1640_00a1), 0xc5c0);
        assert_eq!(gcl_hw_copy_class_for_boot0(0x1640_00a1), 0xc5b5);
        assert_eq!(gcl_hw_compute_class_for_boot0(0x1700_00a1), 0xc6c0);
        assert_eq!(gcl_hw_copy_class_for_boot0(0x1700_00a1), 0xc6b5);
        assert_eq!(gcl_hw_compute_class_for_boot0(0x1720_00a1), 0xc7c0);
        assert_eq!(gcl_hw_copy_class_for_boot0(0x1720_00a1), 0xc7b5);
        assert_eq!(gcl_hw_compute_class_for_boot0(0x1800_00a1), 0xcbc0);
        assert_eq!(gcl_hw_copy_class_for_boot0(0x1800_00a1), 0xc8b5);
        assert_eq!(gcl_hw_compute_class_for_boot0(0x1920_00a1), 0xc9c0);
        assert_eq!(gcl_hw_copy_class_for_boot0(0x1920_00a1), 0xc7b5);
        assert_eq!(gcl_hw_compute_class_for_boot0(0x1a00_00a1), 0xcdc0);
        assert_eq!(gcl_hw_copy_class_for_boot0(0x1a00_00a1), 0xc9b5);
        assert_eq!(gcl_hw_compute_class_for_boot0(0x1b20_00a1), 0xcdc0);
        assert_eq!(gcl_hw_copy_class_for_boot0(0x1b20_00a1), 0xc9b5);

        let mut per_tpc = 0u64;
        let mut total = 0u64;
        unsafe {
            assert_eq!(gcl_hw_slm_pool_layout(0x1720_00a1, 1536, 320, 42, &mut per_tpc, &mut total), 1);
            // 1536 * 32 = 49152 (512B aligned); * 48 * 2 = 4,718,592 (32KiB aligned); * 42 = 198,180,864 -> 2MiB align = 199,229,440 (190 MiB)
            assert_eq!(per_tpc, 4_718_592);
            assert_eq!(total, 190 * 1024 * 1024);

            // Minimum floor checks: pre-sized 18 MiB vs tight 2 MiB
            assert_eq!(gcl_hw_slm_pool_layout(0x1720_00a1, 256, 128, 1, &mut per_tpc, &mut total), 1);
            assert_eq!(total, 18 * 1024 * 1024);
            assert_eq!(gcl_hw_slm_pool_layout(0x1720_00a1, 256, 256, 1, &mut per_tpc, &mut total), 1);
            assert_eq!(total, 2 * 1024 * 1024);

            // Null safety
            assert_eq!(gcl_hw_slm_pool_layout(0x1720_00a1, 256, 256, 1, core::ptr::null_mut(), &mut total), 0);
        }
    }

    #[test]
    fn code_arena_chunks_scale_with_vram() {
        assert_eq!(gcl_hw_code_arena_chunks(0), 16);
        assert_eq!(gcl_hw_code_arena_chunks((4u64 << 30) - 1), 16);
        assert_eq!(gcl_hw_code_arena_chunks(4u64 << 30), 32);
        assert_eq!(gcl_hw_code_arena_chunks((12u64 << 30) - 1), 32);
        assert_eq!(gcl_hw_code_arena_chunks(12u64 << 30), 64);
        assert_eq!(gcl_hw_code_arena_chunks(24u64 << 30), 64);
        assert_eq!(gcl_hw_code_arena_chunks(80u64 << 30), 64);
    }
}