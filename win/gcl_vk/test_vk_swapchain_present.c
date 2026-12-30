/*
 * GCL6 Live Windowed 3D + Multi-Bounce Ray-Traced Swapchain Benchmark (Wave 53)
 *
 * Creates a real 640x360 Win32 HWND, VkWin32SurfaceKHR, and double-buffered
 * VkSwapchainKHR, renders 30 animated frames combining:
 *   1. GPU Ordered Short-Stack SAH-BVH2 multi-bounce ray tracer (vkCmdTraceRaysKHR)
 *      with animated occluder + orbiting reflective tetrahedron + shadow casting
 *   2. Rasterized 3D/HUD triangle overlay (vkCmdBeginRenderPass LOAD + vkCmdDraw)
 * presents every frame through vkQueuePresentKHR (VRAM -> BGRA8 top-down DIB -> HWND HDC),
 * captures frame #15 (from live HWND DC, or swapchain readback fallback in Session 0),
 * saves it to E:\gpu-compute-lab\win\gcl_vk\vk_swapchain_frame.bmp, validates pixels,
 * and reports real FPS + mean frame time.
 */

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>

#define VKAPI_CALL __stdcall
#define VK_SUCCESS 0
#define VK_FORMAT_R8G8B8A8_UNORM 37u
#define VK_COLOR_SPACE_SRGB_NONLINEAR_KHR 0u
#define VK_PRESENT_MODE_IMMEDIATE_KHR 0u
#define VK_DESCRIPTOR_TYPE_STORAGE_BUFFER 7u
#define VK_DESCRIPTOR_TYPE_ACCELERATION_STRUCTURE_KHR 1000150000u
#define VK_PIPELINE_BIND_POINT_GRAPHICS 0u
#define VK_PIPELINE_BIND_POINT_RAY_TRACING_KHR 1000165000u
#define VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET_ACCELERATION_STRUCTURE_KHR 1000150007u
#define VK_ATTACHMENT_LOAD_OP_LOAD 0u
#define VK_ATTACHMENT_STORE_OP_STORE 0u
#define VK_IMAGE_USAGE_TRANSFER_SRC_BIT 0x01u
#define VK_IMAGE_USAGE_TRANSFER_DST_BIT 0x02u
#define VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT 0x10u
#define VK_IMAGE_USAGE_STORAGE_BIT 0x08u

#define WIN_W 640u
#define WIN_H 360u
#define FRAME_COUNT 30u
#define CAPTURE_FRAME 15u
#define BMP_OUT_PATH "E:\\gpu-compute-lab\\win\\gcl_vk\\vk_swapchain_frame.bmp"

typedef int32_t  VkResult;
typedef uint32_t VkBool32;
typedef uint32_t VkFlags;
typedef uint64_t VkDeviceSize;
typedef uint64_t VkDeviceAddress;
typedef void*    VkInstance;
typedef void*    VkPhysicalDevice;
typedef void*    VkDevice;
typedef void*    VkQueue;
typedef void*    VkCommandBuffer;
typedef uint64_t VkDeviceMemory;
typedef uint64_t VkBuffer;
typedef uint64_t VkImage;
typedef uint64_t VkImageView;
typedef uint64_t VkRenderPass;
typedef uint64_t VkFramebuffer;
typedef uint64_t VkCommandPool;
typedef uint64_t VkFence;
typedef uint64_t VkSemaphore;
typedef uint64_t VkPipelineLayout;
typedef uint64_t VkDescriptorSetLayout;
typedef uint64_t VkDescriptorPool;
typedef uint64_t VkDescriptorSet;
typedef uint64_t VkSurfaceKHR;
typedef uint64_t VkSwapchainKHR;
typedef uint64_t VkAccelerationStructureKHR;
typedef uint64_t VkDeferredOperationKHR;

typedef struct { uint32_t width, height; } VkExtent2D;
typedef struct { int32_t x, y; } VkOffset2D;
typedef struct { VkOffset2D offset; VkExtent2D extent; } VkRect2D;

typedef struct {
    uint32_t sType; const void* pNext;
    const char* pApplicationName; uint32_t applicationVersion;
    const char* pEngineName; uint32_t engineVersion;
    uint32_t apiVersion;
} VkApplicationInfo;

typedef struct {
    uint32_t sType; const void* pNext; VkFlags flags;
    const VkApplicationInfo* pApplicationInfo;
    uint32_t enabledLayerCount; const char* const* ppEnabledLayerNames;
    uint32_t enabledExtensionCount; const char* const* ppEnabledExtensionNames;
} VkInstanceCreateInfo;

typedef struct {
    uint32_t sType; const void* pNext; VkFlags flags;
    uint32_t queueFamilyIndex; uint32_t queueCount;
    const float* pQueuePriorities;
} VkDeviceQueueCreateInfo;

typedef struct {
    uint32_t sType; const void* pNext; VkFlags flags;
    uint32_t queueCreateInfoCount; const VkDeviceQueueCreateInfo* pQueueCreateInfos;
    uint32_t enabledLayerCount; const char* const* ppEnabledLayerNames;
    uint32_t enabledExtensionCount; const char* const* ppEnabledExtensionNames;
    const void* pEnabledFeatures;
} VkDeviceCreateInfo;

typedef struct {
    uint32_t apiVersion, driverVersion, vendorID, deviceID, deviceType;
    char     deviceName[256];
    uint8_t  pipelineCacheUUID[16];
    uint8_t  limits_and_sparse[528];
} VkPhysicalDeviceProperties;

typedef struct {
    VkFlags  propertyFlags;
    uint32_t heapIndex;
} VkMemoryType;

typedef struct {
    VkDeviceSize size;
    VkFlags      flags;
} VkMemoryHeap;

typedef struct {
    uint32_t     memoryTypeCount;
    VkMemoryType memoryTypes[32];
    uint32_t     memoryHeapCount;
    VkMemoryHeap memoryHeaps[16];
} VkPhysicalDeviceMemoryProperties;

typedef struct {
    VkDeviceSize size;
    VkDeviceSize alignment;
    uint32_t     memoryTypeBits;
} VkMemoryRequirements;

typedef struct {
    uint32_t     sType; const void* pNext;
    VkDeviceSize allocationSize;
    uint32_t     memoryTypeIndex;
} VkMemoryAllocateInfo;

typedef struct {
    uint32_t     sType; const void* pNext; VkFlags flags;
    VkDeviceSize size; VkFlags usage; uint32_t sharingMode;
    uint32_t     queueFamilyIndexCount; const uint32_t* pQueueFamilyIndices;
} VkBufferCreateInfo;

typedef struct {
    VkDeviceSize srcOffset, dstOffset, size;
} VkBufferCopy;

typedef struct {
    uint32_t sType; const void* pNext; VkFlags flags;
    HINSTANCE hinstance; HWND hwnd;
} VkWin32SurfaceCreateInfoKHR;

typedef struct {
    uint32_t   minImageCount, maxImageCount;
    VkExtent2D currentExtent, minImageExtent, maxImageExtent;
    uint32_t   maxImageArrayLayers, supportedTransforms, currentTransform;
    uint32_t   supportedCompositeAlpha, supportedUsageFlags;
} VkSurfaceCapabilitiesKHR;

typedef struct {
    uint32_t   sType; const void* pNext; VkFlags flags;
    VkSurfaceKHR surface;
    uint32_t   minImageCount;
    uint32_t   imageFormat;
    uint32_t   imageColorSpace;
    VkExtent2D imageExtent;
    uint32_t   imageArrayLayers;
    VkFlags    imageUsage;
    uint32_t   imageSharingMode;
    uint32_t   queueFamilyIndexCount;
    const uint32_t* pQueueFamilyIndices;
    uint32_t   preTransform;
    uint32_t   compositeAlpha;
    uint32_t   presentMode;
    VkBool32   clipped;
    VkSwapchainKHR oldSwapchain;
} VkSwapchainCreateInfoKHR;

typedef struct {
    uint32_t              sType; const void* pNext;
    uint32_t              waitSemaphoreCount;
    const VkSemaphore*    pWaitSemaphores;
    uint32_t              swapchainCount;
    const VkSwapchainKHR* pSwapchains;
    const uint32_t*       pImageIndices;
    VkResult*             pResults;
} VkPresentInfoKHR;

typedef struct {
    uint32_t r, g, b, a;
} VkComponentMapping;

typedef struct {
    VkFlags  aspectMask;
    uint32_t baseMipLevel, levelCount;
    uint32_t baseArrayLayer, layerCount;
} VkImageSubresourceRange;

typedef struct {
    uint32_t sType; const void* pNext; VkFlags flags;
    VkImage  image;
    uint32_t viewType;
    uint32_t format;
    VkComponentMapping components;
    VkImageSubresourceRange subresourceRange;
} VkImageViewCreateInfo;

typedef struct {
    VkFlags  flags;
    uint32_t format, samples;
    uint32_t loadOp, storeOp;
    uint32_t stencilLoadOp, stencilStoreOp;
    uint32_t initialLayout, finalLayout;
} VkAttachmentDescription;

typedef struct {
    uint32_t attachment;
    uint32_t layout;
} VkAttachmentReference;

typedef struct {
    VkFlags  flags;
    uint32_t pipelineBindPoint;
    uint32_t inputAttachmentCount;
    const VkAttachmentReference* pInputAttachments;
    uint32_t colorAttachmentCount;
    const VkAttachmentReference* pColorAttachments;
    const VkAttachmentReference* pResolveAttachments;
    const VkAttachmentReference* pDepthStencilAttachment;
    uint32_t preserveAttachmentCount;
    const uint32_t* pPreserveAttachments;
} VkSubpassDescription;

typedef struct {
    uint32_t sType; const void* pNext; VkFlags flags;
    uint32_t attachmentCount;
    const VkAttachmentDescription* pAttachments;
    uint32_t subpassCount;
    const VkSubpassDescription* pSubpasses;
    uint32_t dependencyCount;
    const void* pDependencies;
} VkRenderPassCreateInfo;

typedef struct {
    uint32_t sType; const void* pNext; VkFlags flags;
    VkRenderPass renderPass;
    uint32_t attachmentCount;
    const VkImageView* pAttachments;
    uint32_t width, height, layers;
} VkFramebufferCreateInfo;

typedef struct {
    uint32_t sType; const void* pNext;
    VkRenderPass  renderPass;
    VkFramebuffer framebuffer;
    VkRect2D      renderArea;
    uint32_t      clearValueCount;
    const void*   pClearValues;
} VkRenderPassBeginInfo;

typedef struct {
    uint32_t sType; const void* pNext; VkFlags flags;
    uint32_t queueFamilyIndex;
} VkCommandPoolCreateInfo;

typedef struct {
    uint32_t sType; const void* pNext;
    VkCommandPool commandPool;
    uint32_t level, commandBufferCount;
} VkCommandBufferAllocateInfo;

typedef struct {
    uint32_t sType; const void* pNext; VkFlags flags;
    const void* pInheritanceInfo;
} VkCommandBufferBeginInfo;

typedef struct {
    uint32_t sType; const void* pNext;
    uint32_t waitSemaphoreCount;
    const VkSemaphore* pWaitSemaphores;
    const uint32_t* pWaitDstStageMask;
    uint32_t commandBufferCount;
    const VkCommandBuffer* pCommandBuffers;
    uint32_t signalSemaphoreCount;
    const VkSemaphore* pSignalSemaphores;
} VkSubmitInfo;

typedef struct {
    uint32_t sType; const void* pNext; VkFlags flags;
    uint32_t setLayoutCount; const VkDescriptorSetLayout* pSetLayouts;
    uint32_t pushConstantRangeCount; const void* pPushConstantRanges;
} VkPipelineLayoutCreateInfo;

typedef struct {
    uint32_t binding, descriptorType, descriptorCount;
    VkFlags  stageFlags;
    const void* pImmutableSamplers;
} VkDescriptorSetLayoutBinding;

typedef struct {
    uint32_t sType; const void* pNext; VkFlags flags;
    uint32_t bindingCount; const VkDescriptorSetLayoutBinding* pBindings;
} VkDescriptorSetLayoutCreateInfo;

typedef struct {
    uint32_t type, descriptorCount;
} VkDescriptorPoolSize;

typedef struct {
    uint32_t sType; const void* pNext; VkFlags flags;
    uint32_t maxSets; uint32_t poolSizeCount;
    const VkDescriptorPoolSize* pPoolSizes;
} VkDescriptorPoolCreateInfo;

typedef struct {
    uint32_t sType; const void* pNext;
    VkDescriptorPool descriptorPool;
    uint32_t descriptorSetCount;
    const VkDescriptorSetLayout* pSetLayouts;
} VkDescriptorSetAllocateInfo;

typedef struct {
    VkBuffer buffer; VkDeviceSize offset, range;
} VkDescriptorBufferInfo;

typedef struct {
    uint32_t sType; const void* pNext;
    VkDescriptorSet dstSet;
    uint32_t dstBinding, dstArrayElement, descriptorCount, descriptorType;
    const void* pImageInfo;
    const VkDescriptorBufferInfo* pBufferInfo;
    const void* pTexelBufferView;
} VkWriteDescriptorSet;

typedef struct {
    uint32_t sType; const void* pNext;
    uint32_t accelerationStructureCount;
    const VkAccelerationStructureKHR* pAccelerationStructures;
} VkWriteDescriptorSetAccelerationStructureKHR;

typedef union { VkDeviceAddress deviceAddress; const void* hostAddress; } VkDeviceOrHostAddressConstKHR;
typedef union { VkDeviceAddress deviceAddress; void* hostAddress; } VkDeviceOrHostAddressKHR;

typedef struct {
    uint32_t sType; const void* pNext;
    uint32_t vertexFormat;
    VkDeviceOrHostAddressConstKHR vertexData;
    VkDeviceSize vertexStride;
    uint32_t maxVertex;
    uint32_t indexType;
    VkDeviceOrHostAddressConstKHR indexData;
    VkDeviceOrHostAddressConstKHR transformData;
} VkAccelerationStructureGeometryTrianglesDataKHR;

typedef union {
    VkAccelerationStructureGeometryTrianglesDataKHR triangles;
    uint8_t pad[64];
} VkAccelerationStructureGeometryDataKHR;

typedef struct {
    uint32_t sType; const void* pNext;
    uint32_t geometryType;
    VkAccelerationStructureGeometryDataKHR geometry;
    VkFlags  flags;
} VkAccelerationStructureGeometryKHR;

typedef struct {
    uint32_t sType; const void* pNext;
    uint32_t type;
    VkFlags  flags;
    uint32_t mode;
    VkAccelerationStructureKHR srcAccelerationStructure;
    VkAccelerationStructureKHR dstAccelerationStructure;
    uint32_t geometryCount;
    const VkAccelerationStructureGeometryKHR* pGeometries;
    const VkAccelerationStructureGeometryKHR* const* ppGeometries;
    VkDeviceOrHostAddressKHR scratchData;
} VkAccelerationStructureBuildGeometryInfoKHR;

typedef struct {
    uint32_t primitiveCount, primitiveOffset, firstVertex, transformOffset;
} VkAccelerationStructureBuildRangeInfoKHR;

typedef struct {
    uint32_t sType; const void* pNext;
    VkDeviceSize accelerationStructureSize;
    VkDeviceSize updateScratchSize;
    VkDeviceSize buildScratchSize;
} VkAccelerationStructureBuildSizesInfoKHR;

typedef struct {
    uint32_t sType; const void* pNext;
    VkFlags  createFlags;
    VkBuffer buffer;
    VkDeviceSize offset, size;
    uint32_t type;
    VkDeviceAddress deviceAddress;
} VkAccelerationStructureCreateInfoKHR;

typedef struct {
    uint32_t sType; const void* pNext;
    VkAccelerationStructureKHR accelerationStructure;
} VkAccelerationStructureDeviceAddressInfoKHR;

typedef struct {
    VkDeviceAddress deviceAddress;
    VkDeviceSize stride, size;
} VkStridedDeviceAddressRegionKHR;

typedef struct {
    uint32_t cuda_active, vram_alloc_count, htod_count, dtod_count, dtoh_count, sync_count;
} GclVkCudaStats;

typedef struct {
    uint32_t gpu_rt_dispatches, cpu_rt_fallbacks, rays_traced, last_width, last_height, last_backend;
} GclVkRtStats;

typedef struct {
    float x, y, r, g, b, a;
} RasterVertex;

typedef void*    (VKAPI_CALL *PFN_gipa)(VkInstance, const char*);
typedef void*    (VKAPI_CALL *PFN_gdpa)(VkDevice, const char*);
typedef VkResult (VKAPI_CALL *PFN_neg)(uint32_t*);
typedef VkResult (VKAPI_CALL *PFN_createInst)(const VkInstanceCreateInfo*, const void*, VkInstance*);
typedef void     (VKAPI_CALL *PFN_destroyInst)(VkInstance, const void*);
typedef VkResult (VKAPI_CALL *PFN_enumPD)(VkInstance, uint32_t*, VkPhysicalDevice*);
typedef void     (VKAPI_CALL *PFN_getPDProps)(VkPhysicalDevice, VkPhysicalDeviceProperties*);
typedef void     (VKAPI_CALL *PFN_getPDMemProps)(VkPhysicalDevice, VkPhysicalDeviceMemoryProperties*);
typedef VkResult (VKAPI_CALL *PFN_createDev)(VkPhysicalDevice, const VkDeviceCreateInfo*, const void*, VkDevice*);
typedef void     (VKAPI_CALL *PFN_destroyDev)(VkDevice, const void*);
typedef void     (VKAPI_CALL *PFN_getQ)(VkDevice, uint32_t, uint32_t, VkQueue*);
typedef VkResult (VKAPI_CALL *PFN_createWin32Surf)(VkInstance, const VkWin32SurfaceCreateInfoKHR*, const void*, VkSurfaceKHR*);
typedef void     (VKAPI_CALL *PFN_destroySurf)(VkInstance, VkSurfaceKHR, const void*);
typedef VkResult (VKAPI_CALL *PFN_getSurfCaps)(VkPhysicalDevice, VkSurfaceKHR, VkSurfaceCapabilitiesKHR*);
typedef VkResult (VKAPI_CALL *PFN_createSC)(VkDevice, const VkSwapchainCreateInfoKHR*, const void*, VkSwapchainKHR*);
typedef void     (VKAPI_CALL *PFN_destroySC)(VkDevice, VkSwapchainKHR, const void*);
typedef VkResult (VKAPI_CALL *PFN_getSCImgs)(VkDevice, VkSwapchainKHR, uint32_t*, VkImage*);
typedef VkResult (VKAPI_CALL *PFN_acquireNext)(VkDevice, VkSwapchainKHR, uint64_t, VkSemaphore, VkFence, uint32_t*);
typedef VkResult (VKAPI_CALL *PFN_qPresent)(VkQueue, const VkPresentInfoKHR*);
typedef void     (VKAPI_CALL *PFN_getImgReq)(VkDevice, VkImage, VkMemoryRequirements*);
typedef VkResult (VKAPI_CALL *PFN_allocMem)(VkDevice, const VkMemoryAllocateInfo*, const void*, VkDeviceMemory*);
typedef void     (VKAPI_CALL *PFN_freeMem)(VkDevice, VkDeviceMemory, const void*);
typedef VkResult (VKAPI_CALL *PFN_mapMem)(VkDevice, VkDeviceMemory, VkDeviceSize, VkDeviceSize, VkFlags, void**);
typedef void     (VKAPI_CALL *PFN_unmapMem)(VkDevice, VkDeviceMemory);
typedef VkResult (VKAPI_CALL *PFN_bindImgMem)(VkDevice, VkImage, VkDeviceMemory, VkDeviceSize);
typedef VkResult (VKAPI_CALL *PFN_createBuf)(VkDevice, const VkBufferCreateInfo*, const void*, VkBuffer*);
typedef void     (VKAPI_CALL *PFN_destroyBuf)(VkDevice, VkBuffer, const void*);
typedef VkResult (VKAPI_CALL *PFN_bindBufMem)(VkDevice, VkBuffer, VkDeviceMemory, VkDeviceSize);
typedef VkResult (VKAPI_CALL *PFN_createIV)(VkDevice, const VkImageViewCreateInfo*, const void*, VkImageView*);
typedef void     (VKAPI_CALL *PFN_destroyIV)(VkDevice, VkImageView, const void*);
typedef VkResult (VKAPI_CALL *PFN_createRP)(VkDevice, const VkRenderPassCreateInfo*, const void*, VkRenderPass*);
typedef void     (VKAPI_CALL *PFN_destroyRP)(VkDevice, VkRenderPass, const void*);
typedef VkResult (VKAPI_CALL *PFN_createFB)(VkDevice, const VkFramebufferCreateInfo*, const void*, VkFramebuffer*);
typedef void     (VKAPI_CALL *PFN_destroyFB)(VkDevice, VkFramebuffer, const void*);
typedef VkResult (VKAPI_CALL *PFN_createCP)(VkDevice, const VkCommandPoolCreateInfo*, const void*, VkCommandPool*);
typedef void     (VKAPI_CALL *PFN_destroyCP)(VkDevice, VkCommandPool, const void*);
typedef VkResult (VKAPI_CALL *PFN_allocCB)(VkDevice, const VkCommandBufferAllocateInfo*, VkCommandBuffer*);
typedef VkResult (VKAPI_CALL *PFN_beginCB)(VkCommandBuffer, const VkCommandBufferBeginInfo*);
typedef VkResult (VKAPI_CALL *PFN_endCB)(VkCommandBuffer);
typedef void     (VKAPI_CALL *PFN_cmdCopyBuf)(VkCommandBuffer, VkBuffer, VkBuffer, uint32_t, const VkBufferCopy*);
typedef void     (VKAPI_CALL *PFN_cmdBeginRP)(VkCommandBuffer, const VkRenderPassBeginInfo*, uint32_t);
typedef void     (VKAPI_CALL *PFN_cmdBindVB)(VkCommandBuffer, uint32_t, uint32_t, const VkBuffer*, const VkDeviceSize*);
typedef void     (VKAPI_CALL *PFN_cmdDraw)(VkCommandBuffer, uint32_t, uint32_t, uint32_t, uint32_t);
typedef void     (VKAPI_CALL *PFN_cmdEndRP)(VkCommandBuffer);
typedef VkResult (VKAPI_CALL *PFN_qSubmit)(VkQueue, uint32_t, const VkSubmitInfo*, VkFence);
typedef VkResult (VKAPI_CALL *PFN_qWait)(VkQueue);
typedef VkResult (VKAPI_CALL *PFN_createPL)(VkDevice, const VkPipelineLayoutCreateInfo*, const void*, VkPipelineLayout*);
typedef void     (VKAPI_CALL *PFN_destroyPL)(VkDevice, VkPipelineLayout, const void*);
typedef VkResult (VKAPI_CALL *PFN_createDSL)(VkDevice, const VkDescriptorSetLayoutCreateInfo*, const void*, VkDescriptorSetLayout*);
typedef void     (VKAPI_CALL *PFN_destroyDSL)(VkDevice, VkDescriptorSetLayout, const void*);
typedef VkResult (VKAPI_CALL *PFN_createDPool)(VkDevice, const VkDescriptorPoolCreateInfo*, const void*, VkDescriptorPool*);
typedef void     (VKAPI_CALL *PFN_destroyDPool)(VkDevice, VkDescriptorPool, const void*);
typedef VkResult (VKAPI_CALL *PFN_allocDS)(VkDevice, const VkDescriptorSetAllocateInfo*, VkDescriptorSet*);
typedef void     (VKAPI_CALL *PFN_updateDS)(VkDevice, uint32_t, const VkWriteDescriptorSet*, uint32_t, const void*);
typedef void     (VKAPI_CALL *PFN_cmdBindDS)(VkCommandBuffer, uint32_t, VkPipelineLayout, uint32_t, uint32_t, const VkDescriptorSet*, uint32_t, const uint32_t*);
typedef void     (VKAPI_CALL *PFN_getAsSizes)(VkDevice, uint32_t, const VkAccelerationStructureBuildGeometryInfoKHR*, const uint32_t*, VkAccelerationStructureBuildSizesInfoKHR*);
typedef VkResult (VKAPI_CALL *PFN_createAs)(VkDevice, const VkAccelerationStructureCreateInfoKHR*, const void*, VkAccelerationStructureKHR*);
typedef void     (VKAPI_CALL *PFN_destroyAs)(VkDevice, VkAccelerationStructureKHR, const void*);
typedef VkDeviceAddress (VKAPI_CALL *PFN_getAsAddr)(VkDevice, const VkAccelerationStructureDeviceAddressInfoKHR*);
typedef VkResult (VKAPI_CALL *PFN_buildAs)(VkDevice, VkDeferredOperationKHR, uint32_t, const VkAccelerationStructureBuildGeometryInfoKHR*, const VkAccelerationStructureBuildRangeInfoKHR* const*);
typedef void     (VKAPI_CALL *PFN_cmdTraceRays)(VkCommandBuffer, const VkStridedDeviceAddressRegionKHR*, const VkStridedDeviceAddressRegionKHR*, const VkStridedDeviceAddressRegionKHR*, const VkStridedDeviceAddressRegionKHR*, uint32_t, uint32_t, uint32_t);
typedef void     (VKAPI_CALL *PFN_getCudaStats)(GclVkCudaStats*);
typedef void     (VKAPI_CALL *PFN_getRtStats)(GclVkRtStats*);

static int fail_msg(const char* msg) {
    fprintf(stderr, "FAIL: %s\n", msg);
    return 1;
}

static void pump_messages(void) {
    MSG msg;
    while (PeekMessageA(&msg, NULL, 0, 0, PM_REMOVE)) {
        TranslateMessage(&msg);
        DispatchMessageA(&msg);
    }
}

static int save_bmp_24(const char* path, const uint8_t* bgra_topdown, uint32_t w, uint32_t h) {
    uint32_t row_stride = ((w * 3u) + 3u) & ~3u;
    uint32_t img_bytes = row_stride * h;
    uint32_t file_size = 54u + img_bytes;

    uint8_t header[54];
    memset(header, 0, sizeof(header));
    header[0] = 'B';
    header[1] = 'M';
    memcpy(header + 2, &file_size, 4);
    uint32_t off_bits = 54u;
    memcpy(header + 10, &off_bits, 4);
    uint32_t bih_size = 40u;
    memcpy(header + 14, &bih_size, 4);
    int32_t bi_w = (int32_t)w;
    int32_t bi_h = (int32_t)h; /* bottom-up standard 24-bit BMP */
    memcpy(header + 18, &bi_w, 4);
    memcpy(header + 22, &bi_h, 4);
    uint16_t planes = 1u;
    uint16_t bpp = 24u;
    memcpy(header + 26, &planes, 2);
    memcpy(header + 28, &bpp, 2);
    memcpy(header + 34, &img_bytes, 4);

    FILE* fp = fopen(path, "wb");
    if (!fp) return 0;
    if (fwrite(header, 1, sizeof(header), fp) != sizeof(header)) {
        fclose(fp);
        return 0;
    }

    uint8_t* row = (uint8_t*)calloc(1, row_stride);
    if (!row) {
        fclose(fp);
        return 0;
    }
    int ok = 1;
    for (int32_t y = (int32_t)h - 1; y >= 0; --y) {
        const uint8_t* src = bgra_topdown + ((size_t)y * (size_t)w * 4u);
        for (uint32_t x = 0; x < w; ++x) {
            row[x * 3u + 0u] = src[x * 4u + 0u]; /* B */
            row[x * 3u + 1u] = src[x * 4u + 1u]; /* G */
            row[x * 3u + 2u] = src[x * 4u + 2u]; /* R */
        }
        if (fwrite(row, 1, row_stride, fp) != row_stride) {
            ok = 0;
            break;
        }
    }
    free(row);
    fclose(fp);
    return ok;
}

static uint32_t pick_mem_type(const VkPhysicalDeviceMemoryProperties* mp, VkFlags desired, VkFlags required) {
    for (uint32_t i = 0; i < mp->memoryTypeCount; ++i) {
        if ((mp->memoryTypes[i].propertyFlags & desired) == desired) return i;
    }
    for (uint32_t i = 0; i < mp->memoryTypeCount; ++i) {
        if ((mp->memoryTypes[i].propertyFlags & required) == required) return i;
    }
    return 0;
}

int main(void) {
    const char* cls_name = "GclVkSwapchainBenchWnd";
    HINSTANCE hinst = GetModuleHandleA(NULL);
    WNDCLASSA wc;
    memset(&wc, 0, sizeof(wc));
    wc.lpfnWndProc = DefWindowProcA;
    wc.hInstance = hinst;
    wc.lpszClassName = cls_name;
    wc.style = CS_OWNDC;
    if (!RegisterClassA(&wc)) return fail_msg("RegisterClassA failed");

    RECT wr = { 0, 0, (LONG)WIN_W, (LONG)WIN_H };
    DWORD style = WS_POPUP | WS_VISIBLE;
    AdjustWindowRect(&wr, style, FALSE);
    HWND hwnd = CreateWindowExA(
        0, cls_name, "GCL6 Vulkan 1.3 Live RT+Raster Swapchain",
        style, 64, 64, wr.right - wr.left, wr.bottom - wr.top,
        NULL, NULL, hinst, NULL
    );
    if (!hwnd) return fail_msg("CreateWindowExA failed");
    ShowWindow(hwnd, SW_SHOW);
    UpdateWindow(hwnd);
    pump_messages();

    HMODULE dll = LoadLibraryA("gcl_vk_icd.dll");
    if (!dll) return fail_msg("LoadLibraryA(gcl_vk_icd.dll) failed");

    PFN_neg  f_neg  = (PFN_neg)GetProcAddress(dll, "vk_icdNegotiateLoaderICDInterfaceVersion");
    PFN_gipa f_gipa = (PFN_gipa)GetProcAddress(dll, "vk_icdGetInstanceProcAddr");
    PFN_gdpa f_gdpa = (PFN_gdpa)GetProcAddress(dll, "vkGetDeviceProcAddr");
    PFN_getCudaStats f_cudaStats = (PFN_getCudaStats)GetProcAddress(dll, "gclVkGetCudaBackingStats");
    if (!f_neg || !f_gipa || !f_gdpa) return fail_msg("Missing core ICD exports");

    uint32_t icd_ver = 5u;
    if (f_neg(&icd_ver) != VK_SUCCESS) return fail_msg("ICD negotiate failed");

    PFN_createInst f_createInst = (PFN_createInst)f_gipa(NULL, "vkCreateInstance");
    if (!f_createInst) return fail_msg("vkCreateInstance lookup failed");

    const char* inst_exts[2] = { "VK_KHR_surface", "VK_KHR_win32_surface" };
    VkApplicationInfo app = { 0, NULL, "GclVkSwapchainBench", 1, "GCL6", 1, (1u << 22) | (3u << 12) };
    VkInstanceCreateInfo ici;
    memset(&ici, 0, sizeof(ici));
    ici.sType = 1u;
    ici.pApplicationInfo = &app;
    ici.enabledExtensionCount = 2u;
    ici.ppEnabledExtensionNames = inst_exts;

    VkInstance inst = NULL;
    if (f_createInst(&ici, NULL, &inst) != VK_SUCCESS || !inst) return fail_msg("vkCreateInstance failed");

    PFN_destroyInst     f_destroyInst     = (PFN_destroyInst)f_gipa(inst, "vkDestroyInstance");
    PFN_enumPD          f_enumPD          = (PFN_enumPD)f_gipa(inst, "vkEnumeratePhysicalDevices");
    PFN_getPDProps      f_getPDProps      = (PFN_getPDProps)f_gipa(inst, "vkGetPhysicalDeviceProperties");
    PFN_getPDMemProps   f_getPDMemProps   = (PFN_getPDMemProps)f_gipa(inst, "vkGetPhysicalDeviceMemoryProperties");
    PFN_createDev       f_createDev       = (PFN_createDev)f_gipa(inst, "vkCreateDevice");
    PFN_createWin32Surf f_createWin32Surf = (PFN_createWin32Surf)f_gipa(inst, "vkCreateWin32SurfaceKHR");
    PFN_destroySurf     f_destroySurf     = (PFN_destroySurf)f_gipa(inst, "vkDestroySurfaceKHR");
    PFN_getSurfCaps     f_getSurfCaps     = (PFN_getSurfCaps)f_gipa(inst, "vkGetPhysicalDeviceSurfaceCapabilitiesKHR");
    if (!f_enumPD || !f_getPDProps || !f_getPDMemProps || !f_createDev ||
        !f_createWin32Surf || !f_destroySurf || !f_getSurfCaps)
        return fail_msg("Instance proc lookup failed");

    uint32_t pd_count = 0;
    if (f_enumPD(inst, &pd_count, NULL) != VK_SUCCESS || pd_count == 0) return fail_msg("No physical devices");
    if (pd_count > 16u) pd_count = 16u;
    VkPhysicalDevice pds[16] = {0};
    VkResult enum_rc = f_enumPD(inst, &pd_count, pds);
    if ((enum_rc != VK_SUCCESS && enum_rc != 5 /* VK_INCOMPLETE */) || pd_count == 0 || !pds[0])
        return fail_msg("Enum physical device failed");
    VkPhysicalDevice pd = pds[0];

    VkPhysicalDeviceProperties props;
    memset(&props, 0, sizeof(props));
    f_getPDProps(pd, &props);
    VkPhysicalDeviceMemoryProperties mem_props;
    memset(&mem_props, 0, sizeof(mem_props));
    f_getPDMemProps(pd, &mem_props);

    GclVkCudaStats cstats;
    memset(&cstats, 0, sizeof(cstats));
    if (f_cudaStats) f_cudaStats(&cstats);
    printf("DEVICE: %s (vendor=0x%04X device=0x%04X cuda_active=%u)\n",
           props.deviceName, props.vendorID, props.deviceID, cstats.cuda_active);

    VkWin32SurfaceCreateInfoKHR sci;
    memset(&sci, 0, sizeof(sci));
    sci.sType = 1000009000u;
    sci.hinstance = hinst;
    sci.hwnd = hwnd;
    VkSurfaceKHR surf = 0;
    if (f_createWin32Surf(inst, &sci, NULL, &surf) != VK_SUCCESS || !surf)
        return fail_msg("vkCreateWin32SurfaceKHR failed");

    VkSurfaceCapabilitiesKHR caps;
    memset(&caps, 0, sizeof(caps));
    if (f_getSurfCaps(pd, surf, &caps) != VK_SUCCESS)
        return fail_msg("vkGetPhysicalDeviceSurfaceCapabilitiesKHR failed");
    printf("SURFACE_CAPS: currentExtent=%ux%u minImages=%u maxImages=%u\n",
           caps.currentExtent.width, caps.currentExtent.height, caps.minImageCount, caps.maxImageCount);
    if (caps.currentExtent.width != WIN_W || caps.currentExtent.height != WIN_H)
        return fail_msg("Live HWND GetClientRect extent mismatch in surface capabilities");

    float qprio = 1.0f;
    VkDeviceQueueCreateInfo qci = { 2u, NULL, 0, 0u, 1u, &qprio };
    const char* dev_exts[1] = { "VK_KHR_swapchain" };
    VkDeviceCreateInfo dci;
    memset(&dci, 0, sizeof(dci));
    dci.sType = 3u;
    dci.queueCreateInfoCount = 1u;
    dci.pQueueCreateInfos = &qci;
    dci.enabledExtensionCount = 1u;
    dci.ppEnabledExtensionNames = dev_exts;
    VkDevice dev = NULL;
    if (f_createDev(pd, &dci, NULL, &dev) != VK_SUCCESS || !dev)
        return fail_msg("vkCreateDevice failed");

    PFN_destroyDev    f_destroyDev    = (PFN_destroyDev)f_gdpa(dev, "vkDestroyDevice");
    PFN_getQ          f_getQ          = (PFN_getQ)f_gdpa(dev, "vkGetDeviceQueue");
    PFN_createSC      f_createSC      = (PFN_createSC)f_gdpa(dev, "vkCreateSwapchainKHR");
    PFN_destroySC     f_destroySC     = (PFN_destroySC)f_gdpa(dev, "vkDestroySwapchainKHR");
    PFN_getSCImgs     f_getSCImgs     = (PFN_getSCImgs)f_gdpa(dev, "vkGetSwapchainImagesKHR");
    PFN_acquireNext   f_acquireNext   = (PFN_acquireNext)f_gdpa(dev, "vkAcquireNextImageKHR");
    PFN_qPresent      f_qPresent      = (PFN_qPresent)f_gdpa(dev, "vkQueuePresentKHR");
    PFN_getImgReq     f_getImgReq     = (PFN_getImgReq)f_gdpa(dev, "vkGetImageMemoryRequirements");
    PFN_allocMem      f_allocMem      = (PFN_allocMem)f_gdpa(dev, "vkAllocateMemory");
    PFN_freeMem       f_freeMem       = (PFN_freeMem)f_gdpa(dev, "vkFreeMemory");
    PFN_mapMem        f_mapMem        = (PFN_mapMem)f_gdpa(dev, "vkMapMemory");
    PFN_unmapMem      f_unmapMem      = (PFN_unmapMem)f_gdpa(dev, "vkUnmapMemory");
    PFN_bindImgMem    f_bindImgMem    = (PFN_bindImgMem)f_gdpa(dev, "vkBindImageMemory");
    PFN_createBuf     f_createBuf     = (PFN_createBuf)f_gdpa(dev, "vkCreateBuffer");
    PFN_destroyBuf    f_destroyBuf    = (PFN_destroyBuf)f_gdpa(dev, "vkDestroyBuffer");
    PFN_bindBufMem    f_bindBufMem    = (PFN_bindBufMem)f_gdpa(dev, "vkBindBufferMemory");
    PFN_createIV      f_createIV      = (PFN_createIV)f_gdpa(dev, "vkCreateImageView");
    PFN_destroyIV     f_destroyIV     = (PFN_destroyIV)f_gdpa(dev, "vkDestroyImageView");
    PFN_createRP      f_createRP      = (PFN_createRP)f_gdpa(dev, "vkCreateRenderPass");
    PFN_destroyRP     f_destroyRP     = (PFN_destroyRP)f_gdpa(dev, "vkDestroyRenderPass");
    PFN_createFB      f_createFB      = (PFN_createFB)f_gdpa(dev, "vkCreateFramebuffer");
    PFN_destroyFB     f_destroyFB     = (PFN_destroyFB)f_gdpa(dev, "vkDestroyFramebuffer");
    PFN_createCP      f_createCP      = (PFN_createCP)f_gdpa(dev, "vkCreateCommandPool");
    PFN_destroyCP     f_destroyCP     = (PFN_destroyCP)f_gdpa(dev, "vkDestroyCommandPool");
    PFN_allocCB       f_allocCB       = (PFN_allocCB)f_gdpa(dev, "vkAllocateCommandBuffers");
    PFN_beginCB       f_beginCB       = (PFN_beginCB)f_gdpa(dev, "vkBeginCommandBuffer");
    PFN_endCB         f_endCB         = (PFN_endCB)f_gdpa(dev, "vkEndCommandBuffer");
    PFN_cmdCopyBuf    f_cmdCopyBuf    = (PFN_cmdCopyBuf)f_gdpa(dev, "vkCmdCopyBuffer");
    PFN_cmdBeginRP    f_cmdBeginRP    = (PFN_cmdBeginRP)f_gdpa(dev, "vkCmdBeginRenderPass");
    PFN_cmdBindVB     f_cmdBindVB     = (PFN_cmdBindVB)f_gdpa(dev, "vkCmdBindVertexBuffers");
    PFN_cmdDraw       f_cmdDraw       = (PFN_cmdDraw)f_gdpa(dev, "vkCmdDraw");
    PFN_cmdEndRP      f_cmdEndRP      = (PFN_cmdEndRP)f_gdpa(dev, "vkCmdEndRenderPass");
    PFN_qSubmit       f_qSubmit       = (PFN_qSubmit)f_gdpa(dev, "vkQueueSubmit");
    PFN_qWait         f_qWait         = (PFN_qWait)f_gdpa(dev, "vkQueueWaitIdle");
    PFN_createPL      f_createPL      = (PFN_createPL)f_gdpa(dev, "vkCreatePipelineLayout");
    PFN_destroyPL     f_destroyPL     = (PFN_destroyPL)f_gdpa(dev, "vkDestroyPipelineLayout");
    PFN_createDSL     f_createDSL     = (PFN_createDSL)f_gdpa(dev, "vkCreateDescriptorSetLayout");
    PFN_destroyDSL    f_destroyDSL    = (PFN_destroyDSL)f_gdpa(dev, "vkDestroyDescriptorSetLayout");
    PFN_createDPool   f_createDPool   = (PFN_createDPool)f_gdpa(dev, "vkCreateDescriptorPool");
    PFN_destroyDPool  f_destroyDPool  = (PFN_destroyDPool)f_gdpa(dev, "vkDestroyDescriptorPool");
    PFN_allocDS       f_allocDS       = (PFN_allocDS)f_gdpa(dev, "vkAllocateDescriptorSets");
    PFN_updateDS      f_updateDS      = (PFN_updateDS)f_gdpa(dev, "vkUpdateDescriptorSets");
    PFN_cmdBindDS     f_cmdBindDS     = (PFN_cmdBindDS)f_gdpa(dev, "vkCmdBindDescriptorSets");
    PFN_getAsSizes    f_getAsSizes    = (PFN_getAsSizes)f_gdpa(dev, "vkGetAccelerationStructureBuildSizesKHR");
    PFN_createAs      f_createAs      = (PFN_createAs)f_gdpa(dev, "vkCreateAccelerationStructureKHR");
    PFN_destroyAs     f_destroyAs     = (PFN_destroyAs)f_gdpa(dev, "vkDestroyAccelerationStructureKHR");
    PFN_getAsAddr     f_getAsAddr     = (PFN_getAsAddr)f_gdpa(dev, "vkGetAccelerationStructureDeviceAddressKHR");
    PFN_buildAs       f_buildAs       = (PFN_buildAs)f_gdpa(dev, "vkBuildAccelerationStructuresKHR");
    PFN_cmdTraceRays  f_cmdTraceRays  = (PFN_cmdTraceRays)f_gdpa(dev, "vkCmdTraceRaysKHR");
    PFN_getRtStats    f_getRtStats    = (PFN_getRtStats)f_gdpa(dev, "gclVkGetRtStats");

    if (!f_getQ || !f_createSC || !f_getSCImgs || !f_acquireNext || !f_qPresent ||
        !f_getImgReq || !f_allocMem || !f_mapMem || !f_unmapMem || !f_bindImgMem ||
        !f_createBuf || !f_bindBufMem || !f_createIV || !f_createRP || !f_createFB ||
        !f_createCP || !f_allocCB || !f_beginCB || !f_endCB || !f_cmdCopyBuf ||
        !f_cmdBeginRP || !f_cmdBindVB || !f_cmdDraw || !f_cmdEndRP ||
        !f_qSubmit || !f_qWait || !f_createPL || !f_createDSL || !f_createDPool ||
        !f_allocDS || !f_updateDS || !f_cmdBindDS || !f_getAsSizes || !f_createAs ||
        !f_getAsAddr || !f_buildAs || !f_cmdTraceRays || !f_getRtStats)
        return fail_msg("Device proc lookup failed");

    VkQueue queue = NULL;
    f_getQ(dev, 0u, 0u, &queue);
    if (!queue) return fail_msg("vkGetDeviceQueue returned NULL");

    VkSwapchainCreateInfoKHR scci;
    memset(&scci, 0, sizeof(scci));
    scci.sType = 1000001000u;
    scci.surface = surf;
    scci.minImageCount = 2u;
    scci.imageFormat = VK_FORMAT_R8G8B8A8_UNORM;
    scci.imageColorSpace = VK_COLOR_SPACE_SRGB_NONLINEAR_KHR;
    scci.imageExtent.width = WIN_W;
    scci.imageExtent.height = WIN_H;
    scci.imageArrayLayers = 1u;
    scci.imageUsage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_STORAGE_BIT;
    scci.presentMode = VK_PRESENT_MODE_IMMEDIATE_KHR;
    scci.clipped = 1u;

    VkSwapchainKHR swapchain = 0;
    if (f_createSC(dev, &scci, NULL, &swapchain) != VK_SUCCESS || !swapchain)
        return fail_msg("vkCreateSwapchainKHR failed");

    uint32_t sc_img_count = 0;
    if (f_getSCImgs(dev, swapchain, &sc_img_count, NULL) != VK_SUCCESS || sc_img_count < 2u)
        return fail_msg("vkGetSwapchainImagesKHR count failed");
    VkImage sc_imgs[4] = {0};
    if (sc_img_count > 4u) sc_img_count = 4u;
    if (f_getSCImgs(dev, swapchain, &sc_img_count, sc_imgs) != VK_SUCCESS)
        return fail_msg("vkGetSwapchainImagesKHR failed");

    const uint32_t frame_bytes = WIN_W * WIN_H * 4u;
    uint32_t dev_mem_type = pick_mem_type(&mem_props, 0x01u, 0x01u); /* DEVICE_LOCAL */
    uint32_t both_mem_type = pick_mem_type(&mem_props, 0x07u, 0x06u); /* DEVICE_LOCAL|HOST_VISIBLE|HOST_COHERENT */
    uint32_t host_mem_type = pick_mem_type(&mem_props, 0x06u, 0x02u); /* HOST_VISIBLE|HOST_COHERENT */

    VkAttachmentDescription att = { 0, VK_FORMAT_R8G8B8A8_UNORM, 1u, VK_ATTACHMENT_LOAD_OP_LOAD, VK_ATTACHMENT_STORE_OP_STORE, 2u, 1u, 0, 2u };
    VkAttachmentReference color_ref = { 0u, 2u };
    VkSubpassDescription subpass;
    memset(&subpass, 0, sizeof(subpass));
    subpass.pipelineBindPoint = VK_PIPELINE_BIND_POINT_GRAPHICS;
    subpass.colorAttachmentCount = 1u;
    subpass.pColorAttachments = &color_ref;
    VkRenderPassCreateInfo rpci = { 38u, NULL, 0, 1u, &att, 1u, &subpass, 0, NULL };
    VkRenderPass rp = 0;
    if (f_createRP(dev, &rpci, NULL, &rp) != VK_SUCCESS || !rp)
        return fail_msg("vkCreateRenderPass failed");

    VkDeviceMemory sc_mem[4] = {0};
    VkBuffer       sc_buf[4] = {0};
    VkImageView    sc_view[4] = {0};
    VkFramebuffer  sc_fb[4] = {0};
    for (uint32_t i = 0; i < sc_img_count; ++i) {
        VkMemoryRequirements mr;
        memset(&mr, 0, sizeof(mr));
        f_getImgReq(dev, sc_imgs[i], &mr);
        VkDeviceSize alloc_sz = (mr.size > frame_bytes) ? mr.size : frame_bytes;
        VkMemoryAllocateInfo mai = { 5u, NULL, alloc_sz, both_mem_type };
        if (f_allocMem(dev, &mai, NULL, &sc_mem[i]) != VK_SUCCESS || !sc_mem[i])
            return fail_msg("alloc swapchain image memory failed");
        if (f_bindImgMem(dev, sc_imgs[i], sc_mem[i], 0) != VK_SUCCESS)
            return fail_msg("bind swapchain image memory failed");

        VkBufferCreateInfo bci = { 12u, NULL, 0, frame_bytes, 0x83u, 0, 0, NULL };
        if (f_createBuf(dev, &bci, NULL, &sc_buf[i]) != VK_SUCCESS || !sc_buf[i])
            return fail_msg("create swapchain copy buffer failed");
        if (f_bindBufMem(dev, sc_buf[i], sc_mem[i], 0) != VK_SUCCESS)
            return fail_msg("bind swapchain copy buffer failed");

        VkImageViewCreateInfo ivci;
        memset(&ivci, 0, sizeof(ivci));
        ivci.sType = 15u;
        ivci.image = sc_imgs[i];
        ivci.viewType = 1u;
        ivci.format = VK_FORMAT_R8G8B8A8_UNORM;
        ivci.subresourceRange.aspectMask = 1u;
        ivci.subresourceRange.levelCount = 1u;
        ivci.subresourceRange.layerCount = 1u;
        if (f_createIV(dev, &ivci, NULL, &sc_view[i]) != VK_SUCCESS || !sc_view[i])
            return fail_msg("create swapchain image view failed");

        VkFramebufferCreateInfo fbci = { 37u, NULL, 0, rp, 1u, &sc_view[i], WIN_W, WIN_H, 1u };
        if (f_createFB(dev, &fbci, NULL, &sc_fb[i]) != VK_SUCCESS || !sc_fb[i])
            return fail_msg("create swapchain framebuffer failed");
    }

    /* Dedicated DEVICE_LOCAL RT output buffer (written directly by GPU PTX SAH-BVH2 kernel) */
    VkMemoryAllocateInfo rt_mai = { 5u, NULL, frame_bytes, dev_mem_type };
    VkDeviceMemory rt_mem = 0;
    if (f_allocMem(dev, &rt_mai, NULL, &rt_mem) != VK_SUCCESS || !rt_mem)
        return fail_msg("alloc RT VRAM memory failed");
    VkBufferCreateInfo rt_bci = { 12u, NULL, 0, frame_bytes, 0x83u, 0, 0, NULL };
    VkBuffer rt_buf = 0;
    if (f_createBuf(dev, &rt_bci, NULL, &rt_buf) != VK_SUCCESS || !rt_buf)
        return fail_msg("create RT buffer failed");
    if (f_bindBufMem(dev, rt_buf, rt_mem, 0) != VK_SUCCESS)
        return fail_msg("bind RT buffer failed");

    /* Host-visible vertex buffer for animated 3D/HUD triangle overlay (up to 12 tris = 36 verts) */
    const uint32_t vb_bytes = 36u * (uint32_t)sizeof(RasterVertex);
    VkMemoryAllocateInfo vb_mai = { 5u, NULL, vb_bytes, host_mem_type };
    VkDeviceMemory vb_mem = 0;
    if (f_allocMem(dev, &vb_mai, NULL, &vb_mem) != VK_SUCCESS || !vb_mem)
        return fail_msg("alloc VB memory failed");
    VkBufferCreateInfo vb_bci = { 12u, NULL, 0, vb_bytes, 0x80u, 0, 0, NULL };
    VkBuffer vb_buf = 0;
    if (f_createBuf(dev, &vb_bci, NULL, &vb_buf) != VK_SUCCESS || !vb_buf)
        return fail_msg("create VB buffer failed");
    if (f_bindBufMem(dev, vb_buf, vb_mem, 0) != VK_SUCCESS)
        return fail_msg("bind VB buffer failed");

    /* SAH-BVH2 Acceleration Structure (7 triangles: back wall, animated occluder, reflective floor, orbiting prism) */
    float scene_verts[15 * 3];
    static const uint32_t scene_indices[21] = {
        0, 1, 2,   0, 2, 3,   /* prim 0,1: back diffuse quad */
        4, 5, 6,              /* prim 2: reflective front occluder triangle */
        7, 8, 9,   7, 9, 10,  /* prim 3,4: reflective floor quad */
        11, 12, 13,           /* prim 5: orbiting accent triangle A */
        11, 13, 14            /* prim 6: orbiting accent triangle B */
    };
    memset(scene_verts, 0, sizeof(scene_verts));

    VkAccelerationStructureGeometryKHR as_geom;
    memset(&as_geom, 0, sizeof(as_geom));
    as_geom.geometryType = 0u;
    as_geom.geometry.triangles.vertexData.hostAddress = scene_verts;
    as_geom.geometry.triangles.vertexStride = 12u;
    as_geom.geometry.triangles.maxVertex = 14u;
    as_geom.geometry.triangles.indexType = 1u;
    as_geom.geometry.triangles.indexData.hostAddress = scene_indices;

    VkAccelerationStructureBuildGeometryInfoKHR bgi;
    memset(&bgi, 0, sizeof(bgi));
    bgi.type = 1u;
    bgi.geometryCount = 1u;
    bgi.pGeometries = &as_geom;

    uint32_t prim_cnt = 7u;
    VkAccelerationStructureBuildSizesInfoKHR as_sizes;
    memset(&as_sizes, 0, sizeof(as_sizes));
    f_getAsSizes(dev, 1u, &bgi, &prim_cnt, &as_sizes);
    VkBufferCreateInfo as_bci = { 12u, NULL, 0, as_sizes.accelerationStructureSize, 0x100000u, 0, 0, NULL };
    VkBuffer as_buf = 0;
    if (f_createBuf(dev, &as_bci, NULL, &as_buf) != VK_SUCCESS || !as_buf)
        return fail_msg("create AS buffer failed");
    VkAccelerationStructureCreateInfoKHR asci;
    memset(&asci, 0, sizeof(asci));
    asci.buffer = as_buf;
    asci.size = as_sizes.accelerationStructureSize;
    asci.type = 1u;
    VkAccelerationStructureKHR accel = 0;
    if (f_createAs(dev, &asci, NULL, &accel) != VK_SUCCESS || !accel)
        return fail_msg("create AS failed");
    VkAccelerationStructureDeviceAddressInfoKHR as_addr_info = { 0, NULL, accel };
    VkDeviceAddress as_addr = f_getAsAddr(dev, &as_addr_info);
    bgi.dstAccelerationStructure = accel;

    VkDescriptorSetLayoutBinding dsl_bindings[2] = {
        { 0, VK_DESCRIPTOR_TYPE_ACCELERATION_STRUCTURE_KHR, 1, 0x100u, NULL },
        { 1, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, 0x100u, NULL }
    };
    VkDescriptorSetLayoutCreateInfo dsl_ci = { 32u, NULL, 0, 2u, dsl_bindings };
    VkDescriptorSetLayout dsl = 0;
    if (f_createDSL(dev, &dsl_ci, NULL, &dsl) != VK_SUCCESS || !dsl)
        return fail_msg("create DSL failed");
    VkPipelineLayoutCreateInfo pl_ci = { 30u, NULL, 0, 1u, &dsl, 0, NULL };
    VkPipelineLayout pl = 0;
    if (f_createPL(dev, &pl_ci, NULL, &pl) != VK_SUCCESS || !pl)
        return fail_msg("create PL failed");
    VkDescriptorPoolSize dps[2] = {
        { VK_DESCRIPTOR_TYPE_ACCELERATION_STRUCTURE_KHR, 1u },
        { VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1u }
    };
    VkDescriptorPoolCreateInfo dp_ci = { 33u, NULL, 0, 1u, 2u, dps };
    VkDescriptorPool dpool = 0;
    if (f_createDPool(dev, &dp_ci, NULL, &dpool) != VK_SUCCESS || !dpool)
        return fail_msg("create DPool failed");
    VkDescriptorSetAllocateInfo ds_ai = { 34u, NULL, dpool, 1u, &dsl };
    VkDescriptorSet dset = 0;
    if (f_allocDS(dev, &ds_ai, &dset) != VK_SUCCESS || !dset)
        return fail_msg("alloc DSet failed");

    VkWriteDescriptorSetAccelerationStructureKHR write_as = {
        VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET_ACCELERATION_STRUCTURE_KHR, NULL, 1u, &accel
    };
    VkDescriptorBufferInfo rt_dbi = { rt_buf, 0, frame_bytes };
    VkWriteDescriptorSet writes[2];
    memset(writes, 0, sizeof(writes));
    writes[0].sType = 35u;
    writes[0].pNext = &write_as;
    writes[0].dstSet = dset;
    writes[0].dstBinding = 0u;
    writes[0].descriptorCount = 1u;
    writes[0].descriptorType = VK_DESCRIPTOR_TYPE_ACCELERATION_STRUCTURE_KHR;
    writes[1].sType = 35u;
    writes[1].dstSet = dset;
    writes[1].dstBinding = 1u;
    writes[1].descriptorCount = 1u;
    writes[1].descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
    writes[1].pBufferInfo = &rt_dbi;
    f_updateDS(dev, 2u, writes, 0u, NULL);

    VkCommandPoolCreateInfo cpci = { 39u, NULL, 0x02u, 0u };
    VkCommandPool cpool = 0;
    if (f_createCP(dev, &cpci, NULL, &cpool) != VK_SUCCESS || !cpool)
        return fail_msg("create command pool failed");
    VkCommandBufferAllocateInfo cbai = { 40u, NULL, cpool, 0u, 2u };
    VkCommandBuffer cmds[2] = { NULL, NULL };
    if (f_allocCB(dev, &cbai, cmds) != VK_SUCCESS || !cmds[0] || !cmds[1])
        return fail_msg("alloc command buffers failed");

    uint8_t* frame15_bgra = (uint8_t*)calloc(1, frame_bytes);
    if (!frame15_bgra) return fail_msg("OOM frame15_bgra");
    const char* capture_source = "NONE";

    LARGE_INTEGER qpc_freq, t_start, t_end;
    QueryPerformanceFrequency(&qpc_freq);
    QueryPerformanceCounter(&t_start);

    VkStridedDeviceAddressRegionKHR sbt_rgen = { as_addr, 32, 32 };
    VkStridedDeviceAddressRegionKHR sbt_empty = { 0, 0, 0 };
    VkCommandBufferBeginInfo cbbi = { 42u, NULL, 0u, NULL };

    for (uint32_t f = 0; f < FRAME_COUNT; ++f) {
        pump_messages();
        float t = (float)f / (float)(FRAME_COUNT - 1u);
        float ang = t * 6.2831853f;
        float sway = sinf(ang) * 0.65f;
        float bob = cosf(ang * 2.0f) * 0.16f;
        float ox = cosf(ang) * 1.15f;
        float oy = sinf(ang) * 0.45f + 0.10f;
        float oz = 2.6f + sinf(ang) * 0.35f;

        /* Back wall quad (prim 0,1) at z=4.2 */
        float v[45] = {
            -3.6f, -2.1f, 4.2f,   3.6f, -2.1f, 4.2f,   3.6f,  2.1f, 4.2f,  -3.6f,  2.1f, 4.2f,
            /* Front reflective occluder triangle (prim 2) at z=2.1 */
            -0.75f + sway, -0.58f + bob, 2.1f,
             0.75f + sway, -0.42f + bob, 2.1f,
             0.00f + sway,  0.82f + bob, 2.1f,
            /* Reflective floor quad (prim 3,4) at y=-0.78 */
            -2.4f, -0.78f, 1.1f,   2.4f, -0.78f, 1.1f,   2.8f, -0.78f, 4.1f,  -2.8f, -0.78f, 4.1f,
            /* Orbiting 2-tri wing/prism (prim 5,6) */
            ox,        oy + 0.42f, oz,
            ox - 0.38f, oy - 0.25f, oz + 0.15f,
            ox + 0.38f, oy - 0.25f, oz - 0.15f,
            ox + 0.10f, oy - 0.55f, oz + 0.25f
        };
        memcpy(scene_verts, v, sizeof(v));

        VkAccelerationStructureBuildRangeInfoKHR range_info = { prim_cnt, 0u, 0u, 0u };
        const VkAccelerationStructureBuildRangeInfoKHR* p_range = &range_info;
        if (f_buildAs(dev, 0, 1u, &bgi, &p_range) != VK_SUCCESS)
            return fail_msg("vkBuildAccelerationStructuresKHR failed");

        uint32_t img_idx = 0;
        if (f_acquireNext(dev, swapchain, 0xFFFFFFFFFFFFFFFFULL, 0, 0, &img_idx) != VK_SUCCESS)
            return fail_msg("vkAcquireNextImageKHR failed");

        /* Submit 1: GPU SAH-BVH2 multi-bounce ray trace + VRAM DtoD copy into swapchain image memory */
        if (f_beginCB(cmds[0], &cbbi) != VK_SUCCESS) return fail_msg("beginCB[0] failed");
        f_cmdBindDS(cmds[0], VK_PIPELINE_BIND_POINT_RAY_TRACING_KHR, pl, 0u, 1u, &dset, 0u, NULL);
        f_cmdTraceRays(cmds[0], &sbt_rgen, &sbt_empty, &sbt_empty, &sbt_empty, WIN_W, WIN_H, 1u);
        VkBufferCopy cp = { 0, 0, frame_bytes };
        f_cmdCopyBuf(cmds[0], rt_buf, sc_buf[img_idx], 1u, &cp);
        if (f_endCB(cmds[0]) != VK_SUCCESS) return fail_msg("endCB[0] failed");

        VkSubmitInfo si0;
        memset(&si0, 0, sizeof(si0));
        si0.sType = 4u;
        si0.commandBufferCount = 1u;
        si0.pCommandBuffers = &cmds[0];
        if (f_qSubmit(queue, 1u, &si0, 0) != VK_SUCCESS) return fail_msg("qSubmit RT failed");
        if (f_qWait(queue) != VK_SUCCESS) return fail_msg("qWait RT failed");

        /* Sync VRAM -> host so graphics render pass (LOAD) composites overlay directly over RT frame */
        void* mapped = NULL;
        if (f_mapMem(dev, sc_mem[img_idx], 0, frame_bytes, 0, &mapped) != VK_SUCCESS || !mapped)
            return fail_msg("vkMapMemory swapchain image failed");

        /* Upload animated rasterized 3D + HUD overlay triangles (4 tris = 12 verts) */
        void* vb_map = NULL;
        if (f_mapMem(dev, vb_mem, 0, vb_bytes, 0, &vb_map) != VK_SUCCESS || !vb_map)
            return fail_msg("vkMapMemory VB failed");
        float prog = -0.90f + (1.80f * ((float)(f + 1u) / (float)FRAME_COUNT));
        float ca = cosf(ang) * 0.14f, sa = sinf(ang) * 0.22f;
        float cx = 0.72f, cy = -0.62f;
        RasterVertex verts[9] = {
            /* Rotating RGB 3D HUD emblem (top-right NDC y<0) */
            { cx + ca,        cy - sa,        1.0f, 0.2f, 0.15f, 1.0f },
            { cx - ca*0.6f - sa*0.8f, cy + sa*0.6f - ca*0.8f, 0.1f, 0.95f, 0.35f, 1.0f },
            { cx - ca*0.6f + sa*0.8f, cy + sa*0.6f + ca*0.8f, 0.15f, 0.45f, 1.0f, 1.0f },
            /* Progress bar HUD (bottom band, 2 tris) */
            { -0.90f, 0.80f, 0.10f, 0.90f, 1.0f, 1.0f },
            {  prog,  0.80f, 1.00f, 0.65f, 0.10f, 1.0f },
            {  prog,  0.88f, 1.00f, 0.25f, 0.40f, 1.0f },
            { -0.90f, 0.80f, 0.10f, 0.90f, 1.0f, 1.0f },
            {  prog,  0.88f, 1.00f, 0.25f, 0.40f, 1.0f },
            { -0.90f, 0.88f, 0.05f, 0.50f, 0.95f, 1.0f }
        };
        memcpy(vb_map, verts, sizeof(verts));
        f_unmapMem(dev, vb_mem);

        /* Submit 2: Rasterized overlay render pass (LOAD preserves RT pixels) */
        if (f_beginCB(cmds[1], &cbbi) != VK_SUCCESS) return fail_msg("beginCB[1] failed");
        VkRenderPassBeginInfo rpbi;
        memset(&rpbi, 0, sizeof(rpbi));
        rpbi.sType = 43u;
        rpbi.renderPass = rp;
        rpbi.framebuffer = sc_fb[img_idx];
        rpbi.renderArea.extent.width = WIN_W;
        rpbi.renderArea.extent.height = WIN_H;
        rpbi.clearValueCount = 0u;
        rpbi.pClearValues = NULL;
        f_cmdBeginRP(cmds[1], &rpbi, 0u);
        VkDeviceSize vb_off = 0;
        f_cmdBindVB(cmds[1], 0u, 1u, &vb_buf, &vb_off);
        f_cmdDraw(cmds[1], 9u, 1u, 0u, 0u);
        f_cmdEndRP(cmds[1]);
        if (f_endCB(cmds[1]) != VK_SUCCESS) return fail_msg("endCB[1] failed");

        VkSubmitInfo si1;
        memset(&si1, 0, sizeof(si1));
        si1.sType = 4u;
        si1.commandBufferCount = 1u;
        si1.pCommandBuffers = &cmds[1];
        if (f_qSubmit(queue, 1u, &si1, 0) != VK_SUCCESS) return fail_msg("qSubmit draw failed");
        if (f_qWait(queue) != VK_SUCCESS) return fail_msg("qWait draw failed");

        /* Unmap flushes composited RT+raster image HtoD to VRAM so vkQueuePresentKHR reads back from VRAM */
        f_unmapMem(dev, sc_mem[img_idx]);

        VkPresentInfoKHR pi;
        memset(&pi, 0, sizeof(pi));
        pi.sType = 1000001001u;
        pi.swapchainCount = 1u;
        pi.pSwapchains = &swapchain;
        pi.pImageIndices = &img_idx;
        if (f_qPresent(queue, &pi) != VK_SUCCESS)
            return fail_msg("vkQueuePresentKHR failed");

        if (f == CAPTURE_FRAME) {
            /* First attempt live Win32 HWND DC readback */
            int got_hwnd_dc = 0;
            BITMAPINFO cap_bmi;
            memset(&cap_bmi, 0, sizeof(cap_bmi));
            cap_bmi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
            cap_bmi.bmiHeader.biWidth = (LONG)WIN_W;
            cap_bmi.bmiHeader.biHeight = -(LONG)WIN_H; /* top-down */
            cap_bmi.bmiHeader.biPlanes = 1;
            cap_bmi.bmiHeader.biBitCount = 32;
            cap_bmi.bmiHeader.biCompression = BI_RGB;

            HDC wnd_dc = GetDC(hwnd);
            if (wnd_dc) {
                HDC mem_dc = CreateCompatibleDC(wnd_dc);
                void* dib_bits = NULL;
                HBITMAP dib = mem_dc ? CreateDIBSection(mem_dc, &cap_bmi, DIB_RGB_COLORS, &dib_bits, NULL, 0) : NULL;
                if (mem_dc && dib && dib_bits) {
                    HGDIOBJ old_obj = SelectObject(mem_dc, dib);
                    if (BitBlt(mem_dc, 0, 0, (int)WIN_W, (int)WIN_H, wnd_dc, 0, 0, SRCCOPY)) {
                        GdiFlush();
                        const uint8_t* p = (const uint8_t*)dib_bits;
                        uint32_t non_zero = 0;
                        for (uint32_t i = 0; i < WIN_W * WIN_H; ++i) {
                            if (p[i * 4u] | p[i * 4u + 1u] | p[i * 4u + 2u]) non_zero++;
                        }
                        if (non_zero > (WIN_W * WIN_H) / 4u) {
                            memcpy(frame15_bgra, dib_bits, frame_bytes);
                            got_hwnd_dc = 1;
                            capture_source = "HWND_DC";
                        }
                    }
                    SelectObject(mem_dc, old_obj);
                }
                if (dib) DeleteObject(dib);
                if (mem_dc) DeleteDC(mem_dc);
                ReleaseDC(hwnd, wnd_dc);
            }

            if (!got_hwnd_dc) {
                void* rd = NULL;
                if (f_mapMem(dev, sc_mem[img_idx], 0, frame_bytes, 0, &rd) != VK_SUCCESS || !rd)
                    return fail_msg("capture fallback vkMapMemory failed");
                const uint8_t* src = (const uint8_t*)rd;
                for (uint32_t i = 0; i < WIN_W * WIN_H; ++i) {
                    frame15_bgra[i * 4u + 0u] = src[i * 4u + 2u]; /* B */
                    frame15_bgra[i * 4u + 1u] = src[i * 4u + 1u]; /* G */
                    frame15_bgra[i * 4u + 2u] = src[i * 4u + 0u]; /* R */
                    frame15_bgra[i * 4u + 3u] = src[i * 4u + 3u]; /* A */
                }
                f_unmapMem(dev, sc_mem[img_idx]);
                capture_source = "SWAPCHAIN_FALLBACK (Session 0 / blank window DC)";
            }
        }
    }

    QueryPerformanceCounter(&t_end);
    double elapsed_ms = (double)(t_end.QuadPart - t_start.QuadPart) * 1000.0 / (double)qpc_freq.QuadPart;
    double mean_ms = elapsed_ms / (double)FRAME_COUNT;
    double fps = (elapsed_ms > 0.0) ? ((double)FRAME_COUNT * 1000.0 / elapsed_ms) : 0.0;

    GclVkRtStats rt_stats;
    memset(&rt_stats, 0, sizeof(rt_stats));
    f_getRtStats(&rt_stats);
    if (f_cudaStats) f_cudaStats(&cstats);

    if (!save_bmp_24(BMP_OUT_PATH, frame15_bgra, WIN_W, WIN_H))
        return fail_msg("Failed to save vk_swapchain_frame.bmp");

    /* Validate frame #15 pixels */
    uint8_t seen_bucket[4096];
    memset(seen_bucket, 0, sizeof(seen_bucket));
    uint32_t non_black = 0u, distinct_colors = 0u;
    for (uint32_t i = 0; i < WIN_W * WIN_H; ++i) {
        uint8_t b = frame15_bgra[i * 4u + 0u];
        uint8_t g = frame15_bgra[i * 4u + 1u];
        uint8_t r = frame15_bgra[i * 4u + 2u];
        if ((r | g | b) != 0u) non_black++;
        uint32_t bucket = ((uint32_t)(r >> 4) << 8) | ((uint32_t)(g >> 4) << 4) | (uint32_t)(b >> 4);
        if (!seen_bucket[bucket]) {
            seen_bucket[bucket] = 1u;
            distinct_colors++;
        }
    }

    printf("FRAME15_CAPTURE_SOURCE: %s\n", capture_source);
    printf("FRAME15_BMP: %s\n", BMP_OUT_PATH);
    printf("FRAME15_METRICS: non_black=%u/%u distinct_colors_12bit=%u\n",
           non_black, WIN_W * WIN_H, distinct_colors);
    printf("RT_STATS: backend=%u gpu_dispatches=%u cpu_fallbacks=%u rays=%u (%ux%u)\n",
           rt_stats.last_backend, rt_stats.gpu_rt_dispatches, rt_stats.cpu_rt_fallbacks,
           rt_stats.rays_traced, rt_stats.last_width, rt_stats.last_height);
    printf("CUDA_STATS: active=%u vram_allocs=%u htod=%u dtod=%u dtoh=%u sync=%u\n",
           cstats.cuda_active, cstats.vram_alloc_count, cstats.htod_count,
           cstats.dtod_count, cstats.dtoh_count, cstats.sync_count);
    printf("BENCH: frames=%u total_ms=%.2f mean_frame_ms=%.2f fps=%.2f\n",
           FRAME_COUNT, elapsed_ms, mean_ms, fps);

    int ok = 1;
    if (non_black < (WIN_W * WIN_H) / 2u) ok = !fail_msg("Frame #15 has too few non-black pixels");
    if (distinct_colors < 12u) ok = !fail_msg("Frame #15 has too few distinct colors (< 12)");
    if (rt_stats.rays_traced < FRAME_COUNT * WIN_W * WIN_H)
        ok = !fail_msg("RT rays_traced below expected total");

    free(frame15_bgra);
    f_destroyCP(dev, cpool, NULL);
    f_destroyDPool(dev, dpool, NULL);
    f_destroyPL(dev, pl, NULL);
    f_destroyDSL(dev, dsl, NULL);
    f_destroyAs(dev, accel, NULL);
    f_destroyBuf(dev, as_buf, NULL);
    f_destroyBuf(dev, vb_buf, NULL);
    f_freeMem(dev, vb_mem, NULL);
    f_destroyBuf(dev, rt_buf, NULL);
    f_freeMem(dev, rt_mem, NULL);
    for (uint32_t i = 0; i < sc_img_count; ++i) {
        f_destroyFB(dev, sc_fb[i], NULL);
        f_destroyIV(dev, sc_view[i], NULL);
        f_destroyBuf(dev, sc_buf[i], NULL);
        f_freeMem(dev, sc_mem[i], NULL);
    }
    f_destroyRP(dev, rp, NULL);
    f_destroySC(dev, swapchain, NULL);
    f_destroyDev(dev, NULL);
    f_destroySurf(inst, surf, NULL);
    f_destroyInst(inst, NULL);
    FreeLibrary(dll);
    DestroyWindow(hwnd);
    UnregisterClassA(cls_name, hinst);

    if (!ok) return 1;
    printf("VK_SWAPCHAIN_HWND_PRESENT_PASS\n");
    return 0;
}
