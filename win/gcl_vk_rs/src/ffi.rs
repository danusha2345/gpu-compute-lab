//! C FFI surface exported by `gcl_vk_rs.lib` for `win/gcl_vk/gcl_vk_icd.c`.

use core::ffi::c_void;

use crate::cuda_backend::{GLOBAL_CUDA, GclCudaVtable, GclVkCudaStats};
use crate::device_db::{AdapterProfile, enumerate_device_extensions_with_rt, parse_pci_bdf};
use crate::dispatch::{
    lookup_device_proc, lookup_instance_proc, lookup_physical_device_proc, resolve_from_table,
};
use crate::rt_pipeline::{GLOBAL_RT, GclRayHit, GclRayQueryInput, GclVkRtStats, Ray};
use crate::spirv::GclSpirvInspection;
use crate::spirv_to_ptx::{GclPtxMeta, PtxTranslateError, translate_spirv_to_ptx};
use crate::state::{
    DEVICE_EXTENSIONS, DescriptorBindingDesc, GLOBAL_VK, INSTANCE_EXTENSIONS, VkState,
};
use crate::types::{
    VK_ERROR_INITIALIZATION_FAILED, VK_ERROR_INVALID_SHADER_NV, VK_ERROR_OUT_OF_HOST_MEMORY,
    VK_SUCCESS, VkAccelerationStructureBuildSizesInfoKHR, VkBufferCopy, VkExtent3D,
    VkExtensionProperties, VkMemoryRequirements, VkPhysicalDeviceFeatures,
    VkPhysicalDeviceFeatures2, VkPhysicalDeviceMemoryProperties,
    VkPhysicalDeviceMemoryProperties2, VkPhysicalDeviceProperties, VkPhysicalDeviceProperties2,
    VkQueueFamilyProperties, VkQueueFamilyProperties2, VkResult,
};
use crate::wsi::{
    PresentTargetInfo, VkMemoryWin32HandlePropertiesKHR, VkSurfaceCapabilitiesKHR,
    VkSurfaceFormatKHR,
};

unsafe fn cstr_bytes<'a>(ptr: *const u8) -> Option<&'a [u8]> {
    if ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    while len < 256 {
        let b = unsafe { *ptr.add(len) };
        if b == 0 {
            break;
        }
        len += 1;
    }
    Some(unsafe { core::slice::from_raw_parts(ptr, len) })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_vk_clear_adapters() {
    GLOBAL_VK.with_lock(|st| st.clear_adapters());
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_vk_init_virtual_adapters() {
    GLOBAL_VK.with_lock(|st| {
        st.clear_adapters();
        st.ensure_adapters();
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_register_adapter(
    vendor_id: u32,
    device_id: u32,
    name_cstr: *const u8,
    vram_bytes: u64,
    pci_domain: u32,
    pci_bus: u32,
    pci_device: u32,
    pci_function: u32,
    ordinal: u32,
    is_virtual: u32,
) -> VkResult {
    let name = unsafe { cstr_bytes(name_cstr) }.unwrap_or(b"GCL6 Vulkan GPU");
    let profile = AdapterProfile::from_parts(
        vendor_id,
        device_id,
        name,
        vram_bytes,
        pci_domain,
        pci_bus,
        pci_device,
        pci_function,
        ordinal,
        is_virtual != 0,
    );
    GLOBAL_VK.with_lock(|st| st.register_adapter(profile))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_parse_pci_bdf(
    bdf_cstr: *const u8,
    out_domain: *mut u32,
    out_bus: *mut u32,
    out_device: *mut u32,
    out_function: *mut u32,
) -> VkResult {
    let Some(bytes) = (unsafe { cstr_bytes(bdf_cstr) }) else {
        return VK_ERROR_INITIALIZATION_FAILED;
    };
    let Some((d, b, dev, f)) = parse_pci_bdf(bytes) else {
        return VK_ERROR_INITIALIZATION_FAILED;
    };
    if !out_domain.is_null() {
        unsafe { *out_domain = d };
    }
    if !out_bus.is_null() {
        unsafe { *out_bus = b };
    }
    if !out_device.is_null() {
        unsafe { *out_device = dev };
    }
    if !out_function.is_null() {
        unsafe { *out_function = f };
    }
    VK_SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_negotiate_icd_version(supported_version: *mut u32) -> VkResult {
    VkState::negotiate_icd_version(supported_version)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_resolve_instance_proc(
    has_instance: u32,
    name_cstr: *const u8,
    table: *const *const c_void,
    table_len: usize,
) -> *const c_void {
    if table.is_null() {
        return core::ptr::null();
    }
    let Some(name) = (unsafe { cstr_bytes(name_cstr) }) else {
        return core::ptr::null();
    };
    let slice = unsafe { core::slice::from_raw_parts(table, table_len) };
    resolve_from_table(lookup_instance_proc(has_instance != 0, name), slice)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_resolve_physical_device_proc(
    name_cstr: *const u8,
    table: *const *const c_void,
    table_len: usize,
) -> *const c_void {
    if table.is_null() {
        return core::ptr::null();
    }
    let Some(name) = (unsafe { cstr_bytes(name_cstr) }) else {
        return core::ptr::null();
    };
    let slice = unsafe { core::slice::from_raw_parts(table, table_len) };
    resolve_from_table(lookup_physical_device_proc(name), slice)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_resolve_device_proc(
    name_cstr: *const u8,
    table: *const *const c_void,
    table_len: usize,
) -> *const c_void {
    if table.is_null() {
        return core::ptr::null();
    }
    let Some(name) = (unsafe { cstr_bytes(name_cstr) }) else {
        return core::ptr::null();
    };
    let slice = unsafe { core::slice::from_raw_parts(table, table_len) };
    resolve_from_table(lookup_device_proc(name), slice)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_enumerate_instance_version(api_version: *mut u32) -> VkResult {
    VkState::enumerate_instance_version(api_version)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_enumerate_instance_extensions(
    count_ptr: *mut u32,
    props_ptr: *mut VkExtensionProperties,
) -> VkResult {
    VkState::enumerate_extensions(INSTANCE_EXTENSIONS, count_ptr, props_ptr)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_enumerate_device_extensions(
    count_ptr: *mut u32,
    props_ptr: *mut VkExtensionProperties,
) -> VkResult {
    enumerate_device_extensions_with_rt(DEVICE_EXTENSIONS, count_ptr, props_ptr)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_instance(out_instance: *mut *mut c_void) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.create_instance(out_instance))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_instance(instance: *mut c_void) {
    GLOBAL_VK.with_lock(|st| st.destroy_instance(instance));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_enumerate_physical_devices(
    instance: *mut c_void,
    count_ptr: *mut u32,
    out_devs: *mut *mut c_void,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.enumerate_physical_devices(instance, count_ptr, out_devs))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_physical_device_properties(
    phys: *const c_void,
    props: *mut VkPhysicalDeviceProperties,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.get_physical_device_properties(phys, props))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_physical_device_properties2(
    phys: *const c_void,
    props2: *mut VkPhysicalDeviceProperties2,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.get_physical_device_properties2(phys, props2))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_cuda_init(vtable: *const GclCudaVtable) -> u32 {
    if vtable.is_null() {
        return 0;
    }
    u32::from(GLOBAL_CUDA.init(unsafe { &*vtable }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_cuda_backing_stats(out_stats: *mut GclVkCudaStats) {
    if out_stats.is_null() {
        return;
    }
    unsafe {
        *out_stats = GLOBAL_CUDA.stats();
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_physical_device_features(
    phys: *const c_void,
    features: *mut VkPhysicalDeviceFeatures,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.get_physical_device_features(phys, features))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_physical_device_features2(
    phys: *const c_void,
    features2: *mut VkPhysicalDeviceFeatures2,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.get_physical_device_features2(phys, features2))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_physical_device_memory_properties(
    phys: *const c_void,
    mem_props: *mut VkPhysicalDeviceMemoryProperties,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.get_physical_device_memory_properties(phys, mem_props))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_physical_device_memory_properties2(
    phys: *const c_void,
    mem_props2: *mut VkPhysicalDeviceMemoryProperties2,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.get_physical_device_memory_properties2(phys, mem_props2))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_physical_device_queue_family_properties(
    phys: *const c_void,
    count_ptr: *mut u32,
    props_ptr: *mut VkQueueFamilyProperties,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.get_physical_device_queue_family_properties(phys, count_ptr, props_ptr)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_physical_device_queue_family_properties2(
    phys: *const c_void,
    count_ptr: *mut u32,
    props2_ptr: *mut VkQueueFamilyProperties2,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.get_physical_device_queue_family_properties2(phys, count_ptr, props2_ptr)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_device(
    phys: *const c_void,
    out_device: *mut *mut c_void,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.create_device(phys, out_device))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_device(device: *mut c_void) {
    GLOBAL_CUDA.on_destroy_device(device as *const c_void);
    GLOBAL_VK.with_lock(|st| st.destroy_device(device));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_device_queue(
    device: *mut c_void,
    queue_family_index: u32,
    queue_index: u32,
    out_queue: *mut *mut c_void,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.get_device_queue(device, queue_family_index, queue_index, out_queue)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_allocate_memory(
    device: *const c_void,
    allocation_size: u64,
    memory_type_index: u32,
    external_backing: *mut u8,
    external_cap: usize,
    out_mem: *mut u64,
) -> VkResult {
    let rc = GLOBAL_VK.with_lock(|st| {
        st.allocate_memory(
            device,
            allocation_size,
            memory_type_index,
            external_backing,
            external_cap,
            out_mem,
        )
    });
    if rc == VK_SUCCESS && !out_mem.is_null() {
        let mem = unsafe { *out_mem };
        GLOBAL_CUDA.on_allocate_memory(device, mem, allocation_size, memory_type_index);
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_free_memory(device: *const c_void, memory: u64) -> *mut u8 {
    GLOBAL_CUDA.on_free_memory(device, memory);
    GLOBAL_VK.with_lock(|st| st.free_memory(device, memory))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_map_memory(
    device: *const c_void,
    memory: u64,
    offset: u64,
    size: u64,
    out_data: *mut *mut c_void,
) -> VkResult {
    let rc = GLOBAL_VK.with_lock(|st| st.map_memory(device, memory, offset, size, out_data));
    if rc == VK_SUCCESS && !out_data.is_null() {
        let ptr = unsafe { *out_data };
        GLOBAL_CUDA.on_map_memory(device, memory, offset, size, ptr);
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_unmap_memory(device: *const c_void, memory: u64) -> VkResult {
    GLOBAL_CUDA.on_unmap_memory(device, memory);
    GLOBAL_VK.with_lock(|st| st.unmap_memory(device, memory))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_memory_host_ptr(
    device: *const c_void,
    memory: u64,
    out_ptr: *mut *mut u8,
    out_cap: *mut usize,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.get_memory_host_ptr(device, memory, out_ptr, out_cap))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_buffer(
    device: *const c_void,
    size: u64,
    usage: u32,
    out_buffer: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.create_buffer(device, size, usage, out_buffer))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_buffer(device: *const c_void, buffer: u64) {
    GLOBAL_CUDA.on_destroy_buffer(device, buffer);
    GLOBAL_VK.with_lock(|st| st.destroy_buffer(device, buffer));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_buffer_memory_requirements(
    device: *const c_void,
    buffer: u64,
    out_req: *mut VkMemoryRequirements,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.get_buffer_memory_requirements(device, buffer, out_req))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_bind_buffer_memory(
    device: *const c_void,
    buffer: u64,
    memory: u64,
    memory_offset: u64,
) -> VkResult {
    let rc = GLOBAL_VK.with_lock(|st| st.bind_buffer_memory(device, buffer, memory, memory_offset));
    if rc == VK_SUCCESS {
        GLOBAL_CUDA.on_bind_buffer_memory(device, buffer, memory, memory_offset);
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_image(
    device: *const c_void,
    image_type: u32,
    format: u32,
    width: u32,
    height: u32,
    depth: u32,
    mip_levels: u32,
    array_layers: u32,
    usage: u32,
    out_image: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.create_image(
            device,
            image_type,
            format,
            VkExtent3D {
                width,
                height,
                depth,
            },
            mip_levels,
            array_layers,
            usage,
            out_image,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_image(device: *const c_void, image: u64) {
    GLOBAL_VK.with_lock(|st| st.destroy_image(device, image));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_image_memory_requirements(
    device: *const c_void,
    image: u64,
    out_req: *mut VkMemoryRequirements,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.get_image_memory_requirements(device, image, out_req))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_bind_image_memory(
    device: *const c_void,
    image: u64,
    memory: u64,
    memory_offset: u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.bind_image_memory(device, image, memory, memory_offset))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_shader_module(
    device: *const c_void,
    code_size: usize,
    code: *const u32,
    out_module: *mut u64,
) -> VkResult {
    let rc = GLOBAL_VK.with_lock(|st| st.create_shader_module(device, code_size, code, out_module));
    if rc == VK_SUCCESS && !out_module.is_null() {
        let module = unsafe { *out_module };
        GLOBAL_CUDA.on_create_shader_module(device, module, code_size, code);
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_shader_module(device: *const c_void, module: u64) {
    GLOBAL_CUDA.on_destroy_shader_module(device, module);
    GLOBAL_VK.with_lock(|st| st.destroy_shader_module(device, module));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_inspect_shader_module(
    device: *const c_void,
    module: u64,
    out_info: *mut GclSpirvInspection,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.inspect_shader_module(device, module, out_info))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_pipeline_layout(
    device: *const c_void,
    out_layout: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.create_pipeline_layout(device, out_layout))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_pipeline_layout(device: *const c_void, layout: u64) {
    GLOBAL_VK.with_lock(|st| st.destroy_pipeline_layout(device, layout));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_compute_pipeline(
    device: *const c_void,
    shader_module: u64,
    layout: u64,
    out_pipeline: *mut u64,
) -> VkResult {
    let rc = GLOBAL_VK.with_lock(|st| {
        st.create_compute_pipeline(device, shader_module, layout, out_pipeline)
    });
    if rc == VK_SUCCESS && !out_pipeline.is_null() {
        let pipeline = unsafe { *out_pipeline };
        GLOBAL_CUDA.on_create_compute_pipeline(device, shader_module, pipeline);
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_pipeline(device: *const c_void, pipeline: u64) {
    GLOBAL_CUDA.on_destroy_pipeline(device, pipeline);
    GLOBAL_VK.with_lock(|st| st.destroy_pipeline(device, pipeline));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_command_pool(
    device: *const c_void,
    queue_family_index: u32,
    out_pool: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.create_command_pool(device, queue_family_index, out_pool))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_command_pool(device: *const c_void, pool: u64) {
    GLOBAL_VK.with_lock(|st| st.destroy_command_pool(device, pool));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_allocate_command_buffers(
    device: *const c_void,
    pool: u64,
    count: u32,
    out_cmds: *mut *mut c_void,
) -> VkResult {
    let rc = GLOBAL_VK.with_lock(|st| st.allocate_command_buffers(device, pool, count, out_cmds));
    if rc == VK_SUCCESS {
        GLOBAL_CUDA.on_allocate_command_buffers(device, count, out_cmds);
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_free_command_buffers(
    device: *const c_void,
    pool: u64,
    count: u32,
    cmds: *const *mut c_void,
) {
    GLOBAL_CUDA.on_free_command_buffers(count, cmds);
    GLOBAL_VK.with_lock(|st| st.free_command_buffers(device, pool, count, cmds));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_begin_command_buffer(cmd: *mut c_void) -> VkResult {
    GLOBAL_CUDA.on_begin_command_buffer(cmd);
    GLOBAL_VK.with_lock(|st| st.begin_command_buffer(cmd))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_end_command_buffer(cmd: *mut c_void) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.end_command_buffer(cmd))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_cmd_bind_pipeline(
    cmd: *mut c_void,
    bind_point: u32,
    pipeline: u64,
) -> VkResult {
    GLOBAL_CUDA.on_cmd_bind_pipeline(cmd, bind_point, pipeline);
    GLOBAL_VK.with_lock(|st| st.cmd_bind_pipeline(cmd, bind_point, pipeline))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_cmd_dispatch(
    cmd: *mut c_void,
    group_x: u32,
    group_y: u32,
    group_z: u32,
) -> VkResult {
    GLOBAL_CUDA.on_cmd_dispatch(cmd, group_x, group_y, group_z);
    GLOBAL_VK.with_lock(|st| st.cmd_dispatch(cmd, group_x, group_y, group_z))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_cmd_copy_buffer(
    cmd: *mut c_void,
    src_buffer: u64,
    dst_buffer: u64,
    region_count: u32,
    regions: *const VkBufferCopy,
) -> VkResult {
    GLOBAL_CUDA.on_cmd_copy_buffer(cmd, src_buffer, dst_buffer, region_count, regions);
    GLOBAL_VK.with_lock(|st| {
        st.cmd_copy_buffer(cmd, src_buffer, dst_buffer, region_count, regions)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_fence(
    device: *const c_void,
    flags: u32,
    out_fence: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.create_fence(device, flags, out_fence))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_fence(device: *const c_void, fence: u64) {
    GLOBAL_VK.with_lock(|st| st.destroy_fence(device, fence));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_fence_status(device: *const c_void, fence: u64) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.get_fence_status(device, fence))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_reset_fences(
    device: *const c_void,
    count: u32,
    fences: *const u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.reset_fences(device, count, fences))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_wait_for_fences(
    device: *const c_void,
    count: u32,
    fences: *const u64,
    wait_all: u32,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.wait_for_fences(device, count, fences, wait_all))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_semaphore(
    device: *const c_void,
    out_sem: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.create_semaphore(device, out_sem))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_semaphore(device: *const c_void, sem: u64) {
    GLOBAL_VK.with_lock(|st| st.destroy_semaphore(device, sem));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_queue_submit_batch(
    queue: *mut c_void,
    cmd_count: u32,
    cmd_buffers: *const *mut c_void,
    signal_sem_count: u32,
    signal_sems: *const u64,
    fence: u64,
) -> VkResult {
    let mut drawn_dev: *const c_void = core::ptr::null();
    let mut drawn_mems = [0u64; 16];
    let mut drawn_cnt = 0usize;
    let rc = GLOBAL_VK.with_lock(|st| {
        let rc = st.queue_submit_batch(
            queue,
            cmd_count,
            cmd_buffers,
            signal_sem_count,
            signal_sems,
            fence,
        );
        if rc == VK_SUCCESS {
            drawn_cnt = st.collect_cmd_render_pass_memories(
                queue,
                cmd_count,
                cmd_buffers,
                &mut drawn_dev,
                &mut drawn_mems,
            );
        }
        rc
    });
    if rc == VK_SUCCESS {
        if !drawn_dev.is_null() {
            for &m in &drawn_mems[..drawn_cnt] {
                GLOBAL_CUDA.mark_memory_host_newer(drawn_dev, m);
            }
        }
        GLOBAL_CUDA.execute_cmd_buffers(cmd_count, cmd_buffers);
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_queue_wait_idle(queue: *const c_void) -> VkResult {
    let rc = GLOBAL_VK.with_lock(|st| st.queue_wait_idle(queue));
    if rc == VK_SUCCESS {
        GLOBAL_CUDA.on_wait_idle();
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_device_wait_idle(device: *const c_void) -> VkResult {
    let rc = GLOBAL_VK.with_lock(|st| st.device_wait_idle(device));
    if rc == VK_SUCCESS {
        GLOBAL_CUDA.on_wait_idle();
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_win32_surface(
    instance: *const c_void,
    hinstance: usize,
    hwnd: usize,
    width: u32,
    height: u32,
    out_surface: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.create_win32_surface(instance, hinstance, hwnd, width, height, out_surface)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_surface(instance: *const c_void, surface: u64) {
    GLOBAL_VK.with_lock(|st| st.destroy_surface(instance, surface));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_physical_device_surface_support(
    phys: *const c_void,
    queue_family_index: u32,
    surface: u64,
    out_supported: *mut u32,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.get_physical_device_surface_support(phys, queue_family_index, surface, out_supported)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_physical_device_surface_capabilities(
    phys: *const c_void,
    surface: u64,
    out_caps: *mut VkSurfaceCapabilitiesKHR,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.get_physical_device_surface_capabilities(phys, surface, out_caps))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_physical_device_surface_formats(
    phys: *const c_void,
    surface: u64,
    count_ptr: *mut u32,
    out_formats: *mut VkSurfaceFormatKHR,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.get_physical_device_surface_formats(phys, surface, count_ptr, out_formats)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_physical_device_surface_present_modes(
    phys: *const c_void,
    surface: u64,
    count_ptr: *mut u32,
    out_modes: *mut u32,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.get_physical_device_surface_present_modes(phys, surface, count_ptr, out_modes)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_swapchain(
    device: *const c_void,
    surface: u64,
    min_image_count: u32,
    image_format: u32,
    image_color_space: u32,
    width: u32,
    height: u32,
    image_usage: u32,
    present_mode: u32,
    out_swapchain: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.create_swapchain(
            device,
            surface,
            min_image_count,
            image_format,
            image_color_space,
            width,
            height,
            image_usage,
            present_mode,
            out_swapchain,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_swapchain(device: *const c_void, swapchain: u64) {
    GLOBAL_VK.with_lock(|st| st.destroy_swapchain(device, swapchain));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_swapchain_images(
    device: *const c_void,
    swapchain: u64,
    count_ptr: *mut u32,
    out_images: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.get_swapchain_images(device, swapchain, count_ptr, out_images))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_acquire_next_image(
    device: *const c_void,
    swapchain: u64,
    semaphore: u64,
    fence: u64,
    out_image_index: *mut u32,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.acquire_next_image(device, swapchain, semaphore, fence, out_image_index)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_queue_present(
    queue: *const c_void,
    wait_sem_count: u32,
    wait_sems: *const u64,
    swapchain_count: u32,
    swapchains: *const u64,
    image_indices: *const u32,
    results: *mut VkResult,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.queue_present(
            queue,
            wait_sem_count,
            wait_sems,
            swapchain_count,
            swapchains,
            image_indices,
            results,
        )
    })
}

pub unsafe fn gcl_vk_get_present_target(
    queue: *const c_void,
    swapchain: u64,
    image_index: u32,
) -> Option<PresentTargetInfo> {
    GLOBAL_VK.with_lock(|st| st.get_present_target(queue, swapchain, image_index))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_memory_win32_handle(
    device: *const c_void,
    memory: u64,
    handle_type: u32,
    out_handle: *mut *mut c_void,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.get_memory_win32_handle(device, memory, handle_type, out_handle))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_memory_win32_handle_properties(
    device: *const c_void,
    handle_type: u32,
    handle: *const c_void,
    out_props: *mut VkMemoryWin32HandlePropertiesKHR,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.get_memory_win32_handle_properties(device, handle_type, handle, out_props)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_translate_spirv_to_ptx(
    spirv_words: *const u32,
    word_count: usize,
    out_ptx: *mut u8,
    out_ptx_cap: usize,
    out_ptx_len: *mut usize,
    out_meta: *mut GclPtxMeta,
) -> VkResult {
    if spirv_words.is_null() || out_ptx.is_null() || out_ptx_cap == 0 {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    let words = unsafe { core::slice::from_raw_parts(spirv_words, word_count) };
    let buf = unsafe { core::slice::from_raw_parts_mut(out_ptx, out_ptx_cap) };
    match translate_spirv_to_ptx(words, buf) {
        Ok((len, meta)) => {
            if !out_ptx_len.is_null() {
                unsafe { *out_ptx_len = len };
            }
            if !out_meta.is_null() {
                unsafe { *out_meta = meta };
            }
            VK_SUCCESS
        }
        Err(PtxTranslateError::OutputBufferTooSmall) => VK_ERROR_OUT_OF_HOST_MEMORY,
        Err(_) => VK_ERROR_INVALID_SHADER_NV,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_descriptor_set_layout(
    device: *const c_void,
    binding_count: u32,
    bindings: *const DescriptorBindingDesc,
    out_layout: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.create_descriptor_set_layout(device, binding_count, bindings, out_layout)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_descriptor_set_layout(
    device: *const c_void,
    layout: u64,
) {
    GLOBAL_VK.with_lock(|st| st.destroy_descriptor_set_layout(device, layout));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_descriptor_pool(
    device: *const c_void,
    max_sets: u32,
    out_pool: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.create_descriptor_pool(device, max_sets, out_pool))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_descriptor_pool(device: *const c_void, pool: u64) {
    GLOBAL_VK.with_lock(|st| st.destroy_descriptor_pool(device, pool));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_allocate_descriptor_sets(
    device: *const c_void,
    pool: u64,
    set_count: u32,
    layouts: *const u64,
    out_sets: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.allocate_descriptor_sets(device, pool, set_count, layouts, out_sets)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_update_descriptor_set_buffer(
    device: *const c_void,
    dst_set: u64,
    dst_binding: u32,
    buffer: u64,
    offset: u64,
    range: u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.update_descriptor_set_buffer(device, dst_set, dst_binding, buffer, offset, range)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_descriptor_set_buffer(
    device: *const c_void,
    set: u64,
    binding: u32,
    out_buffer: *mut u64,
    out_offset: *mut u64,
    out_range: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.get_descriptor_set_buffer(device, set, binding, out_buffer, out_offset, out_range)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_cmd_bind_descriptor_sets(
    cmd: *mut c_void,
    bind_point: u32,
    layout: u64,
    first_set: u32,
    set_count: u32,
    sets: *const u64,
) -> VkResult {
    GLOBAL_CUDA.on_cmd_bind_descriptor_sets(cmd, bind_point, first_set, set_count, sets);
    GLOBAL_VK.with_lock(|st| {
        st.cmd_bind_descriptor_sets(cmd, bind_point, layout, first_set, set_count, sets)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_cmd_push_constants(
    cmd: *mut c_void,
    layout: u64,
    stage_flags: u32,
    offset: u32,
    size: u32,
    values: *const u8,
) -> VkResult {
    GLOBAL_CUDA.on_cmd_push_constants(cmd, offset, size, values);
    GLOBAL_VK.with_lock(|st| {
        st.cmd_push_constants(cmd, layout, stage_flags, offset, size, values)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_image_view(
    device: *const c_void,
    image: u64,
    view_type: u32,
    format: u32,
    out_view: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.create_image_view(device, image, view_type, format, out_view))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_image_view(device: *const c_void, view: u64) {
    GLOBAL_VK.with_lock(|st| st.destroy_image_view(device, view));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_render_pass(
    device: *const c_void,
    attachment_count: u32,
    color_format: u32,
    load_op: u32,
    store_op: u32,
    out_rp: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.create_render_pass(
            device,
            attachment_count,
            color_format,
            load_op,
            store_op,
            out_rp,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_render_pass(device: *const c_void, render_pass: u64) {
    GLOBAL_VK.with_lock(|st| st.destroy_render_pass(device, render_pass));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_framebuffer(
    device: *const c_void,
    render_pass: u64,
    attachment_count: u32,
    attachments: *const u64,
    width: u32,
    height: u32,
    layers: u32,
    out_fb: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.create_framebuffer(
            device,
            render_pass,
            attachment_count,
            attachments,
            width,
            height,
            layers,
            out_fb,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_framebuffer(device: *const c_void, framebuffer: u64) {
    GLOBAL_VK.with_lock(|st| st.destroy_framebuffer(device, framebuffer));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_graphics_pipeline(
    device: *const c_void,
    vert_shader: u64,
    frag_shader: u64,
    layout: u64,
    render_pass: u64,
    out_pipeline: *mut u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.create_graphics_pipeline(
            device,
            vert_shader,
            frag_shader,
            layout,
            render_pass,
            out_pipeline,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_cmd_begin_render_pass(
    cmd: *mut c_void,
    render_pass: u64,
    framebuffer: u64,
    has_clear_color: u32,
    clear_rgba: *const f32,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.cmd_begin_render_pass(cmd, render_pass, framebuffer, has_clear_color != 0, clear_rgba)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_cmd_bind_vertex_buffers(
    cmd: *mut c_void,
    first_binding: u32,
    binding_count: u32,
    buffers: *const u64,
    offsets: *const u64,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.cmd_bind_vertex_buffers(cmd, first_binding, binding_count, buffers, offsets)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_cmd_draw(
    cmd: *mut c_void,
    vertex_count: u32,
    instance_count: u32,
    first_vertex: u32,
    first_instance: u32,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| {
        st.cmd_draw(cmd, vertex_count, instance_count, first_vertex, first_instance)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_cmd_end_render_pass(cmd: *mut c_void) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.cmd_end_render_pass(cmd))
}

// ============================================================================
// VK_KHR_acceleration_structure / VK_KHR_ray_tracing_pipeline / VK_KHR_ray_query
// ============================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_as_build_sizes_khr(
    device: *const c_void,
    build_type: u32,
    as_type: u32,
    primitive_count: u32,
    out_sizes: *mut VkAccelerationStructureBuildSizesInfoKHR,
) -> VkResult {
    if device.is_null() || out_sizes.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    GLOBAL_RT.with_lock(|rt| {
        rt.compute_build_sizes(build_type, as_type, primitive_count, unsafe {
            &mut *out_sizes
        });
    });
    VK_SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_create_as_khr(
    device: *const c_void,
    as_type: u32,
    buffer: u64,
    offset: u64,
    size: u64,
    out_as: *mut u64,
) -> VkResult {
    if device.is_null() || out_as.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    GLOBAL_RT.with_lock(|rt| match rt.create_as(as_type, buffer, offset, size) {
        Ok(handle) => {
            unsafe { *out_as = handle };
            VK_SUCCESS
        }
        Err(rc) => rc,
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_as_khr(device: *const c_void, accel: u64) {
    if device.is_null() || accel == 0 {
        return;
    }
    GLOBAL_RT.with_lock(|rt| rt.destroy_as(accel));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_as_device_address_khr(
    device: *const c_void,
    accel: u64,
) -> u64 {
    if device.is_null() || accel == 0 {
        return 0;
    }
    GLOBAL_RT.with_lock(|rt| rt.get_device_address(accel))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_build_as_host_khr(
    device: *const c_void,
    accel: u64,
    vertices_xyz: *const f32,
    vertex_count: u32,
    vertex_stride_bytes: u32,
    indices: *const u32,
    index_count: u32,
) -> VkResult {
    if device.is_null() || accel == 0 || vertices_xyz.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    GLOBAL_RT.with_lock(|rt| unsafe {
        rt.build_as_host(
            accel,
            vertices_xyz,
            vertex_count,
            vertex_stride_bytes,
            indices,
            index_count,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_trace_ray_test_khr(
    device: *const c_void,
    accel: u64,
    origin: *const f32,
    dir: *const f32,
    t_min: f32,
    t_max: f32,
    out_hit: *mut GclRayHit,
) -> VkResult {
    if device.is_null() || accel == 0 || origin.is_null() || dir.is_null() || out_hit.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    let ray = unsafe {
        Ray {
            origin: [*origin, *origin.add(1), *origin.add(2)],
            dir: [*dir, *dir.add(1), *dir.add(2)],
            t_min,
            t_max,
        }
    };
    GLOBAL_RT.with_lock(|rt| match rt.trace_ray(accel, &ray) {
        Ok(hit) => {
            unsafe { *out_hit = hit };
            VK_SUCCESS
        }
        Err(rc) => rc,
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_update_descriptor_set_as_khr(
    device: *const c_void,
    dst_set: u64,
    dst_binding: u32,
    accel: u64,
) -> VkResult {
    if device.is_null() || dst_set == 0 || accel == 0 {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    GLOBAL_RT.with_lock(|rt| rt.bind_descriptor_as(device as usize, dst_set, dst_binding, accel))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_cmd_trace_rays_khr(
    cmd: *mut c_void,
    width: u32,
    height: u32,
    depth: u32,
) -> VkResult {
    if cmd.is_null() || width == 0 || height == 0 || depth == 0 {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    GLOBAL_CUDA.on_cmd_trace_rays(cmd, width, height, depth);
    VK_SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_ray_query_batch_khr(
    device: *const c_void,
    accel: u64,
    rays: *const GclRayQueryInput,
    ray_count: u32,
    out_hits: *mut GclRayHit,
) -> VkResult {
    if device.is_null() || accel == 0 || rays.is_null() || out_hits.is_null() || ray_count == 0 {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    let count = ray_count as usize;
    let rays_slice = unsafe { core::slice::from_raw_parts(rays, count) };
    let hits_slice = unsafe { core::slice::from_raw_parts_mut(out_hits, count) };
    if GLOBAL_CUDA.ray_query_batch(accel, rays_slice, hits_slice) {
        VK_SUCCESS
    } else {
        VK_ERROR_INITIALIZATION_FAILED
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_get_rt_stats(out_stats: *mut GclVkRtStats) {
    if out_stats.is_null() {
        return;
    }
    unsafe {
        *out_stats = GLOBAL_CUDA.rt_stats();
    }
}
