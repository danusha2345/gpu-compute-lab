//! Pure `no_std` CUDA container classification, Fatbin wrapper/span parsing,
//! ELF64 header/section/SM-arch (`e_flags`) validation, and PTX text detection.
//!
//! All reads are strictly bounds-checked with zero `unsafe`, zero heap allocation,
//! and zero panics on truncated, misaligned, or corrupt inputs.

pub const CONTAINER_UNKNOWN: u32 = 0;
pub const CONTAINER_ELF64: u32 = 1;
pub const CONTAINER_FATBIN: u32 = 2;
pub const CONTAINER_FATBIN_WRAPPER: u32 = 3;
pub const CONTAINER_PTX: u32 = 4;

pub const ELF_MAGIC_BYTES: [u8; 4] = [0x7F, b'E', b'L', b'F'];
pub const ELF_MAGIC_LE: u32 = 0x464C_457F;
pub const FATBIN_MAGIC_LE: u32 = 0xBA55_ED50;
pub const FATBIN_WRAPPER_MAGIC_LE: u32 = 0x4662_43B1;

pub const ELFCLASS64: u8 = 2;
pub const ELFDATA2LSB: u8 = 1;
pub const EM_CUDA: u16 = 190;
pub const SHT_NOBITS: u32 = 8;

pub const ELF64_EHDR_MIN_SIZE: usize = 64;
pub const ELF64_SHDR_MIN_SIZE: usize = 64;
pub const FATBIN_HDR_MIN_SIZE: usize = 16;
pub const FATBIN_WRAPPER_MIN_SIZE: usize = 24;

pub const SM_TURING_75: u16 = 75;
pub const SM_AMPERE_80: u16 = 80;
pub const SM_AMPERE_86: u16 = 86;
pub const SM_AMPERE_87: u16 = 87;
pub const SM_ADA_89: u16 = 89;
pub const SM_HOPPER_90: u16 = 90;
pub const SM_BLACKWELL_100: u16 = 100;
pub const SM_BLACKWELL_101: u16 = 101;
pub const SM_BLACKWELL_120: u16 = 120;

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

/// Parsed `__fatBinC_Wrapper_t` (`0x466243b1`) header without dereferencing pointers.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct FatbinWrapperInfo {
    pub magic: u32,
    pub version: u32,
    pub data_ptr: u64,
    pub filename_ptr: u64,
}

/// Parses a `__fatBinC_Wrapper_t` (`0x466243b1`) wrapper structure from `data`.
/// Accepts either 16-byte (`magic, version, data_ptr`) or full 24-byte (`+ filename_ptr`) slices.
pub fn parse_fatbin_wrapper(data: &[u8]) -> Option<FatbinWrapperInfo> {
    let magic = read_u32_le(data, 0)?;
    if magic != FATBIN_WRAPPER_MAGIC_LE {
        return None;
    }
    let version = read_u32_le(data, 4)?;
    let data_ptr = read_u64_le(data, 8)?;
    if data_ptr == 0 {
        return None;
    }
    let filename_ptr = read_u64_le(data, 16).unwrap_or(0);
    Some(FatbinWrapperInfo {
        magic,
        version,
        data_ptr,
        filename_ptr,
    })
}

/// Computes the total byte span (`header_size + fat_size`) of a `0xBA55ED50` fatbin header
/// using overflow-checked arithmetic. Returns `None` on bad magic, `header_size < 16`, or overflow.
pub fn fatbin_span_len(hdr_bytes: &[u8]) -> Option<usize> {
    let magic = read_u32_le(hdr_bytes, 0)?;
    if magic != FATBIN_MAGIC_LE {
        return None;
    }
    let hsz = read_u16_le(hdr_bytes, 6)? as usize;
    if hsz < FATBIN_HDR_MIN_SIZE {
        return None;
    }
    let fsz_u64 = read_u64_le(hdr_bytes, 8)?;
    let fsz = usize::try_from(fsz_u64).ok()?;
    hsz.checked_add(fsz)
}

/// Bounds-checked PTX assembly text detector.
///
/// Rejects binary container magics (`\x7fELF`, `0xBA55ED50`, `0x466243b1`), skips leading ASCII
/// whitespace and C/C++-style comments (`// ...` and `/* ... */`), stops at the first NUL byte,
/// and returns `true` iff the first non-comment token begins with `.version` or `.target`.
pub fn looks_like_ptx(buf: &[u8]) -> bool {
    if buf.is_empty() {
        return false;
    }
    if let Some(m) = read_u32_le(buf, 0) {
        if m == ELF_MAGIC_LE || m == FATBIN_MAGIC_LE || m == FATBIN_WRAPPER_MAGIC_LE {
            return false;
        }
    }
    let n = buf.len();
    let mut i = 0usize;
    while i < n {
        let c = buf[i];
        if c == 0 {
            return false;
        }
        if matches!(c, b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
            continue;
        }
        if c == b'/' && i + 1 < n && buf[i + 1] == b'/' {
            i += 2;
            while i < n && buf[i] != 0 && buf[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && i + 1 < n && buf[i + 1] == b'*' {
            i += 2;
            let mut closed = false;
            while i + 1 < n && buf[i] != 0 {
                if buf[i] == b'*' && buf[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return false;
            }
            continue;
        }
        let rem = &buf[i..];
        return rem.starts_with(b".version") || rem.starts_with(b".target");
    }
    false
}

/// Classifies an input buffer as `CONTAINER_ELF64`, `CONTAINER_FATBIN`,
/// `CONTAINER_FATBIN_WRAPPER`, `CONTAINER_PTX`, or `CONTAINER_UNKNOWN`.
pub fn classify_container(data: &[u8]) -> u32 {
    if let Some(m) = read_u32_le(data, 0) {
        match m {
            ELF_MAGIC_LE => return CONTAINER_ELF64,
            FATBIN_MAGIC_LE => return CONTAINER_FATBIN,
            FATBIN_WRAPPER_MAGIC_LE => return CONTAINER_FATBIN_WRAPPER,
            _ => {}
        }
    }
    if looks_like_ptx(data) {
        CONTAINER_PTX
    } else {
        CONTAINER_UNKNOWN
    }
}

/// Extracts `(sm_arch, virtual_sm)` from a CUDA ELF64 `e_flags` field.
///
/// In NVIDIA CUDA cubins (`EM_CUDA == 190`):
/// - `e_flags & 0xFF` encodes the concrete SM target (e.g. `75`, `80`, `86`, `89`, `90`, `100`, `120`)
/// - `(e_flags >> 16) & 0xFF` encodes the virtual SM architecture when present.
#[inline]
pub const fn extract_sm_from_eflags(e_flags: u32) -> (u16, u16) {
    let sm = (e_flags & 0xFF) as u16;
    let vsm = ((e_flags >> 16) & 0xFF) as u16;
    (sm, vsm)
}

/// Returns `true` if `sm` is a recognized Turing..Blackwell compute capability (`sm_75..sm_120`).
#[inline]
pub const fn is_supported_sm_arch(sm: u16) -> bool {
    matches!(
        sm,
        SM_TURING_75
            | SM_AMPERE_80
            | SM_AMPERE_86
            | SM_AMPERE_87
            | SM_ADA_89
            | SM_HOPPER_90
            | SM_BLACKWELL_100
            | SM_BLACKWELL_101
            | SM_BLACKWELL_120
    )
}

/// Validated ELF64 file header summary with decoded CUDA SM architecture fields.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Elf64HeaderSummary {
    pub e_type: u16,
    pub e_machine: u16,
    pub e_flags: u32,
    pub e_shoff: u64,
    pub e_shentsize: u16,
    pub e_shnum: u16,
    pub e_shstrndx: u16,
    pub sm_arch: u16,
    pub virtual_sm: u16,
    pub is_cuda: u8,
    pub _pad: u8,
}

/// Validated ELF64 section header entry.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Elf64SectionSummary {
    pub sh_name: u32,
    pub sh_type: u32,
    pub sh_flags: u64,
    pub sh_addr: u64,
    pub sh_offset: u64,
    pub sh_size: u64,
    pub sh_link: u32,
    pub sh_info: u32,
    pub sh_entsize: u64,
}

/// Parses and validates an ELF64 little-endian header and verifies that its section header table
/// (if present) fits completely within `data`.
pub fn parse_elf64_header(data: &[u8]) -> Option<Elf64HeaderSummary> {
    if data.len() < ELF64_EHDR_MIN_SIZE {
        return None;
    }
    if data[0..4] != ELF_MAGIC_BYTES || data[4] != ELFCLASS64 || data[5] != ELFDATA2LSB {
        return None;
    }
    let e_type = read_u16_le(data, 16)?;
    let e_machine = read_u16_le(data, 18)?;
    let e_shoff = read_u64_le(data, 40)?;
    let e_flags = read_u32_le(data, 48)?;
    let e_ehsize = read_u16_le(data, 52)?;
    let e_shentsize = read_u16_le(data, 58)?;
    let e_shnum = read_u16_le(data, 60)?;
    let e_shstrndx = read_u16_le(data, 62)?;

    if (e_ehsize as usize) < ELF64_EHDR_MIN_SIZE {
        return None;
    }
    if e_shnum > 0 {
        if e_shoff == 0 || (e_shentsize as usize) < ELF64_SHDR_MIN_SIZE {
            return None;
        }
        if e_shstrndx >= e_shnum {
            return None;
        }
        let shoff = usize::try_from(e_shoff).ok()?;
        let table_bytes = (e_shnum as usize).checked_mul(e_shentsize as usize)?;
        let table_end = shoff.checked_add(table_bytes)?;
        if table_end > data.len() {
            return None;
        }
    }
    let is_cuda = u8::from(e_machine == EM_CUDA);
    let (sm_arch, virtual_sm) = if is_cuda != 0 {
        extract_sm_from_eflags(e_flags)
    } else {
        (0, 0)
    };
    Some(Elf64HeaderSummary {
        e_type,
        e_machine,
        e_flags,
        e_shoff,
        e_shentsize,
        e_shnum,
        e_shstrndx,
        sm_arch,
        virtual_sm,
        is_cuda,
        _pad: 0,
    })
}

/// Parses and bounds-checks section header `index` of a previously validated ELF64 image.
/// For non-`SHT_NOBITS` sections, verifies `sh_offset + sh_size <= data.len()`.
pub fn parse_elf64_section(
    data: &[u8],
    hdr: &Elf64HeaderSummary,
    index: u16,
) -> Option<Elf64SectionSummary> {
    if index >= hdr.e_shnum || hdr.e_shoff == 0 || (hdr.e_shentsize as usize) < ELF64_SHDR_MIN_SIZE
    {
        return None;
    }
    let shoff = usize::try_from(hdr.e_shoff).ok()?;
    let rel = (index as usize).checked_mul(hdr.e_shentsize as usize)?;
    let off = shoff.checked_add(rel)?;
    if off.checked_add(ELF64_SHDR_MIN_SIZE)? > data.len() {
        return None;
    }
    let sh_name = read_u32_le(data, off)?;
    let sh_type = read_u32_le(data, off + 4)?;
    let sh_flags = read_u64_le(data, off + 8)?;
    let sh_addr = read_u64_le(data, off + 16)?;
    let sh_offset = read_u64_le(data, off + 24)?;
    let sh_size = read_u64_le(data, off + 32)?;
    let sh_link = read_u32_le(data, off + 40)?;
    let sh_info = read_u32_le(data, off + 44)?;
    let sh_entsize = read_u64_le(data, off + 56)?;

    if sh_type != SHT_NOBITS && sh_size > 0 {
        let s_off = usize::try_from(sh_offset).ok()?;
        let s_sz = usize::try_from(sh_size).ok()?;
        let s_end = s_off.checked_add(s_sz)?;
        if s_end > data.len() {
            return None;
        }
    }
    Some(Elf64SectionSummary {
        sh_name,
        sh_type,
        sh_flags,
        sh_addr,
        sh_offset,
        sh_size,
        sh_link,
        sh_info,
        sh_entsize,
    })
}

/// Validates an ELF64 header AND every section header/payload extent in `data`.
pub fn validate_elf64_all_sections(data: &[u8]) -> Option<Elf64HeaderSummary> {
    let hdr = parse_elf64_header(data)?;
    for i in 0..hdr.e_shnum {
        let _ = parse_elf64_section(data, &hdr, i)?;
    }
    Some(hdr)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_minimal_cuda_elf(sm: u16, vsm: u16, shnum: u16) -> [u8; 256] {
        let mut buf = [0u8; 256];
        buf[0..4].copy_from_slice(&ELF_MAGIC_BYTES);
        buf[4] = ELFCLASS64;
        buf[5] = ELFDATA2LSB;
        buf[6] = 1; // EV_CURRENT
        buf[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
        buf[18..20].copy_from_slice(&EM_CUDA.to_le_bytes());
        let e_flags = (sm as u32) | ((vsm as u32) << 16) | 0x0500;
        buf[48..52].copy_from_slice(&e_flags.to_le_bytes());
        buf[52..54].copy_from_slice(&64u16.to_le_bytes()); // e_ehsize
        if shnum > 0 {
            buf[40..48].copy_from_slice(&64u64.to_le_bytes()); // e_shoff
            buf[58..60].copy_from_slice(&64u16.to_le_bytes()); // e_shentsize
            buf[60..62].copy_from_slice(&shnum.to_le_bytes()); // e_shnum
            buf[62..64].copy_from_slice(&0u16.to_le_bytes()); // e_shstrndx
        }
        buf
    }

    #[test]
    fn sm_arch_turing_through_blackwell() {
        let sms = [
            SM_TURING_75,
            SM_AMPERE_80,
            SM_AMPERE_86,
            SM_AMPERE_87,
            SM_ADA_89,
            SM_HOPPER_90,
            SM_BLACKWELL_100,
            SM_BLACKWELL_101,
            SM_BLACKWELL_120,
        ];
        for sm in sms {
            assert!(is_supported_sm_arch(sm), "sm_{} should be supported", sm);
            let elf = make_minimal_cuda_elf(sm, sm, 2);
            let hdr = validate_elf64_all_sections(&elf).expect("valid minimal CUDA ELF64");
            assert_eq!(hdr.is_cuda, 1);
            assert_eq!(hdr.sm_arch, sm);
            assert_eq!(hdr.virtual_sm, sm);
            assert_eq!(classify_container(&elf), CONTAINER_ELF64);
        }
        assert!(!is_supported_sm_arch(52));
        assert!(!is_supported_sm_arch(61));
        assert!(!is_supported_sm_arch(0));
    }

    #[test]
    fn fatbin_wrapper_and_span_validation() {
        let mut wrap = [0u8; 24];
        wrap[0..4].copy_from_slice(&FATBIN_WRAPPER_MAGIC_LE.to_le_bytes());
        wrap[4..8].copy_from_slice(&1u32.to_le_bytes());
        wrap[8..16].copy_from_slice(&0x0000_7FF6_1234_0000u64.to_le_bytes());
        wrap[16..24].copy_from_slice(&0x0000_7FF6_1235_0000u64.to_le_bytes());

        assert_eq!(classify_container(&wrap), CONTAINER_FATBIN_WRAPPER);
        let w = parse_fatbin_wrapper(&wrap).expect("valid wrapper");
        assert_eq!(w.version, 1);
        assert_eq!(w.data_ptr, 0x0000_7FF6_1234_0000);
        assert_eq!(w.filename_ptr, 0x0000_7FF6_1235_0000);

        // Null data_ptr rejected
        let mut null_wrap = wrap;
        null_wrap[8..16].copy_from_slice(&0u64.to_le_bytes());
        assert_eq!(parse_fatbin_wrapper(&null_wrap), None);
        // Truncated wrapper rejected
        assert_eq!(parse_fatbin_wrapper(&wrap[..12]), None);

        // Fatbin span length
        let mut fb = [0u8; 16];
        fb[0..4].copy_from_slice(&FATBIN_MAGIC_LE.to_le_bytes());
        fb[4..6].copy_from_slice(&1u16.to_le_bytes());
        fb[6..8].copy_from_slice(&16u16.to_le_bytes());
        fb[8..16].copy_from_slice(&4096u64.to_le_bytes());
        assert_eq!(classify_container(&fb), CONTAINER_FATBIN);
        assert_eq!(fatbin_span_len(&fb), Some(4112));

        // Corrupt header_size < 16 rejected
        let mut bad_hsz = fb;
        bad_hsz[6..8].copy_from_slice(&8u16.to_le_bytes());
        assert_eq!(fatbin_span_len(&bad_hsz), None);

        // Overflowing fat_size rejected
        let mut ovf = fb;
        ovf[8..16].copy_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(fatbin_span_len(&ovf), None);

        // Truncated fatbin header rejected
        assert_eq!(fatbin_span_len(&fb[..10]), None);
    }

    #[test]
    fn malformed_elf64_rejection() {
        let base = make_minimal_cuda_elf(86, 86, 2);

        // Truncated header
        assert_eq!(parse_elf64_header(&base[..63]), None);
        assert_eq!(parse_elf64_header(&[]), None);

        // Wrong ELF class (32-bit)
        let mut elf32 = base;
        elf32[4] = 1;
        assert_eq!(parse_elf64_header(&elf32), None);

        // Big-endian rejected
        let mut be = base;
        be[5] = 2;
        assert_eq!(parse_elf64_header(&be), None);

        // e_shstrndx >= e_shnum rejected
        let mut bad_strndx = base;
        bad_strndx[62..64].copy_from_slice(&2u16.to_le_bytes());
        assert_eq!(parse_elf64_header(&bad_strndx), None);

        // Section table extends past end of buffer
        let mut oob_sht = base;
        oob_sht[60..62].copy_from_slice(&10u16.to_le_bytes());
        assert_eq!(parse_elf64_header(&oob_sht), None);

        // Section payload out of bounds rejected by validate_elf64_all_sections
        let mut bad_sec = base;
        // Section 1 is at offset 64 + 64 = 128
        bad_sec[128 + 4..128 + 8].copy_from_slice(&1u32.to_le_bytes()); // SHT_PROGBITS
        bad_sec[128 + 24..128 + 32].copy_from_slice(&200u64.to_le_bytes()); // sh_offset
        bad_sec[128 + 32..128 + 40].copy_from_slice(&100u64.to_le_bytes()); // sh_size -> 300 > 256
        assert!(parse_elf64_header(&bad_sec).is_some());
        assert_eq!(validate_elf64_all_sections(&bad_sec), None);

        // SHT_NOBITS with large sh_size is allowed (occupies no file bytes)
        let mut nobits = bad_sec;
        nobits[128 + 4..128 + 8].copy_from_slice(&SHT_NOBITS.to_le_bytes());
        assert!(validate_elf64_all_sections(&nobits).is_some());
    }

    #[test]
    fn ptx_detection_and_edge_cases() {
        assert!(looks_like_ptx(b".version 8.5\n.target sm_89\n"));
        assert!(looks_like_ptx(b"  \t\r\n // header comment\n/* block\ncomment */\n.target sm_120\n"));
        assert_eq!(classify_container(b"// ptx\n.version 8.7\n"), CONTAINER_PTX);

        assert!(!looks_like_ptx(b""));
        assert!(!looks_like_ptx(b"\0.version 8.0"));
        assert!(!looks_like_ptx(b"/* unterminated comment .version 8.0"));
        assert!(!looks_like_ptx(b"random text"));
        assert!(!looks_like_ptx(&ELF_MAGIC_BYTES));
        assert!(!looks_like_ptx(&FATBIN_MAGIC_LE.to_le_bytes()));
        assert!(!looks_like_ptx(&FATBIN_WRAPPER_MAGIC_LE.to_le_bytes()));
    }
}
