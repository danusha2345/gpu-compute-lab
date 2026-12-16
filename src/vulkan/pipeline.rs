//! Bounded asynchronous Vulkan work. Every ticket keeps a private fence,
//! staging and work buffers until the caller consumes or discards its result.
//! A single device queue is used. A slot is independent of submission order.
use super::{BATCH_BYTES, Queue, Result, check_batch, commands::Flight};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

const MAX_DEPTH: usize = 8;
const WAIT: Duration = Duration::from_secs(5);
static NEXT_STREAM: AtomicU64 = AtomicU64::new(1);

/// Opaque proof of which submission owns a slot. Stale and foreign tickets
/// are rejected even after wraparound of the ring cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use = "consume or discard this result before reusing the slot"]
pub struct Ticket {
    stream: u64,
    sequence: u64,
    slot: usize,
}

impl Ticket {
    pub fn sequence(self) -> u64 {
        self.sequence
    }
}

#[derive(Clone, Copy)]
struct Active {
    ticket: Ticket,
    jobs: usize,
}

struct Ledger {
    stream: u64,
    sequence: u64,
    cursor: usize,
    active: [Option<Active>; MAX_DEPTH],
    depth: usize,
    occupied: usize,
}

impl Ledger {
    fn new(depth: usize) -> Result<Self> {
        if !(1..=MAX_DEPTH).contains(&depth) {
            return Err("Vulkan pipeline depth must be 1..=8".into());
        }
        let stream = NEXT_STREAM
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| "Vulkan pipeline identities exhausted")?;
        Ok(Self {
            stream,
            sequence: 0,
            cursor: 0,
            active: [None; MAX_DEPTH],
            depth,
            occupied: 0,
        })
    }

    fn reserve(&mut self, jobs: usize) -> Result<Option<Ticket>> {
        if self.occupied == self.depth {
            return Ok(None);
        }
        let slot = (0..self.depth)
            .map(|i| (i + self.cursor) % self.depth)
            .find(|&i| self.active[i].is_none())
            .ok_or("inconsistent Vulkan slot count")?;
        let sequence = self
            .sequence
            .checked_add(1)
            .ok_or("Vulkan ticket sequence exhausted")?;
        let ticket = Ticket {
            stream: self.stream,
            sequence,
            slot,
        };
        self.active[slot] = Some(Active { ticket, jobs });
        self.cursor = (slot + 1) % self.depth;
        self.sequence = sequence;
        self.occupied += 1;
        Ok(Some(ticket))
    }

    fn check(&self, ticket: Ticket) -> Result<Active> {
        self.active
            .get(ticket.slot)
            .copied()
            .flatten()
            .filter(|a| a.ticket == ticket)
            .ok_or_else(|| "stale or foreign Vulkan ticket".into())
    }

    fn retire(&mut self, ticket: Ticket) -> Result<()> {
        self.check(ticket)?;
        self.active[ticket.slot] = None;
        self.occupied -= 1;
        Ok(())
    }
}

/// Owns the original Queue so even forgetting a Pipeline cannot expose a
/// live command pool to another caller. Slots drop before the device.
pub struct Pipeline {
    flights: Vec<Flight>,
    queue: Option<Queue>,
    ledger: Ledger,
    max_batch: usize,
}

fn check_limits(words: usize, depth: usize, batch: usize) -> Result<()> {
    check_batch(words, batch, 1)?;
    if !(1..=MAX_DEPTH).contains(&depth) || words > BATCH_BYTES / size_of::<u32>() / batch / depth {
        return Err("invalid depth or more than 64 MiB of in-flight payload".into());
    }
    Ok(())
}

impl Queue {
    /// Reserve 1..=8 independent slots. Each accepts up to max_batch jobs
    /// with the current group and table. No device or pipeline recompilation.
    /// The sum of all staging payloads is bounded by 64 MiB. Each slot also
    /// owns two device work buffers of one job each.
    pub fn into_pipeline(self, depth: usize, max_batch: usize) -> Result<Pipeline> {
        check_limits(self.words, depth, max_batch)?;
        if self.failed {
            return Err("cannot pipeline a failed Vulkan queue".into());
        }
        let ledger = Ledger::new(depth)?;
        let e = self.engine.as_ref().ok_or("missing Vulkan engine")?;
        let allocations = 6 + e.buffers.extra.len() + depth * (2 + max_batch);
        if allocations > e.ctx.limits.max_memory_allocation_count as usize {
            return Err("Vulkan pipeline exceeds allocation limit".into());
        }
        let flights = (0..depth)
            .map(|_| Flight::new(&e.ctx, &e.commands, &e.buffers.table, self.words, max_batch))
            .collect::<Result<_>>()?;
        Ok(Pipeline {
            flights,
            queue: Some(self),
            ledger,
            max_batch,
        })
    }
}
impl Pipeline {
    pub fn depth(&self) -> usize {
        self.ledger.depth
    }
    /// Includes signaled submissions with unread results.
    pub fn outstanding(&self) -> usize {
        self.ledger.occupied
    }
    pub fn submissions(&self) -> u64 {
        self.queue.as_ref().unwrap().submissions()
    }

    fn live(&self) -> Result<()> {
        if self.queue.as_ref().unwrap().failed {
            return Err("Vulkan pipeline closed after failure".into());
        }
        Ok(())
    }

    /// Copy the inputs into a free slot and submit without waiting for the
    /// GPU. None is backpressure: no work was submitted and no slot changed.
    pub fn submit(&mut self, jobs: &[Vec<u32>], steps: u32) -> Result<Option<Ticket>> {
        self.live()?;
        let q = self.queue.as_mut().unwrap();
        check_batch(q.words, jobs.len(), steps)?;
        if jobs.len() > self.max_batch || jobs.iter().any(|j| j.len() != q.words) {
            return Err("Vulkan pipeline input shape mismatch".into());
        }
        let Some(ticket) = self.ledger.reserve(jobs.len())? else {
            return Ok(None);
        };
        let index = q.index;
        let f = &mut self.flights[ticket.slot];
        q.with_engine(|e| f.submit(&mut e.commands, e.ctx.queue, index, jobs, steps))?;
        Ok(Some(ticket))
    }

    fn confirm(&mut self, ticket: Ticket, timeout: Option<Duration>) -> Result<bool> {
        self.live()?;
        self.ledger.check(ticket)?;
        let slot = &mut self.flights[ticket.slot];
        self.queue.as_mut().unwrap().with_engine(|_| match timeout {
            None => slot.poll(),
            Some(d) => slot.wait(d.as_nanos().min(u64::MAX as u128) as u64),
        })
    }

    /// Poll the fence. Ready results still occupy their slot.
    pub fn is_ready(&mut self, ticket: Ticket) -> Result<bool> {
        self.confirm(ticket, None)
    }

    fn complete(
        &mut self,
        ticket: Ticket,
        out: &mut [Vec<u32>],
        timeout: Option<Duration>,
    ) -> Result<bool> {
        let active = self.ledger.check(ticket)?;
        let words = self.queue.as_ref().unwrap().words;
        if active.jobs != out.len() || out.iter().any(|j| j.len() != words) {
            return Err("Vulkan pipeline output shape mismatch".into());
        }
        if !self.confirm(ticket, timeout)? {
            return Ok(false);
        }
        let slot = &mut self.flights[ticket.slot];
        self.queue
            .as_mut()
            .unwrap()
            .with_engine(|_| slot.read(out))?;
        self.ledger.retire(ticket)?;
        Ok(true)
    }

    /// A false result leaves both output and ticket untouched.
    pub fn try_complete(&mut self, ticket: Ticket, out: &mut [Vec<u32>]) -> Result<bool> {
        self.complete(ticket, out, None)
    }

    /// On timeout, retain the claim on the slot. The caller can wait again.
    pub fn wait_for(
        &mut self,
        ticket: Ticket,
        out: &mut [Vec<u32>],
        timeout: Duration,
    ) -> Result<bool> {
        self.complete(ticket, out, Some(timeout))
    }

    /// Wait up to five seconds. A timeout does not release the slot.
    pub fn wait(&mut self, ticket: Ticket, out: &mut [Vec<u32>]) -> Result<()> {
        if self.wait_for(ticket, out, WAIT)? {
            Ok(())
        } else {
            Err("Vulkan pipeline wait timed out".into())
        }
    }

    /// Discard all results, waiting at most one shared five-second budget.
    /// Completed slots are retired individually, even if another times out.
    pub fn drain_discard(&mut self) -> Result<()> {
        self.live()?;
        let start = Instant::now();
        for active in self.ledger.active.into_iter().flatten() {
            let t = active.ticket;
            if self.confirm(t, Some(WAIT.saturating_sub(start.elapsed())))? {
                self.flights[t.slot].discard()?;
                self.ledger.retire(t)?;
            }
        }
        if self.outstanding() != 0 {
            return Err("Vulkan pipeline drain timed out".into());
        }
        Ok(())
    }

    /// Changing the shared read-only table is allowed only between waves.
    pub fn set_table(&mut self, table: &[u32; 256]) -> Result<()> {
        if self.outstanding() != 0 {
            return Err("drain Vulkan pipeline before table update".into());
        }
        self.queue.as_mut().unwrap().set_table(table)
    }

    /// Drain and discard unread results, then return the original queue.
    pub fn into_queue(mut self) -> Result<Queue> {
        self.drain_discard()?;
        self.flights.clear();
        Ok(self.queue.take().unwrap())
    }

    // A later recording or submit failure can close the public queue while
    // unrelated fences are still live. Confirm each independently. This
    // never authorizes fresh submissions or makes a failed queue reusable.
    fn settle_before_drop(&mut self) {
        let start = Instant::now();
        for f in &mut self.flights {
            if f.pending() {
                let ns = WAIT.saturating_sub(start.elapsed()).as_nanos() as u64;
                let _ = f.wait(ns);
            }
        }
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        // Respect normal scope exit, but never let a timeout, device loss
        // or panic authorize destruction of memory the GPU could still use.
        if self.flights.iter().any(Flight::pending) {
            let _ = catch_unwind(AssertUnwindSafe(|| self.settle_before_drop()));
            if self.flights.iter().any(Flight::pending) {
                std::mem::forget(self.queue.take());
                std::mem::forget(std::mem::take(&mut self.flights));
            }
        }
    }
}

mod stream;
#[cfg(test)]
mod tests;
