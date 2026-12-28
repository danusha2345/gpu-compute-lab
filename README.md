# GPU Compute Lab (GCL6) — v1.0.0

An open-source, **Rust-first** compute-only GPU driver and user-mode runtime stack for **Windows (KMDF)** and **Linux (KMD)**, covering a complete 3-vendor architecture: **NVIDIA** (physical hardware verified on 2× RTX 3090 / GA102), **Intel Xe / Xe2 / Xe3P**, and **AMD RDNA3 / RDNA4 / CDNA3**.

---

## Architecture

- **Kernel Core (`kernel/`, `#![no_std]` Rust):**
  - **NVIDIA:** GSP-RM firmware boot, dynamic MMU/page-table management, GPFIFO/QMD submission, CE2/GR0 scheduling, and Direct BAR1 P2P (`gcl_kmdf.sys` on Windows, `gcl_kmd.ko` on Linux).
  - **Intel Xe (`kernel/intel_xe.rs`):** 48/57-bit PPGTT, GuC CTB H2G/G2H rings, `COMPUTE_WALKER`, and `BCS_MEM_COPY` descriptors for Alchemist, Battlemage (Xe2), and Xe3P (including D270 160–480 GiB).
  - **AMD GFX (`kernel/amd_gfx.rs`):** 4-level GPUVM, HSA AQL, PM4, and chunked SDMA packet builders for RDNA3 (`gfx1100`/`gfx1101`), RDNA4 (`gfx1201`), and CDNA3 (`gfx942`: MI300A / MI300X / MI325X).
- **User-Mode Runtimes (`win/gcl_*_rs`, `win/gcl_kmdf/gcl_nvcuda.c`, `linux/libcuda/`):**
  - **NVIDIA (`nvcuda.dll` / `libcuda.so.1`):** Thin C ABI shell backed by `#![no_std]` Rust (`win/gcl_cuda_rs`) implementing ELF64/fatbin parsing, QMD v3, streams, events, VMM, CUDA Graphs (including conditional graphs), UVA/peer transfers, and PTX-JIT. Companion `gcl_nvml_rs` and `gcl_video_rs` crates provide NVML telemetry/control and video API shims.
  - **Intel Xe (`win/gcl_intel_rs`, `src/intel.rs`):** Deterministic Level Zero (`ze_loader`) / ZEBin runtime across 16 virtual Intel GPUs.
  - **AMD GFX (`win/gcl_amd_rs`, `src/amd.rs`):** Deterministic HIP / HSACO runtime across 8 virtual AMD GPUs (RDNA3, RDNA4, CDNA3 with xGMI P2P).
- **Multi-Vendor KMD Skeletons:**
  - **Intel Xe (`VEN_8086`):** Windows KMDF (`win/gcl_intel_kmd/`) and Linux KMD (`linux/intel_kmd/`, `/dev/gcl_xeN`).
  - **AMD GFX (`VEN_1002`):** Windows KMDF (`win/gcl_amd_kmd/`) and Linux KMD (`linux/amd_kmd/`, `/dev/gcl_amdN`).

---

## Key Features

- **Direct BAR1 P2P (Windows & Linux):** `cuDeviceCanAccessPeer=1`, dynamic remote VRAM VA import, GPU-side cross-device `cuStreamWaitEvent`, and async GPU-only BAR1 peer copies (**24.5–26.3 GB/s** on PCIe 4.0 ×16).
- **High-Throughput Multi-GPU Submission:** 1024-slot pinned UVA ring, adaptive VRAM `CodeArena`, and built-in GA102 FP16/BF16 Tensor Core unlock.
- **Per-Kernel PTX-JIT Optimizer & Spill Guard (`GCL6_PTX_CUTLASS_OPT`):**
  - `0` / `off` (default): unmodified PTX.
  - `1` / `opt`: prefixes PTX `.entry` symbols with `cutlass_` to trigger `ptxas -O3` scheduling heuristics.
  - `2` / `guard`: pure-Rust per-kernel ELF64 comparator (`win/gcl_cuda_rs/src/ptx_jit_opt.rs`) that selectively applies `cutlass_` only to kernels without register or local-memory spill inflation (and can neutralize spilling `cutlass` kernels), with transparent `cuModuleGetFunction` resolution.
- **Quality & CI:** **900+ Rust unit tests** across all core and `no_std` driver crates, backed by automated **GitHub Actions CI** and a unified `gcl` benchmark/selftest CLI (`cuda`, `opencl`, `vulkan`, `intel-virt`, `amd-virt`, `p2p-virt`).

---

## Verified Hardware Results (2× NVIDIA RTX 3090)

| Workload | Result (GCL6) | Notes |
|---|---|---|
| **Direct BAR1 P2P** | **24.5 – 26.3 GB/s** | Windows & Linux (`P2P=1`, GPU-only async copy) |
| **`llama-bench` (30B IQ3_XXS, 2× GPU)** | **2500.25 tok/s** (`pp2048`) | **101.8%** of Native NVIDIA |
| **`cuBLASLt` (CUDA 13.5)** | **120.0 – 122.5 TFLOPS** (BF16) | Built-in GA102 unlock (`112–114` TFLOPS FP16) |
| **Blender 4.5.9 Cycles CUDA** | **PASS (4/4 scenes)** | `bmw27` 2× RTX 3090 in `1.097 s`, 0 errors |
| **CUDA 13.5 Ecosystem** | **6/6 PASS** | `cuFFT`, `cuRAND`, `cuSPARSE`, `cuSOLVER`, `NVRTC`, Textures |

---

## Quick Start

### Run Rust Unit Tests (900+) & Virtual Selftests

```powershell
# Core crate & PCI policy tests
cargo test --lib
cargo test --test pci_policy

# no_std driver crates
cargo test --lib --manifest-path win/gcl_cuda_rs/Cargo.toml
cargo test --lib --manifest-path win/gcl_nvml_rs/Cargo.toml
cargo test --lib --manifest-path win/gcl_video_rs/Cargo.toml
cargo test --lib --manifest-path win/gcl_intel_rs/Cargo.toml
cargo test --lib --manifest-path win/gcl_amd_rs/Cargo.toml

# Virtual multi-vendor & 2-GPU P2P-LLM selftests
cargo run --bin gcl -- bench p2p-virt - 2048 9 3
cargo run --bin gcl -- intel-virt selftest
cargo run --bin gcl -- amd-virt selftest
```

### Build Drivers & Libraries

```powershell
# Windows (requires WDK + MSVC + Rust)
win\gcl_kmdf\build.cmd
win\gcl_kmdf\build_nvcuda.cmd
win\gcl_intel_kmd\build_intel_kmd.cmd
win\gcl_amd_kmd\build_amd_kmd.cmd

# One-button Windows regression suite (add -LiveGpu for hardware test)
powershell -ExecutionPolicy Bypass -File lab\run_full_regression.ps1
```

```bash
# Linux (Ubuntu, requires kernel headers + Rust + GCC)
bash linux/kmd/build.sh
bash linux/libcuda/build_libcuda.sh
make -C linux/intel_kmd
make -C linux/amd_kmd
```

---

## License & Disclaimer

Released under the **MIT License** (Linux kernel module sources dual-licensed/SPDX `GPL-2.0` as required by kbuild).

GCL6 is an experimental **compute-only** research driver (no WDDM/DXGI/Direct3D display output). Use on dedicated compute GPUs and always keep a fallback path to restore the vendor driver. Hardware logs and historical bring-up reports are available in [`docs/`](docs/).
