// SPDX-License-Identifier: GPL-2.0-only
//! Isolated EDU self-test. Page tables and payloads reside in CPU scratch.
//! There is no page-directory installation or DMA to the VRAM addresses.
use crate::{
    nv_mmu::Access::{Atomic, ReadOnly, ReadWrite},
    nv_space::{Space, TABLE_WORDS},
    vram::{Arena, PAGE, Range, Slot},
};
const VA: u64 = (1 << 21) - PAGE;
const WORDS: usize = 6 * TABLE_WORDS;
const BYTES: u64 = 2 * PAGE;
const LOW: u64 = 1 << 20;
type Result<T> = core::result::Result<T, i32>;
fn check(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(-5) }
}

pub(crate) struct Report {
    pub free: u64,
    pub tables: u64,
    pub copied: u64,
    pub channel: crate::queue::channel::Stats,
}

#[inline(never)]
pub(crate) fn exercise(
    ranges: &[Range],
    device: u64,
    epoch: u64,
    scratch: &mut [u8],
) -> Result<Report> {
    // Reserve a gap through two partial pages to check outward exclusion.
    let reserved = [Range {
        start: LOW + 6 * PAGE + 1,
        end: LOW + 8 * PAGE - 1,
    }];
    let mut slots = [Slot::EMPTY; 16];
    let mut arena = Arena::new(device, epoch, ranges, &reserved, &mut slots)?;
    let initial = arena.free_bytes();
    // SAFETY: initialized exclusive scratch, all u64 bit patterns valid.
    // Alignment padding is not used. The image never leaves this call.
    let (_, image, _) = unsafe { scratch.align_to_mut::<u64>() };
    let (tables, copied) = contexts(&mut arena, image)?;
    check(arena.free_bytes() == initial)?;
    // Reuse the same allocation owner and ranges after both contexts drain.
    let channel = crate::queue::channel::exercise(&mut arena, image)?;
    check(arena.free_bytes() == initial)?;
    Ok(Report {
        channel,
        free: arena.free_bytes(),
        tables,
        copied,
    })
}

#[inline(never)]
fn contexts(arena: &mut Arena<'_>, image: &mut [u64]) -> Result<(u64, u64)> {
    let (left, rest) = image.split_at_mut_checked(WORDS).ok_or(-90)?;
    let (right, data) = rest.split_at_mut_checked(WORDS).ok_or(-90)?;
    let mut src_slots = [None];
    let mut dst_slots = [None];
    let mut src = Space::new(arena, 1, left, &mut src_slots)?;
    let mut dst = Space::new(arena, 2, right, &mut dst_slots)?;
    let source = arena.alloc(1, BYTES, 16 * PAGE)?;
    let target = arena.alloc(2, BYTES, PAGE)?;
    let from = arena.resolve(1, source)?.start;
    let to = arena.resolve(2, target)?.start;
    // The small first run ends exactly at the reserved boundary. Both
    // buffers must land outside the two disjoint table pools and the gap.
    check(from == LOW + 16 * PAGE && to == LOW + 14 * PAGE)?;
    check(dst.map(arena, source, VA, ReadWrite) == Err(-116))?;
    let a = src.map(arena, source, VA, ReadOnly)?;
    let b = dst.map(arena, target, VA, ReadWrite)?;
    check(src.complete(arena, b, Ok(())) == Err(-116))?;
    src.complete(arena, a, Ok(()))?;
    dst.complete(arena, b, Ok(()))?;
    let tables = (src.used_tables() + dst.used_tables()) as u64;
    check(tables == 12 && src.translate(b.mapping, VA, ReadOnly) == Err(-116))?;
    check(src.translate(a.mapping, VA, ReadWrite) == Err(-13))?;
    check(dst.translate(b.mapping, VA, Atomic) == Err(-13))?;
    src.mark_used(a.mapping, 7)?;
    dst.mark_used(b.mapping, 7)?;
    let copied = copy(&src, a.mapping, from, &dst, b.mapping, to, data)?;
    check(src.unmap(a.mapping, 6) == Err(-16))?;
    let revoke = src.unmap(a.mapping, 7)?;
    check(src.complete(arena, revoke, Err(-110)) == Err(-110))?;
    check(arena.free(1, source) == Err(-16) && src.close(arena) == Err(-16))?;
    check(dst.translate(b.mapping, VA + BYTES - 1, ReadOnly)? == to + BYTES - 1)?;
    src.complete(arena, revoke, Ok(()))?;
    check(src.translate(a.mapping, VA, ReadOnly) == Err(-116))?;
    arena.free(1, source)?;
    let remove = dst.unmap(b.mapping, 7)?;
    dst.complete(arena, remove, Ok(()))?;
    arena.free(2, target)?;
    check(src.used_tables() == 1 && dst.used_tables() == 1)?;
    src.close(arena)?;
    dst.close(arena)?;
    Ok((tables, copied))
}

use crate::nv_space::Mapping;
// Back each buffer with a separate CPU slice. Translate both ends of
// every page and recompute the destination pattern after the copy.
#[inline(never)]
fn copy(
    src: &Space<'_>,
    a: Mapping,
    from: u64,
    dst: &Space<'_>,
    b: Mapping,
    to: u64,
    data: &mut [u64],
) -> Result<u64> {
    const N: usize = BYTES as usize / 8;
    let (input, rest) = data.split_first_chunk_mut::<N>().ok_or(-90)?;
    let output = rest.first_chunk_mut::<N>().ok_or(-90)?;
    let pattern = |i: usize| (i as u64).wrapping_mul(0x7856_3412_efcd_ab09) ^ 0x5500_1133;
    for (i, v) in input.iter_mut().enumerate() {
        *v = pattern(i)
    }
    output.fill(0);
    let mut copied = 0;
    for offset in [0, PAGE] {
        let va = VA + offset;
        let read = src
            .translate(a, va, ReadOnly)?
            .checked_sub(from)
            .ok_or(-5)?;
        let write = dst.translate(b, va, ReadWrite)?.checked_sub(to).ok_or(-5)?;
        check(read == offset && write == offset)?;
        check(src.translate(a, va + PAGE - 1, ReadOnly)? == from + read + PAGE - 1)?;
        check(dst.translate(b, va + PAGE - 1, ReadWrite)? == to + write + PAGE - 1)?;
        let page = input
            .get((read / 8) as usize..)
            .and_then(|s| s.first_chunk::<512>())
            .ok_or(-5)?;
        *output
            .get_mut((write / 8) as usize..)
            .and_then(|s| s.first_chunk_mut::<512>())
            .ok_or(-5)? = *page;
        copied += PAGE;
    }
    check(
        core::hint::black_box(output)
            .iter()
            .enumerate()
            .all(|(i, &v)| v == pattern(i)),
    )?;
    Ok(copied)
}
