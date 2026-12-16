// SPDX-License-Identifier: GPL-2.0-only
//! Only the owner of the stopped CPU executor can establish quiescence.
//! Hardware will need a separate, positive drain/reset acknowledgement.
use super::*;
use crate::queue::Ticket;

pub(super) const TIMEOUT: i32 = -110;
pub(super) const WAITING: i32 = -11;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Issued {
    pub epoch: u64,
    pub ring: Mapping,
    pub packet: Ticket,
}
#[derive(Default)]
pub(super) struct Recovery {
    pub epoch: u64,
    pub last_complete: u64,
    pub canceled: u64,
    pub timeouts: u64,
    pub error: i32,
    pub countdown: Option<u64>,
    pub held: Option<Issued>,
}
#[inline(never)]
fn clear_prefix(bytes: &mut [u8]) {
    bytes.fill(0);
}

impl App<'_> {
    pub(super) fn arm(&mut self, packets: u64) -> Result<u64> {
        if self.pending() == 0 || self.recovery.countdown.is_some() || self.recovery.held.is_some()
        {
            return Err(BUSY);
        }
        self.recovery.countdown = Some(packets);
        Ok(packets)
    }

    // The worker rechecks the same published entry. A stuck GET must
    // neither busy-loop nor cause re-submission of an unknown command.
    pub(super) fn pump(&mut self, budget: u64) -> i32 {
        if self.recovery.error != 0 {
            return self.recovery.error;
        }
        if self.recovery.held.is_some() {
            return 2;
        }
        match self.step(budget) {
            Err(WAITING) if self.recovery.held.is_some() => 2,
            Err(e) => e,
            Ok(_) if self.blocked => {
                self.stats.dependency_sleeps = self.stats.dependency_sleeps.saturating_add(1);
                3
            }
            Ok(_) => i32::from(self.pending() != 0),
        }
    }
    pub(super) fn expire(&mut self) -> i32 {
        if self.recovery.error != 0 {
            return self.recovery.error;
        }
        if !self
            .recovery
            .held
            .is_some_and(|h| h.epoch == self.recovery.epoch && h.ring == self.mem.control[0])
        {
            return STALE;
        }
        self.recovery.timeouts = self.recovery.timeouts.saturating_add(1);
        self.gr.fault();
        self.recovery.error = TIMEOUT;
        TIMEOUT
    }
    pub(super) fn finish(&mut self, issued: Issued) -> Result<()> {
        if self.recovery.epoch != issued.epoch
            || self.queue.mapping != Some(issued.ring)
            || self.recovery.held != Some(issued)
            || self.recovery.error != 0
        {
            return Err(STALE);
        }
        let t = issued.packet;
        let signal = self
            .mem
            .ctrl(self.mem.control[2], SEM, 4, Access::ReadWrite)?;
        let done = self.mem.commands.get(signal).ok_or(EPROTO)?;
        if self.get != ((t.slot + 1) & MASK as u32) || done != (t.fence as u32).to_le_bytes() {
            return Err(EIO);
        }
        let slot = self.mem.flights.get_mut(t.slot as usize).ok_or(EPROTO)?;
        if slot.as_ref().map(|f| f.issue) != Some(issued) {
            return Err(STALE);
        }
        self.queue.complete(t)?;
        *slot = None;
        self.recovery.held = None;
        Ok(())
    }
    // The caller has synchronized with this fd's worker. No other queue
    // changes generation, loses work or takes part in this reset.
    pub(super) fn reset(&mut self) -> Result<u64> {
        let epoch = self.recovery.epoch.checked_add(1).ok_or(EOVERFLOW)?;
        let count = self.pending();
        let canceled = self.recovery.canceled.checked_add(count).ok_or(EOVERFLOW)?;
        let mut fresh = NvRing::new(PUSH, DEPTH as u32)?;
        fresh.mapping = Some(self.mem.control[0]);
        // A WAIT never touches either arena. Only a partial buffer job
        // can have a dirty prefix. Validate every span before committing.
        let mut dirty = 0..0;
        if count != 0 {
            let job = self
                .jobs
                .get((self.retired & MASK) as usize)
                .and_then(Option::as_ref)
                .ok_or(EPROTO)?;
            if let Job::Exchange(x) = job {
                dirty = x.dirty(&self.mem)?;
            }
            if let Job::Buffer(b) = job {
                if b.done > b.plan.bytes {
                    return Err(EPROTO);
                }
                dirty = self
                    .mem
                    .span(b.write, b.plan.dst, b.done, Access::ReadWrite)?;
            }
        }
        self.gr.reset(&self.mem, epoch)?;
        clear_prefix(self.mem.data.get_mut(dirty).ok_or(EPROTO)?);
        self.mem.commands.fill(0);
        self.mem.flights.fill(None);
        self.jobs.fill_with(|| None);
        self.blocked = false;
        *self.queue = fresh;
        self.get = 0;
        self.put = 0;
        // Retirement includes canceled jobs for unpinning. Receipts still
        // report only the ID of the last truly completed job.
        self.retired = self.issued;
        self.recovery = Recovery {
            epoch,
            canceled,
            last_complete: self.recovery.last_complete,
            timeouts: self.recovery.timeouts,
            ..Recovery::default()
        };
        Ok(count)
    }
}
