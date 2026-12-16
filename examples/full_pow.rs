//! Offline Vulkan SHA-256d control vectors. All hashes and target decisions
//! are read back, including rejected candidates. No external workloads.
use gpu_compute_lab::vulkan::Arena;
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, String>;
type Uint256 = [u8; 32]; // Most significant byte first (Bitcoin display order).
const GENESIS: u32 = 2_083_236_893;
const LIMIT: u32 = 257;
const RECORD: usize = 9;
const WORDS: usize = LIMIT as usize * RECORD + 2; // Always leave two guard words.
const POISON: u32 = 0xa5a5_a5a5;

// Only for fixed, in-tree hexadecimal literals.
fn hex<const N: usize>(s: &str) -> [u8; N] {
    assert_eq!(s.len(), 2 * N);
    std::array::from_fn(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
}

#[derive(Clone, Copy)]
struct Case {
    header: [u8; 76],
    base: u32,
    count: u32,
    target: Uint256,
}

impl Case {
    fn genesis() -> Self {
        Self {
            header: hex(concat!(
                "01000000",
                "0000000000000000000000000000000000000000000000000000000000000000",
                "3ba3edfd7a7b12b27ac72c3e67768f617fc81bc3888a51323a9fb8aa4b1e5e4a",
                "29ab5f49ffff001d",
            )),
            base: GENESIS,
            count: 1,
            // nBits 0x1d00ffff, expanded explicitly for the genesis block.
            target: hex("00000000ffff0000000000000000000000000000000000000000000000000000"),
        }
    }

    fn validate(&self) -> Result<()> {
        if !(1..=LIMIT).contains(&self.count) || self.base.checked_add(self.count - 1).is_none() {
            return Err("empty, oversized or wrapping nonce range".into());
        }
        Ok(())
    }

    fn cpu_hash(&self, nonce: u32) -> Uint256 {
        let mut block = [0; 80];
        block[..76].copy_from_slice(&self.header);
        block[76..].copy_from_slice(&nonce.to_le_bytes());
        let mut digest: Uint256 = Sha256::digest(Sha256::digest(block)).into();
        digest.reverse();
        digest
    }

    fn upload(&self) -> [u8; 1024] {
        let mut job = [0; 1024];
        job[..76].copy_from_slice(&self.header);
        job[76..80].copy_from_slice(&self.count.to_be_bytes());
        job[80..112].copy_from_slice(&self.target);
        // Shader reads numeric big-endian words from little-endian storage.
        for word in job.as_chunks_mut::<4>().0 {
            word.reverse();
        }
        job
    }
}

// At the first unequal word, choose the opposite extreme for every lower
// word. This exposes a comparison in the wrong direction or using only a prefix.
fn bound(hash: Uint256, limb: usize, above: bool) -> Result<Uint256> {
    let mut target = hash;
    let (words, _) = target.as_chunks_mut::<4>();
    let value = u32::from_be_bytes(words[limb]);
    let next = if above {
        value.checked_add(1)
    } else {
        value.checked_sub(1)
    };
    words[limb] = next
        .ok_or("unsuitable limb in fixed test vector")?
        .to_be_bytes();
    words[limb + 1..].fill(if above { [0; 4] } else { [255; 4] });
    Ok(target)
}

fn cases() -> Result<Vec<Case>> {
    let genesis = Case::genesis();
    let valid = hex("000000000019d6689c085ae165831e934ff763ae46a2a6c172b3f1b60a8ce26f");
    let adjacent = hex("9b227a4a5daa0cbae6874144bc5d7797d0513e320aceadeb3b06304971a41b1c");
    if genesis.cpu_hash(GENESIS) != valid
        || valid > genesis.target
        || genesis.cpu_hash(GENESIS + 1) != adjacent
        || adjacent <= genesis.target
    {
        return Err("genesis or adjacent nonce reference mismatch".into());
    }
    let mut jobs = vec![
        genesis,
        Case {
            base: GENESIS + 1,
            ..genesis
        },
        Case {
            target: valid,
            ..genesis
        },
        Case {
            target: bound(valid, 7, false)?,
            ..genesis
        }, // hash - 1
        Case {
            target: bound(valid, 7, true)?,
            ..genesis
        }, // hash + 1
        Case {
            base: GENESIS - 64,
            count: 129,
            ..genesis
        },
    ];
    for limb in 0..8 {
        for above in [false, true] {
            jobs.push(Case {
                base: GENESIS + 1,
                target: bound(adjacent, limb, above)?,
                ..genesis
            });
        }
    }
    let mut changed = genesis.header;
    changed[35] ^= 1;
    changed[68] ^= 1;
    let mut half = [0; 32];
    half[0] = 0x80;
    for (base, count, target) in [
        (0, 1, [0; 32]),
        (0x00ff_ffc0, 127, half),
        (0x7fff_ffc0, 128, half),
        (u32::MAX - 256, 257, half),
        (u32::MAX, 1, [255; 32]),
    ] {
        jobs.push(Case {
            header: changed,
            base,
            count,
            target,
        });
    }
    Ok(jobs)
}

fn verify(job: &Case, bytes: &[u8]) -> Result<usize> {
    job.validate()?;
    if bytes.len() != 4 * WORDS {
        return Err("wrong readback length".into());
    }
    let (records, tail) = bytes.split_at(job.count as usize * RECORD * 4);
    if tail.iter().any(|&b| b != POISON as u8) {
        return Err("write past active nonce range".into());
    }
    let mut hits = 0;
    for (i, record) in records.as_chunks::<{ RECORD * 4 }>().0.iter().enumerate() {
        let nonce = job.base + i as u32;
        let hash = job.cpu_hash(nonce);
        for (j, word) in record[..32].as_chunks::<4>().0.iter().enumerate() {
            if u32::from_le_bytes(*word).to_be_bytes() != hash[4 * j..4 * j + 4] {
                return Err(format!("SHA-256d mismatch nonce={nonce:#010x} limb={j}"));
            }
        }
        let accept = hash <= job.target;
        if record[32..] != u32::from(accept).to_le_bytes() {
            return Err(format!(
                "target mismatch nonce={nonce:#010x} expected={accept}"
            ));
        }
        hits += usize::from(accept);
    }
    Ok(hits)
}

struct Control {
    arena: Arena,
    kernel: u64,
    buffers: [u64; 3],
}

impl Control {
    fn new(mut arena: Arena) -> Result<Self> {
        let (chunks, rest) = include_bytes!("shaders/full_pow.spv").as_chunks::<4>();
        if !rest.is_empty() {
            return Err("unaligned SPIR-V".into());
        }
        let code: Vec<_> = chunks.iter().copied().map(u32::from_le_bytes).collect();
        // SAFETY: bundled, Vulkan 1.1 validated main, local size ID 0, push n
        // and three Arena SSBOs. i < n/9 guarantees nonempty source[0],
        // disjoint destination[9*i..9*i+9] within n and fixed job[0..28].
        let kernel = unsafe { arena.create_kernel(&code, 128)? };
        let buffers = [
            arena.alloc(WORDS * 4)?,
            arena.alloc(WORDS * 4)?,
            arena.alloc(1024)?,
        ];
        Ok(Self {
            arena,
            kernel,
            buffers,
        })
    }

    fn run(&mut self, job: &Case) -> Result<usize> {
        job.validate()?;
        let [src, dst, table] = self.buffers;
        self.arena.write(src, 0, &job.base.to_le_bytes())?;
        self.arena.write(table, 0, &job.upload())?;
        self.arena.fill(dst, 0, 4 * WORDS, POISON)?;
        self.arena
            .dispatch(self.kernel, self.buffers, WORDS as u32)?;
        let mut bytes = vec![0; 4 * WORDS];
        self.arena.read(dst, 0, &mut bytes)?;
        verify(job, &bytes)
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [device] = args.as_slice() else {
        return Err("usage: full_pow --software | full_pow <PCI>".into());
    };
    let jobs = cases()?;
    let arena = if device == "--software" {
        Arena::software()?
    } else {
        std::env::var("GCL_REQUIRE_PCI").map_err(|_| "set GCL_REQUIRE_PCI to the target PCI")?;
        Arena::open(device)?
    };
    let mut control = Control::new(arena)?;
    let before = control.arena.submissions();
    let wraps = Case {
        base: u32::MAX,
        count: 2,
        ..Case::genesis()
    };
    if control.run(&wraps).is_ok() || before != control.arena.submissions() {
        return Err("nonce overflow must be rejected before any submission".into());
    }
    let mut hits = Vec::with_capacity(jobs.len());
    let mut hashes = 0;
    for (idx, job) in jobs.iter().enumerate() {
        hits.push(
            control
                .run(job)
                .map_err(|err| format!("case {idx}: {err}"))?,
        );
        hashes += job.count as usize;
    }
    let submits = control.arena.submissions() - before;
    if !hits.starts_with(&[1, 0, 1, 0, 1, 1]) {
        return Err("unexpected positive/negative or boundary result".into());
    }
    let accepted = hits.iter().sum::<usize>();
    control.arena.drop_kernel(control.kernel)?;
    for buffer in control.buffers {
        control.arena.free(buffer)?;
    }
    let target = if device == "--software" {
        "software"
    } else {
        device
    };
    println!(
        "PASS full_pow target={target} bits=256 cases={} hashes={hashes} accepted={accepted} rejected={} genesis={} adjacent={} equal={} below={} limbs=8 overflow=blocked guards=ok submissions={submits}",
        jobs.len(),
        hashes - accepted,
        hits[0],
        hits[1],
        hits[2],
        hits[3]
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genesis_and_inclusive_target() {
        let jobs = cases().unwrap();
        let hash = jobs[0].cpu_hash(GENESIS);
        assert!(jobs[0].target >= hash);
        assert!(jobs[1].target < jobs[1].cpu_hash(GENESIS + 1));
        assert_eq!(jobs[2].target, hash);
        let mut below = hash;
        below[31] -= 1;
        assert_eq!(jobs[3].target, below);
        let mut above = hash;
        above[31] += 1;
        assert_eq!(jobs[4].target, above);
        assert_eq!(jobs.len(), 27);
        assert_eq!(jobs.iter().map(|j| j.count).sum::<u32>(), 664);
    }

    #[test]
    fn first_difference_decides_even_with_opposite_suffix() {
        let hash = Case::genesis().cpu_hash(GENESIS + 1);
        for j in 0..8 {
            let lower = bound(hash, j, false).unwrap();
            let upper = bound(hash, j, true).unwrap();
            assert_eq!(&lower[..4 * j], &hash[..4 * j]);
            assert_eq!(&upper[..4 * j], &hash[..4 * j]);
            assert!(lower < hash && hash < upper);
            let suffix = 4 * (j + 1);
            if suffix < 32 {
                assert!(lower[suffix..] > hash[suffix..]);
                assert!(upper[suffix..] < hash[suffix..]);
            }
        }
    }

    #[test]
    fn nonce_boundaries() {
        for (base, count, ok) in [
            (0, 0, false),
            (0, LIMIT + 1, false),
            (u32::MAX, 1, true),
            (u32::MAX, 2, false),
            (u32::MAX - 256, 257, true),
            (u32::MAX - 255, 257, false),
        ] {
            assert_eq!(
                Case {
                    base,
                    count,
                    ..Case::genesis()
                }
                .validate()
                .is_ok(),
                ok
            );
        }
    }

    #[test]
    fn readback_checks_every_byte_and_guard() {
        let job = Case::genesis();
        let mut bytes = vec![0xa5; WORDS * 4];
        let mut hash = job.cpu_hash(GENESIS);
        for word in hash.as_chunks_mut::<4>().0 {
            word.reverse();
        }
        bytes[..32].copy_from_slice(&hash);
        bytes[32..36].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!(verify(&job, &bytes), Ok(1));
        for i in (0..37).chain([bytes.len() - 1]) {
            bytes[i] ^= 1;
            assert!(
                verify(&job, &bytes).is_err(),
                "missed corruption at byte {i}"
            );
            bytes[i] ^= 1;
        }
        assert!(verify(&job, &bytes[..36]).is_err());
    }
}
