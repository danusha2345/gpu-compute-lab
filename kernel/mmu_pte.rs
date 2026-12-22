//! Panic-free `no_std` GA10x/Ada/Hopper/Blackwell MMU v2 PTE/PDE builders and GPU limits.
//! Matches `win/gcl_kmdf/gcl_hw.c` bit-for-bit without any panicking bounds checks.

const GCL_GRAPH_ARENA_MAX_CHUNKS: u32 = 64;
const VID_MASK: u64 = ((1u64 << 25) - 1u64) << 8;

/// Uncached coherent system-memory leaf PTE (`VOL` bit 3 set).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_mmu_pte_sys(pa: u64) -> u64 {
    (6u64 << 56) | ((pa >> 4) | 4u64) | (1u64 << 3) | 1u64
}

/// L2-cached system-memory leaf PTE (no `VOL` bit) for read-only CodeArena & UVA tables.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_mmu_pte_sys_cached(pa: u64) -> u64 {
    (6u64 << 56) | ((pa >> 4) | 4u64) | 1u64
}

/// L2-cached local VRAM leaf PTE matching `kernel/nv_mmu.rs::pte`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_mmu_pte_vid(pa: u64) -> u64 {
    let loc = ((pa >> 4) & VID_MASK) | ((pa >> 37) << 36);
    (6u64 << 56) | loc | 1u64
}

/// System-memory PDE pointing to a page table at physical address `pa`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_mmu_pde_sys(pa: u64) -> u64 {
    (pa >> 4) | (1u64 << 3) | 4u64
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

/// Maximum concurrent warps per SM derived from `PMC_BOOT_0`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_hw_max_warps_per_sm(boot0: u32) -> u64 {
    let chip = (boot0 >> 20) & 0x1ff;
    if chip == 0x170 || (chip >= 0x180 && chip <= 0x18f) {
        64
    } else if chip >= 0x160 && chip <= 0x16f {
        32
    } else {
        48
    }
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
        assert_eq!(gcl_hw_max_warps_per_sm(0x1b20_00a1), 48); // Blackwell GB202
    }
}
