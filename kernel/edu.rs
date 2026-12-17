// SPDX-License-Identifier: GPL-2.0-only
//! Single-flight PCI driver for the EDU function on the diskless lab bus.
//! Only DMA addresses supplied by the kernel enter the transfer plan.

#[cfg(not(test))]
#[path = "irq_wake.rs"]
mod wake;

const PUT: u64 = u64::from_le_bytes(*b"GCL4PUT\0");
const ACK: u64 = u64::from_le_bytes(*b"GCL4ACK\0");
const LOCAL: u64 = 0x40000;
const PAGE: u64 = 4096;
const HEADER: usize = 32;

// Only used by the private QEMU fixture. Distinct non-overlapping spans
// in the VGA page, a different local offset, and a 32-byte end guard.
fn peer_span(case: u32) -> Option<(u64, u64, u64, u64)> {
    let bytes = *[1, 17, 257, 1991].get(case as usize)?;
    Some((17, LOCAL + 11, 2065, bytes))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_edu_peer_span(case: u32, out: &mut [u64; 4]) -> i32 {
    let Some((from, local, to, bytes)) = peer_span(case) else {
        return -22;
    };
    *out = [from, local, to, bytes];
    0
}

/// # Safety
/// The lab holds the VGA page, its DMA mapping and both device locks
/// until the two commands complete or the requester is stopped.
#[cfg(not(test))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_edu_peer_submit(
    ctx: *mut core::ffi::c_void,
    page: u64,
    case: u32,
) -> i32 {
    let Some((from, local, to, bytes)) = peer_span(case) else {
        return -22;
    };
    if page == 0 || page & (PAGE - 1) != 0 || page > (1 << 32) - PAGE {
        return -22;
    }
    // Both PCI addresses are offsets within one owned display BAR. No
    // coherent host payload, user address or CPU copy between descriptors.
    let rc = unsafe { gcl_edu_transfer(ctx, page + from, local, bytes, 5) };
    if rc != 0 {
        return rc;
    }
    unsafe { gcl_edu_transfer(ctx, local, page + to, bytes, 7) }
}

fn plan(header: [u64; 4], len: usize, previous: u64) -> Option<[u64; 4]> {
    let [op, id, offset, bytes] = header;
    if op != PUT
        || id <= previous
        || bytes == 0
        || (offset | bytes) & 7 != 0
        || offset.checked_add(bytes)? > PAGE
        || len != HEADER + bytes as usize
    {
        return None;
    }
    Some([ACK, id, offset, bytes])
}

#[cfg(not(test))]
unsafe extern "C" {
    fn gcl_edu_transfer(
        ctx: *mut core::ffi::c_void,
        source: u64,
        destination: u64,
        bytes: u64,
        cmd: u32,
    ) -> i32;
}

/// # Safety
/// The PCI transport holds its device lock and pins the coherent source and
/// destination buffers for every operation, including a pending timeout.
/// The only C caller checks the header, copies the payload into tx and
/// poisons rx before starting. The two DMA addresses are kernel mappings.
#[cfg(not(test))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_edu_run(
    ctx: *mut core::ffi::c_void,
    header: &[u64; 4],
    len: usize,
    previous: u64,
    tx: u64,
    rx: u64,
    out: &mut [u64; 4],
) -> i32 {
    let Some(reply) = plan(*header, len, previous) else {
        return -22;
    };
    let local = LOCAL + reply[2];
    let bytes = reply[3];
    // Start + interrupt on completion. Do not touch the receive buffer or
    // issue a second descriptor if the first interrupt has been lost.
    for (src, dst, cmd) in [(tx, local, 5), (local, rx, 7)] {
        // SAFETY: command and local offsets are generated here. The device
        // cannot reach beyond either validated coherent payload buffer.
        let rc = unsafe { gcl_edu_transfer(ctx, src, dst, bytes, cmd) };
        if rc != 0 {
            return rc;
        }
    }
    *out = reply;
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peer_spans_are_disjoint_guarded_and_bounded() {
        let mut total = 0;
        for i in 0..4 {
            let mut out = [0; 4];
            assert_eq!(gcl_edu_peer_span(i, &mut out), 0);
            let [from, local, to, bytes] = out;
            assert!(from > 0 && bytes > 0 && from + bytes < to && to + bytes + 32 <= PAGE);
            assert!(local >= LOCAL && local + bytes <= LOCAL + PAGE);
            total += bytes;
        }
        assert_eq!(total, 2266);
        for i in [4, u32::MAX] {
            let mut out = [42; 4];
            assert_eq!(gcl_edu_peer_span(i, &mut out), -22);
            assert_eq!(out, [42; 4]);
        }
    }

    #[test]
    fn every_aligned_edu_range_fits_and_replay_is_rejected() {
        for start in (0..=PAGE).step_by(8) {
            for n in (0..=PAGE).step_by(8) {
                let r = [PUT, 9, start, n];
                let ok = n > 0 && start + n <= PAGE;
                let size = HEADER + n as usize;
                assert_eq!(plan(r, size, 8).is_some(), ok);
                assert!(plan(r, size, 9).is_none());
                assert!(plan(r, size + 1, 8).is_none());
            }
        }
        assert_eq!(LOCAL, 0x40000);
        for r in [
            [PUT, 9, !7, 8],
            [PUT, 9, 8, !7],
            [PUT, 9, 1, 8],
            [PUT, 9, 0, 7],
            [ACK, 9, 0, 8],
        ] {
            assert!(plan(r, 40, 0).is_none());
        }
    }
}
