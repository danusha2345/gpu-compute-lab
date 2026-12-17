// SPDX-License-Identifier: GPL-2.0-only
//! Unpublished C56F/C7B5 drafts. One private coherent mapping per context.
use super::ce;
use crate::{
    gpfifo,
    nv_mmu::{self as mmu, Access::*, Aperture::Sys, PAGE},
};
const WORDS: usize = 512;
pub(crate) const PAGES: usize = 11;
const LEN: usize = PAGES * PAGE as usize;
const RING: usize = 5;
const PUSH: usize = 6;
const SEM: usize = 7;
const SRC: usize = 8;
const DST: usize = 9;
const USERD: usize = 10;
const VA: u64 = 0x80_4020_0000;
type Image = [[u64; WORDS]; PAGES];
const _: () = assert!(size_of::<Image>() == LEN);

// Distinguish the same slot reused at a different DMA base. The 35-bit
// page number, 5-bit slot and 9-bit word index are disjoint. The odd
// multiplier and rotation preserve uniqueness. An IOVA is only local to
// its device, so this is not a cross-device transfer identifier.
fn pattern(base: u64, slot: u32, word: usize) -> u64 {
    let key = ((base / PAGE) << 14) | (u64::from(slot) << 9) | word as u64;
    0x7142_31d5_0000_0000 ^ key.wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(23)
}

// Independent of the packet builder. Both replay paths verify every word.
pub(super) fn expected_words(
    src: u64,
    dst: u64,
    sem: u64,
    len: u32,
    tag: u32,
) -> [u32; ce::DWORDS] {
    [
        0x20018000,
        0xc7b5,
        0x20048100,
        (src >> 32) as u32,
        src as u32,
        (dst >> 32) as u32,
        dst as u32,
        0x20018106,
        len,
        0x200180c0,
        0x186,
        0x20038090,
        (sem >> 32) as u32,
        sem as u32,
        tag,
        0x200180c0,
        12,
    ]
}

// Same VA in all spaces, disjoint backing. Every mapped leaf has a guard
// on each side. USERD stays outside this tree and PUT remains zero.
fn build(m: &mut Image, base: u64, slot: u32) -> Option<()> {
    for page in m.iter_mut() {
        page.fill(0);
    }
    let path = mmu::path(VA)?;
    for level in 0..4 {
        let next = base + (level + 1) as u64 * PAGE;
        *m.get_mut(level)?.get_mut(*path.get(level)?)? = mmu::pde(next, Sys)?.to_le();
    }
    let va = |p: usize| VA + (1 + 2 * (p - RING)) as u64 * PAGE;
    for page in RING..=DST {
        let entry = mmu::path(va(page))?[4];
        let access = if page == SEM || page == DST {
            ReadWrite
        } else {
            ReadOnly
        };
        *m[4].get_mut(entry)? = mmu::pte(base + page as u64 * PAGE, Sys, access, false)?.to_le();
    }
    let words = ce::packet(va(SRC), va(DST), va(SEM), 4096, slot + 1)?;
    for (out, pair) in m[PUSH].iter_mut().zip(words.chunks(2)) {
        let lo = u64::from(*pair.first()?);
        let hi = u64::from(pair.get(1).copied().unwrap_or(0));
        *out = (lo | hi << 32).to_le();
    }
    m[RING][0] = gpfifo::encode(va(PUSH), (words.len() * 4) as u32, false)?.to_le();
    for i in 0..WORDS {
        let word = pattern(base, slot, i);
        m[SRC][i] = word.to_le();
        m[DST][i] = (!word).to_le();
    }
    Some(())
}

// Scan every word for extra mappings. Never follow a pointer from a PTE.
fn verify(m: &Image, base: u64, slot: u32) -> Option<()> {
    for (level, page) in m[..4].iter().enumerate() {
        let mut count = 0;
        for (index, &raw) in page.iter().enumerate().filter(|(_, x)| **x != 0) {
            let expected = base + (level + 1) as u64 * PAGE;
            if index != *mmu::path(VA)?.get(level)?
                || mmu::decode_pde(u64::from_le(raw))? != (expected, Sys)
            {
                return None;
            }
            count += 1;
        }
        if count != 1 {
            return None;
        }
    }
    for (index, &entry) in m[4].iter().enumerate() {
        if !(1..=9).contains(&index) || index % 2 == 0 {
            if entry != 0 {
                return None;
            }
            continue;
        }
        let expected = base + (RING + index / 2) as u64 * PAGE;
        let perm = if index == 5 || index == 9 {
            ReadWrite
        } else {
            ReadOnly
        };
        if mmu::decode_pte(u64::from_le(entry))? != (expected, Sys, perm, false) {
            return None;
        }
    }
    let pb = expected_words(VA + 7 * PAGE, VA + 9 * PAGE, VA + 5 * PAGE, 4096, slot + 1);
    let fifo = (VA + 3 * PAGE) | ((pb.len() as u64) << 42);
    for i in 0..WORDS {
        let word = |n: usize| u64::from(pb.get(n).copied().unwrap_or(0));
        let packet = word(2 * i) | (word(2 * i + 1) << 32);
        let expected = pattern(base, slot, i);
        if u64::from_le(m[PUSH][i]) != packet
            || u64::from_le(m[RING][i]) != if i == 0 { fifo } else { 0 }
            || m[SEM][i] != 0
            || m[USERD][i] != 0
            || u64::from_le(m[SRC][i]) != expected
            || u64::from_le(m[DST][i]) != !expected
        {
            return None;
        }
    }
    Some(())
}

/// # Safety
/// Caller owns one initialized CPU mapping of exactly LEN bytes, held
/// exclusively during both operations. No DMA address has been published.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_channel_stage(
    mem: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    slot: u32,
    prepare: u32,
) -> i32 {
    if mem.is_null()
        || !mem.cast::<Image>().is_aligned()
        || len != LEN
        || mem.addr().checked_add(LEN).is_none()
        || slot >= 32
        || prepare > 1
        || dma == 0
        || !dma.is_multiple_of(PAGE)
        || mask >= 1 << 47
        || mask & (mask + 1) != 0
        || dma.checked_add(LEN as u64 - 1).is_none_or(|end| end > mask)
    {
        return -22;
    }
    // SAFETY: the unique reference ends before the read-only verification.
    if prepare == 1 && build(unsafe { &mut *mem.cast::<Image>() }, dma, slot).is_none() {
        return -22;
    }
    if verify(unsafe { &*mem.cast::<Image>() }, dma, slot).is_none() {
        return -84;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: u64 = 0x1234_5670_0000;
    const MASK: u64 = (1 << 47) - 1;
    fn call(m: &mut Image, base: u64, slot: u32, prepare: u32) -> i32 {
        unsafe { gcl_channel_stage(m.as_mut_ptr().cast(), LEN, base, MASK, slot, prepare) }
    }

    // Independent wire values for the fixed probe. NVIDIA 535.113.01
    // uvm_volta_mmu.c, uvm_turing_mmu.c, clc56f.h and clc7b5.h.
    // Exercise bit 46 of the IOVA and bit 39 of the GPU VA together.
    #[test]
    fn last_47_bit_allocation_matches_ga102_wire_layout() {
        let mut m = Box::new([[u64::MAX; WORDS]; PAGES]);
        let base = (1u64 << 47) - 11 * 4096;
        assert_eq!(call(&mut m, base, 31, 1), 0);
        let addr = |page: u64| ((base >> 12) + page) << 8;
        // VA 0x80_4020_0000, small half of the 128-bit dual PDE.
        for (page, index) in [0, 2, 2, 3].into_iter().enumerate() {
            assert_eq!(u64::from_le(m[page][index]), addr(page as u64 + 1) | 0x0c);
        }
        assert_eq!(m[3][2], 0);
        for (i, &raw) in m[4].iter().enumerate() {
            let flags = match i {
                1 | 3 | 7 => 0x0600_0000_0000_00cd, // read-only SYS
                5 | 9 => 0x0600_0000_0000_008d,     // writable SYS
                _ => {
                    assert_eq!(raw, 0);
                    continue;
                }
            };
            assert_eq!(u64::from_le(raw), addr(5 + (i / 2) as u64) | flags);
        }
        // C56F GET and LENGTH=17, followed by C7B5 method/data pairs.
        assert_eq!(u64::from_le(m[5][0]), 0x0000_4480_4020_3000);
        let push = [
            0x0000_c7b5_2001_8000, // SET_OBJECT
            0x0000_0080_2004_8100, // OFFSET_IN_UPPER
            0x0000_0080_4020_7000, // source low, destination high
            0x2001_8106_4020_9000, // destination low, LINE_LENGTH_IN
            0x2001_80c0_0000_1000, // 4096 bytes, LAUNCH_DMA
            0x2003_8090_0000_0186, // pitch copy + SYS flush, SET_SEMAPHORE_A
            0x4020_5000_0000_0080, // semaphore VA
            0x2001_80c0_0000_0020, // payload 32, LAUNCH_DMA
            0x0000_0000_0000_000c, // one-word release + SYS flush, padding
        ];
        assert_eq!(m[6][..push.len()], push.map(u64::to_le));
        assert_eq!(call(&mut m, base + 4096, 31, 1), -22);
        assert_eq!(call(&mut m, base, 31, 0), 0);
    }

    #[test]
    fn same_slot_cannot_reuse_payload_from_another_dma_allocation() {
        let mut a = Box::new([[0; WORDS]; PAGES]);
        let mut b = a.clone();
        let other = BASE + LEN as u64;
        assert_eq!(call(&mut a, BASE, 0, 1), 0);
        assert_eq!(call(&mut b, other, 0, 1), 0);
        for page in [SRC, DST] {
            std::mem::swap(&mut a[page], &mut b[page]);
            assert_eq!(call(&mut a, BASE, 0, 0), -84);
            assert_eq!(call(&mut b, other, 0, 0), -84);
            std::mem::swap(&mut a[page], &mut b[page]);
        }
    }

    #[test]
    fn identical_virtual_ranges_resolve_to_distinct_sys_pages() {
        let mut a = Box::new([[0; WORDS]; PAGES]);
        let mut b = a.clone();
        let other = BASE + LEN as u64;
        assert_eq!(call(&mut a, BASE, 0, 1), 0);
        assert_eq!(call(&mut b, other, 31, 1), 0);
        assert_eq!(a[RING], b[RING]);
        for i in [1, 3, 5, 7, 9] {
            assert_ne!(a[4][i], b[4][i]);
        }
        assert_ne!(a[PUSH], b[PUSH]);
        assert_ne!(call(&mut b, BASE, 31, 0), 0);
        assert_ne!(call(&mut b, other, 0, 0), 0);
        assert_eq!(call(&mut b, other, 31, 0), 0);
    }
    #[test]
    fn rejects_stray_mappings_and_changed_payload_without_repair() {
        let mut m = Box::new([[0; WORDS]; PAGES]);
        assert_eq!(call(&mut m, BASE, 7, 1), 0);
        let snapshot = m.clone();
        for p in 0..PAGES {
            for i in [0, 1, 5, 7, 9, 17, 511] {
                m[p][i] ^= 1;
                assert_eq!(call(&mut m, BASE, 7, 0), -84);
                assert_eq!(m[p][i], snapshot[p][i] ^ 1);
                m[p][i] ^= 1;
            }
        }
        for base in [0, BASE + 1, MASK + 1 - PAGE, u64::MAX - PAGE + 1] {
            assert_eq!(call(&mut m, base, 7, 1), -22);
        }
        assert_eq!(call(&mut m, BASE, 32, 1), -22);
        assert_eq!(call(&mut m, BASE, 7, 2), -22);
        assert_eq!(m, snapshot);
    }
}
