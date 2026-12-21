@echo off
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "D=E:\gpu-compute-lab\win\gcl_kmdf"
set "PATH=C:\Users\Danik\.cargo\bin;%PATH%"
cargo rustc --release --manifest-path "E:\gpu-compute-lab\win\gcl_nvml_rs\Cargo.toml" --lib --crate-type=staticlib -- -C panic=abort || exit /b 1
cl.exe /nologo /O2 /LD "%D%\gcl_nvml.c" "E:\gpu-compute-lab\target\release\gcl_nvml_rs.lib" /Fe:"%D%\nvml.dll" /link /DEF:"%D%\gcl_nvml.def" /IMPLIB:"%D%\nvml.lib" || exit /b 1
echo BUILD_NVML_OK