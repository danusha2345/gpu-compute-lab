// SPDX-License-Identifier: GPL-2.0-only
//! GA102 R535.113.01 RM payloads, excluding the MQ and VRPC headers.
//! See Linux v7.3 nvkm/subdev/gsp/rm/{handles.h,r535/nvrm/} and
//! r535/{alloc,ctrl,client,device,vmm,rpc}.c. One private client per
//! serialized session. The caller owns the objects and DMA mapping.

use crate::mmu_root::{ENTRIES, FLAGS};

// NVKM_RM_CLIENT(1) belongs to this one session. Reject a collision with
// GET_GSP_STATIC_INFO.hInternalClient before issuing the first request.
pub(super) const CLIENT: u32 = 0xc1d0_0001;
const DEVICE: u32 = 0xde1d_0000;
pub(super) const SUBDEVICE: u32 = 0x5d1d_0000;
const VA: u32 = 0x90f1_0000;
const ALLOC: u32 = 103;
const CONTROL: u32 = 76;
const FREE: u32 = 10;
const SET: u32 = 0x0080_1813;
const UNSET: u32 = 0x0080_1814;
const BOOST: u32 = 0x2080_0a9a;
const RATED_TDP: u32 = 0x2080_206f;
const POWER_AC: u32 = 0x2080_205b;

// vmmtu102.c refers to gp100_vmm_desc_16[4], a two-bit top level.
// The stage supplies a coherent SYS page instead of NVKM's VIDMEM PD.
const _: () = assert!(ENTRIES == 4 && FLAGS == 1);

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum Op {
    Client,
    Device,
    Subdevice,
    Va,
    Set,
    Unset,
    FreeVa,
    FreeSubdevice,
    FreeDevice,
    FreeClient,
    Boost,
    RatedTdp,
    PowerAc,
}

// Lengths include ABI padding within the C structs, never transport padding.
// The root allocation is its own parent in nvkm_gsp_rm_alloc_get.
fn header(op: Op) -> (u32, &'static [u32], usize) {
    match op {
        Op::Client => (ALLOC, &[CLIENT, CLIENT, CLIENT, 0, 0, 108, 0, 0], 108),
        Op::Device => (ALLOC, &[CLIENT, CLIENT, DEVICE, 0x80, 0, 56, 0, 0], 56),
        Op::Subdevice => (ALLOC, &[CLIENT, DEVICE, SUBDEVICE, 0x2080, 0, 4, 0, 0], 4),
        Op::Boost => (CONTROL, &[CLIENT, SUBDEVICE, BOOST, 0, 8, 0], 8),
        Op::RatedTdp => (CONTROL, &[CLIENT, SUBDEVICE, RATED_TDP, 0, 12, 0], 12),
        Op::PowerAc => (CONTROL, &[CLIENT, SUBDEVICE, POWER_AC, 0, 4, 0], 4),
        Op::Va => (ALLOC, &[CLIENT, DEVICE, VA, 0x90f1, 0, 48, 0, 0], 48),
        Op::Set => (CONTROL, &[CLIENT, DEVICE, SET, 0, 32, 0], 32),
        Op::Unset => (CONTROL, &[CLIENT, DEVICE, UNSET, 0, 8, 0], 8),
        Op::FreeVa => (FREE, &[CLIENT, 0, VA, 0], 0),
        Op::FreeSubdevice => (FREE, &[CLIENT, 0, SUBDEVICE, 0], 0),
        Op::FreeDevice => (FREE, &[CLIENT, 0, DEVICE, 0], 0),
        Op::FreeClient => (FREE, &[CLIENT, 0, CLIENT, 0], 0),
    }
}

fn valid_root(addr: u64) -> bool {
    addr != 0 && addr.is_multiple_of(4096) && addr <= (1 << 47) - 4096
}

/// Only SET consumes the address and count. Validation precedes all writes,
/// including clearing reserved fields. Never expose the previous request.
pub(super) fn encode(op: Op, root: u64, entries: u32, dst: &mut [u8]) -> Option<(u32, usize)> {
    if op == Op::Set && (!valid_root(root) || entries != ENTRIES) {
        return None;
    }
    let (function, head, params) = header(op);
    let len = size_of_val(head) + params;
    let payload = dst.get_mut(..len)?;
    let mut args = [0; 5];
    match op {
        Op::Client => {
            args[0] = CLIENT;
            args[1] = u32::MAX; // processID
        }
        Op::Device => args[1] = CLIENT, // hClientShare
        Op::Va => args[1] = 1 << 3,     // GPU_NEW, IS_EXTERNALLY_OWNED
        Op::Set => args = [root as u32, (root >> 32) as u32, entries, FLAGS, VA],
        Op::Boost => { args[0] = 0x0000_0042; args[1] = u32::MAX; }
        Op::RatedTdp => { args[0] = 2; args[1] = 1; args[2] = 1; }
        Op::PowerAc => { args[0] = 0; }
        Op::Unset => args[0] = VA,
        _ => (),
    }
    let mut words = head.iter().chain(&args);
    for dst in payload.as_chunks_mut::<4>().0 {
        *dst = words.next().copied().unwrap_or(0).to_le_bytes();
    }
    Some((function, len))
}

/// Decode the inner RM status only after the caller validates the session,
/// outer MQ sequence, RPC function and rpc_result. A zeroed reply field
/// carries no identity. A nonzero field must agree with the pending op.
pub(super) fn reply(op: Op, data: &[u8]) -> Option<u32> {
    let (function, head, params) = header(op);
    let (words, tail) = data.as_chunks::<4>();
    if !tail.is_empty() {
        return None;
    }
    // nvkm_gsp_rpc_wr and nvkm_gsp_rm_ctrl_wr request no return data.
    // Allocation needs a positive acknowledgement carrying an RM status.
    if data.is_empty() {
        return (function != ALLOC).then_some(0);
    }
    if let [status] = words {
        return Some(u32::from_le_bytes(*status));
    }
    let status = if function == ALLOC { 4 } else { 3 };
    if data.len() != size_of_val(head) && data.len() != size_of_val(head) + params {
        return None;
    }
    let (fields, args) = words.split_at_checked(head.len())?;
    if matches!(op, Op::RatedTdp | Op::PowerAc) {
        return Some(u32::from_le_bytes(*fields.get(status)?));
    }
    for (i, (&field, &expected)) in fields.iter().zip(head).enumerate() {
        let value = u32::from_le_bytes(field);
        if i != status && value != 0 && value != expected {
            return None;
        }
    }
    // SET and UNSET have no output fields. Check any returned input
    // parameters without treating them as a source of DMA addresses.
    if !args.is_empty() && function == CONTROL && !matches!(op, Op::Boost | Op::RatedTdp | Op::PowerAc) {
        let mut read = args.iter().copied().map(u32::from_le_bytes);
        if op == Op::Set {
            let addr = u64::from(read.next()?) | (u64::from(read.next()?) << 32);
            if (addr != 0 && !valid_root(addr))
                || !matches!(read.next()?, 0 | ENTRIES)
                || !matches!(read.next()?, 0 | FLAGS)
            {
                return None;
            }
        }
        if !matches!(read.next()?, 0 | VA) || read.any(|v| v != 0) {
            return None;
        }
    }
    Some(u32::from_le_bytes(*fields.get(status)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: u64 = 0x1234_5678_9000;
    const OPS: [Op; 10] = [
        Op::Client,
        Op::Device,
        Op::Subdevice,
        Op::Va,
        Op::Set,
        Op::Unset,
        Op::FreeVa,
        Op::FreeSubdevice,
        Op::FreeDevice,
        Op::FreeClient,
    ];

    #[test]
    fn linux_r535_headers_and_arguments() {
        // Independent expected bytes using offsetof() from the R535 headers.
        let mut out = [0x55; 144];
        for (op, function, len, words) in [
            (
                Op::Client,
                103,
                140,
                &[
                    (0, CLIENT),
                    (4, CLIENT),
                    (8, CLIENT),
                    (20, 108),
                    (32, CLIENT),
                    (36, u32::MAX),
                ][..],
            ),
            (
                Op::Device,
                103,
                88,
                &[
                    (0, CLIENT),
                    (4, CLIENT),
                    (8, DEVICE),
                    (12, 0x80),
                    (20, 56),
                    (36, CLIENT),
                ],
            ),
            (
                Op::Subdevice,
                103,
                36,
                &[
                    (0, CLIENT),
                    (4, DEVICE),
                    (8, SUBDEVICE),
                    (12, 0x2080),
                    (20, 4),
                ],
            ),
            (
                Op::Va,
                103,
                80,
                &[
                    (0, CLIENT),
                    (4, DEVICE),
                    (8, VA),
                    (12, 0x90f1),
                    (20, 48),
                    (36, 8),
                ],
            ),
            (
                Op::Set,
                76,
                56,
                &[
                    (0, CLIENT),
                    (4, DEVICE),
                    (8, 0x801813),
                    (16, 32),
                    (24, 0x56789000),
                    (28, 0x1234),
                    (32, 4),
                    (36, 1),
                    (40, VA),
                ],
            ),
            (
                Op::Unset,
                76,
                32,
                &[(0, CLIENT), (4, DEVICE), (8, 0x801814), (16, 8), (24, VA)],
            ),
            (Op::FreeVa, 10, 16, &[(0, CLIENT), (8, VA)]),
            (Op::FreeSubdevice, 10, 16, &[(0, CLIENT), (8, SUBDEVICE)]),
            (Op::FreeDevice, 10, 16, &[(0, CLIENT), (8, DEVICE)]),
            (Op::FreeClient, 10, 16, &[(0, CLIENT), (8, CLIENT)]),
        ] {
            out.fill(0x55);
            let mut expected = [0x55; 144];
            expected[1..=len].fill(0);
            for &(offset, value) in words {
                expected[1 + offset..5 + offset].copy_from_slice(&value.to_le_bytes());
            }
            assert_eq!(encode(op, ROOT, 4, &mut out[1..]), Some((function, len)));
            assert_eq!(out, expected, "{op:?}");
            assert_eq!(reply(op, &out[1..=len]), Some(0));
        }
    }

    #[test]
    fn invalid_root_and_short_buffers_never_modify_output() {
        let mut dst = [0x33; 140];
        for (root, entries) in [
            (0, 4),
            (1, 4),
            (1 << 47, 4),
            (u64::MAX, 4),
            (ROOT, 0),
            (ROOT, 512),
        ] {
            assert_eq!(encode(Op::Set, root, entries, &mut dst), None);
        }
        for op in OPS {
            let (_, head, params) = header(op);
            let len = size_of_val(head) + params;
            assert_eq!(encode(op, ROOT, 4, &mut dst[..len - 1]), None);
        }
        assert_eq!(dst, [0x33; 140]);
        assert_eq!(
            encode(Op::Set, (1 << 47) - 4096, 4, &mut dst),
            Some((76, 56))
        );
    }

    #[test]
    fn status_is_not_the_transport_result() {
        for op in OPS {
            let mut data = [0; 144];
            let (function, len) = encode(op, ROOT, 4, &mut data).unwrap();
            let at = if function == ALLOC { 16 } else { 12 };
            let h = size_of_val(header(op).1);
            for status in [0u32, 0x55, 0x51, 0x66, u32::MAX] {
                data[at..at + 4].copy_from_slice(&status.to_le_bytes());
                assert_eq!(reply(op, &data[..len]), Some(status));
                assert_eq!(reply(op, &data[..h]), Some(status));
                assert_eq!(reply(op, &status.to_le_bytes()), Some(status));
                let mut zeroed = [0; 32];
                zeroed[at..at + 4].copy_from_slice(&status.to_le_bytes());
                assert_eq!(reply(op, &zeroed[..h]), Some(status));
            }
            assert_eq!(reply(op, &[]), (function != ALLOC).then_some(0));
            for bad in [1, 3, 5, h - 4, len - 1, len + 4] {
                assert_eq!(reply(op, &data[..bad]), None);
            }
            for off in (0..h).step_by(4).filter(|&off| off != at) {
                data[off] ^= 0x78;
                assert_eq!(reply(op, &data[..len]), None, "{op:?} offset {off}");
                data[off] ^= 0x78;
            }
        }
    }

    #[test]
    fn wrong_command_object_and_page_directory_are_rejected() {
        let mut data = [0; 140];
        let (_, len) = encode(Op::Set, ROOT, 4, &mut data).unwrap();
        assert_eq!(reply(Op::Unset, &data[..24]), None);
        for off in [24, 28, 32, 36, 40, 44, 48, 52] {
            let saved = data;
            data[off..off + 4].fill(0xff);
            assert_eq!(reply(Op::Set, &data[..len]), None);
            data = saved;
        }
        encode(Op::FreeDevice, 0, 0, &mut data).unwrap();
        assert_eq!(reply(Op::FreeVa, &data[..16]), None);
        encode(Op::Client, 0, 0, &mut data).unwrap();
        assert_eq!(reply(Op::Device, &data[..32]), None);
    }

    #[test]
    fn boost_uses_gsp_internal_2x_control() {
        let mut out = [0u8; 32];
        assert_eq!(encode(Op::Boost, 0, 0, &mut out), Some((76, 32)));
        let w = |o: usize| u32::from_le_bytes(out[o..o + 4].try_into().unwrap());
        assert_eq!(w(8), 0x2080_0a9a);
        assert_eq!(w(24), 0x0000_0042);
        assert_eq!(w(28), u32::MAX);
    }
}
