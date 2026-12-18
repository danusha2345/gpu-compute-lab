# Win-Cycle 18: Drop-In Windows CUDA Driver API (`nvcuda.dll`)

Date: 2026-12-18  
Hardware: `NVIDIA GeForce RTX 3090` (`0000:21:00.0`, `24 GiB` GDDR6X) on `win-epyc` (`Windows 11`, `testsigning ON`, `WDK 10.0.28000.0`, `CUDA 12.8`).

## Changes

- `win/gcl_kmdf/gcl_nvcuda.c` -> `nvcuda.dll`:
  - Direct CUDA 12.8 Driver API implementation backed by `gcl_kmdf.sys` IOCTLs (no dependency on `gcl_cudart.dll`).
  - Exports: `cuInit`, `cuDriverGetVersion` (`12080`), `cuDevice*` (count, get, name, totalMem, computeCapability, attributes, PCI bus ID, UUID), `cuDevicePrimaryCtx*`, `cuCtx*`, `cuMem*` (alloc, free, real `cuMemGetInfo_v2`, H2D/D2H/D2D/Peer/Async, `cuMemsetD8*`, host alloc/free), `cuModuleLoadData`/`Ex`/`FatBinary`/`Unload`, `cuModuleGetFunction` (ELF64 + LZ4 fatbin + `.nv.shared` + `.nv.constant2` + `.nv.info`), `cuLaunchKernel`, `cuStream*`, `cuEvent*`, `cuDeviceCanAccessPeer`/`Enable`/`Disable`, `cuGetErrorName`/`String`, `cuGetExportTable`, and `cuGetProcAddress` / `cuGetProcAddress_v2`.
- `win/gcl_kmdf/build_nvcuda.cmd`: builds `nvcuda.dll` + `nvcuda.lib` + `test_nvcuda.exe`.
- `win/gcl_kmdf/test_nvcuda.c`: standalone pure CUDA Driver API verification loading a raw `sm_86` `cubin` via `cuModuleLoadData` and launching it via `cuLaunchKernel`.

## Verified Results

- `test_nvcuda.exe`:
  - `WIN_NVCUDA_PASS ver=12080 devs=1 dev='NVIDIA GeForce RTX 3090 (GCL6-nvcuda)' vram_gb=24.0 free_gb=23.5 cubin_copy_err=0 getproc=OK` (`NVCUDA_EC=0`)
- `nvidia-smi -L` after restore: both RTX 3090s present.

> Note: When running `bench_stock_cuda.exe` with only 1 GPU bound to `gcl_kmdf.sys`, statically-linked `cudart` loaded `System32\nvcuda.dll` (on the other GPU still bound to NVIDIA) rather than the local `nvcuda.dll`. Verifying unmodified `bench_stock_cuda.exe` against our `nvcuda.dll` requires binding both GPUs and ensuring local DLL resolution (plus implementing any extra `cu*` symbols requested by `cudart_static` via `cuGetProcAddress`).

## Full Replacement Roadmap (Windows & Linux)

1. **Unmodified `cudart_static` / `nvcuda.dll` apps**: log missing `cuGetProcAddress` requests from real apps (e.g., `bench_stock_cuda.exe` with both GPUs bound to `gcl_kmdf.sys`, llama.cpp, PyTorch) and implement them in `gcl_nvcuda.c` (and `libcuda.so` on Linux).
2. **PTX → SASS JIT**: add PTX translation/lowering path so apps shipping only PTX (no `sm_86` cubin) work without recompilation.
3. **Video encode/decode (`NVENC`/`NVDEC`)**: separate GSP-RM engine bring-up & command class submission (currently only compute `GR`/`C7C0` is active).
4. **Full CUDA ecosystem shims**: cuBLAS/cuDNN/NVRTC/math libraries and remaining Runtime/Driver features (unified/managed memory, textures/surfaces, graphics interop).
