#requires -Version 5.1
# Verify the archived fixture, including the module identity and round ordering.
param([Parameter(Mandatory)][string] $Directory, [Parameter(Mandatory)][string] $Module)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$hash = (Get-FileHash -LiteralPath $Module -Algorithm SHA256).Hash.ToLowerInvariant()
$expected = @(
    "GCL_MODULE $hash  /gcl_pci.ko",
    'GCL_RADIX_RELEASE rc=-12 allocated=24 released=24 commands=0 quarantine=0',
    'GCL_RADIX_RELEASE rc=-110 allocated=9316 released=9316 commands=1 quarantine=0',
    'GCL_RADIX_WPR fixture_mib=24576 reserved_mib=168 heap_mib=127 boot=20480 signature=4096 metadata=256 verified=0',
    'GCL_RADIX_OK digest=4 offset=64 pages=9288 cpu_bytes=38043648 dma_tables=21 dma_data=4 irq=64 gsp_started=0',
    'GCL_RADIX_RELEASE rc=0 allocated=9316 released=9316 commands=64 quarantine=0',
    'GCL_RADIX_REJECT rc=-74 allocated=0',
    'GCL_RADIX_PASS'
)
$actual = Get-Content -LiteralPath (Join-Path $Directory 'vm-radix6.log')
if (($actual -join '|') -cne ($expected -join '|')) { throw 'Module or radix trace mismatch' }
$files = @(Get-ChildItem -LiteralPath $Directory -Filter 'compact-*-boot.log' -File)
if (!$files.Count) { throw 'Missing GPU logs' }
$ref = @{}
$devices = @{}
foreach ($file in $files) {
    $rows = [IO.File]::ReadAllLines($file.FullName)
    if ($rows.Count -ne 50 -or $rows[0] -cne 'COMPACT_EDGE cases=27 genesis=1 adjacent=0 equal=1 below=0 limbs=8 capacity=3 retries=6 wrap=blocked') {
        throw "Incomplete $file"
    }
    $n = 1
    $hits = 0
    $win = 0
    $rare = @()
    $a = @()
    $b = @()
    for ($r = 1; $r -le 20; $r++) {
        $orders = @()
        if ($r -le 4) { $orders += 'AA' }
        if ($r % 2) { $orders += 'AB' } else { $orders += 'BA' }
        foreach ($pair in $orders) {
            foreach ($slot in 0,1) {
                $path = $pair[$slot]
                $gen = 29 + $n
                $base = 16777142 + $r * 7
                $retry = 0
                $bytes = 24960
                if ($path -ceq 'B') {
                    if ($r -in 3,14) { $retry = 4 }
                    $bytes = 6240 + 4160 * $retry
                }
                $pattern = "^COMPACT_SAMPLE round=$r pair=$pair slot=$slot path=$path generation=$gen base=$base useful=131072 discarded=2 hits=(\d+) checksum=([a-f0-9]{16}) retries=$retry submissions=$(7 + $retry) staging_d2h=$bytes first_ns=([1-9]\d*) ns=([1-9]\d*) oracle_ns=[1-9]\d*$"
                if ($rows[$n] -cnotmatch $pattern) { throw "$file row $n mismatch" }
                $n++
                $key = $Matches[1] + '/' + $Matches[2]
                if (!$ref.ContainsKey($r)) { $ref[$r] = $key }
                if ($key -cne $ref[$r] -or [long]$Matches[3] -gt [long]$Matches[4]) { throw "Round $r mismatch" }
                if ($pair -ceq 'AA') { continue }
                if ($path -ceq 'A') {
                    $hits += [int]$Matches[1]
                    $a += [long]$Matches[4]
                } else { $b += [long]$Matches[4] }
            }
        }
        if ($r -notin 3,14) {
            if ($b[-1] -lt $a[-1]) { $win++ }
            $rare += 100.0 * ($b[-1] / $a[-1] - 1)
        }
    }
    $pa = @($a | Sort-Object)[18]
    $pb = @($b | Sort-Object)[18]
    $rare = @($rare | Sort-Object)
    if ($hits -ne 8821 -or $rows[-1] -cnotmatch "^PASS compact_pow target=(software|[0-9a-f]{4}:[0-9a-f]{2}:[01][0-9a-f]\.[0-7]) bits=256 depth=2 chunk=32768 aa=4 pairs=20 unique_nonces=2621440 unique_hits=$hits retries=8 stale=0 duplicate=0 mask_p95_ns=$pa list_p95_ns=$pb verified=all$") {
        throw "$file summary mismatch"
    }
    $device = $Matches[1]
    if ($devices.ContainsKey($device)) { throw "Duplicate $device" }
    $devices[$device] = $true
    "GPU=$device mask_p95_ns=$pa list_p95_ns=$pb sparse_list_faster=$win/18 sparse_median_pct=$([math]::Round(($rare[8]+$rare[9])/2,2))"
}
"PASS boot module=$hash devices=$($files.Count) rounds=20"
