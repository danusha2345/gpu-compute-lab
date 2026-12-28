@echo off
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "D=E:\gpu-compute-lab\win\gcl_gl"
set "PATH=C:\Users\Danik\.cargo\bin;%PATH%"
cargo rustc --release --manifest-path "E:\gpu-compute-lab\win\gcl_gl_rs\Cargo.toml" --lib --crate-type=staticlib -- -C panic=abort || exit /b 1
cl.exe /nologo /O2 /LD "%D%\gcl_gl_icd.c" "E:\gpu-compute-lab\win\gcl_gl_rs\target\release\gcl_gl_rs.lib" /Fo:"%D%\gcl_gl_icd.obj" /Fe:"%D%\gcl_gl_icd.dll" /link /DEF:"%D%\gcl_gl_icd.def" /IMPLIB:"%D%\gcl_gl_icd.lib" || exit /b 1
cl.exe /nologo /O2 "%D%\test_gl_icd.c" /Fo:"%D%\test_gl_icd.obj" /Fe:"%D%\test_gl_icd.exe" || exit /b 1
cl.exe /nologo /O2 "%D%\test_wgl_live.c" /Fo:"%D%\test_wgl_live.obj" /Fe:"%D%\test_wgl_live.exe" opengl32.lib gdi32.lib user32.lib || exit /b 1
pushd "%D%"
"%D%\test_gl_icd.exe"
set "RC=%ERRORLEVEL%"
if not "%RC%"=="0" (popd & exit /b %RC%)
"%D%\test_wgl_live.exe" --direct-icd
set "RC=%ERRORLEVEL%"
popd
if not "%RC%"=="0" exit /b %RC%
echo BUILD_GL_OK
