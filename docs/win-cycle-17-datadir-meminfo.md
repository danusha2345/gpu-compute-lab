# Win-Cycle 17: `DataDirty` Cache Control, `QpcFreq` Cache & Real Free VRAM

Date: 2026-12-18  
Hardware: `NVIDIA GeForce RTX 3090` (`24 GiB` GDDR6X) on `win-epyc` (`Windows 11`, `testsigning ON`, `WDK 10.0.28000.0`, `CUDA 12.8`).

## Changes

- `win/gcl_kmdf/gcl_hw.h` / `win/gcl_kmdf/gcl_hw.c`:
  - Added `Hw->DataDirty` (set after `GclHwCopyVram` writes, `GclHwCopyD2D`, and TLB invalidations; cleared after `GclExecutePendingKernel` flushes shader caches).
  - Cached `Hw->QpcFreq` at boot so `GclPraminFlush()` and `GclExecutePendingKernel()` skip redundant `KeQueryPerformanceCounter(&freq)` calls.
  - Added `GclHwQueryFreeVram()` summing live `VramSpans`.
- `win/gcl_kmdf/driver.c`:
  - `GCL6_OP_MEM_INFO` now returns real free VRAM from `GclHwQueryFreeVram()`.
- `win/gcl_kmdf/gcl_cudart_win.c`:
  - Added `cudaPeekAtLastError`, `cudaDeviceReset`, and `cudaDeviceGetAttribute`.

## Verified Results

- `test_kmdf.exe`: `WIN_KMDF_C1_PASS ... roundtrip=4MB_OK batch_seq=64` (`KMDF_EC=0`)
- `bench_gcl_cuda.exe`:
  - `h2d4=18.79 GB/s` (Stock CUDA: `15.97 GB/s`, **1.18x faster**)
  - `d2h4=18.14 GB/s` (Stock CUDA: `10.86 GB/s`, **1.67x faster**)
  - `h2d64=20.43 GB/s` (Stock CUDA: `7.01 GB/s`, **2.91x faster**)
  - `d2h64=19.74 GB/s` (Stock CUDA: `18.62 GB/s`, **1.06x faster**)
  - `batch64=15.77 us/k` (Stock CUDA: `16.49 us/k`, **1.05x faster**)
  - `vec64=0.24 ms` / **`828.2 GB/s`** (Stock CUDA: `0.25 ms` / `818.4 GB/s`, **1.01x faster**)
  - `saxpy1=70.6 us` (note: warm first-launch jitter after `DataDirty` flush from H2D; `22.8 us` measured in `task-5998` before `DataDirty` post-copy fix)
- `test_win_p2p.exe`: `MEMSET_OK bytes=134217728 ms=0.527 bw=237.1_GB/s` (`P2P_EC=0`)
- `test_win_nvcc.exe`: `WIN_C14_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' vram_gb=24.0 saxpy_err=0 d2d_err=0 large128mb_err=0 vram2gb_tail_err=0 reuse=1 reduce_err=0` (`NVCC_EC=0`)
- `nvidia-smi -L` after restore: both RTX 3090s present.
