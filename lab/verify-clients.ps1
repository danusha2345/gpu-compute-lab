#requires -Version 5.1
# CPU-only replay of client counts, task identity and cross-device readback.
[CmdletBinding()]
param([Parameter(Mandatory)] [string] $Directory, [string] $Policy)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$dir = (Get-Item -LiteralPath $Directory).FullName
$cases = [ordered]@{
    onlyhash = @(1,'sha256d')
    hashes = @(2,'sha256d,sha256d,sha256d')
    images = @(2,'blur,blur,blur')
    mixed1 = @(1,'interactive:blur,sha256d,blur,sha256d')
    mixed3 = @(3,'interactive:blur,sha256d,blur,sha256d')
    image = @(1,'blur')
}
$digests = @{}
$targets = @{}
$counts = @{}
$peak = @{}
$files = @(Get-ChildItem -LiteralPath $dir -Filter 's5-clients-*.log' -File)
if (!$files.Count) {throw 'Missing client logs'}
foreach ($file in $files) {
    if ($file.Name -cnotmatch '^s5-clients-([A-Za-z0-9_]+)-([a-z0-9]+)\.log$') { throw "Name $file" }
    $group = $Matches[1]
    $key = $Matches[2]
    if (!$cases.Contains($key)) {throw "Case $file"}
    $limit,$list = $cases[$key]
    $tasks = $list.Split(',')
    $lines = [IO.File]::ReadAllLines($file.FullName)
    if ($lines.Count -ne (1+$tasks.Count)) {throw "Client count $file"}
    for($i=0;$i -lt $tasks.Count;$i++){
        $priority = if($tasks[$i].StartsWith('interactive:')){'Interactive'}else{'Normal'}
        $name = $tasks[$i].Replace('interactive:','')
        if ($lines[$i] -cnotmatch "^CLIENT id=$i task=$name priority=$priority verified=12 wait_p95_ns=(\d+) elapsed_p95_ns=(\d+) sha256=([a-f0-9]{64})$") {throw "Client $file ($i)"}
        if ([long]$Matches[1] -ge [long]$Matches[2]) {throw "Invalid timing $file"}
        $id = "$name-$i"
        if ($digests.ContainsKey($id) -and $digests[$id] -cne $Matches[3]) {throw "Digest changed $file ($i)"}
        $digests[$id] = $Matches[3]
    }
    $total=12*$tasks.Count
    if ($lines[-1] -cnotmatch "^PASS clients target=(--software|(?:0000)?[0-9a-fA-F]{4}:[0-9a-fA-F]{2}:[01][0-9a-fA-F]\.[0-7]) clients=$($tasks.Count) limit=$limit peak=(\d+) completed=$total pending=0 device_bytes=33554432 client_bytes=8388608 verified=all$") { throw "Summary $file" }
    $target=$Matches[1]
    if ($targets.ContainsKey($group) -and $targets[$group] -cne $target) {throw "Device changed $file"}
    if ([int]$Matches[2] -lt 1 -or [int]$Matches[2] -gt $limit) {throw "Capacity $file"}
    $targets[$group]=$target
    $counts[$group]=1+[int]$counts[$group]
    $peak[$group]=[Math]::Max([int]$peak[$group],[int]$Matches[2])
}
foreach ($group in @($targets.Keys|Sort-Object)) {
    if ($counts[$group] -ne $cases.Count) {throw "Missing case $group"}
    $target = $targets[$group]
    $report = [IO.File]::ReadAllLines((Join-Path $dir "s5-budget-$group.log"))
    $escaped = [regex]::Escape($target)
    if (!$report.Count -or $report[-1] -cnotmatch "^PASS budget target=$escaped clients=3 logical_buffer_bytes=4100 allocation_bytes=(\d+) staging_bytes=(\d+) device_limit_bytes=(\d+) client_rejections=3 device_rejections=1 reuse_hits=1 copies_verified=2 final_reserved_bytes=0$") {throw "Memory summary $group"}
    $allocation=[long]$Matches[1]
    $staging=[long]$Matches[2]
    if ($allocation -lt 4100 -or $staging -lt 4100 -or (5*$allocation+$staging) -ne [long]$Matches[3]) {throw "Allocation sizes $group"}
    if ($Policy) {
        $soft = $target -eq '--software'
        if ($soft) {$target='software'}
        $periods=if($soft){4000,8000,16000}else{4000,8000}
        foreach ($period in $periods) {
            $filesForMode=@(Get-ChildItem -LiteralPath $dir -File -Filter "s5-coexist-$group-$period-*.log"|Sort-Object Name|ForEach-Object {$_.FullName})
            $want=if($soft){1}else{3}
            if ($filesForMode.Count -ne $want) {throw "Capture count $group $period"}
            [string[]]$arguments=if($soft){@('--report')}else{@('--p99-us',"$period",'--max-misses','1')}
            $lines=@(& $Policy @arguments @filesForMode)
            if ($LASTEXITCODE -or !$lines.Count -or $lines[-1] -cnotlike "PASS coexist_policy target=$target period_ns=$($period*1000) runs=$want decision=*") {throw "Policy check $group $period"}
            $lines[-1]
        }
    }
    "DEVICE id=$group target=$($targets[$group]) cases=$($counts[$group]) peak=$($peak[$group])"
}
"PASS verify-clients groups=$($targets.Count) logs=$($files.Count) digests=$($digests.Count)"
