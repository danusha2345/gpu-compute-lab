@echo off
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "D=E:\gpu-compute-lab\win\gcl_kmdf"
set "PATH=C:\Users\Danik\.cargo\bin;%PATH%"
cargo rustc --release --manifest-path "E:\gpu-compute-lab\win\gcl_cudart_rs\Cargo.toml" --lib --crate-type=staticlib -- -C panic=abort || exit /b 1
cl.exe /nologo /O2 /LD "%D%\gcl_redirect.c" "E:\gpu-compute-lab\win\gcl_cudart_rs\target\release\gcl_cudart_rs.lib" /Fe:"%D%\gcl_redirect.dll" || exit /b 1
cl.exe /nologo /O2 "%D%\gcl_run.c" /Fe:"%D%\gcl_run.exe" || exit /b 1
echo BUILD_REDIR_OK
