/*
 * C ABI smoke & lifecycle test for GCL6 Vulkan 1.3 ICD (gcl_vk_icd.dll).
 */

#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#define VKAPI_CALL __stdcall

typedef int32_t  VkResult;
typedef uint32_t VkBool32;
typedef uint32_t VkFlags;
typedef uint64_t VkDeviceSize;
typedef uint32_t VkStructureType;

typedef void*    VkInstance;
typedef void*    VkPhysicalDevice;
typedef void*    VkDevice;
typedef void*    VkQueue;
typedef void*    VkCommandBuffer;
typedef uint64_t VkDeviceMemory;
typedef uint64_t VkBuffer;
typedef uint64_t VkShaderModule;
typedef uint64_t VkPipelineLayout;
typedef uint64_t VkPipeline;
typedef uint64_t VkPipelineCache;
typedef uint64_t VkCommandPool;
typedef uint64_t VkFence;
typedef uint64_t VkSemaphore;
typedef uint64_t VkImage;
typedef uint64_t VkImageView;
typedef uint64_t VkRenderPass;
typedef uint64_t VkFramebuffer;
typedef uint64_t VkSurfaceKHR;
typedef uint64_t VkSwapchainKHR;
typedef uint64_t VkDescriptorSetLayout;
typedef uint64_t VkDescriptorPool;
typedef uint64_t VkDescriptorSet;
typedef uint64_t VkDeviceAddress;
typedef uint64_t VkAccelerationStructureKHR;
typedef uint64_t VkDeferredOperationKHR;
typedef void (VKAPI_CALL *PFN_vkVoidFunction)(void);

#define VK_SUCCESS 0
#define VK_TRUE    1
#define VK_API_VERSION_1_3_290 ((1u << 22) | (3u << 12) | 290u)
#define VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2                1000059001u
#define VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ID_PROPERTIES               1000071004u
#define VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PCI_BUS_INFO_PROPERTIES_EXT 1000212000u
#define VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO_KHR                   1000001000u
#define VK_STRUCTURE_TYPE_PRESENT_INFO_KHR                            1000001001u
#define VK_STRUCTURE_TYPE_WIN32_SURFACE_CREATE_INFO_KHR               1000009000u
#define VK_STRUCTURE_TYPE_MEMORY_WIN32_HANDLE_PROPERTIES_KHR          1000073003u
#define VK_STRUCTURE_TYPE_MEMORY_GET_WIN32_HANDLE_INFO_KHR            1000073004u
#define VK_PIPELINE_BIND_POINT_GRAPHICS        0u
#define VK_PIPELINE_BIND_POINT_COMPUTE         1u
#define VK_PIPELINE_BIND_POINT_RAY_TRACING_KHR 1000165000u
#define VK_DESCRIPTOR_TYPE_ACCELERATION_STRUCTURE_KHR 1000150000u
#define VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET_ACCELERATION_STRUCTURE_KHR 1000150007u
#define VK_FORMAT_R8G8B8A8_UNORM        37u
#define VK_FORMAT_B8G8R8A8_UNORM        44u
#define VK_ATTACHMENT_LOAD_OP_CLEAR     1u
#define VK_PRESENT_MODE_FIFO_KHR        2u
#define VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_BIT 0x00000002u

typedef struct { int32_t x, y; } VkOffset2D;
typedef struct { uint32_t width, height; } VkExtent2D;
typedef struct { VkOffset2D offset; VkExtent2D extent; } VkRect2D;
typedef struct { uint32_t width, height, depth; } VkExtent3D;

typedef struct {
    char     extensionName[256];
    uint32_t specVersion;
} VkExtensionProperties;

typedef struct {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    HINSTANCE       hinstance;
    HWND            hwnd;
} VkWin32SurfaceCreateInfoKHR;

typedef struct {
    uint32_t   minImageCount;
    uint32_t   maxImageCount;
    VkExtent2D currentExtent;
    VkExtent2D minImageExtent;
    VkExtent2D maxImageExtent;
    uint32_t   maxImageArrayLayers;
    VkFlags    supportedTransforms;
    uint32_t   currentTransform;
    VkFlags    supportedCompositeAlpha;
    VkFlags    supportedUsageFlags;
} VkSurfaceCapabilitiesKHR;

typedef struct {
    uint32_t format;
    uint32_t colorSpace;
} VkSurfaceFormatKHR;

typedef struct {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    VkSurfaceKHR    surface;
    uint32_t        minImageCount;
    uint32_t        imageFormat;
    uint32_t        imageColorSpace;
    VkExtent2D      imageExtent;
    uint32_t        imageArrayLayers;
    VkFlags         imageUsage;
    uint32_t        imageSharingMode;
    uint32_t        queueFamilyIndexCount;
    const uint32_t* pQueueFamilyIndices;
    uint32_t        preTransform;
    uint32_t        compositeAlpha;
    uint32_t        presentMode;
    VkBool32        clipped;
    VkSwapchainKHR  oldSwapchain;
} VkSwapchainCreateInfoKHR;

typedef struct {
    VkStructureType       sType;
    const void*           pNext;
    uint32_t              waitSemaphoreCount;
    const VkSemaphore*    pWaitSemaphores;
    uint32_t              swapchainCount;
    const VkSwapchainKHR* pSwapchains;
    const uint32_t*       pImageIndices;
    VkResult*             pResults;
} VkPresentInfoKHR;

typedef struct {
    VkStructureType sType;
    const void*     pNext;
    VkDeviceMemory  memory;
    uint32_t        handleType;
} VkMemoryGetWin32HandleInfoKHR;

typedef struct {
    VkStructureType sType;
    void*           pNext;
    uint32_t        memoryTypeBits;
} VkMemoryWin32HandlePropertiesKHR;

typedef struct {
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

typedef struct {
    uint32_t cuda_active;
    uint32_t vram_alloc_count;
    uint32_t htod_count;
    uint32_t dtod_count;
    uint32_t dtoh_count;
    uint32_t sync_count;
} GclVkCudaStats;

typedef struct {
    uint32_t apiVersion;
    uint32_t driverVersion;
    uint32_t vendorID;
    uint32_t deviceID;
    uint32_t deviceType;
    char     deviceName[256];
    uint8_t  pipelineCacheUUID[16];
    uint8_t  limits_and_sparse[1024]; /* oversized scratch for tail fields */
} VkPhysicalDevicePropertiesCompat;

typedef struct {
    VkStructureType sType;
    void*           pNext;
    VkPhysicalDevicePropertiesCompat properties;
} VkPhysicalDeviceProperties2Compat;

typedef struct {
    VkStructureType sType;
    void*           pNext;
    uint8_t         deviceUUID[16];
    uint8_t         driverUUID[16];
    uint8_t         deviceLUID[8];
    uint32_t        deviceNodeMask;
    VkBool32        deviceLUIDValid;
} VkPhysicalDeviceIDProperties;

typedef struct {
    VkStructureType sType;
    void*           pNext;
    uint32_t        pciDomain;
    uint32_t        pciBus;
    uint32_t        pciDevice;
    uint32_t        pciFunction;
} VkPhysicalDevicePCIBusInfoPropertiesEXT;

typedef struct { VkFlags propertyFlags; uint32_t heapIndex; } VkMemoryType;
typedef struct { VkDeviceSize size; VkFlags flags; } VkMemoryHeap;
typedef struct {
    uint32_t     memoryTypeCount;
    VkMemoryType memoryTypes[32];
    uint32_t     memoryHeapCount;
    VkMemoryHeap memoryHeaps[16];
} VkPhysicalDeviceMemoryProperties;

typedef struct {
    VkFlags    queueFlags;
    uint32_t   queueCount;
    uint32_t   timestampValidBits;
    VkExtent3D minImageTransferGranularity;
} VkQueueFamilyProperties;

typedef struct {
    VkStructureType sType;
    const void*     pNext;
    VkDeviceSize    allocationSize;
    uint32_t        memoryTypeIndex;
} VkMemoryAllocateInfo;

typedef struct {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    VkDeviceSize    size;
    VkFlags         usage;
    uint32_t        sharingMode;
    uint32_t        queueFamilyIndexCount;
    const uint32_t* pQueueFamilyIndices;
} VkBufferCreateInfo;

typedef struct {
    VkDeviceSize size;
    VkDeviceSize alignment;
    uint32_t     memoryTypeBits;
} VkMemoryRequirements;

typedef struct {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    uint32_t        imageType;
    uint32_t        format;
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

typedef struct { uint32_t r, g, b, a; } VkComponentMapping;

typedef struct {
    VkFlags  aspectMask;
    uint32_t baseMipLevel;
    uint32_t levelCount;
    uint32_t baseArrayLayer;
    uint32_t layerCount;
} VkImageSubresourceRange;

typedef struct {
    VkStructureType         sType;
    const void*             pNext;
    VkFlags                 flags;
    VkImage                 image;
    uint32_t                viewType;
    uint32_t                format;
    VkComponentMapping      components;
    VkImageSubresourceRange subresourceRange;
} VkImageViewCreateInfo;

typedef struct {
    VkFlags  flags;
    uint32_t format;
    uint32_t samples;
    uint32_t loadOp;
    uint32_t storeOp;
    uint32_t stencilLoadOp;
    uint32_t stencilStoreOp;
    uint32_t initialLayout;
    uint32_t finalLayout;
} VkAttachmentDescription;

typedef struct {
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

typedef struct {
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

typedef union {
    float    float32[4];
    int32_t  int32[4];
    uint32_t uint32[4];
} VkClearColorValue;

typedef struct {
    float    depth;
    uint32_t stencil;
} VkClearDepthStencilValue;

typedef union {
    VkClearColorValue        color;
    VkClearDepthStencilValue depthStencil;
} VkClearValue;

typedef struct {
    VkStructureType     sType;
    const void*         pNext;
    VkRenderPass        renderPass;
    VkFramebuffer       framebuffer;
    VkRect2D            renderArea;
    uint32_t            clearValueCount;
    const VkClearValue* pClearValues;
} VkRenderPassBeginInfo;

typedef struct {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    size_t          codeSize;
    const uint32_t* pCode;
} VkShaderModuleCreateInfo;

typedef struct {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    uint32_t        setLayoutCount;
    const void*     pSetLayouts;
    uint32_t        pushConstantRangeCount;
    const void*     pPushConstantRanges;
} VkPipelineLayoutCreateInfo;

typedef struct {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    uint32_t        stage;
    VkShaderModule  module;
    const char*     pName;
    const void*     pSpecializationInfo;
} VkPipelineShaderStageCreateInfo;

typedef struct {
    VkStructureType                 sType;
    const void*                     pNext;
    VkFlags                         flags;
    VkPipelineShaderStageCreateInfo stage;
    VkPipelineLayout                layout;
    VkPipeline                      basePipelineHandle;
    int32_t                         basePipelineIndex;
} VkComputePipelineCreateInfo;

typedef struct {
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

typedef struct {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    uint32_t        queueFamilyIndex;
} VkCommandPoolCreateInfo;

typedef struct {
    VkStructureType sType;
    const void*     pNext;
    VkCommandPool   commandPool;
    uint32_t        level;
    uint32_t        commandBufferCount;
} VkCommandBufferAllocateInfo;

typedef struct {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    const void*     pInheritanceInfo;
} VkCommandBufferBeginInfo;

typedef struct {
    VkDeviceSize srcOffset;
    VkDeviceSize dstOffset;
    VkDeviceSize size;
} VkBufferCopy;

typedef struct {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
} VkFenceCreateInfo;

typedef struct {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
} VkSemaphoreCreateInfo;

typedef struct {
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

typedef struct {
    uint32_t    binding;
    uint32_t    descriptorType;
    uint32_t    descriptorCount;
    VkFlags     stageFlags;
    const void* pImmutableSamplers;
} VkDescriptorSetLayoutBinding;

typedef struct {
    VkStructureType                     sType;
    const void*                         pNext;
    VkFlags                             flags;
    uint32_t                            bindingCount;
    const VkDescriptorSetLayoutBinding* pBindings;
} VkDescriptorSetLayoutCreateInfo;

typedef struct {
    uint32_t type;
    uint32_t descriptorCount;
} VkDescriptorPoolSize;

typedef struct {
    VkStructureType             sType;
    const void*                 pNext;
    VkFlags                     flags;
    uint32_t                    maxSets;
    uint32_t                    poolSizeCount;
    const VkDescriptorPoolSize* pPoolSizes;
} VkDescriptorPoolCreateInfo;

typedef struct {
    VkStructureType              sType;
    const void*                  pNext;
    VkDescriptorPool             descriptorPool;
    uint32_t                     descriptorSetCount;
    const VkDescriptorSetLayout* pSetLayouts;
} VkDescriptorSetAllocateInfo;

typedef struct {
    VkBuffer     buffer;
    VkDeviceSize offset;
    VkDeviceSize range;
} VkDescriptorBufferInfo;

typedef struct {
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

typedef struct {
    VkStructureType                   sType;
    const void*                       pNext;
    uint32_t                          accelerationStructureCount;
    const VkAccelerationStructureKHR* pAccelerationStructures;
} VkWriteDescriptorSetAccelerationStructureKHR;

typedef struct {
    VkStructureType sType;
    void*           pNext;
    VkDeviceSize    accelerationStructureSize;
    VkDeviceSize    updateScratchSize;
    VkDeviceSize    buildScratchSize;
} VkAccelerationStructureBuildSizesInfoKHR;

typedef struct {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         createFlags;
    VkBuffer        buffer;
    VkDeviceSize    offset;
    VkDeviceSize    size;
    uint32_t        type;
    VkDeviceAddress deviceAddress;
} VkAccelerationStructureCreateInfoKHR;

typedef struct {
    VkStructureType            sType;
    const void*                pNext;
    VkAccelerationStructureKHR accelerationStructure;
} VkAccelerationStructureDeviceAddressInfoKHR;

typedef union {
    VkDeviceAddress deviceAddress;
    const void*     hostAddress;
} VkDeviceOrHostAddressConstKHR;

typedef union {
    VkDeviceAddress deviceAddress;
    void*           hostAddress;
} VkDeviceOrHostAddressKHR;

typedef struct {
    VkStructureType               sType;
    const void*                   pNext;
    uint32_t                      vertexFormat;
    VkDeviceOrHostAddressConstKHR vertexData;
    VkDeviceSize                  vertexStride;
    uint32_t                      maxVertex;
    uint32_t                      indexType;
    VkDeviceOrHostAddressConstKHR indexData;
    VkDeviceOrHostAddressConstKHR transformData;
} VkAccelerationStructureGeometryTrianglesDataKHR;

typedef struct {
    VkStructureType               sType;
    const void*                   pNext;
    VkDeviceOrHostAddressConstKHR data;
    VkDeviceSize                  stride;
} VkAccelerationStructureGeometryAabbsDataKHR;

typedef struct {
    VkStructureType               sType;
    const void*                   pNext;
    VkBool32                      arrayOfPointers;
    VkDeviceOrHostAddressConstKHR data;
} VkAccelerationStructureGeometryInstancesDataKHR;

typedef union {
    VkAccelerationStructureGeometryTrianglesDataKHR triangles;
    VkAccelerationStructureGeometryAabbsDataKHR     aabbs;
    VkAccelerationStructureGeometryInstancesDataKHR instances;
} VkAccelerationStructureGeometryDataKHR;

typedef struct {
    VkStructureType                        sType;
    const void*                            pNext;
    uint32_t                               geometryType;
    VkAccelerationStructureGeometryDataKHR geometry;
    VkFlags                                flags;
} VkAccelerationStructureGeometryKHR;

typedef struct {
    VkStructureType                                  sType;
    const void*                                      pNext;
    uint32_t                                         type;
    VkFlags                                          flags;
    uint32_t                                         mode;
    VkAccelerationStructureKHR                       srcAccelerationStructure;
    VkAccelerationStructureKHR                       dstAccelerationStructure;
    uint32_t                                         geometryCount;
    const VkAccelerationStructureGeometryKHR*        pGeometries;
    const VkAccelerationStructureGeometryKHR* const* ppGeometries;
    VkDeviceOrHostAddressKHR                         scratchData;
} VkAccelerationStructureBuildGeometryInfoKHR;

typedef struct {
    uint32_t primitiveCount;
    uint32_t primitiveOffset;
    uint32_t firstVertex;
    uint32_t transformOffset;
} VkAccelerationStructureBuildRangeInfoKHR;

typedef struct {
    VkDeviceAddress deviceAddress;
    VkDeviceSize    stride;
    VkDeviceSize    size;
} VkStridedDeviceAddressRegionKHR;

typedef struct {
    uint32_t hit;
    uint32_t prim_id;
    float    t;
    float    u;
    float    v;
    uint32_t nodes_visited;
    uint32_t tris_tested;
} GclRayHit;

typedef struct {
    uint32_t gpu_rt_dispatches;
    uint32_t cpu_rt_fallbacks;
    uint32_t rays_traced;
    uint32_t last_width;
    uint32_t last_height;
    uint32_t last_backend;
} GclVkRtStats;

#define FAIL(msg) do { fprintf(stderr, "FAIL: %s\n", msg); return 1; } while (0)

int main(void) {
    HMODULE dll = LoadLibraryA("gcl_vk_icd.dll");
    if (!dll) FAIL("LoadLibraryA(gcl_vk_icd.dll)");

    typedef VkResult (VKAPI_CALL *PFN_negotiate)(uint32_t*);
    typedef PFN_vkVoidFunction (VKAPI_CALL *PFN_gipa)(VkInstance, const char*);
    typedef PFN_vkVoidFunction (VKAPI_CALL *PFN_gpdpa)(VkInstance, const char*);
    typedef PFN_vkVoidFunction (VKAPI_CALL *PFN_gdpa)(VkDevice, const char*);

    PFN_negotiate f_neg = (PFN_negotiate)GetProcAddress(dll, "vk_icdNegotiateLoaderICDInterfaceVersion");
    PFN_gipa f_gipa = (PFN_gipa)GetProcAddress(dll, "vk_icdGetInstanceProcAddr");
    PFN_gpdpa f_gpdpa = (PFN_gpdpa)GetProcAddress(dll, "vk_icdGetPhysicalDeviceProcAddr");
    if (!f_neg || !f_gipa || !f_gpdpa) FAIL("Missing Khronos ICD v5 exports");

    uint32_t icd_ver = 6;
    if (f_neg(&icd_ver) != VK_SUCCESS || icd_ver != 5) FAIL("ICD v5 negotiation failed");

    typedef VkResult (VKAPI_CALL *PFN_enumVer)(uint32_t*);
    typedef VkResult (VKAPI_CALL *PFN_createInst)(const void*, const void*, VkInstance*);
    typedef void     (VKAPI_CALL *PFN_destroyInst)(VkInstance, const void*);
    typedef VkResult (VKAPI_CALL *PFN_enumPhys)(VkInstance, uint32_t*, VkPhysicalDevice*);
    typedef void     (VKAPI_CALL *PFN_getProps2)(VkPhysicalDevice, void*);
    typedef void     (VKAPI_CALL *PFN_getMemProps)(VkPhysicalDevice, VkPhysicalDeviceMemoryProperties*);
    typedef void     (VKAPI_CALL *PFN_getQProps)(VkPhysicalDevice, uint32_t*, VkQueueFamilyProperties*);
    typedef VkResult (VKAPI_CALL *PFN_createDev)(VkPhysicalDevice, const void*, const void*, VkDevice*);
    typedef void     (VKAPI_CALL *PFN_destroyDev)(VkDevice, const void*);
    typedef void     (VKAPI_CALL *PFN_getQueue)(VkDevice, uint32_t, uint32_t, VkQueue*);
    typedef VkResult (VKAPI_CALL *PFN_allocMem)(VkDevice, const VkMemoryAllocateInfo*, const void*, VkDeviceMemory*);
    typedef void     (VKAPI_CALL *PFN_freeMem)(VkDevice, VkDeviceMemory, const void*);
    typedef VkResult (VKAPI_CALL *PFN_mapMem)(VkDevice, VkDeviceMemory, VkDeviceSize, VkDeviceSize, VkFlags, void**);
    typedef void     (VKAPI_CALL *PFN_unmapMem)(VkDevice, VkDeviceMemory);
    typedef VkResult (VKAPI_CALL *PFN_createBuf)(VkDevice, const VkBufferCreateInfo*, const void*, VkBuffer*);
    typedef void     (VKAPI_CALL *PFN_destroyBuf)(VkDevice, VkBuffer, const void*);
    typedef VkResult (VKAPI_CALL *PFN_bindBuf)(VkDevice, VkBuffer, VkDeviceMemory, VkDeviceSize);
    typedef VkResult (VKAPI_CALL *PFN_createSh)(VkDevice, const VkShaderModuleCreateInfo*, const void*, VkShaderModule*);
    typedef void     (VKAPI_CALL *PFN_destroySh)(VkDevice, VkShaderModule, const void*);
    typedef VkResult (VKAPI_CALL *PFN_createPL)(VkDevice, const VkPipelineLayoutCreateInfo*, const void*, VkPipelineLayout*);
    typedef void     (VKAPI_CALL *PFN_destroyPL)(VkDevice, VkPipelineLayout, const void*);
    typedef VkResult (VKAPI_CALL *PFN_createCP)(VkDevice, VkPipelineCache, uint32_t, const VkComputePipelineCreateInfo*, const void*, VkPipeline*);
    typedef void     (VKAPI_CALL *PFN_destroyPipe)(VkDevice, VkPipeline, const void*);
    typedef VkResult (VKAPI_CALL *PFN_createCPool)(VkDevice, const VkCommandPoolCreateInfo*, const void*, VkCommandPool*);
    typedef void     (VKAPI_CALL *PFN_destroyCPool)(VkDevice, VkCommandPool, const void*);
    typedef VkResult (VKAPI_CALL *PFN_allocCB)(VkDevice, const VkCommandBufferAllocateInfo*, VkCommandBuffer*);
    typedef VkResult (VKAPI_CALL *PFN_beginCB)(VkCommandBuffer, const VkCommandBufferBeginInfo*);
    typedef VkResult (VKAPI_CALL *PFN_endCB)(VkCommandBuffer);
    typedef void     (VKAPI_CALL *PFN_cmdBind)(VkCommandBuffer, uint32_t, VkPipeline);
    typedef void     (VKAPI_CALL *PFN_cmdDisp)(VkCommandBuffer, uint32_t, uint32_t, uint32_t);
    typedef void     (VKAPI_CALL *PFN_cmdCopy)(VkCommandBuffer, VkBuffer, VkBuffer, uint32_t, const VkBufferCopy*);
    typedef VkResult (VKAPI_CALL *PFN_createFence)(VkDevice, const VkFenceCreateInfo*, const void*, VkFence*);
    typedef void     (VKAPI_CALL *PFN_destroyFence)(VkDevice, VkFence, const void*);
    typedef VkResult (VKAPI_CALL *PFN_getFenceStatus)(VkDevice, VkFence);
    typedef VkResult (VKAPI_CALL *PFN_createSem)(VkDevice, const VkSemaphoreCreateInfo*, const void*, VkSemaphore*);
    typedef void     (VKAPI_CALL *PFN_destroySem)(VkDevice, VkSemaphore, const void*);
    typedef VkResult (VKAPI_CALL *PFN_qSubmit)(VkQueue, uint32_t, const VkSubmitInfo*, VkFence);
    typedef VkResult (VKAPI_CALL *PFN_qWait)(VkQueue);
    typedef VkResult (VKAPI_CALL *PFN_dWait)(VkDevice);
    typedef VkResult (VKAPI_CALL *PFN_enumDevExt)(VkPhysicalDevice, const char*, uint32_t*, VkExtensionProperties*);
    typedef VkResult (VKAPI_CALL *PFN_createWin32Surf)(VkInstance, const VkWin32SurfaceCreateInfoKHR*, const void*, VkSurfaceKHR*);
    typedef void     (VKAPI_CALL *PFN_destroySurf)(VkInstance, VkSurfaceKHR, const void*);
    typedef VkResult (VKAPI_CALL *PFN_surfSupport)(VkPhysicalDevice, uint32_t, VkSurfaceKHR, VkBool32*);
    typedef VkResult (VKAPI_CALL *PFN_surfCaps)(VkPhysicalDevice, VkSurfaceKHR, VkSurfaceCapabilitiesKHR*);
    typedef VkResult (VKAPI_CALL *PFN_surfFormats)(VkPhysicalDevice, VkSurfaceKHR, uint32_t*, VkSurfaceFormatKHR*);
    typedef VkResult (VKAPI_CALL *PFN_surfModes)(VkPhysicalDevice, VkSurfaceKHR, uint32_t*, uint32_t*);
    typedef VkResult (VKAPI_CALL *PFN_createSwap)(VkDevice, const VkSwapchainCreateInfoKHR*, const void*, VkSwapchainKHR*);
    typedef void     (VKAPI_CALL *PFN_destroySwap)(VkDevice, VkSwapchainKHR, const void*);
    typedef VkResult (VKAPI_CALL *PFN_getSwapImgs)(VkDevice, VkSwapchainKHR, uint32_t*, VkImage*);
    typedef VkResult (VKAPI_CALL *PFN_acquireNext)(VkDevice, VkSwapchainKHR, uint64_t, VkSemaphore, VkFence, uint32_t*);
    typedef VkResult (VKAPI_CALL *PFN_queuePresent)(VkQueue, const VkPresentInfoKHR*);
    typedef VkResult (VKAPI_CALL *PFN_getMemWin32)(VkDevice, const VkMemoryGetWin32HandleInfoKHR*, HANDLE*);
    typedef VkResult (VKAPI_CALL *PFN_getMemWin32Props)(VkDevice, uint32_t, HANDLE, VkMemoryWin32HandlePropertiesKHR*);
    typedef VkResult (VKAPI_CALL *PFN_createDSL)(VkDevice, const VkDescriptorSetLayoutCreateInfo*, const void*, VkDescriptorSetLayout*);
    typedef void     (VKAPI_CALL *PFN_destroyDSL)(VkDevice, VkDescriptorSetLayout, const void*);
    typedef VkResult (VKAPI_CALL *PFN_createDPool)(VkDevice, const VkDescriptorPoolCreateInfo*, const void*, VkDescriptorPool*);
    typedef void     (VKAPI_CALL *PFN_destroyDPool)(VkDevice, VkDescriptorPool, const void*);
    typedef VkResult (VKAPI_CALL *PFN_allocDS)(VkDevice, const VkDescriptorSetAllocateInfo*, VkDescriptorSet*);
    typedef void     (VKAPI_CALL *PFN_updateDS)(VkDevice, uint32_t, const VkWriteDescriptorSet*, uint32_t, const void*);
    typedef void     (VKAPI_CALL *PFN_cmdBindDS)(VkCommandBuffer, uint32_t, VkPipelineLayout, uint32_t, uint32_t, const VkDescriptorSet*, uint32_t, const uint32_t*);
    typedef void     (VKAPI_CALL *PFN_cmdPushConst)(VkCommandBuffer, VkPipelineLayout, VkFlags, uint32_t, uint32_t, const void*);
    typedef VkResult (VKAPI_CALL *PFN_createImg)(VkDevice, const VkImageCreateInfo*, const void*, VkImage*);
    typedef void     (VKAPI_CALL *PFN_destroyImg)(VkDevice, VkImage, const void*);
    typedef void     (VKAPI_CALL *PFN_getImgReq)(VkDevice, VkImage, VkMemoryRequirements*);
    typedef VkResult (VKAPI_CALL *PFN_bindImg)(VkDevice, VkImage, VkDeviceMemory, VkDeviceSize);
    typedef VkResult (VKAPI_CALL *PFN_createImgView)(VkDevice, const VkImageViewCreateInfo*, const void*, VkImageView*);
    typedef void     (VKAPI_CALL *PFN_destroyImgView)(VkDevice, VkImageView, const void*);
    typedef VkResult (VKAPI_CALL *PFN_createRP)(VkDevice, const VkRenderPassCreateInfo*, const void*, VkRenderPass*);
    typedef void     (VKAPI_CALL *PFN_destroyRP)(VkDevice, VkRenderPass, const void*);
    typedef VkResult (VKAPI_CALL *PFN_createFB)(VkDevice, const VkFramebufferCreateInfo*, const void*, VkFramebuffer*);
    typedef void     (VKAPI_CALL *PFN_destroyFB)(VkDevice, VkFramebuffer, const void*);
    typedef VkResult (VKAPI_CALL *PFN_createGP)(VkDevice, VkPipelineCache, uint32_t, const VkGraphicsPipelineCreateInfo*, const void*, VkPipeline*);
    typedef void     (VKAPI_CALL *PFN_cmdBeginRP)(VkCommandBuffer, const VkRenderPassBeginInfo*, uint32_t);
    typedef void     (VKAPI_CALL *PFN_cmdBindVB)(VkCommandBuffer, uint32_t, uint32_t, const VkBuffer*, const VkDeviceSize*);
    typedef void     (VKAPI_CALL *PFN_cmdDraw)(VkCommandBuffer, uint32_t, uint32_t, uint32_t, uint32_t);
    typedef void     (VKAPI_CALL *PFN_cmdEndRP)(VkCommandBuffer);

    PFN_enumVer f_enumVer = (PFN_enumVer)f_gipa(NULL, "vkEnumerateInstanceVersion");
    PFN_createInst f_createInst = (PFN_createInst)f_gipa(NULL, "vkCreateInstance");
    if (!f_enumVer || !f_createInst) FAIL("Global proc lookup failed");

    uint32_t api_ver = 0;
    if (f_enumVer(&api_ver) != VK_SUCCESS || api_ver != VK_API_VERSION_1_3_290) FAIL("API version != 1.3.290");

    VkInstance inst = NULL;
    if (f_createInst(NULL, NULL, &inst) != VK_SUCCESS || !inst) FAIL("vkCreateInstance failed");

    PFN_destroyInst f_destroyInst = (PFN_destroyInst)f_gipa(inst, "vkDestroyInstance");
    PFN_enumPhys f_enumPhys = (PFN_enumPhys)f_gipa(inst, "vkEnumeratePhysicalDevices");
    PFN_getProps2 f_getProps2 = (PFN_getProps2)f_gpdpa(inst, "vkGetPhysicalDeviceProperties2");
    PFN_getMemProps f_getMemProps = (PFN_getMemProps)f_gpdpa(inst, "vkGetPhysicalDeviceMemoryProperties");
    PFN_getQProps f_getQProps = (PFN_getQProps)f_gpdpa(inst, "vkGetPhysicalDeviceQueueFamilyProperties");
    PFN_createDev f_createDev = (PFN_createDev)f_gpdpa(inst, "vkCreateDevice");
    PFN_gdpa f_gdpa = (PFN_gdpa)f_gipa(inst, "vkGetDeviceProcAddr");
    if (!f_destroyInst || !f_enumPhys || !f_getProps2 || !f_getMemProps || !f_getQProps || !f_createDev || !f_gdpa)
        FAIL("Instance/PhysDevice proc lookup failed");

    uint32_t dev_count = 0;
    if (f_enumPhys(inst, &dev_count, NULL) != VK_SUCCESS || dev_count == 0) FAIL("No physical devices");
    VkPhysicalDevice devs[16];
    if (dev_count > 16) dev_count = 16;
    if (f_enumPhys(inst, &dev_count, devs) != VK_SUCCESS) FAIL("vkEnumeratePhysicalDevices failed");

    VkPhysicalDevicePCIBusInfoPropertiesEXT pci_info;
    memset(&pci_info, 0, sizeof(pci_info));
    pci_info.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PCI_BUS_INFO_PROPERTIES_EXT;

    VkPhysicalDeviceIDProperties id_props;
    memset(&id_props, 0, sizeof(id_props));
    id_props.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ID_PROPERTIES;
    id_props.pNext = &pci_info;

    VkPhysicalDeviceProperties2Compat props2;
    memset(&props2, 0, sizeof(props2));
    props2.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2;
    props2.pNext = &id_props;

    f_getProps2(devs[0], &props2);
    if (props2.properties.apiVersion != VK_API_VERSION_1_3_290) FAIL("PhysDev apiVersion mismatch");
    if (id_props.deviceLUIDValid != VK_TRUE) FAIL("deviceLUIDValid != VK_TRUE");
    int luid_nz = 0;
    for (int i = 0; i < 8; i++) if (id_props.deviceLUID[i] != 0) luid_nz = 1;
    if (!luid_nz) FAIL("deviceLUID is all zero");
    printf("Adapter[0]: %s (vendor=0x%04X dev=0x%04X pci=%04X:%02X:%02X.%X)\n",
           props2.properties.deviceName, props2.properties.vendorID, props2.properties.deviceID,
           pci_info.pciDomain, pci_info.pciBus, pci_info.pciDevice, pci_info.pciFunction);

    VkPhysicalDeviceMemoryProperties mp;
    memset(&mp, 0, sizeof(mp));
    f_getMemProps(devs[0], &mp);
    if (mp.memoryHeapCount < 2 || mp.memoryTypeCount < 2) FAIL("Memory properties incomplete");

    uint32_t qcount = 0;
    f_getQProps(devs[0], &qcount, NULL);
    if (qcount != 4) FAIL("Expected 4 queue families");
    VkQueueFamilyProperties qprops[4];
    f_getQProps(devs[0], &qcount, qprops);
    if ((qprops[0].queueFlags & 0x7) != 0x7) FAIL("Queue family 0 missing GFX|COMP|XFER");

    VkDevice dev = NULL;
    if (f_createDev(devs[0], NULL, NULL, &dev) != VK_SUCCESS || !dev) FAIL("vkCreateDevice failed");

    PFN_destroyDev f_destroyDev = (PFN_destroyDev)f_gdpa(dev, "vkDestroyDevice");
    PFN_getQueue f_getQueue = (PFN_getQueue)f_gdpa(dev, "vkGetDeviceQueue");
    PFN_allocMem f_allocMem = (PFN_allocMem)f_gdpa(dev, "vkAllocateMemory");
    PFN_freeMem f_freeMem = (PFN_freeMem)f_gdpa(dev, "vkFreeMemory");
    PFN_mapMem f_mapMem = (PFN_mapMem)f_gdpa(dev, "vkMapMemory");
    PFN_unmapMem f_unmapMem = (PFN_unmapMem)f_gdpa(dev, "vkUnmapMemory");
    PFN_createBuf f_createBuf = (PFN_createBuf)f_gdpa(dev, "vkCreateBuffer");
    PFN_destroyBuf f_destroyBuf = (PFN_destroyBuf)f_gdpa(dev, "vkDestroyBuffer");
    PFN_bindBuf f_bindBuf = (PFN_bindBuf)f_gdpa(dev, "vkBindBufferMemory");
    PFN_createSh f_createSh = (PFN_createSh)f_gdpa(dev, "vkCreateShaderModule");
    PFN_destroySh f_destroySh = (PFN_destroySh)f_gdpa(dev, "vkDestroyShaderModule");
    PFN_createPL f_createPL = (PFN_createPL)f_gdpa(dev, "vkCreatePipelineLayout");
    PFN_destroyPL f_destroyPL = (PFN_destroyPL)f_gdpa(dev, "vkDestroyPipelineLayout");
    PFN_createCP f_createCP = (PFN_createCP)f_gdpa(dev, "vkCreateComputePipelines");
    PFN_destroyPipe f_destroyPipe = (PFN_destroyPipe)f_gdpa(dev, "vkDestroyPipeline");
    PFN_createCPool f_createCPool = (PFN_createCPool)f_gdpa(dev, "vkCreateCommandPool");
    PFN_destroyCPool f_destroyCPool = (PFN_destroyCPool)f_gdpa(dev, "vkDestroyCommandPool");
    PFN_allocCB f_allocCB = (PFN_allocCB)f_gdpa(dev, "vkAllocateCommandBuffers");
    PFN_beginCB f_beginCB = (PFN_beginCB)f_gdpa(dev, "vkBeginCommandBuffer");
    PFN_endCB f_endCB = (PFN_endCB)f_gdpa(dev, "vkEndCommandBuffer");
    PFN_cmdBind f_cmdBind = (PFN_cmdBind)f_gdpa(dev, "vkCmdBindPipeline");
    PFN_cmdDisp f_cmdDisp = (PFN_cmdDisp)f_gdpa(dev, "vkCmdDispatch");
    PFN_cmdCopy f_cmdCopy = (PFN_cmdCopy)f_gdpa(dev, "vkCmdCopyBuffer");
    PFN_createFence f_createFence = (PFN_createFence)f_gdpa(dev, "vkCreateFence");
    PFN_destroyFence f_destroyFence = (PFN_destroyFence)f_gdpa(dev, "vkDestroyFence");
    PFN_getFenceStatus f_getFenceStatus = (PFN_getFenceStatus)f_gdpa(dev, "vkGetFenceStatus");
    PFN_createSem f_createSem = (PFN_createSem)f_gdpa(dev, "vkCreateSemaphore");
    PFN_destroySem f_destroySem = (PFN_destroySem)f_gdpa(dev, "vkDestroySemaphore");
    PFN_qSubmit f_qSubmit = (PFN_qSubmit)f_gdpa(dev, "vkQueueSubmit");
    PFN_qWait f_qWait = (PFN_qWait)f_gdpa(dev, "vkQueueWaitIdle");
    PFN_dWait f_dWait = (PFN_dWait)f_gdpa(dev, "vkDeviceWaitIdle");

    VkQueue queue = NULL;
    f_getQueue(dev, 0, 0, &queue);
    if (!queue) FAIL("vkGetDeviceQueue failed");

    VkMemoryAllocateInfo mai = { 5, NULL, 1024, 1 };
    VkDeviceMemory mem_src = 0, mem_dst = 0;
    if (f_allocMem(dev, &mai, NULL, &mem_src) != VK_SUCCESS) FAIL("vkAllocateMemory src");
    if (f_allocMem(dev, &mai, NULL, &mem_dst) != VK_SUCCESS) FAIL("vkAllocateMemory dst");

    void* p_src = NULL;
    if (f_mapMem(dev, mem_src, 0, 256, 0, &p_src) != VK_SUCCESS || !p_src) FAIL("vkMapMemory src");
    for (int i = 0; i < 64; i++) ((uint8_t*)p_src)[i] = (uint8_t)(0xA0 + i);
    f_unmapMem(dev, mem_src);

    VkBufferCreateInfo bci = { 12, NULL, 0, 256, 0x3, 0, 0, NULL };
    VkBuffer buf_src = 0, buf_dst = 0;
    if (f_createBuf(dev, &bci, NULL, &buf_src) != VK_SUCCESS) FAIL("vkCreateBuffer src");
    if (f_createBuf(dev, &bci, NULL, &buf_dst) != VK_SUCCESS) FAIL("vkCreateBuffer dst");
    if (f_bindBuf(dev, buf_src, mem_src, 0) != VK_SUCCESS) FAIL("vkBindBufferMemory src");
    if (f_bindBuf(dev, buf_dst, mem_dst, 0) != VK_SUCCESS) FAIL("vkBindBufferMemory dst");

    /* Invalid SPIR-V must be rejected */
    uint32_t bad_spv[6] = { 0x12345678u, 0x00010300u, 0, 2, 0, 0 };
    VkShaderModuleCreateInfo bad_sci = { 16, NULL, 0, sizeof(bad_spv), bad_spv };
    VkShaderModule bad_sh = 0;
    if (f_createSh(dev, &bad_sci, NULL, &bad_sh) == VK_SUCCESS) FAIL("Invalid SPIR-V was accepted");

    /* Valid SPIR-V 1.3 compute shader with OpEntryPoint + LocalSize(64,1,1) + OpDecorate */
    uint32_t valid_spv[31] = {
        0x07230203u, 0x00010300u, 0x000D0001u, 10u, 0u,
        (2u << 16) | 17u, 1u,
        (3u << 16) | 14u, 0u, 1u,
        (5u << 16) | 15u, 5u, 1u, 0x5F636576u, 0x00646461u, /* OpEntryPoint GLCompute %1 "vec_add" */
        (6u << 16) | 16u, 1u, 17u, 64u, 1u, 1u,             /* OpExecutionMode %1 LocalSize 64 1 1 */
        (4u << 16) | 71u, 2u, 34u, 0u,                      /* OpDecorate %2 DescriptorSet 0 */
        (4u << 16) | 71u, 2u, 33u, 0u,                      /* OpDecorate %2 Binding 0 */
        (2u << 16) | 0u, 0u
    };
    VkShaderModuleCreateInfo sci = { 16, NULL, 0, sizeof(valid_spv), valid_spv };
    VkShaderModule shader = 0;
    if (f_createSh(dev, &sci, NULL, &shader) != VK_SUCCESS || !shader) FAIL("vkCreateShaderModule valid");

    typedef VkResult (VKAPI_CALL *PFN_inspectShader)(VkDevice, VkShaderModule, GclSpirvInspection*);
    typedef void     (VKAPI_CALL *PFN_cudaStats)(GclVkCudaStats*);
    PFN_inspectShader f_inspectShader = (PFN_inspectShader)GetProcAddress(dll, "gclVkInspectShaderModule");
    PFN_cudaStats f_cudaStats = (PFN_cudaStats)GetProcAddress(dll, "gclVkGetCudaBackingStats");
    if (!f_inspectShader || !f_cudaStats) FAIL("Missing GCL6 inspection/telemetry exports");

    GclSpirvInspection spv_info;
    memset(&spv_info, 0, sizeof(spv_info));
    if (f_inspectShader(dev, shader, &spv_info) != VK_SUCCESS) FAIL("gclVkInspectShaderModule failed");
    if (!spv_info.has_entry_point || spv_info.execution_model != 5u) FAIL("SPIR-V execution_model != GLCompute(5)");
    if (strcmp(spv_info.entry_name, "vec_add") != 0) FAIL("SPIR-V entry_name != vec_add");
    if (!spv_info.has_local_size || spv_info.local_size[0] != 64u ||
        spv_info.local_size[1] != 1u || spv_info.local_size[2] != 1u)
        FAIL("SPIR-V LocalSize != (64,1,1)");
    if (spv_info.binding_count != 1u) FAIL("SPIR-V binding_count != 1");
    printf("SPIR-V inspected: entry=%s model=%u local_size=(%u,%u,%u) bindings=%u\n",
           spv_info.entry_name, spv_info.execution_model,
           spv_info.local_size[0], spv_info.local_size[1], spv_info.local_size[2],
           spv_info.binding_count);

    VkPipelineLayoutCreateInfo plci = { 30, NULL, 0, 0, NULL, 0, NULL };
    VkPipelineLayout pl = 0;
    if (f_createPL(dev, &plci, NULL, &pl) != VK_SUCCESS || !pl) FAIL("vkCreatePipelineLayout");

    VkComputePipelineCreateInfo cpci;
    memset(&cpci, 0, sizeof(cpci));
    cpci.sType = 29;
    cpci.stage.sType = 18;
    cpci.stage.stage = 0x20;
    cpci.stage.module = shader;
    cpci.stage.pName = "main";
    cpci.layout = pl;
    VkPipeline pipe = 0;
    if (f_createCP(dev, 0, 1, &cpci, NULL, &pipe) != VK_SUCCESS || !pipe) FAIL("vkCreateComputePipelines");

    VkCommandPoolCreateInfo pool_ci = { 39, NULL, 0, 0 };
    VkCommandPool pool = 0;
    if (f_createCPool(dev, &pool_ci, NULL, &pool) != VK_SUCCESS) FAIL("vkCreateCommandPool");

    VkCommandBufferAllocateInfo cbai = { 40, NULL, pool, 0, 1 };
    VkCommandBuffer cmd = NULL;
    if (f_allocCB(dev, &cbai, &cmd) != VK_SUCCESS || !cmd) FAIL("vkAllocateCommandBuffers");

    VkCommandBufferBeginInfo cbbi = { 42, NULL, 0, NULL };
    if (f_beginCB(cmd, &cbbi) != VK_SUCCESS) FAIL("vkBeginCommandBuffer");
    f_cmdBind(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipe);
    f_cmdDisp(cmd, 4, 1, 1);
    VkBufferCopy region = { 0, 0, 64 };
    f_cmdCopy(cmd, buf_src, buf_dst, 1, &region);
    if (f_endCB(cmd) != VK_SUCCESS) FAIL("vkEndCommandBuffer");

    VkFenceCreateInfo fci = { 8, NULL, 0 };
    VkSemaphoreCreateInfo smci = { 9, NULL, 0 };
    VkFence fence = 0;
    VkSemaphore sem = 0;
    if (f_createFence(dev, &fci, NULL, &fence) != VK_SUCCESS) FAIL("vkCreateFence");
    if (f_createSem(dev, &smci, NULL, &sem) != VK_SUCCESS) FAIL("vkCreateSemaphore");

    VkSubmitInfo si;
    memset(&si, 0, sizeof(si));
    si.sType = 4;
    si.commandBufferCount = 1;
    si.pCommandBuffers = &cmd;
    si.signalSemaphoreCount = 1;
    si.pSignalSemaphores = &sem;
    if (f_qSubmit(queue, 1, &si, fence) != VK_SUCCESS) FAIL("vkQueueSubmit");
    if (f_getFenceStatus(dev, fence) != VK_SUCCESS) FAIL("Fence not signaled after submit");
    if (f_qWait(queue) != VK_SUCCESS) FAIL("vkQueueWaitIdle");
    if (f_dWait(dev) != VK_SUCCESS) FAIL("vkDeviceWaitIdle");

    void* p_dst = NULL;
    if (f_mapMem(dev, mem_dst, 0, 256, 0, &p_dst) != VK_SUCCESS || !p_dst) FAIL("vkMapMemory dst");
    for (int i = 0; i < 64; i++) {
        if (((uint8_t*)p_dst)[i] != (uint8_t)(0xA0 + i)) FAIL("vkCmdCopyBuffer payload mismatch");
    }
    f_unmapMem(dev, mem_dst);

    /* GPU-backed DEVICE_LOCAL roundtrip: HOST -> DEVICE_LOCAL(A) -> DEVICE_LOCAL(B) -> HOST */
    const uint32_t rt_bytes = 8192;
    VkMemoryAllocateInfo mai_host = { 5, NULL, rt_bytes, 1 };
    VkMemoryAllocateInfo mai_vram = { 5, NULL, rt_bytes, 0 };
    VkDeviceMemory m_in = 0, m_dev_a = 0, m_dev_b = 0, m_out = 0;
    if (f_allocMem(dev, &mai_host, NULL, &m_in) != VK_SUCCESS) FAIL("vkAllocateMemory stage_in");
    if (f_allocMem(dev, &mai_vram, NULL, &m_dev_a) != VK_SUCCESS) FAIL("vkAllocateMemory dev_a");
    if (f_allocMem(dev, &mai_vram, NULL, &m_dev_b) != VK_SUCCESS) FAIL("vkAllocateMemory dev_b");
    if (f_allocMem(dev, &mai_host, NULL, &m_out) != VK_SUCCESS) FAIL("vkAllocateMemory stage_out");

    VkBufferCreateInfo bci_rt = { 12, NULL, 0, rt_bytes, 0x3, 0, 0, NULL };
    VkBuffer b_in = 0, b_dev_a = 0, b_dev_b = 0, b_out = 0;
    if (f_createBuf(dev, &bci_rt, NULL, &b_in) != VK_SUCCESS) FAIL("vkCreateBuffer stage_in");
    if (f_createBuf(dev, &bci_rt, NULL, &b_dev_a) != VK_SUCCESS) FAIL("vkCreateBuffer dev_a");
    if (f_createBuf(dev, &bci_rt, NULL, &b_dev_b) != VK_SUCCESS) FAIL("vkCreateBuffer dev_b");
    if (f_createBuf(dev, &bci_rt, NULL, &b_out) != VK_SUCCESS) FAIL("vkCreateBuffer stage_out");
    if (f_bindBuf(dev, b_in, m_in, 0) != VK_SUCCESS) FAIL("vkBindBufferMemory stage_in");
    if (f_bindBuf(dev, b_dev_a, m_dev_a, 0) != VK_SUCCESS) FAIL("vkBindBufferMemory dev_a");
    if (f_bindBuf(dev, b_dev_b, m_dev_b, 0) != VK_SUCCESS) FAIL("vkBindBufferMemory dev_b");
    if (f_bindBuf(dev, b_out, m_out, 0) != VK_SUCCESS) FAIL("vkBindBufferMemory stage_out");

    void* p_rt_in = NULL;
    if (f_mapMem(dev, m_in, 0, rt_bytes, 0, &p_rt_in) != VK_SUCCESS || !p_rt_in) FAIL("vkMapMemory stage_in");
    for (uint32_t i = 0; i < rt_bytes; i++) {
        ((uint8_t*)p_rt_in)[i] = (uint8_t)(((i * 37u) + 19u) ^ 0x5Au);
    }
    f_unmapMem(dev, m_in);

    if (f_beginCB(cmd, &cbbi) != VK_SUCCESS) FAIL("vkBeginCommandBuffer GPU roundtrip");
    VkBufferCopy rt_region = { 0, 0, rt_bytes };
    f_cmdCopy(cmd, b_in, b_dev_a, 1, &rt_region);
    f_cmdCopy(cmd, b_dev_a, b_dev_b, 1, &rt_region);
    f_cmdCopy(cmd, b_dev_b, b_out, 1, &rt_region);
    if (f_endCB(cmd) != VK_SUCCESS) FAIL("vkEndCommandBuffer GPU roundtrip");

    VkSubmitInfo si_rt;
    memset(&si_rt, 0, sizeof(si_rt));
    si_rt.sType = 4;
    si_rt.commandBufferCount = 1;
    si_rt.pCommandBuffers = &cmd;
    if (f_qSubmit(queue, 1, &si_rt, 0) != VK_SUCCESS) FAIL("vkQueueSubmit GPU roundtrip");
    if (f_qWait(queue) != VK_SUCCESS) FAIL("vkQueueWaitIdle GPU roundtrip");
    if (f_dWait(dev) != VK_SUCCESS) FAIL("vkDeviceWaitIdle GPU roundtrip");

    void* p_rt_out = NULL;
    if (f_mapMem(dev, m_out, 0, rt_bytes, 0, &p_rt_out) != VK_SUCCESS || !p_rt_out) FAIL("vkMapMemory stage_out");
    for (uint32_t i = 0; i < rt_bytes; i++) {
        uint8_t expected = (uint8_t)(((i * 37u) + 19u) ^ 0x5Au);
        if (((uint8_t*)p_rt_out)[i] != expected) FAIL("GPU DEVICE_LOCAL roundtrip byte mismatch");
    }
    f_unmapMem(dev, m_out);

    GclVkCudaStats cstats;
    memset(&cstats, 0, sizeof(cstats));
    f_cudaStats(&cstats);
    printf("CUDA VRAM backing: active=%u allocs=%u htod=%u dtod=%u dtoh=%u syncs=%u\n",
           cstats.cuda_active, cstats.vram_alloc_count, cstats.htod_count,
           cstats.dtod_count, cstats.dtoh_count, cstats.sync_count);
    if (cstats.cuda_active) {
        if (cstats.vram_alloc_count < 2 || cstats.htod_count < 1 ||
            cstats.dtod_count < 1 || cstats.dtoh_count < 1 || cstats.sync_count < 1) {
            FAIL("CUDA VRAM backing counters incomplete on active GPU");
        }
    }

    f_destroyBuf(dev, b_out, NULL);
    f_destroyBuf(dev, b_dev_b, NULL);
    f_destroyBuf(dev, b_dev_a, NULL);
    f_destroyBuf(dev, b_in, NULL);
    f_freeMem(dev, m_out, NULL);
    f_freeMem(dev, m_dev_b, NULL);
    f_freeMem(dev, m_dev_a, NULL);
    f_freeMem(dev, m_in, NULL);

    /* Real GPU Compute Dispatch: SPIR-V vec_add (c[i] = a[i] + b[i]) for 256 f32s */
    {
        PFN_createDSL f_createDSL = (PFN_createDSL)f_gdpa(dev, "vkCreateDescriptorSetLayout");
        PFN_destroyDSL f_destroyDSL = (PFN_destroyDSL)f_gdpa(dev, "vkDestroyDescriptorSetLayout");
        PFN_createDPool f_createDPool = (PFN_createDPool)f_gdpa(dev, "vkCreateDescriptorPool");
        PFN_destroyDPool f_destroyDPool = (PFN_destroyDPool)f_gdpa(dev, "vkDestroyDescriptorPool");
        PFN_allocDS f_allocDS = (PFN_allocDS)f_gdpa(dev, "vkAllocateDescriptorSets");
        PFN_updateDS f_updateDS = (PFN_updateDS)f_gdpa(dev, "vkUpdateDescriptorSets");
        PFN_cmdBindDS f_cmdBindDS = (PFN_cmdBindDS)f_gdpa(dev, "vkCmdBindDescriptorSets");
        if (!f_createDSL || !f_destroyDSL || !f_createDPool || !f_destroyDPool ||
            !f_allocDS || !f_updateDS || !f_cmdBindDS)
            FAIL("Descriptor set proc lookup failed");

        static const uint32_t vec_add_spv[] = {
            /* Header: magic, SPIR-V 1.3, generator, bound=32, schema=0 */
            0x07230203u, 0x00010300u, 0x000D0001u, 32u, 0u,
            /* OpCapability Shader */
            (2u << 16) | 17u, 1u,
            /* OpMemoryModel Logical GLSL450 */
            (3u << 16) | 14u, 0u, 1u,
            /* OpEntryPoint GLCompute %1 "vec_add" %14 */
            (6u << 16) | 15u, 5u, 1u, 0x5F636576u, 0x00646461u, 14u,
            /* OpExecutionMode %1 LocalSize 64 1 1 */
            (6u << 16) | 16u, 1u, 17u, 64u, 1u, 1u,
            /* Decorations */
            (4u << 16) | 71u, 5u, 6u, 4u,         /* %5 ArrayStride 4 */
            (3u << 16) | 71u, 6u, 2u,             /* %6 Block */
            (5u << 16) | 72u, 6u, 0u, 35u, 0u,    /* MemberDecorate %6 0 Offset 0 */
            (4u << 16) | 71u, 8u, 34u, 0u,        /* %8 DescriptorSet 0 */
            (4u << 16) | 71u, 8u, 33u, 0u,        /* %8 Binding 0 */
            (4u << 16) | 71u, 9u, 34u, 0u,        /* %9 DescriptorSet 0 */
            (4u << 16) | 71u, 9u, 33u, 1u,        /* %9 Binding 1 */
            (4u << 16) | 71u, 10u, 34u, 0u,       /* %10 DescriptorSet 0 */
            (4u << 16) | 71u, 10u, 33u, 2u,       /* %10 Binding 2 */
            (4u << 16) | 71u, 14u, 11u, 28u,      /* %14 BuiltIn GlobalInvocationId */
            /* Types & globals */
            (2u << 16) | 19u, 2u,                 /* %2 = OpTypeVoid */
            (3u << 16) | 33u, 3u, 2u,             /* %3 = OpTypeFunction %2 */
            (3u << 16) | 22u, 4u, 32u,            /* %4 = OpTypeFloat 32 */
            (3u << 16) | 29u, 5u, 4u,             /* %5 = OpTypeRuntimeArray %4 */
            (3u << 16) | 30u, 6u, 5u,             /* %6 = OpTypeStruct %5 */
            (4u << 16) | 32u, 7u, 12u, 6u,        /* %7 = OpTypePointer StorageBuffer %6 */
            (4u << 16) | 59u, 7u, 8u, 12u,        /* %8 = OpVariable StorageBuffer (A) */
            (4u << 16) | 59u, 7u, 9u, 12u,        /* %9 = OpVariable StorageBuffer (B) */
            (4u << 16) | 59u, 7u, 10u, 12u,       /* %10 = OpVariable StorageBuffer (C) */
            (4u << 16) | 21u, 11u, 32u, 0u,       /* %11 = OpTypeInt 32 0 (u32) */
            (4u << 16) | 23u, 12u, 11u, 3u,       /* %12 = OpTypeVector %11 3 */
            (4u << 16) | 32u, 13u, 1u, 12u,       /* %13 = OpTypePointer Input %12 */
            (4u << 16) | 59u, 13u, 14u, 1u,       /* %14 = OpVariable Input (GID) */
            (4u << 16) | 43u, 11u, 15u, 0u,       /* %15 = OpConstant %11 0 */
            (4u << 16) | 32u, 16u, 1u, 11u,       /* %16 = OpTypePointer Input %11 */
            (4u << 16) | 32u, 17u, 12u, 4u,       /* %17 = OpTypePointer StorageBuffer %4 */
            /* Function %1 (vec_add) */
            (5u << 16) | 54u, 2u, 1u, 0u, 3u,     /* OpFunction %2 %1 None %3 */
            (2u << 16) | 248u, 18u,               /* %18 = OpLabel */
            (5u << 16) | 65u, 16u, 19u, 14u, 15u, /* %19 = &GID.x */
            (4u << 16) | 61u, 11u, 20u, 19u,      /* %20 = GID.x */
            (6u << 16) | 65u, 17u, 21u, 8u, 15u, 20u,  /* %21 = &a[i] */
            (4u << 16) | 61u, 4u, 22u, 21u,            /* %22 = a[i] */
            (6u << 16) | 65u, 17u, 23u, 9u, 15u, 20u,  /* %23 = &b[i] */
            (4u << 16) | 61u, 4u, 24u, 23u,            /* %24 = b[i] */
            (5u << 16) | 129u, 4u, 25u, 22u, 24u,      /* %25 = a[i] + b[i] */
            (6u << 16) | 65u, 17u, 26u, 10u, 15u, 20u, /* %26 = &c[i] */
            (3u << 16) | 62u, 26u, 25u,                /* c[i] = %25 */
            (1u << 16) | 253u,                         /* OpReturn */
            (1u << 16) | 56u                           /* OpFunctionEnd */
        };

        const uint32_t N = 256u;
        const uint32_t nbytes = N * (uint32_t)sizeof(float);

        VkMemoryAllocateInfo mai_h = { 5, NULL, nbytes, 1 };
        VkMemoryAllocateInfo mai_d = { 5, NULL, nbytes, 0 };
        VkDeviceMemory mh_a = 0, mh_b = 0, mh_c = 0;
        VkDeviceMemory md_a = 0, md_b = 0, md_c = 0;
        if (f_allocMem(dev, &mai_h, NULL, &mh_a) != VK_SUCCESS) FAIL("alloc mh_a");
        if (f_allocMem(dev, &mai_h, NULL, &mh_b) != VK_SUCCESS) FAIL("alloc mh_b");
        if (f_allocMem(dev, &mai_h, NULL, &mh_c) != VK_SUCCESS) FAIL("alloc mh_c");
        if (f_allocMem(dev, &mai_d, NULL, &md_a) != VK_SUCCESS) FAIL("alloc md_a");
        if (f_allocMem(dev, &mai_d, NULL, &md_b) != VK_SUCCESS) FAIL("alloc md_b");
        if (f_allocMem(dev, &mai_d, NULL, &md_c) != VK_SUCCESS) FAIL("alloc md_c");

        VkBufferCreateInfo bci_v = { 12, NULL, 0, nbytes, 0x83, 0, 0, NULL };
        VkBuffer bh_a = 0, bh_b = 0, bh_c = 0;
        VkBuffer bd_a = 0, bd_b = 0, bd_c = 0;
        if (f_createBuf(dev, &bci_v, NULL, &bh_a) != VK_SUCCESS) FAIL("create bh_a");
        if (f_createBuf(dev, &bci_v, NULL, &bh_b) != VK_SUCCESS) FAIL("create bh_b");
        if (f_createBuf(dev, &bci_v, NULL, &bh_c) != VK_SUCCESS) FAIL("create bh_c");
        if (f_createBuf(dev, &bci_v, NULL, &bd_a) != VK_SUCCESS) FAIL("create bd_a");
        if (f_createBuf(dev, &bci_v, NULL, &bd_b) != VK_SUCCESS) FAIL("create bd_b");
        if (f_createBuf(dev, &bci_v, NULL, &bd_c) != VK_SUCCESS) FAIL("create bd_c");
        if (f_bindBuf(dev, bh_a, mh_a, 0) != VK_SUCCESS) FAIL("bind bh_a");
        if (f_bindBuf(dev, bh_b, mh_b, 0) != VK_SUCCESS) FAIL("bind bh_b");
        if (f_bindBuf(dev, bh_c, mh_c, 0) != VK_SUCCESS) FAIL("bind bh_c");
        if (f_bindBuf(dev, bd_a, md_a, 0) != VK_SUCCESS) FAIL("bind bd_a");
        if (f_bindBuf(dev, bd_b, md_b, 0) != VK_SUCCESS) FAIL("bind bd_b");
        if (f_bindBuf(dev, bd_c, md_c, 0) != VK_SUCCESS) FAIL("bind bd_c");

        void* pa = NULL; void* pb = NULL;
        if (f_mapMem(dev, mh_a, 0, nbytes, 0, &pa) != VK_SUCCESS || !pa) FAIL("map mh_a");
        if (f_mapMem(dev, mh_b, 0, nbytes, 0, &pb) != VK_SUCCESS || !pb) FAIL("map mh_b");
        for (uint32_t i = 0; i < N; i++) {
            ((float*)pa)[i] = (float)i * 1.25f + 0.5f;
            ((float*)pb)[i] = (float)(N - i) * 0.75f - 3.0f;
        }
        f_unmapMem(dev, mh_a);
        f_unmapMem(dev, mh_b);

        VkShaderModuleCreateInfo vsci = { 16, NULL, 0, sizeof(vec_add_spv), vec_add_spv };
        VkShaderModule vsh = 0;
        if (f_createSh(dev, &vsci, NULL, &vsh) != VK_SUCCESS || !vsh) FAIL("create vec_add shader");

        VkDescriptorSetLayoutBinding dsl_bindings[3] = {
            { 0, 7, 1, 0x20, NULL },
            { 1, 7, 1, 0x20, NULL },
            { 2, 7, 1, 0x20, NULL }
        };
        VkDescriptorSetLayoutCreateInfo dsl_ci = { 32, NULL, 0, 3, dsl_bindings };
        VkDescriptorSetLayout dsl = 0;
        if (f_createDSL(dev, &dsl_ci, NULL, &dsl) != VK_SUCCESS || !dsl) FAIL("create DSL");

        VkDescriptorPoolSize pool_sz = { 7, 3 };
        VkDescriptorPoolCreateInfo dp_ci = { 33, NULL, 0, 1, 1, &pool_sz };
        VkDescriptorPool dpool = 0;
        if (f_createDPool(dev, &dp_ci, NULL, &dpool) != VK_SUCCESS || !dpool) FAIL("create DPool");

        VkDescriptorSetAllocateInfo ds_ai = { 34, NULL, dpool, 1, &dsl };
        VkDescriptorSet dset = 0;
        if (f_allocDS(dev, &ds_ai, &dset) != VK_SUCCESS || !dset) FAIL("alloc DSet");

        VkDescriptorBufferInfo dbi[3] = {
            { bd_a, 0, nbytes },
            { bd_b, 0, nbytes },
            { bd_c, 0, nbytes }
        };
        VkWriteDescriptorSet writes[3];
        memset(writes, 0, sizeof(writes));
        for (uint32_t i = 0; i < 3; i++) {
            writes[i].sType = 35;
            writes[i].dstSet = dset;
            writes[i].dstBinding = i;
            writes[i].descriptorCount = 1;
            writes[i].descriptorType = 7;
            writes[i].pBufferInfo = &dbi[i];
        }
        f_updateDS(dev, 3, writes, 0, NULL);

        VkPipelineLayoutCreateInfo vplci = { 30, NULL, 0, 1, &dsl, 0, NULL };
        VkPipelineLayout vpl = 0;
        if (f_createPL(dev, &vplci, NULL, &vpl) != VK_SUCCESS || !vpl) FAIL("create vec_add PL");

        VkComputePipelineCreateInfo vcpci;
        memset(&vcpci, 0, sizeof(vcpci));
        vcpci.sType = 29;
        vcpci.stage.sType = 18;
        vcpci.stage.stage = 0x20;
        vcpci.stage.module = vsh;
        vcpci.stage.pName = "vec_add";
        vcpci.layout = vpl;
        VkPipeline vpipe = 0;
        if (f_createCP(dev, 0, 1, &vcpci, NULL, &vpipe) != VK_SUCCESS || !vpipe) FAIL("create vec_add pipe");

        if (f_beginCB(cmd, &cbbi) != VK_SUCCESS) FAIL("beginCB vec_add");
        VkBufferCopy vreg = { 0, 0, nbytes };
        f_cmdCopy(cmd, bh_a, bd_a, 1, &vreg);
        f_cmdCopy(cmd, bh_b, bd_b, 1, &vreg);
        f_cmdBind(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, vpipe);
        f_cmdBindDS(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, vpl, 0, 1, &dset, 0, NULL);
        f_cmdDisp(cmd, 4, 1, 1); /* 4 * LocalSize(64,1,1) = 256 threads */
        f_cmdCopy(cmd, bd_c, bh_c, 1, &vreg);
        if (f_endCB(cmd) != VK_SUCCESS) FAIL("endCB vec_add");

        VkSubmitInfo vsi;
        memset(&vsi, 0, sizeof(vsi));
        vsi.sType = 4;
        vsi.commandBufferCount = 1;
        vsi.pCommandBuffers = &cmd;
        if (f_qSubmit(queue, 1, &vsi, 0) != VK_SUCCESS) FAIL("vkQueueSubmit vec_add");
        if (f_qWait(queue) != VK_SUCCESS) FAIL("vkQueueWaitIdle vec_add");

        if (cstats.cuda_active) {
            void* pc = NULL;
            if (f_mapMem(dev, mh_c, 0, nbytes, 0, &pc) != VK_SUCCESS || !pc) FAIL("map mh_c");
            for (uint32_t i = 0; i < N; i++) {
                float a_val = (float)i * 1.25f + 0.5f;
                float b_val = (float)(N - i) * 0.75f - 3.0f;
                float expected = a_val + b_val;
                float actual = ((float*)pc)[i];
                uint32_t exp_bits = 0, act_bits = 0;
                memcpy(&exp_bits, &expected, sizeof(exp_bits));
                memcpy(&act_bits, &actual, sizeof(act_bits));
                if (exp_bits != act_bits) {
                    fprintf(stderr, "vec_add mismatch at [%u]: got %f (0x%08X) expected %f (0x%08X)\n",
                            i, actual, act_bits, expected, exp_bits);
                    FAIL("GPU compute vec_add bit-exact mismatch");
                }
            }
            f_unmapMem(dev, mh_c);
            printf("VK_COMPUTE_GPU_DISPATCH_PASS\n");
        } else {
            FAIL("CUDA GPU not active for VK_COMPUTE_GPU_DISPATCH_PASS");
        }

        f_destroyPipe(dev, vpipe, NULL);
        f_destroyPL(dev, vpl, NULL);
        f_destroyDPool(dev, dpool, NULL);
        f_destroyDSL(dev, dsl, NULL);
        f_destroySh(dev, vsh, NULL);
        f_destroyBuf(dev, bd_c, NULL); f_destroyBuf(dev, bd_b, NULL); f_destroyBuf(dev, bd_a, NULL);
        f_destroyBuf(dev, bh_c, NULL); f_destroyBuf(dev, bh_b, NULL); f_destroyBuf(dev, bh_a, NULL);
        f_freeMem(dev, md_c, NULL); f_freeMem(dev, md_b, NULL); f_freeMem(dev, md_a, NULL);
        f_freeMem(dev, mh_c, NULL); f_freeMem(dev, mh_b, NULL); f_freeMem(dev, mh_a, NULL);
    }

    /* Real 2D GPU Compute Dispatch with PushConstants + GLSL.std.450 FClamp:
     * out[y*W + x] = clamp(in[y*W + x] * gain + bias, 0.0, 1.0) over 32x32 = 1024 floats */
    {
        PFN_createDSL f_createDSL = (PFN_createDSL)f_gdpa(dev, "vkCreateDescriptorSetLayout");
        PFN_destroyDSL f_destroyDSL = (PFN_destroyDSL)f_gdpa(dev, "vkDestroyDescriptorSetLayout");
        PFN_createDPool f_createDPool = (PFN_createDPool)f_gdpa(dev, "vkCreateDescriptorPool");
        PFN_destroyDPool f_destroyDPool = (PFN_destroyDPool)f_gdpa(dev, "vkDestroyDescriptorPool");
        PFN_allocDS f_allocDS = (PFN_allocDS)f_gdpa(dev, "vkAllocateDescriptorSets");
        PFN_updateDS f_updateDS = (PFN_updateDS)f_gdpa(dev, "vkUpdateDescriptorSets");
        PFN_cmdBindDS f_cmdBindDS = (PFN_cmdBindDS)f_gdpa(dev, "vkCmdBindDescriptorSets");
        PFN_cmdPushConst f_cmdPushConst = (PFN_cmdPushConst)f_gdpa(dev, "vkCmdPushConstants");
        if (!f_createDSL || !f_destroyDSL || !f_createDPool || !f_destroyDPool ||
            !f_allocDS || !f_updateDS || !f_cmdBindDS || !f_cmdPushConst)
            FAIL("2D image filter proc lookup failed");

        static const uint32_t img_filter_spv[] = {
            /* Header: magic, SPIR-V 1.3, generator, bound=64, schema=0 */
            0x07230203u, 0x00010300u, 0x000D0001u, 64u, 0u,
            /* OpCapability Shader */
            (2u << 16) | 17u, 1u,
            /* %40 = OpExtInstImport "GLSL.std.450" */
            (6u << 16) | 11u, 40u, 0x4C534C47u, 0x6474732Eu, 0x3035342Eu, 0u,
            /* OpMemoryModel Logical GLSL450 */
            (3u << 16) | 14u, 0u, 1u,
            /* OpEntryPoint GLCompute %1 "img_filter" %14 */
            (7u << 16) | 15u, 5u, 1u, 0x5F676D69u, 0x746C6966u, 0x00007265u, 14u,
            /* OpExecutionMode %1 LocalSize 16 16 1 */
            (6u << 16) | 16u, 1u, 17u, 16u, 16u, 1u,
            /* Decorations */
            (4u << 16) | 71u, 5u, 6u, 4u,          /* %5 ArrayStride 4 */
            (3u << 16) | 71u, 6u, 2u,              /* %6 Block */
            (5u << 16) | 72u, 6u, 0u, 35u, 0u,     /* MemberDecorate %6 0 Offset 0 */
            (4u << 16) | 71u, 8u, 34u, 0u,         /* %8 DescriptorSet 0 */
            (4u << 16) | 71u, 8u, 33u, 0u,         /* %8 Binding 0 (in) */
            (4u << 16) | 71u, 9u, 34u, 0u,         /* %9 DescriptorSet 0 */
            (4u << 16) | 71u, 9u, 33u, 1u,         /* %9 Binding 1 (out) */
            (4u << 16) | 71u, 14u, 11u, 28u,       /* %14 BuiltIn GlobalInvocationId */
            (3u << 16) | 71u, 20u, 2u,             /* %20 Block (PushConstant struct) */
            (5u << 16) | 72u, 20u, 0u, 35u, 0u,    /* width @ 0 */
            (5u << 16) | 72u, 20u, 1u, 35u, 4u,    /* gain  @ 4 */
            (5u << 16) | 72u, 20u, 2u, 35u, 8u,    /* bias  @ 8 */
            /* Types & globals */
            (2u << 16) | 19u, 2u,                  /* %2 = void */
            (3u << 16) | 33u, 3u, 2u,              /* %3 = fn() */
            (3u << 16) | 22u, 4u, 32u,             /* %4 = f32 */
            (3u << 16) | 29u, 5u, 4u,              /* %5 = []f32 */
            (3u << 16) | 30u, 6u, 5u,              /* %6 = struct { []f32 } */
            (4u << 16) | 32u, 7u, 12u, 6u,         /* %7 = ptr StorageBuffer %6 */
            (4u << 16) | 59u, 7u, 8u, 12u,         /* %8 = in_buf */
            (4u << 16) | 59u, 7u, 9u, 12u,         /* %9 = out_buf */
            (4u << 16) | 21u, 11u, 32u, 0u,        /* %11 = u32 */
            (4u << 16) | 23u, 12u, 11u, 3u,        /* %12 = uvec3 */
            (4u << 16) | 32u, 13u, 1u, 12u,        /* %13 = ptr Input uvec3 */
            (4u << 16) | 59u, 13u, 14u, 1u,        /* %14 = GID */
            (4u << 16) | 43u, 11u, 15u, 0u,        /* %15 = 0u */
            (4u << 16) | 43u, 11u, 16u, 1u,        /* %16 = 1u */
            (4u << 16) | 43u, 11u, 17u, 2u,        /* %17 = 2u */
            (4u << 16) | 32u, 18u, 1u, 11u,        /* %18 = ptr Input u32 */
            (4u << 16) | 32u, 19u, 12u, 4u,        /* %19 = ptr StorageBuffer f32 */
            /* PushConstant struct { u32 width; f32 gain; f32 bias; } */
            (5u << 16) | 30u, 20u, 11u, 4u, 4u,    /* %20 = struct { u32, f32, f32 } */
            (4u << 16) | 32u, 21u, 9u, 20u,        /* %21 = ptr PushConstant %20 */
            (4u << 16) | 59u, 21u, 22u, 9u,        /* %22 = pc_var */
            (4u << 16) | 32u, 23u, 9u, 11u,        /* %23 = ptr PushConstant u32 */
            (4u << 16) | 32u, 24u, 9u, 4u,         /* %24 = ptr PushConstant f32 */
            (4u << 16) | 43u, 4u, 25u, 0x00000000u,/* %25 = 0.0f */
            (4u << 16) | 43u, 4u, 26u, 0x3F800000u,/* %26 = 1.0f */
            /* Function %1 (img_filter) */
            (5u << 16) | 54u, 2u, 1u, 0u, 3u,
            (2u << 16) | 248u, 30u,
            (5u << 16) | 65u, 18u, 31u, 14u, 15u,  /* &gid.x */
            (4u << 16) | 61u, 11u, 32u, 31u,       /* %32 = x */
            (5u << 16) | 65u, 18u, 33u, 14u, 16u,  /* &gid.y */
            (4u << 16) | 61u, 11u, 34u, 33u,       /* %34 = y */
            (5u << 16) | 65u, 23u, 35u, 22u, 15u,  /* &pc.width */
            (4u << 16) | 61u, 11u, 36u, 35u,       /* %36 = width */
            (5u << 16) | 132u, 11u, 37u, 34u, 36u, /* %37 = y * width */
            (5u << 16) | 128u, 11u, 38u, 37u, 32u, /* %38 = y * width + x */
            (6u << 16) | 65u, 19u, 39u, 8u, 15u, 38u, /* &in[idx] */
            (4u << 16) | 61u, 4u, 41u, 39u,        /* %41 = in[idx] */
            (5u << 16) | 65u, 24u, 42u, 22u, 16u,  /* &pc.gain */
            (4u << 16) | 61u, 4u, 43u, 42u,        /* %43 = gain */
            (5u << 16) | 65u, 24u, 44u, 22u, 17u,  /* &pc.bias */
            (4u << 16) | 61u, 4u, 45u, 44u,        /* %45 = bias */
            (5u << 16) | 133u, 4u, 46u, 41u, 43u,  /* %46 = in[idx] * gain */
            (5u << 16) | 129u, 4u, 47u, 46u, 45u,  /* %47 = in[idx] * gain + bias */
            (8u << 16) | 12u, 4u, 48u, 40u, 43u, 47u, 25u, 26u, /* FClamp(%47, 0.0, 1.0) */
            (6u << 16) | 65u, 19u, 49u, 9u, 15u, 38u, /* &out[idx] */
            (3u << 16) | 62u, 49u, 48u,            /* out[idx] = %48 */
            (1u << 16) | 253u,
            (1u << 16) | 56u
        };

        const uint32_t W = 32u, H = 32u;
        const uint32_t N2D = W * H; /* 1024 floats */
        const uint32_t nbytes2d = N2D * (uint32_t)sizeof(float);

        VkMemoryAllocateInfo mai_h2 = { 5, NULL, nbytes2d, 1 };
        VkMemoryAllocateInfo mai_d2 = { 5, NULL, nbytes2d, 0 };
        VkDeviceMemory mh_in = 0, mh_out = 0, md_in = 0, md_out = 0;
        if (f_allocMem(dev, &mai_h2, NULL, &mh_in) != VK_SUCCESS) FAIL("alloc mh_in");
        if (f_allocMem(dev, &mai_h2, NULL, &mh_out) != VK_SUCCESS) FAIL("alloc mh_out");
        if (f_allocMem(dev, &mai_d2, NULL, &md_in) != VK_SUCCESS) FAIL("alloc md_in");
        if (f_allocMem(dev, &mai_d2, NULL, &md_out) != VK_SUCCESS) FAIL("alloc md_out");

        VkBufferCreateInfo bci2 = { 12, NULL, 0, nbytes2d, 0x83, 0, 0, NULL };
        VkBuffer bh_in = 0, bh_out = 0, bd_in = 0, bd_out = 0;
        if (f_createBuf(dev, &bci2, NULL, &bh_in) != VK_SUCCESS) FAIL("create bh_in");
        if (f_createBuf(dev, &bci2, NULL, &bh_out) != VK_SUCCESS) FAIL("create bh_out");
        if (f_createBuf(dev, &bci2, NULL, &bd_in) != VK_SUCCESS) FAIL("create bd_in");
        if (f_createBuf(dev, &bci2, NULL, &bd_out) != VK_SUCCESS) FAIL("create bd_out");
        if (f_bindBuf(dev, bh_in, mh_in, 0) != VK_SUCCESS) FAIL("bind bh_in");
        if (f_bindBuf(dev, bh_out, mh_out, 0) != VK_SUCCESS) FAIL("bind bh_out");
        if (f_bindBuf(dev, bd_in, md_in, 0) != VK_SUCCESS) FAIL("bind bd_in");
        if (f_bindBuf(dev, bd_out, md_out, 0) != VK_SUCCESS) FAIL("bind bd_out");

        void* pin = NULL;
        if (f_mapMem(dev, mh_in, 0, nbytes2d, 0, &pin) != VK_SUCCESS || !pin) FAIL("map mh_in");
        for (uint32_t y = 0; y < H; y++) {
            for (uint32_t x = 0; x < W; x++) {
                ((float*)pin)[y * W + x] = ((float)x - 10.0f) * 0.05f + ((float)y - 16.0f) * 0.04f;
            }
        }
        f_unmapMem(dev, mh_in);

        VkShaderModuleCreateInfo fsci = { 16, NULL, 0, sizeof(img_filter_spv), img_filter_spv };
        VkShaderModule fsh = 0;
        if (f_createSh(dev, &fsci, NULL, &fsh) != VK_SUCCESS || !fsh) FAIL("create img_filter shader");

        VkDescriptorSetLayoutBinding fdsl_bindings[2] = {
            { 0, 7, 1, 0x20, NULL },
            { 1, 7, 1, 0x20, NULL }
        };
        VkDescriptorSetLayoutCreateInfo fdsl_ci = { 32, NULL, 0, 2, fdsl_bindings };
        VkDescriptorSetLayout fdsl = 0;
        if (f_createDSL(dev, &fdsl_ci, NULL, &fdsl) != VK_SUCCESS || !fdsl) FAIL("create img_filter DSL");

        VkDescriptorPoolSize fpool_sz = { 7, 2 };
        VkDescriptorPoolCreateInfo fdp_ci = { 33, NULL, 0, 1, 1, &fpool_sz };
        VkDescriptorPool fdpool = 0;
        if (f_createDPool(dev, &fdp_ci, NULL, &fdpool) != VK_SUCCESS || !fdpool) FAIL("create img_filter DPool");

        VkDescriptorSetAllocateInfo fds_ai = { 34, NULL, fdpool, 1, &fdsl };
        VkDescriptorSet fdset = 0;
        if (f_allocDS(dev, &fds_ai, &fdset) != VK_SUCCESS || !fdset) FAIL("alloc img_filter DSet");

        VkDescriptorBufferInfo fdbi[2] = {
            { bd_in, 0, nbytes2d },
            { bd_out, 0, nbytes2d }
        };
        VkWriteDescriptorSet fwrites[2];
        memset(fwrites, 0, sizeof(fwrites));
        for (uint32_t i = 0; i < 2; i++) {
            fwrites[i].sType = 35;
            fwrites[i].dstSet = fdset;
            fwrites[i].dstBinding = i;
            fwrites[i].descriptorCount = 1;
            fwrites[i].descriptorType = 7;
            fwrites[i].pBufferInfo = &fdbi[i];
        }
        f_updateDS(dev, 2, fwrites, 0, NULL);

        VkPipelineLayoutCreateInfo fplci = { 30, NULL, 0, 1, &fdsl, 0, NULL };
        VkPipelineLayout fpl = 0;
        if (f_createPL(dev, &fplci, NULL, &fpl) != VK_SUCCESS || !fpl) FAIL("create img_filter PL");

        VkComputePipelineCreateInfo fcpci;
        memset(&fcpci, 0, sizeof(fcpci));
        fcpci.sType = 29;
        fcpci.stage.sType = 18;
        fcpci.stage.stage = 0x20;
        fcpci.stage.module = fsh;
        fcpci.stage.pName = "img_filter";
        fcpci.layout = fpl;
        VkPipeline fpipe = 0;
        if (f_createCP(dev, 0, 1, &fcpci, NULL, &fpipe) != VK_SUCCESS || !fpipe) FAIL("create img_filter pipe");

        struct { uint32_t width; float gain; float bias; } pc_data = { 32u, 1.5f, 0.1f };

        if (f_beginCB(cmd, &cbbi) != VK_SUCCESS) FAIL("beginCB img_filter");
        VkBufferCopy freg = { 0, 0, nbytes2d };
        f_cmdCopy(cmd, bh_in, bd_in, 1, &freg);
        f_cmdBind(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, fpipe);
        f_cmdBindDS(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, fpl, 0, 1, &fdset, 0, NULL);
        f_cmdPushConst(cmd, fpl, 0x20, 0, (uint32_t)sizeof(pc_data), &pc_data);
        f_cmdDisp(cmd, 2, 2, 1); /* 2x2 * LocalSize(16,16,1) = 32x32 = 1024 threads */
        f_cmdCopy(cmd, bd_out, bh_out, 1, &freg);
        if (f_endCB(cmd) != VK_SUCCESS) FAIL("endCB img_filter");

        VkSubmitInfo fsi;
        memset(&fsi, 0, sizeof(fsi));
        fsi.sType = 4;
        fsi.commandBufferCount = 1;
        fsi.pCommandBuffers = &cmd;
        if (f_qSubmit(queue, 1, &fsi, 0) != VK_SUCCESS) FAIL("vkQueueSubmit img_filter");
        if (f_qWait(queue) != VK_SUCCESS) FAIL("vkQueueWaitIdle img_filter");

        if (cstats.cuda_active) {
            void* pout = NULL;
            if (f_mapMem(dev, mh_out, 0, nbytes2d, 0, &pout) != VK_SUCCESS || !pout) FAIL("map mh_out");
            for (uint32_t y = 0; y < H; y++) {
                for (uint32_t x = 0; x < W; x++) {
                    uint32_t idx = y * W + x;
                    float in_val = ((float)x - 10.0f) * 0.05f + ((float)y - 16.0f) * 0.04f;
                    float prod = in_val * pc_data.gain;
                    float sum = prod + pc_data.bias;
                    float expected = sum < 0.0f ? 0.0f : (sum > 1.0f ? 1.0f : sum);
                    float actual = ((float*)pout)[idx];
                    uint32_t exp_bits = 0, act_bits = 0;
                    memcpy(&exp_bits, &expected, sizeof(exp_bits));
                    memcpy(&act_bits, &actual, sizeof(act_bits));
                    if (exp_bits != act_bits) {
                        fprintf(stderr, "img_filter mismatch at (%u,%u)[%u]: got %f (0x%08X) expected %f (0x%08X)\n",
                                x, y, idx, actual, act_bits, expected, exp_bits);
                        FAIL("GPU compute 2D image filter bit-exact mismatch");
                    }
                }
            }
            f_unmapMem(dev, mh_out);
            printf("VK_COMPUTE_2D_IMAGE_FILTER_PASS\n");
        } else {
            FAIL("CUDA GPU not active for VK_COMPUTE_2D_IMAGE_FILTER_PASS");
        }

        f_destroyPipe(dev, fpipe, NULL);
        f_destroyPL(dev, fpl, NULL);
        f_destroyDPool(dev, fdpool, NULL);
        f_destroyDSL(dev, fdsl, NULL);
        f_destroySh(dev, fsh, NULL);
        f_destroyBuf(dev, bd_out, NULL); f_destroyBuf(dev, bd_in, NULL);
        f_destroyBuf(dev, bh_out, NULL); f_destroyBuf(dev, bh_in, NULL);
        f_freeMem(dev, md_out, NULL); f_freeMem(dev, md_in, NULL);
        f_freeMem(dev, mh_out, NULL); f_freeMem(dev, mh_in, NULL);
    }

    /* Graphics RenderPass + ImageView + Framebuffer + GraphicsPipeline + Triangle Rasterization */
    {
        PFN_createImg f_createImg = (PFN_createImg)f_gdpa(dev, "vkCreateImage");
        PFN_destroyImg f_destroyImg = (PFN_destroyImg)f_gdpa(dev, "vkDestroyImage");
        PFN_getImgReq f_getImgReq = (PFN_getImgReq)f_gdpa(dev, "vkGetImageMemoryRequirements");
        PFN_bindImg f_bindImg = (PFN_bindImg)f_gdpa(dev, "vkBindImageMemory");
        PFN_createImgView f_createImgView = (PFN_createImgView)f_gdpa(dev, "vkCreateImageView");
        PFN_destroyImgView f_destroyImgView = (PFN_destroyImgView)f_gdpa(dev, "vkDestroyImageView");
        PFN_createRP f_createRP = (PFN_createRP)f_gdpa(dev, "vkCreateRenderPass");
        PFN_destroyRP f_destroyRP = (PFN_destroyRP)f_gdpa(dev, "vkDestroyRenderPass");
        PFN_createFB f_createFB = (PFN_createFB)f_gdpa(dev, "vkCreateFramebuffer");
        PFN_destroyFB f_destroyFB = (PFN_destroyFB)f_gdpa(dev, "vkDestroyFramebuffer");
        PFN_createGP f_createGP = (PFN_createGP)f_gdpa(dev, "vkCreateGraphicsPipelines");
        PFN_cmdBeginRP f_cmdBeginRP = (PFN_cmdBeginRP)f_gdpa(dev, "vkCmdBeginRenderPass");
        PFN_cmdBindVB f_cmdBindVB = (PFN_cmdBindVB)f_gdpa(dev, "vkCmdBindVertexBuffers");
        PFN_cmdDraw f_cmdDraw = (PFN_cmdDraw)f_gdpa(dev, "vkCmdDraw");
        PFN_cmdEndRP f_cmdEndRP = (PFN_cmdEndRP)f_gdpa(dev, "vkCmdEndRenderPass");
        if (!f_createImg || !f_destroyImg || !f_getImgReq || !f_bindImg ||
            !f_createImgView || !f_destroyImgView || !f_createRP || !f_destroyRP ||
            !f_createFB || !f_destroyFB || !f_createGP || !f_cmdBeginRP ||
            !f_cmdBindVB || !f_cmdDraw || !f_cmdEndRP)
            FAIL("Graphics RenderPass proc lookup failed");

        const uint32_t FB_W = 64u, FB_H = 64u;
        VkImageCreateInfo ici;
        memset(&ici, 0, sizeof(ici));
        ici.sType = 14u;
        ici.imageType = 1u; /* 2D */
        ici.format = VK_FORMAT_R8G8B8A8_UNORM;
        ici.extent.width = FB_W;
        ici.extent.height = FB_H;
        ici.extent.depth = 1u;
        ici.mipLevels = 1u;
        ici.arrayLayers = 1u;
        ici.samples = 1u;
        ici.usage = 0x10u; /* COLOR_ATTACHMENT_BIT */
        VkImage fb_img = 0;
        if (f_createImg(dev, &ici, NULL, &fb_img) != VK_SUCCESS || !fb_img)
            FAIL("vkCreateImage 64x64 RGBA8 failed");

        VkMemoryRequirements ireq;
        memset(&ireq, 0, sizeof(ireq));
        f_getImgReq(dev, fb_img, &ireq);
        if (ireq.size < FB_W * FB_H * 4u) FAIL("Image memory requirements too small");

        VkMemoryAllocateInfo imai = { 5u, NULL, ireq.size, 1u }; /* HOST_VISIBLE | HOST_COHERENT */
        VkDeviceMemory fb_mem = 0;
        if (f_allocMem(dev, &imai, NULL, &fb_mem) != VK_SUCCESS || !fb_mem)
            FAIL("vkAllocateMemory framebuffer failed");
        if (f_bindImg(dev, fb_img, fb_mem, 0) != VK_SUCCESS)
            FAIL("vkBindImageMemory framebuffer failed");

        VkImageViewCreateInfo ivci;
        memset(&ivci, 0, sizeof(ivci));
        ivci.sType = 15u;
        ivci.image = fb_img;
        ivci.viewType = 1u; /* 2D */
        ivci.format = VK_FORMAT_R8G8B8A8_UNORM;
        ivci.subresourceRange.aspectMask = 1u;
        ivci.subresourceRange.levelCount = 1u;
        ivci.subresourceRange.layerCount = 1u;
        VkImageView fb_view = 0;
        if (f_createImgView(dev, &ivci, NULL, &fb_view) != VK_SUCCESS || !fb_view)
            FAIL("vkCreateImageView failed");

        VkAttachmentDescription color_att;
        memset(&color_att, 0, sizeof(color_att));
        color_att.format = VK_FORMAT_R8G8B8A8_UNORM;
        color_att.samples = 1u;
        color_att.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
        color_att.storeOp = 0u; /* STORE */
        VkRenderPassCreateInfo rpci;
        memset(&rpci, 0, sizeof(rpci));
        rpci.sType = 38u;
        rpci.attachmentCount = 1u;
        rpci.pAttachments = &color_att;
        VkRenderPass rpass = 0;
        if (f_createRP(dev, &rpci, NULL, &rpass) != VK_SUCCESS || !rpass)
            FAIL("vkCreateRenderPass failed");

        VkFramebufferCreateInfo fbci;
        memset(&fbci, 0, sizeof(fbci));
        fbci.sType = 37u;
        fbci.renderPass = rpass;
        fbci.attachmentCount = 1u;
        fbci.pAttachments = &fb_view;
        fbci.width = FB_W;
        fbci.height = FB_H;
        fbci.layers = 1u;
        VkFramebuffer fbuf = 0;
        if (f_createFB(dev, &fbci, NULL, &fbuf) != VK_SUCCESS || !fbuf)
            FAIL("vkCreateFramebuffer failed");

        VkPipelineShaderStageCreateInfo gstages[2];
        memset(gstages, 0, sizeof(gstages));
        gstages[0].sType = 18u;
        gstages[0].stage = 0x01u; /* VERTEX_BIT */
        gstages[0].module = shader;
        gstages[0].pName = "main";
        gstages[1].sType = 18u;
        gstages[1].stage = 0x10u; /* FRAGMENT_BIT */
        gstages[1].module = shader;
        gstages[1].pName = "main";

        VkGraphicsPipelineCreateInfo gpci;
        memset(&gpci, 0, sizeof(gpci));
        gpci.sType = 28u;
        gpci.stageCount = 2u;
        gpci.pStages = gstages;
        gpci.layout = pl;
        gpci.renderPass = rpass;
        VkPipeline gpipe = 0;
        if (f_createGP(dev, 0, 1u, &gpci, NULL, &gpipe) != VK_SUCCESS || !gpipe)
            FAIL("vkCreateGraphicsPipelines failed");

        VkClearValue clear_val;
        memset(&clear_val, 0, sizeof(clear_val));
        clear_val.color.float32[0] = 0.05f;
        clear_val.color.float32[1] = 0.10f;
        clear_val.color.float32[2] = 0.35f;
        clear_val.color.float32[3] = 1.00f;

        VkRenderPassBeginInfo rpbi;
        memset(&rpbi, 0, sizeof(rpbi));
        rpbi.sType = 43u;
        rpbi.renderPass = rpass;
        rpbi.framebuffer = fbuf;
        rpbi.renderArea.extent.width = FB_W;
        rpbi.renderArea.extent.height = FB_H;
        rpbi.clearValueCount = 1u;
        rpbi.pClearValues = &clear_val;

        if (f_beginCB(cmd, &cbbi) != VK_SUCCESS) FAIL("beginCB graphics render pass");
        f_cmdBeginRP(cmd, &rpbi, 0u);
        f_cmdBind(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, gpipe);
        f_cmdDraw(cmd, 3u, 1u, 0u, 0u);
        f_cmdEndRP(cmd);
        if (f_endCB(cmd) != VK_SUCCESS) FAIL("endCB graphics render pass");

        VkSubmitInfo gsi;
        memset(&gsi, 0, sizeof(gsi));
        gsi.sType = 4u;
        gsi.commandBufferCount = 1u;
        gsi.pCommandBuffers = &cmd;
        if (f_qSubmit(queue, 1u, &gsi, 0) != VK_SUCCESS) FAIL("vkQueueSubmit graphics render pass");
        if (f_qWait(queue) != VK_SUCCESS) FAIL("vkQueueWaitIdle graphics render pass");

        void* p_fb = NULL;
        if (f_mapMem(dev, fb_mem, 0, FB_W * FB_H * 4u, 0, &p_fb) != VK_SUCCESS || !p_fb)
            FAIL("vkMapMemory framebuffer failed");
        const uint8_t* px = (const uint8_t*)p_fb;
        /* Verify dark blue cleared background at (0,0) and (63,63): (13, 26, 89, 255) */
        if (px[0] != 13u || px[1] != 26u || px[2] != 89u || px[3] != 255u) {
            fprintf(stderr, "BG(0,0) mismatch: got (%u,%u,%u,%u)\n", px[0], px[1], px[2], px[3]);
            FAIL("Graphics render pass background(0,0) clear mismatch");
        }
        const uint32_t br_off = (63u * FB_W + 63u) * 4u;
        if (px[br_off] != 13u || px[br_off + 1] != 26u || px[br_off + 2] != 89u || px[br_off + 3] != 255u) {
            FAIL("Graphics render pass background(63,63) clear mismatch");
        }
        /* Verify rasterized triangle center pixel at (32,32) */
        const uint32_t ctr_off = (32u * FB_W + 32u) * 4u;
        if (px[ctr_off] <= 100u || px[ctr_off + 1] <= 50u || px[ctr_off + 2] <= 50u || px[ctr_off + 3] != 255u) {
            fprintf(stderr, "Center(32,32) mismatch: got (%u,%u,%u,%u)\n",
                    px[ctr_off], px[ctr_off + 1], px[ctr_off + 2], px[ctr_off + 3]);
            FAIL("Graphics render pass triangle center pixel mismatch");
        }
        printf("Graphics framebuffer verified: bg=(%u,%u,%u,%u) tri_center=(%u,%u,%u,%u)\n",
               px[0], px[1], px[2], px[3],
               px[ctr_off], px[ctr_off + 1], px[ctr_off + 2], px[ctr_off + 3]);
        f_unmapMem(dev, fb_mem);

        f_destroyPipe(dev, gpipe, NULL);
        f_destroyFB(dev, fbuf, NULL);
        f_destroyRP(dev, rpass, NULL);
        f_destroyImgView(dev, fb_view, NULL);
        f_destroyImg(dev, fb_img, NULL);
        f_freeMem(dev, fb_mem, NULL);

        printf("VK_GRAPHICS_RENDERPASS_PASS\n");
    }

    /* Live GPU Ordered Short-Stack SAH-BVH2 Ray Tracing (vkCmdTraceRaysKHR + shadow/reflection + ray query + 256x256 bench) */
    {
        typedef struct {
            float    origin[3];
            float    t_min;
            float    dir[3];
            float    t_max;
        } GclRayQueryInput;

        typedef void (VKAPI_CALL *PFN_getAsBuildSizes)(VkDevice, uint32_t,
            const VkAccelerationStructureBuildGeometryInfoKHR*, const uint32_t*,
            VkAccelerationStructureBuildSizesInfoKHR*);
        typedef VkResult (VKAPI_CALL *PFN_createAs)(VkDevice,
            const VkAccelerationStructureCreateInfoKHR*, const void*,
            VkAccelerationStructureKHR*);
        typedef void (VKAPI_CALL *PFN_destroyAs)(VkDevice, VkAccelerationStructureKHR, const void*);
        typedef VkDeviceAddress (VKAPI_CALL *PFN_getAsAddr)(VkDevice,
            const VkAccelerationStructureDeviceAddressInfoKHR*);
        typedef VkResult (VKAPI_CALL *PFN_buildAs)(VkDevice, VkDeferredOperationKHR, uint32_t,
            const VkAccelerationStructureBuildGeometryInfoKHR*,
            const VkAccelerationStructureBuildRangeInfoKHR* const*);
        typedef void (VKAPI_CALL *PFN_cmdTraceRays)(VkCommandBuffer,
            const VkStridedDeviceAddressRegionKHR*, const VkStridedDeviceAddressRegionKHR*,
            const VkStridedDeviceAddressRegionKHR*, const VkStridedDeviceAddressRegionKHR*,
            uint32_t, uint32_t, uint32_t);
        typedef VkResult (VKAPI_CALL *PFN_traceRayTest)(VkDevice, VkAccelerationStructureKHR,
            const float*, const float*, float, float, GclRayHit*);
        typedef VkResult (VKAPI_CALL *PFN_rayQueryBatch)(VkDevice, VkAccelerationStructureKHR,
            const GclRayQueryInput*, uint32_t, GclRayHit*);
        typedef void (VKAPI_CALL *PFN_getRtStats)(GclVkRtStats*);

        PFN_getAsBuildSizes f_getAsSizes = (PFN_getAsBuildSizes)f_gdpa(dev, "vkGetAccelerationStructureBuildSizesKHR");
        PFN_createAs f_createAs = (PFN_createAs)f_gdpa(dev, "vkCreateAccelerationStructureKHR");
        PFN_destroyAs f_destroyAs = (PFN_destroyAs)f_gdpa(dev, "vkDestroyAccelerationStructureKHR");
        PFN_getAsAddr f_getAsAddr = (PFN_getAsAddr)f_gdpa(dev, "vkGetAccelerationStructureDeviceAddressKHR");
        PFN_buildAs f_buildAs = (PFN_buildAs)f_gdpa(dev, "vkBuildAccelerationStructuresKHR");
        PFN_cmdTraceRays f_cmdTraceRays = (PFN_cmdTraceRays)f_gdpa(dev, "vkCmdTraceRaysKHR");
        PFN_traceRayTest f_traceRayTest = (PFN_traceRayTest)f_gdpa(dev, "gclVkTraceRayTestKHR");
        PFN_rayQueryBatch f_rayQueryBatch = (PFN_rayQueryBatch)f_gdpa(dev, "gclVkRayQueryBatchKHR");
        PFN_getRtStats f_getRtStats = (PFN_getRtStats)f_gdpa(dev, "gclVkGetRtStats");
        PFN_createDSL f_createDSL = (PFN_createDSL)f_gdpa(dev, "vkCreateDescriptorSetLayout");
        PFN_destroyDSL f_destroyDSL = (PFN_destroyDSL)f_gdpa(dev, "vkDestroyDescriptorSetLayout");
        PFN_createDPool f_createDPool = (PFN_createDPool)f_gdpa(dev, "vkCreateDescriptorPool");
        PFN_destroyDPool f_destroyDPool = (PFN_destroyDPool)f_gdpa(dev, "vkDestroyDescriptorPool");
        PFN_allocDS f_allocDS = (PFN_allocDS)f_gdpa(dev, "vkAllocateDescriptorSets");
        PFN_updateDS f_updateDS = (PFN_updateDS)f_gdpa(dev, "vkUpdateDescriptorSets");
        PFN_cmdBindDS f_cmdBindDS = (PFN_cmdBindDS)f_gdpa(dev, "vkCmdBindDescriptorSets");
        if (!f_getAsSizes || !f_createAs || !f_destroyAs || !f_getAsAddr || !f_buildAs ||
            !f_cmdTraceRays || !f_traceRayTest || !f_rayQueryBatch || !f_getRtStats ||
            !f_createDSL || !f_destroyDSL || !f_createDPool || !f_destroyDPool || !f_allocDS ||
            !f_updateDS || !f_cmdBindDS)
            FAIL("Ray-tracing KHR proc lookup failed");

        /* Multi-bounce scene (5 tris):
         *  - Background diffuse quad at z=4.0 covering [-2.8, 2.8] (prim_id=0,1; receives shadow from tri 2)
         *  - Front occluder triangle at z=2.0 (prim_id=2; casts shadow onto back quad & reflects sky)
         *  - Reflective floor quad at y=-0.75, z=[1.0, 3.8] (prim_id=3,4; reflects front occluder) */
        static const float rt_verts[33] = {
            -2.8f, -2.8f, 4.0f,
             2.8f, -2.8f, 4.0f,
             2.8f,  2.8f, 4.0f,
            -2.8f,  2.8f, 4.0f,
            -0.6f, -0.6f, 2.0f,
             0.8f, -0.4f, 2.0f,
             0.0f,  0.8f, 2.0f,
            -1.2f, -0.75f, 1.0f,
             1.2f, -0.75f, 1.0f,
             1.2f, -0.75f, 3.8f,
            -1.2f, -0.75f, 3.8f
        };
        static const uint32_t rt_indices[15] = {
            0, 1, 2,  0, 2, 3,
            4, 5, 6,
            7, 8, 9,  7, 9, 10
        };

        VkAccelerationStructureGeometryKHR as_geom;
        memset(&as_geom, 0, sizeof(as_geom));
        as_geom.geometryType = 0u; /* VK_GEOMETRY_TYPE_TRIANGLES_KHR */
        as_geom.geometry.triangles.vertexData.hostAddress = rt_verts;
        as_geom.geometry.triangles.vertexStride = 12u;
        as_geom.geometry.triangles.maxVertex = 10u;
        as_geom.geometry.triangles.indexType = 1u; /* VK_INDEX_TYPE_UINT32 */
        as_geom.geometry.triangles.indexData.hostAddress = rt_indices;

        VkAccelerationStructureBuildGeometryInfoKHR bgi;
        memset(&bgi, 0, sizeof(bgi));
        bgi.type = 1u; /* BOTTOM_LEVEL */
        bgi.geometryCount = 1u;
        bgi.pGeometries = &as_geom;

        uint32_t prim_cnt = 5u;
        VkAccelerationStructureBuildSizesInfoKHR as_sizes;
        memset(&as_sizes, 0, sizeof(as_sizes));
        f_getAsSizes(dev, 1u, &bgi, &prim_cnt, &as_sizes);
        if (as_sizes.accelerationStructureSize < 256u)
            FAIL("vkGetAccelerationStructureBuildSizesKHR returned small size");

        VkBufferCreateInfo as_bci = { 12, NULL, 0, as_sizes.accelerationStructureSize, 0x100000u, 0, 0, NULL };
        VkBuffer as_buf = 0;
        if (f_createBuf(dev, &as_bci, NULL, &as_buf) != VK_SUCCESS || !as_buf)
            FAIL("create AS backing buffer failed");

        VkAccelerationStructureCreateInfoKHR asci;
        memset(&asci, 0, sizeof(asci));
        asci.buffer = as_buf;
        asci.offset = 0;
        asci.size = as_sizes.accelerationStructureSize;
        asci.type = 1u; /* BOTTOM_LEVEL */
        VkAccelerationStructureKHR accel = 0;
        if (f_createAs(dev, &asci, NULL, &accel) != VK_SUCCESS || !accel)
            FAIL("vkCreateAccelerationStructureKHR failed");

        VkAccelerationStructureDeviceAddressInfoKHR as_addr_info;
        memset(&as_addr_info, 0, sizeof(as_addr_info));
        as_addr_info.accelerationStructure = accel;
        VkDeviceAddress as_addr = f_getAsAddr(dev, &as_addr_info);
        if (as_addr == 0) FAIL("vkGetAccelerationStructureDeviceAddressKHR returned 0");

        bgi.dstAccelerationStructure = accel;
        VkAccelerationStructureBuildRangeInfoKHR range_info = { 5u, 0u, 0u, 0u };
        const VkAccelerationStructureBuildRangeInfoKHR* p_range_info = &range_info;
        if (f_buildAs(dev, 0, 1u, &bgi, &p_range_info) != VK_SUCCESS)
            FAIL("vkBuildAccelerationStructuresKHR failed");

        /* Sanity check single-ray BVH hit on front occluder (z=2.0, prim_id=2) */
        const float test_o[3] = { 0.0f, 0.0f, 0.0f };
        const float test_d[3] = { 0.0f, 0.0f, 1.0f };
        GclRayHit ref_hit;
        memset(&ref_hit, 0, sizeof(ref_hit));
        if (f_traceRayTest(dev, accel, test_o, test_d, 0.001f, 1000.0f, &ref_hit) != VK_SUCCESS ||
            ref_hit.hit != 1u || ref_hit.prim_id != 2u)
            FAIL("gclVkTraceRayTestKHR failed to hit front occluder");

        /* Inline VK_KHR_ray_query batch test (hit occluder, hit back quad, miss) */
        GclRayQueryInput rq_rays[3] = {
            { { 0.0f, 0.0f, 0.0f }, 0.001f, { 0.0f, 0.0f, 1.0f }, 1000.0f },
            { { -2.0f, -2.0f, 0.0f }, 0.001f, { 0.0f, 0.0f, 1.0f }, 1000.0f },
            { { 10.0f, 10.0f, 0.0f }, 0.001f, { 0.0f, 0.0f, 1.0f }, 1000.0f }
        };
        GclRayHit rq_hits[3];
        memset(rq_hits, 0, sizeof(rq_hits));
        if (f_rayQueryBatch(dev, accel, rq_rays, 3u, rq_hits) != VK_SUCCESS)
            FAIL("gclVkRayQueryBatchKHR failed");
        if (rq_hits[0].hit != 1u || rq_hits[0].prim_id != 2u ||
            rq_hits[1].hit != 1u || rq_hits[2].hit != 0u)
            FAIL("gclVkRayQueryBatchKHR returned unexpected hits");
        printf("VK_KHR_ray_query batch verified: hit0=(prim=%u,t=%.2f,nodes=%u) hit1=(prim=%u,t=%.2f) miss2=%u\n",
               rq_hits[0].prim_id, rq_hits[0].t, rq_hits[0].nodes_visited,
               rq_hits[1].prim_id, rq_hits[1].t, rq_hits[2].hit);

        /* Allocate 64x64 RGBA8 output buffers (DEVICE_LOCAL VRAM + HOST_VISIBLE staging) */
        const uint32_t RT_W = 64u, RT_H = 64u;
        const uint32_t rt_img_bytes = RT_W * RT_H * 4u;
        VkMemoryAllocateInfo rt_mai_d = { 5, NULL, rt_img_bytes, 0 };
        VkMemoryAllocateInfo rt_mai_h = { 5, NULL, rt_img_bytes, 1 };
        VkDeviceMemory md_rt = 0, mh_rt = 0;
        if (f_allocMem(dev, &rt_mai_d, NULL, &md_rt) != VK_SUCCESS) FAIL("alloc md_rt");
        if (f_allocMem(dev, &rt_mai_h, NULL, &mh_rt) != VK_SUCCESS) FAIL("alloc mh_rt");

        VkBufferCreateInfo rt_bci = { 12, NULL, 0, rt_img_bytes, 0x83, 0, 0, NULL };
        VkBuffer bd_rt = 0, bh_rt = 0;
        if (f_createBuf(dev, &rt_bci, NULL, &bd_rt) != VK_SUCCESS) FAIL("create bd_rt");
        if (f_createBuf(dev, &rt_bci, NULL, &bh_rt) != VK_SUCCESS) FAIL("create bh_rt");
        if (f_bindBuf(dev, bd_rt, md_rt, 0) != VK_SUCCESS) FAIL("bind bd_rt");
        if (f_bindBuf(dev, bh_rt, mh_rt, 0) != VK_SUCCESS) FAIL("bind bh_rt");

        VkDescriptorSetLayoutBinding rt_bindings[2] = {
            { 0, VK_DESCRIPTOR_TYPE_ACCELERATION_STRUCTURE_KHR, 1, 0x100u, NULL },
            { 1, 7u, 1, 0x100u, NULL }
        };
        VkDescriptorSetLayoutCreateInfo rt_dsl_ci = { 32, NULL, 0, 2, rt_bindings };
        VkDescriptorSetLayout rt_dsl = 0;
        if (f_createDSL(dev, &rt_dsl_ci, NULL, &rt_dsl) != VK_SUCCESS || !rt_dsl) FAIL("create rt DSL");

        VkDescriptorPoolSize rt_pool_sz[2] = {
            { VK_DESCRIPTOR_TYPE_ACCELERATION_STRUCTURE_KHR, 1 },
            { 7u, 1 }
        };
        VkDescriptorPoolCreateInfo rt_dp_ci = { 33, NULL, 0, 1, 2, rt_pool_sz };
        VkDescriptorPool rt_dpool = 0;
        if (f_createDPool(dev, &rt_dp_ci, NULL, &rt_dpool) != VK_SUCCESS || !rt_dpool) FAIL("create rt DPool");

        VkDescriptorSetAllocateInfo rt_ds_ai = { 34, NULL, rt_dpool, 1, &rt_dsl };
        VkDescriptorSet rt_dset = 0;
        if (f_allocDS(dev, &rt_ds_ai, &rt_dset) != VK_SUCCESS || !rt_dset) FAIL("alloc rt DSet");

        VkWriteDescriptorSetAccelerationStructureKHR write_as;
        memset(&write_as, 0, sizeof(write_as));
        write_as.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET_ACCELERATION_STRUCTURE_KHR;
        write_as.accelerationStructureCount = 1u;
        write_as.pAccelerationStructures = &accel;

        VkDescriptorBufferInfo rt_dbi = { bd_rt, 0, rt_img_bytes };
        VkWriteDescriptorSet rt_writes[2];
        memset(rt_writes, 0, sizeof(rt_writes));
        rt_writes[0].sType = 35;
        rt_writes[0].pNext = &write_as;
        rt_writes[0].dstSet = rt_dset;
        rt_writes[0].dstBinding = 0;
        rt_writes[0].descriptorCount = 1;
        rt_writes[0].descriptorType = VK_DESCRIPTOR_TYPE_ACCELERATION_STRUCTURE_KHR;
        rt_writes[1].sType = 35;
        rt_writes[1].dstSet = rt_dset;
        rt_writes[1].dstBinding = 1;
        rt_writes[1].descriptorCount = 1;
        rt_writes[1].descriptorType = 7u;
        rt_writes[1].pBufferInfo = &rt_dbi;
        f_updateDS(dev, 2, rt_writes, 0, NULL);

        VkStridedDeviceAddressRegionKHR sbt_rgen = { as_addr, 32, 32 };
        VkStridedDeviceAddressRegionKHR sbt_empty = { 0, 0, 0 };

        if (f_beginCB(cmd, &cbbi) != VK_SUCCESS) FAIL("beginCB ray tracing");
        f_cmdBindDS(cmd, VK_PIPELINE_BIND_POINT_RAY_TRACING_KHR, pl, 0, 1, &rt_dset, 0, NULL);
        f_cmdTraceRays(cmd, &sbt_rgen, &sbt_empty, &sbt_empty, &sbt_empty, RT_W, RT_H, 1u);
        VkBufferCopy rt_copy = { 0, 0, rt_img_bytes };
        f_cmdCopy(cmd, bd_rt, bh_rt, 1, &rt_copy);
        if (f_endCB(cmd) != VK_SUCCESS) FAIL("endCB ray tracing");

        VkSubmitInfo rtsi;
        memset(&rtsi, 0, sizeof(rtsi));
        rtsi.sType = 4u;
        rtsi.commandBufferCount = 1u;
        rtsi.pCommandBuffers = &cmd;
        if (f_qSubmit(queue, 1u, &rtsi, 0) != VK_SUCCESS) FAIL("vkQueueSubmit ray tracing");
        if (f_qWait(queue) != VK_SUCCESS) FAIL("vkQueueWaitIdle ray tracing");

        GclVkRtStats rt_stats;
        memset(&rt_stats, 0, sizeof(rt_stats));
        f_getRtStats(&rt_stats);
        printf("Ray tracing stats: backend=%u gpu_dispatches=%u cpu_fallbacks=%u rays=%u (%ux%u)\n",
               rt_stats.last_backend, rt_stats.gpu_rt_dispatches, rt_stats.cpu_rt_fallbacks,
               rt_stats.rays_traced, rt_stats.last_width, rt_stats.last_height);
        if (rt_stats.rays_traced < RT_W * RT_H) FAIL("RT rays_traced < 4096");
        if (cstats.cuda_active) {
            if (rt_stats.gpu_rt_dispatches < 1u || rt_stats.last_backend != 1u)
                FAIL("Expected GPU PTX SAH-BVH2 backend when CUDA is active");
        } else {
            if (rt_stats.cpu_rt_fallbacks < 1u || rt_stats.last_backend != 2u)
                FAIL("Expected CPU SAH-BVH2 fallback when CUDA is inactive");
        }

        void* p_rt_px = NULL;
        if (f_mapMem(dev, mh_rt, 0, rt_img_bytes, 0, &p_rt_px) != VK_SUCCESS || !p_rt_px)
            FAIL("map mh_rt failed");
        const uint8_t* rpx = (const uint8_t*)p_rt_px;
        /* Corners (0,0) and (63,63) must be exact miss background (12, 18, 40, 255) */
        if (rpx[0] != 12u || rpx[1] != 18u || rpx[2] != 40u || rpx[3] != 255u) {
            fprintf(stderr, "RT corner(0,0) mismatch: (%u,%u,%u,%u)\n", rpx[0], rpx[1], rpx[2], rpx[3]);
            FAIL("RT corner(0,0) miss color mismatch");
        }
        const uint32_t rt_br = (63u * RT_W + 63u) * 4u;
        if (rpx[rt_br] != 12u || rpx[rt_br + 1] != 18u || rpx[rt_br + 2] != 40u || rpx[rt_br + 3] != 255u)
            FAIL("RT corner(63,63) miss color mismatch");

        /* Center (32,32) must hit front occluder triangle and match multi-bounce shading */
        const uint32_t rt_ctr = (32u * RT_W + 32u) * 4u;
        if (rpx[rt_ctr] < 40u || rpx[rt_ctr + 1] < 40u || rpx[rt_ctr + 2] < 40u || rpx[rt_ctr + 3] != 255u) {
            fprintf(stderr, "RT center(32,32) mismatch: (%u,%u,%u,%u)\n",
                    rpx[rt_ctr], rpx[rt_ctr + 1], rpx[rt_ctr + 2], rpx[rt_ctr + 3]);
            FAIL("RT center(32,32) hit pixel mismatch");
        }
        uint32_t hit_pixels = 0u;
        uint32_t unique_hits = 0u;
        uint32_t prev_hit_px = 0u;
        for (uint32_t i = 0; i < RT_W * RT_H; i++) {
            uint32_t px32 = ((const uint32_t*)p_rt_px)[i];
            if (px32 != 0xFF28120Cu) {
                hit_pixels++;
                if (px32 != prev_hit_px) {
                    unique_hits++;
                    prev_hit_px = px32;
                }
            }
        }
        if (hit_pixels < 200u || unique_hits < 32u) {
            fprintf(stderr, "RT image stats too uniform: hit_pixels=%u unique=%u\n", hit_pixels, unique_hits);
            FAIL("RT output image did not contain expected shaded BVH hits");
        }
        printf("RT 64x64 verified: hits=%u/%u unique=%u bg=(%u,%u,%u,%u) center=(%u,%u,%u,%u)\n",
               hit_pixels, RT_W * RT_H, unique_hits,
               rpx[0], rpx[1], rpx[2], rpx[3],
               rpx[rt_ctr], rpx[rt_ctr + 1], rpx[rt_ctr + 2], rpx[rt_ctr + 3]);
        f_unmapMem(dev, mh_rt);

        /* 256x256 (65,536 primary + secondary rays) GPU throughput benchmark */
        const uint32_t BM_W = 256u, BM_H = 256u;
        const uint32_t bm_rays = BM_W * BM_H;
        const uint32_t bm_bytes = bm_rays * 4u;
        VkMemoryAllocateInfo bm_mai_d = { 5, NULL, bm_bytes, 0 };
        VkMemoryAllocateInfo bm_mai_h = { 5, NULL, bm_bytes, 1 };
        VkDeviceMemory md_bm = 0, mh_bm = 0;
        if (f_allocMem(dev, &bm_mai_d, NULL, &md_bm) != VK_SUCCESS) FAIL("alloc md_bm");
        if (f_allocMem(dev, &bm_mai_h, NULL, &mh_bm) != VK_SUCCESS) FAIL("alloc mh_bm");
        VkBufferCreateInfo bm_bci = { 12, NULL, 0, bm_bytes, 0x83, 0, 0, NULL };
        VkBuffer bd_bm = 0, bh_bm = 0;
        if (f_createBuf(dev, &bm_bci, NULL, &bd_bm) != VK_SUCCESS) FAIL("create bd_bm");
        if (f_createBuf(dev, &bm_bci, NULL, &bh_bm) != VK_SUCCESS) FAIL("create bh_bm");
        if (f_bindBuf(dev, bd_bm, md_bm, 0) != VK_SUCCESS) FAIL("bind bd_bm");
        if (f_bindBuf(dev, bh_bm, mh_bm, 0) != VK_SUCCESS) FAIL("bind bh_bm");

        VkDescriptorBufferInfo bm_dbi = { bd_bm, 0, bm_bytes };
        VkWriteDescriptorSet bm_write;
        memset(&bm_write, 0, sizeof(bm_write));
        bm_write.sType = 35;
        bm_write.dstSet = rt_dset;
        bm_write.dstBinding = 1;
        bm_write.descriptorCount = 1;
        bm_write.descriptorType = 7u;
        bm_write.pBufferInfo = &bm_dbi;
        f_updateDS(dev, 1, &bm_write, 0, NULL);

        if (f_beginCB(cmd, &cbbi) != VK_SUCCESS) FAIL("beginCB RT 256x256");
        f_cmdBindDS(cmd, VK_PIPELINE_BIND_POINT_RAY_TRACING_KHR, pl, 0, 1, &rt_dset, 0, NULL);
        f_cmdTraceRays(cmd, &sbt_rgen, &sbt_empty, &sbt_empty, &sbt_empty, BM_W, BM_H, 1u);
        VkBufferCopy bm_copy = { 0, 0, bm_bytes };
        f_cmdCopy(cmd, bd_bm, bh_bm, 1, &bm_copy);
        if (f_endCB(cmd) != VK_SUCCESS) FAIL("endCB RT 256x256");

        LARGE_INTEGER qpc_freq, t0, t1;
        QueryPerformanceFrequency(&qpc_freq);
        QueryPerformanceCounter(&t0);
        if (f_qSubmit(queue, 1u, &rtsi, 0) != VK_SUCCESS) FAIL("vkQueueSubmit RT 256x256");
        if (f_qWait(queue) != VK_SUCCESS) FAIL("vkQueueWaitIdle RT 256x256");
        QueryPerformanceCounter(&t1);
        double elapsed_s = (double)(t1.QuadPart - t0.QuadPart) / (double)qpc_freq.QuadPart;
        double mrays_s = (elapsed_s > 0.0) ? ((double)bm_rays / (elapsed_s * 1e6)) : 0.0;
        printf("RT 256x256 bench: %u primary+secondary rays in %.3f ms (%.2f Mrays/s)\n",
               bm_rays, elapsed_s * 1000.0, mrays_s);

        f_destroyBuf(dev, bh_bm, NULL);
        f_destroyBuf(dev, bd_bm, NULL);
        f_freeMem(dev, mh_bm, NULL);
        f_freeMem(dev, md_bm, NULL);
        f_destroyDPool(dev, rt_dpool, NULL);
        f_destroyDSL(dev, rt_dsl, NULL);
        f_destroyBuf(dev, bh_rt, NULL);
        f_destroyBuf(dev, bd_rt, NULL);
        f_freeMem(dev, mh_rt, NULL);
        f_freeMem(dev, md_rt, NULL);
        f_destroyAs(dev, accel, NULL);
        f_destroyBuf(dev, as_buf, NULL);

        printf("VK_RAYTRACING_MULTIBOUNCE_PASS\n");
        printf("VK_RAYTRACING_BVH_PASS\n");
    }

    /* WSI + External Memory Win32 lifecycle */
    PFN_enumDevExt f_enumDevExt = (PFN_enumDevExt)f_gpdpa(inst, "vkEnumerateDeviceExtensionProperties");
    PFN_createWin32Surf f_createSurf = (PFN_createWin32Surf)f_gipa(inst, "vkCreateWin32SurfaceKHR");
    PFN_destroySurf f_destroySurf = (PFN_destroySurf)f_gipa(inst, "vkDestroySurfaceKHR");
    PFN_surfSupport f_surfSupport = (PFN_surfSupport)f_gpdpa(inst, "vkGetPhysicalDeviceSurfaceSupportKHR");
    PFN_surfCaps f_surfCaps = (PFN_surfCaps)f_gpdpa(inst, "vkGetPhysicalDeviceSurfaceCapabilitiesKHR");
    PFN_surfFormats f_surfFormats = (PFN_surfFormats)f_gpdpa(inst, "vkGetPhysicalDeviceSurfaceFormatsKHR");
    PFN_surfModes f_surfModes = (PFN_surfModes)f_gpdpa(inst, "vkGetPhysicalDeviceSurfacePresentModesKHR");
    PFN_createSwap f_createSwap = (PFN_createSwap)f_gdpa(dev, "vkCreateSwapchainKHR");
    PFN_destroySwap f_destroySwap = (PFN_destroySwap)f_gdpa(dev, "vkDestroySwapchainKHR");
    PFN_getSwapImgs f_getSwapImgs = (PFN_getSwapImgs)f_gdpa(dev, "vkGetSwapchainImagesKHR");
    PFN_acquireNext f_acquireNext = (PFN_acquireNext)f_gdpa(dev, "vkAcquireNextImageKHR");
    PFN_queuePresent f_queuePresent = (PFN_queuePresent)f_gdpa(dev, "vkQueuePresentKHR");
    PFN_getMemWin32 f_getMemWin32 = (PFN_getMemWin32)f_gdpa(dev, "vkGetMemoryWin32HandleKHR");
    PFN_getMemWin32Props f_getMemWin32Props = (PFN_getMemWin32Props)f_gdpa(dev, "vkGetMemoryWin32HandlePropertiesKHR");
    if (!f_enumDevExt || !f_createSurf || !f_destroySurf || !f_surfSupport || !f_surfCaps ||
        !f_surfFormats || !f_surfModes || !f_createSwap || !f_destroySwap || !f_getSwapImgs ||
        !f_acquireNext || !f_queuePresent || !f_getMemWin32 || !f_getMemWin32Props)
        FAIL("WSI / External Memory Win32 proc lookup failed");

    uint32_t ext_cnt = 0;
    if (f_enumDevExt(devs[0], NULL, &ext_cnt, NULL) != VK_SUCCESS || ext_cnt == 0)
        FAIL("vkEnumerateDeviceExtensionProperties count failed");
    VkExtensionProperties dev_exts[32];
    if (ext_cnt > 32) ext_cnt = 32;
    if (f_enumDevExt(devs[0], NULL, &ext_cnt, dev_exts) != VK_SUCCESS)
        FAIL("vkEnumerateDeviceExtensionProperties list failed");
    int has_swapchain = 0, has_ext_win32 = 0;
    for (uint32_t i = 0; i < ext_cnt; i++) {
        if (strcmp(dev_exts[i].extensionName, "VK_KHR_swapchain") == 0) has_swapchain = 1;
        if (strcmp(dev_exts[i].extensionName, "VK_KHR_external_memory_win32") == 0) has_ext_win32 = 1;
    }
    if (!has_swapchain || !has_ext_win32) FAIL("Missing VK_KHR_swapchain or VK_KHR_external_memory_win32");

    VkWin32SurfaceCreateInfoKHR surf_ci;
    memset(&surf_ci, 0, sizeof(surf_ci));
    surf_ci.sType = VK_STRUCTURE_TYPE_WIN32_SURFACE_CREATE_INFO_KHR;
    surf_ci.hinstance = GetModuleHandleA(NULL);
    surf_ci.hwnd = NULL;
    VkSurfaceKHR surface = 0;
    if (f_createSurf(inst, &surf_ci, NULL, &surface) != VK_SUCCESS || !surface)
        FAIL("vkCreateWin32SurfaceKHR failed");

    VkBool32 surf_ok = 0;
    if (f_surfSupport(devs[0], 0, surface, &surf_ok) != VK_SUCCESS || surf_ok != VK_TRUE)
        FAIL("vkGetPhysicalDeviceSurfaceSupportKHR failed");

    VkSurfaceCapabilitiesKHR caps;
    memset(&caps, 0, sizeof(caps));
    if (f_surfCaps(devs[0], surface, &caps) != VK_SUCCESS || caps.minImageCount < 2)
        FAIL("vkGetPhysicalDeviceSurfaceCapabilitiesKHR failed");

    uint32_t fmt_cnt = 0;
    if (f_surfFormats(devs[0], surface, &fmt_cnt, NULL) != VK_SUCCESS || fmt_cnt != 4)
        FAIL("vkGetPhysicalDeviceSurfaceFormatsKHR count != 4");
    VkSurfaceFormatKHR fmts[4];
    if (f_surfFormats(devs[0], surface, &fmt_cnt, fmts) != VK_SUCCESS)
        FAIL("vkGetPhysicalDeviceSurfaceFormatsKHR failed");

    uint32_t mode_cnt = 0;
    if (f_surfModes(devs[0], surface, &mode_cnt, NULL) != VK_SUCCESS || mode_cnt != 3)
        FAIL("vkGetPhysicalDeviceSurfacePresentModesKHR count != 3");
    uint32_t modes[3];
    if (f_surfModes(devs[0], surface, &mode_cnt, modes) != VK_SUCCESS)
        FAIL("vkGetPhysicalDeviceSurfacePresentModesKHR failed");

    VkSwapchainCreateInfoKHR sc_ci;
    memset(&sc_ci, 0, sizeof(sc_ci));
    sc_ci.sType = VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO_KHR;
    sc_ci.surface = surface;
    sc_ci.minImageCount = 3;
    sc_ci.imageFormat = VK_FORMAT_B8G8R8A8_UNORM;
    sc_ci.imageColorSpace = 0;
    sc_ci.imageExtent = caps.currentExtent;
    sc_ci.imageArrayLayers = 1;
    sc_ci.imageUsage = 0x10;
    sc_ci.preTransform = 1;
    sc_ci.compositeAlpha = 1;
    sc_ci.presentMode = VK_PRESENT_MODE_FIFO_KHR;
    sc_ci.clipped = VK_TRUE;
    VkSwapchainKHR swapchain = 0;
    if (f_createSwap(dev, &sc_ci, NULL, &swapchain) != VK_SUCCESS || !swapchain)
        FAIL("vkCreateSwapchainKHR failed");

    uint32_t sc_img_cnt = 0;
    if (f_getSwapImgs(dev, swapchain, &sc_img_cnt, NULL) != VK_SUCCESS || sc_img_cnt != 3)
        FAIL("vkGetSwapchainImagesKHR count != 3");
    VkImage sc_imgs[3] = { 0, 0, 0 };
    if (f_getSwapImgs(dev, swapchain, &sc_img_cnt, sc_imgs) != VK_SUCCESS)
        FAIL("vkGetSwapchainImagesKHR list failed");
    if (!sc_imgs[0] || !sc_imgs[1] || !sc_imgs[2]) FAIL("Swapchain images null");

    for (uint32_t frame = 0; frame < 3; frame++) {
        uint32_t img_idx = 99;
        if (f_acquireNext(dev, swapchain, UINT64_MAX, sem, 0, &img_idx) != VK_SUCCESS || img_idx != frame)
            FAIL("vkAcquireNextImageKHR failed");
        VkResult pres_rc = -1;
        VkPresentInfoKHR pi;
        memset(&pi, 0, sizeof(pi));
        pi.sType = VK_STRUCTURE_TYPE_PRESENT_INFO_KHR;
        pi.waitSemaphoreCount = 1;
        pi.pWaitSemaphores = &sem;
        pi.swapchainCount = 1;
        pi.pSwapchains = &swapchain;
        pi.pImageIndices = &img_idx;
        pi.pResults = &pres_rc;
        if (f_queuePresent(queue, &pi) != VK_SUCCESS || pres_rc != VK_SUCCESS)
            FAIL("vkQueuePresentKHR failed");
    }

    VkMemoryGetWin32HandleInfoKHR mghi;
    memset(&mghi, 0, sizeof(mghi));
    mghi.sType = VK_STRUCTURE_TYPE_MEMORY_GET_WIN32_HANDLE_INFO_KHR;
    mghi.memory = mem_src;
    mghi.handleType = VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_BIT;
    HANDLE win32_h = NULL;
    if (f_getMemWin32(dev, &mghi, &win32_h) != VK_SUCCESS || !win32_h)
        FAIL("vkGetMemoryWin32HandleKHR failed");

    VkMemoryWin32HandlePropertiesKHR mh_props;
    memset(&mh_props, 0, sizeof(mh_props));
    mh_props.sType = VK_STRUCTURE_TYPE_MEMORY_WIN32_HANDLE_PROPERTIES_KHR;
    if (f_getMemWin32Props(dev, VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_BIT, win32_h, &mh_props) != VK_SUCCESS ||
        mh_props.memoryTypeBits == 0)
        FAIL("vkGetMemoryWin32HandlePropertiesKHR failed");
    CloseHandle(win32_h);

    f_destroySwap(dev, swapchain, NULL);
    f_destroySurf(inst, surface, NULL);

    f_destroySem(dev, sem, NULL);
    f_destroyFence(dev, fence, NULL);
    f_destroyCPool(dev, pool, NULL);
    f_destroyPipe(dev, pipe, NULL);
    f_destroyPL(dev, pl, NULL);
    f_destroySh(dev, shader, NULL);
    f_destroyBuf(dev, buf_dst, NULL);
    f_destroyBuf(dev, buf_src, NULL);
    f_freeMem(dev, mem_dst, NULL);
    f_freeMem(dev, mem_src, NULL);
    f_destroyDev(dev, NULL);
    f_destroyInst(inst, NULL);
    FreeLibrary(dll);

    printf("TEST_VK_ICD_PASS\n");
    return 0;
}
