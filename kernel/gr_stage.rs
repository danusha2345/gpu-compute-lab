// SPDX-License-Identifier: GPL-2.0-only
//! SYS image for gcl_transform. No channel, ownership transfer or MMIO here.
use crate::{
    gpfifo,
    nv_mmu::{self as mmu, Access, Aperture::Sys, PAGE},
};

#[path = "gr_batch.rs"]
mod batch;
#[path = "compute_ga10x.rs"]
mod gpu;
#[path = "gr_program.rs"]
mod program_image;
#[allow(unused_imports)]
pub(crate) use program_image::client_program;
const RANGE_LIMIT: u32 = 4096;
#[path = "gr_progress.rs"]
mod progress;
#[cfg(test)]
#[path = "gr_stream_tests.rs"]
mod stream_tests;
#[cfg(test)]
#[path = "gr_stage_tests.rs"]
mod tests;

const WINDOW: u64 = 0x80_4020_0000;
const LEN: usize = 13 * 4096;
const EXTENDED: usize = LEN + 4096;
const TEXT: &[u8; 512] = include_bytes!("transform.sm86");
const INVALID: i32 = -22;
const MISMATCH: i32 = -84;

// Pin this build to the audited artifact even if a different binary has the
// same length. This is a build drift check. lab/verify-transform.py checks SHA.
const _: () = {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut i = 0;
    while i < TEXT.len() {
        hash = (hash ^ TEXT[i] as u64).wrapping_mul(0x100_0000_01b3);
        i += 1;
    }
    assert!(hash == 0xbb52_e52c_82be_4ceb);
};

type Words = [u32; 1024];

#[repr(C)]
struct Image {
    tables: [[u64; 512]; 5],
    ring: [u64; 512],
    push: Words,
    signal: Words,
    src: Words,
    dst: Words,
    text: [u8; 4096],
    cb: Words,
    qmd: Words,
}

const _: () = assert!(size_of::<Image>() == LEN);

struct Job {
    dma: u64,
    // Zero selects SYS. Otherwise pages 8 and 9 are CPU mirrors only.
    vram: u64,
    // Both local pages are destinations on alternating launches.
    chain: bool,
    ops_pa: u64,
    ops_count: u32,
    count: u32,
    base: u32,
    tag: u32,
    extra: bool,
    context_dma: u64,
    seq: u32,
}

// One private 2 MiB VA window. The extended layout gives the code a second
// read-only page of prefetch padding. Move CB and QMD by one VA page so
// the unmapped guard after the code is preserved. Physical indices do not move.
#[inline(never)]
fn map(m: &mut Image, job: &Job) -> Option<()> {
    let dma = job.dma;
    let path = mmu::path(WINDOW)?;
    for (level, &idx) in path.iter().take(4).enumerate() {
        let next = dma + (level + 1) as u64 * PAGE;
        *m.tables.get_mut(level)?.get_mut(idx)? = mmu::pde(next, Sys)?.to_le();
    }
    if job.extra {
        // The separate GR context tree starts at the next 512 MiB window.
        // Only its link is in this image. Its owner checks the target page.
        let context = mmu::path(0x80_6000_0000)?;
        *m.tables[2].get_mut(context[2])? = mmu::pde(job.context_dma, Sys)?.to_le();
    }
    for page in 5..=12 + u64::from(job.extra) {
        let slot = if page == 13 {
            12
        } else {
            1 + 2 * (page - 5) + u64::from(job.extra && page >= 11)
        };
        let va = WINDOW + slot * PAGE;
        let idx = mmu::path(va)?[4];
        let access = match page {
            7 | 9 | 12 => Access::ReadWrite, // RELEASE0, destination and QMD
            8 if job.chain => Access::ReadWrite,
            _ => Access::ReadOnly,
        };
        let (pa, aperture) = if job.vram != 0 && matches!(page, 8 | 9) {
            (job.vram + (page - 8) * PAGE, mmu::Aperture::Vram)
        } else {
            (dma + page * PAGE, Sys)
        };
        *m.tables[4].get_mut(idx)? = mmu::pte(pa, aperture, access, false)?.to_le();
    }
    Some(())
}

#[inline(never)]
fn build(m: &mut Image, job: &Job) -> Result<(), i32> {
    map(m, job).ok_or(INVALID)?;
    m.text[..TEXT.len()].copy_from_slice(TEXT);
    populate(m, job)
}

#[inline(never)]
fn populate(m: &mut Image, job: &Job) -> Result<(), i32> {
    m.signal[0] = 0;
    m.ring[(job.seq & 511) as usize] =
        gpfifo::encode(WINDOW + 3 * PAGE, (gpu::PUSH_WORDS * 4) as u32, false)
            .ok_or(INVALID)?
            .to_le();
    let launch = gpu::Launch {
        code: WINDOW + 11 * PAGE,
        constants: WINDOW + (13 + u64::from(job.extra)) * PAGE,
        qmd: WINDOW + (15 + u64::from(job.extra)) * PAGE,
        signal: WINDOW + 5 * PAGE,
        src: WINDOW + 7 * PAGE,
        dst: WINDOW + 9 * PAGE,
        count: job.count,
        base: job.base,
        tag: job.tag,
    };
    // The encoder writes native dwords on the target x86_64.
    let mut push = [0; gpu::PUSH_WORDS];
    launch.encode(
        &mut push,
        m.qmd.first_chunk_mut().ok_or(INVALID)?,
        m.cb.first_chunk_mut().ok_or(INVALID)?,
    )?;
    if job.seq == 0 {
        *m.push.first_chunk_mut().ok_or(INVALID)? = push;
    }
    for (i, (src, dst)) in m.src.iter_mut().zip(&mut m.dst).enumerate() {
        let i = i as u32;
        let x = i.wrapping_mul(0x94d0_49bb) ^ 0x81ff_23ab ^ job.seq.wrapping_mul(0x9e37_79b9);
        *src = x.to_le();
        *dst = if i < job.count {
            // Deliberately different from every expected result, even if zero.
            !(x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223) ^ job.base.wrapping_add(i))
        } else {
            x ^ job.tag
        }
        .to_le();
    }
    Ok(())
}

// Err is a byte offset, including offset zero. All checks proceed in physical
// order, and ignore no padding. Never dereference a pointer from the image.
type Check = Result<(), i32>;

fn check_words(page: usize, words: &Words, expected: impl Fn(usize) -> u32) -> Check {
    for (i, &v) in words.iter().enumerate() {
        let diff = u32::from_le(v) ^ expected(i);
        if diff != 0 {
            return Err((page * 4096 + i * 4) as i32 + (diff.trailing_zeros() / 8) as i32);
        }
    }
    Ok(())
}

// Derive raw entries independently of the encoders, including invalid
// entries, the ring and the unused halves of dual PDEs.
#[inline(never)]
fn mappings(m: &Image, job: &Job) -> Check {
    mappings_for(m, job, false)
}

#[inline(never)]
fn mappings_for(m: &Image, job: &Job, program: bool) -> Check {
    group_mappings(m, job, program, 1, job.seq + 1)
}

#[inline(never)]
fn group_mappings(m: &Image, job: &Job, program: bool, depth: u32, jobs: u32) -> Check {
    let dma = job.dma;
    for (level, table) in m.tables.iter().chain(core::iter::once(&m.ring)).enumerate() {
        for (slot, &raw) in table.iter().enumerate() {
            let expected = match (level, slot) {
                (0, 0) | (1, 2) | (2, 2) | (3, 3) => ((dma + (level + 1) as u64 * 4096) >> 4) | 0xc,
                (2, 3) if job.extra => (job.context_dma >> 4) | 0xc,
                // GA10x local memory below 2^37. The first page becomes
                // writable only when the two pages alternate as destinations.
                (4, 7) if job.chain => (job.vram >> 4) | 0x0600_0000_0000_0089,
                (4, 7) if job.vram != 0 => (job.vram >> 4) | 0x0600_0000_0000_00c9,
                (4, 9) if job.vram != 0 => ((job.vram + PAGE) >> 4) | 0x0600_0000_0000_0089,
                (4, slot)
                    if program
                        && slot >= 18
                        && slot % 2 == 0
                        && (slot - 18) / 2 < job.ops_count as usize =>
                {
                    let pa = job.ops_pa + ((slot - 18) / 2) as u64 * PAGE;
                    (pa >> 4) | 0x0600_0000_0000_00c9
                }
                (4, i) if i >= 32 && i / 32 < depth as usize => {
                    let page = 15 + (i / 32 - 1) * 4;
                    let (index, flags) = match i % 32 {
                        3 => (page, 0x0600_0000_0000_00cd),
                        5 => (page + 1, 0x0600_0000_0000_008d),
                        14 => (page + 2, 0x0600_0000_0000_00cd),
                        16 => (page + 3, 0x0600_0000_0000_008d),
                        _ => (0, 0),
                    };
                    if flags == 0 {
                        0
                    } else {
                        ((dma + index as u64 * PAGE) >> 4) | flags
                    }
                }
                (4, _) => {
                    let page = match (slot, job.extra) {
                        (1 | 3 | 5 | 7 | 9 | 11, _) => 5 + slot / 2,
                        (13, false) | (14, true) => 11,
                        (15, false) | (16, true) => 12,
                        (12, true) => 13,
                        (18, true) if program => 14,
                        _ => 0,
                    };
                    if page == 0 {
                        0
                    } else {
                        let flags = match page {
                            7 | 9 | 12 => 0x0600_0000_0000_008d,
                            _ => 0x0600_0000_0000_00cd,
                        };
                        ((dma + page as u64 * 4096) >> 4) | flags
                    }
                }
                // Group depths divide 512. Reused entries keep the same lane.
                (5, i) if (i as u32) < jobs.min(job.seq + depth) => {
                    let lane = (i as u32) & (depth - 1);
                    if lane == 0 {
                        0x0000_3080_4020_3000
                    } else {
                        0x0000_3880_4020_3000 + (u64::from(lane) << 17)
                    }
                }
                _ => 0,
            };
            let diff = u64::from_le(raw) ^ expected;
            if diff != 0 {
                return Err((level * 4096 + slot * 8) as i32 + (diff.trailing_zeros() / 8) as i32);
            }
        }
    }
    Ok(())
}

#[inline(never)]
fn commands(m: &Image, job: &Job, done: bool) -> Check {
    const PUSH: [u32; 12] = [
        0x2001_2000,
        0xc7c0,
        0x2002_20a8,
        0,
        0xfe00_0000,
        0x2002_21ec,
        0,
        0xff00_0000,
        0x2001_20ad,
        0x8040_20f0,
        0x2001_20b0,
        3,
    ];
    check_words(6, &m.push, |i| match i {
        9 if job.extra => 0x8040_2100,
        _ => PUSH.get(i).copied().unwrap_or(0),
    })?;
    // QMDV03_00 RELEASE0, ONE_WORD, PAYLOAD64B=0. No timestamp or high word.
    check_words(7, &m.signal, |i| if done && i == 0 { job.tag } else { 0 })
}

#[inline(never)]
fn descriptors(m: &Image, job: &Job) -> Check {
    descriptors_for(m, job, false)
}

#[inline(never)]
fn descriptors_for(m: &Image, job: &Job, program: bool) -> Check {
    let grid = 1 + (job.count - 1) / 128;
    check_words(11, &m.cb, |i| match i {
        0 => 128,
        1 | 2 | 4 | 5 => 1,
        3 => grid,
        6 => 0xfe00_0000,
        8 => 0xff00_0000,
        88 if job.chain && job.seq & 1 != 0 => 0x4020_9000,
        88 => 0x4020_7000,
        89 | 91 => 0x80,
        90 if job.chain && job.seq & 1 != 0 => 0x4020_7000,
        90 => 0x4020_9000,
        92 => job.count,
        93 => job.base,
        94 if program && job.ops_count != 0 => 0x4021_2000 + 8192 * (job.seq % job.ops_count),
        94 if program => 0x4021_2000,
        95 if program => 0x80,
        _ => 0,
    })?;
    // Keep even HW_ONLY dwords 57..61 (clc7c0qmd.h, MW 1824..1967)
    // strict until on-device evidence establishes an exact transition.
    check_words(12, &m.qmd, |i| match i {
        4 => 0x40,
        5 => 0xfc00_0000,
        11 => 0x0401_0000,
        12 => grid,
        13 | 14 => 1,
        17 => 0x3404_0000,
        18 => 0x0080_0030,
        19 => 0x0001_0001,
        20 if program => 0x0002_1701,
        20 => 0x0002_0a01,
        24 => 0x4020_5000,
        25 => 0x4088_0080,
        26 => job.tag,
        32 if job.extra => 0x4020_e000,
        32 => 0x4020_d000,
        33 => 0x00c4_0080,
        48 => 0x4020_b000,
        49 => 0x80,
        51 => 0x8600_0000,
        _ => 0,
    })
}

#[inline(never)]
fn contents(m: &Image, job: &Job, done: bool) -> Check {
    // Independent 64-bit arithmetic from lab/ga102-smoke.rs. Verify all of
    // SRC before checking DST, including the inactive words on both pages.
    let src = |i: usize| {
        (i as u64 * 0x94d0_49bb) as u32 ^ 0x81ff_23ab ^ (u64::from(job.seq) * 0x9e37_79b9) as u32
    };
    check_words(8, &m.src, src)?;
    check_words(9, &m.dst, |i| {
        let x = src(i);
        if i >= job.count as usize {
            return x ^ job.tag;
        }
        let mad = u64::from(x) * 1_664_525 + 1_013_904_223;
        let y = (mad ^ (u64::from(job.base) + i as u64)) as u32;
        if done { y } else { !y }
    })?;
    for (i, &v) in m.text.iter().enumerate() {
        if v != TEXT.get(i).copied().unwrap_or(0) {
            return Err((10 * 4096 + i) as i32);
        }
    }
    Ok(())
}

#[inline(never)]
fn crc32(page: &Words) -> u32 {
    extend_crc(0, page)
}

fn extend_crc(previous: u32, page: &Words) -> u32 {
    let mut crc = !previous;
    for &word in page {
        crc ^= u32::from_le(word);
        for _ in 0..32 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

// Pin the CUDA control vectors to independent zlib.crc32 values *after*
// the bytewise checks. For other caller inputs there is no pinned DST CRC.
fn reference(m: &Image, job: &Job) -> bool {
    // Streams use a chained full-DST CRC alongside the per-word oracle.
    if job.seq != 0 {
        return true;
    }
    if crc32(&m.src) != 0xcef1_3743 {
        return false;
    }
    if job.base != 0xffff_fffe || (job.tag != 0x9c31_0086 && job.count < 1024) {
        return true;
    }
    let expected = match job.count {
        1 => 0x7450_34c7,
        127 => 0x4e73_546d,
        128 => 0x213c_5c68,
        129 => 0xa4d8_b021,
        1023 => 0x53e3_74cd,
        1024 => 0x0a15_86fc,
        _ => return true,
    };
    crc32(&m.dst) == expected
}

fn verify(m: &Image, job: &Job, extra: Option<&Words>, done: bool) -> Check {
    mappings(m, job)?;
    commands(m, job, done)?;
    contents(m, job, done)?;
    descriptors(m, job)?;
    if let Some(page) = extra {
        check_words(13, page, |_| 0)?;
    }
    Ok(())
}

/// Prepare and check (1), check pristine (0), check completed (2), or
/// locate the first changed byte vs completed (3, -1 if all bytes match).
/// Mode 3 is diagnostic only. Mode 2 is the completion gate.
///
/// # Safety
/// The caller owns an exclusive, contiguous coherent SYS allocation of len
/// bytes, CPU-accessible at cpu and DMA-mapped at dma for the entire call.
/// The extended image links to a separate, pinned, caller-verified SYS
/// PDE0 at context_dma. The legacy layout requires context_dma == 0.
/// No concurrent DMA or CPU access. All checks require initialized storage.
/// Before checking completion, stop writers and order their DMA with dma_rmb().
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gr_stage(
    cpu: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    mode: u32,
    count: u32,
    base: u32,
    tag: u32,
    context_dma: u64,
) -> i32 {
    if mode > 3 {
        return INVALID;
    }
    let job = Job {
        dma,
        vram: 0,
        chain: false,
        ops_pa: 0,
        ops_count: 0,
        count,
        base,
        tag,
        extra: len == EXTENDED,
        context_dma,
        seq: 0,
    };
    // SAFETY: the public entry point supplies the ownership contract.
    unsafe { process(cpu, len, mask, mode, &job) }
}

fn stream_job(dma: u64, context_dma: u64, seq: u32) -> Job {
    Job {
        dma,
        vram: 0,
        chain: false,
        ops_pa: 0,
        ops_count: 0,
        count: [1, 127, 128, 129, 1023, 1024, 65, 257][(seq & 7) as usize],
        base: 0xffff_fffeu32.wrapping_add(seq.wrapping_mul(0x1_0001)),
        tag: 0x9c31_0086 + seq,
        extra: true,
        context_dma,
        seq,
    }
}

/// One checked launch at a time on the same GPFIFO. Modes 0, 2 and 3
/// match gcl_gr_stage. Only seq=0 can initialize a fresh image (1).
/// Mode 4 advances from an intact completion at seq-1. It never rewrites
/// page tables, immutable code or push words.
///
/// # Safety
/// Same allocation and ordering contract as gcl_gr_stage. The caller must
/// observe both GP_GET and RELEASE0, then dma_rmb, before recycling a slot.
/// No device may use changing data until the caller publishes the new PUT.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gr_stream(
    cpu: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    mode: u32,
    seq: u32,
    context_dma: u64,
) -> i32 {
    if len != EXTENDED
        || seq >= 519
        || mode > 4
        || (mode == 1 && seq != 0)
        || (mode == 4 && seq == 0)
    {
        return INVALID;
    }
    let job = stream_job(dma, context_dma, seq);
    // SAFETY: the public entry point supplies the ownership contract.
    unsafe { process(cpu, len, mask, mode, &job) }
}

/// Chain reflected CRC-32 over verified destination pages, including tails.
///
/// # Safety
/// cpu identifies the same completed, initialized extended allocation as
/// gcl_gr_stream or gcl_gr_program. The caller holds it until the digest has been returned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gr_digest(cpu: *const u8, len: usize, previous: u32) -> u32 {
    let ptr = cpu.cast::<Image>();
    if (len != EXTENDED && len != EXTENDED + 4096)
        || ptr.is_null()
        || !ptr.is_aligned()
        || cpu.addr().checked_add(len).is_none()
    {
        return 0;
    }
    // SAFETY: CPU owns the verified image after the completion barrier.
    extend_crc(previous, unsafe { &(*ptr).dst })
}

#[inline(never)]
unsafe fn process(cpu: *mut u8, len: usize, mask: u64, mode: u32, job: &Job) -> i32 {
    let Job {
        dma,
        count,
        tag,
        context_dma,
        ..
    } = *job;
    let ptr = cpu.cast::<Image>();
    if ptr.is_null()
        || !ptr.is_aligned()
        || !matches!(len, LEN | EXTENDED)
        || cpu.addr().checked_add(len).is_none()
        || dma == 0
        || !dma.is_multiple_of(PAGE)
        || mask >= 1 << 47
        || mask & (mask + 1) != 0
        || dma.checked_add(len as u64 - 1).is_none_or(|end| end > mask)
        || (len == EXTENDED) != (context_dma != 0)
        || (context_dma != 0
            && (!context_dma.is_multiple_of(PAGE)
                || context_dma
                    .checked_add(PAGE - 1)
                    .is_none_or(|end| end > mask)
                || context_dma.wrapping_sub(dma) < len as u64))
        || mode > 4
        || !(1..=1024).contains(&count)
        || tag == 0
    {
        return INVALID;
    }

    if mode == 1 {
        // SAFETY: zero every byte before creating references to the image.
        unsafe { cpu.write_bytes(0, len) };
        if let Err(rc) = build(unsafe { &mut *ptr }, job) {
            return rc;
        }
    } else if mode == 4 {
        let prev = stream_job(dma, context_dma, job.seq - 1);
        // SAFETY: ownership of all 14 pages returned to the host before entry.
        let m = unsafe { &mut *ptr };
        let page = unsafe { &*cpu.add(LEN).cast::<Words>() };
        if verify(m, &prev, Some(page), true).is_err() || !reference(m, &prev) {
            return MISMATCH;
        }
        if let Err(rc) = populate(m, job) {
            return rc;
        }
    }
    // SAFETY: initialized and exclusively held, with no pending GPU writes.
    let m = unsafe { &*ptr };
    let extra = if job.extra {
        // SAFETY: len == EXTENDED. This page follows the complete Image.
        Some(unsafe { &*cpu.add(LEN).cast::<Words>() })
    } else {
        None
    };
    match verify(m, job, extra, matches!(mode, 2 | 3)) {
        Err(offset) if mode == 3 => offset,
        Ok(()) if mode == 3 => -1,
        Err(_) => MISMATCH,
        Ok(()) if mode == 2 && !reference(m, job) => MISMATCH,
        Ok(()) => 0,
    }
}
