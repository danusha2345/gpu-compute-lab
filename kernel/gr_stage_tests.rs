// SPDX-License-Identifier: GPL-2.0-only
use super::*;

const DMA: u64 = 0x47ab_cdef_0000;
const MASK: u64 = (1 << 47) - 1;
const CONTEXT: u64 = DMA + EXTENDED as u64;
const BASE: u32 = 0xffff_fffe;
const TAG: u32 = 0x9c31_0086;

fn stage(buf: &mut [u64], mode: u32, count: u32) -> i32 {
    let context = if size_of_val(buf) == EXTENDED {
        CONTEXT
    } else {
        0
    };
    // SAFETY: the tests own this entire initialized allocation.
    unsafe {
        gcl_gr_stage(
            buf.as_mut_ptr().cast(),
            size_of_val(buf),
            DMA,
            MASK,
            mode,
            count,
            BASE,
            TAG,
            context,
        )
    }
}

fn crc(words: impl Iterator<Item = u32>) -> u32 {
    let mut c = u32::MAX;
    for w in words {
        c ^= w;
        for _ in 0..32 {
            c = (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg());
        }
    }
    !c
}

#[test]
fn transform_boundaries_match_smoke_vectors_and_full_page_crc32() {
    let mut buf = vec![u64::MAX; LEN / 8];
    // Independent Python struct.pack('<1024I', ...) + zlib.crc32 vectors.
    for (count, before, after) in [
        (1, 0x4cb3_cb29, 0x7450_34c7),
        (127, 0xbf3b_295b, 0x4e73_546d),
        (128, 0x78be_474c, 0x213c_5c68),
        (129, 0x3927_dc86, 0xa4d8_b021),
        (1023, 0xbb10_3335, 0x53e3_74cd),
        (1024, 0x3c5d_e1e7, 0x0a15_86fc),
    ] {
        assert_eq!(stage(&mut buf, 1, count), 0);
        assert_eq!(stage(&mut buf, 0, count), 0);
        let word = |page: usize, i: usize| {
            (u64::from_le(buf[page * 512 + i / 2]) >> (32 * (i % 2))) as u32
        };
        assert_eq!(word(11, 3), count.div_ceil(128));
        assert_eq!(word(12, 12), count.div_ceil(128));
        assert_eq!(word(12, 26), TAG);
        assert_eq!(crc((0..1024).map(|i| word(8, i))), 0xcef1_3743);
        assert_eq!(crc((0..1024).map(|i| word(9, i))), before);
        let expected = (0..1024).map(|i| {
            let x = word(8, i);
            if i < count as usize {
                let y =
                    x.wrapping_mul(1664525).wrapping_add(1013904223) ^ BASE.wrapping_add(i as u32);
                assert_eq!(word(9, i), !y);
                y
            } else {
                assert_eq!(word(9, i), x ^ TAG);
                word(9, i)
            }
        });
        assert_eq!(crc(expected), after);
    }
}

#[test]
fn every_qword_including_guards_and_padding_is_checked_without_repair() {
    let mut buf = vec![0; LEN / 8];
    assert_eq!(stage(&mut buf, 1, 129), 0);
    for i in 0..buf.len() {
        let original = buf[i];
        let changed = original ^ (1u64 << (i % 64));
        buf[i] = changed;
        assert_eq!(stage(&mut buf, 0, 129), MISMATCH, "qword {i}");
        assert_eq!(buf[i], changed);
        buf[i] = original;
    }
    assert_eq!(stage(&mut buf, 0, 129), 0);
}

#[test]
fn rejects_aliases_redirected_code_writable_text_and_false_completion() {
    let mut buf = vec![0; LEN / 8];
    assert_eq!(stage(&mut buf, 1, 1024), 0);
    let original = buf.clone();
    for (slot, value) in [
        (3 * 512 + 2, original[3 * 512 + 3]),  // populated big-page half
        (4 * 512 + 8, original[4 * 512 + 7]),  // guard
        (4 * 512 + 7, original[4 * 512 + 11]), // SRC aliases text
        (4 * 512 + 11, original[4 * 512 + 11] ^ 0x40), // writable text
        (6 * 512 + 4, original[6 * 512 + 4] ^ (0x20 << 32)), // SEND_PCAS
        (7 * 512, u64::from(TAG)),
        (9 * 512, !original[9 * 512]),
        (10 * 512 + 63, original[10 * 512 + 63] ^ (1 << 63)), // last code byte
        (11 * 512 + 0x118 / 8, 1),
        (11 * 512 + 0x160 / 8, WINDOW + 9 * PAGE), // src == dst
        (12 * 512 + 24, WINDOW + 7 * PAGE),        // program points into SRC
    ] {
        buf[slot] = value;
        assert_eq!(stage(&mut buf, 0, 1024), MISMATCH, "slot {slot}");
        buf[slot] = original[slot];
    }
    assert_eq!(buf, original);
}

#[test]
fn binds_input_identity_and_honours_the_dma_end_inclusively() {
    let mut buf = vec![0u64; LEN / 8];
    let p = buf.as_mut_ptr().cast();
    let last = MASK + 1 - LEN as u64;
    // SAFETY: this test uses CPU memory exclusively, with simulated IOVAs.
    unsafe {
        assert_eq!(gcl_gr_stage(p, LEN, last, MASK, 1, 1, 0, u32::MAX, 0), 0);
        assert_eq!(gcl_gr_stage(p, LEN, last, MASK, 0, 1, 0, u32::MAX, 0), 0);
        for (dma, count, base, tag) in [
            (DMA, 1, 0, u32::MAX),
            (last, 2, 0, u32::MAX),
            (last, 1, 1, u32::MAX),
            (last, 1, 0, TAG),
        ] {
            assert_eq!(
                gcl_gr_stage(p, LEN, dma, MASK, 0, count, base, tag, 0),
                MISMATCH
            );
        }
    }
}

#[test]
fn invalid_calls_never_touch_the_image() {
    let mut buf = vec![0x7788_99aa_bbcc_ddeeu64; LEN / 8];
    let original = buf.clone();
    let p = buf.as_mut_ptr().cast::<u8>();
    for (cpu, len, dma, mask, mode, count, tag) in [
        (core::ptr::null_mut(), LEN, DMA, MASK, 1, 1, TAG),
        (p.wrapping_add(1), LEN, DMA, MASK, 1, 1, TAG),
        (p, LEN - 1, DMA, MASK, 1, 1, TAG),
        (p, LEN + 1, DMA, MASK, 1, 1, TAG),
        (p, LEN, 0, MASK, 1, 1, TAG),
        (p, LEN, DMA + 1, MASK, 1, 1, TAG),
        (p, LEN, MASK + 1 - LEN as u64 + PAGE, MASK, 1, 1, TAG),
        (p, LEN, u64::MAX - PAGE + 1, MASK, 1, 1, TAG),
        (p, LEN, DMA, MASK - 8, 1, 1, TAG),
        (p, LEN, DMA, (1 << 48) - 1, 1, 1, TAG),
        (p, LEN, DMA, MASK, 4, 1, TAG),
        (p, LEN, DMA, MASK, 1, 0, TAG),
        (p, LEN, DMA, MASK, 1, 1025, TAG),
        (p, LEN, DMA, MASK, 1, 1, 0),
    ] {
        // SAFETY: all malformed parameters must be rejected before dereference.
        assert_eq!(
            unsafe { gcl_gr_stage(cpu, len, dma, mask, mode, count, BASE, tag, 0) },
            INVALID
        );
        assert_eq!(buf, original);
    }
}

// CPU fixture only. Start from the inverse sentinel, replace the active
// destination words with their expected values and issue a single release.
fn complete(buf: &mut [u64], count: u32) {
    buf[7 * 512] = u64::from(TAG).to_le();
    for i in 0..count as usize {
        buf[9 * 512 + i / 2] ^= (u64::from(u32::MAX) << (32 * (i % 2))).to_le();
    }
}

#[test]
fn completion_requires_a_single_word_release_correct_data_and_unmodified_tails() {
    for len in [LEN, EXTENDED] {
        let mut buf = vec![u64::MAX; len / 8];
        for n in [1, 2, 127, 128, 129, 1023, 1024] {
            assert_eq!(stage(&mut buf, 1, n), 0);
            assert_eq!(stage(&mut buf, 2, n), MISMATCH);
            assert_eq!(stage(&mut buf, 3, n), 7 * 4096);
            buf[7 * 512] = u64::from(TAG).to_le();
            assert_eq!(stage(&mut buf, 2, n), MISMATCH);
            assert_eq!(stage(&mut buf, 3, n), 9 * 4096);
            complete(&mut buf, n);
            let completed = buf.clone();
            assert_eq!(stage(&mut buf, 2, n), 0);
            assert_eq!(stage(&mut buf, 3, n), -1);
            assert_eq!(stage(&mut buf, 0, n), MISMATCH);
            assert_eq!(buf, completed);
            for byte in [
                7 * 4096 + 3,
                7 * 4096 + 4,
                8 * 4096 - 1,
                9 * 4096 - 1,
                9 * 4096 + (n as usize * 4) - 1,
                9 * 4096 + n as usize * 4,
                10 * 4096 - 1,
                10 * 4096 + 511,
                10 * 4096 + 512,
                12 * 4096 + 57 * 4,
                12 * 4096 + 61 * 4 + 1,
                len - 1,
            ] {
                buf[byte / 8] ^= (0x80u64 << (8 * (byte % 8))).to_le();
                assert_eq!(stage(&mut buf, 3, n), byte as i32);
                assert_eq!(stage(&mut buf, 2, n), MISMATCH);
                buf[byte / 8] = completed[byte / 8];
            }
        }
    }
}

#[test]
fn diagnostic_scans_in_physical_byte_order_across_every_qword() {
    let mut buf = vec![0u64; EXTENDED / 8];
    assert_eq!(stage(&mut buf, 1, 129), 0);
    complete(&mut buf, 129);
    // Leave the last byte corrupt as well. Earlier faults must win, including
    // an SRC tail over a DST head and byte 0 over any nonzero offset.
    let last = buf.len() - 1;
    buf[last] ^= (1u64 << 63).to_le();
    for i in 0..buf.len() {
        let old = buf[i];
        buf[i] ^= (1u64 << (8 * (i % 8))).to_le();
        assert_eq!(stage(&mut buf, 3, 129), (8 * i + i % 8) as i32, "word {i}");
        buf[i] = old;
    }
    assert_eq!(stage(&mut buf, 3, 129), EXTENDED as i32 - 1);
}

#[test]
fn extended_layout_preserves_guard_after_code_and_links_a_distinct_context() {
    let mut buf = vec![u64::MAX; EXTENDED / 8];
    assert_eq!(stage(&mut buf, 1, 1), 0);
    assert_eq!(stage(&mut buf, 0, 1), 0);
    let path = mmu::path(0x80_6000_0000).unwrap();
    assert_eq!(path, [0, 2, 3, 1, 0]);
    assert_eq!(
        mmu::decode_pde(u64::from_le(buf[2 * 512 + path[2]])),
        Some((CONTEXT, Sys))
    );
    let leaf = |slot: usize| mmu::decode_pte(u64::from_le(buf[4 * 512 + slot]));
    for (slot, page, access) in [
        (11, 10, Access::ReadOnly),
        (12, 13, Access::ReadOnly),
        (14, 11, Access::ReadOnly),
        (16, 12, Access::ReadWrite),
    ] {
        assert_eq!(leaf(slot), Some((DMA + page * PAGE, Sys, access, false)));
    }
    for slot in [10, 13, 15, 17] {
        assert_eq!(buf[4 * 512 + slot], 0);
    }
    assert!(buf[LEN / 8..].iter().all(|&q| q == 0));
    let qmd = (u64::from_le(buf[6 * 512 + 4]) >> 32) << 8;
    assert_eq!(qmd, WINDOW + 16 * PAGE);
    assert_eq!(
        u64::from_le(buf[12 * 512 + 16]) & ((1 << 40) - 1),
        WINDOW + 14 * PAGE
    );
    let original = buf.clone();
    for i in [2 * 512 + 3, 4 * 512 + 12, 4 * 512 + 13, LEN / 8] {
        buf[i] ^= 0x40;
        assert_eq!(stage(&mut buf, 0, 1), MISMATCH);
        buf[i] = original[i];
    }
    assert_eq!(stage(&mut buf, 0, 1), 0);
}

#[test]
fn reject_missing_intersecting_or_unrepresentable_context_before_any_write() {
    let mut buf = vec![u64::MAX; EXTENDED / 8];
    let ptr = buf.as_mut_ptr().cast();
    let original = buf.clone();
    for (len, context) in [
        (LEN, CONTEXT),
        (EXTENDED, 0),
        (EXTENDED, CONTEXT + 1),
        (EXTENDED, DMA),
        (EXTENDED, DMA + PAGE),
        (EXTENDED, CONTEXT - PAGE),
        (EXTENDED, MASK + 1),
        (EXTENDED, u64::MAX - PAGE + 1),
    ] {
        for mode in 0..=3 {
            // SAFETY: all modes use the initialized backing and model IOVAs.
            let rc = unsafe { gcl_gr_stage(ptr, len, DMA, MASK, mode, 1, BASE, TAG, context) };
            assert_eq!(rc, INVALID);
            assert_eq!(buf, original);
        }
    }
    // SAFETY: the two separate adjacent pages lie outside our model image.
    unsafe {
        assert_eq!(
            gcl_gr_stage(ptr, EXTENDED, DMA, MASK, 1, 1, BASE, TAG, DMA - PAGE),
            0
        );
        assert_eq!(
            gcl_gr_stage(ptr, EXTENDED, DMA, MASK, 0, 1, BASE, TAG, CONTEXT),
            MISMATCH
        );
        assert_eq!(
            gcl_gr_stage(ptr, EXTENDED, DMA, MASK, 1, 1, BASE, TAG, MASK + 1 - PAGE),
            0
        );
    }
}
