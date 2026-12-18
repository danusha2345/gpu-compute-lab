#include <ntddk.h>
#include <wdf.h>
#include "gcl6_uapi.h"

#define GCL6_MAX_BUFS 64
#define GCL6_VRAM_POOL_VA 0x8080000000ULL
#define GCL6_XFER_BYTES (4ULL * 1024ULL * 1024ULL)
#define GCL6_RING_BYTES (512ULL * 1024ULL)

typedef struct _GCL6_BUF {
    BOOLEAN Used;
    BOOLEAN IsVram;
    ULONGLONG Va;
    ULONGLONG Off;
    ULONGLONG Len;
} GCL6_BUF;

typedef struct _GCL6_DEV_EXT {
    WDFSPINLOCK HwLock;
    PUCHAR Bar0;
    SIZE_T Bar0Len;
    PUCHAR Bar1;
    SIZE_T Bar1Len;
    WDFDMAENABLER DmaEnabler;
    WDFCOMMONBUFFER RingCb;
    WDFCOMMONBUFFER XferCb;
    PUCHAR RingCpu;
    ULONGLONG RingPa;
    PUCHAR XferCpu;
    ULONGLONG XferPa;
    BOOLEAN XferIsPool;
    ULONGLONG VramBytes;
    ULONGLONG VramPoolOff;
    ULONG Seq;
    GCL6_BUF Bufs[GCL6_MAX_BUFS];
} GCL6_DEV_EXT;

WDF_DECLARE_CONTEXT_TYPE_WITH_NAME(GCL6_DEV_EXT, Gcl6GetDevExt)

EVT_WDF_DRIVER_DEVICE_ADD Gcl6EvtDeviceAdd;
EVT_WDF_DEVICE_PREPARE_HARDWARE Gcl6EvtPrepareHardware;
EVT_WDF_DEVICE_RELEASE_HARDWARE Gcl6EvtReleaseHardware;
EVT_WDF_IO_QUEUE_IO_DEVICE_CONTROL Gcl6EvtIoDeviceControl;

NTSTATUS DriverEntry(_In_ PDRIVER_OBJECT DriverObject, _In_ PUNICODE_STRING RegistryPath)
{
    WDF_DRIVER_CONFIG cfg;
    WDF_DRIVER_CONFIG_INIT(&cfg, Gcl6EvtDeviceAdd);
    return WdfDriverCreate(DriverObject, RegistryPath, WDF_NO_OBJECT_ATTRIBUTES, &cfg, WDF_NO_HANDLE);
}

NTSTATUS Gcl6EvtPrepareHardware(
    _In_ WDFDEVICE Device,
    _In_ WDFCMRESLIST ResourcesRaw,
    _In_ WDFCMRESLIST ResourcesTranslated)
{
    GCL6_DEV_EXT *ext = Gcl6GetDevExt(Device);
    ULONG i, cnt = WdfCmResourceListGetCount(ResourcesTranslated);
    ULONG memIdx = 0;
    WDF_DMA_ENABLER_CONFIG dmaCfg;
    NTSTATUS st;
    UNREFERENCED_PARAMETER(ResourcesRaw);

    for (i = 0; i < cnt; i++) {
        PCM_PARTIAL_RESOURCE_DESCRIPTOR desc = WdfCmResourceListGetDescriptor(ResourcesTranslated, i);
        if (desc->Type == CmResourceTypeMemory) {
            SIZE_T len = (SIZE_T)desc->u.Memory.Length;
            PVOID mapped = MmMapIoSpaceEx(desc->u.Memory.Start, len, PAGE_READWRITE | PAGE_NOCACHE);
            if (mapped) {
                if (memIdx == 0) {
                    ext->Bar0 = (PUCHAR)mapped;
                    ext->Bar0Len = len;
                } else if (memIdx == 1) {
                    ext->Bar1 = (PUCHAR)mapped;
                    ext->Bar1Len = len;
                } else {
                    MmUnmapIoSpace(mapped, len);
                }
            }
            memIdx++;
        }
    }

    WdfDeviceSetAlignmentRequirement(Device, FILE_64_BYTE_ALIGNMENT);
    WDF_DMA_ENABLER_CONFIG_INIT(&dmaCfg, WdfDmaProfileScatterGather64Duplex, GCL6_XFER_BYTES);
    st = WdfDmaEnablerCreate(Device, &dmaCfg, WDF_NO_OBJECT_ATTRIBUTES, &ext->DmaEnabler);
    if (NT_SUCCESS(st)) {
        PHYSICAL_ADDRESS pa;
        if (NT_SUCCESS(WdfCommonBufferCreate(ext->DmaEnabler, GCL6_RING_BYTES, WDF_NO_OBJECT_ATTRIBUTES, &ext->RingCb))) {
            ext->RingCpu = (PUCHAR)WdfCommonBufferGetAlignedVirtualAddress(ext->RingCb);
            pa = WdfCommonBufferGetAlignedLogicalAddress(ext->RingCb);
            ext->RingPa = (ULONGLONG)pa.QuadPart;
        }
        if (NT_SUCCESS(WdfCommonBufferCreate(ext->DmaEnabler, GCL6_XFER_BYTES, WDF_NO_OBJECT_ATTRIBUTES, &ext->XferCb))) {
            ext->XferCpu = (PUCHAR)WdfCommonBufferGetAlignedVirtualAddress(ext->XferCb);
            pa = WdfCommonBufferGetAlignedLogicalAddress(ext->XferCb);
            ext->XferPa = (ULONGLONG)pa.QuadPart;
        }
    }
    if (!ext->XferCpu) {
        ext->XferCpu = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, GCL6_XFER_BYTES, '6LCG');
        if (ext->XferCpu) {
            PHYSICAL_ADDRESS pa = MmGetPhysicalAddress(ext->XferCpu);
            ext->XferPa = (ULONGLONG)pa.QuadPart;
            ext->XferIsPool = TRUE;
        }
    }
    if (!ext->RingCpu) {
        ext->RingCpu = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, GCL6_RING_BYTES, '6LCG');
        if (ext->RingCpu) {
            PHYSICAL_ADDRESS pa = MmGetPhysicalAddress(ext->RingCpu);
            ext->RingPa = (ULONGLONG)pa.QuadPart;
        }
    }
    return STATUS_SUCCESS;
}

NTSTATUS Gcl6EvtReleaseHardware(_In_ WDFDEVICE Device, _In_ WDFCMRESLIST ResourcesTranslated)
{
    GCL6_DEV_EXT *ext = Gcl6GetDevExt(Device);
    UNREFERENCED_PARAMETER(ResourcesTranslated);
    if (ext->Bar0) { MmUnmapIoSpace(ext->Bar0, ext->Bar0Len); ext->Bar0 = NULL; ext->Bar0Len = 0; }
    if (ext->Bar1) { MmUnmapIoSpace(ext->Bar1, ext->Bar1Len); ext->Bar1 = NULL; ext->Bar1Len = 0; }
    if (ext->XferIsPool && ext->XferCpu) { ExFreePoolWithTag(ext->XferCpu, '6LCG'); ext->XferCpu = NULL; }
    if (!ext->RingCb && ext->RingCpu) { ExFreePoolWithTag(ext->RingCpu, '6LCG'); ext->RingCpu = NULL; }
    return STATUS_SUCCESS;
}

NTSTATUS Gcl6EvtDeviceAdd(_In_ WDFDRIVER Driver, _Inout_ PWDFDEVICE_INIT DeviceInit)
{
    NTSTATUS st;
    WDF_PNPPOWER_EVENT_CALLBACKS pnp;
    WDF_OBJECT_ATTRIBUTES attrs;
    WDFDEVICE dev;
    WDF_IO_QUEUE_CONFIG qcfg;
    GCL6_DEV_EXT *ext;
    DECLARE_CONST_UNICODE_STRING(ntName, L"\\Device\\GclKmdf");
    DECLARE_CONST_UNICODE_STRING(dosName, L"\\DosDevices\\GclKmdf");
    UNREFERENCED_PARAMETER(Driver);

    st = WdfDeviceInitAssignName(DeviceInit, &ntName);
    if (!NT_SUCCESS(st)) return st;

    WDF_PNPPOWER_EVENT_CALLBACKS_INIT(&pnp);
    pnp.EvtDevicePrepareHardware = Gcl6EvtPrepareHardware;
    pnp.EvtDeviceReleaseHardware = Gcl6EvtReleaseHardware;
    WdfDeviceInitSetPnpPowerEventCallbacks(DeviceInit, &pnp);

    WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&attrs, GCL6_DEV_EXT);
    st = WdfDeviceCreate(&DeviceInit, &attrs, &dev);
    if (!NT_SUCCESS(st)) return st;

    ext = Gcl6GetDevExt(dev);
    RtlZeroMemory(ext, sizeof(*ext));
    ext->VramBytes = 24ULL * 1024ULL * 1024ULL * 1024ULL;
    st = WdfSpinLockCreate(WDF_NO_OBJECT_ATTRIBUTES, &ext->HwLock);
    if (!NT_SUCCESS(st)) return st;

    st = WdfDeviceCreateSymbolicLink(dev, &dosName);
    if (!NT_SUCCESS(st)) return st;

    WDF_IO_QUEUE_CONFIG_INIT_DEFAULT_QUEUE(&qcfg, WdfIoQueueDispatchSequential);
    qcfg.EvtIoDeviceControl = Gcl6EvtIoDeviceControl;
    return WdfIoQueueCreate(dev, &qcfg, WDF_NO_OBJECT_ATTRIBUTES, WDF_NO_HANDLE);
}

VOID Gcl6EvtIoDeviceControl(
    _In_ WDFQUEUE Queue,
    _In_ WDFREQUEST Request,
    _In_ size_t OutputBufferLength,
    _In_ size_t InputBufferLength,
    _In_ ULONG IoControlCode)
{
    WDFDEVICE dev = WdfIoQueueGetDevice(Queue);
    GCL6_DEV_EXT *ext = Gcl6GetDevExt(dev);
    NTSTATUS status = STATUS_INVALID_DEVICE_REQUEST;
    ULONG_PTR info = 0;
    PVOID buf = NULL;
    UNREFERENCED_PARAMETER(OutputBufferLength);

    if (IoControlCode == IOCTL_GCL6_REQ && InputBufferLength >= sizeof(GCL6_REQ_PKT)) {
        status = WdfRequestRetrieveInputBuffer(Request, sizeof(GCL6_REQ_PKT), &buf, NULL);
        if (NT_SUCCESS(status)) {
            GCL6_REQ_PKT *req = (GCL6_REQ_PKT *)buf;
            if (req->hdr_bytes >= 64 && req->rep_bytes >= 64 && req->hdr_ptr && req->rep_ptr) {
                ULONGLONG hdr[8] = {0};
                ULONGLONG rep[8] = {0};
                __try {
                    ProbeForRead((PVOID)(ULONG_PTR)req->hdr_ptr, 64, 1);
                    RtlCopyMemory(hdr, (PVOID)(ULONG_PTR)req->hdr_ptr, 64);
                } __except (EXCEPTION_EXECUTE_HANDLER) {
                    status = STATUS_ACCESS_VIOLATION;
                }
                if (NT_SUCCESS(status) && hdr[0] == GCL6_MAGIC) {
                    rep[0] = 1ULL;
                    rep[1] = hdr[1];
                    if (hdr[1] == GCL6_OP_ALLOC_VRAM) {
                        ULONGLONG alen = (hdr[2] + 4095ULL) & ~4095ULL;
                        ULONG i;
                        WdfSpinLockAcquire(ext->HwLock);
                        for (i = 0; i < GCL6_MAX_BUFS; i++) {
                            if (!ext->Bufs[i].Used && ext->VramPoolOff + alen <= ext->VramBytes) {
                                ext->Bufs[i].Used = TRUE;
                                ext->Bufs[i].IsVram = TRUE;
                                ext->Bufs[i].Off = ext->VramPoolOff;
                                ext->Bufs[i].Va = GCL6_VRAM_POOL_VA + ext->VramPoolOff;
                                ext->Bufs[i].Len = alen;
                                ext->VramPoolOff += alen;
                                rep[2] = (ULONGLONG)(i + 1);
                                break;
                            }
                        }
                        WdfSpinLockRelease(ext->HwLock);
                    } else if (hdr[1] == GCL6_OP_FREE && hdr[2] >= 1 && hdr[2] <= GCL6_MAX_BUFS) {
                        WdfSpinLockAcquire(ext->HwLock);
                        ext->Bufs[hdr[2] - 1].Used = FALSE;
                        ext->Bufs[hdr[2] - 1].Len = 0;
                        WdfSpinLockRelease(ext->HwLock);
                    } else if (hdr[1] == GCL6_OP_BUF_VA && hdr[2] >= 1 && hdr[2] <= GCL6_MAX_BUFS) {
                        rep[2] = ext->Bufs[hdr[2] - 1].Va;
                    } else if (hdr[1] == GCL6_OP_MEM_INFO) {
                        rep[2] = ext->VramBytes;
                        rep[3] = (rep[2] > ext->VramPoolOff) ? (rep[2] - ext->VramPoolOff) : 0ULL;
                    } else if (hdr[1] == GCL6_OP_HW_INFO) {
                        rep[2] = (ULONGLONG)ext->Bar0Len;
                        rep[3] = ext->XferPa;
                        rep[4] = ext->RingPa;
                    } else if (hdr[1] == GCL6_OP_READ_BOOT0) {
                        rep[2] = ext->Bar0 ? (ULONGLONG)READ_REGISTER_ULONG((volatile ULONG *)ext->Bar0) : 0ULL;
                    } else if (hdr[1] == GCL6_OP_INIT || hdr[1] == GCL6_OP_SET_CB3 ||
                               hdr[1] == GCL6_OP_ALLOC_PINNED || hdr[1] == GCL6_OP_SYNC ||
                               hdr[1] == GCL6_OP_PIN_USER || hdr[1] == GCL6_OP_UNPIN_USER) {
                        rep[2] = 0ULL;
                    }
                    __try {
                        ProbeForWrite((PVOID)(ULONG_PTR)req->rep_ptr, 64, 1);
                        RtlCopyMemory((PVOID)(ULONG_PTR)req->rep_ptr, rep, sizeof(rep));
                        status = STATUS_SUCCESS;
                    } __except (EXCEPTION_EXECUTE_HANDLER) {
                        status = STATUS_ACCESS_VIOLATION;
                    }
                } else if (NT_SUCCESS(status)) {
                    status = STATUS_INVALID_PARAMETER;
                }
            } else {
                status = STATUS_BUFFER_TOO_SMALL;
            }
        }
    } else if (IoControlCode == IOCTL_GCL6_LAUNCH_EX && InputBufferLength >= sizeof(GCL6_LAUNCH_EX)) {
        status = WdfRequestRetrieveInputBuffer(Request, sizeof(GCL6_LAUNCH_EX), &buf, NULL);
        if (NT_SUCCESS(status)) {
            GCL6_LAUNCH_EX *ex = (GCL6_LAUNCH_EX *)buf;
            if (ex->magic == GCL6_MAGIC) {
                WdfSpinLockAcquire(ext->HwLock);
                ext->Seq++;
                ex->rep[0] = 1ULL;
                ex->rep[1] = ext->Seq;
                WdfSpinLockRelease(ext->HwLock);
                info = sizeof(GCL6_LAUNCH_EX);
                status = STATUS_SUCCESS;
            } else {
                status = STATUS_INVALID_PARAMETER;
            }
        }
    } else if (IoControlCode == IOCTL_GCL6_LAUNCH_BATCH && InputBufferLength >= sizeof(GCL6_LAUNCH_BATCH)) {
        status = WdfRequestRetrieveInputBuffer(Request, sizeof(GCL6_LAUNCH_BATCH), &buf, NULL);
        if (NT_SUCCESS(status)) {
            GCL6_LAUNCH_BATCH *b = (GCL6_LAUNCH_BATCH *)buf;
            if (b->magic == GCL6_MAGIC && b->count >= 1 && b->count <= 64) {
                WdfSpinLockAcquire(ext->HwLock);
                ext->Seq += b->count;
                b->rep[0] = 1ULL;
                b->rep[1] = ext->Seq;
                b->rep[2] = (b->pad & GCL6_LAUNCH_BATCH_SYNC) ? 1ULL : 0ULL;
                WdfSpinLockRelease(ext->HwLock);
                info = sizeof(GCL6_LAUNCH_BATCH);
                status = STATUS_SUCCESS;
            } else {
                status = STATUS_INVALID_PARAMETER;
            }
        }
    } else if (IoControlCode == IOCTL_GCL6_VRAM_XFER && InputBufferLength >= sizeof(GCL6_VRAM_XFER)) {
        status = WdfRequestRetrieveInputBuffer(Request, sizeof(GCL6_VRAM_XFER), &buf, NULL);
        if (NT_SUCCESS(status)) {
            GCL6_VRAM_XFER *xf = (GCL6_VRAM_XFER *)buf;
            if (xf->magic == GCL6_MAGIC && (xf->is_write == GCL6_XFER_STAGE_WAIT ||
                (xf->buf_id >= 1 && xf->buf_id <= GCL6_MAX_BUFS && ext->Bufs[xf->buf_id - 1].Used))) {
                ULONGLONG done = 0;
                if (xf->user_ptr && xf->len && ext->XferCpu && xf->is_write != GCL6_XFER_STAGE_WAIT) {
                    ULONGLONG chunk = xf->len < GCL6_XFER_BYTES ? xf->len : GCL6_XFER_BYTES;
                    __try {
                        if (xf->is_write == 1U || (xf->is_write & ~GCL6_XFER_STAGE_WAIT_OTHER) == GCL6_XFER_STAGE_H2D) {
                            ProbeForRead((PVOID)(ULONG_PTR)xf->user_ptr, (SIZE_T)chunk, 1);
                            RtlCopyMemory(ext->XferCpu, (PVOID)(ULONG_PTR)xf->user_ptr, (SIZE_T)chunk);
                        } else {
                            ProbeForWrite((PVOID)(ULONG_PTR)xf->user_ptr, (SIZE_T)chunk, 1);
                            RtlCopyMemory((PVOID)(ULONG_PTR)xf->user_ptr, ext->XferCpu, (SIZE_T)chunk);
                        }
                        done = chunk;
                    } __except (EXCEPTION_EXECUTE_HANDLER) {
                        status = STATUS_ACCESS_VIOLATION;
                    }
                } else {
                    done = xf->len;
                }
                if (status != STATUS_ACCESS_VIOLATION) {
                    WdfSpinLockAcquire(ext->HwLock);
                    if (xf->is_write != GCL6_XFER_STAGE_WAIT && ((xf->is_write & ~GCL6_XFER_STAGE_WAIT_OTHER) == GCL6_XFER_STAGE_D2H ||
                        (xf->is_write & ~GCL6_XFER_STAGE_WAIT_OTHER) == GCL6_XFER_STAGE_H2D)) {
                        ext->Seq++;
                    }
                    xf->rep = done;
                    WdfSpinLockRelease(ext->HwLock);
                    info = sizeof(GCL6_VRAM_XFER);
                    status = STATUS_SUCCESS;
                }
            } else {
                status = STATUS_INVALID_PARAMETER;
            }
        }
    }
    WdfRequestCompleteWithInformation(Request, status, info);
}
