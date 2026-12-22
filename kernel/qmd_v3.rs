// SPDX-License-Identifier: GPL-2.0-only
//! Pure `no_std` QMDv3 launch-metadata helpers universal across Turing, GA100,
//! GA10x, Hopper, Ada Lovelace, and Blackwell.
//!
//! Mirrors `win/gcl_kmdf/gcl_hw.c` lines 464-573, with the proven optimal
//! Basalt/Ampere L1/SMEM carving floor (`floor_cfg = 17` for `>= 102400`,
//! `9` for `>= 65536`, `1` otherwise).

/// Stack headroom reserved above kernel local memory (`cb[10] = 0x01000000 - 0x240`).
pub const LMEM_STACK_HEADROOM: u32 = 0x240;

/// Minimum QMDv3 word count touched by `apply_qmd_prefetch` (`qmd[8]` and `qmd[51]`).
pub const QMD_V3_PREFETCH_MIN_WORDS: usize = 52;

/// Maximum encoded prefetch size unit count (9-bit field: `0x1FF`).
pub const QMD_PREFETCH_MAX_UNITS: u32 = 0x1FF;

/// Compute QMD local-memory high size rounded up to 32 bytes.
pub const fn lmem_high_size(lmem_bytes: u32) -> u32 {
    if lmem_bytes == 0 {
        return 0;
    }
    match lmem_bytes.checked_add(LMEM_STACK_HEADROOM + 31) {
        Some(v) => v & !31,
        None => u32::MAX & !31,
    }
}

/// Extract NV_PMC_BOOT_0 architecture chip id (`bits [28:20]`).
#[inline]
const fn chip_id(boot0: u32) -> u32 {
    (boot0 >> 20) & 0x1FF
}

/// Maximum per-SM shared memory bytes for a given `NV_PMC_BOOT_0` value.
pub const fn max_smem_bytes_for_boot0(boot0: u32) -> u32 {
    let chip = chip_id(boot0);
    if chip == 0x170 {
        167_936 // GA100 (sm_80): 164 KiB
    } else if (chip >= 0x180 && chip <= 0x18F) || (chip >= 0x1A0 && chip <= 0x1AF) {
        233_472 // Hopper (sm_90) & Blackwell DC (sm_100): 228 KiB
    } else if chip >= 0x160 && chip <= 0x16F {
        65_536 // Turing (sm_75): 64 KiB
    } else {
        102_400 // Ampere GA10x / Ada / Blackwell GB20x: 100 KiB
    }
}

/// SASS SM version code (e.g. `0x86` for sm_86) for a given `NV_PMC_BOOT_0`.
pub const fn sass_version_for_boot0(boot0: u32) -> u32 {
    let chip = chip_id(boot0);
    if chip >= 0x160 && chip <= 0x16F {
        0x75 // Turing
    } else if chip == 0x170 {
        0x80 // GA100
    } else if chip >= 0x172 && chip <= 0x17F {
        0x86 // Ampere GA10x
    } else if chip >= 0x180 && chip <= 0x18F {
        0x90 // Hopper
    } else if chip >= 0x190 && chip <= 0x19F {
        0x89 // Ada Lovelace
    } else if chip >= 0x1A0 && chip <= 0x1AF {
        0xA0 // Blackwell DC (sm_100)
    } else if chip >= 0x1B0 && chip <= 0x1BF {
        0xC0 // Blackwell GB20x (sm_120)
    } else {
        0x86
    }
}

/// Hardware shared-memory carveout config value for a byte count.
pub const fn smem_cfg_for_bytes(bytes: u32) -> u32 {
    if bytes > 167_936 {
        58 // 228 KiB (Hopper)
    } else if bytes > 102_400 {
        42 // 164 KiB (GA100)
    } else if bytes > 65_536 {
        26 // 100 KiB
    } else if bytes > 32_768 {
        17 // 64 KiB
    } else if bytes > 16_384 {
        9 // 32 KiB
    } else if bytes > 8_192 {
        5 // 16 KiB
    } else if bytes > 0 {
        3 // 8 KiB
    } else {
        1 // 0 KiB
    }
}

/// Unpack register count, barrier count, and carveout hint from a packed launch field.
///
/// Returns `(regs, barriers, carve_hint)` with `regs >= 16` and `1 <= barriers <= 16`.
pub const fn unpack_regs(packed: u32) -> (u32, u32, u32) {
    let mut r = packed & 0xFF;
    let mut bar = (packed >> 8) & 0x1F;
    if r < 16 {
        r = 16;
    }
    if bar == 0 {
        bar = 1;
    } else if bar > 16 {
        bar = 16;
    }
    let carve_hint = (packed >> 13) & 0x7;
    (r, bar, carve_hint)
}

/// Populate QMDv3 program prefetch address and clamped size fields (`qmd[8]` and `qmd[51]`).
///
/// Safely no-ops if `qmd.len() < QMD_V3_PREFETCH_MIN_WORDS`, `code_va == 0`,
/// or `code_bytes == 0`.
pub fn apply_qmd_prefetch(qmd: &mut [u32], code_va: u64, code_bytes: u32) {
    if qmd.len() < QMD_V3_PREFETCH_MIN_WORDS || code_va == 0 || code_bytes == 0 {
        return;
    }
    let mut pf_units = code_bytes.div_ceil(256);
    if pf_units > QMD_PREFETCH_MAX_UNITS {
        pf_units = QMD_PREFETCH_MAX_UNITS;
    }
    // PROGRAM_PREFETCH_ADDR_LOWER_SHIFTED (bits 287:256)
    if let Some(w8) = qmd.get_mut(8) {
        *w8 = (code_va >> 8) as u32;
    }
    // PROGRAM_PREFETCH_ADDR_UPPER_SHIFTED (bits 1640:1632) |
    // PROGRAM_PREFETCH_SIZE (bits 1649:1641), TYPE=0 LAUNCH
    if let Some(w51) = qmd.get_mut(51) {
        *w51 = (*w51 & !0x3_FFFF)
            | (((code_va >> 40) as u32) & 0x1FF)
            | ((pf_units & 0x1FF) << 9);
    }
}

/// Compute target SMEM carveout config for a kernel launch.
///
/// Uses the optimal Basalt/Ampere floor (`17` for `max_smem >= 102400`,
/// `9` for `max_smem >= 65536`, `1` otherwise) when `carve_hint` is not in `1..=6`.
/// Explicit `carve_hint` values in `1..=6` override the floor while never going
/// below the minimum config needed for `smem_aligned`.
pub fn calc_smem_target_cfg(
    boot0: u32,
    smem_aligned: u32,
    regs: u32,
    bx: u32,
    by: u32,
    bz: u32,
    carve_hint: u32,
) -> u32 {
    let chip = chip_id(boot0);
    let max_smem = max_smem_bytes_for_boot0(boot0);
    let (max_thr, max_blk) = if chip == 0x170
        || (chip >= 0x180 && chip <= 0x18F)
        || (chip >= 0x1A0 && chip <= 0x1AF)
    {
        (2048u32, 32u32)
    } else if (chip >= 0x190 && chip <= 0x19F) || (chip >= 0x1B0 && chip <= 0x1BF) {
        (1536u32, 24u32)
    } else if chip >= 0x160 && chip <= 0x16F {
        (1024u32, 16u32)
    } else {
        (1536u32, 16u32)
    };

    let min_cfg = smem_cfg_for_bytes(smem_aligned);
    if (1..=6).contains(&carve_hint) {
        let hint_cfg = match carve_hint {
            1 => 1,
            2 => 3,
            3 => 5,
            4 => 9,
            5 => 17,
            _ => smem_cfg_for_bytes(max_smem),
        };
        return if hint_cfg >= min_cfg {
            hint_cfg
        } else {
            min_cfg
        };
    }

    let floor_cfg = if max_smem >= 102_400 {
        17
    } else if max_smem >= 65_536 {
        9
    } else {
        1
    };
    let max_cfg = smem_cfg_for_bytes(max_smem);
    let res_cfg = if smem_aligned == 0 {
        floor_cfg
    } else {
        let b_x = if bx == 0 { 1 } else { bx };
        let b_y = if by == 0 { 1 } else { by };
        let b_z = if bz == 0 { 1 } else { bz };
        let threads = b_x.saturating_mul(b_y).saturating_mul(b_z).max(1);
        let ctas_by_thr = (max_thr / threads).clamp(1, max_blk);
        let regs_rounded = regs.saturating_add(7) & !7;
        let threads_rounded = threads.saturating_add(31) & !31;
        let regs_per_cta = regs_rounded.saturating_mul(threads_rounded);
        let ctas_by_reg = if regs_per_cta != 0 {
            (65_536 / regs_per_cta).max(1)
        } else {
            max_blk
        };
        let max_ctas = ctas_by_thr.min(ctas_by_reg);
        let want_bytes = smem_aligned.saturating_mul(max_ctas).min(max_smem);
        smem_cfg_for_bytes(want_bytes)
    };
    res_cfg.clamp(floor_cfg, max_cfg)
}

/// C-callable wrapper for `apply_qmd_prefetch`.
///
/// # Safety
/// If `qmd` is non-null, it must be valid for reads and writes of `qmd_words`
/// `u32` elements. Null, misaligned, or `< 52` word buffers safely no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_qmd_apply_prefetch(
    qmd: *mut u32,
    qmd_words: u32,
    code_va: u64,
    code_bytes: u32,
) {
    let len = qmd_words as usize;
    if qmd.is_null() || !qmd.is_aligned() || len < QMD_V3_PREFETCH_MIN_WORDS {
        return;
    }
    if len
        .checked_mul(core::mem::size_of::<u32>())
        .is_none_or(|b| b > isize::MAX as usize)
    {
        return;
    }
    // SAFETY: Null, alignment, minimum length, and byte-size bounds checked above.
    let slice = unsafe { core::slice::from_raw_parts_mut(qmd, len) };
    apply_qmd_prefetch(slice, code_va, code_bytes);
}

/// C-callable wrapper for `calc_smem_target_cfg`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_qmd_calc_smem_target_cfg(
    boot0: u32,
    smem_aligned: u32,
    regs: u32,
    bx: u32,
    by: u32,
    bz: u32,
    carve_hint: u32,
) -> u32 {
    calc_smem_target_cfg(boot0, smem_aligned, regs, bx, by, bz, carve_hint)
}

/// C-callable wrapper for `smem_cfg_for_bytes`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_qmd_smem_cfg_for_bytes(bytes: u32) -> u32 {
    smem_cfg_for_bytes(bytes)
}

/// C-callable wrapper for `max_smem_bytes_for_boot0`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_qmd_max_smem_for_boot0(boot0: u32) -> u32 {
    max_smem_bytes_for_boot0(boot0)
}

/// C-callable wrapper for `sass_version_for_boot0`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_qmd_sass_ver_for_boot0(boot0: u32) -> u32 {
    sass_version_for_boot0(boot0)
}

/// C-callable wrapper for `lmem_high_size`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_qmd_lmem_high_size(lmem_bytes: u32) -> u32 {
    lmem_high_size(lmem_bytes)
}

/// C-callable wrapper for `unpack_regs`.
///
/// Null or misaligned output pointers are safely skipped.
///
/// # Safety
/// Non-null `out_barriers` / `out_carve_hint` must be valid for writing a `u32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_qmd_unpack_regs(
    packed: u32,
    out_barriers: *mut u32,
    out_carve_hint: *mut u32,
) -> u32 {
    let (regs, bar, hint) = unpack_regs(packed);
    if !out_barriers.is_null() && out_barriers.is_aligned() {
        // SAFETY: Checked non-null and aligned above.
        unsafe {
            out_barriers.write(bar);
        }
    }
    if !out_carve_hint.is_null() && out_carve_hint.is_aligned() {
        // SAFETY: Checked non-null and aligned above.
        unsafe {
            out_carve_hint.write(hint);
        }
    }
    regs
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOOT0_TURING: u32 = 0x1640_00A1;
    const BOOT0_GA100: u32 = 0x1700_00A1;
    const BOOT0_GA102: u32 = 0x1720_00A1;
    const BOOT0_HOPPER: u32 = 0x1800_00A1;
    const BOOT0_ADA: u32 = 0x1920_00A1;
    const BOOT0_BLACKWELL_DC: u32 = 0x1A00_00A1;
    const BOOT0_BLACKWELL: u32 = 0x1B00_00A1;

    #[test]
    fn arch_max_smem_and_sass_versions() {
        assert_eq!(max_smem_bytes_for_boot0(BOOT0_TURING), 65_536);
        assert_eq!(max_smem_bytes_for_boot0(BOOT0_GA100), 167_936);
        assert_eq!(max_smem_bytes_for_boot0(BOOT0_GA102), 102_400);
        assert_eq!(max_smem_bytes_for_boot0(BOOT0_HOPPER), 233_472);
        assert_eq!(max_smem_bytes_for_boot0(BOOT0_ADA), 102_400);
        assert_eq!(max_smem_bytes_for_boot0(BOOT0_BLACKWELL_DC), 233_472);
        assert_eq!(max_smem_bytes_for_boot0(BOOT0_BLACKWELL), 102_400);
        assert_eq!(max_smem_bytes_for_boot0(0), 102_400);

        assert_eq!(sass_version_for_boot0(BOOT0_TURING), 0x75);
        assert_eq!(sass_version_for_boot0(BOOT0_GA100), 0x80);
        assert_eq!(sass_version_for_boot0(BOOT0_GA102), 0x86);
        assert_eq!(sass_version_for_boot0(BOOT0_HOPPER), 0x90);
        assert_eq!(sass_version_for_boot0(BOOT0_ADA), 0x89);
        assert_eq!(sass_version_for_boot0(BOOT0_BLACKWELL_DC), 0xA0);
        assert_eq!(sass_version_for_boot0(BOOT0_BLACKWELL), 0xC0);
        assert_eq!(sass_version_for_boot0(0), 0x86);
    }

    #[test]
    fn smem_cfg_thresholds() {
        assert_eq!(smem_cfg_for_bytes(0), 1);
        assert_eq!(smem_cfg_for_bytes(1), 3);
        assert_eq!(smem_cfg_for_bytes(8_192), 3);
        assert_eq!(smem_cfg_for_bytes(8_193), 5);
        assert_eq!(smem_cfg_for_bytes(16_384), 5);
        assert_eq!(smem_cfg_for_bytes(16_385), 9);
        assert_eq!(smem_cfg_for_bytes(32_768), 9);
        assert_eq!(smem_cfg_for_bytes(32_769), 17);
        assert_eq!(smem_cfg_for_bytes(65_536), 17);
        assert_eq!(smem_cfg_for_bytes(65_537), 26);
        assert_eq!(smem_cfg_for_bytes(102_400), 26);
        assert_eq!(smem_cfg_for_bytes(102_401), 42);
        assert_eq!(smem_cfg_for_bytes(167_936), 42);
        assert_eq!(smem_cfg_for_bytes(167_937), 58);
        assert_eq!(smem_cfg_for_bytes(u32::MAX), 58);
    }

    #[test]
    fn lmem_high_size_alignment_and_saturation() {
        assert_eq!(lmem_high_size(0), 0);
        assert_eq!(lmem_high_size(1), 0x260);
        assert_eq!(lmem_high_size(32), 0x260);
        assert_eq!(lmem_high_size(33), 0x280);
        assert_eq!(lmem_high_size(0x1000), 0x1240);
        assert_eq!(lmem_high_size(u32::MAX), u32::MAX & !31);
        assert_eq!(lmem_high_size(u32::MAX - 0x240), u32::MAX & !31);
    }

    #[test]
    fn unpack_regs_clamps_and_extracts_fields() {
        assert_eq!(unpack_regs(0), (16, 1, 0));
        assert_eq!(unpack_regs(0x0000_0008), (16, 1, 0));
        assert_eq!(unpack_regs(0x0000_1F20), (32, 16, 0));
        let packed = 48u32 | (4u32 << 8) | (6u32 << 13);
        assert_eq!(unpack_regs(packed), (48, 4, 6));
        assert_eq!(unpack_regs(0xFFFF_FFFF), (255, 16, 7));
    }

    #[test]
    fn qmd_prefetch_encoding_and_0x1ff_clamp() {
        let mut qmd = [0u32; 64];
        qmd[51] = 0x8000_0000;

        let va = 0x0000_12AB_CDEF_3400u64;
        apply_qmd_prefetch(&mut qmd, va, 513);
        assert_eq!(qmd[8], (va >> 8) as u32);
        let expected_upper = ((va >> 40) as u32) & 0x1FF;
        assert_eq!(qmd[51], 0x8000_0000 | expected_upper | (3 << 9));
        // Re-applying prefetch overwrites old bits [17:0] cleanly while preserving bits [31:18].
        apply_qmd_prefetch(&mut qmd, 0x0000_0080_0000_1000, 256);
        assert_eq!(qmd[51], 0x8000_0000 | (1 << 9));

        let mut qmd2 = [0u32; 64];
        apply_qmd_prefetch(&mut qmd2, 0x0001_0000_0000_0100, u32::MAX);
        assert_eq!(qmd2[8], 0x0000_0001);
        assert_eq!(qmd2[51], 0x100 | (0x1FF << 9));

        let mut qmd3 = [0u32; 64];
        apply_qmd_prefetch(&mut qmd3, 0x1000, 511 * 256);
        assert_eq!((qmd3[51] >> 9) & 0x1FF, 0x1FF);

        let mut short = [0u32; 51];
        apply_qmd_prefetch(&mut short, 0x1000, 256);
        assert!(short.iter().all(|&w| w == 0));

        let mut unchanged = [0u32; 64];
        apply_qmd_prefetch(&mut unchanged, 0, 256);
        apply_qmd_prefetch(&mut unchanged, 0x1000, 0);
        assert_eq!(unchanged[8], 0);
        assert_eq!(unchanged[51], 0);
    }

    #[test]
    fn calc_smem_target_cfg_floors_hints_and_saturation() {
        assert_eq!(calc_smem_target_cfg(BOOT0_TURING, 0, 32, 256, 1, 1, 0), 9);
        assert_eq!(calc_smem_target_cfg(BOOT0_GA102, 0, 32, 256, 1, 1, 0), 17);
        assert_eq!(calc_smem_target_cfg(BOOT0_GA100, 0, 32, 256, 1, 1, 0), 17);
        assert_eq!(calc_smem_target_cfg(BOOT0_HOPPER, 0, 32, 256, 1, 1, 0), 17);
        assert_eq!(calc_smem_target_cfg(BOOT0_ADA, 0, 32, 256, 1, 1, 0), 17);
        assert_eq!(calc_smem_target_cfg(BOOT0_BLACKWELL, 0, 32, 256, 1, 1, 0), 17);

        assert_eq!(calc_smem_target_cfg(BOOT0_GA102, 16_384, 32, 256, 1, 1, 0), 26);
        assert_eq!(calc_smem_target_cfg(BOOT0_GA100, 32_768, 32, 256, 1, 1, 0), 42);
        assert_eq!(calc_smem_target_cfg(BOOT0_HOPPER, 65_536, 32, 256, 1, 1, 0), 58);

        assert_eq!(calc_smem_target_cfg(BOOT0_TURING, 4_096, 64, 1024, 1, 1, 0), 9);
        assert_eq!(calc_smem_target_cfg(BOOT0_ADA, 4_096, 16, 32, 1, 1, 0), 26);
        assert_eq!(calc_smem_target_cfg(BOOT0_BLACKWELL, 4_096, 16, 32, 1, 1, 0), 26);

        assert_eq!(calc_smem_target_cfg(BOOT0_GA102, 0, 32, 256, 1, 1, 1), 1);
        assert_eq!(calc_smem_target_cfg(BOOT0_GA102, 0, 32, 256, 1, 1, 2), 3);
        assert_eq!(calc_smem_target_cfg(BOOT0_GA102, 0, 32, 256, 1, 1, 3), 5);
        assert_eq!(calc_smem_target_cfg(BOOT0_GA102, 0, 32, 256, 1, 1, 4), 9);
        assert_eq!(calc_smem_target_cfg(BOOT0_GA102, 0, 32, 256, 1, 1, 5), 17);
        assert_eq!(calc_smem_target_cfg(BOOT0_HOPPER, 0, 32, 256, 1, 1, 6), 58);
        assert_eq!(calc_smem_target_cfg(BOOT0_GA102, 32_768, 32, 256, 1, 1, 1), 9);
        assert_eq!(calc_smem_target_cfg(BOOT0_GA102, 0, 32, 256, 1, 1, 7), 17);

        let _ = calc_smem_target_cfg(BOOT0_GA102, u32::MAX, u32::MAX, 0, 0, 0, 0);
        let _ = calc_smem_target_cfg(BOOT0_HOPPER, 1_024, 0, u32::MAX, u32::MAX, u32::MAX, 0);
        assert_eq!(calc_smem_target_cfg(BOOT0_GA102, u32::MAX, 0, 0, 0, 0, 0), 26);
    }

    #[test]
    fn ffi_wrappers_and_null_safety() {
        assert_eq!(gcl_rs_qmd_lmem_high_size(0x1000), 0x1240);
        assert_eq!(gcl_rs_qmd_max_smem_for_boot0(BOOT0_HOPPER), 233_472);
        assert_eq!(gcl_rs_qmd_sass_ver_for_boot0(BOOT0_BLACKWELL), 0xC0);
        assert_eq!(gcl_rs_qmd_smem_cfg_for_bytes(65_536), 17);
        assert_eq!(gcl_rs_qmd_calc_smem_target_cfg(BOOT0_GA102, 0, 32, 256, 1, 1, 0), 17);

        let mut bar = 0u32;
        let mut hint = 0u32;
        unsafe {
            assert_eq!(
                gcl_rs_qmd_unpack_regs(
                    64 | (3 << 8) | (5 << 13),
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                ),
                64
            );
            assert_eq!(
                gcl_rs_qmd_unpack_regs(64 | (3 << 8) | (5 << 13), &mut bar, &mut hint),
                64
            );
            assert_eq!((bar, hint), (3, 5));

            gcl_rs_qmd_apply_prefetch(core::ptr::null_mut(), 64, 0x1000, 256);
            let mut qmd = [0u32; 64];
            gcl_rs_qmd_apply_prefetch(qmd.as_mut_ptr(), 51, 0x1000, 256);
            assert_eq!(qmd[8], 0);
            gcl_rs_qmd_apply_prefetch(qmd.as_mut_ptr(), 64, 0x1000, 256);
            assert_eq!(qmd[8], 0x10);
            assert_eq!((qmd[51] >> 9) & 0x1FF, 1);
        }
    }
}
