//! Same SHA-256d prefix masks, same Arena and dispatch geometry. A uploads
//! every block start, B uploads only the first and reconstructs the others.
//! All timings are host elapsed nanoseconds, payloads are application bytes.
#[allow(dead_code)]
#[path = "support/mining.rs"]
mod mining;

use gpu_compute_lab::vulkan::Arena;
use mining::{COUNT, job, masks, prefixes, template};
use std::time::Instant;

type Result<T> = std::result::Result<T, String>;
const GROUP: u32 = 128;
const PAIRS: usize = 9;
const PACKS: [usize; 4] = [1, 4, 8, 32];
const SUBMITS: u64 = 3;

fn ns(start: Instant) -> u64 {
    start.elapsed().as_nanos() as u64
}

// A partial block gets its own one-invocation dispatch with the true pack
// in job[11]. No rounding up the nonce range, even at the last u32 value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Block {
    base: u32,
    words: usize,
    pack: usize,
}

fn split(base: u32, count: usize, pack: usize) -> Result<Vec<Block>> {
    if !(1..=COUNT).contains(&count) || !PACKS.contains(&pack) {
        return Err("invalid nonce count or pack".into());
    }
    if u64::from(base) + count as u64 > 1u64 << 32 {
        return Err("nonce range wraps".into());
    }
    let words = count / pack;
    let mut blocks = Vec::with_capacity(2);
    if words != 0 {
        blocks.push(Block { base, words, pack });
    }
    if !count.is_multiple_of(pack) {
        blocks.push(Block {
            base: base + (words * pack) as u32,
            words: 1,
            pack: count % pack,
        });
    }
    Ok(blocks)
}

fn kernels(gpu: &mut Arena) -> Result<[u64; 2]> {
    let mut ids = [0; 2];
    for (id, source) in ids.iter_mut().zip([
        &include_bytes!("shaders/pow.spv")[..],
        &include_bytes!("shaders/resident_range.spv")[..],
    ]) {
        let (chunks, rest) = source.as_chunks::<4>();
        if !rest.is_empty() {
            return Err("unaligned SPIR-V byte length".into());
        }
        let code = chunks
            .iter()
            .copied()
            .map(u32::from_le_bytes)
            .collect::<Vec<_>>();
        // SAFETY: these two in-tree Vulkan 1.1 shaders have the Arena ABI
        // (specialization ID 0, push n, three SSBOs). Both guard i < n,
        // read only source[i] or source[0] and job[0..14], write only mask[i].
        *id = unsafe { gpu.create_kernel(&code, GROUP)? };
    }
    Ok(ids)
}

#[derive(Default, Clone, Copy)]
struct Sample {
    prep: u64,
    write: u64,
    dispatch: u64,
    read: u64,
    total: u64,
}

struct Path {
    kernel: u64,
    bindings: [u64; 3],
    pack: usize,
    input: Vec<[u8; 4]>,
    output: Vec<[u8; 4]>,
}

impl Path {
    fn new(gpu: &mut Arena, kernel: u64, block: Block, scalar: bool) -> Result<Self> {
        let bytes = block.words * 4;
        Ok(Self {
            kernel,
            bindings: [gpu.alloc(bytes)?, gpu.alloc(bytes)?, gpu.alloc(1024)?],
            pack: block.pack,
            input: vec![[0; 4]; if scalar { 1 } else { block.words }],
            output: vec![[0; 4]; block.words],
        })
    }

    fn load(&self, gpu: &mut Arena, header: &[u8; 76], raw: bool) -> Result<u64> {
        let before = gpu.submissions();
        let start = Instant::now();
        let table = job(header, self.pack, raw).map(u32::to_le_bytes);
        gpu.write(self.bindings[2], 0, table.as_flattened())?;
        let elapsed = ns(start);
        if gpu.submissions() != before + 1 {
            return Err("expected one table upload".into());
        }
        Ok(elapsed)
    }

    fn run(&mut self, gpu: &mut Arena, base: u32) -> Result<Sample> {
        let before = gpu.submissions();
        let start = Instant::now();
        let words = self.output.len();
        if u64::from(base) + (words * self.pack) as u64 > 1u64 << 32 {
            return Err("nonce range wraps".into());
        }
        for (i, value) in self.input.iter_mut().enumerate() {
            *value = (base + (i * self.pack) as u32).to_le_bytes();
        }
        let prep = ns(start);
        gpu.write(self.bindings[0], 0, self.input.as_flattened())?;
        let written = ns(start);
        gpu.dispatch(self.kernel, self.bindings, words as u32)?;
        let computed = ns(start);
        gpu.read(self.bindings[1], 0, self.output.as_flattened_mut())?;
        let total = ns(start);
        if gpu.submissions() != before + SUBMITS || total == 0 {
            return Err("expected three submissions and a positive elapsed time".into());
        }
        Ok(Sample {
            prep,
            write: written - prep,
            dispatch: computed - written,
            read: total - computed,
            total,
        })
    }
}

struct Pair([Path; 2]);

impl Pair {
    fn new(gpu: &mut Arena, ids: [u64; 2], block: Block) -> Result<Self> {
        Ok(Self([
            Path::new(gpu, ids[0], block, false)?,
            Path::new(gpu, ids[1], block, true)?,
        ]))
    }

    fn free(self, gpu: &mut Arena) -> Result<()> {
        for path in self.0 {
            for id in path.bindings {
                gpu.free(id)?;
            }
        }
        Ok(())
    }

    fn load(&self, gpu: &mut Arena, header: &[u8; 76], raw: bool) -> Result<[u64; 2]> {
        Ok([
            self.0[0].load(gpu, header, raw)?,
            self.0[1].load(gpu, header, raw)?,
        ])
    }

    fn run(&mut self, gpu: &mut Arena, base: u32, reverse: bool) -> Result<[Sample; 2]> {
        let [a, b] = &mut self.0;
        if reverse {
            let b_sample = b.run(gpu, base)?;
            Ok([a.run(gpu, base)?, b_sample])
        } else {
            Ok([a.run(gpu, base)?, b.run(gpu, base)?])
        }
    }

    fn verify(&self, expected: &[u32]) -> Result<u64> {
        let start = Instant::now();
        let [a, b] = &self.0;
        if a.output.len() != expected.len() || b.output.len() != expected.len() {
            return Err("incorrect output length".into());
        }
        for (i, &cpu) in expected.iter().enumerate() {
            let av = u32::from_le_bytes(a.output[i]);
            let bv = u32::from_le_bytes(b.output[i]);
            if av != cpu || bv != cpu {
                return Err(format!("word {i}: A={av:#x} B={bv:#x} CPU={cpu:#x}"));
            }
        }
        Ok(ns(start))
    }
}

fn changed_header() -> [u8; 76] {
    let mut h = template();
    h[6] ^= 0x5d;
    h[75] ^= 0x5d;
    h
}

fn edges(gpu: &mut Arena, ids: [u64; 2], pack: usize) -> Result<()> {
    // Check exact prefixes too. Sparse masks alone could hide stale data
    // on small ranges (including the single-candidate tail).
    let count = (GROUP as usize + 1) * pack + pack - 1;
    let base = u32::MAX - (count - 1) as u32;
    let mut checked = 0;
    for block in split(u32::MAX, 1, pack)?
        .into_iter()
        .chain(split(base, count, pack)?)
    {
        let mut pair = Pair::new(gpu, ids, block)?;
        let before = gpu.submissions();
        if block.words * block.pack > 1 {
            for path in &mut pair.0 {
                if path.run(gpu, u32::MAX).err().as_deref() != Some("nonce range wraps")
                    || gpu.submissions() != before
                {
                    return Err("expected overflow rejection before submission".into());
                }
            }
        }
        for header in [template(), changed_header()] {
            let hashes = prefixes(&header, block.base, block.words * block.pack)?;
            for raw in [false, true] {
                let expected = if raw {
                    hashes.iter().step_by(block.pack).copied().collect()
                } else {
                    masks(&hashes, block.pack)
                };
                pair.load(gpu, &header, raw)?;
                for poison in [0x5555_5555, 0xaaaa_aaaa] {
                    if block.words > 1 {
                        gpu.fill(pair.0[1].bindings[0], 4, (block.words - 1) * 4, poison)?;
                    }
                    pair.run(gpu, block.base, false)?;
                    pair.verify(&expected)?;
                    checked += block.words * 2;
                }
            }
        }
        pair.free(gpu)?;
    }
    println!(
        "CHECK resident_range pack={pack} end=u32_max count={count} singleton=ok overflow=blocked poisoned_tails=2 headers=2 checked_words={checked}"
    );
    Ok(())
}

fn raw(times: [u64; PAIRS]) -> String {
    format!("{times:?}").replace(' ', "")
}

fn median(mut times: [u64; PAIRS]) -> u64 {
    times.sort_unstable();
    times[PAIRS / 2]
}

fn measure(gpu: &mut Arena, ids: [u64; 2], target: &str, pack: usize) -> Result<()> {
    let base = 0x1000_0000;
    let [block]: [Block; 1] = split(base, COUNT, pack)?
        .try_into()
        .map_err(|_| "partial block")?;
    let start = Instant::now();
    let mut pair = Pair::new(gpu, ids, block)?;
    let alloc_ns = ns(start);
    let [a, b] = &pair.0;
    let a_bytes = a.input.as_flattened().len();
    let b_bytes = b.input.as_flattened().len();
    let words = block.words;
    let read_bytes = words * 4;
    if a_bytes != read_bytes || b_bytes != 4 {
        return Err("incorrect upload size".into());
    }
    // Avoid a long idle GPU interval before the first member of every pair.
    // Precompute all CPU hashes before warm-up and retain only the masks.
    let start = Instant::now();
    let expected = masks(&prefixes(&template(), base, COUNT)?, pack);
    let warm_reference = ns(start);
    let header = changed_header();
    let start = Instant::now();
    let changed = masks(&prefixes(&header, base, COUNT)?, pack);
    let change_reference = ns(start);
    if changed == expected {
        return Err("header change did not change any reference masks".into());
    }
    let mut reference = [0; PAIRS];
    let mut inputs = Vec::with_capacity(PAIRS);
    let mut hits = 0u64;
    for (round, elapsed) in reference.iter_mut().enumerate() {
        let first = base + ((round + 1) * COUNT) as u32;
        let start = Instant::now();
        let cpu = masks(&prefixes(&header, first, COUNT)?, pack);
        *elapsed = ns(start);
        hits += cpu.iter().map(|x| u64::from(x.count_ones())).sum::<u64>();
        inputs.push((first, cpu));
    }

    let [init_a, init_b] = pair.load(gpu, &template(), false)?;
    let [warm_a, warm_b] = pair.run(gpu, base, true)?;
    let warm_verify = pair.verify(&expected)?;
    let [switch_a, switch_b] = pair.load(gpu, &header, false)?;
    let [first_a, first_b] = pair.run(gpu, base, false)?;
    let change_verify = pair.verify(&changed)?;

    let mut times = [[Sample::default(); PAIRS]; 2];
    let mut verify = [0; PAIRS];
    let before = gpu.submissions();
    for (round, (first, cpu)) in inputs.iter().enumerate() {
        let [a, b] = pair.run(gpu, *first, round % 2 != 0)?;
        times[0][round] = a;
        times[1][round] = b;
        verify[round] = pair
            .verify(cpu)
            .map_err(|e| format!("round {round} base={first}: {e}"))?;
    }
    let measured_submissions = gpu.submissions() - before;
    if measured_submissions != 2 * PAIRS as u64 * SUBMITS || hits == 0 {
        return Err("invalid measured submission count or empty workload".into());
    }
    pair.free(gpu)?;
    println!(
        "SETUP resident_range target={target} pack={pack} alloc_ns={alloc_ns} table_bytes=1024 table_submissions=1 a_init_ns={init_a} b_init_ns={init_b} a_warm_ns={} b_warm_ns={} warm_reference_ns={warm_reference} warm_verify_ns={warm_verify} a_switch_ns={switch_a} b_switch_ns={switch_b} a_first_ns={} b_first_ns={} switch_reference_ns={change_reference} switch_verify_ns={change_verify}",
        warm_a.total, warm_b.total, first_a.total, first_b.total,
    );
    let [a, b] = times;
    let ta = a.map(|x| x.total);
    let tb = b.map(|x| x.total);
    let ma = median(ta);
    let mb = median(tb);
    let wins = (0..PAIRS).filter(|&i| tb[i] < ta[i]).count();
    println!(
        "PASS resident_range target={target} pack={pack} nonces={COUNT} words={words} group={GROUP} pairs={PAIRS} warmup=1 order=AB,BA first_base={} a_upload_bytes={a_bytes} b_upload_bytes={b_bytes} read_bytes={read_bytes} submissions={SUBMITS} measured_submissions={measured_submissions} checked_words={} hits={hits} a_median_ns={ma} b_median_ns={mb} speedup={:.6} paired_wins={wins} a_ns={} b_ns={} a_prep_ns={} b_prep_ns={} a_write_ns={} b_write_ns={} a_dispatch_ns={} b_dispatch_ns={} a_read_ns={} b_read_ns={} reference_ns={} verify_ns={}",
        base + COUNT as u32,
        2 * words * PAIRS,
        ma as f64 / mb as f64,
        raw(ta),
        raw(tb),
        raw(a.map(|x| x.prep)),
        raw(b.map(|x| x.prep)),
        raw(a.map(|x| x.write)),
        raw(b.map(|x| x.write)),
        raw(a.map(|x| x.dispatch)),
        raw(b.map(|x| x.dispatch)),
        raw(a.map(|x| x.read)),
        raw(b.map(|x| x.read)),
        raw(reference),
        raw(verify),
    );
    Ok(())
}

fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [target] = args.as_slice() else {
        return Err("usage: resident_range <PCI> | resident_range --software".into());
    };
    let start = Instant::now();
    let mut gpu = if target == "--software" {
        Arena::software()?
    } else {
        std::env::var("GCL_REQUIRE_PCI").map_err(|_| "set GCL_REQUIRE_PCI to the target PCI")?;
        // Arena::open canonicalizes and compares both PCI addresses.
        Arena::open(target)?
    };
    let open_ns = ns(start);
    let start = Instant::now();
    let ids = kernels(&mut gpu)?;
    let kernels_ns = ns(start);
    let target = if target == "--software" {
        "software"
    } else {
        target
    };
    println!(
        "INIT resident_range target={target} open_ns={open_ns} kernels_ns={kernels_ns} clock=host_elapsed"
    );
    for pack in PACKS {
        edges(&mut gpu, ids, pack).map_err(|e| format!("edge pack={pack}: {e}"))?;
        measure(&mut gpu, ids, target, pack).map_err(|e| format!("bench pack={pack}: {e}"))?;
    }
    for id in ids {
        gpu.drop_kernel(id)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_coverage_through_last_nonce() {
        for pack in PACKS {
            for count in 1..=(GROUP as usize + 2) * pack {
                let base = u32::MAX - (count - 1) as u32;
                let blocks = split(base, count, pack).unwrap();
                assert_eq!(
                    blocks.len(),
                    usize::from(count >= pack) + usize::from(count % pack != 0)
                );
                let mut next = u64::from(base);
                for block in blocks {
                    assert!(block.words > 0 && (1..=pack).contains(&block.pack));
                    assert_eq!(u64::from(block.base), next);
                    assert!(block.pack == pack || block.words == 1);
                    next += (block.words * block.pack) as u64;
                }
                assert_eq!(next, 1u64 << 32);
                assert!(split(base, count + 1, pack).is_err());
            }
        }
    }

    #[test]
    fn reject_invalid_ranges_and_packs() {
        for (count, pack) in [(0, 1), (1, 0), (1, 3), (COUNT + 1, 1), (usize::MAX, 32)] {
            assert!(split(0, count, pack).is_err());
        }
        for pack in PACKS {
            assert_eq!(
                split(0, COUNT, pack).unwrap(),
                [Block {
                    base: 0,
                    words: COUNT / pack,
                    pack
                }]
            );
        }
    }

    #[test]
    fn sparse_tail_mask_is_exact() {
        let a = split(17, 35, 32).unwrap();
        assert_eq!(
            a[1],
            Block {
                base: 49,
                words: 1,
                pack: 3
            }
        );
        assert_eq!(masks(&[0, u32::MAX, 0], a[1].pack), [5]);
    }
}
