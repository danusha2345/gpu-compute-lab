//! AMDGPU HSACO (ELF64 `EM_AMDGPU = 0xE0`) code-object parser, symbol resolver, and builder.
//!
//! Supports ELF64 little-endian AMDGPU code objects (`e_machine == 0x00E0` / `EM_AMDGPU`)
//! for RDNA2/RDNA3/RDNA4 (wave32/wave64) and CDNA2/CDNA3 MI300X (wave64).

use std::fmt;

pub const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];
pub const ELFCLASS64: u8 = 2;
pub const ELFDATA2LSB: u8 = 1;
pub const EM_NONE: u16 = 0x00;
/// AMDGPU ELF machine type (`EM_AMDGPU = 224 = 0xE0`).
pub const EM_AMDGPU: u16 = 0xE0;

pub const SHT_NULL: u32 = 0;
pub const SHT_PROGBITS: u32 = 1;
pub const SHT_SYMTAB: u32 = 2;
pub const SHT_STRTAB: u32 = 3;
pub const SHT_NOTE: u32 = 7;

pub const SHF_ALLOC: u64 = 0x2;
pub const SHF_EXECINSTR: u64 = 0x4;

const ELF64_EHDR_SIZE: usize = 64;
const ELF64_SHDR_SIZE: usize = 64;
const ELF64_SYM_SIZE: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HsacoError {
    TooShort { expected: usize, actual: usize },
    InvalidMagic,
    UnsupportedClass(u8),
    UnsupportedEndianness(u8),
    UnsupportedMachine(u16),
    InvalidSectionHeaderTable,
    InvalidSectionBounds { index: usize },
    InvalidStringTable,
    InvalidMetadataUtf8,
    InvalidMetadataSyntax(String),
}

impl fmt::Display for HsacoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort { expected, actual } => {
                write!(f, "HSACO image too short: expected >= {expected} bytes, got {actual}")
            }
            Self::InvalidMagic => write!(f, "invalid ELF magic"),
            Self::UnsupportedClass(c) => write!(f, "unsupported ELF class {c} (expected ELFCLASS64)"),
            Self::UnsupportedEndianness(d) => {
                write!(f, "unsupported ELF endianness {d} (expected ELFDATA2LSB)")
            }
            Self::UnsupportedMachine(m) => {
                write!(f, "unsupported ELF machine 0x{m:04X} (expected 0x00E0 EM_AMDGPU)")
            }
            Self::InvalidSectionHeaderTable => write!(f, "invalid ELF64 section header table"),
            Self::InvalidSectionBounds { index } => {
                write!(f, "section {index} exceeds ELF64 image bounds")
            }
            Self::InvalidStringTable => write!(f, "invalid ELF64 string table"),
            Self::InvalidMetadataUtf8 => write!(f, "AMDGPU metadata section is not valid UTF-8"),
            Self::InvalidMetadataSyntax(msg) => write!(f, "invalid AMDGPU metadata: {msg}"),
        }
    }
}

impl std::error::Error for HsacoError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HsacoKernelArg {
    pub name: String,
    pub offset: u32,
    pub size: u32,
    pub value_kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HsacoKernelDesc {
    pub kernel_name: String,
    pub group_segment_size: u32,
    pub private_segment_size: u32,
    pub kernarg_size: u32,
    pub wavefront_size: u32,
    pub sgpr_count: u32,
    pub vgpr_count: u32,
    pub kernel_object_offset: u64,
    pub code: Vec<u8>,
    pub args: Vec<HsacoKernelArg>,
}

impl Default for HsacoKernelDesc {
    fn default() -> Self {
        Self {
            kernel_name: String::new(),
            group_segment_size: 0,
            private_segment_size: 0,
            kernarg_size: 0,
            wavefront_size: 64,
            sgpr_count: 32,
            vgpr_count: 32,
            kernel_object_offset: 0,
            code: Vec::new(),
            args: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HsacoSymbol {
    pub name: String,
    pub value: u64,
    pub size: u64,
    pub section_index: u16,
    pub info: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HsacoModule {
    pub machine: u16,
    pub target_triple: String,
    pub kernels: Vec<HsacoKernelDesc>,
    pub symbols: Vec<HsacoSymbol>,
}

impl HsacoModule {
    pub fn kernel(&self, name: &str) -> Option<&HsacoKernelDesc> {
        self.kernels.iter().find(|k| k.kernel_name == name)
    }

    pub fn resolve_symbol(&self, name: &str) -> Option<&HsacoSymbol> {
        self.symbols.iter().find(|s| s.name == name)
    }
}

fn read_u16(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(off..off + 2)?.try_into().ok()?))
}

fn read_u32(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

fn read_u64(b: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(off..off + 8)?.try_into().ok()?))
}

fn read_cstr(strtab: &[u8], offset: usize) -> Result<String, HsacoError> {
    let tail = strtab.get(offset..).ok_or(HsacoError::InvalidStringTable)?;
    let end = tail
        .iter()
        .position(|&c| c == 0)
        .ok_or(HsacoError::InvalidStringTable)?;
    let s = std::str::from_utf8(&tail[..end]).map_err(|_| HsacoError::InvalidStringTable)?;
    Ok(s.to_string())
}

#[derive(Debug, Clone)]
struct SectionSlice<'a> {
    name: String,
    sh_type: u32,
    sh_link: u32,
    sh_addr: u64,
    data: &'a [u8],
}

/// Parse AMDGPU kernel metadata lines (`kernel:<name> wave=<w> lds=<g> scratch=<p> kernarg=<k> sgpr=<s> vgpr=<v> off=<o> size=<sz>`).
pub fn parse_amdgpu_metadata(text: &str) -> Result<Vec<HsacoKernelDesc>, HsacoError> {
    let mut kernels = Vec::new();
    let mut current: Option<HsacoKernelDesc> = None;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("---") || line == "..." {
            continue;
        }
        if let Some(rest) = line.strip_prefix("kernel:") {
            if let Some(k) = current.take() {
                kernels.push(k);
            }
            let mut desc = HsacoKernelDesc::default();
            let mut parts = rest.split_whitespace();
            let name = parts
                .next()
                .ok_or_else(|| HsacoError::InvalidMetadataSyntax("missing kernel name".into()))?;
            desc.kernel_name = name.to_string();
            for kv in parts {
                if let Some((k, v)) = kv.split_once('=') {
                    let val: u64 = v.parse().map_err(|_| {
                        HsacoError::InvalidMetadataSyntax(format!("invalid integer '{v}' for '{k}'"))
                    })?;
                    match k {
                        "wave" | "wavefront_size" => {
                            if val != 32 && val != 64 {
                                return Err(HsacoError::InvalidMetadataSyntax(format!(
                                    "unsupported wavefront_size {val} (expected 32 or 64)"
                                )));
                            }
                            desc.wavefront_size = val as u32;
                        }
                        "lds" | "group_segment_size" => desc.group_segment_size = val as u32,
                        "scratch" | "private_segment_size" => desc.private_segment_size = val as u32,
                        "kernarg" | "kernarg_size" => desc.kernarg_size = val as u32,
                        "sgpr" | "sgpr_count" => desc.sgpr_count = val as u32,
                        "vgpr" | "vgpr_count" => desc.vgpr_count = val as u32,
                        "off" | "kernel_object_offset" => desc.kernel_object_offset = val,
                        _ => {}
                    }
                }
            }
            current = Some(desc);
        } else if let Some(rest) = line.strip_prefix("arg:") {
            let Some(cur) = current.as_mut() else {
                return Err(HsacoError::InvalidMetadataSyntax(
                    "arg entry before kernel entry".into(),
                ));
            };
            let mut arg = HsacoKernelArg {
                name: String::new(),
                offset: 0,
                size: 0,
                value_kind: String::new(),
            };
            for kv in rest.split_whitespace() {
                if let Some((k, v)) = kv.split_once('=') {
                    match k {
                        "name" => arg.name = v.to_string(),
                        "offset" => {
                            arg.offset = v.parse().map_err(|_| {
                                HsacoError::InvalidMetadataSyntax(format!("invalid arg offset '{v}'"))
                            })?;
                        }
                        "size" => {
                            arg.size = v.parse().map_err(|_| {
                                HsacoError::InvalidMetadataSyntax(format!("invalid arg size '{v}'"))
                            })?;
                        }
                        "kind" => arg.value_kind = v.to_string(),
                        _ => {}
                    }
                }
            }
            cur.args.push(arg);
        }
    }
    if let Some(k) = current.take() {
        kernels.push(k);
    }
    Ok(kernels)
}

/// Parse an ELF64 AMDGPU HSACO image into [`HsacoModule`].
pub fn parse_hsaco(bytes: &[u8]) -> Result<HsacoModule, HsacoError> {
    if bytes.len() < ELF64_EHDR_SIZE {
        return Err(HsacoError::TooShort {
            expected: ELF64_EHDR_SIZE,
            actual: bytes.len(),
        });
    }
    if bytes[0..4] != ELF_MAGIC {
        return Err(HsacoError::InvalidMagic);
    }
    if bytes[4] != ELFCLASS64 {
        return Err(HsacoError::UnsupportedClass(bytes[4]));
    }
    if bytes[5] != ELFDATA2LSB {
        return Err(HsacoError::UnsupportedEndianness(bytes[5]));
    }
    let machine = read_u16(bytes, 18).ok_or(HsacoError::InvalidSectionHeaderTable)?;
    if machine != EM_AMDGPU && machine != EM_NONE {
        return Err(HsacoError::UnsupportedMachine(machine));
    }
    let shoff = read_u64(bytes, 40).ok_or(HsacoError::InvalidSectionHeaderTable)? as usize;
    let shentsize = read_u16(bytes, 58).ok_or(HsacoError::InvalidSectionHeaderTable)? as usize;
    let shnum = read_u16(bytes, 60).ok_or(HsacoError::InvalidSectionHeaderTable)? as usize;
    let shstrndx = read_u16(bytes, 62).ok_or(HsacoError::InvalidSectionHeaderTable)? as usize;

    if shnum == 0 || shentsize < ELF64_SHDR_SIZE || shstrndx >= shnum {
        return Err(HsacoError::InvalidSectionHeaderTable);
    }
    let table_bytes = shnum
        .checked_mul(shentsize)
        .ok_or(HsacoError::InvalidSectionHeaderTable)?;
    let table_end = shoff
        .checked_add(table_bytes)
        .ok_or(HsacoError::InvalidSectionHeaderTable)?;
    if table_end > bytes.len() {
        return Err(HsacoError::InvalidSectionHeaderTable);
    }

    let shstr_hdr_off = shoff + shstrndx * shentsize;
    let shstr_off = read_u64(bytes, shstr_hdr_off + 24)
        .ok_or(HsacoError::InvalidStringTable)? as usize;
    let shstr_size = read_u64(bytes, shstr_hdr_off + 32)
        .ok_or(HsacoError::InvalidStringTable)? as usize;
    let shstr_end = shstr_off
        .checked_add(shstr_size)
        .ok_or(HsacoError::InvalidStringTable)?;
    let shstrtab = bytes
        .get(shstr_off..shstr_end)
        .ok_or(HsacoError::InvalidStringTable)?;

    let mut sections = Vec::with_capacity(shnum);
    for idx in 0..shnum {
        let hdr = shoff + idx * shentsize;
        let sh_name = read_u32(bytes, hdr).ok_or(HsacoError::InvalidSectionBounds { index: idx })?;
        let sh_type =
            read_u32(bytes, hdr + 4).ok_or(HsacoError::InvalidSectionBounds { index: idx })?;
        let sh_addr =
            read_u64(bytes, hdr + 16).ok_or(HsacoError::InvalidSectionBounds { index: idx })?;
        let off = read_u64(bytes, hdr + 24)
            .ok_or(HsacoError::InvalidSectionBounds { index: idx })? as usize;
        let size = read_u64(bytes, hdr + 32)
            .ok_or(HsacoError::InvalidSectionBounds { index: idx })? as usize;
        let sh_link =
            read_u32(bytes, hdr + 40).ok_or(HsacoError::InvalidSectionBounds { index: idx })?;
        let data = if sh_type == SHT_NULL {
            &bytes[0..0]
        } else {
            let end = off
                .checked_add(size)
                .ok_or(HsacoError::InvalidSectionBounds { index: idx })?;
            bytes
                .get(off..end)
                .ok_or(HsacoError::InvalidSectionBounds { index: idx })?
        };
        let name = read_cstr(shstrtab, sh_name as usize)?;
        sections.push(SectionSlice {
            name,
            sh_type,
            sh_link,
            sh_addr,
            data,
        });
    }

    let mut symbols = Vec::new();
    for sec in &sections {
        if sec.sh_type == SHT_SYMTAB {
            let strtab = sections
                .get(sec.sh_link as usize)
                .ok_or(HsacoError::InvalidStringTable)?
                .data;
            let count = sec.data.len() / ELF64_SYM_SIZE;
            for i in 0..count {
                let sym = &sec.data[i * ELF64_SYM_SIZE..(i + 1) * ELF64_SYM_SIZE];
                let st_name = read_u32(sym, 0).unwrap_or(0) as usize;
                let st_info = sym[4];
                let st_shndx = read_u16(sym, 6).unwrap_or(0);
                let st_value = read_u64(sym, 8).unwrap_or(0);
                let st_size = read_u64(sym, 16).unwrap_or(0);
                let name = read_cstr(strtab, st_name)?;
                symbols.push(HsacoSymbol {
                    name,
                    value: st_value,
                    size: st_size,
                    section_index: st_shndx,
                    info: st_info,
                });
            }
        }
    }

    let text_sec = sections.iter().find(|s| s.name == ".text");
    let text_data = text_sec.map_or(&[][..], |s| s.data);
    let text_base = text_sec.map_or(0, |s| s.sh_addr);

    let mut kernels = Vec::new();
    if let Some(meta_sec) = sections
        .iter()
        .find(|s| s.name == ".amdgpu_metadata" || s.name == ".note.amdgpu")
    {
        let meta_str =
            std::str::from_utf8(meta_sec.data).map_err(|_| HsacoError::InvalidMetadataUtf8)?;
        kernels = parse_amdgpu_metadata(meta_str)?;
    }

    // Attach kernel code slices from `.text` using symbol offsets or metadata `kernel_object_offset`.
    for k in &mut kernels {
        if let Some(sym) = symbols.iter().find(|s| s.name == k.kernel_name) {
            let rel = sym.value.saturating_sub(text_base) as usize;
            let len = sym.size as usize;
            if len > 0 && rel.saturating_add(len) <= text_data.len() {
                k.code = text_data[rel..rel + len].to_vec();
            } else if rel < text_data.len() {
                k.code = text_data[rel..].to_vec();
            }
            if k.kernel_object_offset == 0 {
                k.kernel_object_offset = sym.value;
            }
        } else if !text_data.is_empty() && k.code.is_empty() {
            k.code = text_data.to_vec();
        }
    }

    // Fallback: if no explicit metadata section, synthesize kernels from STT_FUNC (type 2) symbols.
    if kernels.is_empty() {
        for sym in &symbols {
            if !sym.name.is_empty() && (sym.info & 0xf) == 2 {
                let rel = sym.value.saturating_sub(text_base) as usize;
                let len = sym.size as usize;
                let code = if len > 0 && rel.saturating_add(len) <= text_data.len() {
                    text_data[rel..rel + len].to_vec()
                } else {
                    Vec::new()
                };
                kernels.push(HsacoKernelDesc {
                    kernel_name: sym.name.clone(),
                    kernel_object_offset: sym.value,
                    code,
                    ..HsacoKernelDesc::default()
                });
            }
        }
    }

    Ok(HsacoModule {
        machine,
        target_triple: "amdgcn-amd-amdhsa".to_string(),
        kernels,
        symbols,
    })
}

/// Builder for valid ELF64 AMDGPU (`EM_AMDGPU = 0xE0`) HSACO images.
#[derive(Debug, Clone, Default)]
pub struct HsacoBuilder {
    kernels: Vec<HsacoKernelDesc>,
    extra_symbols: Vec<(String, u64, u64)>,
}

impl HsacoBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_kernel(mut self, desc: HsacoKernelDesc) -> Self {
        self.kernels.push(desc);
        self
    }

    pub fn add_simple_kernel(
        self,
        name: &str,
        wavefront_size: u32,
        kernarg_size: u32,
        lds_size: u32,
        code: Vec<u8>,
    ) -> Self {
        self.add_kernel(HsacoKernelDesc {
            kernel_name: name.to_string(),
            wavefront_size,
            kernarg_size,
            group_segment_size: lds_size,
            code,
            ..HsacoKernelDesc::default()
        })
    }

    pub fn add_symbol(mut self, name: &str, value: u64, size: u64) -> Self {
        self.extra_symbols.push((name.to_string(), value, size));
        self
    }

    pub fn build(&self) -> Vec<u8> {
        let mut text_bytes = Vec::new();
        let mut meta_text = String::from("# AMDGPU HSACO v1\n");
        let mut sym_entries: Vec<(String, u64, u64, u16, u8)> = Vec::new();

        for k in &self.kernels {
            let off = text_bytes.len() as u64;
            let code_len = k.code.len() as u64;
            text_bytes.extend_from_slice(&k.code);
            while text_bytes.len() % 16 != 0 {
                text_bytes.push(0);
            }
            sym_entries.push((k.kernel_name.clone(), off, code_len, 1, 0x12)); // STB_GLOBAL | STT_FUNC
            meta_text.push_str(&format!(
                "kernel:{} wave={} lds={} scratch={} kernarg={} sgpr={} vgpr={} off={}\n",
                k.kernel_name,
                k.wavefront_size,
                k.group_segment_size,
                k.private_segment_size,
                k.kernarg_size,
                k.sgpr_count,
                k.vgpr_count,
                off
            ));
            for a in &k.args {
                meta_text.push_str(&format!(
                    "  arg: name={} offset={} size={} kind={}\n",
                    a.name, a.offset, a.size, a.value_kind
                ));
            }
        }
        for (name, val, sz) in &self.extra_symbols {
            sym_entries.push((name.clone(), *val, *sz, 1, 0x10));
        }

        // Build .strtab and .symtab
        let mut strtab = vec![0u8];
        let mut symtab = vec![0u8; ELF64_SYM_SIZE]; // STN_UNDEF
        for (name, val, sz, shndx, info) in &sym_entries {
            let name_off = strtab.len() as u32;
            strtab.extend_from_slice(name.as_bytes());
            strtab.push(0);
            let mut rec = [0u8; ELF64_SYM_SIZE];
            rec[0..4].copy_from_slice(&name_off.to_le_bytes());
            rec[4] = *info;
            rec[6..8].copy_from_slice(&shndx.to_le_bytes());
            rec[8..16].copy_from_slice(&val.to_le_bytes());
            rec[16..24].copy_from_slice(&sz.to_le_bytes());
            symtab.extend_from_slice(&rec);
        }

        // Sections: 0=NULL, 1=.text, 2=.amdgpu_metadata, 3=.symtab, 4=.strtab, 5=.shstrtab
        let mut shstrtab = vec![0u8];
        let mut push_shname = |s: &str| -> u32 {
            let off = shstrtab.len() as u32;
            shstrtab.extend_from_slice(s.as_bytes());
            shstrtab.push(0);
            off
        };
        let n_text = push_shname(".text");
        let n_meta = push_shname(".amdgpu_metadata");
        let n_symtab = push_shname(".symtab");
        let n_strtab = push_shname(".strtab");
        let n_shstr = push_shname(".shstrtab");

        let mut img = vec![0u8; ELF64_EHDR_SIZE];
        let meta_bytes = meta_text.as_bytes();

        let off_text = img.len() as u64;
        img.extend_from_slice(&text_bytes);
        let off_meta = img.len() as u64;
        img.extend_from_slice(meta_bytes);
        while img.len() % 8 != 0 {
            img.push(0);
        }
        let off_symtab = img.len() as u64;
        img.extend_from_slice(&symtab);
        let off_strtab = img.len() as u64;
        img.extend_from_slice(&strtab);
        let off_shstr = img.len() as u64;
        img.extend_from_slice(&shstrtab);
        while img.len() % 8 != 0 {
            img.push(0);
        }

        let shoff = img.len() as u64;
        let write_shdr = |buf: &mut Vec<u8>,
                          name: u32,
                          ty: u32,
                          flags: u64,
                          off: u64,
                          size: u64,
                          link: u32,
                          entsize: u64| {
            let mut sh = [0u8; ELF64_SHDR_SIZE];
            sh[0..4].copy_from_slice(&name.to_le_bytes());
            sh[4..8].copy_from_slice(&ty.to_le_bytes());
            sh[8..16].copy_from_slice(&flags.to_le_bytes());
            sh[24..32].copy_from_slice(&off.to_le_bytes());
            sh[32..40].copy_from_slice(&size.to_le_bytes());
            sh[40..44].copy_from_slice(&link.to_le_bytes());
            sh[56..64].copy_from_slice(&entsize.to_le_bytes());
            buf.extend_from_slice(&sh);
        };

        write_shdr(&mut img, 0, SHT_NULL, 0, 0, 0, 0, 0);
        write_shdr(
            &mut img,
            n_text,
            SHT_PROGBITS,
            SHF_ALLOC | SHF_EXECINSTR,
            off_text,
            text_bytes.len() as u64,
            0,
            0,
        );
        write_shdr(
            &mut img,
            n_meta,
            SHT_NOTE,
            0,
            off_meta,
            meta_bytes.len() as u64,
            0,
            0,
        );
        write_shdr(
            &mut img,
            n_symtab,
            SHT_SYMTAB,
            0,
            off_symtab,
            symtab.len() as u64,
            4,
            ELF64_SYM_SIZE as u64,
        );
        write_shdr(
            &mut img,
            n_strtab,
            SHT_STRTAB,
            0,
            off_strtab,
            strtab.len() as u64,
            0,
            0,
        );
        write_shdr(
            &mut img,
            n_shstr,
            SHT_STRTAB,
            0,
            off_shstr,
            shstrtab.len() as u64,
            0,
            0,
        );

        // ELF64 header
        img[0..4].copy_from_slice(&ELF_MAGIC);
        img[4] = ELFCLASS64;
        img[5] = ELFDATA2LSB;
        img[6] = 1; // EV_CURRENT
        img[7] = 64; // ELFOSABI_AMDGPU_HSA
        img[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
        img[18..20].copy_from_slice(&EM_AMDGPU.to_le_bytes());
        img[20..24].copy_from_slice(&1u32.to_le_bytes()); // EV_CURRENT
        img[40..48].copy_from_slice(&shoff.to_le_bytes());
        img[52..54].copy_from_slice(&(ELF64_EHDR_SIZE as u16).to_le_bytes());
        img[58..60].copy_from_slice(&(ELF64_SHDR_SIZE as u16).to_le_bytes());
        img[60..62].copy_from_slice(&6u16.to_le_bytes()); // 6 sections
        img[62..64].copy_from_slice(&5u16.to_le_bytes()); // .shstrtab
        img
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsaco_builder_and_parser_roundtrip_rdna3_and_mi300x() {
        let img = HsacoBuilder::new()
            .add_kernel(HsacoKernelDesc {
                kernel_name: "gcl_step".into(),
                group_segment_size: 4096,
                private_segment_size: 64,
                kernarg_size: 16,
                wavefront_size: 64,
                sgpr_count: 48,
                vgpr_count: 32,
                kernel_object_offset: 0,
                code: vec![0xbf, 0x81, 0x00, 0x00, 0x7e, 0x00, 0x02, 0x02],
                args: vec![
                    HsacoKernelArg {
                        name: "data_ptr".into(),
                        offset: 0,
                        size: 8,
                        value_kind: "global_buffer".into(),
                    },
                    HsacoKernelArg {
                        name: "len_words".into(),
                        offset: 8,
                        size: 4,
                        value_kind: "by_value".into(),
                    },
                ],
            })
            .add_simple_kernel("vec_add_u32", 32, 28, 0, vec![0x99; 16])
            .add_symbol("mi300x_const_table", 0x1000, 256)
            .build();

        let parsed = parse_hsaco(&img).expect("parse valid HSACO");
        assert_eq!(parsed.machine, EM_AMDGPU);
        assert_eq!(parsed.kernels.len(), 2);

        let k0 = parsed.kernel("gcl_step").unwrap();
        assert_eq!(k0.wavefront_size, 64);
        assert_eq!(k0.group_segment_size, 4096);
        assert_eq!(k0.private_segment_size, 64);
        assert_eq!(k0.kernarg_size, 16);
        assert_eq!(k0.sgpr_count, 48);
        assert_eq!(k0.vgpr_count, 32);
        assert_eq!(k0.code, vec![0xbf, 0x81, 0x00, 0x00, 0x7e, 0x00, 0x02, 0x02]);
        assert_eq!(k0.args.len(), 2);

        let k1 = parsed.kernel("vec_add_u32").unwrap();
        assert_eq!(k1.wavefront_size, 32);
        assert_eq!(k1.kernarg_size, 28);
        assert_eq!(k1.code.len(), 16);

        let sym = parsed.resolve_symbol("mi300x_const_table").unwrap();
        assert_eq!(sym.value, 0x1000);
        assert_eq!(sym.size, 256);
    }

    #[test]
    fn parse_hsaco_rejects_corrupt_inputs() {
        assert!(matches!(parse_hsaco(&[0u8; 8]), Err(HsacoError::TooShort { .. })));
        let mut bad_magic = HsacoBuilder::new().build();
        bad_magic[0] = 0;
        assert_eq!(parse_hsaco(&bad_magic), Err(HsacoError::InvalidMagic));

        let mut bad_mach = HsacoBuilder::new().build();
        bad_mach[18..20].copy_from_slice(&0x3Eu16.to_le_bytes()); // EM_X86_64
        assert_eq!(parse_hsaco(&bad_mach), Err(HsacoError::UnsupportedMachine(0x3E)));

        assert!(matches!(
            parse_amdgpu_metadata("kernel:bad wave=128"),
            Err(HsacoError::InvalidMetadataSyntax(_))
        ));
    }
}
