// SPDX-License-Identifier: GPL-2.0-only
//! CPU replay of the actual C56F entries and C7B5 commands. No device I/O.
use super::*;
use core::ops::Range;

const DMA: u64 = 0x1234_5670_0000;
const MASK: u64 = (1 << 47) - 1;
const LOCAL: u64 = (1 << 37) - 4096;
const TAG: u32 = 0x7fff_0000;
const WINDOW: u64 = 0x80_4020_0000;
const SIZES: [usize; 16] = [
    4096, 1, 2, 3, 7, 15, 31, 63, 127, 255, 511, 1023, 2047, 4093, 4095, 4096,
];

fn initial() -> Box<Image> {
    let mut m = Box::new([[u64::MAX; WORDS]; PAGES]);
    // SAFETY: private initialized memory, never published to hardware.
    let rc = unsafe { gcl_ce_image(m.as_mut_ptr().cast(), LEN, DMA, MASK, 1, TAG, LOCAL) };
    assert_eq!(rc, 0);
    m
}

fn advance(m: &mut Image, jobs: u32, done: u32, next: u32) -> i32 {
    // SAFETY: the emulator is stopped and the caller owns the entire allocation.
    unsafe {
        gcl_ce_advance(
            m.as_mut_ptr().cast(),
            LEN,
            DMA,
            MASK,
            TAG,
            LOCAL,
            jobs,
            done,
            next,
        )
    }
}

fn reject(m: &mut Image, jobs: u32, done: u32, next: u32, errno: i32) {
    let snapshot = Box::new(*m);
    assert_eq!(advance(m, jobs, done, next), errno);
    assert!(*m == *snapshot, "failed verification changed the image");
}

// Decode only the expected virtual aperture. A descriptor can never supply
// a CPU pointer. Require the exact backing, cache mode and permissions.
fn span(m: &Image, va: u64, bytes: usize, leaf: usize) -> Range<usize> {
    let relative = va.checked_sub(WINDOW).unwrap();
    assert_eq!(relative / 4096, leaf as u64);
    let (pa, flags) = match leaf {
        3 => (DMA + 6 * 4096, 0xcd), // push, read-only SYS
        5 => (DMA + 7 * 4096, 0x8d), // release
        7 => (DMA + 8 * 4096, 0xcd), // input
        9 => (DMA + 9 * 4096, 0x8d), // output
        11 => (LOCAL, 0x89),         // local VRAM
        _ => panic!("unexpected VA {va:#x}"),
    };
    assert_eq!(u64::from_le(m[4][leaf]), (6 << 56) | (pa >> 4) | flags);
    let start = (relative % 4096) as usize;
    assert!((1..=4096 - start).contains(&bytes));
    start..start + bytes
}

struct CopyCmd {
    from: u64,
    to: u64,
    count: usize,
    sem: u64,
    value: u32,
}

fn decode(words: &[u32]) -> CopyCmd {
    // Fixed methods, subchannel 4, virtual byte copy followed by a
    // separate one-word release. Decode high and low halves in wire order.
    assert_eq!(&words[..3], &[0x2001_8000, 0xc7b5, 0x2004_8100]);
    assert_eq!(words[7], 0x2001_8106);
    assert_eq!(&words[9..12], &[0x2001_80c0, 0x186, 0x2003_8090]);
    assert_eq!(&words[15..], &[0x2001_80c0, 12]);
    let addr = |i: usize| (u64::from(words[i]) << 32) | u64::from(words[i + 1]);
    CopyCmd {
        from: addr(3),
        to: addr(5),
        count: words[8] as usize,
        sem: addr(12),
        value: words[14],
    }
}

fn release(m: &mut Image, cmd: &CopyCmd, expected_at: usize, expected: u32) {
    let range = span(m, cmd.sem, 4, 5);
    assert_eq!(range.start, expected_at);
    assert_eq!(cmd.value, expected);
    let mut page = m[SEM].map(u64::to_ne_bytes);
    page.as_flattened_mut()[range].copy_from_slice(&cmd.value.to_le_bytes());
    m[SEM] = page.map(u64::from_ne_bytes);
}

fn execute(m: &mut Image, vram: &mut [u8; 4096], seq: usize, jobs: usize) -> usize {
    let entry = u64::from_le(m[RING][seq % 512]);
    assert_eq!(entry >> 40, 34 << 2); // 34 dwords, no WAIT, PRIV or LEVEL
    let push = span(m, entry & ((1 << 40) - 1), 34 * 4, 3);
    assert_eq!(push.start, (seq % 15) * 256);
    let raw = m[PUSH].map(u64::to_ne_bytes);
    let words: [u32; 34] = core::array::from_fn(|i| {
        let at = push.start + 4 * i;
        u32::from_le_bytes(raw.as_flattened()[at..at + 4].try_into().unwrap())
    });
    // The second packet starts in the upper half of a qword.
    let write = decode(&words[..17]);
    let read = decode(&words[17..]);
    let size = if jobs == 2 { 4096 } else { SIZES[seq % 16] };
    assert_eq!((write.count, read.count), (size, size));
    let src = span(m, write.from, write.count, 7);
    let upload = span(m, write.to, write.count, 11);
    let download = span(m, read.from, read.count, 11);
    let dst = span(m, read.to, read.count, 9);
    assert_eq!(download, upload);
    let positions = 4097 - size;
    assert_eq!(src.start, (37 * seq + 1) % positions);
    assert_eq!(upload.start, (43 * seq + 5) % positions);
    assert_eq!(dst.start, (71 * seq + 3) % positions);

    let input = m[SRC].map(u64::to_ne_bytes);
    let input = input.as_flattened();
    let mut out = m[DST].map(u64::to_ne_bytes);
    let bytes = out.as_flattened_mut();
    // Every byte to be overwritten must initially differ, even at an
    // unaligned edge. All surrounding bytes retain their original poison.
    for (i, &b) in bytes.iter().enumerate() {
        let j = if dst.contains(&i) {
            src.start + (i - dst.start)
        } else {
            i
        };
        assert_eq!(b, !input[j], "seq={seq} initial byte {i}");
    }
    let before = *vram;
    assert_eq!(m[SEM], [0; 512]);
    let tag = TAG + seq as u32;
    vram[upload.clone()].copy_from_slice(&input[src.clone()]);
    release(m, &write, 8, !tag);
    assert_eq!(m[SEM][0], 0);
    assert_eq!(&vram[..upload.start], &before[..upload.start]);
    assert_eq!(&vram[upload.end..], &before[upload.end..]);
    bytes[dst.clone()].copy_from_slice(&vram[download]);
    release(m, &read, 0, tag);
    assert_eq!(&bytes[dst.clone()], &input[src]);
    for i in (0..dst.start).chain(dst.end..4096) {
        assert_eq!(bytes[i], !input[i], "seq={seq} changed guard byte {i}");
    }
    m[DST] = out.map(u64::from_ne_bytes);
    size
}

fn replay(jobs: usize, expected_bytes: usize, wraps: usize, cursor: usize) {
    let mut m = initial();
    let original = m.clone();
    let mut vram = [0xa5; 4096];
    let mut ring = [0u64; 512];
    let mut pushes = [0u64; 512];
    let (mut payload, mut put, mut revolutions) = (0, 0, 0);
    for seq in 0..jobs {
        assert!(m[..RING] == original[..RING]);
        assert_eq!(m[USERD], [0; 512]);
        // Keep a forward history independent of the verifier's last-use
        // calculation. A wrap must replace the old pointer in this entry.
        let offset = (seq % 15) * 32;
        let expected = 0x0000_8880_4020_3000u64 + (offset * 8) as u64;
        let previous_entry = ring[put];
        assert_ne!(previous_entry, expected.to_le());
        ring[put] = expected.to_le();
        assert!(m[RING] == ring, "unexpected GPFIFO change at job {seq}");
        pushes[offset..offset + 17].copy_from_slice(&m[PUSH][offset..offset + 17]);
        assert!(
            m[PUSH] == pushes,
            "retired packet or padding changed at job {seq}"
        );
        put += 1;
        if put == 512 {
            put = 0;
            revolutions += 1;
        }
        let copied = execute(&mut m, &mut vram, seq, jobs);
        payload += copied;
        let done = (seq + 1) as u32;
        if matches!(seq, 512 | 1024) {
            // Same ring index and byte count as the previous lap. Neither
            // the old descriptor, old completion nor old releases suffice.
            m[RING][0] = previous_entry;
            reject(&mut m, jobs as u32, done, 1, -84);
            m[RING][0] = ring[0];
            reject(&mut m, jobs as u32, done - 512, 1, -84);
            let current = m[SEM];
            let stale = TAG + seq as u32 - 512;
            m[SEM][0] = u64::from(stale).to_le();
            m[SEM][1] = u64::from(!stale).to_le();
            reject(&mut m, jobs as u32, done, 1, -84);
            m[SEM] = current;
        }
        if seq + 1 == jobs {
            m[DST][511] ^= 1;
            reject(&mut m, jobs as u32, done, 0, -84);
            m[DST][511] ^= 1;
            reject(&mut m, jobs as u32, done, 1, -22);
            let complete = m.clone();
            for _ in 0..2 {
                assert_eq!(advance(&mut m, jobs as u32, done, 0), copied as i32);
                assert!(m == complete, "final verification wrote the image");
            }
        } else {
            assert_eq!(advance(&mut m, jobs as u32, done, 1), copied as i32);
        }
    }
    assert_eq!((payload, revolutions, put), (expected_bytes, wraps, cursor));
}

#[test]
fn two_full_pages_reuse_one_channel() {
    replay(2, 8192, 0, 2);
}

#[test]
fn all_sixteen_byte_counts_and_unaligned_edges() {
    replay(16, 20_465, 0, 16);
}

#[test]
fn two_wraps_and_sixteen_more_entries_at_highest_tag_base() {
    replay(1040, 1_330_225, 2, 16);
}

#[test]
fn stale_releases_skipped_steps_and_missing_data_do_not_publish() {
    let mut m = initial();
    let mut local = [0u8; 4096];
    reject(&mut m, 16, 1, 1, -84);
    execute(&mut m, &mut local, 0, 16);
    reject(&mut m, 16, 2, 1, -84);
    let previous = m[SEM];
    assert_eq!(advance(&mut m, 16, 1, 1), 4096);
    reject(&mut m, 16, 1, 1, -84);
    let unmodified = m[DST];
    assert_eq!(execute(&mut m, &mut local, 1, 16), 1);
    for slot in 0..2 {
        let good = m[SEM][slot];
        for stale in [0, previous[slot], good | (1u64 << 32).to_le()] {
            m[SEM][slot] = stale;
            reject(&mut m, 16, 2, 1, -84);
        }
        m[SEM][slot] = good;
    }
    let complete = m[DST];
    m[DST] = unmodified; // releases alone do not prove the byte arrived
    reject(&mut m, 16, 2, 1, -84);
    m[DST] = complete;
    for byte in [0, 73, 74, 75, 4095] {
        let bit = (1u64 << (8 * (byte % 8))).to_le();
        m[DST][byte / 8] ^= bit;
        reject(&mut m, 16, 2, 1, -84);
        m[DST][byte / 8] ^= bit;
    }
    assert_eq!(advance(&mut m, 16, 2, 1), 1);
}

#[test]
fn damaged_active_retired_and_unused_words_are_never_repaired() {
    let mut m = initial();
    let mut local = [0; 4096];
    execute(&mut m, &mut local, 0, 16);
    assert_eq!(advance(&mut m, 16, 1, 1), 4096);
    execute(&mut m, &mut local, 1, 16);
    let good = m.clone();
    for (page, word) in [
        (RING, 0),
        (RING, 1),
        (RING, 511),
        (PUSH, 0),
        (PUSH, 17),
        (PUSH, 32 + 17),
        (PUSH, 15 * 32),
        (PUSH, 511),
        (SEM, 2),
        (SRC, 511),
        (USERD, 0),
        (USERD, 511),
        (0, 0),
        (1, 2),
        (2, 2),
        (3, 3),
        (4, 0),
        (4, 7),
        (4, 10),
        (4, 11),
        (4, 12),
    ]
    .into_iter()
    .chain((32..49).map(|i| (PUSH, i)))
    {
        for bit in [0, 32, 63] {
            m[page][word] ^= (1u64 << bit).to_le();
            reject(&mut m, 16, 2, 1, -84);
            m[page][word] = good[page][word];
        }
    }
    assert_eq!(advance(&mut m, 16, 2, 1), 1);
}

#[test]
fn invalid_counts_bounds_and_identity_leave_the_image_intact() {
    let mut m = initial();
    execute(&mut m, &mut [0; 4096], 0, 16);
    for (jobs, done, next) in [
        (0, 1, 1),
        (1, 1, 0),
        (3, 1, 1),
        (1024, 1, 1),
        (u32::MAX, 1, 1),
        (16, 0, 1),
        (16, 17, 0),
        (16, u32::MAX, 0),
        (16, 1, 0),
        (16, 1, 2),
        (16, 1, u32::MAX),
    ] {
        reject(&mut m, jobs, done, next, -22);
    }
    let good = m.clone();
    for (len, dma, mask, tag, local, errno) in [
        (LEN - 1, DMA, MASK, TAG, LOCAL, -22),
        (LEN, DMA + 1, MASK, TAG, LOCAL, -22),
        (LEN, u64::MAX - 4095, MASK, TAG, LOCAL, -22),
        (LEN, (1 << 47) - 4096, MASK, TAG, LOCAL, -22),
        (LEN, DMA, u64::MAX, TAG, LOCAL, -22),
        (LEN, DMA, MASK, 0, LOCAL, -22),
        (LEN, DMA, MASK, TAG + 1, LOCAL, -22),
        (LEN, DMA, MASK, u32::MAX, LOCAL, -22),
        (LEN, DMA, MASK, TAG, 0, -22),
        (LEN, DMA, MASK, TAG, LOCAL + 4096, -22),
        (LEN, DMA, MASK, TAG, LOCAL - 1, -22),
        (LEN, DMA + 4096, MASK, TAG, LOCAL, -84),
        (LEN, DMA, MASK, TAG - 1, LOCAL, -84),
        (LEN, DMA, MASK, TAG, LOCAL - 4096, -84),
    ] {
        // SAFETY: the actual allocation is always complete and exclusively held.
        let rc =
            unsafe { gcl_ce_advance(m.as_mut_ptr().cast(), len, dma, mask, tag, local, 16, 1, 1) };
        assert_eq!(rc, errno);
        assert!(m == good);
    }
}
