@echo off
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "D=E:\gpu-compute-lab\win\gcl_kmdf"
set "PATH=C:\Users\Danik\.cargo\bin;%PATH%"
cargo rustc --release --manifest-path "E:\gpu-compute-lab\win\gcl_cuda_rs\Cargo.toml" --lib --crate-type=staticlib -- -C panic=abort || exit /b 1
cargo rustc --release --manifest-path "E:\gpu-compute-lab\win\gcl_cudart_rs\Cargo.toml" --lib --crate-type=staticlib -- -C panic=abort || exit /b 1
cl.exe /nologo /O2 /LD /I"%D%" "%D%\gcl_cudart_win.c" "E:\gpu-compute-lab\target\release\gcl_cuda_rs.lib" "E:\gpu-compute-lab\win\gcl_cudart_rs\target\release\gcl_cudart_rs.lib" /Fe:"%D%\gcl_cudart.dll" /link /FORCE:MULTIPLE /IMPLIB:"%D%\gcl_cudart.lib" || exit /b 1
cl.exe /nologo /O2 /I"%D%" "%D%\test_win_cuda.c" "%D%\gcl_cudart.lib" /Fe:"%D%\test_win_cuda.exe" || exit /b 1
"C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v12.8\bin\nvcc.exe" -arch=sm_86 -cudart=shared -o "%D%\test_win_nvcc.exe" "%D%\test_win_nvcc.cu" -L"%D%" -lgcl_cudart || exit /b 1
echo BUILD_RT_OK
