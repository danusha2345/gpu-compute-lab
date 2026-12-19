// SPDX-License-Identifier: GPL-2.0-only
//! Temporary R535 RAMIN, USERD and optional data reservations. Only the
//! synchronous probe sees the offsets. Ambiguous ownership retires the arena.
use crate::vram::{Arena, PAGE, Range, Slot};

const REGIONS: usize = 16;
const LOW_GUARD: u64 = 1 << 20;
const INVALID: i32 = -22;
const NO_MEMORY: i32 = -12;
const BUSY: i32 = -16;
const BAD_IMAGE: i32 = -84;
const _: () = assert!(PAGE == 4096);

fn pages(bytes: u64) -> Result<u32, i32> {
    if !bytes.is_multiple_of(PAGE) {
        return Err(BAD_IMAGE);
    }
    u32::try_from(bytes / PAGE).map_err(|_| BAD_IMAGE)
}

/// Return total, free while both pages are pinned, restored and the number
/// of rejected frees. A failed trial drops the entire private arena.
#[inline(never)]
pub(crate) fn reserve(
    device: u64,
    epoch: u64,
    owner: u64,
    cutoff: u64,
    ranges: &[Range],
) -> Result<[u32; 4], i32> {
    with_pinned(device, epoch, owner, cutoff, ranges, |_, _| Ok(()))
}

/// Run the probe once with both pages pinned, in RAMIN, USERD order.
/// The caller serializes access to the snapshot. The probe must finish all
/// accesses before returning, including on error. No address may be retained.
#[inline(never)]
pub(crate) fn with_pinned<F>(
    device: u64,
    epoch: u64,
    owner: u64,
    cutoff: u64,
    ranges: &[Range],
    probe: F,
) -> Result<[u32; 4], i32>
where
    F: FnOnce(u64, u64) -> Result<(), i32>,
{
    with_lease(device, epoch, owner, cutoff, ranges, |a, b| {
        Finish::Reclaim(probe(a, b))
    })
}

// Retire the entire single-use arena on loss of channel ownership. The
// caller must not create another arena for this session before quiescence.
pub(crate) enum Finish {
    Reclaim(Result<(), i32>),
    Retire(i32),
}

#[inline(never)]
pub(crate) fn with_lease(
    device: u64,
    epoch: u64,
    owner: u64,
    cutoff: u64,
    ranges: &[Range],
    probe: impl FnOnce(u64, u64) -> Finish,
) -> Result<[u32; 4], i32> {
    lease(device, epoch, owner, cutoff, ranges, [PAGE; 2], |[a, b]| {
        probe(a, b)
    })
}

/// Pin two context pages and a single contiguous data allocation. The
/// caller includes all pages of every lane. There are always three handles.
/// Reclaim only after the caller has ruled out further GPU accesses.
#[inline(never)]
pub(crate) fn with_data(
    device: u64,
    epoch: u64,
    owner: u64,
    cutoff: u64,
    ranges: &[Range],
    pages: u32,
    probe: impl FnOnce(u64, u64, u64) -> Finish,
) -> Result<[u32; 4], i32> {
    if !(1..=64).contains(&pages) {
        return Err(INVALID);
    }
    let bytes = u64::from(pages) * PAGE;
    // On fragmented heaps reserve the large span before either context
    // page can split the only usable extent. Preserve the single-page layout.
    let data_first = pages > 1 && ranges.len() > 1;
    let sizes = if data_first {
        [bytes, PAGE, PAGE]
    } else {
        [PAGE, PAGE, bytes]
    };
    lease(device, epoch, owner, cutoff, ranges, sizes, |[a, b, c]| {
        if data_first {
            probe(b, c, a)
        } else {
            probe(a, b, c)
        }
    })
}

// Context allocation is separate from the bounded CE data profile.
// The whole arena is single-use, even after the last channel is freed.
#[inline(never)]
pub(crate) fn with_gr(
    device: u64,
    epoch: u64,
    cutoff: u64,
    ranges: &[Range],
    bytes: u64,
    probe: impl FnOnce(u64, u64, u64) -> Finish,
) -> Result<[u32; 4], i32> {
    if bytes == 0 || bytes > 256 << 20 || !bytes.is_multiple_of(PAGE) {
        return Err(INVALID);
    }
    lease(
        device,
        epoch,
        epoch,
        cutoff,
        ranges,
        [bytes, PAGE, PAGE * 3],
        |[c, a, b]| probe(a, b, c),
    )
}

#[inline(never)]
fn lease<const N: usize>(
    device: u64,
    epoch: u64,
    owner: u64,
    cutoff: u64,
    ranges: &[Range],
    sizes: [u64; N],
    probe: impl FnOnce([u64; N]) -> Finish,
) -> Result<[u32; 4], i32> {
    if !(1..=1 << 32).contains(&device)
        || epoch == 0
        || owner == 0
        || cutoff == 0
        || cutoff > 1 << 37
        || !cutoff.is_multiple_of(PAGE)
        || !(1..=REGIONS).contains(&ranges.len())
    {
        return Err(INVALID);
    }
    // The exported ranges are already clipped and rounded inward. The
    // arena checks for overlap even below the low-memory reservation.
    let mut expected = 0u64;
    for r in ranges {
        if r.start >= r.end || r.end > cutoff || !(r.start | r.end).is_multiple_of(PAGE) {
            return Err(INVALID);
        }
        let usable = r.end.saturating_sub(r.start.max(LOW_GUARD));
        expected = expected.checked_add(usable).ok_or(INVALID)?;
    }

    // Up to 16 runs and one extra suffix descriptor per allocation.
    let mut slots = [Slot::EMPTY; REGIONS + 3];
    let reserved = [Range {
        start: 0,
        end: LOW_GUARD,
    }];
    let mut arena = Arena::new(device, epoch, ranges, &reserved, &mut slots)?;
    if arena.free_bytes() != expected {
        return Err(BAD_IMAGE);
    }
    probe_pages(&mut arena, owner, cutoff, ranges, sizes, probe)
}

#[inline(never)]
fn probe_pages<const N: usize>(
    arena: &mut Arena<'_>,
    owner: u64,
    cutoff: u64,
    ranges: &[Range],
    sizes: [u64; N],
    probe: impl FnOnce([u64; N]) -> Finish,
) -> Result<[u32; 4], i32> {
    const { assert!(N == 2 || N == 3) }
    let total = arena.free_bytes();
    let needed = sizes
        .into_iter()
        .try_fold(0u64, u64::checked_add)
        .ok_or(INVALID)?;
    if total < needed {
        return Err(NO_MEMORY);
    }
    let mut handles = [arena.alloc(owner, sizes[0], PAGE)?; N];
    for (handle, &bytes) in handles.iter_mut().skip(1).zip(sizes.iter().skip(1)) {
        *handle = arena.alloc(owner, bytes, PAGE)?;
    }
    let held = arena.free_bytes();
    if held.checked_add(needed) != Some(total) {
        return Err(BAD_IMAGE);
    }

    let mut busy = 0u32;
    let mut starts = [0; N];
    for ((handle, start), bytes) in handles.into_iter().zip(&mut starts).zip(sizes) {
        let p = arena.pin(owner, handle)?;
        if p.start < LOW_GUARD
            || p.end > cutoff
            || !p.start.is_multiple_of(PAGE)
            || p.start.checked_add(bytes) != Some(p.end)
            || !ranges.iter().any(|r| r.start <= p.start && p.end <= r.end)
            || arena.free(owner, handle) != Err(BUSY)
            || arena.free_bytes() != held
            || arena.resolve(owner, handle) != Ok(p)
        {
            return Err(BAD_IMAGE);
        }
        *start = p.start;
        busy = busy.checked_add(1).ok_or(BAD_IMAGE)?;
    }
    // A small context page can occupy a hole below the data extent.
    // Each verified half-open interval must contain exactly its own start.
    for (start, bytes) in starts.into_iter().zip(sizes) {
        let end = start.checked_add(bytes).ok_or(BAD_IMAGE)?;
        if starts.iter().filter(|&&p| start <= p && p < end).count() != 1 {
            return Err(BAD_IMAGE);
        }
    }

    // Defer propagation until all pages have been returned and the
    // accounting has been checked, including after a failed device probe.
    let result = match probe(starts) {
        Finish::Reclaim(result) => result,
        Finish::Retire(code) => return Err(code),
    };
    // Reverse each input separately. Zip::next_back pulls core's runtime
    // assertion into the freestanding object on the kernel toolchain.
    for (&handle, &bytes) in handles.iter().rev().zip(sizes.iter().rev()) {
        let before = arena.free_bytes();
        arena.unpin(owner, handle)?;
        arena.free(owner, handle)?;
        if before.checked_add(bytes) != Some(arena.free_bytes())
            || arena.resolve(owner, handle).is_ok()
        {
            return Err(BAD_IMAGE);
        }
    }
    let restored = arena.free_bytes();
    if restored != total {
        return Err(BAD_IMAGE);
    }
    result?;
    Ok([pages(total)?, pages(held)?, pages(restored)?, busy])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(start: u64, end: u64) -> Range {
        Range {
            start: start * 4096,
            end: end * 4096,
        }
    }

    #[test]
    fn guard_and_two_pins_leave_no_spare_page_or_live_handle() {
        let ranges = [span(0, 258)];
        for epoch in [1, 2, u64::MAX] {
            assert_eq!(reserve(1, epoch, 3, 258 * PAGE, &ranges), Ok([2, 0, 2, 2]));
        }
        for end in [256, 257] {
            assert_eq!(reserve(1, 1, 1, 258 * PAGE, &[span(0, end)]), Err(-12));
        }
    }

    #[test]
    fn disjoint_single_pages_do_not_charge_the_hole() {
        let ranges = [span(4095, 4096), span(0, 32), span(255, 257)];
        assert_eq!(reserve(2, 1, 9, 4096 * PAGE, &ranges), Ok([2, 0, 2, 2]));
    }

    #[test]
    fn probe_receives_ramin_then_userd_once_across_a_gap() {
        let ranges = [span(4095, 4096), span(0, 257)];
        let mut calls = 0;
        let report = with_pinned(2, 1, 9, 4096 * PAGE, &ranges, |ramin, userd| {
            calls += 1;
            assert_eq!(ramin, LOW_GUARD);
            assert_eq!(userd, 4095 * PAGE);
            Ok(())
        });
        assert_eq!(calls, 1);
        assert_eq!(report, Ok([2, 0, 2, 2]));
        assert_eq!(report, reserve(2, 1, 9, 4096 * PAGE, &ranges));
    }

    #[test]
    fn probe_failure_is_propagated_after_releasing_both_pins() {
        let ranges = [span(256, 258)];
        let mut calls = 0;
        assert_eq!(
            with_pinned(1, 2, 3, 258 * PAGE, &ranges, |_, _| {
                calls += 1;
                Err(-110)
            }),
            Err(-110)
        );
        assert_eq!(calls, 1);

        // Inspect the same arena after the error. A second call to
        // with_pinned would start from fresh slots and mask a leaked pin.
        let mut slots = [Slot::EMPTY; 2];
        let mut arena = Arena::new(1, 2, &ranges, &[], &mut slots).unwrap();
        let rc = probe_pages(&mut arena, 3, 258 * PAGE, &ranges, [PAGE; 2], |_| {
            Finish::Reclaim(Err(-5))
        });
        assert_eq!(rc, Err(-5));
        assert_eq!(arena.free_bytes(), 2 * PAGE);
        let both = arena.alloc(4, 2 * PAGE, PAGE).unwrap();
        assert_eq!(arena.resolve(4, both), Ok(ranges[0]));
        arena.free(4, both).unwrap();
    }

    #[test]
    fn ambiguous_free_keeps_both_pages_unavailable_to_any_owner() {
        let ranges = [span(256, 258)];
        let mut slots = [Slot::EMPTY; 2];
        let mut arena = Arena::new(1, 2, &ranges, &[], &mut slots).unwrap();
        let rc = probe_pages(&mut arena, 3, 258 * PAGE, &ranges, [PAGE; 2], |_| {
            Finish::Retire(-110)
        });
        assert_eq!(rc, Err(-110));
        assert_eq!(arena.free_bytes(), 0);
        assert!(arena.alloc(4, PAGE, PAGE).is_err());
    }

    #[test]
    fn invalid_inputs_and_incomplete_pairs_never_invoke_the_probe() {
        let mut calls = 0;
        let mut probe = |_, _| {
            calls += 1;
            Ok(())
        };
        let valid = [span(256, 258)];
        let cutoff = 258 * PAGE;
        assert_eq!(
            with_pinned(1, 1, 0, cutoff, &valid, &mut probe),
            Err(INVALID)
        );
        assert_eq!(
            with_pinned(1, 1, 1, cutoff, &[valid[0]; 2], &mut probe),
            Err(INVALID)
        );
        assert_eq!(
            with_pinned(1, 1, 1, cutoff, &[span(0, 256)], &mut probe),
            Err(-12)
        );
        assert_eq!(
            with_pinned(1, 1, 1, cutoff, &[span(0, 257)], &mut probe),
            Err(-12)
        );
        assert_eq!(calls, 0);
    }

    #[test]
    fn sixteen_fragmented_runs_allow_two_extra_splits() {
        let ranges: [Range; 16] = core::array::from_fn(|i| {
            let start = 256 + (15 - i as u64) * 4;
            span(start, start + 3)
        });
        assert_eq!(reserve(7, 1, 8, 320 * PAGE, &ranges), Ok([48, 46, 48, 2]));
    }

    #[test]
    fn data_pin_uses_a_third_exported_page_across_gaps() {
        let end = 1 << 37;
        let top = Range {
            start: end - PAGE,
            end,
        };
        let ranges = [top, span(0, 257), span(999, 1000)];
        let mut calls = 0;
        let rc = with_data(1 << 32, 2, 3, end, &ranges, 1, |ramin, userd, data| {
            calls += 1;
            assert_eq!([ramin, userd, data], [LOW_GUARD, 999 * PAGE, top.start]);
            Finish::Reclaim(Ok(()))
        });
        assert_eq!(calls, 1);
        assert_eq!(rc, Ok([3, 0, 3, 3]));
    }

    #[test]
    fn three_pins_leave_room_for_every_run_and_three_splits() {
        let ranges: [Range; REGIONS] = core::array::from_fn(|i| {
            let start = 256 + (15 - i as u64) * 5;
            span(start, start + 4)
        });
        let rc = with_data(1, 2, 3, 336 * PAGE, &ranges, 1, |a, b, data| {
            assert_eq!([a, b, data], [256 * PAGE, 257 * PAGE, 258 * PAGE]);
            Finish::Reclaim(Ok(()))
        });
        assert_eq!(rc, Ok([64, 61, 64, 3]));
    }

    #[test]
    fn missing_or_unadvertised_data_page_never_reaches_probe() {
        let end = 259 * PAGE;
        let mut calls = 0;
        let mut probe = |_, _, _| {
            calls += 1;
            Finish::Reclaim(Ok(()))
        };
        let ranges = [span(256, 259)];
        assert_eq!(
            with_data(1, 2, 0, end, &ranges, 1, &mut probe),
            Err(INVALID)
        );
        assert_eq!(
            with_data(1, 2, 3, end - PAGE, &ranges, 1, &mut probe),
            Err(INVALID)
        );
        assert_eq!(
            with_data(1, 2, 3, end, &[span(0, 258)], 1, &mut probe),
            Err(NO_MEMORY)
        );

        // An inconsistent snapshot omits only the last allocated page.
        // The individual range check must catch this even below the cutoff.
        let mut slots = [Slot::EMPTY; 3];
        let mut arena = Arena::new(1, 2, &ranges, &[], &mut slots).unwrap();
        let rc = probe_pages(
            &mut arena,
            3,
            end,
            &[span(256, 258)],
            [PAGE; 3],
            |[a, b, c]| probe(a, b, c),
        );
        assert_eq!(rc, Err(BAD_IMAGE));
        assert_eq!(calls, 0);
    }

    #[test]
    fn all_three_pins_follow_the_same_reclaim_or_retire_decision() {
        let ranges = [span(256, 259)];
        let mut slots = [Slot::EMPTY; 3];
        let mut arena = Arena::new(1, 2, &ranges, &[], &mut slots).unwrap();
        let rc = probe_pages(&mut arena, 3, 259 * PAGE, &ranges, [PAGE; 3], |_| {
            Finish::Reclaim(Err(-5))
        });
        assert_eq!(rc, Err(-5));
        assert_eq!(arena.free_bytes(), 3 * PAGE);
        let all = arena.alloc(4, 3 * PAGE, PAGE).unwrap();
        assert_eq!(arena.resolve(4, all), Ok(ranges[0]));
        arena.free(4, all).unwrap();
        let rc = probe_pages(&mut arena, 3, 259 * PAGE, &ranges, [PAGE; 3], |_| {
            Finish::Retire(-110)
        });
        assert_eq!(rc, Err(-110));
        assert_eq!(arena.free_bytes(), 0);
        assert_eq!(arena.alloc(4, PAGE, PAGE), Err(NO_MEMORY));
    }

    #[test]
    fn one_extent_keeps_three_busy_handles_for_all_data_sizes() {
        for pages in 1..=64 {
            let end = 1u64 << 37;
            let r = Range {
                start: end - (2 + u64::from(pages)) * PAGE,
                end,
            };
            let rc = with_data(7, 2, 3, end, &[r], pages, |a, b, data| {
                assert_eq!([a, b, data], [r.start, r.start + PAGE, r.start + 2 * PAGE]);
                assert_eq!(data + u64::from(pages) * PAGE, end);
                Finish::Reclaim(Ok(()))
            });
            assert_eq!(rc, Ok([pages + 2, 0, pages + 2, 3]));
        }
    }

    #[test]
    fn only_long_run_is_preserved_for_data_across_small_holes() {
        for pages in [8, 48, 64] {
            for (start, a, b) in [(256, 321, 322), (300, 256, 400), (400, 256, 300)] {
                let ranges = [
                    span(b, b + 1),
                    span(start, start + u64::from(pages)),
                    span(a, a + 1),
                ];
                let rc = with_data(1, 2, 3, 500 * PAGE, &ranges, pages, |x, y, data| {
                    assert_eq!([x, y, data], [a * PAGE, b * PAGE, start * PAGE]);
                    Finish::Reclaim(Ok(()))
                });
                assert_eq!(rc, Ok([pages + 2, 0, pages + 2, 3]));
            }
        }
    }

    #[test]
    fn invalid_size_fragmentation_and_cross_region_extents_fail_before_probe() {
        let no_probe = |_, _, _| panic!("unvalidated extent");
        let end = 512 * PAGE;
        for d in [0, 65, u32::MAX] {
            assert_eq!(
                with_data(1, 2, 3, end, &[span(256, 512)], d, no_probe),
                Err(INVALID)
            );
        }
        for pages in [8, 64] {
            let n = u64::from(pages);
            for ranges in [&[span(0, 257 + n)][..], &[span(0, 255 + n), span(400, 403)]] {
                assert_eq!(
                    with_data(1, 2, 3, end, ranges, pages, no_probe),
                    Err(NO_MEMORY)
                );
            }
            // Even adjacent exported runs cannot jointly cover a single extent.
            let adjacent = [span(256, 255 + n), span(255 + n, 258 + n)];
            assert!(with_data(1, 2, 3, end, &adjacent, pages, no_probe).is_err());
        }
    }

    #[test]
    fn uncertain_batch_keeps_the_whole_data_extent_pinned() {
        for pages in [8, 48, 64] {
            let ranges = [span(256, 258 + pages)];
            let mut slots = [Slot::EMPTY; 3];
            let mut arena = Arena::new(1, 2, &ranges, &[], &mut slots).unwrap();
            let rc = probe_pages(
                &mut arena,
                3,
                ranges[0].end,
                &ranges,
                [PAGE, PAGE, pages * PAGE],
                |_| Finish::Retire(-110),
            );
            assert_eq!(rc, Err(-110));
            assert_eq!(arena.free_bytes(), 0);
            assert_eq!(arena.alloc(4, PAGE, PAGE), Err(NO_MEMORY));
        }
    }

    #[test]
    fn upper_limits_preserve_page_counts() {
        let end = 1 << 37;
        let ranges = [Range { start: 0, end }];
        assert_eq!(
            reserve(1 << 32, 1, u64::MAX, end, &ranges),
            Ok([33_554_176, 33_554_174, 33_554_176, 2])
        );
        let top = Range {
            start: end - 2 * PAGE,
            end,
        };
        assert_eq!(reserve(1, 1, 1, end, &[top]), Ok([2, 0, 2, 2]));
    }

    #[test]
    fn malformed_snapshots_fail_before_allocation() {
        let end = 512 * PAGE;
        let ok = span(0, 512);
        for (device, epoch, owner, cutoff) in [
            (0, 1, 1, end),
            ((1 << 32) + 1, 1, 1, end),
            (1, 0, 1, end),
            (1, 1, 0, end),
            (1, 1, 1, 0),
            (1, 1, 1, end + 1),
            (1, 1, 1, (1 << 37) + PAGE),
            (1, 1, 1, u64::MAX),
        ] {
            assert_eq!(reserve(device, epoch, owner, cutoff, &[ok]), Err(INVALID));
        }
        let many: [Range; 17] = core::array::from_fn(|i| span(i as u64 + 256, i as u64 + 257));
        for ranges in [
            &[][..],
            &many,
            &[span(2, 2)],
            &[span(400, 300)],
            &[span(256, 513)],
            &[Range { start: 1, end }],
            &[Range {
                start: 0,
                end: end - 1,
            }],
            &[Range {
                start: u64::MAX - 4095,
                end: u64::MAX,
            }],
            &[span(1, 3), span(2, 4), span(256, 258)],
            &[span(256, 260), span(259, 262)],
        ] {
            assert_eq!(reserve(1, 1, 1, end, ranges), Err(INVALID));
        }
    }
}
