#requires -Version 5.1
# Run on one idle test GPU. Only children receive the transport policy.
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [ValidatePattern('\A(?:0000)?[0-9a-fA-F]{4}:[0-9a-fA-F]{2}:[01][0-9a-fA-F]\.[0-7]\z')]
    [string] $Pci,
    [Parameter(Mandatory)] [string] $Previous,
    [Parameter(Mandatory)] [string] $Release
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$address = $Pci.Substring($Pci.Length - 12).ToLowerInvariant()
$old = (Resolve-Path -LiteralPath $Previous).Path
$current = (Resolve-Path -LiteralPath $Release).Path
$new = Join-Path $current 'examples'
# Cargo places clients in examples, distribution archives keep them beside the DLL.
if (!(Test-Path -LiteralPath $new -PathType Container)) { $new = $current }
$clients = @{old=$old; new=$new}
$library = (Resolve-Path -LiteralPath (Join-Path $current 'gcl_compat.dll')).Path
$previousDll = (Resolve-Path -LiteralPath (Join-Path $old 'gcl_compat.dll')).Path

function Invoke-TransportClient([string] $Client, [string] $Arguments, [string] $Route) {
    $p = New-Object System.Diagnostics.Process
    $p.StartInfo.FileName = $Client
    $p.StartInfo.Arguments = $Arguments
    $p.StartInfo.WorkingDirectory = Split-Path -Parent $Client
    $p.StartInfo.UseShellExecute = $false
    $p.StartInfo.CreateNoWindow = $true
    $p.StartInfo.RedirectStandardOutput = $true
    $p.StartInfo.RedirectStandardError = $true
    $vars = $p.StartInfo.EnvironmentVariables
    $vars['GCL_TRANSPORT'] = $Route
    $vars['GCL_TRACE_TRANSPORT'] = '1'
    # Fixed placement makes GPU work visible even for host-accessible buffers.
    $vars['GCL_MEMORY_MODE'] = 'staged'
    if ($Route -eq 'cpu-test') { $vars.Remove('GCL_REQUIRE_PCI') }
    else { $vars['GCL_REQUIRE_PCI'] = $address }
    try {
        if (-not $p.Start()) { throw "Cannot start $Client" }
        $out = $p.StandardOutput.ReadToEndAsync()
        $err = $p.StandardError.ReadToEndAsync()
        if (-not $p.WaitForExit(120000)) {
            $p.Kill()
            $null = $p.WaitForExit(5000)
            throw "Transport client timed out on $Route"
        }
        [pscustomobject]@{
            ProcessId=$p.Id
            ExitCode=$p.ExitCode
            Output=$out.GetAwaiter().GetResult().Trim()
            Errors=$err.GetAwaiter().GetResult().Trim()
        }
    } finally {
        $p.Dispose()
    }
}

function Confirm-TransportSuccess($Run, [string] $Api, [string] $Route, [string] $Target) {
    $lines = @($Run.Errors -split '\r?\n')
    $ready = "GCL_TRANSPORT requested=$Route actual=$Route target=$Target pid=$($Run.ProcessId) status=READY"
    if ($Run.ExitCode -ne 0 -or $lines[0] -cne $ready) {
        throw "Expected $ready, exit=$($Run.ExitCode) stderr=$($Run.Errors)"
    }
    $prefix = [regex]::Escape("actual=$Route target=$Target")
    $counts = @{}
    $submitted = [long]0
    for ($i=1; $i -lt $lines.Count; $i++) {
        $pattern = "^GCL_OP pid=$($Run.ProcessId) seq=$i $prefix op=([a-z_]+) status=OK gpu_submissions=(\d+)$"
        if ($lines[$i] -cnotmatch $pattern) { throw "Invalid trace line $($lines[$i])" }
        $op = $Matches[1]
        $next = [long]$Matches[2]
        if ($next -lt $submitted) { throw 'Submission counter reversed' }
        if ($op -in 'dispatch','copy' -and $Route -eq 'system-vulkan' -and $next -eq $submitted) {
            throw "$op did not advance the GPU queue"
        }
        $submitted = $next
        $counts[$op] = 1 + [int]$counts[$op]
    }
    if ($Route -eq 'cpu-test') {
        if ($submitted -ne 0 -or $lines.Count -ne 47) { throw 'Invalid CPU trace' }
        $identity = 'target=cpu-test gpu_submissions=0'
    } else {
        if ($submitted -le 0) { throw 'Missing GPU work' }
        $identity = "pci=$Target"
    }
    if ($Api -eq 'vulkan') {
        $expected = 'PASS vk_compute provider=gcl_compat mode=range input_bytes=4 poisoned_tails=2 headers=2 last=u32_max extra_dispatches=3 pack=8 nonces=1572864 hits=6142 '
        if ($counts['dispatch'] -ne 9 -or !$Run.Output.StartsWith($expected) -or
            $Run.Output -cnotmatch ' warmup=1 repeats=5 verified_masks=196608 samples_ns=\[[1-9]\d*(?:, [1-9]\d*){4}\] submit_wait_ns=\[[1-9]\d*(?:, [1-9]\d*){4}\]$') {
            throw "Range verification failed $($Run.Output)"
        }
        return "dispatches=9 hits=6142 gpu_submissions=$submitted"
    }
    $expected = [regex]::Escape("PASS api=$Api $identity bytes=4100 copy_bytes=4088 checksum=7d6aa6d9a6f496cd warmup=1 samples=9 median_ns=")
    if ($Run.Output -cnotmatch "^$expected[1-9]\d*$" -or $counts['fill'] -ne 1 -or
        $counts['write'] -ne 10 -or $counts['copy'] -ne 10 -or $counts['read'] -ne 10 -or
        $counts['alloc'] -ne 2 -or $counts['free'] -ne 2) {
        throw "ABI verification failed $($Run.Output)"
    }
    "checksum=7d6aa6d9a6f496cd gpu_submissions=$submitted"
}

function Test-TransportCase([string] $Version,[string] $Api,[string] $Route,[switch] $OldLibrary) {
    $dll = if ($OldLibrary) { $previousDll } else { $library }
    $target = if ($Route -eq 'cpu-test') { 'cpu-test' } else { $address }
    if ($Api -eq 'vulkan') {
        $exe = Join-Path $clients[$Version] 'vk_compute.exe'
        $arguments = '"{0}" range' -f $dll
    } else {
        $exe = Join-Path $clients[$Version] 'abi.exe'
        $arguments = '{0} "{1}" {2}' -f $Api,$dll,$target
    }
    $id = "client=$Version api=$Api request=$Route target=$target"
    $r = Invoke-TransportClient $exe $arguments $Route
    if ($OldLibrary -or $Route -eq 'gcl-kmd') {
        if ($r.ExitCode -ne 1 -or $r.Output -or $r.Errors -match 'GCL_OP|READY|actual=system-vulkan|actual=cpu-test|PASS') {
            throw "Unexpected result $id exit=$($r.ExitCode) $($r.Output) $($r.Errors)"
        }
        if ($OldLibrary) {
            if ($r.Errors -cne 'Error: "explicit transport requires gclTransportV1"') {
                throw "Missing-export check failed $id $($r.Errors)"
            }
            "PASS $id dll=old rejected=missing_gclTransportV1"
            return
        }
        # An arbitrary nonzero exit is insufficient. Check both the DLL's
        # route refusal and the specific diagnostic returned to this client.
        $lines = @($r.Errors -split '\r?\n')
        $unavailable = 'GCL_TRANSPORT requested=gcl-kmd actual=NONE target={0} status=UNAVAILABLE reason="gcl-kmd memory transport is unavailable in this build"' -f $address
        $why = if ($Version -eq 'new') {
            if ($Api -eq 'vulkan') { 'requested transport unavailable or mismatched (actual=0)' }
            else { 'transport gcl-kmd unavailable or mismatched (actual=0)' }
        } elseif ($Api -eq 'cuda') { 'cuInit returned 100' }
        elseif ($Api -eq 'opencl') { "no OpenCL GPU at $address" }
        else { 'vkCreateInstance: VkResult -3' }
        if ($lines.Count -ne 2 -or $lines[0] -cne $unavailable -or $lines[1] -cne ('Error: "{0}"' -f $why)) {
            throw "Wrong failure $id $($r.Errors)"
        }
        "PASS $id dll=new actual=NONE rejected=UNAVAILABLE operations=0"
        return
    }
    $summary = Confirm-TransportSuccess $r $Api $Route $target
    "PASS $id dll=new actual=$Route $summary"
}

foreach ($name in 'abi.exe','vk_compute.exe','gcl_compat.dll') {
    $from = Join-Path $old $name
    $to = if ($name -eq 'gcl_compat.dll') { $library } else { Join-Path $clients.new $name }
    $a = (Get-FileHash -LiteralPath $from -Algorithm SHA256).Hash
    $b = (Get-FileHash -LiteralPath $to -Algorithm SHA256).Hash
    if ($a -eq $b) { throw "Identical previous and release file $name" }
    "SHA256 file=$name old=$a new=$b"
}
Test-TransportCase new opencl cpu-test
foreach ($api in 'cuda','opencl','vulkan') {
    Test-TransportCase new $api gcl-kmd -OldLibrary
    foreach ($version in 'old','new') { Test-TransportCase $version $api gcl-kmd }
}
foreach ($api in 'cuda','opencl','vulkan') {
    foreach ($version in 'old','new') { Test-TransportCase $version $api system-vulkan }
}
"PASS check-transport pci=$address system_vulkan=6 kmd_refusals=6 missing_export=3 cpu=1"
