//! Freestanding (`no_std`-compatible, panic-free) AMD RDNA2/3/4 (GFX10.3/GFX11/GFX12) &
//! CDNA2/3 (MI250X/MI300X/MI300A/MI325X, GFX90A/GFX942) hardware control layer:
//! - 4-level (48-bit) GPUVM page-table encoders/decoders supporting 4 KiB, 64 KiB, 2 MiB, and 1 GiB pages
//! - HSA AQL 64-byte Kernel Dispatch & Barrier-AND packet builders
//! - PM4 Type-3 compute ring packet builders (`SET_SH_REG`, `DISPATCH_DIRECT`, `RELEASE_MEM`, `WAIT_REG_MEM`)
//! - SDMA v5/v6 DMA engine packet builders (`COPY` with 4 MiB chunk splitting, `CONST_FILL`, `FENCE`, `NOP`)

/* ==================== GPUVM Page Table Constants & Encoders ==================== */

pub const AMD_PAGE_SHIFT_4K: u32 = 12;
pub const AMD_PAGE_SHIFT_64K: u32 = 16;
pub const AMD_PAGE_SHIFT_2M: u32 = 21;
pub const AMD_PAGE_SHIFT_1G: u32 = 30;

pub const AMD_VA_BITS_48: u8 = 48;

/// 52-bit physical address mask aligned to 4 KiB (bits `[51:12]`).
pub const AMD_PHYS_ADDR_MASK: u64 = 0x000f_ffff_ffff_f000;

/// AMDGPU GPUVM PTE / PDE bitfields.
pub const AMD_PTE_VALID: u64 = 1 << 0;
pub const AMD_PTE_SYSTEM: u64 = 1 << 1;
pub const AMD_PTE_SNOOPED: u64 = 1 << 2;
pub const AMD_PTE_EXECUTABLE: u64 = 1 << 4;
pub const AMD_PTE_READABLE: u64 = 1 << 5;
pub const AMD_PTE_WRITEABLE: u64 = 1 << 6;
pub const AMD_PTE_FRAG_SHIFT: u32 = 7;
pub const AMD_PTE_FRAG_MASK: u64 = 0x1f << AMD_PTE_FRAG_SHIFT;
pub const AMD_PTE_LARGE_PAGE: u64 = 1 << 54;
pub const AMD_PTE_MTYPE_SHIFT: u32 = 57;
pub const AMD_PTE_MTYPE_MASK: u64 = 0x7 << AMD_PTE_MTYPE_SHIFT;

/// GPUVM MTYPE cache policies.
pub const AMD_MTYPE_NC: u8 = 0; // Non-coherent
pub const AMD_MTYPE_RW: u8 = 1; // Read/Write cached
pub const AMD_MTYPE_CC: u8 = 2; // Cache coherent (xGMI / snooped)
pub const AMD_MTYPE_UC: u8 = 3; // Uncached

/* ==================== Architecture & Compute Topology Descriptors ==================== */

/// AMD GPU architecture generation identifier (`no_std`, ABI-stable).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmdArchGen {
    Rdna2 = 0,
    Rdna3 = 1,
    Rdna4 = 2,
    Cdna2 = 3,
    Cdna3 = 4,
}

/// Device memory technology for AMD discrete and data-center GPUs.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmdMemoryKind {
    Gddr6 = 0,
    Hbm2e = 1,
    Hbm3 = 2,
    Hbm3e = 3,
}

/// Multi-XCD / Shader Engine / CU hardware topology (`#[repr(C)]`, 8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AmdComputeTopology {
    pub num_xcds: u8,
    pub ses_per_xcd: u8,
    pub cus_per_se: u8,
    pub simds_per_cu: u8,
    pub wave_size: u8,
    pub supports_xgmi: u8,
    pub _pad: [u8; 2],
}

const _: () = assert!(core::mem::size_of::<AmdComputeTopology>() == 8);

impl AmdComputeTopology {
    #[inline]
    pub const fn total_cus(&self) -> u32 {
        (self.num_xcds as u32)
            * (self.ses_per_xcd as u32)
            * (self.cus_per_se as u32)
    }
}

/// Hardware capability descriptor for AMD RDNA & CDNA compute architectures (`#[repr(C)]`, 24 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AmdDeviceCapabilities {
    pub arch: AmdArchGen,
    pub memory_kind: AmdMemoryKind,
    pub va_bits: u8,
    pub max_page_shift: u8,
    pub wave_size: u8,
    pub has_matrix_core: u8,
    pub full_rate_fp64: u8,
    pub num_xcds: u8,
    pub compute_rings: u8,
    pub sdma_engines: u8,
    pub _pad: [u8; 2],
    pub vram_gib: u32,
    pub topology: AmdComputeTopology,
}

const _: () = assert!(core::mem::size_of::<AmdDeviceCapabilities>() == 24);

impl AmdDeviceCapabilities {
    #[inline]
    pub const fn max_page_size_bytes(&self) -> u64 {
        let shift = if self.max_page_shift <= 30 {
            self.max_page_shift as u32
        } else {
            AMD_PAGE_SHIFT_2M
        };
        1u64 << shift
    }

    #[inline]
    pub const fn supports_1g_pages(&self) -> bool {
        self.max_page_shift >= AMD_PAGE_SHIFT_1G as u8
    }

    #[inline]
    pub const fn total_cus(&self) -> u32 {
        self.topology.total_cus()
    }

    /// RDNA3 Radeon RX 7900 XTX (`0x744C`, Navi 31, 24 GiB GDDR6, 96 CUs, wave32).
    pub const fn rdna3_rx_7900_xtx() -> Self {
        Self {
            arch: AmdArchGen::Rdna3,
            memory_kind: AmdMemoryKind::Gddr6,
            va_bits: AMD_VA_BITS_48,
            max_page_shift: AMD_PAGE_SHIFT_2M as u8,
            wave_size: 32,
            has_matrix_core: 1, // WMMA
            full_rate_fp64: 0,
            num_xcds: 1,
            compute_rings: 4,
            sdma_engines: 2,
            _pad: [0; 2],
            vram_gib: 24,
            topology: AmdComputeTopology {
                num_xcds: 1,
                ses_per_xcd: 6,
                cus_per_se: 16,
                simds_per_cu: 2,
                wave_size: 32,
                supports_xgmi: 0,
                _pad: [0; 2],
            },
        }
    }

    /// RDNA3 Radeon Pro W7900 (`0x7448`, Navi 31, 48 GiB GDDR6, 96 CUs, wave32).
    pub const fn rdna3_pro_w7900() -> Self {
        Self {
            arch: AmdArchGen::Rdna3,
            memory_kind: AmdMemoryKind::Gddr6,
            va_bits: AMD_VA_BITS_48,
            max_page_shift: AMD_PAGE_SHIFT_1G as u8,
            wave_size: 32,
            has_matrix_core: 1,
            full_rate_fp64: 0,
            num_xcds: 1,
            compute_rings: 4,
            sdma_engines: 2,
            _pad: [0; 2],
            vram_gib: 48,
            topology: AmdComputeTopology {
                num_xcds: 1,
                ses_per_xcd: 6,
                cus_per_se: 16,
                simds_per_cu: 2,
                wave_size: 32,
                supports_xgmi: 0,
                _pad: [0; 2],
            },
        }
    }

    /// RDNA3 Radeon RX 7800 XT (`0x747E`, Navi 32, 16 GiB GDDR6, 60 CUs, wave32).
    pub const fn rdna3_rx_7800_xt() -> Self {
        Self {
            arch: AmdArchGen::Rdna3,
            memory_kind: AmdMemoryKind::Gddr6,
            va_bits: AMD_VA_BITS_48,
            max_page_shift: AMD_PAGE_SHIFT_2M as u8,
            wave_size: 32,
            has_matrix_core: 1,
            full_rate_fp64: 0,
            num_xcds: 1,
            compute_rings: 2,
            sdma_engines: 2,
            _pad: [0; 2],
            vram_gib: 16,
            topology: AmdComputeTopology {
                num_xcds: 1,
                ses_per_xcd: 3,
                cus_per_se: 20,
                simds_per_cu: 2,
                wave_size: 32,
                supports_xgmi: 0,
                _pad: [0; 2],
            },
        }
    }

    /// RDNA4 Radeon RX 9070 XT (`0x7550`, Navi 48, 16 GiB GDDR6, 64 CUs, wave32).
    pub const fn rdna4_rx_9070_xt() -> Self {
        Self {
            arch: AmdArchGen::Rdna4,
            memory_kind: AmdMemoryKind::Gddr6,
            va_bits: AMD_VA_BITS_48,
            max_page_shift: AMD_PAGE_SHIFT_2M as u8,
            wave_size: 32,
            has_matrix_core: 1, // WMMA v2
            full_rate_fp64: 0,
            num_xcds: 1,
            compute_rings: 4,
            sdma_engines: 2,
            _pad: [0; 2],
            vram_gib: 16,
            topology: AmdComputeTopology {
                num_xcds: 1,
                ses_per_xcd: 4,
                cus_per_se: 16,
                simds_per_cu: 2,
                wave_size: 32,
                supports_xgmi: 0,
                _pad: [0; 2],
            },
        }
    }

    /// RDNA4 Radeon RX 9070 (`0x7551`, Navi 48, 16 GiB GDDR6, 56 CUs, wave32).
    pub const fn rdna4_rx_9070() -> Self {
        Self {
            arch: AmdArchGen::Rdna4,
            memory_kind: AmdMemoryKind::Gddr6,
            va_bits: AMD_VA_BITS_48,
            max_page_shift: AMD_PAGE_SHIFT_2M as u8,
            wave_size: 32,
            has_matrix_core: 1,
            full_rate_fp64: 0,
            num_xcds: 1,
            compute_rings: 4,
            sdma_engines: 2,
            _pad: [0; 2],
            vram_gib: 16,
            topology: AmdComputeTopology {
                num_xcds: 1,
                ses_per_xcd: 4,
                cus_per_se: 14,
                simds_per_cu: 2,
                wave_size: 32,
                supports_xgmi: 0,
                _pad: [0; 2],
            },
        }
    }

    /// CDNA3 Instinct MI300X (`0x74A1`, GFX942, 192 GiB HBM3, 8 XCDs / 304 CUs, wave64, full-rate FP64, xGMI).
    pub const fn cdna3_mi300x() -> Self {
        Self {
            arch: AmdArchGen::Cdna3,
            memory_kind: AmdMemoryKind::Hbm3,
            va_bits: AMD_VA_BITS_48,
            max_page_shift: AMD_PAGE_SHIFT_1G as u8,
            wave_size: 64,
            has_matrix_core: 1, // MFMA
            full_rate_fp64: 1,
            num_xcds: 8,
            compute_rings: 8,
            sdma_engines: 16,
            _pad: [0; 2],
            vram_gib: 192,
            topology: AmdComputeTopology {
                num_xcds: 8,
                ses_per_xcd: 2,
                cus_per_se: 19,
                simds_per_cu: 4,
                wave_size: 64,
                supports_xgmi: 1,
                _pad: [0; 2],
            },
        }
    }

    /// CDNA3 Instinct MI300A (`0x74A0`, GFX942, 128 GiB HBM3, 6 XCDs / 228 CUs, wave64, full-rate FP64, xGMI).
    pub const fn cdna3_mi300a() -> Self {
        Self {
            arch: AmdArchGen::Cdna3,
            memory_kind: AmdMemoryKind::Hbm3,
            va_bits: AMD_VA_BITS_48,
            max_page_shift: AMD_PAGE_SHIFT_1G as u8,
            wave_size: 64,
            has_matrix_core: 1,
            full_rate_fp64: 1,
            num_xcds: 6,
            compute_rings: 6,
            sdma_engines: 12,
            _pad: [0; 2],
            vram_gib: 128,
            topology: AmdComputeTopology {
                num_xcds: 6,
                ses_per_xcd: 2,
                cus_per_se: 19,
                simds_per_cu: 4,
                wave_size: 64,
                supports_xgmi: 1,
                _pad: [0; 2],
            },
        }
    }

    /// CDNA3 Instinct MI325X (`0x74A5`, GFX942, 256 GiB HBM3e, 8 XCDs / 304 CUs, wave64, full-rate FP64, xGMI).
    pub const fn cdna3_mi325x() -> Self {
        Self {
            arch: AmdArchGen::Cdna3,
            memory_kind: AmdMemoryKind::Hbm3e,
            va_bits: AMD_VA_BITS_48,
            max_page_shift: AMD_PAGE_SHIFT_1G as u8,
            wave_size: 64,
            has_matrix_core: 1,
            full_rate_fp64: 1,
            num_xcds: 8,
            compute_rings: 8,
            sdma_engines: 16,
            _pad: [0; 2],
            vram_gib: 256,
            topology: AmdComputeTopology {
                num_xcds: 8,
                ses_per_xcd: 2,
                cus_per_se: 19,
                simds_per_cu: 4,
                wave_size: 64,
                supports_xgmi: 1,
                _pad: [0; 2],
            },
        }
    }

    /// CDNA2 Instinct MI250X (`0x740C`, GFX90A, 128 GiB HBM2e, 2 GCDs / 220 CUs, wave64, full-rate FP64).
    pub const fn cdna2_mi250x() -> Self {
        Self {
            arch: AmdArchGen::Cdna2,
            memory_kind: AmdMemoryKind::Hbm2e,
            va_bits: AMD_VA_BITS_48,
            max_page_shift: AMD_PAGE_SHIFT_1G as u8,
            wave_size: 64,
            has_matrix_core: 1,
            full_rate_fp64: 1,
            num_xcds: 2,
            compute_rings: 8,
            sdma_engines: 8,
            _pad: [0; 2],
            vram_gib: 128,
            topology: AmdComputeTopology {
                num_xcds: 2,
                ses_per_xcd: 2,
                cus_per_se: 55,
                simds_per_cu: 4,
                wave_size: 64,
                supports_xgmi: 1,
                _pad: [0; 2],
            },
        }
    }

    /// RDNA2 Radeon RX 6900 XT (`0x73BF`, Navi 21, 16 GiB GDDR6, 80 CUs, wave32).
    pub const fn rdna2_rx_6900_xt() -> Self {
        Self {
            arch: AmdArchGen::Rdna2,
            memory_kind: AmdMemoryKind::Gddr6,
            va_bits: AMD_VA_BITS_48,
            max_page_shift: AMD_PAGE_SHIFT_2M as u8,
            wave_size: 32,
            has_matrix_core: 0,
            full_rate_fp64: 0,
            num_xcds: 1,
            compute_rings: 2,
            sdma_engines: 2,
            _pad: [0; 2],
            vram_gib: 16,
            topology: AmdComputeTopology {
                num_xcds: 1,
                ses_per_xcd: 4,
                cus_per_se: 20,
                simds_per_cu: 2,
                wave_size: 32,
                supports_xgmi: 0,
                _pad: [0; 2],
            },
        }
    }

    /// Classify an AMD PCI device ID into its freestanding hardware capability profile.
    pub const fn from_pci_device_id(device_id: u16) -> Self {
        match device_id {
            0x73a0..=0x73ff => Self::rdna2_rx_6900_xt(),
            0x7448 => Self::rdna3_pro_w7900(),
            0x744c => Self::rdna3_rx_7900_xtx(),
            0x7460..=0x748f => Self::rdna3_rx_7800_xt(),
            0x7440..=0x745f => Self::rdna3_rx_7900_xtx(),
            0x7550 => Self::rdna4_rx_9070_xt(),
            0x7551..=0x759f => Self::rdna4_rx_9070(),
            0x7408..=0x743f => Self::cdna2_mi250x(),
            0x74a0 => Self::cdna3_mi300a(),
            0x74a1 => Self::cdna3_mi300x(),
            0x74a5 => Self::cdna3_mi325x(),
            0x74a2..=0x74bf => Self::cdna3_mi300x(),
            _ => Self::rdna3_rx_7900_xtx(),
        }
    }
}

/* ==================== 4-Level GPUVM Page Table Encoder / Decoder ==================== */

/// 4-level 48-bit AMD GPUVM index decomposition (`PDB2 -> PDB1 -> PDB0 -> PT`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuvmIndices {
    /// PDB2 index: VA bits `[47:39]`.
    pub pdb2: u16,
    /// PDB1 index: VA bits `[38:30]` (1 GiB leaf level).
    pub pdb1: u16,
    /// PDB0 index: VA bits `[29:21]` (2 MiB leaf level).
    pub pdb0: u16,
    /// PT index: VA bits `[20:12]` (4 KiB / 64 KiB leaf level).
    pub pt: u16,
}

const _: () = assert!(core::mem::size_of::<GpuvmIndices>() == 8);

impl GpuvmIndices {
    /// Decompose a 48-bit GPUVM VA into 4-level page-table indices.
    #[inline]
    pub const fn from_va(va: u64) -> Self {
        Self {
            pdb2: ((va >> 39) & 0x1ff) as u16,
            pdb1: ((va >> 30) & 0x1ff) as u16,
            pdb0: ((va >> 21) & 0x1ff) as u16,
            pt: ((va >> 12) & 0x1ff) as u16,
        }
    }
}

/// Encode an intermediate 4-level GPUVM PDE pointing to `next_table_pa`.
#[inline]
pub const fn amd_encode_pde(next_table_pa: u64, is_system: bool) -> u64 {
    let mut pde = (next_table_pa & AMD_PHYS_ADDR_MASK)
        | AMD_PTE_VALID
        | AMD_PTE_READABLE
        | AMD_PTE_WRITEABLE;
    if is_system {
        pde |= AMD_PTE_SYSTEM | AMD_PTE_SNOOPED;
    }
    pde
}

/// Encode a GPUVM leaf PTE for 4 KiB (`12`), 64 KiB (`16`), 2 MiB (`21`), or 1 GiB (`30`) pages.
///
/// Returns `0` (non-valid) if `page_size_shift` is unsupported (panic-free).
#[inline]
#[allow(clippy::too_many_arguments)]
pub const fn amd_encode_pte(
    phys_addr: u64,
    is_system: bool,
    coherent: bool,
    executable: bool,
    readable: bool,
    writable: bool,
    page_size_shift: u32,
    mtype: u8,
) -> u64 {
    let (frag, is_large) = match page_size_shift {
        AMD_PAGE_SHIFT_4K => (0u64, false),
        AMD_PAGE_SHIFT_64K => (4u64, false),
        AMD_PAGE_SHIFT_2M => (9u64, true),
        AMD_PAGE_SHIFT_1G => (18u64, true),
        _ => return 0,
    };

    let page_align_mask = !((1u64 << page_size_shift) - 1) & AMD_PHYS_ADDR_MASK;
    let mut pte = (phys_addr & page_align_mask) | AMD_PTE_VALID;

    if is_system {
        pte |= AMD_PTE_SYSTEM;
    }
    if coherent {
        pte |= AMD_PTE_SNOOPED;
    }
    if executable {
        pte |= AMD_PTE_EXECUTABLE;
    }
    if readable {
        pte |= AMD_PTE_READABLE;
    }
    if writable {
        pte |= AMD_PTE_WRITEABLE;
    }
    if is_large {
        pte |= AMD_PTE_LARGE_PAGE;
    }
    pte |= (frag & 0x1f) << AMD_PTE_FRAG_SHIFT;
    pte |= ((mtype as u64) & 0x7) << AMD_PTE_MTYPE_SHIFT;
    pte
}

/// Decoded GPUVM leaf PTE fields (exact inverse of [`amd_encode_pte`]).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AmdDecodedPte {
    pub phys_addr: u64,
    pub valid: bool,
    pub is_system: bool,
    pub coherent: bool,
    pub executable: bool,
    pub readable: bool,
    pub writable: bool,
    pub is_large: bool,
    pub frag: u8,
    pub mtype: u8,
}

/// Decode a 64-bit GPUVM leaf PTE for the given `page_size_shift` (`12`, `16`, `21`, or `30`).
#[inline]
pub const fn amd_decode_pte(pte: u64, page_size_shift: u32) -> AmdDecodedPte {
    let page_align_mask = if page_size_shift <= 30 {
        !((1u64 << page_size_shift) - 1) & AMD_PHYS_ADDR_MASK
    } else {
        0
    };
    AmdDecodedPte {
        phys_addr: pte & page_align_mask,
        valid: (pte & AMD_PTE_VALID) != 0,
        is_system: (pte & AMD_PTE_SYSTEM) != 0,
        coherent: (pte & AMD_PTE_SNOOPED) != 0,
        executable: (pte & AMD_PTE_EXECUTABLE) != 0,
        readable: (pte & AMD_PTE_READABLE) != 0,
        writable: (pte & AMD_PTE_WRITEABLE) != 0,
        is_large: (pte & AMD_PTE_LARGE_PAGE) != 0,
        frag: ((pte & AMD_PTE_FRAG_MASK) >> AMD_PTE_FRAG_SHIFT) as u8,
        mtype: ((pte & AMD_PTE_MTYPE_MASK) >> AMD_PTE_MTYPE_SHIFT) as u8,
    }
}

/* ==================== HSA AQL Packet Builders ==================== */

pub const AQL_PACKET_DWORDS: usize = 16; // 64 bytes

pub const HSA_PACKET_TYPE_VENDOR_SPECIFIC: u16 = 0;
pub const HSA_PACKET_TYPE_INVALID: u16 = 1;
pub const HSA_PACKET_TYPE_KERNEL_DISPATCH: u16 = 2;
pub const HSA_PACKET_TYPE_BARRIER_AND: u16 = 3;
pub const HSA_PACKET_TYPE_AGENT_DISPATCH: u16 = 4;
pub const HSA_PACKET_TYPE_BARRIER_OR: u16 = 5;

pub const HSA_FENCE_SCOPE_NONE: u16 = 0;
pub const HSA_FENCE_SCOPE_AGENT: u16 = 1;
pub const HSA_FENCE_SCOPE_SYSTEM: u16 = 2;

/// HSA AQL kernel dispatch specification (`#[repr(C)]`, 56 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AmdAqlDispatchSpec {
    pub dims: u16,
    pub workgroup_size: [u16; 3],
    pub grid_threads: [u32; 3],
    pub private_segment_size: u32,
    pub group_segment_size: u32,
    pub kernel_object: u64,
    pub kernarg_address: u64,
    pub completion_signal: u64,
}

const _: () = assert!(core::mem::size_of::<AmdAqlDispatchSpec>() == 56);

/// Emit a 16-DWORD (64-byte) `HSA_PACKET_TYPE_KERNEL_DISPATCH` AQL packet into `out`.
/// Matches `AmdAqlKernelDispatch` layout. Returns `16` on success or `0` if `out.len() < 16`.
pub fn amd_emit_aql_kernel_dispatch(out: &mut [u32], spec: &AmdAqlDispatchSpec) -> usize {
    let Some(w) = out.first_chunk_mut::<AQL_PACKET_DWORDS>() else {
        return 0;
    };
    let header = HSA_PACKET_TYPE_KERNEL_DISPATCH
        | (1u16 << 8) // barrier bit
        | (HSA_FENCE_SCOPE_SYSTEM << 9)
        | (HSA_FENCE_SCOPE_SYSTEM << 11);
    let setup = spec.dims & 3;
    w[0] = (header as u32) | ((setup as u32) << 16);
    w[1] = (spec.workgroup_size[0] as u32) | ((spec.workgroup_size[1] as u32) << 16);
    w[2] = spec.workgroup_size[2] as u32;
    w[3] = spec.grid_threads[0];
    w[4] = spec.grid_threads[1];
    w[5] = spec.grid_threads[2];
    w[6] = spec.private_segment_size;
    w[7] = spec.group_segment_size;
    w[8] = spec.kernel_object as u32;
    w[9] = (spec.kernel_object >> 32) as u32;
    w[10] = spec.kernarg_address as u32;
    w[11] = (spec.kernarg_address >> 32) as u32;
    w[12] = 0;
    w[13] = 0;
    w[14] = spec.completion_signal as u32;
    w[15] = (spec.completion_signal >> 32) as u32;
    AQL_PACKET_DWORDS
}

/// Decode a 16-DWORD `HSA_PACKET_TYPE_KERNEL_DISPATCH` AQL packet back into `AmdAqlDispatchSpec`.
pub fn amd_decode_aql_kernel_dispatch(buf: &[u32]) -> Option<AmdAqlDispatchSpec> {
    let w = buf.first_chunk::<AQL_PACKET_DWORDS>()?;
    let pkt_type = (w[0] & 0xff) as u16;
    if pkt_type != HSA_PACKET_TYPE_KERNEL_DISPATCH {
        return None;
    }
    Some(AmdAqlDispatchSpec {
        dims: ((w[0] >> 16) & 3) as u16,
        workgroup_size: [
            (w[1] & 0xffff) as u16,
            (w[1] >> 16) as u16,
            (w[2] & 0xffff) as u16,
        ],
        grid_threads: [w[3], w[4], w[5]],
        private_segment_size: w[6],
        group_segment_size: w[7],
        kernel_object: (w[8] as u64) | ((w[9] as u64) << 32),
        kernarg_address: (w[10] as u64) | ((w[11] as u64) << 32),
        completion_signal: (w[14] as u64) | ((w[15] as u64) << 32),
    })
}

/// Emit a 16-DWORD (64-byte) `HSA_PACKET_TYPE_BARRIER_AND` AQL packet into `out`.
/// Returns `16` on success or `0` if `out.len() < 16`.
pub fn amd_emit_aql_barrier_and(
    out: &mut [u32],
    dep_signals: &[u64; 5],
    completion_signal: u64,
) -> usize {
    let Some(w) = out.first_chunk_mut::<AQL_PACKET_DWORDS>() else {
        return 0;
    };
    let header = HSA_PACKET_TYPE_BARRIER_AND
        | (1u16 << 8)
        | (HSA_FENCE_SCOPE_SYSTEM << 9)
        | (HSA_FENCE_SCOPE_SYSTEM << 11);
    w[0] = header as u32;
    w[1] = 0; // reserved1
    let mut i = 0usize;
    while i < 5 {
        w[2 + i * 2] = dep_signals[i] as u32;
        w[2 + i * 2 + 1] = (dep_signals[i] >> 32) as u32;
        i += 1;
    }
    w[12] = 0;
    w[13] = 0;
    w[14] = completion_signal as u32;
    w[15] = (completion_signal >> 32) as u32;
    AQL_PACKET_DWORDS
}

/* ==================== PM4 Type-3 Compute Ring Packet Builders ==================== */

pub const PM4_TYPE3: u32 = 3 << 30;
pub const PM4_IT_DISPATCH_DIRECT: u32 = 0x15;
pub const PM4_IT_WAIT_REG_MEM: u32 = 0x3c;
pub const PM4_IT_RELEASE_MEM: u32 = 0x49;
pub const PM4_IT_SET_SH_REG: u32 = 0x76;

pub const PM4_DISPATCH_DIRECT_DWORDS: usize = 5;
pub const PM4_RELEASE_MEM_DWORDS: usize = 7;
pub const PM4_WAIT_REG_MEM_DWORDS: usize = 7;

pub const PM4_EVENT_CACHE_FLUSH_AND_INV_TS: u32 = 0x14;
pub const PM4_EVENT_BOTTOM_OF_PIPE_TS: u32 = 0x28;
pub const PM4_DATA_SEL_NONE: u32 = 0;
pub const PM4_DATA_SEL_SEND_32_LO: u32 = 1;
pub const PM4_DATA_SEL_SEND_64: u32 = 2;

pub const PM4_WAIT_FUNC_EQ: u32 = 3;
pub const PM4_WAIT_FUNC_GE: u32 = 5;

#[inline]
pub const fn amd_pm4_type3_header(opcode: u32, body_dwords: u32) -> u32 {
    PM4_TYPE3 | (((body_dwords.saturating_sub(1)) & 0x3fff) << 16) | ((opcode & 0xff) << 8)
}

/// Emit a PM4 `SET_SH_REG` packet (`2 + values.len()` DWORDs).
/// Returns DWORDs written, or `0` if `values` is empty / exceeds PM4 size / `out` is too short.
pub fn amd_emit_pm4_set_sh_reg(out: &mut [u32], reg_offset: u32, values: &[u32]) -> usize {
    if values.is_empty() || values.len() > 0x3ffe {
        return 0;
    }
    let total = 2usize.saturating_add(values.len());
    if out.len() < total {
        return 0;
    }
    let Some(hdr_dst) = out.first_chunk_mut::<2>() else {
        return 0;
    };
    hdr_dst[0] = amd_pm4_type3_header(PM4_IT_SET_SH_REG, (values.len() + 1) as u32);
    hdr_dst[1] = reg_offset & 0xffff;
    if let Some(body) = out.get_mut(2..total) {
        for (d, s) in body.iter_mut().zip(values.iter()) {
            *d = *s;
        }
    }
    total
}

/// Emit a 5-DWORD PM4 `DISPATCH_DIRECT` packet (`gx, gy, gz, initiator`).
pub fn amd_emit_pm4_dispatch_direct(
    out: &mut [u32],
    gx: u32,
    gy: u32,
    gz: u32,
    initiator: u32,
) -> usize {
    let Some([d0, d1, d2, d3, d4]) = out.first_chunk_mut::<PM4_DISPATCH_DIRECT_DWORDS>() else {
        return 0;
    };
    *d0 = amd_pm4_type3_header(PM4_IT_DISPATCH_DIRECT, 4);
    *d1 = gx;
    *d2 = gy;
    *d3 = gz;
    *d4 = initiator;
    PM4_DISPATCH_DIRECT_DWORDS
}

/// Emit a 7-DWORD PM4 `RELEASE_MEM` packet (EOP event + 64-bit fence write to `dst_va`).
pub fn amd_emit_pm4_release_mem(
    out: &mut [u32],
    event_type: u32,
    data_sel: u32,
    dst_va: u64,
    data: u64,
) -> usize {
    let Some(w) = out.first_chunk_mut::<PM4_RELEASE_MEM_DWORDS>() else {
        return 0;
    };
    // DW1: event_type[5:0] | event_index(5 = EOP)[11:8] | tcl1_vol_action[12] | tc_vol_action[13] | tc_wb_action[15] | tc_action[17]
    let dw1 = (event_type & 0x3f) | (5u32 << 8) | (1u32 << 12) | (1u32 << 13) | (1u32 << 15) | (1u32 << 17);
    // DW2: data_sel[31:29] | int_sel(2 = write & int)[25:24] | dst_sel(0 = mem)[17:16]
    let dw2 = ((data_sel & 0x7) << 29) | (2u32 << 24);
    w[0] = amd_pm4_type3_header(PM4_IT_RELEASE_MEM, 6);
    w[1] = dw1;
    w[2] = dw2;
    w[3] = (dst_va as u32) & !3u32;
    w[4] = (dst_va >> 32) as u32;
    w[5] = data as u32;
    w[6] = (data >> 32) as u32;
    PM4_RELEASE_MEM_DWORDS
}

/// Emit a 7-DWORD PM4 `WAIT_REG_MEM` packet polling a register or 64-bit GPUVM address.
pub fn amd_emit_pm4_wait_reg_mem(
    out: &mut [u32],
    func: u32,
    mem_space: bool,
    poll_va_or_reg: u64,
    ref_val: u32,
    mask: u32,
) -> usize {
    let Some(w) = out.first_chunk_mut::<PM4_WAIT_REG_MEM_DWORDS>() else {
        return 0;
    };
    // DW1: function[2:0] | mem_space[4] (1=memory, 0=register) | operation[7:6]=0 (wait)
    let dw1 = (func & 0x7) | if mem_space { 1u32 << 4 } else { 0 };
    w[0] = amd_pm4_type3_header(PM4_IT_WAIT_REG_MEM, 6);
    w[1] = dw1;
    w[2] = if mem_space {
        (poll_va_or_reg as u32) & !3u32
    } else {
        poll_va_or_reg as u32
    };
    w[3] = if mem_space {
        (poll_va_or_reg >> 32) as u32
    } else {
        0
    };
    w[4] = ref_val;
    w[5] = mask;
    w[6] = 16; // poll interval
    PM4_WAIT_REG_MEM_DWORDS
}

/* ==================== SDMA v5/v6 Packet Builders ==================== */

pub const SDMA_OP_NOP: u32 = 0x00;
pub const SDMA_OP_COPY: u32 = 0x01;
pub const SDMA_OP_FENCE: u32 = 0x05;
pub const SDMA_OP_CONST_FILL: u32 = 0x0b;

pub const SDMA_COPY_DWORDS: usize = 8;
pub const SDMA_CONST_FILL_DWORDS: usize = 6;
pub const SDMA_FENCE_DWORDS: usize = 4;
pub const SDMA_NOP_DWORDS: usize = 1;

/// Maximum bytes per single SDMA linear copy packet (4 MiB).
pub const MAX_SDMA_COPY_BYTES: u64 = 1 << 22;

/// Emit a single 8-DWORD SDMA linear `COPY` packet bounded by [`MAX_SDMA_COPY_BYTES`] (4 MiB).
/// Returns `8` on success, or `0` if `bytes == 0`, `bytes > MAX_SDMA_COPY_BYTES`, or `out.len() < 8`.
pub fn amd_emit_sdma_copy(out: &mut [u32], src_va: u64, dst_va: u64, bytes: u64) -> usize {
    if bytes == 0 || bytes > MAX_SDMA_COPY_BYTES {
        return 0;
    }
    let Some(w) = out.first_chunk_mut::<SDMA_COPY_DWORDS>() else {
        return 0;
    };
    w[0] = SDMA_OP_COPY; // op=1 (COPY), sub_op=0 (LINEAR)
    w[1] = (bytes - 1) as u32;
    w[2] = 0; // parameter / tmz
    w[3] = src_va as u32;
    w[4] = (src_va >> 32) as u32;
    w[5] = dst_va as u32;
    w[6] = (dst_va >> 32) as u32;
    w[7] = 0; // metadata / swizzle
    SDMA_COPY_DWORDS
}

/// Emit chunked SDMA linear `COPY` packets splitting transfers `> MAX_SDMA_COPY_BYTES` into `<= 4 MiB` packets.
/// Returns total DWORDs written, or `0` if `bytes == 0` or `out` cannot hold all chunks.
pub fn amd_emit_sdma_copy_chunked(
    out: &mut [u32],
    src_va: u64,
    dst_va: u64,
    bytes: u64,
) -> usize {
    if bytes == 0 {
        return 0;
    }
    let chunks_u64 = bytes.div_ceil(MAX_SDMA_COPY_BYTES);
    let Ok(chunks) = usize::try_from(chunks_u64) else {
        return 0;
    };
    let Some(total_dwords) = chunks.checked_mul(SDMA_COPY_DWORDS) else {
        return 0;
    };
    if out.len() < total_dwords {
        return 0;
    }

    let mut off = 0u64;
    let mut dw_off = 0usize;
    while off < bytes {
        let rem = bytes - off;
        let chunk_bytes = if rem > MAX_SDMA_COPY_BYTES {
            MAX_SDMA_COPY_BYTES
        } else {
            rem
        };
        let Some(dst_slice) = out.get_mut(dw_off..) else {
            return 0;
        };
        let n = amd_emit_sdma_copy(
            dst_slice,
            src_va.wrapping_add(off),
            dst_va.wrapping_add(off),
            chunk_bytes,
        );
        if n == 0 {
            return 0;
        }
        off += chunk_bytes;
        dw_off += n;
    }
    dw_off
}

/// Emit a 6-DWORD SDMA `CONST_FILL` packet (32-bit pattern fill, bounded by [`MAX_SDMA_COPY_BYTES`]).
/// Returns `6` on success, or `0` if `bytes == 0`, `bytes > MAX_SDMA_COPY_BYTES`, or `out.len() < 6`.
pub fn amd_emit_sdma_const_fill(
    out: &mut [u32],
    dst_va: u64,
    bytes: u64,
    fill_u32: u32,
) -> usize {
    if bytes == 0 || bytes > MAX_SDMA_COPY_BYTES {
        return 0;
    }
    let Some(w) = out.first_chunk_mut::<SDMA_CONST_FILL_DWORDS>() else {
        return 0;
    };
    // fill_size = 2 (DWORD / 32-bit fill) in bits [31:30]
    w[0] = SDMA_OP_CONST_FILL | (2u32 << 30);
    w[1] = dst_va as u32;
    w[2] = (dst_va >> 32) as u32;
    w[3] = fill_u32;
    w[4] = (bytes - 1) as u32;
    w[5] = 0;
    SDMA_CONST_FILL_DWORDS
}

/// Emit a 4-DWORD SDMA `FENCE` packet writing a 32-bit completion tag to `dst_va`.
pub fn amd_emit_sdma_fence(out: &mut [u32], dst_va: u64, data: u32) -> usize {
    let Some(w) = out.first_chunk_mut::<SDMA_FENCE_DWORDS>() else {
        return 0;
    };
    w[0] = SDMA_OP_FENCE;
    w[1] = dst_va as u32;
    w[2] = (dst_va >> 32) as u32;
    w[3] = data;
    SDMA_FENCE_DWORDS
}

/// Emit `count` 1-DWORD SDMA `NOP` packets into `out`.
/// Returns `count` on success, or `0` if `count == 0` or `out.len() < count`.
pub fn amd_emit_sdma_nop(out: &mut [u32], count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    let Some(dst) = out.get_mut(..count) else {
        return 0;
    };
    for slot in dst.iter_mut() {
        *slot = SDMA_OP_NOP;
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amd_capability_descriptors_cover_rdna3_rdna4_and_cdna3() {
        assert_eq!(core::mem::size_of::<AmdComputeTopology>(), 8);
        assert_eq!(core::mem::size_of::<AmdDeviceCapabilities>(), 24);

        let rx7900 = AmdDeviceCapabilities::from_pci_device_id(0x744C);
        assert_eq!(rx7900.arch, AmdArchGen::Rdna3);
        assert_eq!(rx7900.memory_kind, AmdMemoryKind::Gddr6);
        assert_eq!(rx7900.vram_gib, 24);
        assert_eq!(rx7900.wave_size, 32);
        assert_eq!(rx7900.total_cus(), 96);

        let w7900 = AmdDeviceCapabilities::from_pci_device_id(0x7448);
        assert_eq!(w7900.arch, AmdArchGen::Rdna3);
        assert_eq!(w7900.vram_gib, 48);
        assert!(w7900.supports_1g_pages());

        let rx7800 = AmdDeviceCapabilities::from_pci_device_id(0x747E);
        assert_eq!(rx7800.arch, AmdArchGen::Rdna3);
        assert_eq!(rx7800.vram_gib, 16);
        assert_eq!(rx7800.total_cus(), 60);

        let rx9070xt = AmdDeviceCapabilities::from_pci_device_id(0x7550);
        assert_eq!(rx9070xt.arch, AmdArchGen::Rdna4);
        assert_eq!(rx9070xt.vram_gib, 16);
        assert_eq!(rx9070xt.total_cus(), 64);

        let rx9070 = AmdDeviceCapabilities::from_pci_device_id(0x7551);
        assert_eq!(rx9070.arch, AmdArchGen::Rdna4);
        assert_eq!(rx9070.total_cus(), 56);

        let mi300x = AmdDeviceCapabilities::from_pci_device_id(0x74A1);
        assert_eq!(mi300x.arch, AmdArchGen::Cdna3);
        assert_eq!(mi300x.memory_kind, AmdMemoryKind::Hbm3);
        assert_eq!(mi300x.vram_gib, 192);
        assert_eq!(mi300x.num_xcds, 8);
        assert_eq!(mi300x.total_cus(), 304);
        assert_eq!(mi300x.wave_size, 64);
        assert_eq!(mi300x.full_rate_fp64, 1);
        assert_eq!(mi300x.topology.supports_xgmi, 1);
        assert!(mi300x.supports_1g_pages());
        assert_eq!(mi300x.max_page_size_bytes(), 1u64 << 30);

        let mi300a = AmdDeviceCapabilities::from_pci_device_id(0x74A0);
        assert_eq!(mi300a.vram_gib, 128);
        assert_eq!(mi300a.total_cus(), 228);

        let mi325x = AmdDeviceCapabilities::from_pci_device_id(0x74A5);
        assert_eq!(mi325x.memory_kind, AmdMemoryKind::Hbm3e);
        assert_eq!(mi325x.vram_gib, 256);
    }

    #[test]
    fn gpuvm_4level_indices_and_pte_roundtrip() {
        // 192 GiB = 0x30_0000_0000 -> pdb2=0, pdb1=192, pdb0=2, pt=5
        let va = 0x30_0000_0000u64 + 0x0040_5000;
        let idx = GpuvmIndices::from_va(va);
        assert_eq!(idx.pdb2, 0);
        assert_eq!(idx.pdb1, 192);
        assert_eq!(idx.pdb0, 2);
        assert_eq!(idx.pt, 5);

        let high = GpuvmIndices::from_va(0x0000_ffff_ffff_f000);
        assert_eq!((high.pdb2, high.pdb1, high.pdb0, high.pt), (511, 511, 511, 511));

        let pde = amd_encode_pde(0x20_0000_4000, false);
        assert_eq!(pde & AMD_PHYS_ADDR_MASK, 0x20_0000_4000);
        assert_ne!(pde & AMD_PTE_VALID, 0);
        assert_eq!(pde & AMD_PTE_SYSTEM, 0);

        let pte_1g = amd_encode_pte(
            0x30_0000_0000 + 0x1234,
            false,
            true,
            true,
            true,
            true,
            AMD_PAGE_SHIFT_1G,
            AMD_MTYPE_CC,
        );
        let dec = amd_decode_pte(pte_1g, AMD_PAGE_SHIFT_1G);
        assert_eq!(dec.phys_addr, 0x30_0000_0000);
        assert!(dec.valid && !dec.is_system && dec.coherent && dec.executable && dec.readable && dec.writable);
        assert!(dec.is_large);
        assert_eq!(dec.frag, 18);
        assert_eq!(dec.mtype, AMD_MTYPE_CC);

        let pte_4k = amd_encode_pte(0x7000_1234_5000, true, true, false, true, false, AMD_PAGE_SHIFT_4K, AMD_MTYPE_UC);
        let dec4k = amd_decode_pte(pte_4k, AMD_PAGE_SHIFT_4K);
        assert_eq!(dec4k.phys_addr, 0x7000_1234_5000);
        assert!(dec4k.is_system && dec4k.coherent && !dec4k.executable && dec4k.readable && !dec4k.writable && !dec4k.is_large);
        assert_eq!(dec4k.frag, 0);
        assert_eq!(dec4k.mtype, AMD_MTYPE_UC);

        assert_eq!(amd_encode_pte(0x1000, false, false, false, true, true, 13, 0), 0);
    }

    #[test]
    fn aql_pm4_and_sdma_packet_builders_and_bounds() {
        let spec = AmdAqlDispatchSpec {
            dims: 1,
            workgroup_size: [64, 1, 1],
            grid_threads: [256, 1, 1],
            private_segment_size: 128,
            group_segment_size: 4096,
            kernel_object: 0x0000_1000_0000_2000,
            kernarg_address: 0x0000_2000_0000_3000,
            completion_signal: 0x0000_3000_0000_4000,
        };
        let mut aql = [0u32; AQL_PACKET_DWORDS];
        assert_eq!(amd_emit_aql_kernel_dispatch(&mut aql, &spec), AQL_PACKET_DWORDS);
        assert_eq!((aql[0] & 0xff) as u16, HSA_PACKET_TYPE_KERNEL_DISPATCH);
        let decoded = amd_decode_aql_kernel_dispatch(&aql).unwrap();
        assert_eq!(decoded, spec);
        assert_eq!(amd_emit_aql_kernel_dispatch(&mut aql[..15], &spec), 0);

        let mut bar = [0u32; AQL_PACKET_DWORDS];
        assert_eq!(amd_emit_aql_barrier_and(&mut bar, &[1, 2, 0, 0, 0], 0x99), AQL_PACKET_DWORDS);
        assert_eq!((bar[0] & 0xff) as u16, HSA_PACKET_TYPE_BARRIER_AND);
        assert_eq!(bar[2], 1);
        assert_eq!(bar[4], 2);
        assert_eq!(bar[14], 0x99);

        let mut pm4 = [0u32; 16];
        assert_eq!(amd_emit_pm4_set_sh_reg(&mut pm4, 0x200, &[0xaa, 0xbb]), 4);
        assert_eq!(amd_emit_pm4_dispatch_direct(&mut pm4[4..], 8, 1, 1, 1), 5);
        assert_eq!(amd_emit_pm4_release_mem(&mut pm4[9..], PM4_EVENT_BOTTOM_OF_PIPE_TS, PM4_DATA_SEL_SEND_64, 0x10_0000, 42), 7);
        assert_eq!(amd_emit_pm4_wait_reg_mem(&mut [0u32; 7], PM4_WAIT_FUNC_GE, true, 0x10_0000, 42, 0xffff_ffff), 7);
        assert_eq!(amd_emit_pm4_set_sh_reg(&mut pm4, 0, &[]), 0);

        // SDMA copy bounds & > 4 MiB chunking
        let mut sdma = [0u32; SDMA_COPY_DWORDS * 3];
        assert_eq!(amd_emit_sdma_copy(&mut sdma, 0x1000, 0x2000, 0), 0);
        assert_eq!(amd_emit_sdma_copy(&mut sdma, 0x1000, 0x2000, MAX_SDMA_COPY_BYTES + 1), 0);
        assert_eq!(amd_emit_sdma_copy(&mut sdma, 0x1000, 0x2000, MAX_SDMA_COPY_BYTES), SDMA_COPY_DWORDS);
        assert_eq!(
            amd_emit_sdma_copy_chunked(&mut sdma, 0x1_0000_0000, 0x2_0000_0000, MAX_SDMA_COPY_BYTES * 2 + 4096),
            SDMA_COPY_DWORDS * 3
        );
        // Chunk 2 (at 8 MiB offset) carries remaining 4096 bytes -> count - 1 = 4095
        assert_eq!(sdma[SDMA_COPY_DWORDS * 2 + 1], 4095);
        assert_eq!(sdma[SDMA_COPY_DWORDS * 2 + 3], 0x0080_0000);
        // Too-short buffer returns 0 cleanly
        assert_eq!(amd_emit_sdma_copy_chunked(&mut sdma[..SDMA_COPY_DWORDS * 2], 0, 0x1000, MAX_SDMA_COPY_BYTES * 2 + 1), 0);

        let mut fill_buf = [0u32; SDMA_CONST_FILL_DWORDS];
        assert_eq!(amd_emit_sdma_const_fill(&mut fill_buf, 0x5000, 4096, 0xdead_beef), SDMA_CONST_FILL_DWORDS);
        assert_eq!(fill_buf[3], 0xdead_beef);
        assert_eq!(amd_emit_sdma_fence(&mut [0u32; 4], 0x6000, 77), 4);
        assert_eq!(amd_emit_sdma_nop(&mut [0u32; 3], 3), 3);
        assert_eq!(amd_emit_sdma_nop(&mut [0u32; 2], 3), 0);
    }
}
