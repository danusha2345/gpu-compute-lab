// SPDX-License-Identifier: GPL-2.0-only
//! Resident program groups. One host wait per group. Additional lanes
//! start with C7C0 WAIT_FOR_IDLE to order accesses to the shared pair.
use super::*;

#[repr(C)]
struct Lane {
    push: Words,
    signal: Words,
    cb: Words,
    qmd: Words,
}
const _: () = assert!(size_of::<Lane>() == 4 * 4096);

#[inline(never)]
fn stage(image: &mut ProgramImage, slots: &mut [Lane], j: &Job, jobs: u32) -> Result<(), i32> {
    if j.seq == 0 {
        // Identity initializes the unused B sentinel. Programs live in VRAM.
        prepare(image, j, Program::Identity)?;
    }
    let m = &mut image.m;
    // Depth is even, so the first lane always reads A and writes B.
    let ops = |seq: u32| -> Result<u32, i32> {
        let i = seq.checked_rem(j.ops_count).ok_or(INVALID)?;
        Ok(((OPS + 2 * PAGE * u64::from(i)) as u32).to_le())
    };
    m.signal[0] = 0;
    m.qmd[26] = j.tag.to_le();
    m.cb[94] = ops(j.seq)?;
    m.ring[(j.seq & 511) as usize] = gpfifo::encode(WINDOW + 3 * PAGE, 48, false)
        .ok_or(INVALID)?
        .to_le();
    for (i, s) in slots.iter_mut().enumerate() {
        let lane = i as u32 + 1;
        let seq = j.seq + lane;
        let va = WINDOW + u64::from(lane) * 32 * PAGE;
        if j.seq == 0 {
            for (p, sub) in [3, 5, 14, 16].into_iter().enumerate() {
                let pa = j.dma + (15 + i as u64 * 4 + p as u64) * PAGE;
                let access = if matches!(sub, 5 | 16) {
                    Access::ReadWrite
                } else {
                    Access::ReadOnly
                };
                let leaf = mmu::path(va + sub * PAGE).ok_or(INVALID)?[4];
                *m.tables[4].get_mut(leaf).ok_or(INVALID)? =
                    mmu::pte(pa, Sys, access, false).ok_or(INVALID)?.to_le();
            }
            s.push[0] = (u32::from_le(m.push[0]) | (0x110 >> 2)).to_le();
            s.push[1] = 0;
            s.push[2..14].copy_from_slice(&m.push[..12]);
            s.push[11] = (((va + 16 * PAGE) >> 8) as u32).to_le();
            s.cb.copy_from_slice(&m.cb);
            if lane & 1 != 0 {
                s.cb.swap(88, 90);
            }
            s.qmd.copy_from_slice(&m.qmd);
            s.qmd[24] = ((va + 5 * PAGE) as u32).to_le();
            s.qmd[32] = ((va + 14 * PAGE) as u32).to_le();
        }
        if seq >= jobs {
            // SAFETY: private slot consists entirely of plain words.
            unsafe { core::ptr::write_bytes(s, 0, 1) };
            continue;
        }
        s.signal[0] = 0;
        s.cb[94] = ops(seq)?;
        s.qmd[26] = (TAG + seq).to_le();
        m.ring[(seq & 511) as usize] = gpfifo::encode(va + 3 * PAGE, 56, false)
            .ok_or(INVALID)?
            .to_le();
    }
    Ok(())
}

#[inline(never)]
fn verify_group(
    image: &ProgramImage,
    slots: &[Lane],
    j: &Job,
    jobs: u32,
    done: bool,
    result: Option<&Pair>,
) -> Check {
    let m = &image.m;
    group_mappings(m, j, true, slots.len() as u32 + 1, jobs)?;
    commands(m, j, done)?;
    if let Some([a, b]) = result {
        check_words(8, &m.src, |k| a[k])?;
        check_words(9, &m.dst, |k| b[k])?;
    } else {
        check_mirrors(m, j, Program::Identity, done)?;
    }
    check_descriptors(image, j)?;
    for (i, s) in slots.iter().enumerate() {
        let page = 15 + i * 4;
        let lane = i as u32 + 1;
        let seq = j.seq + lane;
        if seq >= jobs {
            for (off, w) in [&s.push, &s.signal, &s.cb, &s.qmd].into_iter().enumerate() {
                check_words(page + off, w, |_| 0)?;
            }
            continue;
        }
        let delta = lane << 17;
        let program = seq.checked_rem(j.ops_count).ok_or(INVALID)?;
        check_words(page, &s.push, |k| match k {
            0 => 0x2001_2044,
            11 => 0x8040_2100 + (delta >> 8),
            2..=13 => m.push.get(k - 2).copied().unwrap_or(0),
            _ => 0,
        })?;
        check_words(page + 1, &s.signal, |k| {
            if done && k == 0 { TAG + seq } else { 0 }
        })?;
        check_words(page + 2, &s.cb, |k| match k {
            88 if seq & 1 != 0 => 0x4020_9000,
            90 if seq & 1 != 0 => 0x4020_7000,
            94 => 0x4021_2000 + 8192 * program,
            _ => m.cb.get(k).copied().unwrap_or(0),
        })?;
        check_words(page + 3, &s.qmd, |k| match k {
            24 => 0x4020_5000 + delta,
            26 => TAG + seq,
            32 => 0x4020_e000 + delta,
            _ => m.qmd.get(k).copied().unwrap_or(0),
        })?;
    }
    Ok(())
}

/// # Safety
/// Caller owns the complete DMA allocation exclusively. Reserve disjoint
/// local pages and keep verified bytecode immutable until channel teardown.
/// Check GET and every release before reuse. Supply a separate immutable
/// reference and both VRAM readbacks on final completion.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_series_group(
    cpu: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    mode: u32,
    context_dma: u64,
    seq: u32,
    vram: u64,
    expected: *const u32,
    ops_pa: u64,
    ops_count: u32,
    depth: u32,
) -> i32 {
    // SAFETY: identical allocation and ownership contract, legacy length.
    unsafe {
        gcl_series_range(
            cpu,
            len,
            dma,
            mask,
            mode,
            context_dma,
            seq,
            vram,
            expected,
            ops_pa,
            ops_count,
            depth,
            SERIES_LIMIT,
        )
    }
}

/// Supply the same jobs and depth on every call for this image.
/// # Safety
/// Caller owns the complete DMA allocation exclusively. Reserve disjoint
/// local pages and keep verified bytecode immutable until channel teardown.
/// Check GET and every release before reuse. Supply a separate immutable
/// reference and both VRAM readbacks on final completion.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_series_range(
    cpu: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    mode: u32,
    context_dma: u64,
    seq: u32,
    vram: u64,
    expected: *const u32,
    ops_pa: u64,
    ops_count: u32,
    depth: u32,
    jobs: u32,
) -> i32 {
    if !(1..=RANGE_LIMIT).contains(&jobs)
        || !matches!(depth, 2 | 4 | 8)
        || seq >= jobs
        || seq & (depth - 1) != 0
        || mode > 4
        || mode == 1 && seq != 0
        || mode == 4 && seq == 0
        || len != PROGRAM_LEN + (depth as usize - 1) * size_of::<Lane>()
        || cpu.is_null()
        || !cpu.cast::<ProgramImage>().is_aligned()
        || cpu.addr().checked_add(len).is_none()
        || dma == 0
        || !dma.is_multiple_of(PAGE)
        || mask >= 1 << 47
        || mask & (mask + 1) != 0
        || dma.checked_add(len as u64 - 1).is_none_or(|x| x > mask)
        || context_dma == 0
        || !context_dma.is_multiple_of(PAGE)
        || context_dma.checked_add(PAGE - 1).is_none_or(|x| x > mask)
        || context_dma.wrapping_sub(dma) < len as u64
        || !local_pair(vram)
        || !local_pair(ops_pa)
        || !(2..=8).contains(&ops_count)
        || ops_pa + PAGE * u64::from(ops_count) > 1 << 37
        || (ops_pa < vram + 2 * PAGE && vram < ops_pa + PAGE * u64::from(ops_count))
    {
        return INVALID;
    }
    let done = matches!(mode, 2 | 3);
    let result = if done && seq + depth >= jobs {
        if !pair_disjoint(expected, cpu, len) {
            return INVALID;
        }
        // SAFETY: caller provides the independent host reference.
        Some(unsafe { &*expected.cast::<Pair>() })
    } else {
        None
    };
    if mode == 1 {
        // SAFETY: exclusively owned before publication.
        unsafe { cpu.write_bytes(0, len) };
    }
    // SAFETY: disjoint, aligned, initialized parts of the checked allocation.
    let (image, slots) = unsafe {
        (
            &mut *cpu.cast::<ProgramImage>(),
            core::slice::from_raw_parts_mut(
                cpu.add(PROGRAM_LEN).cast::<Lane>(),
                depth as usize - 1,
            ),
        )
    };
    let job = Job {
        dma,
        context_dma,
        vram,
        ops_pa,
        ops_count,
        seq,
        chain: true,
        extra: true,
        base: BASE,
        count: COUNT,
        tag: TAG + seq,
    };
    if mode == 4 {
        let prev = Job {
            seq: seq - depth,
            tag: job.tag - depth,
            ..job
        };
        if verify_group(image, slots, &prev, jobs, true, None).is_err() {
            return MISMATCH;
        }
    }
    if matches!(mode, 1 | 4)
        && let Err(rc) = stage(image, slots, &job, jobs)
    {
        return rc;
    }
    match verify_group(image, slots, &job, jobs, done, result) {
        Err(offset) if mode == 3 => offset,
        Ok(()) if mode == 3 => -1,
        Err(_) => MISMATCH,
        Ok(()) => 0,
    }
}
