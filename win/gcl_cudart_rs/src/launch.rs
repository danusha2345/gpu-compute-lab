//! Kernel launch validation, slot-ring indexing, descriptor setup, and SM occupancy calculation.

use crate::device_prop::arch_limits_for_cc;

pub const GCL6_MAGIC: u64 = 0x5950_4f43_364c_4347;
pub const GCL_MAX_PROGS: u32 = 128;

/// Prefix of `GCL6_LAUNCH_EX` populated during `cudaLaunchKernel`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclLaunchHeader {
    pub magic: u64,
    pub grid: [u32; 3],
    pub block: [u32; 3],
    pub shared_bytes: u32,
    pub regs: u32,
    pub lmem_bytes: u32,
    pub prog_id: u32,
    pub buf_count: u32,
    pub param_bytes: u32,
}

const _: () = assert!(core::mem::size_of::<GclLaunchHeader>() == 56);

/// Compute current target SM architecture integer (`major * 10 + minor`), fallback 86.
pub const fn cur_max_arch(cc_major: i32, cc_minor: i32) -> u32 {
    if cc_major > 0 && cc_minor >= 0 {
        (cc_major as u32) * 10 + (cc_minor as u32)
    } else {
        86
    }
}

/// Compute 1-based program slot ring index for `next_slot`.
pub const fn next_prog_slot_id(next_slot: u32) -> u32 {
    (next_slot % GCL_MAX_PROGS) + 1
}

/// Validate `gridDim` and `blockDim` against CUDA limits.
pub const fn validate_launch_dims(grid: [u32; 3], block: [u32; 3]) -> bool {
    if grid[0] == 0 || grid[1] == 0 || grid[2] == 0 {
        return false;
    }
    if block[0] == 0 || block[1] == 0 || block[2] == 0 {
        return false;
    }
    if block[0] > 1024 || block[1] > 1024 || block[2] > 64 {
        return false;
    }
    if grid[0] > 0x7fff_ffff || grid[1] > 65_535 || grid[2] > 65_535 {
        return false;
    }
    let threads = (block[0] as u64) * (block[1] as u64) * (block[2] as u64);
    threads >= 1 && threads <= 1024
}

/// Validate launch dimensions and populate `GclLaunchHeader`.
#[allow(clippy::too_many_arguments)]
pub fn prepare_launch_header(
    out: &mut GclLaunchHeader,
    grid: [u32; 3],
    block: [u32; 3],
    dynamic_shmem: usize,
    kern_shmem: u32,
    regs: u32,
    lmem_bytes: u32,
    prog_id: u32,
    param_bytes: u32,
) -> bool {
    if !validate_launch_dims(grid, block) {
        return false;
    }
    let shmem = if dynamic_shmem > 0 {
        if dynamic_shmem > u32::MAX as usize {
            return false;
        }
        dynamic_shmem as u32
    } else {
        kern_shmem
    };
    *out = GclLaunchHeader {
        magic: GCL6_MAGIC,
        grid,
        block,
        shared_bytes: shmem,
        regs,
        lmem_bytes,
        prog_id,
        buf_count: 0,
        param_bytes,
    };
    true
}

/// Compute maximum active blocks per SM (equivalent to `cudaOccupancyMaxActiveBlocksPerMultiprocessor`).
pub fn occupancy_max_active_blocks_per_sm(
    cc_major: i32,
    cc_minor: i32,
    block_size: i32,
    dynamic_smem_bytes: usize,
    static_smem_bytes: usize,
    regs_per_thread: i32,
) -> i32 {
    if block_size <= 0 || block_size > 1024 {
        return 0;
    }
    let lim = arch_limits_for_cc(cc_major, cc_minor);
    let warps_per_block = (block_size + lim.warp_size - 1) / lim.warp_size;
    let max_warps_per_sm = lim.max_threads_per_sm / lim.warp_size;

    let by_threads = max_warps_per_sm / warps_per_block;
    let mut active = by_threads.min(lim.max_blocks_per_sm);

    // Shared memory limit (use opt-in ceiling if dynamic+static exceeds 48 KiB).
    let total_smem = dynamic_smem_bytes.saturating_add(static_smem_bytes);
    if total_smem > 0 {
        let smem_cap = lim.shared_mem_per_sm as usize;
        if total_smem > lim.shared_mem_optin as usize {
            return 0;
        }
        let aligned_smem = (total_smem + 127) & !127usize;
        let by_smem = (smem_cap / aligned_smem) as i32;
        active = active.min(by_smem);
    }

    // Register file limit (256-register allocation granularity per warp on Turing..Blackwell).
    if regs_per_thread > 0 {
        if regs_per_thread > 255 {
            return 0;
        }
        let regs_per_warp = ((regs_per_thread * lim.warp_size) + 255) & !255;
        let regs_per_block = regs_per_warp * warps_per_block;
        if regs_per_block > lim.regs_per_block {
            return 0;
        }
        let by_regs = lim.regs_per_sm / regs_per_block;
        active = active.min(by_regs);
    }

    active.max(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arch_and_slot_helpers() {
        assert_eq!(cur_max_arch(8, 6), 86);
        assert_eq!(cur_max_arch(12, 0), 120);
        assert_eq!(cur_max_arch(0, 0), 86);
        assert_eq!(cur_max_arch(-1, 0), 86);

        assert_eq!(next_prog_slot_id(0), 1);
        assert_eq!(next_prog_slot_id(127), 128);
        assert_eq!(next_prog_slot_id(128), 1);
    }

    #[test]
    fn launch_validation_and_header_population() {
        assert!(validate_launch_dims([1, 1, 1], [256, 1, 1]));
        assert!(validate_launch_dims([0x7fff_ffff, 65535, 65535], [16, 16, 4]));
        assert!(!validate_launch_dims([0, 1, 1], [256, 1, 1]));
        assert!(!validate_launch_dims([1, 1, 1], [0, 1, 1]));
        assert!(!validate_launch_dims([1, 1, 1], [32, 32, 2])); // 2048 > 1024
        assert!(!validate_launch_dims([1, 1, 1], [1, 1, 65]));   // z > 64
        assert!(!validate_launch_dims([1, 65536, 1], [32, 1, 1]));

        let mut hdr = GclLaunchHeader::default();
        assert!(prepare_launch_header(&mut hdr, [4, 2, 1], [128, 2, 1], 0, 1024, 32, 64, 7, 48));
        assert_eq!(hdr.magic, GCL6_MAGIC);
        assert_eq!(hdr.grid, [4, 2, 1]);
        assert_eq!(hdr.block, [128, 2, 1]);
        assert_eq!(hdr.shared_bytes, 1024);
        assert_eq!(hdr.regs, 32);
        assert_eq!(hdr.lmem_bytes, 64);
        assert_eq!(hdr.prog_id, 7);
        assert_eq!(hdr.param_bytes, 48);

        assert!(prepare_launch_header(&mut hdr, [1, 1, 1], [64, 1, 1], 4096, 1024, 32, 0, 2, 16));
        assert_eq!(hdr.shared_bytes, 4096);
        assert!(!prepare_launch_header(&mut hdr, [0, 1, 1], [64, 1, 1], 0, 0, 0, 0, 1, 0));
    }

    #[test]
    fn occupancy_across_architectures() {
        // Ampere GA102 (sm_86): 1536 threads/SM -> 6 blocks of 256 threads
        assert_eq!(occupancy_max_active_blocks_per_sm(8, 6, 256, 0, 0, 32), 6);
        // Hopper GH100 (sm_90): 2048 threads/SM -> 8 blocks of 256 threads
        assert_eq!(occupancy_max_active_blocks_per_sm(9, 0, 256, 0, 0, 32), 8);
        // Turing (sm_75): 1024 threads/SM -> 4 blocks of 256 threads
        assert_eq!(occupancy_max_active_blocks_per_sm(7, 5, 256, 0, 0, 32), 4);
        // Shared memory bound on sm_86 (102400 bytes / 49152 = 2 blocks)
        assert_eq!(occupancy_max_active_blocks_per_sm(8, 6, 256, 49_152, 0, 32), 2);
        // Register bound: 128 regs/thread * 256 threads = 32768 regs/block -> 2 blocks per 65536
        assert_eq!(occupancy_max_active_blocks_per_sm(8, 6, 256, 0, 0, 128), 2);
        // Invalid inputs
        assert_eq!(occupancy_max_active_blocks_per_sm(8, 6, 0, 0, 0, 32), 0);
        assert_eq!(occupancy_max_active_blocks_per_sm(8, 6, 2048, 0, 0, 32), 0);
        assert_eq!(occupancy_max_active_blocks_per_sm(8, 6, 256, 512_000, 0, 32), 0);
    }
}
