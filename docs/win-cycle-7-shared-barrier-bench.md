# Win-Cycle 7: `__shared__` + `BAR.SYNC` Fix & Verified Multi-Kernel Suite

Date: 2026-12-18  
Hardware: Secondary `NVIDIA GeForce RTX 3090` (`PCI\VEN_10DE&DEV_2204&SUBSYS_87B51043&REV_A1`, `0000:21:00.0`) on `win-epyc` (`Windows 11`, `testsigning ON`, `WDK 10.0.28000.0`, `CUDA 12.8`).

## Root Cause & Fixes

1. **`__shared__` memory hang on GA102 (`SM86`)** (`win/gcl_kmdf/gcl_hw.c`):
   - Isolation test `test_shared_iso.cu` showed `shared_only_k` (`__shared__ float sdata[256]`, zero barriers) hung on the very first launch (`put=1`).
   - Previously, `smemCfg = 1 + ((smemKib + 3) / 4)` produced `smemCfg = 2` (`4 KiB`) for `1024 B`, which is **invalid on SM86**.
   - Valid SM86 shared-memory carveouts are `{0, 8, 16, 32, 64, 100} KiB`, encoded in `QMDV03_00` as `1 + (KiB / 4) = {1, 3, 5, 9, 17, 26}`.
   - Rounding up to `{1, 3, 5, 9, 17, 26}` fixed `shared_only_k` immediately (`SHARED_ONLY_OK err=0`).
2. **`__syncthreads()` (`BAR.SYNC`) hang when `shared_bytes == 0`** (`win/gcl_kmdf/gcl_hw.c`):
   - After fixing `smemCfg`, `barrier_only_k` (`__syncthreads()` with `SHARED:0`) failed with `PGRAPH_EXCEPTION = 0x01000000` because `qmd[23]` set `BARRIER_COUNT = 0`.
   - Always setting `qmd[23] = (1U << 27)` (`BARRIER_COUNT = 1`) preserves maximum SM86 occupancy (16 CTAs/SM) while allowing `__syncthreads()` in all kernels.
3. **`cudaMemcpy` chunk size** (`win/gcl_kmdf/gcl_cudart_win.c`):
   - Raised per-IOCTL chunk cap from `4 MiB` to `64 MiB` (matching `driver.c`'s multi-chunk `2 MiB` DMA copy loop).
   - Identified that `bench_gcl_cuda.exe` H2D/D2H (`4.3 GB/s`) is capped by uncached/non-cached `WdfCommonBufferCreate` CPU copy speed, whereas cached `ExAllocatePool2` staging (`test_win_cuda.exe`) reached `69.6 GB/s` / `69.5 GB/s`.

## Verified Results

- `test_kmdf.exe`: `WIN_KMDF_C1_PASS bar0=16777216 xfer_pa=0x3041a00000 ring_pa=0x304c980000 boot0=0xb72000a1 roundtrip=4MB_OK batch_seq=64` (`KMDF_EC=0`)
- `test_win_cuda.exe`: `WIN_CUDART_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' sm=8.6 vram_gb=24.0 h2d_stg=69.6 GB/s d2h_stg=69.5 GB/s batch64=0.028 us/k` (`CUDA_EC=0`)
- `test_shared_iso.exe`: `SHARED_ONLY_OK err=0`, `BARRIER_ONLY_OK err=0`, `REDUCE_OK err=0` (`ISO_EC=0`)
- `test_win_nvcc.exe`: `WIN_C6_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' vram_gb=24.0 saxpy_err=0 large128mb_err=0 reuse=0 reduce_err=0` (`NVCC_EC=0`)
- `nvidia-smi -L` after restore: both RTX 3090s present.

## GCL6-Win vs Stock CUDA (Windows, RTX 3090)

| Benchmark | Stock CUDA (Win) | GCL6-Win (Win-C7) | Ratio (Stock / GCL6) | Primary Bottleneck |
| --- | ---: | ---: | ---: | --- |
| H2D 4 MiB | 15.97 GB/s | 4.37 GB/s | 3.65x | `WdfCommonBuffer` CPU `memcpy` instead of CE DMA |
| D2H 4 MiB | 10.86 GB/s | 4.36 GB/s | 2.49x | `WdfCommonBuffer` CPU `memcpy` instead of CE DMA |
| H2D 64 MiB | 7.01 GB/s | 3.31 GB/s | 2.12x | `WdfCommonBuffer` CPU `memcpy` instead of CE DMA |
| D2H 64 MiB | 18.62 GB/s | 4.27 GB/s | 4.36x | `WdfCommonBuffer` CPU `memcpy` instead of CE DMA |
| `saxpy_k` 1-launch | 22.2 us | 364.4 us | 16.4x | Per-launch `WorkEvent`/`DoneEvent`/`PRAMIN`/`sem` wait |
| `batch64` | 16.49 us/k | 352.43 us/k | 21.4x | Synchronous doorbell + wait per kernel (no ring batching) |
| `vec64` (64 MiB) time | 0.25 ms | 5.18 ms | 20.7x | Coherent sysmem over PCIe instead of GDDR6X VRAM |
| `vec64` (64 MiB) BW | 818.4 GB/s | 38.9 GB/s | 21.0x | PCIe Gen4 sysmem limit vs GDDR6X VRAM |

## Next Steps (Win-Cycle 8)

1. True **async ring batching** in `GclHwSubmitKernel` / `IOCTL_GCL6_LAUNCH_BATCH` (64-slot CB/QMD/push ring, single doorbell + single final semaphore wait on `cudaDeviceSynchronize()`).
2. **Real device VRAM backing + Copy Engine DMA** (replacing `WdfCommonBuffer` sysmem backing) to unlock GDDR6X bandwidth on `vec64` and PCIe Gen4 DMA on H2D/D2H.
3. Expand dynamic `VASpace` beyond `PDE1[2]` (`508 MiB`) to support arbitrary multi-GiB GPU memory.
4. Pick lowest `Start` span in `GclHwMapPages` so `free-list` reuses the lowest freed VA (`reuse=1`).
