//! Pure Rust NVAPI string formatting and versioned struct validation/packing.

use crate::types::{
    NVAPI_API_NOT_INITIALIZED, NVAPI_END_ENUMERATION, NVAPI_ERROR, NVAPI_HANDLE_INVALIDATED,
    NVAPI_INCOMPATIBLE_STRUCT_VERSION, NVAPI_INVALID_ARGUMENT, NVAPI_INVALID_HANDLE,
    NVAPI_LIBRARY_NOT_FOUND, NVAPI_MAX_GPU_UTILIZATIONS, NVAPI_NOT_SUPPORTED,
    NVAPI_NO_IMPLEMENTATION, NVAPI_NVIDIA_DEVICE_NOT_FOUND, NVAPI_OK, NVAPI_SHORT_STRING_MAX,
    NVAPI_THERMAL_CONTROLLER_GPU_INTERNAL, NVAPI_THERMAL_TARGET_ALL, NVAPI_THERMAL_TARGET_GPU,
    NV_DISPLAY_DRIVER_MEMORY_INFO_VER_1, NV_DISPLAY_DRIVER_MEMORY_INFO_VER_2,
    NV_DISPLAY_DRIVER_MEMORY_INFO_VER_3, NV_DISPLAY_DRIVER_MEMORY_INFO_VER_4,
    NV_GPU_DYNAMIC_PSTATES_INFO_EX_VER,
    NV_GPU_MEMORY_INFO_EX_VER_1, NV_GPU_THERMAL_SETTINGS_VER_1, NV_GPU_THERMAL_SETTINGS_VER_2,
    NvDisplayDriverMemoryInfoV1, NvDisplayDriverMemoryInfoV2, NvDisplayDriverMemoryInfoV3,
    NvDisplayDriverMemoryInfoV4,
    NvGpuDynamicPstatesInfoEx, NvGpuMemoryInfoExV1, NvGpuThermalSettingsV1,
    NvGpuThermalSettingsV2,
};

/// Writes up to 63 bytes into a 64-byte `NvAPI_ShortString` buffer with guaranteed NUL termination.
pub fn write_short_string(dst: &mut [u8; NVAPI_SHORT_STRING_MAX], src: &[u8]) {
    dst.fill(0);
    let mut len = 0;
    let max_copy = NVAPI_SHORT_STRING_MAX - 1;
    while len < src.len() && len < max_copy && src[len] != 0 {
        dst[len] = src[len];
        len += 1;
    }
    dst[len] = 0;
}

pub const fn error_message(status: i32) -> &'static [u8] {
    match status {
        NVAPI_OK => b"NVAPI_OK",
        NVAPI_ERROR => b"NVAPI_ERROR",
        NVAPI_LIBRARY_NOT_FOUND => b"NVAPI_LIBRARY_NOT_FOUND",
        NVAPI_NO_IMPLEMENTATION => b"NVAPI_NO_IMPLEMENTATION",
        NVAPI_API_NOT_INITIALIZED => b"NVAPI_API_NOT_INITIALIZED",
        NVAPI_INVALID_ARGUMENT => b"NVAPI_INVALID_ARGUMENT",
        NVAPI_NVIDIA_DEVICE_NOT_FOUND => b"NVAPI_NVIDIA_DEVICE_NOT_FOUND",
        NVAPI_END_ENUMERATION => b"NVAPI_END_ENUMERATION",
        NVAPI_INVALID_HANDLE => b"NVAPI_INVALID_HANDLE",
        NVAPI_INCOMPATIBLE_STRUCT_VERSION => b"NVAPI_INCOMPATIBLE_STRUCT_VERSION",
        NVAPI_HANDLE_INVALIDATED => b"NVAPI_HANDLE_INVALIDATED",
        NVAPI_NOT_SUPPORTED => b"NVAPI_NOT_SUPPORTED",
        _ => b"NVAPI_UNKNOWN_ERROR",
    }
}

#[inline]
pub const fn bytes_to_kb_u32(bytes: u64) -> u32 {
    let kb = bytes / 1024;
    if kb > u32::MAX as u64 {
        u32::MAX
    } else {
        kb as u32
    }
}

/// Validates and fills `NV_DISPLAY_DRIVER_MEMORY_INFO` (V1, V2, or V3).
///
/// # Safety
/// `raw_ptr` must point to a valid `NvDisplayDriverMemoryInfoV{1,2,3}` whose `version` field
/// matches the allocated struct size.
pub unsafe fn fill_memory_info_raw(raw_ptr: *mut u8, total_bytes: u64, free_bytes: u64) -> i32 {
    if raw_ptr.is_null() {
        return NVAPI_INVALID_ARGUMENT;
    }
    let version = unsafe { core::ptr::read_unaligned(raw_ptr as *const u32) };
    let clamped_free = if free_bytes > total_bytes {
        total_bytes
    } else {
        free_bytes
    };
    let total_kb = bytes_to_kb_u32(total_bytes);
    let avail_kb = bytes_to_kb_u32(clamped_free);

    match version {
        NV_DISPLAY_DRIVER_MEMORY_INFO_VER_1 => {
            let v1 = NvDisplayDriverMemoryInfoV1 {
                version,
                dedicated_video_memory: total_kb,
                available_dedicated_video_memory: total_kb,
                system_video_memory: 0,
                shared_system_memory: 0,
            };
            unsafe { core::ptr::write_unaligned(raw_ptr as *mut NvDisplayDriverMemoryInfoV1, v1) };
            NVAPI_OK
        }
        NV_DISPLAY_DRIVER_MEMORY_INFO_VER_2 => {
            let v2 = NvDisplayDriverMemoryInfoV2 {
                version,
                dedicated_video_memory: total_kb,
                available_dedicated_video_memory: total_kb,
                system_video_memory: 0,
                shared_system_memory: 0,
                cur_available_dedicated_video_memory: avail_kb,
            };
            unsafe { core::ptr::write_unaligned(raw_ptr as *mut NvDisplayDriverMemoryInfoV2, v2) };
            NVAPI_OK
        }
        NV_DISPLAY_DRIVER_MEMORY_INFO_VER_3 => {
            let v3 = NvDisplayDriverMemoryInfoV3 {
                version,
                dedicated_video_memory: total_kb,
                available_dedicated_video_memory: total_kb,
                system_video_memory: 0,
                shared_system_memory: 0,
                cur_available_dedicated_video_memory: avail_kb,
                dedicated_video_memory_evictions_size: 0,
                dedicated_video_memory_eviction_count: 0,
            };
            unsafe { core::ptr::write_unaligned(raw_ptr as *mut NvDisplayDriverMemoryInfoV3, v3) };
            NVAPI_OK
        }
        NV_DISPLAY_DRIVER_MEMORY_INFO_VER_4 => {
            let v4 = NvDisplayDriverMemoryInfoV4 {
                version,
                dedicated_video_memory: total_kb,
                available_dedicated_video_memory: total_kb,
                system_video_memory: 0,
                shared_system_memory: 0,
                cur_available_dedicated_video_memory: avail_kb,
                dedicated_video_memory_evictions_size: 0,
                dedicated_video_memory_eviction_count: 0,
                dedicated_video_memory_promotions_size: 0,
                dedicated_video_memory_promotion_count: 0,
            };
            unsafe { core::ptr::write_unaligned(raw_ptr as *mut NvDisplayDriverMemoryInfoV4, v4) };
            NVAPI_OK
        }
        _ => NVAPI_INCOMPATIBLE_STRUCT_VERSION,
    }
}

/// Validates and fills `NV_GPU_MEMORY_INFO_EX` (V1, 64-bit byte counts).
pub fn fill_memory_info_ex(
    info: &mut NvGpuMemoryInfoExV1,
    total_bytes: u64,
    free_bytes: u64,
) -> i32 {
    if info.version != NV_GPU_MEMORY_INFO_EX_VER_1 {
        return NVAPI_INCOMPATIBLE_STRUCT_VERSION;
    }
    let clamped_free = if free_bytes > total_bytes {
        total_bytes
    } else {
        free_bytes
    };
    info.dedicated_video_memory = total_bytes;
    info.available_dedicated_video_memory = total_bytes;
    info.system_video_memory = 0;
    info.shared_system_memory = 0;
    info.cur_available_dedicated_video_memory = clamped_free;
    info.dedicated_video_memory_evictions_size = 0;
    info.dedicated_video_memory_eviction_count = 0;
    info.dedicated_video_memory_promotions_size = 0;
    info.dedicated_video_memory_promotion_count = 0;
    NVAPI_OK
}

/// Validates and fills `NV_GPU_THERMAL_SETTINGS` (V1 or V2).
///
/// # Safety
/// `raw_ptr` must point to a valid `NvGpuThermalSettingsV1` or `NvGpuThermalSettingsV2`.
pub unsafe fn fill_thermal_settings_raw(
    raw_ptr: *mut u8,
    sensor_index: u32,
    temp_c: i32,
) -> i32 {
    if raw_ptr.is_null() {
        return NVAPI_INVALID_ARGUMENT;
    }
    // NVAPI callers pass sensorIndex = 0, NVAPI_THERMAL_TARGET_GPU (1), or NVAPI_THERMAL_TARGET_ALL (15).
    if sensor_index != 0
        && sensor_index != NVAPI_THERMAL_TARGET_GPU as u32
        && sensor_index != NVAPI_THERMAL_TARGET_ALL as u32
    {
        return NVAPI_INVALID_ARGUMENT;
    }
    let version = unsafe { core::ptr::read_unaligned(raw_ptr as *const u32) };
    match version {
        NV_GPU_THERMAL_SETTINGS_VER_1 => {
            let mut v1 = NvGpuThermalSettingsV1::default();
            v1.version = version;
            v1.count = 1;
            v1.sensor[0].controller = NVAPI_THERMAL_CONTROLLER_GPU_INTERNAL;
            v1.sensor[0].default_min_temp = 0;
            v1.sensor[0].default_max_temp = 105;
            v1.sensor[0].current_temp = if temp_c < 0 { 0 } else { temp_c as u32 };
            v1.sensor[0].target = NVAPI_THERMAL_TARGET_GPU;
            unsafe { core::ptr::write_unaligned(raw_ptr as *mut NvGpuThermalSettingsV1, v1) };
            NVAPI_OK
        }
        NV_GPU_THERMAL_SETTINGS_VER_2 => {
            let mut v2 = NvGpuThermalSettingsV2::default();
            v2.version = version;
            v2.count = 1;
            v2.sensor[0].controller = NVAPI_THERMAL_CONTROLLER_GPU_INTERNAL;
            v2.sensor[0].default_min_temp = 0;
            v2.sensor[0].default_max_temp = 105;
            v2.sensor[0].current_temp = temp_c;
            v2.sensor[0].target = NVAPI_THERMAL_TARGET_GPU;
            unsafe { core::ptr::write_unaligned(raw_ptr as *mut NvGpuThermalSettingsV2, v2) };
            NVAPI_OK
        }
        _ => NVAPI_INCOMPATIBLE_STRUCT_VERSION,
    }
}

/// Validates and fills `NV_GPU_DYNAMIC_PSTATES_INFO_EX` (V1).
pub fn fill_dynamic_pstates_info_ex(
    info: &mut NvGpuDynamicPstatesInfoEx,
    gpu_util: u32,
    mem_util: u32,
    vid_util: u32,
    bus_util: u32,
) -> i32 {
    if info.version != NV_GPU_DYNAMIC_PSTATES_INFO_EX_VER {
        return NVAPI_INCOMPATIBLE_STRUCT_VERSION;
    }
    info.flags = 1; // Dynamic P-states enabled
    for i in 0..NVAPI_MAX_GPU_UTILIZATIONS {
        info.utilization[i].b_is_present = 0;
        info.utilization[i].percentage = 0;
    }
    let vals = [gpu_util, mem_util, vid_util, bus_util];
    for (i, &v) in vals.iter().enumerate() {
        info.utilization[i].b_is_present = 1;
        info.utilization[i].percentage = if v > 100 { 100 } else { v };
    }
    NVAPI_OK
}
