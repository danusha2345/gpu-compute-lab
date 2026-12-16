#requires -Version 5.1
# Validate the archived output of test-apps.sh and the matching guest binaries.
[CmdletBinding(DefaultParameterSetName='Archive')]
param(
    [Parameter(Mandatory,ParameterSetName='Archive')][string] $Directory,
    [Parameter(Mandatory,ParameterSetName='Log')][string] $Log,
    [Parameter(Mandatory)][ValidateSet(1,2,5)][int] $Devices,
    [Parameter(Mandatory)][string] $Vm
)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
if ($PSCmdlet.ParameterSetName -eq 'Archive') {
    $Log = Get-Content -Raw -LiteralPath (Join-Path $Directory "vm-apps17-$Devices.log")
}
$slot = switch ($Devices) {1 {'0a'} 2 {'09'} 5 {'03'}}
$expected = @(
    'GCL_KERNEL 6.1.0-50-cloud-amd64'
    foreach ($entry in 'MODULE gcl_pci.ko','CLIENT gcl-submit','TESTS gcl-tests') {
        $label,$file = $entry -split ' '
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $Vm $file)).Hash.ToLowerInvariant()
        "GCL_$label $hash  /$file"
    }
    'GCL_NOUVEAU_MEMFD_OK'
    "GCL_APPS_PAUSED endpoint=/dev/gcl-vgpu-0000:00:$slot.0 pending=8 progress=5"
    'GCL_APPS_ASYNC_OK completed=8 bytes=53195 progress_a=5'
    'GCL_APPS_MANUAL_OK completed=8 bytes=57255 pending=0'
    'GCL_APPS_STREAM bytes=8388681 batches=129 buffer=65533 quota=1 reopened=1'
    'GCL_RECOVERY timeout=1 canceled=2 scrubbed=4 stale=1 epoch=2 peer_epoch=1 peer_pending=2'
    'GCL_COMPUTE words=8195 launches=18 local_jobs=2 peer_jobs=4 chained_bytes=32780 guards=1'
    'GCL_APPS_OK processes=2 sessions=2 fifo=8 foreign=2 stale=2 zero_reuse=2 close_pending=2'
    'GCL_PROGRAMS_CHAIN_OK words=2051 copies=3 waits=2 blocked_ms=85 guards=1'
    'GCL_PROGRAMS_CANCEL_OK reset=1 close=1 preserved=2 recovered=1 canceled=4'
    'GCL_PROGRAMS_FANOUT_OK depth=8 rejection=1 propagated=2 producer_timeout=1'
    if ($Devices -gt 1) { 'GCL_PROGRAMS_CROSS_OK devices=2 waits=1 shared_bytes=0' } else { 'GCL_PROGRAMS_CROSS_SKIP reason=single_endpoint' }
    'GCL_PIPELINE_RESULT_OK words=8192 launches=16 batches=4 transferred=32768'
    'GCL_PIPELINE_OK jobs=8 peak=7 batches=2 submitted=8 words=8192'
    'GCL_PIPELINE_STALL_OK submitted=7 canceled=8 recovered=8'
    'GCL_SNAPSHOT_OK bytes=8203 receivers=2 revoked=1 immutable=1 guards=1 poll_timeout=1 parks=1 idle_ms=80'
    'GCL_SNAPSHOT_CANCEL_OK reset=1 close=1 preserved=2 canceled=2'
    if ($Devices -gt 1) { 'GCL_SNAPSHOT_CROSS_OK devices=2 bytes=8203 guards=1' } else { 'GCL_SNAPSHOT_CROSS_SKIP reason=single_endpoint' }
    'GCL_PROGRAMS_OK queues=3 programs=2 opcodes=13'
    'GCL_APPS_PASS'
)
$lines=@($Log.TrimEnd([char[]]"`r`n") -split '\r?\n')
if ($lines.Count -ne $expected.Count) { throw 'Unexpected app record count' }
for ($i=0; $i -lt $lines.Count; $i++) {
    if ($lines[$i] -cne $expected[$i]) { throw "Unexpected app record $($i+1)" }
}
"PASS apps devices=$Devices isolated=2 completed=16 stream=8388681 programs=2 wait=ok peak=7 exchange=8203"
