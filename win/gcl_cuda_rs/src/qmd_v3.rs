//! Pure `no_std` helpers for `NVC6C0_QMDV03_00` / `NVC7C0_QMDV03_00` prefetch and SMEM carveout.
//!
//! Matches `gcl_hw.c` across Turing, Ampere (GA100/GA10x), Ada Lovelace, Hopper, and Blackwell.

/// Applies program prefetch address and unit count (256-byte units, clamped to 9 bits) to QMDv3 words 8 & 51.
#[inline]
pub fn apply_qmd_prefetch(qmd: &mut [u32; 64], code_va: u64, code_bytes: u32) {
    if code_va != 0 && code_bytes > 0 {
        let mut pf_units = code_bytes.saturating_add(255) >> 8;
        if pf_units > 0x1FF {
            pf_units = 0x1FF;
        }
        qmd[8] = (code_va >> 8) as u32;
        qmd[51] = (qmd[51] & !0x3_FFFF)
            | (((code_va >> 40) as u32) & 0x1FF)
            | ((pf_units & 0x1FF) << 9);
    }
}

/// Returns maximum per-SM shared memory capacity in bytes for `PMC_BOOT_0`.
#[inline]
pub const fn max_smem_bytes_for_boot0(boot0: u32) -> u32 {
    let chip = (boot0 >> 20) & 0x1FF;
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

/// Returns the SASS architecture version tag for `PMC_BOOT_0`.
#[inline]
pub const fn sass_version_for_boot0(boot0: u32) -> u32 {
    let chip = (boot0 >> 20) & 0x1FF;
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

/// Encodes shared memory carveout config enum from required bytes.
#[inline]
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

/// Computes target QMDv3 shared-memory carveout config matching `GclCalcSmemTargetCfgEx`.
pub const fn calc_smem_target_cfg(
    boot0: u32,
    smem_aligned: u32,
    regs: u32,
    bx: u32,
    by: u32,
    bz: u32,
    carve_hint: u32,
) -> u32 {
    let chip = (boot0 >> 20) & 0x1FF;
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
    if carve_hint >= 1 && carve_hint <= 6 {
        let hint_cfg = match carve_hint {
            1 => 1,
            2 => 3,
            3 => 5,
            4 => 9,
            5 => 17,
            _ => smem_cfg_for_bytes(max_smem),
        };
        return if hint_cfg >= min_cfg { hint_cfg } else { min_cfg };
    }

    let floor_cfg = if max_smem >= 102_400 {
        17
    } else if max_smem >= 65_536 {
        9
    } else {
        1
    };
    let max_cfg = smem_cfg_for_bytes(max_smem);
    let mut res_cfg = if smem_aligned == 0 {
        floor_cfg
    } else {
        let dx = if bx != 0 { bx } else { 1 };
        let dy = if by != 0 { by } else { 1 };
        let dz = if bz != 0 { bz } else { 1 };
        let mut threads = dx.saturating_mul(dy).saturating_mul(dz);
        if threads == 0 {
            threads = 1;
        }
        let mut ctas_by_thr = max_thr / threads;
        if ctas_by_thr < 1 {
            ctas_by_thr = 1;
        }
        if ctas_by_thr > max_blk {
            ctas_by_thr = max_blk;
        }
        let regs_per_cta = (regs.saturating_add(7) & !7u32)
            .saturating_mul(threads.saturating_add(31) & !31u32);
        let mut ctas_by_reg = if regs_per_cta != 0 {
            65_536u32 / regs_per_cta
        } else {
            max_blk
        };
        if ctas_by_reg < 1 {
            ctas_by_reg = 1;
        }
        let max_ctas = if ctas_by_thr < ctas_by_reg {
            ctas_by_thr
        } else {
            ctas_by_reg
        };
        let mut want_bytes = smem_aligned.saturating_mul(max_ctas);
        if want_bytes > max_smem {
            want_bytes = max_smem;
        }
        smem_cfg_for_bytes(want_bytes)
    };

    if res_cfg < floor_cfg {
        res_cfg = floor_cfg;
    }
    if res_cfg > max_cfg {
        res_cfg = max_cfg;
    }
    res_cfg
}

/// Packs registers, barrier count (clamped 1..=16), and shared-memory carveout hint.
/// Matches `gcl_pack_launch_regs` in `gcl_nvcuda.c` bit-for-bit.
pub const fn pack_launch_regs(
    regs: u32,
    barriers: u32,
    smem_carveout: i32,
    max_smem: u32,
    smem_bytes: u32,
) -> u32 {
    let r = regs & 0xff;
    let bar = if barriers == 0 {
        1
    } else if barriers > 16 {
        16
    } else {
        barriers
    };
    let mut carve = 0u32;
    if smem_carveout >= 0 {
        let cap = if max_smem > 0 { max_smem } else { 102_400 };
        let mut want = if smem_carveout == 0 {
            0u32
        } else {
            (((cap as u64).saturating_mul(smem_carveout as u64).saturating_add(99)) / 100) as u32
        };
        let align_s = smem_bytes.saturating_add(255) & !255u32;
        if want < align_s {
            want = align_s;
        }
        carve = if want == 0 {
            1
        } else if want <= 8192 {
            2
        } else if want <= 16384 {
            3
        } else if want <= 32768 {
            4
        } else if want <= 65536 {
            5
        } else {
            6
        };
    }
    r | (bar << 8) | (carve << 13)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn boot0(chip: u32) -> u32 {
        chip << 20
    }

    #[test]
    fn prefetch_encoding_and_clamp() {
        let mut qmd = [0u32; 64];
        qmd[51] = 0x8000_0000;
        let va = 0x0001_AB80_1234_5600u64;
        apply_qmd_prefetch(&mut qmd, va, 513);
        assert_eq!(qmd[8], 0x8012_3456);
        assert_eq!(qmd[51], 0x8000_0000 | 0x1AB | (3 << 9));
        apply_qmd_prefetch(&mut qmd, 0x0000_0080_0000_1000, 256);
        assert_eq!(qmd[51], 0x8000_0000 | (1 << 9));

        let mut qmd2 = [0u32; 64];
        apply_qmd_prefetch(&mut qmd2, 0x0000_0080_4000_0100, 10 * 1024 * 1024);
        assert_eq!(qmd2[8], 0x8040_0001);
        assert_eq!(qmd2[51], 0x1FF << 9);

        let mut qmd3 = [0x1111_2222u32; 64];
        apply_qmd_prefetch(&mut qmd3, 0, 1024);
        apply_qmd_prefetch(&mut qmd3, 0x1000, 0);
        assert_eq!(qmd3[8], 0x1111_2222);
        assert_eq!(qmd3[51], 0x1111_2222);

        let mut qmd4 = [0u32; 64];
        apply_qmd_prefetch(&mut qmd4, 0x100, u32::MAX);
        assert_eq!((qmd4[51] >> 9) & 0x1FF, 0x1FF);
    }

    #[test]
    fn arch_tables_match_c() {
        assert_eq!(max_smem_bytes_for_boot0(boot0(0x164)), 65_536);
        assert_eq!(sass_version_for_boot0(boot0(0x164)), 0x75);
        assert_eq!(max_smem_bytes_for_boot0(boot0(0x170)), 167_936);
        assert_eq!(sass_version_for_boot0(boot0(0x170)), 0x80);
        assert_eq!(max_smem_bytes_for_boot0(boot0(0x174)), 102_400);
        assert_eq!(sass_version_for_boot0(boot0(0x174)), 0x86);
        assert_eq!(max_smem_bytes_for_boot0(boot0(0x180)), 233_472);
        assert_eq!(sass_version_for_boot0(boot0(0x180)), 0x90);
        assert_eq!(max_smem_bytes_for_boot0(boot0(0x192)), 102_400);
        assert_eq!(sass_version_for_boot0(boot0(0x192)), 0x89);
        assert_eq!(max_smem_bytes_for_boot0(boot0(0x1A0)), 233_472);
        assert_eq!(sass_version_for_boot0(boot0(0x1A0)), 0xA0);
        assert_eq!(max_smem_bytes_for_boot0(boot0(0x1B0)), 102_400);
        assert_eq!(sass_version_for_boot0(boot0(0x1B0)), 0xC0);
        assert_eq!(max_smem_bytes_for_boot0(boot0(0x1FF)), 102_400);
        assert_eq!(sass_version_for_boot0(boot0(0x1FF)), 0x86);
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
    }

    #[test]
    fn carveout_calculation_across_archs() {
        assert_eq!(calc_smem_target_cfg(boot0(0x164), 0, 32, 128, 1, 1, 0), 9);
        assert_eq!(calc_smem_target_cfg(boot0(0x192), 0, 32, 128, 1, 1, 0), 17);
        assert_eq!(calc_smem_target_cfg(boot0(0x180), 0, 32, 128, 1, 1, 0), 17);

        assert_eq!(calc_smem_target_cfg(boot0(0x192), 0, 32, 128, 1, 1, 1), 1);
        assert_eq!(calc_smem_target_cfg(boot0(0x192), 40_000, 32, 128, 1, 1, 2), 17);
        assert_eq!(calc_smem_target_cfg(boot0(0x180), 0, 32, 128, 1, 1, 6), 58);
        assert_eq!(calc_smem_target_cfg(boot0(0x170), 0, 32, 128, 1, 1, 6), 42);

        assert_eq!(calc_smem_target_cfg(boot0(0x192), 16_384, 32, 256, 1, 1, 0), 26);
        assert_eq!(calc_smem_target_cfg(boot0(0x192), 16_384, 64, 256, 1, 1, 0), 17);
        assert_eq!(calc_smem_target_cfg(boot0(0x180), 32_768, 32, 256, 1, 1, 0), 58);
        assert_eq!(calc_smem_target_cfg(boot0(0x1B0), 4096, 0, 0, 0, 0, 0), 26);
    }

    #[test]
    fn pack_launch_regs_matches_c() {
        assert_eq!(pack_launch_regs(64, 0, -1, 102_400, 0), 64 | (1 << 8));
        assert_eq!(pack_launch_regs(0x1ff, 25, -1, 102_400, 0), 0xff | (16 << 8));
        assert_eq!(pack_launch_regs(32, 2, 0, 102_400, 0), 32 | (2 << 8) | (1 << 13));
        assert_eq!(pack_launch_regs(32, 2, 0, 102_400, 12_000), 32 | (2 << 8) | (3 << 13));
        assert_eq!(pack_launch_regs(48, 4, 100, 102_400, 0), 48 | (4 << 8) | (6 << 13));
    }
}
