//! Direct-link subset of the x64 Vulkan 1.0 transfer ABI. One logical
//! device, queue, pool and primary command buffer. Not a loader or ICD.
//! Coherent host access covers whole allocations, only between map/unmap.
#![allow(non_snake_case)]

use ash::vk::{self as v, Handle};
use gpu_compute_lab::vulkan::Arena;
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
    mapping: Option<Vec<u8>>,
}
#[derive(Clone, Copy)]
struct CopyOp {
    src: v::Buffer,
    dst: v::Buffer,
    region: v::BufferCopy,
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
    physical: v::PhysicalDevice,
    device: v::Device,
    queue: v::Queue,
    pool: v::CommandPool,
    cmd: v::CommandBuffer,
    phase: Phase,
    once: bool,
    op: Option<CopyOp>,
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

    fn gpu<T>(&self, f: impl FnOnce(&mut Arena) -> Result<T, String>) -> Vk<T> {
        self.ready()?;
        let mut a = self.arena.as_ref().ok_or(BAD)?.lock().map_err(|_| LOST)?;
        f(&mut a).map_err(|_| LOST)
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
        self.op = None;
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
        /// Follow Vulkan 1.0 argument lifetimes, array lengths and external
        /// synchronization. Pass only handles created by this library.
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name($($arg:$ty),*) -> $ret {
            run(false, |$s| $body)
        }
    };
    ($name:ident($($arg:ident:$ty:ty),*), $s:ident $body:block) => {
        /// # Safety
        /// Follow Vulkan 1.0 argument lifetimes, array lengths and external
        /// synchronization. Pass only handles created by this library.
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name($($arg:$ty),*) {
            let _ = run(true, |$s| $body);
        }
    };
}

entry!(vkCreateInstance(p:*const v::InstanceCreateInfo<'_>, a:Alloc, out:*mut v::Instance) -> v::Result, s {
    let info = input!(p);
    require(info.s_type == v::StructureType::INSTANCE_CREATE_INFO && info.p_next.is_null()
        && info.flags.is_empty() && a.is_null() && !out.is_null() && s.instance.is_null())?;
    if info.enabled_layer_count != 0 { return Err(v::Result::ERROR_LAYER_NOT_PRESENT); }
    if info.enabled_extension_count != 0 { return Err(v::Result::ERROR_EXTENSION_NOT_PRESENT); }
    if !info.p_application_info.is_null() {
        let app = input!(info.p_application_info);
        require(app.s_type == v::StructureType::APPLICATION_INFO && app.p_next.is_null())?;
        if app.api_version != 0 && !(v::API_VERSION_1_0..v::API_VERSION_1_1).contains(&app.api_version) {
            return Err(v::Result::ERROR_INCOMPATIBLE_DRIVER);
        }
    }
    let arena = crate::engine().map_err(|_| BAD)?;
    arena.lock().map_err(|_| LOST)?.synchronize().map_err(|_| LOST)?;
    *s = State { instance:token()?, physical:token()?, arena:Some(arena), ..State::default() };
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
        output!(out, v::QueueFamilyProperties::default().queue_flags(v::QueueFlags::TRANSFER)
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
    let flags = v::BufferUsageFlags::TRANSFER_SRC | v::BufferUsageFlags::TRANSFER_DST;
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
    let storage = s.arena.as_ref().ok_or(BAD)?.lock().map_err(|_| LOST)?.alloc(bytes as usize)
        .map_err(|_| v::Result::ERROR_OUT_OF_DEVICE_MEMORY)?;
    s.memory.insert(id,Allocation {bytes,id:storage,mapping:None});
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
    let size = mem.bytes as usize;
    let mut data = Vec::<u8>::new();
    data.try_reserve_exact(size+63).map_err(|_| v::Result::ERROR_OUT_OF_HOST_MEMORY)?;
    data.resize(size+63, 0);
    let start = data.as_ptr().align_offset(64);
    let slice = &mut data[start..start+size];
    s.gpu(|gpu|gpu.read(mem.id,0,slice))?;
    output!(out,slice.as_mut_ptr().cast());
    s.memory.get_mut(&m).ok_or(BAD)?.mapping = Some(data);
    Ok(())
});

entry!(vkUnmapMemory(device:v::Device,m:v::DeviceMemory),s {
    valid(device,s.device)?;
    let mem = s.memory.get_mut(&m).ok_or(BAD)?;
    let (id,size) = (mem.id,mem.bytes as usize);
    let data = mem.mapping.take().ok_or(MAP_FAILED)?;
    let start = data.as_ptr().align_offset(64);
    s.gpu(|gpu|gpu.write(id,0,&data[start..start+size]))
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
    require(s.phase == Phase::Recording && n==1 && s.op.is_none())?;
    let op=CopyOp {src,dst,region:input!(regions)};
    s.validate_copy(op)?;
    s.op=Some(op);
    Ok(())
});

entry!(vkEndCommandBuffer(cmd:v::CommandBuffer) -> v::Result,s {
    valid(cmd,s.cmd)?;
    s.ready()?;
    require(s.phase==Phase::Recording && s.op.is_some())?;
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
    let op=s.op.ok_or(BAD)?;
    // Resolve again to reject handles destroyed since command recording.
    let (src,dst)=s.validate_copy(op)?;
    let r=op.region;
    s.phase=Phase::Spent;
    s.gpu(|a|a.copy(src,dst,r.src_offset as usize,r.dst_offset as usize,r.size as usize))?;
    if !s.once {s.phase=Phase::Executable;}
    Ok(())
});

entry!(vkQueueWaitIdle(queue:v::Queue) -> v::Result,s {
    valid(queue,s.queue)?;
    s.gpu(Arena::synchronize)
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
    s.arena.as_ref().ok_or(BAD)?.lock().map_err(|_|LOST)?.free(memory.id).map_err(|_|LOST)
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
    let mut rc=Ok(());
    for (_,mem) in s.memory.drain(){
        rc=rc.and(gpu.free(mem.id).map_err(|_|LOST));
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

#[cfg(test)]
mod tests {
    use super::*;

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
