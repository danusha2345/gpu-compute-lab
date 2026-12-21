@echo off
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "D=E:\gpu-compute-lab\win\gcl_kmdf"
set "PATH=C:\Users\Danik\.cargo\bin;%PATH%"
cargo rustc --release --manifest-path "E:\gpu-compute-lab\win\gcl_cuda_rs\Cargo.toml" --lib --crate-type=staticlib -- -C panic=abort || exit /b 1
if not exist "%D%\zstd_dec.lib" (
    if exist "%D%\zstd_obj" rmdir /s /q "%D%\zstd_obj"
    mkdir "%D%\zstd_obj" || exit /b 1
    cl.exe /nologo /O2 /c /DZSTD_DISABLE_ASM=1 /I"%D%\zstd_dec" /I"%D%\zstd_dec\common" /Fo:"%D%\zstd_obj\\" ^
        "%D%\zstd_dec\common\debug.c" ^
        "%D%\zstd_dec\common\entropy_common.c" ^
        "%D%\zstd_dec\common\error_private.c" ^
        "%D%\zstd_dec\common\fse_decompress.c" ^
        "%D%\zstd_dec\common\xxhash.c" ^
        "%D%\zstd_dec\common\zstd_common.c" ^
        "%D%\zstd_dec\decompress\huf_decompress.c" ^
        "%D%\zstd_dec\decompress\zstd_ddict.c" ^
        "%D%\zstd_dec\decompress\zstd_decompress.c" ^
        "%D%\zstd_dec\decompress\zstd_decompress_block.c" || exit /b 1
    lib.exe /nologo /OUT:"%D%\zstd_dec.lib" "%D%\zstd_obj\*.obj" || exit /b 1
    rmdir /s /q "%D%\zstd_obj"
)
cl.exe /nologo /O2 /LD /I"%D%" /I"%D%\zstd_dec" "%D%\gcl_nvcuda.c" "%D%\zstd_dec.lib" "E:\gpu-compute-lab\target\release\gcl_cuda_rs.lib" /Fe:"%D%\nvcuda.dll" /link /IMPLIB:"%D%\nvcuda.lib" || exit /b 1
cl.exe /nologo /O2 /I"%D%" "%D%\test_nvcuda.c" "%D%\nvcuda.lib" /Fe:"%D%\test_nvcuda.exe" || exit /b 1
echo BUILD_NVCUDA_OK