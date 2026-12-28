@echo off
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1

set "DIR=%~dp0"
pushd "%DIR%" || exit /b 1
cl.exe /nologo /W4 /O2 /I. test_hip_loader.c /Fe:test_hip_loader.exe || exit /b 1
popd
echo BUILD_HIP_TEST_OK
