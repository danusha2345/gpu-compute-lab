#requires -Version 5.1
# Offline check of the filtered serial log and the binaries shipped with it.
param([Parameter(Mandatory)][string] $Directory, [Parameter(Mandatory)][string] $Package)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$vm = Join-Path $Package 'lab-vm'
$module = (Get-FileHash -LiteralPath (Join-Path $vm 'gcl_pci.ko') -Algorithm SHA256).Hash.ToLowerInvariant()
$client = (Get-FileHash -LiteralPath (Join-Path $vm 'gcl-submit') -Algorithm SHA256).Hash.ToLowerInvariant()
$trace = @(Get-Content -LiteralPath (Join-Path $Directory 'vm-gsp8.log'))
if ($trace.Count -ne 10 -or $trace[3] -cnotmatch '^GCL_TESTS [0-9a-f]{64}  /gcl-tests$' -or
    $trace[4] -cnotmatch '^test result: ok\. 127 passed; 0 failed; 36 ignored; 0 measured; 0 filtered out; finished in \d+\.\d+s$') {
    throw 'Incomplete GSP trace or failed guest tests'
}
$expected = @(
    'GCL_KERNEL 6.1.0-50-cloud-amd64',
    "GCL_MODULE $module  /gcl_pci.ko",
    "GCL_CLIENT $client  /gcl-submit",
    $trace[3],
    $trace[4],
    'GCL_NOUVEAU_MEMFD_OK',
    'GCL_GSP mode=2 rc=-74 pages=179 released=179 commands=2 irq=2 quarantine=0',
    'GCL_GSP mode=3 rc=-110 pages=179 released=179 commands=6 irq=6 quarantine=0',
    'GCL_GSP mode=1 rc=0 pages=179 released=179 commands=280 irq=280 quarantine=0',
    'GCL_GSP_PASS'
)
for ($i = 0; $i -lt $expected.Count; $i++) {
    if ($trace[$i] -cne $expected[$i]) { throw "Unexpected GSP trace line $($i + 1)" }
}
# gcl-tests stays in the guest. Check identity across independent boots.
foreach ($run in 1,2,3) {
    $other = @(Get-Content -LiteralPath (Join-Path $Directory "vm-stream6-$run.log") -TotalCount 4)
    if ($other.Count -ne 4 -or ($other -join '|') -cne ($expected[0..3] -join '|')) {
        throw "Guest binary mismatch in stream run $run"
    }
}
"PASS gsp module=$module scenarios=3 dma=280 irq=280 released_per_scenario=179"
