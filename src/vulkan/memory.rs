//! One allocation per buffer. Staging remains mapped until drop. The queue
//! owns device synchronization and drops its buffers before the Context.
use super::device::Context;
use ash::{Device, vk};
use std::ptr::NonNull;
use vk::MemoryPropertyFlags as Flags;

type Result<T> = std::result::Result<T, String>;
const MAX_BYTES: u64 = 64 << 20;

#[derive(Clone, Copy)]
enum Kind {
    Storage,
    Staging,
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
    device: Device,
    memory: vk::DeviceMemory,
    mapped: Option<NonNull<u8>>,
    coherent: bool,
    heap: u32,
}

impl Buffer {
    pub fn storage(ctx: &Context, words: usize) -> Result<Self> {
        Self::new(ctx, words, Kind::Storage)
    }

    pub fn staging(ctx: &Context, words: usize) -> Result<Self> {
        Self::new(ctx, words, Kind::Staging)
    }

    pub fn heap(&self) -> u32 {
        self.heap
    }

    fn new(ctx: &Context, words: usize, kind: Kind) -> Result<Self> {
        let mut usage = vk::BufferUsageFlags::TRANSFER_SRC | vk::BufferUsageFlags::TRANSFER_DST;
        let limit = match kind {
            Kind::Storage => {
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
            .map_err(|e| format!("vkCreateBuffer: {}", e.as_raw()))?;
        let mut out = Self {
            handle,
            bytes,
            device,
            memory: vk::DeviceMemory::null(),
            mapped: None,
            coherent: false,
            heap: 0,
        };
        let req = unsafe { out.device.get_buffer_memory_requirements(handle) };
        if !(bytes..=MAX_BYTES).contains(&req.size) {
            return Err(format!("unsupported Vulkan allocation size {}", req.size));
        }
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
        // SAFETY: matching resource, compatible memory type, exact required
        // allocation size. Only the host-visible staging buffer is mapped.
        unsafe {
            out.memory = out
                .device
                .allocate_memory(&alloc, None)
                .map_err(|e| format!("vkAllocateMemory: {}", e.as_raw()))?;
            out.device
                .bind_buffer_memory(handle, out.memory, 0)
                .map_err(|e| format!("vkBindBufferMemory: {}", e.as_raw()))?;
            if matches!(kind, Kind::Staging) {
                let ptr = out
                    .device
                    .map_memory(out.memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())
                    .map_err(|e| format!("vkMapMemory: {}", e.as_raw()))?;
                let Some(mapped) = NonNull::<u8>::new(ptr.cast()) else {
                    out.device.unmap_memory(out.memory);
                    return Err("vkMapMemory returned null".into());
                };
                out.mapped = Some(mapped);
                // Ensure that even a read before the first upload is defined.
                mapped.as_ptr().write_bytes(0, bytes as usize);
                out.sync(false)?;
            }
        }
        Ok(out)
    }

    fn sync(&self, invalidate: bool) -> Result<()> {
        if self.coherent {
            return Ok(());
        }
        // SAFETY: mapping and range cover the entire dedicated allocation.
        // Offset 0 and the allocation end satisfy nonCoherentAtomSize even
        // when the logical payload has an odd number of words.
        let ranges = [vk::MappedMemoryRange::default()
            .memory(self.memory)
            .offset(0)
            .size(vk::WHOLE_SIZE)];
        if invalidate {
            unsafe { self.device.invalidate_mapped_memory_ranges(&ranges) }
                .map_err(|e| format!("vkInvalidateMappedMemoryRanges: {}", e.as_raw()))
        } else {
            unsafe { self.device.flush_mapped_memory_ranges(&ranges) }
                .map_err(|e| format!("vkFlushMappedMemoryRanges: {}", e.as_raw()))
        }
    }

    fn staging_ptr(&self, words: usize) -> Result<NonNull<u8>> {
        if byte_count(words, MAX_BYTES)? != self.bytes {
            return Err("Vulkan staging length mismatch".into());
        }
        self.mapped
            .ok_or_else(|| "Vulkan storage buffer is not mapped".into())
    }

    pub fn write(&mut self, data: &[u32]) -> Result<()> {
        // SAFETY: u32 has no padding. All bytes live for the duration of the copy.
        self.write_bytes(unsafe {
            std::slice::from_raw_parts(data.as_ptr().cast(), size_of_val(data))
        })
    }
    pub fn write_bytes(&mut self, data: &[u8]) -> Result<()> {
        if !data.len().is_multiple_of(4) {
            return Err("unaligned upload".into());
        }
        let dest = self.staging_ptr(data.len() / 4)?;
        // SAFETY: matching sizes, private mapped memory, no active GPU use.
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), dest.as_ptr(), data.len()) };
        self.sync(false)
    }

    pub fn read(&mut self, data: &mut [u32]) -> Result<()> {
        // SAFETY: unique slice and all u32 bit patterns are valid.
        self.read_bytes(unsafe {
            std::slice::from_raw_parts_mut(data.as_mut_ptr().cast(), size_of_val(data))
        })
    }
    pub fn read_bytes(&mut self, data: &mut [u8]) -> Result<()> {
        if !data.len().is_multiple_of(4) {
            return Err("unaligned readback".into());
        }
        let src = self.staging_ptr(data.len() / 4)?;
        self.sync(true)?;
        // SAFETY: the caller has observed transfer completion. Copy bytes
        // rather than requiring a host u32 alignment from the mapped pointer.
        unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), data.as_mut_ptr(), data.len()) };
        Ok(())
    }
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
        assert_eq!(pick(1, 4096, Kind::Storage).unwrap(), 0);
        assert!(pick(16, 4096, Kind::Storage).is_err());
        assert!(pick(2, 4096, Kind::Staging).is_err());
        assert!(pick(0, 4096, Kind::Storage).is_err());
    }
}
