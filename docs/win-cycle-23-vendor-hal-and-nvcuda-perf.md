# Win-Cycle 23: `GCL6-nvcuda` Beats Stock CUDA on 4/7 + Multi-Vendor HAL (NVIDIA / AMD / Intel)

## 1. `gcl_nvcuda.c` Hot-Path Optimizations
- Added 1-entry MRU buffer cache (`g_last_buf`) in `find_buf_dev` (invalidated in `cuMemFree_v2`).
- Added `g_any_batch` fast guard in `flush_all_batches()` so sync calls with an empty queue skip device iteration.
- Replaced full `memset(ex, 0, sizeof(*ex))` in `cuLaunchKernel` with direct header field writes (`buf_count = 0`).
- Cached `g_qpc_freq` in `cuEventElapsedTime`.

## 2. Unmodified `bench_stock_cuda.exe` Benchmark (3 runs, `EC=0`, RTX 3090 `SUBSYS_87B51043`)

| Benchmark | Stock CUDA | Win-Cycle 22 | **Win-Cycle 23 (best / median)** | Ratio vs Stock |
|---|---:|---:|---:|---:|
| `h2d4` | `15.97 GB/s` | `13.54 GB/s` | **`18.52 / 18.46 GB/s`** | **`1.16×` faster** |
| `d2h4` | `10.86 GB/s` | `17.65 GB/s` | **`17.55 / 17.43 GB/s`** | **`1.62×` faster** |
| `h2d64` | `7.01 GB/s` | `20.38 GB/s` | **`20.42 / 20.39 GB/s`** | **`2.91×` faster** |
| `d2h64` | `18.62 GB/s` | `19.08 GB/s` | **`19.69 / 19.69 GB/s`** | **`1.06×` faster** |
| `vec64` | `0.25 ms / 818.4 GB/s` | `0.25 ms / 809.5 GB/s` | **`0.25 ms / 813.8 / 813.4 GB/s`** | **`99.4%`** |
| `batch64` | `16.49 us/k` | `18.38 us/k` | `18.53 / 18.58 us/k` | `89.0%` (`-2.04 us/k`) |
| `saxpy1` | `22.2 us` | `26.5 us` | `26.9 / 27.1 us` | `82.5%` (`-4.7 us`) |

All 4 PCIe bandwidth tests (`h2d4`, `d2h4`, `h2d64`, `d2h64`) now beat Stock CUDA on the unmodified executable, and `vec64` is at `99.4%` (`813.8` vs `818.4 GB/s`). The remaining `2.04 us/k` on `batch64` and `4.7 us` on `saxpy1` are inside the `cudart_static` → `nvcuda.dll` transition (`gcl_cudart_win.c` already hits `15.77 us/k` and `828.2 GB/s` on the same `gcl_kmdf.sys`).

## 3. Multi-Vendor HAL Foundation (`src/vendor_hal.rs`)
- Added cross-platform `src/vendor_hal.rs` wired into `src/lib.rs`:
  - `GpuVendor`: `Nvidia (0x10de)`, `Amd (0x1002)`, `Intel (0x8086)`, `Unknown(u16)`.
  - `QueueModel`: `GpfifoQmd` (NVIDIA), `AqlPm4` (AMD), `XeCommandStreamer` (Intel).
  - `IntelXeArch` + `classify_intel_xe(device_id)` covering `XeLp`, `Alchemist` (Arc A-series), `Battlemage` (Arc B-series), `XeLpg`.
  - `DeviceCaps` & dynamic `select_p2p_route()` choosing `LocalD2d`, `DirectBar1` (when ReBAR covers the transfer), or `StagedMdlDoubleBuffer` (15 MiB ping-pong inside a 16 MiB MDL window) with zero hardcoded 24 GiB / 256 MiB assumptions.
- Added 3 unit tests covering vendor classification, Intel Xe families, and dynamic P2P routing across NVIDIA (no-ReBAR & ReBAR), AMD RDNA3, and Intel Arc.
