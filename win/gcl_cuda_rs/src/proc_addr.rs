//! Pure `#![no_std]` CUDA Driver API `cuGetProcAddress` symbol resolver.
//!
//! Resolves CUDA 11.3-13.5 driver API symbol names, versioned ABI overrides,
//! `_ptsz`/`_ptds` per-thread stream suffixes, and legacy unversioned aliases
//! to canonical `nvcuda.dll` export names using O(log N) binary search.

/// Maximum supported CUDA symbol name length (excluding NUL terminator).
pub const MAX_SYM_LEN: usize = 127;

/// Entry mapping a requested CUDA API name to its canonical exported symbol name.
/// Kept strictly sorted in ASCII byte order for `no_std` binary search.
pub const PROC_SYM_TABLE: &[(&[u8], &[u8])] = &[
    (b"cuArray3DCreate", b"cuArray3DCreate_v2"),
    (b"cuArray3DCreate_v2", b"cuArray3DCreate_v2"),
    (b"cuArray3DGetDescriptor", b"cuArray3DGetDescriptor_v2"),
    (b"cuArray3DGetDescriptor_v2", b"cuArray3DGetDescriptor_v2"),
    (b"cuArrayCreate", b"cuArrayCreate_v2"),
    (b"cuArrayCreate_v2", b"cuArrayCreate_v2"),
    (b"cuArrayDestroy", b"cuArrayDestroy"),
    (b"cuArrayGetDescriptor", b"cuArrayGetDescriptor_v2"),
    (b"cuArrayGetDescriptor_v2", b"cuArrayGetDescriptor_v2"),
    (b"cuCtxCreate", b"cuCtxCreate_v2"),
    (b"cuCtxCreate_v2", b"cuCtxCreate_v2"),
    (b"cuCtxCreate_v3", b"cuCtxCreate_v3"),
    (b"cuCtxCreate_v4", b"cuCtxCreate_v4"),
    (b"cuCtxDestroy", b"cuCtxDestroy_v2"),
    (b"cuCtxDestroy_v2", b"cuCtxDestroy_v2"),
    (b"cuCtxDetach", b"cuCtxDetach"),
    (b"cuCtxDisablePeerAccess", b"cuCtxDisablePeerAccess"),
    (b"cuCtxEnablePeerAccess", b"cuCtxEnablePeerAccess"),
    (b"cuCtxFromGreenCtx", b"cuCtxFromGreenCtx"),
    (b"cuCtxGetApiVersion", b"cuCtxGetApiVersion"),
    (b"cuCtxGetCacheConfig", b"cuCtxGetCacheConfig"),
    (b"cuCtxGetCurrent", b"cuCtxGetCurrent"),
    (b"cuCtxGetDevResource", b"cuCtxGetDevResource"),
    (b"cuCtxGetDevice", b"cuCtxGetDevice"),
    (b"cuCtxGetFlags", b"cuCtxGetFlags"),
    (b"cuCtxGetId", b"cuCtxGetId"),
    (b"cuCtxGetLimit", b"cuCtxGetLimit"),
    (b"cuCtxGetSharedMemConfig", b"cuCtxGetSharedMemConfig"),
    (b"cuCtxGetStreamPriorityRange", b"cuCtxGetStreamPriorityRange"),
    (b"cuCtxPopCurrent", b"cuCtxPopCurrent_v2"),
    (b"cuCtxPopCurrent_v2", b"cuCtxPopCurrent_v2"),
    (b"cuCtxPushCurrent", b"cuCtxPushCurrent_v2"),
    (b"cuCtxPushCurrent_v2", b"cuCtxPushCurrent_v2"),
    (b"cuCtxRecordEvent", b"cuCtxRecordEvent"),
    (b"cuCtxResetPersistingL2Cache", b"cuCtxResetPersistingL2Cache"),
    (b"cuCtxSetCacheConfig", b"cuCtxSetCacheConfig"),
    (b"cuCtxSetCurrent", b"cuCtxSetCurrent"),
    (b"cuCtxSetFlags", b"cuCtxSetFlags"),
    (b"cuCtxSetLimit", b"cuCtxSetLimit"),
    (b"cuCtxSetSharedMemConfig", b"cuCtxSetSharedMemConfig"),
    (b"cuCtxSynchronize", b"cuCtxSynchronize"),
    (b"cuCtxWaitEvent", b"cuCtxWaitEvent"),
    (b"cuD3D11GetDevice", b"cuD3D11GetDevice"),
    (b"cuD3D11GetDevices", b"cuD3D11GetDevices"),
    (b"cuDevResourceGenerateDesc", b"cuDevResourceGenerateDesc"),
    (b"cuDevSmResourceSplitByCount", b"cuDevSmResourceSplitByCount"),
    (b"cuDeviceCanAccessPeer", b"cuDeviceCanAccessPeer"),
    (b"cuDeviceComputeCapability", b"cuDeviceComputeCapability"),
    (b"cuDeviceGet", b"cuDeviceGet"),
    (b"cuDeviceGetAttribute", b"cuDeviceGetAttribute"),
    (b"cuDeviceGetByPCIBusId", b"cuDeviceGetByPCIBusId"),
    (b"cuDeviceGetCount", b"cuDeviceGetCount"),
    (b"cuDeviceGetDefaultMemPool", b"cuDeviceGetDefaultMemPool"),
    (b"cuDeviceGetDevResource", b"cuDeviceGetDevResource"),
    (b"cuDeviceGetGraphMemAttribute", b"cuDeviceGetGraphMemAttribute"),
    (b"cuDeviceGetLuid", b"cuDeviceGetLuid"),
    (b"cuDeviceGetMemPool", b"cuDeviceGetMemPool"),
    (b"cuDeviceGetName", b"cuDeviceGetName"),
    (b"cuDeviceGetP2PAttribute", b"cuDeviceGetP2PAttribute"),
    (b"cuDeviceGetPCIBusId", b"cuDeviceGetPCIBusId"),
    (b"cuDeviceGetProperties", b"cuDeviceGetProperties"),
    (b"cuDeviceGetTexture1DLinearMaxWidth", b"cuDeviceGetTexture1DLinearMaxWidth"),
    (b"cuDeviceGetUuid", b"cuDeviceGetUuid_v2"),
    (b"cuDeviceGetUuid_v2", b"cuDeviceGetUuid_v2"),
    (b"cuDeviceGraphMemTrim", b"cuDeviceGraphMemTrim"),
    (b"cuDevicePrimaryCtxGetState", b"cuDevicePrimaryCtxGetState"),
    (b"cuDevicePrimaryCtxRelease", b"cuDevicePrimaryCtxRelease"),
    (b"cuDevicePrimaryCtxRelease_v2", b"cuDevicePrimaryCtxRelease_v2"),
    (b"cuDevicePrimaryCtxReset", b"cuDevicePrimaryCtxReset"),
    (b"cuDevicePrimaryCtxReset_v2", b"cuDevicePrimaryCtxReset_v2"),
    (b"cuDevicePrimaryCtxRetain", b"cuDevicePrimaryCtxRetain"),
    (b"cuDevicePrimaryCtxSetFlags", b"cuDevicePrimaryCtxSetFlags"),
    (b"cuDevicePrimaryCtxSetFlags_v2", b"cuDevicePrimaryCtxSetFlags_v2"),
    (b"cuDeviceSetGraphMemAttribute", b"cuDeviceSetGraphMemAttribute"),
    (b"cuDeviceSetMemPool", b"cuDeviceSetMemPool"),
    (b"cuDeviceTotalMem", b"cuDeviceTotalMem_v2"),
    (b"cuDeviceTotalMem_v2", b"cuDeviceTotalMem_v2"),
    (b"cuDriverGetVersion", b"cuDriverGetVersion"),
    (b"cuEventCreate", b"cuEventCreate"),
    (b"cuEventDestroy", b"cuEventDestroy_v2"),
    (b"cuEventDestroy_v2", b"cuEventDestroy_v2"),
    (b"cuEventElapsedTime", b"cuEventElapsedTime"),
    (b"cuEventElapsedTime_v2", b"cuEventElapsedTime_v2"),
    (b"cuEventQuery", b"cuEventQuery"),
    (b"cuEventRecord", b"cuEventRecord"),
    (b"cuEventRecordWithFlags", b"cuEventRecordWithFlags"),
    (b"cuEventSynchronize", b"cuEventSynchronize"),
    (b"cuFlushGPUDirectRDMAWrites", b"cuFlushGPUDirectRDMAWrites"),
    (b"cuFuncGetAttribute", b"cuFuncGetAttribute"),
    (b"cuFuncGetModule", b"cuFuncGetModule"),
    (b"cuFuncGetName", b"cuFuncGetName"),
    (b"cuFuncGetParamCount", b"cuFuncGetParamCount"),
    (b"cuFuncGetParamInfo", b"cuFuncGetParamInfo"),
    (b"cuFuncIsLoaded", b"cuFuncIsLoaded"),
    (b"cuFuncLoad", b"cuFuncLoad"),
    (b"cuFuncSetAttribute", b"cuFuncSetAttribute"),
    (b"cuFuncSetCacheConfig", b"cuFuncSetCacheConfig"),
    (b"cuFuncSetSharedMemConfig", b"cuFuncSetSharedMemConfig"),
    (b"cuGLGetDevices", b"cuGLGetDevices_v2"),
    (b"cuGLGetDevices_v2", b"cuGLGetDevices_v2"),
    (b"cuGLInit", b"cuGLInit"),
    (b"cuGetErrorName", b"cuGetErrorName"),
    (b"cuGetErrorString", b"cuGetErrorString"),
    (b"cuGetExportTable", b"cuGetExportTable"),
    (b"cuGetProcAddress", b"cuGetProcAddress"),
    (b"cuGetProcAddress_v2", b"cuGetProcAddress_v2"),
    (b"cuGraphAddChildGraphNode", b"cuGraphAddChildGraphNode"),
    (b"cuGraphAddDependencies", b"cuGraphAddDependencies"),
    (b"cuGraphAddDependencies_v2", b"cuGraphAddDependencies_v2"),
    (b"cuGraphAddEmptyNode", b"cuGraphAddEmptyNode"),
    (b"cuGraphAddEventRecordNode", b"cuGraphAddEventRecordNode"),
    (b"cuGraphAddEventWaitNode", b"cuGraphAddEventWaitNode"),
    (b"cuGraphAddHostNode", b"cuGraphAddHostNode"),
    (b"cuGraphAddKernelNode", b"cuGraphAddKernelNode"),
    (b"cuGraphAddKernelNode_v2", b"cuGraphAddKernelNode_v2"),
    (b"cuGraphAddMemAllocNode", b"cuGraphAddMemAllocNode"),
    (b"cuGraphAddMemFreeNode", b"cuGraphAddMemFreeNode"),
    (b"cuGraphAddMemcpyNode", b"cuGraphAddMemcpyNode"),
    (b"cuGraphAddMemsetNode", b"cuGraphAddMemsetNode"),
    (b"cuGraphAddNode", b"cuGraphAddNode"),
    (b"cuGraphAddNode_v2", b"cuGraphAddNode_v2"),
    (b"cuGraphChildGraphNodeGetGraph", b"cuGraphChildGraphNodeGetGraph"),
    (b"cuGraphClone", b"cuGraphClone"),
    (b"cuGraphConditionalHandleCreate", b"cuGraphConditionalHandleCreate"),
    (b"cuGraphCreate", b"cuGraphCreate"),
    (b"cuGraphDestroy", b"cuGraphDestroy"),
    (b"cuGraphDestroyNode", b"cuGraphDestroyNode"),
    (b"cuGraphEventRecordNodeGetEvent", b"cuGraphEventRecordNodeGetEvent"),
    (b"cuGraphEventRecordNodeSetEvent", b"cuGraphEventRecordNodeSetEvent"),
    (b"cuGraphEventWaitNodeGetEvent", b"cuGraphEventWaitNodeGetEvent"),
    (b"cuGraphEventWaitNodeSetEvent", b"cuGraphEventWaitNodeSetEvent"),
    (b"cuGraphExecChildGraphNodeSetParams", b"cuGraphExecChildGraphNodeSetParams"),
    (b"cuGraphExecDestroy", b"cuGraphExecDestroy"),
    (b"cuGraphExecEventRecordNodeSetEvent", b"cuGraphExecEventRecordNodeSetEvent"),
    (b"cuGraphExecEventWaitNodeSetEvent", b"cuGraphExecEventWaitNodeSetEvent"),
    (b"cuGraphExecGetFlags", b"cuGraphExecGetFlags"),
    (b"cuGraphExecHostNodeSetParams", b"cuGraphExecHostNodeSetParams"),
    (b"cuGraphExecKernelNodeSetParams", b"cuGraphExecKernelNodeSetParams"),
    (b"cuGraphExecKernelNodeSetParams_v2", b"cuGraphExecKernelNodeSetParams_v2"),
    (b"cuGraphExecMemcpyNodeSetParams", b"cuGraphExecMemcpyNodeSetParams"),
    (b"cuGraphExecMemsetNodeSetParams", b"cuGraphExecMemsetNodeSetParams"),
    (b"cuGraphExecNodeSetParams", b"cuGraphExecNodeSetParams"),
    (b"cuGraphExecUpdate", b"cuGraphExecUpdate"),
    (b"cuGraphExecUpdate_v2", b"cuGraphExecUpdate_v2"),
    (b"cuGraphGetEdges", b"cuGraphGetEdges"),
    (b"cuGraphGetEdges_v2", b"cuGraphGetEdges_v2"),
    (b"cuGraphGetNodes", b"cuGraphGetNodes"),
    (b"cuGraphGetRootNodes", b"cuGraphGetRootNodes"),
    (b"cuGraphHostNodeGetParams", b"cuGraphHostNodeGetParams"),
    (b"cuGraphHostNodeSetParams", b"cuGraphHostNodeSetParams"),
    (b"cuGraphInstantiate", b"cuGraphInstantiate"),
    (b"cuGraphInstantiateWithFlags", b"cuGraphInstantiateWithFlags"),
    (b"cuGraphInstantiateWithParams", b"cuGraphInstantiateWithParams"),
    (b"cuGraphInstantiate_v2", b"cuGraphInstantiate_v2"),
    (b"cuGraphKernelNodeGetParams", b"cuGraphKernelNodeGetParams"),
    (b"cuGraphKernelNodeGetParams_v2", b"cuGraphKernelNodeGetParams_v2"),
    (b"cuGraphKernelNodeSetParams", b"cuGraphKernelNodeSetParams"),
    (b"cuGraphKernelNodeSetParams_v2", b"cuGraphKernelNodeSetParams_v2"),
    (b"cuGraphLaunch", b"cuGraphLaunch"),
    (b"cuGraphMemAllocNodeGetParams", b"cuGraphMemAllocNodeGetParams"),
    (b"cuGraphMemFreeNodeGetParams", b"cuGraphMemFreeNodeGetParams"),
    (b"cuGraphMemcpyNodeGetParams", b"cuGraphMemcpyNodeGetParams"),
    (b"cuGraphMemcpyNodeSetParams", b"cuGraphMemcpyNodeSetParams"),
    (b"cuGraphMemsetNodeGetParams", b"cuGraphMemsetNodeGetParams"),
    (b"cuGraphMemsetNodeSetParams", b"cuGraphMemsetNodeSetParams"),
    (b"cuGraphNodeFindInClone", b"cuGraphNodeFindInClone"),
    (b"cuGraphNodeGetDependencies", b"cuGraphNodeGetDependencies"),
    (b"cuGraphNodeGetDependencies_v2", b"cuGraphNodeGetDependencies_v2"),
    (b"cuGraphNodeGetDependentNodes", b"cuGraphNodeGetDependentNodes"),
    (b"cuGraphNodeGetDependentNodes_v2", b"cuGraphNodeGetDependentNodes_v2"),
    (b"cuGraphNodeGetEnabled", b"cuGraphNodeGetEnabled"),
    (b"cuGraphNodeGetType", b"cuGraphNodeGetType"),
    (b"cuGraphNodeSetEnabled", b"cuGraphNodeSetEnabled"),
    (b"cuGraphNodeSetParams", b"cuGraphNodeSetParams"),
    (b"cuGraphRemoveDependencies", b"cuGraphRemoveDependencies"),
    (b"cuGraphRemoveDependencies_v2", b"cuGraphRemoveDependencies_v2"),
    (b"cuGraphUpload", b"cuGraphUpload"),
    (b"cuGraphicsD3D11RegisterResource", b"cuGraphicsD3D11RegisterResource"),
    (b"cuGraphicsGLRegisterBuffer", b"cuGraphicsGLRegisterBuffer"),
    (b"cuGraphicsGLRegisterImage", b"cuGraphicsGLRegisterImage"),
    (b"cuGraphicsMapResources", b"cuGraphicsMapResources"),
    (b"cuGraphicsResourceGetMappedMipmappedArray", b"cuGraphicsResourceGetMappedMipmappedArray"),
    (b"cuGraphicsResourceGetMappedPointer", b"cuGraphicsResourceGetMappedPointer_v2"),
    (b"cuGraphicsResourceGetMappedPointer_v2", b"cuGraphicsResourceGetMappedPointer_v2"),
    (b"cuGraphicsResourceSetMapFlags", b"cuGraphicsResourceSetMapFlags_v2"),
    (b"cuGraphicsResourceSetMapFlags_v2", b"cuGraphicsResourceSetMapFlags_v2"),
    (b"cuGraphicsSubResourceGetMappedArray", b"cuGraphicsSubResourceGetMappedArray"),
    (b"cuGraphicsUnmapResources", b"cuGraphicsUnmapResources"),
    (b"cuGraphicsUnregisterResource", b"cuGraphicsUnregisterResource"),
    (b"cuGreenCtxCreate", b"cuGreenCtxCreate"),
    (b"cuGreenCtxDestroy", b"cuGreenCtxDestroy"),
    (b"cuGreenCtxGetDevResource", b"cuGreenCtxGetDevResource"),
    (b"cuGreenCtxGetId", b"cuGreenCtxGetId"),
    (b"cuGreenCtxRecordEvent", b"cuGreenCtxRecordEvent"),
    (b"cuGreenCtxStreamCreate", b"cuGreenCtxStreamCreate"),
    (b"cuGreenCtxWaitEvent", b"cuGreenCtxWaitEvent"),
    (b"cuInit", b"cuInit"),
    (b"cuIpcCloseMemHandle", b"cuIpcCloseMemHandle"),
    (b"cuIpcGetEventHandle", b"cuIpcGetEventHandle"),
    (b"cuIpcGetMemHandle", b"cuIpcGetMemHandle"),
    (b"cuIpcOpenEventHandle", b"cuIpcOpenEventHandle_abi"),
    (b"cuIpcOpenMemHandle", b"cuIpcOpenMemHandle_abi"),
    (b"cuIpcOpenMemHandle_v2", b"cuIpcOpenMemHandle_abi"),
    (b"cuKernelGetAttribute", b"cuKernelGetAttribute"),
    (b"cuKernelGetFunction", b"cuKernelGetFunction"),
    (b"cuKernelGetLibrary", b"cuKernelGetLibrary"),
    (b"cuKernelGetName", b"cuKernelGetName"),
    (b"cuKernelGetParamCount", b"cuKernelGetParamCount"),
    (b"cuKernelGetParamInfo", b"cuKernelGetParamInfo"),
    (b"cuKernelSetAttribute", b"cuKernelSetAttribute"),
    (b"cuKernelSetCacheConfig", b"cuKernelSetCacheConfig"),
    (b"cuLaunchCooperativeKernel", b"cuLaunchCooperativeKernel"),
    (b"cuLaunchHostFunc", b"cuLaunchHostFunc"),
    (b"cuLaunchKernel", b"cuLaunchKernel"),
    (b"cuLaunchKernelEx", b"cuLaunchKernelEx"),
    (b"cuLibraryEnumerateKernels", b"cuLibraryEnumerateKernels"),
    (b"cuLibraryGetGlobal", b"cuLibraryGetGlobal"),
    (b"cuLibraryGetKernel", b"cuLibraryGetKernel"),
    (b"cuLibraryGetKernelCount", b"cuLibraryGetKernelCount"),
    (b"cuLibraryGetManaged", b"cuLibraryGetManaged"),
    (b"cuLibraryGetModule", b"cuLibraryGetModule"),
    (b"cuLibraryLoadData", b"cuLibraryLoadData"),
    (b"cuLibraryLoadFromFile", b"cuLibraryLoadFromFile"),
    (b"cuLibraryUnload", b"cuLibraryUnload"),
    (b"cuLinkAddData", b"cuLinkAddData"),
    (b"cuLinkAddData_v2", b"cuLinkAddData_v2"),
    (b"cuLinkAddFile", b"cuLinkAddFile"),
    (b"cuLinkAddFile_v2", b"cuLinkAddFile_v2"),
    (b"cuLinkComplete", b"cuLinkComplete"),
    (b"cuLinkCreate", b"cuLinkCreate"),
    (b"cuLinkCreate_v2", b"cuLinkCreate_v2"),
    (b"cuLinkDestroy", b"cuLinkDestroy"),
    (b"cuMemAddressFree", b"cuMemAddressFree"),
    (b"cuMemAddressReserve", b"cuMemAddressReserve"),
    (b"cuMemAdvise", b"cuMemAdvise"),
    (b"cuMemAdvise_v2", b"cuMemAdvise_v2"),
    (b"cuMemAlloc", b"cuMemAlloc_v2"),
    (b"cuMemAllocAsync", b"cuMemAllocAsync"),
    (b"cuMemAllocFromPoolAsync", b"cuMemAllocFromPoolAsync"),
    (b"cuMemAllocHost", b"cuMemAllocHost_v2"),
    (b"cuMemAllocHost_v2", b"cuMemAllocHost_v2"),
    (b"cuMemAllocManaged", b"cuMemAllocManaged"),
    (b"cuMemAllocPitch", b"cuMemAllocPitch"),
    (b"cuMemAllocPitch_v2", b"cuMemAllocPitch_v2"),
    (b"cuMemAlloc_v2", b"cuMemAlloc_v2"),
    (b"cuMemCreate", b"cuMemCreate"),
    (b"cuMemExportToShareableHandle", b"cuMemExportToShareableHandle"),
    (b"cuMemFree", b"cuMemFree_v2"),
    (b"cuMemFreeAsync", b"cuMemFreeAsync"),
    (b"cuMemFreeHost", b"cuMemFreeHost"),
    (b"cuMemFree_v2", b"cuMemFree_v2"),
    (b"cuMemGetAccess", b"cuMemGetAccess"),
    (b"cuMemGetAddressRange", b"cuMemGetAddressRange_v2"),
    (b"cuMemGetAddressRange_v2", b"cuMemGetAddressRange_v2"),
    (b"cuMemGetAllocationGranularity", b"cuMemGetAllocationGranularity"),
    (b"cuMemGetAllocationPropertiesFromHandle", b"cuMemGetAllocationPropertiesFromHandle"),
    (b"cuMemGetInfo", b"cuMemGetInfo_v2"),
    (b"cuMemGetInfo_v2", b"cuMemGetInfo_v2"),
    (b"cuMemHostAlloc", b"cuMemHostAlloc"),
    (b"cuMemHostGetDevicePointer", b"cuMemHostGetDevicePointer_v2"),
    (b"cuMemHostGetDevicePointer_v2", b"cuMemHostGetDevicePointer_v2"),
    (b"cuMemHostGetFlags", b"cuMemHostGetFlags"),
    (b"cuMemHostRegister", b"cuMemHostRegister_v2"),
    (b"cuMemHostRegister_v2", b"cuMemHostRegister_v2"),
    (b"cuMemHostUnregister", b"cuMemHostUnregister"),
    (b"cuMemImportFromShareableHandle", b"cuMemImportFromShareableHandle"),
    (b"cuMemMap", b"cuMemMap"),
    (b"cuMemPoolCreate", b"cuMemPoolCreate"),
    (b"cuMemPoolDestroy", b"cuMemPoolDestroy"),
    (b"cuMemPoolGetAccess", b"cuMemPoolGetAccess"),
    (b"cuMemPoolGetAttribute", b"cuMemPoolGetAttribute"),
    (b"cuMemPoolSetAccess", b"cuMemPoolSetAccess"),
    (b"cuMemPoolSetAttribute", b"cuMemPoolSetAttribute"),
    (b"cuMemPoolTrimTo", b"cuMemPoolTrimTo"),
    (b"cuMemPrefetchAsync", b"cuMemPrefetchAsync"),
    (b"cuMemPrefetchAsync_v2", b"cuMemPrefetchAsync_v2"),
    (b"cuMemRangeGetAttribute", b"cuMemRangeGetAttribute"),
    (b"cuMemRangeGetAttributes", b"cuMemRangeGetAttributes"),
    (b"cuMemRelease", b"cuMemRelease"),
    (b"cuMemRetainAllocationHandle", b"cuMemRetainAllocationHandle"),
    (b"cuMemSetAccess", b"cuMemSetAccess"),
    (b"cuMemUnmap", b"cuMemUnmap"),
    (b"cuMemcpy", b"cuMemcpy"),
    (b"cuMemcpy2D", b"cuMemcpy2D_v2"),
    (b"cuMemcpy2DAsync", b"cuMemcpy2DAsync_v2"),
    (b"cuMemcpy2DAsync_v2", b"cuMemcpy2DAsync_v2"),
    (b"cuMemcpy2DUnaligned", b"cuMemcpy2DUnaligned"),
    (b"cuMemcpy2DUnaligned_v2", b"cuMemcpy2DUnaligned_v2"),
    (b"cuMemcpy2D_v2", b"cuMemcpy2D_v2"),
    (b"cuMemcpy3D", b"cuMemcpy3D"),
    (b"cuMemcpy3DAsync", b"cuMemcpy3DAsync"),
    (b"cuMemcpy3DAsync_v2", b"cuMemcpy3DAsync_v2"),
    (b"cuMemcpy3DBatchAsync", b"cuMemcpy3DBatchAsync"),
    (b"cuMemcpy3DBatchAsync_v2", b"cuMemcpy3DBatchAsync_v2"),
    (b"cuMemcpy3DPeer", b"cuMemcpy3DPeer"),
    (b"cuMemcpy3DPeerAsync", b"cuMemcpy3DPeerAsync"),
    (b"cuMemcpy3D_v2", b"cuMemcpy3D_v2"),
    (b"cuMemcpyAsync", b"cuMemcpyAsync"),
    (b"cuMemcpyBatchAsync", b"cuMemcpyBatchAsync"),
    (b"cuMemcpyDtoD", b"cuMemcpyDtoD_v2"),
    (b"cuMemcpyDtoDAsync", b"cuMemcpyDtoDAsync_v2"),
    (b"cuMemcpyDtoDAsync_v2", b"cuMemcpyDtoDAsync_v2"),
    (b"cuMemcpyDtoD_v2", b"cuMemcpyDtoD_v2"),
    (b"cuMemcpyDtoH", b"cuMemcpyDtoH_v2"),
    (b"cuMemcpyDtoHAsync", b"cuMemcpyDtoHAsync_v2"),
    (b"cuMemcpyDtoHAsync_v2", b"cuMemcpyDtoHAsync_v2"),
    (b"cuMemcpyDtoH_v2", b"cuMemcpyDtoH_v2"),
    (b"cuMemcpyHtoD", b"cuMemcpyHtoD_v2"),
    (b"cuMemcpyHtoDAsync", b"cuMemcpyHtoDAsync_v2"),
    (b"cuMemcpyHtoDAsync_v2", b"cuMemcpyHtoDAsync_v2"),
    (b"cuMemcpyHtoD_v2", b"cuMemcpyHtoD_v2"),
    (b"cuMemcpyPeer", b"cuMemcpyPeer"),
    (b"cuMemcpyPeerAsync", b"cuMemcpyPeerAsync"),
    (b"cuMemsetD16", b"cuMemsetD16_v2"),
    (b"cuMemsetD16Async", b"cuMemsetD16Async"),
    (b"cuMemsetD16_v2", b"cuMemsetD16_v2"),
    (b"cuMemsetD2D16", b"cuMemsetD2D16"),
    (b"cuMemsetD2D16Async", b"cuMemsetD2D16Async"),
    (b"cuMemsetD2D16_v2", b"cuMemsetD2D16_v2"),
    (b"cuMemsetD2D32", b"cuMemsetD2D32"),
    (b"cuMemsetD2D32Async", b"cuMemsetD2D32Async"),
    (b"cuMemsetD2D32_v2", b"cuMemsetD2D32_v2"),
    (b"cuMemsetD2D8", b"cuMemsetD2D8"),
    (b"cuMemsetD2D8Async", b"cuMemsetD2D8Async"),
    (b"cuMemsetD2D8_v2", b"cuMemsetD2D8_v2"),
    (b"cuMemsetD32", b"cuMemsetD32_v2"),
    (b"cuMemsetD32Async", b"cuMemsetD32Async"),
    (b"cuMemsetD32_v2", b"cuMemsetD32_v2"),
    (b"cuMemsetD8", b"cuMemsetD8_v2"),
    (b"cuMemsetD8Async", b"cuMemsetD8Async"),
    (b"cuMemsetD8_v2", b"cuMemsetD8_v2"),
    (b"cuMipmappedArrayCreate", b"cuMipmappedArrayCreate"),
    (b"cuMipmappedArrayDestroy", b"cuMipmappedArrayDestroy"),
    (b"cuMipmappedArrayGetLevel", b"cuMipmappedArrayGetLevel"),
    (b"cuModuleGetFunction", b"cuModuleGetFunction"),
    (b"cuModuleGetGlobal", b"cuModuleGetGlobal_v2"),
    (b"cuModuleGetGlobal_v2", b"cuModuleGetGlobal_v2"),
    (b"cuModuleGetLoadingMode", b"cuModuleGetLoadingMode"),
    (b"cuModuleLoad", b"cuModuleLoad"),
    (b"cuModuleLoadData", b"cuModuleLoadData"),
    (b"cuModuleLoadDataEx", b"cuModuleLoadDataEx"),
    (b"cuModuleLoadFatBinary", b"cuModuleLoadFatBinary"),
    (b"cuModuleUnload", b"cuModuleUnload"),
    (b"cuOccupancyAvailableDynamicSMemPerBlock", b"cuOccupancyAvailableDynamicSMemPerBlock"),
    (b"cuOccupancyMaxActiveBlocksPerMultiprocessor", b"cuOccupancyMaxActiveBlocksPerMultiprocessor"),
    (b"cuOccupancyMaxActiveBlocksPerMultiprocessorWithFlags", b"cuOccupancyMaxActiveBlocksPerMultiprocessorWithFlags"),
    (b"cuOccupancyMaxActiveClusters", b"cuOccupancyMaxActiveClusters"),
    (b"cuOccupancyMaxPotentialBlockSize", b"cuOccupancyMaxPotentialBlockSize"),
    (b"cuOccupancyMaxPotentialBlockSizeWithFlags", b"cuOccupancyMaxPotentialBlockSizeWithFlags"),
    (b"cuOccupancyMaxPotentialClusterSize", b"cuOccupancyMaxPotentialClusterSize"),
    (b"cuPointerGetAttribute", b"cuPointerGetAttribute"),
    (b"cuPointerGetAttributes", b"cuPointerGetAttributes"),
    (b"cuPointerSetAttribute", b"cuPointerSetAttribute"),
    (b"cuProfilerInitialize", b"cuProfilerInitialize"),
    (b"cuProfilerStart", b"cuProfilerStart"),
    (b"cuProfilerStop", b"cuProfilerStop"),
    (b"cuStreamAddCallback", b"cuStreamAddCallback"),
    (b"cuStreamAttachMemAsync", b"cuStreamAttachMemAsync"),
    (b"cuStreamBatchMemOp", b"cuStreamBatchMemOp"),
    (b"cuStreamBatchMemOp_v2", b"cuStreamBatchMemOp_v2"),
    (b"cuStreamBeginCapture", b"cuStreamBeginCapture"),
    (b"cuStreamBeginCaptureToGraph", b"cuStreamBeginCaptureToGraph"),
    (b"cuStreamBeginCapture_v2", b"cuStreamBeginCapture_v2"),
    (b"cuStreamCopyAttributes", b"cuStreamCopyAttributes"),
    (b"cuStreamCreate", b"cuStreamCreate"),
    (b"cuStreamCreateWithPriority", b"cuStreamCreateWithPriority"),
    (b"cuStreamDestroy", b"cuStreamDestroy_v2"),
    (b"cuStreamDestroy_v2", b"cuStreamDestroy_v2"),
    (b"cuStreamEndCapture", b"cuStreamEndCapture"),
    (b"cuStreamGetAttribute", b"cuStreamGetAttribute"),
    (b"cuStreamGetCaptureInfo", b"cuStreamGetCaptureInfo"),
    (b"cuStreamGetCaptureInfo_v2", b"cuStreamGetCaptureInfo_v2"),
    (b"cuStreamGetCaptureInfo_v3", b"cuStreamGetCaptureInfo_v3"),
    (b"cuStreamGetCtx", b"cuStreamGetCtx"),
    (b"cuStreamGetCtx_v2", b"cuStreamGetCtx_v2"),
    (b"cuStreamGetDevResource", b"cuStreamGetDevResource"),
    (b"cuStreamGetDevice", b"cuStreamGetDevice"),
    (b"cuStreamGetFlags", b"cuStreamGetFlags"),
    (b"cuStreamGetGreenCtx", b"cuStreamGetGreenCtx"),
    (b"cuStreamGetId", b"cuStreamGetId"),
    (b"cuStreamGetPriority", b"cuStreamGetPriority"),
    (b"cuStreamIsCapturing", b"cuStreamIsCapturing"),
    (b"cuStreamQuery", b"cuStreamQuery"),
    (b"cuStreamSetAttribute", b"cuStreamSetAttribute"),
    (b"cuStreamSynchronize", b"cuStreamSynchronize"),
    (b"cuStreamUpdateCaptureDependencies", b"cuStreamUpdateCaptureDependencies"),
    (b"cuStreamUpdateCaptureDependencies_v2", b"cuStreamUpdateCaptureDependencies_v2"),
    (b"cuStreamWaitEvent", b"cuStreamWaitEvent"),
    (b"cuStreamWaitValue32", b"cuStreamWaitValue32"),
    (b"cuStreamWaitValue32_v2", b"cuStreamWaitValue32_v2"),
    (b"cuStreamWaitValue64", b"cuStreamWaitValue64"),
    (b"cuStreamWaitValue64_v2", b"cuStreamWaitValue64_v2"),
    (b"cuStreamWriteValue32", b"cuStreamWriteValue32"),
    (b"cuStreamWriteValue32_v2", b"cuStreamWriteValue32_v2"),
    (b"cuStreamWriteValue64", b"cuStreamWriteValue64"),
    (b"cuStreamWriteValue64_v2", b"cuStreamWriteValue64_v2"),
    (b"cuSurfObjectCreate", b"cuSurfObjectCreate"),
    (b"cuSurfObjectDestroy", b"cuSurfObjectDestroy"),
    (b"cuSurfObjectGetResourceDesc", b"cuSurfObjectGetResourceDesc"),
    (b"cuTensorMapEncodeIm2col", b"cuTensorMapEncodeIm2col"),
    (b"cuTensorMapEncodeTiled", b"cuTensorMapEncodeTiled"),
    (b"cuTensorMapReplaceAddress", b"cuTensorMapReplaceAddress"),
    (b"cuTexObjectCreate", b"cuTexObjectCreate"),
    (b"cuTexObjectDestroy", b"cuTexObjectDestroy"),
    (b"cuTexObjectGetResourceDesc", b"cuTexObjectGetResourceDesc"),
    (b"cuTexObjectGetResourceViewDesc", b"cuTexObjectGetResourceViewDesc"),
    (b"cuTexObjectGetTextureDesc", b"cuTexObjectGetTextureDesc"),
    (b"cuThreadExchangeStreamCaptureMode", b"cuThreadExchangeStreamCaptureMode"),
];

#[inline]
fn cmp_bytes(a: &[u8], b: &[u8]) -> core::cmp::Ordering {
    let mut i = 0usize;
    let min_len = if a.len() < b.len() { a.len() } else { b.len() };
    while i < min_len {
        let ba = match a.get(i) {
            Some(&v) => v,
            None => break,
        };
        let bb = match b.get(i) {
            Some(&v) => v,
            None => break,
        };
        if ba < bb {
            return core::cmp::Ordering::Less;
        }
        if ba > bb {
            return core::cmp::Ordering::Greater;
        }
        i += 1;
    }
    if a.len() < b.len() {
        core::cmp::Ordering::Less
    } else if a.len() > b.len() {
        core::cmp::Ordering::Greater
    } else {
        core::cmp::Ordering::Equal
    }
}

#[inline]
fn eq_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0usize;
    while i < a.len() {
        match (a.get(i), b.get(i)) {
            (Some(&ba), Some(&bb)) if ba == bb => {}
            _ => return false,
        }
        i += 1;
    }
    true
}

#[inline]
fn lookup_table(name: &[u8]) -> Option<&'static [u8]> {
    let mut lo = 0usize;
    let mut hi = PROC_SYM_TABLE.len();
    while lo < hi {
        let mid = lo + ((hi - lo) >> 1);
        let entry = match PROC_SYM_TABLE.get(mid) {
            Some(e) => e,
            None => return None,
        };
        match cmp_bytes(entry.0, name) {
            core::cmp::Ordering::Equal => return Some(entry.1),
            core::cmp::Ordering::Less => lo = mid + 1,
            core::cmp::Ordering::Greater => hi = mid,
        }
    }
    None
}

/// Resolve a CUDA driver symbol name, version, and flags to its canonical
/// exported function name in `nvcuda.dll`.
pub fn resolve_proc_symbol(symbol: &[u8], cuda_version: i32, _flags: u64) -> Option<&'static [u8]> {
    if symbol.is_empty() || symbol.len() > MAX_SYM_LEN {
        return None;
    }
    // cudaTypedefs.h: CUDA 12.3 adds the edge-data parameter to graph APIs.
    if cuda_version >= 12030 {
        if eq_bytes(symbol, b"cuGraphAddNode") {
            return Some(b"cuGraphAddNode_v2");
        }
        if eq_bytes(symbol, b"cuGraphAddKernelNode") {
            return Some(b"cuGraphAddKernelNode_v2");
        }
        if eq_bytes(symbol, b"cuGraphAddDependencies") {
            return Some(b"cuGraphAddDependencies_v2");
        }
        if eq_bytes(symbol, b"cuGraphRemoveDependencies") {
            return Some(b"cuGraphRemoveDependencies_v2");
        }
        if eq_bytes(symbol, b"cuGraphGetEdges") {
            return Some(b"cuGraphGetEdges_v2");
        }
        if eq_bytes(symbol, b"cuGraphNodeGetDependencies") {
            return Some(b"cuGraphNodeGetDependencies_v2");
        }
        if eq_bytes(symbol, b"cuGraphNodeGetDependentNodes") {
            return Some(b"cuGraphNodeGetDependentNodes_v2");
        }
    }
    if cuda_version >= 11030
        && (eq_bytes(symbol, b"cuStreamGetCaptureInfo")
            || eq_bytes(symbol, b"cuStreamGetCaptureInfo_ptsz"))
    {
        return Some(if cuda_version >= 12030 {
            b"cuStreamGetCaptureInfo_v3"
        } else {
            b"cuStreamGetCaptureInfo_v2"
        });
    }
    if cuda_version >= 13000
        && (eq_bytes(symbol, b"cuMemcpy3DBatchAsync")
            || eq_bytes(symbol, b"cuMemcpy3DBatchAsync_ptsz"))
    {
        return Some(b"cuMemcpy3DBatchAsync_v2");
    }
    if cuda_version >= 12000 && eq_bytes(symbol, b"cuGraphExecUpdate") {
        return Some(b"cuGraphExecUpdate_v2");
    }
    if cuda_version >= 12050 && eq_bytes(symbol, b"cuStreamGetCtx") {
        return Some(b"cuStreamGetCtx_v2");
    }

    if let Some(found) = lookup_table(symbol) {
        return Some(found);
    }

    // Strip per-thread stream suffixes `_ptsz` / `_ptds` and retry lookup.
    if symbol.len() > 5 {
        let split = symbol.len() - 5;
        if let (Some(base), Some(suffix)) = (symbol.get(..split), symbol.get(split..)) {
            if eq_bytes(suffix, b"_ptsz") || eq_bytes(suffix, b"_ptds") {
                return lookup_table(base);
            }
        }
    }

    None
}

/// C FFI entry point for `cuGetProcAddress` symbol resolution.
///
/// Returns:
/// - `1` on match (writes NUL-terminated canonical export name into `out_export[..out_cap]`),
/// - `0` if symbol is not found,
/// - `-1` on invalid pointer/capacity arguments.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_proc_addr_resolve(
    symbol: *const u8,
    cuda_version: i32,
    flags: u64,
    out_export: *mut u8,
    out_cap: usize,
) -> i32 {
    if symbol.is_null() || out_export.is_null() || out_cap == 0 {
        return -1;
    }
    let mut sym_len = 0usize;
    while sym_len <= MAX_SYM_LEN {
        let b = unsafe { *symbol.add(sym_len) };
        if b == 0 {
            break;
        }
        sym_len += 1;
    }
    if sym_len == 0 || sym_len > MAX_SYM_LEN {
        return 0;
    }
    let sym_slice = unsafe { core::slice::from_raw_parts(symbol, sym_len) };
    let resolved = match resolve_proc_symbol(sym_slice, cuda_version, flags) {
        Some(r) => r,
        None => return 0,
    };
    if resolved.len() + 1 > out_cap {
        return -1;
    }
    let mut i = 0usize;
    while i < resolved.len() {
        if let Some(&b) = resolved.get(i) {
            unsafe { *out_export.add(i) = b };
        }
        i += 1;
    }
    unsafe { *out_export.add(resolved.len()) = 0 };
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    #[test]
    fn table_is_strictly_sorted_and_unique() {
        assert!(PROC_SYM_TABLE.len() >= 400);
        for w in PROC_SYM_TABLE.windows(2) {
            assert_eq!(cmp_bytes(w[0].0, w[1].0), core::cmp::Ordering::Less);
        }
    }

    #[test]
    fn every_table_entry_resolves() {
        for &(k, v) in PROC_SYM_TABLE {
            assert_eq!(lookup_table(k), Some(v));
        }
    }

    #[test]
    fn versioned_overrides_and_suffix_stripping() {
        assert_eq!(resolve_proc_symbol(b"cuGraphAddNode", 12020, 0), Some(&b"cuGraphAddNode"[..]));
        assert_eq!(resolve_proc_symbol(b"cuGraphAddNode", 12030, 0), Some(&b"cuGraphAddNode_v2"[..]));
        assert_eq!(resolve_proc_symbol(b"cuGraphAddKernelNode", 12030, 0), Some(&b"cuGraphAddKernelNode_v2"[..]));
        assert_eq!(resolve_proc_symbol(b"cuGraphAddDependencies", 12030, 0), Some(&b"cuGraphAddDependencies_v2"[..]));
        assert_eq!(resolve_proc_symbol(b"cuGraphRemoveDependencies", 12030, 0), Some(&b"cuGraphRemoveDependencies_v2"[..]));
        assert_eq!(resolve_proc_symbol(b"cuGraphGetEdges", 12030, 0), Some(&b"cuGraphGetEdges_v2"[..]));
        assert_eq!(resolve_proc_symbol(b"cuGraphNodeGetDependencies", 12030, 0), Some(&b"cuGraphNodeGetDependencies_v2"[..]));
        assert_eq!(resolve_proc_symbol(b"cuGraphNodeGetDependentNodes", 12030, 0), Some(&b"cuGraphNodeGetDependentNodes_v2"[..]));
        assert_eq!(resolve_proc_symbol(b"cuStreamGetCaptureInfo", 11020, 0), Some(&b"cuStreamGetCaptureInfo"[..]));
        assert_eq!(resolve_proc_symbol(b"cuStreamGetCaptureInfo", 11030, 0), Some(&b"cuStreamGetCaptureInfo_v2"[..]));
        assert_eq!(resolve_proc_symbol(b"cuStreamGetCaptureInfo_ptsz", 12030, 0), Some(&b"cuStreamGetCaptureInfo_v3"[..]));
        assert_eq!(resolve_proc_symbol(b"cuMemcpy3DBatchAsync", 12090, 0), Some(&b"cuMemcpy3DBatchAsync"[..]));
        assert_eq!(resolve_proc_symbol(b"cuMemcpy3DBatchAsync_ptsz", 13000, 0), Some(&b"cuMemcpy3DBatchAsync_v2"[..]));
        assert_eq!(resolve_proc_symbol(b"cuGraphExecUpdate", 11080, 0), Some(&b"cuGraphExecUpdate"[..]));
        assert_eq!(resolve_proc_symbol(b"cuGraphExecUpdate", 12000, 0), Some(&b"cuGraphExecUpdate_v2"[..]));
        assert_eq!(resolve_proc_symbol(b"cuStreamGetCtx", 12040, 0), Some(&b"cuStreamGetCtx"[..]));
        assert_eq!(resolve_proc_symbol(b"cuStreamGetCtx", 12050, 0), Some(&b"cuStreamGetCtx_v2"[..]));
        assert_eq!(resolve_proc_symbol(b"cuLaunchKernel_ptsz", 13000, 0), Some(&b"cuLaunchKernel"[..]));
        assert_eq!(resolve_proc_symbol(b"cuMemcpyHtoDAsync_ptds", 13000, 0), Some(&b"cuMemcpyHtoDAsync_v2"[..]));
        assert_eq!(resolve_proc_symbol(b"cuIpcOpenMemHandle", 13000, 0), Some(&b"cuIpcOpenMemHandle_abi"[..]));
        assert_eq!(resolve_proc_symbol(b"cuNonExistentApi", 13000, 0), None);
        assert_eq!(resolve_proc_symbol(b"_ptsz", 13000, 0), None);
    }

    #[test]
    fn ffi_null_and_roundtrip_safety() {
        let mut buf = [0u8; 128];
        assert_eq!(gcl_cuda_rs_proc_addr_resolve(ptr::null(), 13000, 0, buf.as_mut_ptr(), buf.len()), -1);
        assert_eq!(gcl_cuda_rs_proc_addr_resolve(b"cuInit\0".as_ptr(), 13000, 0, ptr::null_mut(), buf.len()), -1);
        assert_eq!(gcl_cuda_rs_proc_addr_resolve(b"cuInit\0".as_ptr(), 13000, 0, buf.as_mut_ptr(), 0), -1);
        assert_eq!(gcl_cuda_rs_proc_addr_resolve(b"cuInit\0".as_ptr(), 13000, 0, buf.as_mut_ptr(), 4), -1);
        assert_eq!(gcl_cuda_rs_proc_addr_resolve(b"cuDoesNotExist\0".as_ptr(), 13000, 0, buf.as_mut_ptr(), buf.len()), 0);
        assert_eq!(gcl_cuda_rs_proc_addr_resolve(b"cuMemAlloc_ptsz\0".as_ptr(), 13000, 0, buf.as_mut_ptr(), buf.len()), 1);
        assert_eq!(&buf[..14], b"cuMemAlloc_v2\0");
    }
}
