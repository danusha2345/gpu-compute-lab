// SPDX-License-Identifier: GPL-2.0-only
//! One directed grant and at most one in-flight transfer between two slots.
//! The caller serializes one authoritative Pair, supplies non-reused session
//! IDs for the two open files, and retains backing until drain/close finishes.
//! Copy permits moving state across a Rust wrapper, never replaying snapshots.
//! This module tracks rights and acknowledgements, not physical DMA.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Endpoint {
    A,
    B,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Invalid,
    Owner,
    Busy,
    Bounds,
    Direction,
    Revoked,
    Stale,
    Overflow,
}

type Result<T> = core::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Resource {
    owner: u64,
    generation: u64,
    bytes: usize,
    local: u32,
    side: Endpoint,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Grant {
    owner: u64,
    serial: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ticket {
    grant: Grant,
    a: (u64, u64),
    b: (u64, u64),
}

#[derive(Clone, Copy, Default)]
struct Slot {
    resource: Option<Resource>,
    generation: u64,
    issued: u64,
    retired: u64,
}

#[derive(Clone, Copy)]
struct Access {
    grant: Grant,
    src: Resource,
    dst: Resource,
    start: usize,
    end: usize,
    revoked: bool,
    closing: bool,
}

#[derive(Clone, Copy, Default)]
pub struct Pair {
    a: Slot,
    b: Slot,
    serial: u64,
    access: Option<Access>,
    pending: Option<Ticket>,
}

const _: () = assert!(size_of::<Pair>() <= 512 && align_of::<Pair>() <= 8);

fn next(n: u64) -> Result<u64> {
    n.checked_add(1).ok_or(Error::Overflow)
}

fn end(offset: usize, len: usize, limit: usize) -> Result<usize> {
    offset
        .checked_add(len)
        .filter(|&n| len != 0 && n <= limit)
        .ok_or(Error::Bounds)
}

impl Pair {
    pub fn new() -> Self {
        Self::default()
    }

    fn slot(&mut self, side: Endpoint) -> &mut Slot {
        match side {
            Endpoint::A => &mut self.a,
            Endpoint::B => &mut self.b,
        }
    }

    /// Commit a successfully prepared local allocation. If preparing the
    /// other endpoint fails, free the first one or close the session.
    pub fn allocate(
        &mut self,
        owner: u64,
        side: Endpoint,
        local: u32,
        bytes: usize,
    ) -> Result<Resource> {
        if owner == 0 || local == 0 || bytes == 0 || bytes > isize::MAX as usize {
            return Err(Error::Invalid);
        }
        if self.access.is_some() || self.slot(side).resource.is_some() {
            return Err(Error::Busy);
        }
        let slot = self.slot(side);
        let generation = next(slot.generation)?;
        let resource = Resource {
            owner,
            generation,
            bytes,
            local,
            side,
        };
        slot.generation = generation;
        slot.resource = Some(resource);
        Ok(resource)
    }

    fn owned(&mut self, owner: u64, resource: Resource) -> Result<()> {
        if owner != resource.owner {
            return Err(Error::Owner);
        }
        if self.slot(resource.side).resource != Some(resource) {
            return Err(Error::Stale);
        }
        Ok(())
    }

    pub fn free(&mut self, owner: u64, resource: Resource) -> Result<()> {
        self.owned(owner, resource)?;
        if self.access.is_some() {
            return Err(Error::Busy);
        }
        self.slot(resource.side).resource = None;
        Ok(())
    }

    /// Same byte interval on both endpoints. Reversing it needs a new grant.
    pub fn grant(
        &mut self,
        owner: u64,
        src: Resource,
        dst: Resource,
        offset: usize,
        len: usize,
    ) -> Result<Grant> {
        self.owned(owner, src)?;
        self.owned(owner, dst)?;
        if src.side == dst.side {
            return Err(Error::Direction);
        }
        if self.access.is_some() {
            return Err(Error::Busy);
        }
        let end = end(offset, len, src.bytes.min(dst.bytes))?;
        self.serial = next(self.serial)?;
        let grant = Grant {
            owner,
            serial: self.serial,
        };
        self.access = Some(Access {
            grant,
            src,
            dst,
            start: offset,
            end,
            revoked: false,
            closing: false,
        });
        Ok(grant)
    }

    fn access(&mut self, owner: u64, grant: Grant) -> Result<&mut Access> {
        if owner != grant.owner {
            return Err(Error::Owner);
        }
        self.access
            .as_mut()
            .filter(|a| a.grant == grant)
            .ok_or(Error::Stale)
    }

    pub fn submit(
        &mut self,
        owner: u64,
        grant: Grant,
        src: Resource,
        dst: Resource,
        offset: usize,
        len: usize,
    ) -> Result<Ticket> {
        let access = self.access(owner, grant)?;
        if access.revoked {
            return Err(Error::Revoked);
        }
        if access.src != src || access.dst != dst {
            return Err(Error::Direction);
        }
        if offset < access.start {
            return Err(Error::Bounds);
        }
        end(offset, len, access.end)?;
        if self.pending.is_some() {
            return Err(Error::Busy);
        }
        // Reserve both fences transactionally. No partial issue on overflow.
        let ticket = Ticket {
            grant,
            a: (self.a.generation, next(self.a.issued)?),
            b: (self.b.generation, next(self.b.issued)?),
        };
        self.a.issued = ticket.a.1;
        self.b.issued = ticket.b.1;
        self.pending = Some(ticket);
        Ok(ticket)
    }

    // A reset retires only that endpoint. Access retains both identities and
    // blocks replacement even when the reset device no longer has a live ID.
    fn settle(&mut self) -> bool {
        if self.a.issued != self.a.retired || self.b.issued != self.b.retired {
            return false;
        }
        self.pending = None;
        if self.access.is_some_and(|a| a.closing) {
            self.access = None;
            self.a.resource = None;
            self.b.resource = None;
        }
        true
    }

    /// True means both endpoints have stopped using this transfer. It does
    /// not imply successful data delivery if a reset was involved.
    pub fn complete(&mut self, owner: u64, ticket: Ticket, side: Endpoint) -> Result<bool> {
        self.access(owner, ticket.grant)?;
        if self.pending != Some(ticket) {
            return Err(Error::Stale);
        }
        let ack = match side {
            Endpoint::A => ticket.a,
            Endpoint::B => ticket.b,
        };
        let slot = self.slot(side);
        if ack != (slot.generation, slot.issued) || slot.retired == slot.issued {
            return Err(Error::Stale);
        }
        slot.retired = slot.issued;
        Ok(self.settle())
    }

    pub fn revoke(&mut self, owner: u64, grant: Grant) -> Result<()> {
        self.access(owner, grant)?.revoked = true;
        Ok(())
    }

    /// Nonblocking. Successfully draining unpins both slots, keeping live
    /// resources allocated for another grant or explicit free.
    pub fn drain(&mut self, owner: u64, grant: Grant) -> Result<()> {
        if !self.access(owner, grant)?.revoked || self.pending.is_some() {
            return Err(Error::Busy);
        }
        self.access = None;
        Ok(())
    }

    /// Caller has confirmed this endpoint can no longer access the backing.
    /// A timeout or lost descriptor by itself is insufficient.
    pub fn reset(&mut self, side: Endpoint) -> Result<()> {
        let slot = self.slot(side);
        let generation = next(slot.generation)?;
        *slot = Slot {
            generation,
            ..Slot::default()
        };
        if let Some(a) = &mut self.access {
            a.revoked = true;
        }
        self.settle();
        Ok(())
    }

    /// Implicit revoke and deferred cleanup. A trusted completion path may
    /// still report the original session's acknowledgements after close.
    pub fn close(&mut self, owner: u64) {
        if let Some(a) = &mut self.access {
            if a.grant.owner == owner {
                a.revoked = true;
                a.closing = true;
                self.settle();
            }
        } else {
            for slot in [&mut self.a, &mut self.b] {
                if slot.resource.is_some_and(|r| r.owner == owner) {
                    slot.resource = None;
                }
            }
        }
    }

    /// No allocations, permission or outstanding transfer on either side.
    pub fn idle(&self) -> bool {
        self.access.is_none()
            && self.pending.is_none()
            && self.a.resource.is_none()
            && self.b.resource.is_none()
    }
}

// PCI paths start at the function and end at its highest PCI ancestor.
// The host bridge is implicit. Each entry is domain:bus:devfn packed in u32.
// Count links up both branches, excluding their shared suffix. Equal distances
// alone do not distinguish a switch from a path passing through the host.
const SHARED: u32 = 1 << 16;

fn path_distance(a: &[u32], b: &[u32]) -> u32 {
    if a.is_empty() || b.is_empty() || a.len() > 256 || b.len() > 256 || a[0] == b[0] {
        return 0;
    }
    let shared = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    if shared == a.len().min(b.len()) {
        return 0; // A display endpoint cannot be its peer's bridge.
    }
    let distance = (a.len() + b.len() - 2 * shared) as u32;
    distance | if shared != 0 { SHARED } else { 0 }
}

/// # Safety
/// Both paths must point to initialized u32 arrays of the supplied lengths
/// held by the PCI bridge for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_peer_path(a: *const u32, n: u32, b: *const u32, m: u32) -> u32 {
    if a.is_null() || b.is_null() || !(1..=256).contains(&n) || !(1..=256).contains(&m) {
        return 0;
    }
    unsafe {
        path_distance(
            core::slice::from_raw_parts(a, n as usize),
            core::slice::from_raw_parts(b, m as usize),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Endpoint::*, Error::*, *};

    #[test]
    fn peer_paths_count_links_in_both_directions() {
        for (a, b, expected) in [
            (&[0x100, 9][..], &[0x2100, 0x2009][..], 4),
            (&[0x100, 9], &[0x10100, 0x10009], 4),
            (&[2], &[3], 2),
            (&[2, 9], &[3, 9], SHARED | 2),
            (&[1, 2, 3, 4], &[5, 6, 3, 4], SHARED | 4),
            (&[1, 2, 3, 4], &[5, 4], SHARED | 4),
        ] {
            assert_eq!(path_distance(a, b), expected);
            assert_eq!(path_distance(b, a), expected);
            assert_eq!(
                unsafe { gcl_peer_path(a.as_ptr(), a.len() as u32, b.as_ptr(), b.len() as u32) },
                expected
            );
        }
    }

    #[test]
    fn peer_path_rejects_self_missing_and_non_leaf() {
        assert_eq!(path_distance(&[], &[1]), 0);
        assert_eq!(path_distance(&[0, 1], &[0, 1]), 0);
        assert_eq!(path_distance(&[1, 2], &[2]), 0);
        assert_eq!(path_distance(&[7; 257], &[8]), 0);
        let p = &[1u32];
        assert_eq!(
            unsafe { gcl_peer_path(core::ptr::null(), 1, p.as_ptr(), 1) },
            0
        );
    }

    fn fixture() -> (Pair, Resource, Resource, Grant) {
        let mut p = Pair::new();
        let a = p.allocate(1, A, 33, 4096).unwrap();
        let b = p.allocate(1, B, 33, 3072).unwrap();
        assert_ne!(a, b);
        let g = p.grant(1, a, b, 64, 1024).unwrap();
        (p, a, b, g)
    }

    #[test]
    fn owners_local_ids_and_partial_allocation() {
        let mut p = Pair::new();
        assert!(p.idle());
        assert_eq!(p.allocate(0, A, 33, 4096), Err(Invalid));
        let a = p.allocate(1, A, 33, 4096).unwrap();
        assert_eq!(p.allocate(1, B, 33, 0), Err(Invalid));
        p.close(1);
        assert!(p.idle());
        let a2 = p.allocate(1, A, 33, 4096).unwrap();
        let b = p.allocate(2, B, 33, 4096).unwrap();
        assert_eq!(p.free(1, a), Err(Stale));
        assert_eq!(p.free(2, a2), Err(Owner));
        assert_eq!(p.grant(1, a2, b, 0, 1), Err(Owner));
        p.close(2);
        assert!(!p.idle());
        let b = p.allocate(1, B, 33, 63).unwrap();
        assert_eq!(p.grant(1, a2, a2, 0, 1), Err(Direction));
        assert_eq!(p.grant(1, a2, b, 0, 64), Err(Bounds));
        assert_eq!(p.grant(1, b, a2, usize::MAX, 2), Err(Bounds));
        p.close(1);
        assert!(p.idle());
    }

    #[test]
    fn byte_window_direction_and_two_acknowledgements_per_request() {
        let (mut p, a, b, g) = fixture();
        assert_eq!(p.drain(1, g), Err(Busy));
        assert_eq!(p.submit(1, g, b, a, 64, 1), Err(Direction));
        assert_eq!(p.submit(2, g, a, b, 64, 1), Err(Owner));
        for (offset, len) in [(63, 1), (64, 0), (1087, 2), (64, usize::MAX)] {
            assert_eq!(p.submit(1, g, a, b, offset, len), Err(Bounds));
        }
        let first = p.submit(1, g, a, b, 64, 1024).unwrap();
        assert_eq!(p.complete(2, first, A), Err(Owner));
        assert_eq!(p.complete(1, first, A), Ok(false));
        assert_eq!(p.complete(1, first, A), Err(Stale));
        assert_eq!(p.submit(1, g, a, b, 64, 1), Err(Busy));
        assert_eq!(p.complete(1, first, B), Ok(true));
        let second = p.submit(1, g, a, b, 1087, 1).unwrap();
        assert_eq!(p.complete(1, first, B), Err(Stale));
        assert_eq!(p.complete(1, second, B), Ok(false));
        assert_eq!(p.revoke(2, g), Err(Owner));
        p.revoke(1, g).unwrap();
        assert_eq!(p.submit(1, g, a, b, 64, 1), Err(Revoked));
        assert_eq!(p.drain(1, g), Err(Busy));
        assert_eq!(p.free(1, b), Err(Busy));
        assert_eq!(p.complete(1, second, A), Ok(true));
        assert_eq!(p.drain(2, g), Err(Owner));
        p.drain(1, g).unwrap();
        let reverse = p.grant(1, b, a, 0, 3072).unwrap();
        assert_eq!(p.submit(1, g, a, b, 64, 1), Err(Stale));
        let t = p.submit(1, reverse, b, a, 0, 3072).unwrap();
        assert_eq!(p.complete(1, t, A), Ok(false));
        assert_eq!(p.complete(1, t, B), Ok(true));
        p.revoke(1, reverse).unwrap();
        p.drain(1, reverse).unwrap();
        p.free(1, b).unwrap();
        p.free(1, a).unwrap();
        assert!(p.idle());
    }

    #[test]
    fn reset_invalidates_one_side_but_waits_for_the_other() {
        let (mut p, a, b, g) = fixture();
        let t = p.submit(1, g, a, b, 64, 1).unwrap();
        p.reset(B).unwrap();
        assert_eq!(p.complete(1, t, B), Err(Stale));
        assert_eq!(p.drain(1, g), Err(Busy));
        assert_eq!(p.allocate(1, B, 33, 3072), Err(Busy));
        assert_eq!(p.complete(1, t, A), Ok(true));
        p.drain(1, g).unwrap();
        let b2 = p.allocate(1, B, 33, 3072).unwrap();
        assert_eq!(p.grant(1, a, b, 0, 1), Err(Stale));
        let g2 = p.grant(1, a, b2, 0, 1).unwrap();
        let t2 = p.submit(1, g2, a, b2, 0, 1).unwrap();
        assert_eq!(t.b.1, t2.b.1);
        assert_ne!(t.b.0, t2.b.0);
        assert_eq!(p.complete(1, t, B), Err(Stale));
        assert_eq!(p.complete(1, t2, B), Ok(false));
        assert_eq!(p.complete(1, t2, A), Ok(true));
        p.close(1);
        assert!(p.idle());
    }

    #[test]
    fn close_defers_cleanup_until_completion_or_confirmed_reset() {
        for reset in [true, false] {
            let (mut p, a, b, g) = fixture();
            p.close(2);
            let t = p.submit(1, g, a, b, 64, 1).unwrap();
            p.close(1);
            p.close(1);
            assert_eq!(p.submit(1, g, a, b, 64, 1), Err(Revoked));
            p.reset(A).unwrap();
            assert!(!p.idle());
            assert_eq!(p.free(1, b), Err(Busy));
            if reset {
                p.reset(B).unwrap();
            } else {
                assert_eq!(p.complete(1, t, B), Ok(true));
            }
            assert!(p.idle());
            assert_eq!(p.complete(1, t, B), Err(Stale));
        }
    }

    #[test]
    fn exhausted_fence_never_partially_reserves_the_other_queue() {
        let (mut p, a, b, g) = fixture();
        p.b.issued = u64::MAX;
        p.b.retired = u64::MAX;
        assert_eq!(p.submit(1, g, a, b, 64, 1), Err(Overflow));
        assert_eq!(p.a.issued, 0);
        p.close(1);
        assert!(p.idle());
    }
}
