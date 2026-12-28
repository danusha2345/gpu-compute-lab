//! SPIR-V binary validator and inspector for `vkCreateShaderModule`.
//!
//! Parses header framing plus:
//! - `OpEntryPoint` (opcode 15): execution model (Vertex=0, Fragment=4, GLCompute=5, ...),
//!   entry-point `<id>`, and NUL-terminated UTF-8 entry-point name.
//! - `OpExecutionMode` (opcode 16): `LocalSize` (mode 17) X/Y/Z workgroup dimensions.
//! - `OpDecorate` (opcode 71): `DescriptorSet` (34) and `Binding` (33) resource decorations.

pub const SPIRV_MAGIC: u32 = 0x0723_0203;
pub const SPIRV_HEADER_WORDS: usize = 5;

pub const SPIRV_OP_ENTRY_POINT: u16 = 15;
pub const SPIRV_OP_EXECUTION_MODE: u16 = 16;
pub const SPIRV_OP_DECORATE: u16 = 71;

pub const SPIRV_EXEC_MODEL_VERTEX: u32 = 0;
pub const SPIRV_EXEC_MODEL_TESS_CONTROL: u32 = 1;
pub const SPIRV_EXEC_MODEL_TESS_EVAL: u32 = 2;
pub const SPIRV_EXEC_MODEL_GEOMETRY: u32 = 3;
pub const SPIRV_EXEC_MODEL_FRAGMENT: u32 = 4;
pub const SPIRV_EXEC_MODEL_GL_COMPUTE: u32 = 5;
pub const SPIRV_EXEC_MODEL_KERNEL: u32 = 6;

pub const SPIRV_EXEC_MODE_LOCAL_SIZE: u32 = 17;

pub const SPIRV_DECORATION_BINDING: u32 = 33;
pub const SPIRV_DECORATION_DESCRIPTOR_SET: u32 = 34;

pub const SPIRV_MAX_ENTRY_NAME: usize = 64;
pub const SPIRV_MAX_BINDINGS: usize = 16;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SpirvExecutionModel {
    Vertex,
    Fragment,
    Compute,
    Other(u32),
}

impl SpirvExecutionModel {
    pub const fn from_raw(raw: u32) -> Self {
        match raw {
            SPIRV_EXEC_MODEL_VERTEX => Self::Vertex,
            SPIRV_EXEC_MODEL_FRAGMENT => Self::Fragment,
            SPIRV_EXEC_MODEL_GL_COMPUTE => Self::Compute,
            other => Self::Other(other),
        }
    }

    pub const fn as_raw(self) -> u32 {
        match self {
            Self::Vertex => SPIRV_EXEC_MODEL_VERTEX,
            Self::Fragment => SPIRV_EXEC_MODEL_FRAGMENT,
            Self::Compute => SPIRV_EXEC_MODEL_GL_COMPUTE,
            Self::Other(v) => v,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SpirvDescriptorBinding {
    pub target_id: u32,
    pub descriptor_set: u32,
    pub binding: u32,
    pub has_descriptor_set: bool,
    pub has_binding: bool,
}

impl SpirvDescriptorBinding {
    pub const fn empty() -> Self {
        Self {
            target_id: 0,
            descriptor_set: 0,
            binding: 0,
            has_descriptor_set: false,
            has_binding: false,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SpirvError {
    NullCode,
    UnalignedSize,
    TooShort,
    BadMagic(u32),
    UnsupportedVersion(u32),
    ZeroBound,
    NonZeroSchema(u32),
    TruncatedInstruction,
    InvalidWordCount,
    MalformedEntryPoint,
    MalformedExecutionMode,
    MalformedDecoration,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SpirvInfo {
    pub version_major: u8,
    pub version_minor: u8,
    pub generator: u32,
    pub bound: u32,
    pub word_count: usize,
    pub instruction_count: u32,
    pub has_entry_point: bool,
    pub entry_point_count: u32,
    pub execution_model: u32,
    pub entry_point_id: u32,
    pub entry_name: [u8; SPIRV_MAX_ENTRY_NAME],
    pub entry_name_len: usize,
    pub has_local_size: bool,
    pub local_size: [u32; 3],
    pub bindings: [SpirvDescriptorBinding; SPIRV_MAX_BINDINGS],
    pub binding_count: usize,
}

impl SpirvInfo {
    pub const fn empty() -> Self {
        Self {
            version_major: 0,
            version_minor: 0,
            generator: 0,
            bound: 0,
            word_count: 0,
            instruction_count: 0,
            has_entry_point: false,
            entry_point_count: 0,
            execution_model: 0,
            entry_point_id: 0,
            entry_name: [0u8; SPIRV_MAX_ENTRY_NAME],
            entry_name_len: 0,
            has_local_size: false,
            local_size: [0, 0, 0],
            bindings: [SpirvDescriptorBinding::empty(); SPIRV_MAX_BINDINGS],
            binding_count: 0,
        }
    }

    pub const fn execution_model_kind(&self) -> Option<SpirvExecutionModel> {
        if self.has_entry_point {
            Some(SpirvExecutionModel::from_raw(self.execution_model))
        } else {
            None
        }
    }

    pub fn entry_name_bytes(&self) -> &[u8] {
        &self.entry_name[..self.entry_name_len]
    }

    pub fn entry_name_str(&self) -> Option<&str> {
        core::str::from_utf8(self.entry_name_bytes()).ok()
    }

    pub fn bindings_slice(&self) -> &[SpirvDescriptorBinding] {
        &self.bindings[..self.binding_count]
    }

    pub fn find_binding(&self, target_id: u32) -> Option<&SpirvDescriptorBinding> {
        let mut i = 0;
        while i < self.binding_count {
            if self.bindings[i].target_id == target_id {
                return Some(&self.bindings[i]);
            }
            i += 1;
        }
        None
    }
}

/// C-ABI inspection summary exported to `gcl_vk_icd.c` and tests.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GclSpirvInspection {
    pub version_major: u8,
    pub version_minor: u8,
    pub has_entry_point: u8,
    pub has_local_size: u8,
    pub execution_model: u32,
    pub entry_point_id: u32,
    pub local_size: [u32; 3],
    pub binding_count: u32,
    pub entry_name: [u8; SPIRV_MAX_ENTRY_NAME],
}

impl From<&SpirvInfo> for GclSpirvInspection {
    fn from(info: &SpirvInfo) -> Self {
        Self {
            version_major: info.version_major,
            version_minor: info.version_minor,
            has_entry_point: if info.has_entry_point { 1 } else { 0 },
            has_local_size: if info.has_local_size { 1 } else { 0 },
            execution_model: info.execution_model,
            entry_point_id: info.entry_point_id,
            local_size: info.local_size,
            binding_count: info.binding_count as u32,
            entry_name: info.entry_name,
        }
    }
}

/// Decodes a NUL-terminated SPIR-V literal string from `name_words` into `out_buf`.
/// Returns the byte length (excluding NUL) on success, or `Err(MalformedEntryPoint)`
/// if no NUL terminator is present within `name_words`.
fn parse_spirv_literal_string(
    name_words: &[u32],
    out_buf: &mut [u8; SPIRV_MAX_ENTRY_NAME],
) -> Result<usize, SpirvError> {
    if name_words.is_empty() {
        return Err(SpirvError::MalformedEntryPoint);
    }
    let mut len = 0usize;
    let mut found_nul = false;
    for &word in name_words {
        let bytes = word.to_le_bytes();
        for &b in &bytes {
            if b == 0 {
                found_nul = true;
                break;
            }
            if len < SPIRV_MAX_ENTRY_NAME - 1 {
                out_buf[len] = b;
                len += 1;
            }
        }
        if found_nul {
            break;
        }
    }
    if !found_nul {
        return Err(SpirvError::MalformedEntryPoint);
    }
    out_buf[len] = 0;
    Ok(len)
}

fn upsert_binding(
    bindings: &mut [SpirvDescriptorBinding; SPIRV_MAX_BINDINGS],
    binding_count: &mut usize,
    target_id: u32,
    is_descriptor_set: bool,
    value: u32,
) {
    let mut i = 0;
    while i < *binding_count {
        if bindings[i].target_id == target_id {
            if is_descriptor_set {
                bindings[i].descriptor_set = value;
                bindings[i].has_descriptor_set = true;
            } else {
                bindings[i].binding = value;
                bindings[i].has_binding = true;
            }
            return;
        }
        i += 1;
    }
    if *binding_count < SPIRV_MAX_BINDINGS {
        let slot = &mut bindings[*binding_count];
        *slot = SpirvDescriptorBinding::empty();
        slot.target_id = target_id;
        if is_descriptor_set {
            slot.descriptor_set = value;
            slot.has_descriptor_set = true;
        } else {
            slot.binding = value;
            slot.has_binding = true;
        }
        *binding_count += 1;
    }
}

/// Validates and inspects a SPIR-V module from a raw byte length and `u32` word pointer.
///
/// Checks:
/// - non-null pointer
/// - `code_size >= 20` (5 header words) and `code_size % 4 == 0`
/// - magic word == `0x07230203`
/// - version is SPIR-V 1.0..=1.6 with zero reserved bytes
/// - `bound > 0`, `schema == 0`
/// - instruction stream framing (each instruction has `word_count >= 1` and fits in buffer)
/// - `OpEntryPoint`, `OpExecutionMode` (`LocalSize`), and `OpDecorate` (`DescriptorSet`/`Binding`)
pub unsafe fn validate_spirv_raw(code_size: usize, code: *const u32) -> Result<SpirvInfo, SpirvError> {
    if code.is_null() {
        return Err(SpirvError::NullCode);
    }
    if code_size % 4 != 0 {
        return Err(SpirvError::UnalignedSize);
    }
    let word_count = code_size / 4;
    if word_count < SPIRV_HEADER_WORDS {
        return Err(SpirvError::TooShort);
    }

    let words = unsafe { core::slice::from_raw_parts(code, word_count) };
    validate_spirv_words(words)
}

pub fn validate_spirv_words(words: &[u32]) -> Result<SpirvInfo, SpirvError> {
    if words.len() < SPIRV_HEADER_WORDS {
        return Err(SpirvError::TooShort);
    }

    let magic = words[0];
    if magic != SPIRV_MAGIC {
        return Err(SpirvError::BadMagic(magic));
    }

    let version_word = words[1];
    let high_reserved = (version_word >> 24) & 0xFF;
    let major = ((version_word >> 16) & 0xFF) as u8;
    let minor = ((version_word >> 8) & 0xFF) as u8;
    let low_reserved = version_word & 0xFF;
    if high_reserved != 0 || low_reserved != 0 || major != 1 || minor > 6 {
        return Err(SpirvError::UnsupportedVersion(version_word));
    }

    let generator = words[2];
    let bound = words[3];
    if bound == 0 {
        return Err(SpirvError::ZeroBound);
    }
    let schema = words[4];
    if schema != 0 {
        return Err(SpirvError::NonZeroSchema(schema));
    }

    let mut info = SpirvInfo::empty();
    info.version_major = major;
    info.version_minor = minor;
    info.generator = generator;
    info.bound = bound;
    info.word_count = words.len();

    let mut idx = SPIRV_HEADER_WORDS;

    while idx < words.len() {
        let header = words[idx];
        let inst_words = (header >> 16) as usize;
        let opcode = (header & 0xFFFF) as u16;
        if inst_words == 0 {
            return Err(SpirvError::InvalidWordCount);
        }
        let end = idx.saturating_add(inst_words);
        if end > words.len() {
            return Err(SpirvError::TruncatedInstruction);
        }
        let inst = &words[idx..end];

        match opcode {
            SPIRV_OP_ENTRY_POINT => {
                // OpEntryPoint: [header, execution_model, entry_point_id, name_words..., interface_ids...]
                if inst.len() < 4 {
                    return Err(SpirvError::MalformedEntryPoint);
                }
                let exec_model = inst[1];
                let entry_id = inst[2];
                if entry_id == 0 || entry_id >= bound {
                    return Err(SpirvError::MalformedEntryPoint);
                }
                let mut name_buf = [0u8; SPIRV_MAX_ENTRY_NAME];
                let name_len = parse_spirv_literal_string(&inst[3..], &mut name_buf)?;
                if !info.has_entry_point {
                    info.has_entry_point = true;
                    info.execution_model = exec_model;
                    info.entry_point_id = entry_id;
                    info.entry_name = name_buf;
                    info.entry_name_len = name_len;
                }
                info.entry_point_count = info.entry_point_count.saturating_add(1);
            }
            SPIRV_OP_EXECUTION_MODE => {
                // OpExecutionMode: [header, entry_point_id, mode, literals...]
                if inst.len() < 3 {
                    return Err(SpirvError::MalformedExecutionMode);
                }
                let target_id = inst[1];
                let mode = inst[2];
                if target_id == 0 || target_id >= bound {
                    return Err(SpirvError::MalformedExecutionMode);
                }
                if mode == SPIRV_EXEC_MODE_LOCAL_SIZE {
                    if inst.len() < 6 {
                        return Err(SpirvError::MalformedExecutionMode);
                    }
                    if !info.has_local_size || target_id == info.entry_point_id {
                        info.has_local_size = true;
                        info.local_size = [inst[3], inst[4], inst[5]];
                    }
                }
            }
            SPIRV_OP_DECORATE => {
                // OpDecorate: [header, target_id, decoration, literals...]
                if inst.len() < 3 {
                    return Err(SpirvError::MalformedDecoration);
                }
                let target_id = inst[1];
                let decoration = inst[2];
                if target_id == 0 || target_id >= bound {
                    return Err(SpirvError::MalformedDecoration);
                }
                if decoration == SPIRV_DECORATION_DESCRIPTOR_SET {
                    if inst.len() < 4 {
                        return Err(SpirvError::MalformedDecoration);
                    }
                    upsert_binding(
                        &mut info.bindings,
                        &mut info.binding_count,
                        target_id,
                        true,
                        inst[3],
                    );
                } else if decoration == SPIRV_DECORATION_BINDING {
                    if inst.len() < 4 {
                        return Err(SpirvError::MalformedDecoration);
                    }
                    upsert_binding(
                        &mut info.bindings,
                        &mut info.binding_count,
                        target_id,
                        false,
                        inst[3],
                    );
                }
            }
            _ => {}
        }

        info.instruction_count = info.instruction_count.saturating_add(1);
        idx = end;
    }

    Ok(info)
}
