//! SPIR-V binary validator for `vkCreateShaderModule`.

pub const SPIRV_MAGIC: u32 = 0x0723_0203;
pub const SPIRV_HEADER_WORDS: usize = 5;
pub const SPIRV_OP_ENTRY_POINT: u16 = 15;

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
}

/// Validates a SPIR-V module from a raw byte length and `u32` word pointer.
///
/// Checks:
/// - non-null pointer
/// - `code_size >= 20` (5 header words) and `code_size % 4 == 0`
/// - magic word == `0x07230203`
/// - version is SPIR-V 1.0..=1.6 with zero reserved bytes
/// - `bound > 0`, `schema == 0`
/// - instruction stream framing (each instruction has `word_count >= 1` and fits in buffer)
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

    let mut idx = SPIRV_HEADER_WORDS;
    let mut instruction_count: u32 = 0;
    let mut has_entry_point = false;

    while idx < words.len() {
        let header = words[idx];
        let inst_words = (header >> 16) as usize;
        let opcode = (header & 0xFFFF) as u16;
        if inst_words == 0 {
            return Err(SpirvError::InvalidWordCount);
        }
        if idx.saturating_add(inst_words) > words.len() {
            return Err(SpirvError::TruncatedInstruction);
        }
        if opcode == SPIRV_OP_ENTRY_POINT {
            has_entry_point = true;
        }
        instruction_count = instruction_count.saturating_add(1);
        idx += inst_words;
    }

    Ok(SpirvInfo {
        version_major: major,
        version_minor: minor,
        generator,
        bound,
        word_count: words.len(),
        instruction_count,
        has_entry_point,
    })
}
