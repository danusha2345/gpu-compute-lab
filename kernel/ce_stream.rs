// SPDX-License-Identifier: GPL-2.0-only
//! Single outstanding SYS -> VRAM -> SYS job on a persistent CE channel.
//! The CPU never edits a live PTE. A new job can replace a completed one
//! only after observing both releases, GET, PUT and all expected bytes.
use super::*;

const SLOTS: usize = 15; // coprime to 512: slot zero changes on each ring wrap
const STRIDE: usize = 32; // 256 bytes per push, last slot is a guard
#[path = "ce_workload.rs"]
pub(super) mod workload;
const _: () = assert!(STRIDE * (SLOTS + 1) == WORDS && 2 * ce::DWORDS == 34);

pub(super) struct Job {
    pub(super) probe: Probe,
    seq: usize,
    src: usize,
    dst: usize,
    mid: usize,
    len: usize,
}

impl Job {
    // All callers have already validated the complete span of tag values.
    pub(super) fn new(base: &Probe, jobs: usize, seq: usize) -> Self {
        Self::with_span(base, seq, workload::Span::new(jobs, seq))
    }

    pub(super) fn with_span(base: &Probe, seq: usize, span: workload::Span) -> Self {
        let workload::Span { src, dst, mid, len } = span;
        Self {
            probe: live_probe(base.base, base.tag + seq as u32, base.vram),
            seq,
            src,
            dst,
            mid,
            len,
        }
    }

    fn addresses(&self) -> [u64; 4] {
        [
            VA + 7 * PAGE + self.src as u64,
            VRAM_VA + self.mid as u64,
            VA + 9 * PAGE + self.dst as u64,
            VA + 5 * PAGE,
        ]
    }

    fn packets(&self, check: bool) -> Option<[[u32; ce::DWORDS]; 2]> {
        let [src, mid, dst, sem] = self.addresses();
        let tag = self.probe.tag;
        let n = self.len as u32;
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

    // The lower nine index bits identify a word within its page. Include
    // the logical page in the pattern to expose swaps even on a full copy.
    #[inline]
    pub(super) fn source(&self, i: usize) -> u64 {
        pattern(&self.probe, i & (WORDS - 1))
            ^ ((i / WORDS) as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
    }

    // Outside the copy, the destination retains the complement of the source
    // at that index. Inside the copy, force every initial byte to differ from
    // the expected result, including one-byte transfers at unaligned offsets.
    pub(super) fn destination(&self, i: usize, completed: bool) -> u64 {
        let at = i * 8;
        let original = self.source(i);
        if at >= self.dst + self.len || at + 8 <= self.dst {
            return !original;
        }
        if self.dst <= at && at + 8 <= self.dst + self.len {
            let read = self.src + (at - self.dst);
            let shift = (read & 7) * 8;
            let lo = self.source(read / 8);
            let value = if shift == 0 {
                lo
            } else {
                (lo >> shift) | (self.source(read / 8 + 1) << (64 - shift))
            };
            return if completed { value } else { !value };
        }
        let mut bytes = (!original).to_le_bytes();
        for (j, b) in bytes.iter_mut().enumerate() {
            if (self.dst..self.dst + self.len).contains(&(at + j)) {
                let read = self.src + (at + j - self.dst);
                let value = self.source(read / 8).to_le_bytes()[read & 7];
                *b = if completed { value } else { !value };
            }
        }
        u64::from_le_bytes(bytes)
    }

    fn verify_data(&self, image: &Image) -> Option<()> {
        for i in 0..WORDS {
            let release = match i {
                0 => u64::from(self.probe.tag),
                1 => u64::from(!self.probe.tag),
                _ => 0,
            };
            if u64::from_le(image[SEM][i]) != release
                || u64::from_le(image[SRC][i]) != pattern(&self.probe, i)
                || u64::from_le(image[DST][i]) != self.destination(i, true)
                || image[USERD][i] != 0
            {
                return None;
            }
        }
        Some(())
    }

    // Only the five coherent pages past the immutable MMU are writable here.
    fn prepare(&self, pages: &mut [[u64; WORDS]; 5]) -> Option<()> {
        let [ring, push, sem, src, dst] = pages;
        let offset = self.seq % SLOTS * STRIDE;
        let pb = self.packets(false)?;
        let entry = gpfifo::encode(VA + 3 * PAGE + (8 * offset) as u64, 34 * 4, false)?;
        for (out, pair) in push
            .get_mut(offset..offset + STRIDE)?
            .iter_mut()
            .zip(pb.as_flattened().as_chunks::<2>().0)
        {
            *out = (u64::from(pair[0]) | u64::from(pair[1]) << 32).to_le();
        }
        sem[0] = 0;
        sem[1] = 0;
        for i in 0..WORDS {
            src[i] = pattern(&self.probe, i).to_le();
            dst[i] = self.destination(i, false).to_le();
        }
        ring[self.seq & 511] = entry.to_le();
        Some(())
    }
}

pub(super) fn last_use(last: usize, slot: usize, stride: usize) -> Option<usize> {
    let count = last.checked_sub(slot)? / stride;
    Some(slot + count * stride)
}

// Reconstruct the entire ring and push history, including retired slots,
// untouched words, and packets replaced since the previous wrap.
fn verify_queue(m: &Image, base: &Probe, jobs: usize, last: usize) -> Option<()> {
    for (slot, &entry) in m[RING].iter().enumerate() {
        let expected = match last_use(last, slot, WORDS) {
            Some(seq) => (VA + 3 * PAGE + (seq % SLOTS) as u64 * 256) | (34u64 << 42),
            None => 0,
        };
        if u64::from_le(entry) != expected {
            return None;
        }
    }
    for (slot, block) in m[PUSH].chunks_exact(STRIDE).enumerate() {
        let Some(seq) = last_use(last, slot, SLOTS).filter(|_| slot < SLOTS) else {
            if block.iter().any(|&v| v != 0) {
                return None;
            }
            continue;
        };
        let words = Job::new(base, jobs, seq).packets(true)?;
        let word = |n: usize| u64::from(words.as_flattened().get(n).copied().unwrap_or(0));
        for (i, &v) in block.iter().enumerate() {
            if u64::from_le(v) != word(i * 2) | (word(i * 2 + 1) << 32) {
                return None;
            }
        }
    }
    Some(())
}

/// Return the verified payload length, or a negative errno. Step zero is
/// the existing, sealed full-page probe. A request to advance after the
/// final job is rejected. Final verification never writes to the image.
///
/// # Safety
/// Caller provides the same coherent image and device lease throughout.
/// Before calling, observe both expected releases, matching GET and PUT,
/// and order writes with dma_rmb(), or prove shutdown. The CPU has sole
/// access to the data, ring and push until the next publication. Order
/// preparation with dma_wmb() before advancing PUT.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_ce_advance(
    mem: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    tag: u32,
    vram: u64,
    jobs: u32,
    done: u32,
    advance: u32,
) -> i32 {
    if invalid_mapping(mem, len, mask, dma)
        || !(1 << 20..1 << 37).contains(&vram)
        || !vram.is_multiple_of(PAGE)
        || !(1..=0x7fff_0000).contains(&tag)
        || !matches!(jobs, 2 | 16 | 1040)
        || done == 0
        || done > jobs
        || advance != u32::from(done < jobs)
    {
        return -22;
    }
    let base = live_probe(dma, tag, vram);
    let last = (done - 1) as usize;
    let job = Job::new(&base, jobs as usize, last);
    // SAFETY: the owner has observed the releases and transferred ownership.
    let m = unsafe { &*mem.cast::<Image>() };
    if verify_tables(m, &base).is_none()
        || job.verify_data(m).is_none()
        || verify_queue(m, &base, jobs as usize, last).is_none()
    {
        return -84;
    }
    if advance != 0 {
        // SAFETY: shared borrow ended; pages 5..10 only, no PTE writes.
        let pages = unsafe { &mut *mem.add(RING * PAGE as usize).cast::<[[u64; WORDS]; 5]>() };
        if Job::new(&base, jobs as usize, done as usize)
            .prepare(pages)
            .is_none()
        {
            return -22;
        }
    }
    job.len as i32
}

#[cfg(test)]
#[path = "ce_stream_tests.rs"]
mod tests;
