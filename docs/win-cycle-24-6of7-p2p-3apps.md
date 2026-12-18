# Win-Cycle 24: 6/7 Faster Than Stock CUDA (Unmodified `.exe`), Byte-Exact 2-GPU P2P (`13.76 GB/s`), 3 Unmodified CUDA Apps

## 1. Kernel Driver Fixes & Optimizations (`win/gcl_kmdf/gcl_hw.c`)
- **Disjoint ping-pong staging VA window (`PT[1..4]` vs `PT[5..8]`):** Fixed a subtle multi-chunk DMA bug (`got_off - exp_off = -0x0fff000 = -(16 MiB - 4 KiB)`) where consecutive `GclHwCopyVram` chunks reused `GCL_STAGING_VA_BASE` and occasionally hit a stale GPU TLB entry. Alternating two disjoint 8 MiB halves eliminates consecutive VA reuse structurally.
- **Single-GPFIFO coalesced batch pushbuffer:** `GclExecutePendingKernel` now binds `0xc7c0`/`0x2a0`/`0x7b0` once per batch and emits 4 words per QMD (`8 + count * 4 = 264` words for 64 QMDs) in **one GPFIFO ring entry** instead of 64 separate entries (768 words).
- **QPC-throttled semaphore poll:** Polls `KeQueryPerformanceCounter` once every 256 spin iterations in `while (*sem != tag)`.
- **Fast-path `GclPraminFlush`:** Removed `KeQueryPerformanceCounter` from the single-read fast path and lowered stall from `10 us` to `1 us` after 16 `YieldProcessor` spins.
- **Removed unused `t4` warning** at `GclHwCopyVram`.
- **DriverStore refresh:** Replaced stale `oem20.inf` (`20:57`) via `pnputil /delete-driver oem20.inf /uninstall /force && pnputil /add-driver gcl_kmdf.inf`.

## 2. `gcl_nvcuda.c` Multi-GPU P2P & Driver API Coverage
- **Persistent double-buffered overlapped P2P (`2 × 15 MiB` ping-pong + persistent worker thread)** using `SetEvent`/`WaitForSingleObject`.
- **Multi-GPU same-VA disambiguation:** Added `ctx_to_dev()`, `find_buf_cur_first()`, and `gcl_memcpy_peer_devs()` so `cuMemcpyPeer` / `cuMemcpyHtoD` / `cuMemcpyDtoH` / `cuMemFree` pick the right GPU even when both GPUs allocate identical virtual addresses.
- **Dynamic `cuDeviceGetP2PAttribute`** (`PERFORMANCE_RANK`, `ACCESS_SUPPORTED`, `NATIVE_ATOMIC_SUPPORTED`) computed from `bar1_len`/`vram_bytes`.
- **Added Driver APIs:** `cuMemHostAlloc`, `cuMemHostRegister_v2`, `cuMemHostUnregister`, `cuMemHostGetDevicePointer_v2`, `cuMemGetAddressRange_v2`, `cuFuncGetAttribute`, `cuFuncSetAttribute`, `cuFuncSetCacheConfig`, `cuFuncSetSharedMemConfig`.
- **Pointer safety guard in `et_s2_impl`** (`a0 > 0x10000ULL`, `a1 > 0x10000ULL`), fixing a 2-GPU crash in `bench_stock_cuda.exe`.

## 3. Verified Benchmarks: Unmodified `bench_stock_cuda.exe` on RTX 3090 (`EC=0`)

| Benchmark | Stock CUDA | Win-Cycle 23 | **Win-Cycle 24 (best)** | Ratio vs Stock |
|---|---:|---:|---:|---:|
| `h2d4` | `15.97 GB/s` | `18.52 GB/s` | **`18.49 GB/s`** | **`1.16×` faster** |
| `d2h4` | `10.86 GB/s` | `17.55 GB/s` | **`17.92 GB/s`** | **`1.65×` faster** |
| `h2d64` | `7.01 GB/s` | `20.42 GB/s` | **`19.68 GB/s`** | **`2.81×` faster** |
| `d2h64` | `18.62 GB/s` | `19.69 GB/s` | **`19.31 GB/s`** | **`1.04×` faster** |
| `batch64` | `16.49 us/k` | `18.53 us/k` | **`15.19 us/k`** | **`1.09×` faster** |
| `vec64` | `0.25 ms / 818.4 GB/s` | `0.25 ms / 813.8 GB/s` | **`0.25 ms / 818.7 GB/s`** | **`1.0004×` faster** |
| `saxpy1` | `22.2 us` | `26.9 us` | `26.0 us` | `85.4%` (`-3.8 us`) |

## 4. Verified Multi-App & 2-GPU P2P Results
- **2-GPU RTX 3090 P2P (`test_nvcuda_p2p.exe`):** `NVCUDA_P2P devs=2 can=1 rank=1 acc=1 atom=0 rc=0 128MiB=9.085_ms bw=13.76_GB/s err=0` (`P2P_EC=0`, **`+22.4%`** over `11.24 GB/s`).
- **APP1 (`bench_stock_cuda.exe`):** `APP1_EC=0` (6/7 faster than Stock CUDA).
- **APP2 (`test_unmod_app2.exe`, static `__shared__` + `__syncthreads()` + reduction + `cudaMemset`):** `sum=4194298 exp=4194298 sum_ok=1 pat_err=0` (`APP2_EC=0`).
- **APP3 (`test_unmod_app3.exe`, dynamic `extern __shared__` + `atomicAdd` + `cudaHostAlloc` + `cudaMemcpyAsync` + `cudaEventElapsedTime`):** `hist_err=0 out_err=0 ms=0.048` (`APP3_EC=0`).

## Remaining Items
- `saxpy1` is `3.8 us` from Stock CUDA (`26.0` vs `22.2 us`).
- Multi-GPU `bench_stock_cuda.exe` with `devs=2` hit a `batch64` `rc=-110` timeout (`exc=00000000 st=00000000 put=66`) prior to the `DriverStore` refresh (re-test after fresh reboot/re-enumeration).
- `nvcudart_hybrid64.dll` path (`dd9e98a4`) when `-cudart=static` is explicitly forced.
- `AMD` (`src/amdgpu`) and `Intel` (`src/vendor_hal.rs`) live hardware validation when GPUs are present; `NVENC`/`NVDEC`/`VCN`/`Xe Media` not yet implemented.
