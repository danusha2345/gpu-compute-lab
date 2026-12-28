@echo off
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "D=E:\gpu-compute-lab\win\gcl_kmdf"
set "PATH=C:\Users\Danik\.cargo\bin;%PATH%"
cargo rustc --release --manifest-path "E:\gpu-compute-lab\win\gcl_video_rs\Cargo.toml" --lib --crate-type=staticlib -- -C panic=abort || exit /b 1
"C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v12.8\bin\nvcc.exe" -O3 -arch=sm_86 -cubin "%D%\gcl_video_kernels.cu" -o "%D%\gcl_video_kernels.cubin" || exit /b 1
powershell -NoProfile -Command "$b=[IO.File]::ReadAllBytes('%D%\gcl_video_kernels.cubin'); $sb=New-Object Text.StringBuilder; [void]$sb.AppendLine('static const unsigned char g_gcl_video_cubin[] = {'); for($i=0;$i -lt $b.Length;$i+=16){$e=[Math]::Min($i+16,$b.Length); $line=($b[$i..($e-1)] | ForEach-Object {'0x{0:x2}' -f $_}) -join ','; [void]$sb.AppendLine('  '+$line+',');} [void]$sb.AppendLine('};'); [IO.File]::WriteAllText('%D%\gcl_video_cubin.h',$sb.ToString());" || exit /b 1
cl.exe /nologo /O2 /LD /I"%D%" "%D%\gcl_nvenc.c" "E:\gpu-compute-lab\target\release\gcl_video_rs.lib" /Fe:"%D%\nvEncodeAPI64.dll" /link /DEF:"%D%\gcl_nvenc.def" || exit /b 1
cl.exe /nologo /O2 /LD /I"%D%" "%D%\gcl_nvcuvid.c" "E:\gpu-compute-lab\target\release\gcl_video_rs.lib" /Fe:"%D%\nvcuvid.dll" /link /DEF:"%D%\gcl_nvcuvid.def" || exit /b 1
cl.exe /nologo /O2 /LD "%D%\gcl_redirect.c" "E:\gpu-compute-lab\win\gcl_cudart_rs\target\release\gcl_cudart_rs.lib" /Fe:"%D%\gcl_redirect.dll" || exit /b 1
cl.exe /nologo /O2 /I"%D%" "%D%\test_video_resolve.c" /Fe:"%D%\test_video_resolve.exe" || exit /b 1
"%D%\test_video_resolve.exe" || exit /b 1
echo BUILD_VIDEO_OK