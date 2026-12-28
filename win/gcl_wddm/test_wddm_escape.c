/* SPDX-License-Identifier: GPL-2.0-only */
/*
 * test_wddm_escape.c -- User-mode WDDM adapter enumeration & GCL6 escape packet validator
 *
 * Dynamically loads gdi32.dll!D3DKMTEnumAdapters2 (with D3DKMTEnumAdapters fallback)
 * to enumerate live WDDM adapters on the host, and loads gcl_umd.dll!GclUmdBuildEscapePacket
 * to build and validate QUERY_INFO, QUERY_NODE, COMPUTE_SUBMIT, SYNC_FENCE, and QUERY_VIDPN
 * escape packets.
 */

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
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

#define GCL_ESCAPE_QUERY_INFO_BYTES     64u
#define GCL_ESCAPE_QUERY_NODE_BYTES     72u
#define GCL_ESCAPE_COMPUTE_SUBMIT_BYTES 48u
#define GCL_ESCAPE_SYNC_FENCE_BYTES     40u
#define GCL_ESCAPE_QUERY_VIDPN_BYTES    64u

#define GCL_UMD_OK                      0u
#define GCL_UMD_ERR_UNSUPPORTED         3u
#define GCL_UMD_ERR_BUFFER_TOO_SMALL    4u

#define MAX_ENUM_ADAPTERS               16u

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

typedef LONG (WINAPI *PFN_D3DKMTEnumAdapters2)(D3DKMT_ENUMADAPTERS2 *pData);
typedef LONG (WINAPI *PFN_D3DKMTEnumAdapters)(D3DKMT_ENUMADAPTERS *pData);
typedef LONG (WINAPI *PFN_D3DKMTCloseAdapter)(const D3DKMT_CLOSEADAPTER *pData);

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

typedef struct _GCL_ESC_COMPUTE_PAYLOAD {
    uint32_t node_index;
    uint32_t flags;
    uint64_t cmd_gpu_va;
    uint64_t cmd_bytes;
    uint64_t fence_value;
} GCL_ESC_COMPUTE_PAYLOAD;

typedef struct _GCL_ESC_SYNC_PAYLOAD {
    uint32_t node_index;
    uint32_t wait_flags;
    uint64_t fence_value;
    uint64_t timeout_ns;
} GCL_ESC_SYNC_PAYLOAD;

static int EnumerateWddmAdapters(void)
{
    HMODULE gdi32 = LoadLibraryA("gdi32.dll");
    PFN_D3DKMTEnumAdapters2 pEnum2;
    PFN_D3DKMTEnumAdapters pEnum1;
    PFN_D3DKMTCloseAdapter pClose;
    ULONG i;

    if (!gdi32) {
        fprintf(stderr, "FAIL: LoadLibraryA(gdi32.dll) err=%lu\n", GetLastError());
        return 1;
    }

    pEnum2 = (PFN_D3DKMTEnumAdapters2)(FARPROC)GetProcAddress(gdi32, "D3DKMTEnumAdapters2");
    pEnum1 = (PFN_D3DKMTEnumAdapters)(FARPROC)GetProcAddress(gdi32, "D3DKMTEnumAdapters");
    pClose = (PFN_D3DKMTCloseAdapter)(FARPROC)GetProcAddress(gdi32, "D3DKMTCloseAdapter");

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

    /* 6. Negative guards: unsupported opcode + undersized buffer */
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

    printf("ESCAPE_PACKETS_VALIDATED: QUERY_INFO(64) QUERY_NODE(72) COMPUTE_SUBMIT(48) SYNC_FENCE(40) QUERY_VIDPN(64)\n");
    FreeLibrary(umd);
    return 0;
}

int main(void)
{
    int rc = EnumerateWddmAdapters();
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
