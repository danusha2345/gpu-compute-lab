# Plan: Windows KMDF & Runtime Cycles 1-3 (`win-epyc`)

## Win-Cycle 1 — PCI BAR Mapping, WDF DMA Enabler & Common Buffers (`gcl_kmdf.sys`)
- Add `EvtDevicePrepareHardware` / `EvtDeviceReleaseHardware` (`MmMapIoSpaceEx` for PCI BAR0/BAR1 when bound to a PCI device; clean software fallback on `Root\GclKmdf`).
- Create `WdfDmaEnablerCreate` (`WdfDmaProfileScatterGather64Duplex`) + `4 MB` `WdfCommonBuffer` staging (`XferCpu` / `XferPa`) and `512 KB` ring/control buffer (`RingCpu` / `RingPa`).
- Add `GCL6_OP_HW_INFO (31)` (returns `bar0_len`, `bar1_len`, `xfer_pa`), `GCL6_OP_READ_BOOT0 (32)` (reads `BAR0 + 0x0` when mapped), and real pinned `XferCpu` copy inside `IOCTL_GCL6_VRAM_XFER`.

## Win-Cycle 2 — Native Windows `gcl_cudart.dll` + `test_win_cuda.exe`
- Implement `win/gcl_kmdf/gcl_cudart_win.c` -> `gcl_cudart.dll` over `\\.\GclKmdf`, exporting `cudaGetDeviceCount`, `cudaGetDeviceProperties`, `cudaMemGetInfo`, `cudaMalloc`, `cudaFree`, `cudaMallocHost`, `cudaFreeHost`, `cudaMemcpy`, `cudaMemcpyAsync`, `cudaDeviceSynchronize`.
- Build and run `test_win_cuda.exe` against the live kernel driver.

## Win-Cycle 3 — IOCTL & Common-Buffer DMA Throughput Benchmark + Documentation
- Measure `IOCTL_GCL6_LAUNCH_BATCH` (64-kernel batch latency `us/k`) and `IOCTL_GCL6_VRAM_XFER` (4 MB pinned staging `GB/s`) on `win-epyc`.
- Check secondary RTX 3090 PCIe resource layout (`Get-PnpDevice`) and verify `nvidia-smi -L` health.
- Document results in `docs/win-cycles-1-3-summary.md`.
