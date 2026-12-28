//! `cudaDeviceProp` synthesis and `cudaDeviceGetAttribute` mapping across Turing..Blackwell.

/// Matches `struct cudaDeviceProp_min` in `win/gcl_kmdf/gcl_cudart_win.c`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CudaDevicePropMin {
    pub name: [u8; 256],
    pub uuid: [u8; 16],
    pub luid: [u8; 8],
    pub luid_device_node_mask: u32,
    pub total_global_mem: usize,
    pub shared_mem_per_block: usize,
    pub regs_per_block: i32,
    pub warp_size: i32,
    pub mem_pitch: usize,
    pub max_threads_per_block: i32,
    pub max_threads_dim: [i32; 3],
    pub max_grid_size: [i32; 3],
    pub clock_rate: i32,
    pub total_const_mem: usize,
    pub major: i32,
    pub minor: i32,
    pub pad: [u8; 128],
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(core::mem::size_of::<CudaDevicePropMin>() == 496);

/// Input descriptor for synthesizing `CudaDevicePropMin`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct GclDevPropInput {
    pub total_global_mem: usize,
    pub clk_khz: i32,
    pub cc_major: i32,
    pub cc_minor: i32,
    pub max_smem_per_sm: i32,
    pub max_smem_optin: i32,
}

/// Architecture limits for Turing (7.5), Ampere (8.0/8.6/8.7), Ada (8.9),
/// Hopper (9.0), and Blackwell (10.0/12.0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArchLimits {
    pub shared_mem_per_block: usize,
    pub shared_mem_per_sm: i32,
    pub shared_mem_optin: i32,
    pub regs_per_block: i32,
    pub regs_per_sm: i32,
    pub max_threads_per_block: i32,
    pub max_threads_per_sm: i32,
    pub max_blocks_per_sm: i32,
    pub warp_size: i32,
    pub total_const_mem: usize,
    pub mem_pitch: usize,
    pub max_threads_dim: [i32; 3],
    pub max_grid_size: [i32; 3],
}

pub const fn arch_limits_for_cc(major: i32, minor: i32) -> ArchLimits {
    let sm = major * 10 + minor;
    let (smem_sm, smem_optin, max_threads_sm, max_blocks_sm) = match sm {
        75 => (65_536, 65_536, 1024, 16),          // Turing
        80 => (167_936, 166_912, 2048, 32),        // Ampere GA100
        86 | 87 => (102_400, 101_376, 1536, 16),   // Ampere GA10x / Orin
        89 => (102_400, 101_376, 1536, 24),        // Ada Lovelace
        90 => (233_472, 232_448, 2048, 32),        // Hopper GH100
        100 => (233_472, 232_448, 2048, 32),       // Blackwell B100/B200
        120 => (102_400, 101_376, 1536, 24),       // Blackwell RTX 50xx
        _ => (102_400, 101_376, 1536, 16),         // Default Ampere GA10x
    };
    ArchLimits {
        shared_mem_per_block: 49_152,
        shared_mem_per_sm: smem_sm,
        shared_mem_optin: smem_optin,
        regs_per_block: 65_536,
        regs_per_sm: 65_536,
        max_threads_per_block: 1024,
        max_threads_per_sm: max_threads_sm,
        max_blocks_per_sm: max_blocks_sm,
        warp_size: 32,
        total_const_mem: 65_536,
        mem_pitch: 0x7fff_ffff,
        max_threads_dim: [1024, 1024, 64],
        max_grid_size: [0x7fff_ffff, 65_535, 65_535],
    }
}

/// Sanitize hardware-probed device topology values with safe Ampere defaults.
pub fn sanitize_hw_topology(sm_count: &mut i32, l2_bytes: &mut i32, bus_width: &mut i32) {
    if *sm_count <= 0 {
        *sm_count = 68;
    }
    if *l2_bytes <= 0 {
        *l2_bytes = 4 * 1024 * 1024;
    }
    if *bus_width <= 0 {
        *bus_width = 256;
    }
}

/// Fill `CudaDevicePropMin` from device info and name bytes.
pub fn fill_device_prop(out: &mut CudaDevicePropMin, dev_name: &[u8], inp: &GclDevPropInput) {
    *out = CudaDevicePropMin {
        name: [0u8; 256],
        uuid: [0u8; 16],
        luid: [0u8; 8],
        luid_device_node_mask: 0,
        total_global_mem: 0,
        shared_mem_per_block: 0,
        regs_per_block: 0,
        warp_size: 0,
        mem_pitch: 0,
        max_threads_per_block: 0,
        max_threads_dim: [0; 3],
        max_grid_size: [0; 3],
        clock_rate: 0,
        total_const_mem: 0,
        major: 0,
        minor: 0,
        pad: [0u8; 128],
    };

    // Copy C-string name up to first NUL or 255 bytes; fallback to "NVIDIA GPU".
    let name_len = dev_name.iter().position(|&b| b == 0).unwrap_or(dev_name.len());
    let src = if name_len > 0 { &dev_name[..name_len] } else { b"NVIDIA GPU" };
    let copy_len = src.len().min(out.name.len() - 1);
    out.name[..copy_len].copy_from_slice(&src[..copy_len]);
    out.name[copy_len] = 0;

    let major = if inp.cc_major > 0 { inp.cc_major } else { 8 };
    let minor = if inp.cc_major > 0 { inp.cc_minor } else { 6 };
    let lim = arch_limits_for_cc(major, minor);

    out.total_global_mem = inp.total_global_mem;
    out.shared_mem_per_block = lim.shared_mem_per_block;
    out.regs_per_block = lim.regs_per_block;
    out.warp_size = lim.warp_size;
    out.mem_pitch = lim.mem_pitch;
    out.max_threads_per_block = lim.max_threads_per_block;
    out.max_threads_dim = lim.max_threads_dim;
    out.max_grid_size = lim.max_grid_size;
    out.clock_rate = inp.clk_khz;
    out.total_const_mem = lim.total_const_mem;
    out.major = major;
    out.minor = minor;
}

/// Device attribute query input (matches `gcl_rs_dev_attr_info`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct GclDevAttrInfo {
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

/// Map `cudaDeviceAttr` (numeric IDs matching CUDA Runtime / Driver headers) to value.
pub fn device_get_attribute(info: &GclDevAttrInfo, attr: i32) -> i32 {
    let major = if info.cc_major > 0 { info.cc_major } else { 8 };
    let minor = if info.cc_major > 0 { info.cc_minor } else { 6 };
    let lim = arch_limits_for_cc(major, minor);
    let max_threads_sm = if info.max_threads_per_sm > 0 {
        info.max_threads_per_sm
    } else {
        lim.max_threads_per_sm
    };
    let max_smem_sm = if info.max_smem_per_sm > 0 {
        info.max_smem_per_sm
    } else {
        lim.shared_mem_per_sm
    };
    let max_smem_optin = if info.max_smem_optin > 0 {
        info.max_smem_optin
    } else {
        lim.shared_mem_optin
    };
    let max_blocks_sm = if info.max_blocks_per_sm > 0 {
        info.max_blocks_per_sm
    } else {
        lim.max_blocks_per_sm
    };

    match attr {
        1 => lim.max_threads_per_block,                          // cudaDevAttrMaxThreadsPerBlock
        2 => lim.max_threads_dim[0],                             // cudaDevAttrMaxBlockDimX
        3 => lim.max_threads_dim[1],                             // cudaDevAttrMaxBlockDimY
        4 => lim.max_threads_dim[2],                             // cudaDevAttrMaxBlockDimZ
        5 => lim.max_grid_size[0],                               // cudaDevAttrMaxGridDimX
        6 => lim.max_grid_size[1],                               // cudaDevAttrMaxGridDimY
        7 => lim.max_grid_size[2],                               // cudaDevAttrMaxGridDimZ
        8 => lim.shared_mem_per_block as i32,                    // cudaDevAttrMaxSharedMemoryPerBlock
        9 => lim.total_const_mem as i32,                         // cudaDevAttrTotalConstantMemory
        10 => lim.warp_size,                                     // cudaDevAttrWarpSize
        11 => lim.mem_pitch as i32,                              // cudaDevAttrMaxPitch
        12 => lim.regs_per_block,                                // cudaDevAttrMaxRegistersPerBlock
        13 => info.clk_khz,                                      // cudaDevAttrClockRate
        14 => 512,                                               // cudaDevAttrTextureAlignment
        15 => 1,                                                 // cudaDevAttrGpuOverlap
        16 => info.sm_count,                                     // cudaDevAttrMultiProcessorCount
        17 => 0,                                                 // cudaDevAttrKernelExecTimeout
        18 => 0,                                                 // cudaDevAttrIntegrated
        19 => 1,                                                 // cudaDevAttrCanMapHostMemory
        20 => 0,                                                 // cudaDevAttrComputeMode (Default)
        31 => 1,                                                 // cudaDevAttrConcurrentKernels
        32 => 0,                                                 // cudaDevAttrEccEnabled
        33 => ((info.bdf >> 8) & 0xFF) as i32,                   // cudaDevAttrPciBusId
        34 => ((info.bdf >> 3) & 0x1F) as i32,                   // cudaDevAttrPciDeviceId
        35 => 0,                                                 // cudaDevAttrTccDriver
        36 => info.mclk_khz,                                     // cudaDevAttrMemoryClockRate
        37 => info.bus_width,                                    // cudaDevAttrGlobalMemoryBusWidth
        38 => info.l2_bytes,                                     // cudaDevAttrL2CacheSize
        39 => max_threads_sm,                                    // cudaDevAttrMaxThreadsPerMultiProcessor
        40 => 2,                                                 // cudaDevAttrAsyncEngineCount
        41 => 1,                                                 // cudaDevAttrUnifiedAddressing
        50 => ((info.bdf >> 16) & 0xFFFF) as i32,                // cudaDevAttrPciDomainId
        75 => major,                                             // cudaDevAttrComputeCapabilityMajor
        76 => minor,                                             // cudaDevAttrComputeCapabilityMinor
        78 => 1,                                                 // cudaDevAttrGlobalL1CacheSupported
        79 => 1,                                                 // cudaDevAttrLocalL1CacheSupported
        81 => max_smem_sm,                                       // cudaDevAttrMaxSharedMemoryPerMultiprocessor
        82 => lim.regs_per_sm,                                   // cudaDevAttrMaxRegistersPerMultiprocessor
        83 => 1,                                                 // cudaDevAttrManagedMemory
        84 => 0,                                                 // cudaDevAttrIsMultiGpuBoard
        88 => 1,                                                 // cudaDevAttrHostNativeAtomicSupported
        90 => 1,                                                 // cudaDevAttrPageableMemoryAccess
        91 => 1,                                                 // cudaDevAttrConcurrentManagedAccess
        92 => 1,                                                 // cudaDevAttrComputePreemptionSupported
        93 => 1,                                                 // cudaDevAttrCanUseHostPointerForRegisteredMem
        95 => 1,                                                 // cudaDevAttrCooperativeLaunch
        97 => max_smem_optin,                                    // cudaDevAttrMaxSharedMemoryPerBlockOptin
        106 => max_blocks_sm,                                    // cudaDevAttrMaxBlocksPerMultiprocessor
        109 => if major >= 8 { 1024 } else { 0 },                // cudaDevAttrReservedSharedMemoryPerBlock
        119 => 1,                                                // cudaDevAttrMemoryPoolsSupported
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arch_limits_turing_through_blackwell() {
        let turing = arch_limits_for_cc(7, 5);
        assert_eq!(turing.max_threads_per_sm, 1024);
        assert_eq!(turing.max_blocks_per_sm, 16);
        assert_eq!(turing.shared_mem_per_sm, 65_536);

        let a100 = arch_limits_for_cc(8, 0);
        assert_eq!(a100.max_threads_per_sm, 2048);
        assert_eq!(a100.max_blocks_per_sm, 32);
        assert_eq!(a100.shared_mem_optin, 166_912);

        let ampere_ga102 = arch_limits_for_cc(8, 6);
        assert_eq!(ampere_ga102.max_threads_per_sm, 1536);
        assert_eq!(ampere_ga102.max_blocks_per_sm, 16);

        let ada = arch_limits_for_cc(8, 9);
        assert_eq!(ada.max_threads_per_sm, 1536);
        assert_eq!(ada.max_blocks_per_sm, 24);

        let hopper = arch_limits_for_cc(9, 0);
        assert_eq!(hopper.max_threads_per_sm, 2048);
        assert_eq!(hopper.max_blocks_per_sm, 32);
        assert_eq!(hopper.shared_mem_per_sm, 233_472);

        let b200 = arch_limits_for_cc(10, 0);
        assert_eq!(b200.max_threads_per_sm, 2048);
        assert_eq!(b200.max_blocks_per_sm, 32);

        let rtx5090 = arch_limits_for_cc(12, 0);
        assert_eq!(rtx5090.max_threads_per_sm, 1536);
        assert_eq!(rtx5090.max_blocks_per_sm, 24);
    }

    #[test]
    fn fill_device_prop_populates_fields_and_fallback_name() {
        let mut prop = unsafe { core::mem::zeroed::<CudaDevicePropMin>() };
        let inp = GclDevPropInput {
            total_global_mem: 24 * 1024 * 1024 * 1024,
            clk_khz: 2_520_000,
            cc_major: 8,
            cc_minor: 9,
            max_smem_per_sm: 102_400,
            max_smem_optin: 101_376,
        };
        fill_device_prop(&mut prop, b"NVIDIA GeForce RTX 4090\0", &inp);
        assert_eq!(&prop.name[..23], b"NVIDIA GeForce RTX 4090");
        assert_eq!(prop.name[23], 0);
        assert_eq!(prop.total_global_mem, 24 * 1024 * 1024 * 1024);
        assert_eq!(prop.shared_mem_per_block, 49_152);
        assert_eq!(prop.regs_per_block, 65_536);
        assert_eq!(prop.warp_size, 32);
        assert_eq!(prop.max_threads_per_block, 1024);
        assert_eq!(prop.max_threads_dim, [1024, 1024, 64]);
        assert_eq!(prop.max_grid_size, [0x7fff_ffff, 65_535, 65_535]);
        assert_eq!(prop.clock_rate, 2_520_000);
        assert_eq!(prop.major, 8);
        assert_eq!(prop.minor, 9);

        // Empty name + zero cc_major falls back to "NVIDIA GPU" and sm_86.
        let inp_empty = GclDevPropInput::default();
        fill_device_prop(&mut prop, b"\0", &inp_empty);
        assert_eq!(&prop.name[..10], b"NVIDIA GPU");
        assert_eq!(prop.name[10], 0);
        assert_eq!(prop.major, 8);
        assert_eq!(prop.minor, 6);
    }

    #[test]
    fn device_attributes_and_topology_sanitize() {
        let mut sm = 0;
        let mut l2 = -1;
        let mut bw = 0;
        sanitize_hw_topology(&mut sm, &mut l2, &mut bw);
        assert_eq!((sm, l2, bw), (68, 4 * 1024 * 1024, 256));

        let info = GclDevAttrInfo {
            clk_khz: 1_710_000,
            mclk_khz: 9_751_000,
            sm_count: 82,
            bus_width: 384,
            l2_bytes: 6 * 1024 * 1024,
            max_threads_per_sm: 1536,
            max_smem_per_sm: 102_400,
            max_smem_optin: 101_376,
            max_blocks_per_sm: 16,
            cc_major: 8,
            cc_minor: 6,
            bdf: (0x0001u32 << 16) | (0x07u32 << 8) | (0x02u32 << 3),
        };
        assert_eq!(device_get_attribute(&info, 1), 1024);
        assert_eq!(device_get_attribute(&info, 10), 32);
        assert_eq!(device_get_attribute(&info, 13), 1_710_000);
        assert_eq!(device_get_attribute(&info, 16), 82);
        assert_eq!(device_get_attribute(&info, 33), 0x07);
        assert_eq!(device_get_attribute(&info, 34), 0x02);
        assert_eq!(device_get_attribute(&info, 50), 0x0001);
        assert_eq!(device_get_attribute(&info, 36), 9_751_000);
        assert_eq!(device_get_attribute(&info, 37), 384);
        assert_eq!(device_get_attribute(&info, 38), 6 * 1024 * 1024);
        assert_eq!(device_get_attribute(&info, 39), 1536);
        assert_eq!(device_get_attribute(&info, 75), 8);
        assert_eq!(device_get_attribute(&info, 76), 6);
        assert_eq!(device_get_attribute(&info, 81), 102_400);
        assert_eq!(device_get_attribute(&info, 97), 101_376);
        assert_eq!(device_get_attribute(&info, 106), 16);
        assert_eq!(device_get_attribute(&info, 9999), 0);
    }
}
