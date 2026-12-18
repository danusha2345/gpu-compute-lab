# Win-Cycle 14: 32 GiB Multi-PDE1 Dynamic VASpace & 2 GiB VRAM Verification

Date: 2026-12-18  
Hardware: Dual `NVIDIA GeForce RTX 3090` (`0000:01:00.0` `SUBSYS_22041569` + `0000:21:00.0` `SUBSYS_87B51043`, `24 GiB` GDDR6X each) on `win-epyc` (`Windows 11`, `testsigning ON`, `WDK 10.0.28000.0`, `CUDA 12.8`).

## Changes

- `win/gcl_kmdf/gcl_hw.h`:
  - Added `32 GiB` dynamic multi-`PDE1` virtual address space (`GCL_BIG_PDE1_START = 4`, `GCL_BIG_PDE1_COUNT = 64`, `GCL_BIG_VA_BASE = 0x80_8000_0000`, `GCL_BIG_MAX_PAGES = 32 GiB / 4 KiB`), with lazy `BigPde0[64]`, lazy `BigPts[64]`, and coalescing `BigVaSpans`.
- `win/gcl_kmdf/gcl_hw.c`:
  - Implemented `GclHwMapBigVram()` / `GclHwUnmapBigVram()` allocating `PDE0` and `PT` pages lazily at `PASSIVE_LEVEL`.
  - Routed allocations `> 16 MiB` (or overflowing `PDE1[2]`) into `PDE1[4..67]`, preserving `PDE1[2]` for control pages, zero-copy MDL DMA window, and small buffers.
  - Added cleanup of all `BigPts` / `BigPde0` in `GclHwStop()`.
- `win/gcl_kmdf/driver.c`:
  - Replaced the old `508 MiB` allocation cap with `ext->Hw.VramFreeLimit - ext->Hw.VramFreeBase` (dynamically detected free VRAM of the installed GPU).
- `win/gcl_kmdf/test_win_nvcc.cu`:
  - Added single `2 GiB` VRAM allocation test with `cudaMemset` and byte-for-byte verification of the final `4 KiB` page (`vram2gb_tail_err=0`).

## Verified Results (Both RTX 3090s)

- `test_kmdf.exe`: `WIN_KMDF_C1_PASS ... roundtrip=4MB_OK batch_seq=64` (`KMDF_EC=0`)
- `bench_gcl_cuda.exe`:
  - `h2d4=18.69 GB/s` (Stock CUDA: `15.97 GB/s`, **1.17x faster**)
  - `d2h4=17.99 GB/s` (Stock CUDA: `10.86 GB/s`, **1.66x faster**)
  - `h2d64=20.04 GB/s` (Stock CUDA: `7.01 GB/s`, **2.86x faster**)
  - `d2h64=19.68 GB/s` (Stock CUDA: `18.62 GB/s`, **1.06x faster**)
  - `saxpy1=24.8 us` (Stock CUDA: `22.2 us`, **89.5%**)
  - `batch64=17.39 us/k` (Stock CUDA: `16.49 us/k`, **94.8%**)
  - `vec64=0.24 ms` / `823.8 GB/s` (Stock CUDA: `0.25 ms` / `818.4 GB/s`, **1.01x faster**)
- `test_win_p2p.exe`: `GCL_DEVS=2`, `MEMSET_OK bytes=16777216 ms=0.223 bw=70.0_GB/s`, `WIN_P2P_PASS devs=2 bytes=16777216 ms=2.221 bw=7.04_GB/s memset_ms=0.223 err=0` (`P2P_EC=0`)
- `test_win_nvcc.exe`: `WIN_C14_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' vram_gb=24.0 saxpy_err=0 d2d_err=0 large128mb_err=0 vram2gb_tail_err=0 reuse=1 reduce_err=0` (`NVCC_EC=0`)
- `nvidia-smi -L` after restore: both RTX 3090s present.

## Universality Notes

- Zero hardcoded GPU IDs or VRAM sizes in the allocator: PCI `VID/DID` (`BoardId`), `VramBytes` (`gcl_ga102_bounds`), and usable VRAM range (`GrPa + GrBytes` .. `Hw->First`) are queried from hardware at boot.
- `32 GiB` dynamic `PDE1[4..67]` VASpace cleanly covers 4/8/12/16/24/32 GiB GPUs (and `GCL_BIG_PDE1_COUNT` can be raised up to `500` entries = `250 GiB` with zero structural changes).
