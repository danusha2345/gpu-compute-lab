#requires -Version 5.1
param(
    [string] $Qemu = 'C:\Program Files\qemu\qemu-system-x86_64.exe',
    [ValidateRange(10,600)] [int] $TimeoutSeconds = 120,
    [switch] $Session
)
$ErrorActionPreference = 'Stop'
$vm = (Resolve-Path (Join-Path $PSScriptRoot '..\target\vm')).Path
$hash = (Get-FileHash -LiteralPath "$vm\gcl_pci.ko").Hash.ToLowerInvariant()
$p = New-Object System.Diagnostics.Process
$p.StartInfo.FileName = (Resolve-Path -LiteralPath $Qemu).Path
$p.StartInfo.WorkingDirectory = $vm
$p.StartInfo.UseShellExecute = $false
$p.StartInfo.CreateNoWindow = $true
$p.StartInfo.RedirectStandardOutput = $true
$p.StartInfo.RedirectStandardError = $true
$p.StartInfo.Arguments = '-nodefaults -no-user-config -no-reboot -machine pc -accel tcg -cpu max -smp 1 -m 512M -display none -monitor none -serial stdio -nic none -device edu,addr=0x5,dma_mask=0xffffffff -kernel vmlinuz -initrd radix-private.gz -append "console=ttyS0 quiet panic=-1 oops=panic"'
if ($Session) {
    if (!$PSBoundParameters.ContainsKey('TimeoutSeconds')) { $TimeoutSeconds = 240 }
    $p.StartInfo.Arguments = $p.StartInfo.Arguments.Replace('oops=panic', 'oops=panic gcl_session=1')
}
try {
    if (!$p.Start()) { throw 'QEMU launch failed' }
    $out = $p.StandardOutput.ReadToEndAsync()
    $err = $p.StandardError.ReadToEndAsync()
    $finished = $p.WaitForExit(1000 * $TimeoutSeconds)
    if (!$finished) { $p.Kill(); $p.WaitForExit() }
    $log = $out.GetAwaiter().GetResult()
    $errors = $err.GetAwaiter().GetResult()
    $log
    if ($errors) { $errors }
    if ($Session) {
        if (!$finished -or $p.ExitCode -ne 0) { throw 'Boot session timed out or QEMU failed' }
        & "$PSScriptRoot\verify-session.ps1" -Module "$vm\gcl_pci.ko" -LiveLog ($log + [char]10 + $errors)
        return
    }
    if (!$finished -or $p.ExitCode -ne 0 -or $log -match 'GCL_RADIX_FAIL|BUG:|Oops:|WARNING:|Kernel panic') {
        throw 'Radix guest failed'
    }
    $actual = @($log -split '\r?\n' | Where-Object { $_ -cmatch '^GCL_' })
    $expected = @(
        "GCL_MODULE $hash  /gcl_pci.ko",
        'GCL_RADIX_RELEASE rc=-12 allocated=24 released=24 commands=0 quarantine=0',
        'GCL_RADIX_RELEASE rc=-110 allocated=9316 released=9316 commands=1 quarantine=0',
        'GCL_RADIX_WPR fixture_mib=24576 reserved_mib=168 heap_mib=127 boot=20480 signature=4096 metadata=256 verified=0',
        'GCL_RADIX_OK digest=4 offset=64 pages=9288 cpu_bytes=38043648 dma_tables=21 dma_data=4 irq=64 gsp_started=0',
        'GCL_RADIX_RELEASE rc=0 allocated=9316 released=9316 commands=64 quarantine=0',
        'GCL_RADIX_REJECT rc=-74 allocated=0',
        'GCL_RADIX_PASS'
    )
    if (($actual -join '|') -cne ($expected -join '|')) { throw 'Unexpected guest markers' }
} finally {
    $p.Dispose()
}
