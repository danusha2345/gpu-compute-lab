// SPDX-License-Identifier: GPL-2.0-only
//! Multiple disjoint CE round trips per publication. Keep the mapping fixed
//! for the lifetime of the channel. The last, short group leaves previously
//! completed lanes resident and checks them again.
use super::*;
use stream::{Job, last_use, workload::Span};

const CAP: usize = 8;
const OUT: usize = SRC + CAP;
const STRIDE: usize = 32; // qwords per push
type Batch = [[u64; WORDS]; OUT + CAP];
type Mutable = [[u64; WORDS]; OUT + CAP - RING];
const _: () = assert!(size_of::<Batch>() == 24 * 4096 && ce::DWORDS == 17);

struct Series {
    base: Probe,
    jobs: usize,
    depth: usize,
}

impl Series {
    fn init(&self, m: &mut Batch) -> Option<()> {
        for page in m.iter_mut() {
            page.fill(0);
        }
        let dma = self.base.base;
        let path = mmu::path(VA)?;
        for (i, page) in m[..4].iter_mut().enumerate() {
            *page.get_mut(*path.get(i)?)? = mmu::pde(dma + (i + 1) as u64 * PAGE, Sys)?.to_le();
        }
        let sys = |i: usize, access| mmu::pte(dma + i as u64 * PAGE, Sys, access, false);
        m[4][1] = sys(RING, ReadOnly)?.to_le();
        m[4][3] = sys(PUSH, ReadOnly)?.to_le();
        m[4][5] = sys(SEM, ReadWrite)?.to_le();
        for lane in 0..self.depth {
            let i = 7 + lane * 6;
            *m[4].get_mut(i)? = sys(SRC + lane, ReadOnly)?.to_le();
            *m[4].get_mut(i + 2)? = sys(OUT + lane, ReadWrite)?.to_le();
            let pa = self.base.vram + lane as u64 * PAGE;
            *m[4].get_mut(i + 4)? = mmu::pte(pa, Vram, ReadWrite, false)?.to_le();
        }
        Some(())
    }

    fn verify_tables(&self, m: &Batch) -> Option<()> {
        verify_levels(&m[..4], self.base.base)?;
        let sys = |p: usize, perm| (self.base.base + p as u64 * PAGE, Sys, perm, false);
        for (i, &raw) in m[4].iter().enumerate() {
            let expected = match i {
                1 => sys(RING, ReadOnly),
                3 => sys(PUSH, ReadOnly),
                5 => sys(SEM, ReadWrite),
                x if x >= 7 && x < 7 + self.depth * 6 && x % 2 == 1 => {
                    let lane = (x - 7) / 6;
                    match (x - 7) % 6 {
                        0 => sys(SRC + lane, ReadOnly),
                        2 => sys(OUT + lane, ReadWrite),
                        _ => (self.base.vram + lane as u64 * PAGE, Vram, ReadWrite, false),
                    }
                }
                _ if raw == 0 => continue,
                _ => return None,
            };
            if mmu::decode_pte(u64::from_le(raw))? != expected {
                return None;
            }
        }
        Some(())
    }

    fn packets(&self, seq: usize, lane: usize, check: bool) -> Option<[[u32; ce::DWORDS]; 2]> {
        let span = Span::new(self.jobs, seq);
        let tag = self.base.tag + seq as u32;
        let va = VA + (7 + 6 * lane) as u64 * PAGE;
        let src = va + span.src as u64;
        let dst = va + 2 * PAGE + span.dst as u64;
        let mid = va + 4 * PAGE + span.mid as u64;
        let sem = VA + 5 * PAGE + 16 * lane as u64;
        let n = span.len as u32;
        if check {
            Some([
                expected_words(src, mid, sem + 8, n, !tag),
                expected_words(mid, dst, sem, n, tag),
            ])
        } else {
            Some([
                ce::byte_packet(src, mid, sem + 8, n, !tag)?,
                ce::byte_packet(mid, dst, sem, n, tag)?,
            ])
        }
    }

    fn prepare(&self, p: &mut Mutable, first: usize) -> Option<()> {
        for lane in 0..self.depth.min(self.jobs - first) {
            let seq = first + lane;
            let job = Job::new(&self.base, self.jobs, seq);
            let start = lane * STRIDE;
            // Borrow the packet in place. Copying the temporary twice can
            // make LLVM emit a shared indirect memcpy in a kernel build.
            let packet = self.packets(seq, lane, false);
            let words = packet.as_ref()?;
            for (out, pair) in p[PUSH - RING]
                .get_mut(start..start + STRIDE)?
                .iter_mut()
                .zip(words.as_flattened().as_chunks::<2>().0)
            {
                *out = (u64::from(pair[0]) | u64::from(pair[1]) << 32).to_le();
            }
            p[SEM - RING].get_mut(2 * lane..2 * lane + 2)?.fill(0);
            let (inputs, outputs) = p.split_at_mut(OUT - RING);
            let src = inputs.get_mut(SRC - RING + lane)?;
            let dst = outputs.get_mut(lane)?;
            for i in 0..WORDS {
                src[i] = pattern(&job.probe, i).to_le();
                dst[i] = job.destination(i, false).to_le();
            }
            let addr = VA + 3 * PAGE + (8 * start) as u64;
            p[0][seq % WORDS] = gpfifo::encode(addr, 136, false)?.to_le();
        }
        Some(())
    }

    fn verify(&self, m: &Batch, done: usize) -> Option<()> {
        self.verify_tables(m)?;
        let last = done.max(self.depth) - 1;
        for (i, &raw) in m[RING].iter().enumerate() {
            let expected = match last_use(last, i, WORDS) {
                Some(seq) => {
                    (VA + 3 * PAGE + seq.checked_rem(self.depth)? as u64 * 256) | (34u64 << 42)
                }
                None => 0,
            };
            if u64::from_le(raw) != expected {
                return None;
            }
        }
        let empty = |s: &[u64]| s.iter().all(|&x| x == 0);
        if !empty(m[SEM].get(2 * self.depth..)?) || !empty(m[PUSH].get(STRIDE * self.depth..)?) {
            return None;
        }
        for lane in 0..CAP {
            let src = m.get(SRC + lane)?;
            let dst = m.get(OUT + lane)?;
            if lane >= self.depth {
                if !empty(src) || !empty(dst) {
                    return None;
                }
                continue;
            }
            let seq = last_use(last, lane, self.depth)?;
            let job = Job::new(&self.base, self.jobs, seq);
            let tag = job.probe.tag;
            let releases = if done == 0 {
                [0, 0]
            } else {
                [u64::from(tag).to_le(), u64::from(!tag).to_le()]
            };
            if m[SEM].get(2 * lane..2 * lane + 2)? != releases {
                return None;
            }
            let words = self.packets(seq, lane, true)?;
            let word = |n: usize| u64::from(words.as_flattened().get(n).copied().unwrap_or(0));
            let offset = lane * STRIDE;
            for (i, &raw) in m[PUSH].get(offset..offset + STRIDE)?.iter().enumerate() {
                if u64::from_le(raw) != word(i * 2) | (word(i * 2 + 1) << 32) {
                    return None;
                }
            }
            for i in 0..WORDS {
                if u64::from_le(src[i]) != pattern(&job.probe, i)
                    || u64::from_le(dst[i]) != job.destination(i, done != 0)
                {
                    return None;
                }
            }
        }
        Some(())
    }

    // Only commit the expected VRAM changes after the entire group passed.
    fn account(&self, m: &Batch, done: usize, shadow: &mut [u8]) -> Option<i32> {
        let first = (done - 1).checked_div(self.depth)? * self.depth;
        let mut bytes = 0;
        for lane in 0..done - first {
            let span = Span::new(self.jobs, first + lane);
            let start = lane * PAGE as usize + span.mid;
            let src = m.get(SRC + lane)?;
            // SAFETY: a fully initialized page is a contiguous array of LE bytes.
            let page =
                unsafe { core::slice::from_raw_parts(src.as_ptr().cast::<u8>(), PAGE as usize) };
            shadow
                .get_mut(start..start + span.len)?
                .copy_from_slice(page.get(span.src..span.src + span.len)?);
            bytes += span.len;
        }
        Some(bytes as i32)
    }
}

/// 1 builds before SET, 0 verifies before first PUT, 2 retires a group
/// and prepares its successor, 3 checks the final state without mutation.
///
/// # Safety
/// Caller owns one coherent image, with no pending GPU writes. Mode 2
/// requires all releases, matching cursors, dma_rmb() and a separate CPU
/// shadow of depth pages. Publish the next group only after dma_wmb().
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_ce_batch(
    mem: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    tag: u32,
    vram: u64,
    jobs: u32,
    depth: u32,
    done: u32,
    mode: u32,
    shadow: *mut u8,
) -> i32 {
    if !matches!((jobs, depth), (2, 2) | (16, 8) | (1040, 7 | 8))
        || done > jobs
        || !(done == jobs || done.is_multiple_of(depth))
        || !matches!((mode, done), (0 | 1, 0) | (2, 1..)) && !(mode == 3 && done == jobs)
        || len != size_of::<Batch>()
        || invalid_mapping(mem, LEN, mask, dma)
        || mem.addr().checked_add(len).is_none()
        || dma.checked_add(len as u64 - 1).is_none_or(|end| end > mask)
        || !(1..=0x7fff_0000).contains(&tag)
        || !vram.is_multiple_of(PAGE)
        || !(1 << 20..=(1 << 37) - u64::from(depth) * PAGE).contains(&vram)
    {
        return -22;
    }
    let s = Series {
        base: live_probe(dma, tag, vram),
        jobs: jobs as usize,
        depth: depth as usize,
    };
    let size = s.depth * PAGE as usize;
    if mode == 2
        && (shadow.is_null()
            || shadow
                .addr()
                .checked_add(size)
                .is_none_or(|end| end > mem.addr() && shadow.addr() < mem.addr() + len))
    {
        return -22;
    }
    let done = done as usize;
    let pages = mem.wrapping_add(RING * PAGE as usize).cast::<Mutable>();
    if mode == 1 {
        // SAFETY: no active mapping before SET.
        if s.init(unsafe { &mut *mem.cast::<Batch>() }).is_none()
            || s.prepare(unsafe { &mut *pages }, 0).is_none()
        {
            return -22;
        }
    }
    // SAFETY: the owner has synchronized the entire image.
    let m = unsafe { &*mem.cast::<Batch>() };
    if s.verify(m, done).is_none() {
        return -84;
    }
    if mode != 2 {
        return 0;
    }
    // SAFETY: disjoint, initialized shadow provided by the owner.
    let shadow = unsafe { core::slice::from_raw_parts_mut(shadow, size) };
    let Some(bytes) = s.account(m, done, shadow) else {
        return -22;
    };
    // SAFETY: the borrow above ended. Never mutate a published MMU.
    if done < s.jobs && s.prepare(unsafe { &mut *pages }, done).is_none() {
        return -22;
    }
    bytes
}

#[cfg(test)]
#[path = "ce_batch_tests.rs"]
mod tests;
