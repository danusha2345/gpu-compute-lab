# Win-Cycle 21: Unmodified CUDA `.exe` on GCL6-Win (`nvcuda.dll` + `gcl_kmdf.sys`)

## Goal
Run the unmodified `bench_stock_cuda.exe` (compiled with official NVIDIA `nvcc` + `cudart_static.lib`, zero recompilation, zero modification to `C:\Windows\System32\nvcuda.dll`) end-to-end on our bare-metal GA102 kernel driver `gcl_kmdf.sys` via `gcl_run.exe` + `gcl_redirect.dll` + drop-in `nvcuda.dll`.

## Root Causes Found & Fixed in `gcl_nvcuda.c`
1. **Export-table interface version checks (`0x140011ECB..0x140011F16`):**
   - `a094798c-2e74-2e74-93f2-0800200c0a66` `slot=2` requires `*(uint64_t *)a1 >= 0x1E7` (set to `0x200`).
   - `slot=6` requires `*(uint64_t *)a1 >= 0x0E` (previously left `0`, causing `cudaErrorInsufficientDriver` `0x23`, `FreeLibrary(nvcuda.dll)`, and subsequent crash in destructor at `+0x3d91`). Set to `0x20`.
2. **CUDA 12.8 `cudart_static` handshake (`d4082055-bde6-704b-8d34-ba123c66e1f2`):**
   - Implemented RFC 1319 MD2 + HMAC-MD2 in `et_d408_s1` over `(driver_version=12080, req_version, pid, tid, g_et_6bd5, g_et_d408, et_d408_s1, seed)` and per-device `(uuid, pciDomainID, pciBusID, pciDeviceID)`.
   - Added `CU_DEVICE_ATTRIBUTE_PCI_BUS_ID` (`33`), `PCI_DEVICE_ID` (`34`), `PCI_DOMAIN_ID` (`50`) to `cuDeviceGetAttribute`.
   - Zero binary-specific offsets (works for unmodified CUDA 12.8 executables in general).
3. **`__fatBinC_Wrapper_t` unwrapping in `extract_cubin_from_fatbin`:**
   - Unwraps magic `0x466243b1` (`fb = *(const uint8_t *const *)(fb + 8)`) before checking `0xba55ed50` / LZ4 SM86 cubin extraction.
4. **Export-table separation & context-storage handle:**
   - Split tables into `g_et_6bd5` (for `6bd5fb6c` and `a094798c`, size header at slot `0`), `g_et_d408` (for `d4082055`), and `g_et_misc` (safe `et_s0` function pointer in slot `0` and `et_misc_s2` returning `CUDA_ERROR_NOT_FOUND` on lookup-only `a0 && !a1`).
   - Allocated fresh 4 KiB handle with initialized `CRITICAL_SECTION` at `+0x28` for `et_s2_impl` (`a0 && !a1 && a2 == g_et_6bd5`) and `g_et_s6_buf[4096]` for `et_s6_impl`.
5. **Diagnostics in `gcl_redirect.c`:**
   - Added optional VEH crash logger gated on `GCL6_NVCUDA_LOG`.

## Verification (RTX 3090 `SUBSYS_87B51043`, `0000:21:00.0`)
Clean unlogged run (`REDIR_EC=0`):
```
BENCH dev='NVIDIA GeForce RTX 3090 (GCL6-nvcuda)' h2d4=15.04_GB/s d2h4=15.13_GB/s h2d64=20.12_GB/s d2h64=19.52_GB/s saxpy1=69.2_us batch64=47.64_us/k vec64=0.31_ms vec64_bw=654.7_GB/s
```

| Benchmark | Stock CUDA | GCL6-nvcuda (unmodified `.exe`) | Ratio vs Stock |
|---|---:|---:|---:|
| `h2d4` | `15.97 GB/s` | `15.04 GB/s` | `94.2%` |
| `d2h4` | `10.86 GB/s` | `15.13 GB/s` | `1.39x` faster |
| `h2d64` | `7.01 GB/s` | `20.12 GB/s` | `2.87x` faster |
| `d2h64` | `18.62 GB/s` | `19.52 GB/s` | `1.05x` faster |
| `saxpy1` | `22.2 us` | `69.2 us` | `3.1x` slower |
| `batch64` | `16.49 us/k` | `47.64 us/k` | `2.9x` slower (sync `IOCTL_GCL6_LAUNCH_EX`; not yet using 64-slot `IOCTL_GCL6_LAUNCH_BATCH`) |
| `vec64` | `0.25 ms / 818.4 GB/s` | `0.31 ms / 654.7 GB/s` | `80.0%` |

NVIDIA driver restored and verified after run: 2x RTX 3090 in `nvidia-smi -L`.

## Next Optimization Target
- Wire `cuLaunchKernel` in `gcl_nvcuda.c` into the existing 64-slot async `IOCTL_GCL6_LAUNCH_BATCH` ring (flushing on `cuCtxSynchronize` / `cuStreamSynchronize` / `cuMemcpyDtoH` / `cuEventRecord`) so unmodified CUDA executables also get `~15.8 us/k` `batch64` (faster than Stock CUDA).
