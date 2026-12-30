@echo off
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "D=E:\gpu-compute-lab\win\gcl_vk"
set "PATH=C:\Users\Danik\.cargo\bin;%PATH%"
cargo rustc --release --manifest-path "E:\gpu-compute-lab\win\gcl_vk_rs\Cargo.toml" --lib --crate-type=staticlib -- -C panic=abort || exit /b 1
cl.exe /nologo /O2 /LD "%D%\gcl_vk_icd.c" "E:\gpu-compute-lab\win\gcl_vk_rs\target\release\gcl_vk_rs.lib" /Fo:"%D%\gcl_vk_icd.obj" /Fe:"%D%\gcl_vk_icd.dll" /link /DEF:"%D%\gcl_vk_icd.def" /IMPLIB:"%D%\gcl_vk_icd.lib" || exit /b 1
cl.exe /nologo /O2 "%D%\test_vk_icd.c" /Fo:"%D%\test_vk_icd.obj" /Fe:"%D%\test_vk_icd.exe" || exit /b 1
cl.exe /nologo /O2 "%D%\test_vk_swapchain_present.c" /Fo:"%D%\test_vk_swapchain_present.obj" /Fe:"%D%\test_vk_swapchain_present.exe" user32.lib gdi32.lib || exit /b 1
pushd "%D%"
"%D%\test_vk_icd.exe"
set "RC=%ERRORLEVEL%"
popd
if not "%RC%"=="0" exit /b %RC%
echo BUILD_VK_OK
