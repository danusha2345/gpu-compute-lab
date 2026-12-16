//! Bounded streaming over the same ticket API as explicit submissions.
use super::{MAX_DEPTH, Pipeline, Result, check_batch};
use crate::scheduler::JobEpoch;

impl Pipeline {
    /// Run an arbitrary nonempty stream in order, in groups of at most
    /// `batch` jobs per submission. Requires an empty pipeline. On error
    /// output may be partial. Call drain_discard after a timeout to recover.
    pub fn execute_stream(
        &mut self,
        jobs: &mut [Vec<u32>],
        steps: u32,
        batch: usize,
    ) -> Result<()> {
        self.stream(jobs, steps, batch, || true).map(|_| ())
    }

    /// Stop feeding work when the epoch is cancelled. Already submitted
    /// work is drained without publishing partial results. Cancellation is
    /// cooperative, so a racing submit may still reach the GPU. Use
    /// JobEpoch::publish_if_current again at the final external handoff.
    pub fn execute_current(
        &mut self,
        mut jobs: Vec<Vec<u32>>,
        steps: u32,
        batch: usize,
        epoch: &JobEpoch,
    ) -> Result<Option<Vec<Vec<u32>>>> {
        if !self.stream(&mut jobs, steps, batch, || epoch.is_current())? {
            return Ok(None);
        }
        Ok(epoch.publish_if_current(|| jobs))
    }

    pub(crate) fn stream(
        &mut self,
        jobs: &mut [Vec<u32>],
        steps: u32,
        batch: usize,
        mut current: impl FnMut() -> bool,
    ) -> Result<bool> {
        self.live()?;
        if self.outstanding() != 0 {
            return Err("finish existing Vulkan tickets before streaming".into());
        }
        let words = self.queue.as_ref().unwrap().words;
        check_batch(words, batch, steps)?;
        if batch > self.max_batch || jobs.is_empty() || jobs.iter().any(|job| job.len() != words) {
            return Err("invalid Vulkan stream shape".into());
        }
        let chunks = jobs.len().div_ceil(batch);
        let depth = self.depth().min(chunks);
        // No heap allocation and no search for the oldest ticket. Tail
        // chunks can be smaller than the configured batch.
        let mut pending = [None; MAX_DEPTH];
        for next in 0..chunks + depth {
            if !current() {
                self.drain_discard()?;
                return Ok(false);
            }
            let slot = &mut pending[next % depth];
            if let Some((ticket, start, stop)) = slot.take() {
                self.wait(ticket, &mut jobs[start..stop])?;
                if next < chunks && !current() {
                    self.drain_discard()?;
                    return Ok(false);
                }
            }
            if next < chunks {
                let from = next * batch;
                let end = (from + batch).min(jobs.len());
                let ticket = self
                    .submit(&jobs[from..end], steps)?
                    .ok_or("Vulkan stream unexpectedly full")?;
                *slot = Some((ticket, from, end));
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires a Vulkan CPU ICD"]
fn software_stream_cancel_tail_and_recover() -> Result<()> {
    use crate::{
        input, reference,
        vulkan::{Queue, device::Context},
    };
    let mut p = Queue::build(Context::software()?, 53)?.into_pipeline(4, 3)?;
    let inputs = |count: u32| (0..count).map(|i| input(53, i)).collect::<Vec<_>>();
    let live = JobEpoch::default();
    let stale = JobEpoch::default();
    stale.cancel();
    let before = p.submissions();
    assert_eq!(p.execute_current(inputs(21), 1, 3, &stale)?, None);
    for (count, batch) in [(0, 2), (4, 0), (3, 4)] {
        assert!(p.execute_current(inputs(count), 1, batch, &live).is_err());
    }
    let mut invalid = inputs(17);
    invalid[16].clear();
    assert!(p.execute_stream(&mut invalid, 3, 2).is_err());
    assert_eq!(before, p.submissions());
    let t = p.submit(&inputs(1), 2)?.unwrap();
    assert!(p.execute_current(inputs(2), 1, 2, &stale).is_err());
    p.wait(t, &mut inputs(1))?;
    for (stop, submitted) in [(3, 2), (6, 4), (10, 6)] {
        // Cancel during fill, immediately after the first wait, or while
        // draining. No sleep or assumption about physical completion order.
        let mut checks = 0;
        let before = p.submissions();
        assert!(!p.stream(&mut inputs(17), 2, 3, || {
            checks += 1;
            checks < stop
        })?);
        assert_eq!(p.submissions() - before, submitted);
        assert_eq!(p.outstanding(), 0);
    }
    for count in [1, 3, 4, 8, 12, 13, 17, 63] {
        let mut expected = inputs(count);
        for data in &mut expected {
            reference(data, 3);
        }
        let before = p.submissions();
        assert_eq!(
            p.execute_current(inputs(count), 3, 3, &live)?.unwrap(),
            expected
        );
        let mut data = inputs(count);
        p.execute_stream(&mut data, 3, 3)?;
        assert_eq!(data, expected);
        assert_eq!(p.submissions() - before, 2 * u64::from(count.div_ceil(3)));
        assert_eq!(p.outstanding(), 0);
    }
    Ok(())
}
