/* SPDX-License-Identifier: GPL-2.0-only */
/*
 * gcl_wddm_transport.h -- User-mode WDDM D3DKMTEscape transport for GCL6
 *
 * Allows nvcuda.dll (and other user-mode shims) to discover live gcl_wddm.sys
 * adapters via D3DKMTEnumAdapters2 + D3DKMTEscape(GCL_WDDM_ESC_PCI_IDENTITY /
 * GCL_WDDM_ESC_COMPUTE_IOCTL) and tunnel GCL6 IOCTLs over WDDM Escape when
 * \\.\GclKmdf (gcl_kmdf.sys) is not present.
 *
 * Dynamically loads gdi32.dll so callers do not require gdi32.lib at link time.
 */

#ifndef GCL_WDDM_TRANSPORT_H
#define GCL_WDDM_TRANSPORT_H

#include <windows.h>
#include <winioctl.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define GCL_WDDM_T_ESCAPE_MAGIC         0x364C4347u /* 'GCL6' */
#define GCL_WDDM_T_ESC_QUERY_INFO       1u
#define GCL_WDDM_T_ESC_COMPUTE_IOCTL    6u
#define GCL_WDDM_T_ESC_PCI_IDENTITY     7u
#define GCL_WDDM_T_ESCAPE_DRIVERPRIVATE 0u
#define GCL_WDDM_T_MAX_ENUM_ADAPTERS    16u

#ifndef IOCTL_GCL6_GET_INFO
#define IOCTL_GCL6_GET_INFO CTL_CODE(FILE_DEVICE_UNKNOWN, 0x802, METHOD_BUFFERED, FILE_ANY_ACCESS)
#endif

/* High-32-bit sentinel tag distinguishing synthetic WDDM adapter HANDLEs from Win32 file HANDLEs */
#define GCL_WDDM_SYNTH_HANDLE_TAG       0x47434C5700000000ULL /* 'GCLW' << 32 */
#define GCL_WDDM_SYNTH_HANDLE_MASK      0xFFFFFFFF00000000ULL

static inline HANDLE gcl_wddm_make_synth_handle(UINT hAdapter) {
    return (HANDLE)(uintptr_t)(GCL_WDDM_SYNTH_HANDLE_TAG | (uint64_t)hAdapter);
}

static inline int gcl_wddm_is_synth_handle(HANDLE h) {
    uint64_t v = (uint64_t)(uintptr_t)h;
    return ((v & GCL_WDDM_SYNTH_HANDLE_MASK) == GCL_WDDM_SYNTH_HANDLE_TAG) ? 1 : 0;
}

static inline UINT gcl_wddm_handle_to_adapter(HANDLE h) {
    return (UINT)((uint64_t)(uintptr_t)h & 0xFFFFFFFFULL);
}

typedef UINT GCL_D3DKMT_HANDLE;

typedef struct _GCL_D3DKMT_ADAPTERINFO {
    GCL_D3DKMT_HANDLE hAdapter;
    LUID              AdapterLuid;
    ULONG             NumOfSources;
    BOOL              bPresentMoveRegionsPreferred;
} GCL_D3DKMT_ADAPTERINFO;

typedef struct _GCL_D3DKMT_ENUMADAPTERS {
    ULONG                  NumAdapters;
    GCL_D3DKMT_ADAPTERINFO Adapters[GCL_WDDM_T_MAX_ENUM_ADAPTERS];
} GCL_D3DKMT_ENUMADAPTERS;

typedef struct _GCL_D3DKMT_ENUMADAPTERS2 {
    ULONG                   NumAdapters;
    GCL_D3DKMT_ADAPTERINFO *pAdapters;
} GCL_D3DKMT_ENUMADAPTERS2;

typedef struct _GCL_D3DKMT_CLOSEADAPTER {
    GCL_D3DKMT_HANDLE hAdapter;
} GCL_D3DKMT_CLOSEADAPTER;

typedef struct _GCL_D3DDDI_ESCAPEFLAGS {
    UINT Value;
} GCL_D3DDDI_ESCAPEFLAGS;

typedef struct _GCL_D3DKMT_ESCAPE {
    GCL_D3DKMT_HANDLE      hAdapter;
    GCL_D3DKMT_HANDLE      hDevice;
    UINT                   Type;
    GCL_D3DDDI_ESCAPEFLAGS Flags;
    VOID                  *pPrivateDriverData;
    UINT                   PrivateDriverDataSize;
    GCL_D3DKMT_HANDLE      hContext;
} GCL_D3DKMT_ESCAPE;

typedef LONG (WINAPI *PFN_GCL_D3DKMTEnumAdapters2)(GCL_D3DKMT_ENUMADAPTERS2 *pData);
typedef LONG (WINAPI *PFN_GCL_D3DKMTEnumAdapters)(GCL_D3DKMT_ENUMADAPTERS *pData);
typedef LONG (WINAPI *PFN_GCL_D3DKMTCloseAdapter)(const GCL_D3DKMT_CLOSEADAPTER *pData);
typedef LONG (WINAPI *PFN_GCL_D3DKMTEscape)(const GCL_D3DKMT_ESCAPE *pData);

typedef struct _GCL_WDDM_T_ESC_HEADER {
    uint32_t magic;
    uint32_t opcode;
    uint32_t arg0;
    uint32_t status;
} GCL_WDDM_T_ESC_HEADER;

typedef struct _GCL_WDDM_T_COMPUTE_IOCTL_HDR {
    uint32_t ioctl_code;
    uint32_t in_bytes;
    uint32_t out_bytes;
    int32_t  status;
} GCL_WDDM_T_COMPUTE_IOCTL_HDR;

typedef struct _GCL_WDDM_T_DEVICE_INFO {
    uint32_t magic;
    uint32_t wddm_unified;
    uint16_t vendor_id;
    uint16_t device_id;
    uint32_t subsys_id;
    uint32_t boot0;
    uint32_t pci_domain;
    uint32_t pci_bus;
    uint32_t pci_dev;
    uint32_t pci_func;
    uint32_t hw_ready;
    uint64_t vram_bytes;
    uint64_t bar0_len;
    uint64_t bar1_len;
    uint64_t luid;
} GCL_WDDM_T_DEVICE_INFO;

typedef struct _GCL_WDDM_T_PCI_IDENTITY_REP {
    uint32_t pci_domain;
    uint32_t pci_bus;
    uint32_t pci_dev;
    uint32_t pci_func;
    uint16_t vendor_id;
    uint16_t device_id;
    uint32_t subsys_id;
    uint32_t boot0;
    uint32_t reserved;
    uint64_t adapter_luid;
    uint64_t vram_bytes;
    uint64_t bar0_phys;
    uint64_t bar0_len;
    uint64_t bar1_phys;
    uint64_t bar1_len;
} GCL_WDDM_T_PCI_IDENTITY_REP;

typedef char gcl_wddm_t_assert_hdr[(sizeof(GCL_WDDM_T_ESC_HEADER) == 16u) ? 1 : -1];
typedef char gcl_wddm_t_assert_ioctl[(sizeof(GCL_WDDM_T_COMPUTE_IOCTL_HDR) == 16u) ? 1 : -1];
typedef char gcl_wddm_t_assert_devinfo[(sizeof(GCL_WDDM_T_DEVICE_INFO) == 72u) ? 1 : -1];
typedef char gcl_wddm_t_assert_pciid[(sizeof(GCL_WDDM_T_PCI_IDENTITY_REP) == 80u) ? 1 : -1];

typedef struct _GCL_WDDM_ADAPTER_DESC {
    UINT     hAdapter;
    uint64_t luid;
    uint16_t vendor_id;
    uint16_t device_id;
    uint32_t subsys_id;
    uint32_t boot0;
    uint32_t pci_domain;
    uint32_t pci_bus;
    uint32_t pci_dev;
    uint32_t pci_func;
    uint32_t hw_ready;
    uint64_t vram_bytes;
    uint64_t bar0_phys;
    uint64_t bar0_len;
    uint64_t bar1_phys;
    uint64_t bar1_len;
} GCL_WDDM_ADAPTER_DESC;

typedef struct _GCL_WDDM_D3DKMT_API {
    int                         loaded;
    HMODULE                     gdi32;
    PFN_GCL_D3DKMTEnumAdapters2 pEnum2;
    PFN_GCL_D3DKMTEnumAdapters  pEnum1;
    PFN_GCL_D3DKMTCloseAdapter  pClose;
    PFN_GCL_D3DKMTEscape        pEscape;
} GCL_WDDM_D3DKMT_API;

static GCL_WDDM_D3DKMT_API g_gcl_wddm_api = { 0 };

static int gcl_wddm_transport_load(void) {
    if (g_gcl_wddm_api.loaded) {
        return (g_gcl_wddm_api.pEscape != NULL &&
                (g_gcl_wddm_api.pEnum2 != NULL || g_gcl_wddm_api.pEnum1 != NULL)) ? 1 : 0;
    }
    g_gcl_wddm_api.loaded = 1;
    g_gcl_wddm_api.gdi32 = LoadLibraryA("gdi32.dll");
    if (!g_gcl_wddm_api.gdi32) {
        return 0;
    }
    g_gcl_wddm_api.pEnum2 = (PFN_GCL_D3DKMTEnumAdapters2)(FARPROC)GetProcAddress(
        g_gcl_wddm_api.gdi32, "D3DKMTEnumAdapters2");
    g_gcl_wddm_api.pEnum1 = (PFN_GCL_D3DKMTEnumAdapters)(FARPROC)GetProcAddress(
        g_gcl_wddm_api.gdi32, "D3DKMTEnumAdapters");
    g_gcl_wddm_api.pClose = (PFN_GCL_D3DKMTCloseAdapter)(FARPROC)GetProcAddress(
        g_gcl_wddm_api.gdi32, "D3DKMTCloseAdapter");
    g_gcl_wddm_api.pEscape = (PFN_GCL_D3DKMTEscape)(FARPROC)GetProcAddress(
        g_gcl_wddm_api.gdi32, "D3DKMTEscape");
    return (g_gcl_wddm_api.pEscape != NULL &&
            (g_gcl_wddm_api.pEnum2 != NULL || g_gcl_wddm_api.pEnum1 != NULL)) ? 1 : 0;
}

static void gcl_wddm_transport_close(UINT hAdapter) {
    if (hAdapter != 0u && g_gcl_wddm_api.pClose != NULL) {
        GCL_D3DKMT_CLOSEADAPTER ca;
        ca.hAdapter = hAdapter;
        (void)g_gcl_wddm_api.pClose(&ca);
    }
}

static LONG gcl_wddm_send_escape(UINT hAdapter, void *buf, UINT buf_bytes) {
    GCL_D3DKMT_ESCAPE esc;
    if (!g_gcl_wddm_api.pEscape || hAdapter == 0u || !buf || buf_bytes == 0u) {
        return (LONG)0xC000000DL; /* STATUS_INVALID_PARAMETER */
    }
    memset(&esc, 0, sizeof(esc));
    esc.hAdapter = hAdapter;
    esc.hDevice = 0u;
    esc.Type = GCL_WDDM_T_ESCAPE_DRIVERPRIVATE;
    esc.Flags.Value = 0u;
    esc.pPrivateDriverData = buf;
    esc.PrivateDriverDataSize = buf_bytes;
    esc.hContext = 0u;
    return g_gcl_wddm_api.pEscape(&esc);
}

#define GCL_WDDM_T_TLS_CAP_MAX          (64u * 1024u * 1024u)

static BOOL gcl_wddm_transport_ioctl(
    UINT hAdapter,
    DWORD code,
    const void *in_b,
    DWORD in_sz,
    void *out_b,
    DWORD out_sz,
    DWORD *ret)
{
    static __declspec(thread) uint8_t *t_esc_buf = NULL;
    static __declspec(thread) size_t   t_esc_cap = 0u;
    uint8_t stack_buf[4128];
    uint8_t *buf = stack_buf;
    DWORD payload_sz = (in_sz > out_sz) ? in_sz : out_sz;
    size_t hdr_total = sizeof(GCL_WDDM_T_ESC_HEADER) + sizeof(GCL_WDDM_T_COMPUTE_IOCTL_HDR);
    size_t total_sz = hdr_total + (size_t)payload_sz;
    GCL_WDDM_T_ESC_HEADER hdr;
    GCL_WDDM_T_COMPUTE_IOCTL_HDR ihdr;
    LONG nt;

    if (ret) *ret = 0u;
    if (!gcl_wddm_transport_load() || hAdapter == 0u) {
        SetLastError(ERROR_INVALID_HANDLE);
        return FALSE;
    }
    if (total_sz > GCL_WDDM_T_TLS_CAP_MAX) {
        SetLastError(ERROR_INVALID_PARAMETER);
        return FALSE;
    }
    if (total_sz > sizeof(stack_buf)) {
        if (total_sz > t_esc_cap) {
            size_t new_cap = (t_esc_cap != 0u) ? t_esc_cap : 65536u;
            uint8_t *nb;
            while (new_cap < total_sz) {
                if (new_cap >= (GCL_WDDM_T_TLS_CAP_MAX / 2u)) {
                    new_cap = GCL_WDDM_T_TLS_CAP_MAX;
                    break;
                }
                new_cap <<= 1;
            }
            nb = (uint8_t *)realloc(t_esc_buf, new_cap);
            if (!nb) {
                SetLastError(ERROR_OUTOFMEMORY);
                return FALSE;
            }
            t_esc_buf = nb;
            t_esc_cap = new_cap;
        }
        buf = t_esc_buf;
    }

    memset(buf, 0, hdr_total);
    hdr.magic = GCL_WDDM_T_ESCAPE_MAGIC;
    hdr.opcode = GCL_WDDM_T_ESC_COMPUTE_IOCTL;
    hdr.arg0 = 0u;
    hdr.status = 0xFFFFFFFFu;
    ihdr.ioctl_code = (uint32_t)code;
    ihdr.in_bytes = (uint32_t)in_sz;
    ihdr.out_bytes = (uint32_t)out_sz;
    ihdr.status = -1;

    memcpy(buf, &hdr, sizeof(hdr));
    memcpy(buf + sizeof(hdr), &ihdr, sizeof(ihdr));
    if (in_b && in_sz > 0u) {
        memcpy(buf + hdr_total, in_b, in_sz);
    }

    nt = gcl_wddm_send_escape(hAdapter, buf, (UINT)total_sz);
    if (nt != 0) {
        SetLastError(nt == (LONG)0xC00000BBL ? ERROR_NOT_SUPPORTED : ERROR_GEN_FAILURE);
        return FALSE;
    }

    memcpy(&hdr, buf, sizeof(hdr));
    memcpy(&ihdr, buf + sizeof(hdr), sizeof(ihdr));
    if (hdr.magic != GCL_WDDM_T_ESCAPE_MAGIC || hdr.status != 0u || ihdr.status < 0) {
        SetLastError(ihdr.status == (int32_t)0xC00000BBL ? ERROR_NOT_SUPPORTED : ERROR_GEN_FAILURE);
        return FALSE;
    }

    if (out_b && out_sz > 0u && ihdr.out_bytes > 0u) {
        DWORD copy_n = (ihdr.out_bytes < out_sz) ? ihdr.out_bytes : out_sz;
        memcpy(out_b, buf + hdr_total, copy_n);
    }
    if (ret) *ret = ihdr.out_bytes;
    return TRUE;
}

static int gcl_wddm_probe_adapter(
    UINT hAdapter,
    LUID os_luid,
    GCL_WDDM_ADAPTER_DESC *desc)
{
    uint8_t buf[sizeof(GCL_WDDM_T_ESC_HEADER) + sizeof(GCL_WDDM_T_PCI_IDENTITY_REP)];
    GCL_WDDM_T_ESC_HEADER hdr;
    GCL_WDDM_T_PCI_IDENTITY_REP pci;
    GCL_WDDM_T_DEVICE_INFO dev_info;
    DWORD br = 0u;
    LONG nt;

    memset(buf, 0, sizeof(buf));
    hdr.magic = GCL_WDDM_T_ESCAPE_MAGIC;
    hdr.opcode = GCL_WDDM_T_ESC_PCI_IDENTITY;
    hdr.arg0 = 0u;
    hdr.status = 0xFFFFFFFFu;
    memcpy(buf, &hdr, sizeof(hdr));

    nt = gcl_wddm_send_escape(hAdapter, buf, (UINT)sizeof(buf));
    if (nt != 0) {
        return 0;
    }

    memcpy(&hdr, buf, sizeof(hdr));
    memcpy(&pci, buf + sizeof(hdr), sizeof(pci));
    if (hdr.magic != GCL_WDDM_T_ESCAPE_MAGIC ||
        hdr.status != 0u ||
        pci.vendor_id == 0u || pci.vendor_id == 0xFFFFu ||
        pci.device_id == 0u || pci.device_id == 0xFFFFu) {
        return 0;
    }

    memset(desc, 0, sizeof(*desc));
    desc->hAdapter = hAdapter;
    desc->luid = (((uint64_t)(uint32_t)os_luid.HighPart) << 32) | (uint64_t)os_luid.LowPart;
    if (desc->luid == 0ULL) {
        desc->luid = pci.adapter_luid;
    }
    desc->vendor_id = pci.vendor_id;
    desc->device_id = pci.device_id;
    desc->subsys_id = pci.subsys_id;
    desc->boot0 = pci.boot0;
    desc->pci_domain = pci.pci_domain;
    desc->pci_bus = pci.pci_bus;
    desc->pci_dev = pci.pci_dev;
    desc->pci_func = pci.pci_func;
    desc->vram_bytes = pci.vram_bytes;
    desc->bar0_phys = pci.bar0_phys;
    desc->bar0_len = pci.bar0_len;
    desc->bar1_phys = pci.bar1_phys;
    desc->bar1_len = pci.bar1_len;

    /* Query unified compute IOCTL_GCL6_GET_INFO to pick up hw_ready and verify compute bridge */
    memset(&dev_info, 0, sizeof(dev_info));
    if (gcl_wddm_transport_ioctl(
            hAdapter, IOCTL_GCL6_GET_INFO, NULL, 0u,
            &dev_info, (DWORD)sizeof(dev_info), &br) &&
        br >= sizeof(dev_info) &&
        dev_info.magic == GCL_WDDM_T_ESCAPE_MAGIC &&
        dev_info.wddm_unified == 1u) {
        desc->hw_ready = dev_info.hw_ready;
        if (desc->vram_bytes == 0ULL) desc->vram_bytes = dev_info.vram_bytes;
        if (desc->boot0 == 0u) desc->boot0 = dev_info.boot0;
        if (desc->bar0_len == 0ULL) desc->bar0_len = dev_info.bar0_len;
        if (desc->bar1_len == 0ULL) desc->bar1_len = dev_info.bar1_len;
        if (desc->luid == 0ULL) desc->luid = dev_info.luid;
    }

    return 1;
}

static int gcl_wddm_transport_enum(GCL_WDDM_ADAPTER_DESC *out, int max_out) {
    GCL_D3DKMT_ADAPTERINFO *list = NULL;
    ULONG count = 0u;
    int found = 0;

    if (!out || max_out <= 0) return 0;
    if (!gcl_wddm_transport_load()) return 0;

    if (g_gcl_wddm_api.pEnum2) {
        GCL_D3DKMT_ENUMADAPTERS2 ea2;
        memset(&ea2, 0, sizeof(ea2));
        if (g_gcl_wddm_api.pEnum2(&ea2) != 0 || ea2.NumAdapters == 0u) {
            return 0;
        }
        list = (GCL_D3DKMT_ADAPTERINFO *)calloc(ea2.NumAdapters, sizeof(GCL_D3DKMT_ADAPTERINFO));
        if (!list) return 0;
        ea2.pAdapters = list;
        if (g_gcl_wddm_api.pEnum2(&ea2) != 0) {
            free(list);
            return 0;
        }
        count = ea2.NumAdapters;
    } else if (g_gcl_wddm_api.pEnum1) {
        GCL_D3DKMT_ENUMADAPTERS ea1;
        memset(&ea1, 0, sizeof(ea1));
        if (g_gcl_wddm_api.pEnum1(&ea1) != 0 || ea1.NumAdapters == 0u) {
            return 0;
        }
        count = ea1.NumAdapters;
        if (count > GCL_WDDM_T_MAX_ENUM_ADAPTERS) count = GCL_WDDM_T_MAX_ENUM_ADAPTERS;
        list = (GCL_D3DKMT_ADAPTERINFO *)calloc(count, sizeof(GCL_D3DKMT_ADAPTERINFO));
        if (!list) return 0;
        memcpy(list, ea1.Adapters, count * sizeof(GCL_D3DKMT_ADAPTERINFO));
    }

    for (ULONG i = 0u; i < count; ++i) {
        UINT hAdapter = list[i].hAdapter;
        if (hAdapter == 0u) continue;
        if (found < max_out && gcl_wddm_probe_adapter(hAdapter, list[i].AdapterLuid, &out[found])) {
            found++;
        } else {
            gcl_wddm_transport_close(hAdapter);
        }
    }

    if (list) free(list);
    return found;
}

#endif /* GCL_WDDM_TRANSPORT_H */
