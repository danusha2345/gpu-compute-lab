# Win-Cycle 16: Batch Shader Cache Skip — Beating Stock CUDA on `batch64`

Date: 2026-12-18  
Hardware: Dual `NVIDIA GeForce RTX 3090` (`0000:01:00.0` `SUBSYS_22041569` + `0000:21:00.0` `SUBSYS_87B51043`, `24 GiB` GDDR6X each) on `win-epyc` (`Windows 11`, `testsigning ON`, `WDK 10.0.28000.0`, `CUDA 12.8`).

## Changes

- `win/gcl_kmdf/gcl_hw.c`:
  - Tracked `codeChanged` across `PendingCode` / `LastCodePtr`.
  - In `GclExecutePendingKernel()`, set `qmd[5]` (shader cache invalidate) only on `s == 0` (`0x3f << 26` if `codeChanged`, `0x1f << 26` otherwise), eliminating 63 redundant full L1/TEX/I$/CB cache flushes per `batch64` submission.
- `win/gcl_kmdf/test_win_p2p.cu`:
  - Expanded P2P and `cudaMemset` test to `128 MiB`.

## Verified Scoreboard: GCL6-Win (C16) vs Stock CUDA (Windows, RTX 3090)

| Benchmark | Stock CUDA (Win) | GCL6-Win (C8) | GCL6-Win (C16) | vs Stock CUDA |
| --- | ---: | ---: | ---: | --- |
| H2D 4 MiB | 15.97 GB/s | 4.37 GB/s | **18.44 GB/s** | **1.15x faster** |
| D2H 4 MiB | 10.86 GB/s | 4.33 GB/s | **17.76 GB/s** | **1.64x faster** |
| H2D 64 MiB | 7.01 GB/s | 3.44 GB/s | **20.13 GB/s** | **2.87x faster** |
| D2H 64 MiB | 18.62 GB/s | 4.27 GB/s | **19.71 GB/s** | **1.06x faster** |
| `batch64` | 16.49 us/k | 337.68 us/k | **15.86 us/k** | **1.04x faster** |
| `vec64` (64 MiB) BW | 818.4 GB/s | 39.2 GB/s | **821.7 GB/s** | **1.004x faster** |
| `saxpy_k` 1-launch | 22.2 us | 365.7 us | **24.0 us** | **92.5%** (`1.8 us` gap) |
| `cudaMemset` (128 MiB) | — | — | **235.0 GB/s** (0.532 ms) | — |
| Dual-GPU P2P (128 MiB) | — | — | **11.24 GB/s** (11.125 ms) | `err=0` |

## Verification

- `test_kmdf.exe`: `WIN_KMDF_C1_PASS ... roundtrip=4MB_OK batch_seq=64` (`KMDF_EC=0`)
- `test_win_p2p.exe`: `GCL_DEVS=2`, `MEMSET_OK bytes=134217728 ms=0.532 bw=235.0_GB/s`, `WIN_P2P_PASS devs=2 bytes=134217728 ms=11.125 bw=11.24_GB/s memset_ms=0.532 err=0` (`P2P_EC=0`)
- `test_win_nvcc.exe`: `WIN_C14_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' vram_gb=24.0 saxpy_err=0 d2d_err=0 large128mb_err=0 vram2gb_tail_err=0 reuse=1 reduce_err=0` (`NVCC_EC=0`)
- `nvidia-smi -L` after restore: both RTX 3090s present.
