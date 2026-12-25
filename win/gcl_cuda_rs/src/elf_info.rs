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

/// Computes aligned total local-memory size matching `gcl_nvcuda.c` (`0x00fffda0` cap, 32-byte aligned).
#[inline]
pub const fn compute_lmem_bytes(
    local_sz: u32,
    frame_sz: u32,
    stack_sz: u32,
    max_stack_sz: u32,
    crs_sz: u32,
) -> u32 {
    let max_lmem = local_sz as u64;
    let mut eff_fr = frame_sz as u64;
    if (stack_sz as u64) > eff_fr {
        eff_fr = stack_sz as u64;
    }
    if max_stack_sz != u32::MAX && (max_stack_sz as u64) > eff_fr {
        eff_fr = max_stack_sz as u64;
    }
    let mut total_lmem = max_lmem.saturating_add(eff_fr).saturating_add(crs_sz as u64);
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
    while let Some(hdr_end) = p.checked_add(4) {
        if hdr_end > nv_info_fn.len() {
            break;
        }
        let fmt = nv_info_fn[p];
        let attr = nv_info_fn[p + 1];
        let Some(asz) = read_u16_le(nv_info_fn, p + 2) else {
            break;
        };
        p = hdr_end;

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
                out_params[n] = GclKernelParam { ord, off, sz: psz };
                summary.nparams = summary.nparams.saturating_add(1);
                let end_byte = (off as u32).saturating_add(psz as u32);
                if end_byte > summary.param_bytes {
                    summary.param_bytes = end_byte;
                }
            }
        } else if fmt == EIFMT_SVAL && attr == EIATTR_FRAME_SIZE && asz >= 8 {
            if let Some(v) = read_u32_le(nv_info_fn, p + 4)
                && v > summary.frame_sz
            {
                summary.frame_sz = v;
            }
        } else if fmt == EIFMT_SVAL && attr == EIATTR_MIN_STACK_SIZE && asz >= 8 {
            if let Some(v) = read_u32_le(nv_info_fn, p + 4)
                && v > summary.stack_sz
            {
                summary.stack_sz = v;
            }
        } else if fmt == EIFMT_SVAL && attr == EIATTR_MAX_STACK_SIZE && asz >= 8 {
            if let Some(v) = read_u32_le(nv_info_fn, p + 4)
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
        while let Some(hdr_end) = p.checked_add(4) {
            if hdr_end > nv_info_mod.len() {
                break;
            }
            let fmt = nv_info_mod[p];
            let attr = nv_info_mod[p + 1];
            let Some(asz) = read_u16_le(nv_info_mod, p + 2) else {
                break;
            };
            p = hdr_end;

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
                    EIATTR_FRAME_SIZE if v > summary.frame_sz => summary.frame_sz = v,
                    EIATTR_MIN_STACK_SIZE if v > summary.stack_sz => summary.stack_sz = v,
                    EIATTR_MAX_STACK_SIZE if v > summary.max_stack_sz => summary.max_stack_sz = v,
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
    while let Some(hdr_end) = p.checked_add(4) {
        if hdr_end > nv_info_fn.len() {
            break;
        }
        let fmt = nv_info_fn[p];
        let attr = nv_info_fn[p + 1];
        let Some(asz) = read_u16_le(nv_info_fn, p + 2) else {
            break;
        };
        p = hdr_end;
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
        assert_eq!(sum.max_stack_sz, u32::MAX);
        assert_eq!(sum.crs_sz, 16);
        assert_eq!(sum.barriers, 3);
        assert_eq!(sum.lmem_bytes, 96);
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
        assert_eq!(
            compute_lmem_bytes(u32::MAX, u32::MAX, u32::MAX, u32::MAX - 1, u32::MAX),
            0x00ff_fda0
        );
    }
}
