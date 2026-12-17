// SPDX-License-Identifier: GPL-2.0-only
//! SM86 interpreter with one read-only page of verified bytecode.
//! The PCI entry point still accepts only built-in profiles.
use super::*;
#[path = "program_code.rs"]
mod code;

#[cfg(test)]
#[path = "gr_program_tests.rs"]
mod tests;

const PROGRAM_LEN: usize = EXTENDED + 4096;
const INTERPRETER: &[u8; 2048] = include_bytes!("interpreter.sm86");
const OPS: u64 = WINDOW + 18 * PAGE;
const COUNT: u32 = 129;
const BASE: u32 = 0xffff_fffe;
const TAG: u32 = 0x9c31_0086;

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
    build(m, job)?;
    m.tables[4][18] = mmu::pte(job.dma + 14 * PAGE, Sys, Access::ReadOnly, false)
        .ok_or(INVALID)?
        .to_le();
    m.text[..INTERPRETER.len()].copy_from_slice(INTERPRETER);
    m.cb[0x178 / 4] = (OPS as u32).to_le();
    m.cb[0x17c / 4] = ((OPS >> 32) as u32).to_le();
    m.qmd[20] = ((u32::from_le(m.qmd[20]) & !0xff00) | (23 << 8)).to_le();
    for (pc, op) in image
        .ops
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .take(p.length())
        .enumerate()
    {
        *op = p.instruction(pc);
    }
    for (i, (&x, y)) in m
        .src
        .iter()
        .zip(&mut m.dst)
        .take(COUNT as usize)
        .enumerate()
    {
        *y = (!p.result(u32::from_le(x), BASE.wrapping_add(i as u32))?).to_le();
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

#[inline(never)]
fn check(image: &ProgramImage, job: &Job, p: Program<'_>, done: bool) -> Check {
    let m = &image.m;
    mappings_for(m, job, true)?;
    commands(m, job, done)?;
    let source = |i: usize| (i as u64 * 0x94d0_49bb) as u32 ^ 0x81ff_23ab;
    check_words(8, &m.src, source)?;
    for (i, &got) in m.dst.iter().enumerate() {
        let x = source(i);
        let expected = if i >= COUNT as usize {
            x ^ job.tag
        } else {
            let value = p.result(x, BASE.wrapping_add(i as u32))?;
            if done { value } else { !value }
        };
        let diff = u32::from_le(got) ^ expected;
        if diff != 0 {
            return Err((9 * 4096 + i * 4) as i32 + (diff.trailing_zeros() / 8) as i32);
        }
    }
    for (i, &v) in m.text.iter().enumerate() {
        if v != INTERPRETER.get(i).copied().unwrap_or(0) {
            return Err((10 * 4096 + i) as i32);
        }
    }
    descriptors_for(m, job, true)?;
    check_words(13, &image.prefetch, |_| 0)?;
    check_words(14, &image.ops, |i| expected_word(p, i))?;
    if crc32(&m.src) != 0xcef1_3743
        || p.fingerprints(done).is_some_and(|(ops_crc, dst_crc)| {
            crc32(&m.dst) != dst_crc || crc32(&image.ops) != ops_crc
        })
    {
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
    unsafe { process(cpu, len, dma, mask, mode, p, TAG + program, context_dma) }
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
) -> i32 {
    let ptr = cpu.cast::<ProgramImage>();
    if mode > 3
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
    let job = Job {
        dma,
        count: COUNT,
        base: BASE,
        tag,
        extra: true,
        context_dma,
        seq: 0,
    };
    if mode == 1 {
        // SAFETY: caller provides an exclusive buffer of the checked size.
        unsafe { cpu.write_bytes(0, len) };
        if let Err(rc) = prepare(unsafe { &mut *ptr }, &job, p) {
            return rc;
        }
    }
    // SAFETY: initialized and exclusively held with no pending GPU writers.
    match check(unsafe { &*ptr }, &job, p, mode >= 2) {
        Err(offset) if mode == 3 => offset,
        Ok(()) if mode == 3 => -1,
        Err(_) => MISMATCH,
        Ok(()) => 0,
    }
}

const CLIENT_TAG: u32 = TAG + 3;

/// # Safety
/// Caller provides n readable bytes and an exclusive aligned digest word.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_client_reference(ptr: *const u8, n: usize, digest: *mut u32) -> i32 {
    if ptr.is_null()
        || n > code::MAX
        || digest.is_null()
        || !digest.is_aligned()
        || ptr.addr().checked_add(n).is_none()
    {
        return INVALID;
    }
    // SAFETY: bounded by the adapter's private byte array.
    let bytes = unsafe { core::slice::from_raw_parts(ptr, n) };
    if code::verify(bytes).is_err() {
        return INVALID;
    }
    let mut crc = !0u32;
    for i in 0..1024u32 {
        let x = i.wrapping_mul(0x94d0_49bb) ^ 0x81ff_23ab;
        let y = if i < COUNT {
            let Ok(y) = code::run(bytes, x, BASE.wrapping_add(i)) else {
                return INVALID;
            };
            y
        } else {
            x ^ CLIENT_TAG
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
            CLIENT_TAG,
            context_dma,
        )
    }
}
