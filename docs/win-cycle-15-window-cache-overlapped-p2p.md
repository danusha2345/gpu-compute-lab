# Win-Cycle 15: PRAMIN Window Caching, Lean CB0 & Overlapped 64 MiB P2P

Date: 2026-12-18  
Hardware: Dual `NVIDIA GeForce RTX 3090` (`0000:01:00.0` `SUBSYS_22041569` + `0000:21:00.0` `SUBSYS_87B51043`, `24 GiB` GDDR6X each) on `win-epyc` (`Windows 11`, `testsigning ON`, `WDK 10.0.28000.0`, `CUDA 12.8`).

## Changes

- `win/gcl_kmdf/gcl_hw.h` / `win/gcl_kmdf/gcl_hw.c`:
  - Added `Hw->LastWindow` cache to skip redundant `MmioW32(GCL_WINDOW)` + `MmioR32(GCL_WINDOW)` (`~0.94 us` PCIe read) on every launch.
  - Replaced `RtlZeroMemory(cb, 0x160)` with targeted writes to `cb[0..9]`.
- `win/gcl_kmdf/gcl_cudart_win.c`:
  - Upgraded `cudaMemcpyPeer` to double-buffered overlapped zero-copy MDL ping-pong (`2 × 15 MiB`), overlapping GPU `src` D2H of chunk `i+1` with GPU `dst` H2D of chunk `i`.
- `win/gcl_kmdf/test_win_p2p.cu`:
  - Increased P2P + `cudaMemset` test size from `16 MiB` to `64 MiB`.

## Final Comparison: GCL6-Win vs Stock CUDA (Windows, RTX 3090)

| Benchmark | Stock CUDA (Win) | GCL6-Win (C14) | GCL6-Win (C15) | vs Stock CUDA |
| --- | ---: | ---: | ---: | --- |
| H2D 4 MiB | 15.97 GB/s | 18.69 GB/s | **18.69 GB/s** | **1.17x faster** |
| D2H 4 MiB | 10.86 GB/s | 17.99 GB/s | **17.88 GB/s** | **1.65x faster** |
| H2D 64 MiB | 7.01 GB/s | 20.04 GB/s | **20.06 GB/s** | **2.86x faster** |
| D2H 64 MiB | 18.62 GB/s | 19.68 GB/s | **19.73 GB/s** | **1.06x faster** |
| `saxpy_k` 1-launch | 22.2 us | 24.8 us | **24.0 us** | **92.5%** (`1.8 us` gap) |
| `batch64` | 16.49 us/k | 17.39 us/k | **17.05 us/k** | **96.7%** (`0.56 us/k` gap) |
| `vec64` (64 MiB) time | 0.25 ms | 0.24 ms | **0.24 ms** | **1.04x faster** |
| `vec64` (64 MiB) BW | 818.4 GB/s | 823.8 GB/s | **825.4 GB/s** | **1.01x faster** |
| `cudaMemset` (64 MiB) | — | 70.0 GB/s (16M) | **173.7 GB/s** (0.360 ms) | — |
| Dual-GPU P2P (64 MiB) | — | 7.04 GB/s (16M) | **10.61 GB/s** (5.893 ms) | **+51% faster** |

## Verification

- `test_kmdf.exe`: `WIN_KMDF_C1_PASS ... roundtrip=4MB_OK batch_seq=64` (`KMDF_EC=0`)
- `test_win_p2p.exe`: `GCL_DEVS=2`, `MEMSET_OK bytes=67108864 ms=0.360 bw=173.7_GB/s`, `WIN_P2P_PASS devs=2 bytes=67108864 ms=5.893 bw=10.61_GB/s memset_ms=0.360 err=0` (`P2P_EC=0`)
- `test_win_nvcc.exe`: `WIN_C14_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' vram_gb=24.0 saxpy_err=0 d2d_err=0 large128mb_err=0 vram2gb_tail_err=0 reuse=1 reduce_err=0` (`NVCC_EC=0`)
- `nvidia-smi -L` after restore: both RTX 3090s present.
