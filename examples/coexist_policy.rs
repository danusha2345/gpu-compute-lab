//! Offline comparison of two-process coexist captures for one chosen target.
//! The CLI validates measurements, it never opens a device or applies a limit.
use std::{fs::File, io::Read};
type Result<T> = std::result::Result<T, String>;
const N: usize = 120;
const CASES: [(u64, u64); 5] = [(0, 0), (8192, 1), (65536, 1), (8192, 2), (65536, 2)];
const CAP: u64 = 128 * 1024;

#[derive(Debug, PartialEq)]
struct Sample {
    latencies: [u64; N],
    p99: u64,
    missed: u64,
    rate: u64,
    active_p99: u64,
    max_start: u64,
}

struct Run {
    target: String,
    period: u64,
    rows: Vec<Sample>,
}

struct Fields<'a>(std::str::Split<'a, char>);
impl<'a> Fields<'a> {
    fn begin(line: &'a str, prefix: &str) -> Result<Self> {
        Ok(Self(
            line.strip_prefix(prefix)
                .ok_or("invalid record type")?
                .split(' '),
        ))
    }
    fn get(&mut self, key: &str) -> Result<&'a str> {
        let (name, v) = self
            .0
            .next()
            .and_then(|t| t.split_once('='))
            .ok_or_else(|| format!("missing {key}"))?;
        if name != key || v.is_empty() {
            return Err(format!("invalid {key}"));
        }
        Ok(v)
    }
    fn num(&mut self, key: &str) -> Result<u64> {
        integer(self.get(key)?).map_err(|_| format!("invalid {key}"))
    }
    fn check(&mut self, key: &str, expected: u64) -> Result<()> {
        if self.num(key)? != expected {
            return Err(format!("{key} mismatch"));
        }
        Ok(())
    }
    fn list(&mut self, key: &str) -> Result<[u64; N]> {
        let raw = self
            .get(key)?
            .strip_prefix('[')
            .and_then(|v| v.strip_suffix(']'))
            .ok_or("invalid series")?;
        let mut numbers = raw.split(',');
        let mut values = [0; N];
        for v in &mut values {
            *v = integer(numbers.next().ok_or("missing samples")?)?;
        }
        if numbers.next().is_some() {
            return Err("extra samples".into());
        }
        Ok(values)
    }
    fn end(mut self) -> Result<()> {
        if self.0.next().is_some() {
            return Err("trailing fields".into());
        }
        Ok(())
    }
}

fn integer(v: &str) -> Result<u64> {
    if !v.bytes().all(|b| b.is_ascii_digit()) || (v.len() > 1 && v.starts_with('0')) {
        return Err("expected an unsigned decimal".into());
    }
    v.parse().map_err(|_| "integer out of range".into())
}

fn target_ok(v: &str) -> bool {
    if v == "software" {
        return true;
    }
    let Some((d, rest)) = v.split_once(':') else {
        return false;
    };
    let Some((b, slot)) = rest.split_once(':') else {
        return false;
    };
    let Some((s, f)) = slot.split_once('.') else {
        return false;
    };
    let hex = |v: &str, limit: u32| {
        v.bytes().all(|b| b.is_ascii_hexdigit())
            && u32::from_str_radix(v, 16).is_ok_and(|a| a <= limit)
    };
    matches!(d.len(), 4 | 8)
        && b.len() == 2
        && s.len() == 2
        && f.len() == 1
        && hex(d, 65535)
        && hex(b, 255)
        && hex(s, 31)
        && hex(f, 7)
}

fn parse(text: &str) -> Result<Run> {
    let lines: Vec<_> = text.lines().collect();
    if lines.len() != 6 {
        return Err("expected five traces and a successful summary".into());
    }
    let mut summary = Fields::begin(lines[5], "PASS coexist ")?;
    let target = summary.get("target")?.to_owned();
    if !target_ok(&target) {
        return Err("invalid target".into());
    }
    summary.check("modes", 5)?;
    summary.check("frames", N as u64)?;
    let period = summary.num("period_ns")?;
    if !(4_000_000..=16_000_000).contains(&period) || !period.is_multiple_of(1000) {
        return Err("invalid period".into());
    }
    summary.check("width", 640)?;
    summary.check("height", 360)?;
    if summary.get("verified")? != "all" {
        return Err("verification failed".into());
    }
    summary.end()?;
    let mut owner = None;
    let mut rows = Vec::new();
    for ((chunk, depth), line) in CASES.into_iter().zip(&lines) {
        let mut r = Fields::begin(line, "COEXIST ")?;
        if r.get("mode")? != if chunk == 0 { "solo" } else { "joint" } {
            return Err("mode mismatch".into());
        }
        r.check("chunk", chunk)?;
        r.check("depth", depth)?;
        r.check("frames", N as u64)?;
        r.check("period_ns", period)?;
        let measured = [r.num("p50_ns")?, r.num("p95_ns")?, r.num("p99_ns")?];
        let missed = r.num("missed")?;
        let wall = r.num("wall_ns")?;
        let hashes = r.num("hashes")?;
        let hits = r.num("hits")?;
        let reported = r.get("hashes_per_s")?;
        let latencies = r.list("latency_ns")?;
        let starts = r.list("start_ns")?;
        let pid = r.num("pid")?;
        let child = r.num("child")?;
        let during = r.num("during")?;
        r.end()?;
        if pid == 0
            || pid > u32::MAX as u64
            || *owner.get_or_insert(pid) != pid
            || child == pid
            || child > u32::MAX as u64
        {
            return Err("invalid process identity".into());
        }
        if chunk == 0 {
            if child | hashes | hits | during != 0 {
                return Err("unexpected worker in baseline".into());
            }
        } else if child == 0
            || during == 0
            || hashes > (1 << 30) - chunk
            || hits > hashes
            || !hashes.is_multiple_of(chunk)
            || during > hashes / chunk
        {
            return Err("invalid worker progress".into());
        }
        if wall < N as u64 * period || wall > 120_000_000_000 {
            return Err("invalid elapsed time".into());
        }
        if reported != format!("{:.2}", hashes as f64 * 1e9 / wall as f64) {
            return Err("rate mismatch".into());
        }
        let rate = hashes * 1_000_000_000 / wall;
        let mut active = [0; N];
        let mut last = 0;
        for i in 0..N {
            let offset = i as u64 * period;
            // All frames run serially, measured against the planned start.
            if latencies[i] > wall - offset
                || starts[i] >= latencies[i]
                || offset + starts[i] < last
            {
                return Err(format!("invalid timestamp at frame {i}"));
            }
            active[i] = latencies[i] - starts[i];
            last = offset + latencies[i];
        }
        let mut sorted = latencies;
        sorted.sort_unstable();
        active.sort_unstable();
        let index = |q: usize| (N * q).div_ceil(100) - 1;
        if measured != [50, 95, 99].map(|p| sorted[index(p)])
            || missed != sorted.iter().filter(|&&v| v > period).count() as u64
        {
            return Err("percentile or missed deadline mismatch".into());
        }
        rows.push(Sample {
            latencies,
            missed,
            p99: measured[2],
            rate,
            active_p99: active[index(99)],
            max_start: *starts.iter().max().unwrap(),
        });
    }
    Ok(Run {
        target,
        period,
        rows,
    })
}
#[derive(Debug, Clone, Copy)]
struct Limits {
    budget: u64,
    misses: u64,
}
#[derive(Debug, PartialEq)]
enum Decision {
    Report,
    BaselineOver,
    NoFit,
    Best(usize),
}

fn compare(runs: &[Run], limits: Option<Limits>, verbose: bool) -> Result<Decision> {
    let first = runs.first().ok_or("no logs")?;
    if limits.is_some() && (runs.len() < 3 || first.target == "software") {
        return Err("selection needs at least three captures on a physical target".into());
    }
    for (i, run) in runs.iter().enumerate() {
        if run.target != first.target || run.period != first.period {
            return Err("different targets or frame periods".into());
        }
        if runs[..i].iter().any(|r| r.rows == run.rows) {
            return Err("duplicate capture".into());
        }
    }
    let mut best = None;
    let mut baseline = true;
    for (i, (chunk, depth)) in CASES.iter().copied().enumerate() {
        let rows: Vec<_> = runs.iter().map(|r| &r.rows[i]).collect();
        let mut p99: Vec<_> = rows.iter().map(|r| r.p99).collect();
        let mut rates: Vec<_> = rows.iter().map(|r| r.rate).collect();
        p99.sort_unstable();
        rates.sort_unstable();
        let median = (runs.len() - 1) / 2;
        let worst = *p99.last().unwrap();
        let missed = rows.iter().map(|r| r.missed).max().unwrap();
        let active = rows.iter().map(|r| r.active_p99).max().unwrap();
        let late = rows.iter().map(|r| r.max_start).max().unwrap();
        let eligible = limits.is_some_and(|l| worst <= l.budget && missed <= l.misses);
        if verbose {
            println!(
                "PROFILE chunk={chunk} depth={depth} median_p99_ns={} max_p99_ns={worst} max_active_p99_ns={active} max_start_ns={late} max_missed={missed} min_per_s={} median_per_s={} eligible={eligible}",
                p99[median], rates[0], rates[median]
            );
        }
        if i == 0 {
            baseline = eligible;
        } else if eligible {
            // Prefer the fastest worst run; break ties by latency, then footprint.
            let score = (
                rates[0],
                std::cmp::Reverse(worst),
                std::cmp::Reverse(chunk * depth),
                i,
            );
            if best.is_none_or(|b| score > b) {
                best = Some(score);
            }
        }
    }
    if limits.is_none() {
        return Ok(Decision::Report);
    }
    if !baseline {
        return Ok(Decision::BaselineOver);
    }
    Ok(best.map_or(Decision::NoFit, |(_, _, _, i)| Decision::Best(i)))
}

fn read(path: &str) -> Result<Run> {
    let mut data = String::new();
    File::open(path)
        .and_then(|f| f.take(CAP + 1).read_to_string(&mut data))
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > CAP {
        return Err("capture too large".into());
    }
    parse(data.trim_start_matches('\u{feff}'))
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (limits, files) = match args.as_slice() {
        [flag, files @ ..] if flag == "--report" => (None, files),
        [p, b, m, n, files @ ..] if p == "--p99-us" && m == "--max-misses" => {
            let budget = integer(b)?
                .checked_mul(1000)
                .filter(|x| *x > 0)
                .ok_or("invalid latency budget")?;
            let misses = integer(n)?;
            if misses > N as u64 {
                return Err("invalid missed deadline limit".into());
            }
            (Some(Limits { budget, misses }), files)
        }
        _ => {
            return Err(
                "usage: coexist_policy (--report | --p99-us N --max-misses N) LOG...".into(),
            );
        }
    };
    let runs = files
        .iter()
        .map(|p| read(p).map_err(|e| format!("{p}: {e}")))
        .collect::<Result<Vec<_>>>()?;
    let decision = compare(&runs, limits, true)?;
    let result = match decision {
        Decision::Report => "report_only".to_owned(),
        Decision::BaselineOver => "baseline_over_budget".to_owned(),
        Decision::NoFit => "no_fit".to_owned(),
        Decision::Best(i) => format!("candidate chunk={} depth={}", CASES[i].0, CASES[i].1),
    };
    if let Some(l) = limits {
        println!("LIMITS p99_ns={} max_misses={}", l.budget, l.misses);
    }
    println!(
        "PASS coexist_policy target={} period_ns={} runs={} decision={result}",
        runs[0].target,
        runs[0].period,
        runs.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic(seed: u64) -> String {
        let mut out = String::new();
        let lat = 1_000_000 + seed;
        let values = format!("[{}]", vec![lat.to_string(); N].join(","));
        let starts = format!("[{}]", vec!["10"; N].join(","));
        for (i, (chunk, depth)) in CASES.into_iter().enumerate() {
            let (mode, child, during) = if i == 0 {
                ("solo", 0, 0)
            } else {
                ("joint", 5, 2)
            };
            let hashes = chunk * (i as u64 + 3);
            out += &format!(
                "COEXIST mode={mode} chunk={chunk} depth={depth} frames=120 period_ns=8000000 p50_ns={lat} p95_ns={lat} p99_ns={lat} missed=0 wall_ns=1000000000 hashes={hashes} hits=0 hashes_per_s={hashes}.00 latency_ns={values} start_ns={starts} pid=3 child={child} during={during}\n"
            );
        }
        out + "PASS coexist target=0000:01:00.0 modes=5 frames=120 period_ns=8000000 width=640 height=360 verified=all\n"
    }

    #[test]
    fn reject_tampered_times_and_counts() {
        let log = synthetic(0);
        assert!(parse(&log).is_ok());
        for (a, b) in [
            ("pid=3", "pid=0"),
            ("child=5", "child=3"),
            ("child=0", "child=4"),
            ("during=2", "during=0"),
            ("depth=1", "depth=4"),
            ("missed=0", "missed=1"),
            ("p99_ns=1000000", "p99_ns=50000"),
            ("hashes=32768", "hashes=32767"),
            ("hits=0", "hits=1"),
            ("hashes_per_s=32768.00", "hashes_per_s=32768.01"),
            ("start_ns=[10", "start_ns=[1000000"),
            ("latency_ns=[1000000", "latency_ns=[18446744073709551615"),
            ("start_ns=[", "start_ns=[11,"),
            ("verified=all", "verified=some"),
            ("target=0000:01:00.0", "target=0000:01:32.9"),
        ] {
            assert!(log.contains(a));
            assert!(parse(&log.replacen(a, b, 1)).is_err(), "{a}");
        }
    }

    #[test]
    fn slow_run_or_missed_deadline_blocks_selection() {
        let mut runs: Vec<_> = (0..3).map(|i| parse(&synthetic(i)).unwrap()).collect();
        let limits = Some(Limits {
            budget: 2_000_000,
            misses: 0,
        });
        let pick = |v: &[Run]| compare(v, limits, false).unwrap();
        assert_eq!(pick(&runs), Decision::Best(4));
        runs[0].rows[4].rate = 1;
        assert_eq!(pick(&runs), Decision::Best(2));
        runs[0].rows[4].missed = 1;
        runs[2].rows[2].p99 = 2_000_001;
        assert_eq!(pick(&runs), Decision::Best(3));
        for r in &mut runs[1].rows[1..] {
            r.missed = 1;
        }
        assert_eq!(pick(&runs), Decision::NoFit);
        runs[0].rows[0].p99 = 3_000_000;
        assert_eq!(pick(&runs), Decision::BaselineOver);
    }

    #[test]
    fn refuse_unmatched_or_repeated_captures() {
        let mut r: Vec<_> = (0..3).map(|i| parse(&synthetic(i)).unwrap()).collect();
        let l = Some(Limits {
            budget: 8_000_000,
            misses: 1,
        });
        assert!(compare(&r[..1], l, false).is_err());
        assert_eq!(compare(&r[..1], None, false).unwrap(), Decision::Report);
        r[1].target = "0000:02:00.0".into();
        assert!(compare(&r, l, false).is_err());
        r[1] = parse(&synthetic(0)).unwrap();
        assert!(compare(&r, l, false).is_err());
        r[1] = parse(&synthetic(1)).unwrap();
        r[1].period = 4_000_000;
        assert!(compare(&r, l, false).is_err());
        for run in &mut r {
            run.period = 4_000_000;
            run.target = "software".into();
        }
        assert!(compare(&r, l, false).is_err());
    }
}
