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
    apply_qmd_prefetch, calc_smem_target_cfg, max_smem_bytes_for_boot0, pack_launch_regs,
    sass_version_for_boot0,
    smem_cfg_for_bytes,
};
use crate::fatbin::{
    Elf64SectionInfo, FatbinHeader, FatbinRecordInfo, detect_fatbin_format,
    find_elf64_section_by_name, fnv1a64_cstr, fnv1a64_seeded, parse_fatbin_header,
    probe_lazy_fatbin, read_wrapper_target_ptr, select_best_cubin,
};
use crate::graph_dag::{
    DagNodeDesc, DagScheduleStats, pack_dag_desc, schedule_dag_run, unpack_dag_desc,
    validate_dag_desc, validate_dag_raw,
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

// --- fatbin / fnv1a64 / elf64 FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_fatbin_detect(data: *const u8, len: usize) -> u32 {
    let Some(bytes) = (unsafe { slice_from_raw(data, len) }) else {
        return 0;
    };
    detect_fatbin_format(bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_fatbin_wrapper_target(
    data: *const u8,
    len: usize,
    out_ptr: *mut u64,
) -> i32 {
    if out_ptr.is_null() || !out_ptr.is_aligned() {
        return 0;
    }
    let Some(bytes) = (unsafe { slice_from_raw(data, len) }) else {
        return 0;
    };
    match read_wrapper_target_ptr(bytes) {
        Some(ptr_val) => {
            unsafe {
                *out_ptr = ptr_val;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_fatbin_parse_header(
    data: *const u8,
    len: usize,
    out_hdr: *mut FatbinHeader,
) -> i32 {
    if out_hdr.is_null() || !out_hdr.is_aligned() {
        return 0;
    }
    let Some(bytes) = (unsafe { slice_from_raw(data, len) }) else {
        return 0;
    };
    match parse_fatbin_header(bytes) {
        Some(hdr) => {
            unsafe {
                *out_hdr = hdr;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_fatbin_select_cubin(
    data: *const u8,
    len: usize,
    max_arch: u32,
    out_rec: *mut FatbinRecordInfo,
) -> i32 {
    if out_rec.is_null() || !out_rec.is_aligned() {
        return 0;
    }
    let Some(bytes) = (unsafe { slice_from_raw(data, len) }) else {
        return 0;
    };
    match select_best_cubin(bytes, max_arch) {
        Some(rec) => {
            unsafe {
                *out_rec = rec;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_fatbin_probe_lazy(
    data: *const u8,
    len: usize,
    max_arch: u32,
    out_rec: *mut FatbinRecordInfo,
) -> i32 {
    if out_rec.is_null() || !out_rec.is_aligned() {
        return 0;
    }
    let Some(bytes) = (unsafe { slice_from_raw(data, len) }) else {
        return 0;
    };
    match probe_lazy_fatbin(bytes, max_arch) {
        Some(rec) => {
            unsafe {
                *out_rec = rec;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_fatbin_fnv1a64(data: *const u8, len: usize, seed: u64) -> u64 {
    let Some(bytes) = (unsafe { slice_from_raw(data, len) }) else {
        return 0;
    };
    fnv1a64_seeded(bytes, seed)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_fatbin_fnv1a64_cstr(data: *const u8, max_len: usize) -> u64 {
    let Some(bytes) = (unsafe { slice_from_raw(data, max_len) }) else {
        return 0;
    };
    fnv1a64_cstr(bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_elf64_find_section(
    elf: *const u8,
    elf_len: usize,
    name: *const u8,
    name_len: usize,
    out_info: *mut Elf64SectionInfo,
) -> i32 {
    if out_info.is_null() || !out_info.is_aligned() {
        return 0;
    }
    let Some(elf_bytes) = (unsafe { slice_from_raw(elf, elf_len) }) else {
        return 0;
    };
    let Some(name_bytes) = (unsafe { slice_from_raw(name, name_len) }) else {
        return 0;
    };
    match find_elf64_section_by_name(elf_bytes, name_bytes) {
        Some(info) => {
            unsafe {
                *out_info = info;
            }
            1
        }
        None => 0,
    }
}

// --- graph_dag FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_dag_pack(desc: *const DagNodeDesc, out_raw: *mut u64) -> i32 {
    if desc.is_null() || !desc.is_aligned() || out_raw.is_null() || !out_raw.is_aligned() {
        return 0;
    }
    let d = unsafe { &*desc };
    match pack_dag_desc(d) {
        Some(raw) => {
            unsafe {
                *out_raw = raw;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_dag_unpack(raw: u64, out_desc: *mut DagNodeDesc) -> i32 {
    if out_desc.is_null() || !out_desc.is_aligned() {
        return 0;
    }
    match unpack_dag_desc(raw) {
        Some(d) => {
            unsafe {
                *out_desc = d;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_dag_validate(desc: *const DagNodeDesc) -> i32 {
    if desc.is_null() || !desc.is_aligned() {
        return 0;
    }
    i32::from(validate_dag_desc(unsafe { &*desc }))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_dag_validate_raw(raw: u64) -> i32 {
    i32::from(validate_dag_raw(raw))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_dag_schedule_run(
    streams: *const u8,
    max_xdep: *const i32,
    out_descs: *mut u64,
    run_len: usize,
    base_off: u32,
    dep_join: i32,
    out_stats: *mut DagScheduleStats,
) -> i32 {
    if out_stats.is_null() || !out_stats.is_aligned() {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(streams, run_len) }) else {
        return 0;
    };
    let Some(xd) = (unsafe { slice_from_raw(max_xdep, run_len) }) else {
        return 0;
    };
    let Some(out) = (unsafe { slice_from_raw_mut(out_descs, run_len) }) else {
        return 0;
    };
    match schedule_dag_run(s, xd, out, base_off, dep_join != 0) {
        Some(st) => {
            unsafe {
                *out_stats = st;
            }
            1
        }
        None => 0,
    }
}

// --- lz4 + qmd pack_launch_regs FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_lz4_decompress(
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_len: usize,
) -> i32 {
    let Some(s) = (unsafe { slice_from_raw(src, src_len) }) else { return -1; };
    let Some(d) = (unsafe { slice_from_raw_mut(dst, dst_len) }) else { return -1; };
    crate::lz4::decompress_block(s, d)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_qmd_pack_launch_regs(
    regs: u32,
    barriers: u32,
    smem_carveout: i32,
    max_smem: u32,
    smem_bytes: u32,
) -> u32 {
    pack_launch_regs(regs, barriers, smem_carveout, max_smem, smem_bytes)
}

// --- um_qmd / bloom / peer_chunk FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_um_cb0_fill(
    cb_bytes: *mut u8,
    cb_len: usize,
    block: *const u32,
    grid: *const u32,
    va_cb: u64,
    params: *const u8,
    param_bytes: usize,
) -> i32 {
    let Some(cb) = (unsafe { slice_from_raw_mut(cb_bytes, cb_len) }) else { return 0; };
    let Some(bs) = (unsafe { slice_from_raw(block, 3) }) else { return 0; };
    let Some(gs) = (unsafe { slice_from_raw(grid, 3) }) else { return 0; };
    let ps = if param_bytes == 0 {
        &[]
    } else {
        let Some(p) = (unsafe { slice_from_raw(params, param_bytes) }) else { return 0; };
        p
    };
    i32::from(crate::um_qmd::fill_um_cb0(
        cb,
        [bs[0], bs[1], bs[2]],
        [gs[0], gs[1], gs[2]],
        va_cb,
        ps,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_um_qmd_build_node(
    qmd: *mut u32,
    qmd_words: usize,
    spec: *const crate::um_qmd::UmQmdNodeSpec,
) -> i32 {
    if qmd_words < 64 || spec.is_null() || !spec.is_aligned() {
        return 0;
    }
    let Some(slice) = (unsafe { slice_from_raw_mut(qmd, 64) }) else { return 0; };
    let Ok(arr): Result<&mut [u32; 64], _> = slice.try_into() else { return 0; };
    crate::um_qmd::build_um_qmd_node(arr, unsafe { &*spec });
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_bloom_add(bloom: *mut u64, h: u64) {
    let Some(b) = (unsafe { slice_from_raw_mut(bloom, 2) }) else { return; };
    let Ok(arr): Result<&mut [u64; 2], _> = b.try_into() else { return; };
    crate::um_qmd::bloom_add(arr, h);
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_bloom_may_have(bloom: *const u64, h: u64) -> i32 {
    let Some(b) = (unsafe { slice_from_raw(bloom, 2) }) else { return 0; };
    let Ok(arr): Result<&[u64; 2], _> = b.try_into() else { return 0; };
    i32::from(crate::um_qmd::bloom_may_have(arr, h))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_peer_chunk(
    remaining: usize,
    stride: usize,
    pinned: i32,
    max_chunk: usize,
) -> usize {
    crate::um_qmd::peer_chunk(remaining, stride, pinned != 0, max_chunk)
}
