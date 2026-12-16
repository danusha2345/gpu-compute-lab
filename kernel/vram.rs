// SPDX-License-Identifier: GPL-2.0-only
//! Per-device VRAM accounting, independent of page tables and DMA. The
//! caller serializes one arena, never reuses a (device, epoch) pair and
//! retires mappings and fences before releasing the last pin.
//!
//! One descriptor per maximal free run or live allocation. Stable indices
//! permit constant-time lookup, pinning and two-sided coalescing. Allocation
//! walks the address-ordered list once. Spare descriptors form a second list.

pub(crate) const PAGE: u64 = 4096;
const NONE: u32 = u32::MAX;
const INVALID: i32 = -22;
const NO_MEMORY: i32 = -12;
const NO_SLOT: i32 = -28;
const BUSY: i32 = -16;
const STALE: i32 = -116;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Range {
    pub start: u64,
    pub end: u64, // exclusive, in bytes
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Handle {
    device: u64,
    epoch: u64,
    generation: u64,
    index: u32,
}

#[derive(Clone, Copy)]
pub(crate) struct Slot {
    range: Range,
    owner: u64, // zero for a free run or an unused descriptor
    generation: u64,
    pins: u32,
    prev: u32,
    next: u32,
}

impl Slot {
    pub const EMPTY: Self = Self {
        range: Range { start: 0, end: 0 },
        owner: 0,
        generation: 0,
        pins: 0,
        prev: NONE,
        next: NONE,
    };
}

impl Default for Slot {
    fn default() -> Self {
        Self::EMPTY
    }
}

pub(crate) struct Arena<'a> {
    device: u64,
    epoch: u64,
    generation: u64,
    free: u64,
    head: u32,
    spare: u32,
    slots: &'a mut [Slot],
}

fn align_up(n: u64, alignment: u64) -> Option<u64> {
    let mask = alignment - 1;
    Some(n.checked_add(mask)? & !mask)
}

// Count intervals covering 'at' and find the next strictly greater boundary.
// This cold path trades O(boundaries * inputs) time for constant stack space.
fn coverage(ranges: &[Range], at: u64) -> (usize, u64) {
    let mut count = 0;
    let mut next = u64::MAX;
    for r in ranges {
        if r.start > at {
            next = next.min(r.start);
        } else if r.end > at {
            count += 1;
            next = next.min(r.end);
        }
    }
    (count, next)
}

impl<'a> Arena<'a> {
    /// Subtract the union of reservations in byte space, then retain only
    /// whole pages. Adjacent input ranges may jointly cover a page. Overlaps
    /// among the advertised ranges are invalid even under a reservation.
    pub(crate) fn new(
        device: u64,
        epoch: u64,
        ranges: &[Range],
        reserved: &[Range],
        slots: &'a mut [Slot],
    ) -> Result<Self, i32> {
        if device == 0
            || epoch == 0
            || ranges.is_empty()
            || slots.len() > NONE as usize
            || ranges.iter().chain(reserved).any(|r| r.start >= r.end)
        {
            return Err(INVALID);
        }
        let mut used = 0usize;
        let mut free = 0u64;
        let mut open = None;
        let mut at = 0;
        loop {
            let (available, next) = coverage(ranges, at);
            if available > 1 {
                return Err(INVALID);
            }
            let (blocked, change) = coverage(reserved, at);
            if available == 1 && blocked == 0 {
                open.get_or_insert(at);
            } else if let Some(first) = open.take()
                && let Some(start) = align_up(first, PAGE)
            {
                let end = at & !(PAGE - 1);
                if start < end {
                    if let Some(s) = slots.get_mut(used) {
                        s.range = Range { start, end };
                    }
                    used += 1;
                    free += end - start; // disjoint, within the u64 address space
                }
            }
            if at == u64::MAX {
                break;
            }
            at = next.min(change);
        }
        if used == 0 {
            return Err(NO_MEMORY);
        }
        let capacity = slots.len();
        if used > capacity {
            return Err(NO_SLOT);
        }
        for (i, s) in slots.iter_mut().enumerate() {
            let range = if i < used { s.range } else { Range::default() };
            *s = Slot {
                range,
                prev: if i > 0 && i < used {
                    (i - 1) as u32
                } else {
                    NONE
                },
                next: if i + 1 == used || i + 1 == capacity {
                    NONE
                } else {
                    (i + 1) as u32
                },
                ..Slot::EMPTY
            };
        }
        Ok(Self {
            device,
            epoch,
            generation: 0,
            free,
            head: 0,
            spare: if used < capacity { used as u32 } else { NONE },
            slots,
        })
    }

    pub(crate) fn identity(&self) -> (u64, u64) {
        (self.device, self.epoch)
    }

    pub(crate) fn free_bytes(&self) -> u64 {
        self.free
    }

    fn slot(&self, index: u32) -> Option<Slot> {
        self.slots.get(index as usize).copied()
    }

    fn owned(&self, owner: u64, h: Handle) -> Result<Slot, i32> {
        if (h.device, h.epoch) != self.identity() || owner == 0 {
            return Err(STALE);
        }
        self.slot(h.index)
            .filter(|s| s.owner == owner && s.generation == h.generation)
            .ok_or(STALE)
    }

    pub(crate) fn resolve(&self, owner: u64, h: Handle) -> Result<Range, i32> {
        Ok(self.owned(owner, h)?.range)
    }

    pub(crate) fn pin(&mut self, owner: u64, h: Handle) -> Result<Range, i32> {
        let s = self.owned(owner, h)?;
        self.slots.get_mut(h.index as usize).ok_or(STALE)?.pins =
            s.pins.checked_add(1).ok_or(BUSY)?;
        Ok(s.range)
    }

    pub(crate) fn unpin(&mut self, owner: u64, h: Handle) -> Result<(), i32> {
        let s = self.owned(owner, h)?;
        self.slots.get_mut(h.index as usize).ok_or(STALE)?.pins =
            s.pins.checked_sub(1).ok_or(INVALID)?;
        Ok(())
    }

    // All non-sentinel indices come from this arena's two lists. Commit only
    // after the entire split/merge and its descriptor requirements are known.
    fn install(&mut self, id: u32, s: Slot) {
        if let Some(dst) = self.slots.get_mut(id as usize) {
            *dst = s;
        }
        if let Some(prev) = self.slots.get_mut(s.prev as usize) {
            prev.next = id;
        } else {
            self.head = id;
        }
        if let Some(next) = self.slots.get_mut(s.next as usize) {
            next.prev = id;
        }
    }

    fn recycle(&mut self, id: u32) {
        if let Some(s) = self.slots.get_mut(id as usize) {
            *s = Slot {
                next: self.spare,
                ..Slot::EMPTY
            };
            self.spare = id;
        }
    }

    // Prefer the lowest address representable with the available descriptors.
    // If splitting both ends would fail, an aligned right edge may still fit.
    fn fit(&self, size: u64, alignment: u64) -> Result<(u32, Slot, Range), i32> {
        let mut id = self.head;
        let mut error = NO_MEMORY;
        let one = self.slot(self.spare);
        let two = one.is_some_and(|s| s.next != NONE);
        while let Some(s) = self.slot(id) {
            let r = s.range;
            if s.owner == 0
                && let Some(start) = align_up(r.start, alignment)
                && let Some(end) = start.checked_add(size)
                && end <= r.end
            {
                if two
                    || (one.is_some() && (start == r.start || end == r.end))
                    || (start == r.start && end == r.end)
                {
                    return Ok((id, s, Range { start, end }));
                }
                let last = r.end - size;
                if one.is_some() && last & (alignment - 1) == 0 {
                    return Ok((
                        id,
                        s,
                        Range {
                            start: last,
                            end: r.end,
                        },
                    ));
                }
                error = NO_SLOT;
            }
            id = s.next;
        }
        Err(error)
    }

    /// Round bytes up to a page. Alignment must be a power of two >= PAGE.
    /// Saturating the arena's allocation serial requires a fresh epoch.
    pub(crate) fn alloc(&mut self, owner: u64, bytes: u64, alignment: u64) -> Result<Handle, i32> {
        if owner == 0 || bytes == 0 || alignment < PAGE || !alignment.is_power_of_two() {
            return Err(INVALID);
        }
        let size = align_up(bytes, PAGE).ok_or(INVALID)?;
        if size > self.free {
            return Err(NO_MEMORY);
        }
        let generation = self.generation.checked_add(1).ok_or(NO_SLOT)?;
        let (index, old, range) = self.fit(size, alignment)?;
        let mut spare = self.spare;
        let mut take = || {
            let id = spare;
            spare = self.slot(id).ok_or(NO_SLOT)?.next;
            Ok::<u32, i32>(id)
        };
        let prefix = old.range.start < range.start;
        let suffix = range.end < old.range.end;
        let prev = if prefix { take()? } else { old.prev };
        let next = if suffix { take()? } else { old.next };

        if prefix {
            self.install(
                prev,
                Slot {
                    range: Range {
                        start: old.range.start,
                        end: range.start,
                    },
                    next: index,
                    ..old
                },
            );
        }
        if suffix {
            self.install(
                next,
                Slot {
                    range: Range {
                        start: range.end,
                        end: old.range.end,
                    },
                    prev: index,
                    ..old
                },
            );
        }
        self.install(
            index,
            Slot {
                range,
                owner,
                generation,
                pins: 0,
                prev,
                next,
            },
        );
        self.spare = spare;
        self.generation = generation;
        self.free -= size;
        Ok(Handle {
            device: self.device,
            epoch: self.epoch,
            generation,
            index,
        })
    }

    pub(crate) fn free(&mut self, owner: u64, h: Handle) -> Result<(), i32> {
        let mut s = self.owned(owner, h)?;
        if s.pins != 0 {
            return Err(BUSY);
        }
        self.free += s.range.end - s.range.start;
        if let Some(left) = self.slot(s.prev)
            && left.owner == 0
            && left.range.end == s.range.start
        {
            self.recycle(s.prev);
            s.range.start = left.range.start;
            s.prev = left.prev;
        }
        if let Some(right) = self.slot(s.next)
            && right.owner == 0
            && right.range.start == s.range.end
        {
            self.recycle(s.next);
            s.range.end = right.range.end;
            s.next = right.next;
        }
        s.owner = 0;
        s.generation = 0;
        self.install(h.index, s);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(start: u64, end: u64) -> Range {
        Range {
            start: start * PAGE,
            end: end * PAGE,
        }
    }

    #[test]
    fn trim_after_union_and_exclusion_never_bridges_a_hole() {
        let mut inputs = [
            pages(20, 24),
            Range {
                start: PAGE + 1,
                end: 9 * PAGE + 1,
            },
            Range {
                start: 1,
                end: PAGE + 1,
            },
        ];
        let mut blocked = [
            Range {
                start: 6 * PAGE - 1,
                end: 7 * PAGE,
            },
            Range {
                start: 3 * PAGE,
                end: 5 * PAGE + 1,
            },
            Range {
                start: 8 * PAGE + 1,
                end: 20 * PAGE + 1,
            },
            pages(40, 48),
        ];
        let mut slots = [Slot::EMPTY; 3];
        for epoch in 1..=12 {
            let mut a = Arena::new(1, epoch, &inputs, &blocked, &mut slots).unwrap();
            assert_eq!(a.free_bytes(), 6 * PAGE);
            assert_eq!(a.alloc(5, 4 * PAGE, PAGE), Err(NO_MEMORY));
            for span in [pages(1, 3), pages(7, 8), pages(21, 24)] {
                let h = a.alloc(5, span.end - span.start, PAGE).unwrap();
                assert_eq!(a.resolve(5, h), Ok(span));
                a.free(5, h).unwrap();
            }
            assert_eq!(a.alloc(5, 6 * PAGE, PAGE), Err(NO_MEMORY));
            inputs.rotate_left(1);
            blocked.rotate_right(1);
        }
    }

    #[test]
    fn invalid_geometry_and_top_of_address_space() {
        fn error(device: u64, epoch: u64, r: &[Range], b: &[Range], n: usize) -> i32 {
            Arena::new(device, epoch, r, b, &mut [Slot::EMPTY; 4][..n])
                .err()
                .unwrap()
        }
        let mem = [pages(0, 5)];
        assert_eq!(error(0, 1, &mem, &[], 4), INVALID);
        assert_eq!(error(1, 0, &mem, &[], 4), INVALID);
        assert_eq!(error(1, 1, &[], &[], 4), INVALID);
        assert_eq!(error(1, 1, &[pages(2, 2)], &[], 4), INVALID);
        assert_eq!(error(1, 1, &mem, &[pages(4, 1)], 4), INVALID);
        assert_eq!(error(1, 1, &[pages(2, 4), mem[0]], &mem, 4), INVALID);
        assert_eq!(error(1, 1, &mem, &mem, 4), NO_MEMORY);
        assert_eq!(error(1, 1, &mem, &[], 0), NO_SLOT);
        assert_eq!(error(1, 1, &mem, &[pages(2, 3)], 1), NO_SLOT);
        assert_eq!(
            error(
                1,
                1,
                &[Range {
                    start: u64::MAX - 2,
                    end: u64::MAX
                }],
                &[],
                1
            ),
            NO_MEMORY
        );
        let top = !(PAGE - 1);
        let mut slots = [Slot::default(); 2];
        let mut a = Arena::new(
            1,
            1,
            &[Range {
                start: top - PAGE,
                end: u64::MAX,
            }],
            &[],
            &mut slots,
        )
        .unwrap();
        for (owner, size, align) in [
            (0, PAGE, PAGE),
            (1, 0, PAGE),
            (1, u64::MAX, PAGE),
            (1, 1, 0),
            (1, 1, 1),
            (1, 1, PAGE * 3),
        ] {
            assert_eq!(a.alloc(owner, size, align), Err(INVALID));
        }
        assert_eq!(a.alloc(1, 1, 1 << 63), Err(NO_MEMORY));
        assert_eq!(a.free_bytes(), PAGE);
        let h = a.alloc(u64::MAX, 1, PAGE).unwrap();
        assert_eq!(a.resolve(u64::MAX, h).unwrap().end, top);
        assert_eq!(a.free_bytes(), 0);
    }

    #[test]
    fn descriptor_pressure_uses_aligned_tail_or_later_exact_fit() {
        let mut slots = [Slot::EMPTY; 2];
        let mut a = Arena::new(1, 1, &[pages(1, 9)], &[], &mut slots).unwrap();
        assert_eq!(a.alloc(9, PAGE + 1, 4 * PAGE), Err(NO_SLOT));
        assert_eq!(a.free_bytes(), 8 * PAGE);
        let tail = a.alloc(9, 1, 4 * PAGE).unwrap();
        assert_eq!(a.resolve(9, tail), Ok(pages(8, 9)));
        assert_eq!(a.alloc(9, PAGE, PAGE), Err(NO_SLOT));
        a.free(9, tail).unwrap();
        assert!(a.alloc(9, 8 * PAGE, PAGE).is_ok());
        let mut a = Arena::new(1, 2, &[pages(0, 4), pages(8, 9)], &[], &mut slots).unwrap();
        let h = a.alloc(9, PAGE, PAGE).unwrap();
        assert_eq!(a.resolve(9, h), Ok(pages(8, 9)));
    }

    #[test]
    fn pins_generations_device_and_epoch_protect_reuse() {
        let mut slots = [Slot::EMPTY; 3];
        let mut a = Arena::new(7, 4, &[pages(1, 9)], &[], &mut slots).unwrap();
        assert_eq!(a.identity(), (7, 4));
        let h = a.alloc(11, PAGE + 1, 4 * PAGE).unwrap();
        assert_eq!(a.unpin(11, h), Err(INVALID));
        assert_eq!(a.pin(12, h), Err(STALE));
        assert_eq!(a.pin(11, h), Ok(pages(4, 6)));
        assert_eq!(a.pin(11, h), Ok(pages(4, 6)));
        assert_eq!(a.unpin(12, h), Err(STALE));
        assert_eq!(a.free(12, h), Err(STALE));
        a.unpin(11, h).unwrap();
        assert_eq!(a.free(11, h), Err(BUSY));
        a.unpin(11, h).unwrap();
        a.free(11, h).unwrap();
        assert_eq!(a.free(11, h), Err(STALE));
        let all = a.alloc(11, 8 * PAGE, PAGE).unwrap();
        assert_eq!(a.resolve(11, all), Ok(pages(1, 9)));
        assert_eq!(a.resolve(11, h), Err(STALE));
        a.free(11, all).unwrap();
        a.generation = u64::MAX;
        assert_eq!(a.alloc(11, PAGE, PAGE), Err(NO_SLOT));
        assert_eq!(a.free_bytes(), 8 * PAGE);
        for (device, epoch) in [(8, 4), (7, 5)] {
            let mut a = Arena::new(device, epoch, &[pages(1, 9)], &[], &mut slots).unwrap();
            let fresh = a.alloc(11, PAGE + 1, 4 * PAGE).unwrap();
            assert_ne!(h, fresh);
            assert_eq!(a.pin(11, h), Err(STALE));
            assert_eq!(a.free(11, h), Err(STALE));
            a.slots[fresh.index as usize].pins = u32::MAX;
            assert_eq!(a.pin(11, fresh), Err(BUSY));
            assert_eq!(a.free(11, fresh), Err(BUSY));
        }
    }

    // Independent page oracle: 0 is a hole, 1 free, >=2 a unique allocation.
    fn runs(p: &[usize]) -> usize {
        (0..p.len())
            .filter(|&i| p[i] != 0 && (i == 0 || p[i - 1] != p[i]))
            .count()
    }

    fn first_fit(p: &[usize], capacity: usize, pages: usize, align: usize) -> Result<usize, i32> {
        let mut result = Err(NO_MEMORY);
        let used = runs(p);
        for start in (0..=p.len() - pages).step_by(align) {
            let end = start + pages;
            if p[start..end].iter().all(|&x| x == 1) {
                let prefix = start > 0 && p[start - 1] == 1;
                let suffix = end < p.len() && p[end] == 1;
                if used + prefix as usize + suffix as usize <= capacity {
                    return Ok(start);
                }
                result = Err(NO_SLOT);
            }
        }
        result
    }

    fn check_lists(a: &Arena<'_>, p: &[usize]) {
        let mut seen = vec![false; a.slots.len()];
        let (mut prev, mut id, mut end, mut count) = (NONE, a.head, 0, 0);
        while id != NONE {
            assert!(!std::mem::replace(&mut seen[id as usize], true));
            let s = a.slot(id).unwrap();
            assert_eq!(s.prev, prev);
            assert!(end <= s.range.start && s.range.start < s.range.end);
            let cells = &p[(s.range.start / PAGE) as usize..(s.range.end / PAGE) as usize];
            assert!(cells.iter().all(|&x| x == cells[0] && x != 0));
            assert_eq!(s.owner == 0, cells[0] == 1);
            (prev, id, end) = (id, s.next, s.range.end);
            count += 1;
        }
        assert_eq!(count, runs(p));
        id = a.spare;
        while id != NONE {
            assert!(!std::mem::replace(&mut seen[id as usize], true));
            let s = a.slot(id).unwrap();
            assert_eq!(s.owner, 0);
            id = s.next;
        }
        assert!(seen.iter().all(|&x| x));
        assert_eq!(
            a.free_bytes(),
            p.iter().filter(|&&x| x == 1).count() as u64 * PAGE
        );
    }

    #[test]
    fn randomized_against_page_oracle_with_scattered_reservations_and_tight_slot_budgets() {
        let mut state = 0x6acd_402d_u32;
        let mut random = |limit: usize| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as usize % limit
        };
        let physical = [pages(38, 64), pages(0, 20), pages(20, 32)];
        for epoch in 1..=40 {
            let blocked = std::array::from_fn::<_, 5, _>(|_| {
                let start = random(65 * PAGE as usize) as u64;
                Range {
                    start,
                    end: start + 1 + random(4 * PAGE as usize) as u64,
                }
            });
            let mut p = [0usize; 64];
            for (i, v) in p.iter_mut().enumerate() {
                let q = pages(i as u64, i as u64 + 1);
                let overlaps = |r: &Range| q.start < r.end && q.end > r.start;
                *v = usize::from(physical.iter().any(overlaps) && !blocked.iter().any(overlaps));
            }
            let capacity = runs(&p) + random(14);
            let mut slots = vec![Slot::EMPTY; capacity];
            let mut a = Arena::new(6, epoch, &physical, &blocked, &mut slots).unwrap();
            let mut live: Vec<(u64, Handle, usize, usize)> = vec![];
            for serial in 2..402 {
                if live.is_empty() || random(5) < 3 {
                    let owner = 1 + random(6) as u64;
                    let n = 1 + random(7);
                    let align = 1 << random(5);
                    let bytes = n as u64 * PAGE - random(PAGE as usize) as u64;
                    let result = a.alloc(owner, bytes, align as u64 * PAGE);
                    match first_fit(&p, capacity, n, align) {
                        Err(e) => assert_eq!(result, Err(e)),
                        Ok(start) => {
                            let h = result.unwrap();
                            assert_eq!(
                                a.resolve(owner, h),
                                Ok(pages(start as u64, (start + n) as u64))
                            );
                            p[start..start + n].fill(serial);
                            live.push((owner, h, start, n));
                        }
                    }
                } else {
                    let (owner, h, start, n) = live.swap_remove(random(live.len()));
                    assert_eq!(a.free(owner + 1, h), Err(STALE));
                    a.pin(owner, h).unwrap();
                    assert_eq!(a.free(owner, h), Err(BUSY));
                    a.unpin(owner, h).unwrap();
                    a.free(owner, h).unwrap();
                    assert_eq!(a.resolve(owner, h), Err(STALE));
                    p[start..start + n].fill(1);
                }
                check_lists(&a, &p);
            }
        }
    }
}
