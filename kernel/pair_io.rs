// SPDX-License-Identifier: GPL-2.0-only
// Included in queue::linux. Paired guest pages only. There is no PCI DMA
// between the GPUs. The host kernel never accepts a user-provided address.
use crate::peer::{Endpoint, Error as PairError, Grant, Pair, Resource};

struct Lease {
    model: Pair,
    from: Resource,
    to: Resource,
    grant: Grant,
    instance: u64,
}

const _: () = assert!(size_of::<Lease>() <= 1024 && align_of::<Lease>() <= 8);

fn pair_errno(e: PairError) -> i32 {
    match e {
        PairError::Invalid | PairError::Bounds | PairError::Direction => -22,
        PairError::Owner => -13,
        PairError::Busy => -16,
        PairError::Revoked | PairError::Stale => -116,
        PairError::Overflow => EOVERFLOW,
    }
}

/// # Safety
/// The caller pins both files, serializes the destination session and holds
/// both live device locks (destination only for DEL). All pointers refer to
/// disjoint kernel allocations or fields. Storage is 128 aligned u64 words,
/// initialized as a Lease by MAP iff info[3] is nonzero on entry. x86-64 LE.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_pair_io(
    dst: *mut c_void,
    src: *mut c_void,
    r: &[u64; 8],
    out: &mut [u64; 8],
    storage: *mut c_void,
    info: &mut [u64; 6],
    inject: bool,
) -> i32 {
    use crate::upload::{PAGE_BYTES, REQUEST_BYTES, START_HASH, hash};
    const MAP: u64 = u64::from_le_bytes(*b"GCL3MAP\0");
    const CPY: u64 = u64::from_le_bytes(*b"GCL3CPY\0");
    const DEL: u64 = u64::from_le_bytes(*b"GCL3DEL\0");
    const ACK: u64 = u64::from_le_bytes(*b"GCL3ACK\0");
    let [op, id, fd, token, target, key, offset, len] = *r;
    let [flags, fence, instance, permit, fresh, _] = *info;
    let ptr = storage.cast::<Lease>();
    let (start, size) = (offset as usize, len as usize);
    (|| -> Result<()> {
        if op == MAP {
            if key != 0 || permit != 0 || instance == 0 || fresh == 0 {
                return Err(-22);
            }
            // A and B are relative to this directed lease. Both local
            // resource numbers intentionally coincide on the two devices.
            let mut model = Pair::new();
            let from = model
                .allocate(fresh, Endpoint::A, 33, PAGE_BYTES)
                .map_err(pair_errno)?;
            let to = model
                .allocate(fresh, Endpoint::B, 33, PAGE_BYTES)
                .map_err(pair_errno)?;
            let grant = model
                .grant(fresh, from, to, start, size)
                .map_err(pair_errno)?;
            // SAFETY: A failed MAP publishes nothing. No references escape.
            unsafe {
                ptr.write(Lease {
                    model,
                    from,
                    to,
                    grant,
                    instance,
                })
            };
            *out = [ACK, id, fresh, 0, 0, 0, offset, len];
            return Ok(());
        }
        if key == 0 || permit != key {
            return Err(-116);
        }
        // SAFETY: the device lock protects the initialized MAP and its key.
        let lease = unsafe { &mut *ptr };
        let model = &mut lease.model;
        if op == DEL {
            if fd | token | offset | len != 0 {
                return Err(-22);
            }
            model.revoke(key, lease.grant).map_err(pair_errno)?;
            model.drain(key, lease.grant).map_err(pair_errno)?;
            model.free(key, lease.from).map_err(pair_errno)?;
            model.free(key, lease.to).map_err(pair_errno)?;
            if !model.idle() {
                return Err(EIO);
            }
            *out = [ACK, id, key, 0, 0, 0, 0, 0];
            return Ok(());
        }
        if op != CPY || lease.instance != instance {
            return Err(-116);
        }
        let plan = retained::Plan::parse(
            [u64::from_le_bytes(*b"GCL2PUT\0"), id, target, flags],
            REQUEST_BYTES + PAGE_BYTES,
            0,
            fence,
            [target, flags],
        )?;
        // SAFETY: live exclusive owners, distinct queues, no pending DMA.
        let (from, to) = unsafe { (gcl_vq_page(src, 0), gcl_vq_page(dst, 0)) };
        if from.is_null() || to.is_null() {
            return Err(EIO);
        }
        let ticket = model
            .submit(key, lease.grant, lease.from, lease.to, start, size)
            .map_err(pair_errno)?;
        info[5] = 1;
        // SAFETY: submit checked nonzero size, addition overflow and both
        // bounds. The source is no longer needed after this CPU copy.
        unsafe { core::ptr::copy_nonoverlapping(from.add(start), to.add(start), size) };
        if model
            .complete(key, ticket, Endpoint::A)
            .map_err(pair_errno)?
        {
            return Err(EIO);
        }
        plan.execute(&mut Port(dst), inject)?;
        if !model
            .complete(key, ticket, Endpoint::B)
            .map_err(pair_errno)?
        {
            return Err(EIO);
        }
        // SAFETY: the target has completed its last transfer and flush.
        let digest = hash(START_HASH, unsafe {
            core::slice::from_raw_parts(to, PAGE_BYTES)
        });
        let receipt = plan.receipt(digest);
        *out = [ACK, id, key, receipt[3], receipt[4], digest, offset, len];
        Ok(())
    })()
    .err()
    .unwrap_or(0)
}
