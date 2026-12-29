# GPU Compute Lab (GCL6) — v2.1.0

An open-source, **Rust-first** universal GPU driver and user-mode runtime stack for **Windows (Compute KMDF + WDDM 3.x)** and **Linux (KMD)**, spanning **12 `#![no_std]`/Rust crates** (`>1,160` Rust unit tests + **6 C ABI verification suites**) across a 3-vendor architecture: **NVIDIA** (universal Turing..Blackwell, `4..480 GiB` VRAM; hardware-verified on 2× RTX 3090 / GA102), **Intel Xe / Xe2 / Xe3P**, and **AMD RDNA3 / RDNA4 / CDNA3**.

> **Setup & Installation:** See the complete [**Windows & Linux Installation Guide (`docs/INSTALL_WINDOWS_LINUX.md`)**](docs/INSTALL_WINDOWS_LINUX.md) for step-by-step build, driver binding, execution, rollback, and the Windows vs. Linux feature-parity matrix.

---

## Architecture

- **Kernel Core & Drivers (`kernel/`, `#![no_std]` Rust):**
  - **NVIDIA Compute KMD + WDDM 3.x:** Universal Turing..Blackwell (`4..480 GiB` VRAM) GSP-RM firmware boot, dynamic MMU/page-table management, GPFIFO/QMD submission, CE2/GR0 scheduling, and Direct BAR1 P2P — delivered via the Compute KMD (`gcl_kmdf.sys` on Windows, `gcl_kmd.ko` on Linux) alongside the WDDM 3.x KMD + UMD (`gcl_wddm.sys` + `gcl_umd.dll`).
  - **Intel Xe (`kernel/intel_xe.rs`):** 48/57-bit PPGTT, GuC CTB H2G/G2H rings, `COMPUTE_WALKER`, and `BCS_MEM_COPY` descriptors for Alchemist, Battlemage (Xe2), and Xe3P (`gcl_xe_kmd.ko`, `gcl_intel_rs`; up to 480 GiB).
  - **AMD GFX (`kernel/amd_gfx.rs`):** 4-level GPUVM, HSA AQL, PM4, and chunked SDMA packet builders for RDNA3 (`gfx1100`/`gfx1101`), RDNA4 (`gfx1201`), and CDNA3 (`gfx942`: MI300A / MI300X / MI325X) (`amd_kmd.sys`, `gcl_amd_kmd.ko`, `gcl_amd_rs`).
- **User-Mode Runtimes & Graphics ICDs (`win/gcl_*_rs`, `win/gcl_kmdf/gcl_nvcuda.c`, `linux/libcuda/`):**
  - **CUDA (`gcl_cuda_rs`, `gcl_cudart_rs`):** Thin C ABI shell (`nvcuda.dll` / `libcuda.so.1`) backed by `#![no_std]` Rust implementing ELF64/fatbin parsing, QMD v3, streams, events, VMM, CUDA Graphs (including conditional graphs), UVA/peer transfers, and PTX-JIT, paired with CUDA Runtime (`gcl_cudart_rs`) and `gcl_redirect.dll`.
  - **NVML & NVAPI (`gcl_nvml_rs`, `gcl_nvapi_rs`):** Telemetry, clocks/power/thermal control (`nvml.dll` / `libnvidia-ml.so.1`), and NVAPI64 (`nvapi64.dll`) query shims.
  - **Video (`gcl_video_rs`):** NVENC 2-pass / HEVC 10-bit (`nvEncodeAPI64.dll`) and NVDEC (`nvcuvid.dll`) shims.
  - **Vulkan 1.3 ICD + WSI (`gcl_vk_rs`) & OpenGL 4.5 ICD (`gcl_gl_rs`):** Graphics ICDs (`gcl_vk_icd.dll`, `gcl_gl_icd.dll`) with opt-in redirection (`GCL6_VK_ICD=1`, `GCL6_GL_ICD=1`; native `vulkan-1.dll` and `opengl32.dll` stay untouched by default).
  - **Intel Xe (`gcl_intel_rs`, `src/intel.rs`):** Deterministic Level Zero (`ze_loader`) / ZEBin runtime across 16 virtual Intel GPUs.
  - **AMD GFX (`gcl_amd_rs`, `src/amd.rs`):** Deterministic HIP / HSACO runtime across 8 virtual AMD GPUs (RDNA3, RDNA4, CDNA3 with xGMI P2P).
- **Multi-Vendor KMD Drivers:**
  - **Intel Xe (`VEN_8086`):** Windows KMDF (`win/gcl_intel_kmd/`) and Linux KMD (`linux/intel_kmd/`, `gcl_xe_kmd.ko`, `/dev/gcl_xeN`).
  - **AMD GFX (`VEN_1002`):** Windows KMDF (`win/gcl_amd_kmd/`, `amd_kmd.sys`) and Linux KMD (`linux/amd_kmd/`, `gcl_amd_kmd.ko`, `/dev/gcl_amdN`).

---

## Key Features

- **Direct BAR1 P2P (Windows & Linux):** `cuDeviceCanAccessPeer=1`, dynamic remote VRAM VA import, GPU-side cross-device `cuStreamWaitEvent`, and async GPU-only BAR1 peer copies (**24.5–26.3 GB/s** on PCIe 4.0 ×16).
- **High-Throughput Multi-GPU Submission:** 1024-slot pinned UVA ring, adaptive VRAM `CodeArena`, and built-in GA102 FP16/BF16 Tensor Core unlock.
- **Per-Kernel PTX-JIT Optimizer & Spill Guard (`GCL6_PTX_CUTLASS_OPT`):**
  - `0` / `off` (default): unmodified PTX.
  - `1` / `opt`: prefixes PTX `.entry` symbols with `cutlass_` to trigger `ptxas -O3` scheduling heuristics.
  - `2` / `guard`: pure-Rust per-kernel ELF64 comparator (`win/gcl_cuda_rs/src/ptx_jit_opt.rs`) that selectively applies `cutlass_` only to kernels without register or local-memory spill inflation (and can neutralize spilling `cutlass` kernels), with transparent `cuModuleGetFunction` resolution.
- **Quality & CI:** **>1,160 Rust unit tests** across all 12 core and `#![no_std]` driver/ICD crates plus **6 C ABI verification suites**, backed by automated **GitHub Actions CI** and a unified `gcl` benchmark/selftest CLI (`cuda`, `opencl`, `vulkan`, `intel-virt`, `amd-virt`, `p2p-virt`).

---

## Verified Hardware Results (2× NVIDIA RTX 3090, Windows 11)

Head-to-head comparison of **GCL6** vs **Native NVIDIA 621.47**:

| Workload | GCL6 | Native 621.47 | Notes / Delta |
|---|---|---|---|
| **DaVinci Resolve Studio 21** (4K `3840x2160` 24fps, `Timeline 1`, 12,453 frames) | **01:59** (`119.33s`, `104.36 fps`)<br>*(v2.1.0, `gcl_wddm.sys 2.0.0.18`)* | 03:41 (`221s`, `56.35 fps`) | **1.85× faster than native**, **4.33× faster than v2.0.0** |
| **`llama.cpp b13759`** (CUDA 13.5, `Muse-Glimmer-30B IQ3_XXS`, 2× GPU, FA=1) | **2,745.5 t/s** (`pp16384`)<br>**1,973.9 t/s** (`pp16384+tg128`) | 2,488.1 t/s<br>1,857.0 t/s | **+10.3%** / **+6.3%**; `p2p(um=1379/kmd=0)`, `d2h(um=1118/kmd=0)` |
| **`Basalt-Ampere v0.11.0-ampere.4`** (`Muse-Glimmer-30B NVFP4`, 2× GPU split) | **2,583 t/s** (`pp16384`) | 2,319 t/s | **+11.4%** |
| **`Tundra v0.2.0`** (`Muse-Glimmer-30B`, 2× GPU, 16K prompt) | **133.2 t/s** decode<br>**196.5 ms** `iq_repack` | 126.4 t/s<br>674.9 ms | **+5.3%** decode / **3.4× faster** `iq_repack` |
| **Blender 5.3.1 Cycles CUDA** (2× RTX 3090) | **3.60 s** (`classroom`)<br>**6/6 scenes PASS** | 3.70 s (`classroom`) | `bmw27`, `flat-archiviz` (368 MB), `loft` (561 MB), `junkshop` (352 MB), `barbershop_interior` (131 MB) |
| **Hashcat v8.1.0** (CUDA 13.5 + NVML, 2× RTX 3090) | **142.6 GH/s** (NTLM) | — | Live CUDA + NVML telemetry |
| **Direct BAR1 P2P** (`test_nvcuda_p2p`) | **24.53 GB/s** | — | GPU-only async BAR1 copy (`P2P=1`) |

---

## Quick Start

For full setup, driver binding, rollback, and platform parity details, see [**`docs/INSTALL_WINDOWS_LINUX.md`**](docs/INSTALL_WINDOWS_LINUX.md).

### Run Rust Unit Tests (>1,160) & Virtual Selftests

```powershell
# Core crate & PCI policy tests
cargo test --lib
cargo test --test pci_policy

# no_std driver, runtime & ICD crates
cargo test --lib --manifest-path win/gcl_cuda_rs/Cargo.toml
cargo test --lib --manifest-path win/gcl_cudart_rs/Cargo.toml
cargo test --lib --manifest-path win/gcl_nvml_rs/Cargo.toml
cargo test --lib --manifest-path win/gcl_nvapi_rs/Cargo.toml
cargo test --lib --manifest-path win/gcl_video_rs/Cargo.toml
cargo test --lib --manifest-path win/gcl_vk_rs/Cargo.toml
cargo test --lib --manifest-path win/gcl_gl_rs/Cargo.toml
cargo test --lib --manifest-path win/gcl_intel_rs/Cargo.toml
cargo test --lib --manifest-path win/gcl_amd_rs/Cargo.toml

# Virtual multi-vendor & 2-GPU P2P-LLM selftests
cargo run --bin gcl -- bench p2p-virt - 2048 9 3
cargo run --bin gcl -- intel-virt selftest
cargo run --bin gcl -- amd-virt selftest
```

### Build Drivers & Libraries

```powershell
# Windows (requires WDK + MSVC + Rust + test signing; see docs/INSTALL_WINDOWS_LINUX.md)
win\gcl_gl\build_gl.cmd
win\gcl_wddm\build_umd.cmd
win\gcl_wddm\build_wddm.cmd
win\gcl_kmdf\build.cmd
win\gcl_kmdf\build_nvcuda.cmd
win\gcl_kmdf\build_video.cmd
win\gcl_kmdf\build_redir.cmd
win\gcl_intel_kmd\build_intel_kmd.cmd
win\gcl_amd_kmd\build_amd_kmd.cmd

# One-button Windows regression suite (add -LiveGpu for hardware test)
powershell -ExecutionPolicy Bypass -File lab\run_full_regression.ps1
```

```bash
# Linux (Ubuntu, requires kernel headers + Rust x86_64-unknown-none + GCC)
bash linux/kmd/build.sh
bash linux/libcuda/build_libcuda.sh
bash linux/libnvml/build_libnvml.sh
make -C linux/intel_kmd
make -C linux/amd_kmd
```

---

## License & Disclaimer

Released under the **MIT License** (Linux kernel module sources dual-licensed/SPDX `GPL-2.0` as required by kbuild).

GCL6 is an experimental research GPU driver stack (Compute KMD + WDDM 3.x KMD/UMD). Always keep a fallback path to restore the vendor driver. Hardware logs and historical bring-up reports are available in [`docs/`](docs/).
