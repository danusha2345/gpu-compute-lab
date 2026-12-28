@echo off
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "D=E:\gpu-compute-lab\win\gcl_wddm"
set "PATH=C:\Users\Danik\.cargo\bin;%PATH%"
cargo rustc --release --manifest-path "E:\gpu-compute-lab\win\gcl_umd_rs\Cargo.toml" --lib --crate-type=staticlib -- -C panic=abort || exit /b 1
cl.exe /nologo /W4 /WX- /O2 /LD "%D%\gcl_umd.c" "E:\gpu-compute-lab\win\gcl_umd_rs\target\release\gcl_umd_rs.lib" /Fo:"%D%\gcl_umd.obj" /Fe:"%D%\gcl_umd.dll" /link /DEF:"%D%\gcl_umd.def" /IMPLIB:"%D%\gcl_umd.lib" || exit /b 1
cl.exe /nologo /W4 /WX- /O2 "%D%\test_umd.c" /Fo:"%D%\test_umd.obj" /Fe:"%D%\test_umd.exe" || exit /b 1
pushd "%D%"
"%D%\test_umd.exe"
set "RC=%ERRORLEVEL%"
popd
if not "%RC%"=="0" exit /b %RC%
echo BUILD_UMD_OK
