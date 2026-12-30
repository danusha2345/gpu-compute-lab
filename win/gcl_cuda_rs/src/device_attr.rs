//! Universal `#![no_std]` CUDA device capability, hardware profile, property,
//! identity, P2P, occupancy, context-limit, context-local-storage, and
//! export-table `d408` device-digest module.
//!
//! Parameterized across NVIDIA (Turing, Ampere, Ada, Hopper, Blackwell),
//! Intel Xe, and AMD GFX via hardware profile structs — zero board-specific
//! hardcodes.

use crate::dev_arch::peer_p2p_supported_for_boot0;
use crate::spinlock::SpinLock;
use crate::xfer_plan::{GclRsPeerCapsIn, peer_can_access, peer_get_attribute};

pub const CUDA_SUCCESS: i32 = 0;
pub const CUDA_ERROR_INVALID_VALUE: i32 = 1;
pub const CUDA_ERROR_OUT_OF_MEMORY: i32 = 2;
pub const CUDA_ERROR_INVALID_DEVICE: i32 = 101;
pub const CUDA_ERROR_NOT_FOUND: i32 = 500;
pub const CUDA_ERROR_NOT_SUPPORTED: i32 = 801;

pub const PCI_VENDOR_NVIDIA: u16 = 0x10DE;
pub const PCI_VENDOR_AMD: u16 = 0x1002;
pub const PCI_VENDOR_INTEL: u16 = 0x8086;

pub const GCL_MAX_DEVS: usize = 64;
pub const GCL_MAX_LIMITS: usize = 16;
pub const GCL_MAX_CLS: usize = 1024;
pub const GCL_DEV_NAME_CAP: usize = 96;

/// Architecture family tag exposed in `GclHwProfile::arch_family`.
pub const ARCH_GENERIC: u32 = 0;
pub const ARCH_NVIDIA_TURING: u32 = 1;
pub const ARCH_NVIDIA_AMPERE_DC: u32 = 2;
pub const ARCH_NVIDIA_AMPERE_CONSUMER: u32 = 3;
pub const ARCH_NVIDIA_ADA: u32 = 4;
pub const ARCH_NVIDIA_HOPPER: u32 = 5;
pub const ARCH_NVIDIA_BLACKWELL_DC: u32 = 6;
pub const ARCH_NVIDIA_BLACKWELL_CONSUMER: u32 = 7;
pub const ARCH_INTEL_XE: u32 = 8;
pub const ARCH_AMD_GFX: u32 = 9;
pub const ARCH_NVIDIA_PASCAL_DC: u32 = 10;
pub const ARCH_NVIDIA_PASCAL: u32 = 11;
pub const ARCH_NVIDIA_VOLTA: u32 = 12;

/// Parameterized universal hardware profile resolved from `(vid, did, boot0)`
/// plus any live hardware-probed counts (`sm_count`, `l2_bytes`, `bus_width`).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GclHwProfile {
    pub vendor_id: u16,
    pub device_id: u16,
    pub arch_family: u32,
    pub cc_major: i32,
    pub cc_minor: i32,
    pub sm_count: i32,
    pub l2_bytes: i32,
    pub bus_width: i32,
    pub clk_khz: i32,
    pub mclk_khz: i32,
    pub max_threads_per_sm: i32,
    pub max_smem_per_sm: i32,
    pub max_smem_optin: i32,
    pub max_blocks_per_sm: i32,
    pub warp_size: i32,
    pub native_wavefront_size: i32,
    pub reserved_smem_per_block: i32,
    pub async_engine_count: i32,
    pub cluster_launch_supported: i32,
    pub tensor_core_gen: i32,
    pub fp8_supported: i32,
    pub fp4_supported: i32,
    pub default_vram_bytes: u64,
    pub dev_name: [u8; GCL_DEV_NAME_CAP],
}

impl GclHwProfile {
    pub const fn zeroed() -> Self {
        Self {
            vendor_id: 0,
            device_id: 0,
            arch_family: ARCH_GENERIC,
            cc_major: 0,
            cc_minor: 0,
            sm_count: 0,
            l2_bytes: 0,
            bus_width: 0,
            clk_khz: 0,
            mclk_khz: 0,
            max_threads_per_sm: 0,
            max_smem_per_sm: 0,
            max_smem_optin: 0,
            max_blocks_per_sm: 0,
            warp_size: 32,
            native_wavefront_size: 32,
            reserved_smem_per_block: 1024,
            async_engine_count: 2,
            cluster_launch_supported: 0,
            tensor_core_gen: 0,
            fp8_supported: 0,
            fp4_supported: 0,
            default_vram_bytes: 0,
            dev_name: [0u8; GCL_DEV_NAME_CAP],
        }
    }
}

/// Compact per-device capability snapshot passed by `gcl_nvcuda.c` into
/// `gcl_rs_device_get_attribute` and `gcl_rs_device_get_properties`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GclDeviceCaps {
    pub clk_khz: i32,
    pub mclk_khz: i32,
    pub sm_count: i32,
    pub bus_width: i32,
    pub l2_bytes: i32,
    pub max_threads_per_sm: i32,
    pub max_smem_per_sm: i32,
    pub max_smem_optin: i32,
    pub max_blocks_per_sm: i32,
    pub cc_major: i32,
    pub cc_minor: i32,
    pub vendor_id: u16,
    pub device_id: u16,
    pub bdf: u32,
}

/// CUDA `CUdevprop_st` ABI-compatible struct (14 `i32`s = 56 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct GclDevProp {
    pub max_threads_per_block: i32,
    pub max_threads_dim: [i32; 3],
    pub max_grid_size: [i32; 3],
    pub shared_mem_per_block: i32,
    pub total_constant_memory: i32,
    pub simd_width: i32,
    pub mem_pitch: i32,
    pub regs_per_block: i32,
    pub clock_rate: i32,
    pub texture_align: i32,
}

const _: () = {
    assert!(core::mem::size_of::<GclHwProfile>() == 192);
    assert!(core::mem::size_of::<GclDeviceCaps>() == 52);
    assert!(core::mem::size_of::<GclDevProp>() == 56);
};

/// Parameterized SM/EU/CU microarchitecture limits table.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ArchLimits {
    pub arch_family: u32,
    pub cc_major: i32,
    pub cc_minor: i32,
    pub max_threads_per_sm: i32,
    pub max_smem_per_sm: i32,
    pub max_smem_optin: i32,
    pub max_blocks_per_sm: i32,
    pub native_wavefront_size: i32,
    pub cluster_launch_supported: i32,
    pub tensor_core_gen: i32,
    pub fp8_supported: i32,
    pub fp4_supported: i32,
}

const LIMITS_PASCAL_DC: ArchLimits = ArchLimits {
    arch_family: ARCH_NVIDIA_PASCAL_DC,
    cc_major: 6,
    cc_minor: 0,
    max_threads_per_sm: 2048,
    max_smem_per_sm: 65_536,
    max_smem_optin: 49_152,
    max_blocks_per_sm: 32,
    native_wavefront_size: 32,
    cluster_launch_supported: 0,
    tensor_core_gen: 0,
    fp8_supported: 0,
    fp4_supported: 0,
};

const LIMITS_PASCAL: ArchLimits = ArchLimits {
    arch_family: ARCH_NVIDIA_PASCAL,
    cc_major: 6,
    cc_minor: 1,
    max_threads_per_sm: 2048,
    max_smem_per_sm: 98_304,
    max_smem_optin: 49_152,
    max_blocks_per_sm: 32,
    native_wavefront_size: 32,
    cluster_launch_supported: 0,
    tensor_core_gen: 0,
    fp8_supported: 0,
    fp4_supported: 0,
};

const LIMITS_VOLTA: ArchLimits = ArchLimits {
    arch_family: ARCH_NVIDIA_VOLTA,
    cc_major: 7,
    cc_minor: 0,
    max_threads_per_sm: 2048,
    max_smem_per_sm: 98_304,
    max_smem_optin: 98_304,
    max_blocks_per_sm: 32,
    native_wavefront_size: 32,
    cluster_launch_supported: 0,
    tensor_core_gen: 1,
    fp8_supported: 0,
    fp4_supported: 0,
};

const LIMITS_TURING: ArchLimits = ArchLimits {
    arch_family: ARCH_NVIDIA_TURING,
    cc_major: 7,
    cc_minor: 5,
    max_threads_per_sm: 1024,
    max_smem_per_sm: 65_536,
    max_smem_optin: 65_536,
    max_blocks_per_sm: 16,
    native_wavefront_size: 32,
    cluster_launch_supported: 0,
    tensor_core_gen: 2,
    fp8_supported: 0,
    fp4_supported: 0,
};

const LIMITS_AMPERE_DC: ArchLimits = ArchLimits {
    arch_family: ARCH_NVIDIA_AMPERE_DC,
    cc_major: 8,
    cc_minor: 0,
    max_threads_per_sm: 2048,
    max_smem_per_sm: 167_936,
    max_smem_optin: 166_912,
    max_blocks_per_sm: 32,
    native_wavefront_size: 32,
    cluster_launch_supported: 0,
    tensor_core_gen: 3,
    fp8_supported: 0,
    fp4_supported: 0,
};

const LIMITS_AMPERE_CONSUMER: ArchLimits = ArchLimits {
    arch_family: ARCH_NVIDIA_AMPERE_CONSUMER,
    cc_major: 8,
    cc_minor: 6,
    max_threads_per_sm: 1536,
    max_smem_per_sm: 102_400,
    max_smem_optin: 101_376,
    max_blocks_per_sm: 16,
    native_wavefront_size: 32,
    cluster_launch_supported: 0,
    tensor_core_gen: 3,
    fp8_supported: 0,
    fp4_supported: 0,
};

const LIMITS_ADA: ArchLimits = ArchLimits {
    arch_family: ARCH_NVIDIA_ADA,
    cc_major: 8,
    cc_minor: 9,
    max_threads_per_sm: 1536,
    max_smem_per_sm: 102_400,
    max_smem_optin: 101_376,
    max_blocks_per_sm: 24,
    native_wavefront_size: 32,
    cluster_launch_supported: 0,
    tensor_core_gen: 4,
    fp8_supported: 1,
    fp4_supported: 0,
};

const LIMITS_HOPPER: ArchLimits = ArchLimits {
    arch_family: ARCH_NVIDIA_HOPPER,
    cc_major: 9,
    cc_minor: 0,
    max_threads_per_sm: 2048,
    max_smem_per_sm: 233_472,
    max_smem_optin: 232_448,
    max_blocks_per_sm: 32,
    native_wavefront_size: 32,
    cluster_launch_supported: 1,
    tensor_core_gen: 4,
    fp8_supported: 1,
    fp4_supported: 0,
};

const LIMITS_BLACKWELL_DC: ArchLimits = ArchLimits {
    arch_family: ARCH_NVIDIA_BLACKWELL_DC,
    cc_major: 10,
    cc_minor: 0,
    max_threads_per_sm: 2048,
    max_smem_per_sm: 233_472,
    max_smem_optin: 232_448,
    max_blocks_per_sm: 32,
    native_wavefront_size: 32,
    cluster_launch_supported: 1,
    tensor_core_gen: 5,
    fp8_supported: 1,
    fp4_supported: 1,
};

const LIMITS_BLACKWELL_CONSUMER: ArchLimits = ArchLimits {
    arch_family: ARCH_NVIDIA_BLACKWELL_CONSUMER,
    cc_major: 12,
    cc_minor: 0,
    max_threads_per_sm: 1536,
    max_smem_per_sm: 102_400,
    max_smem_optin: 101_376,
    max_blocks_per_sm: 24,
    native_wavefront_size: 32,
    cluster_launch_supported: 1,
    tensor_core_gen: 5,
    fp8_supported: 1,
    fp4_supported: 1,
};

const LIMITS_INTEL_XE: ArchLimits = ArchLimits {
    arch_family: ARCH_INTEL_XE,
    cc_major: 8,
    cc_minor: 0,
    max_threads_per_sm: 1024,
    max_smem_per_sm: 131_072,
    max_smem_optin: 131_072,
    max_blocks_per_sm: 16,
    native_wavefront_size: 16,
    cluster_launch_supported: 0,
    tensor_core_gen: 0,
    fp8_supported: 0,
    fp4_supported: 0,
};

const LIMITS_AMD_GFX: ArchLimits = ArchLimits {
    arch_family: ARCH_AMD_GFX,
    cc_major: 8,
    cc_minor: 0,
    max_threads_per_sm: 2048,
    max_smem_per_sm: 65_536,
    max_smem_optin: 65_536,
    max_blocks_per_sm: 32,
    native_wavefront_size: 64,
    cluster_launch_supported: 0,
    tensor_core_gen: 0,
    fp8_supported: 0,
    fp4_supported: 0,
};

const LIMITS_GENERIC: ArchLimits = ArchLimits {
    arch_family: ARCH_GENERIC,
    cc_major: 8,
    cc_minor: 6,
    max_threads_per_sm: 1536,
    max_smem_per_sm: 102_400,
    max_smem_optin: 101_376,
    max_blocks_per_sm: 16,
    native_wavefront_size: 32,
    cluster_launch_supported: 0,
    tensor_core_gen: 0,
    fp8_supported: 0,
    fp4_supported: 0,
};

/// Parameterized PCI SKU descriptor (vendor-neutral across NVIDIA, Intel Xe, AMD GFX).
#[derive(Copy, Clone, Debug)]
struct PciSkuDesc {
    vid: u16,
    did: u16,
    name: &'static [u8],
    limits: ArchLimits,
    sm_count: i32,
    l2_bytes: i32,
    bus_width: i32,
    clk_khz: i32,
    mclk_khz: i32,
}

const PCI_SKU_TABLE: &[PciSkuDesc] = &[
    // NVIDIA Pascal (sm_60 / sm_61)
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x15F7, name: b"NVIDIA Tesla P100 PCIe 12GB", limits: LIMITS_PASCAL_DC, sm_count: 56, l2_bytes: 3_145_728, bus_width: 3072, clk_khz: 1_328_000, mclk_khz: 715_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x15F8, name: b"NVIDIA Tesla P100 PCIe 16GB", limits: LIMITS_PASCAL_DC, sm_count: 56, l2_bytes: 4_194_304, bus_width: 4096, clk_khz: 1_328_000, mclk_khz: 715_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x15F9, name: b"NVIDIA Tesla P100 SXM2 16GB", limits: LIMITS_PASCAL_DC, sm_count: 56, l2_bytes: 4_194_304, bus_width: 4096, clk_khz: 1_480_000, mclk_khz: 715_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1B00, name: b"NVIDIA TITAN X (Pascal)", limits: LIMITS_PASCAL, sm_count: 28, l2_bytes: 3_145_728, bus_width: 384, clk_khz: 1_531_000, mclk_khz: 5_005_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1B02, name: b"NVIDIA TITAN Xp", limits: LIMITS_PASCAL, sm_count: 30, l2_bytes: 3_145_728, bus_width: 384, clk_khz: 1_582_000, mclk_khz: 5_705_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1B06, name: b"NVIDIA GeForce GTX 1080 Ti", limits: LIMITS_PASCAL, sm_count: 28, l2_bytes: 2_883_584, bus_width: 352, clk_khz: 1_582_000, mclk_khz: 5_505_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1B38, name: b"NVIDIA Tesla P40", limits: LIMITS_PASCAL, sm_count: 30, l2_bytes: 3_145_728, bus_width: 384, clk_khz: 1_531_000, mclk_khz: 3_615_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1B80, name: b"NVIDIA GeForce GTX 1080", limits: LIMITS_PASCAL, sm_count: 20, l2_bytes: 2_097_152, bus_width: 256, clk_khz: 1_733_000, mclk_khz: 5_005_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1B81, name: b"NVIDIA GeForce GTX 1070", limits: LIMITS_PASCAL, sm_count: 15, l2_bytes: 2_097_152, bus_width: 256, clk_khz: 1_683_000, mclk_khz: 4_004_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1B82, name: b"NVIDIA GeForce GTX 1070 Ti", limits: LIMITS_PASCAL, sm_count: 19, l2_bytes: 2_097_152, bus_width: 256, clk_khz: 1_683_000, mclk_khz: 4_004_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1BB3, name: b"NVIDIA Tesla P4", limits: LIMITS_PASCAL, sm_count: 20, l2_bytes: 2_097_152, bus_width: 256, clk_khz: 1_113_000, mclk_khz: 3_003_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1C02, name: b"NVIDIA GeForce GTX 1060 3GB", limits: LIMITS_PASCAL, sm_count: 9, l2_bytes: 1_572_864, bus_width: 192, clk_khz: 1_708_000, mclk_khz: 4_004_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1C03, name: b"NVIDIA GeForce GTX 1060 6GB", limits: LIMITS_PASCAL, sm_count: 10, l2_bytes: 1_572_864, bus_width: 192, clk_khz: 1_708_000, mclk_khz: 4_004_000 },
    // NVIDIA Volta (sm_70)
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1D81, name: b"NVIDIA TITAN V", limits: LIMITS_VOLTA, sm_count: 80, l2_bytes: 4_718_592, bus_width: 3072, clk_khz: 1_455_000, mclk_khz: 850_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1DB1, name: b"NVIDIA Tesla V100 SXM2 16GB", limits: LIMITS_VOLTA, sm_count: 80, l2_bytes: 6_291_456, bus_width: 4096, clk_khz: 1_530_000, mclk_khz: 877_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1DB4, name: b"NVIDIA Tesla V100 PCIe 16GB", limits: LIMITS_VOLTA, sm_count: 80, l2_bytes: 6_291_456, bus_width: 4096, clk_khz: 1_380_000, mclk_khz: 877_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1DB5, name: b"NVIDIA Tesla V100 SXM2 32GB", limits: LIMITS_VOLTA, sm_count: 80, l2_bytes: 6_291_456, bus_width: 4096, clk_khz: 1_530_000, mclk_khz: 877_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1DB6, name: b"NVIDIA Tesla V100 PCIe 32GB", limits: LIMITS_VOLTA, sm_count: 80, l2_bytes: 6_291_456, bus_width: 4096, clk_khz: 1_380_000, mclk_khz: 877_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1DBA, name: b"NVIDIA Quadro GV100", limits: LIMITS_VOLTA, sm_count: 80, l2_bytes: 6_291_456, bus_width: 4096, clk_khz: 1_627_000, mclk_khz: 850_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1DF6, name: b"NVIDIA Tesla V100S PCIe 32GB", limits: LIMITS_VOLTA, sm_count: 80, l2_bytes: 6_291_456, bus_width: 4096, clk_khz: 1_601_000, mclk_khz: 1_107_000 },
    // NVIDIA Turing (sm_75)
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1E02, name: b"NVIDIA TITAN RTX", limits: LIMITS_TURING, sm_count: 72, l2_bytes: 6_291_456, bus_width: 384, clk_khz: 1_770_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1E04, name: b"NVIDIA GeForce RTX 2080 Ti", limits: LIMITS_TURING, sm_count: 68, l2_bytes: 5_767_168, bus_width: 352, clk_khz: 1_545_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1E07, name: b"NVIDIA GeForce RTX 2080 Ti", limits: LIMITS_TURING, sm_count: 68, l2_bytes: 5_767_168, bus_width: 352, clk_khz: 1_545_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1E30, name: b"NVIDIA Quadro RTX 6000", limits: LIMITS_TURING, sm_count: 72, l2_bytes: 6_291_456, bus_width: 384, clk_khz: 1_770_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1E78, name: b"NVIDIA Quadro RTX 8000", limits: LIMITS_TURING, sm_count: 72, l2_bytes: 6_291_456, bus_width: 384, clk_khz: 1_770_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1E81, name: b"NVIDIA GeForce RTX 2080 SUPER", limits: LIMITS_TURING, sm_count: 48, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_815_000, mclk_khz: 7_750_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1E82, name: b"NVIDIA GeForce RTX 2080", limits: LIMITS_TURING, sm_count: 46, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_710_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1E87, name: b"NVIDIA GeForce RTX 2080", limits: LIMITS_TURING, sm_count: 46, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_710_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1E84, name: b"NVIDIA GeForce RTX 2070 SUPER", limits: LIMITS_TURING, sm_count: 40, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_770_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1E89, name: b"NVIDIA GeForce RTX 2060", limits: LIMITS_TURING, sm_count: 30, l2_bytes: 3_145_728, bus_width: 192, clk_khz: 1_680_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1EB0, name: b"NVIDIA Quadro RTX 5000", limits: LIMITS_TURING, sm_count: 48, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_815_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1EB1, name: b"NVIDIA Quadro RTX 4000", limits: LIMITS_TURING, sm_count: 36, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_545_000, mclk_khz: 6_500_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1EB8, name: b"NVIDIA Tesla T4", limits: LIMITS_TURING, sm_count: 40, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_590_000, mclk_khz: 5_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1F02, name: b"NVIDIA GeForce RTX 2070", limits: LIMITS_TURING, sm_count: 36, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_620_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1F07, name: b"NVIDIA GeForce RTX 2070", limits: LIMITS_TURING, sm_count: 36, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_620_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1F06, name: b"NVIDIA GeForce RTX 2060 SUPER", limits: LIMITS_TURING, sm_count: 34, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_650_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1F08, name: b"NVIDIA GeForce RTX 2060", limits: LIMITS_TURING, sm_count: 30, l2_bytes: 3_145_728, bus_width: 192, clk_khz: 1_680_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1F0A, name: b"NVIDIA GeForce GTX 1650", limits: LIMITS_TURING, sm_count: 14, l2_bytes: 1_048_576, bus_width: 128, clk_khz: 1_665_000, mclk_khz: 6_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x1F82, name: b"NVIDIA GeForce GTX 1650", limits: LIMITS_TURING, sm_count: 14, l2_bytes: 1_048_576, bus_width: 128, clk_khz: 1_665_000, mclk_khz: 6_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2182, name: b"NVIDIA GeForce GTX 1660 Ti", limits: LIMITS_TURING, sm_count: 24, l2_bytes: 1_572_864, bus_width: 192, clk_khz: 1_770_000, mclk_khz: 6_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2184, name: b"NVIDIA GeForce GTX 1660", limits: LIMITS_TURING, sm_count: 22, l2_bytes: 1_572_864, bus_width: 192, clk_khz: 1_785_000, mclk_khz: 4_001_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2187, name: b"NVIDIA GeForce GTX 1650 SUPER", limits: LIMITS_TURING, sm_count: 20, l2_bytes: 1_048_576, bus_width: 128, clk_khz: 1_725_000, mclk_khz: 6_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x21C4, name: b"NVIDIA GeForce GTX 1660 SUPER", limits: LIMITS_TURING, sm_count: 22, l2_bytes: 1_572_864, bus_width: 192, clk_khz: 1_785_000, mclk_khz: 7_000_000 },
    // NVIDIA Ampere Datacenter (sm_80)
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x20B0, name: b"NVIDIA A100", limits: LIMITS_AMPERE_DC, sm_count: 108, l2_bytes: 41_943_040, bus_width: 5120, clk_khz: 1_410_000, mclk_khz: 1_215_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x20F1, name: b"NVIDIA A100", limits: LIMITS_AMPERE_DC, sm_count: 108, l2_bytes: 41_943_040, bus_width: 5120, clk_khz: 1_410_000, mclk_khz: 1_215_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x20B2, name: b"NVIDIA A100 80GB", limits: LIMITS_AMPERE_DC, sm_count: 108, l2_bytes: 41_943_040, bus_width: 5120, clk_khz: 1_410_000, mclk_khz: 1_593_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x20B5, name: b"NVIDIA A100 80GB", limits: LIMITS_AMPERE_DC, sm_count: 108, l2_bytes: 41_943_040, bus_width: 5120, clk_khz: 1_410_000, mclk_khz: 1_593_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x20B7, name: b"NVIDIA A30", limits: LIMITS_AMPERE_DC, sm_count: 56, l2_bytes: 25_165_824, bus_width: 3072, clk_khz: 1_440_000, mclk_khz: 1_215_000 },
    // NVIDIA Ampere Consumer / Workstation (sm_86)
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2204, name: b"NVIDIA GeForce RTX 3090", limits: LIMITS_AMPERE_CONSUMER, sm_count: 82, l2_bytes: 6_291_456, bus_width: 384, clk_khz: 1_695_000, mclk_khz: 9_751_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2203, name: b"NVIDIA GeForce RTX 3090 Ti", limits: LIMITS_AMPERE_CONSUMER, sm_count: 84, l2_bytes: 6_291_456, bus_width: 384, clk_khz: 1_860_000, mclk_khz: 10_501_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2208, name: b"NVIDIA GeForce RTX 3080 Ti", limits: LIMITS_AMPERE_CONSUMER, sm_count: 80, l2_bytes: 6_291_456, bus_width: 384, clk_khz: 1_665_000, mclk_khz: 9_501_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2206, name: b"NVIDIA GeForce RTX 3080", limits: LIMITS_AMPERE_CONSUMER, sm_count: 68, l2_bytes: 5_242_880, bus_width: 320, clk_khz: 1_710_000, mclk_khz: 9_501_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2216, name: b"NVIDIA GeForce RTX 3080", limits: LIMITS_AMPERE_CONSUMER, sm_count: 68, l2_bytes: 5_242_880, bus_width: 320, clk_khz: 1_710_000, mclk_khz: 9_501_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x220A, name: b"NVIDIA GeForce RTX 3080 12GB", limits: LIMITS_AMPERE_CONSUMER, sm_count: 70, l2_bytes: 6_291_456, bus_width: 384, clk_khz: 1_710_000, mclk_khz: 9_501_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2482, name: b"NVIDIA GeForce RTX 3070 Ti", limits: LIMITS_AMPERE_CONSUMER, sm_count: 48, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_770_000, mclk_khz: 9_501_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2484, name: b"NVIDIA GeForce RTX 3070", limits: LIMITS_AMPERE_CONSUMER, sm_count: 46, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_725_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2488, name: b"NVIDIA GeForce RTX 3070", limits: LIMITS_AMPERE_CONSUMER, sm_count: 46, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_725_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2486, name: b"NVIDIA GeForce RTX 3060 Ti", limits: LIMITS_AMPERE_CONSUMER, sm_count: 38, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_665_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2489, name: b"NVIDIA GeForce RTX 3060 Ti", limits: LIMITS_AMPERE_CONSUMER, sm_count: 38, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_665_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x24C9, name: b"NVIDIA GeForce RTX 3060 Ti", limits: LIMITS_AMPERE_CONSUMER, sm_count: 38, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_665_000, mclk_khz: 9_501_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2487, name: b"NVIDIA GeForce RTX 3060", limits: LIMITS_AMPERE_CONSUMER, sm_count: 28, l2_bytes: 3_145_728, bus_width: 192, clk_khz: 1_777_000, mclk_khz: 7_500_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2503, name: b"NVIDIA GeForce RTX 3060", limits: LIMITS_AMPERE_CONSUMER, sm_count: 28, l2_bytes: 3_145_728, bus_width: 192, clk_khz: 1_777_000, mclk_khz: 7_500_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2504, name: b"NVIDIA GeForce RTX 3060", limits: LIMITS_AMPERE_CONSUMER, sm_count: 28, l2_bytes: 3_145_728, bus_width: 192, clk_khz: 1_777_000, mclk_khz: 7_500_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2507, name: b"NVIDIA GeForce RTX 3050", limits: LIMITS_AMPERE_CONSUMER, sm_count: 20, l2_bytes: 2_097_152, bus_width: 128, clk_khz: 1_777_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2508, name: b"NVIDIA GeForce RTX 3050", limits: LIMITS_AMPERE_CONSUMER, sm_count: 20, l2_bytes: 2_097_152, bus_width: 128, clk_khz: 1_777_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2582, name: b"NVIDIA GeForce RTX 3050", limits: LIMITS_AMPERE_CONSUMER, sm_count: 18, l2_bytes: 2_097_152, bus_width: 96, clk_khz: 1_470_000, mclk_khz: 7_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2230, name: b"NVIDIA RTX A6000", limits: LIMITS_AMPERE_CONSUMER, sm_count: 84, l2_bytes: 6_291_456, bus_width: 384, clk_khz: 1_800_000, mclk_khz: 8_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2231, name: b"NVIDIA RTX A5000", limits: LIMITS_AMPERE_CONSUMER, sm_count: 64, l2_bytes: 6_291_456, bus_width: 384, clk_khz: 1_695_000, mclk_khz: 8_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2232, name: b"NVIDIA RTX A4500", limits: LIMITS_AMPERE_CONSUMER, sm_count: 56, l2_bytes: 6_291_456, bus_width: 320, clk_khz: 1_650_000, mclk_khz: 8_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2235, name: b"NVIDIA A40", limits: LIMITS_AMPERE_CONSUMER, sm_count: 84, l2_bytes: 6_291_456, bus_width: 384, clk_khz: 1_740_000, mclk_khz: 7_250_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2236, name: b"NVIDIA A10", limits: LIMITS_AMPERE_CONSUMER, sm_count: 72, l2_bytes: 6_291_456, bus_width: 384, clk_khz: 1_695_000, mclk_khz: 6_251_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2237, name: b"NVIDIA A10G", limits: LIMITS_AMPERE_CONSUMER, sm_count: 80, l2_bytes: 6_291_456, bus_width: 384, clk_khz: 1_710_000, mclk_khz: 6_251_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x24B0, name: b"NVIDIA RTX A4000", limits: LIMITS_AMPERE_CONSUMER, sm_count: 48, l2_bytes: 4_194_304, bus_width: 256, clk_khz: 1_560_000, mclk_khz: 7_000_000 },
    // NVIDIA Hopper (sm_90)
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2321, name: b"NVIDIA H100 NVL", limits: LIMITS_HOPPER, sm_count: 132, l2_bytes: 52_428_800, bus_width: 6144, clk_khz: 1_785_000, mclk_khz: 2_619_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2330, name: b"NVIDIA H100", limits: LIMITS_HOPPER, sm_count: 132, l2_bytes: 52_428_800, bus_width: 5120, clk_khz: 1_830_000, mclk_khz: 2_619_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2331, name: b"NVIDIA H100 PCIe", limits: LIMITS_HOPPER, sm_count: 114, l2_bytes: 52_428_800, bus_width: 5120, clk_khz: 1_755_000, mclk_khz: 1_593_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2335, name: b"NVIDIA H200 SXM", limits: LIMITS_HOPPER, sm_count: 132, l2_bytes: 52_428_800, bus_width: 6144, clk_khz: 1_980_000, mclk_khz: 3_201_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x233B, name: b"NVIDIA H200 NVL", limits: LIMITS_HOPPER, sm_count: 132, l2_bytes: 52_428_800, bus_width: 6144, clk_khz: 1_785_000, mclk_khz: 3_201_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2342, name: b"NVIDIA GH200", limits: LIMITS_HOPPER, sm_count: 132, l2_bytes: 52_428_800, bus_width: 6144, clk_khz: 1_980_000, mclk_khz: 2_619_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2348, name: b"NVIDIA GH200", limits: LIMITS_HOPPER, sm_count: 132, l2_bytes: 52_428_800, bus_width: 6144, clk_khz: 1_980_000, mclk_khz: 3_201_000 },
    // NVIDIA Ada Lovelace (sm_89)
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2684, name: b"NVIDIA GeForce RTX 4090", limits: LIMITS_ADA, sm_count: 128, l2_bytes: 75_497_472, bus_width: 384, clk_khz: 2_520_000, mclk_khz: 10_501_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2685, name: b"NVIDIA GeForce RTX 4090 D", limits: LIMITS_ADA, sm_count: 114, l2_bytes: 75_497_472, bus_width: 384, clk_khz: 2_520_000, mclk_khz: 10_501_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x26B1, name: b"NVIDIA RTX 6000 Ada", limits: LIMITS_ADA, sm_count: 142, l2_bytes: 100_663_296, bus_width: 384, clk_khz: 2_505_000, mclk_khz: 10_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x26B2, name: b"NVIDIA RTX 5000 Ada", limits: LIMITS_ADA, sm_count: 100, l2_bytes: 67_108_864, bus_width: 256, clk_khz: 2_550_000, mclk_khz: 9_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x26B3, name: b"NVIDIA RTX 4500 Ada", limits: LIMITS_ADA, sm_count: 60, l2_bytes: 50_331_648, bus_width: 192, clk_khz: 2_580_000, mclk_khz: 9_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x26B5, name: b"NVIDIA L40", limits: LIMITS_ADA, sm_count: 142, l2_bytes: 100_663_296, bus_width: 384, clk_khz: 2_490_000, mclk_khz: 9_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x26B9, name: b"NVIDIA L40S", limits: LIMITS_ADA, sm_count: 142, l2_bytes: 100_663_296, bus_width: 384, clk_khz: 2_520_000, mclk_khz: 9_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2702, name: b"NVIDIA GeForce RTX 4080 SUPER", limits: LIMITS_ADA, sm_count: 80, l2_bytes: 67_108_864, bus_width: 256, clk_khz: 2_550_000, mclk_khz: 11_500_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2704, name: b"NVIDIA GeForce RTX 4080", limits: LIMITS_ADA, sm_count: 76, l2_bytes: 67_108_864, bus_width: 256, clk_khz: 2_505_000, mclk_khz: 11_200_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2705, name: b"NVIDIA GeForce RTX 4070 Ti SUPER", limits: LIMITS_ADA, sm_count: 66, l2_bytes: 50_331_648, bus_width: 256, clk_khz: 2_610_000, mclk_khz: 10_501_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2782, name: b"NVIDIA GeForce RTX 4070 Ti", limits: LIMITS_ADA, sm_count: 60, l2_bytes: 50_331_648, bus_width: 192, clk_khz: 2_610_000, mclk_khz: 10_501_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2783, name: b"NVIDIA GeForce RTX 4070 SUPER", limits: LIMITS_ADA, sm_count: 56, l2_bytes: 50_331_648, bus_width: 192, clk_khz: 2_475_000, mclk_khz: 10_501_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2786, name: b"NVIDIA GeForce RTX 4070", limits: LIMITS_ADA, sm_count: 46, l2_bytes: 37_748_736, bus_width: 192, clk_khz: 2_475_000, mclk_khz: 10_501_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x27B0, name: b"NVIDIA RTX 4000 Ada", limits: LIMITS_ADA, sm_count: 48, l2_bytes: 50_331_648, bus_width: 160, clk_khz: 2_175_000, mclk_khz: 9_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x27B2, name: b"NVIDIA RTX 4000 Ada", limits: LIMITS_ADA, sm_count: 48, l2_bytes: 50_331_648, bus_width: 160, clk_khz: 2_175_000, mclk_khz: 9_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x27B8, name: b"NVIDIA L4", limits: LIMITS_ADA, sm_count: 58, l2_bytes: 50_331_648, bus_width: 192, clk_khz: 2_040_000, mclk_khz: 6_250_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2803, name: b"NVIDIA GeForce RTX 4060 Ti", limits: LIMITS_ADA, sm_count: 34, l2_bytes: 33_554_432, bus_width: 128, clk_khz: 2_535_000, mclk_khz: 9_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2805, name: b"NVIDIA GeForce RTX 4060 Ti", limits: LIMITS_ADA, sm_count: 34, l2_bytes: 33_554_432, bus_width: 128, clk_khz: 2_535_000, mclk_khz: 9_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2882, name: b"NVIDIA GeForce RTX 4060", limits: LIMITS_ADA, sm_count: 24, l2_bytes: 25_165_824, bus_width: 128, clk_khz: 2_460_000, mclk_khz: 8_500_000 },
    // NVIDIA Blackwell (sm_100 / sm_120)
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2900, name: b"NVIDIA B100", limits: LIMITS_BLACKWELL_DC, sm_count: 132, l2_bytes: 100_663_296, bus_width: 8192, clk_khz: 1_837_000, mclk_khz: 4_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2901, name: b"NVIDIA B200", limits: LIMITS_BLACKWELL_DC, sm_count: 148, l2_bytes: 100_663_296, bus_width: 8192, clk_khz: 1_965_000, mclk_khz: 4_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2941, name: b"NVIDIA B200", limits: LIMITS_BLACKWELL_DC, sm_count: 148, l2_bytes: 100_663_296, bus_width: 8192, clk_khz: 1_965_000, mclk_khz: 4_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x29C0, name: b"NVIDIA GB200", limits: LIMITS_BLACKWELL_DC, sm_count: 148, l2_bytes: 100_663_296, bus_width: 8192, clk_khz: 2_062_000, mclk_khz: 4_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2B85, name: b"NVIDIA GeForce RTX 5090", limits: LIMITS_BLACKWELL_CONSUMER, sm_count: 170, l2_bytes: 100_663_296, bus_width: 512, clk_khz: 2_407_000, mclk_khz: 14_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2B87, name: b"NVIDIA GeForce RTX 5090 D", limits: LIMITS_BLACKWELL_CONSUMER, sm_count: 170, l2_bytes: 100_663_296, bus_width: 512, clk_khz: 2_407_000, mclk_khz: 14_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2BB1, name: b"NVIDIA RTX PRO 6000 Blackwell", limits: LIMITS_BLACKWELL_CONSUMER, sm_count: 188, l2_bytes: 134_217_728, bus_width: 512, clk_khz: 2_617_000, mclk_khz: 14_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2BB5, name: b"NVIDIA RTX PRO 6000 Blackwell", limits: LIMITS_BLACKWELL_CONSUMER, sm_count: 188, l2_bytes: 134_217_728, bus_width: 512, clk_khz: 2_617_000, mclk_khz: 14_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2C02, name: b"NVIDIA GeForce RTX 5080", limits: LIMITS_BLACKWELL_CONSUMER, sm_count: 84, l2_bytes: 67_108_864, bus_width: 256, clk_khz: 2_617_000, mclk_khz: 15_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2C05, name: b"NVIDIA GeForce RTX 5070 Ti", limits: LIMITS_BLACKWELL_CONSUMER, sm_count: 70, l2_bytes: 50_331_648, bus_width: 256, clk_khz: 2_452_000, mclk_khz: 14_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_NVIDIA, did: 0x2F04, name: b"NVIDIA GeForce RTX 5070", limits: LIMITS_BLACKWELL_CONSUMER, sm_count: 48, l2_bytes: 50_331_648, bus_width: 192, clk_khz: 2_512_000, mclk_khz: 14_000_000 },
    // Intel Xe (Arc Alchemist / Battlemage / Data Center Max)
    PciSkuDesc { vid: PCI_VENDOR_INTEL, did: 0x56A0, name: b"Intel Arc A770", limits: LIMITS_INTEL_XE, sm_count: 32, l2_bytes: 16_777_216, bus_width: 256, clk_khz: 2_100_000, mclk_khz: 8_750_000 },
    PciSkuDesc { vid: PCI_VENDOR_INTEL, did: 0x56A1, name: b"Intel Arc A750", limits: LIMITS_INTEL_XE, sm_count: 28, l2_bytes: 16_777_216, bus_width: 256, clk_khz: 2_050_000, mclk_khz: 8_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_INTEL, did: 0xE20B, name: b"Intel Arc B580", limits: LIMITS_INTEL_XE, sm_count: 20, l2_bytes: 18_874_368, bus_width: 192, clk_khz: 2_670_000, mclk_khz: 9_500_000 },
    PciSkuDesc { vid: PCI_VENDOR_INTEL, did: 0x0BD5, name: b"Intel Data Center GPU Max 1550", limits: LIMITS_INTEL_XE, sm_count: 128, l2_bytes: 427_819_008, bus_width: 8192, clk_khz: 1_600_000, mclk_khz: 1_600_000 },
    // AMD GFX (RDNA3 / RDNA4 / CDNA3)
    PciSkuDesc { vid: PCI_VENDOR_AMD, did: 0x744C, name: b"AMD Radeon RX 7900 XTX", limits: LIMITS_AMD_GFX, sm_count: 96, l2_bytes: 6_291_456, bus_width: 384, clk_khz: 2_500_000, mclk_khz: 10_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_AMD, did: 0x7550, name: b"AMD Radeon RX 9070 XT", limits: LIMITS_AMD_GFX, sm_count: 64, l2_bytes: 8_388_608, bus_width: 256, clk_khz: 2_970_000, mclk_khz: 10_000_000 },
    PciSkuDesc { vid: PCI_VENDOR_AMD, did: 0x74A1, name: b"AMD Instinct MI300X", limits: LIMITS_AMD_GFX, sm_count: 304, l2_bytes: 33_554_432, bus_width: 8192, clk_khz: 2_100_000, mclk_khz: 2_600_000 },
];

const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

fn push_bytes(out: &mut [u8], pos: &mut usize, src: &[u8]) {
    if out.is_empty() {
        return;
    }
    let max_write = out.len() - 1;
    for &b in src {
        if *pos >= max_write {
            break;
        }
        out[*pos] = b;
        *pos += 1;
    }
}

fn push_hex(out: &mut [u8], pos: &mut usize, val: u32, digits: u32) {
    let mut i = digits;
    while i > 0 {
        i -= 1;
        let nib = ((val >> (i * 4)) & 0xF) as usize;
        push_bytes(out, pos, &[HEX_UPPER[nib]]);
    }
}

/// Classifies microarchitecture limits from `NV_PMC_BOOT_0` (NVIDIA) or vendor ID (Intel/AMD).
pub const fn arch_limits_for_hw(vid: u16, boot0: u32) -> ArchLimits {
    if vid == PCI_VENDOR_INTEL {
        return LIMITS_INTEL_XE;
    }
    if vid == PCI_VENDOR_AMD {
        return LIMITS_AMD_GFX;
    }
    let chip = (boot0 >> 20) & 0x1FF;
    if chip == 0x170 {
        LIMITS_AMPERE_DC
    } else if chip >= 0x172 && chip <= 0x17F {
        LIMITS_AMPERE_CONSUMER
    } else if chip >= 0x180 && chip <= 0x18F {
        LIMITS_HOPPER
    } else if chip >= 0x190 && chip <= 0x19F {
        LIMITS_ADA
    } else if chip >= 0x1A0 && chip <= 0x1AF {
        LIMITS_BLACKWELL_DC
    } else if chip >= 0x1B0 && chip <= 0x1BF {
        LIMITS_BLACKWELL_CONSUMER
    } else if chip >= 0x160 && chip <= 0x16F {
        LIMITS_TURING
    } else if chip >= 0x140 && chip <= 0x14F {
        LIMITS_VOLTA
    } else if chip == 0x130 {
        LIMITS_PASCAL_DC
    } else if chip >= 0x131 && chip <= 0x13F {
        LIMITS_PASCAL
    } else {
        LIMITS_GENERIC
    }
}

fn lookup_sku(vid: u16, did: u16) -> Option<&'static PciSkuDesc> {
    let mut i = 0;
    while i < PCI_SKU_TABLE.len() {
        let s = &PCI_SKU_TABLE[i];
        if s.vid == vid && s.did == did {
            return Some(s);
        }
        i += 1;
    }
    None
}

/// Resolves a complete, parameterized `GclHwProfile` from PCI `(vid, did)`, `boot0`,
/// and any live hardware-probed counts (`hw_sm`, `hw_l2`, `hw_bus`).
pub fn resolve_hw_profile(
    vid: u16,
    did: u16,
    boot0: u32,
    hw_sm: i32,
    hw_l2: i32,
    hw_bus: i32,
    is_wddm: bool,
    is_mock: bool,
) -> GclHwProfile {
    let mut prof = GclHwProfile::zeroed();
    if is_mock {
        let mock_limits = if boot0 != 0 || vid != 0 {
            arch_limits_for_hw(vid, boot0)
        } else {
            LIMITS_GENERIC
        };
        prof.vendor_id = if vid != 0 { vid } else { PCI_VENDOR_NVIDIA };
        prof.device_id = did;
        prof.arch_family = mock_limits.arch_family;
        prof.cc_major = mock_limits.cc_major;
        prof.cc_minor = mock_limits.cc_minor;
        prof.max_threads_per_sm = mock_limits.max_threads_per_sm;
        prof.max_smem_per_sm = mock_limits.max_smem_per_sm;
        prof.max_smem_optin = mock_limits.max_smem_optin;
        prof.max_blocks_per_sm = mock_limits.max_blocks_per_sm;
        prof.warp_size = 32;
        prof.native_wavefront_size = mock_limits.native_wavefront_size;
        prof.reserved_smem_per_block = 1024;
        prof.async_engine_count = 2;
        prof.cluster_launch_supported = mock_limits.cluster_launch_supported;
        prof.tensor_core_gen = mock_limits.tensor_core_gen;
        prof.fp8_supported = mock_limits.fp8_supported;
        prof.fp4_supported = mock_limits.fp4_supported;
        prof.sm_count = if hw_sm > 0 { hw_sm } else { 68 };
        prof.l2_bytes = if hw_l2 > 0 { hw_l2 } else { 4_194_304 };
        prof.bus_width = if hw_bus > 0 { hw_bus } else { 256 };
        prof.clk_khz = 1_700_000;
        prof.mclk_khz = 9_500_000;
        prof.default_vram_bytes = 16u64 << 30;
        let mut pos = 0usize;
        push_bytes(&mut prof.dev_name, &mut pos, b"GCL6 Universal Virtual GPU (Mock WDDM)");
        prof.dev_name[pos] = 0;
        return prof;
    }

    let sku = lookup_sku(vid, did);
    let limits = if boot0 != 0 && vid == PCI_VENDOR_NVIDIA {
        arch_limits_for_hw(vid, boot0)
    } else if let Some(s) = sku {
        s.limits
    } else {
        arch_limits_for_hw(vid, boot0)
    };

    prof.vendor_id = vid;
    prof.device_id = did;
    prof.arch_family = limits.arch_family;
    prof.cc_major = limits.cc_major;
    prof.cc_minor = limits.cc_minor;
    prof.max_threads_per_sm = limits.max_threads_per_sm;
    prof.max_smem_per_sm = limits.max_smem_per_sm;
    prof.max_smem_optin = limits.max_smem_optin;
    prof.max_blocks_per_sm = limits.max_blocks_per_sm;
    prof.warp_size = 32;
    prof.native_wavefront_size = limits.native_wavefront_size;
    prof.reserved_smem_per_block = if limits.cc_major < 7 || (limits.cc_major == 7 && limits.cc_minor == 0) {
        0
    } else {
        1024
    };
    prof.async_engine_count = 2;
    prof.cluster_launch_supported = limits.cluster_launch_supported;
    prof.tensor_core_gen = limits.tensor_core_gen;
    prof.fp8_supported = limits.fp8_supported;
    prof.fp4_supported = limits.fp4_supported;

    let (def_sm, def_l2, def_bus, def_clk, def_mclk) = if let Some(s) = sku {
        (s.sm_count, s.l2_bytes, s.bus_width, s.clk_khz, s.mclk_khz)
    } else {
        match vid {
            PCI_VENDOR_INTEL => (32, 16_777_216, 256, 2_100_000, 8_000_000),
            PCI_VENDOR_AMD => (64, 6_291_456, 256, 2_200_000, 9_000_000),
            _ => (68, 4_194_304, 256, 1_700_000, 9_500_000),
        }
    };

    prof.clk_khz = def_clk;
    prof.mclk_khz = def_mclk;
    prof.sm_count = if hw_sm > 0 { hw_sm } else { def_sm };
    prof.l2_bytes = if hw_l2 > 0 { hw_l2 } else { def_l2 };
    prof.bus_width = if hw_bus > 0 { hw_bus } else { def_bus };

    if is_wddm {
        if prof.sm_count < 16 {
            prof.sm_count = 16;
        }
        if prof.bus_width < 128 {
            prof.bus_width = 128;
        }
        if prof.l2_bytes < 2_097_152 {
            prof.l2_bytes = 2_097_152;
        }
    }

    let mut pos = 0usize;
    if let Some(s) = sku {
        push_bytes(&mut prof.dev_name, &mut pos, s.name);
    } else {
        let prefix: &[u8] = match vid {
            PCI_VENDOR_AMD => b"AMD GPU (PCI ",
            PCI_VENDOR_INTEL => b"Intel GPU (PCI ",
            _ => b"NVIDIA GPU (PCI ",
        };
        push_bytes(&mut prof.dev_name, &mut pos, prefix);
        push_hex(&mut prof.dev_name, &mut pos, vid as u32, 4);
        push_bytes(&mut prof.dev_name, &mut pos, b":");
        push_hex(&mut prof.dev_name, &mut pos, did as u32, 4);
        push_bytes(&mut prof.dev_name, &mut pos, b")");
    }
    prof.dev_name[pos] = 0;
    prof
}

/// Universal `cuDeviceGetAttribute` query parameterized by `GclDeviceCaps`.
pub const fn device_get_attribute(caps: &GclDeviceCaps, attrib: i32) -> i32 {
    match attrib {
        1 | 2 | 3 => 1024,                                 // MAX_THREADS_PER_BLOCK, MAX_BLOCK_DIM_X/Y
        4 => 64,                                           // MAX_BLOCK_DIM_Z
        5 => i32::MAX,                                     // MAX_GRID_DIM_X
        6 | 7 => 65_535,                                   // MAX_GRID_DIM_Y/Z
        8 => 49_152,                                       // MAX_SHARED_MEMORY_PER_BLOCK
        9 => 65_536,                                       // TOTAL_CONSTANT_MEMORY
        10 => 32,                                          // WARP_SIZE (CUDA-compat 32)
        11 => i32::MAX,                                    // MAX_PITCH
        12 => 65_536,                                      // MAX_REGISTERS_PER_BLOCK
        13 => caps.clk_khz,                                // CLOCK_RATE
        14 | 30 => 512,                                    // TEXTURE_ALIGNMENT, SURFACE_ALIGNMENT
        15 => 1,                                           // GPU_OVERLAP
        16 => caps.sm_count,                               // MULTIPROCESSOR_COUNT
        17 | 18 | 20 | 32 | 35 => 0,                       // EXEC_TIMEOUT, INTEGRATED, COMPUTE_MODE, ECC, TCC
        19 => 1,                                           // CAN_MAP_HOST_MEMORY
        21 => 131_072,                                     // MAXIMUM_TEXTURE1D_WIDTH
        22 => 131_072,                                     // MAXIMUM_TEXTURE2D_WIDTH
        23 => 65_536,                                      // MAXIMUM_TEXTURE2D_HEIGHT
        24 | 25 | 26 => 16_384,                            // MAXIMUM_TEXTURE3D_WIDTH/HEIGHT/DEPTH
        27 | 28 => 32_768,                                 // MAXIMUM_TEXTURE2D_LAYERED_WIDTH/HEIGHT
        29 => 2_048,                                       // MAXIMUM_TEXTURE2D_LAYERED_LAYERS
        31 => 1,                                           // CONCURRENT_KERNELS
        33 => ((caps.bdf >> 8) & 0xFF) as i32,             // PCI_BUS_ID
        34 => ((caps.bdf >> 3) & 0x1F) as i32,             // PCI_DEVICE_ID
        36 => caps.mclk_khz,                               // MEMORY_CLOCK_RATE
        37 => caps.bus_width,                              // GLOBAL_MEMORY_BUS_WIDTH
        38 => caps.l2_bytes,                               // L2_CACHE_SIZE
        39 => caps.max_threads_per_sm,                     // MAX_THREADS_PER_MULTIPROCESSOR
        40 => 2,                                           // ASYNC_ENGINE_COUNT
        41 => 1,                                           // UNIFIED_ADDRESSING
        42 => 32_768,                                      // MAXIMUM_TEXTURE1D_LAYERED_WIDTH
        43 | 47 => 0,                                      // MULTI_GPU_BOARD*
        44 | 45 => 32_768,                                 // MAXIMUM_TEXTURE2D_GATHER_WIDTH/HEIGHT
        50 => ((caps.bdf >> 16) & 0xFFFF) as i32,          // PCI_DOMAIN_ID
        51 => 32,                                          // TEXTURE_PITCH_ALIGNMENT (Blender Cycles)
        69 => 268_435_456,                                 // MAXIMUM_TEXTURE1D_LINEAR_WIDTH
        70 => 131_072,                                     // MAXIMUM_TEXTURE2D_LINEAR_WIDTH
        71 => 65_000,                                      // MAXIMUM_TEXTURE2D_LINEAR_HEIGHT
        72 => 2_097_120,                                   // MAXIMUM_TEXTURE2D_LINEAR_PITCH
        75 => caps.cc_major,                               // COMPUTE_CAPABILITY_MAJOR
        76 => caps.cc_minor,                               // COMPUTE_CAPABILITY_MINOR
        78 => 1,                                           // STREAM_PRIORITIES_SUPPORTED
        81 => caps.max_smem_per_sm,                        // MAX_SHARED_MEMORY_PER_MULTIPROCESSOR
        82 => 65_536,                                      // MAX_REGISTERS_PER_MULTIPROCESSOR
        83 | 84 | 89 | 91 | 92 | 93 | 94 | 95 | 96 => 1,
        86 | 88 | 98 | 100 | 101 => 0,
        97 => caps.max_smem_optin,                         // MAX_SHARED_MEMORY_PER_BLOCK_OPTIN
        99 | 102 | 113 | 115 | 122 | 123 | 129 => 1,
        106 => caps.max_blocks_per_sm,                     // MAX_BLOCKS_PER_MULTIPROCESSOR
        108 => if caps.cc_major >= 8 { caps.l2_bytes / 2 } else { 0 }, // MAX_PERSISTING_L2_CACHE_SIZE
        109 => 134_217_728,                                // MAX_ACCESS_POLICY_WINDOW_SIZE
        111 => if caps.cc_major < 7 || (caps.cc_major == 7 && caps.cc_minor == 0) { 0 } else { 1024 }, // RESERVED_SHARED_MEMORY_PER_BLOCK
        125 | 141 | 145 | 150 => 0,
        127 => if caps.cc_major >= 9 { 1 } else { 0 },     // CLUSTER_LAUNCH (Hopper/Blackwell+)
        _ => 0,
    }
}

/// Fills legacy `CUdevprop` from `GclDeviceCaps`.
pub const fn device_get_properties(caps: &GclDeviceCaps) -> GclDevProp {
    GclDevProp {
        max_threads_per_block: 1024,
        max_threads_dim: [1024, 1024, 64],
        max_grid_size: [i32::MAX, 65_535, 65_535],
        shared_mem_per_block: 49_152,
        total_constant_memory: 65_536,
        simd_width: 32,
        mem_pitch: i32::MAX,
        regs_per_block: 65_536,
        clock_rate: caps.clk_khz,
        texture_align: 512,
    }
}

/// Builds the deterministic 16-byte GCL6 device UUID from packed PCI BDF.
pub const fn make_device_uuid(bdf: u32) -> [u8; 16] {
    [
        b'G', b'C', b'L', b'6', b'W', b'I', b'N', b'-',
        0, 0, 0, 0, 0, 0,
        ((bdf >> 8) & 0xFF) as u8,
        (bdf & 0xFF) as u8,
    ]
}

/// Parses `"DDDD:BB:DD.F"` or `"BB:DD.F"` hex PCI bus IDs without `sscanf`.
pub fn parse_pci_bus_id(bytes: &[u8]) -> Option<(u32, u32, u32, u32)> {
    fn parse_hex_u32(s: &[u8], max_digits: usize) -> Option<u32> {
        if s.is_empty() || s.len() > max_digits {
            return None;
        }
        let mut v = 0u32;
        for &b in s {
            let d = match b {
                b'0'..=b'9' => (b - b'0') as u32,
                b'a'..=b'f' => (b - b'a' + 10) as u32,
                b'A'..=b'F' => (b - b'A' + 10) as u32,
                _ => return None,
            };
            v = (v << 4) | d;
        }
        Some(v)
    }

    // Trim leading/trailing ASCII whitespace
    let mut start = 0usize;
    let mut end = bytes.len();
    while start < end && bytes[start].is_ascii_whitespace() {
        start += 1;
    }
    while end > start && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    let s = &bytes[start..end];
    let dot = s.iter().position(|&b| b == b'.')?;
    let fn_val = parse_hex_u32(&s[dot + 1..], 2)?;
    if fn_val > 7 {
        return None;
    }
    let head = &s[..dot];
    let mut colons = [0usize; 3];
    let mut ncolon = 0usize;
    for (i, &b) in head.iter().enumerate() {
        if b == b':' {
            if ncolon >= 2 {
                return None;
            }
            colons[ncolon] = i;
            ncolon += 1;
        }
    }
    let (dom, bus, dev) = match ncolon {
        1 => {
            let b = parse_hex_u32(&head[..colons[0]], 4)?;
            let d = parse_hex_u32(&head[colons[0] + 1..], 4)?;
            (0u32, b, d)
        }
        2 => {
            let dm = parse_hex_u32(&head[..colons[0]], 8)?;
            let b = parse_hex_u32(&head[colons[0] + 1..colons[1]], 4)?;
            let d = parse_hex_u32(&head[colons[1] + 1..], 4)?;
            (dm, b, d)
        }
        _ => return None,
    };
    if dom > 0xFFFF || bus > 0xFF || dev > 0x1F {
        return None;
    }
    Some((dom, bus, dev, fn_val))
}

// ===== Per-device Context Limits (SpinLock-protected, no_std) =====

#[derive(Copy, Clone)]
struct DevLimitSlot {
    inited: bool,
    vals: [usize; GCL_MAX_LIMITS],
}

impl DevLimitSlot {
    const fn empty() -> Self {
        Self {
            inited: false,
            vals: [0; GCL_MAX_LIMITS],
        }
    }

    fn ensure_init(&mut self) {
        if self.inited {
            return;
        }
        self.inited = true;
        self.vals = [0; GCL_MAX_LIMITS];
        self.vals[0] = 1024;       // CU_LIMIT_STACK_SIZE
        self.vals[1] = 1_048_576;  // CU_LIMIT_PRINTF_FIFO_SIZE
        self.vals[2] = 8_388_608;  // CU_LIMIT_MALLOC_HEAP_SIZE
        self.vals[3] = 2;          // CU_LIMIT_DEV_RUNTIME_SYNC_DEPTH
        self.vals[4] = 2048;       // CU_LIMIT_DEV_RUNTIME_PENDING_LAUNCH_COUNT
        self.vals[5] = 128;        // CU_LIMIT_MAX_L2_FETCH_GRANULARITY
        self.vals[6] = 0;          // CU_LIMIT_PERSISTING_L2_CACHE_SIZE
    }
}

static DEV_LIMITS: SpinLock<[DevLimitSlot; GCL_MAX_DEVS]> =
    SpinLock::new([DevLimitSlot::empty(); GCL_MAX_DEVS]);

// ===== Context-Local Storage (CU_ETID_ContextLocalStorage: c693336e-...) =====

#[derive(Copy, Clone)]
struct ClsEntry {
    used: bool,
    dev: i32,
    key: u64,
    val: u64,
    dtor: u64,
}

impl ClsEntry {
    const fn empty() -> Self {
        Self {
            used: false,
            dev: 0,
            key: 0,
            val: 0,
            dtor: 0,
        }
    }
}

static CLS_TABLE: SpinLock<[ClsEntry; GCL_MAX_CLS]> =
    SpinLock::new([ClsEntry::empty(); GCL_MAX_CLS]);

// ===== MD2 & Export Table d408 Device Identity Digest =====

const MD2_SBOX: [u8; 256] = [
    41,46,67,201,162,216,124,1,61,54,84,161,236,240,6,19,
    98,167,5,243,192,199,115,140,152,147,43,217,188,76,130,202,
    30,155,87,60,253,212,224,22,103,66,111,24,138,23,229,18,
    190,78,196,214,218,158,222,73,160,251,245,142,187,47,238,122,
    169,104,121,145,21,178,7,63,148,194,16,137,11,34,95,33,
    128,127,93,154,90,144,50,39,53,62,204,231,191,247,151,3,
    255,25,48,179,72,165,181,209,215,94,146,42,172,86,170,198,
    79,184,56,210,150,164,125,182,118,252,107,226,156,116,4,241,
    69,157,112,89,100,113,135,32,134,91,207,101,230,45,168,2,
    27,96,37,173,174,176,185,246,28,70,97,105,52,64,126,15,
    85,71,163,35,221,81,175,58,195,92,249,206,186,197,234,38,
    44,83,13,110,133,40,132,9,211,223,205,244,65,129,77,82,
    106,220,55,200,108,193,171,250,36,225,123,8,12,189,177,74,
    120,136,149,139,227,99,232,109,233,203,213,254,59,0,29,57,
    242,239,183,14,102,88,208,228,166,119,114,248,235,117,75,10,
    49,68,80,180,143,237,31,26,219,153,141,51,159,17,131,20,
];

const D408_KTBL: [u8; 64] = [
    0x6B,0xCF,0x32,0x0F,0xA4,0x49,0xD3,0xA8,0x33,0xF8,0xD0,0x8E,0x12,0x4E,0xA8,0x00,
    0xEB,0x94,0x2C,0x8F,0x34,0x49,0xDE,0xF6,0xBF,0x29,0x91,0x20,0xC7,0x65,0xF6,0xBA,
    0x78,0x5C,0x66,0x27,0xA7,0xB2,0x73,0x92,0xDB,0x22,0x1E,0x20,0x14,0x6F,0x87,0xFF,
    0xA5,0xC3,0x18,0x01,0x66,0x64,0xA5,0x0E,0x70,0x51,0x52,0xA7,0x80,0x4B,0xDF,0xEF,
];

struct Md2Ctx {
    x: [u8; 48],
    c: [u8; 16],
    pos: usize,
    l: u8,
}

impl Md2Ctx {
    const fn new() -> Self {
        Self {
            x: [0; 48],
            c: [0; 16],
            pos: 0,
            l: 0,
        }
    }

    fn update(&mut self, data: &[u8]) {
        for &b in data {
            let p = self.pos;
            self.x[16 + p] = b;
            self.x[32 + p] = b ^ self.x[p];
            self.l = self.c[p] ^ MD2_SBOX[(b ^ self.l) as usize];
            self.c[p] = self.l;
            self.pos = (p + 1) & 15;
            if self.pos == 0 {
                let mut t = 0u8;
                for r in 0u8..18 {
                    for j in 0..48 {
                        self.x[j] ^= MD2_SBOX[t as usize];
                        t = self.x[j];
                    }
                    t = t.wrapping_add(r);
                }
            }
        }
    }

    fn finalize(mut self) -> [u8; 16] {
        let pad = (16 - self.pos) as u8;
        for _ in 0..pad {
            self.update(&[pad]);
        }
        let chk = self.c;
        self.update(&chk);
        let mut out = [0u8; 16];
        out.copy_from_slice(&self.x[..16]);
        out
    }
}

pub fn compute_et_d408_digest(
    dver: u32,
    rver: u32,
    pid: u32,
    tid: u32,
    mod_ptr: u64,
    etp_ptr: u64,
    fn1_ptr: u64,
    a1: u64,
    bdfs: &[u64],
) -> [u8; 16] {
    let mut key = [0u8; 16];
    let mut idx = 0x0Du8;
    let mut st = 0x8Bu8;
    loop {
        let i = idx as usize;
        let a = D408_KTBL[i];
        let b = D408_KTBL[i + 16];
        let c = D408_KTBL[i + 32];
        let d = D408_KTBL[i + 48];
        let dl = b ^ a ^ st;
        let r9 = d ^ c ^ b;
        st = !(st ^ r9);
        key[(dl >> 4) as usize] = r9;
        idx = dl & 0x0F;
        if idx == 0x0D {
            break;
        }
    }

    let mut hdr = [0u8; 48];
    hdr[0x00..0x04].copy_from_slice(&dver.to_le_bytes());
    hdr[0x04..0x08].copy_from_slice(&rver.to_le_bytes());
    hdr[0x08..0x0C].copy_from_slice(&pid.to_le_bytes());
    hdr[0x0C..0x10].copy_from_slice(&tid.to_le_bytes());
    hdr[0x10..0x18].copy_from_slice(&mod_ptr.to_le_bytes());
    hdr[0x18..0x20].copy_from_slice(&etp_ptr.to_le_bytes());
    hdr[0x20..0x28].copy_from_slice(&fn1_ptr.to_le_bytes());
    hdr[0x28..0x30].copy_from_slice(&a1.to_le_bytes());

    let mut ipad = [0u8; 16];
    let mut opad = [0u8; 16];
    for i in 0..16 {
        ipad[i] = key[i] ^ 0x36;
        opad[i] = key[i] ^ 0x5C;
    }

    let mut mc = Md2Ctx::new();
    mc.update(&ipad);
    mc.update(&hdr);
    for &bdf64 in bdfs {
        let bdf = bdf64 as u32;
        let mut devblk = [0u8; 28];
        devblk[0..16].copy_from_slice(&make_device_uuid(bdf));
        let dom = 0u32;
        let bus = (bdf >> 8) & 0xFF;
        let dev = (bdf >> 3) & 0x1F;
        devblk[16..20].copy_from_slice(&dom.to_le_bytes());
        devblk[20..24].copy_from_slice(&bus.to_le_bytes());
        devblk[24..28].copy_from_slice(&dev.to_le_bytes());
        mc.update(&devblk);
    }
    let inner = mc.finalize();

    let mut outer = Md2Ctx::new();
    outer.update(&opad);
    outer.update(&inner);
    outer.finalize()
}

// ===== Occupancy & Texture1D Linear Max Width Helpers =====

pub const fn occ_available_dyn_smem(
    max_smem_per_sm: i32,
    max_smem_optin: i32,
    static_smem: u32,
    num_blocks: i32,
    block_size: i32,
) -> usize {
    if num_blocks <= 0 || block_size <= 0 {
        return 49_152;
    }
    let sm_cap = if max_smem_per_sm > 0 {
        max_smem_per_sm as u64
    } else {
        102_400
    };
    let optin_cap = if max_smem_optin > 0 {
        max_smem_optin as u64
    } else {
        49_152
    };
    let per_block = sm_cap / (num_blocks as u64);
    let capped = if per_block < optin_cap { per_block } else { optin_cap };
    let avail = capped.saturating_sub(static_smem as u64);
    (avail & !255u64) as usize
}

pub const fn occ_max_potential_cluster_size(cc_major: i32, _cc_minor: i32) -> i32 {
    if cc_major >= 9 { 8 } else { 1 }
}

pub const fn occ_max_active_clusters(sm_count: i32, active_blocks_per_sm: i32) -> i32 {
    let sms = if sm_count > 0 { sm_count } else { 1 };
    let blks = if active_blocks_per_sm > 0 { active_blocks_per_sm } else { 1 };
    blks.saturating_mul(sms)
}

pub const fn device_tex1d_linear_max_width(_cc_major: i32, _format: i32, _num_channels: i32) -> usize {
    134_217_728
}

// ===== C FFI Exports (panic-free, null-checked, alignment-checked) =====

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_device_resolve_profile(
    vid: u16,
    did: u16,
    boot0: u32,
    hw_sm: i32,
    hw_l2: i32,
    hw_bus: i32,
    is_wddm: i32,
    is_mock: i32,
    out: *mut GclHwProfile,
) -> i32 {
    if out.is_null() || !out.is_aligned() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let prof = resolve_hw_profile(vid, did, boot0, hw_sm, hw_l2, hw_bus, is_wddm != 0, is_mock != 0);
    unsafe {
        out.write(prof);
    }
    CUDA_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_device_get_attribute(
    caps: *const GclDeviceCaps,
    attrib: i32,
    out_val: *mut i32,
) -> i32 {
    if caps.is_null() || !caps.is_aligned() || out_val.is_null() || !out_val.is_aligned() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let val = device_get_attribute(unsafe { &*caps }, attrib);
    unsafe {
        out_val.write(val);
    }
    CUDA_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_device_get_properties(
    caps: *const GclDeviceCaps,
    out_prop: *mut GclDevProp,
) -> i32 {
    if caps.is_null() || !caps.is_aligned() || out_prop.is_null() || !out_prop.is_aligned() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let prop = device_get_properties(unsafe { &*caps });
    unsafe {
        out_prop.write(prop);
    }
    CUDA_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_device_make_uuid(bdf: u32, out_uuid: *mut u8) -> i32 {
    if out_uuid.is_null() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let uuid = make_device_uuid(bdf);
    unsafe {
        core::ptr::copy_nonoverlapping(uuid.as_ptr(), out_uuid, 16);
    }
    CUDA_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_device_get_luid(
    is_wddm: i32,
    wddm_luid: u64,
    bdf: u32,
    dev_ord: u32,
    out_luid: *mut u8,
    out_node_mask: *mut u32,
) -> i32 {
    if out_luid.is_null() || out_node_mask.is_null() || !out_node_mask.is_aligned() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let luid_bytes: [u8; 8] = if is_wddm != 0 && wddm_luid != 0 {
        wddm_luid.to_le_bytes()
    } else {
        let domain = (bdf >> 16) & 0xFFFF;
        let bus = (bdf >> 8) & 0xFF;
        let pdev = (bdf >> 3) & 0x1F;
        let pfn = bdf & 0x7;
        let low = ((bus & 0xFF) << 16) | ((pdev & 0x1F) << 8) | (pfn & 0x7) | ((dev_ord & 0xFF) << 24);
        let high = 0x4743_0000u32 | (domain & 0xFFFF);
        let mut b = [0u8; 8];
        b[0..4].copy_from_slice(&low.to_le_bytes());
        b[4..8].copy_from_slice(&high.to_le_bytes());
        b
    };
    unsafe {
        core::ptr::copy_nonoverlapping(luid_bytes.as_ptr(), out_luid, 8);
        out_node_mask.write(1u32);
    }
    CUDA_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_device_find_by_pci_bus_id(
    pci_bus_id: *const u8,
    bdfs: *const u64,
    ndevs: i32,
    out_dev: *mut i32,
) -> i32 {
    if out_dev.is_null() || !out_dev.is_aligned() || pci_bus_id.is_null() || bdfs.is_null() || !bdfs.is_aligned() || ndevs <= 0 {
        return CUDA_ERROR_INVALID_DEVICE;
    }
    // Bounded C-string length scan (max 64 bytes)
    let mut len = 0usize;
    while len < 64 {
        let c = unsafe { *pci_bus_id.add(len) };
        if c == 0 {
            break;
        }
        len += 1;
    }
    let s = unsafe { core::slice::from_raw_parts(pci_bus_id, len) };
    let (dom, bus, dev, pfn) = match parse_pci_bus_id(s) {
        Some(v) => v,
        None => return CUDA_ERROR_INVALID_VALUE,
    };
    let n = (ndevs as usize).min(GCL_MAX_DEVS);
    let bdf_slice = unsafe { core::slice::from_raw_parts(bdfs, n) };
    for (i, &bdf64) in bdf_slice.iter().enumerate() {
        let bdf = bdf64 as u32;
        let cdm = (bdf >> 16) & 0xFFFF;
        let cb = (bdf >> 8) & 0xFF;
        let cd = (bdf >> 3) & 0x1F;
        let cf = bdf & 0x7;
        if cdm == dom && cb == bus && cd == dev && cf == pfn {
            unsafe {
                out_dev.write(i as i32);
            }
            return CUDA_SUCCESS;
        }
    }
    CUDA_ERROR_INVALID_DEVICE
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_device_can_access_peer(
    src: i32,
    dst: i32,
    src_boot0: u32,
    dst_boot0: u32,
    dst_bar1_pa: u64,
    dst_bar1_base: u64,
    dst_bar1_bytes: u64,
    env_override: i32,
) -> i32 {
    let inp = GclRsPeerCapsIn {
        src_dev: src,
        dst_dev: dst,
        dst_bar1_pa,
        dst_bar1_mapped_base: dst_bar1_base,
        dst_bar1_mapped_bytes: dst_bar1_bytes,
        env_override,
    };
    if !peer_can_access(&inp) {
        return 0;
    }
    if src_boot0 != 0 && dst_boot0 != 0
        && (!peer_p2p_supported_for_boot0(src_boot0) || !peer_p2p_supported_for_boot0(dst_boot0))
    {
        return 0;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_device_get_p2p_attribute(
    src: i32,
    dst: i32,
    src_boot0: u32,
    dst_boot0: u32,
    dst_bar1_pa: u64,
    dst_bar1_base: u64,
    dst_bar1_bytes: u64,
    env_override: i32,
    attrib: i32,
    out_val: *mut i32,
) -> i32 {
    if out_val.is_null() || !out_val.is_aligned() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let inp = GclRsPeerCapsIn {
        src_dev: src,
        dst_dev: dst,
        dst_bar1_pa,
        dst_bar1_mapped_base: dst_bar1_base,
        dst_bar1_mapped_bytes: dst_bar1_bytes,
        env_override,
    };
    match peer_get_attribute(&inp, attrib) {
        Ok(mut v) => {
            if attrib == 2
                && v != 0
                && src_boot0 != 0
                && dst_boot0 != 0
                && (!peer_p2p_supported_for_boot0(src_boot0) || !peer_p2p_supported_for_boot0(dst_boot0))
            {
                v = 0;
            }
            unsafe {
                out_val.write(v);
            }
            CUDA_SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ctx_get_limit(
    dev: i32,
    ndevs: i32,
    limit: i32,
    out_val: *mut usize,
) -> i32 {
    if out_val.is_null()
        || !out_val.is_aligned()
        || ndevs <= 0
        || dev < 0
        || dev >= ndevs
        || (dev as usize) >= GCL_MAX_DEVS
        || limit < 0
        || (limit as usize) >= GCL_MAX_LIMITS
    {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let mut tbl = DEV_LIMITS.lock();
    let slot = &mut tbl[dev as usize];
    slot.ensure_init();
    unsafe {
        out_val.write(slot.vals[limit as usize]);
    }
    CUDA_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ctx_set_limit(
    dev: i32,
    ndevs: i32,
    l2_bytes: i32,
    limit: i32,
    value: usize,
) -> i32 {
    if ndevs <= 0
        || dev < 0
        || dev >= ndevs
        || (dev as usize) >= GCL_MAX_DEVS
        || limit < 0
        || (limit as usize) >= GCL_MAX_LIMITS
    {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if limit == 6 && l2_bytes > 0 {
        let max_p = (l2_bytes as usize) / 2;
        if value > max_p {
            return CUDA_ERROR_INVALID_VALUE;
        }
    }
    let mut tbl = DEV_LIMITS.lock();
    let slot = &mut tbl[dev as usize];
    slot.ensure_init();
    slot.vals[limit as usize] = value;
    CUDA_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ctx_reset_limits(dev: i32) -> i32 {
    if dev < 0 || (dev as usize) >= GCL_MAX_DEVS {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let mut tbl = DEV_LIMITS.lock();
    tbl[dev as usize] = DevLimitSlot::empty();
    CUDA_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_cls_set(dev: i32, key: u64, val: u64, dtor: u64) -> i32 {
    let mut tbl = CLS_TABLE.lock();
    let mut free_idx: Option<usize> = None;
    for (i, e) in tbl.iter_mut().enumerate() {
        if e.used {
            if e.dev == dev && e.key == key {
                e.val = val;
                e.dtor = dtor;
                return CUDA_SUCCESS;
            }
        } else if free_idx.is_none() {
            free_idx = Some(i);
        }
    }
    match free_idx {
        Some(idx) => {
            tbl[idx] = ClsEntry {
                used: true,
                dev,
                key,
                val,
                dtor,
            };
            CUDA_SUCCESS
        }
        None => CUDA_ERROR_OUT_OF_MEMORY,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_cls_remove(dev: i32, key: u64) -> i32 {
    let mut tbl = CLS_TABLE.lock();
    for e in tbl.iter_mut() {
        if e.used && e.dev == dev && e.key == key {
            *e = ClsEntry::empty();
            break;
        }
    }
    CUDA_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_cls_get(dev: i32, key: u64, out_val: *mut u64) -> i32 {
    if out_val.is_null() || !out_val.is_aligned() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let tbl = CLS_TABLE.lock();
    for e in tbl.iter() {
        if e.used && e.dev == dev && e.key == key {
            unsafe {
                out_val.write(e.val);
            }
            return CUDA_SUCCESS;
        }
    }
    unsafe {
        out_val.write(0u64);
    }
    CUDA_ERROR_NOT_FOUND
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_et_d408_digest(
    dver: u32,
    rver: u32,
    pid: u32,
    tid: u32,
    mod_ptr: u64,
    etp_ptr: u64,
    fn1_ptr: u64,
    a1: u64,
    bdfs: *const u64,
    ndevs: i32,
    out_digest: *mut u8,
) -> i32 {
    if out_digest.is_null() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let n = if ndevs > 0 && !bdfs.is_null() && bdfs.is_aligned() {
        (ndevs as usize).min(GCL_MAX_DEVS)
    } else {
        0
    };
    let slice = if n > 0 {
        unsafe { core::slice::from_raw_parts(bdfs, n) }
    } else {
        &[]
    };
    let digest = compute_et_d408_digest(dver, rver, pid, tid, mod_ptr, etp_ptr, fn1_ptr, a1, slice);
    unsafe {
        core::ptr::copy_nonoverlapping(digest.as_ptr(), out_digest, 16);
    }
    CUDA_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_fill_dev_resource(sm_count: i32, res_type: i32, out_res: *mut u8) -> i32 {
    if out_res.is_null() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if res_type != 1 {
        return CUDA_ERROR_NOT_SUPPORTED;
    }
    let mut buf = [0u8; 120];
    let sm = if sm_count > 0 { sm_count as u32 } else { 16u32 };
    buf[0..4].copy_from_slice(&1u32.to_le_bytes());   // CU_DEV_RESOURCE_TYPE_SM
    buf[96..100].copy_from_slice(&sm.to_le_bytes());  // smCount
    buf[100..104].copy_from_slice(&2u32.to_le_bytes()); // minSmPartitionSize
    buf[104..108].copy_from_slice(&2u32.to_le_bytes()); // smCoscheduledAlignment
    unsafe {
        core::ptr::copy_nonoverlapping(buf.as_ptr(), out_res, 120);
    }
    CUDA_SUCCESS
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_occ_available_dyn_smem(
    max_smem_per_sm: i32,
    max_smem_optin: i32,
    static_smem: u32,
    num_blocks: i32,
    block_size: i32,
) -> usize {
    occ_available_dyn_smem(max_smem_per_sm, max_smem_optin, static_smem, num_blocks, block_size)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_occ_max_potential_cluster_size(cc_major: i32, cc_minor: i32) -> i32 {
    occ_max_potential_cluster_size(cc_major, cc_minor)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_occ_max_active_clusters(sm_count: i32, active_blocks_per_sm: i32) -> i32 {
    occ_max_active_clusters(sm_count, active_blocks_per_sm)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_device_tex1d_linear_max_width(
    cc_major: i32,
    format: i32,
    num_channels: i32,
) -> usize {
    device_tex1d_linear_max_width(cc_major, format, num_channels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    fn caps_from_profile(p: &GclHwProfile, bdf: u32) -> GclDeviceCaps {
        GclDeviceCaps {
            clk_khz: p.clk_khz,
            mclk_khz: p.mclk_khz,
            sm_count: p.sm_count,
            bus_width: p.bus_width,
            l2_bytes: p.l2_bytes,
            max_threads_per_sm: p.max_threads_per_sm,
            max_smem_per_sm: p.max_smem_per_sm,
            max_smem_optin: p.max_smem_optin,
            max_blocks_per_sm: p.max_blocks_per_sm,
            cc_major: p.cc_major,
            cc_minor: p.cc_minor,
            vendor_id: p.vendor_id,
            device_id: p.device_id,
            bdf,
        }
    }

    fn cstr_prefix(buf: &[u8]) -> &[u8] {
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        &buf[..end]
    }

    #[test]
    fn universal_profiles_turing_through_blackwell() {
        let turing = resolve_hw_profile(PCI_VENDOR_NVIDIA, 0x1E04, 0x1620_00A1, 0, 0, 0, false, false);
        assert_eq!((turing.cc_major, turing.cc_minor), (7, 5));
        assert_eq!(turing.max_threads_per_sm, 1024);
        assert_eq!(turing.cluster_launch_supported, 0);
        assert_eq!(cstr_prefix(&turing.dev_name), b"NVIDIA GeForce RTX 2080 Ti");

        let a100 = resolve_hw_profile(PCI_VENDOR_NVIDIA, 0x20B0, 0x1700_00A1, 0, 0, 0, false, false);
        assert_eq!((a100.cc_major, a100.cc_minor), (8, 0));
        assert_eq!(a100.max_threads_per_sm, 2048);
        assert_eq!(a100.max_smem_per_sm, 167_936);
        assert_eq!(a100.max_blocks_per_sm, 32);

        let ga102 = resolve_hw_profile(PCI_VENDOR_NVIDIA, 0x2208, 0x1720_00A1, 0, 0, 0, false, false);
        assert_eq!((ga102.cc_major, ga102.cc_minor), (8, 6));
        assert_eq!(ga102.sm_count, 80);
        assert_eq!(ga102.max_smem_optin, 101_376);

        let ada = resolve_hw_profile(PCI_VENDOR_NVIDIA, 0x2684, 0x1920_00A1, 0, 0, 0, false, false);
        assert_eq!((ada.cc_major, ada.cc_minor), (8, 9));
        assert_eq!(ada.sm_count, 128);
        assert_eq!(ada.max_blocks_per_sm, 24);
        assert_eq!(ada.cluster_launch_supported, 0);

        let hopper = resolve_hw_profile(PCI_VENDOR_NVIDIA, 0x2330, 0x1800_00A1, 0, 0, 0, false, false);
        assert_eq!((hopper.cc_major, hopper.cc_minor), (9, 0));
        assert_eq!(hopper.max_smem_per_sm, 233_472);
        assert_eq!(hopper.cluster_launch_supported, 1);

        let b200 = resolve_hw_profile(PCI_VENDOR_NVIDIA, 0x2901, 0x1A00_00A1, 0, 0, 0, false, false);
        assert_eq!((b200.cc_major, b200.cc_minor), (10, 0));
        assert_eq!(b200.cluster_launch_supported, 1);

        let gb202 = resolve_hw_profile(PCI_VENDOR_NVIDIA, 0x2B85, 0x1B20_00A1, 0, 0, 0, false, false);
        assert_eq!((gb202.cc_major, gb202.cc_minor), (12, 0));
        assert_eq!(gb202.sm_count, 170);
        assert_eq!(gb202.bus_width, 512);
        assert_eq!(gb202.cluster_launch_supported, 1);
    }

    #[test]
    fn universal_profiles_intel_xe_and_amd_gfx() {
        let arc = resolve_hw_profile(PCI_VENDOR_INTEL, 0x56A0, 0, 0, 0, 0, false, false);
        assert_eq!(arc.arch_family, ARCH_INTEL_XE);
        assert_eq!(arc.sm_count, 32);
        assert_eq!(arc.native_wavefront_size, 16);
        assert_eq!(arc.warp_size, 32);
        assert_eq!(cstr_prefix(&arc.dev_name), b"Intel Arc A770");

        let unknown_intel = resolve_hw_profile(PCI_VENDOR_INTEL, 0x9999, 0, 0, 0, 0, false, false);
        assert_eq!(unknown_intel.arch_family, ARCH_INTEL_XE);
        assert_eq!(cstr_prefix(&unknown_intel.dev_name), b"Intel GPU (PCI 8086:9999)");

        let mi300x = resolve_hw_profile(PCI_VENDOR_AMD, 0x74A1, 0, 0, 0, 0, false, false);
        assert_eq!(mi300x.arch_family, ARCH_AMD_GFX);
        assert_eq!(mi300x.sm_count, 304);
        assert_eq!(mi300x.native_wavefront_size, 64);
        assert_eq!(mi300x.warp_size, 32);
        assert_eq!(cstr_prefix(&mi300x.dev_name), b"AMD Instinct MI300X");

        let unknown_amd = resolve_hw_profile(PCI_VENDOR_AMD, 0x7777, 0, 0, 0, 0, false, false);
        assert_eq!(unknown_amd.arch_family, ARCH_AMD_GFX);
        assert_eq!(cstr_prefix(&unknown_amd.dev_name), b"AMD GPU (PCI 1002:7777)");
    }

    #[test]
    fn device_attributes_and_properties_across_architectures() {
        let hopper = resolve_hw_profile(PCI_VENDOR_NVIDIA, 0x2330, 0x1800_00A1, 132, 52_428_800, 5120, false, false);
        let bdf = (0x0002u32 << 16) | (0x41u32 << 8) | (0x00u32 << 3) | 0;
        let caps = caps_from_profile(&hopper, bdf);

        let mut v = -1i32;
        assert_eq!(gcl_rs_device_get_attribute(&caps, 16, &mut v), CUDA_SUCCESS);
        assert_eq!(v, 132);
        assert_eq!(gcl_rs_device_get_attribute(&caps, 33, &mut v), CUDA_SUCCESS);
        assert_eq!(v, 0x41);
        assert_eq!(gcl_rs_device_get_attribute(&caps, 50, &mut v), CUDA_SUCCESS);
        assert_eq!(v, 0x0002); // PCI_DOMAIN_ID extracted from bdf >> 16
        assert_eq!(gcl_rs_device_get_attribute(&caps, 51, &mut v), CUDA_SUCCESS);
        assert_eq!(v, 32); // TEXTURE_PITCH_ALIGNMENT
        assert_eq!(gcl_rs_device_get_attribute(&caps, 75, &mut v), CUDA_SUCCESS);
        assert_eq!(v, 9);
        assert_eq!(gcl_rs_device_get_attribute(&caps, 108, &mut v), CUDA_SUCCESS);
        assert_eq!(v, 52_428_800 / 2);
        assert_eq!(gcl_rs_device_get_attribute(&caps, 127, &mut v), CUDA_SUCCESS);
        assert_eq!(v, 1); // CLUSTER_LAUNCH on Hopper

        // Turing does not support cluster launch
        let turing = resolve_hw_profile(PCI_VENDOR_NVIDIA, 0x1EB8, 0x1680_00A1, 40, 4_194_304, 256, false, false);
        let tcaps = caps_from_profile(&turing, 0x0100);
        assert_eq!(gcl_rs_device_get_attribute(&tcaps, 127, &mut v), CUDA_SUCCESS);
        assert_eq!(v, 0);

        let mut prop = GclDevProp::default();
        assert_eq!(gcl_rs_device_get_properties(&caps, &mut prop), CUDA_SUCCESS);
        assert_eq!(prop.max_threads_per_block, 1024);
        assert_eq!(prop.simd_width, 32);
        assert_eq!(prop.clock_rate, hopper.clk_khz);
        assert_eq!(prop.texture_align, 512);

        // Null pointer safety
        assert_eq!(gcl_rs_device_get_attribute(ptr::null(), 16, &mut v), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(gcl_rs_device_get_attribute(&caps, 16, ptr::null_mut()), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(gcl_rs_device_get_properties(ptr::null(), &mut prop), CUDA_ERROR_INVALID_VALUE);
    }

    #[test]
    fn pci_bus_id_uuid_and_luid_roundtrip() {
        assert_eq!(parse_pci_bus_id(b"0000:41:00.0"), Some((0, 0x41, 0, 0)));
        assert_eq!(parse_pci_bus_id(b"0002:C1:03.1"), Some((2, 0xC1, 3, 1)));
        assert_eq!(parse_pci_bus_id(b"81:00.0"), Some((0, 0x81, 0, 0)));
        assert_eq!(parse_pci_bus_id(b"invalid"), None);
        assert_eq!(parse_pci_bus_id(b"0000:01:00.8"), None); // fn > 7

        let bdfs = [0x0000_4100u64, 0x0002_C119u64];
        let mut dev = -1i32;
        assert_eq!(
            gcl_rs_device_find_by_pci_bus_id(b"0002:C1:03.1\0".as_ptr(), bdfs.as_ptr(), 2, &mut dev),
            CUDA_SUCCESS
        );
        assert_eq!(dev, 1);
        assert_eq!(
            gcl_rs_device_find_by_pci_bus_id(b"41:00.0\0".as_ptr(), bdfs.as_ptr(), 2, &mut dev),
            CUDA_SUCCESS
        );
        assert_eq!(dev, 0);
        assert_eq!(
            gcl_rs_device_find_by_pci_bus_id(b"0000:FF:00.0\0".as_ptr(), bdfs.as_ptr(), 2, &mut dev),
            CUDA_ERROR_INVALID_DEVICE
        );

        let mut uuid = [0u8; 16];
        assert_eq!(gcl_rs_device_make_uuid(0x4100, uuid.as_mut_ptr()), CUDA_SUCCESS);
        assert_eq!(&uuid[0..8], b"GCL6WIN-");
        assert_eq!(uuid[14], 0x41);
        assert_eq!(uuid[15], 0x00);

        let mut luid = [0u8; 8];
        let mut mask = 0u32;
        assert_eq!(gcl_rs_device_get_luid(1, 0x1122_3344_5566_7788, 0x4100, 0, luid.as_mut_ptr(), &mut mask), CUDA_SUCCESS);
        assert_eq!(u64::from_le_bytes(luid), 0x1122_3344_5566_7788);
        assert_eq!(mask, 1);
    }

    #[test]
    fn ctx_limits_and_cls_roundtrip() {
        assert_eq!(gcl_rs_ctx_reset_limits(7), CUDA_SUCCESS);
        let mut val = 0usize;
        assert_eq!(gcl_rs_ctx_get_limit(7, 8, 0, &mut val), CUDA_SUCCESS);
        assert_eq!(val, 1024);
        assert_eq!(gcl_rs_ctx_set_limit(7, 8, 6_291_456, 6, 3_145_728), CUDA_SUCCESS);
        assert_eq!(gcl_rs_ctx_set_limit(7, 8, 6_291_456, 6, 3_145_729), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(gcl_rs_ctx_get_limit(7, 8, 6, &mut val), CUDA_SUCCESS);
        assert_eq!(val, 3_145_728);
        assert_eq!(gcl_rs_ctx_reset_limits(7), CUDA_SUCCESS);

        let mut out_cls = 99u64;
        assert_eq!(gcl_rs_cls_get(5, 0xDEAD, &mut out_cls), CUDA_ERROR_NOT_FOUND);
        assert_eq!(out_cls, 0);
        assert_eq!(gcl_rs_cls_set(5, 0xDEAD, 0xCAFE_BABE, 0), CUDA_SUCCESS);
        assert_eq!(gcl_rs_cls_get(5, 0xDEAD, &mut out_cls), CUDA_SUCCESS);
        assert_eq!(out_cls, 0xCAFE_BABE);
        assert_eq!(gcl_rs_cls_remove(5, 0xDEAD), CUDA_SUCCESS);
        assert_eq!(gcl_rs_cls_get(5, 0xDEAD, &mut out_cls), CUDA_ERROR_NOT_FOUND);
    }

    #[test]
    fn md2_d408_digest_is_deterministic_and_dev_sensitive() {
        let bdfs_a = [0x4100u64];
        let bdfs_b = [0x8100u64];
        let mut d1 = [0u8; 16];
        let mut d2 = [0u8; 16];
        let mut d3 = [0u8; 16];
        assert_eq!(gcl_rs_et_d408_digest(13050, 12080, 1234, 5678, 0x1000, 0x2000, 0x3000, 0x4000, bdfs_a.as_ptr(), 1, d1.as_mut_ptr()), CUDA_SUCCESS);
        assert_eq!(gcl_rs_et_d408_digest(13050, 12080, 1234, 5678, 0x1000, 0x2000, 0x3000, 0x4000, bdfs_a.as_ptr(), 1, d2.as_mut_ptr()), CUDA_SUCCESS);
        assert_eq!(gcl_rs_et_d408_digest(13050, 12080, 1234, 5678, 0x1000, 0x2000, 0x3000, 0x4000, bdfs_b.as_ptr(), 1, d3.as_mut_ptr()), CUDA_SUCCESS);
        assert_eq!(d1, d2);
        assert_ne!(d1, d3);
    }

    #[test]
    fn dev_resource_occupancy_and_p2p_helpers() {
        let mut res = [0xFFu8; 120];
        assert_eq!(gcl_rs_fill_dev_resource(128, 1, res.as_mut_ptr()), CUDA_SUCCESS);
        assert_eq!(u32::from_le_bytes([res[0], res[1], res[2], res[3]]), 1);
        assert_eq!(u32::from_le_bytes([res[96], res[97], res[98], res[99]]), 128);
        assert_eq!(gcl_rs_fill_dev_resource(128, 99, res.as_mut_ptr()), CUDA_ERROR_NOT_SUPPORTED);

        assert_eq!(gcl_rs_occ_max_potential_cluster_size(8, 9), 1);
        assert_eq!(gcl_rs_occ_max_potential_cluster_size(9, 0), 8);
        assert_eq!(gcl_rs_occ_max_active_clusters(80, 4), 320);
        assert_eq!(gcl_rs_occ_available_dyn_smem(102_400, 101_376, 0, 2, 256), 51_200);
        assert_eq!(gcl_rs_device_tex1d_linear_max_width(8, 0x20, 4), 134_217_728);

        // P2P: Turing+ supported, pre-Turing blocked (env_override = -1 means default/unset)
        assert_eq!(gcl_rs_device_can_access_peer(0, 1, 0x1720_00A1, 0x1920_00A1, 0x1_0000_0000, 0x1_0000_0000, 256 << 20, -1), 1);
        assert_eq!(gcl_rs_device_can_access_peer(0, 1, 0x1400_00A1, 0x1720_00A1, 0x1_0000_0000, 0x1_0000_0000, 256 << 20, -1), 0);
        let mut p2p_val = -1i32;
        assert_eq!(
            gcl_rs_device_get_p2p_attribute(0, 1, 0x1400_00A1, 0x1720_00A1, 0x1_0000_0000, 0x1_0000_0000, 256 << 20, -1, 2, &mut p2p_val),
            CUDA_SUCCESS
        );
        assert_eq!(p2p_val, 0);
        assert_eq!(
            gcl_rs_device_get_p2p_attribute(0, 1, 0x1720_00A1, 0x1920_00A1, 0x1_0000_0000, 0x1_0000_0000, 256 << 20, -1, 2, &mut p2p_val),
            CUDA_SUCCESS
        );
        assert_eq!(p2p_val, 1);
    }
}
