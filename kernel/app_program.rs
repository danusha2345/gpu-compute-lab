// SPDX-License-Identifier: GPL-2.0-only
//! Straight-line u32 register programs. The driver owns all addressing,
//! iteration, launch state and bounds. Only data instructions cross the ABI.
use super::*;

#[path = "program_code.rs"]
mod code;
pub(super) use code::{MAX, run, verify};
pub(super) const REGISTERS: u32 = 23;

// Zero is the empty state in vzalloc'd Scratch. No temporary program on the
// kernel stack. A serial is never recycled, even across queue recovery.
pub(super) struct Entry {
    id: u64,
    len: usize,
    bytes: [u8; MAX],
}
pub(super) struct Store<'a> {
    entries: &'a mut [Entry],
    serial: u32,
}
impl<'a> Store<'a> {
    pub fn new(entries: &'a mut [Entry]) -> Self {
        for e in entries.iter_mut() {
            e.clear();
        }
        Self { entries, serial: 0 }
    }
    pub fn load(&mut self, owner: u64, bytes: &[u8]) -> Result<u64> {
        verify(bytes)?;
        let next = self
            .serial
            .checked_add(1)
            .filter(|v| *v <= (1u32 << 31))
            .ok_or(EOVERFLOW)?;
        let e = self.entries.iter_mut().find(|e| e.id == 0).ok_or(ENOSPC)?;
        e.bytes
            .get_mut(..bytes.len())
            .ok_or(INVALID)?
            .copy_from_slice(bytes);
        e.len = bytes.len();
        // Upper half of the per-session handle namespace is for programs.
        e.id = (owner << 32) | u64::from(u32::MAX - next + 1);
        self.serial = next;
        Ok(e.id)
    }
    pub fn get(&self, id: u64) -> Result<&[u8]> {
        let e = self
            .entries
            .iter()
            .find(|e| id != 0 && e.id == id)
            .ok_or(STALE)?;
        e.bytes.get(..e.len).ok_or(EPROTO)
    }
    /// Caller supplies per-job kernel storage, never the DMA image.
    /// Keep the session locked through the copy, then retain only the snapshot.
    #[allow(dead_code)]
    pub fn snapshot(&self, owner: u64, id: u64, out: &mut [u8]) -> Result<usize> {
        if owner == 0 || id >> 32 != owner {
            return Err(STALE);
        }
        let bytes = self.get(id)?;
        verify(bytes)?;
        let len = bytes.len();
        let (code, padding) = out.split_at_mut_checked(len).ok_or(ENOSPC)?;
        code.copy_from_slice(bytes);
        padding.fill(0);
        Ok(len)
    }
    fn unload(&mut self, id: u64) -> Result<()> {
        let e = self
            .entries
            .iter_mut()
            .find(|e| id != 0 && e.id == id)
            .ok_or(STALE)?;
        e.clear();
        Ok(())
    }
}
impl Entry {
    fn clear(&mut self) {
        self.id = 0;
        self.len = 0;
        self.bytes.fill(0);
    }
}

impl App<'_> {
    pub(super) fn unload(&mut self, id: u64) -> Result<()> {
        if self
            .jobs
            .iter()
            .flatten()
            .any(|j| matches!(j, Job::Buffer(b) if b.kind == Kind::Program(id)))
        {
            return Err(BUSY);
        }
        self.mem.programs.unload(id)
    }
}
