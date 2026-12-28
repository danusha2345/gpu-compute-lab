//! NVAPI status codes, constants, version macros, and C-ABI struct layouts (Windows x64).

pub const NVAPI_OK: i32 = 0;
pub const NVAPI_ERROR: i32 = -1;
pub const NVAPI_LIBRARY_NOT_FOUND: i32 = -2;
pub const NVAPI_NO_IMPLEMENTATION: i32 = -3;
pub const NVAPI_API_NOT_INITIALIZED: i32 = -4;
pub const NVAPI_INVALID_ARGUMENT: i32 = -5;
pub const NVAPI_NVIDIA_DEVICE_NOT_FOUND: i32 = -6;
pub const NVAPI_END_ENUMERATION: i32 = -7;
pub const NVAPI_INVALID_HANDLE: i32 = -8;
pub const NVAPI_INCOMPATIBLE_STRUCT_VERSION: i32 = -9;
pub const NVAPI_HANDLE_INVALIDATED: i32 = -10;
pub const NVAPI_NOT_SUPPORTED: i32 = -104;

pub const NVAPI_SHORT_STRING_MAX: usize = 64;
pub const NVAPI_MAX_PHYSICAL_GPUS: usize = 64;
pub const NVAPI_MAX_LOGICAL_GPUS: usize = 64;
pub const NVAPI_MAX_THERMAL_SENSORS_PER_GPU: usize = 3;
pub const NVAPI_MAX_GPU_UTILIZATIONS: usize = 8;

pub const NVAPI_THERMAL_CONTROLLER_GPU_INTERNAL: i32 = 2;
pub const NVAPI_THERMAL_TARGET_NONE: i32 = 0;
pub const NVAPI_THERMAL_TARGET_GPU: i32 = 1;
pub const NVAPI_THERMAL_TARGET_MEMORY: i32 = 2;
pub const NVAPI_THERMAL_TARGET_POWER_SUPPLY: i32 = 4;
pub const NVAPI_THERMAL_TARGET_BOARD: i32 = 8;
pub const NVAPI_THERMAL_TARGET_ALL: i32 = 15;

pub const GCL_NVAPI_DRIVER_VERSION: u32 = 62147;
pub const GCL_NVAPI_BUILD_BRANCH: &[u8] = b"r620_00";
pub const GCL_NVAPI_INTERFACE_VERSION: &[u8] = b"NVAPI Open Source Interface (GCL6)";

#[inline]
pub const fn make_nvapi_version(struct_size: usize, version: u32) -> u32 {
    (struct_size as u32) | (version << 16)
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvDisplayDriverMemoryInfoV1 {
    pub version: u32,
    pub dedicated_video_memory: u32,
    pub available_dedicated_video_memory: u32,
    pub system_video_memory: u32,
    pub shared_system_memory: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvDisplayDriverMemoryInfoV2 {
    pub version: u32,
    pub dedicated_video_memory: u32,
    pub available_dedicated_video_memory: u32,
    pub system_video_memory: u32,
    pub shared_system_memory: u32,
    pub cur_available_dedicated_video_memory: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvDisplayDriverMemoryInfoV3 {
    pub version: u32,
    pub dedicated_video_memory: u32,
    pub available_dedicated_video_memory: u32,
    pub system_video_memory: u32,
    pub shared_system_memory: u32,
    pub cur_available_dedicated_video_memory: u32,
    pub dedicated_video_memory_evictions_size: u32,
    pub dedicated_video_memory_eviction_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvDisplayDriverMemoryInfoV4 {
    pub version: u32,
    pub dedicated_video_memory: u32,
    pub available_dedicated_video_memory: u32,
    pub system_video_memory: u32,
    pub shared_system_memory: u32,
    pub cur_available_dedicated_video_memory: u32,
    pub dedicated_video_memory_evictions_size: u32,
    pub dedicated_video_memory_eviction_count: u32,
    pub dedicated_video_memory_promotions_size: u32,
    pub dedicated_video_memory_promotion_count: u32,
}

pub const NV_DISPLAY_DRIVER_MEMORY_INFO_VER_1: u32 =
    make_nvapi_version(core::mem::size_of::<NvDisplayDriverMemoryInfoV1>(), 1);
pub const NV_DISPLAY_DRIVER_MEMORY_INFO_VER_2: u32 =
    make_nvapi_version(core::mem::size_of::<NvDisplayDriverMemoryInfoV2>(), 2);
pub const NV_DISPLAY_DRIVER_MEMORY_INFO_VER_3: u32 =
    make_nvapi_version(core::mem::size_of::<NvDisplayDriverMemoryInfoV3>(), 3);
pub const NV_DISPLAY_DRIVER_MEMORY_INFO_VER_4: u32 =
    make_nvapi_version(core::mem::size_of::<NvDisplayDriverMemoryInfoV4>(), 4);

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvGpuMemoryInfoExV1 {
    pub version: u32,
    pub dedicated_video_memory: u64,
    pub available_dedicated_video_memory: u64,
    pub system_video_memory: u64,
    pub shared_system_memory: u64,
    pub cur_available_dedicated_video_memory: u64,
    pub dedicated_video_memory_evictions_size: u64,
    pub dedicated_video_memory_eviction_count: u64,
    pub dedicated_video_memory_promotions_size: u64,
    pub dedicated_video_memory_promotion_count: u64,
}

pub const NV_GPU_MEMORY_INFO_EX_VER_1: u32 =
    make_nvapi_version(core::mem::size_of::<NvGpuMemoryInfoExV1>(), 1);

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvThermalSensorV1 {
    pub controller: i32,
    pub default_min_temp: u32,
    pub default_max_temp: u32,
    pub current_temp: u32,
    pub target: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvGpuThermalSettingsV1 {
    pub version: u32,
    pub count: u32,
    pub sensor: [NvThermalSensorV1; NVAPI_MAX_THERMAL_SENSORS_PER_GPU],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvThermalSensorV2 {
    pub controller: i32,
    pub default_min_temp: i32,
    pub default_max_temp: i32,
    pub current_temp: i32,
    pub target: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvGpuThermalSettingsV2 {
    pub version: u32,
    pub count: u32,
    pub sensor: [NvThermalSensorV2; NVAPI_MAX_THERMAL_SENSORS_PER_GPU],
}

pub const NV_GPU_THERMAL_SETTINGS_VER_1: u32 =
    make_nvapi_version(core::mem::size_of::<NvGpuThermalSettingsV1>(), 1);
pub const NV_GPU_THERMAL_SETTINGS_VER_2: u32 =
    make_nvapi_version(core::mem::size_of::<NvGpuThermalSettingsV2>(), 2);

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvGpuDynamicPstatesUtilization {
    pub b_is_present: u32,
    pub percentage: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvGpuDynamicPstatesInfoEx {
    pub version: u32,
    pub flags: u32,
    pub utilization: [NvGpuDynamicPstatesUtilization; NVAPI_MAX_GPU_UTILIZATIONS],
}

pub const NV_GPU_DYNAMIC_PSTATES_INFO_EX_VER: u32 =
    make_nvapi_version(core::mem::size_of::<NvGpuDynamicPstatesInfoEx>(), 1);
