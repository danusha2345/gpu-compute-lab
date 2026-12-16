#requires -Version 5.1
# Offline checks. Derive membership from each recording, never from a model list.
[CmdletBinding()]
param([Parameter(Mandatory)] [string] $Directory, [string] $Package)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Resolve-Path -LiteralPath $Directory).Path
$inv = [Globalization.CultureInfo]::InvariantCulture

function Read-PoolFields([string]$Line, [string]$Prefix) {
    if (!$Line.StartsWith("$Prefix ")) { throw "Expected $Prefix" }
    $values = @{}
    foreach ($field in $Line.Substring($Prefix.Length+1).Split(' ')) {
        if ($field -cnotmatch '^([a-z0-9_]+)=(\S+)$' -or $values.ContainsKey($Matches[1])) { throw "Invalid field $field" }
        $values[$Matches[1]]=$Matches[2]
    }
    return $values
}
function Confirm-PoolFields($Values, $Wanted) {
    foreach ($key in $Wanted.Keys) {
        if (!$Values.ContainsKey($key) -or $Values[$key] -cne [string]$Wanted[$key]) {
            throw "Wrong $key, expected $($Wanted[$key])"
        }
    }
}
function Read-Intervals([string]$Text, [long]$Total) {
    if ($Text -cnotmatch '^\[[1-9][0-9]*(,[1-9][0-9]*)*\]$') {throw 'Invalid timings'}
    $values = [long[]]$Text.Trim('[',']').Split(',')
    if ($values.Length -ne 8 -or ($values|Measure-Object -Sum).Sum -ne $Total) {throw 'Timing mismatch'}
    return $values
}

$scan = @(Get-ChildItem -LiteralPath $root -Filter 'n3-scanner_queue-*.log' -File)
$recovery = @(Get-ChildItem -LiteralPath $root -Filter 'n3-recover_queue-*.log' -File)
$guests = @(Get-ChildItem -LiteralPath $root -Filter 'vm-npool-*.log' -File)
if (!$scan.Count -or $scan.Count -ne $recovery.Count -or !$guests.Count) {throw 'Incomplete pool journals'}
$cases=0
foreach ($entry in $scan) {
    $lines = @(Get-Content -LiteralPath $entry.FullName)
    $n = $lines.Count-1
    if ($n -lt 1) { throw 'Empty scanner run' }
    $summary = Read-PoolFields $lines[-1] 'PASS scanner_pool'
    $width = [long]$summary.width
    if ($width -lt 32 -or $width%32 -or 7L*$width*$n+55 -gt 4294967296L) { throw 'Invalid range size' }
    $wall = @(Read-Intervals $summary.wall_samples_ns $summary.wall_ns)
    $hits = 0L
    $names = @()
    for ($i=0; $i -lt $n; $i++) {
        $worker = Read-PoolFields $lines[$i] 'WORKER scanner_queue'
        Confirm-PoolFields $worker @{index=$i; base=('0x{0:x8}' -f (7L*$width*$i));width=$width;
            published=40;discarded=16;submissions=64;useful_nonces=40L*$width}
        $times = @(Read-Intervals $worker.window_ns $worker.elapsed_ns)
        for ($j=0; $j -lt 8; $j++) {if ($times[$j] -gt $wall[$j]) {throw 'Worker outside measured window'}}
        $hits += [long]$worker.hits
        $names += if ($worker.target -ceq 'software') { "software-$i" } else { $worker.target }
    }
    if (@($names|Sort-Object -Unique).Count -ne $n) {throw 'Duplicate worker'}
    $useful = 40L*$width*$n
    Confirm-PoolFields $summary @{workers=$n;depth=2;pack=4;group=128;stride=7L*$width;switches=8;
        published=40*$n;discarded=16*$n;submissions=64*$n;useful_nonces=$useful;hits=$hits;stale=0;missing=0;duplicate=0}
    $rate=[double]::Parse($summary.useful_per_s,$inv)
    if ([double]::IsNaN($rate) -or [double]::IsInfinity($rate) -or [Math]::Abs($rate-($useful*1e9/[double]$summary.wall_ns)) -gt 0.00501) { throw 'Rate mismatch' }

    $peer = Join-Path $root ($entry.Name.Replace('scanner_queue','recover_queue'))
    $records = @(Get-Content -LiteralPath $peer)
    $expected = if ($n -eq 1) { @('all') } else { @('even','odd','all') }
    if ($records.Count -ne 1+@($expected).Count) {throw 'Missing failover cases'}
    $header = Read-PoolFields $records[0] 'recover_pool'
    Confirm-PoolFields $header @{devices=($names -join ',');depth=2;pack=4;nonces_per_range=262144;injected='withheld_reply'}
    $i = 0
    foreach ($name in $expected) {
        $i++
        $row = Read-PoolFields $records[$i] 'PASS recover_pool'
        $lost = switch ($name) {'even' {[Math]::Ceiling($n/2)} 'odd' {[Math]::Floor($n/2)} 'all' {$n}}
        $live = $n-$lost
        Confirm-PoolFields $row @{case=$name;workers=$n;failed=$lost;survivors=$live;outstanding_at_fault=2*$lost;
            no_live_rejected=[int]($live -eq 0);published_before_release=2*$n*[int]($live -gt 0);
            reissued=2*$lost;lost=$lost;late_rejected=$lost;prior_job_rejected=$lost;recovered=$lost;
            fresh=2*$n;attempts=4*$n+2*$lost;published=4*$n;useful_nonces=4L*$n*262144;stale=0;duplicate=0;missing=0}
        $cases++
    }
    "PASS pool workers=$n targets=$($names -join ',') hits=$hits published=$($summary.published) cases=$i"
}

$total = 0
foreach ($entry in $guests) {
    $lines = @(Get-Content -LiteralPath $entry.FullName)
    $endpoints = @($lines -cmatch '^GCL_POOL_DEVICE ' | ForEach-Object {(Read-PoolFields $_ 'GCL_POOL_DEVICE').pci})
    $n = $endpoints.Count
    $edges = $n*($n-1)
    $end = Read-PoolFields $lines[-1] 'PASS guest_pool'
    Confirm-PoolFields $end @{devices=$n;edges=$edges;healthy=$n-1}
    if (!$n -or @($endpoints|Sort-Object -Unique).Count -ne $n -or $endpoints -cnotcontains $end.failed -or
        $lines -cnotcontains "GCL_POOL_FAULT pci=$($end.failed) healthy=$($n-1) isolated=1" -or
        $lines -cnotcontains "GCL_POOL_OK devices=$n edges=$edges transport=guest_ram" -or
        @($lines -cmatch '^GCL_POOL_EDGE ').Count -ne $edges -or
        @($lines -cmatch '^GCL_POOL_STATE ').Count -ne 2*$n -or $lines -cnotcontains 'GCL_POOL_PASS') { throw 'Invalid guest pool' }
    foreach ($from in $endpoints) {
        $last = 176 + 2*($n-1)
        if ($lines -cnotcontains "GCL_POOL_DEVICE pci=$from last=$last inflight=0") { throw "Bad final fence $from" }
        foreach ($to in $endpoints) {
            if ($from -cne $to -and $lines -cnotcontains "GCL_POOL_EDGE src=$from dst=$to bytes=4096 revoked=1") { throw 'Missing directed copy' }
        }
        foreach ($mode in 'pool','pool-fault') {
            $bad = [int]($mode -eq 'pool-fault' -and $from -ceq $end.failed)
            $sent = if ($mode -eq 'pool') { $last } else { 166-2*$bad }
            if ($lines -cnotcontains "GCL_POOL_STATE mode=$mode pci=$from status=$(-110*$bad) submitted=$sent completed=$($sent-$bad) depth=8 highwater=4 inflight=$bad kicks=$($sent-120) shadow_bytes=6912") {
                throw "Unexpected guest counters at $from"
            }
        }
    }
    if ($Package) {
        foreach ($key in 'MODULE','CLIENT') {
            $file = if ($key -eq 'MODULE') {'gcl_pci.ko'} else {'gcl-submit'}
            $hash = (Get-FileHash -LiteralPath (Join-Path $Package "lab-vm/$file")).Hash
            if ($lines -notcontains "GCL_$key $hash  /$file") {throw "Wrong $file"}
        }
    }
    $total += $edges
}
"PASS verify-pool runs=$($scan.Count) cases=$cases guests=$($guests.Count) guest_ram_edges=$total"
