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
typedef uint64_t VkSurfaceKHR;
typedef uint64_t VkSwapchainKHR;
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
#define VK_PIPELINE_BIND_POINT_COMPUTE 1u
#define VK_FORMAT_B8G8R8A8_UNORM       44u
#define VK_PRESENT_MODE_FIFO_KHR       2u
#define VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_BIT 0x00000002u

typedef struct { uint32_t width, height; } VkExtent2D;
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
