//! One cached command per specialization for a single job, one per batch
//! length for multiple jobs, and a separate command for table and copy work.
mod flight;
mod timestamps;
use super::{Buffer, Buffers, Result, device::Context};
use crate::transfer;
use ash::{Device, vk};
pub(super) use flight::Flight;
pub use timestamps::GpuTiming;
use timestamps::Queries;
use vk::{AccessFlags as Access, PipelineStageFlags as Stage};

const COMPUTE: vk::ShaderStageFlags = vk::ShaderStageFlags::COMPUTE;
const STORAGE: vk::DescriptorType = vk::DescriptorType::STORAGE_BUFFER;
const WAIT_NS: u64 = 5_000_000_000;

fn err(e: vk::Result) -> String {
    format!("Vulkan commands: {e}")
}

// Both synchronous commands and individual flights have private ping-pong
// buffers. Their sets reference the very same resident read-only table.
fn descriptor_sets(
    d: &Device,
    layout: vk::DescriptorSetLayout,
    data: &[Buffer; 2],
    table: &Buffer,
    pool: &mut vk::DescriptorPool,
) -> Result<[vk::DescriptorSet; 2]> {
    let sizes = [vk::DescriptorPoolSize::default()
        .ty(STORAGE)
        .descriptor_count(6)];
    // SAFETY: all objects belong to d. Store the pool with its RAII owner
    // before allocating sets so a partial failure cannot leak descriptors.
    unsafe {
        *pool = d
            .create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(2)
                    .pool_sizes(&sizes),
                None,
            )
            .map_err(err)?;
        let sets: [vk::DescriptorSet; 2] = d
            .allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(*pool)
                    .set_layouts(&[layout; 2]),
            )
            .map_err(err)?
            .try_into()
            .map_err(|_| "expected two Vulkan descriptor sets")?;
        for (side, &set) in sets.iter().enumerate() {
            let info = [&data[side], &data[1 - side], table].map(|buf| {
                vk::DescriptorBufferInfo::default()
                    .buffer(buf.handle)
                    .range(buf.bytes)
            });
            let writes = [0, 1, 2].map(|i| {
                vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .dst_binding(i)
                    .descriptor_type(STORAGE)
                    .buffer_info(std::slice::from_ref(&info[i as usize]))
            });
            d.update_descriptor_sets(&writes, &[]);
        }
        Ok(sets)
    }
}

struct Slot {
    pipeline: vk::Pipeline,
    group: u32,
    single: Recording,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Geometry {
    group: u32,
    steps: u32,
    count: usize,
}

struct Recording {
    cmd: vk::CommandBuffer,
    key: Option<Geometry>,
}

struct Targets<'a> {
    data: &'a [Buffer; 2],
    sets: &'a [vk::DescriptorSet; 2],
    queries: Option<&'a Queries>,
}

impl Recording {
    fn empty(cmd: vk::CommandBuffer) -> Self {
        Self { cmd, key: None }
    }
}

pub(super) struct Commands {
    dev: Device,
    descriptors: vk::DescriptorPool,
    layout: vk::DescriptorSetLayout,
    sets: [vk::DescriptorSet; 2],
    pipeline_layout: vk::PipelineLayout,
    shader: vk::ShaderModule,
    pool: vk::CommandPool,
    aux: vk::CommandBuffer,
    slots: Vec<Slot>,
    batches: Vec<Recording>,
    fence: vk::Fence,
    pub pending: bool,
    pub submissions: u64,
    pub recordings: usize,
}

impl Commands {
    pub fn new(
        ctx: &Context,
        b: &Buffers,
        groups: &[u32],
        shader: super::Shader<'_>,
    ) -> Result<Self> {
        let d = &ctx.device;
        let mut me = Self {
            dev: d.clone(),
            descriptors: vk::DescriptorPool::null(),
            layout: vk::DescriptorSetLayout::null(),
            sets: [vk::DescriptorSet::null(); 2],
            pipeline_layout: vk::PipelineLayout::null(),
            shader: vk::ShaderModule::null(),
            pool: vk::CommandPool::null(),
            aux: vk::CommandBuffer::null(),
            slots: Vec::new(),
            batches: Vec::new(),
            fence: vk::Fence::null(),
            pending: false,
            submissions: 0,
            recordings: 0,
        };
        let bindings = [0, 1, 2].map(|binding| {
            vk::DescriptorSetLayoutBinding::default()
                .binding(binding)
                .descriptor_type(STORAGE)
                .descriptor_count(1)
                .stage_flags(COMPUTE)
        });
        let ranges = [vk::PushConstantRange::default()
            .stage_flags(COMPUTE)
            .size(4)];
        let words =
            ash::util::read_spv(&mut std::io::Cursor::new(shader.0)).map_err(|e| e.to_string())?;
        // SAFETY: all structures are backed by live arrays until the call returns.
        // Shader guarantees the descriptor ABI and the u32 push constant.
        unsafe {
            me.layout = d
                .create_descriptor_set_layout(
                    &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                    None,
                )
                .map_err(err)?;
            me.pipeline_layout = d
                .create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default()
                        .set_layouts(&[me.layout])
                        .push_constant_ranges(&ranges),
                    None,
                )
                .map_err(err)?;
            me.sets = descriptor_sets(d, me.layout, &b.data, &b.table, &mut me.descriptors)?;
            me.shader = d
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
                .map_err(err)?;
            me.pool = d
                .create_command_pool(
                    &vk::CommandPoolCreateInfo::default()
                        .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                        .queue_family_index(ctx.family),
                    None,
                )
                .map_err(err)?;
            let mut cmds = d
                .allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(me.pool)
                        .level(vk::CommandBufferLevel::PRIMARY)
                        .command_buffer_count((groups.len() + super::MAX_JOBS) as u32),
                )
                .map_err(err)?;
            me.aux = cmds.pop().ok_or("missing transfer command buffer")?;
            me.batches = cmds.drain(groups.len()..).map(Recording::empty).collect();
            for (&group, cmd) in groups.iter().zip(cmds) {
                let entries = [vk::SpecializationMapEntry::default().constant_id(0).size(4)];
                let local = group.to_ne_bytes();
                let spec = vk::SpecializationInfo::default()
                    .map_entries(&entries)
                    .data(&local);
                let stage = vk::PipelineShaderStageCreateInfo::default()
                    .stage(COMPUTE)
                    .module(me.shader)
                    .name(c"main")
                    .specialization_info(&spec);
                let create = vk::ComputePipelineCreateInfo::default()
                    .stage(stage)
                    .layout(me.pipeline_layout);
                let pipeline =
                    match d.create_compute_pipelines(vk::PipelineCache::null(), &[create], None) {
                        Ok(handles) => handles[0],
                        Err((handles, e)) => {
                            for p in handles {
                                d.destroy_pipeline(p, None);
                            }
                            return Err(format!("Vulkan compute group {group}: {e}"));
                        }
                    };
                me.slots.push(Slot {
                    pipeline,
                    group,
                    single: Recording::empty(cmd),
                });
            }
            me.fence = d
                .create_fence(&vk::FenceCreateInfo::default(), None)
                .map_err(err)?;
        }
        Ok(me)
    }

    fn submit(&mut self, queue: vk::Queue, cmd: vk::CommandBuffer) -> Result<()> {
        let list = [cmd];
        let submit = vk::SubmitInfo::default().command_buffers(&list);
        // SAFETY: exclusive access, at most one submitted buffer. A missing
        // fence keeps all buffers, the context and the loader alive.
        unsafe {
            self.dev.reset_fences(&[self.fence]).map_err(err)?;
            // A device-lost result from submit may still leave commands in use.
            // Only a confirming fence permits reuse or explicit destruction.
            self.pending = true;
            self.dev
                .queue_submit(queue, &[submit], self.fence)
                .map_err(err)?;
            self.dev
                .wait_for_fences(&[self.fence], true, WAIT_NS)
                .map_err(|e| format!("unconfirmed Vulkan submission: {e}"))?;
            self.pending = false;
        }
        self.submissions += 1;
        Ok(())
    }

    fn begin(&self, cmd: vk::CommandBuffer) -> Result<()> {
        // SAFETY: previous submission has completed. Pool supports implicit reset.
        unsafe {
            self.dev
                .begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default())
        }
        .map_err(err)
    }

    fn barrier(&self, cmd: vk::CommandBuffer, from: Stage, write: Access, to: Stage, read: Access) {
        let barrier = vk::MemoryBarrier::default()
            .src_access_mask(write)
            .dst_access_mask(read);
        // SAFETY: all stages are valid for the chosen compute/transfer queue.
        unsafe {
            self.dev.cmd_pipeline_barrier(
                cmd,
                from,
                to,
                vk::DependencyFlags::empty(),
                &[barrier],
                &[],
                &[],
            )
        }
    }

    fn upload(&self, cmd: vk::CommandBuffer, from: &super::Buffer, to: &super::Buffer) {
        debug_assert_eq!(from.bytes, to.bytes);
        // SAFETY: full, aligned non-overlapping allocations, submitted after host flush.
        unsafe {
            self.dev.cmd_copy_buffer(
                cmd,
                from.handle,
                to.handle,
                &[vk::BufferCopy::default().size(from.bytes)],
            )
        }
    }

    fn finish_readback(&self, cmd: vk::CommandBuffer) -> Result<()> {
        self.barrier(
            cmd,
            Stage::TRANSFER,
            Access::TRANSFER_WRITE,
            Stage::HOST,
            Access::HOST_READ,
        );
        // SAFETY: matched begin. The mapped output is read only after fence and invalidate.
        unsafe { self.dev.end_command_buffer(cmd) }.map_err(err)
    }

    pub fn load_table(&mut self, queue: vk::Queue, b: &Buffers) -> Result<()> {
        let cmd = self.aux;
        self.begin(cmd)?;
        self.upload(cmd, &b.lookup, &b.table);
        self.barrier(
            cmd,
            Stage::TRANSFER,
            Access::TRANSFER_WRITE,
            Stage::COMPUTE_SHADER,
            Access::SHADER_READ,
        );
        // SAFETY: paired begin, transfer ordered before all later dispatches on this queue.
        unsafe { self.dev.end_command_buffer(cmd) }.map_err(err)?;
        self.submit(queue, cmd)
    }

    pub fn copies(&mut self, queue: vk::Queue, b: &Buffers, wave: &transfer::Wave) -> Result<()> {
        let cmd = self.aux;
        self.begin(cmd)?;
        self.upload(cmd, &b.input, &b.data[0]);
        // SAFETY: transfer::Wave bounds all regions inside one FRAME. Distinct
        // destination slots start one u32 after their respective guard words.
        unsafe {
            self.dev
                .cmd_fill_buffer(cmd, b.data[1].handle, 0, b.data[1].bytes, transfer::GUARD)
        }
        self.barrier(
            cmd,
            Stage::TRANSFER,
            Access::TRANSFER_WRITE,
            Stage::TRANSFER,
            Access::TRANSFER_READ | Access::TRANSFER_WRITE,
        );
        let regions = wave.offsets.map(|p| {
            vk::BufferCopy::default()
                .src_offset(p as u64)
                .dst_offset(p as u64 + 4)
                .size(transfer::LENGTH as u64)
        });
        // SAFETY: all six sources and destinations are disjoint and 4-byte aligned.
        unsafe {
            self.dev
                .cmd_copy_buffer(cmd, b.data[0].handle, b.data[1].handle, &regions)
        }
        self.barrier(
            cmd,
            Stage::TRANSFER,
            Access::TRANSFER_WRITE,
            Stage::TRANSFER,
            Access::TRANSFER_READ,
        );
        self.upload(cmd, &b.data[1], &b.output);
        self.finish_readback(cmd)?;
        self.submit(queue, cmd)
    }

    pub fn run(
        &mut self,
        queue: vk::Queue,
        b: &Buffers,
        index: usize,
        steps: u32,
        count: usize,
    ) -> Result<()> {
        let slot = &self.slots[index];
        let key = Geometry {
            group: slot.group,
            steps,
            count,
        };
        let rec = if count == 1 {
            &slot.single
        } else {
            &self.batches[count - 2]
        };
        let cmd = rec.cmd;
        if rec.key != Some(key) {
            let targets = Targets {
                data: &b.data,
                sets: &self.sets,
                queries: None,
            };
            self.record(cmd, slot.pipeline, key, targets, |job| b.io(job, count))?;
            if count == 1 {
                self.slots[index].single.key = Some(key);
            } else {
                self.batches[count - 2].key = Some(key);
            }
            self.recordings += 1;
        }
        self.submit(queue, cmd)
    }

    fn begin_compute(&self, cmd: vk::CommandBuffer, pipeline: vk::Pipeline, n: u32) -> Result<()> {
        self.begin(cmd)?;
        // SAFETY: one pipeline and push constant for the entire recording.
        // All jobs have the queue's immutable word count and descriptor ABI.
        unsafe {
            self.dev
                .cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
            self.dev
                .cmd_push_constants(cmd, self.pipeline_layout, COMPUTE, 0, &n.to_ne_bytes());
        }
        Ok(())
    }

    fn dispatch(
        &self,
        cmd: vk::CommandBuffer,
        key: Geometry,
        n: u32,
        sets: &[vk::DescriptorSet; 2],
    ) {
        let compute = Stage::COMPUTE_SHADER;
        // SAFETY: validated grid and alternating, distinct work buffers.
        // Each job starts with descriptor set 0 and independent input.
        unsafe {
            for step in 0..key.steps {
                if step != 0 {
                    self.barrier(
                        cmd,
                        compute,
                        Access::SHADER_WRITE,
                        compute,
                        Access::SHADER_READ | Access::SHADER_WRITE,
                    );
                }
                self.dev.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::COMPUTE,
                    self.pipeline_layout,
                    0,
                    &[sets[(step % 2) as usize]],
                    &[],
                );
                self.dev.cmd_dispatch(cmd, n.div_ceil(key.group), 1, 1);
            }
        }
    }

    fn record_shared(
        &self,
        cmd: vk::CommandBuffer,
        pipeline: vk::Pipeline,
        key: Geometry,
        n: u32,
        sets: &[vk::DescriptorSet; 2],
    ) -> Result<()> {
        debug_assert_eq!(key.count, 1);
        self.begin_compute(cmd, pipeline, n)?;
        // Buffer::write flushes the full mapped input before submission.
        // The first dispatch reads side zero and replaces side one.
        self.barrier(
            cmd,
            Stage::HOST,
            Access::HOST_WRITE,
            Stage::COMPUTE_SHADER,
            Access::SHADER_READ | Access::SHADER_WRITE,
        );
        self.dispatch(cmd, key, n, sets);
        // Cover both parity choices, including a later host overwrite of
        // side zero after a discarded result. No transfer commands here.
        self.barrier(
            cmd,
            Stage::COMPUTE_SHADER,
            Access::SHADER_WRITE,
            Stage::HOST,
            Access::HOST_READ | Access::HOST_WRITE,
        );
        // SAFETY: matching begin; readback follows fence and invalidate.
        unsafe { self.dev.end_command_buffer(cmd) }.map_err(err)
    }

    fn record<'a>(
        &self,
        cmd: vk::CommandBuffer,
        pipeline: vk::Pipeline,
        key: Geometry,
        targets: Targets<'_>,
        io: impl Fn(usize) -> (&'a Buffer, &'a Buffer),
    ) -> Result<()> {
        let Targets {
            data,
            sets,
            queries,
        } = targets;
        let compute = Stage::COMPUTE_SHADER;
        let n = (data[0].bytes / 4) as u32;
        self.begin_compute(cmd, pipeline, n)?;
        if let Some(q) = queries {
            q.begin(cmd, key.count);
        }
        for job in 0..key.count {
            let (input, output) = io(job);
            if job != 0 {
                // The next upload overwrites side 0 and dispatch overwrites
                // side 1. Wait for both the preceding dispatch and readback,
                // regardless of which side contained that job's final output.
                self.barrier(
                    cmd,
                    Stage::TRANSFER | compute,
                    Access::TRANSFER_READ
                        | Access::TRANSFER_WRITE
                        | Access::SHADER_READ
                        | Access::SHADER_WRITE,
                    Stage::TRANSFER | compute,
                    Access::TRANSFER_WRITE | Access::SHADER_WRITE,
                );
            }
            self.upload(cmd, input, &data[0]);
            if let Some(q) = queries {
                q.mark(cmd, 3 * job + 1);
            }
            self.barrier(
                cmd,
                Stage::TRANSFER,
                Access::TRANSFER_WRITE,
                compute,
                Access::SHADER_READ,
            );
            self.dispatch(cmd, key, n, sets);
            if let Some(q) = queries {
                q.mark(cmd, 3 * job + 2);
            }
            // The transfer -> compute -> transfer execution chain also
            // orders the staging read before the write to the same allocation.
            self.barrier(
                cmd,
                compute,
                Access::SHADER_WRITE,
                Stage::TRANSFER,
                Access::TRANSFER_READ,
            );
            self.upload(cmd, &data[(key.steps % 2) as usize], output);
            if let Some(q) = queries {
                q.mark(cmd, 3 * job + 3);
            }
        }
        self.finish_readback(cmd)
    }
}

impl Drop for Commands {
    fn drop(&mut self) {
        // SAFETY: also covers partial construction. The outer owner never
        // releases pending objects. Null non-dispatchable handles are allowed.
        unsafe {
            let d = &self.dev;
            d.destroy_command_pool(self.pool, None);
            d.destroy_fence(self.fence, None);
            for s in &self.slots {
                d.destroy_pipeline(s.pipeline, None);
            }
            d.destroy_shader_module(self.shader, None);
            d.destroy_pipeline_layout(self.pipeline_layout, None);
            d.destroy_descriptor_pool(self.descriptors, None);
            d.destroy_descriptor_set_layout(self.layout, None);
        }
    }
}
