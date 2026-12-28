//! Pure `no_std` CUDA kernel launch validation, `extra[]` tag parsing,
//! constant-buffer parameter packing, and global symbol cache / CB3 helpers.

use core::mem::size_of;
use core::slice;

use crate::elf_info::GclKernelParam;
use crate::fatbin::Elf64SymbolInfo;
use crate::module_mgr::fnv1a64_bytes;
use crate::spinlock::SpinLock;

pub const CUDA_SUCCESS: i32 = 0;
pub const CUDA_ERROR_INVALID_VALUE: i32 = 1;
pub const CUDA_ERROR_NOT_FOUND: i32 = 500;

pub const MAX_GRID_DIM_X: u32 = i32::MAX as u32;
pub const MAX_GRID_DIM_Y: u32 = 65_535;
pub const MAX_GRID_DIM_Z: u32 = 65_535;
pub const MAX_BLOCK_DIM_X: u32 = 1024;
pub const MAX_BLOCK_DIM_Y: u32 = 1024;
pub const MAX_BLOCK_DIM_Z: u32 = 64;
pub const MAX_THREADS_PER_BLOCK: u32 = 1024;
pub const MAX_CLUSTER_DIM_PORTABLE: u32 = 8;
pub const MAX_CLUSTER_DIM_NONPORTABLE: u32 = 16;

pub const CU_LAUNCH_PARAM_END: usize = 0;
pub const CU_LAUNCH_PARAM_BUFFER_POINTER: usize = 1;
pub const CU_LAUNCH_PARAM_BUFFER_SIZE: usize = 2;
pub const MAX_EXTRA_TAGS: usize = 64;

pub const CU_LAUNCH_ATTRIBUTE_CLUSTER_DIMENSION: u32 = 4;
pub const CU_LAUNCH_ATTRIBUTE_NON_PORTABLE_CLUSTER_SIZE_ALLOWED: u32 = 6;
pub const MAX_LAUNCH_ATTRS: usize = 64;

pub const MAX_GLOB_CACHE: usize = 4096;
pub const MAX_GLOB_NAME: usize = 256;
const SHT_NOBITS: u32 = 8;
const STT_OBJECT: u8 = 1;

/// Launch dimensions, shared memory, cluster dims, and target architecture.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclLaunchDims {
    pub gx: u32,
    pub gy: u32,
    pub gz: u32,
    pub bx: u32,
    pub by: u32,
    pub bz: u32,
    pub dyn_smem: u32,
    pub static_smem: u32,
    pub cluster_x: u32,
    pub cluster_y: u32,
    pub cluster_z: u32,
    pub cc_major: i32,
    pub cc_minor: i32,
    pub max_smem_override: u32,
    pub non_portable_cluster: u32,
    pub pad: u32,
}

/// Raw CUDA `CUlaunchAttribute` layout (id: u32, pad: u32, value: [u8; 64] = 72 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct GclLaunchAttrRaw {
    pub id: u32,
    pub pad: u32,
    pub value: [u8; 64],
}

impl Default for GclLaunchAttrRaw {
    fn default() -> Self {
        Self {
            id: 0,
            pad: 0,
            value: [0u8; 64],
        }
    }
}

/// Parsed `extra[]` parameter buffer descriptor.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclExtraParamBuf {
    pub buf_ptr: usize,
    pub buf_size: usize,
    pub valid: u32,
    pub pad: u32,
}

/// Computed extended CB0 layout for kernels with `cboff != 0x160` or `param_bytes > 4096`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclExtCb0Layout {
    pub cboff: u32,
    pub param_bytes: u32,
    pub total_cb0: u32,
}

/// Global symbol cache eviction record returned to C so `cuMemFree_v2` runs outside locks.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclGlobEvict {
    pub va: u64,
    pub dev: i32,
    pub pad: i32,
}

const _: () = {
    assert!(size_of::<GclLaunchDims>() == 64);
    assert!(size_of::<GclLaunchAttrRaw>() == 72);
    assert!(size_of::<GclExtraParamBuf>() == 24);
    assert!(size_of::<GclExtCb0Layout>() == 12);
    assert!(size_of::<GclGlobEvict>() == 16);
};

/// Maximum opt-in dynamic shared memory per block across Turing..Blackwell.
pub const fn max_smem_optin_for_cc(cc_major: i32, cc_minor: i32) -> u32 {
    match (cc_major, cc_minor) {
        (7, 5) => 65_536,           // Turing
        (8, 0) => 166_912,          // Ampere GA100
        (8, 6) | (8, 7) => 101_376, // Ampere GA10x
        (8, 9) => 101_376,          // Ada Lovelace
        (9, 0) => 232_448,          // Hopper
        (10, _) => 232_448,         // Blackwell DC (sm_100+)
        (12, _) => 101_376,         // Blackwell consumer (sm_120+)
        (m, _) if m >= 9 => 232_448,
        (8, _) => 101_376,
        _ => 65_536,
    }
}

/// Maximum total shared memory per SM across Turing..Blackwell (mirrors `dev_arch.rs`).
pub const fn max_smem_per_sm_for_cc(cc_major: i32, cc_minor: i32) -> u32 {
    match (cc_major, cc_minor) {
        (7, 5) => 65_536,           // Turing
        (8, 0) => 167_936,          // Ampere GA100
        (8, 6) | (8, 7) => 102_400, // Ampere GA10x
        (8, 9) => 102_400,          // Ada Lovelace
        (9, 0) => 233_472,          // Hopper
        (10, _) => 233_472,         // Blackwell DC
        (12, _) => 102_400,         // Blackwell consumer
        (m, _) if m >= 9 => 233_472,
        (8, _) => 102_400,
        _ => 65_536,
    }
}

/// Validates `cuLaunchKernel` / `cuLaunchKernelEx` grid, block, shared memory,
/// and cluster dimensions against Turing..Blackwell hardware limits.
pub const fn validate_launch_dims(d: &GclLaunchDims) -> i32 {
    if d.gx == 0 || d.gy == 0 || d.gz == 0 {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if d.gx > MAX_GRID_DIM_X || d.gy > MAX_GRID_DIM_Y || d.gz > MAX_GRID_DIM_Z {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if d.bx == 0 || d.by == 0 || d.bz == 0 {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if d.bx > MAX_BLOCK_DIM_X || d.by > MAX_BLOCK_DIM_Y || d.bz > MAX_BLOCK_DIM_Z {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let threads = (d.bx as u64)
        .saturating_mul(d.by as u64)
        .saturating_mul(d.bz as u64);
    if threads == 0 || threads > MAX_THREADS_PER_BLOCK as u64 {
        return CUDA_ERROR_INVALID_VALUE;
    }

    let max_smem = if d.max_smem_override > 0 {
        d.max_smem_override as u64
    } else {
        max_smem_per_sm_for_cc(d.cc_major, d.cc_minor) as u64
    };
    let total_smem = (d.static_smem as u64).saturating_add(d.dyn_smem as u64);
    if total_smem > max_smem {
        return CUDA_ERROR_INVALID_VALUE;
    }

    let has_cluster = d.cluster_x != 0 || d.cluster_y != 0 || d.cluster_z != 0;
    if has_cluster {
        if d.cluster_x == 0 || d.cluster_y == 0 || d.cluster_z == 0 {
            return CUDA_ERROR_INVALID_VALUE;
        }
        if d.cluster_x > 1 || d.cluster_y > 1 || d.cluster_z > 1 {
            if d.cc_major < 9 {
                return CUDA_ERROR_INVALID_VALUE;
            }
            let max_cluster = if d.non_portable_cluster != 0 {
                MAX_CLUSTER_DIM_NONPORTABLE as u64
            } else {
                MAX_CLUSTER_DIM_PORTABLE as u64
            };
            let cprod = (d.cluster_x as u64)
                .saturating_mul(d.cluster_y as u64)
                .saturating_mul(d.cluster_z as u64);
            if cprod == 0 || cprod > max_cluster {
                return CUDA_ERROR_INVALID_VALUE;
            }
            if (d.gx % d.cluster_x) != 0 || (d.gy % d.cluster_y) != 0 || (d.gz % d.cluster_z) != 0 {
                return CUDA_ERROR_INVALID_VALUE;
            }
        }
    }

    CUDA_SUCCESS
}

/// Extracts `(cluster_x, cluster_y, cluster_z, non_portable_cluster)` from a
/// bounded slice of `CUlaunchAttribute` descriptors.
pub fn parse_launch_attrs(attrs: &[GclLaunchAttrRaw]) -> (u32, u32, u32, u32) {
    let mut cx = 0u32;
    let mut cy = 0u32;
    let mut cz = 0u32;
    let mut non_portable = 0u32;
    let limit = attrs.len().min(MAX_LAUNCH_ATTRS);
    for attr in &attrs[..limit] {
        match attr.id {
            CU_LAUNCH_ATTRIBUTE_CLUSTER_DIMENSION => {
                cx = u32::from_le_bytes([
                    attr.value[0],
                    attr.value[1],
                    attr.value[2],
                    attr.value[3],
                ]);
                cy = u32::from_le_bytes([
                    attr.value[4],
                    attr.value[5],
                    attr.value[6],
                    attr.value[7],
                ]);
                cz = u32::from_le_bytes([
                    attr.value[8],
                    attr.value[9],
                    attr.value[10],
                    attr.value[11],
                ]);
            }
            CU_LAUNCH_ATTRIBUTE_NON_PORTABLE_CLUSTER_SIZE_ALLOWED => {
                let v = i32::from_le_bytes([
                    attr.value[0],
                    attr.value[1],
                    attr.value[2],
                    attr.value[3],
                ]);
                non_portable = u32::from(v != 0);
            }
            _ => {}
        }
    }
    (cx, cy, cz, non_portable)
}

/// Pure, safe parser for CUDA `extra[]` launch parameter tag lists.
///
/// Walks at most `MAX_EXTRA_TAGS` entries, stopping at `CU_LAUNCH_PARAM_END` (0)
/// or any malformed NULL value pointer. `read_size` dereferences the `usize*`
/// payload for `CU_LAUNCH_PARAM_BUFFER_SIZE`.
pub fn parse_extra_entries(
    entries: &[usize],
    mut read_size: impl FnMut(usize) -> Option<usize>,
) -> Option<(usize, usize)> {
    let limit = entries.len().min(MAX_EXTRA_TAGS);
    let mut buf_ptr: usize = 0;
    let mut buf_sz: usize = 0;
    let mut i = 0usize;
    while i < limit {
        let tag = entries[i];
        if tag == CU_LAUNCH_PARAM_END {
            break;
        }
        if tag == CU_LAUNCH_PARAM_BUFFER_POINTER {
            if i + 1 >= limit {
                return None;
            }
            let val = entries[i + 1];
            if val == 0 {
                return None;
            }
            buf_ptr = val;
            i += 2;
        } else if tag == CU_LAUNCH_PARAM_BUFFER_SIZE {
            if i + 1 >= limit {
                return None;
            }
            let val = entries[i + 1];
            if val == 0 {
                return None;
            }
            buf_sz = read_size(val)?;
            i += 2;
        } else {
            i += 1;
        }
    }
    if buf_ptr != 0 && buf_sz > 0 {
        Some((buf_ptr, buf_sz))
    } else {
        None
    }
}

/// Parses a raw C `void **extra` tag list without reading past `MAX_EXTRA_TAGS`
/// or dereferencing NULL pointers.
///
/// # Safety
/// If non-null and aligned, `extra` must point to a valid `CU_LAUNCH_PARAM_END`-terminated
/// array (or at least up to the first terminator / malformed NULL entry within `MAX_EXTRA_TAGS`),
/// and any `CU_LAUNCH_PARAM_BUFFER_SIZE` value pointer must be readable as a `usize`.
pub unsafe fn parse_extra_raw(extra: *const *const u8) -> Option<(*const u8, usize)> {
    if extra.is_null() || !extra.is_aligned() {
        return None;
    }
    let mut buf_ptr: *const u8 = core::ptr::null();
    let mut buf_sz: usize = 0;
    let mut i = 0usize;
    while i < MAX_EXTRA_TAGS {
        let tag_ptr = unsafe { *extra.add(i) };
        if tag_ptr.is_null() {
            break; // CU_LAUNCH_PARAM_END
        }
        let tag = tag_ptr as usize;
        if tag == CU_LAUNCH_PARAM_BUFFER_POINTER {
            if i + 1 >= MAX_EXTRA_TAGS {
                return None;
            }
            let val_ptr = unsafe { *extra.add(i + 1) };
            if val_ptr.is_null() {
                return None;
            }
            buf_ptr = val_ptr;
            i += 2;
        } else if tag == CU_LAUNCH_PARAM_BUFFER_SIZE {
            if i + 1 >= MAX_EXTRA_TAGS {
                return None;
            }
            let val_ptr = unsafe { *extra.add(i + 1) };
            if val_ptr.is_null() {
                return None;
            }
            buf_sz = unsafe { (val_ptr as *const usize).read_unaligned() };
            i += 2;
        } else {
            i += 1;
        }
    }
    if !buf_ptr.is_null() && buf_sz > 0 {
        Some((buf_ptr, buf_sz))
    } else {
        None
    }
}

/// Bounds-checked pure kernel parameter packer from argument byte slices into a
/// constant-buffer slice `dst`. Returns the highest written byte offset.
pub fn pack_kernel_params_slices(
    dst: &mut [u8],
    kparams: &[GclKernelParam],
    args: &[Option<&[u8]>],
) -> usize {
    let mut max_end = 0usize;
    for kp in kparams {
        let off = kp.off as usize;
        let sz = kp.sz as usize;
        let Some(end) = off.checked_add(sz) else {
            continue;
        };
        if sz == 0 || end > dst.len() {
            continue;
        }
        let Some(Some(src)) = args.get(kp.ord as usize) else {
            continue;
        };
        if src.len() < sz {
            continue;
        }
        dst[off..end].copy_from_slice(&src[..sz]);
        if end > max_end {
            max_end = end;
        }
    }
    max_end
}

/// Packs CUDA `kernelParams` or `extra` (`CU_LAUNCH_PARAM_BUFFER_POINTER`/`SIZE`/`END`)
/// into `dst`, preventing OOB tag walks or NULL size dereferences.
///
/// # Safety
/// Pointer arguments follow the CUDA `cuLaunchKernel` contract when non-null.
pub unsafe fn pack_launch_params_raw(
    dst: &mut [u8],
    kparams: *const GclKernelParam,
    nparams: u32,
    kernel_params: *const *const u8,
    extra: *const *const u8,
    io_param_bytes: *mut u32,
) {
    if !kernel_params.is_null() {
        if !kernel_params.is_aligned() || nparams == 0 || kparams.is_null() || !kparams.is_aligned()
        {
            return;
        }
        let kps = unsafe { slice::from_raw_parts(kparams, nparams as usize) };
        for kp in kps {
            let off = kp.off as usize;
            let sz = kp.sz as usize;
            let Some(end) = off.checked_add(sz) else {
                continue;
            };
            if sz == 0 || end > dst.len() {
                continue;
            }
            let arg_ptr = unsafe { *kernel_params.add(kp.ord as usize) };
            if !arg_ptr.is_null() {
                let src = unsafe { slice::from_raw_parts(arg_ptr, sz) };
                dst[off..end].copy_from_slice(src);
            }
        }
    } else if let Some((buf_ptr, buf_sz)) = unsafe { parse_extra_raw(extra) } {
        let copy_len = buf_sz.min(dst.len());
        let src = unsafe { slice::from_raw_parts(buf_ptr, copy_len) };
        dst[..copy_len].copy_from_slice(src);
        if !io_param_bytes.is_null() && io_param_bytes.is_aligned() {
            unsafe {
                io_param_bytes.write(copy_len as u32);
            }
        }
    }
}

/// Computes extended CB0 layout `(cboff, clamped_param_bytes, total_cb0)` for
/// kernels whose parameter bank offset differs from `0x160` or exceeds 4 KiB.
pub const fn ext_cb0_layout(param_cbank_off: u32, param_bytes: u32) -> GclExtCb0Layout {
    let cboff = if param_cbank_off != 0 {
        param_cbank_off
    } else {
        0x160
    };
    let pb = if cboff >= 65_536 {
        0
    } else {
        let avail = 65_536 - cboff;
        if param_bytes > avail {
            avail
        } else {
            param_bytes
        }
    };
    let raw_total = cboff.saturating_add(pb).saturating_add(255) & !255;
    let total_cb0 = if raw_total > 65_536 { 65_536 } else { raw_total };
    GclExtCb0Layout {
        cboff,
        param_bytes: pb,
        total_cb0,
    }
}

/// Classifies and validates an ELF64 symbol for `cuModuleGetGlobal_v2` CB3 aliasing.
///
/// Returns:
/// - `1` if the symbol is a valid constant-bank-3 (`__constant__`) symbol
/// - `-1` if it is a malformed/OOB CB3 symbol (caller should return `CUDA_ERROR_INVALID_VALUE`)
/// - `0` if it is a regular device global symbol
pub const fn validate_const3_sym(sym: &Elf64SymbolInfo, cubin_len: usize) -> i32 {
    if sym.is_constant3 == 0 || sym.st_size == 0 || (sym.st_info & 15) != STT_OBJECT {
        return 0;
    }
    let len = sym.sec_size;
    let cubin = cubin_len as u64;
    if sym.st_value > len
        || sym.st_size > len - sym.st_value
        || len > 65_536
        || len > cubin
        || sym.sec_offset > cubin - len
    {
        return -1;
    }
    1
}

/// Validates and returns `(cubin_offset, copy_len)` for initializing a non-NOBITS
/// device global from the module's cubin image.
pub const fn global_init_copy_range(sym: &Elf64SymbolInfo, cubin_len: usize) -> Option<(usize, usize)> {
    if sym.sec_size == 0 || sym.sec_type == SHT_NOBITS || sym.st_size == 0 {
        return None;
    }
    if sym.st_value > sym.sec_size || sym.st_size > sym.sec_size - sym.st_value {
        return None;
    }
    let cubin = cubin_len as u64;
    let Some(off) = sym.sec_offset.checked_add(sym.st_value) else {
        return None;
    };
    let Some(end) = off.checked_add(sym.st_size) else {
        return None;
    };
    if end > cubin {
        return None;
    }
    Some((off as usize, sym.st_size as usize))
}

#[derive(Copy, Clone)]
struct GlobCacheEntry {
    mod_handle: u64,
    dev: i32,
    name_len: u16,
    name_hash: u64,
    va: u64,
    sz: usize,
    name: [u8; MAX_GLOB_NAME],
}

impl GlobCacheEntry {
    const fn empty() -> Self {
        Self {
            mod_handle: 0,
            dev: 0,
            name_len: 0,
            name_hash: 0,
            va: 0,
            sz: 0,
            name: [0u8; MAX_GLOB_NAME],
        }
    }
}

/// Fixed-capacity `no_std` global symbol cache (`MAX_GLOB_CACHE = 4096`)
/// replacing `g_glob_cache` in `gcl_nvcuda.c`.
pub struct GlobalSymCache<const N: usize = MAX_GLOB_CACHE> {
    entries: [GlobCacheEntry; N],
    count: usize,
}

impl<const N: usize> GlobalSymCache<N> {
    pub const fn new() -> Self {
        Self {
            entries: [GlobCacheEntry::empty(); N],
            count: 0,
        }
    }

    pub const fn len(&self) -> usize {
        self.count
    }

    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn clear(&mut self) {
        self.count = 0;
    }

    /// Bounds-checked lookup by `(mod_handle, dev, name)`.
    pub fn lookup(&self, mod_handle: u64, dev: i32, name: &[u8]) -> Option<(u64, usize)> {
        if mod_handle == 0 || name.is_empty() {
            return None;
        }
        let cmp_len = name.len().min(MAX_GLOB_NAME - 1);
        let key = &name[..cmp_len];
        let hash = fnv1a64_bytes(key);
        for i in 0..self.count {
            let e = &self.entries[i];
            if e.mod_handle == mod_handle
                && e.dev == dev
                && e.name_hash == hash
                && (e.name_len as usize) == cmp_len
                && &e.name[..cmp_len] == key
            {
                return Some((e.va, e.sz));
            }
        }
        None
    }

    /// Inserts or updates a cached global symbol entry. Returns `true` if stored.
    pub fn insert(
        &mut self,
        mod_handle: u64,
        dev: i32,
        name: &[u8],
        va: u64,
        sz: usize,
    ) -> bool {
        if mod_handle == 0 || name.is_empty() {
            return false;
        }
        let cmp_len = name.len().min(MAX_GLOB_NAME - 1);
        let key = &name[..cmp_len];
        let hash = fnv1a64_bytes(key);
        for i in 0..self.count {
            let e = &mut self.entries[i];
            if e.mod_handle == mod_handle
                && e.dev == dev
                && e.name_hash == hash
                && (e.name_len as usize) == cmp_len
                && &e.name[..cmp_len] == key
            {
                e.va = va;
                e.sz = sz;
                return true;
            }
        }
        if self.count >= N {
            return false;
        }
        let e = &mut self.entries[self.count];
        e.mod_handle = mod_handle;
        e.dev = dev;
        e.name_len = cmp_len as u16;
        e.name_hash = hash;
        e.va = va;
        e.sz = sz;
        e.name[..cmp_len].copy_from_slice(key);
        e.name[cmp_len] = 0;
        self.count += 1;
        true
    }

    /// Evicts up to `out.len()` cached globals belonging to `mod_handle`,
    /// writing `(va, dev)` records into `out` and returning the count evicted.
    pub fn drain_module(&mut self, mod_handle: u64, out: &mut [GclGlobEvict]) -> usize {
        if mod_handle == 0 || out.is_empty() {
            return 0;
        }
        let mut evicted = 0usize;
        let mut i = 0usize;
        while i < self.count && evicted < out.len() {
            if self.entries[i].mod_handle == mod_handle {
                out[evicted] = GclGlobEvict {
                    va: self.entries[i].va,
                    dev: self.entries[i].dev,
                    pad: 0,
                };
                evicted += 1;
                self.count -= 1;
                if i < self.count {
                    self.entries[i] = self.entries[self.count];
                }
            } else {
                i += 1;
            }
        }
        evicted
    }
}

static G_GLOB_SYM_CACHE: SpinLock<GlobalSymCache> = SpinLock::new(GlobalSymCache::new());

pub fn global_sym_cache_lookup(mod_handle: u64, dev: i32, name: &[u8]) -> Option<(u64, usize)> {
    G_GLOB_SYM_CACHE.lock().lookup(mod_handle, dev, name)
}

pub fn global_sym_cache_insert(
    mod_handle: u64,
    dev: i32,
    name: &[u8],
    va: u64,
    sz: usize,
) -> bool {
    G_GLOB_SYM_CACHE
        .lock()
        .insert(mod_handle, dev, name, va, sz)
}

pub fn global_sym_cache_drain_module(mod_handle: u64, out: &mut [GclGlobEvict]) -> usize {
    G_GLOB_SYM_CACHE.lock().drain_module(mod_handle, out)
}

pub fn global_sym_cache_clear() {
    G_GLOB_SYM_CACHE.lock().clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_dims(cc_major: i32, cc_minor: i32) -> GclLaunchDims {
        GclLaunchDims {
            gx: 16,
            gy: 4,
            gz: 2,
            bx: 128,
            by: 2,
            bz: 1,
            dyn_smem: 4096,
            static_smem: 1024,
            cluster_x: 0,
            cluster_y: 0,
            cluster_z: 0,
            cc_major,
            cc_minor,
            max_smem_override: 0,
            non_portable_cluster: 0,
            pad: 0,
        }
    }

    #[test]
    fn validate_grid_and_block_limits() {
        let base = valid_dims(8, 6);
        assert_eq!(validate_launch_dims(&base), CUDA_SUCCESS);

        // Zero grid/block dimensions rejected
        for mut d in [base, base, base, base, base, base] {
            d.gx = 0;
            assert_eq!(validate_launch_dims(&d), CUDA_ERROR_INVALID_VALUE);
        }
        let mut d = base;
        d.gy = 0;
        assert_eq!(validate_launch_dims(&d), CUDA_ERROR_INVALID_VALUE);
        d = base;
        d.gz = 0;
        assert_eq!(validate_launch_dims(&d), CUDA_ERROR_INVALID_VALUE);
        d = base;
        d.bx = 0;
        assert_eq!(validate_launch_dims(&d), CUDA_ERROR_INVALID_VALUE);
        d = base;
        d.by = 0;
        assert_eq!(validate_launch_dims(&d), CUDA_ERROR_INVALID_VALUE);
        d = base;
        d.bz = 0;
        assert_eq!(validate_launch_dims(&d), CUDA_ERROR_INVALID_VALUE);

        // Max grid bounds
        d = base;
        d.gx = MAX_GRID_DIM_X;
        d.gy = MAX_GRID_DIM_Y;
        d.gz = MAX_GRID_DIM_Z;
        assert_eq!(validate_launch_dims(&d), CUDA_SUCCESS);

        d = base;
        d.gx = MAX_GRID_DIM_X + 1;
        assert_eq!(validate_launch_dims(&d), CUDA_ERROR_INVALID_VALUE);
        d = base;
        d.gy = MAX_GRID_DIM_Y + 1;
        assert_eq!(validate_launch_dims(&d), CUDA_ERROR_INVALID_VALUE);
        d = base;
        d.gz = MAX_GRID_DIM_Z + 1;
        assert_eq!(validate_launch_dims(&d), CUDA_ERROR_INVALID_VALUE);

        // Max block bounds & threads/block = 1024
        d = base;
        d.bx = 16;
        d.by = 1;
        d.bz = 64;
        assert_eq!(validate_launch_dims(&d), CUDA_SUCCESS);

        d = base;
        d.bx = 1;
        d.by = 1;
        d.bz = 65;
        assert_eq!(validate_launch_dims(&d), CUDA_ERROR_INVALID_VALUE);

        d = base;
        d.bx = 1025;
        d.by = 1;
        d.bz = 1;
        assert_eq!(validate_launch_dims(&d), CUDA_ERROR_INVALID_VALUE);

        d = base;
        d.bx = 64;
        d.by = 16;
        d.bz = 2; // 2048 > 1024
        assert_eq!(validate_launch_dims(&d), CUDA_ERROR_INVALID_VALUE);
    }

    #[test]
    fn validate_smem_turing_through_blackwell() {
        let arches = [
            (7, 5, 65_536u32),
            (8, 0, 167_936),
            (8, 6, 102_400),
            (8, 9, 102_400),
            (9, 0, 233_472),
            (10, 0, 233_472),
            (12, 0, 102_400),
        ];
        for (maj, min, lim) in arches {
            let mut d = valid_dims(maj, min);
            d.static_smem = 1024;
            d.dyn_smem = lim - 1024;
            assert_eq!(validate_launch_dims(&d), CUDA_SUCCESS);
            d.dyn_smem = lim - 1023;
            assert_eq!(validate_launch_dims(&d), CUDA_ERROR_INVALID_VALUE);
        }
        // Static + dynamic u32 overflow must be rejected
        let mut d = valid_dims(9, 0);
        d.static_smem = u32::MAX;
        d.dyn_smem = 16;
        assert_eq!(validate_launch_dims(&d), CUDA_ERROR_INVALID_VALUE);
    }

    #[test]
    fn validate_cluster_dims_and_attr_parsing() {
        // Pre-Hopper rejects cluster > 1, allows (1,1,1)
        let mut d = valid_dims(8, 9);
        d.cluster_x = 1;
        d.cluster_y = 1;
        d.cluster_z = 1;
        assert_eq!(validate_launch_dims(&d), CUDA_SUCCESS);
        d.cluster_x = 2;
        assert_eq!(validate_launch_dims(&d), CUDA_ERROR_INVALID_VALUE);

        // Hopper/Blackwell supports portable <= 8 and non-portable <= 16 when grid is divisible
        let mut h = valid_dims(9, 0);
        h.gx = 16;
        h.gy = 4;
        h.gz = 2;
        h.cluster_x = 4;
        h.cluster_y = 2;
        h.cluster_z = 1;
        assert_eq!(validate_launch_dims(&h), CUDA_SUCCESS);

        // Non-divisible grid rejected
        h.gx = 15;
        assert_eq!(validate_launch_dims(&h), CUDA_ERROR_INVALID_VALUE);

        // > 8 requires non_portable_cluster != 0
        h.gx = 16;
        h.cluster_x = 8;
        h.cluster_y = 2;
        h.cluster_z = 1; // 16
        assert_eq!(validate_launch_dims(&h), CUDA_ERROR_INVALID_VALUE);
        h.non_portable_cluster = 1;
        assert_eq!(validate_launch_dims(&h), CUDA_SUCCESS);

        // > 16 always rejected
        h.cluster_z = 2; // 32
        assert_eq!(validate_launch_dims(&h), CUDA_ERROR_INVALID_VALUE);

        // Partial zero cluster dim rejected
        let mut bad = valid_dims(10, 0);
        bad.cluster_x = 2;
        bad.cluster_y = 0;
        bad.cluster_z = 1;
        assert_eq!(validate_launch_dims(&bad), CUDA_ERROR_INVALID_VALUE);

        // Attribute parser
        let mut a_cluster = GclLaunchAttrRaw::default();
        a_cluster.id = CU_LAUNCH_ATTRIBUTE_CLUSTER_DIMENSION;
        a_cluster.value[0..4].copy_from_slice(&4u32.to_le_bytes());
        a_cluster.value[4..8].copy_from_slice(&2u32.to_le_bytes());
        a_cluster.value[8..12].copy_from_slice(&1u32.to_le_bytes());
        let mut a_np = GclLaunchAttrRaw::default();
        a_np.id = CU_LAUNCH_ATTRIBUTE_NON_PORTABLE_CLUSTER_SIZE_ALLOWED;
        a_np.value[0..4].copy_from_slice(&1i32.to_le_bytes());
        assert_eq!(parse_launch_attrs(&[a_cluster, a_np]), (4, 2, 1, 1));
    }

    #[test]
    fn parse_extra_entries_valid_and_malformed() {
        let entries = [
            CU_LAUNCH_PARAM_BUFFER_SIZE,
            0x1000,
            CU_LAUNCH_PARAM_BUFFER_POINTER,
            0x2000,
            CU_LAUNCH_PARAM_END,
        ];
        assert_eq!(
            parse_extra_entries(&entries, |p| (p == 0x1000).then_some(48)),
            Some((0x2000, 48))
        );

        // Unknown tag skipped before valid tags
        let with_unknown = [
            99,
            CU_LAUNCH_PARAM_BUFFER_POINTER,
            0x3000,
            CU_LAUNCH_PARAM_BUFFER_SIZE,
            0x4000,
            CU_LAUNCH_PARAM_END,
        ];
        assert_eq!(
            parse_extra_entries(&with_unknown, |_| Some(16)),
            Some((0x3000, 16))
        );

        // Truncated tag at end of slice (no OOB)
        let truncated = [CU_LAUNCH_PARAM_BUFFER_POINTER];
        assert_eq!(parse_extra_entries(&truncated, |_| Some(16)), None);

        // NULL value pointer stops safely
        let null_ptr = [CU_LAUNCH_PARAM_BUFFER_POINTER, 0, 0xDEAD];
        assert_eq!(parse_extra_entries(&null_ptr, |_| Some(16)), None);

        // Zero size rejected
        let zero_sz = [
            CU_LAUNCH_PARAM_BUFFER_POINTER,
            0x2000,
            CU_LAUNCH_PARAM_BUFFER_SIZE,
            0x1000,
            CU_LAUNCH_PARAM_END,
        ];
        assert_eq!(parse_extra_entries(&zero_sz, |_| Some(0)), None);
    }

    #[test]
    fn pack_kernel_params_slices_bounds_and_ordering() {
        let kps = [
            GclKernelParam {
                ord: 1,
                off: 8,
                sz: 4,
            },
            GclKernelParam {
                ord: 0,
                off: 0,
                sz: 8,
            },
            GclKernelParam {
                ord: 2,
                off: 28,
                sz: 8, // OOB for 32-byte dst -> skipped
            },
            GclKernelParam {
                ord: 3,
                off: 12,
                sz: 0, // zero size -> skipped
            },
        ];
        let a0 = 0x0102_0304_0506_0708u64.to_le_bytes();
        let a1 = 0xDEAD_BEEFu32.to_le_bytes();
        let a2 = 0x1111_2222_3333_4444u64.to_le_bytes();
        let args: [Option<&[u8]>; 4] = [Some(&a0), Some(&a1), Some(&a2), None];
        let mut dst = [0u8; 32];
        let written = pack_kernel_params_slices(&mut dst, &kps, &args);
        assert_eq!(written, 12);
        assert_eq!(&dst[0..8], &a0);
        assert_eq!(&dst[8..12], &a1);
        assert_eq!(&dst[12..32], &[0u8; 20]);
    }

    #[test]
    fn ext_cb0_layout_alignment_and_clamping() {
        assert_eq!(
            ext_cb0_layout(0, 512),
            GclExtCb0Layout {
                cboff: 0x160,
                param_bytes: 512,
                total_cb0: 0x400,
            }
        );
        assert_eq!(
            ext_cb0_layout(0x200, 70_000),
            GclExtCb0Layout {
                cboff: 0x200,
                param_bytes: 65_536 - 0x200,
                total_cb0: 65_536,
            }
        );
    }

    #[test]
    fn const3_and_global_init_validation() {
        let mut sym = Elf64SymbolInfo {
            st_value: 16,
            st_size: 32,
            sec_offset: 128,
            sec_size: 256,
            sec_type: 1, // SHT_PROGBITS
            st_shndx: 3,
            st_info: STT_OBJECT,
            is_constant3: 1,
        };
        assert_eq!(validate_const3_sym(&sym, 1024), 1);
        assert_eq!(validate_const3_sym(&sym, 200), -1); // sec_offset + sec_size > cubin_len

        sym.is_constant3 = 0;
        assert_eq!(validate_const3_sym(&sym, 1024), 0);
        assert_eq!(global_init_copy_range(&sym, 1024), Some((144, 32)));
        assert_eq!(global_init_copy_range(&sym, 150), None); // OOB in cubin

        sym.sec_type = SHT_NOBITS;
        assert_eq!(global_init_copy_range(&sym, 1024), None);
    }

    #[test]
    fn global_sym_cache_crud_and_drain() {
        let mut cache = GlobalSymCache::<8>::new();
        assert!(cache.is_empty());
        assert!(cache.insert(0x100, 0, b"g_const_a", 0xAA00, 64));
        assert!(cache.insert(0x100, 1, b"g_const_a", 0xBB00, 64));
        assert!(cache.insert(0x200, 0, b"g_other", 0xCC00, 128));
        assert_eq!(cache.len(), 3);

        assert_eq!(cache.lookup(0x100, 0, b"g_const_a"), Some((0xAA00, 64)));
        assert_eq!(cache.lookup(0x100, 1, b"g_const_a"), Some((0xBB00, 64)));
        assert_eq!(cache.lookup(0x100, 2, b"g_const_a"), None);
        assert_eq!(cache.lookup(0x200, 0, b"g_other"), Some((0xCC00, 128)));

        // Update existing entry in-place
        assert!(cache.insert(0x100, 0, b"g_const_a", 0xAA80, 96));
        assert_eq!(cache.len(), 3);
        assert_eq!(cache.lookup(0x100, 0, b"g_const_a"), Some((0xAA80, 96)));

        // Drain module 0x100 leaves module 0x200 intact
        let mut ev = [GclGlobEvict::default(); 8];
        let n = cache.drain_module(0x100, &mut ev);
        assert_eq!(n, 2);
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.lookup(0x100, 0, b"g_const_a"), None);
        assert_eq!(cache.lookup(0x200, 0, b"g_other"), Some((0xCC00, 128)));

        // Capacity limit enforcement
        let mut small = GlobalSymCache::<2>::new();
        assert!(small.insert(1, 0, b"a", 0x10, 4));
        assert!(small.insert(1, 0, b"b", 0x20, 4));
        assert!(!small.insert(1, 0, b"c", 0x30, 4));
        assert_eq!(small.len(), 2);
    }
}
