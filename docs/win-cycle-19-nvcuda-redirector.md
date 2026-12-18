# Win-Cycle 19: Safe `nvcuda.dll` Redirector & Unmodified `bench_stock_cuda.exe` Probe

Date: 2026-12-18  
Hardware: `NVIDIA GeForce RTX 3090` (`0000:21:00.0`, `24 GiB` GDDR6X) on `win-epyc` (`Windows 11`, `testsigning ON`, `WDK 10.0.28000.0`, `CUDA 12.8`).

## Changes

- `win/gcl_kmdf/gcl_redirect.c` -> `gcl_redirect.dll`:
  - Minimal single-hook `LoadLibraryExW` redirector (`g_in_hook` thread-local guard) redirecting any `nvcuda.dll` load (including `LOAD_LIBRARY_SEARCH_SYSTEM32`) to `E:\gpu-compute-lab\win\gcl_kmdf\nvcuda.dll` without modifying `System32\nvcuda.dll`.
- `win/gcl_kmdf/gcl_run.c` -> `gcl_run.exe`:
  - Suspends target executable, injects `gcl_redirect.dll`, resumes process, and forwards exit code.
- `win/gcl_kmdf/build_redir.cmd`: builds `gcl_redirect.dll` + `gcl_run.exe`.
- `win/gcl_kmdf/gcl_nvcuda.c`:
  - Added `cuGetProcAddress`, `cuGetProcAddress_v2`, and `cuGetExportTable` to `g_syms[]` (CUDA 12 `cudart_static` looks up `cuGetProcAddress` through itself).

## Verified Probe Output (Unmodified `bench_stock_cuda.exe`)

- `[redir] nvcuda.dll -> GCL6 (00007FFEDEEA0000)`
- Resolved all core `cuGetProcAddress` symbols and executed **`[nvcuda] cuInit called`**.
- Captured the exact remaining missing symbols for CUDA 12.8 `cudart_static` (notably `cuGetExportTable`, `cuLibrary*`, `cuKernel*`, `cuMemHost*`, `cuPointerGetAttribute(s)`).
- `nvidia-smi -L` after restore: both RTX 3090s present.

## Next Step (Win-Cycle 20)

Implement the `cuGetExportTable` UUID stub/table + `cuLibrary*`/`cuKernel*` wrappers (forwarding to `cuModule*`/`cuLaunchKernel`) in `gcl_nvcuda.c` so unmodified `bench_stock_cuda.exe` completes end-to-end on `GCL6-nvcuda` with `REDIR_EC=0`.
