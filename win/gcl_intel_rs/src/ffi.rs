//! Standard C ABI Level Zero (`ze_*`) entry points backed by [`LevelZeroRuntime`].
//!
//! All exported symbols validate null pointers and null handles safely before dereferencing.

use std::alloc::{Layout, alloc_zeroed, dealloc};
use std::collections::BTreeMap;
use std::ffi::{CStr, c_void};
use std::sync::{Mutex, OnceLock};

use crate::level_zero::{
    CommandListHandle, CommandQueueHandle, ContextHandle, DeviceHandle, DriverHandle, EventHandle,
    EventPoolHandle, FenceHandle, KernelHandle, LevelZeroRuntime, MockXeBackend, ModuleHandle,
    XeBackend, ZeCommandListDesc, ZeCommandQueueDesc, ZeCommandQueueGroupProperties, ZeContextDesc,
    ZeDeviceMemAllocDesc, ZeDeviceMemoryProperties, ZeDeviceP2pProperties, ZeDeviceProperties,
    ZeEventDesc, ZeEventPoolDesc, ZeFenceDesc, ZeGroupCount, ZeHostMemAllocDesc, ZeKernelDesc,
    ZeMemoryAllocProperties, ZeModuleDesc, ZeResult,
};
use crate::virtual_xe::VirtualXeBackend;

pub type ZeDriverHandle = *mut c_void;
pub type ZeDeviceHandle = *mut c_void;
pub type ZeContextHandle = *mut c_void;
pub type ZeModuleHandle = *mut c_void;
pub type ZeKernelHandle = *mut c_void;
pub type ZeCommandQueueHandle = *mut c_void;
pub type ZeCommandListHandle = *mut c_void;
pub type ZeEventPoolHandle = *mut c_void;
pub type ZeEventHandle = *mut c_void;
pub type ZeFenceHandle = *mut c_void;

#[derive(Debug, Clone)]
struct HostAllocMapping {
    os_ptr: usize,
    size: usize,
    layout: Layout,
    virt_va: u64,
}

#[derive(Debug, Clone)]
enum HostSyncDir {
    OsToVirt {
        os_ptr: usize,
        virt_va: u64,
        size: usize,
        is_registered: bool,
    },
    VirtToOs {
        os_ptr: usize,
        virt_va: u64,
        size: usize,
        is_registered: bool,
    },
}

#[derive(Debug, Default)]
struct PendingHostBridge {
    syncs: Vec<HostSyncDir>,
    temp_vas: Vec<u64>,
}

struct VirtualXeFfiState {
    rt: LevelZeroRuntime<VirtualXeBackend>,
    host_allocs: BTreeMap<usize, HostAllocMapping>,
    cmd_list_bridges: BTreeMap<u64, PendingHostBridge>,
    immediate_lists: BTreeMap<u64, usize>,
    list_devices: BTreeMap<u64, usize>,
    queue_devices: BTreeMap<u64, usize>,
}

impl Drop for VirtualXeFfiState {
    fn drop(&mut self) {
        let mappings: Vec<HostAllocMapping> = std::mem::take(&mut self.host_allocs)
            .into_values()
            .collect();
        for m in mappings {
            unsafe {
                dealloc(m.os_ptr as *mut u8, m.layout);
            }
        }
    }
}

impl VirtualXeFfiState {
    fn new() -> Self {
        Self {
            rt: LevelZeroRuntime::new(VirtualXeBackend::default()),
            host_allocs: BTreeMap::new(),
            cmd_list_bridges: BTreeMap::new(),
            immediate_lists: BTreeMap::new(),
            list_devices: BTreeMap::new(),
            queue_devices: BTreeMap::new(),
        }
    }

    fn device_index_for_handle(&self, device: DeviceHandle) -> Result<usize, ZeResult> {
        let raw = device.raw().checked_sub(0x1100).ok_or(ZeResult::ErrorInvalidArgument)?;
        Ok(raw as usize)
    }

    /// Resolves `addr` against registered OS host allocations (`zeMemAllocHost`).
    /// Returns `Ok(Some((virt_va, os_addr)))` if inside a registered host allocation,
    /// `Ok(None)` if not inside any registered host allocation, or `Err(ErrorInvalidSize)`
    /// if `addr` is inside a registered host allocation but `[addr, addr + size)` overruns it.
    fn resolve_host_ptr(&self, addr: u64, size: u64) -> Result<Option<(u64, usize)>, ZeResult> {
        let Ok(addr_usize) = usize::try_from(addr) else {
            return Ok(None);
        };
        let Some((&base, mapping)) = self.host_allocs.range(..=addr_usize).next_back() else {
            return Ok(None);
        };
        let rel = addr_usize - base;
        if rel >= mapping.size {
            return Ok(None);
        }
        let sz = usize::try_from(size).map_err(|_| ZeResult::ErrorInvalidSize)?;
        let end = rel.checked_add(sz).ok_or(ZeResult::ErrorInvalidSize)?;
        if end > mapping.size {
            return Err(ZeResult::ErrorInvalidSize);
        }
        Ok(Some((mapping.virt_va + (rel as u64), addr_usize)))
    }

    fn is_registered_range_alive(&self, os_ptr: usize, size: usize) -> bool {
        let Some((&base, mapping)) = self.host_allocs.range(..=os_ptr).next_back() else {
            return false;
        };
        let rel = os_ptr - base;
        rel < mapping.size && rel.saturating_add(size) <= mapping.size
    }

    fn free_temp_vas(&mut self, temp_vas: Vec<u64>) {
        for va in temp_vas {
            let _ = self.rt.backend_mut().free_mem(va);
        }
    }

    fn free_bridge_temps(&mut self, bridge: PendingHostBridge) {
        self.free_temp_vas(bridge.temp_vas);
    }

    fn sync_immediate_virt_to_os(
        &mut self,
        dev_idx: usize,
        local_syncs: Vec<HostSyncDir>,
        local_temps: Vec<u64>,
    ) -> Result<(), ZeResult> {
        let mut res = Ok(());
        for sync in local_syncs {
            if let HostSyncDir::VirtToOs {
                os_ptr,
                virt_va,
                size: sz,
                ..
            } = sync
            {
                let out_slice = unsafe { std::slice::from_raw_parts_mut(os_ptr as *mut u8, sz) };
                if let Err(e) = self.rt.backend_mut().read_va(dev_idx, virt_va, out_slice) {
                    res = Err(e);
                    break;
                }
            }
        }
        self.free_temp_vas(local_temps);
        res
    }

    fn ze_mem_alloc_host(
        &mut self,
        ctx: ContextHandle,
        desc: &ZeHostMemAllocDesc,
        size: u64,
        alignment: u64,
    ) -> Result<u64, ZeResult> {
        let virt_va = self.rt.ze_mem_alloc_host(ctx, desc, size, alignment)?;
        let alloc_size = match usize::try_from(size) {
            Ok(s) if s > 0 => s,
            _ => {
                let _ = self.rt.ze_mem_free(ctx, virt_va);
                return Err(ZeResult::ErrorOutOfHostMemory);
            }
        };
        let eff_align = if alignment == 0 {
            4096usize
        } else {
            match usize::try_from(alignment) {
                Ok(a) if a.is_power_of_two() => a.max(std::mem::align_of::<u64>()),
                _ => {
                    let _ = self.rt.ze_mem_free(ctx, virt_va);
                    return Err(ZeResult::ErrorUnsupportedAlignment);
                }
            }
        };
        let Ok(layout) = Layout::from_size_align(alloc_size, eff_align) else {
            let _ = self.rt.ze_mem_free(ctx, virt_va);
            return Err(ZeResult::ErrorOutOfHostMemory);
        };
        let os_ptr = unsafe { alloc_zeroed(layout) };
        if os_ptr.is_null() {
            let _ = self.rt.ze_mem_free(ctx, virt_va);
            return Err(ZeResult::ErrorOutOfHostMemory);
        }
        let os_addr = os_ptr as usize;
        self.host_allocs.insert(
            os_addr,
            HostAllocMapping {
                os_ptr: os_addr,
                size: alloc_size,
                layout,
                virt_va,
            },
        );
        Ok(os_addr as u64)
    }

    fn ze_mem_free(&mut self, ctx: ContextHandle, ptr: u64) -> Result<(), ZeResult> {
        if let Ok(addr) = usize::try_from(ptr) {
            if let Some(mapping) = self.host_allocs.remove(&addr) {
                let res = self.rt.ze_mem_free(ctx, mapping.virt_va);
                unsafe {
                    dealloc(mapping.os_ptr as *mut u8, mapping.layout);
                }
                return res;
            }
        }
        self.rt.ze_mem_free(ctx, ptr)
    }

    fn ze_mem_get_alloc_properties(
        &self,
        ctx: ContextHandle,
        ptr: u64,
    ) -> Result<(ZeMemoryAllocProperties, Option<DeviceHandle>), ZeResult> {
        let translated = match self.resolve_host_ptr(ptr, 1) {
            Ok(Some((virt_va, _))) => virt_va,
            _ => ptr,
        };
        self.rt.ze_mem_get_alloc_properties(ctx, translated)
    }

    fn ze_kernel_set_argument_value(
        &mut self,
        kernel: KernelHandle,
        arg_index: u32,
        bytes: &[u8],
    ) -> Result<(), ZeResult> {
        if bytes.len() == 8 {
            let val = u64::from_le_bytes(bytes.try_into().unwrap());
            if let Ok(Some((virt_va, _))) = self.resolve_host_ptr(val, 1) {
                // Sync the registered host allocation into VirtualXe memory so kernel reads see host writes.
                let base_info = self
                    .host_allocs
                    .range(..=(val as usize))
                    .next_back()
                    .map(|(_, m)| (m.os_ptr, m.virt_va, m.size));
                if let Some((os_ptr, base_va, sz)) = base_info {
                    let slice = unsafe { std::slice::from_raw_parts(os_ptr as *const u8, sz) };
                    let _ = self.rt.backend_mut().write_va(0, base_va, slice);
                }
                return self
                    .rt
                    .ze_kernel_set_argument_value(kernel, arg_index, &virt_va.to_le_bytes());
            }
        }
        self.rt.ze_kernel_set_argument_value(kernel, arg_index, bytes)
    }

    fn ze_command_queue_create(
        &mut self,
        ctx: ContextHandle,
        dev: DeviceHandle,
        desc: &ZeCommandQueueDesc,
    ) -> Result<CommandQueueHandle, ZeResult> {
        let dev_idx = self.device_index_for_handle(dev)?;
        let q = self.rt.ze_command_queue_create(ctx, dev, desc)?;
        self.queue_devices.insert(q.raw(), dev_idx);
        Ok(q)
    }

    fn ze_command_queue_destroy(&mut self, q: CommandQueueHandle) -> Result<(), ZeResult> {
        let res = self.rt.ze_command_queue_destroy(q);
        if res.is_ok() {
            self.queue_devices.remove(&q.raw());
        }
        res
    }

    fn ze_command_list_create(
        &mut self,
        ctx: ContextHandle,
        dev: DeviceHandle,
        desc: &ZeCommandListDesc,
    ) -> Result<CommandListHandle, ZeResult> {
        let dev_idx = self.device_index_for_handle(dev)?;
        let list = self.rt.ze_command_list_create(ctx, dev, desc)?;
        self.list_devices.insert(list.raw(), dev_idx);
        Ok(list)
    }

    fn ze_command_list_create_immediate(
        &mut self,
        ctx: ContextHandle,
        dev: DeviceHandle,
        altdesc: &ZeCommandQueueDesc,
    ) -> Result<CommandListHandle, ZeResult> {
        let dev_idx = self.device_index_for_handle(dev)?;
        let list = self.rt.ze_command_list_create_immediate(ctx, dev, altdesc)?;
        self.list_devices.insert(list.raw(), dev_idx);
        self.immediate_lists.insert(list.raw(), dev_idx);
        Ok(list)
    }

    fn ze_command_list_reset(&mut self, list: CommandListHandle) -> Result<(), ZeResult> {
        let res = self.rt.ze_command_list_reset(list);
        if res.is_ok() {
            if let Some(bridge) = self.cmd_list_bridges.remove(&list.raw()) {
                self.free_bridge_temps(bridge);
            }
        }
        res
    }

    fn ze_command_list_destroy(&mut self, list: CommandListHandle) -> Result<(), ZeResult> {
        let res = self.rt.ze_command_list_destroy(list);
        if res.is_ok() {
            self.list_devices.remove(&list.raw());
            self.immediate_lists.remove(&list.raw());
            if let Some(bridge) = self.cmd_list_bridges.remove(&list.raw()) {
                self.free_bridge_temps(bridge);
            }
        }
        res
    }

    fn resolve_copy_src(
        &mut self,
        dev_idx: usize,
        src: u64,
        size: u64,
        local_temps: &mut Vec<u64>,
        local_syncs: &mut Vec<HostSyncDir>,
    ) -> Result<u64, ZeResult> {
        if let Some((virt_va, os_addr)) = self.resolve_host_ptr(src, size)? {
            let sz = size as usize;
            let slice = unsafe { std::slice::from_raw_parts(os_addr as *const u8, sz) };
            self.rt.backend_mut().write_va(dev_idx, virt_va, slice)?;
            local_syncs.push(HostSyncDir::OsToVirt {
                os_ptr: os_addr,
                virt_va,
                size: sz,
                is_registered: true,
            });
            return Ok(virt_va);
        }
        if self.rt.backend().query_alloc(src).is_some() {
            return Ok(src);
        }
        // Unregistered OS heap/stack pointer staging
        let sz = usize::try_from(size).map_err(|_| ZeResult::ErrorOutOfHostMemory)?;
        let os_addr = usize::try_from(src).map_err(|_| ZeResult::ErrorInvalidArgument)?;
        let temp_va = self.rt.backend_mut().alloc_host(size, 4096)?;
        local_temps.push(temp_va);
        let slice = unsafe { std::slice::from_raw_parts(os_addr as *const u8, sz) };
        self.rt.backend_mut().write_va(dev_idx, temp_va, slice)?;
        Ok(temp_va)
    }

    fn resolve_copy_dst(
        &mut self,
        dst: u64,
        size: u64,
        local_temps: &mut Vec<u64>,
        local_syncs: &mut Vec<HostSyncDir>,
    ) -> Result<u64, ZeResult> {
        if let Some((virt_va, os_addr)) = self.resolve_host_ptr(dst, size)? {
            local_syncs.push(HostSyncDir::VirtToOs {
                os_ptr: os_addr,
                virt_va,
                size: size as usize,
                is_registered: true,
            });
            return Ok(virt_va);
        }
        if self.rt.backend().query_alloc(dst).is_some() {
            return Ok(dst);
        }
        // Unregistered OS heap/stack pointer staging
        let sz = usize::try_from(size).map_err(|_| ZeResult::ErrorOutOfHostMemory)?;
        let os_addr = usize::try_from(dst).map_err(|_| ZeResult::ErrorInvalidArgument)?;
        let temp_va = self.rt.backend_mut().alloc_host(size, 4096)?;
        local_temps.push(temp_va);
        local_syncs.push(HostSyncDir::VirtToOs {
            os_ptr: os_addr,
            virt_va: temp_va,
            size: sz,
            is_registered: false,
        });
        Ok(temp_va)
    }

    fn ze_command_list_append_memory_copy(
        &mut self,
        list: CommandListHandle,
        dst: u64,
        src: u64,
        size: u64,
        signal: Option<EventHandle>,
        wait_events: &[EventHandle],
    ) -> Result<(), ZeResult> {
        if size == 0 {
            return self
                .rt
                .ze_command_list_append_memory_copy(list, dst, src, 0, signal, wait_events);
        }
        let dev_idx = *self
            .list_devices
            .get(&list.raw())
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        let mut local_temps = Vec::new();
        let mut local_syncs = Vec::new();

        let resolved_src = match self.resolve_copy_src(dev_idx, src, size, &mut local_temps, &mut local_syncs) {
            Ok(va) => va,
            Err(e) => {
                self.free_temp_vas(local_temps);
                return Err(e);
            }
        };
        let resolved_dst = match self.resolve_copy_dst(dst, size, &mut local_temps, &mut local_syncs) {
            Ok(va) => va,
            Err(e) => {
                self.free_temp_vas(local_temps);
                return Err(e);
            }
        };

        let res = self.rt.ze_command_list_append_memory_copy(
            list,
            resolved_dst,
            resolved_src,
            size,
            signal,
            wait_events,
        );
        if let Err(e) = res {
            self.free_temp_vas(local_temps);
            return Err(e);
        }

        if self.immediate_lists.contains_key(&list.raw()) {
            return self.sync_immediate_virt_to_os(dev_idx, local_syncs, local_temps);
        } else if !local_syncs.is_empty() || !local_temps.is_empty() {
            let bridge = self.cmd_list_bridges.entry(list.raw()).or_default();
            bridge.syncs.extend(local_syncs);
            bridge.temp_vas.extend(local_temps);
        }
        Ok(())
    }

    fn ze_command_list_append_memory_fill(
        &mut self,
        list: CommandListHandle,
        ptr: u64,
        pattern: &[u8],
        size: u64,
        signal: Option<EventHandle>,
        wait_events: &[EventHandle],
    ) -> Result<(), ZeResult> {
        if size == 0 {
            return self
                .rt
                .ze_command_list_append_memory_fill(list, ptr, pattern, 0, signal, wait_events);
        }
        let dev_idx = *self
            .list_devices
            .get(&list.raw())
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        let mut local_temps = Vec::new();
        let mut local_syncs = Vec::new();

        let resolved_dst = match self.resolve_copy_dst(ptr, size, &mut local_temps, &mut local_syncs) {
            Ok(va) => va,
            Err(e) => {
                self.free_temp_vas(local_temps);
                return Err(e);
            }
        };

        let res = self.rt.ze_command_list_append_memory_fill(
            list,
            resolved_dst,
            pattern,
            size,
            signal,
            wait_events,
        );
        if let Err(e) = res {
            self.free_temp_vas(local_temps);
            return Err(e);
        }

        if self.immediate_lists.contains_key(&list.raw()) {
            return self.sync_immediate_virt_to_os(dev_idx, local_syncs, local_temps);
        } else if !local_syncs.is_empty() || !local_temps.is_empty() {
            let bridge = self.cmd_list_bridges.entry(list.raw()).or_default();
            bridge.syncs.extend(local_syncs);
            bridge.temp_vas.extend(local_temps);
        }
        Ok(())
    }

    fn ze_command_queue_execute_command_lists(
        &mut self,
        queue: CommandQueueHandle,
        lists: &[CommandListHandle],
        fence: Option<FenceHandle>,
    ) -> Result<(), ZeResult> {
        let mut pre_syncs: Vec<(usize, usize, u64, usize)> = Vec::new();
        let mut post_syncs: Vec<(usize, usize, u64, usize, bool)> = Vec::new();
        for list in lists {
            let Some(&dev_idx) = self.list_devices.get(&list.raw()) else {
                continue;
            };
            if let Some(bridge) = self.cmd_list_bridges.get(&list.raw()) {
                for s in &bridge.syncs {
                    match *s {
                        HostSyncDir::OsToVirt {
                            os_ptr,
                            virt_va,
                            size,
                            is_registered,
                        } => {
                            if is_registered && self.is_registered_range_alive(os_ptr, size) {
                                pre_syncs.push((dev_idx, os_ptr, virt_va, size));
                            }
                        }
                        HostSyncDir::VirtToOs {
                            os_ptr,
                            virt_va,
                            size,
                            is_registered,
                        } => {
                            post_syncs.push((dev_idx, os_ptr, virt_va, size, is_registered));
                        }
                    }
                }
            }
        }

        for (dev_idx, os_ptr, virt_va, size) in pre_syncs {
            let slice = unsafe { std::slice::from_raw_parts(os_ptr as *const u8, size) };
            self.rt.backend_mut().write_va(dev_idx, virt_va, slice)?;
        }

        self.rt
            .ze_command_queue_execute_command_lists(queue, lists, fence)?;

        for (dev_idx, os_ptr, virt_va, size, is_registered) in post_syncs {
            if !is_registered || self.is_registered_range_alive(os_ptr, size) {
                let out_slice = unsafe { std::slice::from_raw_parts_mut(os_ptr as *mut u8, size) };
                self.rt.backend_mut().read_va(dev_idx, virt_va, out_slice)?;
            }
        }
        Ok(())
    }
}

enum FfiXeRuntime {
    Mock(LevelZeroRuntime<MockXeBackend>),
    VirtualXe(Box<VirtualXeFfiState>),
}

impl FfiXeRuntime {
    fn from_env() -> Self {
        let virtual_env = std::env::var("GCL_INTEL_VIRTUAL_XE").ok();
        let backend_env = std::env::var("GCL_INTEL_BACKEND").ok();
        if should_use_virtual_xe_from(virtual_env.as_deref(), backend_env.as_deref()) {
            Self::new_virtual_xe()
        } else {
            Self::Mock(LevelZeroRuntime::default())
        }
    }

    fn new_virtual_xe() -> Self {
        Self::VirtualXe(Box::new(VirtualXeFfiState::new()))
    }

    fn ze_init(&mut self, flags: u32) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_init(flags),
            Self::VirtualXe(st) => st.rt.ze_init(flags),
        }
    }

    fn ze_driver_get(&self) -> Result<Vec<DriverHandle>, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_driver_get(),
            Self::VirtualXe(st) => st.rt.ze_driver_get(),
        }
    }

    fn ze_device_get(&self, drv: DriverHandle) -> Result<Vec<DeviceHandle>, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_device_get(drv),
            Self::VirtualXe(st) => st.rt.ze_device_get(drv),
        }
    }

    fn ze_device_get_properties(&self, dev: DeviceHandle) -> Result<ZeDeviceProperties, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_device_get_properties(dev),
            Self::VirtualXe(st) => st.rt.ze_device_get_properties(dev),
        }
    }

    fn ze_device_get_memory_properties(
        &self,
        dev: DeviceHandle,
    ) -> Result<Vec<ZeDeviceMemoryProperties>, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_device_get_memory_properties(dev),
            Self::VirtualXe(st) => st.rt.ze_device_get_memory_properties(dev),
        }
    }

    fn ze_device_get_command_queue_group_properties(
        &self,
        dev: DeviceHandle,
    ) -> Result<Vec<ZeCommandQueueGroupProperties>, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_device_get_command_queue_group_properties(dev),
            Self::VirtualXe(st) => st.rt.ze_device_get_command_queue_group_properties(dev),
        }
    }

    fn ze_device_can_access_peer(
        &self,
        dev: DeviceHandle,
        peer: DeviceHandle,
    ) -> Result<bool, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_device_can_access_peer(dev, peer),
            Self::VirtualXe(st) => st.rt.ze_device_can_access_peer(dev, peer),
        }
    }

    fn ze_device_get_p2p_properties(
        &self,
        dev: DeviceHandle,
        peer: DeviceHandle,
    ) -> Result<ZeDeviceP2pProperties, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_device_get_p2p_properties(dev, peer),
            Self::VirtualXe(st) => st.rt.ze_device_get_p2p_properties(dev, peer),
        }
    }

    fn ze_context_create(
        &mut self,
        drv: DriverHandle,
        desc: &ZeContextDesc,
    ) -> Result<ContextHandle, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_context_create(drv, desc),
            Self::VirtualXe(st) => st.rt.ze_context_create(drv, desc),
        }
    }

    fn ze_context_destroy(&mut self, ctx: ContextHandle) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_context_destroy(ctx),
            Self::VirtualXe(st) => st.rt.ze_context_destroy(ctx),
        }
    }

    fn ze_mem_alloc_device(
        &mut self,
        ctx: ContextHandle,
        desc: &ZeDeviceMemAllocDesc,
        size: u64,
        alignment: u64,
        dev: DeviceHandle,
    ) -> Result<u64, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_mem_alloc_device(ctx, desc, size, alignment, dev),
            Self::VirtualXe(st) => st.rt.ze_mem_alloc_device(ctx, desc, size, alignment, dev),
        }
    }

    fn ze_mem_alloc_host(
        &mut self,
        ctx: ContextHandle,
        desc: &ZeHostMemAllocDesc,
        size: u64,
        alignment: u64,
    ) -> Result<u64, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_mem_alloc_host(ctx, desc, size, alignment),
            Self::VirtualXe(st) => st.ze_mem_alloc_host(ctx, desc, size, alignment),
        }
    }

    fn ze_mem_alloc_shared(
        &mut self,
        ctx: ContextHandle,
        ddesc: &ZeDeviceMemAllocDesc,
        hdesc: &ZeHostMemAllocDesc,
        size: u64,
        alignment: u64,
        dev: DeviceHandle,
    ) -> Result<u64, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_mem_alloc_shared(ctx, ddesc, hdesc, size, alignment, dev),
            Self::VirtualXe(st) => st.rt.ze_mem_alloc_shared(ctx, ddesc, hdesc, size, alignment, dev),
        }
    }

    fn ze_mem_get_alloc_properties(
        &self,
        ctx: ContextHandle,
        ptr: u64,
    ) -> Result<(ZeMemoryAllocProperties, Option<DeviceHandle>), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_mem_get_alloc_properties(ctx, ptr),
            Self::VirtualXe(st) => st.ze_mem_get_alloc_properties(ctx, ptr),
        }
    }

    fn ze_mem_free(&mut self, ctx: ContextHandle, ptr: u64) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_mem_free(ctx, ptr),
            Self::VirtualXe(st) => st.ze_mem_free(ctx, ptr),
        }
    }

    fn ze_module_create(
        &mut self,
        ctx: ContextHandle,
        dev: DeviceHandle,
        format: crate::level_zero::ZeModuleFormat,
        bytes: &[u8],
    ) -> Result<ModuleHandle, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_module_create(ctx, dev, format, bytes),
            Self::VirtualXe(st) => st.rt.ze_module_create(ctx, dev, format, bytes),
        }
    }

    fn ze_module_destroy(&mut self, module: ModuleHandle) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_module_destroy(module),
            Self::VirtualXe(st) => st.rt.ze_module_destroy(module),
        }
    }

    fn ze_kernel_create(&mut self, module: ModuleHandle, name: &str) -> Result<KernelHandle, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_kernel_create(module, name),
            Self::VirtualXe(st) => st.rt.ze_kernel_create(module, name),
        }
    }

    fn ze_kernel_destroy(&mut self, kernel: KernelHandle) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_kernel_destroy(kernel),
            Self::VirtualXe(st) => st.rt.ze_kernel_destroy(kernel),
        }
    }

    fn ze_kernel_set_group_size(
        &mut self,
        kernel: KernelHandle,
        x: u32,
        y: u32,
        z: u32,
    ) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_kernel_set_group_size(kernel, x, y, z),
            Self::VirtualXe(st) => st.rt.ze_kernel_set_group_size(kernel, x, y, z),
        }
    }

    fn ze_kernel_set_argument_value(
        &mut self,
        kernel: KernelHandle,
        arg_index: u32,
        bytes: &[u8],
    ) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_kernel_set_argument_value(kernel, arg_index, bytes),
            Self::VirtualXe(st) => st.ze_kernel_set_argument_value(kernel, arg_index, bytes),
        }
    }

    fn ze_command_queue_create(
        &mut self,
        ctx: ContextHandle,
        dev: DeviceHandle,
        desc: &ZeCommandQueueDesc,
    ) -> Result<CommandQueueHandle, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_command_queue_create(ctx, dev, desc),
            Self::VirtualXe(st) => st.ze_command_queue_create(ctx, dev, desc),
        }
    }

    fn ze_command_queue_destroy(&mut self, q: CommandQueueHandle) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_command_queue_destroy(q),
            Self::VirtualXe(st) => st.ze_command_queue_destroy(q),
        }
    }

    fn ze_command_queue_execute_command_lists(
        &mut self,
        queue: CommandQueueHandle,
        lists: &[CommandListHandle],
        fence: Option<FenceHandle>,
    ) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_command_queue_execute_command_lists(queue, lists, fence),
            Self::VirtualXe(st) => st.ze_command_queue_execute_command_lists(queue, lists, fence),
        }
    }

    fn ze_command_queue_synchronize(
        &mut self,
        queue: CommandQueueHandle,
        timeout: u64,
    ) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_command_queue_synchronize(queue, timeout),
            Self::VirtualXe(st) => st.rt.ze_command_queue_synchronize(queue, timeout),
        }
    }

    fn ze_command_list_create(
        &mut self,
        ctx: ContextHandle,
        dev: DeviceHandle,
        desc: &ZeCommandListDesc,
    ) -> Result<CommandListHandle, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_command_list_create(ctx, dev, desc),
            Self::VirtualXe(st) => st.ze_command_list_create(ctx, dev, desc),
        }
    }

    fn ze_command_list_create_immediate(
        &mut self,
        ctx: ContextHandle,
        dev: DeviceHandle,
        altdesc: &ZeCommandQueueDesc,
    ) -> Result<CommandListHandle, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_command_list_create_immediate(ctx, dev, altdesc),
            Self::VirtualXe(st) => st.ze_command_list_create_immediate(ctx, dev, altdesc),
        }
    }

    fn ze_command_list_destroy(&mut self, list: CommandListHandle) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_command_list_destroy(list),
            Self::VirtualXe(st) => st.ze_command_list_destroy(list),
        }
    }

    fn ze_command_list_close(&mut self, list: CommandListHandle) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_command_list_close(list),
            Self::VirtualXe(st) => st.rt.ze_command_list_close(list),
        }
    }

    fn ze_command_list_reset(&mut self, list: CommandListHandle) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_command_list_reset(list),
            Self::VirtualXe(st) => st.ze_command_list_reset(list),
        }
    }

    fn ze_command_list_append_launch_kernel(
        &mut self,
        list: CommandListHandle,
        kernel: KernelHandle,
        group_count: ZeGroupCount,
        signal: Option<EventHandle>,
        wait_events: &[EventHandle],
    ) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => {
                rt.ze_command_list_append_launch_kernel(list, kernel, group_count, signal, wait_events)
            }
            Self::VirtualXe(st) => st
                .rt
                .ze_command_list_append_launch_kernel(list, kernel, group_count, signal, wait_events),
        }
    }

    fn ze_command_list_append_memory_copy(
        &mut self,
        list: CommandListHandle,
        dst: u64,
        src: u64,
        size: u64,
        signal: Option<EventHandle>,
        wait_events: &[EventHandle],
    ) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => {
                rt.ze_command_list_append_memory_copy(list, dst, src, size, signal, wait_events)
            }
            Self::VirtualXe(st) => {
                st.ze_command_list_append_memory_copy(list, dst, src, size, signal, wait_events)
            }
        }
    }

    fn ze_command_list_append_barrier(
        &mut self,
        list: CommandListHandle,
        signal: Option<EventHandle>,
        waits: &[EventHandle],
    ) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_command_list_append_barrier(list, signal, waits),
            Self::VirtualXe(st) => st.rt.ze_command_list_append_barrier(list, signal, waits),
        }
    }

    fn ze_command_list_append_memory_fill(
        &mut self,
        list: CommandListHandle,
        ptr: u64,
        pattern: &[u8],
        size: u64,
        signal: Option<EventHandle>,
        waits: &[EventHandle],
    ) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => {
                rt.ze_command_list_append_memory_fill(list, ptr, pattern, size, signal, waits)
            }
            Self::VirtualXe(st) => {
                st.ze_command_list_append_memory_fill(list, ptr, pattern, size, signal, waits)
            }
        }
    }

    fn ze_fence_create(
        &mut self,
        queue: CommandQueueHandle,
        desc: &ZeFenceDesc,
    ) -> Result<FenceHandle, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_fence_create(queue, desc),
            Self::VirtualXe(st) => st.rt.ze_fence_create(queue, desc),
        }
    }

    fn ze_fence_host_synchronize(&mut self, fence: FenceHandle, timeout: u64) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_fence_host_synchronize(fence, timeout),
            Self::VirtualXe(st) => st.rt.ze_fence_host_synchronize(fence, timeout),
        }
    }

    fn ze_fence_destroy(&mut self, fence: FenceHandle) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_fence_destroy(fence),
            Self::VirtualXe(st) => st.rt.ze_fence_destroy(fence),
        }
    }

    fn ze_fence_query_status(&self, fence: FenceHandle) -> Result<ZeResult, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_fence_query_status(fence),
            Self::VirtualXe(st) => st.rt.ze_fence_query_status(fence),
        }
    }

    fn ze_fence_reset(&mut self, fence: FenceHandle) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_fence_reset(fence),
            Self::VirtualXe(st) => st.rt.ze_fence_reset(fence),
        }
    }

    fn ze_event_pool_create(
        &mut self,
        ctx: ContextHandle,
        desc: &ZeEventPoolDesc,
    ) -> Result<EventPoolHandle, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_event_pool_create(ctx, desc),
            Self::VirtualXe(st) => st.rt.ze_event_pool_create(ctx, desc),
        }
    }

    fn ze_event_pool_destroy(&mut self, pool: EventPoolHandle) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_event_pool_destroy(pool),
            Self::VirtualXe(st) => st.rt.ze_event_pool_destroy(pool),
        }
    }

    fn ze_event_create(
        &mut self,
        pool: EventPoolHandle,
        desc: &ZeEventDesc,
    ) -> Result<EventHandle, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_event_create(pool, desc),
            Self::VirtualXe(st) => st.rt.ze_event_create(pool, desc),
        }
    }

    fn ze_event_destroy(&mut self, ev: EventHandle) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_event_destroy(ev),
            Self::VirtualXe(st) => st.rt.ze_event_destroy(ev),
        }
    }

    fn ze_event_host_signal(&mut self, ev: EventHandle) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_event_host_signal(ev),
            Self::VirtualXe(st) => st.rt.ze_event_host_signal(ev),
        }
    }

    fn ze_event_query_status(&self, ev: EventHandle) -> Result<ZeResult, ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_event_query_status(ev),
            Self::VirtualXe(st) => st.rt.ze_event_query_status(ev),
        }
    }

    fn ze_event_host_synchronize(&self, ev: EventHandle, timeout: u64) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_event_host_synchronize(ev, timeout),
            Self::VirtualXe(st) => st.rt.ze_event_host_synchronize(ev, timeout),
        }
    }

    fn ze_event_host_reset(&mut self, ev: EventHandle) -> Result<(), ZeResult> {
        match self {
            Self::Mock(rt) => rt.ze_event_host_reset(ev),
            Self::VirtualXe(st) => st.rt.ze_event_host_reset(ev),
        }
    }
}

fn should_use_virtual_xe_from(virtual_xe_env: Option<&str>, backend_env: Option<&str>) -> bool {
    if let Some(v) = backend_env {
        let trimmed = v.trim();
        if trimmed.eq_ignore_ascii_case("virtual") || trimmed.eq_ignore_ascii_case("virtual_xe") {
            return true;
        }
        if trimmed.eq_ignore_ascii_case("mock") {
            return false;
        }
    }
    if let Some(v) = virtual_xe_env {
        let trimmed = v.trim();
        if trimmed == "1" || trimmed.eq_ignore_ascii_case("true") {
            return true;
        }
    }
    false
}

static RUNTIME: OnceLock<Mutex<FfiXeRuntime>> = OnceLock::new();

fn runtime() -> &'static Mutex<FfiXeRuntime> {
    RUNTIME.get_or_init(|| Mutex::new(FfiXeRuntime::from_env()))
}

fn to_ptr(id: u64) -> *mut c_void {
    id as usize as *mut c_void
}

fn from_ptr(ptr: *mut c_void) -> Result<u64, ZeResult> {
    if ptr.is_null() {
        Err(ZeResult::ErrorInvalidNullHandle)
    } else {
        Ok(ptr as usize as u64)
    }
}

fn to_ze_result<T>(res: Result<T, ZeResult>) -> ZeResult {
    match res {
        Ok(_) => ZeResult::Success,
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeInit(flags: u32) -> ZeResult {
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_init(flags))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeDriverGet(
    p_count: *mut u32,
    ph_drivers: *mut ZeDriverHandle,
) -> ZeResult {
    if p_count.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    let drivers = match rt.ze_driver_get() {
        Ok(d) => d,
        Err(e) => return e,
    };
    unsafe {
        if ph_drivers.is_null() {
            *p_count = drivers.len() as u32;
            return ZeResult::Success;
        }
        let requested = *p_count as usize;
        let to_copy = requested.min(drivers.len());
        for (i, d) in drivers.iter().take(to_copy).enumerate() {
            *ph_drivers.add(i) = to_ptr(d.raw());
        }
        *p_count = to_copy as u32;
    }
    ZeResult::Success
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeDeviceGet(
    h_driver: ZeDriverHandle,
    p_count: *mut u32,
    ph_devices: *mut ZeDeviceHandle,
) -> ZeResult {
    let drv = match from_ptr(h_driver) {
        Ok(id) => DriverHandle(id),
        Err(e) => return e,
    };
    if p_count.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    let devices = match rt.ze_device_get(drv) {
        Ok(d) => d,
        Err(e) => return e,
    };
    unsafe {
        if ph_devices.is_null() {
            *p_count = devices.len() as u32;
            return ZeResult::Success;
        }
        let requested = *p_count as usize;
        let to_copy = requested.min(devices.len());
        for (i, d) in devices.iter().take(to_copy).enumerate() {
            *ph_devices.add(i) = to_ptr(d.raw());
        }
        *p_count = to_copy as u32;
    }
    ZeResult::Success
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeDeviceGetProperties(
    h_device: ZeDeviceHandle,
    p_device_properties: *mut ZeDeviceProperties,
) -> ZeResult {
    let dev = match from_ptr(h_device) {
        Ok(id) => DeviceHandle(id),
        Err(e) => return e,
    };
    if p_device_properties.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_device_get_properties(dev) {
        Ok(props) => {
            unsafe {
                *p_device_properties = props;
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeDeviceGetMemoryProperties(
    h_device: ZeDeviceHandle,
    p_count: *mut u32,
    p_mem_properties: *mut ZeDeviceMemoryProperties,
) -> ZeResult {
    let dev = match from_ptr(h_device) {
        Ok(id) => DeviceHandle(id),
        Err(e) => return e,
    };
    if p_count.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    let props = match rt.ze_device_get_memory_properties(dev) {
        Ok(p) => p,
        Err(e) => return e,
    };
    unsafe {
        if p_mem_properties.is_null() {
            *p_count = props.len() as u32;
            return ZeResult::Success;
        }
        let requested = *p_count as usize;
        let to_copy = requested.min(props.len());
        for (i, p) in props.iter().take(to_copy).enumerate() {
            *p_mem_properties.add(i) = *p;
        }
        *p_count = to_copy as u32;
    }
    ZeResult::Success
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeContextCreate(
    h_driver: ZeDriverHandle,
    desc: *const ZeContextDesc,
    ph_context: *mut ZeContextHandle,
) -> ZeResult {
    let drv = match from_ptr(h_driver) {
        Ok(id) => DriverHandle(id),
        Err(e) => return e,
    };
    if desc.is_null() || ph_context.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    let desc_ref = unsafe { &*desc };
    match rt.ze_context_create(drv, desc_ref) {
        Ok(h) => {
            unsafe {
                *ph_context = to_ptr(h.raw());
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeContextDestroy(h_context: ZeContextHandle) -> ZeResult {
    let ctx = match from_ptr(h_context) {
        Ok(id) => ContextHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_context_destroy(ctx))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeMemAllocDevice(
    h_context: ZeContextHandle,
    device_desc: *const ZeDeviceMemAllocDesc,
    size: usize,
    alignment: usize,
    h_device: ZeDeviceHandle,
    pptr: *mut *mut c_void,
) -> ZeResult {
    let ctx = match from_ptr(h_context) {
        Ok(id) => ContextHandle(id),
        Err(e) => return e,
    };
    let dev = match from_ptr(h_device) {
        Ok(id) => DeviceHandle(id),
        Err(e) => return e,
    };
    if device_desc.is_null() || pptr.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    let desc_ref = unsafe { &*device_desc };
    match rt.ze_mem_alloc_device(ctx, desc_ref, size as u64, alignment as u64, dev) {
        Ok(addr) => {
            unsafe {
                *pptr = to_ptr(addr);
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeMemFree(h_context: ZeContextHandle, ptr: *mut c_void) -> ZeResult {
    let ctx = match from_ptr(h_context) {
        Ok(id) => ContextHandle(id),
        Err(e) => return e,
    };
    if ptr.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_mem_free(ctx, ptr as usize as u64))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeModuleCreate(
    h_context: ZeContextHandle,
    h_device: ZeDeviceHandle,
    desc: *const ZeModuleDesc,
    ph_module: *mut ZeModuleHandle,
    _ph_build_log: *mut *mut c_void,
) -> ZeResult {
    let ctx = match from_ptr(h_context) {
        Ok(id) => ContextHandle(id),
        Err(e) => return e,
    };
    let dev = match from_ptr(h_device) {
        Ok(id) => DeviceHandle(id),
        Err(e) => return e,
    };
    if desc.is_null() || ph_module.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let desc_ref = unsafe { &*desc };
    if desc_ref.p_input_module.is_null() || desc_ref.input_size == 0 {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let bytes = unsafe { std::slice::from_raw_parts(desc_ref.p_input_module, desc_ref.input_size) };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_module_create(ctx, dev, desc_ref.format, bytes) {
        Ok(h) => {
            unsafe {
                *ph_module = to_ptr(h.raw());
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeModuleDestroy(h_module: ZeModuleHandle) -> ZeResult {
    let module = match from_ptr(h_module) {
        Ok(id) => ModuleHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_module_destroy(module))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeKernelCreate(
    h_module: ZeModuleHandle,
    desc: *const ZeKernelDesc,
    ph_kernel: *mut ZeKernelHandle,
) -> ZeResult {
    let module = match from_ptr(h_module) {
        Ok(id) => ModuleHandle(id),
        Err(e) => return e,
    };
    if desc.is_null() || ph_kernel.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let desc_ref = unsafe { &*desc };
    if desc_ref.p_kernel_name.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let kname = match unsafe { CStr::from_ptr(desc_ref.p_kernel_name) }.to_str() {
        Ok(s) => s,
        Err(_) => return ZeResult::ErrorInvalidKernelName,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_kernel_create(module, kname) {
        Ok(h) => {
            unsafe {
                *ph_kernel = to_ptr(h.raw());
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeKernelDestroy(h_kernel: ZeKernelHandle) -> ZeResult {
    let kernel = match from_ptr(h_kernel) {
        Ok(id) => KernelHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_kernel_destroy(kernel))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeKernelSetArgumentValue(
    h_kernel: ZeKernelHandle,
    arg_index: u32,
    arg_size: usize,
    p_arg_value: *const c_void,
) -> ZeResult {
    let kernel = match from_ptr(h_kernel) {
        Ok(id) => KernelHandle(id),
        Err(e) => return e,
    };
    if p_arg_value.is_null() || arg_size == 0 {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let bytes = unsafe { std::slice::from_raw_parts(p_arg_value.cast::<u8>(), arg_size) };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_kernel_set_argument_value(kernel, arg_index, bytes))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeCommandQueueCreate(
    h_context: ZeContextHandle,
    h_device: ZeDeviceHandle,
    desc: *const ZeCommandQueueDesc,
    ph_command_queue: *mut ZeCommandQueueHandle,
) -> ZeResult {
    let ctx = match from_ptr(h_context) {
        Ok(id) => ContextHandle(id),
        Err(e) => return e,
    };
    let dev = match from_ptr(h_device) {
        Ok(id) => DeviceHandle(id),
        Err(e) => return e,
    };
    if desc.is_null() || ph_command_queue.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let desc_ref = unsafe { &*desc };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_command_queue_create(ctx, dev, desc_ref) {
        Ok(h) => {
            unsafe {
                *ph_command_queue = to_ptr(h.raw());
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeCommandQueueDestroy(h_command_queue: ZeCommandQueueHandle) -> ZeResult {
    let q = match from_ptr(h_command_queue) {
        Ok(id) => CommandQueueHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_command_queue_destroy(q))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeCommandListCreate(
    h_context: ZeContextHandle,
    h_device: ZeDeviceHandle,
    desc: *const ZeCommandListDesc,
    ph_command_list: *mut ZeCommandListHandle,
) -> ZeResult {
    let ctx = match from_ptr(h_context) {
        Ok(id) => ContextHandle(id),
        Err(e) => return e,
    };
    let dev = match from_ptr(h_device) {
        Ok(id) => DeviceHandle(id),
        Err(e) => return e,
    };
    if desc.is_null() || ph_command_list.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let desc_ref = unsafe { &*desc };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_command_list_create(ctx, dev, desc_ref) {
        Ok(h) => {
            unsafe {
                *ph_command_list = to_ptr(h.raw());
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeCommandListDestroy(h_command_list: ZeCommandListHandle) -> ZeResult {
    let list = match from_ptr(h_command_list) {
        Ok(id) => CommandListHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_command_list_destroy(list))
}

fn collect_wait_events(
    num_wait_events: u32,
    ph_wait_events: *mut ZeEventHandle,
) -> Result<Vec<EventHandle>, ZeResult> {
    if num_wait_events == 0 {
        return Ok(Vec::new());
    }
    if ph_wait_events.is_null() {
        return Err(ZeResult::ErrorInvalidNullPointer);
    }
    let mut out = Vec::with_capacity(num_wait_events as usize);
    for i in 0..num_wait_events as usize {
        let raw = unsafe { *ph_wait_events.add(i) };
        out.push(EventHandle(from_ptr(raw)?));
    }
    Ok(out)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeCommandListAppendLaunchKernel(
    h_command_list: ZeCommandListHandle,
    h_kernel: ZeKernelHandle,
    p_launch_func_args: *const ZeGroupCount,
    h_signal_event: ZeEventHandle,
    num_wait_events: u32,
    ph_wait_events: *mut ZeEventHandle,
) -> ZeResult {
    let list = match from_ptr(h_command_list) {
        Ok(id) => CommandListHandle(id),
        Err(e) => return e,
    };
    let kernel = match from_ptr(h_kernel) {
        Ok(id) => KernelHandle(id),
        Err(e) => return e,
    };
    if p_launch_func_args.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let wait_events = match collect_wait_events(num_wait_events, ph_wait_events) {
        Ok(w) => w,
        Err(e) => return e,
    };
    let signal = if h_signal_event.is_null() {
        None
    } else {
        Some(EventHandle(h_signal_event as usize as u64))
    };
    let group_count = unsafe { *p_launch_func_args };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_command_list_append_launch_kernel(
        list,
        kernel,
        group_count,
        signal,
        &wait_events,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeCommandListAppendMemoryCopy(
    h_command_list: ZeCommandListHandle,
    dstptr: *mut c_void,
    srcptr: *const c_void,
    size: usize,
    h_signal_event: ZeEventHandle,
    num_wait_events: u32,
    ph_wait_events: *mut ZeEventHandle,
) -> ZeResult {
    let list = match from_ptr(h_command_list) {
        Ok(id) => CommandListHandle(id),
        Err(e) => return e,
    };
    if dstptr.is_null() || srcptr.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let wait_events = match collect_wait_events(num_wait_events, ph_wait_events) {
        Ok(w) => w,
        Err(e) => return e,
    };
    let signal = if h_signal_event.is_null() {
        None
    } else {
        Some(EventHandle(h_signal_event as usize as u64))
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_command_list_append_memory_copy(
        list,
        dstptr as usize as u64,
        srcptr as usize as u64,
        size as u64,
        signal,
        &wait_events,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeCommandListClose(h_command_list: ZeCommandListHandle) -> ZeResult {
    let list = match from_ptr(h_command_list) {
        Ok(id) => CommandListHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_command_list_close(list))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeCommandQueueExecuteCommandLists(
    h_command_queue: ZeCommandQueueHandle,
    num_command_lists: u32,
    ph_command_lists: *mut ZeCommandListHandle,
    h_fence: ZeFenceHandle,
) -> ZeResult {
    let queue = match from_ptr(h_command_queue) {
        Ok(id) => CommandQueueHandle(id),
        Err(e) => return e,
    };
    if num_command_lists == 0 {
        return ZeResult::ErrorInvalidSize;
    }
    if ph_command_lists.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let mut lists = Vec::with_capacity(num_command_lists as usize);
    for i in 0..num_command_lists as usize {
        let raw = unsafe { *ph_command_lists.add(i) };
        match from_ptr(raw) {
            Ok(id) => lists.push(CommandListHandle(id)),
            Err(e) => return e,
        }
    }
    let fence = if h_fence.is_null() {
        None
    } else {
        Some(FenceHandle(h_fence as usize as u64))
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_command_queue_execute_command_lists(queue, &lists, fence))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeCommandQueueSynchronize(
    h_command_queue: ZeCommandQueueHandle,
    timeout: u64,
) -> ZeResult {
    let queue = match from_ptr(h_command_queue) {
        Ok(id) => CommandQueueHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_command_queue_synchronize(queue, timeout))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeFenceCreate(
    h_command_queue: ZeCommandQueueHandle,
    desc: *const ZeFenceDesc,
    ph_fence: *mut ZeFenceHandle,
) -> ZeResult {
    let queue = match from_ptr(h_command_queue) {
        Ok(id) => CommandQueueHandle(id),
        Err(e) => return e,
    };
    if desc.is_null() || ph_fence.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let desc_ref = unsafe { &*desc };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_fence_create(queue, desc_ref) {
        Ok(h) => {
            unsafe {
                *ph_fence = to_ptr(h.raw());
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeFenceHostSynchronize(h_fence: ZeFenceHandle, timeout: u64) -> ZeResult {
    let fence = match from_ptr(h_fence) {
        Ok(id) => FenceHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_fence_host_synchronize(fence, timeout))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeFenceDestroy(h_fence: ZeFenceHandle) -> ZeResult {
    let fence = match from_ptr(h_fence) {
        Ok(id) => FenceHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_fence_destroy(fence))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeFenceQueryStatus(h_fence: ZeFenceHandle) -> ZeResult {
    let fence = match from_ptr(h_fence) {
        Ok(id) => FenceHandle(id),
        Err(e) => return e,
    };
    let rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_fence_query_status(fence) {
        Ok(status) => status,
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeFenceReset(h_fence: ZeFenceHandle) -> ZeResult {
    let fence = match from_ptr(h_fence) {
        Ok(id) => FenceHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_fence_reset(fence))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeDeviceGetCommandQueueGroupProperties(
    h_device: ZeDeviceHandle,
    p_count: *mut u32,
    p_props: *mut ZeCommandQueueGroupProperties,
) -> ZeResult {
    let dev = match from_ptr(h_device) {
        Ok(id) => DeviceHandle(id),
        Err(e) => return e,
    };
    if p_count.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    let props = match rt.ze_device_get_command_queue_group_properties(dev) {
        Ok(p) => p,
        Err(e) => return e,
    };
    unsafe {
        if p_props.is_null() {
            *p_count = props.len() as u32;
        } else {
            let cap = (*p_count as usize).min(props.len());
            for (i, p) in props.iter().take(cap).enumerate() {
                *p_props.add(i) = *p;
            }
            *p_count = cap as u32;
        }
    }
    ZeResult::Success
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeDeviceCanAccessPeer(
    h_device: ZeDeviceHandle,
    h_peer_device: ZeDeviceHandle,
    p_value: *mut u8,
) -> ZeResult {
    let dev = match from_ptr(h_device) {
        Ok(id) => DeviceHandle(id),
        Err(e) => return e,
    };
    let peer = match from_ptr(h_peer_device) {
        Ok(id) => DeviceHandle(id),
        Err(e) => return e,
    };
    if p_value.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_device_can_access_peer(dev, peer) {
        Ok(can) => {
            unsafe {
                *p_value = u8::from(can);
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeDeviceGetP2PProperties(
    h_device: ZeDeviceHandle,
    h_peer_device: ZeDeviceHandle,
    p_p2p_properties: *mut ZeDeviceP2pProperties,
) -> ZeResult {
    let dev = match from_ptr(h_device) {
        Ok(id) => DeviceHandle(id),
        Err(e) => return e,
    };
    let peer = match from_ptr(h_peer_device) {
        Ok(id) => DeviceHandle(id),
        Err(e) => return e,
    };
    if p_p2p_properties.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_device_get_p2p_properties(dev, peer) {
        Ok(props) => {
            unsafe {
                *p_p2p_properties = props;
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeMemAllocHost(
    h_context: ZeContextHandle,
    host_desc: *const ZeHostMemAllocDesc,
    size: usize,
    alignment: usize,
    pptr: *mut *mut c_void,
) -> ZeResult {
    let ctx = match from_ptr(h_context) {
        Ok(id) => ContextHandle(id),
        Err(e) => return e,
    };
    if host_desc.is_null() || pptr.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let desc_ref = unsafe { &*host_desc };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_mem_alloc_host(ctx, desc_ref, size as u64, alignment as u64) {
        Ok(va) => {
            unsafe {
                *pptr = to_ptr(va);
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeMemAllocShared(
    h_context: ZeContextHandle,
    device_desc: *const ZeDeviceMemAllocDesc,
    host_desc: *const ZeHostMemAllocDesc,
    size: usize,
    alignment: usize,
    h_device: ZeDeviceHandle,
    pptr: *mut *mut c_void,
) -> ZeResult {
    let ctx = match from_ptr(h_context) {
        Ok(id) => ContextHandle(id),
        Err(e) => return e,
    };
    let dev = match from_ptr(h_device) {
        Ok(id) => DeviceHandle(id),
        Err(e) => return e,
    };
    if device_desc.is_null() || host_desc.is_null() || pptr.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let dref = unsafe { &*device_desc };
    let href = unsafe { &*host_desc };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_mem_alloc_shared(ctx, dref, href, size as u64, alignment as u64, dev) {
        Ok(va) => {
            unsafe {
                *pptr = to_ptr(va);
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeMemGetAllocProperties(
    h_context: ZeContextHandle,
    ptr: *const c_void,
    p_mem_alloc_properties: *mut ZeMemoryAllocProperties,
    ph_device: *mut ZeDeviceHandle,
) -> ZeResult {
    let ctx = match from_ptr(h_context) {
        Ok(id) => ContextHandle(id),
        Err(e) => return e,
    };
    if p_mem_alloc_properties.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_mem_get_alloc_properties(ctx, ptr as usize as u64) {
        Ok((props, dev)) => {
            unsafe {
                *p_mem_alloc_properties = props;
                if !ph_device.is_null() {
                    *ph_device = dev.map_or(std::ptr::null_mut(), |d| to_ptr(d.raw()));
                }
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeKernelSetGroupSize(
    h_kernel: ZeKernelHandle,
    group_size_x: u32,
    group_size_y: u32,
    group_size_z: u32,
) -> ZeResult {
    let kernel = match from_ptr(h_kernel) {
        Ok(id) => KernelHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_kernel_set_group_size(kernel, group_size_x, group_size_y, group_size_z))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeCommandListCreateImmediate(
    h_context: ZeContextHandle,
    h_device: ZeDeviceHandle,
    altdesc: *const ZeCommandQueueDesc,
    ph_command_list: *mut ZeCommandListHandle,
) -> ZeResult {
    let ctx = match from_ptr(h_context) {
        Ok(id) => ContextHandle(id),
        Err(e) => return e,
    };
    let dev = match from_ptr(h_device) {
        Ok(id) => DeviceHandle(id),
        Err(e) => return e,
    };
    if altdesc.is_null() || ph_command_list.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let desc_ref = unsafe { &*altdesc };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_command_list_create_immediate(ctx, dev, desc_ref) {
        Ok(h) => {
            unsafe {
                *ph_command_list = to_ptr(h.raw());
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeCommandListReset(h_command_list: ZeCommandListHandle) -> ZeResult {
    let list = match from_ptr(h_command_list) {
        Ok(id) => CommandListHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_command_list_reset(list))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeCommandListAppendBarrier(
    h_command_list: ZeCommandListHandle,
    h_signal_event: ZeEventHandle,
    num_wait_events: u32,
    ph_wait_events: *mut ZeEventHandle,
) -> ZeResult {
    let list = match from_ptr(h_command_list) {
        Ok(id) => CommandListHandle(id),
        Err(e) => return e,
    };
    if num_wait_events > 0 && ph_wait_events.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let signal = if h_signal_event.is_null() {
        None
    } else {
        Some(EventHandle(h_signal_event as usize as u64))
    };
    let mut waits = Vec::with_capacity(num_wait_events as usize);
    for i in 0..num_wait_events as usize {
        let ev = unsafe { *ph_wait_events.add(i) };
        if ev.is_null() {
            return ZeResult::ErrorInvalidNullHandle;
        }
        waits.push(EventHandle(ev as usize as u64));
    }
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_command_list_append_barrier(list, signal, &waits))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeCommandListAppendMemoryFill(
    h_command_list: ZeCommandListHandle,
    ptr: *mut c_void,
    pattern: *const c_void,
    pattern_size: usize,
    size: usize,
    h_signal_event: ZeEventHandle,
    num_wait_events: u32,
    ph_wait_events: *mut ZeEventHandle,
) -> ZeResult {
    let list = match from_ptr(h_command_list) {
        Ok(id) => CommandListHandle(id),
        Err(e) => return e,
    };
    if ptr.is_null() || pattern.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    if num_wait_events > 0 && ph_wait_events.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    if pattern_size == 0 || !pattern_size.is_power_of_two() || pattern_size > 4096 {
        return ZeResult::ErrorInvalidSize;
    }
    if size % pattern_size != 0 {
        return ZeResult::ErrorInvalidSize;
    }
    let pat_slice = unsafe { std::slice::from_raw_parts(pattern as *const u8, pattern_size) };
    let signal = if h_signal_event.is_null() {
        None
    } else {
        Some(EventHandle(h_signal_event as usize as u64))
    };
    let mut waits = Vec::with_capacity(num_wait_events as usize);
    for i in 0..num_wait_events as usize {
        let ev = unsafe { *ph_wait_events.add(i) };
        if ev.is_null() {
            return ZeResult::ErrorInvalidNullHandle;
        }
        waits.push(EventHandle(ev as usize as u64));
    }
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_command_list_append_memory_fill(
        list,
        ptr as usize as u64,
        pat_slice,
        size as u64,
        signal,
        &waits,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeEventPoolCreate(
    h_context: ZeContextHandle,
    desc: *const ZeEventPoolDesc,
    _num_devices: u32,
    _ph_devices: *mut ZeDeviceHandle,
    ph_event_pool: *mut ZeEventPoolHandle,
) -> ZeResult {
    let ctx = match from_ptr(h_context) {
        Ok(id) => ContextHandle(id),
        Err(e) => return e,
    };
    if desc.is_null() || ph_event_pool.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let desc_ref = unsafe { &*desc };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_event_pool_create(ctx, desc_ref) {
        Ok(h) => {
            unsafe {
                *ph_event_pool = to_ptr(h.raw());
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeEventPoolDestroy(h_event_pool: ZeEventPoolHandle) -> ZeResult {
    let pool = match from_ptr(h_event_pool) {
        Ok(id) => EventPoolHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_event_pool_destroy(pool))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeEventCreate(
    h_event_pool: ZeEventPoolHandle,
    desc: *const ZeEventDesc,
    ph_event: *mut ZeEventHandle,
) -> ZeResult {
    let pool = match from_ptr(h_event_pool) {
        Ok(id) => EventPoolHandle(id),
        Err(e) => return e,
    };
    if desc.is_null() || ph_event.is_null() {
        return ZeResult::ErrorInvalidNullPointer;
    }
    let desc_ref = unsafe { &*desc };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_event_create(pool, desc_ref) {
        Ok(h) => {
            unsafe {
                *ph_event = to_ptr(h.raw());
            }
            ZeResult::Success
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeEventDestroy(h_event: ZeEventHandle) -> ZeResult {
    let ev = match from_ptr(h_event) {
        Ok(id) => EventHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_event_destroy(ev))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeEventHostSignal(h_event: ZeEventHandle) -> ZeResult {
    let ev = match from_ptr(h_event) {
        Ok(id) => EventHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_event_host_signal(ev))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeEventQueryStatus(h_event: ZeEventHandle) -> ZeResult {
    let ev = match from_ptr(h_event) {
        Ok(id) => EventHandle(id),
        Err(e) => return e,
    };
    let rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    match rt.ze_event_query_status(ev) {
        Ok(st) => st,
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeEventHostSynchronize(h_event: ZeEventHandle, timeout: u64) -> ZeResult {
    let ev = match from_ptr(h_event) {
        Ok(id) => EventHandle(id),
        Err(e) => return e,
    };
    let rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_event_host_synchronize(ev, timeout))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zeEventHostReset(h_event: ZeEventHandle) -> ZeResult {
    let ev = match from_ptr(h_event) {
        Ok(id) => EventHandle(id),
        Err(e) => return e,
    };
    let mut rt = match runtime().lock() {
        Ok(g) => g,
        Err(_) => return ZeResult::ErrorUnknown,
    };
    to_ze_result(rt.ze_event_host_reset(ev))
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;
    use std::ptr;

    use super::*;
    use crate::level_zero::{GIB, ZeModuleFormat, ZeStructureType};
    use crate::zebin::ZeBinBuilder;

    #[test]
    fn ffi_null_pointer_and_null_handle_safety() {
        unsafe {
            assert_eq!(zeInit(0), ZeResult::Success);
            assert_eq!(
                zeDriverGet(ptr::null_mut(), ptr::null_mut()),
                ZeResult::ErrorInvalidNullPointer
            );
            assert_eq!(
                zeDeviceGet(ptr::null_mut(), ptr::null_mut(), ptr::null_mut()),
                ZeResult::ErrorInvalidNullHandle
            );
            assert_eq!(
                zeDeviceGetProperties(ptr::null_mut(), ptr::null_mut()),
                ZeResult::ErrorInvalidNullHandle
            );
            assert_eq!(
                zeDeviceGetMemoryProperties(ptr::null_mut(), ptr::null_mut(), ptr::null_mut()),
                ZeResult::ErrorInvalidNullHandle
            );
            assert_eq!(
                zeContextCreate(ptr::null_mut(), ptr::null(), ptr::null_mut()),
                ZeResult::ErrorInvalidNullHandle
            );
            assert_eq!(zeContextDestroy(ptr::null_mut()), ZeResult::ErrorInvalidNullHandle);
            assert_eq!(
                zeMemAllocDevice(
                    ptr::null_mut(),
                    ptr::null(),
                    4096,
                    64,
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ZeResult::ErrorInvalidNullHandle
            );
            assert_eq!(
                zeMemFree(ptr::null_mut(), ptr::null_mut()),
                ZeResult::ErrorInvalidNullHandle
            );
            assert_eq!(
                zeModuleCreate(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ZeResult::ErrorInvalidNullHandle
            );
            assert_eq!(
                zeKernelCreate(ptr::null_mut(), ptr::null(), ptr::null_mut()),
                ZeResult::ErrorInvalidNullHandle
            );
            assert_eq!(
                zeCommandQueueCreate(ptr::null_mut(), ptr::null_mut(), ptr::null(), ptr::null_mut()),
                ZeResult::ErrorInvalidNullHandle
            );
            assert_eq!(
                zeCommandListCreate(ptr::null_mut(), ptr::null_mut(), ptr::null(), ptr::null_mut()),
                ZeResult::ErrorInvalidNullHandle
            );
            assert_eq!(
                zeCommandListAppendLaunchKernel(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null_mut(),
                    0,
                    ptr::null_mut()
                ),
                ZeResult::ErrorInvalidNullHandle
            );
            assert_eq!(
                zeCommandListAppendMemoryCopy(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null(),
                    0,
                    ptr::null_mut(),
                    0,
                    ptr::null_mut()
                ),
                ZeResult::ErrorInvalidNullHandle
            );
            assert_eq!(zeCommandListClose(ptr::null_mut()), ZeResult::ErrorInvalidNullHandle);
            assert_eq!(
                zeCommandQueueExecuteCommandLists(ptr::null_mut(), 0, ptr::null_mut(), ptr::null_mut()),
                ZeResult::ErrorInvalidNullHandle
            );
            assert_eq!(
                zeCommandQueueSynchronize(ptr::null_mut(), 0),
                ZeResult::ErrorInvalidNullHandle
            );
        }
    }

    #[test]
    fn ffi_end_to_end_c_abi_flow() {
        let zebin = ZeBinBuilder::new()
            .add_kernel("ffi_gemm", vec![0x90; 64])
            .ze_info(
                r#"
kernels:
  - name: ffi_gemm
    execution_env:
      grf_count: 128
      simd_size: 16
      slm_size: 4096
      private_size: 0
      has_barriers: false
    payload_arguments:
      - arg_type: arg_bypointer
        arg_index: 0
        offset: 0
        size: 8
        addrmode: stateless
"#,
            )
            .build();

        unsafe {
            assert_eq!(zeInit(0), ZeResult::Success);

            let mut drv_count = 0u32;
            assert_eq!(zeDriverGet(&mut drv_count, ptr::null_mut()), ZeResult::Success);
            assert_eq!(drv_count, 1);

            let mut drv: ZeDriverHandle = ptr::null_mut();
            assert_eq!(zeDriverGet(&mut drv_count, &mut drv), ZeResult::Success);
            assert!(!drv.is_null());

            let mut dev_count = 0u32;
            assert_eq!(
                zeDeviceGet(drv, &mut dev_count, ptr::null_mut()),
                ZeResult::Success
            );
            assert_eq!(dev_count, 4);

            let mut devs = [ptr::null_mut(); 4];
            assert_eq!(
                zeDeviceGet(drv, &mut dev_count, devs.as_mut_ptr()),
                ZeResult::Success
            );

            // Check D270 480 GiB properties via C ABI
            let mut props = ZeDeviceProperties::default();
            assert_eq!(zeDeviceGetProperties(devs[1], &mut props), ZeResult::Success);
            assert_eq!(props.max_mem_alloc_size, 480 * GIB);

            let mut mem_count = 1u32;
            let mut mem_props = ZeDeviceMemoryProperties::default();
            assert_eq!(
                zeDeviceGetMemoryProperties(devs[1], &mut mem_count, &mut mem_props),
                ZeResult::Success
            );
            assert_eq!(mem_props.total_size, 480 * GIB);

            // Create context & allocate two buffers
            let ctx_desc = ZeContextDesc::default();
            let mut ctx: ZeContextHandle = ptr::null_mut();
            assert_eq!(zeContextCreate(drv, &ctx_desc, &mut ctx), ZeResult::Success);

            let alloc_desc = ZeDeviceMemAllocDesc::default();
            let mut ptr_a: *mut c_void = ptr::null_mut();
            let mut ptr_b: *mut c_void = ptr::null_mut();
            assert_eq!(
                zeMemAllocDevice(ctx, &alloc_desc, 4096, 64, devs[1], &mut ptr_a),
                ZeResult::Success
            );
            assert_eq!(
                zeMemAllocDevice(ctx, &alloc_desc, 4096, 64, devs[1], &mut ptr_b),
                ZeResult::Success
            );

            // Create module & kernel
            let mod_desc = ZeModuleDesc {
                stype: ZeStructureType::ModuleDesc,
                p_next: ptr::null(),
                format: ZeModuleFormat::Native,
                input_size: zebin.len(),
                p_input_module: zebin.as_ptr(),
                p_build_flags: ptr::null(),
                p_constants: ptr::null(),
            };
            let mut module: ZeModuleHandle = ptr::null_mut();
            assert_eq!(
                zeModuleCreate(ctx, devs[1], &mod_desc, &mut module, ptr::null_mut()),
                ZeResult::Success
            );

            let kname = CString::new("ffi_gemm").unwrap();
            let kdesc = ZeKernelDesc {
                stype: ZeStructureType::KernelDesc,
                p_next: ptr::null(),
                flags: 0,
                p_kernel_name: kname.as_ptr(),
            };
            let mut kernel: ZeKernelHandle = ptr::null_mut();
            assert_eq!(zeKernelCreate(module, &kdesc, &mut kernel), ZeResult::Success);

            let arg0: u64 = ptr_a as usize as u64;
            assert_eq!(
                zeKernelSetArgumentValue(kernel, 0, 8, (&arg0 as *const u64).cast::<c_void>()),
                ZeResult::Success
            );

            // Queue, list, fence, copy, launch, submit, sync
            let qdesc = ZeCommandQueueDesc::default();
            let mut queue: ZeCommandQueueHandle = ptr::null_mut();
            assert_eq!(
                zeCommandQueueCreate(ctx, devs[1], &qdesc, &mut queue),
                ZeResult::Success
            );

            let ldesc = ZeCommandListDesc::default();
            let mut list: ZeCommandListHandle = ptr::null_mut();
            assert_eq!(
                zeCommandListCreate(ctx, devs[1], &ldesc, &mut list),
                ZeResult::Success
            );

            let fdesc = ZeFenceDesc::default();
            let mut fence: ZeFenceHandle = ptr::null_mut();
            assert_eq!(zeFenceCreate(queue, &fdesc, &mut fence), ZeResult::Success);

            assert_eq!(
                zeCommandListAppendMemoryCopy(list, ptr_b, ptr_a, 4096, ptr::null_mut(), 0, ptr::null_mut()),
                ZeResult::Success
            );
            let groups = ZeGroupCount {
                group_count_x: 16,
                group_count_y: 1,
                group_count_z: 1,
            };
            assert_eq!(
                zeCommandListAppendLaunchKernel(list, kernel, &groups, ptr::null_mut(), 0, ptr::null_mut()),
                ZeResult::Success
            );
            assert_eq!(zeCommandListClose(list), ZeResult::Success);

            let mut lists = [list];
            assert_eq!(
                zeCommandQueueExecuteCommandLists(queue, 1, lists.as_mut_ptr(), fence),
                ZeResult::Success
            );
            assert_eq!(zeFenceHostSynchronize(fence, u64::MAX), ZeResult::Success);
            assert_eq!(zeCommandQueueSynchronize(queue, u64::MAX), ZeResult::Success);

            assert_eq!(zeMemFree(ctx, ptr_a), ZeResult::Success);
            assert_eq!(zeMemFree(ctx, ptr_b), ZeResult::Success);
            assert_eq!(zeCommandListDestroy(list), ZeResult::Success);
            assert_eq!(zeCommandQueueDestroy(queue), ZeResult::Success);
            assert_eq!(zeKernelDestroy(kernel), ZeResult::Success);
            assert_eq!(zeModuleDestroy(module), ZeResult::Success);
            assert_eq!(zeContextDestroy(ctx), ZeResult::Success);
        }
    }

    #[test]
    fn ffi_extended_usm_events_immediate_and_p2p() {
        unsafe {
            assert_eq!(zeInit(0), ZeResult::Success);
            let mut drv_count = 1u32;
            let mut drv: ZeDriverHandle = ptr::null_mut();
            assert_eq!(zeDriverGet(&mut drv_count, &mut drv), ZeResult::Success);

            let mut dev_count = 4u32;
            let mut devs: [ZeDeviceHandle; 4] = [ptr::null_mut(); 4];
            assert_eq!(zeDeviceGet(drv, &mut dev_count, devs.as_mut_ptr()), ZeResult::Success);
            assert!(dev_count >= 2);

            // Command queue group properties (CCS + BCS)
            let mut qg_count = 0u32;
            assert_eq!(
                zeDeviceGetCommandQueueGroupProperties(devs[0], &mut qg_count, ptr::null_mut()),
                ZeResult::Success
            );
            assert_eq!(qg_count, 2);
            let mut qg_props = [ZeCommandQueueGroupProperties::default(); 2];
            assert_eq!(
                zeDeviceGetCommandQueueGroupProperties(devs[0], &mut qg_count, qg_props.as_mut_ptr()),
                ZeResult::Success
            );
            assert_eq!(qg_props[0].num_queues, 4);
            assert_eq!(qg_props[1].num_queues, 2);

            // P2P peer access & properties check
            let mut can_peer = 0u8;
            assert_eq!(zeDeviceCanAccessPeer(devs[0], devs[1], &mut can_peer), ZeResult::Success);
            assert_eq!(can_peer, 1);
            let mut p2p_props = ZeDeviceP2pProperties::default();
            assert_eq!(zeDeviceGetP2PProperties(devs[0], devs[1], &mut p2p_props), ZeResult::Success);
            assert_ne!(p2p_props.flags & crate::level_zero::ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS, 0);
            assert_eq!(
                zeDeviceGetP2PProperties(devs[0], devs[1], ptr::null_mut()),
                ZeResult::ErrorInvalidNullPointer
            );

            // Context + USM host & shared allocs + properties query
            let cdesc = ZeContextDesc::default();
            let mut ctx: ZeContextHandle = ptr::null_mut();
            assert_eq!(zeContextCreate(drv, &cdesc, &mut ctx), ZeResult::Success);

            let hdesc = ZeHostMemAllocDesc::default();
            let ddesc = ZeDeviceMemAllocDesc::default();
            let mut host_ptr: *mut c_void = ptr::null_mut();
            let mut shared_ptr: *mut c_void = ptr::null_mut();
            assert_eq!(zeMemAllocHost(ctx, &hdesc, 4096, 64, &mut host_ptr), ZeResult::Success);
            assert_eq!(
                zeMemAllocShared(ctx, &ddesc, &hdesc, 4096, 64, devs[0], &mut shared_ptr),
                ZeResult::Success
            );

            let mut alloc_props = ZeMemoryAllocProperties::default();
            let mut owner_dev: ZeDeviceHandle = ptr::null_mut();
            assert_eq!(
                zeMemGetAllocProperties(ctx, shared_ptr, &mut alloc_props, &mut owner_dev),
                ZeResult::Success
            );
            assert_eq!(alloc_props.mem_type, crate::level_zero::ZeMemoryType::Shared);
            assert_eq!(owner_dev, devs[0]);

            // Event pool + event lifecycle via C ABI
            let ep_desc = ZeEventPoolDesc { count: 4, ..ZeEventPoolDesc::default() };
            let mut ep: ZeEventPoolHandle = ptr::null_mut();
            assert_eq!(zeEventPoolCreate(ctx, &ep_desc, 0, ptr::null_mut(), &mut ep), ZeResult::Success);
            let ev_desc = ZeEventDesc::default();
            let mut ev: ZeEventHandle = ptr::null_mut();
            assert_eq!(zeEventCreate(ep, &ev_desc, &mut ev), ZeResult::Success);
            assert_eq!(zeEventQueryStatus(ev), ZeResult::NotReady);
            assert_eq!(zeEventHostSignal(ev), ZeResult::Success);
            assert_eq!(zeEventHostSynchronize(ev, u64::MAX), ZeResult::Success);
            assert_eq!(zeEventHostReset(ev), ZeResult::Success);
            assert_eq!(zeEventQueryStatus(ev), ZeResult::NotReady);

            // Immediate command list + memory fill + barrier signaling event
            let qdesc = ZeCommandQueueDesc::default();
            let mut imm: ZeCommandListHandle = ptr::null_mut();
            assert_eq!(zeCommandListCreateImmediate(ctx, devs[0], &qdesc, &mut imm), ZeResult::Success);
            let pat = [0xABu8; 4];
            assert_eq!(
                zeCommandListAppendMemoryFill(
                    imm,
                    shared_ptr,
                    pat.as_ptr() as *const c_void,
                    pat.len(),
                    4096,
                    ev,
                    0,
                    ptr::null_mut()
                ),
                ZeResult::Success
            );
            assert_eq!(zeEventQueryStatus(ev), ZeResult::Success);
            assert_eq!(
                zeCommandListAppendBarrier(imm, ptr::null_mut(), 1, &mut ev),
                ZeResult::Success
            );

            // Invalid pattern_size / unaligned size checks before from_raw_parts (must not UB!)
            assert_eq!(
                zeCommandListAppendMemoryFill(imm, shared_ptr, pat.as_ptr() as *const c_void, 0, 4096, ptr::null_mut(), 0, ptr::null_mut()),
                ZeResult::ErrorInvalidSize
            );
            assert_eq!(
                zeCommandListAppendMemoryFill(imm, shared_ptr, pat.as_ptr() as *const c_void, 3, 12, ptr::null_mut(), 0, ptr::null_mut()),
                ZeResult::ErrorInvalidSize
            );
            assert_eq!(
                zeCommandListAppendMemoryFill(imm, shared_ptr, pat.as_ptr() as *const c_void, 8192, 8192, ptr::null_mut(), 0, ptr::null_mut()),
                ZeResult::ErrorInvalidSize
            );
            assert_eq!(
                zeCommandListAppendMemoryFill(imm, shared_ptr, pat.as_ptr() as *const c_void, usize::MAX, 0, ptr::null_mut(), 0, ptr::null_mut()),
                ZeResult::ErrorInvalidSize
            );
            assert_eq!(
                zeCommandListAppendMemoryFill(imm, shared_ptr, pat.as_ptr() as *const c_void, 4, 6, ptr::null_mut(), 0, ptr::null_mut()),
                ZeResult::ErrorInvalidSize
            );
            // Null-pointer safety checks for new exports
            assert_eq!(zeMemAllocHost(ctx, ptr::null(), 64, 64, &mut host_ptr), ZeResult::ErrorInvalidNullPointer);
            assert_eq!(zeEventPoolCreate(ptr::null_mut(), &ep_desc, 0, ptr::null_mut(), &mut ep), ZeResult::ErrorInvalidNullHandle);
            assert_eq!(zeFenceDestroy(ptr::null_mut()), ZeResult::ErrorInvalidNullHandle);

            assert_eq!(zeCommandListDestroy(imm), ZeResult::Success);
            assert_eq!(zeEventDestroy(ev), ZeResult::Success);
            assert_eq!(zeEventPoolDestroy(ep), ZeResult::Success);
            assert_eq!(zeMemFree(ctx, shared_ptr), ZeResult::Success);
            assert_eq!(zeMemFree(ctx, host_ptr), ZeResult::Success);
            assert_eq!(zeContextDestroy(ctx), ZeResult::Success);
        }
    }

    #[test]
    fn ffi_env_selector_recognizes_virtual_xe_and_mock_flags() {
        assert!(!should_use_virtual_xe_from(None, None));
        assert!(!should_use_virtual_xe_from(Some("0"), None));
        assert!(!should_use_virtual_xe_from(Some("false"), Some("mock")));
        assert!(!should_use_virtual_xe_from(Some("1"), Some("mock")));
        assert!(should_use_virtual_xe_from(Some("1"), None));
        assert!(should_use_virtual_xe_from(Some("TRUE"), None));
        assert!(should_use_virtual_xe_from(None, Some("virtual")));
        assert!(should_use_virtual_xe_from(None, Some("Virtual_Xe")));
    }

    #[test]
    fn ffi_virtual_xe_runtime_host_ptr_deref_copy_fill_and_p2p() {
        let mut rt = FfiXeRuntime::new_virtual_xe();
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let devs = rt.ze_device_get(drv).unwrap();
        assert_eq!(devs.len(), 16);

        let d270_480 = devs[1];
        let b580 = devs[4];
        let d270_props = rt.ze_device_get_properties(d270_480).unwrap();
        assert_eq!(d270_props.device_id, 0xD271);
        assert_eq!(d270_props.max_mem_alloc_size, 480 * GIB);
        let b580_props = rt.ze_device_get_properties(b580).unwrap();
        assert_eq!(b580_props.device_id, 0xE20B);
        assert_eq!(b580_props.max_mem_alloc_size, 12 * GIB);

        assert!(rt.ze_device_can_access_peer(devs[0], d270_480).unwrap());
        let p2p_xelink = rt.ze_device_get_p2p_properties(devs[0], d270_480).unwrap();
        assert_ne!(
            p2p_xelink.flags & crate::level_zero::ZE_DEVICE_P2P_PROPERTY_FLAG_XELINK,
            0
        );

        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();
        let hdesc = ZeHostMemAllocDesc::default();
        let ddesc = ZeDeviceMemAllocDesc::default();

        let host_in_addr = rt.ze_mem_alloc_host(ctx, &hdesc, 4096, 64).unwrap();
        let host_out_addr = rt.ze_mem_alloc_host(ctx, &hdesc, 4096, 64).unwrap();
        let dev_va = rt.ze_mem_alloc_device(ctx, &ddesc, 4096, 64, d270_480).unwrap();

        // Direct CPU dereference of zeMemAllocHost pointers (must not segfault!)
        let host_in_ptr = host_in_addr as usize as *mut u32;
        let host_out_ptr = host_out_addr as usize as *mut u32;
        unsafe {
            for i in 0..256usize {
                *host_in_ptr.add(i) = (i as u32).wrapping_mul(0x0101_0001) ^ 0xA5A5_5A5A;
                *host_out_ptr.add(i) = 0;
            }
        }

        let (hprops, hdev) = rt
            .ze_mem_get_alloc_properties(ctx, host_in_addr + 128)
            .unwrap();
        assert_eq!(hprops.mem_type, crate::level_zero::ZeMemoryType::Host);
        assert!(hdev.is_none());

        let q = rt
            .ze_command_queue_create(ctx, d270_480, &ZeCommandQueueDesc::default())
            .unwrap();
        let cl = rt
            .ze_command_list_create(ctx, d270_480, &ZeCommandListDesc::default())
            .unwrap();

        // H2D -> D2H via registered OS host pointers
        rt.ze_command_list_append_memory_copy(cl, dev_va, host_in_addr, 1024, None, &[])
            .unwrap();
        rt.ze_command_list_append_barrier(cl, None, &[]).unwrap();
        rt.ze_command_list_append_memory_copy(cl, host_out_addr, dev_va, 1024, None, &[])
            .unwrap();
        rt.ze_command_list_close(cl).unwrap();
        rt.ze_command_queue_execute_command_lists(q, &[cl], None)
            .unwrap();

        unsafe {
            for i in 0..256usize {
                assert_eq!(
                    *host_out_ptr.add(i),
                    (i as u32).wrapping_mul(0x0101_0001) ^ 0xA5A5_5A5A
                );
            }
        }

        // Unregistered stack buffer staging + MemoryFill roundtrip via immediate command list
        let imm = rt
            .ze_command_list_create_immediate(ctx, d270_480, &ZeCommandQueueDesc::default())
            .unwrap();
        let fill_pat = [0xDEu8, 0xAD, 0xBE, 0xEF];
        rt.ze_command_list_append_memory_fill(imm, dev_va, &fill_pat, 512, None, &[])
            .unwrap();
        let mut stack_dst = [0u8; 512];
        rt.ze_command_list_append_memory_copy(
            imm,
            stack_dst.as_mut_ptr() as usize as u64,
            dev_va,
            512,
            None,
            &[],
        )
        .unwrap();
        for (i, &b) in stack_dst.iter().enumerate() {
            assert_eq!(b, fill_pat[i % 4]);
        }

        rt.ze_command_list_destroy(imm).unwrap();
        rt.ze_command_list_destroy(cl).unwrap();
        rt.ze_command_queue_destroy(q).unwrap();
        rt.ze_mem_free(ctx, dev_va).unwrap();
        rt.ze_mem_free(ctx, host_in_addr).unwrap();
        rt.ze_mem_free(ctx, host_out_addr).unwrap();
        rt.ze_context_destroy(ctx).unwrap();
    }

    #[test]
    fn ffi_virtual_xe_runtime_above_16gib_bcs_copy() {
        let mut rt = FfiXeRuntime::new_virtual_xe();
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let d270_480 = rt.ze_device_get(drv).unwrap()[1];
        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();
        let ddesc = ZeDeviceMemAllocDesc::default();
        let hdesc = ZeHostMemAllocDesc::default();

        let copy_size = 20 * GIB;
        let src_dev = rt
            .ze_mem_alloc_device(ctx, &ddesc, copy_size, GIB, d270_480)
            .unwrap();
        let dst_dev = rt
            .ze_mem_alloc_device(ctx, &ddesc, copy_size, GIB, d270_480)
            .unwrap();
        let host_in = rt.ze_mem_alloc_host(ctx, &hdesc, 4096, 64).unwrap();
        let host_out = rt.ze_mem_alloc_host(ctx, &hdesc, 4096, 64).unwrap();

        let host_in_bytes = unsafe { std::slice::from_raw_parts_mut(host_in as usize as *mut u8, 256) };
        for (i, b) in host_in_bytes.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(37).wrapping_add(11);
        }

        let mut bcs_desc = ZeCommandQueueDesc::default();
        bcs_desc.ordinal = 1;
        let q = rt.ze_command_queue_create(ctx, d270_480, &bcs_desc).unwrap();
        let cl = rt
            .ze_command_list_create(ctx, d270_480, &ZeCommandListDesc::default())
            .unwrap();

        // Write sentinel across 16 GiB boundary in src_dev, copy 20 GiB -> dst_dev, read back!
        rt.ze_command_list_append_memory_copy(cl, src_dev + 16 * GIB - 128, host_in, 256, None, &[])
            .unwrap();
        rt.ze_command_list_append_barrier(cl, None, &[]).unwrap();
        rt.ze_command_list_append_memory_copy(cl, dst_dev, src_dev, copy_size, None, &[])
            .unwrap();
        rt.ze_command_list_append_barrier(cl, None, &[]).unwrap();
        rt.ze_command_list_append_memory_copy(cl, host_out, dst_dev + 16 * GIB - 128, 256, None, &[])
            .unwrap();
        rt.ze_command_list_close(cl).unwrap();
        rt.ze_command_queue_execute_command_lists(q, &[cl], None)
            .unwrap();

        let host_out_bytes = unsafe { std::slice::from_raw_parts(host_out as usize as *const u8, 256) };
        for (i, &b) in host_out_bytes.iter().enumerate() {
            assert_eq!(b, (i as u8).wrapping_mul(37).wrapping_add(11));
        }

        if let FfiXeRuntime::VirtualXe(ref st) = rt {
            assert!(st.rt.backend().stats().bcs_copies_executed >= 4);
            assert!(st.rt.backend().stats().bytes_copied >= copy_size);
        } else {
            panic!("expected VirtualXe runtime");
        }

        rt.ze_command_list_destroy(cl).unwrap();
        rt.ze_command_queue_destroy(q).unwrap();
        rt.ze_mem_free(ctx, host_in).unwrap();
        rt.ze_mem_free(ctx, host_out).unwrap();
        rt.ze_mem_free(ctx, src_dev).unwrap();
        rt.ze_mem_free(ctx, dst_dev).unwrap();
        rt.ze_context_destroy(ctx).unwrap();
    }

    #[test]
    fn ffi_virtual_xe_immediate_error_frees_temp_vas() {
        let mut st = VirtualXeFfiState::new();
        st.rt.ze_init(0).unwrap();
        let drv = st.rt.ze_driver_get().unwrap()[0];
        let dev = st.rt.ze_device_get(drv).unwrap()[0];
        let ctx = st.rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();
        let imm = st
            .ze_command_list_create_immediate(ctx, dev, &ZeCommandQueueDesc::default())
            .unwrap();

        // Case 1: append_memory_fill fails after temp VA staging -> temp VA must not remain allocated.
        let mut stack_dst = [0u8; 64];
        let err = st
            .ze_command_list_append_memory_fill(
                imm,
                stack_dst.as_mut_ptr() as usize as u64,
                &[1u8, 2, 3], // invalid non-power-of-two pattern size
                12,
                None,
                &[],
            )
            .unwrap_err();
        assert_eq!(err, ZeResult::ErrorInvalidSize);

        // Case 2: sync_immediate_virt_to_os fails on read_va -> temp_va must still be freed.
        let temp_va = st.rt.backend_mut().alloc_host(4096, 4096).unwrap();
        assert!(st.rt.backend().query_alloc(temp_va).is_some());
        let mut out = [0u8; 16];
        let sync_err = st
            .sync_immediate_virt_to_os(
                0,
                vec![HostSyncDir::VirtToOs {
                    os_ptr: out.as_mut_ptr() as usize,
                    virt_va: 0x0000_DEAD_BEEF_0000, // unmapped VA forces read_va Err
                    size: out.len(),
                    is_registered: false,
                }],
                vec![temp_va],
            )
            .unwrap_err();
        assert_eq!(sync_err, ZeResult::ErrorDeviceLost);
        assert!(
            st.rt.backend().query_alloc(temp_va).is_none(),
            "temp_va must be freed even when immediate read_va fails"
        );

        st.ze_command_list_destroy(imm).unwrap();
        st.rt.ze_context_destroy(ctx).unwrap();
    }
}
