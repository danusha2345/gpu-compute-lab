@echo off
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "D=E:\gpu-compute-lab\win\gcl_kmdf"
cl.exe /nologo /O2 /LD "%D%\gcl_nvml.c" /Fe:"%D%\nvml.dll" /link /DEF:"%D%\gcl_nvml.def" /IMPLIB:"%D%\nvml.lib" || exit /b 1
echo BUILD_NVML_OK
