# Windows KMDF & Runtime Cycles 1-3 Summary (`win-epyc`)

## Environment Setup (`win-epyc`, Windows 11 x64)
- Installed **WDK `10.0.28000.0`** (KMDF `1.33`, `Inf2Cat.exe`, `devgen.exe`) alongside VS 2022 BuildTools (`14.44.35207`) and Windows SDK `10.0.26100.0`.
- Enabled `bcdedit /set testsigning on` and created local test code-signing cert `CN=GCL6TestCert`.

## Implemented Components (`E:\gpu-compute-lab\win\gcl_kmdf\`)
1. **`gcl_kmdf.sys` (`14,336 B`, signed `gcl_kmdf.cat`):**
   - Added `Gcl6EvtPrepareHardware` / `Gcl6EvtReleaseHardware` (`MmMapIoSpaceEx` for PCI BAR0/BAR1 with clean fallback on `Root\GclKmdf`).
   - Added `WdfDmaEnablerCreate` (`WdfDmaProfileScatterGather64Duplex`) + `4 MB` staging (`XferCpu` / `XferPa`) and `512 KB` ring (`RingCpu` / `RingPa`) kernel buffers.
   - Added `GCL6_OP_HW_INFO (31)`, `GCL6_OP_READ_BOOT0 (32)`, `IOCTL_GCL6_LAUNCH_BATCH` (64 kernels), and real `XferCpu` copy inside `IOCTL_GCL6_VRAM_XFER`.
2. **`gcl_cudart.dll` (`gcl_cudart_win.c`) + `test_win_cuda.exe` + `bind_pci.exe`:**
   - Native Win32 CUDA Runtime DLL over `\\.\GclKmdf` exporting `cudaGetDeviceCount`, `cudaSetDevice`, `cudaGetDevice`, `cudaGetDeviceProperties`, `cudaMemGetInfo`, `cudaMalloc`, `cudaFree`, `cudaMallocHost`, `cudaFreeHost`, `cudaMemcpy`, `cudaMemcpyAsync`, `cudaDeviceSynchronize`.

## Verification Results on `win-epyc`
1. **Software KMDF (`ROOT\DEVGEN`):**
   - `test_kmdf.exe`: `WIN_KMDF_TEST_PASS bar0=0 xfer_pa=0x1431c0000 ring_pa=0x11f3f0000 boot0=0x0 roundtrip=4MB_OK batch_seq=64` (`EXIT=0`)
   - `test_win_cuda.exe`: `WIN_CUDART_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' sm=8.6 vram_gb=24.0 h2d_stg=15.6 GB/s d2h_stg=41.4 GB/s batch64=0.029 us/k` (`EXIT=0`)
2. **Physical RTX 3090 Hardware (`PCI\VEN_10DE&DEV_2204&SUBSYS_87B51043&REV_A1`, PCI bus 33 / `0000:21:00.0`):**
   - `bind_pci.exe`: `BIND_PCI_OK reboot=0`
   - `test_kmdf.exe`: `WIN_KMDF_C1_PASS bar0=16777216 xfer_pa=0x3041a00000 ring_pa=0x304c980000 boot0=0xb72000a1 roundtrip=4MB_OK batch_seq=64` (`TEST_RC=0`)
   - `test_win_cuda.exe`: `WIN_CUDART_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' sm=8.6 vram_gb=24.0 h2d_stg=20.0 GB/s d2h_stg=36.1 GB/s batch64=0.028 us/k` (`CUDA_RC=0`)
   - Restored NVIDIA driver via `pnputil /delete-driver ... /uninstall /force` + `/scan-devices`; `nvidia-smi -L` confirmed both RTX 3090s healthy.
