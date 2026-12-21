//! Thin `extern "C"` FFI surface linked from `gcl_cuda_rs.lib` into `nvcuda.dll`.

use crate::cond_graph::{
    GCL_MAX_WHILE_ITERS, cond_stub_for_cc, handle_to_slab_offset, select_body, valid_cond_node,
    valid_handle_flags,
};

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_cond_valid_flags(flags: u32) -> i32 {
    i32::from(valid_handle_flags(flags))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_cond_valid_node(handle: u64, ctype: u32, size: u32) -> i32 {
    i32::from(valid_cond_node(handle, ctype, size))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_cond_handle_offset(handle: u64, slab_va: u64, out_off: *mut u32) -> i32 {
    if out_off.is_null() {
        return 0;
    }
    match handle_to_slab_offset(handle, slab_va) {
        Some(off) => {
            unsafe { *out_off = off as u32; }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_cond_select_body(ctype: u32, size: u32, val: u32) -> u32 {
    select_body(ctype, size, val).unwrap_or(u32::MAX)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_cond_max_while_iters() -> u32 {
    GCL_MAX_WHILE_ITERS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_cond_stub(
    cc_major: i32,
    cc_minor: i32,
    out_ptr: *mut *const u8,
    out_len: *mut u32,
) -> i32 {
    if out_ptr.is_null() || out_len.is_null() {
        return 0;
    }
    match cond_stub_for_cc(cc_major, cc_minor) {
        Some(s) => {
            unsafe {
                *out_ptr = s.as_ptr();
                *out_len = s.len() as u32;
            }
            1
        }
        None => 0,
    }
}