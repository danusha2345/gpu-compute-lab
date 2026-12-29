# GCL6 v3.0.0 Installation & Setup Guide (Windows 10/11 & Linux)

This guide covers one-click installation, rollback, manual building, driver binding, and application execution for **GPU Compute Lab (GCL6) v3.0.0** (`gcl_wddm.sys 3.0.0.0` on Windows and `gcl_kmd.ko` on Linux), followed by the Windows vs. Linux feature-parity matrix.

> **Safety First:** GCL6 replaces the active vendor GPU kernel driver on the target PCI device. Always ensure you have a secondary display or SSH/RDP fallback path to restore the native vendor driver before switching drivers. Both installer scripts support `-DryRun` / `--dry-run` so you can preview every action safely before applying changes.

---

## 1. Windows 10/11 Setup (WDDM `3.0.0.0` & Compute KMDF)

GCL6 on Windows supports two kernel driver modes:
- **WDDM `3.0.0.0` / MCDM Display + Compute (`gcl_wddm.sys` + `gcl_umd.dll` + `gcl_gl_icd.dll`)** — **recommended** for full desktop, WDDM User-Mode Doorbell (`17.3 us` launch latency), OpenGL 4.5 ICD, Vulkan 1.3 + SAH-BVH2 Ray Tracing ICD, Direct BAR1 P2P (`23.45 GB/s`), built-in `unlock_610` (2× Tensor Cores), and DaVinci Resolve Studio / Blender / CUDA workflows (`win\gcl_wddm\gcl_wddm.inf`).
- **Compute-only KMDF (`gcl_kmdf.sys`)** — headless compute driver (`win\gcl_kmdf\gcl_kmdf.inf`, `Class=System`) for pure CUDA/NVML/P2P workloads.

### 1.1 One-Click Windows Installer & Rollback (`scripts/install_windows.ps1`)

`scripts/install_windows.ps1` automatically discovers NVIDIA PCI GPUs (`VEN_10DE`), verifies test-signing and build artifacts, backs up the original Native NVIDIA INF metadata (`%ProgramData%\GCL6\driver_backup.json`), binds GCL6 WDDM `3.0.0.0` (or KMDF), and cleanly restores the original Native NVIDIA driver on demand.

```powershell
# 1. Inspect current GPU drivers, test-signing state, and artifacts (read-only, no Admin needed)
powershell -ExecutionPolicy Bypass -File scripts\install_windows.ps1 -Action status -DryRun

# 2. Preview WDDM 3.0.0.0 installation without modifying the system
powershell -ExecutionPolicy Bypass -File scripts\install_windows.ps1 -Action install -DryRun

# 3. Install GCL6 WDDM 3.0.0.0 (run from an elevated Administrator PowerShell)
powershell -ExecutionPolicy Bypass -File scripts\install_windows.ps1 -Action install

# 4. Interactive menu (choose status / install / restore / target GPU)
powershell -ExecutionPolicy Bypass -File scripts\install_windows.ps1

# 5. Restore the original Native NVIDIA driver from backup (or DriverStore auto-discovery)
powershell -ExecutionPolicy Bypass -File scripts\install_windows.ps1 -Action restore
```

Supported CLI options:
- `-Action install|restore|status|interactive` (default: `interactive`)
- `-Mode wddm|kmdf` (default: `wddm` -> `win\gcl_wddm\gcl_wddm.inf`)
- `-HardwareId <PNP_HWID>` — target a specific GPU Hardware ID instead of all discovered `PCI\VEN_10DE` GPUs
- `-BackupFile <path>` — custom path for original INF backup JSON (default: `%ProgramData%\GCL6\driver_backup.json`)
- `-NativeInfPath <path>` — override DriverStore INF path when restoring Native NVIDIA
- `-DryRun` — print every planned step without modifying files, backups, or drivers
- `-Force` — skip interactive confirmation prompts in CLI mode

### 1.2 Prerequisites (Building from Source)

1. **Visual Studio 2022 Build Tools** (Desktop development with C++, `vcvars64.bat` at `C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat`).
2. **Windows Driver Kit (WDK) 10** (`10.0.28000.0` headers/libs + `Inf2Cat.exe` and `signtool.exe` from Windows Kits 10).
3. **Rust toolchain** (edition 2024 support, `cargo` and `rustc` on `PATH`).
4. **CUDA Toolkit** (e.g., `v12.8` / `v13.x`, required only when rebuilding video CUDA kernels via `build_video.cmd`).
5. **Administrator PowerShell / Command Prompt** for test-signing and driver binding.

### 1.3 Enable Test Signing & Create Test Certificate

Kernel drivers built locally must be test-signed. Run once from an **elevated** PowerShell prompt (Secure Boot must be disabled in BIOS/UEFI):

```powershell
# Enable Windows test signing (requires reboot)
bcdedit /set testsigning on
```

Create and trust the `GCL6TestCert` certificate used by `build_wddm.cmd` and `build.cmd` (if not already present in `Cert:\LocalMachine\My`):

```powershell
$cert = New-SelfSignedCertificate -Type CodeSigningCert `
    -Subject "CN=GCL6TestCert" `
    -CertStoreLocation "Cert:\LocalMachine\My"
$pwd = ConvertTo-SecureString -String "gcl6" -Force -AsPlainText
Export-PfxCertificate -Cert $cert -FilePath "$env:TEMP\GCL6TestCert.pfx" -Password $pwd | Out-Null
Import-PfxCertificate -FilePath "$env:TEMP\GCL6TestCert.pfx" -CertStoreLocation "Cert:\LocalMachine\Root" -Password $pwd | Out-Null
Import-PfxCertificate -FilePath "$env:TEMP\GCL6TestCert.pfx" -CertStoreLocation "Cert:\LocalMachine\TrustedPublisher" -Password $pwd | Out-Null
Remove-Item "$env:TEMP\GCL6TestCert.pfx"
```

Reboot once so `testsigning` takes effect.

### 1.4 Build Drivers & User-Mode Runtimes

From the repository root (`E:\gpu-compute-lab` or your clone path; note that some `.cmd` scripts reference `E:\gpu-compute-lab` — update `set "D=..."` if cloned elsewhere):

```cmd
REM 1. Build OpenGL 4.5 ICD (must run before build_wddm.cmd, which packages gcl_gl_icd.dll)
win\gcl_gl\build_gl.cmd

REM 2. Build WDDM 3.0.0.0 UMD + KMD (produces gcl_umd.dll, gcl_wddm.sys, gcl_wddm.cat)
win\gcl_wddm\build_umd.cmd
win\gcl_wddm\build_wddm.cmd

REM 3. Build Compute KMDF + bind_pci.exe (produces gcl_kmdf.sys, gcl_kmdf.cat, bind_pci.exe)
win\gcl_kmdf\build.cmd

REM 4. Build User-Mode CUDA, NVML, NVAPI, Video (NVENC/NVDEC), Redirector, and Launcher
win\gcl_kmdf\build_nvcuda.cmd
win\gcl_kmdf\build_nvml.cmd
win\gcl_kmdf\build_nvapi.cmd
win\gcl_kmdf\build_video.cmd
win\gcl_kmdf\build_redir.cmd

REM 5. Optional: Vulkan 1.3 + SAH-BVH2 Ray Tracing ICD & Intel/AMD KMDF drivers
win\gcl_vk\build_vk.cmd
win\gcl_intel_kmd\build_intel_kmd.cmd
win\gcl_amd_kmd\build_amd_kmd.cmd
```

### 1.5 Manual Bind & Rollback (`bind_pci.exe`)

If you prefer manual binding instead of `scripts/install_windows.ps1`:

```powershell
# Inspect GPU PnP Hardware IDs
Get-PnpDevice -Class Display | Select-Object Status, FriendlyName, InstanceId
```

```cmd
REM Bind NVIDIA display/compute GPU to WDDM 3.0.0.0
win\gcl_kmdf\bind_pci.exe "PCI\VEN_10DE&CC_0300" "E:\gpu-compute-lab\win\gcl_wddm\gcl_wddm.inf"

REM OR bind a specific GPU Hardware ID to headless Compute KMDF
win\gcl_kmdf\bind_pci.exe "PCI\VEN_10DE&DEV_2204&SUBSYS_87B51043&REV_A1" "E:\gpu-compute-lab\win\gcl_kmdf\gcl_kmdf.inf"
```

Expected output: `BIND_PCI_OK reboot=0` (if `reboot=1`, reboot to finish driver handoff).

To manually restore Native NVIDIA:

```powershell
pnputil /enum-drivers | Select-String -Context 2,4 "nv_dispig.inf|nv_dispi.inf"
```

```cmd
win\gcl_kmdf\bind_pci.exe "PCI\VEN_10DE&DEV_2204&SUBSYS_87B51043&REV_A1" "C:\Windows\System32\DriverStore\FileRepository\nv_dispig.inf_amd64_<hash>\nv_dispig.inf"
```

### 1.6 Run Unmodified Applications (`gcl_run.exe`)

`gcl_run.exe` starts any target executable suspended, injects `gcl_redirect.dll`, and transparently redirects `nvcuda.dll`, `nvEncodeAPI64.dll`, `nvcuvid.dll`, `nvml.dll`, and `nvapi64.dll` to GCL6 without modifying `C:\Windows\System32`:

```cmd
REM Run CUDA CLI workloads (llama-bench, Blender, Hashcat, etc.)
win\gcl_kmdf\gcl_run.exe "C:\path\to\app.exe" --arg1 --arg2

REM Run DaVinci Resolve Studio with GCL6 WDDM 3.0.0.0 + CUDA + NVDEC/NVENC
win\gcl_kmdf\gcl_run.exe "C:\Program Files\Blackmagic Design\DaVinci Resolve\Resolve.exe"
```

Optional environment variables supported by `gcl_redirect.dll` / `nvcuda.dll`:
- `GCL6_GL_ICD=1` — opt-in OpenGL 4.5 redirection to `gcl_gl_icd.dll` (native `opengl32.dll` stays untouched by default).
- `GCL6_VK_ICD=1` — opt-in Vulkan 1.3 + Ray Tracing redirection to `gcl_vk_icd.dll` (native `vulkan-1.dll` stays untouched by default).
- `GCL6_PTX_CUTLASS_OPT=0|1|2` — PTX-JIT optimizer (`0`=off, `1`=force `cutlass_` prefix, `2`=spill-guarded per-kernel ELF64 comparator).
- `GCL6_REDIR_LOG=1` / `GCL6_REDIR_LOG_FILE=<path>` — trace redirected DLL loads.

---

## 2. Linux Setup (x86_64 — `gcl_kmd.ko` + CUDA/NVDEC/NVENC)

On Linux, GCL6 provides out-of-tree kernel modules (`gcl_kmd.ko`, `gcl_xe_kmd.ko`, `gcl_amd_kmd.ko`) and user-mode shared libraries (`libcuda.so.1`, `libnvcuvid.so.1`, `libnvidia-encode.so.1`, and `libnvidia-ml.so.1`).

### 2.1 One-Click Linux Installer & Rollback (`scripts/install_linux.sh`)

`scripts/install_linux.sh` safely discovers NVIDIA PCI GPUs (`VEN_10DE`), records the original driver binding to `/var/lib/gcl6/state.env`, unbinds the vendor driver, loads `gcl_kmd.ko`, stages `libcuda.so.1`, `libnvcuvid.so.1`, `libnvidia-encode.so.1` (and `libnvidia-ml.so.1` if built) into `/opt/gcl6/lib` without touching system libraries, and restores the native `nvidia` or `nouveau` driver cleanly.

```bash
# 1. Inspect current GPU PCI bindings, modules, and staged libraries (no root needed)
bash scripts/install_linux.sh --status --dry-run

# 2. Preview installation without modifying kernel modules or files
bash scripts/install_linux.sh --install --dry-run

# 3. Install gcl_kmd.ko + libcuda.so.1 + libnvcuvid.so.1 + libnvidia-encode.so.1
sudo bash scripts/install_linux.sh --install

# 4. Install for specific primary + peer BDFs (2-GPU Direct BAR1 P2P)
sudo bash scripts/install_linux.sh --install --bdf 0000:c1:00.0 --peer-bdf 0000:c2:00.0

# 5. Use GCL6 user-mode libraries in your shell
source /opt/gcl6/env.sh

# 6. Unload gcl_kmd.ko and restore Native NVIDIA (or nouveau)
sudo bash scripts/install_linux.sh --restore
```

Supported CLI options:
- `--install` / `--restore` / `--status`
- `--dry-run` — preview all actions without modifying modules, sysfs, or files
- `--build` — run the Linux build scripts before installing
- `--bdf <BDF>` / `--peer-bdf <BDF>` — target specific PCI BDF(s) (keeps other GPUs untouched)
- `--lib-dir <DIR>` — target directory for `.so` staging (default: `/opt/gcl6/lib`)
- `--build-dir <DIR>` — override artifact search directory
- `--restore-driver <nvidia|nouveau>` — override restored driver module

### 2.2 Prerequisites (Building from Source)

Install kernel headers, GCC, make, Python 3, and Rust with the bare-metal `x86_64-unknown-none` target (required by `linux/kmd/Makefile` to compile `#![no_std]` `kernel/policy.rs`):

```bash
# Ubuntu / Debian
sudo apt-get update
sudo apt-get install -y build-essential linux-headers-$(uname -r) python3 curl pkg-config

# Rust toolchain + x86_64-unknown-none target for kernel policy compilation
rustup target add x86_64-unknown-none
```

### 2.3 Build Kernel Modules & User-Mode Libraries

> **Path Note:** `linux/kmd/build.sh` defaults to `REPO_ROOT="/mnt/epyc4tb/gpu-compute-lab"` and `OUT_DIR="/mnt/epyc4tb/Temp/linux_build"`. If your clone is at a different path, update `REPO_ROOT` and `OUT_DIR` at the top of `linux/kmd/build.sh` (or pick up staged outputs directly from `/tmp/gcl_kmd_build/gcl_kmd.ko`, `/tmp/gcl_libcuda_build/libcuda.so.1`, `/tmp/gcl_libnvcuvid_build/libnvcuvid.so.1`, and `/tmp/gcl_libnvenc_build/libnvidia-encode.so.1`).

```bash
# 1. NVIDIA Compute KMD (builds /tmp/gcl_kmd_build/gcl_kmd.ko)
bash linux/kmd/build.sh

# 2. CUDA Driver API shared library (builds /tmp/gcl_libcuda_build/libcuda.so.1)
bash linux/libcuda/build_libcuda.sh

# 3. NVDEC video decode shared library (builds /tmp/gcl_libnvcuvid_build/libnvcuvid.so.1)
bash linux/libnvcuvid/build_libnvcuvid.sh

# 4. NVENC video encode shared library (builds /tmp/gcl_libnvenc_build/libnvidia-encode.so.1)
bash linux/libnvenc/build_libnvenc.sh

# 5. NVML telemetry shared library (builds libnvidia-ml.so.1)
bash linux/libnvml/build_libnvml.sh

# 6. Optional: Intel Xe & AMD GFX KMDs
make -C linux/intel_kmd
make -C linux/amd_kmd
```

### 2.4 Manual Unbind, Load & Rollback

```bash
# Identify NVIDIA GPU BDFs
lspci -Dnn | grep -iE 'nvidia|vga|3d|display'

# Option A: Unbind a single GPU by BDF
BDF="0000:c1:00.0"
if [ -e "/sys/bus/pci/devices/$BDF/driver/unbind" ]; then
    echo "$BDF" | sudo tee "/sys/bus/pci/devices/$BDF/driver/unbind"
fi

# Option B: Unload vendor modules completely (headless compute hosts)
sudo rmmod nvidia_drm nvidia_modeset nvidia_uvm nvidia 2>/dev/null || true
sudo rmmod nouveau 2>/dev/null || true

# Load gcl_kmd.ko (all GPUs or specific BDF/peer_bdf)
sudo insmod /tmp/gcl_kmd_build/gcl_kmd.ko
# OR: sudo insmod /tmp/gcl_kmd_build/gcl_kmd.ko bdf=0000:c1:00.0 peer_bdf=0000:c2:00.0

sudo chmod 666 /dev/gcl*
ls -la /dev/gcl*
```

Run applications with `LD_LIBRARY_PATH`:

```bash
export LD_LIBRARY_PATH="/opt/gcl6/lib:${LD_LIBRARY_PATH:-}"
ldd /path/to/cuda_app | grep -E 'libcuda|libnvcuvid|libnvidia-encode|libnvidia-ml'
/path/to/cuda_app --args
```

Manual rollback to Native Linux driver:

```bash
sudo rmmod gcl_kmd
sudo modprobe nvidia   # or: sudo modprobe nouveau
```

---

## 3. Windows vs. Linux Feature Parity Matrix (v3.0.0)

| Capability / Component | Windows 10/11 | Linux (x86_64) | Notes |
|---|---|---|---|
| **One-Click Installer & Rollback** | ✅ `scripts/install_windows.ps1` | ✅ `scripts/install_linux.sh` | Both support status inspection, dry-run preview, and safe Native NVIDIA rollback |
| **NVIDIA Kernel Driver** (`gcl_wddm.sys 3.0.0.0` / `gcl_kmd.ko`) | ✅ WDDM `3.0.0.0` + Compute KMDF | ✅ Linux KMD (`/dev/gclN`) | Shared `#![no_std]` Rust `kernel/policy.rs` + `gcl_hw.c`, WDDM User-Mode Doorbell / Linux `mmap` doorbell |
| **Built-in `unlock_610` (`#![no_std]` Rust)** | ✅ Supported | ✅ Supported | Unlocks 2× Tensor Cores (FP16 / BF16 / TF32) on GA102 |
| **CUDA Driver API** (`nvcuda.dll` / `libcuda.so.1`) | ✅ Supported | ✅ Supported | Shared `#![no_std]` `gcl_cuda_rs`: ELF64/fatbin, QMD v3, streams, events, VMM, CUDA Graphs, UVA, PTX-JIT |
| **Direct BAR1 Multi-GPU P2P** | ✅ Supported (`23.45 GB/s`, `GRAPH_PASS`) | ✅ Supported | `cuDeviceCanAccessPeer=1`, bidirectional async BAR1 peer copies (enabled on Windows RTX 3090 where Native disables it) |
| **NVDEC / NVENC Video (`gcl_video_rs` + `src/media_asic.rs`)** | ✅ `nvcuvid.dll` / `nvEncodeAPI64.dll` | ✅ `libnvcuvid.so.1` / `libnvidia-encode.so.1` | 4K24 6/6 bit-exact decode & 11/11 encode (H.264, VP9, HEVC 8/10b, AV1 8/10b) |
| **NVML Telemetry** (`nvml.dll` / `libnvidia-ml.so.1`) | ✅ Supported | ✅ Supported | Shared `gcl_nvml_rs` core |
| **Intel Xe KMD** (`gcl_intel_kmd.sys` / `gcl_xe_kmd.ko`) | ✅ Supported | ✅ Supported | Alchemist / Battlemage (Xe2) / Data Center Max / Xe3P |
| **AMD GFX KMD** (`amd_kmd.sys` / `gcl_amd_kmd.ko`) | ✅ Supported | ✅ Supported | RDNA3 / RDNA4 / CDNA3 |
| **Unmodified App Redirection** | ✅ `gcl_run.exe` + `gcl_redirect.dll` | ✅ `LD_LIBRARY_PATH` (`/opt/gcl6/env.sh`) | No system library replacement required on either OS |
| **Display Driver (WDDM `3.0.0.0` / DRM-KMS)** | ✅ Supported (`gcl_wddm.sys` + `gcl_umd.dll`) | ❌ Not yet | Windows-first; Linux DRM/KMS display path is experimental/WIP |
| **OpenGL 4.5 ICD (`gcl_gl_rs`)** | ✅ Supported (`gcl_gl_icd.dll`) | ❌ Not yet | `#![no_std]` Rust ICD packaged with `gcl_wddm.inf` |
| **Vulkan 1.3 + GPU SAH-BVH2 Ray Tracing (`gcl_vk_rs`)** | ✅ Supported (`gcl_vk_icd.dll`) | ❌ Not yet | `#![no_std]` Rust ICD with `vkCmdTraceRaysKHR` (`GCL6_VK_ICD=1`) |
| **NVAPI64** (`nvapi64.dll`) | ✅ Supported | N/A | Windows-specific API |
| **DaVinci Resolve Studio 21 & Blender Cycles CUDA** | ✅ Verified (`119.3s` Resolve, `7.98s` `bmw27`) | ⏳ Compute verified | Resolve GUI depends on Windows WDDM/OpenGL + NVDEC/NVENC |
