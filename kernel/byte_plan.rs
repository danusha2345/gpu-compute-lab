// SPDX-License-Identifier: GPL-2.0-only
//! Allocation-free byte copy planning for the offline channel model.
//! Each chunk touches at most one page on each side. Mapping ownership
//! and possible aliasing via different virtual mappings are caller checks.

const LIMIT: u64 = 1 << 40;
const PAGE: u64 = 4096;
const INVALID: i32 = -22;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Plan {
    pub src: u64,
    pub dst: u64,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Chunk {
    pub src: u64,
    pub dst: u64,
    pub len: u32,
}

impl Plan {
    /// Both start addresses must fit even for a no-op. Nonempty spans may
    /// be adjacent, in either order, and may end exactly at the VA limit.
    pub(crate) fn new(src: u64, dst: u64, bytes: u64) -> Result<Self, i32> {
        if src >= LIMIT
            || dst >= LIMIT
            || bytes > LIMIT - src
            || bytes > LIMIT - dst
            || src.abs_diff(dst) < bytes
        {
            return Err(INVALID);
        }
        Ok(Self { src, dst, bytes })
    }

    /// Maximal segment starting at any valid progress offset. Revalidate
    /// public fields so even a manually constructed plan cannot wrap.
    pub(crate) fn chunk(&self, done: u64) -> Result<Chunk, i32> {
        if done >= self.bytes {
            return Err(INVALID);
        }
        Self::new(self.src, self.dst, self.bytes)?;
        let src = self.src + done;
        let dst = self.dst + done;
        let len = (self.bytes - done)
            .min(PAGE - (src & (PAGE - 1)))
            .min(PAGE - (dst & (PAGE - 1)));
        Ok(Chunk {
            src,
            dst,
            len: len as u32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_ranges_allow_same_page_neighbors_and_empty_work() {
        for (src, dst) in [(5, 12), (12, 5), (LIMIT - 14, LIMIT - 7)] {
            let p = Plan::new(src, dst, 7).unwrap();
            assert_eq!(p.chunk(0), Ok(Chunk { src, dst, len: 7 }));
            assert_eq!(p.chunk(7), Err(INVALID));
            assert_eq!(Plan::new(src, dst, 8), Err(INVALID));
        }
        let empty = Plan::new(LIMIT - 1, LIMIT - 1, 0).unwrap();
        assert_eq!(empty.chunk(0), Err(INVALID));
        assert_eq!(empty.chunk(u64::MAX), Err(INVALID));
    }

    #[test]
    fn arbitrary_offsets_cover_both_spans_once_and_split_only_where_required() {
        for src in [0, 1, 2, 3, 17, 4094, 4095] {
            for offset in [0, 1, 7, 128, 4093, 4095] {
                let dst = (1 << 33) + offset;
                for bytes in [1, 3, 4, 4095, 4096, 4097, 3 * PAGE + 31] {
                    let p = Plan::new(src, dst, bytes).unwrap();
                    let mut done = 0;
                    while done < bytes {
                        let c = p.chunk(done).unwrap();
                        assert_eq!((c.src, c.dst), (src + done, dst + done));
                        let n = u64::from(c.len);
                        assert!((1..=PAGE).contains(&n));
                        for start in [c.src, c.dst] {
                            assert_eq!(start / PAGE, (start + n - 1) / PAGE);
                        }
                        done += n;
                        assert!(
                            done == bytes
                                || (c.src + n).is_multiple_of(PAGE)
                                || (c.dst + n).is_multiple_of(PAGE)
                        );
                    }
                    assert_eq!(done, bytes);
                    assert_eq!(p.chunk(done), Err(INVALID));
                }
            }
        }
    }

    #[test]
    fn large_progress_and_high_addresses_need_no_backing_storage() {
        let four_gib = 1u64 << 32;
        let bytes = four_gib + PAGE + 3;
        let p = Plan::new(1, LIMIT - bytes, bytes).unwrap();
        let c = p.chunk(four_gib).unwrap();
        assert_eq!(
            c,
            Chunk {
                src: four_gib + 1,
                dst: LIMIT - PAGE - 3,
                len: 3
            }
        );
        let c = p.chunk(bytes - 1).unwrap();
        assert_eq!(
            c,
            Chunk {
                src: bytes,
                dst: LIMIT - 1,
                len: 1
            }
        );
        let half = LIMIT / 2;
        let p = Plan::new(half, 0, half).unwrap();
        assert_eq!(p.chunk(half - PAGE).unwrap().len, 4096);
        assert_eq!(p.chunk(u64::MAX), Err(INVALID));
    }

    #[test]
    fn reject_overflow_and_aliasing_before_first_segment() {
        for (src, dst, bytes) in [
            (LIMIT, 0, 0),
            (0, LIMIT, 0),
            (LIMIT - 1, 0, 2),
            (0, LIMIT - 1, 2),
            (u64::MAX, 0, 3),
            (1, 0, u64::MAX),
            (7, 7, 1),
            (0, 2 * PAGE, 2 * PAGE + 1),
            (2 * PAGE, 0, 2 * PAGE + 1),
        ] {
            assert_eq!(Plan::new(src, dst, bytes), Err(INVALID));
            assert_eq!(Plan { src, dst, bytes }.chunk(0), Err(INVALID));
        }
    }
}
