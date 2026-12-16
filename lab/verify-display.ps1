# Windows + QEMU with PIXMAN. Boot the same disposable image as smoke-vm.ps1.
# QMP stays on this child's redirected standard streams. Only the guest UART
# uses a temporary local named pipe. No network interfaces or listening ports.
param(
    [string] $Qemu = 'C:\Program Files\qemu\qemu-system-x86_64.exe',
    [ValidateRange(5,600)] [int] $TimeoutSeconds = 90,
    [switch] $Dual,
    [string] $TraceLog
)
$ErrorActionPreference = 'Stop'

function Confirm-GuestLeases([string[]] $Lines) {
    $owners = @($Lines -cmatch '^GCL_OWNER ')
    $events = @($Lines -cmatch '^GCL_LEASE ')
    $reset = @($Lines -cmatch '^GCL_RESET_DRAIN ')
    if ($owners.Count -ne 6 -or $events.Count -ne 6 -or $reset.Count -ne 1 -or
        @($Lines -ceq 'GCL_OBJECTS_OK owners=4 uploads=7 explicit=3 implicit=1').Count -ne 1 -or
        @($Lines -ceq 'GCL_OBJECT_FAULT_OK isolated=4 healthy=3 outstanding=1').Count -ne 1) {
        throw 'Missing owner, release or reset records'
    }
    # slot, token, exit, uploads, last ACK, before/after cleanup, status, outstanding
    $expected = @(
        '3 161 release 3 165 165 167 0 0'
        '4 161 close 2 164 164 166 0 0'
        '3 168 release 1 170 170 172 0 0'
        '4 167 release 1 169 169 171 0 0'
        '4 161 quarantine 1 163 164 164 -110 1'
        '3 161 release 2 164 164 166 0 0'
    )
    $ids = @()
    $dev = @()
    foreach ($i in 0..5) {
        $slot,$token,$exitKind,$n,$ack,$before,$after,$status,$outstanding = $expected[$i].Split(' ')
        if ($owners[$i] -cnotmatch '^GCL_OWNER session=([1-9][0-9]*) device=([1-9][0-9]*) ') {
            throw "Missing identity for owner $i"
        }
        $ids += $Matches[1]
        $dev += $Matches[2]
        $tag = "session=$($ids[$i]) device=$($dev[$i]) slot=$slot token=$token reason=$exitKind"
        if ($owners[$i] -cne "GCL_OWNER $tag uploads=$n last=$ack" -or
            $events[$i] -cne "GCL_LEASE $tag before=$before last=$after status=$status inflight=$outstanding") {
            throw "Owner and kernel disagree at step $i"
        }
    }
    if (@($ids[0..3] | Sort-Object -Unique).Count -ne 4 -or $ids[4] -eq $ids[5] -or
        @($dev | Sort-Object -Unique).Count -ne 4 -or $dev[0] -ne $dev[2] -or $dev[1] -ne $dev[3] -or
        $reset[0] -cne "GCL_RESET_DRAIN device=$($dev[4]) slot=4 outstanding=1 reset=1") {
        throw 'Invalid ownership, reuse or reset'
    }
    Write-Output 'GCL_LEASES_VERIFIED owners=6 releases=4 close=1 quarantine=1 reset=1'
}

function Confirm-GuestTrace([string[]] $Lines) {
    $claims = @($Lines -cmatch '^GCL_CLAIM ')
    $acks = @($Lines -cmatch '^GCL_KERNEL_TRACE ')
    $published = @($Lines -cmatch '^GCL_RESULT ')
    if ($claims.Count -ne 5 -or $acks.Count -ne 5 -or $published.Count -ne 5 -or
        @($Lines -ceq 'GCL_TRACE_OK requests=5 sessions=3 published=3 retired=1 cancelled=1').Count -ne 1 -or
        @($Lines -ceq 'GCL_GA10X_MODEL_OK stages=6 refusals=6 quarantine=18 cycles=10 hardware=0').Count -ne 1) {
        throw 'Incomplete or repeated traces'
    }
    $expected = @(
        '3 1 42 1 0 1 0 bdf0a19d621d2f25 161 163 161 0'
        '4 1 42 1 0 2 1 bdf0a19d621d2f25 161 163 161 1'
        '4 2 42 1 1 3 1 c3463e7458eef325 164 164 161 1'
        '4 3 43 2 0 1 1 511dd22b72d32325 165 165 161 0'
        '3 1 44 3 0 1 0 a465d793cfd27325 166 168 166 1'
    )
    $sessions = @()
    $devices = @()
    foreach ($i in 0..4) {
        $slot,$seq,$job,$gen,$range,$attempt,$worker,$digest,$first,$last,$token,$ok = $expected[$i].Split(' ')
        if ($claims[$i] -cnotmatch '^GCL_CLAIM session=([1-9][0-9]*) device=([1-9][0-9]*) ') {
            throw "Invalid identity on claim $i"
        }
        $sessions += $Matches[1]
        $devices += $Matches[2]
        $claim = "session=$($sessions[$i]) device=$($devices[$i]) slot=$slot seq=$seq job=$job gen=$gen range=$range attempt=$attempt worker=$worker digest=$digest"
        $ack = "$claim first=$first last=$last token=$token"
        $resultIndex = @(1,0,2,3,4)[$i]
        if ($claims[$i] -cne "GCL_CLAIM $claim" -or $acks[$i] -cne "GCL_KERNEL_TRACE $ack" -or
            $published[$resultIndex] -cne "GCL_RESULT $ack published=$ok") { throw "Inconsistent trace $i" }
    }
    if (@($sessions | Sort-Object -Unique).Count -ne 3 -or @($devices | Sort-Object -Unique).Count -ne 2 -or
        $sessions[1] -ne $sessions[2] -or $sessions[2] -ne $sessions[3] -or
        $devices[0] -ne $devices[4] -or $devices[1] -ne $devices[2] -or $devices[2] -ne $devices[3]) {
        throw 'Inconsistent queue ownership'
    }
    Write-Output 'GCL_TRACE_VERIFIED requests=5 sessions=3 devices=2 published=3'
}

# Replay checks only serial protocol records. No guest or display is opened.
if ($PSBoundParameters.ContainsKey('TraceLog')) {
    if (!$TraceLog -or $Dual) { throw 'Supply only the saved dual trace' }
    $lines = Get-Content -LiteralPath $TraceLog
    Confirm-GuestTrace $lines
    Confirm-GuestLeases $lines
    return
}

function Get-DisplayBudget {
    $left = 1000 * $TimeoutSeconds - $clock.ElapsedMilliseconds
    if ($left -le 0) { throw 'QEMU display deadline expired' }
    return [int]$left
}

function Read-DisplayLine([IO.StreamReader] $Reader, [string] $Source) {
    $task = $Reader.ReadLineAsync()
    if (-not $task.Wait((Get-DisplayBudget))) { throw "Timeout reading $Source" }
    $line = $task.GetAwaiter().GetResult()
    if ($null -eq $line) { throw "Unexpected EOF from $Source" }
    return $line
}

function Send-DisplayLine([IO.Stream] $Stream, [string] $Line) {
    # Exact ASCII with LF, no BOM or terminal control characters.
    $bytes = [Text.Encoding]::ASCII.GetBytes($Line + [char]10)
    if (-not $Stream.WriteAsync($bytes, 0, $bytes.Length).Wait((Get-DisplayBudget)) -or
        -not $Stream.FlushAsync().Wait((Get-DisplayBudget))) {
        throw 'QEMU control write timed out'
    }
}

function Invoke-DisplayQmp([string] $Name, [hashtable] $Parameters = @{}) {
    $id = [Guid]::NewGuid().ToString('N')
    $request = @{ execute = $Name; arguments = $Parameters; id = $id }
    Send-DisplayLine $p.StandardInput.BaseStream (ConvertTo-Json $request -Compress -Depth 4)
    do {
        $reply = ConvertFrom-Json -InputObject (Read-DisplayLine $p.StandardOutput "QMP $Name")
    } while ($reply.event)
    if ($reply.error) { throw "QMP $Name failed ($($reply.error.desc))" }
    if ($reply.id -cne $id -or -not $reply.PSObject.Properties['return']) {
        throw "Unmatched QMP response to $Name"
    }
    return $reply.'return'
}

# QEMU's ppm_save writes this binary P6 header. A row of 32 RGB pixels
# occupies exactly 96 bytes, with no padding. Alpha is not visible in PPM.
$header = "P6`n32 32`n255`n"
function Get-DisplayMismatch([byte[]] $Ppm, [int] $Frame) {
    if ($Ppm.Length -ne ($header.Length + 3072) -or
        [Text.Encoding]::ASCII.GetString($Ppm, 0, $header.Length) -cne $header) {
        throw "Expected a 32x32 RGB P6 dump, got $($Ppm.Length) bytes"
    }
    $i = $header.Length
    for ($y = 0; $y -lt 32; ++$y) {
        for ($x = 0; $x -lt 32; ++$x) {
            if ($Ppm[$i] -ne ((13*$x + 19*$y + 37*$Frame) -band 255)) { return $i }
            if ($Ppm[$i+1] -ne ((7*$x + 11*$y + 29*$Frame) -band 255)) { return ($i+1) }
            if ($Ppm[$i+2] -ne ((3*$x + 5*$y + 17*$Frame) -band 255)) { return ($i+2) }
            $i += 3
        }
    }
    return -1
}

function Confirm-DisplayFrame([int] $Frame, [string] $Device = 'gclgpu') {
    $file = "$token-$Device-$Frame.ppm"
    $path = Join-Path $vm $file
    if (Test-Path -LiteralPath $path) { throw "Unexpected existing dump $file" }
    try {
        # Never omit device: that would silently select the boot VGA.
        $null = Invoke-DisplayQmp 'screendump' @{ filename = $file; device = $Device; head = 0 }
        $ppm = [IO.File]::ReadAllBytes($path)
        $bad = Get-DisplayMismatch $ppm $Frame
        if ($bad -ge 0) {
            $index = $bad - $header.Length
            $pixel = [math]::Floor($index / 3)
            throw "RGB mismatch frame=$Frame x=$($pixel % 32) y=$([math]::Floor($pixel / 32)) channel=$('RGB'[$index % 3]) got=$($ppm[$bad])"
        }
        if ($Frame -gt 0 -and (Get-DisplayMismatch $ppm ($Frame-1)) -lt 0) {
            throw "Frame $Frame also matched the previous pattern"
        }
        # Change one visible channel in the captured bytes, including the
        # very last byte. The identical verifier must find this exact offset.
        $pos = $ppm.Length - 1 - $Frame
        $ppm[$pos] = $ppm[$pos] -bxor 1
        if ((Get-DisplayMismatch $ppm $Frame) -ne $pos) { throw "Corruption missed in frame $Frame" }
    } finally {
        [IO.File]::Delete($path)
    }
}

$vm = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\target\vm')).Path
foreach ($name in 'vmlinuz','initrd.gz','gcl_pci.ko','gcl-submit') {
    $hash = (Get-FileHash -LiteralPath (Join-Path $vm $name) -Algorithm SHA256).Hash
    Write-Output "$name $hash"
    if ($name -eq 'gcl_pci.ko') { $moduleHash = $hash }
    if ($name -eq 'gcl-submit') { $clientHash = $hash }
}
$token = 'gcl-display-' + [Guid]::NewGuid().ToString('N')
$p = New-Object System.Diagnostics.Process
$p.StartInfo.FileName = (Resolve-Path -LiteralPath $Qemu).Path
$p.StartInfo.WorkingDirectory = $vm
$p.StartInfo.UseShellExecute = $false
$p.StartInfo.CreateNoWindow = $true
$p.StartInfo.RedirectStandardInput = $true
$p.StartInfo.RedirectStandardOutput = $true
$p.StartInfo.RedirectStandardError = $true
$p.StartInfo.Arguments = '-nodefaults -no-user-config -no-reboot -machine pc -accel tcg -cpu max -smp 1 -m 384M -display none -monitor none -nic none -S -qmp stdio ' +
    "-chardev pipe,id=uart,path=$token -serial chardev:uart " +
    '-device VGA,id=gclvga,addr=0x2 -device virtio-gpu-pci,id=gclgpu,addr=0x3,disable-legacy=on,max_outputs=1 ' +
    '-kernel vmlinuz -initrd initrd.gz -append "console=ttyS0 quiet panic=-1 oops=panic gcl_display=1"'
$pass = 'GCL_DISPLAY_PASS'
if ($Dual) {
    $pass = 'GCL_DUAL_PASS'
    $p.StartInfo.Arguments = $p.StartInfo.Arguments.Replace('gcl_display=1','gcl_dual=1').Replace(
        '-kernel vmlinuz','-device virtio-gpu-pci,id=gclpeer,addr=0x4,disable-legacy=on,max_outputs=1 -kernel vmlinuz')
}
$clock = [Diagnostics.Stopwatch]::StartNew()
$pipe = [IO.Pipes.NamedPipeClientStream]::new('.', $token, [IO.Pipes.PipeDirection]::InOut, [IO.Pipes.PipeOptions]::Asynchronous)
$frame = 0
$traceLines = @()
$moduleOk = $clientOk = $started = $false
$serial = $stderr = $null
try {
    $started = $p.Start()
    if (-not $started) { throw 'Could not launch QEMU' }
    $stderr = $p.StandardError.ReadToEndAsync()
    while (-not $pipe.IsConnected) {
        if ($p.HasExited) { throw 'QEMU exited before opening the guest UART' }
        try { $pipe.Connect([Math]::Min(250, (Get-DisplayBudget))) } catch [TimeoutException] {}
    }
    $serial = [IO.StreamReader]::new($pipe, [Text.Encoding]::ASCII)
    $hello = ConvertFrom-Json -InputObject (Read-DisplayLine $p.StandardOutput 'QMP greeting')
    if (-not $hello.QMP) { throw 'Missing QMP greeting' }
    $null = Invoke-DisplayQmp 'qmp_capabilities'
    $buses = @(Invoke-DisplayQmp 'query-pci')
    $gpu = @($buses.devices | Where-Object { $_.qdev_id -ceq 'gclgpu' })
    if ($gpu.Count -ne 1 -or $gpu[0].bus -ne 0 -or $gpu[0].slot -ne 3 -or
        $gpu[0].function -ne 0 -or $gpu[0].id.vendor -ne 0x1af4 -or $gpu[0].id.device -ne 0x1050) {
        throw 'QMP did not identify gclgpu as 1af4:1050 at 00:03.0'
    }
    if ($Dual) {
        $peer = @($buses.devices | Where-Object { $_.qdev_id -ceq 'gclpeer' })
        if ($peer.Count -ne 1 -or $peer[0].bus -ne 0 -or $peer[0].slot -ne 4 -or
            $peer[0].function -ne 0 -or $peer[0].id.vendor -ne 0x1af4 -or $peer[0].id.device -ne 0x1050) {
            throw 'QMP did not identify gclpeer as 1af4:1050 at 00:04.0'
        }
    }
    $null = Invoke-DisplayQmp 'cont'
    while ($true) {
        $line = Read-DisplayLine $serial "guest frame $frame"
        if ($line -match 'GCL_SMOKE_FAIL|GCL_DISPLAY_FAIL|Kernel panic|Oops:|BUG:|WARNING: CPU:') {
            throw "Guest failed at frame $frame ($line)"
        }
        if ($line -match '^GCL_') {
            Write-Output $line
            if ($Dual) { $traceLines += $line }
        }
        if ($line -match "^GCL_MODULE $moduleHash  /gcl_pci\.ko$") { $moduleOk = $true }
        if ($line -match "^GCL_CLIENT $clientHash  /gcl-submit$") { $clientOk = $true }
        if ($line -ceq $pass) { break }
        if ($line -cmatch '^GCL_FRAME') {
            if (-not ($moduleOk -and $clientOk)) { throw 'Missing guest module or client hash' }
            if ($frame -ge 16 -or $line -cne "GCL_FRAME $frame") { throw "Unexpected frame ($line)" }
            Confirm-DisplayFrame $frame
            if ($Dual) { Confirm-DisplayFrame $frame 'gclpeer' }
            Send-DisplayLine $pipe "ACK $frame"
            Write-Output "GCL_RGB_OK frame=$frame pixels=1024 corrupted=rejected"
            ++$frame
        }
    }
    if ($frame -ne 16) { throw "Only $frame of 16 frames checked" }
    $tail = $serial.ReadToEndAsync()
    if (-not $p.WaitForExit((Get-DisplayBudget))) { throw 'Guest shutdown timed out' }
    if ($p.ExitCode -ne 0 -or -not $tail.Wait((Get-DisplayBudget)) -or
        $tail.Result -match 'GCL_FRAME|GCL_DISPLAY_FAIL|GCL_SMOKE_FAIL|BUG:|Oops:|Kernel panic') {
        throw "Guest shutdown failed (exit $($p.ExitCode))"
    }
    if ($Dual) {
        Confirm-GuestTrace $traceLines
        Confirm-GuestLeases $traceLines
        Write-Output 'PASS dual devices=gclgpu,gclpeer frames=16 screens=32 pixels=32768 rgb_bytes=98304 corrupt_rejected=32 stale_rejected=30'
        return
    }
    Write-Output 'PASS display device=gclgpu pci=0000:00:03.0 head=0 frames=16 pixels=16384 rgb_bytes=49152 corrupt_rejected=16 stale_rejected=15'
} finally {
    if ($started -and -not $p.HasExited) { $p.Kill(); [void]$p.WaitForExit(5000) }
    if ($serial) { $serial.Dispose() }
    $pipe.Dispose()
    if ($stderr -and $stderr.Wait(2000) -and $stderr.Result) { Write-Warning $stderr.Result }
    $p.Dispose()
}
