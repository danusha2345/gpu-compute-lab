# Win-Cycle 12: Direct Launch Fast-Path & GPU Device-to-Device Copy

Date: 2026-12-18  
Hardware: Secondary `NVIDIA GeForce RTX 3090` (`PCI\VEN_10DE&DEV_2204&SUBSYS_87B51043&REV_A1`, `0000:21:00.0`) on `win-epyc` (`Windows 11`, `testsigning ON`, `WDK 10.0.28000.0`, `CUDA 12.8`).

## Changes

- `win/gcl_kmdf/gcl_hw.c`:
  - **Direct caller-thread execution** in `GclHwSubmitBatch()`: executes `GclExecutePendingKernel(Hw)` directly under `SubmitLock`, removing the `WorkEvent`/`DoneEvent` thread context switches on every kernel launch and DMA copy.
  - Added **`GclHwCopyD2D()`** using embedded `gcl_copy_u4_k` directly between two GDDR6X VRAM pointers.
  - Removed the unused `16 MiB` `StagingCpu` `ExAllocatePool2` allocation (superseded by zero-copy MDL DMA).
- `win/gcl_kmdf/gcl_hw.h`: declared `GclHwCopyD2D`.
- `win/gcl_kmdf/driver.c`: wired `IOCTL_GCL6_VRAM_XFER` `is_write == 5` to `GclHwCopyD2D`.
- `win/gcl_kmdf/gcl_cudart_win.c`: wired `cudaMemcpyDeviceToDevice` (`bs && bd`) to `GclHwCopyD2D` instead of falling through to CPU `memcpy`.
- `win/gcl_kmdf/test_win_nvcc.cu`: added `4 MiB` GDDR6X D2D copy verification (`d2d_err=0`).

## Final Benchmark Table: GCL6-Win vs Stock CUDA (Windows, RTX 3090)

| Benchmark | Stock CUDA (Win) | GCL6-Win (C8 sysmem) | GCL6-Win (C12 final) | vs Stock CUDA |
| --- | ---: | ---: | ---: | --- |
| H2D 4 MiB | 15.97 GB/s | 4.37 GB/s | **18.18 GB/s** | **1.14x faster** |
| D2H 4 MiB | 10.86 GB/s | 4.33 GB/s | **17.73 GB/s** | **1.63x faster** |
| H2D 64 MiB | 7.01 GB/s | 3.44 GB/s | **19.84 GB/s** | **2.83x faster** |
| D2H 64 MiB | 18.62 GB/s | 4.27 GB/s | **19.69 GB/s** | **1.06x faster** |
| `saxpy_k` 1-launch | 22.2 us | 365.7 us | **24.0 us** | **92.5%** |
| `batch64` | 16.49 us/k | 337.68 us/k | **17.31 us/k** | **95.3%** |
| `vec64` (64 MiB) time | 0.25 ms | 5.13 ms | **0.24 ms** | **1.04x faster** |
| `vec64` (64 MiB) BW | 818.4 GB/s | 39.2 GB/s | **827.8 GB/s** | **1.01x faster** |

## Verification

- `test_kmdf.exe`: `WIN_KMDF_C1_PASS ... roundtrip=4MB_OK batch_seq=64` (`KMDF_EC=0`)
- `test_win_cuda.exe`: `WIN_CUDART_PASS ... vram_gb=24.0 h2d_stg=69.4 GB/s d2h_stg=69.6 GB/s batch64=0.029 us/k` (`CUDA_EC=0`)
- `test_win_nvcc.exe`: `WIN_C12_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' vram_gb=24.0 saxpy_err=0 d2d_err=0 large128mb_err=0 reuse=1 reduce_err=0` (`NVCC_EC=0`)
- `nvidia-smi -L` after restore: both RTX 3090s present.

## Remaining Functional Roadmap

1. Expand dynamic `VASpace` beyond `PDE1[2]` (`490 MiB` user VA) to map full multi-GiB GPU memory (`2 MiB` big PDE0 entries or multi-`PDE1` tables) on any card size.
2. Add CUDA streams/events async overlap (`cudaEventRecord`/`cudaEventElapsedTime`) and `cudaMemset`/`cudaMemsetAsync` via `gcl_copy_u4_k` fill variant.
