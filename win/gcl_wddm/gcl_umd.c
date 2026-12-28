/*
 * gcl_umd.c -- GCL6 Universal WDDM 3.x User-Mode Display Driver (UMD) DLL wrapper
 *
 * Wraps the standalone #![no_std] Rust core (`gcl_umd_rs.lib`) and exposes
 * WDDM D3D9/10/11/12 OpenAdapter entrypoints plus resource & escape planners.
 */

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdint.h>
#include <stddef.h>

#define GCL_UMD_OK                  0u
#define GCL_UMD_API_D3D9            9u
#define GCL_UMD_API_D3D10          10u
#define GCL_UMD_API_D3D10_2        11u
#define GCL_UMD_API_D3D12          12u

#define GCL_PCI_VENDOR_NVIDIA  0x10DEu
#define GCL_DEFAULT_DEVICE_ID  0x2684u
#define GCL_DEFAULT_VRAM_GIB       24u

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

/* Rust staticlib FFI (`gcl_umd_rs.lib`) */
extern uint32_t gcl_umd_rs_open_adapter(
    uint32_t api_version,
    uint32_t vendor_id,
    uint32_t device_id,
    uint32_t vram_gib,
    uint64_t *out_handle,
    GclUmdAdapterCaps *out_caps);

extern uint32_t gcl_umd_rs_close_adapter(uint64_t handle);

extern uint32_t gcl_umd_rs_query_adapter_caps(
    uint64_t handle,
    GclUmdAdapterCaps *out_caps);

extern uint32_t gcl_umd_rs_plan_resource(
    const GclUmdResourceDesc *desc,
    GclUmdResourceLayout *out_layout);

extern uint32_t gcl_umd_rs_build_escape_packet(
    uint32_t opcode,
    uint32_t arg0,
    const uint8_t *payload_ptr,
    uint32_t payload_len,
    uint8_t *out_buf,
    uint32_t out_cap,
    uint32_t *out_written);

/* WDDM-compatible OpenAdapter handle/function-table layout */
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

static HRESULT APIENTRY GclAdapterGetCaps(GCL_D3D_HADAPTER hAdapter, GclUmdAdapterCaps *pCaps)
{
    uint64_t handle = (uint64_t)(uintptr_t)hAdapter.pDrvPrivate;
    if (!pCaps || handle == 0) {
        return E_INVALIDARG;
    }
    return (gcl_umd_rs_query_adapter_caps(handle, pCaps) == GCL_UMD_OK) ? S_OK : E_FAIL;
}

static HRESULT APIENTRY GclAdapterClose(GCL_D3D_HADAPTER hAdapter)
{
    uint64_t handle = (uint64_t)(uintptr_t)hAdapter.pDrvPrivate;
    if (handle == 0) {
        return E_INVALIDARG;
    }
    return (gcl_umd_rs_close_adapter(handle) == GCL_UMD_OK) ? S_OK : E_FAIL;
}

static HRESULT GclOpenAdapterCommon(uint32_t api_version, GCL_D3D_OPENADAPTER_ARGS *pOpenData)
{
    uint64_t handle = 0;
    GclUmdAdapterCaps caps;
    uint32_t rc;

    if (!pOpenData) {
        return E_INVALIDARG;
    }

    rc = gcl_umd_rs_open_adapter(
        api_version,
        GCL_PCI_VENDOR_NVIDIA,
        GCL_DEFAULT_DEVICE_ID,
        GCL_DEFAULT_VRAM_GIB,
        &handle,
        &caps);
    if (rc != GCL_UMD_OK) {
        return E_FAIL;
    }

    pOpenData->hAdapter.pDrvPrivate = (void *)(uintptr_t)handle;
    if (pOpenData->pAdapterFuncs) {
        pOpenData->pAdapterFuncs->pfnGetCaps = GclAdapterGetCaps;
        pOpenData->pAdapterFuncs->pfnCloseAdapter = GclAdapterClose;
    }
    return S_OK;
}

HRESULT APIENTRY OpenAdapter(GCL_D3D_OPENADAPTER_ARGS *pOpenData)
{
    return GclOpenAdapterCommon(GCL_UMD_API_D3D9, pOpenData);
}

HRESULT APIENTRY OpenAdapter10(GCL_D3D_OPENADAPTER_ARGS *pOpenData)
{
    return GclOpenAdapterCommon(GCL_UMD_API_D3D10, pOpenData);
}

HRESULT APIENTRY OpenAdapter10_2(GCL_D3D_OPENADAPTER_ARGS *pOpenData)
{
    return GclOpenAdapterCommon(GCL_UMD_API_D3D10_2, pOpenData);
}

HRESULT APIENTRY OpenAdapter12(GCL_D3D_OPENADAPTER_ARGS *pOpenData)
{
    return GclOpenAdapterCommon(GCL_UMD_API_D3D12, pOpenData);
}

uint32_t APIENTRY GclUmdBuildEscapePacket(
    uint32_t opcode,
    uint32_t arg0,
    const uint8_t *payload_ptr,
    uint32_t payload_len,
    uint8_t *out_buf,
    uint32_t out_cap,
    uint32_t *out_written)
{
    return gcl_umd_rs_build_escape_packet(
        opcode, arg0, payload_ptr, payload_len, out_buf, out_cap, out_written);
}

uint32_t APIENTRY GclUmdPlanResource(
    const GclUmdResourceDesc *desc,
    GclUmdResourceLayout *out_layout)
{
    return gcl_umd_rs_plan_resource(desc, out_layout);
}

BOOL WINAPI DllMain(HINSTANCE hinstDLL, DWORD fdwReason, LPVOID lpvReserved)
{
    (void)hinstDLL;
    (void)fdwReason;
    (void)lpvReserved;
    return TRUE;
}
