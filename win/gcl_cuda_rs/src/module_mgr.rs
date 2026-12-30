//! Pure `no_std` CUDA Module & Function Manager (`MAX_MODULES = 256`, `MAX_FUNCS = 4096`, `MAX_DEVS = 64`).
//!
//! Manages module/function handles, lazy cubin metadata, Bloom filters, per-device `cb3`/`cb4`
//! constant metadata, kernel attributes, parameter layouts, and `GclModFreePlan` teardown
//! so C frees OS/heap buffers safely outside the Rust spinlock.

use core::mem::{align_of, size_of};

use crate::elf_info::GclKernelParam;

pub const CUDA_SUCCESS: i32 = 0;
pub const CUDA_ERROR_INVALID_VALUE: i32 = 1;
pub const CUDA_ERROR_OUT_OF_MEMORY: i32 = 2;
pub const CUDA_ERROR_INVALID_HANDLE: i32 = 400;
pub const CUDA_ERROR_NOT_FOUND: i32 = 500;

pub const CU_MODULE_LAZY_LOADING: i32 = 2;

pub const MAX_MODULES: usize = 256;
pub const MAX_FUNCS: usize = 4096;
pub const MAX_DEVS: usize = 64;
pub const MAX_FUNC_NAME: usize = 1024;
pub const MAX_FUNC_PARAMS: usize = 256;

const MOD_HANDLE_TAG: u64 = 0x4D4F_0000_0000_0000;
const FUNC_HANDLE_TAG: u64 = 0x464E_0000_0000_0000;
const SLOT_BIAS: u64 = 0x1000;
const SLOT_MASK: u64 = 0xFFFF;
const GEN_SHIFT: u32 = 20;

#[inline]
const fn encode_handle(tag: u64, slot: usize, gen_id: u32) -> u64 {
    tag | (((gen_id as u64) & 0x0FFF_FFFF) << GEN_SHIFT) | (((slot as u64) + SLOT_BIAS) << 4)
}

#[inline]
const fn decode_handle(tag: u64, max_slots: usize, h: u64) -> Option<(usize, u32)> {
    if h <= 4096 || (h & 0xF) != 0 || (h & 0xFFFF_0000_0000_0000) != tag {
        return None;
    }
    let biased = (h >> 4) & SLOT_MASK;
    if biased < SLOT_BIAS {
        return None;
    }
    let slot = (biased - SLOT_BIAS) as usize;
    if slot >= max_slots {
        return None;
    }
    let gen_id = ((h >> GEN_SHIFT) & 0x0FFF_FFFF) as u32;
    Some((slot, gen_id))
}

#[inline]
pub const fn fnv1a64_bytes(bytes: &[u8]) -> u64 {
    let mut h = 14695981039346656037u64;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(1099511628211u64);
        i += 1;
    }
    h
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclModInfo {
    pub handle: u64,
    pub cubin_ptr: u64,
    pub cubin_len: usize,
    pub comp_buf_ptr: u64,
    pub comp_len: usize,
    pub comp_sz: usize,
    pub uncomp_len: usize,
    pub sh_ht_ptr: u64,
    pub fn_ht_ptr: u64,
    pub text_bloom: [u64; 2],
    pub single_text_name_ptr: u64,
    pub sym_bloom: [u64; 2],
    pub owns_mem: i32,
    pub comp_is_zstd: i32,
    pub sh_cap: u32,
    pub sh_built: i32,
    pub fn_cap: u32,
    pub fn_cnt: u32,
    pub text_cnt: u32,
    pub sym_checked: u32,
    pub has_syms: u32,
    pub _pad: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclModDevConst {
    pub cb3_ptr: u64,
    pub cb3_sz: usize,
    pub cb3_va: u64,
    pub cb4_ptr: u64,
    pub cb4_sz: usize,
    pub cb4_va: u64,
    pub cb3_checked: i32,
    pub cb4_checked: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GclModFreePlan {
    pub retiring_id: u64,
    pub cubin_ptr: u64,
    pub comp_buf_ptr: u64,
    pub sh_ht_ptr: u64,
    pub fn_ht_ptr: u64,
    pub owns_mem: i32,
    pub _pad: i32,
    pub cb3_va: [u64; MAX_DEVS],
    pub cb4_va: [u64; MAX_DEVS],
    pub cb4_cpu: [u64; MAX_DEVS],
}

impl Default for GclModFreePlan {
    fn default() -> Self {
        Self::zeroed()
    }
}

impl GclModFreePlan {
    pub const fn zeroed() -> Self {
        Self {
            retiring_id: 0,
            cubin_ptr: 0,
            comp_buf_ptr: 0,
            sh_ht_ptr: 0,
            fn_ht_ptr: 0,
            owns_mem: 0,
            _pad: 0,
            cb3_va: [0; MAX_DEVS],
            cb4_va: [0; MAX_DEVS],
            cb4_cpu: [0; MAX_DEVS],
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclModUnloadItem {
    pub dev: i32,
    pub prog_id: u32,
    pub text_owned_ptr: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclFuncSpec {
    pub mod_handle: u64,
    pub text_ptr: u64,
    pub text_sz: usize,
    pub c2_ptr: u64,
    pub c2_sz: usize,
    pub dev: i32,
    pub text_owned: i32,
    pub regs: u32,
    pub shmem: u32,
    pub lmem: u32,
    pub param_bytes: u32,
    pub param_cbank_off: u32,
    pub barriers: u32,
    pub nparams: u32,
    pub _pad: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclFuncInfo {
    pub handle: u64,
    pub mod_handle: u64,
    pub text_ptr: u64,
    pub text_sz: usize,
    pub c2_ptr: u64,
    pub c2_sz: usize,
    pub code_va: u64,
    pub cb2_va: u64,
    pub prog_id: u32,
    pub dev: i32,
    pub regs: u32,
    pub shmem: u32,
    pub lmem: u32,
    pub param_bytes: u32,
    pub param_cbank_off: u32,
    pub barriers: u32,
    pub max_dyn_smem: u32,
    pub smem_carveout: i32,
    pub cache_cfg: i32,
    pub shmem_cfg: i32,
    pub nparams: u32,
    pub slot_idx: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclFuncLaunchPrep {
    pub info: GclFuncInfo,
    pub dev_const: GclModDevConst,
    pub code_va_dev: u64,
    pub cb2_va_dev: u64,
    pub name_ptr: u64,
    pub prog_id_dev: u32,
    pub has_mod_cubin: i32,
    pub needs_cb34: i32,
    pub resolved_dev: i32,
}

const _: () = {
    assert!(size_of::<GclModInfo>() == 152);
    assert!(align_of::<GclModInfo>() == 8);
    assert!(size_of::<GclModDevConst>() == 56);
    assert!(align_of::<GclModDevConst>() == 8);
    assert!(size_of::<GclModFreePlan>() == 48 + MAX_DEVS * 24);
    assert!(size_of::<GclModUnloadItem>() == 16);
    assert!(size_of::<GclFuncSpec>() == 80);
    assert!(size_of::<GclFuncInfo>() == 120);
    assert!(size_of::<GclFuncLaunchPrep>() == 216);
    assert!(align_of::<GclFuncLaunchPrep>() == 8);
};

#[derive(Copy, Clone)]
pub struct ModuleSlot {
    pub used: bool,
    pub gen_id: u32,
    pub handle: u64,
    pub cubin_ptr: u64,
    pub cubin_len: usize,
    pub owns_mem: i32,
    pub comp_buf_ptr: u64,
    pub comp_len: usize,
    pub comp_sz: usize,
    pub uncomp_len: usize,
    pub comp_is_zstd: i32,
    pub sh_ht_ptr: u64,
    pub sh_cap: u32,
    pub sh_built: i32,
    pub fn_ht_ptr: u64,
    pub fn_cap: u32,
    pub fn_cnt: u32,
    pub text_bloom: [u64; 2],
    pub single_text_name_ptr: u64,
    pub text_cnt: u32,
    pub sym_bloom: [u64; 2],
    pub sym_checked: u32,
    pub has_syms: u32,
    pub head_func_plus1: u32,
    pub cb3_ptr: [u64; MAX_DEVS],
    pub cb3_sz: [usize; MAX_DEVS],
    pub cb3_va: [u64; MAX_DEVS],
    pub cb3_checked: [u8; MAX_DEVS],
    pub cb4_ptr: [u64; MAX_DEVS],
    pub cb4_sz: [usize; MAX_DEVS],
    pub cb4_va: [u64; MAX_DEVS],
    pub cb4_checked: [u8; MAX_DEVS],
}

impl ModuleSlot {
    pub const fn empty() -> Self {
        Self {
            used: false,
            gen_id: 0,
            handle: 0,
            cubin_ptr: 0,
            cubin_len: 0,
            owns_mem: 0,
            comp_buf_ptr: 0,
            comp_len: 0,
            comp_sz: 0,
            uncomp_len: 0,
            comp_is_zstd: 0,
            sh_ht_ptr: 0,
            sh_cap: 0,
            sh_built: 0,
            fn_ht_ptr: 0,
            fn_cap: 0,
            fn_cnt: 0,
            text_bloom: [0; 2],
            single_text_name_ptr: 0,
            text_cnt: 0,
            sym_bloom: [0; 2],
            sym_checked: 0,
            has_syms: 0,
            head_func_plus1: 0,
            cb3_ptr: [0; MAX_DEVS],
            cb3_sz: [0; MAX_DEVS],
            cb3_va: [0; MAX_DEVS],
            cb3_checked: [0; MAX_DEVS],
            cb4_ptr: [0; MAX_DEVS],
            cb4_sz: [0; MAX_DEVS],
            cb4_va: [0; MAX_DEVS],
            cb4_checked: [0; MAX_DEVS],
        }
    }

    fn to_info(&self) -> GclModInfo {
        GclModInfo {
            handle: self.handle,
            cubin_ptr: self.cubin_ptr,
            cubin_len: self.cubin_len,
            comp_buf_ptr: self.comp_buf_ptr,
            comp_len: self.comp_len,
            comp_sz: self.comp_sz,
            uncomp_len: self.uncomp_len,
            sh_ht_ptr: self.sh_ht_ptr,
            fn_ht_ptr: self.fn_ht_ptr,
            text_bloom: self.text_bloom,
            single_text_name_ptr: self.single_text_name_ptr,
            sym_bloom: self.sym_bloom,
            owns_mem: self.owns_mem,
            comp_is_zstd: self.comp_is_zstd,
            sh_cap: self.sh_cap,
            sh_built: self.sh_built,
            fn_cap: self.fn_cap,
            fn_cnt: self.fn_cnt,
            text_cnt: self.text_cnt,
            sym_checked: self.sym_checked,
            has_syms: self.has_syms,
            _pad: 0,
        }
    }
}

#[derive(Copy, Clone)]
pub struct FuncSlot {
    pub used: bool,
    pub retiring_id: u64,
    pub gen_id: u32,
    pub handle: u64,
    pub mod_handle: u64,
    pub mod_slot: u16,
    pub next_in_mod_plus1: u32,
    pub dev: i32,
    pub name_hash: u64,
    pub name_len: u16,
    pub text_ptr: u64,
    pub text_sz: usize,
    pub text_owned: i32,
    pub c2_ptr: u64,
    pub c2_sz: usize,
    pub prog_id: u32,
    pub code_va: u64,
    pub cb2_va: u64,
    pub prog_id_dev: [u32; MAX_DEVS],
    pub code_va_dev: [u64; MAX_DEVS],
    pub cb2_va_dev: [u64; MAX_DEVS],
    pub regs: u32,
    pub shmem: u32,
    pub lmem: u32,
    pub param_bytes: u32,
    pub param_cbank_off: u32,
    pub barriers: u32,
    pub max_dyn_smem: u32,
    pub smem_carveout: i32,
    pub cache_cfg: i32,
    pub shmem_cfg: i32,
    pub nparams: u32,
    pub kp: [GclKernelParam; MAX_FUNC_PARAMS],
}

impl FuncSlot {
    pub const fn empty() -> Self {
        Self {
            used: false,
            retiring_id: 0,
            gen_id: 0,
            handle: 0,
            mod_handle: 0,
            mod_slot: 0,
            next_in_mod_plus1: 0,
            dev: 0,
            name_hash: 0,
            name_len: 0,
            text_ptr: 0,
            text_sz: 0,
            text_owned: 0,
            c2_ptr: 0,
            c2_sz: 0,
            prog_id: 0,
            code_va: 0,
            cb2_va: 0,
            prog_id_dev: [0; MAX_DEVS],
            code_va_dev: [0; MAX_DEVS],
            cb2_va_dev: [0; MAX_DEVS],
            regs: 0,
            shmem: 0,
            lmem: 0,
            param_bytes: 0,
            param_cbank_off: 0x160,
            barriers: 1,
            max_dyn_smem: 0,
            smem_carveout: -1,
            cache_cfg: 0,
            shmem_cfg: 0,
            nparams: 0,
            kp: [GclKernelParam { ord: 0, off: 0, sz: 0 }; MAX_FUNC_PARAMS],
        }
    }

    fn to_info(&self, slot_idx: usize) -> GclFuncInfo {
        GclFuncInfo {
            handle: self.handle,
            mod_handle: self.mod_handle,
            text_ptr: self.text_ptr,
            text_sz: self.text_sz,
            c2_ptr: self.c2_ptr,
            c2_sz: self.c2_sz,
            code_va: self.code_va,
            cb2_va: self.cb2_va,
            prog_id: self.prog_id,
            dev: self.dev,
            regs: self.regs,
            shmem: self.shmem,
            lmem: self.lmem,
            param_bytes: self.param_bytes,
            param_cbank_off: self.param_cbank_off,
            barriers: self.barriers,
            max_dyn_smem: self.max_dyn_smem,
            smem_carveout: self.smem_carveout,
            cache_cfg: self.cache_cfg,
            shmem_cfg: self.shmem_cfg,
            nparams: self.nparams,
            slot_idx: slot_idx as u32,
        }
    }
}

pub struct ModuleManager {
    pub mods: [ModuleSlot; MAX_MODULES],
    pub funcs: [FuncSlot; MAX_FUNCS],
    pub func_names: [[u8; MAX_FUNC_NAME]; MAX_FUNCS],
    next_retiring_id: u64,
}

impl ModuleManager {
    pub const fn new() -> Self {
        Self {
            mods: [ModuleSlot::empty(); MAX_MODULES],
            funcs: [FuncSlot::empty(); MAX_FUNCS],
            func_names: [[0; MAX_FUNC_NAME]; MAX_FUNCS],
            next_retiring_id: 0,
        }
    }

    pub fn clear(&mut self) {
        for m in &mut self.mods {
            *m = ModuleSlot::empty();
        }
        for f in &mut self.funcs {
            *f = FuncSlot::empty();
        }
        for n in &mut self.func_names {
            n[0] = 0;
        }
        self.next_retiring_id = 0;
    }

    fn mod_ref(&self, h: u64) -> Option<(usize, &ModuleSlot)> {
        let (slot, gen_id) = decode_handle(MOD_HANDLE_TAG, MAX_MODULES, h)?;
        let m = &self.mods[slot];
        if m.used && m.gen_id == gen_id && m.handle == h {
            Some((slot, m))
        } else {
            None
        }
    }

    fn mod_mut(&mut self, h: u64) -> Option<(usize, &mut ModuleSlot)> {
        let (slot, gen_id) = decode_handle(MOD_HANDLE_TAG, MAX_MODULES, h)?;
        let m = &mut self.mods[slot];
        if m.used && m.gen_id == gen_id && m.handle == h {
            Some((slot, m))
        } else {
            None
        }
    }

    fn func_ref(&self, h: u64) -> Option<(usize, &FuncSlot)> {
        let (slot, gen_id) = decode_handle(FUNC_HANDLE_TAG, MAX_FUNCS, h)?;
        let f = &self.funcs[slot];
        if f.used && f.gen_id == gen_id && f.handle == h {
            Some((slot, f))
        } else {
            None
        }
    }

    fn func_mut(&mut self, h: u64) -> Option<(usize, &mut FuncSlot)> {
        let (slot, gen_id) = decode_handle(FUNC_HANDLE_TAG, MAX_FUNCS, h)?;
        let f = &mut self.funcs[slot];
        if f.used && f.gen_id == gen_id && f.handle == h {
            Some((slot, f))
        } else {
            None
        }
    }

    pub fn create_mod(&mut self) -> Result<u64, i32> {
        let mut free_idx = None;
        for (i, m) in self.mods.iter().enumerate() {
            if !m.used {
                free_idx = Some(i);
                break;
            }
        }
        let Some(idx) = free_idx else {
            return Err(CUDA_ERROR_OUT_OF_MEMORY);
        };
        let next_gen = self.mods[idx].gen_id.wrapping_add(1).max(1);
        let handle = encode_handle(MOD_HANDLE_TAG, idx, next_gen);
        let m = &mut self.mods[idx];
        *m = ModuleSlot::empty();
        m.used = true;
        m.gen_id = next_gen;
        m.handle = handle;
        Ok(handle)
    }

    pub fn is_valid_mod(&self, h: u64) -> bool {
        self.mod_ref(h).is_some()
    }

    pub fn set_lazy(
        &mut self,
        h: u64,
        comp_buf_ptr: u64,
        comp_len: usize,
        comp_sz: usize,
        uncomp_len: usize,
        comp_is_zstd: i32,
    ) -> i32 {
        let Some((_, m)) = self.mod_mut(h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        m.comp_buf_ptr = comp_buf_ptr;
        m.comp_len = comp_len;
        m.comp_sz = comp_sz;
        m.uncomp_len = uncomp_len;
        m.comp_is_zstd = comp_is_zstd;
        CUDA_SUCCESS
    }

    pub fn set_cubin(&mut self, h: u64, cubin_ptr: u64, cubin_len: usize, owns_mem: i32) -> i32 {
        let Some((_, m)) = self.mod_mut(h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        m.cubin_ptr = cubin_ptr;
        m.cubin_len = cubin_len;
        m.owns_mem = owns_mem;
        CUDA_SUCCESS
    }

    pub fn clear_comp_buf(&mut self, h: u64) -> i32 {
        let Some((_, m)) = self.mod_mut(h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        m.comp_buf_ptr = 0;
        CUDA_SUCCESS
    }

    pub fn get_mod_info(&self, h: u64) -> Result<GclModInfo, i32> {
        let Some((_, m)) = self.mod_ref(h) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        Ok(m.to_info())
    }

    pub fn set_sh_ht(
        &mut self,
        h: u64,
        sh_ht_ptr: u64,
        sh_cap: u32,
        text_bloom: [u64; 2],
        text_cnt: u32,
        single_text_name_ptr: u64,
    ) -> i32 {
        let Some((_, m)) = self.mod_mut(h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        m.sh_ht_ptr = sh_ht_ptr;
        m.sh_cap = sh_cap;
        m.sh_built = 1;
        m.text_bloom = text_bloom;
        m.text_cnt = text_cnt;
        m.single_text_name_ptr = single_text_name_ptr;
        CUDA_SUCCESS
    }

    pub fn set_fn_ht(&mut self, h: u64, fn_ht_ptr: u64, fn_cap: u32, fn_cnt: u32) -> i32 {
        let Some((_, m)) = self.mod_mut(h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        m.fn_ht_ptr = fn_ht_ptr;
        m.fn_cap = fn_cap;
        m.fn_cnt = fn_cnt;
        CUDA_SUCCESS
    }

    pub fn set_sym_bloom(&mut self, h: u64, sym_bloom: [u64; 2], has_syms: u32) -> i32 {
        let Some((_, m)) = self.mod_mut(h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        m.sym_bloom = sym_bloom;
        m.sym_checked = 1;
        m.has_syms = has_syms;
        CUDA_SUCCESS
    }

    pub fn get_dev_const(&self, h: u64, dev: i32) -> Result<GclModDevConst, i32> {
        if dev < 0 || dev as usize >= MAX_DEVS {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        let Some((_, m)) = self.mod_ref(h) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        let d = dev as usize;
        Ok(GclModDevConst {
            cb3_ptr: m.cb3_ptr[d],
            cb3_sz: m.cb3_sz[d],
            cb3_va: m.cb3_va[d],
            cb4_ptr: m.cb4_ptr[d],
            cb4_sz: m.cb4_sz[d],
            cb4_va: m.cb4_va[d],
            cb3_checked: m.cb3_checked[d] as i32,
            cb4_checked: m.cb4_checked[d] as i32,
        })
    }

    pub fn set_dev_const(&mut self, h: u64, dev: i32, c: &GclModDevConst) -> i32 {
        if dev < 0 || dev as usize >= MAX_DEVS {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let Some((_, m)) = self.mod_mut(h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        let d = dev as usize;
        m.cb3_ptr[d] = c.cb3_ptr;
        m.cb3_sz[d] = c.cb3_sz;
        m.cb3_va[d] = c.cb3_va;
        m.cb3_checked[d] = if c.cb3_checked != 0 { 1 } else { 0 };
        m.cb4_ptr[d] = c.cb4_ptr;
        m.cb4_sz[d] = c.cb4_sz;
        m.cb4_va[d] = c.cb4_va;
        m.cb4_checked[d] = if c.cb4_checked != 0 { 1 } else { 0 };
        CUDA_SUCCESS
    }

    pub fn create_func(
        &mut self,
        spec: &GclFuncSpec,
        name_bytes: &[u8],
        kparams: &[GclKernelParam],
    ) -> Result<GclFuncInfo, i32> {
        if name_bytes.is_empty() || name_bytes.len() >= MAX_FUNC_NAME {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        let Some((mod_slot, _)) = self.mod_ref(spec.mod_handle) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        let mut free_idx = None;
        for (i, f) in self.funcs.iter().enumerate() {
            if !f.used && f.retiring_id == 0 {
                free_idx = Some(i);
                break;
            }
        }
        let Some(idx) = free_idx else {
            return Err(CUDA_ERROR_OUT_OF_MEMORY);
        };

        let next_gen = self.funcs[idx].gen_id.wrapping_add(1).max(1);
        let handle = encode_handle(FUNC_HANDLE_TAG, idx, next_gen);
        let n_hash = fnv1a64_bytes(name_bytes);

        let head = self.mods[mod_slot].head_func_plus1;
        self.mods[mod_slot].head_func_plus1 = (idx as u32) + 1;
        self.mods[mod_slot].fn_cnt = self.mods[mod_slot].fn_cnt.saturating_add(1);

        let f = &mut self.funcs[idx];
        *f = FuncSlot::empty();
        f.used = true;
        f.gen_id = next_gen;
        f.handle = handle;
        f.mod_handle = spec.mod_handle;
        f.mod_slot = mod_slot as u16;
        f.next_in_mod_plus1 = head;
        f.dev = spec.dev;
        f.name_hash = n_hash;
        f.name_len = name_bytes.len() as u16;
        f.text_ptr = spec.text_ptr;
        f.text_sz = spec.text_sz;
        f.text_owned = spec.text_owned;
        f.c2_ptr = spec.c2_ptr;
        f.c2_sz = spec.c2_sz;
        f.regs = spec.regs;
        f.shmem = spec.shmem;
        f.lmem = spec.lmem;
        f.param_bytes = spec.param_bytes;
        f.param_cbank_off = if spec.param_cbank_off != 0 {
            spec.param_cbank_off
        } else {
            0x160
        };
        f.barriers = if spec.barriers != 0 { spec.barriers } else { 1 };
        let np = kparams.len().min(MAX_FUNC_PARAMS).min(spec.nparams as usize);
        f.nparams = np as u32;
        if np > 0 {
            f.kp[..np].copy_from_slice(&kparams[..np]);
        }

        let dst_name = &mut self.func_names[idx];
        dst_name[..name_bytes.len()].copy_from_slice(name_bytes);
        dst_name[name_bytes.len()] = 0;

        Ok(f.to_info(idx))
    }

    pub fn find_func_by_name(&self, mod_h: u64, dev: i32, name_bytes: &[u8]) -> Option<u64> {
        let (_, m) = self.mod_ref(mod_h)?;
        let target_hash = fnv1a64_bytes(name_bytes);
        let mut cur = m.head_func_plus1;
        while cur != 0 {
            let idx = (cur - 1) as usize;
            if idx >= MAX_FUNCS {
                break;
            }
            let f = &self.funcs[idx];
            if f.used
                && f.dev == dev
                && f.name_hash == target_hash
                && f.name_len as usize == name_bytes.len()
                && &self.func_names[idx][..name_bytes.len()] == name_bytes
            {
                return Some(f.handle);
            }
            cur = f.next_in_mod_plus1;
        }
        None
    }

    pub fn get_func_info(&self, func_h: u64) -> Result<GclFuncInfo, i32> {
        let Some((idx, f)) = self.func_ref(func_h) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        Ok(f.to_info(idx))
    }

    pub fn get_func_params(&self, func_h: u64, out: &mut [GclKernelParam]) -> Result<u32, i32> {
        let Some((_, f)) = self.func_ref(func_h) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        let n = (f.nparams as usize).min(out.len());
        if n > 0 {
            out[..n].copy_from_slice(&f.kp[..n]);
        }
        Ok(f.nparams)
    }

    pub fn get_func_param_count(&self, func_h: u64) -> Result<i32, i32> {
        let Some((_, f)) = self.func_ref(func_h) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        let n = (f.nparams as usize).min(MAX_FUNC_PARAMS);
        let mut max_ord = -1i32;
        for kp in &f.kp[..n] {
            let ord = kp.ord as i32;
            if ord > max_ord {
                max_ord = ord;
            }
        }
        Ok(if max_ord >= 0 { max_ord + 1 } else { 0 })
    }

    pub fn get_func_param_info(&self, func_h: u64, param_index: usize) -> Result<(usize, usize), i32> {
        let Some((_, f)) = self.func_ref(func_h) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        let n = (f.nparams as usize).min(MAX_FUNC_PARAMS);
        for kp in &f.kp[..n] {
            if (kp.ord as usize) == param_index {
                return Ok((kp.off as usize, kp.sz as usize));
            }
        }
        Err(CUDA_ERROR_INVALID_VALUE)
    }

    pub fn get_func_loaded_dev(&self, func_h: u64, dev: i32) -> Result<(u32, u64, u64), i32> {
        if dev < 0 || dev as usize >= MAX_DEVS {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        let Some((_, f)) = self.func_ref(func_h) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        let d = dev as usize;
        Ok((f.prog_id_dev[d], f.code_va_dev[d], f.cb2_va_dev[d]))
    }

    /// Combined single-lock launch preparation: fetches `GclFuncInfo`, per-device loaded
    /// program/VA state, module per-device `cb3`/`cb4` metadata, and optional kernel params.
    pub fn func_launch_prep(
        &self,
        func_h: u64,
        dev: i32,
        out_params: Option<&mut [GclKernelParam]>,
    ) -> Result<GclFuncLaunchPrep, i32> {
        let Some((idx, f)) = self.func_ref(func_h) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        let rdev = if dev >= 0 && (dev as usize) < MAX_DEVS {
            dev
        } else if f.dev >= 0 && (f.dev as usize) < MAX_DEVS {
            f.dev
        } else {
            0
        };
        let d = rdev as usize;
        let mut dev_const = GclModDevConst::default();
        let mut has_mod_cubin = 0i32;
        let mut needs_cb34 = 0i32;
        if f.mod_handle != 0 {
            if let Some((_, m)) = self.mod_ref(f.mod_handle) {
                dev_const = GclModDevConst {
                    cb3_ptr: m.cb3_ptr[d],
                    cb3_sz: m.cb3_sz[d],
                    cb3_va: m.cb3_va[d],
                    cb4_ptr: m.cb4_ptr[d],
                    cb4_sz: m.cb4_sz[d],
                    cb4_va: m.cb4_va[d],
                    cb3_checked: m.cb3_checked[d] as i32,
                    cb4_checked: m.cb4_checked[d] as i32,
                };
                if m.cubin_ptr != 0 {
                    has_mod_cubin = 1;
                    if m.cb3_checked[d] == 0 || m.cb4_checked[d] == 0 {
                        needs_cb34 = 1;
                    }
                }
            }
        }
        if let Some(dst) = out_params {
            let n = (f.nparams as usize).min(dst.len());
            if n > 0 {
                dst[..n].copy_from_slice(&f.kp[..n]);
            }
        }
        Ok(GclFuncLaunchPrep {
            info: f.to_info(idx),
            dev_const,
            code_va_dev: f.code_va_dev[d],
            cb2_va_dev: f.cb2_va_dev[d],
            name_ptr: 0,
            prog_id_dev: f.prog_id_dev[d],
            has_mod_cubin,
            needs_cb34,
            resolved_dev: rdev,
        })
    }

    pub fn set_func_loaded_dev(
        &mut self,
        func_h: u64,
        dev: i32,
        prog_id: u32,
        code_va: u64,
        cb2_va: u64,
    ) -> i32 {
        if dev < 0 || dev as usize >= MAX_DEVS {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let Some((_, f)) = self.func_mut(func_h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        let d = dev as usize;
        f.prog_id_dev[d] = prog_id;
        f.code_va_dev[d] = code_va;
        f.cb2_va_dev[d] = cb2_va;
        if dev == f.dev {
            f.prog_id = prog_id;
            f.code_va = code_va;
            f.cb2_va = cb2_va;
        }
        CUDA_SUCCESS
    }

    pub fn get_func_attribute(&self, func_h: u64, attrib: i32) -> Result<i32, i32> {
        let Some((_, f)) = self.func_ref(func_h) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        let v = match attrib {
            0 => 1024,
            1 => f.shmem as i32,
            2 => 0,
            3 => f.lmem as i32,
            4 => f.regs as i32,
            5 | 6 => 86,
            7 => f.cache_cfg,
            8 => f.max_dyn_smem as i32,
            9 => f.smem_carveout,
            14 => 1,
            _ => 0,
        };
        Ok(v)
    }

    pub fn set_func_attribute(&mut self, func_h: u64, attrib: i32, value: i32, max_optin: i32) -> i32 {
        let Some((_, f)) = self.func_mut(func_h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        match attrib {
            8 => {
                let lim = if max_optin > 0 { max_optin } else { 65536 };
                if value < 0 || value > lim {
                    return CUDA_ERROR_INVALID_VALUE;
                }
                f.max_dyn_smem = value as u32;
            }
            9 => {
                if value < -1 || value > 100 {
                    return CUDA_ERROR_INVALID_VALUE;
                }
                f.smem_carveout = value;
            }
            _ => {}
        }
        CUDA_SUCCESS
    }

    pub fn set_func_cache_cfg(&mut self, func_h: u64, config: i32) -> i32 {
        let Some((_, f)) = self.func_mut(func_h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        f.cache_cfg = config;
        CUDA_SUCCESS
    }

    pub fn set_func_shmem_cfg(&mut self, func_h: u64, config: i32) -> i32 {
        let Some((_, f)) = self.func_mut(func_h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        f.shmem_cfg = config;
        CUDA_SUCCESS
    }

    pub fn lookup_prog_name_slot(&self, dev: i32, pid: u32) -> Option<usize> {
        if pid == 0 || pid == 0xFFFF {
            return None;
        }
        for (i, f) in self.funcs.iter().enumerate() {
            if !f.used {
                continue;
            }
            if f.prog_id == pid
                || (dev >= 0 && (dev as usize) < MAX_DEVS && f.prog_id_dev[dev as usize] == pid)
            {
                return Some(i);
            }
        }
        None
    }

    /// Atomically invalidates `mod_h` and all child function slots, returning a `GclModFreePlan`
    /// with all C-owned pointers/VAs and a `retiring_id` (if any child function needs KMD unload
    /// or patched text buffer free via `drain_unloads`).
    /// Rejects double-unload of a non-NULL stale handle with `CUDA_ERROR_INVALID_HANDLE`.
    pub fn unload_mod(&mut self, mod_h: u64) -> Result<GclModFreePlan, i32> {
        let Some((mod_slot, _)) = self.mod_ref(mod_h) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        let mut plan = GclModFreePlan::zeroed();
        {
            let m = &mut self.mods[mod_slot];
            plan.cubin_ptr = m.cubin_ptr;
            plan.owns_mem = m.owns_mem;
            plan.comp_buf_ptr = m.comp_buf_ptr;
            plan.sh_ht_ptr = m.sh_ht_ptr;
            plan.fn_ht_ptr = m.fn_ht_ptr;
            for d in 0..MAX_DEVS {
                plan.cb3_va[d] = m.cb3_va[d];
                plan.cb4_va[d] = m.cb4_va[d];
                plan.cb4_cpu[d] = m.cb4_ptr[d];
            }
            let head = m.head_func_plus1;
            let saved_gen = m.gen_id;
            *m = ModuleSlot::empty();
            m.gen_id = saved_gen;

            self.next_retiring_id = self.next_retiring_id.wrapping_add(1).max(1);
            let ret_id = self.next_retiring_id;
            let mut has_retiring = false;

            let mut cur = head;
            while cur != 0 {
                let fidx = (cur - 1) as usize;
                if fidx >= MAX_FUNCS {
                    break;
                }
                let f = &mut self.funcs[fidx];
                let next = f.next_in_mod_plus1;
                if f.used {
                    f.used = false;
                    f.handle = 0;
                    f.mod_handle = 0;
                    f.next_in_mod_plus1 = 0;
                    let mut any_prog = f.prog_id != 0 || f.text_owned != 0;
                    if !any_prog {
                        for d in 0..MAX_DEVS {
                            if f.prog_id_dev[d] != 0 {
                                any_prog = true;
                                break;
                            }
                        }
                    }
                    if any_prog {
                        f.retiring_id = ret_id;
                        has_retiring = true;
                    } else {
                        let fg = f.gen_id;
                        *f = FuncSlot::empty();
                        f.gen_id = fg;
                    }
                }
                cur = next;
            }
            if has_retiring {
                plan.retiring_id = ret_id;
            }
        }
        Ok(plan)
    }

    pub fn drain_unloads(&mut self, retiring_id: u64, out: &mut [GclModUnloadItem]) -> usize {
        if retiring_id == 0 || out.is_empty() {
            return 0;
        }
        let mut count = 0usize;
        for f in &mut self.funcs {
            if f.retiring_id != retiring_id {
                continue;
            }
            // Emit any loaded device programs first, one item per loaded (dev, prog_id).
            let mut emitted_any_for_slot = false;
            if f.prog_id != 0 && (f.dev < 0 || f.dev as usize >= MAX_DEVS || f.prog_id_dev[f.dev as usize] == 0) {
                if count >= out.len() {
                    break;
                }
                let txt = if f.text_owned != 0 {
                    f.text_owned = 0;
                    f.text_ptr
                } else {
                    0
                };
                out[count] = GclModUnloadItem {
                    dev: f.dev,
                    prog_id: f.prog_id,
                    text_owned_ptr: txt,
                };
                f.prog_id = 0;
                count += 1;
                emitted_any_for_slot = true;
            }
            for d in 0..MAX_DEVS {
                let pid = f.prog_id_dev[d];
                if pid != 0 {
                    if count >= out.len() {
                        return count;
                    }
                    let txt = if f.text_owned != 0 {
                        f.text_owned = 0;
                        f.text_ptr
                    } else {
                        0
                    };
                    out[count] = GclModUnloadItem {
                        dev: d as i32,
                        prog_id: pid,
                        text_owned_ptr: txt,
                    };
                    f.prog_id_dev[d] = 0;
                    if d as i32 == f.dev && f.prog_id == pid {
                        f.prog_id = 0;
                    }
                    count += 1;
                    emitted_any_for_slot = true;
                }
            }
            if f.text_owned != 0 {
                if count >= out.len() {
                    return count;
                }
                out[count] = GclModUnloadItem {
                    dev: f.dev,
                    prog_id: 0,
                    text_owned_ptr: f.text_ptr,
                };
                f.text_owned = 0;
                count += 1;
                emitted_any_for_slot = true;
            }
            let _ = emitted_any_for_slot;
            let fg = f.gen_id;
            *f = FuncSlot::empty();
            f.gen_id = fg;
            if count >= out.len() {
                break;
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alloc_mgr() -> Box<ModuleManager> {
        let layout = core::alloc::Layout::new::<ModuleManager>();
        // SAFETY: all-zero `ModuleManager` is valid (empty slots).
        unsafe {
            let p = std::alloc::alloc_zeroed(layout) as *mut ModuleManager;
            assert!(!p.is_null());
            Box::from_raw(p)
        }
    }

    #[test]
    fn module_function_lifecycle_double_unload_and_stale_rejection() {
        let mut mgr = alloc_mgr();
        let mh = mgr.create_mod().unwrap();
        assert!(mgr.is_valid_mod(mh));
        assert_eq!(mgr.set_cubin(mh, 0x1000, 4096, 1), CUDA_SUCCESS);
        assert_eq!(mgr.set_lazy(mh, 0x2000, 512, 512, 4096, 1), CUDA_SUCCESS);
        assert_eq!(
            mgr.set_sh_ht(mh, 0x3000, 64, [1, 2], 1, 0x1100),
            CUDA_SUCCESS
        );
        let mut dc = GclModDevConst::default();
        dc.cb3_va = 0x5000_0000;
        dc.cb4_va = 0x6000_0000;
        dc.cb4_ptr = 0x4000;
        dc.cb3_checked = 1;
        dc.cb4_checked = 1;
        assert_eq!(mgr.set_dev_const(mh, 0, &dc), CUDA_SUCCESS);

        let spec = GclFuncSpec {
            mod_handle: mh,
            text_ptr: 0x7000,
            text_sz: 256,
            c2_ptr: 0x8000,
            c2_sz: 64,
            dev: 0,
            text_owned: 1,
            regs: 32,
            shmem: 128,
            lmem: 64,
            param_bytes: 16,
            param_cbank_off: 0x160,
            barriers: 2,
            nparams: 2,
            _pad: 0,
        };
        let kps = [
            GclKernelParam { ord: 0, off: 0, sz: 8 },
            GclKernelParam { ord: 1, off: 8, sz: 8 },
        ];
        let finfo = mgr.create_func(&spec, b"my_kernel", &kps).unwrap();
        assert_eq!(mgr.find_func_by_name(mh, 0, b"my_kernel"), Some(finfo.handle));
        assert_eq!(mgr.find_func_by_name(mh, 1, b"my_kernel"), None);
        assert_eq!(mgr.set_func_loaded_dev(finfo.handle, 0, 77, 0x9000_0000, 0x9000_1000), CUDA_SUCCESS);
        assert_eq!(mgr.get_func_loaded_dev(finfo.handle, 0), Ok((77, 0x9000_0000, 0x9000_1000)));
        assert_eq!(mgr.set_func_attribute(finfo.handle, 8, 99999, 65536), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(mgr.set_func_attribute(finfo.handle, 8, 49152, 65536), CUDA_SUCCESS);
        assert_eq!(mgr.get_func_attribute(finfo.handle, 8), Ok(49152));
        assert_eq!(mgr.set_func_attribute(finfo.handle, 9, 50, 65536), CUDA_SUCCESS);
        assert_eq!(mgr.get_func_attribute(finfo.handle, 9), Ok(50));
        assert_eq!(mgr.lookup_prog_name_slot(0, 77), Some(finfo.slot_idx as usize));

        // Unload returns GclModFreePlan and invalidates both module & child function handles.
        let plan = mgr.unload_mod(mh).unwrap();
        assert_eq!(plan.cubin_ptr, 0x1000);
        assert_eq!(plan.owns_mem, 1);
        assert_eq!(plan.comp_buf_ptr, 0x2000);
        assert_eq!(plan.sh_ht_ptr, 0x3000);
        assert_eq!(plan.cb3_va[0], 0x5000_0000);
        assert_eq!(plan.cb4_va[0], 0x6000_0000);
        assert_eq!(plan.cb4_cpu[0], 0x4000);
        assert!(plan.retiring_id != 0);

        // Double unload & stale function access are rejected.
        assert!(!mgr.is_valid_mod(mh));
        assert_eq!(mgr.unload_mod(mh), Err(CUDA_ERROR_INVALID_HANDLE));
        assert_eq!(mgr.get_func_info(finfo.handle), Err(CUDA_ERROR_INVALID_HANDLE));
        assert_eq!(mgr.set_func_attribute(finfo.handle, 8, 0, 65536), CUDA_ERROR_INVALID_HANDLE);
        assert_eq!(mgr.lookup_prog_name_slot(0, 77), None);

        // Drain unloads yields KMD prog_id and patched text buffer.
        let mut items = [GclModUnloadItem::default(); 8];
        let n = mgr.drain_unloads(plan.retiring_id, &mut items);
        assert_eq!(n, 1);
        assert_eq!(items[0], GclModUnloadItem { dev: 0, prog_id: 77, text_owned_ptr: 0x7000 });
        assert_eq!(mgr.drain_unloads(plan.retiring_id, &mut items), 0);
    }

    #[test]
    fn loading_mode_and_capacity_limits() {
        assert_eq!(CU_MODULE_LAZY_LOADING, 2);
        let mut mgr = alloc_mgr();
        let mut mods = [0u64; MAX_MODULES];
        for m in &mut mods {
            *m = mgr.create_mod().unwrap();
        }
        assert_eq!(mgr.create_mod(), Err(CUDA_ERROR_OUT_OF_MEMORY));
        assert!(mgr.unload_mod(mods[0]).is_ok());
        assert!(mgr.create_mod().is_ok());
    }

    #[test]
    fn func_launch_prep_fetches_all_state_and_handles_dev_fallback() {
        let mut mgr = alloc_mgr();
        assert_eq!(mgr.func_launch_prep(0, 0, None), Err(CUDA_ERROR_INVALID_HANDLE));

        let mh = mgr.create_mod().unwrap();
        assert_eq!(mgr.set_cubin(mh, 0x1000, 4096, 1), CUDA_SUCCESS);

        let spec = GclFuncSpec {
            mod_handle: mh,
            text_ptr: 0x7000,
            text_sz: 512,
            c2_ptr: 0x8000,
            c2_sz: 128,
            dev: 1,
            text_owned: 0,
            regs: 48,
            shmem: 256,
            lmem: 64,
            param_bytes: 24,
            param_cbank_off: 0x160,
            barriers: 2,
            nparams: 3,
            _pad: 0,
        };
        let kps = [
            GclKernelParam { ord: 0, off: 0, sz: 8 },
            GclKernelParam { ord: 1, off: 8, sz: 8 },
            GclKernelParam { ord: 2, off: 16, sz: 8 },
        ];
        let finfo = mgr.create_func(&spec, b"fused_gemm", &kps).unwrap();

        // Before cb3/cb4 checked or loaded on dev 1: needs_cb34 == 1, prog_id_dev == 0.
        let mut out_kp = [GclKernelParam { ord: 0, off: 0, sz: 0 }; 4];
        let p0 = mgr.func_launch_prep(finfo.handle, -1, Some(&mut out_kp)).unwrap();
        assert_eq!(p0.resolved_dev, 1);
        assert_eq!(p0.info.handle, finfo.handle);
        assert_eq!(p0.info.regs, 48);
        assert_eq!(p0.has_mod_cubin, 1);
        assert_eq!(p0.needs_cb34, 1);
        assert_eq!(p0.prog_id_dev, 0);
        assert_eq!(&out_kp[..3], &kps);

        // Populate dev 1 consts & loaded state.
        let dc1 = GclModDevConst {
            cb3_ptr: 0x3000,
            cb3_sz: 64,
            cb3_va: 0xA000_0000,
            cb4_ptr: 0x4000,
            cb4_sz: 128,
            cb4_va: 0xB000_0000,
            cb3_checked: 1,
            cb4_checked: 1,
        };
        assert_eq!(mgr.set_dev_const(mh, 1, &dc1), CUDA_SUCCESS);
        assert_eq!(mgr.set_func_loaded_dev(finfo.handle, 1, 99, 0xC000_0000, 0xC000_2000), CUDA_SUCCESS);

        let p1 = mgr.func_launch_prep(finfo.handle, 1, None).unwrap();
        assert_eq!(p1.resolved_dev, 1);
        assert_eq!(p1.needs_cb34, 0);
        assert_eq!(p1.prog_id_dev, 99);
        assert_eq!(p1.code_va_dev, 0xC000_0000);
        assert_eq!(p1.cb2_va_dev, 0xC000_2000);
        assert_eq!(p1.dev_const, dc1);

        // Dev 0 remains unloaded and unchecked.
        let p_dev0 = mgr.func_launch_prep(finfo.handle, 0, None).unwrap();
        assert_eq!(p_dev0.resolved_dev, 0);
        assert_eq!(p_dev0.needs_cb34, 1);
        assert_eq!(p_dev0.prog_id_dev, 0);
        assert_eq!(p_dev0.dev_const.cb3_va, 0);

        // Unloading invalidates the function handle.
        assert!(mgr.unload_mod(mh).is_ok());
        assert_eq!(mgr.func_launch_prep(finfo.handle, 1, None), Err(CUDA_ERROR_INVALID_HANDLE));
    }

    #[test]
    fn plan_unload_batches_chunks_by_device_and_max_limit() {
        let items = [
            GclModUnloadItem { dev: 0, prog_id: 0, text_owned_ptr: 0x10 }, // skipped (prog_id == 0)
            GclModUnloadItem { dev: 0, prog_id: 11, text_owned_ptr: 0 },
            GclModUnloadItem { dev: 0, prog_id: 12, text_owned_ptr: 0 },
            GclModUnloadItem { dev: 0, prog_id: 13, text_owned_ptr: 0 },
            GclModUnloadItem { dev: 1, prog_id: 21, text_owned_ptr: 0 },
            GclModUnloadItem { dev: -1, prog_id: 99, text_owned_ptr: 0 }, // invalid dev skipped
            GclModUnloadItem { dev: 1, prog_id: 22, text_owned_ptr: 0 },
        ];
        let mut batches: Vec<(i32, Vec<u64>)> = Vec::new();
        let mut idx = 0usize;
        let mut buf = [0u64; 2];
        while idx < items.len() {
            let mut dev = -1;
            let (consumed, n) = collect_unload_batch_chunk(&items[idx..], 2, &mut dev, &mut buf);
            idx += consumed;
            if n > 0 {
                batches.push((dev, buf[..n].to_vec()));
            }
        }
        assert_eq!(
            batches,
            vec![
                (0, vec![11, 12]),
                (0, vec![13]),
                (1, vec![21, 22]),
            ]
        );
    }

    #[test]
    fn plan_unload_batches_respects_1024_cap() {
        let items: Vec<GclModUnloadItem> = (1..=1500u32)
            .map(|id| GclModUnloadItem { dev: 0, prog_id: id, text_owned_ptr: 0 })
            .collect();
        let mut buf = vec![0u64; GCL_UNLOAD_BATCH_MAX];
        let mut dev = -1;
        let (c1, n1) = collect_unload_batch_chunk(&items, GCL_UNLOAD_BATCH_MAX, &mut dev, &mut buf);
        assert_eq!((dev, c1, n1), (0, 1024, 1024));
        assert_eq!(buf[0], 1);
        assert_eq!(buf[1023], 1024);

        let (c2, n2) = collect_unload_batch_chunk(&items[c1..], GCL_UNLOAD_BATCH_MAX, &mut dev, &mut buf);
        assert_eq!((dev, c2, n2), (0, 476, 476));
        assert_eq!(buf[0], 1025);
        assert_eq!(buf[475], 1500);
    }
}

/// Maximum number of kernel program IDs accepted by `GCL6_OP_UNLOAD_BATCH` in one IOCTL.
pub const GCL_UNLOAD_BATCH_MAX: usize = 1024;

/// Collects a contiguous per-device chunk of non-zero `prog_id`s from `items` into `out_ids`,
/// bounded by `min(max_batch, out_ids.len(), GCL_UNLOAD_BATCH_MAX)`.
/// Returns `(items_consumed, ids_written)` and writes the batch's device index into `*out_dev`.
pub fn collect_unload_batch_chunk(
    items: &[GclModUnloadItem],
    max_batch: usize,
    out_dev: &mut i32,
    out_ids: &mut [u64],
) -> (usize, usize) {
    let cap = max_batch.min(out_ids.len()).min(GCL_UNLOAD_BATCH_MAX);
    if cap == 0 {
        *out_dev = -1;
        return (0, 0);
    }
    let mut target_dev: Option<i32> = None;
    let mut written = 0usize;
    let mut consumed = 0usize;
    for item in items {
        if item.prog_id == 0 || item.dev < 0 {
            consumed += 1;
            continue;
        }
        match target_dev {
            None => {
                target_dev = Some(item.dev);
                out_ids[written] = item.prog_id as u64;
                written += 1;
                consumed += 1;
            }
            Some(d) if d == item.dev => {
                if written >= cap {
                    break;
                }
                out_ids[written] = item.prog_id as u64;
                written += 1;
                consumed += 1;
            }
            Some(_) => break,
        }
        if written >= cap {
            break;
        }
    }
    *out_dev = target_dev.unwrap_or(-1);
    (consumed, written)
}
