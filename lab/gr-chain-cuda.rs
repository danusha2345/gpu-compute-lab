// SPDX-License-Identifier: GPL-2.0-only
//! SM86 CUDA control. One upload, alternating VRAM pages and one final readback.
//! rustc --edition 2024 -D warnings -O lab/gr-chain-cuda.rs -o gr-chain-cuda -l cuda
//! GCL_REQUIRE_PCI=$pci ./gr-chain-cuda [--batch 2|4|8] [--jobs 1..4096] "$pci" [interpreter.cubin]
//! rustc --edition 2024 -D warnings -O --cfg replay_only lab/gr-chain-cuda.rs -o reference
//! ./reference --reference [--jobs 1..4096]

#[path = "../kernel/program_code.rs"]
mod code;
#[path = "gr-program-cuda.rs"]
#[allow(dead_code)]
mod program;
use program::reference::{DST as B, PAGE, SRC as A, extend_crc32};
use program::{BASE, N, OPS, TAG, TOTAL};
#[cfg(test)]
use program::{gpfifo, nv_mmu};

type Result<T> = std::result::Result<T, String>;
const JOBS: usize = 519;
const CYCLE: [usize; 3] = [3, 0, 2];
// Pages A and B have guards on both sides. Each of the three immutable
// programs likewise occupies its own zero-padded page between guards.
const LEN: usize = TOTAL + 4 * PAGE;
const INITIAL: [u32; 2] = [0xcef1_3743, 0x3fd9_4290];
const FINAL: [u32; 2] = [0x549f_de87, 0xde76_89c5];

fn schedule(seq: usize) -> (usize, usize, usize) {
    let (src, dst) = if seq % 2 == 0 { (A, B) } else { (B, A) };
    (src, dst, OPS + 2 * PAGE * (seq % CYCLE.len()))
}

fn digests(image: &[u8]) -> [u32; 2] {
    [A, B].map(|at| extend_crc32(0, &image[at..at + PAGE]))
}

struct Plan {
    upload: Vec<u8>,
    expected: Vec<u8>,
}

impl Plan {
    fn build(jobs: usize) -> Result<Self> {
        if !(1..=4096).contains(&jobs) {
            return Err("invalid jobs".into());
        }
        let (mut upload, _) = program::tagged_frames(3, TAG)?;
        upload.extend((TOTAL..LEN).map(|i| (i % 251) as u8 ^ (i / PAGE) as u8 ^ 3));
        if digests(&upload) != INITIAL {
            return Err("initial page CRC mismatch".into());
        }
        let mut lengths = [0; 3];
        for (i, id) in CYCLE.into_iter().enumerate() {
            let at = schedule(i).2;
            let bytes = program::program(id)?;
            code::verify(&bytes).map_err(|e| format!("program={id} invalid code {e}"))?;
            lengths[i] = bytes.len();
            upload[at..at + PAGE].fill(0);
            upload[at..at + bytes.len()].copy_from_slice(&bytes);
        }
        // Compute and independently check each active word before entering
        // CUDA. Neither the inactive page tails nor the guards are rewritten.
        let mut expected = upload.clone();
        let mut history = 0;
        for seq in 0..jobs {
            let (src, dst, ops) = schedule(seq);
            let slot = seq % CYCLE.len();
            let bytecode = &upload[ops..ops + lengths[slot]];
            for i in 0..N as usize {
                let read = src + i * 4;
                let write = dst + i * 4;
                let x = u32::from_le_bytes(expected[read..read + 4].try_into().unwrap());
                let index = BASE.wrapping_add(i as u32);
                let y = program::transform(CYCLE[slot], x, index)?;
                if code::run(bytecode, x, index) != Ok(y) {
                    return Err(format!("host disagreement seq={seq} word={i}"));
                }
                expected[write..write + 4].copy_from_slice(&y.to_le_bytes());
            }
            history = extend_crc32(history, &expected[dst..dst + PAGE]);
        }
        // Independent Python zlib.crc32 vectors. History is host-only.
        let vector = match jobs {
            JOBS => Some((0xe556_be52, FINAL)),
            1031 => Some((0x5555_f302, [0x9504_d162, 0x01af_4a51])),
            4096 => Some((0xec6b_5dd8, [0x9fbb_24af, 0xe58f_1569])),
            _ => None,
        };
        if vector.is_some_and(|v| v != (history, digests(&expected))) {
            return Err(format!("reference drift history={history:08x}"));
        }
        Ok(Self { upload, expected })
    }

    #[cfg(any(test, not(replay_only)))]
    fn verify(&self, image: &[u8]) -> Result<[u32; 2]> {
        program::compare_bytes(image, &self.expected, LEN)?;
        Ok(digests(image))
    }
}

fn fields(jobs: usize, [a, b]: [u32; 2]) -> String {
    format!(
        "jobs={jobs} cycle=3,0,2 n={N} words={} last={} a_crc32={a:08x} b_crc32={b:08x}",
        jobs * N as usize,
        if jobs % 2 == 0 { "A" } else { "B" }
    )
}

#[cfg(any(test, not(replay_only)))]
fn execute(
    count: usize,
    batch: usize,
    mut dispatch: impl FnMut(&[(usize, usize, usize)]) -> Result<u64>,
) -> Result<u64> {
    if !(1..=4096).contains(&count) || !matches!(batch, 1 | 2 | 4 | 8) {
        return Err("invalid batch".into());
    }
    let mut elapsed = 0u64;
    let mut group = [(0, 0, 0); 8];
    for seq in (0..count).step_by(batch) {
        let jobs = &mut group[..batch.min(count - seq)];
        for (i, job) in jobs.iter_mut().enumerate() {
            *job = schedule(seq + i);
        }
        let ns = dispatch(jobs).map_err(|e| format!("seq={seq} {e}"))?;
        if ns == 0 {
            return Err(format!("seq={seq} zero duration"));
        }
        elapsed = elapsed.checked_add(ns).ok_or("time overflow")?;
    }
    Ok(elapsed)
}

#[cfg(not(any(test, replay_only)))]
fn measure(pci: &str, path: &str, batch: usize, jobs: usize) -> Result<()> {
    let addr = program::reference::identity::canonical_pci(pci)?;
    let plan = Plan::build(jobs)?;
    let mut actual: Vec<u8> = plan.expected.iter().map(|b| !b).collect();
    let (ns, result) = program::cuda::with_device(&addr, path, LEN, |device| {
        device.upload(&plan.upload)?;
        let ns = execute(jobs, batch, |jobs| device.dispatch_group(jobs))?;
        device.read(&mut actual)?;
        Ok((ns, plan.verify(&actual)?))
    })?;
    let extra = if batch == 1 {
        String::new()
    } else {
        format!(
            " batch={batch} syncs={} tail={}",
            jobs.div_ceil(batch),
            jobs % batch
        )
    };
    println!(
        "CUDA_GR_CHAIN pci={addr} {}{extra} uploads=1 readbacks=1 checked={LEN} elapsed_ns={ns} rc=0",
        fields(jobs, result)
    );
    println!("PASS CUDA_GR_CHAIN pci={addr} launches={jobs} cleanup=ok");
    Ok(())
}

fn length(args: &[String]) -> Result<(usize, &[String])> {
    match args {
        [flag, n, rest @ ..] if flag == "--jobs" => {
            let jobs = n
                .parse::<usize>()
                .ok()
                .filter(|x| (1..=4096).contains(x) && x.to_string() == *n)
                .ok_or("expected jobs 1..4096")?;
            Ok((jobs, rest))
        }
        [flag] if flag == "--jobs" => Err("missing jobs".into()),
        _ => Ok((JOBS, args)),
    }
}

#[cfg(any(test, not(replay_only)))]
fn parse(args: &[String]) -> Result<(&str, &str, usize, usize)> {
    let (batch, rest) = match args {
        [flag, n, rest @ ..] if flag == "--batch" => (
            match n.as_str() {
                "2" => 2,
                "4" => 4,
                "8" => 8,
                _ => return Err("expected batch 2, 4 or 8".into()),
            },
            rest,
        ),
        _ => (1, args),
    };
    let (jobs, rest) = length(rest)?;
    let default = "target/ga102-cubins/interpreter.cubin";
    match rest {
        [pci] if !pci.starts_with('-') => Ok((pci, default, batch, jobs)),
        [pci, path] if !pci.starts_with('-') && !path.starts_with("--") => {
            Ok((pci, path, batch, jobs))
        }
        _ => Err("expected [--batch 2|4|8] [--jobs 1..4096] PCI [interpreter.cubin]".into()),
    }
}

#[cfg(not(test))]
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [mode, opts @ ..] if mode == "--reference" => {
            let (jobs, rest) = length(opts)?;
            if !rest.is_empty() {
                return Err("expected --reference [--jobs 1..4096]".into());
            }
            let plan = Plan::build(jobs)?;
            println!(
                "REFERENCE GR_CHAIN {} bytes={}",
                fields(jobs, digests(&plan.expected)),
                plan.upload.len()
            );
            Ok(())
        }
        #[cfg(not(replay_only))]
        rest => {
            let (pci, path, batch, jobs) = parse(rest)?;
            measure(pci, path, batch, jobs)
        }
        #[cfg(replay_only)]
        _ => Err("expected PCI [interpreter.cubin] or --reference".into()),
    }
}

#[cfg(not(test))]
fn main() {
    if let Err(e) = run() {
        eprintln!("FAIL CUDA_GR_CHAIN {e}");
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_input_and_final_guards() {
        let plan = Plan::build(JOBS).unwrap();
        assert_eq!(
            &plan.upload[..TOTAL],
            program::tagged_frames(3, TAG).unwrap().0
        );
        assert!(
            fields(JOBS, plan.verify(&plan.expected).unwrap())
                .contains("a_crc32=549fde87 b_crc32=de7689c5")
        );
        assert!(plan.verify(&plan.upload).is_err());
        assert!(plan.verify(&plan.expected[..LEN - 1]).is_err());
        let mut image = plan.expected.clone();
        for i in 0..LEN {
            if ![A, B]
                .iter()
                .any(|&at| (at..at + N as usize * 4).contains(&i))
            {
                assert_eq!(image[i], plan.upload[i]);
            }
        }
        for i in (0..13).map(|p| p * PAGE).chain([A + 516, B + 516, LEN - 1]) {
            image[i] ^= 1;
            assert!(plan.verify(&image).is_err());
            image[i] ^= 1;
        }
    }

    #[test]
    fn groups_and_tail() {
        for (batch, syncs, tail) in [(2, 260, 1), (4, 130, 3), (8, 65, 7)] {
            let args = [
                "--batch".to_string(),
                batch.to_string(),
                "pci".to_string(),
                "file".to_string(),
            ];
            assert_eq!(parse(&args).unwrap(), ("pci", "file", batch, JOBS));
            let (mut seq, mut count) = (0, 0);
            let ns = execute(JOBS, batch, |jobs| {
                count += 1;
                assert_eq!(jobs.len(), if count == syncs { tail } else { batch });
                for &job in jobs {
                    assert_eq!(job, schedule(seq));
                    seq += 1;
                }
                Ok(10)
            })
            .unwrap();
            assert_eq!((seq, count, ns), (519, syncs, syncs * 10));
            let mut calls = 0;
            assert!(
                execute(JOBS, batch, |_| {
                    calls += 1;
                    if calls == 2 {
                        Err("sync".into())
                    } else {
                        Ok(10)
                    }
                })
                .is_err()
            );
            assert_eq!(calls, 2);
        }
        assert_eq!(parse(&["pci".into()]).unwrap().2, 1);
        for n in [0, 3, 7, 9] {
            assert!(parse(&["--batch".into(), n.to_string(), "pci".into()]).is_err());
            assert!(execute(JOBS, n, |_| panic!()).is_err());
        }
        assert!(execute(JOBS, 8, |_| Ok(0)).is_err());
    }

    #[test]
    fn synchronous_alternation_wrap_and_stop_on_error() {
        let mut launches = 0;
        let ns = execute(JOBS, 1, |jobs| {
            assert_eq!(jobs.len(), 1);
            let (from, to, ops) = jobs[0];
            let pair = if launches % 2 == 0 {
                (PAGE, 4 * PAGE)
            } else {
                (4 * PAGE, PAGE)
            };
            assert_eq!((from, to), pair);
            assert_eq!(ops, [7, 9, 11][launches % 3] * PAGE);
            launches += 1;
            Ok(10)
        })
        .unwrap();
        assert_eq!((launches, ns), (519, 5190));
        let mut calls = 0;
        let err = execute(JOBS, 1, |_| {
            calls += 1;
            if calls == 513 {
                Err("sync".into())
            } else {
                Ok(3)
            }
        });
        assert_eq!(calls, 513);
        assert_eq!(err.unwrap_err(), "seq=512 sync");
        assert!(execute(JOBS, 1, |_| Ok(u64::MAX)).is_err());
    }

    #[test]
    fn ranges_and_anchors() {
        let args = ["--batch", "8", "--jobs", "1031", "pci", "file"].map(String::from);
        assert_eq!(parse(&args).unwrap(), ("pci", "file", 8, 1031));
        for n in ["-1", "+1", "0", "00", "4097", "18446744073709551616", "no"] {
            assert!(length(&["--jobs".into(), n.into()]).is_err());
        }
        for jobs in [1, 2, 7, 8, 9, 1031, 4096] {
            let plan = Plan::build(jobs).unwrap();
            let data = fields(jobs, plan.verify(&plan.expected).unwrap());
            if jobs == 1031 {
                assert_eq!(
                    data,
                    "jobs=1031 cycle=3,0,2 n=129 words=132999 last=B a_crc32=9504d162 b_crc32=01af4a51"
                );
            }
            assert!(data.contains(if jobs % 2 == 0 { "last=A" } else { "last=B" }));
            let mut seq = 0;
            let calls = execute(jobs, 8, |group| {
                assert_eq!(group.len(), (jobs - seq).min(8));
                for &item in group {
                    assert_eq!(item, schedule(seq));
                    seq += 1;
                }
                Ok(1)
            })
            .unwrap();
            assert_eq!(seq, jobs);
            assert_eq!(calls as usize, jobs.div_ceil(8));
        }
    }
}
