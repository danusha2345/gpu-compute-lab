//! `#![no_std]` Unlocked-GPU GEMM Shape, Tile, Split-K & Math-Mode Autotuner.
//!
//! Inspired by `unlocked-ada-gemm` (from the `nv-uefi-unlocker` ecosystem):
//! when a Turing (SM 75), Ampere consumer (SM 86), Ada (SM 89), or Blackwell consumer (SM 120)
//! GPU has full-rate FP16/BF16/TF32/FP8 FP32-accumulate Tensor Cores unlocked
//! (`SS0 == 0x88888888`), stock consumer heuristics pick smaller tiles designed for half-rate
//! accumulate pipelines and leave 1.3x–1.93x TFLOP/s on the table.
//!
//! Pure `#![no_std]`, zero heap allocations, zero panics.

pub const GCL_GEMM_DTYPE_FP16: u32 = 0;
pub const GCL_GEMM_DTYPE_BF16: u32 = 1;
pub const GCL_GEMM_DTYPE_TF32: u32 = 2;
pub const GCL_GEMM_DTYPE_FP32: u32 = 3;
pub const GCL_GEMM_DTYPE_FP8: u32 = 4;
pub const GCL_GEMM_DTYPE_INT8: u32 = 5;
pub const GCL_GEMM_DTYPE_FP64: u32 = 6;
pub const GCL_GEMM_DTYPE_MAX: u32 = GCL_GEMM_DTYPE_FP64;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclGemmProblem {
    pub m: u32,
    pub n: u32,
    pub k: u32,
    pub batch: u32,
    pub dtype: u32,
    pub sm_major: u32,
    pub sm_minor: u32,
    pub sm_count: u32,
    pub tensor_unlocked: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclGemmPlan {
    pub tile_m: u32,
    pub tile_n: u32,
    pub tile_k: u32,
    pub stages: u32,
    pub split_k: u32,
    pub warps_m: u32,
    pub warps_n: u32,
    pub expected_tflops_ratio_x100: u32,
    pub use_mma_fullrate: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclGemmProblem>() == 36);
    assert!(core::mem::size_of::<GclGemmPlan>() == 36);
};

#[inline]
pub const fn dtype_elem_bytes(dtype: u32) -> u32 {
    match dtype {
        GCL_GEMM_DTYPE_FP16 | GCL_GEMM_DTYPE_BF16 => 2,
        GCL_GEMM_DTYPE_TF32 | GCL_GEMM_DTYPE_FP32 => 4,
        GCL_GEMM_DTYPE_FP8 | GCL_GEMM_DTYPE_INT8 => 1,
        GCL_GEMM_DTYPE_FP64 => 8,
        _ => 0,
    }
}

/// Per-SM shared memory capacity available to a CTA (bytes).
#[inline]
pub const fn smem_budget_bytes(sm_code: u32) -> u32 {
    if sm_code >= 90 {
        228 * 1024
    } else if sm_code == 80 {
        164 * 1024
    } else if sm_code >= 86 {
        100 * 1024
    } else if sm_code >= 75 {
        64 * 1024
    } else {
        48 * 1024
    }
}

/// Compute shared-memory footprint for A/B pipelined tiles (bytes).
#[inline]
pub const fn gemm_smem_bytes(tile_m: u32, tile_n: u32, tile_k: u32, stages: u32, dtype: u32) -> u64 {
    let eb = dtype_elem_bytes(dtype) as u64;
    let per_stage = ((tile_m as u64) + (tile_n as u64)) * (tile_k as u64) * eb;
    per_stage * (stages as u64)
}

#[inline]
const fn ceil_div_u64(a: u64, b: u64) -> u64 {
    if b == 0 {
        0
    } else {
        (a + b - 1) / b
    }
}

/// Whether this `(sm_code, dtype)` natively runs full-rate tensor MMA without consumer throttling.
#[inline]
const fn is_datacenter_fullrate(sm_code: u32) -> bool {
    sm_code == 80 || sm_code == 90 || sm_code == 100
}

/// Whether this `(sm_code, dtype)` supports hardware Tensor Core MMA.
#[inline]
const fn supports_tensor_mma(sm_code: u32, dtype: u32) -> bool {
    match dtype {
        GCL_GEMM_DTYPE_FP16 | GCL_GEMM_DTYPE_INT8 => sm_code >= 75,
        GCL_GEMM_DTYPE_BF16 | GCL_GEMM_DTYPE_TF32 => sm_code >= 80,
        GCL_GEMM_DTYPE_FP8 => sm_code >= 89,
        GCL_GEMM_DTYPE_FP64 => sm_code == 80 || sm_code == 90 || sm_code == 100,
        GCL_GEMM_DTYPE_FP32 => false,
        _ => false,
    }
}

/// Whether this `(sm_code, dtype)` suffers consumer half-rate FP32-accumulate throttling
/// unless `tensor_unlocked != 0` (`SS0 == 0x88888888`).
#[inline]
const fn is_consumer_throttled_dtype(sm_code: u32, dtype: u32) -> bool {
    if is_datacenter_fullrate(sm_code) {
        return false;
    }
    match sm_code {
        75 => dtype == GCL_GEMM_DTYPE_FP16,
        86 | 87 => matches!(
            dtype,
            GCL_GEMM_DTYPE_FP16 | GCL_GEMM_DTYPE_BF16 | GCL_GEMM_DTYPE_TF32
        ),
        89 | 120 => matches!(
            dtype,
            GCL_GEMM_DTYPE_FP16
                | GCL_GEMM_DTYPE_BF16
                | GCL_GEMM_DTYPE_TF32
                | GCL_GEMM_DTYPE_FP8
        ),
        _ => false,
    }
}

/// Compute optimal Split-K factor to keep `sm_count` saturated on small-M/N, large-K GEMMs.
fn compute_split_k(
    m: u32,
    n: u32,
    k: u32,
    batch: u32,
    tile_m: u32,
    tile_n: u32,
    tile_k: u32,
    sm_count: u32,
) -> u32 {
    if sm_count == 0 || tile_m == 0 || tile_n == 0 || tile_k == 0 {
        return 1;
    }
    let eff_batch = if batch == 0 { 1u64 } else { batch as u64 };
    let tiles_m = ceil_div_u64(m as u64, tile_m as u64);
    let tiles_n = ceil_div_u64(n as u64, tile_n as u64);
    let total_ctas = tiles_m.saturating_mul(tiles_n).saturating_mul(eff_batch);
    let sms = sm_count as u64;

    if total_ctas >= sms {
        return 1;
    }
    let k_iters = (k as u64) / (tile_k as u64);
    if k_iters < 4 {
        return 1;
    }

    // Target enough CTAs to fill 1-2 waves across SMs while keeping >= 2 K-tiles per slice.
    let max_by_k = (k_iters / 2).min(16);
    let desired = ceil_div_u64(sms, total_ctas.max(1)).min(max_by_k);
    if desired <= 1 {
        return 1;
    }

    // Round down to clean power-of-two (1, 2, 4, 8, 16) for uniform K-slice reduction.
    let mut sk = 1u32;
    while (sk as u64) * 2 <= desired && sk < 16 {
        sk *= 2;
    }
    sk
}

/// Trim pipeline `stages` if `(tile_m, tile_n, tile_k, stages)` exceeds per-SM shared memory.
#[inline]
const fn fit_stages_to_smem(
    tile_m: u32,
    tile_n: u32,
    tile_k: u32,
    mut stages: u32,
    dtype: u32,
    sm_code: u32,
) -> u32 {
    let budget = smem_budget_bytes(sm_code) as u64;
    while stages > 2 && gemm_smem_bytes(tile_m, tile_n, tile_k, stages, dtype) > budget {
        stages -= 1;
    }
    stages
}

/// Estimate expected TFLOP/s ratio (x100) relative to stock consumer heuristics.
fn estimate_tflops_ratio_x100(
    sm_code: u32,
    dtype: u32,
    m: u32,
    n: u32,
    k: u32,
    unlocked: bool,
    fullrate: bool,
) -> u32 {
    if !fullrate || !unlocked || !is_consumer_throttled_dtype(sm_code, dtype) {
        return 100;
    }
    let min_mn = if m < n { m } else { n };
    let ops_large = (m as u64).saturating_mul(n as u64) >= 1024 * 1024 && k >= 1024;
    let ops_med = min_mn >= 256 && k >= 512;

    match (sm_code, dtype) {
        // Ada (SM 89) & consumer Blackwell (SM 120): unlocked-ada-gemm reaches up to 1.93x
        (89 | 120, GCL_GEMM_DTYPE_FP16 | GCL_GEMM_DTYPE_BF16) => {
            if ops_large { 193 } else if ops_med { 172 } else { 142 }
        }
        (89 | 120, GCL_GEMM_DTYPE_FP8) => {
            if ops_large { 190 } else if ops_med { 168 } else { 138 }
        }
        (89 | 120, GCL_GEMM_DTYPE_TF32) => {
            if ops_large { 165 } else if ops_med { 148 } else { 130 }
        }
        // Ampere consumer (SM 86 RTX 3090/3080): full-rate FP16/BF16 FP32-accum unlocks ~1.85x
        (86 | 87, GCL_GEMM_DTYPE_FP16 | GCL_GEMM_DTYPE_BF16) => {
            if ops_large { 185 } else if ops_med { 165 } else { 136 }
        }
        (86 | 87, GCL_GEMM_DTYPE_TF32) => {
            if ops_large { 155 } else if ops_med { 140 } else { 130 }
        }
        // Turing consumer (SM 75 RTX 2080 Ti): full-rate FP16 FP32-accum unlocks ~1.75x
        (75, GCL_GEMM_DTYPE_FP16) => {
            if ops_large { 175 } else if ops_med { 155 } else { 132 }
        }
        _ => 100,
    }
}

/// Select an optimal tile/stage/split-K/warp GEMM plan for the given hardware and problem shape.
pub fn select_gemm_plan(prob: &GclGemmProblem) -> Option<GclGemmPlan> {
    if prob.m == 0 || prob.n == 0 || prob.k == 0 || prob.dtype > GCL_GEMM_DTYPE_MAX {
        return None;
    }
    if prob.sm_major < 7 || prob.sm_minor > 9 {
        return None;
    }
    let sm_code = prob.sm_major.saturating_mul(10).saturating_add(prob.sm_minor);
    if sm_code < 75 {
        return None;
    }

    let unlocked = prob.tensor_unlocked != 0;
    let has_mma = supports_tensor_mma(sm_code, prob.dtype);
    let fullrate = has_mma
        && (is_datacenter_fullrate(sm_code)
            || unlocked
            || !is_consumer_throttled_dtype(sm_code, prob.dtype));

    let small_m = prob.m <= 32;
    let med_m = prob.m <= 128;
    let small_n = prob.n <= 64;
    let large_mn = prob.m >= 1024 && prob.n >= 1024;

    let (tile_m, tile_n, tile_k, raw_stages, warps_m, warps_n) = if !has_mma {
        // SIMT FP32 / fallback path (no Tensor Core MMA)
        if small_m {
            (32, 128, 8, 2, 2, 4)
        } else if small_n {
            (128, 32, 8, 2, 4, 2)
        } else if sm_code >= 80 {
            (128, 128, 8, 3, 2, 4)
        } else {
            (64, 128, 8, 2, 2, 4)
        }
    } else if prob.dtype == GCL_GEMM_DTYPE_FP64 {
        // Datacenter DMMA (SM 80 / SM 90 / SM 100)
        if small_m {
            (32, 64, 16, 3, 2, 2)
        } else if sm_code >= 90 {
            (128, 128, 16, 4, 4, 2)
        } else {
            (64, 64, 16, 3, 2, 2)
        }
    } else if sm_code >= 100 {
        // Blackwell (SM 100 datacenter tcgen05 / SM 120 consumer RTX 50xx)
        let is_8bit = matches!(prob.dtype, GCL_GEMM_DTYPE_FP8 | GCL_GEMM_DTYPE_INT8);
        let is_tf32 = prob.dtype == GCL_GEMM_DTYPE_TF32;
        if small_m {
            (16, 128, if is_8bit { 128 } else { 64 }, 4, 1, 4)
        } else if !fullrate {
            // Locked consumer SM 120: smaller tile for half-rate accumulate
            (64, 128, if is_8bit { 64 } else if is_tf32 { 16 } else { 32 }, 3, 2, 4)
        } else if is_8bit {
            if large_mn { (128, 256, 128, 4, 4, 2) } else { (128, 128, 128, 4, 4, 2) }
        } else if is_tf32 {
            (128, 128, 32, 4, 4, 2)
        } else if large_mn && sm_code == 100 {
            (256, 128, 64, 4, 4, 2)
        } else if large_mn {
            (128, 256, 64, 4, 4, 2)
        } else {
            (128, 128, 64, 4, 4, 2)
        }
    } else if sm_code >= 90 {
        // Hopper (SM 90): WGMMA warpgroups (4x2 or 4x1) + TMA multi-stage pipeline
        let is_8bit = matches!(prob.dtype, GCL_GEMM_DTYPE_FP8 | GCL_GEMM_DTYPE_INT8);
        let is_tf32 = prob.dtype == GCL_GEMM_DTYPE_TF32;
        if small_m {
            (64, 128, if is_8bit { 128 } else { 64 }, 4, 4, 1)
        } else if is_8bit {
            (128, 256, 128, 4, 4, 2)
        } else if is_tf32 {
            (128, 128, 32, 4, 4, 2)
        } else if large_mn {
            (128, 256, 64, 4, 4, 2)
        } else {
            (128, 128, 64, 5, 4, 1)
        }
    } else if sm_code == 89 {
        // Ada Lovelace (SM 89): RTX 4090/4080/L40S (`unlocked-ada-gemm` target)
        let is_8bit = matches!(prob.dtype, GCL_GEMM_DTYPE_FP8 | GCL_GEMM_DTYPE_INT8);
        let is_tf32 = prob.dtype == GCL_GEMM_DTYPE_TF32;
        if small_m {
            let tk = if is_8bit { 128 } else if is_tf32 { 32 } else { 64 };
            (16, 128, tk, 3, 1, 4)
        } else if small_n {
            let tk = if is_8bit { 64 } else if is_tf32 { 16 } else { 32 };
            (128, 64, tk, 3, 4, 2)
        } else if fullrate {
            // Unlocked Ada: wide MMA tiles saturate full-rate FP32-accum tensor pipes!
            if is_8bit {
                if large_mn { (128, 256, 64, 3, 2, 4) } else { (128, 128, 64, 4, 2, 4) }
            } else if is_tf32 {
                (128, 128, 32, 3, 2, 4)
            } else if large_mn {
                (128, 256, 32, 3, 2, 4)
            } else if med_m {
                (64, 128, 64, 3, 2, 4)
            } else {
                (128, 128, 64, 3, 2, 4)
            }
        } else {
            // Stock consumer Ada (half-rate FP32 accum): conservative tiles
            if is_8bit {
                (64, 128, 64, 3, 2, 4)
            } else if is_tf32 {
                (64, 64, 16, 3, 2, 2)
            } else {
                (64, 128, 32, 3, 2, 4)
            }
        }
    } else if sm_code >= 86 {
        // Ampere consumer (SM 86 RTX 3090/3080/A6000): 100 KiB SMEM, cp.async
        let is_8bit = prob.dtype == GCL_GEMM_DTYPE_INT8;
        let is_tf32 = prob.dtype == GCL_GEMM_DTYPE_TF32;
        if small_m {
            let tk = if is_8bit { 64 } else if is_tf32 { 32 } else { 64 };
            (16, 128, tk, 3, 1, 4)
        } else if small_n {
            let tk = if is_8bit { 64 } else if is_tf32 { 16 } else { 32 };
            (128, 64, tk, 3, 4, 2)
        } else if fullrate {
            if is_8bit {
                (128, 128, 64, 4, 2, 4)
            } else if is_tf32 {
                (128, 128, 32, 3, 2, 4)
            } else if large_mn {
                (128, 256, 32, 3, 2, 4)
            } else {
                (128, 128, 32, 4, 2, 4)
            }
        } else {
            // Stock consumer SM 86 half-rate FP32-accum heuristic
            if is_tf32 {
                (64, 64, 16, 3, 2, 2)
            } else {
                (64, 128, 32, 3, 2, 4)
            }
        }
    } else if sm_code == 80 {
        // Ampere datacenter (SM 80 A100): 164 KiB SMEM, native full-rate
        let is_8bit = prob.dtype == GCL_GEMM_DTYPE_INT8;
        let is_tf32 = prob.dtype == GCL_GEMM_DTYPE_TF32;
        if small_m {
            (16, 128, if is_8bit { 128 } else if is_tf32 { 32 } else { 64 }, 4, 1, 4)
        } else if is_8bit {
            (128, 256, 64, 4, 2, 4)
        } else if is_tf32 {
            (128, 128, 32, 4, 2, 4)
        } else if large_mn {
            (128, 256, 32, 4, 2, 4)
        } else {
            (128, 128, 32, 4, 2, 4)
        }
    } else {
        // Turing (SM 75): 64 KiB SMEM, 2-stage double-buffering (no cp.async)
        let is_8bit = prob.dtype == GCL_GEMM_DTYPE_INT8;
        if small_m {
            (16, 128, if is_8bit { 64 } else { 32 }, 2, 1, 4)
        } else if fullrate {
            if is_8bit {
                (128, 128, 64, 2, 2, 4)
            } else {
                (128, 128, 32, 2, 2, 4)
            }
        } else {
            // Stock consumer Turing half-rate FP16 FP32-accum
            (64, 128, 32, 2, 2, 4)
        }
    };

    let stages = fit_stages_to_smem(tile_m, tile_n, tile_k, raw_stages, prob.dtype, sm_code);
    let split_k = compute_split_k(
        prob.m,
        prob.n,
        prob.k,
        prob.batch,
        tile_m,
        tile_n,
        tile_k,
        prob.sm_count,
    );
    let expected_tflops_ratio_x100 =
        estimate_tflops_ratio_x100(sm_code, prob.dtype, prob.m, prob.n, prob.k, unlocked, fullrate);

    Some(GclGemmPlan {
        tile_m,
        tile_n,
        tile_k,
        stages,
        split_k,
        warps_m,
        warps_n,
        expected_tflops_ratio_x100,
        use_mma_fullrate: if fullrate { 1 } else { 0 },
    })
}

/// C FFI entrypoint for unlocked-GPU GEMM tile/split-K/math-mode selection.
/// Returns `1` on success, `0` on invalid pointer or unsupported parameters.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_gemm_select_plan(
    prob: *const GclGemmProblem,
    out_plan: *mut GclGemmPlan,
) -> i32 {
    if prob.is_null() || out_plan.is_null() {
        return 0;
    }
    let p = unsafe { *prob };
    match select_gemm_plan(&p) {
        Some(plan) => {
            unsafe { *out_plan = plan };
            1
        }
        None => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    fn mk_prob(
        m: u32,
        n: u32,
        k: u32,
        batch: u32,
        dtype: u32,
        sm_major: u32,
        sm_minor: u32,
        sm_count: u32,
        tensor_unlocked: u32,
    ) -> GclGemmProblem {
        GclGemmProblem {
            m,
            n,
            k,
            batch,
            dtype,
            sm_major,
            sm_minor,
            sm_count,
            tensor_unlocked,
        }
    }

    #[test]
    fn reject_zero_dims_invalid_dtype_and_old_arch() {
        assert!(select_gemm_plan(&mk_prob(0, 1024, 1024, 1, GCL_GEMM_DTYPE_FP16, 8, 6, 82, 1)).is_none());
        assert!(select_gemm_plan(&mk_prob(1024, 0, 1024, 1, GCL_GEMM_DTYPE_FP16, 8, 6, 82, 1)).is_none());
        assert!(select_gemm_plan(&mk_prob(1024, 1024, 0, 1, GCL_GEMM_DTYPE_FP16, 8, 6, 82, 1)).is_none());
        assert!(select_gemm_plan(&mk_prob(1024, 1024, 1024, 1, 99, 8, 6, 82, 1)).is_none());
        assert!(select_gemm_plan(&mk_prob(1024, 1024, 1024, 1, GCL_GEMM_DTYPE_FP16, 6, 1, 28, 0)).is_none());
        assert!(select_gemm_plan(&mk_prob(1024, 1024, 1024, 1, GCL_GEMM_DTYPE_FP16, 7, 0, 80, 0)).is_none());
    }

    #[test]
    fn sm75_turing_locked_vs_unlocked_fp16() {
        let locked = select_gemm_plan(&mk_prob(4096, 4096, 4096, 1, GCL_GEMM_DTYPE_FP16, 7, 5, 68, 0)).unwrap();
        let unlocked = select_gemm_plan(&mk_prob(4096, 4096, 4096, 1, GCL_GEMM_DTYPE_FP16, 7, 5, 68, 1)).unwrap();
        assert_eq!(locked.use_mma_fullrate, 0);
        assert_eq!(locked.expected_tflops_ratio_x100, 100);
        assert_eq!(locked.stages, 2);
        assert_eq!(unlocked.use_mma_fullrate, 1);
        assert_eq!(unlocked.stages, 2);
        assert!(unlocked.tile_m * unlocked.tile_n > locked.tile_m * locked.tile_n);
        assert!(unlocked.expected_tflops_ratio_x100 >= 160);
    }

    #[test]
    fn sm75_turing_bf16_tf32_fallback_to_simt() {
        let bf16 = select_gemm_plan(&mk_prob(2048, 2048, 2048, 1, GCL_GEMM_DTYPE_BF16, 7, 5, 68, 1)).unwrap();
        let tf32 = select_gemm_plan(&mk_prob(2048, 2048, 2048, 1, GCL_GEMM_DTYPE_TF32, 7, 5, 68, 1)).unwrap();
        assert_eq!(bf16.use_mma_fullrate, 0);
        assert_eq!(tf32.use_mma_fullrate, 0);
        assert_eq!(bf16.expected_tflops_ratio_x100, 100);
    }

    #[test]
    fn sm80_ampere_datacenter_native_fullrate() {
        let p = select_gemm_plan(&mk_prob(4096, 4096, 4096, 1, GCL_GEMM_DTYPE_BF16, 8, 0, 108, 0)).unwrap();
        assert_eq!(p.use_mma_fullrate, 1);
        assert_eq!(p.tile_m, 128);
        assert_eq!(p.tile_n, 256);
        assert_eq!(p.stages, 4);
        assert_eq!(p.expected_tflops_ratio_x100, 100);
    }

    #[test]
    fn sm86_rtx3090_unlocked_fp16_widens_tile_and_boosts_ratio() {
        let locked = select_gemm_plan(&mk_prob(4096, 4096, 4096, 1, GCL_GEMM_DTYPE_FP16, 8, 6, 82, 0)).unwrap();
        let unlocked = select_gemm_plan(&mk_prob(4096, 4096, 4096, 1, GCL_GEMM_DTYPE_FP16, 8, 6, 82, 1)).unwrap();
        assert_eq!(locked.use_mma_fullrate, 0);
        assert_eq!(locked.tile_m, 64);
        assert_eq!(locked.tile_n, 128);
        assert_eq!(locked.expected_tflops_ratio_x100, 100);

        assert_eq!(unlocked.use_mma_fullrate, 1);
        assert_eq!(unlocked.tile_m, 128);
        assert_eq!(unlocked.tile_n, 256);
        assert_eq!(unlocked.stages, 3);
        assert_eq!(unlocked.expected_tflops_ratio_x100, 185);
    }

    #[test]
    fn sm89_ada_unlocked_fp16_bf16_reaches_193x_target() {
        let locked = select_gemm_plan(&mk_prob(4096, 4096, 4096, 1, GCL_GEMM_DTYPE_FP16, 8, 9, 128, 0)).unwrap();
        let unlocked = select_gemm_plan(&mk_prob(4096, 4096, 4096, 1, GCL_GEMM_DTYPE_FP16, 8, 9, 128, 1)).unwrap();
        assert_eq!(locked.use_mma_fullrate, 0);
        assert_eq!(locked.expected_tflops_ratio_x100, 100);
        assert_eq!(unlocked.use_mma_fullrate, 1);
        assert_eq!(unlocked.tile_m, 128);
        assert_eq!(unlocked.tile_n, 256);
        assert_eq!(unlocked.expected_tflops_ratio_x100, 193);
    }

    #[test]
    fn sm89_ada_unlocked_fp8_selects_k64_wide_tile() {
        let locked = select_gemm_plan(&mk_prob(4096, 4096, 4096, 1, GCL_GEMM_DTYPE_FP8, 8, 9, 128, 0)).unwrap();
        let unlocked = select_gemm_plan(&mk_prob(4096, 4096, 4096, 1, GCL_GEMM_DTYPE_FP8, 8, 9, 128, 1)).unwrap();
        assert_eq!(locked.use_mma_fullrate, 0);
        assert_eq!(unlocked.use_mma_fullrate, 1);
        assert_eq!(unlocked.tile_k, 64);
        assert_eq!(unlocked.tile_m, 128);
        assert_eq!(unlocked.tile_n, 256);
        assert_eq!(unlocked.expected_tflops_ratio_x100, 190);
    }

    #[test]
    fn sm90_hopper_wgmma_warpgroup_and_fp8() {
        let fp16 = select_gemm_plan(&mk_prob(4096, 4096, 4096, 1, GCL_GEMM_DTYPE_FP16, 9, 0, 132, 0)).unwrap();
        let fp8 = select_gemm_plan(&mk_prob(4096, 4096, 4096, 1, GCL_GEMM_DTYPE_FP8, 9, 0, 132, 0)).unwrap();
        assert_eq!(fp16.use_mma_fullrate, 1);
        assert_eq!(fp16.warps_m, 4);
        assert_eq!(fp16.tile_k, 64);
        assert_eq!(fp8.use_mma_fullrate, 1);
        assert_eq!(fp8.tile_k, 128);
        assert!(fp8.stages >= 4);
    }

    #[test]
    fn sm100_and_sm120_blackwell_datacenter_vs_consumer() {
        let b200 = select_gemm_plan(&mk_prob(8192, 8192, 4096, 1, GCL_GEMM_DTYPE_BF16, 10, 0, 148, 0)).unwrap();
        assert_eq!(b200.use_mma_fullrate, 1);
        assert_eq!(b200.tile_m, 256);
        assert_eq!(b200.tile_n, 128);
        assert_eq!(b200.expected_tflops_ratio_x100, 100);

        let rtx5090_locked = select_gemm_plan(&mk_prob(4096, 4096, 4096, 1, GCL_GEMM_DTYPE_FP16, 12, 0, 170, 0)).unwrap();
        let rtx5090_unlocked = select_gemm_plan(&mk_prob(4096, 4096, 4096, 1, GCL_GEMM_DTYPE_FP16, 12, 0, 170, 1)).unwrap();
        assert_eq!(rtx5090_locked.use_mma_fullrate, 0);
        assert_eq!(rtx5090_unlocked.use_mma_fullrate, 1);
        assert_eq!(rtx5090_unlocked.expected_tflops_ratio_x100, 193);
    }

    #[test]
    fn skinny_llm_decode_triggers_split_k_and_small_tile_m() {
        // LLM decode: M=8, N=4096, K=8192 on 82-SM RTX 3090 -> only 32 tiles without split-K
        let p = select_gemm_plan(&mk_prob(8, 4096, 8192, 1, GCL_GEMM_DTYPE_FP16, 8, 6, 82, 1)).unwrap();
        assert_eq!(p.tile_m, 16);
        assert_eq!(p.tile_n, 128);
        assert_eq!(p.tile_k, 64);
        assert!(p.split_k >= 2, "expected split_k >= 2, got {}", p.split_k);
        assert!(p.split_k.is_power_of_two());
    }

    #[test]
    fn batched_gemm_suppresses_unnecessary_split_k() {
        // batch=32 gives 32 * 32 = 1024 CTAs >> 82 SMs -> split_k stays 1
        let p = select_gemm_plan(&mk_prob(8, 4096, 8192, 32, GCL_GEMM_DTYPE_FP16, 8, 6, 82, 1)).unwrap();
        assert_eq!(p.split_k, 1);
    }

    #[test]
    fn fp32_simt_and_fp64_dmma_handling() {
        let fp32 = select_gemm_plan(&mk_prob(2048, 2048, 2048, 1, GCL_GEMM_DTYPE_FP32, 8, 6, 82, 1)).unwrap();
        assert_eq!(fp32.use_mma_fullrate, 0);
        assert_eq!(fp32.tile_k, 8);

        let a100_fp64 = select_gemm_plan(&mk_prob(2048, 2048, 2048, 1, GCL_GEMM_DTYPE_FP64, 8, 0, 108, 0)).unwrap();
        assert_eq!(a100_fp64.use_mma_fullrate, 1);
        assert_eq!(a100_fp64.tile_k, 16);

        let rtx3090_fp64 = select_gemm_plan(&mk_prob(2048, 2048, 2048, 1, GCL_GEMM_DTYPE_FP64, 8, 6, 82, 1)).unwrap();
        assert_eq!(rtx3090_fp64.use_mma_fullrate, 0);
    }

    #[test]
    fn smem_budget_never_exceeded_across_architectures_and_dtypes() {
        let archs = [(7, 5, 68), (8, 0, 108), (8, 6, 82), (8, 9, 128), (9, 0, 132), (10, 0, 148), (12, 0, 170)];
        let dtypes = [
            GCL_GEMM_DTYPE_FP16,
            GCL_GEMM_DTYPE_BF16,
            GCL_GEMM_DTYPE_TF32,
            GCL_GEMM_DTYPE_FP32,
            GCL_GEMM_DTYPE_FP8,
            GCL_GEMM_DTYPE_INT8,
            GCL_GEMM_DTYPE_FP64,
        ];
        for &(maj, min, sms) in &archs {
            let sm_code = maj * 10 + min;
            let budget = smem_budget_bytes(sm_code) as u64;
            for &dt in &dtypes {
                for &unlk in &[0u32, 1u32] {
                    for &(m, n, k) in &[(16, 4096, 4096), (512, 512, 512), (4096, 4096, 4096)] {
                        let plan = select_gemm_plan(&mk_prob(m, n, k, 1, dt, maj, min, sms, unlk)).unwrap();
                        assert!(plan.stages >= 2);
                        assert!(plan.warps_m >= 1 && plan.warps_n >= 1);
                        let used = gemm_smem_bytes(plan.tile_m, plan.tile_n, plan.tile_k, plan.stages, dt);
                        assert!(
                            used <= budget,
                            "SM{sm_code} dt={dt} unlk={unlk} used={used} > budget={budget} plan={plan:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn ffi_null_safety_and_roundtrip() {
        let prob = mk_prob(4096, 4096, 4096, 1, GCL_GEMM_DTYPE_FP16, 8, 9, 128, 1);
        let mut plan = GclGemmPlan::default();
        unsafe {
            assert_eq!(gcl_cuda_rs_gemm_select_plan(ptr::null(), &mut plan), 0);
            assert_eq!(gcl_cuda_rs_gemm_select_plan(&prob, ptr::null_mut()), 0);
            assert_eq!(gcl_cuda_rs_gemm_select_plan(&prob, &mut plan), 1);
        }
        assert_eq!(plan.tile_m, 128);
        assert_eq!(plan.tile_n, 256);
        assert_eq!(plan.use_mma_fullrate, 1);
        assert_eq!(plan.expected_tflops_ratio_x100, 193);
    }

    #[test]
    fn sm86_tf32_unlocked_vs_locked_and_int8_always_fullrate() {
        let tf32_locked = select_gemm_plan(&mk_prob(2048, 2048, 2048, 1, GCL_GEMM_DTYPE_TF32, 8, 6, 82, 0)).unwrap();
        let tf32_unlocked = select_gemm_plan(&mk_prob(2048, 2048, 2048, 1, GCL_GEMM_DTYPE_TF32, 8, 6, 82, 1)).unwrap();
        assert_eq!(tf32_locked.use_mma_fullrate, 0);
        assert_eq!(tf32_unlocked.use_mma_fullrate, 1);
        assert!(tf32_unlocked.expected_tflops_ratio_x100 >= 150);

        let int8 = select_gemm_plan(&mk_prob(2048, 2048, 2048, 1, GCL_GEMM_DTYPE_INT8, 8, 6, 82, 0)).unwrap();
        assert_eq!(int8.use_mma_fullrate, 1);
        assert_eq!(int8.expected_tflops_ratio_x100, 100);
    }
}
