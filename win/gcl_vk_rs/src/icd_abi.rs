//! Direct Vulkan 1.3 ICD v5 C-ABI entry points and procedure dispatch table.
//!
//! Exports all `vk*`, `vk_icd*`, and `gclVk*` symbols directly from `gcl_vk_rs.lib`
//! so `win/gcl_vk/gcl_vk_icd.c` remains a minimal Win32 `nvcuda.dll` probe shim.

#![allow(non_snake_case)]

use core::ffi::c_void;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::cuda_backend::{GLOBAL_CUDA, GclVkCudaStats};
use crate::dispatch::{
    VK_PROC_COUNT, lookup_device_proc, lookup_instance_proc, lookup_physical_device_proc,
    resolve_from_table,
};
use crate::ffi::{
    gcl_vk_acquire_next_image, gcl_vk_allocate_command_buffers, gcl_vk_allocate_descriptor_sets,
    gcl_vk_allocate_memory, gcl_vk_begin_command_buffer, gcl_vk_bind_buffer_memory,
    gcl_vk_bind_image_memory, gcl_vk_build_as_host_khr, gcl_vk_cmd_begin_render_pass,
    gcl_vk_cmd_bind_descriptor_sets, gcl_vk_cmd_bind_pipeline, gcl_vk_cmd_bind_vertex_buffers,
    gcl_vk_cmd_copy_buffer, gcl_vk_cmd_dispatch, gcl_vk_cmd_draw, gcl_vk_cmd_end_render_pass,
    gcl_vk_cmd_push_constants, gcl_vk_cmd_trace_rays_khr, gcl_vk_create_as_khr,
    gcl_vk_create_buffer, gcl_vk_create_command_pool, gcl_vk_create_compute_pipeline,
    gcl_vk_create_descriptor_pool, gcl_vk_create_descriptor_set_layout, gcl_vk_create_device,
    gcl_vk_create_fence, gcl_vk_create_framebuffer, gcl_vk_create_graphics_pipeline,
    gcl_vk_create_image, gcl_vk_create_image_view, gcl_vk_create_instance,
    gcl_vk_create_pipeline_layout, gcl_vk_create_render_pass, gcl_vk_create_semaphore,
    gcl_vk_create_shader_module, gcl_vk_create_swapchain, gcl_vk_create_win32_surface,
    gcl_vk_destroy_as_khr, gcl_vk_destroy_buffer, gcl_vk_destroy_command_pool,
    gcl_vk_destroy_descriptor_pool, gcl_vk_destroy_descriptor_set_layout, gcl_vk_destroy_device,
    gcl_vk_destroy_fence, gcl_vk_destroy_framebuffer, gcl_vk_destroy_image,
    gcl_vk_destroy_image_view, gcl_vk_destroy_instance, gcl_vk_destroy_pipeline,
    gcl_vk_destroy_pipeline_layout, gcl_vk_destroy_render_pass, gcl_vk_destroy_semaphore,
    gcl_vk_destroy_shader_module, gcl_vk_destroy_surface, gcl_vk_destroy_swapchain,
    gcl_vk_device_wait_idle, gcl_vk_end_command_buffer, gcl_vk_enumerate_device_extensions,
    gcl_vk_enumerate_instance_extensions, gcl_vk_enumerate_instance_version,
    gcl_vk_enumerate_physical_devices, gcl_vk_free_command_buffers, gcl_vk_free_memory,
    gcl_vk_get_as_build_sizes_khr, gcl_vk_get_as_device_address_khr,
    gcl_vk_get_buffer_memory_requirements, gcl_vk_get_cuda_backing_stats, gcl_vk_get_device_queue,
    gcl_vk_get_fence_status, gcl_vk_get_image_memory_requirements,
    gcl_vk_get_memory_win32_handle, gcl_vk_get_memory_win32_handle_properties,
    gcl_vk_get_physical_device_features, gcl_vk_get_physical_device_features2,
    gcl_vk_get_physical_device_memory_properties, gcl_vk_get_physical_device_memory_properties2,
    gcl_vk_get_physical_device_properties, gcl_vk_get_physical_device_properties2,
    gcl_vk_get_physical_device_queue_family_properties,
    gcl_vk_get_physical_device_queue_family_properties2,
    gcl_vk_get_physical_device_surface_capabilities, gcl_vk_get_physical_device_surface_formats,
    gcl_vk_get_physical_device_surface_present_modes, gcl_vk_get_physical_device_surface_support,
    gcl_vk_get_present_target, gcl_vk_get_rt_stats, gcl_vk_get_swapchain_images,
    gcl_vk_inspect_shader_module,
    gcl_vk_map_memory, gcl_vk_negotiate_icd_version, gcl_vk_queue_present,
    gcl_vk_queue_submit_batch, gcl_vk_queue_wait_idle, gcl_vk_ray_query_batch_khr,
    gcl_vk_reset_fences, gcl_vk_trace_ray_test_khr, gcl_vk_unmap_memory,
    gcl_vk_update_descriptor_set_as_khr, gcl_vk_update_descriptor_set_buffer,
    gcl_vk_wait_for_fences,
};
use crate::rt_pipeline::{GclRayHit, GclRayQueryInput, GclVkRtStats};
use crate::spirv::GclSpirvInspection;
use crate::state::DescriptorBindingDesc;
use crate::types::{
    VK_ERROR_INITIALIZATION_FAILED, VK_ERROR_OUT_OF_HOST_MEMORY, VK_SUCCESS,
    VkAccelerationStructureBuildSizesInfoKHR, VkBufferCopy, VkExtent2D, VkExtent3D,
    VkExtensionProperties, VkLayerProperties, VkMemoryRequirements, VkPhysicalDeviceFeatures,
    VkPhysicalDeviceFeatures2, VkPhysicalDeviceMemoryProperties,
    VkPhysicalDeviceMemoryProperties2, VkPhysicalDeviceProperties, VkPhysicalDeviceProperties2,
    VkQueueFamilyProperties, VkQueueFamilyProperties2, VkRect2D, VkResult,
};
use crate::wsi::{
    GLOBAL_WSI, VK_FORMAT_B8G8R8A8_UNORM, VkMemoryWin32HandlePropertiesKHR,
    VkSurfaceCapabilitiesKHR, VkSurfaceFormatKHR, convert_pixels_to_bgra8_topdown,
};

const VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET_ACCELERATION_STRUCTURE_KHR: u32 = 1_000_150_007;

// ============================================================================
// Optional C probe hook (registered by gcl_vk_icd.c DllMain on DLL load)
// ============================================================================

static PROBE_HOOK: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

#[unsafe(no_mangle)]
pub extern "C" fn gcl_vk_set_probe_hook(hook: Option<extern "C" fn()>) {
    let ptr = match hook {
        Some(f) => f as *mut c_void,
        None => ptr::null_mut(),
    };
    PROBE_HOOK.store(ptr, Ordering::Release);
}

#[inline]
fn run_probe_hook() {
    let ptr = PROBE_HOOK.load(Ordering::Acquire);
    if !ptr.is_null() {
        let f: extern "C" fn() = unsafe { core::mem::transmute(ptr) };
        f();
    }
}

// ============================================================================
// Win32 kernel32 host memory / file mapping / client rect helpers
// ============================================================================

#[cfg(target_os = "windows")]
mod win32 {
    use core::ffi::c_void;
    use core::ptr;

    const HEAP_ZERO_MEMORY: u32 = 0x0000_0008;
    const INVALID_HANDLE_VALUE: isize = -1;
    const PAGE_READWRITE: u32 = 0x04;

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetProcessHeap() -> *mut c_void;
        fn HeapAlloc(h_heap: *mut c_void, dw_flags: u32, dw_bytes: usize) -> *mut c_void;
        fn HeapFree(h_heap: *mut c_void, dw_flags: u32, lp_mem: *mut c_void) -> i32;
        fn CreateFileMappingA(
            h_file: isize,
            lp_file_mapping_attributes: *mut c_void,
            fl_protect: u32,
            dw_maximum_size_high: u32,
            dw_maximum_size_low: u32,
            lp_name: *const u8,
        ) -> *mut c_void;
        fn GetModuleHandleA(lp_module_name: *const u8) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *const c_void;
    }

    pub unsafe fn heap_alloc_zero(size: usize) -> *mut u8 {
        unsafe { HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, size) as *mut u8 }
    }

    pub unsafe fn heap_free(ptr: *mut u8) {
        if !ptr.is_null() {
            unsafe {
                let _ = HeapFree(GetProcessHeap(), 0, ptr as *mut c_void);
            }
        }
    }

    pub unsafe fn get_client_rect(hwnd: *mut c_void) -> (u32, u32) {
        if hwnd.is_null() {
            return (0, 0);
        }
        let huser32 = unsafe { GetModuleHandleA(b"user32.dll\0".as_ptr()) };
        if huser32.is_null() {
            return (0, 0);
        }
        let proc = unsafe { GetProcAddress(huser32, b"GetClientRect\0".as_ptr()) };
        if proc.is_null() {
            return (0, 0);
        }
        type PfnGetClientRect = unsafe extern "system" fn(*mut c_void, *mut Rect) -> i32;
        let f_rect: PfnGetClientRect = unsafe { core::mem::transmute(proc) };
        let mut rc = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if unsafe { f_rect(hwnd, &mut rc) } != 0 && rc.right > rc.left && rc.bottom > rc.top {
            ((rc.right - rc.left) as u32, (rc.bottom - rc.top) as u32)
        } else {
            (0, 0)
        }
    }

    pub unsafe fn create_opaque_win32_mapping() -> *mut c_void {
        unsafe {
            CreateFileMappingA(
                INVALID_HANDLE_VALUE,
                ptr::null_mut(),
                PAGE_READWRITE,
                0,
                4096,
                ptr::null(),
            )
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod win32 {
    use core::ffi::c_void;
    use core::ptr;

    pub unsafe fn heap_alloc_zero(_size: usize) -> *mut u8 {
        ptr::null_mut()
    }
    pub unsafe fn heap_free(_ptr: *mut u8) {}
    pub unsafe fn get_client_rect(_hwnd: *mut c_void) -> (u32, u32) {
        (0, 0)
    }
    pub unsafe fn create_opaque_win32_mapping() -> *mut c_void {
        ptr::null_mut()
    }
}

// ============================================================================
// Vulkan CreateInfo / Command ABI structs (#[repr(C)])
// ============================================================================

#[repr(C)]
pub struct VkMemoryAllocateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub allocation_size: u64,
    pub memory_type_index: u32,
}

#[repr(C)]
pub struct VkBufferCreateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub flags: u32,
    pub size: u64,
    pub usage: u32,
    pub sharing_mode: u32,
    pub queue_family_index_count: u32,
    pub p_queue_family_indices: *const u32,
}

#[repr(C)]
pub struct VkImageCreateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub flags: u32,
    pub image_type: u32,
    pub format: u32,
    pub extent: VkExtent3D,
    pub mip_levels: u32,
    pub array_layers: u32,
    pub samples: u32,
    pub tiling: u32,
    pub usage: u32,
    pub sharing_mode: u32,
    pub queue_family_index_count: u32,
    pub p_queue_family_indices: *const u32,
    pub initial_layout: u32,
}

#[repr(C)]
pub struct VkShaderModuleCreateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub flags: u32,
    pub code_size: usize,
    pub p_code: *const u32,
}

#[repr(C)]
pub struct VkPipelineShaderStageCreateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub flags: u32,
    pub stage: u32,
    pub module: u64,
    pub p_name: *const u8,
    pub p_specialization_info: *const c_void,
}

#[repr(C)]
pub struct VkComputePipelineCreateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub flags: u32,
    pub stage: VkPipelineShaderStageCreateInfo,
    pub layout: u64,
    pub base_pipeline_handle: u64,
    pub base_pipeline_index: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct VkComponentMapping {
    pub r: u32,
    pub g: u32,
    pub b: u32,
    pub a: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct VkImageSubresourceRange {
    pub aspect_mask: u32,
    pub base_mip_level: u32,
    pub level_count: u32,
    pub base_array_layer: u32,
    pub layer_count: u32,
}

#[repr(C)]
pub struct VkImageViewCreateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub flags: u32,
    pub image: u64,
    pub view_type: u32,
    pub format: u32,
    pub components: VkComponentMapping,
    pub subresource_range: VkImageSubresourceRange,
}

#[repr(C)]
pub struct VkAttachmentDescription {
    pub flags: u32,
    pub format: u32,
    pub samples: u32,
    pub load_op: u32,
    pub store_op: u32,
    pub stencil_load_op: u32,
    pub stencil_store_op: u32,
    pub initial_layout: u32,
    pub final_layout: u32,
}

#[repr(C)]
pub struct VkRenderPassCreateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub flags: u32,
    pub attachment_count: u32,
    pub p_attachments: *const VkAttachmentDescription,
    pub subpass_count: u32,
    pub p_subpasses: *const c_void,
    pub dependency_count: u32,
    pub p_dependencies: *const c_void,
}

#[repr(C)]
pub struct VkFramebufferCreateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub flags: u32,
    pub render_pass: u64,
    pub attachment_count: u32,
    pub p_attachments: *const u64,
    pub width: u32,
    pub height: u32,
    pub layers: u32,
}

#[repr(C)]
pub struct VkGraphicsPipelineCreateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub flags: u32,
    pub stage_count: u32,
    pub p_stages: *const VkPipelineShaderStageCreateInfo,
    pub p_vertex_input_state: *const c_void,
    pub p_input_assembly_state: *const c_void,
    pub p_tessellation_state: *const c_void,
    pub p_viewport_state: *const c_void,
    pub p_rasterization_state: *const c_void,
    pub p_multisample_state: *const c_void,
    pub p_depth_stencil_state: *const c_void,
    pub p_color_blend_state: *const c_void,
    pub p_dynamic_state: *const c_void,
    pub layout: u64,
    pub render_pass: u64,
    pub subpass: u32,
    pub base_pipeline_handle: u64,
    pub base_pipeline_index: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub union VkClearColorValue {
    pub float32: [f32; 4],
    pub int32: [i32; 4],
    pub uint32: [u32; 4],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct VkClearDepthStencilValue {
    pub depth: f32,
    pub stencil: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub union VkClearValue {
    pub color: VkClearColorValue,
    pub depth_stencil: VkClearDepthStencilValue,
}

#[repr(C)]
pub struct VkRenderPassBeginInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub render_pass: u64,
    pub framebuffer: u64,
    pub render_area: VkRect2D,
    pub clear_value_count: u32,
    pub p_clear_values: *const VkClearValue,
}

#[repr(C)]
pub struct VkCommandPoolCreateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub flags: u32,
    pub queue_family_index: u32,
}

#[repr(C)]
pub struct VkCommandBufferAllocateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub command_pool: u64,
    pub level: u32,
    pub command_buffer_count: u32,
}

#[repr(C)]
pub struct VkFenceCreateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub flags: u32,
}

#[repr(C)]
pub struct VkSubmitInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub wait_semaphore_count: u32,
    pub p_wait_semaphores: *const u64,
    pub p_wait_dst_stage_mask: *const u32,
    pub command_buffer_count: u32,
    pub p_command_buffers: *const *mut c_void,
    pub signal_semaphore_count: u32,
    pub p_signal_semaphores: *const u64,
}

#[repr(C)]
pub struct VkWin32SurfaceCreateInfoKHR {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub flags: u32,
    pub hinstance: *mut c_void,
    pub hwnd: *mut c_void,
}

#[repr(C)]
pub struct VkSwapchainCreateInfoKHR {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub flags: u32,
    pub surface: u64,
    pub min_image_count: u32,
    pub image_format: u32,
    pub image_color_space: u32,
    pub image_extent: VkExtent2D,
    pub image_array_layers: u32,
    pub image_usage: u32,
    pub image_sharing_mode: u32,
    pub queue_family_index_count: u32,
    pub p_queue_family_indices: *const u32,
    pub pre_transform: u32,
    pub composite_alpha: u32,
    pub present_mode: u32,
    pub clipped: u32,
    pub old_swapchain: u64,
}

#[repr(C)]
pub struct VkPresentInfoKHR {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub wait_semaphore_count: u32,
    pub p_wait_semaphores: *const u64,
    pub swapchain_count: u32,
    pub p_swapchains: *const u64,
    pub p_image_indices: *const u32,
    pub p_results: *mut VkResult,
}

#[repr(C)]
pub struct VkMemoryGetWin32HandleInfoKHR {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub memory: u64,
    pub handle_type: u32,
}

#[repr(C)]
pub struct VkDescriptorSetLayoutBinding {
    pub binding: u32,
    pub descriptor_type: u32,
    pub descriptor_count: u32,
    pub stage_flags: u32,
    pub p_immutable_samplers: *const c_void,
}

#[repr(C)]
pub struct VkDescriptorSetLayoutCreateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub flags: u32,
    pub binding_count: u32,
    pub p_bindings: *const VkDescriptorSetLayoutBinding,
}

#[repr(C)]
pub struct VkDescriptorPoolCreateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub flags: u32,
    pub max_sets: u32,
    pub pool_size_count: u32,
    pub p_pool_sizes: *const c_void,
}

#[repr(C)]
pub struct VkDescriptorSetAllocateInfo {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub descriptor_pool: u64,
    pub descriptor_set_count: u32,
    pub p_set_layouts: *const u64,
}

#[repr(C)]
pub struct VkDescriptorBufferInfo {
    pub buffer: u64,
    pub offset: u64,
    pub range: u64,
}

#[repr(C)]
pub struct VkWriteDescriptorSet {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub dst_set: u64,
    pub dst_binding: u32,
    pub dst_array_element: u32,
    pub descriptor_count: u32,
    pub descriptor_type: u32,
    pub p_image_info: *const c_void,
    pub p_buffer_info: *const VkDescriptorBufferInfo,
    pub p_texel_buffer_view: *const c_void,
}

#[repr(C)]
pub struct VkWriteDescriptorSetAccelerationStructureKHR {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub acceleration_structure_count: u32,
    pub p_acceleration_structures: *const u64,
}

#[repr(C)]
pub struct VkAccelerationStructureCreateInfoKHR {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub create_flags: u32,
    pub buffer: u64,
    pub offset: u64,
    pub size: u64,
    pub as_type: u32,
    pub device_address: u64,
}

#[repr(C)]
pub struct VkAccelerationStructureDeviceAddressInfoKHR {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub acceleration_structure: u64,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub union VkDeviceOrHostAddressConstKHR {
    pub device_address: u64,
    pub host_address: *const c_void,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub union VkDeviceOrHostAddressKHR {
    pub device_address: u64,
    pub host_address: *mut c_void,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct VkAccelerationStructureGeometryTrianglesDataKHR {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub vertex_format: u32,
    pub vertex_data: VkDeviceOrHostAddressConstKHR,
    pub vertex_stride: u64,
    pub max_vertex: u32,
    pub index_type: u32,
    pub index_data: VkDeviceOrHostAddressConstKHR,
    pub transform_data: VkDeviceOrHostAddressConstKHR,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct VkAccelerationStructureGeometryAabbsDataKHR {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub data: VkDeviceOrHostAddressConstKHR,
    pub stride: u64,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct VkAccelerationStructureGeometryInstancesDataKHR {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub array_of_pointers: u32,
    pub data: VkDeviceOrHostAddressConstKHR,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub union VkAccelerationStructureGeometryDataKHR {
    pub triangles: VkAccelerationStructureGeometryTrianglesDataKHR,
    pub aabbs: VkAccelerationStructureGeometryAabbsDataKHR,
    pub instances: VkAccelerationStructureGeometryInstancesDataKHR,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct VkAccelerationStructureGeometryKHR {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub geometry_type: u32,
    pub geometry: VkAccelerationStructureGeometryDataKHR,
    pub flags: u32,
}

#[repr(C)]
pub struct VkAccelerationStructureBuildGeometryInfoKHR {
    pub s_type: u32,
    pub p_next: *const c_void,
    pub as_type: u32,
    pub flags: u32,
    pub mode: u32,
    pub src_acceleration_structure: u64,
    pub dst_acceleration_structure: u64,
    pub geometry_count: u32,
    pub p_geometries: *const VkAccelerationStructureGeometryKHR,
    pub pp_geometries: *const *const VkAccelerationStructureGeometryKHR,
    pub scratch_data: VkDeviceOrHostAddressKHR,
}

#[repr(C)]
pub struct VkAccelerationStructureBuildRangeInfoKHR {
    pub primitive_count: u32,
    pub primitive_offset: u32,
    pub first_vertex: u32,
    pub transform_offset: u32,
}

// ============================================================================
// Core Vulkan 1.3 entry points
// ============================================================================

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkEnumerateInstanceVersion(p_api_version: *mut u32) -> VkResult {
    unsafe { gcl_vk_enumerate_instance_version(p_api_version) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkEnumerateInstanceExtensionProperties(
    _p_layer_name: *const u8,
    p_property_count: *mut u32,
    p_properties: *mut VkExtensionProperties,
) -> VkResult {
    unsafe { gcl_vk_enumerate_instance_extensions(p_property_count, p_properties) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkEnumerateInstanceLayerProperties(
    p_property_count: *mut u32,
    _p_properties: *mut VkLayerProperties,
) -> VkResult {
    if p_property_count.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    unsafe { *p_property_count = 0 };
    VK_SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateInstance(
    _p_create_info: *const c_void,
    _p_allocator: *const c_void,
    p_instance: *mut *mut c_void,
) -> VkResult {
    run_probe_hook();
    unsafe { gcl_vk_create_instance(p_instance) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyInstance(
    instance: *mut c_void,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_instance(instance) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkEnumeratePhysicalDevices(
    instance: *mut c_void,
    p_physical_device_count: *mut u32,
    p_physical_devices: *mut *mut c_void,
) -> VkResult {
    unsafe {
        gcl_vk_enumerate_physical_devices(instance, p_physical_device_count, p_physical_devices)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceProperties(
    physical_device: *const c_void,
    p_properties: *mut VkPhysicalDeviceProperties,
) {
    unsafe {
        let _ = gcl_vk_get_physical_device_properties(physical_device, p_properties);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceProperties2(
    physical_device: *const c_void,
    p_properties: *mut VkPhysicalDeviceProperties2,
) {
    unsafe {
        let _ = gcl_vk_get_physical_device_properties2(physical_device, p_properties);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceFeatures(
    physical_device: *const c_void,
    p_features: *mut VkPhysicalDeviceFeatures,
) {
    unsafe {
        let _ = gcl_vk_get_physical_device_features(physical_device, p_features);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceFeatures2(
    physical_device: *const c_void,
    p_features: *mut VkPhysicalDeviceFeatures2,
) {
    unsafe {
        let _ = gcl_vk_get_physical_device_features2(physical_device, p_features);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceMemoryProperties(
    physical_device: *const c_void,
    p_memory_properties: *mut VkPhysicalDeviceMemoryProperties,
) {
    unsafe {
        let _ = gcl_vk_get_physical_device_memory_properties(physical_device, p_memory_properties);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceMemoryProperties2(
    physical_device: *const c_void,
    p_memory_properties: *mut VkPhysicalDeviceMemoryProperties2,
) {
    unsafe {
        let _ =
            gcl_vk_get_physical_device_memory_properties2(physical_device, p_memory_properties);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceQueueFamilyProperties(
    physical_device: *const c_void,
    p_queue_family_property_count: *mut u32,
    p_queue_family_properties: *mut VkQueueFamilyProperties,
) {
    unsafe {
        let _ = gcl_vk_get_physical_device_queue_family_properties(
            physical_device,
            p_queue_family_property_count,
            p_queue_family_properties,
        );
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceQueueFamilyProperties2(
    physical_device: *const c_void,
    p_queue_family_property_count: *mut u32,
    p_queue_family_properties: *mut VkQueueFamilyProperties2,
) {
    unsafe {
        let _ = gcl_vk_get_physical_device_queue_family_properties2(
            physical_device,
            p_queue_family_property_count,
            p_queue_family_properties,
        );
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkEnumerateDeviceExtensionProperties(
    _physical_device: *const c_void,
    _p_layer_name: *const u8,
    p_property_count: *mut u32,
    p_properties: *mut VkExtensionProperties,
) -> VkResult {
    unsafe { gcl_vk_enumerate_device_extensions(p_property_count, p_properties) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateDevice(
    physical_device: *const c_void,
    _p_create_info: *const c_void,
    _p_allocator: *const c_void,
    p_device: *mut *mut c_void,
) -> VkResult {
    unsafe { gcl_vk_create_device(physical_device, p_device) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyDevice(device: *mut c_void, _p_allocator: *const c_void) {
    unsafe { gcl_vk_destroy_device(device) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeviceQueue(
    device: *mut c_void,
    queue_family_index: u32,
    queue_index: u32,
    p_queue: *mut *mut c_void,
) {
    unsafe {
        let _ = gcl_vk_get_device_queue(device, queue_family_index, queue_index, p_queue);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkAllocateMemory(
    device: *const c_void,
    p_allocate_info: *const VkMemoryAllocateInfo,
    _p_allocator: *const c_void,
    p_memory: *mut u64,
) -> VkResult {
    if p_allocate_info.is_null() || p_memory.is_null() {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    let info = unsafe { &*p_allocate_info };
    let mut ext: *mut u8 = ptr::null_mut();
    let mut ext_cap: usize = 0;
    if info.allocation_size > 4096 && info.allocation_size <= (64u64 * 1024 * 1024) {
        ext = unsafe { win32::heap_alloc_zero(info.allocation_size as usize) };
        if ext.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        ext_cap = info.allocation_size as usize;
    }
    let rc = unsafe {
        gcl_vk_allocate_memory(
            device,
            info.allocation_size,
            info.memory_type_index,
            ext,
            ext_cap,
            p_memory,
        )
    };
    if rc != VK_SUCCESS && !ext.is_null() {
        unsafe { win32::heap_free(ext) };
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkFreeMemory(
    device: *const c_void,
    memory: u64,
    _p_allocator: *const c_void,
) {
    let ext = unsafe { gcl_vk_free_memory(device, memory) };
    if !ext.is_null() {
        unsafe { win32::heap_free(ext) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkMapMemory(
    device: *const c_void,
    memory: u64,
    offset: u64,
    size: u64,
    _flags: u32,
    pp_data: *mut *mut c_void,
) -> VkResult {
    unsafe { gcl_vk_map_memory(device, memory, offset, size, pp_data) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkUnmapMemory(device: *const c_void, memory: u64) {
    unsafe {
        let _ = gcl_vk_unmap_memory(device, memory);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateBuffer(
    device: *const c_void,
    p_create_info: *const VkBufferCreateInfo,
    _p_allocator: *const c_void,
    p_buffer: *mut u64,
) -> VkResult {
    if p_create_info.is_null() {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    let info = unsafe { &*p_create_info };
    unsafe { gcl_vk_create_buffer(device, info.size, info.usage, p_buffer) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyBuffer(
    device: *const c_void,
    buffer: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_buffer(device, buffer) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetBufferMemoryRequirements(
    device: *const c_void,
    buffer: u64,
    p_memory_requirements: *mut VkMemoryRequirements,
) {
    unsafe {
        let _ = gcl_vk_get_buffer_memory_requirements(device, buffer, p_memory_requirements);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkBindBufferMemory(
    device: *const c_void,
    buffer: u64,
    memory: u64,
    memory_offset: u64,
) -> VkResult {
    unsafe { gcl_vk_bind_buffer_memory(device, buffer, memory, memory_offset) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateImage(
    device: *const c_void,
    p_create_info: *const VkImageCreateInfo,
    _p_allocator: *const c_void,
    p_image: *mut u64,
) -> VkResult {
    if p_create_info.is_null() {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    let info = unsafe { &*p_create_info };
    unsafe {
        gcl_vk_create_image(
            device,
            info.image_type,
            info.format,
            info.extent.width,
            info.extent.height,
            info.extent.depth,
            info.mip_levels,
            info.array_layers,
            info.usage,
            p_image,
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyImage(
    device: *const c_void,
    image: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_image(device, image) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetImageMemoryRequirements(
    device: *const c_void,
    image: u64,
    p_memory_requirements: *mut VkMemoryRequirements,
) {
    unsafe {
        let _ = gcl_vk_get_image_memory_requirements(device, image, p_memory_requirements);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkBindImageMemory(
    device: *const c_void,
    image: u64,
    memory: u64,
    memory_offset: u64,
) -> VkResult {
    unsafe { gcl_vk_bind_image_memory(device, image, memory, memory_offset) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateImageView(
    device: *const c_void,
    p_create_info: *const VkImageViewCreateInfo,
    _p_allocator: *const c_void,
    p_view: *mut u64,
) -> VkResult {
    if p_create_info.is_null() || p_view.is_null() {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    let info = unsafe { &*p_create_info };
    unsafe { gcl_vk_create_image_view(device, info.image, info.view_type, info.format, p_view) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyImageView(
    device: *const c_void,
    image_view: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_image_view(device, image_view) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateRenderPass(
    device: *const c_void,
    p_create_info: *const VkRenderPassCreateInfo,
    _p_allocator: *const c_void,
    p_render_pass: *mut u64,
) -> VkResult {
    if p_create_info.is_null() || p_render_pass.is_null() {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    let info = unsafe { &*p_create_info };
    let mut fmt = 37u32;
    let mut load_op = 1u32;
    let mut store_op = 0u32;
    if info.attachment_count > 0 && !info.p_attachments.is_null() {
        let att = unsafe { &*info.p_attachments };
        fmt = att.format;
        load_op = att.load_op;
        store_op = att.store_op;
    }
    unsafe {
        gcl_vk_create_render_pass(
            device,
            info.attachment_count,
            fmt,
            load_op,
            store_op,
            p_render_pass,
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyRenderPass(
    device: *const c_void,
    render_pass: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_render_pass(device, render_pass) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateFramebuffer(
    device: *const c_void,
    p_create_info: *const VkFramebufferCreateInfo,
    _p_allocator: *const c_void,
    p_framebuffer: *mut u64,
) -> VkResult {
    if p_create_info.is_null() || p_framebuffer.is_null() {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    let info = unsafe { &*p_create_info };
    unsafe {
        gcl_vk_create_framebuffer(
            device,
            info.render_pass,
            info.attachment_count,
            info.p_attachments,
            info.width,
            info.height,
            info.layers,
            p_framebuffer,
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyFramebuffer(
    device: *const c_void,
    framebuffer: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_framebuffer(device, framebuffer) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateGraphicsPipelines(
    device: *const c_void,
    _pipeline_cache: u64,
    create_info_count: u32,
    p_create_infos: *const VkGraphicsPipelineCreateInfo,
    _p_allocator: *const c_void,
    p_pipelines: *mut u64,
) -> VkResult {
    if p_create_infos.is_null() || p_pipelines.is_null() || create_info_count == 0 {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    for i in 0..create_info_count as usize {
        let info = unsafe { &*p_create_infos.add(i) };
        let mut vert_sh = 0u64;
        let mut frag_sh = 0u64;
        if info.stage_count > 0 && !info.p_stages.is_null() {
            for s in 0..info.stage_count as usize {
                let st = unsafe { &*info.p_stages.add(s) };
                if st.stage == 0x0000_0001 {
                    vert_sh = st.module;
                } else if st.stage == 0x0000_0010 {
                    frag_sh = st.module;
                } else if vert_sh == 0 {
                    vert_sh = st.module;
                } else if frag_sh == 0 {
                    frag_sh = st.module;
                }
            }
        }
        let rc = unsafe {
            gcl_vk_create_graphics_pipeline(
                device,
                vert_sh,
                frag_sh,
                info.layout,
                info.render_pass,
                p_pipelines.add(i),
            )
        };
        if rc != VK_SUCCESS {
            return rc;
        }
    }
    VK_SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBeginRenderPass(
    command_buffer: *mut c_void,
    p_render_pass_begin: *const VkRenderPassBeginInfo,
    _contents: u32,
) {
    if p_render_pass_begin.is_null() {
        return;
    }
    let info = unsafe { &*p_render_pass_begin };
    let has_clear = info.clear_value_count > 0 && !info.p_clear_values.is_null();
    let rgba = if has_clear {
        unsafe { (*info.p_clear_values).color.float32.as_ptr() }
    } else {
        ptr::null()
    };
    unsafe {
        let _ = gcl_vk_cmd_begin_render_pass(
            command_buffer,
            info.render_pass,
            info.framebuffer,
            u32::from(has_clear),
            rgba,
        );
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBindVertexBuffers(
    command_buffer: *mut c_void,
    first_binding: u32,
    binding_count: u32,
    p_buffers: *const u64,
    p_offsets: *const u64,
) {
    unsafe {
        let _ = gcl_vk_cmd_bind_vertex_buffers(
            command_buffer,
            first_binding,
            binding_count,
            p_buffers,
            p_offsets,
        );
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdDraw(
    command_buffer: *mut c_void,
    vertex_count: u32,
    instance_count: u32,
    first_vertex: u32,
    first_instance: u32,
) {
    unsafe {
        let _ = gcl_vk_cmd_draw(
            command_buffer,
            vertex_count,
            instance_count,
            first_vertex,
            first_instance,
        );
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdEndRenderPass(command_buffer: *mut c_void) {
    unsafe {
        let _ = gcl_vk_cmd_end_render_pass(command_buffer);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateShaderModule(
    device: *const c_void,
    p_create_info: *const VkShaderModuleCreateInfo,
    _p_allocator: *const c_void,
    p_shader_module: *mut u64,
) -> VkResult {
    if p_create_info.is_null() {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    let info = unsafe { &*p_create_info };
    unsafe { gcl_vk_create_shader_module(device, info.code_size, info.p_code, p_shader_module) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyShaderModule(
    device: *const c_void,
    shader_module: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_shader_module(device, shader_module) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreatePipelineLayout(
    device: *const c_void,
    _p_create_info: *const c_void,
    _p_allocator: *const c_void,
    p_pipeline_layout: *mut u64,
) -> VkResult {
    unsafe { gcl_vk_create_pipeline_layout(device, p_pipeline_layout) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyPipelineLayout(
    device: *const c_void,
    pipeline_layout: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_pipeline_layout(device, pipeline_layout) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateComputePipelines(
    device: *const c_void,
    _pipeline_cache: u64,
    create_info_count: u32,
    p_create_infos: *const VkComputePipelineCreateInfo,
    _p_allocator: *const c_void,
    p_pipelines: *mut u64,
) -> VkResult {
    if p_create_infos.is_null() || p_pipelines.is_null() || create_info_count == 0 {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    for i in 0..create_info_count as usize {
        let info = unsafe { &*p_create_infos.add(i) };
        let rc = unsafe {
            gcl_vk_create_compute_pipeline(
                device,
                info.stage.module,
                info.layout,
                p_pipelines.add(i),
            )
        };
        if rc != VK_SUCCESS {
            return rc;
        }
    }
    VK_SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyPipeline(
    device: *const c_void,
    pipeline: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_pipeline(device, pipeline) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateDescriptorSetLayout(
    device: *const c_void,
    p_create_info: *const VkDescriptorSetLayoutCreateInfo,
    _p_allocator: *const c_void,
    p_set_layout: *mut u64,
) -> VkResult {
    if p_create_info.is_null() || p_set_layout.is_null() {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    let info = unsafe { &*p_create_info };
    let cnt = info.binding_count as usize;
    if cnt > 16 {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    let mut descs = [DescriptorBindingDesc::default(); 16];
    if cnt > 0 {
        if info.p_bindings.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for i in 0..cnt {
            let b = unsafe { &*info.p_bindings.add(i) };
            descs[i] = DescriptorBindingDesc {
                binding: b.binding,
                descriptor_type: b.descriptor_type,
                descriptor_count: b.descriptor_count,
                stage_flags: b.stage_flags,
            };
        }
    }
    let ptr = if cnt > 0 { descs.as_ptr() } else { ptr::null() };
    unsafe { gcl_vk_create_descriptor_set_layout(device, info.binding_count, ptr, p_set_layout) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyDescriptorSetLayout(
    device: *const c_void,
    descriptor_set_layout: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_descriptor_set_layout(device, descriptor_set_layout) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateDescriptorPool(
    device: *const c_void,
    p_create_info: *const VkDescriptorPoolCreateInfo,
    _p_allocator: *const c_void,
    p_descriptor_pool: *mut u64,
) -> VkResult {
    if p_create_info.is_null() || p_descriptor_pool.is_null() {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    let info = unsafe { &*p_create_info };
    unsafe { gcl_vk_create_descriptor_pool(device, info.max_sets, p_descriptor_pool) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyDescriptorPool(
    device: *const c_void,
    descriptor_pool: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_descriptor_pool(device, descriptor_pool) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkAllocateDescriptorSets(
    device: *const c_void,
    p_allocate_info: *const VkDescriptorSetAllocateInfo,
    p_descriptor_sets: *mut u64,
) -> VkResult {
    if p_allocate_info.is_null() || p_descriptor_sets.is_null() {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    let info = unsafe { &*p_allocate_info };
    unsafe {
        gcl_vk_allocate_descriptor_sets(
            device,
            info.descriptor_pool,
            info.descriptor_set_count,
            info.p_set_layouts,
            p_descriptor_sets,
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkUpdateDescriptorSets(
    device: *const c_void,
    descriptor_write_count: u32,
    p_descriptor_writes: *const VkWriteDescriptorSet,
    _descriptor_copy_count: u32,
    _p_descriptor_copies: *const c_void,
) {
    if p_descriptor_writes.is_null() {
        return;
    }
    for i in 0..descriptor_write_count as usize {
        let w = unsafe { &*p_descriptor_writes.add(i) };
        if !w.p_buffer_info.is_null() && w.descriptor_count > 0 {
            for j in 0..w.descriptor_count {
                let bi = unsafe { &*w.p_buffer_info.add(j as usize) };
                unsafe {
                    let _ = gcl_vk_update_descriptor_set_buffer(
                        device,
                        w.dst_set,
                        w.dst_binding.wrapping_add(j),
                        bi.buffer,
                        bi.offset,
                        bi.range,
                    );
                }
            }
        }
        let mut pnext = w.p_next as *const VkWriteDescriptorSetAccelerationStructureKHR;
        while !pnext.is_null() {
            let ext = unsafe { &*pnext };
            if ext.s_type == VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET_ACCELERATION_STRUCTURE_KHR
                && ext.acceleration_structure_count > 0
                && !ext.p_acceleration_structures.is_null()
            {
                for j in 0..ext.acceleration_structure_count {
                    let accel = unsafe { *ext.p_acceleration_structures.add(j as usize) };
                    unsafe {
                        let _ = gcl_vk_update_descriptor_set_as_khr(
                            device,
                            w.dst_set,
                            w.dst_binding.wrapping_add(j),
                            accel,
                        );
                    }
                }
            }
            pnext = ext.p_next as *const VkWriteDescriptorSetAccelerationStructureKHR;
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBindDescriptorSets(
    command_buffer: *mut c_void,
    pipeline_bind_point: u32,
    layout: u64,
    first_set: u32,
    descriptor_set_count: u32,
    p_descriptor_sets: *const u64,
    _dynamic_offset_count: u32,
    _p_dynamic_offsets: *const u32,
) {
    unsafe {
        let _ = gcl_vk_cmd_bind_descriptor_sets(
            command_buffer,
            pipeline_bind_point,
            layout,
            first_set,
            descriptor_set_count,
            p_descriptor_sets,
        );
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdPushConstants(
    command_buffer: *mut c_void,
    layout: u64,
    stage_flags: u32,
    offset: u32,
    size: u32,
    p_values: *const c_void,
) {
    unsafe {
        let _ = gcl_vk_cmd_push_constants(
            command_buffer,
            layout,
            stage_flags,
            offset,
            size,
            p_values as *const u8,
        );
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateCommandPool(
    device: *const c_void,
    p_create_info: *const VkCommandPoolCreateInfo,
    _p_allocator: *const c_void,
    p_command_pool: *mut u64,
) -> VkResult {
    if p_create_info.is_null() {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    let info = unsafe { &*p_create_info };
    unsafe { gcl_vk_create_command_pool(device, info.queue_family_index, p_command_pool) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyCommandPool(
    device: *const c_void,
    command_pool: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_command_pool(device, command_pool) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkAllocateCommandBuffers(
    device: *const c_void,
    p_allocate_info: *const VkCommandBufferAllocateInfo,
    p_command_buffers: *mut *mut c_void,
) -> VkResult {
    if p_allocate_info.is_null() {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    let info = unsafe { &*p_allocate_info };
    unsafe {
        gcl_vk_allocate_command_buffers(
            device,
            info.command_pool,
            info.command_buffer_count,
            p_command_buffers,
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkFreeCommandBuffers(
    device: *const c_void,
    command_pool: u64,
    command_buffer_count: u32,
    p_command_buffers: *const *mut c_void,
) {
    unsafe { gcl_vk_free_command_buffers(device, command_pool, command_buffer_count, p_command_buffers) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkBeginCommandBuffer(
    command_buffer: *mut c_void,
    _p_begin_info: *const c_void,
) -> VkResult {
    unsafe { gcl_vk_begin_command_buffer(command_buffer) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkEndCommandBuffer(command_buffer: *mut c_void) -> VkResult {
    unsafe { gcl_vk_end_command_buffer(command_buffer) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBindPipeline(
    command_buffer: *mut c_void,
    pipeline_bind_point: u32,
    pipeline: u64,
) {
    unsafe {
        let _ = gcl_vk_cmd_bind_pipeline(command_buffer, pipeline_bind_point, pipeline);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdDispatch(
    command_buffer: *mut c_void,
    group_count_x: u32,
    group_count_y: u32,
    group_count_z: u32,
) {
    unsafe {
        let _ = gcl_vk_cmd_dispatch(command_buffer, group_count_x, group_count_y, group_count_z);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdCopyBuffer(
    command_buffer: *mut c_void,
    src_buffer: u64,
    dst_buffer: u64,
    region_count: u32,
    p_regions: *const VkBufferCopy,
) {
    unsafe {
        let _ = gcl_vk_cmd_copy_buffer(
            command_buffer,
            src_buffer,
            dst_buffer,
            region_count,
            p_regions,
        );
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateFence(
    device: *const c_void,
    p_create_info: *const VkFenceCreateInfo,
    _p_allocator: *const c_void,
    p_fence: *mut u64,
) -> VkResult {
    let flags = if p_create_info.is_null() {
        0
    } else {
        unsafe { (*p_create_info).flags }
    };
    unsafe { gcl_vk_create_fence(device, flags, p_fence) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyFence(
    device: *const c_void,
    fence: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_fence(device, fence) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetFenceStatus(device: *const c_void, fence: u64) -> VkResult {
    unsafe { gcl_vk_get_fence_status(device, fence) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkWaitForFences(
    device: *const c_void,
    fence_count: u32,
    p_fences: *const u64,
    wait_all: u32,
    _timeout: u64,
) -> VkResult {
    unsafe { gcl_vk_wait_for_fences(device, fence_count, p_fences, wait_all) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkResetFences(
    device: *const c_void,
    fence_count: u32,
    p_fences: *const u64,
) -> VkResult {
    unsafe { gcl_vk_reset_fences(device, fence_count, p_fences) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateSemaphore(
    device: *const c_void,
    _p_create_info: *const c_void,
    _p_allocator: *const c_void,
    p_semaphore: *mut u64,
) -> VkResult {
    unsafe { gcl_vk_create_semaphore(device, p_semaphore) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroySemaphore(
    device: *const c_void,
    semaphore: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_semaphore(device, semaphore) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkQueueSubmit(
    queue: *mut c_void,
    submit_count: u32,
    p_submits: *const VkSubmitInfo,
    fence: u64,
) -> VkResult {
    if submit_count == 0 {
        return unsafe {
            gcl_vk_queue_submit_batch(queue, 0, ptr::null(), 0, ptr::null(), fence)
        };
    }
    if p_submits.is_null() {
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    for i in 0..submit_count as usize {
        let sub = unsafe { &*p_submits.add(i) };
        let batch_fence = if i + 1 == submit_count as usize {
            fence
        } else {
            0
        };
        let rc = unsafe {
            gcl_vk_queue_submit_batch(
                queue,
                sub.command_buffer_count,
                sub.p_command_buffers,
                sub.signal_semaphore_count,
                sub.p_signal_semaphores,
                batch_fence,
            )
        };
        if rc != VK_SUCCESS {
            return rc;
        }
    }
    VK_SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkQueueWaitIdle(queue: *const c_void) -> VkResult {
    unsafe { gcl_vk_queue_wait_idle(queue) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDeviceWaitIdle(device: *const c_void) -> VkResult {
    unsafe { gcl_vk_device_wait_idle(device) }
}

// ============================================================================
// GCL6 diagnostics
// ============================================================================

#[unsafe(no_mangle)]
pub unsafe extern "system" fn gclVkInspectShaderModule(
    device: *const c_void,
    shader_module: u64,
    p_out_info: *mut GclSpirvInspection,
) -> VkResult {
    unsafe { gcl_vk_inspect_shader_module(device, shader_module, p_out_info) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn gclVkGetCudaBackingStats(p_out_stats: *mut GclVkCudaStats) {
    unsafe { gcl_vk_get_cuda_backing_stats(p_out_stats) }
}

// ============================================================================
// WSI (VK_KHR_surface, VK_KHR_win32_surface, VK_KHR_swapchain)
// ============================================================================

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateWin32SurfaceKHR(
    instance: *const c_void,
    p_create_info: *const VkWin32SurfaceCreateInfoKHR,
    _p_allocator: *const c_void,
    p_surface: *mut u64,
) -> VkResult {
    if p_create_info.is_null() || p_surface.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    run_probe_hook();
    let info = unsafe { &*p_create_info };
    let (w, h) = unsafe { win32::get_client_rect(info.hwnd) };
    unsafe {
        gcl_vk_create_win32_surface(
            instance,
            info.hinstance as usize,
            info.hwnd as usize,
            w,
            h,
            p_surface,
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroySurfaceKHR(
    instance: *const c_void,
    surface: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_surface(instance, surface) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceSurfaceSupportKHR(
    physical_device: *const c_void,
    queue_family_index: u32,
    surface: u64,
    p_supported: *mut u32,
) -> VkResult {
    unsafe {
        gcl_vk_get_physical_device_surface_support(
            physical_device,
            queue_family_index,
            surface,
            p_supported,
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceSurfaceCapabilitiesKHR(
    physical_device: *const c_void,
    surface: u64,
    p_surface_capabilities: *mut VkSurfaceCapabilitiesKHR,
) -> VkResult {
    unsafe {
        gcl_vk_get_physical_device_surface_capabilities(
            physical_device,
            surface,
            p_surface_capabilities,
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceSurfaceFormatsKHR(
    physical_device: *const c_void,
    surface: u64,
    p_surface_format_count: *mut u32,
    p_surface_formats: *mut VkSurfaceFormatKHR,
) -> VkResult {
    unsafe {
        gcl_vk_get_physical_device_surface_formats(
            physical_device,
            surface,
            p_surface_format_count,
            p_surface_formats,
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceSurfacePresentModesKHR(
    physical_device: *const c_void,
    surface: u64,
    p_present_mode_count: *mut u32,
    p_present_modes: *mut u32,
) -> VkResult {
    unsafe {
        gcl_vk_get_physical_device_surface_present_modes(
            physical_device,
            surface,
            p_present_mode_count,
            p_present_modes,
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateSwapchainKHR(
    device: *const c_void,
    p_create_info: *const VkSwapchainCreateInfoKHR,
    _p_allocator: *const c_void,
    p_swapchain: *mut u64,
) -> VkResult {
    if p_create_info.is_null() || p_swapchain.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    let info = unsafe { &*p_create_info };
    unsafe {
        gcl_vk_create_swapchain(
            device,
            info.surface,
            info.min_image_count,
            info.image_format,
            info.image_color_space,
            info.image_extent.width,
            info.image_extent.height,
            info.image_usage,
            info.present_mode,
            p_swapchain,
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroySwapchainKHR(
    device: *const c_void,
    swapchain: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_swapchain(device, swapchain) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetSwapchainImagesKHR(
    device: *const c_void,
    swapchain: u64,
    p_swapchain_image_count: *mut u32,
    p_swapchain_images: *mut u64,
) -> VkResult {
    unsafe {
        gcl_vk_get_swapchain_images(
            device,
            swapchain,
            p_swapchain_image_count,
            p_swapchain_images,
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkAcquireNextImageKHR(
    device: *const c_void,
    swapchain: u64,
    _timeout: u64,
    semaphore: u64,
    fence: u64,
    p_image_index: *mut u32,
) -> VkResult {
    unsafe { gcl_vk_acquire_next_image(device, swapchain, semaphore, fence, p_image_index) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkQueuePresentKHR(
    queue: *const c_void,
    p_present_info: *const VkPresentInfoKHR,
) -> VkResult {
    if p_present_info.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    let info = unsafe { &*p_present_info };
    let rc = unsafe {
        gcl_vk_queue_present(
            queue,
            info.wait_semaphore_count,
            info.p_wait_semaphores,
            info.swapchain_count,
            info.p_swapchains,
            info.p_image_indices,
            info.p_results,
        )
    };
    if info.swapchain_count > 0 && !info.p_swapchains.is_null() && !info.p_image_indices.is_null() {
        for i in 0..(info.swapchain_count as usize) {
            let sc_handle = unsafe { *info.p_swapchains.add(i) };
            let img_idx = unsafe { *info.p_image_indices.add(i) };
            let Some(target) = (unsafe { gcl_vk_get_present_target(queue, sc_handle, img_idx) })
            else {
                continue;
            };
            if target.hwnd == 0 || !GLOBAL_WSI.is_live_window(target.hwnd) {
                continue;
            }
            if target.width == 0 || target.height == 0 {
                continue;
            }
            let pixel_count = (target.width as usize).saturating_mul(target.height as usize);
            let req_bytes = pixel_count.saturating_mul(4);
            if req_bytes == 0 {
                continue;
            }
            let bgra_ptr = unsafe { win32::heap_alloc_zero(req_bytes) };
            if bgra_ptr.is_null() {
                continue;
            }
            let from_vram = GLOBAL_CUDA.read_memory_if_vram_dirty(
                target.device_ptr,
                target.mem_handle,
                target.mem_offset,
                bgra_ptr,
                req_bytes,
            );
            let have_pixels = if from_vram {
                if target.format != VK_FORMAT_B8G8R8A8_UNORM {
                    let buf = unsafe { core::slice::from_raw_parts_mut(bgra_ptr, req_bytes) };
                    let mut p = 0usize;
                    while p < pixel_count {
                        let base = p * 4;
                        let r = buf[base];
                        let b = buf[base + 2];
                        buf[base] = b;
                        buf[base + 2] = r;
                        p += 1;
                    }
                }
                true
            } else if !target.host_ptr.is_null() {
                let off = target.mem_offset as usize;
                if off < target.host_cap && (target.host_cap - off) >= req_bytes {
                    let src = unsafe {
                        core::slice::from_raw_parts(target.host_ptr.add(off), req_bytes)
                    };
                    let dst = unsafe { core::slice::from_raw_parts_mut(bgra_ptr, req_bytes) };
                    let _ = convert_pixels_to_bgra8_topdown(
                        src,
                        dst,
                        target.width,
                        target.height,
                        target.format,
                    );
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if have_pixels {
                let _ = GLOBAL_WSI.blit_bgra8_to_hwnd(
                    target.hwnd,
                    bgra_ptr,
                    target.width,
                    target.height,
                    from_vram,
                );
            }
            unsafe {
                win32::heap_free(bgra_ptr);
            }
        }
    }
    rc
}

// ============================================================================
// External Memory Win32 (VK_KHR_external_memory_win32)
// ============================================================================

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetMemoryWin32HandleKHR(
    device: *const c_void,
    p_get_win32_handle_info: *const VkMemoryGetWin32HandleInfoKHR,
    p_handle: *mut *mut c_void,
) -> VkResult {
    if p_get_win32_handle_info.is_null() || p_handle.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    let info = unsafe { &*p_get_win32_handle_info };
    let mut raw_handle: *mut c_void = ptr::null_mut();
    let rc = unsafe {
        gcl_vk_get_memory_win32_handle(device, info.memory, info.handle_type, &mut raw_handle)
    };
    if rc != VK_SUCCESS {
        return rc;
    }
    if info.handle_type == 0x2 {
        let hmap = unsafe { win32::create_opaque_win32_mapping() };
        if !hmap.is_null() {
            unsafe { *p_handle = hmap };
            return VK_SUCCESS;
        }
    }
    unsafe { *p_handle = raw_handle };
    VK_SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetMemoryWin32HandlePropertiesKHR(
    device: *const c_void,
    handle_type: u32,
    handle: *const c_void,
    p_memory_win32_handle_properties: *mut VkMemoryWin32HandlePropertiesKHR,
) -> VkResult {
    unsafe {
        gcl_vk_get_memory_win32_handle_properties(
            device,
            handle_type,
            handle,
            p_memory_win32_handle_properties,
        )
    }
}

// ============================================================================
// Ray-Tracing & Acceleration Structures (VK_KHR_acceleration_structure / RT)
// ============================================================================

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetAccelerationStructureBuildSizesKHR(
    device: *const c_void,
    build_type: u32,
    p_build_info: *const VkAccelerationStructureBuildGeometryInfoKHR,
    p_max_primitive_counts: *const u32,
    p_size_info: *mut VkAccelerationStructureBuildSizesInfoKHR,
) {
    if device.is_null() || p_build_info.is_null() || p_size_info.is_null() {
        return;
    }
    let info = unsafe { &*p_build_info };
    let mut total_prims = 0u32;
    if !p_max_primitive_counts.is_null() && info.geometry_count > 0 {
        for i in 0..info.geometry_count as usize {
            total_prims = total_prims.wrapping_add(unsafe { *p_max_primitive_counts.add(i) });
        }
    }
    unsafe {
        let _ = gcl_vk_get_as_build_sizes_khr(
            device,
            build_type,
            info.as_type,
            total_prims,
            p_size_info,
        );
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateAccelerationStructureKHR(
    device: *const c_void,
    p_create_info: *const VkAccelerationStructureCreateInfoKHR,
    _p_allocator: *const c_void,
    p_acceleration_structure: *mut u64,
) -> VkResult {
    if device.is_null() || p_create_info.is_null() || p_acceleration_structure.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    let info = unsafe { &*p_create_info };
    unsafe {
        gcl_vk_create_as_khr(
            device,
            info.as_type,
            info.buffer,
            info.offset,
            info.size,
            p_acceleration_structure,
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyAccelerationStructureKHR(
    device: *const c_void,
    acceleration_structure: u64,
    _p_allocator: *const c_void,
) {
    unsafe { gcl_vk_destroy_as_khr(device, acceleration_structure) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetAccelerationStructureDeviceAddressKHR(
    device: *const c_void,
    p_info: *const VkAccelerationStructureDeviceAddressInfoKHR,
) -> u64 {
    if device.is_null() || p_info.is_null() {
        return 0;
    }
    unsafe { gcl_vk_get_as_device_address_khr(device, (*p_info).acceleration_structure) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkBuildAccelerationStructuresKHR(
    device: *const c_void,
    _deferred_operation: u64,
    info_count: u32,
    p_infos: *const VkAccelerationStructureBuildGeometryInfoKHR,
    pp_build_range_infos: *const *const VkAccelerationStructureBuildRangeInfoKHR,
) -> VkResult {
    if device.is_null() || p_infos.is_null() || info_count == 0 {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    for i in 0..info_count as usize {
        let info = unsafe { &*p_infos.add(i) };
        let geom: *const VkAccelerationStructureGeometryKHR = if info.geometry_count > 0 {
            if !info.p_geometries.is_null() {
                info.p_geometries
            } else if !info.pp_geometries.is_null() {
                unsafe { *info.pp_geometries }
            } else {
                ptr::null()
            }
        } else {
            ptr::null()
        };
        if geom.is_null() || unsafe { (*geom).geometry_type } != 0 {
            continue;
        }
        let td = unsafe { &(*geom).geometry.triangles };
        let verts = unsafe { td.vertex_data.host_address as *const f32 };
        let indices = if td.index_type == 1 {
            unsafe { td.index_data.host_address as *const u32 }
        } else {
            ptr::null()
        };
        let prim_count = if !pp_build_range_infos.is_null() {
            let range_ptr = unsafe { *pp_build_range_infos.add(i) };
            if !range_ptr.is_null() {
                unsafe { (*range_ptr).primitive_count }
            } else {
                0
            }
        } else {
            0
        };
        let idx_count = if !indices.is_null() {
            prim_count.wrapping_mul(3)
        } else {
            0
        };
        let vtx_count = if td.max_vertex > 0 {
            td.max_vertex.wrapping_add(1)
        } else {
            prim_count.wrapping_mul(3)
        };
        let stride = td.vertex_stride as u32;
        let rc = unsafe {
            gcl_vk_build_as_host_khr(
                device,
                info.dst_acceleration_structure,
                verts,
                vtx_count,
                stride,
                indices,
                idx_count,
            )
        };
        if rc != VK_SUCCESS {
            return rc;
        }
    }
    VK_SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBuildAccelerationStructuresKHR(
    _command_buffer: *mut c_void,
    _info_count: u32,
    _p_infos: *const VkAccelerationStructureBuildGeometryInfoKHR,
    _pp_build_range_infos: *const *const VkAccelerationStructureBuildRangeInfoKHR,
) {
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdTraceRaysKHR(
    command_buffer: *mut c_void,
    _p_raygen_sbt: *const c_void,
    _p_miss_sbt: *const c_void,
    _p_hit_sbt: *const c_void,
    _p_callable_sbt: *const c_void,
    width: u32,
    height: u32,
    depth: u32,
) {
    unsafe {
        let _ = gcl_vk_cmd_trace_rays_khr(command_buffer, width, height, depth);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn gclVkTraceRayTestKHR(
    device: *const c_void,
    accel: u64,
    origin: *const f32,
    dir: *const f32,
    t_min: f32,
    t_max: f32,
    p_out_hit: *mut GclRayHit,
) -> VkResult {
    unsafe { gcl_vk_trace_ray_test_khr(device, accel, origin, dir, t_min, t_max, p_out_hit) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn gclVkGetRtStats(p_out_stats: *mut GclVkRtStats) {
    unsafe { gcl_vk_get_rt_stats(p_out_stats) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn gclVkRayQueryBatchKHR(
    device: *const c_void,
    accel: u64,
    p_rays: *const GclRayQueryInput,
    ray_count: u32,
    p_out_hits: *mut GclRayHit,
) -> VkResult {
    unsafe { gcl_vk_ray_query_batch_khr(device, accel, p_rays, ray_count, p_out_hits) }
}

// ============================================================================
// Internal procedure dispatch table & Khronos ICD v5 entry points
// ============================================================================

struct SyncProcTable([*const c_void; VK_PROC_COUNT]);
unsafe impl Sync for SyncProcTable {}

static PROC_TABLE: SyncProcTable = SyncProcTable([
    vkGetInstanceProcAddr as *const c_void,                      // 0
    vkEnumerateInstanceVersion as *const c_void,                 // 1
    vkEnumerateInstanceExtensionProperties as *const c_void,     // 2
    vkEnumerateInstanceLayerProperties as *const c_void,         // 3
    vkCreateInstance as *const c_void,                           // 4
    vkDestroyInstance as *const c_void,                          // 5
    vkEnumeratePhysicalDevices as *const c_void,                 // 6
    vkGetPhysicalDeviceProperties as *const c_void,              // 7
    vkGetPhysicalDeviceProperties2 as *const c_void,             // 8
    vkGetPhysicalDeviceFeatures as *const c_void,                // 9
    vkGetPhysicalDeviceFeatures2 as *const c_void,               // 10
    vkGetPhysicalDeviceMemoryProperties as *const c_void,        // 11
    vkGetPhysicalDeviceMemoryProperties2 as *const c_void,       // 12
    vkGetPhysicalDeviceQueueFamilyProperties as *const c_void,   // 13
    vkGetPhysicalDeviceQueueFamilyProperties2 as *const c_void,  // 14
    vkEnumerateDeviceExtensionProperties as *const c_void,       // 15
    vkCreateDevice as *const c_void,                             // 16
    vkGetDeviceProcAddr as *const c_void,                        // 17
    vkDestroyDevice as *const c_void,                            // 18
    vkGetDeviceQueue as *const c_void,                           // 19
    vkAllocateMemory as *const c_void,                           // 20
    vkFreeMemory as *const c_void,                               // 21
    vkMapMemory as *const c_void,                                // 22
    vkUnmapMemory as *const c_void,                              // 23
    vkCreateBuffer as *const c_void,                             // 24
    vkDestroyBuffer as *const c_void,                            // 25
    vkGetBufferMemoryRequirements as *const c_void,              // 26
    vkBindBufferMemory as *const c_void,                         // 27
    vkCreateImage as *const c_void,                              // 28
    vkDestroyImage as *const c_void,                             // 29
    vkGetImageMemoryRequirements as *const c_void,               // 30
    vkBindImageMemory as *const c_void,                          // 31
    vkCreateShaderModule as *const c_void,                       // 32
    vkDestroyShaderModule as *const c_void,                      // 33
    vkCreatePipelineLayout as *const c_void,                     // 34
    vkDestroyPipelineLayout as *const c_void,                    // 35
    vkCreateComputePipelines as *const c_void,                   // 36
    vkDestroyPipeline as *const c_void,                          // 37
    vkCreateCommandPool as *const c_void,                        // 38
    vkDestroyCommandPool as *const c_void,                       // 39
    vkAllocateCommandBuffers as *const c_void,                   // 40
    vkFreeCommandBuffers as *const c_void,                       // 41
    vkBeginCommandBuffer as *const c_void,                       // 42
    vkEndCommandBuffer as *const c_void,                         // 43
    vkCmdBindPipeline as *const c_void,                          // 44
    vkCmdDispatch as *const c_void,                              // 45
    vkCmdCopyBuffer as *const c_void,                            // 46
    vkCreateFence as *const c_void,                              // 47
    vkDestroyFence as *const c_void,                             // 48
    vkGetFenceStatus as *const c_void,                           // 49
    vkWaitForFences as *const c_void,                            // 50
    vkResetFences as *const c_void,                              // 51
    vkCreateSemaphore as *const c_void,                          // 52
    vkDestroySemaphore as *const c_void,                         // 53
    vkQueueSubmit as *const c_void,                              // 54
    vkQueueWaitIdle as *const c_void,                            // 55
    vkDeviceWaitIdle as *const c_void,                           // 56
    vkCreateWin32SurfaceKHR as *const c_void,                    // 57
    vkDestroySurfaceKHR as *const c_void,                        // 58
    vkGetPhysicalDeviceSurfaceSupportKHR as *const c_void,       // 59
    vkGetPhysicalDeviceSurfaceCapabilitiesKHR as *const c_void,  // 60
    vkGetPhysicalDeviceSurfaceFormatsKHR as *const c_void,       // 61
    vkGetPhysicalDeviceSurfacePresentModesKHR as *const c_void,  // 62
    vkCreateSwapchainKHR as *const c_void,                       // 63
    vkDestroySwapchainKHR as *const c_void,                      // 64
    vkGetSwapchainImagesKHR as *const c_void,                    // 65
    vkAcquireNextImageKHR as *const c_void,                      // 66
    vkQueuePresentKHR as *const c_void,                          // 67
    vkGetMemoryWin32HandleKHR as *const c_void,                  // 68
    vkGetMemoryWin32HandlePropertiesKHR as *const c_void,        // 69
    vkCreateDescriptorSetLayout as *const c_void,                // 70
    vkDestroyDescriptorSetLayout as *const c_void,               // 71
    vkCreateDescriptorPool as *const c_void,                     // 72
    vkDestroyDescriptorPool as *const c_void,                    // 73
    vkAllocateDescriptorSets as *const c_void,                   // 74
    vkUpdateDescriptorSets as *const c_void,                     // 75
    vkCmdBindDescriptorSets as *const c_void,                    // 76
    vkCmdPushConstants as *const c_void,                         // 77
    vkCreateImageView as *const c_void,                          // 78
    vkDestroyImageView as *const c_void,                         // 79
    vkCreateRenderPass as *const c_void,                         // 80
    vkDestroyRenderPass as *const c_void,                        // 81
    vkCreateFramebuffer as *const c_void,                        // 82
    vkDestroyFramebuffer as *const c_void,                       // 83
    vkCreateGraphicsPipelines as *const c_void,                  // 84
    vkCmdBeginRenderPass as *const c_void,                       // 85
    vkCmdBindVertexBuffers as *const c_void,                     // 86
    vkCmdDraw as *const c_void,                                  // 87
    vkCmdEndRenderPass as *const c_void,                         // 88
    vkGetAccelerationStructureBuildSizesKHR as *const c_void,    // 89
    vkCreateAccelerationStructureKHR as *const c_void,           // 90
    vkDestroyAccelerationStructureKHR as *const c_void,          // 91
    vkGetAccelerationStructureDeviceAddressKHR as *const c_void, // 92
    vkBuildAccelerationStructuresKHR as *const c_void,           // 93
    vkCmdBuildAccelerationStructuresKHR as *const c_void,        // 94
    vkCmdTraceRaysKHR as *const c_void,                          // 95
    gclVkTraceRayTestKHR as *const c_void,                       // 96
    gclVkGetRtStats as *const c_void,                            // 97
    gclVkRayQueryBatchKHR as *const c_void,                      // 98
]);

unsafe fn cstr_bytes<'a>(ptr: *const u8) -> Option<&'a [u8]> {
    if ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    while len < 256 {
        if unsafe { *ptr.add(len) } == 0 {
            break;
        }
        len += 1;
    }
    Some(unsafe { core::slice::from_raw_parts(ptr, len) })
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vk_icdNegotiateLoaderICDInterfaceVersion(
    p_supported_version: *mut u32,
) -> VkResult {
    unsafe { gcl_vk_negotiate_icd_version(p_supported_version) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vk_icdGetInstanceProcAddr(
    instance: *const c_void,
    p_name: *const u8,
) -> *const c_void {
    let Some(name) = (unsafe { cstr_bytes(p_name) }) else {
        return ptr::null();
    };
    resolve_from_table(lookup_instance_proc(!instance.is_null(), name), &PROC_TABLE.0)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vk_icdGetPhysicalDeviceProcAddr(
    _instance: *const c_void,
    p_name: *const u8,
) -> *const c_void {
    let Some(name) = (unsafe { cstr_bytes(p_name) }) else {
        return ptr::null();
    };
    resolve_from_table(lookup_physical_device_proc(name), &PROC_TABLE.0)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetInstanceProcAddr(
    instance: *const c_void,
    p_name: *const u8,
) -> *const c_void {
    unsafe { vk_icdGetInstanceProcAddr(instance, p_name) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeviceProcAddr(
    device: *const c_void,
    p_name: *const u8,
) -> *const c_void {
    if device.is_null() {
        return ptr::null();
    }
    let Some(name) = (unsafe { cstr_bytes(p_name) }) else {
        return ptr::null();
    };
    resolve_from_table(lookup_device_proc(name), &PROC_TABLE.0)
}
