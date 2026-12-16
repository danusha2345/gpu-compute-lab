#requires -Version 5.1
param(
    [Parameter(Mandatory)]
    [string] $Pci,
    [switch] $VmmOnly,
    [switch] $TimelineOnly,
    [switch] $UniversalOnly,
    [switch] $VulkanOnly
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (@(@($VmmOnly,$TimelineOnly,$UniversalOnly,$VulkanOnly) | Where-Object { $_.IsPresent }).Count -gt 1) { throw 'Choose one test mode' }
. (Join-Path $PSScriptRoot 'gpu-idle.ps1')
$bdf = Resolve-SmokePci $Pci $env:GCL_REQUIRE_PCI
$script:smokeGpuUuid = $null
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$gcl = (Resolve-Path -LiteralPath (Join-Path $root 'target\release\gcl.exe')).Path
$smi = (Get-Command nvidia-smi.exe -CommandType Application | Select-Object -First 1).Source
$run = 'gpu-{0}-{1}' -f [DateTime]::UtcNow.ToString('yyyyMMddTHHmmssZ'), [guid]::NewGuid().ToString('N')
$folder = New-Item -ItemType Directory -Path (Join-Path $root "results\$run")
$inv = [Globalization.CultureInfo]::InvariantCulture
Write-Host "Evidence directory: $($folder.FullName)"

function Invoke-GpuTool([string]$Label, [string]$Tool, [string]$Arguments, [int]$Seconds = 15) {
    $base = Join-Path $folder.FullName $Label
    $p = New-Object System.Diagnostics.Process
    $p.StartInfo.FileName = $Tool
    $p.StartInfo.Arguments = $Arguments
    $p.StartInfo.WorkingDirectory = $root
    $p.StartInfo.UseShellExecute = $false
    $p.StartInfo.CreateNoWindow = $true
    $p.StartInfo.RedirectStandardOutput = $true
    $p.StartInfo.RedirectStandardError = $true
    # Recheck the address inside the child, even if driver enumeration changes.
    $p.StartInfo.EnvironmentVariables['GCL_REQUIRE_PCI'] = $bdf
    try {
        if (-not $p.Start()) { throw "Cannot start $Tool" }
        $out = $p.StandardOutput.ReadToEndAsync()
        $err = $p.StandardError.ReadToEndAsync()
        $done = $p.WaitForExit(1000 * $Seconds)
        if (-not $done) {
            $p.Kill()
            if (-not $p.WaitForExit(5000)) { throw "$Label timed out and did not exit" }
        }
        $stdout = $out.GetAwaiter().GetResult()
        $stderr = $err.GetAwaiter().GetResult()
        [IO.File]::WriteAllText("$base.stdout", $stdout)
        [IO.File]::WriteAllText("$base.stderr", $stderr)
        "{0:o} {1} {2} {3} exit={4} timed_out={5}" -f [DateTime]::UtcNow, $Label, $Tool, $Arguments, $p.ExitCode, (!$done) |
            Add-Content -Path (Join-Path $folder.FullName 'commands.txt') -Encoding UTF8
        if (-not $done) { throw "$Label timed out after $Seconds seconds" }
        if ($p.ExitCode -ne 0) { throw "$Label failed ($($p.ExitCode)): $stderr $stdout" }
        return [pscustomobject]@{ stdout = $stdout; stderr = $stderr }
    } finally {
        $p.Dispose()
    }
}

function Get-GpuMedian([double[]]$Samples) {
    if ($Samples.Count -ne 20) { throw 'Expected 20 observations' }
    $sorted = @($Samples | Sort-Object)
    return [math]::Round(($sorted[9] + $sorted[10]) / 2, 4)
}

function Measure-GpuPairs([int]$Words, [int]$Steps) {
    $label = "compare-$Words-$Steps"
    $index = Find-GpuIndex $label 'cuda'
    Assert-GpuIdle $label
    $result = Invoke-GpuTool $label $gcl "compare $index $Words $Steps 20" 120
    if ($result.stderr -notmatch '(?m)^PASS pairs=20 warmup=0 recapture_steps=1\r?$') {
        throw "$label failed graph recapture validation"
    }
    $lines = $result.stdout.Trim() -split '\r?\n'
    if ($lines.Count -ne 43 -or $lines[0] -cne 'pair,order,mode,words,steps,wall_us,device_us,verified_words') {
        throw "$label wrong output length or CSV header"
    }
    $wall = @{ Direct = @(); Graph = @() }
    $device = @{ Direct = @(); Graph = @() }
    $speedup = @()
    for ($pair = 0; $pair -le 20; ++$pair) {
        $modes = @('Direct', 'Graph')
        if ($pair -gt 0 -and $pair % 2 -eq 0) { $modes = @('Graph', 'Direct') }
        for ($order = 0; $order -lt 2; ++$order) {
            $mode = $modes[$order]
            $row = $lines[1 + $pair * 2 + $order]
            $pattern = "^$pair,$order,$mode,$Words,$Steps," + '(\d+\.\d+),(\d+\.\d+),' + $Words + '$'
            if ($row -cnotmatch $pattern) { throw "$label unexpected row: $row" }
            $us = [double]::Parse($Matches[1], $inv)
            $gpuUs = [double]::Parse($Matches[2], $inv)
            if ($us -le 0 -or $gpuUs -le 0) { throw "$label invalid times: $row" }
            if ($pair -eq 0) { continue }
            $wall[$mode] += $us
            $device[$mode] += $gpuUs
        }
        if ($pair -ne 0) { $speedup += ($wall.Direct[-1] / $wall.Graph[-1] - 1) * 100 }
    }
    return [pscustomobject]@{
        words = $Words; steps = $Steps; pairs = 20
        direct_wall_us = Get-GpuMedian $wall.Direct
        graph_wall_us = Get-GpuMedian $wall.Graph
        direct_device_us = Get-GpuMedian $device.Direct
        graph_device_us = Get-GpuMedian $device.Graph
        paired_graph_speedup_pct = Get-GpuMedian $speedup
    }
}

$hash = (Get-FileHash -LiteralPath $gcl -Algorithm SHA256).Hash
Assert-GpuIdle 'initial'
if ($UniversalOnly -or $VulkanOnly) {
    # NVIDIA lab host only. The CLI itself also runs without nvidia-smi.
    $sample = (Resolve-Path -LiteralPath (Join-Path $root 'target\release\examples\portable.exe')).Path
    $sampleHash = (Get-FileHash -LiteralPath $sample -Algorithm SHA256).Hash
    $rows = [ordered]@{}
    $modes = @('auto','opencl','cuda')
    if ($VulkanOnly) { $modes = @('vulkan') }
    foreach ($mode in $modes) {
        $label = "universal-$mode"
        Assert-GpuIdle $label
        $runResult = Invoke-GpuTool $label $gcl "universal $bdf $mode" 60
        $pattern = '^PASS universal pci=' + [regex]::Escape($bdf) + ' backend=(opencl|cuda|vulkan) index=\d+ copies=18 payload_bytes=6912 checked_bytes=9600 compute_runs=3 compute_words=12291$'
        if ($runResult.stdout.Trim() -notmatch $pattern) { throw "Invalid $label readback" }
        if ($mode -ne 'auto' -and $Matches[1] -ne $mode) { throw "Wrong backend for $label" }
        $chosen = $Matches[1]
        $rows[$mode] = $runResult.stdout.Trim()
        Start-Sleep -Seconds 2
        Assert-GpuIdle "portable-$mode"
        $extra = Invoke-GpuTool "portable-$mode" $sample "$bdf $mode" 60
        if ($extra.stdout.Trim() -cne "PASS portable pci=$bdf backend=$chosen words=196611 checksum=3afbbf10ef3e0adb") {
            throw "Portable kernel verification failed on $mode"
        }
        $rows["portable-$mode"] = $extra.stdout.Trim()
        Start-Sleep -Seconds 2
    }
    if ($VulkanOnly) {
        Assert-GpuIdle 'tune'
        $tuned = Invoke-GpuTool 'tune' $gcl "tune $bdf" 60
        $lines = @($tuned.stdout.Trim() -split '\r?\n')
        $pciField = ' pci=' + [regex]::Escape($bdf) + ' '
        if ($lines.Count -ne 3 -or $lines[0] -notmatch $pciField -or
            $lines[0] -notmatch ' table_words=262148 calibration_words=(524296|1048592|1572888|2097184) medians_ns=.+ selected=(32|64|128|256)$' -or
            $lines[1] -notmatch $pciField -or $lines[1] -notmatch ' backend=vulkan jobs=16 ' -or
            $lines[2] -cne 'PASS tune devices=1 batches=2 jobs=16 checked_words=1048592 peak_host_calls=1 checksum=d6c23da6c2cba774') {
            throw "Incomplete Vulkan calibration: $($tuned.stdout)"
        }
        $rows['tune'] = $lines
    }
    if ((Get-FileHash -LiteralPath $gcl -Algorithm SHA256).Hash -ne $hash) { throw 'Binary changed during run' }
    if ((Get-FileHash -LiteralPath $sample -Algorithm SHA256).Hash -ne $sampleHash) { throw 'Example changed during run' }
    $report = [pscustomobject]@{status='PASS'; pci=$bdf; executable_sha256=$hash; example_sha256=$sampleHash; runs=$rows} | ConvertTo-Json -Depth 4
    [IO.File]::WriteAllText((Join-Path $folder.FullName 'summary.json'), $report)
    Write-Output $report
    return
}
if ($TimelineOnly) {
    $index = Find-GpuIndex 'timeline' 'cuda'
    Assert-GpuIdle 'timeline'
    $test = Invoke-GpuTool 'timeline' $gcl "timeline $index" 45
    if ($test.stdout.Trim() -notmatch '^PASS timeline .+ streams=2 slots=4 batches_per_mode=4 event_only=16 memops32_v2=16 rollovers=1 d2d_copies=32 verified_bytes=524288 cleanup=ok$') {
        throw "Timeline verification incomplete: $($test.stdout)"
    }
    Start-Sleep -Seconds 2
    $index = Find-GpuIndex 'crossing' 'cuda'
    Assert-GpuIdle 'crossing'
    $crossing = Invoke-GpuTool 'crossing' $gcl "crossing $index" 45
    if ($crossing.stdout.Trim() -notmatch '^PASS crossing .+ granule_bytes=(\d+) handles=4 streams=2 d2d_copies=18 split_copies=2 payload_bytes=6912 verified_bytes=9600 cleanup=ok$' -or [long]$Matches[1] -lt 4096) {
        throw "Crossing verification incomplete: $($crossing.stdout)"
    }
    if ((Get-FileHash -LiteralPath $gcl -Algorithm SHA256).Hash -ne $hash) { throw 'Binary changed during run' }
    $report = [pscustomobject]@{
        status = 'PASS'; pci = $bdf; executable_sha256 = $hash; result = $test.stdout.Trim(); crossing = $crossing.stdout.Trim()
    } | ConvertTo-Json
    [IO.File]::WriteAllText((Join-Path $folder.FullName 'summary.json'), $report)
    Write-Output $report
    return
}
if ($VmmOnly) {
    $index = Find-GpuIndex 'vmm' 'cuda'
    Assert-GpuIdle 'vmm'
    $test = Invoke-GpuTool 'vmm' $gcl "vmm $index" 45
    if ($test.stdout.Trim() -notmatch '^PASS vmm .+ granule_bytes=(\d+) handles=2 va_ranges=1 maps=4 streams=2 event_waits=2 verified_bytes=(\d+) cleanup=ok$') {
        throw "VMM verification incomplete: $($test.stdout)"
    }
    if ([long]$Matches[1] -lt 4096 -or [long]$Matches[2] -ne (4 * [long]$Matches[1])) {
        throw 'VMM verification length mismatch'
    }
    $granule = [long]$Matches[1]
    Start-Sleep -Seconds 2
    $index = Find-GpuIndex 'compute-vmm' 'cuda'
    Assert-GpuIdle 'compute-vmm'
    $compute = Invoke-GpuTool 'compute-vmm' $gcl "compute-vmm $index" 45
    if ($compute.stdout.Trim() -notmatch '^PASS compute-vmm .+ granule_bytes=(\d+) handles=2 va_ranges=1 maps=4 streams=2 event_waits=4 kernels=12 cpu_checks=6 verified_bytes=(\d+) cleanup=ok$') {
        throw "VMM compute verification incomplete: $($compute.stdout)"
    }
    if ([long]$Matches[1] -ne $granule -or [long]$Matches[2] -ne (6 * $granule)) {
        throw 'VMM compute length mismatch'
    }
    if ((Get-FileHash -LiteralPath $gcl -Algorithm SHA256).Hash -ne $hash) { throw 'Binary changed during run' }
    $report = [pscustomobject]@{
        status = 'PASS'; pci = $bdf; executable_sha256 = $hash; result = $test.stdout.Trim(); compute = $compute.stdout.Trim()
    } | ConvertTo-Json
    [IO.File]::WriteAllText((Join-Path $folder.FullName 'summary.json'), $report)
    Write-Output $report
    return
}
foreach ($backend in 'cuda', 'opencl') {
    $label = "check-$backend"
    $index = Find-GpuIndex $label $backend
    Assert-GpuIdle $label
    $check = Invoke-GpuTool $label $gcl "check $backend $index" 90
    $pass = "PASS backend=$backend index=$index runs=15 words_checked=198918"
    if (($check.stdout.Trim() -split '\r?\n')[-1] -cne $pass) { throw "Missing result: $pass" }
    Write-Host $pass
    Start-Sleep -Seconds 2
}
$small = Measure-GpuPairs 65537 64
Start-Sleep -Seconds 2
$large = Measure-GpuPairs 4194305 8
if ((Get-FileHash -LiteralPath $gcl -Algorithm SHA256).Hash -ne $hash) { throw 'Binary changed during run' }
$report = [pscustomobject]@{
    status = 'PASS'; pci = $bdf; executable_sha256 = $hash
    warmup_excluded = 0; medians = @($small, $large)
} | ConvertTo-Json -Depth 4
[IO.File]::WriteAllText((Join-Path $folder.FullName 'summary.json'), $report)
Write-Output $report
