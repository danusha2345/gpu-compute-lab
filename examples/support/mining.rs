//! Offline mining workload, no credentials, pools, or external work.
//! Compare nonce batching at fixed total work on the same compute queue.
use gpu_compute_lab::{
    ComputeQueue,
    driver::{Adapter, Backend},
    scheduler::{Job, Pool},
    validate,
};
use sha2::{Digest, Sha256, block_api::compress256};
use std::time::Instant;

pub(super) const COUNT: usize = 262_144;
const PACK: [usize; 4] = [1, 4, 8, 32];
pub(super) const REPS: usize = 5;
pub(super) const TARGET: u32 = 0x00ff_ffff;
const IV: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];
type Result<T> = std::result::Result<T, String>;

pub(super) fn job(header: &[u8; 76], pack: usize, raw: bool) -> [u32; 256] {
    job_for(header, pack, raw, TARGET)
}

pub(super) fn job_for(header: &[u8; 76], pack: usize, raw: bool, target: u32) -> [u32; 256] {
    let mut state = IV;
    compress256(&mut state, &[header[..64].try_into().unwrap()]);
    let mut words = [0; 256];
    words[..8].copy_from_slice(&state);
    for (dst, src) in words[8..11]
        .iter_mut()
        .zip(header[64..].as_chunks::<4>().0.iter())
    {
        *dst = u32::from_be_bytes(*src);
    }
    words[11] = pack as u32;
    words[12] = target;
    words[13] = u32::from(raw);
    words
}

pub(super) fn prefixes(header: &[u8; 76], base: u32, count: usize) -> Result<Vec<u32>> {
    let end = u64::from(base) + count as u64;
    if end > 1u64 << 32 {
        return Err("nonce range wraps".into());
    }
    let mut bytes = [0u8; 80];
    bytes[..76].copy_from_slice(header);
    Ok((u64::from(base)..end)
        .map(|n| {
            bytes[76..].copy_from_slice(&(n as u32).to_le_bytes());
            let hash = Sha256::digest(Sha256::digest(bytes));
            u32::from_be_bytes(hash[..4].try_into().unwrap())
        })
        .collect())
}

pub(super) fn masks(values: &[u32], pack: usize) -> Vec<u32> {
    masks_for(values, pack, TARGET)
}

pub(super) fn masks_for(values: &[u32], pack: usize, target: u32) -> Vec<u32> {
    values
        .chunks_exact(pack)
        .map(|slice| {
            slice
                .iter()
                .enumerate()
                .fold(0, |bits, (i, &v)| bits | (u32::from(v <= target) << i))
        })
        .collect()
}

pub(super) fn bases(base: u32, pack: usize, count: usize) -> Vec<u32> {
    (0..count).step_by(pack).map(|i| base + i as u32).collect()
}

pub(super) fn queue(a: &Adapter, n: usize) -> Result<gpu_compute_lab::vulkan::Queue> {
    // SAFETY: validated Vulkan 1.1 main shader uses precisely this ABI,
    // one bounded output per invocation and no cross-thread dependencies.
    unsafe { a.vulkan_with_spirv(n, include_bytes!("../shaders/pow.spv")) }
}

pub(super) fn template() -> [u8; 76] {
    std::array::from_fn(|i| (i as u8).wrapping_mul(29).wrapping_add(7))
}

pub const WORDS: usize = COUNT / 32;
const MIN_JOBS: usize = 16;
const START: u32 = 0x1000_0000;

// Retain the fixed diagnostic wire format for pow multi and paired. The
// asynchronous, variable-header Scanner lives in support/scanner.rs.
struct DiagnosticQueue {
    queue: gpu_compute_lab::vulkan::Queue,
    pack: usize,
    scratch: Vec<u32>,
}

// Both Arena paths and the original queue return one low-bit mask per
// invocation. Reject stray bits rather than OR-ing them into the next mask.
pub(super) fn merge_masks<T: Copy>(
    src: &[T],
    pack: usize,
    out: &mut [u32],
    decode: impl Fn(T) -> u32,
) -> Result<()> {
    if !PACK.contains(&pack) || out.len().checked_mul(32 / pack) != Some(src.len()) {
        return Err("unexpected mask geometry".into());
    }
    let allowed = u32::MAX >> (32 - pack);
    for (dst, group) in out.iter_mut().zip(src.chunks_exact(32 / pack)) {
        let mut bits = 0;
        for (i, &item) in group.iter().enumerate() {
            let word = decode(item);
            if word > allowed {
                return Err("unexpected high mask bits".into());
            }
            bits |= word << (i * pack);
        }
        *dst = bits;
    }
    Ok(())
}

// Transport always carries 32 candidates per word regardless of local tuning.
impl ComputeQueue for DiagnosticQueue {
    fn execute(&mut self, data: &mut [u32], steps: u32) -> Result<()> {
        if steps != 1 || data.len() != WORDS {
            return Err("expected one nonce range".into());
        }
        let first = data[0];
        if first < START
            || first.checked_add((COUNT - 1) as u32).is_none()
            || !(first as usize).is_multiple_of(COUNT)
            || data
                .iter()
                .enumerate()
                .any(|(i, &x)| x != first + (32 * i) as u32)
        {
            return Err("unexpected nonce range".into());
        }
        for (i, n) in self.scratch.iter_mut().enumerate() {
            *n = first + (i * self.pack) as u32;
        }
        self.queue.execute(&mut self.scratch, 1)?;
        merge_masks(&self.scratch, self.pack, data, |x| x)
    }
}

pub fn calibrate(a: &Adapter, verbose: bool) -> Result<Box<dyn ComputeQueue>> {
    if a.backend() != Backend::Vulkan {
        return Err("SHA-256d requires Vulkan".into());
    }
    let header = template();
    // Include the last nonce before rollover, then replace the resident job.
    {
        let mut q = queue(a, 257)?;
        for (first, salt) in [(u32::MAX - 256, 0), (0, 0x5d)] {
            let mut changed = header;
            changed[6] ^= salt;
            changed[75] ^= salt;
            q.set_table(&job(&changed, 1, true))?;
            let mut data = bases(first, 1, 257);
            q.execute(&mut data, 1)?;
            validate(&data, &prefixes(&changed, first, 257)?)?;
        }
    }
    let mut queues = Vec::new();
    for pack in PACK {
        let mut q = queue(a, COUNT / pack)?;
        q.set_table(&job(&header, pack, false))?;
        queues.push(q);
    }
    let mut times = [[0u64; REPS]; 4];
    let mut total_hits = 0;
    for round in 0..=REPS {
        let first = (round * COUNT) as u32;
        let expected = prefixes(&header, first, COUNT)?;
        total_hits += expected.iter().filter(|&&v| v <= TARGET).count();
        for slot in 0..PACK.len() {
            let i = (slot + round) % PACK.len();
            let pack = PACK[i];
            let mut data = bases(first, pack, COUNT);
            let start = Instant::now();
            queues[i].execute(&mut data, 1)?;
            let ns = start.elapsed().as_nanos() as u64;
            if round != 0 {
                times[i][round - 1] = ns;
            }
            validate(&data, &masks(&expected, pack))
                .map_err(|e| format!("round {round} pack {pack}: {e}"))?;
        }
    }
    if total_hits == 0 {
        return Err("workload contained no hits".into());
    }
    let mut best = (0, u64::MAX);
    for (pack, mut samples) in PACK.into_iter().zip(times) {
        samples.sort_unstable();
        let ns = samples[REPS / 2];
        if ns == 0 {
            return Err("invalid sample".into());
        }
        if ns < best.1 {
            best = (pack, ns);
        }
        if verbose {
            println!(
                "pack={pack} nonces={COUNT} upload_plus_readback_bytes={} median_us={:.1} MH_s={:.3} samples_ns={samples:?}",
                8 * COUNT / pack,
                ns as f64 / 1000.,
                COUNT as f64 * 1000. / ns as f64
            );
        }
    }
    if verbose {
        println!(
            "PASS sha256d pci={} unique_nonces={} variants={} hits={} checked_prefixes=514 fastest_pack={} warmup=1 repeats={REPS}",
            a.pci(),
            COUNT * (REPS + 1),
            PACK.len(),
            total_hits,
            best.0
        );
    } else {
        eprintln!(
            "calibrated pci={} pack={} median_us={:.1}",
            a.pci(),
            best.0,
            best.1 as f64 / 1000.
        );
    }
    let index = PACK
        .iter()
        .position(|&p| p == best.0)
        .ok_or("no candidate")?;
    Ok(Box::new(DiagnosticQueue {
        queue: queues.swap_remove(index),
        pack: best.0,
        scratch: vec![0; COUNT / best.0],
    }))
}

#[test]
fn no_lost_hits_or_nonce_wrap() {
    assert_eq!(masks(&[TARGET; 32], 32), [u32::MAX]);
    assert_eq!(masks(&[TARGET, TARGET + 1, 0, u32::MAX], 4), [5]);
    assert!(prefixes(&[0; 76], u32::MAX, 2).is_err());
    assert_eq!(prefixes(&[0; 76], 0, 1).unwrap(), [0x4be7570e]);
}

fn diagnostic_jobs(workers: usize) -> Result<usize> {
    let n = workers.max(MIN_JOBS);
    if n > ((u32::MAX - START) as usize + 1) / COUNT {
        return Err("diagnostic ranges would exhaust the nonce space".into());
    }
    Ok(n)
}

#[test]
fn diagnostic_scales_past_initial_job_count() {
    assert_eq!(diagnostic_jobs(1), Ok(16));
    assert_eq!(diagnostic_jobs(17), Ok(17));
    let last = ((u32::MAX - START) as usize + 1) / COUNT;
    assert_eq!(diagnostic_jobs(last), Ok(last));
    assert!(diagnostic_jobs(last + 1).is_err());
}

pub fn verify(mut pool: Pool) -> Result<()> {
    let n = diagnostic_jobs(pool.devices().len())?;
    let first = |i: usize| START + (i * COUNT) as u32;
    let jobs = (0..n)
        .map(|i| Job {
            data: bases(first(i), 32, COUNT),
            steps: 1,
        })
        .collect();
    let batch = pool.execute(jobs)?;
    let mut counts = vec![0; pool.devices().len()];
    let mut hits = 0u64;
    let mut checksum = 0u64;
    for (i, out) in batch.jobs.iter().enumerate() {
        let expected = prefixes(&template(), first(i), COUNT)?;
        validate(&out.data, &masks(&expected, 32))
            .map_err(|e| format!("range {i} worker {}: {e}", out.worker))?;
        counts[out.worker] += 1;
        for &bits in &out.data {
            hits += u64::from(bits.count_ones());
            checksum = checksum.rotate_left(7) ^ u64::from(bits);
        }
    }
    if counts.contains(&0) || counts.iter().sum::<usize>() != n || hits == 0 {
        return Err("incomplete work".into());
    }
    for (device, count) in pool.devices().iter().zip(counts) {
        println!(
            "node={} pci={} jobs={count} nonces={}",
            device.node,
            device.pci,
            count * COUNT
        );
    }
    println!(
        "PASS pow-pool jobs={n} unique_nonces={} hits={hits} checksum={checksum:016x} elapsed_us={}",
        n * COUNT,
        batch.elapsed.as_micros()
    );
    Ok(())
}
