<#
.SYNOPSIS
  Automated FFmpeg Video Codec & Settings Matrix Benchmark Suite (Native 621.47 vs GCL6).

.DESCRIPTION
  Benchmarks all NVDEC/CUVID decoders (h264_cuvid, hevc_cuvid 8/10-bit 4:2:0 & 4:2:2,
  vp9_cuvid, av1_cuvid 8/10-bit) and NVENC encoders (h264_nvenc, hevc_nvenc 8/10-bit,
  av1_nvenc 8/10-bit) across preset, rate-control, bitrate, AQ, and lookahead settings.

  In -Mode ab or -Mode gcl6 (without -SkipDriverSwitch), binds BOTH RTX 3090 GPUs
  (SUBSYS_22041569 & SUBSYS_87B51043) to gcl_wddm.inf and ALWAYS restores BOTH GPUs
  to Native NVIDIA (oem14.inf / 621.47) in a finally block.

.EXAMPLE
  .\lab\bench_video_matrix.ps1 -Mode native -Frames 24
  .\lab\bench_video_matrix.ps1 -Mode ab -Frames 96
  .\lab\bench_video_matrix.ps1 -Mode gcl6 -SkipDriverSwitch -Frames 96
#>
[CmdletBinding()]
param(
    [ValidateSet("native", "gcl6", "ab")]
    [string]$Mode = "ab",

    [ValidateRange(1, 2400)]
    [int]$Frames = 96,

    [switch]$KeepOutputs,

    [string]$FfmpegDir = "C:\Temp\cx49\ffmpeg-n8.1-latest-win64-lgpl-shared-8.1\bin",

    [switch]$SkipDriverSwitch
)

$ErrorActionPreference = "Stop"
[System.Threading.Thread]::CurrentThread.CurrentCulture = [System.Globalization.CultureInfo]::InvariantCulture

# --- Paths & Constants ---
$RepoRoot   = Split-Path -Parent $PSScriptRoot
$FfmpegExe  = Join-Path $FfmpegDir "ffmpeg.exe"
$GclRunExe  = Join-Path $RepoRoot "win\gcl_kmdf\gcl_run.exe"
$BindPciExe = Join-Path $RepoRoot "win\gcl_kmdf\bind_pci.exe"
$GclWddmInf = Join-Path $RepoRoot "win\gcl_wddm\gcl_wddm.inf"

$SrcDir     = "E:\Temp\video_matrix_src"
$OutDir     = "E:\Temp\video_matrix_out"
$FpsRate    = 24
$Width      = 3840
$Height     = 2160

$Rtx3090Hwids = @(
    "PCI\VEN_10DE&DEV_2204&SUBSYS_22041569&REV_A1",
    "PCI\VEN_10DE&DEV_2204&SUBSYS_87B51043&REV_A1"
)

if (-not (Test-Path -LiteralPath $FfmpegExe)) {
    throw "ffmpeg.exe not found at: $FfmpegExe"
}

function Resolve-NativeNvidiaInf {
    if (Test-Path -LiteralPath "C:\Windows\INF\oem14.inf") {
        return "C:\Windows\INF\oem14.inf"
    }
    $ds = Get-ChildItem "C:\Windows\System32\DriverStore\FileRepository" -Directory -Filter "nv_dispi.inf_amd64_*" -ErrorAction SilentlyContinue |
          Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if ($ds) {
        $inf = Join-Path $ds.FullName "nv_dispi.inf"
        if (Test-Path -LiteralPath $inf) { return $inf }
    }
    throw "Could not locate Native NVIDIA INF (oem14.inf or DriverStore nv_dispi.inf)."
}

function Invoke-ProcessCaptured {
    param(
        [Parameter(Mandatory)][string]$FilePath,
        [Parameter(Mandatory)][string[]]$Arguments
    )
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $FilePath
    $quoted = foreach ($a in $Arguments) {
        if ($a -match '[\s"]') { '"' + ($a -replace '"', '\"') + '"' } else { $a }
    }
    $psi.Arguments = ($quoted -join ' ')
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true

    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi

    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    [void]$proc.Start()
    $stdoutTask = $proc.StandardOutput.ReadToEndAsync()
    $stderrTask = $proc.StandardError.ReadToEndAsync()
    $proc.WaitForExit()
    $sw.Stop()

    return [PSCustomObject]@{
        ExitCode   = $proc.ExitCode
        ElapsedSec = [Math]::Max($sw.Elapsed.TotalSeconds, 0.001)
        StdOut     = $stdoutTask.Result
        StdErr     = $stderrTask.Result
    }
}

function Invoke-FfmpegForBackend {
    param(
        [Parameter(Mandatory)][ValidateSet("native", "gcl6")][string]$Backend,
        [Parameter(Mandatory)][string[]]$FfmpegArgs
    )
    if ($Backend -eq "gcl6") {
        if (-not (Test-Path -LiteralPath $GclRunExe)) {
            throw "gcl_run.exe not found at: $GclRunExe"
        }
        $allArgs = @($FfmpegExe) + $FfmpegArgs
        return Invoke-ProcessCaptured -FilePath $GclRunExe -Arguments $allArgs
    }
    return Invoke-ProcessCaptured -FilePath $FfmpegExe -Arguments $FfmpegArgs
}

function Test-IsUnsupportedCodecError {
    param([string]$Text)
    if ([string]::IsNullOrWhiteSpace($Text)) { return $false }
    $patterns = @(
        "Codec not supported",
        "does not support",
        "not supported by",
        "No capable devices found",
        "Unsupported",
        "NV_ENC_ERR_UNSUPPORTED",
        "OpenEncodeSessionEx failed",
        "InitializeEncoder failed",
        "Bit depth.*not supported",
        "Chroma format.*not supported",
        "incompatible client key",
        "Unknown encoder",
        "Unknown decoder"
    )
    foreach ($p in $patterns) {
        if ($Text -match $p) { return $true }
    }
    return $false
}

function Bind-BothRtx3090 {
    param(
        [Parameter(Mandatory)][string]$InfPath,
        [Parameter(Mandatory)][string]$Label
    )
    if (-not (Test-Path -LiteralPath $BindPciExe)) {
        throw "bind_pci.exe not found at: $BindPciExe"
    }
    if (-not (Test-Path -LiteralPath $InfPath)) {
        throw "Driver INF not found at: $InfPath"
    }
    Write-Host "[DRIVER] Binding BOTH RTX 3090 GPUs to $Label ($InfPath)..." -ForegroundColor Cyan
    foreach ($hwid in $Rtx3090Hwids) {
        $res = Invoke-ProcessCaptured -FilePath $BindPciExe -Arguments @($hwid, $InfPath)
        $msg = ($res.StdOut + " " + $res.StdErr).Trim()
        Write-Host "  $hwid => rc=$($res.ExitCode) $msg"
        if ($res.ExitCode -ne 0) {
            throw "bind_pci.exe failed for $hwid -> $InfPath (rc=$($res.ExitCode)): $msg"
        }
    }
    Start-Sleep -Seconds 3
}

function Ensure-ReferenceClips {
    param(
        [int]$FrameCount
    )
    New-Item -ItemType Directory -Path $SrcDir -Force | Out-Null
    $markerPath = Join-Path $SrcDir ".frames_count"
    $needRegenAll = $false
    if (Test-Path -LiteralPath $markerPath) {
        $existingFrames = (Get-Content -LiteralPath $markerPath -Raw).Trim()
        if ($existingFrames -ne "$FrameCount") {
            Write-Host "[SRC] Frame count changed ($existingFrames -> $FrameCount); regenerating reference clips..." -ForegroundColor Yellow
            $needRegenAll = $true
        }
    } else {
        $needRegenAll = $true
    }

    $srcY4m       = Join-Path $SrcDir "src_4k_8bit.y4m"
    $clipH264     = Join-Path $SrcDir "clip_h264_8b_420.mp4"
    $clipHevc8    = Join-Path $SrcDir "clip_hevc_8b_420.mp4"
    $clipHevc10   = Join-Path $SrcDir "clip_hevc_10b_420.mp4"
    $clipHevc422  = Join-Path $SrcDir "clip_hevc_10b_422.mp4"
    $clipVp9      = Join-Path $SrcDir "clip_vp9_8b_420.webm"
    $clipAv1_8    = Join-Path $SrcDir "clip_av1_8b_420.ivf"
    $clipAv1_10   = Join-Path $SrcDir "clip_av1_10b_420.ivf"

    if ($needRegenAll) {
        foreach ($f in @($srcY4m, $clipH264, $clipHevc8, $clipHevc10, $clipHevc422, $clipVp9, $clipAv1_8, $clipAv1_10)) {
            if (Test-Path -LiteralPath $f) { Remove-Item -LiteralPath $f -Force -ErrorAction SilentlyContinue }
        }
    }

    # 1. Master 4K 8-bit 4:2:0 reference (testsrc2 + mandelbrot PiP + moving text)
    if (-not (Test-Path -LiteralPath $srcY4m)) {
        Write-Host "[SRC] Generating 4K ${FrameCount}-frame synthetic master ($srcY4m)..." -ForegroundColor Cyan
        $fontClause = ""
        if (Test-Path -LiteralPath "C:\Windows\Fonts\consola.ttf") {
            $fontClause = ":fontfile='C\:/Windows/Fonts/consola.ttf'"
        }
        $filterComplex = "[0:v][1:v]overlay=x=64:y=64[bg];[bg]drawtext=text='GCL6 4K MATRIX %{n}'${fontClause}:fontsize=72:fontcolor=white:box=1:boxcolor=black@0.6:x='mod(t*320,w-600)':y=1960,format=yuv420p[v]"
        $argsMaster = @(
            "-hide_banner", "-y", "-v", "error",
            "-f", "lavfi", "-i", "testsrc2=size=${Width}x${Height}:rate=${FpsRate}",
            "-f", "lavfi", "-i", "mandelbrot=size=960x540:rate=${FpsRate}",
            "-filter_complex", $filterComplex,
            "-map", "[v]", "-frames:v", "$FrameCount",
            "-pix_fmt", "yuv420p", $srcY4m
        )
        $r = Invoke-ProcessCaptured -FilePath $FfmpegExe -Arguments $argsMaster
        if ($r.ExitCode -ne 0) {
            # Fallback without drawtext if fontconfig/freetype has an issue
            $filterSimple = "[0:v][1:v]overlay=x=64:y=64,format=yuv420p[v]"
            $argsMaster[13] = $filterSimple
            $r = Invoke-ProcessCaptured -FilePath $FfmpegExe -Arguments $argsMaster
            if ($r.ExitCode -ne 0) {
                throw "Failed to generate $srcY4m (rc=$($r.ExitCode)): $($r.StdErr)"
            }
        }
        Write-Host ("  OK ({0:N1} s, {1:N1} MB)" -f $r.ElapsedSec, ((Get-Item $srcY4m).Length / 1MB))
    }

    # Helper to generate a clip with an ordered list of encoder argument templates
    function Build-ClipWithFallback {
        param(
            [string]$OutPath,
            [string]$Label,
            [array]$Attempts
        )
        if (Test-Path -LiteralPath $OutPath) { return $true }
        foreach ($attempt in $Attempts) {
            $encName = $attempt.Name
            $encArgs = @("-hide_banner", "-y", "-v", "error", "-i", $srcY4m) + $attempt.Args + @($OutPath)
            $res = Invoke-ProcessCaptured -FilePath $FfmpegExe -Arguments $encArgs
            if ($res.ExitCode -eq 0 -and (Test-Path -LiteralPath $OutPath) -and (Get-Item $OutPath).Length -gt 0) {
                Write-Host ("  [SRC] {0} via {1}: OK ({2:N1} s, {3:N0} KB)" -f $Label, $encName, $res.ElapsedSec, ((Get-Item $OutPath).Length / 1KB))
                return $true
            }
            if (Test-Path -LiteralPath $OutPath) { Remove-Item -LiteralPath $OutPath -Force -ErrorAction SilentlyContinue }
        }
        Write-Host ("  [SRC] {0}: SKIPPED (no compatible encoder in this ffmpeg build/GPU)" -f $Label) -ForegroundColor DarkYellow
        return $false
    }

    # 2. H.264 8-bit 4:2:0
    [void](Build-ClipWithFallback -OutPath $clipH264 -Label "clip_h264_8b_420.mp4" -Attempts @(
        @{ Name = "h264_nvenc";  Args = @("-c:v", "h264_nvenc", "-preset", "p4", "-rc", "vbr", "-b:v", "12M", "-pix_fmt", "yuv420p") },
        @{ Name = "libopenh264"; Args = @("-c:v", "libopenh264", "-b:v", "12M", "-pix_fmt", "yuv420p") }
    ))

    # 3. HEVC 8-bit 4:2:0
    [void](Build-ClipWithFallback -OutPath $clipHevc8 -Label "clip_hevc_8b_420.mp4" -Attempts @(
        @{ Name = "hevc_nvenc"; Args = @("-c:v", "hevc_nvenc", "-preset", "p4", "-rc", "vbr", "-b:v", "12M", "-pix_fmt", "yuv420p") },
        @{ Name = "libkvazaar"; Args = @("-c:v", "libkvazaar", "-pix_fmt", "yuv420p") }
    ))

    # 4. HEVC 10-bit 4:2:0
    [void](Build-ClipWithFallback -OutPath $clipHevc10 -Label "clip_hevc_10b_420.mp4" -Attempts @(
        @{ Name = "hevc_nvenc(p010le)"; Args = @("-c:v", "hevc_nvenc", "-profile:v", "main10", "-preset", "p4", "-rc", "vbr", "-b:v", "14M", "-pix_fmt", "p010le") }
    ))

    # 5. HEVC 10-bit 4:2:2 (Ampere NVENC does not encode 4:2:2; attempted gracefully, skipped if unavailable)
    [void](Build-ClipWithFallback -OutPath $clipHevc422 -Label "clip_hevc_10b_422.mp4" -Attempts @(
        @{ Name = "hevc_nvenc(p210le)"; Args = @("-c:v", "hevc_nvenc", "-profile:v", "rext", "-preset", "p4", "-rc", "vbr", "-b:v", "16M", "-pix_fmt", "p210le") }
    ))

    # 6. VP9 8-bit 4:2:0
    [void](Build-ClipWithFallback -OutPath $clipVp9 -Label "clip_vp9_8b_420.webm" -Attempts @(
        @{ Name = "libvpx-vp9"; Args = @("-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", "-row-mt", "1", "-threads", "16", "-b:v", "10M", "-pix_fmt", "yuv420p") }
    ))

    # 7. AV1 8-bit 4:2:0
    [void](Build-ClipWithFallback -OutPath $clipAv1_8 -Label "clip_av1_8b_420.ivf" -Attempts @(
        @{ Name = "libsvtav1(8b)"; Args = @("-c:v", "libsvtav1", "-preset", "12", "-crf", "30", "-pix_fmt", "yuv420p") }
    ))

    # 8. AV1 10-bit 4:2:0
    [void](Build-ClipWithFallback -OutPath $clipAv1_10 -Label "clip_av1_10b_420.ivf" -Attempts @(
        @{ Name = "libsvtav1(10b)"; Args = @("-c:v", "libsvtav1", "-preset", "12", "-crf", "30", "-pix_fmt", "yuv420p10le") }
    ))

    Set-Content -LiteralPath $markerPath -Value "$FrameCount" -NoNewline
    return @{
        SrcY4m      = $srcY4m
        H264_8_420  = $clipH264
        HEVC_8_420  = $clipHevc8
        HEVC_10_420 = $clipHevc10
        HEVC_10_422 = $clipHevc422
        VP9_8_420   = $clipVp9
        AV1_8_420   = $clipAv1_8
        AV1_10_420  = $clipAv1_10
    }
}

function Measure-QualityAndDecodeCheck {
    param(
        [Parameter(Mandatory)][string]$EncodedPath,
        [Parameter(Mandatory)][string]$RefY4mPath
    )
    # 1. Strict decode check (ffmpeg -v error)
    $decRes = Invoke-ProcessCaptured -FilePath $FfmpegExe -Arguments @(
        "-hide_banner", "-v", "error", "-i", $EncodedPath, "-f", "null", "-"
    )
    $decOk = ($decRes.ExitCode -eq 0) -and ([string]::IsNullOrWhiteSpace($decRes.StdErr))

    # 2. PSNR-Y and SSIM (single pass)
    $metRes = Invoke-ProcessCaptured -FilePath $FfmpegExe -Arguments @(
        "-hide_banner", "-i", $EncodedPath, "-i", $RefY4mPath,
        "-lavfi", "[0:v]format=yuv420p,split=2[e1][e2];[1:v]format=yuv420p,split=2[r1][r2];[e1][r1]psnr;[e2][r2]ssim",
        "-f", "null", "-"
    )
    $psnrY = $null
    $ssimAll = $null
    if ($metRes.StdErr -match 'PSNR\s+y:([0-9\.]+|inf)') {
        $psnrY = $Matches[1]
    }
    if ($metRes.StdErr -match 'SSIM\s+.*?All:([0-9\.]+)') {
        $ssimAll = $Matches[1]
    }
    return [PSCustomObject]@{
        DecodeOk = $decOk
        DecodeRc = $decRes.ExitCode
        PsnrY    = $psnrY
        SsimAll  = $ssimAll
    }
}

function Invoke-MatrixSuite {
    param(
        [Parameter(Mandatory)][ValidateSet("native", "gcl6")][string]$Backend,
        [Parameter(Mandatory)][hashtable]$Clips,
        [Parameter(Mandatory)][int]$FrameCount
    )
    $label = if ($Backend -eq "native") { "Native 621.47" } else { "GCL6" }
    Write-Host "`n================ [$label] DECODE & ENCODE MATRIX ($FrameCount frames @ 4K24) ================" -ForegroundColor Green

    $runOutDir = Join-Path $OutDir $Backend
    New-Item -ItemType Directory -Path $runOutDir -Force | Out-Null

    # --- DECODE MATRIX ---
    $decodeSpecs = @(
        @{ Id = "h264_cuvid_8b_420";  Decoder = "h264_cuvid"; Clip = $Clips.H264_8_420 },
        @{ Id = "hevc_cuvid_8b_420";  Decoder = "hevc_cuvid"; Clip = $Clips.HEVC_8_420 },
        @{ Id = "hevc_cuvid_10b_420"; Decoder = "hevc_cuvid"; Clip = $Clips.HEVC_10_420 },
        @{ Id = "hevc_cuvid_10b_422"; Decoder = "hevc_cuvid"; Clip = $Clips.HEVC_10_422 },
        @{ Id = "vp9_cuvid_8b_420";   Decoder = "vp9_cuvid";  Clip = $Clips.VP9_8_420 },
        @{ Id = "av1_cuvid_8b_420";   Decoder = "av1_cuvid";  Clip = $Clips.AV1_8_420 },
        @{ Id = "av1_cuvid_10b_420";  Decoder = "av1_cuvid";  Clip = $Clips.AV1_10_420 }
    )

    $decodeResults = [ordered]@{}
    foreach ($spec in $decodeSpecs) {
        if (-not (Test-Path -LiteralPath $spec.Clip)) {
            $decodeResults[$spec.Id] = [PSCustomObject]@{
                Id = $spec.Id; Status = "SKIP"; Fps = $null; ExitCode = -1; Note = "clip absent"
            }
            Write-Host ("  [DEC] {0,-22} : SKIP (clip absent)" -f $spec.Id) -ForegroundColor DarkYellow
            continue
        }
        $ffArgs = @("-hide_banner", "-v", "error", "-hwaccel", "cuda", "-c:v", $spec.Decoder, "-i", $spec.Clip, "-f", "null", "-")
        $res = Invoke-FfmpegForBackend -Backend $Backend -FfmpegArgs $ffArgs
        $fps = [Math]::Round($FrameCount / $res.ElapsedSec, 1)
        if ($res.ExitCode -eq 0) {
            $status = "PASS"
            $note = ""
            Write-Host ("  [DEC] {0,-22} : PASS  {1,7:N1} fps  ({2:N2}s)" -f $spec.Id, $fps, $res.ElapsedSec)
        } elseif (Test-IsUnsupportedCodecError -Text $res.StdErr) {
            $status = "UNSUPPORTED"
            $note = (($res.StdErr -split "`r?`n") | Where-Object { $_ -match '\S' } | Select-Object -First 1)
            $fps = $null
            Write-Host ("  [DEC] {0,-22} : UNSUPPORTED" -f $spec.Id) -ForegroundColor DarkYellow
        } else {
            $status = "FAIL"
            $note = (($res.StdErr -split "`r?`n") | Where-Object { $_ -match '\S' } | Select-Object -First 1)
            $fps = $null
            Write-Host ("  [DEC] {0,-22} : FAIL (rc={1}) {2}" -f $spec.Id, $res.ExitCode, $note) -ForegroundColor Red
        }
        $decodeResults[$spec.Id] = [PSCustomObject]@{
            Id = $spec.Id; Status = $status; Fps = $fps; ExitCode = $res.ExitCode; Note = $note
        }
    }

    # --- ENCODE + SETTINGS MATRIX ---
    $encodeSpecs = @(
        @{ Id = "h264_P1_VBR_4M";              Ext = "mp4"; TargetKbps = "4000"; Args = @("-c:v", "h264_nvenc", "-preset", "p1", "-rc", "vbr", "-b:v", "4M", "-maxrate", "6M", "-bufsize", "8M", "-pix_fmt", "yuv420p") },
        @{ Id = "h264_P7_VBR_4M";              Ext = "mp4"; TargetKbps = "4000"; Args = @("-c:v", "h264_nvenc", "-preset", "p7", "-rc", "vbr", "-b:v", "4M", "-maxrate", "6M", "-bufsize", "8M", "-spatial-aq", "0", "-rc-lookahead", "0", "-pix_fmt", "yuv420p") },
        @{ Id = "h264_P7_AQ8_LA16_VBR_4M";     Ext = "mp4"; TargetKbps = "4000"; Args = @("-c:v", "h264_nvenc", "-preset", "p7", "-rc", "vbr", "-b:v", "4M", "-maxrate", "6M", "-bufsize", "8M", "-spatial-aq", "1", "-aq-strength", "8", "-rc-lookahead", "16", "-pix_fmt", "yuv420p") },
        @{ Id = "h264_P4_VBR_2M";              Ext = "mp4"; TargetKbps = "2000"; Args = @("-c:v", "h264_nvenc", "-preset", "p4", "-rc", "vbr", "-b:v", "2M", "-maxrate", "3M", "-bufsize", "4M", "-pix_fmt", "yuv420p") },
        @{ Id = "h264_P4_CBR_8M";              Ext = "mp4"; TargetKbps = "8000"; Args = @("-c:v", "h264_nvenc", "-preset", "p4", "-rc", "cbr", "-b:v", "8M", "-maxrate", "8M", "-bufsize", "8M", "-pix_fmt", "yuv420p") },
        @{ Id = "h264_P4_CQP24";               Ext = "mp4"; TargetKbps = "CQP24"; Args = @("-c:v", "h264_nvenc", "-preset", "p4", "-rc", "constqp", "-qp", "24", "-pix_fmt", "yuv420p") },
        @{ Id = "hevc_8bit_P1_VBR_4M";         Ext = "mp4"; TargetKbps = "4000"; Args = @("-c:v", "hevc_nvenc", "-preset", "p1", "-rc", "vbr", "-b:v", "4M", "-maxrate", "6M", "-bufsize", "8M", "-pix_fmt", "yuv420p") },
        @{ Id = "hevc_8bit_P7_AQ8_LA16_VBR_4M";Ext = "mp4"; TargetKbps = "4000"; Args = @("-c:v", "hevc_nvenc", "-preset", "p7", "-rc", "vbr", "-b:v", "4M", "-maxrate", "6M", "-bufsize", "8M", "-spatial-aq", "1", "-aq-strength", "8", "-rc-lookahead", "16", "-pix_fmt", "yuv420p") },
        @{ Id = "hevc_10bit_P7_VBR_6M";        Ext = "mp4"; TargetKbps = "6000"; Args = @("-c:v", "hevc_nvenc", "-profile:v", "main10", "-preset", "p7", "-rc", "vbr", "-b:v", "6M", "-maxrate", "9M", "-bufsize", "12M", "-pix_fmt", "p010le") },
        @{ Id = "av1_8bit_P4_VBR_4M";          Ext = "ivf"; TargetKbps = "4000"; Args = @("-c:v", "av1_nvenc", "-preset", "p4", "-rc", "vbr", "-b:v", "4M", "-maxrate", "6M", "-bufsize", "8M", "-pix_fmt", "yuv420p") },
        @{ Id = "av1_10bit_P4_VBR_6M";         Ext = "ivf"; TargetKbps = "6000"; Args = @("-c:v", "av1_nvenc", "-preset", "p4", "-rc", "vbr", "-b:v", "6M", "-maxrate", "9M", "-bufsize", "12M", "-pix_fmt", "p010le") }
    )

    $durationSec = $FrameCount / [double]$FpsRate
    $encodeResults = [ordered]@{}

    foreach ($spec in $encodeSpecs) {
        $outPath = Join-Path $runOutDir ("{0}.{1}" -f $spec.Id, $spec.Ext)
        if (Test-Path -LiteralPath $outPath) { Remove-Item -LiteralPath $outPath -Force -ErrorAction SilentlyContinue }

        $ffArgs = @("-hide_banner", "-y", "-v", "error", "-i", $Clips.SrcY4m) + $spec.Args + @($outPath)
        $res = Invoke-FfmpegForBackend -Backend $Backend -FfmpegArgs $ffArgs
        $fps = [Math]::Round($FrameCount / $res.ElapsedSec, 1)

        if ($res.ExitCode -eq 0 -and (Test-Path -LiteralPath $outPath) -and (Get-Item $outPath).Length -gt 0) {
            $bytes = (Get-Item $outPath).Length
            $actualKbps = [Math]::Round(($bytes * 8.0 / 1000.0) / $durationSec, 0)
            $qual = Measure-QualityAndDecodeCheck -EncodedPath $outPath -RefY4mPath $Clips.SrcY4m
            $status = if ($qual.DecodeOk) { "PASS" } else { "DEC_ERR" }
            Write-Host ("  [ENC] {0,-30} : {1,-7} {2,6:N1} fps | {3,5}/{4,-5} kbps | PSNR-Y {5,5} | SSIM {6,6} | dec={7}" -f `
                $spec.Id, $status, $fps, $actualKbps, $spec.TargetKbps, $qual.PsnrY, $qual.SsimAll, $qual.DecodeOk)
            $encodeResults[$spec.Id] = [PSCustomObject]@{
                Id = $spec.Id; Status = $status; Fps = $fps; ActualKbps = $actualKbps; TargetKbps = $spec.TargetKbps
                PsnrY = $qual.PsnrY; SsimAll = $qual.SsimAll; DecodeOk = $qual.DecodeOk; ExitCode = 0; Note = ""
            }
        } elseif (Test-IsUnsupportedCodecError -Text $res.StdErr) {
            $note = (($res.StdErr -split "`r?`n") | Where-Object { $_ -match '\S' } | Select-Object -First 1)
            Write-Host ("  [ENC] {0,-30} : UNSUPPORTED" -f $spec.Id) -ForegroundColor DarkYellow
            $encodeResults[$spec.Id] = [PSCustomObject]@{
                Id = $spec.Id; Status = "UNSUPPORTED"; Fps = $null; ActualKbps = $null; TargetKbps = $spec.TargetKbps
                PsnrY = $null; SsimAll = $null; DecodeOk = $null; ExitCode = $res.ExitCode; Note = $note
            }
        } else {
            $note = (($res.StdErr -split "`r?`n") | Where-Object { $_ -match '\S' } | Select-Object -First 1)
            Write-Host ("  [ENC] {0,-30} : FAIL (rc={1}) {2}" -f $spec.Id, $res.ExitCode, $note) -ForegroundColor Red
            $encodeResults[$spec.Id] = [PSCustomObject]@{
                Id = $spec.Id; Status = "FAIL"; Fps = $null; ActualKbps = $null; TargetKbps = $spec.TargetKbps
                PsnrY = $null; SsimAll = $null; DecodeOk = $false; ExitCode = $res.ExitCode; Note = $note
            }
        }
    }

    return [PSCustomObject]@{
        Backend = $Backend
        Decode  = $decodeResults
        Encode  = $encodeResults
    }
}

function Format-DecCell {
    param($Row)
    if ($null -eq $Row) { return "-" }
    if ($Row.Status -eq "PASS") { return ("{0:N1} fps (OK)" -f $Row.Fps) }
    return $Row.Status
}

function Format-EncCell {
    param($Row)
    if ($null -eq $Row) { return "-" }
    if ($Row.Status -eq "PASS" -or $Row.Status -eq "DEC_ERR") {
        $d = if ($Row.DecodeOk) { "OK" } else { "ERR" }
        return ("{0:N1} fps / {1}k / Y:{2} / S:{3} / {4}" -f $Row.Fps, $Row.ActualKbps, $Row.PsnrY, $Row.SsimAll, $d)
    }
    return $Row.Status
}

function Write-MarkdownSummary {
    param(
        $NativeRes,
        $Gcl6Res
    )
    Write-Host "`n## FFmpeg 4K Video Codec & Settings Matrix ($Frames frames @ ${Width}x${Height} ${FpsRate}fps)`n" -ForegroundColor Cyan

    # Decode table
    Write-Host "### Decode Matrix (CUVID / NVDEC)"
    $decKeys = if ($NativeRes) { $NativeRes.Decode.Keys } else { $Gcl6Res.Decode.Keys }
    if ($NativeRes -and $Gcl6Res) {
        Write-Host "| Decoder Test | Native 621.47 | GCL6 | Ratio (GCL6/Native) |"
        Write-Host "| :--- | :---: | :---: | :---: |"
        foreach ($k in $decKeys) {
            $n = $NativeRes.Decode[$k]
            $g = $Gcl6Res.Decode[$k]
            $ratio = if ($n.Status -eq "PASS" -and $g.Status -eq "PASS" -and $n.Fps -gt 0) {
                "{0:N2}x" -f ($g.Fps / $n.Fps)
            } else { "-" }
            Write-Host ('| `{0}` | {1} | {2} | {3} |' -f $k, (Format-DecCell $n), (Format-DecCell $g), $ratio)
        }
    } elseif ($NativeRes) {
        Write-Host "| Decoder Test | Status | FPS | Exit Code |"
        Write-Host "| :--- | :---: | ---: | :---: |"
        foreach ($k in $decKeys) {
            $n = $NativeRes.Decode[$k]
            $fpsStr = if ($null -ne $n.Fps) { "{0:N1}" -f $n.Fps } else { "-" }
            Write-Host ('| `{0}` | {1} | {2} | {3} |' -f $k, $n.Status, $fpsStr, $n.ExitCode)
        }
    } else {
        Write-Host "| Decoder Test | Status | FPS | Exit Code |"
        Write-Host "| :--- | :---: | ---: | :---: |"
        foreach ($k in $decKeys) {
            $g = $Gcl6Res.Decode[$k]
            $fpsStr = if ($null -ne $g.Fps) { "{0:N1}" -f $g.Fps } else { "-" }
            Write-Host ('| `{0}` | {1} | {2} | {3} |' -f $k, $g.Status, $fpsStr, $g.ExitCode)
        }
    }

    # Encode table
    Write-Host "`n### Encode + Settings Matrix (NVENC)"
    $encKeys = if ($NativeRes) { $NativeRes.Encode.Keys } else { $Gcl6Res.Encode.Keys }
    if ($NativeRes -and $Gcl6Res) {
        Write-Host "| Encode Preset | Target | Native 621.47 (FPS / kbps / PSNR-Y / SSIM / Dec) | GCL6 (FPS / kbps / PSNR-Y / SSIM / Dec) |"
        Write-Host "| :--- | :---: | :--- | :--- |"
        foreach ($k in $encKeys) {
            $n = $NativeRes.Encode[$k]
            $g = $Gcl6Res.Encode[$k]
            Write-Host ('| `{0}` | {1} | {2} | {3} |' -f $k, $n.TargetKbps, (Format-EncCell $n), (Format-EncCell $g))
        }
    } else {
        $active = if ($NativeRes) { $NativeRes } else { $Gcl6Res }
        $colName = if ($NativeRes) { "Native 621.47" } else { "GCL6" }
        Write-Host "| Encode Preset ($colName) | Status | FPS | Actual / Target kbps | PSNR-Y (dB) | SSIM | Decode OK |"
        Write-Host "| :--- | :---: | ---: | :---: | ---: | ---: | :---: |"
        foreach ($k in $encKeys) {
            $r = $active.Encode[$k]
            $fpsStr  = if ($null -ne $r.Fps)        { "{0:N1}" -f $r.Fps } else { "-" }
            $kbpsStr = if ($null -ne $r.ActualKbps) { "$($r.ActualKbps) / $($r.TargetKbps)" } else { "- / $($r.TargetKbps)" }
            $psnrStr = if ($null -ne $r.PsnrY)      { "$($r.PsnrY)" } else { "-" }
            $ssimStr = if ($null -ne $r.SsimAll)    { "$($r.SsimAll)" } else { "-" }
            $decStr  = if ($null -ne $r.DecodeOk)   { if ($r.DecodeOk) { "0 (OK)" } else { "ERR" } } else { "-" }
            Write-Host ('| `{0}` | {1} | {2} | {3} | {4} | {5} | {6} |' -f $k, $r.Status, $fpsStr, $kbpsStr, $psnrStr, $ssimStr, $decStr)
        }
    }
}

# === MAIN ===
$nativeResult  = $null
$gcl6Result    = $null
$needSwitch    = ($Mode -eq "ab") -or (($Mode -eq "gcl6") -and (-not $SkipDriverSwitch))
$didSwitch     = $false
$nativeInfPath = $null

if ($needSwitch) {
    $nativeInfPath = Resolve-NativeNvidiaInf
}

try {
    $clips = Ensure-ReferenceClips -FrameCount $Frames

    if ($Mode -eq "native" -or $Mode -eq "ab") {
        $nativeResult = Invoke-MatrixSuite -Backend "native" -Clips $clips -FrameCount $Frames
    }

    if ($Mode -eq "gcl6" -or $Mode -eq "ab") {
        if ($needSwitch) {
            $didSwitch = $true
            Bind-BothRtx3090 -InfPath $GclWddmInf -Label "GCL6 WDDM"
            Write-Host "[WARMUP] Initializing GCL6 driver context..." -ForegroundColor DarkGray
            [void](Invoke-FfmpegForBackend -Backend "GCL6" -FfmpegArgs @("-hide_banner", "-v", "error", "-hwaccel", "cuda", "-c:v", "h264_cuvid", "-i", $clips.H264_8_420, "-frames:v", "4", "-f", "null", "-"))
        }
        $gcl6Result = Invoke-MatrixSuite -Backend "gcl6" -Clips $clips -FrameCount $Frames
    }

    Write-MarkdownSummary -NativeRes $nativeResult -Gcl6Res $gcl6Result
}
finally {
    if ($didSwitch -and $nativeInfPath) {
        Write-Host "`n[DRIVER] Restoring BOTH RTX 3090 GPUs to Native NVIDIA ($nativeInfPath)..." -ForegroundColor Yellow
        try {
            Bind-BothRtx3090 -InfPath $nativeInfPath -Label "Native NVIDIA 621.47"
            $smi = Invoke-ProcessCaptured -FilePath "nvidia-smi" -Arguments @("--query-gpu=index,name,driver_version", "--format=csv,noheader")
            Write-Host "[DRIVER] Verified via nvidia-smi:`n$($smi.StdOut.Trim())" -ForegroundColor Green
        } catch {
            Write-Host "[DRIVER] WARNING: Restore failed: $_" -ForegroundColor Red
        }
    }

    if (-not $KeepOutputs -and (Test-Path -LiteralPath $OutDir)) {
        Remove-Item -LiteralPath $OutDir -Recurse -Force -ErrorAction SilentlyContinue
        Write-Host "[CLEANUP] Removed temporary outputs in $OutDir"
    }
}
