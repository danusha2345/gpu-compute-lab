// SPDX-License-Identifier: GPL-2.0-only
//! Linux CUDA control for the changing arguments of GCL steps 42..44.
//! One private context and allocation, synchronous launches on the default stream.
//! rustc --edition 2024 -O -D warnings lab/gr-stream-cuda.rs -o gr-stream-cuda -l cuda
//! ./gr-stream-cuda [--timings NEW_FILE] dddd:bb:dd.f [target/ga102-cubins/transform.cubin]
//! rustc --edition 2024 -O -D warnings --test lab/gr-stream-cuda.rs -o gr-stream-test
//! rustc --edition 2024 -O -D warnings --cfg replay_only lab/gr-stream-cuda.rs -o gr-stream-replay
//! ./gr-stream-replay --replay LOG PCI [PCI ...]

#[path = "gr-cuda.rs"]
#[allow(dead_code)] // Fixed-size CLI and debugger replay have their own entry point.
mod reference;
use reference::{Case, DST, PAGE, SRC, TOTAL, extend_crc32};
#[cfg(test)]
use reference::{gpfifo, nv_mmu};
use std::io::Read;

type Result<T> = std::result::Result<T, String>;
const JOBS: u32 = 519;
const SIZES: [u32; 8] = [1, 127, 128, 129, 1023, 1024, 65, 257];
// Python zlib.crc32 across consecutive full LE pages including inactive tails.
// (prefix length, active words, SRC CRC, DST CRC)
const PREFIXES: [(u32, u32, u32, u32); 3] = [
    (2, 128, 0x96ef_45ef, 0xc778_18e8),
    (16, 5_508, 0x36dc_bf38, 0xa7d3_0154),
    (JOBS, 178_753, 0x466c_00fb, 0xce2a_3de1),
];

fn case(seq: u32) -> Case {
    Case {
        n: SIZES[seq as usize % SIZES.len()],
        base: 0xffff_fffeu32.wrapping_add(seq.wrapping_mul(0x10001)),
        tag: 0x9c31_0086u32.wrapping_add(seq),
        salt: seq.wrapping_mul(0x9e37_79b9),
    }
}

#[derive(Default)]
struct Series {
    done: u32,
    words: u32,
    src: u32,
    dst: u32,
    checkpoints: Vec<(u32, u32, u32, u32)>,
}

impl Series {
    // CUDA calls this only after both full six-page readbacks match.
    fn push(&mut self, job: Case, actual: &[u8]) -> Result<()> {
        if actual.len() != TOTAL || self.done >= JOBS || job != case(self.done) {
            return Err(format!(
                "invalid readback or arguments at seq={}",
                self.done
            ));
        }
        let src = extend_crc32(self.src, &actual[SRC..SRC + PAGE]);
        let dst = extend_crc32(self.dst, &actual[DST..DST + PAGE]);
        let done = self.done + 1;
        let words = self.words + job.n;
        if let Some(&prefix) = PREFIXES.get(self.checkpoints.len())
            && done == prefix.0
        {
            let measured = (done, words, src, dst);
            if measured != prefix {
                return Err(format!(
                    "jobs={done} words={words} src={src:08x} dst={dst:08x} unexpected prefix"
                ));
            }
            self.checkpoints.push(measured);
        }
        self.done = done;
        self.words = words;
        self.src = src;
        self.dst = dst;
        Ok(())
    }

    fn finish(self, pci: &str) -> Result<String> {
        if self.done != JOBS || self.checkpoints.len() != PREFIXES.len() {
            return Err(format!("incomplete series jobs={}", self.done));
        }
        let mut rows = String::new();
        for &(jobs, words, src, dst) in &self.checkpoints {
            let last = case(jobs - 1);
            let bytes = jobs as usize * TOTAL;
            let guard = jobs as usize * 4 * PAGE;
            rows.push_str(&format!(
                "CUDA_GR_STREAM pci={pci} jobs={jobs} words={words} last_n={} last_base={:08x} last_tag={:08x} prechecked={bytes} checked={bytes} guard={guard} src_crc32={src:08x} dst_crc32={dst:08x} rc=0\n",
                last.n, last.base, last.tag
            ));
        }
        rows.push_str(&format!(
            "PASS CUDA_GR_STREAM pci={pci} launches={JOBS} prefixes={} cleanup=ok\n",
            self.checkpoints.len()
        ));
        Ok(rows)
    }
}

// Offline replay regenerates the data and the exact log, including ordering,
// device identity, cleanup status and trailing LF. It never loads CUDA.
fn replay(mut input: impl Read, devices: &[String]) -> Result<String> {
    let mut seen = std::collections::BTreeSet::new();
    if devices.is_empty() {
        return Err("missing PCI address".into());
    }
    for pci in devices {
        if reference::identity::canonical_pci(pci)? != *pci || !seen.insert(pci) {
            return Err(format!("noncanonical or duplicate PCI address {pci}"));
        }
        let mut series = Series::default();
        for job in (0..JOBS).map(case) {
            let (_, expected) = reference::guarded(job)?;
            series.push(job, &expected)?;
        }
        let expected = series.finish(pci)?;
        let mut actual = vec![0; expected.len()];
        input
            .read_exact(&mut actual)
            .map_err(|e| format!("pci={pci} {e}"))?;
        if actual != expected.as_bytes() {
            return Err(format!("CUDA_GR_STREAM replay mismatch pci={pci}"));
        }
    }
    if input.read(&mut [0]).map_err(|e| e.to_string())? != 0 {
        return Err("extra data after last device".into());
    }
    Ok(format!(
        "PASS CUDA_GR_STREAM replay devices={} launches_per_device={JOBS}",
        devices.len()
    ))
}

#[cfg(not(test))]
fn main() -> Result<()> {
    let argv: Vec<_> = std::env::args().skip(1).collect();
    if let [mode, path, devices @ ..] = argv.as_slice()
        && mode == "--replay"
    {
        let input = std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?;
        println!("{}", replay(input, devices)?);
        return Ok(());
    }
    #[cfg(replay_only)]
    return Err("usage: gr-stream-replay --replay LOG PCI [PCI ...]".into());
    #[cfg(not(replay_only))]
    {
        let (times, args) = match argv.as_slice() {
            [flag, file, args @ ..] if flag == "--timings" => (Some(file), args),
            args => (None, args),
        };
        let (pci, path) = reference::args(args)?;
        let mut series = Series::default();
        let mut ns = Vec::with_capacity(JOBS as usize);
        reference::cuda::run(
            &pci,
            path,
            (0..JOBS).map(case),
            |job, actual, _, elapsed| {
                series.push(job, actual)?;
                ns.push(elapsed);
                Ok(())
            },
        )?;
        // Never emit a successful checkpoint before drain and cleanup.
        let rows = series.finish(&pci)?;
        if let Some(file) = times {
            use std::io::Write;
            let file = std::fs::File::create_new(file).map_err(|e| e.to_string())?;
            let mut out = std::io::BufWriter::new(file);
            for (seq, t) in ns.into_iter().enumerate() {
                let n = case(seq as u32).n;
                writeln!(
                    out,
                    "CUDA_GR_TIME pci={pci} seq={seq} words={n} elapsed_ns={t}"
                )
                .map_err(|e| e.to_string())?;
            }
            out.flush().map_err(|e| e.to_string())?;
        }
        print!("{rows}");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PCI: &str = "0000:01:00.0";

    #[test]
    fn exact_sequence_with_inverted_output_and_every_tail_word() {
        let mut series = Series::default();
        for seq in 0..519u32 {
            let job = case(seq);
            let (mut actual, expected) = reference::guarded(job).unwrap();
            let n = [1, 127, 128, 129, 1023, 1024, 65, 257][(seq & 7) as usize];
            assert_eq!(job.n, n);
            let base = (0xffff_fffeu64 + seq as u64 * 65_537) as u32;
            assert_eq!((job.base, job.tag), (base, 0x9c31_0086 + seq));
            for i in 0..1024u32 {
                let x = (u64::from(i) * 0x94d0_49bb ^ 0x81ff_23ab ^ u64::from(seq) * 0x9e37_79b9)
                    as u32;
                let at = i as usize * 4;
                assert_eq!(&actual[SRC + at..SRC + at + 4], &x.to_le_bytes());
                let d = &mut actual[DST + at..DST + at + 4];
                if i < n {
                    let y = x.wrapping_mul(1664525).wrapping_add(1013904223) ^ base.wrapping_add(i);
                    assert_eq!(d, &(!y).to_le_bytes());
                    d.copy_from_slice(&y.to_le_bytes());
                } else {
                    assert_eq!(d, &(x ^ job.tag).to_le_bytes());
                }
            }
            reference::compare(n, &actual, &expected).unwrap();
            series.push(job, &actual).unwrap();
        }
        assert!(series.push(case(519), &vec![0; TOTAL]).is_err());
        let rows = series.finish(PCI).unwrap();
        assert_eq!(rows.lines().count(), 4);
        assert!(rows.contains("last_tag=9c31028c"));
        assert!(rows.contains("dst_crc32=ce2a3de1"));
        let check = |s: &str| replay(s.as_bytes(), &[PCI.into()]);
        check(&rows).unwrap();
        for bad in [
            rows.replace("c77818e8", "00000000"),
            rows.replace("cleanup=ok", "cleanup=err"),
            rows.trim_end().to_owned(),
            format!("{rows}\n"),
        ] {
            assert!(check(&bad).is_err());
        }
    }

    #[test]
    fn cannot_skip_reuse_truncate_or_publish_a_bad_prefix() {
        let mut series = Series::default();
        let (_, first) = reference::guarded(case(0)).unwrap();
        let (_, second) = reference::guarded(case(1)).unwrap();
        assert!(series.push(case(1), &second).is_err());
        assert!(series.push(case(0), &first[1..]).is_err());
        series.push(case(0), &first).unwrap();
        assert!(series.push(case(0), &first).is_err());
        assert!(series.push(case(1), &first).is_err());
        for offset in [SRC, SRC + PAGE - 1, DST, DST + PAGE - 1] {
            let mut bad = second.clone();
            bad[offset] ^= 1;
            assert!(series.push(case(1), &bad).is_err());
        }
        series.push(case(1), &second).unwrap();
        assert!(series.finish(PCI).is_err());
    }
}
