/*
 * GCL6 Universal Vulkan 1.3 Installable Client Driver (ICD v5)
 * Wraps the standalone #![no_std] Rust state machine (gcl_vk_rs.lib).
 * Probes live GCL6 GPUs via nvcuda.dll or falls back cleanly to virtual
 * multi-vendor adapters (NVIDIA Blackwell, Intel Xe B580, AMD MI300X).
 */

#include <windows.h>
#include <stdint.h>
#include <stddef.h>
#include <string.h>

#if defined(_WIN32)
#define VKAPI_ATTR
#define VKAPI_CALL __stdcall
#define VKAPI_PTR  VKAPI_CALL
#else
#define VKAPI_ATTR
#define VKAPI_CALL
#define VKAPI_PTR
#endif

typedef int32_t  VkResult;
typedef uint32_t VkBool32;
typedef uint32_t VkFlags;
typedef uint64_t VkDeviceSize;
typedef uint32_t VkStructureType;
typedef uint32_t VkFormat;
typedef uint32_t VkImageType;
typedef uint32_t VkPipelineBindPoint;

typedef struct VkInstance_T*        VkInstance;
typedef struct VkPhysicalDevice_T*  VkPhysicalDevice;
typedef struct VkDevice_T*          VkDevice;
typedef struct VkQueue_T*           VkQueue;
typedef struct VkCommandBuffer_T*   VkCommandBuffer;

typedef uint64_t VkDeviceMemory;
typedef uint64_t VkBuffer;
typedef uint64_t VkImage;
typedef uint64_t VkImageView;
typedef uint64_t VkRenderPass;
typedef uint64_t VkFramebuffer;
typedef uint64_t VkShaderModule;
typedef uint64_t VkPipelineLayout;
typedef uint64_t VkPipeline;
typedef uint64_t VkPipelineCache;
typedef uint64_t VkCommandPool;
typedef uint64_t VkFence;
typedef uint64_t VkSemaphore;
typedef uint64_t VkSurfaceKHR;
typedef uint64_t VkSwapchainKHR;
typedef uint64_t VkDescriptorSetLayout;
typedef uint64_t VkDescriptorPool;
typedef uint64_t VkDescriptorSet;
typedef uint32_t VkColorSpaceKHR;
typedef uint32_t VkPresentModeKHR;
typedef uint32_t VkSurfaceTransformFlagBitsKHR;
typedef uint32_t VkCompositeAlphaFlagBitsKHR;
typedef uint32_t VkExternalMemoryHandleTypeFlagBits;

typedef void (VKAPI_PTR *PFN_vkVoidFunction)(void);

#define VK_SUCCESS                      0
#define VK_NOT_READY                    1
#define VK_ERROR_OUT_OF_HOST_MEMORY    -1
#define VK_ERROR_OUT_OF_DEVICE_MEMORY  -2
#define VK_ERROR_INITIALIZATION_FAILED -3
#define VK_ERROR_DEVICE_LOST           -4
#define VK_ERROR_MEMORY_MAP_FAILED     -5

#define VK_MAX_PHYSICAL_DEVICE_NAME_SIZE 256
#define VK_UUID_SIZE                     16
#define VK_LUID_SIZE                     8
#define VK_MAX_EXTENSION_NAME_SIZE       256
#define VK_MAX_DESCRIPTION_SIZE          256
#define VK_MAX_MEMORY_TYPES              32
#define VK_MAX_MEMORY_HEAPS              16
#define VK_PROC_COUNT                    89

typedef struct VkAllocationCallbacks VkAllocationCallbacks;

typedef struct VkOffset2D {
    int32_t x;
    int32_t y;
} VkOffset2D;

typedef struct VkExtent2D {
    uint32_t width;
    uint32_t height;
} VkExtent2D;

typedef struct VkRect2D {
    VkOffset2D offset;
    VkExtent2D extent;
} VkRect2D;

typedef struct VkExtent3D {
    uint32_t width;
    uint32_t height;
    uint32_t depth;
} VkExtent3D;

typedef struct VkExtensionProperties {
    char     extensionName[VK_MAX_EXTENSION_NAME_SIZE];
    uint32_t specVersion;
} VkExtensionProperties;

typedef struct VkLayerProperties {
    char     layerName[VK_MAX_EXTENSION_NAME_SIZE];
    uint32_t specVersion;
    uint32_t implementationVersion;
    char     description[VK_MAX_DESCRIPTION_SIZE];
} VkLayerProperties;

typedef struct VkPhysicalDeviceFeatures {
    VkBool32 features[55];
} VkPhysicalDeviceFeatures;

typedef struct VkPhysicalDeviceFeatures2 {
    VkStructureType          sType;
    void*                    pNext;
    VkPhysicalDeviceFeatures features;
} VkPhysicalDeviceFeatures2;

typedef struct VkPhysicalDeviceLimits {
    uint32_t maxImageDimension1D;
    uint32_t maxImageDimension2D;
    uint32_t maxImageDimension3D;
    uint32_t maxImageDimensionCube;
    uint32_t maxImageArrayLayers;
    uint32_t maxTexelBufferElements;
    uint32_t maxUniformBufferRange;
    uint32_t maxStorageBufferRange;
    uint32_t maxPushConstantsSize;
    uint32_t maxMemoryAllocationCount;
    uint32_t maxSamplerAllocationCount;
    VkDeviceSize bufferImageGranularity;
    VkDeviceSize sparseAddressSpaceSize;
    uint32_t maxBoundDescriptorSets;
    uint32_t maxPerStageDescriptorSamplers;
    uint32_t maxPerStageDescriptorUniformBuffers;
    uint32_t maxPerStageDescriptorStorageBuffers;
    uint32_t maxPerStageDescriptorSampledImages;
    uint32_t maxPerStageDescriptorStorageImages;
    uint32_t maxPerStageDescriptorInputAttachments;
    uint32_t maxPerStageResources;
    uint32_t maxDescriptorSetSamplers;
    uint32_t maxDescriptorSetUniformBuffers;
    uint32_t maxDescriptorSetUniformBuffersDynamic;
    uint32_t maxDescriptorSetStorageBuffers;
    uint32_t maxDescriptorSetStorageBuffersDynamic;
    uint32_t maxDescriptorSetSampledImages;
    uint32_t maxDescriptorSetStorageImages;
    uint32_t maxDescriptorSetInputAttachments;
    uint32_t maxVertexInputAttributes;
    uint32_t maxVertexInputBindings;
    uint32_t maxVertexInputAttributeOffset;
    uint32_t maxVertexInputBindingStride;
    uint32_t maxVertexOutputComponents;
    uint32_t maxTessellationGenerationLevel;
    uint32_t maxTessellationPatchSize;
    uint32_t maxTessellationControlPerVertexInputComponents;
    uint32_t maxTessellationControlPerVertexOutputComponents;
    uint32_t maxTessellationControlPerPatchOutputComponents;
    uint32_t maxTessellationControlTotalOutputComponents;
    uint32_t maxTessellationEvaluationInputComponents;
    uint32_t maxTessellationEvaluationOutputComponents;
    uint32_t maxGeometryShaderInvocations;
    uint32_t maxGeometryInputComponents;
    uint32_t maxGeometryOutputComponents;
    uint32_t maxGeometryOutputVertices;
    uint32_t maxGeometryTotalOutputComponents;
    uint32_t maxFragmentInputComponents;
    uint32_t maxFragmentOutputAttachments;
    uint32_t maxFragmentDualSrcAttachments;
    uint32_t maxFragmentCombinedOutputResources;
    uint32_t maxComputeSharedMemorySize;
    uint32_t maxComputeWorkGroupCount[3];
    uint32_t maxComputeWorkGroupInvocations;
    uint32_t maxComputeWorkGroupSize[3];
    uint32_t subPixelPrecisionBits;
    uint32_t subTexelPrecisionBits;
    uint32_t mipmapPrecisionBits;
    uint32_t maxDrawIndexedIndexValue;
    uint32_t maxDrawIndirectCount;
    float    maxSamplerLodBias;
    float    maxSamplerAnisotropy;
    uint32_t maxViewports;
    uint32_t maxViewportDimensions[2];
    float    viewportBoundsRange[2];
    uint32_t viewportSubPixelBits;
    size_t   minMemoryMapAlignment;
    VkDeviceSize minTexelBufferOffsetAlignment;
    VkDeviceSize minUniformBufferOffsetAlignment;
    VkDeviceSize minStorageBufferOffsetAlignment;
    int32_t  minTexelOffset;
    uint32_t maxTexelOffset;
    int32_t  minTexelGatherOffset;
    uint32_t maxTexelGatherOffset;
    float    minInterpolationOffset;
    float    maxInterpolationOffset;
    uint32_t subPixelInterpolationOffsetBits;
    uint32_t maxFramebufferWidth;
    uint32_t maxFramebufferHeight;
    uint32_t maxFramebufferLayers;
    VkFlags  framebufferColorSampleCounts;
    VkFlags  framebufferDepthSampleCounts;
    VkFlags  framebufferStencilSampleCounts;
    VkFlags  framebufferNoAttachmentsSampleCounts;
    uint32_t maxColorAttachments;
    VkFlags  sampledImageColorSampleCounts;
    VkFlags  sampledImageIntegerSampleCounts;
    VkFlags  sampledImageDepthSampleCounts;
    VkFlags  sampledImageStencilSampleCounts;
    VkFlags  storageImageSampleCounts;
    uint32_t maxSampleMaskWords;
    VkBool32 timestampComputeAndGraphics;
    float    timestampPeriod;
    uint32_t maxClipDistances;
    uint32_t maxCullDistances;
    uint32_t maxCombinedClipAndCullDistances;
    uint32_t discreteQueuePriorities;
    float    pointSizeRange[2];
    float    lineWidthRange[2];
    float    pointSizeGranularity;
    float    lineWidthGranularity;
    VkBool32 strictLines;
    VkBool32 standardSampleLocations;
    VkDeviceSize optimalBufferCopyOffsetAlignment;
    VkDeviceSize optimalBufferCopyRowPitchAlignment;
    VkDeviceSize nonCoherentAtomSize;
} VkPhysicalDeviceLimits;

typedef struct VkPhysicalDeviceSparseProperties {
    VkBool32 residencyStandard2DBlockShape;
    VkBool32 residencyStandard2DMultisampleBlockShape;
    VkBool32 residencyStandard3DBlockShape;
    VkBool32 residencyAlignedMipSize;
    VkBool32 residencyNonResidentStrict;
} VkPhysicalDeviceSparseProperties;

typedef struct VkPhysicalDeviceProperties {
    uint32_t                         apiVersion;
    uint32_t                         driverVersion;
    uint32_t                         vendorID;
    uint32_t                         deviceID;
    uint32_t                         deviceType;
    char                             deviceName[VK_MAX_PHYSICAL_DEVICE_NAME_SIZE];
    uint8_t                          pipelineCacheUUID[VK_UUID_SIZE];
    VkPhysicalDeviceLimits           limits;
    VkPhysicalDeviceSparseProperties sparseProperties;
} VkPhysicalDeviceProperties;

typedef struct VkPhysicalDeviceProperties2 {
    VkStructureType            sType;
    void*                      pNext;
    VkPhysicalDeviceProperties properties;
} VkPhysicalDeviceProperties2;

typedef struct VkMemoryType {
    VkFlags  propertyFlags;
    uint32_t heapIndex;
} VkMemoryType;

typedef struct VkMemoryHeap {
    VkDeviceSize size;
    VkFlags      flags;
} VkMemoryHeap;

typedef struct VkPhysicalDeviceMemoryProperties {
    uint32_t     memoryTypeCount;
    VkMemoryType memoryTypes[VK_MAX_MEMORY_TYPES];
    uint32_t     memoryHeapCount;
    VkMemoryHeap memoryHeaps[VK_MAX_MEMORY_HEAPS];
} VkPhysicalDeviceMemoryProperties;

typedef struct VkPhysicalDeviceMemoryProperties2 {
    VkStructureType                  sType;
    void*                            pNext;
    VkPhysicalDeviceMemoryProperties memoryProperties;
} VkPhysicalDeviceMemoryProperties2;

typedef struct VkQueueFamilyProperties {
    VkFlags    queueFlags;
    uint32_t   queueCount;
    uint32_t   timestampValidBits;
    VkExtent3D minImageTransferGranularity;
} VkQueueFamilyProperties;

typedef struct VkQueueFamilyProperties2 {
    VkStructureType         sType;
    void*                   pNext;
    VkQueueFamilyProperties queueFamilyProperties;
} VkQueueFamilyProperties2;

typedef struct VkMemoryRequirements {
    VkDeviceSize size;
    VkDeviceSize alignment;
    uint32_t     memoryTypeBits;
} VkMemoryRequirements;

typedef struct VkInstanceCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    const void*     pApplicationInfo;
    uint32_t        enabledLayerCount;
    const char* const* ppEnabledLayerNames;
    uint32_t        enabledExtensionCount;
    const char* const* ppEnabledExtensionNames;
} VkInstanceCreateInfo;

typedef struct VkDeviceCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    uint32_t        queueCreateInfoCount;
    const void*     pQueueCreateInfos;
    uint32_t        enabledLayerCount;
    const char* const* ppEnabledLayerNames;
    uint32_t        enabledExtensionCount;
    const char* const* ppEnabledExtensionNames;
    const VkPhysicalDeviceFeatures* pEnabledFeatures;
} VkDeviceCreateInfo;

typedef struct VkMemoryAllocateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkDeviceSize    allocationSize;
    uint32_t        memoryTypeIndex;
} VkMemoryAllocateInfo;

typedef struct VkBufferCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    VkDeviceSize    size;
    VkFlags         usage;
    uint32_t        sharingMode;
    uint32_t        queueFamilyIndexCount;
    const uint32_t* pQueueFamilyIndices;
} VkBufferCreateInfo;

typedef struct VkImageCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    VkImageType     imageType;
    VkFormat        format;
    VkExtent3D      extent;
    uint32_t        mipLevels;
    uint32_t        arrayLayers;
    uint32_t        samples;
    uint32_t        tiling;
    VkFlags         usage;
    uint32_t        sharingMode;
    uint32_t        queueFamilyIndexCount;
    const uint32_t* pQueueFamilyIndices;
    uint32_t        initialLayout;
} VkImageCreateInfo;

typedef struct VkShaderModuleCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    size_t          codeSize;
    const uint32_t* pCode;
} VkShaderModuleCreateInfo;

typedef struct VkPipelineLayoutCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    uint32_t        setLayoutCount;
    const void*     pSetLayouts;
    uint32_t        pushConstantRangeCount;
    const void*     pPushConstantRanges;
} VkPipelineLayoutCreateInfo;

typedef struct VkPipelineShaderStageCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    uint32_t        stage;
    VkShaderModule  module;
    const char*     pName;
    const void*     pSpecializationInfo;
} VkPipelineShaderStageCreateInfo;

typedef struct VkComputePipelineCreateInfo {
    VkStructureType                 sType;
    const void*                     pNext;
    VkFlags                         flags;
    VkPipelineShaderStageCreateInfo stage;
    VkPipelineLayout                layout;
    VkPipeline                      basePipelineHandle;
    int32_t                         basePipelineIndex;
} VkComputePipelineCreateInfo;

typedef struct VkComponentMapping {
    uint32_t r;
    uint32_t g;
    uint32_t b;
    uint32_t a;
} VkComponentMapping;

typedef struct VkImageSubresourceRange {
    VkFlags  aspectMask;
    uint32_t baseMipLevel;
    uint32_t levelCount;
    uint32_t baseArrayLayer;
    uint32_t layerCount;
} VkImageSubresourceRange;

typedef struct VkImageViewCreateInfo {
    VkStructureType         sType;
    const void*             pNext;
    VkFlags                 flags;
    VkImage                 image;
    uint32_t                viewType;
    VkFormat                format;
    VkComponentMapping      components;
    VkImageSubresourceRange subresourceRange;
} VkImageViewCreateInfo;

typedef struct VkAttachmentDescription {
    VkFlags  flags;
    VkFormat format;
    uint32_t samples;
    uint32_t loadOp;
    uint32_t storeOp;
    uint32_t stencilLoadOp;
    uint32_t stencilStoreOp;
    uint32_t initialLayout;
    uint32_t finalLayout;
} VkAttachmentDescription;

typedef struct VkRenderPassCreateInfo {
    VkStructureType                sType;
    const void*                    pNext;
    VkFlags                        flags;
    uint32_t                       attachmentCount;
    const VkAttachmentDescription* pAttachments;
    uint32_t                       subpassCount;
    const void*                    pSubpasses;
    uint32_t                       dependencyCount;
    const void*                    pDependencies;
} VkRenderPassCreateInfo;

typedef struct VkFramebufferCreateInfo {
    VkStructureType    sType;
    const void*        pNext;
    VkFlags            flags;
    VkRenderPass       renderPass;
    uint32_t           attachmentCount;
    const VkImageView* pAttachments;
    uint32_t           width;
    uint32_t           height;
    uint32_t           layers;
} VkFramebufferCreateInfo;

typedef struct VkGraphicsPipelineCreateInfo {
    VkStructureType                        sType;
    const void*                            pNext;
    VkFlags                                flags;
    uint32_t                               stageCount;
    const VkPipelineShaderStageCreateInfo* pStages;
    const void*                            pVertexInputState;
    const void*                            pInputAssemblyState;
    const void*                            pTessellationState;
    const void*                            pViewportState;
    const void*                            pRasterizationState;
    const void*                            pMultisampleState;
    const void*                            pDepthStencilState;
    const void*                            pColorBlendState;
    const void*                            pDynamicState;
    VkPipelineLayout                       layout;
    VkRenderPass                           renderPass;
    uint32_t                               subpass;
    VkPipeline                             basePipelineHandle;
    int32_t                                basePipelineIndex;
} VkGraphicsPipelineCreateInfo;

typedef union VkClearColorValue {
    float    float32[4];
    int32_t  int32[4];
    uint32_t uint32[4];
} VkClearColorValue;

typedef struct VkClearDepthStencilValue {
    float    depth;
    uint32_t stencil;
} VkClearDepthStencilValue;

typedef union VkClearValue {
    VkClearColorValue        color;
    VkClearDepthStencilValue depthStencil;
} VkClearValue;

typedef struct VkRenderPassBeginInfo {
    VkStructureType     sType;
    const void*         pNext;
    VkRenderPass        renderPass;
    VkFramebuffer       framebuffer;
    VkRect2D            renderArea;
    uint32_t            clearValueCount;
    const VkClearValue* pClearValues;
} VkRenderPassBeginInfo;

typedef struct VkCommandPoolCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    uint32_t        queueFamilyIndex;
} VkCommandPoolCreateInfo;

typedef struct VkCommandBufferAllocateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkCommandPool   commandPool;
    uint32_t        level;
    uint32_t        commandBufferCount;
} VkCommandBufferAllocateInfo;

typedef struct VkCommandBufferBeginInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    const void*     pInheritanceInfo;
} VkCommandBufferBeginInfo;

typedef struct VkBufferCopy {
    VkDeviceSize srcOffset;
    VkDeviceSize dstOffset;
    VkDeviceSize size;
} VkBufferCopy;

typedef struct VkFenceCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
} VkFenceCreateInfo;

typedef struct VkSemaphoreCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
} VkSemaphoreCreateInfo;

typedef struct VkSubmitInfo {
    VkStructureType        sType;
    const void*            pNext;
    uint32_t               waitSemaphoreCount;
    const VkSemaphore*     pWaitSemaphores;
    const VkFlags*         pWaitDstStageMask;
    uint32_t               commandBufferCount;
    const VkCommandBuffer* pCommandBuffers;
    uint32_t               signalSemaphoreCount;
    const VkSemaphore*     pSignalSemaphores;
} VkSubmitInfo;

typedef struct VkWin32SurfaceCreateInfoKHR {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    HINSTANCE       hinstance;
    HWND            hwnd;
} VkWin32SurfaceCreateInfoKHR;

typedef struct VkSurfaceCapabilitiesKHR {
    uint32_t                      minImageCount;
    uint32_t                      maxImageCount;
    VkExtent2D                    currentExtent;
    VkExtent2D                    minImageExtent;
    VkExtent2D                    maxImageExtent;
    uint32_t                      maxImageArrayLayers;
    VkFlags                       supportedTransforms;
    VkSurfaceTransformFlagBitsKHR currentTransform;
    VkFlags                       supportedCompositeAlpha;
    VkFlags                       supportedUsageFlags;
} VkSurfaceCapabilitiesKHR;

typedef struct VkSurfaceFormatKHR {
    VkFormat        format;
    VkColorSpaceKHR colorSpace;
} VkSurfaceFormatKHR;

typedef struct VkSwapchainCreateInfoKHR {
    VkStructureType               sType;
    const void*                   pNext;
    VkFlags                       flags;
    VkSurfaceKHR                  surface;
    uint32_t                      minImageCount;
    VkFormat                      imageFormat;
    VkColorSpaceKHR               imageColorSpace;
    VkExtent2D                    imageExtent;
    uint32_t                      imageArrayLayers;
    VkFlags                       imageUsage;
    uint32_t                      imageSharingMode;
    uint32_t                      queueFamilyIndexCount;
    const uint32_t*               pQueueFamilyIndices;
    VkSurfaceTransformFlagBitsKHR preTransform;
    VkCompositeAlphaFlagBitsKHR   compositeAlpha;
    VkPresentModeKHR              presentMode;
    VkBool32                      clipped;
    VkSwapchainKHR                oldSwapchain;
} VkSwapchainCreateInfoKHR;

typedef struct VkPresentInfoKHR {
    VkStructureType       sType;
    const void*           pNext;
    uint32_t              waitSemaphoreCount;
    const VkSemaphore*    pWaitSemaphores;
    uint32_t              swapchainCount;
    const VkSwapchainKHR* pSwapchains;
    const uint32_t*       pImageIndices;
    VkResult*             pResults;
} VkPresentInfoKHR;

typedef struct VkMemoryGetWin32HandleInfoKHR {
    VkStructureType                    sType;
    const void*                        pNext;
    VkDeviceMemory                     memory;
    VkExternalMemoryHandleTypeFlagBits handleType;
} VkMemoryGetWin32HandleInfoKHR;

typedef struct VkMemoryWin32HandlePropertiesKHR {
    VkStructureType sType;
    void*           pNext;
    uint32_t        memoryTypeBits;
} VkMemoryWin32HandlePropertiesKHR;

typedef struct VkDescriptorSetLayoutBinding {
    uint32_t    binding;
    uint32_t    descriptorType;
    uint32_t    descriptorCount;
    VkFlags     stageFlags;
    const void* pImmutableSamplers;
} VkDescriptorSetLayoutBinding;

typedef struct VkDescriptorSetLayoutCreateInfo {
    VkStructureType                     sType;
    const void*                         pNext;
    VkFlags                             flags;
    uint32_t                            bindingCount;
    const VkDescriptorSetLayoutBinding* pBindings;
} VkDescriptorSetLayoutCreateInfo;

typedef struct VkDescriptorPoolSize {
    uint32_t type;
    uint32_t descriptorCount;
} VkDescriptorPoolSize;

typedef struct VkDescriptorPoolCreateInfo {
    VkStructureType             sType;
    const void*                 pNext;
    VkFlags                     flags;
    uint32_t                    maxSets;
    uint32_t                    poolSizeCount;
    const VkDescriptorPoolSize* pPoolSizes;
} VkDescriptorPoolCreateInfo;

typedef struct VkDescriptorSetAllocateInfo {
    VkStructureType              sType;
    const void*                  pNext;
    VkDescriptorPool             descriptorPool;
    uint32_t                     descriptorSetCount;
    const VkDescriptorSetLayout* pSetLayouts;
} VkDescriptorSetAllocateInfo;

typedef struct VkDescriptorBufferInfo {
    VkBuffer     buffer;
    VkDeviceSize offset;
    VkDeviceSize range;
} VkDescriptorBufferInfo;

typedef struct VkWriteDescriptorSet {
    VkStructureType               sType;
    const void*                   pNext;
    VkDescriptorSet               dstSet;
    uint32_t                      dstBinding;
    uint32_t                      dstArrayElement;
    uint32_t                      descriptorCount;
    uint32_t                      descriptorType;
    const void*                   pImageInfo;
    const VkDescriptorBufferInfo* pBufferInfo;
    const void*                   pTexelBufferView;
} VkWriteDescriptorSet;

typedef struct GclDescriptorBindingDesc {
    uint32_t binding;
    uint32_t descriptor_type;
    uint32_t descriptor_count;
    uint32_t stage_flags;
} GclDescriptorBindingDesc;

typedef struct GclPtxBinding {
    uint32_t descriptor_set;
    uint32_t binding;
} GclPtxBinding;

typedef struct GclPtxMeta {
    uint32_t      local_size[3];
    uint32_t      binding_count;
    GclPtxBinding bindings[16];
    char          entry_name[64];
    uint32_t      has_push_constants;
    uint32_t      push_constant_size;
} GclPtxMeta;

typedef struct GclSpirvInspection {
    uint8_t  version_major;
    uint8_t  version_minor;
    uint8_t  has_entry_point;
    uint8_t  has_local_size;
    uint32_t execution_model;
    uint32_t entry_point_id;
    uint32_t local_size[3];
    uint32_t binding_count;
    char     entry_name[64];
} GclSpirvInspection;

typedef struct GclVkCudaStats {
    uint32_t cuda_active;
    uint32_t vram_alloc_count;
    uint32_t htod_count;
    uint32_t dtod_count;
    uint32_t dtoh_count;
    uint32_t sync_count;
} GclVkCudaStats;

/* Rust FFI imports from gcl_vk_rs.lib */
extern void     gcl_vk_clear_adapters(void);
extern void     gcl_vk_init_virtual_adapters(void);
extern VkResult gcl_vk_register_adapter(uint32_t vendor_id, uint32_t device_id, const char* name_cstr,
                                        uint64_t vram_bytes, uint32_t pci_domain, uint32_t pci_bus,
                                        uint32_t pci_device, uint32_t pci_function, uint32_t ordinal,
                                        uint32_t is_virtual);
extern VkResult gcl_vk_parse_pci_bdf(const char* bdf_cstr, uint32_t* out_domain, uint32_t* out_bus,
                                     uint32_t* out_device, uint32_t* out_function);
extern VkResult gcl_vk_negotiate_icd_version(uint32_t* supported_version);
extern const void* gcl_vk_resolve_instance_proc(uint32_t has_instance, const char* name_cstr,
                                                const void* const* table, size_t table_len);
extern const void* gcl_vk_resolve_physical_device_proc(const char* name_cstr,
                                                       const void* const* table, size_t table_len);
extern const void* gcl_vk_resolve_device_proc(const char* name_cstr,
                                              const void* const* table, size_t table_len);
extern VkResult gcl_vk_enumerate_instance_version(uint32_t* api_version);
extern VkResult gcl_vk_enumerate_instance_extensions(uint32_t* count_ptr, VkExtensionProperties* props_ptr);
extern VkResult gcl_vk_enumerate_device_extensions(uint32_t* count_ptr, VkExtensionProperties* props_ptr);
extern VkResult gcl_vk_create_instance(void** out_instance);
extern void     gcl_vk_destroy_instance(void* instance);
extern VkResult gcl_vk_enumerate_physical_devices(void* instance, uint32_t* count_ptr, void** out_devs);
extern VkResult gcl_vk_get_physical_device_properties(const void* phys, VkPhysicalDeviceProperties* props);
extern VkResult gcl_vk_get_physical_device_properties2(const void* phys, VkPhysicalDeviceProperties2* props2);
extern VkResult gcl_vk_get_physical_device_memory_properties(const void* phys, VkPhysicalDeviceMemoryProperties* mem_props);
extern VkResult gcl_vk_get_physical_device_queue_family_properties(const void* phys, uint32_t* count_ptr, VkQueueFamilyProperties* props_ptr);
extern VkResult gcl_vk_create_device(const void* phys, void** out_device);
extern void     gcl_vk_destroy_device(void* device);
extern VkResult gcl_vk_get_device_queue(void* device, uint32_t queue_family_index, uint32_t queue_index, void** out_queue);
extern VkResult gcl_vk_allocate_memory(const void* device, uint64_t allocation_size, uint32_t memory_type_index,
                                       uint8_t* external_backing, size_t external_cap, uint64_t* out_mem);
extern uint8_t* gcl_vk_free_memory(const void* device, uint64_t memory);
extern VkResult gcl_vk_map_memory(const void* device, uint64_t memory, uint64_t offset, uint64_t size, void** out_data);
extern VkResult gcl_vk_unmap_memory(const void* device, uint64_t memory);
extern VkResult gcl_vk_get_memory_host_ptr(const void* device, uint64_t memory, uint8_t** out_ptr, size_t* out_cap);
extern VkResult gcl_vk_create_buffer(const void* device, uint64_t size, uint32_t usage, uint64_t* out_buffer);
extern void     gcl_vk_destroy_buffer(const void* device, uint64_t buffer);
extern VkResult gcl_vk_get_buffer_memory_requirements(const void* device, uint64_t buffer, VkMemoryRequirements* out_req);
extern VkResult gcl_vk_bind_buffer_memory(const void* device, uint64_t buffer, uint64_t memory, uint64_t memory_offset);
extern VkResult gcl_vk_create_image(const void* device, uint32_t image_type, uint32_t format,
                                    uint32_t width, uint32_t height, uint32_t depth,
                                    uint32_t mip_levels, uint32_t array_layers, uint32_t usage, uint64_t* out_image);
extern void     gcl_vk_destroy_image(const void* device, uint64_t image);
extern VkResult gcl_vk_get_image_memory_requirements(const void* device, uint64_t image, VkMemoryRequirements* out_req);
extern VkResult gcl_vk_bind_image_memory(const void* device, uint64_t image, uint64_t memory, uint64_t memory_offset);
extern VkResult gcl_vk_create_shader_module(const void* device, size_t code_size, const uint32_t* code, uint64_t* out_module);
extern void     gcl_vk_destroy_shader_module(const void* device, uint64_t module);
extern VkResult gcl_vk_inspect_shader_module(const void* device, uint64_t module, GclSpirvInspection* out_info);
extern VkResult gcl_vk_create_pipeline_layout(const void* device, uint64_t* out_layout);
extern void     gcl_vk_destroy_pipeline_layout(const void* device, uint64_t layout);
extern VkResult gcl_vk_create_compute_pipeline(const void* device, uint64_t shader_module, uint64_t layout, uint64_t* out_pipeline);
extern void     gcl_vk_destroy_pipeline(const void* device, uint64_t pipeline);
extern VkResult gcl_vk_create_command_pool(const void* device, uint32_t queue_family_index, uint64_t* out_pool);
extern void     gcl_vk_destroy_command_pool(const void* device, uint64_t pool);
extern VkResult gcl_vk_allocate_command_buffers(const void* device, uint64_t pool, uint32_t count, void** out_cmds);
extern void     gcl_vk_free_command_buffers(const void* device, uint64_t pool, uint32_t count, void* const* cmds);
extern VkResult gcl_vk_begin_command_buffer(void* cmd);
extern VkResult gcl_vk_end_command_buffer(void* cmd);
extern VkResult gcl_vk_cmd_bind_pipeline(void* cmd, uint32_t bind_point, uint64_t pipeline);
extern VkResult gcl_vk_cmd_dispatch(void* cmd, uint32_t group_x, uint32_t group_y, uint32_t group_z);
extern VkResult gcl_vk_cmd_copy_buffer(void* cmd, uint64_t src_buffer, uint64_t dst_buffer,
                                       uint32_t region_count, const VkBufferCopy* regions);
extern VkResult gcl_vk_create_fence(const void* device, uint32_t flags, uint64_t* out_fence);
extern void     gcl_vk_destroy_fence(const void* device, uint64_t fence);
extern VkResult gcl_vk_get_fence_status(const void* device, uint64_t fence);
extern VkResult gcl_vk_reset_fences(const void* device, uint32_t count, const uint64_t* fences);
extern VkResult gcl_vk_wait_for_fences(const void* device, uint32_t count, const uint64_t* fences, uint32_t wait_all);
extern VkResult gcl_vk_create_semaphore(const void* device, uint64_t* out_sem);
extern void     gcl_vk_destroy_semaphore(const void* device, uint64_t sem);
extern VkResult gcl_vk_queue_submit_batch(void* queue, uint32_t cmd_count, void* const* cmd_buffers,
                                          uint32_t signal_sem_count, const uint64_t* signal_sems, uint64_t fence);
extern VkResult gcl_vk_queue_wait_idle(const void* queue);
extern VkResult gcl_vk_device_wait_idle(const void* device);
extern VkResult gcl_vk_create_win32_surface(const void* instance, size_t hinstance, size_t hwnd,
                                            uint32_t width, uint32_t height, uint64_t* out_surface);
extern void     gcl_vk_destroy_surface(const void* instance, uint64_t surface);
extern VkResult gcl_vk_get_physical_device_surface_support(const void* phys, uint32_t queue_family_index,
                                                           uint64_t surface, uint32_t* out_supported);
extern VkResult gcl_vk_get_physical_device_surface_capabilities(const void* phys, uint64_t surface,
                                                                VkSurfaceCapabilitiesKHR* out_caps);
extern VkResult gcl_vk_get_physical_device_surface_formats(const void* phys, uint64_t surface,
                                                           uint32_t* count_ptr, VkSurfaceFormatKHR* out_formats);
extern VkResult gcl_vk_get_physical_device_surface_present_modes(const void* phys, uint64_t surface,
                                                                 uint32_t* count_ptr, uint32_t* out_modes);
extern VkResult gcl_vk_create_swapchain(const void* device, uint64_t surface, uint32_t min_image_count,
                                        uint32_t image_format, uint32_t image_color_space,
                                        uint32_t width, uint32_t height, uint32_t image_usage,
                                        uint32_t present_mode, uint64_t* out_swapchain);
extern void     gcl_vk_destroy_swapchain(const void* device, uint64_t swapchain);
extern VkResult gcl_vk_get_swapchain_images(const void* device, uint64_t swapchain,
                                            uint32_t* count_ptr, uint64_t* out_images);
extern VkResult gcl_vk_acquire_next_image(const void* device, uint64_t swapchain, uint64_t semaphore,
                                          uint64_t fence, uint32_t* out_image_index);
extern VkResult gcl_vk_queue_present(const void* queue, uint32_t wait_sem_count, const uint64_t* wait_sems,
                                     uint32_t swapchain_count, const uint64_t* swapchains,
                                     const uint32_t* image_indices, VkResult* results);
extern VkResult gcl_vk_get_memory_win32_handle(const void* device, uint64_t memory, uint32_t handle_type,
                                               void** out_handle);
extern VkResult gcl_vk_get_memory_win32_handle_properties(const void* device, uint32_t handle_type,
                                                          const void* handle,
                                                          VkMemoryWin32HandlePropertiesKHR* out_props);
extern VkResult gcl_vk_translate_spirv_to_ptx(const uint32_t* spirv_words, size_t word_count,
                                              uint8_t* out_ptx, size_t out_ptx_cap,
                                              size_t* out_ptx_len, GclPtxMeta* out_meta);
extern VkResult gcl_vk_create_descriptor_set_layout(const void* device, uint32_t binding_count,
                                                    const GclDescriptorBindingDesc* bindings,
                                                    uint64_t* out_layout);
extern void     gcl_vk_destroy_descriptor_set_layout(const void* device, uint64_t layout);
extern VkResult gcl_vk_create_descriptor_pool(const void* device, uint32_t max_sets, uint64_t* out_pool);
extern void     gcl_vk_destroy_descriptor_pool(const void* device, uint64_t pool);
extern VkResult gcl_vk_allocate_descriptor_sets(const void* device, uint64_t pool, uint32_t set_count,
                                                const uint64_t* layouts, uint64_t* out_sets);
extern VkResult gcl_vk_update_descriptor_set_buffer(const void* device, uint64_t dst_set, uint32_t dst_binding,
                                                    uint64_t buffer, uint64_t offset, uint64_t range);
extern VkResult gcl_vk_get_descriptor_set_buffer(const void* device, uint64_t set, uint32_t binding,
                                                 uint64_t* out_buffer, uint64_t* out_offset, uint64_t* out_range);
extern VkResult gcl_vk_cmd_bind_descriptor_sets(void* cmd, uint32_t bind_point, uint64_t layout,
                                                uint32_t first_set, uint32_t set_count, const uint64_t* sets);
extern VkResult gcl_vk_cmd_push_constants(void* cmd, uint64_t layout, uint32_t stage_flags,
                                          uint32_t offset, uint32_t size, const uint8_t* values);
extern VkResult gcl_vk_create_image_view(const void* device, uint64_t image, uint32_t view_type,
                                         uint32_t format, uint64_t* out_view);
extern void     gcl_vk_destroy_image_view(const void* device, uint64_t view);
extern VkResult gcl_vk_create_render_pass(const void* device, uint32_t attachment_count,
                                          uint32_t color_format, uint32_t load_op,
                                          uint32_t store_op, uint64_t* out_rp);
extern void     gcl_vk_destroy_render_pass(const void* device, uint64_t render_pass);
extern VkResult gcl_vk_create_framebuffer(const void* device, uint64_t render_pass,
                                          uint32_t attachment_count, const uint64_t* attachments,
                                          uint32_t width, uint32_t height, uint32_t layers,
                                          uint64_t* out_fb);
extern void     gcl_vk_destroy_framebuffer(const void* device, uint64_t framebuffer);
extern VkResult gcl_vk_create_graphics_pipeline(const void* device, uint64_t vert_shader,
                                                uint64_t frag_shader, uint64_t layout,
                                                uint64_t render_pass, uint64_t* out_pipeline);
extern VkResult gcl_vk_cmd_begin_render_pass(void* cmd, uint64_t render_pass, uint64_t framebuffer,
                                             uint32_t has_clear_color, const float* clear_rgba);
extern VkResult gcl_vk_cmd_bind_vertex_buffers(void* cmd, uint32_t first_binding, uint32_t binding_count,
                                               const uint64_t* buffers, const uint64_t* offsets);
extern VkResult gcl_vk_cmd_draw(void* cmd, uint32_t vertex_count, uint32_t instance_count,
                                uint32_t first_vertex, uint32_t first_instance);
extern VkResult gcl_vk_cmd_end_render_pass(void* cmd);

/* Optional dynamic nvcuda.dll probe & live VRAM backing for GCL6 GPUs */
typedef uint64_t CUdeviceptr;
typedef int      CUdevice;
typedef void*    CUcontext;
typedef void*    CUmodule;
typedef void*    CUfunction;
typedef void*    CUstream;

typedef int (*pfn_cuInit)(unsigned int);
typedef int (*pfn_cuDeviceGetCount)(int*);
typedef int (*pfn_cuDeviceGet)(CUdevice*, int);
typedef int (*pfn_cuDeviceGetName)(char*, int, int);
typedef int (*pfn_cuDeviceGetPCIBusId)(char*, int, int);
typedef int (*pfn_cuDeviceTotalMem_v2)(size_t*, int);
typedef int (*pfn_gclQueryPciIds)(int, uint32_t*, uint32_t*);
typedef int (*pfn_cuDevicePrimaryCtxRetain)(CUcontext*, CUdevice);
typedef int (*pfn_cuCtxCreate_v2)(CUcontext*, unsigned int, CUdevice);
typedef int (*pfn_cuCtxSetCurrent)(CUcontext);
typedef int (*pfn_cuCtxGetCurrent)(CUcontext*);
typedef int (*pfn_cuCtxSynchronize)(void);
typedef int (*pfn_cuMemAlloc_v2)(CUdeviceptr*, size_t);
typedef int (*pfn_cuMemFree_v2)(CUdeviceptr);
typedef int (*pfn_cuMemcpyHtoD_v2)(CUdeviceptr, const void*, size_t);
typedef int (*pfn_cuMemcpyDtoH_v2)(void*, CUdeviceptr, size_t);
typedef int (*pfn_cuMemcpyDtoD_v2)(CUdeviceptr, CUdeviceptr, size_t);
typedef int (*pfn_cuModuleLoadData)(CUmodule*, const void*);
typedef int (*pfn_cuModuleUnload)(CUmodule);
typedef int (*pfn_cuModuleGetFunction)(CUfunction*, CUmodule, const char*);
typedef int (*pfn_cuLaunchKernel)(CUfunction, unsigned int, unsigned int, unsigned int,
                                  unsigned int, unsigned int, unsigned int,
                                  unsigned int, CUstream, void**, void**);

#define GCL_CUDA_MAX_MEMS    64
#define GCL_CUDA_MAX_BUFS    128
#define GCL_CUDA_MAX_CBS     64
#define GCL_CUDA_MAX_CMDS    64
#define GCL_CUDA_MAX_SHADERS 64
#define GCL_CUDA_MAX_PIPES   64
#define GCL_CUDA_MAX_SETS    4

#define GCL_CUDA_CMD_COPY           1
#define GCL_CUDA_CMD_BIND_PIPELINE  2
#define GCL_CUDA_CMD_BIND_DESC_SETS 3
#define GCL_CUDA_CMD_DISPATCH       4
#define GCL_CUDA_CMD_PUSH_CONSTANTS 5
#define GCL_CUDA_MAX_PUSH_CONSTANTS 128

typedef struct GclCudaMemEntry {
    int            active;
    VkDevice       device;
    VkDeviceMemory memory;
    CUdeviceptr    dptr;
    uint64_t       size;
    uint32_t       mem_type;
} GclCudaMemEntry;

typedef struct GclCudaBufEntry {
    int            active;
    VkDevice       device;
    VkBuffer       buffer;
    VkDeviceMemory memory;
    uint64_t       mem_offset;
} GclCudaBufEntry;

typedef struct GclCudaShaderEntry {
    int            active;
    VkDevice       device;
    VkShaderModule module;
    uint32_t*      words;
    size_t         word_count;
} GclCudaShaderEntry;

typedef struct GclCudaPipeEntry {
    int        active;
    VkDevice   device;
    VkPipeline pipeline;
    char*      ptx;
    size_t     ptx_len;
    GclPtxMeta meta;
    CUmodule   cu_mod;
    CUfunction cu_func;
} GclCudaPipeEntry;

typedef struct GclCudaCmdRec {
    uint32_t kind;
    union {
        struct {
            VkBuffer src_buf;
            VkBuffer dst_buf;
            uint64_t src_off;
            uint64_t dst_off;
            uint64_t size;
        } copy;
        struct {
            uint32_t   bind_point;
            VkPipeline pipeline;
        } bind_pipe;
        struct {
            uint32_t        bind_point;
            uint32_t        first_set;
            uint32_t        set_count;
            VkDescriptorSet sets[GCL_CUDA_MAX_SETS];
        } bind_sets;
        struct {
            uint32_t gx;
            uint32_t gy;
            uint32_t gz;
        } dispatch;
        struct {
            uint32_t offset;
            uint32_t size;
            uint8_t  data[GCL_CUDA_MAX_PUSH_CONSTANTS];
        } push_const;
    } u;
} GclCudaCmdRec;

typedef struct GclCudaCbEntry {
    int             active;
    VkCommandBuffer cmd;
    VkDevice        device;
    uint32_t        count;
    GclCudaCmdRec   cmds[GCL_CUDA_MAX_CMDS];
} GclCudaCbEntry;

typedef struct GclCudaState {
    int                          active;
    CUdevice                     dev;
    CUcontext                    ctx;
    pfn_cuCtxSetCurrent          f_ctx_set_current;
    pfn_cuCtxGetCurrent          f_ctx_get_current;
    pfn_cuCtxSynchronize         f_ctx_sync;
    pfn_cuMemAlloc_v2            f_mem_alloc;
    pfn_cuMemFree_v2             f_mem_free;
    pfn_cuMemcpyHtoD_v2          f_memcpy_htod;
    pfn_cuMemcpyDtoH_v2          f_memcpy_dtoh;
    pfn_cuMemcpyDtoD_v2          f_memcpy_dtod;
    pfn_cuModuleLoadData         f_mod_load_data;
    pfn_cuModuleUnload           f_mod_unload;
    pfn_cuModuleGetFunction      f_mod_get_func;
    pfn_cuLaunchKernel           f_launch_kernel;
    uint32_t                     vram_alloc_count;
    uint32_t                     htod_count;
    uint32_t                     dtod_count;
    uint32_t                     dtoh_count;
    uint32_t                     sync_count;
    uint32_t                     dispatch_count;
    CUdeviceptr                  pc_dptr;
} GclCudaState;

static GclCudaState       g_cuda;
static SRWLOCK            g_cuda_lock = SRWLOCK_INIT;
static GclCudaMemEntry    g_cuda_mems[GCL_CUDA_MAX_MEMS];
static GclCudaBufEntry    g_cuda_bufs[GCL_CUDA_MAX_BUFS];
static GclCudaCbEntry     g_cuda_cbs[GCL_CUDA_MAX_CBS];
static GclCudaShaderEntry g_cuda_shaders[GCL_CUDA_MAX_SHADERS];
static GclCudaPipeEntry   g_cuda_pipes[GCL_CUDA_MAX_PIPES];

static int ensure_cuda_ctx(void) {
    if (!g_cuda.active || !g_cuda.ctx || !g_cuda.f_ctx_set_current) return 0;
    if (g_cuda.f_ctx_get_current) {
        CUcontext cur = NULL;
        if (g_cuda.f_ctx_get_current(&cur) == 0 && cur == g_cuda.ctx) {
            return 1;
        }
    }
    return g_cuda.f_ctx_set_current(g_cuda.ctx) == 0;
}

static GclCudaMemEntry* cuda_find_mem_locked(VkDevice device, VkDeviceMemory memory) {
    for (int i = 0; i < GCL_CUDA_MAX_MEMS; i++) {
        if (g_cuda_mems[i].active && g_cuda_mems[i].device == device && g_cuda_mems[i].memory == memory) {
            return &g_cuda_mems[i];
        }
    }
    return NULL;
}

static GclCudaBufEntry* cuda_find_buf_locked(VkDevice device, VkBuffer buffer) {
    for (int i = 0; i < GCL_CUDA_MAX_BUFS; i++) {
        if (g_cuda_bufs[i].active && g_cuda_bufs[i].device == device && g_cuda_bufs[i].buffer == buffer) {
            return &g_cuda_bufs[i];
        }
    }
    return NULL;
}

static GclCudaCbEntry* cuda_find_cb_locked(VkCommandBuffer cmd) {
    for (int i = 0; i < GCL_CUDA_MAX_CBS; i++) {
        if (g_cuda_cbs[i].active && g_cuda_cbs[i].cmd == cmd) {
            return &g_cuda_cbs[i];
        }
    }
    return NULL;
}

static GclCudaShaderEntry* cuda_find_shader_locked(VkDevice device, VkShaderModule module) {
    for (int i = 0; i < GCL_CUDA_MAX_SHADERS; i++) {
        if (g_cuda_shaders[i].active && g_cuda_shaders[i].device == device && g_cuda_shaders[i].module == module) {
            return &g_cuda_shaders[i];
        }
    }
    return NULL;
}

static GclCudaPipeEntry* cuda_find_pipe_locked(VkDevice device, VkPipeline pipeline) {
    for (int i = 0; i < GCL_CUDA_MAX_PIPES; i++) {
        if (g_cuda_pipes[i].active && g_cuda_pipes[i].device == device && g_cuda_pipes[i].pipeline == pipeline) {
            return &g_cuda_pipes[i];
        }
    }
    return NULL;
}

static INIT_ONCE g_probe_once = INIT_ONCE_STATIC_INIT;

static BOOL CALLBACK probe_adapters_once(PINIT_ONCE init_once, PVOID param, PVOID* ctx) {
    (void)init_once;
    (void)param;
    (void)ctx;

    int registered = 0;
    HMODULE hcu = LoadLibraryA("nvcuda.dll");
    if (hcu != NULL) {
        pfn_cuInit f_init = (pfn_cuInit)GetProcAddress(hcu, "cuInit");
        pfn_cuDeviceGetCount f_cnt = (pfn_cuDeviceGetCount)GetProcAddress(hcu, "cuDeviceGetCount");
        pfn_cuDeviceGetName f_name = (pfn_cuDeviceGetName)GetProcAddress(hcu, "cuDeviceGetName");
        pfn_cuDeviceGetPCIBusId f_bdf = (pfn_cuDeviceGetPCIBusId)GetProcAddress(hcu, "cuDeviceGetPCIBusId");
        pfn_cuDeviceTotalMem_v2 f_mem = (pfn_cuDeviceTotalMem_v2)GetProcAddress(hcu, "cuDeviceTotalMem_v2");
        pfn_gclQueryPciIds f_pci = (pfn_gclQueryPciIds)GetProcAddress(hcu, "gclQueryPciIds");

        int count = 0;
        if (f_init && f_cnt && f_init(0) == 0 && f_cnt(&count) == 0 && count > 0) {
            gcl_vk_clear_adapters();
            if (count > 16) count = 16;
            for (int i = 0; i < count; i++) {
                char name[256] = "GCL6 Live NVIDIA GPU";
                char bdf[64] = "";
                size_t total_mem = (size_t)8ULL * 1024ULL * 1024ULL * 1024ULL;
                uint32_t dom = 0, bus = (uint32_t)(i + 1), dev = 0, fn = 0;
                uint32_t pci_dev_id = 0x2684;
                uint32_t pci_subsys = 0;

                if (f_name) f_name(name, (int)sizeof(name), i);
                if (f_mem) f_mem(&total_mem, i);
                if (f_bdf && f_bdf(bdf, (int)sizeof(bdf), i) == 0) {
                    gcl_vk_parse_pci_bdf(bdf, &dom, &bus, &dev, &fn);
                }
                if (f_pci) {
                    f_pci(i, &pci_dev_id, &pci_subsys);
                }
                if (gcl_vk_register_adapter(0x10DE, pci_dev_id & 0xFFFF, name, (uint64_t)total_mem,
                                            dom, bus, dev, fn, (uint32_t)i, 0) == VK_SUCCESS) {
                    registered++;
                }
            }

            /* Wire live CUDA context for DEVICE_LOCAL VRAM backing & D2D copies */
            pfn_cuDeviceGet f_dev_get = (pfn_cuDeviceGet)GetProcAddress(hcu, "cuDeviceGet");
            pfn_cuDevicePrimaryCtxRetain f_pctx = (pfn_cuDevicePrimaryCtxRetain)GetProcAddress(hcu, "cuDevicePrimaryCtxRetain");
            pfn_cuCtxCreate_v2 f_ctx_create = (pfn_cuCtxCreate_v2)GetProcAddress(hcu, "cuCtxCreate_v2");
            pfn_cuCtxSetCurrent f_ctx_set = (pfn_cuCtxSetCurrent)GetProcAddress(hcu, "cuCtxSetCurrent");
            pfn_cuCtxGetCurrent f_ctx_get = (pfn_cuCtxGetCurrent)GetProcAddress(hcu, "cuCtxGetCurrent");
            pfn_cuCtxSynchronize f_ctx_sync = (pfn_cuCtxSynchronize)GetProcAddress(hcu, "cuCtxSynchronize");
            pfn_cuMemAlloc_v2 f_alloc = (pfn_cuMemAlloc_v2)GetProcAddress(hcu, "cuMemAlloc_v2");
            pfn_cuMemFree_v2 f_free = (pfn_cuMemFree_v2)GetProcAddress(hcu, "cuMemFree_v2");
            pfn_cuMemcpyHtoD_v2 f_htod = (pfn_cuMemcpyHtoD_v2)GetProcAddress(hcu, "cuMemcpyHtoD_v2");
            pfn_cuMemcpyDtoH_v2 f_dtoh = (pfn_cuMemcpyDtoH_v2)GetProcAddress(hcu, "cuMemcpyDtoH_v2");
            pfn_cuMemcpyDtoD_v2 f_dtod = (pfn_cuMemcpyDtoD_v2)GetProcAddress(hcu, "cuMemcpyDtoD_v2");
            pfn_cuModuleLoadData f_mod_load = (pfn_cuModuleLoadData)GetProcAddress(hcu, "cuModuleLoadData");
            pfn_cuModuleUnload f_mod_unload = (pfn_cuModuleUnload)GetProcAddress(hcu, "cuModuleUnload");
            pfn_cuModuleGetFunction f_mod_func = (pfn_cuModuleGetFunction)GetProcAddress(hcu, "cuModuleGetFunction");
            pfn_cuLaunchKernel f_launch = (pfn_cuLaunchKernel)GetProcAddress(hcu, "cuLaunchKernel");

            if (f_dev_get && (f_pctx || f_ctx_create) && f_ctx_set && f_ctx_sync &&
                f_alloc && f_free && f_htod && f_dtoh && f_dtod) {
                CUdevice cu_dev = 0;
                if (f_dev_get(&cu_dev, 0) == 0) {
                    CUcontext cu_ctx = NULL;
                    if (f_pctx && f_pctx(&cu_ctx, cu_dev) != 0) {
                        cu_ctx = NULL;
                    }
                    if (!cu_ctx && f_ctx_create && f_ctx_create(&cu_ctx, 0, cu_dev) != 0) {
                        cu_ctx = NULL;
                    }
                    if (cu_ctx && f_ctx_set(cu_ctx) == 0) {
                        g_cuda.dev = cu_dev;
                        g_cuda.ctx = cu_ctx;
                        g_cuda.f_ctx_set_current = f_ctx_set;
                        g_cuda.f_ctx_get_current = f_ctx_get;
                        g_cuda.f_ctx_sync = f_ctx_sync;
                        g_cuda.f_mem_alloc = f_alloc;
                        g_cuda.f_mem_free = f_free;
                        g_cuda.f_memcpy_htod = f_htod;
                        g_cuda.f_memcpy_dtoh = f_dtoh;
                        g_cuda.f_memcpy_dtod = f_dtod;
                        g_cuda.f_mod_load_data = f_mod_load;
                        g_cuda.f_mod_unload = f_mod_unload;
                        g_cuda.f_mod_get_func = f_mod_func;
                        g_cuda.f_launch_kernel = f_launch;
                        g_cuda.active = 1;
                    }
                }
            }
        }
    }

    if (registered == 0) {
        gcl_vk_init_virtual_adapters();
    }
    return TRUE;
}

static void ensure_probed(void) {
    InitOnceExecuteOnce(&g_probe_once, probe_adapters_once, NULL, NULL);
}

/* Forward declarations for dispatch table */
VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vkGetInstanceProcAddr(VkInstance instance, const char* pName);
VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vkGetDeviceProcAddr(VkDevice device, const char* pName);

VKAPI_ATTR VkResult VKAPI_CALL vkEnumerateInstanceVersion(uint32_t* pApiVersion) {
    return gcl_vk_enumerate_instance_version(pApiVersion);
}

VKAPI_ATTR VkResult VKAPI_CALL vkEnumerateInstanceExtensionProperties(
    const char* pLayerName, uint32_t* pPropertyCount, VkExtensionProperties* pProperties) {
    (void)pLayerName;
    return gcl_vk_enumerate_instance_extensions(pPropertyCount, pProperties);
}

VKAPI_ATTR VkResult VKAPI_CALL vkEnumerateInstanceLayerProperties(
    uint32_t* pPropertyCount, VkLayerProperties* pProperties) {
    (void)pProperties;
    if (!pPropertyCount) return VK_ERROR_INITIALIZATION_FAILED;
    *pPropertyCount = 0;
    return VK_SUCCESS;
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateInstance(
    const VkInstanceCreateInfo* pCreateInfo, const VkAllocationCallbacks* pAllocator, VkInstance* pInstance) {
    (void)pCreateInfo;
    (void)pAllocator;
    ensure_probed();
    return gcl_vk_create_instance((void**)pInstance);
}

VKAPI_ATTR void VKAPI_CALL vkDestroyInstance(VkInstance instance, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    gcl_vk_destroy_instance((void*)instance);
}

VKAPI_ATTR VkResult VKAPI_CALL vkEnumeratePhysicalDevices(
    VkInstance instance, uint32_t* pPhysicalDeviceCount, VkPhysicalDevice* pPhysicalDevices) {
    return gcl_vk_enumerate_physical_devices((void*)instance, pPhysicalDeviceCount, (void**)pPhysicalDevices);
}

VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceProperties(
    VkPhysicalDevice physicalDevice, VkPhysicalDeviceProperties* pProperties) {
    gcl_vk_get_physical_device_properties((const void*)physicalDevice, pProperties);
}

VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceProperties2(
    VkPhysicalDevice physicalDevice, VkPhysicalDeviceProperties2* pProperties) {
    gcl_vk_get_physical_device_properties2((const void*)physicalDevice, pProperties);
}

VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceFeatures(
    VkPhysicalDevice physicalDevice, VkPhysicalDeviceFeatures* pFeatures) {
    (void)physicalDevice;
    if (!pFeatures) return;
    memset(pFeatures, 0, sizeof(*pFeatures));
    for (int i = 0; i < 55; i++) pFeatures->features[i] = 1;
}

VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceFeatures2(
    VkPhysicalDevice physicalDevice, VkPhysicalDeviceFeatures2* pFeatures) {
    if (!pFeatures) return;
    vkGetPhysicalDeviceFeatures(physicalDevice, &pFeatures->features);
}

VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceMemoryProperties(
    VkPhysicalDevice physicalDevice, VkPhysicalDeviceMemoryProperties* pMemoryProperties) {
    gcl_vk_get_physical_device_memory_properties((const void*)physicalDevice, pMemoryProperties);
}

VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceMemoryProperties2(
    VkPhysicalDevice physicalDevice, VkPhysicalDeviceMemoryProperties2* pMemoryProperties) {
    if (!pMemoryProperties) return;
    gcl_vk_get_physical_device_memory_properties((const void*)physicalDevice, &pMemoryProperties->memoryProperties);
}

VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceQueueFamilyProperties(
    VkPhysicalDevice physicalDevice, uint32_t* pQueueFamilyPropertyCount, VkQueueFamilyProperties* pQueueFamilyProperties) {
    gcl_vk_get_physical_device_queue_family_properties((const void*)physicalDevice, pQueueFamilyPropertyCount, pQueueFamilyProperties);
}

VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceQueueFamilyProperties2(
    VkPhysicalDevice physicalDevice, uint32_t* pQueueFamilyPropertyCount, VkQueueFamilyProperties2* pQueueFamilyProperties) {
    if (!pQueueFamilyPropertyCount) return;
    if (!pQueueFamilyProperties) {
        gcl_vk_get_physical_device_queue_family_properties((const void*)physicalDevice, pQueueFamilyPropertyCount, NULL);
        return;
    }
    VkQueueFamilyProperties tmp[4];
    uint32_t n = *pQueueFamilyPropertyCount;
    if (n > 4) n = 4;
    gcl_vk_get_physical_device_queue_family_properties((const void*)physicalDevice, &n, tmp);
    for (uint32_t i = 0; i < n; i++) {
        pQueueFamilyProperties[i].queueFamilyProperties = tmp[i];
    }
    *pQueueFamilyPropertyCount = n;
}

VKAPI_ATTR VkResult VKAPI_CALL vkEnumerateDeviceExtensionProperties(
    VkPhysicalDevice physicalDevice, const char* pLayerName, uint32_t* pPropertyCount, VkExtensionProperties* pProperties) {
    (void)physicalDevice;
    (void)pLayerName;
    return gcl_vk_enumerate_device_extensions(pPropertyCount, pProperties);
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateDevice(
    VkPhysicalDevice physicalDevice, const VkDeviceCreateInfo* pCreateInfo,
    const VkAllocationCallbacks* pAllocator, VkDevice* pDevice) {
    (void)pCreateInfo;
    (void)pAllocator;
    return gcl_vk_create_device((const void*)physicalDevice, (void**)pDevice);
}

VKAPI_ATTR void VKAPI_CALL vkDestroyDevice(VkDevice device, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    AcquireSRWLockExclusive(&g_cuda_lock);
    for (int i = 0; i < GCL_CUDA_MAX_MEMS; i++) {
        if (g_cuda_mems[i].active && g_cuda_mems[i].device == device) {
            if (g_cuda_mems[i].dptr != 0 && ensure_cuda_ctx()) {
                g_cuda.f_mem_free(g_cuda_mems[i].dptr);
            }
            g_cuda_mems[i].active = 0;
        }
    }
    for (int i = 0; i < GCL_CUDA_MAX_BUFS; i++) {
        if (g_cuda_bufs[i].active && g_cuda_bufs[i].device == device) {
            g_cuda_bufs[i].active = 0;
        }
    }
    for (int i = 0; i < GCL_CUDA_MAX_CBS; i++) {
        if (g_cuda_cbs[i].active && g_cuda_cbs[i].device == device) {
            g_cuda_cbs[i].active = 0;
        }
    }
    for (int i = 0; i < GCL_CUDA_MAX_PIPES; i++) {
        if (g_cuda_pipes[i].active && g_cuda_pipes[i].device == device) {
            if (g_cuda_pipes[i].cu_mod && g_cuda.f_mod_unload && ensure_cuda_ctx()) {
                g_cuda.f_mod_unload(g_cuda_pipes[i].cu_mod);
            }
            if (g_cuda_pipes[i].ptx) {
                HeapFree(GetProcessHeap(), 0, g_cuda_pipes[i].ptx);
            }
            memset(&g_cuda_pipes[i], 0, sizeof(g_cuda_pipes[i]));
        }
    }
    for (int i = 0; i < GCL_CUDA_MAX_SHADERS; i++) {
        if (g_cuda_shaders[i].active && g_cuda_shaders[i].device == device) {
            if (g_cuda_shaders[i].words) {
                HeapFree(GetProcessHeap(), 0, g_cuda_shaders[i].words);
            }
            memset(&g_cuda_shaders[i], 0, sizeof(g_cuda_shaders[i]));
        }
    }
    ReleaseSRWLockExclusive(&g_cuda_lock);
    gcl_vk_destroy_device((void*)device);
}

VKAPI_ATTR void VKAPI_CALL vkGetDeviceQueue(
    VkDevice device, uint32_t queueFamilyIndex, uint32_t queueIndex, VkQueue* pQueue) {
    gcl_vk_get_device_queue((void*)device, queueFamilyIndex, queueIndex, (void**)pQueue);
}

VKAPI_ATTR VkResult VKAPI_CALL vkAllocateMemory(
    VkDevice device, const VkMemoryAllocateInfo* pAllocateInfo,
    const VkAllocationCallbacks* pAllocator, VkDeviceMemory* pMemory) {
    (void)pAllocator;
    if (!pAllocateInfo || !pMemory) return VK_ERROR_OUT_OF_HOST_MEMORY;
    uint8_t* ext = NULL;
    size_t ext_cap = 0;
    if (pAllocateInfo->allocationSize > 4096 && pAllocateInfo->allocationSize <= (64ULL * 1024ULL * 1024ULL)) {
        ext = (uint8_t*)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, (SIZE_T)pAllocateInfo->allocationSize);
        if (!ext) return VK_ERROR_OUT_OF_HOST_MEMORY;
        ext_cap = (size_t)pAllocateInfo->allocationSize;
    }
    VkResult rc = gcl_vk_allocate_memory((const void*)device, pAllocateInfo->allocationSize,
                                         pAllocateInfo->memoryTypeIndex, ext, ext_cap, pMemory);
    if (rc != VK_SUCCESS) {
        if (ext != NULL) HeapFree(GetProcessHeap(), 0, ext);
        return rc;
    }

    /* Back DEVICE_LOCAL allocations (types 0 and 3) with real CUDA VRAM when active */
    int is_device_local = (pAllocateInfo->memoryTypeIndex == 0 || pAllocateInfo->memoryTypeIndex == 3);
    if (is_device_local && pAllocateInfo->allocationSize > 0 && ensure_cuda_ctx()) {
        CUdeviceptr dptr = 0;
        if (g_cuda.f_mem_alloc(&dptr, (size_t)pAllocateInfo->allocationSize) == 0 && dptr != 0) {
            AcquireSRWLockExclusive(&g_cuda_lock);
            int stored = 0;
            for (int i = 0; i < GCL_CUDA_MAX_MEMS; i++) {
                if (!g_cuda_mems[i].active) {
                    g_cuda_mems[i].active = 1;
                    g_cuda_mems[i].device = device;
                    g_cuda_mems[i].memory = *pMemory;
                    g_cuda_mems[i].dptr = dptr;
                    g_cuda_mems[i].size = pAllocateInfo->allocationSize;
                    g_cuda_mems[i].mem_type = pAllocateInfo->memoryTypeIndex;
                    g_cuda.vram_alloc_count++;
                    stored = 1;
                    break;
                }
            }
            ReleaseSRWLockExclusive(&g_cuda_lock);
            if (!stored) {
                g_cuda.f_mem_free(dptr);
            }
        }
    }
    return rc;
}

VKAPI_ATTR void VKAPI_CALL vkFreeMemory(
    VkDevice device, VkDeviceMemory memory, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    CUdeviceptr dptr = 0;
    AcquireSRWLockExclusive(&g_cuda_lock);
    GclCudaMemEntry* me = cuda_find_mem_locked(device, memory);
    if (me) {
        dptr = me->dptr;
        me->active = 0;
    }
    ReleaseSRWLockExclusive(&g_cuda_lock);
    if (dptr != 0 && ensure_cuda_ctx()) {
        g_cuda.f_mem_free(dptr);
    }

    uint8_t* ext = gcl_vk_free_memory((const void*)device, memory);
    if (ext != NULL) {
        HeapFree(GetProcessHeap(), 0, ext);
    }
}

VKAPI_ATTR VkResult VKAPI_CALL vkMapMemory(
    VkDevice device, VkDeviceMemory memory, VkDeviceSize offset, VkDeviceSize size, VkFlags flags, void** ppData) {
    (void)flags;
    VkResult rc = gcl_vk_map_memory((const void*)device, memory, offset, size, ppData);
    if (rc == VK_SUCCESS && ppData && *ppData) {
        CUdeviceptr dptr = 0;
        uint64_t msize = 0;
        AcquireSRWLockShared(&g_cuda_lock);
        GclCudaMemEntry* me = cuda_find_mem_locked(device, memory);
        if (me) {
            dptr = me->dptr;
            msize = me->size;
        }
        ReleaseSRWLockShared(&g_cuda_lock);
        if (dptr != 0 && offset < msize && ensure_cuda_ctx()) {
            uint64_t eff = (size == UINT64_MAX) ? (msize - offset) : size;
            if (eff > 0 && offset + eff <= msize) {
                g_cuda.f_memcpy_dtoh(*ppData, dptr + offset, (size_t)eff);
            }
        }
    }
    return rc;
}

VKAPI_ATTR void VKAPI_CALL vkUnmapMemory(VkDevice device, VkDeviceMemory memory) {
    CUdeviceptr dptr = 0;
    uint64_t msize = 0;
    AcquireSRWLockShared(&g_cuda_lock);
    GclCudaMemEntry* me = cuda_find_mem_locked(device, memory);
    if (me) {
        dptr = me->dptr;
        msize = me->size;
    }
    ReleaseSRWLockShared(&g_cuda_lock);
    if (dptr != 0 && msize > 0 && ensure_cuda_ctx()) {
        uint8_t* hptr = NULL;
        size_t hcap = 0;
        if (gcl_vk_get_memory_host_ptr((const void*)device, memory, &hptr, &hcap) == VK_SUCCESS && hptr && hcap > 0) {
            size_t sync_sz = (msize < (uint64_t)hcap) ? (size_t)msize : hcap;
            g_cuda.f_memcpy_htod(dptr, hptr, sync_sz);
        }
    }
    gcl_vk_unmap_memory((const void*)device, memory);
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateBuffer(
    VkDevice device, const VkBufferCreateInfo* pCreateInfo,
    const VkAllocationCallbacks* pAllocator, VkBuffer* pBuffer) {
    (void)pAllocator;
    if (!pCreateInfo) return VK_ERROR_OUT_OF_HOST_MEMORY;
    return gcl_vk_create_buffer((const void*)device, pCreateInfo->size, pCreateInfo->usage, pBuffer);
}

VKAPI_ATTR void VKAPI_CALL vkDestroyBuffer(
    VkDevice device, VkBuffer buffer, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    AcquireSRWLockExclusive(&g_cuda_lock);
    GclCudaBufEntry* be = cuda_find_buf_locked(device, buffer);
    if (be) be->active = 0;
    ReleaseSRWLockExclusive(&g_cuda_lock);
    gcl_vk_destroy_buffer((const void*)device, buffer);
}

VKAPI_ATTR void VKAPI_CALL vkGetBufferMemoryRequirements(
    VkDevice device, VkBuffer buffer, VkMemoryRequirements* pMemoryRequirements) {
    gcl_vk_get_buffer_memory_requirements((const void*)device, buffer, pMemoryRequirements);
}

VKAPI_ATTR VkResult VKAPI_CALL vkBindBufferMemory(
    VkDevice device, VkBuffer buffer, VkDeviceMemory memory, VkDeviceSize memoryOffset) {
    VkResult rc = gcl_vk_bind_buffer_memory((const void*)device, buffer, memory, memoryOffset);
    if (rc == VK_SUCCESS) {
        AcquireSRWLockExclusive(&g_cuda_lock);
        GclCudaBufEntry* be = cuda_find_buf_locked(device, buffer);
        if (!be) {
            for (int i = 0; i < GCL_CUDA_MAX_BUFS; i++) {
                if (!g_cuda_bufs[i].active) {
                    be = &g_cuda_bufs[i];
                    break;
                }
            }
        }
        if (be) {
            be->active = 1;
            be->device = device;
            be->buffer = buffer;
            be->memory = memory;
            be->mem_offset = memoryOffset;
        }
        ReleaseSRWLockExclusive(&g_cuda_lock);
    }
    return rc;
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateImage(
    VkDevice device, const VkImageCreateInfo* pCreateInfo,
    const VkAllocationCallbacks* pAllocator, VkImage* pImage) {
    (void)pAllocator;
    if (!pCreateInfo) return VK_ERROR_OUT_OF_HOST_MEMORY;
    return gcl_vk_create_image((const void*)device, pCreateInfo->imageType, pCreateInfo->format,
                               pCreateInfo->extent.width, pCreateInfo->extent.height, pCreateInfo->extent.depth,
                               pCreateInfo->mipLevels, pCreateInfo->arrayLayers, pCreateInfo->usage, pImage);
}

VKAPI_ATTR void VKAPI_CALL vkDestroyImage(
    VkDevice device, VkImage image, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    gcl_vk_destroy_image((const void*)device, image);
}

VKAPI_ATTR void VKAPI_CALL vkGetImageMemoryRequirements(
    VkDevice device, VkImage image, VkMemoryRequirements* pMemoryRequirements) {
    gcl_vk_get_image_memory_requirements((const void*)device, image, pMemoryRequirements);
}

VKAPI_ATTR VkResult VKAPI_CALL vkBindImageMemory(
    VkDevice device, VkImage image, VkDeviceMemory memory, VkDeviceSize memoryOffset) {
    return gcl_vk_bind_image_memory((const void*)device, image, memory, memoryOffset);
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateImageView(
    VkDevice device, const VkImageViewCreateInfo* pCreateInfo,
    const VkAllocationCallbacks* pAllocator, VkImageView* pView) {
    (void)pAllocator;
    if (!pCreateInfo || !pView) return VK_ERROR_OUT_OF_HOST_MEMORY;
    return gcl_vk_create_image_view((const void*)device, pCreateInfo->image,
                                    pCreateInfo->viewType, pCreateInfo->format, pView);
}

VKAPI_ATTR void VKAPI_CALL vkDestroyImageView(
    VkDevice device, VkImageView imageView, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    gcl_vk_destroy_image_view((const void*)device, imageView);
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateRenderPass(
    VkDevice device, const VkRenderPassCreateInfo* pCreateInfo,
    const VkAllocationCallbacks* pAllocator, VkRenderPass* pRenderPass) {
    (void)pAllocator;
    if (!pCreateInfo || !pRenderPass) return VK_ERROR_OUT_OF_HOST_MEMORY;
    uint32_t fmt = 37u; /* VK_FORMAT_R8G8B8A8_UNORM */
    uint32_t load_op = 1u; /* VK_ATTACHMENT_LOAD_OP_CLEAR */
    uint32_t store_op = 0u;
    if (pCreateInfo->attachmentCount > 0 && pCreateInfo->pAttachments) {
        fmt = pCreateInfo->pAttachments[0].format;
        load_op = pCreateInfo->pAttachments[0].loadOp;
        store_op = pCreateInfo->pAttachments[0].storeOp;
    }
    return gcl_vk_create_render_pass((const void*)device, pCreateInfo->attachmentCount,
                                     fmt, load_op, store_op, pRenderPass);
}

VKAPI_ATTR void VKAPI_CALL vkDestroyRenderPass(
    VkDevice device, VkRenderPass renderPass, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    gcl_vk_destroy_render_pass((const void*)device, renderPass);
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateFramebuffer(
    VkDevice device, const VkFramebufferCreateInfo* pCreateInfo,
    const VkAllocationCallbacks* pAllocator, VkFramebuffer* pFramebuffer) {
    (void)pAllocator;
    if (!pCreateInfo || !pFramebuffer) return VK_ERROR_OUT_OF_HOST_MEMORY;
    return gcl_vk_create_framebuffer((const void*)device,
                                     pCreateInfo->renderPass,
                                     pCreateInfo->attachmentCount,
                                     pCreateInfo->pAttachments,
                                     pCreateInfo->width,
                                     pCreateInfo->height,
                                     pCreateInfo->layers,
                                     pFramebuffer);
}

VKAPI_ATTR void VKAPI_CALL vkDestroyFramebuffer(
    VkDevice device, VkFramebuffer framebuffer, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    gcl_vk_destroy_framebuffer((const void*)device, framebuffer);
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateGraphicsPipelines(
    VkDevice device, VkPipelineCache pipelineCache, uint32_t createInfoCount,
    const VkGraphicsPipelineCreateInfo* pCreateInfos, const VkAllocationCallbacks* pAllocator,
    VkPipeline* pPipelines) {
    (void)pipelineCache;
    (void)pAllocator;
    if (!pCreateInfos || !pPipelines || createInfoCount == 0) return VK_ERROR_OUT_OF_HOST_MEMORY;
    for (uint32_t i = 0; i < createInfoCount; i++) {
        VkShaderModule vert_sh = 0;
        VkShaderModule frag_sh = 0;
        if (pCreateInfos[i].stageCount > 0 && pCreateInfos[i].pStages) {
            for (uint32_t s = 0; s < pCreateInfos[i].stageCount; s++) {
                uint32_t stage = pCreateInfos[i].pStages[s].stage;
                VkShaderModule mod = pCreateInfos[i].pStages[s].module;
                if (stage == 0x00000001u) {
                    vert_sh = mod;
                } else if (stage == 0x00000010u) {
                    frag_sh = mod;
                } else if (vert_sh == 0) {
                    vert_sh = mod;
                } else if (frag_sh == 0) {
                    frag_sh = mod;
                }
            }
        }
        VkResult rc = gcl_vk_create_graphics_pipeline((const void*)device,
                                                      vert_sh,
                                                      frag_sh,
                                                      pCreateInfos[i].layout,
                                                      pCreateInfos[i].renderPass,
                                                      &pPipelines[i]);
        if (rc != VK_SUCCESS) return rc;
    }
    return VK_SUCCESS;
}

VKAPI_ATTR void VKAPI_CALL vkCmdBeginRenderPass(
    VkCommandBuffer commandBuffer, const VkRenderPassBeginInfo* pRenderPassBegin, uint32_t contents) {
    (void)contents;
    if (!pRenderPassBegin) return;
    uint32_t has_clear = (pRenderPassBegin->clearValueCount > 0 && pRenderPassBegin->pClearValues != NULL) ? 1u : 0u;
    const float* rgba = has_clear ? pRenderPassBegin->pClearValues[0].color.float32 : NULL;
    gcl_vk_cmd_begin_render_pass((void*)commandBuffer,
                                 pRenderPassBegin->renderPass,
                                 pRenderPassBegin->framebuffer,
                                 has_clear,
                                 rgba);
}

VKAPI_ATTR void VKAPI_CALL vkCmdBindVertexBuffers(
    VkCommandBuffer commandBuffer, uint32_t firstBinding, uint32_t bindingCount,
    const VkBuffer* pBuffers, const VkDeviceSize* pOffsets) {
    gcl_vk_cmd_bind_vertex_buffers((void*)commandBuffer, firstBinding, bindingCount, pBuffers, pOffsets);
}

VKAPI_ATTR void VKAPI_CALL vkCmdDraw(
    VkCommandBuffer commandBuffer, uint32_t vertexCount, uint32_t instanceCount,
    uint32_t firstVertex, uint32_t firstInstance) {
    gcl_vk_cmd_draw((void*)commandBuffer, vertexCount, instanceCount, firstVertex, firstInstance);
}

VKAPI_ATTR void VKAPI_CALL vkCmdEndRenderPass(VkCommandBuffer commandBuffer) {
    gcl_vk_cmd_end_render_pass((void*)commandBuffer);
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateShaderModule(
    VkDevice device, const VkShaderModuleCreateInfo* pCreateInfo,
    const VkAllocationCallbacks* pAllocator, VkShaderModule* pShaderModule) {
    (void)pAllocator;
    if (!pCreateInfo) return VK_ERROR_OUT_OF_HOST_MEMORY;
    VkResult rc = gcl_vk_create_shader_module((const void*)device, pCreateInfo->codeSize, pCreateInfo->pCode, pShaderModule);
    if (rc == VK_SUCCESS && pShaderModule && *pShaderModule && pCreateInfo->pCode && pCreateInfo->codeSize >= 20) {
        size_t wc = pCreateInfo->codeSize / 4;
        uint32_t* copy = (uint32_t*)HeapAlloc(GetProcessHeap(), 0, wc * sizeof(uint32_t));
        if (copy) {
            memcpy(copy, pCreateInfo->pCode, wc * sizeof(uint32_t));
            AcquireSRWLockExclusive(&g_cuda_lock);
            int stored = 0;
            for (int i = 0; i < GCL_CUDA_MAX_SHADERS; i++) {
                if (!g_cuda_shaders[i].active) {
                    g_cuda_shaders[i].active = 1;
                    g_cuda_shaders[i].device = device;
                    g_cuda_shaders[i].module = *pShaderModule;
                    g_cuda_shaders[i].words = copy;
                    g_cuda_shaders[i].word_count = wc;
                    stored = 1;
                    break;
                }
            }
            ReleaseSRWLockExclusive(&g_cuda_lock);
            if (!stored) HeapFree(GetProcessHeap(), 0, copy);
        }
    }
    return rc;
}

VKAPI_ATTR void VKAPI_CALL vkDestroyShaderModule(
    VkDevice device, VkShaderModule shaderModule, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    AcquireSRWLockExclusive(&g_cuda_lock);
    GclCudaShaderEntry* se = cuda_find_shader_locked(device, shaderModule);
    if (se) {
        if (se->words) HeapFree(GetProcessHeap(), 0, se->words);
        memset(se, 0, sizeof(*se));
    }
    ReleaseSRWLockExclusive(&g_cuda_lock);
    gcl_vk_destroy_shader_module((const void*)device, shaderModule);
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreatePipelineLayout(
    VkDevice device, const VkPipelineLayoutCreateInfo* pCreateInfo,
    const VkAllocationCallbacks* pAllocator, VkPipelineLayout* pPipelineLayout) {
    (void)pCreateInfo;
    (void)pAllocator;
    return gcl_vk_create_pipeline_layout((const void*)device, pPipelineLayout);
}

VKAPI_ATTR void VKAPI_CALL vkDestroyPipelineLayout(
    VkDevice device, VkPipelineLayout pipelineLayout, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    gcl_vk_destroy_pipeline_layout((const void*)device, pipelineLayout);
}

static void compile_pipeline_ptx(VkDevice device, VkShaderModule shader_mod, VkPipeline pipeline) {
    uint32_t* words_copy = NULL;
    size_t word_count = 0;

    AcquireSRWLockShared(&g_cuda_lock);
    GclCudaShaderEntry* se = cuda_find_shader_locked(device, shader_mod);
    if (se && se->words && se->word_count > 0) {
        word_count = se->word_count;
        words_copy = (uint32_t*)HeapAlloc(GetProcessHeap(), 0, word_count * sizeof(uint32_t));
        if (words_copy) memcpy(words_copy, se->words, word_count * sizeof(uint32_t));
    }
    ReleaseSRWLockShared(&g_cuda_lock);

    if (!words_copy) return;

    const size_t ptx_cap = 16384;
    char* ptx_buf = (char*)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, ptx_cap);
    if (!ptx_buf) {
        HeapFree(GetProcessHeap(), 0, words_copy);
        return;
    }

    size_t ptx_len = 0;
    GclPtxMeta meta;
    memset(&meta, 0, sizeof(meta));
    VkResult trc = gcl_vk_translate_spirv_to_ptx(words_copy, word_count,
                                                 (uint8_t*)ptx_buf, ptx_cap,
                                                 &ptx_len, &meta);
    HeapFree(GetProcessHeap(), 0, words_copy);

    if (trc != VK_SUCCESS || ptx_len == 0) {
        HeapFree(GetProcessHeap(), 0, ptx_buf);
        return;
    }

    CUmodule cu_mod = NULL;
    CUfunction cu_func = NULL;
    if (g_cuda.active && g_cuda.f_mod_load_data && g_cuda.f_mod_get_func && ensure_cuda_ctx()) {
        if (g_cuda.f_mod_load_data(&cu_mod, ptx_buf) == 0 && cu_mod != NULL) {
            if (g_cuda.f_mod_get_func(&cu_func, cu_mod, meta.entry_name) != 0) {
                if (g_cuda.f_mod_unload) g_cuda.f_mod_unload(cu_mod);
                cu_mod = NULL;
                cu_func = NULL;
            }
        }
    }

    AcquireSRWLockExclusive(&g_cuda_lock);
    int stored = 0;
    for (int i = 0; i < GCL_CUDA_MAX_PIPES; i++) {
        if (!g_cuda_pipes[i].active) {
            g_cuda_pipes[i].active = 1;
            g_cuda_pipes[i].device = device;
            g_cuda_pipes[i].pipeline = pipeline;
            g_cuda_pipes[i].ptx = ptx_buf;
            g_cuda_pipes[i].ptx_len = ptx_len;
            g_cuda_pipes[i].meta = meta;
            g_cuda_pipes[i].cu_mod = cu_mod;
            g_cuda_pipes[i].cu_func = cu_func;
            stored = 1;
            break;
        }
    }
    ReleaseSRWLockExclusive(&g_cuda_lock);
    if (!stored) {
        if (cu_mod && g_cuda.f_mod_unload && ensure_cuda_ctx()) g_cuda.f_mod_unload(cu_mod);
        HeapFree(GetProcessHeap(), 0, ptx_buf);
    }
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateComputePipelines(
    VkDevice device, VkPipelineCache pipelineCache, uint32_t createInfoCount,
    const VkComputePipelineCreateInfo* pCreateInfos, const VkAllocationCallbacks* pAllocator, VkPipeline* pPipelines) {
    (void)pipelineCache;
    (void)pAllocator;
    if (!pCreateInfos || !pPipelines || createInfoCount == 0) return VK_ERROR_OUT_OF_HOST_MEMORY;
    for (uint32_t i = 0; i < createInfoCount; i++) {
        VkResult rc = gcl_vk_create_compute_pipeline((const void*)device,
                                                     pCreateInfos[i].stage.module,
                                                     pCreateInfos[i].layout,
                                                     &pPipelines[i]);
        if (rc != VK_SUCCESS) return rc;
        compile_pipeline_ptx(device, pCreateInfos[i].stage.module, pPipelines[i]);
    }
    return VK_SUCCESS;
}

VKAPI_ATTR void VKAPI_CALL vkDestroyPipeline(
    VkDevice device, VkPipeline pipeline, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    CUmodule cu_mod = NULL;
    char* ptx = NULL;
    AcquireSRWLockExclusive(&g_cuda_lock);
    GclCudaPipeEntry* pe = cuda_find_pipe_locked(device, pipeline);
    if (pe) {
        cu_mod = pe->cu_mod;
        ptx = pe->ptx;
        memset(pe, 0, sizeof(*pe));
    }
    ReleaseSRWLockExclusive(&g_cuda_lock);
    if (cu_mod && g_cuda.f_mod_unload && ensure_cuda_ctx()) g_cuda.f_mod_unload(cu_mod);
    if (ptx) HeapFree(GetProcessHeap(), 0, ptx);
    gcl_vk_destroy_pipeline((const void*)device, pipeline);
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateDescriptorSetLayout(
    VkDevice device, const VkDescriptorSetLayoutCreateInfo* pCreateInfo,
    const VkAllocationCallbacks* pAllocator, VkDescriptorSetLayout* pSetLayout) {
    (void)pAllocator;
    if (!pCreateInfo || !pSetLayout) return VK_ERROR_OUT_OF_HOST_MEMORY;
    GclDescriptorBindingDesc descs[16];
    uint32_t cnt = pCreateInfo->bindingCount;
    if (cnt > 16) return VK_ERROR_OUT_OF_HOST_MEMORY;
    for (uint32_t i = 0; i < cnt; i++) {
        descs[i].binding = pCreateInfo->pBindings[i].binding;
        descs[i].descriptor_type = pCreateInfo->pBindings[i].descriptorType;
        descs[i].descriptor_count = pCreateInfo->pBindings[i].descriptorCount;
        descs[i].stage_flags = pCreateInfo->pBindings[i].stageFlags;
    }
    return gcl_vk_create_descriptor_set_layout((const void*)device, cnt, cnt ? descs : NULL, pSetLayout);
}

VKAPI_ATTR void VKAPI_CALL vkDestroyDescriptorSetLayout(
    VkDevice device, VkDescriptorSetLayout descriptorSetLayout, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    gcl_vk_destroy_descriptor_set_layout((const void*)device, descriptorSetLayout);
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateDescriptorPool(
    VkDevice device, const VkDescriptorPoolCreateInfo* pCreateInfo,
    const VkAllocationCallbacks* pAllocator, VkDescriptorPool* pDescriptorPool) {
    (void)pAllocator;
    if (!pCreateInfo || !pDescriptorPool) return VK_ERROR_OUT_OF_HOST_MEMORY;
    return gcl_vk_create_descriptor_pool((const void*)device, pCreateInfo->maxSets, pDescriptorPool);
}

VKAPI_ATTR void VKAPI_CALL vkDestroyDescriptorPool(
    VkDevice device, VkDescriptorPool descriptorPool, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    gcl_vk_destroy_descriptor_pool((const void*)device, descriptorPool);
}

VKAPI_ATTR VkResult VKAPI_CALL vkAllocateDescriptorSets(
    VkDevice device, const VkDescriptorSetAllocateInfo* pAllocateInfo, VkDescriptorSet* pDescriptorSets) {
    if (!pAllocateInfo || !pDescriptorSets) return VK_ERROR_OUT_OF_HOST_MEMORY;
    return gcl_vk_allocate_descriptor_sets((const void*)device,
                                           pAllocateInfo->descriptorPool,
                                           pAllocateInfo->descriptorSetCount,
                                           pAllocateInfo->pSetLayouts,
                                           pDescriptorSets);
}

VKAPI_ATTR void VKAPI_CALL vkUpdateDescriptorSets(
    VkDevice device, uint32_t descriptorWriteCount, const VkWriteDescriptorSet* pDescriptorWrites,
    uint32_t descriptorCopyCount, const void* pDescriptorCopies) {
    (void)descriptorCopyCount;
    (void)pDescriptorCopies;
    if (!pDescriptorWrites) return;
    for (uint32_t i = 0; i < descriptorWriteCount; i++) {
        const VkWriteDescriptorSet* w = &pDescriptorWrites[i];
        if (w->pBufferInfo && w->descriptorCount > 0) {
            for (uint32_t j = 0; j < w->descriptorCount; j++) {
                gcl_vk_update_descriptor_set_buffer((const void*)device,
                                                    w->dstSet,
                                                    w->dstBinding + j,
                                                    w->pBufferInfo[j].buffer,
                                                    w->pBufferInfo[j].offset,
                                                    w->pBufferInfo[j].range);
            }
        }
    }
}

VKAPI_ATTR void VKAPI_CALL vkCmdBindDescriptorSets(
    VkCommandBuffer commandBuffer, VkPipelineBindPoint pipelineBindPoint, VkPipelineLayout layout,
    uint32_t firstSet, uint32_t descriptorSetCount, const VkDescriptorSet* pDescriptorSets,
    uint32_t dynamicOffsetCount, const uint32_t* pDynamicOffsets) {
    (void)dynamicOffsetCount;
    (void)pDynamicOffsets;
    if (pDescriptorSets && descriptorSetCount > 0 && descriptorSetCount <= GCL_CUDA_MAX_SETS) {
        AcquireSRWLockExclusive(&g_cuda_lock);
        GclCudaCbEntry* cb = cuda_find_cb_locked(commandBuffer);
        if (cb && cb->count < GCL_CUDA_MAX_CMDS) {
            GclCudaCmdRec* rec = &cb->cmds[cb->count++];
            rec->kind = GCL_CUDA_CMD_BIND_DESC_SETS;
            rec->u.bind_sets.bind_point = pipelineBindPoint;
            rec->u.bind_sets.first_set = firstSet;
            rec->u.bind_sets.set_count = descriptorSetCount;
            for (uint32_t i = 0; i < descriptorSetCount; i++) {
                rec->u.bind_sets.sets[i] = pDescriptorSets[i];
            }
        }
        ReleaseSRWLockExclusive(&g_cuda_lock);
    }
    gcl_vk_cmd_bind_descriptor_sets((void*)commandBuffer, pipelineBindPoint, layout,
                                    firstSet, descriptorSetCount, pDescriptorSets);
}

VKAPI_ATTR void VKAPI_CALL vkCmdPushConstants(
    VkCommandBuffer commandBuffer, VkPipelineLayout layout, VkFlags stageFlags,
    uint32_t offset, uint32_t size, const void* pValues) {
    if (pValues && size > 0 && offset <= GCL_CUDA_MAX_PUSH_CONSTANTS &&
        size <= GCL_CUDA_MAX_PUSH_CONSTANTS - offset) {
        AcquireSRWLockExclusive(&g_cuda_lock);
        GclCudaCbEntry* cb = cuda_find_cb_locked(commandBuffer);
        if (cb && cb->count < GCL_CUDA_MAX_CMDS) {
            GclCudaCmdRec* rec = &cb->cmds[cb->count++];
            rec->kind = GCL_CUDA_CMD_PUSH_CONSTANTS;
            rec->u.push_const.offset = offset;
            rec->u.push_const.size = size;
            memcpy(rec->u.push_const.data, pValues, size);
        }
        ReleaseSRWLockExclusive(&g_cuda_lock);
    }
    gcl_vk_cmd_push_constants((void*)commandBuffer, layout, stageFlags, offset, size, (const uint8_t*)pValues);
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateCommandPool(
    VkDevice device, const VkCommandPoolCreateInfo* pCreateInfo,
    const VkAllocationCallbacks* pAllocator, VkCommandPool* pCommandPool) {
    (void)pAllocator;
    if (!pCreateInfo) return VK_ERROR_OUT_OF_HOST_MEMORY;
    return gcl_vk_create_command_pool((const void*)device, pCreateInfo->queueFamilyIndex, pCommandPool);
}

VKAPI_ATTR void VKAPI_CALL vkDestroyCommandPool(
    VkDevice device, VkCommandPool commandPool, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    gcl_vk_destroy_command_pool((const void*)device, commandPool);
}

VKAPI_ATTR VkResult VKAPI_CALL vkAllocateCommandBuffers(
    VkDevice device, const VkCommandBufferAllocateInfo* pAllocateInfo, VkCommandBuffer* pCommandBuffers) {
    if (!pAllocateInfo) return VK_ERROR_OUT_OF_HOST_MEMORY;
    VkResult rc = gcl_vk_allocate_command_buffers((const void*)device, pAllocateInfo->commandPool,
                                                  pAllocateInfo->commandBufferCount, (void**)pCommandBuffers);
    if (rc == VK_SUCCESS && pCommandBuffers) {
        AcquireSRWLockExclusive(&g_cuda_lock);
        for (uint32_t k = 0; k < pAllocateInfo->commandBufferCount; k++) {
            GclCudaCbEntry* cb = cuda_find_cb_locked(pCommandBuffers[k]);
            if (!cb) {
                for (int i = 0; i < GCL_CUDA_MAX_CBS; i++) {
                    if (!g_cuda_cbs[i].active) {
                        cb = &g_cuda_cbs[i];
                        break;
                    }
                }
            }
            if (cb) {
                cb->active = 1;
                cb->cmd = pCommandBuffers[k];
                cb->device = device;
                cb->count = 0;
            }
        }
        ReleaseSRWLockExclusive(&g_cuda_lock);
    }
    return rc;
}

VKAPI_ATTR void VKAPI_CALL vkFreeCommandBuffers(
    VkDevice device, VkCommandPool commandPool, uint32_t commandBufferCount, const VkCommandBuffer* pCommandBuffers) {
    if (pCommandBuffers) {
        AcquireSRWLockExclusive(&g_cuda_lock);
        for (uint32_t k = 0; k < commandBufferCount; k++) {
            GclCudaCbEntry* cb = cuda_find_cb_locked(pCommandBuffers[k]);
            if (cb) cb->active = 0;
        }
        ReleaseSRWLockExclusive(&g_cuda_lock);
    }
    gcl_vk_free_command_buffers((const void*)device, commandPool, commandBufferCount, (void* const*)pCommandBuffers);
}

VKAPI_ATTR VkResult VKAPI_CALL vkBeginCommandBuffer(
    VkCommandBuffer commandBuffer, const VkCommandBufferBeginInfo* pBeginInfo) {
    (void)pBeginInfo;
    AcquireSRWLockExclusive(&g_cuda_lock);
    GclCudaCbEntry* cb = cuda_find_cb_locked(commandBuffer);
    if (cb) cb->count = 0;
    ReleaseSRWLockExclusive(&g_cuda_lock);
    return gcl_vk_begin_command_buffer((void*)commandBuffer);
}

VKAPI_ATTR VkResult VKAPI_CALL vkEndCommandBuffer(VkCommandBuffer commandBuffer) {
    return gcl_vk_end_command_buffer((void*)commandBuffer);
}

VKAPI_ATTR void VKAPI_CALL vkCmdBindPipeline(
    VkCommandBuffer commandBuffer, VkPipelineBindPoint pipelineBindPoint, VkPipeline pipeline) {
    AcquireSRWLockExclusive(&g_cuda_lock);
    GclCudaCbEntry* cb = cuda_find_cb_locked(commandBuffer);
    if (cb && cb->count < GCL_CUDA_MAX_CMDS) {
        GclCudaCmdRec* rec = &cb->cmds[cb->count++];
        rec->kind = GCL_CUDA_CMD_BIND_PIPELINE;
        rec->u.bind_pipe.bind_point = pipelineBindPoint;
        rec->u.bind_pipe.pipeline = pipeline;
    }
    ReleaseSRWLockExclusive(&g_cuda_lock);
    gcl_vk_cmd_bind_pipeline((void*)commandBuffer, pipelineBindPoint, pipeline);
}

VKAPI_ATTR void VKAPI_CALL vkCmdDispatch(
    VkCommandBuffer commandBuffer, uint32_t groupCountX, uint32_t groupCountY, uint32_t groupCountZ) {
    AcquireSRWLockExclusive(&g_cuda_lock);
    GclCudaCbEntry* cb = cuda_find_cb_locked(commandBuffer);
    if (cb && cb->count < GCL_CUDA_MAX_CMDS) {
        GclCudaCmdRec* rec = &cb->cmds[cb->count++];
        rec->kind = GCL_CUDA_CMD_DISPATCH;
        rec->u.dispatch.gx = groupCountX;
        rec->u.dispatch.gy = groupCountY;
        rec->u.dispatch.gz = groupCountZ;
    }
    ReleaseSRWLockExclusive(&g_cuda_lock);
    gcl_vk_cmd_dispatch((void*)commandBuffer, groupCountX, groupCountY, groupCountZ);
}

VKAPI_ATTR void VKAPI_CALL vkCmdCopyBuffer(
    VkCommandBuffer commandBuffer, VkBuffer srcBuffer, VkBuffer dstBuffer,
    uint32_t regionCount, const VkBufferCopy* pRegions) {
    if (pRegions && regionCount > 0) {
        AcquireSRWLockExclusive(&g_cuda_lock);
        GclCudaCbEntry* cb = cuda_find_cb_locked(commandBuffer);
        if (cb) {
            for (uint32_t i = 0; i < regionCount && cb->count < GCL_CUDA_MAX_CMDS; i++) {
                GclCudaCmdRec* rec = &cb->cmds[cb->count++];
                rec->kind = GCL_CUDA_CMD_COPY;
                rec->u.copy.src_buf = srcBuffer;
                rec->u.copy.dst_buf = dstBuffer;
                rec->u.copy.src_off = pRegions[i].srcOffset;
                rec->u.copy.dst_off = pRegions[i].dstOffset;
                rec->u.copy.size = pRegions[i].size;
            }
        }
        ReleaseSRWLockExclusive(&g_cuda_lock);
    }
    gcl_vk_cmd_copy_buffer((void*)commandBuffer, srcBuffer, dstBuffer, regionCount, pRegions);
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateFence(
    VkDevice device, const VkFenceCreateInfo* pCreateInfo,
    const VkAllocationCallbacks* pAllocator, VkFence* pFence) {
    (void)pAllocator;
    uint32_t flags = pCreateInfo ? pCreateInfo->flags : 0;
    return gcl_vk_create_fence((const void*)device, flags, pFence);
}

VKAPI_ATTR void VKAPI_CALL vkDestroyFence(
    VkDevice device, VkFence fence, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    gcl_vk_destroy_fence((const void*)device, fence);
}

VKAPI_ATTR VkResult VKAPI_CALL vkGetFenceStatus(VkDevice device, VkFence fence) {
    return gcl_vk_get_fence_status((const void*)device, fence);
}

VKAPI_ATTR VkResult VKAPI_CALL vkWaitForFences(
    VkDevice device, uint32_t fenceCount, const VkFence* pFences, VkBool32 waitAll, uint64_t timeout) {
    (void)timeout;
    return gcl_vk_wait_for_fences((const void*)device, fenceCount, pFences, waitAll);
}

VKAPI_ATTR VkResult VKAPI_CALL vkResetFences(VkDevice device, uint32_t fenceCount, const VkFence* pFences) {
    return gcl_vk_reset_fences((const void*)device, fenceCount, pFences);
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateSemaphore(
    VkDevice device, const VkSemaphoreCreateInfo* pCreateInfo,
    const VkAllocationCallbacks* pAllocator, VkSemaphore* pSemaphore) {
    (void)pCreateInfo;
    (void)pAllocator;
    return gcl_vk_create_semaphore((const void*)device, pSemaphore);
}

VKAPI_ATTR void VKAPI_CALL vkDestroySemaphore(
    VkDevice device, VkSemaphore semaphore, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    gcl_vk_destroy_semaphore((const void*)device, semaphore);
}

static void execute_cuda_cmds_for_cb(VkCommandBuffer cmd) {
    if (!g_cuda.active || !ensure_cuda_ctx()) return;

    VkDevice dev = NULL;
    uint32_t count = 0;
    GclCudaCmdRec cmds[GCL_CUDA_MAX_CMDS];

    AcquireSRWLockShared(&g_cuda_lock);
    GclCudaCbEntry* cb = cuda_find_cb_locked(cmd);
    if (cb && cb->count > 0) {
        dev = cb->device;
        count = cb->count;
        memcpy(cmds, cb->cmds, count * sizeof(GclCudaCmdRec));
    }
    ReleaseSRWLockShared(&g_cuda_lock);

    if (!dev || count == 0) return;

    VkPipeline bound_pipe = 0;
    VkDescriptorSet bound_sets[GCL_CUDA_MAX_SETS] = { 0, 0, 0, 0 };
    uint8_t push_const_buf[GCL_CUDA_MAX_PUSH_CONSTANTS];
    uint32_t push_const_len = 0;
    memset(push_const_buf, 0, sizeof(push_const_buf));
    int saw_gpu_copy = 0;

    for (uint32_t i = 0; i < count; i++) {
        GclCudaCmdRec* c = &cmds[i];

        if (c->kind == GCL_CUDA_CMD_BIND_PIPELINE) {
            if (c->u.bind_pipe.bind_point == 1u) {
                bound_pipe = c->u.bind_pipe.pipeline;
            }
            continue;
        }

        if (c->kind == GCL_CUDA_CMD_BIND_DESC_SETS) {
            if (c->u.bind_sets.bind_point == 1u) {
                for (uint32_t s = 0; s < c->u.bind_sets.set_count; s++) {
                    uint32_t idx = c->u.bind_sets.first_set + s;
                    if (idx < GCL_CUDA_MAX_SETS) {
                        bound_sets[idx] = c->u.bind_sets.sets[s];
                    }
                }
            }
            continue;
        }

        if (c->kind == GCL_CUDA_CMD_PUSH_CONSTANTS) {
            if (c->u.push_const.offset <= GCL_CUDA_MAX_PUSH_CONSTANTS &&
                c->u.push_const.size <= GCL_CUDA_MAX_PUSH_CONSTANTS - c->u.push_const.offset) {
                memcpy(push_const_buf + c->u.push_const.offset,
                       c->u.push_const.data,
                       c->u.push_const.size);
                uint32_t end = c->u.push_const.offset + c->u.push_const.size;
                if (end > push_const_len) push_const_len = end;
            }
            continue;
        }

        if (c->kind == GCL_CUDA_CMD_DISPATCH) {
            if (!bound_pipe || !g_cuda.f_launch_kernel) continue;

            CUfunction cu_func = NULL;
            GclPtxMeta meta;
            memset(&meta, 0, sizeof(meta));

            AcquireSRWLockExclusive(&g_cuda_lock);
            GclCudaPipeEntry* pe = cuda_find_pipe_locked(dev, bound_pipe);
            if (pe && pe->ptx) {
                if (!pe->cu_func && g_cuda.f_mod_load_data && g_cuda.f_mod_get_func) {
                    CUmodule cm = NULL;
                    CUfunction cf = NULL;
                    if (g_cuda.f_mod_load_data(&cm, pe->ptx) == 0 && cm != NULL) {
                        if (g_cuda.f_mod_get_func(&cf, cm, pe->meta.entry_name) == 0 && cf != NULL) {
                            pe->cu_mod = cm;
                            pe->cu_func = cf;
                        } else if (g_cuda.f_mod_unload) {
                            g_cuda.f_mod_unload(cm);
                        }
                    }
                }
                cu_func = pe->cu_func;
                meta = pe->meta;
            }
            ReleaseSRWLockExclusive(&g_cuda_lock);

            if (!cu_func) continue;

            CUdeviceptr arg_ptrs[16];
            void* kernel_params[18];
            uint64_t min_elems = UINT64_MAX;
            int all_bound = 1;

            for (uint32_t b = 0; b < meta.binding_count && b < 16; b++) {
                uint32_t set_idx = meta.bindings[b].descriptor_set;
                uint32_t bind_idx = meta.bindings[b].binding;
                if (set_idx >= GCL_CUDA_MAX_SETS || bound_sets[set_idx] == 0) {
                    all_bound = 0;
                    break;
                }
                VkBuffer buf = 0;
                uint64_t buf_off = 0, buf_range = 0;
                if (gcl_vk_get_descriptor_set_buffer((const void*)dev, bound_sets[set_idx], bind_idx,
                                                     &buf, &buf_off, &buf_range) != VK_SUCCESS || !buf) {
                    all_bound = 0;
                    break;
                }
                CUdeviceptr dptr = 0;
                uint64_t mem_off = 0, msize = 0;
                AcquireSRWLockShared(&g_cuda_lock);
                GclCudaBufEntry* be = cuda_find_buf_locked(dev, buf);
                if (be) {
                    mem_off = be->mem_offset;
                    GclCudaMemEntry* me = cuda_find_mem_locked(dev, be->memory);
                    if (me) {
                        dptr = me->dptr;
                        msize = me->size;
                    }
                }
                ReleaseSRWLockShared(&g_cuda_lock);
                if (dptr == 0) {
                    all_bound = 0;
                    break;
                }
                uint64_t total_off = mem_off + buf_off;
                if (total_off > msize) {
                    all_bound = 0;
                    break;
                }
                uint64_t avail = msize - total_off;
                uint64_t eff_bytes = (buf_range == UINT64_MAX || buf_range > avail) ? avail : buf_range;
                uint64_t elems = eff_bytes / 4ULL;
                if (elems < min_elems) min_elems = elems;
                arg_ptrs[b] = dptr + total_off;
                kernel_params[b] = &arg_ptrs[b];
            }

            if (!all_bound) continue;

            uint32_t lx = meta.local_size[0] ? meta.local_size[0] : 1u;
            uint32_t ly = meta.local_size[1] ? meta.local_size[1] : 1u;
            uint32_t lz = meta.local_size[2] ? meta.local_size[2] : 1u;
            uint32_t elem_count = (min_elems < UINT64_MAX) ? (uint32_t)min_elems : (c->u.dispatch.gx * lx);
            kernel_params[meta.binding_count] = &elem_count;

            CUdeviceptr pc_arg = 0;
            if (meta.has_push_constants) {
                if (g_cuda.pc_dptr == 0) {
                    CUdeviceptr tmp_pc = 0;
                    if (g_cuda.f_mem_alloc(&tmp_pc, GCL_CUDA_MAX_PUSH_CONSTANTS) == 0 && tmp_pc != 0) {
                        g_cuda.pc_dptr = tmp_pc;
                    }
                }
                if (g_cuda.pc_dptr == 0) continue;
                size_t upload_sz = meta.push_constant_size ? (size_t)meta.push_constant_size : (size_t)push_const_len;
                if (upload_sz == 0) upload_sz = 16;
                if (upload_sz > GCL_CUDA_MAX_PUSH_CONSTANTS) upload_sz = GCL_CUDA_MAX_PUSH_CONSTANTS;
                if (g_cuda.f_memcpy_htod(g_cuda.pc_dptr, push_const_buf, upload_sz) != 0) continue;
                pc_arg = g_cuda.pc_dptr;
                kernel_params[meta.binding_count + 1] = &pc_arg;
            }

            if (g_cuda.f_launch_kernel(cu_func,
                                       c->u.dispatch.gx, c->u.dispatch.gy, c->u.dispatch.gz,
                                       lx, ly, lz,
                                       0, NULL, kernel_params, NULL) == 0) {
                g_cuda.dispatch_count++;
                saw_gpu_copy = 1;
            }
            continue;
        }

        if (c->kind != GCL_CUDA_CMD_COPY) continue;
        if (c->u.copy.size == 0) continue;

        VkDeviceMemory src_mem = 0, dst_mem = 0;
        uint64_t src_base = 0, dst_base = 0;
        CUdeviceptr src_dptr = 0, dst_dptr = 0;
        uint64_t src_msize = 0, dst_msize = 0;

        AcquireSRWLockShared(&g_cuda_lock);
        GclCudaBufEntry* sb = cuda_find_buf_locked(dev, c->u.copy.src_buf);
        GclCudaBufEntry* db = cuda_find_buf_locked(dev, c->u.copy.dst_buf);
        if (sb && db) {
            src_mem = sb->memory;
            src_base = sb->mem_offset;
            dst_mem = db->memory;
            dst_base = db->mem_offset;
            GclCudaMemEntry* sm = cuda_find_mem_locked(dev, src_mem);
            GclCudaMemEntry* dm = cuda_find_mem_locked(dev, dst_mem);
            if (sm) { src_dptr = sm->dptr; src_msize = sm->size; }
            if (dm) { dst_dptr = dm->dptr; dst_msize = dm->size; }
        }
        ReleaseSRWLockShared(&g_cuda_lock);

        if (!src_mem || !dst_mem) continue;

        uint64_t src_off = src_base + c->u.copy.src_off;
        uint64_t dst_off = dst_base + c->u.copy.dst_off;
        uint64_t sz = c->u.copy.size;

        if (src_dptr != 0 && dst_dptr != 0) {
            if (src_off + sz <= src_msize && dst_off + sz <= dst_msize) {
                if (g_cuda.f_memcpy_dtod(dst_dptr + dst_off, src_dptr + src_off, (size_t)sz) == 0) {
                    g_cuda.dtod_count++;
                    saw_gpu_copy = 1;
                }
            }
        } else if (src_dptr == 0 && dst_dptr != 0) {
            uint8_t* src_hptr = NULL;
            size_t src_hcap = 0;
            if (dst_off + sz <= dst_msize &&
                gcl_vk_get_memory_host_ptr((const void*)dev, src_mem, &src_hptr, &src_hcap) == VK_SUCCESS &&
                src_hptr && src_off + sz <= (uint64_t)src_hcap) {
                if (g_cuda.f_memcpy_htod(dst_dptr + dst_off, src_hptr + src_off, (size_t)sz) == 0) {
                    g_cuda.htod_count++;
                    saw_gpu_copy = 1;
                }
            }
        } else if (src_dptr != 0 && dst_dptr == 0) {
            uint8_t* dst_hptr = NULL;
            size_t dst_hcap = 0;
            if (src_off + sz <= src_msize &&
                gcl_vk_get_memory_host_ptr((const void*)dev, dst_mem, &dst_hptr, &dst_hcap) == VK_SUCCESS &&
                dst_hptr && dst_off + sz <= (uint64_t)dst_hcap) {
                /* Clear host destination first so result comes strictly from GPU VRAM */
                memset(dst_hptr + dst_off, 0, (size_t)sz);
                if (g_cuda.f_memcpy_dtoh(dst_hptr + dst_off, src_dptr + src_off, (size_t)sz) == 0) {
                    g_cuda.dtoh_count++;
                    saw_gpu_copy = 1;
                }
            }
        } else if (saw_gpu_copy) {
            uint8_t* src_hptr = NULL;
            uint8_t* dst_hptr = NULL;
            size_t src_hcap = 0, dst_hcap = 0;
            if (gcl_vk_get_memory_host_ptr((const void*)dev, src_mem, &src_hptr, &src_hcap) == VK_SUCCESS &&
                gcl_vk_get_memory_host_ptr((const void*)dev, dst_mem, &dst_hptr, &dst_hcap) == VK_SUCCESS &&
                src_hptr && dst_hptr &&
                src_off + sz <= (uint64_t)src_hcap &&
                dst_off + sz <= (uint64_t)dst_hcap) {
                memmove(dst_hptr + dst_off, src_hptr + src_off, (size_t)sz);
            }
        }
    }
}

VKAPI_ATTR VkResult VKAPI_CALL vkQueueSubmit(
    VkQueue queue, uint32_t submitCount, const VkSubmitInfo* pSubmits, VkFence fence) {
    if (submitCount == 0) {
        return gcl_vk_queue_submit_batch((void*)queue, 0, NULL, 0, NULL, fence);
    }
    if (!pSubmits) return VK_ERROR_OUT_OF_HOST_MEMORY;
    for (uint32_t i = 0; i < submitCount; i++) {
        VkFence batch_fence = (i + 1 == submitCount) ? fence : 0;
        VkResult rc = gcl_vk_queue_submit_batch((void*)queue,
                                                pSubmits[i].commandBufferCount,
                                                (void* const*)pSubmits[i].pCommandBuffers,
                                                pSubmits[i].signalSemaphoreCount,
                                                pSubmits[i].pSignalSemaphores,
                                                batch_fence);
        if (rc != VK_SUCCESS) return rc;
        if (g_cuda.active && pSubmits[i].pCommandBuffers) {
            for (uint32_t c = 0; c < pSubmits[i].commandBufferCount; c++) {
                execute_cuda_cmds_for_cb(pSubmits[i].pCommandBuffers[c]);
            }
        }
    }
    return VK_SUCCESS;
}

VKAPI_ATTR VkResult VKAPI_CALL vkQueueWaitIdle(VkQueue queue) {
    VkResult rc = gcl_vk_queue_wait_idle((const void*)queue);
    if (rc == VK_SUCCESS && ensure_cuda_ctx()) {
        if (g_cuda.f_ctx_sync() == 0) {
            g_cuda.sync_count++;
        }
    }
    return rc;
}

VKAPI_ATTR VkResult VKAPI_CALL vkDeviceWaitIdle(VkDevice device) {
    VkResult rc = gcl_vk_device_wait_idle((const void*)device);
    if (rc == VK_SUCCESS && ensure_cuda_ctx()) {
        if (g_cuda.f_ctx_sync() == 0) {
            g_cuda.sync_count++;
        }
    }
    return rc;
}

/* GCL6 diagnostic exports for SPIR-V inspection and CUDA VRAM backing telemetry */
VKAPI_ATTR VkResult VKAPI_CALL gclVkInspectShaderModule(
    VkDevice device, VkShaderModule shaderModule, GclSpirvInspection* pOutInfo) {
    return gcl_vk_inspect_shader_module((const void*)device, shaderModule, pOutInfo);
}

VKAPI_ATTR void VKAPI_CALL gclVkGetCudaBackingStats(GclVkCudaStats* pOutStats) {
    if (!pOutStats) return;
    pOutStats->cuda_active = (uint32_t)g_cuda.active;
    pOutStats->vram_alloc_count = g_cuda.vram_alloc_count;
    pOutStats->htod_count = g_cuda.htod_count;
    pOutStats->dtod_count = g_cuda.dtod_count;
    pOutStats->dtoh_count = g_cuda.dtoh_count;
    pOutStats->sync_count = g_cuda.sync_count;
}

/* WSI: VK_KHR_surface, VK_KHR_win32_surface, VK_KHR_swapchain */
VKAPI_ATTR VkResult VKAPI_CALL vkCreateWin32SurfaceKHR(
    VkInstance instance, const VkWin32SurfaceCreateInfoKHR* pCreateInfo,
    const VkAllocationCallbacks* pAllocator, VkSurfaceKHR* pSurface) {
    (void)pAllocator;
    if (!pCreateInfo || !pSurface) return VK_ERROR_INITIALIZATION_FAILED;
    uint32_t w = 0, h = 0;
    if (pCreateInfo->hwnd != NULL) {
        typedef BOOL (WINAPI *PFN_GetClientRect)(HWND, LPRECT);
        HMODULE huser32 = GetModuleHandleA("user32.dll");
        PFN_GetClientRect f_rect = huser32 ? (PFN_GetClientRect)GetProcAddress(huser32, "GetClientRect") : NULL;
        RECT rc;
        if (f_rect && f_rect(pCreateInfo->hwnd, &rc) && rc.right > rc.left && rc.bottom > rc.top) {
            w = (uint32_t)(rc.right - rc.left);
            h = (uint32_t)(rc.bottom - rc.top);
        }
    }
    return gcl_vk_create_win32_surface((const void*)instance,
                                       (size_t)pCreateInfo->hinstance,
                                       (size_t)pCreateInfo->hwnd,
                                       w, h, pSurface);
}

VKAPI_ATTR void VKAPI_CALL vkDestroySurfaceKHR(
    VkInstance instance, VkSurfaceKHR surface, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    gcl_vk_destroy_surface((const void*)instance, surface);
}

VKAPI_ATTR VkResult VKAPI_CALL vkGetPhysicalDeviceSurfaceSupportKHR(
    VkPhysicalDevice physicalDevice, uint32_t queueFamilyIndex,
    VkSurfaceKHR surface, VkBool32* pSupported) {
    return gcl_vk_get_physical_device_surface_support((const void*)physicalDevice,
                                                      queueFamilyIndex, surface, pSupported);
}

VKAPI_ATTR VkResult VKAPI_CALL vkGetPhysicalDeviceSurfaceCapabilitiesKHR(
    VkPhysicalDevice physicalDevice, VkSurfaceKHR surface,
    VkSurfaceCapabilitiesKHR* pSurfaceCapabilities) {
    return gcl_vk_get_physical_device_surface_capabilities((const void*)physicalDevice,
                                                           surface, pSurfaceCapabilities);
}

VKAPI_ATTR VkResult VKAPI_CALL vkGetPhysicalDeviceSurfaceFormatsKHR(
    VkPhysicalDevice physicalDevice, VkSurfaceKHR surface,
    uint32_t* pSurfaceFormatCount, VkSurfaceFormatKHR* pSurfaceFormats) {
    return gcl_vk_get_physical_device_surface_formats((const void*)physicalDevice,
                                                      surface, pSurfaceFormatCount, pSurfaceFormats);
}

VKAPI_ATTR VkResult VKAPI_CALL vkGetPhysicalDeviceSurfacePresentModesKHR(
    VkPhysicalDevice physicalDevice, VkSurfaceKHR surface,
    uint32_t* pPresentModeCount, VkPresentModeKHR* pPresentModes) {
    return gcl_vk_get_physical_device_surface_present_modes((const void*)physicalDevice,
                                                            surface, pPresentModeCount, pPresentModes);
}

VKAPI_ATTR VkResult VKAPI_CALL vkCreateSwapchainKHR(
    VkDevice device, const VkSwapchainCreateInfoKHR* pCreateInfo,
    const VkAllocationCallbacks* pAllocator, VkSwapchainKHR* pSwapchain) {
    (void)pAllocator;
    if (!pCreateInfo || !pSwapchain) return VK_ERROR_INITIALIZATION_FAILED;
    return gcl_vk_create_swapchain((const void*)device,
                                   pCreateInfo->surface,
                                   pCreateInfo->minImageCount,
                                   pCreateInfo->imageFormat,
                                   pCreateInfo->imageColorSpace,
                                   pCreateInfo->imageExtent.width,
                                   pCreateInfo->imageExtent.height,
                                   pCreateInfo->imageUsage,
                                   pCreateInfo->presentMode,
                                   pSwapchain);
}

VKAPI_ATTR void VKAPI_CALL vkDestroySwapchainKHR(
    VkDevice device, VkSwapchainKHR swapchain, const VkAllocationCallbacks* pAllocator) {
    (void)pAllocator;
    gcl_vk_destroy_swapchain((const void*)device, swapchain);
}

VKAPI_ATTR VkResult VKAPI_CALL vkGetSwapchainImagesKHR(
    VkDevice device, VkSwapchainKHR swapchain,
    uint32_t* pSwapchainImageCount, VkImage* pSwapchainImages) {
    return gcl_vk_get_swapchain_images((const void*)device, swapchain,
                                       pSwapchainImageCount, pSwapchainImages);
}

VKAPI_ATTR VkResult VKAPI_CALL vkAcquireNextImageKHR(
    VkDevice device, VkSwapchainKHR swapchain, uint64_t timeout,
    VkSemaphore semaphore, VkFence fence, uint32_t* pImageIndex) {
    (void)timeout;
    return gcl_vk_acquire_next_image((const void*)device, swapchain, semaphore, fence, pImageIndex);
}

VKAPI_ATTR VkResult VKAPI_CALL vkQueuePresentKHR(
    VkQueue queue, const VkPresentInfoKHR* pPresentInfo) {
    if (!pPresentInfo) return VK_ERROR_INITIALIZATION_FAILED;
    return gcl_vk_queue_present((const void*)queue,
                                pPresentInfo->waitSemaphoreCount,
                                pPresentInfo->pWaitSemaphores,
                                pPresentInfo->swapchainCount,
                                pPresentInfo->pSwapchains,
                                pPresentInfo->pImageIndices,
                                pPresentInfo->pResults);
}

/* External Memory Win32: VK_KHR_external_memory_win32 */
VKAPI_ATTR VkResult VKAPI_CALL vkGetMemoryWin32HandleKHR(
    VkDevice device, const VkMemoryGetWin32HandleInfoKHR* pGetWin32HandleInfo, HANDLE* pHandle) {
    if (!pGetWin32HandleInfo || !pHandle) return VK_ERROR_INITIALIZATION_FAILED;
    void* raw_handle = NULL;
    VkResult rc = gcl_vk_get_memory_win32_handle((const void*)device,
                                                 pGetWin32HandleInfo->memory,
                                                 pGetWin32HandleInfo->handleType,
                                                 &raw_handle);
    if (rc != VK_SUCCESS) return rc;
    if (pGetWin32HandleInfo->handleType == 0x2u) {
        HANDLE hmap = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, NULL);
        if (hmap != NULL) {
            *pHandle = hmap;
            return VK_SUCCESS;
        }
    }
    *pHandle = (HANDLE)raw_handle;
    return VK_SUCCESS;
}

VKAPI_ATTR VkResult VKAPI_CALL vkGetMemoryWin32HandlePropertiesKHR(
    VkDevice device, VkExternalMemoryHandleTypeFlagBits handleType,
    HANDLE handle, VkMemoryWin32HandlePropertiesKHR* pMemoryWin32HandleProperties) {
    return gcl_vk_get_memory_win32_handle_properties((const void*)device,
                                                     handleType,
                                                     (const void*)handle,
                                                     pMemoryWin32HandleProperties);
}

/* Dispatch table indexed by gcl_vk_rs::dispatch::VkProcId (0..69) */
static const void* const g_proc_table[VK_PROC_COUNT] = {
    (const void*)vkGetInstanceProcAddr,                  /* 0 */
    (const void*)vkEnumerateInstanceVersion,             /* 1 */
    (const void*)vkEnumerateInstanceExtensionProperties, /* 2 */
    (const void*)vkEnumerateInstanceLayerProperties,     /* 3 */
    (const void*)vkCreateInstance,                       /* 4 */
    (const void*)vkDestroyInstance,                      /* 5 */
    (const void*)vkEnumeratePhysicalDevices,             /* 6 */
    (const void*)vkGetPhysicalDeviceProperties,          /* 7 */
    (const void*)vkGetPhysicalDeviceProperties2,         /* 8 */
    (const void*)vkGetPhysicalDeviceFeatures,            /* 9 */
    (const void*)vkGetPhysicalDeviceFeatures2,           /* 10 */
    (const void*)vkGetPhysicalDeviceMemoryProperties,    /* 11 */
    (const void*)vkGetPhysicalDeviceMemoryProperties2,   /* 12 */
    (const void*)vkGetPhysicalDeviceQueueFamilyProperties,  /* 13 */
    (const void*)vkGetPhysicalDeviceQueueFamilyProperties2, /* 14 */
    (const void*)vkEnumerateDeviceExtensionProperties,   /* 15 */
    (const void*)vkCreateDevice,                         /* 16 */
    (const void*)vkGetDeviceProcAddr,                    /* 17 */
    (const void*)vkDestroyDevice,                        /* 18 */
    (const void*)vkGetDeviceQueue,                       /* 19 */
    (const void*)vkAllocateMemory,                       /* 20 */
    (const void*)vkFreeMemory,                           /* 21 */
    (const void*)vkMapMemory,                            /* 22 */
    (const void*)vkUnmapMemory,                          /* 23 */
    (const void*)vkCreateBuffer,                         /* 24 */
    (const void*)vkDestroyBuffer,                        /* 25 */
    (const void*)vkGetBufferMemoryRequirements,          /* 26 */
    (const void*)vkBindBufferMemory,                     /* 27 */
    (const void*)vkCreateImage,                          /* 28 */
    (const void*)vkDestroyImage,                         /* 29 */
    (const void*)vkGetImageMemoryRequirements,           /* 30 */
    (const void*)vkBindImageMemory,                      /* 31 */
    (const void*)vkCreateShaderModule,                   /* 32 */
    (const void*)vkDestroyShaderModule,                  /* 33 */
    (const void*)vkCreatePipelineLayout,                 /* 34 */
    (const void*)vkDestroyPipelineLayout,                /* 35 */
    (const void*)vkCreateComputePipelines,               /* 36 */
    (const void*)vkDestroyPipeline,                      /* 37 */
    (const void*)vkCreateCommandPool,                    /* 38 */
    (const void*)vkDestroyCommandPool,                   /* 39 */
    (const void*)vkAllocateCommandBuffers,               /* 40 */
    (const void*)vkFreeCommandBuffers,                   /* 41 */
    (const void*)vkBeginCommandBuffer,                   /* 42 */
    (const void*)vkEndCommandBuffer,                     /* 43 */
    (const void*)vkCmdBindPipeline,                      /* 44 */
    (const void*)vkCmdDispatch,                          /* 45 */
    (const void*)vkCmdCopyBuffer,                        /* 46 */
    (const void*)vkCreateFence,                          /* 47 */
    (const void*)vkDestroyFence,                         /* 48 */
    (const void*)vkGetFenceStatus,                       /* 49 */
    (const void*)vkWaitForFences,                        /* 50 */
    (const void*)vkResetFences,                          /* 51 */
    (const void*)vkCreateSemaphore,                      /* 52 */
    (const void*)vkDestroySemaphore,                     /* 53 */
    (const void*)vkQueueSubmit,                          /* 54 */
    (const void*)vkQueueWaitIdle,                        /* 55 */
    (const void*)vkDeviceWaitIdle,                       /* 56 */
    (const void*)vkCreateWin32SurfaceKHR,                /* 57 */
    (const void*)vkDestroySurfaceKHR,                    /* 58 */
    (const void*)vkGetPhysicalDeviceSurfaceSupportKHR,   /* 59 */
    (const void*)vkGetPhysicalDeviceSurfaceCapabilitiesKHR, /* 60 */
    (const void*)vkGetPhysicalDeviceSurfaceFormatsKHR,   /* 61 */
    (const void*)vkGetPhysicalDeviceSurfacePresentModesKHR, /* 62 */
    (const void*)vkCreateSwapchainKHR,                   /* 63 */
    (const void*)vkDestroySwapchainKHR,                  /* 64 */
    (const void*)vkGetSwapchainImagesKHR,                /* 65 */
    (const void*)vkAcquireNextImageKHR,                  /* 66 */
    (const void*)vkQueuePresentKHR,                      /* 67 */
    (const void*)vkGetMemoryWin32HandleKHR,              /* 68 */
    (const void*)vkGetMemoryWin32HandlePropertiesKHR,    /* 69 */
    (const void*)vkCreateDescriptorSetLayout,            /* 70 */
    (const void*)vkDestroyDescriptorSetLayout,           /* 71 */
    (const void*)vkCreateDescriptorPool,                 /* 72 */
    (const void*)vkDestroyDescriptorPool,                /* 73 */
    (const void*)vkAllocateDescriptorSets,               /* 74 */
    (const void*)vkUpdateDescriptorSets,                 /* 75 */
    (const void*)vkCmdBindDescriptorSets,                /* 76 */
    (const void*)vkCmdPushConstants,                     /* 77 */
    (const void*)vkCreateImageView,                      /* 78 */
    (const void*)vkDestroyImageView,                     /* 79 */
    (const void*)vkCreateRenderPass,                     /* 80 */
    (const void*)vkDestroyRenderPass,                    /* 81 */
    (const void*)vkCreateFramebuffer,                    /* 82 */
    (const void*)vkDestroyFramebuffer,                   /* 83 */
    (const void*)vkCreateGraphicsPipelines,              /* 84 */
    (const void*)vkCmdBeginRenderPass,                   /* 85 */
    (const void*)vkCmdBindVertexBuffers,                 /* 86 */
    (const void*)vkCmdDraw,                              /* 87 */
    (const void*)vkCmdEndRenderPass,                     /* 88 */
};

/* Khronos ICD v5 entry points */
VKAPI_ATTR VkResult VKAPI_CALL vk_icdNegotiateLoaderICDInterfaceVersion(uint32_t* pSupportedVersion) {
    return gcl_vk_negotiate_icd_version(pSupportedVersion);
}

VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vk_icdGetInstanceProcAddr(VkInstance instance, const char* pName) {
    return (PFN_vkVoidFunction)gcl_vk_resolve_instance_proc(
        instance != NULL ? 1u : 0u, pName, g_proc_table, VK_PROC_COUNT);
}

VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vk_icdGetPhysicalDeviceProcAddr(VkInstance instance, const char* pName) {
    (void)instance;
    return (PFN_vkVoidFunction)gcl_vk_resolve_physical_device_proc(pName, g_proc_table, VK_PROC_COUNT);
}

VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vkGetInstanceProcAddr(VkInstance instance, const char* pName) {
    return vk_icdGetInstanceProcAddr(instance, pName);
}

VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vkGetDeviceProcAddr(VkDevice device, const char* pName) {
    if (!device) return NULL;
    return (PFN_vkVoidFunction)gcl_vk_resolve_device_proc(pName, g_proc_table, VK_PROC_COUNT);
}
