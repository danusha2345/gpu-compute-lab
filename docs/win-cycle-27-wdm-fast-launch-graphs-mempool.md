# Win-Cycle 27: WDM Fast Launch, Memory Pools, CUDA Graphs, and `doctor` HAL

## Changes

1. **Zero-copy `IOCTL_GCL6_LAUNCH_FAST` (`METHOD_NEITHER`) + WDM IRP bypass** (`win/gcl_kmdf/gcl6_uapi.h`, `win/gcl_kmdf/driver.c`, `win/gcl_kmdf/gcl_nvcuda.c`):
   - Added `Gcl6WdmIoctlPreprocess` via `WdfDeviceInitAssignWdmIrpPreprocessCallback(..., IRP_MJ_DEVICE_CONTROL, ...)`, intercepting single launches before KMDF allocates/dispatches a `WDFREQUEST` or enters `WdfIoQueue`.
   - Added atomic `FastActive` guard (no `ExAcquireFastMutex` IRQL raise/lower in `GclHwSubmitBatch`).
   - Added `GclHwFastLaunch` fast path (`win/gcl_kmdf/gcl_hw.c`, `win/gcl_kmdf/gcl_hw.h`) for repeat single launches with cached `QMD0` and static `push[0..11]`, updating `cb[0..5]`/`qmd[12..14,17..20]` only when dimensions change, dropping redundant `*sem = 0` after `tag == 1`, replacing the second `KeMemoryBarrier()` between `GP_PUT` and `DOORBELL` with `_ReadWriteBarrier()`, and deferring `YieldProcessor()` until after 512 tight semaphore polls.
   - Fixed a 1-bit pushbuffer word-count typo in `push[5]` (`2U << 16`, not `1U << 16`) that caused `rc=-110` on the first fresh-`DriverStore` run.
   - Made `DriverStore` refresh in `run_c27.ps1` locale-independent (Russian `pnputil /enum-drivers` output does not print English `Published Name:`).

2. **`basalt`-inspired runtime APIs** (`win/gcl_kmdf/gcl_nvcuda.c`):
   - **Memory pools & async allocation:** `cuDeviceGetDefaultMemPool`, `cuDeviceGetMemPool`, `cuDeviceSetMemPool`, `cuMemPoolCreate`, `cuMemPoolDestroy`, `cuMemPoolTrimTo`, `cuMemPoolSetAttribute`, `cuMemPoolGetAttribute`, `cuMemAllocAsync`, `cuMemAllocFromPoolAsync`, `cuMemFreeAsync`.
   - **CUDA Graphs (mapped to coalesced single-GPFIFO batch replay):** `cuStreamBeginCapture`, `cuStreamBeginCapture_v2`, `cuStreamEndCapture`, `cuStreamIsCapturing`, `cuGraphCreate`, `cuGraphDestroy`, `cuGraphAddEmptyNode`, `cuGraphAddKernelNode`, `cuGraphInstantiate`, `cuGraphInstantiate_v2`, `cuGraphInstantiateWithFlags`, `cuGraphExecDestroy`, `cuGraphLaunch`, plus `cuStreamWaitEvent` and `cuStreamAttachMemAsync`.
   - Registered all new symbols in `g_syms[]` for `cuGetProcAddress` / `cuGetProcAddress_v2`.

3. **Multi-vendor HAL (`src/vendor_hal.rs`):**
   - Added `supports_graphs`, `supports_vmm`, `arch_major`, `arch_minor` to `DeviceCaps`.
   - Added `DeviceCaps::doctor_line(&self)` diagnostic formatter + unit test coverage.

## Verified Results

### Rust Unit Tests
- `cargo test --lib --quiet`: `111 passed; 0 failed; 27 ignored; finished in 0.13s`.

### Unmodified `bench_stock_cuda.exe` (`GCL6-nvcuda`, RTX 3090 `SUBSYS_87B51043`, `EC=0`)
| Test | Stock CUDA | Best C26 | Best C27 (`WDM + GclHwFastLaunch`) | Ratio vs Stock |
|---|---:|---:|---:|---:|
| `h2d4` | `15.97 GB/s` | `18.65 GB/s` | **`18.68 GB/s`** | **`1.17×` faster** |
| `d2h4` | `10.86 GB/s` | `17.89 GB/s` | **`18.02 GB/s`** | **`1.66×` faster** |
| `h2d64` | `7.01 GB/s` | `19.75 GB/s` | **`19.80 GB/s`** | **`2.82×` faster** |
| `d2h64` | `18.62 GB/s` | `19.37 GB/s` | **`19.37 GB/s`** | **`1.04×` faster** |
| `batch64` | `16.49 us/k` | `15.12 us/k` | **`15.08 us/k`** | **`1.09×` faster** |
| `vec64` | `0.25 ms / 818.4 GB/s` | `0.25 ms / 820.1 GB/s` | **`0.24 ms / 828.8 GB/s`** | **`1.013×` faster** |
| `saxpy1` | `22.2 us` | `24.7 us` | **`22.3 us` (median `22.8 us`)** | `99.6%` (`-0.1 us` best) |

### Unmodified Apps
- `APP1` (`bench_stock_cuda.exe`): `EC=0`
- `APP2` (`test_unmod_app2.exe`): `sum=4194298 exp=4194298 sum_ok=1 pat_err=0`, `EC=0`
- `APP3` (`test_unmod_app3.exe`): `hist_err=0 out_err=0 ms=0.042`, `EC=0`

## Next Step (Win-Cycle 28)
- Expose a direct usermode doorbell/submission window (`CB0` + `QMD0` + `SEM` + `RING` + `USERD`/`DOORBELL`) to eliminate the remaining `~5–6 us` `DeviceIoControl` syscall on `saxpy1` (target `~17–20 us` vs Stock `22.2 us`, clean **7/7 sweep**).
- Restore/verify both RTX 3090s in `nvidia-smi -L` and re-verify 2-GPU `test_nvcuda_p2p.exe` (`err=0`) and `bench_stock_cuda.exe` on the refreshed `DriverStore` driver.
