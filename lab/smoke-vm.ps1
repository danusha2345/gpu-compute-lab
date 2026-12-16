param(
    [string] $Qemu = 'C:\Program Files\qemu\qemu-system-x86_64.exe',
    [ValidateRange(5,600)] [int] $TimeoutSeconds = 90,
    [switch] $Dma,
    [int[]] $PoolSlots,
    [switch] $Gsp
)
$ErrorActionPreference = 'Stop'
$poolMode = $PSBoundParameters.ContainsKey('PoolSlots')
if (($Gsp -and ($Dma -or $poolMode)) -or ($Dma -and $poolMode)) {
    throw 'Select only one of -Gsp, -Dma and -PoolSlots'
}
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
# Virtual devices only; no disks, network, USB, physical GPUs, or host filesystems.
$p.StartInfo.Arguments = '-nodefaults -no-user-config -no-reboot -machine pc -accel tcg -cpu max -smp 1 -m 384M -display none -monitor none -serial stdio -nic none -device VGA,addr=0x2 -device virtio-gpu-pci,addr=0x3,disable-legacy=on -kernel vmlinuz -initrd initrd.gz -append "console=ttyS0 quiet panic=-1 oops=panic"'
if ($poolMode) {
    # The pc fixture reserves 00..02. This constraint only belongs to its single PCI bus.
    if (!$PoolSlots -or @($PoolSlots | Sort-Object -Unique).Count -ne $PoolSlots.Count) {
        throw 'Use a nonempty, distinct list of test slots'
    }
    $options = foreach ($slot in $PoolSlots) {
        if ($slot -lt 3 -or $slot -gt 31) { throw 'Select free QEMU pc slots 3..31' }
        '-device virtio-gpu-pci,addr=0x{0:x},disable-legacy=on,max_outputs=1' -f $slot
    }
    $pci = @($PoolSlots | ForEach-Object { '0000:00:{0:x2}.0' -f $_ })
    $victim = $pci[-1]
    $p.StartInfo.Arguments = $p.StartInfo.Arguments.Replace(
        '-device virtio-gpu-pci,addr=0x3,disable-legacy=on', ($options -join ' ')).Replace(
        'oops=panic',"oops=panic gcl_pool=1 gcl_victim=$victim")
}
if ($Dma -or $Gsp) {
    $mode = if ($Gsp) { 'gcl_gsp=1' } else { 'gcl_dma=1' }
    $p.StartInfo.Arguments = $p.StartInfo.Arguments.Replace('oops=panic',"oops=panic $mode").Replace(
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
    if ($Gsp) {
        $expected = @(
            "GCL_MODULE $($moduleHash.ToLowerInvariant())  /gcl_pci.ko",
            "GCL_CLIENT $($clientHash.ToLowerInvariant())  /gcl-submit",
            "GCL_TESTS $($testsHash.ToLowerInvariant())  /gcl-tests",
            'GCL_NOUVEAU_MEMFD_OK',
            'GCL_GSP mode=2 rc=-74 pages=179 released=179 commands=2 irq=2 quarantine=0',
            'GCL_GSP mode=3 rc=-110 pages=179 released=179 commands=6 irq=6 quarantine=0',
            'GCL_GSP mode=1 rc=0 pages=179 released=179 commands=280 irq=280 quarantine=0',
            'GCL_GSP_PASS'
        )
        $markers = @($log -split '\r?\n' | Where-Object { $_ -cmatch '^GCL_' -and $_ -cnotmatch '^GCL_KERNEL ' })
        if ($p.ExitCode -ne 0 -or $log -match 'GCL_SMOKE_FAIL|Kernel panic|Oops:|BUG:|WARNING:|Call Trace:|general protection fault|GCL_EDU_DRAIN_FAILED' -or
            ($markers -join [char]10) -cne ($expected -join [char]10)) {
            throw 'Invalid guest GSP result'
        }
        return
    }
    if ($poolMode) {
        $n = $pci.Count
        $links = $n * ($n-1)
        $lines = @($log -split '\r?\n')
        if ($p.ExitCode -ne 0 -or $log -match 'GCL_SMOKE_FAIL|Kernel panic|Oops:|BUG:' -or
            $lines -notcontains "GCL_MODULE $moduleHash  /gcl_pci.ko" -or
            $lines -notcontains "GCL_CLIENT $clientHash  /gcl-submit" -or
            $lines -notcontains "GCL_TESTS $testsHash  /gcl-tests" -or
            $lines -cnotcontains "GCL_POOL_OK devices=$n edges=$links transport=guest_ram" -or
            $lines -cnotcontains "GCL_POOL_FAULT pci=$victim healthy=$($n-1) isolated=1" -or
            $lines -cnotcontains 'GCL_POOL_PASS' -or
            @($lines -cmatch '^GCL_POOL_DEVICE ').Count -ne $n -or
            @($lines -cmatch '^GCL_POOL_STATE ').Count -ne (2*$n) -or
            @($lines -cmatch '^GCL_POOL_EDGE ').Count -ne $links) {
            throw 'Invalid guest pool result'
        }
        foreach ($src in $pci) {
            if ($lines -cnotcontains "GCL_POOL_DEVICE pci=$src last=$(176 + 2*($n-1)) inflight=0") {
                throw "Incomplete guest queue $src"
            }
            foreach ($dst in $pci) {
                if ($dst -cne $src -and $lines -cnotcontains "GCL_POOL_EDGE src=$src dst=$dst bytes=4096 revoked=1") {
                    throw "Missing directed edge from $src to $dst"
                }
            }
        }
        "PASS guest_pool devices=$n edges=$links failed=$victim healthy=$($n-1)"
        return
    }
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
        $log -notmatch '(?m)^GCL_SHARED_TIMEOUT_OK clients=2 frozen=1 preserved=1\r?$' -or
        $log -notmatch '(?m)^GCL_SHARED_OK peak=8 processes=2 uploads=41 leases=9 released=8 closed=1\r?$' -or
        $log -notmatch '(?m)^GCL_SHARED_QUEUE shared_timeout status=-110 submitted=167 completed=166 depth=8 highwater=4 inflight=1 kicks=47 shadow_bytes=6912\r?$' -or
        $log -notmatch '(?m)^GCL_SHARED_QUEUE shared_clients status=0 submitted=237 completed=237 depth=8 highwater=4 inflight=0 kicks=117 shadow_bytes=6912\r?$' -or
        $log -notmatch '(?m)^GCL_CONTEXT_TIMEOUT_OK detach=lost blocked=2 preserved=1\r?$' -or
        $log -notmatch '(?m)^GCL_CONTEXT_OK peak=8 cancelled=3 discarded=2 survivor=2 reused=1 replay=blocked\r?$' -or
        $log -notmatch '(?m)^GCL_CONTEXT_QUEUE shared_reset_timeout status=-110 submitted=167 completed=166 depth=8 highwater=4 inflight=1 kicks=47 shadow_bytes=6912\r?$' -or
        $log -notmatch '(?m)^GCL_CONTEXT_QUEUE shared_reset status=0 submitted=177 completed=177 depth=8 highwater=4 inflight=0 kicks=57 shadow_bytes=6912\r?$' -or
        $log -notmatch '(?m)^GCL_CONTEXT_STATS shared_reset_timeout resets=0 discarded=0 rejected=2 retained=2 status=-110 inflight=1\r?$' -or
        $log -notmatch '(?m)^GCL_CONTEXT_STATS shared_reset resets=3 discarded=2 rejected=7 retained=0 status=0 inflight=0\r?$' -or
        $log -notmatch '(?m)^GCL_QUOTA_LIMITS_REJECTED\r?$' -or
        $log -notmatch '(?m)^GCL_QUOTA_OK processes=3 limit=3 capacity=7 edquot=4 enospc=1 dup=1 killed=1 reset=1 reused=1\r?$' -or
        $log -notmatch '(?m)^GCL_QUOTA_QUEUE quota_timeout status=-110 submitted=167 completed=166 depth=8 highwater=4 inflight=1 kicks=47 shadow_bytes=6912\r?$' -or
        $log -notmatch '(?m)^GCL_QUOTA_QUEUE shared_quota status=0 submitted=187 completed=187 depth=8 highwater=4 inflight=0 kicks=67 shadow_bytes=6912\r?$' -or
        $log -notmatch '(?m)^GCL_QUOTA_STATS quota_timeout limit=2 capacity=2 admitted=2 returned=0 edquot=0 enospc=0 peak=2 held=2 drained_refs=2\r?$' -or
        $log -notmatch '(?m)^GCL_QUOTA_STATS shared_quota limit=3 capacity=7 admitted=11 returned=11 edquot=4 enospc=1 peak=7 held=0 drained_refs=0\r?$' -or
        $log -notmatch '(?m)^GCL_SMOKE_PASS\r?$') {
        throw "Guest test failed (QEMU exit $($p.ExitCode))"
    }
} finally {
    $p.Dispose()
}
