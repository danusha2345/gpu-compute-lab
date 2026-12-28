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
typedef void (VKAPI_CALL *PFN_vkVoidFunction)(void);

#define VK_SUCCESS 0
#define VK_TRUE    1
#define VK_API_VERSION_1_3_290 ((1u << 22) | (3u << 12) | 290u)
#define VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2                1000059001u
#define VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ID_PROPERTIES               1000071004u
#define VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PCI_BUS_INFO_PROPERTIES_EXT 1000212000u
#define VK_PIPELINE_BIND_POINT_COMPUTE 1u

typedef struct { uint32_t width, height, depth; } VkExtent3D;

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

    /* Valid SPIR-V 1.3 compute shader */
    uint32_t valid_spv[15] = {
        0x07230203u, 0x00010300u, 0x000D0001u, 4u, 0u,
        (2u << 16) | 17u, 1u,
        (3u << 16) | 14u, 0u, 1u,
        (5u << 16) | 15u, 5u, 1u, 0x6E69616Du, 0u
    };
    VkShaderModuleCreateInfo sci = { 16, NULL, 0, sizeof(valid_spv), valid_spv };
    VkShaderModule shader = 0;
    if (f_createSh(dev, &sci, NULL, &shader) != VK_SUCCESS || !shader) FAIL("vkCreateShaderModule valid");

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
