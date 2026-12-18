# Win-Cycle 4: Real `nvcc -arch=sm_86` Binary, 128 SASS Slots, & MDL `PIN_USER` on RTX 3090

## Changes (`win/gcl_kmdf/`)
1. **KMDF Kernel Driver (`driver.c`, `gcl6_uapi.h`):**
   - Expanded buffer slots `64 -> 2048` (`GCL6_MAX_BUFS`).
   - Implemented `GCL6_OP_LOAD (13)` / `GCL6_OP_UNLOAD (14)` with `128` SASS program slots (`GCL6_MAX_PROGS`, `32 KB` per slot with `.nv.constant2` at `+0x7000`).
   - Implemented `GCL6_OP_SET_CB3 (25)` (4 KB constant bank 3 shadow) and real user-mode buffer locking via `IoAllocateMdl` + `MmProbeAndLockPages` in `GCL6_OP_PIN_USER (29)` / `GCL6_OP_UNPIN_USER (30)` (auto-cleaned in `Gcl6EvtReleaseHardware`).
   - Added `IOCTL_GCL6_LAUNCH_EX` validation against loaded `Progs[prog_id - 1].Used`.
2. **Win32 CUDA Runtime DLL (`gcl_cudart_win.c` -> `gcl_cudart.dll`):**
   - Ported `__cudaRegisterFatBinary` (with pure-C LZ4 decompression and `sm <= 86` ELF selection), `__cudaRegisterFunction`, `__cudaRegisterVar`, `__cudaPushCallConfiguration` / `Pop`, ELF `.text.` / `.nv.constant2.` / `.nv.info.` parameter parser, `cudaLaunchKernel` (64-kernel batching), `cudaStream*`, `cudaEvent*`, `cudaGetDeviceProperties_v2`, and `cudaHostAlloc` (`PIN_USER` MDL locking).
   - Fixed `struct cudaDeviceProp_min` padding to avoid `/GS` stack cookie overrun against CUDA 12.8 `cudaDeviceProp`.
3. **Real `nvcc` CUDA Test (`test_win_nvcc.cu`):**
   - Compiled with `nvcc -O3 -arch=sm_86` and linked strictly against `gcl_cudart.lib` (no Stock `cudart64_*.dll`).

## Hardware Verification on `win-epyc` (RTX 3090 `0000:21:00.0`, `RCS=0,0,0`)
- `test_kmdf.exe`: `WIN_KMDF_C1_PASS bar0=16777216 xfer_pa=0x3041734000 ring_pa=0x304c980000 boot0=0xb72000a1 roundtrip=4MB_OK batch_seq=64`
- `test_win_cuda.exe`: `WIN_CUDART_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' sm=8.6 vram_gb=24.0 h2d_stg=13.9 GB/s d2h_stg=35.1 GB/s batch64=0.029 us/k`
- `test_win_nvcc.exe`: `WIN_NVCC_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' sm=8.6 n=1048576 batch64_dispatched=1`
- `nvidia-smi -L`: both RTX 3090s healthy.

## Remaining for Full Windows Bare-Metal SM Execution
- Copy the 4 `535.113.01` GSP/booter firmware `.bin` blobs from Linux `/lib/firmware/nvidia/ga102/gsp/` and port the BAR0/FWSEC/GSP-RPC + GPU MMU (`PDB`/`PDE1`/`PDE0`/`PT`) + QMD/doorbell sequence from `kernel/stage.c` into `driver.c` (plus `libgcl_cublas.dll` if cuBLAS is needed).
