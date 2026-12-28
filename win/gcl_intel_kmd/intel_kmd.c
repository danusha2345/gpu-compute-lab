#include <ntifs.h>
#include <wdf.h>
#include <wdmguid.h>

static const GUID GCL_XE_BUS_IF_GUID = { 0x496B8280L, 0x6F25, 0x11D0, { 0xBE, 0xAF, 0x08, 0x00, 0x2B, 0xE2, 0x09, 0x2F } };
static const GUID GCL_XE_DEV_IF_GUID = { 0x8086E3C0L, 0x4743, 0x4C58, { 0x90, 0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE } };

#define GCL_XE_SLOT_COUNT 10U
#define IOCTL_GCL_XE_INFO CTL_CODE(FILE_DEVICE_UNKNOWN, 0x801, METHOD_BUFFERED, FILE_ANY_ACCESS)

typedef struct _GCL_XE_DEVICE_INFO {
    ULONG Magic;
    USHORT VendorId;
    USHORT DeviceId;
    ULONG PciBdf;
    ULONG Reserved;
    ULONGLONG Bar0Pa;
    ULONGLONG Bar0Len;
    ULONGLONG Bar2Pa;
    ULONGLONG Bar2Len;
    CHAR GucFwName[64];
} GCL_XE_DEVICE_INFO;

#define GCL_XE_INFO_MAGIC 0x47435845U

typedef struct _GCL_XE_DEV_EXT {
    ULONG DevIdx;
    BOOLEAN OwnsSlot;
    BOOLEAN HasLegacyLink;
    USHORT VendorId;
    USHORT DeviceId;
    ULONG PciBdf;
    BUS_INTERFACE_STANDARD BusIf;
    BOOLEAN HasBusIf;
    PUCHAR Bar0;
    SIZE_T Bar0Len;
    ULONGLONG Bar0Pa;
    PUCHAR Bar2;
    SIZE_T Bar2Len;
    ULONGLONG Bar2Pa;
    CHAR GucFwName[64];
} GCL_XE_DEV_EXT;

WDF_DECLARE_CONTEXT_TYPE_WITH_NAME(GCL_XE_DEV_EXT, GclXeGetDevExt)

static volatile LONG g_XeSlots[GCL_XE_SLOT_COUNT];

static ULONG GclXeClaimSlot(VOID)
{
    ULONG slot;
    for (slot = 0; slot < GCL_XE_SLOT_COUNT; ++slot) {
        if (InterlockedCompareExchange(&g_XeSlots[slot], 1, 0) == 0) break;
    }
    return slot;
}

static VOID GclXeReleaseSlot(ULONG slot)
{
    if (slot < GCL_XE_SLOT_COUNT) InterlockedExchange(&g_XeSlots[slot], 0);
}

static VOID GclXeCopyStr(_Out_writes_(outBytes) CHAR *outBuf, _In_ SIZE_T outBytes, _In_z_ const CHAR *src)
{
    SIZE_T i = 0;
    if (!outBuf || outBytes == 0) return;
    while (src && src[i] != '\0' && i + 1 < outBytes) {
        outBuf[i] = src[i];
        i++;
    }
    outBuf[i] = '\0';
}

static VOID GclXeSelectGucFirmware(USHORT deviceId, _Out_writes_(outBytes) CHAR *outBuf, SIZE_T outBytes)
{
    if (deviceId >= 0xE202U && deviceId <= 0xE223U) {
        GclXeCopyStr(outBuf, outBytes, "xe/bmg_guc_70.bin");
    } else if ((deviceId >= 0xD270U && deviceId <= 0xD29FU) || (deviceId >= 0xE380U && deviceId <= 0xE3FFU)) {
        GclXeCopyStr(outBuf, outBytes, "xe/xe3p_guc_70.bin");
    } else if (deviceId >= 0x0BD0U && deviceId <= 0x0BDFU) {
        GclXeCopyStr(outBuf, outBytes, "xe/pvc_guc_70.bin");
    } else if (deviceId >= 0x5690U && deviceId <= 0x56CFU) {
        GclXeCopyStr(outBuf, outBytes, "xe/dg2_guc_70.bin");
    } else if (deviceId >= 0xE300U && deviceId <= 0xE37FU) {
        GclXeCopyStr(outBuf, outBytes, "xe/xe3_guc_70.bin");
    } else {
        GclXeCopyStr(outBuf, outBytes, "xe/bmg_guc_70.bin");
    }
}

EVT_WDF_DRIVER_DEVICE_ADD GclXeEvtDeviceAdd;
EVT_WDF_DEVICE_PREPARE_HARDWARE GclXeEvtPrepareHardware;
EVT_WDF_DEVICE_RELEASE_HARDWARE GclXeEvtReleaseHardware;
EVT_WDF_IO_QUEUE_IO_DEVICE_CONTROL GclXeEvtIoDeviceControl;
static EVT_WDF_OBJECT_CONTEXT_DESTROY GclXeDestroyDevice;

static VOID GclXeDestroyDevice(_In_ WDFOBJECT Object)
{
    GCL_XE_DEV_EXT *ext = GclXeGetDevExt(Object);
    if (ext && ext->OwnsSlot) {
        ext->OwnsSlot = FALSE;
        GclXeReleaseSlot(ext->DevIdx);
    }
}

NTSTATUS GclXeEvtPrepareHardware(
    _In_ WDFDEVICE Device,
    _In_ WDFCMRESLIST ResourcesRaw,
    _In_ WDFCMRESLIST ResourcesTranslated)
{
    GCL_XE_DEV_EXT *ext = GclXeGetDevExt(Device);
    ULONG i, cnt = WdfCmResourceListGetCount(ResourcesTranslated);
    ULONG memIdx = 0;
    ULONG bus = 0, addr = 0, lenOut = 0;
    UNREFERENCED_PARAMETER(ResourcesRaw);

    for (i = 0; i < cnt; i++) {
        PCM_PARTIAL_RESOURCE_DESCRIPTOR desc = WdfCmResourceListGetDescriptor(ResourcesTranslated, i);
        if (desc->Type == CmResourceTypeMemory) {
            SIZE_T len = (SIZE_T)desc->u.Memory.Length;
            if (memIdx == 0) {
                SIZE_T mapLen = (len > 0x10000U) ? 0x10000U : len;
                ext->Bar0Pa = (ULONGLONG)desc->u.Memory.Start.QuadPart;
                ext->Bar0Len = len;
                if (mapLen > 0) {
                    ext->Bar0 = (PUCHAR)MmMapIoSpaceEx(desc->u.Memory.Start, mapLen, PAGE_READWRITE | PAGE_NOCACHE);
                }
            } else if (memIdx == 1) {
                SIZE_T mapLen = (len > 4096U) ? 4096U : len;
                ext->Bar2Pa = (ULONGLONG)desc->u.Memory.Start.QuadPart;
                ext->Bar2Len = len;
                if (mapLen > 0) {
                    ext->Bar2 = (PUCHAR)MmMapIoSpaceEx(desc->u.Memory.Start, mapLen, PAGE_READWRITE | PAGE_NOCACHE);
                }
            }
            memIdx++;
        }
    }

    if (NT_SUCCESS(WdfDeviceQueryProperty(Device, DevicePropertyBusNumber, sizeof(bus), &bus, &lenOut)) &&
        NT_SUCCESS(WdfDeviceQueryProperty(Device, DevicePropertyAddress, sizeof(addr), &addr, &lenOut))) {
        ULONG dev = (addr >> 16) & 0x1FU;
        ULONG fn = addr & 0x7U;
        ext->PciBdf = ((bus & 0xFFU) << 8) | (dev << 3) | fn;
    }

    if (NT_SUCCESS(WdfFdoQueryForInterface(Device, &GCL_XE_BUS_IF_GUID,
                                           (PINTERFACE)&ext->BusIf, sizeof(BUS_INTERFACE_STANDARD), 1, NULL))) {
        UINT32 id = 0;
        ext->HasBusIf = TRUE;
        if (ext->BusIf.GetBusData(ext->BusIf.Context, PCI_WHICHSPACE_CONFIG, &id, 0, sizeof(id)) == sizeof(id) &&
            id != 0U && id != 0xFFFFFFFFU) {
            ext->VendorId = (USHORT)(id & 0xFFFFU);
            ext->DeviceId = (USHORT)((id >> 16) & 0xFFFFU);
        }
    }

    GclXeSelectGucFirmware(ext->DeviceId, ext->GucFwName, sizeof(ext->GucFwName));

    if (ext->DevIdx == 0U && !ext->HasLegacyLink) {
        DECLARE_CONST_UNICODE_STRING(legacyNt, L"\\Device\\GclXeKmd0");
        DECLARE_CONST_UNICODE_STRING(legacyDos, L"\\DosDevices\\GclXeKmd");
        if (NT_SUCCESS(IoCreateSymbolicLink((PUNICODE_STRING)&legacyDos, (PUNICODE_STRING)&legacyNt))) {
            ext->HasLegacyLink = TRUE;
        }
    }

    return STATUS_SUCCESS;
}

NTSTATUS GclXeEvtReleaseHardware(_In_ WDFDEVICE Device, _In_ WDFCMRESLIST ResourcesTranslated)
{
    GCL_XE_DEV_EXT *ext = GclXeGetDevExt(Device);
    UNREFERENCED_PARAMETER(ResourcesTranslated);

    if (ext->HasBusIf && ext->BusIf.InterfaceDereference) {
        ext->BusIf.InterfaceDereference(ext->BusIf.Context);
        ext->HasBusIf = FALSE;
    }
    if (ext->HasLegacyLink) {
        DECLARE_CONST_UNICODE_STRING(legacyDos, L"\\DosDevices\\GclXeKmd");
        IoDeleteSymbolicLink((PUNICODE_STRING)&legacyDos);
        ext->HasLegacyLink = FALSE;
    }
    if (ext->Bar0) {
        SIZE_T mapLen = (ext->Bar0Len > 0x10000U) ? 0x10000U : ext->Bar0Len;
        MmUnmapIoSpace(ext->Bar0, mapLen);
        ext->Bar0 = NULL;
    }
    if (ext->Bar2) {
        SIZE_T mapLen = (ext->Bar2Len > 4096U) ? 4096U : ext->Bar2Len;
        MmUnmapIoSpace(ext->Bar2, mapLen);
        ext->Bar2 = NULL;
    }
    ext->Bar0Len = 0;
    ext->Bar2Len = 0;
    return STATUS_SUCCESS;
}

VOID GclXeEvtIoDeviceControl(
    _In_ WDFQUEUE Queue,
    _In_ WDFREQUEST Request,
    _In_ size_t OutputBufferLength,
    _In_ size_t InputBufferLength,
    _In_ ULONG IoControlCode)
{
    WDFDEVICE dev = WdfIoQueueGetDevice(Queue);
    GCL_XE_DEV_EXT *ext = GclXeGetDevExt(dev);
    NTSTATUS status = STATUS_INVALID_DEVICE_REQUEST;
    ULONG_PTR info = 0;
    UNREFERENCED_PARAMETER(InputBufferLength);

    if (IoControlCode == IOCTL_GCL_XE_INFO && OutputBufferLength >= sizeof(GCL_XE_DEVICE_INFO)) {
        GCL_XE_DEVICE_INFO *outInfo = NULL;
        status = WdfRequestRetrieveOutputBuffer(Request, sizeof(GCL_XE_DEVICE_INFO), (PVOID *)&outInfo, NULL);
        if (NT_SUCCESS(status) && outInfo) {
            RtlZeroMemory(outInfo, sizeof(*outInfo));
            outInfo->Magic = GCL_XE_INFO_MAGIC;
            outInfo->VendorId = ext->VendorId;
            outInfo->DeviceId = ext->DeviceId;
            outInfo->PciBdf = ext->PciBdf;
            outInfo->Bar0Pa = ext->Bar0Pa;
            outInfo->Bar0Len = (ULONGLONG)ext->Bar0Len;
            outInfo->Bar2Pa = ext->Bar2Pa;
            outInfo->Bar2Len = (ULONGLONG)ext->Bar2Len;
            GclXeCopyStr(outInfo->GucFwName, sizeof(outInfo->GucFwName), ext->GucFwName);
            info = sizeof(GCL_XE_DEVICE_INFO);
        }
    } else if (IoControlCode == IOCTL_GCL_XE_INFO) {
        status = STATUS_BUFFER_TOO_SMALL;
    }

    WdfRequestCompleteWithInformation(Request, status, info);
}

NTSTATUS GclXeEvtDeviceAdd(_In_ WDFDRIVER Driver, _Inout_ PWDFDEVICE_INIT DeviceInit)
{
    NTSTATUS st;
    WDF_PNPPOWER_EVENT_CALLBACKS pnp;
    WDF_OBJECT_ATTRIBUTES attrs;
    WDFDEVICE dev;
    WDF_IO_QUEUE_CONFIG qcfg;
    GCL_XE_DEV_EXT *ext;
    ULONG devIdx = GclXeClaimSlot();
    WCHAR ntBuf[]  = L"\\Device\\GclXeKmd0";
    WCHAR dosBuf[] = L"\\DosDevices\\GclXeKmd0";
    UNICODE_STRING ntName, dosName;
    UNREFERENCED_PARAMETER(Driver);

    if (devIdx >= GCL_XE_SLOT_COUNT) return STATUS_INSUFFICIENT_RESOURCES;
    ntBuf[16] = (WCHAR)(L'0' + devIdx);
    dosBuf[20] = (WCHAR)(L'0' + devIdx);
    RtlInitUnicodeString(&ntName, ntBuf);
    RtlInitUnicodeString(&dosName, dosBuf);

    st = WdfDeviceInitAssignName(DeviceInit, &ntName);
    if (!NT_SUCCESS(st)) { GclXeReleaseSlot(devIdx); return st; }

    WDF_PNPPOWER_EVENT_CALLBACKS_INIT(&pnp);
    pnp.EvtDevicePrepareHardware = GclXeEvtPrepareHardware;
    pnp.EvtDeviceReleaseHardware = GclXeEvtReleaseHardware;
    WdfDeviceInitSetPnpPowerEventCallbacks(DeviceInit, &pnp);

    WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&attrs, GCL_XE_DEV_EXT);
    attrs.EvtDestroyCallback = GclXeDestroyDevice;
    st = WdfDeviceCreate(&DeviceInit, &attrs, &dev);
    if (!NT_SUCCESS(st)) { GclXeReleaseSlot(devIdx); return st; }

    ext = GclXeGetDevExt(dev);
    RtlZeroMemory(ext, sizeof(*ext));
    ext->DevIdx = devIdx;
    ext->OwnsSlot = TRUE;

    st = WdfDeviceCreateSymbolicLink(dev, &dosName);
    if (!NT_SUCCESS(st)) return st;

    (void)WdfDeviceCreateDeviceInterface(dev, &GCL_XE_DEV_IF_GUID, NULL);

    WDF_IO_QUEUE_CONFIG_INIT_DEFAULT_QUEUE(&qcfg, WdfIoQueueDispatchSequential);
    qcfg.EvtIoDeviceControl = GclXeEvtIoDeviceControl;
    return WdfIoQueueCreate(dev, &qcfg, WDF_NO_OBJECT_ATTRIBUTES, WDF_NO_HANDLE);
}

NTSTATUS DriverEntry(_In_ PDRIVER_OBJECT DriverObject, _In_ PUNICODE_STRING RegistryPath)
{
    WDF_DRIVER_CONFIG cfg;
    WDF_DRIVER_CONFIG_INIT(&cfg, GclXeEvtDeviceAdd);
    return WdfDriverCreate(DriverObject, RegistryPath, WDF_NO_OBJECT_ATTRIBUTES, &cfg, WDF_NO_HANDLE);
}
