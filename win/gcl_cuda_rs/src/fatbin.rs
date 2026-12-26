//! Pure `no_std` CUDA Fatbin walker, FNV-1a 64-bit hashers, and ELF64 section header finder.
//!
//! Matches `gcl_nvcuda.c` lines 1502-1591, 3545-3603, and 3883-3950 with strict bounds checks,
//! zero allocations, zero unaligned reads, and zero panics on malformed inputs.

pub const ELF_MAGIC: u32 = 0x464c_457f;
pub const FATBIN_MAGIC: u32 = 0xba55_ed50;
pub const FATBIN_WRAPPER_MAGIC: u32 = 0x4662_43b1;

pub const FATBIN_HDR_MIN_SIZE: usize = 16;
pub const FATBIN_REC_HDR_MIN_SIZE: usize = 64;
pub const FATBIN_KIND_PTX: u16 = 1;
pub const FATBIN_KIND_ELF: u16 = 2;

pub const FATBIN_COMP_NONE: u8 = 0;
pub const FATBIN_COMP_LZ4: u8 = 1;
pub const FATBIN_COMP_ZSTD: u8 = 2;
pub const FATBIN_COMP_UNKNOWN: u8 = 3;

pub const FATBIN_FORMAT_UNKNOWN: u32 = 0;
pub const FATBIN_FORMAT_ELF: u32 = 1;
pub const FATBIN_FORMAT_FATBIN: u32 = 2;
pub const FATBIN_FORMAT_WRAPPER: u32 = 3;

pub const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
pub const ELF_MAGIC_BYTES: [u8; 4] = [0x7F, b'E', b'L', b'F'];

pub const ELFCLASS64: u8 = 2;
pub const ELFDATA2LSB: u8 = 1;
pub const ELF64_EHDR_SIZE: usize = 64;
pub const ELF64_SHDR_SIZE: usize = 64;

pub const LAZY_FATBIN_MIN_UNCOMP: u64 = 1u64 << 20;

pub const FNV1A64_OFFSET_BASIS: u64 = 14695981039346656037u64;
pub const FNV1A64_PRIME: u64 = 1099511628211u64;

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

/// Identifies the container magic at the beginning of `data`.
#[inline]
pub fn detect_fatbin_format(data: &[u8]) -> u32 {
    match read_u32_le(data, 0) {
        Some(ELF_MAGIC) => FATBIN_FORMAT_ELF,
        Some(FATBIN_MAGIC) => FATBIN_FORMAT_FATBIN,
        Some(FATBIN_WRAPPER_MAGIC) => FATBIN_FORMAT_WRAPPER,
        _ => FATBIN_FORMAT_UNKNOWN,
    }
}

/// Reads the target fatbin pointer value from a `__fatBinC_Wrapper_t` (`0x466243b1`) header
/// without dereferencing it.
#[inline]
pub fn read_wrapper_target_ptr(data: &[u8]) -> Option<u64> {
    if read_u32_le(data, 0)? != FATBIN_WRAPPER_MAGIC {
        return None;
    }
    read_u64_le(data, 8)
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FatbinHeader {
    pub fat_size: u64,
    pub magic: u32,
    pub version: u16,
    pub header_size: u16,
}

/// Parses and bounds-checks a `0xba55ed50` fatbin header.
pub fn parse_fatbin_header(fb: &[u8]) -> Option<FatbinHeader> {
    let magic = read_u32_le(fb, 0)?;
    if magic != FATBIN_MAGIC {
        return None;
    }
    let version = read_u16_le(fb, 4)?;
    let header_size = read_u16_le(fb, 6)?;
    let fat_size = read_u64_le(fb, 8)?;
    let hsz = header_size as usize;
    if hsz < FATBIN_HDR_MIN_SIZE {
        return None;
    }
    let fsz = usize::try_from(fat_size).ok()?;
    let total = hsz.checked_add(fsz)?;
    if total > fb.len() {
        return None;
    }
    Some(FatbinHeader {
        fat_size,
        magic,
        version,
        header_size,
    })
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FatbinRecordInfo {
    pub payload_offset: u64,
    pub payload_size: u64,
    pub uncompressed_size: u64,
    pub header_size: u32,
    pub compressed_size: u32,
    pub arch: u32,
    pub kind: u16,
    pub compression: u8,
    pub has_elf_magic: u8,
}

impl FatbinRecordInfo {
    /// Returns the payload byte slice inside the originating fatbin slice.
    #[inline]
    pub fn payload<'a>(&self, fb: &'a [u8]) -> Option<&'a [u8]> {
        let start = usize::try_from(self.payload_offset).ok()?;
        let len = usize::try_from(self.payload_size).ok()?;
        let end = start.checked_add(len)?;
        fb.get(start..end)
    }
}

/// Safe zero-allocation iterator over records inside a validated fatbin buffer.
pub struct FatbinRecordIter<'a> {
    fb: &'a [u8],
    cur: usize,
    end: usize,
}

impl<'a> FatbinRecordIter<'a> {
    pub fn new(fb: &'a [u8]) -> Option<Self> {
        let hdr = parse_fatbin_header(fb)?;
        let cur = hdr.header_size as usize;
        let fsz = usize::try_from(hdr.fat_size).ok()?;
        let end = cur.checked_add(fsz)?;
        Some(Self { fb, cur, end })
    }
}

impl<'a> Iterator for FatbinRecordIter<'a> {
    type Item = FatbinRecordInfo;

    fn next(&mut self) -> Option<Self::Item> {
        let rec_min_end = self.cur.checked_add(FATBIN_REC_HDR_MIN_SIZE)?;
        if rec_min_end > self.end || rec_min_end > self.fb.len() {
            return None;
        }
        let kind = read_u16_le(self.fb, self.cur)?;
        let ehsz = read_u32_le(self.fb, self.cur.checked_add(4)?)?;
        if ehsz == 0 || (ehsz as usize) < FATBIN_REC_HDR_MIN_SIZE {
            self.cur = self.end;
            return None;
        }
        let ehsz_usize = ehsz as usize;
        let payload_size = read_u64_le(self.fb, self.cur.checked_add(8)?)?;
        let psz_usize = match usize::try_from(payload_size) {
            Ok(v) => v,
            Err(_) => {
                self.cur = self.end;
                return None;
            }
        };
        let payload_offset = match self.cur.checked_add(ehsz_usize) {
            Some(v) => v,
            None => {
                self.cur = self.end;
                return None;
            }
        };
        let rec_end = match payload_offset.checked_add(psz_usize) {
            Some(v) if v <= self.end && v <= self.fb.len() => v,
            _ => {
                self.cur = self.end;
                return None;
            }
        };
        let compressed_size = read_u32_le(self.fb, self.cur.checked_add(16)?)?;
        let arch = read_u32_le(self.fb, self.cur.checked_add(28)?)?;
        let uncompressed_size = read_u64_le(self.fb, self.cur.checked_add(56)?)?;

        let payload = self.fb.get(payload_offset..rec_end)?;
        let has_elf_magic = u8::from(payload.len() >= 4 && payload[..4] == ELF_MAGIC_BYTES);
        let is_zstd = payload.len() >= 4 && payload[..4] == ZSTD_MAGIC;
        let compression = if has_elf_magic != 0 || (uncompressed_size == 0 && !is_zstd) {
            FATBIN_COMP_NONE
        } else if is_zstd {
            FATBIN_COMP_ZSTD
        } else if kind == FATBIN_KIND_ELF && uncompressed_size > 0 {
            FATBIN_COMP_LZ4
        } else {
            FATBIN_COMP_UNKNOWN
        };

        self.cur = rec_end;
        Some(FatbinRecordInfo {
            payload_offset: payload_offset as u64,
            payload_size,
            uncompressed_size,
            header_size: ehsz,
            compressed_size,
            arch,
            kind,
            compression,
            has_elf_magic,
        })
    }
}

/// Selects the highest-arch ELF/cubin record with `arch <= max_arch`, matching
/// `extract_cubin_from_fatbin` in `gcl_nvcuda.c` lines 1531-1541.
pub fn select_best_cubin(fb: &[u8], max_arch: u32) -> Option<FatbinRecordInfo> {
    let iter = FatbinRecordIter::new(fb)?;
    let mut best: Option<FatbinRecordInfo> = None;
    let mut best_sm = 0u32;
    for rec in iter {
        if rec.kind == FATBIN_KIND_ELF
            && rec.payload_size >= FATBIN_REC_HDR_MIN_SIZE as u64
            && rec.arch <= max_arch
            && rec.arch >= best_sm
        {
            best_sm = rec.arch;
            best = Some(rec);
        }
    }
    best
}

/// Probes whether `fb` contains a lazy compressed cubin (`uncompressed_size >= 1 MiB`)
/// with `arch <= max_arch`, matching `probe_lazy_fatbin` in `gcl_nvcuda.c` lines 3545-3583.
pub fn probe_lazy_fatbin(fb: &[u8], max_arch: u32) -> Option<FatbinRecordInfo> {
    let best = select_best_cubin(fb, max_arch)?;
    if best.uncompressed_size < LAZY_FATBIN_MIN_UNCOMP || best.has_elf_magic != 0 {
        return None;
    }
    Some(best)
}

/// Seeded FNV-1a 64-bit hash matching `gcl_fnv1a64` (`gcl_nvcuda.c:3599`).
#[inline]
pub const fn fnv1a64_seeded(bytes: &[u8], seed: u64) -> u64 {
    let mut h = FNV1A64_OFFSET_BASIS ^ seed;
    let mut i = 0usize;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(FNV1A64_PRIME);
        i += 1;
    }
    h
}

/// Standard FNV-1a 64-bit hash over `bytes`.
#[inline]
pub const fn fnv1a64(bytes: &[u8]) -> u64 {
    fnv1a64_seeded(bytes, 0)
}

/// FNV-1a 64-bit hash over a NUL-terminated byte slice (stopping at the first `0` byte),
/// remapping a zero result to `1` to match `fnv1a64` (`gcl_nvcuda.c:3883`).
#[inline]
pub const fn fnv1a64_cstr(bytes: &[u8]) -> u64 {
    let mut h = FNV1A64_OFFSET_BASIS;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == 0 {
            break;
        }
        h ^= b as u64;
        h = h.wrapping_mul(FNV1A64_PRIME);
        i += 1;
    }
    if h == 0 { 1 } else { h }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Elf64SectionInfo {
    pub sh_flags: u64,
    pub sh_addr: u64,
    pub sh_offset: u64,
    pub sh_size: u64,
    pub sh_addralign: u64,
    pub sh_entsize: u64,
    pub sh_name: u32,
    pub sh_type: u32,
    pub sh_link: u32,
    pub sh_info: u32,
    pub index: u32,
    pub _pad: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Elf64SymbolInfo {
    pub st_value: u64,
    pub st_size: u64,
    pub sec_offset: u64,
    pub sec_size: u64,
    pub sec_type: u32,
    pub st_shndx: u16,
    pub st_info: u8,
    pub is_constant3: u8,
}

const _: () = {
    assert!(core::mem::size_of::<FatbinHeader>() == 16);
    assert!(core::mem::size_of::<FatbinRecordInfo>() == 40);
    assert!(core::mem::size_of::<Elf64SectionInfo>() == 72);
    assert!(core::mem::size_of::<Elf64SymbolInfo>() == 40);
};

const SHT_SYMTAB: u32 = 2;
const SHT_NOBITS: u32 = 8;
const ELF64_SYM_MIN_SIZE: usize = 24;

fn validate_elf64_sh_table(elf: &[u8]) -> Option<(usize, usize, usize, &[u8])> {
    if elf.len() < ELF64_EHDR_SIZE {
        return None;
    }
    if elf[0..4] != ELF_MAGIC_BYTES || elf[4] != ELFCLASS64 || elf[5] != ELFDATA2LSB {
        return None;
    }
    let e_shoff = usize::try_from(read_u64_le(elf, 40)?).ok()?;
    let e_shentsize = read_u16_le(elf, 58)? as usize;
    let e_shnum = read_u16_le(elf, 60)? as usize;
    let e_shstrndx = read_u16_le(elf, 62)? as usize;

    if e_shoff < ELF64_EHDR_SIZE
        || e_shentsize < ELF64_SHDR_SIZE
        || e_shnum == 0
        || e_shstrndx >= e_shnum
    {
        return None;
    }
    let sh_table_bytes = e_shnum.checked_mul(e_shentsize)?;
    let sh_table_end = e_shoff.checked_add(sh_table_bytes)?;
    if sh_table_end > elf.len() {
        return None;
    }
    let shstr_hdr_off = e_shoff.checked_add(e_shstrndx.checked_mul(e_shentsize)?)?;
    let shstr_off = usize::try_from(read_u64_le(elf, shstr_hdr_off.checked_add(24)?)?).ok()?;
    let shstr_size = usize::try_from(read_u64_le(elf, shstr_hdr_off.checked_add(32)?)?).ok()?;
    let shstr_end = shstr_off.checked_add(shstr_size)?;
    let shstr = elf.get(shstr_off..shstr_end)?;
    Some((e_shoff, e_shentsize, e_shnum, shstr))
}

#[inline]
fn cstr_at(strtab: &[u8], off: usize) -> Option<&[u8]> {
    let tail = strtab.get(off..)?;
    let nul_pos = tail.iter().position(|&b| b == 0)?;
    Some(&tail[..nul_pos])
}

/// Finds an ELF64 little-endian section by exact name, strictly validating the ELF header,
/// section header table bounds, `e_shstrndx`, string table bounds, and NUL termination.
pub fn find_elf64_section_by_name(elf: &[u8], name: &[u8]) -> Option<Elf64SectionInfo> {
    let (e_shoff, e_shentsize, e_shnum, shstr) = validate_elf64_sh_table(elf)?;

    for i in 0..e_shnum {
        let off = e_shoff.checked_add(i.checked_mul(e_shentsize)?)?;
        let sh_name = read_u32_le(elf, off)?;
        let sec_name = cstr_at(shstr, sh_name as usize)?;
        if sec_name == name {
            let sh_type = read_u32_le(elf, off.checked_add(4)?)?;
            let sh_offset = read_u64_le(elf, off.checked_add(24)?)?;
            let sh_size = read_u64_le(elf, off.checked_add(32)?)?;
            if sh_type != SHT_NOBITS {
                let data_off = usize::try_from(sh_offset).ok()?;
                let data_sz = usize::try_from(sh_size).ok()?;
                let data_end = data_off.checked_add(data_sz)?;
                if data_end > elf.len() {
                    return None;
                }
            }
            return Some(Elf64SectionInfo {
                sh_flags: read_u64_le(elf, off.checked_add(8)?)?,
                sh_addr: read_u64_le(elf, off.checked_add(16)?)?,
                sh_offset,
                sh_size,
                sh_addralign: read_u64_le(elf, off.checked_add(48)?)?,
                sh_entsize: read_u64_le(elf, off.checked_add(56)?)?,
                sh_name,
                sh_type,
                sh_link: read_u32_le(elf, off.checked_add(40)?)?,
                sh_info: read_u32_le(elf, off.checked_add(44)?)?,
                index: i as u32,
                _pad: 0,
            });
        }
    }
    None
}

/// Scans all `SHT_SYMTAB` sections in an ELF64 image, populating `bloom` with non-empty symbol
/// name hashes and returning the count of non-empty symbols (`cuModuleGetGlobal_v2`).
pub fn elf64_populate_sym_bloom(elf: &[u8], bloom: &mut [u64; 2]) -> u32 {
    let Some((e_shoff, e_shentsize, e_shnum, _shstr)) = validate_elf64_sh_table(elf) else {
        return 0;
    };
    let mut count = 0u32;
    for s in 0..e_shnum {
        let Some(off) = e_shoff.checked_add(s.checked_mul(e_shentsize).unwrap_or(usize::MAX)) else {
            continue;
        };
        if read_u32_le(elf, off + 4) != Some(SHT_SYMTAB) {
            continue;
        }
        let Some(entsz) = read_u64_le(elf, off + 56).and_then(|v| usize::try_from(v).ok()) else {
            continue;
        };
        let Some(link) = read_u32_le(elf, off + 40).map(|v| v as usize) else {
            continue;
        };
        if entsz < ELF64_SYM_MIN_SIZE || link >= e_shnum {
            continue;
        }
        let (Some(sym_off), Some(sym_sz)) = (
            read_u64_le(elf, off + 24).and_then(|v| usize::try_from(v).ok()),
            read_u64_le(elf, off + 32).and_then(|v| usize::try_from(v).ok()),
        ) else {
            continue;
        };
        let Some(symtab) = sym_off.checked_add(sym_sz).and_then(|e| elf.get(sym_off..e)) else {
            continue;
        };
        let str_hdr = e_shoff + link * e_shentsize;
        let (Some(str_off), Some(str_sz)) = (
            read_u64_le(elf, str_hdr + 24).and_then(|v| usize::try_from(v).ok()),
            read_u64_le(elf, str_hdr + 32).and_then(|v| usize::try_from(v).ok()),
        ) else {
            continue;
        };
        let Some(strtab) = str_off.checked_add(str_sz).and_then(|e| elf.get(str_off..e)) else {
            continue;
        };
        let nsyms = symtab.len() / entsz;
        for k in 0..nsyms {
            let soff = k * entsz;
            let Some(st_name) = read_u32_le(symtab, soff) else {
                continue;
            };
            if let Some(sname) = cstr_at(strtab, st_name as usize)
                && !sname.is_empty()
            {
                crate::um_qmd::bloom_add(bloom, fnv1a64_cstr(sname));
                count = count.saturating_add(1);
            }
        }
    }
    count
}

/// Finds an exact symbol in any `SHT_SYMTAB` section of an ELF64 cubin with full bounds validation.
pub fn elf64_find_symbol(elf: &[u8], name: &[u8]) -> Option<Elf64SymbolInfo> {
    let (e_shoff, e_shentsize, e_shnum, shstr) = validate_elf64_sh_table(elf)?;
    for s in 0..e_shnum {
        let off = e_shoff.checked_add(s.checked_mul(e_shentsize)?)?;
        if read_u32_le(elf, off + 4) != Some(SHT_SYMTAB) {
            continue;
        }
        let Some(entsz) = read_u64_le(elf, off + 56).and_then(|v| usize::try_from(v).ok()) else {
            continue;
        };
        let Some(link) = read_u32_le(elf, off + 40).map(|v| v as usize) else {
            continue;
        };
        if entsz < ELF64_SYM_MIN_SIZE || link >= e_shnum {
            continue;
        }
        let (Some(sym_off), Some(sym_sz)) = (
            read_u64_le(elf, off + 24).and_then(|v| usize::try_from(v).ok()),
            read_u64_le(elf, off + 32).and_then(|v| usize::try_from(v).ok()),
        ) else {
            continue;
        };
        let Some(symtab) = sym_off.checked_add(sym_sz).and_then(|e| elf.get(sym_off..e)) else {
            continue;
        };
        let str_hdr = e_shoff + link * e_shentsize;
        let (Some(str_off), Some(str_sz)) = (
            read_u64_le(elf, str_hdr + 24).and_then(|v| usize::try_from(v).ok()),
            read_u64_le(elf, str_hdr + 32).and_then(|v| usize::try_from(v).ok()),
        ) else {
            continue;
        };
        let Some(strtab) = str_off.checked_add(str_sz).and_then(|e| elf.get(str_off..e)) else {
            continue;
        };
        let nsyms = symtab.len() / entsz;
        for k in 0..nsyms {
            let soff = k * entsz;
            let Some(st_name) = read_u32_le(symtab, soff) else {
                continue;
            };
            let Some(sname) = cstr_at(strtab, st_name as usize) else {
                continue;
            };
            if sname != name {
                continue;
            }
            let st_info = *symtab.get(soff + 4)?;
            let st_shndx = read_u16_le(symtab, soff + 6)?;
            let st_value = read_u64_le(symtab, soff + 8)?;
            let st_size = read_u64_le(symtab, soff + 16)?;

            let mut sec_type = 0u32;
            let mut sec_offset = 0u64;
            let mut sec_size = 0u64;
            let mut is_constant3 = 0u8;
            if (st_shndx as usize) < e_shnum {
                let thdr = e_shoff + (st_shndx as usize) * e_shentsize;
                let t_name = read_u32_le(elf, thdr)?;
                sec_type = read_u32_le(elf, thdr + 4)?;
                sec_offset = read_u64_le(elf, thdr + 24)?;
                sec_size = read_u64_le(elf, thdr + 32)?;
                if sec_type != SHT_NOBITS {
                    let doff = usize::try_from(sec_offset).ok()?;
                    let dsz = usize::try_from(sec_size).ok()?;
                    if doff.checked_add(dsz).is_none_or(|e| e > elf.len()) {
                        return None;
                    }
                }
                if cstr_at(shstr, t_name as usize) == Some(b".nv.constant3") {
                    is_constant3 = 1;
                }
            }
            return Some(Elf64SymbolInfo {
                st_value,
                st_size,
                sec_offset,
                sec_size,
                sec_type,
                st_shndx,
                st_info,
                is_constant3,
            });
        }
    }
    None
}


pub const R_CUDA_ABS32_32: u32 = 0x37;
pub const R_CUDA_ABS32_LO_32: u32 = 0x38;
pub const R_CUDA_ABS32_HI_32: u32 = 0x39;

/// Applies .rel.text.<kernel> / .rela.text.<kernel> SASS relocations
/// (R_CUDA_ABS32_32, R_CUDA_ABS32_LO_32, R_CUDA_ABS32_HI_32) in place.
/// resolve_sym receives (st_name_offset_in_strtab, name_slice_without_nul) and returns the GPU VA.
pub fn patch_sass_relocs<F>(
    rel_bytes: &[u8],
    entsize: usize,
    is_rela: bool,
    symtab: &[u8],
    sym_entsize: usize,
    strtab: &[u8],
    text: &mut [u8],
    mut resolve_sym: F,
) -> u32
where
    F: FnMut(usize, &[u8]) -> Option<u64>,
{
    let min_rel = if is_rela { 24usize } else { 16usize };
    let esz = if entsize >= min_rel { entsize } else { min_rel };
    if sym_entsize < 24 || rel_bytes.len() < esz {
        return 0;
    }
    let nsyms = symtab.len() / sym_entsize;
    let nrel = rel_bytes.len() / esz;
    let mut applied: u32 = 0;

    for k in 0..nrel {
        let base = k * esz;
        let roff = u64::from_le_bytes(rel_bytes[base..base + 8].try_into().unwrap());
        let rinfo = u64::from_le_bytes(rel_bytes[base + 8..base + 16].try_into().unwrap());
        let radd = if is_rela {
            i64::from_le_bytes(rel_bytes[base + 16..base + 24].try_into().unwrap())
        } else {
            0i64
        };
        let symi = (rinfo >> 32) as usize;
        let rtype = (rinfo & 0xFFFF_FFFF) as u32;
        if symi >= nsyms {
            continue;
        }
        if rtype != R_CUDA_ABS32_32 && rtype != R_CUDA_ABS32_LO_32 && rtype != R_CUDA_ABS32_HI_32 {
            continue;
        }
        let Ok(roff_us) = usize::try_from(roff) else {
            continue;
        };
        let Some(end_off) = roff_us.checked_add(8) else {
            continue;
        };
        if end_off > text.len() {
            continue;
        }
        let sbase = symi * sym_entsize;
        let st_name = u32::from_le_bytes(symtab[sbase..sbase + 4].try_into().unwrap()) as usize;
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
        let target = gva.wrapping_add(radd as u64);
        let orig_imm = u32::from_le_bytes(text[roff_us + 4..roff_us + 8].try_into().unwrap());
        let val32 = if rtype == R_CUDA_ABS32_HI_32 {
            ((target >> 32) as u32).wrapping_add(orig_imm)
        } else {
            (target as u32).wrapping_add(orig_imm)
        };
        text[roff_us + 4..roff_us + 8].copy_from_slice(&val32.to_le_bytes());
        applied = applied.saturating_add(1);
    }
    applied
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_fatbin_rec(
        buf: &mut Vec<u8>,
        kind: u16,
        arch: u32,
        comp_sz: u32,
        uncomp: u64,
        payload: &[u8],
    ) {
        let mut hdr = [0u8; 64];
        hdr[0..2].copy_from_slice(&kind.to_le_bytes());
        hdr[4..8].copy_from_slice(&64u32.to_le_bytes());
        hdr[8..16].copy_from_slice(&(payload.len() as u64).to_le_bytes());
        hdr[16..20].copy_from_slice(&comp_sz.to_le_bytes());
        hdr[28..32].copy_from_slice(&arch.to_le_bytes());
        hdr[56..64].copy_from_slice(&uncomp.to_le_bytes());
        buf.extend_from_slice(&hdr);
        buf.extend_from_slice(payload);
    }

    fn build_fatbin(records: &[(u16, u32, u32, u64, Vec<u8>)]) -> Vec<u8> {
        let mut body = Vec::new();
        for (kind, arch, comp_sz, uncomp, payload) in records {
            push_fatbin_rec(&mut body, *kind, *arch, *comp_sz, *uncomp, payload);
        }
        let mut out = Vec::with_capacity(16 + body.len());
        out.extend_from_slice(&FATBIN_MAGIC.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(&(body.len() as u64).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    fn build_elf64(sections: &[(&[u8], u32, u64, u64, u64, u64)], terminate_last: bool) -> Vec<u8> {
        let mut shstr = vec![0u8];
        let mut name_offs = Vec::new();
        for (idx, (nm, ..)) in sections.iter().enumerate() {
            name_offs.push(shstr.len() as u32);
            shstr.extend_from_slice(nm);
            if terminate_last || idx + 1 < sections.len() {
                shstr.push(0);
            }
        }
        let shstr_name_off = shstr.len() as u32;
        if terminate_last {
            shstr.extend_from_slice(b".shstrtab\0");
        } else {
            shstr.extend_from_slice(b".shstrtab");
        }

        let shstr_off = 64u64;
        let shstr_sz = shstr.len() as u64;
        let shoff = shstr_off + shstr_sz;
        let shnum = 1 + sections.len() + 1;
        let shstrndx = (shnum - 1) as u16;

        let mut out = vec![0u8; 64];
        out[0..4].copy_from_slice(&ELF_MAGIC_BYTES);
        out[4] = ELFCLASS64;
        out[5] = ELFDATA2LSB;
        out[40..48].copy_from_slice(&shoff.to_le_bytes());
        out[58..60].copy_from_slice(&64u16.to_le_bytes());
        out[60..62].copy_from_slice(&(shnum as u16).to_le_bytes());
        out[62..64].copy_from_slice(&shstrndx.to_le_bytes());
        out.extend_from_slice(&shstr);

        // Null section 0
        out.extend_from_slice(&[0u8; 64]);
        for (i, (_, ty, flags, addr, off, sz)) in sections.iter().enumerate() {
            let mut sh = [0u8; 64];
            sh[0..4].copy_from_slice(&name_offs[i].to_le_bytes());
            sh[4..8].copy_from_slice(&ty.to_le_bytes());
            sh[8..16].copy_from_slice(&flags.to_le_bytes());
            sh[16..24].copy_from_slice(&addr.to_le_bytes());
            sh[24..32].copy_from_slice(&off.to_le_bytes());
            sh[32..40].copy_from_slice(&sz.to_le_bytes());
            out.extend_from_slice(&sh);
        }
        // .shstrtab
        let mut sh = [0u8; 64];
        sh[0..4].copy_from_slice(&shstr_name_off.to_le_bytes());
        sh[4..8].copy_from_slice(&3u32.to_le_bytes()); // SHT_STRTAB
        sh[24..32].copy_from_slice(&shstr_off.to_le_bytes());
        sh[32..40].copy_from_slice(&shstr_sz.to_le_bytes());
        out.extend_from_slice(&sh);
        // Ensure backing file bytes cover test section ranges up to 0x400
        if out.len() < 0x400 {
            out.resize(0x400, 0);
        }
        out
    }

    #[test]
    fn detect_formats_and_wrapper_ptr() {
        assert_eq!(detect_fatbin_format(&[]), FATBIN_FORMAT_UNKNOWN);
        assert_eq!(
            detect_fatbin_format(&[0x7f, b'E', b'L']),
            FATBIN_FORMAT_UNKNOWN
        );
        assert_eq!(
            detect_fatbin_format(&ELF_MAGIC.to_le_bytes()),
            FATBIN_FORMAT_ELF
        );
        assert_eq!(
            detect_fatbin_format(&FATBIN_MAGIC.to_le_bytes()),
            FATBIN_FORMAT_FATBIN
        );

        let mut wrap = [0u8; 16];
        wrap[0..4].copy_from_slice(&FATBIN_WRAPPER_MAGIC.to_le_bytes());
        wrap[8..16].copy_from_slice(&0x0000_7ff7_1234_5678u64.to_le_bytes());
        assert_eq!(detect_fatbin_format(&wrap), FATBIN_FORMAT_WRAPPER);
        assert_eq!(read_wrapper_target_ptr(&wrap), Some(0x0000_7ff7_1234_5678));
        assert_eq!(read_wrapper_target_ptr(&wrap[..12]), None);
    }

    #[test]
    fn fatbin_walk_select_and_compression() {
        let mut elf_pay = vec![0u8; 80];
        elf_pay[..4].copy_from_slice(&ELF_MAGIC_BYTES);

        let mut zstd_pay = vec![0xAAu8; 96];
        zstd_pay[..4].copy_from_slice(&ZSTD_MAGIC);

        let lz4_pay = vec![0xBBu8; 72];

        let fb = build_fatbin(&[
            (FATBIN_KIND_PTX, 75, 0, 0, vec![b'.'; 64]),
            (FATBIN_KIND_ELF, 75, 0, 0, elf_pay.clone()),
            (FATBIN_KIND_ELF, 86, 96, 2u64 << 20, zstd_pay.clone()),
            (FATBIN_KIND_ELF, 90, 72, 128, lz4_pay.clone()),
        ]);

        let hdr = parse_fatbin_header(&fb).unwrap();
        assert_eq!(hdr.magic, FATBIN_MAGIC);
        assert_eq!(hdr.header_size, 16);

        let recs: Vec<_> = FatbinRecordIter::new(&fb).unwrap().collect();
        assert_eq!(recs.len(), 4);
        assert_eq!(recs[1].compression, FATBIN_COMP_NONE);
        assert_eq!(recs[1].has_elf_magic, 1);
        assert_eq!(recs[1].payload(&fb).unwrap(), elf_pay.as_slice());

        assert_eq!(recs[2].compression, FATBIN_COMP_ZSTD);
        assert_eq!(recs[2].has_elf_magic, 0);
        assert_eq!(recs[2].arch, 86);

        assert_eq!(recs[3].compression, FATBIN_COMP_LZ4);
        assert_eq!(recs[3].arch, 90);

        let best86 = select_best_cubin(&fb, 86).unwrap();
        assert_eq!(best86.arch, 86);
        let best80 = select_best_cubin(&fb, 80).unwrap();
        assert_eq!(best80.arch, 75);
        assert!(select_best_cubin(&fb, 70).is_none());

        let lazy = probe_lazy_fatbin(&fb, 86).unwrap();
        assert_eq!(lazy.arch, 86);
        assert_eq!(lazy.compression, FATBIN_COMP_ZSTD);
        assert!(probe_lazy_fatbin(&fb, 80).is_none()); // sm_75 is uncompressed
    }

    #[test]
    fn fatbin_rejects_malformed_and_overflow() {
        // Header too short
        let mut bad = [0u8; 16];
        bad[0..4].copy_from_slice(&FATBIN_MAGIC.to_le_bytes());
        bad[6..8].copy_from_slice(&8u16.to_le_bytes());
        assert!(parse_fatbin_header(&bad).is_none());

        // fat_size overflow
        bad[6..8].copy_from_slice(&16u16.to_le_bytes());
        bad[8..16].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(parse_fatbin_header(&bad).is_none());

        // Record header_size == 0 stops iteration cleanly
        let mut rec = [0u8; 64];
        rec[0..2].copy_from_slice(&FATBIN_KIND_ELF.to_le_bytes());
        let mut fb = Vec::new();
        fb.extend_from_slice(&FATBIN_MAGIC.to_le_bytes());
        fb.extend_from_slice(&1u16.to_le_bytes());
        fb.extend_from_slice(&16u16.to_le_bytes());
        fb.extend_from_slice(&64u64.to_le_bytes());
        fb.extend_from_slice(&rec);
        assert_eq!(FatbinRecordIter::new(&fb).unwrap().count(), 0);

        // Record payload_size overflowing usize/bounds stops iteration cleanly
        fb[16 + 4..16 + 8].copy_from_slice(&64u32.to_le_bytes());
        fb[16 + 8..16 + 16].copy_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(FatbinRecordIter::new(&fb).unwrap().count(), 0);

        // Record header_size smaller than 64 stops cleanly
        fb[16 + 4..16 + 8].copy_from_slice(&32u32.to_le_bytes());
        fb[16 + 8..16 + 16].copy_from_slice(&0u64.to_le_bytes());
        assert_eq!(FatbinRecordIter::new(&fb).unwrap().count(), 0);

        // Truncated record header within fat_size
        let mut trunc = Vec::new();
        trunc.extend_from_slice(&FATBIN_MAGIC.to_le_bytes());
        trunc.extend_from_slice(&1u16.to_le_bytes());
        trunc.extend_from_slice(&16u16.to_le_bytes());
        trunc.extend_from_slice(&32u64.to_le_bytes());
        trunc.extend_from_slice(&[0u8; 32]);
        assert_eq!(FatbinRecordIter::new(&trunc).unwrap().count(), 0);
    }

    #[test]
    fn fnv1a64_vectors() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
        assert_eq!(fnv1a64_cstr(b"foobar\0ignored"), 0x8594_4171_f739_67e8);
        assert_eq!(fnv1a64_cstr(b"\0abc"), FNV1A64_OFFSET_BASIS);
        assert_ne!(fnv1a64_seeded(b"kernel", 86), fnv1a64_seeded(b"kernel", 75));
    }

    #[test]
    fn elf64_find_section_valid_and_malformed() {
        let elf = build_elf64(
            &[
                (b".text.foo", 1, 6, 0, 0x100, 0x200),
                (b".nv.info.foo", 0x7000_0000, 0, 0, 0x300, 0x40),
            ],
            true,
        );
        let s1 = find_elf64_section_by_name(&elf, b".text.foo").unwrap();
        assert_eq!(s1.index, 1);
        assert_eq!(s1.sh_type, 1);
        assert_eq!(s1.sh_flags, 6);
        assert_eq!(s1.sh_offset, 0x100);
        assert_eq!(s1.sh_size, 0x200);

        let s2 = find_elf64_section_by_name(&elf, b".nv.info.foo").unwrap();
        assert_eq!(s2.index, 2);
        assert_eq!(s2.sh_offset, 0x300);
        assert_eq!(s2.sh_size, 0x40);

        assert!(find_elf64_section_by_name(&elf, b".missing").is_none());

        // Truncated header
        assert!(find_elf64_section_by_name(&elf[..63], b".text.foo").is_none());

        // Wrong class (32-bit)
        let mut bad_class = elf.clone();
        bad_class[4] = 1;
        assert!(find_elf64_section_by_name(&bad_class, b".text.foo").is_none());

        // Wrong endianness (big-endian)
        let mut bad_endian = elf.clone();
        bad_endian[5] = 2;
        assert!(find_elf64_section_by_name(&bad_endian, b".text.foo").is_none());

        // Overflowing e_shoff
        let mut bad_shoff = elf.clone();
        bad_shoff[40..48].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(find_elf64_section_by_name(&bad_shoff, b".text.foo").is_none());

        // Bad e_shentsize
        let mut bad_ent = elf.clone();
        bad_ent[58..60].copy_from_slice(&32u16.to_le_bytes());
        assert!(find_elf64_section_by_name(&bad_ent, b".text.foo").is_none());

        // Out-of-range e_shstrndx
        let mut bad_strndx = elf.clone();
        bad_strndx[62..64].copy_from_slice(&99u16.to_le_bytes());
        assert!(find_elf64_section_by_name(&bad_strndx, b".text.foo").is_none());

        // Unterminated string table entry
        let bad_term = build_elf64(&[(b".text.foo", 1, 6, 0, 0x100, 0x200)], false);
        assert!(find_elf64_section_by_name(&bad_term, b".text.foo").is_none());

        // Non-NOBITS section whose sh_offset + sh_size exceeds elf.len() is rejected,
        // while SHT_NOBITS (8, e.g. .nv.shared.*) is allowed.
        let oob_elf = build_elf64(
            &[
                (b".text.oob", 1, 6, 0, 0x100, 0x10_000),
                (b".nv.shared.ok", 8, 3, 0, 0x99999, 0x4000),
            ],
            true,
        );
        assert!(find_elf64_section_by_name(&oob_elf, b".text.oob").is_none());
        assert_eq!(find_elf64_section_by_name(&oob_elf, b".nv.shared.ok").unwrap().sh_size, 0x4000);
    }

    #[test]
    fn elf64_sym_bloom_and_symbol_lookup() {
        let mut elf = build_elf64(
            &[
                (b".nv.constant3", 1, 2, 0, 0x300, 64),
                (b".strtab", 3, 0, 0, 0x340, 32),
                (b".symtab", 2, 0, 0, 0x360, 48),
            ],
            true,
        );
        // Patch .symtab sh_link = 2 (.strtab) and sh_entsize = 24
        // Layout in build_elf64: ehdr(64) + shstrtab + sh[0] + sh[1](.nv.constant3) + sh[2](.strtab) + sh[3](.symtab)
        let e_shoff = u64::from_le_bytes(elf[40..48].try_into().unwrap()) as usize;
        let sym_sh = e_shoff + 3 * 64;
        elf[sym_sh + 40..sym_sh + 44].copy_from_slice(&2u32.to_le_bytes());
        elf[sym_sh + 56..sym_sh + 64].copy_from_slice(&24u64.to_le_bytes());
        // Populate .strtab at 0x340: "\0c_table\0"
        elf[0x341..0x349].copy_from_slice(b"c_table\0");
        // Populate sym[1] at 0x360 + 24: st_name=1, st_info=0x11 (STB_GLOBAL|STT_OBJECT), st_shndx=1, st_value=16, st_size=32
        let s1 = 0x360 + 24;
        elf[s1..s1 + 4].copy_from_slice(&1u32.to_le_bytes());
        elf[s1 + 4] = 0x11;
        elf[s1 + 6..s1 + 8].copy_from_slice(&1u16.to_le_bytes());
        elf[s1 + 8..s1 + 16].copy_from_slice(&16u64.to_le_bytes());
        elf[s1 + 16..s1 + 24].copy_from_slice(&32u64.to_le_bytes());

        let mut bloom = [0u64; 2];
        assert_eq!(elf64_populate_sym_bloom(&elf, &mut bloom), 1);
        assert!(crate::um_qmd::bloom_may_have(&bloom, fnv1a64_cstr(b"c_table\0")));

        let sym = elf64_find_symbol(&elf, b"c_table").unwrap();
        assert_eq!(sym.is_constant3, 1);
        assert_eq!(sym.st_value, 16);
        assert_eq!(sym.st_size, 32);
        assert_eq!(sym.sec_offset, 0x300);
        assert_eq!(sym.sec_size, 64);
        assert!(elf64_find_symbol(&elf, b"missing").is_none());
    }

    #[test]
    fn patch_sass_relocs_rel_and_rela_abs32_lo_hi() {
        let strtab = b"\0lut_sp\0";
        let mut symtab = [0u8; 48];
        // sym[1].st_name = 1 ("lut_sp")
        symtab[24..28].copy_from_slice(&1u32.to_le_bytes());

        // Two .rela entries: LO_32 at off=0 (addend=+0x10), HI_32 at off=8 (addend=+0x10)
        let mut rela = [0u8; 48];
        // entry 0: roff=0, sym=1, type=R_CUDA_ABS32_LO_32 (0x38), addend=0x10
        rela[0..8].copy_from_slice(&0u64.to_le_bytes());
        rela[8..16].copy_from_slice(&((1u64 << 32) | (R_CUDA_ABS32_LO_32 as u64)).to_le_bytes());
        rela[16..24].copy_from_slice(&0x10i64.to_le_bytes());
        // entry 1: roff=8, sym=1, type=R_CUDA_ABS32_HI_32 (0x39), addend=0x10
        rela[24..32].copy_from_slice(&8u64.to_le_bytes());
        rela[32..40].copy_from_slice(&((1u64 << 32) | (R_CUDA_ABS32_HI_32 as u64)).to_le_bytes());
        rela[40..48].copy_from_slice(&0x10i64.to_le_bytes());

        let mut text = [0u8; 16];
        // Pre-seed orig_imm = 4 at off=0
        text[4..8].copy_from_slice(&4u32.to_le_bytes());

        let patched = patch_sass_relocs(&rela, 24, true, &symtab, 24, strtab, &mut text, |_, name| {
            if name == b"lut_sp" { Some(0x0000_0080_1234_5600) } else { None }
        });
        assert_eq!(patched, 2);
        assert_eq!(u32::from_le_bytes(text[4..8].try_into().unwrap()), 0x1234_5614);
        assert_eq!(u32::from_le_bytes(text[12..16].try_into().unwrap()), 0x0000_0080);

        // Malformed/OOB reloc is safely ignored
        let mut bad_rel = [0u8; 16];
        bad_rel[0..8].copy_from_slice(&0x100u64.to_le_bytes());
        bad_rel[8..16].copy_from_slice(&((1u64 << 32) | (R_CUDA_ABS32_32 as u64)).to_le_bytes());
        assert_eq!(patch_sass_relocs(&bad_rel, 16, false, &symtab, 24, strtab, &mut text, |_, _| Some(0x1000)), 0);
    }
}