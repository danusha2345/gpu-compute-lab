//! Pure `no_std` unified ELF64 / Fatbin v1 & v2 / CUBIN Module Loader & Parameter Parser.
//!
//! Consolidates bounds-checked ELF64 header/section indexing, `.nv.info*` EIATTR decoding
//! (`EIATTR_PARAM_CBANK`, `EIATTR_KPARAM_INFO`, `EIATTR_KPARAM_INFO_V2`, `EIATTR_REGCOUNT`,
//! `EIATTR_FRAME_SIZE`, `EIATTR_MIN_STACK_SIZE`, `EIATTR_MAX_STACK_SIZE`,
//! `EIATTR_CRS_STACK_SIZE`, `EIATTR_NUM_BARRIERS`, `EIATTR_EXTERNS`,
//! `EIATTR_CBANK_PARAM_SIZE`), Fatbin v1/v2 wrapper & SM-arch record selection, LZ4 CUBIN
//! decompression + ELF validation, constant-bank (CB3/CB4) relocation discovery, and
//! `.text.<kernel>` enumeration with zero heap allocations and zero panic paths.

use core::mem::{align_of, size_of};

use crate::elf_info::{
    EIFMT_BVAL, EIFMT_HVAL, EIFMT_NVAL, EIFMT_SVAL, EIATTR_PARAM_CBANK, EIATTR_PARAM_CBANK_OFF,
    ELF64_EHDR_SIZE, ELF64_SHDR_SIZE, ELF64_SYM_SIZE, GclElfInfoSummary, GclKernelParam,
    apply_nv_info_mod, compute_lmem_bytes, parse_nv_info_fn, parse_nv_info_param_cbank_off,
};
use crate::fatbin::{
    ELF_MAGIC_BYTES, ELFCLASS64, ELFDATA2LSB, FATBIN_COMP_LZ4, FATBIN_COMP_NONE, FATBIN_COMP_ZSTD,
    FATBIN_FORMAT_ELF, FATBIN_FORMAT_FATBIN, FATBIN_FORMAT_UNKNOWN, FATBIN_FORMAT_WRAPPER,
    FATBIN_HDR_MIN_SIZE, FATBIN_KIND_ELF, FATBIN_MAGIC, FATBIN_REC_HDR_MIN_SIZE,
    FatbinRecordInfo, LAZY_FATBIN_MIN_UNCOMP, detect_fatbin_format, fnv1a64_cstr,
    read_wrapper_target_ptr,
};
use crate::fatbin_parse::fatbin_span_len;
use crate::lz4::decompress_block;
use crate::um_qmd::bloom_add;

pub const EIATTR_EXTERNS: u8 = 0x0F;
pub const EIATTR_REGCOUNT: u8 = 0x2F;
pub const EIATTR_KPARAM_INFO: u8 = EIATTR_PARAM_CBANK;
pub const EIATTR_PARAM_CBANK_ATTR: u8 = EIATTR_PARAM_CBANK_OFF;

const SHT_SYMTAB: u32 = 2;
const SHT_NOBITS: u32 = 8;
const STT_FUNC: u8 = 2;
const MAX_CB_BYTES: u64 = 65_536;
const MAX_SEC_NAME_BUF: usize = 1088;

/// Open-addressed section-header hash-table entry matching `gcl_sh_ent` in `gcl_nvcuda.c`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclShEnt {
    pub hash: u64,
    pub idx: u32, // 1-based section index; 0 = empty
    pub _pad: u32,
}

/// Output summary from indexing an ELF64 cubin section header table.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclElfIndexSummary {
    pub text_bloom: [u64; 2],
    pub single_text_name_off: u64,
    pub text_cnt: u32,
    pub shnum: u32,
    pub required_cap: u32,
    pub ok: u32,
}

/// Complete extracted metadata for a single CUDA kernel in an ELF64 cubin.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclElfKernelMeta {
    pub text_off: u64,
    pub text_size: u64,
    pub c2_off: u64,
    pub c2_size: u64,
    pub rel_off: u64,
    pub rel_size: u64,
    pub rel_entsize: u64,
    pub rel_sym_off: u64,
    pub rel_sym_size: u64,
    pub rel_sym_entsize: u64,
    pub rel_str_off: u64,
    pub rel_str_size: u64,
    pub regs: u32,
    pub shmem: u32,
    pub local_sz: u32,
    pub frame_sz: u32,
    pub stack_sz: u32,
    pub max_stack_sz: u32,
    pub crs_sz: u32,
    pub lmem_bytes: u32,
    pub param_bytes: u32,
    pub param_cbank_off: u32,
    pub barriers: u32,
    pub nparams: u32,
    pub has_relocs: u32,
    pub rel_is_rela: u32,
    pub has_externs: u32,
    pub text_shndx: u32,
}

/// Extracted `.nv.constant3` or `.nv.constant4` bank and optional relocation table slices.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclElfConstBankMeta {
    pub data_off: u64,
    pub data_size: u64,
    pub rel_off: u64,
    pub rel_size: u64,
    pub rel_entsize: u64,
    pub sym_off: u64,
    pub sym_size: u64,
    pub sym_entsize: u64,
    pub str_off: u64,
    pub str_size: u64,
    pub found: u32,
    pub has_relocs: u32,
    pub rel_is_rela: u32,
    pub _pad: u32,
}

/// Kernel `.text.<name>` entry returned by [`elf64_enum_kernels`].
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclElfKernelEntry {
    pub name_off: u64,
    pub name_len: u32,
    pub text_size: u32,
}

/// Result of inspecting a raw image header (ELF64 / Fatbin v1 or v2 / Wrapper).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclFatbinProbeOut {
    pub format: u32,
    pub _pad: u32,
    pub wrapper_target: u64,
    pub span_len: u64,
}

const _: () = {
    assert!(size_of::<GclShEnt>() == 16);
    assert!(align_of::<GclShEnt>() == 8);
    assert!(size_of::<GclElfIndexSummary>() == 40);
    assert!(size_of::<GclElfKernelMeta>() == 160);
    assert!(size_of::<GclElfConstBankMeta>() == 96);
    assert!(size_of::<GclElfKernelEntry>() == 16);
    assert!(size_of::<GclFatbinProbeOut>() == 24);
};

#[inline]
fn read_u16_le(bytes: &[u8], off: usize) -> Option<u16> {
    let end = off.checked_add(2)?;
    let s = bytes.get(off..end)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

#[inline]
fn read_u32_le(bytes: &[u8], off: usize) -> Option<u32> {
    let end = off.checked_add(4)?;
    let s = bytes.get(off..end)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
fn read_u64_le(bytes: &[u8], off: usize) -> Option<u64> {
    let end = off.checked_add(8)?;
    let s = bytes.get(off..end)?;
    Some(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

#[inline]
fn cstr_slice(buf: &[u8], off: usize) -> Option<&[u8]> {
    let tail = buf.get(off..)?;
    let nul = tail.iter().position(|&b| b == 0)?;
    tail.get(..nul)
}

#[derive(Copy, Clone)]
struct ElfTableView<'a> {
    elf: &'a [u8],
    shoff: usize,
    shentsize: usize,
    shnum: usize,
    shstr_off: usize,
    shstr: &'a [u8],
}

#[derive(Copy, Clone)]
struct RawShdr {
    sh_name: u32,
    sh_type: u32,
    sh_offset: u64,
    sh_size: u64,
    sh_link: u32,
    sh_info: u32,
    sh_entsize: u64,
}

impl<'a> ElfTableView<'a> {
    fn parse(elf: &'a [u8]) -> Option<Self> {
        if elf.len() < ELF64_EHDR_SIZE {
            return None;
        }
        let head = elf.get(0..6)?;
        if head[0..4] != ELF_MAGIC_BYTES || head[4] != ELFCLASS64 || head[5] != ELFDATA2LSB {
            return None;
        }
        let shoff = usize::try_from(read_u64_le(elf, 40)?).ok()?;
        let shentsize = read_u16_le(elf, 58)? as usize;
        let shnum = read_u16_le(elf, 60)? as usize;
        let shstrndx = read_u16_le(elf, 62)? as usize;
        if shoff < ELF64_EHDR_SIZE || shentsize < ELF64_SHDR_SIZE || shnum == 0 || shstrndx >= shnum
        {
            return None;
        }
        let sh_bytes = shnum.checked_mul(shentsize)?;
        if shoff.checked_add(sh_bytes)? > elf.len() {
            return None;
        }
        let shstr_hdr = shoff.checked_add(shstrndx.checked_mul(shentsize)?)?;
        let shstr_off = usize::try_from(read_u64_le(elf, shstr_hdr.checked_add(24)?)?).ok()?;
        let shstr_sz = usize::try_from(read_u64_le(elf, shstr_hdr.checked_add(32)?)?).ok()?;
        let shstr_end = shstr_off.checked_add(shstr_sz)?;
        let shstr = elf.get(shstr_off..shstr_end)?;
        Some(Self {
            elf,
            shoff,
            shentsize,
            shnum,
            shstr_off,
            shstr,
        })
    }

    #[inline]
    fn shdr(&self, idx: usize) -> Option<RawShdr> {
        if idx >= self.shnum {
            return None;
        }
        let off = self.shoff.checked_add(idx.checked_mul(self.shentsize)?)?;
        Some(RawShdr {
            sh_name: read_u32_le(self.elf, off)?,
            sh_type: read_u32_le(self.elf, off.checked_add(4)?)?,
            sh_offset: read_u64_le(self.elf, off.checked_add(24)?)?,
            sh_size: read_u64_le(self.elf, off.checked_add(32)?)?,
            sh_link: read_u32_le(self.elf, off.checked_add(40)?)?,
            sh_info: read_u32_le(self.elf, off.checked_add(44)?)?,
            sh_entsize: read_u64_le(self.elf, off.checked_add(56)?)?,
        })
    }

    #[inline]
    fn sec_name(&self, sh: &RawShdr) -> Option<&'a [u8]> {
        cstr_slice(self.shstr, sh.sh_name as usize)
    }

    #[inline]
    fn sec_bytes(&self, sh: &RawShdr) -> Option<&'a [u8]> {
        if sh.sh_type == SHT_NOBITS {
            return Some(&[]);
        }
        let off = usize::try_from(sh.sh_offset).ok()?;
        let sz = usize::try_from(sh.sh_size).ok()?;
        let end = off.checked_add(sz)?;
        self.elf.get(off..end)
    }

    fn find_section(&self, ht: &[GclShEnt], target: &[u8]) -> Option<(usize, RawShdr)> {
        if !ht.is_empty() && ht.len().is_power_of_two() {
            let mask = ht.len() - 1;
            let h = fnv1a64_cstr(target);
            let mut slot = (h as usize) & mask;
            for _ in 0..ht.len() {
                let ent = ht.get(slot)?;
                if ent.idx == 0 {
                    return None;
                }
                if ent.hash == h {
                    let i = (ent.idx - 1) as usize;
                    if let Some(sh) = self.shdr(i)
                        && self.sec_name(&sh) == Some(target)
                    {
                        return Some((i, sh));
                    }
                }
                slot = (slot + 1) & mask;
            }
            return None;
        }
        for i in 0..self.shnum {
            if let Some(sh) = self.shdr(i)
                && self.sec_name(&sh) == Some(target)
            {
                return Some((i, sh));
            }
        }
        None
    }

    fn find_symtab(&self) -> Option<(usize, RawShdr)> {
        for i in 0..self.shnum {
            if let Some(sh) = self.shdr(i)
                && sh.sh_type == SHT_SYMTAB
            {
                return Some((i, sh));
            }
        }
        None
    }
}

/// Computes the required power-of-two open-addressed hash table capacity for `shnum` sections.
#[inline]
pub const fn sh_ht_required_cap(shnum: u32) -> u32 {
    let target = shnum.saturating_mul(2).saturating_add(16);
    let mut cap = 64u32;
    while cap < target && cap < (1u32 << 24) {
        cap <<= 1;
    }
    cap
}

/// Indexes all ELF64 sections of `cubin`.
///
/// When `ht_out` is empty, validates the ELF64 header and returns `required_cap` with `ok = 1`
/// so callers can allocate the exact table size. When `ht_out.len() >= required_cap` and is a
/// power of two, populates `ht_out`, computes the `.text.*` 128-bit Bloom filter, counts
/// kernels, and records `single_text_name_off` when `text_cnt == 1`.
pub fn elf64_index_sections(cubin: &[u8], ht_out: &mut [GclShEnt]) -> Option<GclElfIndexSummary> {
    let view = ElfTableView::parse(cubin)?;
    let req_cap = sh_ht_required_cap(view.shnum as u32);
    if ht_out.is_empty() {
        return Some(GclElfIndexSummary {
            text_bloom: [0, 0],
            single_text_name_off: 0,
            text_cnt: 0,
            shnum: view.shnum as u32,
            required_cap: req_cap,
            ok: 1,
        });
    }
    if !ht_out.len().is_power_of_two() || ht_out.len() < req_cap as usize {
        return None;
    }
    for ent in ht_out.iter_mut() {
        *ent = GclShEnt::default();
    }
    let mask = ht_out.len() - 1;
    let mut text_bloom = [0u64; 2];
    let mut text_cnt = 0u32;
    let mut single_off = 0u64;

    for i in 0..view.shnum {
        let Some(sh) = view.shdr(i) else {
            continue;
        };
        let Some(nm) = view.sec_name(&sh) else {
            continue;
        };
        if nm.is_empty() {
            continue;
        }
        let h = fnv1a64_cstr(nm);
        let mut slot = (h as usize) & mask;
        for _ in 0..ht_out.len() {
            let Some(ent) = ht_out.get_mut(slot) else {
                break;
            };
            if ent.idx == 0 {
                ent.hash = h;
                ent.idx = (i as u32).saturating_add(1);
                break;
            }
            slot = (slot + 1) & mask;
        }
        if nm.len() > 6 && nm.get(0..6) == Some(b".text.") {
            if let Some(fnm) = nm.get(6..) {
                bloom_add(&mut text_bloom, fnv1a64_cstr(fnm));
                if text_cnt == 0
                    && let Some(abs_off) = view
                        .shstr_off
                        .checked_add(sh.sh_name as usize)
                        .and_then(|v| v.checked_add(6))
                {
                    single_off = abs_off as u64;
                }
                text_cnt = text_cnt.saturating_add(1);
            }
        }
    }

    Some(GclElfIndexSummary {
        text_bloom,
        single_text_name_off: if text_cnt == 1 { single_off } else { 0 },
        text_cnt,
        shnum: view.shnum as u32,
        required_cap: req_cap,
        ok: 1,
    })
}

/// Scans `.nv.info.<fn>` and optional module `.nv.info` for extra attributes not in
/// `GclElfInfoSummary`: `EIATTR_REGCOUNT` (0x2F) and `EIATTR_EXTERNS` (0x0F).
pub fn parse_nv_info_extra_attrs(
    nv_info_fn: &[u8],
    nv_info_mod: &[u8],
    symtab: &[u8],
    sym_entsize: usize,
    target_shndx: u16,
) -> (u32, bool) {
    let mut regcount = 0u32;
    let mut has_externs = false;

    // Function-scoped `.nv.info.<fn>` scan
    let mut p = 0usize;
    while let Some(hdr) = p.checked_add(4).and_then(|end| nv_info_fn.get(p..end)) {
        let fmt = hdr[0];
        let attr = hdr[1];
        let asz = u16::from_le_bytes([hdr[2], hdr[3]]);
        p = p.saturating_add(4);
        if fmt == EIFMT_SVAL {
            let Some(val_end) = p.checked_add(asz as usize) else {
                break;
            };
            if val_end > nv_info_fn.len() {
                break;
            }
            if attr == EIATTR_EXTERNS && asz > 0 {
                has_externs = true;
            } else if attr == EIATTR_REGCOUNT && asz >= 8 {
                if let Some(rc) = read_u32_le(nv_info_fn, p + 4)
                    && rc > regcount
                {
                    regcount = rc;
                }
            }
            p = val_end;
        } else if (fmt == EIFMT_BVAL || fmt == EIFMT_HVAL || fmt == EIFMT_NVAL)
            && attr == EIATTR_REGCOUNT
        {
            let rc = if fmt == EIFMT_BVAL || fmt == EIFMT_NVAL {
                (asz & 0xFF) as u32
            } else {
                asz as u32
            };
            if rc > regcount {
                regcount = rc;
            }
        }
    }

    // Module-wide `.nv.info` scan for `EIATTR_REGCOUNT` tied to `target_shndx`
    if sym_entsize >= ELF64_SYM_SIZE && !nv_info_mod.is_empty() {
        let nsyms = symtab.len() / sym_entsize;
        let mut mp = 0usize;
        while let Some(hdr) = mp.checked_add(4).and_then(|end| nv_info_mod.get(mp..end)) {
            let fmt = hdr[0];
            let attr = hdr[1];
            let asz = u16::from_le_bytes([hdr[2], hdr[3]]);
            mp = mp.saturating_add(4);
            if fmt == EIFMT_SVAL {
                let Some(val_end) = mp.checked_add(asz as usize) else {
                    break;
                };
                if val_end > nv_info_mod.len() {
                    break;
                }
                if attr == EIATTR_REGCOUNT
                    && asz >= 8
                    && let (Some(sym_idx), Some(rc)) = (
                        read_u32_le(nv_info_mod, mp),
                        read_u32_le(nv_info_mod, mp + 4),
                    )
                    && (sym_idx as usize) < nsyms
                    && let Some(soff) = (sym_idx as usize).checked_mul(sym_entsize)
                    && let (Some(&st_info), Some(st_shndx)) =
                        (symtab.get(soff + 4), read_u16_le(symtab, soff + 6))
                    && st_shndx == target_shndx
                    && (st_info & 0x0F) == STT_FUNC
                    && rc > regcount
                {
                    regcount = rc;
                }
                mp = val_end;
            }
        }
    }

    (regcount, has_externs)
}

#[inline]
fn build_prefixed_name<'a>(
    buf: &'a mut [u8; MAX_SEC_NAME_BUF],
    prefix: &[u8],
    name: &[u8],
) -> Option<&'a [u8]> {
    let total = prefix.len().checked_add(name.len())?;
    if total > buf.len() {
        return None;
    }
    buf.get_mut(..prefix.len())?.copy_from_slice(prefix);
    buf.get_mut(prefix.len()..total)?.copy_from_slice(name);
    buf.get(..total)
}

/// Extracts complete kernel metadata (code, CB2, shared/local mem, `.nv.info*` EIATTRs,
/// kernel parameters, register count, barriers, externs, and optional `.rel`/`.rela.text`
/// relocation slices) in a single bounds-checked `no_std` pass.
pub fn elf64_extract_kernel_meta(
    cubin: &[u8],
    sh_ht: &[GclShEnt],
    name: &[u8],
    out_params: &mut [GclKernelParam],
) -> Option<GclElfKernelMeta> {
    if name.is_empty() {
        return None;
    }
    let view = ElfTableView::parse(cubin)?;
    let mut nbuf = [0u8; MAX_SEC_NAME_BUF];

    let tname = build_prefixed_name(&mut nbuf, b".text.", name)?;
    let (ti, tsh) = view.find_section(sh_ht, tname)?;
    let _ = view.sec_bytes(&tsh)?;

    let mut meta = GclElfKernelMeta {
        text_off: tsh.sh_offset,
        text_size: tsh.sh_size,
        regs: tsh.sh_info >> 24,
        param_cbank_off: 0x160,
        barriers: 1,
        text_shndx: ti as u32,
        ..GclElfKernelMeta::default()
    };

    if let Some(sname) = build_prefixed_name(&mut nbuf, b".nv.shared.", name)
        && let Some((_, ssh)) = view.find_section(sh_ht, sname)
    {
        meta.shmem = ssh.sh_size as u32;
    }
    if let Some(lname) = build_prefixed_name(&mut nbuf, b".nv.local.", name)
        && let Some((_, lsh)) = view.find_section(sh_ht, lname)
    {
        meta.local_sz = lsh.sh_size as u32;
    }
    if let Some(c2name) = build_prefixed_name(&mut nbuf, b".nv.constant2.", name)
        && let Some((_, c2sh)) = view.find_section(sh_ht, c2name)
        && view.sec_bytes(&c2sh).is_some()
    {
        meta.c2_off = c2sh.sh_offset;
        meta.c2_size = c2sh.sh_size;
    }

    let mut ei_sum = GclElfInfoSummary {
        barriers: 1,
        ..GclElfInfoSummary::default()
    };
    let mut nv_info_fn_bytes: &[u8] = &[];
    let mut has_fn_info = false;
    if let Some(iname) = build_prefixed_name(&mut nbuf, b".nv.info.", name)
        && let Some((_, ish)) = view.find_section(sh_ht, iname)
        && let Some(ibytes) = view.sec_bytes(&ish)
    {
        has_fn_info = true;
        nv_info_fn_bytes = ibytes;
        ei_sum = parse_nv_info_fn(ibytes, meta.local_sz, out_params);
        meta.param_cbank_off = parse_nv_info_param_cbank_off(ibytes);
    }

    let mut nv_info_mod_bytes: &[u8] = &[];
    let mut symtab_bytes: &[u8] = &[];
    let mut sym_entsize = 0usize;
    if let Some((_, msh)) = view.find_section(sh_ht, b".nv.info")
        && let Some((_, symsh)) = view.find_symtab()
        && let (Some(mbytes), Some(sbytes)) = (view.sec_bytes(&msh), view.sec_bytes(&symsh))
    {
        let esz = usize::try_from(symsh.sh_entsize).unwrap_or(0);
        if esz >= ELF64_SYM_SIZE {
            nv_info_mod_bytes = mbytes;
            symtab_bytes = sbytes;
            sym_entsize = esz;
            apply_nv_info_mod(mbytes, sbytes, esz, ti as u16, meta.local_sz, &mut ei_sum);
        }
    }

    let (attr_regs, has_externs) = parse_nv_info_extra_attrs(
        nv_info_fn_bytes,
        nv_info_mod_bytes,
        symtab_bytes,
        sym_entsize,
        ti as u16,
    );
    if meta.regs == 0 && attr_regs > 0 {
        meta.regs = attr_regs;
    }
    meta.has_externs = u32::from(has_externs);
    meta.nparams = ei_sum.nparams;
    meta.param_bytes = ei_sum.param_bytes;
    meta.barriers = if ei_sum.barriers != 0 {
        ei_sum.barriers
    } else {
        1
    };
    meta.frame_sz = ei_sum.frame_sz;
    meta.stack_sz = ei_sum.stack_sz;
    meta.max_stack_sz = ei_sum.max_stack_sz;
    meta.crs_sz = ei_sum.crs_sz;
    meta.lmem_bytes = ei_sum.lmem_bytes;
    if !has_fn_info && meta.local_sz > 0 && meta.lmem_bytes == 0 {
        meta.lmem_bytes = compute_lmem_bytes(meta.local_sz, 0, 0, 0, 0);
    }

    // Optional `.rel.text.<name>` / `.rela.text.<name>`
    let rel_found = build_prefixed_name(&mut nbuf, b".rel.text.", name)
        .and_then(|rn| view.find_section(sh_ht, rn))
        .map(|(_, sh)| (sh, 0u32))
        .or_else(|| {
            build_prefixed_name(&mut nbuf, b".rela.text.", name)
                .and_then(|rn| view.find_section(sh_ht, rn))
                .map(|(_, sh)| (sh, 1u32))
        });

    if let Some((rsh, is_rela)) = rel_found
        && rsh.sh_size > 0
        && view.sec_bytes(&rsh).is_some()
        && let Some(symsh) = view.shdr(rsh.sh_link as usize)
        && usize::try_from(symsh.sh_entsize).unwrap_or(0) >= ELF64_SYM_SIZE
        && view.sec_bytes(&symsh).is_some()
        && let Some(strsh) = view.shdr(symsh.sh_link as usize)
        && view.sec_bytes(&strsh).is_some()
    {
        meta.has_relocs = 1;
        meta.rel_is_rela = is_rela;
        meta.rel_off = rsh.sh_offset;
        meta.rel_size = rsh.sh_size;
        meta.rel_entsize = rsh.sh_entsize;
        meta.rel_sym_off = symsh.sh_offset;
        meta.rel_sym_size = symsh.sh_size;
        meta.rel_sym_entsize = symsh.sh_entsize;
        meta.rel_str_off = strsh.sh_offset;
        meta.rel_str_size = strsh.sh_size;
    }

    Some(meta)
}

/// Extracts `.nv.constant3` (`bank_id == 3`) or `.nv.constant4` (`bank_id == 4`)
/// and optional `.rel.nv.constant4` / `.rela.nv.constant4` relocation metadata.
pub fn elf64_extract_const_bank(
    cubin: &[u8],
    sh_ht: &[GclShEnt],
    bank_id: u32,
) -> GclElfConstBankMeta {
    let mut out = GclElfConstBankMeta::default();
    let Some(view) = ElfTableView::parse(cubin) else {
        return out;
    };
    let sec_name: &[u8] = match bank_id {
        3 => b".nv.constant3",
        4 => b".nv.constant4",
        _ => return out,
    };
    let Some((_, csh)) = view.find_section(sh_ht, sec_name) else {
        return out;
    };
    if csh.sh_size == 0 || csh.sh_size > MAX_CB_BYTES || view.sec_bytes(&csh).is_none() {
        return out;
    }
    out.found = 1;
    out.data_off = csh.sh_offset;
    out.data_size = csh.sh_size;

    if bank_id == 4 {
        let rel_found = view
            .find_section(sh_ht, b".rel.nv.constant4")
            .map(|(_, sh)| (sh, 0u32))
            .or_else(|| {
                view.find_section(sh_ht, b".rela.nv.constant4")
                    .map(|(_, sh)| (sh, 1u32))
            });
        if let Some((rsh, is_rela)) = rel_found
            && rsh.sh_size > 0
            && view.sec_bytes(&rsh).is_some()
            && let Some(symsh) = view.shdr(rsh.sh_link as usize)
            && usize::try_from(symsh.sh_entsize).unwrap_or(0) >= ELF64_SYM_SIZE
            && view.sec_bytes(&symsh).is_some()
            && let Some(strsh) = view.shdr(symsh.sh_link as usize)
            && view.sec_bytes(&strsh).is_some()
        {
            out.has_relocs = 1;
            out.rel_is_rela = is_rela;
            out.rel_off = rsh.sh_offset;
            out.rel_size = rsh.sh_size;
            out.rel_entsize = rsh.sh_entsize;
            out.sym_off = symsh.sh_offset;
            out.sym_size = symsh.sh_size;
            out.sym_entsize = symsh.sh_entsize;
            out.str_off = strsh.sh_offset;
            out.str_size = strsh.sh_size;
        }
    }
    out
}

/// Enumerates `.text.<name>` kernel sections starting from section index `start_sec`.
///
/// Writes up to `out.len()` entries with `name_off` pointing to the NUL-terminated kernel
/// name inside `cubin` (immediately after `.text.`) and advances `*next_sec` so callers can
/// paginate arbitrarily large cubins without dynamic allocation.
pub fn elf64_enum_kernels(
    cubin: &[u8],
    start_sec: u32,
    skip_empty_text: bool,
    out: &mut [GclElfKernelEntry],
    next_sec: &mut u32,
) -> usize {
    let Some(view) = ElfTableView::parse(cubin) else {
        *next_sec = u32::MAX;
        return 0;
    };
    let mut written = 0usize;
    let mut i = start_sec as usize;
    while i < view.shnum && written < out.len() {
        if let Some(sh) = view.shdr(i)
            && (!skip_empty_text || sh.sh_size > 0)
            && let Some(nm) = view.sec_name(&sh)
            && nm.len() > 6
            && nm.get(0..6) == Some(b".text.")
            && let Some(abs_off) = view
                .shstr_off
                .checked_add(sh.sh_name as usize)
                .and_then(|v| v.checked_add(6))
        {
            if let Some(dst) = out.get_mut(written) {
                *dst = GclElfKernelEntry {
                    name_off: abs_off as u64,
                    name_len: (nm.len() - 6) as u32,
                    text_size: sh.sh_size.min(u32::MAX as u64) as u32,
                };
                written += 1;
            }
        }
        i += 1;
    }
    *next_sec = if i < view.shnum { i as u32 } else { u32::MAX };
    written
}

/// Inspects a 16-byte container header for ELF64 / Fatbin v1 or v2 / `__fatBinC_Wrapper_t`.
pub fn fatbin_probe_container(hdr16: &[u8]) -> GclFatbinProbeOut {
    let fmt = detect_fatbin_format(hdr16);
    match fmt {
        FATBIN_FORMAT_ELF => GclFatbinProbeOut {
            format: FATBIN_FORMAT_ELF,
            _pad: 0,
            wrapper_target: 0,
            span_len: 0,
        },
        FATBIN_FORMAT_WRAPPER => GclFatbinProbeOut {
            format: FATBIN_FORMAT_WRAPPER,
            _pad: 0,
            wrapper_target: read_wrapper_target_ptr(hdr16).unwrap_or(0),
            span_len: 0,
        },
        FATBIN_FORMAT_FATBIN => GclFatbinProbeOut {
            format: FATBIN_FORMAT_FATBIN,
            _pad: 0,
            wrapper_target: 0,
            span_len: fatbin_span_len(hdr16).unwrap_or(0) as u64,
        },
        _ => GclFatbinProbeOut {
            format: FATBIN_FORMAT_UNKNOWN,
            _pad: 0,
            wrapper_target: 0,
            span_len: 0,
        },
    }
}

/// Parses Fatbin v1 or v2 container header and selects the best ELF/CUBIN record for `max_arch`.
///
/// Supports both Fatbin v1 (`header_size >= 16`) and Fatbin v2 (`version == 2`, `header_size >= 16`),
/// choosing the highest SM architecture with `arch <= max_arch`. When `lazy_only` is true, requires
/// an uncompressed size `>= 1 MiB` and a compressed payload (no raw `\x7fELF` prefix).
pub fn fatbin_select_cubin_v1v2(
    fb: &[u8],
    max_arch: u32,
    lazy_only: bool,
) -> Option<FatbinRecordInfo> {
    if fb.len() < FATBIN_HDR_MIN_SIZE {
        return None;
    }
    let magic = read_u32_le(fb, 0)?;
    if magic != FATBIN_MAGIC {
        return None;
    }
    let _version = read_u16_le(fb, 4)?;
    let header_size = read_u16_le(fb, 6)? as usize;
    let fat_size = usize::try_from(read_u64_le(fb, 8)?).ok()?;
    if header_size < FATBIN_HDR_MIN_SIZE {
        return None;
    }
    let end = header_size.checked_add(fat_size)?;
    if end > fb.len() {
        return None;
    }

    let mut cur = header_size;
    let mut best: Option<FatbinRecordInfo> = None;
    let mut best_sm = 0u32;

    while let Some(min_end) = cur.checked_add(FATBIN_REC_HDR_MIN_SIZE) {
        if min_end > end {
            break;
        }
        let kind = read_u16_le(fb, cur)?;
        let ehsz = read_u32_le(fb, cur.checked_add(4)?)?;
        if (ehsz as usize) < FATBIN_REC_HDR_MIN_SIZE {
            break;
        }
        let payload_size = read_u64_le(fb, cur.checked_add(8)?)?;
        let psz = match usize::try_from(payload_size) {
            Ok(v) => v,
            Err(_) => break,
        };
        let payload_off = match cur.checked_add(ehsz as usize) {
            Some(v) => v,
            None => break,
        };
        let rec_end = match payload_off.checked_add(psz) {
            Some(v) if v <= end => v,
            _ => break,
        };
        let compressed_size = read_u32_le(fb, cur.checked_add(16)?)?;
        let arch = read_u32_le(fb, cur.checked_add(28)?)?;
        let uncompressed_size = read_u64_le(fb, cur.checked_add(56)?)?;
        let payload = fb.get(payload_off..rec_end)?;
        let has_elf_magic = u8::from(payload.get(0..4) == Some(&ELF_MAGIC_BYTES));
        let is_zstd = payload.get(0..4) == Some(&[0x28, 0xB5, 0x2F, 0xFD]);
        let compression = if has_elf_magic != 0 || (uncompressed_size == 0 && !is_zstd) {
            FATBIN_COMP_NONE
        } else if is_zstd {
            FATBIN_COMP_ZSTD
        } else {
            FATBIN_COMP_LZ4
        };

        if kind == FATBIN_KIND_ELF
            && payload_size >= FATBIN_REC_HDR_MIN_SIZE as u64
            && arch <= max_arch
            && arch >= best_sm
        {
            best_sm = arch;
            best = Some(FatbinRecordInfo {
                payload_offset: payload_off as u64,
                payload_size,
                uncompressed_size,
                header_size: ehsz,
                compressed_size,
                arch,
                kind,
                compression,
                has_elf_magic,
            });
        }
        cur = rec_end;
    }

    let rec = best?;
    if lazy_only && (rec.uncompressed_size < LAZY_FATBIN_MIN_UNCOMP || rec.has_elf_magic != 0) {
        return None;
    }
    Some(rec)
}

/// Decompresses an LZ4-compressed CUBIN payload into `dst` (retrying with `comp_sz` if trailing
/// padding exists in the fatbin record) and validates the `\x7fELF` magic.
pub fn fatbin_decompress_lz4_elf(payload: &[u8], comp_sz: usize, dst: &mut [u8]) -> bool {
    if dst.len() < 4 || payload.is_empty() {
        return false;
    }
    if decompress_block(payload, dst) == 0 && dst.get(0..4) == Some(&ELF_MAGIC_BYTES) {
        return true;
    }
    if comp_sz > 0
        && comp_sz < payload.len()
        && let Some(trimmed) = payload.get(..comp_sz)
        && decompress_block(trimmed, dst) == 0
        && dst.get(0..4) == Some(&ELF_MAGIC_BYTES)
    {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elf_info::{EIATTR_CRS_STACK_SIZE, EIATTR_MAX_STACK_SIZE, EIATTR_NUM_BARRIERS};

    fn push_sval(buf: &mut Vec<u8>, attr: u8, payload: &[u8]) {
        buf.push(EIFMT_SVAL);
        buf.push(attr);
        buf.extend_from_slice(&(payload.len() as u16).to_le_bytes());
        buf.extend_from_slice(payload);
    }

    fn make_synthetic_cubin() -> Vec<u8> {
        let mut shstr = vec![0u8];
        let mut add_str = |s: &[u8]| -> u32 {
            let off = shstr.len() as u32;
            shstr.extend_from_slice(s);
            shstr.push(0);
            off
        };

        let nm_text = add_str(b".text.matmul_q4");
        let nm_shared = add_str(b".nv.shared.matmul_q4");
        let nm_local = add_str(b".nv.local.matmul_q4");
        let nm_c2 = add_str(b".nv.constant2.matmul_q4");
        let nm_info_fn = add_str(b".nv.info.matmul_q4");
        let nm_info_mod = add_str(b".nv.info");
        let nm_c3 = add_str(b".nv.constant3");
        let nm_c4 = add_str(b".nv.constant4");
        let nm_rel_c4 = add_str(b".rel.nv.constant4");
        let nm_rela_text = add_str(b".rela.text.matmul_q4");
        let nm_symtab = add_str(b".symtab");
        let nm_strtab = add_str(b".strtab");
        let nm_shstr = add_str(b".shstrtab");

        let text_data = vec![0x11u8; 128];
        let c2_data = vec![0x22u8; 32];
        let c3_data = vec![0x33u8; 64];
        let c4_data = vec![0x44u8; 48];
        let rel_c4_data = vec![0u8; 16];
        let rela_text_data = vec![0u8; 24];
        let strtab_data = b"\0matmul_q4\0g_weights\0".to_vec();

        // Symtab: entry 0 = null, entry 1 = STT_FUNC in section 1 (.text.matmul_q4)
        let mut symtab_data = vec![0u8; 48];
        symtab_data[24..28].copy_from_slice(&1u32.to_le_bytes()); // st_name = "matmul_q4"
        symtab_data[28] = 0x12; // STB_GLOBAL | STT_FUNC
        symtab_data[30..32].copy_from_slice(&1u16.to_le_bytes()); // st_shndx = 1

        // .nv.info.matmul_q4: kparam_info (0x17), param_cbank (0x0A), externs (0x0F), barriers (0x4C)
        let mut info_fn = Vec::new();
        let mut cboff = [0u8; 8];
        cboff[4..6].copy_from_slice(&0x180u16.to_le_bytes());
        push_sval(&mut info_fn, EIATTR_PARAM_CBANK_ATTR, &cboff);
        let mut kp0 = [0u8; 12];
        kp0[4..6].copy_from_slice(&0u16.to_le_bytes());
        kp0[6..8].copy_from_slice(&0u16.to_le_bytes());
        kp0[8..12].copy_from_slice(&(8u32 << 18).to_le_bytes());
        push_sval(&mut info_fn, EIATTR_KPARAM_INFO, &kp0);
        let mut kp1 = [0u8; 12];
        kp1[4..6].copy_from_slice(&1u16.to_le_bytes());
        kp1[6..8].copy_from_slice(&8u16.to_le_bytes());
        kp1[8..12].copy_from_slice(&(4u32 << 18).to_le_bytes());
        push_sval(&mut info_fn, EIATTR_KPARAM_INFO, &kp1);
        push_sval(&mut info_fn, EIATTR_EXTERNS, &[1, 0, 0, 0]);
        info_fn.extend_from_slice(&[EIFMT_BVAL, EIATTR_NUM_BARRIERS, 3, 0]);

        // .nv.info (module): EIATTR_MAX_STACK_SIZE + EIATTR_CRS_STACK_SIZE + EIATTR_REGCOUNT for sym 1
        let mut info_mod = Vec::new();
        for (attr, val) in [
            (EIATTR_MAX_STACK_SIZE, 128u32),
            (EIATTR_CRS_STACK_SIZE, 16u32),
            (EIATTR_REGCOUNT, 72u32),
        ] {
            let mut pl = [0u8; 8];
            pl[0..4].copy_from_slice(&1u32.to_le_bytes());
            pl[4..8].copy_from_slice(&val.to_le_bytes());
            push_sval(&mut info_mod, attr, &pl);
        }

        // Assemble ELF64 image
        let mut img = vec![0u8; ELF64_EHDR_SIZE];
        let mut append = |bytes: &[u8]| -> (u64, u64) {
            let off = img.len() as u64;
            img.extend_from_slice(bytes);
            (off, bytes.len() as u64)
        };

        let (off_text, sz_text) = append(&text_data);
        let (off_c2, sz_c2) = append(&c2_data);
        let (off_ifn, sz_ifn) = append(&info_fn);
        let (off_imod, sz_imod) = append(&info_mod);
        let (off_c3, sz_c3) = append(&c3_data);
        let (off_c4, sz_c4) = append(&c4_data);
        let (off_rc4, sz_rc4) = append(&rel_c4_data);
        let (off_rtxt, sz_rtxt) = append(&rela_text_data);
        let (off_sym, sz_sym) = append(&symtab_data);
        let (off_str, sz_str) = append(&strtab_data);
        let (off_shstr, sz_shstr) = append(&shstr);

        let shoff = img.len() as u64;
        // Sections: 0=null, 1=.text, 2=.nv.shared, 3=.nv.local, 4=.nv.constant2, 5=.nv.info.fn,
        // 6=.nv.info, 7=.nv.constant3, 8=.nv.constant4, 9=.rel.nv.constant4,
        // 10=.rela.text.fn, 11=.symtab, 12=.strtab, 13=.shstrtab
        let shdrs: [(u32, u32, u64, u64, u32, u32, u64); 14] = [
            (0, 0, 0, 0, 0, 0, 0),
            (nm_text, 1, off_text, sz_text, 0, 0, 0), // sh_info=0 -> falls back to EIATTR_REGCOUNT=72!
            (nm_shared, SHT_NOBITS, 0, 4096, 0, 0, 0),
            (nm_local, SHT_NOBITS, 0, 64, 0, 0, 0),
            (nm_c2, 1, off_c2, sz_c2, 0, 0, 0),
            (nm_info_fn, 1, off_ifn, sz_ifn, 0, 0, 0),
            (nm_info_mod, 1, off_imod, sz_imod, 0, 0, 0),
            (nm_c3, 1, off_c3, sz_c3, 0, 0, 0),
            (nm_c4, 1, off_c4, sz_c4, 0, 0, 0),
            (nm_rel_c4, 9, off_rc4, sz_rc4, 11, 8, 16),
            (nm_rela_text, 4, off_rtxt, sz_rtxt, 11, 1, 24),
            (nm_symtab, SHT_SYMTAB, off_sym, sz_sym, 12, 1, 24),
            (nm_strtab, 3, off_str, sz_str, 0, 0, 0),
            (nm_shstr, 3, off_shstr, sz_shstr, 0, 0, 0),
        ];

        for &(nm, ty, off, sz, link, info, entsz) in &shdrs {
            let mut sh = [0u8; ELF64_SHDR_SIZE];
            sh[0..4].copy_from_slice(&nm.to_le_bytes());
            sh[4..8].copy_from_slice(&ty.to_le_bytes());
            sh[24..32].copy_from_slice(&off.to_le_bytes());
            sh[32..40].copy_from_slice(&sz.to_le_bytes());
            sh[40..44].copy_from_slice(&link.to_le_bytes());
            sh[44..48].copy_from_slice(&info.to_le_bytes());
            sh[56..64].copy_from_slice(&entsz.to_le_bytes());
            img.extend_from_slice(&sh);
        }

        img[0..4].copy_from_slice(&ELF_MAGIC_BYTES);
        img[4] = ELFCLASS64;
        img[5] = ELFDATA2LSB;
        img[40..48].copy_from_slice(&shoff.to_le_bytes());
        img[52..54].copy_from_slice(&(ELF64_EHDR_SIZE as u16).to_le_bytes());
        img[58..60].copy_from_slice(&(ELF64_SHDR_SIZE as u16).to_le_bytes());
        img[60..62].copy_from_slice(&(shdrs.len() as u16).to_le_bytes());
        img[62..64].copy_from_slice(&13u16.to_le_bytes());
        img
    }

    #[test]
    fn elf_index_extract_kernel_const_and_enum() {
        let cubin = make_synthetic_cubin();

        // 1. Probe capacity first, then build hash table
        let probe = elf64_index_sections(&cubin, &mut []).expect("probe ok");
        assert_eq!(probe.ok, 1);
        assert_eq!(probe.shnum, 14);
        assert!(probe.required_cap >= 64 && probe.required_cap.is_power_of_two());

        let mut ht = vec![GclShEnt::default(); probe.required_cap as usize];
        let idx = elf64_index_sections(&cubin, &mut ht).expect("index ok");
        assert_eq!(idx.text_cnt, 1);
        assert!(idx.single_text_name_off != 0);
        let single_name = cstr_slice(&cubin, idx.single_text_name_off as usize).unwrap();
        assert_eq!(single_name, b"matmul_q4");

        // 2. Extract kernel metadata using hash table
        let mut params = [GclKernelParam::default(); 8];
        let km = elf64_extract_kernel_meta(&cubin, &ht, b"matmul_q4", &mut params)
            .expect("kernel extracted");
        assert_eq!(km.text_size, 128);
        assert_eq!(km.c2_size, 32);
        assert_eq!(km.shmem, 4096);
        assert_eq!(km.local_sz, 64);
        assert_eq!(km.max_stack_sz, 128);
        assert_eq!(km.crs_sz, 16);
        assert_eq!(km.lmem_bytes, 224); // (64 + 128 + 16) = 208 -> align32 = 224
        assert_eq!(km.regs, 72); // decoded from module EIATTR_REGCOUNT
        assert_eq!(km.barriers, 3);
        assert_eq!(km.param_cbank_off, 0x180);
        assert_eq!(km.nparams, 2);
        assert_eq!(km.param_bytes, 12);
        assert_eq!(km.has_externs, 1);
        assert_eq!(km.has_relocs, 1);
        assert_eq!(km.rel_is_rela, 1);
        assert_eq!(km.rel_size, 24);
        assert_eq!(params[0], GclKernelParam { ord: 0, off: 0, sz: 8 });
        assert_eq!(params[1], GclKernelParam { ord: 1, off: 8, sz: 4 });

        // Missing kernel returns None
        assert!(elf64_extract_kernel_meta(&cubin, &ht, b"does_not_exist", &mut params).is_none());

        // 3. Constant banks 3 & 4
        let cb3 = elf64_extract_const_bank(&cubin, &ht, 3);
        assert_eq!(cb3.found, 1);
        assert_eq!(cb3.data_size, 64);
        assert_eq!(cb3.has_relocs, 0);

        let cb4 = elf64_extract_const_bank(&cubin, &ht, 4);
        assert_eq!(cb4.found, 1);
        assert_eq!(cb4.data_size, 48);
        assert_eq!(cb4.has_relocs, 1);
        assert_eq!(cb4.rel_is_rela, 0);
        assert_eq!(cb4.rel_size, 16);
        assert_eq!(cb4.sym_size, 48);

        assert_eq!(elf64_extract_const_bank(&cubin, &ht, 9).found, 0);

        // 4. Kernel enumeration
        let mut ents = [GclElfKernelEntry::default(); 4];
        let mut next_sec = 0u32;
        let cnt = elf64_enum_kernels(&cubin, 0, true, &mut ents, &mut next_sec);
        assert_eq!(cnt, 1);
        assert_eq!(next_sec, u32::MAX);
        assert_eq!(ents[0].name_len, 9);
        assert_eq!(ents[0].text_size, 128);
        assert_eq!(
            cstr_slice(&cubin, ents[0].name_off as usize).unwrap(),
            b"matmul_q4"
        );
    }

    #[test]
    fn fatbin_v1_v2_probe_select_and_lz4_elf_verify() {
        let mut raw_elf = vec![0u8; 80];
        raw_elf[0..4].copy_from_slice(&ELF_MAGIC_BYTES);

        // Construct an LZ4 block encoding `\x7fELF` + 60 zero bytes (literal token 4, then 60-byte literal)
        let mut lz4_src = Vec::new();
        // Token: 64 literals -> high nibble 15 + extra byte (64 - 15 = 49)
        lz4_src.push(0xF0);
        lz4_src.push(49);
        lz4_src.extend_from_slice(&ELF_MAGIC_BYTES);
        lz4_src.extend_from_slice(&[0u8; 60]);
        let comp_len = lz4_src.len();
        // Add 8 bytes of fatbin alignment padding to verify comp_sz fallback
        let mut lz4_padded = lz4_src.clone();
        lz4_padded.extend_from_slice(&[0u8; 8]);
        if lz4_padded.len() < 64 {
            lz4_padded.resize(64, 0);
        }

        let mut dst = [0u8; 64];
        assert!(fatbin_decompress_lz4_elf(&lz4_padded, comp_len, &mut dst));
        assert_eq!(&dst[0..4], &ELF_MAGIC_BYTES);

        // Build Fatbin v2 header with sm_75 raw ELF and sm_86 LZ4 cubin
        let mut body = Vec::new();
        for (arch, comp_sz, uncomp, pay) in [
            (75u32, 0u32, 0u64, raw_elf.as_slice()),
            (86u32, comp_len as u32, 64u64, lz4_padded.as_slice()),
        ] {
            let mut rh = [0u8; 64];
            rh[0..2].copy_from_slice(&FATBIN_KIND_ELF.to_le_bytes());
            rh[4..8].copy_from_slice(&64u32.to_le_bytes());
            rh[8..16].copy_from_slice(&(pay.len() as u64).to_le_bytes());
            rh[16..20].copy_from_slice(&comp_sz.to_le_bytes());
            rh[28..32].copy_from_slice(&arch.to_le_bytes());
            rh[56..64].copy_from_slice(&uncomp.to_le_bytes());
            body.extend_from_slice(&rh);
            body.extend_from_slice(pay);
        }
        let mut fb = Vec::new();
        fb.extend_from_slice(&FATBIN_MAGIC.to_le_bytes());
        fb.extend_from_slice(&2u16.to_le_bytes()); // v2
        fb.extend_from_slice(&16u16.to_le_bytes());
        fb.extend_from_slice(&(body.len() as u64).to_le_bytes());
        fb.extend_from_slice(&body);

        let pr = fatbin_probe_container(&fb[..16]);
        assert_eq!(pr.format, FATBIN_FORMAT_FATBIN);
        assert_eq!(pr.span_len as usize, fb.len());

        let rec86 = fatbin_select_cubin_v1v2(&fb, 86, false).expect("sm_86 selected");
        assert_eq!(rec86.arch, 86);
        assert_eq!(rec86.compression, FATBIN_COMP_LZ4);

        let rec75 = fatbin_select_cubin_v1v2(&fb, 80, false).expect("sm_75 fallback");
        assert_eq!(rec75.arch, 75);
        assert_eq!(rec75.compression, FATBIN_COMP_NONE);

        // Not >= 1 MiB so lazy_only returns None
        assert!(fatbin_select_cubin_v1v2(&fb, 86, true).is_none());
    }

    #[test]
    fn fatbin_wrapper_zstd_lazy_and_multi_arch_selection() {
        // Wrapper detection
        let mut wrap = [0u8; 16];
        wrap[0..4].copy_from_slice(&0x4662_43B1u32.to_le_bytes());
        wrap[8..16].copy_from_slice(&0x0000_7FF7_CAFE_BABEu64.to_le_bytes());
        let wp = fatbin_probe_container(&wrap);
        assert_eq!(wp.format, FATBIN_FORMAT_WRAPPER);
        assert_eq!(wp.wrapper_target, 0x0000_7FF7_CAFE_BABE);

        // Multi-arch Pascal..Blackwell fatbin with 2 MiB Zstd record at sm_86
        let mut zstd_pay = vec![0x55u8; 96];
        zstd_pay[0..4].copy_from_slice(&[0x28, 0xB5, 0x2F, 0xFD]);
        let mut raw_elf = vec![0u8; 80];
        raw_elf[0..4].copy_from_slice(&ELF_MAGIC_BYTES);

        let mut body = Vec::new();
        for (arch, uncomp, pay) in [
            (61u32, 0u64, raw_elf.as_slice()),
            (75u32, 0u64, raw_elf.as_slice()),
            (86u32, 2u64 << 20, zstd_pay.as_slice()),
            (89u32, 0u64, raw_elf.as_slice()),
            (90u32, 0u64, raw_elf.as_slice()),
            (120u32, 0u64, raw_elf.as_slice()),
        ] {
            let mut rh = [0u8; 64];
            rh[0..2].copy_from_slice(&FATBIN_KIND_ELF.to_le_bytes());
            rh[4..8].copy_from_slice(&64u32.to_le_bytes());
            rh[8..16].copy_from_slice(&(pay.len() as u64).to_le_bytes());
            rh[16..20].copy_from_slice(&(pay.len() as u32).to_le_bytes());
            rh[28..32].copy_from_slice(&arch.to_le_bytes());
            rh[56..64].copy_from_slice(&uncomp.to_le_bytes());
            body.extend_from_slice(&rh);
            body.extend_from_slice(pay);
        }
        let mut fb = Vec::new();
        fb.extend_from_slice(&FATBIN_MAGIC.to_le_bytes());
        fb.extend_from_slice(&1u16.to_le_bytes());
        fb.extend_from_slice(&16u16.to_le_bytes());
        fb.extend_from_slice(&(body.len() as u64).to_le_bytes());
        fb.extend_from_slice(&body);

        // Lazy probe picks sm_86 Zstd 2 MiB cubin
        let lazy = fatbin_select_cubin_v1v2(&fb, 86, true).expect("lazy sm_86");
        assert_eq!(lazy.arch, 86);
        assert_eq!(lazy.compression, FATBIN_COMP_ZSTD);
        assert_eq!(lazy.uncompressed_size, 2u64 << 20);

        // Blackwell sm_120 picks sm_120, Ada picks sm_89, Pascal picks sm_61
        assert_eq!(fatbin_select_cubin_v1v2(&fb, 120, false).unwrap().arch, 120);
        assert_eq!(fatbin_select_cubin_v1v2(&fb, 89, false).unwrap().arch, 89);
        assert_eq!(fatbin_select_cubin_v1v2(&fb, 61, false).unwrap().arch, 61);
        assert!(fatbin_select_cubin_v1v2(&fb, 52, false).is_none());
    }

    #[test]
    fn corrupt_elf_and_enum_pagination_never_panic() {
        assert!(elf64_index_sections(&[], &mut []).is_none());
        assert!(elf64_index_sections(&[0x7f, b'E', b'L', b'F'], &mut []).is_none());
        let mut params = [GclKernelParam::default(); 4];
        assert!(elf64_extract_kernel_meta(&[], &[], b"k", &mut params).is_none());
        assert_eq!(elf64_extract_const_bank(&[], &[], 3).found, 0);

        // Function-level EIATTR_REGCOUNT BVAL/HVAL/SVAL parsing
        let fn_info = [
            EIFMT_BVAL, EIATTR_REGCOUNT, 48, 0,
            EIFMT_HVAL, EIATTR_REGCOUNT, 96, 0,
        ];
        let (rc, ext) = parse_nv_info_extra_attrs(&fn_info, &[], &[], 0, 1);
        assert_eq!(rc, 96);
        assert!(!ext);

        // Truncated LZ4 / wrong magic rejected
        let mut dst = [0u8; 16];
        assert!(!fatbin_decompress_lz4_elf(&[0x40, b'N', b'O', b'P', b'E'], 5, &mut dst));
        assert!(!fatbin_decompress_lz4_elf(&[], 0, &mut dst));
    }
}
