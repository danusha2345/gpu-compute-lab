// SPDX-License-Identifier: GPL-2.0-only
//! SM86 CUDA control. One upload, alternating VRAM pages and one final readback.
//! rustc --edition 2024 -D warnings -O lab/gr-chain-cuda.rs -o gr-chain-cuda -l cuda
//! GCL_REQUIRE_PCI=$pci ./gr-chain-cuda "$pci" [interpreter.cubin]
//! rustc --edition 2024 -D warnings -O --cfg replay_only lab/gr-chain-cuda.rs -o reference
//! ./reference --reference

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
    fn build() -> Result<Self> {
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
        for seq in 0..JOBS {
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
        if history != 0xe556_be52 || digests(&expected) != FINAL {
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

fn fields([a, b]: [u32; 2]) -> String {
    format!(
        "jobs={JOBS} cycle=3,0,2 n={N} words={} last=B a_crc32={a:08x} b_crc32={b:08x}",
        JOBS * N as usize
    )
}

#[cfg(any(test, not(replay_only)))]
fn execute(mut dispatch: impl FnMut(usize, usize, usize) -> Result<u64>) -> Result<u64> {
    let mut elapsed = 0u64;
    for seq in 0..JOBS {
        let (src, dst, ops) = schedule(seq);
        let ns = dispatch(src, dst, ops).map_err(|e| format!("seq={seq} {e}"))?;
        if ns == 0 {
            return Err(format!("seq={seq} zero duration"));
        }
        elapsed = elapsed.checked_add(ns).ok_or("time overflow")?;
    }
    Ok(elapsed)
}

#[cfg(not(any(test, replay_only)))]
fn measure(pci: &str, path: &str) -> Result<()> {
    let addr = program::reference::identity::canonical_pci(pci)?;
    let plan = Plan::build()?;
    let mut actual: Vec<u8> = plan.expected.iter().map(|b| !b).collect();
    let (ns, result) = program::cuda::with_device(&addr, path, LEN, |device| {
        device.upload(&plan.upload)?;
        let ns = execute(|from, to, ops| device.dispatch(from, to, ops))?;
        device.read(&mut actual)?;
        Ok((ns, plan.verify(&actual)?))
    })?;
    println!(
        "CUDA_GR_CHAIN pci={addr} {} uploads=1 readbacks=1 checked={LEN} elapsed_ns={ns} rc=0",
        fields(result)
    );
    println!("PASS CUDA_GR_CHAIN pci={addr} launches={JOBS} cleanup=ok");
    Ok(())
}

#[cfg(not(test))]
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [mode] if mode == "--reference" => {
            let plan = Plan::build()?;
            println!(
                "REFERENCE GR_CHAIN {} bytes={}",
                fields(digests(&plan.expected)),
                plan.upload.len()
            );
            Ok(())
        }
        #[cfg(not(replay_only))]
        [pci] => measure(pci, "target/ga102-cubins/interpreter.cubin"),
        #[cfg(not(replay_only))]
        [pci, path] => measure(pci, path),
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
        let plan = Plan::build().unwrap();
        assert_eq!(
            &plan.upload[..TOTAL],
            program::tagged_frames(3, TAG).unwrap().0
        );
        assert!(
            fields(plan.verify(&plan.expected).unwrap())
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
    fn synchronous_alternation_wrap_and_stop_on_error() {
        let mut launches = 0;
        let ns = execute(|from, to, ops| {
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
        let err = execute(|_, _, _| {
            calls += 1;
            if calls == 513 {
                Err("sync".into())
            } else {
                Ok(3)
            }
        });
        assert_eq!(calls, 513);
        assert_eq!(err.unwrap_err(), "seq=512 sync");
        assert!(execute(|_, _, _| Ok(u64::MAX)).is_err());
    }
}
