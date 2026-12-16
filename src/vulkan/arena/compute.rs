//! A resident pipeline, descriptor set and replayable command per kernel.
//! All kernels share the arena's queue, pool and fence.
use super::{Access, Arena, Buffer, Result, Stage, State, command_error, next_id};
use ash::{Device, vk};

const COMPUTE: vk::ShaderStageFlags = vk::ShaderStageFlags::COMPUTE;
const STORAGE: vk::DescriptorType = vk::DescriptorType::STORAGE_BUFFER;
const TABLE_BYTES: u64 = 256 * 4;

fn check_kernel(limits: &vk::PhysicalDeviceLimits, local_x: u32) -> Result<()> {
    if !matches!(local_x, 32 | 64 | 128 | 256)
        || local_x > limits.max_compute_work_group_invocations
        || local_x > limits.max_compute_work_group_size[0]
        || limits.max_compute_work_group_size[1..].contains(&0)
    {
        return Err(format!("unsupported Vulkan workgroup size {local_x}"));
    }
    if limits.max_push_constants_size < 4
        || limits.max_bound_descriptor_sets == 0
        || limits.max_per_stage_resources < 3
        || limits.max_per_stage_descriptor_storage_buffers < 3
        || limits.max_descriptor_set_storage_buffers < 3
        || u64::from(limits.max_storage_buffer_range) < TABLE_BYTES
    {
        return Err("Vulkan compute layout exceeds device limits".into());
    }
    Ok(())
}

fn grid(limits: &vk::PhysicalDeviceLimits, local_x: u32, words: u32) -> Result<u32> {
    let groups = words.div_ceil(local_x);
    if groups == 0
        || groups > limits.max_compute_work_group_count[0]
        || limits.max_compute_work_group_count[1..].contains(&0)
        || words > limits.max_storage_buffer_range / 4
    {
        return Err(format!("invalid Vulkan compute grid for {words} words"));
    }
    Ok(groups)
}

pub(super) struct Kernel {
    device: Device,
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    descriptors: vk::DescriptorPool,
    layout: vk::DescriptorSetLayout,
    set: vk::DescriptorSet,
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    local_x: u32,
    recorded: Option<([u64; 3], u32)>,
    #[cfg(test)]
    recordings: usize,
}

impl Kernel {
    // SAFETY: the caller must uphold Arena::create_kernel's shader contract.
    unsafe fn new(state: &State, spirv: &[u32], local_x: u32) -> Result<Self> {
        let d = &state.ctx.device;
        let mut k = Self {
            device: d.clone(),
            pool: state.pool,
            cmd: vk::CommandBuffer::null(),
            descriptors: vk::DescriptorPool::null(),
            layout: vk::DescriptorSetLayout::null(),
            set: vk::DescriptorSet::null(),
            pipeline_layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
            local_x,
            recorded: None,
            #[cfg(test)]
            recordings: 0,
        };
        let bindings = [0, 1, 2].map(|binding| {
            vk::DescriptorSetLayoutBinding::default()
                .binding(binding)
                .descriptor_type(STORAGE)
                .descriptor_count(1)
                .stage_flags(COMPUTE)
        });
        let sizes = [vk::DescriptorPoolSize::default()
            .ty(STORAGE)
            .descriptor_count(3)];
        let range = [vk::PushConstantRange::default()
            .stage_flags(COMPUTE)
            .size(4)];
        let entries = [vk::SpecializationMapEntry::default().constant_id(0).size(4)];
        let x = local_x.to_ne_bytes();
        let spec = vk::SpecializationInfo::default()
            .map_entries(&entries)
            .data(&x);
        // SAFETY: create_kernel checked device limits. All input slices live
        // through creation. Drop cleans up partial construction in reverse.
        unsafe {
            k.layout = d
                .create_descriptor_set_layout(
                    &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                    None,
                )
                .map_err(command_error)?;
            k.descriptors = d
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .max_sets(1)
                        .pool_sizes(&sizes),
                    None,
                )
                .map_err(command_error)?;
            k.set = d
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(k.descriptors)
                        .set_layouts(&[k.layout]),
                )
                .map_err(command_error)?[0];
            k.pipeline_layout = d
                .create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default()
                        .set_layouts(&[k.layout])
                        .push_constant_ranges(&range),
                    None,
                )
                .map_err(command_error)?;
            let shader = d
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(spirv), None)
                .map_err(command_error)?;
            let stage = vk::PipelineShaderStageCreateInfo::default()
                .stage(COMPUTE)
                .module(shader)
                .name(c"main")
                .specialization_info(&spec);
            let info = vk::ComputePipelineCreateInfo::default()
                .stage(stage)
                .layout(k.pipeline_layout);
            let result = d.create_compute_pipelines(vk::PipelineCache::null(), &[info], None);
            d.destroy_shader_module(shader, None);
            k.pipeline = result.map_err(|(partial, e)| {
                for handle in partial {
                    d.destroy_pipeline(handle, None);
                }
                command_error(e)
            })?[0];
            k.cmd = d
                .allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(k.pool)
                        .level(vk::CommandBufferLevel::PRIMARY)
                        .command_buffer_count(1),
                )
                .map_err(command_error)?[0];
        }
        Ok(k)
    }

    fn record(&mut self, bindings: [&Buffer; 3], words: u32, groups: u32) -> Result<()> {
        let d = &self.device;
        let shared = bindings.iter().any(|b| b.is_mapped());
        let info = bindings.map(|b| {
            vk::DescriptorBufferInfo::default()
                .buffer(b.handle)
                .range(b.bytes)
        });
        let writes = [0, 1, 2].map(|i| {
            vk::WriteDescriptorSet::default()
                .dst_set(self.set)
                .dst_binding(i)
                .descriptor_type(STORAGE)
                .buffer_info(std::slice::from_ref(&info[i as usize]))
        });
        // Each consumer imports previous writes, including compute -> compute.
        // State::submit supplies the corresponding compute -> transfer barrier.
        let mut sources = Stage::TRANSFER | Stage::COMPUTE_SHADER;
        let mut writes_before = Access::TRANSFER_WRITE | Access::SHADER_WRITE;
        if shared {
            sources |= Stage::HOST;
            writes_before |= Access::HOST_WRITE;
        }
        let barrier = vk::MemoryBarrier::default()
            .src_access_mask(writes_before)
            .dst_access_mask(Access::SHADER_READ | Access::SHADER_WRITE);
        let point = vk::PipelineBindPoint::COMPUTE;
        let cmd = self.cmd;
        // SAFETY: no command is pending. Begin implicitly resets the previous
        // recording before the descriptor set changes. All bindings are live,
        // sized exactly for this dispatch and owned by the submitting arena.
        unsafe {
            d.begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default())
                .map_err(command_error)?;
            d.update_descriptor_sets(&writes, &[]);
            d.cmd_pipeline_barrier(
                cmd,
                sources,
                Stage::COMPUTE_SHADER,
                vk::DependencyFlags::empty(),
                &[barrier],
                &[],
                &[],
            );
            d.cmd_bind_pipeline(cmd, point, self.pipeline);
            d.cmd_bind_descriptor_sets(cmd, point, self.pipeline_layout, 0, &[self.set], &[]);
            d.cmd_push_constants(cmd, self.pipeline_layout, COMPUTE, 0, &words.to_ne_bytes());
            d.cmd_dispatch(cmd, groups, 1, 1);
            if shared {
                let host = vk::MemoryBarrier::default()
                    .src_access_mask(Access::SHADER_WRITE)
                    .dst_access_mask(Access::HOST_READ | Access::HOST_WRITE);
                d.cmd_pipeline_barrier(
                    cmd,
                    Stage::COMPUTE_SHADER,
                    Stage::HOST,
                    vk::DependencyFlags::empty(),
                    &[host],
                    &[],
                    &[],
                );
            }
            d.end_command_buffer(cmd).map_err(command_error)?;
        }
        #[cfg(test)]
        {
            self.recordings += 1;
        }
        Ok(())
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        // SAFETY: State outlives the kernel and retains all pending resources.
        // Non-dispatchable null handles are valid during partial construction.
        unsafe {
            let d = &self.device;
            if self.cmd != vk::CommandBuffer::null() {
                d.free_command_buffers(self.pool, &[self.cmd]);
            }
            d.destroy_pipeline(self.pipeline, None);
            d.destroy_pipeline_layout(self.pipeline_layout, None);
            d.destroy_descriptor_pool(self.descriptors, None);
            d.destroy_descriptor_set_layout(self.layout, None);
        }
    }
}

impl Arena {
    /// Specialize a trusted compute entry point once for this arena.
    ///
    /// # Safety
    /// The caller must validate the complete SPIR-V module for Vulkan 1.1
    /// without optional device features. Its compute entry point must be
    /// `main`, with local size (specialization constant ID 0, 1, 1) and
    /// one u32 push constant `n` at offset zero. Set 0 has three std430
    /// storage bindings in order: readonly u32 source[n], u32 destination[n],
    /// readonly u32 table[256]. Destination accesses must be writes or
    /// atomic read-modify-write operations on initialized words. Concurrent
    /// accesses to the same word must all be atomic. For all inputs it must be
    /// race-free and bounded, guard invocations with global x >= n, and
    /// perform no other accesses outside its valid shader storage.
    /// Header checks here do not validate the program.
    pub unsafe fn create_kernel(&mut self, spirv: &[u32], local_x: u32) -> Result<u64> {
        let state = self.live()?;
        check_kernel(&state.ctx.limits, local_x)?;
        if spirv.len() <= 5
            || spirv[0] != 0x0723_0203
            || !matches!(
                spirv[1],
                0x0001_0000 | 0x0001_0100 | 0x0001_0200 | 0x0001_0300
            )
            || spirv[3] == 0
            || spirv[4] != 0
        {
            return Err("invalid Vulkan 1.1 SPIR-V header".into());
        }
        let id = next_id()?;
        // SAFETY: shader validity and ABI are guaranteed by the caller.
        let kernel = unsafe { Kernel::new(state, spirv, local_x)? };
        state.kernels.insert(id, kernel);
        Ok(id)
    }

    /// Release one pipeline and its recorded command, retaining the buffers.
    pub fn drop_kernel(&mut self, kernel: u64) -> Result<()> {
        self.live()?
            .kernels
            .remove(&kernel)
            .ok_or("unknown Vulkan arena kernel")?;
        Ok(())
    }

    /// Dispatch on distinct source, destination and table buffers, then wait
    /// for the fence. No host mapping, staging transfer or upload is involved.
    pub fn dispatch(&mut self, kernel: u64, buffers: [u64; 3], words: u32) -> Result<()> {
        let state = self.live()?;
        let k = state
            .kernels
            .get_mut(&kernel)
            .ok_or("unknown Vulkan arena kernel")?;
        let groups = grid(&state.ctx.limits, k.local_x, words)?;
        let [src, dst, table] = buffers;
        if src == dst || src == table || dst == table {
            return Err("Vulkan compute bindings must be distinct".into());
        }
        let bytes = u64::from(words) * 4;
        // Check liveness even on cache hits. Freeing a referenced buffer
        // invalidates the executable command. Its ID can never be reissued.
        let binding = |id, expected| {
            let b = state
                .buffers
                .get(&id)
                .ok_or("unknown Vulkan arena buffer")?;
            b.available()?;
            if b.bytes != expected {
                return Err(format!(
                    "Vulkan binding {id}: {} bytes, expected {expected}",
                    b.bytes
                ));
            }
            Ok(b)
        };
        let info = [
            binding(src, bytes)?,
            binding(dst, bytes)?,
            binding(table, TABLE_BYTES)?,
        ];
        state.failed = true;
        if k.recorded != Some((buffers, words)) {
            k.record(info, words, groups)?;
            k.recorded = Some((buffers, words));
        }
        let cmd = k.cmd;
        state.execute(cmd)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Context;
    use super::*;

    #[test]
    fn specialization_and_layout_limits() {
        let mut limits = vk::PhysicalDeviceLimits {
            max_compute_work_group_invocations: 256,
            max_compute_work_group_size: [256, 1, 1],
            max_push_constants_size: 4,
            max_bound_descriptor_sets: 1,
            max_per_stage_resources: 3,
            max_per_stage_descriptor_storage_buffers: 3,
            max_descriptor_set_storage_buffers: 3,
            max_storage_buffer_range: 1024,
            ..Default::default()
        };
        for x in [32, 64, 128, 256] {
            check_kernel(&limits, x).unwrap();
        }
        for x in [0, 1, 31, 33, 96, 512, u32::MAX] {
            assert!(check_kernel(&limits, x).is_err());
        }
        limits.max_compute_work_group_invocations = 128;
        assert!(check_kernel(&limits, 256).is_err());
        limits.max_compute_work_group_size[0] = 64;
        assert!(check_kernel(&limits, 128).is_err());
        limits.max_descriptor_set_storage_buffers = 2;
        assert!(check_kernel(&limits, 32).is_err());
    }

    #[test]
    fn grid_rounds_up_without_exceeding_limits() {
        let mut limits = vk::PhysicalDeviceLimits {
            max_compute_work_group_count: [3, 1, 1],
            max_storage_buffer_range: 4096,
            ..Default::default()
        };
        for (n, expected) in [(1, 1), (64, 1), (65, 2), (192, 3)] {
            assert_eq!(grid(&limits, 64, n).unwrap(), expected);
        }
        for n in [0, 193, u32::MAX] {
            assert!(grid(&limits, 64, n).is_err());
        }
        limits.max_compute_work_group_count[0] = u32::MAX;
        assert!(grid(&limits, 64, 1025).is_err());
    }

    #[test]
    #[ignore = "requires an explicit CPU Vulkan ICD"]
    fn software_shared_dispatch() -> Result<()> {
        const N: usize = 1025;
        let mut arena = Arena::new(Context::software()?)?;
        let spirv = ash::util::read_spv(&mut std::io::Cursor::new(include_bytes!("../step.spv")))
            .map_err(|e| e.to_string())?;
        // SAFETY: the checked-in shader matches this ABI and bounds its tail.
        let kernel = unsafe { arena.create_kernel(&spirv, 64)? };
        let a = arena.alloc_shared(N * 4)?;
        let b = arena.alloc_shared(N * 4)?;
        let t = arena.alloc_shared(256 * 4)?;
        let ids = [a, b, t];
        let bytes = |data: &[u32]| {
            data.iter()
                .flat_map(|v| v.to_ne_bytes())
                .collect::<Vec<_>>()
        };
        let table: Vec<_> = (0..256u32).collect();
        arena.write(t, 0, &bytes(&table))?;
        let mut input = crate::input(N, 19);
        assert_eq!(arena.submissions(), 0);
        for iteration in 1..=3 {
            let src = arena.map_shared(a)?;
            assert!(arena.dispatch(kernel, ids, N as u32).is_err());
            // SAFETY: exact size, disjoint source, active exclusive host borrow.
            unsafe {
                src.cast::<u32>()
                    .as_ptr()
                    .copy_from_nonoverlapping(input.as_ptr(), N)
            };
            arena.unmap_shared(a)?;
            arena.dispatch(kernel, ids, N as u32)?;
            crate::reference(&mut input, 1);
            let dst = arena.map_shared(b)?;
            assert!(arena.dispatch(kernel, ids, N as u32).is_err());
            // SAFETY: aligned live borrow after fence and invalidate.
            assert_eq!(
                unsafe { std::slice::from_raw_parts(dst.cast::<u32>().as_ptr(), N) },
                input
            );
            arena.unmap_shared(b)?;
            assert_eq!(arena.submissions(), iteration);
        }
        assert_eq!(arena.live()?.kernels[&kernel].recordings, 1);
        // The next dispatch consumes the device's output directly.
        arena.dispatch(kernel, [b, a, t], N as u32)?;
        crate::reference(&mut input, 1);
        let mut got = vec![0; N * 4];
        arena.read(a, 0, &mut got)?;
        assert_eq!(got, bytes(&input));
        assert_eq!(arena.submissions(), 4);
        assert!(arena.live()?.staging.is_none());
        Ok(())
    }

    #[test]
    #[ignore = "requires an explicit CPU Vulkan ICD"]
    fn software_compute_arena() -> Result<()> {
        const N: u32 = 1025;
        const BYTES: usize = N as usize * 4;
        let mut arena = Arena::new(Context::software()?)?;
        let spirv = ash::util::read_spv(&mut std::io::Cursor::new(include_bytes!("../step.spv")))
            .map_err(|e| e.to_string())?;
        // SAFETY: step.spv is built from the checked-in, tail-guarded
        // step.comp with this exact layout and specialization.
        let k = unsafe { arena.create_kernel(&spirv, 128)? };
        let other = unsafe { arena.create_kernel(&spirv, 32)? };
        let a = arena.alloc(BYTES)?;
        let b = arena.alloc(BYTES)?;
        let t = arena.alloc(1024)?;
        let wrong = arena.alloc(BYTES + 4)?;
        let ids = [a, b, t];
        for invalid in [
            [a, a, t],
            [a, b, b],
            [t, b, t],
            [wrong, b, t],
            [a, t, b],
            [a, b, wrong],
            [a, b, k],
        ] {
            assert!(arena.dispatch(k, invalid, N).is_err());
        }
        for words in [0, N - 1, N + 1, u32::MAX] {
            assert!(arena.dispatch(k, ids, words).is_err());
        }
        assert!(arena.dispatch(a, ids, N).is_err());
        assert!(arena.free(k).is_err());

        let bytes = |data: &[u32]| {
            data.iter()
                .flat_map(|x| x.to_ne_bytes())
                .collect::<Vec<_>>()
        };
        let table: Vec<u32> = (0..256).collect();
        arena.write(t, 0, &bytes(&table))?;
        let mut expected = crate::input(N as usize, 17);
        arena.write(a, 0, &bytes(&expected))?;
        let mut got = vec![0; BYTES];
        arena.dispatch(k, ids, N)?;
        arena.read(b, 0, &mut got)?;
        crate::reference(&mut expected, 1);
        assert_eq!(got, bytes(&expected));

        // New data in the same buffers, then feed a dispatch result into
        // another kernel without any intervening host access or transfer.
        expected.fill(0xabad_1dea);
        arena.fill(a, 0, BYTES, expected[0])?;
        arena.dispatch(k, ids, N)?;
        arena.dispatch(other, [b, a, t], N)?;
        arena.dispatch(k, ids, N)?;
        assert_eq!(arena.live()?.kernels[&k].recordings, 1);
        crate::reference(&mut expected, 3);
        arena.read(b, 0, &mut got)?;
        assert_eq!(got, bytes(&expected));

        // Free the source of a cached command and replace it. The stale
        // command must fail even if Vulkan recycles the allocation's handle.
        arena.free(a)?;
        let c = arena.alloc(BYTES)?;
        assert!(arena.dispatch(k, ids, N).is_err());
        arena.dispatch(k, [b, c, t], N)?;
        assert_eq!(arena.live()?.kernels[&k].recordings, 2);
        crate::reference(&mut expected, 1);
        arena.read(c, 0, &mut got)?;
        assert_eq!(got, bytes(&expected));
        arena.drop_kernel(k)?;
        assert!(arena.dispatch(k, [b, c, t], N).is_err());
        assert!(arena.drop_kernel(k).is_err());
        // Leave the second kernel live to exercise implicit teardown.
        arena.synchronize()
    }
}
