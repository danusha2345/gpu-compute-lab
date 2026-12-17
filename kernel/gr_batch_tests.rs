// SPDX-License-Identifier: GPL-2.0-only
//! Exercise only private CPU allocations. No DMA, MMIO or channel operations.
use super::*;

const DMA: u64 = 0x47ab_cdef_0000;
const MASK: u64 = (1 << 47) - 1;
const CTX: u64 = DMA + 56 * 4096;
const TAG: u32 = 0x9c31_0086;

struct Fixture {
    buf: Vec<u64>,
    jobs: u32,
    depth: u32,
    crc: u32,
}

impl Fixture {
    fn new(jobs: u32, depth: u32) -> Self {
        Self {
            buf: vec![u64::MAX; (14 + 6 * (depth as usize - 1)) * 512],
            jobs,
            depth,
            crc: 0,
        }
    }

    fn call(&mut self, mode: u32, first: u32) -> i32 {
        let digest = if mode == 5 {
            &raw mut self.crc
        } else {
            core::ptr::null_mut()
        };
        // SAFETY: private aligned storage with simulated DMA addresses.
        unsafe {
            gcl_gr_batch(
                self.buf.as_mut_ptr().cast(),
                self.buf.len() * 8,
                DMA,
                MASK,
                mode,
                first,
                self.jobs,
                self.depth,
                CTX,
                digest,
            )
        }
    }

    fn word(&self, page: usize, k: usize) -> u32 {
        (u64::from_le(self.buf[page * 512 + k / 2]) >> (32 * (k % 2))) as u32
    }

    // Use independent 64-bit arithmetic for results and verify private
    // arguments, guards, permissions and the active slot's push address.
    fn finish_lane(&mut self, seq: u32) {
        let lane = (seq % self.depth) as usize;
        let push = if lane == 0 { 6 } else { 14 + (lane - 1) * 6 };
        let cb = if lane == 0 { 11 } else { push + 4 };
        let va = 0x4020_0000 + ((lane as u32) << 17);
        let reg = [3, 5, 7, 9, 14, 16];
        for (off, k) in reg.into_iter().enumerate() {
            let slot = 32 * lane + k;
            let physical = [push, push + 1, push + 2, push + 3, cb, cb + 1][off];
            let flag = if off % 2 == 0 { 0xcd } else { 0x8d };
            let expected = 0x0600_0000_0000_0000 | ((DMA + physical as u64 * 4096) >> 4) | flag;
            assert_eq!(u64::from_le(self.buf[4 * 512 + slot]), expected);
            assert_eq!(self.buf[4 * 512 + slot + 1], 0);
        }
        let count = [1, 127, 128, 129, 1023, 1024, 65, 257][(seq % 8) as usize];
        let base = (0xffff_fffe + u64::from(seq) * 0x10001) as u32;
        assert_eq!(self.word(push, 9), 0x8040_2100 + lane as u32 * 512);
        assert_eq!(self.word(push + 1, 0), 0);
        assert_eq!(self.word(cb, 88), va + 0x7000);
        assert_eq!(self.word(cb, 90), va + 0x9000);
        assert_eq!(self.word(cb, 92), count as u32);
        assert_eq!(self.word(cb, 93), base);
        assert_eq!(self.word(cb + 1, 24), va + 0x5000);
        assert_eq!(self.word(cb + 1, 26), TAG + seq);
        assert_eq!(self.word(cb + 1, 32), va + 0xe000);
        assert_eq!(self.word(cb + 1, 48), 0x4020_b000);
        let seed = (u64::from(seq) * 0x9e37_79b9) as u32;
        for i in 0..1024 {
            let x = (i as u64 * 0x94d0_49bb) as u32 ^ 0x81ff_23ab ^ seed;
            assert_eq!(self.word(push + 2, i), x);
            if i < count {
                let y =
                    ((u64::from(x) * 1664525 + 1013904223) ^ (u64::from(base) + i as u64)) as u32;
                assert_eq!(self.word(push + 3, i), !y);
                self.buf[(push + 3) * 512 + i / 2] ^=
                    (u64::from(u32::MAX) << (32 * (i % 2))).to_le();
                assert_eq!(self.word(push + 3, i), y);
            } else {
                assert_eq!(self.word(push + 3, i), x ^ (TAG + seq));
            }
        }
        self.buf[(push + 1) * 512] = u64::from(TAG + seq).to_le();
    }
}

#[test]
fn all_profiles_reverse_completion_and_crc_across_wrap() {
    for (jobs, depth, expected) in [
        (2, 2, 0xc778_18e8),
        (16, 4, 0xa7d3_0154),
        (519, 7, 0xce2a_3de1),
        (519, 8, 0xce2a_3de1),
    ] {
        let mut f = Fixture::new(jobs, depth);
        let mut ring = [0; 512];
        for first in (0..jobs).step_by(depth as usize) {
            assert_eq!(f.call(if first == 0 { 1 } else { 4 }, first), 0);
            assert_eq!(f.call(0, first), 0);
            let end = (first + depth).min(jobs);
            for seq in first..end {
                let lane = seq - first;
                ring[seq as usize % 512] =
                    (0x0000_3080_4020_3000u64 + (u64::from(lane) << 17)).to_le();
            }
            assert_eq!(&f.buf[5 * 512..6 * 512], &ring);
            for seq in (first..end).rev() {
                f.finish_lane(seq);
                if seq > first {
                    let crc = f.crc;
                    assert_eq!(f.call(5, first), MISMATCH);
                    assert_eq!(f.crc, crc);
                }
            }
            let done = f.buf.clone();
            assert_eq!(f.call(2, first), 0);
            assert_eq!(f.call(3, first), -1);
            assert_eq!(f.call(5, first), 0);
            assert_eq!(f.buf, done);
            if end == jobs && end - first < depth {
                let unused = 14 + 6 * (end - first - 1) as usize;
                assert!(f.buf[unused * 512..].iter().all(|&q| q == 0));
                f.buf[unused * 512] = 1u64.to_le();
                assert_eq!(f.call(2, first), MISMATCH);
                assert_eq!(f.call(3, first), (unused * 4096) as i32);
            }
        }
        assert_eq!(f.crc, expected);
    }
}

#[test]
fn guard_mutations_and_cross_lane_aliases_block_reuse_without_repairs() {
    let mut f = Fixture::new(16, 4);
    assert_eq!(f.call(1, 0), 0);
    for seq in 0..4 {
        f.finish_lane(seq);
    }
    assert_eq!(f.call(5, 0), 0);
    let digest = f.crc;
    let done = f.buf.clone();
    for page in 0..32 {
        // Both page boundaries, plus the middle padding/header area.
        for off in [0, 1, 192, 4095] {
            let at = page * 4096 + off;
            f.buf[at / 8] ^= (1u64 << (8 * (at % 8))).to_le();
            let bad = f.buf.clone();
            assert_eq!(f.call(2, 0), MISMATCH);
            assert_eq!(f.call(3, 0), at as i32);
            assert_eq!(f.call(4, 4), MISMATCH);
            assert_eq!(f.call(5, 0), MISMATCH);
            assert_eq!(f.crc, digest);
            assert_eq!(f.buf, bad);
            f.buf.copy_from_slice(&done);
        }
    }
    for (dst, src) in [
        (4 * 512 + 41, 4 * 512 + 9),    // DST redirected to lane zero
        (5 * 512 + 1, 5 * 512),         // stale GPFIFO
        (14 * 512 + 4, 6 * 512 + 4),    // push references old QMD
        (15 * 512, 7 * 512),            // stale release
        (17 * 512, 9 * 512),            // stale data with valid release
        (18 * 512 + 44, 11 * 512 + 44), // CB redirects SRC
        (19 * 512 + 12, 12 * 512 + 12), // QMD redirects RELEASE0
    ] {
        f.buf[dst] = f.buf[src];
        let bad = f.buf.clone();
        assert_eq!(f.call(4, 4), MISMATCH);
        assert_eq!(f.call(5, 0), MISMATCH);
        assert_eq!(f.crc, digest);
        assert_eq!(f.buf, bad);
        f.buf.copy_from_slice(&done);
    }
    assert_eq!(f.call(4, 8), MISMATCH);
    assert_eq!(f.buf, done);
    assert_eq!(f.call(4, 4), 0);
    let fresh = f.buf.clone();
    assert_eq!(f.call(4, 4), MISMATCH);
    assert_eq!(f.buf, fresh);
}

#[test]
fn invalid_requests_are_rejected_before_access_or_writes() {
    let mut f = Fixture::new(519, 8);
    let prev = f.buf.clone();
    for (mode, first) in [
        (1, 8),
        (0, 1),
        (2, 6),
        (4, 0),
        (3, 520),
        (6, 0),
        (5, u32::MAX),
    ] {
        assert_eq!(f.call(mode, first), INVALID);
    }
    let len = f.buf.len() * 8;
    let p: *mut u8 = f.buf.as_mut_ptr().cast();
    let null = core::ptr::null_mut();
    let mut digest = 1234;
    for (length, dma, mask, jobs, depth, ctx, mode, crc) in [
        (len - 4096, DMA, MASK, 519, 8, CTX, 1, null),
        (len, DMA + 1, MASK, 519, 8, CTX, 1, null),
        (len, DMA, MASK - 1, 519, 8, CTX, 1, null),
        (len, DMA, MASK, 519, 8, DMA + len as u64 - PAGE, 1, null),
        (len, DMA, MASK, 519, 8, CTX + 1, 1, null),
        (len, DMA, MASK, 519, 8, MASK + 1, 1, null),
        (len, MASK + 1 - PAGE, MASK, 519, 8, CTX, 1, null),
        (len, DMA, MASK, 519, 8, 0, 1, null),
        (len, DMA, MASK, 519, 8, CTX, 1, &raw mut digest),
        (len, DMA, MASK, 519, 8, CTX, 5, null),
        (len, DMA, MASK, 519, 8, CTX, 5, p.cast()),
        (
            len,
            DMA,
            MASK,
            519,
            8,
            CTX,
            5,
            p.wrapping_add(len - 4).cast(),
        ),
        (len, DMA, MASK, 520, 8, CTX, 1, null),
        (len, DMA, MASK, 519, 0, CTX, 1, null),
        (len, DMA, MASK, 519, 9, CTX, 1, null),
    ] {
        // SAFETY: deliberately invalid parameter combinations must be
        // rejected without dereferencing any addresses.
        let rc = unsafe { gcl_gr_batch(p, length, dma, mask, mode, 0, jobs, depth, ctx, crc) };
        assert_eq!(rc, INVALID);
        assert_eq!(f.buf, prev);
        assert_eq!(digest, 1234);
    }
}
