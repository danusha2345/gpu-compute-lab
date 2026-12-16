//! Offline Pearl V3 checker stage. Synthetic signed A, B and noise rows,
//! cumulative 12x16 dot products, then the 16-word jackpot fold only.
//! Does not derive real proof inputs, verify proofs, or contact a pool.
use gpu_compute_lab::{
    ComputeQueue,
    driver::{Adapter, Backend},
    validate,
    vulkan::Queue,
};
use std::time::Instant;

type Result<T> = std::result::Result<T, String>;
const GROUP: usize = 64;
const TILES: usize = 8;
const RANK: usize = 128;
const RANKS: usize = 512;
const REPS: usize = 5;
const SALT: u32 = 0xa511_e9b3;
const SHADER: &[u8] = include_bytes!("shaders/pearl.spv");

// Independently generated with the AVX2 sparse_words checker, k=65536,
// initial table, first tile. Also checked by the normal CLI run.
const GOLDEN: [u32; 16] = [
    0xfbd04125, 0x26b1059d, 0x8fd95d0e, 0x732a36ed, 0x2f6ccefa, 0xf6a94650, 0x32e70c79, 0x7c4cb39e,
    0x0e0f75c0, 0x3997d169, 0x9490a421, 0xebc7ffbb, 0x9686a70d, 0x6d175ca7, 0xc132747e, 0x9d77dfc3,
];

fn table(ranks: usize) -> [u32; 256] {
    assert!((1..=RANKS).contains(&ranks));
    let mut job = [0; 256];
    // A[12], B[16], noise A[12], noise B[16].
    for (i, word) in job[..56].iter_mut().enumerate() {
        *word = (i as u32 + 1).wrapping_mul(0x243f_6a89) ^ 0xb7e1_5163;
    }
    job[56] = ranks as u32;
    job
}

fn fixture(seed: u32, block: u32) -> [i8; 4] {
    let x = seed.wrapping_add(block.wrapping_mul(0x9e37_79b9));
    let x = (x ^ (x >> 16)).wrapping_mul(0x7feb_352d);
    let x = (x ^ (x >> 15)).wrapping_mul(0x846c_a68b);
    (x ^ (x >> 16)).to_le_bytes().map(|b| b as i8)
}

// Scalar reference in row order, independent of the shader's lane layout.
// Widen both signed samples before adding, including values outside i8.
fn reference(job: &[u32; 256], salt: u32) -> [u32; 16] {
    let ranks = job[56] as usize;
    let rows: [Vec<i16>; 28] = std::array::from_fn(|r| {
        let mut row = Vec::with_capacity(ranks * RANK);
        for block in 0..(ranks * RANK / 4) as u32 {
            let data = fixture(job[r] ^ salt, block);
            let noise = fixture(job[28 + r] ^ salt, block);
            for (x, y) in data.into_iter().zip(noise) {
                row.push(i16::from(x) + i16::from(y));
            }
        }
        row
    });
    let (a, b) = rows.split_at(12);
    let mut sums = [[0i32; 16]; 12];
    let mut words = [0u32; 16];
    for rank in 0..ranks {
        let span = rank * RANK..(rank + 1) * RANK;
        let mut fold = 0;
        for (row, ar) in sums.iter_mut().zip(a) {
            for (sum, br) in row.iter_mut().zip(b) {
                let dot = ar[span.clone()]
                    .iter()
                    .zip(&br[span.clone()])
                    .map(|(&x, &y)| i32::from(x) * i32::from(y))
                    .sum::<i32>();
                *sum = sum.wrapping_add(dot);
                fold ^= *sum as u32;
            }
        }
        let word = &mut words[rank % 16];
        *word = word.rotate_left(13) ^ fold;
    }
    words
}

fn queue(target: &str, words: usize) -> Result<Queue> {
    // SAFETY: Vulkan 1.1 main uses one input and output per invocation, with
    // bounded table indices. A uniform guard excludes incomplete groups and
    // all but the 64-lane specialization before any workgroup barrier.
    unsafe {
        if target == "--software" {
            Queue::software_with_spirv(words, SHADER)
        } else {
            Adapter::select(target, Some(Backend::Vulkan))?.vulkan_with_spirv(words, SHADER)
        }
    }
}

fn cases(job: &[u32; 256], salt: u32) -> (Vec<u32>, Vec<u32>) {
    let mut input = vec![0; GROUP * TILES];
    let mut expected = vec![0; GROUP * TILES];
    for (i, (src, dst)) in input
        .as_chunks_mut::<GROUP>()
        .0
        .iter_mut()
        .zip(expected.as_chunks_mut::<GROUP>().0)
        .enumerate()
    {
        let key = salt.wrapping_add((i as u32).wrapping_mul(0x297a_2d39));
        src.fill(key);
        dst[..16].copy_from_slice(&reference(job, key));
    }
    (input, expected)
}

fn check(q: &mut Queue, job: &[u32; 256], salt: u32) -> Result<()> {
    let (mut input, expected) = cases(job, salt);
    q.execute(&mut input, 1)?;
    validate(&input, &expected).map_err(|e| format!("ranks={} salt={salt:08x} {e}", job[56]))
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (target, repeats) = match args.as_slice() {
        [target] => (target, REPS),
        [target, flag, count] if flag == "--repeat" => {
            let n = count.parse::<usize>().map_err(|_| "invalid repeat count")?;
            if !(1..=2048).contains(&n) {
                return Err("repeat count must be in 1..=2048".into());
            }
            (target, n)
        }
        _ => return Err("usage: pearl <PCI|--software> [--repeat 1..2048]".into()),
    };
    if target == "--software" {
        // Regression check for the uniform exit in the last partial group.
        let mut tail = queue(target, GROUP + 1)?;
        tail.set_group(GROUP as u32)?;
        let mut data = [SALT; GROUP + 1];
        tail.execute(&mut data, 1)?;
        validate(&data, &[0; GROUP + 1])?;
    }
    let mut q = queue(target, GROUP * TILES)?;
    if target == "--software" {
        q.set_group(32)?;
        let mut data = [SALT; GROUP * TILES];
        q.execute(&mut data, 1)?;
        validate(&data, &[0; GROUP * TILES])?;
    }
    q.set_group(GROUP as u32)?;
    for ranks in [1, 16, 17, 32] {
        let job = table(ranks);
        q.set_table(&job)?;
        check(&mut q, &job, SALT)?;
    }
    // Replace only A/B noise streams, then only the input buffer. Reuse
    // the same recorded dispatch, finally restoring the original streams.
    let mut changed = table(32);
    changed[28] ^= 0x78d3_197b;
    changed[55] ^= 0x41d2_f33a;
    q.set_table(&changed)?;
    check(&mut q, &changed, SALT)?;
    check(&mut q, &changed, !SALT)?;

    let job = table(RANKS);
    q.set_table(&job)?;
    let (input, expected) = cases(&job, SALT);
    validate(&expected[..16], &GOLDEN)?;
    let mut samples = vec![0u64; repeats];
    let mut data = vec![0; input.len()];
    for round in 0..=repeats {
        data.copy_from_slice(&input);
        let start = Instant::now();
        q.execute(&mut data, 1)?;
        let ns = start.elapsed().as_nanos() as u64;
        if let Err(error) = validate(&data, &expected) {
            for (i, (got, want)) in data.iter().zip(&expected).enumerate() {
                if got != want {
                    eprintln!(
                        "PEARL_MISMATCH round={round} tile={} lane={} got={got:08x} expected={want:08x}",
                        i / GROUP,
                        i % GROUP
                    );
                }
            }
            return Err(format!("round={round} {error}"));
        }
        if round > 0 {
            samples[round - 1] = ns;
        }
    }
    samples.sort_unstable();
    let ns = samples[repeats / 2];
    if ns == 0 {
        return Err("zero-duration sample".into());
    }
    let k = RANKS * RANK;
    let macs = TILES * 12 * 16 * k;
    // Time covers upload, synthetic generation, dot products, fold and
    // readback. Count one multiply-accumulate per matrix element pair.
    println!(
        "PASS pearl-v3 stage=sparse_words target={target} synthetic=true tile=12x16 k={k} rank={RANK} ranks={RANKS} group={} tiles={TILES} words={} warmup=1 repeats={repeats} median_us={:.1} GMAC_s={:.3} samples_ns={samples:?} first_tile={:08x?}",
        q.group(),
        TILES * 16,
        ns as f64 / 1000.,
        macs as f64 / ns as f64,
        &data[..16]
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_and_second_revolutions() {
        let first = reference(&table(16), SALT);
        let next = reference(&table(17), SALT);
        assert_eq!(first[0], 0xffff9195);
        assert_eq!(next[0], 0xf2261e93);
        assert_eq!(&first[1..], &next[1..]);
        assert_eq!(reference(&table(32), SALT)[15], 0x618812db);
    }

    #[test]
    fn deferred_lane_fold_matches_rank_order_after_every_prefix() {
        // Verify linearity even with carries in the cumulative dot products.
        // Rotation distributes over XOR, not over the wrapping additions.
        let mut lane_sums = [0u32; GROUP];
        let mut local = [[0u32; 16]; GROUP];
        let mut reference = [0u32; 16];
        for rank in 0..RANKS {
            let slot = rank % 16;
            let mut merged = 0;
            for lane in 0..GROUP {
                let delta =
                    u32::from_le_bytes(fixture(SALT ^ lane as u32, rank as u32).map(|b| b as u8));
                lane_sums[lane] = lane_sums[lane].wrapping_add(delta);
                merged ^= lane_sums[lane];
                local[lane][slot] = local[lane][slot].rotate_left(13) ^ lane_sums[lane];
            }
            reference[slot] = reference[slot].rotate_left(13) ^ merged;
            let deferred = local.iter().fold(0, |x, lanes| x ^ lanes[slot]);
            assert_eq!(reference[slot], deferred, "rank {rank}");
        }
    }

    #[test]
    fn full_width_matches_independent_checker() {
        assert_eq!(reference(&table(RANKS), SALT), GOLDEN);
    }

    #[test]
    fn input_and_each_matrix_stream_affect_words() {
        let job = table(17);
        let expected = reference(&job, SALT);
        assert_ne!(reference(&job, !SALT), expected);
        for i in [0, 27, 28, 55] {
            let mut other = job;
            other[i] ^= 1;
            assert_ne!(reference(&other, SALT), expected);
        }
    }
}
