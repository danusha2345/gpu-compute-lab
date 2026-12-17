// SPDX-License-Identifier: GPL-2.0-only
//! A single private writable SYS leaf alternates between two pinned frames.
//! All MMIO remains with the lock owner. No address supplied by a client.
//! Register fields: NVIDIA 535.113.01, turing/tu102/dev_vm.h 102..118.
//! GA102 VFN invalidate, one PDB, all VAs (Linux v7.3 vmmtu102.c).
use super::*;

pub(super) const SPARE: usize = 16;
const ORIGINAL: usize = 12;
const CMD: u64 = (1 << 31) | 1;

pub(super) fn active(group: usize) -> usize {
    if group & 1 == 0 { ORIGINAL } else { SPARE }
}

fn plan(dma: u64, old: u64, step: u32, done: u32, ack: u32) -> Option<[u64; 4]> {
    let jobs = match step {
        30 => 4,
        31 => 16,
        32 => 1040,
        _ => return None,
    };
    if done == 0
        || done >= jobs
        || done & 1 != 0
        || ack != done / 2 - 1
        || dma == 0
        || !dma.is_multiple_of(PAGE)
        || dma > (1 << 47) - 17 * PAGE
    {
        return None;
    }
    let frame = |group| dma + (active(group) as u64) * PAGE;
    let group = ack as usize;
    if mmu::decode_pte(old)? != (frame(group), Sys, ReadWrite, false) {
        return None;
    }
    let next = mmu::pte(frame(group + 1), Sys, ReadWrite, false)?;
    // The aligned PDB number starts at bit 4. SYS aperture is bit 1.
    // Upper address bits must not be discarded on high IOVAs.
    let [lo, hi, cmd] = sys_invalidate(dma, 17)?;
    Some([next, lo, hi, cmd])
}

fn sys_invalidate(dma: u64, pages: u64) -> Option<[u64; 3]> {
    if dma == 0
        || !dma.is_multiple_of(PAGE)
        || dma > (1u64 << 47).checked_sub(pages.checked_mul(PAGE)?)?
    {
        return None;
    }
    let number = dma >> 12;
    Some([((number & 0x0fff_ffff) << 4) | 2, number >> 28, CMD])
}

/// # Safety
/// Caller owns three aligned, writable u64 words. This profile uses a
/// 43-page image with the actual SYS PDB at page zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gr_tlb_plan(dma: u64, bytes: usize, out: *mut u64) -> i32 {
    if out.is_null() || !out.is_aligned() || bytes != 43 * PAGE as usize {
        return -22;
    }
    let Some(words) = sys_invalidate(dma, 43) else {
        return -22;
    };
    unsafe { out.cast::<[u64; 3]>().write(words) };
    0
}

/// # Safety
/// Caller owns a writable, aligned array of four u64s, and has checked
/// GET/PUT, completion, both page contents, mapping and the device lease.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_ce_tlb_plan(
    dma: u64,
    old: u64,
    step: u32,
    done: u32,
    ack: u32,
    out: *mut u64,
) -> i32 {
    if out.is_null() || !out.is_aligned() {
        return -22;
    }
    let Some(v) = plan(dma, old, step, done, ack) else {
        return -116;
    };
    // SAFETY: the C side provides one dedicated output array.
    unsafe { out.cast::<[u64; 4]>().write(v) };
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gr_private_pdb_has_exact_extent_and_preserves_high_bits() {
        let bytes = 43 * PAGE as usize;
        let last = (1 << 47) - 43 * PAGE;
        for dma in [PAGE, 0xffff_fff000, 1 << 40, last] {
            let mut out = [0; 3];
            assert_eq!(unsafe { gcl_gr_tlb_plan(dma, bytes, out.as_mut_ptr()) }, 0);
            let [lo, hi, cmd] = out;
            assert_eq!((hi << 40) | ((lo & !15) << 8), dma);
            assert_eq!((lo & 15, cmd), (2, 0x80000001));
        }
        for (dma, len) in [
            (0, bytes),
            (1, bytes),
            (last + PAGE, bytes),
            (PAGE, bytes - 1),
            (PAGE, bytes + 1),
        ] {
            let mut out = [9; 3];
            assert_eq!(unsafe { gcl_gr_tlb_plan(dma, len, out.as_mut_ptr()) }, -22);
            assert_eq!(out, [9; 3]);
        }
    }

    fn leaf(dma: u64, page: u64) -> u64 {
        0x0600_0000_0000_008d | ((dma + page * PAGE) >> 4)
    }
    #[test]
    fn only_the_selected_coherent_sys_pdb_is_targeted() {
        for dma in [
            0x1000,
            0xffff_fff000,
            1 << 40,
            0x1234_5670_0000,
            (1 << 47) - 17 * PAGE,
        ] {
            for group in 0..519 {
                let (old, new) = if group % 2 == 0 { (12, 16) } else { (16, 12) };
                let [entry, lo, hi, command] =
                    plan(dma, leaf(dma, old), 32, 2 * (group + 1), group).unwrap();
                assert_eq!(command, 0x8000_0001);
                assert_eq!(lo & 15, 2);
                assert_eq!((hi << 40) | ((lo & !15) << 8), dma);
                assert_eq!(entry, leaf(dma, new));
            }
        }
    }

    #[test]
    fn no_replay_skip_wrong_page_or_post_final_update() {
        let d = 0x1234_5670_0000;
        for (step, done, ack) in [
            (29, 2, 0),
            (33, 2, 0),
            (30, 0, 0),
            (31, 3, 0),
            (30, 4, 1),
            (31, 16, 7),
            (32, 1040, 519),
            (32, 2, 1),
            (32, 4, 0),
            (32, 6, 0),
            (32, u32::MAX, 0),
        ] {
            assert!(plan(d, leaf(d, 12), step, done, ack).is_none());
        }
        for old in [
            0,
            leaf(d, 16),
            leaf(d, 13),
            leaf(d, 12) ^ 0x40,
            leaf(d, 12) ^ 4,
        ] {
            let mut out = [u64::MAX; 4];
            let rc = unsafe { gcl_ce_tlb_plan(d, old, 30, 2, 0, out.as_mut_ptr()) };
            assert!(rc < 0);
            assert_eq!(out, [u64::MAX; 4]);
        }
        for bad in [0, 1, (1 << 47) - 16 * PAGE, u64::MAX] {
            assert!(plan(bad, leaf(d, 12), 30, 2, 0).is_none());
        }
    }
}
