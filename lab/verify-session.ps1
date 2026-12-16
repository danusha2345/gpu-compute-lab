#requires -Version 5.1
# Both QEMU and the archived transcript use the same ordered checks.
[CmdletBinding(DefaultParameterSetName='Archive')]
param(
    [Parameter(Mandatory,ParameterSetName='Archive')] [string] $Directory,
    [Parameter(ParameterSetName='Archive')] [ValidateRange(1,2)] [int] $Run = 1,
    [Parameter(Mandatory,ParameterSetName='Live')] [string] $LiveLog,
    [Parameter(Mandatory)] [string] $Module
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$hash = (Get-FileHash -LiteralPath $Module -Algorithm SHA256).Hash.ToLowerInvariant()
$archive = $PSCmdlet.ParameterSetName -eq 'Archive'
if ($archive) {
    $file = "vm-channel13-$Run.log"
    $LiveLog = Get-Content -Raw -LiteralPath (Join-Path $Directory $file)
}
if (!$LiveLog -or $LiveLog -match 'BUG:|WARNING:|Oops:|Kernel panic|Call Trace:|general protection fault|GCL_[A-Z_]*FAIL') {
    throw 'Missing boot transcript or guest failure'
}

# Match whole lines, including spacing. A duplicated, prefixed or reordered
# marker must not turn into a successful trace when other output is removed.
$actual = if ($archive) {
    $LiveLog.TrimEnd([char[]]"`r`n") -split '\r?\n'
} else {
    $LiveLog -split '\r?\n' | Where-Object { $_ -cmatch 'GCL_' }
}
$actual = @($actual)
$faults = 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 0, 0
$status = -12, -12, -12, -22, -110, -74, -110, -116, -74, -95, -74, -5, -116, -74, 0, 0
$pages = @(24, 9309, 9316) + @(9495) * 13
$commands = 0, 0, 0, 0, 1, 86, 94, 94, 86, 88, 94, 80, 80, 94, 104, 104
$expected = @(
    "GCL_MODULE $hash  /gcl_pci.ko"
    for ($i = 0; $i -lt $faults.Count; $i++) {
        if ($faults[$i] -eq 0) {
            'GCL_INFO epoch={0} mask=5 tpcs=5 regions=3 candidate=25592594432' -f ($i + 1)
            'GCL_MMU epoch={0} tables=12 copied=8192 free=25592586240' -f ($i + 1)
            'GCL_CE epoch={0} posted=18 retired=18 bytes=6912 fence=4294967312' -f ($i + 1)
        }
        'GCL_BOOT epoch={0} fault={1} rc={2} pages={3} released={3} commands={4} irq={4} quarantine=0' -f
            ($i + 1), $faults[$i], $status[$i], $pages[$i], $commands[$i]
    }
    'GCL_BOOT_PASS'
)
if ($actual.Count -ne $expected.Count) { throw "Unexpected marker count $($actual.Count)" }
for ($i = 0; $i -lt $expected.Count; $i++) {
    if (![string]::Equals($actual[$i], $expected[$i], [StringComparison]::Ordinal)) {
        throw "Unexpected boot marker $($i + 1), expected $($expected[$i])"
    }
}
if ($archive) { "PASS boot_session run=$Run epochs=16 faults=14 successful=2 quarantine=0" }
