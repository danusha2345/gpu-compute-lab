@echo off
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "D=E:\gpu-compute-lab\win\gcl_kmdf"
"C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v12.8\bin\nvcc.exe" -arch=sm_86 -o "%D%\bench_stock_cuda.exe" "%D%\bench_win_cuda.cu" || exit /b 1
"C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v12.8\bin\nvcc.exe" -arch=sm_86 -cudart=shared -o "%D%\bench_gcl_cuda.exe" "%D%\bench_win_cuda.cu" -L"%D%" -lgcl_cudart || exit /b 1
echo BUILD_BENCH_OK
