//! Panic-free `no_std` NVIDIA MMU v2 (Turing..Blackwell, 4..480 GiB VRAM)
//! VA index calculation, 4 KiB PT0 contiguous/PFN scatter-gather fill/clear,
//! and 2 MiB contiguous sysmem PFN run detection.

use super::mmu_pte::{gcl_mmu_pte_sys, gcl_mmu_pte_sys_cached, gcl_mmu_pte_vid};

pub const GCL_MMU_PT0_ENTRIES: u32 = 512;
pub const GCL_MMU_PDE0_ENTRIES: u32 = 256;
pub const GCL_MMU_BIG_PDE1_COUNT: u32 = 504;
pub const GCL_MMU_BIG_MAX_PAGES: u64 = (GCL_MMU_BIG_PDE1_COUNT as u64)
    * (GCL_MMU_PDE0_ENTRIES as u64)
    * (GCL_MMU_PT0_ENTRIES as u64);

pub const GCL_MMU_TARGET_CLEAR: u32 = 0;
pub const GCL_MMU_TARGET_VID: u32 = 1;
pub const GCL_MMU_TARGET_SYS: u32 = 2;

pub const GCL_MMU_FLAG_CACHED: u32 = 1;

/// Compute `(pde1, pde0, pt0_slot)` indices for a 4 KiB page offset within the
/// Big VA arena (`0..GCL_MMU_BIG_MAX_PAGES`).
///
/// Returns `1` on success, `0` if `va_4k_page` is out of bounds or any output
/// pointer is null/unaligned.
///
/// # Safety
/// Non-null `out_p1`, `out_p0`, and `out_slot` must be valid, aligned `u32` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_mmu_va_indices(
    va_4k_page: u64,
    out_p1: *mut u32,
    out_p0: *mut u32,
    out_slot: *mut u32,
) -> u32 {
    if out_p1.is_null()
        || !out_p1.is_aligned()
        || out_p0.is_null()
        || !out_p0.is_aligned()
        || out_slot.is_null()
        || !out_slot.is_aligned()
    {
        return 0;
    }
    if va_4k_page >= GCL_MMU_BIG_MAX_PAGES {
        return 0;
    }
    let pt_abs = va_4k_page >> 9;
    let p1 = (pt_abs >> 8) as u32;
    let p0 = (pt_abs & 0xff) as u32;
    let slot = (va_4k_page & 0x1ff) as u32;
    unsafe {
        out_p1.write(p1);
        out_p0.write(p0);
        out_slot.write(slot);
    }
    1
}

/// Fill `count` contiguous 4 KiB PTEs in `pt0_base[slot_start..slot_start+count]`,
/// or clear them to `0` when `pa_start == 0 && target == GCL_MMU_TARGET_CLEAR`.
///
/// `target`:
/// - `0` (`GCL_MMU_TARGET_CLEAR`): clear PTEs to `0` (requires `pa_start == 0`)
/// - `1` (`GCL_MMU_TARGET_VID`): local VRAM PTEs (`gcl_mmu_pte_vid`)
/// - `2` (`GCL_MMU_TARGET_SYS`): system memory PTEs (`gcl_mmu_pte_sys` or
///   `gcl_mmu_pte_sys_cached` when `aperture_flags & GCL_MMU_FLAG_CACHED != 0`)
///
/// Returns the number of PTE entries written (`count`), or `0` on invalid arguments
/// or out-of-bounds `(slot_start, count)`.
///
/// # Safety
/// `pt0_base` must point to a valid, 8-byte aligned array of at least 512 `u64` PTEs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_mmu_fill_pt0_contig(
    pt0_base: *mut u64,
    slot_start: u32,
    count: u32,
    pa_start: u64,
    target: u32,
    aperture_flags: u32,
) -> u32 {
    if pt0_base.is_null() || !pt0_base.is_aligned() || count == 0 {
        return 0;
    }
    match slot_start.checked_add(count) {
        Some(end) if end <= GCL_MMU_PT0_ENTRIES => {}
        _ => return 0,
    }

    if target == GCL_MMU_TARGET_CLEAR {
        if pa_start != 0 {
            return 0;
        }
        let mut k = 0u32;
        while k < count {
            unsafe {
                pt0_base.add((slot_start + k) as usize).write(0u64);
            }
            k += 1;
        }
        return count;
    }

    if target != GCL_MMU_TARGET_VID && target != GCL_MMU_TARGET_SYS {
        return 0;
    }

    let last_off = ((count - 1) as u64) << 12;
    if pa_start.checked_add(last_off).is_none() {
        return 0;
    }

    let cached = (aperture_flags & GCL_MMU_FLAG_CACHED) != 0;
    let mut k = 0u32;
    while k < count {
        let pa = pa_start + ((k as u64) << 12);
        let pte = if target == GCL_MMU_TARGET_VID {
            gcl_mmu_pte_vid(pa)
        } else if cached {
            gcl_mmu_pte_sys_cached(pa)
        } else {
            gcl_mmu_pte_sys(pa)
        };
        unsafe {
            pt0_base.add((slot_start + k) as usize).write(pte);
        }
        k += 1;
    }
    count
}

/// Fill `count` scatter-gather sysmem 4 KiB PTEs in `pt0_base[slot_start..slot_start+count]`
/// from `pfns[pfn_offset..pfn_offset+count]`.
///
/// Uses `gcl_mmu_pte_sys_cached` when `(aperture_flags & GCL_MMU_FLAG_CACHED) != 0`,
/// otherwise `gcl_mmu_pte_sys`.
///
/// Returns `count` on success, or `0` on invalid arguments / out-of-bounds.
///
/// # Safety
/// - `pt0_base` must point to a valid, 8-byte aligned array of at least 512 `u64` PTEs.
/// - `pfns` must point to a valid, 8-byte aligned array with at least `pfn_offset + count` entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_mmu_fill_pt0_pfns(
    pt0_base: *mut u64,
    slot_start: u32,
    count: u32,
    pfns: *const u64,
    pfn_offset: usize,
    aperture_flags: u32,
) -> u32 {
    if pt0_base.is_null()
        || !pt0_base.is_aligned()
        || pfns.is_null()
        || !pfns.is_aligned()
        || count == 0
    {
        return 0;
    }
    match slot_start.checked_add(count) {
        Some(end) if end <= GCL_MMU_PT0_ENTRIES => {}
        _ => return 0,
    }
    if pfn_offset.checked_add(count as usize).is_none() {
        return 0;
    }
    let mut chk = 0u32;
    while chk < count {
        let pfn = unsafe { pfns.add(pfn_offset + (chk as usize)).read() };
        if (pfn >> 52) != 0 {
            return 0;
        }
        chk += 1;
    }

    let cached = (aperture_flags & GCL_MMU_FLAG_CACHED) != 0;
    let mut k = 0u32;
    while k < count {
        let pfn = unsafe { pfns.add(pfn_offset + (k as usize)).read() };
        let pa = pfn << 12;
        let pte = if cached {
            gcl_mmu_pte_sys_cached(pa)
        } else {
            gcl_mmu_pte_sys(pa)
        };
        unsafe {
            pt0_base.add((slot_start + k) as usize).write(pte);
        }
        k += 1;
    }
    count
}

/// Return `1` iff 512 consecutive 4 KiB PFNs starting at `pfns[offset]` are
/// 2 MiB-aligned (`(pfns[offset] & 0x1FF) == 0`) and strictly contiguous
/// (`pfns[offset + k] == pfns[offset] + k` for all `k in 0..512`).
///
/// Returns `0` otherwise (including null/unaligned pointer or overflow).
///
/// # Safety
/// Non-null `pfns` must point to a valid, 8-byte aligned array with at least `offset + 512` entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_mmu_pfn_run_is_2m_contig(pfns: *const u64, offset: usize) -> u32 {
    if pfns.is_null() || !pfns.is_aligned() {
        return 0;
    }
    if offset.checked_add(GCL_MMU_PT0_ENTRIES as usize).is_none() {
        return 0;
    }
    let base = unsafe { pfns.add(offset).read() };
    if (base & 0x1ff) != 0 {
        return 0;
    }
    if base.checked_add((GCL_MMU_PT0_ENTRIES - 1) as u64).is_none() {
        return 0;
    }
    let mut k = 1usize;
    while k < (GCL_MMU_PT0_ENTRIES as usize) {
        let pfn = unsafe { pfns.add(offset + k).read() };
        if pfn != base + (k as u64) {
            return 0;
        }
        k += 1;
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn va_indices_exact_and_bounds() {
        let mut p1 = 0u32;
        let mut p0 = 0u32;
        let mut slot = 0u32;

        unsafe {
            assert_eq!(gcl_rs_mmu_va_indices(0, &mut p1, &mut p0, &mut slot), 1);
            assert_eq!((p1, p0, slot), (0, 0, 0));

            assert_eq!(gcl_rs_mmu_va_indices(511, &mut p1, &mut p0, &mut slot), 1);
            assert_eq!((p1, p0, slot), (0, 0, 511));

            assert_eq!(gcl_rs_mmu_va_indices(512, &mut p1, &mut p0, &mut slot), 1);
            assert_eq!((p1, p0, slot), (0, 1, 0));

            // 1 PDE1 = 256 PDE0 = 131072 4K pages (512 MiB)
            let page = 3u64 * 256 * 512 + 17 * 512 + 42;
            assert_eq!(gcl_rs_mmu_va_indices(page, &mut p1, &mut p0, &mut slot), 1);
            assert_eq!((p1, p0, slot), (3, 17, 42));

            // Max valid page
            assert_eq!(
                gcl_rs_mmu_va_indices(GCL_MMU_BIG_MAX_PAGES - 1, &mut p1, &mut p0, &mut slot),
                1
            );
            assert_eq!((p1, p0, slot), (503, 255, 511));

            // Out of bounds
            assert_eq!(
                gcl_rs_mmu_va_indices(GCL_MMU_BIG_MAX_PAGES, &mut p1, &mut p0, &mut slot),
                0
            );
            assert_eq!(gcl_rs_mmu_va_indices(u64::MAX, &mut p1, &mut p0, &mut slot), 0);
        }
    }

    #[test]
    fn fill_pt0_contig_vid_sys_and_clear() {
        let mut pt = [0xDEAD_BEEFu64; 512];
        let pa_vid = 0x0000_0005_0020_0000u64;

        unsafe {
            assert_eq!(
                gcl_rs_mmu_fill_pt0_contig(pt.as_mut_ptr(), 10, 4, pa_vid, GCL_MMU_TARGET_VID, 0),
                4
            );
            assert_eq!(pt[9], 0xDEAD_BEEF);
            for k in 0..4usize {
                assert_eq!(pt[10 + k], gcl_mmu_pte_vid(pa_vid + ((k as u64) << 12)));
            }
            assert_eq!(pt[14], 0xDEAD_BEEF);

            // Sysmem uncached vs cached
            let pa_sys = 0x0000_0001_8000_0000u64;
            assert_eq!(
                gcl_rs_mmu_fill_pt0_contig(pt.as_mut_ptr(), 20, 3, pa_sys, GCL_MMU_TARGET_SYS, 0),
                3
            );
            for k in 0..3usize {
                assert_eq!(pt[20 + k], gcl_mmu_pte_sys(pa_sys + ((k as u64) << 12)));
            }
            assert_eq!(
                gcl_rs_mmu_fill_pt0_contig(
                    pt.as_mut_ptr(),
                    30,
                    3,
                    pa_sys,
                    GCL_MMU_TARGET_SYS,
                    GCL_MMU_FLAG_CACHED
                ),
                3
            );
            for k in 0..3usize {
                assert_eq!(
                    pt[30 + k],
                    gcl_mmu_pte_sys_cached(pa_sys + ((k as u64) << 12))
                );
            }

            // Clear mode (pa_start == 0 && target == 0)
            assert_eq!(
                gcl_rs_mmu_fill_pt0_contig(pt.as_mut_ptr(), 10, 4, 0, GCL_MMU_TARGET_CLEAR, 0),
                4
            );
            for k in 0..4usize {
                assert_eq!(pt[10 + k], 0);
            }
            // Reject non-zero PA in clear mode
            assert_eq!(
                gcl_rs_mmu_fill_pt0_contig(pt.as_mut_ptr(), 10, 4, 0x1000, GCL_MMU_TARGET_CLEAR, 0),
                0
            );
            // Reject out-of-bounds slot+count
            assert_eq!(
                gcl_rs_mmu_fill_pt0_contig(pt.as_mut_ptr(), 510, 3, pa_vid, GCL_MMU_TARGET_VID, 0),
                0
            );
            assert_eq!(
                gcl_rs_mmu_fill_pt0_contig(pt.as_mut_ptr(), 0, 0, pa_vid, GCL_MMU_TARGET_VID, 0),
                0
            );
            // Reject invalid target
            assert_eq!(
                gcl_rs_mmu_fill_pt0_contig(pt.as_mut_ptr(), 0, 1, pa_vid, 99, 0),
                0
            );
        }
    }

    #[test]
    fn fill_pt0_contig_480_gib_pa_range() {
        let mut pt = [0u64; 512];
        // 480 GiB - 2 MiB (high VRAM PA on Blackwell/datacenter GPUs)
        let pa_480g = (480u64 << 30) - (2u64 << 20);
        unsafe {
            assert_eq!(
                gcl_rs_mmu_fill_pt0_contig(
                    pt.as_mut_ptr(),
                    0,
                    512,
                    pa_480g,
                    GCL_MMU_TARGET_VID,
                    0
                ),
                512
            );
            assert_eq!(pt[0], gcl_mmu_pte_vid(pa_480g));
            assert_eq!(pt[511], gcl_mmu_pte_vid(pa_480g + (511u64 << 12)));
            // Upper address bits [38:37] must be encoded in PTE bits [37:36]
            assert_ne!((pt[511] >> 36) & 0xf, 0);
        }
    }

    #[test]
    fn fill_pt0_pfns_scatter_gather() {
        let pfns: [u64; 6] = [
            0x100,
            0x12345,
            0x20000,
            0x0780_0000, // 480 GiB PFN
            0x555,
            0x999,
        ];
        let mut pt = [0xCAFEu64; 512];

        unsafe {
            assert_eq!(
                gcl_rs_mmu_fill_pt0_pfns(pt.as_mut_ptr(), 5, 4, pfns.as_ptr(), 1, 0),
                4
            );
            assert_eq!(pt[4], 0xCAFE);
            for k in 0..4usize {
                assert_eq!(pt[5 + k], gcl_mmu_pte_sys(pfns[1 + k] << 12));
            }
            assert_eq!(pt[9], 0xCAFE);

            // Cached sysmem
            assert_eq!(
                gcl_rs_mmu_fill_pt0_pfns(
                    pt.as_mut_ptr(),
                    508,
                    4,
                    pfns.as_ptr(),
                    2,
                    GCL_MMU_FLAG_CACHED
                ),
                4
            );
            for k in 0..4usize {
                assert_eq!(pt[508 + k], gcl_mmu_pte_sys_cached(pfns[2 + k] << 12));
            }

            // Out-of-bounds
            assert_eq!(
                gcl_rs_mmu_fill_pt0_pfns(pt.as_mut_ptr(), 509, 4, pfns.as_ptr(), 0, 0),
                0
            );
            assert_eq!(
                gcl_rs_mmu_fill_pt0_pfns(pt.as_mut_ptr(), 0, 0, pfns.as_ptr(), 0, 0),
                0
            );
        }
    }

    #[test]
    fn pfn_run_is_2m_contig_cases() {
        let mut pfns = [0u64; 520];
        // Aligned 2 MiB base at offset 4 (PFN 0x40000 = 1 GiB)
        let base = 0x40000u64;
        for k in 0..512usize {
            pfns[4 + k] = base + (k as u64);
        }

        unsafe {
            // Positive: exact 2 MiB-aligned contiguous run
            assert_eq!(gcl_rs_mmu_pfn_run_is_2m_contig(pfns.as_ptr(), 4), 1);

            // High PA (480 GiB aligned: 480 GiB / 4 KiB = 0x0780_0000)
            let base_480g = (480u64 << 30) >> 12;
            for k in 0..512usize {
                pfns[4 + k] = base_480g + (k as u64);
            }
            assert_eq!(gcl_rs_mmu_pfn_run_is_2m_contig(pfns.as_ptr(), 4), 1);

            // Negative: discontiguous last element
            pfns[4 + 511] += 1;
            assert_eq!(gcl_rs_mmu_pfn_run_is_2m_contig(pfns.as_ptr(), 4), 0);

            // Negative: discontiguous middle element
            pfns[4 + 511] = base_480g + 511;
            pfns[4 + 256] = base_480g + 999;
            assert_eq!(gcl_rs_mmu_pfn_run_is_2m_contig(pfns.as_ptr(), 4), 0);

            // Negative: misaligned base (contiguous, but not 2 MiB aligned)
            for k in 0..512usize {
                pfns[4 + k] = (base + 1) + (k as u64);
            }
            assert_eq!(gcl_rs_mmu_pfn_run_is_2m_contig(pfns.as_ptr(), 4), 0);

            // Negative: offset overflow
            assert_eq!(gcl_rs_mmu_pfn_run_is_2m_contig(pfns.as_ptr(), usize::MAX), 0);
        }
    }

    #[test]
    fn ffi_null_safety() {
        let mut p1 = 0u32;
        let mut p0 = 0u32;
        let mut slot = 0u32;
        let mut pt = [0u64; 512];
        let pfns = [0u64; 512];

        unsafe {
            assert_eq!(
                gcl_rs_mmu_va_indices(0, core::ptr::null_mut(), &mut p0, &mut slot),
                0
            );
            assert_eq!(
                gcl_rs_mmu_va_indices(0, &mut p1, core::ptr::null_mut(), &mut slot),
                0
            );
            assert_eq!(
                gcl_rs_mmu_va_indices(0, &mut p1, &mut p0, core::ptr::null_mut()),
                0
            );
            assert_eq!(
                gcl_rs_mmu_fill_pt0_contig(core::ptr::null_mut(), 0, 1, 0, 0, 0),
                0
            );
            assert_eq!(
                gcl_rs_mmu_fill_pt0_pfns(core::ptr::null_mut(), 0, 1, pfns.as_ptr(), 0, 0),
                0
            );
            assert_eq!(
                gcl_rs_mmu_fill_pt0_pfns(pt.as_mut_ptr(), 0, 1, core::ptr::null(), 0, 0),
                0
            );
            assert_eq!(gcl_rs_mmu_pfn_run_is_2m_contig(core::ptr::null(), 0), 0);
        }
    }
}
