#include <emmintrin.h>
#include <immintrin.h>
#include <intrin.h>
/* Optional CPU H.264 decoder for Annex-B packets. No DXVA/D3D device
 * is configured. The CUDA surface receives NV12 or P016 by an explicit host upload. */
#define COBJMACROS
#include <mfapi.h>
#include <mfidl.h>
#include <mftransform.h>
#include <mferror.h>
#include <wmcodecdsp.h>
#pragma comment(lib, "ole32.lib")
#pragma comment(lib, "mfuuid.lib")
#pragma comment(lib, "wmcodecdspuuid.lib")

typedef struct {
    HMODULE platform;
    HRESULT (WINAPI *startup)(ULONG,DWORD);
    HRESULT (WINAPI *shutdown)(void);
    HRESULT (WINAPI *create_type)(IMFMediaType **);
    HRESULT (WINAPI *create_sample)(IMFSample **);
    HRESULT (WINAPI *create_buffer)(DWORD,IMFMediaBuffer **);
    IMFTransform *decoder;
    DWORD pitch, rows, visible_w, visible_h;
    uint64_t inputs, outputs;
    int started, drained;
} gcl_mf_t;

typedef struct {
    GCL_CUVIDPICPARAMS *picture;
    const BYTE *nv12;
    DWORD pitch, rows, visible_w, visible_h;
    int uploaded;
    const BYTE *u, *v;
    int u_stride, v_stride;
    int bit_depth;
    int chroma_format; /* 0 or 1 = 4:2:0, 2 = 4:2:2, 3 = 4:4:4 */
} gcl_sw_frame_t;
static __declspec(thread) gcl_sw_frame_t *gcl_sw_current;

static int gcl_cpu_has_avx2(void) {
    static volatile LONG cached = -1;
    LONG v = cached;
    if (v >= 0) return (int)v;
    int info[4] = {0};
    __cpuid(info, 0);
    int max_leaf = info[0];
    int has = 0;
    if (max_leaf >= 7) {
        __cpuid(info, 1);
        int osxsave = (info[2] & (1 << 27)) != 0;
        int avx     = (info[2] & (1 << 28)) != 0;
        if (osxsave && avx) {
            unsigned __int64 xcr0 = _xgetbv(0);
            if ((xcr0 & 0x6ULL) == 0x6ULL) {
                __cpuidex(info, 7, 0);
                if ((info[1] & (1 << 5)) != 0) has = 1;
            }
        }
    }
    InterlockedExchange(&cached, (LONG)has);
    return has;
}

static __declspec(noinline) void gcl_pack_case_a_avx2(
    const gcl_pack_ctx_t *c, DWORD y_start, DWORD y_end, DWORD uv_start, DWORD uv_end) {
    int lshift = c->shift;
    __m128i sh = _mm_cvtsi32_si128(lshift);
    DWORD vw = c->visible_w, cw = c->cw;
    DWORD row_pad = (c->dst_pitch > c->dst_row_bytes) ? (c->dst_pitch - c->dst_row_bytes) : 0;
    for (DWORD row = y_start; row < y_end; ++row) {
        const uint16_t *sy = (const uint16_t *)(c->src_y + (size_t)row * (size_t)c->src_y_pitch);
        uint16_t *dy = (uint16_t *)(c->dst + (size_t)row * (size_t)c->dst_pitch);
        DWORD x = 0;
        for (; x + 32 <= vw; x += 32) {
            __m256i v0 = _mm256_sll_epi16(_mm256_loadu_si256((const __m256i *)(sy + x)), sh);
            __m256i v1 = _mm256_sll_epi16(_mm256_loadu_si256((const __m256i *)(sy + x + 16)), sh);
            _mm256_storeu_si256((__m256i *)(dy + x), v0);
            _mm256_storeu_si256((__m256i *)(dy + x + 16), v1);
        }
        for (; x + 8 <= vw; x += 8) {
            __m128i v0 = _mm_sll_epi16(_mm_loadu_si128((const __m128i *)(sy + x)), sh);
            _mm_storeu_si128((__m128i *)(dy + x), v0);
        }
        for (; x < vw; ++x) dy[x] = (uint16_t)(sy[x] << lshift);
        if (row_pad) memset((BYTE *)dy + c->dst_row_bytes, 0, row_pad);
    }
    for (DWORD row = uv_start; row < uv_end; ++row) {
        const uint16_t *su = (const uint16_t *)(c->src_u + (size_t)row * (size_t)c->src_u_stride);
        const uint16_t *sv = (const uint16_t *)(c->src_v + (size_t)row * (size_t)c->src_v_stride);
        uint16_t *duv = (uint16_t *)(c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch);
        DWORD x = 0;
        for (; x + 16 <= cw; x += 16) {
            __m256i u0 = _mm256_sll_epi16(_mm256_loadu_si256((const __m256i *)(su + x)), sh);
            __m256i v0 = _mm256_sll_epi16(_mm256_loadu_si256((const __m256i *)(sv + x)), sh);
            __m256i lo = _mm256_unpacklo_epi16(u0, v0);
            __m256i hi = _mm256_unpackhi_epi16(u0, v0);
            _mm256_storeu_si256((__m256i *)(duv + 2 * x),      _mm256_permute2x128_si256(lo, hi, 0x20));
            _mm256_storeu_si256((__m256i *)(duv + 2 * x + 16), _mm256_permute2x128_si256(lo, hi, 0x31));
        }
        for (; x + 8 <= cw; x += 8) {
            __m128i u0 = _mm_sll_epi16(_mm_loadu_si128((const __m128i *)(su + x)), sh);
            __m128i v0 = _mm_sll_epi16(_mm_loadu_si128((const __m128i *)(sv + x)), sh);
            _mm_storeu_si128((__m128i *)(duv + 2 * x),     _mm_unpacklo_epi16(u0, v0));
            _mm_storeu_si128((__m128i *)(duv + 2 * x + 8), _mm_unpackhi_epi16(u0, v0));
        }
        for (; x < cw; ++x) {
            duv[2 * x]     = (uint16_t)(su[x] << lshift);
            duv[2 * x + 1] = (uint16_t)(sv[x] << lshift);
        }
        if (row_pad) memset((BYTE *)duv + c->dst_row_bytes, 0, row_pad);
    }
    _mm256_zeroupper();
}

static void gcl_pack_case_a_sse2(
    const gcl_pack_ctx_t *c, DWORD y_start, DWORD y_end, DWORD uv_start, DWORD uv_end) {
    int lshift = c->shift;
    __m128i sh = _mm_cvtsi32_si128(lshift);
    DWORD vw = c->visible_w, cw = c->cw;
    DWORD row_pad = (c->dst_pitch > c->dst_row_bytes) ? (c->dst_pitch - c->dst_row_bytes) : 0;
    for (DWORD row = y_start; row < y_end; ++row) {
        const uint16_t *sy = (const uint16_t *)(c->src_y + (size_t)row * (size_t)c->src_y_pitch);
        uint16_t *dy = (uint16_t *)(c->dst + (size_t)row * (size_t)c->dst_pitch);
        DWORD x = 0;
        for (; x + 16 <= vw; x += 16) {
            __m128i v0 = _mm_sll_epi16(_mm_loadu_si128((const __m128i *)(sy + x)), sh);
            __m128i v1 = _mm_sll_epi16(_mm_loadu_si128((const __m128i *)(sy + x + 8)), sh);
            _mm_storeu_si128((__m128i *)(dy + x), v0);
            _mm_storeu_si128((__m128i *)(dy + x + 8), v1);
        }
        for (; x < vw; ++x) dy[x] = (uint16_t)(sy[x] << lshift);
        if (row_pad) memset((BYTE *)dy + c->dst_row_bytes, 0, row_pad);
    }
    for (DWORD row = uv_start; row < uv_end; ++row) {
        const uint16_t *su = (const uint16_t *)(c->src_u + (size_t)row * (size_t)c->src_u_stride);
        const uint16_t *sv = (const uint16_t *)(c->src_v + (size_t)row * (size_t)c->src_v_stride);
        uint16_t *duv = (uint16_t *)(c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch);
        DWORD x = 0;
        for (; x + 8 <= cw; x += 8) {
            __m128i u0 = _mm_sll_epi16(_mm_loadu_si128((const __m128i *)(su + x)), sh);
            __m128i v0 = _mm_sll_epi16(_mm_loadu_si128((const __m128i *)(sv + x)), sh);
            _mm_storeu_si128((__m128i *)(duv + 2 * x), _mm_unpacklo_epi16(u0, v0));
            _mm_storeu_si128((__m128i *)(duv + 2 * x + 8), _mm_unpackhi_epi16(u0, v0));
        }
        for (; x < cw; ++x) {
            duv[2 * x]     = (uint16_t)(su[x] << lshift);
            duv[2 * x + 1] = (uint16_t)(sv[x] << lshift);
        }
        if (row_pad) memset((BYTE *)duv + c->dst_row_bytes, 0, row_pad);
    }
}

static __declspec(noinline) void gcl_pack_case_b_avx2(
    const gcl_pack_ctx_t *c, DWORD y_start, DWORD y_end, DWORD uv_start, DWORD uv_end) {
    DWORD vw = c->visible_w, cw = c->cw;
    DWORD row_pad = (c->dst_pitch > c->dst_row_bytes) ? (c->dst_pitch - c->dst_row_bytes) : 0;
    for (DWORD row = y_start; row < y_end; ++row) {
        const BYTE *sy = c->src_y + (size_t)row * (size_t)c->src_y_pitch;
        uint16_t *dy = (uint16_t *)(c->dst + (size_t)row * (size_t)c->dst_pitch);
        DWORD x = 0;
        for (; x + 16 <= vw; x += 16) {
            __m128i a = _mm_loadu_si128((const __m128i *)(sy + x));
            __m256i w16 = _mm256_slli_epi16(_mm256_cvtepu8_epi16(a), 8);
            _mm256_storeu_si256((__m256i *)(dy + x), w16);
        }
        for (; x < vw; ++x) dy[x] = (uint16_t)sy[x] << 8;
        if (row_pad) memset((BYTE *)dy + c->dst_row_bytes, 0, row_pad);
    }
    for (DWORD row = uv_start; row < uv_end; ++row) {
        const BYTE *su = c->src_u + (size_t)row * (size_t)c->src_u_stride;
        const BYTE *sv = c->src_v + (size_t)row * (size_t)c->src_v_stride;
        uint16_t *duv = (uint16_t *)(c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch);
        DWORD x = 0;
        for (; x + 16 <= cw; x += 16) {
            __m128i u8 = _mm_loadu_si128((const __m128i *)(su + x));
            __m128i v8 = _mm_loadu_si128((const __m128i *)(sv + x));
            __m128i uv_lo = _mm_unpacklo_epi8(u8, v8);
            __m128i uv_hi = _mm_unpackhi_epi8(u8, v8);
            _mm256_storeu_si256((__m256i *)(duv + 2 * x),      _mm256_slli_epi16(_mm256_cvtepu8_epi16(uv_lo), 8));
            _mm256_storeu_si256((__m256i *)(duv + 2 * x + 16), _mm256_slli_epi16(_mm256_cvtepu8_epi16(uv_hi), 8));
        }
        for (; x < cw; ++x) {
            duv[2 * x]     = (uint16_t)su[x] << 8;
            duv[2 * x + 1] = (uint16_t)sv[x] << 8;
        }
        if (row_pad) memset((BYTE *)duv + c->dst_row_bytes, 0, row_pad);
    }
    _mm256_zeroupper();
}

static void gcl_pack_case_b_sse2(
    const gcl_pack_ctx_t *c, DWORD y_start, DWORD y_end, DWORD uv_start, DWORD uv_end) {
    __m128i zero = _mm_setzero_si128();
    DWORD vw = c->visible_w, cw = c->cw;
    DWORD row_pad = (c->dst_pitch > c->dst_row_bytes) ? (c->dst_pitch - c->dst_row_bytes) : 0;
    for (DWORD row = y_start; row < y_end; ++row) {
        const BYTE *sy = c->src_y + (size_t)row * (size_t)c->src_y_pitch;
        uint16_t *dy = (uint16_t *)(c->dst + (size_t)row * (size_t)c->dst_pitch);
        DWORD x = 0;
        for (; x + 16 <= vw; x += 16) {
            __m128i a = _mm_loadu_si128((const __m128i *)(sy + x));
            _mm_storeu_si128((__m128i *)(dy + x), _mm_unpacklo_epi8(zero, a));
            _mm_storeu_si128((__m128i *)(dy + x + 8), _mm_unpackhi_epi8(zero, a));
        }
        for (; x < vw; ++x) dy[x] = (uint16_t)sy[x] << 8;
        if (row_pad) memset((BYTE *)dy + c->dst_row_bytes, 0, row_pad);
    }
    for (DWORD row = uv_start; row < uv_end; ++row) {
        const BYTE *su = c->src_u + (size_t)row * (size_t)c->src_u_stride;
        const BYTE *sv = c->src_v + (size_t)row * (size_t)c->src_v_stride;
        uint16_t *duv = (uint16_t *)(c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch);
        DWORD x = 0;
        for (; x + 8 <= cw; x += 8) {
            __m128i u8 = _mm_loadl_epi64((const __m128i *)(su + x));
            __m128i v8 = _mm_loadl_epi64((const __m128i *)(sv + x));
            __m128i uv8 = _mm_unpacklo_epi8(u8, v8);
            _mm_storeu_si128((__m128i *)(duv + 2 * x), _mm_unpacklo_epi8(zero, uv8));
            _mm_storeu_si128((__m128i *)(duv + 2 * x + 8), _mm_unpackhi_epi8(zero, uv8));
        }
        for (; x < cw; ++x) {
            duv[2 * x]     = (uint16_t)su[x] << 8;
            duv[2 * x + 1] = (uint16_t)sv[x] << 8;
        }
        if (row_pad) memset((BYTE *)duv + c->dst_row_bytes, 0, row_pad);
    }
}

static void gcl_pack_case_c_sse2(
    const gcl_pack_ctx_t *c, DWORD y_start, DWORD y_end, DWORD uv_start, DWORD uv_end) {
    int rshift = c->shift;
    __m128i sh = _mm_cvtsi32_si128(rshift);
    DWORD vw = c->visible_w, cw = c->cw;
    DWORD row_pad = (c->dst_pitch > c->dst_row_bytes) ? (c->dst_pitch - c->dst_row_bytes) : 0;
    for (DWORD row = y_start; row < y_end; ++row) {
        const uint16_t *sy = (const uint16_t *)(c->src_y + (size_t)row * (size_t)c->src_y_pitch);
        BYTE *dy = c->dst + (size_t)row * (size_t)c->dst_pitch;
        DWORD x = 0;
        for (; x + 16 <= vw; x += 16) {
            __m128i v0 = _mm_srl_epi16(_mm_loadu_si128((const __m128i *)(sy + x)), sh);
            __m128i v1 = _mm_srl_epi16(_mm_loadu_si128((const __m128i *)(sy + x + 8)), sh);
            _mm_storeu_si128((__m128i *)(dy + x), _mm_packus_epi16(v0, v1));
        }
        for (; x < vw; ++x) dy[x] = (BYTE)(sy[x] >> rshift);
        if (row_pad) memset(dy + c->dst_row_bytes, 0, row_pad);
    }
    for (DWORD row = uv_start; row < uv_end; ++row) {
        const uint16_t *su = (const uint16_t *)(c->src_u + (size_t)row * (size_t)c->src_u_stride);
        const uint16_t *sv = (const uint16_t *)(c->src_v + (size_t)row * (size_t)c->src_v_stride);
        BYTE *duv = c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch;
        DWORD x = 0;
        for (; x + 8 <= cw; x += 8) {
            __m128i u0 = _mm_srl_epi16(_mm_loadu_si128((const __m128i *)(su + x)), sh);
            __m128i v0 = _mm_srl_epi16(_mm_loadu_si128((const __m128i *)(sv + x)), sh);
            __m128i lo = _mm_unpacklo_epi16(u0, v0);
            __m128i hi = _mm_unpackhi_epi16(u0, v0);
            _mm_storeu_si128((__m128i *)(duv + 2 * x), _mm_packus_epi16(lo, hi));
        }
        for (; x < cw; ++x) {
            duv[2 * x]     = (BYTE)(su[x] >> rshift);
            duv[2 * x + 1] = (BYTE)(sv[x] >> rshift);
        }
        if (row_pad) memset(duv + c->dst_row_bytes, 0, row_pad);
    }
}

static __declspec(noinline) void gcl_pack_case_d_avx2(
    const gcl_pack_ctx_t *c, DWORD y_start, DWORD y_end, DWORD uv_start, DWORD uv_end) {
    DWORD vw = c->visible_w, cw = c->cw;
    DWORD row_pad = (c->dst_pitch > c->dst_row_bytes) ? (c->dst_pitch - c->dst_row_bytes) : 0;
    for (DWORD row = y_start; row < y_end; ++row) {
        BYTE *dy = c->dst + (size_t)row * (size_t)c->dst_pitch;
        memcpy(dy, c->src_y + (size_t)row * (size_t)c->src_y_pitch, vw);
        if (row_pad) memset(dy + c->dst_row_bytes, 0, row_pad);
    }
    for (DWORD row = uv_start; row < uv_end; ++row) {
        const BYTE *u = c->src_u + (size_t)row * (size_t)c->src_u_stride;
        const BYTE *v = c->src_v + (size_t)row * (size_t)c->src_v_stride;
        BYTE *uv = c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch;
        DWORD x = 0;
        for (; x + 32 <= cw; x += 32) {
            __m256i a = _mm256_loadu_si256((const __m256i *)(u + x));
            __m256i b = _mm256_loadu_si256((const __m256i *)(v + x));
            __m256i lo = _mm256_unpacklo_epi8(a, b);
            __m256i hi = _mm256_unpackhi_epi8(a, b);
            _mm256_storeu_si256((__m256i *)(uv + 2 * x),      _mm256_permute2x128_si256(lo, hi, 0x20));
            _mm256_storeu_si256((__m256i *)(uv + 2 * x + 32), _mm256_permute2x128_si256(lo, hi, 0x31));
        }
        for (; x + 16 <= cw; x += 16) {
            __m128i a = _mm_loadu_si128((const __m128i *)(u + x));
            __m128i b = _mm_loadu_si128((const __m128i *)(v + x));
            _mm_storeu_si128((__m128i *)(uv + 2 * x),      _mm_unpacklo_epi8(a, b));
            _mm_storeu_si128((__m128i *)(uv + 2 * x + 16), _mm_unpackhi_epi8(a, b));
        }
        for (; x < cw; ++x) { uv[2 * x] = u[x]; uv[2 * x + 1] = v[x]; }
        if (row_pad) memset(uv + c->dst_row_bytes, 0, row_pad);
    }
    _mm256_zeroupper();
}

static void gcl_pack_case_d_sse2(
    const gcl_pack_ctx_t *c, DWORD y_start, DWORD y_end, DWORD uv_start, DWORD uv_end) {
    DWORD vw = c->visible_w, cw = c->cw;
    DWORD row_pad = (c->dst_pitch > c->dst_row_bytes) ? (c->dst_pitch - c->dst_row_bytes) : 0;
    for (DWORD row = y_start; row < y_end; ++row) {
        BYTE *dy = c->dst + (size_t)row * (size_t)c->dst_pitch;
        memcpy(dy, c->src_y + (size_t)row * (size_t)c->src_y_pitch, vw);
        if (row_pad) memset(dy + c->dst_row_bytes, 0, row_pad);
    }
    for (DWORD row = uv_start; row < uv_end; ++row) {
        const BYTE *u = c->src_u + (size_t)row * (size_t)c->src_u_stride;
        const BYTE *v = c->src_v + (size_t)row * (size_t)c->src_v_stride;
        BYTE *uv = c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch;
        DWORD x = 0;
        for (; x + 16 <= cw; x += 16) {
            __m128i a = _mm_loadu_si128((const __m128i *)(u + x));
            __m128i b = _mm_loadu_si128((const __m128i *)(v + x));
            _mm_storeu_si128((__m128i *)(uv + 2 * x), _mm_unpacklo_epi8(a, b));
            _mm_storeu_si128((__m128i *)(uv + 2 * x + 16), _mm_unpackhi_epi8(a, b));
        }
        for (; x < cw; ++x) { uv[2 * x] = u[x]; uv[2 * x + 1] = v[x]; }
        if (row_pad) memset(uv + c->dst_row_bytes, 0, row_pad);
    }
}

/* Fast SIMD vertical-pair chroma downsample: 4:2:2 -> 4:2:0 (NV12 or P016). */
static __declspec(noinline) void gcl_pack_uv_422_avx2(
    const gcl_pack_ctx_t *c, DWORD uv_start, DWORD uv_end) {
    DWORD cw = c->cw;
    DWORD row_pad = (c->dst_pitch > c->dst_row_bytes) ? (c->dst_pitch - c->dst_row_bytes) : 0;
    if (c->mode == 0) {
        /* 10/12-bit 4:2:2 -> P016 */
        int lshift = c->shift;
        __m128i sh = _mm_cvtsi32_si128(lshift);
        for (DWORD row = uv_start; row < uv_end; ++row) {
            DWORD r0 = 2 * row;
            DWORD r1 = (r0 + 1 < c->visible_h) ? (r0 + 1) : r0;
            const uint16_t *su0 = (const uint16_t *)(c->src_u + (size_t)r0 * (size_t)c->src_u_stride);
            const uint16_t *su1 = (const uint16_t *)(c->src_u + (size_t)r1 * (size_t)c->src_u_stride);
            const uint16_t *sv0 = (const uint16_t *)(c->src_v + (size_t)r0 * (size_t)c->src_v_stride);
            const uint16_t *sv1 = (const uint16_t *)(c->src_v + (size_t)r1 * (size_t)c->src_v_stride);
            uint16_t *duv = (uint16_t *)(c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch);
            DWORD x = 0;
            for (; x + 16 <= cw; x += 16) {
                __m256i u = _mm256_sll_epi16(_mm256_avg_epu16(
                    _mm256_loadu_si256((const __m256i *)(su0 + x)),
                    _mm256_loadu_si256((const __m256i *)(su1 + x))), sh);
                __m256i v = _mm256_sll_epi16(_mm256_avg_epu16(
                    _mm256_loadu_si256((const __m256i *)(sv0 + x)),
                    _mm256_loadu_si256((const __m256i *)(sv1 + x))), sh);
                __m256i lo = _mm256_unpacklo_epi16(u, v);
                __m256i hi = _mm256_unpackhi_epi16(u, v);
                _mm256_storeu_si256((__m256i *)(duv + 2 * x),      _mm256_permute2x128_si256(lo, hi, 0x20));
                _mm256_storeu_si256((__m256i *)(duv + 2 * x + 16), _mm256_permute2x128_si256(lo, hi, 0x31));
            }
            for (; x < cw; ++x) {
                duv[2 * x]     = (uint16_t)(((uint32_t)su0[x] + (uint32_t)su1[x] + 1U) >> 1) << lshift;
                duv[2 * x + 1] = (uint16_t)(((uint32_t)sv0[x] + (uint32_t)sv1[x] + 1U) >> 1) << lshift;
            }
            if (row_pad) memset((BYTE *)duv + c->dst_row_bytes, 0, row_pad);
        }
    } else if (c->mode == 1) {
        /* 8-bit 4:2:2 -> P016 */
        for (DWORD row = uv_start; row < uv_end; ++row) {
            DWORD r0 = 2 * row;
            DWORD r1 = (r0 + 1 < c->visible_h) ? (r0 + 1) : r0;
            const BYTE *su0 = c->src_u + (size_t)r0 * (size_t)c->src_u_stride;
            const BYTE *su1 = c->src_u + (size_t)r1 * (size_t)c->src_u_stride;
            const BYTE *sv0 = c->src_v + (size_t)r0 * (size_t)c->src_v_stride;
            const BYTE *sv1 = c->src_v + (size_t)r1 * (size_t)c->src_v_stride;
            uint16_t *duv = (uint16_t *)(c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch);
            DWORD x = 0;
            for (; x + 16 <= cw; x += 16) {
                __m128i u8 = _mm_avg_epu8(_mm_loadu_si128((const __m128i *)(su0 + x)),
                                          _mm_loadu_si128((const __m128i *)(su1 + x)));
                __m128i v8 = _mm_avg_epu8(_mm_loadu_si128((const __m128i *)(sv0 + x)),
                                          _mm_loadu_si128((const __m128i *)(sv1 + x)));
                __m128i uv_lo = _mm_unpacklo_epi8(u8, v8);
                __m128i uv_hi = _mm_unpackhi_epi8(u8, v8);
                _mm256_storeu_si256((__m256i *)(duv + 2 * x),      _mm256_slli_epi16(_mm256_cvtepu8_epi16(uv_lo), 8));
                _mm256_storeu_si256((__m256i *)(duv + 2 * x + 16), _mm256_slli_epi16(_mm256_cvtepu8_epi16(uv_hi), 8));
            }
            for (; x < cw; ++x) {
                duv[2 * x]     = (uint16_t)(((unsigned)su0[x] + (unsigned)su1[x] + 1U) >> 1) << 8;
                duv[2 * x + 1] = (uint16_t)(((unsigned)sv0[x] + (unsigned)sv1[x] + 1U) >> 1) << 8;
            }
            if (row_pad) memset((BYTE *)duv + c->dst_row_bytes, 0, row_pad);
        }
    } else if (c->mode == 2) {
        /* 10/12-bit 4:2:2 -> NV12 */
        int rshift = c->shift;
        __m128i sh = _mm_cvtsi32_si128(rshift);
        for (DWORD row = uv_start; row < uv_end; ++row) {
            DWORD r0 = 2 * row;
            DWORD r1 = (r0 + 1 < c->visible_h) ? (r0 + 1) : r0;
            const uint16_t *su0 = (const uint16_t *)(c->src_u + (size_t)r0 * (size_t)c->src_u_stride);
            const uint16_t *su1 = (const uint16_t *)(c->src_u + (size_t)r1 * (size_t)c->src_u_stride);
            const uint16_t *sv0 = (const uint16_t *)(c->src_v + (size_t)r0 * (size_t)c->src_v_stride);
            const uint16_t *sv1 = (const uint16_t *)(c->src_v + (size_t)r1 * (size_t)c->src_v_stride);
            BYTE *duv = c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch;
            DWORD x = 0;
            for (; x + 8 <= cw; x += 8) {
                __m128i u = _mm_srl_epi16(_mm_avg_epu16(
                    _mm_loadu_si128((const __m128i *)(su0 + x)),
                    _mm_loadu_si128((const __m128i *)(su1 + x))), sh);
                __m128i v = _mm_srl_epi16(_mm_avg_epu16(
                    _mm_loadu_si128((const __m128i *)(sv0 + x)),
                    _mm_loadu_si128((const __m128i *)(sv1 + x))), sh);
                _mm_storeu_si128((__m128i *)(duv + 2 * x),
                    _mm_packus_epi16(_mm_unpacklo_epi16(u, v), _mm_unpackhi_epi16(u, v)));
            }
            for (; x < cw; ++x) {
                duv[2 * x]     = (BYTE)((((uint32_t)su0[x] + (uint32_t)su1[x] + 1U) >> 1) >> rshift);
                duv[2 * x + 1] = (BYTE)((((uint32_t)sv0[x] + (uint32_t)sv1[x] + 1U) >> 1) >> rshift);
            }
            if (row_pad) memset(duv + c->dst_row_bytes, 0, row_pad);
        }
    } else {
        /* 8-bit 4:2:2 -> NV12 */
        for (DWORD row = uv_start; row < uv_end; ++row) {
            DWORD r0 = 2 * row;
            DWORD r1 = (r0 + 1 < c->visible_h) ? (r0 + 1) : r0;
            const BYTE *su0 = c->src_u + (size_t)r0 * (size_t)c->src_u_stride;
            const BYTE *su1 = c->src_u + (size_t)r1 * (size_t)c->src_u_stride;
            const BYTE *sv0 = c->src_v + (size_t)r0 * (size_t)c->src_v_stride;
            const BYTE *sv1 = c->src_v + (size_t)r1 * (size_t)c->src_v_stride;
            BYTE *duv = c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch;
            DWORD x = 0;
            for (; x + 32 <= cw; x += 32) {
                __m256i u = _mm256_avg_epu8(_mm256_loadu_si256((const __m256i *)(su0 + x)),
                                            _mm256_loadu_si256((const __m256i *)(su1 + x)));
                __m256i v = _mm256_avg_epu8(_mm256_loadu_si256((const __m256i *)(sv0 + x)),
                                            _mm256_loadu_si256((const __m256i *)(sv1 + x)));
                __m256i lo = _mm256_unpacklo_epi8(u, v);
                __m256i hi = _mm256_unpackhi_epi8(u, v);
                _mm256_storeu_si256((__m256i *)(duv + 2 * x),      _mm256_permute2x128_si256(lo, hi, 0x20));
                _mm256_storeu_si256((__m256i *)(duv + 2 * x + 32), _mm256_permute2x128_si256(lo, hi, 0x31));
            }
            for (; x + 16 <= cw; x += 16) {
                __m128i u = _mm_avg_epu8(_mm_loadu_si128((const __m128i *)(su0 + x)),
                                         _mm_loadu_si128((const __m128i *)(su1 + x)));
                __m128i v = _mm_avg_epu8(_mm_loadu_si128((const __m128i *)(sv0 + x)),
                                         _mm_loadu_si128((const __m128i *)(sv1 + x)));
                _mm_storeu_si128((__m128i *)(duv + 2 * x),      _mm_unpacklo_epi8(u, v));
                _mm_storeu_si128((__m128i *)(duv + 2 * x + 16), _mm_unpackhi_epi8(u, v));
            }
            for (; x < cw; ++x) {
                duv[2 * x]     = (BYTE)(((unsigned)su0[x] + (unsigned)su1[x] + 1U) >> 1);
                duv[2 * x + 1] = (BYTE)(((unsigned)sv0[x] + (unsigned)sv1[x] + 1U) >> 1);
            }
            if (row_pad) memset(duv + c->dst_row_bytes, 0, row_pad);
        }
    }
    _mm256_zeroupper();
}

static void gcl_pack_uv_422_sse2(
    const gcl_pack_ctx_t *c, DWORD uv_start, DWORD uv_end) {
    DWORD cw = c->cw;
    DWORD row_pad = (c->dst_pitch > c->dst_row_bytes) ? (c->dst_pitch - c->dst_row_bytes) : 0;
    if (c->mode == 0) {
        int lshift = c->shift;
        __m128i sh = _mm_cvtsi32_si128(lshift);
        for (DWORD row = uv_start; row < uv_end; ++row) {
            DWORD r0 = 2 * row, r1 = (r0 + 1 < c->visible_h) ? (r0 + 1) : r0;
            const uint16_t *su0 = (const uint16_t *)(c->src_u + (size_t)r0 * (size_t)c->src_u_stride);
            const uint16_t *su1 = (const uint16_t *)(c->src_u + (size_t)r1 * (size_t)c->src_u_stride);
            const uint16_t *sv0 = (const uint16_t *)(c->src_v + (size_t)r0 * (size_t)c->src_v_stride);
            const uint16_t *sv1 = (const uint16_t *)(c->src_v + (size_t)r1 * (size_t)c->src_v_stride);
            uint16_t *duv = (uint16_t *)(c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch);
            DWORD x = 0;
            for (; x + 8 <= cw; x += 8) {
                __m128i u = _mm_sll_epi16(_mm_avg_epu16(
                    _mm_loadu_si128((const __m128i *)(su0 + x)),
                    _mm_loadu_si128((const __m128i *)(su1 + x))), sh);
                __m128i v = _mm_sll_epi16(_mm_avg_epu16(
                    _mm_loadu_si128((const __m128i *)(sv0 + x)),
                    _mm_loadu_si128((const __m128i *)(sv1 + x))), sh);
                _mm_storeu_si128((__m128i *)(duv + 2 * x),     _mm_unpacklo_epi16(u, v));
                _mm_storeu_si128((__m128i *)(duv + 2 * x + 8), _mm_unpackhi_epi16(u, v));
            }
            for (; x < cw; ++x) {
                duv[2 * x]     = (uint16_t)(((uint32_t)su0[x] + (uint32_t)su1[x] + 1U) >> 1) << lshift;
                duv[2 * x + 1] = (uint16_t)(((uint32_t)sv0[x] + (uint32_t)sv1[x] + 1U) >> 1) << lshift;
            }
            if (row_pad) memset((BYTE *)duv + c->dst_row_bytes, 0, row_pad);
        }
    } else if (c->mode == 1) {
        __m128i zero = _mm_setzero_si128();
        for (DWORD row = uv_start; row < uv_end; ++row) {
            DWORD r0 = 2 * row, r1 = (r0 + 1 < c->visible_h) ? (r0 + 1) : r0;
            const BYTE *su0 = c->src_u + (size_t)r0 * (size_t)c->src_u_stride;
            const BYTE *su1 = c->src_u + (size_t)r1 * (size_t)c->src_u_stride;
            const BYTE *sv0 = c->src_v + (size_t)r0 * (size_t)c->src_v_stride;
            const BYTE *sv1 = c->src_v + (size_t)r1 * (size_t)c->src_v_stride;
            uint16_t *duv = (uint16_t *)(c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch);
            DWORD x = 0;
            for (; x + 8 <= cw; x += 8) {
                __m128i u8 = _mm_avg_epu8(_mm_loadl_epi64((const __m128i *)(su0 + x)),
                                          _mm_loadl_epi64((const __m128i *)(su1 + x)));
                __m128i v8 = _mm_avg_epu8(_mm_loadl_epi64((const __m128i *)(sv0 + x)),
                                          _mm_loadl_epi64((const __m128i *)(sv1 + x)));
                __m128i uv8 = _mm_unpacklo_epi8(u8, v8);
                _mm_storeu_si128((__m128i *)(duv + 2 * x),     _mm_unpacklo_epi8(zero, uv8));
                _mm_storeu_si128((__m128i *)(duv + 2 * x + 8), _mm_unpackhi_epi8(zero, uv8));
            }
            for (; x < cw; ++x) {
                duv[2 * x]     = (uint16_t)(((unsigned)su0[x] + (unsigned)su1[x] + 1U) >> 1) << 8;
                duv[2 * x + 1] = (uint16_t)(((unsigned)sv0[x] + (unsigned)sv1[x] + 1U) >> 1) << 8;
            }
            if (row_pad) memset((BYTE *)duv + c->dst_row_bytes, 0, row_pad);
        }
    } else if (c->mode == 2) {
        int rshift = c->shift;
        __m128i sh = _mm_cvtsi32_si128(rshift);
        for (DWORD row = uv_start; row < uv_end; ++row) {
            DWORD r0 = 2 * row, r1 = (r0 + 1 < c->visible_h) ? (r0 + 1) : r0;
            const uint16_t *su0 = (const uint16_t *)(c->src_u + (size_t)r0 * (size_t)c->src_u_stride);
            const uint16_t *su1 = (const uint16_t *)(c->src_u + (size_t)r1 * (size_t)c->src_u_stride);
            const uint16_t *sv0 = (const uint16_t *)(c->src_v + (size_t)r0 * (size_t)c->src_v_stride);
            const uint16_t *sv1 = (const uint16_t *)(c->src_v + (size_t)r1 * (size_t)c->src_v_stride);
            BYTE *duv = c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch;
            DWORD x = 0;
            for (; x + 8 <= cw; x += 8) {
                __m128i u = _mm_srl_epi16(_mm_avg_epu16(
                    _mm_loadu_si128((const __m128i *)(su0 + x)),
                    _mm_loadu_si128((const __m128i *)(su1 + x))), sh);
                __m128i v = _mm_srl_epi16(_mm_avg_epu16(
                    _mm_loadu_si128((const __m128i *)(sv0 + x)),
                    _mm_loadu_si128((const __m128i *)(sv1 + x))), sh);
                _mm_storeu_si128((__m128i *)(duv + 2 * x),
                    _mm_packus_epi16(_mm_unpacklo_epi16(u, v), _mm_unpackhi_epi16(u, v)));
            }
            for (; x < cw; ++x) {
                duv[2 * x]     = (BYTE)((((uint32_t)su0[x] + (uint32_t)su1[x] + 1U) >> 1) >> rshift);
                duv[2 * x + 1] = (BYTE)((((uint32_t)sv0[x] + (uint32_t)sv1[x] + 1U) >> 1) >> rshift);
            }
            if (row_pad) memset(duv + c->dst_row_bytes, 0, row_pad);
        }
    } else {
        for (DWORD row = uv_start; row < uv_end; ++row) {
            DWORD r0 = 2 * row, r1 = (r0 + 1 < c->visible_h) ? (r0 + 1) : r0;
            const BYTE *su0 = c->src_u + (size_t)r0 * (size_t)c->src_u_stride;
            const BYTE *su1 = c->src_u + (size_t)r1 * (size_t)c->src_u_stride;
            const BYTE *sv0 = c->src_v + (size_t)r0 * (size_t)c->src_v_stride;
            const BYTE *sv1 = c->src_v + (size_t)r1 * (size_t)c->src_v_stride;
            BYTE *duv = c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch;
            DWORD x = 0;
            for (; x + 16 <= cw; x += 16) {
                __m128i u = _mm_avg_epu8(_mm_loadu_si128((const __m128i *)(su0 + x)),
                                         _mm_loadu_si128((const __m128i *)(su1 + x)));
                __m128i v = _mm_avg_epu8(_mm_loadu_si128((const __m128i *)(sv0 + x)),
                                         _mm_loadu_si128((const __m128i *)(sv1 + x)));
                _mm_storeu_si128((__m128i *)(duv + 2 * x),      _mm_unpacklo_epi8(u, v));
                _mm_storeu_si128((__m128i *)(duv + 2 * x + 16), _mm_unpackhi_epi8(u, v));
            }
            for (; x < cw; ++x) {
                duv[2 * x]     = (BYTE)(((unsigned)su0[x] + (unsigned)su1[x] + 1U) >> 1);
                duv[2 * x + 1] = (BYTE)(((unsigned)sv0[x] + (unsigned)sv1[x] + 1U) >> 1);
            }
            if (row_pad) memset(duv + c->dst_row_bytes, 0, row_pad);
        }
    }
}

/* Fast SIMD 2x2 box chroma downsample: 4:4:4 -> 4:2:0 (NV12 or P016). */
static void gcl_pack_uv_444_sse2(
    const gcl_pack_ctx_t *c, DWORD uv_start, DWORD uv_end) {
    DWORD cw = c->cw;
    DWORD row_pad = (c->dst_pitch > c->dst_row_bytes) ? (c->dst_pitch - c->dst_row_bytes) : 0;
    if (c->mode == 0 || c->mode == 2) {
        /* 10/12-bit 4:4:4 -> P016 (mode 0) or NV12 (mode 2) */
        int shift = c->shift;
        __m128i ones16 = _mm_set1_epi16(1);
        __m128i two32  = _mm_set1_epi32(2);
        __m128i sh     = _mm_cvtsi32_si128(shift);
        for (DWORD row = uv_start; row < uv_end; ++row) {
            DWORD r0 = 2 * row, r1 = (r0 + 1 < c->visible_h) ? (r0 + 1) : r0;
            const uint16_t *su0 = (const uint16_t *)(c->src_u + (size_t)r0 * (size_t)c->src_u_stride);
            const uint16_t *su1 = (const uint16_t *)(c->src_u + (size_t)r1 * (size_t)c->src_u_stride);
            const uint16_t *sv0 = (const uint16_t *)(c->src_v + (size_t)r0 * (size_t)c->src_v_stride);
            const uint16_t *sv1 = (const uint16_t *)(c->src_v + (size_t)r1 * (size_t)c->src_v_stride);
            if (c->mode == 0) {
                uint16_t *duv = (uint16_t *)(c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch);
                DWORD x = 0;
                for (; x + 4 <= cw; x += 4) {
                    __m128i u32 = _mm_srli_epi32(_mm_add_epi32(_mm_add_epi32(
                        _mm_madd_epi16(_mm_loadu_si128((const __m128i *)(su0 + 2 * x)), ones16),
                        _mm_madd_epi16(_mm_loadu_si128((const __m128i *)(su1 + 2 * x)), ones16)), two32), 2);
                    __m128i v32 = _mm_srli_epi32(_mm_add_epi32(_mm_add_epi32(
                        _mm_madd_epi16(_mm_loadu_si128((const __m128i *)(sv0 + 2 * x)), ones16),
                        _mm_madd_epi16(_mm_loadu_si128((const __m128i *)(sv1 + 2 * x)), ones16)), two32), 2);
                    __m128i uv16 = _mm_sll_epi16(_mm_packs_epi32(_mm_unpacklo_epi32(u32, v32),
                                                                 _mm_unpackhi_epi32(u32, v32)), sh);
                    _mm_storeu_si128((__m128i *)(duv + 2 * x), uv16);
                }
                for (; x < cw; ++x) {
                    uint32_t u = ((uint32_t)su0[2 * x] + su0[2 * x + 1] + su1[2 * x] + su1[2 * x + 1] + 2U) >> 2;
                    uint32_t v = ((uint32_t)sv0[2 * x] + sv0[2 * x + 1] + sv1[2 * x] + sv1[2 * x + 1] + 2U) >> 2;
                    duv[2 * x]     = (uint16_t)(u << shift);
                    duv[2 * x + 1] = (uint16_t)(v << shift);
                }
                if (row_pad) memset((BYTE *)duv + c->dst_row_bytes, 0, row_pad);
            } else {
                BYTE *duv = c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch;
                DWORD x = 0;
                for (; x + 4 <= cw; x += 4) {
                    __m128i u32 = _mm_srli_epi32(_mm_add_epi32(_mm_add_epi32(
                        _mm_madd_epi16(_mm_loadu_si128((const __m128i *)(su0 + 2 * x)), ones16),
                        _mm_madd_epi16(_mm_loadu_si128((const __m128i *)(su1 + 2 * x)), ones16)), two32), 2);
                    __m128i v32 = _mm_srli_epi32(_mm_add_epi32(_mm_add_epi32(
                        _mm_madd_epi16(_mm_loadu_si128((const __m128i *)(sv0 + 2 * x)), ones16),
                        _mm_madd_epi16(_mm_loadu_si128((const __m128i *)(sv1 + 2 * x)), ones16)), two32), 2);
                    __m128i uv16 = _mm_srl_epi16(_mm_packs_epi32(_mm_unpacklo_epi32(u32, v32),
                                                                 _mm_unpackhi_epi32(u32, v32)), sh);
                    __m128i uv8 = _mm_packus_epi16(uv16, uv16);
                    _mm_storel_epi64((__m128i *)(duv + 2 * x), uv8);
                }
                for (; x < cw; ++x) {
                    uint32_t u = ((uint32_t)su0[2 * x] + su0[2 * x + 1] + su1[2 * x] + su1[2 * x + 1] + 2U) >> 2;
                    uint32_t v = ((uint32_t)sv0[2 * x] + sv0[2 * x + 1] + sv1[2 * x] + sv1[2 * x + 1] + 2U) >> 2;
                    duv[2 * x]     = (BYTE)(u >> shift);
                    duv[2 * x + 1] = (BYTE)(v >> shift);
                }
                if (row_pad) memset(duv + c->dst_row_bytes, 0, row_pad);
            }
        }
    } else {
        /* 8-bit 4:4:4 -> P016 (mode 1) or NV12 (mode 3) */
        __m128i maskFF = _mm_set1_epi16(0x00FF);
        __m128i two16  = _mm_set1_epi16(2);
        for (DWORD row = uv_start; row < uv_end; ++row) {
            DWORD r0 = 2 * row, r1 = (r0 + 1 < c->visible_h) ? (r0 + 1) : r0;
            const BYTE *su0 = c->src_u + (size_t)r0 * (size_t)c->src_u_stride;
            const BYTE *su1 = c->src_u + (size_t)r1 * (size_t)c->src_u_stride;
            const BYTE *sv0 = c->src_v + (size_t)r0 * (size_t)c->src_v_stride;
            const BYTE *sv1 = c->src_v + (size_t)r1 * (size_t)c->src_v_stride;
            if (c->mode == 1) {
                uint16_t *duv = (uint16_t *)(c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch);
                DWORD x = 0;
                for (; x + 8 <= cw; x += 8) {
                    __m128i a0 = _mm_loadu_si128((const __m128i *)(su0 + 2 * x));
                    __m128i a1 = _mm_loadu_si128((const __m128i *)(su1 + 2 * x));
                    __m128i b0 = _mm_loadu_si128((const __m128i *)(sv0 + 2 * x));
                    __m128i b1 = _mm_loadu_si128((const __m128i *)(sv1 + 2 * x));
                    __m128i u = _mm_slli_epi16(_mm_srli_epi16(_mm_add_epi16(_mm_add_epi16(
                        _mm_add_epi16(_mm_and_si128(a0, maskFF), _mm_srli_epi16(a0, 8)),
                        _mm_add_epi16(_mm_and_si128(a1, maskFF), _mm_srli_epi16(a1, 8))), two16), 2), 8);
                    __m128i v = _mm_slli_epi16(_mm_srli_epi16(_mm_add_epi16(_mm_add_epi16(
                        _mm_add_epi16(_mm_and_si128(b0, maskFF), _mm_srli_epi16(b0, 8)),
                        _mm_add_epi16(_mm_and_si128(b1, maskFF), _mm_srli_epi16(b1, 8))), two16), 2), 8);
                    _mm_storeu_si128((__m128i *)(duv + 2 * x),     _mm_unpacklo_epi16(u, v));
                    _mm_storeu_si128((__m128i *)(duv + 2 * x + 8), _mm_unpackhi_epi16(u, v));
                }
                for (; x < cw; ++x) {
                    unsigned u = ((unsigned)su0[2 * x] + su0[2 * x + 1] + su1[2 * x] + su1[2 * x + 1] + 2U) >> 2;
                    unsigned v = ((unsigned)sv0[2 * x] + sv0[2 * x + 1] + sv1[2 * x] + sv1[2 * x + 1] + 2U) >> 2;
                    duv[2 * x]     = (uint16_t)(u << 8);
                    duv[2 * x + 1] = (uint16_t)(v << 8);
                }
                if (row_pad) memset((BYTE *)duv + c->dst_row_bytes, 0, row_pad);
            } else {
                BYTE *duv = c->dst + c->uv_off + (size_t)row * (size_t)c->dst_pitch;
                DWORD x = 0;
                for (; x + 8 <= cw; x += 8) {
                    __m128i a0 = _mm_loadu_si128((const __m128i *)(su0 + 2 * x));
                    __m128i a1 = _mm_loadu_si128((const __m128i *)(su1 + 2 * x));
                    __m128i b0 = _mm_loadu_si128((const __m128i *)(sv0 + 2 * x));
                    __m128i b1 = _mm_loadu_si128((const __m128i *)(sv1 + 2 * x));
                    __m128i u = _mm_srli_epi16(_mm_add_epi16(_mm_add_epi16(
                        _mm_add_epi16(_mm_and_si128(a0, maskFF), _mm_srli_epi16(a0, 8)),
                        _mm_add_epi16(_mm_and_si128(a1, maskFF), _mm_srli_epi16(a1, 8))), two16), 2);
                    __m128i v = _mm_srli_epi16(_mm_add_epi16(_mm_add_epi16(
                        _mm_add_epi16(_mm_and_si128(b0, maskFF), _mm_srli_epi16(b0, 8)),
                        _mm_add_epi16(_mm_and_si128(b1, maskFF), _mm_srli_epi16(b1, 8))), two16), 2);
                    _mm_storeu_si128((__m128i *)(duv + 2 * x),
                        _mm_packus_epi16(_mm_unpacklo_epi16(u, v), _mm_unpackhi_epi16(u, v)));
                }
                for (; x < cw; ++x) {
                    unsigned u = ((unsigned)su0[2 * x] + su0[2 * x + 1] + su1[2 * x] + su1[2 * x + 1] + 2U) >> 2;
                    unsigned v = ((unsigned)sv0[2 * x] + sv0[2 * x + 1] + sv1[2 * x] + sv1[2 * x + 1] + 2U) >> 2;
                    duv[2 * x]     = (BYTE)u;
                    duv[2 * x + 1] = (BYTE)v;
                }
                if (row_pad) memset(duv + c->dst_row_bytes, 0, row_pad);
            }
        }
    }
}

static void gcl_pack_run_band(const gcl_pack_ctx_t *c, int band) {
    int nb = c->num_bands;
    DWORD y0  = (DWORD)((uint64_t)band * c->visible_h / (uint64_t)nb);
    DWORD y1  = (DWORD)((uint64_t)(band + 1) * c->visible_h / (uint64_t)nb);
    DWORD uv0 = (DWORD)((uint64_t)band * c->ch / (uint64_t)nb);
    DWORD uv1 = (DWORD)((uint64_t)(band + 1) * c->ch / (uint64_t)nb);
    DWORD uv0_direct = (c->chroma_fmt <= 1) ? uv0 : 0;
    DWORD uv1_direct = (c->chroma_fmt <= 1) ? uv1 : 0;
    switch (c->mode) {
    case 0: /* Case A: 10/12-bit -> P016 */
        if (c->use_avx2) gcl_pack_case_a_avx2(c, y0, y1, uv0_direct, uv1_direct);
        else             gcl_pack_case_a_sse2(c, y0, y1, uv0_direct, uv1_direct);
        break;
    case 1: /* Case B: 8-bit -> P016 */
        if (c->use_avx2) gcl_pack_case_b_avx2(c, y0, y1, uv0_direct, uv1_direct);
        else             gcl_pack_case_b_sse2(c, y0, y1, uv0_direct, uv1_direct);
        break;
    case 2: /* Case C: 10/12-bit -> NV12 */
        gcl_pack_case_c_sse2(c, y0, y1, uv0_direct, uv1_direct);
        break;
    default: /* Case D: 8-bit -> NV12 */
        if (c->use_avx2) gcl_pack_case_d_avx2(c, y0, y1, uv0_direct, uv1_direct);
        else             gcl_pack_case_d_sse2(c, y0, y1, uv0_direct, uv1_direct);
        break;
    }
    if (c->chroma_fmt == 2) {
        if (c->use_avx2) gcl_pack_uv_422_avx2(c, uv0, uv1);
        else             gcl_pack_uv_422_sse2(c, uv0, uv1);
    } else if (c->chroma_fmt == 3) {
        gcl_pack_uv_444_sse2(c, uv0, uv1);
    }
}

static VOID CALLBACK gcl_pack_pool_cb(PTP_CALLBACK_INSTANCE inst, PVOID arg, PTP_WORK work) {
    (void)inst; (void)work;
    gcl_pack_ctx_t *c = (gcl_pack_ctx_t *)arg;
    for (;;) {
        int band = (int)InterlockedIncrement(&c->next_band) - 1;
        if (band >= c->num_bands) break;
        gcl_pack_run_band(c, band);
    }
}

static CUresult dec_alloc_sw_stage(gcl_dec_t *d, size_t sz);

static CUresult gcl_sw_upload(gcl_dec_t *d, gcl_sw_frame_t *src) {
    int i = src->picture->curr_pic_idx;
    int dst_is_p016 = (d->output_format == 1 || d->output_format == 2);
    int src_bd = (src->bit_depth >= 8) ? src->bit_depth : 8;
    DWORD dst_row_bytes = src->visible_w * (dst_is_p016 ? 2U : 1U);
    size_t uv_off = d->uv_offset ? d->uv_offset : (size_t)d->height * (size_t)d->pitch;
    if (i < 0 || i >= d->num_surfaces || !d->h2d || !d->sync ||
        d->width < (int)src->visible_w || d->height < (int)src->visible_h ||
        d->pitch < (int)dst_row_bytes ||
        (!d->uv_offset && d->height > d->mb_h * 16) ||
        (size_t)src->visible_h * (size_t)d->pitch > uv_off ||
        uv_off + (size_t)(src->visible_h / 2) * (size_t)d->pitch > d->surf_sz)
        return CUDA_ERROR_NOT_SUPPORTED;
    d->surf_status[i] = 8;
    if (!d->sw_stage || d->sw_stage_sz < d->surf_sz) {
        if (dec_alloc_sw_stage(d, d->surf_sz) != CUDA_SUCCESS) {
            if (!d->h_y_q || d->y_q_sz < d->surf_sz) return CUDA_ERROR_OUT_OF_MEMORY;
        }
    }
    BYTE *packed = (d->sw_stage && d->sw_stage_sz >= d->surf_sz) ? (BYTE *)d->sw_stage : (BYTE *)d->h_y_q;
    if (!packed) return CUDA_ERROR_OUT_OF_MEMORY;
    LONGLONG t0=d->profile?av_ticks():0;
    int workers = 1;
    int use_avx2 = gcl_cpu_has_avx2();
    if (src->u && src->v) {
        DWORD cw = src->visible_w / 2;
        DWORD ch = src->visible_h / 2;
        size_t y_end_bytes = (size_t)src->visible_h * (size_t)d->pitch;
        size_t uv_end_bytes = uv_off + (size_t)ch * (size_t)d->pitch;
        if (uv_off > y_end_bytes) memset(packed + y_end_bytes, 0, uv_off - y_end_bytes);
        if (d->surf_sz > uv_end_bytes) memset(packed + uv_end_bytes, 0, d->surf_sz - uv_end_bytes);

        int mode, shift = 0;
        if (dst_is_p016 && src_bd > 8) {
            mode = 0;
            shift = (src_bd < 16) ? (16 - src_bd) : 0;
        } else if (dst_is_p016) {
            mode = 1;
        } else if (src_bd > 8) {
            mode = 2;
            shift = src_bd - 8;
        } else {
            mode = 3;
        }

        if (src->visible_w >= 1920 && d->num_procs >= 16) workers = 8;
        else if (src->visible_w >= 1920 && d->num_procs >= 8) workers = 4;
        {
            const char *env_pw = getenv("GCL6_PACK_THREADS");
            if (env_pw && env_pw[0]) {
                int req = atoi(env_pw);
                if (req >= 1) workers = (req > 16) ? 16 : req;
            }
        }
        if ((DWORD)workers > ch) workers = (ch > 0) ? (int)ch : 1;

        gcl_pack_ctx_t *pc = &d->pack_ctx;
        pc->src_y = src->nv12;
        pc->src_u = src->u;
        pc->src_v = src->v;
        pc->dst = packed;
        pc->src_y_pitch = src->pitch;
        pc->src_u_stride = src->u_stride;
        pc->src_v_stride = src->v_stride;
        pc->dst_pitch = (DWORD)d->pitch;
        pc->dst_row_bytes = dst_row_bytes;
        pc->visible_w = src->visible_w;
        pc->visible_h = src->visible_h;
        pc->cw = cw;
        pc->ch = ch;
        pc->uv_off = uv_off;
        pc->mode = mode;
        pc->shift = shift;
        pc->use_avx2 = use_avx2;
        pc->chroma_fmt = (src->chroma_format >= 1 && src->chroma_format <= 3) ? src->chroma_format : 1;
        pc->num_bands = workers;
        pc->next_band = 0;

        if (workers > 1 && d->pack_work) {
            for (int w = 1; w < workers; ++w) SubmitThreadpoolWork(d->pack_work);
            gcl_pack_pool_cb(NULL, pc, NULL);
            WaitForThreadpoolWorkCallbacks(d->pack_work, FALSE);
        } else {
            pc->num_bands = 1;
            gcl_pack_run_band(pc, 0);
        }
    } else if (!dst_is_p016 && src->pitch == (DWORD)d->pitch && src->visible_w == src->pitch &&
        src->rows == src->visible_h && src->rows == (DWORD)d->height &&
        uv_off == (size_t)src->rows * (size_t)src->pitch &&
        d->surf_sz == (size_t)src->pitch * (src->rows + src->visible_h/2)) {
        memcpy(packed,src->nv12,d->surf_sz);
    } else if (!dst_is_p016) {
        memset(packed,0,d->surf_sz);
        for (DWORD row = 0; row < src->visible_h; ++row)
            memcpy(packed + (size_t)row * d->pitch, src->nv12 + (size_t)row * src->pitch, src->visible_w);
        for (DWORD row = 0; row < src->visible_h / 2; ++row)
            memcpy(packed + uv_off + (size_t)row * d->pitch,
                   src->nv12 + (size_t)(src->rows + row) * src->pitch, src->visible_w);
    } else {
        return CUDA_ERROR_NOT_SUPPORTED;
    }
    LONGLONG t1=d->profile?av_ticks():0;
    CUresult rc = d->h2d(d->d_surf[i], packed, d->surf_sz);
    LONGLONG t2=d->profile?av_ticks():0;
    if (rc == CUDA_SUCCESS) rc = d->sync();
    if (d->profile) {
        d->pack_ticks+=t1-t0; d->upload_ticks+=t2-t1;
        d->sync_ticks+=av_ticks()-t2; ++d->profile_frames;
        if ((d->profile_frames % 100U) == 0U) {
            fprintf(stderr, "[GCL6 AV PROF] frames=%u avg_pack_ms=%.3f avg_upload_ms=%.3f avg_sync_ms=%.3f (pinned=%d workers=%d avx2=%d)\n",
                    d->profile_frames,
                    av_ms(d->pack_ticks) / d->profile_frames,
                    av_ms(d->upload_ticks) / d->profile_frames,
                    av_ms(d->sync_ticks) / d->profile_frames,
                    d->sw_stage_pinned, workers, use_avx2);
        }
    }
    if (rc == CUDA_SUCCESS) {
        d->surf_status[i] = 2;
        src->uploaded = 1;
    }
    return rc;
}

#define MF_DROP(x) do { if (x) { (x)->lpVtbl->Release(x); (x) = NULL; } } while (0)
#define MF_TRY(x) do { hr = (x); if (FAILED(hr)) goto done; } while (0)
static HRESULT gcl_mf_type(gcl_mf_t *m) {
    IMFMediaType *mt = NULL;
    HRESULT hr;
    for (DWORD i = 0; i < 32; ++i) {
        GUID subtype;
        MF_TRY(IMFTransform_GetOutputAvailableType(m->decoder, 0, i, &mt));
        MF_TRY(IMFMediaType_GetGUID(mt, &MF_MT_SUBTYPE, &subtype));
        if (IsEqualGUID(&subtype, &MFVideoFormat_NV12)) {
            UINT64 size = 0;
            MF_TRY(IMFMediaType_GetUINT64(mt, &MF_MT_FRAME_SIZE, &size));
            m->rows = (DWORD)size;
            m->pitch = (DWORD)(size >> 32);
            UINT32 stride;
            if (SUCCEEDED(IMFMediaType_GetUINT32(mt, &MF_MT_DEFAULT_STRIDE, &stride))) m->pitch = stride;
            if (m->pitch < m->visible_w || m->pitch > 16384 ||
                m->rows < m->visible_h || m->rows > 8192) { hr = E_INVALIDARG; goto done; }
            MF_TRY(IMFTransform_SetOutputType(m->decoder, 0, mt, 0));
            goto done;
        }
        MF_DROP(mt);
    }
    hr = MF_E_INVALIDMEDIATYPE;
done:
    MF_DROP(mt);
    return hr;
}

static HRESULT gcl_mf_open(gcl_mf_t *m, int w, int h) {
    HRESULT hr;
    IMFMediaType *in = NULL;
    IMFAttributes *attr = NULL;
    m->platform = LoadLibraryExW(L"mfplat.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!m->platform) return HRESULT_FROM_WIN32(GetLastError());
    m->startup = (HRESULT (WINAPI *)(ULONG,DWORD))GetProcAddress(m->platform, "MFStartup");
    m->shutdown = (HRESULT (WINAPI *)(void))GetProcAddress(m->platform, "MFShutdown");
    m->create_type = (HRESULT (WINAPI *)(IMFMediaType **))GetProcAddress(m->platform, "MFCreateMediaType");
    m->create_sample = (HRESULT (WINAPI *)(IMFSample **))GetProcAddress(m->platform, "MFCreateSample");
    m->create_buffer = (HRESULT (WINAPI *)(DWORD,IMFMediaBuffer **))GetProcAddress(m->platform, "MFCreateMemoryBuffer");
    if (!m->startup || !m->shutdown || !m->create_type || !m->create_sample || !m->create_buffer)
        return E_NOINTERFACE;
    MF_TRY(m->startup(MF_VERSION, MFSTARTUP_LITE));
    m->started = 1;
    m->visible_w = (DWORD)w;
    m->visible_h = (DWORD)h;
    MF_TRY(CoCreateInstance(&CLSID_CMSH264DecoderMFT, NULL, CLSCTX_INPROC_SERVER, &IID_IMFTransform, (void **)&m->decoder));
    if (SUCCEEDED(IMFTransform_GetAttributes(m->decoder, &attr)))
        IMFAttributes_SetUINT32(attr, &MF_LOW_LATENCY, TRUE);
    MF_TRY(m->create_type(&in));
    MF_TRY(IMFMediaType_SetGUID(in, &MF_MT_MAJOR_TYPE, &MFMediaType_Video));
    MF_TRY(IMFMediaType_SetGUID(in, &MF_MT_SUBTYPE, &MFVideoFormat_H264));
    MF_TRY(IMFMediaType_SetUINT64(in, &MF_MT_FRAME_SIZE, ((UINT64)w << 32) | (DWORD)h));
    MF_TRY(IMFMediaType_SetUINT32(in, &MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive));
    MF_TRY(IMFTransform_SetInputType(m->decoder, 0, in, 0));
    MF_TRY(gcl_mf_type(m));
    MF_TRY(IMFTransform_ProcessMessage(m->decoder, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0));
    MF_TRY(IMFTransform_ProcessMessage(m->decoder, MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0));
    fprintf(stderr, "[GCL6 CUVID SW] H.264 CPU decode via Windows Media Foundation, NV12 H2D, %dx%d\n",w,h);
done:
    MF_DROP(attr);
    MF_DROP(in);
    return hr;
}

static HRESULT gcl_mf_sample(gcl_mf_t *m, DWORD n, const BYTE *data, IMFSample **out) {
    HRESULT hr;
    IMFMediaBuffer *buf = NULL;
    IMFSample *sample = NULL;
    BYTE *dst = NULL;
    MF_TRY(m->create_sample(&sample));
    MF_TRY(m->create_buffer(n, &buf));
    if (data) {
        MF_TRY(IMFMediaBuffer_Lock(buf, &dst, NULL, NULL));
        memcpy(dst, data, n);
        IMFMediaBuffer_Unlock(buf);
        MF_TRY(IMFMediaBuffer_SetCurrentLength(buf, n));
    }
    MF_TRY(IMFSample_AddBuffer(sample, buf));
    *out = sample; sample = NULL;
done:
    MF_DROP(buf); MF_DROP(sample);
    return hr;
}

static HRESULT gcl_mf_receive(gcl_parser_t *ps) {
    gcl_mf_t *m = (gcl_mf_t *)ps->mf;
    MFT_OUTPUT_STREAM_INFO si;
    MFT_OUTPUT_DATA_BUFFER o = {0};
    IMFMediaBuffer *buf = NULL;
    DWORD status = 0, len = 0;
    HRESULT hr;
    int changes = 0;
    for (;;) {
        MF_TRY(IMFTransform_GetOutputStreamInfo(m->decoder, 0, &si));
        if (!(si.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES))
            MF_TRY(gcl_mf_sample(m, si.cbSize, NULL, &o.pSample));
        hr = IMFTransform_ProcessOutput(m->decoder, 0, 1, &o, &status);
        MF_DROP(o.pEvents);
        if (hr == MF_E_TRANSFORM_NEED_MORE_INPUT) { hr = S_OK; break; }
        if (hr == MF_E_TRANSFORM_STREAM_CHANGE && ++changes <= 4) {
            MF_DROP(o.pSample);
            MF_TRY(gcl_mf_type(m));
            continue;
        }
        if (FAILED(hr) || !o.pSample) { if (SUCCEEDED(hr)) hr = E_FAIL; break; }
        BYTE *nv12 = NULL;
        LONGLONG ts = 0;
        IMFSample_GetSampleTime(o.pSample, &ts);
        MF_TRY(IMFSample_ConvertToContiguousBuffer(o.pSample, &buf));
        MF_TRY(IMFMediaBuffer_Lock(buf, &nv12, NULL, &len));
        GCL_CUVIDPICPARAMS pp = {0};
        pp.curr_pic_idx = ps->pic_idx;
        pp.pic_width_in_mbs = ps->mb_w;
        pp.frame_height_in_mbs = ps->mb_h;
        gcl_sw_frame_t frame = { &pp, nv12, m->pitch, m->rows, m->visible_w, m->visible_h, 0, NULL, NULL, 0, 0, 8 };
        gcl_sw_frame_t *prev = gcl_sw_current;
        gcl_sw_current = &frame;
        int ok = (size_t)len >= (size_t)m->pitch * (m->rows + m->visible_h/2) &&
            ps->params.pfnDecodePicture && ps->params.pfnDecodePicture(ps->params.pUserData, &pp) && frame.uploaded;
        gcl_sw_current = prev;
        IMFMediaBuffer_Unlock(buf);
        MF_DROP(buf); MF_DROP(o.pSample);
        if (!ok) {hr = E_FAIL; break;}
        if (ps->params.pfnDisplayPicture) {
            struct { int idx, progressive, top, repeat; int64_t pts; } di = {ps->pic_idx, 1, 0, 0, ts};
            if (!ps->params.pfnDisplayPicture(ps->params.pUserData, &di)) {hr = E_FAIL; break;}
        }
        ps->pic_idx = (ps->pic_idx + 1) % ps->num_surfaces;
        m->outputs++;
    }
done:
    MF_DROP(buf); MF_DROP(o.pSample); MF_DROP(o.pEvents);
    return hr;
}

static CUresult gcl_mf_packet(gcl_parser_t *ps, const BYTE *data, DWORD len, int64_t ts) {
    HRESULT com = CoInitializeEx(NULL, COINIT_MULTITHREADED), hr = S_OK;
    IMFSample *in = NULL;
    gcl_mf_t *m = (gcl_mf_t *)ps->mf;
    if (FAILED(com) && com != RPC_E_CHANGED_MODE) return CUDA_ERROR_NOT_SUPPORTED;
    if (!m) {
        m = (gcl_mf_t *)calloc(1,sizeof(*m));
        if (!m) {hr = E_OUTOFMEMORY;goto done;}
        ps->mf = m;
        MF_TRY(gcl_mf_open(m, ps->width, ps->height));
    }
    if (!m->decoder || m->visible_w != ps->width || m->visible_h != ps->height) {hr = E_FAIL; goto done;}
    if (len) {
        if (m->drained) {
            MF_TRY(IMFTransform_ProcessMessage(m->decoder, MFT_MESSAGE_COMMAND_FLUSH, 0));
            MF_TRY(IMFTransform_ProcessMessage(m->decoder, MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0));
            m->drained = 0;
        }
        MF_TRY(gcl_mf_sample(m, len, data, &in));
        MF_TRY(IMFSample_SetSampleTime(in, ts));
        MF_TRY(IMFTransform_ProcessInput(m->decoder, 0, in, 0));
        m->inputs++;
        MF_TRY(gcl_mf_receive(ps));
    } else if (!m->drained) {
        MF_TRY(IMFTransform_ProcessMessage(m->decoder, MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0));
        MF_TRY(IMFTransform_ProcessMessage(m->decoder, MFT_MESSAGE_COMMAND_DRAIN, 0));
        MF_TRY(gcl_mf_receive(ps));
        m->drained = 1;
        fprintf(stderr, "[GCL6 CUVID SW] packets=%llu frames=%llu\n",m->inputs,m->outputs);
        if (m->inputs != m->outputs) hr = E_FAIL;
    }
done:
    MF_DROP(in);
    if (SUCCEEDED(com)) CoUninitialize();
    if (FAILED(hr)) fprintf(stderr,"[GCL6 CUVID SW] MFT failure 0x%08lx\n",(unsigned long)hr);
    return FAILED(hr) ? CUDA_ERROR_INVALID_VALUE : CUDA_SUCCESS;
}
static void gcl_mf_close(gcl_parser_t *ps) {
    gcl_mf_t *m = (gcl_mf_t *)ps->mf;
    if (!m) return;
    HRESULT com = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    MF_DROP(m->decoder);
    if (m->started) m->shutdown();
    if (m->platform) FreeLibrary(m->platform);
    if (SUCCEEDED(com)) CoUninitialize();
    free(m); ps->mf = NULL;
}
#undef MF_DROP
#undef MF_TRY