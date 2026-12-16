# Verify unmodified scanner_queue stdout files. No GPU, network or modules.
[CmdletBinding()]
param([Parameter(Mandatory)][string] $Directory, [switch] $Repeat)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = (Get-Item -LiteralPath $Directory).FullName
$utf8 = [Text.UTF8Encoding]::new($false, $true)
$inv = [Globalization.CultureInfo]::InvariantCulture
$devices = [ordered]@{'01'='0000:01:00.0'; '21'='0000:21:00.0'}
if (Get-ChildItem -LiteralPath $root -File -Filter 'sc1-amd-*.log') {
    $devices['amd'] = '0000:74:00.0'
}
$runCount = if ($Repeat) { 1 } else { 3 }
$stats = @{}
$totals = [ordered]@{passes=0L; switches=0L; published=0L; discarded=0L; submissions=0L;
    useful_nonces=0L; hits=0L; pairs=0L; overlap_windows=0L; overlap_ns=0L; wall_ns=0L}
$at = ''

function Assert-Fields($Row, $Expected) {
    foreach ($key in $Expected.Keys) {
        if ($Row[$key] -cne [string]$Expected[$key]) {
            throw "$at $key expected $($Expected[$key]), got '$($Row[$key])'"
        }
    }
}

function Read-Samples([string] $Text) {
    if ($Text -cnotmatch '^\[[1-9][0-9]*(,[1-9][0-9]*){99}\]$') {
        throw "$at expected 100 positive integer durations"
    }
    return ,([long[]]($Text.Trim('[]') -split ','))
}

function Get-VerifiedRate($Row, [long[]] $Samples, [string] $Field) {
    $sum = 0L
    foreach ($n in $Samples) { $sum += $n }
    Assert-Fields $Row @{$Field=$sum}
    $rate = [double]$Row.useful_nonces * 1e9 / $sum
    if ($Row.useful_per_s -cnotmatch '^[0-9]+\.[0-9]{2}$' -or
        [Math]::Abs([double]::Parse($Row.useful_per_s, $inv) - $rate) -gt 0.005001) {
        throw "$at inconsistent useful_per_s"
    }
    return $rate
}

function Read-ScannerLog([string] $Name, [bool] $Pair) {
    $rows = @{}
    $path = Join-Path $root $Name
    if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "Incomplete replay series. Missing $Name" }
    $content = $utf8.GetString([IO.File]::ReadAllBytes($path)).TrimStart([char]0xfeff)
    foreach ($line in $content -split '\r?\n') {
        if (!$line.Trim()) { continue }
        $parts = $line.Trim() -split '\s+'
        if ($parts.Count -lt 4 -or $parts[1] -cne 'scanner_queue' -or
            ($parts[0] -cne 'PASS' -and !($Pair -and $parts[0] -ceq 'PAIR'))) {
            throw "$Name unexpected output '$line'"
        }
        $row = @{}
        foreach ($field in $parts[2..($parts.Count-1)]) {
            if ($field -cnotmatch '^([a-z0-9_]+)=(\S+)$' -or $row.ContainsKey($Matches[1])) {
                throw "$Name duplicate or malformed field '$field'"
            }
            $row[$Matches[1]] = $Matches[2]
        }
        $id = if ($parts[0] -ceq 'PAIR') { 'pair' } else { $row.target }
        $key = "$id/$($row.first_nonces)/$($row.depth)"
        if ($rows.ContainsKey($key)) { throw "$Name duplicate $key" }
        $rows[$key] = $row
    }
    if ($rows.Count -ne (4 + 8 * [int]$Pair)) { throw "$Name incorrect row count $($rows.Count)" }
    return $rows
}

foreach ($mode in (@($devices.Keys) + 'pair')) {
    $pair = $mode -eq 'pair'
    $prefix = if ($pair) { 'pair1' } else { "sc1-$mode" }
    $members = if ($pair) { '01','21' } else { $mode }
    foreach ($run in 1..$runCount) {
        $name = if ($Repeat) { "repeat1-$mode.log" } else { "$prefix-$run.log" }
        $rows = Read-ScannerLog $name $pair
        foreach ($first in 262144,8192) {
            $nonces = 100L * ($first + 4 * 262144)
            $uploads = if ($first -eq 8192) { 200 } else { 100 }
            foreach ($depth in 1,2) {
                $id = "$first/$depth"
                $windows = @{}
                foreach ($member in $members) {
                    $pci = $devices[$member]
                    $at = "$name $pci/$id"
                    $r = $rows["$pci/$id"]
                    if (!$r) { throw "$at missing result" }
                    $label = if ($pair) { "pair-$member" } else { $member }
                    # SHA-256d replay fixtures for base 0xf0000000 and 0x70000000.
                    $hits = if ($pair -and $member -eq '21') { @(384602,309965) } else { @(383341,309192) }
                    Assert-Fields $r @{
                        target=$pci; depth=$depth; input='A'; pack=4; group=128; old_nonces=262144;
                        first_nonces=$first; switches=100; warm_generations=1; published=500;
                        discarded=100*$depth; stale=0; missing=0; duplicate=0; table_uploads=$uploads;
                        submissions=500+100*$depth+$uploads; useful_nonces=$nonces;
                        hits=$hits[[int]($first -eq 8192)]; oracle='cpu_precomputed'
                    }
                    if ($r.oracle_ns -notmatch '^[1-9][0-9]*$' -or
                        $r.oracle_ns -ne $rows["$pci/$first/1"].oracle_ns) { throw "$at inconsistent oracle" }
                    $drain = Read-Samples $r.drain_ns
                    $ready = Read-Samples $r.first_ns
                    $win = Read-Samples $r.window_ns
                    $windows[$member] = $win
                    for ($i=0; $i -lt 100; $i++) {
                        if ($drain[$i] -ge $ready[$i] -or $ready[$i] -ge $win[$i]) {
                            throw "$at invalid timing at window $i"
                        }
                    }
                    [array]::Sort($drain)
                    [array]::Sort($ready)
                    Assert-Fields $r @{drain_p50_ns=$drain[49]; drain_p95_ns=$drain[94];
                        first_p50_ns=$ready[49]; first_p95_ns=$ready[94]}
                    $stats["$label/$id/$run"] = @{
                        rate=(Get-VerifiedRate $r $win 'elapsed_ns'); drain50=$drain[49]; drain95=$drain[94];
                        first50=$ready[49]; first95=$ready[94]
                    }
                    $totals.passes++
                    foreach ($key in 'switches','published','discarded','submissions','useful_nonces','hits') {
                        $totals[$key] += [long]$r[$key]
                    }
                }
                if (!$pair) { continue }
                $at = "$name pair/$id"
                $r = $rows["pair/$id"]
                if (!$r) { throw "$at missing summary" }
                $wall = Read-Samples $r.wall_samples_ns
                $overlap = 0L
                $both = 0
                for ($i=0; $i -lt 100; $i++) {
                    $a = $windows['01'][$i]
                    $b = $windows['21'][$i]
                    if ($wall[$i] -lt [Math]::Max($a,$b)) { throw "$at short wall at window $i" }
                    $common = $a + $b - $wall[$i]
                    if ($common -gt 0) { $both++; $overlap += $common }
                }
                Assert-Fields $r @{
                    a=$devices['01']; b=$devices['21']; base_a='0xf0000000'; base_b='0x70000000';
                    depth=$depth; first_nonces=$first; switches=100; useful_nonces=2*$nonces;
                    host_overlap=[int]($both -gt 0); overlap_windows=$both; overlap_ns=$overlap
                }
                $stats["pair/$id/$run"] = @{rate=(Get-VerifiedRate $r $wall 'wall_ns')}
                $totals.pairs++
                $totals.overlap_windows += $both
                $totals.overlap_ns += $overlap
                $totals.wall_ns += [long]$r.wall_ns
            }
        }
    }
}

function Get-ScannerMedian([string] $Key, [string] $Field) {
    if ($Repeat) { return [double]$stats["$Key/1"][$Field] }
    $values = foreach ($j in 1..3) { $stats["$Key/$j"][$Field] }
    [array]::Sort($values)
    return [double]$values[1]
}

$title = if ($Repeat) { 'Release replay' } else { 'Median of 3 runs' }
"$title. Rates in million candidates/s, latency in us. Columns show depth 1 / 2."
'| Mode | First | Useful M/s | Change | Drain p50 | Drain p95 | First p50 | First p95 |'
'|---|---:|---:|---:|---:|---:|---:|---:|'
foreach ($label in (@($devices.Keys) + @('pair-01','pair-21','pair'))) {
    foreach ($first in 262144,8192) {
        $one = Get-ScannerMedian "$label/$first/1" rate
        $two = Get-ScannerMedian "$label/$first/2" rate
        $change = 100 * ($two / $one - 1)
        $timing = foreach ($field in 'drain50','drain95','first50','first95') {
            if ($label -eq 'pair') { '-'; continue }
            $x = Get-ScannerMedian "$label/$first/1" $field
            $y = Get-ScannerMedian "$label/$first/2" $field
            [string]::Format($inv, '{0:F1} / {1:F1}', $x/1000, $y/1000)
        }
        $speed = [string]::Format($inv, '{0:F2} / {1:F2} | {2:+0.00;-0.00;0.00}%', $one/1e6, $two/1e6, $change)
        "| $label | $first | $speed | $($timing -join ' | ') |"
    }
}
$summary = foreach ($key in $totals.Keys) { "$key=$($totals[$key])" }
"PASS verify-scanner $($summary -join ' ') stale=0 duplicate=0 missing=0"
