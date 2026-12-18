# Win-Cycle 6: Universal VRAM / Dynamic VASpace & Stock CUDA Comparison

Date: 2026-12-18  
Hardware: Secondary `NVIDIA GeForce RTX 3090` (`PCI\VEN_10DE&DEV_2204&SUBSYS_87B51043&REV_A1`, `0000:21:00.0`) on `win-epyc` (`Windows 11`, `testsigning ON`, `WDK 10.0.28000.0`, `CUDA 12.8`).

## Changes

- `win/gcl_kmdf/gcl_hw.h`:
  - Added dynamic `BoardId` (PCI `VID/DID`) and `VramBytes` (from GPU bounds register).
  - Expanded dynamic user VA space in `PDE1[2]` to `GCL_MAX_USER_PTS = 254` (`508 MiB`), `GCL_CODE_PAGES = 8` (`32 KiB`), added `KernelCb2Buf` (`CB2`), `GCL_VA_SPAN FreeSpans[1024]`, and `GclHwUnmapPages`.
- `win/gcl_kmdf/gcl_hw.c`:
  - Reads `VramBytes` dynamically from `gcl_ga102_bounds`; uses `BoardId` from PCI config.
  - **Fixed critical TLB invalidation bug**: `GclTlbInvalidate()` previously called `gcl_gr_tlb_plan(Hw->ImageBuf.Pa, Hw->ImageBuf.Bytes, plan)`, which silently returned `-22` because `GCL_GR_IMAGE` is `14 * PAGE` while `kernel/ce_tlb.rs` requires `43 * PAGE`. Replaced with direct GA102 VFN invalidation words matching `ce_tlb.rs::sys_invalidate`.
  - **Fixed IRQL bug**: `GclHwMapPages()` now allocates missing `UserPts` via `WdfCommonBufferCreate` at `PASSIVE_LEVEL` outside `ExAcquireFastMutex(&Hw->SubmitLock)`.
  - Added `GclHwUnmapPages()` with PTE zeroing, TLB invalidation, and neighbor coalescing in `FreeSpans`.
  - Added `32 KiB` kernel code buffer, `CB2` (`.nv.constant2`) support (`qmd[36..37]`), `shared_bytes` (`qmd[17]`, `qmd[20]`), and `BARRIER_COUNT` (`qmd[23]`, `MW(767:763)`).
- `win/gcl_kmdf/driver.c`:
  - Reads PCI `VID/DID` into `ext->Hw.BoardId`; returns dynamic `VramBytes` in `GCL6_OP_MEM_INFO`.
  - Replaced single `<= 16 MiB` buffer with chunked `2 MiB` `WDFCOMMONBUFFER` backing (`GCL6_DMA_CHUNK_BYTES`), supporting `64 MiB+` allocations and multi-chunk H2D/D2H copies in `IOCTL_GCL6_VRAM_XFER`.
  - Calls `GclHwUnmapPages` on `GCL6_OP_FREE` and passes `CB2` to `GclHwSubmitKernel`.
- `win/gcl_kmdf/bench_win_cuda.cu` + `win/gcl_kmdf/build_bench.cmd`:
  - Added identical benchmark harness built against both Stock CUDA (`bench_stock_cuda.exe`) and `gcl_cudart.lib` (`bench_gcl_cuda.exe`).

## Verified Results

- `test_kmdf.exe`: `WIN_KMDF_C1_PASS bar0=16777216 xfer_pa=0x3041a00000 ring_pa=0x304c980000 boot0=0xb72000a1 roundtrip=4MB_OK batch_seq=64` (`KMDF_EC=0`)
- `test_win_cuda.exe`: `WIN_CUDART_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' sm=8.6 vram_gb=24.0 h2d_stg=3.9 GB/s d2h_stg=4.3 GB/s batch64=0.029 us/k` (`CUDA_EC=0`)
- `test_win_nvcc.cu`:
  - `saxpy_k` (`4 MiB + 4 MiB`): **PASS** (`max_err=0`)
  - `cudaFree` + free-list VA reuse: **PASS**
  - `128 MiB` `vec_scale_add_k` (`64 MiB + 64 MiB`, `block=512`, `grid=32768`, lazy `UserPts` allocation): **PASS**
  - `reduce_sum_k` (`__shared__ float sdata[256]`, `BAR.SYNC.DEFER_BLOCKING 0x0`): **FAIL** (`REDUCE_SYNC_FAIL`, `NVCC_EC=12`, `rc=-110`, `put=71`, `GP_GET=71`, `sem=0`; verified `qmd[17]=0x34080400`, `qmd[20]=0x00041001`, `l->shared_bytes=1024`).
- `nvidia-smi -L` after restore: both RTX 3090s present.

## GCL6-Win vs Stock CUDA (Windows, RTX 3090)

| Benchmark | Stock CUDA (Win) | GCL6-Win | Ratio (Stock / GCL6) | Primary Bottleneck |
| --- | ---: | ---: | ---: | --- |
| H2D 4 MiB | 15.97 GB/s | 4.33 GB/s | 3.69x | Buffered `IOCTL_GCL6_VRAM_XFER` + CPU `memcpy` |
| D2H 4 MiB | 10.86 GB/s | 4.35 GB/s | 2.50x | Buffered `IOCTL_GCL6_VRAM_XFER` + CPU `memcpy` |
| H2D 64 MiB | 7.01 GB/s | 3.33 GB/s | 2.11x | Multi-chunk CPU `memcpy` instead of CE DMA |
| D2H 64 MiB | 18.62 GB/s | 4.24 GB/s | 4.39x | Multi-chunk CPU `memcpy` instead of CE DMA |
| `saxpy_k` 1-launch latency | 22.2 us | 351.4 us | 15.8x | Per-launch `WorkEvent`/`DoneEvent`/`PRAMIN`/`sem` wait |
| `batch64` latency | 16.49 us/k | 348.15 us/k | 21.1x | Synchronous doorbell + wait per kernel (no ring batching) |
| `vec64` (64 MiB) time | 0.25 ms | 5.13 ms | 20.5x | Buffers live in coherent sysmem over PCIe, not VRAM |
| `vec64` (64 MiB) bandwidth | 818.4 GB/s | 39.3 GB/s | 20.8x | PCIe Gen4 sysmem limit vs GDDR6X VRAM |

## Next Steps (Win-Cycle 7)

1. Fix `reduce_sum_k` (`__shared__` + `BAR.SYNC`) hang on GA102 (check `SM_CONFIG_SHARED_MEM_SIZE`, `SET_SHADER_SHARED_MEMORY_WINDOW`, and GR context shared/barrier init).
2. Add **real VRAM backing + Copy Engine DMA** (instead of `WdfCommonBuffer` sysmem) to lift `vec64` bandwidth from `39.3 GB/s` toward GDDR6X speed and H2D/D2H toward PCIe Gen4 speed.
3. Add **true async ring batching** in `GclHwSubmitKernel` (eliminate per-launch `WorkEvent`/`DoneEvent`/`PRAMIN` stall) to bring `batch64` from `348 us/k` down toward `<20 us/k`.
4. Expand dynamic VASpace beyond `PDE1[2]` (`508 MiB`) to support arbitrary multi-GiB GPU memory across cards.
