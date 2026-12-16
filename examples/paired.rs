//! Two nodes, one scheduler. The remote peer runs one fixed GPU kernel and
//! returns the resulting words over a private SSH process's standard streams.
//! No service, shell script, network listener or remote source upload.
#[path = "support/mining.rs"]
mod mining;
use gpu_compute_lab::{
    ComputeQueue,
    driver::{Adapter, Backend},
    pipe::{self, PipeQueue},
    scheduler::{
        Device, Pool,
        diagnostic::{self, WORDS as N},
    },
};
use std::{
    io,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;

fn target(s: &str, node: &str) -> Result<Device> {
    let (prefix, pci) = s
        .split_once('@')
        .ok_or("expected opencl@PCI, vulkan@PCI or cuda@PCI")?;
    let backend = match prefix {
        "cuda" => Backend::Cuda,
        "opencl" => Backend::OpenCl,
        "vulkan" => Backend::Vulkan,
        _ => return Err("invalid backend".into()),
    };
    // Restrict SSH argv to a canonical numeric BDF. The adapter rechecks
    // both PCI identity and any GCL_REQUIRE_PCI pin on its own host.
    let bytes = pci.as_bytes();
    if bytes.len() != 12
        || bytes[4] != b':'
        || bytes[7] != b':'
        || bytes[10] != b'.'
        || bytes
            .iter()
            .enumerate()
            .any(|(i, c)| ![4, 7, 10].contains(&i) && !c.is_ascii_hexdigit())
        || bytes[8] > b'1'
        || bytes[11] > b'7'
    {
        return Err("expected canonical PCI address".into());
    }
    Ok(Device {
        node: node.to_owned(),
        pci: pci.to_ascii_lowercase(),
        backend,
    })
}

fn validate_ssh(alias: &str, exe: &str) -> Result<()> {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"._-".contains(&b);
    let drive = exe.as_bytes();
    let windows = drive.len() >= 3
        && drive[0].is_ascii_alphabetic()
        && drive[1] == b':'
        && matches!(drive[2], b'/' | b'\\');
    let path = if windows { &exe[2..] } else { exe };
    if !alias
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        || !alias.bytes().all(allowed)
        || alias.eq_ignore_ascii_case("local")
        || !(windows || path.starts_with('/'))
        || !path
            .bytes()
            .all(|b| allowed(b) || b == b'/' || (windows && b == b'\\'))
        || path.split(['/', '\\']).any(|s| s == ".." || s == ".")
        || !matches!(
            path.rsplit(['/', '\\']).next(),
            Some("paired.exe" | "paired")
        )
    {
        return Err(
            "expected a configured SSH alias and absolute paired executable path without spaces"
                .into(),
        );
    }
    Ok(())
}

struct Remote {
    queue: Option<PipeQueue<ChildStdout, ChildStdin>>,
    process: Child,
}

impl Remote {
    fn start(d: &Device, exe: &str, pow: bool) -> Result<Self> {
        validate_ssh(&d.node, exe)?;
        let mut process = Command::new("ssh")
            .args([
                "-T",
                "-o",
                "BatchMode=yes",
                "-o",
                "ConnectTimeout=8",
                "-o",
                "ServerAliveInterval=10",
                "-o",
                "ServerAliveCountMax=2",
                &d.node,
                exe,
                if pow { "pow-worker" } else { "worker" },
                &format!("{}@{}", d.backend.name(), d.pci),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let input = process.stdout.take().expect("piped stdout");
        let output = process.stdin.take().expect("piped stdin");
        let mut remote = Self {
            queue: None,
            process,
        };
        remote.queue = Some(PipeQueue::connect(
            input,
            output,
            &d.pci,
            d.backend,
            if pow { mining::WORDS } else { N },
        )?);
        Ok(remote)
    }
}
impl ComputeQueue for Remote {
    fn execute(&mut self, data: &mut [u32], steps: u32) -> Result<()> {
        self.queue
            .as_mut()
            .ok_or("closed remote queue")?
            .execute(data, steps)
    }
}
impl Drop for Remote {
    fn drop(&mut self) {
        drop(self.queue.take()); // EOF ends this one worker.
        let until = Instant::now() + Duration::from_secs(4);
        while Instant::now() < until {
            if let Ok(Some(_)) = self.process.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

// Controlled loss of a real worker's reply, never an interruption of a host
// process or device. Only these stateless, CPU-verifiable ranges are replayed.
fn recover(devices: &[Device], exe: String) -> Result<()> {
    use gpu_compute_lab::scheduler::{
        Job, JobEpoch,
        ranges::{Claim, Ranges},
    };
    use gpu_compute_lab::validate;
    const N_RANGES: usize = 16;
    let a = devices[0].clone();
    let b = devices[1].clone();
    let mut local = Pool::build(vec![a.clone()], mining::WORDS, move |_| {
        local_queue(&a, true)
    })?;
    let mut remote = Pool::build(vec![b.clone()], mining::WORDS, move |_| {
        Ok(Box::new(Remote::start(&b, &exe, true)?))
    })?;
    let epoch = JobEpoch::default();
    let mut ledger = Ranges::new(N_RANGES, epoch.clone())?;
    let first = |index: usize| 0x1000_0000 + (index * mining::COUNT) as u32;
    let compute = |pool: &mut Pool, t: &Claim| -> Result<Vec<u32>> {
        let job = Job {
            data: mining::bases(first(t.index()), 32, mining::COUNT),
            steps: 1,
        };
        let mut result = pool
            .execute_current(vec![job], &epoch)?
            .ok_or("unexpected cancellation")?;
        Ok(result.jobs.pop().ok_or("missing completion")?.data)
    };
    let verify = |t: &Claim, data: &[u32]| -> Result<()> {
        let cpu = mining::prefixes(&mining::template(), first(t.index()), mining::COUNT)?;
        validate(data, &mining::masks(&cpu, 32))
    };
    let mut outputs: Vec<Option<Vec<u32>>> = (0..N_RANGES).map(|_| None).collect();
    let commit = |ledger: &mut Ranges,
                  t: &Claim,
                  data: Vec<u32>,
                  out: &mut [Option<Vec<u32>>]|
     -> Result<()> {
        verify(t, &data)?;
        if out[t.index()].is_some() || !ledger.publish_verified(t, || out[t.index()] = Some(data)) {
            return Err("rejected verified range".into());
        }
        Ok(())
    };
    let mut delayed = None;
    for i in 0..2 {
        let left = ledger.claim(0)?.ok_or("no local assignment")?;
        let right = ledger.claim(1)?.ok_or("no remote assignment")?;
        let (l, r) = std::thread::scope(|s| -> Result<_> {
            let pending = s.spawn(|| compute(&mut remote, &right));
            let l = compute(&mut local, &left)?;
            Ok((l, pending.join().map_err(|_| "lost remote thread")??))
        })?;
        commit(&mut ledger, &left, l, &mut outputs)?;
        if i == 0 {
            commit(&mut ledger, &right, r, &mut outputs)?;
        } else {
            delayed = Some((right, r));
        }
    }
    drop(remote);
    let (old, late) = delayed.ok_or("no delayed reply")?;
    if ledger.retire(1) != 1 {
        return Err("wrong number of ranges to retry".into());
    }
    let retry = ledger.claim(0)?.ok_or("missing retry")?;
    if retry.index() != old.index() || retry.attempt() <= old.attempt() {
        return Err("wrong assignment".into());
    }
    let replacement = compute(&mut local, &retry)?;
    if replacement != late {
        return Err("GPU results disagree".into());
    }
    commit(&mut ledger, &retry, replacement, &mut outputs)?;
    if ledger.publish_verified(&old, || {}) || ledger.publish_verified(&retry, || {}) {
        return Err("late or duplicate completion accepted".into());
    }
    while let Some(t) = ledger.claim(0)? {
        let data = compute(&mut local, &t)?;
        commit(&mut ledger, &t, data, &mut outputs)?;
    }
    if !ledger.complete() || outputs.iter().any(Option::is_none) {
        return Err("incomplete coverage".into());
    }
    let hits: u64 = outputs
        .iter()
        .flatten()
        .flatten()
        .map(|n| u64::from(n.count_ones()))
        .sum();
    let mut cancelled = Ranges::new(1, epoch.clone())?;
    let revoked = cancelled.claim(0)?.ok_or("no cancellation probe")?;
    epoch.cancel();
    if cancelled.publish_verified(&revoked, || {})
        || cancelled.retire(0) != 0
        || cancelled.claim(0)?.is_some()
    {
        return Err("revoked range escaped".into());
    }
    println!(
        "PASS recover injected=withheld_reply distinct={} attempts=17 local_attempts=15 remote_attempts=2 reissued={} unique_nonces={} hits={hits} stale=0 duplicates=0",
        ledger.published(),
        retry.index(),
        N_RANGES * mining::COUNT
    );
    Ok(())
}

fn run(local: &str, alias: &str, path: &str, remote: &str, mode: &str) -> Result<()> {
    let pow = mode != "run";
    validate_ssh(alias, path)?;
    let devices = vec![target(local, "local")?, target(remote, alias)?];
    if pow && devices.iter().any(|d| d.backend != Backend::Vulkan) {
        return Err("pow requires vulkan@PCI".into());
    }
    if mode == "recover" {
        return recover(&devices, path.to_owned());
    }
    let nodes = devices.clone();
    let exe = path.to_owned();
    let pool = Pool::build(devices, if pow { mining::WORDS } else { N }, move |i| {
        let d = &nodes[i];
        if i == 0 {
            local_queue(d, pow)
        } else {
            Ok(Box::new(Remote::start(d, &exe, pow)?))
        }
    })?;
    if pow {
        return mining::verify(pool);
    }
    diagnostic::verify(pool)?.print("paired");
    Ok(())
}

fn local_queue(d: &Device, pow: bool) -> Result<Box<dyn ComputeQueue>> {
    let gpu = Adapter::select(&d.pci, Some(d.backend))?;
    if pow {
        mining::calibrate(&gpu, false)
    } else {
        gpu.queue(N)
    }
}
fn main() -> Result<()> {
    const USAGE: &str = "usage: paired run|pow|recover <api@local-pci> <ssh-alias> <absolute-remote-paired-path> <api@remote-pci>";
    match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [mode, pci] if mode == "worker" || mode == "pow-worker" => {
            let pow = mode == "pow-worker";
            let d = target(pci, "local")?;
            let mut queue = local_queue(&d, pow)?;
            pipe::serve(
                io::stdin().lock(),
                io::stdout().lock(),
                &d.pci,
                d.backend,
                if pow { mining::WORDS } else { N },
                &mut *queue,
            )
        }
        [mode, local, alias, path, remote]
            if mode == "run" || mode == "pow" || mode == "recover" =>
        {
            run(local, alias, path, remote, mode)
        }
        _ => Err(USAGE.into()),
    }
}

#[test]
fn fixed_worker_arguments_only() {
    assert!(target("cuda@0000:21:00.0", "host").is_ok());
    assert!(target("opencl@0000:21:20.0", "host").is_err());
    assert!(validate_ssh("test-node", "E:/lab/paired.exe").is_ok());
    assert!(validate_ssh("test-node", "/tmp/lab/paired").is_ok());
    assert!(validate_ssh("test-node", "./paired").is_err());
    assert!(validate_ssh("-o", "/tmp/paired").is_err());
}
