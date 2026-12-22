//! Thin `extern "C"` FFI surface linked from `gcl_cuda_rs.lib` into `nvcuda.dll`.

use core::mem::size_of;
use core::slice;

use crate::cond_graph::{
    GCL_MAX_WHILE_ITERS, cond_stub_for_cc, handle_to_slab_offset, select_body, valid_cond_node,
    valid_handle_flags,
};
use crate::elf_info::{
    GclElfInfoSummary, GclKernelParam, apply_nv_info_mod, compute_lmem_bytes, parse_nv_info_fn,
};
use crate::pushbuf::{
    emit_pcas2_launch, emit_sem_execute, emit_w32_batch, gpfifo_entry, method_hdr,
};
use crate::qmd_v3::{
    apply_qmd_prefetch, calc_smem_target_cfg, max_smem_bytes_for_boot0, sass_version_for_boot0,
    smem_cfg_for_bytes,
};

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> Option<&'a [T]> {
    if len == 0 {
        return Some(&[]);
    }
    if ptr.is_null() || !ptr.is_aligned() || len > (isize::MAX as usize) / size_of::<T>() {
        return None;
    }
    Some(unsafe { slice::from_raw_parts(ptr, len) })
}

#[inline]
unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> Option<&'a mut [T]> {
    if len == 0 {
        return Some(&mut []);
    }
    if ptr.is_null() || !ptr.is_aligned() || len > (isize::MAX as usize) / size_of::<T>() {
        return None;
    }
    Some(unsafe { slice::from_raw_parts_mut(ptr, len) })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_cond_valid_flags(flags: u32) -> i32 {
    i32::from(valid_handle_flags(flags))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_cond_valid_node(handle: u64, ctype: u32, size: u32) -> i32 {
    i32::from(valid_cond_node(handle, ctype, size))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_cond_handle_offset(
    handle: u64,
    slab_va: u64,
    out_off: *mut u32,
) -> i32 {
    if out_off.is_null() || !out_off.is_aligned() {
        return 0;
    }
    match handle_to_slab_offset(handle, slab_va) {
        Some(off) => {
            unsafe {
                *out_off = off as u32;
            }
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
    if out_ptr.is_null() || out_len.is_null() || !out_ptr.is_aligned() || !out_len.is_aligned() {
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

// --- elf_info FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_elf_info_parse_fn(
    data: *const u8,
    len: usize,
    local_sz: u32,
    out_params: *mut GclKernelParam,
    max_params: u32,
    out_summary: *mut GclElfInfoSummary,
) -> i32 {
    if out_summary.is_null() || !out_summary.is_aligned() {
        return 0;
    }
    let Some(info) = (unsafe { slice_from_raw(data, len) }) else {
        return 0;
    };
    let Some(params) = (unsafe { slice_from_raw_mut(out_params, max_params as usize) }) else {
        return 0;
    };
    let summary = parse_nv_info_fn(info, local_sz, params);
    unsafe {
        *out_summary = summary;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_elf_info_apply_mod(
    nv_info_data: *const u8,
    nv_info_len: usize,
    symtab_data: *const u8,
    symtab_len: usize,
    sym_entsize: usize,
    target_shndx: u16,
    local_sz: u32,
    summary: *mut GclElfInfoSummary,
) -> i32 {
    if summary.is_null() || !summary.is_aligned() {
        return 0;
    }
    let Some(nv_info) = (unsafe { slice_from_raw(nv_info_data, nv_info_len) }) else {
        return 0;
    };
    let Some(symtab) = (unsafe { slice_from_raw(symtab_data, symtab_len) }) else {
        return 0;
    };
    unsafe {
        apply_nv_info_mod(
            nv_info,
            symtab,
            sym_entsize,
            target_shndx,
            local_sz,
            &mut *summary,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_elf_info_compute_lmem(
    local_sz: u32,
    frame_sz: u32,
    stack_sz: u32,
    max_stack_sz: u32,
    crs_sz: u32,
) -> u32 {
    compute_lmem_bytes(local_sz, frame_sz, stack_sz, max_stack_sz, crs_sz)
}

// --- qmd_v3 FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_qmd_apply_prefetch(
    qmd: *mut u32,
    qmd_words: usize,
    code_va: u64,
    code_bytes: u32,
) -> i32 {
    if qmd_words < 64 {
        return 0;
    }
    let Some(slice) = (unsafe { slice_from_raw_mut(qmd, 64) }) else {
        return 0;
    };
    let Ok(arr): Result<&mut [u32; 64], _> = slice.try_into() else {
        return 0;
    };
    apply_qmd_prefetch(arr, code_va, code_bytes);
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_qmd_smem_cfg_for_bytes(bytes: u32) -> u32 {
    smem_cfg_for_bytes(bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_qmd_max_smem_bytes_for_boot0(boot0: u32) -> u32 {
    max_smem_bytes_for_boot0(boot0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_qmd_sass_version_for_boot0(boot0: u32) -> u32 {
    sass_version_for_boot0(boot0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_qmd_calc_smem_target_cfg(
    boot0: u32,
    smem_aligned: u32,
    regs: u32,
    bx: u32,
    by: u32,
    bz: u32,
    carve_hint: u32,
) -> u32 {
    calc_smem_target_cfg(boot0, smem_aligned, regs, bx, by, bz, carve_hint)
}

// --- pushbuf FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_pb_method_hdr(
    subch: u32,
    inc: u32,
    count: u32,
    byte_off: u32,
) -> u32 {
    method_hdr(subch, inc, count, byte_off)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_pb_gpfifo_entry(va: u64, words: u32) -> u64 {
    gpfifo_entry(va, words)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_pb_emit_sem_execute(
    out: *mut u32,
    out_cap: usize,
    va: u64,
    payload: u32,
    flags: u32,
) -> usize {
    let Some(buf) = (unsafe { slice_from_raw_mut(out, out_cap) }) else {
        return 0;
    };
    emit_sem_execute(buf, va, payload, flags).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_pb_emit_w32_batch(
    out: *mut u32,
    out_cap: usize,
    vas: *const u64,
    vals: *const u32,
    count: usize,
    flags: u32,
    fence_va: u64,
    fence_tag: u32,
) -> usize {
    let Some(buf) = (unsafe { slice_from_raw_mut(out, out_cap) }) else {
        return 0;
    };
    let Some(va_slice) = (unsafe { slice_from_raw(vas, count) }) else {
        return 0;
    };
    let Some(val_slice) = (unsafe { slice_from_raw(vals, count) }) else {
        return 0;
    };
    emit_w32_batch(buf, va_slice, val_slice, flags, fence_va, fence_tag).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_pb_emit_pcas2_launch(
    out: *mut u32,
    out_cap: usize,
    qmd_va: u64,
    sem_va: u64,
    tag: u32,
    flags: u32,
) -> usize {
    let Some(buf) = (unsafe { slice_from_raw_mut(out, out_cap) }) else {
        return 0;
    };
    emit_pcas2_launch(buf, qmd_va, sem_va, tag, flags).unwrap_or(0)
}
