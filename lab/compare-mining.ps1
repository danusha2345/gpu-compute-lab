#requires -Version 5.1
# Same SHA-256d ranges, 128 lanes, 8 nonces per invocation, 1 warmup + 5 samples.
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidatePattern('\A[0-9a-fA-F]{4}:[0-9a-fA-F]{2}:[01][0-9a-fA-F]\.[0-7]\z')]
    [string] $Pci,
    [ValidateSet('NvidiaIdle', 'ManualIdle')]
    [string] $Guard = 'NvidiaIdle',
    [ValidateSet(1,3,5,7,9)]
    [int] $Rounds = 5,
    [string] $BinDir = (Join-Path $PSScriptRoot '..\target\release')
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$base = (Resolve-Path -LiteralPath $BinDir).Path
$lib = (Resolve-Path -LiteralPath (Join-Path $base 'gcl_compat.dll')).Path
$examples = if (Test-Path -LiteralPath (Join-Path $base 'examples\pow.exe')) { Join-Path $base 'examples' } else { $base }
$direct = (Resolve-Path -LiteralPath (Join-Path $examples 'pow.exe')).Path
$client = (Resolve-Path -LiteralPath (Join-Path $examples 'vk_compute.exe')).Path
$address = $Pci.ToLowerInvariant()
function Confirm-MiningDeviceIdle {
    if (Get-Process -Name '*miner*','algo-*' -ErrorAction SilentlyContinue) { throw 'A miner process is present' }
    if ($Guard -eq 'ManualIdle') { return }
    $gpu = "0000$address"
    $usage = & nvidia-smi.exe -i $gpu --query-gpu=utilization.gpu,memory.used --format=csv,noheader,nounits
    if ($LASTEXITCODE -or $usage -ne '0, 0') { throw "GPU unavailable $gpu ($usage)" }
    $running = & nvidia-smi.exe -i $gpu --query-compute-apps=pid --format=csv,noheader,nounits
    if ($LASTEXITCODE -or $running) { throw "Compute process or failed status on $gpu" }
}
$previous = $env:GCL_REQUIRE_PCI
try {
    if ($previous -and $previous -ne $address) { throw 'GCL_REQUIRE_PCI conflicts with selected device' }
    $env:GCL_REQUIRE_PCI = $address
    $durations = @{direct = @(); compat = @()}
    "pci=$address node=$env:COMPUTERNAME guard=$Guard rounds=$Rounds"
    foreach ($binary in $direct,$client,$lib) {
        "sha256=$((Get-FileHash -LiteralPath $binary).Hash) binary=$(Split-Path -Leaf $binary)"
    }
    for ($i=0; $i -lt $Rounds; $i++) {
        $order = if ($i % 2) { 'compat','direct' } else { 'direct','compat' }
        foreach ($mode in $order) {
            if ($Guard -eq 'NvidiaIdle') { Start-Sleep -Milliseconds 1200 }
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
    $env:GCL_REQUIRE_PCI = $previous
}
