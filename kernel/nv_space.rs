// SPDX-License-Identifier: GPL-2.0-only
//! One serialized, offline VRAM address space. The caller supplies storage,
//! a non-recycled arena identity, and an ordered per-context completion
//! timeline. Pending changes retain all pins and block further publication.
use crate::{
    nv_mmu::Access,
    vram::{Arena, Handle, PAGE},
};
#[path = "nv_tables.rs"]
mod tables;
use tables::Tables;
#[cfg(test)]
#[path = "nv_space_tests.rs"]
mod tests;
type Result<T> = core::result::Result<T, i32>;
const BAD: i32 = -74;
const INVALID: i32 = -22;
const BUSY: i32 = -16;
const STALE: i32 = -116;
const DENIED: i32 = -13;
const FULL: i32 = -28;
const EXISTS: i32 = -17;
const DRIVER: u64 = u64::MAX;
const _: () = assert!(crate::nv_mmu::PAGE == PAGE);
pub(crate) const TABLE_WORDS: usize = tables::STRIDE;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) struct Mapping {
    root: Handle,
    slot: usize,
    serial: u64,
}
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[must_use]
pub(crate) struct Update {
    pub mapping: Mapping,
    remove: bool,
}
#[derive(Clone, Copy)]
pub(crate) struct Binding {
    buffer: Handle,
    serial: u64,
    start: u64,
    end: u64,
    base: u64,
    access: Access,
    fence: u64,
}

#[must_use = "Close the space after all mappings have retired"]
pub(crate) struct Space<'a> {
    owner: u64,
    pool: Handle,
    tree: Tables<'a>,
    bindings: &'a mut [Option<Binding>],
    serial: u64,
    pending: Option<Update>,
    stopped: bool,
}

impl<'a> Space<'a> {
    /// Reserve a distinct run of table pages. Metadata stays in CPU memory.
    /// Never hand the driver-owned allocation handle to a client.
    pub(crate) fn new(
        arena: &mut Arena<'_>,
        owner: u64,
        image: &'a mut [u64],
        bindings: &'a mut [Option<Binding>],
    ) -> Result<Self> {
        if owner == 0 || owner == DRIVER || bindings.is_empty() {
            return Err(INVALID);
        }
        let bytes = Tables::bytes(image.len())?;
        let pool = arena.alloc(DRIVER, bytes, PAGE)?;
        let base = arena.resolve(DRIVER, pool)?.start;
        let tree = match Tables::new(image, base) {
            Ok(tree) => tree,
            Err(e) => {
                arena.free(DRIVER, pool)?;
                return Err(e);
            }
        };
        bindings.fill(None);
        Ok(Self {
            owner,
            pool,
            tree,
            bindings,
            serial: 0,
            pending: None,
            stopped: false,
        })
    }

    pub(crate) fn used_tables(&self) -> usize {
        self.tree.used()
    }
    fn idle(&self) -> Result<()> {
        if self.stopped {
            return Err(STALE);
        }
        if self.pending.is_some() {
            return Err(BUSY);
        }
        Ok(())
    }
    fn lookup(&self, m: Mapping) -> Result<Binding> {
        if self.stopped || m.root != self.pool {
            return Err(STALE);
        }
        self.bindings
            .get(m.slot)
            .copied()
            .flatten()
            .filter(|b| b.serial == m.serial)
            .ok_or(STALE)
    }
    fn apply(&mut self, b: Binding, update: Update) -> Result<Update> {
        // The preflight checked every possible admission failure. An
        // inconsistent internal tree must not release or reuse anything.
        self.stopped = true;
        self.tree
            .apply(b.start, b.end, b.base, b.access, update.remove)?;
        self.pending = Some(update);
        self.stopped = false;
        Ok(update)
    }

    /// Whole-allocation mappings only. No caller-supplied physical address.
    pub(crate) fn map(
        &mut self,
        arena: &mut Arena<'_>,
        buffer: Handle,
        start: u64,
        access: Access,
    ) -> Result<Update> {
        self.idle()?;
        arena.resolve(DRIVER, self.pool)?;
        let range = arena.resolve(self.owner, buffer)?;
        let end = start.checked_add(range.end - range.start).ok_or(INVALID)?;
        let mut vacant = None;
        for (i, b) in self.bindings.iter().enumerate() {
            if let Some(b) = b {
                if b.buffer == buffer || (start < b.end && b.start < end) {
                    return Err(EXISTS);
                }
            } else if vacant.is_none() {
                vacant = Some(i)
            }
        }
        let slot = vacant.ok_or(FULL)?;
        let serial = self.serial.checked_add(1).ok_or(-75)?;
        let b = Binding {
            buffer,
            serial,
            start,
            end,
            base: range.start,
            access,
            fence: 0,
        };
        self.tree.check(start, end, b.base, access, false)?;
        let target = self.bindings.get_mut(slot).ok_or(BAD)?;
        arena.pin(self.owner, buffer)?;
        *target = Some(b);
        self.serial = serial;
        self.apply(
            b,
            Update {
                mapping: Mapping {
                    root: self.pool,
                    slot,
                    serial,
                },
                remove: false,
            },
        )
    }
    /// Record the last submitted use on the context's monotonic timeline.
    pub(crate) fn mark_used(&mut self, m: Mapping, fence: u64) -> Result<()> {
        self.idle()?;
        let b = self.lookup(m)?;
        if fence <= b.fence {
            return Err(STALE);
        }
        self.bindings
            .get_mut(m.slot)
            .and_then(Option::as_mut)
            .ok_or(BAD)?
            .fence = fence;
        Ok(())
    }

    /// completed must come from this context's trusted completion source.
    pub(crate) fn unmap(&mut self, m: Mapping, completed: u64) -> Result<Update> {
        self.idle()?;
        let b = self.lookup(m)?;
        if completed < b.fence {
            return Err(BUSY);
        }
        self.tree.check(b.start, b.end, b.base, b.access, true)?;
        self.apply(
            b,
            Update {
                mapping: m,
                remove: true,
            },
        )
    }

    /// Only an explicit matching acknowledgement may end a pending change.
    /// A timeout leaves the same token pending for a later confirmed drain.
    /// EDU supplies simulated acknowledgements, no real TLB invalidation.
    pub(crate) fn complete(
        &mut self,
        arena: &mut Arena<'_>,
        update: Update,
        outcome: Result<()>,
    ) -> Result<()> {
        if self.pending != Some(update) {
            return Err(STALE);
        }
        let b = self.lookup(update.mapping)?;
        arena.resolve(DRIVER, self.pool)?;
        outcome?;
        if update.remove {
            arena.unpin(self.owner, b.buffer)?;
            *self.bindings.get_mut(update.mapping.slot).ok_or(BAD)? = None;
        }
        self.pending = None;
        Ok(())
    }

    /// Check both the serialized walk and the immutable mapping contract.
    pub(crate) fn translate(&self, m: Mapping, va: u64, requested: Access) -> Result<u64> {
        self.idle()?;
        let b = self.lookup(m)?;
        if va < b.start || va >= b.end {
            return Err(INVALID);
        }
        let (addr, access) = self.tree.walk(va)?;
        if addr != b.base + (va - b.start) || access != b.access {
            return Err(BAD);
        }
        if !matches!(
            (access, requested),
            (_, Access::ReadOnly) | (Access::ReadWrite, Access::ReadWrite) | (Access::Atomic, _)
        ) {
            return Err(DENIED);
        }
        Ok(addr)
    }

    /// The caller must have drained the context before destroying its root.
    pub(crate) fn close(&mut self, arena: &mut Arena<'_>) -> Result<()> {
        self.idle()?;
        if self.bindings.iter().any(Option::is_some) {
            return Err(BUSY);
        }
        if !self.tree.empty() {
            return Err(BAD);
        }
        arena.free(DRIVER, self.pool)?;
        self.stopped = true;
        Ok(())
    }
}
