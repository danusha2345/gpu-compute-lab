//! Pure `no_std` parser for CUDA cubin `.nv.info.<fn>` and module `.nv.info` EIATTR records.
//!
//! Matches `gcl_nvcuda.c` `cuModuleGetFunction` EIATTR parsing byte-for-byte with safe
//! bounds-checked little-endian decoding, zero heap allocation, and zero panics.

pub const EIFMT_NVAL: u8 = 1;
pub const EIFMT_BVAL: u8 = 2;
pub const EIFMT_HVAL: u8 = 3;
pub const EIFMT_SVAL: u8 = 4;

pub const EIATTR_FRAME_SIZE: u8 = 0x11;
pub const EIATTR_MIN_STACK_SIZE: u8 = 0x12;
pub const EIATTR_PARAM_CBANK_OFF: u8 = 0x0A;
pub const EIATTR_PARAM_CBANK: u8 = 0x17;
pub const EIATTR_CBANK_PARAM_SIZE: u8 = 0x19;
pub const EIATTR_KPARAM_INFO_V2: u8 = 0x45;
pub const EIATTR_CRS_STACK_SIZE: u8 = 0x1E;
pub const EIATTR_MAX_STACK_SIZE: u8 = 0x23;
pub const EIATTR_NUM_BARRIERS: u8 = 0x4C;

pub const GCL_MAX_KPARAMS: usize = 256;
pub const GCL_LMEM_CAP: u64 = 0x00ff_fda0;
pub const ELF64_SYM_SIZE: usize = 24;
pub const ELF64_EHDR_SIZE: usize = 64;
pub const ELF64_SHDR_SIZE: usize = 64;
pub const ELF64_PHDR_SIZE: usize = 56;
pub const ELF64_EXTENT_CAP: usize = 256 << 20;
pub const SHT_NOBITS: u32 = 8;
pub const R_CUDA_64: u32 = 2;
const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];
const ELFCLASS64: u8 = 2;
const ELFDATA2LSB: u8 = 1;
const STT_FUNC: u8 = 2;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclKernelParam {
    pub ord: u16,
    pub off: u16,
    pub sz: u16,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclElfInfoSummary {
    pub param_bytes: u32,
    pub nparams: u32,
    pub frame_sz: u32,
    pub stack_sz: u32,
    pub max_stack_sz: u32,
    pub crs_sz: u32,
    pub barriers: u32,
    pub lmem_bytes: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclKernelParam>() == 6);
    assert!(core::mem::size_of::<GclElfInfoSummary>() == 32);
};

#[inline]
fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let end = off.checked_add(2)?;
    let slice = buf.get(off..end)?;
    let arr: [u8; 2] = slice.try_into().ok()?;
    Some(u16::from_le_bytes(arr))
}

#[inline]
fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let end = off.checked_add(4)?;
    let slice = buf.get(off..end)?;
    let arr: [u8; 4] = slice.try_into().ok()?;
    Some(u32::from_le_bytes(arr))
}

#[inline]
fn read_u64_le(buf: &[u8], off: usize) -> Option<u64> {
    let end = off.checked_add(8)?;
    let slice = buf.get(off..end)?;
    let arr: [u8; 8] = slice.try_into().ok()?;
    Some(u64::from_le_bytes(arr))
}

/// Computes aligned total local-memory size matching `gcl_nvcuda.c` (`0x00fffda0` cap, 32-byte aligned).
#[inline]
pub const fn compute_lmem_bytes(
    local_sz: u32,
    frame_sz: u32,
    stack_sz: u32,
    max_stack_sz: u32,
    crs_sz: u32,
) -> u32 {
    let max_lmem = if local_sz != u32::MAX { local_sz as u64 } else { 0 };
    let mut eff_fr = if frame_sz != u32::MAX { frame_sz as u64 } else { 0 };
    if stack_sz != u32::MAX && (stack_sz as u64) > eff_fr {
        eff_fr = stack_sz as u64;
    }
    if max_stack_sz != u32::MAX && (max_stack_sz as u64) > eff_fr {
        eff_fr = max_stack_sz as u64;
    }
    // EIATTR_CRS_STACK_SIZE == u32::MAX is nvcc/ptxas sentinel for recursive/indirect calls;
    // reserve modest 1 KiB CRS headroom instead of clamping the whole kernel to 16 MiB.
    let eff_crs = if crs_sz == u32::MAX { 1024u64 } else { crs_sz as u64 };
    let mut total_lmem = max_lmem.saturating_add(eff_fr).saturating_add(eff_crs);
    if total_lmem > GCL_LMEM_CAP {
        total_lmem = GCL_LMEM_CAP;
    }
    if total_lmem != 0 {
        ((total_lmem as u32).saturating_add(31)) & !31u32
    } else {
        0
    }
}

/// Parses a function-scoped `.nv.info.<fn>` section.
///
/// Writes up to `min(out_params.len(), GCL_MAX_KPARAMS)` parameter descriptors and returns
/// the populated [`GclElfInfoSummary`] with `barriers` defaulting to `1` and `lmem_bytes` computed.
pub fn parse_nv_info_fn(
    nv_info_fn: &[u8],
    local_sz: u32,
    out_params: &mut [GclKernelParam],
) -> GclElfInfoSummary {
    let mut summary = GclElfInfoSummary {
        barriers: 1,
        ..GclElfInfoSummary::default()
    };
    let max_params = if out_params.len() < GCL_MAX_KPARAMS {
        out_params.len()
    } else {
        GCL_MAX_KPARAMS
    };

    let mut p: usize = 0;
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
        }

        let is_kparam_v1 = attr == EIATTR_PARAM_CBANK && asz == 12;
        let is_kparam_v2 = attr == EIATTR_KPARAM_INFO_V2 && (asz == 12 || asz == 16);
        if fmt == EIFMT_SVAL && (is_kparam_v1 || is_kparam_v2) {
            let n = summary.nparams as usize;
            if n < max_params
                && let (Some(ord), Some(off), Some(flags_or_sz)) = (
                    read_u16_le(nv_info_fn, p + 4),
                    read_u16_le(nv_info_fn, p + 6),
                    read_u32_le(nv_info_fn, p + 8),
                )
            {
                let psz = if attr == EIATTR_KPARAM_INFO_V2 {
                    flags_or_sz as u16
                } else {
                    (flags_or_sz >> 18) as u16
                };
                if let Some(slot) = out_params.get_mut(n) {
                    *slot = GclKernelParam { ord, off, sz: psz };
                    summary.nparams = summary.nparams.saturating_add(1);
                    let end_byte = (off as u32).saturating_add(psz as u32);
                    if end_byte > summary.param_bytes {
                        summary.param_bytes = end_byte;
                    }
                }
            }
        } else if fmt == EIFMT_SVAL && attr == EIATTR_FRAME_SIZE && asz >= 8 {
            if let Some(v) = read_u32_le(nv_info_fn, p + 4)
                && v != u32::MAX
                && v > summary.frame_sz
            {
                summary.frame_sz = v;
            }
        } else if fmt == EIFMT_SVAL && attr == EIATTR_MIN_STACK_SIZE && asz >= 8 {
            if let Some(v) = read_u32_le(nv_info_fn, p + 4)
                && v != u32::MAX
                && v > summary.stack_sz
            {
                summary.stack_sz = v;
            }
        } else if fmt == EIFMT_SVAL && attr == EIATTR_MAX_STACK_SIZE && asz >= 8 {
            if let Some(v) = read_u32_le(nv_info_fn, p + 4)
                && v != u32::MAX
                && v > summary.max_stack_sz
            {
                summary.max_stack_sz = v;
            }
        } else if (fmt == EIFMT_SVAL || fmt == EIFMT_HVAL) && attr == EIATTR_CRS_STACK_SIZE {
            let v = if fmt == EIFMT_SVAL && asz >= 8 {
                read_u32_le(nv_info_fn, p + 4)
            } else if fmt == EIFMT_SVAL && asz >= 4 {
                read_u32_le(nv_info_fn, p)
            } else {
                Some(asz as u32)
            };
            if let Some(val) = v
                && val > summary.crs_sz
            {
                summary.crs_sz = val;
            }
        } else if fmt == EIFMT_HVAL && attr == EIATTR_CBANK_PARAM_SIZE {
            let csz = asz as u32;
            if csz > summary.param_bytes {
                summary.param_bytes = csz;
            }
        } else if (fmt == EIFMT_BVAL || fmt == EIFMT_NVAL) && attr == EIATTR_NUM_BARRIERS {
            let nb = if fmt == EIFMT_NVAL {
                (asz & 0xFF) as u32
            } else {
                asz as u32
            };
            if (1..=16).contains(&nb) {
                summary.barriers = nb;
            }
        }

        if fmt == EIFMT_SVAL {
            p = p.saturating_add(asz as usize);
        }
    }

    summary.lmem_bytes = compute_lmem_bytes(
        local_sz,
        summary.frame_sz,
        summary.stack_sz,
        summary.max_stack_sz,
        summary.crs_sz,
    );
    summary
}

/// Applies module-wide `.nv.info` stack/frame/CRS attributes matching any `STT_FUNC` symbol
/// whose `st_shndx == target_shndx`, then recomputes `summary.lmem_bytes`.
pub fn apply_nv_info_mod(
    nv_info_mod: &[u8],
    symtab: &[u8],
    sym_entsize: usize,
    target_shndx: u16,
    local_sz: u32,
    summary: &mut GclElfInfoSummary,
) {
    if sym_entsize >= ELF64_SYM_SIZE {
        let nsyms = symtab.len() / sym_entsize;
        let mut p: usize = 0;
        while let Some(hdr) = p.checked_add(4).and_then(|end| nv_info_mod.get(p..end)) {
            let fmt = hdr[0];
            let attr = hdr[1];
            let asz = u16::from_le_bytes([hdr[2], hdr[3]]);
            p = p.saturating_add(4);

            if fmt == EIFMT_SVAL {
                let Some(val_end) = p.checked_add(asz as usize) else {
                    break;
                };
                if val_end > nv_info_mod.len() {
                    break;
                }
            }

            if fmt == EIFMT_SVAL
                && matches!(
                    attr,
                    EIATTR_FRAME_SIZE
                        | EIATTR_MIN_STACK_SIZE
                        | EIATTR_MAX_STACK_SIZE
                        | EIATTR_CRS_STACK_SIZE
                )
                && asz >= 8
                && let (Some(sym_idx), Some(v)) =
                    (read_u32_le(nv_info_mod, p), read_u32_le(nv_info_mod, p + 4))
                && (sym_idx as usize) < nsyms
                && let Some(sym_off) = (sym_idx as usize).checked_mul(sym_entsize)
                && let (Some(&st_info), Some(st_shndx)) =
                    (symtab.get(sym_off + 4), read_u16_le(symtab, sym_off + 6))
                && st_shndx == target_shndx
                && (st_info & 0x0F) == STT_FUNC
            {
                match attr {
                    EIATTR_FRAME_SIZE if v != u32::MAX && v > summary.frame_sz => summary.frame_sz = v,
                    EIATTR_MIN_STACK_SIZE if v != u32::MAX && v > summary.stack_sz => summary.stack_sz = v,
                    EIATTR_MAX_STACK_SIZE if v != u32::MAX && v > summary.max_stack_sz => summary.max_stack_sz = v,
                    EIATTR_CRS_STACK_SIZE if v > summary.crs_sz => summary.crs_sz = v,
                    _ => {}
                }
            }

            if fmt == EIFMT_SVAL {
                p = p.saturating_add(asz as usize);
            }
        }
    }

    summary.lmem_bytes = compute_lmem_bytes(
        local_sz,
        summary.frame_sz,
        summary.stack_sz,
        summary.max_stack_sz,
        summary.crs_sz,
    );
}


/// Extracts the `EIATTR_PARAM_CBANK` (0x0A) constant-bank offset for kernel parameters.
/// Defaults to `0x160` for standard CUDA kernels, or e.g. `0x1A80` for CUDA 12.1+/13.3
/// extended parameter space (>4096 B).
pub fn parse_nv_info_param_cbank_off(nv_info_fn: &[u8]) -> u32 {
    let mut p: usize = 0;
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
            if attr == EIATTR_PARAM_CBANK_OFF && asz == 8 {
                if let Some(cboff) = read_u16_le(nv_info_fn, p + 4) {
                    if cboff >= 0x160 {
                        return cboff as u32;
                    }
                }
            }
            p = val_end;
        }
    }
    0x160
}

/// Computes the exact byte extent of a 64-bit little-endian ELF cubin image.
///
/// Validates ELF64 magic/class/endianness, section header table (`e_shoff`, `e_shnum`,
/// `e_shentsize`), non-`SHT_NOBITS` section extents, and optional program header (`e_phoff`)
/// file extents, enforcing a strict `< 256 MiB` cap. Returns `0` if invalid or out of bounds.
pub fn elf64_image_extent(cubin: &[u8]) -> usize {
    if cubin.len() < ELF64_EHDR_SIZE {
        return 0;
    }
    if cubin[0..4] != ELF_MAGIC || cubin[4] != ELFCLASS64 || cubin[5] != ELFDATA2LSB {
        return 0;
    }
    let Some(e_phoff) = read_u64_le(cubin, 32) else {
        return 0;
    };
    let Some(e_shoff) = read_u64_le(cubin, 40) else {
        return 0;
    };
    let Some(e_phentsize) = read_u16_le(cubin, 54) else {
        return 0;
    };
    let Some(e_phnum) = read_u16_le(cubin, 56) else {
        return 0;
    };
    let Some(e_shentsize) = read_u16_le(cubin, 58) else {
        return 0;
    };
    let Some(e_shnum) = read_u16_le(cubin, 60) else {
        return 0;
    };

    if e_shoff == 0 || e_shnum == 0 || (e_shentsize as usize) < ELF64_SHDR_SIZE {
        return 0;
    }
    let Ok(shoff) = usize::try_from(e_shoff) else {
        return 0;
    };
    let Some(sh_table_bytes) = (e_shnum as usize).checked_mul(e_shentsize as usize) else {
        return 0;
    };
    let Some(sh_table_end) = shoff.checked_add(sh_table_bytes) else {
        return 0;
    };
    if sh_table_end >= ELF64_EXTENT_CAP || sh_table_end > cubin.len() {
        return 0;
    }

    let mut esz = sh_table_end;
    let shentsize = e_shentsize as usize;
    for i in 0..(e_shnum as usize) {
        let sh_base = shoff + i * shentsize;
        let Some(sh_type) = read_u32_le(cubin, sh_base + 4) else {
            continue;
        };
        if sh_type != SHT_NOBITS
            && let (Some(sh_offset), Some(sh_size)) =
                (read_u64_le(cubin, sh_base + 24), read_u64_le(cubin, sh_base + 32))
            && let (Ok(off), Ok(sz)) = (usize::try_from(sh_offset), usize::try_from(sh_size))
            && let Some(end) = off.checked_add(sz)
            && end > esz
            && end < ELF64_EXTENT_CAP
            && end <= cubin.len()
        {
            esz = end;
        }
    }

    if e_phoff != 0
        && e_phnum != 0
        && (e_phentsize as usize) >= ELF64_PHDR_SIZE
        && let Ok(phoff) = usize::try_from(e_phoff)
        && let Some(ph_bytes) = (e_phnum as usize).checked_mul(e_phentsize as usize)
        && let Some(ph_end) = phoff.checked_add(ph_bytes)
        && ph_end <= cubin.len()
        && ph_end < ELF64_EXTENT_CAP
    {
        if ph_end > esz {
            esz = ph_end;
        }
        let phentsize = e_phentsize as usize;
        for i in 0..(e_phnum as usize) {
            let ph_base = phoff + i * phentsize;
            if let (Some(p_offset), Some(p_filesz)) =
                (read_u64_le(cubin, ph_base + 8), read_u64_le(cubin, ph_base + 32))
                && let (Ok(off), Ok(sz)) = (usize::try_from(p_offset), usize::try_from(p_filesz))
                && let Some(end) = off.checked_add(sz)
                && end > esz
                && end < ELF64_EXTENT_CAP
                && end <= cubin.len()
            {
                esz = end;
            }
        }
    }

    esz
}

/// Applies `.rel.nv.constant4` / `.rela.nv.constant4` `R_CUDA_64` relocations in place.
///
/// `resolve_sym` receives `(st_name_offset_in_strtab, name_slice_without_nul)` and returns
/// the resolved GPU VA. Returns the number of patched relocations.
pub fn patch_cb4_relocs<F>(
    rel_bytes: &[u8],
    entsize: usize,
    is_rela: bool,
    symtab: &[u8],
    sym_entsize: usize,
    strtab: &[u8],
    cb4: &mut [u8],
    mut resolve_sym: F,
) -> u32
where
    F: FnMut(usize, &[u8]) -> Option<u64>,
{
    let min_rel = if is_rela { 24usize } else { 16usize };
    let esz = if entsize >= min_rel { entsize } else { min_rel };
    if sym_entsize < ELF64_SYM_SIZE || rel_bytes.len() < esz {
        return 0;
    }
    let nsyms = symtab.len() / sym_entsize;
    let nrel = rel_bytes.len() / esz;
    let mut applied: u32 = 0;

    for k in 0..nrel {
        let base = k * esz;
        let Some(roff) = read_u64_le(rel_bytes, base) else {
            continue;
        };
        let Some(rinfo) = read_u64_le(rel_bytes, base + 8) else {
            continue;
        };
        let radd = if is_rela {
            let Some(v) = read_u64_le(rel_bytes, base + 16) else {
                continue;
            };
            v as i64
        } else {
            0i64
        };
        let symi = (rinfo >> 32) as usize;
        let rtype = (rinfo & 0xFFFF_FFFF) as u32;
        if rtype != R_CUDA_64 || symi >= nsyms {
            continue;
        }
        let Ok(roff_us) = usize::try_from(roff) else {
            continue;
        };
        let Some(end_off) = roff_us.checked_add(8) else {
            continue;
        };
        if end_off > cb4.len() {
            continue;
        }
        let sbase = symi * sym_entsize;
        let Some(st_name_u32) = read_u32_le(symtab, sbase) else {
            continue;
        };
        let st_name = st_name_u32 as usize;
        if st_name >= strtab.len() {
            continue;
        }
        let tail = &strtab[st_name..];
        let Some(nul_pos) = tail.iter().position(|&b| b == 0) else {
            continue;
        };
        if nul_pos == 0 {
            continue;
        }
        let name = &tail[..nul_pos];
        let Some(gva) = resolve_sym(st_name, name) else {
            continue;
        };
        if gva == 0 {
            continue;
        }
        let Some(orig) = read_u64_le(cb4, roff_us) else {
            continue;
        };
        let addend = if is_rela { radd as u64 } else { orig };
        let patched = gva.wrapping_add(addend);
        cb4[roff_us..end_off].copy_from_slice(&patched.to_le_bytes());
        applied = applied.saturating_add(1);
    }
    applied
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_hdr(buf: &mut Vec<u8>, fmt: u8, attr: u8, asz: u16) {
        buf.push(fmt);
        buf.push(attr);
        buf.extend_from_slice(&asz.to_le_bytes());
    }

    fn push_sval(buf: &mut Vec<u8>, attr: u8, payload: &[u8]) {
        push_hdr(buf, EIFMT_SVAL, attr, payload.len() as u16);
        buf.extend_from_slice(payload);
    }

    fn make_elf64_sym(st_info: u8, st_shndx: u16) -> [u8; 24] {
        let mut sym = [0u8; 24];
        sym[4] = st_info;
        sym[6..8].copy_from_slice(&st_shndx.to_le_bytes());
        sym
    }

    #[test]
    fn parse_params_and_attrs() {
        let mut data = Vec::new();
        let mut p0 = [0u8; 12];
        p0[4..6].copy_from_slice(&0u16.to_le_bytes());
        p0[6..8].copy_from_slice(&0u16.to_le_bytes());
        p0[8..12].copy_from_slice(&(8u32 << 18).to_le_bytes());
        push_sval(&mut data, EIATTR_PARAM_CBANK, &p0);

        let mut p1 = [0u8; 12];
        p1[4..6].copy_from_slice(&1u16.to_le_bytes());
        p1[6..8].copy_from_slice(&8u16.to_le_bytes());
        p1[8..12].copy_from_slice(&(4u32 << 18).to_le_bytes());
        push_sval(&mut data, EIATTR_PARAM_CBANK, &p1);

        let mut fr = [0u8; 8];
        fr[4..8].copy_from_slice(&40u32.to_le_bytes());
        push_sval(&mut data, EIATTR_FRAME_SIZE, &fr);

        let mut st = [0u8; 8];
        st[4..8].copy_from_slice(&64u32.to_le_bytes());
        push_sval(&mut data, EIATTR_MIN_STACK_SIZE, &st);

        let mut mst = [0u8; 8];
        mst[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        push_sval(&mut data, EIATTR_MAX_STACK_SIZE, &mst);

        push_hdr(&mut data, EIFMT_HVAL, EIATTR_CRS_STACK_SIZE, 16);
        push_hdr(&mut data, EIFMT_NVAL, EIATTR_NUM_BARRIERS, 0xAB03);

        let mut params = [GclKernelParam::default(); 8];
        let sum = parse_nv_info_fn(&data, 12, &mut params);
        assert_eq!(sum.nparams, 2);
        assert_eq!(sum.param_bytes, 12);
        assert_eq!(params[0], GclKernelParam { ord: 0, off: 0, sz: 8 });
        assert_eq!(params[1], GclKernelParam { ord: 1, off: 8, sz: 4 });
        assert_eq!(sum.frame_sz, 40);
        assert_eq!(sum.stack_sz, 64);
        assert_eq!(sum.max_stack_sz, 0);
        assert_eq!(sum.crs_sz, 16);
        assert_eq!(sum.barriers, 3);
        assert_eq!(sum.lmem_bytes, 96);

        // Lean-verified regression: u32::MAX sentinel must NOT clobber a prior valid frame/stack size.
        let mut reg = Vec::new();
        let mut f1 = [0u8; 8];
        f1[4..8].copy_from_slice(&16384u32.to_le_bytes());
        push_sval(&mut reg, EIATTR_FRAME_SIZE, &f1);
        let mut f2 = [0u8; 8];
        f2[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        push_sval(&mut reg, EIATTR_FRAME_SIZE, &f2);
        let sum_reg = parse_nv_info_fn(&reg, 0, &mut []);
        assert_eq!(sum_reg.frame_sz, 16384);
        assert_eq!(sum_reg.lmem_bytes, 16384);
    }

    #[test]
    fn barriers_bval_and_bounds() {
        let mut data = Vec::new();
        push_hdr(&mut data, EIFMT_BVAL, EIATTR_NUM_BARRIERS, 16);
        assert_eq!(parse_nv_info_fn(&data, 0, &mut []).barriers, 16);

        data.clear();
        push_hdr(&mut data, EIFMT_BVAL, EIATTR_NUM_BARRIERS, 17);
        assert_eq!(parse_nv_info_fn(&data, 0, &mut []).barriers, 1);

        data.clear();
        push_hdr(&mut data, EIFMT_NVAL, EIATTR_NUM_BARRIERS, 0);
        assert_eq!(parse_nv_info_fn(&data, 0, &mut []).barriers, 1);
    }

    #[test]
    fn crs_sval_variants() {
        let mut data = Vec::new();
        push_sval(&mut data, EIATTR_CRS_STACK_SIZE, &24u32.to_le_bytes());
        let sum = parse_nv_info_fn(&data, 0, &mut []);
        assert_eq!(sum.crs_sz, 24);
        assert_eq!(sum.lmem_bytes, 32);

        let mut payload = [0u8; 8];
        payload[0..4].copy_from_slice(&999u32.to_le_bytes());
        payload[4..8].copy_from_slice(&48u32.to_le_bytes());
        data.clear();
        push_sval(&mut data, EIATTR_CRS_STACK_SIZE, &payload);
        let sum = parse_nv_info_fn(&data, 0, &mut []);
        assert_eq!(sum.crs_sz, 48);
        assert_eq!(sum.lmem_bytes, 64);

        data.clear();
        push_sval(&mut data, EIATTR_CRS_STACK_SIZE, &[0, 0]);
        let sum = parse_nv_info_fn(&data, 0, &mut []);
        assert_eq!(sum.crs_sz, 2);
        assert_eq!(sum.lmem_bytes, 32);
    }

    #[test]
    fn mod_nv_info_matches_all_stt_func_for_section() {
        let mut symtab = Vec::new();
        symtab.extend_from_slice(&make_elf64_sym(0x12, 5));
        symtab.extend_from_slice(&make_elf64_sym(0x22, 5));
        symtab.extend_from_slice(&make_elf64_sym(0x11, 5));
        symtab.extend_from_slice(&make_elf64_sym(0x12, 6));

        let mut mod_info = Vec::new();
        for (idx, attr, val) in [
            (0u32, EIATTR_FRAME_SIZE, 128u32),
            (1u32, EIATTR_MIN_STACK_SIZE, 256u32),
            (1u32, EIATTR_MAX_STACK_SIZE, 300u32),
            (0u32, EIATTR_CRS_STACK_SIZE, 16u32),
            (2u32, EIATTR_FRAME_SIZE, 9999u32),
            (3u32, EIATTR_FRAME_SIZE, 9999u32),
            (99u32, EIATTR_FRAME_SIZE, 9999u32),
        ] {
            let mut pl = [0u8; 8];
            pl[0..4].copy_from_slice(&idx.to_le_bytes());
            pl[4..8].copy_from_slice(&val.to_le_bytes());
            push_sval(&mut mod_info, attr, &pl);
        }

        let mut sum = GclElfInfoSummary {
            barriers: 1,
            ..Default::default()
        };
        apply_nv_info_mod(&mod_info, &symtab, 24, 5, 32, &mut sum);
        assert_eq!(sum.frame_sz, 128);
        assert_eq!(sum.stack_sz, 256);
        assert_eq!(sum.max_stack_sz, 300);
        assert_eq!(sum.crs_sz, 16);
        assert_eq!(sum.lmem_bytes, 352);
    }

    #[test]
    fn truncated_and_malformed_inputs_never_panic() {
        assert_eq!(parse_nv_info_fn(&[], 0, &mut []).barriers, 1);
        assert_eq!(parse_nv_info_fn(&[4, 0x17, 12], 0, &mut []).nparams, 0);

        let bad = [EIFMT_SVAL, EIATTR_PARAM_CBANK, 0xFF, 0xFF, 1, 2, 3];
        let mut params = [GclKernelParam::default(); 4];
        let sum = parse_nv_info_fn(&bad, 0, &mut params);
        assert_eq!(sum.nparams, 0);
        assert_eq!(sum.lmem_bytes, 0);

        let mut sum = GclElfInfoSummary::default();
        apply_nv_info_mod(&bad, &[0u8; 48], 24, 1, 10, &mut sum);
        assert_eq!(sum.lmem_bytes, 32);
        apply_nv_info_mod(&bad, &[0u8; 48], 8, 1, 0, &mut sum);
        assert_eq!(sum.lmem_bytes, 0);

        let zero_sval = [EIFMT_SVAL, 0x99, 0, 0, EIFMT_SVAL, 0x99, 0, 0];
        assert_eq!(parse_nv_info_fn(&zero_sval, 0, &mut []).nparams, 0);

        let mut data = Vec::new();
        for ord in 0u16..4 {
            let mut pl = [0u8; 12];
            pl[4..6].copy_from_slice(&ord.to_le_bytes());
            pl[6..8].copy_from_slice(&(ord * 8).to_le_bytes());
            pl[8..12].copy_from_slice(&(8u32 << 18).to_le_bytes());
            push_sval(&mut data, EIATTR_PARAM_CBANK, &pl);
        }
        let mut one = [GclKernelParam::default(); 1];
        let sum = parse_nv_info_fn(&data, 0, &mut one);
        assert_eq!(sum.nparams, 1);
        assert_eq!(sum.param_bytes, 8);
    }

    #[test]
    fn parse_kparam_info_v2_16b_and_cbank_off() {
        let mut data = Vec::new();
        // EIATTR_PARAM_CBANK_OFF (0x0A): sym=0x4e, off=0x1a80, size=0x3630
        let mut cboff = [0u8; 8];
        cboff[0..4].copy_from_slice(&0x4eu32.to_le_bytes());
        cboff[4..6].copy_from_slice(&0x1a80u16.to_le_bytes());
        cboff[6..8].copy_from_slice(&0x3630u16.to_le_bytes());
        push_sval(&mut data, EIATTR_PARAM_CBANK_OFF, &cboff);
        push_hdr(&mut data, EIFMT_HVAL, EIATTR_CBANK_PARAM_SIZE, 0x3630);
        // 16-byte EIATTR_KPARAM_INFO_V2 (0x45) entries: ord=3 big struct (0x3610 B) + ord=6 ptr (8 B at 0x3628)
        let mut kp3 = [0u8; 16];
        kp3[4..6].copy_from_slice(&3u16.to_le_bytes());
        kp3[6..8].copy_from_slice(&0x0010u16.to_le_bytes());
        kp3[8..12].copy_from_slice(&0x3610u32.to_le_bytes());
        push_sval(&mut data, EIATTR_KPARAM_INFO_V2, &kp3);

        let mut kp6 = [0u8; 16];
        kp6[4..6].copy_from_slice(&6u16.to_le_bytes());
        kp6[6..8].copy_from_slice(&0x3628u16.to_le_bytes());
        kp6[8..12].copy_from_slice(&8u32.to_le_bytes());
        push_sval(&mut data, EIATTR_KPARAM_INFO_V2, &kp6);

        assert_eq!(parse_nv_info_param_cbank_off(&data), 0x1a80);
        let mut params = [GclKernelParam::default(); 8];
        let sum = parse_nv_info_fn(&data, 0, &mut params);
        assert_eq!(sum.nparams, 2);
        assert_eq!(sum.param_bytes, 0x3630);
        assert_eq!(params[0], GclKernelParam { ord: 3, off: 0x0010, sz: 0x3610 });
        assert_eq!(params[1], GclKernelParam { ord: 6, off: 0x3628, sz: 8 });
    }
    #[test]
    fn lmem_cap_and_alignment() {
        assert_eq!(compute_lmem_bytes(0, 0, 0, 0, 0), 0);
        assert_eq!(compute_lmem_bytes(1, 0, 0, 0, 0), 32);
        assert_eq!(compute_lmem_bytes(32, 0, 0, 0, 0), 32);
        assert_eq!(compute_lmem_bytes(33, 0, 0, 0, 0), 64);
        assert_eq!(compute_lmem_bytes(64, 128, u32::MAX, u32::MAX, u32::MAX), 1216);
        assert_eq!(
            compute_lmem_bytes(0x0100_0000, 0, 0, 0x0100_0000, 0),
            0x00ff_fda0
        );
    }

    fn make_elf64_image(
        sections: &[(u32, u64, u64)],
        phdrs: &[(u64, u64)],
        backing_len: usize,
    ) -> Vec<u8> {
        let phoff: u64 = if phdrs.is_empty() { 0 } else { 64 };
        let shoff: u64 = 64 + (phdrs.len() as u64) * 56;
        let min_len = (shoff as usize) + sections.len() * 64;
        let total = backing_len.max(min_len);
        let mut buf = vec![0u8; total];
        buf[0..4].copy_from_slice(&ELF_MAGIC);
        buf[4] = ELFCLASS64;
        buf[5] = ELFDATA2LSB;
        buf[32..40].copy_from_slice(&phoff.to_le_bytes());
        buf[40..48].copy_from_slice(&shoff.to_le_bytes());
        buf[54..56].copy_from_slice(&(if phdrs.is_empty() { 0u16 } else { 56u16 }).to_le_bytes());
        buf[56..58].copy_from_slice(&(phdrs.len() as u16).to_le_bytes());
        buf[58..60].copy_from_slice(&64u16.to_le_bytes());
        buf[60..62].copy_from_slice(&(sections.len() as u16).to_le_bytes());

        for (i, &(poff, pfsz)) in phdrs.iter().enumerate() {
            let b = (phoff as usize) + i * 56;
            buf[b + 8..b + 16].copy_from_slice(&poff.to_le_bytes());
            buf[b + 32..b + 40].copy_from_slice(&pfsz.to_le_bytes());
        }
        for (i, &(ty, off, sz)) in sections.iter().enumerate() {
            let b = (shoff as usize) + i * 64;
            buf[b + 4..b + 8].copy_from_slice(&ty.to_le_bytes());
            buf[b + 24..b + 32].copy_from_slice(&off.to_le_bytes());
            buf[b + 32..b + 40].copy_from_slice(&sz.to_le_bytes());
        }
        buf
    }

    #[test]
    fn elf64_image_extent_sections_nobits_and_phdrs() {
        // SHT_PROGBITS (1) at 0x200..0x380, SHT_NOBITS (8) huge offset ignored, phdr extends to 0x420
        let img = make_elf64_image(
            &[(0, 0, 0), (1, 0x200, 0x180), (SHT_NOBITS, 0x9000, 0x5000)],
            &[(0x300, 0x120)],
            0x500,
        );
        assert_eq!(elf64_image_extent(&img), 0x420);

        // Without phdrs, extent is max of sh_table_end and non-NOBITS sections
        let img2 = make_elf64_image(&[(0, 0, 0), (1, 0x100, 0x40)], &[], 0x200);
        assert_eq!(elf64_image_extent(&img2), 0x140);
    }

    #[test]
    fn elf64_image_extent_rejects_malformed_and_cap() {
        assert_eq!(elf64_image_extent(&[]), 0);
        assert_eq!(elf64_image_extent(&[0x7F, b'E', b'L', b'F']), 0);

        let mut bad_magic = make_elf64_image(&[(0, 0, 0)], &[], 0x200);
        bad_magic[0] = 0;
        assert_eq!(elf64_image_extent(&bad_magic), 0);

        let mut bad_class = make_elf64_image(&[(0, 0, 0)], &[], 0x200);
        bad_class[4] = 1; // ELFCLASS32
        assert_eq!(elf64_image_extent(&bad_class), 0);

        let mut bad_endian = make_elf64_image(&[(0, 0, 0)], &[], 0x200);
        bad_endian[5] = 2; // big-endian
        assert_eq!(elf64_image_extent(&bad_endian), 0);

        let mut zero_shoff = make_elf64_image(&[(0, 0, 0)], &[], 0x200);
        zero_shoff[40..48].copy_from_slice(&0u64.to_le_bytes());
        assert_eq!(elf64_image_extent(&zero_shoff), 0);

        let mut bad_shent = make_elf64_image(&[(0, 0, 0)], &[], 0x200);
        bad_shent[58..60].copy_from_slice(&32u16.to_le_bytes());
        assert_eq!(elf64_image_extent(&bad_shent), 0);

        // Section claiming >= 256 MiB is ignored rather than inflating extent
        let cap_img = make_elf64_image(
            &[(0, 0, 0), (1, 0x100, (256u64 << 20))],
            &[],
            0x200,
        );
        assert_eq!(elf64_image_extent(&cap_img), 64 + 2 * 64);

        // Section header table itself exceeding buffer returns 0
        let mut oob_sh = make_elf64_image(&[(0, 0, 0)], &[], 0x100);
        oob_sh[40..48].copy_from_slice(&0x1000u64.to_le_bytes());
        assert_eq!(elf64_image_extent(&oob_sh), 0);
    }

    #[test]
    fn patch_cb4_relocs_rel_and_rela() {
        let strtab = b"\0g_sym\0cudaGraphSetConditional\0";
        let mut symtab = [0u8; 72];
        // sym[1] = "g_sym" (off 1)
        symtab[24..28].copy_from_slice(&1u32.to_le_bytes());
        // sym[2] = "cudaGraphSetConditional" (off 7)
        symtab[48..52].copy_from_slice(&7u32.to_le_bytes());

        // .rel (is_rela=false): uses in-place addend from cb4
        let mut rel = [0u8; 32];
        rel[0..8].copy_from_slice(&0u64.to_le_bytes());
        rel[8..16].copy_from_slice(&((1u64 << 32) | (R_CUDA_64 as u64)).to_le_bytes());
        rel[16..24].copy_from_slice(&8u64.to_le_bytes());
        rel[24..32].copy_from_slice(&((2u64 << 32) | (R_CUDA_64 as u64)).to_le_bytes());

        let mut cb4 = [0u8; 16];
        cb4[0..8].copy_from_slice(&0x20u64.to_le_bytes());
        cb4[8..16].copy_from_slice(&0u64.to_le_bytes());

        let n = patch_cb4_relocs(&rel, 16, false, &symtab, 24, strtab, &mut cb4, |_, name| {
            match name {
                b"g_sym" => Some(0x80_1000_0000),
                b"cudaGraphSetConditional" => Some(0x80_2000_0000),
                _ => None,
            }
        });
        assert_eq!(n, 2);
        assert_eq!(read_u64_le(&cb4, 0), Some(0x80_1000_0020));
        assert_eq!(read_u64_le(&cb4, 8), Some(0x80_2000_0000));

        // .rela (is_rela=true): uses r_addend (including negative signed addend), ignores orig
        let mut rela = [0u8; 24];
        rela[0..8].copy_from_slice(&0u64.to_le_bytes());
        rela[8..16].copy_from_slice(&((1u64 << 32) | (R_CUDA_64 as u64)).to_le_bytes());
        rela[16..24].copy_from_slice(&(-16i64).to_le_bytes());
        let mut cb4_rela = [0xFFu8; 8];
        let n2 = patch_cb4_relocs(&rela, 24, true, &symtab, 24, strtab, &mut cb4_rela, |_, _| {
            Some(0x80_1000_0100)
        });
        assert_eq!(n2, 1);
        assert_eq!(read_u64_le(&cb4_rela, 0), Some(0x80_1000_00F0));
    }

    #[test]
    fn patch_cb4_relocs_ignores_invalid_entries() {
        let strtab = b"\0g_sym\0";
        let mut symtab = [0u8; 48];
        symtab[24..28].copy_from_slice(&1u32.to_le_bytes());
        let mut cb4 = [0u8; 8];

        // Wrong reloc type (1 != R_CUDA_64), OOB offset, OOB sym index, unresolved symbol
        let mut rel = [0u8; 64];
        // 0: wrong rtype
        rel[8..16].copy_from_slice(&((1u64 << 32) | 1u64).to_le_bytes());
        // 1: OOB roff = 4 (4 + 8 > 8)
        rel[16..24].copy_from_slice(&4u64.to_le_bytes());
        rel[24..32].copy_from_slice(&((1u64 << 32) | (R_CUDA_64 as u64)).to_le_bytes());
        // 2: OOB sym index = 99
        rel[40..48].copy_from_slice(&((99u64 << 32) | (R_CUDA_64 as u64)).to_le_bytes());
        // 3: valid entry but resolver returns None
        rel[56..64].copy_from_slice(&((1u64 << 32) | (R_CUDA_64 as u64)).to_le_bytes());

        assert_eq!(
            patch_cb4_relocs(&rel, 16, false, &symtab, 24, strtab, &mut cb4, |_, _| None),
            0
        );
        // Bad sym_entsize < 24
        assert_eq!(
            patch_cb4_relocs(&rel, 16, false, &symtab, 8, strtab, &mut cb4, |_, _| Some(0x1000)),
            0
        );
    }

    #[test]
    fn elf64_image_extent_phdr_overflow_and_short_phentsize() {
        // Short phentsize (< 56) skips phdrs cleanly and returns section-based extent
        let mut img = make_elf64_image(&[(0, 0, 0), (1, 0x100, 0x80)], &[(0x100, 0x200)], 0x400);
        img[54..56].copy_from_slice(&32u16.to_le_bytes());
        assert_eq!(elf64_image_extent(&img), 0x180);

        // Overflowing phdr p_offset + p_filesz is ignored safely
        let img2 = make_elf64_image(
            &[(0, 0, 0), (1, 0x100, 0x80)],
            &[(u64::MAX - 8, 64)],
            0x300,
        );
        assert_eq!(elf64_image_extent(&img2), 0x180);
    }

    #[test]
    fn patch_cb4_relocs_default_entsize_and_unterminated_strtab() {
        // Unterminated string in strtab is safely skipped
        let bad_strtab = b"\0unterminated";
        let mut symtab = [0u8; 48];
        symtab[24..28].copy_from_slice(&1u32.to_le_bytes());
        let mut rel = [0u8; 16];
        rel[8..16].copy_from_slice(&((1u64 << 32) | (R_CUDA_64 as u64)).to_le_bytes());
        let mut cb4 = [0u8; 8];
        assert_eq!(
            patch_cb4_relocs(&rel, 0, false, &symtab, 24, bad_strtab, &mut cb4, |_, _| Some(0x1000)),
            0
        );

        // entsize == 0 falls back to 16 (rel) / 24 (rela), and resolver returning Some(0) is skipped
        let ok_strtab = b"\0ok\0";
        assert_eq!(
            patch_cb4_relocs(&rel, 0, false, &symtab, 24, ok_strtab, &mut cb4, |_, _| Some(0)),
            0
        );
        assert_eq!(
            patch_cb4_relocs(&rel, 0, false, &symtab, 24, ok_strtab, &mut cb4, |_, _| Some(0x5000)),
            1
        );
        assert_eq!(read_u64_le(&cb4, 0), Some(0x5000));
    }
}
