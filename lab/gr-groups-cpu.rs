// SPDX-License-Identifier: GPL-2.0-only
//! CPU-only replay of the actual grouped image ABI with synthetic releases.
//! No device access. Time mode 4 (verify + rearm) and mode 2 (verify)
//! separately. Does not measure GPU execution or kernel CPU usage.
#[allow(dead_code)]
#[path = "../kernel/gpfifo.rs"]
mod gpfifo;
#[allow(dead_code)]
#[path = "../kernel/gr_stage.rs"]
mod gr_stage;
#[allow(dead_code)]
#[path = "../kernel/nv_mmu.rs"]
mod nv_mmu;

use std::time::Instant;

unsafe extern "C" {
    fn gcl_series_group(
        cpu: *mut u8,
        len: usize,
        dma: u64,
        mask: u64,
        mode: u32,
        context: u64,
        seq: u32,
        vram: u64,
        expected: *const u32,
        ops: u64,
        n: u32,
        depth: u32,
    ) -> i32;
}

const WORDS: usize = 512;
const JOBS: usize = 519;
const DATA: u64 = 0x1_8000_0000;
const OPS: u64 = DATA + 8192;

fn invoke(
    image: &mut [u64],
    seq: usize,
    depth: usize,
    n: usize,
    mode: u32,
    result: &[u32; 2048],
) -> i32 {
    // SAFETY: integer-only image in exclusive aligned memory. The reference
    // is a separate immutable pair. Addresses are encoding inputs only.
    unsafe {
        gcl_series_group(
            image.as_mut_ptr().cast(),
            size_of_val(image),
            0x4000_0000,
            (1 << 47) - 1,
            mode,
            0x5000_0000,
            seq as u32,
            DATA,
            result.as_ptr(),
            OPS,
            n as u32,
            depth as u32,
        )
    }
}

fn replay(depth: usize, n: usize) -> (u128, u128) {
    let mut image = vec![0u64; (15 + 4 * (depth - 1)) * WORDS];
    let mut result = [0u32; 2048];
    // Synthetic identity programs. Build final A and B without consulting
    // the device image. B's inactive tail retains the original guard.
    for i in 0..1024 {
        let x = (i as u32).wrapping_mul(0x94d0_49bb) ^ 0x81ff_23ab;
        result[i] = x;
        result[1024 + i] = if i < 129 { x } else { x ^ 0x9c31_0086 };
    }
    assert_eq!(invoke(&mut image, 0, depth, n, 1, &result), 0);
    // Eight programs end at slot 32, immediately before lane 1's guard.
    for i in 0..n {
        let pte = 4 * WORDS + 18 + 2 * i;
        assert_eq!(
            u64::from_le(image[pte]),
            ((OPS + i as u64 * 4096) >> 4) | 0x0600_0000_0000_00c9
        );
        assert_eq!(image[pte + 1], 0);
        image[pte] ^= 0x40;
        assert_ne!(invoke(&mut image, 0, depth, n, 0, &result), 0);
        image[pte] ^= 0x40;
    }
    let (mut rearm, mut verify) = (0, 0);
    for seq in (0..JOBS).step_by(depth) {
        if seq != 0 {
            let start = Instant::now();
            assert_eq!(invoke(&mut image, seq, depth, n, 4, &result), 0);
            rearm += start.elapsed().as_nanos();
        }
        let count = (JOBS - seq).min(depth);
        for lane in 0..count {
            let (cb, signal) = if lane == 0 {
                (11, 7)
            } else {
                (17 + 4 * (lane - 1), 16 + 4 * (lane - 1))
            };
            assert_eq!(
                u64::from_le(image[cb * WORDS + 47]),
                0x80_4021_2000 + 8192 * ((seq + lane) % n) as u64
            );
            assert_eq!(image[signal * WORDS], 0);
            image[signal * WORDS] = (0x9c31_0086 + (seq + lane) as u64).to_le();
        }
        if seq + count == JOBS {
            for (dst, pair) in image[8 * WORDS..10 * WORDS]
                .iter_mut()
                .zip(result.chunks_exact(2))
            {
                *dst = (u64::from(pair[0]) | (u64::from(pair[1]) << 32)).to_le();
            }
        }
        let start = Instant::now();
        assert_eq!(invoke(&mut image, seq, depth, n, 2, &result), 0);
        verify += start.elapsed().as_nanos();
    }
    (rearm, verify)
}

fn main() {
    for d in [2, 4, 8] {
        for n in 2..=8 {
            replay(d, n);
        }
        let mut runs: Vec<_> = (0..7).map(|_| replay(d, 3)).collect();
        runs.sort_by_key(|&(a, b)| a + b);
        let (a, b) = runs[3];
        println!(
            "CPU synthetic depth={d} jobs={JOBS} rearm_ns={a} verify_ns={b} sum_ns_per_job={:.2}",
            (a + b) as f64 / JOBS as f64
        );
    }
    println!("PASS synthetic groups layouts=21 jobs_per_layout=519");
}
