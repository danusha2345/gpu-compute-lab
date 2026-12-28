//! CUDA Runtime error codes, CUresult -> cudaError_t mapping, and static C-strings.

pub const CUDA_SUCCESS: i32 = 0;
pub const CUDA_ERROR_INVALID_VALUE: i32 = 1;
pub const CUDA_ERROR_MEMORY_ALLOCATION: i32 = 2;
pub const CUDA_ERROR_INITIALIZATION_ERROR: i32 = 3;
pub const CUDA_ERROR_CUDART_UNLOADING: i32 = 4;
pub const CUDA_ERROR_PROFILER_DISABLED: i32 = 5;
pub const CUDA_ERROR_INVALID_CONFIGURATION: i32 = 9;
pub const CUDA_ERROR_INVALID_PITCH_VALUE: i32 = 12;
pub const CUDA_ERROR_INVALID_SYMBOL: i32 = 13;
pub const CUDA_ERROR_INVALID_HOST_POINTER: i32 = 16;
pub const CUDA_ERROR_INVALID_DEVICE_POINTER: i32 = 17;
pub const CUDA_ERROR_INVALID_TEXTURE: i32 = 18;
pub const CUDA_ERROR_INVALID_CHANNEL_DESCRIPTOR: i32 = 20;
pub const CUDA_ERROR_INVALID_MEMCPY_DIRECTION: i32 = 21;
pub const CUDA_ERROR_INSUFFICIENT_DRIVER: i32 = 35;
pub const CUDA_ERROR_SET_ON_ACTIVE_PROCESS: i32 = 36;
pub const CUDA_ERROR_INVALID_SURFACE: i32 = 37;
pub const CUDA_ERROR_NO_DEVICE: i32 = 100;
pub const CUDA_ERROR_INVALID_DEVICE: i32 = 101;
pub const CUDA_ERROR_INVALID_IMAGE: i32 = 200;
pub const CUDA_ERROR_INVALID_CONTEXT: i32 = 201;
pub const CUDA_ERROR_MAP_BUFFER_OBJECT_FAILED: i32 = 205;
pub const CUDA_ERROR_UNMAP_BUFFER_OBJECT_FAILED: i32 = 206;
pub const CUDA_ERROR_ARRAY_IS_MAPPED: i32 = 207;
pub const CUDA_ERROR_ALREADY_MAPPED: i32 = 208;
pub const CUDA_ERROR_NO_KERNEL_IMAGE_FOR_DEVICE: i32 = 209;
pub const CUDA_ERROR_ALREADY_ACQUIRED: i32 = 210;
pub const CUDA_ERROR_NOT_MAPPED: i32 = 211;
pub const CUDA_ERROR_INVALID_SOURCE: i32 = 300;
pub const CUDA_ERROR_FILE_NOT_FOUND: i32 = 301;
pub const CUDA_ERROR_SHARED_OBJECT_SYMBOL_NOT_FOUND: i32 = 302;
pub const CUDA_ERROR_SHARED_OBJECT_INIT_FAILED: i32 = 303;
pub const CUDA_ERROR_OPERATING_SYSTEM: i32 = 304;
pub const CUDA_ERROR_INVALID_RESOURCE_HANDLE: i32 = 400;
pub const CUDA_ERROR_ILLEGAL_STATE: i32 = 401;
pub const CUDA_ERROR_NOT_FOUND: i32 = 500;
pub const CUDA_ERROR_NOT_READY: i32 = 600;
pub const CUDA_ERROR_ILLEGAL_ADDRESS: i32 = 700;
pub const CUDA_ERROR_LAUNCH_OUT_OF_RESOURCES: i32 = 701;
pub const CUDA_ERROR_LAUNCH_TIMEOUT: i32 = 702;
pub const CUDA_ERROR_PEER_ACCESS_ALREADY_ENABLED: i32 = 704;
pub const CUDA_ERROR_PEER_ACCESS_NOT_ENABLED: i32 = 705;
pub const CUDA_ERROR_DEVICE_ALREADY_IN_USE: i32 = 708;
pub const CUDA_ERROR_ASSERT: i32 = 710;
pub const CUDA_ERROR_TOO_MANY_PEERS: i32 = 711;
pub const CUDA_ERROR_HOST_MEMORY_ALREADY_REGISTERED: i32 = 712;
pub const CUDA_ERROR_HOST_MEMORY_NOT_REGISTERED: i32 = 713;
pub const CUDA_ERROR_HARDWARE_STACK_ERROR: i32 = 714;
pub const CUDA_ERROR_ILLEGAL_INSTRUCTION: i32 = 715;
pub const CUDA_ERROR_MISALIGNED_ADDRESS: i32 = 716;
pub const CUDA_ERROR_INVALID_ADDRESS_SPACE: i32 = 717;
pub const CUDA_ERROR_INVALID_PC: i32 = 718;
pub const CUDA_ERROR_LAUNCH_FAILURE: i32 = 719;
pub const CUDA_ERROR_NOT_PERMITTED: i32 = 800;
pub const CUDA_ERROR_NOT_SUPPORTED: i32 = 801;
pub const CUDA_ERROR_SYSTEM_NOT_READY: i32 = 802;
pub const CUDA_ERROR_SYSTEM_DRIVER_MISMATCH: i32 = 803;
pub const CUDA_ERROR_STREAM_CAPTURE_UNSUPPORTED: i32 = 900;
pub const CUDA_ERROR_STREAM_CAPTURE_INVALIDATED: i32 = 901;
pub const CUDA_ERROR_STREAM_CAPTURE_MERGE: i32 = 902;
pub const CUDA_ERROR_STREAM_CAPTURE_UNMATCHED: i32 = 903;
pub const CUDA_ERROR_STREAM_CAPTURE_UNJOINED: i32 = 904;
pub const CUDA_ERROR_STREAM_CAPTURE_ISOLATION: i32 = 905;
pub const CUDA_ERROR_STREAM_CAPTURE_IMPLICIT: i32 = 906;
pub const CUDA_ERROR_CAPTURED_EVENT: i32 = 907;
pub const CUDA_ERROR_STREAM_CAPTURE_WRONG_THREAD: i32 = 908;
pub const CUDA_ERROR_TIMEOUT: i32 = 909;
pub const CUDA_ERROR_GRAPH_EXEC_UPDATE_FAILURE: i32 = 910;
pub const CUDA_ERROR_UNKNOWN: i32 = 999;

/// Map a CUDA Driver API `CUresult` value to a CUDA Runtime `cudaError_t`.
pub const fn cu_result_to_cuda_error(cu_res: i32) -> i32 {
    match cu_res {
        0 => CUDA_SUCCESS,
        1 => CUDA_ERROR_INVALID_VALUE,
        2 => CUDA_ERROR_MEMORY_ALLOCATION,
        3 => CUDA_ERROR_INITIALIZATION_ERROR,
        4 => CUDA_ERROR_CUDART_UNLOADING,
        5 => CUDA_ERROR_PROFILER_DISABLED,
        100 => CUDA_ERROR_NO_DEVICE,
        101 => CUDA_ERROR_INVALID_DEVICE,
        200 => CUDA_ERROR_INVALID_IMAGE,
        201 => CUDA_ERROR_INVALID_CONTEXT,
        205 => CUDA_ERROR_MAP_BUFFER_OBJECT_FAILED,
        206 => CUDA_ERROR_UNMAP_BUFFER_OBJECT_FAILED,
        207 => CUDA_ERROR_ARRAY_IS_MAPPED,
        208 => CUDA_ERROR_ALREADY_MAPPED,
        209 => CUDA_ERROR_NO_KERNEL_IMAGE_FOR_DEVICE,
        210 => CUDA_ERROR_ALREADY_ACQUIRED,
        211 => CUDA_ERROR_NOT_MAPPED,
        300 => CUDA_ERROR_INVALID_SOURCE,
        301 => CUDA_ERROR_FILE_NOT_FOUND,
        302 => CUDA_ERROR_SHARED_OBJECT_SYMBOL_NOT_FOUND,
        303 => CUDA_ERROR_SHARED_OBJECT_INIT_FAILED,
        304 => CUDA_ERROR_OPERATING_SYSTEM,
        400 => CUDA_ERROR_INVALID_RESOURCE_HANDLE,
        401 => CUDA_ERROR_ILLEGAL_STATE,
        500 => CUDA_ERROR_NOT_FOUND,
        600 => CUDA_ERROR_NOT_READY,
        700 => CUDA_ERROR_ILLEGAL_ADDRESS,
        701 => CUDA_ERROR_LAUNCH_OUT_OF_RESOURCES,
        702 => CUDA_ERROR_LAUNCH_TIMEOUT,
        704 => CUDA_ERROR_PEER_ACCESS_ALREADY_ENABLED,
        705 => CUDA_ERROR_PEER_ACCESS_NOT_ENABLED,
        708 => CUDA_ERROR_DEVICE_ALREADY_IN_USE,
        710 => CUDA_ERROR_ASSERT,
        711 => CUDA_ERROR_TOO_MANY_PEERS,
        712 => CUDA_ERROR_HOST_MEMORY_ALREADY_REGISTERED,
        713 => CUDA_ERROR_HOST_MEMORY_NOT_REGISTERED,
        714 => CUDA_ERROR_HARDWARE_STACK_ERROR,
        715 => CUDA_ERROR_ILLEGAL_INSTRUCTION,
        716 => CUDA_ERROR_MISALIGNED_ADDRESS,
        717 => CUDA_ERROR_INVALID_ADDRESS_SPACE,
        718 => CUDA_ERROR_INVALID_PC,
        719 => CUDA_ERROR_LAUNCH_FAILURE,
        800 => CUDA_ERROR_NOT_PERMITTED,
        801 => CUDA_ERROR_NOT_SUPPORTED,
        802 => CUDA_ERROR_SYSTEM_NOT_READY,
        803 => CUDA_ERROR_SYSTEM_DRIVER_MISMATCH,
        900 => CUDA_ERROR_STREAM_CAPTURE_UNSUPPORTED,
        901 => CUDA_ERROR_STREAM_CAPTURE_INVALIDATED,
        902 => CUDA_ERROR_STREAM_CAPTURE_MERGE,
        903 => CUDA_ERROR_STREAM_CAPTURE_UNMATCHED,
        904 => CUDA_ERROR_STREAM_CAPTURE_UNJOINED,
        905 => CUDA_ERROR_STREAM_CAPTURE_ISOLATION,
        906 => CUDA_ERROR_STREAM_CAPTURE_IMPLICIT,
        907 => CUDA_ERROR_CAPTURED_EVENT,
        908 => CUDA_ERROR_STREAM_CAPTURE_WRONG_THREAD,
        909 => CUDA_ERROR_TIMEOUT,
        910 => CUDA_ERROR_GRAPH_EXEC_UPDATE_FAILURE,
        999 => CUDA_ERROR_UNKNOWN,
        _ => CUDA_ERROR_UNKNOWN,
    }
}

/// Null-terminated static C-string for `cudaGetErrorName`.
pub const fn error_name_cstr(err: i32) -> &'static [u8] {
    match err {
        CUDA_SUCCESS => b"cudaSuccess\0",
        CUDA_ERROR_INVALID_VALUE => b"cudaErrorInvalidValue\0",
        CUDA_ERROR_MEMORY_ALLOCATION => b"cudaErrorMemoryAllocation\0",
        CUDA_ERROR_INITIALIZATION_ERROR => b"cudaErrorInitializationError\0",
        CUDA_ERROR_CUDART_UNLOADING => b"cudaErrorCudartUnloading\0",
        CUDA_ERROR_PROFILER_DISABLED => b"cudaErrorProfilerDisabled\0",
        CUDA_ERROR_INVALID_CONFIGURATION => b"cudaErrorInvalidConfiguration\0",
        CUDA_ERROR_INVALID_PITCH_VALUE => b"cudaErrorInvalidPitchValue\0",
        CUDA_ERROR_INVALID_SYMBOL => b"cudaErrorInvalidSymbol\0",
        CUDA_ERROR_INVALID_HOST_POINTER => b"cudaErrorInvalidHostPointer\0",
        CUDA_ERROR_INVALID_DEVICE_POINTER => b"cudaErrorInvalidDevicePointer\0",
        CUDA_ERROR_INVALID_TEXTURE => b"cudaErrorInvalidTexture\0",
        CUDA_ERROR_INVALID_CHANNEL_DESCRIPTOR => b"cudaErrorInvalidChannelDescriptor\0",
        CUDA_ERROR_INVALID_MEMCPY_DIRECTION => b"cudaErrorInvalidMemcpyDirection\0",
        CUDA_ERROR_INSUFFICIENT_DRIVER => b"cudaErrorInsufficientDriver\0",
        CUDA_ERROR_SET_ON_ACTIVE_PROCESS => b"cudaErrorSetOnActiveProcess\0",
        CUDA_ERROR_INVALID_SURFACE => b"cudaErrorInvalidSurface\0",
        CUDA_ERROR_NO_DEVICE => b"cudaErrorNoDevice\0",
        CUDA_ERROR_INVALID_DEVICE => b"cudaErrorInvalidDevice\0",
        CUDA_ERROR_INVALID_IMAGE => b"cudaErrorInvalidKernelImage\0",
        CUDA_ERROR_INVALID_CONTEXT => b"cudaErrorInvalidContext\0",
        CUDA_ERROR_MAP_BUFFER_OBJECT_FAILED => b"cudaErrorMapBufferObjectFailed\0",
        CUDA_ERROR_UNMAP_BUFFER_OBJECT_FAILED => b"cudaErrorUnmapBufferObjectFailed\0",
        CUDA_ERROR_ARRAY_IS_MAPPED => b"cudaErrorArrayIsMapped\0",
        CUDA_ERROR_ALREADY_MAPPED => b"cudaErrorAlreadyMapped\0",
        CUDA_ERROR_NO_KERNEL_IMAGE_FOR_DEVICE => b"cudaErrorNoKernelImageForDevice\0",
        CUDA_ERROR_ALREADY_ACQUIRED => b"cudaErrorAlreadyAcquired\0",
        CUDA_ERROR_NOT_MAPPED => b"cudaErrorNotMapped\0",
        CUDA_ERROR_INVALID_SOURCE => b"cudaErrorInvalidSource\0",
        CUDA_ERROR_FILE_NOT_FOUND => b"cudaErrorFileNotFound\0",
        CUDA_ERROR_SHARED_OBJECT_SYMBOL_NOT_FOUND => b"cudaErrorSharedObjectSymbolNotFound\0",
        CUDA_ERROR_SHARED_OBJECT_INIT_FAILED => b"cudaErrorSharedObjectInitFailed\0",
        CUDA_ERROR_OPERATING_SYSTEM => b"cudaErrorOperatingSystem\0",
        CUDA_ERROR_INVALID_RESOURCE_HANDLE => b"cudaErrorInvalidResourceHandle\0",
        CUDA_ERROR_ILLEGAL_STATE => b"cudaErrorIllegalState\0",
        CUDA_ERROR_NOT_FOUND => b"cudaErrorSymbolNotFound\0",
        CUDA_ERROR_NOT_READY => b"cudaErrorNotReady\0",
        CUDA_ERROR_ILLEGAL_ADDRESS => b"cudaErrorIllegalAddress\0",
        CUDA_ERROR_LAUNCH_OUT_OF_RESOURCES => b"cudaErrorLaunchOutOfResources\0",
        CUDA_ERROR_LAUNCH_TIMEOUT => b"cudaErrorLaunchTimeout\0",
        CUDA_ERROR_PEER_ACCESS_ALREADY_ENABLED => b"cudaErrorPeerAccessAlreadyEnabled\0",
        CUDA_ERROR_PEER_ACCESS_NOT_ENABLED => b"cudaErrorPeerAccessNotEnabled\0",
        CUDA_ERROR_DEVICE_ALREADY_IN_USE => b"cudaErrorDeviceAlreadyInUse\0",
        CUDA_ERROR_ASSERT => b"cudaErrorAssert\0",
        CUDA_ERROR_TOO_MANY_PEERS => b"cudaErrorTooManyPeers\0",
        CUDA_ERROR_HOST_MEMORY_ALREADY_REGISTERED => b"cudaErrorHostMemoryAlreadyRegistered\0",
        CUDA_ERROR_HOST_MEMORY_NOT_REGISTERED => b"cudaErrorHostMemoryNotRegistered\0",
        CUDA_ERROR_HARDWARE_STACK_ERROR => b"cudaErrorHardwareStackError\0",
        CUDA_ERROR_ILLEGAL_INSTRUCTION => b"cudaErrorIllegalInstruction\0",
        CUDA_ERROR_MISALIGNED_ADDRESS => b"cudaErrorMisalignedAddress\0",
        CUDA_ERROR_INVALID_ADDRESS_SPACE => b"cudaErrorInvalidAddressSpace\0",
        CUDA_ERROR_INVALID_PC => b"cudaErrorInvalidPc\0",
        CUDA_ERROR_LAUNCH_FAILURE => b"cudaErrorLaunchFailure\0",
        CUDA_ERROR_NOT_PERMITTED => b"cudaErrorNotPermitted\0",
        CUDA_ERROR_NOT_SUPPORTED => b"cudaErrorNotSupported\0",
        CUDA_ERROR_SYSTEM_NOT_READY => b"cudaErrorSystemNotReady\0",
        CUDA_ERROR_SYSTEM_DRIVER_MISMATCH => b"cudaErrorSystemDriverMismatch\0",
        CUDA_ERROR_STREAM_CAPTURE_UNSUPPORTED => b"cudaErrorStreamCaptureUnsupported\0",
        CUDA_ERROR_STREAM_CAPTURE_INVALIDATED => b"cudaErrorStreamCaptureInvalidated\0",
        CUDA_ERROR_STREAM_CAPTURE_MERGE => b"cudaErrorStreamCaptureMerge\0",
        CUDA_ERROR_STREAM_CAPTURE_UNMATCHED => b"cudaErrorStreamCaptureUnmatched\0",
        CUDA_ERROR_STREAM_CAPTURE_UNJOINED => b"cudaErrorStreamCaptureUnjoined\0",
        CUDA_ERROR_STREAM_CAPTURE_ISOLATION => b"cudaErrorStreamCaptureIsolation\0",
        CUDA_ERROR_STREAM_CAPTURE_IMPLICIT => b"cudaErrorStreamCaptureImplicit\0",
        CUDA_ERROR_CAPTURED_EVENT => b"cudaErrorCapturedEvent\0",
        CUDA_ERROR_STREAM_CAPTURE_WRONG_THREAD => b"cudaErrorStreamCaptureWrongThread\0",
        CUDA_ERROR_TIMEOUT => b"cudaErrorTimeout\0",
        CUDA_ERROR_GRAPH_EXEC_UPDATE_FAILURE => b"cudaErrorGraphExecUpdateFailure\0",
        CUDA_ERROR_UNKNOWN => b"cudaErrorUnknown\0",
        _ => b"cudaErrorUnknown\0",
    }
}

/// Null-terminated static C-string for `cudaGetErrorString`.
pub const fn error_string_cstr(err: i32) -> &'static [u8] {
    match err {
        CUDA_SUCCESS => b"no error\0",
        CUDA_ERROR_INVALID_VALUE => b"invalid argument\0",
        CUDA_ERROR_MEMORY_ALLOCATION => b"out of memory\0",
        CUDA_ERROR_INITIALIZATION_ERROR => b"initialization error\0",
        CUDA_ERROR_CUDART_UNLOADING => b"driver shutting down\0",
        CUDA_ERROR_PROFILER_DISABLED => b"profiler disabled while using external profiling tool\0",
        CUDA_ERROR_INVALID_CONFIGURATION => b"invalid configuration argument\0",
        CUDA_ERROR_INVALID_PITCH_VALUE => b"invalid pitch argument\0",
        CUDA_ERROR_INVALID_SYMBOL => b"invalid device symbol\0",
        CUDA_ERROR_INVALID_HOST_POINTER => b"invalid host pointer\0",
        CUDA_ERROR_INVALID_DEVICE_POINTER => b"invalid device pointer\0",
        CUDA_ERROR_INVALID_TEXTURE => b"invalid texture reference\0",
        CUDA_ERROR_INVALID_CHANNEL_DESCRIPTOR => b"invalid channel descriptor\0",
        CUDA_ERROR_INVALID_MEMCPY_DIRECTION => b"invalid copy direction for memcpy\0",
        CUDA_ERROR_INSUFFICIENT_DRIVER => b"CUDA driver version is insufficient for CUDA runtime version\0",
        CUDA_ERROR_SET_ON_ACTIVE_PROCESS => b"cannot set while device is active in this process\0",
        CUDA_ERROR_INVALID_SURFACE => b"invalid surface reference\0",
        CUDA_ERROR_NO_DEVICE => b"no CUDA-capable device is detected\0",
        CUDA_ERROR_INVALID_DEVICE => b"invalid device ordinal\0",
        CUDA_ERROR_INVALID_IMAGE => b"device kernel image is invalid\0",
        CUDA_ERROR_INVALID_CONTEXT => b"invalid device context\0",
        CUDA_ERROR_MAP_BUFFER_OBJECT_FAILED => b"mapping of buffer object failed\0",
        CUDA_ERROR_UNMAP_BUFFER_OBJECT_FAILED => b"unmapping of buffer object failed\0",
        CUDA_ERROR_ARRAY_IS_MAPPED => b"array is mapped\0",
        CUDA_ERROR_ALREADY_MAPPED => b"resource already mapped\0",
        CUDA_ERROR_NO_KERNEL_IMAGE_FOR_DEVICE => b"no kernel image is available for execution on the device\0",
        CUDA_ERROR_ALREADY_ACQUIRED => b"resource already acquired\0",
        CUDA_ERROR_NOT_MAPPED => b"resource not mapped\0",
        CUDA_ERROR_INVALID_SOURCE => b"device kernel image is invalid\0",
        CUDA_ERROR_FILE_NOT_FOUND => b"file not found\0",
        CUDA_ERROR_SHARED_OBJECT_SYMBOL_NOT_FOUND => b"shared object symbol not found\0",
        CUDA_ERROR_SHARED_OBJECT_INIT_FAILED => b"shared object initialization failed\0",
        CUDA_ERROR_OPERATING_SYSTEM => b"OS call failed or operation not supported on this OS\0",
        CUDA_ERROR_INVALID_RESOURCE_HANDLE => b"invalid resource handle\0",
        CUDA_ERROR_ILLEGAL_STATE => b"the resource is not in a valid state for this operation\0",
        CUDA_ERROR_NOT_FOUND => b"named symbol not found\0",
        CUDA_ERROR_NOT_READY => b"device not ready\0",
        CUDA_ERROR_ILLEGAL_ADDRESS => b"an illegal memory access was encountered\0",
        CUDA_ERROR_LAUNCH_OUT_OF_RESOURCES => b"too many resources requested for launch\0",
        CUDA_ERROR_LAUNCH_TIMEOUT => b"the launch timed out and was terminated\0",
        CUDA_ERROR_PEER_ACCESS_ALREADY_ENABLED => b"peer access is already enabled\0",
        CUDA_ERROR_PEER_ACCESS_NOT_ENABLED => b"peer access has not been enabled\0",
        CUDA_ERROR_DEVICE_ALREADY_IN_USE => b"exclusive-thread device already in use by another thread\0",
        CUDA_ERROR_ASSERT => b"device-side assert triggered\0",
        CUDA_ERROR_TOO_MANY_PEERS => b"peer mapping resources exhausted\0",
        CUDA_ERROR_HOST_MEMORY_ALREADY_REGISTERED => b"part or all of the requested memory range is already mapped\0",
        CUDA_ERROR_HOST_MEMORY_NOT_REGISTERED => b"pointer does not correspond to a registered memory region\0",
        CUDA_ERROR_HARDWARE_STACK_ERROR => b"hardware stack error\0",
        CUDA_ERROR_ILLEGAL_INSTRUCTION => b"an illegal instruction was encountered\0",
        CUDA_ERROR_MISALIGNED_ADDRESS => b"misaligned address\0",
        CUDA_ERROR_INVALID_ADDRESS_SPACE => b"operation not supported on global/shared address space\0",
        CUDA_ERROR_INVALID_PC => b"the device encountered a load or store instruction on an invalid memory address\0",
        CUDA_ERROR_LAUNCH_FAILURE => b"unspecified launch failure\0",
        CUDA_ERROR_NOT_PERMITTED => b"operation not permitted\0",
        CUDA_ERROR_NOT_SUPPORTED => b"operation not supported\0",
        CUDA_ERROR_SYSTEM_NOT_READY => b"system not yet initialized\0",
        CUDA_ERROR_SYSTEM_DRIVER_MISMATCH => b"system has unsupported display driver / cuda driver combination\0",
        CUDA_ERROR_STREAM_CAPTURE_UNSUPPORTED => b"operation not permitted when stream is capturing\0",
        CUDA_ERROR_STREAM_CAPTURE_INVALIDATED => b"operation failed due to a previous error during capture\0",
        CUDA_ERROR_STREAM_CAPTURE_MERGE => b"operation would result in a merge of separate capture sequences\0",
        CUDA_ERROR_STREAM_CAPTURE_UNMATCHED => b"capture was not ended in the same stream as it began\0",
        CUDA_ERROR_STREAM_CAPTURE_UNJOINED => b"capturing stream has unjoined work\0",
        CUDA_ERROR_STREAM_CAPTURE_ISOLATION => b"dependency created on uncaptured work in another stream\0",
        CUDA_ERROR_STREAM_CAPTURE_IMPLICIT => b"operation would make the legacy stream depend on a capturing blocking stream\0",
        CUDA_ERROR_CAPTURED_EVENT => b"operation not permitted on an event last recorded in a capturing stream\0",
        CUDA_ERROR_STREAM_CAPTURE_WRONG_THREAD => b"attempt to terminate a stream capture in a thread other than the one that started it\0",
        CUDA_ERROR_TIMEOUT => b"wait operation timed out\0",
        CUDA_ERROR_GRAPH_EXEC_UPDATE_FAILURE => b"the graph update was not performed because it included changes which violated constraints\0",
        CUDA_ERROR_UNKNOWN => b"unknown error\0",
        _ => b"unrecognized error code\0",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cu_result_mapping_covers_known_and_unknown() {
        assert_eq!(cu_result_to_cuda_error(0), CUDA_SUCCESS);
        assert_eq!(cu_result_to_cuda_error(1), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(cu_result_to_cuda_error(2), CUDA_ERROR_MEMORY_ALLOCATION);
        assert_eq!(cu_result_to_cuda_error(100), CUDA_ERROR_NO_DEVICE);
        assert_eq!(cu_result_to_cuda_error(209), CUDA_ERROR_NO_KERNEL_IMAGE_FOR_DEVICE);
        assert_eq!(cu_result_to_cuda_error(700), CUDA_ERROR_ILLEGAL_ADDRESS);
        assert_eq!(cu_result_to_cuda_error(801), CUDA_ERROR_NOT_SUPPORTED);
        assert_eq!(cu_result_to_cuda_error(900), CUDA_ERROR_STREAM_CAPTURE_UNSUPPORTED);
        assert_eq!(cu_result_to_cuda_error(999), CUDA_ERROR_UNKNOWN);
        assert_eq!(cu_result_to_cuda_error(-42), CUDA_ERROR_UNKNOWN);
        assert_eq!(cu_result_to_cuda_error(12345), CUDA_ERROR_UNKNOWN);
    }

    #[test]
    fn error_strings_and_names_are_null_terminated() {
        let codes = [
            CUDA_SUCCESS,
            CUDA_ERROR_INVALID_VALUE,
            CUDA_ERROR_MEMORY_ALLOCATION,
            CUDA_ERROR_INVALID_CONFIGURATION,
            CUDA_ERROR_INVALID_MEMCPY_DIRECTION,
            CUDA_ERROR_NO_DEVICE,
            CUDA_ERROR_INVALID_DEVICE,
            CUDA_ERROR_NOT_READY,
            CUDA_ERROR_LAUNCH_OUT_OF_RESOURCES,
            CUDA_ERROR_LAUNCH_FAILURE,
            CUDA_ERROR_NOT_SUPPORTED,
            CUDA_ERROR_STREAM_CAPTURE_UNSUPPORTED,
            CUDA_ERROR_UNKNOWN,
            7777,
        ];
        for c in codes {
            let s = error_string_cstr(c);
            let n = error_name_cstr(c);
            assert!(s.len() > 1 && *s.last().unwrap() == 0);
            assert!(n.len() > 1 && *n.last().unwrap() == 0);
        }
        assert_eq!(error_string_cstr(CUDA_SUCCESS), b"no error\0");
        assert_eq!(error_name_cstr(CUDA_SUCCESS), b"cudaSuccess\0");
        assert_eq!(error_string_cstr(CUDA_ERROR_INVALID_VALUE), b"invalid argument\0");
        assert_eq!(error_name_cstr(CUDA_ERROR_INVALID_VALUE), b"cudaErrorInvalidValue\0");
        assert_eq!(error_string_cstr(99999), b"unrecognized error code\0");
        assert_eq!(error_name_cstr(99999), b"cudaErrorUnknown\0");
    }
}
