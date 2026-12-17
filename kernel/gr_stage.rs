// SPDX-License-Identifier: GPL-2.0-only
//! Private SYS image for gcl_transform. No channel, ownership transfer or MMIO.
use crate::{
    gpfifo,
    nv_mmu::{self as mmu, Access, Aperture::Sys, PAGE},
};

#[path = "compute_ga10x.rs"]
mod gpu;
#[cfg(test)]
#[path = "gr_stage_tests.rs"]
mod tests;

const WINDOW: u64 = 0x80_4020_0000;
const LEN: usize = 13 * 4096;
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
    count: u32,
    base: u32,
    tag: u32,
}

// One private 2 MiB VA window. Slots 0, 2, ..., 16 remain unmapped.
#[inline(never)]
fn map(m: &mut Image, dma: u64) -> Option<()> {
    let path = mmu::path(WINDOW)?;
    for (level, &idx) in path.iter().take(4).enumerate() {
        let next = dma + (level + 1) as u64 * PAGE;
        *m.tables.get_mut(level)?.get_mut(idx)? = mmu::pde(next, Sys)?.to_le();
    }
    for page in 5..=12 {
        let va = WINDOW + (1 + 2 * (page - 5)) * PAGE;
        let idx = mmu::path(va)?[4];
        let access = match page {
            7 | 9 | 12 => Access::ReadWrite, // RELEASE0, destination and QMD
            _ => Access::ReadOnly,
        };
        *m.tables[4].get_mut(idx)? = mmu::pte(dma + page * PAGE, Sys, access, false)?.to_le();
    }
    Some(())
}

#[inline(never)]
fn build(m: &mut Image, job: &Job) -> Result<(), i32> {
    map(m, job.dma).ok_or(INVALID)?;
    m.ring[0] = gpfifo::encode(WINDOW + 3 * PAGE, (gpu::PUSH_WORDS * 4) as u32, false)
        .ok_or(INVALID)?
        .to_le();
    m.text[..TEXT.len()].copy_from_slice(TEXT);
    let launch = gpu::Launch {
        code: WINDOW + 11 * PAGE,
        constants: WINDOW + 13 * PAGE,
        qmd: WINDOW + 15 * PAGE,
        signal: WINDOW + 5 * PAGE,
        src: WINDOW + 7 * PAGE,
        dst: WINDOW + 9 * PAGE,
        count: job.count,
        base: job.base,
        tag: job.tag,
    };
    // The encoder writes native dwords on the target x86_64.
    launch.encode(
        m.push.first_chunk_mut().ok_or(INVALID)?,
        m.qmd.first_chunk_mut().ok_or(INVALID)?,
        m.cb.first_chunk_mut().ok_or(INVALID)?,
    )?;
    for (i, (src, dst)) in m.src.iter_mut().zip(&mut m.dst).enumerate() {
        let i = i as u32;
        let x = i.wrapping_mul(0x94d0_49bb) ^ 0x81ff_23ab;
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

// Derive exact raw entries independently of the encoders. Never dereference
// pointers from the image. Include invalid entries and unused big-page halves.
#[inline(never)]
fn mappings(m: &Image, dma: u64) -> bool {
    for (level, table) in m.tables.iter().enumerate() {
        for (slot, &raw) in table.iter().enumerate() {
            let expected = match (level, slot) {
                (0, 0) | (1, 2) | (2, 2) | (3, 3) => ((dma + (level + 1) as u64 * 4096) >> 4) | 0xc,
                (4, 1..=15) if slot & 1 == 1 => {
                    let flags = match slot {
                        5 | 9 | 15 => 0x0600_0000_0000_008d,
                        _ => 0x0600_0000_0000_00cd,
                    };
                    ((dma + (5 + slot / 2) as u64 * 4096) >> 4) | flags
                }
                _ => 0,
            };
            if u64::from_le(raw) != expected {
                return false;
            }
        }
    }
    true
}

#[inline(never)]
fn commands(m: &Image, job: &Job) -> bool {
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
    if u64::from_le(m.ring[0]) != 0x0000_3080_4020_3000
        || m.ring[1..].iter().any(|&v| v != 0)
        || m.signal.iter().any(|&v| v != 0)
        || m.push
            .iter()
            .enumerate()
            .any(|(i, &v)| u32::from_le(v) != PUSH.get(i).copied().unwrap_or(0))
    {
        return false;
    }
    let grid = 1 + (job.count - 1) / 128;
    for (i, &raw) in m.cb.iter().enumerate() {
        let expected = match i {
            0 => 128,
            1 | 2 | 4 | 5 => 1,
            3 => grid,
            6 => 0xfe00_0000,
            8 => 0xff00_0000,
            88 => 0x4020_7000,
            89 | 91 => 0x80,
            90 => 0x4020_9000,
            92 => job.count,
            93 => job.base,
            _ => 0,
        };
        if u32::from_le(raw) != expected {
            return false;
        }
    }
    for (i, &raw) in m.qmd.iter().enumerate() {
        let expected = match i {
            4 => 0x40,
            5 => 0xfc00_0000,
            11 => 0x0401_0000,
            12 => grid,
            13 | 14 => 1,
            17 => 0x3404_0000,
            18 => 0x0080_0030,
            19 => 0x0001_0001,
            20 => 0x0002_0a01,
            24 => 0x4020_5000,
            25 => 0x4088_0080,
            26 => job.tag,
            32 => 0x4020_d000,
            33 => 0x00c4_0080,
            48 => 0x4020_b000,
            49 => 0x80,
            51 => 0x8600_0000,
            _ => 0,
        };
        if u32::from_le(raw) != expected {
            return false;
        }
    }
    true
}

#[inline(never)]
fn contents(m: &Image, job: &Job) -> bool {
    for (i, &v) in m.text.iter().enumerate() {
        if v != TEXT.get(i).copied().unwrap_or(0) {
            return false;
        }
    }
    // Independent 64-bit arithmetic from lab/ga102-smoke.rs. Compare with
    // the inverted sentinel, never treat CPU reference data as GPU output.
    for (i, (&src, &dst)) in m.src.iter().zip(&m.dst).enumerate() {
        let x = u32::from_le(src);
        if x != (i as u64 * 0x94d0_49bb) as u32 ^ 0x81ff_23ab {
            return false;
        }
        let expected = if i < job.count as usize {
            let mad = u64::from(x) * 1_664_525 + 1_013_904_223;
            !(mad ^ (u64::from(job.base) + i as u64)) as u32
        } else {
            x ^ job.tag
        };
        if u32::from_le(dst) != expected {
            return false;
        }
    }
    true
}

/// Prepare and check (1) or only check (0) a complete private image.
/// A successful check grants no permission to publish the root or issue work.
///
/// # Safety
/// The caller owns an exclusive, contiguous coherent SYS allocation of len
/// bytes, CPU-accessible at cpu and DMA-mapped at dma for the entire call.
/// No concurrent DMA or CPU access. Mode 0 requires initialized storage.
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
) -> i32 {
    let ptr = cpu.cast::<Image>();
    if ptr.is_null()
        || !ptr.is_aligned()
        || len != LEN
        || cpu.addr().checked_add(LEN).is_none()
        || dma == 0
        || !dma.is_multiple_of(PAGE)
        || mask >= 1 << 47
        || mask & (mask + 1) != 0
        || dma.checked_add(LEN as u64 - 1).is_none_or(|end| end > mask)
        || mode > 1
        || !(1..=1024).contains(&count)
        || tag == 0
    {
        return INVALID;
    }
    let job = Job {
        dma,
        count,
        base,
        tag,
    };
    if mode == 1 {
        // SAFETY: zero every byte before creating references to the image.
        unsafe { ptr.write_bytes(0, 1) };
        if let Err(rc) = build(unsafe { &mut *ptr }, &job) {
            return rc;
        }
    }
    // SAFETY: initialized and exclusively held, with no pending GPU writes.
    let m = unsafe { &*ptr };
    if mappings(m, dma) && commands(m, &job) && contents(m, &job) {
        0
    } else {
        MISMATCH
    }
}
