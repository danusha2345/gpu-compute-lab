# GCL6 Installation & Setup Guide (Windows 10/11 & Linux)

This guide covers building, signing/loading, binding, running applications on, and rolling back **GPU Compute Lab (GCL6) v2.1.0** on both **Windows 10/11 (x64)** and **Linux (x86_64)**, followed by an honest feature-parity matrix.

> **Safety First:** GCL6 replaces the active vendor GPU kernel driver on the target PCI device. Always ensure you have a secondary display or SSH/RDP fallback path to restore the native vendor driver before switching drivers.

---

## 1. Windows 10/11 Setup

GCL6 on Windows supports two kernel driver modes:
- **WDDM 3.x / MCDM Display + Compute (`gcl_wddm.sys` + `gcl_umd.dll` + `gcl_gl_icd.dll`)** — recommended for full desktop, OpenGL 4.5 ICD, and DaVinci Resolve Studio / GUI + CUDA workflows (`gcl_wddm.inf`, `DriverVer 2.0.0.18`).
- **Compute-only KMDF (`gcl_kmdf.sys`)** — headless compute driver (`gcl_kmdf.inf`, `Class=System`) for pure CUDA/NVML/P2P workloads.

### 1.1 Prerequisites

1. **Visual Studio 2022 Build Tools** (Desktop development with C++, `vcvars64.bat` at `C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat`).
2. **Windows Driver Kit (WDK) 10** (`10.0.28000.0` headers/libs + `Inf2Cat.exe` and `signtool.exe` from Windows Kits 10).
3. **Rust toolchain** (edition 2024 support, `cargo` and `rustc` on `PATH`).
4. **CUDA Toolkit** (e.g., `v12.8`, required only when rebuilding `gcl_video_kernels.cu` via `build_video.cmd`).
5. **Administrator PowerShell / Command Prompt** for test-signing and driver binding.

### 1.2 Enable Test Signing & Create Test Certificate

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

### 1.3 Build Drivers & User-Mode Runtimes

From the repository root (`E:\gpu-compute-lab` or your clone path; note that some `.cmd` scripts reference `E:\gpu-compute-lab`—update `set "D=..."` if cloned elsewhere):

```cmd
REM 1. Build OpenGL 4.5 ICD (must run before build_wddm.cmd, which packages gcl_gl_icd.dll)
win\gcl_gl\build_gl.cmd

REM 2. Build WDDM 3.x UMD + KMD (produces gcl_umd.dll, gcl_wddm.sys, gcl_wddm.cat)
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

REM 5. Optional: Vulkan 1.3 ICD & Intel/AMD KMDF drivers
win\gcl_vk\build_vk.cmd
win\gcl_intel_kmd\build_intel_kmd.cmd
win\gcl_amd_kmd\build_amd_kmd.cmd
```

### 1.4 Bind a GPU to GCL6 (`bind_pci.exe`)

First, inspect your GPU's PnP Hardware ID (e.g. `PCI\VEN_10DE&DEV_2204&SUBSYS_87B51043&REV_A1` or generic `PCI\VEN_10DE&CC_0300`):

```powershell
Get-PnpDevice -Class Display | Select-Object Status, FriendlyName, InstanceId
```

`bind_pci.exe` wraps `UpdateDriverForPlugAndPlayDevicesA(..., INSTALLFLAG_FORCE, ...)` and takes `<HardwareID> <FullPathToInf>`:

```cmd
REM Bind NVIDIA display/compute GPU to WDDM 3.x driver (recommended for Resolve / GUI + CUDA)
win\gcl_kmdf\bind_pci.exe "PCI\VEN_10DE&CC_0300" "E:\gpu-compute-lab\win\gcl_wddm\gcl_wddm.inf"

REM OR bind a specific GPU Hardware ID to headless Compute KMDF
win\gcl_kmdf\bind_pci.exe "PCI\VEN_10DE&DEV_2204&SUBSYS_87B51043&REV_A1" "E:\gpu-compute-lab\win\gcl_kmdf\gcl_kmdf.inf"
```

Expected output: `BIND_PCI_OK reboot=0` (if `reboot=1`, reboot to finish driver handoff).

### 1.5 Run Unmodified Applications (`gcl_run.exe`)

`gcl_run.exe` starts any target executable suspended, injects `gcl_redirect.dll`, and transparently redirects `nvcuda.dll`, `nvEncodeAPI64.dll`, `nvcuvid.dll`, `nvml.dll`, and `nvapi64.dll` to GCL6 without modifying `C:\Windows\System32`:

```cmd
REM Run a CUDA CLI app (e.g., llama-bench, Blender, Hashcat)
win\gcl_kmdf\gcl_run.exe "C:\path\to\app.exe" --arg1 --arg2

REM Run DaVinci Resolve Studio with GCL6 WDDM + CUDA + NVDEC/NVENC
win\gcl_kmdf\gcl_run.exe "C:\Program Files\Blackmagic Design\DaVinci Resolve\Resolve.exe"
```

Optional environment variables supported by `gcl_redirect.dll` / `nvcuda.dll`:
- `GCL6_GL_ICD=1` — opt-in OpenGL redirection to `gcl_gl_icd.dll` (native `opengl32.dll` stays untouched by default).
- `GCL6_VK_ICD=1` — opt-in Vulkan redirection to `gcl_vk_icd.dll` (native `vulkan-1.dll` stays untouched by default).
- `GCL6_PTX_CUTLASS_OPT=0|1|2` — PTX-JIT optimizer (`0`=off, `1`=force `cutlass_` prefix, `2`=spill-guarded per-kernel ELF64 comparator).
- `GCL6_REDIR_LOG=1` / `GCL6_REDIR_LOG_FILE=<path>` — trace redirected DLL loads.

### 1.6 Restore the Native NVIDIA Driver

Locate the OEM NVIDIA display `.inf` in the Windows Driver Store and rebind with `bind_pci.exe` (or via **Device Manager → Update driver → Browse my computer → Let me pick**):

```powershell
# Find the installed NVIDIA Display Driver INF in the driver store
pnputil /enum-drivers | Select-String -Context 2,4 "nv_dispig.inf|nv_dispi.inf"
```

Then rebind using the full DriverStore path to `nv_dispig.inf` (or `nv_dispi.inf`):

```cmd
win\gcl_kmdf\bind_pci.exe "PCI\VEN_10DE&DEV_2204&SUBSYS_87B51043&REV_A1" "C:\Windows\System32\DriverStore\FileRepository\nv_dispig.inf_amd64_<hash>\nv_dispig.inf"
```

---

## 2. Linux Setup (x86_64)

On Linux, GCL6 provides native out-of-tree kernel modules (`gcl_kmd.ko`, `gcl_xe_kmd.ko`, `gcl_amd_kmd.ko`) and user-mode shared libraries (`libcuda.so.1`, `libnvidia-ml.so.1`).

### 2.1 Prerequisites

Install kernel headers, GCC, make, Python 3, and Rust with the bare-metal `x86_64-unknown-none` target (required by `linux/kmd/Makefile` to compile `#![no_std]` `kernel/policy.rs`):

```bash
# Ubuntu / Debian
sudo apt-get update
sudo apt-get install -y build-essential linux-headers-$(uname -r) python3 curl pkg-config

# Rust toolchain + x86_64-unknown-none target for kernel policy compilation
rustup target add x86_64-unknown-none
```

### 2.2 Build Kernel Modules & User-Mode Libraries

> **Path Note:** `linux/kmd/build.sh` defaults to `REPO_ROOT="/mnt/epyc4tb/gpu-compute-lab"` and `OUT_DIR="/mnt/epyc4tb/Temp/linux_build"` (and `build_libcuda.sh` / `build_libnvml.sh` also copy artifacts to `/mnt/epyc4tb/Temp/linux_build`). If your clone is at a different path, update `REPO_ROOT` and `OUT_DIR` at the top of `linux/kmd/build.sh` (or pick up the staged outputs directly from `/tmp/gcl_kmd_build/gcl_kmd.ko` and `/tmp/gcl_libcuda_build/libcuda.so.1`).

```bash
# 1. NVIDIA Compute KMD (builds /tmp/gcl_kmd_build/gcl_kmd.ko)
bash linux/kmd/build.sh

# 2. CUDA Driver API shared library (builds /tmp/gcl_libcuda_build/libcuda.so.1 + libcuda.so)
bash linux/libcuda/build_libcuda.sh

# 3. NVML telemetry shared library (builds libnvidia-ml.so.1 + libnvidia-ml.so)
bash linux/libnvml/build_libnvml.sh

# 4. Optional: Intel Xe KMD (builds linux/intel_kmd/gcl_xe_kmd.ko)
make -C linux/intel_kmd

# 5. Optional: AMD GFX KMD (builds linux/amd_kmd/gcl_amd_kmd.ko)
make -C linux/amd_kmd
```

### 2.3 Unbind Vendor Drivers & Load GCL6 Modules

Identify the target GPU's PCI BDF (for example, `0000:c1:00.0`):

```bash
lspci -Dnn | grep -iE 'nvidia|vga|3d|display'
```

Unbind the existing `nvidia` or `nouveau` driver from the target GPU(s) (or unload the module if no display is attached to it):

```bash
# Option A: Unbind a single GPU by BDF (keeps other GPUs untouched)
BDF="0000:c1:00.0"
if [ -e "/sys/bus/pci/devices/$BDF/driver/unbind" ]; then
    echo "$BDF" | sudo tee "/sys/bus/pci/devices/$BDF/driver/unbind"
fi

# Option B: Unload vendor modules completely (headless compute hosts)
sudo rmmod nvidia_drm nvidia_modeset nvidia_uvm nvidia 2>/dev/null || true
sudo rmmod nouveau 2>/dev/null || true
```

Load `gcl_kmd.ko` (optionally filtering to specific PCI BDFs with `bdf=` and `peer_bdf=`):

```bash
# Bind all compatible NVIDIA GPUs
sudo insmod /tmp/gcl_kmd_build/gcl_kmd.ko

# OR bind only specific GPU(s) (single BDF, comma-separated list, or primary + peer)
sudo insmod /tmp/gcl_kmd_build/gcl_kmd.ko bdf=0000:c1:00.0 peer_bdf=0000:c2:00.0

# Verify device node creation (/dev/gcl0, /dev/gcl1, ...)
ls -la /dev/gcl*
dmesg | grep -i gcl_kmd | tail -n 10
```

For Intel Xe or AMD GFX GPUs, unbind `xe`/`i915` or `amdgpu` from the target BDF and load the matching module:

```bash
sudo insmod linux/intel_kmd/gcl_xe_kmd.ko   # exposes /dev/gcl_xe0, /dev/gcl_xe1, ...
sudo insmod linux/amd_kmd/gcl_amd_kmd.ko    # exposes /dev/gcl_amd0, /dev/gcl_amd1, ...
```

If running CUDA applications as a non-root user, grant access to the device node(s):

```bash
sudo chmod 666 /dev/gcl*
```

### 2.4 Run CUDA & NVML Applications on Linux

Point `LD_LIBRARY_PATH` to the directory containing GCL6's `libcuda.so.1` and `libnvidia-ml.so.1` (for example `/tmp/gcl_libcuda_build` or your chosen output directory):

```bash
export LD_LIBRARY_PATH="/tmp/gcl_libcuda_build:/path/to/libnvml_dir:${LD_LIBRARY_PATH:-}"

# Verify library resolution
ldd /path/to/cuda_app | grep -E 'libcuda|libnvidia-ml'

# Run any CUDA application
/path/to/cuda_app --args
```

### 2.5 Unload GCL6 & Restore Native Linux Driver

```bash
sudo rmmod gcl_kmd
# Re-probe native driver
sudo modprobe nvidia   # or: sudo modprobe nouveau
```

---

## 3. Windows vs. Linux Feature Parity Matrix

| Capability / Component | Windows 10/11 | Linux (x86_64) | Notes |
|---|---|---|---|
| **NVIDIA Compute KMD** (`gcl_kmdf.sys` / `gcl_kmd.ko`) | ✅ Supported | ✅ Supported | Shared `#![no_std]` Rust `kernel/policy.rs` + `gcl_hw.c`; exposes `/dev/gclN` on Linux with zero-syscall `mmap` doorbell |
| **CUDA Driver API** (`nvcuda.dll` / `libcuda.so.1`) | ✅ Supported | ✅ Supported | Shared `gcl_cuda_rs` core: ELF64/fatbin, QMD v3, streams, events, VMM, CUDA Graphs, UVA, PTX-JIT |
| **Direct BAR1 Multi-GPU P2P** | ✅ Supported | ✅ Supported | `cuDeviceCanAccessPeer=1`, async GPU-only BAR1 peer copies (`24.5–26.3 GB/s` on PCIe 4.0 ×16) |
| **NVML Telemetry** (`nvml.dll` / `libnvidia-ml.so.1`) | ✅ Supported | ✅ Supported | Shared `gcl_nvml_rs` core |
| **Intel Xe KMD** (`gcl_intel_kmd.sys` / `gcl_xe_kmd.ko`) | ✅ Supported | ✅ Supported | Exposes `/dev/gcl_xeN` on Linux; Alchemist / Battlemage (Xe2) / Data Center Max / Xe3P |
| **AMD GFX KMD** (`amd_kmd.sys` / `gcl_amd_kmd.ko`) | ✅ Supported | ✅ Supported | Exposes `/dev/gcl_amdN` on Linux; RDNA3 / RDNA4 / CDNA3 |
| **Unmodified App Redirection** | ✅ `gcl_run.exe` + `gcl_redirect.dll` | ✅ `LD_LIBRARY_PATH` | No system library replacement required on either OS |
| **Display Driver (WDDM 3.x / DRM-KMS)** | ✅ Supported (`gcl_wddm.sys` + `gcl_umd.dll`) | ❌ Not yet | Windows-first; Linux DRM/KMS display path is not implemented |
| **OpenGL 4.5 ICD** (`gcl_gl_icd.dll`) | ✅ Supported (`GCL6_GL_ICD=1` / WDDM INF) | ❌ Not yet | Windows-first |
| **Vulkan 1.3 ICD + WSI** (`gcl_vk_icd.dll`) | ✅ Supported (`GCL6_VK_ICD=1`) | ❌ Not yet | Windows-first |
| **NVAPI64** (`nvapi64.dll`) | ✅ Supported | N/A | Windows-specific API |
| **NVENC / NVDEC Video** (`nvEncodeAPI64.dll`, `nvcuvid.dll`) | ✅ Supported (`gcl_video_rs`) | ❌ Not yet | Windows-first |
| **DaVinci Resolve Studio 21 GUI + 4K Pipeline** | ✅ Verified (`01:59` vs `03:41` native, `1.85×` faster) | ❌ Not yet | Depends on WDDM/OpenGL + NVDEC/NVENC (Windows-first) |
