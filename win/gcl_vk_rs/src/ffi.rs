//! C FFI surface exported by `gcl_vk_rs.lib` for `win/gcl_vk/gcl_vk_icd.c`.

use core::ffi::c_void;

use crate::device_db::{AdapterProfile, parse_pci_bdf};
use crate::dispatch::{
    lookup_device_proc, lookup_instance_proc, lookup_physical_device_proc, resolve_from_table,
};
use crate::spirv::GclSpirvInspection;
use crate::state::{DEVICE_EXTENSIONS, GLOBAL_VK, INSTANCE_EXTENSIONS, VkState};
use crate::types::{
    VK_ERROR_INITIALIZATION_FAILED, VK_SUCCESS, VkBufferCopy, VkExtent3D, VkExtensionProperties,
    VkMemoryRequirements, VkPhysicalDeviceMemoryProperties, VkPhysicalDeviceProperties,
    VkPhysicalDeviceProperties2, VkQueueFamilyProperties, VkResult,
};
use crate::wsi::{
    VkMemoryWin32HandlePropertiesKHR, VkSurfaceCapabilitiesKHR, VkSurfaceFormatKHR,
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
    VkState::enumerate_extensions(DEVICE_EXTENSIONS, count_ptr, props_ptr)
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
pub unsafe extern "C" fn gcl_vk_get_physical_device_memory_properties(
    phys: *const c_void,
    mem_props: *mut VkPhysicalDeviceMemoryProperties,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.get_physical_device_memory_properties(phys, mem_props))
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
pub unsafe extern "C" fn gcl_vk_create_device(
    phys: *const c_void,
    out_device: *mut *mut c_void,
) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.create_device(phys, out_device))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_device(device: *mut c_void) {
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
    GLOBAL_VK.with_lock(|st| {
        st.allocate_memory(
            device,
            allocation_size,
            memory_type_index,
            external_backing,
            external_cap,
            out_mem,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_free_memory(device: *const c_void, memory: u64) -> *mut u8 {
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
    GLOBAL_VK.with_lock(|st| st.map_memory(device, memory, offset, size, out_data))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_unmap_memory(device: *const c_void, memory: u64) -> VkResult {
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
    GLOBAL_VK.with_lock(|st| st.bind_buffer_memory(device, buffer, memory, memory_offset))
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
    GLOBAL_VK.with_lock(|st| st.create_shader_module(device, code_size, code, out_module))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_shader_module(device: *const c_void, module: u64) {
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
    GLOBAL_VK.with_lock(|st| {
        st.create_compute_pipeline(device, shader_module, layout, out_pipeline)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_destroy_pipeline(device: *const c_void, pipeline: u64) {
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
    GLOBAL_VK.with_lock(|st| st.allocate_command_buffers(device, pool, count, out_cmds))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_free_command_buffers(
    device: *const c_void,
    pool: u64,
    count: u32,
    cmds: *const *mut c_void,
) {
    GLOBAL_VK.with_lock(|st| st.free_command_buffers(device, pool, count, cmds));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_begin_command_buffer(cmd: *mut c_void) -> VkResult {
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
    GLOBAL_VK.with_lock(|st| st.cmd_bind_pipeline(cmd, bind_point, pipeline))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_cmd_dispatch(
    cmd: *mut c_void,
    group_x: u32,
    group_y: u32,
    group_z: u32,
) -> VkResult {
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
    GLOBAL_VK.with_lock(|st| {
        st.queue_submit_batch(
            queue,
            cmd_count,
            cmd_buffers,
            signal_sem_count,
            signal_sems,
            fence,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_queue_wait_idle(queue: *const c_void) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.queue_wait_idle(queue))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_device_wait_idle(device: *const c_void) -> VkResult {
    GLOBAL_VK.with_lock(|st| st.device_wait_idle(device))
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
