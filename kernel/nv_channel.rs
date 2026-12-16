//! GA10x channel shadow. All addresses are offsets in a private CPU image.
//! No BAR, GPU address space, firmware channel, or device notification.
use super::{DEPTH, EIO, EPROTO, NvRing, Result, Ticket};
use crate::nv_mmu::{self as mmu, Access, Aperture, PAGE};
#[path = "copy_plan.rs"]
mod plan;
use plan::{BATCH, GUARD, LENGTH, WAVES, value};
const _: () = assert!(plan::SLOTS == DEPTH && BATCH < DEPTH);

const BASE: u64 = 0x2_001f_5000;
const PUSH: u64 = BASE + PAGE;
const SEM: u64 = BASE + 9 * PAGE;
const SRC: u64 = BASE + 11 * PAGE - plan::SRC_BACK;
const DST: u64 = BASE + 13 * PAGE - plan::DST_BACK;
const DWORDS: usize = 17;
const TABLES: usize = 6; // PDE3/2/1/0, two small-page tables across the 2 MiB boundary
const USERD: usize = TABLES;
const DATA: usize = USERD + 1;
const MAPPINGS: usize = 14;
const QWORDS: usize = 512;
const WORDS: usize = (DATA + MAPPINGS) * QWORDS;
const PA_BASE: u64 = 0x0400_0000;
const USERD_INDEX: usize = USERD * QWORDS + 0x88 / 8;

fn pa(page: usize) -> u64 {
    PA_BASE + page as u64 * PAGE
}

// Permute backing pages to expose any accidental linear CPU copy across a
// virtual page boundary. The first ten pages are coherent SYS, the rest VRAM.
fn binding(index: usize) -> (usize, Aperture, Access) {
    let backing = DATA + (index * 5) % MAPPINGS;
    let ap = if index < 10 {
        Aperture::Sys
    } else {
        Aperture::Vram
    };
    let access = if index == 9 || index >= 12 {
        Access::ReadWrite
    } else {
        Access::ReadOnly
    };
    (backing, ap, access)
}

struct Image<'a>(&'a mut [u64]);
impl Image<'_> {
    fn read(&self, index: usize) -> Result<u64> {
        self.0.get(index).copied().map(u64::from_le).ok_or(EPROTO)
    }
    fn write(&mut self, index: usize, v: u64) -> Result<()> {
        *self.0.get_mut(index).ok_or(EPROTO)? = v.to_le();
        Ok(())
    }
    fn build(&mut self) -> Result<()> {
        if self.0.len() != WORDS {
            return Err(EPROTO);
        }
        self.0.fill(0);
        for page in 0..MAPPINGS {
            let va = BASE + page as u64 * PAGE;
            let [a, b, c, d, leaf] = mmu::path(va).ok_or(EPROTO)?;
            let pt = if va >> 21 == BASE >> 21 { 4 } else { 5 };
            for (table, idx, next) in [(0, a, 1), (1, b, 2), (2, c, 3), (3, d, pt)] {
                let pos = table * QWORDS + idx;
                let pde = mmu::pde(pa(next), Aperture::Vram).ok_or(EPROTO)?;
                let old = self.read(pos)?;
                if old != 0 && old != pde {
                    return Err(EPROTO);
                }
                self.write(pos, pde)?;
            }
            let (backing, ap, access) = binding(page);
            let entry = mmu::pte(pa(backing), ap, access, false).ok_or(EPROTO)?;
            self.write(pt * QWORDS + leaf, entry)?;
        }
        Ok(())
    }

    // Walk the serialized tree, never a table of CPU pointers. Even a valid
    // PTE cannot grant access to another allocation or to page table storage.
    fn translate(&self, va: u64, device_write: bool) -> Result<usize> {
        let relative = va.checked_sub(BASE).ok_or(EPROTO)?;
        if relative >= MAPPINGS as u64 * PAGE || va & 3 != 0 {
            return Err(EPROTO);
        }
        let [a, b, c, d, leaf] = mmu::path(va).ok_or(EPROTO)?;
        let mut table = 0;
        for (level, idx) in [a, b, c, d].into_iter().enumerate() {
            if level == 3 && self.read(table * QWORDS + idx - 1)? != 0 {
                return Err(EPROTO);
            }
            let (next, ap) = mmu::decode_pde(self.read(table * QWORDS + idx)?).ok_or(EPROTO)?;
            if ap != Aperture::Vram || next < pa(level + 1) || next >= pa(TABLES) {
                return Err(EPROTO);
            }
            table = ((next - PA_BASE) / PAGE) as usize;
            if level < 3 && table != level + 1 {
                return Err(EPROTO);
            }
        }
        let (addr, ap, access, cached) =
            mmu::decode_pte(self.read(table * QWORDS + leaf)?).ok_or(EPROTO)?;
        let (expected, domain, allowed) = binding((relative / PAGE) as usize);
        if addr != pa(expected)
            || ap != domain
            || access != allowed
            || cached
            || (device_write && access == Access::ReadOnly)
        {
            return Err(EPROTO);
        }
        Ok(expected * QWORDS + ((va & 4095) / 8) as usize)
    }

    fn load(&self, va: u64) -> Result<u32> {
        Ok((self.read(self.translate(va, false)?)? >> ((va & 4) * 8)) as u32)
    }
    fn store(&mut self, va: u64, value: u32, device: bool) -> Result<()> {
        let idx = self.translate(va, device)?;
        let shift = (va & 4) * 8;
        let kept = self.read(idx)? & !(0xffff_ffffu64 << shift);
        self.write(idx, kept | (u64::from(value) << shift))
    }
    fn cursors(&self) -> Result<(u32, u32)> {
        let pair = self.read(USERD_INDEX)?;
        let (get, put) = (pair as u32, (pair >> 32) as u32);
        if get >= DEPTH as u32 || put >= DEPTH as u32 {
            return Err(EPROTO);
        }
        Ok((get, put))
    }

    fn stage(&mut self, q: &mut NvRing) -> Result<Ticket> {
        let (get, put) = self.cursors()?;
        if put as usize != (q.ring.last as usize & (DEPTH - 1)) {
            return Err(EPROTO);
        }
        let t = q.prepare(DWORDS as u32 * 4, false)?;
        let gp = u64::from_le(q.words[put as usize & (DEPTH - 1)]);
        let pb = gp & ((1 << 40) - 1);
        for (i, w) in copy_packet(t).into_iter().enumerate() {
            self.store(pb + i as u64 * 4, w, false)?;
        }
        self.write(self.translate(BASE + u64::from(put) * 8, false)?, gp)?;
        // Model CPU publication order only. No assumption that a CPU fence
        // flushes device caches or substitutes for a real hardware doorbell.
        core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
        self.write(USERD_INDEX, u64::from(get) | (u64::from(next(put)) << 32))?;
        Ok(t)
    }

    // Restricted decoder of the one packet emitted below. Compare every
    // method and operand before modifying memory. A corrupt address cannot
    // turn this diagnostic into an arbitrary copy.
    fn replay(&mut self, q: &NvRing, t: Ticket) -> Result<()> {
        let (get, put) = self.cursors()?;
        if get == put || get != t.slot {
            return Err(EPROTO);
        }
        let raw = self.read(self.translate(BASE + u64::from(get) * 8, false)?)?;
        let pb = raw & ((1 << 40) - 1);
        if !(PUSH..SEM).contains(&pb)
            || !pb.is_multiple_of(PAGE)
            || raw >> 40 != (DWORDS as u64) << 2
            || raw != u64::from_le(q.words[get as usize & (DEPTH - 1)])
            || q.ring.live[get as usize & (DEPTH - 1)] != t.fence
        {
            return Err(EPROTO);
        }
        let (src, dst) = ranges(t.slot);
        let expected = [
            0x20018000,
            0xc7b5,
            0x20048100,
            (src >> 32) as u32,
            src as u32,
            (dst >> 32) as u32,
            dst as u32,
            0x20018106,
            LENGTH,
            0x200180c0,
            0x186,
            0x20038090,
            (SEM >> 32) as u32,
            SEM as u32,
            t.fence as u32,
            0x200180c0,
            12,
        ];
        for (i, w) in expected.into_iter().enumerate() {
            if self.load(pb + i as u64 * 4)? != w {
                return Err(EPROTO);
            }
        }
        self.write(USERD_INDEX, u64::from(next(get)) | (u64::from(put) << 32))?;
        // Emulate the virtual-address transfer on CPU with guard words.
        for i in 0..LENGTH / 4 {
            let off = u64::from(i) * 4;
            let word = self.load(src + off)?;
            self.store(dst + off, word, true)?;
        }
        self.store(SEM, t.fence as u32, true)
    }

    fn retire(&self, q: &mut NvRing, t: Ticket) -> Result<()> {
        let (get, put) = self.cursors()?;
        let done = self.load(SEM)?;
        // The consumer can finish an entire wave between polls. Interpret
        // both wrapping counters relative to the oldest outstanding ticket.
        // Only the in-order prefix covered by BOTH counters may be released.
        let oldest = q
            .ring
            .live
            .iter()
            .copied()
            .filter(|&f| f != 0)
            .min()
            .ok_or(EPROTO)?;
        let mask = DEPTH as u32 - 1;
        if t.fence != oldest
            || t.slot != (oldest - 1) as u32 & mask
            || put != q.ring.last as u32 & mask
        {
            return Err(EPROTO);
        }
        let pending = q.ring.last - (oldest - 1);
        let fetched = get.wrapping_sub(t.slot) & mask;
        let completed = done.wrapping_sub((oldest - 1) as u32);
        if pending >= DEPTH as u64 || u64::from(fetched) > pending || completed > fetched {
            return Err(EPROTO);
        }
        if completed == 0 {
            return Err(EIO);
        }
        core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
        q.complete(t)
    }
}

fn next(i: u32) -> u32 {
    (i + 1) & (DEPTH as u32 - 1)
}
// Class C7B5, subchannel 4. Virtual pitch-to-pitch one-line copy, SYS
// flush, then a separate one-word completion release. No physical modes.
fn method(offset: u32, count: u32) -> u32 {
    (1 << 29) | (count << 16) | (4 << 13) | (offset >> 2)
}
fn ranges(slot: u32) -> (u64, u64) {
    let offset = u64::from(slot) * u64::from(plan::STRIDE);
    (SRC + offset, DST + offset)
}
fn copy_packet(t: Ticket) -> [u32; DWORDS] {
    let (src, dst) = ranges(t.slot);
    [
        method(0, 1),
        0xc7b5,
        method(0x400, 4),
        (src >> 32) as u32,
        src as u32,
        (dst >> 32) as u32,
        dst as u32,
        method(0x418, 1),
        LENGTH,
        method(0x300, 1),
        2 | 4 | (1 << 7) | (1 << 8),
        method(0x240, 3),
        (SEM >> 32) as u32,
        SEM as u32,
        t.fence as u32,
        method(0x300, 1),
        4 | 8,
    ]
}

fn preflight(buf: &mut [u64]) -> Result<u32> {
    let mut image = Image(buf);
    image.build()?;
    let mut q = NvRing::new(PUSH, DEPTH as u32)?;
    // Cross both the 32-bit semaphore rollover and the 8-slot ring boundary.
    q.ring.last = plan::START;
    image.write(USERD_INDEX, 6 | (6 << 32))?;
    image.store(SEM, q.ring.last as u32, false)?;
    for wave in 0..WAVES {
        let mut batch = [Ticket { slot: 0, fence: 0 }; BATCH];
        for (position, ticket) in batch.iter_mut().enumerate() {
            let (_, put) = image.cursors()?;
            let (src, dst) = ranges(put);
            for va in [dst - 4, dst + u64::from(LENGTH)] {
                image.store(va, GUARD, false)?;
            }
            for i in 0..LENGTH / 4 {
                image.store(src + u64::from(i) * 4, value(q.ring.last + 1, i), false)?;
            }
            *ticket = image.stage(&mut q)?;
            if (ticket.slot, ticket.fence) != plan::transfer(wave, position) {
                return Err(EPROTO);
            }
        }
        if image.retire(&mut q, batch[0]) != Err(EIO) {
            return Err(EPROTO);
        }
        for t in batch {
            image.replay(&q, t)?;
        }
        for t in batch {
            let (_, dst) = ranges(t.slot);
            image.retire(&mut q, t)?;
            for i in 0..LENGTH / 4 {
                if image.load(dst + u64::from(i) * 4)? != value(t.fence, i) {
                    return Err(EIO);
                }
            }
            for va in [dst - 4, dst + u64::from(LENGTH)] {
                if image.load(va)? != GUARD {
                    return Err(EIO);
                }
            }
        }
    }
    if !q.ring.idle()
        || q.arena.occupied != 0
        || image.cursors()? != (0, 0)
        || image.load(SEM)? != 16
    {
        return Err(EIO);
    }
    Ok(plan::PAYLOAD_BYTES)
}

// The scratch image must not live on the kernel stack. This is ordinary
// zeroed CPU memory and is never registered with DMA or a physical GPU.
#[cfg(not(test))]
#[unsafe(no_mangle)]
pub extern "C" fn gcl_nv_shadow() -> i32 {
    unsafe extern "C" {
        fn vzalloc(bytes: usize) -> *mut u64;
        fn vfree(p: *mut u64);
    }
    // SAFETY: sleepable probe context. Zeroed allocation, naturally aligned,
    // exclusively owned until vfree. No pointer escapes preflight.
    unsafe {
        let p = vzalloc(WORDS * 8);
        if p.is_null() {
            return -12;
        }
        let result = preflight(core::slice::from_raw_parts_mut(p, WORDS));
        vfree(p);
        match result {
            Ok(bytes) => bytes as i32,
            Err(e) => e,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rollover_and_split_tables() {
        assert_eq!(preflight(&mut vec![0; WORDS]), Ok(6912));
        assert!(preflight(&mut vec![0; WORDS - 1]).is_err());
        let mut data = vec![0; WORDS];
        let mut im = Image(&mut data);
        im.build().unwrap();
        assert_eq!(im.translate(SRC + 124, false).unwrap() / 512, binding(10).0);
        assert_eq!(im.translate(SRC + 128, false).unwrap() / 512, binding(11).0);
        assert!(im.translate(SRC, true).is_err());
        assert!(im.translate(USERD as u64 * PAGE, false).is_err());
        assert!(im.translate(BASE + MAPPINGS as u64 * PAGE, false).is_err());
    }
    #[test]
    fn corrupted_tree_fails_closed() {
        let mut data = vec![0; WORDS];
        let mut im = Image(&mut data);
        for (level, idx) in mmu::path(SRC).unwrap().into_iter().enumerate() {
            im.build().unwrap();
            im.write(level * QWORDS + idx, 0).unwrap();
            assert!(im.translate(SRC, false).is_err());
        }
        im.build().unwrap();
        let leaf = 4 * QWORDS + 511;
        im.write(
            leaf,
            mmu::pte(pa(0), Aperture::Vram, Access::ReadOnly, false).unwrap(),
        )
        .unwrap();
        assert!(im.translate(SRC, false).is_err());
    }
    #[test]
    fn failure_before_completion_keeps_lease() {
        for i in 0..DWORDS {
            let mut data = vec![0; WORDS];
            let mut im = Image(&mut data);
            im.build().unwrap();
            let mut q = NvRing::new(PUSH, 8).unwrap();
            let t = im.stage(&mut q).unwrap();
            let va = PUSH + i as u64 * 4;
            im.store(va, im.load(va).unwrap() ^ 1, false).unwrap();
            assert!(im.replay(&q, t).is_err());
            assert_eq!(im.cursors(), Ok((0, 1)));
            assert!(im.retire(&mut q, t).is_err());
            assert_eq!(q.arena.occupied, 1);
        }
    }
    #[test]
    fn delayed_poll_retires_only_the_proven_prefix_across_both_wraps() {
        let mut data = vec![0; WORDS];
        let mut im = Image(&mut data);
        im.build().unwrap();
        let mut q = NvRing::new(PUSH, 8).unwrap();
        q.ring.last = plan::START;
        im.write(USERD_INDEX, 6 | (6 << 32)).unwrap();
        let a = im.stage(&mut q).unwrap();
        let b = im.stage(&mut q).unwrap();
        let c = im.stage(&mut q).unwrap();
        im.replay(&q, a).unwrap();
        im.replay(&q, b).unwrap();
        assert_eq!(im.cursors(), Ok((0, 1)));
        assert_eq!(im.load(SEM), Ok(0));
        assert_eq!(im.retire(&mut q, b), Err(EPROTO));
        for bogus in [u32::MAX - 2, 1, 2] {
            im.store(SEM, bogus, false).unwrap();
            assert_eq!(im.retire(&mut q, a), Err(EPROTO));
            assert_eq!(q.arena.occupied, 7);
        }
        im.store(SEM, u32::MAX, false).unwrap();
        im.retire(&mut q, a).unwrap();
        assert_eq!(im.retire(&mut q, b), Err(EIO));
        assert_eq!(q.arena.occupied, 6);
        im.store(SEM, 0, false).unwrap();
        im.replay(&q, c).unwrap();
        im.retire(&mut q, b).unwrap();
        im.retire(&mut q, c).unwrap();
        assert_eq!(q.arena.occupied, 0);
        assert!(q.ring.idle());
    }
    #[test]
    fn get_is_not_a_completion_and_semaphore_alone_is_insufficient() {
        let mut data = vec![0; WORDS];
        let mut im = Image(&mut data);
        im.build().unwrap();
        let mut q = NvRing::new(PUSH, 8).unwrap();
        let t = im.stage(&mut q).unwrap();
        im.write(USERD_INDEX, 1 | (1 << 32)).unwrap();
        assert!(im.retire(&mut q, t).is_err());
        im.write(USERD_INDEX, 1 << 32).unwrap();
        im.store(SEM, 1, false).unwrap();
        assert!(im.retire(&mut q, t).is_err());
        assert_eq!(q.arena.occupied, 1);
    }
}
