# Win-Cycle 5: Full Bare-Metal GA102 Boot, GPU MMU, & Real SM86 SASS Execution on Windows 11

## What Was Built
- **Rust Policy Object in Windows KMDF (`win/gcl_kmdf/build.cmd` + `policy_shim.c`):**
  - Compiled `kernel/policy.rs` (`--cfg gcl_hardware --edition=2024 -C panic=abort -C no-redzone=yes -C jump-tables=no`) into `gcl_policy.obj` and linked it directly into `gcl_kmdf.sys` (`/DRIVER /INTEGRITYCHECK`).
  - `policy_shim.c` provides kernel-mode `memcpy`/`memset`/`memcmp` and bridges the 23 `gcl_*` FFI callbacks to `gcl_hw.c`.
- **Bare-Metal GA102 Bring-Up & GR Compute Channel (`win/gcl_kmdf/gcl_hw.h`, `gcl_hw.c`, `driver.c`):**
  - Unconditional PCIe FLR (`GclPciFlr` via `BUS_INTERFACE_STANDARD` PCIe capability `DEVCTL`) before boot and on teardown/error.
  - Reads VBIOS ROM from `BAR0 + 0x300000`, loads `fw/{gsp,bootloader,booter_load,booter_unload}-535.113.01.bin` via `ZwCreateFile`/`ZwReadFile`, builds radix/WPR metadata (`gcl_ga10x_radix`, `gcl_ga10x_wpr`, `gcl_gsp_init`, `gcl_gsp_host_prefix`), runs FWSEC (`gcl_ga102_falcon`) -> WPR2, and boots GSP-RM (`gcl_gsp_live` + `gcl_ga102_booter` + 417-command sequencer).
  - Builds 5-level GA102 GPU MMU (`PDE3->PDE2->PDE1->PDE0->PT`) in `ImageBuf` with GR context link (`0x80_6000_0000 -> GrBuf.Pa`), `WINDOW` GPFIFO ring (`0x80_4020_1000`), and `32 MiB` user VASpace (`0x80_4040_0000..`) via `GclHwMapPages` + `GCL_INV_PDB`/`GCL_INV_CMD` TLB invalidation.
  - `GclHwSubmitKernel` writes `CODE`, `CB0`, `QMDV03_00`, `C7C0` pushbuffer, `GPFIFO` entry, flushes `PRAMIN`/`PFLUSH`, rings `GCL_DOORBELL` (`0xbb0090`), and waits for `RELEASE0` semaphore completion.
- **Win32 CUDA Runtime (`win/gcl_kmdf/gcl_cudart_win.c`):**
  - Calls `GCL6_OP_HW_BOOT` on open, maps `cudaMalloc` buffers into live GPU VASpace, and dispatches `nvcc -arch=sm_86` cubin kernels via `IOCTL_GCL6_LAUNCH_EX`.

## Verification (Physical RTX 3090 `0000:21:00.0` on `win-epyc`)
- `test_kmdf.exe`: `WIN_KMDF_C1_PASS bar0=16777216 xfer_pa=0x3041a00000 ring_pa=0x304bf26000 boot0=0xb72000a1 roundtrip=4MB_OK batch_seq=64`
- `test_win_nvcc.exe` (`nvcc -arch=sm_86` `saxpy_k`, `n=1048576`): `WIN_NVCC_PASS dev='NVIDIA GeForce RTX 3090 (GCL6-Win)' sm=8.6 n=1048576 max_err=0` (`NVCC_EC=0`)
- Restored NVIDIA driver cleanly (`nvidia-smi -L` healthy on both RTX 3090s).
