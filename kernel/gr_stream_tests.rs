// SPDX-License-Identifier: GPL-2.0-only
//! CPU-only checks of the data and release protocol, including slot reuse.
use super::*;

const DMA: u64 = 0x47ab_cdef_0000;
const MASK: u64 = (1 << 47) - 1;
const CONTEXT: u64 = DMA + EXTENDED as u64;
const TAG: u32 = 0x9c31_0086;
const COUNTS: [usize; 8] = [1, 127, 128, 129, 1023, 1024, 65, 257];

fn stream(buf: &mut [u64], mode: u32, seq: u32) -> i32 {
    // SAFETY: private initialized host memory, with simulated IOVAs.
    unsafe {
        gcl_gr_stream(
            buf.as_mut_ptr().cast(),
            size_of_val(buf),
            DMA,
            MASK,
            mode,
            seq,
            CONTEXT,
        )
    }
}

fn word(buf: &[u64], page: usize, i: usize) -> u32 {
    (u64::from_le(buf[page * 512 + i / 2]) >> (32 * (i % 2))) as u32
}

// Model only the active stores and the single-word release. Validate the
// sentinel and untouched tail independently of the driver's verifier.
fn execute(buf: &mut [u64], seq: u32) {
    let count = COUNTS[seq as usize % 8];
    let tag = TAG + seq;
    let base = (0xffff_fffe + u64::from(seq) * 0x10001) as u32;
    let seed = (u64::from(seq) * 0x9e37_79b9) as u32;
    assert_eq!(word(buf, 11, 92), count as u32);
    assert_eq!(word(buf, 11, 93), base);
    assert_eq!(word(buf, 12, 12), count.div_ceil(128) as u32);
    assert_eq!(word(buf, 12, 26), tag);
    assert_eq!(buf[7 * 512], 0);
    for i in 0..1024 {
        let x = (i as u64 * 0x94d0_49bb) as u32 ^ 0x81ff_23ab ^ seed;
        assert_eq!(word(buf, 8, i), x);
        if i < count {
            let y = ((u64::from(x) * 1664525 + 1013904223) ^ (u64::from(base) + i as u64)) as u32;
            assert_eq!(word(buf, 9, i), !y);
            buf[9 * 512 + i / 2] ^= (u64::from(u32::MAX) << (32 * (i % 2))).to_le();
            assert_eq!(word(buf, 9, i), y);
        } else {
            assert_eq!(word(buf, 9, i), x ^ tag);
        }
    }
    buf[7 * 512] = u64::from(tag).to_le();
}

#[test]
fn all_519_completions_preserve_ring_history_and_match_full_page_crcs() {
    let mut buf = vec![u64::MAX; EXTENDED / 8];
    let mut crc = u32::MAX;
    let mut digest = 0;
    let mut first = None;
    for seq in 0..519 {
        assert_eq!(stream(&mut buf, if seq == 0 { 1 } else { 4 }, seq), 0);
        assert_eq!(stream(&mut buf, 0, seq), 0);
        for (i, &entry) in buf[5 * 512..6 * 512].iter().enumerate() {
            let expected = if i <= seq as usize {
                0x0000_3080_4020_3000
            } else {
                0
            };
            assert_eq!(u64::from_le(entry), expected, "sequence {seq}, slot {i}");
        }
        execute(&mut buf, seq);
        assert_eq!(stream(&mut buf, 2, seq), 0);
        assert_eq!(stream(&mut buf, 3, seq), -1);
        // Same slot and grid after wrap. Neither the old release nor the
        // previous output under a fresh release may unlock the next job.
        if seq == 0 {
            first = Some((buf[7 * 512], word(&buf, 9, 0)));
        } else if seq == 512 {
            let (release, dst) = first.unwrap();
            let mut stale = buf.clone();
            stale[7 * 512] = release;
            reject_transition(&mut stale, seq);
            let mut stale = buf.clone();
            // Replace the one active word only, preserving its tail neighbour.
            stale[9 * 512] ^= u64::from(dst ^ word(&buf, 9, 0)).to_le();
            reject_transition(&mut stale, seq);
        }
        // Python zlib.crc32(struct.pack('<1024I', *dst), previous_crc)
        // over all output pages in order, including their inactive tails.
        for i in 0..1024 {
            crc ^= word(&buf, 9, i);
            for _ in 0..32 {
                crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
            }
        }
        // SAFETY: this test owns the full aligned image after readback.
        digest = unsafe { gcl_gr_digest(buf.as_ptr().cast(), EXTENDED, digest) };
        assert_eq!(digest, !crc, "incremental digest at sequence {seq}");
        match seq + 1 {
            2 => assert_eq!(!crc, 0xc778_18e8),
            16 => assert_eq!(!crc, 0xa7d3_0154),
            511 => assert_eq!(!crc, 0xa9b3_b5d4),
            512 => assert_eq!(!crc, 0x0e02_75ac),
            513 => assert_eq!(!crc, 0xdf84_52d8),
            519 => assert_eq!(!crc, 0xce2a_3de1),
            _ => {}
        }
    }
    let last = buf.clone();
    assert_eq!(stream(&mut buf, 4, 519), INVALID);
    assert_eq!(buf, last);
}

fn reject_transition(buf: &mut [u64], seq: u32) {
    let original = buf.to_vec();
    assert_eq!(stream(buf, 2, seq), MISMATCH);
    assert_eq!(stream(buf, 4, seq + 1), MISMATCH);
    assert_eq!(buf, original);
}

#[test]
fn rearm_requires_exactly_the_preceding_result_and_release() {
    let mut buf = vec![0; EXTENDED / 8];
    assert_eq!(stream(&mut buf, 1, 0), 0);
    reject_transition(&mut buf, 0);
    let mut signal_only = buf.clone();
    signal_only[7 * 512] = u64::from(TAG).to_le();
    reject_transition(&mut signal_only, 0);
    execute(&mut buf, 0);
    let mut output_only = buf.clone();
    output_only[7 * 512] = 0;
    reject_transition(&mut output_only, 0);
    reject_transition(&mut buf, 1); // skipping seq 1
    assert_eq!(stream(&mut buf, 4, 1), 0);
    reject_transition(&mut buf, 0); // repeated rearm
    execute(&mut buf, 1);
    reject_transition(&mut buf, 0); // completed successor used as predecessor
    assert_eq!(stream(&mut buf, 4, 2), 0);
}

#[test]
fn rearm_diagnoses_damage_before_overwriting_any_byte() {
    let mut buf = vec![0; EXTENDED / 8];
    assert_eq!(stream(&mut buf, 1, 0), 0);
    execute(&mut buf, 0);
    assert_eq!(stream(&mut buf, 4, 1), 0);
    execute(&mut buf, 1);
    for byte in [
        2 * 4096 + 3 * 8,   // context link
        5 * 4096,           // retired slot
        5 * 4096 + 15,      // current slot
        5 * 4096 + 16,      // next slot
        6 * 4096 - 1,       // unused end of ring
        6 * 4096 + 36,      // QMD address in push
        7 * 4096 + 4,       // extra release dword
        8 * 4096 + 7,       // SRC
        9 * 4096 + 127 * 4, // first inactive DST word
        10 * 4096 + 511,    // code
        11 * 4096 + 93 * 4, // base
        12 * 4096 + 26 * 4, // release tag
        EXTENDED - 1,       // prefetch padding
    ] {
        let mut damaged = buf.clone();
        damaged[byte / 8] ^= (0x80u64 << (8 * (byte % 8))).to_le();
        assert_eq!(stream(&mut damaged, 3, 1), byte as i32);
        reject_transition(&mut damaged, 1);
    }
}

#[test]
fn stream_rejects_bad_modes_sequences_and_non_extended_images_without_writes() {
    let mut buf = vec![0x7788_99aa_bbcc_ddeeu64; EXTENDED / 8];
    let original = buf.clone();
    for (mode, seq) in [
        (1, 1),
        (4, 0),
        (5, 0),
        (0, 519),
        (2, 519),
        (3, 519),
        (4, u32::MAX),
    ] {
        assert_eq!(stream(&mut buf, mode, seq), INVALID);
        assert_eq!(buf, original);
    }
    for (len, context) in [
        (LEN, 0),
        (EXTENDED, 0),
        (EXTENDED, DMA),
        (EXTENDED, CONTEXT - PAGE),
    ] {
        // SAFETY: initialized host buffer spans len. The rejected arguments
        // describe simulated DMA addresses, never host pointers.
        let rc = unsafe { gcl_gr_stream(buf.as_mut_ptr().cast(), len, DMA, MASK, 1, 0, context) };
        assert_eq!(rc, INVALID);
        assert_eq!(buf, original);
    }
}
