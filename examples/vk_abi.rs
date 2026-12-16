//! Independent Vulkan 1.0 transfer client. The only imports from ash are
//! Vulkan ABI types. Resolve every entry point from the chosen file up front.
use ash::vk::{self, Handle};
use libloading::Library;
use std::{
    env,
    path::PathBuf,
    ptr::{null, null_mut},
};

type Result<T> = std::result::Result<T, String>;
const WORDS: usize = 2048;
const BYTES: u64 = (WORDS * 4) as u64;
const SRC: usize = (4096 - 128) / 4;
const DST: usize = (4096 - 192) / 4;
const LEN: usize = 3200 / 4;

fn load() -> Result<(Library, bool)> {
    let mut args = env::args_os().skip(1);
    let path = PathBuf::from(args.next().ok_or("usage: vk_abi <absolute library path>")?);
    if !path.is_absolute() || args.next().is_some() {
        return Err("usage: vk_abi <absolute library path>".into());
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
    Ok((lib.map_err(|e| e.to_string())?, software))
}

macro_rules! imports {
    ($($name:ident : $ty:ident),* $(,)?) => {
        #[allow(non_snake_case)]
        struct Api {
            $($name: vk::$ty,)*
            barrier: Option<vk::PFN_vkCmdPipelineBarrier>,
            _lib: Library,
        }
        impl Api {
            fn load(lib: Library, software: bool) -> Result<Self> {
                // SAFETY: paired names and Vulkan PFN types; keep the DLL alive.
                unsafe {
                    Ok(Self {
                        $($name: *lib.get(concat!(stringify!($name), "\0").as_bytes())
                            .map_err(|e|format!("{}: {e}", stringify!($name)))?,)*
                        barrier: if software {
                            Some(*lib.get(b"vkCmdPipelineBarrier\0").map_err(|e|e.to_string())?)
                        } else { None },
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
    vkCmdCopyBuffer: PFN_vkCmdCopyBuffer,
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
    instance: vk::Instance,
    device: vk::Device,
    buffers: [vk::Buffer; 2],
    memory: [vk::DeviceMemory; 2],
    pool: vk::CommandPool,
    pending: bool,
}

impl Objects {
    fn map(&self, v: &Api, i: usize, expected: &[u32; WORDS], upload: bool) -> Result<()> {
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
            let mut readback = [0u32; WORDS];
            if !ptr.is_null() {
                if upload {
                    std::ptr::copy_nonoverlapping(
                        expected.as_ptr().cast::<u8>(),
                        ptr.cast(),
                        BYTES as usize,
                    );
                } else {
                    std::ptr::copy_nonoverlapping(
                        ptr.cast::<u8>(),
                        readback.as_mut_ptr().cast(),
                        BYTES as usize,
                    );
                }
            }
            (v.vkUnmapMemory)(self.device, memory);
            if ptr.is_null() {
                return Err("vkMapMemory returned null".into());
            }
            if !upload && let Some(j) = readback.iter().zip(expected).position(|(a, b)| a != b) {
                return Err(format!(
                    "buffer {i}, word {j}: {:08x} != {:08x}",
                    readback[j], expected[j]
                ));
            }
        }
        Ok(())
    }

    fn run(&mut self, v: &Api) -> Result<()> {
        // SAFETY: pointers to create infos and command arrays are borrowed
        // only for each call. Commit output handles after confirmed success.
        unsafe {
            self.instance = acquire("vkCreateInstance", |h| {
                (v.vkCreateInstance)(&vk::InstanceCreateInfo::default(), null(), h)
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
                .position(|p| p.queue_count > 0 && p.queue_flags.contains(vk::QueueFlags::TRANSFER))
                .ok_or("no transfer queue")? as u32;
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
            let buffer_info = vk::BufferCreateInfo::default()
                .size(BYTES)
                .usage(vk::BufferUsageFlags::TRANSFER_SRC | vk::BufferUsageFlags::TRANSFER_DST)
                .sharing_mode(vk::SharingMode::EXCLUSIVE);
            let host =
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
            for i in 0..2 {
                let b = acquire("vkCreateBuffer", |h| {
                    (v.vkCreateBuffer)(d, &buffer_info, null(), h)
                })?;
                self.buffers[i] = b;
                let mut req = vk::MemoryRequirements::default();
                (v.vkGetBufferMemoryRequirements)(d, b, &mut req);
                if !(BYTES..=1 << 20).contains(&req.size) || !req.alignment.is_power_of_two() {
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
            let source =
                std::array::from_fn(|i| (i as u32).wrapping_mul(0x9e37_79b9) ^ 0x645a_1c20);
            let mut target = [0; WORDS];
            self.map(v, 0, &source, true)?;
            self.map(v, 1, &target, true)?;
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
            let begin = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            check(
                "vkBeginCommandBuffer",
                (v.vkBeginCommandBuffer)(cmd, &begin),
            )?;
            let region = vk::BufferCopy {
                src_offset: (SRC * 4) as u64,
                dst_offset: (DST * 4) as u64,
                size: (LEN * 4) as u64,
            };
            (v.vkCmdCopyBuffer)(cmd, self.buffers[0], self.buffers[1], 1, &region);
            if let Some(barrier) = v.barrier {
                // Native software Vulkan needs the transfer->host dependency.
                // gcl_compat inserts this internally on its synchronous path.
                let dep = vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::HOST_READ);
                barrier(
                    cmd,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::HOST,
                    vk::DependencyFlags::empty(),
                    1,
                    &dep,
                    0,
                    null(),
                    0,
                    null(),
                );
            }
            check("vkEndCommandBuffer", (v.vkEndCommandBuffer)(cmd))?;
            let cmds = [cmd];
            let submit = vk::SubmitInfo::default().command_buffers(&cmds);
            check(
                "vkQueueSubmit",
                (v.vkQueueSubmit)(queue, 1, &submit, vk::Fence::null()),
            )?;
            self.pending = true;
            check("vkQueueWaitIdle", (v.vkQueueWaitIdle)(queue))?;
            self.pending = false;
            target[DST..DST + LEN].copy_from_slice(&source[SRC..SRC + LEN]);
            self.map(v, 0, &source, false)?;
            self.map(v, 1, &target, false)?;
            // Unmap is void. Surface any deferred provider error before PASS.
            check("vkQueueWaitIdle after readback", (v.vkQueueWaitIdle)(queue))
        }
    }

    fn release(self, v: &Api) {
        // SAFETY: only successfully acquired objects, with no pending use.
        unsafe {
            let d = self.device;
            if !self.pool.is_null() {
                (v.vkDestroyCommandPool)(d, self.pool, null());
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

fn main() -> Result<()> {
    let (lib, software) = load()?;
    let api = Api::load(lib, software)?;
    let mut objects = Objects::default();
    let result = objects.run(&api);
    if objects.pending {
        // A failed wait does not prove the resources are idle. This is a
        // one-shot client, so retain the device and loader until process exit.
        std::mem::forget(api);
    } else {
        objects.release(&api);
    }
    result?;
    let path = if software { "lavapipe" } else { "gcl_compat" };
    println!(
        "PASS vk_abi provider={path} copied_bytes={} verified_bytes={} guard_bytes={}",
        LEN * 4,
        2 * BYTES,
        (WORDS - LEN) * 4
    );
    Ok(())
}
