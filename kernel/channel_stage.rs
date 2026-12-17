// SPDX-License-Identifier: GPL-2.0-only
//! Unpublished C56F/C7B5 drafts. One private coherent mapping per context.
use super::{ce, expected_words};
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

fn pattern(slot: u32, word: usize) -> u64 {
    0x7142_31d5_0000_0000 ^ (u64::from(slot) << 32) ^ (word as u64 * 0x9e37_79b9)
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
        let word = pattern(slot, i);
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
        if u64::from_le(m[PUSH][i]) != packet
            || u64::from_le(m[RING][i]) != if i == 0 { fifo } else { 0 }
            || m[SEM][i] != 0
            || m[USERD][i] != 0
            || u64::from_le(m[SRC][i]) != pattern(slot, i)
            || u64::from_le(m[DST][i]) != !pattern(slot, i)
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
