//! Pure `#![no_std]` persistent disk + in-memory PTX->CUBIN JIT cache helper
//! and unified `CUjit_option` compile-config / `ptxas` CLI flag builder.
//!
//! Zero heap allocations, zero panics (`PANIC_SYMS=0`), bounds- and alignment-checked
//! C ABI exports for `win/gcl_kmdf/gcl_nvcuda.c`.

use crate::ctx_stream::{
    CUDA_ERROR_INVALID_VALUE, CUDA_SUCCESS, GclJitOptions, JIT_FLAG_DEBUG_INFO,
    JIT_FLAG_HAS_MAX_REGS, JIT_FLAG_HAS_OPT_LEVEL, JIT_FLAG_HAS_TARGET_SM, JIT_FLAG_LINE_INFO,
    JIT_FLAG_LOG_VERBOSE, MAX_JIT_OPTIONS, parse_jit_options,
};

/// Bump whenever cache key encoding or default `ptxas` flags change.
pub const GCL_JIT_CACHE_SCHEMA_VER: u32 = 1;

pub const GCL_JIT_FLAG_OPT_LEVEL_MASK: u32 = 0x07;
pub const GCL_JIT_FLAG_DEBUG_INFO: u32 = 1 << 3;
pub const GCL_JIT_FLAG_LINE_INFO: u32 = 1 << 4;
pub const GCL_JIT_FLAG_VERBOSE: u32 = 1 << 5;
pub const GCL_JIT_FLAG_HAS_MAX_REGS: u32 = 1 << 6;
pub const GCL_JIT_FLAG_HAS_TARGET_SM: u32 = 1 << 7;
pub const GCL_JIT_FLAG_CACHE_MODE_SHIFT: u32 = 8;
pub const GCL_JIT_FLAG_CACHE_MODE_MASK: u32 = 0x0F << GCL_JIT_FLAG_CACHE_MODE_SHIFT;
pub const GCL_JIT_FLAG_FALLBACK_SHIFT: u32 = 12;
pub const GCL_JIT_FLAG_FALLBACK_MASK: u32 = 0x03 << GCL_JIT_FLAG_FALLBACK_SHIFT;
pub const GCL_JIT_FLAG_MAX_REGS_SHIFT: u32 = 16;
pub const GCL_JIT_FLAG_MAX_REGS_MASK: u32 = 0xFF << GCL_JIT_FLAG_MAX_REGS_SHIFT;
pub const GCL_JIT_FLAG_THREADS_NONZERO: u32 = 1 << 24;

/// C ABI compile configuration derived from `CUjit_option` arrays.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclJitCompileConfig {
    pub info_log_buf: u64,
    pub error_log_buf: u64,
    pub info_log_size: u32,
    pub error_log_size: u32,
    pub target_sm: u32,
    pub opt_level: u32,
    pub max_registers: u32,
    pub threads_per_block: u32,
    pub jit_opt_flags: u32,
    pub flags_mask: u32,
    pub fallback_strategy: u32,
    pub cache_mode: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclJitCompileConfig>() == 56);
};

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

#[inline]
const fn fnv_byte(h: u64, b: u8) -> u64 {
    (h ^ (b as u64)).wrapping_mul(FNV_PRIME)
}

#[inline]
fn fnv_u32(mut h: u64, v: u32) -> u64 {
    let bytes = v.to_le_bytes();
    let mut i = 0usize;
    while i < 4 {
        h = fnv_byte(h, bytes[i]);
        i += 1;
    }
    h
}

#[inline]
fn fnv_u64(mut h: u64, v: u64) -> u64 {
    let bytes = v.to_le_bytes();
    let mut i = 0usize;
    while i < 8 {
        h = fnv_byte(h, bytes[i]);
        i += 1;
    }
    h
}

/// SplitMix64 finalizer avalanche to harden 64-bit FNV-1a against similar-prefix collisions.
#[inline]
const fn avalanche64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Computes a deterministic 64-bit cache key over `(schema, sm_target, jit_opt_flags, rewrite_mode, ptx_bytes)`.
pub fn compute_jit_cache_key(
    ptx: &[u8],
    sm_target: u32,
    jit_opt_flags: u32,
    rewrite_mode: u32,
) -> u64 {
    let mut h = FNV_OFFSET;
    h = fnv_u32(h, GCL_JIT_CACHE_SCHEMA_VER);
    h = fnv_u32(h, sm_target);
    h = fnv_u32(h, jit_opt_flags);
    h = fnv_u32(h, rewrite_mode);
    h = fnv_u64(h, ptx.len() as u64);
    let mut i = 0usize;
    while i < ptx.len() {
        h = fnv_byte(h, ptx[i]);
        i += 1;
    }
    // Secondary mixing pass using SipHash-style rotate-add-xor on final word.
    let mut s = avalanche64(h ^ (sm_target as u64).rotate_left(17) ^ (rewrite_mode as u64).rotate_left(41));
    s ^= (ptx.len() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    avalanche64(s)
}

/// Packs parsed `GclJitOptions` into canonical `jit_opt_flags` bits for cache keying.
pub const fn jit_opt_flags_from_options(opts: &GclJitOptions) -> u32 {
    let opt_level = if (opts.flags_mask & JIT_FLAG_HAS_OPT_LEVEL) != 0 {
        opts.opt_level & GCL_JIT_FLAG_OPT_LEVEL_MASK
    } else {
        3 // Default matches ptxas -O3
    };
    let mut flags = opt_level;
    if (opts.flags_mask & JIT_FLAG_DEBUG_INFO) != 0 {
        flags |= GCL_JIT_FLAG_DEBUG_INFO;
    }
    if (opts.flags_mask & JIT_FLAG_LINE_INFO) != 0 {
        flags |= GCL_JIT_FLAG_LINE_INFO;
    }
    if (opts.flags_mask & JIT_FLAG_LOG_VERBOSE) != 0 {
        flags |= GCL_JIT_FLAG_VERBOSE;
    }
    if (opts.flags_mask & JIT_FLAG_HAS_MAX_REGS) != 0 && opts.max_registers > 0 {
        flags |= GCL_JIT_FLAG_HAS_MAX_REGS;
        flags |= (opts.max_registers & 0xFF) << GCL_JIT_FLAG_MAX_REGS_SHIFT;
    }
    if (opts.flags_mask & JIT_FLAG_HAS_TARGET_SM) != 0 {
        flags |= GCL_JIT_FLAG_HAS_TARGET_SM;
    }
    flags |= (opts.cache_mode & 0x0F) << GCL_JIT_FLAG_CACHE_MODE_SHIFT;
    flags |= (opts.fallback_strategy & 0x03) << GCL_JIT_FLAG_FALLBACK_SHIFT;
    if opts.threads_per_block > 0 {
        flags |= GCL_JIT_FLAG_THREADS_NONZERO;
    }
    flags
}

/// Builds a `GclJitCompileConfig` from raw `CUjit_option` slices by delegating
/// validation to `crate::ctx_stream::parse_jit_options`.
pub fn build_compile_config(
    options: &[u32],
    values: &[u64],
    default_sm: u32,
) -> Result<GclJitCompileConfig, i32> {
    let parsed = parse_jit_options(options, values)?;
    let opt_level = if (parsed.flags_mask & JIT_FLAG_HAS_OPT_LEVEL) != 0 {
        parsed.opt_level.min(4)
    } else {
        3
    };
    let target_sm = if (parsed.flags_mask & JIT_FLAG_HAS_TARGET_SM) != 0 && parsed.target_sm != 0 {
        if parsed.target_sm >= 10_000 {
            parsed.target_sm - 10_000
        } else {
            parsed.target_sm
        }
    } else if default_sm >= 60 {
        default_sm
    } else {
        86
    };
    let jit_opt_flags = jit_opt_flags_from_options(&parsed);
    Ok(GclJitCompileConfig {
        info_log_buf: parsed.info_log_buf,
        error_log_buf: parsed.error_log_buf,
        info_log_size: parsed.info_log_size,
        error_log_size: parsed.error_log_size,
        target_sm,
        opt_level,
        max_registers: parsed.max_registers,
        threads_per_block: parsed.threads_per_block,
        jit_opt_flags,
        flags_mask: parsed.flags_mask,
        fallback_strategy: parsed.fallback_strategy,
        cache_mode: parsed.cache_mode,
    })
}

#[inline]
fn push_bytes(out: &mut [u8], pos: &mut usize, s: &[u8]) -> bool {
    if out.is_empty() || *pos + s.len() >= out.len() {
        return false;
    }
    let end = *pos + s.len();
    out[*pos..end].copy_from_slice(s);
    *pos = end;
    true
}

#[inline]
fn push_u32_dec(out: &mut [u8], pos: &mut usize, mut val: u32) -> bool {
    let mut tmp = [0u8; 10];
    let mut n = 0usize;
    if val == 0 {
        return push_bytes(out, pos, b"0");
    }
    while val > 0 && n < tmp.len() {
        tmp[n] = b'0' + (val % 10) as u8;
        val /= 10;
        n += 1;
    }
    while n > 0 {
        n -= 1;
        if !push_bytes(out, pos, &[tmp[n]]) {
            return false;
        }
    }
    true
}

/// Formats `val` as 16 lowercase hexadecimal ASCII bytes (NUL-terminated if `out.len() >= 17`).
pub fn format_hex_u64(val: u64, out: &mut [u8]) -> usize {
    if out.len() < 16 {
        return 0;
    }
    let mut i = 0usize;
    while i < 16 {
        let shift = (15 - i) * 4;
        out[i] = HEX_LOWER[((val >> shift) & 0xF) as usize];
        i += 1;
    }
    if out.len() >= 17 {
        out[16] = 0;
    }
    16
}

/// Formats `"<16-hex>.cubin\0"` into `out`. Returns length excluding NUL, or 0 on overflow.
pub fn format_cache_filename(key: u64, out: &mut [u8]) -> usize {
    if out.len() < 23 {
        return 0;
    }
    let mut pos = format_hex_u64(key, out);
    if pos != 16 {
        return 0;
    }
    if !push_bytes(out, &mut pos, b".cubin") {
        return 0;
    }
    out[pos] = 0;
    pos
}

/// Formats `ptxas` CLI flags (`-arch=sm_XX -O<N> [--maxrregcount=R] [-g] [-lineinfo]`).
/// Returns length excluding trailing NUL, or 0 if buffer is too small.
pub fn format_ptxas_flags(cfg: &GclJitCompileConfig, default_sm: u32, out: &mut [u8]) -> usize {
    if out.is_empty() {
        return 0;
    }
    let sm = if cfg.target_sm >= 60 {
        cfg.target_sm
    } else if default_sm >= 60 {
        default_sm
    } else {
        86
    };
    let opt = if cfg.flags_mask != 0 || cfg.opt_level != 0 {
        cfg.opt_level.min(4)
    } else {
        3
    };
    let mut pos = 0usize;
    if !push_bytes(out, &mut pos, b"-arch=sm_")
        || !push_u32_dec(out, &mut pos, sm)
        || !push_bytes(out, &mut pos, b" -O")
        || !push_u32_dec(out, &mut pos, opt)
    {
        return 0;
    }
    if (cfg.flags_mask & JIT_FLAG_HAS_MAX_REGS) != 0 && cfg.max_registers > 0 {
        if !push_bytes(out, &mut pos, b" --maxrregcount=")
            || !push_u32_dec(out, &mut pos, cfg.max_registers.min(255))
        {
            return 0;
        }
    }
    if (cfg.flags_mask & JIT_FLAG_DEBUG_INFO) != 0 && !push_bytes(out, &mut pos, b" -g") {
        return 0;
    }
    if (cfg.flags_mask & JIT_FLAG_LINE_INFO) != 0 && !push_bytes(out, &mut pos, b" -lineinfo") {
        return 0;
    }
    if cfg.threads_per_block > 0 && (cfg.flags_mask & JIT_FLAG_HAS_MAX_REGS) == 0 {
        // ptxas accepts -v for verbose only; keep output clean and valid.
    }
    out[pos] = 0;
    pos
}

/// Validates that a cached disk CUBIN blob is a structurally sound 64-bit little-endian
/// CUDA ELF (`EM_CUDA == 190`) whose section header table fits inside `cubin`.
pub fn validate_cached_cubin(cubin: &[u8]) -> bool {
    if cubin.len() < 64 {
        return false;
    }
    if &cubin[0..4] != b"\x7fELF" || cubin[4] != 2 || cubin[5] != 1 {
        return false;
    }
    let e_machine = u16::from_le_bytes([cubin[18], cubin[19]]);
    if e_machine != 190 {
        return false;
    }
    let e_shoff = u64::from_le_bytes([
        cubin[40], cubin[41], cubin[42], cubin[43], cubin[44], cubin[45], cubin[46], cubin[47],
    ]);
    let e_shentsize = u16::from_le_bytes([cubin[58], cubin[59]]) as u64;
    let e_shnum = u16::from_le_bytes([cubin[60], cubin[61]]) as u64;
    if e_shentsize < 64 || e_shnum == 0 {
        return false;
    }
    let Some(sh_bytes) = e_shentsize.checked_mul(e_shnum) else {
        return false;
    };
    let Some(sh_end) = e_shoff.checked_add(sh_bytes) else {
        return false;
    };
    sh_end <= cubin.len() as u64
}

/// Parses `GCL6_PTX_CUTLASS_OPT` env string into mode: `0`=off, `1`=force prefix, `2`=guard/auto.
pub fn parse_cutlass_mode_env(val: &[u8]) -> i32 {
    if val.is_empty() {
        return 0;
    }
    if val == b"0" || val.eq_ignore_ascii_case(b"off") {
        return 0;
    }
    if val == b"2" || val.eq_ignore_ascii_case(b"guard") || val.eq_ignore_ascii_case(b"auto") {
        return 2;
    }
    1
}

/// Selects the persistent disk cache directory (`%LOCALAPPDATA%\GCL6\jit_cache` with
/// fallback to `%TEMP%\gcl6_jit_cache`). Returns `0` when disabled or invalid.
pub fn select_disk_cache_dir(
    local_appdata: &[u8],
    temp_dir: &[u8],
    disable_env: &[u8],
    out: &mut [u8],
) -> usize {
    if disable_env == b"1" || disable_env.eq_ignore_ascii_case(b"true") {
        return 0;
    }
    let (base, suffix): (&[u8], &[u8]) = if !local_appdata.is_empty() {
        (local_appdata, b"GCL6\\jit_cache")
    } else if !temp_dir.is_empty() {
        (temp_dir, b"gcl6_jit_cache")
    } else {
        return 0;
    };
    let mut b_end = base.len();
    while b_end > 0 && (base[b_end - 1] == b'\\' || base[b_end - 1] == b'/') {
        b_end -= 1;
    }
    if b_end == 0 {
        return 0;
    }
    let mut pos = 0usize;
    if !push_bytes(out, &mut pos, &base[..b_end])
        || !push_bytes(out, &mut pos, b"\\")
        || !push_bytes(out, &mut pos, suffix)
    {
        return 0;
    }
    out[pos] = 0;
    pos
}

/// Builds final `<dir>\<hex>.cubin` and atomic temp `<dir>\<hex>.<pid>.<seq>.tmp` paths.
pub fn build_cache_paths(
    cache_dir: &[u8],
    key: u64,
    pid: u32,
    seq: u32,
    out_final: &mut [u8],
    out_tmp: &mut [u8],
) -> bool {
    if cache_dir.is_empty() {
        return false;
    }
    let mut hex = [0u8; 17];
    if format_hex_u64(key, &mut hex) != 16 {
        return false;
    }
    let mut d_end = cache_dir.len();
    while d_end > 0 && (cache_dir[d_end - 1] == b'\\' || cache_dir[d_end - 1] == b'/') {
        d_end -= 1;
    }
    if d_end == 0 {
        return false;
    }
    let mut pf = 0usize;
    if !push_bytes(out_final, &mut pf, &cache_dir[..d_end])
        || !push_bytes(out_final, &mut pf, b"\\")
        || !push_bytes(out_final, &mut pf, &hex[..16])
        || !push_bytes(out_final, &mut pf, b".cubin")
    {
        return false;
    }
    out_final[pf] = 0;

    let mut pt = 0usize;
    if !push_bytes(out_tmp, &mut pt, &cache_dir[..d_end])
        || !push_bytes(out_tmp, &mut pt, b"\\")
        || !push_bytes(out_tmp, &mut pt, &hex[..16])
        || !push_bytes(out_tmp, &mut pt, b".")
        || !push_u32_dec(out_tmp, &mut pt, pid)
        || !push_bytes(out_tmp, &mut pt, b".")
        || !push_u32_dec(out_tmp, &mut pt, seq)
        || !push_bytes(out_tmp, &mut pt, b".tmp")
    {
        return false;
    }
    out_tmp[pt] = 0;
    true
}

unsafe fn bounded_cstr(ptr: *const u8, max_len: usize) -> &'static [u8] {
    if ptr.is_null() {
        return &[];
    }
    let mut len = 0usize;
    while len < max_len {
        if unsafe { *ptr.add(len) } == 0 {
            break;
        }
        len += 1;
    }
    unsafe { core::slice::from_raw_parts(ptr, len) }
}

// ===== C ABI FFI Exports (panic-free, null-checked, alignment-checked) =====

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_jit_cache_key(
    ptx: *const u8,
    ptx_len: usize,
    sm_target: u32,
    jit_opt_flags: u32,
    rewrite_mode: u32,
) -> u64 {
    if ptx.is_null() || ptx_len == 0 || ptx_len > isize::MAX as usize {
        return 0;
    }
    let s = unsafe { core::slice::from_raw_parts(ptx, ptx_len) };
    compute_jit_cache_key(s, sm_target, jit_opt_flags, rewrite_mode)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_jit_cache_key_hex(key: u64, out: *mut u8, out_cap: usize) -> usize {
    if out.is_null() || out_cap < 17 {
        return 0;
    }
    let s = unsafe { core::slice::from_raw_parts_mut(out, out_cap) };
    format_hex_u64(key, s)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_jit_cache_filename(key: u64, out: *mut u8, out_cap: usize) -> usize {
    if out.is_null() || out_cap < 23 {
        return 0;
    }
    let s = unsafe { core::slice::from_raw_parts_mut(out, out_cap) };
    format_cache_filename(key, s)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_jit_cache_validate_cubin(cubin: *const u8, cubin_len: usize) -> i32 {
    if cubin.is_null() || cubin_len < 64 || cubin_len > isize::MAX as usize {
        return 0;
    }
    let s = unsafe { core::slice::from_raw_parts(cubin, cubin_len) };
    i32::from(validate_cached_cubin(s))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_jit_build_compile_config(
    num_options: u32,
    options: *const u32,
    option_values: *const u64,
    default_sm: u32,
    out_cfg: *mut GclJitCompileConfig,
) -> i32 {
    if out_cfg.is_null() || !out_cfg.is_aligned() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let n = num_options as usize;
    if n > MAX_JIT_OPTIONS {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let (opts, vals): (&[u32], &[u64]) = if n == 0 {
        (&[], &[])
    } else {
        if options.is_null()
            || !options.is_aligned()
            || option_values.is_null()
            || !option_values.is_aligned()
        {
            return CUDA_ERROR_INVALID_VALUE;
        }
        unsafe {
            (
                core::slice::from_raw_parts(options, n),
                core::slice::from_raw_parts(option_values, n),
            )
        }
    };
    match build_compile_config(opts, vals, default_sm) {
        Ok(cfg) => {
            unsafe { out_cfg.write(cfg) };
            CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_jit_format_ptxas_flags(
    cfg: *const GclJitCompileConfig,
    default_sm: u32,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    if out.is_null() || out_cap == 0 {
        return 0;
    }
    let fallback = GclJitCompileConfig {
        target_sm: default_sm,
        opt_level: 3,
        ..GclJitCompileConfig::default()
    };
    let c = if !cfg.is_null() && cfg.is_aligned() {
        unsafe { &*cfg }
    } else {
        &fallback
    };
    let s = unsafe { core::slice::from_raw_parts_mut(out, out_cap) };
    format_ptxas_flags(c, default_sm, s)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_jit_parse_cutlass_mode(env_val: *const u8) -> i32 {
    let s = unsafe { bounded_cstr(env_val, 32) };
    parse_cutlass_mode_env(s)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_jit_select_disk_cache_dir(
    local_appdata: *const u8,
    temp_dir: *const u8,
    disable_env: *const u8,
    out_dir: *mut u8,
    out_cap: usize,
) -> i32 {
    if out_dir.is_null() || out_cap < 16 {
        return 0;
    }
    let la = unsafe { bounded_cstr(local_appdata, 240) };
    let td = unsafe { bounded_cstr(temp_dir, 240) };
    let dis = unsafe { bounded_cstr(disable_env, 16) };
    let out = unsafe { core::slice::from_raw_parts_mut(out_dir, out_cap) };
    select_disk_cache_dir(la, td, dis, out) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_jit_build_cache_paths(
    cache_dir: *const u8,
    cache_dir_len: usize,
    key: u64,
    pid: u32,
    seq: u32,
    out_final: *mut u8,
    out_final_cap: usize,
    out_tmp: *mut u8,
    out_tmp_cap: usize,
) -> i32 {
    if cache_dir.is_null()
        || cache_dir_len == 0
        || cache_dir_len > 260
        || out_final.is_null()
        || out_tmp.is_null()
        || out_final_cap == 0
        || out_tmp_cap == 0
    {
        return 0;
    }
    let dir_s = unsafe { core::slice::from_raw_parts(cache_dir, cache_dir_len) };
    let fin_s = unsafe { core::slice::from_raw_parts_mut(out_final, out_final_cap) };
    let tmp_s = unsafe { core::slice::from_raw_parts_mut(out_tmp, out_tmp_cap) };
    i32::from(build_cache_paths(dir_s, key, pid, seq, fin_s, tmp_s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctx_stream::{
        CU_JIT_GENERATE_DEBUG_INFO, CU_JIT_GENERATE_LINE_INFO, CU_JIT_MAX_REGISTERS,
        CU_JIT_OPTIMIZATION_LEVEL, CU_JIT_TARGET, CU_JIT_THREADS_PER_BLOCK,
    };

    fn synthetic_cubin_elf64(machine: u16, shnum: u16) -> [u8; 128] {
        let mut b = [0u8; 128];
        b[0..4].copy_from_slice(b"\x7fELF");
        b[4] = 2; // ELFCLASS64
        b[5] = 1; // ELFDATA2LSB
        b[18..20].copy_from_slice(&machine.to_le_bytes());
        b[40..48].copy_from_slice(&64u64.to_le_bytes()); // e_shoff
        b[58..60].copy_from_slice(&64u16.to_le_bytes()); // e_shentsize
        b[60..62].copy_from_slice(&shnum.to_le_bytes()); // e_shnum
        b
    }

    #[test]
    fn cache_key_is_deterministic_and_sensitive_to_all_inputs() {
        let ptx_a = b".version 8.0\n.target sm_86\n.visible .entry k() { ret; }\n";
        let ptx_b = b".version 8.0\n.target sm_86\n.visible .entry k2() { ret; }\n";
        let k0 = compute_jit_cache_key(ptx_a, 86, 3, 0);
        let k0_repeat = compute_jit_cache_key(ptx_a, 86, 3, 0);
        assert_eq!(k0, k0_repeat);
        assert_ne!(k0, 0);
        assert_ne!(k0, compute_jit_cache_key(ptx_b, 86, 3, 0));
        assert_ne!(k0, compute_jit_cache_key(ptx_a, 89, 3, 0));
        assert_ne!(k0, compute_jit_cache_key(ptx_a, 86, 2, 0));
        assert_ne!(k0, compute_jit_cache_key(ptx_a, 86, 3, 2));

        let mut hex = [0u8; 17];
        assert_eq!(format_hex_u64(0x0123_4567_89ab_cdef, &mut hex), 16);
        assert_eq!(&hex[..17], b"0123456789abcdef\0");

        let mut fname = [0u8; 32];
        assert_eq!(format_cache_filename(0x0123_4567_89ab_cdef, &mut fname), 22);
        assert_eq!(&fname[..23], b"0123456789abcdef.cubin\0");
    }

    #[test]
    fn compile_config_and_ptxas_flags_roundtrip() {
        let opts = [
            CU_JIT_OPTIMIZATION_LEVEL,
            CU_JIT_MAX_REGISTERS,
            CU_JIT_TARGET,
            CU_JIT_GENERATE_DEBUG_INFO,
            CU_JIT_GENERATE_LINE_INFO,
            CU_JIT_THREADS_PER_BLOCK,
        ];
        let vals = [2u64, 64, 90, 1, 1, 256];
        let cfg = build_compile_config(&opts, &vals, 86).unwrap();
        assert_eq!(cfg.target_sm, 90);
        assert_eq!(cfg.opt_level, 2);
        assert_eq!(cfg.max_registers, 64);
        assert_eq!(cfg.threads_per_block, 256);
        assert_ne!(cfg.jit_opt_flags & GCL_JIT_FLAG_DEBUG_INFO, 0);
        assert_ne!(cfg.jit_opt_flags & GCL_JIT_FLAG_LINE_INFO, 0);
        assert_ne!(cfg.jit_opt_flags & GCL_JIT_FLAG_HAS_MAX_REGS, 0);

        let mut flags = [0u8; 128];
        let n = format_ptxas_flags(&cfg, 86, &mut flags);
        assert_eq!(&flags[..n], b"-arch=sm_90 -O2 --maxrregcount=64 -g -lineinfo");

        // Default config uses default_sm and -O3
        let def_cfg = build_compile_config(&[], &[], 120).unwrap();
        assert_eq!(def_cfg.target_sm, 120);
        assert_eq!(def_cfg.opt_level, 3);
        let n2 = format_ptxas_flags(&def_cfg, 120, &mut flags);
        assert_eq!(&flags[..n2], b"-arch=sm_120 -O3");
    }

    #[test]
    fn cubin_validation_and_disk_paths() {
        let valid = synthetic_cubin_elf64(190, 1);
        assert!(validate_cached_cubin(&valid));
        assert!(!validate_cached_cubin(&valid[..32])); // truncated
        let bad_machine = synthetic_cubin_elf64(62, 1); // EM_X86_64
        assert!(!validate_cached_cubin(&bad_machine));
        let bad_sh = synthetic_cubin_elf64(190, 5); // extends past EOF
        assert!(!validate_cached_cubin(&bad_sh));

        assert_eq!(parse_cutlass_mode_env(b""), 0);
        assert_eq!(parse_cutlass_mode_env(b"0"), 0);
        assert_eq!(parse_cutlass_mode_env(b"OFF"), 0);
        assert_eq!(parse_cutlass_mode_env(b"1"), 1);
        assert_eq!(parse_cutlass_mode_env(b"guard"), 2);
        assert_eq!(parse_cutlass_mode_env(b"AUTO"), 2);

        let mut dir = [0u8; 256];
        let n = select_disk_cache_dir(b"C:\\Users\\Dev\\AppData\\Local", b"C:\\Temp", b"", &mut dir);
        assert_eq!(&dir[..n], b"C:\\Users\\Dev\\AppData\\Local\\GCL6\\jit_cache");

        let n_fb = select_disk_cache_dir(b"", b"C:\\Temp\\", b"", &mut dir);
        assert_eq!(&dir[..n_fb], b"C:\\Temp\\gcl6_jit_cache");

        assert_eq!(select_disk_cache_dir(b"C:\\Local", b"C:\\Temp", b"1", &mut dir), 0);

        let mut fin = [0u8; 256];
        let mut tmp = [0u8; 256];
        assert!(build_cache_paths(&dir[..n_fb], 0xdead_beef_cafe_babe, 4242, 7, &mut fin, &mut tmp));
        let fin_end = fin.iter().position(|&b| b == 0).unwrap();
        let tmp_end = tmp.iter().position(|&b| b == 0).unwrap();
        assert_eq!(&fin[..fin_end], b"C:\\Temp\\gcl6_jit_cache\\deadbeefcafebabe.cubin");
        assert_eq!(&tmp[..tmp_end], b"C:\\Temp\\gcl6_jit_cache\\deadbeefcafebabe.4242.7.tmp");
    }

    #[test]
    fn ffi_null_safety() {
        assert_eq!(gcl_cuda_rs_jit_cache_key(core::ptr::null(), 16, 86, 3, 0), 0);
        assert_eq!(gcl_cuda_rs_jit_cache_key(b"x".as_ptr(), 0, 86, 3, 0), 0);
        assert_eq!(gcl_cuda_rs_jit_cache_key_hex(1, core::ptr::null_mut(), 32), 0);
        assert_eq!(gcl_cuda_rs_jit_cache_filename(1, core::ptr::null_mut(), 32), 0);
        assert_eq!(gcl_cuda_rs_jit_cache_validate_cubin(core::ptr::null(), 128), 0);
        assert_eq!(
            gcl_cuda_rs_jit_build_compile_config(0, core::ptr::null(), core::ptr::null(), 86, core::ptr::null_mut()),
            CUDA_ERROR_INVALID_VALUE
        );
        let mut cfg = GclJitCompileConfig::default();
        assert_eq!(
            gcl_cuda_rs_jit_build_compile_config(1, core::ptr::null(), core::ptr::null(), 86, &mut cfg),
            CUDA_ERROR_INVALID_VALUE
        );
        assert_eq!(gcl_cuda_rs_jit_format_ptxas_flags(core::ptr::null(), 86, core::ptr::null_mut(), 0), 0);
        assert_eq!(gcl_cuda_rs_jit_parse_cutlass_mode(core::ptr::null()), 0);
        assert_eq!(
            gcl_cuda_rs_jit_select_disk_cache_dir(core::ptr::null(), core::ptr::null(), core::ptr::null(), core::ptr::null_mut(), 0),
            0
        );
        assert_eq!(
            gcl_cuda_rs_jit_build_cache_paths(core::ptr::null(), 0, 1, 1, 1, core::ptr::null_mut(), 0, core::ptr::null_mut(), 0),
            0
        );
    }
}
