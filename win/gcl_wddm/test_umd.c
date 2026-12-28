/*
 * test_umd.c -- Smoke & integration test for win/gcl_wddm/gcl_umd.dll
 */

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef struct GclUmdAdapterCaps {
    uint32_t vendor_id;
    uint32_t device_id;
    uint32_t arch_family;
    uint32_t api_version;
    uint32_t wddm_version;
    uint32_t d3d_feature_level;
    uint32_t shader_model;
    uint32_t max_texture_2d_dim;
    uint32_t max_texture_3d_dim;
    uint32_t node_count;
    uint32_t flags;
    uint32_t reserved;
    uint64_t max_buffer_bytes;
    uint64_t vram_bytes;
    uint64_t shared_sysmem_bytes;
} GclUmdAdapterCaps;

typedef struct GclUmdResourceDesc {
    uint32_t kind;
    uint32_t format;
    uint32_t width;
    uint32_t height;
    uint32_t depth_or_array;
    uint32_t mip_levels;
    uint32_t sample_count;
    uint32_t heap_type;
} GclUmdResourceDesc;

typedef struct GclUmdResourceLayout {
    uint32_t row_pitch_bytes;
    uint32_t resolved_mip_levels;
    uint32_t plane_count;
    uint32_t bytes_per_pixel;
    uint32_t valid;
    uint32_t reserved;
    uint64_t slice_pitch_bytes;
    uint64_t mip0_bytes;
    uint64_t uv_plane_offset_bytes;
    uint64_t total_unaligned_bytes;
    uint64_t aligned_size_bytes;
    uint64_t alignment_bytes;
} GclUmdResourceLayout;

typedef struct GCL_D3D_HADAPTER {
    void *pDrvPrivate;
} GCL_D3D_HADAPTER;

typedef HRESULT (APIENTRY *PFN_GCL_CLOSE_ADAPTER)(GCL_D3D_HADAPTER hAdapter);
typedef HRESULT (APIENTRY *PFN_GCL_GET_CAPS)(GCL_D3D_HADAPTER hAdapter, GclUmdAdapterCaps *pCaps);

typedef struct GCL_D3D_ADAPTERFUNCS {
    PFN_GCL_GET_CAPS      pfnGetCaps;
    PFN_GCL_CLOSE_ADAPTER pfnCloseAdapter;
} GCL_D3D_ADAPTERFUNCS;

typedef struct GCL_D3D_OPENADAPTER_ARGS {
    GCL_D3D_HADAPTER      hRTAdapter;
    GCL_D3D_HADAPTER      hAdapter;
    uint32_t              Interface;
    uint32_t              Version;
    const void           *pAdapterCallbacks;
    GCL_D3D_ADAPTERFUNCS *pAdapterFuncs;
} GCL_D3D_OPENADAPTER_ARGS;

typedef HRESULT (APIENTRY *PFN_OPEN_ADAPTER)(GCL_D3D_OPENADAPTER_ARGS *pOpenData);
typedef uint32_t (APIENTRY *PFN_BUILD_ESCAPE)(
    uint32_t opcode, uint32_t arg0,
    const uint8_t *payload_ptr, uint32_t payload_len,
    uint8_t *out_buf, uint32_t out_cap, uint32_t *out_written);
typedef uint32_t (APIENTRY *PFN_PLAN_RESOURCE)(
    const GclUmdResourceDesc *desc, GclUmdResourceLayout *out_layout);

int main(void)
{
    HMODULE mod = LoadLibraryA("gcl_umd.dll");
    if (!mod) {
        fprintf(stderr, "FAIL: LoadLibraryA(gcl_umd.dll) err=%lu\n", GetLastError());
        return 1;
    }

    PFN_OPEN_ADAPTER pOpen9    = (PFN_OPEN_ADAPTER)GetProcAddress(mod, "OpenAdapter");
    PFN_OPEN_ADAPTER pOpen10   = (PFN_OPEN_ADAPTER)GetProcAddress(mod, "OpenAdapter10");
    PFN_OPEN_ADAPTER pOpen10_2 = (PFN_OPEN_ADAPTER)GetProcAddress(mod, "OpenAdapter10_2");
    PFN_OPEN_ADAPTER pOpen12   = (PFN_OPEN_ADAPTER)GetProcAddress(mod, "OpenAdapter12");
    PFN_BUILD_ESCAPE pEscape   = (PFN_BUILD_ESCAPE)GetProcAddress(mod, "GclUmdBuildEscapePacket");
    PFN_PLAN_RESOURCE pPlan    = (PFN_PLAN_RESOURCE)GetProcAddress(mod, "GclUmdPlanResource");

    if (!pOpen9 || !pOpen10 || !pOpen10_2 || !pOpen12 || !pEscape || !pPlan) {
        fprintf(stderr, "FAIL: missing required export(s)\n");
        FreeLibrary(mod);
        return 2;
    }

    /* 1. Test OpenAdapter10_2 (D3D11) */
    GCL_D3D_ADAPTERFUNCS funcs11 = {0};
    GCL_D3D_OPENADAPTER_ARGS args11 = {0};
    args11.Interface = 11;
    args11.pAdapterFuncs = &funcs11;
    if (FAILED(pOpen10_2(&args11)) || !args11.hAdapter.pDrvPrivate || !funcs11.pfnGetCaps || !funcs11.pfnCloseAdapter) {
        fprintf(stderr, "FAIL: OpenAdapter10_2\n");
        return 3;
    }
    GclUmdAdapterCaps caps11 = {0};
    if (FAILED(funcs11.pfnGetCaps(args11.hAdapter, &caps11)) || caps11.d3d_feature_level != 0xB100u) {
        fprintf(stderr, "FAIL: OpenAdapter10_2 GetCaps fl=0x%X\n", caps11.d3d_feature_level);
        return 4;
    }
    if (FAILED(funcs11.pfnCloseAdapter(args11.hAdapter))) {
        fprintf(stderr, "FAIL: OpenAdapter10_2 CloseAdapter\n");
        return 5;
    }

    /* 2. Test OpenAdapter12 (D3D12) */
    GCL_D3D_ADAPTERFUNCS funcs12 = {0};
    GCL_D3D_OPENADAPTER_ARGS args12 = {0};
    args12.Interface = 12;
    args12.pAdapterFuncs = &funcs12;
    if (FAILED(pOpen12(&args12)) || !args12.hAdapter.pDrvPrivate) {
        fprintf(stderr, "FAIL: OpenAdapter12\n");
        return 6;
    }
    GclUmdAdapterCaps caps12 = {0};
    if (FAILED(funcs12.pfnGetCaps(args12.hAdapter, &caps12)) || caps12.d3d_feature_level != 0xC200u) {
        fprintf(stderr, "FAIL: OpenAdapter12 GetCaps fl=0x%X\n", caps12.d3d_feature_level);
        return 7;
    }
    if (FAILED(funcs12.pfnCloseAdapter(args12.hAdapter))) {
        fprintf(stderr, "FAIL: OpenAdapter12 CloseAdapter\n");
        return 8;
    }

    /* 3. Test GclUmdPlanResource (RGBA8 1920x1080 + NV12 3840x2160) */
    GclUmdResourceDesc desc_rgba = { 3u, 1u, 1920u, 1080u, 1u, 1u, 1u, 0u };
    GclUmdResourceLayout lay_rgba = {0};
    if (pPlan(&desc_rgba, &lay_rgba) != 0u || lay_rgba.row_pitch_bytes != 7680u || (lay_rgba.aligned_size_bytes % 65536u) != 0u) {
        fprintf(stderr, "FAIL: GclUmdPlanResource RGBA8\n");
        return 9;
    }

    GclUmdResourceDesc desc_nv12 = { 3u, 7u, 3840u, 2160u, 1u, 1u, 1u, 0u };
    GclUmdResourceLayout lay_nv12 = {0};
    if (pPlan(&desc_nv12, &lay_nv12) != 0u || lay_nv12.plane_count != 2u || lay_nv12.uv_plane_offset_bytes != 3840ull * 2160ull) {
        fprintf(stderr, "FAIL: GclUmdPlanResource NV12\n");
        return 10;
    }

    /* 4. Test GclUmdBuildEscapePacket ('GCL6' QUERY_INFO + COMPUTE_SUBMIT) */
    uint8_t esc_buf[72];
    uint32_t written = 0;
    if (pEscape(1u, 0u, NULL, 0u, esc_buf, sizeof(esc_buf), &written) != 0u || written != 64u) {
        fprintf(stderr, "FAIL: GclUmdBuildEscapePacket QUERY_INFO written=%u\n", written);
        return 11;
    }
    if (memcmp(esc_buf, "GCL6", 4) != 0) {
        fprintf(stderr, "FAIL: GclUmdBuildEscapePacket magic mismatch\n");
        return 12;
    }

    uint8_t submit_payload[32];
    memset(submit_payload, 0, sizeof(submit_payload));
    if (pEscape(3u, 1u, submit_payload, sizeof(submit_payload), esc_buf, sizeof(esc_buf), &written) != 0u || written != 48u) {
        fprintf(stderr, "FAIL: GclUmdBuildEscapePacket COMPUTE_SUBMIT written=%u\n", written);
        return 13;
    }

    FreeLibrary(mod);
    printf("TEST_UMD_PASS\n");
    return 0;
}
