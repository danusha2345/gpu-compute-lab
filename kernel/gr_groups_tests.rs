// SPDX-License-Identifier: GPL-2.0-only
//! CPU replay of grouped, ordered resident programs. No GPU addresses are followed.
use super::*;

const DMA: u64 = 0x47ab_cdef_0000;
const DATA: u64 = 0x1_abcd_0000;

fn group(buf: &mut [u64], mode: u32, seq: u32, depth: u32, oracle: *const u32) -> i32 {
    // SAFETY: private CPU image with simulated disjoint DMA ranges. The oracle
    // is either an independent pair of pages or an explicitly rejected pointer.
    unsafe {
        gcl_series_group(
            buf.as_mut_ptr().cast(),
            size_of_val(buf),
            DMA,
            (1 << 47) - 1,
            mode,
            DMA + 64 * PAGE,
            seq,
            DATA,
            oracle,
            DATA + 2 * PAGE,
            3,
            depth,
        )
    }
}

fn layout(lane: usize) -> (usize, usize, usize, usize) {
    if lane == 0 {
        (6, 7, 11, 12)
    } else {
        let p = 15 + 4 * (lane - 1);
        (p, p + 1, p + 2, p + 3)
    }
}

// Evaluate the actual three-program cycle by closed form, independent of
// descriptor construction and the driver's verifier/interpreter.
fn reference(jobs: u32) -> [u32; 2048] {
    let mut pages = [[0u32; 1024]; 2];
    for i in 0..1024 {
        pages[0][i] = (i as u32).wrapping_mul(0x94d0_49bb) ^ 0x81ff_23ab;
        pages[1][i] = pages[0][i] ^ 0x9c31_0086;
    }
    for seq in 0..jobs as usize {
        for i in 0..129 {
            let x = pages[seq & 1][i];
            let index = (i as u32).wrapping_sub(2);
            let key = 0x5bad_f00d;
            pages[(seq & 1) ^ 1][i] = match seq % 3 {
                0 if x < key => (x ^ key).wrapping_shl(index),
                0 => (x ^ key).wrapping_shr(index),
                1 => x,
                _ => x.wrapping_add(index.wrapping_mul(255)),
            };
        }
    }
    if jobs == 519 {
        assert_eq!(crc32(&pages[0]), 0x549f_de87);
        assert_eq!(crc32(&pages[1]), 0xde76_89c5);
    }
    pages.as_flattened().try_into().unwrap()
}

#[test]
fn groups_rotate_operands_and_programs_across_wrap_and_short_tail() {
    replay(519);
}

#[test]
fn lengths_and_wrapped_ring() {
    for jobs in [1, 2, 3, 4, 5, 6, 7, 8, 9, 16, 511, 512, 513, 1031, 4096] {
        replay(jobs);
    }
}

fn replay(jobs: u32) {
    let group = |buf: &mut [u64], mode, seq, depth, expected| {
        if jobs == 519 {
            return group(buf, mode, seq, depth, expected);
        }
        // SAFETY: private aligned image and independent oracle, or a rejected pointer.
        unsafe {
            groups::gcl_series_range(
                buf.as_mut_ptr().cast(),
                size_of_val(buf),
                DMA,
                (1 << 47) - 1,
                mode,
                DMA + 64 * PAGE,
                seq,
                DATA,
                expected,
                DATA + 2 * PAGE,
                3,
                depth,
                jobs,
            )
        }
    };
    let oracle = reference(jobs);
    let none = core::ptr::null();
    for depth in [2u32, 4, 8] {
        let d = depth as usize;
        let mut buf = vec![0u64; (15 + 4 * (d - 1)) * 512];
        assert_eq!(group(&mut buf, 1, 0, depth, none), 0);
        let tables = buf[..5 * 512].to_vec();
        buf[14 * 512] = 123;
        let mut kicks = 0;
        for first in (0u32..jobs).step_by(d) {
            if first != 0 {
                assert_eq!(group(&mut buf, 4, first, depth, none), 0);
            }
            assert_eq!(group(&mut buf, 0, first, depth, none), 0);
            assert_eq!(buf[..5 * 512], tables);
            kicks += 1;
            let issued = (first + depth).min(jobs).min(512) as usize;
            assert!(buf[5 * 512 + issued..6 * 512].iter().all(|&x| x == 0));
            for lane in 0..d {
                let seq = first as usize + lane;
                let (push, signal, cb, qmd) = layout(lane);
                if seq >= jobs as usize {
                    assert!(buf[push * 512..(qmd + 1) * 512].iter().all(|&x| x == 0));
                    continue;
                }
                let entry = if lane == 0 {
                    0x0000_3080_4020_3000u64
                } else {
                    assert_eq!(u64::from_le(buf[push * 512]), 0x2001_2044);
                    0x0000_3880_4020_3000u64 + ((lane as u64) << 17)
                };
                assert_eq!(u64::from_le(buf[5 * 512 + seq % 512]), entry);
                let va = [0x80_4020_7000u64, 0x80_4020_9000];
                assert_eq!(u64::from_le(buf[cb * 512 + 44]), va[seq & 1]);
                assert_eq!(u64::from_le(buf[cb * 512 + 45]), va[(seq & 1) ^ 1]);
                assert_eq!(
                    u64::from_le(buf[cb * 512 + 47]),
                    0x80_4021_2000 + (seq % 3) as u64 * 8192
                );
                let tag = 0x9c31_0086 + seq as u64;
                assert_eq!(u64::from_le(buf[qmd * 512 + 13]) & 0xffff_ffff, tag);
                assert_eq!(buf[signal * 512], 0);
                buf[signal * 512] = tag.to_le();
            }
            if first + depth < jobs {
                assert_eq!(group(&mut buf, 2, first, depth, none), 0);
                continue;
            }
            assert_eq!(group(&mut buf, 2, first, depth, none), INVALID);
            let alias = buf.as_ptr().wrapping_add(8 * 512).cast();
            assert_eq!(group(&mut buf, 2, first, depth, alias), INVALID);
            for (i, &[lo, hi]) in oracle.as_chunks::<2>().0.iter().enumerate() {
                buf[8 * 512 + i] = (u64::from(lo) | (u64::from(hi) << 32)).to_le();
            }
            let expected = oracle.as_ptr();
            assert_eq!(group(&mut buf, 2, first, depth, expected), 0);
            assert_eq!(group(&mut buf, 3, first, depth, expected), -1);
            let idle = layout(d - 1).0;
            for k in [8 * 512, 10 * 512 - 1, idle * 512, buf.len() - 1] {
                buf[k] ^= 1u64.to_le();
                assert_eq!(group(&mut buf, 2, first, depth, expected), MISMATCH);
                buf[k] ^= 1u64.to_le();
            }
        }
        assert_eq!(kicks, (jobs as usize).div_ceil(d));
    }
}

#[test]
fn groups_reject_malformed_ranges_and_stale_slots_before_reuse() {
    let none = core::ptr::null();
    let mut buf = vec![0u64; 43 * 512];
    for depth in [0, 1, 3, 7, 9, u32::MAX] {
        assert_eq!(group(&mut buf, 1, 0, depth, none), INVALID);
    }
    assert_eq!(group(&mut buf[..43 * 512 - 1], 1, 0, 8, none), INVALID);
    for (mode, first) in [(1, 8), (4, 0), (4, 7), (0, 520), (4, u32::MAX)] {
        assert_eq!(group(&mut buf, mode, first, 8, none), INVALID);
    }
    assert_eq!(group(&mut buf, 1, 0, 8, none), 0);
    for lane in 0..8 {
        buf[layout(lane).1 * 512] = (0x9c31_0086u64 + lane as u64).to_le();
    }
    let original = buf.clone();
    for lane in 1..8 {
        let (push, signal, cb, qmd) = layout(lane);
        for k in [
            4 * 512 + 32 * lane + 3,
            5 * 512 + lane,
            push * 512,
            push * 512 + 5,
            signal * 512,
            cb * 512 + 44,
            cb * 512 + 47,
            qmd * 512 + 12,
            qmd * 512 + 13,
            qmd * 512 + 16,
        ] {
            buf[k] ^= 1u64.to_le();
            assert_eq!(group(&mut buf, 2, 0, 8, none), MISMATCH);
            assert_eq!(group(&mut buf, 3, 0, 8, none), (k * 8) as i32);
            assert_eq!(group(&mut buf, 4, 8, 8, none), MISMATCH);
            buf[k] ^= 1u64.to_le();
            assert_eq!(buf, original);
        }
    }
    assert_eq!(group(&mut buf, 4, 8, 8, none), 0);
}

#[test]
fn reject_invalid_lengths_without_touching_the_image() {
    let mut image = vec![42u64; 43 * 512];
    for jobs in [0, 4097, u32::MAX] {
        // SAFETY: initialized private image. No device is involved.
        assert_eq!(
            unsafe {
                groups::gcl_series_range(
                    image.as_mut_ptr().cast(),
                    image.len() * 8,
                    DMA,
                    (1 << 47) - 1,
                    1,
                    DMA + 64 * PAGE,
                    0,
                    DATA,
                    core::ptr::null(),
                    DATA + 2 * PAGE,
                    3,
                    8,
                    jobs,
                )
            },
            INVALID
        );
    }
    assert!(image.iter().all(|&x| x == 42));
}
