#requires -Version 5.1
# Read-only EPYC inventory. No raw tool output, process list or persistent IDs.
# powershell.exe -NoProfile -File .\lab\ga10x-inventory.ps1
[CmdletBinding()]
param()
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$targets = @('0000:01:00.0', '0000:21:00.0')
$expectedId = '10de:2204'
$tool = Get-Command nvidia-smi.exe -CommandType Application -ErrorAction SilentlyContinue |
    Select-Object -First 1

function Invoke-GaRead([string] $Arguments) {
    if ($null -eq $tool) { return }
    $p = New-Object System.Diagnostics.Process
    try {
        $p.StartInfo.FileName = $tool.Source
        $p.StartInfo.Arguments = $Arguments
        $p.StartInfo.UseShellExecute = $false
        $p.StartInfo.CreateNoWindow = $true
        $p.StartInfo.RedirectStandardOutput = $true
        $p.StartInfo.RedirectStandardError = $true
        if (-not $p.Start()) { return }
        $out = $p.StandardOutput.ReadToEndAsync()
        $err = $p.StandardError.ReadToEndAsync()
        if (-not $p.WaitForExit(12000)) {
            $p.Kill()
            return
        }
        $text = $out.GetAwaiter().GetResult()
        $null = $err.GetAwaiter().GetResult()
        if ($p.ExitCode -eq 0) { return $text }
    } catch {
        # Tool and driver messages can contain local paths. Do not forward.
        return
    } finally {
        $p.Dispose()
    }
}

function Get-GaRows([string[]] $Fields) {
    $query = ($Fields -join ',')
    $text = Invoke-GaRead "--query-gpu=$query --format=csv,noheader,nounits"
    if (-not $text) { return }
    foreach ($line in ($text -split '\r?\n')) {
        # The allowlist contains only numeric, BDF, enum and version fields.
        $cells = @($line.Split(',') | ForEach-Object { $_.Trim().Trim('"') })
        if ($cells.Count -ne $Fields.Count -or $cells[0] -notmatch '^[0-9]{1,4}$') { continue }
        if ($cells[1] -notmatch '^(?:0000)?([0-9a-f]{4}:[0-9a-f]{2}:[01][0-9a-f]\.[0-7])$') { continue }
        $address = $Matches[1].ToLowerInvariant()
        if ($address -notin $targets) { continue }
        $row = @{ index = [int] $cells[0]; pci = $address }
        for ($i = 2; $i -lt $Fields.Count; $i++) { $row[$Fields[$i]] = $cells[$i] }
        $row
    }
}

function ConvertTo-GaId([string] $Value) {
    # NVML encodes DEVICE:VENDOR in the high:low halves of a DWORD.
    if ($Value -match '^(?:0x)?([0-9a-f]{4})([0-9a-f]{4})$' -and
        $Matches[1] -notin @('0000','ffff') -and $Matches[2] -notin @('0000','ffff')) {
        return ($Matches[2] + ':' + $Matches[1]).ToLowerInvariant()
    }
}

function ConvertTo-GaInteger([string] $Value) {
    if ($Value -match '^[1-9][0-9]{0,7}$') { return [int] $Value }
}

function Get-GaLink($Row, [string] $When) {
    $gen = ConvertTo-GaInteger $Row["pcie.link.gen.$When"]
    $width = ConvertTo-GaInteger $Row["pcie.link.width.$When"]
    if ($width -notin @(1,2,4,8,12,16,32)) { $width = $null }
    # Signalling rate per lane, not measured payload bandwidth.
    $rates = @(0,2.5,5,8,16,32,64,128)
    $rate = $null
    if ($null -ne $gen -and $gen -lt $rates.Count) { $rate = $rates[$gen] }
    [ordered]@{ generation = $gen; width_lanes = $width; gt_s_per_lane = $rate }
}

function Get-GaRoute([string] $Matrix, [int] $From, [int] $To) {
    # Map by column label, not by row order. Never copy the CPU/NIC legend.
    # Windows drivers can underline column labels even on redirected stdout.
    $Matrix = $Matrix -replace '\x1b\[[0-9;]*m', ''
    $column = 0
    $result = $null
    foreach ($line in ($Matrix -split '\r?\n')) {
        $cells = @($line.Trim() -split '\s+')
        if ($cells.Count -lt 2) { continue }
        if ($cells[0] -match '^GPU[0-9]+$' -and $cells[1] -match '^GPU[0-9]+$') {
            for ($i = 0; $i -lt $cells.Count; $i++) {
                if ($cells[$i] -eq "GPU$To") { $column = $i + 1 }
            }
        } elseif ($column -gt 0 -and $cells[0] -eq "GPU$From" -and $column -lt $cells.Count) {
            if ($null -ne $result) { return }
            if ($cells[$column] -match '^(PIX|PXB|PHB|NODE|SYS|SOC|NV[0-9]+)$') {
                $result = $cells[$column].ToUpperInvariant()
            }
        }
    }
    return $result
}

$base = @('index','pci.bus_id')
$fields = @('name','pci.device_id','pci.sub_device_id','driver_version','vbios_version',
            'memory.total','driver_model.current','display_active',
            'pcie.link.gen.current','pcie.link.gen.max',
            'pcie.link.width.current','pcie.link.width.max')
$rows = @(Get-GaRows ($base + $fields))
if ($rows.Count -eq 0 -and $null -ne $tool) {
    # Older drivers can reject an entire query over one unknown column.
    $rows = @(Get-GaRows $base)
    if ($rows.Count -gt 0) {
        foreach ($field in $fields) {
            $part = @(Get-GaRows ($base + $field))
            foreach ($row in $rows) {
                $found = @($part | Where-Object { $_.pci -eq $row.pci -and $_.index -eq $row.index })
                if ($found.Count -eq 1) { $row[$field] = $found[0][$field] }
            }
        }
    }
}

$missing = @()
$cards = @()
foreach ($target in $targets) {
    $hits = @($rows | Where-Object { $_.pci -eq $target })
    if ($hits.Count -ne 1) {
        $missing += "$target unavailable_or_ambiguous"
        continue
    }
    $r = $hits[0]
    $id = ConvertTo-GaId $r['pci.device_id']
    $card = [ordered]@{
        pci = $target
        index = $r.index
        model = $(if ($r['name'] -match '^(?:NVIDIA )?GeForce RTX 3090$') { 'GeForce RTX 3090' })
        pci_id = $id
        expected_ga102 = ($id -eq $expectedId)
        subsystem_id = ConvertTo-GaId $r['pci.sub_device_id']
        memory_mib = ConvertTo-GaInteger $r['memory.total']
        driver_version = $(if ($r['driver_version'] -match '^[0-9]{1,5}(\.[0-9]{1,5}){1,4}$') { $r['driver_version'] })
        driver_model = $(if ($r['driver_model.current'] -in @('WDDM','TCC','MCDM')) { $r['driver_model.current'] })
        vbios_version = $(if ($r['vbios_version'] -match '^[0-9a-f]{1,4}(\.[0-9a-f]{1,4}){2,7}$') { $r['vbios_version'] })
        display_active = $(if ($r['display_active'] -in @('Enabled','Disabled')) { $r['display_active'] })
        pcie_current = Get-GaLink $r 'current'
        pcie_max = Get-GaLink $r 'max'
    }
    if (-not $card.expected_ga102) { $missing += "$target expected_10de_2204_unconfirmed" }
    foreach ($key in @($card.Keys)) {
        if ($null -eq $card[$key]) {
            # Windows PowerShell otherwise serializes AutomationNull as {}.
            $card[$key] = $null
            $missing += "$target $key"
        }
    }
    foreach ($k in @('pcie_current','pcie_max')) {
        foreach ($key in @($card[$k].Keys)) {
            if ($null -eq $card[$k][$key]) {
                $card[$k][$key] = $null
                $missing += "$target $k.$key"
            }
        }
    }
    $cards += $card
}

$ab = $null
$ba = $null
if ($cards.Count -eq 2 -and $cards[0].index -ne $cards[1].index) {
    $matrix = Invoke-GaRead 'topo -m'
    $after = @(Get-GaRows $base)
    $stable = $true
    foreach ($card in $cards) {
        $same = @($after | Where-Object { $_.pci -eq $card.pci })
        if ($same.Count -ne 1 -or $same[0].index -ne $card.index) { $stable = $false }
    }
    if ($stable -and $matrix) {
        $ab = Get-GaRoute $matrix $cards[0].index $cards[1].index
        $ba = Get-GaRoute $matrix $cards[1].index $cards[0].index
    }
}
if (-not $ab) { $ab = $null }
if (-not $ba) { $ba = $null }
if (-not $ab -or -not $ba) { $missing += 'topology_unconfirmed' }
if ($null -eq $tool) { $missing += 'nvidia_smi_unavailable' }

[ordered]@{
    schema = 'gcl.ga10x.inventory.v1'
    observed_utc = [DateTime]::UtcNow.ToString('o')
    source = 'nvidia-smi'
    status = $(if ($cards.Count -eq 0) { 'unavailable' } elseif ($missing.Count) { 'partial' } else { 'ok' })
    targets = $targets
    cards = $cards
    topology = [ordered]@{ source = 'topo -m'; a_to_b = $ab; b_to_a = $ba }
    missing = $missing
    not_established = @('pci_revision','boot_vga','exclusive_ownership','linux_driver',
        'bar_layout','iommu_isolation','gsp_authentication','recovery_console',
        'power_and_cooling_margin','direct_p2p','measured_pcie_bandwidth')
} | ConvertTo-Json -Depth 6
