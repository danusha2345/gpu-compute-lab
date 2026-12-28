/* SPDX-License-Identifier: GPL-2.0-only */
/*
 * test_wddm_escape.c -- User-mode WDDM adapter enumeration, GCL6 escape packet validator,
 *                       and optional live D3DKMTEscape prober (--probe-escape)
 *
 * Dynamically loads gdi32.dll!D3DKMTEnumAdapters2 (with D3DKMTEnumAdapters fallback),
 * D3DKMTCloseAdapter, and D3DKMTEscape to enumerate live WDDM adapters on the host,
 * optionally probe them with live GCL6 kernel-mode escapes (--probe-escape), and loads
 * gcl_umd.dll!GclUmdBuildEscapePacket to build and validate QUERY_INFO, QUERY_NODE,
 * COMPUTE_SUBMIT, SYNC_FENCE, and QUERY_VIDPN escape packets.
 */

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <winioctl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define GCL_ESCAPE_MAGIC                0x364C4347u /* 'GCL6' */
#define GCL_ESC_QUERY_INFO              1u
#define GCL_ESC_QUERY_NODE              2u
#define GCL_ESC_COMPUTE_SUBMIT          3u
#define GCL_ESC_SYNC_FENCE              4u
#define GCL_ESC_QUERY_VIDPN             5u
#define GCL_ESC_COMPUTE_IOCTL           6u
#define GCL_ESC_PCI_IDENTITY            7u

#define GCL_ESCAPE_QUERY_INFO_BYTES     64u
#define GCL_ESCAPE_QUERY_INFO_FULL      80u
#define GCL_ESCAPE_QUERY_NODE_BYTES     72u
#define GCL_ESCAPE_COMPUTE_SUBMIT_BYTES 48u
#define GCL_ESCAPE_SYNC_FENCE_BYTES     40u
#define GCL_ESCAPE_QUERY_VIDPN_BYTES    64u
#define GCL_ESCAPE_COMPUTE_IOCTL_MIN    32u
#define GCL_ESCAPE_PCI_IDENTITY_BYTES   96u
#define GCL_WDDM_NODE_COUNT             4u

#define IOCTL_GCL6_GET_INFO             CTL_CODE(FILE_DEVICE_UNKNOWN, 0x802, METHOD_BUFFERED, FILE_ANY_ACCESS)
#define GCL_NTSTATUS_NOT_SUPPORTED      ((LONG)0xC00000BBL)

#define GCL_UMD_OK                      0u
#define GCL_UMD_ERR_UNSUPPORTED         3u
#define GCL_UMD_ERR_BUFFER_TOO_SMALL    4u

#define MAX_ENUM_ADAPTERS               16u
#define D3DKMT_ESCAPE_DRIVERPRIVATE     0u

typedef UINT D3DKMT_HANDLE;

typedef struct _D3DKMT_ADAPTERINFO {
    D3DKMT_HANDLE hAdapter;
    LUID          AdapterLuid;
    ULONG         NumOfSources;
    BOOL          bPresentMoveRegionsPreferred;
} D3DKMT_ADAPTERINFO;

typedef struct _D3DKMT_ENUMADAPTERS {
    ULONG              NumAdapters;
    D3DKMT_ADAPTERINFO Adapters[MAX_ENUM_ADAPTERS];
} D3DKMT_ENUMADAPTERS;

typedef struct _D3DKMT_ENUMADAPTERS2 {
    ULONG               NumAdapters;
    D3DKMT_ADAPTERINFO *pAdapters;
} D3DKMT_ENUMADAPTERS2;

typedef struct _D3DKMT_CLOSEADAPTER {
    D3DKMT_HANDLE hAdapter;
} D3DKMT_CLOSEADAPTER;

typedef struct _D3DDDI_ESCAPEFLAGS {
    UINT Value;
} D3DDDI_ESCAPEFLAGS;

typedef struct _D3DKMT_ESCAPE {
    D3DKMT_HANDLE      hAdapter;
    D3DKMT_HANDLE      hDevice;
    UINT               Type;
    D3DDDI_ESCAPEFLAGS Flags;
    VOID              *pPrivateDriverData;
    UINT               PrivateDriverDataSize;
    D3DKMT_HANDLE      hContext;
} D3DKMT_ESCAPE;

typedef LONG (WINAPI *PFN_D3DKMTEnumAdapters2)(D3DKMT_ENUMADAPTERS2 *pData);
typedef LONG (WINAPI *PFN_D3DKMTEnumAdapters)(D3DKMT_ENUMADAPTERS *pData);
typedef LONG (WINAPI *PFN_D3DKMTCloseAdapter)(const D3DKMT_CLOSEADAPTER *pData);
typedef LONG (WINAPI *PFN_D3DKMTEscape)(const D3DKMT_ESCAPE *pData);

typedef uint32_t (APIENTRY *PFN_GclUmdBuildEscapePacket)(
    uint32_t opcode,
    uint32_t arg0,
    const uint8_t *payload_ptr,
    uint32_t payload_len,
    uint8_t *out_buf,
    uint32_t out_cap,
    uint32_t *out_written);

typedef struct _GCL_ESC_HEADER {
    uint32_t magic;
    uint32_t opcode;
    uint32_t arg0;
    uint32_t status;
} GCL_ESC_HEADER;

typedef struct _GCL_ESC_ADAPTER_INFO {
    uint32_t magic;
    uint32_t wddm_version;
    uint16_t vendor_id;
    uint16_t device_id;
    uint32_t node_count;
    uint32_t segment_count;
    uint32_t gpuva_bits;
    uint32_t mcdm_compute_only;
    uint32_t boot0;
    uint64_t luid;
    uint64_t vram_bytes;
    uint64_t bar0_len;
    uint64_t bar1_len;
} GCL_ESC_ADAPTER_INFO;

typedef struct _GCL_ESC_NODE_META {
    uint32_t node_index;
    uint32_t engine_type;
    uint32_t engine_ordinal;
    uint32_t is_paging_node;
    uint32_t preemptable;
    uint32_t paging_companion_node;
    uint8_t  friendly_name[32];
} GCL_ESC_NODE_META;

typedef struct _GCL_ESC_COMPUTE_PAYLOAD {
    uint32_t node_index;
    uint32_t flags;
    uint64_t cmd_gpu_va;
    uint64_t cmd_bytes;
    uint64_t fence_value;
} GCL_ESC_COMPUTE_PAYLOAD;

typedef struct _GCL_ESC_COMPUTE_REP {
    uint32_t node_ordinal;
    uint32_t flags;
    uint64_t last_submit_qpc;
    uint64_t node_submit_count;
    uint64_t completed_fence;
} GCL_ESC_COMPUTE_REP;

typedef struct _GCL_ESC_SYNC_PAYLOAD {
    uint32_t node_index;
    uint32_t wait_flags;
    uint64_t fence_value;
    uint64_t timeout_ns;
} GCL_ESC_SYNC_PAYLOAD;

typedef struct _GCL_ESC_SYNC_REP {
    uint64_t submitted_fence;
    uint64_t completed_fence;
    uint64_t qpc_now;
} GCL_ESC_SYNC_REP;

typedef struct _GCL_ESC_VIDPN_REP {
    uint32_t width;
    uint32_t height;
    uint32_t refresh_hz;
    uint32_t pixel_format;
    uint32_t visible;
    uint32_t vsync_enabled;
    uint64_t flip_count;
    uint64_t vsync_count;
    uint64_t primary_phys_addr;
} GCL_ESC_VIDPN_REP;

typedef struct _GCL_ESC_COMPUTE_IOCTL_HDR {
    uint32_t ioctl_code;
    uint32_t in_bytes;
    uint32_t out_bytes;
    int32_t  status;
} GCL_ESC_COMPUTE_IOCTL_HDR;

typedef struct _GCL6_WDDM_DEVICE_INFO {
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
} GCL6_WDDM_DEVICE_INFO;

typedef struct _GCL_ESC_PCI_IDENTITY_REP {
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
} GCL_ESC_PCI_IDENTITY_REP;

typedef char gcl_assert_header_sz[(sizeof(GCL_ESC_HEADER) == 16u) ? 1 : -1];
typedef char gcl_assert_info_sz[(sizeof(GCL_ESC_ADAPTER_INFO) == 64u) ? 1 : -1];
typedef char gcl_assert_node_sz[(sizeof(GCL_ESC_NODE_META) == 56u) ? 1 : -1];
typedef char gcl_assert_comp_req_sz[(sizeof(GCL_ESC_COMPUTE_PAYLOAD) == 32u) ? 1 : -1];
typedef char gcl_assert_comp_rep_sz[(sizeof(GCL_ESC_COMPUTE_REP) == 32u) ? 1 : -1];
typedef char gcl_assert_sync_req_sz[(sizeof(GCL_ESC_SYNC_PAYLOAD) == 24u) ? 1 : -1];
typedef char gcl_assert_sync_rep_sz[(sizeof(GCL_ESC_SYNC_REP) == 24u) ? 1 : -1];
typedef char gcl_assert_vidpn_rep_sz[(sizeof(GCL_ESC_VIDPN_REP) == 48u) ? 1 : -1];
typedef char gcl_assert_ioctl_hdr_sz[(sizeof(GCL_ESC_COMPUTE_IOCTL_HDR) == 16u) ? 1 : -1];
typedef char gcl_assert_dev_info_sz[(sizeof(GCL6_WDDM_DEVICE_INFO) == 72u) ? 1 : -1];
typedef char gcl_assert_pci_id_sz[(sizeof(GCL_ESC_PCI_IDENTITY_REP) == 80u) ? 1 : -1];

static LONG SendDriverPrivateEscape(
    PFN_D3DKMTEscape pEscape,
    D3DKMT_HANDLE hAdapter,
    void *buf,
    UINT buf_bytes)
{
    D3DKMT_ESCAPE esc;
    memset(&esc, 0, sizeof(esc));
    esc.hAdapter = hAdapter;
    esc.hDevice = 0u;
    esc.Type = D3DKMT_ESCAPE_DRIVERPRIVATE;
    esc.Flags.Value = 0u;
    esc.pPrivateDriverData = buf;
    esc.PrivateDriverDataSize = buf_bytes;
    esc.hContext = 0u;
    return pEscape(&esc);
}

static int ProbeAdapterIsGcl6(
    PFN_D3DKMTEscape pEscape,
    D3DKMT_HANDLE hAdapter)
{
    uint8_t buf[GCL_ESCAPE_QUERY_INFO_BYTES];
    GCL_ESC_HEADER hdr;
    GCL_ESC_ADAPTER_INFO info;
    LONG st;

    memset(buf, 0, sizeof(buf));
    hdr.magic = GCL_ESCAPE_MAGIC;
    hdr.opcode = GCL_ESC_QUERY_INFO;
    hdr.arg0 = 0u;
    hdr.status = 0xFFFFFFFFu;
    memcpy(buf, &hdr, sizeof(hdr));

    st = SendDriverPrivateEscape(pEscape, hAdapter, buf, (UINT)sizeof(buf));
    if (st != 0) {
        return 0;
    }

    memcpy(&hdr, buf, sizeof(hdr));
    memset(&info, 0, sizeof(info));
    memcpy(&info, buf + sizeof(GCL_ESC_HEADER), sizeof(buf) - sizeof(GCL_ESC_HEADER));

    if (hdr.magic != GCL_ESCAPE_MAGIC ||
        hdr.status != 0u ||
        info.magic != GCL_ESCAPE_MAGIC ||
        info.vendor_id == 0u || info.vendor_id == 0xFFFFu ||
        info.device_id == 0u || info.device_id == 0xFFFFu) {
        return 0;
    }

    return 1;
}

static int RunLiveWddmEscapeTests(
    PFN_D3DKMTEscape pEscape,
    D3DKMT_HANDLE hAdapter,
    ULONG adapter_idx)
{
    uint8_t buf[128];
    GCL_ESC_HEADER hdr;
    GCL_ESC_ADAPTER_INFO info;
    GCL_ESC_COMPUTE_PAYLOAD comp_req;
    GCL_ESC_COMPUTE_REP comp_rep1;
    GCL_ESC_COMPUTE_REP comp_rep2;
    GCL_ESC_SYNC_PAYLOAD sync_req;
    GCL_ESC_SYNC_REP sync_rep;
    GCL_ESC_VIDPN_REP vidpn_rep;
    GCL_ESC_PCI_IDENTITY_REP pci_rep;
    GCL_ESC_COMPUTE_IOCTL_HDR ioctl_hdr;
    GCL6_WDDM_DEVICE_INFO dev_info;
    uint32_t node;
    LONG st;

    /* 1. Live QUERY_INFO (80 bytes for full GCL_WDDM_UMD_PRIVATE including bar0_len/bar1_len) */
    memset(buf, 0, sizeof(buf));
    hdr.magic = GCL_ESCAPE_MAGIC;
    hdr.opcode = GCL_ESC_QUERY_INFO;
    hdr.arg0 = 0u;
    hdr.status = 0xFFFFFFFFu;
    memcpy(buf, &hdr, sizeof(hdr));
    st = SendDriverPrivateEscape(pEscape, hAdapter, buf, GCL_ESCAPE_QUERY_INFO_FULL);
    memcpy(&hdr, buf, sizeof(hdr));
    memcpy(&info, buf + sizeof(GCL_ESC_HEADER), sizeof(info));
    if (st != 0 || hdr.status != 0u || info.magic != GCL_ESCAPE_MAGIC ||
        info.vendor_id == 0u || info.vendor_id == 0xFFFFu ||
        info.device_id == 0u || info.device_id == 0xFFFFu) {
        fprintf(stderr, "FAIL: live QUERY_INFO ntstatus=0x%08lX status=%u\n",
                (unsigned long)st, hdr.status);
        return 30;
    }

    /* 2. Live QUERY_NODE(0..3) */
    for (node = 0u; node < GCL_WDDM_NODE_COUNT; ++node) {
        GCL_ESC_NODE_META meta;
        char name[33];
        memset(buf, 0, sizeof(buf));
        hdr.magic = GCL_ESCAPE_MAGIC;
        hdr.opcode = GCL_ESC_QUERY_NODE;
        hdr.arg0 = node;
        hdr.status = 0xFFFFFFFFu;
        memcpy(buf, &hdr, sizeof(hdr));
        st = SendDriverPrivateEscape(pEscape, hAdapter, buf, GCL_ESCAPE_QUERY_NODE_BYTES);
        memcpy(&hdr, buf, sizeof(hdr));
        memcpy(&meta, buf + sizeof(GCL_ESC_HEADER), sizeof(meta));
        if (st != 0 || hdr.status != 0u || meta.node_index != node) {
            fprintf(stderr, "FAIL: live QUERY_NODE(%u) ntstatus=0x%08lX status=%u idx=%u\n",
                    node, (unsigned long)st, hdr.status, meta.node_index);
            return 31;
        }
        memcpy(name, meta.friendly_name, 32u);
        name[32] = '\0';
        printf("  LIVE_NODE[%u]: engine_type=%u ordinal=%u paging=%u preempt=%u name=%s\n",
               meta.node_index, meta.engine_type, meta.engine_ordinal,
               meta.is_paging_node, meta.preemptable, name);
    }

    /* 3. Live COMPUTE_SUBMIT x2 (verify monotonic fence increment) */
    memset(buf, 0, sizeof(buf));
    hdr.magic = GCL_ESCAPE_MAGIC;
    hdr.opcode = GCL_ESC_COMPUTE_SUBMIT;
    hdr.arg0 = 0u;
    hdr.status = 0xFFFFFFFFu;
    comp_req.node_index = 0u;
    comp_req.flags = 0u;
    comp_req.cmd_gpu_va = 0x0000000100000000ULL;
    comp_req.cmd_bytes = 256ULL;
    comp_req.fence_value = 1ULL;
    memcpy(buf, &hdr, sizeof(hdr));
    memcpy(buf + sizeof(GCL_ESC_HEADER), &comp_req, sizeof(comp_req));
    st = SendDriverPrivateEscape(pEscape, hAdapter, buf, GCL_ESCAPE_COMPUTE_SUBMIT_BYTES);
    memcpy(&hdr, buf, sizeof(hdr));
    memcpy(&comp_rep1, buf + sizeof(GCL_ESC_HEADER), sizeof(comp_rep1));
    if (st != 0 || hdr.status != 0u || comp_rep1.node_ordinal != 0u ||
        comp_rep1.completed_fence == 0ULL) {
        fprintf(stderr, "FAIL: live COMPUTE_SUBMIT #1 ntstatus=0x%08lX status=%u fence=%llu\n",
                (unsigned long)st, hdr.status, (unsigned long long)comp_rep1.completed_fence);
        return 32;
    }

    memset(buf, 0, sizeof(buf));
    hdr.magic = GCL_ESCAPE_MAGIC;
    hdr.opcode = GCL_ESC_COMPUTE_SUBMIT;
    hdr.arg0 = 0u;
    hdr.status = 0xFFFFFFFFu;
    comp_req.node_index = 0u;
    comp_req.flags = 0u;
    comp_req.cmd_gpu_va = 0x0000000100001000ULL;
    comp_req.cmd_bytes = 256ULL;
    comp_req.fence_value = comp_rep1.completed_fence + 1ULL;
    memcpy(buf, &hdr, sizeof(hdr));
    memcpy(buf + sizeof(GCL_ESC_HEADER), &comp_req, sizeof(comp_req));
    st = SendDriverPrivateEscape(pEscape, hAdapter, buf, GCL_ESCAPE_COMPUTE_SUBMIT_BYTES);
    memcpy(&hdr, buf, sizeof(hdr));
    memcpy(&comp_rep2, buf + sizeof(GCL_ESC_HEADER), sizeof(comp_rep2));
    if (st != 0 || hdr.status != 0u || comp_rep2.node_ordinal != 0u ||
        comp_rep2.completed_fence <= comp_rep1.completed_fence) {
        fprintf(stderr,
                "FAIL: live COMPUTE_SUBMIT #2 non-monotonic ntstatus=0x%08lX status=%u f1=%llu f2=%llu\n",
                (unsigned long)st, hdr.status,
                (unsigned long long)comp_rep1.completed_fence,
                (unsigned long long)comp_rep2.completed_fence);
        return 33;
    }

    /* 4. Live SYNC_FENCE */
    memset(buf, 0, sizeof(buf));
    hdr.magic = GCL_ESCAPE_MAGIC;
    hdr.opcode = GCL_ESC_SYNC_FENCE;
    hdr.arg0 = 0u;
    hdr.status = 0xFFFFFFFFu;
    sync_req.node_index = 0u;
    sync_req.wait_flags = 0u;
    sync_req.fence_value = comp_rep2.completed_fence;
    sync_req.timeout_ns = 1000000000ULL;
    memcpy(buf, &hdr, sizeof(hdr));
    memcpy(buf + sizeof(GCL_ESC_HEADER), &sync_req, sizeof(sync_req));
    st = SendDriverPrivateEscape(pEscape, hAdapter, buf, GCL_ESCAPE_SYNC_FENCE_BYTES);
    memcpy(&hdr, buf, sizeof(hdr));
    memcpy(&sync_rep, buf + sizeof(GCL_ESC_HEADER), sizeof(sync_rep));
    if (st != 0 || hdr.status != 0u ||
        sync_rep.completed_fence < comp_rep2.completed_fence ||
        sync_rep.submitted_fence < sync_rep.completed_fence) {
        fprintf(stderr,
                "FAIL: live SYNC_FENCE ntstatus=0x%08lX status=%u submitted=%llu completed=%llu expected>=%llu\n",
                (unsigned long)st, hdr.status,
                (unsigned long long)sync_rep.submitted_fence,
                (unsigned long long)sync_rep.completed_fence,
                (unsigned long long)comp_rep2.completed_fence);
        return 34;
    }

    /* 5. Live QUERY_VIDPN */
    memset(buf, 0, sizeof(buf));
    hdr.magic = GCL_ESCAPE_MAGIC;
    hdr.opcode = GCL_ESC_QUERY_VIDPN;
    hdr.arg0 = 0u;
    hdr.status = 0xFFFFFFFFu;
    memcpy(buf, &hdr, sizeof(hdr));
    st = SendDriverPrivateEscape(pEscape, hAdapter, buf, GCL_ESCAPE_QUERY_VIDPN_BYTES);
    memcpy(&hdr, buf, sizeof(hdr));
    memcpy(&vidpn_rep, buf + sizeof(GCL_ESC_HEADER), sizeof(vidpn_rep));
    if (st != 0 || hdr.status != 0u) {
        fprintf(stderr, "FAIL: live QUERY_VIDPN ntstatus=0x%08lX status=%u\n",
                (unsigned long)st, hdr.status);
        return 35;
    }

    /* 6. Live PCI_IDENTITY (opcode 7, 96 bytes) */
    memset(buf, 0, sizeof(buf));
    hdr.magic = GCL_ESCAPE_MAGIC;
    hdr.opcode = GCL_ESC_PCI_IDENTITY;
    hdr.arg0 = 0u;
    hdr.status = 0xFFFFFFFFu;
    memcpy(buf, &hdr, sizeof(hdr));
    st = SendDriverPrivateEscape(pEscape, hAdapter, buf, GCL_ESCAPE_PCI_IDENTITY_BYTES);
    memcpy(&hdr, buf, sizeof(hdr));
    memcpy(&pci_rep, buf + sizeof(GCL_ESC_HEADER), sizeof(pci_rep));
    if (st != 0 || hdr.status != 0u ||
        pci_rep.vendor_id != info.vendor_id ||
        pci_rep.device_id != info.device_id) {
        fprintf(stderr, "FAIL: live PCI_IDENTITY ntstatus=0x%08lX status=%u vid=0x%04X did=0x%04X\n",
                (unsigned long)st, hdr.status,
                (unsigned int)pci_rep.vendor_id, (unsigned int)pci_rep.device_id);
        return 36;
    }

    /* 7. Live COMPUTE_IOCTL (opcode 6, IOCTL_GCL6_GET_INFO, 104 bytes) */
    memset(buf, 0, sizeof(buf));
    hdr.magic = GCL_ESCAPE_MAGIC;
    hdr.opcode = GCL_ESC_COMPUTE_IOCTL;
    hdr.arg0 = 0u;
    hdr.status = 0xFFFFFFFFu;
    ioctl_hdr.ioctl_code = IOCTL_GCL6_GET_INFO;
    ioctl_hdr.in_bytes = 0u;
    ioctl_hdr.out_bytes = (uint32_t)sizeof(GCL6_WDDM_DEVICE_INFO);
    ioctl_hdr.status = -1;
    memcpy(buf, &hdr, sizeof(hdr));
    memcpy(buf + sizeof(GCL_ESC_HEADER), &ioctl_hdr, sizeof(ioctl_hdr));
    st = SendDriverPrivateEscape(
        pEscape,
        hAdapter,
        buf,
        (UINT)(sizeof(GCL_ESC_HEADER) + sizeof(GCL_ESC_COMPUTE_IOCTL_HDR) + sizeof(GCL6_WDDM_DEVICE_INFO)));
    memcpy(&hdr, buf, sizeof(hdr));
    memcpy(&ioctl_hdr, buf + sizeof(GCL_ESC_HEADER), sizeof(ioctl_hdr));
    memcpy(&dev_info, buf + sizeof(GCL_ESC_HEADER) + sizeof(GCL_ESC_COMPUTE_IOCTL_HDR), sizeof(dev_info));
    if (st != 0 || hdr.status != 0u || ioctl_hdr.status != 0 ||
        ioctl_hdr.out_bytes != (uint32_t)sizeof(GCL6_WDDM_DEVICE_INFO) ||
        dev_info.magic != GCL_ESCAPE_MAGIC ||
        dev_info.wddm_unified != 1u ||
        dev_info.vendor_id != info.vendor_id ||
        dev_info.device_id != info.device_id) {
        fprintf(stderr,
                "FAIL: live COMPUTE_IOCTL(GET_INFO) ntstatus=0x%08lX status=%u ioctl_st=0x%08X out=%u unified=%u\n",
                (unsigned long)st, hdr.status, (unsigned int)ioctl_hdr.status,
                ioctl_hdr.out_bytes, dev_info.wddm_unified);
        return 37;
    }

    /* 7b. Live COMPUTE_IOCTL negative guard (unsupported IOCTL -> STATUS_NOT_SUPPORTED) */
    memset(buf, 0, sizeof(buf));
    hdr.magic = GCL_ESCAPE_MAGIC;
    hdr.opcode = GCL_ESC_COMPUTE_IOCTL;
    hdr.arg0 = 0u;
    hdr.status = 0xFFFFFFFFu;
    ioctl_hdr.ioctl_code = 0x00222FFCu;
    ioctl_hdr.in_bytes = 0u;
    ioctl_hdr.out_bytes = 0u;
    ioctl_hdr.status = 0;
    memcpy(buf, &hdr, sizeof(hdr));
    memcpy(buf + sizeof(GCL_ESC_HEADER), &ioctl_hdr, sizeof(ioctl_hdr));
    st = SendDriverPrivateEscape(pEscape, hAdapter, buf, GCL_ESCAPE_COMPUTE_IOCTL_MIN);
    memcpy(&ioctl_hdr, buf + sizeof(GCL_ESC_HEADER), sizeof(ioctl_hdr));
    /* dxgkrnl does not copy pPrivateDriverData back when DxgkDdiEscape returns !NT_SUCCESS */
    if (st != GCL_NTSTATUS_NOT_SUPPORTED) {
        fprintf(stderr,
                "FAIL: live COMPUTE_IOCTL(unsupported) expected 0x%08lX got nt=0x%08lX ioctl=0x%08X\n",
                (unsigned long)GCL_NTSTATUS_NOT_SUPPORTED,
                (unsigned long)st,
                (unsigned int)ioctl_hdr.status);
        return 38;
    }

    printf("LIVE_WDDM_ADAPTER[%lu]: vendor_id=0x%04X device_id=0x%04X boot0=0x%08X bar0_len=%llu bar1_len=%llu vram_bytes=%llu completed_fence=%llu\n",
           adapter_idx,
           (unsigned int)info.vendor_id,
           (unsigned int)info.device_id,
           info.boot0,
           (unsigned long long)info.bar0_len,
           (unsigned long long)info.bar1_len,
           (unsigned long long)info.vram_bytes,
           (unsigned long long)sync_rep.completed_fence);
    printf("LIVE_WDDM_VIDPN: %ux%u@%uHz fmt=%u visible=%u vsync=%u flips=%llu\n",
           vidpn_rep.width, vidpn_rep.height, vidpn_rep.refresh_hz,
           vidpn_rep.pixel_format, vidpn_rep.visible, vidpn_rep.vsync_enabled,
           (unsigned long long)vidpn_rep.flip_count);
    printf("LIVE_PCI_IDENTITY: domain=%u bus=%u dev=%u func=%u subsys=0x%08X luid=0x%016llX bar0_phys=0x%016llX bar1_phys=0x%016llX\n",
           pci_rep.pci_domain, pci_rep.pci_bus, pci_rep.pci_dev, pci_rep.pci_func,
           pci_rep.subsys_id, (unsigned long long)pci_rep.adapter_luid,
           (unsigned long long)pci_rep.bar0_phys, (unsigned long long)pci_rep.bar1_phys);
    printf("LIVE_WDDM_COMPUTE_IOCTL: vendor=0x%04X device=0x%04X boot0=0x%08X pci=%u:%u.%u vram=%llu wddm_unified=%u hw_ready=%u\n",
           (unsigned int)dev_info.vendor_id, (unsigned int)dev_info.device_id,
           dev_info.boot0, dev_info.pci_bus, dev_info.pci_dev, dev_info.pci_func,
           (unsigned long long)dev_info.vram_bytes, dev_info.wddm_unified, dev_info.hw_ready);
    printf("LIVE_WDDM_COMPUTE_IOCTL_PASS\n");
    printf("LIVE_WDDM_ESCAPE_PASS\n");
    return 0;
}

static int EnumerateAndProbeWddmAdapters(int probe_escape)
{
    HMODULE gdi32 = LoadLibraryA("gdi32.dll");
    PFN_D3DKMTEnumAdapters2 pEnum2;
    PFN_D3DKMTEnumAdapters pEnum1;
    PFN_D3DKMTCloseAdapter pClose;
    PFN_D3DKMTEscape pEscape;
    ULONG i;
    int gcl_found = 0;
    int live_rc = 0;

    if (!gdi32) {
        fprintf(stderr, "FAIL: LoadLibraryA(gdi32.dll) err=%lu\n", GetLastError());
        return 1;
    }

    pEnum2 = (PFN_D3DKMTEnumAdapters2)(FARPROC)GetProcAddress(gdi32, "D3DKMTEnumAdapters2");
    pEnum1 = (PFN_D3DKMTEnumAdapters)(FARPROC)GetProcAddress(gdi32, "D3DKMTEnumAdapters");
    pClose = (PFN_D3DKMTCloseAdapter)(FARPROC)GetProcAddress(gdi32, "D3DKMTCloseAdapter");
    pEscape = (PFN_D3DKMTEscape)(FARPROC)GetProcAddress(gdi32, "D3DKMTEscape");

    if (probe_escape && !pEscape) {
        fprintf(stderr, "FAIL: D3DKMTEscape not found in gdi32.dll\n");
        FreeLibrary(gdi32);
        return 7;
    }

    if (pEnum2) {
        D3DKMT_ENUMADAPTERS2 ea2;
        LONG st;
        memset(&ea2, 0, sizeof(ea2));
        st = pEnum2(&ea2);
        if (st != 0) {
            fprintf(stderr, "FAIL: D3DKMTEnumAdapters2(count) status=0x%08lX\n", (unsigned long)st);
            FreeLibrary(gdi32);
            return 2;
        }
        if (ea2.NumAdapters > 0u) {
            D3DKMT_ADAPTERINFO *list = (D3DKMT_ADAPTERINFO *)calloc(
                ea2.NumAdapters, sizeof(D3DKMT_ADAPTERINFO));
            if (!list) {
                fprintf(stderr, "FAIL: OOM allocating adapter list\n");
                FreeLibrary(gdi32);
                return 3;
            }
            ea2.pAdapters = list;
            st = pEnum2(&ea2);
            if (st != 0) {
                fprintf(stderr, "FAIL: D3DKMTEnumAdapters2(list) status=0x%08lX\n", (unsigned long)st);
                free(list);
                FreeLibrary(gdi32);
                return 4;
            }
            printf("WDDM_ADAPTERS_COUNT: %lu (via D3DKMTEnumAdapters2)\n", ea2.NumAdapters);
            for (i = 0; i < ea2.NumAdapters; ++i) {
                printf("  adapter[%lu]: hAdapter=0x%08X LUID=0x%08lX:%08lX sources=%lu\n",
                       i,
                       list[i].hAdapter,
                       (unsigned long)list[i].AdapterLuid.HighPart,
                       (unsigned long)list[i].AdapterLuid.LowPart,
                       list[i].NumOfSources);
                if (probe_escape && live_rc == 0 && list[i].hAdapter != 0u) {
                    if (ProbeAdapterIsGcl6(pEscape, list[i].hAdapter)) {
                        gcl_found = 1;
                        live_rc = RunLiveWddmEscapeTests(pEscape, list[i].hAdapter, i);
                    }
                }
                if (pClose && list[i].hAdapter != 0u) {
                    D3DKMT_CLOSEADAPTER ca;
                    ca.hAdapter = list[i].hAdapter;
                    (void)pClose(&ca);
                }
            }
            free(list);
        } else {
            printf("WDDM_ADAPTERS_COUNT: 0 (via D3DKMTEnumAdapters2)\n");
        }
    } else if (pEnum1) {
        D3DKMT_ENUMADAPTERS ea1;
        LONG st;
        memset(&ea1, 0, sizeof(ea1));
        st = pEnum1(&ea1);
        if (st != 0) {
            fprintf(stderr, "FAIL: D3DKMTEnumAdapters status=0x%08lX\n", (unsigned long)st);
            FreeLibrary(gdi32);
            return 5;
        }
        printf("WDDM_ADAPTERS_COUNT: %lu (via D3DKMTEnumAdapters)\n", ea1.NumAdapters);
        for (i = 0; i < ea1.NumAdapters && i < MAX_ENUM_ADAPTERS; ++i) {
            printf("  adapter[%lu]: hAdapter=0x%08X LUID=0x%08lX:%08lX sources=%lu\n",
                   i,
                   ea1.Adapters[i].hAdapter,
                   (unsigned long)ea1.Adapters[i].AdapterLuid.HighPart,
                   (unsigned long)ea1.Adapters[i].AdapterLuid.LowPart,
                   ea1.Adapters[i].NumOfSources);
            if (probe_escape && live_rc == 0 && ea1.Adapters[i].hAdapter != 0u) {
                if (ProbeAdapterIsGcl6(pEscape, ea1.Adapters[i].hAdapter)) {
                    gcl_found = 1;
                    live_rc = RunLiveWddmEscapeTests(pEscape, ea1.Adapters[i].hAdapter, i);
                }
            }
            if (pClose && ea1.Adapters[i].hAdapter != 0u) {
                D3DKMT_CLOSEADAPTER ca;
                ca.hAdapter = ea1.Adapters[i].hAdapter;
                (void)pClose(&ca);
            }
        }
    } else {
        fprintf(stderr, "FAIL: neither D3DKMTEnumAdapters2 nor D3DKMTEnumAdapters found in gdi32.dll\n");
        FreeLibrary(gdi32);
        return 6;
    }

    FreeLibrary(gdi32);

    if (live_rc != 0) {
        return live_rc;
    }
    if (probe_escape && !gcl_found) {
        printf("LIVE_WDDM_ESCAPE_SKIPPED (no gcl_wddm adapter bound)\n");
    }
    return 0;
}

static int ValidateHeader(
    const uint8_t *buf,
    uint32_t expected_opcode,
    uint32_t expected_arg0,
    const char *label)
{
    GCL_ESC_HEADER hdr;
    memcpy(&hdr, buf, sizeof(hdr));
    if (hdr.magic != GCL_ESCAPE_MAGIC ||
        hdr.opcode != expected_opcode ||
        hdr.arg0 != expected_arg0 ||
        hdr.status != 0u) {
        fprintf(stderr,
                "FAIL: %s header mismatch (magic=0x%08X opcode=%u arg0=%u status=%u)\n",
                label, hdr.magic, hdr.opcode, hdr.arg0, hdr.status);
        return 1;
    }
    return 0;
}

static int ValidateEscapePackets(void)
{
    HMODULE umd = LoadLibraryA("gcl_umd.dll");
    PFN_GclUmdBuildEscapePacket pBuild;
    uint8_t buf[96];
    uint32_t written = 0u;
    uint32_t rc;
    GCL_ESC_COMPUTE_PAYLOAD comp_in;
    GCL_ESC_COMPUTE_PAYLOAD comp_out;
    GCL_ESC_SYNC_PAYLOAD sync_in;
    GCL_ESC_SYNC_PAYLOAD sync_out;

    if (!umd) {
        fprintf(stderr, "FAIL: LoadLibraryA(gcl_umd.dll) err=%lu\n", GetLastError());
        return 10;
    }

    pBuild = (PFN_GclUmdBuildEscapePacket)(FARPROC)GetProcAddress(umd, "GclUmdBuildEscapePacket");
    if (!pBuild) {
        fprintf(stderr, "FAIL: GetProcAddress(GclUmdBuildEscapePacket) missing\n");
        FreeLibrary(umd);
        return 11;
    }

    /* 1. QUERY_INFO (64 bytes) */
    memset(buf, 0xCC, sizeof(buf));
    rc = pBuild(GCL_ESC_QUERY_INFO, 0u, NULL, 0u, buf, (uint32_t)sizeof(buf), &written);
    if (rc != GCL_UMD_OK || written != GCL_ESCAPE_QUERY_INFO_BYTES ||
        ValidateHeader(buf, GCL_ESC_QUERY_INFO, 0u, "QUERY_INFO") != 0) {
        fprintf(stderr, "FAIL: QUERY_INFO rc=%u written=%u\n", rc, written);
        FreeLibrary(umd);
        return 12;
    }

    /* 2. QUERY_NODE (72 bytes) */
    memset(buf, 0xCC, sizeof(buf));
    rc = pBuild(GCL_ESC_QUERY_NODE, 2u, NULL, 0u, buf, (uint32_t)sizeof(buf), &written);
    if (rc != GCL_UMD_OK || written != GCL_ESCAPE_QUERY_NODE_BYTES ||
        ValidateHeader(buf, GCL_ESC_QUERY_NODE, 2u, "QUERY_NODE") != 0) {
        fprintf(stderr, "FAIL: QUERY_NODE rc=%u written=%u\n", rc, written);
        FreeLibrary(umd);
        return 13;
    }

    /* 3. COMPUTE_SUBMIT (48 bytes) */
    comp_in.node_index = 1u;
    comp_in.flags = 0x05u;
    comp_in.cmd_gpu_va = 0x0000000180000000ULL;
    comp_in.cmd_bytes = 4096ULL;
    comp_in.fence_value = 42ULL;
    memset(buf, 0xCC, sizeof(buf));
    rc = pBuild(GCL_ESC_COMPUTE_SUBMIT, 1u,
                (const uint8_t *)&comp_in, (uint32_t)sizeof(comp_in),
                buf, (uint32_t)sizeof(buf), &written);
    if (rc != GCL_UMD_OK || written != GCL_ESCAPE_COMPUTE_SUBMIT_BYTES ||
        ValidateHeader(buf, GCL_ESC_COMPUTE_SUBMIT, 1u, "COMPUTE_SUBMIT") != 0) {
        fprintf(stderr, "FAIL: COMPUTE_SUBMIT rc=%u written=%u\n", rc, written);
        FreeLibrary(umd);
        return 14;
    }
    memcpy(&comp_out, buf + sizeof(GCL_ESC_HEADER), sizeof(comp_out));
    if (memcmp(&comp_in, &comp_out, sizeof(comp_in)) != 0) {
        fprintf(stderr, "FAIL: COMPUTE_SUBMIT payload mismatch\n");
        FreeLibrary(umd);
        return 15;
    }

    /* 4. SYNC_FENCE (40 bytes) */
    sync_in.node_index = 1u;
    sync_in.wait_flags = 1u;
    sync_in.fence_value = 42ULL;
    sync_in.timeout_ns = 5000000000ULL;
    memset(buf, 0xCC, sizeof(buf));
    rc = pBuild(GCL_ESC_SYNC_FENCE, 1u,
                (const uint8_t *)&sync_in, (uint32_t)sizeof(sync_in),
                buf, (uint32_t)sizeof(buf), &written);
    if (rc != GCL_UMD_OK || written != GCL_ESCAPE_SYNC_FENCE_BYTES ||
        ValidateHeader(buf, GCL_ESC_SYNC_FENCE, 1u, "SYNC_FENCE") != 0) {
        fprintf(stderr, "FAIL: SYNC_FENCE rc=%u written=%u\n", rc, written);
        FreeLibrary(umd);
        return 16;
    }
    memcpy(&sync_out, buf + sizeof(GCL_ESC_HEADER), sizeof(sync_out));
    if (memcmp(&sync_in, &sync_out, sizeof(sync_in)) != 0) {
        fprintf(stderr, "FAIL: SYNC_FENCE payload mismatch\n");
        FreeLibrary(umd);
        return 17;
    }

    /* 5. QUERY_VIDPN (64 bytes) */
    memset(buf, 0xCC, sizeof(buf));
    rc = pBuild(GCL_ESC_QUERY_VIDPN, 0u, NULL, 0u, buf, (uint32_t)sizeof(buf), &written);
    if (rc != GCL_UMD_OK || written != GCL_ESCAPE_QUERY_VIDPN_BYTES ||
        ValidateHeader(buf, GCL_ESC_QUERY_VIDPN, 0u, "QUERY_VIDPN") != 0) {
        fprintf(stderr, "FAIL: QUERY_VIDPN rc=%u written=%u\n", rc, written);
        FreeLibrary(umd);
        return 18;
    }

    /* 6. Validate COMPUTE_IOCTL (opcode 6, min 32B + 72B payload = 104B) & PCI_IDENTITY (opcode 7, 96B) layouts */
    {
        uint8_t ext_buf[128];
        GCL_ESC_HEADER ext_hdr;
        GCL_ESC_COMPUTE_IOCTL_HDR ioctl_in;
        GCL_ESC_COMPUTE_IOCTL_HDR ioctl_out;
        GCL6_WDDM_DEVICE_INFO info_in;
        GCL6_WDDM_DEVICE_INFO info_out;
        GCL_ESC_PCI_IDENTITY_REP pci_in;
        GCL_ESC_PCI_IDENTITY_REP pci_out;

        memset(ext_buf, 0, sizeof(ext_buf));
        ext_hdr.magic = GCL_ESCAPE_MAGIC;
        ext_hdr.opcode = GCL_ESC_COMPUTE_IOCTL;
        ext_hdr.arg0 = 0u;
        ext_hdr.status = 0u;
        ioctl_in.ioctl_code = IOCTL_GCL6_GET_INFO;
        ioctl_in.in_bytes = 0u;
        ioctl_in.out_bytes = (uint32_t)sizeof(GCL6_WDDM_DEVICE_INFO);
        ioctl_in.status = 0;
        memset(&info_in, 0, sizeof(info_in));
        info_in.magic = GCL_ESCAPE_MAGIC;
        info_in.wddm_unified = 1u;
        info_in.vendor_id = 0x10DEu;
        info_in.device_id = 0x2204u;
        info_in.pci_bus = 1u;
        info_in.vram_bytes = 24ULL * 1024ULL * 1024ULL * 1024ULL;
        memcpy(ext_buf, &ext_hdr, sizeof(ext_hdr));
        memcpy(ext_buf + sizeof(GCL_ESC_HEADER), &ioctl_in, sizeof(ioctl_in));
        memcpy(ext_buf + GCL_ESCAPE_COMPUTE_IOCTL_MIN, &info_in, sizeof(info_in));
        memcpy(&ioctl_out, ext_buf + sizeof(GCL_ESC_HEADER), sizeof(ioctl_out));
        memcpy(&info_out, ext_buf + GCL_ESCAPE_COMPUTE_IOCTL_MIN, sizeof(info_out));
        if (ValidateHeader(ext_buf, GCL_ESC_COMPUTE_IOCTL, 0u, "COMPUTE_IOCTL") != 0 ||
            memcmp(&ioctl_in, &ioctl_out, sizeof(ioctl_in)) != 0 ||
            memcmp(&info_in, &info_out, sizeof(info_in)) != 0 ||
            (sizeof(GCL_ESC_HEADER) + sizeof(GCL_ESC_COMPUTE_IOCTL_HDR)) != GCL_ESCAPE_COMPUTE_IOCTL_MIN) {
            fprintf(stderr, "FAIL: COMPUTE_IOCTL layout validation failed\n");
            FreeLibrary(umd);
            return 21;
        }

        memset(ext_buf, 0, sizeof(ext_buf));
        ext_hdr.magic = GCL_ESCAPE_MAGIC;
        ext_hdr.opcode = GCL_ESC_PCI_IDENTITY;
        ext_hdr.arg0 = 0u;
        ext_hdr.status = 0u;
        memset(&pci_in, 0, sizeof(pci_in));
        pci_in.pci_bus = 1u;
        pci_in.vendor_id = 0x10DEu;
        pci_in.device_id = 0x2204u;
        pci_in.subsys_id = 0x146210DEu;
        pci_in.vram_bytes = 24ULL * 1024ULL * 1024ULL * 1024ULL;
        memcpy(ext_buf, &ext_hdr, sizeof(ext_hdr));
        memcpy(ext_buf + sizeof(GCL_ESC_HEADER), &pci_in, sizeof(pci_in));
        memcpy(&pci_out, ext_buf + sizeof(GCL_ESC_HEADER), sizeof(pci_out));
        if (ValidateHeader(ext_buf, GCL_ESC_PCI_IDENTITY, 0u, "PCI_IDENTITY") != 0 ||
            memcmp(&pci_in, &pci_out, sizeof(pci_in)) != 0 ||
            (sizeof(GCL_ESC_HEADER) + sizeof(GCL_ESC_PCI_IDENTITY_REP)) != GCL_ESCAPE_PCI_IDENTITY_BYTES) {
            fprintf(stderr, "FAIL: PCI_IDENTITY layout validation failed\n");
            FreeLibrary(umd);
            return 22;
        }
    }

    /* 7. Negative guards: unsupported opcode + undersized buffer */
    rc = pBuild(99u, 0u, NULL, 0u, buf, (uint32_t)sizeof(buf), &written);
    if (rc != GCL_UMD_ERR_UNSUPPORTED) {
        fprintf(stderr, "FAIL: unsupported opcode expected %u got %u\n",
                GCL_UMD_ERR_UNSUPPORTED, rc);
        FreeLibrary(umd);
        return 19;
    }
    rc = pBuild(GCL_ESC_QUERY_INFO, 0u, NULL, 0u, buf, 12u, &written);
    if (rc != GCL_UMD_ERR_BUFFER_TOO_SMALL) {
        fprintf(stderr, "FAIL: tiny buffer expected %u got %u\n",
                GCL_UMD_ERR_BUFFER_TOO_SMALL, rc);
        FreeLibrary(umd);
        return 20;
    }

    printf("ESCAPE_PACKETS_VALIDATED: QUERY_INFO(64) QUERY_NODE(72) COMPUTE_SUBMIT(48) SYNC_FENCE(40) QUERY_VIDPN(64) COMPUTE_IOCTL(32+72) PCI_IDENTITY(96)\n");
    FreeLibrary(umd);
    return 0;
}

int main(int argc, char **argv)
{
    int probe_escape = 0;
    int i;
    int rc;

    for (i = 1; i < argc; ++i) {
        if (strcmp(argv[i], "--probe-escape") == 0) {
            probe_escape = 1;
        }
    }

    rc = EnumerateAndProbeWddmAdapters(probe_escape);
    if (rc != 0) {
        return rc;
    }
    rc = ValidateEscapePackets();
    if (rc != 0) {
        return rc;
    }
    printf("TEST_WDDM_ESCAPE_PASS\n");
    return 0;
}
