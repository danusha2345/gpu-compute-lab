use super::*;
use crate::{input, reference, scheduler::Job};

#[test]
fn independent_feedback_hysteresis_and_ceiling() {
    let budget = Duration::from_micros(100);
    let mut policy = Feedback::new(16, budget);
    let mut limit = 16;
    let slow = budget + Duration::from_nanos(1);
    policy.observe(&mut limit, 16, slow);
    policy.observe(&mut limit, 16, budget);
    policy.observe(&mut limit, 16, slow);
    assert_eq!(limit, 16);
    policy.observe(&mut limit, 16, slow);
    assert_eq!(limit, 8);
    for _ in 0..64 {
        policy.observe(&mut limit, 3, Duration::ZERO);
    }
    assert_eq!(limit, 8);
    for _ in 0..15 {
        policy.observe(&mut limit, 8, budget / 2);
    }
    assert_eq!(limit, 8);
    policy.observe(&mut limit, 8, budget / 2);
    assert_eq!(limit, 16);
    for _ in 0..80 {
        let count = limit;
        policy.observe(&mut limit, count, slow);
    }
    assert_eq!(limit, 1);
    for _ in 0..320 {
        let count = limit;
        policy.observe(&mut limit, count, Duration::ZERO);
    }
    assert_eq!(limit, 16);
}

#[test]
fn invalid_plans_fail_before_device_creation() {
    for (batch, depth) in [(0, 1), (usize::MAX, 5), (8, usize::MAX), (1, 9)] {
        assert!(check_plan(1, StreamPlan { batch, depth }).is_err());
    }
    for depth in 0..=8 {
        let plan = StreamPlan { batch: 8, depth };
        let max = (64 << 20) / 4 / plan.capacity();
        assert!(check_plan(max, plan).is_ok());
        assert!(check_plan(max + 1, plan).is_err());
    }
}

fn device(i: usize) -> Device {
    Device {
        node: "cpu-test".into(),
        pci: format!("0000:{:02x}:00.0", i + 1),
        backend: Backend::Vulkan,
    }
}

fn jobs(count: u32, steps: u32) -> Vec<Job> {
    (0..count)
        .map(|i| Job {
            data: input(257, i),
            steps,
        })
        .collect()
}

#[test]
fn coordinator_scales_only_over_budget_workers_and_skips_other_steps() -> Result<()> {
    struct Fake;
    impl crate::ComputeQueue for Fake {
        fn execute(&mut self, data: &mut [u32], steps: u32) -> Result<()> {
            reference(data, steps);
            Ok(())
        }
        fn supports_batch(&self) -> bool {
            true
        }
        fn execute_batch(&mut self, jobs: &mut [Vec<u32>], steps: u32) -> Result<()> {
            // Force an over-budget measured wave without depending on GPU timing.
            std::thread::sleep(Duration::from_millis(1));
            for data in jobs {
                self.execute(data, steps)?;
            }
            Ok(())
        }
    }
    let mut second = device(1);
    second.backend = Backend::OpenCl;
    let (mut pool, profiles) = Pool::measure_workers(
        vec![device(0), second],
        257,
        2,
        Duration::from_nanos(1),
        |i| {
            let report = (i == 0).then(|| StreamProfile {
                plan: StreamPlan { batch: 4, depth: 0 },
                trials: vec![],
                within_budget: true,
            });
            Ok((WorkerQueue::Direct(Box::new(Fake)), report))
        },
    )?;
    assert!(profiles[1].is_none());
    for wanted in [[4, 1], [2, 1], [2, 1], [1, 1]] {
        let n = pool.wave_limits().iter().sum::<usize>() as u32;
        let batch = pool.execute(jobs(n, 2))?;
        assert_eq!(batch.host_calls(), 2);
        assert_eq!(pool.wave_limits(), wanted);
        let unexpected = pool.execute(jobs(9, 3))?;
        assert_eq!(unexpected.host_calls(), 9);
        assert_eq!(pool.wave_limits(), wanted);
    }
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan CPU ICD"]
fn software_multi_stream_order_tail_and_reuse() -> Result<()> {
    let (mut pool, reports) = Pool::measure_workers(
        vec![device(0), device(1)],
        257,
        2,
        Duration::from_secs(5),
        |i| {
            let plan = [
                StreamPlan { batch: 3, depth: 3 },
                StreamPlan { batch: 2, depth: 0 },
            ][i];
            let q = WorkerQueue::from_plan(Queue::software(257)?, plan)?;
            Ok((
                q,
                Some(StreamProfile {
                    plan,
                    trials: vec![],
                    within_budget: true,
                }),
            ))
        },
    )?;
    assert_eq!(reports[0].as_ref().unwrap().plan.capacity(), 9);
    assert_eq!(reports[1].as_ref().unwrap().plan.capacity(), 2);
    assert_eq!(pool.wave_limits(), [9, 2]);
    assert_eq!(pool.wait_policies(), &[Some(WaitPolicy::Blocking), None]);
    assert!(
        pool.set_worker_wait_policy(1, WaitPolicy::Adaptive)
            .is_err()
    );
    assert!(
        pool.set_worker_wait_policy(2, WaitPolicy::Blocking)
            .is_err()
    );
    pool.set_worker_wait_policy(0, WaitPolicy::PollOnce)?;
    assert_eq!(pool.wait_policies(), &[Some(WaitPolicy::PollOnce), None]);
    assert!(pool.set_batch_limits(&[1, 1]).is_err());
    let expired = JobEpoch::default();
    expired.cancel();
    assert!(pool.execute_current(jobs(50, 2), &expired)?.is_none());
    for n in [11, 13, 2, 1, 72, 97] {
        if n == 2 {
            pool.set_worker_wait_policy(0, WaitPolicy::Adaptive)?;
        }
        let batch = pool
            .execute_current(jobs(n, 2), &JobEpoch::default())?
            .unwrap();
        if n == 11 {
            assert_eq!(batch.host_calls(), 2);
            assert_eq!(batch.jobs.iter().filter(|j| j.worker == 0).count(), 9);
        }
        for (i, job) in batch.jobs.iter().enumerate() {
            let mut expected = input(257, i as u32);
            reference(&mut expected, 2);
            assert_eq!(job.data, expected);
        }
    }
    let batch = pool.execute(jobs(20, 3))?;
    assert_eq!(batch.host_calls(), 20);
    assert_eq!(pool.wave_limits(), [9, 2]);
    Ok(())
}
