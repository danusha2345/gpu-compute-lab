#include <emmintrin.h>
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
} gcl_sw_frame_t;
static __declspec(thread) gcl_sw_frame_t *gcl_sw_current;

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
    /* The software callback does not use CAVLC coefficients. Reuse
     * that registered allocation for NV12/P016 until the upload completes. */
    if (!d->h_y_q || d->y_q_sz < d->surf_sz) return CUDA_ERROR_OUT_OF_MEMORY;
    LONGLONG t0=d->profile?av_ticks():0;
    BYTE *packed = (BYTE *)d->h_y_q;
    if (src->u && src->v) {
        if (dst_row_bytes != (DWORD)d->pitch ||
            uv_off != (size_t)src->visible_h * (size_t)d->pitch ||
            uv_off + (size_t)(src->visible_h / 2) * (size_t)d->pitch != d->surf_sz)
            memset(packed, 0, d->surf_sz);

        DWORD cw = src->visible_w / 2;
        DWORD ch = src->visible_h / 2;

        if (dst_is_p016 && src_bd > 8) {
            /* Case A: 10-bit / 12-bit planar YUV -> 16-bit MSB-aligned P016/P010 */
            int lshift = (src_bd < 16) ? (16 - src_bd) : 0;
            __m128i sh = _mm_cvtsi32_si128(lshift);
            for (DWORD row = 0; row < src->visible_h; ++row) {
                const uint16_t *sy = (const uint16_t *)(src->nv12 + (size_t)row * (size_t)src->pitch);
                uint16_t *dy = (uint16_t *)(packed + (size_t)row * (size_t)d->pitch);
                DWORD x = 0;
                for (; x + 16 <= src->visible_w; x += 16) {
                    __m128i v0 = _mm_sll_epi16(_mm_loadu_si128((const __m128i *)(sy + x)), sh);
                    __m128i v1 = _mm_sll_epi16(_mm_loadu_si128((const __m128i *)(sy + x + 8)), sh);
                    _mm_storeu_si128((__m128i *)(dy + x), v0);
                    _mm_storeu_si128((__m128i *)(dy + x + 8), v1);
                }
                for (; x < src->visible_w; ++x) dy[x] = (uint16_t)(sy[x] << lshift);
            }
            for (DWORD row = 0; row < ch; ++row) {
                const uint16_t *su = (const uint16_t *)(src->u + (size_t)row * (size_t)src->u_stride);
                const uint16_t *sv = (const uint16_t *)(src->v + (size_t)row * (size_t)src->v_stride);
                uint16_t *duv = (uint16_t *)(packed + uv_off + (size_t)row * (size_t)d->pitch);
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
            }
        } else if (dst_is_p016) {
            /* Case B: 8-bit planar YUV -> 16-bit MSB-aligned P016 (val << 8) */
            __m128i zero = _mm_setzero_si128();
            for (DWORD row = 0; row < src->visible_h; ++row) {
                const BYTE *sy = src->nv12 + (size_t)row * (size_t)src->pitch;
                uint16_t *dy = (uint16_t *)(packed + (size_t)row * (size_t)d->pitch);
                DWORD x = 0;
                for (; x + 16 <= src->visible_w; x += 16) {
                    __m128i a = _mm_loadu_si128((const __m128i *)(sy + x));
                    _mm_storeu_si128((__m128i *)(dy + x), _mm_unpacklo_epi8(zero, a));
                    _mm_storeu_si128((__m128i *)(dy + x + 8), _mm_unpackhi_epi8(zero, a));
                }
                for (; x < src->visible_w; ++x) dy[x] = (uint16_t)sy[x] << 8;
            }
            for (DWORD row = 0; row < ch; ++row) {
                const BYTE *su = src->u + (size_t)row * (size_t)src->u_stride;
                const BYTE *sv = src->v + (size_t)row * (size_t)src->v_stride;
                uint16_t *duv = (uint16_t *)(packed + uv_off + (size_t)row * (size_t)d->pitch);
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
            }
        } else if (src_bd > 8) {
            /* Case C: 10-bit / 12-bit planar YUV -> 8-bit NV12 */
            int rshift = src_bd - 8;
            __m128i sh = _mm_cvtsi32_si128(rshift);
            for (DWORD row = 0; row < src->visible_h; ++row) {
                const uint16_t *sy = (const uint16_t *)(src->nv12 + (size_t)row * (size_t)src->pitch);
                BYTE *dy = packed + (size_t)row * (size_t)d->pitch;
                DWORD x = 0;
                for (; x + 16 <= src->visible_w; x += 16) {
                    __m128i v0 = _mm_srl_epi16(_mm_loadu_si128((const __m128i *)(sy + x)), sh);
                    __m128i v1 = _mm_srl_epi16(_mm_loadu_si128((const __m128i *)(sy + x + 8)), sh);
                    _mm_storeu_si128((__m128i *)(dy + x), _mm_packus_epi16(v0, v1));
                }
                for (; x < src->visible_w; ++x) dy[x] = (BYTE)(sy[x] >> rshift);
            }
            for (DWORD row = 0; row < ch; ++row) {
                const uint16_t *su = (const uint16_t *)(src->u + (size_t)row * (size_t)src->u_stride);
                const uint16_t *sv = (const uint16_t *)(src->v + (size_t)row * (size_t)src->v_stride);
                BYTE *duv = packed + uv_off + (size_t)row * (size_t)d->pitch;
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
            }
        } else {
            /* Case D: 8-bit planar YUV -> 8-bit NV12 */
            for (DWORD row = 0; row < src->visible_h; ++row)
                memcpy(packed + (size_t)row * (size_t)d->pitch,
                       src->nv12 + (size_t)row * (size_t)src->pitch, src->visible_w);
            for (DWORD row = 0; row < ch; ++row) {
                const BYTE *u = src->u + (size_t)row * (size_t)src->u_stride;
                const BYTE *v = src->v + (size_t)row * (size_t)src->v_stride;
                BYTE *uv = packed + uv_off + (size_t)row * (size_t)d->pitch;
                DWORD x = 0;
                for (; x + 16 <= cw; x += 16) {
                    __m128i a = _mm_loadu_si128((const __m128i *)(u + x));
                    __m128i b = _mm_loadu_si128((const __m128i *)(v + x));
                    _mm_storeu_si128((__m128i *)(uv + 2 * x), _mm_unpacklo_epi8(a, b));
                    _mm_storeu_si128((__m128i *)(uv + 2 * x + 16), _mm_unpackhi_epi8(a, b));
                }
                for (; x < cw; ++x) { uv[2 * x] = u[x]; uv[2 * x + 1] = v[x]; }
            }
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