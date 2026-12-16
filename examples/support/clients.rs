//! Each client is a separate context on the same explicitly chosen device.
//! The admission code sees only an optional priority and a synchronous call.
use super::*;
use gpu_compute_lab::scheduler::{admission::Priority, window::SubmissionWindow};

const JOBS: usize = 12;
const WAIT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy)]
struct Spec {
    image: bool,
    priority: Priority,
}

fn parse(list: &str) -> Result<Vec<Spec>> {
    let specs = list
        .split(',')
        .map(|label| {
            let (name, priority) = match label.strip_prefix("interactive:") {
                Some(name) => (name, Priority::Interactive),
                None => (label, Priority::Normal),
            };
            let image = match name {
                "blur" => true,
                "sha256d" => false,
                _ => return Err(format!("unknown test workload {label:?}")),
            };
            Ok(Spec { image, priority })
        })
        .collect::<Result<Vec<_>>>()?;
    // Reserve disjoint input numbers for this example, including repeated roles.
    if specs.len() > (1usize << 32) / (JOBS * NONCES) {
        return Err("test input space exhausted".into());
    }
    Ok(specs)
}

fn client(id: usize, spec: Spec, mut engine: Engine, window: &SubmissionWindow) -> Result<String> {
    let mut output = vec![0; 4 * engine.words];
    let mut waits = Vec::with_capacity(JOBS);
    let mut totals = Vec::with_capacity(JOBS);
    let mut digest = Sha256::new();
    for slot in 0..JOBS {
        let seed = id * JOBS + slot;
        let (input, expected) = if spec.image {
            let pixels = frame(seed);
            let reference = blur(&pixels, WIDTH);
            (pixels, reference)
        } else {
            let base = u32::try_from(seed * NONCES).map_err(|_| "range overflow")?;
            (base.to_le_bytes().to_vec(), hashes(base)?)
        };
        let arrival = Instant::now();
        let sample = window
            .run(spec.priority, WAIT, || engine.run(&input, &mut output))
            .map_err(|e| format!("client {id} admission: {e:?}"))??;
        if expected != output {
            return Err(format!("client {id} failed CPU comparison at {slot}"));
        }
        digest.update(&output);
        waits.push((sample.total.start - arrival).as_nanos() as u64);
        totals.push((sample.total.end - arrival).as_nanos() as u64);
    }
    use std::fmt::Write;
    let mut checksum = String::with_capacity(64);
    for v in digest.finalize() {
        write!(&mut checksum, "{v:02x}").unwrap();
    }
    let task = if spec.image { "blur" } else { "sha256d" };
    Ok(format!(
        "CLIENT id={id} task={task} priority={:?} verified={JOBS} wait_p95_ns={} elapsed_p95_ns={} sha256={checksum}",
        spec.priority,
        quantile(&waits, 95),
        quantile(&totals, 95)
    ))
}

fn mib(value: &str) -> Result<u64> {
    value
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(1 << 20))
        .filter(|n| *n > 0)
        .ok_or_else(|| "memory must be a positive number of MiB".into())
}

pub(super) fn run(device: &str, limit: &str, list: &str, options: &[String]) -> Result<()> {
    use gpu_compute_lab::vulkan::DeviceBudget;
    let (total, per_client) = match options {
        [] => (0, 0),
        [flag, global, local] if flag == "--memory-mib" => (mib(global)?, mib(local)?),
        _ => return Err("expected --memory-mib DEVICE CLIENT".into()),
    };
    let budget = if total == 0 {
        None
    } else if device == "--software" {
        Some(DeviceBudget::software(total)?)
    } else {
        Some(DeviceBudget::for_pci(device, total)?)
    };
    let specs = parse(list)?;
    let n = specs.len();
    let limit = limit.parse::<usize>().map_err(|_| "expected concurrency")?;
    let window = SubmissionWindow::new(limit, n, 2)?;
    // Prepare all contexts before measuring. No barrier between jobs.
    let engines = specs
        .iter()
        .map(|s| match &budget {
            Some(b) => Engine::with_arena(b.arena(per_client)?, s.image),
            None => Engine::new(device, s.image),
        })
        .collect::<Result<Vec<_>>>()?;
    let rows = thread::scope(|scope| -> Result<Vec<String>> {
        let mut workers = Vec::with_capacity(n);
        let mut starts = Vec::with_capacity(n);
        for (id, (engine, spec)) in engines.into_iter().zip(specs).enumerate() {
            let (tx, rx) = mpsc::sync_channel(1);
            starts.push(tx);
            let window = &window;
            workers.push(
                thread::Builder::new()
                    .spawn_scoped(scope, move || {
                        rx.recv_timeout(WAIT)
                            .map_err(|_| "client start cancelled")?;
                        client(id, spec, engine, window)
                    })
                    .map_err(|e| e.to_string())?,
            );
        }
        for tx in starts {
            tx.send(()).map_err(|_| "client closed")?;
        }
        workers
            .into_iter()
            .map(|w| w.join().map_err(|_| "client panicked")?)
            .collect()
    })?;
    if let Some(b) = budget
        && b.stats().reserved_bytes != 0
    {
        return Err("client left device reservations outstanding".into());
    }
    let st = window.stats();
    if st.admitted != (JOBS * n) as u64
        || st.active != 0
        || st.waiting != 0
        || st.timed_out != 0
        || st.peak > limit
        || st.peak == 0
    {
        return Err(format!("inconsistent window: {st:?}"));
    }
    for row in rows {
        println!("{row}");
    }
    println!(
        "PASS clients target={device} clients={n} limit={limit} peak={} completed={} pending=0 device_bytes={total} client_bytes={per_client} verified=all",
        st.peak, st.admitted
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn budgets_are_checked_before_opening_the_device() {
        assert_eq!(mib("8").unwrap(), 8388608);
        for bad in ["-1", "0", "18446744073709551615", "8.5"] {
            assert!(mib(bad).is_err());
        }
    }

    #[test]
    fn priority_is_independent_of_workload_and_single_kind_is_valid() {
        for name in ["blur", "sha256d"] {
            let v = parse(&format!("{name},interactive:{name}")).unwrap();
            assert_eq!(v.len(), 2);
            assert_eq!(v[0].image, v[1].image);
            assert_eq!(v[0].priority, Priority::Normal);
            assert_eq!(v[1].priority, Priority::Interactive);
            assert_eq!(parse(name).unwrap().len(), 1);
        }
        for label in [
            "",
            "blur,",
            "auto",
            ",sha256d",
            "interactive:interactive:blur",
        ] {
            assert!(parse(label).is_err());
        }
    }
}
