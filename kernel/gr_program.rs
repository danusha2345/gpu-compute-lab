// SPDX-License-Identifier: GPL-2.0-only
//! SM86 interpreter with read-only pages of verified bytecode.
//! Profiles, a single client upload, or an ordered series on one channel.
use super::*;
#[path = "program_code.rs"]
mod code;

#[path = "gr_groups.rs"]
mod groups;
#[cfg(test)]
#[path = "gr_program_tests.rs"]
mod tests;
#[cfg(test)]
use groups::gcl_series_group;
#[cfg(test)]
#[path = "gr_groups_tests.rs"]
mod groups_tests;

const PROGRAM_LEN: usize = EXTENDED + 4096;
const INTERPRETER: &[u8; 2048] = include_bytes!("interpreter.sm86");
const OPS: u64 = WINDOW + 18 * PAGE;
const COUNT: u32 = 129;
const BASE: u32 = 0xffff_fffe;
const TAG: u32 = 0x9c31_0086;
const SERIES_LIMIT: u32 = 519;

// Prevent source drift even if another machine program has the same size.
// lab/verify-transform.py separately checks the SHA and register count.
const _: () = {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut i = 0;
    while i < INTERPRETER.len() {
        hash = (hash ^ INTERPRETER[i] as u64).wrapping_mul(0x100_0000_01b3);
        i += 1;
    }
    assert!(hash == 0x8e14_1bc9_f6e4_41fc);
};

#[repr(C)]
struct ProgramImage {
    m: Image,
    prefetch: Words,
    ops: Words,
}

const _: () = assert!(size_of::<ProgramImage>() == PROGRAM_LEN);

type Pair = [Words; 2];

enum Data<'a> {
    Sys,
    Local(u64),
    Chain(u64, Option<&'a Pair>, u64, u32),
}

#[derive(Clone, Copy)]
enum Program<'a> {
    Client(&'a [u8]),
    Identity,
    Mix,
    Full,
}

impl Program<'_> {
    // All operations use the 8-byte layout in native_queue::Instruction.
    // RETURN r0 is encoded as eight zero bytes, so length must come from
    // the selected profile, never from a scan for nonzero bytes.
    fn length(self) -> usize {
        match self {
            Self::Client(bytes) => bytes.len() / 8,
            Self::Identity => 1,
            Self::Mix => 8,
            Self::Full => 256,
        }
    }

    fn instruction(self, pc: usize) -> [u32; 2] {
        if let Self::Client(bytes) = self {
            return [client_word(bytes, pc * 2), client_word(bytes, pc * 2 + 1)];
        }
        let (fields, imm) = match (self, pc) {
            (Self::Mix, 0) => ([1, 2, 0, 0], 0x9e37_79b1u32),
            (Self::Mix, 1) => ([4, 3, 0, 2], 0),
            (Self::Mix, 2) => ([2, 3, 3, 1], 0),
            (Self::Mix, 3) => ([1, 4, 0, 0], 0x1357_9bdf),
            (Self::Mix, 4) => ([3, 3, 3, 4], 0),
            (Self::Mix, 5) => ([10, 5, 3, 1], 0),
            (Self::Mix, 6) => ([5, 5, 5, 0], 0),
            (Self::Mix, 7) => ([0, 0, 5, 0], 0),
            (Self::Full, 0..=254) => ([2, 0, 0, 1], 0),
            _ => ([0, 0, 0, 0], 0),
        };
        [u32::from_ne_bytes(fields), imm.to_le()]
    }

    // Independent closed forms. Do not execute anything read from the DMA image.
    fn result(self, x: u32, index: u32) -> Result<u32, i32> {
        Ok(match self {
            Self::Client(bytes) => return code::run(bytes, x, index),
            Self::Identity => x,
            Self::Mix => {
                x.wrapping_mul(0x9e37_79b1)
                    .wrapping_add(index)
                    .wrapping_sub(0x1357_9bdf)
                    .rotate_right(index)
                    ^ x
            }
            Self::Full => x.wrapping_add(index.wrapping_mul(255)),
        })
    }

    // Independent zlib.crc32 vectors over three full little-endian pages.
    fn fingerprints(self, done: bool) -> Option<(u32, u32)> {
        let (code, before, after) = match self {
            Self::Client(_) => return None,
            Self::Identity => (0xc71c_0011, 0xc7a5_c0d7, 0x5a5a_ac70),
            Self::Mix => (0xccb1_bc55, 0xa5b8_1c87, 0x3847_7020),
            Self::Full => (0xe396_273c, 0x2d47_0cd5, 0xb0b8_6072),
        };
        Some((code, if done { after } else { before }))
    }
}

#[inline(never)]
fn prepare(image: &mut ProgramImage, job: &Job, p: Program<'_>) -> Result<(), i32> {
    let m = &mut image.m;
    if job.seq == 0 {
        build(m, job)?;
        if job.ops_count == 0 {
            m.tables[4][18] = mmu::pte(job.dma + 14 * PAGE, Sys, Access::ReadOnly, false)
                .ok_or(INVALID)?
                .to_le();
        } else {
            for i in 0..job.ops_count {
                let pa = job.ops_pa + u64::from(i) * PAGE;
                *m.tables[4].get_mut(18 + 2 * i as usize).ok_or(INVALID)? =
                    mmu::pte(pa, mmu::Aperture::Vram, Access::ReadOnly, false)
                        .ok_or(INVALID)?
                        .to_le();
            }
        }
        m.text[..INTERPRETER.len()].copy_from_slice(INTERPRETER);
        m.cb[0x178 / 4] = (OPS as u32).to_le();
        m.cb[0x17c / 4] = ((OPS >> 32) as u32).to_le();
        m.qmd[20] = ((u32::from_le(m.qmd[20]) & !0xff00) | (23 << 8)).to_le();
    } else {
        // One outstanding launch. Reuse the mapped pages and launch shape.
        m.ring[(job.seq & 511) as usize] =
            gpfifo::encode(WINDOW + 3 * PAGE, (gpu::PUSH_WORDS * 4) as u32, false)
                .ok_or(INVALID)?
                .to_le();
        m.signal[0] = 0;
        m.qmd[26] = job.tag.to_le();
        if job.chain {
            // Both addresses have the same high word. The old pair was
            // checked against the preceding sequence before this swap.
            m.cb.swap(88, 90);
        }
        if job.ops_count != 0 {
            m.cb[94] = ((OPS + 2 * PAGE * u64::from(job.seq % job.ops_count)) as u32).to_le();
            return Ok(());
        }
        image.ops.fill(0);
    }
    for (pc, op) in image
        .ops
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .take(if job.ops_count == 0 { p.length() } else { 0 })
        .enumerate()
    {
        *op = p.instruction(pc);
    }
    if job.chain && job.seq != 0 {
        return Ok(());
    }
    for (i, (&x, y)) in m.src.iter().zip(&mut m.dst).enumerate() {
        let x = u32::from_le(x);
        *y = if i < COUNT as usize {
            !p.result(x, BASE.wrapping_add(i as u32))?
        } else {
            x ^ job.tag
        }
        .to_le();
    }
    Ok(())
}

// Match every field independently, including the final RETURN and all
// padding. A damaged op cannot influence addresses or expected results.
fn client_word(bytes: &[u8], i: usize) -> u32 {
    bytes
        .as_chunks::<4>()
        .0
        .get(i)
        .copied()
        .map(u32::from_ne_bytes)
        .unwrap_or(0)
}

fn expected_word(p: Program<'_>, i: usize) -> u32 {
    const MIX: [u32; 16] = [
        0x0000_0201,
        0x9e37_79b1,
        0x0200_0304,
        0,
        0x0103_0302,
        0,
        0x0000_0401,
        0x1357_9bdf,
        0x0403_0303,
        0,
        0x0103_050a,
        0,
        0x0005_0505,
        0,
        0x0005_0000,
        0,
    ];
    match p {
        Program::Client(bytes) => client_word(bytes, i),
        Program::Mix => MIX.get(i).copied().unwrap_or(0),
        Program::Full if i < 510 && i % 2 == 0 => 0x0100_0002,
        _ => 0,
    }
}

fn source(i: usize) -> u32 {
    (i as u64 * 0x94d0_49bb) as u32 ^ 0x81ff_23ab
}

fn check_head(image: &ProgramImage, job: &Job, done: bool) -> Check {
    let m = &image.m;
    mappings_for(m, job, true)?;
    commands(m, job, done)
}

fn check_descriptors(image: &ProgramImage, job: &Job) -> Check {
    let m = &image.m;
    for (i, &v) in m.text.iter().enumerate() {
        if v != INTERPRETER.get(i).copied().unwrap_or(0) {
            return Err((10 * 4096 + i) as i32);
        }
    }
    descriptors_for(m, job, true)?;
    check_words(13, &image.prefetch, |_| 0)
}

fn check_mirrors(m: &Image, job: &Job, p: Program<'_>, done: bool) -> Check {
    check_words(8, &m.src, source)?;
    // After launch zero the active B mirror has no input role. Its initial
    // program is no longer available. Both tails stay fixed until readback.
    let start = if job.chain && job.seq != 0 {
        COUNT as usize
    } else {
        0
    };
    for (i, &got) in m.dst.iter().enumerate().skip(start) {
        let x = source(i);
        let expected = if i >= COUNT as usize {
            x ^ if job.chain { TAG } else { job.tag }
        } else {
            let value = p.result(x, BASE.wrapping_add(i as u32))?;
            if done && !job.chain { value } else { !value }
        };
        let diff = u32::from_le(got) ^ expected;
        if diff != 0 {
            return Err((9 * 4096 + i * 4) as i32 + (diff.trailing_zeros() / 8) as i32);
        }
    }
    if crc32(&m.src) != 0xcef1_3743 {
        return Err(MISMATCH);
    }
    Ok(())
}

#[inline(never)]
fn check(
    image: &ProgramImage,
    job: &Job,
    p: Program<'_>,
    done: bool,
    expected: Option<&Pair>,
) -> Check {
    check_head(image, job, done)?;
    if let Some([a, b]) = expected {
        check_words(8, &image.m.src, |i| a[i])?;
        check_words(9, &image.m.dst, |i| b[i])?;
    } else {
        check_mirrors(&image.m, job, p, done)?;
    }
    check_descriptors(image, job)?;
    if job.ops_count == 0 {
        check_words(14, &image.ops, |i| expected_word(p, i))?;
    }
    if p.fingerprints(done).is_some_and(|(ops_crc, dst_crc)| {
        crc32(&image.m.dst) != dst_crc || crc32(&image.ops) != ops_crc
    }) {
        return Err(MISMATCH);
    }
    Ok(())
}

/// Mode 1 prepares and verifies a fresh image, 0 checks the pristine image,
/// 2 requires completed results and RELEASE0, and 3 returns the first changed
/// byte vs completion (-1 for exact match). Only mode 1 writes to the image.
///
/// # Safety
/// Caller owns a contiguous SYS image of len bytes starting at cpu and mapped
/// at dma, with a disjoint, separately verified context tree at context_dma.
/// Except for mode 1, all memory is initialized. No concurrent CPU accesses
/// or DMA are permitted. Order completion checks with dma_rmb after observing
/// GP_GET and RELEASE0, as in gcl_gr_stage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gr_program(
    cpu: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    mode: u32,
    program: u32,
    context_dma: u64,
) -> i32 {
    let p = match program {
        0 => Program::Identity,
        1 => Program::Mix,
        2 => Program::Full,
        _ => return INVALID,
    };
    // SAFETY: the C caller owns the image for the duration of this call.
    unsafe {
        process(
            cpu,
            len,
            dma,
            mask,
            mode,
            p,
            TAG + program,
            context_dma,
            0,
            Data::Sys,
        )
    }
}

/// Rust-only bridge. The caller retains the job snapshot until retirement.
/// No device pointer or channel submission crosses this API.
#[allow(dead_code)]
pub(crate) fn client_program(
    image: &mut [u64],
    dma: u64,
    mask: u64,
    mode: u32,
    bytes: &[u8],
    tag: u32,
    context_dma: u64,
) -> i32 {
    if tag == 0 || code::verify(bytes).is_err() {
        return INVALID;
    }
    // SAFETY: exclusive initialized storage, aligned and disjoint from bytes.
    unsafe {
        process(
            image.as_mut_ptr().cast(),
            core::mem::size_of_val(image),
            dma,
            mask,
            mode,
            Program::Client(bytes),
            tag,
            context_dma,
            0,
            Data::Sys,
        )
    }
}

unsafe fn process(
    cpu: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    mode: u32,
    p: Program<'_>,
    tag: u32,
    context_dma: u64,
    seq: u32,
    data: Data<'_>,
) -> i32 {
    let ptr = cpu.cast::<ProgramImage>();
    if mode > 4
        || seq >= SERIES_LIMIT
        || (mode == 1 && seq != 0)
        || (mode == 4 && seq == 0)
        || len != PROGRAM_LEN
        || ptr.is_null()
        || !ptr.is_aligned()
        || cpu.addr().checked_add(len).is_none()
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
    let (vram, chain, expected, ops_pa, ops_count) = match data {
        Data::Sys => (0, false, None, 0, 0),
        Data::Local(pa) => (pa, false, None, 0, 0),
        Data::Chain(pa, expected, base, count) => (pa, true, expected, base, count),
    };
    let job = Job {
        dma,
        vram,
        chain,
        ops_pa,
        ops_count,
        count: COUNT,
        base: BASE,
        tag,
        extra: true,
        context_dma,
        seq,
    };
    if mode == 1 {
        // SAFETY: caller provides an exclusive buffer of the checked size.
        unsafe { cpu.write_bytes(0, len) };
    } else if mode == 4 {
        // The adapter validated the previous OPS and DST against its own
        // snapshot in mode 2. Never interpret old code read back from DMA.
        // Recheck the retained pages and the exact preceding release here.
        let prev = Job {
            seq: seq - 1,
            tag: TAG + seq - 1,
            ..job
        };
        // SAFETY: all pages returned to the adapter before mode 4.
        let image = unsafe { &*ptr };
        // Use the next seq (>0) to validate only the fixed mirror data.
        // The adapter already validated launch zero's full B initialization.
        let mirrors = if chain {
            check_mirrors(&image.m, &job, p, false)
        } else {
            check_words(8, &image.m.src, source)
        };
        if mirrors.is_err()
            || check_head(image, &prev, true).is_err()
            || check_descriptors(image, &prev).is_err()
        {
            return MISMATCH;
        }
    }
    if matches!(mode, 1 | 4) {
        // SAFETY: the initialized image remains exclusively CPU-owned.
        if let Err(rc) = prepare(unsafe { &mut *ptr }, &job, p) {
            return rc;
        }
    }
    // SAFETY: initialized and exclusively held with no pending GPU writers.
    match check(unsafe { &*ptr }, &job, p, matches!(mode, 2 | 3), expected) {
        Err(offset) if mode == 3 => offset,
        Ok(()) if mode == 3 => -1,
        Err(_) => MISMATCH,
        Ok(()) => 0,
    }
}

const CLIENT_TAG: u32 = TAG + 3;

fn pair_disjoint(expected: *const u32, other: *const u8, len: usize) -> bool {
    let start = expected.addr();
    !expected.is_null()
        && expected.is_aligned()
        && start.checked_add(size_of::<Pair>()).is_some_and(|end| {
            other
                .addr()
                .checked_add(len)
                .is_some_and(|other_end| other_end <= start || end <= other.addr())
        })
}

/// Extend the host oracle by one launch. Sequence zero initializes A and B
/// and immediately overwrites B's active words with the first output.
///
/// # Safety
/// The caller owns 2048 writable, aligned native u32s disjoint from the
/// n-byte snapshot. For seq>0 retain the result of seq-1 in that storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_chain_reference(
    expected: *mut u32,
    ptr: *const u8,
    n: usize,
    seq: u32,
) -> i32 {
    if seq >= SERIES_LIMIT || ptr.is_null() || n > code::MAX || !pair_disjoint(expected, ptr, n) {
        return INVALID;
    }
    // SAFETY: private bounded upload, checked for overlap before borrowing.
    let bytes = unsafe { core::slice::from_raw_parts(ptr, n) };
    if code::verify(bytes).is_err() {
        return INVALID;
    }
    let pair = expected.cast::<Pair>();
    if seq == 0 {
        // SAFETY: the first launch need not supply initialized storage.
        unsafe { pair.write_bytes(0, 1) };
    }
    // SAFETY: aligned, initialized, exclusively held reference pages.
    let [a, b] = unsafe { &mut *pair };
    if seq == 0 {
        for (i, (x, y)) in a.iter_mut().zip(b.iter_mut()).enumerate() {
            *x = source(i);
            *y = *x ^ TAG;
        }
    }
    let (src, dst) = if seq & 1 == 0 { (a, b) } else { (b, a) };
    for (i, (&x, y)) in src
        .iter()
        .zip(dst.iter_mut())
        .take(COUNT as usize)
        .enumerate()
    {
        let Ok(value) = code::run(bytes, x, BASE.wrapping_add(i as u32)) else {
            return INVALID;
        };
        *y = value;
    }
    0
}

/// # Safety
/// Caller provides n readable bytes and an exclusive aligned digest word.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_client_reference(ptr: *const u8, n: usize, digest: *mut u32) -> i32 {
    // SAFETY: identical ownership, one page and the original client tag.
    unsafe { gcl_series_reference(ptr, n, CLIENT_TAG - TAG, 0, digest) }
}

/// Extend the host CRC by one entire little-endian destination page.
///
/// # Safety
/// Caller provides n readable bytes and an exclusive disjoint digest word.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_series_reference(
    ptr: *const u8,
    n: usize,
    seq: u32,
    previous: u32,
    digest: *mut u32,
) -> i32 {
    if seq >= SERIES_LIMIT
        || ptr.is_null()
        || n > code::MAX
        || digest.is_null()
        || !digest.is_aligned()
        || ptr.addr().checked_add(n).is_none()
        || digest.addr().checked_add(4).is_none()
        || (ptr.addr() < digest.addr() + 4 && digest.addr() < ptr.addr() + n)
    {
        return INVALID;
    }
    // SAFETY: bounded by the adapter's private byte array.
    let bytes = unsafe { core::slice::from_raw_parts(ptr, n) };
    if code::verify(bytes).is_err() {
        return INVALID;
    }
    let mut crc = !previous;
    for i in 0..1024u32 {
        let x = i.wrapping_mul(0x94d0_49bb) ^ 0x81ff_23ab;
        let y = if i < COUNT {
            let Ok(y) = code::run(bytes, x, BASE.wrapping_add(i)) else {
                return INVALID;
            };
            y
        } else {
            x ^ (TAG + seq)
        };
        crc ^= y;
        for _ in 0..32 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    // SAFETY: aligned caller-owned output, written only on success.
    unsafe { digest.write(!crc) };
    0
}

/// # Safety
/// Same ownership and DMA ordering as gcl_gr_program. The code buffer is
/// CPU-only, readable for n bytes, and never shared with the DMA image.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_client_image(
    cpu: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    mode: u32,
    ptr: *const u8,
    n: usize,
    context_dma: u64,
) -> i32 {
    // SAFETY: original single-launch ABI, with its own fixed release tag.
    unsafe {
        image_for_client(
            cpu,
            len,
            dma,
            mask,
            mode,
            ptr,
            n,
            context_dma,
            0,
            CLIENT_TAG,
            Data::Sys,
        )
    }
}

/// Modes 0, 2 and 3 check a staged launch, completion and first mismatch.
/// Mode 1 starts at seq=0. Mode 4 stages seq=1..518 with a new snapshot.
///
/// # Safety
/// Same ownership and DMA ordering as gcl_client_image. Before mode 4 the
/// adapter must observe GP_GET and RELEASE0, issue dma_rmb, and successfully
/// check mode 2 using the previous snapshot. No intervening DMA or writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_series_image(
    cpu: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    mode: u32,
    ptr: *const u8,
    n: usize,
    context_dma: u64,
    seq: u32,
) -> i32 {
    if seq >= SERIES_LIMIT {
        return INVALID;
    }
    // SAFETY: private code and image as required by the adapter contract.
    unsafe {
        image_for_client(
            cpu,
            len,
            dma,
            mask,
            mode,
            ptr,
            n,
            context_dma,
            seq,
            TAG + seq,
            Data::Sys,
        )
    }
}

/// Same modes as gcl_series_image, with two adjacent local VRAM pages.
/// The 15-page SYS image retains host mirrors at offsets 8 and 9 pages.
///
/// # Safety
/// In addition to gcl_series_image, the adapter must own two distinct
/// reserved pages at vram, disjoint from all other GPU allocations. Copy
/// both mirrors to VRAM before PUT, and read both pages back after ordered
/// completion before checking mode 2 or 3. This routine performs no VRAM IO.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_series_vram(
    cpu: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    mode: u32,
    ptr: *const u8,
    n: usize,
    context_dma: u64,
    seq: u32,
    vram: u64,
) -> i32 {
    if seq >= SERIES_LIMIT || !local_pair(vram) {
        return INVALID;
    }
    // SAFETY: shared SYS image and upload contract, checked VRAM bounds.
    unsafe {
        image_for_client(
            cpu,
            len,
            dma,
            mask,
            mode,
            ptr,
            n,
            context_dma,
            seq,
            TAG + seq,
            Data::Local(vram),
        )
    }
}

fn local_pair(vram: u64) -> bool {
    (1 << 20..=(1 << 37) - 2 * PAGE).contains(&vram) && vram.is_multiple_of(PAGE)
}

/// Chain local A -> B and B -> A by changing CB0, with fixed RW mappings.
/// The adapter uploads both pages once, then copies them back after seq 518.
/// Until then a completed mode 2 verifies control state, not the VRAM output.
///
/// # Safety
/// The gcl_series_image completion and exclusive ownership rules apply.
/// Reserve two local pages as for gcl_series_vram. For the last mode 2/3,
/// expected must contain 2048 immutable native u32s from gcl_chain_reference,
/// disjoint from both the DMA image and the bytecode. Otherwise it is ignored.
/// For nonzero ops_count reserve disjoint pages at ops_pa, upload the exact
/// verified series in order before submission, and keep it immutable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_series_chain(
    cpu: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    mode: u32,
    ptr: *const u8,
    n: usize,
    context_dma: u64,
    seq: u32,
    vram: u64,
    expected: *const u32,
    ops_pa: u64,
    ops_count: u32,
) -> i32 {
    if (ops_count == 0 && ops_pa != 0)
        || (ops_count != 0
            && (!(2..=8).contains(&ops_count)
                || !local_pair(ops_pa)
                || ops_pa + PAGE * u64::from(ops_count) > 1 << 37
                || !local_pair(vram)
                || (ops_pa < vram + 2 * PAGE && vram < ops_pa + PAGE * u64::from(ops_count))))
    {
        return INVALID;
    }
    if seq >= SERIES_LIMIT || !local_pair(vram) {
        return INVALID;
    }
    let result = if seq == SERIES_LIMIT - 1 && matches!(mode, 2 | 3) {
        if !pair_disjoint(expected, cpu, len) || !pair_disjoint(expected, ptr, n) {
            return INVALID;
        }
        // SAFETY: checked, independent CPU-only oracle, retained until return.
        Some(unsafe { &*expected.cast::<Pair>() })
    } else {
        None
    };
    // SAFETY: adapter owns a private image and snapshot throughout this call.
    unsafe {
        image_for_client(
            cpu,
            len,
            dma,
            mask,
            mode,
            ptr,
            n,
            context_dma,
            seq,
            TAG + seq,
            Data::Chain(vram, result, ops_pa, ops_count),
        )
    }
}

unsafe fn image_for_client(
    cpu: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    mode: u32,
    ptr: *const u8,
    n: usize,
    context_dma: u64,
    seq: u32,
    tag: u32,
    data: Data<'_>,
) -> i32 {
    if ptr.is_null()
        || n > code::MAX
        || len != PROGRAM_LEN
        || ptr.addr().checked_add(n).is_none()
        || cpu.addr().checked_add(len).is_none()
        || (ptr.addr() < cpu.addr() + len && cpu.addr() < ptr.addr() + n)
    {
        return INVALID;
    }
    // SAFETY: the live snapshot is independent of the image.
    let bytes = unsafe { core::slice::from_raw_parts(ptr, n) };
    if code::verify(bytes).is_err() {
        return INVALID;
    }
    // SAFETY: use the same checked image path as the three built-in profiles.
    unsafe {
        process(
            cpu,
            len,
            dma,
            mask,
            mode,
            Program::Client(bytes),
            tag,
            context_dma,
            seq,
            data,
        )
    }
}
