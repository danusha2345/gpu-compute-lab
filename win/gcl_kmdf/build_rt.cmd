@echo off
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul
set D=E:\gpu-compute-lab\win\gcl_kmdf
cl.exe /nologo /O2 /LD /I"%D%" "%D%\gcl_cudart_win.c" /Fe:"%D%\gcl_cudart.dll" /link /IMPLIB:"%D%\gcl_cudart.lib"
if errorlevel 1 exit /b 1
cl.exe /nologo /O2 /I"%D%" "%D%\test_win_cuda.c" "%D%\gcl_cudart.lib" /Fe:"%D%\test_win_cuda.exe"
if errorlevel 1 exit /b 1
