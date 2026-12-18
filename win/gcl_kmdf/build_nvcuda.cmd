@echo off
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "D=E:\gpu-compute-lab\win\gcl_kmdf"
cl.exe /nologo /O2 /LD /I"%D%" "%D%\gcl_nvcuda.c" /Fe:"%D%\nvcuda.dll" /link /IMPLIB:"%D%\nvcuda.lib" || exit /b 1
cl.exe /nologo /O2 /I"%D%" "%D%\test_nvcuda.c" "%D%\nvcuda.lib" /Fe:"%D%\test_nvcuda.exe" || exit /b 1
echo BUILD_NVCUDA_OK
