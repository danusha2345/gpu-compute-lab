use super::*;
use std::{cell::Cell, rc::Rc, sync::atomic::AtomicUsize};

fn list(n: usize) -> Vec<Device> {
    (0..n)
        .map(|i| Device {
            node: "local".into(),
            pci: format!("0000:{:02x}:00.0", i + 1),
            backend: if i % 2 == 0 {
                Backend::OpenCl
            } else {
                Backend::Cuda
            },
        })
        .collect()
}
fn jobs(n: usize) -> Vec<Job> {
    (0..n)
        .map(|i| Job {
            data: vec![i as u32; 2],
            steps: 2,
        })
        .collect()
}

// An Rc makes this queue !Send like the actual CUDA/OpenCL queues.
struct Queue<F: FnMut(u32) -> Result<()>> {
    apply: F,
    runs: Rc<Cell<u32>>,
    owner: thread::ThreadId,
}
impl<F: FnMut(u32) -> Result<()>> ComputeQueue for Queue<F> {
    fn execute(&mut self, data: &mut [u32], steps: u32) -> Result<()> {
        assert_eq!(thread::current().id(), self.owner);
        self.runs.set(self.runs.get() + 1);
        (self.apply)(data[0])?;
        crate::reference(data, steps);
        Ok(())
    }
}
impl<F: FnMut(u32) -> Result<()>> Drop for Queue<F> {
    fn drop(&mut self) {
        assert_eq!(thread::current().id(), self.owner);
    }
}
fn queue(f: impl FnMut(u32) -> Result<()> + 'static) -> Box<dyn ComputeQueue> {
    Box::new(Queue {
        apply: f,
        runs: Rc::new(Cell::new(0)),
        owner: thread::current().id(),
    })
}

#[test]
fn address_is_unique_per_node() {
    let mut devices = list(2);
    devices[1].node = "LOCAL".into();
    devices[1].pci = "00000000:01:00.0".into();
    assert!(Pool::build(devices.clone(), 2, |_| panic!("duplicate device opened")).is_err());
    devices[1].node = "other".into();
    let mut pool = Pool::build(devices, 2, |_| Ok(queue(|_| Ok(())))).unwrap();
    let result = pool.execute(jobs(2)).unwrap();
    assert_eq!(result.jobs[0].worker, 0);
    assert_eq!(result.jobs[1].worker, 1);
}

#[test]
fn duplicate_bdf_fails_before_driver_enumeration() {
    let specs = [
        "opencl@00000000:AB:00.0".to_string(),
        "cuda@0000:ab:00.0".to_string(),
    ];
    assert!(select(&specs).unwrap_err().contains("duplicate"));
    assert!(select(&[]).is_err());
    assert!(select(&["foo@0000:01:00.0".into()]).is_err());
    assert!(select(&["0000:01:20.0".into()]).is_err());
}

#[test]
fn dynamic_refill_preserves_order_across_slow_and_fast_workers() {
    // Worker zero must stay busy until worker one has actually received
    // its third job. A round-robin or serial scheduler would time out.
    use std::sync::Mutex;
    let (tx, rx) = mpsc::channel();
    let slow = Mutex::new(Some(rx));
    let mut pool = Pool::build(list(2), 2, move |i| {
        let token = slow.lock().unwrap().take_if(|_| i == 0);
        let ping = tx.clone();
        Ok(queue(move |id| {
            if let Some(rx) = &token {
                if id == 0 {
                    rx.recv_timeout(Duration::from_secs(5))
                        .map_err(|e| e.to_string())?;
                }
            } else if id == 3 {
                ping.send(()).unwrap();
            }
            Ok(())
        }))
    })
    .unwrap();
    let b = pool.execute(jobs(12)).unwrap();
    assert_eq!(b.jobs[0].worker, 0);
    for job in &b.jobs[1..=3] {
        assert_eq!(job.worker, 1);
    }
    for (i, j) in b.jobs.iter().enumerate() {
        let mut want = [i as u32; 2];
        crate::reference(&mut want, 2);
        assert_eq!(j.data, want);
    }
}

#[test]
fn short_batches_rotate_and_bad_inputs_never_launch() {
    let calls = Arc::new(AtomicUsize::new(0));
    let runs = calls.clone();
    let opened = Arc::new(AtomicUsize::new(0));
    let ctx = opened.clone();
    let mut p = Pool::build(list(3), 2, move |_| {
        ctx.fetch_add(1, Ordering::Relaxed);
        let count = runs.clone();
        Ok(queue(move |_| {
            count.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }))
    })
    .unwrap();
    assert!(p.execute(Vec::new()).is_err());
    for bad in [0, 4097] {
        let mut invalid = jobs(4);
        invalid[3].steps = bad;
        assert!(p.execute(invalid).is_err());
    }
    let mut wrong = jobs(2);
    wrong[1].data.pop();
    assert!(p.execute(wrong).is_err());
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    for k in 0..10 {
        assert_eq!(p.execute(jobs(1)).unwrap().jobs[0].worker, k % 3);
    }
    assert_eq!(calls.load(Ordering::Relaxed), 10);
    assert_eq!(opened.load(Ordering::Relaxed), 3);
}

#[test]
fn cancel_before_dispatch_and_before_publication() {
    let calls = Arc::new(AtomicUsize::new(0));
    let runs = calls.clone();
    let mut pool = Pool::build(list(1), 2, move |_| {
        let runs = runs.clone();
        Ok(queue(move |_| {
            runs.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }))
    })
    .unwrap();
    let old = JobEpoch::default();
    old.clone().cancel();
    assert!(pool.execute_current(jobs(3), &old).unwrap().is_none());
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let current = JobEpoch::default();
    let batch = pool.execute_current(jobs(1), &current).unwrap().unwrap();
    assert_eq!(current.publish_if_current(|| batch.jobs.len()), Some(1));
    current.cancel();
    assert!(
        current
            .publish_if_current(|| panic!("stale publication"))
            .is_none()
    );
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn cancel_drains_two_live_calls_then_reuses_both_queues() {
    // The first two jobs must both have started before cancellation.
    let entered = Arc::new(std::sync::Barrier::new(2));
    let calls = Arc::new(AtomicUsize::new(0));
    let epoch = JobEpoch::default();
    let (old, total) = (epoch.clone(), calls.clone());
    let mut pool = Pool::build(list(2), 2, move |_| {
        let (barrier, old, total) = (entered.clone(), old.clone(), total.clone());
        Ok(queue(move |_| {
            if total.fetch_add(1, Ordering::Relaxed) < 2 {
                barrier.wait();
                old.cancel();
            }
            Ok(())
        }))
    })
    .unwrap();
    assert!(pool.execute_current(jobs(16), &epoch).unwrap().is_none());
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    let new = JobEpoch::default();
    let batch = pool.execute_current(jobs(2), &new).unwrap().unwrap();
    assert_eq!(batch.jobs.len(), 2);
    assert_ne!(batch.jobs[0].worker, batch.jobs[1].worker);
    assert_eq!(calls.load(Ordering::Relaxed), 4);
}

#[test]
fn cancellation_never_hides_a_queue_error() {
    let epoch = JobEpoch::default();
    let old = epoch.clone();
    let mut pool = Pool::build(list(1), 2, move |_| {
        let old = old.clone();
        Ok(queue(move |_| {
            old.cancel();
            Err("device lost".into())
        }))
    })
    .unwrap();
    assert!(
        pool.execute_current(jobs(5), &epoch)
            .unwrap_err()
            .contains("device lost")
    );
    assert!(pool.execute(jobs(1)).unwrap_err().contains("closed"));
}

#[test]
fn failure_and_worker_panic_poison_the_pool_without_replay() {
    for panic in [false, true] {
        let calls = Arc::new(AtomicUsize::new(0));
        let tally = calls.clone();
        let mut p = Pool::build(list(1), 2, move |_| {
            let invocations = tally.clone();
            Ok(queue(move |_| {
                invocations.fetch_add(1, Ordering::Relaxed);
                assert!(!panic, "injected worker failure");
                Err("unknown completion".into())
            }))
        })
        .unwrap();
        let e = p.execute(jobs(5)).unwrap_err();
        assert!(e.contains("0000:01:00.0"));
        assert!(p.execute(jobs(1)).unwrap_err().contains("closed"));
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(p.threads.is_empty());
    }
}

#[test]
fn initialization_failure_joins_other_workers() {
    let guard = Arc::new(());
    let worker = guard.clone();
    let result = Pool::build(list(2), 2, move |i| {
        if i == 1 {
            return Err("init fault".into());
        }
        let keep = worker.clone();
        Ok(queue(move |_| {
            let _ = &keep;
            Ok(())
        }))
    });
    assert!(matches!(result,Err(e) if e.contains("init fault")));
    assert_eq!(Arc::strong_count(&guard), 1);
}

#[test]
fn builtin_diagnostic_matches_on_two_queues_and_rejects_bad_readback() {
    let pool = Pool::build(list(2), diagnostic::WORDS, |_| Ok(queue(|_| Ok(())))).unwrap();
    let report = diagnostic::verify(pool).unwrap();
    assert_eq!(report.checksum, 0xd6c2_3da6_c2cb_a774);
    assert_eq!(report.workers.iter().map(|w| w.jobs).sum::<usize>(), 16);
    assert!(report.workers.iter().all(|w| w.jobs >= 2));

    struct Corrupt;
    impl ComputeQueue for Corrupt {
        fn execute(&mut self, data: &mut [u32], steps: u32) -> Result<()> {
            crate::reference(data, steps);
            *data.last_mut().unwrap() ^= 1;
            Ok(())
        }
    }
    let bad = Pool::build(list(1), diagnostic::WORDS, |_| Ok(Box::new(Corrupt))).unwrap();
    let err = diagnostic::verify(bad).err().unwrap();
    assert!(err.contains("batch 0 job 0 GPU 0: word 65536"), "{err}");
}

#[test]
fn host_overlap_excludes_touching_intervals() {
    let epoch = Instant::now();
    let record = |a, b| Completion {
        data: vec![],
        worker: 0,
        started: epoch + Duration::from_millis(a),
        finished: epoch + Duration::from_millis(b),
    };
    let mut batch = Batch {
        jobs: vec![record(0, 2), record(2, 5), record(3, 3)],
        elapsed: Duration::from_millis(5),
    };
    assert_eq!(batch.peak_host_calls(), 1);
    batch.jobs.push(record(1, 4));
    assert_eq!(batch.peak_host_calls(), 2);
}
