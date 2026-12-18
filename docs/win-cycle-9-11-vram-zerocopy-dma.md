# Win-Cycles 9–11: Real GDDR6X VRAM, Zero-Copy MDL GPU DMA & TLB Fix

Date: 2026-12-18  
Hardware: Secondary `NVIDIA GeForce RTX 3090` (`PCI\VEN_10DE&DEV_2204&SUBSYS_87B51043&REV_A1`, `0000:21:00.0`) on `win-epyc` (`Windows 11`, `testsigning ON`, `WDK 10.0.28000.0`, `CUDA 12.8`).

## Major Changes

1. **Real GDDR6X VRAM Allocator + L2-Cached VID PTEs (Win-Cycle 9)**:
   - Added 64-bit `GCL_VRAM_SPAN` free-list allocator (`GclHwAllocVram` / `GclHwFreeVram`) with neighbor coalescing, dynamically bounded by `max(256 MiB, align_up_2MiB(GrPa + GrBytes + 64 MiB))` .. `align_down_2MiB(Hw->First) - 64 MiB` (works on any GPU/VRAM size without hardcoding 24 GiB).
   - Added `GclMakePteVid()` matching `kernel/nv_mmu.rs::pte` (`Aperture::Vram`, `Access::Atomic`, L2-cached, no `VOL`).
   - Added embedded vectorized SM86 copy kernel `gcl_copy_u4_k` (`gcl_copy_sass.h`, 512 B, 12 regs, 128-bit `uint4`).
2. **Kernel Code / CB2 Caching (Win-Cycle 10)**:
   - Skips redundant `32 KiB` zero + copy of `KernelCodeBuf` when launching the same kernel repeatedly.
   - Confirmed `StagingCpu` requires `VOL=1` (`GclMakePteSys`) for strict CPU/GPU coherence (clearing `VOL` caused `NVCC_EC=7`).
3. **Zero-Copy MDL GPU DMA + `GclTlbInvalidate` TRIGGER Bit Fix (Win-Cycle 11)**:
   - Profiling `GclHwCopyVram` showed the GPU copy kernel already ran at **`25.5 GB/s`**, while `RtlCopyMemory` on the CPU was **`3.8 GB/s` (86% of total time)**.
   - Replaced staging `RtlCopyMemory` with `IoAllocateMdl` + `MmProbeAndLockPages` mapped directly into `PT[1..8]` (`GCL_STAGING_VA_BASE`) -> `gcl_copy_u4_k` straight between user RAM and GDDR6X VRAM.
   - **Critical fix in `GclTlbInvalidate()`**: polling bit `0` (`ALL_VA`, stays `1`) spun all `100,000` PCIe MMIO reads (`~94 ms` per invalidate!). Switched to bit `31` (`0x80000000U`, self-clearing `TRIGGER`), cutting TLB invalidation from **`94,346 us` → `3 us` (31,448x faster!)**.

## Optimization Summary: GCL6-Win vs Stock CUDA (Windows, RTX 3090)

| Benchmark | Stock CUDA (Win) | GCL6-Win (C8 sysmem) | GCL6-Win (C9 VRAM) | GCL6-Win (C11 Zero-Copy) | vs Stock CUDA |
| --- | ---: | ---: | ---: | ---: | --- |
| H2D 4 MiB | 15.97 GB/s | 4.37 GB/s | 3.59 GB/s | **16.66 GB/s** | **1.04x faster** |
| D2H 4 MiB | 10.86 GB/s | 4.33 GB/s | 3.67 GB/s | **16.24 GB/s** | **1.50x faster** |
| H2D 64 MiB | 7.01 GB/s | 3.44 GB/s | 3.32 GB/s | **18.25 GB/s** | **2.60x faster** |
| D2H 64 MiB | 18.62 GB/s | 4.27 GB/s | 3.68 GB/s | **18.13 GB/s** | **97.4%** |
| `saxpy_k` 1-launch | 22.2 us | 365.7 us | **34.1 us** | 71.3 us | 1.54x–3.21x |
| `batch64` | 16.49 us/k | 337.68 us/k | **17.58 us/k** | **17.84 us/k** | **92–94%** |
| `vec64` (64 MiB) time | 0.25 ms | 5.13 ms | **0.25 ms** | **0.25 ms** | **1.00x (tied)** |
| `vec64` (64 MiB) BW | 818.4 GB/s | 39.2 GB/s | **793.6 GB/s** | **792.3 GB/s** | **96.8%** |

## Verification

- `test_kmdf.exe`: `WIN_KMDF_C1_PASS ... roundtrip=4MB_OK batch_seq=64` (`KMDF_EC=0`)
- `test_win_cuda.exe`: `WIN_CUDART_PASS ... vram_gb=24.0 h2d_stg=69.4 GB/s d2h_stg=69.9 GB/s batch64=0.029 us/k` (`CUDA_EC=0`)
- `test_win_nvcc.exe`: `WIN_C6_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' vram_gb=24.0 saxpy_err=0 large128mb_err=0 reuse=1 reduce_err=0` (`NVCC_EC=0`)
- `nvidia-smi -L` after restore: both RTX 3090s present.

## Remaining Work

1. Expand dynamic `VASpace` beyond `PDE1[2]` (`490 MiB` user VA) to map full multi-GiB GPU memory (`2 MiB` big PDE0 entries or multi-`PDE1` tables).
2. Trim single-launch `saxpy1` latency (`34–71 us` → `~22 us`) by removing the `WorkEvent`/`DoneEvent` thread bounce for single launches.
