# GPU Compute Lab (GCL6) — v3.0.0

An open-source, **`#![no_std]` Rust bare-metal universal GPU driver and user-mode runtime stack** for **Windows (WDDM `3.0.0.0` + Compute KMDF)** and **Linux (KMD `gcl_kmd.ko`)**, supporting **NVIDIA** (universal Turing..Blackwell, `4..480 GiB` VRAM; hardware-verified on 2× RTX 3090 / GA102), **Intel Xe / Xe2 / Xe3P**, and **AMD RDNA3 / RDNA4 / CDNA3**.

> **One-Click Install & Rollback:**
> - **Windows (WDDM `3.0.0.0`):** `powershell -ExecutionPolicy Bypass -File scripts\install_windows.ps1 -Action status -DryRun`
> - **Linux (KMD + CUDA/Video):** `bash scripts/install_linux.sh --status --dry-run`
> - **Full Guide:** See [**`docs/INSTALL_WINDOWS_LINUX.md`**](docs/INSTALL_WINDOWS_LINUX.md) for prerequisites, building, one-click installation, rollback to Native NVIDIA, and the Windows vs. Linux feature-parity matrix.

---

## Architecture

- **Kernel Core & Drivers (`kernel/`, `#![no_std]` Rust):**
  - **NVIDIA WDDM `3.0.0.0` & Compute KMD:** Universal Turing..Blackwell (`4..480 GiB` VRAM) GSP-RM firmware boot, dynamic MMU/page-table management, WDDM User-Mode Doorbell submission, GPFIFO/QMD v3, CE2/GR0 scheduling, and Direct BAR1 P2P — delivered via `gcl_wddm.sys` (`3.0.0.0`) + `gcl_umd.dll` (Windows WDDM/MCDM), `gcl_kmdf.sys` (Windows Compute KMDF), and `gcl_kmd.ko` (Linux KMD).
  - **Built-in `unlock_610` (`#![no_std]` Rust):** Kernel-integrated GA102 unlock (`kernel/unlock_610_rs.rs`, `kernel/falcon_610.rs`, `kernel/vbios_610.rs`) enabling **2× Tensor Cores (FP16 / BF16 / TF32)** directly during driver bring-up.
  - **Falcon ASIC Media HAL (`src/media_asic.rs`):** Bare-metal Falcon / NVDEC / NVENC media hardware abstraction layer powering bit-exact 4K decode and multi-row GPU-accelerated encode (including AV1 8/10-bit on RTX 3090).
  - **Intel Xe HAL (`kernel/intel_xe.rs`):** 48/57-bit PPGTT, GuC CTB H2G/G2H rings, `COMPUTE_WALKER`, and `BCS_MEM_COPY` descriptors for Alchemist, Battlemage (Xe2), and Xe3P (`gcl_intel_kmd.sys`, `gcl_xe_kmd.ko`, `gcl_intel_rs`).
  - **AMD GFX HAL (`kernel/amd_gfx.rs`):** 4-level GPUVM, HSA AQL, PM4, and chunked SDMA packet builders for RDNA3 (`gfx1100`/`gfx1101`), RDNA4 (`gfx1201`), and CDNA3 (`gfx942`: MI300A / MI300X / MI325X) (`amd_kmd.sys`, `gcl_amd_kmd.ko`, `gcl_amd_rs`).
- **User-Mode Runtimes & Graphics ICDs (`win/gcl_*_rs`, `linux/lib*`):**
  - **CUDA (`gcl_cuda_rs`, `gcl_cudart_rs`):** Thin C ABI shell (`nvcuda.dll` / `libcuda.so.1`) backed by `#![no_std]` Rust implementing ELF64/fatbin parsing, QMD v3, streams, events, VMM, CUDA Graphs, UVA/peer transfers, and PTX-JIT, paired with `gcl_redirect.dll` / `gcl_run.exe`.
  - **Video (`gcl_video_rs`, `src/media_asic.rs`):** NVDEC (`nvcuvid.dll` / `libnvcuvid.so.1`) and NVENC (`nvEncodeAPI64.dll` / `libnvidia-encode.so.1`) with bit-exact 4K decode (H.264, VP9, HEVC 8/10b, AV1 8/10b) and GPU-accelerated H.264 Multi-Row CABAC, HEVC 8/10b, and AV1 8/10b encode.
  - **Vulkan 1.3 + GPU SAH-BVH2 Ray Tracing (`gcl_vk_rs`, `#![no_std]` Rust):** Full Vulkan 1.3 ICD (`gcl_vk_icd.dll`) with GPU-accelerated SAH-BVH2 ray tracing (`vkCmdTraceRaysKHR`).
  - **OpenGL 4.5 ICD (`gcl_gl_rs`, `#![no_std]` Rust):** Native WDDM OpenGL 4.5 ICD (`gcl_gl_icd.dll`) packaged with `gcl_wddm.inf` (`GCL6_GL_ICD=1` / `GCL6_VK_ICD=1` opt-in redirection keeps system DLLs untouched).
  - **NVML & NVAPI (`gcl_nvml_rs`, `gcl_nvapi_rs`):** Telemetry, clocks/power/thermal control (`nvml.dll` / `libnvidia-ml.so.1`), and NVAPI64 (`nvapi64.dll`).

---

## Verified Hardware Results (v3.0.0 — 2× NVIDIA RTX 3090 vs Native NVIDIA `621.47`)

### Compute, Memory, PCIe & P2P

| Benchmark / Metric | GCL6 `v3.0.0` (`gcl_wddm.sys 3.0.0.0`) | Native NVIDIA `621.47` | Delta / Notes |
|---|---|---|---|
| **VRAM Bandwidth (`vec64_bw`)** | **850.2 GB/s** | 806.6 GB/s | **+5.4%** |
| **PCIe H2D (4 MB / 64 MB)** | **22.39 / 21.00 GB/s** | 20.54 / 9.67 GB/s | **Up to 2.17× faster** |
| **Kernel Launch Latency (`saxpy1`)** | **17.3 us** | 21.8 us | **−21%** (WDDM User-Mode Doorbell) |
| **Direct BAR1 P2P (Windows)** | **23.45 GB/s** bidirectional (`GRAPH_PASS`) | Disabled | Enabled on Windows RTX 3090 (disabled on Native) |

### 4K24 Video Decode (6/6 Beat Native, 100% Bit-Exact)

| Codec (4K24) | GCL6 `v3.0.0` | Speedup vs Native | Verification |
|---|---|---|---|
| **H.264** | **261 fps** | **1.75×** | 100% bit-exact |
| **VP9** | **284 fps** | **1.22×** | 100% bit-exact |
| **HEVC 8-bit / 10-bit** | **281 / 261 fps** | Beats Native | 100% bit-exact |
| **AV1 8-bit / 10-bit** | **221 / 196 fps** | Beats Native | 100% bit-exact |

### 4K24 Video Encode (11/11 Beat Native)

| Codec / Profile (4K24) | GCL6 `v3.0.0` | Speedup vs Native | Notes |
|---|---|---|---|
| **H.264 Multi-Row CABAC P7** | **164–206 fps** | **3.0–3.8×** | `4,970 kbps`, bit-exact GPU in-loop deblocking |
| **HEVC 8-bit P7** | **197 fps** | **5.9×** | — |
| **HEVC 10-bit P7** | **152 fps** | **4.2×** | — |
| **AV1 8-bit / 10-bit** | **167–178 fps** | **GCL6-only on RTX 3090** | `7.4–7.9 Mbps` |

### Real-World Applications (2× RTX 3090)

| Application / Workload | GCL6 `v3.0.0` | Native NVIDIA `621.47` | Delta / Notes |
|---|---|---|---|
| **Blender 4.5.9 Cycles CUDA (`bmw27`, 2× GPU)** | **7.98 s** | 16.64 s | **2.08× faster** |
| **DaVinci Resolve Studio 21** (4K, 12,453 frames) | **119.3 s** | 221 s | **1.85× faster** |
| **LLM (`llama-bench` CUDA 13, 30B IQ3_XXS)** | **57.7 t/s** (`tg128`)<br>**1,620 t/s** (`pp512`) | `58.6 t/s` (`tg128`) | **98.4% of Native** (`tg128`) |

---

## Key Features

- **WDDM `3.0.0.0` User-Mode Doorbell:** Cuts kernel launch latency to `17.3 us` (−21% vs Native `621.47`) and sustains `22.39 / 21.00 GB/s` PCIe H2D throughput.
- **Direct BAR1 P2P (Windows & Linux):** `cuDeviceCanAccessPeer=1`, dynamic remote VRAM VA import, GPU-side cross-device `cuStreamWaitEvent`, and `23.45 GB/s` bidirectional BAR1 peer copies + `GRAPH_PASS` on Windows RTX 3090.
- **Built-in `unlock_610` (`#![no_std]` Rust):** Unlocks 2× Tensor Cores (FP16 / BF16 / TF32) natively without external scripts.
- **Vulkan 1.3 + GPU SAH-BVH2 Ray Tracing & OpenGL 4.5 ICD:** Both implemented in `#![no_std]` Rust (`gcl_vk_rs`, `gcl_gl_rs`), with `vkCmdTraceRaysKHR` support and opt-in redirection (`GCL6_VK_ICD=1`, `GCL6_GL_ICD=1`).
- **Per-Kernel PTX-JIT Optimizer & Spill Guard (`GCL6_PTX_CUTLASS_OPT`):** `0` (off), `1` (force `cutlass_` scheduling), `2` (pure-Rust ELF64 per-kernel spill comparator in `win/gcl_cuda_rs/src/ptx_jit_opt.rs`).

---

## Quick Start

For complete instructions, see [**`docs/INSTALL_WINDOWS_LINUX.md`**](docs/INSTALL_WINDOWS_LINUX.md).

### One-Click Install / Status / Rollback

```powershell
# Windows (PowerShell as Administrator for install/restore; status & -DryRun work non-elevated)
powershell -ExecutionPolicy Bypass -File scripts\install_windows.ps1 -Action status -DryRun
powershell -ExecutionPolicy Bypass -File scripts\install_windows.ps1 -Action install
powershell -ExecutionPolicy Bypass -File scripts\install_windows.ps1 -Action restore
```

```bash
# Linux (sudo required for --install / --restore; --status & --dry-run work non-root)
bash scripts/install_linux.sh --status --dry-run
sudo bash scripts/install_linux.sh --install
sudo bash scripts/install_linux.sh --restore
```

### Run Rust Unit Tests & Virtual Selftests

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
win\gcl_vk\build_vk.cmd
win\gcl_intel_kmd\build_intel_kmd.cmd
win\gcl_amd_kmd\build_amd_kmd.cmd
```

```bash
# Linux (Ubuntu, requires kernel headers + Rust x86_64-unknown-none + GCC)
bash linux/kmd/build.sh
bash linux/libcuda/build_libcuda.sh
bash linux/libnvcuvid/build_libnvcuvid.sh
bash linux/libnvenc/build_libnvenc.sh
bash linux/libnvml/build_libnvml.sh
make -C linux/intel_kmd
make -C linux/amd_kmd
```

---

## License & Disclaimer

Released under the **MIT License** (Linux kernel module sources dual-licensed/SPDX `GPL-2.0` as required by kbuild).

GCL6 is an experimental research GPU driver stack (WDDM `3.0.0.0` KMD/UMD + Compute KMD). Always keep a fallback path to restore the vendor driver. Hardware logs and historical bring-up reports are available in [`docs/`](docs/).
