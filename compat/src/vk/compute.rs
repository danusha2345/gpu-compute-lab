//! One pipeline, one descriptor set and a single dispatch between two
//! host visibility barriers. No borrowed Vulkan structures survive a call.
use super::*;
use std::ffi::CStr;
use v::{AccessFlags as Access, PipelineStageFlags as Stage};

const CFX: &[u8] = include_bytes!("../../../examples/shaders/cfx.spv");
const PEARL: &[u8] = include_bytes!("../../../examples/shaders/pearl.spv");
// Exact wire image embedded by clients through 124639e. Only used to
// recognize their requests, never passed to a pipeline compiler.
const PEARL_V1: &[u8] = include_bytes!("pearl_v1.spv");
const RANGE: &[u8] = include_bytes!("../../../examples/shaders/resident_range.spv");
const SHADERS: [&[u8]; 6] = [
    include_bytes!("../../../src/vulkan/step.spv"),
    include_bytes!("../../../examples/shaders/portable.spv"),
    include_bytes!("../../../examples/shaders/pow.spv"),
    CFX,
    PEARL,
    RANGE,
];
const STORAGE: v::DescriptorType = v::DescriptorType::STORAGE_BUFFER;
const USAGE: v::BufferUsageFlags = v::BufferUsageFlags::STORAGE_BUFFER;
const COMPUTE: v::ShaderStageFlags = v::ShaderStageFlags::COMPUTE;

// The shared-memory kernels use full groups and uniform barriers. Keep
// this restriction on the pipeline even after the shader module is gone.
#[derive(Clone, Copy, Default)]
enum Grid {
    #[default]
    Linear,
    Cfx,
    Pearl,
}
impl Grid {
    fn for_code(code: &[u8]) -> Self {
        match code {
            CFX => Self::Cfx,
            PEARL => Self::Pearl,
            _ => Self::Linear,
        }
    }
    fn accepts_x(self, x: u32) -> bool {
        match self {
            Self::Linear => matches!(x, 32 | 64 | 128 | 256),
            Self::Cfx | Self::Pearl => x == 64,
        }
    }
    fn accepts_words(self, n: u32) -> bool {
        n != 0
            && match self {
                Self::Linear => true,
                Self::Cfx => n == 2048,
                Self::Pearl => n.is_multiple_of(64),
            }
    }
}

#[derive(Default)]
pub(super) struct Compute {
    shader: v::ShaderModule,
    code: &'static [u8],
    set_layout: v::DescriptorSetLayout,
    pool: v::DescriptorPool,
    set: v::DescriptorSet,
    revision: u64,
    buffers: [v::Buffer; 3],
    layout: v::PipelineLayout,
    pipeline: v::Pipeline,
    kernel: Option<u64>,
    local_x: u32,
    grid: Grid,
}

impl Compute {
    pub(super) fn destination(&self) -> v::Buffer {
        self.buffers[1]
    }

    // Also reached on device teardown after a recording or pin failure.
    // Only the arena may retire a native kernel after a queue error.
    pub(super) fn release(&mut self, gpu: &mut Transport) -> Vk<()> {
        self.pipeline = v::Pipeline::null();
        if let Some(id) = self.kernel.take() {
            gpu.drop_kernel(id).map_err(|_| LOST)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Step {
    #[default]
    Start,
    Imported,
    Dispatched,
    Exported,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Recording {
    step: Step,
    layout: v::PipelineLayout,
    pipeline: v::Pipeline,
    set: v::DescriptorSet,
    revision: u64,
    words: u32,
    groups: u32,
}

impl State {
    fn compute_device(&self, device: v::Device) -> Vk<()> {
        valid(device, self.device)?;
        require(self.vulkan11)?;
        self.ready()
    }

    fn recording(&self, cmd: v::CommandBuffer) -> Vk<Recording> {
        valid(cmd, self.cmd)?;
        require(self.vulkan11 && self.phase == Phase::Recording)?;
        match self.op {
            Command::Empty => Ok(Recording::default()),
            Command::Compute(r) if r.step != Step::Exported => Ok(r),
            _ => Err(BAD),
        }
    }

    fn bindings(&self, buffers: [v::Buffer; 3], bytes: u64) -> Vk<[u64; 3]> {
        let mut ids = [0; 3];
        for (i, b) in buffers.into_iter().enumerate() {
            let size = if i == 2 { 1024 } else { bytes };
            require(self.buffers.get(&b).ok_or(BAD)?.bytes == size)?;
            ids[i] = self.range(b, USAGE, 0, size)?;
            require(!ids[..i].contains(&ids[i]))?;
        }
        Ok(ids)
    }

    fn resolve(&self, r: Recording) -> Vk<(u64, [u64; 3], u32)> {
        let c = &self.compute;
        valid(r.pipeline, c.pipeline)?;
        valid(r.layout, c.layout)?;
        valid(r.set, c.set)?;
        require(
            r.revision == c.revision
                && c.grid.accepts_words(r.words)
                && c.grid.accepts_x(c.local_x)
                && r.groups == r.words.div_ceil(c.local_x),
        )?;
        let ids = self.bindings(c.buffers, u64::from(r.words) * 4)?;
        Ok((c.kernel.ok_or(BAD)?, ids, r.words))
    }

    pub(super) fn validate_dispatch(&self, r: Recording) -> Vk<(u64, [u64; 3], u32)> {
        require(r.step == Step::Exported)?;
        self.resolve(r)
    }
}

// Compare the entire binary, not the magic, length or a user-supplied hash.
// The pipeline compiler receives only bytes from our immutable build inputs.
fn trusted(bytes: &[u8]) -> Vk<&'static [u8]> {
    if bytes == PEARL_V1 {
        return Ok(PEARL);
    }
    SHADERS.into_iter().find(|&b| b == bytes).ok_or(UNSUPPORTED)
}

entry!(vkCreateShaderModule(device:v::Device,p:*const v::ShaderModuleCreateInfo<'_>,a:Alloc,out:*mut v::ShaderModule) -> v::Result,s {
    s.compute_device(device)?;
    let info = input!(p);
    require(info.s_type == v::StructureType::SHADER_MODULE_CREATE_INFO && info.p_next.is_null()
        && info.flags.is_empty() && a.is_null() && !out.is_null() && s.compute.shader.is_null()
        && !info.p_code.is_null() && info.p_code.is_aligned() && info.code_size.is_multiple_of(4)
        && (info.code_size == PEARL_V1.len() || SHADERS.iter().any(|b| b.len() == info.code_size)))?;
    // SAFETY: the API guarantees code_size readable bytes during this call.
    let bytes = unsafe { std::slice::from_raw_parts(info.p_code.cast::<u8>(),info.code_size) };
    let code = trusted(bytes)?;
    s.compute.shader = token()?;
    s.compute.code = code;
    output!(out,s.compute.shader);
    Ok(())
});

entry!(vkCreateDescriptorSetLayout(device:v::Device,p:*const v::DescriptorSetLayoutCreateInfo<'_>,a:Alloc,out:*mut v::DescriptorSetLayout) -> v::Result,s {
    s.compute_device(device)?;
    let info = input!(p);
    require(info.s_type == v::StructureType::DESCRIPTOR_SET_LAYOUT_CREATE_INFO && info.p_next.is_null()
        && info.flags.is_empty() && a.is_null() && !out.is_null() && s.compute.set_layout.is_null()
        && info.binding_count == 3 && !info.p_bindings.is_null())?;
    // SAFETY: the caller provides exactly three layout bindings.
    let bindings = unsafe { std::slice::from_raw_parts(info.p_bindings,3) };
    let mut seen = [false;3];
    for b in bindings {
        let slot = seen.get_mut(b.binding as usize).ok_or(BAD)?;
        require(!*slot && b.descriptor_type == STORAGE && b.descriptor_count == 1
            && b.stage_flags == COMPUTE && b.p_immutable_samplers.is_null())?;
        *slot = true;
    }
    s.compute.set_layout = token()?;
    output!(out,s.compute.set_layout);
    Ok(())
});

entry!(vkCreateDescriptorPool(device:v::Device,p:*const v::DescriptorPoolCreateInfo<'_>,a:Alloc,out:*mut v::DescriptorPool) -> v::Result,s {
    s.compute_device(device)?;
    let info = input!(p);
    require(info.s_type == v::StructureType::DESCRIPTOR_POOL_CREATE_INFO && info.p_next.is_null()
        && info.flags.is_empty() && a.is_null() && !out.is_null() && s.compute.pool.is_null()
        && info.max_sets == 1 && info.pool_size_count == 1)?;
    let size = input!(info.p_pool_sizes);
    require(size.ty == STORAGE && size.descriptor_count == 3)?;
    s.compute.pool = token()?;
    output!(out,s.compute.pool);
    Ok(())
});

entry!(vkAllocateDescriptorSets(device:v::Device,p:*const v::DescriptorSetAllocateInfo<'_>,out:*mut v::DescriptorSet) -> v::Result,s {
    s.compute_device(device)?;
    let info = input!(p);
    require(info.s_type == v::StructureType::DESCRIPTOR_SET_ALLOCATE_INFO && info.p_next.is_null()
        && !out.is_null() && s.compute.set.is_null() && info.descriptor_set_count == 1)?;
    valid(info.descriptor_pool,s.compute.pool)?;
    valid(input!(info.p_set_layouts),s.compute.set_layout)?;
    s.compute.set = token()?;
    output!(out,s.compute.set);
    Ok(())
});

entry!(vkUpdateDescriptorSets(device:v::Device,count:u32,writes:*const v::WriteDescriptorSet<'_>,copies:u32,_copy:*const v::CopyDescriptorSet<'_>),s {
    s.compute_device(device)?;
    require(count == 3 && !writes.is_null() && copies == 0)?;
    let mut buffers = [v::Buffer::null();3];
    // SAFETY: count entries must be readable for the duration of this call.
    for w in unsafe { std::slice::from_raw_parts(writes,3) } {
        valid(w.dst_set,s.compute.set)?;
        let b = buffers.get_mut(w.dst_binding as usize).ok_or(BAD)?;
        require(w.s_type == v::StructureType::WRITE_DESCRIPTOR_SET && w.p_next.is_null()
            && w.dst_array_element == 0 && w.descriptor_type == STORAGE
            && w.descriptor_count == 1 && b.is_null())?;
        let info = input!(w.p_buffer_info);
        let size = s.buffers.get(&info.buffer).ok_or(BAD)?.bytes;
        require(info.offset == 0 && (info.range == v::WHOLE_SIZE || info.range == size))?;
        *b = info.buffer;
    }
    s.bindings(buffers,s.buffers.get(&buffers[0]).ok_or(BAD)?.bytes)?;
    // An update after binding invalidates that recording, even if the same
    // handles are written back. Never execute a silently changed command.
    s.compute.revision = s.compute.revision.checked_add(1).ok_or(BAD)?;
    s.compute.buffers = buffers;
    Ok(())
});

entry!(vkCreatePipelineLayout(device:v::Device,p:*const v::PipelineLayoutCreateInfo<'_>,a:Alloc,out:*mut v::PipelineLayout) -> v::Result,s {
    s.compute_device(device)?;
    let info = input!(p);
    require(info.s_type == v::StructureType::PIPELINE_LAYOUT_CREATE_INFO && info.p_next.is_null()
        && info.flags.is_empty() && a.is_null() && !out.is_null() && s.compute.layout.is_null()
        && info.set_layout_count == 1 && info.push_constant_range_count == 1)?;
    valid(input!(info.p_set_layouts),s.compute.set_layout)?;
    let range = input!(info.p_push_constant_ranges);
    require(range.stage_flags == COMPUTE && range.offset == 0 && range.size == 4)?;
    s.compute.layout = token()?;
    output!(out,s.compute.layout);
    Ok(())
});

entry!(vkCreateComputePipelines(device:v::Device,cache:v::PipelineCache,count:u32,p:*const v::ComputePipelineCreateInfo<'_>,a:Alloc,out:*mut v::Pipeline) -> v::Result,s {
    s.compute_device(device)?;
    require(count == 1 && cache.is_null() && a.is_null() && !out.is_null() && s.compute.pipeline.is_null())?;
    output!(out,v::Pipeline::null());
    let info = input!(p);
    valid(info.layout,s.compute.layout)?;
    let stage = info.stage;
    valid(stage.module,s.compute.shader)?;
    require(info.s_type == v::StructureType::COMPUTE_PIPELINE_CREATE_INFO && info.p_next.is_null()
        && info.flags.is_empty() && info.base_pipeline_handle.is_null()
        && stage.s_type == v::StructureType::PIPELINE_SHADER_STAGE_CREATE_INFO
        && stage.p_next.is_null() && stage.flags.is_empty() && stage.stage == COMPUTE
        && !stage.p_name.is_null())?;
    // SAFETY: pName is a null-terminated Vulkan entry point name.
    require(unsafe { CStr::from_ptr(stage.p_name) } == c"main")?;
    let spec = input!(stage.p_specialization_info);
    require(spec.map_entry_count == 1 && spec.data_size == 4 && !spec.p_data.is_null())?;
    let map = input!(spec.p_map_entries);
    require(map.constant_id == 0 && map.offset == 0 && map.size == 4)?;
    // SAFETY: pData is a four-byte blob with no alignment guarantee.
    let local_x = unsafe { spec.p_data.cast::<u32>().read_unaligned() };
    let grid = Grid::for_code(s.compute.code);
    require(grid.accepts_x(local_x))?;
    let code = s.compute.code.as_chunks::<4>().0.iter().copied()
        .map(u32::from_le_bytes).collect::<Vec<_>>();
    let pipeline = token()?;
    // SAFETY: byte-for-byte trusted shaders only, fixed interface checked
    // here, exact dispatch dimensions and descriptor spans checked below.
    let kernel = s.gpu(|a|unsafe { a.create_kernel(&code,local_x) })?;
    s.compute.kernel = Some(kernel);
    s.compute.local_x = local_x;
    s.compute.grid = grid;
    s.compute.pipeline = pipeline;
    output!(out,pipeline);
    Ok(())
});

impl Recording {
    // Transport imports uploads before compute and exports writes on readback.
    // These two barriers are the only scopes represented by that execution.
    fn barrier(&mut self, src: Stage, dst: Stage, b: v::MemoryBarrier<'_>) -> Vk<()> {
        require(b.s_type == v::StructureType::MEMORY_BARRIER && b.p_next.is_null())?;
        self.step = match self.step {
            Step::Start
                if src == Stage::HOST
                    && dst == Stage::COMPUTE_SHADER
                    && b.src_access_mask == Access::HOST_WRITE
                    && (b.dst_access_mask == Access::SHADER_READ
                        || b.dst_access_mask == Access::SHADER_READ | Access::SHADER_WRITE) =>
            {
                Step::Imported
            }
            Step::Dispatched
                if src == Stage::COMPUTE_SHADER
                    && dst == Stage::HOST
                    && b.src_access_mask == Access::SHADER_WRITE
                    && b.dst_access_mask == Access::HOST_READ =>
            {
                Step::Exported
            }
            _ => return Err(UNSUPPORTED),
        };
        Ok(())
    }
}

entry!(vkCmdPipelineBarrier(cmd:v::CommandBuffer,src:Stage,dst:Stage,flags:v::DependencyFlags,
    count:u32,barriers:*const v::MemoryBarrier<'_>,nb:u32,_buffers:*const v::BufferMemoryBarrier<'_>,
    ni:u32,_images:*const v::ImageMemoryBarrier<'_>),s {
    let mut r = s.recording(cmd)?;
    require(flags.is_empty() && count == 1 && nb == 0 && ni == 0)?;
    r.barrier(src,dst,input!(barriers))?;
    s.op = Command::Compute(r);
    Ok(())
});

entry!(vkCmdBindPipeline(cmd:v::CommandBuffer,point:v::PipelineBindPoint,pipeline:v::Pipeline),s {
    let mut r = s.recording(cmd)?;
    valid(pipeline,s.compute.pipeline)?;
    require(point == v::PipelineBindPoint::COMPUTE && r.pipeline.is_null())?;
    r.pipeline = pipeline;
    s.op = Command::Compute(r);
    Ok(())
});

entry!(vkCmdBindDescriptorSets(cmd:v::CommandBuffer,point:v::PipelineBindPoint,layout:v::PipelineLayout,
    first:u32,count:u32,sets:*const v::DescriptorSet,dynamic_count:u32,_offsets:*const u32),s {
    let mut r = s.recording(cmd)?;
    valid(layout,s.compute.layout)?;
    require(point == v::PipelineBindPoint::COMPUTE && first == 0 && count == 1
        && dynamic_count == 0 && r.set.is_null() && s.compute.revision != 0)?;
    let set = input!(sets);
    valid(set,s.compute.set)?;
    r.set = set;
    r.layout = layout;
    r.revision = s.compute.revision;
    s.op = Command::Compute(r);
    Ok(())
});

entry!(vkCmdPushConstants(cmd:v::CommandBuffer,layout:v::PipelineLayout,stages:v::ShaderStageFlags,
    offset:u32,size:u32,data:*const c_void),s {
    let mut r = s.recording(cmd)?;
    valid(layout,s.compute.layout)?;
    valid(layout,r.layout)?;
    require(stages == COMPUTE && offset == 0 && size == 4 && !data.is_null() && r.words == 0)?;
    // SAFETY: the client supplies size bytes for the push constant.
    r.words = unsafe { data.cast::<u32>().read_unaligned() };
    require(r.words > 0 && u64::from(r.words) * 4 <= LIMIT)?;
    s.op = Command::Compute(r);
    Ok(())
});

entry!(vkCmdDispatch(cmd:v::CommandBuffer,x:u32,y:u32,z:u32),s {
    let mut r = s.recording(cmd)?;
    require(r.step == Step::Imported && y == 1 && z == 1)?;
    r.groups = x;
    s.resolve(r)?;
    r.step = Step::Dispatched;
    s.op = Command::Compute(r);
    Ok(())
});

entry!(vkDestroyPipeline(device:v::Device,pipeline:v::Pipeline,a:Alloc),s {
    if pipeline.is_null() { return Ok(()); }
    valid(device,s.device)?;
    valid(pipeline,s.compute.pipeline)?;
    require(a.is_null())?;
    let mut gpu = s.arena.as_ref().ok_or(BAD)?.lock().map_err(|_|LOST)?;
    s.compute.release(&mut gpu)
});

entry!(vkDestroyShaderModule(device:v::Device,shader:v::ShaderModule,a:Alloc),s {
    if shader.is_null() { return Ok(()); }
    valid(device,s.device)?;
    valid(shader,s.compute.shader)?;
    require(a.is_null())?;
    s.compute.shader = v::ShaderModule::null();
    s.compute.code = &[];
    Ok(())
});

entry!(vkDestroyPipelineLayout(device:v::Device,layout:v::PipelineLayout,a:Alloc),s {
    if layout.is_null() { return Ok(()); }
    valid(device,s.device)?;
    valid(layout,s.compute.layout)?;
    require(a.is_null())?;
    s.compute.layout = v::PipelineLayout::null();
    Ok(())
});

entry!(vkDestroyDescriptorPool(device:v::Device,pool:v::DescriptorPool,a:Alloc),s {
    if pool.is_null() { return Ok(()); }
    valid(device,s.device)?;
    valid(pool,s.compute.pool)?;
    require(a.is_null())?;
    s.compute.pool = v::DescriptorPool::null();
    s.compute.set = v::DescriptorSet::null();
    s.compute.revision = 0;
    s.compute.buffers = [v::Buffer::null();3];
    Ok(())
});

entry!(vkDestroyDescriptorSetLayout(device:v::Device,layout:v::DescriptorSetLayout,a:Alloc),s {
    if layout.is_null() { return Ok(()); }
    valid(device,s.device)?;
    valid(layout,s.compute.set_layout)?;
    require(a.is_null())?;
    s.compute.set_layout = v::DescriptorSetLayout::null();
    Ok(())
});

// Compare the exported signatures, including the platform calling convention,
// to the generated Khronos function pointer types at every build.
const _: v::PFN_vkCreateShaderModule = vkCreateShaderModule;
const _: v::PFN_vkCreateDescriptorSetLayout = vkCreateDescriptorSetLayout;
const _: v::PFN_vkCreateDescriptorPool = vkCreateDescriptorPool;
const _: v::PFN_vkAllocateDescriptorSets = vkAllocateDescriptorSets;
const _: v::PFN_vkUpdateDescriptorSets = vkUpdateDescriptorSets;
const _: v::PFN_vkCreatePipelineLayout = vkCreatePipelineLayout;
const _: v::PFN_vkCreateComputePipelines = vkCreateComputePipelines;
const _: v::PFN_vkCmdPipelineBarrier = vkCmdPipelineBarrier;
const _: v::PFN_vkCmdBindPipeline = vkCmdBindPipeline;
const _: v::PFN_vkCmdBindDescriptorSets = vkCmdBindDescriptorSets;
const _: v::PFN_vkCmdPushConstants = vkCmdPushConstants;
const _: v::PFN_vkCmdDispatch = vkCmdDispatch;
const _: v::PFN_vkDestroyPipeline = vkDestroyPipeline;
const _: v::PFN_vkDestroyShaderModule = vkDestroyShaderModule;
const _: v::PFN_vkDestroyPipelineLayout = vkDestroyPipelineLayout;
const _: v::PFN_vkDestroyDescriptorPool = vkDestroyDescriptorPool;
const _: v::PFN_vkDestroyDescriptorSetLayout = vkDestroyDescriptorSetLayout;

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (State, Recording) {
        let r = Recording {
            step: Step::Exported,
            pipeline: token().unwrap(),
            set: token().unwrap(),
            layout: token().unwrap(),
            revision: 1,
            words: 257,
            groups: 3,
        };
        let mut s = State {
            vulkan11: true,
            phase: Phase::Recording,
            cmd: token().unwrap(),
            compute: Compute {
                kernel: Some(7),
                local_x: 128,
                pipeline: r.pipeline,
                set: r.set,
                layout: r.layout,
                revision: r.revision,
                ..Default::default()
            },
            ..Default::default()
        };
        for (i, bytes) in [1028, 1028, 1024].into_iter().enumerate() {
            let b = token().unwrap();
            let memory = token().unwrap();
            s.compute.buffers[i] = b;
            s.buffers.insert(
                b,
                Buffer {
                    bytes,
                    usage: USAGE,
                    memory,
                },
            );
            s.memory.insert(
                memory,
                Allocation {
                    bytes,
                    id: i as u64 + 1,
                    mapping: None,
                    snapshot: Snapshot::Zero,
                },
            );
        }
        (s, r)
    }

    #[test]
    fn trusted_programs_require_an_exact_match() {
        for b in SHADERS {
            assert_eq!(trusted(b), Ok(b));
            assert!(trusted(&b[..b.len() - 4]).is_err());
            let mut modified = b.to_vec();
            modified[b.len() - 1] ^= 1;
            assert!(trusted(&modified).is_err());
        }
    }

    #[test]
    fn legacy_pearl_maps_only_exact_requests_to_the_new_fold() {
        assert_ne!(PEARL, PEARL_V1);
        let code = trusted(PEARL_V1).unwrap();
        assert_eq!(code, PEARL);
        assert!(matches!(Grid::for_code(code), Grid::Pearl));
        assert!(trusted(&PEARL_V1[..PEARL_V1.len() - 4]).is_err());
        for pos in [0, PEARL_V1.len() / 2, PEARL_V1.len() - 1] {
            let mut changed = PEARL_V1.to_vec();
            changed[pos] ^= 1;
            assert_eq!(trusted(&changed), Err(UNSUPPORTED));
        }
    }

    #[test]
    fn range_still_requires_full_linear_bindings() {
        let (mut s, r) = fixture();
        s.compute.code = trusted(RANGE).unwrap();
        s.compute.grid = Grid::for_code(s.compute.code);
        assert!(matches!(s.compute.grid, Grid::Linear));
        assert_eq!(s.validate_dispatch(r), Ok((7, [1, 2, 3], 257)));
        // Only the first word is read, but the descriptor must cover n words.
        let src = s.compute.buffers[0];
        s.buffers.get_mut(&src).unwrap().bytes = 4;
        assert!(s.validate_dispatch(r).is_err());
        let mut changed = RANGE.to_vec();
        changed[24] ^= 1;
        assert_eq!(trusted(&changed), Err(UNSUPPORTED));
    }

    #[test]
    fn shared_memory_shaders_require_whole_groups() {
        let cfx = Grid::for_code(CFX);
        let pearl = Grid::for_code(PEARL);
        for grid in [cfx, pearl] {
            assert!(grid.accepts_x(64));
            assert!(!grid.accepts_x(128));
            assert!(grid.accepts_words(2048));
            for words in [0, 63, 65, 2049] {
                assert!(!grid.accepts_words(words));
            }
        }
        assert!(pearl.accepts_words(64));
        assert!(!cfx.accepts_words(64));
    }

    #[test]
    fn repeat_requires_same_tokens_and_descriptor_revision() {
        let (mut s, r) = fixture();
        s.invalidate(s.compute.destination()).unwrap();
        for (i, b) in s.compute.buffers.into_iter().enumerate() {
            assert_eq!(
                matches!(s.memory[&s.buffers[&b].memory].snapshot, Snapshot::Unknown),
                i == 1
            );
        }
        for _ in 0..2 {
            assert_eq!(s.validate_dispatch(r), Ok((7, [1, 2, 3], 257)));
        }
        for stale in [
            Recording { revision: 2, ..r },
            Recording {
                layout: token().unwrap(),
                ..r
            },
            Recording {
                set: token().unwrap(),
                ..r
            },
            Recording {
                pipeline: token().unwrap(),
                ..r
            },
            Recording {
                step: Step::Dispatched,
                ..r
            },
        ] {
            assert!(s.validate_dispatch(stale).is_err());
        }
        s.buffers.remove(&s.compute.buffers[2]);
        assert!(s.validate_dispatch(r).is_err());
    }

    #[test]
    fn dispatch_checks_grid_and_distinct_exact_storage() {
        let (mut s, r) = fixture();
        for (words, groups) in [
            (0, 0),
            (257, 2),
            (257, 4),
            (258, 3),
            (u32::MAX, u32::MAX.div_ceil(128)),
        ] {
            assert!(
                s.validate_dispatch(Recording { words, groups, ..r })
                    .is_err()
            );
        }
        let [a, b, table] = s.compute.buffers;
        assert!(s.bindings([a, a, table], 1028).is_err());
        s.buffers.get_mut(&table).unwrap().bytes = 1028;
        assert!(s.validate_dispatch(r).is_err());
        s.buffers.get_mut(&table).unwrap().bytes = 1024;
        s.buffers.get_mut(&b).unwrap().usage = v::BufferUsageFlags::TRANSFER_DST;
        assert!(s.validate_dispatch(r).is_err());
    }

    #[test]
    fn barrier_order_and_scope_are_strict() {
        let (mut s, done) = fixture();
        let mut r = s.recording(s.cmd).unwrap();
        let host = Stage::HOST;
        let compute = Stage::COMPUTE_SHADER;
        let input = v::MemoryBarrier::default()
            .src_access_mask(Access::HOST_WRITE)
            .dst_access_mask(Access::SHADER_READ);
        let output = v::MemoryBarrier::default()
            .src_access_mask(Access::SHADER_WRITE)
            .dst_access_mask(Access::HOST_READ);
        assert!(r.barrier(compute, host, output).is_err());
        assert!(r.barrier(host, compute, output).is_err());
        r.barrier(host, compute, input).unwrap();
        assert!(r.barrier(host, compute, input).is_err());
        assert!(r.barrier(compute, host, output).is_err());
        r.step = Step::Dispatched;
        r.barrier(compute, host, output).unwrap();
        assert!(r.step == Step::Exported);
        s.op = Command::Compute(done);
        assert!(s.recording(s.cmd).is_err());
        s.op = Command::Empty;
        s.vulkan11 = false;
        assert!(s.recording(s.cmd).is_err());
    }
}
