// SPDX-License-Identifier: GPL-2.0-only
//! A producer fills a single private snapshot. Readers cannot observe any
//! bytes before its timeline signals success. Publication and retirement are
//! synchronized by the timeline lock; an import never borrows another App.
use super::*;
use core::{ffi::c_void, ptr::NonNull};

#[cfg(not(test))]
unsafe extern "C" {
    fn gcl_exchange_info(
        dep: *mut c_void,
        job: *mut u64,
        len: *mut u64,
        data: *mut *mut u8,
    ) -> *mut c_void;
    fn gcl_exchange_put(dep: *mut c_void);
}

#[cfg(test)]
pub(super) struct Mock {
    pub line: dependency::Mock,
    pub bytes: *mut u8,
    pub length: u64,
    pub job: core::cell::Cell<u64>,
}

pub(super) struct Transfer {
    object: NonNull<c_void>,
    line: NonNull<c_void>,
    data: NonNull<u8>,
    // Zero denotes the single producer. Imported IDs are always nonzero.
    source: u64,
    pub map: Mapping,
    va: u64,
    length: u64,
    pub done: u64,
}

impl Drop for Transfer {
    fn drop(&mut self) {
        // SAFETY: one reference was transferred upon successful submission.
        #[cfg(not(test))]
        unsafe {
            gcl_exchange_put(self.object.as_ptr())
        }
        #[cfg(test)]
        unsafe {
            let releases = &self.object.cast::<Mock>().as_ref().line.releases;
            releases.set(releases.get() + 1);
        }
    }
}

impl Transfer {
    pub fn target(&self) -> Option<(*mut c_void, u64)> {
        (self.source != 0).then_some((self.line.as_ptr(), self.source))
    }
    pub fn dirty(&self, m: &Memory<'_>) -> Result<core::ops::Range<usize>> {
        if self.source == 0 {
            return Ok(0..0);
        }
        if self.done > self.length {
            return Err(EPROTO);
        }
        m.span(self.map, self.va, self.done, Access::ReadWrite)
    }
}

impl App<'_> {
    /// # Safety
    /// C supplies a live exchange object of exactly n bytes. It owns one
    /// fresh reference until success. Only the exporter receives source=0.
    pub(super) unsafe fn exchange(
        &mut self,
        dep: *mut c_void,
        source: u64,
        handle: u64,
        offset: u64,
        n: u64,
    ) -> Result<u64> {
        let object = NonNull::new(dep).ok_or(INVALID)?;
        if n == 0 || n > memory::LIMIT {
            return Err(INVALID);
        }
        if self.pending() >= DEPTH as u64 {
            return Err(ENOSPC);
        }
        let id = self.issued.checked_add(1).ok_or(EOVERFLOW)?;
        let buf = self.mem.get(handle)?;
        let va = buf.addr(offset, n)?;
        self.mem.span(
            buf.map,
            va,
            n,
            if source == 0 {
                Access::ReadOnly
            } else {
                Access::ReadWrite
            },
        )?;
        #[cfg(not(test))]
        let (line, job, length, data) = unsafe {
            let mut job = 0;
            let mut length = 0;
            let mut data = core::ptr::null_mut();
            let line = gcl_exchange_info(dep, &mut job, &mut length, &mut data);
            (line, job, length, data)
        };
        #[cfg(test)]
        let (line, job, length, data) = unsafe {
            let e = object.cast::<Mock>().as_ref();
            (
                core::ptr::from_ref(&e.line).cast_mut().cast(),
                e.job.get(),
                e.length,
                e.bytes,
            )
        };
        if length != n || job != source {
            return Err(INVALID);
        }
        let line = NonNull::new(line).ok_or(EPROTO)?;
        let data = NonNull::new(data).ok_or(EPROTO)?;
        let slot = self
            .jobs
            .get_mut((self.issued & MASK) as usize)
            .ok_or(EPROTO)?;
        if slot.is_some() {
            return Err(EPROTO);
        }
        self.mem.space.mark_batch(&[buf.map], id)?;
        *slot = Some(Job::Exchange(Transfer {
            object,
            line,
            data,
            source,
            map: buf.map,
            va,
            length,
            done: 0,
        }));
        self.issued = id;
        Ok(id)
    }

    #[inline(never)]
    pub(super) fn advance_exchange(&mut self, index: usize) -> Result<()> {
        let Some(Some(Job::Exchange(x))) = self.jobs.get_mut(index) else {
            return Err(EPROTO);
        };
        let importing = x.source != 0;
        // SAFETY: the exchange owns its producer's timeline. Once the first
        // fragment is readable it stays immutable until the last reader drops.
        if importing && x.done == 0 && !unsafe { dependency::ready(x.line, x.source)? } {
            self.blocked = true;
            return Ok(());
        }
        if x.done >= x.length {
            return Err(EPROTO);
        }
        let at = x.va + x.done;
        let n = (x.length - x.done).min(PAGE - at % PAGE);
        let access = if importing {
            Access::ReadWrite
        } else {
            Access::ReadOnly
        };
        let span = self.mem.span(x.map, at, n, access)?;
        let buf = self.mem.data.get_mut(span).ok_or(EPROTO)?;
        // SAFETY: n is bounded by both checked allocations. Snapshot bytes
        // are disjoint from the VM arena. The exporter has exclusive access
        // until its job retires. Consumers hold independent references.
        unsafe {
            let ptr = x.data.as_ptr().add(x.done as usize);
            if importing {
                core::ptr::copy_nonoverlapping(ptr, buf.as_mut_ptr(), buf.len());
                self.stats.imported = self.stats.imported.saturating_add(n);
            } else {
                core::ptr::copy_nonoverlapping(buf.as_ptr(), ptr, buf.len());
                self.stats.exported = self.stats.exported.saturating_add(n);
            }
        }
        x.done += n;
        if x.done == x.length {
            self.retire(index)?;
        }
        Ok(())
    }
}
