//! Intel ZEBin ELF64 binary parser, `.ze_info` metadata parser, and relocation patcher.
//!
//! Supports Intel GPU ELF64 (`e_machine == 0xB6` / `EM_INTELGT = 182` as well as generic
//! `e_machine == 0x00` / `EM_NONE` 64-bit little-endian ELF images) produced by IGC / `ocloc`
//! for Xe2 (Battlemage) and Xe3P (Crescent Island D270) targets.

use std::fmt;

/// ELF magic bytes (`\x7FELF`).
pub const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];
/// ELFCLASS64.
pub const ELFCLASS64: u8 = 2;
/// ELFDATA2LSB (little-endian).
pub const ELFDATA2LSB: u8 = 1;
/// Generic ELF machine type (`EM_NONE`).
pub const EM_NONE: u16 = 0x00;
/// Intel Graphics Technology (`EM_INTELGT = 182 = 0xB6`).
pub const EM_INTELGT: u16 = 0xB6;

/// ELF64 section header types.
pub const SHT_NULL: u32 = 0;
pub const SHT_PROGBITS: u32 = 1;
pub const SHT_SYMTAB: u32 = 2;
pub const SHT_STRTAB: u32 = 3;
pub const SHT_RELA: u32 = 4;
pub const SHT_REL: u32 = 9;
/// Intel ZEBin `.ze_info` section type (`SHT_LOOS + 0x12 = 0xFF00_0011` or `SHT_PROGBITS` / `SHT_NOTE`).
pub const SHT_ZEBIN_ZEINFO: u32 = 0xFF00_0011;

/// ZEBin relocation types.
pub const R_ZE_NONE: u32 = 0;
/// 64-bit absolute symbol address (`S + A`).
pub const R_ZE_SYM_ADDR: u32 = 1;
/// Low 32 bits of symbol address (`(S + A) as u32`).
pub const R_ZE_SYM_ADDR_32: u32 = 2;
/// High 32 bits of symbol address (`((S + A) >> 32) as u32`).
pub const R_ZE_SYM_ADDR_32_HI: u32 = 3;

const ELF64_EHDR_SIZE: usize = 64;
const ELF64_SHDR_SIZE: usize = 64;
const ELF64_SYM_SIZE: usize = 24;
const ELF64_REL_SIZE: usize = 16;
const ELF64_RELA_SIZE: usize = 24;

/// Errors returned while parsing or patching an Intel ZEBin ELF64 image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZeBinError {
    TooShort { expected: usize, actual: usize },
    InvalidMagic,
    UnsupportedClass(u8),
    UnsupportedEndianness(u8),
    UnsupportedMachine(u16),
    InvalidSectionHeaderTable,
    InvalidSectionBounds { index: usize },
    InvalidStringTable,
    InvalidZeInfoUtf8,
    InvalidZeInfoSyntax(String),
    RelocOutOfBounds { offset: u64, width: usize, code_len: usize },
    InvalidSymbolIndex(u32),
    UnresolvedSymbol(String),
    UnsupportedRelocType(u32),
}

impl fmt::Display for ZeBinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort { expected, actual } => {
                write!(f, "ZEBin image too short: expected >= {expected} bytes, got {actual}")
            }
            Self::InvalidMagic => write!(f, "invalid ELF magic"),
            Self::UnsupportedClass(c) => write!(f, "unsupported ELF class {c} (expected ELFCLASS64)"),
            Self::UnsupportedEndianness(d) => {
                write!(f, "unsupported ELF endianness {d} (expected ELFDATA2LSB)")
            }
            Self::UnsupportedMachine(m) => {
                write!(f, "unsupported ELF machine 0x{m:04X} (expected 0x00B6 or 0x0000)")
            }
            Self::InvalidSectionHeaderTable => write!(f, "invalid ELF64 section header table"),
            Self::InvalidSectionBounds { index } => {
                write!(f, "section {index} exceeds ELF64 image bounds")
            }
            Self::InvalidStringTable => write!(f, "invalid ELF64 string table"),
            Self::InvalidZeInfoUtf8 => write!(f, ".ze_info section is not valid UTF-8"),
            Self::InvalidZeInfoSyntax(msg) => write!(f, "invalid .ze_info metadata: {msg}"),
            Self::RelocOutOfBounds { offset, width, code_len } => write!(
                f,
                "relocation at offset 0x{offset:X} (width {width}) exceeds kernel code length {code_len}"
            ),
            Self::InvalidSymbolIndex(idx) => write!(f, "relocation references invalid symbol index {idx}"),
            Self::UnresolvedSymbol(name) => write!(f, "unresolved ZEBin symbol '{name}'"),
            Self::UnsupportedRelocType(ty) => write!(f, "unsupported ZEBin relocation type {ty}"),
        }
    }
}

impl std::error::Error for ZeBinError {}

/// Addressing mode for a `.ze_info` kernel payload argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZeAddrMode {
    Stateless,
    Stateful,
    Bindless,
    Slm,
    Other(String),
}

impl ZeAddrMode {
    fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "stateless" => Self::Stateless,
            "stateful" => Self::Stateful,
            "bindless" => Self::Bindless,
            "slm" => Self::Slm,
            other => Self::Other(other.to_string()),
        }
    }
}

/// Execution environment metadata from `.ze_info` (`execution_env:`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZeExecutionEnv {
    pub grf_count: u32,
    pub simd_size: u32,
    pub slm_size: u32,
    pub private_size: u32,
    pub has_barriers: bool,
}

impl Default for ZeExecutionEnv {
    fn default() -> Self {
        Self {
            grf_count: 128,
            simd_size: 16,
            slm_size: 0,
            private_size: 0,
            has_barriers: false,
        }
    }
}

/// Payload argument descriptor from `.ze_info` (`payload_arguments:`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZePayloadArgument {
    pub arg_index: u32,
    pub offset: u32,
    pub size: u32,
    pub addrmode: ZeAddrMode,
    pub arg_type: String,
}

/// Metadata for a single kernel parsed from `.ze_info`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ZeKernelInfo {
    pub name: String,
    pub execution_env: ZeExecutionEnv,
    pub payload_arguments: Vec<ZePayloadArgument>,
}

/// Parsed ELF64 symbol entry from `.symtab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZeSymbol {
    pub name: String,
    pub info: u8,
    pub other: u8,
    pub shndx: u16,
    pub value: u64,
    pub size: u64,
}

/// Parsed ELF64 relocation entry from `.rel.text.<kernel>` or `.rela.text.<kernel>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZeRelocation {
    pub offset: u64,
    pub sym_index: u32,
    pub reloc_type: u32,
    pub addend: i64,
    pub has_explicit_addend: bool,
}

/// A parsed kernel inside a ZEBin ELF64 module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZeBinKernel {
    pub name: String,
    pub section_index: usize,
    pub code: Vec<u8>,
    pub execution_env: ZeExecutionEnv,
    pub payload_arguments: Vec<ZePayloadArgument>,
    pub relocations: Vec<ZeRelocation>,
}

/// A parsed Intel ZEBin ELF64 module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZeBinModule {
    pub machine: u16,
    pub kernels: Vec<ZeBinKernel>,
    pub symbols: Vec<ZeSymbol>,
    pub ze_info_raw: Option<String>,
}

impl ZeBinModule {
    /// Looks up a kernel by name.
    pub fn kernel(&self, name: &str) -> Option<&ZeBinKernel> {
        self.kernels.iter().find(|k| k.name == name)
    }

    /// Looks up a mutable kernel by name.
    pub fn kernel_mut(&mut self, name: &str) -> Option<&mut ZeBinKernel> {
        self.kernels.iter_mut().find(|k| k.name == name)
    }

    /// Patches relocations for a named kernel in-place using `resolve`.
    pub fn patch_kernel_relocs<F>(&mut self, kernel_name: &str, resolve: F) -> Result<usize, ZeBinError>
    where
        F: FnMut(&str) -> Option<u64>,
    {
        let symbols = &self.symbols;
        let kernel = self
            .kernels
            .iter_mut()
            .find(|k| k.name == kernel_name)
            .ok_or_else(|| ZeBinError::UnresolvedSymbol(kernel_name.to_string()))?;
        patch_zebin_relocs(&mut kernel.code, &kernel.relocations, symbols, resolve)
    }
}

#[derive(Debug, Clone)]
struct Elf64Shdr {
    sh_name: u32,
    sh_type: u32,
    sh_offset: u64,
    sh_size: u64,
    sh_link: u32,
    sh_entsize: u64,
}

fn read_u16_le(bytes: &[u8], off: usize) -> Result<u16, ZeBinError> {
    let slice = bytes.get(off..off + 2).ok_or(ZeBinError::TooShort {
        expected: off + 2,
        actual: bytes.len(),
    })?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Result<u32, ZeBinError> {
    let slice = bytes.get(off..off + 4).ok_or(ZeBinError::TooShort {
        expected: off + 4,
        actual: bytes.len(),
    })?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u64_le(bytes: &[u8], off: usize) -> Result<u64, ZeBinError> {
    let slice = bytes.get(off..off + 8).ok_or(ZeBinError::TooShort {
        expected: off + 8,
        actual: bytes.len(),
    })?;
    Ok(u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

fn read_i64_le(bytes: &[u8], off: usize) -> Result<i64, ZeBinError> {
    Ok(read_u64_le(bytes, off)? as i64)
}

fn read_cstr(table: &[u8], offset: usize) -> Result<String, ZeBinError> {
    if offset >= table.len() {
        return Err(ZeBinError::InvalidStringTable);
    }
    let tail = &table[offset..];
    let nul = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
    Ok(String::from_utf8_lossy(&tail[..nul]).into_owned())
}

fn section_slice<'a>(bytes: &'a [u8], sh: &Elf64Shdr, index: usize) -> Result<&'a [u8], ZeBinError> {
    if sh.sh_type == SHT_NULL || sh.sh_size == 0 {
        return Ok(&[]);
    }
    let start = usize::try_from(sh.sh_offset).map_err(|_| ZeBinError::InvalidSectionBounds { index })?;
    let size = usize::try_from(sh.sh_size).map_err(|_| ZeBinError::InvalidSectionBounds { index })?;
    let end = start
        .checked_add(size)
        .ok_or(ZeBinError::InvalidSectionBounds { index })?;
    bytes
        .get(start..end)
        .ok_or(ZeBinError::InvalidSectionBounds { index })
}

/// Parses an Intel ZEBin ELF64 binary into a [`ZeBinModule`].
pub fn parse_zebin(bytes: &[u8]) -> Result<ZeBinModule, ZeBinError> {
    if bytes.len() < ELF64_EHDR_SIZE {
        return Err(ZeBinError::TooShort {
            expected: ELF64_EHDR_SIZE,
            actual: bytes.len(),
        });
    }
    if bytes[0..4] != ELF_MAGIC {
        return Err(ZeBinError::InvalidMagic);
    }
    if bytes[4] != ELFCLASS64 {
        return Err(ZeBinError::UnsupportedClass(bytes[4]));
    }
    if bytes[5] != ELFDATA2LSB {
        return Err(ZeBinError::UnsupportedEndianness(bytes[5]));
    }

    let e_machine = read_u16_le(bytes, 18)?;
    if e_machine != EM_INTELGT && e_machine != EM_NONE {
        return Err(ZeBinError::UnsupportedMachine(e_machine));
    }

    let e_shoff = read_u64_le(bytes, 40)?;
    let e_shentsize = read_u16_le(bytes, 58)? as usize;
    let e_shnum = read_u16_le(bytes, 60)? as usize;
    let e_shstrndx = read_u16_le(bytes, 62)? as usize;

    if e_shnum == 0 {
        return Ok(ZeBinModule {
            machine: e_machine,
            kernels: Vec::new(),
            symbols: Vec::new(),
            ze_info_raw: None,
        });
    }
    if e_shentsize < ELF64_SHDR_SIZE || e_shstrndx >= e_shnum {
        return Err(ZeBinError::InvalidSectionHeaderTable);
    }

    let shoff_usize = usize::try_from(e_shoff).map_err(|_| ZeBinError::InvalidSectionHeaderTable)?;
    let sht_bytes = e_shnum
        .checked_mul(e_shentsize)
        .ok_or(ZeBinError::InvalidSectionHeaderTable)?;
    let sht_end = shoff_usize
        .checked_add(sht_bytes)
        .ok_or(ZeBinError::InvalidSectionHeaderTable)?;
    if sht_end > bytes.len() {
        return Err(ZeBinError::InvalidSectionHeaderTable);
    }

    let mut shdrs = Vec::with_capacity(e_shnum);
    for i in 0..e_shnum {
        let base = shoff_usize + i * e_shentsize;
        shdrs.push(Elf64Shdr {
            sh_name: read_u32_le(bytes, base)?,
            sh_type: read_u32_le(bytes, base + 4)?,
            sh_offset: read_u64_le(bytes, base + 24)?,
            sh_size: read_u64_le(bytes, base + 32)?,
            sh_link: read_u32_le(bytes, base + 40)?,
            sh_entsize: read_u64_le(bytes, base + 56)?,
        });
    }

    let shstrtab = section_slice(bytes, &shdrs[e_shstrndx], e_shstrndx)?;
    let mut section_names = Vec::with_capacity(e_shnum);
    for sh in &shdrs {
        let name = if sh.sh_name == 0 && shstrtab.is_empty() {
            String::new()
        } else {
            read_cstr(shstrtab, sh.sh_name as usize)?
        };
        section_names.push(name);
    }

    // Locate .strtab (fallback if .symtab sh_link is 0).
    let default_strtab_idx = section_names.iter().position(|n| n == ".strtab");

    // Parse .symtab
    let mut symbols = Vec::new();
    for (idx, sh) in shdrs.iter().enumerate() {
        if sh.sh_type == SHT_SYMTAB || section_names[idx] == ".symtab" {
            let sym_bytes = section_slice(bytes, sh, idx)?;
            let strtab_idx = if (sh.sh_link as usize) < shdrs.len() && sh.sh_link != 0 {
                Some(sh.sh_link as usize)
            } else {
                default_strtab_idx
            };
            let strtab = match strtab_idx {
                Some(si) => section_slice(bytes, &shdrs[si], si)?,
                None => &[],
            };
            let entsize = if sh.sh_entsize >= ELF64_SYM_SIZE as u64 {
                sh.sh_entsize as usize
            } else {
                ELF64_SYM_SIZE
            };
            let count = sym_bytes.len() / entsize;
            symbols.reserve(count);
            for s in 0..count {
                let off = s * entsize;
                let st_name = read_u32_le(sym_bytes, off)?;
                let st_info = sym_bytes[off + 4];
                let st_other = sym_bytes[off + 5];
                let st_shndx = read_u16_le(sym_bytes, off + 6)?;
                let st_value = read_u64_le(sym_bytes, off + 8)?;
                let st_size = read_u64_le(sym_bytes, off + 16)?;
                let name = if strtab.is_empty() {
                    String::new()
                } else {
                    read_cstr(strtab, st_name as usize)?
                };
                symbols.push(ZeSymbol {
                    name,
                    info: st_info,
                    other: st_other,
                    shndx: st_shndx,
                    value: st_value,
                    size: st_size,
                });
            }
            break;
        }
    }

    // Parse .ze_info
    let mut ze_info_raw = None;
    let mut ze_info_kernels = Vec::new();
    for (idx, sh) in shdrs.iter().enumerate() {
        if section_names[idx] == ".ze_info" || sh.sh_type == SHT_ZEBIN_ZEINFO {
            let raw_bytes = section_slice(bytes, sh, idx)?;
            let trimmed = raw_bytes
                .iter()
                .rposition(|&b| b != 0)
                .map_or(&raw_bytes[..0], |end| &raw_bytes[..=end]);
            let text = std::str::from_utf8(trimmed).map_err(|_| ZeBinError::InvalidZeInfoUtf8)?;
            ze_info_kernels = parse_ze_info(text)?;
            ze_info_raw = Some(text.to_string());
            break;
        }
    }

    // Parse .rel.text.<kernel> and .rela.text.<kernel>
    let mut relocs_by_kernel: Vec<(String, Vec<ZeRelocation>)> = Vec::new();
    for (idx, sh) in shdrs.iter().enumerate() {
        let name = &section_names[idx];
        if let Some(kname) = name.strip_prefix(".rela.text.") {
            let data = section_slice(bytes, sh, idx)?;
            let entsize = if sh.sh_entsize >= ELF64_RELA_SIZE as u64 {
                sh.sh_entsize as usize
            } else {
                ELF64_RELA_SIZE
            };
            let count = data.len() / entsize;
            let mut list = Vec::with_capacity(count);
            for r in 0..count {
                let off = r * entsize;
                let r_offset = read_u64_le(data, off)?;
                let r_info = read_u64_le(data, off + 8)?;
                let r_addend = read_i64_le(data, off + 16)?;
                list.push(ZeRelocation {
                    offset: r_offset,
                    sym_index: (r_info >> 32) as u32,
                    reloc_type: (r_info & 0xFFFF_FFFF) as u32,
                    addend: r_addend,
                    has_explicit_addend: true,
                });
            }
            relocs_by_kernel.push((kname.to_string(), list));
        } else if let Some(kname) = name.strip_prefix(".rel.text.") {
            let data = section_slice(bytes, sh, idx)?;
            let entsize = if sh.sh_entsize >= ELF64_REL_SIZE as u64 {
                sh.sh_entsize as usize
            } else {
                ELF64_REL_SIZE
            };
            let count = data.len() / entsize;
            let mut list = Vec::with_capacity(count);
            for r in 0..count {
                let off = r * entsize;
                let r_offset = read_u64_le(data, off)?;
                let r_info = read_u64_le(data, off + 8)?;
                list.push(ZeRelocation {
                    offset: r_offset,
                    sym_index: (r_info >> 32) as u32,
                    reloc_type: (r_info & 0xFFFF_FFFF) as u32,
                    addend: 0,
                    has_explicit_addend: false,
                });
            }
            relocs_by_kernel.push((kname.to_string(), list));
        }
    }

    // Parse .text.<kernel> sections and join with .ze_info & relocations.
    let mut kernels = Vec::new();
    for (idx, sh) in shdrs.iter().enumerate() {
        if let Some(kname) = section_names[idx].strip_prefix(".text.") {
            let code = section_slice(bytes, sh, idx)?.to_vec();
            let info = ze_info_kernels.iter().find(|k| k.name == kname);
            let execution_env = info.map(|i| i.execution_env.clone()).unwrap_or_default();
            let payload_arguments = info.map(|i| i.payload_arguments.clone()).unwrap_or_default();
            let mut relocations = Vec::new();
            for (rk, list) in &relocs_by_kernel {
                if rk == kname {
                    relocations.extend(list.iter().cloned());
                }
            }
            kernels.push(ZeBinKernel {
                name: kname.to_string(),
                section_index: idx,
                code,
                execution_env,
                payload_arguments,
                relocations,
            });
        }
    }

    Ok(ZeBinModule {
        machine: e_machine,
        kernels,
        symbols,
        ze_info_raw,
    })
}

fn unquote(val: &str) -> String {
    let trimmed = val.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
}

fn parse_u32_field(val: &str, field: &str) -> Result<u32, ZeBinError> {
    let s = unquote(val);
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16)
            .map_err(|_| ZeBinError::InvalidZeInfoSyntax(format!("invalid u32 for {field}: {s}")))
    } else {
        s.parse::<u32>()
            .map_err(|_| ZeBinError::InvalidZeInfoSyntax(format!("invalid u32 for {field}: {s}")))
    }
}

fn parse_bool_field(val: &str, field: &str) -> Result<bool, ZeBinError> {
    match unquote(val).to_ascii_lowercase().as_str() {
        "true" | "yes" | "1" => Ok(true),
        "false" | "no" | "0" => Ok(false),
        other => Err(ZeBinError::InvalidZeInfoSyntax(format!(
            "invalid bool for {field}: {other}"
        ))),
    }
}

/// Parses an Intel ZEBin `.ze_info` YAML/text metadata block into kernel descriptors.
pub fn parse_ze_info(text: &str) -> Result<Vec<ZeKernelInfo>, ZeBinError> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum SubSection {
        None,
        ExecutionEnv,
        PayloadArguments,
    }

    let mut kernels: Vec<ZeKernelInfo> = Vec::new();
    let mut in_kernels = false;
    let mut kernels_indent = 0usize;
    let mut sub = SubSection::None;
    let mut sub_indent = 0usize;

    for raw_line in text.lines() {
        let line_no_comment = match raw_line.find('#') {
            Some(pos) => &raw_line[..pos],
            None => raw_line,
        };
        if line_no_comment.trim().is_empty() {
            continue;
        }
        let indent = line_no_comment.bytes().take_while(|&b| b == b' ').count();
        let trimmed = line_no_comment.trim();

        if trimmed == "kernels:" {
            in_kernels = true;
            kernels_indent = indent;
            sub = SubSection::None;
            continue;
        }

        if in_kernels && indent <= kernels_indent && !trimmed.starts_with('-') {
            // Left the `kernels:` top-level block.
            in_kernels = false;
            sub = SubSection::None;
            continue;
        }
        if !in_kernels {
            continue;
        }

        // Check if we exited a subsection by indentation.
        if sub != SubSection::None && indent <= sub_indent && !trimmed.starts_with('-') {
            sub = SubSection::None;
        }

        // New kernel entry: `- name: <kernel>`
        if let Some(rest) = trimmed.strip_prefix('-') {
            let rest = rest.trim();
            if sub == SubSection::PayloadArguments && indent >= sub_indent {
                let kernel = kernels.last_mut().ok_or_else(|| {
                    ZeBinError::InvalidZeInfoSyntax("payload_arguments outside kernel".into())
                })?;
                let mut arg = ZePayloadArgument {
                    arg_index: 0,
                    offset: 0,
                    size: 0,
                    addrmode: ZeAddrMode::Stateless,
                    arg_type: String::new(),
                };
                if let Some((k, v)) = rest.split_once(':') {
                    apply_payload_arg_field(&mut arg, k.trim(), v.trim())?;
                }
                kernel.payload_arguments.push(arg);
                continue;
            }

            // Start of a new kernel entry.
            sub = SubSection::None;
            let mut kinfo = ZeKernelInfo::default();
            if let Some((k, v)) = rest.split_once(':') {
                if k.trim() == "name" {
                    kinfo.name = unquote(v);
                }
            }
            kernels.push(kinfo);
            continue;
        }

        let Some((key, val)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();

        let Some(kernel) = kernels.last_mut() else {
            continue;
        };

        if key == "execution_env" && val.is_empty() {
            sub = SubSection::ExecutionEnv;
            sub_indent = indent;
            continue;
        }
        if key == "payload_arguments" && val.is_empty() {
            sub = SubSection::PayloadArguments;
            sub_indent = indent;
            continue;
        }

        match sub {
            SubSection::None => {
                if key == "name" {
                    kernel.name = unquote(val);
                }
            }
            SubSection::ExecutionEnv => match key {
                "grf_count" => kernel.execution_env.grf_count = parse_u32_field(val, key)?,
                "simd_size" => {
                    let simd = parse_u32_field(val, key)?;
                    if simd != 8 && simd != 16 && simd != 32 {
                        return Err(ZeBinError::InvalidZeInfoSyntax(format!(
                            "unsupported simd_size {simd} (expected 8, 16, or 32)"
                        )));
                    }
                    kernel.execution_env.simd_size = simd;
                }
                "slm_size" => kernel.execution_env.slm_size = parse_u32_field(val, key)?,
                "private_size" => kernel.execution_env.private_size = parse_u32_field(val, key)?,
                "has_barriers" => kernel.execution_env.has_barriers = parse_bool_field(val, key)?,
                _ => {}
            },
            SubSection::PayloadArguments => {
                if let Some(arg) = kernel.payload_arguments.last_mut() {
                    apply_payload_arg_field(arg, key, val)?;
                }
            }
        }
    }

    Ok(kernels)
}

fn apply_payload_arg_field(
    arg: &mut ZePayloadArgument,
    key: &str,
    val: &str,
) -> Result<(), ZeBinError> {
    match key {
        "arg_index" => arg.arg_index = parse_u32_field(val, key)?,
        "offset" => arg.offset = parse_u32_field(val, key)?,
        "size" => arg.size = parse_u32_field(val, key)?,
        "addrmode" => arg.addrmode = ZeAddrMode::parse(&unquote(val)),
        "arg_type" => arg.arg_type = unquote(val),
        _ => {}
    }
    Ok(())
}

/// Safely patches Intel ZEBin relocations (`R_ZE_SYM_ADDR`, `R_ZE_SYM_ADDR_32`,
/// `R_ZE_SYM_ADDR_32_HI`) in `code`.
///
/// Returns the number of applied relocations.
pub fn patch_zebin_relocs<F>(
    code: &mut [u8],
    relocs: &[ZeRelocation],
    symbols: &[ZeSymbol],
    mut resolve: F,
) -> Result<usize, ZeBinError>
where
    F: FnMut(&str) -> Option<u64>,
{
    let mut patched = 0usize;

    for reloc in relocs {
        if reloc.reloc_type == R_ZE_NONE {
            continue;
        }
        let width = match reloc.reloc_type {
            R_ZE_SYM_ADDR => 8usize,
            R_ZE_SYM_ADDR_32 | R_ZE_SYM_ADDR_32_HI => 4usize,
            other => return Err(ZeBinError::UnsupportedRelocType(other)),
        };

        let offset = usize::try_from(reloc.offset).map_err(|_| ZeBinError::RelocOutOfBounds {
            offset: reloc.offset,
            width,
            code_len: code.len(),
        })?;
        let end = offset
            .checked_add(width)
            .ok_or(ZeBinError::RelocOutOfBounds {
                offset: reloc.offset,
                width,
                code_len: code.len(),
            })?;
        if end > code.len() {
            return Err(ZeBinError::RelocOutOfBounds {
                offset: reloc.offset,
                width,
                code_len: code.len(),
            });
        }

        let sym = symbols
            .get(reloc.sym_index as usize)
            .ok_or(ZeBinError::InvalidSymbolIndex(reloc.sym_index))?;
        let sym_addr = resolve(&sym.name)
            .ok_or_else(|| ZeBinError::UnresolvedSymbol(sym.name.clone()))?;

        let addend: i64 = if reloc.has_explicit_addend {
            reloc.addend
        } else if width == 8 {
            u64::from_le_bytes(code[offset..end].try_into().unwrap()) as i64
        } else {
            u32::from_le_bytes(code[offset..end].try_into().unwrap()) as i32 as i64
        };

        let target = sym_addr.wrapping_add_signed(addend);

        match reloc.reloc_type {
            R_ZE_SYM_ADDR => {
                code[offset..end].copy_from_slice(&target.to_le_bytes());
            }
            R_ZE_SYM_ADDR_32 => {
                let lo = (target & 0xFFFF_FFFF) as u32;
                code[offset..end].copy_from_slice(&lo.to_le_bytes());
            }
            R_ZE_SYM_ADDR_32_HI => {
                let hi = (target >> 32) as u32;
                code[offset..end].copy_from_slice(&hi.to_le_bytes());
            }
            _ => unreachable!(),
        }
        patched += 1;
    }

    Ok(patched)
}

/// Helper builder for constructing valid synthetic Intel ZEBin ELF64 images
/// (useful for unit tests and kernel packaging).
#[derive(Debug, Clone)]
pub struct ZeBinBuilder {
    machine: u16,
    kernels: Vec<(String, Vec<u8>)>,
    ze_info: Option<String>,
    symbols: Vec<(String, u64, u64)>,
    rela_sections: Vec<(String, Vec<ZeRelocation>)>,
    rel_sections: Vec<(String, Vec<ZeRelocation>)>,
}

impl Default for ZeBinBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl ZeBinBuilder {
    pub fn new() -> Self {
        Self {
            machine: EM_INTELGT,
            kernels: Vec::new(),
            ze_info: None,
            symbols: Vec::new(),
            rela_sections: Vec::new(),
            rel_sections: Vec::new(),
        }
    }

    pub fn machine(mut self, machine: u16) -> Self {
        self.machine = machine;
        self
    }

    pub fn add_kernel(mut self, name: impl Into<String>, code: Vec<u8>) -> Self {
        self.kernels.push((name.into(), code));
        self
    }

    pub fn ze_info(mut self, yaml: impl Into<String>) -> Self {
        self.ze_info = Some(yaml.into());
        self
    }

    pub fn add_symbol(mut self, name: impl Into<String>, value: u64, size: u64) -> Self {
        self.symbols.push((name.into(), value, size));
        self
    }

    pub fn add_rela(mut self, kernel_name: impl Into<String>, relocs: Vec<ZeRelocation>) -> Self {
        self.rela_sections.push((kernel_name.into(), relocs));
        self
    }

    pub fn add_rel(mut self, kernel_name: impl Into<String>, relocs: Vec<ZeRelocation>) -> Self {
        self.rel_sections.push((kernel_name.into(), relocs));
        self
    }

    /// Serializes the configured sections into a valid 64-bit little-endian ELF64 ZEBin image.
    pub fn build(self) -> Vec<u8> {
        struct SecSpec {
            name: String,
            sh_type: u32,
            sh_link: u32,
            sh_entsize: u64,
            data: Vec<u8>,
        }

        let mut sections: Vec<SecSpec> = vec![SecSpec {
            name: String::new(),
            sh_type: SHT_NULL,
            sh_link: 0,
            sh_entsize: 0,
            data: Vec::new(),
        }];

        for (kname, code) in self.kernels {
            sections.push(SecSpec {
                name: format!(".text.{kname}"),
                sh_type: SHT_PROGBITS,
                sh_link: 0,
                sh_entsize: 0,
                data: code,
            });
        }

        if let Some(info) = self.ze_info {
            sections.push(SecSpec {
                name: ".ze_info".to_string(),
                sh_type: SHT_ZEBIN_ZEINFO,
                sh_link: 0,
                sh_entsize: 0,
                data: info.into_bytes(),
            });
        }

        // Build .strtab and .symtab if symbols exist.
        if !self.symbols.is_empty() {
            let mut strtab = vec![0u8];
            let mut symtab = vec![0u8; ELF64_SYM_SIZE]; // STN_UNDEF (index 0)
            for (sname, value, size) in &self.symbols {
                let name_off = strtab.len() as u32;
                strtab.extend_from_slice(sname.as_bytes());
                strtab.push(0);

                let mut entry = [0u8; ELF64_SYM_SIZE];
                entry[0..4].copy_from_slice(&name_off.to_le_bytes());
                entry[4] = 0x10; // STB_GLOBAL | STT_NOTYPE
                entry[6..8].copy_from_slice(&1u16.to_le_bytes());
                entry[8..16].copy_from_slice(&value.to_le_bytes());
                entry[16..24].copy_from_slice(&size.to_le_bytes());
                symtab.extend_from_slice(&entry);
            }
            let strtab_idx = sections.len() as u32;
            sections.push(SecSpec {
                name: ".strtab".to_string(),
                sh_type: SHT_STRTAB,
                sh_link: 0,
                sh_entsize: 0,
                data: strtab,
            });
            sections.push(SecSpec {
                name: ".symtab".to_string(),
                sh_type: SHT_SYMTAB,
                sh_link: strtab_idx,
                sh_entsize: ELF64_SYM_SIZE as u64,
                data: symtab,
            });
        }

        for (kname, relocs) in self.rela_sections {
            let mut data = Vec::with_capacity(relocs.len() * ELF64_RELA_SIZE);
            for r in relocs {
                data.extend_from_slice(&r.offset.to_le_bytes());
                let r_info = ((r.sym_index as u64) << 32) | (r.reloc_type as u64);
                data.extend_from_slice(&r_info.to_le_bytes());
                data.extend_from_slice(&r.addend.to_le_bytes());
            }
            sections.push(SecSpec {
                name: format!(".rela.text.{kname}"),
                sh_type: SHT_RELA,
                sh_link: 0,
                sh_entsize: ELF64_RELA_SIZE as u64,
                data,
            });
        }

        for (kname, relocs) in self.rel_sections {
            let mut data = Vec::with_capacity(relocs.len() * ELF64_REL_SIZE);
            for r in relocs {
                data.extend_from_slice(&r.offset.to_le_bytes());
                let r_info = ((r.sym_index as u64) << 32) | (r.reloc_type as u64);
                data.extend_from_slice(&r_info.to_le_bytes());
            }
            sections.push(SecSpec {
                name: format!(".rel.text.{kname}"),
                sh_type: SHT_REL,
                sh_link: 0,
                sh_entsize: ELF64_REL_SIZE as u64,
                data,
            });
        }

        // Build .shstrtab
        let shstrtab_idx = sections.len();
        let mut shstrtab = vec![0u8];
        let mut name_offsets = Vec::with_capacity(sections.len() + 1);
        for s in &sections {
            if s.name.is_empty() {
                name_offsets.push(0u32);
            } else {
                name_offsets.push(shstrtab.len() as u32);
                shstrtab.extend_from_slice(s.name.as_bytes());
                shstrtab.push(0);
            }
        }
        let shstr_name_off = shstrtab.len() as u32;
        shstrtab.extend_from_slice(b".shstrtab\0");
        name_offsets.push(shstr_name_off);

        sections.push(SecSpec {
            name: ".shstrtab".to_string(),
            sh_type: SHT_STRTAB,
            sh_link: 0,
            sh_entsize: 0,
            data: shstrtab,
        });

        let mut out = vec![0u8; ELF64_EHDR_SIZE];
        let mut sec_offsets = Vec::with_capacity(sections.len());
        for s in &sections {
            if s.sh_type == SHT_NULL {
                sec_offsets.push(0u64);
            } else {
                while out.len() % 8 != 0 {
                    out.push(0);
                }
                sec_offsets.push(out.len() as u64);
                out.extend_from_slice(&s.data);
            }
        }

        while out.len() % 8 != 0 {
            out.push(0);
        }
        let e_shoff = out.len() as u64;

        for (i, s) in sections.iter().enumerate() {
            let mut shdr = [0u8; ELF64_SHDR_SIZE];
            shdr[0..4].copy_from_slice(&name_offsets[i].to_le_bytes());
            shdr[4..8].copy_from_slice(&s.sh_type.to_le_bytes());
            shdr[24..32].copy_from_slice(&sec_offsets[i].to_le_bytes());
            shdr[32..40].copy_from_slice(&(s.data.len() as u64).to_le_bytes());
            shdr[40..44].copy_from_slice(&s.sh_link.to_le_bytes());
            shdr[56..64].copy_from_slice(&s.sh_entsize.to_le_bytes());
            out.extend_from_slice(&shdr);
        }

        // Fill ELF64 header
        out[0..4].copy_from_slice(&ELF_MAGIC);
        out[4] = ELFCLASS64;
        out[5] = ELFDATA2LSB;
        out[6] = 1; // EV_CURRENT
        out[16..18].copy_from_slice(&1u16.to_le_bytes()); // ET_REL
        out[18..20].copy_from_slice(&self.machine.to_le_bytes());
        out[20..24].copy_from_slice(&1u32.to_le_bytes()); // EV_CURRENT
        out[40..48].copy_from_slice(&e_shoff.to_le_bytes());
        out[52..54].copy_from_slice(&(ELF64_EHDR_SIZE as u16).to_le_bytes());
        out[58..60].copy_from_slice(&(ELF64_SHDR_SIZE as u16).to_le_bytes());
        out[60..62].copy_from_slice(&(sections.len() as u16).to_le_bytes());
        out[62..64].copy_from_slice(&(shstrtab_idx as u16).to_le_bytes());

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_ZE_INFO: &str = r#"
version: '1.24'
kernels:
  - name: gemm_bf16
    execution_env:
      grf_count: 256
      simd_size: 16
      slm_size: 65536
      private_size: 1024
      has_barriers: true
    payload_arguments:
      - arg_type: arg_bypointer
        arg_index: 0
        offset: 0
        size: 8
        addrmode: stateless
      - arg_type: arg_bypointer
        arg_index: 1
        offset: 8
        size: 8
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 2
        offset: 16
        size: 4
        addrmode: stateful
  - name: reduce_fp32
    execution_env:
      grf_count: 128
      simd_size: 32
      slm_size: 16384
      private_size: 0
      has_barriers: 0
    payload_arguments:
      - arg_type: arg_bypointer
        arg_index: 0
        offset: 0
        size: 8
        addrmode: bindless
      - arg_type: arg_bypointer
        arg_index: 1
        offset: 8
        size: 8
        addrmode: slm
"#;

    #[test]
    fn parse_valid_multi_kernel_zebin() {
        let img = ZeBinBuilder::new()
            .add_kernel("gemm_bf16", vec![0x90; 64])
            .add_kernel("reduce_fp32", vec![0xAA; 32])
            .ze_info(SAMPLE_ZE_INFO)
            .add_symbol("global_lut", 0x1000, 64)
            .add_rela(
                "gemm_bf16",
                vec![ZeRelocation {
                    offset: 16,
                    sym_index: 1,
                    reloc_type: R_ZE_SYM_ADDR,
                    addend: 0x20,
                    has_explicit_addend: true,
                }],
            )
            .build();

        let module = parse_zebin(&img).expect("valid multi-kernel ZEBin must parse");
        assert_eq!(module.machine, EM_INTELGT);
        assert_eq!(module.kernels.len(), 2);
        assert_eq!(module.symbols.len(), 2); // STN_UNDEF + global_lut
        assert_eq!(module.symbols[1].name, "global_lut");

        let gemm = module.kernel("gemm_bf16").expect("gemm_bf16 present");
        assert_eq!(gemm.code.len(), 64);
        assert_eq!(gemm.execution_env.grf_count, 256);
        assert_eq!(gemm.execution_env.simd_size, 16);
        assert_eq!(gemm.execution_env.slm_size, 65536);
        assert_eq!(gemm.execution_env.private_size, 1024);
        assert!(gemm.execution_env.has_barriers);
        assert_eq!(gemm.payload_arguments.len(), 3);
        assert_eq!(gemm.payload_arguments[0].offset, 0);
        assert_eq!(gemm.payload_arguments[0].size, 8);
        assert_eq!(gemm.payload_arguments[0].addrmode, ZeAddrMode::Stateless);
        assert_eq!(gemm.payload_arguments[2].addrmode, ZeAddrMode::Stateful);
        assert_eq!(gemm.relocations.len(), 1);

        let reduce = module.kernel("reduce_fp32").expect("reduce_fp32 present");
        assert_eq!(reduce.execution_env.grf_count, 128);
        assert_eq!(reduce.execution_env.simd_size, 32);
        assert!(!reduce.execution_env.has_barriers);
        assert_eq!(reduce.payload_arguments[0].addrmode, ZeAddrMode::Bindless);
        assert_eq!(reduce.payload_arguments[1].addrmode, ZeAddrMode::Slm);
    }

    #[test]
    fn parse_em_none_generic_elf64_accepted() {
        let img = ZeBinBuilder::new()
            .machine(EM_NONE)
            .add_kernel("vec_add", vec![0x01, 0x02, 0x03, 0x04])
            .build();
        let module = parse_zebin(&img).expect("EM_NONE ELF64 must be accepted");
        assert_eq!(module.machine, EM_NONE);
        assert_eq!(module.kernels.len(), 1);
        assert_eq!(module.kernels[0].name, "vec_add");
    }

    #[test]
    fn reject_invalid_elf_headers() {
        let valid = ZeBinBuilder::new().add_kernel("k", vec![0; 16]).build();

        let mut bad_magic = valid.clone();
        bad_magic[0] = 0x00;
        assert_eq!(parse_zebin(&bad_magic), Err(ZeBinError::InvalidMagic));

        let mut bad_class = valid.clone();
        bad_class[4] = 1; // ELFCLASS32
        assert_eq!(parse_zebin(&bad_class), Err(ZeBinError::UnsupportedClass(1)));

        let mut bad_endian = valid.clone();
        bad_endian[5] = 2; // ELFDATA2MSB
        assert_eq!(parse_zebin(&bad_endian), Err(ZeBinError::UnsupportedEndianness(2)));

        let mut bad_machine = valid.clone();
        bad_machine[18..20].copy_from_slice(&0x003Eu16.to_le_bytes()); // EM_X86_64
        assert_eq!(
            parse_zebin(&bad_machine),
            Err(ZeBinError::UnsupportedMachine(0x003E))
        );
    }

    #[test]
    fn malformed_and_truncated_inputs_never_panic() {
        let valid = ZeBinBuilder::new()
            .add_kernel("k", vec![0xCC; 32])
            .ze_info(SAMPLE_ZE_INFO)
            .build();

        // Every truncated prefix must return Err without panicking.
        for len in 0..valid.len() {
            let _ = parse_zebin(&valid[..len]);
        }

        // Corrupted e_shoff overflow.
        let mut corrupt = valid.clone();
        corrupt[40..48].copy_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(parse_zebin(&corrupt), Err(ZeBinError::InvalidSectionHeaderTable));

        // Corrupted e_shstrndx out of range.
        let mut bad_strndx = valid.clone();
        bad_strndx[62..64].copy_from_slice(&999u16.to_le_bytes());
        assert_eq!(parse_zebin(&bad_strndx), Err(ZeBinError::InvalidSectionHeaderTable));
    }

    #[test]
    fn patch_relocs_64bit_and_32bit_lo_hi() {
        // Test full 64-bit addressing above 4 GiB (e.g. Intel D270 480 GiB VRAM space).
        let base_addr: u64 = 0x0000_0078_1234_5600;
        let mut module = parse_zebin(
            &ZeBinBuilder::new()
                .add_kernel("d270_kernel", vec![0u8; 48])
                .add_symbol("weights_480g", 0, 1024)
                .add_rela(
                    "d270_kernel",
                    vec![
                        ZeRelocation {
                            offset: 0,
                            sym_index: 1,
                            reloc_type: R_ZE_SYM_ADDR,
                            addend: 0x78,
                            has_explicit_addend: true,
                        },
                        ZeRelocation {
                            offset: 16,
                            sym_index: 1,
                            reloc_type: R_ZE_SYM_ADDR_32,
                            addend: 0x78,
                            has_explicit_addend: true,
                        },
                        ZeRelocation {
                            offset: 24,
                            sym_index: 1,
                            reloc_type: R_ZE_SYM_ADDR_32_HI,
                            addend: 0x78,
                            has_explicit_addend: true,
                        },
                    ],
                )
                .build(),
        )
        .expect("parse");

        let patched = module
            .patch_kernel_relocs("d270_kernel", |sym| match sym {
                "weights_480g" => Some(base_addr),
                _ => None,
            })
            .expect("reloc patch must succeed");
        assert_eq!(patched, 3);

        let code = &module.kernel("d270_kernel").unwrap().code;
        let expected: u64 = 0x0000_0078_1234_5678;
        assert_eq!(u64::from_le_bytes(code[0..8].try_into().unwrap()), expected);
        assert_eq!(
            u32::from_le_bytes(code[16..20].try_into().unwrap()),
            0x1234_5678
        );
        assert_eq!(
            u32::from_le_bytes(code[24..28].try_into().unwrap()),
            0x0000_0078
        );
    }

    #[test]
    fn patch_relocs_rel_implicit_addend_and_error_cases() {
        let mut code = vec![0u8; 24];
        code[0..8].copy_from_slice(&0x10u64.to_le_bytes()); // implicit addend = +0x10

        let mut module = parse_zebin(
            &ZeBinBuilder::new()
                .add_kernel("rel_k", code)
                .add_symbol("buf", 0, 8)
                .add_rel(
                    "rel_k",
                    vec![ZeRelocation {
                        offset: 0,
                        sym_index: 1,
                        reloc_type: R_ZE_SYM_ADDR,
                        addend: 0,
                        has_explicit_addend: false,
                    }],
                )
                .build(),
        )
        .expect("parse");

        let count = module
            .patch_kernel_relocs("rel_k", |s| (s == "buf").then_some(0x0000_0028_0000_0000))
            .expect("REL patch");
        assert_eq!(count, 1);
        let patched_val = u64::from_le_bytes(module.kernel("rel_k").unwrap().code[0..8].try_into().unwrap());
        assert_eq!(patched_val, 0x0000_0028_0000_0010);

        // Out-of-bounds relocation
        let mut small = vec![0u8; 4];
        let oob = patch_zebin_relocs(
            &mut small,
            &[ZeRelocation {
                offset: 2,
                sym_index: 1,
                reloc_type: R_ZE_SYM_ADDR,
                addend: 0,
                has_explicit_addend: true,
            }],
            &module.symbols,
            |_| Some(0x1000),
        );
        assert!(matches!(oob, Err(ZeBinError::RelocOutOfBounds { .. })));

        // Unresolved symbol
        let mut buf = vec![0u8; 16];
        let unres = patch_zebin_relocs(
            &mut buf,
            &[ZeRelocation {
                offset: 0,
                sym_index: 1,
                reloc_type: R_ZE_SYM_ADDR,
                addend: 0,
                has_explicit_addend: true,
            }],
            &module.symbols,
            |_| None,
        );
        assert_eq!(unres, Err(ZeBinError::UnresolvedSymbol("buf".into())));

        // Unsupported relocation type
        let unsup = patch_zebin_relocs(
            &mut buf,
            &[ZeRelocation {
                offset: 0,
                sym_index: 1,
                reloc_type: 99,
                addend: 0,
                has_explicit_addend: true,
            }],
            &module.symbols,
            |_| Some(0x1000),
        );
        assert_eq!(unsup, Err(ZeBinError::UnsupportedRelocType(99)));
    }

    #[test]
    fn parse_ze_info_rejects_invalid_simd_size() {
        let bad = r#"
kernels:
  - name: bad_simd
    execution_env:
      simd_size: 64
"#;
        assert!(matches!(
            parse_ze_info(bad),
            Err(ZeBinError::InvalidZeInfoSyntax(_))
        ));
    }

    #[test]
    fn parse_zebin_alchemist_simd8_and_xehpc_256grf_simd32() {
        let ze_info = r#"
kernels:
  - name: alchemist_dpas
    execution_env:
      grf_count: 128
      simd_size: 8
      slm_size: 16384
      private_size: 64
      has_barriers: true
    payload_arguments:
      - arg_type: arg_bypointer
        arg_index: 0
        offset: 0
        size: 8
        addrmode: stateless
  - name: xehpc_gemm_fp64
    execution_env:
      grf_count: 256
      simd_size: 32
      slm_size: 65536
      private_size: 256
      has_barriers: true
    payload_arguments:
      - arg_type: arg_bypointer
        arg_index: 0
        offset: 0
        size: 8
        addrmode: stateless
"#;
        let img = ZeBinBuilder::new()
            .add_kernel("alchemist_dpas", vec![0x61; 32])
            .add_kernel("xehpc_gemm_fp64", vec![0x62; 64])
            .ze_info(ze_info)
            .build();
        let parsed = parse_zebin(&img).unwrap();
        assert_eq!(parsed.kernels.len(), 2);
        let alc = parsed.kernel("alchemist_dpas").unwrap();
        assert_eq!(alc.execution_env.simd_size, 8);
        assert_eq!(alc.execution_env.grf_count, 128);
        let hpc = parsed.kernel("xehpc_gemm_fp64").unwrap();
        assert_eq!(hpc.execution_env.simd_size, 32);
        assert_eq!(hpc.execution_env.grf_count, 256);
        assert_eq!(hpc.execution_env.slm_size, 65536);
    }
}
