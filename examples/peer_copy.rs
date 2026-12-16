//! Explicit CUDA peer access only. Each directed operation is isolated
//! in a fresh process so a failed route cannot poison the next CUDA context.
use gpu_compute_lab::{
    cuda::peer::{self, Flow, Outcome},
    scheduler::validate_pool_binding,
};
use std::{
    env,
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Route {
    initiator: usize,
    owner: usize,
    flow: Flow,
}

impl Route {
    fn label(self) -> &'static str {
        match self.flow {
            Flow::Push => "PUSH",
            Flow::Pull => "PULL",
        }
    }
    fn endpoints(self) -> (usize, usize) {
        match self.flow {
            Flow::Push => (self.initiator, self.owner),
            Flow::Pull => (self.owner, self.initiator),
        }
    }
}

fn routes(n: usize) -> impl Iterator<Item = Route> {
    (0..n).flat_map(move |initiator| {
        (0..n)
            .filter(move |&owner| owner != initiator)
            .flat_map(move |owner| {
                [Flow::Push, Flow::Pull].map(|flow| Route {
                    initiator,
                    owner,
                    flow,
                })
            })
    })
}

fn child(pci: &[String], i: &str, j: &str, op: &str) -> Result<()> {
    let flow = match op {
        "PUSH" => Flow::Push,
        "PULL" => Flow::Pull,
        _ => return Err("invalid peer operation".into()),
    };
    let index = |v: &str| v.parse().map_err(|_| "invalid route index");
    match peer::exercise(pci, index(i)?, index(j)?, flow)? {
        Outcome::Unsupported(reason) => println!("UNSUPPORTED reason={reason} transfer=NOT_RUN"),
        Outcome::NotRun(reason) => println!("NOT_RUN reason={reason}"),
        Outcome::Verified { transfers, bytes } => println!(
            "VERIFIED transfers={transfers} bytes={bytes} first_bytes=4096 device_memory=PASS peer_va=PASS receiver=PASS readback=PASS guards=PASS source_unchanged=PASS negative_control=PASS disabled=PASS"
        ),
    }
    Ok(())
}

fn run_route(pci: &[String], r: Route) -> Result<String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let mut worker = Command::new(exe)
        .arg("--one")
        .arg(r.initiator.to_string())
        .arg(r.owner.to_string())
        .arg(r.label())
        .args(pci)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    loop {
        match worker.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(status)) => return Err(format!("child {status}")),
            Ok(None) if start.elapsed() < Duration::from_secs(60) => {
                thread::sleep(Duration::from_millis(20))
            }
            other => {
                let _ = worker.kill();
                let _ = worker.wait();
                return Err(other
                    .err()
                    .map_or_else(|| "route timeout".into(), |e| e.to_string()));
            }
        }
    }
    // The worker writes exactly one short line. Reject unexpected output.
    let mut s = String::new();
    worker
        .stdout
        .take()
        .ok_or("missing route output")?
        .take(1025)
        .read_to_string(&mut s)
        .map_err(|e| e.to_string())?;
    if s.len() > 1024 || s.lines().count() != 1 {
        return Err("invalid route output".into());
    }
    Ok(s.trim().to_owned())
}

#[derive(Default, Debug, PartialEq, Eq)]
struct Totals {
    verified: usize,
    unsupported: usize,
    skipped: usize,
    errors: usize,
}

fn matrix(pci: &[String], mut run: impl FnMut(Route) -> Result<String>) -> Totals {
    let mut totals = Totals::default();
    for route in routes(pci.len()) {
        let (src, dst) = route.endpoints();
        let detail = match run(route) {
            Ok(line) if line.starts_with("VERIFIED ") => {
                totals.verified += 1;
                line
            }
            Ok(line) if line.starts_with("UNSUPPORTED ") => {
                totals.unsupported += 1;
                line
            }
            Ok(line) if line.starts_with("NOT_RUN ") => {
                totals.skipped += 1;
                line
            }
            other => {
                totals.errors += 1;
                let error = other
                    .err()
                    .unwrap_or_else(|| "unknown worker status".into());
                format!("ERROR reason={error:?}")
            }
        };
        println!(
            "ROUTE peer_copy initiator={} owner={} op={} src={} dst={} transport=UNKNOWN status={detail}",
            pci[route.initiator],
            pci[route.owner],
            route.label(),
            pci[src],
            pci[dst]
        );
    }
    totals
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [mode, i, j, op, pci @ ..] if mode == "--one" => child(pci, i, j, op),
        [mode, pci @ ..] if mode == "--pool" => {
            validate_pool_binding(pci)?;
            println!(
                "peer_copy api=CUDA mechanism=PEER_KERNEL host_fallback=0 workers={} sizes=4096,1,4095,4096,4097,65536,4096",
                pci.len()
            );
            let t = matrix(pci, |r| run_route(pci, r));
            println!(
                "DONE peer_copy verified={} unsupported={} not_run={} errors={}",
                t.verified, t.unsupported, t.skipped, t.errors
            );
            if t.errors > 0 {
                return Err("peer route failures".into());
            }
            Ok(())
        }
        _ => Err("usage: peer_copy --pool <PCI> [<PCI> ...]".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn asymmetric_links_and_failures_are_independent() {
        assert_eq!(routes(1).count(), 0);
        let pci = ["a".into(), "b".into(), "c".into()];
        let mut first = true;
        let t = matrix(&pci, |r| {
            assert_ne!(r.initiator, r.owner);
            if std::mem::take(&mut first) {
                return Err("injected route error".into());
            }
            Ok(if r.initiator == 2 {
                "NOT_RUN absent"
            } else if r.owner == 0 {
                "UNSUPPORTED direction"
            } else {
                "VERIFIED mock"
            }
            .to_owned())
        });
        assert_eq!(
            t,
            Totals {
                verified: 5,
                unsupported: 2,
                skipped: 4,
                errors: 1
            }
        );
        for n in [2, 3, 9, 25] {
            assert_eq!(routes(n).count(), n * (n - 1) * 2);
        }
    }

    #[test]
    fn push_and_pull_reverse_data_direction_only() {
        let v: Vec<_> = routes(2).map(Route::endpoints).collect();
        assert_eq!(v, [(0, 1), (1, 0), (1, 0), (0, 1)]);
    }
}
