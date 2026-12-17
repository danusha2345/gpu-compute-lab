// SPDX-License-Identifier: GPL-2.0-only
//! A group of GPFIFO entries under one PUT. The first 14 pages retain the
//! single-launch ABI. Further slots have private arguments and completion
//! words, sharing only the immutable SM86 code and prefetch page.
use super::*;

#[cfg(test)]
#[path = "gr_batch_tests.rs"]
mod tests;

#[repr(C)]
struct Slot {
    push: Words,
    signal: Words,
    src: Words,
    dst: Words,
    cb: Words,
    qmd: Words,
}

const _: () = assert!(size_of::<Slot>() == 6 * 4096);

struct Group {
    dma: u64,
    context: u64,
    first: u32,
    end: u32, // exclusive
    depth: u32,
}

impl Group {
    fn job(&self, lane: u32) -> Job {
        stream_job(self.dma, self.context, self.first + lane)
    }
}

#[inline(never)]
fn extra_tables(m: &mut Image, g: &Group) -> Option<()> {
    for lane in 1..g.depth {
        let pa = g.dma + (14 + 6 * u64::from(lane - 1)) * PAGE;
        for (physical, slot) in [3, 5, 7, 9, 14, 16].into_iter().enumerate() {
            let access = match slot {
                5 | 9 | 16 => Access::ReadWrite,
                _ => Access::ReadOnly,
            };
            let va = WINDOW + (32 * u64::from(lane) + slot) * PAGE;
            let index = mmu::path(va)?[4];
            *m.tables[4].get_mut(index)? =
                mmu::pte(pa + physical as u64 * PAGE, Sys, access, false)?.to_le();
        }
    }
    Some(())
}

#[inline(never)]
fn fill_slot(slot: &mut Slot, job: &Job, va: u64) -> Result<(), i32> {
    let launch = gpu::Launch {
        code: WINDOW + 11 * PAGE,
        constants: va + 14 * PAGE,
        qmd: va + 16 * PAGE,
        signal: va + 5 * PAGE,
        src: va + 7 * PAGE,
        dst: va + 9 * PAGE,
        count: job.count,
        base: job.base,
        tag: job.tag,
    };
    launch.encode(
        slot.push.first_chunk_mut().ok_or(INVALID)?,
        slot.qmd.first_chunk_mut().ok_or(INVALID)?,
        slot.cb.first_chunk_mut().ok_or(INVALID)?,
    )?;
    slot.signal[0] = 0;
    for (i, (src, dst)) in slot.src.iter_mut().zip(&mut slot.dst).enumerate() {
        let i = i as u32;
        let x = i.wrapping_mul(0x94d0_49bb) ^ 0x81ff_23ab ^ job.seq.wrapping_mul(0x9e37_79b9);
        *src = x.to_le();
        *dst = if i < job.count {
            !(x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223) ^ job.base.wrapping_add(i))
        } else {
            x ^ job.tag
        }
        .to_le();
    }
    Ok(())
}

#[inline(never)]
fn prepare(m: &mut Image, slots: &mut [Slot], g: &Group) -> Result<(), i32> {
    if g.first == 0 {
        build(m, &g.job(0))?;
        extra_tables(m, g).ok_or(INVALID)?;
    } else {
        populate(m, &g.job(0))?;
    }
    for (i, slot) in slots.iter_mut().enumerate() {
        let lane = i as u32 + 1;
        if g.first + lane >= g.end {
            // A short tail follows a verified, fully retired group.
            // SAFETY: this is exactly one private slot containing only u32s.
            unsafe { core::ptr::write_bytes(slot, 0, 1) };
            continue;
        }
        let job = g.job(lane);
        let va = WINDOW + u64::from(lane) * 32 * PAGE;
        fill_slot(slot, &job, va)?;
        m.ring[(job.seq & 511) as usize] =
            gpfifo::encode(va + 3 * PAGE, (gpu::PUSH_WORDS * 4) as u32, false)
                .ok_or(INVALID)?
                .to_le();
    }
    Ok(())
}

// Independently derive each leaf, including all unmapped holes. Never
// follow addresses in the image. Only the original window maps code.
fn leaf(g: &Group, slot: u32) -> u64 {
    let lane = slot / 32;
    if lane >= g.depth {
        return 0;
    }
    let sub = slot % 32;
    let page = match (lane, sub) {
        (0, 1 | 3 | 5 | 7 | 9 | 11) => 5 + sub / 2,
        (0, 12) => 13,
        (0, 14) => 11,
        (0, 16) => 12,
        (_, 3 | 5 | 7 | 9) => 7 + lane * 6 + sub / 2,
        (_, 14) => 12 + lane * 6,
        (_, 16) => 13 + lane * 6,
        _ => return 0,
    };
    let flags = match sub {
        5 | 9 | 16 => 0x0600_0000_0000_008d,
        _ => 0x0600_0000_0000_00cd,
    };
    ((g.dma + u64::from(page) * 4096) >> 4) | flags
}

#[inline(never)]
fn check_tables(m: &Image, g: &Group) -> Check {
    for (level, table) in m.tables.iter().chain(core::iter::once(&m.ring)).enumerate() {
        for (i, &raw) in table.iter().enumerate() {
            let expected = match (level, i) {
                (0, 0) | (1, 2) | (2, 2) | (3, 3) => {
                    ((g.dma + (level + 1) as u64 * 4096) >> 4) | 0xc
                }
                (2, 3) => (g.context >> 4) | 0xc,
                (4, _) => leaf(g, i as u32),
                (5, _) if (i as u32) < g.end => {
                    // The last group can span entries 511,0,...,5. With
                    // seven lanes the new slots differ from the old ones.
                    let seq = if i as u32 + 512 < g.end {
                        i as u32 + 512
                    } else {
                        i as u32
                    };
                    let lane = seq.checked_rem(g.depth).ok_or(INVALID)?;
                    0x0000_3080_4020_3000 + (u64::from(lane) << 17)
                }
                _ => 0,
            };
            let diff = u64::from_le(raw) ^ expected;
            if diff != 0 {
                return Err((level * 4096 + i * 8) as i32 + (diff.trailing_zeros() / 8) as i32);
            }
        }
    }
    Ok(())
}

// The first descriptor is independently verified by the single-job oracle.
// Derive other slots from its immutable fields, with independent checks of
// each variable address, grid, input, result and tag.
#[inline(never)]
fn check_slot(m: &Image, slot: &Slot, g: &Group, i: usize, done: bool) -> Check {
    let page = 14 + i * 6;
    let lane = i as u32 + 1;
    if g.first + lane >= g.end {
        for (off, words) in [
            &slot.push,
            &slot.signal,
            &slot.src,
            &slot.dst,
            &slot.cb,
            &slot.qmd,
        ]
        .into_iter()
        .enumerate()
        {
            check_words(page + off, words, |_| 0)?;
        }
        return Ok(());
    }
    let job = g.job(lane);
    let delta = lane << 17;
    let grid = job.count.div_ceil(128);
    check_words(page, &slot.push, |k| match k {
        9 => 0x8040_2100 + (delta >> 8),
        _ => m.push.get(k).copied().unwrap_or(0),
    })?;
    check_words(page + 1, &slot.signal, |k| {
        if done && k == 0 { job.tag } else { 0 }
    })?;
    let src = |k: usize| {
        ((k as u64 * 0x94d0_49bb) ^ 0x81ff_23ab ^ (u64::from(job.seq) * 0x9e37_79b9)) as u32
    };
    check_words(page + 2, &slot.src, src)?;
    check_words(page + 3, &slot.dst, |k| {
        let x = src(k);
        if k >= job.count as usize {
            return x ^ job.tag;
        }
        let y =
            ((u64::from(x) * 1_664_525 + 1_013_904_223) ^ (u64::from(job.base) + k as u64)) as u32;
        if done { y } else { !y }
    })?;
    check_words(page + 4, &slot.cb, |k| match k {
        3 => grid,
        88 => 0x4020_7000 + delta,
        90 => 0x4020_9000 + delta,
        92 => job.count,
        93 => job.base,
        _ => m.cb.get(k).copied().unwrap_or(0),
    })?;
    check_words(page + 5, &slot.qmd, |k| match k {
        12 => grid,
        24 => 0x4020_5000 + delta,
        26 => job.tag,
        32 => 0x4020_e000 + delta,
        _ => m.qmd.get(k).copied().unwrap_or(0),
    })
}

#[inline(never)]
fn check(m: &Image, pad: &Words, slots: &[Slot], g: &Group, done: bool) -> Check {
    check_tables(m, g)?;
    let first = g.job(0);
    commands(m, &first, done)?;
    contents(m, &first, done)?;
    descriptors(m, &first)?;
    check_words(13, pad, |_| 0)?;
    for (i, slot) in slots.iter().enumerate() {
        check_slot(m, slot, g, i, done)?;
    }
    Ok(())
}

/// Modes 0 and 1 validate or initialize the pristine image. Modes 2 and
/// 3 check a completed group or return its first mismatched byte (-1 on
/// exact match). Mode 4 checks the previous group before staging the next.
/// Mode 5 checks completion then extends a private host CRC over the DST
/// pages in publication order. No errors update the caller's CRC.
///
/// # Safety
/// Caller owns a contiguous SYS image of len bytes starting at cpu and
/// mapped at dma, with a separate verified context tree at context_dma.
/// Except for mode 1, the image is initialized. No concurrent DMA or CPU
/// accesses are permitted. Check GET and every RELEASE0 and order with a
/// DMA read barrier before checking completion or reusing storage.
/// Mode 5 requires a valid, initialized, exclusively held CRC outside the
/// image. Pass a null digest for all other modes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gr_batch(
    cpu: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    mode: u32,
    first: u32,
    jobs: u32,
    depth: u32,
    context_dma: u64,
    digest: *mut u32,
) -> i32 {
    if !matches!((jobs, depth), (2, 2) | (16, 4) | (519, 7 | 8))
        || len != EXTENDED + (depth as usize - 1) * size_of::<Slot>()
        || mode > 5
        || first >= jobs
        || first.checked_rem(depth) != Some(0)
        || (mode == 1 && first != 0)
        || (mode == 4 && first == 0)
        || cpu.is_null()
        || !cpu.cast::<Image>().is_aligned()
        || cpu.addr().checked_add(len).is_none()
        || (mode == 5) == digest.is_null()
        || (!digest.is_null()
            && (!digest.is_aligned()
                || digest.addr().checked_add(size_of::<u32>()).is_none()
                || digest.addr().wrapping_sub(cpu.addr()) < len))
        || dma == 0
        || !dma.is_multiple_of(PAGE)
        || mask >= 1 << 47
        || mask & (mask + 1) != 0
        || dma.checked_add(len as u64 - 1).is_none_or(|end| end > mask)
        || context_dma == 0
        || !context_dma.is_multiple_of(PAGE)
        || context_dma
            .checked_add(PAGE - 1)
            .is_none_or(|end| end > mask)
        || context_dma.wrapping_sub(dma) < len as u64
    {
        return INVALID;
    }
    let group = Group {
        dma,
        context: context_dma,
        first,
        end: jobs.min(first + depth),
        depth,
    };
    if mode == 1 {
        // SAFETY: the caller owns this exact bounded allocation.
        unsafe { cpu.write_bytes(0, len) };
    }
    // SAFETY: three disjoint, aligned, initialized parts of the allocation.
    // Image occupies LEN, followed by one pad page and depth-1 private slots.
    let (m, pad, slots) = unsafe {
        (
            &mut *cpu.cast::<Image>(),
            &*cpu.add(LEN).cast::<Words>(),
            core::slice::from_raw_parts_mut(cpu.add(EXTENDED).cast::<Slot>(), depth as usize - 1),
        )
    };
    if mode == 4 {
        let prev = Group {
            first: first - depth,
            end: first,
            ..group
        };
        if check(m, pad, slots, &prev, true).is_err() {
            return MISMATCH;
        }
    }
    if matches!(mode, 1 | 4)
        && let Err(rc) = prepare(m, slots, &group)
    {
        return rc;
    }
    if let Err(offset) = check(m, pad, slots, &group, matches!(mode, 2 | 3 | 5)) {
        return if mode == 3 { offset } else { MISMATCH };
    }
    if mode == 3 {
        return -1;
    }
    if mode == 5 {
        // SAFETY: checked outside the image, caller holds the CRC exclusively.
        let mut crc = extend_crc(unsafe { *digest }, &m.dst);
        for slot in slots.iter().take((group.end - first - 1) as usize) {
            crc = extend_crc(crc, &slot.dst);
        }
        unsafe { *digest = crc };
    }
    0
}
