//! One allocation per buffer. Staging and shared storage stay mapped until
//! drop. The queue owns synchronization and drops buffers before the Context.
use super::device::Context;
use ash::{Device, vk};
use std::ptr::NonNull;
use vk::MemoryPropertyFlags as Flags;

type Result<T> = std::result::Result<T, String>;
const MAX_BYTES: u64 = 64 << 20;

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Storage,
    Staging,
    Shared,
}

enum AllocationError {
    Driver(&'static str, vk::Result),
    Budget(String),
    Other(String),
}

impl From<String> for AllocationError {
    fn from(value: String) -> Self {
        Self::Other(value)
    }
}

// Retry once only if releasing idle allocations could resolve the original
// failure. The first attempt has already dropped every partial acquisition.
fn allocate_with_reclaim<T>(
    mut attempt: impl FnMut() -> std::result::Result<T, AllocationError>,
    reclaim: impl FnOnce() -> bool,
) -> Result<T> {
    use AllocationError::*;
    let mut result = attempt();
    if matches!(
        &result,
        Err(Budget(_))
            | Err(Driver(
                _,
                vk::Result::ERROR_OUT_OF_DEVICE_MEMORY
                    | vk::Result::ERROR_OUT_OF_HOST_MEMORY
                    | vk::Result::ERROR_TOO_MANY_OBJECTS
            ))
    ) && reclaim()
    {
        result = attempt();
    }
    result.map_err(|error| match error {
        Driver(api, code) => format!("{api}: {}", code.as_raw()),
        Budget(message) | Other(message) => message,
    })
}

fn byte_count(words: usize, limit: u64) -> Result<u64> {
    let bytes = words
        .checked_mul(size_of::<u32>())
        .ok_or("Vulkan size overflow")? as u64;
    if !(1..=limit.min(MAX_BYTES)).contains(&bytes) {
        return Err(format!("invalid Vulkan buffer size {bytes} bytes"));
    }
    Ok(bytes)
}

fn select(
    props: &vk::PhysicalDeviceMemoryProperties,
    req: vk::MemoryRequirements,
    kind: Kind,
) -> Result<(u32, vk::MemoryType)> {
    let required = match kind {
        Kind::Storage => Flags::DEVICE_LOCAL,
        Kind::Staging => Flags::HOST_VISIBLE,
        Kind::Shared => Flags::HOST_VISIBLE | Flags::HOST_CACHED,
    };
    let excluded = Flags::LAZILY_ALLOCATED
        | Flags::PROTECTED
        | Flags::DEVICE_COHERENT_AMD
        | Flags::DEVICE_UNCACHED_AMD;
    props
        .memory_types
        .iter()
        .copied()
        .take(props.memory_type_count as usize)
        .enumerate()
        .filter(|(i, ty)| {
            req.memory_type_bits & (1 << i) != 0
                && ty.property_flags.contains(required)
                && !ty.property_flags.intersects(excluded)
                && ty.heap_index < props.memory_heap_count
                && props
                    .memory_heaps
                    .get(ty.heap_index as usize)
                    .is_some_and(|heap| heap.size >= req.size)
        })
        .min_by_key(|(_, ty)| {
            // Prefer local-only storage on discrete cards. A staging buffer
            // serves both directions, so favor cached reads and coherent writes.
            let f = ty.property_flags;
            match kind {
                Kind::Storage => (f.contains(Flags::HOST_VISIBLE), false),
                Kind::Staging => (
                    !f.contains(Flags::HOST_CACHED),
                    !f.contains(Flags::HOST_COHERENT),
                ),
                Kind::Shared => (
                    !f.contains(Flags::HOST_COHERENT),
                    !f.contains(Flags::DEVICE_LOCAL),
                ),
            }
        })
        .map(|(i, ty)| (i as u32, ty))
        .ok_or_else(|| {
            format!(
                "no Vulkan memory type for flags {:#x} in mask {:#x}",
                required.as_raw(),
                req.memory_type_bits
            )
        })
}

pub(super) struct Buffer {
    pub handle: vk::Buffer,
    pub bytes: u64,
    pub allocation_size: u64,
    device: Device,
    memory: vk::DeviceMemory,
    mapped: Option<NonNull<u8>>,
    borrowed: bool,
    coherent: bool,
    atom: u64,
    heap: u32,
}

impl Buffer {
    /// Storage and Shared use identical VkBuffer creation parameters.
    /// Check the actual storage buffer's mask before attempting any shared
    /// allocation. Allocation, mapping or device errors are never treated
    /// as missing memory-type support.
    pub(super) fn supports_shared(&self, props: &vk::PhysicalDeviceMemoryProperties) -> bool {
        // SAFETY: this allocation and its creating device are still live.
        let req = unsafe { self.device.get_buffer_memory_requirements(self.handle) };
        select(props, req, Kind::Shared).is_ok()
    }

    pub fn storage(ctx: &Context, words: usize) -> Result<Self> {
        Self::new(ctx, words, Kind::Storage, || false)
    }

    pub fn staging(ctx: &Context, words: usize) -> Result<Self> {
        Self::new(ctx, words, Kind::Staging, || false)
    }

    pub fn zero_mapped(&mut self) -> Result<()> {
        self.available()?;
        let ptr = self.mapped.ok_or("Vulkan buffer is not mapped")?;
        // SAFETY: dedicated, fully mapped, exclusively held allocation, with
        // no pending GPU use. All bytes, including any padding, are replaced.
        unsafe { ptr.as_ptr().write_bytes(0, self.allocation_size as usize) };
        self.sync(false, 0, self.bytes)
    }

    pub fn is_mapped(&self) -> bool {
        self.mapped.is_some()
    }

    pub fn available(&self) -> Result<()> {
        if self.borrowed {
            return Err("Vulkan buffer is borrowed by the host".into());
        }
        Ok(())
    }

    pub fn borrow_mapping(&mut self) -> Result<NonNull<u8>> {
        self.available()?;
        let ptr = self.mapped.ok_or("Vulkan buffer is not shared")?;
        self.sync(true, 0, self.bytes)?;
        self.borrowed = true;
        Ok(ptr)
    }

    pub fn return_mapping(&mut self) -> Result<()> {
        if !self.borrowed {
            return Err("Vulkan buffer has no active host mapping".into());
        }
        self.sync(false, 0, self.bytes)?;
        self.borrowed = false;
        Ok(())
    }

    pub fn heap(&self) -> u32 {
        self.heap
    }

    pub fn new(
        ctx: &Context,
        words: usize,
        kind: Kind,
        reclaim: impl FnOnce() -> bool,
    ) -> Result<Self> {
        Self::new_reserved(ctx, words, kind, |_| Ok(()), reclaim).map(|(buffer, ())| buffer)
    }

    /// Reserve the exact allocation requirement immediately before allocating
    /// memory. The guard must outlive the buffer, including on partial failure.
    pub(super) fn new_reserved<G>(
        ctx: &Context,
        words: usize,
        kind: Kind,
        reserve: impl Fn(u64) -> Result<G>,
        reclaim: impl FnOnce() -> bool,
    ) -> Result<(Self, G)> {
        allocate_with_reclaim(|| Self::create(ctx, words, kind, &reserve), reclaim)
    }

    fn create<G>(
        ctx: &Context,
        words: usize,
        kind: Kind,
        reserve: &impl Fn(u64) -> Result<G>,
    ) -> std::result::Result<(Self, G), AllocationError> {
        use AllocationError::Driver;
        let mut usage = vk::BufferUsageFlags::TRANSFER_SRC | vk::BufferUsageFlags::TRANSFER_DST;
        let limit = match kind {
            Kind::Storage | Kind::Shared => {
                usage |= vk::BufferUsageFlags::STORAGE_BUFFER;
                u64::from(ctx.limits.max_storage_buffer_range)
            }
            Kind::Staging => MAX_BYTES,
        };
        let bytes = byte_count(words, limit)?;
        let info = vk::BufferCreateInfo::default()
            .size(bytes)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let device = ctx.device.clone();
        // SAFETY: valid length and usage, exclusive queue, same device for
        // all operations. The owner below cleans up every partial acquisition.
        let handle = unsafe { device.create_buffer(&info, None) }
            .map_err(|e| Driver("vkCreateBuffer", e))?;
        let mut out = Self {
            handle,
            bytes,
            allocation_size: 0,
            device,
            memory: vk::DeviceMemory::null(),
            mapped: None,
            borrowed: false,
            coherent: false,
            atom: ctx.limits.non_coherent_atom_size,
            heap: 0,
        };
        let req = unsafe { out.device.get_buffer_memory_requirements(handle) };
        if !(bytes..=MAX_BYTES).contains(&req.size) {
            return Err(format!("unsupported Vulkan allocation size {}", req.size).into());
        }
        out.allocation_size = req.size;
        let (index, ty) = select(&ctx.memory, req, kind)?;
        out.heap = ty.heap_index;
        out.coherent = ty.property_flags.contains(Flags::HOST_COHERENT);
        // A dedicated allocation (core 1.1) also covers devices that require
        // dedicated binding. Offset zero meets any buffer alignment.
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().buffer(handle);
        let alloc = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(index)
            .push_next(&mut dedicated);
        // Tuple fields drop in declaration order, even on allocation, bind,
        // map or flush failure. Return the credit only after vkFreeMemory.
        let guard = reserve(req.size).map_err(AllocationError::Budget)?;
        let mut allocation = (out, guard);
        let out = &mut allocation.0;
        // SAFETY: matching resource, compatible memory type, exact required
        // allocation size. Mappings use host-visible memory exclusively.
        unsafe {
            out.memory = out
                .device
                .allocate_memory(&alloc, None)
                .map_err(|e| Driver("vkAllocateMemory", e))?;
            out.device
                .bind_buffer_memory(handle, out.memory, 0)
                .map_err(|e| Driver("vkBindBufferMemory", e))?;
            if matches!(kind, Kind::Staging | Kind::Shared) {
                let ptr = out
                    .device
                    .map_memory(out.memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())
                    .map_err(|e| Driver("vkMapMemory", e))?;
                let Some(mapped) = NonNull::<u8>::new(ptr.cast()) else {
                    out.device.unmap_memory(out.memory);
                    return Err(AllocationError::Other("vkMapMemory returned null".into()));
                };
                out.mapped = Some(mapped);
                if matches!(kind, Kind::Shared) && !mapped.as_ptr().addr().is_multiple_of(64) {
                    return Err(AllocationError::Other(
                        "shared Vulkan mapping lacks 64-byte alignment".into(),
                    ));
                }
                out.zero_mapped()?;
            }
        }
        Ok(allocation)
    }

    fn sync(&self, invalidate: bool, offset: u64, bytes: u64) -> Result<()> {
        if self.coherent {
            return Ok(());
        }
        // SAFETY: the entire dedicated allocation is mapped. A non-coherent
        // range is a multiple of the atom size or extends to allocation end.
        let (start, size) = sync_range(self.atom, self.bytes, offset, bytes);
        let ranges = [vk::MappedMemoryRange::default()
            .memory(self.memory)
            .offset(start)
            .size(size)];
        if invalidate {
            unsafe { self.device.invalidate_mapped_memory_ranges(&ranges) }
                .map_err(|e| format!("vkInvalidateMappedMemoryRanges: {}", e.as_raw()))
        } else {
            unsafe { self.device.flush_mapped_memory_ranges(&ranges) }
                .map_err(|e| format!("vkFlushMappedMemoryRanges: {}", e.as_raw()))
        }
    }

    fn mapped_at(&self, offset: usize, bytes: usize) -> Result<NonNull<u8>> {
        if bytes == 0
            || (offset | bytes) & 3 != 0
            || offset
                .checked_add(bytes)
                .is_none_or(|end| end > self.bytes as usize)
        {
            return Err("invalid Vulkan mapping range".into());
        }
        let base = self.mapped.ok_or("Vulkan storage buffer is not mapped")?;
        // SAFETY: nonempty range checked inside the persistent mapping.
        Ok(unsafe { base.add(offset) })
    }

    pub fn write(&mut self, data: &[u32]) -> Result<()> {
        // SAFETY: u32 has no padding. All bytes live for the duration of the copy.
        self.write_bytes(unsafe {
            std::slice::from_raw_parts(data.as_ptr().cast(), size_of_val(data))
        })
    }
    pub fn write_bytes(&mut self, data: &[u8]) -> Result<()> {
        if data.len() as u64 != self.bytes {
            return Err("Vulkan staging length mismatch".into());
        }
        self.write_at(0, data)
    }

    pub fn write_at(&mut self, offset: usize, data: &[u8]) -> Result<()> {
        let dest = self.mapped_at(offset, data.len())?;
        let bytes = data.len() as u64;
        // A partial flush can cover bytes last written by the device in
        // either edge atom. Preserve them before overwriting the subrange.
        if bytes != self.bytes {
            self.sync(true, offset as u64, bytes)?;
        }
        // SAFETY: matching sizes, private mapped memory, no active GPU use.
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), dest.as_ptr(), data.len()) };
        self.sync(false, offset as u64, bytes)
    }

    pub fn read(&mut self, data: &mut [u32]) -> Result<()> {
        // SAFETY: unique slice and all u32 bit patterns are valid.
        self.read_bytes(unsafe {
            std::slice::from_raw_parts_mut(data.as_mut_ptr().cast(), size_of_val(data))
        })
    }
    pub fn read_bytes(&mut self, data: &mut [u8]) -> Result<()> {
        if data.len() as u64 != self.bytes {
            return Err("Vulkan staging length mismatch".into());
        }
        self.read_at(0, data)
    }

    pub fn read_at(&mut self, offset: usize, data: &mut [u8]) -> Result<()> {
        let src = self.mapped_at(offset, data.len())?;
        self.sync(true, offset as u64, data.len() as u64)?;
        // SAFETY: the caller has observed transfer completion. Copy bytes
        // rather than requiring a host u32 alignment from the mapped pointer.
        unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), data.as_mut_ptr(), data.len()) };
        Ok(())
    }
}

// The device supplies a nonzero power-of-two atom size. Callers bound the
// entire logical range by MAX_BYTES before rounding to cache boundaries.
fn sync_range(atom: u64, limit: u64, offset: u64, bytes: u64) -> (u64, u64) {
    let start = offset / atom * atom;
    let end = (offset + bytes).div_ceil(atom) * atom;
    (
        start,
        if end >= limit {
            vk::WHOLE_SIZE
        } else {
            end - start
        },
    )
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: the owning queue has drained. The cloned Device dispatch
        // table is valid until Context destruction, including on setup errors.
        unsafe {
            if self.mapped.is_some() {
                self.device.unmap_memory(self.memory);
            }
            self.device.destroy_buffer(self.handle, None);
            if self.memory != vk::DeviceMemory::null() {
                self.device.free_memory(self.memory, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reclaim_only_for_pressure_and_only_once() {
        use AllocationError::Driver;
        for code in [
            vk::Result::ERROR_OUT_OF_DEVICE_MEMORY,
            vk::Result::ERROR_OUT_OF_HOST_MEMORY,
            vk::Result::ERROR_TOO_MANY_OBJECTS,
        ] {
            let mut attempts = 0;
            let recovered = allocate_with_reclaim(
                || {
                    attempts += 1;
                    if attempts == 1 {
                        Err(Driver("alloc", code))
                    } else {
                        Ok(7)
                    }
                },
                || true,
            )
            .unwrap();
            assert_eq!((attempts, recovered), (2, 7));
            let mut attempts = 0;
            let failed = allocate_with_reclaim::<()>(
                || {
                    attempts += 1;
                    Err(Driver("alloc", code))
                },
                || false,
            );
            assert!(failed.is_err());
            assert_eq!(attempts, 1);
        }
        let lost = vk::Result::ERROR_DEVICE_LOST;
        let error = allocate_with_reclaim::<()>(
            || Err(Driver("alloc", lost)),
            || panic!("must propagate device loss"),
        )
        .unwrap_err();
        assert_eq!(error, format!("alloc: {}", lost.as_raw()));
        let mut attempts = 0;
        let error = allocate_with_reclaim::<()>(
            || {
                attempts += 1;
                Err(Driver(
                    "alloc",
                    if attempts == 1 {
                        vk::Result::ERROR_OUT_OF_DEVICE_MEMORY
                    } else {
                        lost
                    },
                ))
            },
            || true,
        )
        .unwrap_err();
        assert_eq!(attempts, 2);
        assert_eq!(error, format!("alloc: {}", lost.as_raw()));
    }

    #[test]
    fn bounded_sizes_obey_descriptor_limit() {
        assert_eq!(byte_count(4097, 16388).unwrap(), 16388);
        for (words, limit) in [
            (0, MAX_BYTES),
            (4097, 16384),
            (16_777_217, u64::MAX),
            (usize::MAX, MAX_BYTES),
        ] {
            assert!(byte_count(words, limit).is_err());
        }
    }

    #[test]
    fn compatible_visible_types_and_discrete_storage() {
        let mut p = vk::PhysicalDeviceMemoryProperties {
            memory_type_count: 5,
            memory_heap_count: 2,
            ..Default::default()
        };
        p.memory_heaps[0].size = 4096;
        p.memory_heaps[1].size = 8192;
        for (ty, flags) in p.memory_types.iter_mut().zip([
            Flags::DEVICE_LOCAL | Flags::HOST_VISIBLE,
            Flags::DEVICE_LOCAL,
            Flags::HOST_VISIBLE | Flags::HOST_CACHED,
            Flags::HOST_VISIBLE | Flags::HOST_CACHED | Flags::HOST_COHERENT,
            Flags::DEVICE_LOCAL | Flags::PROTECTED,
        ]) {
            ty.property_flags = flags;
        }
        p.memory_types[2].heap_index = 1;
        let pick = |mask, size, kind| {
            let req = vk::MemoryRequirements {
                size,
                memory_type_bits: mask,
                alignment: 256,
            };
            select(&p, req, kind).map(|(i, _)| i)
        };
        assert_eq!(pick(31, 4096, Kind::Storage).unwrap(), 1);
        assert_eq!(pick(31, 4096, Kind::Staging).unwrap(), 3);
        assert_eq!(pick(31, 8192, Kind::Staging).unwrap(), 2);
        assert_eq!(pick(31, 4096, Kind::Shared).unwrap(), 3);
        assert_eq!(pick(31, 8192, Kind::Shared).unwrap(), 2);
        assert!(pick(1, 4096, Kind::Shared).is_err());
        assert!(pick(2, 4096, Kind::Shared).is_err());
        assert_eq!(pick(1, 4096, Kind::Storage).unwrap(), 0);
        assert!(pick(16, 4096, Kind::Storage).is_err());
        assert!(pick(2, 4096, Kind::Staging).is_err());
        assert!(pick(0, 4096, Kind::Storage).is_err());
    }

    #[test]
    fn noncoherent_subranges_use_complete_atoms() {
        assert_eq!(sync_range(64, 4100, 0, 4), (0, 64));
        assert_eq!(sync_range(64, 4100, 60, 8), (0, 128));
        assert_eq!(sync_range(64, 4100, 64, 64), (64, 64));
        assert_eq!(sync_range(64, 4100, 4092, 8), (4032, vk::WHOLE_SIZE));
        assert_eq!(sync_range(64, 4100, 4096, 4), (4096, vk::WHOLE_SIZE));
        assert_eq!(sync_range(256, 4, 0, 4), (0, vk::WHOLE_SIZE));
    }
}
