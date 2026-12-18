# Win-Cycle 22: 64-Slot Async Batching & Function Caching in `gcl_nvcuda.c`

## Goal
Eliminate per-launch overhead on unmodified CUDA executables (`bench_stock_cuda.exe` via `gcl_run.exe` + `gcl_redirect.dll` + drop-in `nvcuda.dll`) by wiring `cuLaunchKernel` into the 64-slot async `IOCTL_GCL6_LAUNCH_BATCH` ring and caching kernel handles in `cuModuleGetFunction`.

## Changes in `win/gcl_kmdf/gcl_nvcuda.c`
1. **64-slot async kernel batching:**
   - Added per-device `batch[64]` and `nbatch` inside `gcl_drv_dev`.
   - `cuLaunchKernel` queues into `batch[]` and flushes at `GCL_MAX_BATCH` (configurable via `GCL6_BATCH_CAP` for A/B testing).
   - Added `flush_dev_batch()` (fast direct `IOCTL_GCL6_LAUNCH_EX` when `n == 1`, `IOCTL_GCL6_LAUNCH_BATCH` when `n > 1`) and `flush_all_batches()`, called on `cuCtxSynchronize`, `cuStreamSynchronize`, `cuStreamQuery`, `cuEventRecord`, `cuEventSynchronize`, `cuEventQuery`, `cuMemcpyHtoD_v2`, `cuMemcpyDtoH_v2`, `cuMemcpyDtoD_v2`, `cuMemFree_v2`, and `cuModuleUnload`.
   - Added `extra` parameter support (`CU_LAUNCH_PARAM_BUFFER_POINTER` / `SIZE`).
2. **Function handle cache (`g_fn_cache[128]`):**
   - Root cause of initial `batch64` `rc=-110` timeout (`exc=01000000 addr=80000000`): `cuModuleGetFunction` previously issued a fresh `GCL6_OP_LOAD` on every call (`prog_id = 39, 42, 45, ...`), overflowing driver program slots and preventing `driver.c` from coalescing identical `prog_id` runs.
   - Cached `(hmod, dev, name) -> gcl_drv_func *` in `cuModuleGetFunction` with unload/invalidation in `cuModuleUnload`.
3. **Hot-path cleanup:**
   - Cached `getenv("GCL6_NVCUDA_LOG")` in `nlog_enabled()`.
   - Zeroed `GCL6_LAUNCH_EX` cleanly and logged `GCL6_OP_HW_STATUS` on batch failure.

## Benchmark: Unmodified `bench_stock_cuda.exe` on RTX 3090 (`SUBSYS_87B51043`, `REDIR_EC=0`)

| Benchmark | Stock CUDA | Win-Cycle 21 (sync `nvcuda.dll`) | Win-Cycle 22 (batched + cached) | Speedup vs C21 | Ratio vs Stock |
|---|---:|---:|---:|---:|---:|
| `h2d4` | `15.97 GB/s` | `15.04 GB/s` | `13.54 GB/s` | `0.90x` | `84.8%` |
| `d2h4` | `10.86 GB/s` | `15.13 GB/s` | **`17.65 GB/s`** | **`1.17x`** | **`1.63x` faster** |
| `h2d64` | `7.01 GB/s` | `20.12 GB/s` | **`20.38 GB/s`** | **`1.01x`** | **`2.91x` faster** |
| `d2h64` | `18.62 GB/s` | `19.52 GB/s` | **`19.08 GB/s`** | `0.98x` | **`1.02x` faster** |
| `saxpy1` | `22.2 us` | `69.2 us` | **`26.5 us`** | **`2.61x` faster** | `83.8%` |
| `batch64` | `16.49 us/k` | `47.64 us/k` | **`18.38 us/k`** | **`2.59x` faster** | `89.7%` |
| `vec64` | `0.25 ms / 818.4 GB/s` | `0.31 ms / 654.7 GB/s` | **`0.25 ms / 809.5 GB/s`** | **`1.24x` faster** | **`98.9%`** |

## Second Unmodified CUDA App (`test_unmod_app2.cu`)
- Compiled with `nvcc -O3 -arch=sm_86 -cudart=static` (shared-memory reduction + pattern fill + `cudaMemset`).
- Passes on Stock CUDA: `APP2 dev='NVIDIA GeForce RTX 3090' sum=4194298 exp=4194298 sum_ok=1 pat_err=0`.
- On `GCL6-nvcuda`: discovered a new export-table UUID `dd9e98a4-f410-4844-99b0-e2aeb7b432b5` invoked before `cuInit` when `cudart_static` links a smaller binary subset calling `cudaSetDevice`/`cudaGetDeviceProperties` directly. Next target for Win-Cycle 23.
