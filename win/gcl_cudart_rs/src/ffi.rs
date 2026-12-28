//! C FFI surface for `gcl_cudart_win.c`.

use core::ffi::c_char;

use crate::device_prop::{
    CudaDevicePropMin, GclDevAttrInfo, GclDevPropInput, device_get_attribute, fill_device_prop,
    sanitize_hw_topology,
};
use crate::errors::{cu_result_to_cuda_error, error_name_cstr, error_string_cstr};
use crate::launch::{
    GclLaunchHeader, cur_max_arch, next_prog_slot_id, occupancy_max_active_blocks_per_sm,
    prepare_launch_header, validate_launch_dims,
};
use crate::memcpy::{
    P2pStagingPlan, align_host_alloc_size, is_valid_memcpy_kind, memset_d2d_next_step,
    memset_d2d_seed_size, next_xfer_chunk, plan_p2p_staging, route_memcpy,
};
use crate::runtime::{
    CUDA_DRIVER_VERSION, CUDA_RUNTIME_VERSION, GclWinBuf, check_peer_access, event_elapsed_ms,
    fatbin_checked_span, find_buf_any, find_buf_on_dev, validate_peer_toggle,
};

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_cu_result_to_cuda_error(cu_res: i32) -> i32 {
    cu_result_to_cuda_error(cu_res)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_get_error_name(err: i32) -> *const c_char {
    error_name_cstr(err).as_ptr() as *const c_char
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_get_error_string(err: i32) -> *const c_char {
    error_string_cstr(err).as_ptr() as *const c_char
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_runtime_version() -> i32 {
    CUDA_RUNTIME_VERSION
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_driver_version() -> i32 {
    CUDA_DRIVER_VERSION
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cudart_rs_sanitize_hw_topology(
    sm_count: *mut i32,
    l2_bytes: *mut i32,
    bus_width: *mut i32,
) {
    if sm_count.is_null() || l2_bytes.is_null() || bus_width.is_null() {
        return;
    }
    unsafe {
        sanitize_hw_topology(&mut *sm_count, &mut *l2_bytes, &mut *bus_width);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cudart_rs_fill_device_prop(
    out: *mut CudaDevicePropMin,
    dev_name: *const u8,
    dev_name_cap: usize,
    inp: *const GclDevPropInput,
) -> i32 {
    if out.is_null() || inp.is_null() {
        return 0;
    }
    let name_slice = if dev_name.is_null() || dev_name_cap == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(dev_name, dev_name_cap) }
    };
    unsafe {
        fill_device_prop(&mut *out, name_slice, &*inp);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cudart_rs_device_get_attribute(
    info: *const GclDevAttrInfo,
    attr: i32,
) -> i32 {
    if info.is_null() {
        return 0;
    }
    unsafe { device_get_attribute(&*info, attr) }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_is_valid_memcpy_kind(kind: i32) -> i32 {
    if is_valid_memcpy_kind(kind) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_route_memcpy(
    kind: i32,
    dst_is_dev: i32,
    src_is_dev: i32,
    hw_ready: i32,
) -> i32 {
    route_memcpy(kind, dst_is_dev != 0, src_is_dev != 0, hw_ready != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_next_xfer_chunk(remaining: usize) -> usize {
    next_xfer_chunk(remaining)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_align_host_alloc_size(size: usize) -> usize {
    align_host_alloc_size(size)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cudart_rs_plan_p2p_staging(
    count: usize,
    out: *mut P2pStagingPlan,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe {
        *out = plan_p2p_staging(count);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_memset_d2d_seed_size(count: usize, hw_ready: i32) -> usize {
    memset_d2d_seed_size(count, hw_ready != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_memset_d2d_next_step(count: usize, filled: usize) -> usize {
    memset_d2d_next_step(count, filled)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_cur_max_arch(cc_major: i32, cc_minor: i32) -> u32 {
    cur_max_arch(cc_major, cc_minor)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_next_prog_slot_id(next_slot: u32) -> u32 {
    next_prog_slot_id(next_slot)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_validate_launch_dims(
    gx: u32,
    gy: u32,
    gz: u32,
    bx: u32,
    by: u32,
    bz: u32,
) -> i32 {
    if validate_launch_dims([gx, gy, gz], [bx, by, bz]) {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cudart_rs_prepare_launch_header(
    out: *mut GclLaunchHeader,
    gx: u32,
    gy: u32,
    gz: u32,
    bx: u32,
    by: u32,
    bz: u32,
    dynamic_shmem: usize,
    kern_shmem: u32,
    regs: u32,
    lmem_bytes: u32,
    prog_id: u32,
    param_bytes: u32,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    let ok = unsafe {
        prepare_launch_header(
            &mut *out,
            [gx, gy, gz],
            [bx, by, bz],
            dynamic_shmem,
            kern_shmem,
            regs,
            lmem_bytes,
            prog_id,
            param_bytes,
        )
    };
    if ok { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_occupancy_max_active_blocks_per_sm(
    cc_major: i32,
    cc_minor: i32,
    block_size: i32,
    dynamic_smem_bytes: usize,
    static_smem_bytes: usize,
    regs_per_thread: i32,
) -> i32 {
    occupancy_max_active_blocks_per_sm(
        cc_major,
        cc_minor,
        block_size,
        dynamic_smem_bytes,
        static_smem_bytes,
        regs_per_thread,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cudart_rs_find_buf_on_dev(
    bufs: *const GclWinBuf,
    nbufs: usize,
    addr: u64,
    dev: i32,
    out_off: *mut u64,
) -> i32 {
    if bufs.is_null() || nbufs == 0 {
        return -1;
    }
    let slice = unsafe { core::slice::from_raw_parts(bufs, nbufs) };
    match find_buf_on_dev(slice, addr, dev) {
        Some((idx, off)) => {
            if !out_off.is_null() {
                unsafe { *out_off = off };
            }
            idx as i32
        }
        None => -1,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cudart_rs_find_buf_any(
    bufs: *const GclWinBuf,
    nbufs: usize,
    addr: u64,
    cur_dev: i32,
    ndevs: i32,
    out_off: *mut u64,
) -> i32 {
    if bufs.is_null() || nbufs == 0 {
        return -1;
    }
    let slice = unsafe { core::slice::from_raw_parts(bufs, nbufs) };
    match find_buf_any(slice, addr, cur_dev, ndevs) {
        Some((idx, off)) => {
            if !out_off.is_null() {
                unsafe { *out_off = off };
            }
            idx as i32
        }
        None => -1,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cudart_rs_event_elapsed_ms(
    start_ts: i64,
    start_recorded: i32,
    end_ts: i64,
    end_recorded: i32,
    freq: i64,
    out_ms: *mut f32,
) -> i32 {
    if out_ms.is_null() {
        return 0;
    }
    match event_elapsed_ms(start_ts, start_recorded != 0, end_ts, end_recorded != 0, freq) {
        Some(ms) => {
            unsafe { *out_ms = ms };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cudart_rs_check_peer_access(
    device: i32,
    peer_device: i32,
    ndevs: i32,
    out_can_access: *mut i32,
) -> i32 {
    if out_can_access.is_null() {
        return crate::errors::CUDA_ERROR_INVALID_VALUE;
    }
    let (rc, can) = check_peer_access(device, peer_device, ndevs);
    if rc == crate::errors::CUDA_SUCCESS {
        unsafe { *out_can_access = can };
    }
    rc
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cudart_rs_validate_peer_toggle(
    cur_dev: i32,
    peer_device: i32,
    ndevs: i32,
    disallow_self: i32,
) -> i32 {
    validate_peer_toggle(cur_dev, peer_device, ndevs, disallow_self != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cudart_rs_fatbin_checked_span(fb: *const u8) -> usize {
    if fb.is_null() {
        return 0;
    }
    let hdr = unsafe { core::slice::from_raw_parts(fb, 16) };
    fatbin_checked_span(hdr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::{CUDA_ERROR_INVALID_VALUE, CUDA_SUCCESS};

    #[test]
    fn ffi_null_pointer_guards() {
        unsafe {
            assert_eq!(
                gcl_cudart_rs_fill_device_prop(
                    core::ptr::null_mut(),
                    core::ptr::null(),
                    0,
                    core::ptr::null()
                ),
                0
            );
            assert_eq!(gcl_cudart_rs_device_get_attribute(core::ptr::null(), 1), 0);
            assert_eq!(gcl_cudart_rs_plan_p2p_staging(1024, core::ptr::null_mut()), 0);
            assert_eq!(
                gcl_cudart_rs_prepare_launch_header(
                    core::ptr::null_mut(),
                    1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 0
                ),
                0
            );
            assert_eq!(
                gcl_cudart_rs_find_buf_on_dev(core::ptr::null(), 0, 0, 0, core::ptr::null_mut()),
                -1
            );
            assert_eq!(
                gcl_cudart_rs_find_buf_any(core::ptr::null(), 0, 0, 0, 0, core::ptr::null_mut()),
                -1
            );
            assert_eq!(
                gcl_cudart_rs_event_elapsed_ms(0, 1, 10, 1, 1000, core::ptr::null_mut()),
                0
            );
            assert_eq!(
                gcl_cudart_rs_check_peer_access(0, 1, 2, core::ptr::null_mut()),
                CUDA_ERROR_INVALID_VALUE
            );
            assert_eq!(gcl_cudart_rs_fatbin_checked_span(core::ptr::null()), 0);
        }
        assert_eq!(gcl_cudart_rs_runtime_version(), CUDA_RUNTIME_VERSION);
        assert_eq!(gcl_cudart_rs_driver_version(), CUDA_DRIVER_VERSION);
        assert_eq!(gcl_cudart_rs_cu_result_to_cuda_error(0), CUDA_SUCCESS);
    }
}
