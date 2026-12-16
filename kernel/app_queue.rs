// SPDX-License-Identifier: GPL-2.0-only
//! Per-open FIFO. The logical request timeline protects mappings until the
//! last byte retires. Each packet has its own independent GPFIFO serial.
//! All operations, including bounded worker ticks, hold the session mutex.
use super::{
    Arena, DEPTH, DWORDS, EIO, EPROTO, Mapping, NvRing, PAGE, Range, Result, Slot, Space,
    TABLE_WORDS,
    byte_plan::{Chunk, Plan},
    ce, expected_words,
};
use crate::{
    nv_mmu::{Access, Aperture},
    queue::{ENOSPC, EOVERFLOW},
    vram::Handle,
};
#[path = "app_compute.rs"]
mod compute;
#[path = "compute_ga10x.rs"]
mod gpu;
#[path = "app_recovery.rs"]
mod recovery;
use recovery::{Issued, Recovery, WAITING};
#[path = "app_io.rs"]
mod io;
#[path = "app_memory.rs"]
mod memory;
#[cfg(test)]
#[path = "app_queue_tests.rs"]
mod tests;
use memory::{Memory, PUSH, RING, SEM, Scratch};
const INVALID: i32 = -22;
const STALE: i32 = -116;
const BUSY: i32 = -16;
const MASK: u64 = DEPTH as u64 - 1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Copy,
    Transform,
}
#[derive(Clone, Copy)]
struct Job {
    kind: Kind,
    plan: Plan,
    read: Mapping,
    write: Mapping,
    done: u64,
}
struct App<'a> {
    mem: Memory<'a>,
    jobs: &'a mut [Option<Job>],
    queue: &'a mut NvRing,
    get: u32,
    put: u32,
    issued: u64,
    retired: u64,
    copied: u64,
    recovery: Recovery,
    computed: u64,
    launches: u64,
}

impl<'a> App<'a> {
    #[inline(never)]
    fn new(device: u64, owner: u64, scratch: &'a mut Scratch, data: &'a mut [u8]) -> Result<Self> {
        let (mem, jobs, queue) = Memory::new(device, owner, scratch, data)?;
        Ok(Self {
            mem,
            jobs,
            queue,
            get: 0,
            put: 0,
            issued: 0,
            retired: 0,
            copied: 0,
            recovery: Recovery {
                epoch: 1,
                ..Recovery::default()
            },
            computed: 0,
            launches: 0,
        })
    }
    fn pending(&self) -> u64 {
        self.issued - self.retired
    }

    fn enqueue(&mut self, src: u64, from: u64, dst: u64, to: u64, bytes: u64) -> Result<u64> {
        self.submit(Kind::Copy, [src, from, dst, to, bytes])
    }
    fn submit(&mut self, kind: Kind, [src, from, dst, to, n]: [u64; 5]) -> Result<u64> {
        if self.recovery.error != 0 {
            return Err(self.recovery.error);
        }
        let bytes = match kind {
            Kind::Copy => n,
            Kind::Transform => {
                if n == 0 || (from | to) & 3 != 0 {
                    return Err(INVALID);
                }
                n.checked_mul(4).ok_or(INVALID)?
            }
        };
        if self.pending() >= DEPTH as u64 {
            return Err(ENOSPC);
        }
        let id = self.issued.checked_add(1).ok_or(EOVERFLOW)?;
        let a = self.mem.get(src)?;
        let b = self.mem.get(dst)?;
        let plan = Plan::new(a.addr(from, bytes)?, b.addr(to, bytes)?, bytes)?;
        // Independent logical length, including the final partial page.
        self.mem.span(a.map, plan.src, bytes, Access::ReadOnly)?;
        self.mem.span(b.map, plan.dst, bytes, Access::ReadWrite)?;
        let slot = self
            .jobs
            .get_mut((self.issued & MASK) as usize)
            .ok_or(EPROTO)?;
        if slot.is_some() {
            return Err(EPROTO);
        }
        let [ring, push, sem] = *self.mem.control;
        let [code, qmd] = *self.mem.program;
        // One timeline binds all actual resources; identical source and
        // destination mappings for disjoint spans are marked only once.
        match (kind, a.map == b.map) {
            (Kind::Copy, true) => self.mem.space.mark_batch(&[ring, push, sem, a.map], id)?,
            (Kind::Copy, false) => self
                .mem
                .space
                .mark_batch(&[ring, push, sem, a.map, b.map], id)?,
            (Kind::Transform, true) => self
                .mem
                .space
                .mark_batch(&[ring, push, sem, a.map, code, qmd], id)?,
            (Kind::Transform, false) => self
                .mem
                .space
                .mark_batch(&[ring, push, sem, a.map, b.map, code, qmd], id)?,
        }
        *slot = Some(Job {
            kind,
            plan,
            read: a.map,
            write: b.map,
            done: 0,
        });
        self.issued = id;
        Ok(id)
    }

    // Host access to any referenced allocation is held until the last
    // queued use, even if only a short prefix of the buffer is involved.
    fn host_span(
        &self,
        id: u64,
        offset: u64,
        len: u64,
        access: Access,
    ) -> Result<core::ops::Range<usize>> {
        let buf = self.mem.get(id)?;
        if self
            .jobs
            .iter()
            .flatten()
            .any(|j| j.read == buf.map || j.write == buf.map)
        {
            return Err(BUSY);
        }
        self.mem.span(buf.map, buf.addr(offset, len)?, len, access)
    }
    fn step(&mut self, budget: u64) -> Result<u64> {
        if budget > 64 {
            return Err(INVALID);
        }
        if self.recovery.error != 0 {
            return Err(self.recovery.error);
        }
        if self.recovery.held.is_some() && budget != 0 {
            return Err(WAITING);
        }
        let mut used = 0;
        while used < budget && self.pending() != 0 {
            if let Err(e) = self.advance() {
                if e != WAITING {
                    self.recovery.error = EIO;
                }
                return Err(e);
            }
            used += 1;
        }
        Ok(used)
    }
    fn advance(&mut self) -> Result<()> {
        let index = (self.retired & MASK) as usize;
        let mut job = self.jobs.get(index).copied().flatten().ok_or(EPROTO)?;
        if job.plan.bytes != 0 {
            let part = job.plan.chunk(job.done)?;
            let n = u64::from(part.len);
            match job.kind {
                Kind::Copy => {
                    let total = self.copied.checked_add(n).ok_or(EOVERFLOW)?;
                    self.packet(&job, part)?;
                    self.copied = total;
                }
                Kind::Transform => {
                    let total = self.computed.checked_add(n / 4).ok_or(EOVERFLOW)?;
                    let launches = self.launches.checked_add(1).ok_or(EOVERFLOW)?;
                    self.packet(&job, part)?;
                    self.computed = total;
                    self.launches = launches;
                }
            }
            job.done += u64::from(part.len);
        }
        let slot = self.jobs.get_mut(index).ok_or(EPROTO)?;
        if job.done == job.plan.bytes {
            *slot = None;
            self.retired += 1;
            self.recovery.last_complete = self.retired;
            if self.pending() == 0 {
                self.recovery.countdown = None;
            }
        } else {
            slot.as_mut().ok_or(EPROTO)?.done = job.done;
        }
        Ok(())
    }

    fn packet(&mut self, job: &Job, c: Chunk) -> Result<()> {
        let m = &mut self.mem;
        let q = &mut self.queue;
        let [ring, push, sem] = *m.control;
        if q.mapping != Some(ring)
            || self.get != self.put
            || u64::from(self.put) != q.ring.last & MASK
            || self.recovery.held.is_some()
        {
            return Err(EPROTO);
        }
        let from = m.span(job.read, c.src, u64::from(c.len), Access::ReadOnly)?;
        let to = m.span(job.write, c.dst, u64::from(c.len), Access::ReadWrite)?;
        let entry = m.ctrl(ring, RING + 8 * u64::from(self.put), 8, Access::ReadOnly)?;
        let signal = m.ctrl(sem, SEM, 4, Access::ReadWrite)?;
        let bytes = match job.kind {
            Kind::Copy => DWORDS,
            Kind::Transform => gpu::PUSH_WORDS,
        } as u32
            * 4;
        let t = q.prepare_with(bytes, false, |t, gp| {
            let pb = gp & ((1 << 40) - 1);
            let span = m.ctrl(push, pb, bytes as usize, Access::ReadOnly)?;
            match job.kind {
                Kind::Copy => {
                    let words =
                        ce::byte_packet(c.src, c.dst, SEM, c.len, t.fence as u32).ok_or(EPROTO)?;
                    compute::store(m.commands, span, &words)?;
                }
                Kind::Transform => compute::stage(m, span, c, job.done, t.fence as u32)?,
            }
            let dst: &mut [u8; 8] = m
                .commands
                .get_mut(entry.clone())
                .ok_or(EPROTO)?
                .try_into()
                .map_err(|_| EPROTO)?;
            *dst = gp.to_le_bytes();
            Ok(())
        })?;
        let issue = Issued {
            packet: t,
            epoch: self.recovery.epoch,
            ring,
        };
        self.put = (self.put + 1) & MASK as u32;
        self.recovery.held = Some(issue);
        // A fault leaves a genuine published GP entry, its lease, and an
        // unchanged GET/semaphore. The offline executor makes no writes.
        if let Some(left) = self.recovery.countdown {
            if left == 0 {
                return Err(WAITING);
            }
            self.recovery.countdown = Some(left - 1);
        }
        let i = self.get as usize;
        let pin = q.pins.get(i).and_then(Option::as_ref).ok_or(EPROTO)?;
        let pb = PUSH + u64::from(pin.first) * PAGE;
        let raw = m.commands.get(entry).ok_or(EPROTO)?;
        let gp = crate::gpfifo::encode(pb, bytes, false).ok_or(EPROTO)?;
        if t.slot != self.get
            || raw != gp.to_le_bytes()
            || q.words.get(i) != Some(&gp.to_le())
            || q.arena.occupied & pin.mask != pin.mask
            || q.ring.live.get(i) != Some(&t.fence)
        {
            return Err(EPROTO);
        }
        let span = m.ctrl(push, pb, bytes as usize, Access::ReadOnly)?;
        let words = m.commands.get(span).ok_or(EPROTO)?;
        if m.commands.get(signal.clone())
            != Some((t.fence.wrapping_sub(1) as u32).to_le_bytes().as_slice())
        {
            return Err(EPROTO);
        }
        match job.kind {
            Kind::Copy => {
                let expected = expected_words(c.src, c.dst, SEM, c.len, t.fence as u32);
                compute::check(words, &expected)?;
                copy_part(m.data, from, to)?;
            }
            Kind::Transform => {
                let params = compute::validate(m, words, c, job.done, t.fence as u32)?;
                compute::execute(m.data, from, to, params)?;
            }
        }
        self.get = (self.get + 1) & MASK as u32;
        let done: &mut [u8; 4] = m
            .commands
            .get_mut(signal)
            .ok_or(EPROTO)?
            .try_into()
            .map_err(|_| EPROTO)?;
        *done = (t.fence as u32).to_le_bytes();
        self.finish(issue)
    }
    fn close(&mut self) -> Result<()> {
        // cancel_work_sync already established that no CPU executor is
        // running. Cancel queued requests without counting them as copied.
        self.recovery.error = EIO;
        self.jobs.fill(None);
        self.mem.close(self.issued)
    }
}
fn copy_part(
    data: &mut [u8],
    from: core::ops::Range<usize>,
    to: core::ops::Range<usize>,
) -> Result<()> {
    if from.len() != to.len()
        || from.end > data.len()
        || to.end > data.len()
        || !(from.end <= to.start || to.end <= from.start)
    {
        return Err(EPROTO);
    }
    // SAFETY: the preflight bounds both disjoint spans in one exclusively
    // borrowed backing. Avoid a panicking slice operation in the kernel.
    unsafe {
        let base = data.as_mut_ptr();
        core::ptr::copy_nonoverlapping(base.add(from.start), base.add(to.start), from.len());
    }
    Ok(())
}
