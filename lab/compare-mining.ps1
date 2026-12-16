#requires -Version 5.1
# Default: match SHA-256d launch geometry across two paths. -StreamWords:
# compare the same independent client across two memory paths or builds.
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidatePattern('\A[0-9a-fA-F]{4}:[0-9a-fA-F]{2}:[01][0-9a-fA-F]\.[0-7]\z')]
    [string] $Pci,
    [ValidateSet('NvidiaIdle', 'NvidiaDeviceIdle', 'ManualIdle')]
    [string] $Guard = 'NvidiaIdle',
    [ValidateSet(1,3,5,7,9)]
    [int] $Rounds = 5,
    [ValidateRange(1,262144)]
    [int[]] $StreamWords,
    [string] $BaselineLibrary,
    [string] $BinDir = (Join-Path $PSScriptRoot '..\target\release')
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$base = (Resolve-Path -LiteralPath $BinDir).Path
$lib = (Resolve-Path -LiteralPath (Join-Path $base 'gcl_compat.dll')).Path
$examples = if (Test-Path -LiteralPath (Join-Path $base 'examples\vk_compute.exe')) { Join-Path $base 'examples' } else { $base }
$client = (Resolve-Path -LiteralPath (Join-Path $examples 'vk_compute.exe')).Path
$address = $Pci.ToLowerInvariant()
function Confirm-MiningDeviceIdle {
    if ($Guard -ne 'NvidiaDeviceIdle' -and (Get-Process -Name '*miner*','algo-*' -ErrorAction SilentlyContinue)) {
        throw 'A miner process is present'
    }
    if ($Guard -eq 'ManualIdle') { return }
    $gpu = "0000$address"
    $usage = & nvidia-smi.exe -i $gpu --query-gpu=utilization.gpu,memory.used --format=csv,noheader,nounits
    if ($LASTEXITCODE -or $usage -ne '0, 0') { throw "GPU unavailable $gpu ($usage)" }
    $running = & nvidia-smi.exe -i $gpu --query-compute-apps=pid --format=csv,noheader,nounits
    if ($LASTEXITCODE -or $running) { throw "Compute process or failed status on $gpu" }
}
function Compare-Stream([int]$Words, [string]$Other) {
    $durations = @{baseline = @(); auto = @()}
    $oldMode = if ($Other -eq $lib) { 'staged' } else { 'auto' }
    for ($i=0; $i -lt $Rounds; $i++) {
        $order = if ($i % 2) { 'auto','baseline' } else { 'baseline','auto' }
        foreach ($side in $order) {
            $path = if ($side -eq 'baseline') { $Other } else { $lib }
            $env:GCL_MEMORY_MODE = if ($side -eq 'baseline') { $oldMode } else { 'auto' }
            if ($Guard -ne 'ManualIdle') { Start-Sleep -Milliseconds 1200 }
            Confirm-MiningDeviceIdle
            $line = & $client $path stream $Words
            if ($LASTEXITCODE -or $line -isnot [string] -or
                !$line.StartsWith("PASS stream provider=gcl_compat words=$Words bytes=$($Words*4) warmup=3 repeats=31 verified_words=$($Words*34) ") -or
                $line -notmatch ' submissions=(na|\d+) median_ns=(\d+) p95_ns=(\d+) samples_ns=\[(\d+(?:,\d+){30})\]$') {
                throw "Invalid stream result ($line)"
            }
            if ($side -eq 'auto' -and $Matches[1] -eq 'na') { throw 'Missing submission counter' }
            $samples = @($Matches[4].Split(',') | ForEach-Object { [long]$_ } | Sort-Object)
            if ($samples[0] -le 0 -or $samples[15] -ne [long]$Matches[2] -or $samples[29] -ne [long]$Matches[3]) {
                throw 'Stream statistics mismatch'
            }
            $durations[$side] += $samples[15]
            "round=$i side=$side memory=$env:GCL_MEMORY_MODE $line"
        }
    }
    $k = [int][Math]::Floor($Rounds/2)
    $old = @($durations.baseline | Sort-Object)[$k]
    $new = @($durations.auto | Sort-Object)[$k]
    [string]::Format([Globalization.CultureInfo]::InvariantCulture,
        'SUMMARY words={0} rounds={1} baseline_ns={2} auto_ns={3} speedup={4:F3}', $Words,$Rounds,$old,$new,($old/$new))
}
$previous = $env:GCL_REQUIRE_PCI
$previousMode = $env:GCL_MEMORY_MODE
try {
    if ($previous -and $previous -ne $address) { throw 'GCL_REQUIRE_PCI conflicts with selected device' }
    $env:GCL_REQUIRE_PCI = $address
    if ($StreamWords) {
        $other = if ($BaselineLibrary) { (Resolve-Path -LiteralPath $BaselineLibrary).Path } else { $lib }
        "pci=$address guard=$Guard rounds=$Rounds client=$((Get-FileHash -LiteralPath $client).Hash)"
        "baseline=$((Get-FileHash -LiteralPath $other).Hash) auto=$((Get-FileHash -LiteralPath $lib).Hash)"
        foreach ($words in $StreamWords) { Compare-Stream $words $other }
        return
    }
    if ($BaselineLibrary) { throw 'Use -BaselineLibrary with -StreamWords' }
    $direct = (Resolve-Path -LiteralPath (Join-Path $examples 'pow.exe')).Path
    $durations = @{direct = @(); compat = @()}
    "pci=$address node=$env:COMPUTERNAME guard=$Guard rounds=$Rounds"
    foreach ($binary in $direct,$client,$lib) {
        "sha256=$((Get-FileHash -LiteralPath $binary).Hash) binary=$(Split-Path -Leaf $binary)"
    }
    for ($i=0; $i -lt $Rounds; $i++) {
        $order = if ($i % 2) { 'compat','direct' } else { 'direct','compat' }
        foreach ($mode in $order) {
            if ($Guard -ne 'ManualIdle') { Start-Sleep -Milliseconds 1200 }
            Confirm-MiningDeviceIdle
            if ($mode -eq 'direct') {
                $line = & $direct compare $address
                $prefix = "PASS direct pci=$address"
            } else {
                $line = & $client $lib
                $prefix = 'PASS vk_compute provider=gcl_compat'
            }
            if ($LASTEXITCODE -or $line -isnot [string] -or
                !$line.StartsWith("$prefix pack=8 nonces=1572864 hits=6142 ") -or
                $line -notmatch ' warmup=1 repeats=5 verified_masks=196608 samples_ns=\[(\d+(?:, \d+){4})\]') {
                throw "Invalid $mode run $i ($line)"
            }
            $samples = @($Matches[1].Split(',') | ForEach-Object { [long]$_ } | Sort-Object)
            if ($samples[0] -le 0) { throw 'Invalid sample duration' }
            $durations[$mode] += $samples[2]
            "round=$i $line"
        }
    }
    foreach ($mode in 'direct','compat') {
        $ns = @($durations[$mode] | Sort-Object)[[int][Math]::Floor($Rounds/2)]
        [string]::Format([Globalization.CultureInfo]::InvariantCulture,
            'SUMMARY mode={0} rounds={1} median_ns={2} MH_s={3:F3}', $mode, $Rounds, $ns, (262144000.0 / $ns))
    }
} finally {
    $env:GCL_MEMORY_MODE = $previousMode
    $env:GCL_REQUIRE_PCI = $previous
}
