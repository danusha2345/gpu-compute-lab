// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `no_std` universal NVIDIA GPU topology and fuse decoder (Turing..Blackwell).
//!
//! Decodes `NV_PMC_BOOT_0` chip ID, architecture-specific fuse register base,
//! GPC/TPC/FBP/LTC disable masks, SM count, memory bus width, and L2 cache size.

pub const GCL_TOPO_MAX_GPCS: usize = 16;
pub const GCL_TOPO_MAX_TPCS_PER_GPC: u32 = 16;
pub const GCL_TOPO_MAX_FBPS: u32 = 16;
pub const GCL_TOPO_MIN_BAR0_LEN: u64 = 0x0010_0000;
pub const GCL_TOPO_AMPERE_FUSE_BAR0_MIN: u64 = 0x0083_0000;
pub const GCL_TOPO_FUSE_BASE_PRE_AMPERE: u32 = 0x0002_1c00;
pub const GCL_TOPO_FUSE_BASE_AMPERE_PLUS: u32 = 0x0082_0c00;

/// Raw MMIO register snapshot fed from `GCL6_OP_READ_BOOT0`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclGpuTopoInput {
    pub boot0: u32,
    pub num_gpcs_reg: u32,
    pub tpc_per_gpc_reg: u32,
    pub num_fbps_reg: u32,
    pub ltc_per_fbp_reg: u32,
    pub gpc_disable_mask: u32,
    pub fbp_disable_mask: u32,
    pub _pad: u32,
    pub bar0_len: u64,
    pub tpc_disable_masks: [u32; GCL_TOPO_MAX_GPCS],
}

/// Decoded universal GPU topology summary.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclGpuTopo {
    pub chip_id: u32,
    pub fuse_base: u32,
    pub sm_per_tpc: u32,
    pub sm_count: u32,
    pub bus_bits: u32,
    pub active_gpcs: u32,
    pub active_tpcs: u32,
    pub active_fbps: u32,
    pub active_ltcs: u32,
    pub _pad: u32,
    pub l2_bytes: u64,
    pub packed_counts: u64,
}

/// Extract the 9-bit NVIDIA chip ID (`(boot0 >> 20) & 0x1ff`).
#[inline]
pub const fn chip_id_from_boot0(boot0: u32) -> u32 {
    (boot0 >> 20) & 0x1ff
}

/// Select the architecture-appropriate fuse register base address.
/// Ampere+ (`chip >= 0x170`) with a >= 8.2 MiB BAR0 uses `0x820c00`; older chips
/// or smaller BAR0 apertures use `0x021c00`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_gpu_topo_fuse_base(boot0: u32, bar0_len: u64) -> u32 {
    let chip = chip_id_from_boot0(boot0);
    if chip >= 0x170 && bar0_len >= GCL_TOPO_AMPERE_FUSE_BAR0_MIN {
        GCL_TOPO_FUSE_BASE_AMPERE_PLUS
    } else {
        GCL_TOPO_FUSE_BASE_PRE_AMPERE
    }
}

/// Pure Rust topology decoder shared between KMD FFI and unit tests.
pub fn decode_gpu_topo(input: &GclGpuTopoInput) -> GclGpuTopo {
    let chip = chip_id_from_boot0(input.boot0);
    let fuse_base = gcl_rs_gpu_topo_fuse_base(input.boot0, input.bar0_len);
    let sm_per_tpc = if chip >= 0x160 { 2 } else { 1 };

    let mut out = GclGpuTopo {
        chip_id: chip,
        fuse_base,
        sm_per_tpc,
        ..GclGpuTopo::default()
    };

    if input.bar0_len < GCL_TOPO_MIN_BAR0_LEN {
        return out;
    }

    let num_gpcs = input.num_gpcs_reg & 0x1f;
    let tpc_per_gpc = input.tpc_per_gpc_reg & 0x1f;
    let num_fbps = input.num_fbps_reg & 0x1f;
    let mut ltc_per_fbp = input.ltc_per_fbp_reg & 0x1f;

    if num_gpcs > 0
        && (num_gpcs as usize) <= GCL_TOPO_MAX_GPCS
        && tpc_per_gpc > 0
        && tpc_per_gpc <= GCL_TOPO_MAX_TPCS_PER_GPC
    {
        let mut active_gpcs = 0u32;
        let mut active_tpcs = 0u32;
        let tpc_mask = (1u32 << tpc_per_gpc) - 1;
        let mut g = 0usize;
        while g < num_gpcs as usize {
            if (input.gpc_disable_mask & (1u32 << (g as u32))) == 0 {
                active_gpcs += 1;
                let tpc_dis = input.tpc_disable_masks[g];
                let enabled_tpcs = (!tpc_dis) & tpc_mask;
                active_tpcs += enabled_tpcs.count_ones();
            }
            g += 1;
        }
        out.active_gpcs = active_gpcs;
        out.active_tpcs = active_tpcs;
        out.sm_count = active_tpcs.saturating_mul(sm_per_tpc);
    }

    if num_fbps > 0 && num_fbps <= GCL_TOPO_MAX_FBPS {
        let fbp_mask = (1u32 << num_fbps) - 1;
        let active_fbps = ((!input.fbp_disable_mask) & fbp_mask).count_ones();
        if ltc_per_fbp == 0 || ltc_per_fbp > 8 {
            ltc_per_fbp = 2;
        }
        let active_ltcs = active_fbps.saturating_mul(ltc_per_fbp);
        let l2_per_ltc = if chip >= 0x190 {
            4u64 * 1024 * 1024
        } else {
            512u64 * 1024
        };
        out.active_fbps = active_fbps;
        out.bus_bits = active_fbps.saturating_mul(64);
        out.active_ltcs = active_ltcs;
        out.l2_bytes = (active_ltcs as u64).saturating_mul(l2_per_ltc);
    }

    out.packed_counts = (out.active_gpcs as u64)
        | ((out.active_tpcs as u64) << 16)
        | ((out.active_fbps as u64) << 32)
        | ((out.active_ltcs as u64) << 48);
    out
}

/// FFI entry point called by `driver.c` for `GCL6_OP_READ_BOOT0`.
/// Returns 1 on success and writes `*out`, or 0 on null/misaligned pointers.
///
/// # Safety
/// `input` and `out` must be valid aligned pointers to `GclGpuTopoInput` and `GclGpuTopo`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_decode_gpu_topo(
    input: *const GclGpuTopoInput,
    out: *mut GclGpuTopo,
) -> u32 {
    if input.is_null() || out.is_null() || !input.is_aligned() || !out.is_aligned() {
        return 0;
    }
    // SAFETY: Caller guarantees `input` and `out` are valid, aligned, and non-overlapping.
    let decoded = decode_gpu_topo(unsafe { &*input });
    unsafe {
        *out = decoded;
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAR0_16M: u64 = 16 * 1024 * 1024;

    #[test]
    fn struct_abi_sizes() {
        assert_eq!(core::mem::size_of::<GclGpuTopoInput>(), 104);
        assert_eq!(core::mem::size_of::<GclGpuTopo>(), 56);
    }

    #[test]
    fn decode_turing_tu102() {
        // RTX 2080 Ti (TU102, chip 0x162): 6 GPCs, 6 TPC/GPC, 2 TPCs fused off -> 34 TPCs = 68 SMs
        // 6 FBPs, 1 FBP fused off? No, 352-bit is 11x32b; test full 6 FBPs (384-bit, 12 LTCs, 6 MiB L2).
        let mut tpc_dis = [0u32; GCL_TOPO_MAX_GPCS];
        tpc_dis[0] = 0b0000_0001; // 1 TPC disabled in GPC 0
        tpc_dis[5] = 0b0010_0000; // 1 TPC disabled in GPC 5
        let input = GclGpuTopoInput {
            boot0: 0x1620_00a1,
            num_gpcs_reg: 6,
            tpc_per_gpc_reg: 6,
            num_fbps_reg: 6,
            ltc_per_fbp_reg: 2,
            gpc_disable_mask: 0,
            fbp_disable_mask: 0,
            _pad: 0,
            bar0_len: BAR0_16M,
            tpc_disable_masks: tpc_dis,
        };
        let topo = decode_gpu_topo(&input);
        assert_eq!(topo.chip_id, 0x162);
        assert_eq!(topo.fuse_base, GCL_TOPO_FUSE_BASE_PRE_AMPERE);
        assert_eq!(topo.sm_per_tpc, 2);
        assert_eq!(topo.active_gpcs, 6);
        assert_eq!(topo.active_tpcs, 34);
        assert_eq!(topo.sm_count, 68);
        assert_eq!(topo.active_fbps, 6);
        assert_eq!(topo.bus_bits, 384);
        assert_eq!(topo.active_ltcs, 12);
        assert_eq!(topo.l2_bytes, 6 * 1024 * 1024);
        assert_eq!(
            topo.packed_counts,
            6u64 | (34u64 << 16) | (6u64 << 32) | (12u64 << 48)
        );
    }

    #[test]
    fn decode_ampere_ga102() {
        // RTX 3090 (GA102, chip 0x172): 7 GPCs, 6 TPC/GPC, 1 TPC fused off -> 41 TPCs = 82 SMs
        // 6 FBPs, 2 LTC/FBP -> 384-bit, 12 LTCs, 6 MiB L2.
        let mut tpc_dis = [0u32; GCL_TOPO_MAX_GPCS];
        tpc_dis[6] = 0b0010_0000;
        let input = GclGpuTopoInput {
            boot0: 0x1720_00a1,
            num_gpcs_reg: 7,
            tpc_per_gpc_reg: 6,
            num_fbps_reg: 6,
            ltc_per_fbp_reg: 2,
            gpc_disable_mask: 0,
            fbp_disable_mask: 0,
            _pad: 0,
            bar0_len: BAR0_16M,
            tpc_disable_masks: tpc_dis,
        };
        let topo = decode_gpu_topo(&input);
        assert_eq!(topo.chip_id, 0x172);
        assert_eq!(topo.fuse_base, GCL_TOPO_FUSE_BASE_AMPERE_PLUS);
        assert_eq!(topo.sm_per_tpc, 2);
        assert_eq!(topo.active_gpcs, 7);
        assert_eq!(topo.active_tpcs, 41);
        assert_eq!(topo.sm_count, 82);
        assert_eq!(topo.active_fbps, 6);
        assert_eq!(topo.bus_bits, 384);
        assert_eq!(topo.active_ltcs, 12);
        assert_eq!(topo.l2_bytes, 6 * 1024 * 1024);
    }

    #[test]
    fn decode_ada_ad102() {
        // RTX 4090 (AD102, chip 0x192): 12 GPCs (1 GPC disabled -> 11 active), 6 TPC/GPC,
        // 2 TPCs disabled in remaining GPCs -> 64 TPCs = 128 SMs; 6 FBPs, 3 LTC/FBP -> 18 LTCs * 4 MiB = 72 MiB L2.
        let mut tpc_dis = [0u32; GCL_TOPO_MAX_GPCS];
        tpc_dis[0] = 0b0000_0011; // 2 TPCs disabled
        let input = GclGpuTopoInput {
            boot0: 0x1920_00a1,
            num_gpcs_reg: 12,
            tpc_per_gpc_reg: 6,
            num_fbps_reg: 6,
            ltc_per_fbp_reg: 3,
            gpc_disable_mask: 1 << 11, // GPC 11 disabled
            fbp_disable_mask: 0,
            _pad: 0,
            bar0_len: BAR0_16M,
            tpc_disable_masks: tpc_dis,
        };
        let topo = decode_gpu_topo(&input);
        assert_eq!(topo.chip_id, 0x192);
        assert_eq!(topo.fuse_base, GCL_TOPO_FUSE_BASE_AMPERE_PLUS);
        assert_eq!(topo.sm_per_tpc, 2);
        assert_eq!(topo.active_gpcs, 11);
        assert_eq!(topo.active_tpcs, 64);
        assert_eq!(topo.sm_count, 128);
        assert_eq!(topo.active_fbps, 6);
        assert_eq!(topo.bus_bits, 384);
        assert_eq!(topo.active_ltcs, 18);
        assert_eq!(topo.l2_bytes, 72 * 1024 * 1024);
    }

    #[test]
    fn decode_hopper_gh100() {
        // H100 SXM5 (GH100, chip 0x180): 8 GPCs, 9 TPC/GPC, 6 TPCs fused off -> 66 TPCs = 132 SMs
        // 6 FBPs (1 disabled -> 5 active), 4 LTC/FBP -> 20 LTCs.
        let mut tpc_dis = [0u32; GCL_TOPO_MAX_GPCS];
        tpc_dis[0] = 0b0000_0011; // 2 disabled
        tpc_dis[1] = 0b0000_0011; // 2 disabled
        tpc_dis[2] = 0b0000_0011; // 2 disabled
        let input = GclGpuTopoInput {
            boot0: 0x1800_00a1,
            num_gpcs_reg: 8,
            tpc_per_gpc_reg: 9,
            num_fbps_reg: 6,
            ltc_per_fbp_reg: 4,
            gpc_disable_mask: 0,
            fbp_disable_mask: 1 << 5,
            _pad: 0,
            bar0_len: BAR0_16M,
            tpc_disable_masks: tpc_dis,
        };
        let topo = decode_gpu_topo(&input);
        assert_eq!(topo.chip_id, 0x180);
        assert_eq!(topo.fuse_base, GCL_TOPO_FUSE_BASE_AMPERE_PLUS);
        assert_eq!(topo.sm_per_tpc, 2);
        assert_eq!(topo.active_gpcs, 8);
        assert_eq!(topo.active_tpcs, 66);
        assert_eq!(topo.sm_count, 132);
        assert_eq!(topo.active_fbps, 5);
        assert_eq!(topo.bus_bits, 320);
        assert_eq!(topo.active_ltcs, 20);
        assert_eq!(topo.l2_bytes, 20 * 512 * 1024);
    }

    #[test]
    fn decode_blackwell_gb202() {
        // RTX 5090 (GB202, chip 0x1b2): 12 GPCs (1 disabled -> 11 active), 8 TPC/GPC,
        // 3 TPCs disabled -> 85 TPCs = 170 SMs; 8 FBPs (512-bit), 3 LTC/FBP -> 24 LTCs * 4 MiB = 96 MiB L2.
        let mut tpc_dis = [0u32; GCL_TOPO_MAX_GPCS];
        tpc_dis[0] = 0b0000_0111; // 3 TPCs disabled
        let input = GclGpuTopoInput {
            boot0: 0x1b20_00a1,
            num_gpcs_reg: 12,
            tpc_per_gpc_reg: 8,
            num_fbps_reg: 8,
            ltc_per_fbp_reg: 3,
            gpc_disable_mask: 1 << 11,
            fbp_disable_mask: 0,
            _pad: 0,
            bar0_len: BAR0_16M,
            tpc_disable_masks: tpc_dis,
        };
        let topo = decode_gpu_topo(&input);
        assert_eq!(topo.chip_id, 0x1b2);
        assert_eq!(topo.fuse_base, GCL_TOPO_FUSE_BASE_AMPERE_PLUS);
        assert_eq!(topo.sm_per_tpc, 2);
        assert_eq!(topo.active_gpcs, 11);
        assert_eq!(topo.active_tpcs, 85);
        assert_eq!(topo.sm_count, 170);
        assert_eq!(topo.active_fbps, 8);
        assert_eq!(topo.bus_bits, 512);
        assert_eq!(topo.active_ltcs, 24);
        assert_eq!(topo.l2_bytes, 96 * 1024 * 1024);
    }

    #[test]
    fn edge_cases_and_ffi_null_safety() {
        // Small BAR0 falls back to pre-Ampere fuse base and zeros counts if < 1 MiB.
        assert_eq!(
            gcl_rs_gpu_topo_fuse_base(0x1720_00a1, 0x0040_0000),
            GCL_TOPO_FUSE_BASE_PRE_AMPERE
        );
        let small = GclGpuTopoInput {
            boot0: 0x1720_00a1,
            num_gpcs_reg: 7,
            tpc_per_gpc_reg: 6,
            num_fbps_reg: 6,
            ltc_per_fbp_reg: 0,
            bar0_len: 0x0008_0000,
            ..GclGpuTopoInput::default()
        };
        let topo = decode_gpu_topo(&small);
        assert_eq!(topo.sm_count, 0);
        assert_eq!(topo.l2_bytes, 0);

        // ltc_per_fbp == 0 or > 8 defaults to 2; pre-Turing chip < 0x160 uses 1 SM/TPC.
        let pascal = GclGpuTopoInput {
            boot0: 0x1320_00a1,
            num_gpcs_reg: 6,
            tpc_per_gpc_reg: 5,
            num_fbps_reg: 6,
            ltc_per_fbp_reg: 0,
            bar0_len: BAR0_16M,
            ..GclGpuTopoInput::default()
        };
        let ptopo = decode_gpu_topo(&pascal);
        assert_eq!(ptopo.sm_per_tpc, 1);
        assert_eq!(ptopo.sm_count, 30);
        assert_eq!(ptopo.active_ltcs, 12);
        assert_eq!(ptopo.l2_bytes, 6 * 1024 * 1024);

        // Null pointer safety on FFI.
        let mut out = GclGpuTopo::default();
        assert_eq!(
            unsafe { gcl_rs_decode_gpu_topo(core::ptr::null(), &mut out) },
            0
        );
        assert_eq!(
            unsafe { gcl_rs_decode_gpu_topo(&pascal, core::ptr::null_mut()) },
            0
        );
        assert_eq!(unsafe { gcl_rs_decode_gpu_topo(&pascal, &mut out) }, 1);
        assert_eq!(out, ptopo);
    }
}
