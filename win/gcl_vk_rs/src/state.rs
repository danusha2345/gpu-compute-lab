//! Fixed-capacity `#![no_std]` Vulkan 1.3 ICD state machine.

use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::device_db::{
    AdapterProfile, QUEUE_FAMILY_COUNT, default_queue_families, default_virtual_adapters,
    make_driver_uuid,
};
use crate::raster::{RasterVertex, clear_rgba8_unorm, rasterize_draw_rgba8};
use crate::spirv::{GclSpirvInspection, SpirvInfo, validate_spirv_raw};
use crate::types::{
    HANDLE_KIND_COMMAND_BUFFER, HANDLE_KIND_DEVICE, HANDLE_KIND_INSTANCE,
    HANDLE_KIND_PHYSICAL_DEVICE, HANDLE_KIND_QUEUE, SUPPORTED_ICD_VERSION, VK_API_VERSION_1_3_290,
    VK_ATTACHMENT_LOAD_OP_CLEAR, VK_ERROR_DEVICE_LOST, VK_ERROR_INCOMPATIBLE_DRIVER,
    VK_ERROR_INITIALIZATION_FAILED, VK_ERROR_INVALID_SHADER_NV, VK_ERROR_MEMORY_MAP_FAILED,
    VK_ERROR_OUT_OF_DEVICE_MEMORY, VK_ERROR_OUT_OF_HOST_MEMORY, VK_ERROR_TOO_MANY_OBJECTS,
    VK_FENCE_CREATE_SIGNALED_BIT, VK_INCOMPLETE, VK_NOT_READY, VK_PIPELINE_BIND_POINT_COMPUTE,
    VK_PIPELINE_BIND_POINT_GRAPHICS, VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ID_PROPERTIES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PCI_BUS_INFO_PROPERTIES_EXT, VK_SUCCESS, VK_TRUE,
    VK_WHOLE_SIZE, VkBaseOutStructure, VkBufferCopy, VkDispatchHeader, VkExtent3D,
    VkExtensionProperties, VkMemoryRequirements, VkPhysicalDeviceFeatures,
    VkPhysicalDeviceFeatures2, VkPhysicalDeviceIDProperties, VkPhysicalDeviceMemoryProperties,
    VkPhysicalDeviceMemoryProperties2, VkPhysicalDevicePCIBusInfoPropertiesEXT,
    VkPhysicalDeviceProperties, VkPhysicalDeviceProperties2, VkQueueFamilyProperties,
    VkQueueFamilyProperties2, VkResult,
};

pub const MAX_ADAPTERS: usize = 16;
pub const MAX_INSTANCES: usize = 8;
pub const MAX_DEVICES: usize = 16;
pub const MAX_QUEUES_PER_DEVICE: usize = 6; // 1 + 2 + 2 + 1 across the 4 queue families
pub const MAX_MEMORIES: usize = 64;
pub const ARENA_SLOT_BYTES: usize = 4096;
pub const MAX_BUFFERS: usize = 128;
pub const MAX_IMAGES: usize = 64;
pub const MAX_SHADERS: usize = 64;
pub const MAX_PIPELINE_LAYOUTS: usize = 64;
pub const MAX_PIPELINES: usize = 64;
pub const MAX_CMD_POOLS: usize = 32;
pub const MAX_CMD_BUFFERS: usize = 64;
pub const MAX_CMDS_PER_BUF: usize = 32;
pub const MAX_FENCES: usize = 64;
pub const MAX_SEMAPHORES: usize = 64;
pub const MAX_DESC_SET_LAYOUTS: usize = 32;
pub const MAX_DESC_POOLS: usize = 32;
pub const MAX_DESC_SETS: usize = 64;
pub const MAX_BINDINGS_PER_SET: usize = 16;
pub const MAX_BOUND_DESC_SETS: usize = 4;
pub const MAX_PUSH_CONSTANTS_SIZE: usize = 128;
pub const MAX_IMAGE_VIEWS: usize = 64;
pub const MAX_RENDER_PASSES: usize = 32;
pub const MAX_FRAMEBUFFERS: usize = 32;
pub const MAX_BOUND_VERTEX_BUFFERS: usize = 4;

pub(crate) const ND_KIND_MEMORY: u64 = 1;
const ND_KIND_BUFFER: u64 = 2;
pub(crate) const ND_KIND_IMAGE: u64 = 3;
const ND_KIND_SHADER: u64 = 4;
const ND_KIND_PIPELINE_LAYOUT: u64 = 5;
const ND_KIND_PIPELINE: u64 = 6;
const ND_KIND_CMD_POOL: u64 = 7;
pub(crate) const ND_KIND_FENCE: u64 = 8;
pub(crate) const ND_KIND_SEMAPHORE: u64 = 9;
pub(crate) const ND_KIND_SURFACE: u64 = 10;
pub(crate) const ND_KIND_SWAPCHAIN: u64 = 11;
const ND_KIND_DESC_SET_LAYOUT: u64 = 12;
const ND_KIND_DESC_POOL: u64 = 13;
const ND_KIND_DESC_SET: u64 = 14;
const ND_KIND_IMAGE_VIEW: u64 = 15;
const ND_KIND_RENDER_PASS: u64 = 16;
const ND_KIND_FRAMEBUFFER: u64 = 17;

#[inline]
pub(crate) const fn encode_nd_handle(kind: u64, slot: usize, generation: u32) -> u64 {
    (kind << 48) | (((generation & 0xFFFF_FFFF) as u64) << 16) | ((slot as u64) + 1)
}

#[inline]
pub(crate) const fn decode_nd_handle(handle: u64, expected_kind: u64) -> Option<(usize, u32)> {
    if handle == 0 {
        return None;
    }
    let kind = handle >> 48;
    if kind != expected_kind {
        return None;
    }
    let slot_p1 = (handle & 0xFFFF) as usize;
    if slot_p1 == 0 {
        return None;
    }
    let generation = ((handle >> 16) & 0xFFFF_FFFF) as u32;
    Some((slot_p1 - 1, generation))
}

#[inline]
const fn queue_linear_index(family: u32, index: u32) -> Option<usize> {
    match (family, index) {
        (0, 0) => Some(0),
        (1, 0) => Some(1),
        (1, 1) => Some(2),
        (2, 0) => Some(3),
        (2, 1) => Some(4),
        (3, 0) => Some(5),
        _ => None,
    }
}

pub const INSTANCE_EXTENSIONS: &[(&[u8], u32)] = &[
    (b"VK_KHR_get_physical_device_properties2", 2),
    (b"VK_KHR_external_memory_capabilities", 1),
    (b"VK_KHR_external_semaphore_capabilities", 1),
    (b"VK_KHR_external_fence_capabilities", 1),
    (b"VK_KHR_surface", 25),
    (b"VK_KHR_win32_surface", 6),
];

pub const DEVICE_EXTENSIONS: &[(&[u8], u32)] = &[
    (b"VK_KHR_swapchain", 70),
    (b"VK_EXT_pci_bus_info", 2),
    (b"VK_KHR_external_memory", 1),
    (b"VK_KHR_external_memory_win32", 1),
    (b"VK_KHR_external_semaphore", 1),
    (b"VK_KHR_external_semaphore_win32", 1),
    (b"VK_KHR_timeline_semaphore", 2),
    (b"VK_KHR_synchronization2", 1),
    (b"VK_KHR_copy_commands2", 1),
    (b"VK_KHR_video_queue", 8),
];

#[derive(Copy, Clone)]
pub struct InstanceSlot {
    pub active: bool,
    pub generation: u32,
    pub header: VkDispatchHeader,
    pub phys_headers: [VkDispatchHeader; MAX_ADAPTERS],
}

impl InstanceSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            header: VkDispatchHeader::empty(),
            phys_headers: [VkDispatchHeader::empty(); MAX_ADAPTERS],
        }
    }
}

#[derive(Copy, Clone)]
pub struct DeviceSlot {
    pub active: bool,
    pub generation: u32,
    pub adapter_idx: usize,
    pub header: VkDispatchHeader,
    pub queue_headers: [VkDispatchHeader; MAX_QUEUES_PER_DEVICE],
    pub submit_count: u64,
    pub dispatch_count: u64,
    pub copy_count: u64,
    pub draw_count: u64,
    pub render_pass_count: u64,
}

impl DeviceSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            adapter_idx: 0,
            header: VkDispatchHeader::empty(),
            queue_headers: [VkDispatchHeader::empty(); MAX_QUEUES_PER_DEVICE],
            submit_count: 0,
            dispatch_count: 0,
            copy_count: 0,
            draw_count: 0,
            render_pass_count: 0,
        }
    }
}

#[derive(Copy, Clone)]
pub struct MemorySlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
    pub size: u64,
    pub memory_type_index: u32,
    pub mapped: bool,
    pub mapped_offset: u64,
    pub mapped_size: u64,
    pub external_ptr: *mut u8,
    pub external_cap: usize,
}

impl MemorySlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
            size: 0,
            memory_type_index: 0,
            mapped: false,
            mapped_offset: 0,
            mapped_size: 0,
            external_ptr: core::ptr::null_mut(),
            external_cap: 0,
        }
    }
}

#[derive(Copy, Clone)]
pub struct BufferSlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
    pub size: u64,
    pub usage: u32,
    pub mem_handle: u64,
    pub mem_offset: u64,
}

impl BufferSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
            size: 0,
            usage: 0,
            mem_handle: 0,
            mem_offset: 0,
        }
    }
}

#[derive(Copy, Clone)]
pub struct ImageSlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
    pub image_type: u32,
    pub format: u32,
    pub extent: VkExtent3D,
    pub mip_levels: u32,
    pub array_layers: u32,
    pub usage: u32,
    pub mem_handle: u64,
    pub mem_offset: u64,
}

impl ImageSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
            image_type: 0,
            format: 0,
            extent: VkExtent3D {
                width: 0,
                height: 0,
                depth: 0,
            },
            mip_levels: 0,
            array_layers: 0,
            usage: 0,
            mem_handle: 0,
            mem_offset: 0,
        }
    }
}

#[derive(Copy, Clone)]
pub struct ShaderSlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
    pub info: SpirvInfo,
}

impl ShaderSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
            info: SpirvInfo::empty(),
        }
    }
}

#[derive(Copy, Clone)]
pub struct PipelineLayoutSlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
}

impl PipelineLayoutSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
        }
    }
}

#[derive(Copy, Clone)]
pub struct ImageViewSlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
    pub image_handle: u64,
    pub view_type: u32,
    pub format: u32,
}

impl ImageViewSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
            image_handle: 0,
            view_type: 0,
            format: 0,
        }
    }
}

#[derive(Copy, Clone)]
pub struct RenderPassSlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
    pub attachment_count: u32,
    pub color_format: u32,
    pub load_op: u32,
    pub store_op: u32,
}

impl RenderPassSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
            attachment_count: 0,
            color_format: 0,
            load_op: 0,
            store_op: 0,
        }
    }
}

#[derive(Copy, Clone)]
pub struct FramebufferSlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
    pub render_pass: u64,
    pub color_image_view: u64,
    pub width: u32,
    pub height: u32,
    pub layers: u32,
}

impl FramebufferSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
            render_pass: 0,
            color_image_view: 0,
            width: 0,
            height: 0,
            layers: 0,
        }
    }
}

#[derive(Copy, Clone)]
pub struct PipelineSlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
    pub shader_handle: u64,
    pub frag_shader_handle: u64,
    pub layout_handle: u64,
    pub render_pass_handle: u64,
    pub bind_point: u32,
}

impl PipelineSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
            shader_handle: 0,
            frag_shader_handle: 0,
            layout_handle: 0,
            render_pass_handle: 0,
            bind_point: VK_PIPELINE_BIND_POINT_COMPUTE,
        }
    }
}

#[derive(Copy, Clone)]
pub struct CommandPoolSlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
    pub queue_family_index: u32,
}

impl CommandPoolSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
            queue_family_index: 0,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CmdBufState {
    Initial,
    Recording,
    Executable,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RecordedCmd {
    None,
    BindPipeline {
        bind_point: u32,
        pipeline: u64,
    },
    BindDescriptorSets {
        bind_point: u32,
        layout: u64,
        first_set: u32,
        set_count: u32,
        sets: [u64; MAX_BOUND_DESC_SETS],
    },
    PushConstants {
        layout: u64,
        stage_flags: u32,
        offset: u32,
        size: u32,
    },
    Dispatch {
        group_x: u32,
        group_y: u32,
        group_z: u32,
    },
    CopyBuffer {
        src_buffer: u64,
        dst_buffer: u64,
        src_offset: u64,
        dst_offset: u64,
        size: u64,
    },
    BeginRenderPass {
        render_pass: u64,
        framebuffer: u64,
        clear_color_bits: [u32; 4],
        has_clear_color: bool,
    },
    BindVertexBuffers {
        first_binding: u32,
        binding_count: u32,
        buffers: [u64; MAX_BOUND_VERTEX_BUFFERS],
        offsets: [u64; MAX_BOUND_VERTEX_BUFFERS],
    },
    Draw {
        vertex_count: u32,
        instance_count: u32,
        first_vertex: u32,
        first_instance: u32,
    },
    EndRenderPass,
}

#[derive(Copy, Clone)]
pub struct CommandBufferSlot {
    pub active: bool,
    pub generation: u32,
    pub header: VkDispatchHeader,
    pub device_slot: usize,
    pub pool_handle: u64,
    pub state: CmdBufState,
    pub bound_compute_pipeline: u64,
    pub bound_graphics_pipeline: u64,
    pub bound_descriptor_sets: [u64; MAX_BOUND_DESC_SETS],
    pub bound_vertex_buffers: [u64; MAX_BOUND_VERTEX_BUFFERS],
    pub bound_vertex_offsets: [u64; MAX_BOUND_VERTEX_BUFFERS],
    pub in_render_pass: bool,
    pub active_render_pass: u64,
    pub active_framebuffer: u64,
    pub push_constants: [u8; MAX_PUSH_CONSTANTS_SIZE],
    pub push_constants_size: u32,
    pub cmds: [RecordedCmd; MAX_CMDS_PER_BUF],
    pub cmd_count: usize,
}

impl CommandBufferSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            header: VkDispatchHeader::empty(),
            device_slot: 0,
            pool_handle: 0,
            state: CmdBufState::Initial,
            bound_compute_pipeline: 0,
            bound_graphics_pipeline: 0,
            bound_descriptor_sets: [0u64; MAX_BOUND_DESC_SETS],
            bound_vertex_buffers: [0u64; MAX_BOUND_VERTEX_BUFFERS],
            bound_vertex_offsets: [0u64; MAX_BOUND_VERTEX_BUFFERS],
            in_render_pass: false,
            active_render_pass: 0,
            active_framebuffer: 0,
            push_constants: [0u8; MAX_PUSH_CONSTANTS_SIZE],
            push_constants_size: 0,
            cmds: [RecordedCmd::None; MAX_CMDS_PER_BUF],
            cmd_count: 0,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DescriptorBindingDesc {
    pub binding: u32,
    pub descriptor_type: u32,
    pub descriptor_count: u32,
    pub stage_flags: u32,
}

#[derive(Copy, Clone)]
pub struct DescriptorSetLayoutSlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
    pub bindings: [DescriptorBindingDesc; MAX_BINDINGS_PER_SET],
    pub binding_count: usize,
}

impl DescriptorSetLayoutSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
            bindings: [DescriptorBindingDesc {
                binding: 0,
                descriptor_type: 0,
                descriptor_count: 0,
                stage_flags: 0,
            }; MAX_BINDINGS_PER_SET],
            binding_count: 0,
        }
    }
}

#[derive(Copy, Clone)]
pub struct DescriptorPoolSlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
    pub max_sets: u32,
    pub allocated_sets: u32,
}

impl DescriptorPoolSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
            max_sets: 0,
            allocated_sets: 0,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DescriptorBufferBinding {
    pub valid: u32,
    pub binding: u32,
    pub buffer: u64,
    pub offset: u64,
    pub range: u64,
}

#[derive(Copy, Clone)]
pub struct DescriptorSetSlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
    pub pool_handle: u64,
    pub layout_handle: u64,
    pub buffers: [DescriptorBufferBinding; MAX_BINDINGS_PER_SET],
    pub buffer_count: usize,
}

impl DescriptorSetSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
            pool_handle: 0,
            layout_handle: 0,
            buffers: [DescriptorBufferBinding {
                valid: 0,
                binding: 0,
                buffer: 0,
                offset: 0,
                range: 0,
            }; MAX_BINDINGS_PER_SET],
            buffer_count: 0,
        }
    }
}

#[derive(Copy, Clone)]
pub struct FenceSlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
    pub signaled: bool,
}

impl FenceSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
            signaled: false,
        }
    }
}

#[derive(Copy, Clone)]
pub struct SemaphoreSlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
    pub signaled: bool,
}

impl SemaphoreSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
            signaled: false,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceStats {
    pub submit_count: u64,
    pub dispatch_count: u64,
    pub copy_count: u64,
    pub draw_count: u64,
    pub render_pass_count: u64,
}

pub struct VkState {
    pub adapters: [AdapterProfile; MAX_ADAPTERS],
    pub adapter_count: usize,
    pub adapters_initialized: bool,
    pub instances: [InstanceSlot; MAX_INSTANCES],
    pub devices: [DeviceSlot; MAX_DEVICES],
    pub memories: [MemorySlot; MAX_MEMORIES],
    pub arena: [[u8; ARENA_SLOT_BYTES]; MAX_MEMORIES],
    pub buffers: [BufferSlot; MAX_BUFFERS],
    pub images: [ImageSlot; MAX_IMAGES],
    pub image_views: [ImageViewSlot; MAX_IMAGE_VIEWS],
    pub render_passes: [RenderPassSlot; MAX_RENDER_PASSES],
    pub framebuffers: [FramebufferSlot; MAX_FRAMEBUFFERS],
    pub shaders: [ShaderSlot; MAX_SHADERS],
    pub pipeline_layouts: [PipelineLayoutSlot; MAX_PIPELINE_LAYOUTS],
    pub pipelines: [PipelineSlot; MAX_PIPELINES],
    pub cmd_pools: [CommandPoolSlot; MAX_CMD_POOLS],
    pub cmd_buffers: [CommandBufferSlot; MAX_CMD_BUFFERS],
    pub fences: [FenceSlot; MAX_FENCES],
    pub semaphores: [SemaphoreSlot; MAX_SEMAPHORES],
    pub desc_set_layouts: [DescriptorSetLayoutSlot; MAX_DESC_SET_LAYOUTS],
    pub desc_pools: [DescriptorPoolSlot; MAX_DESC_POOLS],
    pub desc_sets: [DescriptorSetSlot; MAX_DESC_SETS],
    pub wsi: crate::wsi::WsiState,
}

impl VkState {
    pub const fn new() -> Self {
        Self {
            adapters: [AdapterProfile::empty(); MAX_ADAPTERS],
            adapter_count: 0,
            adapters_initialized: false,
            instances: [InstanceSlot::empty(); MAX_INSTANCES],
            devices: [DeviceSlot::empty(); MAX_DEVICES],
            memories: [MemorySlot::empty(); MAX_MEMORIES],
            arena: [[0u8; ARENA_SLOT_BYTES]; MAX_MEMORIES],
            buffers: [BufferSlot::empty(); MAX_BUFFERS],
            images: [ImageSlot::empty(); MAX_IMAGES],
            image_views: [ImageViewSlot::empty(); MAX_IMAGE_VIEWS],
            render_passes: [RenderPassSlot::empty(); MAX_RENDER_PASSES],
            framebuffers: [FramebufferSlot::empty(); MAX_FRAMEBUFFERS],
            shaders: [ShaderSlot::empty(); MAX_SHADERS],
            pipeline_layouts: [PipelineLayoutSlot::empty(); MAX_PIPELINE_LAYOUTS],
            pipelines: [PipelineSlot::empty(); MAX_PIPELINES],
            cmd_pools: [CommandPoolSlot::empty(); MAX_CMD_POOLS],
            cmd_buffers: [CommandBufferSlot::empty(); MAX_CMD_BUFFERS],
            fences: [FenceSlot::empty(); MAX_FENCES],
            semaphores: [SemaphoreSlot::empty(); MAX_SEMAPHORES],
            desc_set_layouts: [DescriptorSetLayoutSlot::empty(); MAX_DESC_SET_LAYOUTS],
            desc_pools: [DescriptorPoolSlot::empty(); MAX_DESC_POOLS],
            desc_sets: [DescriptorSetSlot::empty(); MAX_DESC_SETS],
            wsi: crate::wsi::WsiState::new(),
        }
    }

    pub fn clear_adapters(&mut self) {
        self.adapter_count = 0;
        self.adapters_initialized = true;
    }

    pub fn register_adapter(&mut self, profile: AdapterProfile) -> VkResult {
        if !self.adapters_initialized {
            self.adapters_initialized = true;
            self.adapter_count = 0;
        }
        if self.adapter_count >= MAX_ADAPTERS {
            return VK_ERROR_TOO_MANY_OBJECTS;
        }
        self.adapters[self.adapter_count] = profile;
        self.adapter_count += 1;
        VK_SUCCESS
    }

    pub fn ensure_adapters(&mut self) {
        if !self.adapters_initialized || self.adapter_count == 0 {
            let defaults = default_virtual_adapters();
            self.adapter_count = defaults.len();
            for (i, a) in defaults.iter().enumerate() {
                self.adapters[i] = *a;
            }
            self.adapters_initialized = true;
        }
    }

    pub fn negotiate_icd_version(supported_version: *mut u32) -> VkResult {
        if supported_version.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let requested = unsafe { *supported_version };
        if requested == 0 {
            return VK_ERROR_INCOMPATIBLE_DRIVER;
        }
        if requested > SUPPORTED_ICD_VERSION {
            unsafe {
                *supported_version = SUPPORTED_ICD_VERSION;
            }
        }
        VK_SUCCESS
    }

    pub fn enumerate_instance_version(api_version: *mut u32) -> VkResult {
        if api_version.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        unsafe {
            *api_version = VK_API_VERSION_1_3_290;
        }
        VK_SUCCESS
    }

    pub fn enumerate_extensions(
        list: &[(&[u8], u32)],
        count_ptr: *mut u32,
        props_ptr: *mut VkExtensionProperties,
    ) -> VkResult {
        if count_ptr.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let total = list.len() as u32;
        if props_ptr.is_null() {
            unsafe {
                *count_ptr = total;
            }
            return VK_SUCCESS;
        }
        let capacity = unsafe { *count_ptr } as usize;
        let to_write = capacity.min(list.len());
        for i in 0..to_write {
            let mut ep = VkExtensionProperties::default();
            let (name, ver) = list[i];
            let n = name.len().min(ep.extension_name.len() - 1);
            ep.extension_name[..n].copy_from_slice(&name[..n]);
            ep.extension_name[n] = 0;
            ep.spec_version = ver;
            unsafe {
                *props_ptr.add(i) = ep;
            }
        }
        unsafe {
            *count_ptr = to_write as u32;
        }
        if capacity < list.len() {
            VK_INCOMPLETE
        } else {
            VK_SUCCESS
        }
    }

    pub fn create_instance(&mut self, out_instance: *mut *mut c_void) -> VkResult {
        if out_instance.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        self.ensure_adapters();
        for slot in 0..MAX_INSTANCES {
            if !self.instances[slot].active {
                let generation = self.instances[slot].generation.wrapping_add(1).max(1);
                self.instances[slot].active = true;
                self.instances[slot].generation = generation;
                self.instances[slot].header =
                    VkDispatchHeader::new(HANDLE_KIND_INSTANCE, slot as u32, generation, 0);
                for a in 0..MAX_ADAPTERS {
                    self.instances[slot].phys_headers[a] = VkDispatchHeader::new(
                        HANDLE_KIND_PHYSICAL_DEVICE,
                        a as u32,
                        generation,
                        slot as u32,
                    );
                }
                let ptr = (&mut self.instances[slot].header as *mut VkDispatchHeader) as *mut c_void;
                unsafe {
                    *out_instance = ptr;
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub(crate) fn validate_instance(&self, instance: *const c_void) -> Option<usize> {
        if instance.is_null() {
            return None;
        }
        let hdr = unsafe { &*(instance as *const VkDispatchHeader) };
        if hdr.kind != HANDLE_KIND_INSTANCE {
            return None;
        }
        let slot = hdr.slot as usize;
        if slot >= MAX_INSTANCES {
            return None;
        }
        let inst = &self.instances[slot];
        if !inst.active || inst.generation != hdr.generation {
            return None;
        }
        Some(slot)
    }

    pub(crate) fn validate_physical_device(&self, phys: *const c_void) -> Option<(usize, usize)> {
        if phys.is_null() {
            return None;
        }
        let hdr = unsafe { &*(phys as *const VkDispatchHeader) };
        if hdr.kind != HANDLE_KIND_PHYSICAL_DEVICE {
            return None;
        }
        let inst_slot = hdr.owner_slot as usize;
        let adapter_idx = hdr.slot as usize;
        if inst_slot >= MAX_INSTANCES || adapter_idx >= self.adapter_count {
            return None;
        }
        let inst = &self.instances[inst_slot];
        if !inst.active || inst.generation != hdr.generation {
            return None;
        }
        Some((inst_slot, adapter_idx))
    }

    pub(crate) fn validate_device(&self, dev: *const c_void) -> Option<usize> {
        if dev.is_null() {
            return None;
        }
        let hdr = unsafe { &*(dev as *const VkDispatchHeader) };
        if hdr.kind != HANDLE_KIND_DEVICE {
            return None;
        }
        let slot = hdr.slot as usize;
        if slot >= MAX_DEVICES {
            return None;
        }
        let d = &self.devices[slot];
        if !d.active || d.generation != hdr.generation {
            return None;
        }
        Some(slot)
    }

    pub(crate) fn validate_queue(&self, queue: *const c_void) -> Option<(usize, usize)> {
        if queue.is_null() {
            return None;
        }
        let hdr = unsafe { &*(queue as *const VkDispatchHeader) };
        if hdr.kind != HANDLE_KIND_QUEUE {
            return None;
        }
        let dev_slot = hdr.owner_slot as usize;
        let q_idx = hdr.slot as usize;
        if dev_slot >= MAX_DEVICES || q_idx >= MAX_QUEUES_PER_DEVICE {
            return None;
        }
        let d = &self.devices[dev_slot];
        if !d.active || d.generation != hdr.generation {
            return None;
        }
        Some((dev_slot, q_idx))
    }

    fn validate_cmd_buffer(&self, cmd: *const c_void) -> Option<usize> {
        if cmd.is_null() {
            return None;
        }
        let hdr = unsafe { &*(cmd as *const VkDispatchHeader) };
        if hdr.kind != HANDLE_KIND_COMMAND_BUFFER {
            return None;
        }
        let slot = hdr.slot as usize;
        if slot >= MAX_CMD_BUFFERS {
            return None;
        }
        let cb = &self.cmd_buffers[slot];
        if !cb.active || cb.generation != hdr.generation {
            return None;
        }
        Some(slot)
    }

    pub fn destroy_instance(&mut self, instance: *mut c_void) {
        if let Some(slot) = self.validate_instance(instance) {
            self.instances[slot].active = false;
        }
    }

    pub fn enumerate_physical_devices(
        &mut self,
        instance: *mut c_void,
        count_ptr: *mut u32,
        out_devs: *mut *mut c_void,
    ) -> VkResult {
        let Some(inst_slot) = self.validate_instance(instance) else {
            return VK_ERROR_INITIALIZATION_FAILED;
        };
        if count_ptr.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let total = self.adapter_count as u32;
        if out_devs.is_null() {
            unsafe {
                *count_ptr = total;
            }
            return VK_SUCCESS;
        }
        let cap = unsafe { *count_ptr } as usize;
        let to_write = cap.min(self.adapter_count);
        for i in 0..to_write {
            let ptr =
                (&mut self.instances[inst_slot].phys_headers[i] as *mut VkDispatchHeader) as *mut c_void;
            unsafe {
                *out_devs.add(i) = ptr;
            }
        }
        unsafe {
            *count_ptr = to_write as u32;
        }
        if cap < self.adapter_count {
            VK_INCOMPLETE
        } else {
            VK_SUCCESS
        }
    }

    pub fn get_physical_device_properties(
        &self,
        phys: *const c_void,
        props: *mut VkPhysicalDeviceProperties,
    ) -> VkResult {
        let Some((_, adapter_idx)) = self.validate_physical_device(phys) else {
            return VK_ERROR_INITIALIZATION_FAILED;
        };
        if props.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let out = unsafe { &mut *props };
        self.adapters[adapter_idx].fill_properties(out);
        VK_SUCCESS
    }

    pub fn get_physical_device_properties2(
        &self,
        phys: *const c_void,
        props2: *mut VkPhysicalDeviceProperties2,
    ) -> VkResult {
        let Some((_, adapter_idx)) = self.validate_physical_device(phys) else {
            return VK_ERROR_INITIALIZATION_FAILED;
        };
        if props2.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let adapter = &self.adapters[adapter_idx];
        let out2 = unsafe { &mut *props2 };
        adapter.fill_properties(&mut out2.properties);

        let mut next = out2.p_next as *mut VkBaseOutStructure;
        let mut hops = 0usize;
        while !next.is_null() && hops < 32 {
            hops += 1;
            let st = unsafe { (*next).s_type };
            if st == VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ID_PROPERTIES {
                let id_props = unsafe { &mut *(next as *mut VkPhysicalDeviceIDProperties) };
                id_props.device_uuid = adapter.device_uuid();
                id_props.driver_uuid = make_driver_uuid();
                id_props.device_luid = adapter.luid();
                id_props.device_node_mask = 1u32;
                id_props.device_luid_valid = VK_TRUE;
            } else if st == VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PCI_BUS_INFO_PROPERTIES_EXT {
                let pci_props =
                    unsafe { &mut *(next as *mut VkPhysicalDevicePCIBusInfoPropertiesEXT) };
                pci_props.pci_domain = adapter.pci_domain;
                pci_props.pci_bus = adapter.pci_bus;
                pci_props.pci_device = adapter.pci_device;
                pci_props.pci_function = adapter.pci_function;
            }
            next = unsafe { (*next).p_next };
        }
        VK_SUCCESS
    }

    pub fn get_physical_device_features(
        &self,
        phys: *const c_void,
        features: *mut VkPhysicalDeviceFeatures,
    ) -> VkResult {
        if features.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let out = unsafe { &mut *features };
        if let Some((_, adapter_idx)) = self.validate_physical_device(phys) {
            self.adapters[adapter_idx].fill_features(out);
            VK_SUCCESS
        } else {
            // Preserve compatibility if called with an unvalidated handle: zero-fill then return error.
            *out = VkPhysicalDeviceFeatures::default();
            VK_ERROR_INITIALIZATION_FAILED
        }
    }

    pub fn get_physical_device_features2(
        &self,
        phys: *const c_void,
        features2: *mut VkPhysicalDeviceFeatures2,
    ) -> VkResult {
        if features2.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let out = unsafe { &mut *features2 };
        self.get_physical_device_features(phys, &mut out.features)
    }

    pub fn get_physical_device_memory_properties(
        &self,
        phys: *const c_void,
        mem_props: *mut VkPhysicalDeviceMemoryProperties,
    ) -> VkResult {
        let Some((_, adapter_idx)) = self.validate_physical_device(phys) else {
            return VK_ERROR_INITIALIZATION_FAILED;
        };
        if mem_props.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let out = unsafe { &mut *mem_props };
        self.adapters[adapter_idx].fill_memory_properties(out);
        VK_SUCCESS
    }

    pub fn get_physical_device_memory_properties2(
        &self,
        phys: *const c_void,
        mem_props2: *mut VkPhysicalDeviceMemoryProperties2,
    ) -> VkResult {
        if mem_props2.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let out = unsafe { &mut *mem_props2 };
        self.get_physical_device_memory_properties(phys, &mut out.memory_properties)
    }

    pub fn get_physical_device_queue_family_properties(
        &self,
        phys: *const c_void,
        count_ptr: *mut u32,
        props_ptr: *mut VkQueueFamilyProperties,
    ) -> VkResult {
        if self.validate_physical_device(phys).is_none() || count_ptr.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let families = default_queue_families();
        if props_ptr.is_null() {
            unsafe {
                *count_ptr = QUEUE_FAMILY_COUNT as u32;
            }
            return VK_SUCCESS;
        }
        let cap = unsafe { *count_ptr } as usize;
        let to_write = cap.min(QUEUE_FAMILY_COUNT);
        for i in 0..to_write {
            unsafe {
                *props_ptr.add(i) = families[i];
            }
        }
        unsafe {
            *count_ptr = to_write as u32;
        }
        VK_SUCCESS
    }

    pub fn get_physical_device_queue_family_properties2(
        &self,
        phys: *const c_void,
        count_ptr: *mut u32,
        props2_ptr: *mut VkQueueFamilyProperties2,
    ) -> VkResult {
        if self.validate_physical_device(phys).is_none() || count_ptr.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let families = default_queue_families();
        if props2_ptr.is_null() {
            unsafe {
                *count_ptr = QUEUE_FAMILY_COUNT as u32;
            }
            return VK_SUCCESS;
        }
        let cap = unsafe { *count_ptr } as usize;
        let to_write = cap.min(QUEUE_FAMILY_COUNT);
        for i in 0..to_write {
            unsafe {
                (*props2_ptr.add(i)).queue_family_properties = families[i];
            }
        }
        unsafe {
            *count_ptr = to_write as u32;
        }
        VK_SUCCESS
    }

    pub fn create_device(
        &mut self,
        phys: *const c_void,
        out_device: *mut *mut c_void,
    ) -> VkResult {
        let Some((_, adapter_idx)) = self.validate_physical_device(phys) else {
            return VK_ERROR_INITIALIZATION_FAILED;
        };
        if out_device.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        for slot in 0..MAX_DEVICES {
            if !self.devices[slot].active {
                let generation = self.devices[slot].generation.wrapping_add(1).max(1);
                let d = &mut self.devices[slot];
                d.active = true;
                d.generation = generation;
                d.adapter_idx = adapter_idx;
                d.submit_count = 0;
                d.dispatch_count = 0;
                d.copy_count = 0;
                d.header = VkDispatchHeader::new(HANDLE_KIND_DEVICE, slot as u32, generation, 0);
                for q in 0..MAX_QUEUES_PER_DEVICE {
                    d.queue_headers[q] =
                        VkDispatchHeader::new(HANDLE_KIND_QUEUE, q as u32, generation, slot as u32);
                }
                let ptr = (&mut d.header as *mut VkDispatchHeader) as *mut c_void;
                unsafe {
                    *out_device = ptr;
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn destroy_device(&mut self, device: *mut c_void) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        self.devices[dev_slot].active = false;
        for m in &mut self.memories {
            if m.active && m.device_slot == dev_slot {
                m.active = false;
            }
        }
        for b in &mut self.buffers {
            if b.active && b.device_slot == dev_slot {
                b.active = false;
            }
        }
        for im in &mut self.images {
            if im.active && im.device_slot == dev_slot {
                im.active = false;
            }
        }
        for s in &mut self.shaders {
            if s.active && s.device_slot == dev_slot {
                s.active = false;
            }
        }
        for pl in &mut self.pipeline_layouts {
            if pl.active && pl.device_slot == dev_slot {
                pl.active = false;
            }
        }
        for p in &mut self.pipelines {
            if p.active && p.device_slot == dev_slot {
                p.active = false;
            }
        }
        for cp in &mut self.cmd_pools {
            if cp.active && cp.device_slot == dev_slot {
                cp.active = false;
            }
        }
        for cb in &mut self.cmd_buffers {
            if cb.active && cb.device_slot == dev_slot {
                cb.active = false;
            }
        }
        for f in &mut self.fences {
            if f.active && f.device_slot == dev_slot {
                f.active = false;
            }
        }
        for s in &mut self.semaphores {
            if s.active && s.device_slot == dev_slot {
                s.active = false;
            }
        }
    }

    pub fn get_device_queue(
        &mut self,
        device: *mut c_void,
        queue_family_index: u32,
        queue_index: u32,
        out_queue: *mut *mut c_void,
    ) -> VkResult {
        if out_queue.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let Some(dev_slot) = self.validate_device(device) else {
            unsafe {
                *out_queue = core::ptr::null_mut();
            }
            return VK_ERROR_INITIALIZATION_FAILED;
        };
        let Some(q_idx) = queue_linear_index(queue_family_index, queue_index) else {
            unsafe {
                *out_queue = core::ptr::null_mut();
            }
            return VK_ERROR_INITIALIZATION_FAILED;
        };
        let ptr = (&mut self.devices[dev_slot].queue_headers[q_idx] as *mut VkDispatchHeader)
            as *mut c_void;
        unsafe {
            *out_queue = ptr;
        }
        VK_SUCCESS
    }

    pub fn allocate_memory(
        &mut self,
        device: *const c_void,
        allocation_size: u64,
        memory_type_index: u32,
        external_backing: *mut u8,
        external_cap: usize,
        out_mem: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_mem.is_null() || allocation_size == 0 || memory_type_index >= 4 {
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
        }
        for slot in 0..MAX_MEMORIES {
            if !self.memories[slot].active {
                let generation = self.memories[slot].generation.wrapping_add(1).max(1);
                let m = &mut self.memories[slot];
                m.active = true;
                m.generation = generation;
                m.device_slot = dev_slot;
                m.size = allocation_size;
                m.memory_type_index = memory_type_index;
                m.mapped = false;
                m.mapped_offset = 0;
                m.mapped_size = 0;
                m.external_ptr = external_backing;
                m.external_cap = external_cap;
                if external_backing.is_null() {
                    let clear_len = (allocation_size as usize).min(ARENA_SLOT_BYTES);
                    for b in &mut self.arena[slot][..clear_len] {
                        *b = 0;
                    }
                }
                unsafe {
                    *out_mem = encode_nd_handle(ND_KIND_MEMORY, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn free_memory(&mut self, device: *const c_void, memory: u64) -> *mut u8 {
        let Some(dev_slot) = self.validate_device(device) else {
            return core::ptr::null_mut();
        };
        let Some((slot, generation)) = decode_nd_handle(memory, ND_KIND_MEMORY) else {
            return core::ptr::null_mut();
        };
        if slot >= MAX_MEMORIES {
            return core::ptr::null_mut();
        }
        let m = &mut self.memories[slot];
        if !m.active || m.generation != generation || m.device_slot != dev_slot {
            return core::ptr::null_mut();
        }
        let ext = m.external_ptr;
        m.active = false;
        m.mapped = false;
        m.external_ptr = core::ptr::null_mut();
        m.external_cap = 0;
        ext
    }

    pub fn map_memory(
        &mut self,
        device: *const c_void,
        memory: u64,
        offset: u64,
        size: u64,
        out_data: *mut *mut c_void,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_data.is_null() {
            return VK_ERROR_MEMORY_MAP_FAILED;
        }
        let Some((slot, generation)) = decode_nd_handle(memory, ND_KIND_MEMORY) else {
            return VK_ERROR_MEMORY_MAP_FAILED;
        };
        if slot >= MAX_MEMORIES {
            return VK_ERROR_MEMORY_MAP_FAILED;
        }
        let m = &mut self.memories[slot];
        if !m.active || m.generation != generation || m.device_slot != dev_slot {
            return VK_ERROR_MEMORY_MAP_FAILED;
        }
        if m.mapped || offset >= m.size {
            return VK_ERROR_MEMORY_MAP_FAILED;
        }
        let effective_size = if size == VK_WHOLE_SIZE {
            m.size - offset
        } else {
            size
        };
        if effective_size == 0 || offset.saturating_add(effective_size) > m.size {
            return VK_ERROR_MEMORY_MAP_FAILED;
        }

        let base_ptr = if !m.external_ptr.is_null() {
            if (offset as usize).saturating_add(effective_size as usize) > m.external_cap {
                return VK_ERROR_MEMORY_MAP_FAILED;
            }
            unsafe { m.external_ptr.add(offset as usize) }
        } else {
            if (offset as usize) >= ARENA_SLOT_BYTES {
                return VK_ERROR_MEMORY_MAP_FAILED;
            }
            unsafe { self.arena[slot].as_mut_ptr().add(offset as usize) }
        };

        m.mapped = true;
        m.mapped_offset = offset;
        m.mapped_size = effective_size;
        unsafe {
            *out_data = base_ptr as *mut c_void;
        }
        VK_SUCCESS
    }

    pub fn unmap_memory(&mut self, device: *const c_void, memory: u64) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        let Some((slot, generation)) = decode_nd_handle(memory, ND_KIND_MEMORY) else {
            return VK_ERROR_MEMORY_MAP_FAILED;
        };
        if slot >= MAX_MEMORIES {
            return VK_ERROR_MEMORY_MAP_FAILED;
        }
        let m = &mut self.memories[slot];
        if !m.active || m.generation != generation || m.device_slot != dev_slot {
            return VK_ERROR_MEMORY_MAP_FAILED;
        }
        m.mapped = false;
        VK_SUCCESS
    }

    pub fn get_memory_host_ptr(
        &mut self,
        device: *const c_void,
        memory: u64,
        out_ptr: *mut *mut u8,
        out_cap: *mut usize,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_ptr.is_null() || out_cap.is_null() {
            return VK_ERROR_MEMORY_MAP_FAILED;
        }
        let Some((slot, generation)) = decode_nd_handle(memory, ND_KIND_MEMORY) else {
            return VK_ERROR_MEMORY_MAP_FAILED;
        };
        if slot >= MAX_MEMORIES {
            return VK_ERROR_MEMORY_MAP_FAILED;
        }
        let m = &self.memories[slot];
        if !m.active || m.generation != generation || m.device_slot != dev_slot {
            return VK_ERROR_MEMORY_MAP_FAILED;
        }
        let (ptr, cap) = if !m.external_ptr.is_null() {
            (m.external_ptr, m.external_cap)
        } else {
            (self.arena[slot].as_mut_ptr(), ARENA_SLOT_BYTES)
        };
        unsafe {
            *out_ptr = ptr;
            *out_cap = cap;
        }
        VK_SUCCESS
    }

    pub fn create_buffer(
        &mut self,
        device: *const c_void,
        size: u64,
        usage: u32,
        out_buffer: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_buffer.is_null() || size == 0 {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for slot in 0..MAX_BUFFERS {
            if !self.buffers[slot].active {
                let generation = self.buffers[slot].generation.wrapping_add(1).max(1);
                let b = &mut self.buffers[slot];
                b.active = true;
                b.generation = generation;
                b.device_slot = dev_slot;
                b.size = size;
                b.usage = usage;
                b.mem_handle = 0;
                b.mem_offset = 0;
                unsafe {
                    *out_buffer = encode_nd_handle(ND_KIND_BUFFER, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn destroy_buffer(&mut self, device: *const c_void, buffer: u64) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        let Some((slot, generation)) = decode_nd_handle(buffer, ND_KIND_BUFFER) else {
            return;
        };
        if slot < MAX_BUFFERS {
            let b = &mut self.buffers[slot];
            if b.active && b.generation == generation && b.device_slot == dev_slot {
                b.active = false;
            }
        }
    }

    pub fn get_buffer_memory_requirements(
        &self,
        device: *const c_void,
        buffer: u64,
        out_req: *mut VkMemoryRequirements,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_req.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let Some((slot, generation)) = decode_nd_handle(buffer, ND_KIND_BUFFER) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if slot >= MAX_BUFFERS {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let b = &self.buffers[slot];
        if !b.active || b.generation != generation || b.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let aligned = (b.size.saturating_add(255)) & !255u64;
        unsafe {
            *out_req = VkMemoryRequirements {
                size: aligned,
                alignment: 256,
                memory_type_bits: 0x0F, // all 4 memory types supported
            };
        }
        VK_SUCCESS
    }

    pub fn bind_buffer_memory(
        &mut self,
        device: *const c_void,
        buffer: u64,
        memory: u64,
        memory_offset: u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        let Some((bslot, bgen)) = decode_nd_handle(buffer, ND_KIND_BUFFER) else {
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
        };
        let Some((mslot, mgen)) = decode_nd_handle(memory, ND_KIND_MEMORY) else {
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
        };
        if bslot >= MAX_BUFFERS || mslot >= MAX_MEMORIES {
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
        }
        let m = &self.memories[mslot];
        if !m.active || m.generation != mgen || m.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
        }
        let b = &mut self.buffers[bslot];
        if !b.active || b.generation != bgen || b.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
        }
        if memory_offset.saturating_add(b.size) > m.size {
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
        }
        b.mem_handle = memory;
        b.mem_offset = memory_offset;
        VK_SUCCESS
    }

    pub fn create_image(
        &mut self,
        device: *const c_void,
        image_type: u32,
        format: u32,
        extent: VkExtent3D,
        mip_levels: u32,
        array_layers: u32,
        usage: u32,
        out_image: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_image.is_null()
            || extent.width == 0
            || extent.height == 0
            || extent.depth == 0
            || mip_levels == 0
            || array_layers == 0
        {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for slot in 0..MAX_IMAGES {
            if !self.images[slot].active {
                let generation = self.images[slot].generation.wrapping_add(1).max(1);
                let im = &mut self.images[slot];
                im.active = true;
                im.generation = generation;
                im.device_slot = dev_slot;
                im.image_type = image_type;
                im.format = format;
                im.extent = extent;
                im.mip_levels = mip_levels;
                im.array_layers = array_layers;
                im.usage = usage;
                im.mem_handle = 0;
                im.mem_offset = 0;
                unsafe {
                    *out_image = encode_nd_handle(ND_KIND_IMAGE, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn destroy_image(&mut self, device: *const c_void, image: u64) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        let Some((slot, generation)) = decode_nd_handle(image, ND_KIND_IMAGE) else {
            return;
        };
        if slot < MAX_IMAGES {
            let im = &mut self.images[slot];
            if im.active && im.generation == generation && im.device_slot == dev_slot {
                im.active = false;
            }
        }
    }

    pub fn get_image_memory_requirements(
        &self,
        device: *const c_void,
        image: u64,
        out_req: *mut VkMemoryRequirements,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_req.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let Some((slot, generation)) = decode_nd_handle(image, ND_KIND_IMAGE) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if slot >= MAX_IMAGES {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let im = &self.images[slot];
        if !im.active || im.generation != generation || im.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let texels = (im.extent.width as u64)
            .saturating_mul(im.extent.height as u64)
            .saturating_mul(im.extent.depth as u64)
            .saturating_mul(im.array_layers as u64);
        let raw_bytes = texels.saturating_mul(4); // 4 bpp baseline
        let aligned = (raw_bytes.saturating_add(4095)) & !4095u64;
        unsafe {
            *out_req = VkMemoryRequirements {
                size: aligned.max(4096),
                alignment: 4096,
                memory_type_bits: 0x0F,
            };
        }
        VK_SUCCESS
    }

    pub fn bind_image_memory(
        &mut self,
        device: *const c_void,
        image: u64,
        memory: u64,
        memory_offset: u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        let Some((islot, igen)) = decode_nd_handle(image, ND_KIND_IMAGE) else {
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
        };
        let Some((mslot, mgen)) = decode_nd_handle(memory, ND_KIND_MEMORY) else {
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
        };
        if islot >= MAX_IMAGES || mslot >= MAX_MEMORIES {
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
        }
        let m = &self.memories[mslot];
        if !m.active || m.generation != mgen || m.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
        }
        let im = &mut self.images[islot];
        if !im.active || im.generation != igen || im.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
        }
        if memory_offset >= m.size {
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
        }
        im.mem_handle = memory;
        im.mem_offset = memory_offset;
        VK_SUCCESS
    }

    pub fn create_shader_module(
        &mut self,
        device: *const c_void,
        code_size: usize,
        code: *const u32,
        out_module: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_module.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let info = match unsafe { validate_spirv_raw(code_size, code) } {
            Ok(i) => i,
            Err(_) => return VK_ERROR_INVALID_SHADER_NV,
        };
        for slot in 0..MAX_SHADERS {
            if !self.shaders[slot].active {
                let generation = self.shaders[slot].generation.wrapping_add(1).max(1);
                let s = &mut self.shaders[slot];
                s.active = true;
                s.generation = generation;
                s.device_slot = dev_slot;
                s.info = info;
                unsafe {
                    *out_module = encode_nd_handle(ND_KIND_SHADER, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn destroy_shader_module(&mut self, device: *const c_void, module: u64) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        let Some((slot, generation)) = decode_nd_handle(module, ND_KIND_SHADER) else {
            return;
        };
        if slot < MAX_SHADERS {
            let s = &mut self.shaders[slot];
            if s.active && s.generation == generation && s.device_slot == dev_slot {
                s.active = false;
            }
        }
    }

    pub fn inspect_shader_module(
        &self,
        device: *const c_void,
        module: u64,
        out_info: *mut GclSpirvInspection,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_info.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let Some((slot, generation)) = decode_nd_handle(module, ND_KIND_SHADER) else {
            return VK_ERROR_INVALID_SHADER_NV;
        };
        if slot >= MAX_SHADERS {
            return VK_ERROR_INVALID_SHADER_NV;
        }
        let s = &self.shaders[slot];
        if !s.active || s.generation != generation || s.device_slot != dev_slot {
            return VK_ERROR_INVALID_SHADER_NV;
        }
        unsafe {
            *out_info = GclSpirvInspection::from(&s.info);
        }
        VK_SUCCESS
    }

    pub fn create_pipeline_layout(
        &mut self,
        device: *const c_void,
        out_layout: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_layout.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for slot in 0..MAX_PIPELINE_LAYOUTS {
            if !self.pipeline_layouts[slot].active {
                let generation = self.pipeline_layouts[slot].generation.wrapping_add(1).max(1);
                let pl = &mut self.pipeline_layouts[slot];
                pl.active = true;
                pl.generation = generation;
                pl.device_slot = dev_slot;
                unsafe {
                    *out_layout = encode_nd_handle(ND_KIND_PIPELINE_LAYOUT, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn destroy_pipeline_layout(&mut self, device: *const c_void, layout: u64) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        let Some((slot, generation)) = decode_nd_handle(layout, ND_KIND_PIPELINE_LAYOUT) else {
            return;
        };
        if slot < MAX_PIPELINE_LAYOUTS {
            let pl = &mut self.pipeline_layouts[slot];
            if pl.active && pl.generation == generation && pl.device_slot == dev_slot {
                pl.active = false;
            }
        }
    }

    pub fn create_compute_pipeline(
        &mut self,
        device: *const c_void,
        shader_module: u64,
        layout: u64,
        out_pipeline: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_pipeline.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let Some((sslot, sgen)) = decode_nd_handle(shader_module, ND_KIND_SHADER) else {
            return VK_ERROR_INVALID_SHADER_NV;
        };
        if sslot >= MAX_SHADERS {
            return VK_ERROR_INVALID_SHADER_NV;
        }
        let s = &self.shaders[sslot];
        if !s.active || s.generation != sgen || s.device_slot != dev_slot {
            return VK_ERROR_INVALID_SHADER_NV;
        }
        if layout != 0 {
            let Some((lslot, lgen)) = decode_nd_handle(layout, ND_KIND_PIPELINE_LAYOUT) else {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            };
            if lslot >= MAX_PIPELINE_LAYOUTS {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            }
            let pl = &self.pipeline_layouts[lslot];
            if !pl.active || pl.generation != lgen || pl.device_slot != dev_slot {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            }
        }
        for slot in 0..MAX_PIPELINES {
            if !self.pipelines[slot].active {
                let generation = self.pipelines[slot].generation.wrapping_add(1).max(1);
                let p = &mut self.pipelines[slot];
                p.active = true;
                p.generation = generation;
                p.device_slot = dev_slot;
                p.shader_handle = shader_module;
                p.frag_shader_handle = 0;
                p.layout_handle = layout;
                p.render_pass_handle = 0;
                p.bind_point = VK_PIPELINE_BIND_POINT_COMPUTE;
                unsafe {
                    *out_pipeline = encode_nd_handle(ND_KIND_PIPELINE, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn destroy_pipeline(&mut self, device: *const c_void, pipeline: u64) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        let Some((slot, generation)) = decode_nd_handle(pipeline, ND_KIND_PIPELINE) else {
            return;
        };
        if slot < MAX_PIPELINES {
            let p = &mut self.pipelines[slot];
            if p.active && p.generation == generation && p.device_slot == dev_slot {
                p.active = false;
            }
        }
    }

    pub fn create_command_pool(
        &mut self,
        device: *const c_void,
        queue_family_index: u32,
        out_pool: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_pool.is_null() || queue_family_index as usize >= QUEUE_FAMILY_COUNT {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for slot in 0..MAX_CMD_POOLS {
            if !self.cmd_pools[slot].active {
                let generation = self.cmd_pools[slot].generation.wrapping_add(1).max(1);
                let cp = &mut self.cmd_pools[slot];
                cp.active = true;
                cp.generation = generation;
                cp.device_slot = dev_slot;
                cp.queue_family_index = queue_family_index;
                unsafe {
                    *out_pool = encode_nd_handle(ND_KIND_CMD_POOL, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn destroy_command_pool(&mut self, device: *const c_void, pool: u64) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        let Some((slot, generation)) = decode_nd_handle(pool, ND_KIND_CMD_POOL) else {
            return;
        };
        if slot < MAX_CMD_POOLS {
            let cp = &mut self.cmd_pools[slot];
            if cp.active && cp.generation == generation && cp.device_slot == dev_slot {
                cp.active = false;
                for cb in &mut self.cmd_buffers {
                    if cb.active && cb.pool_handle == pool {
                        cb.active = false;
                    }
                }
            }
        }
    }

    pub fn allocate_command_buffers(
        &mut self,
        device: *const c_void,
        pool: u64,
        count: u32,
        out_cmds: *mut *mut c_void,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_cmds.is_null() || count == 0 {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let Some((pslot, pgen)) = decode_nd_handle(pool, ND_KIND_CMD_POOL) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if pslot >= MAX_CMD_POOLS {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let cp = &self.cmd_pools[pslot];
        if !cp.active || cp.generation != pgen || cp.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }

        // Count available slots first
        let mut free_slots = 0usize;
        for cb in &self.cmd_buffers {
            if !cb.active {
                free_slots += 1;
            }
        }
        if free_slots < count as usize {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }

        let mut written = 0usize;
        for slot in 0..MAX_CMD_BUFFERS {
            if written == count as usize {
                break;
            }
            if !self.cmd_buffers[slot].active {
                let generation = self.cmd_buffers[slot].generation.wrapping_add(1).max(1);
                let cb = &mut self.cmd_buffers[slot];
                cb.active = true;
                cb.generation = generation;
                cb.header = VkDispatchHeader::new(
                    HANDLE_KIND_COMMAND_BUFFER,
                    slot as u32,
                    generation,
                    dev_slot as u32,
                );
                cb.device_slot = dev_slot;
                cb.pool_handle = pool;
                cb.state = CmdBufState::Initial;
                cb.bound_compute_pipeline = 0;
                cb.bound_graphics_pipeline = 0;
                cb.bound_descriptor_sets = [0u64; MAX_BOUND_DESC_SETS];
                cb.bound_vertex_buffers = [0u64; MAX_BOUND_VERTEX_BUFFERS];
                cb.bound_vertex_offsets = [0u64; MAX_BOUND_VERTEX_BUFFERS];
                cb.in_render_pass = false;
                cb.active_render_pass = 0;
                cb.active_framebuffer = 0;
                cb.push_constants_size = 0;
                cb.cmd_count = 0;
                let ptr = (&mut cb.header as *mut VkDispatchHeader) as *mut c_void;
                unsafe {
                    *out_cmds.add(written) = ptr;
                }
                written += 1;
            }
        }
        VK_SUCCESS
    }

    pub fn free_command_buffers(
        &mut self,
        device: *const c_void,
        pool: u64,
        count: u32,
        cmds: *const *mut c_void,
    ) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        if cmds.is_null() {
            return;
        }
        for i in 0..(count as usize) {
            let ptr = unsafe { *cmds.add(i) };
            if let Some(slot) = self.validate_cmd_buffer(ptr) {
                let cb = &mut self.cmd_buffers[slot];
                if cb.device_slot == dev_slot && (pool == 0 || cb.pool_handle == pool) {
                    cb.active = false;
                }
            }
        }
    }

    pub fn begin_command_buffer(&mut self, cmd: *mut c_void) -> VkResult {
        let Some(slot) = self.validate_cmd_buffer(cmd) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        let cb = &mut self.cmd_buffers[slot];
        cb.state = CmdBufState::Recording;
        cb.bound_compute_pipeline = 0;
        cb.bound_graphics_pipeline = 0;
        cb.bound_descriptor_sets = [0u64; MAX_BOUND_DESC_SETS];
        cb.bound_vertex_buffers = [0u64; MAX_BOUND_VERTEX_BUFFERS];
        cb.bound_vertex_offsets = [0u64; MAX_BOUND_VERTEX_BUFFERS];
        cb.in_render_pass = false;
        cb.active_render_pass = 0;
        cb.active_framebuffer = 0;
        cb.push_constants_size = 0;
        cb.cmd_count = 0;
        VK_SUCCESS
    }

    pub fn end_command_buffer(&mut self, cmd: *mut c_void) -> VkResult {
        let Some(slot) = self.validate_cmd_buffer(cmd) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        let cb = &mut self.cmd_buffers[slot];
        if cb.state != CmdBufState::Recording {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        cb.state = CmdBufState::Executable;
        VK_SUCCESS
    }

    pub fn cmd_bind_pipeline(&mut self, cmd: *mut c_void, bind_point: u32, pipeline: u64) -> VkResult {
        let Some(slot) = self.validate_cmd_buffer(cmd) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        let Some((pslot, pgen)) = decode_nd_handle(pipeline, ND_KIND_PIPELINE) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if pslot >= MAX_PIPELINES {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let dev_slot = self.cmd_buffers[slot].device_slot;
        let p = &self.pipelines[pslot];
        if !p.active || p.generation != pgen || p.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let cb = &mut self.cmd_buffers[slot];
        if cb.state != CmdBufState::Recording || cb.cmd_count >= MAX_CMDS_PER_BUF {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        if bind_point == VK_PIPELINE_BIND_POINT_COMPUTE {
            cb.bound_compute_pipeline = pipeline;
        } else if bind_point == VK_PIPELINE_BIND_POINT_GRAPHICS {
            cb.bound_graphics_pipeline = pipeline;
        }
        cb.cmds[cb.cmd_count] = RecordedCmd::BindPipeline {
            bind_point,
            pipeline,
        };
        cb.cmd_count += 1;
        VK_SUCCESS
    }

    pub fn create_descriptor_set_layout(
        &mut self,
        device: *const c_void,
        binding_count: u32,
        bindings: *const DescriptorBindingDesc,
        out_layout: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_layout.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        if binding_count > 0 && bindings.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        if (binding_count as usize) > MAX_BINDINGS_PER_SET {
            return VK_ERROR_TOO_MANY_OBJECTS;
        }
        for slot in 0..MAX_DESC_SET_LAYOUTS {
            if !self.desc_set_layouts[slot].active {
                let generation = self.desc_set_layouts[slot].generation.wrapping_add(1).max(1);
                let l = &mut self.desc_set_layouts[slot];
                l.active = true;
                l.generation = generation;
                l.device_slot = dev_slot;
                l.binding_count = binding_count as usize;
                for i in 0..(binding_count as usize) {
                    l.bindings[i] = unsafe { *bindings.add(i) };
                }
                unsafe {
                    *out_layout = encode_nd_handle(ND_KIND_DESC_SET_LAYOUT, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn destroy_descriptor_set_layout(&mut self, device: *const c_void, layout: u64) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        let Some((slot, generation)) = decode_nd_handle(layout, ND_KIND_DESC_SET_LAYOUT) else {
            return;
        };
        if slot < MAX_DESC_SET_LAYOUTS {
            let l = &mut self.desc_set_layouts[slot];
            if l.active && l.generation == generation && l.device_slot == dev_slot {
                l.active = false;
            }
        }
    }

    pub fn create_descriptor_pool(
        &mut self,
        device: *const c_void,
        max_sets: u32,
        out_pool: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_pool.is_null() || max_sets == 0 {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for slot in 0..MAX_DESC_POOLS {
            if !self.desc_pools[slot].active {
                let generation = self.desc_pools[slot].generation.wrapping_add(1).max(1);
                let p = &mut self.desc_pools[slot];
                p.active = true;
                p.generation = generation;
                p.device_slot = dev_slot;
                p.max_sets = max_sets;
                p.allocated_sets = 0;
                unsafe {
                    *out_pool = encode_nd_handle(ND_KIND_DESC_POOL, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn destroy_descriptor_pool(&mut self, device: *const c_void, pool: u64) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        let Some((slot, generation)) = decode_nd_handle(pool, ND_KIND_DESC_POOL) else {
            return;
        };
        if slot < MAX_DESC_POOLS {
            let p = &mut self.desc_pools[slot];
            if p.active && p.generation == generation && p.device_slot == dev_slot {
                p.active = false;
                for ds in &mut self.desc_sets {
                    if ds.active && ds.pool_handle == pool {
                        ds.active = false;
                    }
                }
            }
        }
    }

    pub fn allocate_descriptor_sets(
        &mut self,
        device: *const c_void,
        pool: u64,
        set_count: u32,
        layouts: *const u64,
        out_sets: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if set_count == 0 || layouts.is_null() || out_sets.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let Some((pslot, pgen)) = decode_nd_handle(pool, ND_KIND_DESC_POOL) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if pslot >= MAX_DESC_POOLS {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let p = &self.desc_pools[pslot];
        if !p.active || p.generation != pgen || p.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        if p.allocated_sets.saturating_add(set_count) > p.max_sets {
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
        }

        // Validate all layouts and free capacity before mutating
        for i in 0..(set_count as usize) {
            let lh = unsafe { *layouts.add(i) };
            let Some((lslot, lgen)) = decode_nd_handle(lh, ND_KIND_DESC_SET_LAYOUT) else {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            };
            if lslot >= MAX_DESC_SET_LAYOUTS {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            }
            let l = &self.desc_set_layouts[lslot];
            if !l.active || l.generation != lgen || l.device_slot != dev_slot {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            }
        }

        let mut free_slots = 0usize;
        for ds in &self.desc_sets {
            if !ds.active {
                free_slots += 1;
            }
        }
        if free_slots < set_count as usize {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }

        let mut written = 0usize;
        for slot in 0..MAX_DESC_SETS {
            if written == set_count as usize {
                break;
            }
            if !self.desc_sets[slot].active {
                let generation = self.desc_sets[slot].generation.wrapping_add(1).max(1);
                let ds = &mut self.desc_sets[slot];
                ds.active = true;
                ds.generation = generation;
                ds.device_slot = dev_slot;
                ds.pool_handle = pool;
                ds.layout_handle = unsafe { *layouts.add(written) };
                ds.buffer_count = 0;
                for b in &mut ds.buffers {
                    *b = DescriptorBufferBinding::default();
                }
                unsafe {
                    *out_sets.add(written) = encode_nd_handle(ND_KIND_DESC_SET, slot, generation);
                }
                written += 1;
            }
        }
        self.desc_pools[pslot].allocated_sets += set_count;
        VK_SUCCESS
    }

    pub fn update_descriptor_set_buffer(
        &mut self,
        device: *const c_void,
        dst_set: u64,
        dst_binding: u32,
        buffer: u64,
        offset: u64,
        range: u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        let Some((sslot, sgen)) = decode_nd_handle(dst_set, ND_KIND_DESC_SET) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if sslot >= MAX_DESC_SETS {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let ds = &mut self.desc_sets[sslot];
        if !ds.active || ds.generation != sgen || ds.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for i in 0..ds.buffer_count {
            if ds.buffers[i].valid != 0 && ds.buffers[i].binding == dst_binding {
                ds.buffers[i].buffer = buffer;
                ds.buffers[i].offset = offset;
                ds.buffers[i].range = range;
                return VK_SUCCESS;
            }
        }
        if ds.buffer_count >= MAX_BINDINGS_PER_SET {
            return VK_ERROR_TOO_MANY_OBJECTS;
        }
        let idx = ds.buffer_count;
        ds.buffers[idx] = DescriptorBufferBinding {
            valid: 1,
            binding: dst_binding,
            buffer,
            offset,
            range,
        };
        ds.buffer_count += 1;
        VK_SUCCESS
    }

    pub fn get_descriptor_set_buffer(
        &self,
        device: *const c_void,
        set: u64,
        binding: u32,
        out_buffer: *mut u64,
        out_offset: *mut u64,
        out_range: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        let Some((sslot, sgen)) = decode_nd_handle(set, ND_KIND_DESC_SET) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if sslot >= MAX_DESC_SETS {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let ds = &self.desc_sets[sslot];
        if !ds.active || ds.generation != sgen || ds.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for i in 0..ds.buffer_count {
            if ds.buffers[i].valid != 0 && ds.buffers[i].binding == binding {
                if !out_buffer.is_null() {
                    unsafe { *out_buffer = ds.buffers[i].buffer };
                }
                if !out_offset.is_null() {
                    unsafe { *out_offset = ds.buffers[i].offset };
                }
                if !out_range.is_null() {
                    unsafe { *out_range = ds.buffers[i].range };
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_INITIALIZATION_FAILED
    }

    pub fn cmd_bind_descriptor_sets(
        &mut self,
        cmd: *mut c_void,
        bind_point: u32,
        layout: u64,
        first_set: u32,
        set_count: u32,
        sets: *const u64,
    ) -> VkResult {
        let Some(slot) = self.validate_cmd_buffer(cmd) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if set_count == 0 {
            return VK_SUCCESS;
        }
        if sets.is_null() || (first_set as usize) + (set_count as usize) > MAX_BOUND_DESC_SETS {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let dev_slot = self.cmd_buffers[slot].device_slot;
        let mut set_arr = [0u64; MAX_BOUND_DESC_SETS];
        for i in 0..(set_count as usize) {
            let sh = unsafe { *sets.add(i) };
            let Some((sslot, sgen)) = decode_nd_handle(sh, ND_KIND_DESC_SET) else {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            };
            if sslot >= MAX_DESC_SETS {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            }
            let ds = &self.desc_sets[sslot];
            if !ds.active || ds.generation != sgen || ds.device_slot != dev_slot {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            }
            set_arr[i] = sh;
        }
        let cb = &mut self.cmd_buffers[slot];
        if cb.state != CmdBufState::Recording || cb.cmd_count >= MAX_CMDS_PER_BUF {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for i in 0..(set_count as usize) {
            cb.bound_descriptor_sets[first_set as usize + i] = set_arr[i];
        }
        cb.cmds[cb.cmd_count] = RecordedCmd::BindDescriptorSets {
            bind_point,
            layout,
            first_set,
            set_count,
            sets: set_arr,
        };
        cb.cmd_count += 1;
        VK_SUCCESS
    }

    pub fn cmd_push_constants(
        &mut self,
        cmd: *mut c_void,
        layout: u64,
        stage_flags: u32,
        offset: u32,
        size: u32,
        values: *const u8,
    ) -> VkResult {
        let Some(slot) = self.validate_cmd_buffer(cmd) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if size == 0 {
            return VK_SUCCESS;
        }
        if values.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let off = offset as usize;
        let sz = size as usize;
        if off.saturating_add(sz) > MAX_PUSH_CONSTANTS_SIZE {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let cb = &mut self.cmd_buffers[slot];
        if cb.state != CmdBufState::Recording || cb.cmd_count >= MAX_CMDS_PER_BUF {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        unsafe {
            core::ptr::copy_nonoverlapping(values, cb.push_constants.as_mut_ptr().add(off), sz);
        }
        let end = offset.saturating_add(size);
        if end > cb.push_constants_size {
            cb.push_constants_size = end;
        }
        cb.cmds[cb.cmd_count] = RecordedCmd::PushConstants {
            layout,
            stage_flags,
            offset,
            size,
        };
        cb.cmd_count += 1;
        VK_SUCCESS
    }

    pub fn cmd_dispatch(
        &mut self,
        cmd: *mut c_void,
        group_x: u32,
        group_y: u32,
        group_z: u32,
    ) -> VkResult {
        let Some(slot) = self.validate_cmd_buffer(cmd) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        let cb = &mut self.cmd_buffers[slot];
        if cb.state != CmdBufState::Recording || cb.cmd_count >= MAX_CMDS_PER_BUF {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        cb.cmds[cb.cmd_count] = RecordedCmd::Dispatch {
            group_x,
            group_y,
            group_z,
        };
        cb.cmd_count += 1;
        VK_SUCCESS
    }

    pub fn cmd_copy_buffer(
        &mut self,
        cmd: *mut c_void,
        src_buffer: u64,
        dst_buffer: u64,
        region_count: u32,
        regions: *const VkBufferCopy,
    ) -> VkResult {
        let Some(slot) = self.validate_cmd_buffer(cmd) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if regions.is_null() || region_count == 0 {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let cb = &mut self.cmd_buffers[slot];
        if cb.state != CmdBufState::Recording {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for i in 0..(region_count as usize) {
            if cb.cmd_count >= MAX_CMDS_PER_BUF {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            }
            let r = unsafe { *regions.add(i) };
            cb.cmds[cb.cmd_count] = RecordedCmd::CopyBuffer {
                src_buffer,
                dst_buffer,
                src_offset: r.src_offset,
                dst_offset: r.dst_offset,
                size: r.size,
            };
            cb.cmd_count += 1;
        }
        VK_SUCCESS
    }

    pub fn create_image_view(
        &mut self,
        device: *const c_void,
        image: u64,
        view_type: u32,
        format: u32,
        out_view: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_view.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let Some((islot, igen)) = decode_nd_handle(image, ND_KIND_IMAGE) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if islot >= MAX_IMAGES {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let im = &self.images[islot];
        if !im.active || im.generation != igen || im.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let eff_format = if format == 0 { im.format } else { format };
        for slot in 0..MAX_IMAGE_VIEWS {
            if !self.image_views[slot].active {
                let generation = self.image_views[slot].generation.wrapping_add(1).max(1);
                let iv = &mut self.image_views[slot];
                iv.active = true;
                iv.generation = generation;
                iv.device_slot = dev_slot;
                iv.image_handle = image;
                iv.view_type = view_type;
                iv.format = eff_format;
                unsafe {
                    *out_view = encode_nd_handle(ND_KIND_IMAGE_VIEW, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn destroy_image_view(&mut self, device: *const c_void, view: u64) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        let Some((slot, generation)) = decode_nd_handle(view, ND_KIND_IMAGE_VIEW) else {
            return;
        };
        if slot < MAX_IMAGE_VIEWS {
            let iv = &mut self.image_views[slot];
            if iv.active && iv.generation == generation && iv.device_slot == dev_slot {
                iv.active = false;
            }
        }
    }

    pub fn create_render_pass(
        &mut self,
        device: *const c_void,
        attachment_count: u32,
        color_format: u32,
        load_op: u32,
        store_op: u32,
        out_rp: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_rp.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for slot in 0..MAX_RENDER_PASSES {
            if !self.render_passes[slot].active {
                let generation = self.render_passes[slot].generation.wrapping_add(1).max(1);
                let rp = &mut self.render_passes[slot];
                rp.active = true;
                rp.generation = generation;
                rp.device_slot = dev_slot;
                rp.attachment_count = attachment_count;
                rp.color_format = color_format;
                rp.load_op = load_op;
                rp.store_op = store_op;
                unsafe {
                    *out_rp = encode_nd_handle(ND_KIND_RENDER_PASS, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn destroy_render_pass(&mut self, device: *const c_void, render_pass: u64) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        let Some((slot, generation)) = decode_nd_handle(render_pass, ND_KIND_RENDER_PASS) else {
            return;
        };
        if slot < MAX_RENDER_PASSES {
            let rp = &mut self.render_passes[slot];
            if rp.active && rp.generation == generation && rp.device_slot == dev_slot {
                rp.active = false;
            }
        }
    }

    pub fn create_framebuffer(
        &mut self,
        device: *const c_void,
        render_pass: u64,
        attachment_count: u32,
        attachments: *const u64,
        width: u32,
        height: u32,
        layers: u32,
        out_fb: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_fb.is_null() || width == 0 || height == 0 || layers == 0 {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let Some((rpslot, rpgen)) = decode_nd_handle(render_pass, ND_KIND_RENDER_PASS) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if rpslot >= MAX_RENDER_PASSES {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let rp = &self.render_passes[rpslot];
        if !rp.active || rp.generation != rpgen || rp.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }

        let mut color_view = 0u64;
        if attachment_count > 0 {
            if attachments.is_null() {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            }
            for i in 0..(attachment_count as usize) {
                let vh = unsafe { *attachments.add(i) };
                let Some((vslot, vgen)) = decode_nd_handle(vh, ND_KIND_IMAGE_VIEW) else {
                    return VK_ERROR_OUT_OF_HOST_MEMORY;
                };
                if vslot >= MAX_IMAGE_VIEWS {
                    return VK_ERROR_OUT_OF_HOST_MEMORY;
                }
                let iv = &self.image_views[vslot];
                if !iv.active || iv.generation != vgen || iv.device_slot != dev_slot {
                    return VK_ERROR_OUT_OF_HOST_MEMORY;
                }
                if i == 0 {
                    color_view = vh;
                }
            }
        }

        for slot in 0..MAX_FRAMEBUFFERS {
            if !self.framebuffers[slot].active {
                let generation = self.framebuffers[slot].generation.wrapping_add(1).max(1);
                let fb = &mut self.framebuffers[slot];
                fb.active = true;
                fb.generation = generation;
                fb.device_slot = dev_slot;
                fb.render_pass = render_pass;
                fb.color_image_view = color_view;
                fb.width = width;
                fb.height = height;
                fb.layers = layers;
                unsafe {
                    *out_fb = encode_nd_handle(ND_KIND_FRAMEBUFFER, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn destroy_framebuffer(&mut self, device: *const c_void, framebuffer: u64) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        let Some((slot, generation)) = decode_nd_handle(framebuffer, ND_KIND_FRAMEBUFFER) else {
            return;
        };
        if slot < MAX_FRAMEBUFFERS {
            let fb = &mut self.framebuffers[slot];
            if fb.active && fb.generation == generation && fb.device_slot == dev_slot {
                fb.active = false;
            }
        }
    }

    pub fn create_graphics_pipeline(
        &mut self,
        device: *const c_void,
        vert_shader: u64,
        frag_shader: u64,
        layout: u64,
        render_pass: u64,
        out_pipeline: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_pipeline.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        if vert_shader != 0 {
            let Some((sslot, sgen)) = decode_nd_handle(vert_shader, ND_KIND_SHADER) else {
                return VK_ERROR_INVALID_SHADER_NV;
            };
            if sslot >= MAX_SHADERS {
                return VK_ERROR_INVALID_SHADER_NV;
            }
            let s = &self.shaders[sslot];
            if !s.active || s.generation != sgen || s.device_slot != dev_slot {
                return VK_ERROR_INVALID_SHADER_NV;
            }
        }
        if frag_shader != 0 {
            let Some((sslot, sgen)) = decode_nd_handle(frag_shader, ND_KIND_SHADER) else {
                return VK_ERROR_INVALID_SHADER_NV;
            };
            if sslot >= MAX_SHADERS {
                return VK_ERROR_INVALID_SHADER_NV;
            }
            let s = &self.shaders[sslot];
            if !s.active || s.generation != sgen || s.device_slot != dev_slot {
                return VK_ERROR_INVALID_SHADER_NV;
            }
        }
        if layout != 0 {
            let Some((lslot, lgen)) = decode_nd_handle(layout, ND_KIND_PIPELINE_LAYOUT) else {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            };
            if lslot >= MAX_PIPELINE_LAYOUTS {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            }
            let pl = &self.pipeline_layouts[lslot];
            if !pl.active || pl.generation != lgen || pl.device_slot != dev_slot {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            }
        }
        let Some((rpslot, rpgen)) = decode_nd_handle(render_pass, ND_KIND_RENDER_PASS) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if rpslot >= MAX_RENDER_PASSES {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let rp = &self.render_passes[rpslot];
        if !rp.active || rp.generation != rpgen || rp.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for slot in 0..MAX_PIPELINES {
            if !self.pipelines[slot].active {
                let generation = self.pipelines[slot].generation.wrapping_add(1).max(1);
                let p = &mut self.pipelines[slot];
                p.active = true;
                p.generation = generation;
                p.device_slot = dev_slot;
                p.shader_handle = vert_shader;
                p.frag_shader_handle = frag_shader;
                p.layout_handle = layout;
                p.render_pass_handle = render_pass;
                p.bind_point = VK_PIPELINE_BIND_POINT_GRAPHICS;
                unsafe {
                    *out_pipeline = encode_nd_handle(ND_KIND_PIPELINE, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn cmd_begin_render_pass(
        &mut self,
        cmd: *mut c_void,
        render_pass: u64,
        framebuffer: u64,
        has_clear_color: bool,
        clear_rgba: *const f32,
    ) -> VkResult {
        let Some(slot) = self.validate_cmd_buffer(cmd) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        let dev_slot = self.cmd_buffers[slot].device_slot;
        let Some((rpslot, rpgen)) = decode_nd_handle(render_pass, ND_KIND_RENDER_PASS) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if rpslot >= MAX_RENDER_PASSES {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let rp = &self.render_passes[rpslot];
        if !rp.active || rp.generation != rpgen || rp.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let Some((fbslot, fbgen)) = decode_nd_handle(framebuffer, ND_KIND_FRAMEBUFFER) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if fbslot >= MAX_FRAMEBUFFERS {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let fb = &self.framebuffers[fbslot];
        if !fb.active || fb.generation != fbgen || fb.device_slot != dev_slot {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }

        let clear_bits = if has_clear_color && !clear_rgba.is_null() {
            unsafe {
                [
                    (*clear_rgba.add(0)).to_bits(),
                    (*clear_rgba.add(1)).to_bits(),
                    (*clear_rgba.add(2)).to_bits(),
                    (*clear_rgba.add(3)).to_bits(),
                ]
            }
        } else {
            [0u32, 0u32, 0u32, 1.0f32.to_bits()]
        };

        let cb = &mut self.cmd_buffers[slot];
        if cb.state != CmdBufState::Recording || cb.in_render_pass || cb.cmd_count >= MAX_CMDS_PER_BUF {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        cb.in_render_pass = true;
        cb.active_render_pass = render_pass;
        cb.active_framebuffer = framebuffer;
        cb.cmds[cb.cmd_count] = RecordedCmd::BeginRenderPass {
            render_pass,
            framebuffer,
            clear_color_bits: clear_bits,
            has_clear_color,
        };
        cb.cmd_count += 1;
        VK_SUCCESS
    }

    pub fn cmd_bind_vertex_buffers(
        &mut self,
        cmd: *mut c_void,
        first_binding: u32,
        binding_count: u32,
        buffers: *const u64,
        offsets: *const u64,
    ) -> VkResult {
        let Some(slot) = self.validate_cmd_buffer(cmd) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        if binding_count == 0 {
            return VK_SUCCESS;
        }
        if buffers.is_null()
            || (first_binding as usize).saturating_add(binding_count as usize)
                > MAX_BOUND_VERTEX_BUFFERS
        {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        let dev_slot = self.cmd_buffers[slot].device_slot;
        let mut buf_arr = [0u64; MAX_BOUND_VERTEX_BUFFERS];
        let mut off_arr = [0u64; MAX_BOUND_VERTEX_BUFFERS];
        for i in 0..(binding_count as usize) {
            let bh = unsafe { *buffers.add(i) };
            let Some((bslot, bgen)) = decode_nd_handle(bh, ND_KIND_BUFFER) else {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            };
            if bslot >= MAX_BUFFERS {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            }
            let b = &self.buffers[bslot];
            if !b.active || b.generation != bgen || b.device_slot != dev_slot {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            }
            buf_arr[i] = bh;
            off_arr[i] = if offsets.is_null() {
                0
            } else {
                unsafe { *offsets.add(i) }
            };
        }
        let cb = &mut self.cmd_buffers[slot];
        if cb.state != CmdBufState::Recording || cb.cmd_count >= MAX_CMDS_PER_BUF {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for i in 0..(binding_count as usize) {
            cb.bound_vertex_buffers[first_binding as usize + i] = buf_arr[i];
            cb.bound_vertex_offsets[first_binding as usize + i] = off_arr[i];
        }
        cb.cmds[cb.cmd_count] = RecordedCmd::BindVertexBuffers {
            first_binding,
            binding_count,
            buffers: buf_arr,
            offsets: off_arr,
        };
        cb.cmd_count += 1;
        VK_SUCCESS
    }

    pub fn cmd_draw(
        &mut self,
        cmd: *mut c_void,
        vertex_count: u32,
        instance_count: u32,
        first_vertex: u32,
        first_instance: u32,
    ) -> VkResult {
        let Some(slot) = self.validate_cmd_buffer(cmd) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        let cb = &mut self.cmd_buffers[slot];
        if cb.state != CmdBufState::Recording || !cb.in_render_pass || cb.cmd_count >= MAX_CMDS_PER_BUF {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        cb.cmds[cb.cmd_count] = RecordedCmd::Draw {
            vertex_count,
            instance_count,
            first_vertex,
            first_instance,
        };
        cb.cmd_count += 1;
        VK_SUCCESS
    }

    pub fn cmd_end_render_pass(&mut self, cmd: *mut c_void) -> VkResult {
        let Some(slot) = self.validate_cmd_buffer(cmd) else {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        };
        let cb = &mut self.cmd_buffers[slot];
        if cb.state != CmdBufState::Recording || !cb.in_render_pass || cb.cmd_count >= MAX_CMDS_PER_BUF {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        cb.in_render_pass = false;
        cb.active_render_pass = 0;
        cb.active_framebuffer = 0;
        cb.cmds[cb.cmd_count] = RecordedCmd::EndRenderPass;
        cb.cmd_count += 1;
        VK_SUCCESS
    }

    pub fn create_fence(
        &mut self,
        device: *const c_void,
        flags: u32,
        out_fence: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_fence.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for slot in 0..MAX_FENCES {
            if !self.fences[slot].active {
                let generation = self.fences[slot].generation.wrapping_add(1).max(1);
                let f = &mut self.fences[slot];
                f.active = true;
                f.generation = generation;
                f.device_slot = dev_slot;
                f.signaled = (flags & VK_FENCE_CREATE_SIGNALED_BIT) != 0;
                unsafe {
                    *out_fence = encode_nd_handle(ND_KIND_FENCE, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn destroy_fence(&mut self, device: *const c_void, fence: u64) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        let Some((slot, generation)) = decode_nd_handle(fence, ND_KIND_FENCE) else {
            return;
        };
        if slot < MAX_FENCES {
            let f = &mut self.fences[slot];
            if f.active && f.generation == generation && f.device_slot == dev_slot {
                f.active = false;
            }
        }
    }

    pub fn get_fence_status(&self, device: *const c_void, fence: u64) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        let Some((slot, generation)) = decode_nd_handle(fence, ND_KIND_FENCE) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if slot >= MAX_FENCES {
            return VK_ERROR_DEVICE_LOST;
        }
        let f = &self.fences[slot];
        if !f.active || f.generation != generation || f.device_slot != dev_slot {
            return VK_ERROR_DEVICE_LOST;
        }
        if f.signaled {
            VK_SUCCESS
        } else {
            VK_NOT_READY
        }
    }

    pub fn reset_fences(
        &mut self,
        device: *const c_void,
        count: u32,
        fences: *const u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if fences.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for i in 0..(count as usize) {
            let h = unsafe { *fences.add(i) };
            let Some((slot, generation)) = decode_nd_handle(h, ND_KIND_FENCE) else {
                return VK_ERROR_DEVICE_LOST;
            };
            if slot >= MAX_FENCES {
                return VK_ERROR_DEVICE_LOST;
            }
            let f = &mut self.fences[slot];
            if !f.active || f.generation != generation || f.device_slot != dev_slot {
                return VK_ERROR_DEVICE_LOST;
            }
            f.signaled = false;
        }
        VK_SUCCESS
    }

    pub fn wait_for_fences(
        &self,
        device: *const c_void,
        count: u32,
        fences: *const u64,
        wait_all: u32,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if fences.is_null() || count == 0 {
            return VK_SUCCESS;
        }
        let mut any_signaled = false;
        let mut all_signaled = true;
        for i in 0..(count as usize) {
            let h = unsafe { *fences.add(i) };
            let Some((slot, generation)) = decode_nd_handle(h, ND_KIND_FENCE) else {
                return VK_ERROR_DEVICE_LOST;
            };
            if slot >= MAX_FENCES {
                return VK_ERROR_DEVICE_LOST;
            }
            let f = &self.fences[slot];
            if !f.active || f.generation != generation || f.device_slot != dev_slot {
                return VK_ERROR_DEVICE_LOST;
            }
            if f.signaled {
                any_signaled = true;
            } else {
                all_signaled = false;
            }
        }
        if (wait_all != 0 && all_signaled) || (wait_all == 0 && any_signaled) {
            VK_SUCCESS
        } else {
            VK_NOT_READY
        }
    }

    pub fn create_semaphore(&mut self, device: *const c_void, out_sem: *mut u64) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_sem.is_null() {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        for slot in 0..MAX_SEMAPHORES {
            if !self.semaphores[slot].active {
                let generation = self.semaphores[slot].generation.wrapping_add(1).max(1);
                let s = &mut self.semaphores[slot];
                s.active = true;
                s.generation = generation;
                s.device_slot = dev_slot;
                s.signaled = false;
                unsafe {
                    *out_sem = encode_nd_handle(ND_KIND_SEMAPHORE, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn destroy_semaphore(&mut self, device: *const c_void, sem: u64) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        let Some((slot, generation)) = decode_nd_handle(sem, ND_KIND_SEMAPHORE) else {
            return;
        };
        if slot < MAX_SEMAPHORES {
            let s = &mut self.semaphores[slot];
            if s.active && s.generation == generation && s.device_slot == dev_slot {
                s.active = false;
            }
        }
    }

    fn execute_buffer_copy(
        &mut self,
        dev_slot: usize,
        src_buffer: u64,
        dst_buffer: u64,
        src_offset: u64,
        dst_offset: u64,
        size: u64,
    ) {
        let Some((sbslot, sbgen)) = decode_nd_handle(src_buffer, ND_KIND_BUFFER) else {
            return;
        };
        let Some((dbslot, dbgen)) = decode_nd_handle(dst_buffer, ND_KIND_BUFFER) else {
            return;
        };
        if sbslot >= MAX_BUFFERS || dbslot >= MAX_BUFFERS {
            return;
        }
        let sb = self.buffers[sbslot];
        let db = self.buffers[dbslot];
        if !sb.active
            || sb.generation != sbgen
            || sb.device_slot != dev_slot
            || !db.active
            || db.generation != dbgen
            || db.device_slot != dev_slot
        {
            return;
        }
        let Some((smslot, smgen)) = decode_nd_handle(sb.mem_handle, ND_KIND_MEMORY) else {
            return;
        };
        let Some((dmslot, dmgen)) = decode_nd_handle(db.mem_handle, ND_KIND_MEMORY) else {
            return;
        };
        if smslot >= MAX_MEMORIES || dmslot >= MAX_MEMORIES {
            return;
        }
        let sm = self.memories[smslot];
        let dm = self.memories[dmslot];
        if !sm.active
            || sm.generation != smgen
            || !dm.active
            || dm.generation != dmgen
        {
            return;
        }

        let src_off = sb.mem_offset.saturating_add(src_offset) as usize;
        let dst_off = db.mem_offset.saturating_add(dst_offset) as usize;
        let copy_len = size as usize;

        let (src_ptr, src_cap) = if !sm.external_ptr.is_null() {
            (sm.external_ptr as *const u8, sm.external_cap)
        } else {
            (self.arena[smslot].as_ptr(), ARENA_SLOT_BYTES)
        };
        let (dst_ptr, dst_cap) = if !dm.external_ptr.is_null() {
            (dm.external_ptr, dm.external_cap)
        } else {
            (self.arena[dmslot].as_mut_ptr(), ARENA_SLOT_BYTES)
        };

        if src_off.saturating_add(copy_len) <= src_cap
            && dst_off.saturating_add(copy_len) <= dst_cap
        {
            unsafe {
                core::ptr::copy(src_ptr.add(src_off), dst_ptr.add(dst_off), copy_len);
            }
        }
    }

    fn resolve_framebuffer_target(
        &mut self,
        dev_slot: usize,
        framebuffer: u64,
    ) -> Option<(*mut u8, usize, u32, u32, u32)> {
        let (fbslot, fbgen) = decode_nd_handle(framebuffer, ND_KIND_FRAMEBUFFER)?;
        if fbslot >= MAX_FRAMEBUFFERS {
            return None;
        }
        let fb = self.framebuffers[fbslot];
        if !fb.active || fb.generation != fbgen || fb.device_slot != dev_slot {
            return None;
        }
        let (vslot, vgen) = decode_nd_handle(fb.color_image_view, ND_KIND_IMAGE_VIEW)?;
        if vslot >= MAX_IMAGE_VIEWS {
            return None;
        }
        let iv = self.image_views[vslot];
        if !iv.active || iv.generation != vgen || iv.device_slot != dev_slot {
            return None;
        }
        let (islot, igen) = decode_nd_handle(iv.image_handle, ND_KIND_IMAGE)?;
        if islot >= MAX_IMAGES {
            return None;
        }
        let im = self.images[islot];
        if !im.active || im.generation != igen || im.device_slot != dev_slot {
            return None;
        }
        let (mslot, mgen) = decode_nd_handle(im.mem_handle, ND_KIND_MEMORY)?;
        if mslot >= MAX_MEMORIES {
            return None;
        }
        let m = self.memories[mslot];
        if !m.active || m.generation != mgen || m.device_slot != dev_slot {
            return None;
        }
        let (base_ptr, cap) = if !m.external_ptr.is_null() {
            (m.external_ptr, m.external_cap)
        } else {
            (self.arena[mslot].as_mut_ptr(), ARENA_SLOT_BYTES)
        };
        let off = im.mem_offset as usize;
        if off >= cap {
            return None;
        }
        let width = fb.width.min(im.extent.width);
        let height = fb.height.min(im.extent.height);
        let format = if iv.format != 0 { iv.format } else { im.format };
        Some((unsafe { base_ptr.add(off) }, cap - off, width, height, format))
    }

    fn execute_render_pass_clear(
        &mut self,
        dev_slot: usize,
        render_pass: u64,
        framebuffer: u64,
        clear_color_bits: [u32; 4],
        has_clear_color: bool,
    ) {
        let should_clear = if has_clear_color {
            true
        } else if let Some((rpslot, rpgen)) = decode_nd_handle(render_pass, ND_KIND_RENDER_PASS) {
            rpslot < MAX_RENDER_PASSES
                && self.render_passes[rpslot].active
                && self.render_passes[rpslot].generation == rpgen
                && self.render_passes[rpslot].load_op == VK_ATTACHMENT_LOAD_OP_CLEAR
        } else {
            false
        };
        if !should_clear {
            return;
        }
        let Some((ptr, len, width, height, format)) =
            self.resolve_framebuffer_target(dev_slot, framebuffer)
        else {
            return;
        };
        let rgba = [
            f32::from_bits(clear_color_bits[0]),
            f32::from_bits(clear_color_bits[1]),
            f32::from_bits(clear_color_bits[2]),
            f32::from_bits(clear_color_bits[3]),
        ];
        let pixels = unsafe { core::slice::from_raw_parts_mut(ptr, len) };
        let _ = clear_rgba8_unorm(pixels, width, height, format, rgba);
    }

    fn execute_render_pass_draw(
        &mut self,
        dev_slot: usize,
        framebuffer: u64,
        vbuf: u64,
        voff: u64,
        vertex_count: u32,
        instance_count: u32,
        first_vertex: u32,
    ) {
        if vertex_count < 3 || instance_count == 0 || framebuffer == 0 {
            return;
        }
        // Optional vertex buffer read into alignment-safe stack array
        let mut stack_verts = [RasterVertex {
            x: 0.0,
            y: 0.0,
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        }; 64];
        let mut stack_vert_count = 0usize;

        if vbuf != 0 {
            if let Some((bslot, bgen)) = decode_nd_handle(vbuf, ND_KIND_BUFFER) {
                if bslot < MAX_BUFFERS {
                    let b = self.buffers[bslot];
                    if b.active && b.generation == bgen && b.device_slot == dev_slot {
                        if let Some((mslot, mgen)) = decode_nd_handle(b.mem_handle, ND_KIND_MEMORY) {
                            if mslot < MAX_MEMORIES {
                                let m = self.memories[mslot];
                                if m.active && m.generation == mgen && m.device_slot == dev_slot {
                                    let (vptr, vcap) = if !m.external_ptr.is_null() {
                                        (m.external_ptr as *const u8, m.external_cap)
                                    } else {
                                        (self.arena[mslot].as_ptr(), ARENA_SLOT_BYTES)
                                    };
                                    let off = b.mem_offset.saturating_add(voff) as usize;
                                    let stride = core::mem::size_of::<RasterVertex>();
                                    if off < vcap && stride > 0 {
                                        let avail = (vcap - off) / stride;
                                        let to_read = avail.min(stack_verts.len());
                                        for i in 0..to_read {
                                            stack_verts[i] = unsafe {
                                                core::ptr::read_unaligned(
                                                    vptr.add(off + i * stride) as *const RasterVertex,
                                                )
                                            };
                                        }
                                        stack_vert_count = to_read;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let Some((ptr, len, width, height, format)) =
            self.resolve_framebuffer_target(dev_slot, framebuffer)
        else {
            return;
        };
        let pixels = unsafe { core::slice::from_raw_parts_mut(ptr, len) };
        let verts_opt = if stack_vert_count > 0 {
            Some(&stack_verts[..stack_vert_count])
        } else {
            None
        };
        let _ = rasterize_draw_rgba8(
            pixels,
            width,
            height,
            format,
            vertex_count,
            first_vertex,
            verts_opt,
        );
    }

    pub fn collect_cmd_render_pass_memories(
        &self,
        queue: *const c_void,
        cmd_count: u32,
        cmd_buffers: *const *mut c_void,
        out_dev: &mut *const c_void,
        out_mems: &mut [u64],
    ) -> usize {
        let Some((dev_slot, _)) = self.validate_queue(queue) else {
            return 0;
        };
        *out_dev = (&self.devices[dev_slot].header as *const VkDispatchHeader) as *const c_void;
        if cmd_count == 0 || cmd_buffers.is_null() || out_mems.is_empty() {
            return 0;
        }
        let mut written = 0usize;
        for i in 0..(cmd_count as usize) {
            let cb_ptr = unsafe { *cmd_buffers.add(i) };
            let Some(cb_slot) = self.validate_cmd_buffer(cb_ptr) else {
                continue;
            };
            let n = self.cmd_buffers[cb_slot].cmd_count;
            let mut active_fb = 0u64;
            for c in &self.cmd_buffers[cb_slot].cmds[..n] {
                match *c {
                    RecordedCmd::BeginRenderPass {
                        render_pass,
                        framebuffer,
                        has_clear_color,
                        ..
                    } => {
                        active_fb = framebuffer;
                        let clears = if has_clear_color {
                            true
                        } else if let Some((rpslot, rpgen)) =
                            decode_nd_handle(render_pass, ND_KIND_RENDER_PASS)
                        {
                            rpslot < MAX_RENDER_PASSES
                                && self.render_passes[rpslot].active
                                && self.render_passes[rpslot].generation == rpgen
                                && self.render_passes[rpslot].load_op == VK_ATTACHMENT_LOAD_OP_CLEAR
                        } else {
                            false
                        };
                        if clears && active_fb != 0 && written < out_mems.len() {
                            if let Some((fbslot, fbgen)) =
                                decode_nd_handle(active_fb, ND_KIND_FRAMEBUFFER)
                            {
                                if fbslot < MAX_FRAMEBUFFERS
                                    && self.framebuffers[fbslot].active
                                    && self.framebuffers[fbslot].generation == fbgen
                                    && self.framebuffers[fbslot].device_slot == dev_slot
                                {
                                    if let Some((vslot, vgen)) = decode_nd_handle(
                                        self.framebuffers[fbslot].color_image_view,
                                        ND_KIND_IMAGE_VIEW,
                                    ) {
                                        if vslot < MAX_IMAGE_VIEWS
                                            && self.image_views[vslot].active
                                            && self.image_views[vslot].generation == vgen
                                        {
                                            if let Some((islot, igen)) = decode_nd_handle(
                                                self.image_views[vslot].image_handle,
                                                ND_KIND_IMAGE,
                                            ) {
                                                if islot < MAX_IMAGES
                                                    && self.images[islot].active
                                                    && self.images[islot].generation == igen
                                                {
                                                    let mh = self.images[islot].mem_handle;
                                                    if mh != 0
                                                        && !out_mems[..written].contains(&mh)
                                                    {
                                                        out_mems[written] = mh;
                                                        written += 1;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    RecordedCmd::Draw { .. } => {
                        if active_fb != 0 && written < out_mems.len() {
                            if let Some((fbslot, fbgen)) =
                                decode_nd_handle(active_fb, ND_KIND_FRAMEBUFFER)
                            {
                                if fbslot < MAX_FRAMEBUFFERS
                                    && self.framebuffers[fbslot].active
                                    && self.framebuffers[fbslot].generation == fbgen
                                    && self.framebuffers[fbslot].device_slot == dev_slot
                                {
                                    if let Some((vslot, vgen)) = decode_nd_handle(
                                        self.framebuffers[fbslot].color_image_view,
                                        ND_KIND_IMAGE_VIEW,
                                    ) {
                                        if vslot < MAX_IMAGE_VIEWS
                                            && self.image_views[vslot].active
                                            && self.image_views[vslot].generation == vgen
                                        {
                                            if let Some((islot, igen)) = decode_nd_handle(
                                                self.image_views[vslot].image_handle,
                                                ND_KIND_IMAGE,
                                            ) {
                                                if islot < MAX_IMAGES
                                                    && self.images[islot].active
                                                    && self.images[islot].generation == igen
                                                {
                                                    let mh = self.images[islot].mem_handle;
                                                    if mh != 0
                                                        && !out_mems[..written].contains(&mh)
                                                    {
                                                        out_mems[written] = mh;
                                                        written += 1;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    RecordedCmd::EndRenderPass => {
                        active_fb = 0;
                    }
                    _ => {}
                }
            }
        }
        written
    }

    pub fn queue_submit_batch(
        &mut self,
        queue: *mut c_void,
        cmd_count: u32,
        cmd_buffers: *const *mut c_void,
        signal_sem_count: u32,
        signal_sems: *const u64,
        fence: u64,
    ) -> VkResult {
        let Some((dev_slot, _q_idx)) = self.validate_queue(queue) else {
            return VK_ERROR_DEVICE_LOST;
        };

        if cmd_count > 0 {
            if cmd_buffers.is_null() {
                return VK_ERROR_OUT_OF_HOST_MEMORY;
            }
            for i in 0..(cmd_count as usize) {
                let cb_ptr = unsafe { *cmd_buffers.add(i) };
                let Some(cb_slot) = self.validate_cmd_buffer(cb_ptr) else {
                    return VK_ERROR_DEVICE_LOST;
                };
                if self.cmd_buffers[cb_slot].device_slot != dev_slot
                    || self.cmd_buffers[cb_slot].state != CmdBufState::Executable
                {
                    return VK_ERROR_DEVICE_LOST;
                }
                let n = self.cmd_buffers[cb_slot].cmd_count;
                let cmds_copy = self.cmd_buffers[cb_slot].cmds;
                let mut exec_framebuffer = 0u64;
                let mut exec_vbufs = [0u64; MAX_BOUND_VERTEX_BUFFERS];
                let mut exec_voffs = [0u64; MAX_BOUND_VERTEX_BUFFERS];
                for c in &cmds_copy[..n] {
                    match *c {
                        RecordedCmd::Dispatch { .. } => {
                            self.devices[dev_slot].dispatch_count += 1;
                        }
                        RecordedCmd::CopyBuffer {
                            src_buffer,
                            dst_buffer,
                            src_offset,
                            dst_offset,
                            size,
                        } => {
                            self.execute_buffer_copy(
                                dev_slot,
                                src_buffer,
                                dst_buffer,
                                src_offset,
                                dst_offset,
                                size,
                            );
                            self.devices[dev_slot].copy_count += 1;
                        }
                        RecordedCmd::BeginRenderPass {
                            render_pass,
                            framebuffer,
                            clear_color_bits,
                            has_clear_color,
                        } => {
                            exec_framebuffer = framebuffer;
                            self.devices[dev_slot].render_pass_count += 1;
                            self.execute_render_pass_clear(
                                dev_slot,
                                render_pass,
                                framebuffer,
                                clear_color_bits,
                                has_clear_color,
                            );
                        }
                        RecordedCmd::BindVertexBuffers {
                            first_binding,
                            binding_count,
                            buffers,
                            offsets,
                        } => {
                            for k in 0..(binding_count as usize) {
                                let idx = first_binding as usize + k;
                                if idx < MAX_BOUND_VERTEX_BUFFERS {
                                    exec_vbufs[idx] = buffers[k];
                                    exec_voffs[idx] = offsets[k];
                                }
                            }
                        }
                        RecordedCmd::Draw {
                            vertex_count,
                            instance_count,
                            first_vertex,
                            ..
                        } => {
                            self.devices[dev_slot].draw_count += 1;
                            self.execute_render_pass_draw(
                                dev_slot,
                                exec_framebuffer,
                                exec_vbufs[0],
                                exec_voffs[0],
                                vertex_count,
                                instance_count,
                                first_vertex,
                            );
                        }
                        RecordedCmd::EndRenderPass => {
                            exec_framebuffer = 0;
                        }
                        RecordedCmd::BindPipeline { .. }
                        | RecordedCmd::BindDescriptorSets { .. }
                        | RecordedCmd::PushConstants { .. }
                        | RecordedCmd::None => {}
                    }
                }
            }
        }

        if signal_sem_count > 0 && !signal_sems.is_null() {
            for i in 0..(signal_sem_count as usize) {
                let sh = unsafe { *signal_sems.add(i) };
                if let Some((sslot, sgen)) = decode_nd_handle(sh, ND_KIND_SEMAPHORE) {
                    if sslot < MAX_SEMAPHORES {
                        let s = &mut self.semaphores[sslot];
                        if s.active && s.generation == sgen && s.device_slot == dev_slot {
                            s.signaled = true;
                        }
                    }
                }
            }
        }

        if fence != 0 {
            let Some((fslot, fgen)) = decode_nd_handle(fence, ND_KIND_FENCE) else {
                return VK_ERROR_DEVICE_LOST;
            };
            if fslot >= MAX_FENCES {
                return VK_ERROR_DEVICE_LOST;
            }
            let f = &mut self.fences[fslot];
            if !f.active || f.generation != fgen || f.device_slot != dev_slot {
                return VK_ERROR_DEVICE_LOST;
            }
            f.signaled = true;
        }

        self.devices[dev_slot].submit_count += 1;
        VK_SUCCESS
    }

    pub fn queue_wait_idle(&self, queue: *const c_void) -> VkResult {
        if self.validate_queue(queue).is_none() {
            return VK_ERROR_DEVICE_LOST;
        }
        VK_SUCCESS
    }

    pub fn device_wait_idle(&self, device: *const c_void) -> VkResult {
        if self.validate_device(device).is_none() {
            return VK_ERROR_DEVICE_LOST;
        }
        VK_SUCCESS
    }

    pub fn device_stats(&self, device: *const c_void) -> Option<DeviceStats> {
        let slot = self.validate_device(device)?;
        let d = &self.devices[slot];
        Some(DeviceStats {
            submit_count: d.submit_count,
            dispatch_count: d.dispatch_count,
            copy_count: d.copy_count,
            draw_count: d.draw_count,
            render_pass_count: d.render_pass_count,
        })
    }
}

pub struct GlobalVkState {
    lock: AtomicBool,
    inner: UnsafeCell<VkState>,
}

unsafe impl Sync for GlobalVkState {}

impl GlobalVkState {
    pub const fn new() -> Self {
        Self {
            lock: AtomicBool::new(false),
            inner: UnsafeCell::new(VkState::new()),
        }
    }

    pub fn with_lock<R>(&self, f: impl FnOnce(&mut VkState) -> R) -> R {
        while self
            .lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        let res = f(unsafe { &mut *self.inner.get() });
        self.lock.store(false, Ordering::Release);
        res
    }
}

pub static GLOBAL_VK: GlobalVkState = GlobalVkState::new();
