//! Thin `extern "C"` FFI surface linked from `gcl_cuda_rs.lib` into `nvcuda.dll`.

use core::mem::size_of;
use core::slice;

use crate::cond_graph::{
    GCL_MAX_WHILE_ITERS, cond_stub_for_cc, handle_to_slab_offset, select_body, valid_cond_node,
    valid_handle_flags,
};
use crate::elf_fatbin::{
    GclElfConstBankMeta, GclElfIndexSummary, GclElfKernelEntry, GclElfKernelMeta,
    GclFatbinProbeOut, GclShEnt, elf64_enum_kernels, elf64_extract_const_bank,
    elf64_extract_kernel_meta, elf64_index_sections, fatbin_decompress_lz4_elf,
    fatbin_probe_container, fatbin_select_cubin_v1v2,
};
use crate::elf_info::{
    GclElfInfoSummary, GclKernelParam, apply_nv_info_mod, compute_lmem_bytes, elf64_image_extent,
    parse_nv_info_fn, parse_nv_info_param_cbank_off, patch_cb4_relocs,
};
use crate::pushbuf::{
    emit_pcas2_launch, emit_sem_execute, emit_w32_batch, emit_wfi, gpfifo_entry, method_hdr,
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
use crate::graph_store::{
    GclAuxClonePlan, GclAuxReleasePlan, GclCaptureModePlan, GclGraphExecUpdateInput,
    GclGraphExecUpdatePlan, GclSlotAllocPlan, plan_alloc_slot, plan_aux_release,
    plan_clone_aux_flags, plan_graph_exec_update, validate_capture_mode,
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
pub extern "C" fn gcl_cuda_rs_elf_info_param_cbank_off(data: *const u8, len: usize) -> u32 {
    let Some(info) = (unsafe { slice_from_raw(data, len) }) else {
        return 0x160;
    };
    parse_nv_info_param_cbank_off(info)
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

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_elf64_image_extent(cubin: *const u8, max_len: usize) -> usize {
    let Some(bytes) = (unsafe { slice_from_raw(cubin, max_len) }) else {
        return 0;
    };
    elf64_image_extent(bytes)
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_patch_cb4_relocs(
    rel_bytes: *const u8,
    rel_len: usize,
    entsize: usize,
    is_rela: i32,
    symtab: *const u8,
    symtab_len: usize,
    sym_entsize: usize,
    strtab: *const u8,
    strtab_len: usize,
    cb4: *mut u8,
    cb4_len: usize,
    resolve_cb: Option<GclSymResolveFn>,
    ud: *mut core::ffi::c_void,
) -> u32 {
    let Some(cb) = resolve_cb else {
        return 0;
    };
    let Some(rel_slice) = (unsafe { slice_from_raw(rel_bytes, rel_len) }) else {
        return 0;
    };
    let Some(sym_slice) = (unsafe { slice_from_raw(symtab, symtab_len) }) else {
        return 0;
    };
    let Some(str_slice) = (unsafe { slice_from_raw(strtab, strtab_len) }) else {
        return 0;
    };
    let Some(cb4_slice) = (unsafe { slice_from_raw_mut(cb4, cb4_len) }) else {
        return 0;
    };
    patch_cb4_relocs(
        rel_slice,
        entsize,
        is_rela != 0,
        sym_slice,
        sym_entsize,
        str_slice,
        cb4_slice,
        |st_name, _name| {
            let va = unsafe { cb(ud, str_slice.as_ptr().add(st_name)) };
            if va != 0 { Some(va) } else { None }
        },
    )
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

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_translate_uva_host_params(
    params: *mut u8,
    param_bytes: usize,
    kparams: *const GclKernelParam,
    nparams: u32,
    pins: *const crate::um_qmd::GclUvaPin,
    pin_len: usize,
    dev: i32,
    host_lo: u64,
    host_hi: u64,
) -> i32 {
    if pin_len == 0 || param_bytes < 8 || host_lo >= host_hi {
        return 0;
    }
    let Some(p_slice) = (unsafe { slice_from_raw_mut(params, param_bytes) }) else {
        return 0;
    };
    let Some(pin_slice) = (unsafe { slice_from_raw(pins, pin_len) }) else {
        return 0;
    };
    let kp_slice = if nparams == 0 || kparams.is_null() {
        &[]
    } else {
        let Some(k) = (unsafe { slice_from_raw(kparams, nparams as usize) }) else {
            return 0;
        };
        k
    };
    crate::um_qmd::translate_uva_host_params(p_slice, kp_slice, pin_slice, dev, host_lo, host_hi)
}

// --- dev_arch FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_arch_profile_for_boot0(
    boot0: u32,
    out_prof: *mut crate::dev_arch::ArchProfile,
) -> i32 {
    if out_prof.is_null() || !out_prof.is_aligned() {
        return 0;
    }
    unsafe { out_prof.write(crate::dev_arch::arch_profile_for_boot0(boot0)); }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_format_gpu_name(
    vid: u16,
    did: u16,
    out_buf: *mut u8,
    out_cap: usize,
    out_clk_khz: *mut i32,
    out_mclk_khz: *mut i32,
) -> i32 {
    let Some(buf) = (unsafe { slice_from_raw_mut(out_buf, out_cap) }) else { return 0; };
    let (clk, mclk) = crate::dev_arch::format_gpu_name(vid, did, buf);
    if !out_clk_khz.is_null() && out_clk_khz.is_aligned() {
        unsafe { out_clk_khz.write(clk); }
    }
    if !out_mclk_khz.is_null() && out_mclk_khz.is_aligned() {
        unsafe { out_mclk_khz.write(mclk); }
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_format_pci_bus_id(
    bdf: u32,
    out_buf: *mut u8,
    out_cap: usize,
) -> i32 {
    let Some(buf) = (unsafe { slice_from_raw_mut(out_buf, out_cap) }) else { return 0; };
    if buf.is_empty() { return 0; }
    crate::dev_arch::format_pci_bus_id(bdf, buf);
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_device_get_attribute(
    info: *const crate::dev_arch::DeviceAttrInfo,
    attrib: i32,
) -> i32 {
    if info.is_null() || !info.is_aligned() {
        return 0;
    }
    crate::dev_arch::device_get_attribute(unsafe { &*info }, attrib)
}

// --- tex_desc FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_tex_map_format(
    fmt: u32,
    ch: u32,
    norm_float: i32,
    out_comp: *mut u32,
    out_dt: *mut u32,
    out_ebytes: *mut u32,
) {
    let (comp, dt, eb) = crate::tex_desc::map_tex_format(fmt, ch, norm_float != 0);
    if !out_comp.is_null() && out_comp.is_aligned() { unsafe { out_comp.write(comp); } }
    if !out_dt.is_null() && out_dt.is_aligned() { unsafe { out_dt.write(dt); } }
    if !out_ebytes.is_null() && out_ebytes.is_aligned() { unsafe { out_ebytes.write(eb); } }
}

// --- prof FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_prof_inc(metric_id: u32, delta: u64) {
    crate::prof::prof_inc(metric_id, delta);
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_prof_snapshot(out: *mut crate::prof::GclProfSnapshot) -> i32 {
    i32::from(crate::prof::prof_snapshot(out))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_prof_reset() {
    crate::prof::prof_reset();
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_prof_inc_ioctl_op(op: u32) {
    crate::prof::prof_inc_ioctl_op(op);
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_prof_snapshot_ioctl_ops(out: *mut u64, cap: usize) -> usize {
    crate::prof::prof_snapshot_ioctl_ops(out, cap)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_tex_encode_tsc(
    addr_u: u32,
    addr_v: u32,
    addr_p: u32,
    filter_mode: u32,
    norm_coords: i32,
    out_tsc8: *mut u32,
) -> i32 {
    let Some(dst) = (unsafe { slice_from_raw_mut(out_tsc8, 8) }) else { return 0; };
    dst.copy_from_slice(&crate::tex_desc::encode_tsc(addr_u, addr_v, addr_p, filter_mode, norm_coords != 0));
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_tex_encode_tic_linear(
    dev_ptr: u64,
    fmt: u32,
    ch: u32,
    size_bytes: u64,
    norm_float: i32,
    out_tic8: *mut u32,
) -> i32 {
    let Some(dst) = (unsafe { slice_from_raw_mut(out_tic8, 8) }) else { return 0; };
    dst.copy_from_slice(&crate::tex_desc::encode_tic_linear(dev_ptr, fmt, ch, size_bytes, norm_float != 0));
    1
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_tex_encode_tic_array(
    dptr: u64,
    w: u64,
    h: u64,
    d: u64,
    fmt: u32,
    ch: u32,
    norm_float: i32,
    norm_coords: i32,
    is_surface: i32,
    out_tic8: *mut u32,
) -> i32 {
    let Some(dst) = (unsafe { slice_from_raw_mut(out_tic8, 8) }) else { return 0; };
    dst.copy_from_slice(&crate::tex_desc::encode_tic_array(
        dptr, w, h, d, fmt, ch, norm_float != 0, norm_coords != 0, is_surface != 0,
    ));
    1
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_tex_encode_tic_pitch2d(
    dev_ptr: u64,
    fmt: u32,
    ch: u32,
    width: u64,
    height: u64,
    pitch: u64,
    norm_float: i32,
    norm_coords: i32,
    out_tic8: *mut u32,
) -> i32 {
    let Some(dst) = (unsafe { slice_from_raw_mut(out_tic8, 8) }) else { return 0; };
    dst.copy_from_slice(&crate::tex_desc::encode_tic_pitch2d(
        dev_ptr, fmt, ch, width, height, pitch, norm_float != 0, norm_coords != 0,
    ));
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_tex_pack_handle(tic_idx: u32, tsc_idx: u32) -> u64 {
    crate::tex_desc::pack_tex_handle(tic_idx, tsc_idx)
}

// --- UM batch pushbuf FFI ---

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_pb_emit_um_batch(
    out: *mut u32,
    out_cap: usize,
    need_prev_wait: i32,
    va_sem: u64,
    prev_tag: u32,
    need_ce2_wait: i32,
    va_ce2_sem: u64,
    ce2_pend: u32,
    need_state: i32,
    compute_class: u32,
    lmem_va: u64,
    lmem_tpc: u64,
    has_tex: i32,
    va_tsc: u64,
    va_tic: u64,
    va_qmd_head: u64,
) -> usize {
    let Some(buf) = (unsafe { slice_from_raw_mut(out, out_cap) }) else { return 0; };
    crate::pushbuf::emit_um_batch_pushbuf(
        buf,
        need_prev_wait != 0,
        va_sem,
        prev_tag,
        need_ce2_wait != 0,
        va_ce2_sem,
        ce2_pend,
        need_state != 0,
        compute_class,
        lmem_va,
        lmem_tpc,
        has_tex != 0,
        va_tsc,
        va_tic,
        va_qmd_head,
    )
    .unwrap_or(0)
}

// --- graph_fuse FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_fuse_d2d_1d(
    src_va: u64,
    dst_va: u64,
    len: u64,
    out_plan: *mut crate::graph_fuse::GclFusePlan,
) -> i32 {
    if out_plan.is_null() || !out_plan.is_aligned() { return 0; }
    let plan = crate::graph_fuse::plan_fuse_d2d_1d(src_va, dst_va, len);
    unsafe { out_plan.write(plan); }
    i32::from(plan.action != crate::graph_fuse::FUSE_NONE)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_fuse_d2d_2d(
    src_va: u64,
    dst_va: u64,
    sp: u32,
    dp: u32,
    w: u32,
    h: u32,
    out_plan: *mut crate::graph_fuse::GclFusePlan,
) -> i32 {
    if out_plan.is_null() || !out_plan.is_aligned() { return 0; }
    let plan = crate::graph_fuse::plan_fuse_d2d_2d(src_va, dst_va, sp, dp, w, h);
    unsafe { out_plan.write(plan); }
    i32::from(plan.action != crate::graph_fuse::FUSE_NONE)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_fuse_zero_memset(
    zero_src_va: u64,
    dst_va: u64,
    len_bytes: u64,
    max_zero_bytes: u64,
    out_plan: *mut crate::graph_fuse::GclFusePlan,
) -> i32 {
    if out_plan.is_null() || !out_plan.is_aligned() { return 0; }
    let plan = crate::graph_fuse::plan_fuse_zero_memset(zero_src_va, dst_va, len_bytes, max_zero_bytes);
    unsafe { out_plan.write(plan); }
    i32::from(plan.action != crate::graph_fuse::FUSE_NONE)
}

// --- Wave 4: occupancy, ELF64 symbol lookup, launch param packing, sorted graph edges ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_calc_occupancy_blocks(
    max_thr: i32,
    max_blk: i32,
    max_smem: i32,
    regs: u32,
    static_smem: u32,
    block_size: i32,
    dynamic_smem: u64,
) -> i32 {
    crate::dev_arch::calc_max_active_blocks_per_sm(
        max_thr,
        max_blk,
        max_smem,
        regs,
        static_smem,
        block_size,
        dynamic_smem,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_elf64_populate_sym_bloom(
    elf: *const u8,
    elf_len: usize,
    bloom2: *mut u64,
) -> u32 {
    let Some(elf_bytes) = (unsafe { slice_from_raw(elf, elf_len) }) else {
        return 0;
    };
    let Some(b) = (unsafe { slice_from_raw_mut(bloom2, 2) }) else {
        return 0;
    };
    let Ok(arr): Result<&mut [u64; 2], _> = b.try_into() else {
        return 0;
    };
    crate::fatbin::elf64_populate_sym_bloom(elf_bytes, arr)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_elf64_find_symbol(
    elf: *const u8,
    elf_len: usize,
    name: *const u8,
    name_len: usize,
    out_sym: *mut crate::fatbin::Elf64SymbolInfo,
) -> i32 {
    if out_sym.is_null() || !out_sym.is_aligned() {
        return 0;
    }
    let Some(elf_bytes) = (unsafe { slice_from_raw(elf, elf_len) }) else {
        return 0;
    };
    let Some(name_bytes) = (unsafe { slice_from_raw(name, name_len) }) else {
        return 0;
    };
    match crate::fatbin::elf64_find_symbol(elf_bytes, name_bytes) {
        Some(info) => {
            unsafe {
                out_sym.write(info);
            }
            1
        }
        None => 0,
    }
}

/// Safely packs CUDA `kernelParams` or `extra` (`CU_LAUNCH_PARAM_BUFFER_POINTER`/`SIZE`/`END`)
/// into `out_params[..out_cap]`, preventing OOB tag walks or NULL size dereferences.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_pack_launch_params(
    out_params: *mut u8,
    out_cap: usize,
    kparams: *const GclKernelParam,
    nparams: u32,
    kernel_params: *const *const u8,
    extra: *const *const u8,
    io_param_bytes: *mut u32,
) {
    let Some(dst) = (unsafe { slice_from_raw_mut(out_params, out_cap) }) else {
        return;
    };
    unsafe {
        crate::launch_pack::pack_launch_params_raw(
            dst,
            kparams,
            nparams,
            kernel_params,
            extra,
            io_param_bytes,
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_validate_launch_dims(
    dims: *const crate::launch_pack::GclLaunchDims,
) -> i32 {
    if dims.is_null() || !dims.is_aligned() {
        return crate::launch_pack::CUDA_ERROR_INVALID_VALUE;
    }
    crate::launch_pack::validate_launch_dims(unsafe { &*dims })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_parse_launch_attrs(
    attrs: *const crate::launch_pack::GclLaunchAttrRaw,
    num_attrs: u32,
    out_cx: *mut u32,
    out_cy: *mut u32,
    out_cz: *mut u32,
    out_non_portable: *mut u32,
) -> i32 {
    let n = num_attrs as usize;
    if n == 0 {
        if !out_cx.is_null() && out_cx.is_aligned() {
            unsafe { out_cx.write(0) };
        }
        if !out_cy.is_null() && out_cy.is_aligned() {
            unsafe { out_cy.write(0) };
        }
        if !out_cz.is_null() && out_cz.is_aligned() {
            unsafe { out_cz.write(0) };
        }
        if !out_non_portable.is_null() && out_non_portable.is_aligned() {
            unsafe { out_non_portable.write(0) };
        }
        return crate::launch_pack::CUDA_SUCCESS;
    }
    if n > crate::launch_pack::MAX_LAUNCH_ATTRS {
        return crate::launch_pack::CUDA_ERROR_INVALID_VALUE;
    }
    let Some(slice) = (unsafe { slice_from_raw(attrs, n) }) else {
        return crate::launch_pack::CUDA_ERROR_INVALID_VALUE;
    };
    let (cx, cy, cz, np) = crate::launch_pack::parse_launch_attrs(slice);
    if !out_cx.is_null() && out_cx.is_aligned() {
        unsafe { out_cx.write(cx) };
    }
    if !out_cy.is_null() && out_cy.is_aligned() {
        unsafe { out_cy.write(cy) };
    }
    if !out_cz.is_null() && out_cz.is_aligned() {
        unsafe { out_cz.write(cz) };
    }
    if !out_non_portable.is_null() && out_non_portable.is_aligned() {
        unsafe { out_non_portable.write(np) };
    }
    crate::launch_pack::CUDA_SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_parse_launch_extra(
    extra: *const *const u8,
    out: *mut crate::launch_pack::GclExtraParamBuf,
) -> i32 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    match unsafe { crate::launch_pack::parse_extra_raw(extra) } {
        Some((ptr, sz)) => {
            unsafe {
                out.write(crate::launch_pack::GclExtraParamBuf {
                    buf_ptr: ptr as usize,
                    buf_size: sz,
                    valid: 1,
                    pad: 0,
                });
            }
            1
        }
        None => {
            unsafe { out.write(crate::launch_pack::GclExtraParamBuf::default()) };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ext_cb0_layout(
    param_cbank_off: u32,
    param_bytes: u32,
    out: *mut crate::launch_pack::GclExtCb0Layout,
) -> i32 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe {
        out.write(crate::launch_pack::ext_cb0_layout(
            param_cbank_off,
            param_bytes,
        ));
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_validate_const3_sym(
    sym: *const crate::fatbin::Elf64SymbolInfo,
    cubin_len: usize,
) -> i32 {
    if sym.is_null() || !sym.is_aligned() {
        return -1;
    }
    crate::launch_pack::validate_const3_sym(unsafe { &*sym }, cubin_len)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_global_init_copy_range(
    sym: *const crate::fatbin::Elf64SymbolInfo,
    cubin_len: usize,
    out_off: *mut usize,
    out_len: *mut usize,
) -> i32 {
    if sym.is_null() || !sym.is_aligned() {
        return 0;
    }
    match crate::launch_pack::global_init_copy_range(unsafe { &*sym }, cubin_len) {
        Some((off, len)) => {
            if !out_off.is_null() && out_off.is_aligned() {
                unsafe { out_off.write(off) };
            }
            if !out_len.is_null() && out_len.is_aligned() {
                unsafe { out_len.write(len) };
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_glob_cache_lookup(
    mod_handle: u64,
    dev: i32,
    name: *const u8,
    name_len: usize,
    out_va: *mut u64,
    out_sz: *mut usize,
) -> i32 {
    let Some(nm) = (unsafe { slice_from_raw(name, name_len) }) else {
        return 0;
    };
    match crate::launch_pack::global_sym_cache_lookup(mod_handle, dev, nm) {
        Some((va, sz)) => {
            if !out_va.is_null() && out_va.is_aligned() {
                unsafe { out_va.write(va) };
            }
            if !out_sz.is_null() && out_sz.is_aligned() {
                unsafe { out_sz.write(sz) };
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_glob_cache_insert(
    mod_handle: u64,
    dev: i32,
    name: *const u8,
    name_len: usize,
    va: u64,
    sz: usize,
) -> i32 {
    let Some(nm) = (unsafe { slice_from_raw(name, name_len) }) else {
        return 0;
    };
    i32::from(crate::launch_pack::global_sym_cache_insert(
        mod_handle, dev, nm, va, sz,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_glob_cache_drain_module(
    mod_handle: u64,
    out_evict: *mut crate::launch_pack::GclGlobEvict,
    cap: usize,
) -> usize {
    let Some(dst) = (unsafe { slice_from_raw_mut(out_evict, cap) }) else {
        return 0;
    };
    crate::launch_pack::global_sym_cache_drain_module(mod_handle, dst)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_glob_cache_clear() {
    crate::launch_pack::global_sym_cache_clear();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_graph_edit_edges(
    edges: *mut u32,
    edges_cap: usize,
    io_edge_count: *mut u32,
    delta: *mut u32,
    delta_len: usize,
    remove_edges: i32,
) -> i32 {
    if io_edge_count.is_null() || !io_edge_count.is_aligned() {
        return 0;
    }
    let Some(e_slice) = (unsafe { slice_from_raw_mut(edges, edges_cap) }) else {
        return 0;
    };
    let Some(d_slice) = (unsafe { slice_from_raw_mut(delta, delta_len) }) else {
        return 0;
    };
    let mut cnt = unsafe { io_edge_count.read() };
    if crate::graph_dag::edit_sorted_edges(e_slice, &mut cnt, d_slice, remove_edges != 0) {
        unsafe {
            io_edge_count.write(cnt);
        }
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_graph_validate_node_ref(
    graph: *const core::ffi::c_void,
    refs_base: *const crate::graph_dag::GclRsGraphNodeRef,
    node_count: u32,
    handle: *const core::ffi::c_void,
) -> i32 {
    if graph.is_null() || refs_base.is_null() || handle.is_null() || !refs_base.is_aligned() {
        return -1;
    }
    let Some(slot) = crate::graph_dag::check_node_ref_slot(
        graph as usize,
        refs_base as usize,
        node_count,
        handle as usize,
    ) else {
        return -1;
    };
    let r = unsafe { *(handle as *const crate::graph_dag::GclRsGraphNodeRef) };
    if crate::graph_dag::validate_node_ref_fields(graph as usize, slot, &r) {
        slot as i32
    } else {
        -1
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_graph_edge_add_sorted(
    edges: *mut u32,
    edges_cap: usize,
    io_edge_count: *mut u32,
    delta: *mut u32,
    delta_len: usize,
) -> i32 {
    unsafe { gcl_cuda_rs_graph_edit_edges(edges, edges_cap, io_edge_count, delta, delta_len, 0) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_graph_edge_remove_sorted(
    edges: *mut u32,
    edges_cap: usize,
    io_edge_count: *mut u32,
    delta: *mut u32,
    delta_len: usize,
) -> i32 {
    unsafe { gcl_cuda_rs_graph_edit_edges(edges, edges_cap, io_edge_count, delta, delta_len, 1) }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_check_wait_cond32(cur: u32, val: u32, flags: u32) -> i32 {
    if crate::mem_ops::check_wait_cond32(cur, val, flags) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_mempool_on_alloc(
    stats: *mut crate::mem_ops::MemPoolStats,
    bytes: u64,
) {
    if !stats.is_null() {
        unsafe { (*stats).on_alloc(bytes) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_mempool_on_free(
    stats: *mut crate::mem_ops::MemPoolStats,
    bytes: u64,
) {
    if !stats.is_null() {
        unsafe { (*stats).on_free(bytes) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_mempool_reset_high(
    stats: *mut crate::mem_ops::MemPoolStats,
    attr: i32,
) -> i32 {
    if stats.is_null() {
        return 0;
    }
    if unsafe { (*stats).reset_high_attr(attr) } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_compute_align16_window(
    off: u64,
    byte_count: usize,
    buf_len: u64,
    out: *mut crate::mem_ops::Align16Window,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    match crate::mem_ops::compute_align16_window(off, byte_count, buf_len) {
        Some(w) => {
            unsafe { *out = w };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_plan_memcpy2d(
    width_in_bytes: usize,
    height: usize,
    src_pitch: usize,
    dst_pitch: usize,
    out: *mut crate::mem_ops::Memcpy2DPlan,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    match crate::mem_ops::plan_memcpy2d(width_in_bytes, height, src_pitch, dst_pitch) {
        Some(p) => {
            unsafe { *out = p };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_plan_memcpy3d(
    width_in_bytes: usize,
    height: usize,
    depth: usize,
    src_pitch: usize,
    src_height: usize,
    dst_pitch: usize,
    dst_height: usize,
    out: *mut crate::mem_ops::Memcpy3DPlan,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    match crate::mem_ops::plan_memcpy3d(
        width_in_bytes,
        height,
        depth,
        src_pitch,
        src_height,
        dst_pitch,
        dst_height,
    ) {
        Some(p) => {
            unsafe { *out = p };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_array_bpe(fmt: i32) -> u32 {
    crate::mem_ops::array_bpe(fmt)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_plan_d2d_2d_overlap(
    sd: u64,
    dd: u64,
    sp: usize,
    dp: usize,
    width: usize,
    height: usize,
) -> u32 {
    crate::mem_ops::plan_d2d_2d_overlap(sd, dd, sp, dp, width, height)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_plan_memset2d(
    dst: u64,
    pitch: usize,
    width: usize,
    height: usize,
    elem_bytes: usize,
    out_is_contiguous: *mut i32,
    out_total_elems: *mut u64,
) -> i32 {
    if out_is_contiguous.is_null()
        || !out_is_contiguous.is_aligned()
        || out_total_elems.is_null()
        || !out_total_elems.is_aligned()
    {
        return 0;
    }
    match crate::mem_ops::plan_memset2d(dst, pitch, width, height, elem_bytes) {
        Some((contig, total_elems)) => {
            unsafe {
                *out_is_contiguous = i32::from(contig);
                *out_total_elems = total_elems;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_plan_memset_doubling(
    bytes: usize,
    is_zero: i32,
    zero_slice_bytes: usize,
    nonzero_seed_bytes: usize,
    out_steps: *mut crate::mem_ops::GclMemsetStep,
    out_cap: usize,
) -> u32 {
    let Some(steps) = (unsafe { slice_from_raw_mut(out_steps, out_cap) }) else {
        return 0;
    };
    crate::mem_ops::plan_memset_doubling(
        bytes,
        is_zero != 0,
        zero_slice_bytes,
        nonzero_seed_bytes,
        steps,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_plan_memset_gr_async(
    dst_va: u64,
    off: u64,
    buf_len: u64,
    bytes: usize,
    out: *mut crate::mem_ops::MemsetGrAsyncPlan,
) -> i32 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    match crate::mem_ops::plan_memset_gr_async(dst_va, off, buf_len, bytes) {
        Some(p) => {
            unsafe { *out = p };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_plan_memcpy3d_peer(
    inp: *const crate::mem_ops::Memcpy3DPeerIn,
    out: *mut crate::mem_ops::Memcpy3DPeerPlan,
) -> i32 {
    if inp.is_null() || !inp.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let req = unsafe { &*inp };
    match crate::mem_ops::plan_memcpy3d_peer(req) {
        Some(p) => {
            unsafe { *out = p };
            1
        }
        None => 0,
    }
}


#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_dag_emit_k9_chain(
    segs: *const crate::graph_dag::GclRsK9SegIn,
    count: usize,
    prev_tag: u32,
    next_put: u32,
    rslot: u32,
    gr_ring_cap: u32,
    va_sem: u64,
    gslot_base_va: u64,
    gslot_base_cpu: *mut u32,
    ring_cpu: *mut u64,
    out_tags: *mut u32,
    out_rslots: *mut u32,
    out_res: *mut crate::graph_dag::GclRsK9EmitOut,
) -> i32 {
    if segs.is_null()
        || count == 0
        || gslot_base_cpu.is_null()
        || ring_cpu.is_null()
        || out_tags.is_null()
        || out_rslots.is_null()
        || out_res.is_null()
    {
        return 0;
    }
    let seg_slice = unsafe { core::slice::from_raw_parts(segs, count) };
    let ring = unsafe { &mut *(ring_cpu as *mut [u64; 512]) };
    let tags = unsafe { core::slice::from_raw_parts_mut(out_tags, count) };
    let rslots = unsafe { core::slice::from_raw_parts_mut(out_rslots, count) };
    let res = crate::graph_dag::emit_k9_dag_chain(
        seg_slice,
        prev_tag,
        next_put,
        rslot,
        gr_ring_cap,
        va_sem,
        gslot_base_va,
        gslot_base_cpu,
        ring,
        tags,
        rslots,
    );
    unsafe { *out_res = res; }
    if res.emitted > 0 { 1 } else { 0 }
}


static mut G_BUF_INDEX: crate::buf_index::BufIndex = crate::buf_index::BufIndex::new();

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_buf_insert(slot: u32, dev: i32, va: u64, len: u64) -> i32 {
    if unsafe { (*core::ptr::addr_of_mut!(G_BUF_INDEX)).insert(slot, dev, va, len) } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_buf_remove(slot: u32) -> i32 {
    if unsafe { (*core::ptr::addr_of_mut!(G_BUF_INDEX)).remove_slot(slot) } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_buf_lookup(va: u64, dev: i32, out_off: *mut u64) -> i32 {
    match unsafe { (*core::ptr::addr_of!(G_BUF_INDEX)).lookup(va, dev) } {
        Some((slot, off)) => {
            if !out_off.is_null() {
                unsafe { *out_off = off; }
            }
            slot as i32
        }
        None => -1,
    }
}


pub type GclSymResolveFn = unsafe extern "C" fn(ud: *mut core::ffi::c_void, sym_name: *const u8) -> u64;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_patch_sass_relocs(
    rel_bytes: *const u8,
    rel_len: usize,
    entsize: usize,
    is_rela: i32,
    symtab: *const u8,
    symtab_len: usize,
    sym_entsize: usize,
    strtab: *const u8,
    strtab_len: usize,
    text: *mut u8,
    text_len: usize,
    resolve_cb: Option<GclSymResolveFn>,
    ud: *mut core::ffi::c_void,
) -> u32 {
    let Some(cb) = resolve_cb else {
        return 0;
    };
    let Some(rel_slice) = (unsafe { slice_from_raw(rel_bytes, rel_len) }) else {
        return 0;
    };
    let Some(sym_slice) = (unsafe { slice_from_raw(symtab, symtab_len) }) else {
        return 0;
    };
    let Some(str_slice) = (unsafe { slice_from_raw(strtab, strtab_len) }) else {
        return 0;
    };
    let Some(text_slice) = (unsafe { slice_from_raw_mut(text, text_len) }) else {
        return 0;
    };
    crate::fatbin::patch_sass_relocs(
        rel_slice,
        entsize,
        is_rela != 0,
        sym_slice,
        sym_entsize,
        str_slice,
        text_slice,
        |st_name, _name| {
            let va = unsafe { cb(ud, str_slice.as_ptr().add(st_name)) };
            if va != 0 { Some(va) } else { None }
        },
    )
}

// --- ring_sched FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ring_check_eligible(
    pre: *const crate::ring_sched::UmPrecond,
    items: *const crate::ring_sched::UmBatchItemMeta,
    n_items: u32,
    out: *mut crate::ring_sched::UmEligibility,
) -> i32 {
    if pre.is_null() || !pre.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let Some(items_slice) = (unsafe { slice_from_raw(items, n_items as usize) }) else {
        return 0;
    };
    let res = crate::ring_sched::check_um_eligible(unsafe { &*pre }, items_slice);
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ring_prepare_batch_ex(
    st: *mut crate::ring_sched::UmRingState,
    um_epoch: u64,
    state_tag: u32,
    bt0: u32,
    bt1: u32,
    n: u32,
    has_ext_cb: i32,
    cap_slots: u32,
    cap_push: u32,
    shared_kmd_banks: i32,
    out: *mut crate::ring_sched::UmBatchAlloc,
) -> i32 {
    if st.is_null() || !st.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = crate::ring_sched::prepare_batch_ex(
        unsafe { &mut *st },
        um_epoch,
        state_tag,
        bt0,
        bt1,
        n,
        has_ext_cb != 0,
        cap_slots,
        cap_push,
        shared_kmd_banks != 0,
    );
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ring_prepare_batch(
    st: *mut crate::ring_sched::UmRingState,
    um_epoch: u64,
    state_tag: u32,
    bt0: u32,
    bt1: u32,
    n: u32,
    has_ext_cb: i32,
    out: *mut crate::ring_sched::UmBatchAlloc,
) -> i32 {
    if st.is_null() || !st.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = crate::ring_sched::prepare_batch(
        unsafe { &mut *st },
        um_epoch,
        state_tag,
        bt0,
        bt1,
        n,
        has_ext_cb != 0,
    );
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ring_step_tag(
    st: *mut crate::ring_sched::UmRingState,
    prev_tag: u32,
    cur_put: u32,
    out: *mut crate::ring_sched::UmTagStep,
) -> i32 {
    if st.is_null() || !st.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = crate::ring_sched::step_tag(unsafe { &mut *st }, prev_tag, cur_put);
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ring_commit_batch_ex(
    st: *mut crate::ring_sched::UmRingState,
    slot_base: u32,
    push_slot: u32,
    n: u32,
    tag: u32,
    ext_cb_slots: *const i32,
    ext_cb_len: u32,
    cap_slots: u32,
    cap_push: u32,
    shared_kmd_banks: i32,
    out: *mut crate::ring_sched::UmCommitOut,
) -> i32 {
    if st.is_null() || !st.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let Some(ext_slice) = (unsafe { slice_from_raw(ext_cb_slots, ext_cb_len as usize) }) else {
        return 0;
    };
    let res = crate::ring_sched::commit_batch_ex(
        unsafe { &mut *st },
        slot_base,
        push_slot,
        n,
        tag,
        ext_slice,
        cap_slots,
        cap_push,
        shared_kmd_banks != 0,
    );
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ring_commit_batch(
    st: *mut crate::ring_sched::UmRingState,
    slot_base: u32,
    push_slot: u32,
    n: u32,
    tag: u32,
    ext_cb_slots: *const i32,
    ext_cb_len: u32,
    out: *mut crate::ring_sched::UmCommitOut,
) -> i32 {
    if st.is_null() || !st.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let Some(ext_slice) = (unsafe { slice_from_raw(ext_cb_slots, ext_cb_len as usize) }) else {
        return 0;
    };
    let res = crate::ring_sched::commit_batch(
        unsafe { &mut *st },
        slot_base,
        push_slot,
        n,
        tag,
        ext_slice,
    );
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ring_alloc_ext_cb(
    st: *mut crate::ring_sched::UmRingState,
    out_slot: *mut u32,
    out_wait_tag: *mut u32,
) -> i32 {
    if st.is_null()
        || !st.is_aligned()
        || out_slot.is_null()
        || !out_slot.is_aligned()
        || out_wait_tag.is_null()
        || !out_wait_tag.is_aligned()
    {
        return 0;
    }
    let (slot, wt) = crate::ring_sched::alloc_ext_cb_slot(unsafe { &mut *st });
    unsafe {
        *out_slot = slot;
        *out_wait_tag = wt;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_h2d_ring_plan_alloc(
    inp: *const crate::ring_sched::H2dRingAllocIn,
    out: *mut crate::ring_sched::H2dRingAllocOut,
) -> i32 {
    if inp.is_null() || !inp.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = crate::ring_sched::h2d_ring_plan_alloc(unsafe { &*inp });
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_w32_plan_append(
    cur_cnt: u32,
    add_cnt: u32,
    cap: u32,
    out: *mut crate::ring_sched::W32AppendPlan,
) -> i32 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = crate::ring_sched::w32_plan_append(cur_cnt, add_cnt, cap);
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_um_gpfifo_publish(
    inp: *const crate::ring_sched::GpfifoPublishIn,
    out: *mut crate::ring_sched::GpfifoPublishOut,
) -> i32 {
    if inp.is_null() || !inp.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = crate::ring_sched::plan_gpfifo_publish(unsafe { &*inp });
    unsafe {
        *out = res;
    }
    if res.ok != 0 { 1 } else { 0 }
}

// --- xfer_plan FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_xfer_plan_h2d(
    inp: *const crate::xfer_plan::H2dPlanIn,
    out: *mut crate::xfer_plan::H2dPlanOut,
) -> i32 {
    if inp.is_null() || !inp.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = crate::xfer_plan::plan_h2d(unsafe { &*inp });
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_xfer_plan_d2h(
    inp: *const crate::xfer_plan::D2hPlanIn,
    out: *mut crate::xfer_plan::D2hPlanOut,
) -> i32 {
    if inp.is_null() || !inp.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = crate::xfer_plan::plan_d2h(unsafe { &*inp });
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_xfer_plan_h2d_async(
    inp: *const crate::xfer_plan::H2dAsyncPlanIn,
    out: *mut crate::xfer_plan::H2dAsyncPlanOut,
) -> i32 {
    if inp.is_null() || !inp.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = crate::xfer_plan::plan_h2d_async(unsafe { &*inp });
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_xfer_plan_d2h_async(
    inp: *const crate::xfer_plan::D2hAsyncPlanIn,
    out: *mut crate::xfer_plan::D2hAsyncPlanOut,
) -> i32 {
    if inp.is_null() || !inp.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = crate::xfer_plan::plan_d2h_async(unsafe { &*inp });
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_xfer_plan_peer(
    inp: *const crate::xfer_plan::PeerPlanIn,
    out: *mut crate::xfer_plan::PeerPlanOut,
) -> i32 {
    if inp.is_null() || !inp.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = crate::xfer_plan::plan_peer(unsafe { &*inp });
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_xfer_plan_peer_leg(
    has_uva: i32,
    off: u64,
    len: u64,
    is_write: i32,
    peer_enabled: i32,
    um_ready: i32,
) -> u32 {
    crate::xfer_plan::plan_peer_leg(
        has_uva != 0,
        off,
        len,
        is_write != 0,
        peer_enabled != 0,
        um_ready != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_xfer_plan_peer_case_b_um_gr(
    src_va: u64,
    peer_dst_va: u64,
    byte_count: u64,
    copy_sass_ok: i32,
    um_ready: i32,
    push_va_ok: i32,
    no_um_gpfifo: i32,
) -> i32 {
    i32::from(crate::xfer_plan::plan_peer_case_b_use_um_gr(
        src_va,
        peer_dst_va,
        byte_count,
        copy_sass_ok != 0,
        um_ready != 0,
        push_va_ok != 0,
        no_um_gpfifo != 0,
    ))
}

// --- graph_exec FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_classify_action(kind: u8) -> u32 {
    crate::graph_exec::classify_graph_action(kind)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_summarize_actions(
    kinds: *const u8,
    count: usize,
    out: *mut crate::graph_exec::GraphActionSummary,
) -> i32 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let Some(ks) = (unsafe { slice_from_raw(kinds, count) }) else {
        return 0;
    };
    let res = crate::graph_exec::summarize_graph_actions(ks);
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_plan_instantiate(
    inp: *const crate::graph_exec::GraphInstPlanIn,
    out: *mut crate::graph_exec::GraphInstPlanOut,
) -> i32 {
    if inp.is_null() || !inp.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = crate::graph_exec::plan_graph_instantiate(unsafe { &*inp });
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_plan_launch_path(
    inp: *const crate::graph_exec::GraphLaunchPathIn,
    out: *mut crate::graph_exec::GraphLaunchPathOut,
) -> i32 {
    if inp.is_null() || !inp.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = crate::graph_exec::plan_graph_launch_path(unsafe { &*inp });
    unsafe {
        *out = res;
    }
    1
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_topo_sort(
    node_count: u32,
    edges: *const u32,
    edge_count: usize,
    out_order: *mut u32,
    order_cap: usize,
    out_levels: *mut u32,
    levels_cap: usize,
    out_res: *mut crate::graph_exec::GraphTopoResult,
) -> i32 {
    if out_res.is_null() || !out_res.is_aligned() {
        return 0;
    }
    let Some(edge_slice) = (unsafe { slice_from_raw(edges, edge_count) }) else {
        return 0;
    };
    let Some(order_slice) = (unsafe { slice_from_raw_mut(out_order, order_cap) }) else {
        return 0;
    };
    let levels_opt = if out_levels.is_null() && levels_cap == 0 {
        None
    } else {
        let Some(lv) = (unsafe { slice_from_raw_mut(out_levels, levels_cap) }) else {
            return 0;
        };
        Some(lv)
    };
    let res = crate::graph_exec::topo_sort_graph(node_count, edge_slice, order_slice, levels_opt);
    unsafe {
        *out_res = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_plan_replay_run(
    window: *const crate::graph_exec::GraphNodeMeta,
    window_len: usize,
    window_off: u32,
    total_count: u32,
    max_batch: u32,
    respect_stream_boundary: i32,
    out: *mut crate::graph_exec::GraphReplayRunPlan,
) -> i32 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let Some(win) = (unsafe { slice_from_raw(window, window_len) }) else {
        return 0;
    };
    let res = crate::graph_exec::plan_host_replay_run(
        win,
        window_off,
        total_count,
        max_batch,
        respect_stream_boundary != 0,
    );
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_plan_replay_run_ex(
    window: *const crate::graph_exec::GraphNodeMeta,
    window_len: usize,
    window_off: u32,
    total_count: u32,
    max_batch: u32,
    flags: u32,
    out: *mut crate::graph_exec::GraphReplayRunPlan,
) -> i32 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let Some(win) = (unsafe { slice_from_raw(window, window_len) }) else {
        return 0;
    };
    let res = crate::graph_exec::plan_host_replay_run_ex(
        win,
        window_off,
        total_count,
        max_batch,
        flags,
    );
    unsafe {
        *out = res;
    }
    1
}

// --- dev_arch Stage 4 FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mem_info_headroom(total_vram_bytes: u64) -> u64 {
    crate::dev_arch::calc_mem_info_headroom(total_vram_bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_copy_sass_supported(boot0: u32) -> i32 {
    i32::from(crate::dev_arch::copy_sass_supported_for_boot0(boot0))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_code_arena_chunks(total_vram_bytes: u64) -> u32 {
    crate::dev_arch::calc_code_arena_chunks(total_vram_bytes)
}

// --- export_tbl Stage 5 FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_export_table_lookup(uuid: *const u8) -> u32 {
    let Some(bytes) = (unsafe { slice_from_raw(uuid, 16) }) else {
        return crate::export_tbl::ET_ID_UNKNOWN;
    };
    let Ok(arr): Result<&[u8; 16], _> = bytes.try_into() else {
        return crate::export_tbl::ET_ID_UNKNOWN;
    };
    crate::export_tbl::lookup_export_table_id(arr)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_cb_align(raw_size: u32) -> u32 {
    crate::export_tbl::plan_cb_align(raw_size)
}

// --- vmm_pool Stage 5 FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_granularity(option: u32) -> u64 {
    crate::vmm_pool::vmm_granularity_bytes(option)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_validate_reserve(
    size: u64,
    alignment: u64,
    addr: u64,
    flags: u64,
) -> i32 {
    crate::vmm_pool::validate_vmm_reserve(size, alignment, addr, flags)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_validate_map(
    ptr: u64,
    size: u64,
    offset: u64,
    handle_size: u64,
    res_base: u64,
    res_size: u64,
) -> i32 {
    crate::vmm_pool::validate_vmm_map(ptr, size, offset, handle_size, res_base, res_size)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_validate_unmap(
    ptr: u64,
    size: u64,
    res_base: u64,
    res_size: u64,
) -> i32 {
    crate::vmm_pool::validate_vmm_unmap(ptr, size, res_base, res_size)
}

// --- uva_index FFI ---

static mut G_UVA_INDEX: crate::uva_index::UvaIndex = crate::uva_index::UvaIndex::new();

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_uva_clear() {
    unsafe { (*core::ptr::addr_of_mut!(G_UVA_INDEX)).clear() };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_uva_insert(
    slot: u32,
    dev: i32,
    host_base: u64,
    len: u64,
    gpu_va: u64,
    flags: u32,
) -> i32 {
    if unsafe { (*core::ptr::addr_of_mut!(G_UVA_INDEX)).insert(slot, dev, host_base, len, gpu_va, flags) } {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_uva_remove_slot(slot: u32) -> i32 {
    if unsafe { (*core::ptr::addr_of_mut!(G_UVA_INDEX)).remove_slot(slot) } {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_uva_lookup_host(
    dev: i32,
    host_ptr: u64,
    len: u64,
    out_gpu_va: *mut u64,
    out_host_base: *mut u64,
) -> i32 {
    match unsafe { (*core::ptr::addr_of!(G_UVA_INDEX)).lookup_host(dev, host_ptr, len) } {
        Some((gpu_va, host_base, _flags)) => {
            if !out_gpu_va.is_null() && out_gpu_va.is_aligned() {
                unsafe { out_gpu_va.write(gpu_va); }
            }
            if !out_host_base.is_null() && out_host_base.is_aligned() {
                unsafe { out_host_base.write(host_base); }
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_uva_lookup_gpu(
    dev: i32,
    gpu_va: u64,
    len: u64,
    out_host_ptr: *mut u64,
    out_flags: *mut u32,
) -> i32 {
    match unsafe { (*core::ptr::addr_of!(G_UVA_INDEX)).lookup_gpu(dev, gpu_va, len) } {
        Some((host_ptr, flags)) => {
            if !out_host_ptr.is_null() && out_host_ptr.is_aligned() {
                unsafe { out_host_ptr.write(host_ptr); }
            }
            if !out_flags.is_null() && out_flags.is_aligned() {
                unsafe { out_flags.write(flags); }
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_uva_bounds(
    out_host_lo: *mut u64,
    out_host_hi: *mut u64,
    out_port_gpu_lo: *mut u64,
    out_port_gpu_hi: *mut u64,
) -> i32 {
    let idx = unsafe { &*core::ptr::addr_of!(G_UVA_INDEX) };
    let (hlo, hhi, plo, phi) = idx.bounds();
    if !out_host_lo.is_null() && out_host_lo.is_aligned() {
        unsafe { out_host_lo.write(hlo); }
    }
    if !out_host_hi.is_null() && out_host_hi.is_aligned() {
        unsafe { out_host_hi.write(hhi); }
    }
    if !out_port_gpu_lo.is_null() && out_port_gpu_lo.is_aligned() {
        unsafe { out_port_gpu_lo.write(plo); }
    }
    if !out_port_gpu_hi.is_null() && out_port_gpu_hi.is_aligned() {
        unsafe { out_port_gpu_hi.write(phi); }
    }
    if idx.is_empty() { 0 } else { 1 }
}

// --- peer / BAR1 policy FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_peer_can_access(
    inp: *const crate::xfer_plan::GclRsPeerCapsIn,
) -> i32 {
    if inp.is_null() || !inp.is_aligned() {
        return 0;
    }
    i32::from(crate::xfer_plan::peer_can_access(unsafe { &*inp }))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_peer_get_attribute(
    inp: *const crate::xfer_plan::GclRsPeerCapsIn,
    attrib: i32,
    out_val: *mut i32,
) -> i32 {
    if inp.is_null() || !inp.is_aligned() || out_val.is_null() || !out_val.is_aligned() {
        return crate::xfer_plan::CUDA_ERROR_INVALID_VALUE;
    }
    match crate::xfer_plan::peer_get_attribute(unsafe { &*inp }, attrib) {
        Ok(v) => {
            unsafe { out_val.write(v); }
            crate::xfer_plan::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_peer_import_offset(
    vram_pa: u64,
    len: u64,
    bar1_pa: u64,
    bar1_mapped_base: u64,
    bar1_mapped_bytes: u64,
    src_slot: u32,
    dst_slot: u32,
    out_peer_pa: *mut u64,
) -> i32 {
    if out_peer_pa.is_null() || !out_peer_pa.is_aligned() {
        return 0;
    }
    match crate::xfer_plan::peer_import_offset(
        vram_pa,
        len,
        bar1_pa,
        bar1_mapped_base,
        bar1_mapped_bytes,
        src_slot,
        dst_slot,
    ) {
        Some(pa) => {
            unsafe { out_peer_pa.write(pa); }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_alloc_prefer_bar1(
    bytesize: u64,
    ndevs: i32,
    peer_enabled_mask: u64,
    peer_prefer_bar1: i32,
    bar1_mapped_bytes: u64,
    vram_bytes: u64,
) -> u64 {
    crate::xfer_plan::alloc_prefer_bar1(
        bytesize,
        ndevs,
        peer_enabled_mask,
        peer_prefer_bar1,
        bar1_mapped_bytes,
        vram_bytes,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_peer_p2p_supported(boot0: u32) -> i32 {
    i32::from(crate::dev_arch::peer_p2p_supported_for_boot0(boot0))
}

// --- event_state FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_event_validate_create(flags: u32) -> i32 {
    crate::event_state::event_validate_create(flags)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_event_elapsed_ms(
    start_ticks: u64,
    end_ticks: u64,
    qpc_freq: u64,
    start_dev: i32,
    end_dev: i32,
    start_recorded: i32,
    end_recorded: i32,
    start_flags: u32,
    end_flags: u32,
    out_ms: *mut f32,
) -> i32 {
    if out_ms.is_null() || !out_ms.is_aligned() {
        return crate::event_state::CUDA_ERROR_INVALID_VALUE;
    }
    match crate::event_state::event_elapsed_ms(
        start_ticks,
        end_ticks,
        qpc_freq,
        start_dev,
        end_dev,
        start_recorded != 0,
        end_recorded != 0,
        start_flags,
        end_flags,
    ) {
        Ok(ms) => {
            unsafe { out_ms.write(ms); }
            crate::event_state::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_event_wait_plan(
    inp: *const crate::event_state::GclRsEventWaitIn,
) -> u32 {
    if inp.is_null() || !inp.is_aligned() {
        return crate::event_state::EVENT_WAIT_INVALID_HANDLE;
    }
    crate::event_state::plan_event_wait(unsafe { &*inp })
}

// --- tex_desc additive FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_tex_unpack_res_desc(
    res_desc: *const u8,
    out_res: *mut crate::tex_desc::GclRsResDesc,
) -> i32 {
    if out_res.is_null() || !out_res.is_aligned() {
        return crate::tex_desc::TEX_CUDA_ERROR_INVALID_VALUE;
    }
    let Some(bytes) = (unsafe { slice_from_raw(res_desc, 48) }) else {
        return crate::tex_desc::TEX_CUDA_ERROR_INVALID_VALUE;
    };
    match crate::tex_desc::unpack_res_desc(bytes) {
        Ok(r) => {
            unsafe { out_res.write(r); }
            crate::tex_desc::TEX_CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_tex_unpack_tex_desc(
    tex_desc: *const u8,
    out_tex: *mut crate::tex_desc::GclRsTexDesc,
) -> i32 {
    if out_tex.is_null() || !out_tex.is_aligned() {
        return crate::tex_desc::TEX_CUDA_ERROR_INVALID_VALUE;
    }
    let Some(bytes) = (unsafe { slice_from_raw(tex_desc, 24) }) else {
        return crate::tex_desc::TEX_CUDA_ERROR_INVALID_VALUE;
    };
    match crate::tex_desc::unpack_tex_desc(bytes) {
        Ok(t) => {
            unsafe { out_tex.write(t); }
            crate::tex_desc::TEX_CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_array_validate_dims(
    width: usize,
    height: usize,
    depth: usize,
    fmt: u32,
    channels: u32,
    flags: u32,
    out_pitch: *mut usize,
    out_total_bytes: *mut usize,
) -> i32 {
    match crate::tex_desc::array_validate_dims(width, height, depth, fmt, channels, flags) {
        Ok((pitch, total)) => {
            if !out_pitch.is_null() && out_pitch.is_aligned() {
                unsafe { out_pitch.write(pitch); }
            }
            if !out_total_bytes.is_null() && out_total_bytes.is_aligned() {
                unsafe { out_total_bytes.write(total); }
            }
            crate::tex_desc::TEX_CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_tex_build_tic_tsc(
    res_desc: *const u8,
    tex_desc: *const u8,
    dev_addr: u64,
    out_tic: *mut u32,
    out_tsc: *mut u32,
) -> i32 {
    let Some(rd) = (unsafe { slice_from_raw(res_desc, 48) }) else {
        return crate::tex_desc::TEX_CUDA_ERROR_INVALID_VALUE;
    };
    let Some(td) = (unsafe { slice_from_raw(tex_desc, 24) }) else {
        return crate::tex_desc::TEX_CUDA_ERROR_INVALID_VALUE;
    };
    let Some(tic_out) = (unsafe { slice_from_raw_mut(out_tic, 8) }) else {
        return crate::tex_desc::TEX_CUDA_ERROR_INVALID_VALUE;
    };
    let Some(tsc_out) = (unsafe { slice_from_raw_mut(out_tsc, 8) }) else {
        return crate::tex_desc::TEX_CUDA_ERROR_INVALID_VALUE;
    };
    match crate::tex_desc::build_tic_tsc(rd, td, dev_addr) {
        Ok((tic, tsc)) => {
            tic_out.copy_from_slice(&tic);
            tsc_out.copy_from_slice(&tsc);
            crate::tex_desc::TEX_CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

// --- M4: Stream, Module, and VMM Managers ---

use crate::module_mgr::{
    CU_MODULE_LAZY_LOADING, GclFuncInfo, GclFuncLaunchPrep, GclFuncSpec, GclModDevConst,
    GclModFreePlan, GclModInfo, GclModUnloadItem, MAX_FUNC_NAME, MAX_FUNCS, ModuleManager,
};
use crate::spinlock::SpinLock;
use crate::stream_mgr::{GclStreamInfo, StreamManager};
use crate::vmm_mgr::{
    VmmAccessDesc, VmmAllocPropsOut, VmmManager, VmmPhysReleaseOut, VmmReserveFreeInfo,
    VmmUpdateStep,
};

static G_STREAM_MGR: SpinLock<StreamManager> = SpinLock::new(StreamManager::new());
static G_MOD_MGR: SpinLock<ModuleManager> = SpinLock::new(ModuleManager::new());
static G_VMM_MGR: SpinLock<VmmManager> = SpinLock::new(VmmManager::new());
static mut G_FUNC_NAMES: [[u8; MAX_FUNC_NAME]; MAX_FUNCS] = [[0; MAX_FUNC_NAME]; MAX_FUNCS];

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_create(
    dev: i32,
    flags: u32,
    priority: i32,
    out_info: *mut GclStreamInfo,
) -> i32 {
    if out_info.is_null() || !out_info.is_aligned() {
        return crate::stream_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let mut mgr = G_STREAM_MGR.lock();
    match mgr.create(dev, flags, priority) {
        Ok(info) => {
            unsafe { out_info.write(info) };
            crate::stream_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_is_valid(h: u64) -> i32 {
    let mgr = G_STREAM_MGR.lock();
    i32::from(mgr.is_valid(h))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_is_nonblocking(h: u64) -> i32 {
    let mgr = G_STREAM_MGR.lock();
    i32::from(mgr.is_nonblocking(h))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_get_info(h: u64, out_info: *mut GclStreamInfo) -> i32 {
    if out_info.is_null() || !out_info.is_aligned() {
        return crate::stream_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let mgr = G_STREAM_MGR.lock();
    match mgr.get_info(h) {
        Some(info) => {
            unsafe { out_info.write(info) };
            crate::stream_mgr::CUDA_SUCCESS
        }
        None => crate::stream_mgr::CUDA_ERROR_INVALID_HANDLE,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_dev_or_default(h: u64, cur_dev: i32) -> i32 {
    let mgr = G_STREAM_MGR.lock();
    mgr.dev_or_default(h, cur_dev)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_batch_mem_target(
    h: u64,
    cur_dev: i32,
    out_dev: *mut i32,
) -> i32 {
    if out_dev.is_null() || !out_dev.is_aligned() {
        return crate::stream_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let mgr = G_STREAM_MGR.lock();
    match mgr.batch_mem_target(h, cur_dev) {
        Ok(d) => {
            unsafe { out_dev.write(d) };
            crate::stream_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_next_id() -> u64 {
    let mut mgr = G_STREAM_MGR.lock();
    mgr.next_id()
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_slot_matches_dev(
    slot_idx: u32,
    dev: i32,
    expected_id: u64,
) -> i32 {
    let mgr = G_STREAM_MGR.lock();
    i32::from(mgr.slot_matches_dev(slot_idx as usize, dev, expected_id))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_begin_destroy(h: u64, out_info: *mut GclStreamInfo) -> i32 {
    if out_info.is_null() || !out_info.is_aligned() {
        return 0;
    }
    let mut mgr = G_STREAM_MGR.lock();
    match mgr.begin_destroy(h) {
        Some(info) => {
            unsafe { out_info.write(info) };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_finish_destroy(h: u64) -> i32 {
    let mut mgr = G_STREAM_MGR.lock();
    i32::from(mgr.finish_destroy(h))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_mark_gr(h: u64, epoch: u64, tag: u32) -> i32 {
    let mut mgr = G_STREAM_MGR.lock();
    i32::from(mgr.mark_gr(h, epoch, tag))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_set_wait_pending(h: u64, ptr: u64) -> i32 {
    let mut mgr = G_STREAM_MGR.lock();
    i32::from(mgr.set_wait_host_pending(h, ptr))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_get_attr(
    h: u64,
    attr: i32,
    out_buf: *mut u8,
    out_cap: usize,
) -> i32 {
    let Some(dst) = (unsafe { slice_from_raw_mut(out_buf, out_cap) }) else {
        return crate::stream_mgr::CUDA_ERROR_INVALID_VALUE;
    };
    let mgr = G_STREAM_MGR.lock();
    mgr.get_attribute(h, attr, dst)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_set_attr(
    h: u64,
    attr: i32,
    val: *const u8,
    val_len: usize,
) -> i32 {
    let Some(src) = (unsafe { slice_from_raw(val, val_len) }) else {
        return crate::stream_mgr::CUDA_ERROR_INVALID_VALUE;
    };
    let mut mgr = G_STREAM_MGR.lock();
    mgr.set_attribute(h, attr, src)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_copy_attrs(dst_h: u64, src_h: u64) -> i32 {
    let mut mgr = G_STREAM_MGR.lock();
    mgr.copy_attributes(dst_h, src_h)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_begin_capture(
    h: u64,
    mode: i32,
    out_cap_id: *mut u64,
) -> i32 {
    if out_cap_id.is_null() || !out_cap_id.is_aligned() {
        return crate::stream_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let mut mgr = G_STREAM_MGR.lock();
    match mgr.begin_capture(h, mode) {
        Ok(cid) => {
            unsafe { out_cap_id.write(cid) };
            crate::stream_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_end_capture(h: u64) -> i32 {
    let mut mgr = G_STREAM_MGR.lock();
    mgr.end_capture(h)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_invalidate_capture(h: u64) -> i32 {
    let mut mgr = G_STREAM_MGR.lock();
    mgr.invalidate_capture(h)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_get_capture_info(
    h: u64,
    out_state: *mut u32,
    out_cap_id: *mut u64,
    out_num_deps: *mut usize,
) -> i32 {
    let mgr = G_STREAM_MGR.lock();
    match mgr.get_capture_info(h) {
        Ok((st, cid, nd)) => {
            if !out_state.is_null() && out_state.is_aligned() {
                unsafe { out_state.write(st) };
            }
            if !out_cap_id.is_null() && out_cap_id.is_aligned() {
                unsafe { out_cap_id.write(cid) };
            }
            if !out_num_deps.is_null() && out_num_deps.is_aligned() {
                unsafe { out_num_deps.write(nd) };
            }
            crate::stream_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_update_capture_deps(
    h: u64,
    deps: *const u64,
    ndeps: usize,
    flags: u32,
) -> i32 {
    let Some(dep_slice) = (unsafe { slice_from_raw(deps, ndeps) }) else {
        return crate::stream_mgr::CUDA_ERROR_INVALID_VALUE;
    };
    let mut mgr = G_STREAM_MGR.lock();
    mgr.update_capture_deps(h, dep_slice, flags)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_get_capture_deps(
    h: u64,
    out_deps: *mut u64,
    cap: usize,
    out_count: *mut usize,
) -> i32 {
    let Some(dst) = (unsafe { slice_from_raw_mut(out_deps, cap) }) else {
        return crate::stream_mgr::CUDA_ERROR_INVALID_VALUE;
    };
    let mgr = G_STREAM_MGR.lock();
    match mgr.get_capture_deps(h, dst) {
        Ok(total) => {
            if !out_count.is_null() && out_count.is_aligned() {
                unsafe { out_count.write(total) };
            }
            crate::stream_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

// --- Module / Function FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_loading_mode() -> i32 {
    CU_MODULE_LAZY_LOADING
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_create(out_mod: *mut u64) -> i32 {
    if out_mod.is_null() || !out_mod.is_aligned() {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let mut mgr = G_MOD_MGR.lock();
    match mgr.create_mod() {
        Ok(h) => {
            unsafe { out_mod.write(h) };
            crate::module_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_is_valid(hmod: u64) -> i32 {
    let mgr = G_MOD_MGR.lock();
    i32::from(mgr.is_valid_mod(hmod))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_set_lazy(
    hmod: u64,
    comp_buf: u64,
    comp_len: usize,
    comp_sz: usize,
    uncomp_len: usize,
    comp_is_zstd: i32,
) -> i32 {
    let mut mgr = G_MOD_MGR.lock();
    mgr.set_lazy(hmod, comp_buf, comp_len, comp_sz, uncomp_len, comp_is_zstd)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_set_cubin(
    hmod: u64,
    cubin: u64,
    cubin_len: usize,
    owns_mem: i32,
) -> i32 {
    let mut mgr = G_MOD_MGR.lock();
    mgr.set_cubin(hmod, cubin, cubin_len, owns_mem)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_clear_comp_buf(hmod: u64) -> i32 {
    let mut mgr = G_MOD_MGR.lock();
    mgr.clear_comp_buf(hmod)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_get_info(hmod: u64, out_info: *mut GclModInfo) -> i32 {
    if out_info.is_null() || !out_info.is_aligned() {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let mgr = G_MOD_MGR.lock();
    match mgr.get_mod_info(hmod) {
        Ok(info) => {
            unsafe { out_info.write(info) };
            crate::module_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_set_sh_ht(
    hmod: u64,
    sh_ht: u64,
    sh_cap: u32,
    text_bloom2: *const u64,
    text_cnt: u32,
    single_text_name: u64,
) -> i32 {
    let bloom = if text_bloom2.is_null() {
        [0u64; 2]
    } else {
        let Some(b) = (unsafe { slice_from_raw(text_bloom2, 2) }) else {
            return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
        };
        [b[0], b[1]]
    };
    let mut mgr = G_MOD_MGR.lock();
    mgr.set_sh_ht(hmod, sh_ht, sh_cap, bloom, text_cnt, single_text_name)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_set_fn_ht(
    hmod: u64,
    fn_ht: u64,
    fn_cap: u32,
    fn_cnt: u32,
) -> i32 {
    let mut mgr = G_MOD_MGR.lock();
    mgr.set_fn_ht(hmod, fn_ht, fn_cap, fn_cnt)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_set_sym_bloom(
    hmod: u64,
    sym_bloom2: *const u64,
    has_syms: u32,
) -> i32 {
    let Some(b) = (unsafe { slice_from_raw(sym_bloom2, 2) }) else {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    };
    let mut mgr = G_MOD_MGR.lock();
    mgr.set_sym_bloom(hmod, [b[0], b[1]], has_syms)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_get_dev_const(
    hmod: u64,
    dev: i32,
    out_const: *mut GclModDevConst,
) -> i32 {
    if out_const.is_null() || !out_const.is_aligned() {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let mgr = G_MOD_MGR.lock();
    match mgr.get_dev_const(hmod, dev) {
        Ok(c) => {
            unsafe { out_const.write(c) };
            crate::module_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_set_dev_const(
    hmod: u64,
    dev: i32,
    inp: *const GclModDevConst,
) -> i32 {
    if inp.is_null() || !inp.is_aligned() {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let mut mgr = G_MOD_MGR.lock();
    mgr.set_dev_const(hmod, dev, unsafe { &*inp })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_unload(hmod: u64, out_plan: *mut GclModFreePlan) -> i32 {
    if out_plan.is_null() || !out_plan.is_aligned() {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let mut mgr = G_MOD_MGR.lock();
    match mgr.unload_mod(hmod) {
        Ok(plan) => {
            unsafe { out_plan.write(plan) };
            crate::module_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_drain_unloads(
    retiring_id: u64,
    out_items: *mut GclModUnloadItem,
    cap: usize,
) -> usize {
    let Some(dst) = (unsafe { slice_from_raw_mut(out_items, cap) }) else {
        return 0;
    };
    let mut mgr = G_MOD_MGR.lock();
    mgr.drain_unloads(retiring_id, dst)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_func_create(
    spec: *const GclFuncSpec,
    name: *const u8,
    name_len: usize,
    kparams: *const GclKernelParam,
    out_info: *mut GclFuncInfo,
) -> i32 {
    if spec.is_null() || !spec.is_aligned() || out_info.is_null() || !out_info.is_aligned() {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let Some(name_slice) = (unsafe { slice_from_raw(name, name_len) }) else {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    };
    let sp = unsafe { &*spec };
    let kp_slice = if sp.nparams == 0 || kparams.is_null() {
        &[]
    } else {
        let Some(k) = (unsafe { slice_from_raw(kparams, sp.nparams as usize) }) else {
            return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
        };
        k
    };
    let mut mgr = G_MOD_MGR.lock();
    match mgr.create_func(sp, name_slice, kp_slice) {
        Ok(info) => {
            let sidx = info.slot_idx as usize;
            if sidx < MAX_FUNCS && name_slice.len() < MAX_FUNC_NAME {
                unsafe {
                    let dst = &mut (*core::ptr::addr_of_mut!(G_FUNC_NAMES))[sidx];
                    dst[..name_slice.len()].copy_from_slice(name_slice);
                    dst[name_slice.len()] = 0;
                }
            }
            unsafe { out_info.write(info) };
            crate::module_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_func_find(
    hmod: u64,
    dev: i32,
    name: *const u8,
    name_len: usize,
    out_func: *mut u64,
) -> i32 {
    if out_func.is_null() || !out_func.is_aligned() {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let Some(name_slice) = (unsafe { slice_from_raw(name, name_len) }) else {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    };
    let mgr = G_MOD_MGR.lock();
    match mgr.find_func_by_name(hmod, dev, name_slice) {
        Some(fh) => {
            unsafe { out_func.write(fh) };
            crate::module_mgr::CUDA_SUCCESS
        }
        None => crate::module_mgr::CUDA_ERROR_NOT_FOUND,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_func_get_info(hfunc: u64, out_info: *mut GclFuncInfo) -> i32 {
    if out_info.is_null() || !out_info.is_aligned() {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let mgr = G_MOD_MGR.lock();
    match mgr.get_func_info(hfunc) {
        Ok(info) => {
            unsafe { out_info.write(info) };
            crate::module_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_func_get_name(hfunc: u64, out_name: *mut *const u8) -> i32 {
    if out_name.is_null() || !out_name.is_aligned() {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let mgr = G_MOD_MGR.lock();
    match mgr.get_func_info(hfunc) {
        Ok(info) => {
            let sidx = info.slot_idx as usize;
            if sidx >= MAX_FUNCS {
                return crate::module_mgr::CUDA_ERROR_INVALID_HANDLE;
            }
            let ptr = unsafe { (*core::ptr::addr_of!(G_FUNC_NAMES))[sidx].as_ptr() };
            unsafe { out_name.write(ptr) };
            crate::module_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_func_get_params(
    hfunc: u64,
    out_params: *mut GclKernelParam,
    cap: u32,
    out_nparams: *mut u32,
) -> i32 {
    let Some(dst) = (unsafe { slice_from_raw_mut(out_params, cap as usize) }) else {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    };
    let mgr = G_MOD_MGR.lock();
    match mgr.get_func_params(hfunc, dst) {
        Ok(np) => {
            if !out_nparams.is_null() && out_nparams.is_aligned() {
                unsafe { out_nparams.write(np) };
            }
            crate::module_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_func_param_count(hfunc: u64, out_count: *mut i32) -> i32 {
    if out_count.is_null() || !out_count.is_aligned() {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let mgr = G_MOD_MGR.lock();
    match mgr.get_func_param_count(hfunc) {
        Ok(cnt) => {
            unsafe { out_count.write(cnt) };
            crate::module_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_func_param_info(
    hfunc: u64,
    param_index: usize,
    out_offset: *mut usize,
    out_size: *mut usize,
) -> i32 {
    let mgr = G_MOD_MGR.lock();
    match mgr.get_func_param_info(hfunc, param_index) {
        Ok((off, sz)) => {
            if !out_offset.is_null() && out_offset.is_aligned() {
                unsafe { out_offset.write(off) };
            }
            if !out_size.is_null() && out_size.is_aligned() {
                unsafe { out_size.write(sz) };
            }
            crate::module_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_func_get_loaded_dev(
    hfunc: u64,
    dev: i32,
    out_prog_id: *mut u32,
    out_code_va: *mut u64,
    out_cb2_va: *mut u64,
) -> i32 {
    let mgr = G_MOD_MGR.lock();
    match mgr.get_func_loaded_dev(hfunc, dev) {
        Ok((pid, cva, cb2)) => {
            if !out_prog_id.is_null() && out_prog_id.is_aligned() {
                unsafe { out_prog_id.write(pid) };
            }
            if !out_code_va.is_null() && out_code_va.is_aligned() {
                unsafe { out_code_va.write(cva) };
            }
            if !out_cb2_va.is_null() && out_cb2_va.is_aligned() {
                unsafe { out_cb2_va.write(cb2) };
            }
            crate::module_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_func_set_loaded_dev(
    hfunc: u64,
    dev: i32,
    prog_id: u32,
    code_va: u64,
    cb2_va: u64,
) -> i32 {
    let mut mgr = G_MOD_MGR.lock();
    mgr.set_func_loaded_dev(hfunc, dev, prog_id, code_va, cb2_va)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_func_launch_prep(
    hfunc: u64,
    dev: i32,
    out_prep: *mut GclFuncLaunchPrep,
    out_params: *mut GclKernelParam,
    params_cap: u32,
) -> i32 {
    if out_prep.is_null() || !out_prep.is_aligned() {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let dst_params = if out_params.is_null() || params_cap == 0 {
        None
    } else {
        let Some(s) = (unsafe { slice_from_raw_mut(out_params, params_cap as usize) }) else {
            return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
        };
        Some(s)
    };
    let mgr = G_MOD_MGR.lock();
    match mgr.func_launch_prep(hfunc, dev, dst_params) {
        Ok(mut prep) => {
            let sidx = prep.info.slot_idx as usize;
            if sidx < MAX_FUNCS {
                prep.name_ptr =
                    unsafe { (*core::ptr::addr_of!(G_FUNC_NAMES))[sidx].as_ptr() as u64 };
            }
            unsafe { out_prep.write(prep) };
            crate::module_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_func_get_attr(
    hfunc: u64,
    attrib: i32,
    out_val: *mut i32,
) -> i32 {
    if out_val.is_null() || !out_val.is_aligned() {
        return crate::module_mgr::CUDA_ERROR_INVALID_VALUE;
    }
    let mgr = G_MOD_MGR.lock();
    match mgr.get_func_attribute(hfunc, attrib) {
        Ok(v) => {
            unsafe { out_val.write(v) };
            crate::module_mgr::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_func_set_attr(
    hfunc: u64,
    attrib: i32,
    value: i32,
    max_optin: i32,
) -> i32 {
    let mut mgr = G_MOD_MGR.lock();
    mgr.set_func_attribute(hfunc, attrib, value, max_optin)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_func_set_cache_cfg(hfunc: u64, config: i32) -> i32 {
    let mut mgr = G_MOD_MGR.lock();
    mgr.set_func_cache_cfg(hfunc, config)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_func_set_shmem_cfg(hfunc: u64, config: i32) -> i32 {
    let mut mgr = G_MOD_MGR.lock();
    mgr.set_func_shmem_cfg(hfunc, config)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mod_lookup_prog_name(dev: i32, pid: u32) -> *const u8 {
    let mgr = G_MOD_MGR.lock();
    match mgr.lookup_prog_name_slot(dev, pid) {
        Some(sidx) if sidx < MAX_FUNCS => {
            unsafe { (*core::ptr::addr_of!(G_FUNC_NAMES))[sidx].as_ptr() }
        }
        _ => core::ptr::null(),
    }
}

// --- VMM Manager FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_reserve_insert(
    dev: i32,
    va: u64,
    size: u64,
    drv_handle: u32,
) -> i32 {
    let mut mgr = G_VMM_MGR.lock();
    mgr.reserve_insert(dev, va, size, drv_handle)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_set_peer_bit(va: u64, peer_dev: i32, enable: i32) {
    let mut mgr = G_VMM_MGR.lock();
    mgr.set_peer_mask_bit(va, peer_dev, enable != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_clear_peer_dev(dev: i32) {
    let mut mgr = G_VMM_MGR.lock();
    mgr.clear_peer_bit_for_dev(dev);
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_begin_free_reserve(
    ptr: u64,
    size: u64,
    out_info: *mut VmmReserveFreeInfo,
) -> i32 {
    if out_info.is_null() || !out_info.is_aligned() {
        return 0;
    }
    let mut mgr = G_VMM_MGR.lock();
    match mgr.begin_free_reserve(ptr, size) {
        Some(info) => {
            unsafe { out_info.write(info) };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_unmap_next_in_range(
    dev: i32,
    ptr: u64,
    size: u64,
    out_rel: *mut VmmPhysReleaseOut,
) -> i32 {
    if out_rel.is_null() || !out_rel.is_aligned() {
        return 0;
    }
    let mut mgr = G_VMM_MGR.lock();
    match mgr.unmap_next_in_range(dev, ptr, size) {
        Some(rel) => {
            unsafe { out_rel.write(rel) };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_has_phys_slot() -> i32 {
    let mgr = G_VMM_MGR.lock();
    i32::from(mgr.has_phys_slot())
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_create_phys(
    dev: i32,
    drv_handle: u64,
    phys_pa: u64,
    size: u64,
    alloc_type: u32,
    handle_types: u32,
    out_handle: *mut u64,
) -> i32 {
    if out_handle.is_null() || !out_handle.is_aligned() {
        return crate::vmm_pool::CUDA_ERROR_INVALID_VALUE;
    }
    let mut mgr = G_VMM_MGR.lock();
    match mgr.create_phys(dev, drv_handle, phys_pa, size, alloc_type, handle_types) {
        Ok(h) => {
            unsafe { out_handle.write(h) };
            crate::vmm_pool::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_release_phys(
    handle: u64,
    out_rel: *mut VmmPhysReleaseOut,
) -> i32 {
    if out_rel.is_null() || !out_rel.is_aligned() {
        return crate::vmm_pool::CUDA_ERROR_INVALID_VALUE;
    }
    let mut mgr = G_VMM_MGR.lock();
    match mgr.release_phys(handle) {
        Ok(rel) => {
            unsafe { out_rel.write(rel) };
            crate::vmm_pool::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_map(
    ptr: u64,
    size: u64,
    offset: u64,
    handle: u64,
    flags: u64,
) -> i32 {
    let mut mgr = G_VMM_MGR.lock();
    mgr.map(ptr, size, offset, handle, flags)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_validate_unmap_range(ptr: u64, size: u64) -> i32 {
    let mgr = G_VMM_MGR.lock();
    mgr.validate_unmap_range(ptr, size)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_validate_update(
    ptr: u64,
    size: u64,
    descs: *const VmmAccessDesc,
    count: usize,
    ndevs: i32,
    unmap: i32,
    out_seen: *mut u64,
    out_rw: *mut u64,
) -> i32 {
    if out_seen.is_null()
        || !out_seen.is_aligned()
        || out_rw.is_null()
        || !out_rw.is_aligned()
    {
        return crate::vmm_pool::CUDA_ERROR_INVALID_VALUE;
    }
    let desc_slice = if unmap != 0 || count == 0 {
        &[]
    } else {
        let Some(d) = (unsafe { slice_from_raw(descs, count) }) else {
            return crate::vmm_pool::CUDA_ERROR_INVALID_VALUE;
        };
        d
    };
    let mgr = G_VMM_MGR.lock();
    match mgr.validate_update(ptr, size, desc_slice, ndevs, unmap != 0) {
        Ok((seen, rw)) => {
            unsafe {
                out_seen.write(seen);
                out_rw.write(rw);
            }
            crate::vmm_pool::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_pop_peer_mask(
    ptr: u64,
    size: u64,
    out_info: *mut VmmReserveFreeInfo,
) -> i32 {
    if out_info.is_null() || !out_info.is_aligned() {
        return 0;
    }
    let mut mgr = G_VMM_MGR.lock();
    match mgr.pop_overlapping_peer_mask(ptr, size) {
        Some(info) => {
            unsafe { out_info.write(info) };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_next_update_op(
    ptr: u64,
    size: u64,
    seen: u64,
    rw: u64,
    unmap: i32,
    io_cursor: *mut usize,
    out_step: *mut VmmUpdateStep,
) -> i32 {
    if io_cursor.is_null()
        || !io_cursor.is_aligned()
        || out_step.is_null()
        || !out_step.is_aligned()
    {
        return 0;
    }
    let mut cursor = unsafe { *io_cursor };
    let mgr = G_VMM_MGR.lock();
    let res = match mgr.next_update_op(ptr, size, seen, rw, unmap != 0, &mut cursor) {
        Some(step) => {
            unsafe { out_step.write(step) };
            1
        }
        None => 0,
    };
    unsafe { *io_cursor = cursor };
    res
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_commit_update_op(
    map_slot: u32,
    target_access: u32,
    unmap: i32,
    out_rel: *mut VmmPhysReleaseOut,
) -> i32 {
    if out_rel.is_null() || !out_rel.is_aligned() {
        return 0;
    }
    let mut mgr = G_VMM_MGR.lock();
    let rel = mgr.commit_update_op(map_slot, target_access, unmap != 0);
    unsafe { out_rel.write(rel) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_get_access(
    ptr: u64,
    loc_type: u32,
    loc_dev: i32,
    ndevs: i32,
    out_flags: *mut u64,
) -> i32 {
    if out_flags.is_null() || !out_flags.is_aligned() {
        return crate::vmm_pool::CUDA_ERROR_INVALID_VALUE;
    }
    let mgr = G_VMM_MGR.lock();
    match mgr.get_access(ptr, loc_type, loc_dev, ndevs) {
        Ok(f) => {
            unsafe { out_flags.write(f) };
            crate::vmm_pool::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_retain_handle(va: u64, out_handle: *mut u64) -> i32 {
    if out_handle.is_null() || !out_handle.is_aligned() {
        return crate::vmm_pool::CUDA_ERROR_INVALID_VALUE;
    }
    let mut mgr = G_VMM_MGR.lock();
    match mgr.retain_alloc_handle(va) {
        Ok(h) => {
            unsafe { out_handle.write(h) };
            crate::vmm_pool::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_mgr_get_alloc_props(
    handle: u64,
    out_props: *mut VmmAllocPropsOut,
) -> i32 {
    if out_props.is_null() || !out_props.is_aligned() {
        return crate::vmm_pool::CUDA_ERROR_INVALID_VALUE;
    }
    let mgr = G_VMM_MGR.lock();
    match mgr.get_alloc_props(handle) {
        Ok(p) => {
            unsafe { out_props.write(p) };
            crate::vmm_pool::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ptx_rewrite_entries(
    src: *const u8,
    src_len: usize,
    mode: u32,
    out: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
    out_rewritten: *mut u32,
) -> i32 {
    if src.is_null() || out.is_null() || out_len.is_null() {
        return 1;
    }
    let src_s = unsafe { core::slice::from_raw_parts(src, src_len) };
    let out_s = unsafe { core::slice::from_raw_parts_mut(out, out_cap) };
    let m = crate::ptx_jit_opt::PtxRewriteMode::from_u32(mode);
    match crate::ptx_jit_opt::ptx_rewrite_entries(src_s, m, out_s) {
        Some((w, cnt)) => {
            unsafe {
                *out_len = w;
                if !out_rewritten.is_null() {
                    *out_rewritten = cnt;
                }
            }
            0
        }
        None => 2,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_cubin_ptx_metrics(
    cubin: *const u8,
    cubin_len: usize,
    out: *mut crate::ptx_jit_opt::CubinPtxMetrics,
) -> i32 {
    if cubin.is_null() || out.is_null() {
        return 1;
    }
    let s = unsafe { core::slice::from_raw_parts(cubin, cubin_len) };
    match crate::ptx_jit_opt::cubin_extract_metrics(s) {
        Some(m) => {
            unsafe { *out = m; }
            0
        }
        None => 2,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ptx_prefer_candidate(
    base: *const crate::ptx_jit_opt::CubinPtxMetrics,
    cand: *const crate::ptx_jit_opt::CubinPtxMetrics,
) -> i32 {
    if base.is_null() || cand.is_null() {
        return 0;
    }
    let b = unsafe { *base };
    let c = unsafe { *cand };
    if crate::ptx_jit_opt::should_prefer_candidate(b, c) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ptx_alt_symbol(
    name: *const u8,
    name_len: usize,
    mode: u32,
    out: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> i32 {
    if name.is_null() || out.is_null() || out_len.is_null() {
        return 1;
    }
    let ns = unsafe { core::slice::from_raw_parts(name, name_len) };
    let os = unsafe { core::slice::from_raw_parts_mut(out, out_cap) };
    let m = crate::ptx_jit_opt::PtxRewriteMode::from_u32(mode);
    match crate::ptx_jit_opt::symbol_alt_name(ns, m, os) {
        Some(n) => {
            unsafe { *out_len = n; }
            0
        }
        None => 2,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ptx_rewrite_entries_masked(
    src: *const u8,
    src_len: usize,
    mode: u32,
    mask: u64,
    out: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
    out_rewritten: *mut u32,
) -> i32 {
    if src.is_null() || out.is_null() || out_len.is_null() {
        return 1;
    }
    let src_s = unsafe { core::slice::from_raw_parts(src, src_len) };
    let out_s = unsafe { core::slice::from_raw_parts_mut(out, out_cap) };
    let m = crate::ptx_jit_opt::PtxRewriteMode::from_u32(mode);
    match crate::ptx_jit_opt::ptx_rewrite_entries_masked(src_s, m, mask, out_s) {
        Some((w, cnt)) => {
            unsafe {
                *out_len = w;
                if !out_rewritten.is_null() {
                    *out_rewritten = cnt;
                }
            }
            0
        }
        None => 2,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ptx_per_kernel_mask(
    ptx_src: *const u8,
    ptx_len: usize,
    base_cubin: *const u8,
    base_len: usize,
    cand_cubin: *const u8,
    cand_len: usize,
    mode: u32,
    out: *mut crate::ptx_jit_opt::PerKernelGuardResult,
) -> i32 {
    if ptx_src.is_null() || base_cubin.is_null() || cand_cubin.is_null() || out.is_null() {
        return 1;
    }
    let ps = unsafe { core::slice::from_raw_parts(ptx_src, ptx_len) };
    let bc = unsafe { core::slice::from_raw_parts(base_cubin, base_len) };
    let cc = unsafe { core::slice::from_raw_parts(cand_cubin, cand_len) };
    let m = crate::ptx_jit_opt::PtxRewriteMode::from_u32(mode);
    match crate::ptx_jit_opt::per_kernel_guard_select(ps, bc, cc, m) {
        Some(r) => {
            unsafe { *out = r; }
            0
        }
        None => 2,
    }
}
static G_PTX_CACHE: crate::spinlock::SpinLock<crate::ptx_jit_opt::PtxCacheIndex> =
    crate::spinlock::SpinLock::new(crate::ptx_jit_opt::PtxCacheIndex::new());

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ptx_cache_lookup(
    hash: u64,
    sm: u32,
    opt_mode: u32,
    out_ptr: *mut u64,
    out_len: *mut usize,
) -> i32 {
    if out_ptr.is_null() || out_len.is_null() {
        return 0;
    }
    let mut g = G_PTX_CACHE.lock();
    match g.lookup(hash, sm, opt_mode) {
        Some((p, l)) => {
            unsafe {
                *out_ptr = p;
                *out_len = l;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ptx_cache_insert(
    hash: u64,
    sm: u32,
    opt_mode: u32,
    ptr: u64,
    len: usize,
    out_evicted_ptr: *mut u64,
) -> i32 {
    let mut g = G_PTX_CACHE.lock();
    let evicted = g.insert(hash, sm, opt_mode, ptr, len);
    if !out_evicted_ptr.is_null() {
        unsafe { *out_evicted_ptr = evicted; }
    }
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_aux_release_plan(
    kind: u8,
    flags: u8,
    src: u64,
    dst: u64,
    out: *mut GclAuxReleasePlan,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe {
        *out = plan_aux_release(kind, flags, src, dst);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_alloc_slot_plan(
    has_graph: i32,
    current_count: u32,
    max_nodes: u32,
    out: *mut GclSlotAllocPlan,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe {
        *out = plan_alloc_slot(has_graph != 0, current_count, max_nodes);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_clone_aux_flags(
    kind: u8,
    src_flags: u8,
    src: u64,
    dst: u64,
    len: u64,
    w: u32,
    h: u32,
    out: *mut GclAuxClonePlan,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe {
        *out = plan_clone_aux_flags(kind, src_flags, src, dst, len, w, h);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_exec_update_plan(
    inp: *const GclGraphExecUpdateInput,
    out: *mut GclGraphExecUpdatePlan,
) -> i32 {
    if inp.is_null() || !inp.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let i = unsafe { &*inp };
    if i.old_node_count != i.new_node_count || i.old_edge_count != i.new_edge_count {
        let plan = plan_graph_exec_update(
            i.old_node_count,
            i.new_node_count,
            i.old_edge_count,
            i.new_edge_count,
            &[],
            &[],
            &[],
            &[],
            i.aux_stride as usize,
            i.aux_kind_off as usize,
            i.aux_orig_kind_off as usize,
            &[],
            &[],
            &[],
            &[],
        );
        unsafe { *out = plan };
        return 1;
    }
    if i.old_node_count > crate::graph_store::GCL_MAX_GRAPH_NODES
        || i.old_edge_count > crate::graph_store::GCL_MAX_GRAPH_EDGES
    {
        let plan = plan_graph_exec_update(
            i.old_node_count,
            i.new_node_count,
            i.old_edge_count,
            i.new_edge_count,
            &[],
            &[],
            &[],
            &[],
            i.aux_stride as usize,
            i.aux_kind_off as usize,
            i.aux_orig_kind_off as usize,
            &[],
            &[],
            &[],
            &[],
        );
        unsafe { *out = plan };
        return 1;
    }
    let ec = i.old_edge_count as usize;
    let nc = i.old_node_count as usize;
    let Some(old_edges) = (unsafe { slice_from_raw(i.old_edges, ec) }) else {
        return 0;
    };
    let Some(new_edges) = (unsafe { slice_from_raw(i.new_edges, ec) }) else {
        return 0;
    };
    let (old_aux, new_aux, old_stream, new_stream, old_xdep, new_xdep) = if nc == 0 {
        (&[][..], &[][..], &[][..], &[][..], &[][..], &[][..])
    } else {
        let stride = i.aux_stride as usize;
        let Some(aux_bytes) = nc.checked_mul(stride) else {
            return 0;
        };
        if stride == 0 || (i.aux_kind_off as usize) >= stride || (i.aux_orig_kind_off as usize) >= stride {
            return 0;
        }
        let Some(oa) = (unsafe { slice_from_raw(i.old_aux, aux_bytes) }) else {
            return 0;
        };
        let Some(na) = (unsafe { slice_from_raw(i.new_aux, aux_bytes) }) else {
            return 0;
        };
        let Some(os) = (unsafe { slice_from_raw(i.old_node_stream, nc) }) else {
            return 0;
        };
        let Some(ns) = (unsafe { slice_from_raw(i.new_node_stream, nc) }) else {
            return 0;
        };
        let Some(ox) = (unsafe { slice_from_raw(i.old_node_max_xdep, nc) }) else {
            return 0;
        };
        let Some(nx) = (unsafe { slice_from_raw(i.new_node_max_xdep, nc) }) else {
            return 0;
        };
        (oa, na, os, ns, ox, nx)
    };
    let plan = plan_graph_exec_update(
        i.old_node_count,
        i.new_node_count,
        i.old_edge_count,
        i.new_edge_count,
        old_edges,
        new_edges,
        old_aux,
        new_aux,
        i.aux_stride as usize,
        i.aux_kind_off as usize,
        i.aux_orig_kind_off as usize,
        old_stream,
        new_stream,
        old_xdep,
        new_xdep,
    );
    unsafe { *out = plan };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_validate_capture_mode(
    op: u32,
    cur_state: u32,
    mode: i32,
    stream_matches_origin: i32,
    stream_is_captured: i32,
    has_graph_arg: i32,
    out: *mut GclCaptureModePlan,
) -> i32 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe {
        *out = validate_capture_mode(
            op,
            cur_state,
            mode,
            stream_matches_origin != 0,
            stream_is_captured != 0,
            has_graph_arg != 0,
        );
    }
    1
}


// ===== Per-device VRAM recycling cache FFI =====

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_vram_cache_try_pop(
    dev_idx: u32,
    min_size: u64,
    max_size: u64,
    out_buf_id: *mut u32,
    out_va: *mut u64,
    out_size: *mut u64,
) -> u8 {
    if out_buf_id.is_null() || out_va.is_null() || out_size.is_null() {
        return 0;
    }
    let Some(entry) = crate::vram_cache::try_pop(dev_idx as usize, min_size, max_size) else {
        return 0;
    };
    unsafe {
        *out_buf_id = entry.buf_id;
        *out_va = entry.va;
        *out_size = entry.size;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_vram_cache_try_pop_pa(
    dev_idx: u32,
    min_size: u64,
    max_size: u64,
    out_buf_id: *mut u32,
    out_va: *mut u64,
    out_vram_pa: *mut u64,
    out_size: *mut u64,
) -> u8 {
    if out_buf_id.is_null() || out_va.is_null() || out_vram_pa.is_null() || out_size.is_null() {
        return 0;
    }
    let Some(entry) = crate::vram_cache::try_pop(dev_idx as usize, min_size, max_size) else {
        return 0;
    };
    unsafe {
        *out_buf_id = entry.buf_id;
        *out_va = entry.va;
        *out_vram_pa = entry.vram_pa;
        *out_size = entry.size;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_vram_cache_try_push(
    dev_idx: u32,
    buf_id: u32,
    va: u64,
    size: u64,
) -> u8 {
    if crate::vram_cache::try_push(dev_idx as usize, buf_id, va, 0, size) {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_vram_cache_try_push_pa(
    dev_idx: u32,
    buf_id: u32,
    va: u64,
    vram_pa: u64,
    size: u64,
) -> u8 {
    if crate::vram_cache::try_push(dev_idx as usize, buf_id, va, vram_pa, size) {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_vram_cache_drain_dev(
    dev_idx: u32,
    out_buf_ids: *mut u32,
    cap: usize,
) -> usize {
    if out_buf_ids.is_null() || cap == 0 {
        return 0;
    }
    let out = unsafe { slice::from_raw_parts_mut(out_buf_ids, cap) };
    crate::vram_cache::drain_dev(dev_idx as usize, out)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vram_cache_cached_bytes(dev_idx: u32) -> u64 {
    crate::vram_cache::cached_bytes(dev_idx as usize)
}

// --- tex_ops FFI (hardware TIC/TSC slot table, texture/surface/array/mipmap orchestration) ---

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_tex_obj_create(
    dev_idx: i32,
    res_desc: *const u8,
    tex_desc: *const u8,
    view_desc: *const u8,
    arr_view: *const crate::tex_ops::GclRsArrayView,
    out: *mut crate::tex_ops::GclRsTexCreateOut,
) -> i32 {
    if res_desc.is_null() || tex_desc.is_null() || out.is_null() {
        return crate::tex_ops::CUDA_ERROR_INVALID_VALUE;
    }
    let rd = unsafe { &*(res_desc as *const [u8; crate::tex_ops::DESC_BYTES]) };
    let td = unsafe { &*(tex_desc as *const [u8; crate::tex_ops::DESC_BYTES]) };
    let vd = if view_desc.is_null() {
        None
    } else {
        Some(unsafe { &*(view_desc as *const [u8; crate::tex_ops::DESC_BYTES]) })
    };
    let av = if arr_view.is_null() {
        None
    } else {
        Some(unsafe { &*arr_view })
    };
    match crate::tex_ops::global_tex_create(dev_idx, rd, td, vd, av) {
        Ok(res) => {
            unsafe { *out = res };
            crate::tex_ops::CUDA_SUCCESS
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_tex_obj_destroy(tex_handle: u64) -> i32 {
    crate::tex_ops::global_tex_destroy(tex_handle)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_tex_obj_get_res_desc(
    tex_handle: u64,
    out_desc80: *mut u8,
) -> i32 {
    if out_desc80.is_null() {
        return crate::tex_ops::CUDA_ERROR_INVALID_VALUE;
    }
    let out = unsafe { &mut *(out_desc80 as *mut [u8; crate::tex_ops::DESC_BYTES]) };
    crate::tex_ops::global_tex_get_res_desc(tex_handle, out)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_tex_obj_get_tex_desc(
    tex_handle: u64,
    out_desc80: *mut u8,
) -> i32 {
    if out_desc80.is_null() {
        return crate::tex_ops::CUDA_ERROR_INVALID_VALUE;
    }
    let out = unsafe { &mut *(out_desc80 as *mut [u8; crate::tex_ops::DESC_BYTES]) };
    crate::tex_ops::global_tex_get_tex_desc(tex_handle, out)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_tex_obj_get_view_desc(
    tex_handle: u64,
    out_desc80: *mut u8,
) -> i32 {
    if out_desc80.is_null() {
        return crate::tex_ops::CUDA_ERROR_INVALID_VALUE;
    }
    let out = unsafe { &mut *(out_desc80 as *mut [u8; crate::tex_ops::DESC_BYTES]) };
    crate::tex_ops::global_tex_get_view_desc(tex_handle, out)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_surf_obj_prepare(
    dev_idx: i32,
    res_desc: *const u8,
    arr_view: *const crate::tex_ops::GclRsArrayView,
    out: *mut crate::tex_ops::GclRsSurfCreateOut,
) -> i32 {
    if res_desc.is_null() || out.is_null() {
        return crate::tex_ops::CUDA_ERROR_INVALID_VALUE;
    }
    let rd = unsafe { &*(res_desc as *const [u8; crate::tex_ops::DESC_BYTES]) };
    let av = if arr_view.is_null() {
        None
    } else {
        Some(unsafe { &*arr_view })
    };
    unsafe { *out = crate::tex_ops::global_surf_prepare(dev_idx, rd, av) };
    crate::tex_ops::CUDA_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_surf_obj_release(tic_idx: u32) {
    crate::tex_ops::global_surf_release(tic_idx);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_array_plan_create(
    width: usize,
    height: usize,
    depth: usize,
    fmt: u32,
    channels_raw: u32,
    flags: u32,
    out_plan: *mut crate::tex_ops::GclRsArrayPlan,
) -> i32 {
    if out_plan.is_null() {
        return crate::tex_ops::CUDA_ERROR_INVALID_VALUE;
    }
    match crate::tex_ops::plan_array_create(width, height, depth, fmt, channels_raw, flags) {
        Ok(plan) => {
            unsafe { *out_plan = plan };
            crate::tex_ops::CUDA_SUCCESS
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_array_plan_mipmap(
    width: usize,
    height: usize,
    depth: usize,
    fmt: u32,
    channels_raw: u32,
    flags: u32,
    num_levels: u32,
    out_levels16: *mut crate::tex_ops::GclRsArrayPlan,
) -> i32 {
    if out_levels16.is_null() {
        return crate::tex_ops::CUDA_ERROR_INVALID_VALUE;
    }
    let out = unsafe {
        &mut *(out_levels16
            as *mut [crate::tex_ops::GclRsArrayPlan; crate::tex_ops::MAX_MIPMAP_LEVELS])
    };
    match crate::tex_ops::plan_mipmap_levels(
        width,
        height,
        depth,
        fmt,
        channels_raw,
        flags,
        num_levels,
        out,
    ) {
        Ok(_) => crate::tex_ops::CUDA_SUCCESS,
        Err(rc) => rc,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_launch_params_handles_kernel_params_valid_extra_and_malformed_extra() {
        let kps = [
            GclKernelParam { ord: 0, off: 0, sz: 8 },
            GclKernelParam { ord: 1, off: 8, sz: 4 },
        ];
        let a0: u64 = 0x1122_3344_5566_7788;
        let a1: u32 = 0xAABB_CCDD;
        let ptrs: [*const u8; 2] = [(&a0 as *const u64) as *const u8, (&a1 as *const u32) as *const u8];
        let mut out = [0u8; 32];
        let mut pb = 12u32;
        unsafe {
            gcl_cuda_rs_pack_launch_params(
                out.as_mut_ptr(),
                out.len(),
                kps.as_ptr(),
                2,
                ptrs.as_ptr(),
                core::ptr::null(),
                &mut pb,
            );
        }
        assert_eq!(&out[0..8], &a0.to_le_bytes());
        assert_eq!(&out[8..12], &a1.to_le_bytes());

        // Valid extra tag list (BUFFER_SIZE before BUFFER_POINTER)
        let raw_buf = [9u8, 8, 7, 6, 5, 4];
        let raw_sz: usize = raw_buf.len();
        let extra_ok: [*const u8; 5] = [
            2usize as *const u8,
            (&raw_sz as *const usize) as *const u8,
            1usize as *const u8,
            raw_buf.as_ptr(),
            core::ptr::null(),
        ];
        let mut out2 = [0u8; 16];
        let mut pb2 = 0u32;
        unsafe {
            gcl_cuda_rs_pack_launch_params(
                out2.as_mut_ptr(),
                out2.len(),
                core::ptr::null(),
                0,
                core::ptr::null(),
                extra_ok.as_ptr(),
                &mut pb2,
            );
        }
        assert_eq!(pb2, 6);
        assert_eq!(&out2[..6], &raw_buf);

        // Malformed extra { 1, NULL, GARBAGE } and { 2, NULL, GARBAGE } never step past NULL or crash!
        let bad1: [*const u8; 3] = [1usize as *const u8, core::ptr::null(), 0xDEADusize as *const u8];
        let bad2: [*const u8; 3] = [2usize as *const u8, core::ptr::null(), 0xDEADusize as *const u8];
        let mut out3 = [0u8; 16];
        let mut pb3 = 0u32;
        unsafe {
            gcl_cuda_rs_pack_launch_params(
                out3.as_mut_ptr(),
                out3.len(),
                core::ptr::null(),
                0,
                core::ptr::null(),
                bad1.as_ptr(),
                &mut pb3,
            );
            gcl_cuda_rs_pack_launch_params(
                out3.as_mut_ptr(),
                out3.len(),
                core::ptr::null(),
                0,
                core::ptr::null(),
                bad2.as_ptr(),
                &mut pb3,
            );
        }
        assert_eq!(pb3, 0);
    }

    #[test]
    fn launch_pack_ffi_roundtrip_and_null_safety() {
        use crate::launch_pack::{
            GclExtCb0Layout, GclExtraParamBuf, GclGlobEvict, GclLaunchAttrRaw, GclLaunchDims,
            CU_LAUNCH_ATTRIBUTE_CLUSTER_DIMENSION,
        };
        use core::ptr;

        // 1. Launch dims validation
        assert_eq!(gcl_cuda_rs_validate_launch_dims(ptr::null()), 1);
        let mut dims = GclLaunchDims {
            gx: 8,
            gy: 2,
            gz: 1,
            bx: 256,
            by: 1,
            bz: 1,
            dyn_smem: 16_384,
            static_smem: 1024,
            cluster_x: 2,
            cluster_y: 1,
            cluster_z: 1,
            cc_major: 9,
            cc_minor: 0,
            max_smem_override: 0,
            non_portable_cluster: 0,
            pad: 0,
        };
        assert_eq!(gcl_cuda_rs_validate_launch_dims(&dims), 0);
        dims.cc_major = 8; // pre-Hopper rejects cluster > 1
        assert_eq!(gcl_cuda_rs_validate_launch_dims(&dims), 1);

        // 2. Launch attributes parsing
        let mut attr = GclLaunchAttrRaw::default();
        attr.id = CU_LAUNCH_ATTRIBUTE_CLUSTER_DIMENSION;
        attr.value[0..4].copy_from_slice(&4u32.to_le_bytes());
        attr.value[4..8].copy_from_slice(&2u32.to_le_bytes());
        attr.value[8..12].copy_from_slice(&1u32.to_le_bytes());
        let (mut cx, mut cy, mut cz, mut np) = (0u32, 0u32, 0u32, 0u32);
        assert_eq!(
            gcl_cuda_rs_parse_launch_attrs(&attr, 1, &mut cx, &mut cy, &mut cz, &mut np),
            0
        );
        assert_eq!((cx, cy, cz, np), (4, 2, 1, 0));
        assert_eq!(
            gcl_cuda_rs_parse_launch_attrs(ptr::null(), 1, &mut cx, &mut cy, &mut cz, &mut np),
            1
        );

        // 3. Extra buffer parser
        let payload = [1u8, 2, 3, 4];
        let sz: usize = payload.len();
        let extra: [*const u8; 5] = [
            1usize as *const u8,
            payload.as_ptr(),
            2usize as *const u8,
            (&sz as *const usize) as *const u8,
            ptr::null(),
        ];
        let mut parsed = GclExtraParamBuf::default();
        unsafe {
            assert_eq!(gcl_cuda_rs_parse_launch_extra(extra.as_ptr(), &mut parsed), 1);
        }
        assert_eq!(parsed.valid, 1);
        assert_eq!(parsed.buf_ptr, payload.as_ptr() as usize);
        assert_eq!(parsed.buf_size, 4);

        // 4. Extended CB0 layout
        let mut cb0 = GclExtCb0Layout::default();
        assert_eq!(gcl_cuda_rs_ext_cb0_layout(0, 512, &mut cb0), 1);
        assert_eq!(cb0.cboff, 0x160);
        assert_eq!(cb0.total_cb0, 0x400);

        // 5. Const3 & global init range validation
        let sym = crate::fatbin::Elf64SymbolInfo {
            st_value: 32,
            st_size: 16,
            sec_offset: 64,
            sec_size: 128,
            sec_type: 1,
            st_shndx: 2,
            st_info: 1,
            is_constant3: 1,
        };
        assert_eq!(gcl_cuda_rs_validate_const3_sym(&sym, 512), 1);
        let (mut ioff, mut ilen) = (0usize, 0usize);
        assert_eq!(
            gcl_cuda_rs_global_init_copy_range(&sym, 512, &mut ioff, &mut ilen),
            1
        );
        assert_eq!((ioff, ilen), (96, 16));

        // 6. Global symbol cache FFI roundtrip
        gcl_cuda_rs_glob_cache_clear();
        let name = b"dev_const_tbl";
        assert_eq!(
            gcl_cuda_rs_glob_cache_insert(0xCAFE, 0, name.as_ptr(), name.len(), 0x1000_2000, 64),
            1
        );
        let (mut va, mut gsz) = (0u64, 0usize);
        assert_eq!(
            gcl_cuda_rs_glob_cache_lookup(0xCAFE, 0, name.as_ptr(), name.len(), &mut va, &mut gsz),
            1
        );
        assert_eq!((va, gsz), (0x1000_2000, 64));
        let mut ev = [GclGlobEvict::default(); 4];
        assert_eq!(gcl_cuda_rs_glob_cache_drain_module(0xCAFE, ev.as_mut_ptr(), 4), 1);
        assert_eq!(ev[0].va, 0x1000_2000);
        assert_eq!(ev[0].dev, 0);
        assert_eq!(
            gcl_cuda_rs_glob_cache_lookup(0xCAFE, 0, name.as_ptr(), name.len(), &mut va, &mut gsz),
            0
        );
    }

    #[test]
    fn m2_ffi_null_safety_and_roundtrips() {
        use core::ptr;
        unsafe {
            gcl_cuda_rs_uva_clear();
            assert_eq!(gcl_cuda_rs_uva_insert(1, 0, 0x7000_0000, 0x1000, 0x90_0000_0000, 1), 1);
            let mut gva = 0u64;
            let mut hb = 0u64;
            assert_eq!(gcl_cuda_rs_uva_lookup_host(0, 0x7000_0100, 8, &mut gva, &mut hb), 1);
            assert_eq!(gva, 0x90_0000_0100);
            assert_eq!(hb, 0x7000_0000);
            let mut hp = 0u64;
            let mut fl = 0u32;
            assert_eq!(gcl_cuda_rs_uva_lookup_gpu(0, 0x90_0000_0100, 8, &mut hp, &mut fl), 1);
            assert_eq!(hp, 0x7000_0100);
            assert_eq!(fl, 1);
            let (mut hlo, mut hhi, mut plo, mut phi) = (0u64, 0u64, 0u64, 0u64);
            assert_eq!(gcl_cuda_rs_uva_bounds(&mut hlo, &mut hhi, &mut plo, &mut phi), 1);
            assert_eq!((hlo, hhi, plo, phi), (0x7000_0000, 0x7000_1000, 0x90_0000_0000, 0x90_0000_1000));
            assert_eq!(gcl_cuda_rs_uva_remove_slot(1), 1);
            gcl_cuda_rs_uva_clear();
        }

        assert_eq!(gcl_cuda_rs_peer_can_access(ptr::null()), 0);
        let mut val = -1i32;
        assert_eq!(gcl_cuda_rs_peer_get_attribute(ptr::null(), 1, &mut val), 1);
        let mut peer_pa = 0u64;
        assert_eq!(gcl_cuda_rs_peer_import_offset(0x2000_0000, 4096, 0x700_0000_0000, 0x2000_0000, 256 << 20, 0, 0, &mut peer_pa), 0);
        assert_eq!(gcl_cuda_rs_peer_import_offset(0x2000_0000, 4096, 0x700_0000_0000, 0x2000_0000, 256 << 20, 0, 1, &mut peer_pa), 1);
        assert_eq!(peer_pa, 0x700_0000_0000);

        assert_eq!(gcl_cuda_rs_event_validate_create(0), 0);
        assert_eq!(gcl_cuda_rs_event_validate_create(4), 1);
        let mut ms = 0.0f32;
        assert_eq!(gcl_cuda_rs_event_elapsed_ms(0, 1000, 1000, 0, 0, 1, 1, 0, 0, &mut ms), 0);
        assert!((ms - 1000.0).abs() < 1e-3);
        assert_eq!(gcl_cuda_rs_event_wait_plan(ptr::null()), crate::event_state::EVENT_WAIT_INVALID_HANDLE);

        let mut pitch = 0usize;
        let mut total = 0usize;
        assert_eq!(gcl_cuda_rs_array_validate_dims(16, 8, 1, 0x20, 4, 0, &mut pitch, &mut total), 0);
        assert_eq!((pitch, total), (256, 2048));
        assert_eq!(gcl_cuda_rs_tex_build_tic_tsc(ptr::null(), ptr::null(), 0, ptr::null_mut(), ptr::null_mut()), 1);
    }

    #[test]
    fn m4_ffi_stream_module_vmm_null_guards_and_roundtrips() {
        use core::ptr;

        // Stream FFI null guards & lifecycle
        G_STREAM_MGR.lock().clear();
        assert_eq!(gcl_cuda_rs_stream_create(0, 0, 0, ptr::null_mut()), 1);
        assert_eq!(gcl_cuda_rs_stream_is_valid(0), 0);
        assert_eq!(gcl_cuda_rs_stream_is_valid(1), 0);
        assert_eq!(gcl_cuda_rs_stream_is_valid(2), 0);
        assert_eq!(gcl_cuda_rs_stream_is_valid(4096), 0);
        assert_eq!(gcl_cuda_rs_stream_batch_mem_target(0, 2, ptr::null_mut()), 1);
        let mut sinfo = GclStreamInfo::default();
        assert_eq!(gcl_cuda_rs_stream_create(1, 1, -10, &mut sinfo), 0);
        assert!(sinfo.handle > 4096);
        assert_eq!(gcl_cuda_rs_stream_is_valid(sinfo.handle), 1);
        assert_eq!(gcl_cuda_rs_stream_is_nonblocking(sinfo.handle), 1);
        let mut bdev = -1;
        assert_eq!(gcl_cuda_rs_stream_batch_mem_target(sinfo.handle, 0, &mut bdev), 0);
        assert_eq!(bdev, 1);
        assert_eq!(gcl_cuda_rs_stream_begin_destroy(sinfo.handle, &mut sinfo), 1);
        assert_eq!(gcl_cuda_rs_stream_finish_destroy(sinfo.handle), 1);
        assert_eq!(gcl_cuda_rs_stream_batch_mem_target(sinfo.handle, 0, &mut bdev), 400);

        // Module FFI null guards & lifecycle
        G_MOD_MGR.lock().clear();
        assert_eq!(gcl_cuda_rs_mod_loading_mode(), 2);
        assert_eq!(gcl_cuda_rs_mod_create(ptr::null_mut()), 1);
        let mut mh = 0u64;
        assert_eq!(gcl_cuda_rs_mod_create(&mut mh), 0);
        assert_eq!(gcl_cuda_rs_mod_is_valid(mh), 1);
        let spec = GclFuncSpec {
            mod_handle: mh,
            text_ptr: 0x2000,
            text_sz: 128,
            dev: 0,
            regs: 24,
            barriers: 1,
            param_cbank_off: 0x160,
            ..Default::default()
        };
        let mut finfo = GclFuncInfo::default();
        assert_eq!(
            gcl_cuda_rs_mod_func_create(&spec, b"k_test".as_ptr(), 6, ptr::null(), &mut finfo),
            0
        );
        let mut fn_name: *const u8 = ptr::null();
        assert_eq!(gcl_cuda_rs_mod_func_get_name(finfo.handle, &mut fn_name), 0);
        assert!(!fn_name.is_null());
        assert_eq!(gcl_cuda_rs_mod_set_cubin(mh, 0x1000, 256, 1), 0);
        let dc0 = GclModDevConst {
            cb3_va: 0x5500_0000,
            cb3_sz: 32,
            cb3_checked: 1,
            cb4_checked: 1,
            ..Default::default()
        };
        assert_eq!(gcl_cuda_rs_mod_set_dev_const(mh, 0, &dc0), 0);
        assert_eq!(gcl_cuda_rs_mod_func_set_loaded_dev(finfo.handle, 0, 42, 0x6600_0000, 0x6600_1000), 0);
        assert_eq!(gcl_cuda_rs_mod_func_launch_prep(finfo.handle, 0, ptr::null_mut(), ptr::null_mut(), 0), 1);
        let mut lprep = GclFuncLaunchPrep::default();
        assert_eq!(gcl_cuda_rs_mod_func_launch_prep(finfo.handle, 0, &mut lprep, ptr::null_mut(), 0), 0);
        assert_eq!(lprep.prog_id_dev, 42);
        assert_eq!(lprep.code_va_dev, 0x6600_0000);
        assert_eq!(lprep.cb2_va_dev, 0x6600_1000);
        assert_eq!(lprep.dev_const.cb3_va, 0x5500_0000);
        assert_eq!(lprep.needs_cb34, 0);
        assert_eq!(lprep.name_ptr, fn_name as u64);
        let mut plan = GclModFreePlan::zeroed();
        assert_eq!(gcl_cuda_rs_mod_unload(mh, &mut plan), 0);
        assert_eq!(gcl_cuda_rs_mod_unload(mh, &mut plan), 400);
        assert_eq!(gcl_cuda_rs_mod_func_get_name(finfo.handle, &mut fn_name), 400);
        assert_eq!(gcl_cuda_rs_mod_func_launch_prep(finfo.handle, 0, &mut lprep, ptr::null_mut(), 0), 400);

        // VMM FFI null guards & lifecycle
        G_VMM_MGR.lock().clear();
        let va = 0x90_0000_0000u64;
        let g2m = 0x20_0000u64;
        assert_eq!(gcl_cuda_rs_vmm_mgr_reserve_insert(0, va, g2m, 11), 0);
        assert_eq!(gcl_cuda_rs_vmm_mgr_create_phys(0, 50, 0x1_0000_0000, g2m, 1, 0, ptr::null_mut()), 1);
        let mut ph = 0u64;
        assert_eq!(gcl_cuda_rs_vmm_mgr_create_phys(0, 50, 0x1_0000_0000, g2m, 1, 0, &mut ph), 0);
        assert_eq!(gcl_cuda_rs_vmm_mgr_map(va, g2m, 0, ph, 0), 0);
        let desc_ro = VmmAccessDesc { loc_type: 1, dev_id: 0, flags: 1 };
        let (mut seen, mut rw) = (0u64, 0u64);
        assert_eq!(gcl_cuda_rs_vmm_mgr_validate_update(va, g2m, &desc_ro, 1, 2, 0, &mut seen, &mut rw), 801);
        let desc_rw = VmmAccessDesc { loc_type: 1, dev_id: 0, flags: 3 };
        assert_eq!(gcl_cuda_rs_vmm_mgr_validate_update(va, g2m, &desc_rw, 1, 2, 0, &mut seen, &mut rw), 0);
        let mut cur = 0usize;
        let mut step = VmmUpdateStep::default();
        assert_eq!(gcl_cuda_rs_vmm_mgr_next_update_op(va, g2m, seen, rw, 0, &mut cur, &mut step), 1);
        assert_eq!(step.target_access, 3);
        let mut rel = VmmPhysReleaseOut::default();
        assert_eq!(gcl_cuda_rs_vmm_mgr_commit_update_op(step.map_slot, step.target_access, 0, &mut rel), 1);
        assert_eq!(gcl_cuda_rs_vmm_mgr_release_phys(ph, &mut rel), 0);
        assert_eq!(rel.should_free, 0);
        let mut rinfo = VmmReserveFreeInfo::default();
        assert_eq!(gcl_cuda_rs_vmm_mgr_begin_free_reserve(va, g2m, &mut rinfo), 1);
        assert_eq!(gcl_cuda_rs_vmm_mgr_unmap_next_in_range(0, va, g2m, &mut rel), 1);
        assert_eq!(rel.should_free, 1);
        assert_eq!(rel.drv_handle, 50);

        // Graph aux-node lifecycle & slot policy FFI null guards & roundtrip
        assert_eq!(gcl_cuda_rs_graph_aux_release_plan(3, 1, 0x1000, 0, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_graph_alloc_slot_plan(1, 0, 4096, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_graph_clone_aux_flags(3, 1, 0x1000, 0, 64, 0, 0, ptr::null_mut()), 0);

        let mut aux_rel = GclAuxReleasePlan::default();
        assert_eq!(gcl_cuda_rs_graph_aux_release_plan(3, 1, 0x1000, 0, &mut aux_rel), 1);
        assert_eq!(aux_rel.action, crate::graph_store::GCL_AUX_REL_FREE_SRC);
        assert_eq!(aux_rel.new_flags, 0);
        assert_eq!(gcl_cuda_rs_graph_aux_release_plan(3, aux_rel.new_flags, 0, 0, &mut aux_rel), 1);
        assert_eq!(aux_rel.action, crate::graph_store::GCL_AUX_REL_NONE);

        let mut slot_plan = GclSlotAllocPlan::default();
        assert_eq!(gcl_cuda_rs_graph_alloc_slot_plan(1, 4095, 4096, &mut slot_plan), 1);
        assert_eq!(slot_plan.ok, 1);
        assert_eq!(slot_plan.slot_idx, 4095);
        assert_eq!(slot_plan.new_count, 4096);
        assert_eq!(gcl_cuda_rs_graph_alloc_slot_plan(1, 4096, 4096, &mut slot_plan), 1);
        assert_eq!(slot_plan.ok, 0);

        let mut clone_plan = GclAuxClonePlan::default();
        assert_eq!(gcl_cuda_rs_graph_clone_aux_flags(14, 1, 0x2000, 0x3000, 0, 32, 16, &mut clone_plan), 1);
        assert_eq!(clone_plan.action, crate::graph_store::GCL_AUX_CLONE_DEEP_COPY_SRC);
        assert_eq!(clone_plan.copy_bytes, 512);

        // Graph exec update & capture mode FFI null guards & roundtrip
        let mut up_plan = GclGraphExecUpdatePlan::default();
        assert_eq!(gcl_cuda_rs_graph_exec_update_plan(ptr::null(), &mut up_plan), 0);
        assert_eq!(gcl_cuda_rs_graph_validate_capture_mode(0, 0, 0, 1, 0, 1, ptr::null_mut()), 0);

        let edges = [0x0000_0001u32];
        let old_aux = [0u8, 0, 0, 0, 0, 0, 0, 0];
        let new_aux = [0u8, 0, 0, 0, 3, 0, 0, 0];
        let streams = [0u8, 0u8];
        let xdeps = [-1i32, -1i32];
        let uin_ok = GclGraphExecUpdateInput {
            old_node_count: 2,
            new_node_count: 2,
            old_edge_count: 1,
            new_edge_count: 1,
            aux_stride: 4,
            aux_kind_off: 0,
            aux_orig_kind_off: 3,
            _pad: 0,
            old_edges: edges.as_ptr(),
            new_edges: edges.as_ptr(),
            old_aux: old_aux.as_ptr(),
            new_aux: old_aux.as_ptr(),
            old_node_stream: streams.as_ptr(),
            new_node_stream: streams.as_ptr(),
            old_node_max_xdep: xdeps.as_ptr(),
            new_node_max_xdep: xdeps.as_ptr(),
        };
        assert_eq!(gcl_cuda_rs_graph_exec_update_plan(&uin_ok, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_graph_exec_update_plan(&uin_ok, &mut up_plan), 1);
        assert_eq!(up_plan.update_result, crate::graph_store::GCL_GRAPH_UPDATE_SUCCESS);
        assert_eq!(up_plan.fast_patch_eligible, 1);

        let mut uin_kind = uin_ok;
        uin_kind.new_aux = new_aux.as_ptr();
        assert_eq!(gcl_cuda_rs_graph_exec_update_plan(&uin_kind, &mut up_plan), 1);
        assert_eq!(up_plan.update_result, crate::graph_store::GCL_GRAPH_UPDATE_NODE_TYPE_CHANGED);
        assert_eq!(up_plan.error_node_idx, 1);
        assert_eq!(up_plan.needs_reinstantiate, 1);

        let mut cap_plan = GclCaptureModePlan::default();
        assert_eq!(gcl_cuda_rs_graph_validate_capture_mode(0, 0, 1, 1, 0, 1, &mut cap_plan), 1);
        assert_eq!(cap_plan.cuda_rc, crate::graph_store::GCL_CUDA_SUCCESS);
        assert_eq!(cap_plan.next_state, crate::graph_store::GCL_CAPTURE_STATUS_ACTIVE);
        assert_eq!(gcl_cuda_rs_graph_validate_capture_mode(0, 0, 7, 1, 0, 1, &mut cap_plan), 1);
        assert_eq!(cap_plan.cuda_rc, crate::graph_store::GCL_CUDA_ERROR_INVALID_VALUE);
    }

    #[test]
    fn vram_cache_ffi_roundtrip_and_null_guards() {
        let mut drain_buf = [0u32; 64];
        unsafe {
            let _ = gcl_cuda_rs_vram_cache_drain_dev(15, drain_buf.as_mut_ptr(), drain_buf.len());
            let mut bid = 0u32;
            let mut va = 0u64;
            let mut pa = 0u64;
            let mut sz = 0u64;

            // Null pointer guards
            assert_eq!(gcl_cuda_rs_vram_cache_try_pop(15, 4096, 8192, core::ptr::null_mut(), &mut va, &mut sz), 0);
            assert_eq!(gcl_cuda_rs_vram_cache_try_pop_pa(15, 4096, 8192, &mut bid, &mut va, core::ptr::null_mut(), &mut sz), 0);
            assert_eq!(gcl_cuda_rs_vram_cache_drain_dev(15, core::ptr::null_mut(), 8), 0);

            // Push & pop via basic and _pa FFI
            assert_eq!(gcl_cuda_rs_vram_cache_try_push(15, 701, 0x7000_0000, 4096), 1);
            assert_eq!(gcl_cuda_rs_vram_cache_try_push_pa(15, 702, 0x7100_0000, 0x9900_0000, 16384), 1);
            assert_eq!(gcl_cuda_rs_vram_cache_cached_bytes(15), 4096 + 16384);

            assert_eq!(gcl_cuda_rs_vram_cache_try_pop(15, 4096, 8192, &mut bid, &mut va, &mut sz), 1);
            assert_eq!((bid, va, sz), (701, 0x7000_0000, 4096));

            assert_eq!(gcl_cuda_rs_vram_cache_try_pop_pa(15, 16384, 32768, &mut bid, &mut va, &mut pa, &mut sz), 1);
            assert_eq!((bid, va, pa, sz), (702, 0x7100_0000, 0x9900_0000, 16384));
            assert_eq!(gcl_cuda_rs_vram_cache_cached_bytes(15), 0);

            // Drain remaining
            assert_eq!(gcl_cuda_rs_vram_cache_try_push(15, 703, 0x7200_0000, 8192), 1);
            assert_eq!(gcl_cuda_rs_vram_cache_drain_dev(15, drain_buf.as_mut_ptr(), drain_buf.len()), 1);
            assert_eq!(drain_buf[0], 703);
            assert_eq!(gcl_cuda_rs_vram_cache_cached_bytes(15), 0);
        }
    }

    #[test]
    fn tex_ops_ffi_roundtrip_and_null_guards() {
        use crate::tex_ops::*;
        let mut rd = [0u8; DESC_BYTES];
        rd[0..4].copy_from_slice(&crate::tex_desc::CU_RESOURCE_TYPE_LINEAR.to_le_bytes());
        rd[8..16].copy_from_slice(&0x80_4100_0000u64.to_le_bytes());
        rd[16..20].copy_from_slice(&0x20u32.to_le_bytes());
        rd[20..24].copy_from_slice(&1u32.to_le_bytes());
        rd[24..32].copy_from_slice(&1024u64.to_le_bytes());
        let td = [0u8; DESC_BYTES];

        unsafe {
            let mut out = GclRsTexCreateOut::default();
            assert_eq!(
                gcl_cuda_rs_tex_obj_create(
                    0,
                    core::ptr::null(),
                    td.as_ptr(),
                    core::ptr::null(),
                    core::ptr::null(),
                    &mut out
                ),
                CUDA_ERROR_INVALID_VALUE
            );
            assert_eq!(
                gcl_cuda_rs_tex_obj_create(
                    0,
                    rd.as_ptr(),
                    td.as_ptr(),
                    core::ptr::null(),
                    core::ptr::null(),
                    &mut out
                ),
                CUDA_SUCCESS
            );
            assert_eq!(out.upload_hw, 1);
            let mut got_rd = [0u8; DESC_BYTES];
            assert_eq!(
                gcl_cuda_rs_tex_obj_get_res_desc(out.handle, got_rd.as_mut_ptr()),
                CUDA_SUCCESS
            );
            assert_eq!(got_rd, rd);
            assert_eq!(gcl_cuda_rs_tex_obj_destroy(out.handle), CUDA_SUCCESS);

            let mut plan = GclRsArrayPlan::default();
            assert_eq!(
                gcl_cuda_rs_array_plan_create(64, 32, 1, 0x20, 4, 0, &mut plan),
                CUDA_SUCCESS
            );
            assert_eq!(plan.total_bytes, 64 * 32 * 16);

            let mut mips = [GclRsArrayPlan::default(); MAX_MIPMAP_LEVELS];
            assert_eq!(
                gcl_cuda_rs_array_plan_mipmap(8, 8, 1, 0x01, 4, 0, 4, mips.as_mut_ptr()),
                CUDA_SUCCESS
            );
            assert_eq!(mips[3].width, 1);
        }
    }

    #[test]
    fn vmm_ipc_and_fatbin_parse_ffi_guards() {
        use crate::fatbin_parse::{CONTAINER_PTX, Elf64HeaderSummary, FatbinWrapperInfo};
        use crate::vmm_ipc::{
            CUDA_ERROR_INVALID_VALUE, CUDA_SUCCESS, IPC_HANDLE_SIZE, IpcEvHandleFields,
            IpcMemHandleFields, VMM_GRANULARITY,
        };
        use core::ptr;

        let mut dev = -1i32;
        assert_eq!(
            gcl_cuda_rs_vmm_validate_create(VMM_GRANULARITY, 1, 0, 2, 0, ptr::null_mut()),
            CUDA_ERROR_INVALID_VALUE
        );
        assert_eq!(
            gcl_cuda_rs_vmm_validate_create(VMM_GRANULARITY, 1, 1, 2, 0, &mut dev),
            CUDA_SUCCESS
        );
        assert_eq!(dev, 1);
        assert_eq!(gcl_cuda_rs_vmm_validate_access_flags(3), 1);
        assert_eq!(gcl_cuda_rs_vmm_validate_access_flags(2), 0);

        let mut raw = [0u8; IPC_HANDLE_SIZE];
        assert_eq!(
            gcl_cuda_rs_ipc_mem_encode(0x1234, 0x8000_0000, 64, 4096, 0, raw.as_mut_ptr()),
            CUDA_SUCCESS
        );
        let mut fields = IpcMemHandleFields::default();
        assert_eq!(
            gcl_cuda_rs_ipc_mem_decode(raw.as_ptr(), 1, 0, &mut fields),
            CUDA_SUCCESS
        );
        assert_eq!(fields.token, 0x1234);
        let mut dptr = 0u64;
        assert_eq!(
            gcl_cuda_rs_ipc_mem_resolve_dptr(0x9000_0000, 4096, fields.offset, &mut dptr),
            CUDA_SUCCESS
        );
        assert_eq!(dptr, 0x9000_0040);

        let ev_name = b"Local\\GclEv_1\0";
        let mut ev_raw = [0u8; IPC_HANDLE_SIZE];
        assert_eq!(
            gcl_cuda_rs_ipc_ev_encode(0, 4, ev_name.as_ptr(), ev_name.len(), ev_raw.as_mut_ptr()),
            CUDA_SUCCESS
        );
        let mut ev_out = IpcEvHandleFields::default();
        assert_eq!(
            gcl_cuda_rs_ipc_ev_decode(ev_raw.as_ptr(), &mut ev_out),
            CUDA_SUCCESS
        );
        assert_eq!(ev_out.flags, 4);

        let ptx = b"// test\n.version 8.5\n.target sm_120\n";
        assert_eq!(gcl_cuda_rs_looks_like_ptx(ptr::null(), 16), 0);
        assert_eq!(gcl_cuda_rs_looks_like_ptx(ptx.as_ptr(), ptx.len()), 1);
        assert_eq!(gcl_cuda_rs_container_classify(ptx.as_ptr(), ptx.len()), CONTAINER_PTX);
        assert_eq!(gcl_cuda_rs_fatbin_span_len(ptr::null(), 16), 0);
        let mut winfo = FatbinWrapperInfo::default();
        assert_eq!(gcl_cuda_rs_fatbin_parse_wrapper(ptr::null(), 24, &mut winfo), 0);
        let mut eh = Elf64HeaderSummary::default();
        assert_eq!(gcl_cuda_rs_elf64_parse_header(ptr::null(), 64, &mut eh), 0);
        assert_eq!(gcl_cuda_rs_elf64_validate_sections(ptr::null(), 64, &mut eh), 0);
        assert_eq!(gcl_cuda_rs_elf64_sm_arch(ptr::null(), 64), 0);
    }

    #[test]
    fn ctx_stream_ffi_roundtrip() {
        use crate::ctx_stream::{
            GclJitOptions, CUDA_ERROR_INVALID_DEVICE, CUDA_ERROR_INVALID_VALUE,
            CUDA_ERROR_NOT_READY, CUDA_SUCCESS, CU_CTX_SCHED_BLOCKING_SYNC, CU_JIT_MAX_REGISTERS,
            CU_JIT_OPTIMIZATION_LEVEL, CU_JIT_TARGET, CU_STREAM_NON_BLOCKING,
        };
        use core::ptr;

        assert_eq!(gcl_cuda_rs_stream_validate_flags(0), CUDA_SUCCESS);
        assert_eq!(
            gcl_cuda_rs_stream_validate_flags(CU_STREAM_NON_BLOCKING),
            CUDA_SUCCESS
        );
        assert_eq!(gcl_cuda_rs_stream_validate_flags(2), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(gcl_cuda_rs_stream_clamp_priority(-12), -5);
        assert_eq!(gcl_cuda_rs_stream_clamp_priority(9), 0);
        let mut least = -99i32;
        let mut greatest = 99i32;
        assert_eq!(
            gcl_cuda_rs_ctx_stream_priority_range(&mut least, &mut greatest),
            CUDA_SUCCESS
        );
        assert_eq!((least, greatest), (0, -5));

        assert_eq!(gcl_cuda_rs_ctx_event_validate_record_flags(0), CUDA_SUCCESS);
        assert_eq!(gcl_cuda_rs_ctx_event_validate_record_flags(1), CUDA_SUCCESS);
        assert_eq!(
            gcl_cuda_rs_ctx_event_validate_record_flags(2),
            CUDA_ERROR_INVALID_VALUE
        );

        let mut ms = -1.0f32;
        assert_eq!(
            gcl_cuda_rs_ctx_event_elapsed_ms(0, 10_000, 10_000_000, 0, 0, 1, 1, 1, 1, 0, 0, &mut ms),
            CUDA_SUCCESS
        );
        assert!((ms - 1.0).abs() < 1e-5);
        assert_eq!(
            gcl_cuda_rs_ctx_event_elapsed_ms(0, 10_000, 10_000_000, 0, 0, 1, 1, 1, 0, 0, 0, &mut ms),
            CUDA_ERROR_NOT_READY
        );
        assert_eq!(
            gcl_cuda_rs_ctx_event_elapsed_ms(
                0,
                10_000,
                10_000_000,
                0,
                0,
                1,
                1,
                1,
                1,
                0,
                0,
                ptr::null_mut()
            ),
            CUDA_ERROR_INVALID_VALUE
        );

        // Primary context state machine FFI
        gcl_cuda_rs_pctx_clear_all();
        let mut flags = 99u32;
        let mut active = 99i32;
        assert_eq!(
            gcl_cuda_rs_pctx_get_state(0, 4, &mut flags, &mut active),
            CUDA_SUCCESS
        );
        assert_eq!((flags, active), (0, 0));
        assert_eq!(
            gcl_cuda_rs_pctx_set_flags(0, 4, CU_CTX_SCHED_BLOCKING_SYNC),
            CUDA_SUCCESS
        );
        let mut rc = 0u32;
        assert_eq!(gcl_cuda_rs_pctx_retain(0, 4, &mut rc), CUDA_SUCCESS);
        assert_eq!(rc, 1);
        assert_eq!(
            gcl_cuda_rs_pctx_get_state(0, 4, &mut flags, &mut active),
            CUDA_SUCCESS
        );
        assert_eq!((flags, active), (CU_CTX_SCHED_BLOCKING_SYNC, 1));
        let mut became_inactive = 0i32;
        assert_eq!(
            gcl_cuda_rs_pctx_release(0, 4, &mut rc, &mut became_inactive),
            CUDA_SUCCESS
        );
        assert_eq!((rc, became_inactive), (0, 1));
        assert_eq!(gcl_cuda_rs_pctx_retain(0, 4, &mut rc), CUDA_SUCCESS);
        assert_eq!(gcl_cuda_rs_pctx_reset(0, 4), CUDA_SUCCESS);
        assert_eq!(
            gcl_cuda_rs_pctx_get_state(0, 4, &mut flags, &mut active),
            CUDA_SUCCESS
        );
        assert_eq!((flags, active), (CU_CTX_SCHED_BLOCKING_SYNC, 0));
        assert_eq!(
            gcl_cuda_rs_pctx_retain(4, 4, ptr::null_mut()),
            CUDA_ERROR_INVALID_DEVICE
        );
        gcl_cuda_rs_pctx_clear_all();

        // JIT option parser FFI
        let mut jopt = GclJitOptions::default();
        assert_eq!(
            gcl_cuda_rs_jit_parse_options(0, ptr::null(), ptr::null(), &mut jopt),
            CUDA_SUCCESS
        );
        assert_eq!(
            gcl_cuda_rs_jit_parse_options(1, ptr::null(), ptr::null(), &mut jopt),
            CUDA_ERROR_INVALID_VALUE
        );
        let opts = [CU_JIT_TARGET, CU_JIT_OPTIMIZATION_LEVEL, CU_JIT_MAX_REGISTERS];
        let vals = [89u64, 4, 128];
        assert_eq!(
            gcl_cuda_rs_jit_parse_options(3, opts.as_ptr(), vals.as_ptr(), &mut jopt),
            CUDA_SUCCESS
        );
        assert_eq!(jopt.target_sm, 89);
        assert_eq!(jopt.opt_level, 4);
        assert_eq!(jopt.max_registers, 128);
        assert_eq!(jopt.parsed_count, 3);
    }
}

// ============================================================================
// VMM Validation + IPC 64-byte Handle FFI (vmm_ipc.rs)
// ============================================================================

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_validate_create(
    size: u64,
    loc_type: u32,
    loc_id: i32,
    ndevs: i32,
    cur_dev: i32,
    out_dev: *mut i32,
) -> i32 {
    if out_dev.is_null() || !out_dev.is_aligned() {
        return crate::vmm_ipc::CUDA_ERROR_INVALID_VALUE;
    }
    match crate::vmm_ipc::vmm_validate_create(size, loc_type, loc_id, ndevs, cur_dev) {
        Ok(dev) => {
            unsafe { out_dev.write(dev) };
            crate::vmm_ipc::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_vmm_validate_access_flags(flags: u64) -> i32 {
    i32::from(crate::vmm_ipc::vmm_validate_access_flags(flags))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ipc_mem_encode(
    token: u64,
    base_va: u64,
    offset: u64,
    len: u64,
    dev: u32,
    out_handle64: *mut u8,
) -> i32 {
    let Some(dst) = (unsafe { slice_from_raw_mut(out_handle64, crate::vmm_ipc::IPC_HANDLE_SIZE) })
    else {
        return crate::vmm_ipc::CUDA_ERROR_INVALID_VALUE;
    };
    match crate::vmm_ipc::encode_ipc_mem_handle(token, base_va, offset, len, dev) {
        Ok(raw) => {
            dst.copy_from_slice(&raw);
            crate::vmm_ipc::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ipc_mem_decode(
    handle64: *const u8,
    ndevs: i32,
    cur_dev: i32,
    out_fields: *mut crate::vmm_ipc::IpcMemHandleFields,
) -> i32 {
    if out_fields.is_null() || !out_fields.is_aligned() {
        return crate::vmm_ipc::CUDA_ERROR_INVALID_VALUE;
    }
    let Some(src) = (unsafe { slice_from_raw(handle64, crate::vmm_ipc::IPC_HANDLE_SIZE) }) else {
        return crate::vmm_ipc::CUDA_ERROR_INVALID_VALUE;
    };
    let mut raw = [0u8; crate::vmm_ipc::IPC_HANDLE_SIZE];
    raw.copy_from_slice(src);
    match crate::vmm_ipc::decode_ipc_mem_handle(&raw, ndevs, cur_dev) {
        Ok(fields) => {
            unsafe { out_fields.write(fields) };
            crate::vmm_ipc::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ipc_mem_resolve_dptr(
    imported_base_va: u64,
    imported_len: u64,
    offset: u64,
    out_dptr: *mut u64,
) -> i32 {
    if out_dptr.is_null() || !out_dptr.is_aligned() {
        return crate::vmm_ipc::CUDA_ERROR_INVALID_VALUE;
    }
    match crate::vmm_ipc::ipc_mem_resolve_dptr(imported_base_va, imported_len, offset) {
        Some(va) => {
            unsafe { out_dptr.write(va) };
            crate::vmm_ipc::CUDA_SUCCESS
        }
        None => crate::vmm_ipc::CUDA_ERROR_INVALID_VALUE,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ipc_ev_encode(
    dev: u32,
    flags: u32,
    name_ptr: *const u8,
    name_max: usize,
    out_handle64: *mut u8,
) -> i32 {
    let Some(name_slice) = (unsafe { slice_from_raw(name_ptr, name_max) }) else {
        return crate::vmm_ipc::CUDA_ERROR_INVALID_VALUE;
    };
    let Some(dst) = (unsafe { slice_from_raw_mut(out_handle64, crate::vmm_ipc::IPC_HANDLE_SIZE) })
    else {
        return crate::vmm_ipc::CUDA_ERROR_INVALID_VALUE;
    };
    match crate::vmm_ipc::encode_ipc_ev_handle(dev, flags, name_slice) {
        Ok(raw) => {
            dst.copy_from_slice(&raw);
            crate::vmm_ipc::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ipc_ev_decode(
    handle64: *const u8,
    out_fields: *mut crate::vmm_ipc::IpcEvHandleFields,
) -> i32 {
    if out_fields.is_null() || !out_fields.is_aligned() {
        return crate::vmm_ipc::CUDA_ERROR_INVALID_VALUE;
    }
    let Some(src) = (unsafe { slice_from_raw(handle64, crate::vmm_ipc::IPC_HANDLE_SIZE) }) else {
        return crate::vmm_ipc::CUDA_ERROR_INVALID_VALUE;
    };
    let mut raw = [0u8; crate::vmm_ipc::IPC_HANDLE_SIZE];
    raw.copy_from_slice(src);
    match crate::vmm_ipc::decode_ipc_ev_handle(&raw) {
        Ok(fields) => {
            unsafe { out_fields.write(fields) };
            crate::vmm_ipc::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

// ============================================================================
// Fatbin Wrapper / ELF64 Validation / PTX Detection FFI (fatbin_parse.rs)
// ============================================================================

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_fatbin_span_len(hdr: *const u8, len: usize) -> usize {
    let Some(bytes) = (unsafe { slice_from_raw(hdr, len) }) else {
        return 0;
    };
    crate::fatbin_parse::fatbin_span_len(bytes).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_fatbin_parse_wrapper(
    data: *const u8,
    len: usize,
    out_info: *mut crate::fatbin_parse::FatbinWrapperInfo,
) -> i32 {
    if out_info.is_null() || !out_info.is_aligned() {
        return 0;
    }
    let Some(bytes) = (unsafe { slice_from_raw(data, len) }) else {
        return 0;
    };
    match crate::fatbin_parse::parse_fatbin_wrapper(bytes) {
        Some(info) => {
            unsafe { out_info.write(info) };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_looks_like_ptx(buf: *const u8, max_scan: usize) -> i32 {
    if buf.is_null() || max_scan == 0 {
        return 0;
    }
    let Some(bytes) = (unsafe { slice_from_raw(buf, max_scan) }) else {
        return 0;
    };
    i32::from(crate::fatbin_parse::looks_like_ptx(bytes))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_container_classify(buf: *const u8, len: usize) -> u32 {
    if buf.is_null() || len == 0 {
        return crate::fatbin_parse::CONTAINER_UNKNOWN;
    }
    let Some(bytes) = (unsafe { slice_from_raw(buf, len) }) else {
        return crate::fatbin_parse::CONTAINER_UNKNOWN;
    };
    crate::fatbin_parse::classify_container(bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_elf64_parse_header(
    data: *const u8,
    len: usize,
    out_hdr: *mut crate::fatbin_parse::Elf64HeaderSummary,
) -> i32 {
    if out_hdr.is_null() || !out_hdr.is_aligned() {
        return 0;
    }
    let Some(bytes) = (unsafe { slice_from_raw(data, len) }) else {
        return 0;
    };
    match crate::fatbin_parse::parse_elf64_header(bytes) {
        Some(hdr) => {
            unsafe { out_hdr.write(hdr) };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_elf64_validate_sections(
    data: *const u8,
    len: usize,
    out_hdr: *mut crate::fatbin_parse::Elf64HeaderSummary,
) -> i32 {
    if out_hdr.is_null() || !out_hdr.is_aligned() {
        return 0;
    }
    let Some(bytes) = (unsafe { slice_from_raw(data, len) }) else {
        return 0;
    };
    match crate::fatbin_parse::validate_elf64_all_sections(bytes) {
        Some(hdr) => {
            unsafe { out_hdr.write(hdr) };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_elf64_sm_arch(data: *const u8, len: usize) -> u32 {
    let Some(bytes) = (unsafe { slice_from_raw(data, len) }) else {
        return 0;
    };
    crate::fatbin_parse::parse_elf64_header(bytes)
        .map(|h| u32::from(h.sm_arch))
        .unwrap_or(0)
}

// ============================================================================
// Context / Stream / Event / JIT Option FFI (ctx_stream.rs)
// ============================================================================

static G_PRIMARY_CTX: SpinLock<crate::ctx_stream::PrimaryCtxTable> =
    SpinLock::new(crate::ctx_stream::PrimaryCtxTable::new());

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_validate_flags(flags: u32) -> i32 {
    crate::ctx_stream::stream_validate_flags(flags)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_stream_clamp_priority(priority: i32) -> i32 {
    crate::ctx_stream::stream_clamp_priority(priority)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ctx_stream_priority_range(
    out_least: *mut i32,
    out_greatest: *mut i32,
) -> i32 {
    let (least, greatest) = crate::ctx_stream::stream_priority_range();
    if !out_least.is_null() && out_least.is_aligned() {
        unsafe { out_least.write(least) };
    }
    if !out_greatest.is_null() && out_greatest.is_aligned() {
        unsafe { out_greatest.write(greatest) };
    }
    crate::ctx_stream::CUDA_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ctx_event_validate_record_flags(flags: u32) -> i32 {
    crate::ctx_stream::event_validate_record_flags(flags)
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ctx_event_elapsed_ms(
    start_ticks: u64,
    end_ticks: u64,
    qpc_freq: u64,
    start_dev: i32,
    end_dev: i32,
    start_recorded: i32,
    end_recorded: i32,
    start_complete: i32,
    end_complete: i32,
    start_flags: u32,
    end_flags: u32,
    out_ms: *mut f32,
) -> i32 {
    if out_ms.is_null() || !out_ms.is_aligned() {
        return crate::ctx_stream::CUDA_ERROR_INVALID_VALUE;
    }
    match crate::ctx_stream::event_elapsed_time_ms(
        start_ticks,
        end_ticks,
        qpc_freq,
        start_dev,
        end_dev,
        start_recorded != 0,
        end_recorded != 0,
        start_complete != 0,
        end_complete != 0,
        start_flags,
        end_flags,
    ) {
        Ok(ms) => {
            unsafe { out_ms.write(ms) };
            crate::ctx_stream::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_pctx_clear_all() {
    let mut tbl = G_PRIMARY_CTX.lock();
    tbl.clear();
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_pctx_retain(
    dev: i32,
    ndevs: i32,
    out_refcount: *mut u32,
) -> i32 {
    let mut tbl = G_PRIMARY_CTX.lock();
    match tbl.retain(dev, ndevs) {
        Ok(rc) => {
            if !out_refcount.is_null() && out_refcount.is_aligned() {
                unsafe { out_refcount.write(rc) };
            }
            crate::ctx_stream::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_pctx_release(
    dev: i32,
    ndevs: i32,
    out_refcount: *mut u32,
    out_became_inactive: *mut i32,
) -> i32 {
    let mut tbl = G_PRIMARY_CTX.lock();
    match tbl.release(dev, ndevs) {
        Ok((rc, inactive)) => {
            if !out_refcount.is_null() && out_refcount.is_aligned() {
                unsafe { out_refcount.write(rc) };
            }
            if !out_became_inactive.is_null() && out_became_inactive.is_aligned() {
                unsafe { out_became_inactive.write(i32::from(inactive)) };
            }
            crate::ctx_stream::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_pctx_set_flags(dev: i32, ndevs: i32, flags: u32) -> i32 {
    let mut tbl = G_PRIMARY_CTX.lock();
    tbl.set_flags(dev, ndevs, flags)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_pctx_reset(dev: i32, ndevs: i32) -> i32 {
    let mut tbl = G_PRIMARY_CTX.lock();
    tbl.reset(dev, ndevs)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_pctx_get_state(
    dev: i32,
    ndevs: i32,
    out_flags: *mut u32,
    out_active: *mut i32,
) -> i32 {
    let tbl = G_PRIMARY_CTX.lock();
    match tbl.get_state(dev, ndevs) {
        Ok((flags, active)) => {
            if !out_flags.is_null() && out_flags.is_aligned() {
                unsafe { out_flags.write(flags) };
            }
            if !out_active.is_null() && out_active.is_aligned() {
                unsafe { out_active.write(active) };
            }
            crate::ctx_stream::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_jit_parse_options(
    num_options: u32,
    options: *const u32,
    option_values: *const u64,
    out: *mut crate::ctx_stream::GclJitOptions,
) -> i32 {
    if out.is_null() || !out.is_aligned() {
        return crate::ctx_stream::CUDA_ERROR_INVALID_VALUE;
    }
    let n = num_options as usize;
    if n == 0 {
        unsafe { out.write(crate::ctx_stream::GclJitOptions::default()) };
        return crate::ctx_stream::CUDA_SUCCESS;
    }
    if n > crate::ctx_stream::MAX_JIT_OPTIONS {
        return crate::ctx_stream::CUDA_ERROR_INVALID_VALUE;
    }
    let Some(opts) = (unsafe { slice_from_raw(options, n) }) else {
        return crate::ctx_stream::CUDA_ERROR_INVALID_VALUE;
    };
    let Some(vals) = (unsafe { slice_from_raw(option_values, n) }) else {
        return crate::ctx_stream::CUDA_ERROR_INVALID_VALUE;
    };
    match crate::ctx_stream::parse_jit_options(opts, vals) {
        Ok(parsed) => {
            unsafe { out.write(parsed) };
            crate::ctx_stream::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

static G_GRAPHICS_RES: crate::spinlock::SpinLock<crate::graphics_interop::GraphicsResourceTable> =
    crate::spinlock::SpinLock::new(crate::graphics_interop::GraphicsResourceTable::new());

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_make_device_luid(
    domain: u32,
    bus: u32,
    dev: u32,
    func: u32,
    ordinal: u32,
    out_luid: *mut u8,
) -> i32 {
    if out_luid.is_null() {
        return crate::graphics_interop::CUDA_ERROR_INVALID_VALUE as i32;
    }
    let luid = crate::graphics_interop::make_device_luid(domain, bus, dev, func, ordinal);
    unsafe {
        core::ptr::copy_nonoverlapping(luid.as_ptr(), out_luid, 8);
    }
    crate::graphics_interop::CUDA_SUCCESS as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_gfx_clear_all() {
    let mut tbl = G_GRAPHICS_RES.lock();
    tbl.clear();
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_gfx_register(
    dev: i32,
    kind: u32,
    host_handle: u64,
    backing_ptr: u64,
    backing_size: usize,
    backing_array: u64,
    flags: u32,
    out_handle: *mut u64,
) -> u32 {
    if out_handle.is_null() || !out_handle.is_aligned() {
        return crate::graphics_interop::CUDA_ERROR_INVALID_VALUE;
    }
    let mut tbl = G_GRAPHICS_RES.lock();
    match tbl.register(
        dev,
        kind,
        host_handle,
        backing_ptr,
        backing_size,
        backing_array,
        flags,
    ) {
        Ok(h) => {
            unsafe { out_handle.write(h) };
            crate::graphics_interop::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_gfx_set_map_flags(res_handle: u64, flags: u32) -> u32 {
    let mut tbl = G_GRAPHICS_RES.lock();
    tbl.set_map_flags(res_handle, flags)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_gfx_map_resources(handles: *const u64, count: u32) -> u32 {
    let n = count as usize;
    if n == 0 {
        return crate::graphics_interop::CUDA_SUCCESS;
    }
    let Some(slice) = (unsafe { slice_from_raw(handles, n) }) else {
        return crate::graphics_interop::CUDA_ERROR_INVALID_VALUE;
    };
    let mut tbl = G_GRAPHICS_RES.lock();
    tbl.map_resources(slice, n)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_gfx_unmap_resources(handles: *const u64, count: u32) -> u32 {
    let n = count as usize;
    if n == 0 {
        return crate::graphics_interop::CUDA_SUCCESS;
    }
    let Some(slice) = (unsafe { slice_from_raw(handles, n) }) else {
        return crate::graphics_interop::CUDA_ERROR_INVALID_VALUE;
    };
    let mut tbl = G_GRAPHICS_RES.lock();
    tbl.unmap_resources(slice, n)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_gfx_unregister(res_handle: u64) -> u32 {
    let mut tbl = G_GRAPHICS_RES.lock();
    tbl.unregister(res_handle)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_gfx_get_mapped_pointer(
    res_handle: u64,
    out_ptr: *mut u64,
    out_size: *mut usize,
) -> u32 {
    if out_ptr.is_null() && out_size.is_null() {
        return crate::graphics_interop::CUDA_ERROR_INVALID_VALUE;
    }
    if (!out_ptr.is_null() && !out_ptr.is_aligned())
        || (!out_size.is_null() && !out_size.is_aligned())
    {
        return crate::graphics_interop::CUDA_ERROR_INVALID_VALUE;
    }
    let tbl = G_GRAPHICS_RES.lock();
    match tbl.get_mapped_pointer(res_handle) {
        Ok((ptr, sz)) => {
            if !out_ptr.is_null() {
                unsafe { out_ptr.write(ptr) };
            }
            if !out_size.is_null() {
                unsafe { out_size.write(sz) };
            }
            crate::graphics_interop::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_gfx_get_subresource_mapped_array(
    res_handle: u64,
    array_idx: u32,
    mip_idx: u32,
    out_array: *mut u64,
) -> u32 {
    if out_array.is_null() || !out_array.is_aligned() {
        return crate::graphics_interop::CUDA_ERROR_INVALID_VALUE;
    }
    let tbl = G_GRAPHICS_RES.lock();
    match tbl.get_subresource_mapped_array(res_handle, array_idx, mip_idx) {
        Ok(arr) => {
            unsafe { out_array.write(arr) };
            crate::graphics_interop::CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[cfg(test)]
mod graphics_interop_ffi_tests {
    use super::*;
    use crate::graphics_interop::*;
    use core::ptr;

    #[test]
    fn ffi_graphics_interop_and_luid_roundtrip() {
        // LUID null guard and determinism
        assert_eq!(
            gcl_cuda_rs_make_device_luid(0, 1, 0, 0, 0, ptr::null_mut()),
            CUDA_ERROR_INVALID_VALUE as i32
        );
        let mut luid = [0u8; 8];
        assert_eq!(
            gcl_cuda_rs_make_device_luid(0, 1, 0, 0, 0, luid.as_mut_ptr()),
            CUDA_SUCCESS as i32
        );
        assert_eq!(luid, make_device_luid(0, 1, 0, 0, 0));
        assert_ne!(luid, [0u8; 8]);

        // Graphics resource FFI lifecycle
        gcl_cuda_rs_gfx_clear_all();
        assert_eq!(
            gcl_cuda_rs_gfx_register(0, GRAPHICS_KIND_D3D11, 1, 0x1000, 512, 0, 0, ptr::null_mut()),
            CUDA_ERROR_INVALID_VALUE
        );
        let mut h = 0u64;
        assert_eq!(
            gcl_cuda_rs_gfx_register(
                0,
                GRAPHICS_KIND_GL_BUFFER,
                77,
                0x80_0000_1000,
                4096,
                0x90_0000_2000,
                CU_GRAPHICS_REGISTER_FLAGS_NONE,
                &mut h,
            ),
            CUDA_SUCCESS
        );
        assert_ne!(h, 0);

        assert_eq!(
            gcl_cuda_rs_gfx_set_map_flags(h, CU_GRAPHICS_MAP_RESOURCE_FLAGS_READ_ONLY),
            CUDA_SUCCESS
        );
        assert_eq!(gcl_cuda_rs_gfx_map_resources(ptr::null(), 1), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(gcl_cuda_rs_gfx_map_resources(&h, 1), CUDA_SUCCESS);
        assert_eq!(
            gcl_cuda_rs_gfx_set_map_flags(h, CU_GRAPHICS_MAP_RESOURCE_FLAGS_NONE),
            CUDA_ERROR_ALREADY_MAPPED
        );

        let mut ptr_out = 0u64;
        let mut sz_out = 0usize;
        assert_eq!(
            gcl_cuda_rs_gfx_get_mapped_pointer(h, &mut ptr_out, &mut sz_out),
            CUDA_SUCCESS
        );
        assert_eq!(ptr_out, 0x80_0000_1000);
        assert_eq!(sz_out, 4096);

        let mut arr_out = 0u64;
        assert_eq!(
            gcl_cuda_rs_gfx_get_subresource_mapped_array(h, 0, 0, ptr::null_mut()),
            CUDA_ERROR_INVALID_VALUE
        );
        assert_eq!(
            gcl_cuda_rs_gfx_get_subresource_mapped_array(h, 0, 0, &mut arr_out),
            CUDA_SUCCESS
        );
        assert_eq!(arr_out, 0x90_0000_2000);

        assert_eq!(gcl_cuda_rs_gfx_unmap_resources(&h, 1), CUDA_SUCCESS);
        assert_eq!(gcl_cuda_rs_gfx_unregister(h), CUDA_SUCCESS);
        assert_eq!(gcl_cuda_rs_gfx_unregister(h), CUDA_ERROR_INVALID_HANDLE);
    }
}

// --- pushbuf WFI + elf_fatbin FFI ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_pb_emit_wfi(out: *mut u32, out_cap: usize) -> usize {
    let Some(buf) = (unsafe { slice_from_raw_mut(out, out_cap) }) else {
        return 0;
    };
    emit_wfi(buf).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_elf_index_sections(
    cubin: *const u8,
    cubin_len: usize,
    ht_out: *mut GclShEnt,
    ht_cap: usize,
    out_sum: *mut GclElfIndexSummary,
) -> i32 {
    if out_sum.is_null() || !out_sum.is_aligned() {
        return 0;
    }
    let Some(bytes) = (unsafe { slice_from_raw(cubin, cubin_len) }) else {
        return 0;
    };
    let Some(ht) = (unsafe { slice_from_raw_mut(ht_out, ht_cap) }) else {
        return 0;
    };
    match elf64_index_sections(bytes, ht) {
        Some(sum) => {
            unsafe { out_sum.write(sum) };
            1
        }
        None => 0,
    }
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_elf_extract_kernel_meta(
    cubin: *const u8,
    cubin_len: usize,
    sh_ht: *const GclShEnt,
    sh_cap: usize,
    name: *const u8,
    name_len: usize,
    out_params: *mut GclKernelParam,
    max_params: u32,
    out_meta: *mut GclElfKernelMeta,
) -> i32 {
    if out_meta.is_null() || !out_meta.is_aligned() {
        return 0;
    }
    let Some(bytes) = (unsafe { slice_from_raw(cubin, cubin_len) }) else {
        return 0;
    };
    let Some(ht) = (unsafe { slice_from_raw(sh_ht, sh_cap) }) else {
        return 0;
    };
    let Some(nm) = (unsafe { slice_from_raw(name, name_len) }) else {
        return 0;
    };
    let Some(params) = (unsafe { slice_from_raw_mut(out_params, max_params as usize) }) else {
        return 0;
    };
    match elf64_extract_kernel_meta(bytes, ht, nm, params) {
        Some(meta) => {
            unsafe { out_meta.write(meta) };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_elf_extract_const_bank(
    cubin: *const u8,
    cubin_len: usize,
    sh_ht: *const GclShEnt,
    sh_cap: usize,
    bank_id: u32,
    out_meta: *mut GclElfConstBankMeta,
) -> i32 {
    if out_meta.is_null() || !out_meta.is_aligned() {
        return 0;
    }
    let Some(bytes) = (unsafe { slice_from_raw(cubin, cubin_len) }) else {
        return 0;
    };
    let Some(ht) = (unsafe { slice_from_raw(sh_ht, sh_cap) }) else {
        return 0;
    };
    let meta = elf64_extract_const_bank(bytes, ht, bank_id);
    unsafe { out_meta.write(meta) };
    i32::from(meta.found != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_elf_enum_kernels(
    cubin: *const u8,
    cubin_len: usize,
    start_sec: u32,
    skip_empty_text: i32,
    out_entries: *mut GclElfKernelEntry,
    out_cap: usize,
    out_next_sec: *mut u32,
) -> usize {
    let Some(bytes) = (unsafe { slice_from_raw(cubin, cubin_len) }) else {
        if !out_next_sec.is_null() && out_next_sec.is_aligned() {
            unsafe { out_next_sec.write(u32::MAX) };
        }
        return 0;
    };
    let Some(entries) = (unsafe { slice_from_raw_mut(out_entries, out_cap) }) else {
        if !out_next_sec.is_null() && out_next_sec.is_aligned() {
            unsafe { out_next_sec.write(u32::MAX) };
        }
        return 0;
    };
    let mut next_sec = u32::MAX;
    let cnt = elf64_enum_kernels(bytes, start_sec, skip_empty_text != 0, entries, &mut next_sec);
    if !out_next_sec.is_null() && out_next_sec.is_aligned() {
        unsafe { out_next_sec.write(next_sec) };
    }
    cnt
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_fatbin_probe_container(
    hdr: *const u8,
    len: usize,
    out_probe: *mut GclFatbinProbeOut,
) -> i32 {
    if out_probe.is_null() || !out_probe.is_aligned() {
        return 0;
    }
    let Some(bytes) = (unsafe { slice_from_raw(hdr, len) }) else {
        return 0;
    };
    let pr = fatbin_probe_container(bytes);
    unsafe { out_probe.write(pr) };
    i32::from(pr.format != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_fatbin_select_cubin_v1v2(
    fb: *const u8,
    fb_len: usize,
    max_arch: u32,
    lazy_only: i32,
    out_rec: *mut FatbinRecordInfo,
) -> i32 {
    if out_rec.is_null() || !out_rec.is_aligned() {
        return 0;
    }
    let Some(bytes) = (unsafe { slice_from_raw(fb, fb_len) }) else {
        return 0;
    };
    match fatbin_select_cubin_v1v2(bytes, max_arch, lazy_only != 0) {
        Some(rec) => {
            unsafe { out_rec.write(rec) };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_fatbin_decompress_lz4_elf(
    payload: *const u8,
    payload_len: usize,
    comp_sz: usize,
    dst: *mut u8,
    dst_len: usize,
) -> i32 {
    let Some(src) = (unsafe { slice_from_raw(payload, payload_len) }) else {
        return 0;
    };
    let Some(out) = (unsafe { slice_from_raw_mut(dst, dst_len) }) else {
        return 0;
    };
    i32::from(fatbin_decompress_lz4_elf(src, comp_sz, out))
}

#[cfg(test)]
mod elf_fatbin_ffi_tests {
    use super::*;
    use core::ptr;

    #[test]
    fn elf_fatbin_and_wfi_ffi_null_guards() {
        assert_eq!(gcl_cuda_rs_pb_emit_wfi(ptr::null_mut(), 2), 0);
        let mut wfi = [0u32; 2];
        assert_eq!(gcl_cuda_rs_pb_emit_wfi(wfi.as_mut_ptr(), 1), 0);
        assert_eq!(gcl_cuda_rs_pb_emit_wfi(wfi.as_mut_ptr(), 2), 2);
        assert_eq!(wfi[0], method_hdr(1, 1, 1, 0x110));
        assert_eq!(wfi[1], 0);

        let mut isum = GclElfIndexSummary::default();
        assert_eq!(
            gcl_cuda_rs_elf_index_sections(ptr::null(), 64, ptr::null_mut(), 0, &mut isum),
            0
        );
        assert_eq!(
            gcl_cuda_rs_elf_index_sections(ptr::null(), 0, ptr::null_mut(), 0, ptr::null_mut()),
            0
        );

        let mut km = GclElfKernelMeta::default();
        assert_eq!(
            gcl_cuda_rs_elf_extract_kernel_meta(
                ptr::null(),
                64,
                ptr::null(),
                0,
                b"k".as_ptr(),
                1,
                ptr::null_mut(),
                0,
                &mut km
            ),
            0
        );

        let mut cb = GclElfConstBankMeta::default();
        assert_eq!(
            gcl_cuda_rs_elf_extract_const_bank(ptr::null(), 64, ptr::null(), 0, 3, &mut cb),
            0
        );

        let mut nxt = 0u32;
        assert_eq!(
            gcl_cuda_rs_elf_enum_kernels(ptr::null(), 64, 0, 1, ptr::null_mut(), 0, &mut nxt),
            0
        );
        assert_eq!(nxt, u32::MAX);

        let mut pr = GclFatbinProbeOut::default();
        assert_eq!(gcl_cuda_rs_fatbin_probe_container(ptr::null(), 16, &mut pr), 0);
        let mut rec = FatbinRecordInfo::default();
        assert_eq!(gcl_cuda_rs_fatbin_select_cubin_v1v2(ptr::null(), 16, 86, 0, &mut rec), 0);
        assert_eq!(
            gcl_cuda_rs_fatbin_decompress_lz4_elf(ptr::null(), 16, 0, ptr::null_mut(), 16),
            0
        );

        let mut pcnt = -1i32;
        assert_eq!(
            gcl_cuda_rs_mod_func_param_count(0, &mut pcnt),
            crate::module_mgr::CUDA_ERROR_INVALID_HANDLE
        );
        assert_eq!(
            gcl_cuda_rs_mod_func_param_count(0, ptr::null_mut()),
            crate::module_mgr::CUDA_ERROR_INVALID_VALUE
        );
        let mut poff = 0usize;
        let mut psz = 0usize;
        assert_eq!(
            gcl_cuda_rs_mod_func_param_info(0, 0, &mut poff, &mut psz),
            crate::module_mgr::CUDA_ERROR_INVALID_HANDLE
        );
    }
}

/* ==================== cuda_helpers FFI (Wave 53) ==================== */

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_mock_resolve_va(va: u64, len: usize) -> u64 {
    crate::cuda_helpers::MOCK_WDDM
        .lock()
        .resolve_va(va, len)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_mock_plan_req(
    op: u64,
    hdr2: u64,
    hdr3: u64,
    out: *mut crate::cuda_helpers::MockReqResult,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    let res = crate::cuda_helpers::MOCK_WDDM.lock().plan_req(op, hdr2, hdr3);
    unsafe { *out = res };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_mock_commit_alloc(
    slot_idx: u32,
    mem_ptr: u64,
    alloc_size: u64,
) -> u64 {
    crate::cuda_helpers::MOCK_WDDM
        .lock()
        .commit_alloc(slot_idx, mem_ptr, alloc_size)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_mock_plan_xfer(
    buf_id: u32,
    is_write: u32,
    offset: u64,
    len: u64,
    user_ptr: u64,
    out: *mut crate::cuda_helpers::MockXferResult,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    let res = crate::cuda_helpers::MOCK_WDDM
        .lock()
        .plan_xfer(buf_id, is_write, offset, len, user_ptr);
    unsafe { *out = res };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_mock_decode_inline_copy(
    prog_id: u32,
    param_bytes: u32,
    params: *const u8,
    params_len: usize,
    out_dp: *mut u64,
    out_sp: *mut u64,
    out_bytes: *mut usize,
) -> i32 {
    if params.is_null() || out_dp.is_null() || out_sp.is_null() || out_bytes.is_null() {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts(params, params_len) };
    match crate::cuda_helpers::MOCK_WDDM
        .lock()
        .decode_inline_copy(prog_id, param_bytes, slice)
    {
        Some((dp, sp, nb)) => {
            unsafe {
                *out_dp = dp;
                *out_sp = sp;
                *out_bytes = nb;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_sort_nonzero_desc(
    ops: *const u64,
    nops: usize,
    out_order: *mut u32,
    out_cap: usize,
) -> usize {
    if ops.is_null() || out_order.is_null() {
        return 0;
    }
    let os = unsafe { core::slice::from_raw_parts(ops, nops) };
    let od = unsafe { core::slice::from_raw_parts_mut(out_order, out_cap) };
    crate::cuda_helpers::sort_nonzero_desc(os, od)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_classify_env_value(flag_kind: u32, first_byte: u8, as_int: i32) -> u32 {
    crate::cuda_helpers::classify_env_value(flag_kind, first_byte, as_int)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_uva_param_range_check(
    raw: u64,
    host_lo: u64,
    host_hi: u64,
    port_lo: u64,
    port_hi: u64,
) -> u32 {
    crate::cuda_helpers::uva_param_range_check(raw, host_lo, host_hi, port_lo, port_hi)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_uva_kp_slot_bounds(
    off: u16,
    sz: u16,
    pbytes: usize,
    out_start: *mut usize,
    out_end: *mut usize,
) -> i32 {
    if out_start.is_null() || out_end.is_null() {
        return 0;
    }
    match crate::cuda_helpers::uva_kp_slot_bounds(off, sz, pbytes) {
        Some((s, e)) => {
            unsafe {
                *out_start = s;
                *out_end = e;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_batch_mem_validate_entry(
    entry: *const u8,
    entry_len: usize,
    v2: i32,
    out: *mut crate::cuda_helpers::BatchMemCheck,
) -> i32 {
    if entry.is_null() || out.is_null() {
        return crate::cuda_helpers::CUDA_ERROR_INVALID_VALUE;
    }
    let slice = unsafe { core::slice::from_raw_parts(entry, entry_len) };
    let r = crate::cuda_helpers::batch_mem_validate_entry(slice, v2 != 0);
    unsafe { *out = r };
    r.cuda_rc
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_aux_eq(
    orig_kind: u8,
    new_kind: u8,
    uc_a: u8,
    uc_b: u8,
    val_a: u32,
    val_b: u32,
    dst_a: u64,
    dst_b: u64,
    src_a: u64,
    src_b: u64,
    len_a: u64,
    len_b: u64,
    sp_a: u32,
    sp_b: u32,
    dp_a: u32,
    dp_b: u32,
    w_a: u32,
    w_b: u32,
    h_a: u32,
    h_b: u32,
) -> i32 {
    if crate::cuda_helpers::graph_aux_eq(
        orig_kind, new_kind, uc_a, uc_b, val_a, val_b, dst_a, dst_b, src_a, src_b,
        len_a, len_b, sp_a, sp_b, dp_a, dp_b, w_a, w_b, h_a, h_b,
    ) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_peer_bar1_side(
    sdev: i32,
    ddev: i32,
    ex_dev: i32,
    src_va: u64,
    dst_va: u64,
    len: u64,
) -> u32 {
    crate::cuda_helpers::graph_peer_bar1_side(sdev, ddev, ex_dev, src_va, dst_va, len)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_graph_node_type_info(
    node_type: i32,
    out_payload_off: *mut u32,
) -> u32 {
    let mut off = 0u32;
    let mask = crate::cuda_helpers::graph_node_type_info(node_type, &mut off);
    if !out_payload_off.is_null() {
        unsafe { *out_payload_off = off };
    }
    mask
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_memcpy3d_slice_step(
    width_bytes: u64,
    height: u64,
    src_y_base: u64,
    src_z_base: u64,
    src_pitch: u64,
    src_height: u64,
    dst_y_base: u64,
    dst_z_base: u64,
    dst_pitch: u64,
    dst_height: u64,
    z: u64,
    out: *mut crate::cuda_helpers::Memcpy3dSliceStep,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    let mut s = crate::cuda_helpers::Memcpy3dSliceStep::default();
    if crate::cuda_helpers::memcpy3d_slice_step(
        width_bytes, height, src_y_base, src_z_base, src_pitch, src_height,
        dst_y_base, dst_z_base, dst_pitch, dst_height, z, &mut s,
    ) {
        unsafe { *out = s };
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_memcpy2d_needs_h2d_snap(st: i32, dt: i32, src: u64, len: u64) -> i32 {
    if crate::cuda_helpers::memcpy2d_needs_h2d_snap(st, dt, src, len) { 1 } else { 0 }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_pack_inline_d2d_launch(
    src_va: u64,
    dst_va: u64,
    byte_count: u64,
    out: *mut crate::cuda_helpers::InlineD2dLaunch,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    match crate::cuda_helpers::pack_inline_d2d_launch(src_va, dst_va, byte_count) {
        Some(v) => {
            unsafe { *out = v };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_fill_kernel_param_ptrs(
    base_ptr: u64,
    kp_ords: *const u16,
    kp_offs: *const u16,
    nparams: usize,
    out_ptrs: *mut u64,
    out_cap: usize,
) {
    if kp_ords.is_null() || kp_offs.is_null() || out_ptrs.is_null() {
        return;
    }
    let ords = unsafe { core::slice::from_raw_parts(kp_ords, nparams) };
    let offs = unsafe { core::slice::from_raw_parts(kp_offs, nparams) };
    let out = unsafe { core::slice::from_raw_parts_mut(out_ptrs, out_cap) };
    crate::cuda_helpers::fill_kernel_param_ptrs(base_ptr, ords, offs, out);
}
#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_check_node_ref(
    magic: u32,
    has_graph: i32,
    idx: u32,
    count: u32,
    ptr_match: i32,
) -> i32 {
    crate::cuda_helpers::graph_validate_node_ref(magic, has_graph != 0, idx, count, ptr_match != 0)
}
#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_validate_add_slot(
    has_graph: i32,
    has_meta: i32,
    count: u32,
    max_nodes: u32,
) -> i32 {
    crate::cuda_helpers::graph_validate_add_slot(has_graph != 0, has_meta != 0, count, max_nodes)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_exec_kind_allowed(
    orig_kind: u8,
    kind: u8,
    allowed_mask: u32,
) -> i32 {
    if crate::cuda_helpers::graph_exec_kind_allowed(orig_kind, kind, allowed_mask) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_memcpy2d_ce_disjoint(
    sd: u64,
    dd: u64,
    sp: u64,
    dp: u64,
    w: u64,
    h: u64,
) -> i32 {
    if crate::cuda_helpers::memcpy2d_ce_disjoint(sd, dd, sp, dp, w, h) { 1 } else { 0 }
}


/* ==================== Track 3 FFI: Stack Limit, QPC Prof, Host/UVA Pins & Helpers ==================== */

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ctx_clamp_stack_limit(value: usize) -> usize {
    crate::cuda_helpers::clamp_stack_limit(value)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ctx_set_stack_limit(ctx_key: u64, value: usize) -> usize {
    crate::cuda_helpers::CTX_STACK_LIMITS.lock().set(ctx_key, value)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ctx_get_stack_limit(ctx_key: u64) -> usize {
    crate::cuda_helpers::CTX_STACK_LIMITS.lock().get(ctx_key)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_ctx_clear_stack_limit(ctx_key: u64) {
    crate::cuda_helpers::CTX_STACK_LIMITS.lock().clear(ctx_key);
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_func_set_unbounded_stack(
    func_handle: u64,
    mod_handle: u64,
    is_unbounded: i32,
) {
    crate::cuda_helpers::UNBOUNDED_STACK_FUNCS
        .lock()
        .set(func_handle, mod_handle, is_unbounded != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_func_clear_mod_unbounded_stack(mod_handle: u64) {
    crate::cuda_helpers::UNBOUNDED_STACK_FUNCS
        .lock()
        .clear_module(mod_handle);
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_effective_func_lmem(
    fn_lmem: u32,
    func_handle: u64,
    ctx_key: u64,
) -> u32 {
    crate::cuda_helpers::effective_func_lmem(fn_lmem, func_handle, ctx_key)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_qpc_inc(id: u32, delta: i64) {
    crate::cuda_helpers::QPC_PROF.lock().inc(id, delta);
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_qpc_add_timed(kind: u32, extra: i64, ticks: i64) -> i64 {
    crate::cuda_helpers::QPC_PROF.lock().add_timed(kind, extra, ticks)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_qpc_inc_aux_kind(aux_kind: u32) {
    crate::cuda_helpers::QPC_PROF.lock().inc_aux_kind(aux_kind);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_qpc_record_sync(
    bkt: i32,
    why_cstr: *const u8,
    via_um: i32,
    dt: i64,
) -> i64 {
    let why = if why_cstr.is_null() {
        &[][..]
    } else {
        let mut n = 0usize;
        while n < 64 && unsafe { *why_cstr.add(n) } != 0 {
            n += 1;
        }
        unsafe { core::slice::from_raw_parts(why_cstr, n) }
    };
    crate::cuda_helpers::QPC_PROF
        .lock()
        .record_sync(bkt, why, via_um, dt)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_qpc_record_apw(nb: i64, hr_milli: i64) {
    crate::cuda_helpers::QPC_PROF.lock().record_apw(nb, hr_milli);
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_qpc_record_l2p(val: i64) {
    crate::cuda_helpers::QPC_PROF.lock().record_l2p(val);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_qpc_format_report(
    pid: u32,
    w32_on: i32,
    freq: i64,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if out_buf.is_null() || out_cap == 0 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out_buf, out_cap) };
    crate::cuda_helpers::QPC_PROF
        .lock()
        .format_report(pid, w32_on, freq, slice)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_host_pin_record(
    host: u64,
    req_len: usize,
    alloc_len: usize,
    owner_dev: i32,
    flags: u32,
    is_valloc: i32,
) -> i32 {
    crate::cuda_helpers::HOST_PINS
        .lock()
        .record(host, req_len, alloc_len, owner_dev, flags, is_valloc != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_host_pin_remove(
    host: u64,
    caller_only: i32,
    out_shadows64: *mut u64,
) -> i32 {
    let mut sh = [0u64; crate::cuda_helpers::HOST_PIN_DEVS];
    let rc = crate::cuda_helpers::HOST_PINS
        .lock()
        .remove(host, caller_only != 0, &mut sh);
    if !out_shadows64.is_null() {
        let dst = unsafe { core::slice::from_raw_parts_mut(out_shadows64, crate::cuda_helpers::HOST_PIN_DEVS) };
        dst.copy_from_slice(&sh);
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_host_pin_lookup_dev(
    ptr: u64,
    cur_dev: i32,
    out: *mut crate::cuda_helpers::HostPinLookup,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    match crate::cuda_helpers::HOST_PINS.lock().lookup_for_dev(ptr, cur_dev) {
        Some(v) => {
            unsafe { *out = v };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_host_pin_commit_shadow(
    slot: i32,
    base_host: u64,
    dev: i32,
    new_shadow: u64,
) -> u64 {
    crate::cuda_helpers::HOST_PINS
        .lock()
        .commit_shadow(slot, base_host, dev, new_shadow)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_host_pin_get_flags(ptr: u64, out_flags: *mut u32) -> i32 {
    if out_flags.is_null() {
        return 0;
    }
    match crate::cuda_helpers::HOST_PINS.lock().get_flags(ptr) {
        Some(f) => {
            unsafe { *out_flags = f };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_uva_pin_clear() {
    crate::cuda_helpers::UVA_PINS.lock().clear();
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_uva_pin_hi_idx() -> i32 {
    crate::cuda_helpers::UVA_PINS.lock().hi_idx()
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_uva_pin_find_free() -> i32 {
    crate::cuda_helpers::UVA_PINS.lock().find_free_slot()
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_uva_pin_insert(
    slot: u32,
    dev: i32,
    host: u64,
    len: usize,
    gpu_va: u64,
    flags: u32,
) -> i32 {
    if crate::cuda_helpers::UVA_PINS.lock().insert(slot, dev, host, len, gpu_va, flags) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_uva_pin_remove(slot: u32) {
    crate::cuda_helpers::UVA_PINS.lock().remove_slot(slot);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_uva_pin_update_flags(
    dev: i32,
    host: u64,
    len: usize,
    add_flags: u32,
    out: *mut crate::cuda_helpers::UvaPinInfo,
) -> i32 {
    match crate::cuda_helpers::UVA_PINS.lock().update_existing_flags(dev, host, len, add_flags) {
        Some(v) => {
            if !out.is_null() {
                unsafe { *out = v };
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_uva_pin_find_next_host(
    host: u64,
    start_slot: u32,
    out: *mut crate::cuda_helpers::UvaPinInfo,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    match crate::cuda_helpers::UVA_PINS.lock().find_next_for_host(host, start_slot) {
        Some(v) => {
            unsafe { *out = v };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_uva_pin_find_portable_base(
    base_host: u64,
    flags_mask: u32,
    out: *mut crate::cuda_helpers::UvaPinInfo,
) -> i32 {
    match crate::cuda_helpers::UVA_PINS.lock().find_portable_by_base(base_host, flags_mask) {
        Some(v) => {
            if !out.is_null() {
                unsafe { *out = v };
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_uva_pin_find_containing(
    ptr: u64,
    exclude_dev: i32,
    require_portable: i32,
    out_in_any: *mut i32,
    out: *mut crate::cuda_helpers::UvaPinInfo,
) -> i32 {
    let (in_any, opt) = crate::cuda_helpers::UVA_PINS
        .lock()
        .find_containing(ptr, exclude_dev, require_portable != 0);
    if !out_in_any.is_null() {
        unsafe { *out_in_any = if in_any { 1 } else { 0 } };
    }
    match opt {
        Some(v) => {
            if !out.is_null() {
                unsafe { *out = v };
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_uva_pin_get_flags(ptr: u64, out_flags: *mut u32) -> i32 {
    if out_flags.is_null() {
        return 0;
    }
    match crate::cuda_helpers::UVA_PINS.lock().get_flags(ptr) {
        Some(f) => {
            unsafe { *out_flags = f };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_uva_pin_stream_flag_lookup(
    dev: i32,
    addr: u64,
    width: usize,
    out_hp: *mut u64,
) -> i32 {
    let (rc, hp) = crate::cuda_helpers::UVA_PINS.lock().stream_flag_lookup(dev, addr, width);
    if rc == 1 && !out_hp.is_null() {
        unsafe { *out_hp = hp };
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_parse_kmdf_index(val_cstr: *const u8) -> i32 {
    if val_cstr.is_null() {
        return crate::cuda_helpers::parse_kmdf_index(None);
    }
    let mut n = 0usize;
    while n < 16 && unsafe { *val_cstr.add(n) } != 0 {
        n += 1;
    }
    let s = unsafe { core::slice::from_raw_parts(val_cstr, n) };
    crate::cuda_helpers::parse_kmdf_index(Some(s))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_host_arg_selected(
    table_cstr: *const u8,
    name_cstr: *const u8,
    ordinal: u32,
) -> i32 {
    if table_cstr.is_null() || name_cstr.is_null() {
        return 0;
    }
    let mut tn = 0usize;
    while tn < 4096 && unsafe { *table_cstr.add(tn) } != 0 {
        tn += 1;
    }
    let mut nn = 0usize;
    while nn < 512 && unsafe { *name_cstr.add(nn) } != 0 {
        nn += 1;
    }
    let tbl = unsafe { core::slice::from_raw_parts(table_cstr, tn) };
    let nm = unsafe { core::slice::from_raw_parts(name_cstr, nn) };
    if crate::cuda_helpers::host_arg_selected(tbl, nm, ordinal) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_format_hang_diag(
    tag_cstr: *const u8,
    regs_56: *const u64,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if regs_56.is_null() || out_buf.is_null() || out_cap == 0 {
        return 0;
    }
    let tag = if tag_cstr.is_null() {
        "?"
    } else {
        let mut n = 0usize;
        while n < 32 && unsafe { *tag_cstr.add(n) } != 0 {
            n += 1;
        }
        core::str::from_utf8(unsafe { core::slice::from_raw_parts(tag_cstr, n) }).unwrap_or("?")
    };
    let flat = unsafe { core::slice::from_raw_parts(regs_56, 56) };
    let mut regs = [[0u64; 8]; 7];
    for r in 0..7 {
        regs[r].copy_from_slice(&flat[r * 8..(r + 1) * 8]);
    }
    let out = unsafe { core::slice::from_raw_parts_mut(out_buf, out_cap) };
    crate::cuda_helpers::format_hang_diag(tag, &regs, out)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_error_name(err: i32) -> *const u8 {
    crate::cuda_helpers::cuda_error_name_cstr(err).as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_error_string(err: i32) -> *const u8 {
    crate::cuda_helpers::cuda_error_string_cstr(err).as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_pack_fuse_read_launch(
    src_va: u64,
    dst_va: u64,
    len: u64,
    out: *mut crate::cuda_helpers::FuseReadLaunch,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    match crate::cuda_helpers::pack_fuse_read_launch(src_va, dst_va, len) {
        Some(v) => {
            unsafe { *out = v };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_validate_zero_memset_fuse(
    kind: u8,
    uc: u8,
    val32: u32,
    len: u64,
    h: u32,
    dst_va: u64,
    max_zero_bytes: u64,
) -> u64 {
    crate::cuda_helpers::validate_zero_memset_fuse(kind, uc, val32, len, h, dst_va, max_zero_bytes)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_plan_memcpy2d_host_ce(
    width: usize,
    height: usize,
    sp: usize,
    dp: usize,
    is_h2d: i32,
    max_stg_bytes: usize,
    out: *mut crate::cuda_helpers::Memcpy2dHostCePlan,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    let p = crate::cuda_helpers::plan_memcpy2d_host_ce(width, height, sp, dp, is_h2d != 0, max_stg_bytes);
    unsafe { *out = p };
    p.eligible as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_mem_advise_apply(
    advice: i32,
    device: i32,
    io_read_mostly: *mut i32,
    io_pref_loc: *mut i32,
) {
    if io_read_mostly.is_null() || io_pref_loc.is_null() {
        return;
    }
    let mut rm = unsafe { *io_read_mostly };
    let mut pl = unsafe { *io_pref_loc };
    crate::cuda_helpers::mem_advise_apply(advice, device, &mut rm, &mut pl);
    unsafe {
        *io_read_mostly = rm;
        *io_pref_loc = pl;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mem_range_get_attr(
    attribute: i32,
    has_buf: i32,
    read_mostly: i32,
    pref_loc: i32,
    buf_dev: i32,
    cur_dev: i32,
) -> i32 {
    crate::cuda_helpers::mem_range_get_attr(
        attribute,
        has_buf != 0,
        read_mostly,
        pref_loc,
        buf_dev,
        cur_dev,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_occ_best_block_const(
    max_thr: i32,
    max_blk: i32,
    max_smem: i32,
    regs: u32,
    static_smem: u32,
    dyn_smem: u64,
    block_limit: i32,
    sm_count: i32,
    out_min_grid: *mut i32,
    out_block_size: *mut i32,
) {
    let (mg, bs) = crate::cuda_helpers::occ_best_block_size_const(
        max_thr, max_blk, max_smem, regs, static_smem, dyn_smem, block_limit, sm_count,
    );
    if !out_min_grid.is_null() {
        unsafe { *out_min_grid = mg };
    }
    if !out_block_size.is_null() {
        unsafe { *out_block_size = bs };
    }
}


#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_hist_push_batch(
    tag: u32,
    items: *const crate::cuda_helpers::HistItem,
    count: u32,
) {
    if items.is_null() || count == 0 {
        return;
    }
    let n = (count as usize).min(32);
    let slice = unsafe { core::slice::from_raw_parts(items, n) };
    crate::cuda_helpers::HIST_BATCH.lock().push_batch(tag, slice);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_hist_get_slot_hdr(
    rel: u32,
    out_tag: *mut u32,
    out_n: *mut u32,
) {
    let (tag, n) = crate::cuda_helpers::HIST_BATCH.lock().get_slot_hdr(rel);
    if !out_tag.is_null() {
        unsafe { *out_tag = tag };
    }
    if !out_n.is_null() {
        unsafe { *out_n = n };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_hist_get_item(
    rel: u32,
    k: u32,
    out: *mut crate::cuda_helpers::HistItem,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    match crate::cuda_helpers::HIST_BATCH.lock().get_item(rel, k) {
        Some(it) => {
            unsafe { *out = it };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_peer_stat_record(
    path: u32,
    src: i32,
    dst: i32,
    len: u64,
    out_calls: *mut u64,
    out_bytes: *mut u64,
) -> i32 {
    let (should_log, calls, bytes) = crate::cuda_helpers::PEER_STATS
        .lock()
        .record(path, src, dst, len);
    if !out_calls.is_null() {
        unsafe { *out_calls = calls };
    }
    if !out_bytes.is_null() {
        unsafe { *out_bytes = bytes };
    }
    if should_log { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_watch_va_check_fused(
    watch_va: u64,
    prog_id: u32,
    param_bytes: u32,
    params: *const u8,
    params_len: usize,
    out_src: *mut u64,
    out_dst: *mut u64,
    out_len: *mut u64,
) -> i32 {
    if params.is_null() || params_len == 0 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts(params, params_len) };
    match crate::cuda_helpers::watch_va_check_fused(watch_va, prog_id, param_bytes, slice) {
        Some((s, d, l)) => {
            if !out_src.is_null() { unsafe { *out_src = s }; }
            if !out_dst.is_null() { unsafe { *out_dst = d }; }
            if !out_len.is_null() { unsafe { *out_len = l }; }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_parse_peer_env(no_peer_first: u8, en_peer_first: u8) -> i32 {
    crate::cuda_helpers::parse_peer_env_override(no_peer_first, en_peer_first)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_h2d_pp_chunk(byte_count: usize, ring_bank: usize) -> usize {
    crate::cuda_helpers::h2d_pp_chunk(byte_count, ring_bank)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_aux_async_h2d_ok(
    um_ready: i32,
    push_va: u64,
    dst: u64,
    len: u64,
    w32_on: i32,
) -> i32 {
    if crate::cuda_helpers::graph_aux_async_h2d_ok(um_ready != 0, push_va, dst, len, w32_on != 0) {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_aux_memset_2d_rows(
    kind: u8,
    h: u32,
    sp: u32,
    w: u32,
) -> u32 {
    crate::cuda_helpers::graph_aux_memset_2d_rows(kind, h, sp, w)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_jit_guard_action(
    total_kernels: u32,
    accepted: u32,
    rejected: u32,
    prefer_cand: i32,
) -> u32 {
    crate::cuda_helpers::jit_guard_action(total_kernels, accepted, rejected, prefer_cand != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_is_gpu_va_range(va: u64) -> i32 {
    if crate::cuda_helpers::is_gpu_va_range(va) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_format_hw_status(
    rep_8: *const u64,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if rep_8.is_null() || out_buf.is_null() || out_cap == 0 {
        return 0;
    }
    let flat = unsafe { core::slice::from_raw_parts(rep_8, 8) };
    let mut rep = [0u64; 8];
    rep.copy_from_slice(flat);
    let out = unsafe { core::slice::from_raw_parts_mut(out_buf, out_cap) };
    crate::cuda_helpers::format_hw_status_line(&rep, out)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_format_prof_summary(
    vals_12: *const u64,
    ops: *const u64,
    ops_len: usize,
    order: *const u32,
    order_len: usize,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if vals_12.is_null() || out_buf.is_null() || out_cap == 0 {
        return 0;
    }
    let vf = unsafe { core::slice::from_raw_parts(vals_12, 12) };
    let mut vals = [0u64; 12];
    vals.copy_from_slice(vf);
    let ops_sl = if ops.is_null() || ops_len == 0 {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(ops, ops_len) }
    };
    let ord_sl = if order.is_null() || order_len == 0 {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(order, order_len) }
    };
    let out = unsafe { core::slice::from_raw_parts_mut(out_buf, out_cap) };
    crate::cuda_helpers::format_prof_summary(&vals, ops_sl, ord_sl, out)
}
