#requires -Version 5.1
# Offline. Only the function library is imported. No child process or GPU API.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'gpu-idle.ps1')

$positive = 0
$negative = 0
function Confirm-Value($Actual, $Expected) {
    if ($Actual -cne $Expected) { throw "Expected [$Expected], got [$Actual]" }
    $script:positive++
}
function Confirm-Refusal([string]$Expected, [scriptblock]$Action) {
    try { $null = & $Action } catch {
        if (-not $_.Exception.Message.StartsWith($Expected)) { throw }
        $script:negative++
        return
    }
    throw "Missing refusal: $Expected"
}

$bdf = Resolve-SmokePci '00000000:AD:1F.7' '0000:ad:1f.7'
Confirm-Value $bdf '0000:ad:1f.7'
Confirm-Value (Resolve-SmokePci 'cafe:00:00.0' '0000CAFE:00:00.0') 'cafe:00:00.0'
foreach ($bad in '', '3', '0001CAFE:00:00.0', '0000:ad:20.0', '0000:ad:01.8', '0000:ad:01.0,0000:ad:01.1') {
    Confirm-Refusal 'Invalid PCI address' { Resolve-SmokePci $bad }
}
Confirm-Refusal 'GCL_REQUIRE_PCI conflicts' { Resolve-SmokePci $bdf '0000:ad:1f.6' }

$smi = 'mock-smi'
$gcl = 'mock-gcl'
$smokeGpuUuid = $null
$idle = '00000000:AD:1F.7, 0, 0, 0, 0, 32, 580.01, GPU-11111111-2222-3333-4444-555555555555'
$telemetry = $idle
$clients = ''
$warningText = ''
$listText = ''
$calls = @()
function Invoke-GpuTool([string]$Label, [string]$Tool, [string]$Arguments, [int]$Seconds = 15) {
    $script:calls += $Label
    $query = '--id=00000000:ad:1f.7 --format=csv,noheader,nounits'
    if ($Tool -ceq $smi -and $Arguments -ceq "$query --query-gpu=pci.bus_id,utilization.gpu,utilization.encoder,utilization.decoder,encoder.stats.sessionCount,memory.used,driver_version,uuid") {
        return [pscustomobject]@{ stdout = $telemetry; stderr = '' }
    }
    if ($Tool -ceq $smi -and $Arguments -ceq "$query --query-compute-apps=pid") {
        return [pscustomobject]@{ stdout = $clients; stderr = $warningText }
    }
    if ($Tool -ceq $gcl -and $Arguments -ceq 'list') {
        return [pscustomobject]@{ stdout = $listText; stderr = '' }
    }
    throw "Unexpected mock call: $Tool $Arguments"
}

Assert-GpuIdle 'first'
Confirm-Value ($calls -join ',') 'first-idle,first-processes'
$telemetry = $idle.Substring(4).Replace(', 32,', ', 0,')
Assert-GpuIdle 'second'
Confirm-Value $smokeGpuUuid 'GPU-11111111-2222-3333-4444-555555555555'
foreach ($i in 1..5) {
    $row = $idle -split ', '
    $row[$i] = 'N/A'
    $telemetry = $row -join ', '
    Confirm-Refusal 'Unknown ' { Assert-GpuIdle 'unavailable' }
    $row[$i] = if ($i -eq 5) { '33' } else { '1' }
    $telemetry = $row -join ', '
    Confirm-Refusal 'GPU busy' { Assert-GpuIdle 'busy' }
}
foreach ($telemetry in '', "$idle`r`n$idle", $idle.Replace('AD:', 'AE:'), $idle.Replace('580.01', 'N/A'), $idle.Replace('GPU-', '')) {
    Confirm-Refusal 'Cannot verify GPU' { Assert-GpuIdle 'invalid' }
}
$telemetry = $idle.Replace('11111111', '22222222')
Confirm-Refusal 'GPU identity changed' { Assert-GpuIdle 'replaced' }
$telemetry = $idle
foreach ($clients in 'N/A', '[N/A]', '[Not Supported]', '123', "123`r`n456") {
    Confirm-Refusal 'Compute activity' { Assert-GpuIdle 'clients' }
}
$clients = ''
$warningText = 'No permission'
Confirm-Refusal 'Compute activity' { Assert-GpuIdle 'no-visibility' }
$warningText = ''

$cuda = "cuda 3: Example cuda_api=13000 pci=0000:AD:1F.7 d3dkmt luid=0123456789abcdef pci=$bdf wddm_raw=3100"
$cl = "opencl 1: Example driver=1.2 pci=0000$bdf"
$other = $cuda.Replace('cuda 3:', 'cuda 0:').Replace('AD:', '01:').Replace('ad:', '01:')
$listText = "$other`r`n$cuda`r`n$cl`r`n"
$calls = @()
Confirm-Value (Find-GpuIndex 'select' 'cuda') 3
Confirm-Value ($calls -join ',') 'select-before-list-idle,select-before-list-processes,select-list'
Confirm-Value (Find-GpuIndex 'select' 'opencl') 1
$listText = "$cuda`n$cuda"
Confirm-Refusal 'Expected exactly one' { Find-GpuIndex 'duplicate' 'cuda' }
$listText = "$cuda`n" + $other.Replace('cuda 0:', 'cuda 3:')
Confirm-Refusal 'Ambiguous' { Find-GpuIndex 'duplicate-index' 'cuda' }
foreach ($listText in $cuda.Replace('AD:', '01:'), $cuda.Replace('ad:', '01:'), $cuda.Replace('d3dkmt', 'unverified')) {
    Confirm-Refusal 'Adapter not verified' { Find-GpuIndex 'mismatch' 'cuda' }
}
$listText = $cl.Replace('.7', '.70')
Confirm-Refusal 'Expected exactly one' { Find-GpuIndex 'partial-address' 'opencl' }
$calls = @()
$telemetry = $idle.Replace(', 0, 0, 0, 0,', ', 0, 0, 0, 1,')
Confirm-Refusal 'GPU busy' { Find-GpuIndex 'encoding' 'cuda' }
Confirm-Value ($calls -join ',') 'encoding-before-list-idle'

# No OS process lookup or exchange binary. Test the real two-card gate with
# one desktop adapter and one dedicated adapter, including the post-run read.
function Get-Process {
    [CmdletBinding()]
    param([int]$Id)
    if ($Id -eq 11) { return [pscustomobject]@{ ProcessName='dwm' } }
    if ($Id -eq 12) { return [pscustomobject]@{ ProcessName='chrome' } }
    if ($Id -eq 13) { return [pscustomobject]@{ ProcessName='other' } }
    throw 'Missing process'
}
function Invoke-ExchangeTool([string]$Label,[string]$Tool,[string]$Arguments) {
    $query = "--id=0000$expectedPci --format=csv,noheader,nounits"
    if ($Tool -ceq $smi -and $Arguments -ceq "$query --query-gpu=index,pci.bus_id,utilization.gpu,utilization.encoder,utilization.decoder,encoder.stats.sessionCount,memory.used,driver_version,uuid") {
        return $exchangeRow
    }
    if ($Tool -ceq $smi -and $Arguments -ceq "$query --query-compute-apps=pid") {
        if ($Label -eq 'after-apps') { throw 'Unexpected post-run process query' }
        return $clients
    }
    throw "Unexpected exchange call: $Tool $Arguments"
}

$DesktopPci = $bdf
$expectedPci = $DesktopPci
$desktopRow = '3, ' + $idle.Replace(', 0, 0, 0, 0, 32,', ', 3, 0, 0, 0, 384,')
$exchangeRow = $desktopRow
$clients = "11`r`n12"
$desktopDevice = Get-ExchangeIdentity 'before' $expectedPci $true
Confirm-Value $desktopDevice.Index '3'
Confirm-Value $desktopDevice.Uuid '11111111222233334444555555555555'
Confirm-Value $desktopDevice.Driver '580.01'
foreach ($i in 2..6) {
    $row = $desktopRow -split ', '
    $row[$i] = '[N/A]'
    $exchangeRow = $row -join ', '
    Confirm-Refusal 'Unknown ' { Get-ExchangeIdentity 'ready' $expectedPci $true }
    $row[$i] = @(0,0,4,1,1,1,385)[$i]
    $exchangeRow = $row -join ', '
    Confirm-Refusal 'GPU busy' { Get-ExchangeIdentity 'ready' $expectedPci $true }
    if ($i -in 3,4,5) { Confirm-Refusal 'GPU busy' { Get-ExchangeIdentity 'after' $expectedPci $false } }
}
$exchangeRow = $desktopRow
foreach ($clients in 'N/A', '[Not Supported]', '0', "11`nunknown", '11 12') {
    Confirm-Refusal 'Cannot identify' { Get-ExchangeIdentity 'ready' $expectedPci $true }
}
$clients = "11`n13"
Confirm-Refusal 'Other GPU client' { Get-ExchangeIdentity 'ready' $expectedPci $true }
$clients = '99'
Confirm-Refusal 'Missing process' { Get-ExchangeIdentity 'ready' $expectedPci $true }
$expectedPci = '0000:01:00.0'
Confirm-Refusal 'Cannot verify GPU' { Get-ExchangeIdentity 'ready' $expectedPci $true }
$secondRow = '7, ' + $idle.Replace('AD:1F.7', '01:00.0').Replace('11111111','33333333')
$exchangeRow = $secondRow
$clients = '11'
Confirm-Refusal 'Compute activity' { Get-ExchangeIdentity 'ready' $expectedPci $true }
$clients = ''
Confirm-Value (Get-ExchangeIdentity 'ready' $expectedPci $true).Index '7'
$exchangeRow = $secondRow.Replace(', 32,', ', 384,')
Confirm-Refusal 'GPU busy' { Get-ExchangeIdentity 'ready' $expectedPci $true }
Confirm-Value (Get-ExchangeIdentity 'after' $expectedPci $false).Index '7'
$exchangeRow = "$secondRow`n$secondRow"
Confirm-Refusal 'Invalid NVIDIA identity' { Get-ExchangeIdentity 'ready' $expectedPci $true }
Write-Output "PASS gpu-idle positive=$positive rejected=$negative hardware=0 PS=$($PSVersionTable.PSVersion)"
