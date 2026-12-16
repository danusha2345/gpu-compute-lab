#requires -Version 5.1
# Shared by smoke-gpu.ps1 and host-exchange.ps1. Each caller supplies its
# own command runner, which throws on timeout or a nonzero exit.
$script:gpuIdleFields = 'pci.bus_id,utilization.gpu,utilization.encoder,utilization.decoder,encoder.stats.sessionCount,memory.used,driver_version,uuid'

function Resolve-SmokePci([string]$Address, [string]$Pin) {
    $pattern = '\A(?:0000)?([0-9a-f]{4}:[0-9a-f]{2}:[01][0-9a-f]\.[0-7])\z'
    if ($Address -notmatch $pattern) { throw "Invalid PCI address: $Address" }
    $canonical = $Matches[1].ToLowerInvariant()
    if ($Pin -and ($Pin -notmatch $pattern -or $Matches[1] -ne $canonical)) {
        throw 'GCL_REQUIRE_PCI conflicts with selected device'
    }
    return $canonical
}

function ConvertFrom-GpuTelemetry([string]$Address, [string]$Line, [switch]$Desktop, [switch]$AfterRun) {
    $values = @($Line.Trim() -split '\s*,\s*')
    if ($Line.Trim() -match '[\r\n]' -or $values.Count -ne 8 -or
        $values[0] -notmatch ('\A(?:0000)?' + [regex]::Escape($Address) + '\z') -or
        $values[6] -notmatch '^[0-9]+(?:\.[0-9]+)+$' -or
        $values[7] -notmatch '^GPU-[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$' -or
        $values[7] -eq 'GPU-00000000-0000-0000-0000-000000000000') {
        throw "Cannot verify GPU identity and telemetry at $Address"
    }
    # A live session can report zero NVENC utilization between frames.
    # After a run, GPU and memory use may still reflect our own work.
    $limits = @(0,0,0,0,32)
    if ($Desktop) { $limits[0] = 3; $limits[4] = 384 }
    if ($AfterRun) { $limits[0] = 100; $limits[4] = [int]::MaxValue }
    $names = @('GPU utilization','NVENC utilization','NVDEC utilization','NVENC sessions','VRAM MiB')
    for ($i = 1; $i -le $names.Count; $i++) {
        $name = $names[$i-1]
        if ($values[$i] -notmatch '^[0-9]{1,9}$') { throw "Unknown $name at $Address" }
        if ([int]$values[$i] -gt $limits[$i-1]) { throw "GPU busy at $Address ($name = $($values[$i]))" }
    }
    return [pscustomobject]@{ Uuid=$values[7]; Driver=$values[6] }
}

function Assert-GpuIdle([string]$Label) {
    $query = "--id=0000$bdf --format=csv,noheader,nounits"
    $gpu = Invoke-GpuTool "$Label-idle" $smi "$query --query-gpu=$script:gpuIdleFields"
    if ($gpu.stderr.Trim()) { throw "Cannot verify GPU telemetry at $bdf" }
    $sample = ConvertFrom-GpuTelemetry $bdf $gpu.stdout
    if ($script:smokeGpuUuid -and $sample.Uuid -ne $script:smokeGpuUuid) {
        throw "GPU identity changed at $bdf"
    }
    $apps = Invoke-GpuTool "$Label-processes" $smi "$query --query-compute-apps=pid"
    # Only an empty, successful response confirms no visible compute clients.
    if ($apps.stderr.Trim() -or $apps.stdout.Trim()) {
        throw "Compute activity or unavailable process report at $bdf"
    }
    $script:smokeGpuUuid = $sample.Uuid
}

function Get-ExchangeIdentity([string]$Label,[string]$Address,[bool]$CheckIdle) {
    $query = "--id=0000$Address --format=csv,noheader,nounits"
    $row = Invoke-ExchangeTool $Label $smi "$query --query-gpu=index,$script:gpuIdleFields"
    if ($row -notmatch '\A(0|[1-9][0-9]*),[ \t]*([^\r\n]+)\z') {
        throw "Invalid NVIDIA identity at $Address"
    }
    $index = $Matches[1]
    $display = $Address -ceq $DesktopPci
    $sample = ConvertFrom-GpuTelemetry $Address $Matches[2] -Desktop:$display -AfterRun:(!$CheckIdle)
    if ($CheckIdle) {
        $apps = Invoke-ExchangeTool "$Label-apps" $smi "$query --query-compute-apps=pid"
        if ($apps -and $display) {
            $allowed = 'dwm','explorer','SearchHost','ShellExperienceHost','ShellHost','StartMenuExperienceHost','WUDFHost','browser','chrome'
            foreach ($item in ($apps -split '\r?\n')) {
                if ($item -notmatch '^[1-9][0-9]*$') { throw 'Cannot identify the display applications' }
                $processName = (Get-Process -Id ([int]$item) -ErrorAction Stop).ProcessName
                if ($processName -notin $allowed) { throw "Other GPU client on $Address ($processName)" }
            }
        } elseif ($apps) {
            throw "Compute activity or unknown client on $Address"
        }
    }
    $uuid = $sample.Uuid.Substring(4).Replace('-','').ToLowerInvariant()
    [pscustomobject]@{ Pci=$Address; Index=$index; Uuid=$uuid; Driver=$sample.Driver }
}

function Find-GpuIndex([string]$Label, [ValidateSet('cuda','opencl')][string]$Backend) {
    Assert-GpuIdle "$Label-before-list"
    $list = Invoke-GpuTool "$Label-list" $gcl 'list' 30
    $pci = '(?:0000)?' + [regex]::Escape($bdf)
    $rows = @($list.stdout -split '\r?\n' | Where-Object { $_ -match "^$Backend [0-9]+: " })
    $hits = @($rows | Where-Object { $_ -match " pci=$pci(?=\s|$)" })
    if ($hits.Count -ne 1) { throw "Expected exactly one $Backend device at $bdf, found $($hits.Count)" }
    # cuda::devices emits both the CUDA BDF and the WDDM adapter's BDF.
    $suffix = " pci=$pci"
    if ($Backend -eq 'cuda') { $suffix += " d3dkmt luid=[0-9a-f]{16} pci=$pci wddm_raw=[0-9]+" }
    if ($hits[0] -match 'unverified' -or $hits[0] -notmatch "^$Backend ([0-9]+): (?:(?! pci=).)+$suffix$") {
        throw "Adapter not verified at $bdf"
    }
    $index = $Matches[1]
    if (@($rows | Where-Object { $_ -match "^$Backend $($index): " }).Count -ne 1) {
        throw "Ambiguous $Backend index at $bdf"
    }
    return [int]$index
}
