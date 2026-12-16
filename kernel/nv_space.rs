// SPDX-License-Identifier: GPL-2.0-only
//! One serialized, offline address space rooted in VRAM. The caller supplies
//! non-recycled pool identities, trusted coherent SYS ranges (never CPU
//! pointers) and an ordered per-context completion timeline. Pending changes
//! retain all pins and block further publication.
use crate::{
    nv_mmu::{Access, Aperture},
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
    domain: Aperture,
    access: Access,
    fence: u64,
}

#[must_use = "Close the space after all mappings have retired"]
pub(crate) struct Space<'a> {
    owner: u64,
    pool: Handle,
    sys_device: u64, // zero until the first successful SYS admission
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
            sys_device: 0,
            tree,
            bindings,
            serial: 0,
            pending: None,
            stopped: false,
        })
    }

    #[cfg(test)]
    pub(crate) fn test_page(&mut self, id: usize) -> &mut [u64; 512] {
        self.tree.page_mut(id)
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
            .apply(b.start, b.end, b.base, b.domain, b.access, update.remove)?;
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
        self.map_in(arena, buffer, start, Aperture::Vram, access)
    }

    fn check_sys(&self, vram: &Arena<'_>, sys: &Arena<'_>) -> Result<()> {
        vram.resolve(DRIVER, self.pool)?;
        let (gpu, epoch) = vram.identity();
        let (device, sys_epoch) = sys.identity();
        if device == gpu
            || sys_epoch != epoch
            || (self.sys_device != 0 && self.sys_device != device)
        {
            return Err(STALE);
        }
        Ok(())
    }

    /// Bind one trusted SYS pool to this root for its entire lifetime. A
    /// rejected first map cannot choose the pool or retain a pin.
    pub(crate) fn map_sys(
        &mut self,
        vram: &Arena<'_>,
        sys: &mut Arena<'_>,
        buffer: Handle,
        start: u64,
        access: Access,
    ) -> Result<Update> {
        self.idle()?;
        self.check_sys(vram, sys)?;
        let update = self.map_in(sys, buffer, start, Aperture::Sys, access)?;
        self.sys_device = sys.identity().0;
        Ok(update)
    }

    fn map_in(
        &mut self,
        arena: &mut Arena<'_>,
        buffer: Handle,
        start: u64,
        domain: Aperture,
        access: Access,
    ) -> Result<Update> {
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
            domain,
            access,
            fence: 0,
        };
        self.tree.check(start, end, b.base, domain, access, false)?;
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
        self.mark_batch(core::slice::from_ref(&m), fence)
    }

    /// Publish a single command's use of distinct allocations atomically.
    /// Only the caller's serialized reference can change the binding slots.
    pub(crate) fn mark_batch(&mut self, mappings: &[Mapping], fence: u64) -> Result<()> {
        self.idle()?;
        if mappings.is_empty() {
            return Err(INVALID);
        }
        for (i, &m) in mappings.iter().enumerate() {
            if fence <= self.lookup(m)?.fence {
                return Err(STALE);
            }
            if mappings.get(..i).ok_or(BAD)?.contains(&m) {
                return Err(EXISTS);
            }
        }
        for m in mappings {
            if let Some(Some(b)) = self.bindings.get_mut(m.slot) {
                b.fence = fence;
            }
        }
        Ok(())
    }

    /// completed must come from this context's trusted completion source.
    pub(crate) fn unmap(&mut self, m: Mapping, completed: u64) -> Result<Update> {
        self.idle()?;
        let b = self.lookup(m)?;
        if completed < b.fence {
            return Err(BUSY);
        }
        self.tree
            .check(b.start, b.end, b.base, b.domain, b.access, true)?;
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
        arena.resolve(DRIVER, self.pool)?;
        self.complete_in(arena, Aperture::Vram, update, outcome)
    }

    /// Confirm a SYS change against both the owning VRAM root and the
    /// pinned backing. A failed acknowledgement leaves the update pending.
    pub(crate) fn complete_sys(
        &mut self,
        vram: &Arena<'_>,
        sys: &mut Arena<'_>,
        update: Update,
        outcome: Result<()>,
    ) -> Result<()> {
        self.check_sys(vram, sys)?;
        self.complete_in(sys, Aperture::Sys, update, outcome)
    }

    fn complete_in(
        &mut self,
        arena: &mut Arena<'_>,
        domain: Aperture,
        update: Update,
        outcome: Result<()>,
    ) -> Result<()> {
        if self.pending != Some(update) {
            return Err(STALE);
        }
        let b = self.lookup(update.mapping)?;
        if b.domain != domain {
            return Err(STALE);
        }
        let range = arena.resolve(self.owner, b.buffer)?;
        if range.start != b.base || range.end - range.start != b.end - b.start {
            return Err(STALE);
        }
        outcome?;
        if update.remove {
            arena.unpin(self.owner, b.buffer)?;
            *self.bindings.get_mut(update.mapping.slot).ok_or(BAD)? = None;
        }
        self.pending = None;
        Ok(())
    }

    /// Existing callers exclusively consume local VRAM addresses.
    pub(crate) fn translate(&self, m: Mapping, va: u64, requested: Access) -> Result<u64> {
        self.translate_in(m, va, Aperture::Vram, requested)
    }

    /// Check both the serialized walk and the immutable mapping contract.
    /// The caller must explicitly request the aperture it will access.
    pub(crate) fn translate_in(
        &self,
        m: Mapping,
        va: u64,
        domain: Aperture,
        requested: Access,
    ) -> Result<u64> {
        self.idle()?;
        let b = self.lookup(m)?;
        if domain != b.domain {
            return Err(DENIED);
        }
        if va < b.start || va >= b.end {
            return Err(INVALID);
        }
        let (addr, aperture, access) = self.tree.walk(va)?;
        if aperture != b.domain || addr != b.base + (va - b.start) || access != b.access {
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
