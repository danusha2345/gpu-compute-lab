// SPDX-License-Identifier: GPL-2.0-only
//! Matched CUDA control for the 1, 2, 4, 7 and 8 slot GCL launch profiles.
//! rustc --edition 2024 -D warnings -O lab/gr-batch-cuda.rs -o gr-batch-cuda -l cuda
//! GCL_REQUIRE_PCI=$pci ./gr-batch-cuda "$pci" [transform.cubin] > batches.log
//! rustc --edition 2024 -D warnings -O --cfg replay_only lab/gr-batch-cuda.rs -o replay
//! ./replay --replay batches.log PCI [PCI ...]
//! Each profile has a fresh private context. A group uses the default CUDA
//! stream with one cuLaunchKernel per active slot and one cuCtxSynchronize.
//! Group timings include host submission and waiting only. The first launch
//! is included. This does not measure overlap or GPU-only execution time.
#[path = "gr-cuda.rs"]
#[allow(dead_code)]
mod reference;
use reference::{Case, DST, PAGE, SRC, TOTAL, extend_crc32};
#[cfg(test)]
use reference::{gpfifo, nv_mmu};
use std::io::Read;
type Result<T> = std::result::Result<T, String>;

// Every profile restarts at sequence 0. Depth 1 is the synchronous control
// for the same 519 inputs and register usage as depths 7 and 8.
const PROFILES: [(usize, usize); 5] = [(2, 2), (16, 4), (519, 1), (519, 8), (519, 7)];

fn case(seq: usize) -> Case {
    let s = seq as u32;
    Case {
        n: [1, 127, 128, 129, 1023, 1024, 65, 257][seq % 8],
        base: 0xffff_fffeu32.wrapping_add(s.wrapping_mul(0x10001)),
        tag: 0x9c31_0086 + s,
        salt: s.wrapping_mul(0x9e37_79b9),
    }
}

#[derive(Default)]
struct Series {
    done: usize,
    groups: usize,
    words: u32,
    src: u32,
    dst: u32,
    elapsed: u64,
    min: u64,
    max: u64,
    log: String,
}

impl Series {
    // All depth slots have been read back and checked. Inactive slots do
    // not participate in the rolling SRC/DST CRCs of the submitted jobs.
    fn push(
        &mut self,
        pci: &str,
        jobs: usize,
        depth: usize,
        group: &[Case],
        data: &[u8],
        ns: u64,
    ) -> Result<()> {
        let first = self.done;
        if !PROFILES.contains(&(jobs, depth))
            || first >= jobs
            || first % depth != 0
            || data.len() != depth * TOTAL
            || group.len() != depth.min(jobs - first)
            || ns == 0
            || !group
                .iter()
                .copied()
                .eq((first..first + group.len()).map(case))
        {
            return Err(format!(
                "invalid group jobs={jobs} depth={depth} first={first}"
            ));
        }
        let count = group.len();
        self.elapsed = self.elapsed.checked_add(ns).ok_or("timing overflow")?;
        self.min = if self.groups == 0 {
            ns
        } else {
            self.min.min(ns)
        };
        self.max = self.max.max(ns);
        for (job, slot) in group.iter().zip(data.chunks_exact(TOTAL)) {
            self.words += job.n;
            self.src = extend_crc32(self.src, &slot[SRC..SRC + PAGE]);
            self.dst = extend_crc32(self.dst, &slot[DST..DST + PAGE]);
        }
        self.groups += 1;
        self.done += count;
        self.log.push_str(&format!(
            "CUDA_GR_BATCH_TIME pci={pci} jobs={jobs} depth={depth} first={first} count={count} dst_crc32={:08x} elapsed_ns={ns}\n",
            self.dst
        ));
        Ok(())
    }

    fn finish(mut self, pci: &str, jobs: usize, depth: usize) -> Result<String> {
        // Independent zlib.crc32 vectors over full 4 KiB pages in job order.
        let expected = match jobs {
            2 => (128, 0x96ef_45ef, 0xc778_18e8),
            16 => (5_508, 0x36dc_bf38, 0xa7d3_0154),
            519 => (178_753, 0x466c_00fb, 0xce2a_3de1),
            _ => return Err("unknown workload".into()),
        };
        if !PROFILES.contains(&(jobs, depth))
            || self.done != jobs
            || self.groups != jobs.div_ceil(depth)
            || (self.words, self.src, self.dst) != expected
        {
            return Err(format!(
                "invalid workload result jobs={jobs} depth={depth} done={} src={:08x} dst={:08x}",
                self.done, self.src, self.dst
            ));
        }
        let bytes = self.groups * depth * TOTAL;
        self.log.push_str(&format!(
            "CUDA_GR_BATCH pci={pci} jobs={jobs} depth={depth} groups={} tail={} words={} prechecked={bytes} checked={bytes} src_crc32={:08x} dst_crc32={:08x} min_ns={} max_ns={} elapsed_ns={} rc=0\n",
            self.groups,jobs%depth,self.words,self.src,self.dst,self.min,self.max,self.elapsed
        ));
        Ok(self.log)
    }
}

fn footer(pci: &str) -> String {
    format!(
        "PASS CUDA_GR_BATCH pci={pci} profiles={} launches={} cleanup=ok\n",
        PROFILES.len(),
        PROFILES.iter().map(|p| p.0).sum::<usize>()
    )
}

// Recreate all output pages on the host. Batch times are observations so
// only their syntax, range, ordering and aggregate consistency can be checked.
fn expected(
    pci: &str,
    jobs: usize,
    depth: usize,
    mut next: impl FnMut() -> Result<u64>,
) -> Result<String> {
    let mut series = Series::default();
    let cases: Vec<_> = (0..jobs).map(case).collect();
    for group in cases.chunks(depth) {
        let ns = next()?;
        let mut data = vec![0xa5; depth * TOTAL];
        for (&job, slot) in group.iter().zip(data.chunks_exact_mut(TOTAL)) {
            let (_, result) = reference::guarded(job)?;
            slot.copy_from_slice(&result);
        }
        series.push(pci, jobs, depth, group, &data, ns)?;
    }
    series.finish(pci, jobs, depth)
}

fn replay(input: impl Read, devices: &[String]) -> Result<String> {
    let mut seen = std::collections::BTreeSet::new();
    if devices.is_empty() {
        return Err("missing PCI list".into());
    }
    let limit = devices.len() as u64 * 262144;
    let mut log = String::new();
    input
        .take(limit + 1)
        .read_to_string(&mut log)
        .map_err(|e| e.to_string())?;
    if log.len() as u64 > limit {
        return Err("oversized timing log".into());
    }
    let mut rest = log.as_str();
    for pci in devices {
        if reference::identity::canonical_pci(pci)? != *pci || !seen.insert(pci) {
            return Err(format!("invalid or duplicate device {pci}"));
        }
        for (jobs, depth) in PROFILES {
            let mut rows = rest.split_terminator('\n');
            let canonical = expected(pci, jobs, depth, || {
                rows.next()
                    .and_then(|row| row.rsplit_once(" elapsed_ns="))
                    .and_then(|(_, ns)| ns.parse::<u64>().ok())
                    .ok_or_else(|| format!("invalid timing pci={pci} jobs={jobs} depth={depth}"))
            })?;
            rest = rest
                .strip_prefix(&canonical)
                .ok_or_else(|| format!("replay mismatch pci={pci} jobs={jobs} depth={depth}"))?;
        }
        rest = rest
            .strip_prefix(&footer(pci))
            .ok_or_else(|| format!("missing cleanup pci={pci}"))?;
    }
    if !rest.is_empty() {
        return Err("unexpected trailing data".into());
    }
    Ok(format!(
        "PASS CUDA_GR_BATCH replay devices={} profiles_per_device={}",
        devices.len(),
        PROFILES.len()
    ))
}

#[cfg(not(any(test, replay_only)))]
fn capture(argv: &[String]) -> Result<String> {
    let (pci, path) = reference::args(argv)?;
    let mut log = String::new();
    for (jobs, depth) in PROFILES {
        let mut series = Series::default();
        let cases: Vec<_> = (0..jobs).map(case).collect();
        reference::cuda::run_grouped(
            &pci,
            path,
            depth,
            cases.chunks(depth),
            |group, actual, _, ns| series.push(&pci, jobs, depth, group, actual, ns),
        )
        .map_err(|e| format!("pci={pci} jobs={jobs} depth={depth} {e}"))?;
        log.push_str(&series.finish(&pci, jobs, depth)?);
    }
    log.push_str(&footer(&pci));
    Ok(log)
}

#[cfg(not(test))]
fn run() -> Result<()> {
    let argv: Vec<_> = std::env::args().skip(1).collect();
    if let [mode, path, devices @ ..] = argv.as_slice()
        && mode == "--replay"
    {
        let file = std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?;
        println!("{}", replay(file, devices)?);
        return Ok(());
    }
    #[cfg(replay_only)]
    return Err("usage: gr-batch-replay --replay LOG PCI [PCI ...]".into());
    #[cfg(not(replay_only))]
    {
        // Publish only after all profile checks, final drains and cleanups.
        print!("{}", capture(&argv)?);
        Ok(())
    }
}

#[cfg(not(test))]
fn main() {
    if let Err(e) = run() {
        eprintln!("FAIL CUDA_GR_BATCH {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PCI: &str = "0000:01:00.0";

    #[test]
    fn disjoint_buffers_and_inactive_tail_are_both_checked() {
        for (depth, first) in [(7, 511), (7, 518), (8, 512), (1, 0)] {
            let jobs: Vec<_> = (first..519.min(first + depth)).map(case).collect();
            let (upload, expected) = reference::frames(depth, &jobs).unwrap();
            assert_eq!(upload.len(), depth * TOTAL);
            assert_eq!(expected.len(), depth * TOTAL);
            for (i, &job) in jobs.iter().enumerate() {
                let (u, e) = reference::guarded(job).unwrap();
                assert_eq!(&upload[i * TOTAL..(i + 1) * TOTAL], u);
                assert_eq!(&expected[i * TOTAL..(i + 1) * TOTAL], e);
            }
            assert!(expected[jobs.len() * TOTAL..].iter().all(|&b| b == 0xa5));
            assert!(reference::check_frames(&jobs, &upload, &expected).is_err());
            for bytes in [&upload, &expected] {
                reference::check_frames(&jobs, bytes, bytes).unwrap();
                let mut corrupt = bytes.clone();
                for page in 0..depth * 6 {
                    let last = (page + 1) * PAGE - 1;
                    corrupt[last] ^= 1;
                    assert!(reference::check_frames(&jobs, &corrupt, bytes).is_err());
                    corrupt[last] ^= 1;
                }
            }
        }
        assert!(reference::frames(1, &[]).is_err());
        assert!(reference::frames(1, &[case(0), case(1)]).is_err());
        assert!(reference::frames(9, &[case(0)]).is_err());
    }

    #[test]
    fn invalid_order_timing_and_corrupt_payload_cannot_publish() {
        let mut state = Series::default();
        let jobs = [case(0), case(1)];
        let (_, mut output) = reference::frames(2, &jobs).unwrap();
        assert!(state.push(PCI, 2, 2, &jobs, &output, 0).is_err());
        assert!(state.push(PCI, 2, 2, &jobs, &output[1..], 3).is_err());
        assert!(state.push(PCI, 2, 2, &jobs[..1], &output, 3).is_err());
        assert!(
            state
                .push(PCI, 2, 2, &[case(1), case(0)], &output, 3)
                .is_err()
        );
        assert_eq!(state.done, 0);
        output[2 * TOTAL - PAGE - 1] ^= 1;
        state.push(PCI, 2, 2, &jobs, &output, 3).unwrap();
        assert!(state.push(PCI, 2, 2, &jobs, &output, 3).is_err());
        assert!(state.finish(PCI, 2, 2).is_err());
        assert!(expected(PCI, 16, 4, || Ok(u64::MAX)).is_err());
    }

    #[test]
    fn replay_checks_each_group_summary_and_cleanup() {
        let mut log = String::new();
        for (jobs, depth) in PROFILES {
            let mut tick = 2000;
            log.push_str(
                &expected(PCI, jobs, depth, || {
                    tick += 1;
                    Ok(tick)
                })
                .unwrap(),
            );
        }
        log.push_str(&footer(PCI));
        assert_eq!(log.lines().count(), 670);
        assert!(log.contains("depth=7 first=511 count=7 dst_crc32="));
        assert!(log.contains("depth=7 first=518 count=1 dst_crc32=ce2a3de1"));
        assert!(log.contains("depth=8 first=512 count=7 dst_crc32=ce2a3de1"));
        let check = |s: &str| replay(s.as_bytes(), &[PCI.to_string()]);
        check(&log).unwrap();
        for (key, bad) in [
            ("depth=2", "depth=8"),
            ("count=2", "count=1"),
            ("first=0", "first=1"),
            ("elapsed_ns=2001", "elapsed_ns=0"),
            ("elapsed_ns=2001", "elapsed_ns=2002"),
            ("dst_crc32=c77818e8", "dst_crc32=00000000"),
            ("src_crc32=96ef45ef", "src_crc32=00000000"),
            ("min_ns=2001", "min_ns=2000"),
            ("cleanup=ok", "cleanup=error"),
        ] {
            let bad = log.replacen(key, bad, 1);
            assert_ne!(bad, log);
            assert!(check(&bad).is_err(), "{key}");
        }
        assert!(check(&(log.clone() + "\n")).is_err());
        assert!(check(log.trim_end()).is_err());
        assert!(replay(log.as_bytes(), &["0000:21:00.0".into()]).is_err());
        assert!(replay(log.as_bytes(), &[PCI.into(), PCI.into()]).is_err());
    }
}
