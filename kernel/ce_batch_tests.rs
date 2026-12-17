// SPDX-License-Identifier: GPL-2.0-only
//! Host-only replay. Fetch both C7B5 commands from the actual ring entry.
//! The CPU shadow and emulated VRAM are deliberately separate allocations.
use super::*;
use core::ops::Range;
use stream::workload::Span;

const BASE: u64 = 0x1234_5670_0000;
const MASK: u64 = (1 << 47) - 1;
const LOCAL: u64 = 0x5_2300_0000;
const TAG: u32 = 0x1234_5678;
const WINDOW: u64 = 0x80_4020_0000;
type Block = [u64; 512];

struct TestChannel {
    image: Box<Batch>,
    jobs: usize,
    depth: usize,
    shadow: Vec<Block>,
    local: Vec<Block>,
}

impl TestChannel {
    fn new(jobs: usize, depth: usize) -> Self {
        // Distinct nonzero poison in each lane, including the two guard
        // pages and inactive lanes. Preserve all bytes outside the payload.
        let shadow: Vec<Block> = (0..10u64)
            .map(|p| core::array::from_fn(|i| (0xa5a5_5555_aaaa_0000 | p << 12 | i as u64).to_le()))
            .collect();
        let mut ch = Self {
            image: Box::new([[u64::MAX; 512]; 24]),
            jobs,
            depth,
            local: shadow.clone(),
            shadow,
        };
        assert_eq!(ch.call(0, 1), 0);
        let sealed = ch.image.clone();
        assert_eq!(ch.call(0, 0), 0);
        assert!(ch.image == sealed && ch.shadow == ch.local);
        ch
    }

    fn call(&mut self, done: usize, mode: u32) -> i32 {
        let shadow = if mode == 2 {
            self.shadow[1..9].as_mut_ptr().cast()
        } else {
            core::ptr::null_mut()
        };
        // SAFETY: private allocations, emulator quiescent and CPU-exclusive.
        unsafe {
            gcl_ce_batch(
                self.image.as_mut_ptr().cast(),
                size_of::<Batch>(),
                BASE,
                MASK,
                TAG,
                LOCAL,
                self.jobs as u32,
                self.depth as u32,
                done as u32,
                mode,
                shadow,
                match (self.jobs, self.depth) {
                    (2, 2) => 21,
                    (16, 8) => 22,
                    (1040, 8) => 23,
                    (1040, 7) => 24,
                    _ => 0,
                },
            )
        }
    }

    fn reject(&mut self, done: usize, mode: u32) {
        let (image, shadow) = (self.image.clone(), self.shadow.clone());
        assert!(
            self.call(done, mode) < 0,
            "accepted done={done} mode={mode}"
        );
        assert!(
            self.image == image,
            "rejected group changed the channel image"
        );
        assert!(self.shadow == shadow, "partial commit to the CPU shadow");
    }

    fn corrupt(&mut self, done: usize, mode: u32, page: usize, word: usize, bit: u32) {
        self.image[page][word] ^= (1u64 << bit).to_le();
        self.reject(done, mode);
        self.image[page][word] ^= (1u64 << bit).to_le();
    }

    fn check_leaves(&self) {
        let mut leaves = [0u64; 512];
        let mut map = |index: usize, pa: u64, flags: u64| {
            leaves[index] = (0x0600_0000_0000_0000u64 | (pa >> 4) | flags).to_le();
        };
        map(1, BASE + 5 * 4096, 0xcd);
        map(3, BASE + 6 * 4096, 0xcd);
        map(5, BASE + 7 * 4096, 0x8d);
        for lane in 0..self.depth {
            let off = lane as u64 * 4096;
            map(7 + 6 * lane, BASE + 8 * 4096 + off, 0xcd);
            map(9 + 6 * lane, BASE + 16 * 4096 + off, 0x8d);
            map(11 + 6 * lane, LOCAL + off, 0x89);
        }
        assert!(self.image[4] == leaves, "unexpected PTE or missing guard");
    }

    fn execute_lane(&mut self, first: usize, lane: usize) -> usize {
        let seq = first + lane;
        let m = &mut self.image;
        let entry = u64::from_le(m[5][seq % 512]);
        assert_eq!(entry >> 40, 34 << 2); // 34 dwords, no WAIT, PRIV, LEVEL
        let push = range(entry & ((1 << 40) - 1), 3, 136);
        assert_eq!(push.start, lane * 256);
        let bytes = m[6].map(u64::to_ne_bytes);
        let words: [u32; 34] = core::array::from_fn(|i| {
            let at = push.start + 4 * i;
            u32::from_le_bytes(bytes.as_flattened()[at..at + 4].try_into().unwrap())
        });
        let up = decode(&words[..17]);
        let down = decode(&words[17..]);
        let src = range(up.from, 7 + 6 * lane, up.len);
        let write = range(up.to, 11 + 6 * lane, up.len);
        let read = range(down.from, 11 + 6 * lane, down.len);
        let dst = range(down.to, 9 + 6 * lane, down.len);
        let span = Span::new(self.jobs, seq);
        assert_eq!((up.len, down.len), (span.len, span.len));
        assert_eq!(
            (src.start, write.start, dst.start),
            (span.src, span.mid, span.dst)
        );
        assert_eq!(write, read);

        let input = m[8 + lane].map(u64::to_ne_bytes);
        let input = input.as_flattened();
        let mut result = m[16 + lane].map(u64::to_ne_bytes);
        let initial = result;
        let mut video = self.local[1 + lane].map(u64::to_ne_bytes);
        let tag = TAG + seq as u32;
        // Only decoded VA offsets and byte counts drive the two copies.
        video.as_flattened_mut()[write].copy_from_slice(&input[src.clone()]);
        release(&mut m[7], &up, 16 * lane + 8, !tag);
        result.as_flattened_mut()[dst.clone()].copy_from_slice(&video.as_flattened()[read]);
        release(&mut m[7], &down, 16 * lane, tag);
        self.local[1 + lane] = video.map(u64::from_ne_bytes);
        m[16 + lane] = result.map(u64::from_ne_bytes);
        let output = result.as_flattened();
        assert_eq!(&output[dst.clone()], &input[src]);
        assert_eq!(&output[..dst.start], &initial.as_flattened()[..dst.start]);
        assert_eq!(&output[dst.end..], &initial.as_flattened()[dst.end..]);
        assert!(
            output[dst.clone()]
                .iter()
                .zip(&initial.as_flattened()[dst])
                .all(|(a, b)| a != b)
        );
        up.len
    }
}

struct Packet {
    from: u64,
    to: u64,
    len: usize,
    sem: u64,
    tag: u32,
}

fn decode(words: &[u32]) -> Packet {
    assert_eq!(&words[..3], &[0x2001_8000, 0xc7b5, 0x2004_8100]);
    assert_eq!(words[7], 0x2001_8106);
    assert_eq!(&words[9..12], &[0x2001_80c0, 0x186, 0x2003_8090]);
    assert_eq!(&words[15..], &[0x2001_80c0, 12]);
    let address = |i: usize| (u64::from(words[i]) << 32) | u64::from(words[i + 1]);
    Packet {
        from: address(3),
        to: address(5),
        len: words[8] as usize,
        sem: address(12),
        tag: words[14],
    }
}

fn range(va: u64, index: usize, len: usize) -> Range<usize> {
    let offset = va.checked_sub(WINDOW).unwrap();
    assert_eq!(offset / 4096, index as u64);
    let at = (offset % 4096) as usize;
    assert!((1..=4096 - at).contains(&len));
    at..at + len
}

fn release(page: &mut Block, cmd: &Packet, offset: usize, tag: u32) {
    let at = range(cmd.sem, 5, 4);
    assert_eq!((at.start, cmd.tag), (offset, tag));
    assert_eq!(page[offset / 8], 0);
    let mut raw = page.map(u64::to_ne_bytes);
    raw.as_flattened_mut()[at].copy_from_slice(&cmd.tag.to_le_bytes());
    *page = raw.map(u64::from_ne_bytes);
}

fn replay(jobs: usize, depth: usize, total_bytes: usize, groups: usize, split: usize) {
    let mut ch = TestChannel::new(jobs, depth);
    ch.check_leaves();
    let initial = ch.image.clone();
    let mut ring = [0u64; 512];
    let (mut payload, mut kicks, mut crossings) = (0, 0, 0);
    for first in (0..jobs).step_by(depth) {
        let end = (first + depth).min(jobs);
        let lanes = end - first;
        let previous = ch.shadow.clone();
        assert!(ch.image[..5] == initial[..5]);
        for lane in 0..lanes {
            ring[(first + lane) % 512] = (0x0000_8880_4020_3000u64 + (lane * 256) as u64).to_le();
        }
        assert!(ch.image[5] == ring, "wrong ring history at {first}");
        for lane in 0..depth {
            assert!(
                ch.image[6][lane * 32 + 17..(lane + 1) * 32]
                    .iter()
                    .all(|w| *w == 0)
            );
        }
        assert!(ch.image[6][depth * 32..].iter().all(|w| *w == 0));
        assert!(ch.image[7][depth * 2..].iter().all(|w| *w == 0));
        for lane in depth..8 {
            assert!(ch.image[8 + lane] == [0; 512] && ch.image[16 + lane] == [0; 512]);
        }
        let bytes: usize = (0..lanes).map(|lane| ch.execute_lane(first, lane)).sum();
        if first % 512 + lanes > 512 {
            crossings += 1;
            // Both fragments belong to one kick, including the entry at 0.
            ch.corrupt(end, 2, 5, 511, 42);
            ch.corrupt(end, 2, 5, 0, 2);
            ch.reject(first.next_multiple_of(512), 2);
        }
        if first == 512 || first == 1024 {
            ch.reject(end - 512, 2);
            ch.corrupt(end, 2, 7, 0, 9);
        }
        if lanes < depth {
            assert_eq!((jobs, depth, first, lanes), (1040, 7, 1036, 4));
            ch.reject(first + depth, 2);
            ch.reject(end - 1, 2);
            ch.corrupt(end, 2, 7, 2 * (lanes - 1), 0);
            // Lanes 4..6 still belong to jobs 1033..1035. Their release
            // pairs, packets, inputs and outputs must remain verifiable.
            for lane in lanes..depth {
                let tag = TAG + (first - depth + lane) as u32;
                assert_eq!(u64::from_le(ch.image[7][2 * lane]), u64::from(tag));
                assert_eq!(u64::from_le(ch.image[7][2 * lane + 1]), u64::from(!tag));
                ch.corrupt(end, 2, 6, 32 * lane + 7, 0);
                ch.corrupt(end, 2, 7, 2 * lane, 0);
                ch.corrupt(end, 2, 8 + lane, 0, 0);
                ch.corrupt(end, 2, 16 + lane, 511, 63);
            }
            assert!(ch.local[5..8] == previous[5..8]);
        }
        assert_eq!(ch.call(end, 2), bytes as i32);
        assert!(ch.shadow == ch.local, "shadow mismatch after {end} jobs");
        if lanes < depth {
            assert!(
                ch.shadow[5..8] == previous[5..8],
                "last three lanes were overwritten"
            );
        }
        kicks += 1;
        payload += bytes;
    }
    assert_eq!((payload, kicks, crossings), (total_bytes, groups, split));
    let final_image = ch.image.clone();
    for _ in 0..2 {
        assert_eq!(ch.call(jobs, 3), 0);
        assert!(ch.image == final_image && ch.shadow == ch.local);
    }
    ch.corrupt(jobs, 3, 7, 0, 0);
    ch.corrupt(jobs, 3, 16, 511, 63);
}

#[test]
fn two_full_pages_one_kick() {
    replay(2, 2, 8192, 1, 0);
}

#[test]
fn sixteen_byte_counts_in_two_groups() {
    replay(16, 8, 20_465, 2, 0);
}

#[test]
fn two_aligned_ring_wraps() {
    replay(1040, 8, 1_330_225, 130, 0);
}

#[test]
fn two_split_groups_then_four_new_and_three_retained_lanes() {
    replay(1040, 7, 1_330_225, 149, 2);
}

#[test]
fn incomplete_late_lane_stale_pairs_and_skips_cannot_commit_earlier_lanes() {
    let mut ch = TestChannel::new(16, 8);
    for lane in 0..7 {
        ch.execute_lane(0, lane);
    }
    ch.reject(7, 2);
    ch.reject(8, 2);
    ch.reject(16, 2);
    ch.reject(8, 3);
    ch.execute_lane(0, 7);
    let old = ch.image[7];
    ch.corrupt(8, 2, 23, 511, 63);
    ch.corrupt(8, 2, 15, 0, 0);
    assert!(ch.call(8, 2) > 0);
    assert!(ch.shadow == ch.local);
    ch.reject(8, 2); // a replay cannot consume the prepared second group
    for lane in 0..8 {
        ch.execute_lane(8, lane);
    }
    let current = ch.image[7];
    for (i, &stale) in old[..16].iter().enumerate() {
        ch.image[7][i] = stale;
        ch.reject(16, 2);
        ch.image[7][i] = current[i];
    }
    ch.image[7].swap(0, 14);
    ch.reject(16, 2);
    ch.image[7] = current;
    assert!(ch.call(16, 2) > 0);
    assert!(ch.shadow == ch.local);
}

#[test]
fn substituted_lanes_padding_and_unmapped_pages_are_rejected() {
    let mut ch = TestChannel::new(2, 2);
    for (page, word) in [
        (0, 0),
        (1, 2),
        (2, 2),
        (3, 3),
        (4, 0),
        (4, 11),
        (4, 18),
        (4, 19),
        (5, 2),
        (5, 511),
        (6, 17),
        (6, 63),
        (6, 64),
        (6, 511),
        (7, 4),
        (7, 511),
        (10, 0),
        (15, 511),
        (18, 0),
        (23, 511),
    ] {
        ch.corrupt(0, 0, page, word, 0);
    }
    ch.execute_lane(0, 0);
    ch.execute_lane(0, 1);
    for (page, a, b) in [
        (4, 7, 13),
        (4, 9, 15),
        (4, 11, 17),
        (5, 0, 1),
        (6, 2, 34),
        (6, 3, 35),
        (7, 1, 3),
    ] {
        assert_ne!(ch.image[page][a], ch.image[page][b]);
        ch.image[page].swap(a, b);
        ch.reject(2, 2);
        ch.image[page].swap(a, b);
    }
    for page in [8, 16] {
        ch.image.swap(page, page + 1);
        ch.reject(2, 2);
        ch.image.swap(page, page + 1);
    }
    for word in 0..64 {
        ch.corrupt(2, 2, 6, word, 0);
        ch.corrupt(2, 2, 6, word, 32);
    }
    ch.corrupt(2, 2, 7, 3, 32);
    ch.corrupt(2, 2, 5, 511, 0);
    ch.corrupt(2, 2, 23, 511, 0);
    assert_eq!(ch.call(2, 2), 8192);
    assert!(ch.shadow == ch.local);
}

#[test]
fn bad_profiles_counts_aliases_and_overflow_have_no_side_effects() {
    let mut ch = TestChannel::new(2, 2);
    ch.execute_lane(0, 0);
    ch.execute_lane(0, 1);
    for (done, mode) in [
        (0, 2),
        (0, 3),
        (1, 2),
        (2, 1),
        (2, 0),
        (3, 2),
        (2, 4),
        (u32::MAX as usize, 2),
    ] {
        ch.reject(done, mode);
    }
    let good = ch.image.clone();
    let shadow = ch.shadow.clone();
    let len = size_of::<Batch>();
    let cpu = ch.image.as_mut_ptr().cast::<u8>();
    let out = ch.shadow[1..9].as_mut_ptr().cast::<u8>();
    for (bytes, dma, tag, pa, jobs, depth, ptr) in [
        (len, BASE, TAG, LOCAL, 2, 2, core::ptr::null_mut()),
        (len, BASE, TAG, LOCAL, 2, 2, cpu),
        (len, BASE, TAG, LOCAL, 2, 2, cpu.wrapping_add(len - 8192)),
        (len - 1, BASE, TAG, LOCAL, 2, 2, out),
        (len, BASE, 0, LOCAL, 2, 2, out),
        (len, BASE, u32::MAX, LOCAL, 2, 2, out),
        (len, (1 << 47) - 11 * 4096, TAG, LOCAL, 2, 2, out),
        (len, BASE, TAG, (1 << 37) - 4096, 2, 2, out),
        (len, BASE, TAG, LOCAL + 1, 2, 2, out),
        (len, BASE, TAG, LOCAL, 2, 0, out),
        (len, BASE, TAG, LOCAL, 2, 1, out),
        (len, BASE, TAG, LOCAL, 2, 7, out),
        (len, BASE, TAG, LOCAL, 16, 2, out),
        (len, BASE, TAG, LOCAL, 1040, 9, out),
    ] {
        // SAFETY: the negative alias probes are raw pointers into the
        // owned image. They must be rejected before creating any slices.
        let rc =
            unsafe { gcl_ce_batch(cpu, bytes, dma, MASK, tag, pa, jobs, depth, 2, 2, ptr, 21) };
        assert_eq!(rc, -22);
        assert!(ch.image == good && ch.shadow == shadow);
    }
}
