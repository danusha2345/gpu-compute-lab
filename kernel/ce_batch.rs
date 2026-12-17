// SPDX-License-Identifier: GPL-2.0-only
//! Multiple disjoint CE round trips per publication. Only the dedicated TLB
//! tests replace a leaf. The last, short group leaves previously
//! completed lanes resident and checks them again.
use super::*;
#[path = "ce_tlb.rs"]
mod tlb;
use stream::{Job, last_use, workload::Span};

const STRIDE: usize = 32; // qwords per push
type Page = [u64; WORDS];
type Header = [Page; SRC]; // four PDE levels, PTEs, ring, push, semaphore
#[cfg(test)]
type Batch = [Page; 24]; // original single-page profiles
const _: () = assert!(size_of::<Page>() == 4096 && ce::DWORDS == 17);

struct Series {
    base: Probe,
    jobs: usize,
    depth: usize,
    step: usize,
    width: usize,
    capacity: usize, // physical pages in each of src and dst
}

impl Series {
    fn span(&self, seq: usize) -> Option<Span> {
        let span = if self.width == 1 {
            Span::new(self.jobs, seq)
        } else {
            Span::wide(self.step, seq)?
        };
        let end = span.src.max(span.mid).max(span.dst).checked_add(span.len)?;
        (span.len != 0 && end <= self.width * PAGE as usize).then_some(span)
    }

    // Same contiguous VA layout in both tests. Interleaving the backing
    // pages of different lanes forces a non-adjacent DMA page at every hop.
    fn slot(&self, lane: usize, page: usize) -> usize {
        if matches!(self.step, 28 | 29) {
            page * self.depth + lane
        } else {
            lane * self.width + page
        }
    }

    fn init(&self, m: &mut Header) -> Option<()> {
        let dma = self.base.base;
        let path = mmu::path(VA)?;
        for (i, page) in m[..4].iter_mut().enumerate() {
            *page.get_mut(*path.get(i)?)? = mmu::pde(dma + (i + 1) as u64 * PAGE, Sys)?.to_le();
        }
        let sys = |i: usize, access| mmu::pte(dma + i as u64 * PAGE, Sys, access, false);
        m[4][1] = sys(RING, ReadOnly)?.to_le();
        m[4][3] = sys(PUSH, ReadOnly)?.to_le();
        m[4][5] = sys(SEM, ReadWrite)?.to_le();
        let stride = self.width + 1;
        for lane in 0..self.depth {
            for page in 0..self.width {
                let i = 7 + 3 * lane * stride + page;
                let slot = self.slot(lane, page);
                *m[4].get_mut(i)? = sys(SRC + slot, ReadOnly)?.to_le();
                *m[4].get_mut(i + stride)? = sys(SRC + self.capacity + slot, ReadWrite)?.to_le();
                let pa = self.base.vram + slot as u64 * PAGE;
                *m[4].get_mut(i + 2 * stride)? = mmu::pte(pa, Vram, ReadWrite, false)?.to_le();
            }
        }
        Some(())
    }

    fn verify_tables(&self, m: &Header, group: usize) -> Option<()> {
        verify_levels(&m[..4], self.base.base)?;
        let sys = |p: usize, perm| (self.base.base + p as u64 * PAGE, Sys, perm, false);
        let stride = self.width + 1;
        for (i, &raw) in m[4].iter().enumerate() {
            let expected = match i {
                1 => sys(RING, ReadOnly),
                3 => sys(PUSH, ReadOnly),
                5 => sys(SEM, ReadWrite),
                x if x >= 7 && x < 7 + self.depth * 3 * stride => {
                    let page = (x - 7).checked_rem(stride)?;
                    if page == self.width {
                        if raw != 0 {
                            return None;
                        }
                        continue;
                    }
                    let segment = (x - 7).checked_div(stride)?;
                    let lane = segment / 3;
                    let j = if !matches!(self.step, 28 | 29) {
                        lane * self.width + page
                    } else {
                        lane + page * self.depth
                    };
                    match segment % 3 {
                        0 => sys(SRC + j, ReadOnly),
                        1 if self.step >= 30 && j == 0 => sys(tlb::active(group), ReadWrite),
                        1 => sys(SRC + self.capacity + j, ReadWrite),
                        _ => (self.base.vram + j as u64 * PAGE, Vram, ReadWrite, false),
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
        let span = self.span(seq)?;
        let tag = self.base.tag + seq as u32;
        let stride = (self.width + 1) as u64 * PAGE;
        let va = VA + 7 * PAGE + 3 * lane as u64 * stride;
        let src = va + span.src as u64;
        let dst = va + stride + span.dst as u64;
        let mid = va + 2 * stride + span.mid as u64;
        let sem = VA + 5 * PAGE + 16 * lane as u64;
        let n = span.len as u32;
        if check {
            Some([
                expected_words(src, mid, sem + 8, n, !tag),
                expected_words(mid, dst, sem, n, tag),
            ])
        } else {
            Some([
                ce::mapped_packet(src, mid, sem + 8, n, !tag)?,
                ce::mapped_packet(mid, dst, sem, n, tag)?,
            ])
        }
    }

    fn output(&self, slot: usize, first: usize) -> usize {
        if self.step >= 30 && slot == 0 {
            tlb::active(first / 2) - SRC - self.capacity
        } else {
            slot
        }
    }

    fn prepare(&self, pages: &mut [Page], first: usize) -> Option<()> {
        let (p, data) = pages.split_first_chunk_mut::<3>()?;
        let (inputs, outputs) = data.split_at_mut_checked(self.capacity)?;
        for lane in 0..self.depth.min(self.jobs - first) {
            let seq = first + lane;
            let job = Job::with_span(&self.base, seq, self.span(seq)?);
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
            for page in 0..self.width {
                let slot = self.slot(lane, page);
                let src = inputs.get_mut(slot)?;
                let dst = outputs.get_mut(self.output(slot, first))?;
                let offset = page * WORDS;
                if matches!(self.step, 27 | 29) {
                    for i in 0..WORDS {
                        src[i] = job.source(offset + i).to_le();
                        dst[i] = !src[i];
                    }
                } else {
                    for i in 0..WORDS {
                        src[i] = job.source(offset + i).to_le();
                        dst[i] = job.destination(offset + i, false).to_le();
                    }
                }
            }
            let addr = VA + 3 * PAGE + (8 * start) as u64;
            p[0][seq % WORDS] = gpfifo::encode(addr, 136, false)?.to_le();
        }
        Some(())
    }

    fn verify(&self, pages: &[Page], done: usize, pending: bool) -> Option<()> {
        let (m, data) = pages.split_first_chunk::<SRC>()?;
        let (inputs, outputs) = data.split_at_checked(self.capacity)?;
        // A pending successor is checked after the targeted invalidation
        // and before advancing PUT. Its releases must still be zero.
        let last = if pending {
            done + self.depth - 1
        } else {
            done.max(self.depth) - 1
        };
        let group = last / 2; // The remap profiles always have two lanes.
        let completed = !pending && done != 0;
        self.verify_tables(m, group)?;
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
        let used = self.depth * self.width;
        if self.step >= 30 {
            // Before the first swap the spare must be pristine. Later the
            // inactive page must still contain the prior lane-0 result.
            let retired = pages.get(tlb::active(group ^ 1))?;
            if group == 0 {
                if !empty(retired) {
                    return None;
                }
            } else {
                let seq = (group - 1) * 2;
                let old = Job::with_span(&self.base, seq, self.span(seq)?);
                if retired
                    .iter()
                    .enumerate()
                    .any(|(i, &word)| u64::from_le(word) != old.source(i))
                {
                    return None;
                }
            }
        }
        for page in inputs
            .get(used..)?
            .iter()
            .chain(outputs.get(used..self.capacity)?)
        {
            if !empty(page) {
                return None;
            }
        }
        for lane in 0..self.depth {
            let seq = last_use(last, lane, self.depth)?;
            let job = Job::with_span(&self.base, seq, self.span(seq)?);
            let tag = job.probe.tag;
            let releases = if !completed {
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
            for page in 0..self.width {
                let slot = self.slot(lane, page);
                let src = inputs.get(slot)?;
                let dst = outputs.get(self.output(slot, seq))?;
                let start = page * WORDS;
                if matches!(self.step, 27 | 29) {
                    let flip = if !completed { u64::MAX } else { 0 };
                    for i in 0..WORDS {
                        let word = job.source(start + i).to_le();
                        if src[i] != word || dst[i] != (word ^ flip) {
                            return None;
                        }
                    }
                } else {
                    for i in 0..WORDS {
                        if u64::from_le(src[i]) != job.source(start + i)
                            || u64::from_le(dst[i]) != job.destination(start + i, completed)
                        {
                            return None;
                        }
                    }
                }
            }
        }
        Some(())
    }

    // Only commit the expected VRAM changes after the entire group passed.
    fn account(&self, m: &[Page], done: usize, shadow: &mut [u8]) -> Option<i32> {
        let first = (done - 1).checked_div(self.depth)? * self.depth;
        let mut bytes = 0;
        const SIZE: usize = PAGE as usize;
        for lane in 0..done - first {
            let span = self.span(first + lane)?;
            let mut copied = 0;
            // Each end can reach its next page at a different byte. Advance
            // independently and never assume consecutive physical pages.
            while copied < span.len {
                let read = span.src + copied;
                let write = span.mid + copied;
                let n = (span.len - copied)
                    .min(SIZE - read % SIZE)
                    .min(SIZE - write % SIZE);
                let src = m.get(SRC + self.slot(lane, read / SIZE))?;
                let start = self.slot(lane, write / SIZE) * SIZE + write % SIZE;
                // SAFETY: the initialized page is a contiguous array of LE bytes.
                let page = unsafe { core::slice::from_raw_parts(src.as_ptr().cast::<u8>(), SIZE) };
                shadow
                    .get_mut(start..start + n)?
                    .copy_from_slice(page.get(read % SIZE..read % SIZE + n)?);
                copied += n;
            }
            bytes += span.len;
        }
        Some(bytes as i32)
    }
}

/// 1 builds before SET, 0 verifies before first PUT, 2 retires a group
/// and prepares its successor, 3 checks the final state without mutation.
/// 4 checks the next image after the C owner has switched the leaf and
/// confirmed invalidation. The Rust side never writes a live PTE.
///
/// # Safety
/// Caller owns one coherent image, with no pending GPU writes. Mode 2
/// requires all releases, matching cursors, dma_rmb() and a separate CPU
/// shadow of depth * width pages. Publish the next group only after dma_wmb().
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
    step: u32,
) -> i32 {
    let width: usize = match (step, jobs, depth) {
        (21, 2, 2) | (22, 16, 8) | (23, 1040, 8) | (24, 1040, 7) => 1,
        (25, 2, 2) | (26, 16, 4) | (30, 4, 2) | (31, 16, 2) | (32, 1040, 2) => 2,
        (27 | 29, 128, 4) | (28, 1040, 3) => 16,
        _ => return -22,
    };
    let capacity = if width == 1 {
        8
    } else {
        depth as usize * width
    };
    let size = depth as usize * width * PAGE as usize;
    let pending = mode == 4 && step >= 30 && done > 0 && done < jobs;
    if depth == 0
        || len != (SRC + 2 * capacity + usize::from(step >= 30)) * PAGE as usize
        || done > jobs
        || !(done == jobs || done.checked_rem(depth) == Some(0))
        || !(matches!((mode, done), (0 | 1, 0) | (2, 1..)) || mode == 3 && done == jobs || pending)
        || invalid_mapping(mem, LEN, mask, dma)
        || mem.addr().checked_add(len).is_none()
        || dma.checked_add(len as u64 - 1).is_none_or(|end| end > mask)
        || !(1..=0x7fff_0000).contains(&tag)
        || !vram.is_multiple_of(PAGE)
        || !(1 << 20..=(1 << 37) - size as u64).contains(&vram)
    {
        return -22;
    }
    let s = Series {
        base: live_probe(dma, tag, vram),
        step: step as usize,
        width,
        capacity,
        jobs: jobs as usize,
        depth: depth as usize,
    };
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
    let count = len / size_of::<Page>();
    // SAFETY: len, allocation and exclusivity are established by the owner.
    // Once published, a mutable slice may only cover the pages after the MMU.
    let prepare = |first| unsafe {
        let data = mem.cast::<Page>().add(RING);
        s.prepare(core::slice::from_raw_parts_mut(data, count - RING), first)
    };
    if mode == 1 {
        // SAFETY: no active mapping before SET. End this borrow before prepare.
        unsafe { core::ptr::write_bytes(mem, 0, len) };
        if s.init(unsafe { &mut *mem.cast::<Header>() }).is_none() || prepare(0).is_none() {
            return -22;
        }
    }
    // SAFETY: the owner has synchronized the entire image.
    let m = unsafe { core::slice::from_raw_parts(mem.cast::<Page>(), count) };
    if s.verify(m, done, pending).is_none() {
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
    if done < s.jobs && prepare(done).is_none() {
        return -22;
    }
    bytes
}

#[cfg(test)]
#[path = "ce_batch_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "ce_wide_tests.rs"]
mod wide_tests;
