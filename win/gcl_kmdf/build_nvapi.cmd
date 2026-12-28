@echo off
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "D=E:\gpu-compute-lab\win\gcl_kmdf"
set "PATH=C:\Users\Danik\.cargo\bin;%PATH%"
cargo rustc --release --manifest-path "E:\gpu-compute-lab\win\gcl_nvapi_rs\Cargo.toml" --lib --crate-type=staticlib -- -C panic=abort || exit /b 1
cl.exe /nologo /O2 /LD "%D%\gcl_nvapi.c" "E:\gpu-compute-lab\win\gcl_nvapi_rs\target\release\gcl_nvapi_rs.lib" /Fo:"%D%\gcl_nvapi.obj" /Fe:"%D%\nvapi64.dll" /link /DEF:"%D%\gcl_nvapi.def" /IMPLIB:"%D%\nvapi64.lib" || exit /b 1
cl.exe /nologo /O2 "%D%\test_nvapi.c" /Fo:"%D%\test_nvapi.obj" /Fe:"%D%\test_nvapi.exe" || exit /b 1
cl.exe /nologo /O2 "%D%\test_resolve_readiness.c" /Fo:"%D%\test_resolve_readiness.obj" /Fe:"%D%\test_resolve_readiness.exe" gdi32.lib user32.lib opengl32.lib || exit /b 1
pushd "%D%"
"%D%\test_nvapi.exe"
set "RC=%ERRORLEVEL%"
popd
if not "%RC%"=="0" exit /b %RC%
echo BUILD_NVAPI_OK
