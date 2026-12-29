//! Universal Falcon ASIC Firmware Loader & Cross-Vendor Media Engine HAL.
//!
//! Prepares optional hardware video decode/encode offload over `GCL6_OP_MEDIA_SUBMIT`
//! (opcode 58) across:
//! - NVIDIA NVDEC (`NVC4B0..NVCBB0`) & NVENC (`NVC4B7..NVCBB7`) — Turing through Blackwell
//! - AMD VCN (`vcn3` / `vcn4`) — RDNA2..4 & CDNA
//! - Intel VDBOX (`xe_lp` / `xe_hpg` / `xe2`) — Xe-LP, Alchemist/Flex, Battlemage/Xe3/Xe3P
//!
//! # Zero Proprietary Blobs
//! This module embeds **no** vendor firmware images. It implements clean open-source
//! parsers for Nouveau-style `nvfw_bin_hdr`, `nvfw_bl_desc`, and `nvfw_hs_header`
//! containers to discover and validate official signed firmware already installed on
//! the host (Linux `/lib/firmware/...` or Windows DriverStore). When signed firmware
//! is absent or invalid, packet builders emit a safe fallback flag so callers stay on
//! compute/software paths without wedging hardware engines.

use std::path::{Path, PathBuf};

use crate::vendor_hal::{
    AmdGfxArch, GpuVendor, IntelXeArch, VideoCodec, amd_vcn_packets, classify_amd_gfx,
    classify_intel_xe, intel_vdbox_packets, intel_xe_packets, nvidia_media_packets,
};

/// `GCL6_OP_MEDIA_PING` UAPI opcode (mirrors `win/gcl_kmdf/gcl6_uapi.h`).
pub const GCL6_OP_MEDIA_PING: u64 = 57;
/// `GCL6_OP_MEDIA_SUBMIT` UAPI opcode (mirrors `win/gcl_kmdf/gcl6_uapi.h`).
pub const GCL6_OP_MEDIA_SUBMIT: u64 = 58;
/// Minimum valid byte length for a `GCL6_OP_MEDIA_SUBMIT` pushbuffer payload.
pub const GCL6_MEDIA_MIN_BYTES: usize = 4;
/// Maximum valid byte length for a `GCL6_OP_MEDIA_SUBMIT` pushbuffer payload.
pub const GCL6_MEDIA_MAX_BYTES: usize = 2048;
/// Maximum number of 32-bit words in a single `GCL6_OP_MEDIA_SUBMIT` payload.
pub const GCL6_MEDIA_MAX_WORDS: usize = GCL6_MEDIA_MAX_BYTES / 4;

/// Magic value in `NvfwBinHdr::bin_magic` (NVIDIA PCI vendor ID `0x10de`).
pub const NVFW_BIN_HDR_MAGIC: u32 = 0x0000_10de;
/// Serialized size of `NvfwBinHdr` in bytes.
pub const NVFW_BIN_HDR_SIZE: usize = 24;
/// Serialized size of `NvfwBlDesc` in bytes.
pub const NVFW_BL_DESC_SIZE: usize = 36;
/// Serialized size of `NvfwHsHeader` v1 in bytes.
pub const NVFW_HS_HEADER_V1_SIZE: usize = 32;
/// Serialized size of `NvfwHsHeader` v2 in bytes.
pub const NVFW_HS_HEADER_V2_SIZE: usize = 44;

/// Errors returned when parsing or validating firmware containers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FwParseError {
    /// Input buffer is shorter than the required header size.
    Truncated { expected: usize, actual: usize },
    /// `bin_magic` did not equal `0x10de`.
    InvalidMagic(u32),
    /// Unsupported container version (e.g. 0).
    UnsupportedVersion(u32),
    /// `bin_size` is smaller than header size or exceeds input length.
    InvalidBinSize { bin_size: u32, input_len: usize },
    /// An offset + size range overflowed `u32`/`usize` or exceeded bounds.
    OutOfBounds { field: &'static str, offset: u32, size: u32, limit: usize },
    /// Field violates alignment constraints (e.g. non-4-byte-aligned code entry).
    Misaligned { field: &'static str, value: u32, align: u32 },
    /// Production HS signature is missing or zero-length.
    MissingProductionSignature,
}

#[inline]
fn read_le_u32(bytes: &[u8], off: usize) -> Result<u32, FwParseError> {
    let end = off.checked_add(4).ok_or(FwParseError::Truncated {
        expected: usize::MAX,
        actual: bytes.len(),
    })?;
    let slice = bytes.get(off..end).ok_or(FwParseError::Truncated {
        expected: end,
        actual: bytes.len(),
    })?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[inline]
fn check_range(
    field: &'static str,
    offset: u32,
    size: u32,
    limit: usize,
) -> Result<(usize, usize), FwParseError> {
    let off = offset as usize;
    let sz = size as usize;
    let end = off.checked_add(sz).ok_or(FwParseError::OutOfBounds {
        field,
        offset,
        size,
        limit,
    })?;
    if end > limit {
        return Err(FwParseError::OutOfBounds {
            field,
            offset,
            size,
            limit,
        });
    }
    Ok((off, end))
}

/// Nouveau-style `struct nvfw_bin_hdr` outer firmware container header (24 bytes, LE).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NvfwBinHdr {
    pub bin_magic: u32,
    pub bin_ver: u32,
    pub bin_size: u32,
    pub header_offset: u32,
    pub data_offset: u32,
    pub data_size: u32,
}

impl NvfwBinHdr {
    /// Parse and bounds-check an `NvfwBinHdr` from raw little-endian bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, FwParseError> {
        if bytes.len() < NVFW_BIN_HDR_SIZE {
            return Err(FwParseError::Truncated {
                expected: NVFW_BIN_HDR_SIZE,
                actual: bytes.len(),
            });
        }
        let bin_magic = read_le_u32(bytes, 0)?;
        if bin_magic != NVFW_BIN_HDR_MAGIC {
            return Err(FwParseError::InvalidMagic(bin_magic));
        }
        let bin_ver = read_le_u32(bytes, 4)?;
        if bin_ver == 0 {
            return Err(FwParseError::UnsupportedVersion(bin_ver));
        }
        let bin_size = read_le_u32(bytes, 8)?;
        if (bin_size as usize) < NVFW_BIN_HDR_SIZE || (bin_size as usize) > bytes.len() {
            return Err(FwParseError::InvalidBinSize {
                bin_size,
                input_len: bytes.len(),
            });
        }
        let header_offset = read_le_u32(bytes, 12)?;
        let data_offset = read_le_u32(bytes, 16)?;
        let data_size = read_le_u32(bytes, 20)?;

        let limit = bin_size as usize;
        if (header_offset as usize) < NVFW_BIN_HDR_SIZE || (header_offset as usize) >= limit {
            return Err(FwParseError::OutOfBounds {
                field: "header_offset",
                offset: header_offset,
                size: 0,
                limit,
            });
        }
        if (data_offset as usize) < NVFW_BIN_HDR_SIZE {
            return Err(FwParseError::OutOfBounds {
                field: "data_offset",
                offset: data_offset,
                size: data_size,
                limit,
            });
        }
        check_range("data", data_offset, data_size, limit)?;

        Ok(Self {
            bin_magic,
            bin_ver,
            bin_size,
            header_offset,
            data_offset,
            data_size,
        })
    }

    /// Return the sub-slice beginning at `header_offset` up to `bin_size`.
    pub fn header_slice<'a>(&self, bytes: &'a [u8]) -> Result<&'a [u8], FwParseError> {
        let limit = (self.bin_size as usize).min(bytes.len());
        let start = self.header_offset as usize;
        bytes.get(start..limit).ok_or(FwParseError::OutOfBounds {
            field: "header_offset",
            offset: self.header_offset,
            size: 0,
            limit,
        })
    }

    /// Return the payload data slice `[data_offset .. data_offset + data_size]`.
    pub fn payload<'a>(&self, bytes: &'a [u8]) -> Result<&'a [u8], FwParseError> {
        let limit = (self.bin_size as usize).min(bytes.len());
        let (start, end) = check_range("data", self.data_offset, self.data_size, limit)?;
        bytes.get(start..end).ok_or(FwParseError::OutOfBounds {
            field: "data",
            offset: self.data_offset,
            size: self.data_size,
            limit,
        })
    }
}

/// Nouveau-style `struct nvfw_bl_desc` Falcon bootloader DMA descriptor (36 bytes, LE).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    /// Parse a 36-byte `NvfwBlDesc` from raw little-endian bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, FwParseError> {
        if bytes.len() < NVFW_BL_DESC_SIZE {
            return Err(FwParseError::Truncated {
                expected: NVFW_BL_DESC_SIZE,
                actual: bytes.len(),
            });
        }
        let desc = Self {
            ctx_dma: read_le_u32(bytes, 0)?,
            non_sec_code_off: read_le_u32(bytes, 4)?,
            non_sec_code_size: read_le_u32(bytes, 8)?,
            sec_code_off: read_le_u32(bytes, 12)?,
            sec_code_size: read_le_u32(bytes, 16)?,
            code_entry_point: read_le_u32(bytes, 20)?,
            data_dma_base: read_le_u32(bytes, 24)?,
            data_size: read_le_u32(bytes, 28)?,
            code_dma_base: read_le_u32(bytes, 32)?,
        };
        if (desc.code_entry_point & 3) != 0 {
            return Err(FwParseError::Misaligned {
                field: "code_entry_point",
                value: desc.code_entry_point,
                align: 4,
            });
        }
        Ok(desc)
    }

    /// Validate all code/data offsets and sizes against the firmware payload byte length.
    pub fn validate_against_payload(&self, payload_len: usize) -> Result<(), FwParseError> {
        check_range(
            "non_sec_code",
            self.non_sec_code_off,
            self.non_sec_code_size,
            payload_len,
        )?;
        check_range("sec_code", self.sec_code_off, self.sec_code_size, payload_len)?;
        if (self.data_size as usize) > payload_len {
            return Err(FwParseError::OutOfBounds {
                field: "data_size",
                offset: 0,
                size: self.data_size,
                limit: payload_len,
            });
        }
        Ok(())
    }

    /// Returns `true` when the bootloader descriptor includes a Heavy-Secure (HS) code section.
    pub const fn has_secure_code(&self) -> bool {
        self.sec_code_size > 0
    }
}

/// Optional v2 metadata extension for `NvfwHsHeader` (12 additional bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NvfwHsMetaV2 {
    pub meta_data_offset: u32,
    pub meta_data_size: u32,
    pub num_sig: u32,
}

/// Nouveau-style `struct nvfw_hs_header` (v1: 32 bytes, v2: 44 bytes, LE).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NvfwHsHeader {
    pub sig_dbg_offset: u32,
    pub sig_dbg_size: u32,
    pub sig_prod_offset: u32,
    pub sig_prod_size: u32,
    pub patch_loc: u32,
    pub patch_sig: u32,
    pub hdr_offset: u32,
    pub hdr_size: u32,
    pub v2: Option<NvfwHsMetaV2>,
}

impl NvfwHsHeader {
    /// Parse an `NvfwHsHeader` (v1 32-byte layout, or v2 44-byte layout when `parse_v2` is true).
    pub fn parse(bytes: &[u8], parse_v2: bool) -> Result<Self, FwParseError> {
        let min_len = if parse_v2 {
            NVFW_HS_HEADER_V2_SIZE
        } else {
            NVFW_HS_HEADER_V1_SIZE
        };
        if bytes.len() < min_len {
            return Err(FwParseError::Truncated {
                expected: min_len,
                actual: bytes.len(),
            });
        }
        let v2 = if parse_v2 {
            Some(NvfwHsMetaV2 {
                meta_data_offset: read_le_u32(bytes, 32)?,
                meta_data_size: read_le_u32(bytes, 36)?,
                num_sig: read_le_u32(bytes, 40)?,
            })
        } else {
            None
        };
        Ok(Self {
            sig_dbg_offset: read_le_u32(bytes, 0)?,
            sig_dbg_size: read_le_u32(bytes, 4)?,
            sig_prod_offset: read_le_u32(bytes, 8)?,
            sig_prod_size: read_le_u32(bytes, 12)?,
            patch_loc: read_le_u32(bytes, 16)?,
            patch_sig: read_le_u32(bytes, 20)?,
            hdr_offset: read_le_u32(bytes, 24)?,
            hdr_size: read_le_u32(bytes, 28)?,
            v2,
        })
    }

    /// Validate all signature, patch, and sub-header ranges against a container byte length.
    pub fn validate_against_container(&self, container_len: usize) -> Result<(), FwParseError> {
        if self.sig_prod_size == 0 {
            return Err(FwParseError::MissingProductionSignature);
        }
        check_range("sig_dbg", self.sig_dbg_offset, self.sig_dbg_size, container_len)?;
        check_range("sig_prod", self.sig_prod_offset, self.sig_prod_size, container_len)?;
        check_range("patch_loc", self.patch_loc, 4, container_len)?;
        check_range("patch_sig", self.patch_sig, 4, container_len)?;
        check_range("hdr", self.hdr_offset, self.hdr_size, container_len)?;
        if let Some(meta) = self.v2 {
            check_range(
                "meta_data",
                meta.meta_data_offset,
                meta.meta_data_size,
                container_len,
            )?;
        }
        Ok(())
    }
}

/// Validated NVIDIA Falcon firmware container combining `NvfwBinHdr`, `NvfwHsHeader`, and optional `NvfwBlDesc`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedNvfwContainer {
    pub bin_hdr: NvfwBinHdr,
    pub hs_hdr: NvfwHsHeader,
    pub bl_desc: Option<NvfwBlDesc>,
}

impl ParsedNvfwContainer {
    /// Parse and strictly validate a complete signed Falcon HS firmware container.
    ///
    /// Never panics on malformed, truncated, or adversarial inputs.
    pub fn parse_hs(bytes: &[u8], parse_v2: bool) -> Result<Self, FwParseError> {
        let bin_hdr = NvfwBinHdr::parse(bytes)?;
        let hdr_slice = bin_hdr.header_slice(bytes)?;
        let hs_hdr = NvfwHsHeader::parse(hdr_slice, parse_v2)?;
        hs_hdr.validate_against_container(bin_hdr.bin_size as usize)?;

        let payload = bin_hdr.payload(bytes)?;
        let bl_desc = if (hs_hdr.hdr_size as usize) >= NVFW_BL_DESC_SIZE {
            let (start, end) = check_range(
                "bl_desc",
                hs_hdr.hdr_offset,
                hs_hdr.hdr_size,
                bin_hdr.bin_size as usize,
            )?;
            let bl_slice = bytes.get(start..end).ok_or(FwParseError::OutOfBounds {
                field: "bl_desc",
                offset: hs_hdr.hdr_offset,
                size: hs_hdr.hdr_size,
                limit: bin_hdr.bin_size as usize,
            })?;
            let bl = NvfwBlDesc::parse(bl_slice)?;
            bl.validate_against_payload(payload.len())?;
            Some(bl)
        } else {
            None
        };

        Ok(Self {
            bin_hdr,
            hs_hdr,
            bl_desc,
        })
    }
}

/* ==================== Universal Media ASIC Profile Resolver ==================== */

/// Vendor-neutral media ASIC architecture family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAsicArch {
    /// NVIDIA Turing (`tu102`, `sm_75`).
    NvidiaTuring,
    /// NVIDIA Ampere GA100 (`ga100`, `sm_80`).
    NvidiaAmpereGa100,
    /// NVIDIA Ampere GA10x (`ga102`, `sm_86`).
    NvidiaAmpereGa10x,
    /// NVIDIA Ada Lovelace (`ad102`, `sm_89`).
    NvidiaAda,
    /// NVIDIA Hopper (`gh100`, `sm_90`).
    NvidiaHopper,
    /// NVIDIA Blackwell datacenter (`gb100`, `sm_100`).
    NvidiaBlackwellGb100,
    /// NVIDIA Blackwell client/workstation (`gb202`, `sm_120`).
    NvidiaBlackwellGb202,
    /// AMD VCN 3.x (RDNA2 Navi 2x).
    AmdVcn3,
    /// AMD VCN 4.x / 5.x (RDNA3, RDNA4, CDNA).
    AmdVcn4,
    /// Intel Xe-LP VDBox (Gen12 Tiger/Alder/Raptor Lake).
    IntelXeLp,
    /// Intel Xe-HPG / Xe-LPG VDBox (Alchemist / Flex / Meteor Lake).
    IntelXeHpg,
    /// Intel Xe2 / Xe3 / Xe3P VDBox (Battlemage / Celestial / Crescent Island).
    IntelXe2,
    /// Unknown / unsupported hardware media engine.
    Unknown,
}

impl MediaAsicArch {
    pub const fn short_name(self) -> &'static str {
        match self {
            Self::NvidiaTuring => "tu102",
            Self::NvidiaAmpereGa100 => "ga100",
            Self::NvidiaAmpereGa10x => "ga102",
            Self::NvidiaAda => "ad102",
            Self::NvidiaHopper => "gh100",
            Self::NvidiaBlackwellGb100 => "gb100",
            Self::NvidiaBlackwellGb202 => "gb202",
            Self::AmdVcn3 => "vcn3",
            Self::AmdVcn4 => "vcn4",
            Self::IntelXeLp => "xe_lp",
            Self::IntelXeHpg => "xe_hpg",
            Self::IntelXe2 => "xe2",
            Self::Unknown => "unknown",
        }
    }
}

/// Hardware engine kind for media command submission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaEngineKind {
    Nvdec,
    Nvenc,
    AmdVcn,
    IntelVdbox,
}

/// Bit-depth capabilities (8-bit, 10-bit, 12-bit) for a codec direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BitDepthMask {
    pub b8: bool,
    pub b10: bool,
    pub b12: bool,
}

impl BitDepthMask {
    pub const NONE: Self = Self { b8: false, b10: false, b12: false };
    pub const B8: Self = Self { b8: true, b10: false, b12: false };
    pub const B8_10: Self = Self { b8: true, b10: true, b12: false };
    pub const B8_10_12: Self = Self { b8: true, b10: true, b12: true };

    pub const fn any(self) -> bool {
        self.b8 || self.b10 || self.b12
    }

    pub const fn supports_depth(self, bits: u8) -> bool {
        match bits {
            8 => self.b8,
            10 => self.b10,
            12 => self.b12,
            _ => false,
        }
    }
}

/// Per-ASIC codec decode & encode support matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodecSupportMatrix {
    pub h264_dec: BitDepthMask,
    pub h264_enc: BitDepthMask,
    pub hevc_dec: BitDepthMask,
    pub hevc_enc: BitDepthMask,
    pub vp9_dec: BitDepthMask,
    pub vp9_enc: BitDepthMask,
    pub av1_dec: BitDepthMask,
    pub av1_enc: BitDepthMask,
}

impl CodecSupportMatrix {
    pub const EMPTY: Self = Self {
        h264_dec: BitDepthMask::NONE,
        h264_enc: BitDepthMask::NONE,
        hevc_dec: BitDepthMask::NONE,
        hevc_enc: BitDepthMask::NONE,
        vp9_dec: BitDepthMask::NONE,
        vp9_enc: BitDepthMask::NONE,
        av1_dec: BitDepthMask::NONE,
        av1_enc: BitDepthMask::NONE,
    };

    pub const fn supports(&self, codec: VideoCodec, is_encode: bool, bit_depth: u8) -> bool {
        let mask = match (codec, is_encode) {
            (VideoCodec::H264, false) => self.h264_dec,
            (VideoCodec::H264, true) => self.h264_enc,
            (VideoCodec::Hevc, false) => self.hevc_dec,
            (VideoCodec::Hevc, true) => self.hevc_enc,
            (VideoCodec::Vp9, false) => self.vp9_dec,
            (VideoCodec::Vp9, true) => self.vp9_enc,
            (VideoCodec::Av1, false) => self.av1_dec,
            (VideoCodec::Av1, true) => self.av1_enc,
            (VideoCodec::Vp8, false) => self.h264_dec, // legacy 8b VP8 decode where H.264 decode exists
            (VideoCodec::Vp8, true) => BitDepthMask::NONE,
        };
        mask.supports_depth(bit_depth)
    }
}

/// Complete architectural profile for a hardware media ASIC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaAsicProfile {
    pub vendor: GpuVendor,
    pub arch: MediaAsicArch,
    pub codename: &'static str,
    /// NVIDIA NVDEC class ID (e.g. `0xC4B0..=0xCBB0`), or `None` for non-NVIDIA / absent engine.
    pub nvdec_class: Option<u32>,
    /// NVIDIA NVENC class ID (e.g. `0xC4B7..=0xCBB7`), or `None` for decode-only or non-NVIDIA.
    pub nvenc_class: Option<u32>,
    /// Whether this ASIC requires host-discovered signed Falcon/VCN/HuC firmware for HW kickoff.
    pub requires_signed_fw: bool,
    pub codecs: CodecSupportMatrix,
    /// Relative firmware paths under Linux `/lib/firmware/` (zero blobs stored in repo).
    pub linux_fw_rel_paths: &'static [&'static str],
    /// Candidate filename hints inside Windows DriverStore / `GCL_MEDIA_FW_DIR`.
    pub windows_fw_hints: &'static [&'static str],
}

impl MediaAsicProfile {
    /// Resolve an NVIDIA `MediaAsicProfile` directly from `PMC_BOOT_0` (Turing..Blackwell).
    pub const fn from_nvidia_boot0(boot0: u32) -> Self {
        let arch = (boot0 >> 20) & 0x1ff;
        if arch >= 0x1b0 {
            Self::for_arch(MediaAsicArch::NvidiaBlackwellGb202)
        } else if arch >= 0x1a0 {
            Self::for_arch(MediaAsicArch::NvidiaBlackwellGb100)
        } else if arch >= 0x190 {
            Self::for_arch(MediaAsicArch::NvidiaAda)
        } else if arch >= 0x180 {
            Self::for_arch(MediaAsicArch::NvidiaHopper)
        } else if arch == 0x170 {
            Self::for_arch(MediaAsicArch::NvidiaAmpereGa100)
        } else if arch >= 0x171 {
            Self::for_arch(MediaAsicArch::NvidiaAmpereGa10x)
        } else if arch >= 0x160 {
            Self::for_arch(MediaAsicArch::NvidiaTuring)
        } else {
            Self::for_arch(MediaAsicArch::Unknown)
        }
    }

    /// Resolve a `MediaAsicProfile` from PCI vendor ID and device ID (universal across NVIDIA/AMD/Intel).
    pub const fn from_pci(vendor_id: u16, device_id: u16) -> Self {
        match GpuVendor::from_pci_id(vendor_id) {
            GpuVendor::Nvidia => Self::from_nvidia_pci(device_id),
            GpuVendor::Amd => match classify_amd_gfx(device_id) {
                AmdGfxArch::Rdna2 => Self::for_arch(MediaAsicArch::AmdVcn3),
                AmdGfxArch::Rdna3 | AmdGfxArch::Rdna4 | AmdGfxArch::Cdna => {
                    Self::for_arch(MediaAsicArch::AmdVcn4)
                }
                AmdGfxArch::Unknown(_) => Self::for_arch(MediaAsicArch::Unknown),
            },
            GpuVendor::Intel => match classify_intel_xe(device_id) {
                IntelXeArch::XeLp => Self::for_arch(MediaAsicArch::IntelXeLp),
                IntelXeArch::Alchemist | IntelXeArch::XeFlex | IntelXeArch::XeLpg => {
                    Self::for_arch(MediaAsicArch::IntelXeHpg)
                }
                IntelXeArch::Battlemage
                | IntelXeArch::Xe3
                | IntelXeArch::Xe3pD270
                | IntelXeArch::Xe3p
                | IntelXeArch::XeHpc => Self::for_arch(MediaAsicArch::IntelXe2),
                IntelXeArch::Unknown(_) => Self::for_arch(MediaAsicArch::Unknown),
            },
            GpuVendor::Unknown(_) => Self::for_arch(MediaAsicArch::Unknown),
        }
    }

    /// Classify NVIDIA PCI device ID ranges without hardcoding any single SKU.
    pub const fn from_nvidia_pci(device_id: u16) -> Self {
        let arch = match device_id {
            // Turing (TU102/TU104/TU106/TU116/TU117)
            0x1e00..=0x1fff | 0x2180..=0x21ff => MediaAsicArch::NvidiaTuring,
            // Ampere GA100 (A100/A30)
            0x2080..=0x20ff => MediaAsicArch::NvidiaAmpereGa100,
            // Ampere GA10x (GA102/GA104/GA106/GA107)
            0x2200..=0x22ff | 0x2400..=0x25ff => MediaAsicArch::NvidiaAmpereGa10x,
            // Hopper GH100 (H100/H200)
            0x2300..=0x23ff => MediaAsicArch::NvidiaHopper,
            // Ada Lovelace (AD102/AD103/AD104/AD106/AD107)
            0x2680..=0x28ff => MediaAsicArch::NvidiaAda,
            // Blackwell datacenter (GB100/GB200/B100/B200)
            0x2900..=0x29ff => MediaAsicArch::NvidiaBlackwellGb100,
            // Blackwell client/workstation (GB202/GB203/GB205/GB206/GB207)
            0x2b00..=0x2cff => MediaAsicArch::NvidiaBlackwellGb202,
            _ => MediaAsicArch::Unknown,
        };
        Self::for_arch(arch)
    }

    /// Return the static architectural profile for a given `MediaAsicArch`.
    pub const fn for_arch(arch: MediaAsicArch) -> Self {
        match arch {
            MediaAsicArch::NvidiaTuring => Self {
                vendor: GpuVendor::Nvidia,
                arch,
                codename: "tu102",
                nvdec_class: Some(0xc4b0),
                nvenc_class: Some(0xc4b7),
                requires_signed_fw: true,
                codecs: CodecSupportMatrix {
                    h264_dec: BitDepthMask::B8,
                    h264_enc: BitDepthMask::B8,
                    hevc_dec: BitDepthMask::B8_10_12,
                    hevc_enc: BitDepthMask::B8_10,
                    vp9_dec: BitDepthMask::B8_10,
                    vp9_enc: BitDepthMask::NONE,
                    av1_dec: BitDepthMask::NONE,
                    av1_enc: BitDepthMask::NONE,
                },
                linux_fw_rel_paths: &[
                    "nvidia/tu102/nvdec/scrubber.bin",
                    "nvidia/tu102/sec2/image.bin",
                ],
                windows_fw_hints: &["nvdec_tu102.bin", "nvenc_tu102.bin", "nvlddmkm.sys"],
            },
            MediaAsicArch::NvidiaAmpereGa100 => Self {
                vendor: GpuVendor::Nvidia,
                arch,
                codename: "ga100",
                nvdec_class: Some(0xc6b0),
                nvenc_class: None,
                requires_signed_fw: true,
                codecs: CodecSupportMatrix {
                    h264_dec: BitDepthMask::B8,
                    h264_enc: BitDepthMask::NONE,
                    hevc_dec: BitDepthMask::B8_10_12,
                    hevc_enc: BitDepthMask::NONE,
                    vp9_dec: BitDepthMask::B8_10,
                    vp9_enc: BitDepthMask::NONE,
                    av1_dec: BitDepthMask::NONE,
                    av1_enc: BitDepthMask::NONE,
                },
                linux_fw_rel_paths: &[
                    "nvidia/ga100/gsp/gsp-535.113.01.bin",
                    "nvidia/ga100/nvdec/scrubber.bin",
                ],
                windows_fw_hints: &["nvdec_ga100.bin", "nvlddmkm.sys"],
            },
            MediaAsicArch::NvidiaAmpereGa10x => Self {
                vendor: GpuVendor::Nvidia,
                arch,
                codename: "ga102",
                nvdec_class: Some(0xc7b0),
                nvenc_class: Some(0xc7b7),
                requires_signed_fw: true,
                codecs: CodecSupportMatrix {
                    h264_dec: BitDepthMask::B8,
                    h264_enc: BitDepthMask::B8,
                    hevc_dec: BitDepthMask::B8_10_12,
                    hevc_enc: BitDepthMask::B8_10,
                    vp9_dec: BitDepthMask::B8_10,
                    vp9_enc: BitDepthMask::NONE,
                    av1_dec: BitDepthMask::B8_10,
                    av1_enc: BitDepthMask::NONE,
                },
                linux_fw_rel_paths: &[
                    "nvidia/ga102/nvdec/scrubber.bin",
                    "nvidia/ga102/gsp/booter_load-535.113.01.bin",
                    "nvidia/ga102/gsp/gsp-535.113.01.bin",
                ],
                windows_fw_hints: &["nvdec_ga102.bin", "nvenc_ga102.bin", "nvlddmkm.sys"],
            },
            MediaAsicArch::NvidiaHopper => Self {
                vendor: GpuVendor::Nvidia,
                arch,
                codename: "gh100",
                nvdec_class: Some(0xc8b0),
                nvenc_class: None,
                requires_signed_fw: true,
                codecs: CodecSupportMatrix {
                    h264_dec: BitDepthMask::B8,
                    h264_enc: BitDepthMask::NONE,
                    hevc_dec: BitDepthMask::B8_10_12,
                    hevc_enc: BitDepthMask::NONE,
                    vp9_dec: BitDepthMask::B8_10,
                    vp9_enc: BitDepthMask::NONE,
                    av1_dec: BitDepthMask::B8_10,
                    av1_enc: BitDepthMask::NONE,
                },
                linux_fw_rel_paths: &[
                    "nvidia/gh100/gsp/gsp-535.113.01.bin",
                    "nvidia/gh100/nvdec/scrubber.bin",
                ],
                windows_fw_hints: &["nvdec_gh100.bin", "nvlddmkm.sys"],
            },
            MediaAsicArch::NvidiaAda => Self {
                vendor: GpuVendor::Nvidia,
                arch,
                codename: "ad102",
                nvdec_class: Some(0xc9b0),
                nvenc_class: Some(0xc9b7),
                requires_signed_fw: true,
                codecs: CodecSupportMatrix {
                    h264_dec: BitDepthMask::B8,
                    h264_enc: BitDepthMask::B8,
                    hevc_dec: BitDepthMask::B8_10_12,
                    hevc_enc: BitDepthMask::B8_10,
                    vp9_dec: BitDepthMask::B8_10,
                    vp9_enc: BitDepthMask::NONE,
                    av1_dec: BitDepthMask::B8_10,
                    av1_enc: BitDepthMask::B8_10,
                },
                linux_fw_rel_paths: &[
                    "nvidia/ad102/gsp/booter_load-535.113.01.bin",
                    "nvidia/ad102/gsp/gsp-535.113.01.bin",
                    "nvidia/ad102/nvdec/scrubber.bin",
                ],
                windows_fw_hints: &["nvdec_ad102.bin", "nvenc_ad102.bin", "nvlddmkm.sys"],
            },
            MediaAsicArch::NvidiaBlackwellGb100 => Self {
                vendor: GpuVendor::Nvidia,
                arch,
                codename: "gb100",
                nvdec_class: Some(0xcbb0),
                nvenc_class: None,
                requires_signed_fw: true,
                codecs: CodecSupportMatrix {
                    h264_dec: BitDepthMask::B8_10,
                    h264_enc: BitDepthMask::NONE,
                    hevc_dec: BitDepthMask::B8_10_12,
                    hevc_enc: BitDepthMask::NONE,
                    vp9_dec: BitDepthMask::B8_10,
                    vp9_enc: BitDepthMask::NONE,
                    av1_dec: BitDepthMask::B8_10,
                    av1_enc: BitDepthMask::NONE,
                },
                linux_fw_rel_paths: &[
                    "nvidia/gb100/gsp/gsp-570.144.bin",
                    "nvidia/gb100/nvdec/scrubber.bin",
                ],
                windows_fw_hints: &["nvdec_gb100.bin", "nvlddmkm.sys"],
            },
            MediaAsicArch::NvidiaBlackwellGb202 => Self {
                vendor: GpuVendor::Nvidia,
                arch,
                codename: "gb202",
                nvdec_class: Some(0xcbb0),
                nvenc_class: Some(0xcbb7),
                requires_signed_fw: true,
                codecs: CodecSupportMatrix {
                    h264_dec: BitDepthMask::B8_10,
                    h264_enc: BitDepthMask::B8_10,
                    hevc_dec: BitDepthMask::B8_10_12,
                    hevc_enc: BitDepthMask::B8_10,
                    vp9_dec: BitDepthMask::B8_10,
                    vp9_enc: BitDepthMask::NONE,
                    av1_dec: BitDepthMask::B8_10,
                    av1_enc: BitDepthMask::B8_10,
                },
                linux_fw_rel_paths: &[
                    "nvidia/gb202/gsp/gsp-570.144.bin",
                    "nvidia/gb202/nvdec/scrubber.bin",
                ],
                windows_fw_hints: &["nvdec_gb202.bin", "nvenc_gb202.bin", "nvlddmkm.sys"],
            },
            MediaAsicArch::AmdVcn3 => Self {
                vendor: GpuVendor::Amd,
                arch,
                codename: "vcn3",
                nvdec_class: None,
                nvenc_class: None,
                requires_signed_fw: true,
                codecs: CodecSupportMatrix {
                    h264_dec: BitDepthMask::B8,
                    h264_enc: BitDepthMask::B8,
                    hevc_dec: BitDepthMask::B8_10,
                    hevc_enc: BitDepthMask::B8_10,
                    vp9_dec: BitDepthMask::B8_10,
                    vp9_enc: BitDepthMask::NONE,
                    av1_dec: BitDepthMask::B8_10,
                    av1_enc: BitDepthMask::NONE,
                },
                linux_fw_rel_paths: &[
                    "amdgpu/sienna_cichlid_vcn.bin",
                    "amdgpu/vcn_3_0_0.bin",
                ],
                windows_fw_hints: &["vcn_3_0_0.bin", "amdkmdag.sys"],
            },
            MediaAsicArch::AmdVcn4 => Self {
                vendor: GpuVendor::Amd,
                arch,
                codename: "vcn4",
                nvdec_class: None,
                nvenc_class: None,
                requires_signed_fw: true,
                codecs: CodecSupportMatrix {
                    h264_dec: BitDepthMask::B8,
                    h264_enc: BitDepthMask::B8,
                    hevc_dec: BitDepthMask::B8_10,
                    hevc_enc: BitDepthMask::B8_10,
                    vp9_dec: BitDepthMask::B8_10,
                    vp9_enc: BitDepthMask::NONE,
                    av1_dec: BitDepthMask::B8_10,
                    av1_enc: BitDepthMask::B8_10,
                },
                linux_fw_rel_paths: &[
                    "amdgpu/vcn_4_0_0.bin",
                    "amdgpu/vcn_4_0_2.bin",
                    "amdgpu/vcn_5_0_0.bin",
                ],
                windows_fw_hints: &["vcn_4_0_0.bin", "amdkmdag.sys"],
            },
            MediaAsicArch::IntelXeLp => Self {
                vendor: GpuVendor::Intel,
                arch,
                codename: "xe_lp",
                nvdec_class: None,
                nvenc_class: None,
                requires_signed_fw: false,
                codecs: CodecSupportMatrix {
                    h264_dec: BitDepthMask::B8,
                    h264_enc: BitDepthMask::B8,
                    hevc_dec: BitDepthMask::B8_10_12,
                    hevc_enc: BitDepthMask::B8_10,
                    vp9_dec: BitDepthMask::B8_10,
                    vp9_enc: BitDepthMask::B8_10,
                    av1_dec: BitDepthMask::B8_10,
                    av1_enc: BitDepthMask::NONE,
                },
                linux_fw_rel_paths: &["i915/tgl_huc_7.9.3.bin", "i915/tgl_guc_70.bin"],
                windows_fw_hints: &["tgl_huc_7.9.3.bin", "igdkmd64.sys"],
            },
            MediaAsicArch::IntelXeHpg => Self {
                vendor: GpuVendor::Intel,
                arch,
                codename: "xe_hpg",
                nvdec_class: None,
                nvenc_class: None,
                requires_signed_fw: false,
                codecs: CodecSupportMatrix {
                    h264_dec: BitDepthMask::B8,
                    h264_enc: BitDepthMask::B8,
                    hevc_dec: BitDepthMask::B8_10_12,
                    hevc_enc: BitDepthMask::B8_10,
                    vp9_dec: BitDepthMask::B8_10,
                    vp9_enc: BitDepthMask::B8_10,
                    av1_dec: BitDepthMask::B8_10,
                    av1_enc: BitDepthMask::B8_10,
                },
                linux_fw_rel_paths: &["i915/dg2_huc_gsc.bin", "i915/dg2_guc_70.bin"],
                windows_fw_hints: &["dg2_huc_gsc.bin", "igdkmdnd64.sys"],
            },
            MediaAsicArch::IntelXe2 => Self {
                vendor: GpuVendor::Intel,
                arch,
                codename: "xe2",
                nvdec_class: None,
                nvenc_class: None,
                requires_signed_fw: false,
                codecs: CodecSupportMatrix {
                    h264_dec: BitDepthMask::B8,
                    h264_enc: BitDepthMask::B8,
                    hevc_dec: BitDepthMask::B8_10_12,
                    hevc_enc: BitDepthMask::B8_10,
                    vp9_dec: BitDepthMask::B8_10,
                    vp9_enc: BitDepthMask::B8_10,
                    av1_dec: BitDepthMask::B8_10,
                    av1_enc: BitDepthMask::B8_10,
                },
                linux_fw_rel_paths: &["xe/bmg_huc.bin", "xe/bmg_guc_70.bin"],
                windows_fw_hints: &["bmg_huc.bin", "igdkmdnd64.sys"],
            },
            MediaAsicArch::Unknown => Self {
                vendor: GpuVendor::Unknown(0),
                arch,
                codename: "unknown",
                nvdec_class: None,
                nvenc_class: None,
                requires_signed_fw: true,
                codecs: CodecSupportMatrix::EMPTY,
                linux_fw_rel_paths: &[],
                windows_fw_hints: &[],
            },
        }
    }

    /// Return ordered host filesystem search paths for official signed firmware.
    pub fn firmware_search_paths(&self) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        if let Ok(custom_dir) = std::env::var("GCL_MEDIA_FW_DIR") {
            let base = PathBuf::from(custom_dir);
            for rel in self.linux_fw_rel_paths {
                paths.push(base.join(rel));
            }
            for hint in self.windows_fw_hints {
                paths.push(base.join(hint));
            }
        }
        for rel in self.linux_fw_rel_paths {
            paths.push(Path::new("/lib/firmware").join(rel));
        }
        if let Ok(sys_root) = std::env::var("SystemRoot") {
            let repo = PathBuf::from(sys_root)
                .join("System32")
                .join("DriverStore")
                .join("FileRepository");
            for hint in self.windows_fw_hints {
                paths.push(repo.join(hint));
            }
        }
        paths
    }
}

/* ==================== Falcon Boot & GCL6_OP_MEDIA_SUBMIT Packet Builder ==================== */

/// Reason why hardware ASIC submission fell back to software/compute shaders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackReason {
    /// Required signed vendor firmware was not found on the host.
    FirmwareAbsent,
    /// Firmware file was found but failed container/signature validation.
    FirmwareInvalid,
    /// Target ASIC does not expose the requested codec / bit-depth / direction.
    UnsupportedCodec,
    /// Target ASIC has no hardware engine for the requested direction (e.g. NVENC on GH100).
    EngineUnavailable,
}

/// Verified state of Falcon/media ASIC firmware prior to command emission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FalconFirmwareState {
    /// Official signed firmware validated on host; hardware ASIC kickoff permitted.
    Verified {
        bin_size: u32,
        entry_point: u32,
        sig_prod_offset: u32,
        sig_prod_size: u32,
        hs_mode: bool,
    },
    /// Firmware not required (e.g. Intel fixed-function VDBox decode) or pre-booted by OS driver.
    HostManaged,
    /// Firmware absent or invalid; caller must honor `fallback_to_compute`.
    Absent(FallbackReason),
}

impl FalconFirmwareState {
    /// Build a `FalconFirmwareState` from a validated `ParsedNvfwContainer`.
    pub const fn from_parsed(container: &ParsedNvfwContainer) -> Self {
        let (entry_point, hs_mode) = match container.bl_desc {
            Some(bl) => (bl.code_entry_point, bl.has_secure_code()),
            None => (0, true),
        };
        Self::Verified {
            bin_size: container.bin_hdr.bin_size,
            entry_point,
            sig_prod_offset: container.hs_hdr.sig_prod_offset,
            sig_prod_size: container.hs_hdr.sig_prod_size,
            hs_mode,
        }
    }

    pub const fn is_hw_ready(self) -> bool {
        matches!(self, Self::Verified { .. } | Self::HostManaged)
    }
}

/// Falcon DMA boot command descriptor for NVDEC/NVENC microcode kickoff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FalconBootCommand {
    pub engine: MediaEngineKind,
    pub class_id: u32,
    pub fw_gpu_va: u64,
    pub entry_point: u32,
    pub sig_prod_offset: u32,
    pub sig_prod_size: u32,
    pub hs_mode: bool,
    /// `true` when signed firmware is absent/invalid and caller should fall back to compute.
    pub fallback_to_compute: bool,
    pub fallback_reason: Option<FallbackReason>,
}

impl FalconBootCommand {
    /// Build a Falcon boot command from profile + firmware validation state.
    pub const fn prepare(
        profile: &MediaAsicProfile,
        is_encode: bool,
        fw_gpu_va: u64,
        fw_state: FalconFirmwareState,
    ) -> Self {
        let (engine, class_opt) = if is_encode {
            (MediaEngineKind::Nvenc, profile.nvenc_class)
        } else {
            (MediaEngineKind::Nvdec, profile.nvdec_class)
        };
        let Some(class_id) = class_opt else {
            return Self {
                engine,
                class_id: 0,
                fw_gpu_va: 0,
                entry_point: 0,
                sig_prod_offset: 0,
                sig_prod_size: 0,
                hs_mode: false,
                fallback_to_compute: true,
                fallback_reason: Some(FallbackReason::EngineUnavailable),
            };
        };

        match fw_state {
            FalconFirmwareState::Verified {
                entry_point,
                sig_prod_offset,
                sig_prod_size,
                hs_mode,
                ..
            } if fw_gpu_va != 0 => Self {
                engine,
                class_id,
                fw_gpu_va,
                entry_point,
                sig_prod_offset,
                sig_prod_size,
                hs_mode,
                fallback_to_compute: false,
                fallback_reason: None,
            },
            FalconFirmwareState::HostManaged => Self {
                engine,
                class_id,
                fw_gpu_va,
                entry_point: 0,
                sig_prod_offset: 0,
                sig_prod_size: 0,
                hs_mode: true,
                fallback_to_compute: false,
                fallback_reason: None,
            },
            FalconFirmwareState::Absent(reason) => Self {
                engine,
                class_id,
                fw_gpu_va: 0,
                entry_point: 0,
                sig_prod_offset: 0,
                sig_prod_size: 0,
                hs_mode: false,
                fallback_to_compute: true,
                fallback_reason: Some(reason),
            },
            FalconFirmwareState::Verified { .. } => Self {
                engine,
                class_id,
                fw_gpu_va: 0,
                entry_point: 0,
                sig_prod_offset: 0,
                sig_prod_size: 0,
                hs_mode: false,
                fallback_to_compute: true,
                fallback_reason: Some(FallbackReason::FirmwareAbsent),
            },
        }
    }
}

/// Request parameters for building a `GCL6_OP_MEDIA_SUBMIT` ring packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaSubmitRequest {
    pub codec: VideoCodec,
    pub is_encode: bool,
    pub bit_depth: u8,
    /// GPU virtual address of bitstream/slice buffer or AMD session buffer.
    pub bitstream_va: u64,
    /// Byte size of the bitstream/slice payload.
    pub bitstream_bytes: u32,
    /// GPU virtual address of decoded/reconstructed surface.
    pub surface_va: u64,
    /// Host-coherent semaphore VA for completion signaling.
    pub sem_va: u64,
    /// Monotonic semaphore release tag.
    pub sem_tag: u32,
}

/// Built `GCL6_OP_MEDIA_SUBMIT` packet ready for KMDF/WDDM/Linux ring submission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaSubmitPacket {
    /// UAPI opcode (`GCL6_OP_MEDIA_SUBMIT == 58`).
    pub opcode: u64,
    pub vendor: GpuVendor,
    pub engine: MediaEngineKind,
    /// `true` when hardware ASIC offload is armed; `false` when fallback is required.
    pub uses_hardware_asic: bool,
    /// Safe fallback flag set when signed firmware is absent or codec/engine unsupported.
    pub fallback_to_compute: bool,
    pub fallback_reason: Option<FallbackReason>,
    /// Encoded 32-bit pushbuffer / IB / CS command words (4..=2048 bytes when HW-armed).
    pub words: Vec<u32>,
}

impl MediaSubmitPacket {
    /// Payload size in bytes (`words.len() * 4`).
    pub fn payload_bytes(&self) -> usize {
        self.words.len() * 4
    }

    /// Verify that the emitted payload satisfies `gcl_rs_ioctl_validate_media_submit` bounds.
    pub fn fits_uapi_bounds(&self) -> bool {
        let bytes = self.payload_bytes();
        (GCL6_MEDIA_MIN_BYTES..=GCL6_MEDIA_MAX_BYTES).contains(&bytes) && (bytes & 3) == 0
    }

    /// Serialize `words` into little-endian bytes for IOCTL submission.
    pub fn to_le_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.payload_bytes());
        for &w in &self.words {
            out.extend_from_slice(&w.to_le_bytes());
        }
        out
    }
}

/// Build a cross-vendor `GCL6_OP_MEDIA_SUBMIT` ring packet for NVDEC/NVENC, AMD VCN, or Intel VDBOX.
///
/// If signed firmware is required and absent (or the requested codec/bit-depth/engine is
/// unsupported), returns a packet with `uses_hardware_asic = false`, `fallback_to_compute = true`,
/// and an empty `words` buffer so the caller safely falls back to compute shaders.
pub fn build_media_submit_packet(
    profile: &MediaAsicProfile,
    fw_state: FalconFirmwareState,
    req: &MediaSubmitRequest,
) -> MediaSubmitPacket {
    let default_engine = match profile.vendor {
        GpuVendor::Nvidia => {
            if req.is_encode {
                MediaEngineKind::Nvenc
            } else {
                MediaEngineKind::Nvdec
            }
        }
        GpuVendor::Amd => MediaEngineKind::AmdVcn,
        GpuVendor::Intel => MediaEngineKind::IntelVdbox,
        GpuVendor::Unknown(_) => MediaEngineKind::Nvdec,
    };

    let fallback = |reason: FallbackReason| MediaSubmitPacket {
        opcode: GCL6_OP_MEDIA_SUBMIT,
        vendor: profile.vendor,
        engine: default_engine,
        uses_hardware_asic: false,
        fallback_to_compute: true,
        fallback_reason: Some(reason),
        words: Vec::new(),
    };

    if !profile.codecs.supports(req.codec, req.is_encode, req.bit_depth) {
        return fallback(FallbackReason::UnsupportedCodec);
    }

    if profile.requires_signed_fw {
        match fw_state {
            FalconFirmwareState::Absent(reason) => return fallback(reason),
            FalconFirmwareState::Verified { .. } | FalconFirmwareState::HostManaged => {}
        }
    }

    let mut words = Vec::with_capacity(24);
    match profile.vendor {
        GpuVendor::Nvidia => {
            let class_opt = if req.is_encode {
                profile.nvenc_class
            } else {
                profile.nvdec_class
            };
            let Some(class_id) = class_opt else {
                return fallback(FallbackReason::EngineUnavailable);
            };
            let subch = nvidia_media_packets::MEDIA_SUBCH;
            let setup = nvidia_media_packets::setup_push(req.is_encode, subch, class_id, req.codec);
            words.extend_from_slice(&setup);

            // Bind bitstream & reconstructed surface GPU VAs (256-byte aligned NVDEC/NVENC offsets).
            const NV_SET_BITSTREAM_OFF: u32 = 0x0414;
            const NV_SET_SURFACE_OFF: u32 = 0x0420;
            words.push(nvidia_media_packets::method_hdr(subch, NV_SET_BITSTREAM_OFF, 2));
            words.push((req.bitstream_va >> 8) as u32);
            words.push(req.bitstream_bytes);
            words.push(nvidia_media_packets::method_hdr(subch, NV_SET_SURFACE_OFF, 1));
            words.push((req.surface_va >> 8) as u32);

            let exec = nvidia_media_packets::execute_and_release(subch, req.sem_va, req.sem_tag);
            words.extend_from_slice(&exec);
        }
        GpuVendor::Amd => {
            let ib = amd_vcn_packets::unified_ib_cmd(
                req.is_encode,
                req.codec,
                req.bitstream_va,
                req.bitstream_bytes,
            );
            words.extend_from_slice(&ib);
            // Append destination surface VA & semaphore tag words.
            words.push(req.surface_va as u32);
            words.push((req.surface_va >> 32) as u32);
            words.push(req.sem_va as u32);
            words.push((req.sem_va >> 32) as u32);
            words.push(req.sem_tag);
        }
        GpuVendor::Intel => {
            let mode = intel_vdbox_packets::pipe_mode_select(req.is_encode, req.codec);
            words.extend_from_slice(&mode);
            // Bitstream & surface descriptors followed by PIPE_CONTROL signal + MI_BATCH_BUFFER_END.
            words.push(req.bitstream_va as u32);
            words.push((req.bitstream_va >> 32) as u32);
            words.push(req.surface_va as u32);
            words.push((req.surface_va >> 32) as u32);
            let pc = intel_xe_packets::pipe_control_signal(req.sem_va, req.sem_tag as u64);
            words.extend_from_slice(&pc);
            words.push(intel_xe_packets::MI_BATCH_BUFFER_END);
        }
        GpuVendor::Unknown(_) => return fallback(FallbackReason::EngineUnavailable),
    }

    MediaSubmitPacket {
        opcode: GCL6_OP_MEDIA_SUBMIT,
        vendor: profile.vendor,
        engine: default_engine,
        uses_hardware_asic: true,
        fallback_to_compute: false,
        fallback_reason: None,
        words,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vendor_hal::{PCI_VENDOR_AMD, PCI_VENDOR_INTEL, PCI_VENDOR_NVIDIA};

    /// Build a synthetic, zero-blob valid `NvfwBinHdr + NvfwHsHeader + NvfwBlDesc` test buffer.
    fn make_synthetic_nvfw(include_v2: bool, prod_sig_size: u32) -> Vec<u8> {
        let hs_size = if include_v2 {
            NVFW_HS_HEADER_V2_SIZE
        } else {
            NVFW_HS_HEADER_V1_SIZE
        };
        let header_offset: u32 = NVFW_BIN_HDR_SIZE as u32; // 24
        let bl_offset: u32 = header_offset + hs_size as u32; // 56 or 68
        let sig_dbg_offset: u32 = bl_offset + NVFW_BL_DESC_SIZE as u32;
        let sig_dbg_size: u32 = 16;
        let sig_prod_offset: u32 = sig_dbg_offset + sig_dbg_size;
        let sig_prod_size: u32 = prod_sig_size;
        let meta_offset: u32 = sig_prod_offset + sig_prod_size;
        let meta_size: u32 = if include_v2 { 16 } else { 0 };
        let data_offset: u32 = meta_offset + meta_size;
        let data_size: u32 = 128;
        let bin_size: u32 = data_offset + data_size;

        let mut buf = vec![0u8; bin_size as usize];
        let write_u32 = |b: &mut [u8], off: usize, v: u32| {
            b[off..off + 4].copy_from_slice(&v.to_le_bytes());
        };

        // NvfwBinHdr
        write_u32(&mut buf, 0, NVFW_BIN_HDR_MAGIC);
        write_u32(&mut buf, 4, 1);
        write_u32(&mut buf, 8, bin_size);
        write_u32(&mut buf, 12, header_offset);
        write_u32(&mut buf, 16, data_offset);
        write_u32(&mut buf, 20, data_size);

        // NvfwHsHeader
        let h = header_offset as usize;
        write_u32(&mut buf, h + 0, sig_dbg_offset);
        write_u32(&mut buf, h + 4, sig_dbg_size);
        write_u32(&mut buf, h + 8, sig_prod_offset);
        write_u32(&mut buf, h + 12, sig_prod_size);
        write_u32(&mut buf, h + 16, data_offset); // patch_loc
        write_u32(&mut buf, h + 20, sig_prod_offset); // patch_sig
        write_u32(&mut buf, h + 24, bl_offset); // hdr_offset -> NvfwBlDesc
        write_u32(&mut buf, h + 28, NVFW_BL_DESC_SIZE as u32);
        if include_v2 {
            write_u32(&mut buf, h + 32, meta_offset);
            write_u32(&mut buf, h + 36, meta_size);
            write_u32(&mut buf, h + 40, 1);
        }

        // NvfwBlDesc
        let b = bl_offset as usize;
        write_u32(&mut buf, b + 0, 0); // ctx_dma
        write_u32(&mut buf, b + 4, 0); // non_sec_code_off
        write_u32(&mut buf, b + 8, 32); // non_sec_code_size
        write_u32(&mut buf, b + 12, 32); // sec_code_off
        write_u32(&mut buf, b + 16, 64); // sec_code_size
        write_u32(&mut buf, b + 20, 0x20); // code_entry_point
        write_u32(&mut buf, b + 24, 96); // data_dma_base
        write_u32(&mut buf, b + 28, 32); // data_size
        write_u32(&mut buf, b + 32, 0); // code_dma_base

        buf
    }

    #[test]
    fn parses_valid_nvfw_v1_and_v2_containers() {
        let v1 = make_synthetic_nvfw(false, 16);
        let parsed_v1 = ParsedNvfwContainer::parse_hs(&v1, false).expect("v1 should parse");
        assert_eq!(parsed_v1.bin_hdr.bin_magic, NVFW_BIN_HDR_MAGIC);
        assert_eq!(parsed_v1.hs_hdr.sig_prod_size, 16);
        assert!(parsed_v1.hs_hdr.v2.is_none());
        let bl = parsed_v1.bl_desc.expect("bl_desc present");
        assert_eq!(bl.code_entry_point, 0x20);
        assert!(bl.has_secure_code());
        assert_eq!(parsed_v1.bin_hdr.payload(&v1).unwrap().len(), 128);

        let v2 = make_synthetic_nvfw(true, 32);
        let parsed_v2 = ParsedNvfwContainer::parse_hs(&v2, true).expect("v2 should parse");
        assert_eq!(parsed_v2.hs_hdr.v2.unwrap().num_sig, 1);
        assert_eq!(parsed_v2.hs_hdr.sig_prod_size, 32);
    }

    #[test]
    fn rejects_malformed_and_truncated_firmware_without_panicking() {
        // Empty and truncated inputs
        assert!(matches!(NvfwBinHdr::parse(&[]), Err(FwParseError::Truncated { .. })));
        assert!(matches!(NvfwBinHdr::parse(&[0u8; 23]), Err(FwParseError::Truncated { .. })));
        assert!(matches!(NvfwBlDesc::parse(&[0u8; 35]), Err(FwParseError::Truncated { .. })));
        assert!(matches!(NvfwHsHeader::parse(&[0u8; 31], false), Err(FwParseError::Truncated { .. })));
        assert!(matches!(NvfwHsHeader::parse(&[0u8; 43], true), Err(FwParseError::Truncated { .. })));

        // Wrong magic
        let mut bad_magic = make_synthetic_nvfw(false, 16);
        bad_magic[0..4].copy_from_slice(&0xdead_beefu32.to_le_bytes());
        assert!(matches!(NvfwBinHdr::parse(&bad_magic), Err(FwParseError::InvalidMagic(0xdead_beef))));

        // Zero version
        let mut bad_ver = make_synthetic_nvfw(false, 16);
        bad_ver[4..8].copy_from_slice(&0u32.to_le_bytes());
        assert!(matches!(NvfwBinHdr::parse(&bad_ver), Err(FwParseError::UnsupportedVersion(0))));

        // Inflated bin_size beyond slice len
        let mut bad_size = make_synthetic_nvfw(false, 16);
        bad_size[8..12].copy_from_slice(&999_999u32.to_le_bytes());
        assert!(matches!(NvfwBinHdr::parse(&bad_size), Err(FwParseError::InvalidBinSize { .. })));

        // Integer overflow in data_offset + data_size
        let mut overflow = make_synthetic_nvfw(false, 16);
        overflow[16..20].copy_from_slice(&0xffff_fff0u32.to_le_bytes());
        overflow[20..24].copy_from_slice(&0x100u32.to_le_bytes());
        assert!(matches!(NvfwBinHdr::parse(&overflow), Err(FwParseError::OutOfBounds { field: "data", .. })));

        // Missing production signature (sig_prod_size == 0)
        let unsigned = make_synthetic_nvfw(false, 0);
        assert_eq!(
            ParsedNvfwContainer::parse_hs(&unsigned, false),
            Err(FwParseError::MissingProductionSignature)
        );

        // Misaligned code_entry_point in NvfwBlDesc
        let mut misaligned = make_synthetic_nvfw(false, 16);
        let bl_off = NVFW_BIN_HDR_SIZE + NVFW_HS_HEADER_V1_SIZE;
        misaligned[bl_off + 20..bl_off + 24].copy_from_slice(&0x21u32.to_le_bytes());
        assert!(matches!(
            ParsedNvfwContainer::parse_hs(&misaligned, false),
            Err(FwParseError::Misaligned { field: "code_entry_point", .. })
        ));
    }

    #[test]
    fn resolves_universal_media_profiles_across_nvidia_amd_intel() {
        // NVIDIA Turing..Blackwell via PMC_BOOT_0
        let tu = MediaAsicProfile::from_nvidia_boot0(0x1620_00a1);
        assert_eq!(tu.codename, "tu102");
        assert_eq!(tu.nvdec_class, Some(0xc4b0));
        assert_eq!(tu.nvenc_class, Some(0xc4b7));
        assert!(!tu.codecs.supports(VideoCodec::Av1, false, 8));

        let ga102 = MediaAsicProfile::from_nvidia_boot0(0x1720_00a1);
        assert_eq!(ga102.codename, "ga102");
        assert_eq!(ga102.nvdec_class, Some(0xc7b0));
        assert_eq!(ga102.nvenc_class, Some(0xc7b7));
        assert!(ga102.codecs.supports(VideoCodec::Av1, false, 10));
        assert!(!ga102.codecs.supports(VideoCodec::Av1, true, 8));

        let gh100 = MediaAsicProfile::from_nvidia_boot0(0x1800_00a1);
        assert_eq!(gh100.codename, "gh100");
        assert_eq!(gh100.nvdec_class, Some(0xc8b0));
        assert_eq!(gh100.nvenc_class, None);

        let ad102 = MediaAsicProfile::from_nvidia_boot0(0x1920_00a1);
        assert_eq!(ad102.codename, "ad102");
        assert_eq!(ad102.nvdec_class, Some(0xc9b0));
        assert_eq!(ad102.nvenc_class, Some(0xc9b7));
        assert!(ad102.codecs.supports(VideoCodec::Av1, true, 10));

        let gb100 = MediaAsicProfile::from_nvidia_boot0(0x1a00_00a1);
        assert_eq!(gb100.codename, "gb100");
        assert_eq!(gb100.nvdec_class, Some(0xcbb0));
        assert_eq!(gb100.nvenc_class, None);

        let gb202 = MediaAsicProfile::from_nvidia_boot0(0x1b20_00a1);
        assert_eq!(gb202.codename, "gb202");
        assert_eq!(gb202.nvdec_class, Some(0xcbb0));
        assert_eq!(gb202.nvenc_class, Some(0xcbb7));
        assert!(gb202.codecs.supports(VideoCodec::H264, true, 10));
        assert!(gb202.codecs.supports(VideoCodec::Hevc, false, 12));

        // AMD VCN3 & VCN4 via PCI IDs
        let vcn3 = MediaAsicProfile::from_pci(PCI_VENDOR_AMD, 0x73bf);
        assert_eq!(vcn3.codename, "vcn3");
        assert!(vcn3.codecs.supports(VideoCodec::Av1, false, 10));
        assert!(!vcn3.codecs.supports(VideoCodec::Av1, true, 8));

        let vcn4 = MediaAsicProfile::from_pci(PCI_VENDOR_AMD, 0x744c);
        assert_eq!(vcn4.codename, "vcn4");
        assert!(vcn4.codecs.supports(VideoCodec::Av1, true, 10));

        // Intel Xe-LP, Xe-HPG, Xe2 via PCI IDs
        let xe_lp = MediaAsicProfile::from_pci(PCI_VENDOR_INTEL, 0x9a49);
        assert_eq!(xe_lp.codename, "xe_lp");
        assert!(xe_lp.codecs.supports(VideoCodec::Av1, false, 10));
        assert!(!xe_lp.codecs.supports(VideoCodec::Av1, true, 8));

        let xe_hpg = MediaAsicProfile::from_pci(PCI_VENDOR_INTEL, 0x56a0);
        assert_eq!(xe_hpg.codename, "xe_hpg");
        assert!(xe_hpg.codecs.supports(VideoCodec::Av1, true, 10));

        let xe2 = MediaAsicProfile::from_pci(PCI_VENDOR_INTEL, 0xe20c);
        assert_eq!(xe2.codename, "xe2");
        assert!(xe2.codecs.supports(VideoCodec::Hevc, false, 12));
        assert!(!xe2.firmware_search_paths().is_empty());

        // NVIDIA PCI resolution matches boot0 profile
        assert_eq!(MediaAsicProfile::from_pci(PCI_VENDOR_NVIDIA, 0x2684).codename, "ad102");
        assert_eq!(MediaAsicProfile::from_pci(PCI_VENDOR_NVIDIA, 0x2b85).codename, "gb202");
    }

    #[test]
    fn emits_gcl6_media_submit_packets_and_safe_fallbacks() {
        let fw_buf = make_synthetic_nvfw(false, 16);
        let parsed = ParsedNvfwContainer::parse_hs(&fw_buf, false).unwrap();
        let fw_ok = FalconFirmwareState::from_parsed(&parsed);
        let ad102 = MediaAsicProfile::for_arch(MediaAsicArch::NvidiaAda);

        let boot = FalconBootCommand::prepare(&ad102, true, 0x80_0010_0000, fw_ok);
        assert!(!boot.fallback_to_compute);
        assert_eq!(boot.class_id, 0xc9b7);
        assert_eq!(boot.entry_point, 0x20);
        assert!(boot.hs_mode);

        let req = MediaSubmitRequest {
            codec: VideoCodec::Av1,
            is_encode: true,
            bit_depth: 10,
            bitstream_va: 0x80_0020_0000,
            bitstream_bytes: 8192,
            surface_va: 0x80_0040_0000,
            sem_va: 0x80_0000_13c0,
            sem_tag: 42,
        };

        // Verified firmware -> hardware NVENC packet emitted within UAPI bounds
        let pkt = build_media_submit_packet(&ad102, fw_ok, &req);
        assert_eq!(pkt.opcode, GCL6_OP_MEDIA_SUBMIT);
        assert!(pkt.uses_hardware_asic);
        assert!(!pkt.fallback_to_compute);
        assert!(pkt.fits_uapi_bounds());
        assert_eq!(pkt.words[1], 0xc9b7);
        assert_eq!(pkt.to_le_bytes().len(), pkt.payload_bytes());

        // Absent firmware -> safe fallback flag, zero words
        let fb = build_media_submit_packet(
            &ad102,
            FalconFirmwareState::Absent(FallbackReason::FirmwareAbsent),
            &req,
        );
        assert!(!fb.uses_hardware_asic);
        assert!(fb.fallback_to_compute);
        assert_eq!(fb.fallback_reason, Some(FallbackReason::FirmwareAbsent));
        assert!(fb.words.is_empty());

        // Unsupported codec (AV1 encode on Turing) -> safe fallback
        let tu = MediaAsicProfile::for_arch(MediaAsicArch::NvidiaTuring);
        let tu_fb = build_media_submit_packet(&tu, fw_ok, &req);
        assert!(tu_fb.fallback_to_compute);
        assert_eq!(tu_fb.fallback_reason, Some(FallbackReason::UnsupportedCodec));

        // AMD VCN4 AV1 encode
        let vcn4 = MediaAsicProfile::for_arch(MediaAsicArch::AmdVcn4);
        let amd_pkt = build_media_submit_packet(&vcn4, FalconFirmwareState::HostManaged, &req);
        assert!(amd_pkt.uses_hardware_asic);
        assert!(amd_pkt.fits_uapi_bounds());
        assert_eq!(amd_pkt.engine, MediaEngineKind::AmdVcn);
        assert_eq!(amd_pkt.words[1], amd_vcn_packets::VCN_CMD_ENCODE_IB);

        // Intel Xe2 VDBOX AV1 encode (does not require Falcon HS fw)
        let xe2 = MediaAsicProfile::for_arch(MediaAsicArch::IntelXe2);
        let xe_pkt = build_media_submit_packet(
            &xe2,
            FalconFirmwareState::Absent(FallbackReason::FirmwareAbsent),
            &req,
        );
        assert!(xe_pkt.uses_hardware_asic);
        assert!(xe_pkt.fits_uapi_bounds());
        assert_eq!(xe_pkt.engine, MediaEngineKind::IntelVdbox);
        assert_eq!(xe_pkt.words[0], intel_vdbox_packets::AVP_PIPE_MODE_SELECT);
        assert_eq!(*xe_pkt.words.last().unwrap(), intel_xe_packets::MI_BATCH_BUFFER_END);
    }
}
