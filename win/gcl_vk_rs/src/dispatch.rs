//! Vulkan ICD v5 procedure name dispatch table.

use core::ffi::c_void;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum VkProcId {
    // Global commands (resolvable with instance == NULL)
    GetInstanceProcAddr = 0,
    EnumerateInstanceVersion = 1,
    EnumerateInstanceExtensionProperties = 2,
    EnumerateInstanceLayerProperties = 3,
    CreateInstance = 4,

    // Instance commands
    DestroyInstance = 5,
    EnumeratePhysicalDevices = 6,

    // Physical device commands
    GetPhysicalDeviceProperties = 7,
    GetPhysicalDeviceProperties2 = 8,
    GetPhysicalDeviceFeatures = 9,
    GetPhysicalDeviceFeatures2 = 10,
    GetPhysicalDeviceMemoryProperties = 11,
    GetPhysicalDeviceMemoryProperties2 = 12,
    GetPhysicalDeviceQueueFamilyProperties = 13,
    GetPhysicalDeviceQueueFamilyProperties2 = 14,
    EnumerateDeviceExtensionProperties = 15,
    CreateDevice = 16,

    // Device / Queue / Memory / Resource / Pipeline / Command / Sync commands
    GetDeviceProcAddr = 17,
    DestroyDevice = 18,
    GetDeviceQueue = 19,
    AllocateMemory = 20,
    FreeMemory = 21,
    MapMemory = 22,
    UnmapMemory = 23,
    CreateBuffer = 24,
    DestroyBuffer = 25,
    GetBufferMemoryRequirements = 26,
    BindBufferMemory = 27,
    CreateImage = 28,
    DestroyImage = 29,
    GetImageMemoryRequirements = 30,
    BindImageMemory = 31,
    CreateShaderModule = 32,
    DestroyShaderModule = 33,
    CreatePipelineLayout = 34,
    DestroyPipelineLayout = 35,
    CreateComputePipelines = 36,
    DestroyPipeline = 37,
    CreateCommandPool = 38,
    DestroyCommandPool = 39,
    AllocateCommandBuffers = 40,
    FreeCommandBuffers = 41,
    BeginCommandBuffer = 42,
    EndCommandBuffer = 43,
    CmdBindPipeline = 44,
    CmdDispatch = 45,
    CmdCopyBuffer = 46,
    CreateFence = 47,
    DestroyFence = 48,
    GetFenceStatus = 49,
    WaitForFences = 50,
    ResetFences = 51,
    CreateSemaphore = 52,
    DestroySemaphore = 53,
    QueueSubmit = 54,
    QueueWaitIdle = 55,
    DeviceWaitIdle = 56,

    // WSI (VK_KHR_surface, VK_KHR_win32_surface, VK_KHR_swapchain)
    CreateWin32SurfaceKHR = 57,
    DestroySurfaceKHR = 58,
    GetPhysicalDeviceSurfaceSupportKHR = 59,
    GetPhysicalDeviceSurfaceCapabilitiesKHR = 60,
    GetPhysicalDeviceSurfaceFormatsKHR = 61,
    GetPhysicalDeviceSurfacePresentModesKHR = 62,
    CreateSwapchainKHR = 63,
    DestroySwapchainKHR = 64,
    GetSwapchainImagesKHR = 65,
    AcquireNextImageKHR = 66,
    QueuePresentKHR = 67,

    // External Memory Win32 (VK_KHR_external_memory_win32)
    GetMemoryWin32HandleKHR = 68,
    GetMemoryWin32HandlePropertiesKHR = 69,

    // Descriptor sets & compute resource binding
    CreateDescriptorSetLayout = 70,
    DestroyDescriptorSetLayout = 71,
    CreateDescriptorPool = 72,
    DestroyDescriptorPool = 73,
    AllocateDescriptorSets = 74,
    UpdateDescriptorSets = 75,
    CmdBindDescriptorSets = 76,
    CmdPushConstants = 77,

    // Graphics render pass, image view, framebuffer & draw commands
    CreateImageView = 78,
    DestroyImageView = 79,
    CreateRenderPass = 80,
    DestroyRenderPass = 81,
    CreateFramebuffer = 82,
    DestroyFramebuffer = 83,
    CreateGraphicsPipelines = 84,
    CmdBeginRenderPass = 85,
    CmdBindVertexBuffers = 86,
    CmdDraw = 87,
    CmdEndRenderPass = 88,

    // Ray-Tracing & Acceleration Structures (VK_KHR_acceleration_structure / VK_KHR_ray_tracing_pipeline)
    GetAccelerationStructureBuildSizesKHR = 89,
    CreateAccelerationStructureKHR = 90,
    DestroyAccelerationStructureKHR = 91,
    GetAccelerationStructureDeviceAddressKHR = 92,
    BuildAccelerationStructuresKHR = 93,
    CmdBuildAccelerationStructuresKHR = 94,
    CmdTraceRaysKHR = 95,
    GclVkTraceRayTestKHR = 96,
    GclVkGetRtStats = 97,
    GclVkRayQueryBatchKHR = 98,
}

pub const VK_PROC_COUNT: usize = 99;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ProcScope {
    Global,
    Instance,
    PhysicalDevice,
    Device,
}

pub struct ProcEntry {
    pub name: &'static [u8],
    pub id: VkProcId,
    pub scope: ProcScope,
}

pub const ALL_PROCS: [ProcEntry; VK_PROC_COUNT] = [
    ProcEntry { name: b"vkGetInstanceProcAddr", id: VkProcId::GetInstanceProcAddr, scope: ProcScope::Global },
    ProcEntry { name: b"vkEnumerateInstanceVersion", id: VkProcId::EnumerateInstanceVersion, scope: ProcScope::Global },
    ProcEntry { name: b"vkEnumerateInstanceExtensionProperties", id: VkProcId::EnumerateInstanceExtensionProperties, scope: ProcScope::Global },
    ProcEntry { name: b"vkEnumerateInstanceLayerProperties", id: VkProcId::EnumerateInstanceLayerProperties, scope: ProcScope::Global },
    ProcEntry { name: b"vkCreateInstance", id: VkProcId::CreateInstance, scope: ProcScope::Global },

    ProcEntry { name: b"vkDestroyInstance", id: VkProcId::DestroyInstance, scope: ProcScope::Instance },
    ProcEntry { name: b"vkEnumeratePhysicalDevices", id: VkProcId::EnumeratePhysicalDevices, scope: ProcScope::Instance },

    ProcEntry { name: b"vkGetPhysicalDeviceProperties", id: VkProcId::GetPhysicalDeviceProperties, scope: ProcScope::PhysicalDevice },
    ProcEntry { name: b"vkGetPhysicalDeviceProperties2", id: VkProcId::GetPhysicalDeviceProperties2, scope: ProcScope::PhysicalDevice },
    ProcEntry { name: b"vkGetPhysicalDeviceFeatures", id: VkProcId::GetPhysicalDeviceFeatures, scope: ProcScope::PhysicalDevice },
    ProcEntry { name: b"vkGetPhysicalDeviceFeatures2", id: VkProcId::GetPhysicalDeviceFeatures2, scope: ProcScope::PhysicalDevice },
    ProcEntry { name: b"vkGetPhysicalDeviceMemoryProperties", id: VkProcId::GetPhysicalDeviceMemoryProperties, scope: ProcScope::PhysicalDevice },
    ProcEntry { name: b"vkGetPhysicalDeviceMemoryProperties2", id: VkProcId::GetPhysicalDeviceMemoryProperties2, scope: ProcScope::PhysicalDevice },
    ProcEntry { name: b"vkGetPhysicalDeviceQueueFamilyProperties", id: VkProcId::GetPhysicalDeviceQueueFamilyProperties, scope: ProcScope::PhysicalDevice },
    ProcEntry { name: b"vkGetPhysicalDeviceQueueFamilyProperties2", id: VkProcId::GetPhysicalDeviceQueueFamilyProperties2, scope: ProcScope::PhysicalDevice },
    ProcEntry { name: b"vkEnumerateDeviceExtensionProperties", id: VkProcId::EnumerateDeviceExtensionProperties, scope: ProcScope::PhysicalDevice },
    ProcEntry { name: b"vkCreateDevice", id: VkProcId::CreateDevice, scope: ProcScope::PhysicalDevice },

    ProcEntry { name: b"vkGetDeviceProcAddr", id: VkProcId::GetDeviceProcAddr, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroyDevice", id: VkProcId::DestroyDevice, scope: ProcScope::Device },
    ProcEntry { name: b"vkGetDeviceQueue", id: VkProcId::GetDeviceQueue, scope: ProcScope::Device },
    ProcEntry { name: b"vkAllocateMemory", id: VkProcId::AllocateMemory, scope: ProcScope::Device },
    ProcEntry { name: b"vkFreeMemory", id: VkProcId::FreeMemory, scope: ProcScope::Device },
    ProcEntry { name: b"vkMapMemory", id: VkProcId::MapMemory, scope: ProcScope::Device },
    ProcEntry { name: b"vkUnmapMemory", id: VkProcId::UnmapMemory, scope: ProcScope::Device },
    ProcEntry { name: b"vkCreateBuffer", id: VkProcId::CreateBuffer, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroyBuffer", id: VkProcId::DestroyBuffer, scope: ProcScope::Device },
    ProcEntry { name: b"vkGetBufferMemoryRequirements", id: VkProcId::GetBufferMemoryRequirements, scope: ProcScope::Device },
    ProcEntry { name: b"vkBindBufferMemory", id: VkProcId::BindBufferMemory, scope: ProcScope::Device },
    ProcEntry { name: b"vkCreateImage", id: VkProcId::CreateImage, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroyImage", id: VkProcId::DestroyImage, scope: ProcScope::Device },
    ProcEntry { name: b"vkGetImageMemoryRequirements", id: VkProcId::GetImageMemoryRequirements, scope: ProcScope::Device },
    ProcEntry { name: b"vkBindImageMemory", id: VkProcId::BindImageMemory, scope: ProcScope::Device },
    ProcEntry { name: b"vkCreateShaderModule", id: VkProcId::CreateShaderModule, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroyShaderModule", id: VkProcId::DestroyShaderModule, scope: ProcScope::Device },
    ProcEntry { name: b"vkCreatePipelineLayout", id: VkProcId::CreatePipelineLayout, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroyPipelineLayout", id: VkProcId::DestroyPipelineLayout, scope: ProcScope::Device },
    ProcEntry { name: b"vkCreateComputePipelines", id: VkProcId::CreateComputePipelines, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroyPipeline", id: VkProcId::DestroyPipeline, scope: ProcScope::Device },
    ProcEntry { name: b"vkCreateCommandPool", id: VkProcId::CreateCommandPool, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroyCommandPool", id: VkProcId::DestroyCommandPool, scope: ProcScope::Device },
    ProcEntry { name: b"vkAllocateCommandBuffers", id: VkProcId::AllocateCommandBuffers, scope: ProcScope::Device },
    ProcEntry { name: b"vkFreeCommandBuffers", id: VkProcId::FreeCommandBuffers, scope: ProcScope::Device },
    ProcEntry { name: b"vkBeginCommandBuffer", id: VkProcId::BeginCommandBuffer, scope: ProcScope::Device },
    ProcEntry { name: b"vkEndCommandBuffer", id: VkProcId::EndCommandBuffer, scope: ProcScope::Device },
    ProcEntry { name: b"vkCmdBindPipeline", id: VkProcId::CmdBindPipeline, scope: ProcScope::Device },
    ProcEntry { name: b"vkCmdDispatch", id: VkProcId::CmdDispatch, scope: ProcScope::Device },
    ProcEntry { name: b"vkCmdCopyBuffer", id: VkProcId::CmdCopyBuffer, scope: ProcScope::Device },
    ProcEntry { name: b"vkCreateFence", id: VkProcId::CreateFence, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroyFence", id: VkProcId::DestroyFence, scope: ProcScope::Device },
    ProcEntry { name: b"vkGetFenceStatus", id: VkProcId::GetFenceStatus, scope: ProcScope::Device },
    ProcEntry { name: b"vkWaitForFences", id: VkProcId::WaitForFences, scope: ProcScope::Device },
    ProcEntry { name: b"vkResetFences", id: VkProcId::ResetFences, scope: ProcScope::Device },
    ProcEntry { name: b"vkCreateSemaphore", id: VkProcId::CreateSemaphore, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroySemaphore", id: VkProcId::DestroySemaphore, scope: ProcScope::Device },
    ProcEntry { name: b"vkQueueSubmit", id: VkProcId::QueueSubmit, scope: ProcScope::Device },
    ProcEntry { name: b"vkQueueWaitIdle", id: VkProcId::QueueWaitIdle, scope: ProcScope::Device },
    ProcEntry { name: b"vkDeviceWaitIdle", id: VkProcId::DeviceWaitIdle, scope: ProcScope::Device },

    // WSI
    ProcEntry { name: b"vkCreateWin32SurfaceKHR", id: VkProcId::CreateWin32SurfaceKHR, scope: ProcScope::Instance },
    ProcEntry { name: b"vkDestroySurfaceKHR", id: VkProcId::DestroySurfaceKHR, scope: ProcScope::Instance },
    ProcEntry { name: b"vkGetPhysicalDeviceSurfaceSupportKHR", id: VkProcId::GetPhysicalDeviceSurfaceSupportKHR, scope: ProcScope::PhysicalDevice },
    ProcEntry { name: b"vkGetPhysicalDeviceSurfaceCapabilitiesKHR", id: VkProcId::GetPhysicalDeviceSurfaceCapabilitiesKHR, scope: ProcScope::PhysicalDevice },
    ProcEntry { name: b"vkGetPhysicalDeviceSurfaceFormatsKHR", id: VkProcId::GetPhysicalDeviceSurfaceFormatsKHR, scope: ProcScope::PhysicalDevice },
    ProcEntry { name: b"vkGetPhysicalDeviceSurfacePresentModesKHR", id: VkProcId::GetPhysicalDeviceSurfacePresentModesKHR, scope: ProcScope::PhysicalDevice },
    ProcEntry { name: b"vkCreateSwapchainKHR", id: VkProcId::CreateSwapchainKHR, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroySwapchainKHR", id: VkProcId::DestroySwapchainKHR, scope: ProcScope::Device },
    ProcEntry { name: b"vkGetSwapchainImagesKHR", id: VkProcId::GetSwapchainImagesKHR, scope: ProcScope::Device },
    ProcEntry { name: b"vkAcquireNextImageKHR", id: VkProcId::AcquireNextImageKHR, scope: ProcScope::Device },
    ProcEntry { name: b"vkQueuePresentKHR", id: VkProcId::QueuePresentKHR, scope: ProcScope::Device },

    // External Memory Win32
    ProcEntry { name: b"vkGetMemoryWin32HandleKHR", id: VkProcId::GetMemoryWin32HandleKHR, scope: ProcScope::Device },
    ProcEntry { name: b"vkGetMemoryWin32HandlePropertiesKHR", id: VkProcId::GetMemoryWin32HandlePropertiesKHR, scope: ProcScope::Device },

    // Descriptor sets
    ProcEntry { name: b"vkCreateDescriptorSetLayout", id: VkProcId::CreateDescriptorSetLayout, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroyDescriptorSetLayout", id: VkProcId::DestroyDescriptorSetLayout, scope: ProcScope::Device },
    ProcEntry { name: b"vkCreateDescriptorPool", id: VkProcId::CreateDescriptorPool, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroyDescriptorPool", id: VkProcId::DestroyDescriptorPool, scope: ProcScope::Device },
    ProcEntry { name: b"vkAllocateDescriptorSets", id: VkProcId::AllocateDescriptorSets, scope: ProcScope::Device },
    ProcEntry { name: b"vkUpdateDescriptorSets", id: VkProcId::UpdateDescriptorSets, scope: ProcScope::Device },
    ProcEntry { name: b"vkCmdBindDescriptorSets", id: VkProcId::CmdBindDescriptorSets, scope: ProcScope::Device },
    ProcEntry { name: b"vkCmdPushConstants", id: VkProcId::CmdPushConstants, scope: ProcScope::Device },

    // Graphics render pass, image view, framebuffer & draw commands
    ProcEntry { name: b"vkCreateImageView", id: VkProcId::CreateImageView, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroyImageView", id: VkProcId::DestroyImageView, scope: ProcScope::Device },
    ProcEntry { name: b"vkCreateRenderPass", id: VkProcId::CreateRenderPass, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroyRenderPass", id: VkProcId::DestroyRenderPass, scope: ProcScope::Device },
    ProcEntry { name: b"vkCreateFramebuffer", id: VkProcId::CreateFramebuffer, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroyFramebuffer", id: VkProcId::DestroyFramebuffer, scope: ProcScope::Device },
    ProcEntry { name: b"vkCreateGraphicsPipelines", id: VkProcId::CreateGraphicsPipelines, scope: ProcScope::Device },
    ProcEntry { name: b"vkCmdBeginRenderPass", id: VkProcId::CmdBeginRenderPass, scope: ProcScope::Device },
    ProcEntry { name: b"vkCmdBindVertexBuffers", id: VkProcId::CmdBindVertexBuffers, scope: ProcScope::Device },
    ProcEntry { name: b"vkCmdDraw", id: VkProcId::CmdDraw, scope: ProcScope::Device },
    ProcEntry { name: b"vkCmdEndRenderPass", id: VkProcId::CmdEndRenderPass, scope: ProcScope::Device },

    // Ray-Tracing & Acceleration Structures
    ProcEntry { name: b"vkGetAccelerationStructureBuildSizesKHR", id: VkProcId::GetAccelerationStructureBuildSizesKHR, scope: ProcScope::Device },
    ProcEntry { name: b"vkCreateAccelerationStructureKHR", id: VkProcId::CreateAccelerationStructureKHR, scope: ProcScope::Device },
    ProcEntry { name: b"vkDestroyAccelerationStructureKHR", id: VkProcId::DestroyAccelerationStructureKHR, scope: ProcScope::Device },
    ProcEntry { name: b"vkGetAccelerationStructureDeviceAddressKHR", id: VkProcId::GetAccelerationStructureDeviceAddressKHR, scope: ProcScope::Device },
    ProcEntry { name: b"vkBuildAccelerationStructuresKHR", id: VkProcId::BuildAccelerationStructuresKHR, scope: ProcScope::Device },
    ProcEntry { name: b"vkCmdBuildAccelerationStructuresKHR", id: VkProcId::CmdBuildAccelerationStructuresKHR, scope: ProcScope::Device },
    ProcEntry { name: b"vkCmdTraceRaysKHR", id: VkProcId::CmdTraceRaysKHR, scope: ProcScope::Device },
    ProcEntry { name: b"gclVkTraceRayTestKHR", id: VkProcId::GclVkTraceRayTestKHR, scope: ProcScope::Device },
    ProcEntry { name: b"gclVkGetRtStats", id: VkProcId::GclVkGetRtStats, scope: ProcScope::Device },
    ProcEntry { name: b"gclVkRayQueryBatchKHR", id: VkProcId::GclVkRayQueryBatchKHR, scope: ProcScope::Device },
];

pub fn lookup_instance_proc(has_instance: bool, name: &[u8]) -> Option<VkProcId> {
    for entry in &ALL_PROCS {
        if entry.name == name {
            if !has_instance && entry.scope != ProcScope::Global {
                return None;
            }
            return Some(entry.id);
        }
    }
    None
}

pub fn lookup_physical_device_proc(name: &[u8]) -> Option<VkProcId> {
    for entry in &ALL_PROCS {
        if entry.name == name && entry.scope == ProcScope::PhysicalDevice {
            return Some(entry.id);
        }
    }
    None
}

pub fn lookup_device_proc(name: &[u8]) -> Option<VkProcId> {
    for entry in &ALL_PROCS {
        if entry.name == name && entry.scope == ProcScope::Device {
            return Some(entry.id);
        }
    }
    None
}

pub fn resolve_from_table(id: Option<VkProcId>, table: &[*const c_void]) -> *const c_void {
    match id {
        Some(proc_id) => {
            let idx = proc_id as usize;
            if idx < table.len() {
                table[idx]
            } else {
                core::ptr::null()
            }
        }
        None => core::ptr::null(),
    }
}
