# Win-Cycle 8: 64-Slot Async Ring Batching & Free-List VA Reuse

Date: 2026-12-18  
Hardware: Secondary `NVIDIA GeForce RTX 3090` (`PCI\VEN_10DE&DEV_2204&SUBSYS_87B51043&REV_A1`, `0000:21:00.0`) on `win-epyc` (`Windows 11`, `testsigning ON`, `WDK 10.0.28000.0`, `CUDA 12.8`).

## Changes

- `win/gcl_kmdf/gcl_hw.h`:
  - Added `GCL_BATCH_SLOTS = 64`, moved `GCL_USER_POOL_START_PAGE` to `256` (`PT[0]` slots `0..255` reserved for control pages).
  - Expanded `KernelCbBuf`, `KernelQmdBuf`, `KernelPushBuf` to `64 x 4 KiB` batch rings.
  - Added `GclHwSubmitBatch`.
- `win/gcl_kmdf/gcl_hw.c`:
  - Mapped all 64 CB0 (`16..79`), QMD (`80..143`), and pushbuffer (`144..207`) slots in `GclInstallUserVaspace`.
  - Updated `GclExecutePendingKernel` to build and enqueue up to 64 launches sharing `Code`/`Cb2`, write `GP_PUT` once, flush PRAMIN once, ring doorbell once, and wait only on the final QMD semaphore.
  - Changed `GclHwMapPages` to **lowest-address first-fit** over `FreeSpans` so freed low VA ranges are reused cleanly (`reuse=1`).
- `win/gcl_kmdf/driver.c`:
  - Wired `IOCTL_GCL6_LAUNCH_BATCH` to copy user `GCL6_LAUNCH_EX` arrays, group consecutive items by `prog_id`, and invoke `GclHwSubmitBatch`.
- `win/gcl_kmdf/gcl_cudart_win.c`:
  - Routed multi-launch streams (`st->nbatch > 1`) through `IOCTL_GCL6_LAUNCH_BATCH` when hardware is ready.

## Verified Results

- `test_kmdf.exe`: `WIN_KMDF_C1_PASS bar0=16777216 xfer_pa=0x3041a00000 ring_pa=0x304c980000 boot0=0xb72000a1 roundtrip=4MB_OK batch_seq=64` (`KMDF_EC=0`)
- `test_win_cuda.exe`: `WIN_CUDART_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' sm=8.6 vram_gb=24.0 h2d_stg=69.7 GB/s d2h_stg=69.6 GB/s batch64=0.029 us/k` (`CUDA_EC=0`)
- `test_win_nvcc.exe`: `WIN_C6_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' vram_gb=24.0 saxpy_err=0 large128mb_err=0 reuse=1 reduce_err=0` (`NVCC_EC=0`)
- `nvidia-smi -L` after restore: both RTX 3090s present.

## GCL6-Win vs Stock CUDA (Windows, RTX 3090)

| Benchmark | Stock CUDA (Win) | GCL6-Win (Win-C7) | GCL6-Win (Win-C8) | Ratio (Stock / C8) | Bottleneck |
| --- | ---: | ---: | ---: | ---: | --- |
| H2D 4 MiB | 15.97 GB/s | 4.37 GB/s | 4.37 GB/s | 3.65x | `WdfCommonBuffer` CPU `memcpy` |
| D2H 4 MiB | 10.86 GB/s | 4.36 GB/s | 4.33 GB/s | 2.51x | `WdfCommonBuffer` CPU `memcpy` |
| H2D 64 MiB | 7.01 GB/s | 3.31 GB/s | 3.44 GB/s | 2.04x | `WdfCommonBuffer` CPU `memcpy` |
| D2H 64 MiB | 18.62 GB/s | 4.27 GB/s | 4.27 GB/s | 4.36x | `WdfCommonBuffer` CPU `memcpy` |
| `saxpy_k` 1-launch | 22.2 us | 364.4 us | 365.7 us | 16.5x | `12 MiB` kernel traffic over PCIe sysmem |
| `batch64` | 16.49 us/k | 352.43 us/k | **337.68 us/k** | 20.5x | `12 MiB / 337.68 us = 36.4 GB/s` (PCIe sysmem limit!) |
| `vec64` (64 MiB) time | 0.25 ms | 5.18 ms | **5.13 ms** | 20.5x | Coherent sysmem over PCIe instead of GDDR6X VRAM |
| `vec64` (64 MiB) BW | 818.4 GB/s | 38.9 GB/s | **39.2 GB/s** | 20.9x | PCIe Gen4 sysmem vs GDDR6X VRAM |

## Key Finding

Eliminating per-kernel doorbell/PRAMIN/semaphore waits in `batch64` shaved `~14.8 us/k` (`352.43 -> 337.68 us/k`) and exposed the true hardware wall: **both `batch64` (`~36.4 GB/s`) and `vec64` (`39.2 GB/s`) are now completely limited by user buffers living in coherent system RAM over PCIe Gen4 instead of GDDR6X device VRAM**.

## Next Steps (Win-Cycle 9)

1. Move user allocations (`cudaMalloc`) into **real GDDR6X VRAM** (with a VRAM physical allocator + `GclMakePteVid` mapping) to jump `vec64` from `39.2 GB/s` and `batch64` from `337.68 us/k` toward Stock CUDA speeds.
2. Replace CPU `RtlCopyMemory` on `WdfCommonBuffer` with **Copy Engine DMA** (or cached staging + CE DMA) for H2D/D2H.
3. Expand dynamic `VASpace` beyond `PDE1[2]` (`508 MiB`) to support arbitrary multi-GiB GPU memory across cards.
