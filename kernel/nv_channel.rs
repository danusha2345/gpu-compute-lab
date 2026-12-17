// SPDX-License-Identifier: GPL-2.0-only
//! GA10x GPFIFO and C7B5 model. The only producer owns a mapped CPU
//! image and the entire queue until all submitted work has retired.
use super::{DEPTH, EIO, EPROTO, NvRing, Result, Ticket};
use crate::{
    nv_space::{Mapping, Space, TABLE_WORDS},
    vram::{Arena, PAGE, Range, Slot},
};
#[path = "app_queue.rs"]
mod app;
#[path = "byte_plan.rs"]
mod byte_plan;
#[path = "ce.rs"]
mod ce;
#[path = "channel_layout.rs"]
mod layout;
#[path = "channel_memory.rs"]
mod memory;
#[path = "copy_plan.rs"]
mod plan;
#[path = "channel_stage.rs"]
pub(crate) mod stage;
#[cfg(test)]
#[path = "nv_channel_tests.rs"]
mod tests;

use ce::DWORDS;
use layout::Layout;
use memory::{Image, Role::*};
use plan::{BATCH, GUARD, LENGTH, WAVES, value};
const _: () = assert!(plan::SLOTS == DEPTH && BATCH < DEPTH && DEPTH.is_power_of_two());
const USERD: usize = 0x88 / 8;
const TABLE_COUNT: usize = 6;
const WORDS: usize = TABLE_COUNT * TABLE_WORDS + memory::DATA_WORDS;
const MASK: u32 = DEPTH as u32 - 1;

// A slot/fence pair can recur on a different root or after a restart.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
struct Submission {
    ring: Mapping,
    t: Ticket,
}
#[derive(Clone, Copy, Default)]
struct Chunk {
    from: usize,
    to: usize,
    words: usize,
}

// Independent of the packet builder. Both replay paths verify every word.
fn expected_words(src: u64, dst: u64, sem: u64, len: u32, tag: u32) -> [u32; DWORDS] {
    [
        0x20018000,
        0xc7b5,
        0x20048100,
        (src >> 32) as u32,
        src as u32,
        (dst >> 32) as u32,
        dst as u32,
        0x20018106,
        len,
        0x200180c0,
        0x186,
        0x20038090,
        (sem >> 32) as u32,
        sem as u32,
        tag,
        0x200180c0,
        12,
    ]
}

impl Image<'_, '_> {
    fn cursors(&self) -> Result<(u32, u32)> {
        let pair = self.read(USERD)?;
        let (get, put) = (pair as u32, (pair >> 32) as u32);
        if get > MASK || put > MASK {
            return Err(EPROTO);
        }
        Ok((get, put))
    }

    fn start(&mut self, last: u64) -> Result<NvRing> {
        if self.started {
            return Err(-16);
        }
        let mut q = NvRing::new(self.layout.push, DEPTH as u32)?;
        q.mapping = Some(self.run(Ring)?.map);
        q.ring.last = last;
        let cursor = last & u64::from(MASK);
        self.write(USERD, cursor | (cursor << 32))?;
        self.seed(Signal, self.layout.sem, last as u32)?;
        self.started = true;
        self.confirmed = last;
        self.submitted = last;
        Ok(q)
    }

    fn stage(&mut self, q: &mut NvRing) -> Result<Submission> {
        let (get, put) = self.cursors()?;
        if put != q.ring.last as u32 & MASK
            || q.ring.last != self.submitted
            || q.base != self.layout.push
        {
            return Err(EPROTO);
        }
        let ring = self.run(Ring)?.map;
        if q.mapping != Some(ring) {
            return Err(EPROTO);
        }
        let t = q.prepare_with(DWORDS as u32 * 4, false, |t, gp| {
            let pb = gp & ((1 << 40) - 1);
            let (src, dst) = self.layout.ranges(t.slot)?;
            let packet =
                ce::packet(src, dst, self.layout.sem, LENGTH, t.fence as u32).ok_or(EPROTO)?;
            // Resolve the final word too. Each slot leases a whole page.
            let head = self.offset(Push, pb, false)?;
            let tail = self.offset(Push, pb + 4 * (DWORDS - 1) as u64, false)?;
            if tail != head + DWORDS - 1 {
                return Err(EPROTO);
            }
            let entry = self.offset(Ring, self.layout.ring + u64::from(put) * 8, false)? / 2;
            self.validate_transfer(src, dst)?;
            self.offset(Signal, self.layout.sem, true)?;
            self.stage_packet(head, entry, &packet, gp, t.fence)
        })?;
        // Only this store publishes the packet. USERD is a checked CPU
        // word, not a hardware doorbell or a substitute for a DMA barrier.
        core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
        self.write(USERD, u64::from(get) | (u64::from((put + 1) & MASK) << 32))?;
        Ok(Submission { ring, t })
    }

    // Length <= one page. Different starting offsets can produce up to
    // three contiguous pairs. Resolve all pairs before touching any data.
    fn validate_transfer(&self, src: u64, dst: u64) -> Result<[Chunk; 3]> {
        let mut pieces = [Chunk::default(); 3];
        let mut pos = 0u64;
        for piece in &mut pieces {
            if pos == u64::from(LENGTH) {
                break;
            }
            let a = src + pos;
            let b = dst + pos;
            let n = (u64::from(LENGTH) - pos)
                .min(PAGE - a % PAGE)
                .min(PAGE - b % PAGE);
            let from = self.offset(Source, a, false)?;
            let to = self.offset(Target, b, true)?;
            let words = (n / 4) as usize;
            if self.offset(Source, a + n - 4, false)? != from + words - 1
                || self.offset(Target, b + n - 4, true)? != to + words - 1
            {
                return Err(EPROTO);
            }
            *piece = Chunk { from, to, words };
            pos += n;
        }
        if pos != u64::from(LENGTH) {
            return Err(EPROTO);
        }
        Ok(pieces)
    }

    fn replay(&mut self, q: &NvRing, submission: Submission) -> Result<()> {
        let (get, put) = self.cursors()?;
        let t = submission.t;
        if q.mapping != Some(submission.ring)
            || self.run(Ring)?.map != submission.ring
            || get == put
            || get != t.slot
            || put != q.ring.last as u32 & MASK
            || self.submitted != q.ring.last
        {
            return Err(EPROTO);
        }
        let slot = get as usize & (DEPTH - 1);
        let raw =
            self.read(self.offset(Ring, self.layout.ring + u64::from(get) * 8, false)? / 2)?;
        let pin = q.pins[slot].as_ref().ok_or(EPROTO)?;
        let pb = self.layout.push + u64::from(pin.first) * PAGE;
        if q.ring.failed
            || q.arena.occupied & pin.mask != pin.mask
            || raw != u64::from_le(q.words[slot])
            || Some(raw) != crate::gpfifo::encode(pb, DWORDS as u32 * 4, false)
            || q.ring.live[slot] != t.fence
        {
            return Err(EPROTO);
        }
        let (src, dst) = self.layout.ranges(t.slot)?;
        let sem = self.layout.sem;
        // Compare every method and operand, independent of the encoder.
        let expected = expected_words(src, dst, sem, LENGTH, t.fence as u32);
        for (i, w) in expected.into_iter().enumerate() {
            if self.load(Push, pb + i as u64 * 4)? != w {
                return Err(EPROTO);
            }
        }
        let parts = self.validate_transfer(src, dst)?;
        let completion = self.offset(Signal, sem, true)?;
        for part in parts {
            for i in 0..part.words {
                self.put_word(part.to + i, self.word(part.from + i)?)?;
            }
        }
        self.write(USERD, u64::from((get + 1) & MASK) | (u64::from(put) << 32))?;
        self.put_word(completion, t.fence as u32)
    }

    fn retire(&mut self, q: &mut NvRing, submission: Submission) -> Result<()> {
        let t = submission.t;
        if q.mapping != Some(submission.ring)
            || submission.ring != self.run(Ring)?.map
            || self.submitted != q.ring.last
            || self.confirmed.checked_add(1) != Some(t.fence)
            || t.slot != self.confirmed as u32 & MASK
        {
            return Err(EPROTO);
        }
        let (get, put) = self.cursors()?;
        let done = self.load(Signal, self.layout.sem)?;
        let pending = self.submitted.checked_sub(self.confirmed).ok_or(EPROTO)?;
        let fetched = get.wrapping_sub(t.slot) & MASK;
        let completed = done.wrapping_sub(self.confirmed as u32);
        if put != q.ring.last as u32 & MASK
            || pending >= DEPTH as u64
            || u64::from(fetched) > pending
            || completed > fetched
        {
            return Err(EPROTO);
        }
        if completed == 0 {
            return Err(EIO);
        }
        core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
        q.complete(t)?;
        self.confirmed = t.fence;
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Stats {
    pub submitted: u64,
    pub retired: u64,
    pub bytes: u64,
    pub fence: u64,
}
#[inline(never)]
fn drive(im: &mut Image<'_, '_>, local: &mut Arena<'_>, sys: &mut Arena<'_>) -> Result<Stats> {
    let mut q = im.start(plan::START)?;
    let mut stats = Stats {
        submitted: 0,
        retired: 0,
        bytes: 0,
        fence: 0,
    };
    for wave in 0..WAVES {
        let mut batch = [None; BATCH];
        for (pos, job) in batch.iter_mut().enumerate() {
            let (_, put) = im.cursors()?;
            let (src, dst) = im.layout.ranges(put)?;
            for va in [dst - 4, dst + u64::from(LENGTH)] {
                im.seed(Target, va, GUARD)?
            }
            for i in 0..LENGTH / 4 {
                im.seed(Source, src + u64::from(i) * 4, value(q.ring.last + 1, i))?;
            }
            let posted = im.stage(&mut q)?;
            if (posted.t.slot, posted.t.fence) != plan::transfer(wave, pos) {
                return Err(EPROTO);
            }
            stats.submitted += 1;
            *job = Some(posted);
        }
        if im.retire(&mut q, batch[0].ok_or(EPROTO)?) != Err(EIO)
            || im.release(local, sys) != Err(-16)
            || im.space.unmap(im.run(Target)?.map, im.confirmed) != Err(-16)
        {
            return Err(EPROTO);
        }
        for item in batch {
            im.replay(&q, item.ok_or(EPROTO)?)?;
        }
        for item in batch {
            let job = item.ok_or(EPROTO)?;
            let (_, dst) = im.layout.ranges(job.t.slot)?;
            im.retire(&mut q, job)?;
            for i in 0..LENGTH / 4 {
                if im.load(Target, dst + u64::from(i) * 4)? != value(job.t.fence, i) {
                    return Err(EIO);
                }
            }
            for va in [dst - 4, dst + u64::from(LENGTH)] {
                if im.load(Target, va)? != GUARD {
                    return Err(EIO);
                }
            }
            stats.retired += 1;
            stats.bytes += u64::from(LENGTH);
        }
    }
    stats.fence = im.confirmed;
    if !q.ring.idle()
        || q.arena.occupied != 0
        || im.cursors()? != (0, 0)
        || im.load(Signal, im.layout.sem)? != 16
        || stats.bytes != u64::from(plan::PAYLOAD_BYTES)
        || stats.submitted != stats.retired
        || stats.fence != plan::START + stats.retired
    {
        return Err(EIO);
    }
    Ok(stats)
}

// The synthetic SYS range describes a CPU fixture. It is never registered
// with a device. Its identity is bound to this root for one allocation epoch.
#[inline(never)]
pub(crate) fn exercise(local: &mut Arena<'_>, image: &mut [u64]) -> Result<Stats> {
    let (device, epoch) = local.identity();
    let mut sys_slots = [Slot::EMPTY; 6];
    let sys_id = if device == u64::MAX {
        u64::MAX - 1
    } else {
        device + 1
    };
    let mut sys = Arena::new(
        sys_id,
        epoch,
        &[Range {
            start: 1 << 48,
            end: (1 << 48) + (DEPTH as u64 + 2) * PAGE,
        }],
        &[],
        &mut sys_slots,
    )?;
    let base = ((epoch & 255) << 30) + (1 << 21) - 11 * PAGE;
    let layout = Layout::packed(base)?;
    let before = (local.free_bytes(), sys.free_bytes());
    let stats = run(local, &mut sys, image, layout)?;
    if before != (local.free_bytes(), sys.free_bytes()) {
        return Err(EIO);
    }
    Ok(stats)
}

#[inline(never)]
fn run(
    local: &mut Arena<'_>,
    sys: &mut Arena<'_>,
    image: &mut [u64],
    layout: Layout,
) -> Result<Stats> {
    let mut bindings = [None; 5];
    let (pages, backing) = image
        .get_mut(..WORDS)
        .ok_or(-90)?
        .split_at_mut_checked(TABLE_COUNT * TABLE_WORDS)
        .ok_or(-90)?;
    let mut space = Space::new(local, 3, pages, &mut bindings)?;
    let mut im = Image::new(&mut space, 3, layout, backing)?;
    im.bind(local, sys)?;
    let stats = drive(&mut im, local, sys)?;
    im.release(local, sys)?;
    Ok(stats)
}

#[inline(never)]
fn preflight(image: &mut [u64]) -> Result<u32> {
    if image.len() != WORDS {
        return Err(EPROTO);
    }
    let mut slots = [Slot::EMPTY; 8];
    let range = Range {
        start: 1 << 26,
        end: (1 << 26) + 32 * PAGE,
    };
    // The backing and all tokens are private to this single invocation.
    let mut local = Arena::new(image.as_ptr().addr() as u64, 8, &[range], &[], &mut slots)?;
    Ok(exercise(&mut local, image)?.bytes as u32)
}

#[cfg(not(test))]
unsafe extern "C" {
    // Let the C headers expand the kernel's allocation accounting wrapper.
    #[link_name = "gcl_vzalloc"]
    fn vzalloc(bytes: usize) -> *mut u8;
    fn vfree(p: *mut u8);
}

// The scratch image must not live on the kernel stack. This is ordinary
// zeroed CPU memory and is never registered with DMA or a physical GPU.
#[cfg(not(test))]
#[unsafe(no_mangle)]
pub extern "C" fn gcl_nv_shadow() -> i32 {
    // SAFETY: sleepable probe context. Zeroed allocation, naturally aligned,
    // exclusively owned until vfree. No pointer escapes preflight.
    unsafe {
        let p = vzalloc(WORDS * 8);
        if p.is_null() {
            return -12;
        }
        let result = preflight(core::slice::from_raw_parts_mut(p.cast::<u64>(), WORDS));
        vfree(p);
        match result {
            Ok(bytes) => bytes as i32,
            Err(e) => e,
        }
    }
}
