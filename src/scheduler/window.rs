//! Per-device admission for cooperating synchronous clients in one process.
//! Create a separate window for each selected device. It neither opens nor
//! selects a GPU, moves work, inspects payloads or changes OS priorities.
use super::admission::{Priority, ReadyQueue};
use std::{
    sync::{Arc, Condvar, Mutex, OnceLock},
    time::Duration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdmissionError {
    Full,
    TimedOut,
    Closed,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowStats {
    pub active: usize,
    pub peak: usize,
    pub waiting: usize,
    pub admitted: u64,
    pub timed_out: u64,
    pub closed: bool,
}

#[derive(Default)]
struct Waiter {
    ready: OnceLock<()>,
    wake: Condvar,
}

struct State {
    queue: ReadyQueue<Arc<Waiter>>,
    stats: WindowStats,
}

pub struct SubmissionWindow {
    limit: usize,
    state: Mutex<State>,
}

// Capacity is charged from admission until the call returns, including
// unwinding. No client code runs with the admission mutex held.
struct Active<'a>(&'a SubmissionWindow);

impl Drop for Active<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(next) = state.queue.pop() {
            state.stats.waiting -= 1;
            state.stats.admitted = state.stats.admitted.saturating_add(1);
            // Transfer the slot directly. A new caller cannot jump the queue.
            let _ = next.ready.set(());
            next.wake.notify_one();
        } else {
            state.stats.active -= 1;
        }
    }
}

impl SubmissionWindow {
    pub fn new(limit: usize, waiting: usize, burst: usize) -> Result<Self, &'static str> {
        if limit == 0 {
            return Err("expected positive concurrency");
        }
        Ok(Self {
            limit,
            state: Mutex::new(State {
                queue: ReadyQueue::new(waiting, burst)?,
                stats: WindowStats::default(),
            }),
        })
    }

    pub fn stats(&self) -> WindowStats {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).stats
    }

    /// Stop new admissions and wake all pending callers. Calls already
    /// admitted retain their slots until they finish. Idempotent.
    pub fn close(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.stats.closed = true;
        while let Some(w) = state.queue.pop() {
            w.wake.notify_one();
        }
        state.stats.waiting = 0;
    }

    /// The timeout bounds waiting for admission, not GPU execution. A grant
    /// wins a simultaneous timeout under the lock. Complete or drain any
    /// submitted work before returning from the closure. No preemption.
    pub fn run<T>(
        &self,
        priority: Priority,
        timeout: Duration,
        work: impl FnOnce() -> T,
    ) -> Result<T, AdmissionError> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.stats.closed {
            return Err(AdmissionError::Closed);
        }
        if state.stats.active < self.limit {
            state.stats.active += 1;
            state.stats.peak = state.stats.peak.max(state.stats.active);
            state.stats.admitted = state.stats.admitted.saturating_add(1);
        } else {
            if timeout.is_zero() {
                return Err(AdmissionError::Full);
            }
            let w = Arc::new(Waiter::default());
            state
                .queue
                .push(priority, w.clone())
                .map_err(|_| AdmissionError::Full)?;
            state.stats.waiting += 1;
            let (guard, _) = w
                .wake
                .wait_timeout_while(state, timeout, |s| {
                    !s.stats.closed && w.ready.get().is_none()
                })
                .unwrap_or_else(|e| e.into_inner());
            state = guard;
            if w.ready.get().is_none() {
                if state.stats.closed {
                    return Err(AdmissionError::Closed);
                }
                state.queue.retain(|v| !Arc::ptr_eq(&w, v));
                state.stats.waiting -= 1;
                state.stats.timed_out = state.stats.timed_out.saturating_add(1);
                return Err(AdmissionError::TimedOut);
            }
        }
        drop(state);
        let _active = Active(self);
        Ok(work())
    }
}

#[cfg(test)]
mod tests {
    use super::{AdmissionError::*, Priority::*, *};
    use std::{panic::catch_unwind, thread, time::Instant};

    fn wait_for(w: &SubmissionWindow, n: usize) {
        let until = Instant::now() + Duration::from_secs(5);
        while w.stats().waiting != n {
            assert!(Instant::now() < until, "missing waiter {n}");
            thread::yield_now();
        }
    }

    #[test]
    fn idle_is_work_conserving_and_windows_are_independent() {
        assert!(SubmissionWindow::new(0, 1, 1).is_err());
        let a = SubmissionWindow::new(2, 1, 1).unwrap();
        let b = SubmissionWindow::new(1, 1, 1).unwrap();
        a.run(Normal, Duration::ZERO, || {
            a.run(Normal, Duration::ZERO, || {
                assert_eq!(a.run(Interactive, Duration::ZERO, || ()), Err(Full));
                b.run(Normal, Duration::ZERO, || ()).unwrap();
            })
            .unwrap()
        })
        .unwrap();
        assert_eq!(a.stats().peak, 2);
        assert_eq!(b.stats().peak, 1);
        assert_eq!(a.stats().active, 0);
        assert_eq!(a.stats().admitted, 2);
    }

    #[test]
    fn priority_order_and_direct_handoff() {
        let q = SubmissionWindow::new(1, 4, 1).unwrap();
        let order = Mutex::new(Vec::new());
        thread::scope(|s| {
            q.run(Normal, Duration::ZERO, || {
                for (i, p) in [Normal, Normal, Interactive, Interactive]
                    .into_iter()
                    .enumerate()
                {
                    let q = &q;
                    let order = &order;
                    s.spawn(move || {
                        q.run(p, Duration::from_secs(15), || order.lock().unwrap().push(i))
                            .unwrap()
                    });
                    wait_for(q, i + 1);
                }
                assert_eq!(q.run(Normal, Duration::from_secs(1), || ()), Err(Full));
            })
            .unwrap();
        });
        assert_eq!(*order.lock().unwrap(), [2, 0, 3, 1]);
        assert_eq!(q.stats().admitted, 5);
        assert_eq!(q.stats().active, 0);
        assert_eq!(q.stats().peak, 1);
    }

    #[test]
    fn expiry_close_and_unwind_return_slots() {
        let q = SubmissionWindow::new(1, 2, 1).unwrap();
        assert!(catch_unwind(|| q.run(Normal, Duration::ZERO, || panic!("work failed"))).is_err());
        assert_eq!(q.stats().active, 0);
        thread::scope(|s| {
            q.run(Normal, Duration::ZERO, || {
                assert_eq!(
                    q.run(Normal, Duration::from_millis(1), || panic!("expired")),
                    Err(TimedOut)
                );
                let a = s.spawn(|| q.run(Normal, Duration::from_secs(10), || ()));
                let b = s.spawn(|| q.run(Interactive, Duration::from_secs(10), || ()));
                wait_for(&q, 2);
                q.close();
                q.close();
                assert_eq!(a.join().unwrap(), Err(Closed));
                assert_eq!(b.join().unwrap(), Err(Closed));
                assert_eq!(q.stats().active, 1);
            })
            .unwrap();
        });
        assert_eq!(q.run(Normal, Duration::ZERO, || ()), Err(Closed));
        assert_eq!(q.stats().active, 0);
        assert_eq!(q.stats().waiting, 0);
        assert_eq!(q.stats().timed_out, 1);
    }
}
