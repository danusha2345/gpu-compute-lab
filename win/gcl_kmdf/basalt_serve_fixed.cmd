@echo off
rem Basalt Ampere 0.7.2, two GCL6 devices, fixed expert placement.
rem Arguments: full path to basalt.exe and full path to Qwen4 SC117 IQ3 .basalt.
setlocal DisableDelayedExpansion
if "%~2"=="" exit /b 2
if not exist "%~1" exit /b 2
if not exist "%~2" exit /b 2
if not exist "%~dp0gcl_run.exe" exit /b 2
set "CUDA_DEVICE_ORDER=PCI_BUS_ID"
set "CUDA_VISIBLE_DEVICES=0,1"
set "GCL6_PEER_STATS="
set "GCL6_KMDF_INDEX="
set "GCL6_NO_DAG=1"
set "GCL6_NO_UM_GPFIFO=1"
set "GCL6_HOST_POINTER_ARGS=_ZN6basalt7kernels47_GLOBAL__N__08893ed4_14_elementwise_cu_c277e10719scatter_rows_kernelEPK6float4PS2_PKixS7_@1;_ZN6basalt7kernels23copy_from_mapped_kernelEP6float4PVKS1_x@1;_ZN6basalt7prefill3mmq43_GLOBAL__N__52409e92_10_moe_mmq_cu_3fb372df16gather_q8_kernelEPK5uint4xPKiPS3_xx@0"
rem gcl_run in this build requires paths without spaces.
set "exe=%~f1"
set "model=%~f2"
if not "%exe: =%"=="%exe%" exit /b 2
if not "%model: =%"=="%model%" exit /b 2
pushd "%~dp1" || exit /b 2
"%~dp0gcl_run.exe" "%exe%" --serve --model "%model%" --greedy --gpu 0,1 --gpu-mode peer --gpu-share 1,1 --expert-cache 5120 --mmap-experts --ple-io direct --spec 0 --suffix-draft 0 --adapt-swaps 0 --peer-adapt-swaps 0 --prefill 256 --max-context 8192
set "status=%errorlevel%"
popd
exit /b %status%
