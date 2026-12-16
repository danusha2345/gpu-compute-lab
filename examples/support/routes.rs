//! Decode the two independent process logs. Only validated PCI addresses,
//! numbers and enumerated labels can enter the public JSONL.
use std::{collections::BTreeMap, iter::Peekable, str::Lines};
type Result<T> = std::result::Result<T, &'static str>;
type Log<'a> = Peekable<Lines<'a>>;
const SIZES: [u64; 5] = [4096, 65536, 1048576, 16777216, 67108864];
const N: usize = 21;
const END: &str =
    "PASS host_exchange complete directions=2 sizes=5 corruption_rejected=2 direct=NOT_RUN";

fn ensure(ok: bool, reason: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(reason) }
}
fn next<'a>(log: &mut Log<'a>) -> Result<&'a str> {
    log.next().ok_or("truncated report")
}
fn valid_pci(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 12
        && b[4] == b':'
        && b[7] == b':'
        && b[10] == b'.'
        && b[8] <= b'1'
        && b[11] <= b'7'
        && b.iter()
            .enumerate()
            .all(|(i, c)| matches!(i, 4 | 7 | 10) || c.is_ascii_hexdigit())
}
fn valid_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()) && s.bytes().any(|c| c != b'0')
}

struct Fields<'a>(BTreeMap<&'a str, &'a str>);
impl<'a> Fields<'a> {
    fn parse(line: &'a str, prefix: &str) -> Result<Self> {
        let mut map = BTreeMap::new();
        for field in line
            .strip_prefix(prefix)
            .ok_or("unexpected record")?
            .split_ascii_whitespace()
        {
            let (k, v) = field.split_once('=').ok_or("invalid field")?;
            ensure(map.insert(k, v).is_none(), "duplicate field")?;
        }
        Ok(Self(map))
    }
    fn take(&mut self, key: &str) -> Result<&'a str> {
        self.0.remove(key).ok_or("missing field")
    }
    fn expect(&mut self, key: &str, value: &str) -> Result<()> {
        ensure(self.take(key)? == value, "unexpected field value")
    }
    fn number(&mut self, key: &str) -> Result<u64> {
        self.take(key)?
            .parse()
            .map_err(|_| "invalid unsigned integer")
    }
    fn series(&mut self, key: &str) -> Result<[u64; N]> {
        let mut nums = self
            .take(key)?
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .ok_or("invalid sample array")?
            .split(',');
        let mut out = [0; N];
        for n in &mut out {
            *n = nums
                .next()
                .ok_or("missing sample")?
                .parse()
                .map_err(|_| "invalid sample")?;
        }
        ensure(nums.next().is_none(), "extra sample")?;
        Ok(out)
    }
    fn finish(self) -> Result<()> {
        ensure(self.0.is_empty(), "unknown field")
    }
}

#[derive(PartialEq)]
struct Identity<'a> {
    host: &'a str,
    ids: [&'a str; 2],
    api: u64,
    clock: &'static str,
}
fn identity<'a>(log: &mut Log<'a>, pair: [&str; 2]) -> Result<Option<Identity<'a>>> {
    if !log.peek().is_some_and(|s| s.starts_with("HOST ")) {
        return Ok(None);
    }
    let host = next(log)?;
    let (node, os) = host
        .strip_prefix("HOST node=\"")
        .and_then(|s| s.rsplit_once("\" os="))
        .ok_or("invalid node record")?;
    ensure(
        !node.is_empty() && node != "UNKNOWN",
        "missing node identity",
    )?;
    let clock = match os.split_ascii_whitespace().next() {
        Some("windows") => "GetThreadTimes",
        Some("linux") => "CLOCK_THREAD_CPUTIME_ID",
        _ => return Err("unexpected host OS"),
    };
    let mut ids = [""; 2];
    let mut api = 0;
    for i in 0..2 {
        let mut row = Fields::parse(next(log)?, "CUDA ")?;
        row.expect("pci", pair[i])?;
        ids[i] = row.take("uuid")?;
        ensure(valid_id(ids[i]), "invalid device identity")?;
        let version = row.number("driver_api")?;
        ensure(
            version > 0 && (i == 0 || api == version),
            "inconsistent driver API",
        )?;
        api = version;
        row.finish()?;
    }
    ensure(ids[0] != ids[1], "duplicate device identity")?;
    Ok(Some(Identity {
        host,
        ids,
        api,
        clock,
    }))
}

fn access<'a>(line: &'a str, initiator: &str, owner: &str) -> Result<&'a str> {
    let mut f = Fields::parse(line, "CUDA ")?;
    for key in ["device", "initiator"] {
        f.expect(key, initiator)?;
    }
    for key in ["peer", "owner"] {
        f.expect(key, owner)?;
    }
    f.expect("read_flow", &format!("{owner}->{initiator}"))?;
    f.expect("write_flow", &format!("{initiator}->{owner}"))?;
    for key in ["read", "write", "copy", "signal"] {
        f.expect(key, "UNKNOWN")?;
    }
    f.expect("direct", "NOT_RUN")?;
    let cap = f.take("can_access_peer")?;
    match cap {
        "SUPPORTED" | "UNSUPPORTED" => (),
        "UNKNOWN" => {
            let code = f
                .take("status")?
                .parse::<i32>()
                .map_err(|_| "invalid query status")?;
            let flag = f
                .take("result")?
                .parse::<i32>()
                .map_err(|_| "invalid query flag")?;
            ensure(
                code != 0 || !matches!(flag, 0 | 1),
                "contradictory access result",
            )?;
        }
        _ => return Err("invalid access capability"),
    }
    f.finish()?;
    Ok(cap)
}
fn groups(probe: &mut Log<'_>, pair: [&str; 2], id: Option<&Identity<'_>>) -> Result<&'static str> {
    let mut groups = [None; 2];
    while probe.peek().is_some_and(|s| s.starts_with("VULKAN group=")) {
        let (record, _) = next(probe)?
            .split_once(" name=")
            .ok_or("invalid Vulkan record")?;
        let mut f = Fields::parse(record, "VULKAN ")?;
        let group = f.number("group")?;
        let addr = f.take("pci")?;
        let uuid = f.take("uuid")?;
        f.finish()?;
        ensure(
            addr == "UNKNOWN" || valid_pci(addr),
            "invalid Vulkan address",
        )?;
        if let Some(i) = pair.iter().position(|x| *x == addr) {
            ensure(groups[i].replace(group).is_none(), "ambiguous Vulkan PCI")?;
            if let Some(id) = id {
                ensure(id.ids[i] == uuid, "Vulkan device identity mismatch")?;
            }
        }
    }
    let line = next(probe)?;
    let same = match line {
        "VULKAN same_group=true peer_memory=UNKNOWN" => true,
        "VULKAN same_group=false peer_memory=UNKNOWN" => false,
        s if s.starts_with("VULKAN same_group=UNKNOWN peer_memory=UNKNOWN reason=") => {
            return Ok("null");
        }
        _ => return Err("invalid Vulkan group summary"),
    };
    if id.is_some() || groups.iter().any(Option::is_some) {
        ensure(
            groups.iter().all(Option::is_some) && (groups[0] == groups[1]) == same,
            "Vulkan group summary mismatch",
        )?;
    }
    Ok(if same { "true" } else { "false" })
}

// host_exchange emits the two ordered transfers and then a separate
// two-device generation workload, once per size. Reject missing or duplicate rows.
fn measured<'a>(
    line: &'a str,
    pair: [&str; 2],
    bytes: u64,
    idx: usize,
) -> Result<(String, &'a str)> {
    let mut f = Fields::parse(line, "PASS host_exchange ")?;
    let (path, traffic) = if idx == 2 {
        f.expect("route", "INDEPENDENT")?;
        f.expect("GPUs", "2")?;
        f.expect("work", "generate_per_gpu")?;
        (
            r#""route":"INDEPENDENT","work":"generate_per_gpu""#.to_owned(),
            0,
        )
    } else {
        let (src, dst) = (pair[idx], pair[1 - idx]);
        f.expect("route", "PINNED_HOST")?;
        f.expect("src", src)?;
        f.expect("dst", dst)?;
        (
            format!(r#""route":"PINNED_HOST","src":"{src}","dst":"{dst}""#),
            2 * bytes * N as u64,
        )
    };
    ensure(
        f.number("bytes")? == bytes && f.number("timed_copy_bytes")? == traffic,
        "size or transfer count mismatch",
    )?;
    f.expect("warmup", "1")?;
    ensure(f.number("samples")? == N as u64, "unexpected sample count")?;
    for check in ["gpu_check", "cpu_check", "guards"] {
        f.expect(check, "PASS")?;
    }
    let times = f.series("samples_ns")?;
    ensure(!times.contains(&0), "zero wall time")?;
    let mut sorted = times;
    sorted.sort_unstable();
    let (median, p95) = (sorted[10], sorted[19]);
    ensure(
        f.number("median_ns")? == median && f.number("p95_ns")? == p95,
        "quantile mismatch",
    )?;
    let cpu = f.series("cpu_ns")?;
    let total = cpu
        .iter()
        .try_fold(0u64, |t, x| t.checked_add(*x))
        .ok_or("CPU time overflow")?;
    let zeros = cpu.iter().filter(|&&n| n == 0).count();
    ensure(
        f.number("thread_cpu_ns")? == total && f.number("cpu_zero_samples")? == zeros as u64,
        "CPU metrics mismatch",
    )?;
    let clock = f.take("cpu_clock")?;
    let mut details = String::new();
    match clock {
        "GetThreadTimes" => {
            let cycles = f.number("thread_cycles")?;
            details.push_str(&format!(r#","thread_cycles":{cycles}"#));
        }
        "CLOCK_THREAD_CPUTIME_ID" => (),
        _ => return Err("unsupported CPU clock"),
    }
    if idx != 2 {
        let down = f.series("d2h_ns")?;
        let up = f.series("switch_h2d_ns")?;
        for i in 0..N {
            ensure(
                down[i].checked_add(up[i]) == Some(times[i]),
                "host transfer split mismatch",
            )?;
        }
        let rate = format!("{:.5}", bytes as f64 / median as f64);
        f.expect("payload_GBs", &rate)?;
        details.push_str(&format!(r#","payload_GBs":{rate}"#));
    }
    f.finish()?;
    Ok((
        format!(
            r#"{{{path},"status":"PASS","bytes":{bytes},"timed_copy_bytes":{traffic},"median_ns":{median},"p95_ns":{p95},"thread_cpu_ns":{total},"cpu_zero_samples":{zeros}{details}}}"#
        ),
        clock,
    ))
}

pub fn report(probe: &str, exchange: &str, strict: bool) -> Result<String> {
    let probe = probe.trim_start_matches('\u{feff}');
    let mut p = probe.lines().peekable();
    let mut e = exchange.trim_start_matches('\u{feff}').lines().peekable();
    // Earlier redacted logs contain both programs in one console capture.
    if e.peek().is_some_and(|s| s.starts_with("peer_probe ")) {
        for line in probe.lines() {
            ensure(next(&mut e)? == line, "embedded peer probe mismatch")?;
        }
    }
    let mut header = Fields::parse(next(&mut p)?, "peer_probe ")?;
    let pair = [header.take("a")?, header.take("b")?];
    let [a, b] = pair;
    ensure(valid_pci(a) && valid_pci(b) && a != b, "invalid GPU pair")?;
    for key in ["contexts", "logical_devices", "peer_enable"] {
        header.expect(key, "0")?;
    }
    header.expect("transfer", "NOT_RUN")?;
    header.finish()?;
    ensure(
        next(&mut e)?
            == format!(
                "host_exchange a={a} b={b} peer_enable=0 direct=NOT_RUN host=PORTABLE_PINNED p95=nearest_rank clocks=host cpu_scope=calling_thread cpu_zero=below_resolution"
            ),
        "exchange pair or mode mismatch",
    )?;
    let id = identity(&mut p, pair)?;
    ensure(
        id == identity(&mut e, pair)?,
        "host, PCI or CUDA identity mismatch",
    )?;
    ensure(!strict || id.is_some(), "raw identities required")?;
    let mut rows = Vec::new();
    for (initiator, owner) in [(a, b), (b, a)] {
        let line = next(&mut p)?;
        let cap = access(line, initiator, owner)?;
        ensure(
            next(&mut e)? == line,
            "probe and exchange capabilities differ",
        )?;
        let reason = match cap {
            "UNSUPPORTED" => "CUDA_UNSUPPORTED",
            "SUPPORTED" => "NOT_MEASURED",
            _ => "CUDA_UNKNOWN",
        };
        rows.push(format!(r#"{{"route":"DIRECT","initiator":"{initiator}","owner":"{owner}","can_access_peer":"{cap}","status":"NOT_RUN","reason":"{reason}"}}"#));
    }
    let same = groups(&mut p, pair, id.as_ref())?;
    ensure(p.next().is_none(), "extra probe record")?;
    for receiver in [b, a] {
        ensure(
            next(&mut e)?
                == format!(
                    "PASS corruption receiver={receiver} flipped_bits=1 gpu_mismatches=1 cpu_mismatches=1"
                ),
            "missing corruption control",
        )?;
    }
    let mut clock = id.as_ref().map(|x| x.clock);
    for size in SIZES {
        for idx in 0..3 {
            let (row, c) = measured(next(&mut e)?, pair, size, idx)?;
            ensure(*clock.get_or_insert(c) == c, "inconsistent CPU clock")?;
            rows.push(row);
        }
    }
    ensure(
        next(&mut e)? == END && e.next().is_none(),
        "missing completion or extra exchange data",
    )?;
    let (level, driver) = match id {
        Some(x) => ("verified", x.api.to_string()),
        None => ("pci_only", "null".into()),
    };
    let clock = clock.ok_or("missing clock")?;
    rows.insert(0,format!(r#"{{"schema":1,"a":"{a}","b":"{b}","identity":"{level}","cuda_api":{driver},"vulkan_same_group":{same},"samples":21,"warmup":1,"cpu_clock":"{clock}","corruption_rejected":2}}"#));
    Ok(rows.join("\n"))
}
