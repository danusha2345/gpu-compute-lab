#requires -Version 5.1
# Offline validation of the second build on the recorded fixtures only.
# The optional -Package argument points to a trusted, unpacked distribution.
[CmdletBinding()]
param([Parameter(Mandatory)] [string] $Directory, [string] $Package)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$folder = (Resolve-Path -LiteralPath $Directory).Path
$a = '0000:01:00.0'
$b = '0000:21:00.0'

function Read-Evidence([string] $Name) {
    Get-Content -LiteralPath (Join-Path $folder $Name) -Encoding UTF8
}
function Confirm-Line([string[]] $Lines, [string] $Match) {
    if (@($Lines -ceq $Match).Count -ne 1) { throw "Expected exactly once: $Match" }
}

$moduleHash = $null
$clientHash = $null
foreach ($boot in 'stream2-1','stream2-2','stream2-3','display2','dual2','dma2') {
    $log = @(Read-Evidence "vm-$boot.log")
    if ($log -match 'GCL_\w*FAIL|BUG:|Kernel panic|Oops:') { throw "Guest errors in $boot" }
    if (!$moduleHash) {
        $moduleHash = ($log -cmatch '^GCL_MODULE ')[0].Split(' ')[1]
        $clientHash = ($log -cmatch '^GCL_CLIENT ')[0].Split(' ')[1]
    }
    foreach ($hash in $moduleHash,$clientHash) {
        if ($hash -cnotmatch '^[0-9a-f]{64}$') { throw 'Invalid guest hash' }
    }
    Confirm-Line $log "GCL_MODULE $moduleHash  /gcl_pci.ko"
    Confirm-Line $log "GCL_CLIENT $clientHash  /gcl-submit"
    if ($boot -eq 'dual2') {
        Confirm-Line $log 'GCL_DUAL_PASS'
        Confirm-Line $log 'PASS dual devices=gclgpu,gclpeer frames=16 screens=32 pixels=32768 rgb_bytes=98304 corrupt_rejected=32 stale_rejected=30'
        & (Join-Path $PSScriptRoot 'verify-display.ps1') -TraceLog (Join-Path $folder 'vm-dual2.log')
    } elseif ($boot -eq 'display2') {
        Confirm-Line $log 'PASS display device=gclgpu pci=0000:00:03.0 head=0 frames=16 pixels=16384 rgb_bytes=49152 corrupt_rejected=16 stale_rejected=15'
    } else {
        Confirm-Line $log 'GCL_SMOKE_PASS'
        if ($boot -eq 'dma2') {
            Confirm-Line $log 'GCL_DMA_OK requests=64 bytes=131072'
            Confirm-Line $log 'GCL_DMA_FAULT_OK errno=110'
        }
    }
}

foreach ($tag in '01','21','amd') {
    $pci = if ($tag -eq 'amd') { '0000:74:00.0' } else { "0000:${tag}:00.0" }
    $lines = @(Read-Evidence "full2-$tag.log")
    if ($lines.Count -ne 1) { throw "Unexpected full_pow records $tag" }
    Confirm-Line $lines "PASS full_pow target=$pci bits=256 cases=27 hashes=664 accepted=289 rejected=375 genesis=1 adjacent=0 equal=1 below=0 limbs=8 overflow=blocked guards=ok submissions=135"
}
$times = @{$a=@(); $b=@()}
foreach ($index in 1..4) {
    $lines = @(Read-Evidence "recover2-$index.log")
    if ($lines.Count -ne 2) { throw "Missing recovery direction $index" }
    foreach ($i in 0,1) {
        $failed,$survivor,$gen,$hits,$fresh = if ($i) { $b,$a,3,15491,8229 } else { $a,$b,1,15474,8300 }
        $expected = "PASS recover_queue injected=withheld_reply failed=$failed survivor=$survivor generation=$gen pack=4 depth=2 nonces_per_range=262144 slow_progress=4 slow_ns=# outstanding_at_fault=2 survivor_progress=10 reissued=2 indices=5,6 old_attempts=6,7 retry_attempts=10,11 progress_ns=# retry_ns=# held_ns=# lost=1 late_rejected=1 prior_job_rejected=1 stale=0 duplicate=0 original=15 hits=$hits recovered=4 fresh=8 fresh_hits=$fresh recovery_ns=# attempts=25 published=23 useful_nonces=6029312"
        $line = $lines[$i]
        $values = @([regex]::Matches($line,'_ns=([1-9][0-9]*) ') | ForEach-Object { [long]$_.Groups[1].Value })
        if ($values.Count -ne 5 -or ($line -creplace '_ns=[1-9][0-9]* ', '_ns=# ') -cne $expected -or
            $values[1] -gt $values[2] -or $values[2] -gt $values[3]) { throw "Recovery mismatch $index $failed" }
        # The fourth run checks the shipped EXE separately.
        if ($index -le 3) { $times[$failed] += $values[2] }
    }
}
foreach ($failed in $a,$b) {
    $median = @($times[$failed] | Sort-Object)[1]
    "PASS failed=$failed runs=3 retry_median_ns=$median release_replay=1"
}

$rows = @(Read-Evidence 'routes2.jsonl')
if ($rows.Count -ne 18) { throw 'Invalid route count' }
$summary = $rows[0] | ConvertFrom-Json
if ($summary.schema -ne 1 -or $summary.identity -cne 'verified' -or $summary.a -cne $a -or
    $summary.b -cne $b -or $summary.samples -ne 21 -or $summary.corruption_rejected -ne 2 -or
    $summary.vulkan_same_group -ne $false) { throw 'Unexpected hardware or route set' }
$routes = @($rows[1..17] | ForEach-Object { $_ | ConvertFrom-Json })
foreach ($i in 0,1) {
    $src,$dst = if ($i) { $b,$a } else { $a,$b }
    $direct = $routes[$i]
    if ($direct.route -cne 'DIRECT' -or $direct.initiator -cne $src -or $direct.owner -cne $dst -or
        $direct.status -cne 'NOT_RUN' -or $direct.reason -cne 'CUDA_UNSUPPORTED' -or
        $direct.can_access_peer -cne 'UNSUPPORTED') { throw "Unexpected direct route $src" }
}
foreach ($size in 4096,65536,1048576,16777216,67108864) {
    $group = @($routes[2..16] | Where-Object { $_.bytes -eq $size })
    if ($group.Count -ne 3) { throw "Incomplete routes at $size" }
    foreach ($p in $group) {
        if ($p.status -cne 'PASS' -or $p.median_ns -le 0 -or $p.p95_ns -lt $p.median_ns) { throw 'Bad timing' }
    }
    if ($group[2].route -cne 'INDEPENDENT' -or $group[2].timed_copy_bytes -ne 0) { throw 'Independent route' }
    foreach ($i in 0,1) {
        $src,$dst = if ($i) { $b,$a } else { $a,$b }
        $p = $group[$i]
        if ($p.route -cne 'PINNED_HOST' -or $p.src -cne $src -or $p.dst -cne $dst -or
            $p.timed_copy_bytes -ne 42L*$size -or [Math]::Abs($p.payload_GBs - $size/$p.median_ns) -gt 0.0000051) {
            throw "Invalid rate for $size from $src"
        }
    }
}
if ($Package) {
    $root = (Resolve-Path -LiteralPath $Package).Path
    if ((Get-FileHash -LiteralPath "$root\lab-vm\gcl_pci.ko").Hash -ne $moduleHash -or
        (Get-FileHash -LiteralPath "$root\lab-vm\gcl-submit").Hash -ne $clientHash) { throw 'Wrong guest binaries' }
    $binary = if ($env:OS -eq 'Windows_NT') { 'route_report.exe' } else { 'route_report' }
    $report = @(& (Join-Path $root $binary) (Join-Path $folder 'peer_probe-2.log') (Join-Path $folder 'host_exchange-2.log'))
    if ($LASTEXITCODE -or $report.Count -ne 18 -or
        (Compare-Object $report[1..17] $rows[1..17] -CaseSensitive -SyncWindow 0)) { throw 'Route replay mismatch' }
    'PASS package guest_hashes=2 routes_replayed=17'
}
'PASS verify-second boots=6 full_pow_devices=3 scenarios=8 reissued=16 published=184 late_rejected=8 prior_job_rejected=8 direct=NOT_RUN'
