<#
.SYNOPSIS
    Safe interactive & CLI installer / Native NVIDIA rollback script for GCL6 v3.0.0 (WDDM 3.0.0.0 / KMDF) on Windows.

.DESCRIPTION
    Discovers NVIDIA GPUs (PCI\VEN_10DE) via PnP/CIM, inspects active drivers and Windows test-signing state,
    backs up original Native NVIDIA INF paths before switching, binds GCL6 WDDM 3.0.0.0 (gcl_wddm.inf) or
    Compute KMDF (gcl_kmdf.inf) via bind_pci.exe, and cleanly restores the original Native NVIDIA driver.

.PARAMETER Action
    Operation to perform: install, restore, status, or interactive (default: interactive).

.PARAMETER Mode
    GCL6 Windows driver mode when installing: wddm (default, gcl_wddm.sys 3.0.0.0) or kmdf (gcl_kmdf.sys).

.PARAMETER HardwareId
    Optional specific PnP Hardware ID (e.g. "PCI\VEN_10DE&DEV_2204&SUBSYS_87B51043&REV_A1" or "PCI\VEN_10DE&CC_0300").
    If omitted, applies to all discovered NVIDIA GPUs (or prompts in interactive mode).

.PARAMETER RepoRoot
    Optional path to the gpu-compute-lab repository root. Auto-detected relative to this script by default.

.PARAMETER BackupFile
    Path to store/read the original Native NVIDIA INF backup JSON. Defaults to "$env:ProgramData\GCL6\driver_backup.json".

.PARAMETER NativeInfPath
    Optional explicit path to a Native NVIDIA INF (nv_dispig.inf / nv_dispi.inf) for -Action restore.

.PARAMETER DryRun
    Preview all actions without modifying drivers, files, or backups.

.PARAMETER Force
    Skip confirmation prompts during non-interactive install/restore.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\install_windows.ps1 -Action status -DryRun
.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\install_windows.ps1 -Action install -DryRun
.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\install_windows.ps1 -Action install
.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\install_windows.ps1 -Action restore
#>
[CmdletBinding()]
param(
    [ValidateSet('install', 'restore', 'status', 'interactive')]
    [string]$Action = 'interactive',

    [ValidateSet('wddm', 'kmdf')]
    [string]$Mode = 'wddm',

    [string]$HardwareId = '',

    [string]$RepoRoot = '',

    [string]$BackupFile = "$env:ProgramData\GCL6\driver_backup.json",

    [string]$NativeInfPath = '',

    [switch]$DryRun,

    [switch]$Force
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Write-Info {
    param([string]$Message)
    Write-Host "[GCL6] $Message" -ForegroundColor Cyan
}

function Write-Ok {
    param([string]$Message)
    Write-Host "[ OK ] $Message" -ForegroundColor Green
}

function Write-Warn {
    param([string]$Message)
    Write-Host "[WARN] $Message" -ForegroundColor Yellow
}

function Write-Err {
    param([string]$Message)
    Write-Host "[ERR ] $Message" -ForegroundColor Red
}

function Test-IsAdministrator {
    try {
        $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
        $principal = New-Object Security.Principal.WindowsPrincipal($identity)
        return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    } catch {
        return $false
    }
}

function Resolve-RepoRoot {
    param([string]$ExplicitRoot)
    if (-not [string]::IsNullOrWhiteSpace($ExplicitRoot)) {
        return (Resolve-Path -LiteralPath $ExplicitRoot).Path
    }
    if (-not [string]::IsNullOrWhiteSpace($PSScriptRoot)) {
        return (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
    }
    return (Get-Location).Path
}

function Get-DriverStoreInfPath {
    param([string]$InfName)
    if ([string]::IsNullOrWhiteSpace($InfName)) {
        return $null
    }
    $repoDir = Join-Path $env:SystemRoot 'System32\DriverStore\FileRepository'
    if (-not (Test-Path -LiteralPath $repoDir)) {
        return $null
    }
    # If oemXX.inf was passed, resolve its original INF name via pnputil
    $targetBase = $InfName
    if ($InfName -match '^oem\d+\.inf$') {
        try {
            $pnpOut = & pnputil.exe /enum-drivers 2>$null
            $inBlock = $false
            foreach ($line in $pnpOut) {
                if ($line -match "Published Name\s*:\s*$([regex]::Escape($InfName))\b") {
                    $inBlock = $true
                    continue
                }
                if ($inBlock -and $line -match 'Original Name\s*:\s*(\S+)') {
                    $targetBase = $Matches[1]
                    break
                }
                if ($inBlock -and $line -match '^\s*$') {
                    $inBlock = $false
                }
            }
        } catch {
            # Ignore pnputil lookup errors
        }
    }

    $candidates = @(Get-ChildItem -Path $repoDir -Directory -Filter "$targetBase*" -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending)
    foreach ($dir in $candidates) {
        $full = Join-Path $dir.FullName $targetBase
        if (Test-Path -LiteralPath $full) {
            return $full
        }
    }
    return $null
}

function Find-NativeNvidiaInfInDriverStore {
    $repoDir = Join-Path $env:SystemRoot 'System32\DriverStore\FileRepository'
    if (-not (Test-Path -LiteralPath $repoDir)) {
        return $null
    }
    foreach ($pattern in @('nv_dispig.inf', 'nv_dispi.inf', 'nv_dispwi.inf', 'nvdmwi.inf', 'nvlti.inf')) {
        $dirs = @(Get-ChildItem -Path $repoDir -Directory -Filter "$pattern*" -ErrorAction SilentlyContinue |
            Sort-Object LastWriteTime -Descending)
        foreach ($d in $dirs) {
            $inf = Join-Path $d.FullName $pattern
            if (Test-Path -LiteralPath $inf) {
                return $inf
            }
        }
    }
    return $null
}

function Get-NvidiaGpuDevices {
    $results = @()
    $signedDrivers = @{}
    try {
        $cimDrivers = Get-CimInstance -ClassName Win32_PnPSignedDriver -ErrorAction SilentlyContinue |
            Where-Object { $_.DeviceID -like 'PCI\VEN_10DE*' }
        foreach ($drv in $cimDrivers) {
            if ($drv.DeviceID) {
                $signedDrivers[$drv.DeviceID.ToUpperInvariant()] = $drv
            }
        }
    } catch {
        # Fallback if CIM query is restricted
    }

    $pnpDevices = @()
    try {
        $pnpDevices = @(Get-PnpDevice -PresentOnly -ErrorAction SilentlyContinue |
            Where-Object {
                $_.InstanceId -like 'PCI\VEN_10DE*' -and
                ($_.Class -in @('Display', 'System', '3D Video Controller', 'Unknown') -or
                 $_.InstanceId -match 'VEN_10DE&DEV_')
            })
    } catch {
        $pnpDevices = @()
    }

    foreach ($dev in $pnpDevices) {
        # Filter out HD Audio / USB-C / UCSI sub-functions on NVIDIA cards
        if ($dev.Class -in @('MEDIA', 'USB', 'HIDClass', 'Ports')) {
            continue
        }
        $hwIds = @()
        try {
            $prop = Get-PnpDeviceProperty -InstanceId $dev.InstanceId -KeyName 'DEVPKEY_Device_HardwareIds' -ErrorAction SilentlyContinue
            if ($prop -and $prop.Data) {
                $hwIds = @($prop.Data)
            }
        } catch {
            $hwIds = @()
        }

        # Confirm display/3D GPU via HardwareIds (CC_0300 / CC_0302) or Display class
        $isGpu = ($dev.Class -eq 'Display')
        if (-not $isGpu) {
            foreach ($h in $hwIds) {
                if ($h -match 'CC_0300|CC_0302') {
                    $isGpu = $true
                    break
                }
            }
        }
        if (-not $isGpu) {
            # Also include GPUs currently bound to gcl_kmdf (Class=System)
            if ($dev.FriendlyName -match 'GCL6|NVIDIA|GeForce|RTX|Tesla|Quadro|A100|H100|L40') {
                $isGpu = $true
            }
        }
        if (-not $isGpu) {
            continue
        }

        $key = $dev.InstanceId.ToUpperInvariant()
        $drvInfo = if ($signedDrivers.ContainsKey($key)) { $signedDrivers[$key] } else { $null }
        $infName = if ($drvInfo) { [string]$drvInfo.InfName } else { '' }
        $drvVer = if ($drvInfo) { [string]$drvInfo.DriverVersion } else { '' }
        $provider = if ($drvInfo) { [string]$drvInfo.DriverProviderName } else { '' }
        $primaryHwId = if ($hwIds.Count -gt 0) { $hwIds[0] } else { ($dev.InstanceId -split '\\')[0..1] -join '\' }

        $results += [PSCustomObject]@{
            FriendlyName    = $dev.FriendlyName
            Status          = $dev.Status
            Class           = $dev.Class
            InstanceId      = $dev.InstanceId
            PrimaryHwId     = $primaryHwId
            HardwareIds     = $hwIds
            DriverInfName   = $infName
            DriverStoreInf  = (Get-DriverStoreInfPath -InfName $infName)
            DriverVersion   = $drvVer
            DriverProvider  = $provider
            IsGcl6          = ($provider -match 'GPU Compute Lab|GCL6' -or $dev.FriendlyName -match 'GCL6')
        }
    }

    return $results
}

function Get-TestSigningState {
    try {
        $bcd = & bcdedit.exe /enum '{current}' 2>$null
        if ($LASTEXITCODE -ne 0) {
            return 'Unknown (requires Administrator to query bcdedit)'
        }
        $line = $bcd | Where-Object { $_ -match '^\s*testsigning\s+' } | Select-Object -First 1
        if ($line -match 'Yes') {
            return 'Enabled'
        }
        return 'Disabled'
    } catch {
        return 'Unknown'
    }
}

function Test-Gcl6Certificate {
    try {
        $rootCert = Get-ChildItem -Path 'Cert:\LocalMachine\Root' -ErrorAction SilentlyContinue |
            Where-Object { $_.Subject -like '*GCL6TestCert*' }
        $pubCert = Get-ChildItem -Path 'Cert:\LocalMachine\TrustedPublisher' -ErrorAction SilentlyContinue |
            Where-Object { $_.Subject -like '*GCL6TestCert*' }
        return ($null -ne $rootCert -and $null -ne $pubCert)
    } catch {
        return $false
    }
}

function Get-DriverPackagePaths {
    param(
        [string]$Root,
        [string]$DriverMode
    )
    $bindPci = Join-Path $Root 'win\gcl_kmdf\bind_pci.exe'
    if ($DriverMode -eq 'wddm') {
        $inf = Join-Path $Root 'win\gcl_wddm\gcl_wddm.inf'
        $required = @(
            $inf,
            (Join-Path $Root 'win\gcl_wddm\gcl_wddm.sys'),
            (Join-Path $Root 'win\gcl_wddm\gcl_umd.dll'),
            (Join-Path $Root 'win\gcl_wddm\gcl_gl_icd.dll'),
            (Join-Path $Root 'win\gcl_wddm\gcl_wddm.cat')
        )
    } else {
        $inf = Join-Path $Root 'win\gcl_kmdf\gcl_kmdf.inf'
        $required = @(
            $inf,
            (Join-Path $Root 'win\gcl_kmdf\gcl_kmdf.sys'),
            (Join-Path $Root 'win\gcl_kmdf\gcl_kmdf.cat')
        )
    }

    $missing = @($required | Where-Object { -not (Test-Path -LiteralPath $_) })
    return [PSCustomObject]@{
        Mode        = $DriverMode
        InfPath     = $inf
        BindPciPath = $bindPci
        HasBindPci  = (Test-Path -LiteralPath $bindPci)
        Required    = $required
        Missing     = $missing
    }
}

function Show-Status {
    param(
        [string]$Root,
        [string]$DriverMode,
        [string]$BackupPath
    )
    Write-Host ''
    Write-Host '=== GCL6 v3.0.0 Windows Driver Status ===' -ForegroundColor White
    Write-Info "Repository root : $Root"
    Write-Info "Elevated Admin  : $(Test-IsAdministrator)"
    Write-Info "Test Signing    : $(Get-TestSigningState)"
    Write-Info "GCL6TestCert    : $(if (Test-Gcl6Certificate) { 'Installed (Root + TrustedPublisher)' } else { 'Not found' })"
    Write-Info "Backup file     : $BackupPath ($(if (Test-Path -LiteralPath $BackupPath) { 'Present' } else { 'None' }))"

    $pkg = Get-DriverPackagePaths -Root $Root -DriverMode $DriverMode
    Write-Info "Target mode     : $($pkg.Mode.ToUpperInvariant()) ($($pkg.InfPath))"
    if ($pkg.Missing.Count -eq 0) {
        Write-Ok "Driver package artifacts ready."
    } else {
        Write-Warn "Missing driver artifacts: $($pkg.Missing -join ', ')"
    }
    if ($pkg.HasBindPci) {
        Write-Ok "bind_pci.exe found: $($pkg.BindPciPath)"
    } else {
        Write-Warn "bind_pci.exe not found at $($pkg.BindPciPath) (run win\gcl_kmdf\build.cmd)"
    }

    $nativeInf = Find-NativeNvidiaInfInDriverStore
    Write-Info "Native NVIDIA INF (DriverStore): $(if ($nativeInf) { $nativeInf } else { 'Not found' })"

    Write-Host ''
    Write-Info 'Discovered NVIDIA GPUs (PCI\VEN_10DE):'
    $gpus = @(Get-NvidiaGpuDevices)
    if ($gpus.Count -eq 0) {
        Write-Warn 'No NVIDIA PCI\VEN_10DE GPU devices detected on this machine.'
    } else {
        $idx = 0
        foreach ($g in $gpus) {
            $tag = if ($g.IsGcl6) { 'GCL6' } else { 'Native/Other' }
            Write-Host ("  [{0}] {1} ({2}) [{3}]" -f $idx, $g.FriendlyName, $g.Status, $tag)
            Write-Host ("      InstanceId  : {0}" -f $g.InstanceId)
            Write-Host ("      HardwareId  : {0}" -f $g.PrimaryHwId)
            Write-Host ("      Driver      : {0} | Ver={1} | INF={2}" -f $g.DriverProvider, $g.DriverVersion, $g.DriverInfName)
            if ($g.DriverStoreInf) {
                Write-Host ("      DriverStore : {0}" -f $g.DriverStoreInf)
            }
            $idx++
        }
    }
    Write-Host ''
}

function Save-DriverBackup {
    param(
        [array]$Devices,
        [string]$BackupPath,
        [switch]$IsDryRun
    )
    $fallbackInf = Find-NativeNvidiaInfInDriverStore
    $entries = @()
    foreach ($d in $Devices) {
        $origInf = if (-not $d.IsGcl6 -and $d.DriverStoreInf) { $d.DriverStoreInf } else { $fallbackInf }
        $entries += [PSCustomObject]@{
            InstanceId     = $d.InstanceId
            PrimaryHwId    = $d.PrimaryHwId
            FriendlyName   = $d.FriendlyName
            DriverProvider = $d.DriverProvider
            DriverVersion  = $d.DriverVersion
            DriverInfName  = $d.DriverInfName
            DriverStoreInf = $origInf
            WasGcl6        = $d.IsGcl6
        }
    }

    $payload = [PSCustomObject]@{
        SavedAtUtc     = (Get-Date).ToUniversalTime().ToString('o')
        NativeInfCache = $fallbackInf
        Devices        = $entries
    }

    if ($IsDryRun) {
        Write-Info "[DRY-RUN] Would save original driver backup JSON to: $BackupPath"
        return
    }

    # Avoid overwriting a valid Native NVIDIA backup if GPUs are already on GCL6
    if ((Test-Path -LiteralPath $BackupPath) -and ($Devices | Where-Object { -not $_.IsGcl6 }).Count -eq 0) {
        Write-Info "Existing backup preserved (devices are already bound to GCL6): $BackupPath"
        return
    }

    $dir = Split-Path -Parent $BackupPath
    if (-not [string]::IsNullOrWhiteSpace($dir) -and -not (Test-Path -LiteralPath $dir)) {
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
    }
    $payload | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $BackupPath -Encoding UTF8
    Write-Ok "Saved original driver backup to: $BackupPath"
}

function Invoke-Install {
    param(
        [string]$Root,
        [string]$DriverMode,
        [string]$TargetHwId,
        [string]$BackupPath,
        [switch]$IsDryRun,
        [switch]$SkipConfirm
    )
    if (-not $IsDryRun -and -not (Test-IsAdministrator)) {
        Write-Err 'Installing a Windows kernel driver requires an elevated Administrator PowerShell.'
        Write-Info 'Re-run as Administrator, or pass -DryRun to preview.'
        exit 1
    }

    $pkg = Get-DriverPackagePaths -Root $Root -DriverMode $DriverMode
    if ($pkg.Missing.Count -gt 0) {
        Write-Err "Missing required GCL6 driver files: $($pkg.Missing -join ', ')"
        Write-Info 'Build them first (see docs/INSTALL_WINDOWS_LINUX.md).'
        if (-not $IsDryRun) { exit 1 }
    }
    if (-not $pkg.HasBindPci) {
        Write-Err "bind_pci.exe not found at: $($pkg.BindPciPath)"
        Write-Info 'Build it via win\gcl_kmdf\build.cmd.'
        if (-not $IsDryRun) { exit 1 }
    }

    $ts = Get-TestSigningState
    if ($ts -eq 'Disabled') {
        Write-Warn 'Windows Test Signing is DISABLED. Unsigned/test-signed drivers will be rejected.'
        Write-Warn 'Run as Admin: bcdedit /set testsigning on  (then reboot).'
        if (-not $IsDryRun -and -not $SkipConfirm) {
            $resp = Read-Host 'Continue anyway? [y/N]'
            if ($resp -notin @('y', 'Y', 'yes', 'YES')) {
                Write-Info 'Aborted by user.'
                return
            }
        }
    }

    $gpus = @(Get-NvidiaGpuDevices)
    $hwIdsToBind = @()
    if (-not [string]::IsNullOrWhiteSpace($TargetHwId)) {
        $hwIdsToBind = @($TargetHwId)
    } elseif ($gpus.Count -gt 0) {
        $hwIdsToBind = @($gpus | ForEach-Object { $_.PrimaryHwId } | Select-Object -Unique)
    } else {
        Write-Warn 'No NVIDIA GPUs discovered; falling back to generic Hardware ID PCI\VEN_10DE&CC_0300.'
        $hwIdsToBind = @('PCI\VEN_10DE&CC_0300')
    }

    if ($gpus.Count -gt 0) {
        Save-DriverBackup -Devices $gpus -BackupPath $BackupPath -IsDryRun:$IsDryRun
    }

    Write-Info "Target INF  : $($pkg.InfPath)"
    Write-Info "Hardware IDs: $($hwIdsToBind -join ', ')"

    if (-not $IsDryRun -and -not $SkipConfirm) {
        $ans = Read-Host "Proceed with binding GCL6 $($DriverMode.ToUpperInvariant()) driver? [y/N]"
        if ($ans -notin @('y', 'Y', 'yes', 'YES')) {
            Write-Info 'Installation cancelled.'
            return
        }
    }

    foreach ($hwid in $hwIdsToBind) {
        if ($IsDryRun) {
            Write-Info "[DRY-RUN] Would run: `"$($pkg.BindPciPath)`" `"$hwid`" `"$($pkg.InfPath)`""
        } else {
            Write-Info "Binding $hwid -> $($pkg.InfPath) ..."
            & $pkg.BindPciPath $hwid $pkg.InfPath
            if ($LASTEXITCODE -ne 0) {
                Write-Err "bind_pci.exe failed for $hwid (exit code $LASTEXITCODE)."
                exit $LASTEXITCODE
            }
            Write-Ok "Bound $hwid successfully."
        }
    }

    if (-not $IsDryRun) {
        Write-Ok 'GCL6 installation complete. Run applications via win\gcl_kmdf\gcl_run.exe <app.exe>.'
    }
}

function Invoke-Restore {
    param(
        [string]$Root,
        [string]$TargetHwId,
        [string]$BackupPath,
        [string]$ExplicitNativeInf,
        [switch]$IsDryRun,
        [switch]$SkipConfirm
    )
    if (-not $IsDryRun -and -not (Test-IsAdministrator)) {
        Write-Err 'Restoring the Native NVIDIA driver requires an elevated Administrator PowerShell.'
        Write-Info 'Re-run as Administrator, or pass -DryRun to preview.'
        exit 1
    }

    $bindPci = Join-Path $Root 'win\gcl_kmdf\bind_pci.exe'
    if (-not (Test-Path -LiteralPath $bindPci)) {
        Write-Err "bind_pci.exe not found at: $bindPci"
        if (-not $IsDryRun) { exit 1 }
    }

    $nativeInf = $ExplicitNativeInf
    $hwIds = @()

    if (Test-Path -LiteralPath $BackupPath) {
        try {
            $backup = Get-Content -LiteralPath $BackupPath -Raw | ConvertFrom-Json
            if ([string]::IsNullOrWhiteSpace($nativeInf) -and $backup.NativeInfCache) {
                $nativeInf = [string]$backup.NativeInfCache
            }
            if ([string]::IsNullOrWhiteSpace($TargetHwId) -and $backup.Devices) {
                foreach ($d in @($backup.Devices)) {
                    if ($d.PrimaryHwId) { $hwIds += [string]$d.PrimaryHwId }
                    if ([string]::IsNullOrWhiteSpace($nativeInf) -and $d.DriverStoreInf) {
                        $nativeInf = [string]$d.DriverStoreInf
                    }
                }
            }
            Write-Info "Loaded backup metadata from: $BackupPath"
        } catch {
            Write-Warn "Could not parse backup file ${BackupPath}: $($_.Exception.Message)"
        }
    }

    if ([string]::IsNullOrWhiteSpace($nativeInf) -or -not (Test-Path -LiteralPath $nativeInf)) {
        $nativeInf = Find-NativeNvidiaInfInDriverStore
    }

    if ([string]::IsNullOrWhiteSpace($nativeInf)) {
        Write-Err 'Could not locate a Native NVIDIA INF (nv_dispig.inf / nv_dispi.inf) in Windows DriverStore.'
        Write-Info 'Pass -NativeInfPath "C:\Windows\System32\DriverStore\FileRepository\...\nv_dispig.inf" or restore via Device Manager.'
        if (-not $IsDryRun) { exit 1 }
    }

    if (-not [string]::IsNullOrWhiteSpace($TargetHwId)) {
        $hwIds = @($TargetHwId)
    } elseif ($hwIds.Count -eq 0) {
        $gpus = @(Get-NvidiaGpuDevices)
        $hwIds = @($gpus | ForEach-Object { $_.PrimaryHwId } | Select-Object -Unique)
    }
    if ($hwIds.Count -eq 0) {
        $hwIds = @('PCI\VEN_10DE&CC_0300')
    } else {
        $hwIds = @($hwIds | Select-Object -Unique)
    }

    Write-Info "Restore INF : $nativeInf"
    Write-Info "Hardware IDs: $($hwIds -join ', ')"

    if (-not $IsDryRun -and -not $SkipConfirm) {
        $ans = Read-Host 'Proceed with restoring Native NVIDIA driver? [y/N]'
        if ($ans -notin @('y', 'Y', 'yes', 'YES')) {
            Write-Info 'Restore cancelled.'
            return
        }
    }

    foreach ($hwid in $hwIds) {
        if ($IsDryRun) {
            Write-Info "[DRY-RUN] Would run: `"$bindPci`" `"$hwid`" `"$nativeInf`""
        } else {
            Write-Info "Restoring $hwid -> $nativeInf ..."
            & $bindPci $hwid $nativeInf
            if ($LASTEXITCODE -ne 0) {
                Write-Err "bind_pci.exe failed for $hwid (exit code $LASTEXITCODE)."
                exit $LASTEXITCODE
            }
            Write-Ok "Restored $hwid to Native NVIDIA driver."
        }
    }
}

$resolvedRoot = Resolve-RepoRoot -ExplicitRoot $RepoRoot

switch ($Action) {
    'status' {
        Show-Status -Root $resolvedRoot -DriverMode $Mode -BackupPath $BackupFile
    }
    'install' {
        Invoke-Install -Root $resolvedRoot -DriverMode $Mode -TargetHwId $HardwareId -BackupPath $BackupFile -IsDryRun:$DryRun -SkipConfirm:$Force
    }
    'restore' {
        Invoke-Restore -Root $resolvedRoot -TargetHwId $HardwareId -BackupPath $BackupFile -ExplicitNativeInf $NativeInfPath -IsDryRun:$DryRun -SkipConfirm:$Force
    }
    'interactive' {
        Show-Status -Root $resolvedRoot -DriverMode $Mode -BackupPath $BackupFile
        Write-Host 'Select an action:' -ForegroundColor White
        Write-Host '  [1] Install GCL6 WDDM 3.0.0.0 (recommended)'
        Write-Host '  [2] Install GCL6 Compute KMDF (headless)'
        Write-Host '  [3] Restore Native NVIDIA driver'
        Write-Host '  [4] Exit'
        $choice = Read-Host 'Choice [1-4]'
        switch ($choice) {
            '1' { Invoke-Install -Root $resolvedRoot -DriverMode 'wddm' -TargetHwId $HardwareId -BackupPath $BackupFile -IsDryRun:$DryRun -SkipConfirm:$Force }
            '2' { Invoke-Install -Root $resolvedRoot -DriverMode 'kmdf' -TargetHwId $HardwareId -BackupPath $BackupFile -IsDryRun:$DryRun -SkipConfirm:$Force }
            '3' { Invoke-Restore -Root $resolvedRoot -TargetHwId $HardwareId -BackupPath $BackupFile -ExplicitNativeInf $NativeInfPath -IsDryRun:$DryRun -SkipConfirm:$Force }
            default { Write-Info 'Exiting.' }
        }
    }
}
