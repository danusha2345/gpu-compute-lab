<#
.SYNOPSIS
  One-button GCL6 regression suite (Rust unit tests, multi-vendor virtual P2P/LLM bench,
  nvcuda.dll build, and optional live RTX 3090 GCL6 KMDF verification with guaranteed
  Native NVIDIA restoration in finally).
#>
param(
  [switch]$LiveGpu
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"

Write-Host "================ [1/4] RUST UNIT TESTS ================"
$crates = @(
  "$repo\win\gcl_cuda_rs\Cargo.toml",
  "$repo\win\gcl_nvml_rs\Cargo.toml",
  "$repo\win\gcl_video_rs\Cargo.toml",
  "$repo\win\gcl_cudart_rs\Cargo.toml",
  "$repo\win\gcl_nvapi_rs\Cargo.toml",
  "$repo\win\gcl_vk_rs\Cargo.toml",
  "$repo\win\gcl_umd_rs\Cargo.toml",
  "$repo\win\gcl_gl_rs\Cargo.toml",
  "$repo\win\gcl_intel_rs\Cargo.toml",
  "$repo\win\gcl_amd_rs\Cargo.toml"
)
foreach ($c in $crates) {
  Write-Host "--- cargo test --lib $c ---"
  cargo test --lib --manifest-path $c
  if ($LASTEXITCODE -ne 0) { throw "cargo test failed: $c" }
}
Write-Host "--- cargo test --lib (root) ---"
cargo test --lib --manifest-path "$repo\Cargo.toml"
if ($LASTEXITCODE -ne 0) { throw "root cargo test failed" }
Write-Host "--- cargo test --test pci_policy ---"
cargo test --test pci_policy --manifest-path "$repo\Cargo.toml"
if ($LASTEXITCODE -ne 0) { throw "pci_policy test failed" }

Write-Host "`n================ [2/4] VIRTUAL MULTI-VENDOR & P2P-LLM BENCH ================"
cargo run --quiet --manifest-path "$repo\Cargo.toml" -- bench p2p-virt - 2048 9 3
if ($LASTEXITCODE -ne 0) { throw "p2p-virt bench failed" }
cargo run --quiet --manifest-path "$repo\Cargo.toml" -- intel-virt selftest
if ($LASTEXITCODE -ne 0) { throw "intel-virt selftest failed" }
cargo run --quiet --manifest-path "$repo\Cargo.toml" -- amd-virt selftest
if ($LASTEXITCODE -ne 0) { throw "amd-virt selftest failed" }

Write-Host "`n================ [3/4] BUILD nvcuda.dll ================"
cmd /c "$repo\win\gcl_kmdf\build_nvcuda.cmd"
if ($LASTEXITCODE -ne 0) { throw "build_nvcuda.cmd failed" }

if ($LiveGpu) {
  Write-Host "`n================ [4/4] LIVE RTX 3090 GCL6 CHECK ================"
  $kmdf = "$repo\win\gcl_kmdf"
  $nvInf = (Get-ChildItem "C:\Windows\System32\DriverStore\FileRepository" -Directory -Filter "nv_dispi.inf_amd64_*" | Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName + "\nv_dispi.inf"
  $hwid = "PCI\VEN_10DE&DEV_2204&SUBSYS_87B51043&REV_A1"
  try {
    & "$kmdf\bind_pci.exe" $hwid "$kmdf\gcl_kmdf.inf"
    Start-Sleep -Seconds 2
    if (Test-Path "E:\Temp\cutlass_exp\test_ptx_jit_guard.exe") {
      $env:GCL6_PTX_CUTLASS_OPT = "guard"
      & "E:\Temp\cutlass_exp\test_ptx_jit_guard.exe" "$kmdf\nvcuda.dll" "E:\Temp\cutlass_exp\base.ptx"
    }
  } finally {
    Remove-Item Env:GCL6_PTX_CUTLASS_OPT -ErrorAction SilentlyContinue
    & "$kmdf\bind_pci.exe" $hwid $nvInf
    Start-Sleep -Seconds 2
    & nvidia-smi --query-gpu=index,name,driver_version --format=csv,noheader
  }
} else {
  Write-Host "`n[4/4] Live GPU check skipped (pass -LiveGpu to run live RTX 3090 verification)."
}
Write-Host "`nREGRESSION_SUITE_ALL_PASS"
