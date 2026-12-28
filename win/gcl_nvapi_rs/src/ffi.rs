//! C-ABI FFI surface exported by `gcl_nvapi_rs.lib` for `gcl_nvapi.c`.

use core::ffi::c_void;

use crate::dispatch::dispatch_from_table;
use crate::format::{
    bytes_to_kb_u32, error_message, fill_dynamic_pstates_info_ex, fill_memory_info_ex,
    fill_memory_info_raw, fill_thermal_settings_raw, write_short_string,
};
use crate::gpu_info::{
    compute_core_count, decode_display_handle, decode_physical_handle, default_vbios_for_arch,
    encode_display_handle, encode_logical_handle, encode_physical_handle, pack_pci_identifiers,
    parse_pci_bus_id,
};
use crate::types::{
    GCL_NVAPI_BUILD_BRANCH, GCL_NVAPI_DRIVER_VERSION, GCL_NVAPI_INTERFACE_VERSION,
    NVAPI_INVALID_ARGUMENT, NVAPI_INVALID_HANDLE, NVAPI_OK, NVAPI_SHORT_STRING_MAX,
    NvGpuDynamicPstatesInfoEx, NvGpuMemoryInfoExV1,
};

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvapi_dispatch(
    id: u32,
    table: *const *const c_void,
    table_len: usize,
) -> *const c_void {
    if table.is_null() || table_len == 0 {
        return core::ptr::null();
    }
    let slice = unsafe { core::slice::from_raw_parts(table, table_len) };
    dispatch_from_table(id, slice)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvapi_error_message(status: i32, out_buf: *mut u8) -> i32 {
    if out_buf.is_null() {
        return NVAPI_INVALID_ARGUMENT;
    }
    let dst = unsafe { &mut *(out_buf as *mut [u8; NVAPI_SHORT_STRING_MAX]) };
    write_short_string(dst, error_message(status));
    NVAPI_OK
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvapi_interface_version(out_buf: *mut u8) -> i32 {
    if out_buf.is_null() {
        return NVAPI_INVALID_ARGUMENT;
    }
    let dst = unsafe { &mut *(out_buf as *mut [u8; NVAPI_SHORT_STRING_MAX]) };
    write_short_string(dst, GCL_NVAPI_INTERFACE_VERSION);
    NVAPI_OK
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvapi_driver_branch(out_ver: *mut u32, out_branch: *mut u8) -> i32 {
    if out_ver.is_null() || out_branch.is_null() {
        return NVAPI_INVALID_ARGUMENT;
    }
    unsafe { *out_ver = GCL_NVAPI_DRIVER_VERSION };
    let dst = unsafe { &mut *(out_branch as *mut [u8; NVAPI_SHORT_STRING_MAX]) };
    write_short_string(dst, GCL_NVAPI_BUILD_BRANCH);
    NVAPI_OK
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvapi_format_short_string(
    dst: *mut u8,
    src: *const u8,
    src_len: usize,
) -> i32 {
    if dst.is_null() || src.is_null() {
        return NVAPI_INVALID_ARGUMENT;
    }
    let out = unsafe { &mut *(dst as *mut [u8; NVAPI_SHORT_STRING_MAX]) };
    let input = unsafe { core::slice::from_raw_parts(src, src_len) };
    write_short_string(out, input);
    NVAPI_OK
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvapi_encode_phys_handle(idx: u32) -> usize {
    encode_physical_handle(idx as usize)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvapi_decode_phys_handle(
    handle: usize,
    count: u32,
    out_idx: *mut u32,
) -> i32 {
    if out_idx.is_null() {
        return NVAPI_INVALID_ARGUMENT;
    }
    match decode_physical_handle(handle, count as usize) {
        Some(idx) => {
            unsafe { *out_idx = idx as u32 };
            NVAPI_OK
        }
        None => NVAPI_INVALID_HANDLE,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvapi_encode_logic_handle(idx: u32) -> usize {
    encode_logical_handle(idx as usize)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvapi_encode_disp_handle(idx: u32) -> usize {
    encode_display_handle(idx as usize)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvapi_decode_disp_handle(
    handle: usize,
    count: u32,
    out_idx: *mut u32,
) -> i32 {
    if out_idx.is_null() {
        return NVAPI_INVALID_ARGUMENT;
    }
    match decode_display_handle(handle, count as usize) {
        Some(idx) => {
            unsafe { *out_idx = idx as u32 };
            NVAPI_OK
        }
        None => NVAPI_INVALID_HANDLE,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvapi_parse_pci_bus_id(
    s: *const u8,
    len: usize,
    out_domain: *mut u32,
    out_bus: *mut u32,
    out_slot: *mut u32,
) -> i32 {
    if s.is_null() || out_domain.is_null() || out_bus.is_null() || out_slot.is_null() {
        return NVAPI_INVALID_ARGUMENT;
    }
    let bytes = unsafe { core::slice::from_raw_parts(s, len) };
    match parse_pci_bus_id(bytes) {
        Some((d, b, sl, _fn)) => {
            unsafe {
                *out_domain = d;
                *out_bus = b;
                *out_slot = sl;
            }
            NVAPI_OK
        }
        None => NVAPI_INVALID_ARGUMENT,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvapi_pack_pci_ids(
    raw_dev_id: u32,
    raw_subsys_id: u32,
    raw_rev_id: u32,
    out_dev: *mut u32,
    out_subsys: *mut u32,
    out_rev: *mut u32,
    out_ext: *mut u32,
) -> i32 {
    if out_dev.is_null() || out_subsys.is_null() || out_rev.is_null() || out_ext.is_null() {
        return NVAPI_INVALID_ARGUMENT;
    }
    let (dev, subsys, rev, ext) = pack_pci_identifiers(raw_dev_id, raw_subsys_id, raw_rev_id);
    unsafe {
        *out_dev = dev;
        *out_subsys = subsys;
        *out_rev = rev;
        *out_ext = ext;
    }
    NVAPI_OK
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvapi_compute_core_count(cc_major: u32, cc_minor: u32, sm_count: u32) -> u32 {
    compute_core_count(cc_major, cc_minor, sm_count)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_nvapi_bytes_to_kb_u32(bytes: u64) -> u32 {
    bytes_to_kb_u32(bytes)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvapi_fill_memory_info(
    raw_ptr: *mut u8,
    total_bytes: u64,
    free_bytes: u64,
) -> i32 {
    unsafe { fill_memory_info_raw(raw_ptr, total_bytes, free_bytes) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvapi_fill_memory_info_ex(
    raw_ptr: *mut u8,
    total_bytes: u64,
    free_bytes: u64,
) -> i32 {
    if raw_ptr.is_null() {
        return NVAPI_INVALID_ARGUMENT;
    }
    let mut tmp = unsafe { core::ptr::read_unaligned(raw_ptr as *const NvGpuMemoryInfoExV1) };
    let rc = fill_memory_info_ex(&mut tmp, total_bytes, free_bytes);
    if rc == NVAPI_OK {
        unsafe { core::ptr::write_unaligned(raw_ptr as *mut NvGpuMemoryInfoExV1, tmp) };
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvapi_fill_thermal_settings(
    raw_ptr: *mut u8,
    sensor_index: u32,
    temp_c: i32,
) -> i32 {
    unsafe { fill_thermal_settings_raw(raw_ptr, sensor_index, temp_c) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvapi_fill_dynamic_pstates(
    raw_ptr: *mut u8,
    gpu_util: u32,
    mem_util: u32,
    vid_util: u32,
    bus_util: u32,
) -> i32 {
    if raw_ptr.is_null() {
        return NVAPI_INVALID_ARGUMENT;
    }
    let mut tmp = unsafe { core::ptr::read_unaligned(raw_ptr as *const NvGpuDynamicPstatesInfoEx) };
    let rc = fill_dynamic_pstates_info_ex(&mut tmp, gpu_util, mem_util, vid_util, bus_util);
    if rc == NVAPI_OK {
        unsafe { core::ptr::write_unaligned(raw_ptr as *mut NvGpuDynamicPstatesInfoEx, tmp) };
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_nvapi_default_vbios(
    cc_major: u32,
    cc_minor: u32,
    out_buf: *mut u8,
) -> i32 {
    if out_buf.is_null() {
        return NVAPI_INVALID_ARGUMENT;
    }
    let dst = unsafe { &mut *(out_buf as *mut [u8; NVAPI_SHORT_STRING_MAX]) };
    write_short_string(dst, default_vbios_for_arch(cc_major, cc_minor));
    NVAPI_OK
}
