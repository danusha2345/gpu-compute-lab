// SPDX-License-Identifier: GPL-2.0-only
//! WAIT owns exactly one imported reference, never a producer fd or its
//! session mutex. Dropping a slot on success/reset/close releases that ref.
use super::*;
use core::{ffi::c_void, ptr::NonNull};

#[cfg(not(test))]
unsafe extern "C" {
    fn gcl_dep_poll(dep: *mut c_void, id: u64) -> i32;
    fn gcl_dep_put(dep: *mut c_void);
}
#[cfg(test)]
#[derive(Default)]
pub(super) struct Mock {
    pub status: core::cell::Cell<i32>,
    pub releases: core::cell::Cell<u32>,
}
pub(super) struct Wait {
    line: NonNull<c_void>,
    id: u64,
}
impl Wait {
    pub fn target(&self) -> (*mut c_void, u64) {
        (self.line.as_ptr(), self.id)
    }
    pub fn ready(&self) -> Result<bool> {
        // SAFETY: Wait retains the producer timeline.
        unsafe { ready(self.line, self.id) }
    }
}
pub(super) unsafe fn ready(line: NonNull<c_void>, id: u64) -> Result<bool> {
    // SAFETY: this slot holds the strong reference taken by C. Tests
    // use a live Mock instead, scoped beyond all consuming jobs.
    #[cfg(not(test))]
    let rc = unsafe { gcl_dep_poll(line.as_ptr(), id) };
    #[cfg(test)]
    let rc = unsafe { line.cast::<Mock>().as_ref().status.get() };
    match (id, rc) {
        (1.., 0) => Ok(false),
        (1.., 1) => Ok(true),
        (_, -125) => Err(-125),
        _ => Err(EPROTO),
    }
}
impl Drop for Wait {
    fn drop(&mut self) {
        // SAFETY: a successful enqueue took ownership; Wait cannot be cloned.
        #[cfg(not(test))]
        unsafe {
            gcl_dep_put(self.line.as_ptr());
        }
        #[cfg(test)]
        unsafe {
            let r = &self.line.cast::<Mock>().as_ref().releases;
            r.set(r.get() + 1);
        }
    }
}
impl App<'_> {
    /// # Safety
    /// C validated the producer file and tuple, and transfers a single
    /// timeline reference iff the command succeeds.
    pub(super) unsafe fn wait_for(&mut self, dep: *mut c_void, id: u64) -> Result<u64> {
        let line = NonNull::new(dep).ok_or(INVALID)?;
        if id == 0 {
            return Err(INVALID);
        }
        if self.pending() >= DEPTH as u64 {
            return Err(ENOSPC);
        }
        let serial = self.issued.checked_add(1).ok_or(EOVERFLOW)?;
        let slot = self
            .jobs
            .get_mut((self.issued & MASK) as usize)
            .ok_or(EPROTO)?;
        if slot.is_some() {
            return Err(EPROTO);
        }
        *slot = Some(Job::Wait(Wait { line, id }));
        self.issued = serial;
        Ok(serial)
    }
}
