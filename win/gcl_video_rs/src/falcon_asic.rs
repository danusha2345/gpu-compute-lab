//! `#![no_std]` Falcon ASIC Firmware Header Validation & Media Pushbuffer Builders.
//!
//! Covers Turing through Blackwell:
//! - NVDEC classes: `NVC4B0` (Turing), `NVC6B0` (Ampere GA100), `NVC7B0` (Ampere GA10x),
//!   `NVC9B0` (Ada), `NVCBB0` (Hopper/Blackwell GB10x), `NVCFB0` (Blackwell GB20x)
//! - NVENC classes: `NVC4B7` (Turing), `NVC7B7` (Ampere), `NVC9B7` (Ada),
//!   `NVCBB7` (Hopper/Blackwell GB10x), `NVCFB7` (Blackwell GB20x)
//!
//! **Zero proprietary blobs**: this module only parses and bounds-checks externally
//! supplied official signed firmware containers (`nvfw_bin_hdr`, `nvfw_bl_desc`,
//! `nvfw_hs_header`) and emits validated `u32` pushbuffer method streams ready for
//! `GCL6_OP_MEDIA_SUBMIT` (opcode 58).

/// `GCL6_OP_MEDIA_PING` UAPI opcode (mirrors `win/gcl_kmdf/gcl6_uapi.h`).
pub const GCL6_OP_MEDIA_PING: u64 = 57;
/// `GCL6_OP_MEDIA_SUBMIT` UAPI opcode (mirrors `win/gcl_kmdf/gcl6_uapi.h`).
pub const GCL6_OP_MEDIA_SUBMIT: u64 = 58;
/// Minimum valid byte length for a `GCL6_OP_MEDIA_SUBMIT` payload.
pub const GCL6_MEDIA_MIN_BYTES: usize = 4;
/// Maximum valid byte length for a `GCL6_OP_MEDIA_SUBMIT` payload.
pub const GCL6_MEDIA_MAX_BYTES: usize = 2048;
/// Maximum valid 32-bit word count for a `GCL6_OP_MEDIA_SUBMIT` payload.
pub const GCL6_MEDIA_MAX_WORDS: usize = GCL6_MEDIA_MAX_BYTES / 4;

/// Magic value in `nvfw_bin_hdr::bin_magic` (NVIDIA PCI vendor ID `0x10DE`).
pub const NVFW_BIN_HDR_MAGIC: u32 = 0x0000_10DE;
/// Serialized size of `nvfw_bin_hdr` in bytes.
pub const NVFW_BIN_HDR_SIZE: usize = 24;
/// Serialized size of `nvfw_bl_desc` in bytes.
pub const NVFW_BL_DESC_SIZE: usize = 36;
/// Serialized size of `nvfw_hs_header` v1 in bytes.
pub const NVFW_HS_HEADER_V1_SIZE: usize = 32;
/// Serialized size of compact booter `nvfw_hs_header` v2 (e.g. `booter_load-535.113.01.bin`).
pub const NVFW_HS_HEADER_BOOTER_SIZE: usize = 36;
/// Serialized size of extended `nvfw_hs_header` v2 in bytes.
pub const NVFW_HS_HEADER_V2_SIZE: usize = 44;

/// Maximum alignment slack allowed when real NVIDIA firmware `total_size` is 256B-aligned.
pub const NVFW_BIN_ALIGN_SLACK: usize = 256;

/// Turing..Blackwell NVDEC engine class IDs.
pub const NVC4B0_VIDEO_DECODER: u32 = 0xC4B0; // Turing TU10x/TU11x
pub const NVC6B0_VIDEO_DECODER: u32 = 0xC6B0; // Ampere GA100
pub const NVC7B0_VIDEO_DECODER: u32 = 0xC7B0; // Ampere GA10x
pub const NVC9B0_VIDEO_DECODER: u32 = 0xC9B0; // Ada AD10x
pub const NVCBB0_VIDEO_DECODER: u32 = 0xCBB0; // Hopper/Blackwell GB10x
pub const NVCFB0_VIDEO_DECODER: u32 = 0xCFB0; // Blackwell GB20x

/// Turing..Blackwell NVENC engine class IDs.
pub const NVC4B7_VIDEO_ENCODER: u32 = 0xC4B7; // Turing TU10x/TU11x
pub const NVC7B7_VIDEO_ENCODER: u32 = 0xC7B7; // Ampere GA10x
pub const NVC9B7_VIDEO_ENCODER: u32 = 0xC9B7; // Ada AD10x
pub const NVCBB7_VIDEO_ENCODER: u32 = 0xCBB7; // Hopper/Blackwell GB10x
pub const NVCFB7_VIDEO_ENCODER: u32 = 0xCFB7; // Blackwell GB20x

/// Default host1x/gpfifo subchannel for Falcon media methods.
pub const MEDIA_DEFAULT_SUBCH: u32 = 0;

/// Common NVDEC/NVENC method offsets (byte offsets shifted >> 2 in method headers).
pub const NV_MEDIA_SET_OBJECT: u32 = 0x0000;
pub const NV_MEDIA_SET_APPLICATION_ID: u32 = 0x0200;
pub const NV_MEDIA_SEMAPHORE_A: u32 = 0x0240;
pub const NV_MEDIA_EXECUTE: u32 = 0x0300;
pub const NV_MEDIA_EXECUTE_NOTIFY_AWAKEN: u32 = 0x0101;

pub const NVDEC_SET_CONTROL_PARAMS: u32 = 0x0400;
pub const NVDEC_SET_IN_BUF_BASE_OFFSET: u32 = 0x0414;
pub const NVDEC_SET_PICTURE_INDEX: u32 = 0x0424;

pub const NVENC_SET_CONTROL_PARAMS: u32 = 0x0700;
pub const NVENC_SET_IN_BUF_BASE_OFFSET: u32 = 0x0714;
pub const NVENC_SET_PICTURE_INDEX: u32 = 0x0724;

/// Maximum words emitted by a single `build_falcon_pushbuf` call (with semaphore).
pub const FALCON_PUSHBUF_MAX_WORDS: usize = 20;

/// Codec identifiers matching `gcl_video_rs` conventions.
pub const FALCON_CODEC_H264: u32 = 0;
pub const FALCON_CODEC_HEVC: u32 = 1;
pub const FALCON_CODEC_AV1: u32 = 2;
pub const FALCON_CODEC_VP9: u32 = 3;
pub const FALCON_CODEC_VP8: u32 = 4;

/// Errors returned by firmware header validation.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FwErr {
    Ok = 0,
    NullPtr = -1,
    Truncated = -2,
    InvalidMagic = -3,
    UnsupportedVersion = -4,
    InvalidBinSize = -5,
    OutOfBounds = -6,
    Misaligned = -7,
    MissingProdSig = -8,
}

/// Errors returned by pushbuffer builder/validator.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PktErr {
    Ok = 0,
    NullPtr = -1,
    InvalidClass = -2,
    InvalidCodec = -3,
    InvalidSubch = -4,
    BufferTooSmall = -5,
    InvalidLength = -6,
    InvalidMethodHeader = -7,
    InvalidBitstream = -8,
}

#[inline]
fn read_le_u32(bytes: &[u8], off: usize) -> Option<u32> {
    let b0 = *bytes.get(off)?;
    let b1 = *bytes.get(off.checked_add(1)?)?;
    let b2 = *bytes.get(off.checked_add(2)?)?;
    let b3 = *bytes.get(off.checked_add(3)?)?;
    Some(u32::from_le_bytes([b0, b1, b2, b3]))
}

#[inline]
fn check_range(offset: u32, size: u32, limit: usize) -> Result<(usize, usize), FwErr> {
    let off = offset as usize;
    let sz = size as usize;
    let end = off.checked_add(sz).ok_or(FwErr::OutOfBounds)?;
    if end > limit {
        return Err(FwErr::OutOfBounds);
    }
    Ok((off, end))
}

/// `#[repr(C)]` parsed `struct nvfw_bin_hdr` (24 bytes LE).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NvfwBinHdr {
    pub bin_magic: u32,
    pub bin_ver: u32,
    pub bin_size: u32,
    pub header_offset: u32,
    pub data_offset: u32,
    pub data_size: u32,
}

impl NvfwBinHdr {
    /// Parse and bounds-check an `nvfw_bin_hdr` container header.
    ///
    /// Accepts both exact-length containers (`bin_size <= bytes.len()`) and real
    /// NVIDIA signed firmware binaries (e.g. `booter_load-535.113.01.bin`) where
    /// `bin_size` (`total_size`) is rounded up to a 256-byte alignment boundary
    /// while `data_offset + data_size <= bytes.len()`.
    pub fn parse(bytes: &[u8]) -> Result<Self, FwErr> {
        if bytes.len() < NVFW_BIN_HDR_SIZE {
            return Err(FwErr::Truncated);
        }
        let bin_magic = read_le_u32(bytes, 0).ok_or(FwErr::Truncated)?;
        if bin_magic != NVFW_BIN_HDR_MAGIC {
            return Err(FwErr::InvalidMagic);
        }
        let bin_ver = read_le_u32(bytes, 4).ok_or(FwErr::Truncated)?;
        if bin_ver == 0 {
            return Err(FwErr::UnsupportedVersion);
        }
        let bin_size = read_le_u32(bytes, 8).ok_or(FwErr::Truncated)?;
        let header_offset = read_le_u32(bytes, 12).ok_or(FwErr::Truncated)?;
        let data_offset = read_le_u32(bytes, 16).ok_or(FwErr::Truncated)?;
        let data_size = read_le_u32(bytes, 20).ok_or(FwErr::Truncated)?;

        let input_len = bytes.len();
        if (bin_size as usize) < NVFW_BIN_HDR_SIZE {
            return Err(FwErr::InvalidBinSize);
        }
        let data_end = (data_offset as usize)
            .checked_add(data_size as usize)
            .ok_or(FwErr::OutOfBounds)?;
        if data_end > input_len {
            return Err(FwErr::OutOfBounds);
        }
        // Allow real-world 256B-aligned total_size padding beyond file length.
        if (bin_size as usize) > input_len {
            let slack = (bin_size as usize).saturating_sub(input_len);
            if slack >= NVFW_BIN_ALIGN_SLACK || (bin_size as usize) < data_end {
                return Err(FwErr::InvalidBinSize);
            }
        }
        if (header_offset as usize) < NVFW_BIN_HDR_SIZE
            || (header_offset as usize) >= input_len
        {
            return Err(FwErr::OutOfBounds);
        }
        if (data_offset as usize) < NVFW_BIN_HDR_SIZE {
            return Err(FwErr::OutOfBounds);
        }

        Ok(Self {
            bin_magic,
            bin_ver,
            bin_size,
            header_offset,
            data_offset,
            data_size,
        })
    }

    /// Return the effective byte limit within `bytes`.
    #[inline]
    pub fn effective_limit(&self, bytes_len: usize) -> usize {
        let bs = self.bin_size as usize;
        if bs < bytes_len { bs } else { bytes_len }
    }

    /// Return the sub-slice beginning at `header_offset`.
    pub fn header_slice<'a>(&self, bytes: &'a [u8]) -> Result<&'a [u8], FwErr> {
        let limit = self.effective_limit(bytes.len());
        let start = self.header_offset as usize;
        bytes.get(start..limit).ok_or(FwErr::OutOfBounds)
    }

    /// Return the payload data slice `[data_offset .. data_offset + data_size]`.
    pub fn payload<'a>(&self, bytes: &'a [u8]) -> Result<&'a [u8], FwErr> {
        let limit = self.effective_limit(bytes.len());
        let (start, end) = check_range(self.data_offset, self.data_size, limit)?;
        bytes.get(start..end).ok_or(FwErr::OutOfBounds)
    }
}

/// `#[repr(C)]` parsed `struct nvfw_bl_desc` Falcon bootloader DMA descriptor (36 bytes LE).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NvfwBlDesc {
    pub ctx_dma: u32,
    pub non_sec_code_off: u32,
    pub non_sec_code_size: u32,
    pub sec_code_off: u32,
    pub sec_code_size: u32,
    pub code_entry_point: u32,
    pub data_dma_base: u32,
    pub data_size: u32,
    pub code_dma_base: u32,
}

impl NvfwBlDesc {
    /// Parse and validate a 36-byte `nvfw_bl_desc`.
    pub fn parse(bytes: &[u8]) -> Result<Self, FwErr> {
        if bytes.len() < NVFW_BL_DESC_SIZE {
            return Err(FwErr::Truncated);
        }
        let desc = Self {
            ctx_dma: read_le_u32(bytes, 0).ok_or(FwErr::Truncated)?,
            non_sec_code_off: read_le_u32(bytes, 4).ok_or(FwErr::Truncated)?,
            non_sec_code_size: read_le_u32(bytes, 8).ok_or(FwErr::Truncated)?,
            sec_code_off: read_le_u32(bytes, 12).ok_or(FwErr::Truncated)?,
            sec_code_size: read_le_u32(bytes, 16).ok_or(FwErr::Truncated)?,
            code_entry_point: read_le_u32(bytes, 20).ok_or(FwErr::Truncated)?,
            data_dma_base: read_le_u32(bytes, 24).ok_or(FwErr::Truncated)?,
            data_size: read_le_u32(bytes, 28).ok_or(FwErr::Truncated)?,
            code_dma_base: read_le_u32(bytes, 32).ok_or(FwErr::Truncated)?,
        };
        if (desc.code_entry_point & 3) != 0 {
            return Err(FwErr::Misaligned);
        }
        Ok(desc)
    }

    /// Validate that code/data ranges fit within `payload_len`.
    pub fn validate_against_payload(&self, payload_len: usize) -> Result<(), FwErr> {
        let _ = check_range(self.non_sec_code_off, self.non_sec_code_size, payload_len)?;
        let _ = check_range(self.sec_code_off, self.sec_code_size, payload_len)?;
        if self.data_size > 0 {
            let _ = check_range(self.data_dma_base, self.data_size, payload_len)?;
        }
        Ok(())
    }
}

/// Format discriminator for `NvfwHsHeader`.
pub const NVFW_HS_FMT_V1: u32 = 1;
pub const NVFW_HS_FMT_BOOTER_V2: u32 = 2;
pub const NVFW_HS_FMT_V2_EXT: u32 = 3;

/// `#[repr(C)]` parsed `nvfw_hs_header` (supports v1 32B, booter v2 36B, and v2 ext 44B).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NvfwHsHeader {
    pub sig_dbg_offset: u32,
    pub sig_dbg_size: u32,
    pub sig_prod_offset: u32,
    pub sig_prod_size: u32,
    pub patch_loc: u32,
    pub patch_sig: u32,
    pub hdr_offset: u32,
    pub hdr_size: u32,
    pub meta_offset: u32,
    pub meta_size: u32,
    pub num_sigs: u32,
    pub format: u32,
}

impl NvfwHsHeader {
    /// Parse an `nvfw_hs_header` at `bytes` and validate offsets against `container_limit`.
    ///
    /// Handles:
    /// 1. Extended v2 (44B) when `bytes.len() >= 44` and classic v1/v2 fields pass checks.
    /// 2. Compact booter v2 (36B) as shipped in `booter_load-535.113.01.bin` where:
    ///    `[sig_prod_off, sig_prod_sz, patch_loc, patch_sig, meta_off, meta_sz, ucode_off, bl_off, bl_sz]`.
    /// 3. Classic v1 (32B).
    pub fn parse(bytes: &[u8], container_limit: usize) -> Result<Self, FwErr> {
        if bytes.len() < NVFW_HS_HEADER_V1_SIZE {
            return Err(FwErr::Truncated);
        }

        // First try classic v1/v2 layout (sig_dbg_off, sig_dbg_sz, sig_prod_off, sig_prod_sz, ...).
        let w0 = read_le_u32(bytes, 0).ok_or(FwErr::Truncated)?;
        let w1 = read_le_u32(bytes, 4).ok_or(FwErr::Truncated)?;
        let w2 = read_le_u32(bytes, 8).ok_or(FwErr::Truncated)?;
        let w3 = read_le_u32(bytes, 12).ok_or(FwErr::Truncated)?;
        let w4 = read_le_u32(bytes, 16).ok_or(FwErr::Truncated)?;
        let w5 = read_le_u32(bytes, 20).ok_or(FwErr::Truncated)?;
        let w6 = read_le_u32(bytes, 24).ok_or(FwErr::Truncated)?;
        let w7 = read_le_u32(bytes, 28).ok_or(FwErr::Truncated)?;

        // First check compact booter v2 layout (36B, matching real booter_load/booter_unload).
        // Signature table ends at patch_loc, patch_sig follows by 4B, meta follows by 4B.
        if bytes.len() >= NVFW_HS_HEADER_BOOTER_SIZE {
            let w8 = read_le_u32(bytes, 32).ok_or(FwErr::Truncated)?;
            let is_booter_v2 = w1 > 0
                && w0.checked_add(w1) == Some(w2)
                && w2.checked_add(4) == Some(w3)
                && w3.checked_add(4) == Some(w4)
                && w4.checked_add(w5) == Some(w6)
                && check_range(w0, w1, container_limit).is_ok()
                && check_range(w4, w5, container_limit).is_ok()
                && check_range(w7, w8, container_limit).is_ok();
            if is_booter_v2 {
                return Ok(Self {
                    sig_dbg_offset: 0,
                    sig_dbg_size: 0,
                    sig_prod_offset: w0,
                    sig_prod_size: w1,
                    patch_loc: w2,
                    patch_sig: w3,
                    hdr_offset: w7,
                    hdr_size: w8,
                    meta_offset: w4,
                    meta_size: w5,
                    num_sigs: 1,
                    format: NVFW_HS_FMT_BOOTER_V2,
                });
            }
        }

        // Next try classic v1/v2 layout (sig_dbg_off, sig_dbg_sz, sig_prod_off, sig_prod_sz, ...).
        let classic_ok = w3 > 0
            && w1 <= container_limit as u32
            && w3 <= container_limit as u32
            && check_range(w0, w1, container_limit).is_ok()
            && check_range(w2, w3, container_limit).is_ok()
            && check_range(w6, w7, container_limit).is_ok()
            && (w4 as usize) <= container_limit
            && (w5 as usize) <= container_limit;

        if classic_ok {
            let mut hdr = Self {
                sig_dbg_offset: w0,
                sig_dbg_size: w1,
                sig_prod_offset: w2,
                sig_prod_size: w3,
                patch_loc: w4,
                patch_sig: w5,
                hdr_offset: w6,
                hdr_size: w7,
                meta_offset: 0,
                meta_size: 0,
                num_sigs: 1,
                format: NVFW_HS_FMT_V1,
            };
            if bytes.len() >= NVFW_HS_HEADER_V2_SIZE {
                let w8 = read_le_u32(bytes, 32).ok_or(FwErr::Truncated)?;
                let w9 = read_le_u32(bytes, 36).ok_or(FwErr::Truncated)?;
                let w10 = read_le_u32(bytes, 40).ok_or(FwErr::Truncated)?;
                if w9 > 0 && w10 > 0 && check_range(w8, w9, container_limit).is_ok() {
                    hdr.meta_offset = w8;
                    hdr.meta_size = w9;
                    hdr.num_sigs = w10;
                    hdr.format = NVFW_HS_FMT_V2_EXT;
                }
            }
            return Ok(hdr);
        }

        if w3 == 0 && w1 == 0 {
            return Err(FwErr::MissingProdSig);
        }
        Err(FwErr::OutOfBounds)
    }
}

/// Return true if `class_id` is a valid Turing..Blackwell NVDEC class (`NVC4B0..NVCFB0`).
#[inline]
pub const fn is_valid_nvdec_class(class_id: u32) -> bool {
    matches!(
        class_id,
        NVC4B0_VIDEO_DECODER
            | NVC6B0_VIDEO_DECODER
            | NVC7B0_VIDEO_DECODER
            | NVC9B0_VIDEO_DECODER
            | NVCBB0_VIDEO_DECODER
            | NVCFB0_VIDEO_DECODER
    )
}

/// Return true if `class_id` is a valid Turing..Blackwell NVENC class (`NVC4B7..NVCFB7`).
#[inline]
pub const fn is_valid_nvenc_class(class_id: u32) -> bool {
    matches!(
        class_id,
        NVC4B7_VIDEO_ENCODER
            | NVC7B7_VIDEO_ENCODER
            | NVC9B7_VIDEO_ENCODER
            | NVCBB7_VIDEO_ENCODER
            | NVCFB7_VIDEO_ENCODER
    )
}

/// Map compute capability (`sm_major`, `sm_minor`) to the matching NVDEC or NVENC class ID.
pub const fn falcon_class_for_sm(sm_major: u32, sm_minor: u32, is_encode: bool) -> u32 {
    if is_encode {
        match (sm_major, sm_minor) {
            (7, 5) => NVC4B7_VIDEO_ENCODER,
            (8, 9) | (9, 0) => NVC9B7_VIDEO_ENCODER,
            (8, _) => NVC7B7_VIDEO_ENCODER,
            (10, 0) | (10, 1) => NVCBB7_VIDEO_ENCODER,
            (12, _) => NVCFB7_VIDEO_ENCODER,
            _ if sm_major > 12 => NVCFB7_VIDEO_ENCODER,
            _ if sm_major >= 9 => NVC9B7_VIDEO_ENCODER,
            _ => 0,
        }
    } else {
        match (sm_major, sm_minor) {
            (7, 5) => NVC4B0_VIDEO_DECODER,
            (8, 0) => NVC6B0_VIDEO_DECODER,
            (8, 6) | (8, 7) => NVC7B0_VIDEO_DECODER,
            (8, 9) | (9, 0) => NVC9B0_VIDEO_DECODER,
            (10, 0) | (10, 1) => NVCBB0_VIDEO_DECODER,
            (12, _) => NVCFB0_VIDEO_DECODER,
            _ if sm_major > 12 => NVCFB0_VIDEO_DECODER,
            _ if sm_major >= 9 => NVC9B0_VIDEO_DECODER,
            _ => 0,
        }
    }
}

/// Encode an NVIDIA FIFO increasing-method header word.
#[inline]
pub const fn method_hdr(subch: u32, method_off: u32, count: u32) -> u32 {
    (1u32 << 29)
        | ((count & 0x1FFF) << 16)
        | ((subch & 0x7) << 13)
        | ((method_off >> 2) & 0xFFF)
}

/// Check whether `hdr` is a valid non-zero FIFO increasing-method header.
#[inline]
pub const fn is_valid_method_hdr(hdr: u32) -> bool {
    let op = hdr >> 29;
    let count = (hdr >> 16) & 0x1FFF;
    (op == 1 || op == 3) && count > 0 && count <= GCL6_MEDIA_MAX_WORDS as u32
}

/// Map codec ID to NVDEC `SET_APPLICATION_ID` value.
pub const fn nvdec_app_id(codec: u32) -> Option<u32> {
    match codec {
        FALCON_CODEC_H264 => Some(0x03),
        FALCON_CODEC_HEVC => Some(0x07),
        FALCON_CODEC_AV1 => Some(0x12),
        FALCON_CODEC_VP9 => Some(0x09),
        FALCON_CODEC_VP8 => Some(0x05),
        _ => None,
    }
}

/// Map codec ID to NVDEC `SET_CONTROL_PARAMS` codec type.
pub const fn nvdec_codec_type(codec: u32) -> Option<u32> {
    match codec {
        FALCON_CODEC_H264 => Some(0x03),
        FALCON_CODEC_HEVC => Some(0x07),
        FALCON_CODEC_AV1 => Some(0x0A),
        FALCON_CODEC_VP9 => Some(0x09),
        FALCON_CODEC_VP8 => Some(0x05),
        _ => None,
    }
}

/// Map codec ID to NVENC `SET_APPLICATION_ID` value.
pub const fn nvenc_app_id(codec: u32) -> Option<u32> {
    match codec {
        FALCON_CODEC_H264 => Some(0x01),
        FALCON_CODEC_HEVC => Some(0x04),
        FALCON_CODEC_AV1 => Some(0x08),
        FALCON_CODEC_VP9 => Some(0x05),
        FALCON_CODEC_VP8 => Some(0x02),
        _ => None,
    }
}

/// `#[repr(C)]` request describing one NVDEC/NVENC pushbuffer submission.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FalconMediaSubmitReq {
    pub class_id: u32,
    pub is_encode: u32,
    pub codec: u32,
    pub subch: u32,
    pub picture_index: u32,
    pub bitstream_bytes: u32,
    pub bitstream_va: u64,
    pub surface_va: u64,
    pub sem_va: u64,
    pub sem_tag: u32,
    pub control_flags: u32,
}

/// Build a validated NVDEC/NVENC Falcon pushbuffer method stream into `out`.
///
/// Emits:
/// - `SET_OBJECT` (`class_id`)
/// - `SET_APPLICATION_ID` (codec app id)
/// - `SET_CONTROL_PARAMS` (codec type + `control_flags`)
/// - `SET_IN_BUF_BASE_OFFSET` (`bitstream_va >> 8`, `bitstream_bytes`, `surface_va >> 8`)
/// - `SET_PICTURE_INDEX` (`picture_index`)
/// - `EXECUTE` (`0x0101` = `NOTIFY | AWAKEN`)
/// - Optional `SEMAPHORE_A..D` when `sem_va != 0`
pub fn build_falcon_pushbuf(req: &FalconMediaSubmitReq, out: &mut [u32]) -> Result<usize, PktErr> {
    let is_enc = req.is_encode != 0;
    if is_enc {
        if !is_valid_nvenc_class(req.class_id) {
            return Err(PktErr::InvalidClass);
        }
    } else if !is_valid_nvdec_class(req.class_id) {
        return Err(PktErr::InvalidClass);
    }
    if req.subch > 7 {
        return Err(PktErr::InvalidSubch);
    }
    if req.bitstream_bytes == 0 && req.bitstream_va == 0 {
        return Err(PktErr::InvalidBitstream);
    }

    let (app_id, ctrl_codec, ctrl_off, in_buf_off, pic_idx_off) = if is_enc {
        let aid = nvenc_app_id(req.codec).ok_or(PktErr::InvalidCodec)?;
        (
            aid,
            aid,
            NVENC_SET_CONTROL_PARAMS,
            NVENC_SET_IN_BUF_BASE_OFFSET,
            NVENC_SET_PICTURE_INDEX,
        )
    } else {
        let aid = nvdec_app_id(req.codec).ok_or(PktErr::InvalidCodec)?;
        let ct = nvdec_codec_type(req.codec).ok_or(PktErr::InvalidCodec)?;
        (
            aid,
            ct,
            NVDEC_SET_CONTROL_PARAMS,
            NVDEC_SET_IN_BUF_BASE_OFFSET,
            NVDEC_SET_PICTURE_INDEX,
        )
    };

    let need_words = if req.sem_va != 0 { 19 } else { 14 };
    if out.len() < need_words {
        return Err(PktErr::BufferTooSmall);
    }

    let subch = req.subch;
    let mut i = 0usize;
    let mut push = |w: u32| -> Result<(), PktErr> {
        let slot = out.get_mut(i).ok_or(PktErr::BufferTooSmall)?;
        *slot = w;
        i = i.checked_add(1).ok_or(PktErr::BufferTooSmall)?;
        Ok(())
    };

    push(method_hdr(subch, NV_MEDIA_SET_OBJECT, 1))?;
    push(req.class_id)?;
    push(method_hdr(subch, NV_MEDIA_SET_APPLICATION_ID, 1))?;
    push(app_id)?;
    push(method_hdr(subch, ctrl_off, 1))?;
    push(ctrl_codec | (req.control_flags & 0xFFFF_FF00))?;
    push(method_hdr(subch, in_buf_off, 3))?;
    push((req.bitstream_va >> 8) as u32)?;
    push(req.bitstream_bytes)?;
    push((req.surface_va >> 8) as u32)?;
    push(method_hdr(subch, pic_idx_off, 1))?;
    push(req.picture_index)?;
    push(method_hdr(subch, NV_MEDIA_EXECUTE, 1))?;
    push(NV_MEDIA_EXECUTE_NOTIFY_AWAKEN)?;

    if req.sem_va != 0 {
        push(method_hdr(subch, NV_MEDIA_SEMAPHORE_A, 4))?;
        push((req.sem_va >> 32) as u32)?;
        push((req.sem_va & 0xFFFF_FFFF) as u32)?;
        push(req.sem_tag)?;
        push(0x1010_0000u32)?; // release + write 32-bit payload
    }

    let slice = out.get(..i).ok_or(PktErr::InvalidLength)?;
    validate_media_submit_words(slice)?;
    Ok(i)
}

/// Validate a pushbuffer word array against `GCL6_OP_MEDIA_SUBMIT` bounds and method framing.
pub fn validate_media_submit_words(words: &[u32]) -> Result<(), PktErr> {
    if words.is_empty() || words.len() > GCL6_MEDIA_MAX_WORDS {
        return Err(PktErr::InvalidLength);
    }
    let bytes_len = words.len().checked_mul(4).ok_or(PktErr::InvalidLength)?;
    if bytes_len < GCL6_MEDIA_MIN_BYTES || bytes_len > GCL6_MEDIA_MAX_BYTES {
        return Err(PktErr::InvalidLength);
    }
    let mut i = 0usize;
    while i < words.len() {
        let hdr = *words.get(i).ok_or(PktErr::InvalidMethodHeader)?;
        if !is_valid_method_hdr(hdr) {
            return Err(PktErr::InvalidMethodHeader);
        }
        let count = ((hdr >> 16) & 0x1FFF) as usize;
        let next = i
            .checked_add(1)
            .and_then(|v| v.checked_add(count))
            .ok_or(PktErr::InvalidMethodHeader)?;
        if next > words.len() {
            return Err(PktErr::InvalidMethodHeader);
        }
        i = next;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u32(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn make_synthetic_nvfw_v2(aligned_slack: usize, booter_layout: bool) -> [u8; 320] {
        let mut buf = [0u8; 320];
        let data_off = 128u32;
        let data_sz = 128u32;
        let file_len = (data_off + data_sz) as usize; // 256
        let bin_size = (file_len + aligned_slack) as u32;

        put_u32(&mut buf, 0, NVFW_BIN_HDR_MAGIC);
        put_u32(&mut buf, 4, 1);
        put_u32(&mut buf, 8, bin_size);
        put_u32(&mut buf, 12, NVFW_BIN_HDR_SIZE as u32); // 24
        put_u32(&mut buf, 16, data_off);
        put_u32(&mut buf, 20, data_sz);

        let h = NVFW_BIN_HDR_SIZE;
        if booter_layout {
            // Compact booter v2: [sig_prod_off, sig_prod_sz, patch_loc, patch_sig, meta_off, meta_sz, ucode_off, bl_off, bl_sz]
            put_u32(&mut buf, h + 0, 60);
            put_u32(&mut buf, h + 4, 16);
            put_u32(&mut buf, h + 8, 76);
            put_u32(&mut buf, h + 12, 80);
            put_u32(&mut buf, h + 16, 84);
            put_u32(&mut buf, h + 20, 8);
            put_u32(&mut buf, h + 24, 92);
            put_u32(&mut buf, h + 28, 92);
            put_u32(&mut buf, h + 32, 36);
        } else {
            // Classic v2 ext (44B)
            put_u32(&mut buf, h + 0, 68); // sig_dbg_off
            put_u32(&mut buf, h + 4, 16); // sig_dbg_sz
            put_u32(&mut buf, h + 8, 84); // sig_prod_off
            put_u32(&mut buf, h + 12, 16); // sig_prod_sz
            put_u32(&mut buf, h + 16, 128); // patch_loc
            put_u32(&mut buf, h + 20, 84); // patch_sig
            put_u32(&mut buf, h + 24, 100); // hdr_off
            put_u32(&mut buf, h + 28, 28); // hdr_sz
            put_u32(&mut buf, h + 32, 100); // meta_off
            put_u32(&mut buf, h + 36, 16); // meta_sz
            put_u32(&mut buf, h + 40, 1); // num_sigs
        }
        buf
    }

    #[test]
    fn parses_nvfw_bin_hdr_exact_and_aligned_slack() {
        let exact = make_synthetic_nvfw_v2(0, false);
        let h = NvfwBinHdr::parse(&exact[..256]).expect("exact");
        assert_eq!(h.bin_magic, NVFW_BIN_HDR_MAGIC);
        assert_eq!(h.bin_ver, 1);
        assert_eq!(h.header_offset, 24);
        assert_eq!(h.data_offset, 128);
        assert_eq!(h.data_size, 128);
        assert_eq!(h.payload(&exact[..256]).unwrap().len(), 128);

        let aligned = make_synthetic_nvfw_v2(136, true);
        let h2 = NvfwBinHdr::parse(&aligned[..256]).expect("256B aligned");
        assert_eq!(h2.bin_size, 256 + 136);
        let hs = NvfwHsHeader::parse(h2.header_slice(&aligned[..256]).unwrap(), 256).expect("booter hs");
        assert_eq!(hs.format, NVFW_HS_FMT_BOOTER_V2);
        assert_eq!(hs.sig_prod_offset, 60);
        assert_eq!(hs.sig_prod_size, 16);
    }

    #[test]
    fn rejects_bad_magic_truncated_and_oob_fw() {
        assert_eq!(NvfwBinHdr::parse(&[0u8; 8]), Err(FwErr::Truncated));
        let mut bad = make_synthetic_nvfw_v2(0, false);
        put_u32(&mut bad, 0, 0xDEAD_BEEF);
        assert_eq!(NvfwBinHdr::parse(&bad[..256]), Err(FwErr::InvalidMagic));

        let mut bad_slack = make_synthetic_nvfw_v2(300, false);
        assert_eq!(NvfwBinHdr::parse(&bad_slack[..256]), Err(FwErr::InvalidBinSize));
        put_u32(&mut bad_slack, 8, 256);
        put_u32(&mut bad_slack, 20, 999);
        assert_eq!(NvfwBinHdr::parse(&bad_slack[..256]), Err(FwErr::OutOfBounds));
    }

    #[test]
    fn parses_bl_desc_and_checks_alignment() {
        let mut raw = [0u8; NVFW_BL_DESC_SIZE];
        put_u32(&mut raw, 8, 64); // non_sec_code_size
        put_u32(&mut raw, 12, 64); // sec_code_off
        put_u32(&mut raw, 16, 64); // sec_code_size
        put_u32(&mut raw, 20, 0x40); // code_entry_point
        let d = NvfwBlDesc::parse(&raw).expect("valid bl");
        assert!(d.validate_against_payload(128).is_ok());
        assert_eq!(d.validate_against_payload(96), Err(FwErr::OutOfBounds));

        put_u32(&mut raw, 20, 0x41);
        assert_eq!(NvfwBlDesc::parse(&raw), Err(FwErr::Misaligned));
    }

    #[test]
    fn validates_turing_through_blackwell_classes() {
        for &c in &[
            NVC4B0_VIDEO_DECODER,
            NVC6B0_VIDEO_DECODER,
            NVC7B0_VIDEO_DECODER,
            NVC9B0_VIDEO_DECODER,
            NVCBB0_VIDEO_DECODER,
            NVCFB0_VIDEO_DECODER,
        ] {
            assert!(is_valid_nvdec_class(c));
            assert!(!is_valid_nvenc_class(c));
        }
        for &c in &[
            NVC4B7_VIDEO_ENCODER,
            NVC7B7_VIDEO_ENCODER,
            NVC9B7_VIDEO_ENCODER,
            NVCBB7_VIDEO_ENCODER,
            NVCFB7_VIDEO_ENCODER,
        ] {
            assert!(is_valid_nvenc_class(c));
            assert!(!is_valid_nvdec_class(c));
        }
        assert_eq!(falcon_class_for_sm(7, 5, false), NVC4B0_VIDEO_DECODER);
        assert_eq!(falcon_class_for_sm(8, 6, false), NVC7B0_VIDEO_DECODER);
        assert_eq!(falcon_class_for_sm(8, 9, false), NVC9B0_VIDEO_DECODER);
        assert_eq!(falcon_class_for_sm(12, 0, false), NVCFB0_VIDEO_DECODER);
        assert_eq!(falcon_class_for_sm(12, 0, true), NVCFB7_VIDEO_ENCODER);
        assert_eq!(falcon_class_for_sm(6, 1, false), 0);
    }

    #[test]
    fn builds_and_validates_nvdec_and_nvenc_pushbufs() {
        let mut words = [0u32; FALCON_PUSHBUF_MAX_WORDS];
        for &codec in &[
            FALCON_CODEC_H264,
            FALCON_CODEC_HEVC,
            FALCON_CODEC_AV1,
            FALCON_CODEC_VP9,
        ] {
            let req = FalconMediaSubmitReq {
                class_id: NVC7B0_VIDEO_DECODER,
                is_encode: 0,
                codec,
                subch: 0,
                picture_index: 3,
                bitstream_bytes: 4096,
                bitstream_va: 0x10_0000_2000,
                surface_va: 0x10_0010_0000,
                sem_va: 0x10_0020_0000,
                sem_tag: 42,
                control_flags: 0x0100,
            };
            let n = build_falcon_pushbuf(&req, &mut words).expect("nvdec pushbuf");
            assert_eq!(n, 19);
            assert_eq!(words[1], NVC7B0_VIDEO_DECODER);
            assert_eq!(words[3], nvdec_app_id(codec).unwrap());
            assert_eq!(words[5], nvdec_codec_type(codec).unwrap() | 0x0100);
            assert_eq!(words[11], 3);
            assert_eq!(words[13], NV_MEDIA_EXECUTE_NOTIFY_AWAKEN);
            assert_eq!(words[17], 42);
            assert!(validate_media_submit_words(&words[..n]).is_ok());

            let enc_req = FalconMediaSubmitReq {
                class_id: NVCFB7_VIDEO_ENCODER,
                is_encode: 1,
                codec,
                sem_va: 0,
                ..req
            };
            let ne = build_falcon_pushbuf(&enc_req, &mut words).expect("nvenc pushbuf");
            assert_eq!(ne, 14);
            assert_eq!(words[1], NVCFB7_VIDEO_ENCODER);
            assert!(validate_media_submit_words(&words[..ne]).is_ok());
        }

        // Reject invalid class, bad framing, empty payload
        let bad_req = FalconMediaSubmitReq {
            class_id: 0xDEAD,
            is_encode: 0,
            codec: FALCON_CODEC_H264,
            bitstream_bytes: 16,
            ..Default::default()
        };
        assert_eq!(build_falcon_pushbuf(&bad_req, &mut words), Err(PktErr::InvalidClass));
        assert_eq!(validate_media_submit_words(&[]), Err(PktErr::InvalidLength));
        assert_eq!(validate_media_submit_words(&[0x0000_0000]), Err(PktErr::InvalidMethodHeader));
        assert_eq!(
            validate_media_submit_words(&[method_hdr(0, 0x200, 4), 1]),
            Err(PktErr::InvalidMethodHeader)
        );
    }
}
