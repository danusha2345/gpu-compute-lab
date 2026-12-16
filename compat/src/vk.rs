//! Direct-link x64 Vulkan subset (1.0 transfer, 1.1 compute). One logical
//! device, queue, pool and primary command buffer. Not a loader or ICD.
//! Coherent host access covers whole allocations, only between map/unmap.
#![allow(non_snake_case)]

use crate::Transport;
use ash::vk::{self as v, Handle};
use std::{
    collections::HashMap,
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

type Vk<T> = Result<T, v::Result>;
type Alloc<'a> = *const v::AllocationCallbacks<'a>;
const BAD: v::Result = v::Result::ERROR_INITIALIZATION_FAILED;
const UNSUPPORTED: v::Result = v::Result::ERROR_FEATURE_NOT_PRESENT;
const LOST: v::Result = v::Result::ERROR_DEVICE_LOST;
const MAP_FAILED: v::Result = v::Result::ERROR_MEMORY_MAP_FAILED;
const LIMIT: u64 = 64 << 20;
const HEAP: u64 = 2 * LIMIT;
static NEXT: AtomicU64 = AtomicU64::new(0x4743_5600);
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);

fn token<T: Handle>() -> Vk<T> {
    NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |x| x.checked_add(1))
        .map(T::from_raw)
        .map_err(|_| v::Result::ERROR_TOO_MANY_OBJECTS)
}

fn require(ok: bool) -> Vk<()> {
    if ok { Ok(()) } else { Err(UNSUPPORTED) }
}

fn valid<T: Handle + PartialEq>(got: T, expected: T) -> Vk<()> {
    if got == expected && got.as_raw() != 0 {
        Ok(())
    } else {
        Err(BAD)
    }
}

#[derive(Clone, Copy)]
struct Buffer {
    bytes: u64,
    usage: v::BufferUsageFlags,
    memory: v::DeviceMemory,
}
struct Allocation {
    bytes: u64,
    id: u64,
    mapping: Option<Mapping>,
    snapshot: Snapshot,
}

enum Mapping {
    Shared,
    Staged(Vec<u8>),
}

impl Allocation {
    fn release(self, gpu: &mut Transport) -> Vk<()> {
        if matches!(self.mapping, Some(Mapping::Shared)) {
            gpu.unmap_shared(self.id).map_err(|_| LOST)?;
        }
        gpu.free(self.id).map_err(|_| LOST)
    }
}

// Each allocation belongs exclusively to this frontend. A snapshot is
// separate from the client's mutable mapping and covers the entire buffer.
// Extra storage stays below 1 MiB per buffer and at most HEAP in aggregate.
const CACHE_LIMIT: usize = 1 << 20;
enum Snapshot {
    Shared, // Direct mapping of the GPU storage.
    Zero,   // Transport::alloc completes a zero fill before returning.
    Known(Vec<u8>),
    Unknown,
}

impl Snapshot {
    fn capture(data: &[u8]) -> Self {
        let mut copy = Vec::new();
        if data.len() >= CACHE_LIMIT || copy.try_reserve_exact(data.len()).is_err() {
            return Self::Unknown;
        }
        copy.extend_from_slice(data);
        Self::Known(copy)
    }

    fn load(&mut self, data: &mut [u8], read: impl FnOnce(&mut [u8]) -> Vk<()>) -> Vk<()> {
        match self {
            Self::Shared => return Err(MAP_FAILED),
            Self::Zero => data.fill(0),
            Self::Known(saved) => data.copy_from_slice(saved),
            Self::Unknown => {
                read(data)?;
                *self = Self::capture(data);
            }
        }
        Ok(())
    }

    fn upload(&mut self, data: &[u8], write: impl FnOnce(&[u8]) -> Vk<()>) -> Vk<()> {
        // The mapping still covers the whole allocation. A one-word update
        // is safe only if every remaining byte matches known device contents.
        let prefix_only = match self {
            Self::Shared => return Err(MAP_FAILED),
            Self::Zero if data.iter().all(|&byte| byte == 0) => return Ok(()),
            Self::Known(saved) if saved.as_slice() == data => return Ok(()),
            Self::Zero => data.len() > 4 && data[4..].iter().all(|&b| b == 0),
            Self::Known(saved) => data.len() > 4 && saved.get(4..) == Some(&data[4..]),
            Self::Unknown => false,
        };
        *self = Self::Unknown;
        write(if prefix_only { &data[..4] } else { data })?;
        *self = Self::capture(data);
        Ok(())
    }
}
#[derive(Clone, Copy)]
struct CopyOp {
    src: v::Buffer,
    dst: v::Buffer,
    region: v::BufferCopy,
}
#[derive(Clone, Copy, Default)]
enum Command {
    #[default]
    Empty,
    Copy(CopyOp),
    Compute(compute::Recording),
}
#[derive(Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Initial,
    Recording,
    Executable,
    Spent,
}

#[derive(Default)]
struct State {
    instance: v::Instance,
    vulkan11: bool,
    physical: v::PhysicalDevice,
    device: v::Device,
    queue: v::Queue,
    pool: v::CommandPool,
    cmd: v::CommandBuffer,
    phase: Phase,
    once: bool,
    op: Command,
    compute: compute::Compute,
    buffers: HashMap<v::Buffer, Buffer>,
    memory: HashMap<v::DeviceMemory, Allocation>,
    arena: Option<crate::Shared>,
    fault: Option<v::Result>,
}

impl State {
    fn ready(&self) -> Vk<()> {
        if let Some(e) = self.fault {
            return Err(e);
        }
        crate::selected().map(|_| ()).map_err(|_| LOST)
    }

    fn gpu<T>(&self, f: impl FnOnce(&mut Transport) -> Result<T, String>) -> Vk<T> {
        self.ready()?;
        let mut a = self.arena.as_ref().ok_or(BAD)?.lock().map_err(|_| LOST)?;
        f(&mut a).map_err(|_| LOST)
    }

    // Even a host-only hit must observe PCI changes and a failed shared
    // arena. synchronize only checks state because submissions are blocking.
    fn host_access(
        &mut self,
        m: v::DeviceMemory,
        f: impl FnOnce(&mut Allocation, &mut Transport) -> Vk<()>,
    ) -> Vk<()> {
        self.ready()?;
        let mut a = self.arena.as_ref().ok_or(BAD)?.lock().map_err(|_| LOST)?;
        a.synchronize().map_err(|_| LOST)?;
        f(self.memory.get_mut(&m).ok_or(BAD)?, &mut a)
    }

    fn invalidate(&mut self, dst: v::Buffer) -> Vk<()> {
        let m = self.buffers.get(&dst).ok_or(BAD)?.memory;
        let snapshot = &mut self.memory.get_mut(&m).ok_or(BAD)?.snapshot;
        if !matches!(snapshot, Snapshot::Shared) {
            *snapshot = Snapshot::Unknown;
        }
        Ok(())
    }

    fn range(&self, buf: v::Buffer, usage: v::BufferUsageFlags, start: u64, len: u64) -> Vk<u64> {
        let b = self.buffers.get(&buf).ok_or(BAD)?;
        require(
            b.usage.contains(usage)
                && len != 0
                && (len | start) & 3 == 0
                && start.checked_add(len).is_some_and(|end| end <= b.bytes),
        )?;
        Ok(self.memory.get(&b.memory).ok_or(BAD)?.id)
    }

    fn validate_copy(&self, op: CopyOp) -> Vk<(u64, u64)> {
        let r = op.region;
        let a = self.range(
            op.src,
            v::BufferUsageFlags::TRANSFER_SRC,
            r.src_offset,
            r.size,
        )?;
        let b = self.range(
            op.dst,
            v::BufferUsageFlags::TRANSFER_DST,
            r.dst_offset,
            r.size,
        )?;
        require(a != b)?;
        Ok((a, b))
    }

    fn reset_pool(&mut self) {
        self.cmd = v::CommandBuffer::null();
        self.pool = v::CommandPool::null();
        self.phase = Phase::Initial;
        self.op = Command::Empty;
    }
}

// Void Vulkan calls cannot return an error. Retain a failed recording or
// upload and reject subsequent execution instead of reporting stale results.
fn run(is_void: bool, f: impl FnOnce(&mut State) -> Vk<()>) -> v::Result {
    catch_unwind(AssertUnwindSafe(|| {
        let mut state = STATE.lock().map_err(|_| LOST)?;
        let rc = f(&mut state);
        if is_void && let Err(e) = rc {
            state.fault = Some(e);
        }
        rc
    }))
    .unwrap_or(Err(LOST))
    .err()
    .unwrap_or(v::Result::SUCCESS)
}

// All callers provide the Vulkan argument lifetimes and C layout. Handle
// values are compared as tokens only. No foreign pointer is retained.
macro_rules! input {
    ($p:expr) => {{
        let p = $p;
        if p.is_null() {
            return Err(BAD);
        }
        // SAFETY: a live, initialized API input from the calling client.
        unsafe { p.read() }
    }};
}
macro_rules! output {
    ($p:expr, $value:expr) => {{
        let p = $p;
        if p.is_null() {
            return Err(BAD);
        }
        let value = $value;
        // SAFETY: caller provides a writable pointer of the stated type.
        unsafe { p.write(value) };
    }};
}
macro_rules! entry {
    ($name:ident($($arg:ident:$ty:ty),*) -> $ret:ty, $s:ident $body:block) => {
        /// # Safety
        /// Follow Vulkan argument lifetimes, array lengths and external
        /// synchronization. Pass only handles created by this library.
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name($($arg:$ty),*) -> $ret {
            run(false, |$s| $body)
        }
    };
    ($name:ident($($arg:ident:$ty:ty),*), $s:ident $body:block) => {
        /// # Safety
        /// Follow Vulkan argument lifetimes, array lengths and external
        /// synchronization. Pass only handles created by this library.
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name($($arg:$ty),*) {
            let _ = run(true, |$s| $body);
        }
    };
}

mod compute;

entry!(vkCreateInstance(p:*const v::InstanceCreateInfo<'_>, a:Alloc, out:*mut v::Instance) -> v::Result, s {
    let info = input!(p);
    require(info.s_type == v::StructureType::INSTANCE_CREATE_INFO && info.p_next.is_null()
        && info.flags.is_empty() && a.is_null() && !out.is_null() && s.instance.is_null())?;
    if info.enabled_layer_count != 0 { return Err(v::Result::ERROR_LAYER_NOT_PRESENT); }
    if info.enabled_extension_count != 0 { return Err(v::Result::ERROR_EXTENSION_NOT_PRESENT); }
    let mut vulkan11 = false;
    if !info.p_application_info.is_null() {
        let app = input!(info.p_application_info);
        require(app.s_type == v::StructureType::APPLICATION_INFO && app.p_next.is_null())?;
        if app.api_version != 0 && !(v::API_VERSION_1_0..v::API_VERSION_1_2).contains(&app.api_version) {
            return Err(v::Result::ERROR_INCOMPATIBLE_DRIVER);
        }
        vulkan11 = app.api_version >= v::API_VERSION_1_1;
    }
    let arena = crate::gpu_engine().map_err(|_| BAD)?;
    arena.lock().map_err(|_| LOST)?.synchronize().map_err(|_| LOST)?;
    *s = State { instance:token()?, physical:token()?, vulkan11, arena:Some(arena), ..State::default() };
    output!(out, s.instance);
    Ok(())
});

entry!(vkEnumeratePhysicalDevices(instance:v::Instance, count:*mut u32, out:*mut v::PhysicalDevice) -> v::Result, s {
    valid(instance, s.instance)?;
    s.ready()?;
    if !out.is_null() {
        if input!(count) == 0 { return Err(v::Result::INCOMPLETE); }
        output!(out, s.physical);
    }
    output!(count, 1);
    Ok(())
});

entry!(vkGetPhysicalDeviceQueueFamilyProperties(physical:v::PhysicalDevice, count:*mut u32, out:*mut v::QueueFamilyProperties), s {
    valid(physical,s.physical)?;
    if !out.is_null() {
        if input!(count) == 0 { return Ok(()); }
        let mut flags = v::QueueFlags::TRANSFER;
        if s.vulkan11 { flags |= v::QueueFlags::COMPUTE; }
        output!(out, v::QueueFamilyProperties::default().queue_flags(flags)
            .queue_count(1).min_image_transfer_granularity(v::Extent3D{width:1,height:1,depth:1}));
    }
    output!(count, 1);
    Ok(())
});

entry!(vkGetPhysicalDeviceMemoryProperties(physical:v::PhysicalDevice, out:*mut v::PhysicalDeviceMemoryProperties), s {
    valid(physical,s.physical)?;
    let mut props = v::PhysicalDeviceMemoryProperties { memory_type_count:1, memory_heap_count:1, ..Default::default() };
    props.memory_types[0].property_flags = v::MemoryPropertyFlags::HOST_VISIBLE | v::MemoryPropertyFlags::HOST_COHERENT;
    props.memory_heaps[0].size = HEAP;
    output!(out,props);
    Ok(())
});

entry!(vkCreateDevice(physical:v::PhysicalDevice, p:*const v::DeviceCreateInfo<'_>, a:Alloc, out:*mut v::Device) -> v::Result, s {
    valid(physical,s.physical)?;
    s.ready()?;
    let info = input!(p);
    require(info.s_type == v::StructureType::DEVICE_CREATE_INFO && info.p_next.is_null() && info.flags.is_empty()
        && a.is_null() && !out.is_null() && info.enabled_extension_count == 0
        && info.p_enabled_features.is_null() && info.queue_create_info_count == 1 && s.device.is_null())?;
    let q = input!(info.p_queue_create_infos);
    require(q.s_type == v::StructureType::DEVICE_QUEUE_CREATE_INFO && q.p_next.is_null()
        && q.flags.is_empty() && q.queue_count == 1 && q.queue_family_index == 0
        && (0.0..=1.0).contains(&input!(q.p_queue_priorities)))?;
    let device = token()?;
    s.queue = token()?;
    s.device = device;
    output!(out,device);
    Ok(())
});

entry!(vkGetDeviceQueue(device:v::Device, family:u32, index:u32, out:*mut v::Queue), s {
    valid(device,s.device)?;
    require(family == 0 && index == 0)?;
    output!(out,s.queue);
    Ok(())
});

entry!(vkCreateBuffer(device:v::Device,p:*const v::BufferCreateInfo<'_>,a:Alloc,out:*mut v::Buffer) -> v::Result,s {
    valid(device,s.device)?;
    s.ready()?;
    let info = input!(p);
    let mut flags = v::BufferUsageFlags::TRANSFER_SRC | v::BufferUsageFlags::TRANSFER_DST;
    if s.vulkan11 { flags |= v::BufferUsageFlags::STORAGE_BUFFER; }
    require(info.s_type == v::StructureType::BUFFER_CREATE_INFO && info.p_next.is_null() && info.flags.is_empty()
        && info.sharing_mode == v::SharingMode::EXCLUSIVE && !info.usage.is_empty() && flags.contains(info.usage)
        && info.size.is_multiple_of(4) && (4..=LIMIT).contains(&info.size) && a.is_null() && !out.is_null())?;
    let id = token()?;
    s.buffers.insert(id, Buffer { bytes:info.size, usage:info.usage, memory:v::DeviceMemory::null() });
    output!(out,id);
    Ok(())
});

entry!(vkGetBufferMemoryRequirements(device:v::Device,b:v::Buffer,out:*mut v::MemoryRequirements),s {
    valid(device,s.device)?;
    output!(out,v::MemoryRequirements { size:s.buffers.get(&b).ok_or(BAD)?.bytes, alignment:4, memory_type_bits:1 });
    Ok(())
});

entry!(vkAllocateMemory(device:v::Device,p:*const v::MemoryAllocateInfo<'_>,a:Alloc,out:*mut v::DeviceMemory) -> v::Result,s {
    valid(device,s.device)?;
    s.ready()?;
    let info = input!(p);
    let bytes = info.allocation_size;
    require(info.s_type == v::StructureType::MEMORY_ALLOCATE_INFO && info.p_next.is_null()
        && info.memory_type_index == 0 && (4..=LIMIT).contains(&bytes) && bytes.is_multiple_of(4)
        && a.is_null() && !out.is_null())?;
    if s.memory.values().map(|m|m.bytes).sum::<u64>() + bytes > HEAP {
        return Err(v::Result::ERROR_OUT_OF_DEVICE_MEMORY);
    }
    let id = token()?;
    let storage = {
        let mut arena = s.arena.as_ref().ok_or(BAD)?.lock().map_err(|_| LOST)?;
        crate::placement::allocate(&mut arena, bytes as usize)
            .map_err(|_| v::Result::ERROR_OUT_OF_DEVICE_MEMORY)?
    };
    let snapshot = if storage.shared {Snapshot::Shared} else {Snapshot::Zero};
    s.memory.insert(id,Allocation {bytes,id:storage.id,mapping:None,snapshot});
    output!(out,id);
    Ok(())
});

entry!(vkBindBufferMemory(device:v::Device,b:v::Buffer,m:v::DeviceMemory,offset:u64) -> v::Result,s {
    valid(device,s.device)?;
    let mem = s.memory.get(&m).ok_or(BAD)?;
    require(offset==0 && !s.buffers.values().any(|x| x.memory == m))?;
    let buf = s.buffers.get_mut(&b).ok_or(BAD)?;
    require(buf.memory.is_null() && buf.bytes == mem.bytes)?;
    buf.memory = m;
    Ok(())
});

entry!(vkMapMemory(device:v::Device,m:v::DeviceMemory,offset:u64,bytes:u64,flags:v::MemoryMapFlags,out:*mut *mut c_void) -> v::Result,s {
    valid(device,s.device)?;
    let mem = s.memory.get(&m).ok_or(BAD)?;
    if !flags.is_empty() || mem.mapping.is_some() || offset != 0 || out.is_null()
        || (bytes != v::WHOLE_SIZE && bytes != mem.bytes) { return Err(MAP_FAILED); }
    if matches!(mem.snapshot,Snapshot::Shared) {
        // Exclusive host access until unmap. Submissions reject mapped
        // resources both here and inside the arena.
        return s.host_access(m,|mem,gpu| {
            let ptr = gpu.map_shared(mem.id).map_err(|_| MAP_FAILED)?;
            mem.mapping = Some(Mapping::Shared);
            output!(out,ptr.as_ptr().cast());
            Ok(())
        });
    }
    let size = mem.bytes as usize;
    let mut data = Vec::<u8>::new();
    data.try_reserve_exact(size+63).map_err(|_| v::Result::ERROR_OUT_OF_HOST_MEMORY)?;
    data.resize(size+63, 0);
    let start = data.as_ptr().align_offset(64);
    let slice = &mut data[start..start+size];
    s.host_access(m,|mem,gpu| {
        mem.snapshot.load(slice,|dst|gpu.read(mem.id,0,dst).map_err(|_|LOST))
    })?;
    output!(out,slice.as_mut_ptr().cast());
    s.memory.get_mut(&m).ok_or(BAD)?.mapping = Some(Mapping::Staged(data));
    Ok(())
});

entry!(vkUnmapMemory(device:v::Device,m:v::DeviceMemory),s {
    valid(device,s.device)?;
    s.host_access(m,|mem,gpu| {
        let Mapping::Staged(data) = mem.mapping.take().ok_or(MAP_FAILED)? else {
            return gpu.unmap_shared(mem.id).map_err(|_| LOST);
        };
        let start = data.as_ptr().align_offset(64);
        let slice = &data[start..start+mem.bytes as usize];
        mem.snapshot.upload(slice,|src|gpu.write(mem.id,0,src).map_err(|_|LOST))
    })
});

entry!(vkCreateCommandPool(device:v::Device,p:*const v::CommandPoolCreateInfo<'_>,a:Alloc,out:*mut v::CommandPool) -> v::Result,s {
    valid(device,s.device)?;
    s.ready()?;
    let info=input!(p);
    require(info.s_type == v::StructureType::COMMAND_POOL_CREATE_INFO && info.p_next.is_null()
        && info.flags.is_empty() && info.queue_family_index == 0 && s.pool.is_null()
        && a.is_null() && !out.is_null())?;
    s.pool=token()?;
    output!(out,s.pool);
    Ok(())
});

entry!(vkAllocateCommandBuffers(device:v::Device,p:*const v::CommandBufferAllocateInfo<'_>,out:*mut v::CommandBuffer) -> v::Result,s {
    valid(device,s.device)?;
    s.ready()?;
    let info=input!(p);
    valid(info.command_pool,s.pool)?;
    require(info.s_type == v::StructureType::COMMAND_BUFFER_ALLOCATE_INFO && info.p_next.is_null()
        && info.command_buffer_count == 1 && info.level == v::CommandBufferLevel::PRIMARY
        && s.cmd.is_null() && !out.is_null())?;
    s.cmd=token()?;
    output!(out,s.cmd);
    Ok(())
});

entry!(vkBeginCommandBuffer(cmd:v::CommandBuffer,p:*const v::CommandBufferBeginInfo<'_>) -> v::Result,s {
    valid(cmd,s.cmd)?;
    s.ready()?;
    let info=input!(p);
    let once=v::CommandBufferUsageFlags::ONE_TIME_SUBMIT;
    require(info.s_type == v::StructureType::COMMAND_BUFFER_BEGIN_INFO && info.p_next.is_null()
        && once.contains(info.flags) && s.phase==Phase::Initial)?;
    s.once=info.flags.contains(once);
    s.phase=Phase::Recording;
    Ok(())
});

entry!(vkCmdCopyBuffer(cmd:v::CommandBuffer,src:v::Buffer,dst:v::Buffer,n:u32,regions:*const v::BufferCopy),s {
    valid(cmd,s.cmd)?;
    require(s.phase == Phase::Recording && n==1 && matches!(s.op, Command::Empty))?;
    let op=CopyOp {src,dst,region:input!(regions)};
    s.validate_copy(op)?;
    s.op=Command::Copy(op);
    Ok(())
});

entry!(vkEndCommandBuffer(cmd:v::CommandBuffer) -> v::Result,s {
    valid(cmd,s.cmd)?;
    s.ready()?;
    require(s.phase==Phase::Recording)?;
    match s.op {
        Command::Empty => return Err(BAD),
        Command::Copy(op) => { s.validate_copy(op)?; }
        Command::Compute(op) => { s.validate_dispatch(op)?; }
    }
    s.phase=Phase::Executable;
    Ok(())
});

entry!(vkQueueSubmit(queue:v::Queue,n:u32,p:*const v::SubmitInfo<'_>,fence:v::Fence) -> v::Result,s {
    valid(queue,s.queue)?;
    s.ready()?;
    require(n==1 && fence.is_null() && s.phase==Phase::Executable
        && s.memory.values().all(|m|m.mapping.is_none()))?;
    let info=input!(p);
    require(info.s_type == v::StructureType::SUBMIT_INFO && info.p_next.is_null()
        && info.command_buffer_count==1 && info.wait_semaphore_count==0 && info.signal_semaphore_count==0)?;
    valid(input!(info.p_command_buffers),s.cmd)?;
    // Resolve again to reject handles destroyed since command recording.
    match s.op {
        Command::Empty => return Err(BAD),
        Command::Copy(op) => {
            let (src,dst)=s.validate_copy(op)?;
            let r=op.region;
            s.invalidate(op.dst)?;
            s.phase=Phase::Spent;
            s.gpu(|a|a.copy(src,dst,r.src_offset as usize,r.dst_offset as usize,r.size as usize))?;
        }
        Command::Compute(op) => {
            let (kernel, buffers, words) = s.validate_dispatch(op)?;
            s.invalidate(s.compute.destination())?;
            s.phase=Phase::Spent;
            s.gpu(|a|a.dispatch(kernel, buffers, words))?;
        }
    }
    if !s.once {s.phase=Phase::Executable;}
    Ok(())
});

entry!(vkQueueWaitIdle(queue:v::Queue) -> v::Result,s {
    valid(queue,s.queue)?;
    s.gpu(Transport::synchronize)
});

entry!(vkDestroyCommandPool(device:v::Device,pool:v::CommandPool,a:Alloc),s {
    if pool.is_null(){return Ok(());}
    valid(device,s.device)?;
    valid(pool,s.pool)?;
    require(a.is_null())?;
    s.reset_pool();
    Ok(())
});

entry!(vkDestroyBuffer(device:v::Device,b:v::Buffer,a:Alloc),s {
    if b.is_null(){return Ok(());}
    valid(device,s.device)?;
    require(a.is_null())?;
    s.buffers.remove(&b).ok_or(BAD)?;
    Ok(())
});

entry!(vkFreeMemory(device:v::Device,m:v::DeviceMemory,a:Alloc),s {
    if m.is_null(){return Ok(());}
    valid(device,s.device)?;
    require(a.is_null() && !s.buffers.values().any(|b|b.memory==m))?;
    let memory=s.memory.remove(&m).ok_or(BAD)?;
    let mut gpu=s.arena.as_ref().ok_or(BAD)?.lock().map_err(|_|LOST)?;
    memory.release(&mut gpu)
});

entry!(vkDestroyDevice(device:v::Device,a:Alloc),s {
    if device.is_null(){return Ok(());}
    valid(device,s.device)?;
    require(a.is_null())?;
    s.reset_pool();
    s.buffers.clear();
    s.queue=v::Queue::null();
    s.device=v::Device::null();
    s.fault=None;
    let mut gpu=s.arena.as_ref().ok_or(BAD)?.lock().map_err(|_|LOST)?;
    let mut rc=s.compute.release(&mut gpu);
    s.compute=compute::Compute::default();
    for (_,mem) in s.memory.drain(){
        rc=rc.and(mem.release(&mut gpu));
    }
    rc
});

entry!(vkDestroyInstance(instance:v::Instance,a:Alloc),s {
    if instance.is_null(){return Ok(());}
    valid(instance,s.instance)?;
    require(a.is_null() && s.device.is_null())?;
    *s=State::default();
    Ok(())
});

// Check all direct exports against ash's generated Vulkan ABI.
const _: v::PFN_vkCreateInstance = vkCreateInstance;
const _: v::PFN_vkEnumeratePhysicalDevices = vkEnumeratePhysicalDevices;
const _: v::PFN_vkGetPhysicalDeviceQueueFamilyProperties = vkGetPhysicalDeviceQueueFamilyProperties;
const _: v::PFN_vkGetPhysicalDeviceMemoryProperties = vkGetPhysicalDeviceMemoryProperties;
const _: v::PFN_vkCreateDevice = vkCreateDevice;
const _: v::PFN_vkGetDeviceQueue = vkGetDeviceQueue;
const _: v::PFN_vkCreateBuffer = vkCreateBuffer;
const _: v::PFN_vkGetBufferMemoryRequirements = vkGetBufferMemoryRequirements;
const _: v::PFN_vkAllocateMemory = vkAllocateMemory;
const _: v::PFN_vkBindBufferMemory = vkBindBufferMemory;
const _: v::PFN_vkMapMemory = vkMapMemory;
const _: v::PFN_vkUnmapMemory = vkUnmapMemory;
const _: v::PFN_vkCreateCommandPool = vkCreateCommandPool;
const _: v::PFN_vkAllocateCommandBuffers = vkAllocateCommandBuffers;
const _: v::PFN_vkBeginCommandBuffer = vkBeginCommandBuffer;
const _: v::PFN_vkCmdCopyBuffer = vkCmdCopyBuffer;
const _: v::PFN_vkEndCommandBuffer = vkEndCommandBuffer;
const _: v::PFN_vkQueueSubmit = vkQueueSubmit;
const _: v::PFN_vkQueueWaitIdle = vkQueueWaitIdle;
const _: v::PFN_vkDestroyCommandPool = vkDestroyCommandPool;
const _: v::PFN_vkDestroyBuffer = vkDestroyBuffer;
const _: v::PFN_vkFreeMemory = vkFreeMemory;
const _: v::PFN_vkDestroyDevice = vkDestroyDevice;
const _: v::PFN_vkDestroyInstance = vkDestroyInstance;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_avoids_redundant_io_and_checks_every_byte() {
        let mut s = Snapshot::Zero;
        let mut bytes = [9; 64];
        s.load(&mut bytes, |_| panic!("unexpected read")).unwrap();
        assert_eq!(bytes, [0; 64]);
        s.upload(&bytes, |_| panic!("unexpected write")).unwrap();
        let mut writes = 0;
        for offset in [0, 31, 63] {
            bytes[offset] = 1;
            s.upload(&bytes, |data| {
                writes += 1;
                assert_eq!(data, if offset == 0 { &bytes[..4] } else { &bytes[..] });
                Ok(())
            })
            .unwrap();
            let mut copy = [0; 64];
            s.load(&mut copy, |_| panic!("unexpected read")).unwrap();
            assert_eq!(copy, bytes);
            s.upload(&copy, |_| panic!("unexpected write")).unwrap();
        }
        assert_eq!(writes, 3);
    }

    #[test]
    fn one_word_update_preserves_the_tail_or_uploads_everything() {
        let mut device = [0x55u8; 128];
        let mut s = Snapshot::capture(&device);
        let mut host = device;
        for (offset, length) in [(3, 4), (0, 4), (4, 128), (127, 128)] {
            host[offset] ^= 1;
            s.upload(&host, |data| {
                assert_eq!(data.len(), length);
                device[..length].copy_from_slice(data);
                Ok(())
            })
            .unwrap();
            assert_eq!(device, host);
        }
        host[1] ^= 1;
        assert_eq!(
            s.upload(&host, |prefix| {
                assert_eq!(prefix.len(), 4);
                Err(LOST)
            }),
            Err(LOST)
        );
        assert!(matches!(s, Snapshot::Unknown));
        s.upload(&host, |all| {
            assert_eq!(all, &host);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn snapshot_never_reuses_a_failed_transfer() {
        let mut s = Snapshot::Zero;
        assert!(s.upload(&[1; 4], |_| Err(LOST)).is_err());
        let mut bytes = [2; 4];
        assert!(s.load(&mut bytes, |_| Err(LOST)).is_err());
        s.load(&mut bytes, |out| {
            out.fill(3);
            Ok(())
        })
        .unwrap();
        assert_eq!(bytes, [3; 4]);
        s.upload(&bytes, |_| panic!("unexpected write")).unwrap();
        assert!(matches!(
            Snapshot::capture(&vec![0; CACHE_LIMIT]),
            Snapshot::Unknown
        ));
    }

    #[test]
    fn copy_revalidates_range_usage_and_lifetime() {
        let mut s = State::default();
        let src = token().unwrap();
        let dst = token().unwrap();
        for (b, id, usage) in [
            (src, 1, v::BufferUsageFlags::TRANSFER_SRC),
            (dst, 2, v::BufferUsageFlags::TRANSFER_DST),
        ] {
            let memory = token().unwrap();
            s.buffers.insert(
                b,
                Buffer {
                    bytes: 64,
                    usage,
                    memory,
                },
            );
            s.memory.insert(
                memory,
                Allocation {
                    id,
                    bytes: 64,
                    mapping: None,
                    snapshot: Snapshot::Zero,
                },
            );
        }
        let op = CopyOp {
            src,
            dst,
            region: v::BufferCopy {
                src_offset: 0,
                dst_offset: 4,
                size: 60,
            },
        };
        assert_eq!(s.validate_copy(op), Ok((1, 2)));
        s.invalidate(op.dst).unwrap();
        assert!(matches!(
            s.memory[&s.buffers[&src].memory].snapshot,
            Snapshot::Zero
        ));
        assert!(matches!(
            s.memory[&s.buffers[&dst].memory].snapshot,
            Snapshot::Unknown
        ));
        let m = s.buffers[&dst].memory;
        s.memory.get_mut(&m).unwrap().snapshot = Snapshot::Shared;
        s.invalidate(dst).unwrap();
        assert!(matches!(s.memory[&m].snapshot, Snapshot::Shared));
        assert!(
            s.validate_copy(CopyOp {
                src: dst,
                dst: src,
                ..op
            })
            .is_err()
        );
        for (start, bytes) in [(0, 0), (2, 4), (4, 64), (u64::MAX - 3, 8)] {
            let mut bad = op;
            bad.region.dst_offset = start;
            bad.region.size = bytes;
            assert!(s.validate_copy(bad).is_err());
        }
        s.buffers.remove(&src);
        assert!(s.validate_copy(op).is_err());
    }
}
