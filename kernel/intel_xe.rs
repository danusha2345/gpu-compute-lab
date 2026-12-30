//! Freestanding (`no_std`-compatible, panic-free) Intel Xe2 (Battlemage) &
//! Intel Xe3P (Crescent Island D270, 160-480 GiB LPDDR5X, 57-bit VA) hardware
//! control layer:
//! - 4-level (48-bit) and 5-level (57-bit) PPGTT + GGTT page-table encoders
//!   supporting 4 KiB, 64 KiB, 2 MiB, and 1 GiB leaf pages
//! - CCS (Compute Command Streamer) and BCS (Blitter Copy Engine) packet builders
//! - GuC CTB (H2G / G2H) framing and LRC context descriptor encoding

/* ==================== Page Table Constants & Encoders ==================== */

pub const XE_PAGE_SHIFT_4K: u32 = 12;
pub const XE_PAGE_SHIFT_64K: u32 = 16;
pub const XE_PAGE_SHIFT_2M: u32 = 21;
pub const XE_PAGE_SHIFT_1G: u32 = 30;

pub const XE_VA_BITS_48: u8 = 48;
pub const XE_VA_BITS_57: u8 = 57;

/* ==================== Architecture & Tile Capability Descriptors ==================== */

/// Intel Xe architecture generation identifier (`no_std`, ABI-stable).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XeArchGen {
    XeLp = 0,
    XeHpgAlchemist = 1,
    XeFlex = 2,
    XeHpc = 3,
    XeLpg = 4,
    Xe2Battlemage = 5,
    Xe3Celestial = 6,
    Xe3p = 7,
}

/// Device memory technology for Intel discrete and data-center GPUs.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XeMemoryKind {
    Lpddr5x = 0,
    Gddr6 = 1,
    Gddr7 = 2,
    Hbm2e = 3,
    Hbm3e = 4,
}

/// Multi-tile / slice / subslice / EU hardware topology (`#[repr(C)]`, 8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XeTileTopology {
    pub num_tiles: u8,
    pub slices_per_tile: u8,
    pub subslices_per_slice: u8,
    pub eus_per_subslice: u8,
    pub threads_per_eu: u8,
    pub supports_p2p_xelink: u8,
    pub _pad: [u8; 2],
}

const _: () = assert!(core::mem::size_of::<XeTileTopology>() == 8);

/// XMX DPAS systolic precision bitflags.
pub const XE_XMX_NONE: u32 = 0;
pub const XE_XMX_DPAS_FP16: u32 = 1 << 0;
pub const XE_XMX_DPAS_BF16: u32 = 1 << 1;
pub const XE_XMX_DPAS_INT8: u32 = 1 << 2;
pub const XE_XMX_DPAS_TF32: u32 = 1 << 3;
pub const XE_XMX_DPAS_FP8: u32 = 1 << 4;
pub const XE_XMX_DPAS_FP4: u32 = 1 << 5;

/// Maximum single BCS 2D matrix copy packet size (`16 GiB`).
pub const XE_MAX_BCS_SINGLE_COPY_BYTES: u64 = 16 * 1024 * 1024 * 1024;

/// Number of sequential BCS `MEM_COPY` packets required for a transfer (handles `>16 GiB` splits).
#[inline]
pub const fn xe_bcs_split_chunk_count(len_bytes: u64) -> u64 {
    if len_bytes == 0 {
        0
    } else {
        len_bytes.div_ceil(XE_MAX_BCS_SINGLE_COPY_BYTES)
    }
}

/// Stepping, XMX DPAS systolic, and CCS/BCS ring capability profile (`#[repr(C)]`, 12 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XeXmxAndRingCaps {
    pub xmx_flags: u32,
    pub ccs_engines: u8,
    pub bcs_engines: u8,
    pub max_simd_width: u8,
    pub va_bits: u8,
    pub supports_split_copy_over_16g: u8,
    pub supports_xelink_p2p: u8,
    pub _pad: [u8; 2],
}

const _: () = assert!(core::mem::size_of::<XeXmxAndRingCaps>() == 12);

impl XeXmxAndRingCaps {
    /// Resolve stepping/family string for diagnostics.
    pub const fn stepping_name(device_id: u16) -> &'static str {
        match device_id {
            0x9a40..=0x9a78 | 0x4680..=0x46d4 | 0xa780..=0xa7ab => "TGL-XE-LP-B0",
            0x56a5 => "DG2-G11-A380-B0",
            0x56a2 => "DG2-G10-A580-C0",
            0x56a0..=0x56a1 => "DG2-G10-A7XX-C0",
            0x56b1 => "DG2-G12-PRO-A60-A0",
            0x56c0..=0x56c2 => "ATS-M-FLEX-B0",
            0x0bd5 | 0x0bd9 => "PVC-MAX1550-B0",
            0x0bd0..=0x0bdf => "PVC-MAX1100-B0",
            0xe20c => "BMG-G21-B570-A0",
            0xe20b => "BMG-G21-B580-A0",
            0xe211 => "BMG-G21-PRO-B60-A0",
            0xe212 | 0xe223 => "BMG-G31-PRO-B70-A0",
            0xe202..=0xe223 => "BMG-G21-A0",
            0xb080..=0xb0bf | 0xe300..=0xe37f => "XE3-CELESTIAL-A0",
            0xd270..=0xd27f | 0xe380..=0xe3bf => "XE3P-D270-A0",
            0xe3c0..=0xe3ff => "XE3P-SERVER-PRO-A0",
            _ => "XE-UNKNOWN",
        }
    }

    /// Resolve XMX DPAS, CCS/BCS ring, and >16 GiB split-copy capabilities from PCI device ID.
    pub const fn from_pci_device_id(device_id: u16) -> Self {
        match device_id {
            // Xe-LP (Iris Xe): DP4a only, no XMX systolic
            0x9a40..=0x9a78 | 0x4680..=0x46d4 | 0xa780..=0xa7ab => Self {
                xmx_flags: XE_XMX_NONE,
                ccs_engines: 1,
                bcs_engines: 1,
                max_simd_width: 16,
                va_bits: XE_VA_BITS_48,
                supports_split_copy_over_16g: 1,
                supports_xelink_p2p: 0,
                _pad: [0; 2],
            },
            // Xe-HPG Alchemist (A380/A580/A750/A770/Pro A60) & Flex
            0x5690..=0x56c2 => Self {
                xmx_flags: XE_XMX_DPAS_FP16 | XE_XMX_DPAS_BF16 | XE_XMX_DPAS_INT8,
                ccs_engines: if device_id == 0x56a5 || device_id == 0x56b1 { 2 } else { 4 },
                bcs_engines: 2,
                max_simd_width: 16,
                va_bits: XE_VA_BITS_48,
                supports_split_copy_over_16g: 1,
                supports_xelink_p2p: 0,
                _pad: [0; 2],
            },
            // Xe-HPC Ponte Vecchio (Max 1100 / 1550)
            0x0bd0..=0x0bdf => Self {
                xmx_flags: XE_XMX_DPAS_FP16 | XE_XMX_DPAS_BF16 | XE_XMX_DPAS_INT8 | XE_XMX_DPAS_TF32,
                ccs_engines: if device_id == 0x0bd5 || device_id == 0x0bd9 { 8 } else { 4 },
                bcs_engines: if device_id == 0x0bd5 || device_id == 0x0bd9 { 8 } else { 4 },
                max_simd_width: 32,
                va_bits: XE_VA_BITS_57,
                supports_split_copy_over_16g: 1,
                supports_xelink_p2p: 1,
                _pad: [0; 2],
            },
            // Xe2-HPG Battlemage (B570 / B580 / Pro B60 / Pro B70)
            0xe202..=0xe223 => Self {
                xmx_flags: XE_XMX_DPAS_FP16
                    | XE_XMX_DPAS_BF16
                    | XE_XMX_DPAS_INT8
                    | XE_XMX_DPAS_TF32,
                ccs_engines: 4,
                bcs_engines: 2,
                max_simd_width: 32,
                va_bits: XE_VA_BITS_48,
                supports_split_copy_over_16g: 1,
                supports_xelink_p2p: 0,
                _pad: [0; 2],
            },
            // Xe3 Celestial (Xe3-HPG)
            0xb080..=0xb0bf | 0xe300..=0xe37f => Self {
                xmx_flags: XE_XMX_DPAS_FP16
                    | XE_XMX_DPAS_BF16
                    | XE_XMX_DPAS_INT8
                    | XE_XMX_DPAS_TF32
                    | XE_XMX_DPAS_FP8,
                ccs_engines: 4,
                bcs_engines: 2,
                max_simd_width: 32,
                va_bits: XE_VA_BITS_48,
                supports_split_copy_over_16g: 1,
                supports_xelink_p2p: 0,
                _pad: [0; 2],
            },
            // Xe3P (D270 / Server / Pro)
            _ => Self {
                xmx_flags: XE_XMX_DPAS_FP16
                    | XE_XMX_DPAS_BF16
                    | XE_XMX_DPAS_INT8
                    | XE_XMX_DPAS_TF32
                    | XE_XMX_DPAS_FP8
                    | XE_XMX_DPAS_FP4,
                ccs_engines: if device_id == 0xe3c0 { 8 } else { 4 },
                bcs_engines: if device_id == 0xe3c0 { 8 } else { 4 },
                max_simd_width: 32,
                va_bits: XE_VA_BITS_57,
                supports_split_copy_over_16g: 1,
                supports_xelink_p2p: 1,
                _pad: [0; 2],
            },
        }
    }
}

/// Hardware capability descriptor for Intel Xe compute architectures (`#[repr(C)]`, 24 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XeDeviceCapabilities {
    pub arch: XeArchGen,
    pub memory_kind: XeMemoryKind,
    pub va_bits: u8,
    pub max_page_shift: u8,
    pub simd_width: u8,
    pub has_xmx: u8,
    pub full_rate_fp64: u8,
    pub num_tiles: u8,
    pub ccs_engines: u8,
    pub bcs_engines: u8,
    pub _pad: [u8; 2],
    pub vram_gib: u32,
    pub topology: XeTileTopology,
}

const _: () = assert!(core::mem::size_of::<XeDeviceCapabilities>() == 24);

impl XeDeviceCapabilities {
    #[inline]
    pub const fn max_page_size_bytes(&self) -> u64 {
        let shift = if self.max_page_shift <= 30 {
            self.max_page_shift as u32
        } else {
            XE_PAGE_SHIFT_2M
        };
        1u64 << shift
    }

    #[inline]
    pub const fn supports_57bit_va(&self) -> bool {
        self.va_bits >= XE_VA_BITS_57
    }

    #[inline]
    pub const fn supports_1g_pages(&self) -> bool {
        self.max_page_shift >= XE_PAGE_SHIFT_1G as u8
    }

    #[inline]
    pub const fn total_eus(&self) -> u32 {
        (self.topology.num_tiles as u32)
            * (self.topology.slices_per_tile as u32)
            * (self.topology.subslices_per_slice as u32)
            * (self.topology.eus_per_subslice as u32)
    }

    /// Xe-HPC Ponte Vecchio / Data Center GPU Max 1550 (`0x0BD5`, 128 GiB HBM2e, 2 tiles, 57-bit VA).
    pub const fn xe_hpc_max_1550() -> Self {
        Self {
            arch: XeArchGen::XeHpc,
            memory_kind: XeMemoryKind::Hbm2e,
            va_bits: XE_VA_BITS_57,
            max_page_shift: XE_PAGE_SHIFT_1G as u8,
            simd_width: 32,
            has_xmx: 1,
            full_rate_fp64: 1,
            num_tiles: 2,
            ccs_engines: 8,
            bcs_engines: 8,
            _pad: [0; 2],
            vram_gib: 128,
            topology: XeTileTopology {
                num_tiles: 2,
                slices_per_tile: 4,
                subslices_per_slice: 8,
                eus_per_subslice: 8,
                threads_per_eu: 8,
                supports_p2p_xelink: 1,
                _pad: [0; 2],
            },
        }
    }

    /// Xe-HPC Ponte Vecchio / Data Center GPU Max 1100 (`0x0BD6`, 48 GiB HBM2e, 1 tile, 57-bit VA).
    pub const fn xe_hpc_max_1100() -> Self {
        Self {
            arch: XeArchGen::XeHpc,
            memory_kind: XeMemoryKind::Hbm2e,
            va_bits: XE_VA_BITS_57,
            max_page_shift: XE_PAGE_SHIFT_1G as u8,
            simd_width: 32,
            has_xmx: 1,
            full_rate_fp64: 1,
            num_tiles: 1,
            ccs_engines: 4,
            bcs_engines: 4,
            _pad: [0; 2],
            vram_gib: 48,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 4,
                subslices_per_slice: 7,
                eus_per_subslice: 8,
                threads_per_eu: 8,
                supports_p2p_xelink: 1,
                _pad: [0; 2],
            },
        }
    }

    /// Data Center GPU Flex 170 (`0x56C0`, 16 GiB GDDR6, 48-bit VA).
    pub const fn xe_flex_170() -> Self {
        Self {
            arch: XeArchGen::XeFlex,
            memory_kind: XeMemoryKind::Gddr6,
            va_bits: XE_VA_BITS_48,
            max_page_shift: XE_PAGE_SHIFT_2M as u8,
            simd_width: 16,
            has_xmx: 1,
            full_rate_fp64: 0,
            num_tiles: 1,
            ccs_engines: 4,
            bcs_engines: 2,
            _pad: [0; 2],
            vram_gib: 16,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 8,
                subslices_per_slice: 4,
                eus_per_subslice: 16,
                threads_per_eu: 8,
                supports_p2p_xelink: 0,
                _pad: [0; 2],
            },
        }
    }

    /// Data Center GPU Flex 140 (`0x56C1`, 12 GiB GDDR6, 48-bit VA).
    pub const fn xe_flex_140() -> Self {
        Self {
            arch: XeArchGen::XeFlex,
            memory_kind: XeMemoryKind::Gddr6,
            va_bits: XE_VA_BITS_48,
            max_page_shift: XE_PAGE_SHIFT_2M as u8,
            simd_width: 16,
            has_xmx: 1,
            full_rate_fp64: 0,
            num_tiles: 1,
            ccs_engines: 2,
            bcs_engines: 2,
            _pad: [0; 2],
            vram_gib: 12,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 4,
                subslices_per_slice: 4,
                eus_per_subslice: 16,
                threads_per_eu: 8,
                supports_p2p_xelink: 0,
                _pad: [0; 2],
            },
        }
    }

    /// Xe-HPG Alchemist Arc A770 (`0x56A0`, 16 GiB GDDR6, 48-bit VA).
    pub const fn xe_hpg_alchemist_a770() -> Self {
        Self {
            arch: XeArchGen::XeHpgAlchemist,
            memory_kind: XeMemoryKind::Gddr6,
            va_bits: XE_VA_BITS_48,
            max_page_shift: XE_PAGE_SHIFT_2M as u8,
            simd_width: 16,
            has_xmx: 1,
            full_rate_fp64: 0,
            num_tiles: 1,
            ccs_engines: 4,
            bcs_engines: 2,
            _pad: [0; 2],
            vram_gib: 16,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 8,
                subslices_per_slice: 4,
                eus_per_subslice: 16,
                threads_per_eu: 8,
                supports_p2p_xelink: 0,
                _pad: [0; 2],
            },
        }
    }

    /// Xe-HPG Alchemist Arc A750 (`0x56A1`, 8 GiB GDDR6, 48-bit VA).
    pub const fn xe_hpg_alchemist_a750() -> Self {
        Self {
            arch: XeArchGen::XeHpgAlchemist,
            memory_kind: XeMemoryKind::Gddr6,
            va_bits: XE_VA_BITS_48,
            max_page_shift: XE_PAGE_SHIFT_2M as u8,
            simd_width: 16,
            has_xmx: 1,
            full_rate_fp64: 0,
            num_tiles: 1,
            ccs_engines: 4,
            bcs_engines: 2,
            _pad: [0; 2],
            vram_gib: 8,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 7,
                subslices_per_slice: 4,
                eus_per_subslice: 16,
                threads_per_eu: 8,
                supports_p2p_xelink: 0,
                _pad: [0; 2],
            },
        }
    }

    /// Xe-HPG Alchemist Arc Pro A60 (`0x56B1`, 6 GiB GDDR6, 48-bit VA).
    pub const fn xe_hpg_alchemist_pro_a60() -> Self {
        Self {
            arch: XeArchGen::XeHpgAlchemist,
            memory_kind: XeMemoryKind::Gddr6,
            va_bits: XE_VA_BITS_48,
            max_page_shift: XE_PAGE_SHIFT_2M as u8,
            simd_width: 16,
            has_xmx: 1,
            full_rate_fp64: 0,
            num_tiles: 1,
            ccs_engines: 2,
            bcs_engines: 2,
            _pad: [0; 2],
            vram_gib: 6,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 4,
                subslices_per_slice: 4,
                eus_per_subslice: 16,
                threads_per_eu: 8,
                supports_p2p_xelink: 0,
                _pad: [0; 2],
            },
        }
    }

    /// Xe2 Battlemage Pro B70 (`0xE212`, 32 GiB GDDR6, 48-bit VA).
    pub const fn xe2_battlemage_pro_b70() -> Self {
        Self {
            arch: XeArchGen::Xe2Battlemage,
            memory_kind: XeMemoryKind::Gddr6,
            va_bits: XE_VA_BITS_48,
            max_page_shift: XE_PAGE_SHIFT_2M as u8,
            simd_width: 16,
            has_xmx: 1,
            full_rate_fp64: 0,
            num_tiles: 1,
            ccs_engines: 4,
            bcs_engines: 2,
            _pad: [0; 2],
            vram_gib: 32,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 8,
                subslices_per_slice: 4,
                eus_per_subslice: 8,
                threads_per_eu: 8,
                supports_p2p_xelink: 0,
                _pad: [0; 2],
            },
        }
    }

    /// Xe3 Celestial discrete (`0xE310`, 24 GiB GDDR7, 48-bit VA).
    pub const fn xe3_celestial_24g() -> Self {
        Self {
            arch: XeArchGen::Xe3Celestial,
            memory_kind: XeMemoryKind::Gddr7,
            va_bits: XE_VA_BITS_48,
            max_page_shift: XE_PAGE_SHIFT_2M as u8,
            simd_width: 32,
            has_xmx: 1,
            full_rate_fp64: 0,
            num_tiles: 1,
            ccs_engines: 4,
            bcs_engines: 2,
            _pad: [0; 2],
            vram_gib: 24,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 8,
                subslices_per_slice: 4,
                eus_per_subslice: 8,
                threads_per_eu: 8,
                supports_p2p_xelink: 0,
                _pad: [0; 2],
            },
        }
    }

    /// Xe3P D270 "Crescent Island" (`0xD271`, 480 GiB LPDDR5X, 57-bit VA, full-rate FP64).
    pub const fn xe3p_d270_480g() -> Self {
        Self {
            arch: XeArchGen::Xe3p,
            memory_kind: XeMemoryKind::Lpddr5x,
            va_bits: XE_VA_BITS_57,
            max_page_shift: XE_PAGE_SHIFT_1G as u8,
            simd_width: 32,
            has_xmx: 1,
            full_rate_fp64: 1,
            num_tiles: 1,
            ccs_engines: 4,
            bcs_engines: 2,
            _pad: [0; 2],
            vram_gib: 480,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 12,
                subslices_per_slice: 8,
                eus_per_subslice: 8,
                threads_per_eu: 8,
                supports_p2p_xelink: 1,
                _pad: [0; 2],
            },
        }
    }

    /// Xe3P Server (`0xE3C0`, 288 GiB HBM3e, 2 tiles, 57-bit VA, full-rate FP64).
    pub const fn xe3p_server_288g() -> Self {
        Self {
            arch: XeArchGen::Xe3p,
            memory_kind: XeMemoryKind::Hbm3e,
            va_bits: XE_VA_BITS_57,
            max_page_shift: XE_PAGE_SHIFT_1G as u8,
            simd_width: 32,
            has_xmx: 1,
            full_rate_fp64: 1,
            num_tiles: 2,
            ccs_engines: 8,
            bcs_engines: 8,
            _pad: [0; 2],
            vram_gib: 288,
            topology: XeTileTopology {
                num_tiles: 2,
                slices_per_tile: 8,
                subslices_per_slice: 8,
                eus_per_subslice: 8,
                threads_per_eu: 8,
                supports_p2p_xelink: 1,
                _pad: [0; 2],
            },
        }
    }

    /// Xe3P Pro Workstation (`0xE3D0`, 64 GiB LPDDR5X/GDDR7, 57-bit VA, full-rate FP64).
    pub const fn xe3p_pro_64g() -> Self {
        Self {
            arch: XeArchGen::Xe3p,
            memory_kind: XeMemoryKind::Lpddr5x,
            va_bits: XE_VA_BITS_57,
            max_page_shift: XE_PAGE_SHIFT_1G as u8,
            simd_width: 32,
            has_xmx: 1,
            full_rate_fp64: 1,
            num_tiles: 1,
            ccs_engines: 4,
            bcs_engines: 4,
            _pad: [0; 2],
            vram_gib: 64,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 10,
                subslices_per_slice: 4,
                eus_per_subslice: 8,
                threads_per_eu: 8,
                supports_p2p_xelink: 1,
                _pad: [0; 2],
            },
        }
    }

    /// Xe-LP Iris Xe (`0x9A49`, Tiger Lake integrated, 48-bit VA, SIMD16, 96 EUs, no XMX).
    pub const fn xe_lp_iris_xe() -> Self {
        Self {
            arch: XeArchGen::XeLp,
            memory_kind: XeMemoryKind::Lpddr5x,
            va_bits: XE_VA_BITS_48,
            max_page_shift: XE_PAGE_SHIFT_2M as u8,
            simd_width: 16,
            has_xmx: 0,
            full_rate_fp64: 0,
            num_tiles: 1,
            ccs_engines: 1,
            bcs_engines: 1,
            _pad: [0; 2],
            vram_gib: 4,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 1,
                subslices_per_slice: 6,
                eus_per_subslice: 16,
                threads_per_eu: 7,
                supports_p2p_xelink: 0,
                _pad: [0; 2],
            },
        }
    }

    /// Xe-HPG Alchemist Arc A380 (`0x56A5`, 6 GiB GDDR6, 48-bit VA, 8 Xe-cores / 128 EUs).
    pub const fn xe_hpg_alchemist_a380() -> Self {
        Self {
            arch: XeArchGen::XeHpgAlchemist,
            memory_kind: XeMemoryKind::Gddr6,
            va_bits: XE_VA_BITS_48,
            max_page_shift: XE_PAGE_SHIFT_2M as u8,
            simd_width: 16,
            has_xmx: 1,
            full_rate_fp64: 0,
            num_tiles: 1,
            ccs_engines: 2,
            bcs_engines: 2,
            _pad: [0; 2],
            vram_gib: 6,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 2,
                subslices_per_slice: 4,
                eus_per_subslice: 16,
                threads_per_eu: 8,
                supports_p2p_xelink: 0,
                _pad: [0; 2],
            },
        }
    }

    /// Xe-HPG Alchemist Arc A580 (`0x56A2`, 8 GiB GDDR6, 48-bit VA, 24 Xe-cores / 384 EUs).
    pub const fn xe_hpg_alchemist_a580() -> Self {
        Self {
            arch: XeArchGen::XeHpgAlchemist,
            memory_kind: XeMemoryKind::Gddr6,
            va_bits: XE_VA_BITS_48,
            max_page_shift: XE_PAGE_SHIFT_2M as u8,
            simd_width: 16,
            has_xmx: 1,
            full_rate_fp64: 0,
            num_tiles: 1,
            ccs_engines: 4,
            bcs_engines: 2,
            _pad: [0; 2],
            vram_gib: 8,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 6,
                subslices_per_slice: 4,
                eus_per_subslice: 16,
                threads_per_eu: 8,
                supports_p2p_xelink: 0,
                _pad: [0; 2],
            },
        }
    }

    /// Xe2 Battlemage Arc B570 (`0xE20C`, 10 GiB GDDR6, 48-bit VA, 18 Xe2-cores).
    pub const fn xe2_battlemage_b570() -> Self {
        Self {
            arch: XeArchGen::Xe2Battlemage,
            memory_kind: XeMemoryKind::Gddr6,
            va_bits: XE_VA_BITS_48,
            max_page_shift: XE_PAGE_SHIFT_2M as u8,
            simd_width: 16,
            has_xmx: 1,
            full_rate_fp64: 0,
            num_tiles: 1,
            ccs_engines: 4,
            bcs_engines: 2,
            _pad: [0; 2],
            vram_gib: 10,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 5,
                subslices_per_slice: 4,
                eus_per_subslice: 8,
                threads_per_eu: 8,
                supports_p2p_xelink: 0,
                _pad: [0; 2],
            },
        }
    }

    /// Xe2 Battlemage Arc B580 (`0xE20B`, 12 GiB GDDR6, 48-bit VA, 20 Xe2-cores).
    pub const fn xe2_battlemage_b580() -> Self {
        Self {
            arch: XeArchGen::Xe2Battlemage,
            memory_kind: XeMemoryKind::Gddr6,
            va_bits: XE_VA_BITS_48,
            max_page_shift: XE_PAGE_SHIFT_2M as u8,
            simd_width: 16,
            has_xmx: 1,
            full_rate_fp64: 0,
            num_tiles: 1,
            ccs_engines: 4,
            bcs_engines: 2,
            _pad: [0; 2],
            vram_gib: 12,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 5,
                subslices_per_slice: 4,
                eus_per_subslice: 8,
                threads_per_eu: 8,
                supports_p2p_xelink: 0,
                _pad: [0; 2],
            },
        }
    }

    /// Xe2 Battlemage Arc Pro B60 (`0xE211`, 24 GiB GDDR6, 48-bit VA, 20 Xe2-cores).
    pub const fn xe2_battlemage_pro_b60() -> Self {
        Self {
            arch: XeArchGen::Xe2Battlemage,
            memory_kind: XeMemoryKind::Gddr6,
            va_bits: XE_VA_BITS_48,
            max_page_shift: XE_PAGE_SHIFT_2M as u8,
            simd_width: 16,
            has_xmx: 1,
            full_rate_fp64: 0,
            num_tiles: 1,
            ccs_engines: 4,
            bcs_engines: 2,
            _pad: [0; 2],
            vram_gib: 24,
            topology: XeTileTopology {
                num_tiles: 1,
                slices_per_tile: 5,
                subslices_per_slice: 4,
                eus_per_subslice: 8,
                threads_per_eu: 8,
                supports_p2p_xelink: 0,
                _pad: [0; 2],
            },
        }
    }

    /// Classify an Intel PCI device ID into its freestanding hardware capability profile.
    pub const fn from_pci_device_id(device_id: u16) -> Self {
        match device_id {
            0x9a40..=0x9a78 | 0x4680..=0x46d4 | 0xa780..=0xa7ab => Self::xe_lp_iris_xe(),
            0x0bd5 | 0x0bd9 => Self::xe_hpc_max_1550(),
            0x0bd0..=0x0bdf => Self::xe_hpc_max_1100(),
            0x56c0 => Self::xe_flex_170(),
            0x56c1..=0x56c2 => Self::xe_flex_140(),
            0x56a0 => Self::xe_hpg_alchemist_a770(),
            0x56a2 => Self::xe_hpg_alchemist_a580(),
            0x56a5 => Self::xe_hpg_alchemist_a380(),
            0x56a1..=0x56af => Self::xe_hpg_alchemist_a750(),
            0x5690..=0x56bf => Self::xe_hpg_alchemist_pro_a60(),
            0xe20b => Self::xe2_battlemage_b580(),
            0xe20c => Self::xe2_battlemage_b570(),
            0xe211 => Self::xe2_battlemage_pro_b60(),
            0xe202..=0xe223 => Self::xe2_battlemage_pro_b70(),
            0xb080..=0xb0bf | 0xe300..=0xe37f => Self::xe3_celestial_24g(),
            0xd270..=0xd27f | 0xe380..=0xe3bf => Self::xe3p_d270_480g(),
            0xe3d0..=0xe3df => Self::xe3p_pro_64g(),
            0xd280..=0xd29f | 0xe3c0..=0xe3ff => Self::xe3p_server_288g(),
            _ => Self::xe2_battlemage_pro_b70(),
        }
    }
}

/// 52-bit physical address mask (4 PiB, covers 160 GiB / 480 GiB D270 VRAM).
pub const XE_PHYS_ADDR_MASK: u64 = 0x000f_ffff_ffff_f000;

/// PPGTT / PDE common flags (Intel Xe2 / Xe3P).
pub const XE_PTE_PRESENT: u64 = 1 << 0;
pub const XE_PTE_WRITABLE: u64 = 1 << 1;
pub const XE_PTE_PAT0: u64 = 1 << 3;
pub const XE_PTE_PAT1: u64 = 1 << 4;
pub const XE_PTE_PS_64K: u64 = 1 << 6;
pub const XE_PTE_PS_LARGE: u64 = 1 << 7;
pub const XE_PTE_LM: u64 = 1 << 11;
pub const XE_PTE_PAT2_LARGE: u64 = 1 << 12;
pub const XE_PTE_PAT3: u64 = 1 << 62;
pub const XE_PTE_PAT4: u64 = 1 << 63;

/// GGTT PTE flags.
pub const XE_GGTT_PTE_PRESENT: u64 = 1 << 0;
pub const XE_GGTT_PTE_LM: u64 = 1 << 1;

/// 5-level PPGTT index decomposition for 48-bit (4-level) and 57-bit (5-level) VAs.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PpgttIndices {
    /// PML5 index: VA bits [56:48] (0 for 48-bit VA).
    pub pml5: u16,
    /// PML4 index: VA bits [47:39].
    pub pml4: u16,
    /// PDP index: VA bits [38:30] (1 GiB leaf level).
    pub pdp: u16,
    /// PD index: VA bits [29:21] (2 MiB leaf level).
    pub pd: u16,
    /// PT index: VA bits [20:12] (4 KiB / 64 KiB leaf level).
    pub pt: u16,
    pub _pad: u16,
}

const _: () = assert!(core::mem::size_of::<PpgttIndices>() == 12);

impl PpgttIndices {
    /// Decompose a 57-bit VA (`0..128 PiB`) into 5-level PPGTT indices.
    #[inline]
    pub const fn from_va_57(va: u64) -> Self {
        Self {
            pml5: ((va >> 48) & 0x1ff) as u16,
            pml4: ((va >> 39) & 0x1ff) as u16,
            pdp: ((va >> 30) & 0x1ff) as u16,
            pd: ((va >> 21) & 0x1ff) as u16,
            pt: ((va >> 12) & 0x1ff) as u16,
            _pad: 0,
        }
    }

    /// Decompose a 48-bit VA (`0..256 TiB`) into 4-level PPGTT indices (`pml5 == 0`).
    #[inline]
    pub const fn from_va_48(va: u64) -> Self {
        Self {
            pml5: 0,
            pml4: ((va >> 39) & 0x1ff) as u16,
            pdp: ((va >> 30) & 0x1ff) as u16,
            pd: ((va >> 21) & 0x1ff) as u16,
            pt: ((va >> 12) & 0x1ff) as u16,
            _pad: 0,
        }
    }

    /// Decompose a VA using either 5-level (57-bit) or 4-level (48-bit) paging.
    #[inline]
    pub const fn from_va(va: u64, va_bits: u8) -> Self {
        if va_bits >= XE_VA_BITS_57 {
            Self::from_va_57(va)
        } else {
            Self::from_va_48(va)
        }
    }
}

/// Extract the 4 KiB page index into GGTT (4 GiB aperture -> 20-bit index).
#[inline]
pub const fn xe_ggtt_index(ggtt_va: u64) -> u64 {
    (ggtt_va >> XE_PAGE_SHIFT_4K) & 0x000f_ffff
}

/// Encode a 64-bit GGTT PTE for Xe2/Xe3P (4 KiB page).
#[inline]
pub const fn xe_encode_ggtt_pte(phys_addr: u64, is_lmem: bool, pat_index: u8) -> u64 {
    let mut pte = (phys_addr & XE_PHYS_ADDR_MASK) | XE_GGTT_PTE_PRESENT;
    if is_lmem {
        pte |= XE_GGTT_PTE_LM;
    }
    // GGTT PAT index bits live in [53:52] / [3:2] depending on stepping; keep [56:52] clean for 5-bit PAT.
    pte |= ((pat_index as u64) & 0x1f) << 52;
    pte
}

/// Encode a PPGTT leaf PTE for 4 KiB (`12`), 64 KiB (`16`), 2 MiB (`21`), or 1 GiB (`30`) pages.
///
/// Returns `0` (non-present) if `page_size_shift` is unsupported (panic-free).
#[inline]
pub const fn xe_encode_pte(
    phys_addr: u64,
    is_lmem: bool,
    pat_index: u8,
    page_size_shift: u32,
    writable: bool,
) -> u64 {
    let is_large = match page_size_shift {
        XE_PAGE_SHIFT_4K | XE_PAGE_SHIFT_64K => false,
        XE_PAGE_SHIFT_2M | XE_PAGE_SHIFT_1G => true,
        _ => return 0,
    };

    let page_align_mask = !((1u64 << page_size_shift) - 1) & XE_PHYS_ADDR_MASK;
    let mut pte = (phys_addr & page_align_mask) | XE_PTE_PRESENT;

    if writable {
        pte |= XE_PTE_WRITABLE;
    }
    if is_lmem {
        pte |= XE_PTE_LM;
    }
    if page_size_shift == XE_PAGE_SHIFT_64K {
        pte |= XE_PTE_PS_64K;
    }
    if is_large {
        pte |= XE_PTE_PS_LARGE;
    }

    // 5-bit Xe2/Xe3P PAT index encoding:
    // PAT[0] -> bit 3, PAT[1] -> bit 4, PAT[2] -> bit 7 (4K/64K) or bit 12 (2M/1G),
    // PAT[3] -> bit 62, PAT[4] -> bit 63.
    let pat = pat_index & 0x1f;
    if (pat & 0x01) != 0 {
        pte |= XE_PTE_PAT0;
    }
    if (pat & 0x02) != 0 {
        pte |= XE_PTE_PAT1;
    }
    if (pat & 0x04) != 0 {
        pte |= if is_large { XE_PTE_PAT2_LARGE } else { XE_PTE_PS_LARGE };
    }
    if (pat & 0x08) != 0 {
        pte |= XE_PTE_PAT3;
    }
    if (pat & 0x10) != 0 {
        pte |= XE_PTE_PAT4;
    }

    pte
}

/// Encode an intermediate PPGTT PDE (PML5E / PML4E / PDPE / PDE) pointing to `next_table_pa`.
#[inline]
pub const fn xe_encode_pde(next_table_pa: u64, is_lmem: bool) -> u64 {
    let mut pde = (next_table_pa & XE_PHYS_ADDR_MASK) | XE_PTE_PRESENT | XE_PTE_WRITABLE;
    if is_lmem {
        pde |= XE_PTE_LM;
    }
    pde
}

/// Decoded PPGTT leaf PTE fields (exact inverse of [`xe_encode_pte`]).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XeDecodedPte {
    pub phys_addr: u64,
    pub pat_index: u8,
    pub present: bool,
    pub writable: bool,
    pub is_lmem: bool,
    pub is_64k: bool,
    pub is_large: bool,
}

/// Decode a 64-bit PPGTT leaf PTE for the given `page_size_shift` (`12`, `16`, `21`, or `30`).
#[inline]
pub const fn xe_decode_pte(pte: u64, page_size_shift: u32) -> XeDecodedPte {
    let is_large = matches!(page_size_shift, XE_PAGE_SHIFT_2M | XE_PAGE_SHIFT_1G);
    let page_align_mask = if page_size_shift <= 30 {
        !((1u64 << page_size_shift) - 1) & XE_PHYS_ADDR_MASK
    } else {
        0
    };
    let mut pat = 0u8;
    if (pte & XE_PTE_PAT0) != 0 {
        pat |= 1 << 0;
    }
    if (pte & XE_PTE_PAT1) != 0 {
        pat |= 1 << 1;
    }
    if is_large {
        if (pte & XE_PTE_PAT2_LARGE) != 0 {
            pat |= 1 << 2;
        }
    } else if (pte & XE_PTE_PS_LARGE) != 0 {
        pat |= 1 << 2;
    }
    if (pte & XE_PTE_PAT3) != 0 {
        pat |= 1 << 3;
    }
    if (pte & XE_PTE_PAT4) != 0 {
        pat |= 1 << 4;
    }
    XeDecodedPte {
        phys_addr: pte & page_align_mask,
        pat_index: pat,
        present: (pte & XE_PTE_PRESENT) != 0,
        writable: (pte & XE_PTE_WRITABLE) != 0,
        is_lmem: (pte & XE_PTE_LM) != 0,
        is_64k: (pte & XE_PTE_PS_64K) != 0,
        is_large: (pte & XE_PTE_PS_LARGE) != 0,
    }
}

/* ==================== CCS & BCS Command Streamer Packets ==================== */

pub const MI_NOOP_DWORDS: usize = 1;
pub const MI_BATCH_BUFFER_END_DWORDS: usize = 1;
pub const MI_FLUSH_DW_DWORDS: usize = 5;
pub const PIPE_CONTROL_DWORDS: usize = 6;
pub const MI_SEMAPHORE_WAIT_DWORDS: usize = 5;
pub const MI_STORE_DATA_IMM_DWORDS: usize = 5;
pub const MI_BATCH_BUFFER_START_DWORDS: usize = 3;
pub const COMPUTE_WALKER_DWORDS: usize = 40;
pub const BCS_MEM_COPY_DWORDS: usize = 10;
pub const BCS_MEM_SET_DWORDS: usize = 7;

pub const XE_CMD_MI_NOOP: u32 = 0x0000_0000;
pub const XE_CMD_MI_BATCH_BUFFER_END: u32 = 0x0a << 23;
pub const XE_CMD_MI_FLUSH_DW_HDR: u32 = (0x26 << 23) | 3;
pub const XE_CMD_PIPE_CONTROL_HDR: u32 = (0x3 << 29) | (0x3 << 27) | (0x2 << 24) | 4;
pub const XE_CMD_MI_SEMAPHORE_WAIT_OP: u32 = 0x1c << 23;
pub const XE_CMD_MI_STORE_DATA_IMM_HDR: u32 = (0x20 << 23) | 3;
pub const XE_CMD_MI_BATCH_BUFFER_START_OP: u32 = 0x31 << 23;
pub const XE_CMD_COMPUTE_WALKER_HDR: u32 = (0x3 << 29) | (0x2 << 27) | (0x2 << 24) | (0x2 << 16) | 38;
pub const XE_CMD_BCS_MEM_COPY_HDR: u32 = (0x2 << 29) | (0x42 << 22) | 8;
pub const XE_CMD_BCS_MEM_SET_HDR: u32 = (0x2 << 29) | (0x5b << 22) | 5;

/// `MI_SEMAPHORE_WAIT` comparison modes.
pub const MI_SEMAPHORE_SAD_GT: u32 = 0;
pub const MI_SEMAPHORE_SAD_GTE: u32 = 1;
pub const MI_SEMAPHORE_SAD_LT: u32 = 2;
pub const MI_SEMAPHORE_SAD_LTE: u32 = 3;
pub const MI_SEMAPHORE_SAD_EQ: u32 = 4;
pub const MI_SEMAPHORE_SAD_NEQ: u32 = 5;

/// Emit a 6-DWORD `PIPE_CONTROL` packet with optional DC flush, CS stall, and
/// 64-bit post-sync immediate write. Returns DWORDs written (`6`) or `0` if `out` is too small.
pub fn xe_emit_pipe_control(
    out: &mut [u32],
    write_va: u64,
    imm_val: u64,
    dc_flush: bool,
    cs_stall: bool,
) -> usize {
    let Some([d0, d1, d2, d3, d4, d5]) = out.first_chunk_mut::<PIPE_CONTROL_DWORDS>() else {
        return 0;
    };
    let mut flags = 0u32;
    if dc_flush {
        flags |= 1u32 << 5; // DC_FLUSH_ENABLE
    }
    if write_va != 0 {
        flags |= 1u32 << 14; // POST_SYNC_OP = WRITE_IMMEDIATE_DATA
    }
    if cs_stall {
        flags |= 1u32 << 20; // CS_STALL
    }
    *d0 = XE_CMD_PIPE_CONTROL_HDR;
    *d1 = flags;
    *d2 = (write_va as u32) & !7u32;
    *d3 = (write_va >> 32) as u32;
    *d4 = imm_val as u32;
    *d5 = (imm_val >> 32) as u32;
    PIPE_CONTROL_DWORDS
}

/// Emit a 5-DWORD Xe2/Xe3P `MI_SEMAPHORE_WAIT` polling on a 64-bit PPGTT semaphore VA.
/// Returns DWORDs written (`5`) or `0` if `out` is too small.
pub fn xe_emit_mi_semaphore_wait(
    out: &mut [u32],
    sem_va: u64,
    cmp_val: u32,
    mode: u32,
) -> usize {
    let Some([d0, d1, d2, d3, d4]) = out.first_chunk_mut::<MI_SEMAPHORE_WAIT_DWORDS>() else {
        return 0;
    };
    // Bit 22: memory-based PPGTT (0=GGTT, 1=PPGTT memory-type), Bit 15: polling mode,
    // Bits [14:12]: compare operation, Bits [7:0]: dword length - 2 = 3.
    *d0 = XE_CMD_MI_SEMAPHORE_WAIT_OP | (1u32 << 22) | (1u32 << 15) | ((mode & 0x7) << 12) | 3;
    *d1 = cmp_val;
    *d2 = (sem_va as u32) & !3u32;
    *d3 = (sem_va >> 32) as u32;
    *d4 = 0;
    MI_SEMAPHORE_WAIT_DWORDS
}

/// Emit a 5-DWORD `MI_STORE_DATA_IMM` writing a 64-bit value to `dst_va`.
/// Returns DWORDs written (`5`) or `0` if `out` is too small.
pub fn xe_emit_mi_store_data_imm(out: &mut [u32], dst_va: u64, val: u64) -> usize {
    let Some([d0, d1, d2, d3, d4]) = out.first_chunk_mut::<MI_STORE_DATA_IMM_DWORDS>() else {
        return 0;
    };
    *d0 = XE_CMD_MI_STORE_DATA_IMM_HDR;
    *d1 = (dst_va as u32) & !3u32;
    *d2 = (dst_va >> 32) as u32;
    *d3 = val as u32;
    *d4 = (val >> 32) as u32;
    MI_STORE_DATA_IMM_DWORDS
}

/// Emit a 3-DWORD `MI_BATCH_BUFFER_START` jumping to a 64-bit PPGTT batch buffer VA.
/// Returns DWORDs written (`3`) or `0` if `out` is too small.
pub fn xe_emit_mi_batch_buffer_start(
    out: &mut [u32],
    batch_va: u64,
    second_level: bool,
) -> usize {
    let Some([d0, d1, d2]) = out.first_chunk_mut::<MI_BATCH_BUFFER_START_DWORDS>() else {
        return 0;
    };
    let level_bit = if second_level { 1u32 << 22 } else { 0 };
    // Bit 8 = Address Space Indicator (1 = PPGTT), length - 2 = 1.
    *d0 = XE_CMD_MI_BATCH_BUFFER_START_OP | level_bit | (1u32 << 8) | 1;
    *d1 = (batch_va as u32) & !3u32;
    *d2 = (batch_va >> 32) as u32;
    MI_BATCH_BUFFER_START_DWORDS
}

/// Xe2 / Xe3P `COMPUTE_WALKER` dispatch specification (`#[repr(C)]`, 96 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XeComputeWalkerSpec {
    /// 64-bit kernel start pointer (64-byte aligned in PPGTT).
    pub kernel_start_va: u64,
    /// 64-bit indirect payload pointer (64-byte aligned in PPGTT).
    pub indirect_data_va: u64,
    /// Optional 64-bit post-sync completion write address (0 to disable).
    pub post_sync_va: u64,
    /// 64-bit immediate value written on post-sync completion.
    pub post_sync_imm: u64,
    /// 32 bytes of inline kernel arguments embedded directly in `COMPUTE_WALKER`.
    pub inline_data: [u32; 8],
    /// Workgroup grid dimensions `[X, Y, Z]`.
    pub group_count: [u32; 3],
    /// Workgroup local thread dimensions `[X, Y, Z]`.
    pub local_size: [u32; 3],
    /// Indirect payload length in bytes.
    pub indirect_data_len: u32,
    /// SIMD width: `16` (SIMD16) or `32` (SIMD32).
    pub simd_size: u8,
    /// Shared Local Memory (SLM) size in KiB (`0`, `1`, `2`, `4`, `8`, `16`, `32`, `64`, `128`).
    pub slm_size_kb: u8,
    /// Number of hardware barriers per thread group (`0..=7`).
    pub barrier_count: u8,
    /// Non-zero to enable inline parameter delivery.
    pub use_inline_data: u8,
}

const _: () = assert!(core::mem::size_of::<XeComputeWalkerSpec>() == 96);

/// Encode SLM size in KiB to Xe2/Xe3P Interface Descriptor SLM field (power-of-two bucket).
#[inline]
const fn encode_slm_kb(slm_kb: u8) -> u32 {
    match slm_kb {
        0 => 0,
        1 => 1,
        2 => 2,
        3..=4 => 3,
        5..=8 => 4,
        9..=16 => 5,
        17..=32 => 6,
        33..=64 => 7,
        _ => 8, // 128 KiB
    }
}

/// Emit the Xe2/Xe3P 40-DWORD `COMPUTE_WALKER` command packet.
/// Returns `40` on success, or `0` if `out.len() < 40`.
pub fn xe_emit_compute_walker(out: &mut [u32], spec: &XeComputeWalkerSpec) -> usize {
    let Some(w) = out.first_chunk_mut::<COMPUTE_WALKER_DWORDS>() else {
        return 0;
    };
    *w = [0u32; COMPUTE_WALKER_DWORDS];

    let is_simd32 = spec.simd_size == 32;
    let simd_code = if is_simd32 { 2u32 } else { 1u32 }; // 1 = SIMD16, 2 = SIMD32
    let simd_shift = if is_simd32 { 5u32 } else { 4u32 };
    let exec_mask = if is_simd32 { 0xffff_ffffu32 } else { 0x0000_ffffu32 };

    let total_local = spec.local_size[0]
        .saturating_mul(spec.local_size[1])
        .saturating_mul(spec.local_size[2]);
    let threads_per_tg = if total_local == 0 {
        1u32
    } else {
        total_local.saturating_add((1u32 << simd_shift) - 1) >> simd_shift
    };

    let mut dw4 = (simd_code << 30) | (1u32 << 29); // SIMD_SIZE | GENERATE_LOCAL_ID
    if spec.indirect_data_len > 0 {
        dw4 |= 1u32 << 4; // INDIRECT_PARAMETER_ENABLE
    }
    if spec.use_inline_data != 0 {
        dw4 |= 1u32 << 5; // EMIT_INLINE_PARAMETER
    }

    w[0] = XE_CMD_COMPUTE_WALKER_HDR;
    w[1] = spec.indirect_data_len & 0x0001_ffff;
    w[2] = (spec.indirect_data_va as u32) & !0x3fu32;
    w[3] = (spec.indirect_data_va >> 32) as u32;
    w[4] = dw4;
    w[5] = exec_mask;
    w[6] = spec.local_size[0];
    w[7] = spec.local_size[1];
    w[8] = spec.local_size[2];
    w[9] = spec.group_count[0];
    w[10] = spec.group_count[1];
    w[11] = spec.group_count[2];

    // Interface Descriptor Data (DW18..DW25)
    w[18] = (spec.kernel_start_va as u32) & !0x3fu32;
    w[19] = (spec.kernel_start_va >> 32) as u32;
    w[21] = threads_per_tg & 0x3ff;
    w[22] = (encode_slm_kb(spec.slm_size_kb) << 16) | (((spec.barrier_count as u32) & 0x7) << 21);

    // Post-Sync Data (DW26..DW31)
    if spec.post_sync_va != 0 {
        w[26] = 1u32; // POST_SYNC_OP = WRITE_IMMEDIATE_DATA
        w[27] = (spec.post_sync_va as u32) & !7u32;
        w[28] = (spec.post_sync_va >> 32) as u32;
        w[29] = spec.post_sync_imm as u32;
        w[30] = (spec.post_sync_imm >> 32) as u32;
    }

    // Inline Data (DW32..DW39, 32 bytes)
    let mut i = 0;
    while i < 8 {
        w[32 + i] = spec.inline_data[i];
        i += 1;
    }

    COMPUTE_WALKER_DWORDS
}

/// XMX / systolic / FP64 compute-walker execution flags (DW4).
pub const XE_CW_XMX_DPAS_ENABLE: u32 = 1 << 6;
pub const XE_CW_FP64_FULL_RATE: u32 = 1 << 7;
pub const XE_CW_SYSTOLIC_BF16_TF32: u32 = 1 << 8;

/// Emit a 40-DWORD `COMPUTE_WALKER` packet with explicit XMX/DPAS/FP64 systolic flags.
/// Returns `40` on success, or `0` if `out.len() < 40`.
pub fn xe_emit_compute_walker_with_flags(
    out: &mut [u32],
    spec: &XeComputeWalkerSpec,
    xmx_flags: u32,
) -> usize {
    let n = xe_emit_compute_walker(out, spec);
    if n == COMPUTE_WALKER_DWORDS {
        if let Some(dw4) = out.get_mut(4) {
            *dw4 |= xmx_flags & (XE_CW_XMX_DPAS_ENABLE | XE_CW_FP64_FULL_RATE | XE_CW_SYSTOLIC_BF16_TF32);
        }
    }
    n
}

/// Write a single 10-DWORD BCS `MEM_COPY` packet into `pkt`.
#[inline]
fn write_bcs_mem_copy_pkt(
    pkt: &mut [u32; BCS_MEM_COPY_DWORDS],
    src_va: u64,
    dst_va: u64,
    width_m1: u32,
    height_m1: u32,
    pitch_m1: u32,
) {
    let matrix_mode = if height_m1 > 0 { 1u32 << 17 } else { 0 };
    pkt[0] = XE_CMD_BCS_MEM_COPY_HDR | matrix_mode;
    pkt[1] = width_m1;
    pkt[2] = height_m1;
    pkt[3] = pitch_m1; // src pitch - 1
    pkt[4] = pitch_m1; // dst pitch - 1
    pkt[5] = src_va as u32;
    pkt[6] = (src_va >> 32) as u32;
    pkt[7] = dst_va as u32;
    pkt[8] = (dst_va >> 32) as u32;
    pkt[9] = 0; // MOCS
}

/// Emit BCS `MEM_COPY` packet(s) supporting full 64-bit / 57-bit VAs for 160-480 GiB VRAM.
///
/// - For `len_bytes <= 256 KiB`: emits one 10-DWORD 1D linear `MEM_COPY`.
/// - For larger 64 KiB-aligned copies (up to 16 GiB per packet): emits one 10-DWORD 2D matrix `MEM_COPY`.
/// - For larger unaligned copies: emits a 2D bulk packet (10 DWORDs) + a 1D tail packet (10 DWORDs),
///   ordering the tail packet **before** the 2D bulk packet on upward-overlapping copies
///   (`dst_va > src_va && dst_va < src_va + len_bytes`) so bulk writes cannot clobber the tail.
/// Returns DWORDs written, or `0` on zero length, overflow (> 16 GiB single op), or short `out`.
pub fn xe_emit_bcs_mem_copy(
    out: &mut [u32],
    src_va: u64,
    dst_va: u64,
    len_bytes: u64,
) -> usize {
    const MAX_1D_BYTES: u64 = 1 << 18; // 256 KiB (18-bit width field)
    const ROW_BYTES: u64 = 1 << 16; // 64 KiB row stride for 2D matrix mode
    const MAX_2D_ROWS: u64 = 1 << 18; // 262,144 rows -> 16 GiB max per 2D packet

    if len_bytes == 0 {
        return 0;
    }

    if len_bytes <= MAX_1D_BYTES {
        let Some(pkt) = out.first_chunk_mut::<BCS_MEM_COPY_DWORDS>() else {
            return 0;
        };
        write_bcs_mem_copy_pkt(pkt, src_va, dst_va, (len_bytes - 1) as u32, 0, 0);
        return BCS_MEM_COPY_DWORDS;
    }

    let rows = len_bytes >> 16;
    let tail = len_bytes & (ROW_BYTES - 1);
    if rows > MAX_2D_ROWS {
        return 0;
    }

    let bulk_bytes = rows << 16;
    let needed = if tail == 0 {
        BCS_MEM_COPY_DWORDS
    } else {
        BCS_MEM_COPY_DWORDS * 2
    };
    if out.len() < needed {
        return 0;
    }

    if tail == 0 {
        let Some(head_pkt) = out.first_chunk_mut::<BCS_MEM_COPY_DWORDS>() else {
            return 0;
        };
        write_bcs_mem_copy_pkt(
            head_pkt,
            src_va,
            dst_va,
            (ROW_BYTES - 1) as u32,
            (rows - 1) as u32,
            (ROW_BYTES - 1) as u32,
        );
        return BCS_MEM_COPY_DWORDS;
    }

    let overlap_upward = dst_va > src_va && dst_va < src_va.saturating_add(len_bytes);
    let (first, rest) = out.split_at_mut(BCS_MEM_COPY_DWORDS);
    let Some(first_pkt) = first.first_chunk_mut::<BCS_MEM_COPY_DWORDS>() else {
        return 0;
    };
    let Some(second_pkt) = rest.first_chunk_mut::<BCS_MEM_COPY_DWORDS>() else {
        return 0;
    };

    if overlap_upward {
        write_bcs_mem_copy_pkt(
            first_pkt,
            src_va.wrapping_add(bulk_bytes),
            dst_va.wrapping_add(bulk_bytes),
            (tail - 1) as u32,
            0,
            0,
        );
        write_bcs_mem_copy_pkt(
            second_pkt,
            src_va,
            dst_va,
            (ROW_BYTES - 1) as u32,
            (rows - 1) as u32,
            (ROW_BYTES - 1) as u32,
        );
    } else {
        write_bcs_mem_copy_pkt(
            first_pkt,
            src_va,
            dst_va,
            (ROW_BYTES - 1) as u32,
            (rows - 1) as u32,
            (ROW_BYTES - 1) as u32,
        );
        write_bcs_mem_copy_pkt(
            second_pkt,
            src_va.wrapping_add(bulk_bytes),
            dst_va.wrapping_add(bulk_bytes),
            (tail - 1) as u32,
            0,
            0,
        );
    }
    BCS_MEM_COPY_DWORDS * 2
}

/// Emit a 1-DWORD `MI_BATCH_BUFFER_END` terminating a batch buffer.
#[inline]
pub fn xe_emit_mi_batch_buffer_end(out: &mut [u32]) -> usize {
    let Some([d0]) = out.first_chunk_mut::<MI_BATCH_BUFFER_END_DWORDS>() else {
        return 0;
    };
    *d0 = XE_CMD_MI_BATCH_BUFFER_END;
    MI_BATCH_BUFFER_END_DWORDS
}

/// Emit a 5-DWORD `MI_FLUSH_DW` on BCS/VCS engines with optional TLB invalidate and 64-bit post-sync write.
pub fn xe_emit_mi_flush_dw(
    out: &mut [u32],
    write_va: u64,
    imm_val: u64,
    invalidate_tlb: bool,
) -> usize {
    let Some([d0, d1, d2, d3, d4]) = out.first_chunk_mut::<MI_FLUSH_DW_DWORDS>() else {
        return 0;
    };
    let mut hdr = XE_CMD_MI_FLUSH_DW_HDR;
    if write_va != 0 {
        hdr |= 1u32 << 14; // POST_SYNC_OP = WRITE_IMMEDIATE_DATA
        hdr |= 1u32 << 21; // QWORD write
    }
    if invalidate_tlb {
        hdr |= 1u32 << 18; // INVALIDATE_TLB
    }
    *d0 = hdr;
    *d1 = (write_va as u32) & !7u32;
    *d2 = (write_va >> 32) as u32;
    *d3 = imm_val as u32;
    *d4 = (imm_val >> 32) as u32;
    MI_FLUSH_DW_DWORDS
}

/// Emit a 7-DWORD BCS `MEM_SET` (Xe2/Xe3P linear byte fill) packet(s) with 57-bit VA support.
/// Supports up to 16 GiB per call via 2D matrix mode + 1D tail.
pub fn xe_emit_bcs_mem_set(
    out: &mut [u32],
    dst_va: u64,
    len_bytes: u64,
    fill_byte: u8,
) -> usize {
    const MAX_1D_BYTES: u64 = 1 << 18; // 256 KiB
    const ROW_BYTES: u64 = 1 << 16; // 64 KiB
    const MAX_2D_ROWS: u64 = 1 << 18; // 16 GiB

    if len_bytes == 0 {
        return 0;
    }
    let fill_dw = ((fill_byte as u32) << 24)
        | ((fill_byte as u32) << 16)
        | ((fill_byte as u32) << 8)
        | (fill_byte as u32);

    if len_bytes <= MAX_1D_BYTES {
        let Some(pkt) = out.first_chunk_mut::<BCS_MEM_SET_DWORDS>() else {
            return 0;
        };
        pkt[0] = XE_CMD_BCS_MEM_SET_HDR;
        pkt[1] = (len_bytes - 1) as u32;
        pkt[2] = 0; // height - 1
        pkt[3] = 0; // pitch - 1
        pkt[4] = dst_va as u32;
        pkt[5] = (dst_va >> 32) as u32;
        pkt[6] = fill_dw;
        return BCS_MEM_SET_DWORDS;
    }

    let rows = len_bytes >> 16;
    let tail = len_bytes & (ROW_BYTES - 1);
    if rows > MAX_2D_ROWS {
        return 0;
    }
    let needed = if tail == 0 {
        BCS_MEM_SET_DWORDS
    } else {
        BCS_MEM_SET_DWORDS * 2
    };
    if out.len() < needed {
        return 0;
    }
    let Some(head) = out.first_chunk_mut::<BCS_MEM_SET_DWORDS>() else {
        return 0;
    };
    head[0] = XE_CMD_BCS_MEM_SET_HDR | (1u32 << 17); // 2D matrix mode
    head[1] = (ROW_BYTES - 1) as u32;
    head[2] = (rows - 1) as u32;
    head[3] = (ROW_BYTES - 1) as u32;
    head[4] = dst_va as u32;
    head[5] = (dst_va >> 32) as u32;
    head[6] = fill_dw;

    if tail == 0 {
        return BCS_MEM_SET_DWORDS;
    }
    let bulk_bytes = rows << 16;
    let Some(rest) = out.get_mut(BCS_MEM_SET_DWORDS..) else {
        return 0;
    };
    let Some(tail_pkt) = rest.first_chunk_mut::<BCS_MEM_SET_DWORDS>() else {
        return 0;
    };
    let tail_dst = dst_va.wrapping_add(bulk_bytes);
    tail_pkt[0] = XE_CMD_BCS_MEM_SET_HDR;
    tail_pkt[1] = (tail - 1) as u32;
    tail_pkt[2] = 0;
    tail_pkt[3] = 0;
    tail_pkt[4] = tail_dst as u32;
    tail_pkt[5] = (tail_dst >> 32) as u32;
    tail_pkt[6] = fill_dw;
    BCS_MEM_SET_DWORDS * 2
}

/* ==================== GuC CTB Framing & LRC Descriptor ==================== */

pub const GUC_HXG_ORIGIN_HOST: u32 = 0;
pub const GUC_HXG_ORIGIN_GUC: u32 = 1;

pub const GUC_HXG_TYPE_REQUEST: u8 = 0;
pub const GUC_HXG_TYPE_FAST_REQUEST: u8 = 1;
pub const GUC_HXG_TYPE_EVENT: u8 = 2;
pub const GUC_HXG_TYPE_RESPONSE_FAILURE: u8 = 6;
pub const GUC_HXG_TYPE_RESPONSE_SUCCESS: u8 = 7;

pub const XE_ENGINE_CLASS_RCS: u8 = 0;
pub const XE_ENGINE_CLASS_BCS: u8 = 1;
pub const XE_ENGINE_CLASS_VCS: u8 = 2;
pub const XE_ENGINE_CLASS_VECS: u8 = 3;
pub const XE_ENGINE_CLASS_CCS: u8 = 4;

/// GuC v70 CTB + HXG 2-DWORD transport header (`#[repr(C)]`, 8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XeGucCtbHeader {
    /// DW0: `[31:16]` fence_id, `[15:12]` flags/metadata, `[11:0]` len_dwords (1 + payload_len).
    pub dw0: u32,
    /// DW1: `[31]` origin (0=H2G, 1=G2H), `[30:28]` msg_type, `[27:16]` data0, `[15:0]` action.
    pub dw1: u32,
}

const _: () = assert!(core::mem::size_of::<XeGucCtbHeader>() == 8);

impl XeGucCtbHeader {
    #[inline]
    pub const fn new_h2g_request(action: u16, fence_id: u16, payload_dwords: usize) -> Self {
        let len_field = ((payload_dwords + 1) & 0x0fff) as u32;
        Self {
            dw0: ((fence_id as u32) << 16) | len_field,
            dw1: (GUC_HXG_ORIGIN_HOST << 31)
                | ((GUC_HXG_TYPE_REQUEST as u32) << 28)
                | (action as u32),
        }
    }

    #[inline]
    pub const fn new_g2h_response(action: u16, fence_id: u16, payload_dwords: usize) -> Self {
        let len_field = ((payload_dwords + 1) & 0x0fff) as u32;
        Self {
            dw0: ((fence_id as u32) << 16) | len_field,
            dw1: (GUC_HXG_ORIGIN_GUC << 31)
                | ((GUC_HXG_TYPE_RESPONSE_SUCCESS as u32) << 28)
                | (action as u32),
        }
    }

    #[inline]
    pub const fn fence_id(&self) -> u16 {
        (self.dw0 >> 16) as u16
    }

    #[inline]
    pub const fn len_dwords(&self) -> u16 {
        (self.dw0 & 0x0fff) as u16
    }

    #[inline]
    pub const fn action(&self) -> u16 {
        (self.dw1 & 0xffff) as u16
    }

    #[inline]
    pub const fn is_g2h(&self) -> bool {
        (self.dw1 >> 31) != 0
    }

    #[inline]
    pub const fn msg_type(&self) -> u8 {
        ((self.dw1 >> 28) & 0x7) as u8
    }
}

/// Encode a GuC H2G CTB message (2-DWORD `XeGucCtbHeader` + `payload`) into `out`.
/// Returns total DWORDs written (`2 + payload.len()`), or `0` if `out` is too small or `payload` exceeds CTB frame limit.
pub fn xe_guc_ctb_encode_h2g(
    action: u16,
    fence_id: u16,
    payload: &[u32],
    out: &mut [u32],
) -> usize {
    if payload.len() > 0x0ffe {
        return 0;
    }
    let total = 2 + payload.len();
    if out.len() < total {
        return 0;
    }
    let Some(dst_hdr) = out.first_chunk_mut::<2>() else {
        return 0;
    };
    let hdr = XeGucCtbHeader::new_h2g_request(action, fence_id, payload.len());
    dst_hdr[0] = hdr.dw0;
    dst_hdr[1] = hdr.dw1;

    if let Some(dst_payload) = out.get_mut(2..total) {
        for (d, s) in dst_payload.iter_mut().zip(payload.iter()) {
            *d = *s;
        }
    }
    total
}

/// Encode a 64-bit Intel Xe2/Xe3P GuC Logical Ring Context (LRC) descriptor.
///
/// - Bit 0: Valid
/// - Bit 5: 64-bit PPGTT addressing mode (supports 48-bit and 57-bit PPGTT)
/// - Bits `[31:12]`: 4 KiB-aligned GGTT LRCA address
/// - Bits `[47:32]`: 16-bit GuC context ID
/// - Bits `[51:48]`: 4-bit engine class (`XE_ENGINE_CLASS_*`)
#[inline]
pub const fn xe_guc_lrc_desc(lrca_ggtt: u64, ctx_id: u32, engine_class: u8) -> u64 {
    const LRC_VALID: u64 = 1 << 0;
    const LRC_PPGTT_64BIT: u64 = 1 << 5;
    const LRCA_MASK: u64 = 0xffff_f000;

    LRC_VALID
        | LRC_PPGTT_64BIT
        | (lrca_ggtt & LRCA_MASK)
        | (((ctx_id as u64) & 0xffff) << 32)
        | (((engine_class as u64) & 0xf) << 48)
}

/// Encode a 64-bit multi-tile GuC LRC descriptor with explicit `tile_mask` in bits `[59:52]`.
#[inline]
pub const fn xe_guc_lrc_desc_tile(
    lrca_ggtt: u64,
    ctx_id: u32,
    engine_class: u8,
    tile_mask: u8,
) -> u64 {
    xe_guc_lrc_desc(lrca_ggtt, ctx_id, engine_class) | (((tile_mask as u64) & 0xff) << 52)
}

/// Encode a 4-DWORD GuC H2G multi-tile context schedule payload (`[ctx_id, tile_eng, batch_lo, batch_hi]`).
#[inline]
pub const fn xe_guc_multi_tile_sched_payload(
    ctx_id: u32,
    tile_id: u8,
    engine_class: u8,
    batch_va: u64,
) -> [u32; 4] {
    let tile_eng = ((tile_id as u32) & 0xff) | (((engine_class as u32) & 0xf) << 8);
    [ctx_id, tile_eng, (batch_va as u32) & !3u32, (batch_va >> 32) as u32]
}

pub const GUC_ACTION_H2G_SCHED_CONTEXT: u16 = 0x1000;
pub const GUC_ACTION_H2G_REGISTER_CONTEXT: u16 = 0x4502;
pub const GUC_ACTION_H2G_DEREGISTER_CONTEXT: u16 = 0x4503;
pub const GUC_ACTION_H2G_TLB_INVALIDATE: u16 = 0x7000;

/// Encode a GuC G2H CTB response message (2-DWORD header + `payload`) into `out`.
pub fn xe_guc_ctb_encode_g2h(
    action: u16,
    fence_id: u16,
    payload: &[u32],
    out: &mut [u32],
) -> usize {
    if payload.len() > 0x0ffe {
        return 0;
    }
    let total = 2 + payload.len();
    if out.len() < total {
        return 0;
    }
    let Some(dst_hdr) = out.first_chunk_mut::<2>() else {
        return 0;
    };
    let hdr = XeGucCtbHeader::new_g2h_response(action, fence_id, payload.len());
    dst_hdr[0] = hdr.dw0;
    dst_hdr[1] = hdr.dw1;
    if let Some(dst_payload) = out.get_mut(2..total) {
        for (d, s) in dst_payload.iter_mut().zip(payload.iter()) {
            *d = *s;
        }
    }
    total
}

/// Decode a GuC CTB message from `buf`, returning `(header, payload_slice)` on success.
pub fn xe_guc_ctb_decode(buf: &[u32]) -> Option<(XeGucCtbHeader, &[u32])> {
    if buf.len() < 2 {
        return None;
    }
    let hdr = XeGucCtbHeader { dw0: buf[0], dw1: buf[1] };
    let len_dwords = hdr.len_dwords() as usize;
    if len_dwords == 0 {
        return None;
    }
    let payload_len = len_dwords - 1;
    let total = 2usize.checked_add(payload_len)?;
    let payload = buf.get(2..total)?;
    Some((hdr, payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VRAM_160_GIB: u64 = 0x28_0000_0000;
    const VRAM_480_GIB: u64 = 0x78_0000_0000;

    #[test]
    fn struct_sizes_and_repr_c_invariants() {
        assert_eq!(core::mem::size_of::<PpgttIndices>(), 12);
        assert_eq!(core::mem::size_of::<XeComputeWalkerSpec>(), 96);
        assert_eq!(core::mem::size_of::<XeGucCtbHeader>(), 8);
    }

    #[test]
    fn ppgtt_57bit_indices_for_160gib_and_480gib_d270_vram() {
        // 160 GiB = 0x28_0000_0000 -> pdp = 160 (bits [38:30]), pml4 = 0, pml5 = 0.
        let idx_160 = PpgttIndices::from_va_57(VRAM_160_GIB + 0x0020_3000);
        assert_eq!(idx_160.pml5, 0);
        assert_eq!(idx_160.pml4, 0);
        assert_eq!(idx_160.pdp, 160);
        assert_eq!(idx_160.pd, 1);
        assert_eq!(idx_160.pt, 3);

        // 480 GiB = 0x78_0000_0000 -> pdp = 480, pml4 = 0, pml5 = 0.
        let idx_480 = PpgttIndices::from_va_57(VRAM_480_GIB + 0x0040_5000);
        assert_eq!(idx_480.pml5, 0);
        assert_eq!(idx_480.pml4, 0);
        assert_eq!(idx_480.pdp, 480);
        assert_eq!(idx_480.pd, 2);
        assert_eq!(idx_480.pt, 5);

        // High 57-bit VA (near 128 PiB ceiling): pml5 = 511, pml4 = 511, pdp = 511, pd = 511, pt = 511.
        let idx_top = PpgttIndices::from_va(0x01ff_ffff_ffff_f000, XE_VA_BITS_57);
        assert_eq!(idx_top.pml5, 511);
        assert_eq!(idx_top.pml4, 511);
        assert_eq!(idx_top.pdp, 511);
        assert_eq!(idx_top.pd, 511);
        assert_eq!(idx_top.pt, 511);
    }

    #[test]
    fn ppgtt_48bit_indices_mask_pml5_to_zero() {
        let va = (0x155u64 << 48) | VRAM_480_GIB | 0x0020_1000;
        let idx48 = PpgttIndices::from_va(va, XE_VA_BITS_48);
        assert_eq!(idx48.pml5, 0);
        assert_eq!(idx48.pml4, 0);
        assert_eq!(idx48.pdp, 480);
        assert_eq!(idx48.pd, 1);
        assert_eq!(idx48.pt, 1);
    }

    #[test]
    fn ppgtt_pte_encoding_all_page_sizes_4k_64k_2m_1g() {
        // 4 KiB leaf in LMEM, writable, PAT = 0b10101 (21)
        let pte_4k = xe_encode_pte(VRAM_160_GIB + 0x3000, true, 0b10101, XE_PAGE_SHIFT_4K, true);
        assert_eq!(pte_4k & XE_PHYS_ADDR_MASK, VRAM_160_GIB + 0x3000);
        assert_ne!(pte_4k & XE_PTE_PRESENT, 0);
        assert_ne!(pte_4k & XE_PTE_WRITABLE, 0);
        assert_ne!(pte_4k & XE_PTE_LM, 0);
        assert_ne!(pte_4k & XE_PTE_PAT0, 0);
        assert_eq!(pte_4k & XE_PTE_PAT1, 0);
        assert_ne!(pte_4k & XE_PTE_PS_LARGE, 0); // PAT[2] for 4K
        assert_eq!(pte_4k & XE_PTE_PAT3, 0);
        assert_ne!(pte_4k & XE_PTE_PAT4, 0);

        // 64 KiB leaf in LMEM, read-only, PAT = 0b01010 (10)
        let pte_64k = xe_encode_pte(VRAM_160_GIB + 0x1_0000, true, 0b01010, XE_PAGE_SHIFT_64K, false);
        assert_eq!(pte_64k & XE_PHYS_ADDR_MASK, VRAM_160_GIB + 0x1_0000);
        assert_eq!(pte_64k & XE_PTE_WRITABLE, 0);
        assert_ne!(pte_64k & XE_PTE_PS_64K, 0);
        assert_ne!(pte_64k & XE_PTE_PAT1, 0);
        assert_ne!(pte_64k & XE_PTE_PAT3, 0);

        // 2 MiB huge page in 480 GiB D270 VRAM, PAT = 0b00100 (4 -> PAT2_LARGE)
        let pte_2m = xe_encode_pte(VRAM_480_GIB + 0x0020_0000, true, 0b00100, XE_PAGE_SHIFT_2M, true);
        assert_eq!(pte_2m & !((1u64 << 21) - 1) & XE_PHYS_ADDR_MASK, VRAM_480_GIB + 0x0020_0000);
        assert_ne!(pte_2m & XE_PTE_PS_LARGE, 0);
        assert_ne!(pte_2m & XE_PTE_PAT2_LARGE, 0);
        assert_ne!(pte_2m & XE_PTE_LM, 0);

        // 1 GiB huge page in 480 GiB D270 VRAM (masks sub-1G bits cleanly)
        let pte_1g = xe_encode_pte(VRAM_480_GIB + 0x1234, true, 0b11111, XE_PAGE_SHIFT_1G, true);
        assert_eq!(pte_1g & !((1u64 << 30) - 1) & XE_PHYS_ADDR_MASK, VRAM_480_GIB);
        assert_ne!(pte_1g & XE_PTE_PS_LARGE, 0);
        assert_ne!(pte_1g & XE_PTE_PAT2_LARGE, 0);
        assert_ne!(pte_1g & XE_PTE_PAT3, 0);
        assert_ne!(pte_1g & XE_PTE_PAT4, 0);

        // Unsupported shift returns 0 without panicking
        assert_eq!(xe_encode_pte(VRAM_160_GIB, true, 0, 18, true), 0);
    }

    #[test]
    fn ppgtt_pde_and_ggtt_pte_encoding() {
        let pde = xe_encode_pde(VRAM_480_GIB + 0x4000, true);
        assert_eq!(pde & XE_PHYS_ADDR_MASK, VRAM_480_GIB + 0x4000);
        assert_ne!(pde & XE_PTE_PRESENT, 0);
        assert_ne!(pde & XE_PTE_WRITABLE, 0);
        assert_ne!(pde & XE_PTE_LM, 0);

        let sys_pde = xe_encode_pde(0x1_2345_6000, false);
        assert_eq!(sys_pde & XE_PTE_LM, 0);

        assert_eq!(xe_ggtt_index(0x1234_5000), 0x12345);
        let ggtt = xe_encode_ggtt_pte(VRAM_160_GIB + 0x8000, true, 3);
        assert_eq!(ggtt & XE_PHYS_ADDR_MASK, VRAM_160_GIB + 0x8000);
        assert_ne!(ggtt & XE_GGTT_PTE_PRESENT, 0);
        assert_ne!(ggtt & XE_GGTT_PTE_LM, 0);
        assert_eq!((ggtt >> 52) & 0x1f, 3);
    }

    #[test]
    fn pipe_control_emits_6_dwords_with_57bit_va_and_flags() {
        let mut buf = [0u32; 8];
        let va = VRAM_480_GIB + 0x1008;
        let n = xe_emit_pipe_control(&mut buf, va, 0x1122_3344_5566_7788, true, true);
        assert_eq!(n, 6);
        assert_eq!(buf[0], XE_CMD_PIPE_CONTROL_HDR);
        assert_ne!(buf[1] & (1 << 5), 0); // DC_FLUSH
        assert_ne!(buf[1] & (1 << 14), 0); // WRITE_IMM
        assert_ne!(buf[1] & (1 << 20), 0); // CS_STALL
        assert_eq!(buf[2], 0x1008);
        assert_eq!(buf[3], 0x78);
        assert_eq!(buf[4], 0x5566_7788);
        assert_eq!(buf[5], 0x1122_3344);

        let mut short = [0u32; 5];
        assert_eq!(xe_emit_pipe_control(&mut short, va, 1, true, true), 0);
    }

    #[test]
    fn mi_semaphore_wait_and_store_data_imm_encode_64bit_va() {
        let mut sem_buf = [0u32; 5];
        let sem_va = VRAM_480_GIB + 0x2040;
        assert_eq!(
            xe_emit_mi_semaphore_wait(&mut sem_buf, sem_va, 42, MI_SEMAPHORE_SAD_GTE),
            5
        );
        assert_eq!(sem_buf[0] >> 23, 0x1c);
        assert_eq!((sem_buf[0] >> 12) & 0x7, MI_SEMAPHORE_SAD_GTE);
        assert_eq!(sem_buf[1], 42);
        assert_eq!(sem_buf[2], 0x2040);
        assert_eq!(sem_buf[3], 0x78);

        let mut store_buf = [0u32; 5];
        assert_eq!(
            xe_emit_mi_store_data_imm(&mut store_buf, VRAM_160_GIB + 0x80, 0xdead_beef_cafe_babe),
            5
        );
        assert_eq!(store_buf[0], XE_CMD_MI_STORE_DATA_IMM_HDR);
        assert_eq!(store_buf[1], 0x80);
        assert_eq!(store_buf[2], 0x28);
        assert_eq!(store_buf[3], 0xcafe_babe);
        assert_eq!(store_buf[4], 0xdead_beef);

        let mut short = [0u32; 4];
        assert_eq!(xe_emit_mi_semaphore_wait(&mut short, sem_va, 1, MI_SEMAPHORE_SAD_EQ), 0);
        assert_eq!(xe_emit_mi_store_data_imm(&mut short, sem_va, 1), 0);
    }

    #[test]
    fn mi_batch_buffer_start_first_and_second_level() {
        let mut buf = [0u32; 3];
        let batch_va = VRAM_480_GIB + 0x4000;
        assert_eq!(xe_emit_mi_batch_buffer_start(&mut buf, batch_va, false), 3);
        assert_eq!(buf[0] >> 23, 0x31);
        assert_eq!(buf[0] & (1 << 22), 0);
        assert_ne!(buf[0] & (1 << 8), 0); // PPGTT
        assert_eq!(buf[1], 0x4000);
        assert_eq!(buf[2], 0x78);

        assert_eq!(xe_emit_mi_batch_buffer_start(&mut buf, batch_va, true), 3);
        assert_ne!(buf[0] & (1 << 22), 0); // 2nd level
    }

    #[test]
    fn compute_walker_40_dwords_simd16_and_simd32() {
        let spec = XeComputeWalkerSpec {
            kernel_start_va: VRAM_480_GIB + 0x0010_0000,
            indirect_data_va: VRAM_160_GIB + 0x0020_0000,
            post_sync_va: VRAM_480_GIB + 0x0030_0000,
            post_sync_imm: 0xfeed_face_0000_0007,
            inline_data: [1, 2, 3, 4, 5, 6, 7, 8],
            group_count: [64, 8, 2],
            local_size: [16, 16, 1],
            indirect_data_len: 256,
            simd_size: 32,
            slm_size_kb: 64,
            barrier_count: 2,
            use_inline_data: 1,
        };
        let mut out = [0u32; 40];
        assert_eq!(xe_emit_compute_walker(&mut out, &spec), 40);
        assert_eq!(out[0], XE_CMD_COMPUTE_WALKER_HDR);
        assert_eq!(out[1], 256);
        assert_eq!(out[2], 0x0020_0000);
        assert_eq!(out[3], 0x28);
        assert_eq!(out[4] >> 30, 2); // SIMD32
        assert_eq!(out[5], 0xffff_ffff);
        assert_eq!([out[6], out[7], out[8]], [16, 16, 1]);
        assert_eq!([out[9], out[10], out[11]], [64, 8, 2]);
        assert_eq!(out[18], 0x0010_0000);
        assert_eq!(out[19], 0x78);
        assert_eq!(out[21], 8); // 256 / 32 = 8 threads per TG
        assert_eq!((out[22] >> 16) & 0x1f, 7); // 64 KiB SLM bucket
        assert_eq!((out[22] >> 21) & 0x7, 2); // 2 barriers
        assert_eq!(out[26], 1); // post-sync write imm
        assert_eq!(out[28], 0x78);
        assert_eq!(out[29], 0x0000_0007);
        assert_eq!(out[30], 0xfeed_face);
        assert_eq!(&out[32..40], &[1, 2, 3, 4, 5, 6, 7, 8]);

        // SIMD16 check
        let mut spec16 = spec;
        spec16.simd_size = 16;
        assert_eq!(xe_emit_compute_walker(&mut out, &spec16), 40);
        assert_eq!(out[4] >> 30, 1); // SIMD16
        assert_eq!(out[5], 0x0000_ffff);
        assert_eq!(out[21], 16); // 256 / 16 = 16 threads per TG

        let mut short = [0u32; 39];
        assert_eq!(xe_emit_compute_walker(&mut short, &spec), 0);
    }

    #[test]
    fn bcs_mem_copy_1d_and_large_2d_for_d270_vram() {
        // 1D copy (4 KiB) between 160 GiB and 480 GiB VRAM
        let mut buf = [0u32; 20];
        let n1 = xe_emit_bcs_mem_copy(&mut buf, VRAM_160_GIB + 0x1000, VRAM_480_GIB + 0x2000, 4096);
        assert_eq!(n1, 10);
        assert_eq!(buf[0], XE_CMD_BCS_MEM_COPY_HDR);
        assert_eq!(buf[1], 4095);
        assert_eq!(buf[2], 0);
        assert_eq!(buf[5], 0x1000);
        assert_eq!(buf[6], 0x28);
        assert_eq!(buf[7], 0x2000);
        assert_eq!(buf[8], 0x78);

        // Large 1 GiB aligned 2D matrix copy (16384 rows x 64 KiB) in 10 DWORDs
        let one_gib = 1u64 << 30;
        let n2 = xe_emit_bcs_mem_copy(&mut buf, VRAM_160_GIB, VRAM_480_GIB, one_gib);
        assert_eq!(n2, 10);
        assert_ne!(buf[0] & (1 << 17), 0); // matrix mode
        assert_eq!(buf[1], 65535);
        assert_eq!(buf[2], 16383);
        assert_eq!(buf[6], 0x28);
        assert_eq!(buf[8], 0x78);

        // Large unaligned copy (1 MiB + 128 bytes) -> 20 DWORDs (2D bulk + 1D tail)
        let unaligned = (1u64 << 20) + 128;
        let n3 = xe_emit_bcs_mem_copy(&mut buf, VRAM_160_GIB, VRAM_480_GIB, unaligned);
        assert_eq!(n3, 20);
        assert_eq!(buf[11], 127); // tail width - 1
        assert_eq!(buf[15], 1u32 << 20); // src_va + 1 MiB low
        assert_eq!(buf[16], 0x28);
        assert_eq!(buf[17], 1u32 << 20); // dst_va + 1 MiB low
        assert_eq!(buf[18], 0x78);

        // Zero-length and short-buffer guards
        assert_eq!(xe_emit_bcs_mem_copy(&mut buf, VRAM_160_GIB, VRAM_480_GIB, 0), 0);
        let mut short = [0u32; 9];
        assert_eq!(xe_emit_bcs_mem_copy(&mut short, VRAM_160_GIB, VRAM_480_GIB, 4096), 0);
    }

    #[test]
    fn bcs_mem_copy_upward_overlap_emits_tail_before_bulk() {
        let len = (1u64 << 20) + 777; // 1 MiB + 777
        let src = VRAM_480_GIB + 0x10_0000;
        let dst_up = src + 4097;
        let mut buf_up = [0u32; 20];
        assert_eq!(xe_emit_bcs_mem_copy(&mut buf_up, src, dst_up, len), 20);
        // First packet must be 1D tail [1 MiB, 1 MiB + 777)
        assert_eq!(buf_up[0] & (1 << 17), 0);
        assert_eq!(buf_up[1], 776);
        assert_eq!((buf_up[5] as u64) | ((buf_up[6] as u64) << 32), src + (1u64 << 20));
        assert_eq!((buf_up[7] as u64) | ((buf_up[8] as u64) << 32), dst_up + (1u64 << 20));
        // Second packet must be 2D bulk [0, 1 MiB)
        assert_ne!(buf_up[10] & (1 << 17), 0);
        assert_eq!((buf_up[15] as u64) | ((buf_up[16] as u64) << 32), src);
        assert_eq!((buf_up[17] as u64) | ((buf_up[18] as u64) << 32), dst_up);

        // Downward overlap keeps 2D bulk first, 1D tail second
        let dst_dn = src - 4097;
        let mut buf_dn = [0u32; 20];
        assert_eq!(xe_emit_bcs_mem_copy(&mut buf_dn, src, dst_dn, len), 20);
        assert_ne!(buf_dn[0] & (1 << 17), 0);
        assert_eq!(buf_dn[10] & (1 << 17), 0);
        assert_eq!(buf_dn[11], 776);
    }

    #[test]
    fn guc_ctb_h2g_framing_and_lrc_descriptor() {
        let payload = [0xaaaa_1111, 0xbbbb_2222, 0xcccc_3333];
        let mut out = [0u32; 8];
        let n = xe_guc_ctb_encode_h2g(0x4501, 0x1234, &payload, &mut out);
        assert_eq!(n, 5);
        let hdr = XeGucCtbHeader { dw0: out[0], dw1: out[1] };
        assert_eq!(hdr.fence_id(), 0x1234);
        assert_eq!(hdr.len_dwords(), 4); // 1 (HXG dw1) + 3 payload
        assert_eq!(hdr.action(), 0x4501);
        assert!(!hdr.is_g2h());
        assert_eq!(hdr.msg_type(), GUC_HXG_TYPE_REQUEST);
        assert_eq!(&out[2..5], &payload);

        let g2h = XeGucCtbHeader::new_g2h_response(0x4501, 0x1234, 1);
        assert!(g2h.is_g2h());
        assert_eq!(g2h.msg_type(), GUC_HXG_TYPE_RESPONSE_SUCCESS);

        let mut short = [0u32; 4];
        assert_eq!(xe_guc_ctb_encode_h2g(0x4501, 1, &payload, &mut short), 0);

        let lrc_ccs = xe_guc_lrc_desc(0x0012_3000, 0x0042, XE_ENGINE_CLASS_CCS);
        assert_ne!(lrc_ccs & 1, 0); // VALID
        assert_ne!(lrc_ccs & (1 << 5), 0); // 64-bit PPGTT
        assert_eq!(lrc_ccs & 0xffff_f000, 0x0012_3000);
        assert_eq!((lrc_ccs >> 32) & 0xffff, 0x0042);
        assert_eq!((lrc_ccs >> 48) & 0xf, XE_ENGINE_CLASS_CCS as u64);

        let lrc_bcs = xe_guc_lrc_desc(0x0045_6000, 0x0007, XE_ENGINE_CLASS_BCS);
        assert_eq!((lrc_bcs >> 48) & 0xf, XE_ENGINE_CLASS_BCS as u64);
    }

    #[test]
    fn decode_pte_roundtrips_all_page_sizes_and_5bit_pat() {
        for &shift in &[XE_PAGE_SHIFT_4K, XE_PAGE_SHIFT_64K, XE_PAGE_SHIFT_2M, XE_PAGE_SHIFT_1G] {
            for pat in 0u8..=31 {
                let pa = VRAM_480_GIB + (1u64 << shift);
                let pte = xe_encode_pte(pa, true, pat, shift, true);
                let dec = xe_decode_pte(pte, shift);
                assert!(dec.present);
                assert!(dec.writable);
                assert!(dec.is_lmem);
                assert_eq!(dec.pat_index, pat);
                assert_eq!(dec.phys_addr, pa);
                assert_eq!(dec.is_64k, shift == XE_PAGE_SHIFT_64K);
            }
        }
    }

    #[test]
    fn mi_flush_dw_bcs_mem_set_and_batch_end() {
        let mut buf = [0u32; 16];
        assert_eq!(xe_emit_mi_batch_buffer_end(&mut buf), 1);
        assert_eq!(buf[0], XE_CMD_MI_BATCH_BUFFER_END);
        assert_eq!(xe_emit_mi_batch_buffer_end(&mut []), 0);

        let n_flush = xe_emit_mi_flush_dw(&mut buf, VRAM_480_GIB + 0x100, 0xdead_beef_cafe_babe, true);
        assert_eq!(n_flush, MI_FLUSH_DW_DWORDS);
        assert_ne!(buf[0] & (1 << 14), 0);
        assert_ne!(buf[0] & (1 << 18), 0);
        assert_eq!(buf[1], 0x100);
        assert_eq!(buf[2], 0x78);
        assert_eq!(buf[3], 0xcafe_babe);
        assert_eq!(buf[4], 0xdead_beef);

        let n_set1d = xe_emit_bcs_mem_set(&mut buf, VRAM_160_GIB + 64, 4096, 0xA5);
        assert_eq!(n_set1d, BCS_MEM_SET_DWORDS);
        assert_eq!(buf[0], XE_CMD_BCS_MEM_SET_HDR);
        assert_eq!(buf[1], 4095);
        assert_eq!(buf[4], 64);
        assert_eq!(buf[5], 0x28);
        assert_eq!(buf[6], 0xA5A5_A5A5);

        let n_set2d = xe_emit_bcs_mem_set(&mut buf, VRAM_480_GIB, 300 * 1024, 0x5A);
        assert_eq!(n_set2d, BCS_MEM_SET_DWORDS * 2);
        assert_ne!(buf[0] & (1 << 17), 0);
        assert_eq!(buf[6], 0x5A5A_5A5A);
        assert_eq!(buf[7], XE_CMD_BCS_MEM_SET_HDR);
        assert_eq!(buf[8], (44 * 1024) - 1);

        assert_eq!(xe_emit_bcs_mem_set(&mut buf, VRAM_160_GIB, 0, 0), 0);
    }

    #[test]
    fn guc_ctb_encode_decode_h2g_and_g2h() {
        let payload = [0x1111_2222, 0x3333_4444];
        let mut h2g = [0u32; 8];
        let n = xe_guc_ctb_encode_h2g(GUC_ACTION_H2G_SCHED_CONTEXT, 77, &payload, &mut h2g);
        assert_eq!(n, 4);
        let (hdr, dec_p) = xe_guc_ctb_decode(&h2g[..n]).unwrap();
        assert!(!hdr.is_g2h());
        assert_eq!(hdr.action(), GUC_ACTION_H2G_SCHED_CONTEXT);
        assert_eq!(hdr.fence_id(), 77);
        assert_eq!(dec_p, &payload);

        let mut g2h = [0u32; 8];
        let m = xe_guc_ctb_encode_g2h(GUC_ACTION_H2G_SCHED_CONTEXT, 77, &[0], &mut g2h);
        assert_eq!(m, 3);
        let (ghdr, gpay) = xe_guc_ctb_decode(&g2h[..m]).unwrap();
        assert!(ghdr.is_g2h());
        assert_eq!(ghdr.msg_type(), GUC_HXG_TYPE_RESPONSE_SUCCESS);
        assert_eq!(gpay, &[0]);

        assert!(xe_guc_ctb_decode(&[0u32; 1]).is_none());
        assert!(xe_guc_ctb_decode(&[0, 0]).is_none());
    }

    #[test]
    fn device_capabilities_and_tile_topology_cover_all_xe_skus() {
        assert_eq!(core::mem::size_of::<XeTileTopology>(), 8);
        assert_eq!(core::mem::size_of::<XeDeviceCapabilities>(), 24);

        let max1550 = XeDeviceCapabilities::from_pci_device_id(0x0bd5);
        assert_eq!(max1550.arch, XeArchGen::XeHpc);
        assert_eq!(max1550.memory_kind, XeMemoryKind::Hbm2e);
        assert!(max1550.supports_57bit_va());
        assert!(max1550.supports_1g_pages());
        assert_eq!(max1550.max_page_size_bytes(), 1u64 << 30);
        assert_eq!(max1550.num_tiles, 2);
        assert_eq!(max1550.full_rate_fp64, 1);
        assert_eq!(max1550.topology.supports_p2p_xelink, 1);
        assert_eq!(max1550.total_eus(), 512);

        let max1100 = XeDeviceCapabilities::from_pci_device_id(0x0bd6);
        assert_eq!(max1100.arch, XeArchGen::XeHpc);
        assert_eq!(max1100.num_tiles, 1);
        assert_eq!(max1100.vram_gib, 48);

        let flex170 = XeDeviceCapabilities::from_pci_device_id(0x56c0);
        assert_eq!(flex170.arch, XeArchGen::XeFlex);
        assert_eq!(flex170.memory_kind, XeMemoryKind::Gddr6);
        assert!(!flex170.supports_57bit_va());
        assert!(!flex170.supports_1g_pages());
        assert_eq!(flex170.max_page_size_bytes(), 2 * 1024 * 1024);

        let flex140 = XeDeviceCapabilities::from_pci_device_id(0x56c1);
        assert_eq!(flex140.arch, XeArchGen::XeFlex);
        assert_eq!(flex140.vram_gib, 12);

        let a770 = XeDeviceCapabilities::from_pci_device_id(0x56a0);
        assert_eq!(a770.arch, XeArchGen::XeHpgAlchemist);
        assert_eq!(a770.vram_gib, 16);
        let a750 = XeDeviceCapabilities::from_pci_device_id(0x56a1);
        assert_eq!(a750.vram_gib, 8);
        let pro_a60 = XeDeviceCapabilities::from_pci_device_id(0x56b1);
        assert_eq!(pro_a60.vram_gib, 6);

        let cel = XeDeviceCapabilities::from_pci_device_id(0xe310);
        assert_eq!(cel.arch, XeArchGen::Xe3Celestial);
        assert_eq!(cel.memory_kind, XeMemoryKind::Gddr7);
        assert_eq!(cel.vram_gib, 24);
        assert!(!cel.supports_57bit_va());

        let xe3p_srv = XeDeviceCapabilities::from_pci_device_id(0xe3c0);
        assert_eq!(xe3p_srv.arch, XeArchGen::Xe3p);
        assert_eq!(xe3p_srv.memory_kind, XeMemoryKind::Hbm3e);
        assert_eq!(xe3p_srv.vram_gib, 288);
        assert_eq!(xe3p_srv.num_tiles, 2);
        assert!(xe3p_srv.supports_57bit_va());
        assert!(xe3p_srv.supports_1g_pages());
        assert_eq!(xe3p_srv.full_rate_fp64, 1);

        let xe3p_pro = XeDeviceCapabilities::from_pci_device_id(0xe3d0);
        assert_eq!(xe3p_pro.arch, XeArchGen::Xe3p);
        assert_eq!(xe3p_pro.memory_kind, XeMemoryKind::Lpddr5x);
        assert_eq!(xe3p_pro.vram_gib, 64);
        assert!(xe3p_pro.supports_57bit_va());
    }

    #[test]
    fn xe_lp_alchemist_battlemage_xe3_stepping_and_xmx_caps() {
        assert_eq!(core::mem::size_of::<XeXmxAndRingCaps>(), 12);

        let iris = XeDeviceCapabilities::from_pci_device_id(0x9a49);
        assert_eq!(iris.arch, XeArchGen::XeLp);
        assert_eq!(iris.has_xmx, 0);
        assert_eq!(iris.total_eus(), 96);
        let iris_xmx = XeXmxAndRingCaps::from_pci_device_id(0x9a49);
        assert_eq!(iris_xmx.xmx_flags, XE_XMX_NONE);
        assert_eq!(XeXmxAndRingCaps::stepping_name(0x9a49), "TGL-XE-LP-B0");

        let a380 = XeDeviceCapabilities::from_pci_device_id(0x56a5);
        assert_eq!(a380.arch, XeArchGen::XeHpgAlchemist);
        assert_eq!(a380.vram_gib, 6);
        assert_eq!(a380.total_eus(), 128);
        let a580 = XeDeviceCapabilities::from_pci_device_id(0x56a2);
        assert_eq!(a580.arch, XeArchGen::XeHpgAlchemist);
        assert_eq!(a580.vram_gib, 8);
        assert_eq!(a580.total_eus(), 384);
        let alc_xmx = XeXmxAndRingCaps::from_pci_device_id(0x56a2);
        assert_ne!(alc_xmx.xmx_flags & (XE_XMX_DPAS_FP16 | XE_XMX_DPAS_BF16 | XE_XMX_DPAS_INT8), 0);

        let b570 = XeDeviceCapabilities::from_pci_device_id(0xe20c);
        assert_eq!(b570.arch, XeArchGen::Xe2Battlemage);
        assert_eq!(b570.vram_gib, 10);
        let b580 = XeDeviceCapabilities::from_pci_device_id(0xe20b);
        assert_eq!(b580.arch, XeArchGen::Xe2Battlemage);
        assert_eq!(b580.vram_gib, 12);
        let bmg_xmx = XeXmxAndRingCaps::from_pci_device_id(0xe20b);
        assert_ne!(bmg_xmx.xmx_flags & XE_XMX_DPAS_TF32, 0);
        assert_eq!(XeXmxAndRingCaps::stepping_name(0xe20b), "BMG-G21-B580-A0");
        assert_eq!(XeXmxAndRingCaps::stepping_name(0xe20c), "BMG-G21-B570-A0");

        let cel_xmx = XeXmxAndRingCaps::from_pci_device_id(0xe310);
        assert_ne!(cel_xmx.xmx_flags & XE_XMX_DPAS_FP8, 0);
        assert_eq!(XeXmxAndRingCaps::stepping_name(0xe310), "XE3-CELESTIAL-A0");

        let xe3p_xmx = XeXmxAndRingCaps::from_pci_device_id(0xd270);
        assert_ne!(xe3p_xmx.xmx_flags & (XE_XMX_DPAS_FP8 | XE_XMX_DPAS_FP4), 0);
        assert_eq!(xe3p_xmx.va_bits, XE_VA_BITS_57);
        assert_eq!(xe3p_xmx.supports_xelink_p2p, 1);

        assert_eq!(xe_bcs_split_chunk_count(0), 0);
        assert_eq!(xe_bcs_split_chunk_count(1024), 1);
        assert_eq!(xe_bcs_split_chunk_count(XE_MAX_BCS_SINGLE_COPY_BYTES), 1);
        assert_eq!(xe_bcs_split_chunk_count(XE_MAX_BCS_SINGLE_COPY_BYTES + 1), 2);
        assert_eq!(xe_bcs_split_chunk_count(40 * 1024 * 1024 * 1024), 3);
    }

    #[test]
    fn multi_tile_lrc_sched_and_xmx_compute_walker_flags() {
        let lrc = xe_guc_lrc_desc_tile(0x00ab_c000, 0x19, XE_ENGINE_CLASS_CCS, 0b11);
        assert_eq!((lrc >> 52) & 0xff, 0b11);
        assert_eq!((lrc >> 48) & 0xf, XE_ENGINE_CLASS_CCS as u64);
        assert_eq!((lrc >> 32) & 0xffff, 0x19);

        let sched = xe_guc_multi_tile_sched_payload(0x19, 1, XE_ENGINE_CLASS_CCS, 0x200_0000_4000);
        assert_eq!(sched[0], 0x19);
        assert_eq!(sched[1], 1 | ((XE_ENGINE_CLASS_CCS as u32) << 8));
        assert_eq!(sched[2], 0x4000);
        assert_eq!(sched[3], 0x200);

        let spec = XeComputeWalkerSpec {
            kernel_start_va: 0x1000_0000,
            indirect_data_va: 0x1001_0000,
            post_sync_va: 0,
            post_sync_imm: 0,
            inline_data: [0; 8],
            group_count: [4, 2, 1],
            local_size: [32, 1, 1],
            indirect_data_len: 64,
            simd_size: 32,
            slm_size_kb: 16,
            barrier_count: 1,
            use_inline_data: 0,
        };
        let mut pkt = [0u32; COMPUTE_WALKER_DWORDS];
        let flags = XE_CW_XMX_DPAS_ENABLE | XE_CW_FP64_FULL_RATE | XE_CW_SYSTOLIC_BF16_TF32;
        assert_eq!(xe_emit_compute_walker_with_flags(&mut pkt, &spec, flags), COMPUTE_WALKER_DWORDS);
        assert_eq!(pkt[4] & flags, flags);
        assert_eq!(xe_emit_compute_walker_with_flags(&mut pkt[..10], &spec, flags), 0);
    }
}
