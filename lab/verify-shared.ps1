#requires -Version 5.1
# Offline recheck of mixed.rs and independent.rs stdout, one run per file.
[CmdletBinding()]
param([Parameter(Mandatory)] [string] $Directory, [string] $Package)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$invariant = [Globalization.CultureInfo]::InvariantCulture
$rounds = 108
$pci = '^(?:0000)?[0-9a-fA-F]{4}:[0-9a-fA-F]{2}:[01][0-9a-fA-F]\.[0-7]$'

# Require exactly the producer's ordered columns, including every raw sample.
function Read-SharedRow([string] $Line, [string] $Prefix, [string] $Columns) {
    if (!$Line.StartsWith("$Prefix ", [StringComparison]::Ordinal)) { throw "Expected $Prefix" }
    $parts = $Line.Substring($Prefix.Length+1).Split(' ')
    $keys = $Columns.Split(' ')
    if ($parts.Count -ne $keys.Count) { throw "Wrong field count in $Prefix" }
    $row = @{}
    for ($i=0; $i -lt $keys.Count; $i++) {
        $key = $keys[$i]
        $kv = $parts[$i].Split('=')
        if ($kv.Count -ne 2 -or $kv[0] -cne $key) { throw "Expected $Prefix $key" }
        $value = $kv[1]
        if ($key -cmatch '(^|_)samples_ns$|^(frame|sha)_ns$') {
            if ($value -cnotmatch '^\[(?:0|[1-9][0-9]*)(?:,(?:0|[1-9][0-9]*))*\]$') { throw "Invalid $key array" }
            $value = [long[]] $value.Substring(1,$value.Length-2).Split(',')
            if ($value.Count -ne $rounds) { throw "Missing samples in $key" }
        } elseif ($key -cnotmatch '^(task|mode|target|first|.*_per_s|.*_ratio)$' -and
                  !($key -ceq 'verified' -and $Prefix -cin 'PASS mixed','PASS admission')) {
            if ($value -cnotmatch '^(0|[1-9][0-9]*)$') { throw "Invalid integer $key" }
            $value = [long] $value
        }
        $row[$key] = $value
    }
    return $row
}

function Assert-SharedValues([hashtable] $Row, [hashtable] $Expected) {
    foreach ($key in $Expected.Keys) {
        if ($Row[$key] -cne $Expected[$key]) { throw "Mismatch $key=$($Row[$key]) expected $($Expected[$key])" }
    }
}

function Assert-SharedRate([string] $Text, [double] $Expected, [int] $Places) {
    $pattern = '^(0|[1-9][0-9]*)\.[0-9]{' + $Places + '}$'
    if ($Text -cnotmatch $pattern -or
        [Math]::Abs([double]::Parse($Text,$invariant) - $Expected) -gt (0.500001 * [Math]::Pow(10,-$Places) + 2.3e-16 * $Expected)) {
        throw "Rate or ratio $Text differs from $Expected"
    }
}

function Get-SharedSum([long[]] $Series) {
    [decimal] $total = 0
    foreach ($n in $Series) { $total += $n }
    return [long] $total
}

function Read-SharedMixed([string[]] $Lines, [string] $Name) {
    if ($Lines.Count -ne 6) { throw 'Expected four series, overlap and summary' }
    $rows = @()
    $p95 = @()
    for ($i=0; $i -lt 4; $i++) {
        $r = Read-SharedRow $Lines[$i] MIXED 'task mode samples submissions units bytes active_ns wall_ns units_per_s active_units_per_s p50_ns p95_ns p99_ns samples_ns'
        $task,$units,$bytes = if ($i -lt 2) { 'blur',230400,1843200 } else { 'sha256d',32768,1179652 }
        $sorted = $r.samples_ns.Clone()
        [array]::Sort($sorted)
        if ($sorted[0] -le 0 -or $r.wall_ns -le 0) { throw 'Nonpositive mixed duration' }
        $active = Get-SharedSum $sorted
        # Nearest-rank percentiles for 108 observations, zero-based indices.
        Assert-SharedValues $r @{
            task=$task; mode=@('solo','joint')[$i%2]; samples=$rounds; submissions=3*$rounds
            units=$units*$rounds; bytes=$bytes*$rounds; active_ns=$active
            p50_ns=$sorted[53]; p95_ns=$sorted[102]; p99_ns=$sorted[106]
        }
        if (($i%2) -eq 0 -and $r.wall_ns -ne $active) { throw 'Solo time mismatch' }
        Assert-SharedRate $r.units_per_s ($r.units * 1e9 / $r.wall_ns) 2
        Assert-SharedRate $r.active_units_per_s ($r.units * 1e9 / $active) 2
        $rows += $r
        $p95 += $sorted[102]
    }
    $ov = Read-SharedRow $Lines[4] 'OVERLAP mixed' 'host_windows dispatch_windows host_ns dispatch_ns wall_ns host_samples_ns dispatch_samples_ns wall_samples_ns'
    $windows = 0
    $dispatch = 0
    for ($i=0; $i -lt $rounds; $i++) {
        $a = $rows[1].samples_ns[$i]
        $b = $rows[3].samples_ns[$i]
        $span = $ov.wall_samples_ns[$i]
        $overlap = $ov.host_samples_ns[$i]
        $calls = $ov.dispatch_samples_ns[$i]
        # Disjoint windows can have a gap. Intersecting windows cannot.
        $intersection = [decimal]$a + $b - $span
        if ($overlap -gt [Math]::Min($a,$b) -or $calls -gt $overlap -or
            $overlap -ne [Math]::Max([decimal]0,$intersection)) { throw "Inconsistent overlap at joint sample $i" }
        if ($overlap -gt 0) { $windows++ }
        if ($calls -gt 0) { $dispatch++ }
    }
    if ($windows -lt $rounds/2) { throw 'Fewer than half of joint windows overlapped' }
    $wall = Get-SharedSum $ov.wall_samples_ns
    Assert-SharedValues $ov @{
        host_windows=$windows; dispatch_windows=$dispatch; host_ns=(Get-SharedSum $ov.host_samples_ns)
        dispatch_ns=(Get-SharedSum $ov.dispatch_samples_ns); wall_ns=$wall
    }
    foreach ($r in $rows[1],$rows[3]) { Assert-SharedValues $r @{wall_ns=$wall} }
    $summary = Read-SharedRow $Lines[5] 'PASS mixed' 'target instances warmup rounds width height nonces_per_round host_windows dispatch_windows blur_p95_ratio sha_p95_ratio wall_ns verified'
    if ($summary.target -cne 'software' -and $summary.target -cnotmatch $pci) { throw 'Invalid mixed target' }
    Assert-SharedValues $summary @{
        instances=2; warmup=6; rounds=$rounds; width=640; height=360; nonces_per_round=32768
        host_windows=$windows; dispatch_windows=$dispatch; wall_ns=$wall; verified='all'
    }
    Assert-SharedRate $summary.blur_p95_ratio ($p95[1]/$p95[0]) 4
    Assert-SharedRate $summary.sha_p95_ratio ($p95[3]/$p95[2]) 4
    [pscustomobject]@{
        name=$Name; target=$summary.target
        solo_blur_p95_us=($p95[0]/1000.0).ToString('F3',$invariant)
        joint_blur_p95_us=($p95[1]/1000.0).ToString('F3',$invariant)
        blur_ratio=$summary.blur_p95_ratio; sha_p95_ratio=$summary.sha_p95_ratio
        overlap="$windows/$rounds"; dispatch="$dispatch/$rounds"
    }
}

function Confirm-SharedIndependent([string[]] $Lines, [hashtable] $HitCounts) {
    $n = $Lines.Count - 1
    if ($n -lt 1) { throw 'Missing independent worker or summary' }
    $total = $hits = $during = 0L
    $targets = @{}
    $software = $null
    $minimumPeer = [long]::MaxValue
    for ($id=0; $id -lt $n; $id++) {
        $w = Read-SharedRow $Lines[$id] 'WORKER independent' 'id target header first windows verified during_pause hits'
        $virtual = $w.target -ceq "software-$id"
        if (!$virtual -and $w.target -cnotmatch $pci) { throw "Invalid worker $id target" }
        if ($id -eq 0) { $software = $virtual }
        $key = $w.target -creplace '^0000(?=[0-9a-fA-F]{4}:)',''
        if ($virtual -ne $software -or $targets.ContainsKey($key)) { throw 'Mixed or duplicate worker target' }
        $targets[$key] = $true

        # 16 windows of 2^18 nonces per stripe, 1024 stripes per header.
        $windows = 8 + $id%5
        $first = '0x' + (4194304L * ($id%1024)).ToString('x8',$invariant)
        Assert-SharedValues $w @{
            id=$id; header=($id -shr 10); first=$first; windows=$windows; verified=$windows
        }
        if ($w.hits -le 0 -or $w.hits -gt 262144L*$windows -or
            ($HitCounts.ContainsKey($id) -and $HitCounts[$id] -ne $w.hits)) { throw "Inconsistent hits for worker $id" }
        $HitCounts[$id] = $w.hits
        if ($id -eq 0) {
            if ($w.during_pause -ne 0) { throw 'Worker 0 progressed during pause' }
        } else {
            if ($w.during_pause -lt 2 -or $w.during_pause -gt $windows) { throw "Incorrect peer progress $id" }
            $minimumPeer = [Math]::Min($minimumPeer,$w.during_pause)
        }
        $total += $windows
        $hits += $w.hits
        $during += $w.during_pause
    }
    # The controller releases worker zero immediately at the final peer's second window.
    if ($n -gt 1 -and $minimumPeer -ne 2) { throw 'Impossible resume boundary' }
    $summary = Read-SharedRow $Lines[$n] 'PASS independent' 'workers paused_worker pause_after resumed_verified peers verified_during_pause pack depth nonces_per_window submissions published useful_nonces hits reassigned missing duplicate'
    Assert-SharedValues $summary @{
        workers=$n; paused_worker=0; pause_after=2; resumed_verified=6; peers=$n-1
        verified_during_pause=$during; pack=4; depth=2; nonces_per_window=262144
        submissions=$total; published=$total; useful_nonces=262144L*$total; hits=$hits
        reassigned=0; missing=0; duplicate=0
    }
}

function Confirm-Admission([string[]] $Lines, [string] $Name) {
    if ($Lines.Count -ne 4) { throw 'Expected three modes and admission summary' }
    $end = Read-SharedRow $Lines[3] 'PASS admission' 'target rounds overlap nonces_per_round policies verified'
    Assert-SharedValues $end @{rounds=$rounds; nonces_per_round=32768; policies=3; verified='all'}
    if (($end.target -cne '--software' -and $end.target -notmatch $pci) -or $end.overlap -lt 54 -or $end.overlap -gt 108) { throw 'Invalid admission target or overlap' }
    for ($i=0; $i -lt 3; $i++) {
        $r = Read-SharedRow $Lines[$i] 'ADMISSION' 'mode rounds frame_p95_ns sha_p95_ns pair_p95_ns wall_ns nonces_per_s frame_ns sha_ns'
        $pairs = [long[]]::new($rounds)
        for ($j=0;$j -lt $rounds;$j++) {
            $a = $r.frame_ns[$j]
            $b = $r.sha_ns[$j]
            if ($a -le 0 -or $b -le 0 -or ($i -eq 1 -and $a -le $b) -or ($i -eq 2 -and $a -ge $b)) { throw 'Invalid admission order' }
            $pairs[$j] = [Math]::Max($a,$b)
        }
        [array]::Sort($pairs)
        [array]::Sort($r.frame_ns)
        [array]::Sort($r.sha_ns)
        Assert-SharedValues $r @{
            mode=@('concurrent','fifo','foreground')[$i]; rounds=$rounds
            frame_p95_ns=$r.frame_ns[102]; sha_p95_ns=$r.sha_ns[102]; pair_p95_ns=$pairs[102]
            wall_ns=(Get-SharedSum $pairs)
        }
        Assert-SharedRate $r.nonces_per_s ($rounds * 32768 * 1e9 / $r.wall_ns) 2
        [PSCustomObject]@{Log=$Name; Mode=$r.mode; FrameP95us=$r.frame_p95_ns/1000; ShaP95us=$r.sha_p95_ns/1000; PairP95us=$r.pair_p95_ns/1000; MHs=[Math]::Round([double]::Parse($r.nonces_per_s,$invariant)/1e6,3)}
    }
}

$folder = Get-Item -LiteralPath $Directory
if (!$folder.PSIsContainer) { throw 'Directory must be a folder' }
if ($Package) {
    $hash = (Get-FileHash -LiteralPath (Join-Path $Package 'lab-vm/gcl_pci.ko')).Hash.ToLowerInvariant()
    $series = if (Test-Path -LiteralPath (Join-Path $folder.FullName 'vm-stream6-1.log')) { 6 } elseif (Test-Path -LiteralPath (Join-Path $folder.FullName 'vm-stream5-1.log')) { 5 } else { 4 }
    foreach ($tag in "stream$series-1","stream$series-2","stream$series-3","dma$series") {
        $guest = [IO.File]::ReadAllLines((Join-Path $folder.FullName "vm-$tag.log"))
        if ($series -eq 6) {
            foreach ($item in @(
                'GCL_QUOTA_LIMITS_REJECTED',
                'GCL_QUOTA_OK processes=3 limit=3 capacity=7 edquot=4 enospc=1 dup=1 killed=1 reset=1 reused=1',
                'GCL_QUOTA_QUEUE shared_quota status=0 submitted=187 completed=187 depth=8 highwater=4 inflight=0 kicks=67 shadow_bytes=6912',
                'GCL_QUOTA_QUEUE quota_timeout status=-110 submitted=167 completed=166 depth=8 highwater=4 inflight=1 kicks=47 shadow_bytes=6912',
                'GCL_QUOTA_STATS shared_quota limit=3 capacity=7 admitted=11 returned=11 edquot=4 enospc=1 peak=7 held=0 drained_refs=0',
                'GCL_QUOTA_STATS quota_timeout limit=2 capacity=2 admitted=2 returned=0 edquot=0 enospc=0 peak=2 held=2 drained_refs=2')) {
                if (@($guest | Where-Object { $_ -ceq $item }).Count -ne 1) { throw "Quota $tag mismatch for $item" }
            }
        }
        if ($series -ge 5) {
            foreach ($item in @(
                'GCL_CONTEXT_TIMEOUT_OK detach=lost blocked=2 preserved=1',
                'GCL_CONTEXT_STATS shared_reset_timeout resets=0 discarded=0 rejected=2 retained=2 status=-110 inflight=1',
                'GCL_CONTEXT_QUEUE shared_reset_timeout status=-110 submitted=167 completed=166 depth=8 highwater=4 inflight=1 kicks=47 shadow_bytes=6912',
                'GCL_CONTEXT_OK peak=8 cancelled=3 discarded=2 survivor=2 reused=1 replay=blocked',
                'GCL_CONTEXT_STATS shared_reset resets=3 discarded=2 rejected=7 retained=0 status=0 inflight=0',
                'GCL_CONTEXT_QUEUE shared_reset status=0 submitted=177 completed=177 depth=8 highwater=4 inflight=0 kicks=57 shadow_bytes=6912')) {
                if (@($guest | Where-Object { $_ -ceq $item }).Count -ne 1) { throw "Reset $tag mismatch for $item" }
            }
        }
        foreach ($marker in @("GCL_MODULE $hash  /gcl_pci.ko",
            'GCL_SHARED_TIMEOUT_OK clients=2 frozen=1 preserved=1',
            'GCL_SHARED_QUEUE shared_timeout status=-110 submitted=167 completed=166 depth=8 highwater=4 inflight=1 kicks=47 shadow_bytes=6912',
            'GCL_SHARED_OK peak=8 processes=2 uploads=41 leases=9 released=8 closed=1',
            'GCL_SHARED_QUEUE shared_clients status=0 submitted=237 completed=237 depth=8 highwater=4 inflight=0 kicks=117 shadow_bytes=6912',
            'GCL_SMOKE_PASS')) {
            if (@($guest | Where-Object { $_ -ceq $marker }).Count -ne 1) { throw "Guest $tag mismatch for $marker" }
        }
    }
}
$mixed = @(Get-ChildItem -LiteralPath $folder.FullName -File -Filter 's4-mixed-*.log' | Sort-Object Name)
$independent = @(Get-ChildItem -LiteralPath $folder.FullName -File -Filter 's4-independent-*.log' | Sort-Object Name)
if (!$mixed.Count -or !$independent.Count) { throw 'Need both s4-mixed-*.log and s4-independent-*.log' }
$admission = @(Get-ChildItem -LiteralPath $folder.FullName -File -Filter 's4-admission-*.log' | Sort-Object Name)
if (!$admission.Count) { throw 'Missing s4-admission-*.log' }
$timings = foreach($file in $admission) { Confirm-Admission ([IO.File]::ReadAllLines($file.FullName)) $file.Name }
$timings | Format-Table -AutoSize | Out-String -Width 300 | Write-Output
$counts = @{}
$table = foreach ($file in $mixed + $independent) {
    try {
        $lines = [IO.File]::ReadAllLines($file.FullName)
        if ($file.Name -like 's4-mixed-*.log') {
            Read-SharedMixed $lines $file.Name
        } else {
            Confirm-SharedIndependent $lines $counts
        }
    } catch {
        throw "$($file.Name) at line $($_.InvocationInfo.ScriptLineNumber) - $($_.Exception.Message)"
    }
}
$table | Format-Table -AutoSize | Out-String -Width 300 | Write-Output
"PASS shared admission=$($admission.Count) mixed=$($mixed.Count) independent=$($independent.Count) rounds=$rounds"
