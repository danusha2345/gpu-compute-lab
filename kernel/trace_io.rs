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
    if ready == 0 {
        if previous != 0 || token != 0 || len != trace::BYTES || header != trace::hello() {
            return trace::INVALID;
        }
        *out = trace::welcome(identity, fence);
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
        if header[0] == trace::RELEASE {
            if len != trace::BYTES {
                return Err(trace::INVALID);
            }
            if header != trace::release(*out)? || out[12] != fence || token != out[13] {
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
            plan.execute(&mut Port(ctx), false)?;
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
        // SAFETY: the live, locked device has a single owner and no pending transfer.
        let page = unsafe { gcl_vq_page(ctx, 0) };
        if page.is_null() {
            return Err(EIO);
        }
        // Mark dirty before touching the backing, even if submission fails.
        info[9] = 2;
        // SAFETY: source and backing are two independent 4096-byte buffers.
        unsafe { copy_page(bytes.as_ptr(), page) };
        plan.execute(&mut Port(ctx), inject)?;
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
