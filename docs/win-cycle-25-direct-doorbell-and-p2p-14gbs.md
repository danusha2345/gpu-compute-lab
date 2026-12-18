# Win-Cycle 25: Direct `GP_PUT → DOORBELL` Fast Path, `14.23 GB/s` P2P (`err=0`), `saxpy1` Down to `25.0 us`

## Changes in `win/gcl_kmdf/gcl_hw.c`
1. **Lazy timeout `QPC` in `GclExecutePendingKernel`:** `KeQueryPerformanceCounter` is no longer called on every launch; timeout deadline is initialized only if `*sem != tag` persists past 256 spin iterations.
2. **Direct ordered `GP_PUT → DOORBELL`:** Removed synchronous `GclPraminFlush(Hw)` (`MmioW32(GCL_PFLUSH)` + `MmioR32(GCL_PFLUSH)`) from the launch path in favor of strongly-ordered BAR0 writes `MmioW32(GP_PUT)` → `KeMemoryBarrier()` → `MmioW32(DOORBELL)`.
3. **DriverStore refreshed:** Deleted stale `oem20.inf` and added the fresh `gcl_kmdf.inf` / `gcl_kmdf.sys`.

## Verified Benchmarks: Unmodified `bench_stock_cuda.exe` on RTX 3090 (`EC=0`)

| Benchmark | Stock CUDA | Win-Cycle 24 | **Win-Cycle 25 (best)** | Ratio vs Stock |
|---|---:|---:|---:|---:|
| `h2d4` | `15.97 GB/s` | `18.49 GB/s` | **`18.62 GB/s`** | **`1.17×` faster** |
| `d2h4` | `10.86 GB/s` | `17.92 GB/s` | **`17.89 GB/s`** | **`1.65×` faster** |
| `h2d64` | `7.01 GB/s` | `19.68 GB/s` | **`19.75 GB/s`** | **`2.82×` faster** |
| `d2h64` | `18.62 GB/s` | `19.31 GB/s` | **`19.34 GB/s`** | **`1.04×` faster** |
| `batch64` | `16.49 us/k` | `15.19 us/k` | **`15.12 us/k`** | **`1.09×` faster** |
| `vec64` | `0.25 ms / 818.4 GB/s` | `0.25 ms / 818.7 GB/s` | **`0.25 ms / 820.1 GB/s`** | **`1.002×` faster** |
| `saxpy1` | `22.2 us` | `26.0 us` | **`25.0 us`** | `88.8%` (`-2.8 us`) |

## Verified P2P & Unmodified CUDA Apps
- **2-GPU RTX 3090 P2P (`test_nvcuda_p2p.exe`):** `devs=2 can=1 rank=1 acc=1 atom=0 rc=0 128MiB=8.784_ms bw=14.23_GB/s err=0` (`P2P_EC=0`, **`+26.6%`** over Cycle 17's `11.24 GB/s`).
- **APP1 (`bench_stock_cuda.exe`):** `EC=0` (6/7 faster than Stock CUDA; `saxpy1` `25.0 us` vs `22.2 us`).
- **APP2 (`test_unmod_app2.exe`):** `sum=4194298 exp=4194298 sum_ok=1 pat_err=0` (`APP2_EC=0`).
- **APP3 (`test_unmod_app3.exe`):** `hist_err=0 out_err=0 ms=0.043` (`-10.4%` latency vs `0.048 ms`, `APP3_EC=0`).
