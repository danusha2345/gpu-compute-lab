@echo off
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "D=E:\gpu-compute-lab\win\gcl_kmdf"
cl.exe /nologo /O2 /LD "%D%\gcl_redirect.c" /Fe:"%D%\gcl_redirect.dll" || exit /b 1
cl.exe /nologo /O2 "%D%\gcl_run.c" /Fe:"%D%\gcl_run.exe" || exit /b 1
echo BUILD_REDIR_OK
