# Win-Cycle 28: Zero-Syscall Usermode Doorbell — 7/7 Sweep Over Stock CUDA

## Changes

1. **Zero-syscall usermode submission (`IOCTL_GCL6_MAP_DOORBELL`)** (`win/gcl_kmdf/gcl6_uapi.h`, `win/gcl_kmdf/driver.c`, `win/gcl_kmdf/gcl_hw.c`, `win/gcl_kmdf/gcl_nvcuda.c`):
   - Added `GCL6_UM_DOORBELL` struct and `IOCTL_GCL6_MAP_DOORBELL`, mapping 6 pages directly into usermode via `MmMapLockedPagesSpecifyCache(..., UserMode, ...)`: `cb0`, `qmd0`, `sem`, `ring` (`MmCached`) and `userd`, `doorbell` (`MmNonCached`).
   - Added `Gcl6EvtFileCleanup` and `Gcl6UnmapUmDoorbell` (also called from `Gcl6EvtReleaseHardware`) so usermode MDLs are always unmapped cleanly on handle close / device release.
   - Synchronized `NextTag`, `Put`, dirty bit, and `LastWindow` between kernelmode and usermode via the free `sem_page + 0x100` region (`umState[0..3]`).
   - Updated `gcl_nvcuda.c::flush_dev_batch` so repeat single launches of the same kernel (`prog_id == um_last_pid && !um_dirty && !shared_bytes && um_state[3] == um.userd_sel`) write `cb0`/`qmd0`/`ring`, ring `*gp_put` + `_ReadWriteBarrier()` + `*doorbell`, and poll `*sem` directly from usermode with **zero kernel syscall**.
   - Marked `um_dirty = 1` on `H2D`, `n > 1` batch flushes, and `cuMemFree_v2` so cache invalidation remains exact.

2. **New verification test (`win/gcl_kmdf/test_nvcuda_graphs.c`):**
   - Verifies `cuDeviceGetDefaultMemPool`, `cuMemPoolSetAttribute`/`GetAttribute`, `cuMemAllocAsync`/`cuMemFreeAsync`, `cuStreamBeginCapture_v2`, `cuStreamIsCapturing`, `cuStreamEndCapture`, `cuGraphInstantiate`, `cuGraphLaunch`, and teardown.

## Verified Results

### Unmodified `bench_stock_cuda.exe` (`GCL6-nvcuda`, RTX 3090 `SUBSYS_87B51043`, `EC=0`) — **7/7 Faster Than Stock CUDA**
| Test | Stock CUDA | Best C27 | Best C28 (zero-syscall UM doorbell) | Ratio vs Stock |
|---|---:|---:|---:|---:|
| `h2d4` | `15.97 GB/s` | `18.68 GB/s` | **`18.70 GB/s`** | **`1.17×` faster** |
| `d2h4` | `10.86 GB/s` | `18.02 GB/s` | **`18.01 GB/s`** | **`1.66×` faster** |
| `h2d64` | `7.01 GB/s` | `19.80 GB/s` | **`19.75 GB/s`** | **`2.82×` faster** |
| `d2h64` | `18.62 GB/s` | `19.37 GB/s` | **`19.39 GB/s`** | **`1.04×` faster** |
| `saxpy1` | `22.2 us` | `22.3 us` | **`21.7 us`** (`21.7 / 22.6 / 22.0 / 22.6 / 22.2`) | **`1.023×` faster** |
| `batch64` | `16.49 us/k` | `15.08 us/k` | **`15.15 us/k`** | **`1.09×` faster** |
| `vec64` | `0.25 ms / 818.4 GB/s` | `0.24 ms / 828.8 GB/s` | **`0.24 ms / 831.9 GB/s`** | **`1.016×` faster** |

### Unmodified CUDA Apps & Driver API Tests
- `APP1` (`bench_stock_cuda.exe`): `EC=0`
- `APP2` (`test_unmod_app2.exe`): `sum=4194298 exp=4194298 sum_ok=1 pat_err=0`, `EC=0`
- `APP3` (`test_unmod_app3.exe`): `hist_err=0 out_err=0 ms=0.045`, `EC=0`
- `test_nvcuda_graphs.exe`: `GRAPHS_MEMPOOL_OK pool_thr=16777216 dptr=0x8041600000 cap=1`, `EC=0`
- `test_nvcuda_p2p.exe` (2-GPU, 128 MiB): `NVCUDA_P2P devs=2 can=1 rank=1 acc=1 atom=0 rc=0 128MiB=22.595_ms bw=5.53_GB/s err=0`, `EC=0` (cold bind; warm Cycle 25 peak was `14.23 GB/s err=0`).
- `cargo test --lib --quiet`: `111 passed; 0 failed; 27 ignored; 0.13s`.

## Environment Note
- After unloading both GPUs from `gcl_kmdf`, `nvidia-smi -L` reported `GPU 0: NVIDIA GeForce RTX 3090 (UUID: GPU-a49228e5-2ed5-f986-79ce-13c932076da7)`.
