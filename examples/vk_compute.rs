//! Direct Vulkan 1.1 probes without a driver crate dependency. Default SHA-256d
//! reuses one recorded command over six ranges. The range variant updates
//! only one source word per measured dispatch. Optional CFX and Pearl modes
//! check a fixed algorithm stage against independently generated vectors.
#[path = "support/stream.rs"]
mod stream;
use ash::vk::{self, Handle};
use libloading::Library;
use sha2::{Digest, Sha256, block_api::compress256};
use std::{
    env,
    path::PathBuf,
    ptr::{null, null_mut},
    time::Instant,
};

type Result<T> = std::result::Result<T, String>;
const COUNT: usize = 262_144;
const PACK: usize = 8;
const N: usize = COUNT / PACK;
const REPS: usize = 5;
const TARGET: u32 = 0x00ff_ffff;

#[derive(Clone, Copy, Default)]
enum Mode {
    #[default]
    Pow,
    Range,
    Cfx,
    Pearl,
    Stream(usize),
}

impl Mode {
    fn profile(self) -> (usize, u32, &'static [u8]) {
        match self {
            Self::Stream(n) => (n, 128, include_bytes!("../src/vulkan/step.spv")),
            Self::Pow => (N, 128, include_bytes!("shaders/pow.spv")),
            Self::Range => (N, 128, include_bytes!("shaders/resident_range.spv")),
            Self::Cfx => (2048, 64, include_bytes!("shaders/cfx.spv")),
            Self::Pearl => (64, 64, include_bytes!("shaders/pearl.spv")),
        }
    }
    fn words(self) -> [usize; 3] {
        let n = self.profile().0;
        [n, n, 256]
    }

    fn valid_copy(self, i: usize, words: usize, upload: bool) -> bool {
        self.words().get(i) == Some(&words)
            || (matches!(self, Self::Range) && i == 0 && upload && words == 1)
    }
}

// The nonzero header vector in cfx.rs, with fixed OctopusAbcw parameters.
// Nonces 0x0123456789abcde0..=0x0123456789abcdff, all 1024 points.
fn cfx_input() -> ([u32; 256], Vec<u32>) {
    let mut table = [0; 256];
    for (i, x) in table[..8].iter_mut().enumerate() {
        *x = u32::from_le_bytes(std::array::from_fn(|j| (4 * i + j) as u8));
    }
    table[8] = 0x89ab_cde0;
    table[9] = 0x0123_4567;
    let mut src = vec![0; 2048];
    let mut w = 1u64;
    for k in 0..1024 {
        src[k % 32 * 64 + k / 32] = ((790237 * w * w + 757241 * w + 710457) % 1_032_193) as u32;
        w = w * 348939 % 1_032_193;
    }
    (table, src)
}

fn check_cfx(out: &[u32]) -> Result<()> {
    // algo_cfx::multi_eval oracle digest in nonce order: one u64 result
    // followed by all 32 u32 polynomial evaluations, little endian.
    let mut hash = Sha256::new();
    for (lane, record) in out.as_chunks::<64>().0.iter().enumerate() {
        let mut fnv = 0u64;
        for (i, &value) in record[..32].iter().enumerate() {
            fnv = fnv.wrapping_mul(0x0100_0193) ^ u64::from(value);
            if i % 2 == 1 && record[31 + i..33 + i] != [fnv as u32, (fnv >> 32) as u32] {
                return Err(format!("CFX FNV mismatch at lane {lane}, step {i}"));
            }
        }
        hash.update(fnv.to_le_bytes());
        for x in &record[..32] {
            hash.update(x.to_le_bytes());
        }
    }
    let expected: [u8; 32] = [
        0x25, 0x6a, 0x72, 0x50, 0x08, 0xe2, 0xf2, 0x8c, 0xa7, 0x88, 0x52, 0x4c, 0x09, 0x6d, 0xb1,
        0xa1, 0xb5, 0xfd, 0xa1, 0x26, 0x7a, 0xf1, 0xcd, 0xc8, 0xe4, 0x2f, 0x4d, 0xf3, 0x7e, 0x46,
        0xf5, 0x22,
    ];
    if out.len() != 2048 || hash.finalize()[..] != expected {
        return Err("CFX multi_eval oracle mismatch".into());
    }
    Ok(())
}

fn pearl_input() -> ([u32; 256], Vec<u32>) {
    let mut table = [0; 256];
    for (i, word) in table[..56].iter_mut().enumerate() {
        *word = (i as u32 + 1).wrapping_mul(0x243f_6a89) ^ 0xb7e1_5163;
    }
    table[56] = 512;
    (table, vec![0xa511_e9b3; 64])
}

fn check_pearl(out: &[u32]) -> Result<()> {
    // First synthetic tile in pearl.rs, checked by the AVX2 sparse_words oracle.
    let mut expected = [0; 64];
    expected[..16].copy_from_slice(&[
        0xfbd04125, 0x26b1059d, 0x8fd95d0e, 0x732a36ed, 0x2f6ccefa, 0xf6a94650, 0x32e70c79,
        0x7c4cb39e, 0x0e0f75c0, 0x3997d169, 0x9490a421, 0xebc7ffbb, 0x9686a70d, 0x6d175ca7,
        0xc132747e, 0x9d77dfc3,
    ]);
    if out != expected {
        return Err("Pearl sparse_words oracle or padding mismatch".into());
    }
    Ok(())
}

// Same fixed 76-byte header and big-endian SHA-256 midstate as support/mining.rs.
fn job(header: &[u8; 76]) -> [u32; 256] {
    let mut state = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    compress256(&mut state, &[header[..64].try_into().unwrap()]);
    let mut table = [0; 256];
    table[..8].copy_from_slice(&state);
    for (out, &bytes) in table[8..11].iter_mut().zip(header[64..].as_chunks::<4>().0) {
        *out = u32::from_be_bytes(bytes);
    }
    table[11] = PACK as u32;
    table[12] = TARGET;
    table
}

// Hash whole headers independently, without the shader's midstate shortcut.
fn masks(header: &[u8; 76], first: u32) -> Result<Vec<u32>> {
    if u64::from(first) + COUNT as u64 > 1 << 32 {
        return Err("nonce range wraps".into());
    }
    let mut bytes = [0u8; 80];
    bytes[..76].copy_from_slice(header);
    let mut out = vec![0; N];
    for i in 0..COUNT {
        bytes[76..].copy_from_slice(&(first + i as u32).to_le_bytes());
        let hash = Sha256::digest(Sha256::digest(bytes));
        let prefix = u32::from_be_bytes(hash[..4].try_into().unwrap());
        out[i / PACK] |= u32::from(prefix <= TARGET) << (i % PACK);
    }
    Ok(out)
}

fn load() -> Result<(Library, bool, Mode)> {
    const USAGE: &str =
        "usage: vk_compute <absolute library path> [range|cfx|pearl|stream <1..262144 words>]";
    let mut args = env::args_os().skip(1);
    let path = PathBuf::from(args.next().ok_or(USAGE)?);
    let mode = match args.next() {
        None => Mode::Pow,
        Some(m) if m == "range" => Mode::Range,
        Some(m) if m == "stream" => {
            let n = args
                .next()
                .and_then(|x| x.to_str()?.parse::<usize>().ok())
                .filter(|n| (1..=262144).contains(n))
                .ok_or(USAGE)?;
            Mode::Stream(n)
        }
        Some(m) if m == "cfx" => Mode::Cfx,
        Some(m) if m == "pearl" => Mode::Pearl,
        _ => return Err(USAGE.into()),
    };
    if !path.is_absolute() || args.next().is_some() {
        return Err(USAGE.into());
    }
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("invalid library name")?;
    let compat = name
        == format!(
            "{}gcl_compat{}",
            env::consts::DLL_PREFIX,
            env::consts::DLL_SUFFIX
        );
    #[cfg(target_os = "linux")]
    let software = !compat
        && std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .is_ok_and(|s| s.to_lowercase().contains("wsl"))
        && env::var("VK_DRIVER_FILES").as_deref()
            == Ok("/usr/share/vulkan/icd.d/lvp_icd.x86_64.json")
        && PathBuf::from("/usr/lib/x86_64-linux-gnu/libvulkan.so.1")
            .canonicalize()
            .is_ok_and(|p| p == path);
    #[cfg(not(target_os = "linux"))]
    let software = false;
    if !compat && !software {
        return Err(
            "expected gcl_compat or the system Vulkan loader in WSL pinned to Lavapipe".into(),
        );
    }
    if compat && !env::var("GCL_REQUIRE_PCI").is_ok_and(|s| !s.is_empty()) {
        return Err("GCL_REQUIRE_PCI is required for gcl_compat".into());
    }
    // SAFETY: the caller supplies a trusted, explicitly selected library.
    #[cfg(windows)]
    let lib = unsafe {
        use libloading::os::windows::{
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, Library as Dll,
        };
        Dll::load_with_flags(
            path,
            LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        )
        .map(Into::into)
    };
    #[cfg(not(windows))]
    let lib = unsafe { Library::new(path) };
    Ok((lib.map_err(|e| e.to_string())?, software, mode))
}

macro_rules! imports {
    ($($name:ident : $ty:ident),* $(,)?) => {
        #[allow(non_snake_case)]
        struct Api {
            $($name: vk::$ty,)*
            _lib: Library,
        }
        impl Api {
            fn load(lib: Library) -> Result<Self> {
                // SAFETY: paired names and Vulkan PFN types; keep the DLL alive.
                unsafe {
                    Ok(Self {
                        $($name: *lib.get(concat!(stringify!($name), "\0").as_bytes())
                            .map_err(|e|format!("{}: {e}", stringify!($name)))?,)*
                        _lib:lib,
                    })
                }
            }
        }
    }
}

imports! {
    vkCreateInstance: PFN_vkCreateInstance,
    vkEnumeratePhysicalDevices: PFN_vkEnumeratePhysicalDevices,
    vkGetPhysicalDeviceQueueFamilyProperties: PFN_vkGetPhysicalDeviceQueueFamilyProperties,
    vkGetPhysicalDeviceMemoryProperties: PFN_vkGetPhysicalDeviceMemoryProperties,
    vkCreateDevice: PFN_vkCreateDevice,
    vkGetDeviceQueue: PFN_vkGetDeviceQueue,
    vkCreateBuffer: PFN_vkCreateBuffer,
    vkGetBufferMemoryRequirements: PFN_vkGetBufferMemoryRequirements,
    vkAllocateMemory: PFN_vkAllocateMemory,
    vkBindBufferMemory: PFN_vkBindBufferMemory,
    vkMapMemory: PFN_vkMapMemory,
    vkUnmapMemory: PFN_vkUnmapMemory,
    vkCreateCommandPool: PFN_vkCreateCommandPool,
    vkAllocateCommandBuffers: PFN_vkAllocateCommandBuffers,
    vkBeginCommandBuffer: PFN_vkBeginCommandBuffer,
    vkCmdPipelineBarrier: PFN_vkCmdPipelineBarrier,
    vkCreateShaderModule: PFN_vkCreateShaderModule,
    vkCreateDescriptorSetLayout: PFN_vkCreateDescriptorSetLayout,
    vkCreateDescriptorPool: PFN_vkCreateDescriptorPool,
    vkAllocateDescriptorSets: PFN_vkAllocateDescriptorSets,
    vkUpdateDescriptorSets: PFN_vkUpdateDescriptorSets,
    vkCreatePipelineLayout: PFN_vkCreatePipelineLayout,
    vkCreateComputePipelines: PFN_vkCreateComputePipelines,
    vkCmdBindPipeline: PFN_vkCmdBindPipeline,
    vkCmdBindDescriptorSets: PFN_vkCmdBindDescriptorSets,
    vkCmdPushConstants: PFN_vkCmdPushConstants,
    vkCmdDispatch: PFN_vkCmdDispatch,
    vkDestroyPipeline: PFN_vkDestroyPipeline,
    vkDestroyPipelineLayout: PFN_vkDestroyPipelineLayout,
    vkDestroyDescriptorPool: PFN_vkDestroyDescriptorPool,
    vkDestroyDescriptorSetLayout: PFN_vkDestroyDescriptorSetLayout,
    vkDestroyShaderModule: PFN_vkDestroyShaderModule,
    vkEndCommandBuffer: PFN_vkEndCommandBuffer,
    vkQueueSubmit: PFN_vkQueueSubmit,
    vkQueueWaitIdle: PFN_vkQueueWaitIdle,
    vkDestroyCommandPool: PFN_vkDestroyCommandPool,
    vkDestroyBuffer: PFN_vkDestroyBuffer,
    vkFreeMemory: PFN_vkFreeMemory,
    vkDestroyDevice: PFN_vkDestroyDevice,
    vkDestroyInstance: PFN_vkDestroyInstance,
}

fn check(name: &str, code: vk::Result) -> Result<()> {
    if code != vk::Result::SUCCESS {
        return Err(format!("{name}: VkResult {}", code.as_raw()));
    }
    Ok(())
}

fn acquire<T: Handle + Default + Copy>(
    name: &str,
    f: impl FnOnce(*mut T) -> vk::Result,
) -> Result<T> {
    let mut handle = T::default();
    check(name, f(&mut handle))?;
    if handle.is_null() {
        return Err(format!("{name}: null handle"));
    }
    Ok(handle)
}

#[derive(Default)]
struct Objects {
    mode: Mode,
    instance: vk::Instance,
    device: vk::Device,
    buffers: [vk::Buffer; 3],
    memory: [vk::DeviceMemory; 3],
    shader: vk::ShaderModule,
    set_layout: vk::DescriptorSetLayout,
    descriptors: vk::DescriptorPool,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    pool: vk::CommandPool,
    pending: bool,
}

impl Objects {
    fn map(&self, v: &Api, i: usize, data: &mut [u32], upload: bool) -> Result<()> {
        if !self.mode.valid_copy(i, data.len(), upload) || self.pending {
            return Err("unexpected mapping size or pending work".into());
        }
        let memory = self.memory[i];
        let mut ptr = null_mut();
        // SAFETY: a dedicated coherent allocation bound at offset zero. All
        // maps are scoped before submission or after the completion wait.
        unsafe {
            check(
                "vkMapMemory",
                (v.vkMapMemory)(
                    self.device,
                    memory,
                    0,
                    vk::WHOLE_SIZE,
                    vk::MemoryMapFlags::empty(),
                    &mut ptr,
                ),
            )?;

            if !ptr.is_null() {
                let n = std::mem::size_of_val(data);
                if upload {
                    std::ptr::copy_nonoverlapping(data.as_ptr().cast::<u8>(), ptr.cast(), n);
                } else {
                    std::ptr::copy_nonoverlapping(ptr.cast::<u8>(), data.as_mut_ptr().cast(), n);
                }
            }
            (v.vkUnmapMemory)(self.device, memory);
            if ptr.is_null() {
                return Err("vkMapMemory returned null".into());
            }
        }
        Ok(())
    }

    fn open(&mut self, v: &Api) -> Result<(vk::Queue, u32)> {
        // SAFETY: pointers to create infos and command arrays are borrowed
        // only for each call. Commit output handles after confirmed success.
        unsafe {
            let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
            let info = vk::InstanceCreateInfo::default().application_info(&app);
            self.instance = acquire("vkCreateInstance", |h| {
                (v.vkCreateInstance)(&info, null(), h)
            })?;
            let mut count = 0;
            let mut gpu = vk::PhysicalDevice::null();
            for out in [null_mut(), &mut gpu as *mut _] {
                check(
                    "vkEnumeratePhysicalDevices",
                    (v.vkEnumeratePhysicalDevices)(self.instance, &mut count, out),
                )?;
                if count != 1 {
                    return Err(format!("expected one physical device, got {count}"));
                }
            }
            if gpu.is_null() {
                return Err("null physical device".into());
            }
            let mut n = 0;
            (v.vkGetPhysicalDeviceQueueFamilyProperties)(gpu, &mut n, null_mut());
            if !(1..=256).contains(&n) {
                return Err("invalid queue family count".into());
            }
            let mut families = vec![vk::QueueFamilyProperties::default(); n as usize];
            (v.vkGetPhysicalDeviceQueueFamilyProperties)(gpu, &mut n, families.as_mut_ptr());
            let family = families
                .iter()
                .take(n as usize)
                .position(|p| p.queue_count > 0 && p.queue_flags.contains(vk::QueueFlags::COMPUTE))
                .ok_or("no compute queue")? as u32;
            let mut props = vk::PhysicalDeviceMemoryProperties::default();
            (v.vkGetPhysicalDeviceMemoryProperties)(gpu, &mut props);
            let queues = [vk::DeviceQueueCreateInfo::default()
                .queue_family_index(family)
                .queue_priorities(&[1.0])];
            let info = vk::DeviceCreateInfo::default().queue_create_infos(&queues);
            self.device = acquire("vkCreateDevice", |h| {
                (v.vkCreateDevice)(gpu, &info, null(), h)
            })?;
            let d = self.device;
            let mut queue = vk::Queue::null();
            (v.vkGetDeviceQueue)(d, family, 0, &mut queue);
            if queue.is_null() {
                return Err("vkGetDeviceQueue returned null".into());
            }

            let host =
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
            for (i, words) in self.mode.words().into_iter().enumerate() {
                let bytes = (words * 4) as u64;
                let buffer_info = vk::BufferCreateInfo::default()
                    .size(bytes)
                    .usage(vk::BufferUsageFlags::STORAGE_BUFFER)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE);
                let b = acquire("vkCreateBuffer", |h| {
                    (v.vkCreateBuffer)(d, &buffer_info, null(), h)
                })?;
                self.buffers[i] = b;
                let mut req = vk::MemoryRequirements::default();
                (v.vkGetBufferMemoryRequirements)(d, b, &mut req);
                if !(bytes..=1 << 20).contains(&req.size) || !req.alignment.is_power_of_two() {
                    return Err("unexpected Vulkan allocation requirements".into());
                }
                let ty = props
                    .memory_types
                    .iter()
                    .take(props.memory_type_count as usize)
                    .enumerate()
                    .find(|(j, m)| {
                        req.memory_type_bits & (1 << j) != 0
                            && m.property_flags.contains(host)
                            && m.heap_index < props.memory_heap_count
                            && props
                                .memory_heaps
                                .get(m.heap_index as usize)
                                .is_some_and(|heap| heap.size >= req.size)
                    })
                    .ok_or("no coherent host memory")?
                    .0 as u32;
                let alloc = vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(ty);
                self.memory[i] = acquire("vkAllocateMemory", |h| {
                    (v.vkAllocateMemory)(d, &alloc, null(), h)
                })?;
                check(
                    "vkBindBufferMemory",
                    (v.vkBindBufferMemory)(d, b, self.memory[i], 0),
                )?;
            }

            Ok((queue, family))
        }
    }

    fn prepare(&mut self, v: &Api) -> Result<vk::DescriptorSet> {
        let d = self.device;
        let compute = vk::ShaderStageFlags::COMPUTE;
        let storage = vk::DescriptorType::STORAGE_BUFFER;
        let (_, local_x, shader) = self.mode.profile();
        let code = shader
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_le_bytes)
            .collect::<Vec<_>>();
        // SAFETY: every descriptor covers its own bound allocation. All
        // pointers into local backing arrays remain live through their call.
        unsafe {
            let shader = vk::ShaderModuleCreateInfo::default().code(&code);
            self.shader = acquire("vkCreateShaderModule", |h| {
                (v.vkCreateShaderModule)(d, &shader, null(), h)
            })?;
            let bindings = [0, 1, 2].map(|i| {
                vk::DescriptorSetLayoutBinding::default()
                    .binding(i)
                    .descriptor_count(1)
                    .descriptor_type(storage)
                    .stage_flags(compute)
            });
            let layout = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
            self.set_layout = acquire("vkCreateDescriptorSetLayout", |h| {
                (v.vkCreateDescriptorSetLayout)(d, &layout, null(), h)
            })?;
            let sizes = [vk::DescriptorPoolSize::default()
                .ty(storage)
                .descriptor_count(3)];
            let pool = vk::DescriptorPoolCreateInfo::default()
                .max_sets(1)
                .pool_sizes(&sizes);
            self.descriptors = acquire("vkCreateDescriptorPool", |h| {
                (v.vkCreateDescriptorPool)(d, &pool, null(), h)
            })?;
            let layouts = [self.set_layout];
            let alloc = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(self.descriptors)
                .set_layouts(&layouts);
            let set = acquire("vkAllocateDescriptorSets", |h| {
                (v.vkAllocateDescriptorSets)(d, &alloc, h)
            })?;
            let infos = self.buffers.map(|buffer| {
                [vk::DescriptorBufferInfo::default()
                    .buffer(buffer)
                    .range(vk::WHOLE_SIZE)]
            });
            let writes = [0, 1, 2].map(|i| {
                vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .dst_binding(i as u32)
                    .descriptor_type(storage)
                    .buffer_info(&infos[i])
            });
            (v.vkUpdateDescriptorSets)(d, 3, writes.as_ptr(), 0, null());

            let push = [vk::PushConstantRange::default()
                .stage_flags(compute)
                .size(4)];
            let layout = vk::PipelineLayoutCreateInfo::default()
                .set_layouts(&layouts)
                .push_constant_ranges(&push);
            self.layout = acquire("vkCreatePipelineLayout", |h| {
                (v.vkCreatePipelineLayout)(d, &layout, null(), h)
            })?;
            let entries = [vk::SpecializationMapEntry::default().constant_id(0).size(4)];
            let bytes = local_x.to_ne_bytes();
            let specialization = vk::SpecializationInfo::default()
                .map_entries(&entries)
                .data(&bytes);
            let stage = vk::PipelineShaderStageCreateInfo::default()
                .stage(compute)
                .module(self.shader)
                .name(c"main")
                .specialization_info(&specialization);
            let pipeline = vk::ComputePipelineCreateInfo::default()
                .stage(stage)
                .layout(self.layout);
            self.pipeline = acquire("vkCreateComputePipelines", |h| {
                (v.vkCreateComputePipelines)(d, vk::PipelineCache::null(), 1, &pipeline, null(), h)
            })?;
            Ok(set)
        }
    }

    fn record(
        &mut self,
        v: &Api,
        family: u32,
        set: vk::DescriptorSet,
    ) -> Result<vk::CommandBuffer> {
        let d = self.device;
        // SAFETY: primary command buffer, compatible descriptors and pipeline,
        // with a four-byte push constant matching the shader's word count.
        unsafe {
            let pool_info = vk::CommandPoolCreateInfo::default().queue_family_index(family);
            self.pool = acquire("vkCreateCommandPool", |h| {
                (v.vkCreateCommandPool)(d, &pool_info, null(), h)
            })?;
            let cmd_info = vk::CommandBufferAllocateInfo::default()
                .command_pool(self.pool)
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_buffer_count(1);
            let cmd = acquire("vkAllocateCommandBuffers", |h| {
                (v.vkAllocateCommandBuffers)(d, &cmd_info, h)
            })?;

            let begin = vk::CommandBufferBeginInfo::default();
            check(
                "vkBeginCommandBuffer",
                (v.vkBeginCommandBuffer)(cmd, &begin),
            )?;
            let barrier = |from, to, src, dst| {
                let dep = vk::MemoryBarrier::default()
                    .src_access_mask(src)
                    .dst_access_mask(dst);
                (v.vkCmdPipelineBarrier)(
                    cmd,
                    from,
                    to,
                    vk::DependencyFlags::empty(),
                    1,
                    &dep,
                    0,
                    null(),
                    0,
                    null(),
                );
            };
            let host = vk::PipelineStageFlags::HOST;
            let compute = vk::PipelineStageFlags::COMPUTE_SHADER;
            barrier(
                host,
                compute,
                vk::AccessFlags::HOST_WRITE,
                vk::AccessFlags::SHADER_READ,
            );
            let point = vk::PipelineBindPoint::COMPUTE;
            (v.vkCmdBindPipeline)(cmd, point, self.pipeline);
            (v.vkCmdBindDescriptorSets)(cmd, point, self.layout, 0, 1, &set, 0, null());
            let (words, local_x, _) = self.mode.profile();
            let n = words as u32;
            (v.vkCmdPushConstants)(
                cmd,
                self.layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                4,
                std::ptr::from_ref(&n).cast(),
            );
            (v.vkCmdDispatch)(cmd, n.div_ceil(local_x), 1, 1);
            barrier(
                compute,
                host,
                vk::AccessFlags::SHADER_WRITE,
                vk::AccessFlags::HOST_READ,
            );
            check("vkEndCommandBuffer", (v.vkEndCommandBuffer)(cmd))?;
            Ok(cmd)
        }
    }

    fn submit(&mut self, v: &Api, queue: vk::Queue, submit: &vk::SubmitInfo<'_>) -> Result<()> {
        // SAFETY: recorded without ONE_TIME_SUBMIT and never resubmitted
        // until the previous queue wait and unmapping are complete.
        unsafe {
            self.pending = true;
            check(
                "vkQueueSubmit",
                (v.vkQueueSubmit)(queue, 1, submit, vk::Fence::null()),
            )?;
            check("vkQueueWaitIdle", (v.vkQueueWaitIdle)(queue))?;
            self.pending = false;
        }
        Ok(())
    }

    fn run(&mut self, v: &Api) -> Result<Report> {
        let (queue, family) = self.open(v)?;
        let set = self.prepare(v)?;
        let cmd = self.record(v, family, set)?;
        let commands = [cmd];
        let submit = vk::SubmitInfo::default().command_buffers(&commands);

        type Checker = fn(&[u32]) -> Result<()>;
        let case: Option<(_, Checker)> = match self.mode {
            Mode::Cfx => Some((cfx_input(), check_cfx)),
            Mode::Pearl => Some((pearl_input(), check_pearl)),
            Mode::Stream(n) => {
                return stream::measure(self, v, queue, &submit, n).map(Report::Stream);
            }
            Mode::Pow | Mode::Range => None,
        };
        if let Some(((mut table, mut input), verify)) = case {
            let mut out = vec![u32::MAX; input.len()];
            self.map(v, 2, &mut table, true)?;
            self.map(v, 1, &mut out, true)?;
            self.map(v, 0, &mut input, true)?;
            self.submit(v, queue, &submit)?;
            self.map(v, 1, &mut out, false)?;
            // SAFETY: surface deferred readback errors before release.
            unsafe {
                check("vkQueueWaitIdle after readback", (v.vkQueueWaitIdle)(queue))?;
            }
            verify(&out)?;
            return Ok(Report::Stage);
        }

        let header = std::array::from_fn(|i| (i as u8).wrapping_mul(29).wrapping_add(7));
        let range = matches!(self.mode, Mode::Range);
        let mut table = job(&header);
        let mut out = vec![u32::MAX; N];
        self.map(v, 2, &mut table, true)?;
        self.map(v, 1, &mut out, true)?;
        if range {
            // Keep a full binding and map WHOLE_SIZE on either provider.
            // During timing, the application writes just four bytes per map.
            self.map(v, 0, &mut vec![0x5555_5555; N], true)?;
        }
        // Do the CPU work once, before the warm-up, to keep measured submits
        // back to back. The device sees the same table for all six batches.
        let mut cases = (0..=REPS)
            .map(|round| {
                let first = (round * COUNT) as u32;
                let bases = if range {
                    vec![first]
                } else {
                    (0..N).map(|i| first + (i * PACK) as u32).collect()
                };
                Ok((bases, masks(&header, first)?))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut samples = Samples::default();
        for (round, (bases, expected)) in cases.iter_mut().enumerate() {
            let start = Instant::now();
            self.map(v, 0, bases, true)?;
            let dispatch = Instant::now();
            self.submit(v, queue, &submit)?;
            let submit_ns = dispatch.elapsed().as_nanos() as u64;
            self.map(v, 1, &mut out, false)?;
            let full_ns = start.elapsed().as_nanos() as u64;
            if round > 0 {
                samples.full[round - 1] = full_ns;
                samples.submit[round - 1] = submit_ns;
            }
            if let Some(i) = out.iter().zip(expected.iter()).position(|(a, b)| a != b) {
                return Err(format!(
                    "round {round}, nonce {}: mask {:#x} != {:#x}",
                    bases[0] + (i * PACK) as u32,
                    out[i],
                    expected[i]
                ));
            }
            samples.hits += out.iter().map(|bits| bits.count_ones()).sum::<u32>();
        }
        if range {
            self.check_range(v, queue, &submit, header)?;
        }
        // SAFETY: the queue remains live. Surface deferred unmap errors.
        unsafe {
            check("vkQueueWaitIdle after readback", (v.vkQueueWaitIdle)(queue))?;
        }
        if samples.hits != 6142 || samples.full.contains(&0) || samples.submit.contains(&0) {
            return Err(format!(
                "unexpected hit count ({}) or zero duration",
                samples.hits
            ));
        }
        Ok(Report::Pow(samples))
    }

    // Untimed checks reuse the original pipeline, descriptors and command.
    fn check_range(
        &mut self,
        v: &Api,
        queue: vk::Queue,
        submit: &vk::SubmitInfo<'_>,
        mut header: [u8; 76],
    ) -> Result<()> {
        let mut source = vec![0; N];
        self.map(v, 0, &mut source, false)?;
        if source[0] != (COUNT * REPS) as u32 || source[1..].iter().any(|&x| x != 0x5555_5555) {
            return Err("four-byte update damaged the source buffer".into());
        }
        let last = u32::MAX - (COUNT - 1) as u32;
        let original = masks(&header, last)?;
        header[6] ^= 0x5d;
        header[75] ^= 0x5d;
        let changed = masks(&header, last)?;
        if original == changed {
            return Err("job change lacks a distinguishing mask".into());
        }
        let mut out = vec![0; N];
        for (pass, expected) in [&original, &original, &changed].into_iter().enumerate() {
            match pass {
                0 => self.map(v, 0, &mut [last], true)?,
                1 => {
                    source[0] = last;
                    source[1..].fill(0xaaaa_aaaa);
                    self.map(v, 0, &mut source, true)?;
                }
                _ => self.map(v, 2, &mut job(&header), true)?,
            }
            out.fill(u32::MAX);
            self.map(v, 1, &mut out, true)?;
            self.submit(v, queue, submit)?;
            self.map(v, 1, &mut out, false)?;
            if &out != expected {
                return Err(format!("range mask mismatch on boundary pass {pass}"));
            }
        }
        Ok(())
    }

    fn release(self, v: &Api) {
        // SAFETY: only successfully acquired objects, with no pending use.
        unsafe {
            let d = self.device;
            if !self.pool.is_null() {
                (v.vkDestroyCommandPool)(d, self.pool, null());
            }
            if !self.pipeline.is_null() {
                (v.vkDestroyPipeline)(d, self.pipeline, null());
            }
            if !self.layout.is_null() {
                (v.vkDestroyPipelineLayout)(d, self.layout, null());
            }
            if !self.descriptors.is_null() {
                (v.vkDestroyDescriptorPool)(d, self.descriptors, null());
            }
            if !self.set_layout.is_null() {
                (v.vkDestroyDescriptorSetLayout)(d, self.set_layout, null());
            }
            if !self.shader.is_null() {
                (v.vkDestroyShaderModule)(d, self.shader, null());
            }
            for b in self.buffers {
                if !b.is_null() {
                    (v.vkDestroyBuffer)(d, b, null());
                }
            }
            for m in self.memory {
                if !m.is_null() {
                    (v.vkFreeMemory)(d, m, null());
                }
            }
            if !d.is_null() {
                (v.vkDestroyDevice)(d, null());
            }
            if !self.instance.is_null() {
                (v.vkDestroyInstance)(self.instance, null());
            }
        }
    }
}

enum Report {
    Stage,
    Stream(String),
    Pow(Samples),
}

#[derive(Default)]
struct Samples {
    hits: u32,
    full: [u64; REPS],
    submit: [u64; REPS],
}

fn median(mut ns: [u64; REPS]) -> f64 {
    ns.sort_unstable();
    ns[REPS / 2] as f64 / 1000.0
}

fn main() -> Result<()> {
    let (lib, software, mode) = load()?;
    if let Some(route) = env::var_os("GCL_TRANSPORT") {
        let expected = match route.to_str() {
            Some("system-vulkan") if !software => 1,
            Some("gcl-kmd") if !software => 2,
            _ => return Err("explicit transport requires gcl_compat and a GPU transport".into()),
        };
        // SAFETY: diagnostic ABI. With explicit selection, an older DLL
        // that would ignore GCL_TRANSPORT cannot perform any submission.
        let actual = unsafe {
            lib.get::<unsafe extern "system" fn() -> u32>(b"gclTransportV1\0")
                .map_err(|_| "explicit transport requires gclTransportV1")?()
        };
        if expected != actual {
            return Err(format!(
                "requested transport unavailable or mismatched (actual={actual})"
            ));
        }
    }
    let api = Api::load(lib)?;
    let mut objects = Objects {
        mode,
        ..Default::default()
    };
    let result = objects.run(&api);
    if objects.pending {
        // A failed wait does not prove the resources are idle. This is a
        // one-shot client, so retain the device and loader until process exit.
        std::mem::forget(api);
    } else {
        objects.release(&api);
    }

    let provider = if software { "lavapipe" } else { "gcl_compat" };
    let samples = match result? {
        Report::Pow(s) => s,
        Report::Stream(summary) => {
            println!("PASS stream provider={provider} {summary}");
            return Ok(());
        }
        Report::Stage => {
            let summary = match mode {
                Mode::Cfx => {
                    "algo=cfx stage=multi_eval nonces=32 evaluations=1024 base=0123456789abcde0"
                }
                Mode::Pearl => "algo=pearl-v3 stage=sparse_words synthetic=true tile=12x16 k=65536",
                _ => return Err("missing samples".into()),
            };
            println!(
                "PASS vk_compute provider={provider} {summary} group=64 verified_words={}",
                mode.profile().0
            );
            return Ok(());
        }
    };
    let full = median(samples.full);
    let submit = median(samples.submit);
    let variant = if matches!(mode, Mode::Range) {
        " mode=range input_bytes=4 poisoned_tails=2 headers=2 last=u32_max extra_dispatches=3"
    } else {
        ""
    };
    println!(
        "PASS vk_compute provider={provider}{variant} pack={PACK} nonces={} hits={} median_us={full:.1} MH_s={:.3} submit_wait_us={submit:.1} submit_wait_MH_s={:.3} warmup=1 repeats={REPS} verified_masks={} samples_ns={:?} submit_wait_ns={:?}",
        COUNT * (REPS + 1),
        samples.hits,
        COUNT as f64 / full,
        COUNT as f64 / submit,
        N * (REPS + 1),
        samples.full,
        samples.submit
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_keeps_full_bindings_and_only_shortens_source_writes() {
        assert_eq!(Mode::Pow.words(), Mode::Range.words());
        assert!(Mode::Range.valid_copy(0, 1, true));
        assert!(!Mode::Pow.valid_copy(0, 1, true));
        assert!(!Mode::Range.valid_copy(0, 1, false));
        assert!(!Mode::Range.valid_copy(0, 2, true));
        assert!(!Mode::Range.valid_copy(1, 1, true));
        assert!(!Mode::Range.valid_copy(2, 1, true));
        assert!(Mode::Range.valid_copy(0, N, true));
        assert!(Mode::Range.valid_copy(1, N, false));
    }

    #[test]
    fn wraps_fail_before_hashing() {
        assert!(masks(&[0; 76], u32::MAX - COUNT as u32 + 2).is_err());
    }
}
