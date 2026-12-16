//! Device-independent page leases and bounded submission ring. No allocator,
//! no callbacks from interrupt context. Only one producer owns each queue.
use super::gpfifo;

#[path = "nv_channel.rs"]
pub(crate) mod channel;
#[path = "quotas.rs"]
mod quotas;

const DEPTH: usize = 8;
const PAGE: u64 = 4096;
const EIO: i32 = -5;
const ENOSPC: i32 = -28;
const EPROTO: i32 = -71;
const EOVERFLOW: i32 = -75;

type Result<T> = core::result::Result<T, i32>;

// A lease is moved, never copied. The only path back into the free bitmap
// takes ownership. Backing is provided by the transport, not by this bitmap.
#[derive(Debug)]
struct Lease {
    first: u32,
    mask: u64,
}

struct Pages {
    capacity: u32,
    occupied: u64,
}

impl Pages {
    fn new(capacity: u32) -> Result<Self> {
        if !(1..=64).contains(&capacity) {
            return Err(ENOSPC);
        }
        Ok(Self {
            capacity,
            occupied: 0,
        })
    }

    // Alignment in pages, relative to the aligned start of the pool.
    fn acquire(&mut self, count: u32, align: u32) -> Result<Lease> {
        if count == 0 || count > self.capacity || !align.is_power_of_two() || align > 64 {
            return Err(ENOSPC);
        }
        let low = u64::MAX >> (64 - count);
        let mut first = 0;
        while first <= self.capacity - count {
            let mask = low << first;
            if self.occupied & mask == 0 {
                self.occupied |= mask;
                return Ok(Lease { first, mask });
            }
            first += align;
        }
        Err(ENOSPC)
    }
    fn release(&mut self, lease: Lease) {
        self.occupied &= !lease.mask;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ticket {
    slot: u32,
    fence: u64,
}

struct Ring {
    last: u64,
    live: [u64; DEPTH],
    failed: bool,
}
impl Ring {
    fn new() -> Self {
        Self {
            last: 0,
            live: [0; DEPTH],
            failed: false,
        }
    }
    fn reserve(&mut self) -> Result<Ticket> {
        if self.failed {
            return Err(EIO);
        }
        let slot = (self.last as usize) & (DEPTH - 1);
        if self.live[slot] != 0 {
            return Err(ENOSPC);
        }
        self.last = self.last.checked_add(1).ok_or(EOVERFLOW)?;
        self.live[slot] = self.last;
        Ok(Ticket {
            slot: slot as u32,
            fence: self.last,
        })
    }
    fn retire(&mut self, reply: Ticket) -> Result<()> {
        if self.failed {
            return Err(EIO);
        }
        if let Some(live) = self.live.get_mut(reply.slot as usize)
            && *live != 0
            && *live == reply.fence
        {
            *live = 0;
            return Ok(());
        }
        // Duplicate, stale, or unrecognised completion: fail closed. There is
        // no timeout path that frees an in-flight slot.
        self.failed = true;
        Err(EPROTO)
    }
    fn idle(&self) -> bool {
        !self.failed && self.live == [0; DEPTH]
    }
}

// CPU-side NVIDIA pushbuffer layout. The same lease and fence rules apply,
// but these entries are NEVER sent to the virtio device. A real NV channel
// requires owned GPU mappings, USERD and a work token before publication.
struct NvRing {
    mapping: Option<crate::nv_space::Mapping>,
    ring: Ring,
    arena: Pages,
    base: u64,
    words: [u64; DEPTH],
    pins: [Option<Lease>; DEPTH],
}
impl NvRing {
    fn new(base: u64, pages: u32) -> Result<Self> {
        if !base.is_multiple_of(PAGE)
            || base
                .checked_add(PAGE * u64::from(pages))
                .is_none_or(|end| end > 1 << 40)
        {
            return Err(EOVERFLOW);
        }
        Ok(Self {
            mapping: None,
            ring: Ring::new(),
            arena: Pages::new(pages)?,
            base,
            words: [0; DEPTH],
            pins: [const { None }; DEPTH],
        })
    }
    fn prepare(&mut self, bytes: u32, wait: bool) -> Result<Ticket> {
        self.prepare_with(bytes, wait, |_, _| Ok(()))
    }

    // The single producer has not published PUT yet. Only the most recent
    // reservation can be cancelled. A failed callback must not publish it.
    fn prepare_with(
        &mut self,
        bytes: u32,
        wait: bool,
        stage: impl FnOnce(Ticket, u64) -> Result<()>,
    ) -> Result<Ticket> {
        if self.ring.failed {
            return Err(EIO);
        }
        if bytes == 0 || !bytes.is_multiple_of(4) {
            return Err(EPROTO);
        }
        // Unlike a tagged software queue, an NVIDIA GET/PUT pair must
        // distinguish full from empty using indices alone. Leave one free.
        let next_put = (self.ring.last.wrapping_add(1) as usize) & (DEPTH - 1);
        if self.ring.live[next_put] != 0 {
            return Err(ENOSPC);
        }
        let span = self.arena.acquire(bytes.div_ceil(PAGE as u32), 1)?;
        let address = self.base + PAGE * u64::from(span.first);
        let Some(word) = gpfifo::encode(address, bytes, wait) else {
            self.arena.release(span);
            return Err(EPROTO);
        };
        let t = match self.ring.reserve() {
            Ok(t) => t,
            Err(rc) => {
                self.arena.release(span);
                return Err(rc);
            }
        };
        let i = t.slot as usize & (DEPTH - 1);
        if let Err(code) = stage(t, word) {
            self.ring.live[i] = 0;
            self.ring.last = t.fence - 1;
            self.arena.release(span);
            return Err(code);
        }
        self.words[i] = word.to_le();
        self.pins[i] = Some(span);
        Ok(t)
    }
    fn complete(&mut self, t: Ticket) -> Result<()> {
        let i = t.slot as usize & (DEPTH - 1);
        if self.ring.failed {
            return Err(EIO);
        }
        if self.pins[i]
            .as_ref()
            .is_none_or(|p| self.arena.occupied & p.mask != p.mask)
        {
            self.ring.failed = true;
            return Err(EPROTO);
        }
        self.ring.retire(t)?;
        let span = self.pins[i].take().ok_or(EPROTO)?;
        self.words[i] = 0;
        self.arena.release(span);
        Ok(())
    }
}

// Explicit host-only diagnostic. Verify a known entry and rollover inside
// the built kernel module, without fabricating a hardware completion.
fn verify_layout() -> Result<()> {
    let mut channel = NvRing::new(0x12_3456_7000, 16)?;
    for _ in 0..2 {
        let mut requests = [Ticket { slot: 0, fence: 0 }; DEPTH - 1];
        for item in &mut requests {
            *item = channel.prepare(4096, true)?;
        }
        let first = requests[0].slot as usize & (DEPTH - 1);
        if channel.words[first] != 0x8010_0012_3456_7000 || channel.prepare(4, false) != Err(ENOSPC)
        {
            return Err(EPROTO);
        }
        for t in requests {
            channel.complete(t)?;
        }
    }
    if channel.arena.occupied != 0 || !channel.ring.idle() {
        return Err(EIO);
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
enum Op {
    Create = 1,
    Attach = 2,
    Transfer = 3,
    Detach = 4,
    Release = 5,
    Scanout = 6,
    Flush = 7,
    Disable = 8,
}

#[path = "retained.rs"]
mod retained;

trait Transport {
    fn submit(&mut self, t: Ticket, op: Op, id: u32, page: u32) -> Result<()>;
    fn kick(&mut self) -> Result<()>;
    fn receive(&mut self) -> Result<Ticket>;
}

struct Engine {
    ring: Ring,
    pages: Pages,
    immediate: bool,
    inject_timeout: bool,
}
impl Engine {
    fn new() -> Result<Self> {
        Ok(Self {
            ring: Ring::new(),
            pages: Pages::new(DEPTH as u32)?,
            immediate: false,
            inject_timeout: false,
        })
    }
    fn run(&mut self, transport: &mut impl Transport) -> Result<()> {
        if self.ring.failed {
            return Err(EIO);
        }
        let result = self.waves(transport, 4, 8);
        // Submission may fail AFTER the device acquired a descriptor. All
        // physical pages and slots remain transport-owned until device reset.
        if result.is_err() {
            self.ring.failed = true;
        }
        result
    }
    fn waves(&mut self, transport: &mut impl Transport, width: usize, waves: u32) -> Result<()> {
        if !(1..=DEPTH).contains(&width) || !(1..=8).contains(&waves) {
            return Err(ENOSPC);
        }
        let mut leases = [const { None }; DEPTH];
        for wave in 0..waves {
            for slot in leases.iter_mut().take(width) {
                *slot = Some(self.pages.acquire(1, 1)?);
            }
            // Only advance after *every* fence in this stage. No assumption
            // about completion order, even if the underlying device is FIFO.
            for op in [
                Op::Create,
                Op::Attach,
                Op::Transfer,
                Op::Detach,
                Op::Release,
            ] {
                for (i, lease) in leases.iter().take(width).enumerate() {
                    let id = 1 + wave * width as u32 + i as u32;
                    let ticket = self.ring.reserve()?;
                    let page = lease.as_ref().ok_or(EIO)?.first;
                    transport.submit(ticket, op, id, page)?;
                    if self.immediate {
                        transport.kick()?;
                    }
                }
                if !self.immediate {
                    transport.kick()?;
                }
                // Fault injection after a real submission. Never consume a
                // reply or recycle the pages when simulating a lost completion.
                if self.inject_timeout && op == Op::Transfer {
                    return Err(-110);
                }
                for _ in 0..width {
                    self.ring.retire(transport.receive()?)?;
                }
                if !self.ring.idle() {
                    return Err(EPROTO);
                }
            }
            for lease in leases.iter_mut().take(width) {
                self.pages.release(lease.take().ok_or(EIO)?);
            }
        }
        if self.pages.occupied != 0 {
            return Err(EIO);
        }
        Ok(())
    }
}

#[cfg(not(test))]
mod linux {
    use super::*;
    use core::ffi::c_void;
    unsafe extern "C" {
        fn gcl_vq_submit(
            ctx: *mut c_void,
            slot: u32,
            op: u32,
            id: u32,
            page: u32,
            fence: u64,
        ) -> i32;
        fn gcl_vq_wait(ctx: *mut c_void, slot: *mut u32, fence: *mut u64) -> i32;
        fn gcl_vq_kick(ctx: *mut c_void) -> i32;
        fn gcl_vq_page(ctx: *mut c_void, page: u32) -> *mut u8;
    }
    include!("pair_io.rs");
    include!("trace_io.rs");
    struct Port(*mut c_void);
    impl Transport for Port {
        fn kick(&mut self) -> Result<()> {
            // SAFETY: serialized access under the same ownership as submit.
            let rc = unsafe { gcl_vq_kick(self.0) };
            if rc == 0 { Ok(()) } else { Err(rc) }
        }
        fn submit(&mut self, t: Ticket, op: Op, id: u32, page: u32) -> Result<()> {
            // SAFETY: the probe or locked session owns this context for the entire call.
            let rc = unsafe { gcl_vq_submit(self.0, t.slot, op as u32, id, page, t.fence) };
            if rc == 0 { Ok(()) } else { Err(rc) }
        }
        fn receive(&mut self) -> Result<Ticket> {
            let mut t = Ticket { slot: 0, fence: 0 };
            // SAFETY: pointers are live, disjoint output scalars.
            let rc = unsafe { gcl_vq_wait(self.0, &mut t.slot, &mut t.fence) };
            if rc == 0 { Ok(t) } else { Err(rc) }
        }
    }
    // Isolate the constant-size copy so LLVM emits a direct call to the
    // kernel memcpy symbol instead of hoisting a GOT lookup out of a loop.
    #[inline(never)]
    unsafe fn copy_page(src: *const u8, dst: *mut u8) {
        // SAFETY: caller supplies two disjoint, live pages.
        unsafe { core::ptr::copy_nonoverlapping(src, dst, crate::upload::PAGE_BYTES) }
    }

    /// # Safety
    /// Called on last close under the live device lock, with the file's page.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn gcl_stream_close(
        ctx: *mut c_void,
        fence: u64,
        state: &[u64; 2],
        page: u32,
    ) -> i32 {
        retained::close(&mut Port(ctx), fence, *state, page)
            .err()
            .unwrap_or(0)
    }

    /// # Safety
    /// The caller holds the live device lock. Input is a private kernel copy,
    /// output has room for one receipt, and neither aliases the page pool.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn gcl_user_upload(
        ctx: *mut c_void,
        data: *const u8,
        len: usize,
        previous: &mut u64,
        fence: u64,
        immediate: bool,
        out: *mut u8,
        state: &mut [u64; 2],
        inject_user_timeout: bool,
    ) -> i32 {
        use crate::upload::*;
        const _: () = assert!(PAGE_BYTES == PAGE as usize && MAX_PAGES == DEPTH);
        const _: () = assert!(REPLY_BYTES == size_of::<[u64; 8]>());
        if ctx.is_null() || data.is_null() || out.is_null() || len < REQUEST_BYTES {
            return -22;
        }
        // SAFETY: the length guard covers the entire unaligned header.
        let header = unsafe { data.cast::<[u64; 4]>().read_unaligned() };
        if u64::from_le(header[0]) != UPLOAD {
            return (|| -> Result<()> {
                let plan = retained::Plan::parse(header, len, *previous, fence, *state)?;
                // SAFETY: the stream owns page 0 until the fenced detach
                // and unref complete. All writes are serialized by the lock.
                let page = unsafe { gcl_vq_page(ctx, 0) };
                if page.is_null() {
                    return Err(EIO);
                }
                if plan.upload {
                    // SAFETY: header and exact payload length verified above.
                    unsafe { copy_page(data.add(REQUEST_BYTES), page) };
                }
                plan.execute(&mut Port(ctx), inject_user_timeout)?;
                let digest = if plan.upload {
                    // SAFETY: transfer is complete, no pending device access.
                    hash(START_HASH, unsafe {
                        core::slice::from_raw_parts(page, PAGE_BYTES)
                    })
                } else {
                    0
                };
                // SAFETY: caller provides a separate 64-byte kernel buffer.
                unsafe { out.cast::<[u64; 8]>().write_unaligned(plan.receipt(digest)) };
                *previous = plan.id;
                *state = plan.next;
                Ok(())
            })()
            .err()
            .unwrap_or(0);
        }
        if state[0] != 0 {
            return -16;
        }
        let Some(request) = Upload::parse(header, len, *previous, fence) else {
            return -22;
        };
        (|| -> Result<()> {
            let mut engine = Engine::new()?;
            engine.ring.last = fence;
            engine.immediate = immediate;
            let page = |i: usize| {
                // SAFETY: a page is CPU-owned only outside the wave.
                let ptr = unsafe { gcl_vq_page(ctx, i as u32) };
                if ptr.is_null() { Err(EIO) } else { Ok(ptr) }
            };
            for i in 0..request.pages {
                let dst = page(i)?;
                // SAFETY: parse checked the exact payload size. Fresh leases
                // allocate pages in ascending order, starting at zero.
                unsafe { copy_page(data.add(REQUEST_BYTES + i * PAGE_BYTES), dst) };
            }
            engine.waves(&mut Port(ctx), request.pages, 1)?;
            if engine.ring.last != request.last {
                return Err(EPROTO);
            }
            // Hash guest backing after all detach/unref completions. This is
            // deliberately NOT a readback of host graphics memory.
            let mut checksum = START_HASH;
            for i in 0..request.pages {
                let src = page(i)?;
                // SAFETY: no descriptors outstanding and lock still held.
                checksum = hash(checksum, unsafe {
                    core::slice::from_raw_parts(src, PAGE_BYTES)
                });
            }
            // SAFETY: caller provides an exclusive 64-byte destination.
            unsafe {
                out.cast::<[u64; 8]>()
                    .write_unaligned(request.receipt(checksum, immediate))
            };
            *previous = request.id;
            Ok(())
        })()
        .err()
        .unwrap_or(0)
    }
    /// # Safety
    /// Only from the synchronous probe of the isolated lab GPU. The transport
    /// must reset the device before destroying any pages, even on failure.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn gcl_run_queue(
        ctx: *mut c_void,
        immediate: bool,
        inject_timeout: bool,
    ) -> i32 {
        if ctx.is_null() {
            return EIO;
        }
        verify_layout()
            .and_then(|_| {
                let mut engine = Engine::new()?;
                engine.immediate = immediate;
                engine.inject_timeout = inject_timeout;
                engine.run(&mut Port(ctx))
            })
            .err()
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aligned_runs_reuse_and_fragmentation() {
        let mut p = Pages::new(8).unwrap();
        let a = p.acquire(3, 1).unwrap();
        let b = p.acquire(4, 4).unwrap();
        assert_eq!(b.first, 4);
        assert!(p.acquire(2, 1).is_err());
        p.release(a);
        let c = p.acquire(4, 4).unwrap();
        assert_eq!(c.first, 0);
        p.release(b);
        p.release(c);
        assert_eq!(p.occupied, 0);
        for (n, align) in [(0, 1), (1, 0), (9, 1), (1, 3)] {
            assert!(p.acquire(n, align).is_err())
        }
        assert_eq!(
            Pages::new(64).unwrap().acquire(64, 1).unwrap().mask,
            u64::MAX
        );
    }
    #[test]
    fn nv_slots_and_cross_page_pins() {
        verify_layout().unwrap();
        assert!(NvRing::new(1, 1).is_err());
        assert!(NvRing::new((1 << 40) - PAGE, 2).is_err());
        let mut c = NvRing::new(PAGE, 3).unwrap();
        assert!(c.prepare(3, false).is_err());
        let a = c.prepare(4100, false).unwrap();
        let b = c.prepare(8, false).unwrap();
        assert_eq!(c.words[1], gpfifo::encode(3 * PAGE, 8, false).unwrap());
        assert!(c.prepare(4, true).is_err());
        c.complete(b).unwrap();
        assert_eq!(c.arena.occupied, 3);
        c.complete(a).unwrap();
        assert_eq!(c.arena.occupied, 0);
    }
    #[test]
    fn nv_put_never_catches_oldest_live_entry() {
        let mut c = NvRing::new(PAGE, 16).unwrap();
        let oldest = c.prepare(4, false).unwrap();
        for _ in 1..DEPTH - 1 {
            let newer = c.prepare(4, false).unwrap();
            c.complete(newer).unwrap();
        }
        assert_eq!(c.prepare(4, false), Err(ENOSPC));
        assert_eq!(c.arena.occupied, 1);
        c.complete(oldest).unwrap();
        let last = c.prepare(4, false).unwrap();
        assert_eq!(last.slot, 7);
        assert_eq!(c.prepare(4, false).unwrap().slot, 0);
    }
    #[test]
    fn stale_fence_cannot_recycle_a_live_lease() {
        let mut c = NvRing::new(PAGE, 16).unwrap();
        let old = c.prepare(4, false).unwrap();
        c.complete(old).unwrap();
        for _ in 1..DEPTH {
            let t = c.prepare(4, false).unwrap();
            c.complete(t).unwrap();
        }
        let new = c.prepare(4, false).unwrap();
        assert_eq!(old.slot, new.slot);
        assert_eq!(c.complete(old), Err(EPROTO));
        assert_eq!(c.complete(new), Err(EIO));
        assert_eq!(c.arena.occupied, 1);
    }
    #[test]
    fn no_rollover_or_unsolicited_completion() {
        let mut r = Ring::new();
        r.last = u64::MAX;
        assert_eq!(r.reserve(), Err(EOVERFLOW));
        for t in [Ticket { slot: 0, fence: 0 }, Ticket { slot: 8, fence: 1 }] {
            assert_eq!(Ring::new().retire(t), Err(EPROTO));
        }
    }

    #[derive(Default)]
    struct Mock {
        pending: Vec<Ticket>,
        count: u64,
        kicks: u32,
        fail_kick: u64,
        timeout: u64,
        phases: [u32; 32],
    }
    impl Transport for Mock {
        fn submit(&mut self, t: Ticket, op: Op, id: u32, page: u32) -> Result<()> {
            assert!(self.pending.len() < DEPTH && page < DEPTH as u32);
            assert_eq!(self.count + 1, t.fence);
            let phase = &mut self.phases[(id - 1) as usize];
            *phase += 1;
            assert_eq!(*phase, op as u32);
            self.pending.push(t);
            self.count += 1;
            Ok(())
        }
        fn kick(&mut self) -> Result<()> {
            self.kicks += 1;
            if self.count == self.fail_kick {
                Err(EIO)
            } else {
                Ok(())
            }
        }
        fn receive(&mut self) -> Result<Ticket> {
            let t = self.pending.pop().unwrap(); // reverse order
            if t.fence == self.timeout {
                Err(-110)
            } else {
                Ok(t)
            }
        }
    }
    #[test]
    fn user_widths_continue_probe_fences() {
        for immediate in [false, true] {
            let mut count = 160;
            for width in 0..=DEPTH + 1 {
                let mut e = Engine::new().unwrap();
                e.immediate = immediate;
                e.ring.last = count;
                let mut m = Mock {
                    count,
                    ..Default::default()
                };
                let rc = e.waves(&mut m, width, 1);
                if !(1..=DEPTH).contains(&width) {
                    assert_eq!(rc, Err(ENOSPC));
                    assert_eq!(m.count, count);
                    continue;
                }
                rc.unwrap();
                count += 5 * width as u64;
                assert_eq!((m.count, e.ring.last), (count, count));
                assert_eq!(m.kicks, if immediate { 5 * width as u32 } else { 5 });
                assert!(m.pending.is_empty() && e.ring.idle() && e.pages.occupied == 0);
                assert!(m.phases[..width].iter().all(|x| *x == 5));
            }
        }
    }
    #[test]
    fn reversed_completions_and_many_wraps() {
        let mut e = Engine::new().unwrap();
        let mut m = Mock::default();
        e.run(&mut m).unwrap();
        assert_eq!(m.count, 160);
        assert_eq!(m.kicks, 40);
        assert_eq!(m.phases, [5; 32]);
        assert!(e.ring.idle() && e.pages.occupied == 0);
    }
    #[test]
    fn failed_kick_and_timeout_quarantine_pages_at_every_stage() {
        for i in 1..=160 {
            for kick in [true, false] {
                let mut e = Engine::new().unwrap();
                e.immediate = true;
                let mut m = Mock::default();
                if kick {
                    m.fail_kick = i
                } else {
                    m.timeout = i
                }
                assert_eq!(e.run(&mut m), Err(if kick { EIO } else { -110 }));
                assert_eq!(e.pages.occupied, 15);
                assert_eq!(e.run(&mut m), Err(EIO));
            }
        }
    }

    #[test]
    fn aborted_batch_stays_quarantined_until_reset() {
        for i in (4..=160).step_by(4) {
            let mut e = Engine::new().unwrap();
            let mut m = Mock {
                fail_kick: i,
                ..Default::default()
            };
            assert_eq!(e.run(&mut m), Err(EIO));
            assert_eq!(m.pending.len(), 4);
            assert_eq!(e.pages.occupied, 15);
            assert_eq!(e.run(&mut m), Err(EIO));
        }
        let mut e = Engine::new().unwrap();
        e.inject_timeout = true;
        let mut m = Mock::default();
        assert_eq!(e.run(&mut m), Err(-110));
        assert_eq!((m.count, m.kicks, m.pending.len()), (12, 3, 4));
        assert_eq!(e.pages.occupied, 15);
    }
}
