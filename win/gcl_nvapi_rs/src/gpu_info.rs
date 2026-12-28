//! Universal Turing..Blackwell GPU architecture helpers, PCI ID packing,
//! BDF string parsing, and typed opaque NVAPI handle encoding/decoding.

pub const NVIDIA_VENDOR_ID: u16 = 0x10DE;

const PHYS_HANDLE_TAG: usize = 0x1000_0000;
const LOGIC_HANDLE_TAG: usize = 0x2000_0000;
const DISP_HANDLE_TAG: usize = 0x3000_0000;
const HANDLE_TAG_MASK: usize = 0xF000_0000;
const HANDLE_STRIDE: usize = 0x100;

/// CUDA cores per SM across NVIDIA architectures (universal Turing..Blackwell + legacy).
#[inline]
pub const fn cores_per_sm(cc_major: u32, cc_minor: u32) -> u32 {
    match (cc_major, cc_minor) {
        // Blackwell (sm_100, sm_101, sm_120, sm_121)
        (10..=12, _) => 128,
        // Hopper (sm_90)
        (9, _) => 128,
        // Ampere A100 (sm_80) vs GA10x/Orin (sm_86, sm_87) vs Ada (sm_89)
        (8, 0) => 64,
        (8, _) => 128,
        // Volta (sm_70, sm_72) & Turing (sm_75)
        (7, _) => 64,
        // Pascal GP100 (sm_60) vs GP10x (sm_61, sm_62)
        (6, 0) => 64,
        (6, _) => 128,
        // Maxwell (sm_5x)
        (5, _) => 128,
        // Kepler (sm_3x)
        (3, _) => 192,
        // Unknown future architecture fallback
        _ if cc_major > 12 => 128,
        _ => 64,
    }
}

#[inline]
pub const fn compute_core_count(cc_major: u32, cc_minor: u32, sm_count: u32) -> u32 {
    sm_count.saturating_mul(cores_per_sm(cc_major, cc_minor))
}

#[inline]
pub const fn default_vbios_for_arch(cc_major: u32, cc_minor: u32) -> &'static [u8] {
    match (cc_major, cc_minor) {
        (10..=12, _) => b"98.02.00.00.00", // Blackwell
        (9, _) => b"96.00.00.00.00",       // Hopper
        (8, 9) => b"95.02.00.00.00",       // Ada Lovelace
        (8, _) => b"94.02.00.00.00",       // Ampere
        (7, 5) => b"90.02.00.00.00",       // Turing
        (7, _) => b"88.00.00.00.00",       // Volta
        _ => b"94.02.00.00.00",
    }
}

/// Packs PCI identifiers into NVAPI's expected format:
/// - `pDeviceId`: `(pci_device_id << 16) | 0x10DE`
/// - `pExtDeviceId`: `pci_device_id` (16-bit)
/// Accepts either a raw 16-bit device ID (e.g. `0x2206`) or an already-packed
/// 32-bit `dev<<16 | 0x10DE` (e.g. `0x220610DE`, as returned by `gclQueryPciIds`).
#[inline]
pub const fn pack_pci_identifiers(
    raw_dev_id: u32,
    raw_subsys_id: u32,
    raw_rev_id: u32,
) -> (u32, u32, u32, u32) {
    let (packed_dev, ext_dev) = if (raw_dev_id & 0xFFFF) == NVIDIA_VENDOR_ID as u32
        && (raw_dev_id >> 16) != 0
    {
        (raw_dev_id, (raw_dev_id >> 16) & 0xFFFF)
    } else {
        let dev16 = raw_dev_id & 0xFFFF;
        ((dev16 << 16) | (NVIDIA_VENDOR_ID as u32), dev16)
    };
    let rev = if raw_rev_id == 0 { 0xA1 } else { raw_rev_id & 0xFF };
    (packed_dev, raw_subsys_id, rev, ext_dev)
}

#[inline]
fn parse_hex_u32(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() || bytes.len() > 8 {
        return None;
    }
    let mut val: u32 = 0;
    for &b in bytes {
        let d = match b {
            b'0'..=b'9' => (b - b'0') as u32,
            b'a'..=b'f' => (b - b'a' + 10) as u32,
            b'A'..=b'F' => (b - b'A' + 10) as u32,
            _ => return None,
        };
        val = (val << 4) | d;
    }
    Some(val)
}

/// Parses a PCI BDF string such as `"0000:01:00.0"` or `"00000000:81:00.0"`
/// into `(domain, bus, slot, func)`.
pub fn parse_pci_bus_id(s: &[u8]) -> Option<(u32, u32, u32, u32)> {
    // Trim trailing NUL / whitespace
    let mut end = 0;
    while end < s.len() && s[end] != 0 {
        end += 1;
    }
    let mut trimmed = &s[..end];
    while !trimmed.is_empty() && trimmed[0].is_ascii_whitespace() {
        trimmed = &trimmed[1..];
    }
    while !trimmed.is_empty() && trimmed[trimmed.len() - 1].is_ascii_whitespace() {
        trimmed = &trimmed[..trimmed.len() - 1];
    }

    let mut colons = [0usize; 2];
    let mut c_idx = 0;
    for (i, &b) in trimmed.iter().enumerate() {
        if b == b':' {
            if c_idx >= 2 {
                return None;
            }
            colons[c_idx] = i;
            c_idx += 1;
        }
    }
    if c_idx != 2 {
        return None;
    }
    let domain_str = &trimmed[..colons[0]];
    let bus_str = &trimmed[colons[0] + 1..colons[1]];
    let rest = &trimmed[colons[1] + 1..];

    let dot = rest.iter().position(|&b| b == b'.')?;
    let slot_str = &rest[..dot];
    let func_str = &rest[dot + 1..];

    let domain = parse_hex_u32(domain_str)?;
    let bus = parse_hex_u32(bus_str)?;
    let slot = parse_hex_u32(slot_str)?;
    let func = parse_hex_u32(func_str)?;
    if bus > 0xFF || slot > 0x1F || func > 7 {
        return None;
    }
    Some((domain, bus, slot, func))
}

#[inline]
pub const fn encode_physical_handle(index: usize) -> usize {
    PHYS_HANDLE_TAG | ((index + 1) * HANDLE_STRIDE)
}

#[inline]
pub const fn decode_physical_handle(handle: usize, count: usize) -> Option<usize> {
    if (handle & HANDLE_TAG_MASK) != PHYS_HANDLE_TAG {
        return None;
    }
    let body = handle & !HANDLE_TAG_MASK;
    if body == 0 || (body % HANDLE_STRIDE) != 0 {
        return None;
    }
    let idx = (body / HANDLE_STRIDE) - 1;
    if idx < count {
        Some(idx)
    } else {
        None
    }
}

#[inline]
pub const fn encode_logical_handle(index: usize) -> usize {
    LOGIC_HANDLE_TAG | ((index + 1) * HANDLE_STRIDE)
}

#[inline]
pub const fn decode_logical_handle(handle: usize, count: usize) -> Option<usize> {
    if (handle & HANDLE_TAG_MASK) != LOGIC_HANDLE_TAG {
        return None;
    }
    let body = handle & !HANDLE_TAG_MASK;
    if body == 0 || (body % HANDLE_STRIDE) != 0 {
        return None;
    }
    let idx = (body / HANDLE_STRIDE) - 1;
    if idx < count {
        Some(idx)
    } else {
        None
    }
}

#[inline]
pub const fn encode_display_handle(index: usize) -> usize {
    DISP_HANDLE_TAG | ((index + 1) * HANDLE_STRIDE)
}

#[inline]
pub const fn decode_display_handle(handle: usize, count: usize) -> Option<usize> {
    if (handle & HANDLE_TAG_MASK) != DISP_HANDLE_TAG {
        return None;
    }
    let body = handle & !HANDLE_TAG_MASK;
    if body == 0 || (body % HANDLE_STRIDE) != 0 {
        return None;
    }
    let idx = (body / HANDLE_STRIDE) - 1;
    if idx < count {
        Some(idx)
    } else {
        None
    }
}
