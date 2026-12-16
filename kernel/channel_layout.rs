// SPDX-License-Identifier: GPL-2.0-only
//! Virtual extents for one GA10x diagnostic channel. The mapping owner
//! separately checks backing, permissions and lifetime before publication.
use super::{DEPTH, plan};
use crate::nv_mmu::PAGE;

const LIMIT: u64 = 1 << 40; // GPFIFO and CE profile, exclusive
const DATA: u64 = 2 * PAGE;
const SIZES: [u64; 5] = [PAGE, DEPTH as u64 * PAGE, PAGE, DATA, DATA];
const INVALID: i32 = -22;
const OVERFLOW: i32 = -75;
const WORD: u64 = 4;

// Every transfer has one guard word on each side. The guard words of
// neighbouring slots must be distinct even when both slots are in flight.
const _: () = {
    assert!(DEPTH == plan::SLOTS && DEPTH > 0 && DEPTH as u64 * 8 <= PAGE);
    assert!(plan::LENGTH > 0 && plan::LENGTH.is_multiple_of(4));
    assert!(plan::STRIDE.is_multiple_of(4) && plan::STRIDE >= plan::LENGTH + 8);
    assert!(plan::SRC_BACK.is_multiple_of(WORD) && plan::DST_BACK.is_multiple_of(WORD));
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Layout {
    pub ring: u64,
    pub push: u64,
    pub sem: u64,
    pub src: u64,
    pub dst: u64,
}

fn end(base: u64, bytes: u64) -> Result<u64, i32> {
    if base == 0 || !base.is_multiple_of(PAGE) {
        return Err(INVALID);
    }
    base.checked_add(bytes)
        .filter(|&limit| limit <= LIMIT)
        .ok_or(OVERFLOW)
}

impl Layout {
    /// Bases are in role order, with no requirement on virtual ordering.
    pub(super) fn new(bases: [u64; 5]) -> Result<Self, i32> {
        for (i, (&base, size)) in bases.iter().zip(SIZES).enumerate() {
            let span = base..end(base, size)?;
            // Any intersection contains the start of at least one range.
            if bases
                .iter()
                .enumerate()
                .any(|(j, other)| i != j && span.contains(other))
            {
                return Err(INVALID);
            }
        }
        let [ring, push, sem, src, dst] = bases;
        let layout = Self {
            ring,
            push,
            sem,
            src,
            dst,
        };
        // Guard placement is monotone across slots. Check both extremes
        // at open so an inaccessible final slot cannot fail mid-wave.
        layout.ranges(0)?;
        layout.ranges((DEPTH - 1) as u32)?;
        Ok(layout)
    }

    pub(super) fn packed(base: u64) -> Result<Self, i32> {
        let mut bases = [0; 5];
        let mut cursor = base;
        for (start, size) in bases.iter_mut().zip(SIZES) {
            *start = cursor;
            cursor = end(cursor, size)?;
        }
        Self::new(bases)
    }

    /// Return payload starts, excluding the two guard words per transfer.
    pub(super) fn ranges(&self, slot: u32) -> Result<(u64, u64), i32> {
        if slot as usize >= plan::SLOTS {
            return Err(INVALID);
        }
        let delta = u64::from(slot) * u64::from(plan::STRIDE);
        let payload = |base: u64, back: u64| {
            let stop = end(base, DATA)?;
            let offset = PAGE
                .checked_sub(back)
                .and_then(|v| v.checked_add(delta))
                .ok_or(OVERFLOW)?;
            let start = base.checked_add(offset).ok_or(OVERFLOW)?;
            let after = start
                .checked_add(u64::from(plan::LENGTH) + WORD)
                .ok_or(OVERFLOW)?;
            if offset < WORD || after > stop {
                return Err(INVALID);
            }
            Ok(start)
        };
        Ok((
            payload(self.src, plan::SRC_BACK)?,
            payload(self.dst, plan::DST_BACK)?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEPARATE: [u64; 5] = [
        0x7f_0000_0000,
        0x1_ffff_c000,
        0x0040_0000,
        LIMIT - 2 * PAGE,
        0x1_0000_0000,
    ];

    #[test]
    fn packed_crosses_the_directory_boundary_within_source() {
        let boundary = 0x2_0020_0000;
        let layout = Layout::packed(boundary - 11 * PAGE).unwrap();
        assert_eq!(layout.ring, boundary - 11 * PAGE);
        assert_eq!(layout.push, boundary - 10 * PAGE);
        assert_eq!(layout.sem, boundary - 2 * PAGE);
        assert_eq!(layout.src, boundary - PAGE);
        assert_eq!(layout.dst, boundary + PAGE);
        let (src, dst) = layout.ranges(0).unwrap();
        assert_eq!(src, boundary - 128);
        assert_eq!(dst, boundary + 2 * PAGE - 192);
        assert!(src < boundary && src + 384 > boundary);
    }

    #[test]
    fn disjoint_unordered_ranges_preserve_all_slots_and_guards() {
        let layout = Layout::new(SEPARATE).unwrap();
        let Layout {
            ring,
            push,
            sem,
            src,
            dst,
        } = layout;
        assert_eq!([ring, push, sem, src, dst], SEPARATE);
        let mut previous = [src, dst];
        for slot in 0..8u32 {
            let (a, b) = layout.ranges(slot).unwrap();
            let delta = u64::from(slot) * 400;
            assert_eq!((a, b), (src + 3968 + delta, dst + 3904 + delta));
            for ((base, start), next) in [(src, a), (dst, b)].into_iter().zip(&mut previous) {
                assert!(start - 4 >= *next);
                *next = start + 384 + 4;
                assert!(*next <= base + 8192);
            }
        }
        for slot in [8, 9, u32::MAX] {
            assert_eq!(layout.ranges(slot), Err(INVALID));
        }
    }

    #[test]
    fn exact_upper_limit_is_valid_but_no_page_may_extend_past_it() {
        assert!(Layout::packed(LIMIT - 14 * PAGE).is_ok());
        assert_eq!(Layout::packed(LIMIT - 13 * PAGE), Err(OVERFLOW));
        assert_eq!(Layout::packed(u64::MAX - PAGE + 1), Err(OVERFLOW));
        let mut bases = [PAGE, 16 * PAGE, 32 * PAGE, 48 * PAGE, 64 * PAGE];
        for (i, pages) in [1, 8, 1, 2, 2].into_iter().enumerate() {
            let old = bases[i];
            bases[i] = LIMIT - pages * PAGE;
            assert!(Layout::new(bases).is_ok());
            for invalid in [LIMIT - (pages - 1) * PAGE, u64::MAX - PAGE + 1] {
                bases[i] = invalid;
                assert_eq!(Layout::new(bases), Err(OVERFLOW));
            }
            for invalid in [0, old + 4] {
                bases[i] = invalid;
                assert_eq!(Layout::new(bases), Err(INVALID));
            }
            bases[i] = old;
        }
    }

    #[test]
    fn all_pairs_reject_same_base_and_last_page_overlap() {
        let separate = [PAGE, 16 * PAGE, 32 * PAGE, 48 * PAGE, 64 * PAGE];
        for (i, pages) in [1, 8, 1, 2, 2].into_iter().enumerate() {
            for j in 0..5 {
                if i == j {
                    continue;
                }
                let mut bases = separate;
                bases[j] = bases[i];
                assert_eq!(Layout::new(bases), Err(INVALID));
                bases[j] = bases[i] + (pages - 1) * PAGE;
                assert_eq!(Layout::new(bases), Err(INVALID));
                bases[j] += PAGE;
                assert!(Layout::new(bases).is_ok());
            }
        }
    }
}
