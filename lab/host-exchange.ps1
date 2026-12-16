#requires -Version 5.1
# cargo build --offline --locked --release --example peer_probe --example host_exchange --example route_report
# .\lab\host-exchange.ps1 0000:01:00.0 0000:21:00.0
[CmdletBinding()]
param(
    [Parameter(Mandatory,Position=0)] [string] $PciA,
    [Parameter(Mandatory,Position=1)] [string] $PciB,
    # Opt in explicitly for one Windows display adapter, never both.
    [string] $DesktopPci,
    [string] $BinDir = (Join-Path $PSScriptRoot '..\target\release\examples'),
    [ValidateRange(15,900)] [int] $TimeoutSeconds = 180
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function ConvertTo-ExchangePci([string] $Text) {
    if ($Text -notmatch '\A(?:0000)?([0-9a-f]{4}:[0-9a-f]{2}:[01][0-9a-f]\.[0-7])\z') {
        throw "Invalid PCI address $Text"
    }
    $Matches[1].ToLowerInvariant()
}

$pair = @((ConvertTo-ExchangePci $PciA), (ConvertTo-ExchangePci $PciB))
if ($pair[0] -eq $pair[1]) { throw 'Two distinct PCI addresses required' }
if ($DesktopPci) {
    $DesktopPci = ConvertTo-ExchangePci $DesktopPci
    if ($DesktopPci -notin $pair) { throw 'Desktop adapter must belong to the requested pair' }
}
$key = $pair -join ','
if ($env:GCL_REQUIRE_PAIR -and $env:GCL_REQUIRE_PAIR -cne $key) {
    throw 'GCL_REQUIRE_PAIR conflicts with requested order'
}
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$probe = (Resolve-Path -LiteralPath (Join-Path $BinDir 'peer_probe.exe')).Path
$client = (Resolve-Path -LiteralPath (Join-Path $BinDir 'host_exchange.exe')).Path
$reporter = (Resolve-Path -LiteralPath (Join-Path $BinDir 'route_report.exe')).Path
$smi = (Get-Command nvidia-smi.exe -CommandType Application | Select-Object -First 1).Source
$name = 'host-exchange-{0}-{1}' -f [DateTime]::UtcNow.ToString('yyyyMMddTHHmmssZ'),[guid]::NewGuid().ToString('N')
$folder = (New-Item -ItemType Directory -Path (Join-Path $root "results\$name")).FullName
Write-Host "Evidence directory $folder"
$manifest = Join-Path $folder 'run.txt'
"pair=$key node=$env:COMPUTERNAME os=$([Environment]::OSVersion) direct=NOT_RUN desktop=$DesktopPci" |
    Set-Content -LiteralPath $manifest -Encoding UTF8
foreach ($path in $probe,$client,$reporter,$smi,$PSCommandPath) {
    "sha256=$((Get-FileHash -LiteralPath $path).Hash) file=$path" |
        Add-Content -LiteralPath $manifest -Encoding UTF8
}

function Invoke-ExchangeTool([string] $Label, [string] $Tool, [string] $Arguments, [int] $Seconds = 30) {
    $p = New-Object System.Diagnostics.Process
    $p.StartInfo.FileName = $Tool
    $p.StartInfo.Arguments = $Arguments
    $p.StartInfo.WorkingDirectory = $root
    $p.StartInfo.UseShellExecute = $false
    $p.StartInfo.CreateNoWindow = $true
    $p.StartInfo.RedirectStandardOutput = $true
    $p.StartInfo.RedirectStandardError = $true
    if ($Tool -eq $client) { $p.StartInfo.EnvironmentVariables['GCL_REQUIRE_PAIR'] = $key }
    try {
        if (-not $p.Start()) { throw "Cannot start $Label" }
        $stdout = $p.StandardOutput.ReadToEndAsync()
        $stderr = $p.StandardError.ReadToEndAsync()
        $done = $p.WaitForExit(1000 * $Seconds)
        if (-not $done) {
            $p.Kill()
            if (-not $p.WaitForExit(5000)) { throw "$Label timed out and did not exit" }
        }
        $text = $stdout.GetAwaiter().GetResult()
        $errors = $stderr.GetAwaiter().GetResult()
        [IO.File]::WriteAllText((Join-Path $folder "$Label.stdout"), $text)
        [IO.File]::WriteAllText((Join-Path $folder "$Label.stderr"), $errors)
        "{0:o} {1} {2} {3} exit={4} timed_out={5}" -f [DateTime]::UtcNow,$Label,$Tool,$Arguments,$p.ExitCode,(!$done) |
            Add-Content -LiteralPath $manifest -Encoding UTF8
        if (-not $done -or $p.ExitCode -ne 0) { throw "$Label failed, see $folder ($errors)" }
        return $text.Trim()
    } finally {
        $p.Dispose()
    }
}

function Get-ExchangeIdentity([string] $Label,[string] $Address,[bool] $CheckIdle) {
    $query = "--id=0000$Address --format=csv,noheader,nounits"
    $row = Invoke-ExchangeTool $Label $smi "$query --query-gpu=index,pci.bus_id,uuid,driver_version,utilization.gpu,memory.used"
    $fields = @($row -split '\s*,\s*')
    if ($fields.Count -ne 6 -or $fields[0] -notmatch '^\d+$' -or
        (ConvertTo-ExchangePci $fields[1]) -cne $Address -or
        $fields[2] -notmatch '^GPU-[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$' -or
        $fields[3] -notmatch '^\d+(?:\.\d+)+$') { throw "Invalid NVIDIA identity $row" }
    if ($CheckIdle) {
        $display = $Address -ceq $DesktopPci
        $maxUtil = if ($display) { 3 } else { 0 }
        $maxMiB = if ($display) { 384 } else { 32 }
        if ($fields[4] -notmatch '^\d+$' -or [int]$fields[4] -gt $maxUtil -or
            $fields[5] -notmatch '^\d+$' -or [int]$fields[5] -gt $maxMiB) {
            throw "GPU busy or unknown telemetry $row"
        }
        $apps = Invoke-ExchangeTool "$Label-apps" $smi "$query --query-compute-apps=pid"
        if ($apps -and $display) {
            $allowed = 'dwm','explorer','SearchHost','ShellExperienceHost','ShellHost','StartMenuExperienceHost','WUDFHost','browser','chrome'
            foreach ($item in ($apps -split '\s+')) {
                if ($item -notmatch '^\d+$') { throw 'Cannot identify the display applications' }
                $processName = (Get-Process -Id ([int]$item) -ErrorAction Stop).ProcessName
                if ($processName -notin $allowed) { throw "Other GPU client on $Address ($processName)" }
            }
        } elseif ($apps) {
            throw "Compute activity or unknown client on $Address ($apps)"
        }
    }
    $uuid = $fields[2].Substring(4).Replace('-','').ToLowerInvariant()
    if ($uuid -eq ('0' * 32)) { throw "Empty GPU UUID $Address" }
    [pscustomobject]@{ Pci=$Address; Index=$fields[0]; Uuid=$uuid; Driver=$fields[3] }
}

function Confirm-ExchangeIdentity([string] $Text, $Device) {
    $prefix = "CUDA pci=$($Device.Pci) uuid=$($Device.Uuid) driver_api="
    $rows = @($Text -split '\r?\n' | Where-Object { $_.StartsWith($prefix) })
    if ($rows.Count -ne 1 -or $rows[0] -notmatch ' driver_api=[1-9]\d*$') {
        throw "CUDA UUID mismatch or missing at $($Device.Pci)"
    }
}

function Confirm-ExchangeResults([string] $Text) {
    $rows = @($Text -split '\r?\n')
    if ($rows[-1] -cne 'PASS host_exchange complete directions=2 sizes=5 corruption_rejected=2 direct=NOT_RUN') {
        throw 'Incomplete host exchange'
    }
    foreach ($addr in $pair) {
        if ($rows -cnotcontains "PASS corruption receiver=$addr flipped_bits=1 gpu_mismatches=1 cpu_mismatches=1") {
            throw "Missing corruption control $addr"
        }
    }
    $routes = @("PINNED_HOST src=$($pair[0]) dst=$($pair[1])", "PINNED_HOST src=$($pair[1]) dst=$($pair[0])", 'INDEPENDENT GPUs=2 work=generate_per_gpu')
    foreach ($size in 4096,65536,1048576,16777216,67108864) {
        foreach ($route in $routes) {
            $copied = if ($route.StartsWith('PINNED_HOST')) { [long]42 * $size } else { 0 }
            $prefix = "PASS host_exchange route=$route bytes=$size warmup=1 samples=21 timed_copy_bytes=$copied "
            $matchRows = @($rows | Where-Object { $_.StartsWith($prefix) })
            if ($matchRows.Count -ne 1 -or $matchRows[0] -cnotmatch ' median_ns=(\d+) p95_ns=(\d+) .* samples_ns=\[(\d+(?:,\d+){20})\] .* gpu_check=PASS cpu_check=PASS guards=PASS$') {
                throw "Missing or malformed samples $route $size"
            }
            $times = @($Matches[3].Split(',') | ForEach-Object { [long]$_ } | Sort-Object)
            if ($times[0] -le 0 -or $times[10] -ne [long]$Matches[1] -or $times[19] -ne [long]$Matches[2]) {
                throw "Timing mismatch $route $size"
            }
        }
    }
}

$before = @(foreach ($addr in $pair) { Get-ExchangeIdentity ("before-$addr".Replace(':','-')) $addr $true })
if ($before[0].Uuid -eq $before[1].Uuid -or $before[0].Index -eq $before[1].Index -or $before[0].Driver -ne $before[1].Driver) {
    throw 'Expected two distinct NVIDIA GPUs with a common driver'
}
$topology = Invoke-ExchangeTool 'topology' $smi 'topo -m'
foreach ($d in $before) {
    if ($topology -notmatch "(?m)^\s*GPU$($d.Index)\s") { throw "Missing topology entry GPU$($d.Index)" }
    "device=GPU$($d.Index) pci=$($d.Pci) uuid=$($d.Uuid) display_driver=$($d.Driver)" |
        Add-Content -LiteralPath $manifest -Encoding UTF8
}
$inventory = Invoke-ExchangeTool 'peer_probe' $probe ($pair -join ' ')
foreach ($d in $before) { Confirm-ExchangeIdentity $inventory $d }
Start-Sleep -Milliseconds 1200
foreach ($phase in 'ready','after') {
    foreach ($d in $before) {
        $now = Get-ExchangeIdentity "$phase-GPU$($d.Index)" $d.Pci ($phase -eq 'ready')
        if ($now.Uuid -cne $d.Uuid -or $now.Index -ne $d.Index -or $now.Driver -cne $d.Driver) {
            throw "Device identity changed at $($d.Pci)"
        }
    }
    if ($phase -eq 'ready') {
        $result = Invoke-ExchangeTool 'host_exchange' $client ($pair -join ' ') $TimeoutSeconds
        foreach ($d in $before) { Confirm-ExchangeIdentity $result $d }
        Confirm-ExchangeResults $result
    }
}
# Keep machine identifiers in the private inputs. Publish only the validated
# aggregate after both driver-identity checks and the offline cross-check.
$routeArgs = '--strict "{0}" "{1}"' -f (Join-Path $folder 'peer_probe.stdout'),(Join-Path $folder 'host_exchange.stdout')
$report = Invoke-ExchangeTool 'route_report' $reporter $routeArgs
$records = @($report -split '\r?\n')
$header = $records[0] | ConvertFrom-Json
if ($records.Count -ne 18 -or $header.schema -ne 1 -or $header.identity -cne 'verified' -or
    $header.a -cne $pair[0] -or $header.b -cne $pair[1]) {
    throw 'Invalid route report or mismatched pair'
}
[IO.File]::WriteAllText((Join-Path $folder 'routes.jsonl'),$report + [Environment]::NewLine)
Write-Output $report
"PASS verified pair=$key evidence=$folder direct=NOT_RUN" | Tee-Object -FilePath (Join-Path $folder 'verified.txt')
