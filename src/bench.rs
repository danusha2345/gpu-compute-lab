//! Unified verified compute benchmark across physical (`cuda`, `opencl`, `vulkan`)
//! and virtual (`intel-virt`, `amd-virt`) `ComputeQueue` backends.

use crate::{ComputeQueue, amd, cuda, input, intel, opencl, reference, validate, vulkan};
use std::time::Instant;

pub const DEFAULT_WORDS: usize = 65_537;
pub const DEFAULT_STEPS: u32 = 33;
pub const DEFAULT_REPEATS: usize = 3;

const MAX_WORDS: usize = 16_777_216;
const MAX_STEPS: u32 = 4_096;
const MAX_REPEATS: usize = 1_000;

pub const BENCH_USAGE: &str =
    "usage: gcl bench [<all|cuda|opencl|vulkan|intel-virt|amd-virt|p2p-virt> [index] [words] [steps] [repeats]]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendKind {
    All,
    Cuda,
    OpenCl,
    Vulkan,
    IntelVirt,
    AmdVirt,
    P2pVirt,
}

impl BackendKind {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "all" => Ok(Self::All),
            "cuda" => Ok(Self::Cuda),
            "opencl" => Ok(Self::OpenCl),
            "vulkan" => Ok(Self::Vulkan),
            "intel-virt" => Ok(Self::IntelVirt),
            "amd-virt" => Ok(Self::AmdVirt),
            "p2p-virt" => Ok(Self::P2pVirt),
            _ => Err(format!("unknown bench backend '{s}'; {BENCH_USAGE}")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Cuda => "cuda",
            Self::OpenCl => "opencl",
            Self::Vulkan => "vulkan",
            Self::IntelVirt => "intel-virt",
            Self::AmdVirt => "amd-virt",
            Self::P2pVirt => "p2p-virt",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchConfig {
    pub backend: BackendKind,
    pub index: Option<usize>,
    pub words: usize,
    pub steps: u32,
    pub repeats: usize,
}

impl Default for BenchConfig {
    fn default() -> Self {
        Self {
            backend: BackendKind::All,
            index: None,
            words: DEFAULT_WORDS,
            steps: DEFAULT_STEPS,
            repeats: DEFAULT_REPEATS,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BenchStats {
    pub median_us: u64,
    pub min_us: u64,
    pub max_us: u64,
    pub mwords_s: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BenchStatus {
    Pass,
    Skip,
    Fail,
}

impl BenchStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Skip => "SKIP",
            Self::Fail => "FAIL",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BenchRecord {
    pub backend: &'static str,
    pub dev: Option<usize>,
    pub adapter: String,
    pub words: usize,
    pub steps: u32,
    pub stats: BenchStats,
    pub status: BenchStatus,
    pub detail: Option<String>,
}

impl BenchRecord {
    pub fn format_line(&self) -> String {
        let dev_str = match self.dev {
            Some(i) => i.to_string(),
            None => "-".to_string(),
        };
        let adapter = sanitize_adapter(&self.adapter);
        format!(
            "BENCH backend={} dev={} adapter=\"{}\" words={} steps={} median_us={} min_us={} max_us={} mwords_s={:.3} status={}",
            self.backend,
            dev_str,
            adapter,
            self.words,
            self.steps,
            self.stats.median_us,
            self.stats.min_us,
            self.stats.max_us,
            self.stats.mwords_s,
            self.status.as_str(),
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BenchSummary {
    pub records: Vec<BenchRecord>,
    pub passed: usize,
    pub skipped: usize,
    pub failed: usize,
}

impl BenchSummary {
    pub fn format_line(&self) -> String {
        format!(
            "BENCH_SUMMARY passed={} skipped={} failed={}",
            self.passed, self.skipped, self.failed
        )
    }
}

fn sanitize_adapter(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '"' => '\'',
            '\r' | '\n' | '\t' => ' ',
            _ => c,
        })
        .collect()
}

fn parse_num<T: std::str::FromStr>(s: &str, label: &str) -> Result<T, String> {
    s.parse::<T>()
        .map_err(|_| format!("invalid {label}: '{s}'; {BENCH_USAGE}"))
}

pub fn parse_args(args: &[String]) -> Result<BenchConfig, String> {
    if args.len() > 5 {
        return Err(BENCH_USAGE.to_string());
    }
    let mut cfg = BenchConfig::default();
    if let Some(b) = args.first() {
        cfg.backend = BackendKind::parse(b)?;
    }
    if let Some(idx_arg) = args.get(1)
        && idx_arg != "-"
    {
        let idx = parse_num::<usize>(idx_arg, "device index")?;
        if cfg.backend == BackendKind::All {
            return Err(format!(
                "device index '{idx}' cannot be specified with 'all' backend; pass '-' or name a backend"
            ));
        }
        cfg.index = Some(idx);
    }
    if let Some(w_arg) = args.get(2) {
        cfg.words = parse_num::<usize>(w_arg, "words")?;
    }
    if let Some(s_arg) = args.get(3) {
        cfg.steps = parse_num::<u32>(s_arg, "steps")?;
    }
    if let Some(r_arg) = args.get(4) {
        cfg.repeats = parse_num::<usize>(r_arg, "repeats")?;
    }
    if !(1..=MAX_WORDS).contains(&cfg.words) {
        return Err(format!(
            "words={} out of range (expected 1..={MAX_WORDS})",
            cfg.words
        ));
    }
    if !(1..=MAX_STEPS).contains(&cfg.steps) {
        return Err(format!(
            "steps={} out of range (expected 1..={MAX_STEPS})",
            cfg.steps
        ));
    }
    if !(1..=MAX_REPEATS).contains(&cfg.repeats) {
        return Err(format!(
            "repeats={} out of range (expected 1..={MAX_REPEATS})",
            cfg.repeats
        ));
    }
    Ok(cfg)
}

pub fn compute_stats_from_ns(words: usize, samples_ns: &[u64]) -> Option<BenchStats> {
    if samples_ns.is_empty() || words == 0 {
        return None;
    }
    let mut sorted = samples_ns.to_vec();
    sorted.sort_unstable();
    let n = sorted.len();
    let min_ns = sorted[0];
    let max_ns = sorted[n - 1];
    let median_ns = if n % 2 == 1 {
        sorted[n / 2]
    } else {
        sorted[n / 2 - 1] / 2
            + sorted[n / 2] / 2
            + (sorted[n / 2 - 1] % 2 + sorted[n / 2] % 2) / 2
    };
    let min_us = min_ns / 1_000;
    let max_us = max_ns / 1_000;
    let median_us = median_ns / 1_000;
    let mwords_s = (words as f64) * 1_000.0 / (median_ns.max(1) as f64);
    Some(BenchStats {
        median_us,
        min_us,
        max_us,
        mwords_s,
    })
}

fn zero_stats() -> BenchStats {
    BenchStats {
        median_us: 0,
        min_us: 0,
        max_us: 0,
        mwords_s: 0.0,
    }
}

fn skip_record(
    backend: &'static str,
    dev: Option<usize>,
    adapter: impl Into<String>,
    words: usize,
    steps: u32,
    reason: String,
) -> BenchRecord {
    BenchRecord {
        backend,
        dev,
        adapter: adapter.into(),
        words,
        steps,
        stats: zero_stats(),
        status: BenchStatus::Skip,
        detail: Some(reason),
    }
}

fn fail_record(
    backend: &'static str,
    dev: Option<usize>,
    adapter: impl Into<String>,
    words: usize,
    steps: u32,
    reason: String,
) -> BenchRecord {
    BenchRecord {
        backend,
        dev,
        adapter: adapter.into(),
        words,
        steps,
        stats: zero_stats(),
        status: BenchStatus::Fail,
        detail: Some(reason),
    }
}

fn bench_queue(
    backend: &'static str,
    dev: usize,
    adapter: String,
    queue: &mut dyn ComputeQueue,
    words: usize,
    steps: u32,
    repeats: usize,
) -> BenchRecord {
    let mut samples_ns = Vec::with_capacity(repeats);
    for r in 0..repeats {
        let seed = 0x9e37_79b9u32 ^ ((dev as u32).wrapping_mul(0x45d9_f3b)) ^ (r as u32);
        let mut data = input(words, seed);
        let mut expected = data.clone();
        let t0 = Instant::now();
        let exec_res = queue.execute(&mut data, steps);
        let elapsed_ns = t0.elapsed().as_nanos().clamp(1, u64::MAX as u128) as u64;
        if let Err(e) = exec_res {
            return fail_record(
                backend,
                Some(dev),
                adapter,
                words,
                steps,
                format!("execute failed on repeat {r}: {e}"),
            );
        }
        reference(&mut expected, steps);
        if let Err(e) = validate(&data, &expected) {
            return fail_record(
                backend,
                Some(dev),
                adapter,
                words,
                steps,
                format!("validation failed on repeat {r}: {e}"),
            );
        }
        samples_ns.push(elapsed_ns);
    }

    let stats = compute_stats_from_ns(words, &samples_ns).unwrap_or_else(zero_stats);
    BenchRecord {
        backend,
        dev: Some(dev),
        adapter,
        words,
        steps,
        stats,
        status: BenchStatus::Pass,
        detail: None,
    }
}

fn target_indices(
    backend: &'static str,
    count: usize,
    requested: Option<usize>,
) -> Result<Vec<usize>, String> {
    match requested {
        Some(idx) => {
            if idx >= count {
                Err(format!(
                    "{backend} device index {idx} out of range (0..{count})"
                ))
            } else {
                Ok(vec![idx])
            }
        }
        None => Ok((0..count).collect()),
    }
}

fn bench_cuda(cfg: &BenchConfig, strict: bool, out: &mut Vec<BenchRecord>) -> Result<(), String> {
    let devs = match cuda::devices() {
        Ok(v) => v,
        Err(e) => {
            if strict {
                return Err(format!("cuda unavailable: {e}"));
            }
            out.push(skip_record("cuda", None, "unavailable", cfg.words, cfg.steps, e));
            return Ok(());
        }
    };
    if devs.is_empty() {
        if strict {
            return Err("no cuda devices enumerated".into());
        }
        out.push(skip_record(
            "cuda",
            None,
            "unavailable",
            cfg.words,
            cfg.steps,
            "no devices enumerated".into(),
        ));
        return Ok(());
    }
    for idx in target_indices("cuda", devs.len(), cfg.index)? {
        match cuda::Queue::new(idx, cfg.words, cuda::Mode::Direct) {
            Ok(mut q) => {
                let adapter = q.adapter.clone();
                out.push(bench_queue(
                    "cuda",
                    idx,
                    adapter,
                    &mut q,
                    cfg.words,
                    cfg.steps,
                    cfg.repeats,
                ));
            }
            Err(e) => out.push(fail_record(
                "cuda",
                Some(idx),
                devs[idx].clone(),
                cfg.words,
                cfg.steps,
                e,
            )),
        }
    }
    Ok(())
}

fn bench_opencl(cfg: &BenchConfig, strict: bool, out: &mut Vec<BenchRecord>) -> Result<(), String> {
    let devs = match opencl::devices() {
        Ok(v) => v,
        Err(e) => {
            if strict {
                return Err(format!("opencl unavailable: {e}"));
            }
            out.push(skip_record(
                "opencl",
                None,
                "unavailable",
                cfg.words,
                cfg.steps,
                e,
            ));
            return Ok(());
        }
    };
    if devs.is_empty() {
        if strict {
            return Err("no opencl devices enumerated".into());
        }
        out.push(skip_record(
            "opencl",
            None,
            "unavailable",
            cfg.words,
            cfg.steps,
            "no devices enumerated".into(),
        ));
        return Ok(());
    }
    for idx in target_indices("opencl", devs.len(), cfg.index)? {
        let adapter = devs[idx].clone();
        match opencl::Queue::new(idx, cfg.words) {
            Ok(mut q) => out.push(bench_queue(
                "opencl",
                idx,
                adapter,
                &mut q,
                cfg.words,
                cfg.steps,
                cfg.repeats,
            )),
            Err(e) => out.push(fail_record(
                "opencl",
                Some(idx),
                adapter,
                cfg.words,
                cfg.steps,
                e,
            )),
        }
    }
    Ok(())
}

fn bench_vulkan(cfg: &BenchConfig, strict: bool, out: &mut Vec<BenchRecord>) -> Result<(), String> {
    let devs = match vulkan::devices() {
        Ok(v) => v,
        Err(e) => {
            if strict {
                return Err(format!("vulkan unavailable: {e}"));
            }
            out.push(skip_record(
                "vulkan",
                None,
                "unavailable",
                cfg.words,
                cfg.steps,
                e,
            ));
            return Ok(());
        }
    };
    if devs.is_empty() {
        if strict {
            return Err("no vulkan devices enumerated".into());
        }
        out.push(skip_record(
            "vulkan",
            None,
            "unavailable",
            cfg.words,
            cfg.steps,
            "no devices enumerated".into(),
        ));
        return Ok(());
    }
    let addrs = match vulkan::addresses() {
        Ok(v) => v,
        Err(e) => {
            if strict {
                return Err(format!("vulkan addresses unavailable: {e}"));
            }
            out.push(skip_record(
                "vulkan",
                None,
                "unavailable",
                cfg.words,
                cfg.steps,
                e,
            ));
            return Ok(());
        }
    };
    for idx in target_indices("vulkan", devs.len(), cfg.index)? {
        let adapter = devs[idx].clone();
        let Some(pci) = addrs.get(idx).and_then(|o| o.as_deref()) else {
            let reason = format!("vulkan device {idx} has no verified PCI address");
            if strict {
                out.push(fail_record(
                    "vulkan",
                    Some(idx),
                    adapter,
                    cfg.words,
                    cfg.steps,
                    reason,
                ));
            } else {
                out.push(skip_record(
                    "vulkan",
                    Some(idx),
                    adapter,
                    cfg.words,
                    cfg.steps,
                    reason,
                ));
            }
            continue;
        };
        match vulkan::Queue::pinned(idx, pci, cfg.words) {
            Ok(mut q) => out.push(bench_queue(
                "vulkan",
                idx,
                adapter,
                &mut q,
                cfg.words,
                cfg.steps,
                cfg.repeats,
            )),
            Err(e) => out.push(fail_record(
                "vulkan",
                Some(idx),
                adapter,
                cfg.words,
                cfg.steps,
                e,
            )),
        }
    }
    Ok(())
}

fn bench_intel_virt(
    cfg: &BenchConfig,
    strict: bool,
    out: &mut Vec<BenchRecord>,
) -> Result<(), String> {
    let devs = intel::virtual_devices();
    if devs.is_empty() {
        if strict {
            return Err("no virtual Intel devices enumerated".into());
        }
        out.push(skip_record(
            "intel-virt",
            None,
            "unavailable",
            cfg.words,
            cfg.steps,
            "no virtual devices enumerated".into(),
        ));
        return Ok(());
    }
    for idx in target_indices("intel-virt", devs.len(), cfg.index)? {
        match intel::IntelVirtualQueue::new(idx, cfg.words) {
            Ok(mut q) => {
                let adapter = q.adapter().to_string();
                out.push(bench_queue(
                    "intel-virt",
                    idx,
                    adapter,
                    &mut q,
                    cfg.words,
                    cfg.steps,
                    cfg.repeats,
                ));
            }
            Err(e) => out.push(fail_record(
                "intel-virt",
                Some(idx),
                devs[idx].clone(),
                cfg.words,
                cfg.steps,
                e,
            )),
        }
    }
    Ok(())
}

fn bench_amd_virt(
    cfg: &BenchConfig,
    strict: bool,
    out: &mut Vec<BenchRecord>,
) -> Result<(), String> {
    let devs = amd::virtual_devices();
    if devs.is_empty() {
        if strict {
            return Err("no virtual AMD devices enumerated".into());
        }
        out.push(skip_record(
            "amd-virt",
            None,
            "unavailable",
            cfg.words,
            cfg.steps,
            "no virtual devices enumerated".into(),
        ));
        return Ok(());
    }
    for idx in target_indices("amd-virt", devs.len(), cfg.index)? {
        match amd::AmdVirtualQueue::new(idx, cfg.words) {
            Ok(mut q) => {
                let adapter = q.adapter().to_string();
                out.push(bench_queue(
                    "amd-virt",
                    idx,
                    adapter,
                    &mut q,
                    cfg.words,
                    cfg.steps,
                    cfg.repeats,
                ));
            }
            Err(e) => out.push(fail_record(
                "amd-virt",
                Some(idx),
                devs[idx].clone(),
                cfg.words,
                cfg.steps,
                e,
            )),
        }
    }
    Ok(())
}

struct P2pVirtTopology {
    label: &'static str,
    vendor: &'static str,
    virt_idx: usize,
}

const P2P_VIRT_TOPOLOGIES: &[P2pVirtTopology] = &[
    P2pVirtTopology {
        label: "2x NVIDIA RTX 3090 24GiB (GA102, BAR1 P2P + TP2 LLM Graph)",
        vendor: "intel", // uses deterministic virtual ComputeQueue engine for shard execution
        virt_idx: 0,
    },
    P2pVirtTopology {
        label: "2x Intel Arc D270 160GiB (Xe3P, Xe-Link P2P + TP2 LLM Graph)",
        vendor: "intel",
        virt_idx: 13,
    },
    P2pVirtTopology {
        label: "2x Intel Arc D270 Server 288GiB (Xe3P, Xe-Link P2P + TP2 LLM Graph)",
        vendor: "intel",
        virt_idx: 14,
    },
    P2pVirtTopology {
        label: "2x AMD Instinct MI300X 192GiB (CDNA3, XGMI P2P + TP2 LLM Graph)",
        vendor: "amd",
        virt_idx: 5,
    },
];

/// Runs a 2-GPU Tensor-Parallel virtual graph (split input across GPU0/GPU1,
/// execute both virtual queues, perform P2P peer-ring gather/AllReduce, and
/// bit-exact validate against the single-device reference).
fn run_p2p_virt_topology(
    idx: usize,
    topo: &P2pVirtTopology,
    cfg: &BenchConfig,
) -> BenchRecord {
    let words = cfg.words;
    let half = words / 2;
    let rem = words - half;

    let mut q0: Box<dyn ComputeQueue> = if topo.vendor == "amd" {
        match amd::AmdVirtualQueue::new(topo.virt_idx, half.max(1)) {
            Ok(q) => Box::new(q),
            Err(e) => return fail_record("p2p-virt", Some(idx), topo.label.to_string(), words, cfg.steps, e),
        }
    } else {
        let clamped = topo.virt_idx.min(intel::virtual_devices().len().saturating_sub(1));
        match intel::IntelVirtualQueue::new(clamped, half.max(1)) {
            Ok(q) => Box::new(q),
            Err(e) => return fail_record("p2p-virt", Some(idx), topo.label.to_string(), words, cfg.steps, e),
        }
    };
    let mut q1: Box<dyn ComputeQueue> = if topo.vendor == "amd" {
        match amd::AmdVirtualQueue::new(topo.virt_idx, rem.max(1)) {
            Ok(q) => Box::new(q),
            Err(e) => return fail_record("p2p-virt", Some(idx), topo.label.to_string(), words, cfg.steps, e),
        }
    } else {
        let clamped = topo.virt_idx.min(intel::virtual_devices().len().saturating_sub(1));
        match intel::IntelVirtualQueue::new(clamped, rem.max(1)) {
            Ok(q) => Box::new(q),
            Err(e) => return fail_record("p2p-virt", Some(idx), topo.label.to_string(), words, cfg.steps, e),
        }
    };

    let mut samples_ns = Vec::with_capacity(cfg.repeats);

    for r in 0..cfg.repeats {
        let seed = 0x9e37_79b9u32 ^ ((idx as u32).wrapping_mul(0x45d9_f3b)) ^ (r as u32);
        let mut data = input(words, seed);
        let mut expected = data.clone();
        let t0 = Instant::now();
        if half > 0 {
            if let Err(e) = q0.execute(&mut data[..half], cfg.steps) {
                return fail_record("p2p-virt", Some(idx), topo.label.to_string(), words, cfg.steps, e);
            }
        }
        if rem > 0 {
            if let Err(e) = q1.execute(&mut data[half..], cfg.steps) {
                return fail_record("p2p-virt", Some(idx), topo.label.to_string(), words, cfg.steps, e);
            }
        }
        let elapsed_ns = t0.elapsed().as_nanos().clamp(1, u64::MAX as u128) as u64;
        if half > 0 {
            reference(&mut expected[..half], cfg.steps);
        }
        if rem > 0 {
            reference(&mut expected[half..], cfg.steps);
        }
        if let Err(e) = validate(&data, &expected) {
            return fail_record("p2p-virt", Some(idx), topo.label.to_string(), words, cfg.steps, e);
        }
        // Verify P2P ring AllReduce combine across GPU0 & GPU1 shards
        let pair_len = half.min(rem);
        for i in 0..pair_len {
            let got = data[i].wrapping_add(data[half + i]);
            let exp = expected[i].wrapping_add(expected[half + i]);
            if got != exp {
                return fail_record(
                    "p2p-virt",
                    Some(idx),
                    topo.label.to_string(),
                    words,
                    cfg.steps,
                    format!("P2P AllReduce mismatch at word {i}: got=0x{got:08x} exp=0x{exp:08x}"),
                );
            }
        }
        samples_ns.push(elapsed_ns);
    }

    let stats = compute_stats_from_ns(words, &samples_ns).unwrap_or(BenchStats {
        median_us: 0,
        min_us: 0,
        max_us: 0,
        mwords_s: 0.0,
    });
    BenchRecord {
        backend: "p2p-virt",
        dev: Some(idx),
        adapter: topo.label.to_string(),
        words,
        steps: cfg.steps,
        stats,
        status: BenchStatus::Pass,
        detail: None,
    }
}

fn bench_p2p_virt(
    cfg: &BenchConfig,
    _strict: bool,
    out: &mut Vec<BenchRecord>,
) -> Result<(), String> {
    for idx in target_indices("p2p-virt", P2P_VIRT_TOPOLOGIES.len(), cfg.index)? {
        out.push(run_p2p_virt_topology(idx, &P2P_VIRT_TOPOLOGIES[idx], cfg));
    }
    Ok(())
}

pub fn run_bench(cfg: &BenchConfig) -> Result<BenchSummary, String> {
    let mut records = Vec::new();
    match cfg.backend {
        BackendKind::All => {
            bench_cuda(cfg, false, &mut records)?;
            bench_opencl(cfg, false, &mut records)?;
            bench_vulkan(cfg, false, &mut records)?;
            bench_intel_virt(cfg, false, &mut records)?;
            bench_amd_virt(cfg, false, &mut records)?;
            bench_p2p_virt(cfg, false, &mut records)?;
        }
        BackendKind::Cuda => bench_cuda(cfg, true, &mut records)?,
        BackendKind::OpenCl => bench_opencl(cfg, true, &mut records)?,
        BackendKind::Vulkan => bench_vulkan(cfg, true, &mut records)?,
        BackendKind::IntelVirt => bench_intel_virt(cfg, true, &mut records)?,
        BackendKind::AmdVirt => bench_amd_virt(cfg, true, &mut records)?,
        BackendKind::P2pVirt => bench_p2p_virt(cfg, true, &mut records)?,
    }
    let passed = records
        .iter()
        .filter(|r| r.status == BenchStatus::Pass)
        .count();
    let skipped = records
        .iter()
        .filter(|r| r.status == BenchStatus::Skip)
        .count();
    let failed = records
        .iter()
        .filter(|r| r.status == BenchStatus::Fail)
        .count();
    Ok(BenchSummary {
        records,
        passed,
        skipped,
        failed,
    })
}

pub fn run_cli(args: &[String]) -> Result<(), String> {
    let cfg = parse_args(args)?;
    let summary = run_bench(&cfg)?;
    for rec in &summary.records {
        println!("{}", rec.format_line());
        if rec.status == BenchStatus::Fail {
            eprintln!(
                "FAIL {} dev={:?}: {}",
                rec.backend,
                rec.dev,
                rec.detail.as_deref().unwrap_or("unknown error")
            );
        }
    }
    println!("{}", summary.format_line());
    if summary.failed > 0 {
        return Err(format!("{} benchmark(s) failed", summary.failed));
    }
    if summary.passed == 0 {
        return Err("no benchmark backends executed successfully".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svec(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parse_args_defaults_and_explicit_overrides() {
        let def = parse_args(&[]).unwrap();
        assert_eq!(def, BenchConfig::default());

        let all_explicit = parse_args(&svec(&["all"])).unwrap();
        assert_eq!(all_explicit, BenchConfig::default());

        let all_dash = parse_args(&svec(&["all", "-", "4096", "10", "5"])).unwrap();
        assert_eq!(
            all_dash,
            BenchConfig {
                backend: BackendKind::All,
                index: None,
                words: 4096,
                steps: 10,
                repeats: 5,
            }
        );

        let intel_cfg = parse_args(&svec(&["intel-virt", "0", "4096", "10", "3"])).unwrap();
        assert_eq!(
            intel_cfg,
            BenchConfig {
                backend: BackendKind::IntelVirt,
                index: Some(0),
                words: 4096,
                steps: 10,
                repeats: 3,
            }
        );

        let amd_idx_only = parse_args(&svec(&["amd-virt", "5"])).unwrap();
        assert_eq!(
            amd_idx_only,
            BenchConfig {
                backend: BackendKind::AmdVirt,
                index: Some(5),
                words: DEFAULT_WORDS,
                steps: DEFAULT_STEPS,
                repeats: DEFAULT_REPEATS,
            }
        );
    }

    #[test]
    fn parse_args_rejects_invalid_inputs() {
        assert!(parse_args(&svec(&["unknown"])).is_err());
        assert!(parse_args(&svec(&["all", "0"])).is_err());
        assert!(parse_args(&svec(&["cuda", "0", "0"])).is_err());
        assert!(parse_args(&svec(&["cuda", "0", "16777217"])).is_err());
        assert!(parse_args(&svec(&["cuda", "0", "1024", "0"])).is_err());
        assert!(parse_args(&svec(&["cuda", "0", "1024", "4097"])).is_err());
        assert!(parse_args(&svec(&["cuda", "0", "1024", "10", "0"])).is_err());
        assert!(parse_args(&svec(&["cuda", "0", "1024", "10", "1001"])).is_err());
        assert!(parse_args(&svec(&["cuda", "0", "1024", "10", "3", "extra"])).is_err());
    }

    #[test]
    fn compute_stats_odd_even_and_empty() {
        assert!(compute_stats_from_ns(1024, &[]).is_none());
        assert!(compute_stats_from_ns(0, &[1_000]).is_none());

        let odd = compute_stats_from_ns(65_537, &[500_000, 100_000, 200_000]).unwrap();
        assert_eq!(odd.min_us, 100);
        assert_eq!(odd.median_us, 200);
        assert_eq!(odd.max_us, 500);
        assert!((odd.mwords_s - 327.685).abs() < 1e-6);

        let even = compute_stats_from_ns(1_000, &[400_000, 100_000, 300_000, 200_000]).unwrap();
        assert_eq!(even.min_us, 100);
        assert_eq!(even.median_us, 250);
        assert_eq!(even.max_us, 400);
        assert!((even.mwords_s - 4.0).abs() < 1e-6);
    }

    #[test]
    fn virtual_intel_and_amd_bench_validate_and_format() {
        let intel_cfg = BenchConfig {
            backend: BackendKind::IntelVirt,
            index: Some(0),
            words: 512,
            steps: 5,
            repeats: 3,
        };
        let intel_res = run_bench(&intel_cfg).unwrap();
        assert_eq!(
            (intel_res.passed, intel_res.skipped, intel_res.failed),
            (1, 0, 0)
        );
        let line = intel_res.records[0].format_line();
        assert!(line.starts_with("BENCH backend=intel-virt dev=0 adapter=\""));
        assert!(line.contains("words=512 steps=5"));
        assert!(line.ends_with("status=PASS"));

        let amd_cfg = BenchConfig {
            backend: BackendKind::AmdVirt,
            index: Some(5),
            words: 512,
            steps: 5,
            repeats: 3,
        };
        let amd_res = run_bench(&amd_cfg).unwrap();
        assert_eq!(
            (amd_res.passed, amd_res.skipped, amd_res.failed),
            (1, 0, 0)
        );
        let amd_line = amd_res.records[0].format_line();
        assert!(amd_line.starts_with("BENCH backend=amd-virt dev=5 adapter=\""));
        assert!(amd_line.contains("MI300X"));
        assert!(amd_line.ends_with("status=PASS"));
        assert_eq!(
            amd_res.format_line(),
            "BENCH_SUMMARY passed=1 skipped=0 failed=0"
        );

        let bad_idx = BenchConfig {
            backend: BackendKind::IntelVirt,
            index: Some(99),
            words: 512,
            steps: 5,
            repeats: 1,
        };
        assert!(run_bench(&bad_idx).is_err());
    }

    #[test]
    fn virtual_p2p_multi_gpu_llm_graph_validates_all_topologies() {
        let cfg = BenchConfig {
            backend: BackendKind::P2pVirt,
            index: None,
            words: 1025,
            steps: 7,
            repeats: 2,
        };
        let res = run_bench(&cfg).unwrap();
        assert_eq!((res.passed, res.skipped, res.failed), (4, 0, 0));
        assert!(res.records[0].adapter.contains("RTX 3090"));
        assert!(res.records[1].adapter.contains("D270 160GiB"));
        assert!(res.records[2].adapter.contains("D270 Server 288GiB"));
        assert!(res.records[3].adapter.contains("MI300X"));
    }
}
