//! Freestanding WDDM 3.x Display Mode, VidPN, EDID 1.4, and Escape Bridge policy module
//! for Windows KMD (`win/gcl_wddm`).
//!
//! Compiles under `#![no_std]` with `--cfg gcl_hardware` and zero warnings under Rust edition 2024.

pub const GCL_RS_VIDPN_OK: u32 = 0;
pub const GCL_RS_VIDPN_ERR_NULL: u32 = 1;
pub const GCL_RS_VIDPN_ERR_RANGE: u32 = 2;
pub const GCL_RS_VIDPN_ERR_UNSUPPORTED: u32 = 3;
pub const GCL_RS_VIDPN_ERR_BUFFER_TOO_SMALL: u32 = 4;
pub const GCL_RS_VIDPN_ERR_BAD_MAGIC: u32 = 5;

pub const GCL_RS_VIDPN_FMT_R8G8B8A8_UNORM: u32 = 1;
pub const GCL_RS_VIDPN_FMT_B8G8R8A8_UNORM: u32 = 2;
pub const GCL_RS_VIDPN_FMT_R10G10B10A2_UNORM: u32 = 3;
pub const GCL_RS_VIDPN_FMT_R16G16B16A16_FLOAT: u32 = 4;

pub const GCL_RS_VIDPN_PITCH_ALIGN: u32 = 256;
pub const GCL_RS_VIDPN_VRAM_ALIGN: u64 = 64 * 1024;
pub const GCL_RS_VIDPN_EDID_BYTES: u32 = 128;
pub const GCL_RS_VIDPN_MODE_COUNT: u32 = 6;

pub const GCL_RS_WDDM_ESCAPE_MAGIC: u32 = 0x364c_4347; /* 'GCL6' */
pub const GCL_RS_WDDM_ESC_QUERY_INFO: u32 = 1;
pub const GCL_RS_WDDM_ESC_QUERY_NODE: u32 = 2;
pub const GCL_RS_WDDM_ESC_COMPUTE_SUBMIT: u32 = 3;
pub const GCL_RS_WDDM_ESC_SYNC_FENCE: u32 = 4;
pub const GCL_RS_WDDM_ESC_QUERY_VIDPN: u32 = 5;
pub const GCL_RS_WDDM_ESC_COMPUTE_IOCTL: u32 = 6;
pub const GCL_RS_WDDM_ESC_PCI_IDENTITY: u32 = 7;

pub const GCL_RS_WDDM_ROUTE_QUERY: u32 = 1;
pub const GCL_RS_WDDM_ROUTE_COMPUTE: u32 = 2;
pub const GCL_RS_WDDM_ROUTE_SYNC: u32 = 3;
pub const GCL_RS_WDDM_ROUTE_VIDPN: u32 = 4;

const ESCAPE_HEADER_BYTES: u32 = 16; /* magic + opcode + arg0 + status */
const ESCAPE_ADAPTER_INFO_BYTES: u32 = 48;
const ESCAPE_NODE_META_BYTES: u32 = 56;
const ESCAPE_COMPUTE_SUBMIT_BYTES: u32 = 32;
const ESCAPE_SYNC_FENCE_BYTES: u32 = 24;
const ESCAPE_VIDPN_STATE_BYTES: u32 = 48;
const ESCAPE_COMPUTE_IOCTL_HDR_BYTES: u32 = 16; /* ioctl_code + in_bytes + out_bytes + status */
const ESCAPE_PCI_IDENTITY_BYTES: u32 = 80;

#[derive(Clone, Copy)]
struct CanonicalMode {
    width: u32,
    height: u32,
    refresh_hz: u32,
    hblank: u32,
    vblank: u32,
    hfp: u32,
    hsync: u32,
    vfp: u32,
    vsync: u32,
    pixel_clock_khz: u32,
}

const CANONICAL_MODES: [CanonicalMode; GCL_RS_VIDPN_MODE_COUNT as usize] = [
    // 1920x1080 @ 60 Hz (CTA-861)
    CanonicalMode {
        width: 1920,
        height: 1080,
        refresh_hz: 60,
        hblank: 280,
        vblank: 45,
        hfp: 88,
        hsync: 44,
        vfp: 4,
        vsync: 5,
        pixel_clock_khz: 148_500,
    },
    // 1920x1080 @ 120 Hz (CTA-861)
    CanonicalMode {
        width: 1920,
        height: 1080,
        refresh_hz: 120,
        hblank: 280,
        vblank: 45,
        hfp: 88,
        hsync: 44,
        vfp: 4,
        vsync: 5,
        pixel_clock_khz: 297_000,
    },
    // 2560x1440 @ 60 Hz (CVT-RB)
    CanonicalMode {
        width: 2560,
        height: 1440,
        refresh_hz: 60,
        hblank: 160,
        vblank: 41,
        hfp: 48,
        hsync: 32,
        vfp: 3,
        vsync: 5,
        pixel_clock_khz: 241_500,
    },
    // 2560x1440 @ 120 Hz (CVT-RB)
    CanonicalMode {
        width: 2560,
        height: 1440,
        refresh_hz: 120,
        hblank: 160,
        vblank: 85,
        hfp: 48,
        hsync: 32,
        vfp: 3,
        vsync: 5,
        pixel_clock_khz: 497_750,
    },
    // 3840x2160 @ 60 Hz (CVT-RB)
    CanonicalMode {
        width: 3840,
        height: 2160,
        refresh_hz: 60,
        hblank: 160,
        vblank: 62,
        hfp: 48,
        hsync: 32,
        vfp: 3,
        vsync: 5,
        pixel_clock_khz: 533_250,
    },
    // 3840x2160 @ 120 Hz (CVT-RB2)
    CanonicalMode {
        width: 3840,
        height: 2160,
        refresh_hz: 120,
        hblank: 160,
        vblank: 122,
        hfp: 48,
        hsync: 32,
        vfp: 3,
        vsync: 5,
        pixel_clock_khz: 1_095_360,
    },
];

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclRsVidpnModePlan {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    pub pixel_format: u32,
    pub bytes_per_pixel: u32,
    pub pitch_bytes: u32,
    pub pixel_clock_khz: u32,
    pub htotal: u32,
    pub vtotal: u32,
    pub reserved: u32,
    pub surface_bytes: u64,
    pub aligned_vram_bytes: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclRsWddmEscapeRoute {
    pub opcode: u32,
    pub route_kind: u32,
    pub min_in_bytes: u32,
    pub min_out_bytes: u32,
    pub requires_privileged: u32,
    pub valid: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclRsVidpnVsyncState {
    pub source_id: u32,
    pub target_id: u32,
    pub visible: u32,
    pub vsync_enabled: u32,
    pub present_count: u64,
    pub flip_fence: u64,
    pub vsync_sequence: u64,
    pub primary_phys_addr: u64,
}

#[inline]
const fn align_up_u32(val: u32, align: u32) -> Option<u32> {
    match val.checked_add(align - 1) {
        Some(v) => Some(v & !(align - 1)),
        None => None,
    }
}

#[inline]
const fn align_up_u64(val: u64, align: u64) -> Option<u64> {
    match val.checked_add(align - 1) {
        Some(v) => Some(v & !(align - 1)),
        None => None,
    }
}

#[inline]
const fn pixel_format_bpp(pixel_format: u32) -> Option<u32> {
    match pixel_format {
        GCL_RS_VIDPN_FMT_R8G8B8A8_UNORM
        | GCL_RS_VIDPN_FMT_B8G8R8A8_UNORM
        | GCL_RS_VIDPN_FMT_R10G10B10A2_UNORM => Some(4),
        GCL_RS_VIDPN_FMT_R16G16B16A16_FLOAT => Some(8),
        _ => None,
    }
}

#[inline]
const fn find_canonical_mode(width: u32, height: u32, refresh_hz: u32) -> Option<CanonicalMode> {
    let mut i = 0usize;
    while i < CANONICAL_MODES.len() {
        let m = CANONICAL_MODES[i];
        if m.width == width && m.height == height && m.refresh_hz == refresh_hz {
            return Some(m);
        }
        i += 1;
    }
    None
}

#[inline]
const fn build_mode_plan(mode: CanonicalMode, pixel_format: u32) -> Option<GclRsVidpnModePlan> {
    let bpp = match pixel_format_bpp(pixel_format) {
        Some(v) => v,
        None => return None,
    };
    let raw_stride = match mode.width.checked_mul(bpp) {
        Some(v) => v,
        None => return None,
    };
    let pitch = match align_up_u32(raw_stride, GCL_RS_VIDPN_PITCH_ALIGN) {
        Some(v) => v,
        None => return None,
    };
    let surface_bytes = match (pitch as u64).checked_mul(mode.height as u64) {
        Some(v) => v,
        None => return None,
    };
    let aligned_vram_bytes = match align_up_u64(surface_bytes, GCL_RS_VIDPN_VRAM_ALIGN) {
        Some(v) => v,
        None => return None,
    };
    Some(GclRsVidpnModePlan {
        width: mode.width,
        height: mode.height,
        refresh_hz: mode.refresh_hz,
        pixel_format,
        bytes_per_pixel: bpp,
        pitch_bytes: pitch,
        pixel_clock_khz: mode.pixel_clock_khz,
        htotal: mode.width + mode.hblank,
        vtotal: mode.height + mode.vblank,
        reserved: 0,
        surface_bytes,
        aligned_vram_bytes,
    })
}

/// Returns the number of universal canonical VidPN display modes.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_vidpn_mode_count() -> u32 {
    GCL_RS_VIDPN_MODE_COUNT
}

/// Fetches a canonical display mode by index (`0..6`) and pixel format, computing
/// the 256-byte aligned scanout pitch and surface byte sizes.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_vidpn_get_mode(
    mode_idx: u32,
    pixel_format: u32,
    out: *mut GclRsVidpnModePlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_VIDPN_ERR_NULL;
    }
    if (mode_idx as usize) >= CANONICAL_MODES.len() {
        return GCL_RS_VIDPN_ERR_RANGE;
    }
    let plan = match build_mode_plan(CANONICAL_MODES[mode_idx as usize], pixel_format) {
        Some(p) => p,
        None => return GCL_RS_VIDPN_ERR_UNSUPPORTED,
    };
    unsafe {
        *out = plan;
    }
    GCL_RS_VIDPN_OK
}

/// Validates a `(width, height, refresh_hz, pixel_format)` tuple against the universal
/// VidPN mode table and computes its 256-byte aligned scanout pitch and surface size.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_vidpn_plan_mode(
    width: u32,
    height: u32,
    refresh_hz: u32,
    pixel_format: u32,
    out: *mut GclRsVidpnModePlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_VIDPN_ERR_NULL;
    }
    let mode = match find_canonical_mode(width, height, refresh_hz) {
        Some(m) => m,
        None => return GCL_RS_VIDPN_ERR_UNSUPPORTED,
    };
    let plan = match build_mode_plan(mode, pixel_format) {
        Some(p) => p,
        None => return GCL_RS_VIDPN_ERR_UNSUPPORTED,
    };
    unsafe {
        *out = plan;
    }
    GCL_RS_VIDPN_OK
}

/// Validates a VidPN `(source_id -> target_id)` present path and its display mode.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_vidpn_validate_path(
    source_id: u32,
    target_id: u32,
    max_sources: u32,
    max_targets: u32,
    width: u32,
    height: u32,
    refresh_hz: u32,
    pixel_format: u32,
    out: *mut GclRsVidpnModePlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_VIDPN_ERR_NULL;
    }
    if max_sources == 0 || max_targets == 0 || source_id >= max_sources || target_id >= max_targets
    {
        return GCL_RS_VIDPN_ERR_RANGE;
    }
    gcl_rs_vidpn_plan_mode(width, height, refresh_hz, pixel_format, out)
}

/// Builds a standards-compliant 128-byte EDID 1.4 descriptor block:
/// - Header: `00 FF FF FF FF FF FF 00`
/// - Manufacturer ID: `GCL` (`0x1C, 0x6C`)
/// - Preferred timing DTD (bytes 54..71) for requested `(width, height, refresh_hz)`
/// - Valid modulo-256 checksum at byte 127
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_vidpn_build_edid(
    width: u32,
    height: u32,
    refresh_hz: u32,
    out_edid: *mut u8,
    out_len: u32,
) -> u32 {
    if out_edid.is_null() {
        return GCL_RS_VIDPN_ERR_NULL;
    }
    if out_len < GCL_RS_VIDPN_EDID_BYTES {
        return GCL_RS_VIDPN_ERR_BUFFER_TOO_SMALL;
    }
    let mode = match find_canonical_mode(width, height, refresh_hz) {
        Some(m) => m,
        None => return GCL_RS_VIDPN_ERR_UNSUPPORTED,
    };

    let mut edid = [0u8; 128];

    // Bytes 0..=7: Fixed EDID 1.4 header
    edid[0] = 0x00;
    edid[1] = 0xff;
    edid[2] = 0xff;
    edid[3] = 0xff;
    edid[4] = 0xff;
    edid[5] = 0xff;
    edid[6] = 0xff;
    edid[7] = 0x00;

    // Bytes 8..=9: Manufacturer ID "GCL" (big-endian 5-bit compressed ASCII)
    // 'G'=7, 'C'=3, 'L'=12 -> (7 << 10) | (3 << 5) | 12 = 0x1C6C
    edid[8] = 0x1c;
    edid[9] = 0x6c;

    // Bytes 10..=11: Product code (0x0006, little-endian)
    edid[10] = 0x06;
    edid[11] = 0x00;

    // Bytes 12..=15: Serial number ('GCL6', little-endian)
    edid[12] = 0x47;
    edid[13] = 0x43;
    edid[14] = 0x4c;
    edid[15] = 0x36;

    // Bytes 16..=17: Manufacture week 1, year 2026 (1990 + 36)
    edid[16] = 1;
    edid[17] = 36;

    // Bytes 18..=19: EDID structure version 1.4
    edid[18] = 1;
    edid[19] = 4;

    // Bytes 20..=24: Basic display parameters (Digital, 8bpc, DisplayPort, 60x34 cm, gamma 2.2)
    edid[20] = 0xa5;
    edid[21] = 60;
    edid[22] = 34;
    edid[23] = 120;
    edid[24] = 0x06;

    // Bytes 25..=34: Standard sRGB chromaticity coordinates
    edid[25] = 0xee;
    edid[26] = 0x91;
    edid[27] = 0xa3;
    edid[28] = 0x54;
    edid[29] = 0x4c;
    edid[30] = 0x99;
    edid[31] = 0x26;
    edid[32] = 0x0f;
    edid[33] = 0x50;
    edid[34] = 0x54;

    // Bytes 35..=37: Established timings (none required)
    // Bytes 38..=53: Standard timings (unused slots = 0x01, 0x01)
    let mut s = 38usize;
    while s < 54 {
        edid[s] = 0x01;
        edid[s + 1] = 0x01;
        s += 2;
    }

    // Bytes 54..=71: Descriptor 1 — Detailed Timing Descriptor (DTD) for preferred mode
    let pclk_10khz_raw = mode.pixel_clock_khz / 10;
    let pclk_10khz: u16 = if pclk_10khz_raw > u16::MAX as u32 {
        u16::MAX
    } else {
        pclk_10khz_raw as u16
    };
    edid[54] = (pclk_10khz & 0xff) as u8;
    edid[55] = ((pclk_10khz >> 8) & 0xff) as u8;
    edid[56] = (mode.width & 0xff) as u8;
    edid[57] = (mode.hblank & 0xff) as u8;
    edid[58] = (((mode.width >> 8) & 0x0f) << 4 | ((mode.hblank >> 8) & 0x0f)) as u8;
    edid[59] = (mode.height & 0xff) as u8;
    edid[60] = (mode.vblank & 0xff) as u8;
    edid[61] = (((mode.height >> 8) & 0x0f) << 4 | ((mode.vblank >> 8) & 0x0f)) as u8;
    edid[62] = (mode.hfp & 0xff) as u8;
    edid[63] = (mode.hsync & 0xff) as u8;
    edid[64] = (((mode.vfp & 0x0f) << 4) | (mode.vsync & 0x0f)) as u8;
    edid[65] = ((((mode.hfp >> 8) & 0x03) << 6)
        | (((mode.hsync >> 8) & 0x03) << 4)
        | (((mode.vfp >> 4) & 0x03) << 2)
        | ((mode.vsync >> 4) & 0x03)) as u8;
    // Physical size 600mm x 340mm
    edid[66] = (600u32 & 0xff) as u8;
    edid[67] = (340u32 & 0xff) as u8;
    edid[68] = ((((600u32 >> 8) & 0x0f) << 4) | ((340u32 >> 8) & 0x0f)) as u8;
    edid[69] = 0; // H border
    edid[70] = 0; // V border
    edid[71] = 0x1e; // Non-interlaced, digital separate sync (+H/+V)

    // Bytes 72..=89: Descriptor 2 — Display Range Limits (48..120 Hz, 30..270 kHz)
    edid[75] = 0xfd;
    edid[77] = 48;  // Min V rate (Hz)
    edid[78] = 120; // Max V rate (Hz)
    edid[79] = 30;  // Min H rate (kHz)
    edid[80] = 255; // Max H rate (kHz)
    edid[81] = 120; // Max pixel clock (120 * 10 MHz = 1200 MHz)
    edid[82] = 0x00; // Default GTF/range limits
    edid[83] = 0x0a;
    let mut r = 84usize;
    while r < 90 {
        edid[r] = 0x20;
        r += 1;
    }

    // Bytes 90..=107: Descriptor 3 — Display Product Name ("GCL6 Display\n")
    edid[93] = 0xfc;
    let name = b"GCL6 Display\n";
    let mut n = 0usize;
    while n < name.len() {
        edid[95 + n] = name[n];
        n += 1;
    }

    // Bytes 108..=125: Descriptor 4 — Display Serial ("GCL6-VIDPN01\n")
    edid[111] = 0xff;
    let serial = b"GCL6-VIDPN01\n";
    let mut k = 0usize;
    while k < serial.len() {
        edid[113 + k] = serial[k];
        k += 1;
    }

    // Byte 126: Extension block count = 0
    edid[126] = 0;

    // Byte 127: Modulo-256 checksum
    let mut sum: u8 = 0;
    let mut i = 0usize;
    while i < 127 {
        sum = sum.wrapping_add(edid[i]);
        i += 1;
    }
    edid[127] = 0u8.wrapping_sub(sum);

    unsafe {
        core::ptr::copy_nonoverlapping(edid.as_ptr(), out_edid, 128);
    }
    GCL_RS_VIDPN_OK
}

/// Validates and routes a `DxgkDdiEscape` GCL6 packet by magic (`'GCL6'`),
/// opcode, and input/output buffer sizes.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_wddm_escape_classify(
    magic: u32,
    opcode: u32,
    in_bytes: u32,
    out_bytes: u32,
    out: *mut GclRsWddmEscapeRoute,
) -> u32 {
    if out.is_null() {
        return GCL_RS_VIDPN_ERR_NULL;
    }
    if magic != GCL_RS_WDDM_ESCAPE_MAGIC {
        return GCL_RS_VIDPN_ERR_BAD_MAGIC;
    }

    let (route_kind, min_in, min_out, privileged) = match opcode {
        GCL_RS_WDDM_ESC_QUERY_INFO => (
            GCL_RS_WDDM_ROUTE_QUERY,
            ESCAPE_HEADER_BYTES,
            ESCAPE_HEADER_BYTES + ESCAPE_ADAPTER_INFO_BYTES,
            0u32,
        ),
        GCL_RS_WDDM_ESC_QUERY_NODE => (
            GCL_RS_WDDM_ROUTE_QUERY,
            ESCAPE_HEADER_BYTES,
            ESCAPE_HEADER_BYTES + ESCAPE_NODE_META_BYTES,
            0u32,
        ),
        GCL_RS_WDDM_ESC_COMPUTE_SUBMIT => (
            GCL_RS_WDDM_ROUTE_COMPUTE,
            ESCAPE_HEADER_BYTES + ESCAPE_COMPUTE_SUBMIT_BYTES,
            ESCAPE_HEADER_BYTES + ESCAPE_COMPUTE_SUBMIT_BYTES,
            1u32,
        ),
        GCL_RS_WDDM_ESC_SYNC_FENCE => (
            GCL_RS_WDDM_ROUTE_SYNC,
            ESCAPE_HEADER_BYTES + ESCAPE_SYNC_FENCE_BYTES,
            ESCAPE_HEADER_BYTES + ESCAPE_SYNC_FENCE_BYTES,
            0u32,
        ),
        GCL_RS_WDDM_ESC_QUERY_VIDPN => (
            GCL_RS_WDDM_ROUTE_VIDPN,
            ESCAPE_HEADER_BYTES,
            ESCAPE_HEADER_BYTES + ESCAPE_VIDPN_STATE_BYTES,
            0u32,
        ),
        GCL_RS_WDDM_ESC_COMPUTE_IOCTL => (
            GCL_RS_WDDM_ROUTE_COMPUTE,
            ESCAPE_HEADER_BYTES + ESCAPE_COMPUTE_IOCTL_HDR_BYTES,
            ESCAPE_HEADER_BYTES + ESCAPE_COMPUTE_IOCTL_HDR_BYTES,
            0u32,
        ),
        GCL_RS_WDDM_ESC_PCI_IDENTITY => (
            GCL_RS_WDDM_ROUTE_QUERY,
            ESCAPE_HEADER_BYTES,
            ESCAPE_HEADER_BYTES + ESCAPE_PCI_IDENTITY_BYTES,
            0u32,
        ),
        _ => return GCL_RS_VIDPN_ERR_UNSUPPORTED,
    };

    if in_bytes < min_in || out_bytes < min_out {
        return GCL_RS_VIDPN_ERR_BUFFER_TOO_SMALL;
    }

    let route = GclRsWddmEscapeRoute {
        opcode,
        route_kind,
        min_in_bytes: min_in,
        min_out_bytes: min_out,
        requires_privileged: privileged,
        valid: 1,
    };
    unsafe {
        *out = route;
    }
    GCL_RS_VIDPN_OK
}

/// Monotonically advances Present/Flip/VSync fence counters for a VidPN source.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_vidpn_record_flip(
    state: *mut GclRsVidpnVsyncState,
    primary_phys_addr: u64,
    advance_vsync: u32,
) -> u32 {
    if state.is_null() {
        return GCL_RS_VIDPN_ERR_NULL;
    }
    unsafe {
        let s = &mut *state;
        s.primary_phys_addr = primary_phys_addr;
        s.present_count = s.present_count.wrapping_add(1);
        s.flip_fence = s.flip_fence.wrapping_add(1);
        if advance_vsync != 0 && s.vsync_enabled != 0 {
            s.vsync_sequence = s.vsync_sequence.wrapping_add(1);
        }
    }
    GCL_RS_VIDPN_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zero_plan() -> GclRsVidpnModePlan {
        GclRsVidpnModePlan {
            width: 0,
            height: 0,
            refresh_hz: 0,
            pixel_format: 0,
            bytes_per_pixel: 0,
            pitch_bytes: 0,
            pixel_clock_khz: 0,
            htotal: 0,
            vtotal: 0,
            reserved: 0,
            surface_bytes: 0,
            aligned_vram_bytes: 0,
        }
    }

    fn zero_route() -> GclRsWddmEscapeRoute {
        GclRsWddmEscapeRoute {
            opcode: 0,
            route_kind: 0,
            min_in_bytes: 0,
            min_out_bytes: 0,
            requires_privileged: 0,
            valid: 0,
        }
    }

    #[test]
    fn vidpn_universal_mode_table_all_six_modes() {
        assert_eq!(gcl_rs_vidpn_mode_count(), 6);
        let expected = [
            (1920u32, 1080u32, 60u32),
            (1920, 1080, 120),
            (2560, 1440, 60),
            (2560, 1440, 120),
            (3840, 2160, 60),
            (3840, 2160, 120),
        ];
        for (idx, (w, h, hz)) in expected.iter().enumerate() {
            let mut plan = zero_plan();
            assert_eq!(
                gcl_rs_vidpn_get_mode(idx as u32, GCL_RS_VIDPN_FMT_B8G8R8A8_UNORM, &mut plan),
                GCL_RS_VIDPN_OK
            );
            assert_eq!(plan.width, *w);
            assert_eq!(plan.height, *h);
            assert_eq!(plan.refresh_hz, *hz);
            assert_eq!(plan.bytes_per_pixel, 4);
            assert_eq!(plan.pitch_bytes % GCL_RS_VIDPN_PITCH_ALIGN, 0);
            assert_eq!(plan.surface_bytes, plan.pitch_bytes as u64 * *h as u64);
            assert_eq!(plan.aligned_vram_bytes % GCL_RS_VIDPN_VRAM_ALIGN, 0);
            assert!(plan.aligned_vram_bytes >= plan.surface_bytes);
        }
    }

    #[test]
    fn vidpn_4k120_fp16_pitch_and_surface_size() {
        let mut plan = zero_plan();
        assert_eq!(
            gcl_rs_vidpn_plan_mode(
                3840,
                2160,
                120,
                GCL_RS_VIDPN_FMT_R16G16B16A16_FLOAT,
                &mut plan
            ),
            GCL_RS_VIDPN_OK
        );
        assert_eq!(plan.bytes_per_pixel, 8);
        assert_eq!(plan.pitch_bytes, 3840 * 8); // 30720, already 256-byte aligned
        assert_eq!(plan.pitch_bytes % 256, 0);
        assert_eq!(plan.surface_bytes, 30720u64 * 2160u64); // 66,355,200 bytes
        assert_eq!(plan.aligned_vram_bytes, 66_387_968); // 64 KiB aligned
        assert!(plan.pixel_clock_khz > 1_000_000);
    }

    #[test]
    fn vidpn_all_four_pixel_formats_supported() {
        let formats = [
            (GCL_RS_VIDPN_FMT_R8G8B8A8_UNORM, 4u32),
            (GCL_RS_VIDPN_FMT_B8G8R8A8_UNORM, 4u32),
            (GCL_RS_VIDPN_FMT_R10G10B10A2_UNORM, 4u32),
            (GCL_RS_VIDPN_FMT_R16G16B16A16_FLOAT, 8u32),
        ];
        for (fmt, bpp) in formats {
            let mut plan = zero_plan();
            assert_eq!(
                gcl_rs_vidpn_plan_mode(2560, 1440, 120, fmt, &mut plan),
                GCL_RS_VIDPN_OK
            );
            assert_eq!(plan.pixel_format, fmt);
            assert_eq!(plan.bytes_per_pixel, bpp);
            assert_eq!(plan.pitch_bytes, 2560 * bpp);
            assert_eq!(plan.surface_bytes, (2560 * bpp) as u64 * 1440);
        }
    }

    #[test]
    fn vidpn_invalid_mode_format_and_path_rejected() {
        let mut plan = zero_plan();
        // Unsupported resolution
        assert_eq!(
            gcl_rs_vidpn_plan_mode(1366, 768, 60, GCL_RS_VIDPN_FMT_R8G8B8A8_UNORM, &mut plan),
            GCL_RS_VIDPN_ERR_UNSUPPORTED
        );
        // Unsupported refresh rate
        assert_eq!(
            gcl_rs_vidpn_plan_mode(1920, 1080, 75, GCL_RS_VIDPN_FMT_R8G8B8A8_UNORM, &mut plan),
            GCL_RS_VIDPN_ERR_UNSUPPORTED
        );
        // Unsupported pixel format
        assert_eq!(
            gcl_rs_vidpn_plan_mode(1920, 1080, 60, 99, &mut plan),
            GCL_RS_VIDPN_ERR_UNSUPPORTED
        );
        // Out-of-range mode index
        assert_eq!(
            gcl_rs_vidpn_get_mode(6, GCL_RS_VIDPN_FMT_R8G8B8A8_UNORM, &mut plan),
            GCL_RS_VIDPN_ERR_RANGE
        );
        // Out-of-range VidPN source/target path
        assert_eq!(
            gcl_rs_vidpn_validate_path(
                1,
                0,
                1,
                1,
                1920,
                1080,
                60,
                GCL_RS_VIDPN_FMT_R8G8B8A8_UNORM,
                &mut plan
            ),
            GCL_RS_VIDPN_ERR_RANGE
        );
        // Null output guard
        assert_eq!(
            gcl_rs_vidpn_plan_mode(
                1920,
                1080,
                60,
                GCL_RS_VIDPN_FMT_R8G8B8A8_UNORM,
                core::ptr::null_mut()
            ),
            GCL_RS_VIDPN_ERR_NULL
        );
    }

    #[test]
    fn vidpn_valid_path_accepted() {
        let mut plan = zero_plan();
        assert_eq!(
            gcl_rs_vidpn_validate_path(
                0,
                0,
                1,
                1,
                1920,
                1080,
                60,
                GCL_RS_VIDPN_FMT_R10G10B10A2_UNORM,
                &mut plan
            ),
            GCL_RS_VIDPN_OK
        );
        assert_eq!(plan.width, 1920);
        assert_eq!(plan.height, 1080);
        assert_eq!(plan.refresh_hz, 60);
        assert_eq!(plan.pitch_bytes, 7680);
    }

    #[test]
    fn vidpn_edid_1_4_header_mfg_dtd_and_checksum() {
        for &(w, h, hz) in &[(1920u32, 1080u32, 60u32), (2560, 1440, 120), (3840, 2160, 60)] {
            let mut edid = [0u8; 128];
            assert_eq!(
                gcl_rs_vidpn_build_edid(w, h, hz, edid.as_mut_ptr(), edid.len() as u32),
                GCL_RS_VIDPN_OK
            );
            // EDID 1.4 header
            assert_eq!(&edid[0..8], &[0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00]);
            // Manufacturer ID "GCL"
            assert_eq!(edid[8], 0x1c);
            assert_eq!(edid[9], 0x6c);
            // Version 1.4
            assert_eq!(edid[18], 1);
            assert_eq!(edid[19], 4);
            // Decode DTD HActive & VActive
            let dtd_h = (edid[56] as u32) | (((edid[58] as u32) & 0xf0) << 4);
            let dtd_v = (edid[59] as u32) | (((edid[61] as u32) & 0xf0) << 4);
            assert_eq!(dtd_h, w);
            assert_eq!(dtd_v, h);
            // Modulo-256 checksum
            let sum: u8 = edid.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
            assert_eq!(sum, 0);
        }
    }

    #[test]
    fn vidpn_edid_guards_null_small_buf_and_invalid_mode() {
        let mut edid = [0u8; 128];
        assert_eq!(
            gcl_rs_vidpn_build_edid(1920, 1080, 60, core::ptr::null_mut(), 128),
            GCL_RS_VIDPN_ERR_NULL
        );
        assert_eq!(
            gcl_rs_vidpn_build_edid(1920, 1080, 60, edid.as_mut_ptr(), 127),
            GCL_RS_VIDPN_ERR_BUFFER_TOO_SMALL
        );
        assert_eq!(
            gcl_rs_vidpn_build_edid(800, 600, 60, edid.as_mut_ptr(), 128),
            GCL_RS_VIDPN_ERR_UNSUPPORTED
        );
    }

    #[test]
    fn wddm_escape_classify_valid_opcodes() {
        let cases = [
            (GCL_RS_WDDM_ESC_QUERY_INFO, GCL_RS_WDDM_ROUTE_QUERY, 16u32, 64u32, 0u32),
            (GCL_RS_WDDM_ESC_QUERY_NODE, GCL_RS_WDDM_ROUTE_QUERY, 16, 72, 0),
            (GCL_RS_WDDM_ESC_COMPUTE_SUBMIT, GCL_RS_WDDM_ROUTE_COMPUTE, 48, 48, 1),
            (GCL_RS_WDDM_ESC_SYNC_FENCE, GCL_RS_WDDM_ROUTE_SYNC, 40, 40, 0),
            (GCL_RS_WDDM_ESC_QUERY_VIDPN, GCL_RS_WDDM_ROUTE_VIDPN, 16, 64, 0),
            (GCL_RS_WDDM_ESC_COMPUTE_IOCTL, GCL_RS_WDDM_ROUTE_COMPUTE, 32, 32, 0),
            (GCL_RS_WDDM_ESC_PCI_IDENTITY, GCL_RS_WDDM_ROUTE_QUERY, 16, 96, 0),
        ];
        for (op, kind, min_in, min_out, priv_req) in cases {
            let mut route = zero_route();
            assert_eq!(
                gcl_rs_wddm_escape_classify(
                    GCL_RS_WDDM_ESCAPE_MAGIC,
                    op,
                    128,
                    128,
                    &mut route
                ),
                GCL_RS_VIDPN_OK
            );
            assert_eq!(route.opcode, op);
            assert_eq!(route.route_kind, kind);
            assert_eq!(route.min_in_bytes, min_in);
            assert_eq!(route.min_out_bytes, min_out);
            assert_eq!(route.requires_privileged, priv_req);
            assert_eq!(route.valid, 1);
        }
    }

    #[test]
    fn wddm_escape_classify_bounds_magic_and_null_guards() {
        let mut route = zero_route();
        // Null output pointer
        assert_eq!(
            gcl_rs_wddm_escape_classify(
                GCL_RS_WDDM_ESCAPE_MAGIC,
                GCL_RS_WDDM_ESC_QUERY_INFO,
                128,
                128,
                core::ptr::null_mut()
            ),
            GCL_RS_VIDPN_ERR_NULL
        );
        // Bad magic
        assert_eq!(
            gcl_rs_wddm_escape_classify(
                0xdead_beef,
                GCL_RS_WDDM_ESC_QUERY_INFO,
                128,
                128,
                &mut route
            ),
            GCL_RS_VIDPN_ERR_BAD_MAGIC
        );
        // Unsupported opcode
        assert_eq!(
            gcl_rs_wddm_escape_classify(GCL_RS_WDDM_ESCAPE_MAGIC, 999, 128, 128, &mut route),
            GCL_RS_VIDPN_ERR_UNSUPPORTED
        );
        // Undersized output buffer
        assert_eq!(
            gcl_rs_wddm_escape_classify(
                GCL_RS_WDDM_ESCAPE_MAGIC,
                GCL_RS_WDDM_ESC_QUERY_INFO,
                16,
                32,
                &mut route
            ),
            GCL_RS_VIDPN_ERR_BUFFER_TOO_SMALL
        );
        // Undersized input buffer for compute submit
        assert_eq!(
            gcl_rs_wddm_escape_classify(
                GCL_RS_WDDM_ESCAPE_MAGIC,
                GCL_RS_WDDM_ESC_COMPUTE_SUBMIT,
                16,
                128,
                &mut route
            ),
            GCL_RS_VIDPN_ERR_BUFFER_TOO_SMALL
        );
    }

    #[test]
    fn vidpn_record_flip_monotonic_and_null_guard() {
        assert_eq!(
            gcl_rs_vidpn_record_flip(core::ptr::null_mut(), 0x1000, 1),
            GCL_RS_VIDPN_ERR_NULL
        );
        let mut st = GclRsVidpnVsyncState {
            source_id: 0,
            target_id: 0,
            visible: 1,
            vsync_enabled: 1,
            present_count: 0,
            flip_fence: 0,
            vsync_sequence: 0,
            primary_phys_addr: 0,
        };
        assert_eq!(gcl_rs_vidpn_record_flip(&mut st, 0x8000_0000, 1), GCL_RS_VIDPN_OK);
        assert_eq!(st.present_count, 1);
        assert_eq!(st.flip_fence, 1);
        assert_eq!(st.vsync_sequence, 1);
        assert_eq!(st.primary_phys_addr, 0x8000_0000);
        st.vsync_enabled = 0;
        assert_eq!(gcl_rs_vidpn_record_flip(&mut st, 0x8100_0000, 1), GCL_RS_VIDPN_OK);
        assert_eq!(st.present_count, 2);
        assert_eq!(st.flip_fence, 2);
        assert_eq!(st.vsync_sequence, 1); // Did not advance when vsync disabled
    }

    #[test]
    fn wddm_escape_classify_compute_ioctl_min_and_inline_payload() {
        let mut route = zero_route();
        assert_eq!(
            gcl_rs_wddm_escape_classify(
                GCL_RS_WDDM_ESCAPE_MAGIC,
                GCL_RS_WDDM_ESC_COMPUTE_IOCTL,
                32,
                32,
                &mut route
            ),
            GCL_RS_VIDPN_OK
        );
        assert_eq!(route.opcode, GCL_RS_WDDM_ESC_COMPUTE_IOCTL);
        assert_eq!(route.route_kind, GCL_RS_WDDM_ROUTE_COMPUTE);
        assert_eq!(route.min_in_bytes, 32);
        assert_eq!(route.min_out_bytes, 32);
        assert_eq!(route.requires_privileged, 0);
        assert_eq!(route.valid, 1);

        // Larger inline payload (32B header + 72B GCL6_WDDM_DEVICE_INFO = 104B)
        let mut route2 = zero_route();
        assert_eq!(
            gcl_rs_wddm_escape_classify(
                GCL_RS_WDDM_ESCAPE_MAGIC,
                GCL_RS_WDDM_ESC_COMPUTE_IOCTL,
                104,
                104,
                &mut route2
            ),
            GCL_RS_VIDPN_OK
        );
        assert_eq!(route2.opcode, GCL_RS_WDDM_ESC_COMPUTE_IOCTL);
        assert_eq!(route2.valid, 1);
    }

    #[test]
    fn wddm_escape_classify_compute_ioctl_rejects_undersized() {
        let mut route = zero_route();
        assert_eq!(
            gcl_rs_wddm_escape_classify(
                GCL_RS_WDDM_ESCAPE_MAGIC,
                GCL_RS_WDDM_ESC_COMPUTE_IOCTL,
                31,
                128,
                &mut route
            ),
            GCL_RS_VIDPN_ERR_BUFFER_TOO_SMALL
        );
        assert_eq!(
            gcl_rs_wddm_escape_classify(
                GCL_RS_WDDM_ESCAPE_MAGIC,
                GCL_RS_WDDM_ESC_COMPUTE_IOCTL,
                128,
                31,
                &mut route
            ),
            GCL_RS_VIDPN_ERR_BUFFER_TOO_SMALL
        );
    }

    #[test]
    fn wddm_escape_classify_pci_identity_valid() {
        let mut route = zero_route();
        assert_eq!(
            gcl_rs_wddm_escape_classify(
                GCL_RS_WDDM_ESCAPE_MAGIC,
                GCL_RS_WDDM_ESC_PCI_IDENTITY,
                16,
                96,
                &mut route
            ),
            GCL_RS_VIDPN_OK
        );
        assert_eq!(route.opcode, GCL_RS_WDDM_ESC_PCI_IDENTITY);
        assert_eq!(route.route_kind, GCL_RS_WDDM_ROUTE_QUERY);
        assert_eq!(route.min_in_bytes, 16);
        assert_eq!(route.min_out_bytes, 96);
        assert_eq!(route.requires_privileged, 0);
        assert_eq!(route.valid, 1);
    }

    #[test]
    fn wddm_escape_classify_pci_identity_rejects_undersized_and_preserves_query_info() {
        let mut route = zero_route();
        // Undersized output for PCI_IDENTITY (< 96)
        assert_eq!(
            gcl_rs_wddm_escape_classify(
                GCL_RS_WDDM_ESCAPE_MAGIC,
                GCL_RS_WDDM_ESC_PCI_IDENTITY,
                16,
                95,
                &mut route
            ),
            GCL_RS_VIDPN_ERR_BUFFER_TOO_SMALL
        );
        // Undersized input header for PCI_IDENTITY (< 16)
        assert_eq!(
            gcl_rs_wddm_escape_classify(
                GCL_RS_WDDM_ESCAPE_MAGIC,
                GCL_RS_WDDM_ESC_PCI_IDENTITY,
                12,
                96,
                &mut route
            ),
            GCL_RS_VIDPN_ERR_BUFFER_TOO_SMALL
        );
        // Backward compatibility: QUERY_INFO still accepts 64-byte output buffer
        assert_eq!(
            gcl_rs_wddm_escape_classify(
                GCL_RS_WDDM_ESCAPE_MAGIC,
                GCL_RS_WDDM_ESC_QUERY_INFO,
                16,
                64,
                &mut route
            ),
            GCL_RS_VIDPN_OK
        );
        assert_eq!(route.min_out_bytes, 64);
    }
}
