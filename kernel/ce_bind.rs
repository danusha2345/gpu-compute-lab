// SPDX-License-Identifier: GPL-2.0-only
//! R535.113.01 RM bodies for one CE child of the delayed C56F channel.
//! See Linux v7.3 nvkm/subdev/gsp/rm/r535/{fifo,ce,ctrl,alloc}.c and
//! nvrm/{fifo,ce,ctrl,alloc}.h. No transport or device access.
use crate::ce_channel::{CLIENT, HANDLE};

const COPY0: u32 = 9;
const CLASS: u32 = 0xc7b5;
const CHILD: u32 = (4 << 16) | CLASS;
const BIND: u32 = 0xa06f_0104;
const SCHEDULE: u32 = 0xa06f_0103;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum Op {
    Bind,
    Create,
    Free,
    Enable,
    Disable,
}

fn write(function: u32, words: &[u32], out: &mut [u8]) -> Option<(u32, usize)> {
    let len = size_of_val(words);
    let dst = out.get_mut(..len)?;
    for (d, w) in dst.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *d = w.to_le_bytes();
    }
    Some((function, len))
}

/// engine_index is the selected COPY0..9 index, never a runlist ID.
/// Only BIND and CREATE carry engineType. FREE always addresses the
/// private child and uses hObjectParent=0, as in r535_gsp_rpc_rm_free.
#[inline(never)]
pub(crate) fn encode(op: Op, engine_index: u32, out: &mut [u8]) -> Option<(u32, usize)> {
    if engine_index >= 10 {
        return None;
    }
    let engine = COPY0 + engine_index;
    match op {
        Op::Bind => write(76, &[CLIENT, HANDLE, BIND, 0, 4, 0, engine], out),
        Op::Enable | Op::Disable => {
            // NVA06F_CTRL_GPFIFO_SCHEDULE_PARAMS is two NvBool bytes,
            // bEnable and bSkipSubmit. Both operations update the runlist.
            let dst = out.get_mut(..26)?;
            write(76, &[CLIENT, HANDLE, SCHEDULE, 0, 2, 0], dst)?;
            dst[24..].copy_from_slice(&[u8::from(op == Op::Enable), 0]);
            Some((76, dst.len()))
        }
        Op::Create => write(
            103,
            &[CLIENT, HANDLE, CHILD, CLASS, 0, 8, 0, 0, 1, engine],
            out,
        ),
        Op::Free => write(10, &[CLIENT, 0, CHILD, 0], out),
    }
}

/// The transport must first check the MQ/VRPC sequence, function and
/// outer result. Require the exact request and full matching response.
/// A bare status, an empty FREE or a matching pair of foreign objects
/// cannot prove completion. No handles are taken from the response.
#[inline(never)]
pub(crate) fn reply(op: Op, engine_index: u32, request: &[u8], data: &[u8]) -> Option<u32> {
    let mut canonical = [0; 40];
    let (_, len) = encode(op, engine_index, &mut canonical)?;
    let status = match op {
        Op::Bind | Op::Enable | Op::Disable | Op::Free => 12,
        Op::Create => 16,
    };
    // Compare bytes, including the two trailing SCHEDULE fields that
    // would be dropped by iterating over complete words.
    if request != canonical.get(..len)?
        || data.len() != len
        || data.get(..status)? != request.get(..status)?
        || data.get(status + 4..)? != request.get(status + 4..)?
    {
        return None;
    }
    Some(u32::from_le_bytes(*data.get(status..)?.first_chunk()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    // RPC id, full payload size and byte offset of the RM status.
    const CASES: [(Op, u32, usize, usize); 5] = [
        (Op::Bind, 76, 28, 12),
        (Op::Create, 103, 40, 16),
        (Op::Free, 10, 16, 12),
        (Op::Enable, 76, 26, 12),
        (Op::Disable, 76, 26, 12),
    ];

    #[test]
    fn copy2_matches_linux_r535_wire_bytes_and_keeps_tail_intact() {
        // Independent expected bytes, including both reserved ALLOC words.
        let bind = [
            1, 0, 0xd0, 0xc1, 0, 0, 0xf0, 0xf1, 4, 1, 0x6f, 0xa0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0,
            0, 11, 0, 0, 0,
        ];
        let create = [
            1, 0, 0xd0, 0xc1, 0, 0, 0xf0, 0xf1, 0xb5, 0xc7, 4, 0, 0xb5, 0xc7, 0, 0, 0, 0, 0, 0, 8,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 11, 0, 0, 0,
        ];
        let free = [1, 0, 0xd0, 0xc1, 0, 0, 0, 0, 0xb5, 0xc7, 4, 0, 0, 0, 0, 0];
        let enable = [
            1, 0, 0xd0, 0xc1, 0, 0, 0xf0, 0xf1, 3, 1, 0x6f, 0xa0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0,
            0, 1, 0,
        ];
        let mut disable = enable;
        disable[24] = 0;
        for (op, rpc, len, _) in CASES {
            let expected: &[u8] = match op {
                Op::Bind => &bind,
                Op::Create => &create,
                Op::Free => &free,
                Op::Enable => &enable,
                Op::Disable => &disable,
            };
            let mut out = [0xa5; 48];
            assert_eq!(encode(op, 2, &mut out), Some((rpc, len)));
            assert_eq!(&out[..len], expected);
            assert!(out[len..].iter().all(|&b| b == 0xa5));
        }
    }

    #[test]
    fn all_copy_indices_and_status_words_round_trip() {
        for (op, rpc, len, status) in CASES {
            for index in 0..10 {
                let mut out = [0; 40];
                let request = &mut out[..len];
                assert_eq!(encode(op, index, request), Some((rpc, len)));
                if matches!(op, Op::Bind | Op::Create) {
                    assert_eq!(&request[len - 4..], &(9 + index).to_le_bytes());
                    assert_eq!(reply(op, (index + 1) % 10, request, request), None);
                }
                for code in [0u32, 0x56, 0x1234_5678, u32::MAX] {
                    let mut data = out;
                    data[status..status + 4].copy_from_slice(&code.to_le_bytes());
                    assert_eq!(reply(op, index, &out[..len], &data[..len]), Some(code));
                }
            }
        }
    }

    #[test]
    fn schedule_needs_matching_state_and_submit_even_on_rm_error() {
        for (op, enable) in [(Op::Enable, 1), (Op::Disable, 0)] {
            let mut request = [0; 26];
            assert_eq!(encode(op, 0, &mut request), Some((76, 26)));
            assert_eq!(&request[24..], &[enable, 0]);
            let mut response = request;
            response[12] = 0x40; // NV_ERR_INVALID_STATE
            assert_eq!(reply(op, 0, &request, &response), Some(0x40));
            for fields in [[enable ^ 1, 0], [enable, 1], [2, 0], [enable, 0xff]] {
                response[24..].copy_from_slice(&fields);
                assert_eq!(reply(op, 0, &request, &response), None);
            }
        }
    }

    #[test]
    fn failed_encoding_never_overwrites_the_caller_buffer() {
        for (op, _, len, _) in CASES {
            let mut out = [0x5a; 40];
            for n in 0..len {
                assert_eq!(encode(op, 2, &mut out[..n]), None);
            }
            for index in [10, u32::MAX] {
                assert_eq!(encode(op, index, &mut out), None);
                assert_eq!(reply(op, index, &out[..len], &out[..len]), None);
            }
            assert_eq!(out, [0x5a; 40]);
        }
    }

    #[test]
    fn every_length_mismatch_and_cross_operation_is_rejected() {
        for (op, _, len, _) in CASES {
            let mut out = [0; 44];
            encode(op, 2, &mut out).unwrap();
            let request = &out[..len];
            for n in 0..=out.len() {
                if n != len {
                    assert_eq!(reply(op, 2, request, &out[..n]), None);
                    assert_eq!(reply(op, 2, &out[..n], request), None);
                    assert_eq!(reply(op, 2, &out[..n], &out[..n]), None);
                }
            }
            for (other, ..) in CASES {
                if other != op {
                    assert_eq!(reply(other, 2, request, request), None);
                }
            }
        }
    }

    #[test]
    fn every_mutated_byte_except_the_returned_status_is_rejected() {
        for (op, _, len, status) in CASES {
            let mut out = [0; 40];
            encode(op, 2, &mut out).unwrap();
            let request = &out[..len];
            for pos in 0..len {
                let mut modified = out;
                modified[pos] ^= 1;
                let bad = &modified[..len];
                assert_eq!(reply(op, 2, bad, request), None);
                assert_eq!(reply(op, 2, bad, bad), None);
                let expected = if (status..status + 4).contains(&pos) {
                    Some(1 << (8 * (pos - status)))
                } else {
                    None
                };
                assert_eq!(reply(op, 2, request, bad), expected, "{op:?} byte {pos}");
            }
        }
    }
}
