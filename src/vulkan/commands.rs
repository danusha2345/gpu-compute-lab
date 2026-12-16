//! Executable command buffers, one per specialization plus one for transfers.
//! Only the last step count per specialization is cached, bounding driver memory.
use super::{Buffers, Result, device::Context};
use crate::transfer;
use ash::{Device, vk};
use vk::{AccessFlags as Access, PipelineStageFlags as Stage};

const COMPUTE: vk::ShaderStageFlags = vk::ShaderStageFlags::COMPUTE;
const STORAGE: vk::DescriptorType = vk::DescriptorType::STORAGE_BUFFER;
const WAIT_NS: u64 = 5_000_000_000;

fn err(e: vk::Result) -> String {
    format!("Vulkan commands: {e}")
}

struct Slot {
    pipeline: vk::Pipeline,
    cmd: vk::CommandBuffer,
    steps: Option<u32>,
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
    fence: vk::Fence,
    pub pending: bool,
    pub submissions: usize,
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
        let sizes = [vk::DescriptorPoolSize::default()
            .ty(STORAGE)
            .descriptor_count(6)];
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
            me.descriptors = d
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .max_sets(2)
                        .pool_sizes(&sizes),
                    None,
                )
                .map_err(err)?;
            let sets = d
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(me.descriptors)
                        .set_layouts(&[me.layout; 2]),
                )
                .map_err(err)?;
            me.sets.copy_from_slice(&sets);
            for (side, &set) in me.sets.iter().enumerate() {
                let info = [&b.data[side], &b.data[1 - side], &b.table].map(|buf| {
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
                        .command_buffer_count(groups.len() as u32 + 1),
                )
                .map_err(err)?;
            me.aux = cmds.pop().ok_or("missing transfer command buffer")?;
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
                    cmd,
                    steps: None,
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

    fn readback(&self, cmd: vk::CommandBuffer, b: &Buffers, side: usize) -> Result<()> {
        self.upload(cmd, &b.data[side], &b.output);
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
        self.readback(cmd, b, 1)?;
        self.submit(queue, cmd)
    }

    pub fn run(
        &mut self,
        queue: vk::Queue,
        b: &Buffers,
        index: usize,
        group: u32,
        steps: u32,
    ) -> Result<()> {
        let slot = &self.slots[index];
        let cmd = slot.cmd;
        if slot.steps != Some(steps) {
            self.begin(cmd)?;
            self.upload(cmd, &b.input, &b.data[0]);
            let compute = Stage::COMPUTE_SHADER;
            self.barrier(
                cmd,
                Stage::TRANSFER,
                Access::TRANSFER_WRITE,
                compute,
                Access::SHADER_READ,
            );
            let n = (b.input.bytes / 4) as u32;
            let point = vk::PipelineBindPoint::COMPUTE;
            // SAFETY: fixed shader ABI, matching push range, validated grid and
            // alternation of independent buffers with a compute dependency.
            unsafe {
                self.dev.cmd_bind_pipeline(cmd, point, slot.pipeline);
                self.dev.cmd_push_constants(
                    cmd,
                    self.pipeline_layout,
                    COMPUTE,
                    0,
                    &n.to_ne_bytes(),
                );
                for step in 0..steps {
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
                        point,
                        self.pipeline_layout,
                        0,
                        &[self.sets[(step % 2) as usize]],
                        &[],
                    );
                    self.dev.cmd_dispatch(cmd, n.div_ceil(group), 1, 1);
                }
            }
            self.barrier(
                cmd,
                compute,
                Access::SHADER_WRITE,
                Stage::TRANSFER,
                Access::TRANSFER_READ,
            );
            self.readback(cmd, b, (steps % 2) as usize)?;
            self.slots[index].steps = Some(steps);
            self.recordings += 1;
        }
        self.submit(queue, cmd)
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
