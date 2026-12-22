// SPDX-License-Identifier: GPL-2.0-only
//! Freestanding 2 MiB-aligned span allocator and coalescing free-list manager.
//!
//! Layout and semantics match `GCL_VRAM_SPAN` in `win/gcl_kmdf/gcl_hw.h` and
//! `GclHwAllocVram` / `GclHwMapBigVram` / `GclReturnSpanCoalesced` in
//! `win/gcl_kmdf/gcl_hw.c`. Pure `no_std`, zero heap allocations, zero panics.

use core::mem::{align_of, offset_of, size_of};
use core::slice;

/// 2 MiB huge-page alignment expressed in 4 KiB pages.
pub const ALIGN_2M_PAGES: u64 = 512;

/// Byte-exact Rust equivalent of Windows kernel `GCL_VRAM_SPAN`.
///
/// `used` is `u8` (matching WDK `BOOLEAN` = `unsigned char`) so arbitrary
/// non-zero values from C never trigger Rust `bool` validity UB.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclSpan {
    pub start_page: u64,
    pub count_pages: u64,
    pub used: u8,
}

const _: () = {
    assert!(size_of::<GclSpan>() == 24);
    assert!(align_of::<GclSpan>() == 8);
    assert!(offset_of!(GclSpan, start_page) == 0);
    assert!(offset_of!(GclSpan, count_pages) == 8);
    assert!(offset_of!(GclSpan, used) == 16);
};

/// Byte-exact Rust equivalent of Windows kernel 32-bit `GCL_VA_SPAN`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclVaSpan {
    pub start: u32,
    pub count: u32,
    pub used: u8,
}

const _: () = {
    assert!(size_of::<GclVaSpan>() == 12);
    assert!(align_of::<GclVaSpan>() == 4);
    assert!(offset_of!(GclVaSpan, start) == 0);
    assert!(offset_of!(GclVaSpan, count) == 4);
    assert!(offset_of!(GclVaSpan, used) == 8);
};

/// Allocate `need_pages` contiguous pages from `spans`, picking the lowest
/// fitting start page.
///
/// - When `align_2m_threshold > 0 && need_pages >= align_2m_threshold`,
///   prefers a 2 MiB (`ALIGN_2M_PAGES` = 512 page) aligned start.
/// - Splitting an aligned prefix requires a free slot (`used == 0`); if none
///   exists, aligned candidates that require no split are still preferred.
/// - If no aligned candidate succeeds and `allow_unaligned_fallback` is true,
///   falls back to the lowest unaligned fitting span (never leaking a prefix).
/// - Corrupt/wrapping spans (`start_page + count_pages` overflow) are ignored.
pub fn span_alloc_aligned(
    spans: &mut [GclSpan],
    need_pages: u64,
    align_2m_threshold: u64,
    allow_unaligned_fallback: bool,
) -> Option<u64> {
    if need_pages == 0 || spans.is_empty() {
        return None;
    }

    let want_align = align_2m_threshold > 0 && need_pages >= align_2m_threshold;
    let first_free = spans.iter().position(|s| s.used == 0);

    let mut best: Option<(usize, u64)> = None;
    for (i, span) in spans.iter().enumerate() {
        if span.used == 0 || span.count_pages < need_pages {
            continue;
        }
        let s_start = span.start_page;
        let Some(s_end) = s_start.checked_add(span.count_pages) else {
            continue;
        };
        let cand = if want_align {
            let align_mask = ALIGN_2M_PAGES - 1;
            let Some(aligned) = s_start.checked_add(align_mask).map(|v| v & !align_mask) else {
                continue;
            };
            aligned
        } else {
            s_start
        };
        if cand > s_start && first_free.is_none() {
            continue;
        }
        if cand < s_end && (s_end - cand) >= need_pages {
            match best {
                None => best = Some((i, cand)),
                Some((_, best_start)) if cand < best_start => best = Some((i, cand)),
                Some(_) => {}
            }
        }
    }

    if best.is_none() && want_align && allow_unaligned_fallback {
        for (i, span) in spans.iter().enumerate() {
            if span.used == 0 || span.count_pages < need_pages {
                continue;
            }
            let s_start = span.start_page;
            if s_start.checked_add(span.count_pages).is_none() {
                continue;
            }
            match best {
                None => best = Some((i, s_start)),
                Some((_, best_start)) if s_start < best_start => best = Some((i, s_start)),
                Some(_) => {}
            }
        }
    }

    let (best_idx, best_start) = best?;
    let best_span = *spans.get(best_idx)?;
    let s_start = best_span.start_page;
    let s_end = s_start.checked_add(best_span.count_pages)?;
    let tail_start = best_start.checked_add(need_pages)?;
    if tail_start > s_end {
        return None;
    }

    if best_start > s_start {
        let free_slot = first_free?;
        *spans.get_mut(free_slot)? = GclSpan {
            start_page: s_start,
            count_pages: best_start - s_start,
            used: 1,
        };
    }

    let tail_count = s_end - tail_start;
    let slot = spans.get_mut(best_idx)?;
    if tail_count == 0 {
        *slot = GclSpan::default();
    } else {
        *slot = GclSpan {
            start_page: tail_start,
            count_pages: tail_count,
            used: 1,
        };
    }

    Some(best_start)
}

/// Return `[start_page, start_page + page_count)` back into `spans`,
/// coalescing with adjacent left and/or right free spans.
///
/// Rejects zero-length, wrapping, or overlapping returns without mutating the
/// table. If the table is full and neither neighbor matches, the call is a
/// safe no-op matching `GclReturnSpanCoalesced`.
pub fn span_return_coalesced(spans: &mut [GclSpan], start_page: u64, page_count: u64) {
    if page_count == 0 || spans.is_empty() {
        return;
    }
    let Some(end_page) = start_page.checked_add(page_count) else {
        return;
    };

    let mut left_idx: Option<usize> = None;
    let mut right_idx: Option<usize> = None;
    let mut empty_idx: Option<usize> = None;

    for (i, span) in spans.iter().enumerate() {
        if span.used == 0 {
            if empty_idx.is_none() {
                empty_idx = Some(i);
            }
            continue;
        }
        if span.count_pages == 0 {
            continue;
        }
        let Some(s_end) = span.start_page.checked_add(span.count_pages) else {
            continue;
        };
        if start_page < s_end && span.start_page < end_page {
            return;
        }
        if s_end == start_page {
            left_idx = Some(i);
        } else if end_page == span.start_page {
            right_idx = Some(i);
        }
    }

    match (left_idx, right_idx) {
        (Some(l), Some(r)) if l != r => {
            let (Some(ls), Some(rs)) = (spans.get(l).copied(), spans.get(r).copied()) else { return; };
            let Some(merged) = ls.count_pages.checked_add(page_count).and_then(|v| v.checked_add(rs.count_pages)) else { return; };
            if let Some(lm) = spans.get_mut(l) { lm.count_pages = merged; }
            if let Some(rm) = spans.get_mut(r) { *rm = GclSpan::default(); }
        }
        (Some(l), _) => {
            let Some(lm) = spans.get_mut(l) else { return; };
            let Some(merged) = lm.count_pages.checked_add(page_count) else { return; };
            lm.count_pages = merged;
        }
        (None, Some(r)) => {
            let Some(rm) = spans.get_mut(r) else { return; };
            let Some(merged) = rm.count_pages.checked_add(page_count) else { return; };
            rm.start_page = start_page;
            rm.count_pages = merged;
        }
        (None, None) => {
            if let Some(slot) = empty_idx.and_then(|idx| spans.get_mut(idx)) {
                *slot = GclSpan {
                    start_page,
                    count_pages: page_count,
                    used: 1,
                };
            }
        }
    }
}

/// Convert a raw `(ptr, count)` pair to a mutable slice after null, alignment,
/// and byte-length overflow checks.
///
/// # Safety
/// When non-null and `count > 0`, `ptr` must be valid for reads and writes of
/// `count` initialized `T` elements without aliasing.
unsafe fn mut_slice_checked<'a, T>(ptr: *mut T, count: u32) -> Option<&'a mut [T]> {
    let len = count as usize;
    if len == 0 || ptr.is_null() || !ptr.is_aligned() {
        return None;
    }
    let bytes = size_of::<T>().checked_mul(len)?;
    if bytes > isize::MAX as usize {
        return None;
    }
    // SAFETY: Caller guarantees validity and non-aliasing; null, alignment, and
    // isize::MAX byte-size overflow are verified above.
    Some(unsafe { slice::from_raw_parts_mut(ptr, len) })
}

unsafe fn ref_slice_checked<'a, T>(ptr: *const T, count: u32) -> Option<&'a [T]> {
    let len = count as usize;
    if len == 0 || ptr.is_null() || !ptr.is_aligned() {
        return None;
    }
    let bytes = size_of::<T>().checked_mul(len)?;
    if bytes > isize::MAX as usize {
        return None;
    }
    Some(unsafe { slice::from_raw_parts(ptr, len) })
}

/// Sum all free pages across `spans` (`GclHwQueryFreeVram`).
pub fn span_total_free_pages(spans: &[GclSpan]) -> u64 {
    let mut total = 0u64;
    for span in spans {
        if span.used != 0 {
            total = total.saturating_add(span.count_pages);
        }
    }
    total
}

/// Lowest-address fitting allocation from 32-bit low-VA `GclVaSpan` free table (`GclHwMapPagesInternal`).
pub fn va_span_alloc(spans: &mut [GclVaSpan], need_pages: u32) -> Option<u32> {
    if need_pages == 0 || spans.is_empty() {
        return None;
    }
    let mut best: Option<(usize, u32)> = None;
    for (i, span) in spans.iter().enumerate() {
        if span.used == 0 || span.count < need_pages {
            continue;
        }
        if span.start.checked_add(span.count).is_none() {
            continue;
        }
        match best {
            None => best = Some((i, span.start)),
            Some((_, best_start)) if span.start < best_start => best = Some((i, span.start)),
            Some(_) => {}
        }
    }
    let (best_idx, start_page) = best?;
    let slot = spans.get_mut(best_idx)?;
    let new_start = slot.start.checked_add(need_pages)?;
    let rem = slot.count.checked_sub(need_pages)?;
    if rem == 0 {
        *slot = GclVaSpan::default();
    } else {
        slot.start = new_start;
        slot.count = rem;
    }
    Some(start_page)
}

/// Return `[start_page, start_page + page_count)` into 32-bit `GclVaSpan` table with full
/// 3-way (`left + freed + right`) coalescing (`GclHwUnmapPages`).
pub fn va_span_return_coalesced(spans: &mut [GclVaSpan], start_page: u32, page_count: u32) {
    if page_count == 0 || spans.is_empty() {
        return;
    }
    let Some(end_page) = start_page.checked_add(page_count) else {
        return;
    };

    let mut left_idx: Option<usize> = None;
    let mut right_idx: Option<usize> = None;
    let mut empty_idx: Option<usize> = None;

    for (i, span) in spans.iter().enumerate() {
        if span.used == 0 {
            if empty_idx.is_none() {
                empty_idx = Some(i);
            }
            continue;
        }
        if span.count == 0 {
            continue;
        }
        let Some(s_end) = span.start.checked_add(span.count) else {
            continue;
        };
        if start_page < s_end && span.start < end_page {
            return;
        }
        if s_end == start_page {
            left_idx = Some(i);
        } else if end_page == span.start {
            right_idx = Some(i);
        }
    }

    match (left_idx, right_idx) {
        (Some(l), Some(r)) if l != r => {
            let (Some(ls), Some(rs)) = (spans.get(l).copied(), spans.get(r).copied()) else {
                return;
            };
            let Some(merged) = ls
                .count
                .checked_add(page_count)
                .and_then(|v| v.checked_add(rs.count))
            else {
                return;
            };
            if let Some(lm) = spans.get_mut(l) {
                lm.count = merged;
            }
            if let Some(rm) = spans.get_mut(r) {
                *rm = GclVaSpan::default();
            }
        }
        (Some(l), _) => {
            let Some(lm) = spans.get_mut(l) else { return };
            let Some(merged) = lm.count.checked_add(page_count) else { return };
            lm.count = merged;
        }
        (None, Some(r)) => {
            let Some(rm) = spans.get_mut(r) else { return };
            let Some(merged) = rm.count.checked_add(page_count) else { return };
            rm.start = start_page;
            rm.count = merged;
        }
        (None, None) => {
            if let Some(slot) = empty_idx.and_then(|idx| spans.get_mut(idx)) {
                *slot = GclVaSpan {
                    start: start_page,
                    count: page_count,
                    used: 1,
                };
            }
        }
    }
}

/// C-callable wrapper for `span_alloc_aligned`.
///
/// Returns `1` on success (writing the allocated start page to `*out_start_page`)
/// and `0` on invalid pointers, misalignment, or insufficient space.
///
/// # Safety
/// Caller must hold the span-table lock and pass valid pointers for the given
/// `max_spans` count (or null to trigger a safe `0` return).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_span_alloc(
    spans: *mut GclSpan,
    max_spans: u32,
    need_pages: u64,
    align_2m_threshold: u64,
    allow_unaligned_fallback: u8,
    out_start_page: *mut u64,
) -> u8 {
    if out_start_page.is_null() || !out_start_page.is_aligned() {
        return 0;
    }
    let Some(table) = (unsafe { mut_slice_checked(spans, max_spans) }) else {
        return 0;
    };
    match span_alloc_aligned(
        table,
        need_pages,
        align_2m_threshold,
        allow_unaligned_fallback != 0,
    ) {
        Some(start) => {
            // SAFETY: out_start_page is checked non-null and aligned above.
            unsafe {
                out_start_page.write(start);
            }
            1
        }
        None => 0,
    }
}

/// Allocate `need_pages` contiguous pages from the highest 2 MiB-aligned region
/// in `spans` (`GclHwAllocVramTop`).
///
/// If splitting both a non-empty prefix and a non-empty tail is required, checks
/// for a free slot first so the tail is never silently lost when the table is full.
pub fn span_alloc_top(spans: &mut [GclSpan], need_pages: u64, align_pages: u64) -> Option<u64> {
    if need_pages == 0 || spans.is_empty() || align_pages == 0 || !align_pages.is_power_of_two() {
        return None;
    }
    let align_mask = align_pages - 1;
    let has_free_slot = spans.iter().any(|s| s.used == 0);

    let mut best: Option<(usize, u64)> = None;
    for (i, span) in spans.iter().enumerate() {
        if span.used == 0 || span.count_pages < need_pages {
            continue;
        }
        let s_start = span.start_page;
        let Some(s_end) = s_start.checked_add(span.count_pages) else {
            continue;
        };
        let cand = (s_end - need_pages) & !align_mask;
        if cand < s_start || (s_end - cand) < need_pages {
            continue;
        }
        let tail = s_end - cand - need_pages;
        if cand > s_start && tail > 0 && !has_free_slot {
            continue;
        }
        match best {
            None => best = Some((i, cand)),
            Some((_, best_start)) if cand > best_start => best = Some((i, cand)),
            Some(_) => {}
        }
    }

    let (best_idx, best_start) = best?;
    let best_span = *spans.get(best_idx)?;
    let s_start = best_span.start_page;
    let s_end = s_start.checked_add(best_span.count_pages)?;
    let tail_start = best_start.checked_add(need_pages)?;
    if tail_start > s_end {
        return None;
    }
    let tail = s_end - tail_start;
    let prefix = best_start - s_start;
    let slot = spans.get_mut(best_idx)?;
    if prefix == 0 {
        *slot = GclSpan::default();
    } else {
        slot.count_pages = prefix;
    }
    if tail > 0 {
        span_return_coalesced(spans, tail_start, tail);
    }
    Some(best_start)
}

/// C-callable wrapper for `span_alloc_top` with 2 MiB (`ALIGN_2M_PAGES`) alignment.
///
/// # Safety
/// Caller must hold the span-table lock and pass valid pointers for `max_spans`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_span_alloc_top(
    spans: *mut GclSpan,
    max_spans: u32,
    need_pages: u64,
    out_start_page: *mut u64,
) -> u8 {
    if out_start_page.is_null() || !out_start_page.is_aligned() {
        return 0;
    }
    let Some(table) = (unsafe { mut_slice_checked(spans, max_spans) }) else {
        return 0;
    };
    match span_alloc_top(table, need_pages, ALIGN_2M_PAGES) {
        Some(start) => {
            unsafe {
                out_start_page.write(start);
            }
            1
        }
        None => 0,
    }
}

/// C-callable wrapper for `span_return_coalesced`.
///
/// Safely no-ops on null/misaligned pointers, zero count, overflow, or overlap.
///
/// # Safety
/// Caller must hold the span-table lock and pass a valid pointer for
/// `max_spans` elements (or null to safely no-op).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_span_return_coalesced(
    spans: *mut GclSpan,
    max_spans: u32,
    start_page: u64,
    page_count: u64,
) {
    let Some(table) = (unsafe { mut_slice_checked(spans, max_spans) }) else {
        return;
    };
    span_return_coalesced(table, start_page, page_count);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_span_total_free_pages(
    spans: *const GclSpan,
    max_spans: u32,
) -> u64 {
    let Some(table) = (unsafe { ref_slice_checked(spans, max_spans) }) else {
        return 0;
    };
    span_total_free_pages(table)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_va_span_alloc(
    spans: *mut GclVaSpan,
    max_spans: u32,
    need_pages: u32,
    out_start_page: *mut u32,
) -> u8 {
    if out_start_page.is_null() || !out_start_page.is_aligned() {
        return 0;
    }
    let Some(table) = (unsafe { mut_slice_checked(spans, max_spans) }) else {
        return 0;
    };
    match va_span_alloc(table, need_pages) {
        Some(start) => {
            unsafe {
                out_start_page.write(start);
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_va_span_return_coalesced(
    spans: *mut GclVaSpan,
    max_spans: u32,
    start_page: u32,
    page_count: u32,
) {
    let Some(table) = (unsafe { mut_slice_checked(spans, max_spans) }) else {
        return;
    };
    va_span_return_coalesced(table, start_page, page_count);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total_free(spans: &[GclSpan]) -> u64 {
        spans
            .iter()
            .filter(|s| s.used != 0)
            .map(|s| s.count_pages)
            .sum()
    }

    fn used_count(spans: &[GclSpan]) -> usize {
        spans.iter().filter(|s| s.used != 0).count()
    }

    fn assert_no_overlaps(spans: &[GclSpan]) {
        let mut active: [(u64, u64); 32] = [(0, 0); 32];
        let mut n = 0;
        for s in spans {
            if s.used != 0 && s.count_pages > 0 {
                let end = s.start_page.checked_add(s.count_pages).unwrap();
                active[n] = (s.start_page, end);
                n += 1;
            }
        }
        for i in 0..n {
            for j in (i + 1)..n {
                let (a0, a1) = active[i];
                let (b0, b1) = active[j];
                assert!(
                    a1 <= b0 || b1 <= a0,
                    "overlap between [{a0}, {a1}) and [{b0}, {b1})"
                );
            }
        }
    }

    #[test]
    fn struct_abi_layout_matches_gcl_vram_span() {
        assert_eq!(size_of::<GclSpan>(), 24);
        assert_eq!(align_of::<GclSpan>(), 8);
        assert_eq!(offset_of!(GclSpan, start_page), 0);
        assert_eq!(offset_of!(GclSpan, count_pages), 8);
        assert_eq!(offset_of!(GclSpan, used), 16);
    }

    #[test]
    fn alloc_aligned_splits_prefix_and_tail() {
        let mut spans = [GclSpan::default(); 8];
        spans[0] = GclSpan {
            start_page: 13,
            count_pages: 2048,
            used: 1,
        };

        let got = span_alloc_aligned(&mut spans, 512, ALIGN_2M_PAGES, true);
        assert_eq!(got, Some(512));
        assert_eq!(total_free(&spans), 2048 - 512);
        assert_eq!(used_count(&spans), 2);
        assert_no_overlaps(&spans);
        assert!(spans.contains(&GclSpan {
            start_page: 13,
            count_pages: 499,
            used: 1,
        }));
        assert!(spans.contains(&GclSpan {
            start_page: 1024,
            count_pages: 1037,
            used: 1,
        }));
    }

    #[test]
    fn alloc_below_threshold_is_unaligned() {
        let mut spans = [GclSpan::default(); 4];
        spans[0] = GclSpan {
            start_page: 7,
            count_pages: 1000,
            used: 1,
        };

        assert_eq!(span_alloc_aligned(&mut spans, 64, ALIGN_2M_PAGES, false), Some(7));
        assert_eq!(total_free(&spans), 936);
        assert_eq!(spans[0].start_page, 71);
        assert_eq!(spans[0].count_pages, 936);
    }

    #[test]
    fn alloc_threshold_zero_disables_alignment() {
        let mut spans = [GclSpan::default(); 4];
        spans[0] = GclSpan {
            start_page: 5,
            count_pages: 2048,
            used: 1,
        };

        assert_eq!(span_alloc_aligned(&mut spans, 512, 0, false), Some(5));
        assert_eq!(total_free(&spans), 1536);
    }

    #[test]
    fn alloc_picks_lowest_aligned_span_even_out_of_order() {
        let mut spans = [GclSpan::default(); 8];
        spans[0] = GclSpan { start_page: 4096, count_pages: 1024, used: 1 };
        spans[1] = GclSpan { start_page: 100, count_pages: 200, used: 1 };
        spans[2] = GclSpan { start_page: 1000, count_pages: 600, used: 1 };
        spans[3] = GclSpan { start_page: 2048, count_pages: 512, used: 1 };

        assert_eq!(span_alloc_aligned(&mut spans, 512, ALIGN_2M_PAGES, false), Some(1024));
        assert_eq!(total_free(&spans), 1024 + 200 + 600 + 512 - 512);
        assert_no_overlaps(&spans);
    }

    #[test]
    fn alloc_unaligned_fallback_toggle() {
        let mut spans = [GclSpan::default(); 4];
        spans[0] = GclSpan {
            start_page: 100,
            count_pages: 800,
            used: 1,
        };

        assert_eq!(span_alloc_aligned(&mut spans, 512, ALIGN_2M_PAGES, false), None);
        assert_eq!(total_free(&spans), 800);

        assert_eq!(span_alloc_aligned(&mut spans, 512, ALIGN_2M_PAGES, true), Some(100));
        assert_eq!(spans[0], GclSpan { start_page: 612, count_pages: 288, used: 1 });
    }

    #[test]
    fn alloc_full_table_prefers_naturally_aligned_else_respects_fallback() {
        let mut spans = [
            GclSpan { start_page: 10, count_pages: 2000, used: 1 },
            GclSpan { start_page: 4096, count_pages: 512, used: 1 },
        ];
        assert_eq!(span_alloc_aligned(&mut spans, 512, ALIGN_2M_PAGES, false), Some(4096));
        assert_eq!(spans[1].used, 0);

        assert_eq!(span_alloc_aligned(&mut spans, 512, ALIGN_2M_PAGES, false), Some(512));
        assert_no_overlaps(&spans);

        let mut full = [
            GclSpan { start_page: 10, count_pages: 1000, used: 1 },
            GclSpan { start_page: 5000, count_pages: 100, used: 1 },
        ];
        assert_eq!(span_alloc_aligned(&mut full, 512, ALIGN_2M_PAGES, false), None);
        assert_eq!(span_alloc_aligned(&mut full, 512, ALIGN_2M_PAGES, true), Some(10));
        assert_eq!(total_free(&full), 488 + 100);
        assert_no_overlaps(&full);
    }

    #[test]
    fn alloc_exact_fit_clears_slot() {
        let mut spans = [GclSpan { start_page: 512, count_pages: 512, used: 1 }; 1];
        assert_eq!(span_alloc_aligned(&mut spans, 512, ALIGN_2M_PAGES, false), Some(512));
        assert_eq!(spans[0], GclSpan::default());
        assert_eq!(span_alloc_aligned(&mut spans, 1, 0, true), None);
    }

    #[test]
    fn coalesce_left_right_both_and_insert() {
        let mut spans = [GclSpan::default(); 8];

        span_return_coalesced(&mut spans, 100, 50);
        span_return_coalesced(&mut spans, 200, 50);
        assert_eq!(used_count(&spans), 2);
        assert_eq!(total_free(&spans), 100);

        span_return_coalesced(&mut spans, 150, 20);
        assert_eq!(used_count(&spans), 2);
        assert!(spans.contains(&GclSpan { start_page: 100, count_pages: 70, used: 1 }));

        span_return_coalesced(&mut spans, 190, 10);
        assert_eq!(used_count(&spans), 2);
        assert!(spans.contains(&GclSpan { start_page: 190, count_pages: 60, used: 1 }));

        span_return_coalesced(&mut spans, 170, 20);
        assert_eq!(used_count(&spans), 1);
        assert_eq!(total_free(&spans), 150);
        assert!(spans.contains(&GclSpan { start_page: 100, count_pages: 150, used: 1 }));
    }

    #[test]
    fn coalesce_both_when_right_appears_before_left() {
        let mut spans = [
            GclSpan { start_page: 300, count_pages: 100, used: 1 },
            GclSpan { start_page: 100, count_pages: 100, used: 1 },
            GclSpan::default(),
        ];
        span_return_coalesced(&mut spans, 200, 100);
        assert_eq!(used_count(&spans), 1);
        assert_eq!(total_free(&spans), 300);
        assert_eq!(spans[0], GclSpan::default());
        assert_eq!(spans[1], GclSpan { start_page: 100, count_pages: 300, used: 1 });
    }

    #[test]
    fn coalesce_full_table_can_still_merge_but_drops_disjoint() {
        let mut spans = [
            GclSpan { start_page: 0, count_pages: 10, used: 1 },
            GclSpan { start_page: 20, count_pages: 10, used: 1 },
        ];
        span_return_coalesced(&mut spans, 100, 10);
        assert_eq!(total_free(&spans), 20);

        span_return_coalesced(&mut spans, 10, 10);
        assert_eq!(used_count(&spans), 1);
        assert_eq!(total_free(&spans), 30);
    }

    #[test]
    fn zero_overflow_overlap_and_nonzero_c_boolean() {
        let mut spans = [GclSpan::default(); 4];
        assert_eq!(span_alloc_aligned(&mut [], 1, 0, true), None);
        assert_eq!(span_alloc_aligned(&mut spans, 0, 512, true), None);
        span_return_coalesced(&mut spans, 0, 0);
        span_return_coalesced(&mut spans, u64::MAX - 5, 10);
        assert_eq!(used_count(&spans), 0);

        spans[0] = GclSpan { start_page: u64::MAX - 10, count_pages: 20, used: 1 };
        spans[1] = GclSpan { start_page: 1024, count_pages: 512, used: 0xFF };
        assert_eq!(span_alloc_aligned(&mut spans, 512, 512, false), Some(1024));

        spans[0] = GclSpan { start_page: 100, count_pages: 50, used: 1 };
        span_return_coalesced(&mut spans, 120, 40);
        assert_eq!(spans[0], GclSpan { start_page: 100, count_pages: 50, used: 1 });
        assert_eq!(total_free(&spans), 50);

        spans[1] = GclSpan { start_page: u64::MAX - 10, count_pages: 10, used: 1 };
        assert_eq!(span_alloc_aligned(&mut spans, 50, 0, false), Some(100));
        assert_eq!(span_alloc_aligned(&mut spans, 10, 1, false), None);
        assert_eq!(span_alloc_aligned(&mut spans, 10, 1, true), Some(u64::MAX - 10));
        span_return_coalesced(&mut spans, u64::MAX - 10, 10);
        assert!(spans.contains(&GclSpan { start_page: u64::MAX - 10, count_pages: 10, used: 1 }));
    }

    #[test]
    fn fragmentation_roundtrip_zero_leaks() {
        let mut spans = [GclSpan::default(); 32];
        spans[0] = GclSpan { start_page: 0, count_pages: 8192, used: 1 };

        let mut allocs: [(u64, u64); 12] = [(0, 0); 12];
        let sizes: [u64; 12] = [3, 512, 17, 1024, 1, 512, 33, 64, 512, 7, 256, 513];
        for (i, &sz) in sizes.iter().enumerate() {
            let start = span_alloc_aligned(&mut spans, sz, ALIGN_2M_PAGES, true).unwrap();
            if sz >= ALIGN_2M_PAGES {
                assert_eq!(start % ALIGN_2M_PAGES, 0);
            }
            allocs[i] = (start, sz);
            assert_no_overlaps(&spans);
        }

        for &idx in &[1, 5, 3, 2, 0, 4, 8, 10, 9, 11, 7, 6] {
            let (s, n) = allocs[idx];
            span_return_coalesced(&mut spans, s, n);
            assert_no_overlaps(&spans);
        }
        assert_eq!(used_count(&spans), 1);
        assert_eq!(total_free(&spans), 8192);
        assert!(spans.contains(&GclSpan { start_page: 0, count_pages: 8192, used: 1 }));
    }

    #[test]
    fn ffi_wrappers_validate_null_alignment_and_roundtrip() {
        let mut spans = [GclSpan::default(); 8];
        spans[0] = GclSpan { start_page: 1, count_pages: 2048, used: 1 };
        let mut out = 0u64;

        unsafe {
            assert_eq!(gcl_rs_span_alloc(core::ptr::null_mut(), 8, 16, 0, 1, &mut out), 0);
            assert_eq!(gcl_rs_span_alloc(spans.as_mut_ptr(), 0, 16, 0, 1, &mut out), 0);
            assert_eq!(gcl_rs_span_alloc(spans.as_mut_ptr(), 8, 16, 0, 1, core::ptr::null_mut()), 0);
            gcl_rs_span_return_coalesced(core::ptr::null_mut(), 8, 0, 10);
            gcl_rs_span_return_coalesced(spans.as_mut_ptr(), 0, 0, 10);

            let mut raw = [0u8; 64];
            let unaligned_spans = raw.as_mut_ptr().add(1) as *mut GclSpan;
            let unaligned_out = raw.as_mut_ptr().add(1) as *mut u64;
            assert_eq!(gcl_rs_span_alloc(unaligned_spans, 1, 1, 0, 1, &mut out), 0);
            assert_eq!(gcl_rs_span_alloc(spans.as_mut_ptr(), 8, 1, 0, 1, unaligned_out), 0);
            gcl_rs_span_return_coalesced(unaligned_spans, 1, 0, 1);

            assert_eq!(gcl_rs_span_alloc(spans.as_mut_ptr(), 8, 512, 512, 0, &mut out), 1);
            assert_eq!(out, 512);
            assert_eq!(total_free(&spans), 1536);

            gcl_rs_span_return_coalesced(spans.as_mut_ptr(), 8, out, 512);
            assert_eq!(used_count(&spans), 1);
            assert_eq!(total_free(&spans), 2048);

            // Top-down allocation checks (prefix + tail split, exact fit, full-table safety).
            spans = [GclSpan::default(); 8];
            spans[0] = GclSpan { start_page: 100, count_pages: 4000, used: 1 };
            spans[1] = GclSpan { start_page: 5000, count_pages: 3000, used: 1 };
            // s_end = 8000; 8000 - 512 = 7488; aligned down to 512 -> 7168 (tail = 320, prefix = 2168)
            assert_eq!(gcl_rs_span_alloc_top(spans.as_mut_ptr(), 8, 512, &mut out), 1);
            assert_eq!(out, 7168);
            assert_eq!(total_free(&spans), 4000 + 3000 - 512);
            assert_no_overlaps(&spans);
            gcl_rs_span_return_coalesced(spans.as_mut_ptr(), 8, out, 512);
            assert_eq!(total_free(&spans), 7000);
            assert_eq!(used_count(&spans), 2);

            // Exact fit clears slot cleanly.
            let mut one = [GclSpan { start_page: 1024, count_pages: 512, used: 1 }];
            assert_eq!(span_alloc_top(&mut one, 512, ALIGN_2M_PAGES), Some(1024));
            assert_eq!(used_count(&one), 0);

            // Full table refuses a 3-way split (prefix + alloc + tail) rather than dropping tail.
            let mut full = [GclSpan { start_page: 100, count_pages: 4000, used: 1 }];
            assert_eq!(span_alloc_top(&mut full, 512, ALIGN_2M_PAGES), None);
            assert_eq!(full[0].count_pages, 4000);

            // Null/unaligned safety.
            assert_eq!(gcl_rs_span_alloc_top(core::ptr::null_mut(), 8, 512, &mut out), 0);
            assert_eq!(gcl_rs_span_alloc_top(spans.as_mut_ptr(), 8, 512, core::ptr::null_mut()), 0);
            assert_eq!(gcl_rs_span_total_free_pages(spans.as_ptr(), 8), 7000);
            assert_eq!(gcl_rs_span_total_free_pages(core::ptr::null(), 8), 0);
        }
    }

    #[test]
    fn va_span_32bit_lowest_fit_and_three_way_coalesce() {
        assert_eq!(size_of::<GclVaSpan>(), 12);
        assert_eq!(align_of::<GclVaSpan>(), 4);
        assert_eq!(offset_of!(GclVaSpan, used), 8);

        let mut va = [GclVaSpan::default(); 8];
        va[0] = GclVaSpan { start: 8704, count: 1000, used: 1 };
        let mut s0 = 0u32;
        let mut s1 = 0u32;
        let mut s2 = 0u32;
        unsafe {
            assert_eq!(gcl_rs_va_span_alloc(va.as_mut_ptr(), 8, 100, &mut s0), 1);
            assert_eq!(gcl_rs_va_span_alloc(va.as_mut_ptr(), 8, 200, &mut s1), 1);
            assert_eq!(gcl_rs_va_span_alloc(va.as_mut_ptr(), 8, 150, &mut s2), 1);
            assert_eq!((s0, s1, s2), (8704, 8804, 9004));

            // Free s0 (left) and s2 (right falls into tail [9154..9704]), leaving gap s1 [8804..9004)
            gcl_rs_va_span_return_coalesced(va.as_mut_ptr(), 8, s0, 100);
            gcl_rs_va_span_return_coalesced(va.as_mut_ptr(), 8, s2, 150);
            assert_eq!(va.iter().filter(|x| x.used != 0).count(), 2);

            // Free middle s1 -> MUST 3-way merge [8704..8804) + [8804..9004) + [9004..9704) into 1 span!
            gcl_rs_va_span_return_coalesced(va.as_mut_ptr(), 8, s1, 200);
            assert_eq!(va.iter().filter(|x| x.used != 0).count(), 1);
            assert!(va.contains(&GclVaSpan { start: 8704, count: 1000, used: 1 }));

            // Reject overlap, overflow, and null pointers cleanly.
            gcl_rs_va_span_return_coalesced(va.as_mut_ptr(), 8, 8800, 50);
            gcl_rs_va_span_return_coalesced(va.as_mut_ptr(), 8, u32::MAX - 4, 10);
            assert!(va.contains(&GclVaSpan { start: 8704, count: 1000, used: 1 }));
            assert_eq!(gcl_rs_va_span_alloc(core::ptr::null_mut(), 8, 10, &mut s0), 0);
            assert_eq!(gcl_rs_va_span_alloc(va.as_mut_ptr(), 8, 10, core::ptr::null_mut()), 0);
        }
    }
}
