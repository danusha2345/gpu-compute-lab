// SPDX-License-Identifier: GPL-2.0-only
//! Single unencrypted R535.113.01 queue message, contiguous staging only.
//! Nouveau command format and a deliberately strict guest reply profile.
//! Ring ownership, memory barriers and per-direction sequence checks belong
//! to the caller. No continuation records are generated or reassembled.

pub(super) const PAGE: usize = 4096;
pub(super) const MAX_PAGES: usize = 16;
pub(super) const MQ_HEADER: usize = 48;
pub(super) const RPC_HEADER: usize = 32;
pub(super) const HEADER: usize = MQ_HEADER + RPC_HEADER;
pub(super) const MAX_WIRE: usize = MAX_PAGES * PAGE;
pub(super) const MAX_PAYLOAD: usize = MAX_WIRE - HEADER;
pub(super) const CONTINUATION: u32 = 71;
pub(super) const MAX_SINGLE_PAGES: usize = 16;
pub(super) const MAX_SINGLE_WIRE: usize = MAX_SINGLE_PAGES * PAGE;
pub(super) const MAX_SINGLE_PAYLOAD: usize = MAX_SINGLE_WIRE - HEADER;
pub(super) const REQUEST_RESULT: u32 = u32::MAX;

const VERSION: u32 = 0x0300_0000;
const SIGNATURE: u32 = u32::from_le_bytes(*b"VRPC");
const CHECKSUM: usize = 32;
const SEQUENCE: usize = 36;
const PAGES: usize = 40;
const LENGTH: usize = MQ_HEADER + 8;
const FUNCTION: usize = MQ_HEADER + 12;
const RESULT: usize = MQ_HEADER + 16;
const PRIVATE: usize = MQ_HEADER + 20;

#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(crate) struct Packet<'a> {
    pub(crate) function: u32,
    pub(crate) sequence: u32,
    pub(crate) payload: &'a [u8],
    pub(crate) result: u32,
}

#[inline]
fn read(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*data.get(offset..)?.first_chunk()?))
}

#[inline]
fn write(data: &mut [u8], offset: usize, value: u32) -> Option<()> {
    *data.get_mut(offset..)?.first_chunk_mut()? = value.to_le_bytes();
    Some(())
}

fn zero(data: &[u8]) -> bool {
    data.iter().fold(0u8, |bits, byte| bits | byte) == 0
}

// XOR of all LE u32s equals Nouveau's folded XOR of LE u64s.
// The callers pass multiples of a page or the fixed header.
fn xor(data: &[u8]) -> u32 {
    data.as_chunks::<4>()
        .0
        .iter()
        .fold(0, |sum, w| sum ^ u32::from_le_bytes(*w))
}

pub(super) fn encoded_len(payload_len: usize) -> Option<usize> {
    if payload_len > MAX_PAYLOAD {
        return None;
    }
    // RPC storage is aligned to 8 before rounding the entire record.
    // MQ_HEADER and PAGE are multiples of 8, so one rounding suffices.
    Some((HEADER + payload_len).div_ceil(PAGE) * PAGE)
}

pub(super) fn encode(
    out: &mut [u8],
    function: u32,
    sequence: u32,
    payload: &[u8],
) -> Option<usize> {
    encode_rpc(out, function, sequence, 0, payload)
}

pub(super) fn encode_rpc(
    out: &mut [u8],
    function: u32,
    sequence: u32,
    rpc_sequence: u32,
    payload: &[u8],
) -> Option<usize> {
    build(
        out,
        function,
        sequence,
        rpc_sequence,
        REQUEST_RESULT,
        payload,
    )
}

/// Continuation frame for oversized RPCs (`_issueRpcLarge`): zeroed `rpc_result`
/// and `rpc_result_private` (unlike primary requests which carry `u32::MAX`).
pub(super) fn encode_continuation(
    out: &mut [u8],
    sequence: u32,
    rpc_sequence: u32,
    payload: &[u8],
) -> Option<usize> {
    build(out, CONTINUATION, sequence, rpc_sequence, 0, payload)
}

// Guest harness only. Real status/event variants require their own validation.
pub(super) fn encode_reply(
    out: &mut [u8],
    function: u32,
    sequence: u32,
    result: u32,
    payload: &[u8],
) -> Option<usize> {
    if result == REQUEST_RESULT {
        return None;
    }
    build(out, function, sequence, 0, result, payload)
}

fn build(
    out: &mut [u8],
    function: u32,
    sequence: u32,
    rpc_sequence: u32,
    result: u32,
    payload: &[u8],
) -> Option<usize> {
    let bytes = encoded_len(payload.len())?;
    let (head, body) = out.get_mut(..bytes)?.split_first_chunk_mut::<HEADER>()?;
    *head = [0; HEADER];
    write(head, SEQUENCE, sequence)?;
    write(head, PAGES, (bytes / PAGE) as u32)?;
    write(head, MQ_HEADER, VERSION)?;
    write(head, MQ_HEADER + 4, SIGNATURE)?;
    write(head, LENGTH, (RPC_HEADER + payload.len()) as u32)?;
    write(head, FUNCTION, function)?;
    write(head, RESULT, result)?;
    write(head, 72, rpc_sequence)?;
    if result == REQUEST_RESULT {
        write(head, PRIVATE, REQUEST_RESULT)?;
    }

    // Copy, pad and accumulate in one pass, without requiring aligned storage.
    let (words, tail) = payload.as_chunks::<4>();
    // Explicit arms avoid an out-of-line memcpy for 0..=3 bytes in Kbuild.
    let last = match *tail {
        [a, b, c] => [a, b, c, 0],
        [a, b] => [a, b, 0, 0],
        [a] => [a, 0, 0, 0],
        _ => [0; 4],
    };
    let mut src = words.iter().copied().chain(core::iter::once(last));
    let mut checksum = xor(head);
    for dst in body.as_chunks_mut::<4>().0 {
        let w = src.next().unwrap_or([0; 4]);
        *dst = w;
        checksum ^= u32::from_le_bytes(w);
    }
    write(head, CHECKSUM, checksum)?;
    Some(bytes)
}

/// Inspect at least the first 80 bytes, without trusting the page count
/// independently of RPC.length. Integrity requires a subsequent full decode.
#[cfg(test)]
pub(super) fn wire_len(prefix: &[u8]) -> Option<usize> {
    wire_len_for(prefix, false)
}

pub(super) fn rpc_sequence(data: &[u8]) -> Option<u32> {
    read(data, 72)
}

pub(super) fn wire_len_for(prefix: &[u8], firmware: bool) -> Option<usize> {
    let head = prefix.first_chunk::<HEADER>()?;
    let payload = (read(head, LENGTH)? as usize).checked_sub(RPC_HEADER)?;
    let bytes = encoded_len(payload)?;
    let private = if read(head, RESULT)? == REQUEST_RESULT {
        REQUEST_RESULT
    } else {
        0
    };
    if read(head, PAGES)? as usize != bytes / PAGE
        || read(head, MQ_HEADER)? != VERSION
        || read(head, MQ_HEADER + 4)? != SIGNATURE
        || (!firmware && read(head, PRIVATE)? != private)
        || !zero(head.get(..CHECKSUM)?)
        || read(head, 44)? != 0
        // GA102 R535 returns a header-only ACK for 47 with inner seq 0.
        // Payload-bearing acknowledgements and requests retain seq 1.
        || (!(firmware && (matches!(read(head, FUNCTION)?, 10 | 71 | 76 | 103) || read(head, FUNCTION)? >= 0x1000))
            && read(head, 72)? != u32::from(firmware && read(head, FUNCTION)? == 47 && payload != 0))
        || read(head, 76)? != 0
    {
        return None;
    }
    Some(bytes)
}

/// One complete packet, no trailing packets. Require zero unused bytes as
/// produced by Nouveau's zeroed allocation and by the test transport.
pub(super) fn decode(bytes: &[u8]) -> Option<Packet<'_>> {
    decode_for(bytes, false)
}

pub(super) fn decode_for(bytes: &[u8], firmware: bool) -> Option<Packet<'_>> {
    if bytes.len() != wire_len_for(bytes, firmware)? || xor(bytes) != 0 {
        return None;
    }
    let end = MQ_HEADER.checked_add(read(bytes, LENGTH)? as usize)?;
    if !firmware && !zero(bytes.get(end..)?) {
        return None;
    }
    Some(Packet {
        function: read(bytes, FUNCTION)?,
        sequence: read(bytes, SEQUENCE)?,
        payload: bytes.get(HEADER..end)?,
        result: read(bytes, RESULT)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Fold pairs of dwords independently, as in r535_gsp_cmdq_push().
    fn checksum64(data: &[u8]) -> u32 {
        let sum = data
            .as_chunks::<8>()
            .0
            .iter()
            .fold(0, |s, w| s ^ u64::from_le_bytes(*w));
        (sum as u32) ^ ((sum >> 32) as u32)
    }

    #[test]
    fn fixed_little_endian_command_and_guest_status() {
        let mut a = vec![0xa5; 4096];
        assert_eq!(
            encode(&mut a, 0x12345678, 0xdeadbeef, &[1, 2, 3]),
            Some(4096)
        );
        let words = a[..80]
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_le_bytes)
            .collect::<Vec<_>>();
        assert_eq!(
            words,
            [
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0x8ccab8e2,
                0xdeadbeef,
                1,
                0,
                0x03000000,
                0x43505256,
                35,
                0x12345678,
                u32::MAX,
                u32::MAX,
                0,
                0
            ]
        );
        assert_eq!(&a[80..83], &[1, 2, 3]);
        assert!(a[83..].iter().all(|&b| b == 0));
        assert_eq!(
            encode_reply(&mut a, 0x89abcdef, u32::MAX, 0x55, b"ABCDEFG"),
            Some(PAGE)
        );
        assert_eq!(read(&a, 32), Some(0x72006431));
        let packet = decode(&a).unwrap();
        assert_eq!(
            (packet.function, packet.sequence, packet.result),
            (0x89abcdef, u32::MAX, 0x55)
        );
        assert_eq!(packet.payload, b"ABCDEFG");
        assert_eq!(read(&a, 68), Some(0));
        encode_reply(&mut a, 1, 0, 0, &[]).unwrap();
        assert_eq!(decode(&a).unwrap().result, 0);
    }

    #[test]
    fn all_page_transitions_with_an_unaligned_slice() {
        let input: Vec<_> = (0..MAX_PAYLOAD)
            .map(|i| (i ^ i.wrapping_mul(97).rotate_left(3)) as u8)
            .collect();
        let mut scratch = vec![0; MAX_WIRE + 4];
        for pages in 1..=MAX_PAGES {
            let n = pages * PAGE;
            for length in [
                n - PAGE,
                n - HEADER - 3,
                n - HEADER - 2,
                n - HEADER - 1,
                n - HEADER,
            ] {
                scratch.fill(0xa5);
                assert_eq!(encoded_len(length), Some(n));
                assert_eq!(
                    encode(&mut scratch[1..], 0x100, 42, &input[..length]),
                    Some(n)
                );
                let raw = &scratch[1..1 + n];
                assert_eq!(wire_len(&raw[..PAGE]), Some(n));
                assert_eq!(read(raw, 40), Some(pages as u32));
                assert_eq!(read(raw, 56), Some(32 + length as u32));
                assert_eq!(checksum64(raw), 0);
                let p = decode(raw).unwrap();
                assert_eq!(
                    (p.function, p.sequence, p.result),
                    (0x100, 42, REQUEST_RESULT)
                );
                assert_eq!(p.payload, &input[..length]);
                assert!(raw[HEADER + length..].iter().all(|&v| v == 0));
                assert_eq!(scratch[0], 0xa5);
                assert!(scratch[1 + n..].iter().all(|&v| v == 0xa5));
                assert!(decode(&raw[..n - 1]).is_none());
                assert!(decode(&scratch[1..]).is_none());
            }
        }
    }

    #[test]
    fn malformed_headers_checksum_and_tail_fail_closed() {
        let mut good = vec![0; PAGE * 2];
        encode(&mut good, 18, 99, &vec![0x57; 4017]).unwrap();
        assert_eq!(wire_len(&good[..80]), Some(8192));
        assert!(wire_len(&good[..79]).is_none());
        assert!(decode(&good[..PAGE]).is_none());
        for i in [
            0, 16, 32, 36, 40, 44, 48, 52, 56, 60, 64, 68, 72, 76, 80, PAGE, 8191,
        ] {
            let mut bad = good.clone();
            bad[i] ^= 1;
            assert!(decode(&bad).is_none(), "byte {i}");
        }
        for (off, value) in [
            (0, 1),
            (16, 1),
            (44, 1),
            (48, 0),
            (52, 0),
            (68, 1),
            (72, 1),
            (76, 1),
            (40, 0),
            (40, 1),
            (40, 17),
            (56, 31),
            (56, 4048),
            (56, u32::MAX),
            (4097, 1),
            (8188, 1),
        ] {
            let mut bad = good.clone();
            write(&mut bad, off, value).unwrap();
            write(&mut bad, 32, 0).unwrap();
            let checksum = checksum64(&bad);
            write(&mut bad, 32, checksum).unwrap();
            assert!(decode(&bad).is_none(), "field {off} value {value}");
        }
    }

    #[test]
    fn continuation_split_and_reassembly_roundtrip() {
        let total = 24 + 80_904; // exact RM_CONTROL header + PERF_LIMITS_SET_STATUS_V2
        let src: Vec<u8> = (0..total).map(|i| ((i * 31) ^ (i >> 3)) as u8).collect();
        let mut f0 = vec![0u8; MAX_SINGLE_WIRE];
        let mut f1 = vec![0u8; MAX_SINGLE_WIRE];
        let n0 = encode_rpc(&mut f0, 76, 10, 8, &src[..MAX_SINGLE_PAYLOAD]).unwrap();
        assert_eq!(n0, MAX_SINGLE_WIRE);
        let rem = &src[MAX_SINGLE_PAYLOAD..];
        let n1 = encode_continuation(&mut f1, 11, 9, rem).unwrap();
        assert!(n1 < MAX_SINGLE_WIRE);
        assert_eq!(&f1[64..72], &[0u8; 8]);
        let p0 = decode_for(&f0[..n0], true).unwrap();
        let p1 = decode_for(&f1[..n1], true).unwrap();
        assert_eq!(p0.function, 76);
        assert_eq!(p1.function, CONTINUATION);
        assert_eq!(p1.result, 0);
        assert_eq!(p0.payload.len() + p1.payload.len(), total);
        let mut joined = Vec::with_capacity(total);
        joined.extend_from_slice(p0.payload);
        joined.extend_from_slice(p1.payload);
        assert_eq!(joined, src);
    }

    #[test]
    fn rejection_precedes_any_write() {
        let mut data = vec![0xa5; MAX_WIRE];
        let too_long = vec![3; MAX_PAYLOAD + 1];
        assert_eq!(encoded_len(usize::MAX), None);
        assert_eq!(encode(&mut data, 1, 2, &too_long), None);
        assert_eq!(encode(&mut data[..PAGE - 1], 1, 2, &[]), None);
        assert_eq!(encode(&mut data[..PAGE], 1, 2, &too_long[..4017]), None);
        assert_eq!(encode_reply(&mut data, 0, 0, REQUEST_RESULT, &[]), None);
        assert!(data.iter().all(|&b| b == 0xa5));
    }
}
