//! Synchronous transfers and resident compute on one exclusive Vulkan queue.
//! Handles never encode a GPU address. Transfers require whole 32-bit words.
mod budget;
mod compute;
mod reuse;
use super::{
    Result,
    device::Context,
    memory::{self, Kind},
};
use ash::vk;
pub use budget::{ArenaBudgetStats, BudgetUsage, DeviceBudget};
pub use reuse::ReuseStats;
use std::{
    cell::Cell,
    collections::HashMap,
    marker::PhantomData,
    ops::{Deref, DerefMut},
    ptr::NonNull,
    sync::Arc,
    sync::atomic::{AtomicU64, Ordering},
};
use vk::{AccessFlags as Access, PipelineStageFlags as Stage};

const WAIT_NS: u64 = 5_000_000_000;
// Shared by buffers and kernels across arenas. No stale ID can be recycled.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn next_id() -> Result<u64> {
    NEXT_ID
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| "Vulkan arena IDs exhausted".into())
}

fn check_range(limit: usize, offset: usize, bytes: usize) -> Result<()> {
    if bytes == 0
        || (offset | bytes) & 3 != 0
        || offset.checked_add(bytes).is_none_or(|end| end > limit)
    {
        return Err(format!(
            "invalid Vulkan byte range: offset={offset}, bytes={bytes}, capacity={limit}"
        ));
    }
    Ok(())
}

fn command_error(e: vk::Result) -> String {
    format!("Vulkan arena commands: {e}")
}

// Ownership travels with the Vulkan allocation, including across idle
// cache entries. Field order ensures vkFreeMemory precedes credit release.
struct Buffer {
    raw: memory::Buffer,
    _charge: Option<budget::Charge>,
}

impl Deref for Buffer {
    type Target = memory::Buffer;
    fn deref(&self) -> &Self::Target {
        &self.raw
    }
}

impl DerefMut for Buffer {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.raw
    }
}

enum Transfer {
    Copy(vk::Buffer, vk::Buffer, vk::BufferCopy),
    Fill(vk::Buffer, u64, u64, u32),
}

impl Transfer {
    fn copy(src: vk::Buffer, dst: vk::Buffer, from: usize, to: usize, bytes: usize) -> Self {
        let region = vk::BufferCopy::default()
            .src_offset(from as u64)
            .dst_offset(to as u64)
            .size(bytes as u64);
        Self::Copy(src, dst, region)
    }
}

struct State {
    pool: vk::CommandPool,
    command: vk::CommandBuffer,
    fence: vk::Fence,
    pending: bool,
    failed: bool,
    submissions: u64,
    kernels: HashMap<u64, compute::Kernel>,
    buffers: HashMap<u64, Buffer>,
    cache: reuse::Cache,
    staging: Option<Buffer>,
    client: Option<Arc<budget::Client>>,
    // Declared last so the Vulkan device and loader outlive all children.
    ctx: Context,
}

impl State {
    fn fresh(&mut self, bytes: usize, kind: Kind) -> Result<Buffer> {
        // Every buffer has a dedicated VkDeviceMemory. Count idle allocations
        // too and always reserve one slot for staging (including replacement).
        let required = self.buffers.len() + 1 + usize::from(!matches!(kind, Kind::Staging));
        let limit = self.ctx.limits.max_memory_allocation_count as usize;
        let spare = limit
            .checked_sub(required)
            .ok_or("Vulkan allocation count exhausted")?;
        self.cache.trim_to(spare);
        let (raw, charge) = memory::Buffer::new_reserved(
            &self.ctx,
            bytes / 4,
            kind,
            |size| {
                self.client
                    .as_ref()
                    .map(|client| client.reserve(size))
                    .transpose()
            },
            || {
                // All previous transfers have completed. Reclaim the high-water
                // staging allocation too if a new allocation hits memory pressure.
                let released = self.staging.take().is_some();
                self.cache.trim_to(0) || released
            },
        )?;
        Ok(Buffer {
            raw,
            _charge: charge,
        })
    }

    fn buffer(&mut self, id: u64) -> Result<&mut Buffer> {
        self.buffers
            .get_mut(&id)
            .ok_or_else(|| "unknown Vulkan arena buffer".into())
    }

    fn storage(&mut self, id: u64, offset: usize, bytes: usize) -> Result<&mut Buffer> {
        let b = self.buffer(id)?;
        b.available()?;
        check_range(b.bytes as usize, offset, bytes)?;
        Ok(b)
    }

    fn staging(&mut self, bytes: usize) -> Result<&mut Buffer> {
        // Storage validation bounds the transfer. Keep a single mapped
        // allocation (at most Buffer's 64 MiB limit) across unlike sizes.
        // Copies and host accesses must use only the requested prefix.
        if self.staging.as_ref().is_none_or(|b| b.bytes < bytes as u64) {
            // Drop the old allocation first, even when at the device limit.
            self.staging = None;
            self.staging = Some(self.fresh(bytes, Kind::Staging)?);
        }
        Ok(self.staging.as_mut().unwrap())
    }

    fn submit(&mut self, op: Transfer) -> Result<()> {
        self.failed = true;
        let cmd = self.command;
        let device = &self.ctx.device;
        // Each consumer imports earlier device writes on this queue. A
        // transfer can read or overwrite the result of a compute dispatch.
        let before = vk::MemoryBarrier::default()
            .src_access_mask(Access::TRANSFER_WRITE | Access::HOST_WRITE | Access::SHADER_WRITE)
            .dst_access_mask(Access::TRANSFER_READ | Access::TRANSFER_WRITE);
        let after = vk::MemoryBarrier::default()
            .src_access_mask(Access::TRANSFER_WRITE)
            .dst_access_mask(Access::HOST_READ | Access::HOST_WRITE);
        let begin = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        // SAFETY: only this arena uses the queue and pool. No previous transfer
        // is pending. The source/destination spans are live, aligned, bounded
        // and disjoint, and all buffers support both transfer usages.
        unsafe {
            device
                .begin_command_buffer(cmd, &begin)
                .map_err(command_error)?;
            device.cmd_pipeline_barrier(
                cmd,
                Stage::TRANSFER | Stage::HOST | Stage::COMPUTE_SHADER,
                Stage::TRANSFER,
                vk::DependencyFlags::empty(),
                &[before],
                &[],
                &[],
            );
            match op {
                Transfer::Copy(src, dst, region) => {
                    device.cmd_copy_buffer(cmd, src, dst, &[region])
                }
                Transfer::Fill(dst, offset, bytes, value) => {
                    device.cmd_fill_buffer(cmd, dst, offset, bytes, value)
                }
            }
            device.cmd_pipeline_barrier(
                cmd,
                Stage::TRANSFER,
                Stage::HOST,
                vk::DependencyFlags::empty(),
                &[after],
                &[],
                &[],
            );
            device.end_command_buffer(cmd).map_err(command_error)?;
        }
        self.execute(cmd)
    }

    fn execute(&mut self, cmd: vk::CommandBuffer) -> Result<()> {
        let device = &self.ctx.device;
        let list = [cmd];
        let info = vk::SubmitInfo::default().command_buffers(&list);
        // SAFETY: transfers and dispatches share one exclusive queue and
        // fence. Only a confirmed completion makes the arena usable again.
        unsafe {
            device.reset_fences(&[self.fence]).map_err(command_error)?;
            // On device loss a submit error does not prove the queue is idle.
            self.pending = true;
            device
                .queue_submit(self.ctx.queue, &[info], self.fence)
                .map_err(command_error)?;
            self.submissions = self.submissions.saturating_add(1);
            device
                .wait_for_fences(&[self.fence], true, WAIT_NS)
                .map_err(|e| format!("unconfirmed Vulkan arena submission: {e}"))?;
            self.pending = false;
        }
        self.failed = false;
        Ok(())
    }
}

impl Drop for State {
    fn drop(&mut self) {
        // Kernel command buffers belong to this command pool.
        self.kernels.clear();
        // SAFETY: the arena retains pending state instead of dropping it.
        // Null handles are allowed during partial construction.
        unsafe {
            self.ctx.device.destroy_command_pool(self.pool, None);
            self.ctx.device.destroy_fence(self.fence, None);
        }
    }
}

/// Owns one logical device, command pool, fence and a reusable staging buffer.
/// Methods complete synchronously. An unconfirmed submission closes the arena.
pub struct Arena {
    state: Option<Box<State>>,
    _exclusive: PhantomData<Cell<()>>,
}

// SAFETY: Buffer's NonNull is an exclusive, persistently mapped Vulkan
// allocation with no thread affinity. Moving the owner does not move the
// mapping. Host pointer access requires external synchronization and the
// arena excludes borrowed buffers from other operations until unmap.
// The queue itself requires &mut self. Cell deliberately precludes Sync.
unsafe impl Send for Arena {}

impl Arena {
    /// Open an explicit CPU Vulkan device for tests. A PCI pin is incompatible.
    pub fn software() -> Result<Self> {
        Self::new(Context::software()?)
    }

    /// Open precisely the requested PCI function, rechecking it at creation.
    pub fn open(pci: &str) -> Result<Self> {
        let pin = crate::identity::canonical_pci(pci)?;
        crate::identity::require_pci(Some(&pin))?;
        let index = super::addresses()?
            .iter()
            .position(|p| p.as_deref() == Some(pin.as_str()))
            .ok_or_else(|| format!("no Vulkan adapter for PCI {pin}"))?;
        Self::new(Context::open(index, &pin)?)
    }

    fn new(ctx: Context) -> Result<Self> {
        let mut state = Box::new(State {
            pool: vk::CommandPool::null(),
            command: vk::CommandBuffer::null(),
            fence: vk::Fence::null(),
            pending: false,
            failed: false,
            submissions: 0,
            kernels: HashMap::new(),
            buffers: HashMap::new(),
            cache: reuse::Cache::new(),
            staging: None,
            client: None,
            ctx,
        });
        let device = &state.ctx.device;
        let pool = vk::CommandPoolCreateInfo::default()
            .queue_family_index(state.ctx.family)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        // SAFETY: the Context owns this queue family. The pool frees its
        // primary command buffer, including if fence creation fails.
        unsafe {
            state.pool = device
                .create_command_pool(&pool, None)
                .map_err(command_error)?;
            let info = vk::CommandBufferAllocateInfo::default()
                .command_pool(state.pool)
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_buffer_count(1);
            state.command = device
                .allocate_command_buffers(&info)
                .map_err(command_error)?[0];
            state.fence = device
                .create_fence(&vk::FenceCreateInfo::default(), None)
                .map_err(command_error)?;
        }
        Ok(Self {
            state: Some(state),
            _exclusive: PhantomData,
        })
    }

    fn live(&mut self) -> Result<&mut State> {
        self.state
            .as_deref_mut()
            .filter(|s| !s.failed && !s.pending)
            .ok_or_else(|| "Vulkan arena closed after a queue failure".into())
    }

    /// Each successful operation already waited for its fence.
    pub fn synchronize(&mut self) -> Result<()> {
        self.live().map(|_| ())
    }

    /// Count successful vkQueueSubmit calls across transfers and dispatches.
    pub fn submissions(&self) -> u64 {
        self.state.as_ref().map_or(0, |s| s.submissions)
    }

    /// Allocate zero-initialized storage, bounded by Buffer and device limits.
    pub fn alloc(&mut self, bytes: usize) -> Result<u64> {
        self.allocate(bytes, false)
    }

    /// Allocate zeroed, CPU-visible, cached storage. Coherent memory is
    /// preferred. No implicit fallback or GPU submission occurs here.
    pub fn alloc_shared(&mut self, bytes: usize) -> Result<u64> {
        self.allocate(bytes, true)
    }

    fn allocate(&mut self, bytes: usize, shared: bool) -> Result<u64> {
        let state = self.live()?;
        check_range(state.ctx.limits.max_storage_buffer_range as usize, 0, bytes)?;
        let id = next_id()?;
        if shared {
            let buffer = match state.cache.take(bytes as u64)? {
                Some(buffer) => buffer,
                None => state.fresh(bytes, Kind::Shared)?,
            };
            state.buffers.insert(id, buffer);
            return Ok(id);
        }
        let buffer = state.fresh(bytes, Kind::Storage)?;
        let handle = buffer.handle;
        // Establish ownership before submission, even if initialization fails.
        state.buffers.insert(id, buffer);
        state.submit(Transfer::Fill(handle, 0, bytes as u64, 0))?;
        Ok(id)
    }

    pub fn free(&mut self, id: u64) -> Result<()> {
        let state = self.live()?;
        state.buffer(id)?.available()?;
        // live() excludes pending GPU use. The external pointer lease has
        // ended. Retire the ID before handing ownership to this arena's cache.
        let buffer = state
            .buffers
            .remove(&id)
            .ok_or("unknown Vulkan arena buffer")?;
        state.cache.put(buffer);
        Ok(())
    }

    /// Borrow the entire shared buffer at a 64-byte aligned address.
    /// The caller must externally synchronize raw pointer access, stay
    /// within the requested allocation and stop all access before calling
    /// unmap_shared or dropping this arena. No operation on this buffer is
    /// accepted during the borrow except unmap_shared.
    pub fn map_shared(&mut self, id: u64) -> Result<NonNull<u8>> {
        self.live()?.buffer(id)?.borrow_mapping()
    }

    /// Publish host writes and end the borrow. The private Vulkan mapping
    /// stays resident, but the returned pointer may no longer be accessed.
    pub fn unmap_shared(&mut self, id: u64) -> Result<()> {
        self.live()?.buffer(id)?.return_mapping()
    }

    pub fn write(&mut self, id: u64, offset: usize, data: &[u8]) -> Result<()> {
        let state = self.live()?;
        let dst = state.storage(id, offset, data.len())?;
        if dst.is_mapped() {
            let result = dst.write_at(offset, data);
            state.failed = result.is_err();
            return result;
        }
        let dst = dst.handle;
        let stage = state.staging(data.len())?;
        stage.write_at(0, data)?;
        let src = stage.handle;
        state.submit(Transfer::copy(src, dst, 0, offset, data.len()))
    }

    pub fn read(&mut self, id: u64, offset: usize, out: &mut [u8]) -> Result<()> {
        let state = self.live()?;
        let src = state.storage(id, offset, out.len())?;
        if src.is_mapped() {
            let result = src.read_at(offset, out);
            state.failed = result.is_err();
            return result;
        }
        let src = src.handle;
        let dst = state.staging(out.len())?.handle;
        state.submit(Transfer::copy(src, dst, offset, 0, out.len()))?;
        state.staging(out.len())?.read_at(0, out)
    }

    /// Copy between device buffers, or between disjoint spans of one buffer.
    pub fn copy(
        &mut self,
        src: u64,
        dst: u64,
        src_offset: usize,
        dst_offset: usize,
        bytes: usize,
    ) -> Result<()> {
        let state = self.live()?;
        let from = state.storage(src, src_offset, bytes)?.handle;
        let to = state.storage(dst, dst_offset, bytes)?.handle;
        if src == dst && src_offset.abs_diff(dst_offset) < bytes {
            return Err("overlapping Vulkan copy ranges".into());
        }
        state.submit(Transfer::copy(from, to, src_offset, dst_offset, bytes))
    }

    pub fn fill(&mut self, id: u64, offset: usize, bytes: usize, value: u32) -> Result<()> {
        let state = self.live()?;
        let dst = state.storage(id, offset, bytes)?.handle;
        state.submit(Transfer::Fill(dst, offset as u64, bytes as u64, value))
    }
}

impl Drop for Arena {
    fn drop(&mut self) {
        if self.state.as_ref().is_some_and(|s| s.pending) {
            // A timeout cannot authorize destruction of GPU-visible resources.
            std::mem::forget(self.state.take());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn word_ranges_and_exclusive_owner() {
        fn transferable<T: Send>() {}
        transferable::<Arc<Mutex<Arena>>>();
        assert!(check_range(16, 0, 16).is_ok());
        assert!(check_range(16, 12, 4).is_ok());
        for (offset, size) in [
            (0, 0),
            (0, 2),
            (2, 4),
            (16, 4),
            (12, 8),
            (usize::MAX - 3, 4),
            (8, usize::MAX - 3),
        ] {
            assert!(check_range(16, offset, size).is_err());
        }
    }

    #[test]
    #[ignore = "requires an explicit CPU Vulkan ICD"]
    fn software_staging_reuses_only_the_requested_prefix() -> Result<()> {
        for explicit_sync in [false, true] {
            let mut ctx = Context::software()?;
            if explicit_sync {
                for ty in &mut ctx.memory.memory_types {
                    ty.property_flags &= !vk::MemoryPropertyFlags::HOST_COHERENT;
                }
            }
            let mut arena = Arena::new(ctx)?;
            let large = arena.alloc(4100)?;
            let small = arena.alloc(4)?;
            let mut expected = [0x5a; 4100];
            arena.write(large, 0, &expected)?;
            let stage = arena.live()?.staging.as_ref().unwrap().handle;
            let before = arena.submissions();
            // Capacity in staging is never a substitute for bounds on either
            // storage object. Invalid ranges must not record a transfer.
            assert!(arena.write(small, 0, &[0; 8]).is_err());
            assert!(arena.read(small, 4, &mut [0; 4]).is_err());
            assert!(arena.read(large, 4096, &mut [0; 8]).is_err());
            assert!(arena.write(large, usize::MAX - 3, &[0; 4]).is_err());
            assert_eq!(arena.submissions(), before);
            let mut guard = [0x7b; 6];
            for (id, offset, byte) in [(small, 0, 1), (large, 4096, 2), (large, 4, 3)] {
                arena.write(id, offset, &[byte; 4])?;
                assert!(arena.live()?.staging.as_ref().unwrap().handle == stage);
                arena.read(id, offset, &mut guard[1..5])?;
                assert_eq!(guard, [0x7b, byte, byte, byte, byte, 0x7b]);
                let kept = arena.live()?.staging.as_ref().unwrap();
                assert!(kept.handle == stage && kept.bytes == 4100);
                if id == large {
                    expected[offset..offset + 4].fill(byte);
                }
            }
            let mut got = [0; 4100];
            arena.read(large, 0, &mut got)?;
            assert_eq!(got, expected);
            assert_eq!(arena.submissions(), before + 7);
            arena.free(small)?;
            arena.free(large)?;
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires an explicit CPU Vulkan ICD"]
    fn software_shared_transfers() -> Result<()> {
        for explicit_sync in [false, true] {
            let mut ctx = Context::software()?;
            if explicit_sync {
                // Request real flush/invalidate calls even when this ICD only
                // offers coherent memory. This exercises atom alignment and
                // validation, without emulating a non-coherent physical cache.
                for ty in &mut ctx.memory.memory_types {
                    ty.property_flags &= !vk::MemoryPropertyFlags::HOST_COHERENT;
                }
            }
            let mut arena = Arena::new(ctx)?;
            assert!(arena.alloc_shared(0).is_err());
            assert!(arena.alloc_shared(9).is_err());
            let a = arena.alloc_shared(4100)?;
            let b = arena.alloc_shared(4100)?;
            let mut got = [0xff; 4100];
            arena.read(a, 0, &mut got)?;
            assert_eq!(got, [0; 4100]);
            assert!(arena.write(a, 4096, &[0; 8]).is_err());
            assert!(arena.write(a, 1, &[0; 4]).is_err());
            assert!(arena.read(a, usize::MAX - 3, &mut got).is_err());
            assert!(arena.unmap_shared(a).is_err());
            let ptr = arena.map_shared(a)?;
            assert_eq!(ptr.as_ptr().addr() % 64, 0);
            assert!(arena.map_shared(a).is_err());
            assert!(arena.free(a).is_err());
            assert!(arena.fill(a, 0, 4, 7).is_err());
            assert!(arena.copy(a, b, 0, 0, 4).is_err());
            assert!(arena.copy(b, a, 0, 0, 4).is_err());
            assert!(arena.write(a, 0, &[1; 4]).is_err());
            assert!(arena.read(a, 0, &mut got).is_err());
            // SAFETY: exclusive borrow, last word of the 4100-byte allocation.
            unsafe {
                ptr.cast::<u32>().add(1024).write(0x1234_5678);
            }
            arena.unmap_shared(a)?;
            assert_eq!(arena.submissions(), 0);

            arena.fill(b, 0, 4100, 0x5a5a_5a5a)?;
            arena.copy(a, b, 4096, 64, 4)?;
            // Overwrite the two neighbours of a GPU-updated word, then
            // replace the final word in a partial cache atom.
            arena.write(b, 60, &[0, 1, 2, 3, 4][1..])?;
            arena.write(b, 68, &[5, 6, 7, 8])?;
            arena.write(b, 4096, &[9; 4])?;
            let mut expected = [0x5a; 4100];
            expected[60..64].copy_from_slice(&[1, 2, 3, 4]);
            expected[64..68].copy_from_slice(&0x1234_5678u32.to_ne_bytes());
            expected[68..72].copy_from_slice(&[5, 6, 7, 8]);
            expected[4096..].fill(9);
            arena.read(b, 0, &mut got)?;
            assert_eq!(got, expected);
            assert_eq!(arena.submissions(), 2);
            assert!(arena.live()?.staging.is_none());

            let local = arena.alloc(4100)?;
            assert!(arena.map_shared(local).is_err());
            arena.copy(b, local, 0, 0, 4100)?;
            arena.copy(local, a, 0, 0, 4100)?;
            let readback = arena.map_shared(a)?;
            // SAFETY: complete initialized buffer after the copy fence.
            assert_eq!(
                unsafe { std::slice::from_raw_parts(readback.as_ptr(), 4100) },
                expected
            );
            arena.unmap_shared(a)?;
            assert_eq!(arena.submissions(), 5);
            arena.free(a)?;
            assert!(arena.map_shared(a).is_err());
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires an explicit CPU Vulkan ICD"]
    fn software_arena() {
        let mut arena = Arena::new(Context::software().unwrap()).unwrap();
        assert!(arena.alloc(0).is_err());
        assert!(arena.alloc(5).is_err());
        assert!(arena.alloc(usize::MAX).is_err());
        let src = arena.alloc(8192).unwrap();
        let dst = arena.alloc(8192).unwrap();
        let mut zeros = [0xff; 16];
        arena.read(dst, 4, &mut zeros).unwrap();
        assert_eq!(zeros, [0; 16]);
        arena.fill(dst, 0, 8192, 0x1937cafe).unwrap();
        // Unaligned host slice, aligned Vulkan range spanning a page.
        let input: Vec<u8> = (0..385).map(|i| (i * 13) as u8).collect();
        arena.write(src, 4092, &input[1..]).unwrap();
        let stage = arena.live().unwrap().staging.as_ref().unwrap().handle;
        arena.copy(src, dst, 4092, 4100, 384).unwrap();
        arena.copy(dst, dst, 4100, 0, 384).unwrap();
        assert!(arena.copy(dst, dst, 0, 4, 384).is_err());
        assert!(arena.copy(src, dst, 0, 8192, 4).is_err());
        assert!(arena.write(src, 0, &[1, 2]).is_err());
        assert!(arena.fill(src, 2, 4, 0).is_err());
        assert!(arena.read(src, 8192, &mut zeros).is_err());
        let mut output = [0xff; 385];
        arena.read(dst, 0, &mut output[1..]).unwrap();
        assert_eq!(output[0], 0xff);
        assert_eq!(&output[1..], &input[1..]);
        assert!(arena.live().unwrap().staging.as_ref().unwrap().handle == stage);
        arena.free(src).unwrap();
        assert!(arena.free(src).is_err());
        let replacement = arena.alloc(4).unwrap();
        assert_ne!(replacement, src);
        assert!(arena.copy(src, dst, 0, 0, 4).is_err());
        // Move the whole owner, including mapped memory, to another thread.
        std::thread::spawn(move || {
            let mut got = [0; 392];
            arena.read(dst, 4096, &mut got).unwrap();
            assert_eq!(&got[..4], &0x1937cafeu32.to_ne_bytes());
            assert_eq!(&got[4..388], &input[1..]);
            assert_eq!(&got[388..], &0x1937cafeu32.to_ne_bytes());
            arena.free(dst).unwrap();
            arena.free(replacement).unwrap();
        })
        .join()
        .unwrap();
    }
}
