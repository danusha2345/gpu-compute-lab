//! NVAPI `nvapi_QueryInterface` ID table and dispatch helpers.

use core::ffi::c_void;

pub const ID_INITIALIZE: u32 = 0x0150_E828;
pub const ID_UNLOAD: u32 = 0xD22B_DD7E;
pub const ID_GET_ERROR_MESSAGE: u32 = 0x6C2D_048C;
pub const ID_GET_INTERFACE_VERSION_STRING: u32 = 0x0105_3FA5;
pub const ID_SYS_GET_DRIVER_AND_BRANCH_VERSION: u32 = 0x2926_AAAD;
pub const ID_ENUM_PHYSICAL_GPUS: u32 = 0xE5AC_921F;
pub const ID_ENUM_LOGICAL_GPUS: u32 = 0x48B3_EA59;
pub const ID_GPU_GET_FULL_NAME: u32 = 0xCEEE_8E9F;
pub const ID_GPU_GET_PCI_IDENTIFIERS: u32 = 0x2DDF_B66E;
pub const ID_GPU_GET_BUS_ID: u32 = 0x1BE0_B8E5;
pub const ID_GPU_GET_BUS_SLOT_ID: u32 = 0x2A0A_350F;
pub const ID_GPU_GET_BUS_SLOT_ID_ALT: u32 = 0x2A0A_1BBA;
pub const ID_GPU_GET_BUS_SLOT_ID_LEGACY: u32 = 0xE1D5_D5A0;
pub const ID_GPU_GET_MEMORY_INFO: u32 = 0x07F9_B368;
pub const ID_GPU_GET_MEMORY_INFO_LEGACY: u32 = 0x0774_AA98;
pub const ID_GPU_GET_MEMORY_INFO_EX: u32 = 0xC059_9498;
pub const ID_GPU_GET_GPU_CORE_COUNT: u32 = 0xC702_6A87;
pub const ID_GPU_GET_GPU_CORE_COUNT_LEGACY: u32 = 0x4B70_8B54;
pub const ID_ENUM_NVIDIA_DISPLAY_HANDLE: u32 = 0x9ABD_D40D;
pub const ID_GET_PHYSICAL_GPUS_FROM_DISPLAY: u32 = 0x34EF_9506;
pub const ID_GPU_GET_THERMAL_SETTINGS: u32 = 0xE364_0A56;
pub const ID_GPU_GET_DYNAMIC_PSTATES_INFO_EX: u32 = 0x60DE_D2ED;
pub const ID_GPU_GET_DYNAMIC_PSTATES_INFO_EX_LEGACY: u32 = 0x189A_1FDF;
pub const ID_GPU_GET_VBIOS_VERSION_STRING: u32 = 0xA561_FD7D;
pub const ID_GPU_GET_VBIOS_VERSION_STRING_LEGACY: u32 = 0x014B_6139;
pub const ID_GPU_GET_PHYSICAL_FRAME_BUFFER_SIZE: u32 = 0x46FB_EB03;
pub const ID_GPU_GET_VIRTUAL_FRAME_BUFFER_SIZE: u32 = 0x5A04_B644;
pub const ID_GPU_GET_ADAPTER_ID_FROM_PHYSICAL_GPU: u32 = 0x0FF0_7564;
pub const ID_GPU_GET_BUS_TYPE: u32 = 0x1BB1_8724;
pub const ID_GPU_GET_GPU_TYPE: u32 = 0xC33B_AEB1;

pub const ENDPOINT_COUNT: usize = 24;

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NvApiEndpoint {
    Initialize = 0,
    Unload = 1,
    GetErrorMessage = 2,
    GetInterfaceVersionString = 3,
    SysGetDriverAndBranchVersion = 4,
    EnumPhysicalGpus = 5,
    EnumLogicalGpus = 6,
    GpuGetFullName = 7,
    GpuGetPciIdentifiers = 8,
    GpuGetBusId = 9,
    GpuGetBusSlotId = 10,
    GpuGetMemoryInfo = 11,
    GpuGetMemoryInfoEx = 12,
    GpuGetGpuCoreCount = 13,
    EnumNvidiaDisplayHandle = 14,
    GetPhysicalGpusFromDisplay = 15,
    GpuGetThermalSettings = 16,
    GpuGetDynamicPstatesInfoEx = 17,
    GpuGetVbiosVersionString = 18,
    GpuGetPhysicalFrameBufferSize = 19,
    GpuGetVirtualFrameBufferSize = 20,
    GpuGetAdapterIdFromPhysicalGpu = 21,
    GpuGetBusType = 22,
    GpuGetGpuType = 23,
}

pub const ALL_INTERFACE_IDS: [(u32, NvApiEndpoint, &str); ENDPOINT_COUNT] = [
    (ID_INITIALIZE, NvApiEndpoint::Initialize, "NvAPI_Initialize"),
    (ID_UNLOAD, NvApiEndpoint::Unload, "NvAPI_Unload"),
    (ID_GET_ERROR_MESSAGE, NvApiEndpoint::GetErrorMessage, "NvAPI_GetErrorMessage"),
    (
        ID_GET_INTERFACE_VERSION_STRING,
        NvApiEndpoint::GetInterfaceVersionString,
        "NvAPI_GetInterfaceVersionString",
    ),
    (
        ID_SYS_GET_DRIVER_AND_BRANCH_VERSION,
        NvApiEndpoint::SysGetDriverAndBranchVersion,
        "NvAPI_SYS_GetDriverAndBranchVersion",
    ),
    (ID_ENUM_PHYSICAL_GPUS, NvApiEndpoint::EnumPhysicalGpus, "NvAPI_EnumPhysicalGPUs"),
    (ID_ENUM_LOGICAL_GPUS, NvApiEndpoint::EnumLogicalGpus, "NvAPI_EnumLogicalGPUs"),
    (ID_GPU_GET_FULL_NAME, NvApiEndpoint::GpuGetFullName, "NvAPI_GPU_GetFullName"),
    (
        ID_GPU_GET_PCI_IDENTIFIERS,
        NvApiEndpoint::GpuGetPciIdentifiers,
        "NvAPI_GPU_GetPCIIdentifiers",
    ),
    (ID_GPU_GET_BUS_ID, NvApiEndpoint::GpuGetBusId, "NvAPI_GPU_GetBusId"),
    (ID_GPU_GET_BUS_SLOT_ID, NvApiEndpoint::GpuGetBusSlotId, "NvAPI_GPU_GetBusSlotId"),
    (ID_GPU_GET_MEMORY_INFO, NvApiEndpoint::GpuGetMemoryInfo, "NvAPI_GPU_GetMemoryInfo"),
    (
        ID_GPU_GET_MEMORY_INFO_EX,
        NvApiEndpoint::GpuGetMemoryInfoEx,
        "NvAPI_GPU_GetMemoryInfoEx",
    ),
    (
        ID_GPU_GET_GPU_CORE_COUNT,
        NvApiEndpoint::GpuGetGpuCoreCount,
        "NvAPI_GPU_GetGpuCoreCount",
    ),
    (
        ID_ENUM_NVIDIA_DISPLAY_HANDLE,
        NvApiEndpoint::EnumNvidiaDisplayHandle,
        "NvAPI_EnumNvidiaDisplayHandle",
    ),
    (
        ID_GET_PHYSICAL_GPUS_FROM_DISPLAY,
        NvApiEndpoint::GetPhysicalGpusFromDisplay,
        "NvAPI_GetPhysicalGPUsFromDisplay",
    ),
    (
        ID_GPU_GET_THERMAL_SETTINGS,
        NvApiEndpoint::GpuGetThermalSettings,
        "NvAPI_GPU_GetThermalSettings",
    ),
    (
        ID_GPU_GET_DYNAMIC_PSTATES_INFO_EX,
        NvApiEndpoint::GpuGetDynamicPstatesInfoEx,
        "NvAPI_GPU_GetDynamicPstatesInfoEx",
    ),
    (
        ID_GPU_GET_VBIOS_VERSION_STRING,
        NvApiEndpoint::GpuGetVbiosVersionString,
        "NvAPI_GPU_GetVbiosVersionString",
    ),
    (
        ID_GPU_GET_PHYSICAL_FRAME_BUFFER_SIZE,
        NvApiEndpoint::GpuGetPhysicalFrameBufferSize,
        "NvAPI_GPU_GetPhysicalFrameBufferSize",
    ),
    (
        ID_GPU_GET_VIRTUAL_FRAME_BUFFER_SIZE,
        NvApiEndpoint::GpuGetVirtualFrameBufferSize,
        "NvAPI_GPU_GetVirtualFrameBufferSize",
    ),
    (
        ID_GPU_GET_ADAPTER_ID_FROM_PHYSICAL_GPU,
        NvApiEndpoint::GpuGetAdapterIdFromPhysicalGpu,
        "NvAPI_GPU_GetAdapterIdFromPhysicalGpu",
    ),
    (ID_GPU_GET_BUS_TYPE, NvApiEndpoint::GpuGetBusType, "NvAPI_GPU_GetBusType"),
    (ID_GPU_GET_GPU_TYPE, NvApiEndpoint::GpuGetGpuType, "NvAPI_GPU_GetGPUType"),
];

#[inline]
pub const fn lookup_interface_id(id: u32) -> Option<NvApiEndpoint> {
    match id {
        ID_INITIALIZE => Some(NvApiEndpoint::Initialize),
        ID_UNLOAD => Some(NvApiEndpoint::Unload),
        ID_GET_ERROR_MESSAGE => Some(NvApiEndpoint::GetErrorMessage),
        ID_GET_INTERFACE_VERSION_STRING => Some(NvApiEndpoint::GetInterfaceVersionString),
        ID_SYS_GET_DRIVER_AND_BRANCH_VERSION => Some(NvApiEndpoint::SysGetDriverAndBranchVersion),
        ID_ENUM_PHYSICAL_GPUS => Some(NvApiEndpoint::EnumPhysicalGpus),
        ID_ENUM_LOGICAL_GPUS => Some(NvApiEndpoint::EnumLogicalGpus),
        ID_GPU_GET_FULL_NAME => Some(NvApiEndpoint::GpuGetFullName),
        ID_GPU_GET_PCI_IDENTIFIERS => Some(NvApiEndpoint::GpuGetPciIdentifiers),
        ID_GPU_GET_BUS_ID => Some(NvApiEndpoint::GpuGetBusId),
        ID_GPU_GET_BUS_SLOT_ID | ID_GPU_GET_BUS_SLOT_ID_ALT | ID_GPU_GET_BUS_SLOT_ID_LEGACY => Some(NvApiEndpoint::GpuGetBusSlotId),
        ID_GPU_GET_MEMORY_INFO | ID_GPU_GET_MEMORY_INFO_LEGACY => Some(NvApiEndpoint::GpuGetMemoryInfo),
        ID_GPU_GET_MEMORY_INFO_EX => Some(NvApiEndpoint::GpuGetMemoryInfoEx),
        ID_GPU_GET_GPU_CORE_COUNT | ID_GPU_GET_GPU_CORE_COUNT_LEGACY => Some(NvApiEndpoint::GpuGetGpuCoreCount),
        ID_ENUM_NVIDIA_DISPLAY_HANDLE => Some(NvApiEndpoint::EnumNvidiaDisplayHandle),
        ID_GET_PHYSICAL_GPUS_FROM_DISPLAY => Some(NvApiEndpoint::GetPhysicalGpusFromDisplay),
        ID_GPU_GET_THERMAL_SETTINGS => Some(NvApiEndpoint::GpuGetThermalSettings),
        ID_GPU_GET_DYNAMIC_PSTATES_INFO_EX | ID_GPU_GET_DYNAMIC_PSTATES_INFO_EX_LEGACY => {
            Some(NvApiEndpoint::GpuGetDynamicPstatesInfoEx)
        }
        ID_GPU_GET_VBIOS_VERSION_STRING | ID_GPU_GET_VBIOS_VERSION_STRING_LEGACY => {
            Some(NvApiEndpoint::GpuGetVbiosVersionString)
        }
        ID_GPU_GET_PHYSICAL_FRAME_BUFFER_SIZE => Some(NvApiEndpoint::GpuGetPhysicalFrameBufferSize),
        ID_GPU_GET_VIRTUAL_FRAME_BUFFER_SIZE => Some(NvApiEndpoint::GpuGetVirtualFrameBufferSize),
        ID_GPU_GET_ADAPTER_ID_FROM_PHYSICAL_GPU => Some(NvApiEndpoint::GpuGetAdapterIdFromPhysicalGpu),
        ID_GPU_GET_BUS_TYPE => Some(NvApiEndpoint::GpuGetBusType),
        ID_GPU_GET_GPU_TYPE => Some(NvApiEndpoint::GpuGetGpuType),
        _ => None,
    }
}

#[inline]
pub fn dispatch_from_table(id: u32, table: &[*const c_void]) -> *const c_void {
    match lookup_interface_id(id) {
        Some(ep) => {
            let idx = ep as usize;
            if idx < table.len() {
                table[idx]
            } else {
                core::ptr::null()
            }
        }
        None => core::ptr::null(),
    }
}
