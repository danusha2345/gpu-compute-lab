// SPDX-License-Identifier: GPL-2.0-only
//! Virtio GPU 2D control packets. All fields on the ring are little endian.
//! C provides aligned slot storage while Rust owns the wire format.

const FENCE: u32 = 1;
const B8G8R8A8_UNORM: u32 = 1;
const OK_NODATA: u32 = 0x1100;
const SIDE: u32 = 32;
const BYTES: u32 = SIDE * SIDE * 4;

#[repr(C)]
#[derive(Default)]
pub struct Header {
    kind: u32,
    flags: u32,
    fence: u64,
    context: u32,
    ring_and_padding: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct Request {
    header: Header,
    payload: [u32; 8],
}

const _: () = assert!(core::mem::size_of::<Header>() == 24);
const _: () = assert!(core::mem::size_of::<Request>() == 56);

// Exclusive ownership until C enqueues the slot. Zero length rejects the job.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_encode(req: &mut Request, op: u32, id: u32, address: u64, fence: u64) -> u32 {
    if id == 0 || fence == 0 {
        return 0;
    }
    let id = id.to_le();
    let side = SIDE.to_le();
    let (kind, len, payload): (u32, u32, [u32; 8]) = match op {
        // CREATE_2D: id, format, width, height.
        1 => (
            0x0101,
            40,
            [id, B8G8R8A8_UNORM.to_le(), side, side, 0, 0, 0, 0],
        ),
        // ATTACH_BACKING: id, nr_entries, then one page-aligned mem_entry.
        2 if address != 0 && address.is_multiple_of(u64::from(BYTES)) => (
            0x0106,
            48,
            [
                id,
                1u32.to_le(),
                (address as u32).to_le(),
                ((address >> 32) as u32).to_le(),
                BYTES.to_le(),
                0,
                0,
                0,
            ],
        ),
        // TRANSFER_TO_HOST_2D: rectangle, byte offset, id, padding.
        3 => (0x0105, 56, [0, 0, side, side, 0, 0, id, 0]),
        4 => (0x0107, 32, [id, 0, 0, 0, 0, 0, 0, 0]), // DETACH_BACKING
        5 => (0x0102, 32, [id, 0, 0, 0, 0, 0, 0, 0]), // UNREF
        // SET_SCANOUT (rectangle, scanout 0, resource) and RESOURCE_FLUSH.
        6 => (0x0103, 48, [0, 0, side, side, 0, id, 0, 0]),
        7 => (0x0104, 48, [0, 0, side, side, id, 0, 0, 0]),
        // Disable scanout 0. The caller supplies the live resource for ownership
        // checks but the protocol uses resource_id=0 to disconnect an output.
        8 => (0x0103, 48, [0; 8]),
        _ => return 0,
    };
    req.header = Header {
        kind: kind.to_le(),
        flags: FENCE.to_le(),
        fence: fence.to_le(),
        context: 0,
        ring_and_padding: 0,
    };
    req.payload = payload;
    len
}

// C hands back the original full-size, zero-initialized response buffer only
// after the device returns its descriptor. No optional flags were negotiated.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_response_ok(reply: &Header, len: u32, fence: u64) -> bool {
    len == core::mem::size_of::<Header>() as u32
        && fence != 0
        && u32::from_le(reply.kind) == OK_NODATA
        && u32::from_le(reply.flags) == FENCE
        && u64::from_le(reply.fence) == fence
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_commands_match_controlq_layout() {
        const ID: u32 = 0x11223344;
        const ADDR: u64 = 0xaabbccdd_98765000;
        const TICKET: u64 = 0x8abc1234_00000009;
        let mut req = Request::default();
        assert_eq!(core::mem::offset_of!(Request, payload), 24);
        assert_eq!(core::mem::offset_of!(Header, fence), 8);
        for (op, kind, len, words) in [
            (1, 0x101, 40, [ID, 1, 32, 32, 0, 0, 0, 0]),
            (2, 0x106, 48, [ID, 1, 0x98765000, 0xaabbccdd, 4096, 0, 0, 0]),
            (3, 0x105, 56, [0, 0, 32, 32, 0, 0, ID, 0]),
            (4, 0x107, 32, [ID, 0, 0, 0, 0, 0, 0, 0]),
            (5, 0x102, 32, [ID, 0, 0, 0, 0, 0, 0, 0]),
            (6, 0x103, 48, [0, 0, 32, 32, 0, ID, 0, 0]),
            (7, 0x104, 48, [0, 0, 32, 32, ID, 0, 0, 0]),
            (8, 0x103, 48, [0; 8]),
        ] {
            assert_eq!(gcl_encode(&mut req, op, ID, ADDR, TICKET), len);
            assert_eq!(req.header.kind.to_ne_bytes(), (kind as u32).to_le_bytes());
            assert_eq!(req.header.flags.to_ne_bytes(), [1, 0, 0, 0]);
            assert_eq!(req.header.fence.to_ne_bytes(), TICKET.to_le_bytes());
            assert_eq!(req.header.context | req.header.ring_and_padding, 0);
            assert_eq!(req.payload.map(u32::from_le), words);
        }
    }

    #[test]
    fn reject_invalid_request_fields() {
        let mut req = Request::default();
        for (op, id, addr, fence) in [
            (0, 1, 4096, 1),
            (9, 1, 4096, 1),
            (1, 0, 4096, 1),
            (1, 1, 4096, 0),
            (2, 1, 0, 1),
            (2, 1, 4097, 1),
        ] {
            assert_eq!(gcl_encode(&mut req, op, id, addr, fence), 0);
        }
    }

    #[test]
    fn require_exact_fenced_acknowledgement() {
        let mut h = Header {
            kind: 0x1100u32.to_le(),
            flags: 1u32.to_le(),
            fence: 7u64.to_le(),
            ..Header::default()
        };
        assert!(gcl_response_ok(&h, 24, 7));
        for n in [0, 23, 25, u32::MAX] {
            assert!(!gcl_response_ok(&h, n, 7));
        }
        assert!(!gcl_response_ok(&h, 24, 0x1_0000_0007));
        h.kind = 0x1203u32.to_le();
        assert!(!gcl_response_ok(&h, 24, 7));
        h.kind = 0x1100u32.to_le();
        for flags in [0u32, 2, 3] {
            h.flags = flags.to_le();
            assert!(!gcl_response_ok(&h, 24, 7));
        }
        h.flags = 1u32.to_le();
        h.fence = 0;
        assert!(!gcl_response_ok(&h, 24, 0));
    }
}
