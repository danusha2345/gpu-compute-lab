// SPDX-License-Identifier: GPL-2.0-only
//! R535.113.01 RM bodies for one CE child of the delayed C56F channel.
//! See Linux v7.3 nvkm/subdev/gsp/rm/r535/{fifo,ce,ctrl,alloc}.c and
//! nvrm/{fifo,ce,ctrl,alloc}.h. No SCHEDULE command or transport access.
use crate::ce_channel::{CLIENT, HANDLE};

const COPY0: u32 = 9;
const CLASS: u32 = 0xc7b5;
const CHILD: u32 = (4 << 16) | CLASS;
const BIND: u32 = 0xa06f_0104;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum Op {
    Bind,
    Create,
    Free,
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
    if request.len() != len || data.len() != len {
        return None;
    }
    let status_word = match op {
        Op::Bind | Op::Free => 3,
        Op::Create => 4,
    };
    let mut result = None;
    for (i, ((sent, received), expected)) in request
        .as_chunks::<4>()
        .0
        .iter()
        .zip(data.as_chunks::<4>().0)
        .zip(canonical.as_chunks::<4>().0)
        .enumerate()
    {
        if sent != expected {
            return None;
        }
        if i == status_word {
            result = Some(u32::from_le_bytes(*received));
        } else if received != expected {
            return None;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    // RPC id, full payload size and byte offset of the RM status.
    const CASES: [(Op, u32, usize, usize); 3] = [
        (Op::Bind, 76, 28, 12),
        (Op::Create, 103, 40, 16),
        (Op::Free, 10, 16, 12),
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
        for ((op, rpc, len, _), expected) in
            CASES
                .into_iter()
                .zip([bind.as_slice(), create.as_slice(), free.as_slice()])
        {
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
                if op != Op::Free {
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
