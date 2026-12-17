// SPDX-License-Identifier: GPL-2.0-only
//! CPU replay of multi-page C56F/C7B5 commands. The emulator walks emitted
//! PTEs; a separate byte oracle gathers each lane in the specified order.
use super::*;
use core::mem::size_of_val;
use stream::workload::Span;

const K: usize = 4096;
const SYS: u64 = 0x1234_5670_0000;
const MASK: u64 = (1 << 47) - 1;
const LOCAL: u64 = 0x5_2300_0000;
const BASE_VA: u64 = 0x80_4020_0000;
const TAG: u32 = 0x1234_5678;
type Block = [u64; 512];

#[derive(Clone, Copy)]
struct Layout {
    step: usize,
    jobs: usize,
    depth: usize,
    width: usize,
}

impl Layout {
    fn new(step: usize) -> Self {
        let (jobs, depth, width) = match step {
            25 => (2, 2, 2),
            26 => (16, 4, 2),
            27 | 29 => (128, 4, 16),
            28 => (1040, 3, 16),
            30 => (4, 2, 2),
            31 => (16, 2, 2),
            32 => (1040, 2, 2),
            _ => panic!("unsupported test profile"),
        };
        Self {
            step,
            jobs,
            depth,
            width,
        }
    }

    fn frame(self, lane: usize, page: usize) -> usize {
        if matches!(self.step, 28 | 29) {
            page * self.depth + lane
        } else {
            lane * self.width + page
        }
    }

    fn leaves(self, lane: usize) -> [usize; 3] {
        let step = self.width + 1;
        let src = 7 + 3 * lane * step;
        [src, src + step, src + 2 * step]
    }

    // Independent of the actual page tables. The last lane also has
    // a trailing guard, so exact-end transfers must not fetch a next page.
    fn tables(self) -> Vec<Block> {
        let mut pages = vec![[0; 512]; 5];
        for (i, slot) in [0, 2, 2, 3].into_iter().enumerate() {
            pages[i][slot] = (((SYS + (i as u64 + 1) * 4096) >> 4) | 0x0c).to_le();
        }
        let mut map = |leaf: usize, pa: u64, flags: u64| {
            pages[4][leaf] = (0x0600_0000_0000_0000 | (pa >> 4) | flags).to_le();
        };
        map(1, SYS + 5 * 4096, 0xcd);
        map(3, SYS + 6 * 4096, 0xcd);
        map(5, SYS + 7 * 4096, 0x8d);
        for lane in 0..self.depth {
            let [src, dst, mid] = self.leaves(lane);
            for p in 0..self.width {
                let offset = self.frame(lane, p) as u64 * 4096;
                map(src + p, SYS + 8 * 4096 + offset, 0xcd);
                map(
                    dst + p,
                    SYS + ((8 + self.depth * self.width) * K) as u64 + offset,
                    0x8d,
                );
                map(mid + p, LOCAL + offset, 0x89);
            }
        }
        pages
    }

    fn gather(self, memory: &[u8], lane: usize) -> Vec<u8> {
        let mut result = Vec::with_capacity(self.width * K);
        for p in 0..self.width {
            let at = self.frame(lane, p) * K;
            result.extend_from_slice(&memory[at..at + K]);
        }
        result
    }
}

fn bytes(pages: &[Block]) -> &[u8] {
    // SAFETY: initialized arrays of u64 have no padding.
    unsafe { core::slice::from_raw_parts(pages.as_ptr().cast(), size_of_val(pages)) }
}

fn bytes_mut(pages: &mut [Block]) -> &mut [u8] {
    // SAFETY: exclusively borrowed initialized pages. All u64 bit patterns are valid.
    unsafe { core::slice::from_raw_parts_mut(pages.as_mut_ptr().cast(), size_of_val(pages)) }
}

struct Cmd {
    src: u64,
    dst: u64,
    len: usize,
    sem: u64,
    tag: u32,
}

fn decode(raw: &[u8]) -> Cmd {
    assert_eq!(raw.len(), 68);
    let w: [u32; 17] =
        core::array::from_fn(|i| u32::from_le_bytes(raw[4 * i..4 * i + 4].try_into().unwrap()));
    assert_eq!(&w[..3], &[0x2001_8000, 0xc7b5, 0x2004_8100]);
    assert_eq!(w[7], 0x2001_8106);
    assert_eq!(&w[9..12], &[0x2001_80c0, 0x186, 0x2003_8090]);
    assert_eq!(&w[15..], &[0x2001_80c0, 12]);
    let addr = |i: usize| (u64::from(w[i]) << 32) | u64::from(w[i + 1]);
    Cmd {
        src: addr(3),
        dst: addr(5),
        len: w[8] as usize,
        sem: addr(12),
        tag: w[14],
    }
}

struct Replay {
    cfg: Layout,
    image: Vec<Block>,
    local: Vec<u8>,
    shadow: Vec<u8>,
}

impl Replay {
    fn new(step: usize) -> Self {
        let cfg = Layout::new(step);
        let d = cfg.depth * cfg.width;
        // Guard the physical shadow on both sides. Every page begins
        // with different bytes, including those outside the copy range.
        let local: Vec<u8> = (0..(d + 2) * K)
            .map(|i| (i * 37 + i / K * 13) as u8)
            .collect();
        let mut r = Self {
            cfg,
            image: vec![[u64::MAX; 512]; 8 + 2 * d + usize::from(step >= 30)],
            shadow: local.clone(),
            local,
        };
        assert_eq!(r.call(0, 1), 0);
        assert!(r.image[..5] == cfg.tables());
        let before = r.image.clone();
        assert_eq!(r.call(0, 0), 0);
        assert!(r.image == before && r.shadow == r.local);
        r
    }

    fn call(&mut self, done: usize, mode: u32) -> i32 {
        let cfg = self.cfg;
        let shadow = if mode == 2 {
            self.shadow[K..].as_mut_ptr()
        } else {
            core::ptr::null_mut()
        };
        // SAFETY: emulation is quiescent and both allocations are CPU-exclusive.
        unsafe {
            gcl_ce_batch(
                self.image.as_mut_ptr().cast(),
                self.image.len() * K,
                SYS,
                MASK,
                TAG,
                LOCAL,
                cfg.jobs as u32,
                cfg.depth as u32,
                done as u32,
                mode,
                shadow,
                cfg.step as u32,
            )
        }
    }

    fn reject(&mut self, done: usize, mode: u32) {
        let (image, shadow) = (self.image.clone(), self.shadow.clone());
        assert!(
            self.call(done, mode) < 0,
            "accepted step {} done={done} mode={mode}",
            self.cfg.step
        );
        assert!(
            self.image == image && self.shadow == shadow,
            "non-atomic rejection"
        );
    }

    fn corrupt(&mut self, done: usize, mode: u32, page: usize, index: usize, bit: u32) {
        self.image[page][index] ^= (1u64 << bit).to_le();
        self.reject(done, mode);
        self.image[page][index] ^= (1u64 << bit).to_le();
    }

    // Resolve only into the two emulated arrays. Addresses in the PTE
    // never become CPU pointers. Verify the aperture and access bits.
    fn translate(&self, va: u64, flags: u64) -> usize {
        let relative = va.checked_sub(BASE_VA).unwrap() as usize;
        let pte = u64::from_le(self.image[4][relative / K]);
        assert_eq!(pte & 0xff00_0000_0000_00ff, 0x0600_0000_0000_0000 | flags);
        let pa = (pte & 0x00ff_ffff_ffff_ff00) << 4;
        let frame = if flags == 0x89 {
            let offset = pa.checked_sub(LOCAL).unwrap() as usize;
            assert!(offset < self.local.len() - 2 * K);
            K + offset
        } else {
            let offset = pa.checked_sub(SYS).unwrap() as usize;
            assert!(offset < self.image.len() * K);
            offset
        };
        frame + relative % K
    }

    fn commands(&self, seq: usize) -> [Cmd; 2] {
        let slot = self.translate(BASE_VA + 4096 + (seq % 512 * 8) as u64, 0xcd);
        let sys = bytes(&self.image);
        let entry = u64::from_le_bytes(sys[slot..slot + 8].try_into().unwrap());
        assert_eq!(entry >> 40, 34 << 2);
        let push = self.translate(entry & ((1 << 40) - 1), 0xcd);
        assert_eq!(push, 6 * K + seq % self.cfg.depth * 256);
        [
            decode(&sys[push..push + 68]),
            decode(&sys[push + 68..push + 136]),
        ]
    }

    fn copy(&mut self, command: &Cmd, upload: bool) {
        // Re-walk both sides whenever either address crosses its boundary.
        let mut pos = 0;
        while pos < command.len {
            let src = self.translate(command.src + pos as u64, if upload { 0xcd } else { 0x89 });
            let dst = self.translate(command.dst + pos as u64, if upload { 0x89 } else { 0x8d });
            let size = (command.len - pos).min(K - src % K).min(K - dst % K);
            if upload {
                self.local[dst..dst + size].copy_from_slice(&bytes(&self.image)[src..src + size]);
            } else {
                bytes_mut(&mut self.image)[dst..dst + size]
                    .copy_from_slice(&self.local[src..src + size]);
            }
            pos += size;
        }
        let sem = self.translate(command.sem, 0x8d);
        let word = &mut bytes_mut(&mut self.image)[sem..sem + 4];
        assert_eq!(word, &[0; 4]);
        word.copy_from_slice(&command.tag.to_le_bytes());
    }

    fn destination(&self, seq: usize) -> Vec<u8> {
        // Independent of the actual leaf. Odd groups send only the first
        // page of lane zero to the spare. The following page stays at 13.
        if self.cfg.step >= 30 && seq % 4 == 2 {
            return bytes(&[self.image[16], self.image[13]]).to_vec();
        }
        let d = self.cfg.depth * self.cfg.width;
        self.cfg
            .gather(bytes(&self.image[8 + d..]), seq % self.cfg.depth)
    }

    fn switch_leaf(&mut self, done: usize) {
        let mut plan = [u64::MAX; 4];
        let old = u64::from_le(self.image[4][10]);
        let ack = (done / 2 - 1) as u32;
        // SAFETY: the four outputs are private and separate from the image.
        let rc = unsafe {
            tlb::gcl_ce_tlb_plan(
                SYS,
                old,
                self.cfg.step as u32,
                done as u32,
                ack,
                plan.as_mut_ptr(),
            )
        };
        assert_eq!(rc, 0);
        assert_eq!(plan[1] & 15, 2);
        assert_eq!((plan[2] << 40) | ((plan[1] & !15) << 8), SYS);
        assert_eq!(plan[3], 0x8000_0001);
        assert_ne!(plan[0], old);
        self.image[4][10] = plan[0].to_le();
        // Simulate the owner's completed invalidation before the next PUT.
        let before = self.image.clone();
        assert_eq!(self.call(done, 4), 0);
        assert!(self.image == before && self.shadow == self.local);
    }

    fn execute(&mut self, seq: usize, crosses: &mut [usize; 3]) -> usize {
        let cfg = self.cfg;
        let lane = seq % cfg.depth;
        let [up, down] = self.commands(seq);
        let span = Span::wide(cfg.step, seq).unwrap();
        let [src, dst, mid] = cfg.leaves(lane);
        let va = |p: usize, off: usize| BASE_VA + (p * K + off) as u64;
        assert_eq!(
            (up.src, up.dst, up.len),
            (va(src, span.src), va(mid, span.mid), span.len)
        );
        assert_eq!(
            (down.src, down.dst, down.len),
            (up.dst, va(dst, span.dst), span.len)
        );
        let tag = TAG + seq as u32;
        assert_eq!((up.sem, up.tag), (va(5, 16 * lane + 8), !tag));
        assert_eq!((down.sem, down.tag), (va(5, 16 * lane), tag));
        for (i, at) in [up.src, up.dst, down.dst].into_iter().enumerate() {
            crosses[i] += usize::from(at / 4096 != (at + up.len as u64 - 1) / 4096);
        }
        let d = cfg.depth * cfg.width;
        let input = cfg.gather(bytes(&self.image[8..8 + d]), lane);
        let mut expected = self.destination(seq);
        let mut video = cfg.gather(&self.local[K..], lane);
        let payload = &input[span.src..span.src + span.len];
        expected[span.dst..span.dst + span.len].copy_from_slice(payload);
        video[span.mid..span.mid + span.len].copy_from_slice(payload);
        self.copy(&up, true);
        assert!(
            cfg.gather(&self.local[K..], lane) == video,
            "VRAM span mismatch at {seq}"
        );
        self.copy(&down, false);
        assert!(
            self.destination(seq) == expected,
            "SYS span mismatch at {seq}"
        );
        span.len
    }
}

fn replay(step: usize, expected: usize, groups: usize, splits: usize, crossings: [usize; 3]) {
    let mut r = Replay::new(step);
    let cfg = r.cfg;
    let tables = cfg.tables();
    let mut ring = [0u64; 512];
    let (mut payload, mut kicks, mut split, mut crosses) = (0, 0, 0, [0; 3]);
    for first in (0..cfg.jobs).step_by(cfg.depth) {
        let end = (first + cfg.depth).min(cfg.jobs);
        assert!(r.image[..5] == tables);
        for seq in first..end {
            ring[seq % 512] = (0x0000_8880_4020_3000u64 + ((seq - first) * 256) as u64).to_le();
        }
        assert!(r.image[5] == ring, "bad ring history at {first}");
        let total: usize = (first..end).map(|seq| r.execute(seq, &mut crosses)).sum();
        let boundary = first.next_multiple_of(512);
        if first < boundary && boundary < end {
            split += 1;
            r.reject(boundary, 2);
            r.corrupt(end, 2, 5, 511, 42);
            r.corrupt(end, 2, 5, 0, 2);
        }
        if end - first < cfg.depth {
            assert_eq!((step, first, end), (28, 1038, 1040));
            let d = cfg.depth * cfg.width;
            r.reject(end - 1, 2);
            r.reject(end + 1, 2);
            // Lane two still holds job 1037. Check every retained page,
            // including the nonadjacent trailing frame of every stripe.
            for p in 0..cfg.width {
                let j = cfg.frame(2, p);
                let off = K + j * K;
                assert!(r.local[off..off + K] == r.shadow[off..off + K]);
                r.corrupt(end, 2, 8 + d + j, 511, 63);
            }
            r.corrupt(end, 2, 7, 4, 0);
            r.corrupt(end, 2, 7, 5, 0);
        }
        assert_eq!(r.call(end, 2), total as i32);
        assert!(
            r.shadow == r.local,
            "wrong physical shadow after {end} jobs"
        );
        payload += total;
        kicks += 1;
    }
    assert_eq!(
        (payload, kicks, split, crosses),
        (expected, groups, splits, crossings)
    );
    let sealed = r.image.clone();
    assert_eq!(r.call(cfg.jobs, 3), 0);
    assert!(r.image == sealed && r.shadow == r.local);
    r.corrupt(cfg.jobs, 3, r.image.len() - 1, 511, 63);
}

#[test]
fn two_4097_byte_jobs_cover_unaligned_pages_and_exact_end() {
    replay(25, 8194, 1, 0, [2; 3]);
}

#[test]
fn sixteen_edge_lengths_cross_different_numbers_of_boundaries() {
    replay(26, 24565, 4, 0, [15, 14, 13]);
}

#[test]
fn contiguous_and_striped_64k_copy_the_same_payload() {
    for step in [27, 29] {
        replay(step, 8_388_608, 32, 0, [128; 3]);
    }
}

#[test]
fn scatter_handles_two_splits_and_retains_the_third_lane() {
    replay(28, 21_632_000, 347, 2, [1040; 3]);
}

#[test]
fn remaps_alternate_one_leaf_across_both_ring_wraps_and_preserve_retired_data() {
    for (step, jobs, swaps) in [(30, 4, 1), (31, 16, 7), (32, 1040, 519)] {
        let mut r = Replay::new(step);
        assert_eq!(r.image.len(), 17);
        let mut tables = r.cfg.tables();
        let mut previous = [0; 512];
        let mut ring = [0; 512];
        let mut crosses = [0; 3];
        let mut changes = 0;
        for first in (0..jobs).step_by(2) {
            let (active, retired) = if first % 4 == 0 { (12, 16) } else { (16, 12) };
            // Mode 2 has prepared data but must never edit a published PTE.
            assert!(r.image[..5] == tables && r.image[retired] == previous);
            assert!(r.image[7] == [0; 512]);
            assert!(r.image[active] == r.image[8].map(|v| !v));
            if first != 0 {
                r.reject(first, 4); // old leaf, including A after a full A-B-A
                r.switch_leaf(first);
                changes += 1;
            }
            tables[4][10] = (0x0600_0000_0000_008d | ((SYS + active as u64 * 4096) >> 4)).to_le();
            assert!(r.image[..5] == tables);
            for seq in first..first + 2 {
                ring[seq % 512] = (0x0000_8880_4020_3000u64 + (seq % 2 * 256) as u64).to_le();
            }
            assert!(r.image[5] == ring);
            for seq in first..first + 2 {
                assert_eq!(r.execute(seq, &mut crosses), 8192);
            }
            assert!(r.image[retired] == previous && r.image[active] == r.image[8]);
            previous = r.image[active];
            assert_eq!(r.call(first + 2, 2), 16384);
            assert!(r.shadow == r.local && r.image[..5] == tables);
        }
        assert_eq!((changes, crosses), (swaps, [jobs; 3]));
        r.reject(jobs, 4);
        let sealed = r.image.clone();
        assert_eq!(r.call(jobs, 3), 0);
        assert!(r.image == sealed && r.shadow == r.local);
        r.corrupt(jobs, 3, 12, 511, 63); // retired A
        r.corrupt(jobs, 3, 16, 0, 0); // active B
    }
}

#[test]
fn prepared_remap_rejects_bad_backing_releases_and_retired_bytes() {
    let mut r = Replay::new(31);
    let spare = r.image.pop().unwrap();
    r.reject(0, 1);
    r.image.push(spare);
    r.corrupt(0, 0, 16, 0, 0);
    r.reject(0, 4);
    let mut crosses = [0; 3];
    for first in [0, 2] {
        for seq in first..first + 2 {
            r.execute(seq, &mut crosses);
        }
        let releases = r.image[7];
        let done = first + 2;
        assert_eq!(r.call(done, 2), 16384);
        r.reject(done, 4);
        r.switch_leaf(done);
        let (retired, active) = if first == 0 { (12, 16) } else { (16, 12) };
        for page in [retired, active, 8, 13, 15] {
            r.corrupt(done, 4, page, 0, 0);
            r.corrupt(done, 4, page, 511, 63);
        }
        r.image[7] = releases;
        r.reject(done, 4);
        r.image[7].fill(0);
        r.reject(done + 1, 4);
        r.reject(done + 4, 4); // same physical leaf, wrong generation
        r.reject(done, 2);
        assert_eq!(r.call(done, 4), 0);
    }
}

#[test]
fn stale_translation_is_detected_with_correct_pte_and_all_four_releases() {
    let mut r = Replay::new(30);
    let mut crosses = [0; 3];
    r.execute(0, &mut crosses);
    r.execute(1, &mut crosses);
    assert_eq!(r.call(2, 2), 16384);
    let old = r.image[4][10];
    let retired = r.image[12];
    r.switch_leaf(2);
    let current = r.image[4][10];
    let pristine = r.image[16];
    let [up, down] = r.commands(2);
    r.copy(&up, true);
    // Let the emulated download see a stale translation. The CPU verifier
    // sees the correct new leaf and complete tags, just as on a stale TLB hit.
    r.image[4][10] = old;
    r.copy(&down, false);
    r.image[4][10] = current;
    r.execute(3, &mut crosses);
    assert!(r.image[12] == r.image[8] && r.image[12] != retired);
    assert!(r.image[16] == pristine && r.image[13] == r.image[9]);
    for lane in 0..2 {
        let tag = TAG + 2 + lane as u32;
        assert_eq!(u64::from_le(r.image[7][2 * lane]), u64::from(tag));
        assert_eq!(u64::from_le(r.image[7][2 * lane + 1]), u64::from(!tag));
    }
    r.reject(4, 2);
    r.image[16] = r.image[8]; // active output now correct, retired still corrupted
    r.reject(4, 2);
    r.image[12] = retired;
    assert_eq!(r.call(4, 2), 16384);
    assert!(r.shadow == r.local);
    assert_eq!(r.call(4, 3), 0);
}

#[test]
fn page_order_is_attested_even_when_commands_match() {
    let mut contiguous = Replay::new(27);
    let mut striped = Replay::new(29);
    assert!(contiguous.image[5..8] == striped.image[5..8]);
    assert!(contiguous.image[4] != striped.image[4]);
    core::mem::swap(&mut contiguous.image[4], &mut striped.image[4]);
    contiguous.reject(0, 0);
    striped.reject(0, 0);
    core::mem::swap(&mut contiguous.image[4], &mut striped.image[4]);
    for root in striped.cfg.leaves(0) {
        // A plausible but wrong physical page, a missing last PTE,
        // and a valid entry extending a mapping into the guard.
        striped.image[4].swap(root + 1, root + 2);
        striped.reject(0, 0);
        striped.image[4].swap(root + 1, root + 2);
        striped.corrupt(0, 0, 4, root + 15, 0);
        striped.image[4][root + 16] = striped.image[4][root + 15];
        striped.reject(0, 0);
        striped.image[4][root + 16] = 0;
    }
    assert_eq!(striped.call(0, 0), 0);
}

#[test]
fn torn_group_stale_completion_and_page_edge_corruption_leave_no_partial_commit() {
    let mut r = Replay::new(26);
    let mut crosses = [0; 3];
    for seq in 0..3 {
        r.execute(seq, &mut crosses);
    }
    r.reject(4, 2);
    r.execute(3, &mut crosses);
    let old = r.image[7];
    r.reject(8, 2);
    // At destination offset 4093 the third job ends at the boundary
    // and the fourth crosses it. Both guard bytes must also be checked.
    for lane in [2, 3] {
        for offset in [4092, 4093, 4095, 4096, 4099, 4100, 8191] {
            let j = r.cfg.frame(lane, offset / K);
            r.corrupt(4, 2, 16 + j, (offset % K) / 8, ((offset % 8) * 8) as u32);
        }
    }
    for (page, index) in [
        (6, 3 * 32 + 4),
        (6, 3 * 32 + 17),
        (7, 8),
        (5, 511),
        (8 + 7, 511),
    ] {
        r.corrupt(4, 2, page, index, 0);
    }
    assert_eq!(r.call(4, 2), 13);
    assert!(r.shadow == r.local);
    for seq in 4..8 {
        r.execute(seq, &mut crosses);
    }
    let current = r.image[7];
    r.image[7] = old;
    r.reject(8, 2);
    r.image[7] = current;
    r.reject(4, 2);
    assert_eq!(r.call(8, 2), 236);
    assert!(r.shadow == r.local);
}

#[test]
fn wrong_geometry_or_truncated_backing_rejected_before_publication() {
    let mut r = Replay::new(27);
    let image = r.image.clone();
    let len = r.image.len() * K;
    for (bytes, dma, pa, jobs, depth, step) in [
        (len - K, SYS, LOCAL, 128, 4, 27),
        (len, (1 << 47) - 4096 * 24, LOCAL, 128, 4, 27),
        (len, SYS, (1 << 37) - 4096 * 63, 128, 4, 27),
        (len, SYS, LOCAL, 127, 4, 27),
        (len, SYS, LOCAL, 128, 3, 27),
        (len, SYS, LOCAL, 128, 4, 28),
        (len, SYS, LOCAL, 128, 4, 30),
    ] {
        // SAFETY: all passed lengths fit the private allocation. Init
        // must reject invalid geometry before writing the first page.
        let rc = unsafe {
            gcl_ce_batch(
                r.image.as_mut_ptr().cast(),
                bytes,
                dma,
                MASK,
                TAG,
                pa,
                jobs,
                depth,
                0,
                1,
                core::ptr::null_mut(),
                step,
            )
        };
        assert!(rc < 0);
        assert!(r.image == image && r.shadow == r.local);
    }
}
