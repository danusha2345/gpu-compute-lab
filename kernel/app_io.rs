// SPDX-License-Identifier: GPL-2.0-only
//! GCL6COPY wire protocol. Per-fd state stays in vmalloc memory. Requests
//! and receipts are bounded copies, and contain no software pointers.
use super::*;
use core::{ffi::c_void, mem::MaybeUninit, ptr};

const MAGIC: u64 = u64::from_le_bytes(*b"GCL6COPY");
const HEADER: usize = 64;
const MAX: usize = HEADER + PAGE as usize;
const BATCH: u64 = 32;

#[repr(C)]
struct Block {
    app: MaybeUninit<App<'static>>,
    scratch: Scratch,
    size: usize,
    device: u64,
}
#[cfg(not(test))]
use super::super::{vfree, vzalloc};
const _: () = assert!(align_of::<Block>() <= 4096);

// One stable allocation for metadata, control pages and the data heap.
fn create(device: u64, session: u64, cap: u64) -> Result<*mut Block> {
    if cap == 0 || cap > memory::LIMIT || !cap.is_multiple_of(PAGE) {
        return Err(INVALID);
    }
    let bytes = size_of::<Block>() + cap as usize;
    // SAFETY: both allocators return zeroed storage aligned for Block.
    // app starts uninitialized. Scratch's fields are integer storage or
    // MaybeUninit slots. Only the header owns borrows of the two distinct
    // backing regions; they end before scrubbing and freeing the allocation.
    unsafe {
        #[cfg(not(test))]
        let raw = vzalloc(bytes);
        #[cfg(test)]
        let raw =
            std::alloc::alloc_zeroed(std::alloc::Layout::from_size_align(bytes, 4096).unwrap());
        if raw.is_null() {
            return Err(-12);
        }
        let p = raw.cast::<Block>();
        (*p).size = bytes;
        (*p).device = device;
        let data = core::slice::from_raw_parts_mut(raw.add(size_of::<Block>()), cap as usize);
        match App::new(device, session, &mut (*p).scratch, data) {
            Ok(app) => {
                (*p).app.write(app);
                Ok(p)
            }
            Err(e) => {
                destroy(p);
                Err(e)
            }
        }
    }
}
unsafe fn destroy(p: *mut Block) {
    // SAFETY: no live borrows, worker or DMA access. Wipe even when
    // teardown could not walk a damaged tree.
    unsafe {
        let n = (*p).size;
        let raw = p.cast::<u8>();
        ptr::write_bytes(raw, 0, n);
        core::hint::black_box(core::slice::from_raw_parts(raw, n));
        #[cfg(not(test))]
        vfree(raw);
        #[cfg(test)]
        std::alloc::dealloc(raw, std::alloc::Layout::from_size_align(n, 4096).unwrap());
    }
}
pub(super) fn transfer(dst: &mut [u8], src: &[u8]) -> Result<()> {
    if dst.len() != src.len() {
        return Err(INVALID);
    }
    dst.copy_from_slice(src);
    Ok(())
}

impl App<'_> {
    // SAFETY: only dispatch passes C references for WAIT and transfers.
    unsafe fn command(
        &mut self,
        op: u64,
        args: [u64; 6],
        payload: &[u8],
        out: &mut [u8],
        dep: *mut c_void,
    ) -> Result<(u64, usize)> {
        if self.recovery.error != 0 && !matches!(op, 9 | 12 | 20) {
            return Err(self.recovery.error);
        }
        if !matches!(op, 4 | 13) && !payload.is_empty() {
            return Err(INVALID);
        }
        let value = match (op, args) {
            (2, [len, 0, 0, 0, 0, 0]) => self.mem.allocate(len)?,
            (3, [h, 0, 0, 0, 0, 0]) => {
                self.mem.release(h, self.retired)?;
                0
            }
            (4, [h, at, n, 0, 0, 0]) if (1..=PAGE).contains(&n) && n == payload.len() as u64 => {
                let span = self.host_span(h, at, n, Access::ReadWrite)?;
                transfer(self.mem.data.get_mut(span).ok_or(EPROTO)?, payload)?;
                n
            }
            (5, [h, at, n, 0, 0, 0]) if (1..=PAGE).contains(&n) => {
                let span = self.host_span(h, at, n, Access::ReadOnly)?;
                transfer(
                    out.get_mut(..n as usize).ok_or(EPROTO)?,
                    self.mem.data.get(span).ok_or(EPROTO)?,
                )?;
                return Ok((n, n as usize));
            }
            (6, [a, from, b, to, n, 0]) => self.enqueue(a, from, b, to, n)?,
            (7, [budget, 0, 0, 0, 0, 0]) => {
                if budget != 0 && self.recovery.countdown.is_some() {
                    return Err(BUSY);
                }
                self.step(budget)?
            }
            (8, [0, 0, 0, 0, 0, 0]) => 0,
            (9, [0, 0, 0, 0, 0, 0]) => self.reset()?,
            (10, [a, from, b, to, words, 0]) => {
                self.submit(Kind::Transform, [a, from, b, to, words])?
            }
            (11, [packets, 0, 0, 0, 0, 0]) => self.arm(packets)?,
            (12, [0, 0, 0, 0, 0, 0]) => {
                let counters = [
                    self.computed,
                    self.launches,
                    self.recovery.canceled,
                    self.recovery.timeouts,
                ];
                for (dst, counter) in out
                    .get_mut(..32)
                    .ok_or(INVALID)?
                    .as_chunks_mut::<8>()
                    .0
                    .iter_mut()
                    .zip(counters)
                {
                    *dst = counter.to_le_bytes();
                }
                return Ok((self.recovery.epoch, 32));
            }
            (13, [n, 0, 0, 0, 0, 0]) if n == payload.len() as u64 => {
                self.mem.programs.load(self.mem.owner, payload)?
            }
            (14, [id, 0, 0, 0, 0, 0]) => {
                self.unload(id)?;
                0
            }
            (15, [id, a, from, b, to, words]) => {
                self.submit(Kind::Program(id), [a, from, b, to, words])?
            }
            (16, [_, producer, epoch, id, 0, 0])
                if producer != 0 && producer != self.mem.owner && epoch != 0 =>
            unsafe { self.wait_for(dep, id)? },
            (17, [h, at, n, 0, 0, 0]) => unsafe { self.exchange(dep, 0, h, at, n)? },
            (18, [_, producer, job, h, at, n])
                if producer != 0 && producer != self.mem.owner && job != 0 =>
            unsafe { self.exchange(dep, job, h, at, n)? },
            // File-scoped REVOKE and ARM have been validated by C.
            (19 | 21, [id, 0, 0, 0, 0, 0]) if id != 0 => id,
            (20, [0, 0, 0, 0, 0, 0]) => {
                let values = [
                    self.stats.batches,
                    self.stats.submitted,
                    self.stats.exported,
                    self.stats.imported,
                    self.stats.dependency_sleeps,
                ];
                for (dst, counter) in out
                    .get_mut(..40)
                    .ok_or(INVALID)?
                    .as_chunks_mut::<8>()
                    .0
                    .iter_mut()
                    .zip(values)
                {
                    *dst = counter.to_le_bytes();
                }
                return Ok((self.stats.peak, 40));
            }
            _ => return Err(INVALID),
        };
        Ok((value, 0))
    }
    fn receipt(&self, op: u64, value: u64) -> [u64; 8] {
        let progress = self
            .jobs
            .get((self.retired & MASK) as usize)
            .and_then(Option::as_ref)
            .map_or(0, Job::progress);
        [
            self.mem.owner,
            op,
            value,
            self.recovery.last_complete,
            self.pending(),
            self.copied,
            self.issued,
            progress,
        ]
    }
}

// SAFETY: state is null or the unique allocation returned to this open.
unsafe fn dispatch(
    state: &mut *mut c_void,
    device: u64,
    session: u64,
    request: &[u8],
    reply: &mut [u8],
    dep: *mut c_void,
) -> Result<i32> {
    let (header, payload) = request.split_at_checked(HEADER).ok_or(INVALID)?;
    let (receipt, out) = reply.split_at_mut_checked(HEADER).ok_or(INVALID)?;
    let mut words = [0u64; 8];
    for (dst, b) in words.iter_mut().zip(header.as_chunks::<8>().0) {
        *dst = u64::from_le_bytes(*b);
    }
    let [magic, op, a, b, c, d, e, f] = words;
    if magic != MAGIC || matches!(op, 16..=18) == dep.is_null() {
        return Err(INVALID);
    }
    let (response, n) = if op == 1 {
        if !state.is_null() {
            return Err(BUSY);
        }
        if b | c | d | e | f != 0 || !payload.is_empty() {
            return Err(INVALID);
        }
        *state = create(device, session, a)?.cast();
        ([session, op, a, 0, 0, 0, 0, 0], 0)
    } else {
        if state.is_null() {
            return Err(INVALID);
        }
        let p = state.cast::<Block>();
        // SAFETY: access only the header, never reborrow the live scratch.
        let app = unsafe {
            if (*p).device != device {
                return Err(STALE);
            }
            (*p).app.assume_init_mut()
        };
        if app.mem.owner != session {
            return Err(STALE);
        }
        let (value, n) = unsafe { app.command(op, [a, b, c, d, e, f], payload, out, dep)? };
        (app.receipt(op, value), n)
    };
    for (dst, w) in receipt.as_chunks_mut::<8>().0.iter_mut().zip(response) {
        *dst = w.to_le_bytes();
    }
    Ok((HEADER + n) as i32)
}

/// # Safety
/// C passes the session's unique state slot, a copied request and a disjoint
/// 4160-byte reply allocation while holding the per-open mutex. WAIT, EXPORT and
/// IMPORT pass a timeline or snapshot reference transferred on success.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_app_request(
    state: *mut *mut c_void,
    device: u64,
    session: u64,
    request: *const u8,
    len: usize,
    reply: *mut u8,
    dep: *mut c_void,
) -> i32 {
    if state.is_null() || request.is_null() || reply.is_null() || !(HEADER..=MAX).contains(&len) {
        return INVALID;
    }
    unsafe {
        dispatch(
            &mut *state,
            device,
            session,
            core::slice::from_raw_parts(request, len),
            core::slice::from_raw_parts_mut(reply, MAX),
            dep,
        )
    }
    .unwrap_or_else(|e| e)
}

/// # Safety
/// The work item holds its open's mutex. Only a successful INIT supplies state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_app_pump(state: *mut c_void) -> i32 {
    if state.is_null() {
        return INVALID;
    }
    let app = unsafe { (*state.cast::<Block>()).app.assume_init_mut() };
    app.pump(BATCH)
}

/// # Safety
/// The delayed worker rechecked a missing completion at its deadline
/// under the same session mutex that serializes reset.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_app_expire(state: *mut c_void) -> i32 {
    if state.is_null() {
        return INVALID;
    }
    unsafe { (*state.cast::<Block>()).app.assume_init_mut().expire() }
}

/// # Safety
/// Last release only, after cancellation and synchronization with the worker.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_app_drop(state: *mut c_void) {
    if state.is_null() {
        return;
    }
    let p = state.cast::<Block>();
    unsafe {
        let _ = (*p).app.assume_init_mut().close();
        (*p).app.assume_init_drop();
        destroy(p);
    }
}

/// # Safety
/// The caller holds the session mutex and supplies three distinct valid
/// output pointers. On fault, still publish the completed prefix.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_app_progress(
    state: *mut c_void,
    issued: *mut u64,
    completed: *mut u64,
    epoch: *mut u64,
) -> i32 {
    if state.is_null() || issued.is_null() || completed.is_null() || epoch.is_null() {
        return INVALID;
    }
    unsafe {
        let app = (*state.cast::<Block>()).app.assume_init_ref();
        *issued = app.issued;
        *completed = app.recovery.last_complete;
        *epoch = app.recovery.epoch;
        app.recovery.error
    }
}

/// # Safety
/// Called by the waiting worker with the session mutex held. The borrowed
/// timeline remains live until this WAIT or IMPORT leaves the FIFO.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_app_blocked(state: *mut c_void, id: *mut u64) -> *mut c_void {
    if state.is_null() || id.is_null() {
        return ptr::null_mut();
    }
    let app = unsafe { (*state.cast::<Block>()).app.assume_init_ref() };
    if !app.blocked || app.recovery.error != 0 {
        return ptr::null_mut();
    }
    let target = match app
        .jobs
        .get((app.retired & MASK) as usize)
        .and_then(Option::as_ref)
    {
        Some(Job::Wait(w)) => Some(w.target()),
        Some(Job::Exchange(x)) => x.target(),
        _ => None,
    };
    if let Some((line, job)) = target {
        unsafe {
            *id = job;
        }
        return line;
    }
    ptr::null_mut()
}
