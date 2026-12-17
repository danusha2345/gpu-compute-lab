//! A single-owner GCL6 compute stream. Each open owns its fd, program,
//! buffers and completion timeline. No implicit retries or adapter selection.
use crate::native_queue::{Buffer, Program, Queue};
use std::{
    io::{self, ErrorKind},
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

/// A capability scoped to one open and one reset epoch.
#[derive(Clone, Debug)]
pub struct Fence {
    epoch: Arc<()>,
    job: u64,
}

impl Fence {
    pub fn job(&self) -> u64 {
        self.job
    }
}

#[derive(Default)]
struct Timeline {
    epoch: Arc<()>,
    latest: u64,
}

impl Timeline {
    fn issue(&mut self, job: u64) -> Fence {
        self.latest = job;
        Fence {
            epoch: self.epoch.clone(),
            job,
        }
    }

    fn validate(&self, fence: &Fence) -> io::Result<()> {
        if !Arc::ptr_eq(&self.epoch, &fence.epoch) || fence.job == 0 || fence.job > self.latest {
            return Err(io::Error::from_raw_os_error(116)); // ESTALE on Linux x86_64
        }
        Ok(())
    }

    fn validate_tail(&self, fence: &Fence) -> io::Result<()> {
        self.validate(fence)?;
        if fence.job != self.latest {
            return Err(ErrorKind::InvalidInput.into());
        }
        Ok(())
    }
}

/// Programs and buffers survive cancellation. Dropping closes this fd alone.
pub struct Persistent {
    queue: Queue,
    program: Program,
    buffers: [Buffer; 2],
    words: u64,
    timeline: Timeline,
    reverse: bool,
    ready: bool,
}

impl Persistent {
    /// Use a fixed word count and alternate the source and destination on
    /// each successful dispatch. The first dispatch reads buffer A.
    pub fn open(path: impl AsRef<Path>, code: &[u8], words: u64) -> io::Result<Self> {
        if !(1..=1 << 20).contains(&words) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let bytes = 4 * words;
        let mut queue = Queue::open(path, 2 * bytes.next_multiple_of(4096))?;
        let program = queue.load(code)?;
        let buffers = [queue.alloc(bytes)?, queue.alloc(bytes)?];
        Ok(Self {
            queue,
            program,
            buffers,
            words,
            timeline: Timeline::default(),
            reverse: false,
            ready: false,
        })
    }

    /// Begin a fresh chain. Requires idle buffers and exact little-endian data.
    /// Invalidate old results even when a multi-page upload fails partway.
    pub fn upload(&mut self, input: &[u8]) -> io::Result<()> {
        if input.len() as u64 != self.words * 4 {
            return Err(ErrorKind::InvalidInput.into());
        }
        if self.queue.status()?.pending != 0 {
            return Err(ErrorKind::WouldBlock.into());
        }
        self.timeline = Timeline::default();
        self.reverse = false;
        self.ready = false;
        self.queue.write(self.buffers[0], 0, input)?;
        self.ready = true;
        Ok(())
    }

    /// Enqueue one dispatch. Call run after submitting a group. If submission
    /// fails, earlier accepted fences still belong to the caller.
    pub fn submit(&mut self) -> io::Result<Fence> {
        if !self.ready {
            return Err(ErrorKind::InvalidInput.into());
        }
        let src = usize::from(self.reverse);
        let job = self.queue.dispatch(
            self.program,
            self.buffers[src],
            0,
            self.buffers[1 - src],
            0,
            self.words,
        )?;
        self.reverse = !self.reverse;
        Ok(self.timeline.issue(job))
    }

    pub fn run(&mut self) -> io::Result<()> {
        self.queue.run()
    }

    pub fn complete(&mut self, fence: &Fence) -> io::Result<bool> {
        self.timeline.validate(fence)?;
        Ok(self.queue.status()?.completed >= fence.job)
    }

    /// Poll readiness is a hint. Only a fresh status receipt proves completion.
    /// A caller-side timeout does not cancel a dispatch.
    pub fn wait(&mut self, fence: &Fence, timeout: Duration) -> io::Result<()> {
        self.timeline.validate(fence)?;
        let start = Instant::now();
        wait_until(
            timeout,
            || start.elapsed(),
            |remaining| {
                if let Some(left) = remaining {
                    self.queue.wait(fence.job, left)?;
                }
                self.complete(fence)
            },
        )
    }

    /// Only the completed tail is readable. Later work can overwrite any
    /// previous result, including after an even number of buffer swaps.
    pub fn read(&mut self, fence: &Fence, out: &mut [u8]) -> io::Result<()> {
        self.timeline.validate_tail(fence)?;
        if out.len() as u64 != self.words * 4 {
            return Err(ErrorKind::InvalidInput.into());
        }
        if !self.complete(fence)? {
            return Err(ErrorKind::WouldBlock.into());
        }
        self.queue
            .read(self.buffers[usize::from(self.reverse)], 0, out)
    }

    /// Reset only if the caller still owns the latest submission. The receipt
    /// counts the pending suffix at reset time. Upload fresh data before reuse.
    pub fn cancel(&mut self, tail: &Fence) -> io::Result<u64> {
        self.timeline.validate_tail(tail)?;
        let canceled = self.queue.reset()?;
        self.timeline = Timeline::default();
        self.ready = false;
        Ok(canceled)
    }
}

fn wait_until(
    timeout: Duration,
    mut elapsed: impl FnMut() -> Duration,
    mut check: impl FnMut(Option<Duration>) -> io::Result<bool>,
) -> io::Result<()> {
    let mut remaining = None;
    while !check(remaining)? {
        let left = timeout.saturating_sub(elapsed());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        remaining = Some(left);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_job_number_is_private_to_one_open() {
        let mut a = Timeline::default();
        let mut b = Timeline::default();
        let left = a.issue(1);
        let right = b.issue(1);
        assert_eq!(a.validate(&right).unwrap_err().raw_os_error(), Some(116));
        assert_eq!(
            b.validate_tail(&left).unwrap_err().raw_os_error(),
            Some(116)
        );
        assert!(a.validate_tail(&left).is_ok() && b.validate_tail(&right).is_ok());
    }
    #[test]
    fn stale_after_reset_or_reupload_even_with_reused_id() {
        let old = Timeline::default().issue(7);
        let mut next = Timeline::default();
        let new = next.issue(7);
        assert!(next.validate(&old).is_err());
        assert!(next.validate_tail(&new).is_ok());
    }
    #[test]
    fn old_fence_cannot_cancel_or_read_a_new_tail() {
        let mut a = Timeline::default();
        let first = a.issue(1);
        for id in 2..=4097 {
            let tail = a.issue(id);
            assert!(a.validate_tail(&tail).is_ok());
            assert!(a.validate_tail(&first).is_err());
            assert!(a.validate(&first).is_ok());
        }
    }
    #[test]
    fn stale_readiness_cannot_finish_a_job_or_refresh_deadline() {
        let mut clock = (1..=4).map(Duration::from_millis);
        let mut waits = Vec::new();
        let error = wait_until(
            Duration::from_millis(4),
            || clock.next().unwrap(),
            |t| {
                waits.push(t.map(|x| x.as_millis()));
                Ok(false)
            },
        )
        .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::TimedOut);
        assert_eq!(waits, [None, Some(3), Some(2), Some(1)]);
    }
    #[test]
    fn completion_before_arm_or_after_spurious_wakeup() {
        wait_until(
            Duration::ZERO,
            || panic!(),
            |t| {
                assert!(t.is_none());
                Ok(true)
            },
        )
        .unwrap();
        let mut count = 0;
        wait_until(
            Duration::from_secs(1),
            || Duration::ZERO,
            |_| {
                count += 1;
                Ok(count == 3)
            },
        )
        .unwrap();
        assert_eq!(count, 3);
    }
    #[test]
    fn worker_error_is_not_retried() {
        let mut calls = 0;
        let error = wait_until(
            Duration::from_secs(1),
            || Duration::ZERO,
            |_| {
                calls += 1;
                if calls == 1 {
                    Ok(false)
                } else {
                    Err(io::Error::from_raw_os_error(110))
                }
            },
        )
        .unwrap_err();
        assert_eq!(error.raw_os_error(), Some(110));
        assert_eq!(calls, 2);
    }
}
