//! Private storage and synchronization for one in-flight submission.
//! The owning queue outlives all flights and serializes access to VkQueue.
use super::{
    Buffer, Commands, Context, Device, Geometry, Recording, Result, descriptor_sets, err, vk,
};
use crate::vulkan::check_batch;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Pending,
    Ready(usize),
}

struct Resources {
    dev: Device,
    queue: vk::Queue,
    pool: vk::CommandPool,
    descriptors: vk::DescriptorPool,
    sets: [vk::DescriptorSet; 2],
    record: Recording,
    fence: vk::Fence,
    data: [Buffer; 2],
    staging: Vec<Buffer>,
}

impl Drop for Resources {
    fn drop(&mut self) {
        // SAFETY: never reached while pending. The parent keeps its device,
        // pipelines, layout and table alive. Partial construction permits
        // null handles. Buffers are dropped after all referencing commands.
        unsafe {
            self.dev.destroy_command_pool(self.pool, None);
            self.dev.destroy_descriptor_pool(self.descriptors, None);
            self.dev.destroy_fence(self.fence, None);
        }
    }
}

pub(crate) struct Flight {
    resources: Option<Box<Resources>>,
    phase: Phase,
}

impl Flight {
    pub fn new(
        ctx: &Context,
        commands: &Commands,
        table: &Buffer,
        words: usize,
        max_batch: usize,
    ) -> Result<Self> {
        check_batch(words, max_batch, 1)?;
        if ctx.device.handle() != commands.dev.handle() || table.bytes != 1024 {
            return Err("invalid Vulkan flight device or table".into());
        }
        let d = &ctx.device;
        let mut r = Box::new(Resources {
            dev: d.clone(),
            queue: ctx.queue,
            pool: vk::CommandPool::null(),
            descriptors: vk::DescriptorPool::null(),
            sets: [vk::DescriptorSet::null(); 2],
            record: Recording::empty(vk::CommandBuffer::null()),
            fence: vk::Fence::null(),
            data: [Buffer::storage(ctx, words)?, Buffer::storage(ctx, words)?],
            staging: (0..max_batch)
                .map(|_| Buffer::staging(ctx, words))
                .collect::<Result<_>>()?,
        });
        r.sets = descriptor_sets(d, commands.layout, &r.data, table, &mut r.descriptors)?;
        // SAFETY: the pool belongs to the compute queue family. Each raw
        // handle is installed in its owner before the next fallible call.
        unsafe {
            r.pool = d
                .create_command_pool(
                    &vk::CommandPoolCreateInfo::default()
                        .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                        .queue_family_index(ctx.family),
                    None,
                )
                .map_err(err)?;
            r.record.cmd = d
                .allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(r.pool)
                        .level(vk::CommandBufferLevel::PRIMARY)
                        .command_buffer_count(1),
                )
                .map_err(err)?
                .pop()
                .ok_or("missing Vulkan flight command buffer")?;
            r.fence = d
                .create_fence(&vk::FenceCreateInfo::default(), None)
                .map_err(err)?;
        }
        Ok(Self {
            resources: Some(r),
            phase: Phase::Idle,
        })
    }

    pub fn pending(&self) -> bool {
        self.phase == Phase::Pending
    }

    pub fn submit(
        &mut self,
        commands: &mut Commands,
        queue: vk::Queue,
        index: usize,
        jobs: &[Vec<u32>],
        steps: u32,
    ) -> Result<()> {
        if self.phase != Phase::Idle {
            return Err("Vulkan flight is pending or has unread results".into());
        }
        let r = self.resources.as_mut().unwrap();
        let words = (r.data[0].bytes / 4) as usize;
        check_batch(words, jobs.len(), steps)?;
        if queue != r.queue
            || commands.dev.handle() != r.dev.handle()
            || jobs.len() > r.staging.len()
            || jobs.iter().any(|j| j.len() != words)
        {
            return Err("Vulkan flight queue or input shape mismatch".into());
        }
        let slot = commands
            .slots
            .get(index)
            .ok_or("invalid Vulkan flight group index")?;
        let key = Geometry {
            group: slot.group,
            steps,
            count: jobs.len(),
        };
        for (stage, job) in r.staging.iter_mut().zip(jobs) {
            stage.write(job)?;
        }
        let cmd = r.record.cmd;
        if r.record.key != Some(key) {
            // A failed implicit reset or recording leaves no replayable key.
            r.record.key = None;
            commands.record(cmd, slot.pipeline, key, &r.data, &r.sets, |i| {
                let stage = &r.staging[i];
                (stage, stage)
            })?;
            r.record.key = Some(key);
            commands.recordings += 1;
        }
        let list = [cmd];
        let info = vk::SubmitInfo::default().command_buffers(&list);
        // SAFETY: Idle means any earlier use was confirmed by this fence.
        // The shared queue is exclusively held. A submit error can still
        // leave resources in use, so mark Pending before entering the driver.
        unsafe {
            r.dev.reset_fences(&[r.fence]).map_err(err)?;
            self.phase = Phase::Pending;
            r.dev.queue_submit(queue, &[info], r.fence).map_err(err)?;
        }
        commands.submissions += 1;
        Ok(())
    }

    pub fn poll(&mut self) -> Result<bool> {
        self.check(None)
    }

    pub fn wait(&mut self, timeout_ns: u64) -> Result<bool> {
        self.check(Some(timeout_ns))
    }

    fn check(&mut self, timeout_ns: Option<u64>) -> Result<bool> {
        match self.phase {
            Phase::Ready(_) => return Ok(true),
            Phase::Idle => return Err("no submission on this Vulkan flight".into()),
            Phase::Pending => {}
        }
        let r = self.resources.as_ref().unwrap();
        // SAFETY: the private fence stays associated with exactly one
        // submission until a positive status. Timeouts never release it.
        let complete = unsafe {
            match timeout_ns {
                None => r.dev.get_fence_status(r.fence).map_err(err)?,
                Some(ns) => match r.dev.wait_for_fences(&[r.fence], true, ns) {
                    Ok(()) => true,
                    Err(vk::Result::TIMEOUT) => false,
                    Err(e) => return Err(err(e)),
                },
            }
        };
        if complete {
            self.phase = Phase::Ready(r.record.key.unwrap().count);
        }
        Ok(complete)
    }

    pub fn read(&mut self, out: &mut [Vec<u32>]) -> Result<()> {
        let Phase::Ready(count) = self.phase else {
            return Err("Vulkan flight has no confirmed result".into());
        };
        let r = self.resources.as_mut().unwrap();
        let words = (r.data[0].bytes / 4) as usize;
        if out.len() != count || out.iter().any(|job| job.len() != words) {
            return Err("Vulkan flight output shape mismatch".into());
        }
        for (stage, job) in r.staging.iter_mut().zip(out) {
            stage.read(job)?;
        }
        self.phase = Phase::Idle;
        Ok(())
    }

    pub fn discard(&mut self) -> Result<()> {
        if !matches!(self.phase, Phase::Ready(_)) {
            return Err("cannot discard an unconfirmed or idle Vulkan flight".into());
        }
        self.phase = Phase::Idle;
        Ok(())
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        // The parent must retain the shared engine too. Never release
        // private buffers on an unexpected unwind with an unresolved fence.
        if self.pending() {
            std::mem::forget(self.resources.take());
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires the CPU Vulkan ICD"]
fn software_flight_fence_and_replay() {
    use crate::vulkan::Queue;
    const N: usize = 257;
    let mut q = Queue::build(Context::software().unwrap(), N).unwrap();
    let e = q.engine.as_mut().unwrap();
    let mut f = Flight::new(&e.ctx, &e.commands, &e.buffers.table, N, 2).unwrap();
    let queue = e.ctx.queue;
    let index = q.index;
    let c = &mut e.commands;
    let mut jobs = vec![crate::input(N, 31), crate::input(N, 47)];
    let mut expected = jobs.clone();
    assert!(f.poll().is_err());
    assert!(f.discard().is_err());
    assert!(f.submit(c, queue, index, &jobs, 0).is_err());
    assert!(f.submit(c, queue, index, &[vec![0; N - 1]], 3).is_err());
    assert_eq!(c.submissions, 1);
    // This low-level test owns the queue directly. Retain its engine on
    // any unexpected unwind before the final confirmed completion.
    c.pending = true;
    for _ in 0..2 {
        f.submit(c, queue, index, &jobs, 3).unwrap();
        assert!(f.pending());
        assert!(f.read(&mut jobs).is_err());
        assert!(f.discard().is_err());
        assert!(f.submit(c, queue, index, &jobs, 3).is_err());
        if !f.wait(0).unwrap() {
            assert!(f.pending());
            assert!(f.wait(super::WAIT_NS).unwrap());
        }
        assert!(!f.pending());
        assert!(f.poll().unwrap());
        assert!(f.submit(c, queue, index, &jobs, 3).is_err());
        assert!(f.read(&mut jobs[..1]).is_err());
        f.read(&mut jobs).unwrap();
        for data in &mut expected {
            crate::reference(data, 3);
        }
        assert_eq!(jobs, expected);
        assert_eq!(c.recordings, 1);
    }
    f.submit(c, queue, index, &jobs[..1], 2).unwrap();
    if !f.poll().unwrap() {
        assert!(f.wait(super::WAIT_NS).unwrap());
    }
    f.discard().unwrap();
    assert!(f.read(&mut jobs[..1]).is_err());
    assert_eq!(c.recordings, 2);
    assert_eq!(c.submissions, 4);
    c.pending = false;
}
