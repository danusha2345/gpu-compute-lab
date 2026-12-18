# Win-Cycle 13: Multi-Device, Dual-RTX-3090 P2P, `cudaMemset` & `cudaEvent*`

Date: 2026-12-18  
Hardware: Dual `NVIDIA GeForce RTX 3090` (`0000:01:00.0` `SUBSYS_22041569` + `0000:21:00.0` `SUBSYS_87B51043`, both `BAR1 = 256 MiB`, `24 GiB` GDDR6X each) on `win-epyc` (`Windows 11`, `testsigning ON`, `WDK 10.0.28000.0`, `CUDA 12.8`).

## Changes

- `win/gcl_kmdf/driver.c`:
  - Added multi-device naming via atomic counter (`\Device\GclKmdf0`, `\Device\GclKmdf1`, ... and `\DosDevices\GclKmdf0`, `\DosDevices\GclKmdf1`, ...), plus legacy `\DosDevices\GclKmdf` symlink on device `0` (deleted in `Gcl6EvtReleaseHardware`).
  - Exported `Bar1Pa`, `Bar1Len`, and `PciBdf` in `GCL6_OP_HW_INFO` (`rep[5..7]`).
- `win/gcl_kmdf/gcl_kmdf.inf`:
  - Added `PCI\VEN_10DE&DEV_2204&SUBSYS_22041569&REV_A1` alongside `SUBSYS_87B51043`.
- `win/gcl_kmdf/gcl_cudart_win.c`:
  - Added `g_devs[8]` multi-device enumeration (`cudaGetDeviceCount`, `cudaSetDevice`, `cudaGetDevice`, per-device buffer ownership).
  - Added P2P API: `cudaDeviceCanAccessPeer`, `cudaDeviceEnablePeerAccess`, `cudaDeviceDisablePeerAccess`, `cudaMemcpyPeer`, `cudaMemcpyPeerAsync` (uses `GclHwCopyD2D` intra-GPU, and zero-copy MDL host-staged transfer inter-GPU so any buffer size works even with `256 MiB` non-Resizable BAR1).
  - Added high-res `cudaEventCreate`, `cudaEventCreateWithFlags`, `cudaEventDestroy`, `cudaEventRecord`, `cudaEventSynchronize`, `cudaEventElapsedTime` (`QueryPerformanceCounter`).
  - Added `cudaMemset` / `cudaMemsetAsync` using log-doubling `GclHwCopyD2D` inside GDDR6X VRAM.
- `win/gcl_kmdf/test_win_p2p.cu`:
  - New dual-GPU verification test covering `cudaGetDeviceCount`, `cudaMemset`, `cudaEventElapsedTime`, and byte-for-byte `cudaMemcpyPeer`.

## Verified Hardware Results (Both RTX 3090s)

- `BIND_GPU_1`: `BIND_PCI_OK reboot=0` (`BIND1_EC=0`)
- `BIND_GPU_0`: `BIND_PCI_OK reboot=0` (`BIND0_EC=0`)
- `test_win_p2p.exe`:
  - `GCL_DEVS=2`
  - `MEMSET_OK bytes=16777216 ms=0.359 bw=43.5_GB/s`
  - `WIN_P2P_PASS devs=2 bytes=16777216 ms=2.286 bw=6.83_GB/s memset_ms=0.359 err=0` (`P2P_EC=0`)
- `test_win_nvcc.exe`: `WIN_C12_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' vram_gb=24.0 saxpy_err=0 d2d_err=0 large128mb_err=0 reuse=1 reduce_err=0` (`NVCC_EC=0`)
- `nvidia-smi -L` after restore: both RTX 3090s present.

## Summary of Current GCL6-Win Status

- **Performance vs Stock CUDA (Windows, RTX 3090)**: beats Stock CUDA on H2D 4 MiB (`18.18 vs 15.97 GB/s`), D2H 4 MiB (`17.73 vs 10.86 GB/s`), H2D 64 MiB (`19.84 vs 7.01 GB/s`), D2H 64 MiB (`19.69 vs 18.62 GB/s`), and `vec64` (`827.8 vs 818.4 GB/s`, `0.24 vs 0.25 ms`); `batch64` at `95.3%` (`17.31 vs 16.49 us/k`), `saxpy1` at `92.5%` (`24.0 vs 22.2 us`).
- **Features**: bare-metal GSP/GR boot, multi-device (2× RTX 3090 live), P2P (`6.83 GB/s` 16 MiB verified `err=0`), D2D GPU copy, `cudaMemset` (`43.5 GB/s`), `cudaEvent*`, `__shared__` + `BAR.SYNC` (`reduce_sum_k`), dynamic GDDR6X VRAM allocator + `GclMakePteVid`, zero-copy MDL GPU DMA, 64-slot async ring batching.
- **Next**: expand `VASpace` beyond `PDE1[2]` (`490 MiB`) to multi-GiB per card, and double-buffer inter-GPU P2P to lift `6.83 GB/s` toward `~15–18 GB/s` (or direct BAR1 P2P once Resizable BAR is enabled).
