// SPDX-License-Identifier: GPL-2.0-only
//! Matched SM86 CUDA control. One private CUDA context, 519 synchronous commands.
//! rustc --edition 2024 -D warnings -O lab/gr-series-cuda.rs -o gr-series-cuda -l cuda
//! GCL_REQUIRE_PCI=$pci ./gr-series-cuda "$pci" [interpreter.cubin]
//! rustc --edition 2024 -D warnings -O --cfg replay_only lab/gr-series-cuda.rs -o replay
//! ./replay --reference
//! ./replay --replay LOG PCI [PCI ...]

#[path = "gr-program-cuda.rs"]
#[allow(dead_code)]
mod program;
use program::reference::{DST, PAGE, extend_crc32, identity};
use program::{N, TAG, TOTAL};
#[cfg(test)]
use program::{gpfifo, nv_mmu};

type Result<T> = std::result::Result<T, String>;
const JOBS: u32 = 519;
const CYCLE: [usize; 3] = [3, 0, 2];
// Python zlib.crc32 over successive complete LE DST pages. The two
// checkpoints straddle the native GPFIFO wrap. Include the inactive tail.
const CRC: [(u32, u32); 4] = [
    (3, 0xc0d3_eaaa),
    (512, 0x5d35_8c3c),
    (513, 0x8f26_83b3),
    (JOBS, 0x2221_315e),
];

fn series(mut submit: impl FnMut(usize, u32) -> Result<Vec<u8>>) -> Result<u32> {
    let mut dst = 0;
    for seq in 0..JOBS {
        let id = CYCLE[seq as usize % CYCLE.len()];
        let tag = TAG + seq;
        let actual =
            submit(id, tag).map_err(|e| format!("seq={seq} program={id} tag={tag:08x} {e}"))?;
        if actual.len() != TOTAL {
            return Err(format!("seq={seq} incomplete readback"));
        }
        dst = extend_crc32(dst, &actual[DST..DST + PAGE]);
        for (jobs, wanted) in CRC {
            if jobs == seq + 1 && wanted != dst {
                return Err(format!(
                    "seq={seq} dst_crc32={dst:08x} expected={wanted:08x}"
                ));
            }
        }
    }
    Ok(dst)
}

fn reference() -> Result<u32> {
    series(|id, tag| Ok(program::tagged_frames(id, tag)?.1))
}

fn fields(dst: u32) -> String {
    format!(
        "jobs={JOBS} cycle=3,0,2 n={N} words={} first_tag={TAG:08x} last_tag={:08x} prechecked={} checked={} dst_crc32={dst:08x}",
        JOBS * N,
        TAG + JOBS - 1,
        JOBS as usize * TOTAL,
        JOBS as usize * TOTAL
    )
}

fn log(pci: &str, dst: u32, ns: u64) -> String {
    format!(
        "CUDA_GR_SERIES pci={pci} {} elapsed_ns={ns} rc=0\nPASS CUDA_GR_SERIES pci={pci} launches={JOBS} cleanup=ok\n",
        fields(dst)
    )
}

// Replay verifies deterministic fields and format. The duration is observational.
fn replay(mut input: &str, devices: &[String]) -> Result<String> {
    if devices.is_empty() {
        return Err("missing PCI list".into());
    }
    let dst = reference()?;
    let mut seen = std::collections::BTreeSet::new();
    for pci in devices {
        if identity::canonical_pci(pci)? != *pci || !seen.insert(pci) {
            return Err(format!("noncanonical or duplicate PCI address {pci}"));
        }
        let ns = input
            .lines()
            .next()
            .and_then(|line| line.split_once(" elapsed_ns="))
            .and_then(|(_, tail)| tail.strip_suffix(" rc=0"))
            .and_then(|field| field.parse::<u64>().ok())
            .filter(|&v| v >= u64::from(JOBS))
            .ok_or("missing or invalid elapsed_ns")?;
        input = input
            .strip_prefix(&log(pci, dst, ns))
            .ok_or_else(|| format!("series replay mismatch pci={pci}"))?;
    }
    if !input.is_empty() {
        return Err("extra series log data".into());
    }
    Ok(format!(
        "PASS CUDA_GR_SERIES replay devices={} dst_crc32={dst:08x}",
        devices.len()
    ))
}

#[cfg(not(any(test, replay_only)))]
fn measure(pci: &str, path: &str) -> Result<String> {
    let mut total = 0u64;
    let dst = program::cuda::with_cuda(pci, path, |submit| {
        series(|id, tag| {
            // submit checks all nine pages before and after each command.
            // Only cuLaunchKernel + cuCtxSynchronize contribute to the sum.
            let sample = submit(id, tag)?;
            if sample.elapsed_ns == 0 {
                return Err("zero launch duration".into());
            }
            total = total
                .checked_add(sample.elapsed_ns)
                .ok_or("time overflow")?;
            Ok(sample.actual)
        })
    })?;
    Ok(log(pci, dst, total))
}

#[cfg(not(test))]
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [mode] if mode == "--reference" => println!("REFERENCE GR_SERIES {}", fields(reference()?)),
        [mode, file, devices @ ..] if mode == "--replay" => {
            let input = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
            println!("{}", replay(&input, devices)?);
        }
        #[cfg(not(replay_only))]
        [pci] | [pci, _] => {
            let addr = identity::canonical_pci(pci)?;
            let path = args
                .get(1)
                .map_or("target/ga102-cubins/interpreter.cubin", String::as_str);
            print!("{}", measure(&addr, path)?);
        }
        _ => {
            return Err(
                "expected PCI [interpreter.cubin], --reference or --replay LOG PCI [PCI ...]"
                    .into(),
            );
        }
    }
    Ok(())
}

#[cfg(not(test))]
fn main() {
    if let Err(e) = run() {
        eprintln!("FAIL CUDA_GR_SERIES {e}");
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_order_tag_and_crc() {
        let mut seq = 0;
        let result = series(|id, tag| {
            assert_eq!(id, [3, 0, 2][seq as usize % 3]);
            assert_eq!(tag, 0x9c31_0086 + seq);
            seq += 1;
            let (before, after) = program::tagged_frames(id, tag)?;
            let end = DST + 4 * N as usize;
            assert_eq!(before[end..], after[end..]);
            assert!(
                before[DST..end]
                    .iter()
                    .zip(&after[DST..end])
                    .all(|(&x, &y)| x == !y)
            );
            Ok(after)
        });
        assert_eq!(result.unwrap(), 0x2221_315e);
        assert_eq!(seq, 519);
    }

    #[test]
    fn bad_tail_and_partial_series_fail() {
        let result = series(|id, tag| {
            let mut out = program::tagged_frames(id, tag)?.1;
            if tag == TAG + 512 {
                out[DST + PAGE - 1] ^= 1;
            }
            Ok(out)
        });
        assert!(result.unwrap_err().starts_with("seq=512 "));
        assert!(series(|_, _| Ok(vec![0; TOTAL - 1])).is_err());
        assert!(
            series(|_, _| Err("sync".into()))
                .unwrap_err()
                .starts_with("seq=0 program=3")
        );
    }

    #[test]
    fn replay_checks_exact_results_and_completion() {
        let pci = "0000:01:00.0";
        let record = log(pci, 0x2221_315e, 1234567);
        let check = |s: &str| replay(s, &[pci.to_owned()]);
        check(&record).unwrap();
        for (from, to) in [
            ("2221315e", "2221315f"),
            ("1234567", "0"),
            ("cleanup=ok", "cleanup=error"),
        ] {
            assert!(check(&record.replace(from, to)).is_err());
        }
    }
}
