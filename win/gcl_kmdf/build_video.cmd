@echo off
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "D=E:\gpu-compute-lab\win\gcl_kmdf"
"C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v12.8\bin\nvcc.exe" -O3 -arch=sm_86 -cubin "%D%\gcl_video_kernels.cu" -o "%D%\gcl_video_kernels.cubin" || exit /b 1
powershell -NoProfile -Command "$b=[IO.File]::ReadAllBytes('%D%\gcl_video_kernels.cubin'); $sb=New-Object Text.StringBuilder; [void]$sb.AppendLine('static const unsigned char g_gcl_video_cubin[] = {'); for($i=0;$i -lt $b.Length;$i+=16){$e=[Math]::Min($i+16,$b.Length); $line=($b[$i..($e-1)] | ForEach-Object {'0x{0:x2}' -f $_}) -join ','; [void]$sb.AppendLine('  '+$line+',');} [void]$sb.AppendLine('};'); [IO.File]::WriteAllText('%D%\gcl_video_cubin.h',$sb.ToString());" || exit /b 1
cl.exe /nologo /O2 /LD /I"%D%" "%D%\gcl_nvenc.c" /Fe:"%D%\nvEncodeAPI64.dll" /link /DEF:"%D%\gcl_nvenc.def" || exit /b 1
cl.exe /nologo /O2 /LD /I"%D%" "%D%\gcl_nvcuvid.c" /Fe:"%D%\nvcuvid.dll" /link /DEF:"%D%\gcl_nvcuvid.def" || exit /b 1
cl.exe /nologo /O2 /LD "%D%\gcl_redirect.c" /Fe:"%D%\gcl_redirect.dll" || exit /b 1
echo BUILD_VIDEO_OK
