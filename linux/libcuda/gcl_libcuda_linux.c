/*
 * Linux libcuda.so.1 wrapper around win/gcl_kmdf/gcl_nvcuda.c.
 * Provides Linux ioctl/mmap translation for GCL6 UAPI, ELF constructor/destructor
 * lifecycle (calling DllMain), and exported ABI aliases for cuIpcOpen*Handle.
 */
#include "gcl_win_compat.h"

/* Forward-declare drv_req (called in sync_dev_hw_impl before its definition in gcl_nvcuda.c) */
static int drv_req(HANDLE h, uint64_t op, uint64_t a0, uint64_t a1,
                   const void *put, uint32_t put_len, uint64_t *v2, uint64_t *v3);
static int gcl_is_stream(void *h);

#include "../../win/gcl_kmdf/gcl_nvcuda.c"

/* ---- Linux GCL6 ioctl numbers (must match linux/kmd/gcl_uapi_ioctl.h) ---- */
#define GCL6_LINUX_IOCTL_REQ          _IOWR('G', 0x01, GCL6_REQ_PKT)
#define GCL6_LINUX_IOCTL_LAUNCH_EX    _IOWR('G', 0x03, GCL6_LAUNCH_EX)
#define GCL6_LINUX_IOCTL_LAUNCH_BATCH _IOWR('G', 0x04, GCL6_LAUNCH_BATCH)
#define GCL6_LINUX_IOCTL_VRAM_XFER    _IOWR('G', 0x05, GCL6_VRAM_XFER)
#define GCL6_LINUX_IOCTL_LAUNCH_FAST  _IOWR('G', 0x06, GCL6_LAUNCH_EX)
#define GCL6_LINUX_IOCTL_MAP_DOORBELL _IOWR('G', 0x07, GCL6_UM_DOORBELL)

static BOOL gcl_linux_map_doorbell_regions(gcl_win_handle_t *h, GCL6_UM_DOORBELL *um) {
    /*
     * If the Linux KMD returned page offsets (< 4 GiB) rather than already-mapped
     * userspace VAs, mmap() all 7 regions via the device fd so um.*_va become
     * real userspace pointers identical to the Windows KMDF layout.
     */
    if (um->sem_va >= 0x100000000ULL) {
        return TRUE; /* Already real userspace pointers */
    }
    uint64_t *ptrs[7] = {
        &um->cb0_va,
        &um->qmd0_va,
        &um->sem_va,
        &um->ring_va,
        &um->userd_va,
        &um->doorbell_va,
        &um->push_va
    };
    size_t lens[7] = {
        um->cb_bytes   ? (size_t)um->cb_bytes   : (size_t)(64U * 8192U),
        um->qmd_bytes  ? (size_t)um->qmd_bytes  : (size_t)(64U * 4096U),
        4096U,
        4096U,
        4096U,
        4096U,
        um->push_bytes ? (size_t)um->push_bytes : (size_t)(32U * 4096U)
    };
    void *mapped[7] = { NULL, NULL, NULL, NULL, NULL, NULL, NULL };

    for (int i = 0; i < 7; i++) {
        off_t off = (off_t)(*ptrs[i]);
        void *p = mmap(NULL, lens[i], PROT_READ | PROT_WRITE, MAP_SHARED, h->u.dev.fd, off);
        if (p == MAP_FAILED) {
            int saved = errno;
            for (int j = 0; j < i; j++) {
                if (mapped[j]) munmap(mapped[j], lens[j]);
            }
            um->status = 0U;
            SetLastError(gcl_errno_to_win32(saved));
            return FALSE;
        }
        mapped[i] = p;
    }
    for (int i = 0; i < 7; i++) {
        *ptrs[i] = (uint64_t)(uintptr_t)mapped[i];
        h->u.dev.um_maps[i] = mapped[i];
        h->u.dev.um_lens[i] = lens[i];
    }
    h->u.dev.um_mapped = 1;
    return TRUE;
}

static BOOL DeviceIoControl(HANDLE hDevice, DWORD dwIoControlCode,
                            LPVOID lpInBuffer, DWORD nInBufferSize,
                            LPVOID lpOutBuffer, DWORD nOutBufferSize,
                            LPDWORD lpBytesReturned, LPOVERLAPPED lpOverlapped) {
    (void)lpOverlapped;
    if (!hDevice || hDevice == INVALID_HANDLE_VALUE) {
        SetLastError(ERROR_INVALID_HANDLE);
        return FALSE;
    }
    gcl_win_handle_t *h = (gcl_win_handle_t *)hDevice;
    if (h->kind != GCL_HK_FD || h->u.dev.fd < 0) {
        SetLastError(ERROR_INVALID_HANDLE);
        return FALSE;
    }

    unsigned long linux_cmd = 0;
    void *arg = lpInBuffer ? lpInBuffer : lpOutBuffer;
    DWORD ret_bytes = nOutBufferSize ? nOutBufferSize : nInBufferSize;

    switch (dwIoControlCode) {
        case IOCTL_GCL6_REQ:
            linux_cmd = GCL6_LINUX_IOCTL_REQ;
            break;
        case IOCTL_GCL6_LAUNCH_EX:
            linux_cmd = GCL6_LINUX_IOCTL_LAUNCH_EX;
            break;
        case IOCTL_GCL6_VRAM_XFER:
            linux_cmd = GCL6_LINUX_IOCTL_VRAM_XFER;
            break;
        case IOCTL_GCL6_MAP_DOORBELL:
            linux_cmd = GCL6_LINUX_IOCTL_MAP_DOORBELL;
            arg = lpOutBuffer;
            break;
        case IOCTL_GCL6_LAUNCH_BATCH:
            linux_cmd = GCL6_LINUX_IOCTL_LAUNCH_BATCH;
            break;
        case IOCTL_GCL6_LAUNCH_FAST:
            linux_cmd = GCL6_LINUX_IOCTL_LAUNCH_FAST;
            break;
        default:
            SetLastError(ERROR_INVALID_PARAMETER);
            return FALSE;
    }

    if (ioctl(h->u.dev.fd, linux_cmd, arg) < 0) {
        SetLastError(gcl_errno_to_win32(errno));
        return FALSE;
    }

    if (dwIoControlCode == IOCTL_GCL6_MAP_DOORBELL && lpOutBuffer && nOutBufferSize >= sizeof(GCL6_UM_DOORBELL)) {
        GCL6_UM_DOORBELL *um = (GCL6_UM_DOORBELL *)lpOutBuffer;
        if (um->magic == GCL6_MAGIC && um->status == 1U) {
            if (!gcl_linux_map_doorbell_regions(h, um)) {
                return FALSE;
            }
        }
    }

    if (lpBytesReturned) *lpBytesReturned = ret_bytes;
    SetLastError(ERROR_SUCCESS);
    return TRUE;
}

/* ---- ELF constructor / destructor (replaces Win32 DllMain) ---- */
__attribute__((constructor))
static void gcl_linux_libcuda_init(void) {
    DllMain((HINSTANCE)&gcl_linux_libcuda_init, DLL_PROCESS_ATTACH, NULL);
}

__attribute__((destructor))
static void gcl_linux_libcuda_fini(void) {
    DllMain((HINSTANCE)&gcl_linux_libcuda_init, DLL_PROCESS_DETACH, NULL);
}

/* ---- Satisfy no_std Rust core personality reference under -C panic=abort ---- */
__attribute__((visibility("hidden")))
void rust_eh_personality(void) {}

/* ---- Exported ABI aliases (replaces MSVC #pragma comment(linker, "/EXPORT:...")) ---- */
__attribute__((visibility("default"), alias("cuIpcOpenMemHandle_abi")))
CUresult cuIpcOpenMemHandle(CUdeviceptr *pdptr, GCL_CUipcHandle64 handle, unsigned int flags);

__attribute__((visibility("default"), alias("cuIpcOpenMemHandle_abi")))
CUresult cuIpcOpenMemHandle_v2(CUdeviceptr *pdptr, GCL_CUipcHandle64 handle, unsigned int flags);

__attribute__((visibility("default"), alias("cuIpcOpenEventHandle_abi")))
CUresult cuIpcOpenEventHandle(CUevent *phEvent, GCL_CUipcHandle64 handle);

/* Unversioned CUDA driver API aliases (Hashcat / legacy dlsym parity with Windows) */
__attribute__((visibility("default"), alias("cuCtxCreate_v2")))
CUresult cuCtxCreate(CUcontext *pctx, unsigned int flags, CUdevice dev);

__attribute__((visibility("default"), alias("cuCtxDestroy_v2")))
CUresult cuCtxDestroy(CUcontext ctx);

__attribute__((visibility("default"), alias("cuCtxPopCurrent_v2")))
CUresult cuCtxPopCurrent(CUcontext *pctx);

__attribute__((visibility("default"), alias("cuCtxPushCurrent_v2")))
CUresult cuCtxPushCurrent(CUcontext ctx);

__attribute__((visibility("default"), alias("cuEventDestroy_v2")))
CUresult cuEventDestroy(CUevent hEvent);

__attribute__((visibility("default"), alias("cuMemAlloc_v2")))
CUresult cuMemAlloc(CUdeviceptr *dptr, size_t bytesize);

__attribute__((visibility("default"), alias("cuMemAllocHost_v2")))
CUresult cuMemAllocHost(void **pp, size_t bytesize);

__attribute__((visibility("default"), alias("cuMemcpyDtoD_v2")))
CUresult cuMemcpyDtoD(CUdeviceptr dstDevice, CUdeviceptr srcDevice, size_t ByteCount);

__attribute__((visibility("default"), alias("cuMemcpyDtoDAsync_v2")))
CUresult cuMemcpyDtoDAsync(CUdeviceptr d, CUdeviceptr s, size_t n, CUstream st);

__attribute__((visibility("default"), alias("cuMemcpyDtoH_v2")))
CUresult cuMemcpyDtoH(void *dstHost, CUdeviceptr srcDevice, size_t ByteCount);

__attribute__((visibility("default"), alias("cuMemcpyDtoHAsync_v2")))
CUresult cuMemcpyDtoHAsync(void *d, CUdeviceptr s, size_t n, CUstream st);

__attribute__((visibility("default"), alias("cuMemcpyHtoD_v2")))
CUresult cuMemcpyHtoD(CUdeviceptr dstDevice, const void *srcHost, size_t ByteCount);

__attribute__((visibility("default"), alias("cuMemcpyHtoDAsync_v2")))
CUresult cuMemcpyHtoDAsync(CUdeviceptr d, const void *s, size_t n, CUstream st);

__attribute__((visibility("default"), alias("cuMemFree_v2")))
CUresult cuMemFree(CUdeviceptr dptr);

__attribute__((visibility("default"), alias("cuMemGetInfo_v2")))
CUresult cuMemGetInfo(size_t *freeB, size_t *totalB);

__attribute__((visibility("default"), alias("cuMemsetD32_v2")))
CUresult cuMemsetD32(CUdeviceptr dstDevice, unsigned int ui, size_t N);

__attribute__((visibility("default"), alias("cuMemsetD8_v2")))
CUresult cuMemsetD8(CUdeviceptr dstDevice, unsigned char uc, size_t N);

__attribute__((visibility("default"), alias("cuStreamDestroy_v2")))
CUresult cuStreamDestroy(CUstream hStream);
