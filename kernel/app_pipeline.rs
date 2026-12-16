// SPDX-License-Identifier: GPL-2.0-only
//! Offline GPFIFO publication and ordered retirement. Fill all safe slots
//! before advancing PUT once. GET only advances after executing a packet.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Flight {
    pub issue: Issued,
    serial: u64,
    offset: u64,
}

#[derive(Default)]
pub(super) struct Stats {
    pub peak: u64,
    pub batches: u64,
    pub submitted: u64,
    pub exported: u64,
    pub imported: u64,
    pub dependency_sleeps: u64,
}

fn packet_bytes(kind: Kind) -> u32 {
    let words = match kind {
        Kind::Copy => DWORDS,
        Kind::Transform | Kind::Program(_) => gpu::PUSH_WORDS,
    };
    words as u32 * 4
}

// Jobs are page-planned and bounds checked at submit time. Do not publish
// independent launches across a write hazard, even though replay is serial.
fn conflicts(a: &Plan, b: &Plan) -> bool {
    let overlap = |x: u64, y: u64| x < y + b.bytes && y < x + a.bytes;
    overlap(a.dst, b.src) || overlap(a.src, b.dst) || overlap(a.dst, b.dst)
}

impl App<'_> {
    fn compatible(&self, next: &BufferJob, serial: u64) -> Result<bool> {
        for prior in self.retired..serial {
            let Some(Some(Job::Buffer(b))) = self.jobs.get((prior & MASK) as usize) else {
                return Err(EPROTO);
            };
            if conflicts(&b.plan, &next.plan) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    #[inline(never)]
    fn post(&mut self, offset: u64, part: Chunk, serial: u64, slot: u32) -> Result<()> {
        let Some(Some(Job::Buffer(job))) = self.jobs.get((serial & MASK) as usize) else {
            return Err(EPROTO);
        };
        let m = &mut self.mem;
        let q = &mut self.queue;
        let [ring, push, _] = *m.control;
        if q.mapping != Some(ring)
            || u64::from(slot) != q.ring.last & MASK
            || m.flights.get(slot as usize).ok_or(EPROTO)?.is_some()
        {
            return Err(EPROTO);
        }
        let len = u64::from(part.len);
        m.span(job.read, part.src, len, Access::ReadOnly)?;
        m.span(job.write, part.dst, len, Access::ReadWrite)?;
        let entry = m.ctrl(ring, RING + 8 * u64::from(slot), 8, Access::ReadOnly)?;
        let bytes = packet_bytes(job.kind);
        let packet = q.prepare_with(bytes, false, |t, gp| {
            if t.slot != slot {
                return Err(EPROTO);
            }
            let pb = gp & ((1 << 40) - 1);
            let span = m.ctrl(push, pb, bytes as usize, Access::ReadOnly)?;
            match job.kind {
                Kind::Copy => {
                    let words = ce::byte_packet(part.src, part.dst, SEM, part.len, t.fence as u32)
                        .ok_or(EPROTO)?;
                    compute::store(m.commands, span, &words)?;
                }
                _ => compute::stage(m, span, part, offset, t.fence as u32, job.kind, slot)?,
            }
            let dst: &mut [u8; 8] = m
                .commands
                .get_mut(entry)
                .ok_or(EPROTO)?
                .try_into()
                .map_err(|_| EPROTO)?;
            *dst = gp.to_le_bytes();
            Ok(())
        })?;
        let issue = Issued {
            packet,
            epoch: self.recovery.epoch,
            ring,
        };
        if job.kind != Kind::Copy {
            self.gr
                .begin(m, issue, compute::profile(m, job.kind)?, part, offset)?;
        }
        *m.flights.get_mut(slot as usize).ok_or(EPROTO)? = Some(Flight {
            issue,
            serial,
            offset,
        });
        Ok(())
    }

    // One free entry distinguishes an empty ring from a full one. A copy,
    // transfer or WAIT always forms a boundary. Future jobs stay owned by
    // their FIFO slots until every preceding packet has retired.
    #[inline(never)]
    fn publish(&mut self, head: &BufferJob) -> Result<()> {
        let mut serial = self.retired;
        let mut plan = head.plan;
        let mut offset = head.done;
        let mut count = 0u64;
        let mut put = self.put;
        loop {
            let part = plan.chunk(offset)?;
            self.post(offset, part, serial, put)?;
            put = (put + 1) & MASK as u32;
            count += 1;
            if head.kind == Kind::Copy || count == MASK {
                break;
            }
            offset += u64::from(part.len);
            if offset == plan.bytes {
                serial += 1;
                if serial == self.issued {
                    break;
                }
                let Some(Some(Job::Buffer(b))) = self.jobs.get((serial & MASK) as usize) else {
                    break;
                };
                if b.kind == Kind::Copy || !self.compatible(b, serial)? {
                    break;
                }
                plan = b.plan;
                offset = b.done;
            }
        }
        if put == self.get {
            return Err(EPROTO);
        }
        if head.kind != Kind::Copy {
            self.stats.peak = self.stats.peak.max(count);
            self.stats.batches = self.stats.batches.saturating_add(1);
            self.stats.submitted = self.stats.submitted.saturating_add(count);
        }
        self.put = put;
        Ok(())
    }

    #[inline(never)]
    pub(super) fn packet(&mut self, job: &BufferJob, c: Chunk) -> Result<()> {
        if self.recovery.held.is_some() {
            return Err(EPROTO);
        }
        if self.get == self.put {
            self.publish(job)?;
        }
        let m = &mut self.mem;
        let q = &self.queue;
        let [ring, push, sem] = *m.control;
        let i = self.get as usize;
        let f = m.flights.get(i).copied().flatten().ok_or(EPROTO)?;
        let issue = f.issue;
        let t = issue.packet;
        if f.serial != self.retired
            || f.offset != job.done
            || t.slot != self.get
            || issue.epoch != self.recovery.epoch
            || issue.ring != ring
            || q.mapping != Some(ring)
        {
            return Err(EPROTO);
        }
        self.recovery.held = Some(issue);
        if let Some(left) = self.recovery.countdown {
            if left == 0 {
                return Err(WAITING);
            }
            self.recovery.countdown = Some(left - 1);
        }
        let from = m.span(job.read, c.src, u64::from(c.len), Access::ReadOnly)?;
        let to = m.span(job.write, c.dst, u64::from(c.len), Access::ReadWrite)?;
        let entry = m.ctrl(ring, RING + 8 * u64::from(t.slot), 8, Access::ReadOnly)?;
        let signal = m.ctrl(sem, SEM, 4, Access::ReadWrite)?;
        let bytes = packet_bytes(job.kind);
        let pin = q.pins.get(i).and_then(Option::as_ref).ok_or(EPROTO)?;
        let pb = PUSH + u64::from(pin.first) * PAGE;
        let raw = m.commands.get(entry).ok_or(EPROTO)?;
        let gp = crate::gpfifo::encode(pb, bytes, false).ok_or(EPROTO)?;
        if raw != gp.to_le_bytes()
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
            _ => {
                let params =
                    compute::validate(m, words, c, job.done, t.fence as u32, job.kind, t.slot)?;
                compute::execute(m, from, to, params)?;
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
        if job.kind != Kind::Copy {
            self.gr.finish(m, issue)?;
        }
        self.finish(issue)
    }
}
