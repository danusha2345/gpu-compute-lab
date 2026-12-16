//! Coordinator-side ownership for independent, replayable ranges. Use one
//! ledger per job, with the same epoch as the worker queues. This is an
//! in-process handoff, not persistence or a retry of arbitrary device calls.
use super::{JobEpoch, Result};
use std::{collections::VecDeque, sync::Arc};

/// An opaque attempt. Clones can model duplicate or delayed completions.
#[derive(Clone, Debug)]
pub struct Claim {
    owner: Arc<()>,
    index: usize,
    worker: usize,
    attempt: u64,
}
impl Claim {
    pub fn index(&self) -> usize {
        self.index
    }
    pub fn worker(&self) -> usize {
        self.worker
    }
    pub fn attempt(&self) -> u64 {
        self.attempt
    }
}

#[derive(Clone, Copy)]
enum State {
    Ready,
    Busy { worker: usize, attempt: u64 },
    Published,
}

/// Every index describes one immutable input range supplied by the caller.
/// Queue order is independent of completion order. Only the coordinator
/// mutates this ledger; no lock is held during execution or verification.
pub struct Ranges {
    owner: Arc<()>,
    epoch: JobEpoch,
    states: Vec<State>,
    waiting: VecDeque<usize>,
    last: u64,
    published: usize,
}

impl Ranges {
    pub fn new(count: usize, epoch: JobEpoch) -> Result<Self> {
        if count == 0 {
            return Err("expected nonempty range set".into());
        }
        let mut states = Vec::new();
        states.try_reserve_exact(count).map_err(|e| e.to_string())?;
        states.resize(count, State::Ready);
        let mut waiting = VecDeque::new();
        waiting
            .try_reserve_exact(count)
            .map_err(|e| e.to_string())?;
        waiting.extend(0..count);
        Ok(Self {
            owner: Arc::new(()),
            epoch,
            states,
            waiting,
            last: 0,
            published: 0,
        })
    }
    pub fn claim(&mut self, worker: usize) -> Result<Option<Claim>> {
        if !self.epoch.is_current() || self.waiting.is_empty() {
            return Ok(None);
        }
        let attempt = self
            .last
            .checked_add(1)
            .ok_or("attempt counter exhausted")?;
        let index = self.waiting.pop_front().ok_or("empty queue")?;
        self.states[index] = State::Busy { worker, attempt };
        self.last = attempt;
        Ok(Some(Claim {
            owner: self.owner.clone(),
            index,
            worker,
            attempt,
        }))
    }

    /// Reassign only outstanding work of a removed worker. The caller must
    /// stop issuing work to that worker before reporting its loss.
    pub fn retire(&mut self, worker: usize) -> usize {
        if !self.epoch.is_current() {
            return 0;
        }
        let mut count = 0;
        for (i, state) in self.states.iter_mut().enumerate().rev() {
            if matches!(*state,State::Busy{worker:w,..} if w==worker) {
                *state = State::Ready;
                self.waiting.push_front(i);
                count += 1;
            }
        }
        count
    }

    /// A late response may race a new attempt on the same worker and index.
    /// The ledger's identity matters even when all numeric fields coincide.
    fn owns_attempt(&self, t: &Claim) -> bool {
        Arc::ptr_eq(&self.owner, &t.owner)
            && matches!(self.states[t.index], State::Busy { worker, attempt }
                if (worker, attempt) == (t.worker, t.attempt))
    }

    pub(super) fn current_attempt(&self, t: &Claim) -> bool {
        self.owns_attempt(t) && self.epoch.is_current()
    }

    /// Hand off an already verified result at most once. As with
    /// JobEpoch::publish_if_current, do not block or re-enter the epoch.
    /// A false return indicates a foreign, cancelled or superseded attempt.
    pub fn publish_verified(&mut self, t: &Claim, send: impl FnOnce()) -> bool {
        if !self.owns_attempt(t) {
            return false;
        }
        self.epoch
            .publish_if_current(|| {
                self.states[t.index] = State::Published;
                self.published += 1;
                send()
            })
            .is_some()
    }
    pub fn published(&self) -> usize {
        self.published
    }
    pub fn complete(&self) -> bool {
        self.published == self.states.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_missing_attempts_are_reissued() {
        let mut r = Ranges::new(4, JobEpoch::default()).unwrap();
        let mut out = Vec::new();
        let t: Vec<_> = (0..4).map(|i| r.claim(i % 2).unwrap().unwrap()).collect();
        assert!(r.publish_verified(&t[3], || out.push(3)));
        assert_eq!(r.retire(1), 1);
        assert_eq!(r.retire(1), 0);
        let retry = r.claim(0).unwrap().unwrap();
        assert_eq!(retry.index(), 1);
        assert!(retry.attempt() > t[3].attempt());
        assert!(!r.publish_verified(&t[1], || panic!()));
        for item in [&t[2], &retry, &t[0]] {
            assert!(r.publish_verified(item, || out.push(item.index())));
            assert!(!r.publish_verified(item, || panic!()));
        }
        assert_eq!(out, [3, 2, 1, 0]);
        assert!(r.complete() && r.claim(0).unwrap().is_none());
    }
    #[test]
    fn foreign_cancelled_or_wrapped_attempts_cannot_publish() {
        let epoch = JobEpoch::default();
        let mut a = Ranges::new(2, epoch.clone()).unwrap();
        let mut b = Ranges::new(1, epoch.clone()).unwrap();
        let first = a.claim(1).unwrap().unwrap();
        let _ = b.claim(1).unwrap().unwrap();
        assert!(!b.publish_verified(&first, || panic!()));
        a.last = u64::MAX;
        assert!(a.claim(1).is_err());
        epoch.cancel();
        assert!(!a.publish_verified(&first, || panic!()));
        assert_eq!(a.retire(1), 0);
        assert!(a.claim(1).unwrap().is_none());
        assert_eq!(a.published(), 0);
        assert!(Ranges::new(0, epoch).is_err());
    }
    #[test]
    fn slower_worker_late_after_same_worker_reassignment() {
        let mut r = Ranges::new(1, JobEpoch::default()).unwrap();
        let old = r.claim(0).unwrap().unwrap();
        assert_eq!(r.retire(0), 1);
        let current = r.claim(0).unwrap().unwrap();
        assert!(!r.publish_verified(&old, || panic!()));
        assert!(r.publish_verified(&current, || {}));
        assert!(!r.publish_verified(&old, || panic!()));
    }
}
