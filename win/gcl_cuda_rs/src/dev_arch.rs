//! Pure `no_std` GPU architecture classification, PCI device lookup, and CUDA
//! `cuDeviceGetAttribute` / `cuDeviceGetPCIBusId` helpers.
//!
//! Covers Pascal (`sm_60/61`), Volta (`sm_70`), Turing (`sm_75`), Ampere
//! (`sm_80/86`), Ada Lovelace (`sm_89`), Hopper (`sm_90`), and Blackwell
//! (`sm_100/120`).

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ArchProfile {
    pub cc_major: i32,
    pub cc_minor: i32,
    pub max_threads_per_sm: i32,
    pub max_smem_per_sm: i32,
    pub max_smem_optin: i32,
    pub max_blocks_per_sm: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DeviceAttrInfo {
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
    pub bdf: u32,
}

const _: () = {
    assert!(core::mem::size_of::<ArchProfile>() == 24);
    assert!(core::mem::size_of::<DeviceAttrInfo>() == 48);
};

/// Derives compute capability and SM occupancy limits from `NV_PMC_BOOT_0`.
pub const fn arch_profile_for_boot0(boot0: u32) -> ArchProfile {
    let chip = (boot0 >> 20) & 0x1FF;
    if chip == 0x170 {
        ArchProfile {
            cc_major: 8,
            cc_minor: 0,
            max_threads_per_sm: 2048,
            max_smem_per_sm: 167_936,
            max_smem_optin: 166_912,
            max_blocks_per_sm: 32,
        }
    } else if chip >= 0x172 && chip <= 0x17F {
        ArchProfile {
            cc_major: 8,
            cc_minor: 6,
            max_threads_per_sm: 1536,
            max_smem_per_sm: 102_400,
            max_smem_optin: 101_376,
            max_blocks_per_sm: 16,
        }
    } else if chip >= 0x180 && chip <= 0x18F {
        ArchProfile {
            cc_major: 9,
            cc_minor: 0,
            max_threads_per_sm: 2048,
            max_smem_per_sm: 233_472,
            max_smem_optin: 232_448,
            max_blocks_per_sm: 32,
        }
    } else if chip >= 0x190 && chip <= 0x19F {
        ArchProfile {
            cc_major: 8,
            cc_minor: 9,
            max_threads_per_sm: 1536,
            max_smem_per_sm: 102_400,
            max_smem_optin: 101_376,
            max_blocks_per_sm: 24,
        }
    } else if chip >= 0x1A0 && chip <= 0x1AF {
        ArchProfile {
            cc_major: 10,
            cc_minor: 0,
            max_threads_per_sm: 2048,
            max_smem_per_sm: 233_472,
            max_smem_optin: 232_448,
            max_blocks_per_sm: 32,
        }
    } else if chip >= 0x1B0 && chip <= 0x1BF {
        ArchProfile {
            cc_major: 12,
            cc_minor: 0,
            max_threads_per_sm: 1536,
            max_smem_per_sm: 102_400,
            max_smem_optin: 101_376,
            max_blocks_per_sm: 24,
        }
    } else if chip >= 0x160 && chip <= 0x16F {
        ArchProfile {
            cc_major: 7,
            cc_minor: 5,
            max_threads_per_sm: 1024,
            max_smem_per_sm: 65_536,
            max_smem_optin: 65_536,
            max_blocks_per_sm: 16,
        }
    } else if chip >= 0x140 && chip <= 0x14F {
        ArchProfile {
            cc_major: 7,
            cc_minor: 0,
            max_threads_per_sm: 2048,
            max_smem_per_sm: 98_304,
            max_smem_optin: 98_304,
            max_blocks_per_sm: 32,
        }
    } else if chip == 0x130 {
        ArchProfile {
            cc_major: 6,
            cc_minor: 0,
            max_threads_per_sm: 2048,
            max_smem_per_sm: 65_536,
            max_smem_optin: 49_152,
            max_blocks_per_sm: 32,
        }
    } else if chip >= 0x131 && chip <= 0x13F {
        ArchProfile {
            cc_major: 6,
            cc_minor: 1,
            max_threads_per_sm: 2048,
            max_smem_per_sm: 98_304,
            max_smem_optin: 49_152,
            max_blocks_per_sm: 32,
        }
    } else {
        ArchProfile {
            cc_major: 8,
            cc_minor: 6,
            max_threads_per_sm: 1536,
            max_smem_per_sm: 102_400,
            max_smem_optin: 101_376,
            max_blocks_per_sm: 16,
        }
    }
}

/// Looks up `(model_name, default_clk_khz, default_mclk_khz)` for a PCI `(vid, did)`.
pub const fn lookup_pci_gpu(vid: u16, did: u16) -> (Option<&'static [u8]>, i32, i32) {
    if vid != 0x10DE {
        return (None, 1_700_000, 9_500_000);
    }
    match did {
        // Pascal (sm_60 / sm_61)
        0x15F7 | 0x15F8 | 0x15F9 => (Some(b"NVIDIA Tesla P100"), 1_328_000, 715_000),
        0x1B00 => (Some(b"NVIDIA TITAN X (Pascal)"), 1_531_000, 5_005_000),
        0x1B02 => (Some(b"NVIDIA TITAN Xp"), 1_582_000, 5_705_000),
        0x1B06 => (Some(b"NVIDIA GeForce GTX 1080 Ti"), 1_582_000, 5_505_000),
        0x1B38 => (Some(b"NVIDIA Tesla P40"), 1_531_000, 3_615_000),
        0x1B80 => (Some(b"NVIDIA GeForce GTX 1080"), 1_733_000, 5_005_000),
        0x1B81 => (Some(b"NVIDIA GeForce GTX 1070"), 1_683_000, 4_004_000),
        0x1B82 => (Some(b"NVIDIA GeForce GTX 1070 Ti"), 1_683_000, 4_004_000),
        0x1BB3 => (Some(b"NVIDIA Tesla P4"), 1_113_000, 3_003_000),
        0x1C02 => (Some(b"NVIDIA GeForce GTX 1060 3GB"), 1_708_000, 4_004_000),
        0x1C03 => (Some(b"NVIDIA GeForce GTX 1060 6GB"), 1_708_000, 4_004_000),
        // Volta (sm_70)
        0x1D81 => (Some(b"NVIDIA TITAN V"), 1_455_000, 850_000),
        0x1DB1 => (Some(b"NVIDIA Tesla V100 SXM2 16GB"), 1_530_000, 877_000),
        0x1DB4 => (Some(b"NVIDIA Tesla V100 PCIe 16GB"), 1_380_000, 877_000),
        0x1DB5 => (Some(b"NVIDIA Tesla V100 SXM2 32GB"), 1_530_000, 877_000),
        0x1DB6 => (Some(b"NVIDIA Tesla V100 PCIe 32GB"), 1_380_000, 877_000),
        0x1DBA => (Some(b"NVIDIA Quadro GV100"), 1_627_000, 850_000),
        0x1DF6 => (Some(b"NVIDIA Tesla V100S PCIe 32GB"), 1_601_000, 1_107_000),
        // Turing (sm_75)
        0x1E02 => (Some(b"NVIDIA TITAN RTX"), 1_770_000, 7_000_000),
        0x1E04 | 0x1E07 => (Some(b"NVIDIA GeForce RTX 2080 Ti"), 1_545_000, 7_000_000),
        0x1E30 => (Some(b"NVIDIA Quadro RTX 6000"), 1_770_000, 7_000_000),
        0x1E78 => (Some(b"NVIDIA Quadro RTX 8000"), 1_770_000, 7_000_000),
        0x1E81 => (Some(b"NVIDIA GeForce RTX 2080 SUPER"), 1_815_000, 7_750_000),
        0x1E82 | 0x1E87 => (Some(b"NVIDIA GeForce RTX 2080"), 1_710_000, 7_000_000),
        0x1E84 => (Some(b"NVIDIA GeForce RTX 2070 SUPER"), 1_770_000, 7_000_000),
        0x1E89 | 0x1F08 => (Some(b"NVIDIA GeForce RTX 2060"), 1_680_000, 7_000_000),
        0x1EB0 => (Some(b"NVIDIA Quadro RTX 5000"), 1_815_000, 7_000_000),
        0x1EB1 => (Some(b"NVIDIA Quadro RTX 4000"), 1_545_000, 6_500_000),
        0x1EB8 => (Some(b"NVIDIA Tesla T4"), 1_590_000, 5_000_000),
        0x1F02 | 0x1F07 => (Some(b"NVIDIA GeForce RTX 2070"), 1_620_000, 7_000_000),
        0x1F06 => (Some(b"NVIDIA GeForce RTX 2060 SUPER"), 1_650_000, 7_000_000),
        0x1F0A | 0x1F82 => (Some(b"NVIDIA GeForce GTX 1650"), 1_665_000, 6_000_000),
        0x2182 => (Some(b"NVIDIA GeForce GTX 1660 Ti"), 1_770_000, 6_000_000),
        0x2184 => (Some(b"NVIDIA GeForce GTX 1660"), 1_785_000, 4_001_000),
        0x2187 => (Some(b"NVIDIA GeForce GTX 1650 SUPER"), 1_725_000, 6_000_000),
        0x21C4 => (Some(b"NVIDIA GeForce GTX 1660 SUPER"), 1_785_000, 7_000_000),
        // Ampere Datacenter (sm_80)
        0x20B0 | 0x20F1 => (Some(b"NVIDIA A100"), 1_410_000, 1_215_000),
        0x20B2 | 0x20B5 => (Some(b"NVIDIA A100 80GB"), 1_410_000, 1_593_000),
        0x20B7 => (Some(b"NVIDIA A30"), 1_440_000, 1_215_000),
        // Ampere Consumer / Workstation (sm_86)
        0x2203 => (Some(b"NVIDIA GeForce RTX 3090 Ti"), 1_860_000, 10_501_000),
        0x2204 => (Some(b"NVIDIA GeForce RTX 3090"), 1_695_000, 9_751_000),
        0x2206 | 0x2216 => (Some(b"NVIDIA GeForce RTX 3080"), 1_710_000, 9_501_000),
        0x2208 => (Some(b"NVIDIA GeForce RTX 3080 Ti"), 1_665_000, 9_501_000),
        0x220A => (Some(b"NVIDIA GeForce RTX 3080 12GB"), 1_710_000, 9_501_000),
        0x2230 => (Some(b"NVIDIA RTX A6000"), 1_800_000, 8_000_000),
        0x2231 => (Some(b"NVIDIA RTX A5000"), 1_695_000, 8_000_000),
        0x2232 => (Some(b"NVIDIA RTX A4500"), 1_650_000, 8_000_000),
        0x2235 => (Some(b"NVIDIA A40"), 1_740_000, 7_250_000),
        0x2236 => (Some(b"NVIDIA A10"), 1_695_000, 6_251_000),
        0x2237 => (Some(b"NVIDIA A10G"), 1_710_000, 6_251_000),
        0x2482 => (Some(b"NVIDIA GeForce RTX 3070 Ti"), 1_770_000, 9_501_000),
        0x2484 | 0x2488 => (Some(b"NVIDIA GeForce RTX 3070"), 1_725_000, 7_000_000),
        0x2486 | 0x2489 | 0x24C9 => (Some(b"NVIDIA GeForce RTX 3060 Ti"), 1_665_000, 7_000_000),
        0x2487 | 0x2503 | 0x2504 => (Some(b"NVIDIA GeForce RTX 3060"), 1_777_000, 7_500_000),
        0x24B0 => (Some(b"NVIDIA RTX A4000"), 1_560_000, 7_000_000),
        0x2507 | 0x2508 | 0x2582 => (Some(b"NVIDIA GeForce RTX 3050"), 1_777_000, 7_000_000),
        // Hopper (sm_90)
        0x2321 => (Some(b"NVIDIA H100 NVL"), 1_785_000, 2_619_000),
        0x2330 => (Some(b"NVIDIA H100"), 1_830_000, 2_619_000),
        0x2331 => (Some(b"NVIDIA H100 PCIe"), 1_755_000, 1_593_000),
        0x2335 => (Some(b"NVIDIA H200 SXM"), 1_980_000, 3_201_000),
        0x233B => (Some(b"NVIDIA H200 NVL"), 1_785_000, 3_201_000),
        0x2342 | 0x2348 => (Some(b"NVIDIA GH200"), 1_980_000, 2_619_000),
        // Ada Lovelace (sm_89)
        0x2684 => (Some(b"NVIDIA GeForce RTX 4090"), 2_520_000, 10_501_000),
        0x2685 => (Some(b"NVIDIA GeForce RTX 4090 D"), 2_520_000, 10_501_000),
        0x26B1 => (Some(b"NVIDIA RTX 6000 Ada"), 2_505_000, 10_000_000),
        0x26B2 => (Some(b"NVIDIA RTX 5000 Ada"), 2_550_000, 9_000_000),
        0x26B3 => (Some(b"NVIDIA RTX 4500 Ada"), 2_580_000, 9_000_000),
        0x26B5 => (Some(b"NVIDIA L40"), 2_490_000, 9_000_000),
        0x26B9 => (Some(b"NVIDIA L40S"), 2_520_000, 9_000_000),
        0x2702 => (Some(b"NVIDIA GeForce RTX 4080 SUPER"), 2_550_000, 11_500_000),
        0x2704 => (Some(b"NVIDIA GeForce RTX 4080"), 2_505_000, 11_200_000),
        0x2705 => (Some(b"NVIDIA GeForce RTX 4070 Ti SUPER"), 2_610_000, 10_501_000),
        0x2782 => (Some(b"NVIDIA GeForce RTX 4070 Ti"), 2_610_000, 10_501_000),
        0x2783 => (Some(b"NVIDIA GeForce RTX 4070 SUPER"), 2_475_000, 10_501_000),
        0x2786 => (Some(b"NVIDIA GeForce RTX 4070"), 2_475_000, 10_501_000),
        0x27B0 | 0x27B2 => (Some(b"NVIDIA RTX 4000 Ada"), 2_175_000, 9_000_000),
        0x27B8 => (Some(b"NVIDIA L4"), 2_040_000, 6_250_000),
        0x2803 | 0x2805 => (Some(b"NVIDIA GeForce RTX 4060 Ti"), 2_535_000, 9_000_000),
        0x2882 => (Some(b"NVIDIA GeForce RTX 4060"), 2_460_000, 8_500_000),
        // Blackwell Datacenter (sm_100)
        0x2900 => (Some(b"NVIDIA B100"), 1_837_000, 4_000_000),
        0x2901 | 0x2941 => (Some(b"NVIDIA B200"), 1_965_000, 4_000_000),
        0x29C0 => (Some(b"NVIDIA GB200"), 2_062_000, 4_000_000),
        // Blackwell Consumer / Workstation (sm_120)
        0x2B85 => (Some(b"NVIDIA GeForce RTX 5090"), 2_407_000, 14_000_000),
        0x2B87 => (Some(b"NVIDIA GeForce RTX 5090 D"), 2_407_000, 14_000_000),
        0x2BB1 | 0x2BB5 => (Some(b"NVIDIA RTX PRO 6000 Blackwell"), 2_617_000, 14_000_000),
        0x2C02 => (Some(b"NVIDIA GeForce RTX 5080"), 2_617_000, 15_000_000),
        0x2C05 => (Some(b"NVIDIA GeForce RTX 5070 Ti"), 2_452_000, 14_000_000),
        0x2F04 => (Some(b"NVIDIA GeForce RTX 5070"), 2_512_000, 14_000_000),
        _ => (None, 1_700_000, 9_500_000),
    }
}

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

/// Formats a NUL-terminated GPU display name and returns `(default_clk_khz, default_mclk_khz)`.
pub fn format_gpu_name(vid: u16, did: u16, out: &mut [u8]) -> (i32, i32) {
    let (known, def_clk, def_mclk) = lookup_pci_gpu(vid, did);
    if !out.is_empty() {
        let mut pos = 0usize;
        if let Some(name) = known {
            push_bytes(out, &mut pos, name);
        } else {
            let prefix: &[u8] = match vid {
                0x1002 => b"AMD GPU (PCI ",
                0x8086 => b"Intel GPU (PCI ",
                _ => b"NVIDIA GPU (PCI ",
            };
            push_bytes(out, &mut pos, prefix);
            push_hex(out, &mut pos, vid as u32, 4);
            push_bytes(out, &mut pos, b":");
            push_hex(out, &mut pos, did as u32, 4);
            push_bytes(out, &mut pos, b")");
        }
        out[pos] = 0;
    }
    (def_clk, def_mclk)
}

/// Formats `"0000:BB:DD.F"` (NUL-terminated) from packed PCI BDF.
pub fn format_pci_bus_id(bdf: u32, out: &mut [u8]) -> usize {
    if out.is_empty() {
        return 0;
    }
    let mut pos = 0usize;
    push_bytes(out, &mut pos, b"0000:");
    push_hex(out, &mut pos, (bdf >> 8) & 0xFF, 2);
    push_bytes(out, &mut pos, b":");
    push_hex(out, &mut pos, (bdf >> 3) & 0x1F, 2);
    push_bytes(out, &mut pos, b".");
    push_hex(out, &mut pos, bdf & 0x7, 1);
    out[pos] = 0;
    pos
}

/// Universal `cuDeviceGetAttribute` query matching `gcl_nvcuda.c:1773-1845`.
pub const fn device_get_attribute(info: &DeviceAttrInfo, attrib: i32) -> i32 {
    match attrib {
        1 | 2 | 3 => 1024,            // MAX_THREADS_PER_BLOCK, MAX_BLOCK_DIM_X/Y
        4 => 64,                      // MAX_BLOCK_DIM_Z
        5 => i32::MAX,                // MAX_GRID_DIM_X
        6 | 7 => 65_535,              // MAX_GRID_DIM_Y/Z
        8 => 49_152,                  // MAX_SHARED_MEMORY_PER_BLOCK
        9 => 65_536,                  // TOTAL_CONSTANT_MEMORY
        10 => 32,                     // WARP_SIZE
        11 => i32::MAX,               // MAX_PITCH
        12 => 65_536,                 // MAX_REGISTERS_PER_BLOCK
        13 => info.clk_khz,           // CLOCK_RATE
        14 | 30 => 512,               // TEXTURE_ALIGNMENT, SURFACE_ALIGNMENT
        15 => 1,                      // GPU_OVERLAP
        16 => info.sm_count,          // MULTIPROCESSOR_COUNT
        17 | 18 | 20 | 32 | 35 => 0,  // EXEC_TIMEOUT, INTEGRATED, COMPUTE_MODE, ECC, TCC
        19 => 1,                      // CAN_MAP_HOST_MEMORY
        31 => 1,                      // CONCURRENT_KERNELS
        33 => ((info.bdf >> 8) & 0xFF) as i32, // PCI_BUS_ID
        34 => ((info.bdf >> 3) & 0x1F) as i32, // PCI_DEVICE_ID
        36 => info.mclk_khz,          // MEMORY_CLOCK_RATE
        37 => info.bus_width,         // GLOBAL_MEMORY_BUS_WIDTH
        38 => info.l2_bytes,          // L2_CACHE_SIZE
        39 => info.max_threads_per_sm,
        40 => 2,                      // ASYNC_ENGINE_COUNT
        41 => 1,                      // UNIFIED_ADDRESSING
        21 => 131_072,                // MAXIMUM_TEXTURE1D_WIDTH
        22 => 131_072,                // MAXIMUM_TEXTURE2D_WIDTH
        23 => 65_536,                 // MAXIMUM_TEXTURE2D_HEIGHT
        24 | 25 | 26 => 16_384,       // MAXIMUM_TEXTURE3D_WIDTH/HEIGHT/DEPTH
        27 | 28 => 32_768,            // MAXIMUM_TEXTURE2D_LAYERED_WIDTH/HEIGHT
        29 => 2_048,                  // MAXIMUM_TEXTURE2D_LAYERED_LAYERS
        42 => 32_768,                 // MAXIMUM_TEXTURE1D_LAYERED_WIDTH
        43 | 47 | 50 => 0,            // MULTI_GPU_BOARD*, PCI_DOMAIN_ID
        44 | 45 => 32_768,            // MAXIMUM_TEXTURE2D_GATHER_WIDTH/HEIGHT
        51 => 32,                     // TEXTURE_PITCH_ALIGNMENT (critical for Blender Cycles!)
        69 => 268_435_456,            // MAXIMUM_TEXTURE1D_LINEAR_WIDTH
        70 => 131_072,                // MAXIMUM_TEXTURE2D_LINEAR_WIDTH
        71 => 65_000,                 // MAXIMUM_TEXTURE2D_LINEAR_HEIGHT
        72 => 2_097_120,              // MAXIMUM_TEXTURE2D_LINEAR_PITCH
        75 => info.cc_major,
        76 => info.cc_minor,
        78 => 1,                      // STREAM_PRIORITIES_SUPPORTED
        81 => info.max_smem_per_sm,
        82 => 65_536,                 // MAX_REGISTERS_PER_MULTIPROCESSOR
        83 | 84 | 89 | 91 | 92 | 93 | 94 | 95 | 96 => 1,
        86 | 88 | 98 | 100 | 101 => 0,
        97 => info.max_smem_optin,
        99 | 102 | 113 | 115 | 122 | 123 | 129 => 1,
        106 => info.max_blocks_per_sm,
        108 => info.l2_bytes / 2,     // MAX_PERSISTING_L2_CACHE_SIZE
        109 => 134_217_728,           // MAX_ACCESS_POLICY_WINDOW_SIZE
        111 => 1024,                  // RESERVED_SHARED_MEMORY_PER_BLOCK
        125 | 141 | 145 | 150 => 0,
        _ => 0,
    }
}

/// Computes `cuOccupancyMaxActiveBlocksPerMultiprocessor` across all SM architectures
/// using overflow-safe `u64` shared-memory arithmetic.
pub const fn calc_max_active_blocks_per_sm(
    max_thr: i32,
    max_blk: i32,
    max_smem: i32,
    regs: u32,
    static_smem: u32,
    block_size: i32,
    dynamic_smem: u64,
) -> i32 {
    if block_size <= 0 {
        return 0;
    }
    let mt = if max_thr > 0 { max_thr as u64 } else { 1536 };
    let mb = if max_blk > 0 { max_blk as u64 } else { 16 };
    let ms = if max_smem > 0 { max_smem as u64 } else { 102_400 };
    let bs = block_size as u64;
    let r = if regs > 0 { regs as u64 } else { 32 };

    let mut by_thr = mt / bs;
    if by_thr > mb {
        by_thr = mb;
    }
    // Ampere/Ada/Turing SMs have 4 warp-scheduler sub-partitions of 16,384 regs each
    // (256-reg allocation granule per warp). A CTA with >4 warps/sub-partition * regs_per_warp > 16,384
    // is illegal and triggers XID 13 (e.g., Blender Cycles 544 threads x 118 regs = 5 warps * 3840 = 19200).
    let warps_per_cta = (bs + 31) / 32;
    let regs_per_warp = ((r + 7) & !7).saturating_mul(32);
    let warps_per_subp = (warps_per_cta + 3) / 4;
    let regs_per_subp_cta = warps_per_subp.saturating_mul(regs_per_warp);
    let by_reg = if regs_per_subp_cta > 16_384 {
        0
    } else if regs_per_subp_cta != 0 {
        16_384 / regs_per_subp_cta
    } else {
        mb
    };
    let tot_smem = (static_smem as u64)
        .saturating_add(dynamic_smem)
        .saturating_add(255)
        & !255;
    let by_smem = if tot_smem != 0 { ms / tot_smem } else { mb };

    let mut res = by_thr;
    if by_reg < res {
        res = by_reg;
    }
    if by_smem < res {
        res = by_smem;
    }
    res as i32
}

/// Adaptive headroom for `cuMemGetInfo_v2`: `0` when `total_vram_bytes == 0`,
/// otherwise `(total_vram_bytes / 16).min(512 MiB)` rounded down to a 4 KiB boundary.
pub const fn calc_mem_info_headroom(total_vram_bytes: u64) -> u64 {
    if total_vram_bytes == 0 {
        return 0;
    }
    let sixteenth = total_vram_bytes / 16;
    let cap: u64 = 512 * 1024 * 1024;
    let bounded = if sixteenth < cap { sixteenth } else { cap };
    bounded & !4095
}

/// Returns `true` ONLY for Ampere `sm_86` (`cc_major == 8 && cc_minor == 6`);
/// returns `false` for Turing, Ampere-sm80, Ada, Hopper, and Blackwell so non-sm_86
/// GPUs cleanly fall back to CE2 DMA.
pub const fn copy_sass_supported_for_boot0(boot0: u32) -> bool {
    let prof = arch_profile_for_boot0(boot0);
    prof.cc_major == 8 && prof.cc_minor == 6
}

/// Code-arena chunk count scaled by total GPU VRAM:
/// `64` (>= 12 GiB), `32` (>= 4 GiB), `16` (< 4 GiB).
pub const fn calc_code_arena_chunks(total_vram_bytes: u64) -> u32 {
    const GIB: u64 = 1024 * 1024 * 1024;
    if total_vram_bytes >= 12 * GIB {
        64
    } else if total_vram_bytes >= 4 * GIB {
        32
    } else {
        16
    }
}

/// Returns 	rue if NV_PMC_BOOT_0 represents a Turing+ GPU supporting Direct BAR1 P2P.
#[inline]
pub const fn peer_p2p_supported_for_boot0(boot0: u32) -> bool {
    let chip = (boot0 >> 20) & 0x1FF;
    chip >= 0x160
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arch_profiles_cover_pascal_through_blackwell() {
        let p100 = arch_profile_for_boot0(0x1300_00A1);
        assert_eq!((p100.cc_major, p100.cc_minor), (6, 0));
        assert_eq!(p100.max_threads_per_sm, 2048);
        assert_eq!(p100.max_smem_per_sm, 65_536);

        let gp102 = arch_profile_for_boot0(0x1320_00A1);
        assert_eq!((gp102.cc_major, gp102.cc_minor), (6, 1));
        assert_eq!(gp102.max_smem_per_sm, 98_304);
        assert_eq!(gp102.max_smem_optin, 49_152);

        let gv100 = arch_profile_for_boot0(0x1400_00A1);
        assert_eq!((gv100.cc_major, gv100.cc_minor), (7, 0));
        assert_eq!(gv100.max_threads_per_sm, 2048);
        assert_eq!(gv100.max_smem_optin, 98_304);

        assert_eq!(arch_profile_for_boot0(0x1640_00A1).cc_major, 7);
        assert_eq!(arch_profile_for_boot0(0x1700_00A1).max_smem_per_sm, 167_936);
        assert_eq!(arch_profile_for_boot0(0x1720_00A1).cc_minor, 6);
        assert_eq!(arch_profile_for_boot0(0x1800_00A1).max_smem_per_sm, 233_472);
        assert_eq!(arch_profile_for_boot0(0x1900_00A1).cc_minor, 9);
        assert_eq!(arch_profile_for_boot0(0x1A00_00A1).cc_major, 10);
        assert_eq!(arch_profile_for_boot0(0x1A00_00A1).max_blocks_per_sm, 32);
        assert_eq!(arch_profile_for_boot0(0x1B20_00A1).cc_major, 12);
    }

    #[test]
    fn pci_lookup_covers_all_nvidia_generations() {
        let cases: &[(u16, &[u8])] = &[
            // Pascal
            (0x15F8, b"NVIDIA Tesla P100"),
            (0x1B06, b"NVIDIA GeForce GTX 1080 Ti"),
            (0x1B80, b"NVIDIA GeForce GTX 1080"),
            (0x1B81, b"NVIDIA GeForce GTX 1070"),
            (0x1C03, b"NVIDIA GeForce GTX 1060 6GB"),
            // Volta
            (0x1DB4, b"NVIDIA Tesla V100 PCIe 16GB"),
            (0x1DB5, b"NVIDIA Tesla V100 SXM2 32GB"),
            (0x1D81, b"NVIDIA TITAN V"),
            // Turing
            (0x1F82, b"NVIDIA GeForce GTX 1650"),
            (0x21C4, b"NVIDIA GeForce GTX 1660 SUPER"),
            (0x1F08, b"NVIDIA GeForce RTX 2060"),
            (0x1E82, b"NVIDIA GeForce RTX 2080"),
            (0x1E04, b"NVIDIA GeForce RTX 2080 Ti"),
            (0x1EB8, b"NVIDIA Tesla T4"),
            (0x1E30, b"NVIDIA Quadro RTX 6000"),
            // Ampere
            (0x20B0, b"NVIDIA A100"),
            (0x20B7, b"NVIDIA A30"),
            (0x2236, b"NVIDIA A10"),
            (0x2235, b"NVIDIA A40"),
            (0x2507, b"NVIDIA GeForce RTX 3050"),
            (0x2504, b"NVIDIA GeForce RTX 3060"),
            (0x2484, b"NVIDIA GeForce RTX 3070"),
            (0x2206, b"NVIDIA GeForce RTX 3080"),
            (0x2204, b"NVIDIA GeForce RTX 3090"),
            (0x2203, b"NVIDIA GeForce RTX 3090 Ti"),
            // Ada
            (0x2882, b"NVIDIA GeForce RTX 4060"),
            (0x2786, b"NVIDIA GeForce RTX 4070"),
            (0x2704, b"NVIDIA GeForce RTX 4080"),
            (0x2684, b"NVIDIA GeForce RTX 4090"),
            (0x27B8, b"NVIDIA L4"),
            (0x26B9, b"NVIDIA L40S"),
            (0x26B1, b"NVIDIA RTX 6000 Ada"),
            // Hopper
            (0x2330, b"NVIDIA H100"),
            (0x2335, b"NVIDIA H200 SXM"),
            (0x2342, b"NVIDIA GH200"),
            // Blackwell
            (0x2900, b"NVIDIA B100"),
            (0x2901, b"NVIDIA B200"),
            (0x29C0, b"NVIDIA GB200"),
            (0x2F04, b"NVIDIA GeForce RTX 5070"),
            (0x2C05, b"NVIDIA GeForce RTX 5070 Ti"),
            (0x2C02, b"NVIDIA GeForce RTX 5080"),
            (0x2B85, b"NVIDIA GeForce RTX 5090"),
            (0x2BB1, b"NVIDIA RTX PRO 6000 Blackwell"),
        ];
        for &(did, exp) in cases {
            let (name, clk, mclk) = lookup_pci_gpu(0x10DE, did);
            assert_eq!(name, Some(exp), "mismatch for did={did:#06x}");
            assert!(clk > 0 && mclk > 0, "bad clocks for did={did:#06x}");
        }
    }

    #[test]
    fn gpu_names_and_bdf_formatting() {
        let mut buf = [0u8; 64];
        let (clk, mclk) = format_gpu_name(0x10DE, 0x2204, &mut buf);
        assert_eq!((clk, mclk), (1_695_000, 9_751_000));
        assert!(buf.starts_with(b"NVIDIA GeForce RTX 3090\0"));

        format_gpu_name(0x10DE, 0x9999, &mut buf);
        assert!(buf.starts_with(b"NVIDIA GPU (PCI 10DE:9999)\0"));

        format_gpu_name(0x1002, 0x744C, &mut buf);
        assert!(buf.starts_with(b"AMD GPU (PCI 1002:744C)\0"));

        let mut bdf_buf = [0u8; 32];
        let n = format_pci_bus_id(0x2100, &mut bdf_buf);
        assert_eq!(&bdf_buf[..n], b"0000:21:00.0");
    }

    #[test]
    fn device_attributes_match_contract() {
        let info = DeviceAttrInfo {
            clk_khz: 1_695_000,
            mclk_khz: 9_751_000,
            sm_count: 82,
            bus_width: 384,
            l2_bytes: 6_291_456,
            max_threads_per_sm: 1536,
            max_smem_per_sm: 102_400,
            max_smem_optin: 101_376,
            max_blocks_per_sm: 16,
            cc_major: 8,
            cc_minor: 6,
            bdf: (0x21 << 8) | (0x00 << 3),
        };
        assert_eq!(device_get_attribute(&info, 13), 1_695_000);
        assert_eq!(device_get_attribute(&info, 16), 82);
        assert_eq!(device_get_attribute(&info, 33), 0x21);
        assert_eq!(device_get_attribute(&info, 36), 9_751_000);
        assert_eq!(device_get_attribute(&info, 38), 6_291_456);
        assert_eq!(device_get_attribute(&info, 75), 8);
        assert_eq!(device_get_attribute(&info, 76), 6);
        assert_eq!(device_get_attribute(&info, 97), 101_376);
        assert_eq!(device_get_attribute(&info, 108), 3_145_728);
        assert_eq!(device_get_attribute(&info, 999), 0);

        assert_eq!(calc_max_active_blocks_per_sm(1536, 16, 102_400, 32, 0, 256, 0), 6);
        assert_eq!(calc_max_active_blocks_per_sm(1536, 16, 102_400, 128, 0, 256, 0), 2);
        assert_eq!(calc_max_active_blocks_per_sm(1536, 16, 102_400, 32, 32_768, 256, 32_768), 1);
        assert_eq!(calc_max_active_blocks_per_sm(1536, 16, 102_400, 32, 0, 256, u64::MAX), 0);
        assert_eq!(calc_max_active_blocks_per_sm(1536, 16, 102_400, 32, 0, 0, 0), 0);
    }

    #[test]
    fn test_ampere_subpartition_reg_limit_blender_cycles() {
        // Blender Cycles kernel_gpu_integrator_intersect_closest uses 118 regs/thread.
        // On Ampere (sm_86), 544 threads = 17 warps -> 5 warps on sub-partition 0:
        // 5 * 32 * 120 = 19,200 > 16,384 regs/sub-partition => MUST return 0 blocks!
        // 512 threads = 16 warps -> 4 warps/sub-partition: 4 * 32 * 120 = 15,360 <= 16,384 => 1 block!
        assert_eq!(calc_max_active_blocks_per_sm(1536, 16, 102_400, 118, 0, 544, 0), 0);
        assert_eq!(calc_max_active_blocks_per_sm(1536, 16, 102_400, 118, 0, 512, 0), 1);
    }

    #[test]
    fn vram_headroom_and_code_arena_chunks_scale_universally() {
        const MIB: u64 = 1024 * 1024;
        const GIB: u64 = 1024 * MIB;

        assert_eq!(calc_mem_info_headroom(0), 0);
        assert_eq!(calc_mem_info_headroom(4 * GIB), 256 * MIB);
        assert_eq!(calc_mem_info_headroom(6 * GIB), 384 * MIB);
        assert_eq!(calc_mem_info_headroom(8 * GIB), 512 * MIB);
        assert_eq!(calc_mem_info_headroom(12 * GIB), 512 * MIB);
        assert_eq!(calc_mem_info_headroom(24 * GIB), 512 * MIB);
        assert_eq!(calc_mem_info_headroom(48 * GIB), 512 * MIB);
        assert_eq!(calc_mem_info_headroom(80 * GIB), 512 * MIB);
        // 4 KiB rounding on non-aligned VRAM sizes
        assert_eq!(calc_mem_info_headroom(65_536 + 15) & 4095, 0);

        assert_eq!(calc_code_arena_chunks(0), 16);
        assert_eq!(calc_code_arena_chunks(2 * GIB), 16);
        assert_eq!(calc_code_arena_chunks(4 * GIB), 32);
        assert_eq!(calc_code_arena_chunks(6 * GIB), 32);
        assert_eq!(calc_code_arena_chunks(8 * GIB), 32);
        assert_eq!(calc_code_arena_chunks(12 * GIB), 64);
        assert_eq!(calc_code_arena_chunks(24 * GIB), 64);
        assert_eq!(calc_code_arena_chunks(48 * GIB), 64);
        assert_eq!(calc_code_arena_chunks(80 * GIB), 64);
    }

    #[test]
    fn copy_sass_supported_only_on_ampere_sm86() {
        // Turing sm_75 -> false
        assert!(!copy_sass_supported_for_boot0(0x1640_00A1));
        // Ampere A100 sm_80 -> false
        assert!(!copy_sass_supported_for_boot0(0x1700_00A1));
        // Ampere GA102/GA104 sm_86 -> true
        assert!(copy_sass_supported_for_boot0(0x1720_00A1));
        assert!(copy_sass_supported_for_boot0(0x1740_00A1));
        // Hopper sm_90 -> false
        assert!(!copy_sass_supported_for_boot0(0x1800_00A1));
        // Ada sm_89 -> false
        assert!(!copy_sass_supported_for_boot0(0x1900_00A1));
        // Blackwell DC sm_100 -> false
        assert!(!copy_sass_supported_for_boot0(0x1A00_00A1));
        // Blackwell Consumer sm_120 -> false
        assert!(!copy_sass_supported_for_boot0(0x1B20_00A1));
    }

    #[test]
    fn headroom_and_chunks_edge_boundaries() {
        const GIB: u64 = 1024 * 1024 * 1024;
        const MIB: u64 = 1024 * 1024;
        assert_eq!(calc_code_arena_chunks(4 * GIB - 1), 16);
        assert_eq!(calc_code_arena_chunks(4 * GIB), 32);
        assert_eq!(calc_code_arena_chunks(12 * GIB - 1), 32);
        assert_eq!(calc_code_arena_chunks(12 * GIB), 64);
        assert_eq!(calc_mem_info_headroom(u64::MAX), 512 * MIB);
        assert_eq!(calc_mem_info_headroom(15), 0);
    }

    #[test]
    fn peer_p2p_boot0_detection() {
        assert!(!peer_p2p_supported_for_boot0(0));
        assert!(!peer_p2p_supported_for_boot0(0x1400_00A1));
        assert!(peer_p2p_supported_for_boot0(0x1640_00A1));
        assert!(peer_p2p_supported_for_boot0(0x1720_00A1));
        assert!(peer_p2p_supported_for_boot0(0x1A00_00A1));
        assert!(peer_p2p_supported_for_boot0(0x1B20_00A1));
    }

    #[test]
    fn device_attr_contract_turing_through_blackwell_sm100_sm120() {
        const MIB: u64 = 1024 * 1024;
        const GIB: u64 = 1024 * MIB;

        struct ArchCase {
            boot0: u32,
            exp_cc: (i32, i32),
            exp_thr: i32,
            exp_smem: i32,
            exp_optin: i32,
            exp_blk: i32,
            sm_count: i32,
            bus_width: i32,
            l2_bytes: i32,
            clk_khz: i32,
            mclk_khz: i32,
            bdf: u32,
            vram_gib: u64,
            exp_headroom_mib: u64,
            exp_arena_chunks: u32,
            exp_copy_sass: bool,
        }

        let cases = [
            // Turing sm_75 (Tesla T4 / RTX 2080 Ti)
            ArchCase {
                boot0: 0x1640_00A1,
                exp_cc: (7, 5),
                exp_thr: 1024,
                exp_smem: 65_536,
                exp_optin: 65_536,
                exp_blk: 16,
                sm_count: 68,
                bus_width: 352,
                l2_bytes: 5_767_168,
                clk_khz: 1_545_000,
                mclk_khz: 7_000_000,
                bdf: (0x01 << 8) | (0x00 << 3),
                vram_gib: 4,
                exp_headroom_mib: 256,
                exp_arena_chunks: 32,
                exp_copy_sass: false,
            },
            // Ampere sm_86 (RTX 3090)
            ArchCase {
                boot0: 0x1720_00A1,
                exp_cc: (8, 6),
                exp_thr: 1536,
                exp_smem: 102_400,
                exp_optin: 101_376,
                exp_blk: 16,
                sm_count: 82,
                bus_width: 384,
                l2_bytes: 6_291_456,
                clk_khz: 1_695_000,
                mclk_khz: 9_751_000,
                bdf: (0x21 << 8) | (0x00 << 3),
                vram_gib: 24,
                exp_headroom_mib: 512,
                exp_arena_chunks: 64,
                exp_copy_sass: true,
            },
            // Ada Lovelace sm_89 (RTX 4090)
            ArchCase {
                boot0: 0x1900_00A1,
                exp_cc: (8, 9),
                exp_thr: 1536,
                exp_smem: 102_400,
                exp_optin: 101_376,
                exp_blk: 24,
                sm_count: 128,
                bus_width: 384,
                l2_bytes: 75_497_472,
                clk_khz: 2_520_000,
                mclk_khz: 10_501_000,
                bdf: (0x41 << 8) | (0x00 << 3),
                vram_gib: 24,
                exp_headroom_mib: 512,
                exp_arena_chunks: 64,
                exp_copy_sass: false,
            },
            // Hopper sm_90 (H100 80 GiB)
            ArchCase {
                boot0: 0x1800_00A1,
                exp_cc: (9, 0),
                exp_thr: 2048,
                exp_smem: 233_472,
                exp_optin: 232_448,
                exp_blk: 32,
                sm_count: 132,
                bus_width: 5120,
                l2_bytes: 52_428_800,
                clk_khz: 1_830_000,
                mclk_khz: 2_619_000,
                bdf: (0x61 << 8) | (0x00 << 3),
                vram_gib: 80,
                exp_headroom_mib: 512,
                exp_arena_chunks: 64,
                exp_copy_sass: false,
            },
            // Blackwell Datacenter sm_100 (B200 192 GiB)
            ArchCase {
                boot0: 0x1A00_00A1,
                exp_cc: (10, 0),
                exp_thr: 2048,
                exp_smem: 233_472,
                exp_optin: 232_448,
                exp_blk: 32,
                sm_count: 160,
                bus_width: 8192,
                l2_bytes: 100_663_296,
                clk_khz: 1_965_000,
                mclk_khz: 4_000_000,
                bdf: (0x81 << 8) | (0x00 << 3),
                vram_gib: 192,
                exp_headroom_mib: 512,
                exp_arena_chunks: 64,
                exp_copy_sass: false,
            },
            // Blackwell Consumer sm_120 (RTX 5090 32 GiB)
            ArchCase {
                boot0: 0x1B20_00A1,
                exp_cc: (12, 0),
                exp_thr: 1536,
                exp_smem: 102_400,
                exp_optin: 101_376,
                exp_blk: 24,
                sm_count: 170,
                bus_width: 512,
                l2_bytes: 100_663_296,
                clk_khz: 2_407_000,
                mclk_khz: 14_000_000,
                bdf: (0xC1 << 8) | (0x00 << 3),
                vram_gib: 32,
                exp_headroom_mib: 512,
                exp_arena_chunks: 64,
                exp_copy_sass: false,
            },
        ];

        for c in &cases {
            let prof = arch_profile_for_boot0(c.boot0);
            assert_eq!((prof.cc_major, prof.cc_minor), c.exp_cc);
            assert_eq!(prof.max_threads_per_sm, c.exp_thr);
            assert_eq!(prof.max_smem_per_sm, c.exp_smem);
            assert_eq!(prof.max_smem_optin, c.exp_optin);
            assert_eq!(prof.max_blocks_per_sm, c.exp_blk);
            assert_eq!(copy_sass_supported_for_boot0(c.boot0), c.exp_copy_sass);
            assert!(peer_p2p_supported_for_boot0(c.boot0));

            let info = DeviceAttrInfo {
                clk_khz: c.clk_khz,
                mclk_khz: c.mclk_khz,
                sm_count: c.sm_count,
                bus_width: c.bus_width,
                l2_bytes: c.l2_bytes,
                max_threads_per_sm: prof.max_threads_per_sm,
                max_smem_per_sm: prof.max_smem_per_sm,
                max_smem_optin: prof.max_smem_optin,
                max_blocks_per_sm: prof.max_blocks_per_sm,
                cc_major: prof.cc_major,
                cc_minor: prof.cc_minor,
                bdf: c.bdf,
            };

            assert_eq!(device_get_attribute(&info, 10), 32); // WARP_SIZE
            assert_eq!(device_get_attribute(&info, 13), c.clk_khz);
            assert_eq!(device_get_attribute(&info, 16), c.sm_count);
            assert_eq!(device_get_attribute(&info, 33), ((c.bdf >> 8) & 0xFF) as i32);
            assert_eq!(device_get_attribute(&info, 34), ((c.bdf >> 3) & 0x1F) as i32);
            assert_eq!(device_get_attribute(&info, 36), c.mclk_khz);
            assert_eq!(device_get_attribute(&info, 37), c.bus_width);
            assert_eq!(device_get_attribute(&info, 38), c.l2_bytes);
            assert_eq!(device_get_attribute(&info, 39), c.exp_thr);
            assert_eq!(device_get_attribute(&info, 41), 1); // UNIFIED_ADDRESSING
            assert_eq!(device_get_attribute(&info, 51), 32); // TEXTURE_PITCH_ALIGNMENT
            assert_eq!(device_get_attribute(&info, 75), c.exp_cc.0);
            assert_eq!(device_get_attribute(&info, 76), c.exp_cc.1);
            assert_eq!(device_get_attribute(&info, 81), c.exp_smem);
            assert_eq!(device_get_attribute(&info, 97), c.exp_optin);
            assert_eq!(device_get_attribute(&info, 106), c.exp_blk);
            assert_eq!(device_get_attribute(&info, 108), c.l2_bytes / 2);

            let vram = c.vram_gib * GIB;
            assert_eq!(calc_mem_info_headroom(vram), c.exp_headroom_mib * MIB);
            assert_eq!(calc_code_arena_chunks(vram), c.exp_arena_chunks);
        }

        // Verify 4..480 GiB VRAM headroom & code-arena scaling (up to GB200/Blackwell Ultra 480 GiB)
        for &(gib, exp_mib, exp_chunks) in &[
            (4u64, 256u64, 32u32),
            (6, 384, 32),
            (8, 512, 32),
            (12, 512, 64),
            (24, 512, 64),
            (32, 512, 64),
            (80, 512, 64),
            (192, 512, 64),
            (288, 512, 64),
            (480, 512, 64),
        ] {
            assert_eq!(calc_mem_info_headroom(gib * GIB), exp_mib * MIB);
            assert_eq!(calc_code_arena_chunks(gib * GIB), exp_chunks);
        }

        // Verify Blackwell RTX 5090 PCI lookup
        let mut name_buf = [0u8; 64];
        let (clk, mclk) = format_gpu_name(0x10DE, 0x2B85, &mut name_buf);
        assert_eq!((clk, mclk), (2_407_000, 14_000_000));
        assert!(name_buf.starts_with(b"NVIDIA GeForce RTX 5090\0"));
    }
}