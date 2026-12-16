param(
    [string] $Qemu = 'C:\Program Files\qemu\qemu-system-x86_64.exe',
    [ValidateRange(5,600)] [int] $TimeoutSeconds = 90,
    [switch] $Dma
)
$ErrorActionPreference = 'Stop'
$vm = Join-Path $PSScriptRoot '..\target\vm'
foreach ($name in 'vmlinuz', 'initrd.gz', 'gcl_pci.ko', 'gcl-tests', 'gcl-submit') {
    $file = Join-Path $vm $name
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing $file" }
    Get-FileHash -LiteralPath $file -Algorithm SHA256 | ForEach-Object { "$name $($_.Hash)" }
}
$moduleHash = (Get-FileHash -LiteralPath (Join-Path $vm 'gcl_pci.ko') -Algorithm SHA256).Hash
$clientHash = (Get-FileHash -LiteralPath (Join-Path $vm 'gcl-submit') -Algorithm SHA256).Hash
$testsHash = (Get-FileHash -LiteralPath (Join-Path $vm 'gcl-tests') -Algorithm SHA256).Hash
$p = New-Object System.Diagnostics.Process
$p.StartInfo.FileName = (Resolve-Path -LiteralPath $Qemu).Path
$p.StartInfo.WorkingDirectory = (Resolve-Path -LiteralPath $vm).Path
$p.StartInfo.UseShellExecute = $false
$p.StartInfo.CreateNoWindow = $true
$p.StartInfo.RedirectStandardOutput = $true
$p.StartInfo.RedirectStandardError = $true
# Fixed virtual BDF; no disks, network, USB, physical GPUs, or host filesystems.
$p.StartInfo.Arguments = '-nodefaults -no-user-config -no-reboot -machine pc -accel tcg -cpu max -smp 1 -m 384M -display none -monitor none -serial stdio -nic none -device VGA,addr=0x2 -device virtio-gpu-pci,addr=0x3,disable-legacy=on -kernel vmlinuz -initrd initrd.gz -append "console=ttyS0 quiet panic=-1 oops=panic"'
if ($Dma) {
    $p.StartInfo.Arguments = $p.StartInfo.Arguments.Replace('oops=panic','oops=panic gcl_dma=1').Replace(
        '-kernel vmlinuz','-device edu,addr=0x5,dma_mask=0xffffffff -kernel vmlinuz')
}
try {
    if (-not $p.Start()) { throw 'QEMU launch failed' }
    $out = $p.StandardOutput.ReadToEndAsync()
    $err = $p.StandardError.ReadToEndAsync()
    $finished = $p.WaitForExit(1000 * $TimeoutSeconds)
    if (-not $finished) { $p.Kill(); $p.WaitForExit() }
    $log = $out.GetAwaiter().GetResult()
    $stderr = $err.GetAwaiter().GetResult()
    Write-Output $log
    if ($stderr) { Write-Output $stderr }
    if (-not $finished) { throw 'QEMU timed out' }
    if ($Dma -and ($log -notmatch 'GCL_EDU dma-fault status=-110 issued=1 irq=1 verified=0 busy=0' -or
        $log -notmatch 'GCL_EDU dma status=0 issued=128 irq=128 verified=131072 busy=0')) {
        throw 'Missing PCI DMA evidence'
    }
    if ($p.ExitCode -ne 0 -or $log -match 'GCL_SMOKE_FAIL|Kernel panic|Oops:|BUG:' -or
        $log -notmatch '(?m)^GCL_DEFAULT_UNBOUND_OK\r?$' -or
        $log -notmatch "(?m)^GCL_MODULE $moduleHash  /gcl_pci\.ko\r?$" -or
        $log -notmatch "(?m)^GCL_TESTS $testsHash  /gcl-tests\r?$" -or
        $log -notmatch '(?m)^test vulkan::device::tests::replaces_neither_stale_index_nor_missing_identity \.\.\. ok\r?$' -or
        $log -notmatch '(?m)^test vulkan::memory::tests::compatible_visible_types_and_discrete_storage \.\.\. ok\r?$' -or
        $log -notmatch '(?m)^test vulkan::tune::tests::select_requires_three_percent_less_time \.\.\. ok\r?$' -or
        $log -notmatch '(?m)^test amdgpu::tests::requires_complete_waves_and_successful_teardown \.\.\. ok\r?$' -or
        $log -notmatch '(?m)^test scheduler::tests::dynamic_refill_preserves_order_across_slow_and_fast_workers \.\.\. ok\r?$' -or
        $log -notmatch '(?m)^test pipe::tests::transcript_roundtrip_and_request_cap \.\.\. ok\r?$' -or
        $log -notmatch '(?m)^test nouveau::tests::mmap_roundtrip_decodes_all_packets_and_checks_rollover \.\.\. ok\r?$' -or
        $log -notmatch "(?m)^GCL_CLIENT $clientHash  /gcl-submit\r?$" -or
        $log -notmatch '(?m)^GCL_USER_OK round=1 requests=4 bytes=65536 first=161 last=240\r?$' -or
        $log -notmatch '(?m)^GCL_USER_OK round=2 requests=4 bytes=65536 first=161 last=240\r?$' -or
        $log -notmatch '(?m)^GCL_AFTER_USER 1 status=0 submitted=240 completed=240 depth=8 highwater=8 inflight=0 kicks=240 shadow_bytes=6912\r?$' -or
        $log -notmatch '(?m)^GCL_AFTER_USER 2 status=0 submitted=240 completed=240 depth=8 highwater=8 inflight=0 kicks=60 shadow_bytes=6912\r?$' -or
        $log -notmatch '(?m)^GCL_NOUVEAU_MEMFD_OK\r?$' -or
        $log -notmatch '(?m)^GCL_CONFLICT_REJECTED\r?$' -or
        $log -notmatch '(?m)^GCL_QUEUE 1 status=0 submitted=160 completed=160 depth=8 highwater=4 inflight=0 kicks=160 shadow_bytes=6912\r?$' -or
        $log -notmatch '(?m)^GCL_INJECT status=-110 submitted=12 completed=8 depth=8 highwater=4 inflight=4 kicks=3 shadow_bytes=6912\r?$' -or
        $log -notmatch '(?m)^GCL_QUEUE 2 status=0 submitted=160 completed=160 depth=8 highwater=4 inflight=0 kicks=40 shadow_bytes=6912\r?$' -or
        ([regex]::Matches($log,'(?m)^GCL_MMIO [12] dispi=0xb0c[0-5] seed=(0|4294967295) completed=1024 failed=0\r?$')).Count -ne 4 -or
        $log -notmatch '(?m)^GCL_DETACH_OK last=245 suffix=57 write=ENODEV\r?$' -or
        $log -notmatch '(?m)^GCL_REMOVE_OK 2\r?$' -or
        $log -notmatch '(?m)^GCL_FAULT_OK submitted=164 completed=163 retries=2 errno=110\r?$' -or
        $log -notmatch '(?m)^GCL_ISOLATION_OK commands=21 first=161 last=181 partial=7\r?$' -or
        $log -notmatch '(?m)^GCL_STREAM_OK frames=16 bytes=65536 baseline=80 reuse=20 first=161 last=260\r?$' -or
        $log -notmatch '(?m)^GCL_STREAM_QUEUE fault status=-110 submitted=164 completed=163 depth=8 highwater=4 inflight=1 kicks=44 shadow_bytes=6912\r?$' -or
        $log -notmatch '(?m)^GCL_STREAM_QUEUE stream status=0 submitted=260 completed=260 depth=8 highwater=4 inflight=0 kicks=140 shadow_bytes=6912\r?$' -or
        $log -notmatch '(?m)^GCL_STREAM_QUEUE isolation status=0 submitted=181 completed=181 depth=8 highwater=4 inflight=0 kicks=61 shadow_bytes=6912\r?$' -or
        $log -notmatch '(?m)^GCL_SMOKE_PASS\r?$') {
        throw "Guest test failed (QEMU exit $($p.ExitCode))"
    }
} finally {
    $p.Dispose()
}
