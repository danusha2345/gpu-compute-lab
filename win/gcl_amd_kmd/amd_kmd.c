#include <ntifs.h>
#include <wdf.h>
#include <wdmguid.h>

static const GUID GCL_AMD_BUS_IF_GUID = { 0x496B8280L, 0x6F25, 0x11D0, { 0xBE, 0xAF, 0x08, 0x00, 0x2B, 0xE2, 0x09, 0x2F } };
static const GUID GCL_AMD_DEV_IF_GUID = { 0x100274A1L, 0x4743, 0x4C41, { 0x90, 0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDF } };

#define GCL_AMD_SLOT_COUNT 10U
#define IOCTL_GCL_AMD_INFO CTL_CODE(FILE_DEVICE_UNKNOWN, 0x802, METHOD_BUFFERED, FILE_ANY_ACCESS)
#define GCL_AMD_INFO_MAGIC 0x4743414DU

typedef struct _GCL_AMD_DEVICE_INFO {
    ULONG Magic;
    USHORT VendorId;
    USHORT DeviceId;
    ULONG PciBdf;
    ULONG Reserved;
    ULONGLONG Bar0Pa;
    ULONGLONG Bar0Len;
    ULONGLONG Bar2Pa;
    ULONGLONG Bar2Len;
    ULONGLONG Bar5Pa;
    ULONGLONG Bar5Len;
    CHAR ArchName[16];
    CHAR FamilyName[16];
    CHAR FwName[64];
} GCL_AMD_DEVICE_INFO;

typedef struct _GCL_AMD_DEV_EXT {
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
    SIZE_T Bar0MapLen;
    ULONGLONG Bar0Pa;
    PUCHAR Bar2;
    SIZE_T Bar2Len;
    SIZE_T Bar2MapLen;
    ULONGLONG Bar2Pa;
    PUCHAR Bar5;
    SIZE_T Bar5Len;
    SIZE_T Bar5MapLen;
    ULONGLONG Bar5Pa;
    CHAR ArchName[16];
    CHAR FamilyName[16];
    CHAR FwName[64];
} GCL_AMD_DEV_EXT;

WDF_DECLARE_CONTEXT_TYPE_WITH_NAME(GCL_AMD_DEV_EXT, GclAmdGetDevExt)

static volatile LONG g_AmdSlots[GCL_AMD_SLOT_COUNT];

static ULONG GclAmdClaimSlot(VOID)
{
    ULONG slot;
    for (slot = 0; slot < GCL_AMD_SLOT_COUNT; ++slot) {
        if (InterlockedCompareExchange(&g_AmdSlots[slot], 1, 0) == 0) break;
    }
    return slot;
}

static VOID GclAmdReleaseSlot(ULONG slot)
{
    if (slot < GCL_AMD_SLOT_COUNT) InterlockedExchange(&g_AmdSlots[slot], 0);
}

static VOID GclAmdCopyStr(_Out_writes_(outBytes) CHAR *outBuf, _In_ SIZE_T outBytes, _In_z_ const CHAR *src)
{
    SIZE_T i = 0;
    if (!outBuf || outBytes == 0) return;
    while (src && src[i] != '\0' && i + 1 < outBytes) {
        outBuf[i] = src[i];
        i++;
    }
    outBuf[i] = '\0';
}

static VOID GclAmdClassifyDevice(
    USHORT deviceId,
    _Out_writes_(archBytes) CHAR *archBuf, SIZE_T archBytes,
    _Out_writes_(famBytes) CHAR *famBuf, SIZE_T famBytes,
    _Out_writes_(fwBytes) CHAR *fwBuf, SIZE_T fwBytes)
{
    switch (deviceId) {
    case 0x744CU: /* Radeon RX 7900 XTX / XT */
    case 0x7448U: /* Radeon PRO W7900 */
        GclAmdCopyStr(archBuf, archBytes, "gfx1100");
        GclAmdCopyStr(famBuf, famBytes, "RDNA3");
        GclAmdCopyStr(fwBuf, fwBytes, "amdgpu/gc_11_0_0_mec.bin");
        break;
    case 0x747EU: /* Radeon RX 7800 XT / 7700 XT */
        GclAmdCopyStr(archBuf, archBytes, "gfx1101");
        GclAmdCopyStr(famBuf, famBytes, "RDNA3");
        GclAmdCopyStr(fwBuf, fwBytes, "amdgpu/gc_11_0_1_mec.bin");
        break;
    case 0x7550U: /* Radeon RX 9070 XT / 9070 */
    case 0x7551U: /* Radeon PRO R9700 / Navi 48 Pro */
        GclAmdCopyStr(archBuf, archBytes, "gfx1201");
        GclAmdCopyStr(famBuf, famBytes, "RDNA4");
        GclAmdCopyStr(fwBuf, fwBytes, "amdgpu/gc_12_0_1_mec.bin");
        break;
    case 0x74A0U: /* Instinct MI300A */
    case 0x74A1U: /* Instinct MI300X */
    case 0x74A5U: /* Instinct MI325X */
        GclAmdCopyStr(archBuf, archBytes, "gfx942");
        GclAmdCopyStr(famBuf, famBytes, "CDNA3");
        GclAmdCopyStr(fwBuf, fwBytes, "amdgpu/gc_9_4_3_mec.bin");
        break;
    default:
        GclAmdCopyStr(archBuf, archBytes, "gfx_unknown");
        GclAmdCopyStr(famBuf, famBytes, "AMD_GFX");
        GclAmdCopyStr(fwBuf, fwBytes, "amdgpu/gc_11_0_0_mec.bin");
        break;
    }
}

EVT_WDF_DRIVER_DEVICE_ADD GclAmdEvtDeviceAdd;
EVT_WDF_DEVICE_PREPARE_HARDWARE GclAmdEvtPrepareHardware;
EVT_WDF_DEVICE_RELEASE_HARDWARE GclAmdEvtReleaseHardware;
EVT_WDF_IO_QUEUE_IO_DEVICE_CONTROL GclAmdEvtIoDeviceControl;
static EVT_WDF_OBJECT_CONTEXT_DESTROY GclAmdDestroyDevice;

static VOID GclAmdDestroyDevice(_In_ WDFOBJECT Object)
{
    GCL_AMD_DEV_EXT *ext = GclAmdGetDevExt(Object);
    if (ext && ext->OwnsSlot) {
        ext->OwnsSlot = FALSE;
        GclAmdReleaseSlot(ext->DevIdx);
    }
}

NTSTATUS GclAmdEvtPrepareHardware(
    _In_ WDFDEVICE Device,
    _In_ WDFCMRESLIST ResourcesRaw,
    _In_ WDFCMRESLIST ResourcesTranslated)
{
    GCL_AMD_DEV_EXT *ext = GclAmdGetDevExt(Device);
    ULONG i, cnt = WdfCmResourceListGetCount(ResourcesTranslated);
    ULONG memIdx = 0;
    ULONG bus = 0, addr = 0, lenOut = 0;
    UNREFERENCED_PARAMETER(ResourcesRaw);

    /*
     * AMD PCIe GPU memory BAR layout (CmResourceTypeMemory order):
     *   memIdx 0 -> BAR0 (VRAM aperture)
     *   memIdx 1 -> BAR2 (Doorbell aperture)
     *   memIdx 2 -> BAR5 (MMIO register aperture)
     */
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
                    if (ext->Bar0) ext->Bar0MapLen = mapLen;
                }
            } else if (memIdx == 1) {
                SIZE_T mapLen = (len > 0x10000U) ? 0x10000U : len;
                ext->Bar2Pa = (ULONGLONG)desc->u.Memory.Start.QuadPart;
                ext->Bar2Len = len;
                if (mapLen > 0) {
                    ext->Bar2 = (PUCHAR)MmMapIoSpaceEx(desc->u.Memory.Start, mapLen, PAGE_READWRITE | PAGE_NOCACHE);
                    if (ext->Bar2) ext->Bar2MapLen = mapLen;
                }
            } else if (memIdx == 2) {
                SIZE_T mapLen = (len > 0x10000U) ? 0x10000U : len;
                ext->Bar5Pa = (ULONGLONG)desc->u.Memory.Start.QuadPart;
                ext->Bar5Len = len;
                if (mapLen > 0) {
                    ext->Bar5 = (PUCHAR)MmMapIoSpaceEx(desc->u.Memory.Start, mapLen, PAGE_READWRITE | PAGE_NOCACHE);
                    if (ext->Bar5) ext->Bar5MapLen = mapLen;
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

    if (NT_SUCCESS(WdfFdoQueryForInterface(Device, &GCL_AMD_BUS_IF_GUID,
                                           (PINTERFACE)&ext->BusIf, sizeof(BUS_INTERFACE_STANDARD), 1, NULL))) {
        UINT32 id = 0;
        ext->HasBusIf = TRUE;
        if (ext->BusIf.GetBusData(ext->BusIf.Context, PCI_WHICHSPACE_CONFIG, &id, 0, sizeof(id)) == sizeof(id) &&
            id != 0U && id != 0xFFFFFFFFU) {
            ext->VendorId = (USHORT)(id & 0xFFFFU);
            ext->DeviceId = (USHORT)((id >> 16) & 0xFFFFU);
        }
    }

    GclAmdClassifyDevice(
        ext->DeviceId,
        ext->ArchName, sizeof(ext->ArchName),
        ext->FamilyName, sizeof(ext->FamilyName),
        ext->FwName, sizeof(ext->FwName));

    if (ext->DevIdx == 0U && !ext->HasLegacyLink) {
        DECLARE_CONST_UNICODE_STRING(legacyNt, L"\\Device\\GclAmdKmd0");
        DECLARE_CONST_UNICODE_STRING(legacyDos, L"\\DosDevices\\GclAmdKmd");
        if (NT_SUCCESS(IoCreateSymbolicLink((PUNICODE_STRING)&legacyDos, (PUNICODE_STRING)&legacyNt))) {
            ext->HasLegacyLink = TRUE;
        }
    }

    return STATUS_SUCCESS;
}

NTSTATUS GclAmdEvtReleaseHardware(_In_ WDFDEVICE Device, _In_ WDFCMRESLIST ResourcesTranslated)
{
    GCL_AMD_DEV_EXT *ext = GclAmdGetDevExt(Device);
    UNREFERENCED_PARAMETER(ResourcesTranslated);

    if (ext->HasBusIf && ext->BusIf.InterfaceDereference) {
        ext->BusIf.InterfaceDereference(ext->BusIf.Context);
        ext->HasBusIf = FALSE;
    }
    if (ext->HasLegacyLink) {
        DECLARE_CONST_UNICODE_STRING(legacyDos, L"\\DosDevices\\GclAmdKmd");
        IoDeleteSymbolicLink((PUNICODE_STRING)&legacyDos);
        ext->HasLegacyLink = FALSE;
    }
    if (ext->Bar5 && ext->Bar5MapLen > 0) {
        MmUnmapIoSpace(ext->Bar5, ext->Bar5MapLen);
        ext->Bar5 = NULL;
    }
    if (ext->Bar2 && ext->Bar2MapLen > 0) {
        MmUnmapIoSpace(ext->Bar2, ext->Bar2MapLen);
        ext->Bar2 = NULL;
    }
    if (ext->Bar0 && ext->Bar0MapLen > 0) {
        MmUnmapIoSpace(ext->Bar0, ext->Bar0MapLen);
        ext->Bar0 = NULL;
    }
    ext->Bar0Len = 0;
    ext->Bar0MapLen = 0;
    ext->Bar2Len = 0;
    ext->Bar2MapLen = 0;
    ext->Bar5Len = 0;
    ext->Bar5MapLen = 0;
    return STATUS_SUCCESS;
}

VOID GclAmdEvtIoDeviceControl(
    _In_ WDFQUEUE Queue,
    _In_ WDFREQUEST Request,
    _In_ size_t OutputBufferLength,
    _In_ size_t InputBufferLength,
    _In_ ULONG IoControlCode)
{
    WDFDEVICE dev = WdfIoQueueGetDevice(Queue);
    GCL_AMD_DEV_EXT *ext = GclAmdGetDevExt(dev);
    NTSTATUS status = STATUS_INVALID_DEVICE_REQUEST;
    ULONG_PTR info = 0;
    UNREFERENCED_PARAMETER(InputBufferLength);

    if (IoControlCode == IOCTL_GCL_AMD_INFO && OutputBufferLength >= sizeof(GCL_AMD_DEVICE_INFO)) {
        GCL_AMD_DEVICE_INFO *outInfo = NULL;
        status = WdfRequestRetrieveOutputBuffer(Request, sizeof(GCL_AMD_DEVICE_INFO), (PVOID *)&outInfo, NULL);
        if (NT_SUCCESS(status) && outInfo) {
            RtlZeroMemory(outInfo, sizeof(*outInfo));
            outInfo->Magic = GCL_AMD_INFO_MAGIC;
            outInfo->VendorId = ext->VendorId;
            outInfo->DeviceId = ext->DeviceId;
            outInfo->PciBdf = ext->PciBdf;
            outInfo->Bar0Pa = ext->Bar0Pa;
            outInfo->Bar0Len = (ULONGLONG)ext->Bar0Len;
            outInfo->Bar2Pa = ext->Bar2Pa;
            outInfo->Bar2Len = (ULONGLONG)ext->Bar2Len;
            outInfo->Bar5Pa = ext->Bar5Pa;
            outInfo->Bar5Len = (ULONGLONG)ext->Bar5Len;
            GclAmdCopyStr(outInfo->ArchName, sizeof(outInfo->ArchName), ext->ArchName);
            GclAmdCopyStr(outInfo->FamilyName, sizeof(outInfo->FamilyName), ext->FamilyName);
            GclAmdCopyStr(outInfo->FwName, sizeof(outInfo->FwName), ext->FwName);
            info = sizeof(GCL_AMD_DEVICE_INFO);
        }
    } else if (IoControlCode == IOCTL_GCL_AMD_INFO) {
        status = STATUS_BUFFER_TOO_SMALL;
    }

    WdfRequestCompleteWithInformation(Request, status, info);
}

NTSTATUS GclAmdEvtDeviceAdd(_In_ WDFDRIVER Driver, _Inout_ PWDFDEVICE_INIT DeviceInit)
{
    NTSTATUS st;
    WDF_PNPPOWER_EVENT_CALLBACKS pnp;
    WDF_OBJECT_ATTRIBUTES attrs;
    WDFDEVICE dev;
    WDF_IO_QUEUE_CONFIG qcfg;
    GCL_AMD_DEV_EXT *ext;
    ULONG devIdx = GclAmdClaimSlot();
    WCHAR ntBuf[]  = L"\\Device\\GclAmdKmd0";
    WCHAR dosBuf[] = L"\\DosDevices\\GclAmdKmd0";
    UNICODE_STRING ntName, dosName;
    UNREFERENCED_PARAMETER(Driver);

    if (devIdx >= GCL_AMD_SLOT_COUNT) return STATUS_INSUFFICIENT_RESOURCES;
    ntBuf[17] = (WCHAR)(L'0' + devIdx);
    dosBuf[21] = (WCHAR)(L'0' + devIdx);
    RtlInitUnicodeString(&ntName, ntBuf);
    RtlInitUnicodeString(&dosName, dosBuf);

    st = WdfDeviceInitAssignName(DeviceInit, &ntName);
    if (!NT_SUCCESS(st)) { GclAmdReleaseSlot(devIdx); return st; }

    WDF_PNPPOWER_EVENT_CALLBACKS_INIT(&pnp);
    pnp.EvtDevicePrepareHardware = GclAmdEvtPrepareHardware;
    pnp.EvtDeviceReleaseHardware = GclAmdEvtReleaseHardware;
    WdfDeviceInitSetPnpPowerEventCallbacks(DeviceInit, &pnp);

    WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&attrs, GCL_AMD_DEV_EXT);
    attrs.EvtDestroyCallback = GclAmdDestroyDevice;
    st = WdfDeviceCreate(&DeviceInit, &attrs, &dev);
    if (!NT_SUCCESS(st)) { GclAmdReleaseSlot(devIdx); return st; }

    ext = GclAmdGetDevExt(dev);
    RtlZeroMemory(ext, sizeof(*ext));
    ext->DevIdx = devIdx;
    ext->OwnsSlot = TRUE;

    st = WdfDeviceCreateSymbolicLink(dev, &dosName);
    if (!NT_SUCCESS(st)) return st;

    (void)WdfDeviceCreateDeviceInterface(dev, &GCL_AMD_DEV_IF_GUID, NULL);

    WDF_IO_QUEUE_CONFIG_INIT_DEFAULT_QUEUE(&qcfg, WdfIoQueueDispatchSequential);
    qcfg.EvtIoDeviceControl = GclAmdEvtIoDeviceControl;
    return WdfIoQueueCreate(dev, &qcfg, WDF_NO_OBJECT_ATTRIBUTES, WDF_NO_HANDLE);
}

NTSTATUS DriverEntry(_In_ PDRIVER_OBJECT DriverObject, _In_ PUNICODE_STRING RegistryPath)
{
    WDF_DRIVER_CONFIG cfg;
    WDF_DRIVER_CONFIG_INIT(&cfg, GclAmdEvtDeviceAdd);
    return WdfDriverCreate(DriverObject, RegistryPath, WDF_NO_OBJECT_ATTRIBUTES, &cfg, WDF_NO_HANDLE);
}
