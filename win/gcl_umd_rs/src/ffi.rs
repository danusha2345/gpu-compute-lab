use crate::adapter::{GclUmdAdapterCaps, close_adapter, open_adapter, query_adapter_caps};
use crate::escape::{
    GclUmdEscapeHeader, decode_escape_header, encode_escape_packet, escape_packet_min_sizes,
};
use crate::resource::{GclUmdResourceDesc, GclUmdResourceLayout, plan_resource};
use crate::swapchain::{GclUmdSwapchainDesc, GclUmdSwapchainPlan, plan_swapchain};
use crate::{GCL_UMD_ERR_NULL, GCL_UMD_ERR_UNSUPPORTED, GCL_UMD_OK};

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_umd_rs_open_adapter(
    api_version: u32,
    vendor_id: u32,
    device_id: u32,
    vram_gib: u32,
    out_handle: *mut u64,
    out_caps: *mut GclUmdAdapterCaps,
) -> u32 {
    if out_handle.is_null() {
        return GCL_UMD_ERR_NULL;
    }
    let mut handle = 0u64;
    let mut caps = GclUmdAdapterCaps::zeroed();
    let rc = open_adapter(
        api_version,
        vendor_id,
        device_id,
        vram_gib,
        &mut handle,
        &mut caps,
    );
    if rc == GCL_UMD_OK {
        unsafe {
            *out_handle = handle;
            if !out_caps.is_null() {
                *out_caps = caps;
            }
        }
    }
    rc
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_umd_rs_close_adapter(handle: u64) -> u32 {
    close_adapter(handle)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_umd_rs_query_adapter_caps(
    handle: u64,
    out_caps: *mut GclUmdAdapterCaps,
) -> u32 {
    if out_caps.is_null() {
        return GCL_UMD_ERR_NULL;
    }
    let mut caps = GclUmdAdapterCaps::zeroed();
    let rc = query_adapter_caps(handle, &mut caps);
    if rc == GCL_UMD_OK {
        unsafe {
            *out_caps = caps;
        }
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_umd_rs_plan_resource(
    desc: *const GclUmdResourceDesc,
    out_layout: *mut GclUmdResourceLayout,
) -> u32 {
    if desc.is_null() || out_layout.is_null() {
        return GCL_UMD_ERR_NULL;
    }
    let d = unsafe { *desc };
    match plan_resource(&d) {
        Ok(layout) => {
            unsafe {
                *out_layout = layout;
            }
            GCL_UMD_OK
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_umd_rs_plan_swapchain(
    desc: *const GclUmdSwapchainDesc,
    out_plan: *mut GclUmdSwapchainPlan,
) -> u32 {
    if desc.is_null() || out_plan.is_null() {
        return GCL_UMD_ERR_NULL;
    }
    let d = unsafe { *desc };
    match plan_swapchain(&d) {
        Ok(plan) => {
            unsafe {
                *out_plan = plan;
            }
            GCL_UMD_OK
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_umd_rs_build_escape_packet(
    opcode: u32,
    arg0: u32,
    payload_ptr: *const u8,
    payload_len: u32,
    out_buf: *mut u8,
    out_cap: u32,
    out_written: *mut u32,
) -> u32 {
    if out_buf.is_null() || out_written.is_null() {
        return GCL_UMD_ERR_NULL;
    }
    if payload_len > 0 && payload_ptr.is_null() {
        return GCL_UMD_ERR_NULL;
    }
    let payload = if payload_len == 0 {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(payload_ptr, payload_len as usize) }
    };
    let buf = unsafe { core::slice::from_raw_parts_mut(out_buf, out_cap as usize) };
    let mut written = 0u32;
    let rc = encode_escape_packet(opcode, arg0, payload, buf, &mut written);
    if rc == GCL_UMD_OK {
        unsafe {
            *out_written = written;
        }
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_umd_rs_decode_escape_header(
    buf_ptr: *const u8,
    buf_len: u32,
    out_hdr: *mut GclUmdEscapeHeader,
) -> u32 {
    if buf_ptr.is_null() || out_hdr.is_null() {
        return GCL_UMD_ERR_NULL;
    }
    let buf = unsafe { core::slice::from_raw_parts(buf_ptr, buf_len as usize) };
    let mut hdr = GclUmdEscapeHeader::zeroed();
    let rc = decode_escape_header(buf, &mut hdr);
    if rc == GCL_UMD_OK {
        unsafe {
            *out_hdr = hdr;
        }
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_umd_rs_escape_min_sizes(
    opcode: u32,
    out_min_in: *mut u32,
    out_min_out: *mut u32,
) -> u32 {
    if out_min_in.is_null() || out_min_out.is_null() {
        return GCL_UMD_ERR_NULL;
    }
    match escape_packet_min_sizes(opcode) {
        Some((min_in, min_out)) => {
            unsafe {
                *out_min_in = min_in;
                *out_min_out = min_out;
            }
            GCL_UMD_OK
        }
        None => GCL_UMD_ERR_UNSUPPORTED,
    }
}
