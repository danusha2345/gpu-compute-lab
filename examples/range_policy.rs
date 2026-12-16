//! Offline policy for the fixed resident_range SHA-256d workload only.
//! Build both examples together. Capture one fresh child process per file:
//! range_policy --capture NODE DEVICE DRIVER PCI|--software > run.log
//! range_policy train1.log train2.log check1.log check2.log check3.log [...]
//! NODE/DEVICE/DRIVER are operator attestations. SHA-256 detects damage,
//! not malicious edits. Runs have fresh timings but repeat the same nonces.
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    process::Command,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, String>;
type Times = [u64; 9];
const PACKS: [usize; 4] = [1, 4, 8, 32];
const LIMIT: u64 = 128 * 1024;

fn hash(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

fn key(node: &str, device: &str, driver: &str, target: &str, exe: &str) -> Result<String> {
    for id in [node, device, driver, target] {
        if !(1..=128).contains(&id.len())
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
            || matches!(id, "unknown" | "NA" | "none")
        {
            return Err(format!("invalid identity: {id}"));
        }
    }
    if exe.len() != 64 || !exe.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid executable digest".into());
    }
    let a = hash(include_bytes!("shaders/pow.spv"));
    let b = hash(include_bytes!("shaders/resident_range.spv"));
    Ok(format!(
        "PROFILE v1 node={node} device={device} driver={driver} target={target} exe={exe} api=Vulkan1.1 shader_a={a} shader_b={b} workload=sha256d_prefix nonces=262144 packs=1,4,8,32 group=128 steps=1 depth=1 input=array,scalar output=mask32"
    ))
}

fn capture(node: &str, device: &str, driver: &str, arg: &str) -> Result<()> {
    let target = if arg == "--software" { "software" } else { arg };
    let mut exe = env::current_exe().map_err(|e| e.to_string())?;
    exe.set_file_name(format!("resident_range{}", env::consts::EXE_SUFFIX));
    let digest = || {
        fs::read(&exe)
            .map(|b| hash(&b))
            .map_err(|e| format!("{}: {e}", exe.display()))
    };
    let binary = digest()?;
    let profile = key(node, device, driver, target, &binary)?;
    let epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis();
    let start = Instant::now();
    let child = Command::new(&exe)
        .arg(arg)
        .output()
        .map_err(|e| e.to_string())?;
    let elapsed = start.elapsed().as_nanos();
    if !child.status.success() || !child.stderr.is_empty() {
        return Err(format!(
            "resident_range {}: {}",
            child.status,
            String::from_utf8_lossy(&child.stderr)
        ));
    }
    if digest()? != binary {
        return Err("benchmark changed during capture".into());
    }
    let body = String::from_utf8(child.stdout)
        .map_err(|e| e.to_string())?
        .replace("\r\n", "\n");
    let data = format!("{profile}\nRUN v1 unix_ms={epoch} elapsed_ns={elapsed}\n{body}");
    let log = format!("{data}sha256={}\n", hash(data.as_bytes()));
    parse(&log)?;
    print!("{log}");
    Ok(())
}

struct Fields<'a>(BTreeMap<&'a str, &'a str>);

impl<'a> Fields<'a> {
    fn new(line: Option<&'a str>, prefix: &str) -> Result<Self> {
        let row = line
            .and_then(|s| s.strip_prefix(prefix))
            .ok_or_else(|| format!("missing {prefix}"))?;
        let mut fields = BTreeMap::new();
        for token in row.split(' ') {
            let (k, v) = token.split_once('=').ok_or("bad field")?;
            if fields.insert(k, v).is_some() {
                return Err(format!("duplicate field {k}"));
            }
        }
        Ok(Self(fields))
    }
    fn get(&mut self, k: &str) -> Result<&'a str> {
        self.0.remove(k).ok_or_else(|| format!("missing {k}"))
    }
    fn expect(&mut self, k: &str, v: impl ToString) -> Result<()> {
        if self.get(k)? != v.to_string() {
            return Err(format!("mismatch in {k}"));
        }
        Ok(())
    }
    fn positive(&mut self, k: &str) -> Result<u64> {
        self.get(k)?
            .parse::<u64>()
            .ok()
            .filter(|v| *v > 0)
            .ok_or_else(|| format!("invalid {k}"))
    }
    fn times(&mut self, k: &str) -> Result<Times> {
        self.get(k)?
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .ok_or("bad timing array")?
            .split(',')
            .map(str::parse::<u64>)
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| format!("invalid {k}"))?
            .try_into()
            .map_err(|_| format!("expected 9 values in {k}"))
    }
    fn finish(self) -> Result<()> {
        if !self.0.is_empty() {
            return Err(format!("unexpected fields {:?}", self.0.keys()));
        }
        Ok(())
    }
}

fn median(mut t: Times) -> u64 {
    t.sort_unstable();
    t[4]
}

fn wins(a: Times, b: Times) -> usize {
    a.iter().zip(&b).filter(|(x, y)| y < x).count()
}

fn strong(a: Times, b: Times) -> bool {
    // Require an outright majority both when B runs second (5 AB pairs)
    // and when B runs first (4 BA pairs), even if 7/9 passed overall.
    u128::from(median(b)) * 100 <= u128::from(median(a)) * 95
        && wins(a, b) >= 7
        && (0..2).all(|start| (start..9).step_by(2).filter(|&i| b[i] < a[i]).count() >= 3)
}

fn second_wins(a: Times, b: Times) -> usize {
    (0..9)
        .filter(|&i| if i % 2 == 0 { b[i] < a[i] } else { a[i] < b[i] })
        .count()
}

struct Run {
    profile: String,
    epoch: u64,
    cost: u64,
    packs: Vec<[Times; 2]>,
}

fn pass(mut f: Fields<'_>, target: &str, pack: usize, cost: &mut u128) -> Result<[Times; 2]> {
    let n = 262_144 / pack;
    f.expect("target", target)?;
    f.expect("order", "AB,BA")?;
    for (k, v) in [
        ("pack", pack),
        ("nonces", 262_144),
        ("words", n),
        ("group", 128),
        ("pairs", 9),
        ("warmup", 1),
        ("first_base", 268_697_600),
        ("a_upload_bytes", 4 * n),
        ("b_upload_bytes", 4),
        ("read_bytes", 4 * n),
        ("submissions", 3),
        ("measured_submissions", 54),
        ("checked_words", 18 * n),
        ("hits", 9281),
    ] {
        f.expect(k, v)?;
    }
    let mut times = [[0; 9]; 2];
    for (t, path) in times.iter_mut().zip(["a", "b"]) {
        *t = f.times(&format!("{path}_ns"))?;
        let mut sums = [0u128; 9];
        for phase in ["prep", "write", "dispatch", "read"] {
            let parts = f.times(&format!("{path}_{phase}_ns"))?;
            for (s, dt) in sums.iter_mut().zip(parts) {
                if phase != "prep" && dt == 0 {
                    return Err(format!("zero {phase}"));
                }
                *s += u128::from(dt);
            }
        }
        if sums != t.map(u128::from) {
            return Err(format!("inconsistent phases in {path}"));
        }
        *cost += sums.iter().sum::<u128>();
        f.expect(&format!("{path}_median_ns"), median(*t))?;
    }
    let [a, b] = times;
    f.expect(
        "speedup",
        format!("{:.6}", median(a) as f64 / median(b) as f64),
    )?;
    f.expect("paired_wins", wins(a, b))?;
    for k in ["reference_ns", "verify_ns"] {
        let v = f.times(k)?;
        if v.contains(&0) {
            return Err(format!("zero {k}"));
        }
        *cost += v.into_iter().map(u128::from).sum::<u128>();
    }
    f.finish()?;
    Ok(times)
}

fn parse(text: &str) -> Result<Run> {
    let normal = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let (data, digest) = normal
        .strip_suffix('\n')
        .unwrap_or(&normal)
        .rsplit_once("sha256=")
        .ok_or("missing checksum")?;
    if !data.ends_with('\n') || hash(data.as_bytes()) != digest {
        return Err("checksum mismatch".into());
    }
    let mut rows = data.lines();
    let first = rows.next().ok_or("missing profile")?;
    let mut k = Fields::new(Some(first), "PROFILE v1 ")?;
    let target = k.get("target")?;
    let profile = key(
        k.get("node")?,
        k.get("device")?,
        k.get("driver")?,
        target,
        k.get("exe")?,
    )?;
    if first != profile {
        return Err("unsupported version, shader or geometry".into());
    }
    let mut r = Fields::new(rows.next(), "RUN v1 ")?;
    let epoch = r.positive("unix_ms")?;
    let cost = r.positive("elapsed_ns")?;
    r.finish()?;
    let mut init = Fields::new(rows.next(), "INIT resident_range ")?;
    init.expect("target", target)?;
    init.expect("clock", "host_elapsed")?;
    let mut counted =
        u128::from(init.positive("open_ns")?) + u128::from(init.positive("kernels_ns")?);
    init.finish()?;
    let mut packs = Vec::new();
    for pack in PACKS {
        let mut c = Fields::new(rows.next(), "CHECK resident_range ")?;
        c.expect("pack", pack)?;
        c.expect("end", "u32_max")?;
        c.expect("count", 130 * pack - 1)?;
        c.expect("singleton", "ok")?;
        c.expect("overflow", "blocked")?;
        c.expect("poisoned_tails", 2)?;
        c.expect("headers", 2)?;
        c.expect("checked_words", if pack == 1 { 2080 } else { 2096 })?;
        c.finish()?;
        let mut s = Fields::new(rows.next(), "SETUP resident_range ")?;
        s.expect("target", target)?;
        s.expect("pack", pack)?;
        s.expect("table_bytes", 1024)?;
        s.expect("table_submissions", 1)?;
        for field in [
            "alloc_ns",
            "a_init_ns",
            "b_init_ns",
            "a_warm_ns",
            "b_warm_ns",
            "warm_reference_ns",
            "warm_verify_ns",
            "a_switch_ns",
            "b_switch_ns",
            "a_first_ns",
            "b_first_ns",
            "switch_reference_ns",
            "switch_verify_ns",
        ] {
            counted += u128::from(s.positive(field)?);
        }
        s.finish()?;
        packs.push(pass(
            Fields::new(rows.next(), "PASS resident_range ")?,
            target,
            pack,
            &mut counted,
        )?);
    }
    if rows.next().is_some() || counted > u128::from(cost) {
        return Err("unexpected rows or impossible elapsed time".into());
    }
    Ok(Run {
        profile,
        epoch,
        cost,
        packs,
    })
}

#[derive(Debug, PartialEq, Eq)]
struct Choice {
    trained: bool,
    rollback: Option<usize>,
    confirmed: bool,
    saving: u64,
}

fn choose(samples: &[[Times; 2]]) -> Choice {
    let trained = samples[..2].iter().all(|&[a, b]| strong(a, b));
    let controls = &samples[2..];
    let mut bad = 0;
    let mut good = 0;
    let mut rollback = None;
    let mut savings = Vec::new();
    for (i, &[a, b]) in controls.iter().enumerate() {
        if strong(a, b) {
            good += 1;
        }
        bad = if strong(b, a) { bad + 1 } else { 0 };
        if trained && bad == 2 {
            rollback = Some(i + 1);
            break;
        }
        savings.push(median(a).saturating_sub(median(b)));
    }
    // A marginal result is not enough to recommend B for the next session.
    let confirmed = trained && rollback.is_none() && good * 3 >= controls.len() * 2;
    savings.sort_unstable();
    let saving = if confirmed {
        savings[(savings.len() - 1) / 2]
    } else {
        0
    };
    Choice {
        trained,
        rollback,
        confirmed,
        saving,
    }
}

fn analyze(runs: &[Run]) -> Result<()> {
    if runs.len() < 5 {
        return Err("need two training runs and at least three controls".into());
    }
    let mut unique = HashSet::new();
    for (i, run) in runs.iter().enumerate() {
        if run.profile != runs[0].profile {
            return Err(format!("profile mismatch at run {}", i + 1));
        }
        if i > 0 && run.epoch <= runs[i - 1].epoch {
            return Err("runs are repeated or unordered".into());
        }
        for pair in &run.packs {
            if !unique.insert(*pair) {
                return Err("duplicate timing series".into());
            }
        }
    }
    let training = u128::from(runs[0].cost) + u128::from(runs[1].cost);
    println!("{}", runs[0].profile);
    for (i, pack) in PACKS.into_iter().enumerate() {
        let samples = runs.iter().map(|r| r.packs[i]).collect::<Vec<_>>();
        let decisions = samples
            .iter()
            .map(|&[a, b]| {
                if strong(a, b) {
                    'B'
                } else if strong(b, a) {
                    'A'
                } else {
                    '-'
                }
            })
            .collect::<String>();
        let choice = choose(&samples);
        let order = samples
            .iter()
            .map(|&[a, b]| second_wins(a, b).to_string())
            .collect::<Vec<_>>()
            .join(",");
        let trained = if choice.trained { "B" } else { "A" };
        let selected = if choice.confirmed { "B" } else { "A" };
        let rollback = choice
            .rollback
            .map_or_else(|| "none".to_string(), |n| n.to_string());
        // Conservative: charge BOTH complete calibration processes, including
        // all four pack sizes and reference checks, to a single pack.
        let payback = if choice.saving == 0 {
            "NA".into()
        } else {
            training.div_ceil(u128::from(choice.saving)).to_string()
        };
        println!(
            "PASS range_policy pack={pack} training=2 controls={} decisions={decisions} second_wins=[{order}] trained={trained} rollback_control={rollback} selected={selected} training_ns={training} saving_ns={} payback_ranges={payback} workload=fixed_replay",
            runs.len() - 2,
            choice.saving
        );
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if let [flag, node, device, driver, arg] = args.as_slice()
        && flag == "--capture"
    {
        return capture(node, device, driver, arg);
    }
    if !(5..=128).contains(&args.len()) || args[0].starts_with("--") {
        return Err("usage: range_policy --capture NODE DEVICE DRIVER <PCI|--software>  OR  range_policy train1 train2 check1 check2 check3 [...]".into());
    }
    let mut runs = Vec::new();
    for path in args {
        if fs::metadata(&path)
            .map_err(|e| format!("{path}: {e}"))?
            .len()
            > LIMIT
        {
            return Err(format!("oversized log: {path}"));
        }
        let data = fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
        runs.push(parse(&data).map_err(|e| format!("{path}: {e}"))?);
    }
    analyze(&runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: [Times; 2] = [[100; 9], [95; 9]];
    const LOSS: [Times; 2] = [[95; 9], [100; 9]];
    const NOISE: [Times; 2] = [[100; 9], [96; 9]];

    #[test]
    fn two_independent_training_wins_and_control_confirmation() {
        let stable = choose(&[GOOD, GOOD, GOOD, NOISE, GOOD]);
        assert!(stable.trained && stable.confirmed);
        assert_eq!(stable.saving, 5);
        assert!(!choose(&[NOISE, GOOD, GOOD, GOOD, GOOD]).trained);
        assert!(!choose(&[GOOD, GOOD, NOISE, GOOD, NOISE]).confirmed);
    }

    #[test]
    fn repeated_losses_latch_fallback() {
        let choice = choose(&[GOOD, GOOD, LOSS, LOSS, GOOD, GOOD, GOOD, GOOD]);
        assert!(choice.trained && !choice.confirmed);
        assert_eq!(choice.rollback, Some(2));
        assert_eq!(choice.saving, 0);
        assert_eq!(choose(&[GOOD, GOOD, LOSS, NOISE, LOSS]).rollback, None);
    }

    #[test]
    fn second_runner_advantage_and_one_sided_wins_are_rejected() {
        let a = [59, 44, 59, 44, 59, 44, 59, 44, 59];
        let b = [44, 59, 44, 59, 44, 59, 44, 59, 44];
        assert_eq!(second_wins(a, b), 9);
        assert!(!strong(a, b));
        assert!(!strong([100; 9], [90, 90, 90, 90, 90, 110, 90, 110, 90]));
        assert!(strong([100; 9], [90, 90, 90, 90, 90, 90, 90, 110, 110]));
    }

    #[test]
    fn malformed_duplicate_and_mixed_profiles_fail_closed() {
        assert!(parse("PASS resident_range\nsha256=none").is_err());
        assert!(Fields::new(Some("RUN v1 k=1 k=1"), "RUN v1 ").is_err());
        let mut runs: Vec<_> = (1..=5)
            .map(|i| Run {
                profile: "one".into(),
                epoch: i,
                cost: 1,
                packs: (0..4).map(|p| [[i * 10 + p; 9], [1; 9]]).collect(),
            })
            .collect();
        assert!(analyze(&runs[..4]).is_err());
        runs[4].profile = "other".into();
        assert!(analyze(&runs).is_err());
        runs[4].profile = "one".into();
        runs[4].packs[0] = runs[0].packs[0];
        assert!(analyze(&runs).is_err());
    }
}
