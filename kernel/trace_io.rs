// SPDX-License-Identifier: GPL-2.0-only
// V5 on the existing retained virtio transport. One stream per open file.
// No logical request is acknowledged before its final device fence.

/// # Safety
/// C holds the file and device locks, has checked len >= BYTES, and owns
/// private disjoint kernel buffers for the entire call. x86-64 guest only.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_trace_io(
    ctx: *mut c_void,
    data: *const u8,
    len: usize,
    info: &mut [u64; 10],
    out: &mut crate::trace::Header,
    inject: bool,
    lease: u32,
) -> i32 {
    use crate::trace;
    let [
        session,
        device,
        queue,
        previous,
        token,
        job,
        generation,
        attempt,
        fence,
        ready,
    ] = *info;
    // SAFETY: data is a private copy with at least one complete header.
    let header = unsafe { data.cast::<trace::Header>().read_unaligned() };
    let identity = [session, device, queue];
    let shared = lease != 0;
    let index = lease.saturating_sub(1);
    if index >= DEPTH as u32 {
        return trace::INVALID;
    }
    if ready == 0 {
        let expected = if shared {
            trace::shared_hello()
        } else {
            trace::hello()
        };
        if previous != 0 || token != 0 || len != trace::BYTES || header != expected {
            return trace::INVALID;
        }
        *out = if shared {
            trace::shared_welcome(identity, fence)
        } else {
            trace::welcome(identity, fence)
        };
        return 0;
    }
    let cursor = trace::Cursor {
        identity,
        previous,
        token,
        job,
        generation,
        attempt,
    };
    (|| -> Result<()> {
        // SAFETY: the live, locked queue has no pending transfer. The lease
        // selects a private backing page for this file until fenced teardown.
        let page = unsafe { gcl_vq_page(ctx, index) };
        if page.is_null() {
            return Err(EIO);
        }
        if shared && token != 0 {
            // Detect corruption between submissions, including another client's
            // accidental write to our backing. Never recycle on mismatch.
            // SAFETY: the pinned page remains readable under the same lock.
            let old = unsafe { core::slice::from_raw_parts(page, trace::PAGE) };
            if trace::digest(old) != out[10] {
                info[9] = 2;
                return Err(EIO);
            }
        }
        if header[0] == trace::RESET {
            if !shared || len != trace::BYTES {
                return Err(trace::INVALID);
            }
            if header != trace::reset(*out)? || out[12] > fence || out[13] != token {
                return Err(trace::STALE);
            }
            let receipt = trace::reset_receipt(header, token, fence)?;
            if token != 0 {
                info[9] = 2;
                retained::cancel(&mut Port(ctx), fence, token, index, inject)?;
            }
            *out = receipt;
            info[9] = 4; // Terminal reset. C wipes backing before freeing its slot.
            return Ok(());
        }
        if header[0] == trace::RELEASE {
            if len != trace::BYTES {
                return Err(trace::INVALID);
            }
            if header != trace::release(*out)?
                || out[12] > fence
                || (!shared && out[12] != fence)
                || token != out[13]
            {
                return Err(trace::STALE);
            }
            let end = trace::end_receipt(header, fence)?;
            let plan = retained::Plan::parse(
                [u64::from_le_bytes(*b"GCL2END\0"), header[1], token, 0],
                crate::upload::REQUEST_BYTES,
                previous,
                fence,
                [token, 0],
            )?;
            info[9] = 2;
            plan.execute_on(&mut Port(ctx), false, index)?;
            *out = end;
            info[9] = 3;
            return Ok(());
        }
        cursor.check(header, len)?;
        // SAFETY: check covered the exact payload size.
        let bytes = unsafe { core::slice::from_raw_parts(data.add(trace::BYTES), trace::PAGE) };
        if trace::digest(bytes) != header[10] {
            return Err(-74);
        }
        let plan = retained::Plan::parse(
            [u64::from_le_bytes(*b"GCL2PUT\0"), header[1], token, 0],
            crate::upload::REQUEST_BYTES + trace::PAGE,
            previous,
            fence,
            [token, 0],
        )?;
        // Mark dirty before touching the backing, even if submission fails.
        info[9] = 2;
        // SAFETY: source and backing are two independent 4096-byte buffers.
        unsafe { copy_page(bytes.as_ptr(), page) };
        plan.execute_on(&mut Port(ctx), inject, index)?;
        // SAFETY: all operations referencing this page have completed.
        if unsafe { core::slice::from_raw_parts(page, trace::PAGE) } != bytes {
            return Err(EIO);
        }
        let receipt = plan.receipt(header[10]);
        *out = trace::acknowledged(header, receipt[3], receipt[4], plan.next[0]);
        Ok(())
    })()
    .err()
    .unwrap_or(0)
}
