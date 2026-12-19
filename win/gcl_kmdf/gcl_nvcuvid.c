#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "gcl_h264_cavlc.h"
#include "gcl_video_cubin.h"

typedef int CUresult;
typedef uint64_t CUdeviceptr;
typedef void *CUcontext, *CUmodule, *CUfunction, *CUstream;

typedef CUresult (*pfn_cuModuleLoadData)(CUmodule *, const void *);
typedef CUresult (*pfn_cuModuleGetFunction)(CUfunction *, CUmodule, const char *);
typedef CUresult (*pfn_cuModuleUnload)(CUmodule);
typedef CUresult (*pfn_cuMemAlloc_v2)(CUdeviceptr *, size_t);
typedef CUresult (*pfn_cuMemFree_v2)(CUdeviceptr);
typedef CUresult (*pfn_cuMemcpyHtoD_v2)(CUdeviceptr, const void *, size_t);
typedef CUresult (*pfn_cuMemAllocHost_v2)(void **, size_t);
typedef CUresult (*pfn_cuMemFreeHost)(void *);
typedef CUresult (*pfn_cuLaunchKernel)(CUfunction, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, CUstream, void **, void **);
typedef CUresult (*pfn_cuCtxSynchronize)(void);
typedef CUresult (*pfn_cuCtxPushCurrent_v2)(CUcontext);
typedef CUresult (*pfn_cuCtxPopCurrent_v2)(CUcontext *);

typedef struct {
    CRITICAL_SECTION cs;
    CUcontext ctx;
    pfn_cuCtxPushCurrent_v2 push_ctx;
    pfn_cuCtxPopCurrent_v2 pop_ctx;
} gcl_vid_lock_t;

typedef struct {
    unsigned int ulWidth;
    unsigned int ulHeight;
    unsigned int ulTargetWidth;
    unsigned int ulTargetHeight;
    unsigned int ulNumDecodeSurfaces;
    unsigned int reserved1[12];
    struct { short left, top, right, bottom; } display_area;
    struct { short left, top, right, bottom; } target_rect;
    unsigned int reserved2[11];
} GCL_CUVIDRECONFIGUREDECODERINFO;

#define CUDA_SUCCESS 0
#define CUDA_ERROR_INVALID_VALUE 1
#define CUDA_ERROR_OUT_OF_MEMORY 2
#define CUDAAPI __stdcall

typedef struct {
    int eCodecType;
    int eChromaFormat;
    unsigned int nBitDepthMinus8;
    unsigned int reserved1[3];
    unsigned char bIsSupported;
    unsigned char nNumNVDECs;
    unsigned short nOutputFormatMask;
    unsigned int nMaxWidth;
    unsigned int nMaxHeight;
    unsigned int nMaxMBCount;
    unsigned short nMinWidth;
    unsigned short nMinHeight;
    unsigned char bIsHistogramSupported;
    unsigned char nCounterBitDepth;
    unsigned short nMaxHistogramBins;
    unsigned int reserved3[10];
} GCL_CUVIDDECODECAPS;

typedef struct {
    unsigned long flags;
    unsigned long payload_size;
    const unsigned char *payload;
    int64_t timestamp;
} GCL_CUVIDSOURCEDATAPACKET;

typedef struct {
    int codec;
    struct { unsigned int numerator, denominator; } frame_rate;
    unsigned char progressive_sequence;
    unsigned char bit_depth_luma_minus8;
    unsigned char bit_depth_chroma_minus8;
    unsigned char min_num_decode_surfaces;
    unsigned int coded_width;
    unsigned int coded_height;
    struct { int left, top, right, bottom; } display_area;
    int chroma_format;
    unsigned int bitrate;
    struct { int x, y; } display_aspect_ratio;
    unsigned char video_signal_description[4];
    unsigned int seqhdr_data_length;
} GCL_CUVIDEOFORMAT;

typedef struct {
    unsigned long ulWidth, ulHeight, ulNumDecodeSurfaces;
    int CodecType, ChromaFormat;
    unsigned long ulCreationFlags;
    unsigned long bitDepthMinus8;
    unsigned long ulIntraDecodeOnly;
    unsigned long ulMaxWidth, ulMaxHeight;
    unsigned long Reserved1;
    struct { short left, top, right, bottom; } display_area;
    int OutputFormat;
    int DeinterlaceMode;
    unsigned long ulTargetWidth, ulTargetHeight, ulNumOutputSurfaces;
    void *vidLock;
    struct { short left, top, right, bottom; } target_rect;
    unsigned long enableHistogram;
    unsigned long enableDecodeFeatures;
    unsigned long Reserved2[3];
} GCL_CUVIDDECODECREATEINFO;

typedef struct {
    int pic_width_in_mbs;
    int frame_height_in_mbs;
    int curr_pic_idx;
    int field_pic_flag;
    int bottom_field_flag;
    int second_field;
    unsigned int nBitstreamDataLen;
    const unsigned char *pBitstreamData;
    unsigned int nNumSlices;
    const unsigned int *pSliceDataOffsets;
    int ref_pic_flag;
    int intra_pic_flag;
    unsigned int reserved[30];
    uint8_t codec_specific[1024];
} GCL_CUVIDPICPARAMS;

typedef int (CUDAAPI *pfn_seq_cb)(void *, GCL_CUVIDEOFORMAT *);
typedef int (CUDAAPI *pfn_dec_cb)(void *, GCL_CUVIDPICPARAMS *);
typedef int (CUDAAPI *pfn_disp_cb)(void *, void *);

typedef struct {
    int CodecType;
    unsigned int ulMaxNumDecodeSurfaces;
    unsigned int ulClockRate;
    unsigned int ulErrorThreshold;
    unsigned int ulMaxDisplayDelay;
    unsigned int bAnnexb : 1;
    unsigned int uReserved : 31;
    unsigned int uReserved1[4];
    void *pUserData;
    pfn_seq_cb pfnSequenceCallback;
    pfn_dec_cb pfnDecodePicture;
    pfn_disp_cb pfnDisplayPicture;
    void *reserved[10];
} GCL_CUVIDPARSERPARAMS;

typedef struct {
    int width, height;
    int mb_w, mb_h, total_mbs;
    int qp;
    int num_threads;
    int num_surfaces;
    CUdeviceptr d_surf[32];
    int surf_status[32];
    size_t surf_sz;
    int pitch;
    gcl_vid_lock_t *vid_lock;

    pfn_cuModuleLoadData mod_load;
    pfn_cuModuleGetFunction mod_fn;
    pfn_cuModuleUnload mod_unload;
    pfn_cuMemAlloc_v2 mem_alloc;
    pfn_cuMemFree_v2 mem_free;
    pfn_cuMemcpyHtoD_v2 h2d;
    pfn_cuMemAllocHost_v2 host_alloc;
    pfn_cuMemFreeHost host_free;
    pfn_cuLaunchKernel launch;
    pfn_cuCtxSynchronize sync;
    CUmodule mod;
    CUfunction fn_idct;

    CUdeviceptr d_y_q, d_uv_q, d_y_pred, d_uv_pred, d_mb_skip, d_mb_mv;
    int16_t *h_y_q, *h_uv_q, *h_mb_mv;
    uint8_t *h_y_pred, *h_uv_pred, *h_mb_skip;
    size_t y_q_sz, uv_q_sz, y_pred_sz, uv_pred_sz, mb_skip_sz, mb_mv_sz;
    int last_surf_idx;
} gcl_dec_t;

typedef struct {
    int width, height;
    int mb_w, mb_h;
    int seq_sent;
    int num_surfaces;
    GCL_CUVIDPARSERPARAMS params;
    int pic_idx;
} gcl_parser_t;

typedef struct {
    gcl_dec_t *dec;
    const uint8_t *bitstream;
    const uint32_t *slice_offs;
    uint32_t n_slices;
    int s_start, s_end;
    int last_qp;
} gcl_dec_job_t;

static DWORD WINAPI gcl_dec_worker(LPVOID arg) {
    gcl_dec_job_t *j = (gcl_dec_job_t *)arg;
    gcl_dec_t *d = j->dec;
    size_t rcap = (size_t)d->mb_w * 2048 + 4096;
    uint8_t *rbsp = (uint8_t *)malloc(rcap);
    if (!rbsp) return 1;
    int qp = 24;
    for (int si = j->s_start; si < j->s_end; si++) {
        uint32_t off = j->slice_offs[si];
        uint32_t end = j->slice_offs[si + 1];
        if (end <= off) continue;
        /* Skip Annex-B start code + NAL header byte */
        const uint8_t *p = j->bitstream + off;
        size_t len = end - off;
        uint8_t nal_hdr = 0x65;
        if (len >= 4 && p[0] == 0 && p[1] == 0 && p[2] == 1) { nal_hdr = p[3]; p += 4; len -= 4; }
        else if (len >= 5 && p[0] == 0 && p[1] == 0 && p[2] == 0 && p[3] == 1) { nal_hdr = p[4]; p += 5; len -= 5; }
        if (len > 0) {
            int is_idr = ((nal_hdr & 0x1FU) == 5U) ? 1 : 0;
            int rqp = gcl_h264_decode_slice(p, len, rbsp, d->h_y_q, d->h_uv_q, d->h_y_pred, d->h_uv_pred,
                                            d->h_mb_skip, d->h_mb_mv, is_idr, d->mb_w, d->mb_h, 26);
            if (rqp >= 0) qp = rqp;
        }
    }
    j->last_qp = qp;
    free(rbsp);
    return 0;
}

/* Minimal RBSP / bit-reader for HEVC SPS & AV1 OBU Sequence Header */
typedef struct { const uint8_t *buf; size_t len, bit; } gcl_mbr_t;
static uint32_t mbr_get(gcl_mbr_t *r, int n) {
    uint32_t v = 0;
    for (int i = 0; i < n; i++) {
        size_t bi = r->bit >> 3;
        v <<= 1;
        if (bi < r->len && (r->buf[bi] & (0x80U >> (r->bit & 7)))) v |= 1U;
        r->bit++;
    }
    return v;
}
static uint32_t mbr_ue(gcl_mbr_t *r) {
    int lz = 0;
    while ((r->bit >> 3) < r->len && mbr_get(r, 1) == 0 && lz < 31) lz++;
    if (lz == 0) return 0;
    return ((1U << lz) - 1U) + mbr_get(r, lz);
}
static size_t gcl_strip_epb(const uint8_t *src, size_t len, uint8_t *dst, size_t cap) {
    size_t out = 0;
    int zeros = 0;
    for (size_t i = 0; i < len && out < cap; i++) {
        if (zeros == 2 && src[i] == 3) { zeros = 0; continue; }
        dst[out++] = src[i];
        zeros = (src[i] == 0) ? (zeros + 1) : 0;
    }
    return out;
}
static int gcl_hevc_parse_sps(const uint8_t *nal_pay, size_t len, int *out_w, int *out_h) {
    uint8_t rbsp[256];
    size_t rlen = gcl_strip_epb(nal_pay, len < 256 ? len : 256, rbsp, sizeof(rbsp));
    if (rlen < 16) return -1;
    gcl_mbr_t r = { rbsp, rlen, 0 };
    mbr_get(&r, 4); /* sps_video_parameter_set_id */
    uint32_t max_sub = mbr_get(&r, 3);
    mbr_get(&r, 1); /* sps_temporal_id_nesting_flag */
    /* profile_tier_level(1, max_sub): 12 bytes = 96 bits for general profile/level */
    for (int k = 0; k < 12; k++) mbr_get(&r, 8);
    uint8_t sub_p[8] = {0}, sub_l[8] = {0};
    for (uint32_t i = 0; i < max_sub && i < 8; i++) {
        sub_p[i] = (uint8_t)mbr_get(&r, 1);
        sub_l[i] = (uint8_t)mbr_get(&r, 1);
    }
    if (max_sub > 0) for (uint32_t i = max_sub; i < 8; i++) mbr_get(&r, 2);
    for (uint32_t i = 0; i < max_sub && i < 8; i++) {
        if (sub_p[i]) for (int k = 0; k < 11; k++) mbr_get(&r, 8);
        if (sub_l[i]) mbr_get(&r, 8);
    }
    mbr_ue(&r); /* sps_seq_parameter_set_id */
    uint32_t chroma = mbr_ue(&r);
    if (chroma == 3) mbr_get(&r, 1);
    uint32_t w = mbr_ue(&r);
    uint32_t h = mbr_ue(&r);
    if (w < 16 || h < 16 || w > 16384 || h > 16384) return -1;
    *out_w = (int)w; *out_h = (int)h;
    return 0;
}
static int gcl_av1_parse_seq_hdr(const uint8_t *pay, size_t len, int *out_w, int *out_h) {
    if (len < 6) return -1;
    gcl_mbr_t r = { pay, len, 0 };
    mbr_get(&r, 3); /* seq_profile */
    mbr_get(&r, 1); /* still_picture */
    uint32_t red = mbr_get(&r, 1);
    if (red) {
        mbr_get(&r, 5); /* seq_level_idx[0] */
    } else {
        uint32_t timing = mbr_get(&r, 1);
        uint32_t dec_model = 0;
        if (timing) {
            mbr_get(&r, 32); mbr_get(&r, 32);
            if (mbr_get(&r, 1)) mbr_ue(&r);
            dec_model = mbr_get(&r, 1);
            if (dec_model) { mbr_get(&r, 5); mbr_get(&r, 32); mbr_get(&r, 5); mbr_get(&r, 5); }
        }
        uint32_t init_disp = mbr_get(&r, 1);
        uint32_t op_cnt = mbr_get(&r, 5);
        for (uint32_t i = 0; i <= op_cnt; i++) {
            mbr_get(&r, 12);
            uint32_t lvl = mbr_get(&r, 5);
            if (lvl > 7) mbr_get(&r, 1);
            if (dec_model && mbr_get(&r, 1)) { mbr_get(&r, 16); mbr_get(&r, 16); mbr_get(&r, 1); }
            if (init_disp && mbr_get(&r, 1)) mbr_get(&r, 4);
        }
    }
    int wb = (int)mbr_get(&r, 4) + 1;
    int hb = (int)mbr_get(&r, 4) + 1;
    uint32_t w = mbr_get(&r, wb) + 1U;
    uint32_t h = mbr_get(&r, hb) + 1U;
    if (w < 16 || h < 16 || w > 16384 || h > 16384) return -1;
    *out_w = (int)w; *out_h = (int)h;
    return 0;
}

__declspec(dllexport) CUresult CUDAAPI cuvidGetDecoderCaps(GCL_CUVIDDECODECAPS *pdc) {    if (!pdc) return CUDA_ERROR_INVALID_VALUE;
    if (pdc->eCodecType == 4 /* H264 */ && pdc->eChromaFormat == 1 && pdc->nBitDepthMinus8 == 0) {
        pdc->bIsSupported = 1;
        pdc->nNumNVDECs = 1;
        pdc->nOutputFormatMask = 1; /* NV12 */
        pdc->nMaxWidth = 4096;
        pdc->nMaxHeight = 4096;
        pdc->nMaxMBCount = 65536;
        pdc->nMinWidth = 16;
        pdc->nMinHeight = 16;
    } else if ((pdc->eCodecType == 8 /* HEVC */ || pdc->eCodecType == 11 /* AV1 */) && pdc->eChromaFormat == 1 && pdc->nBitDepthMinus8 <= 2) {
        /* Hardware NVDEC5 (0xC7B0+) supports HEVC & AV1 8-bit/10-bit up to 8192x8192 */
        pdc->bIsSupported = 1;
        pdc->nNumNVDECs = 1;
        pdc->nOutputFormatMask = 3; /* NV12 | P016 */
        pdc->nMaxWidth = 8192;
        pdc->nMaxHeight = 8192;
        pdc->nMaxMBCount = 262144;
        pdc->nMinWidth = 64;
        pdc->nMinHeight = 64;
    } else {
        pdc->bIsSupported = 0;
    }
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidCreateVideoParser(void **pObj, GCL_CUVIDPARSERPARAMS *pParams) {
    if (!pObj || !pParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_parser_t *ps = (gcl_parser_t *)calloc(1, sizeof(*ps));
    if (!ps) return CUDA_ERROR_OUT_OF_MEMORY;
    ps->params = *pParams;
    ps->num_surfaces = (pParams->ulMaxNumDecodeSurfaces >= 4 && pParams->ulMaxNumDecodeSurfaces <= 32)
        ? (int)pParams->ulMaxNumDecodeSurfaces : 4;
    *pObj = ps;
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidDestroyVideoParser(void *obj) {
    free(obj);
    return CUDA_SUCCESS;
}

static void parser_flush_frame(gcl_parser_t *ps, const uint8_t *buf, uint32_t end_off, uint32_t *slice_offs, uint32_t n_slices, int is_intra, int64_t ts) {
    if (n_slices == 0 || ps->width <= 0 || ps->height <= 0) return;
    slice_offs[n_slices] = end_off;
    GCL_CUVIDPICPARAMS pp;
    memset(&pp, 0, sizeof(pp));
    pp.pic_width_in_mbs = ps->mb_w;
    pp.frame_height_in_mbs = ps->mb_h;
    pp.curr_pic_idx = ps->pic_idx;
    pp.nBitstreamDataLen = end_off;
    pp.pBitstreamData = buf;
    pp.nNumSlices = n_slices;
    pp.pSliceDataOffsets = slice_offs;
    pp.intra_pic_flag = is_intra;
    pp.ref_pic_flag = 1;
    if (ps->params.pfnDecodePicture) ps->params.pfnDecodePicture(ps->params.pUserData, &pp);
    if (ps->params.pfnDisplayPicture) {
        struct { int picture_index; int progressive_frame; int top_field_first; int repeat_first_field; int64_t timestamp; } di = { ps->pic_idx, 1, 0, 0, ts };
        ps->params.pfnDisplayPicture(ps->params.pUserData, &di);
    }
    int mod_n = (ps->num_surfaces >= 1) ? ps->num_surfaces : 4;
    ps->pic_idx = (ps->pic_idx + 1) % mod_n;
}

__declspec(dllexport) CUresult CUDAAPI cuvidParseVideoData(void *obj, GCL_CUVIDSOURCEDATAPACKET *pkt) {
    gcl_parser_t *ps = (gcl_parser_t *)obj;
    if (!ps || !pkt) return CUDA_ERROR_INVALID_VALUE;
    if (!pkt->payload || !pkt->payload_size) {
        if ((pkt->flags & 0x1UL /* CUVID_PKT_ENDOFSTREAM */) && ps->params.pfnDisplayPicture) {
            ps->params.pfnDisplayPicture(ps->params.pUserData, NULL);
        }
        return CUDA_SUCCESS;
    }

    const uint8_t *buf = pkt->payload;
    size_t len = (size_t)pkt->payload_size;
    uint32_t *slice_offs = (uint32_t *)malloc(sizeof(uint32_t) * 512);
    uint32_t n_slices = 0;
    if (!slice_offs) return CUDA_ERROR_OUT_OF_MEMORY;

    /* AV1 OBU parser (CodecType == 11) */
    if (ps->params.CodecType == 11) {
        size_t p = 0;
        while (p < len) {
            uint8_t hdr = buf[p++];
            uint8_t obu_type = (hdr >> 3) & 0x0FU;
            int has_ext = (hdr >> 2) & 1;
            int has_sz = (hdr >> 1) & 1;
            if (has_ext && p < len) p++;
            size_t obu_sz = len - p;
            if (has_sz) {
                obu_sz = 0;
                for (int sh = 0; sh < 56 && p < len; sh += 7) {
                    uint8_t b = buf[p++];
                    obu_sz |= ((size_t)(b & 0x7FU)) << sh;
                    if (!(b & 0x80U)) break;
                }
            }
            if (p + obu_sz > len) obu_sz = len - p;
            if (obu_type == 1 /* OBU_SEQUENCE_HEADER */) {
                int w = 0, h = 0;
                if (gcl_av1_parse_seq_hdr(buf + p, obu_sz, &w, &h) == 0 && w > 0 && h > 0) {
                    int chg = (ps->width != w || ps->height != h);
                    ps->width = w; ps->height = h;
                    ps->mb_w = (w + 15) / 16; ps->mb_h = (h + 15) / 16;
                    if ((!ps->seq_sent || chg) && ps->params.pfnSequenceCallback) {
                        GCL_CUVIDEOFORMAT fmt; memset(&fmt, 0, sizeof(fmt));
                        fmt.codec = 11; fmt.chroma_format = 1;
                        fmt.min_num_decode_surfaces = 4;
                        fmt.coded_width = (unsigned)w; fmt.coded_height = (unsigned)h;
                        fmt.display_area.right = w; fmt.display_area.bottom = h;
                        fmt.progressive_sequence = 1;
                        int rs = ps->params.pfnSequenceCallback(ps->params.pUserData, &fmt);
                        if (rs >= 4 && rs <= 32) ps->num_surfaces = rs;
                        ps->seq_sent = 1;
                    }
                }
            } else if ((obu_type == 3 || obu_type == 6) && n_slices < 511) {
                slice_offs[n_slices++] = (uint32_t)p;
            }
            p += obu_sz;
        }
        if (n_slices > 0) parser_flush_frame(ps, buf, (uint32_t)len, slice_offs, n_slices, 1, pkt->timestamp);
        if ((pkt->flags & 0x1UL) && ps->params.pfnDisplayPicture) ps->params.pfnDisplayPicture(ps->params.pUserData, NULL);
        free(slice_offs);
        return CUDA_SUCCESS;
    }

    /* HEVC Annex-B NAL parser (CodecType == 8) */
    if (ps->params.CodecType == 8) {
        size_t i = 0;
        int cur_is_intra = 1;
        while (i + 5 <= len) {
            size_t sc = 0;
            if (buf[i] == 0 && buf[i+1] == 0 && buf[i+2] == 1) sc = 3;
            else if (buf[i] == 0 && buf[i+1] == 0 && buf[i+2] == 0 && buf[i+3] == 1) sc = 4;
            if (!sc) { i++; continue; }
            size_t ns = i + sc;
            size_t nx = ns + 2;
            while (nx + 3 <= len) {
                if (buf[nx] == 0 && buf[nx+1] == 0 && (buf[nx+2] == 1 || (nx + 3 < len && buf[nx+2] == 0 && buf[nx+3] == 1))) break;
                nx++;
            }
            if (nx + 3 > len) nx = len;
            uint8_t ntype = (buf[ns] >> 1) & 0x3FU;
            if (ntype == 33 /* HEVC SPS */ && nx > ns + 2) {
                int w = 0, h = 0;
                if (gcl_hevc_parse_sps(buf + ns + 2, nx - ns - 2, &w, &h) == 0 && w > 0 && h > 0) {
                    int chg = (ps->width != w || ps->height != h);
                    ps->width = w; ps->height = h;
                    ps->mb_w = (w + 15) / 16; ps->mb_h = (h + 15) / 16;
                    if ((!ps->seq_sent || chg) && ps->params.pfnSequenceCallback) {
                        GCL_CUVIDEOFORMAT fmt; memset(&fmt, 0, sizeof(fmt));
                        fmt.codec = 8; fmt.chroma_format = 1;
                        fmt.min_num_decode_surfaces = 4;
                        fmt.coded_width = (unsigned)w; fmt.coded_height = (unsigned)h;
                        fmt.display_area.right = w; fmt.display_area.bottom = h;
                        fmt.progressive_sequence = 1;
                        int rs = ps->params.pfnSequenceCallback(ps->params.pUserData, &fmt);
                        if (rs >= 4 && rs <= 32) ps->num_surfaces = rs;
                        ps->seq_sent = 1;
                    }
                }
            } else if ((ntype <= 21) && n_slices < 511) {
                if (n_slices == 0) cur_is_intra = (ntype >= 16 && ntype <= 21) ? 1 : 0;
                slice_offs[n_slices++] = (uint32_t)i;
            }
            i = nx;
        }
        if (n_slices > 0) parser_flush_frame(ps, buf, (uint32_t)len, slice_offs, n_slices, cur_is_intra, pkt->timestamp);
        if ((pkt->flags & 0x1UL) && ps->params.pfnDisplayPicture) ps->params.pfnDisplayPicture(ps->params.pUserData, NULL);
        free(slice_offs);
        return CUDA_SUCCESS;
    }

    size_t i = 0;
    int cur_is_intra = 1;
    while (i + 4 <= len) {
        size_t sc_len = 0;
        if (buf[i] == 0 && buf[i + 1] == 0 && buf[i + 2] == 1) sc_len = 3;
        else if (i + 4 < len && buf[i] == 0 && buf[i + 1] == 0 && buf[i + 2] == 0 && buf[i + 3] == 1) sc_len = 4;
        if (!sc_len) { i++; continue; }
        size_t nal_start = i + sc_len;
        size_t next = nal_start + 1;
        while (next + 3 <= len) {
            if (buf[next] == 0 && buf[next + 1] == 0 && (buf[next + 2] == 1 || (next + 3 < len && buf[next + 2] == 0 && buf[next + 3] == 1))) break;
            next++;
        }
        if (next + 3 > len) next = len;
        uint8_t nal_type = buf[nal_start] & 0x1F;
        if (nal_type == 7 /* SPS */) {
            if (n_slices > 0) {
                parser_flush_frame(ps, buf, (uint32_t)i, slice_offs, n_slices, cur_is_intra, pkt->timestamp);
                n_slices = 0;
            }
            int w = 0, h = 0;
            if (gcl_h264_parse_sps(buf + nal_start + 1, next - nal_start - 1, &w, &h) == 0 && w > 0 && h > 0) {
                int dim_changed = (ps->width != w || ps->height != h);
                ps->width = w; ps->height = h;
                ps->mb_w = (w + 15) / 16; ps->mb_h = (h + 15) / 16;
                if ((!ps->seq_sent || dim_changed) && ps->params.pfnSequenceCallback) {
                    GCL_CUVIDEOFORMAT fmt;
                    memset(&fmt, 0, sizeof(fmt));
                    fmt.codec = 4; fmt.chroma_format = 1;
                    fmt.min_num_decode_surfaces = 4;
                    fmt.coded_width = (unsigned)ps->mb_w * 16;
                    fmt.coded_height = (unsigned)ps->mb_h * 16;
                    fmt.display_area.right = w;
                    fmt.display_area.bottom = h;
                    fmt.progressive_sequence = 1;
                    int ret_surfs = ps->params.pfnSequenceCallback(ps->params.pUserData, &fmt);
                    if (ret_surfs >= 4 && ret_surfs <= 32) ps->num_surfaces = ret_surfs;
                    ps->seq_sent = 1;
                }
            }
        } else if ((nal_type == 5 || nal_type == 1) && n_slices < 511) {
            /* Detect new picture when first_mb_in_slice == 0 (MSB of payload byte is 1 in Exp-Golomb!) */
            if (n_slices > 0 && (nal_start + 1) < next && (buf[nal_start + 1] & 0x80U)) {
                parser_flush_frame(ps, buf, (uint32_t)i, slice_offs, n_slices, cur_is_intra, pkt->timestamp);
                n_slices = 0;
            }
            if (n_slices == 0) cur_is_intra = (nal_type == 5) ? 1 : 0;
            slice_offs[n_slices++] = (uint32_t)i;
        }
        i = next;
    }

    if (n_slices > 0) {
        parser_flush_frame(ps, buf, (uint32_t)len, slice_offs, n_slices, cur_is_intra, pkt->timestamp);
    }
    if ((pkt->flags & 0x1UL /* CUVID_PKT_ENDOFSTREAM */) && ps->params.pfnDisplayPicture) {
        ps->params.pfnDisplayPicture(ps->params.pUserData, NULL);
    }
    free(slice_offs);
    return CUDA_SUCCESS;
}

static void dec_free_buffers(gcl_dec_t *d) {
    for (int i = 0; i < d->num_surfaces && i < 32; i++) {
        if (d->d_surf[i]) { d->mem_free(d->d_surf[i]); d->d_surf[i] = 0; }
        d->surf_status[i] = 0;
    }
    if (d->d_y_q)     { d->mem_free(d->d_y_q); d->d_y_q = 0; }
    if (d->d_uv_q)    { d->mem_free(d->d_uv_q); d->d_uv_q = 0; }
    if (d->d_y_pred)  { d->mem_free(d->d_y_pred); d->d_y_pred = 0; }
    if (d->d_uv_pred) { d->mem_free(d->d_uv_pred); d->d_uv_pred = 0; }
    if (d->d_mb_skip) { d->mem_free(d->d_mb_skip); d->d_mb_skip = 0; }
    if (d->d_mb_mv)   { d->mem_free(d->d_mb_mv); d->d_mb_mv = 0; }
    if (d->h_y_q)     { d->host_free(d->h_y_q); d->h_y_q = NULL; }
    if (d->h_uv_q)    { d->host_free(d->h_uv_q); d->h_uv_q = NULL; }
    if (d->h_y_pred)  { d->host_free(d->h_y_pred); d->h_y_pred = NULL; }
    if (d->h_uv_pred) { d->host_free(d->h_uv_pred); d->h_uv_pred = NULL; }
    if (d->h_mb_skip) { d->host_free(d->h_mb_skip); d->h_mb_skip = NULL; }
    if (d->h_mb_mv)   { d->host_free(d->h_mb_mv); d->h_mb_mv = NULL; }
}

static CUresult dec_alloc_buffers(gcl_dec_t *d, unsigned long coded_w, unsigned long coded_h,
                                  unsigned long target_w, unsigned long target_h, unsigned long req_surfs) {
    d->width = (int)target_w; d->height = (int)target_h;
    d->mb_w = (int)((coded_w + 15) / 16);
    d->mb_h = (int)((coded_h + 15) / 16);
    d->total_mbs = d->mb_w * d->mb_h;
    d->pitch = (d->width + 255) & ~255;
    d->surf_sz = (size_t)d->pitch * d->height * 3 / 2;
    int ns = (int)req_surfs;
    if (ns < 4) ns = 4;
    if (ns > 32) ns = 32;
    d->num_surfaces = ns;
    for (int i = 0; i < d->num_surfaces; i++) {
        if (d->mem_alloc(&d->d_surf[i], d->surf_sz) != 0) return CUDA_ERROR_OUT_OF_MEMORY;
        d->surf_status[i] = 0;
    }
    d->y_q_sz     = (size_t)d->total_mbs * 256 * sizeof(int16_t);
    d->uv_q_sz    = (size_t)d->total_mbs * 128 * sizeof(int16_t);
    d->y_pred_sz  = ((size_t)d->total_mbs + 15) & ~(size_t)15;
    d->uv_pred_sz = ((size_t)d->total_mbs * 4 + 15) & ~(size_t)15;
    d->mb_skip_sz = ((size_t)d->total_mbs + 15) & ~(size_t)15;
    d->mb_mv_sz   = (((size_t)d->total_mbs * 2 * sizeof(int16_t)) + 15) & ~(size_t)15;
    d->last_surf_idx = -1;
    if (d->mem_alloc(&d->d_y_q, d->y_q_sz) != 0 ||
        d->mem_alloc(&d->d_uv_q, d->uv_q_sz) != 0 ||
        d->mem_alloc(&d->d_y_pred, d->y_pred_sz) != 0 ||
        d->mem_alloc(&d->d_uv_pred, d->uv_pred_sz) != 0 ||
        d->mem_alloc(&d->d_mb_skip, d->mb_skip_sz) != 0 ||
        d->mem_alloc(&d->d_mb_mv, d->mb_mv_sz) != 0 ||
        d->host_alloc((void **)&d->h_y_q, d->y_q_sz) != 0 ||
        d->host_alloc((void **)&d->h_uv_q, d->uv_q_sz) != 0 ||
        d->host_alloc((void **)&d->h_y_pred, d->y_pred_sz) != 0 ||
        d->host_alloc((void **)&d->h_uv_pred, d->uv_pred_sz) != 0 ||
        d->host_alloc((void **)&d->h_mb_skip, d->mb_skip_sz) != 0 ||
        d->host_alloc((void **)&d->h_mb_mv, d->mb_mv_sz) != 0) {
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    memset(d->h_mb_skip, 0, d->mb_skip_sz);
    memset(d->h_mb_mv, 0, d->mb_mv_sz);
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidCreateDecoder(void **phDecoder, void *pdci) {
    if (!phDecoder || !pdci) return CUDA_ERROR_INVALID_VALUE;
    const GCL_CUVIDDECODECREATEINFO *ci = (const GCL_CUVIDDECODECREATEINFO *)pdci;
    unsigned long coded_w = ci->ulWidth;
    unsigned long coded_h = ci->ulHeight;
    unsigned long target_w = ci->ulTargetWidth ? ci->ulTargetWidth : coded_w;
    unsigned long target_h = ci->ulTargetHeight ? ci->ulTargetHeight : coded_h;
    if (!coded_w || !coded_h || coded_w > 8192 || coded_h > 8192) return CUDA_ERROR_INVALID_VALUE;

    gcl_dec_t *d = (gcl_dec_t *)calloc(1, sizeof(*d));
    if (!d) return CUDA_ERROR_OUT_OF_MEMORY;
    HMODULE cu = GetModuleHandleA("nvcuda.dll");
    if (!cu) cu = LoadLibraryA("nvcuda.dll");
    if (!cu) { free(d); return CUDA_ERROR_INVALID_VALUE; }
    d->mod_load   = (pfn_cuModuleLoadData)GetProcAddress(cu, "cuModuleLoadData");
    d->mod_fn     = (pfn_cuModuleGetFunction)GetProcAddress(cu, "cuModuleGetFunction");
    d->mod_unload = (pfn_cuModuleUnload)GetProcAddress(cu, "cuModuleUnload");
    d->mem_alloc  = (pfn_cuMemAlloc_v2)GetProcAddress(cu, "cuMemAlloc_v2");
    d->mem_free   = (pfn_cuMemFree_v2)GetProcAddress(cu, "cuMemFree_v2");
    d->h2d        = (pfn_cuMemcpyHtoD_v2)GetProcAddress(cu, "cuMemcpyHtoD_v2");
    d->host_alloc = (pfn_cuMemAllocHost_v2)GetProcAddress(cu, "cuMemAllocHost_v2");
    d->host_free  = (pfn_cuMemFreeHost)GetProcAddress(cu, "cuMemFreeHost");
    d->launch     = (pfn_cuLaunchKernel)GetProcAddress(cu, "cuLaunchKernel");
    d->sync       = (pfn_cuCtxSynchronize)GetProcAddress(cu, "cuCtxSynchronize");

    d->vid_lock = (gcl_vid_lock_t *)ci->vidLock;
    SYSTEM_INFO si; GetSystemInfo(&si);
    d->num_threads = (int)si.dwNumberOfProcessors;
    if (d->num_threads < 1) d->num_threads = 1;
    if (d->num_threads > 16) d->num_threads = 16;

    if (d->mod_load(&d->mod, g_gcl_video_cubin) != 0 ||
        d->mod_fn(&d->fn_idct, d->mod, "k_dec_mb_idct_recon") != 0) {
        free(d); return CUDA_ERROR_INVALID_VALUE;
    }
    if (dec_alloc_buffers(d, coded_w, coded_h, target_w, target_h, ci->ulNumDecodeSurfaces) != CUDA_SUCCESS) {
        dec_free_buffers(d);
        if (d->mod && d->mod_unload) d->mod_unload(d->mod);
        free(d);
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    *phDecoder = d;
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidReconfigureDecoder(void *hDecoder, GCL_CUVIDRECONFIGUREDECODERINFO *pReconfig) {
    gcl_dec_t *d = (gcl_dec_t *)hDecoder;
    if (!d || !pReconfig || !pReconfig->ulWidth || !pReconfig->ulHeight ||
        pReconfig->ulWidth > 8192 || pReconfig->ulHeight > 8192) {
        return CUDA_ERROR_INVALID_VALUE;
    }
    unsigned long tw = pReconfig->ulTargetWidth ? pReconfig->ulTargetWidth : pReconfig->ulWidth;
    unsigned long th = pReconfig->ulTargetHeight ? pReconfig->ulTargetHeight : pReconfig->ulHeight;
    unsigned long ns = pReconfig->ulNumDecodeSurfaces ? pReconfig->ulNumDecodeSurfaces : (unsigned long)d->num_surfaces;
    dec_free_buffers(d);
    return dec_alloc_buffers(d, pReconfig->ulWidth, pReconfig->ulHeight, tw, th, ns);
}

__declspec(dllexport) CUresult CUDAAPI cuvidDestroyDecoder(void *hDecoder) {
    gcl_dec_t *d = (gcl_dec_t *)hDecoder;
    if (!d) return CUDA_SUCCESS;
    dec_free_buffers(d);
    if (d->mod && d->mod_unload) d->mod_unload(d->mod);
    free(d);
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidDecodePicture(void *hDecoder, GCL_CUVIDPICPARAMS *pPic) {
    gcl_dec_t *d = (gcl_dec_t *)hDecoder;
    if (!d || !pPic || !pPic->pBitstreamData || !pPic->pSliceDataOffsets || !pPic->nNumSlices) {
        return CUDA_ERROR_INVALID_VALUE;
    }
    int ns = (int)pPic->nNumSlices;
    int nt = d->num_threads;
    if (nt > ns) nt = ns;
    int qp = 24;
    if (nt <= 1) {
        gcl_dec_job_t j = { d, pPic->pBitstreamData, pPic->pSliceDataOffsets, pPic->nNumSlices, 0, ns, 24 };
        gcl_dec_worker(&j);
        qp = j.last_qp;
    } else {
        gcl_dec_job_t jobs[16];
        HANDLE ths[16];
        int per = (ns + nt - 1) / nt;
        int launched = 0;
        for (int i = 0; i < nt; i++) {
            int ss = i * per, se = ss + per;
            if (ss >= ns) break;
            if (se > ns) se = ns;
            jobs[launched] = (gcl_dec_job_t){ d, pPic->pBitstreamData, pPic->pSliceDataOffsets, pPic->nNumSlices, ss, se, 24 };
            ths[launched] = CreateThread(NULL, 0, gcl_dec_worker, &jobs[launched], 0, NULL);
            launched++;
        }
        WaitForMultipleObjects((DWORD)launched, ths, TRUE, INFINITE);
        for (int i = 0; i < launched; i++) { qp = jobs[i].last_qp; CloseHandle(ths[i]); }
    }
    d->qp = qp;

    d->h2d(d->d_y_q, d->h_y_q, d->y_q_sz);
    d->h2d(d->d_uv_q, d->h_uv_q, d->uv_q_sz);
    d->h2d(d->d_y_pred, d->h_y_pred, d->y_pred_sz);
    d->h2d(d->d_uv_pred, d->h_uv_pred, d->uv_pred_sz);
    d->h2d(d->d_mb_skip, d->h_mb_skip, d->mb_skip_sz);
    d->h2d(d->d_mb_mv, d->h_mb_mv, d->mb_mv_sz);

    int si = pPic->curr_pic_idx % d->num_surfaces;
    CUdeviceptr out_y = d->d_surf[si];
    CUdeviceptr out_uv = out_y + (size_t)d->pitch * d->height;
    int ref_idx = (d->last_surf_idx >= 0) ? d->last_surf_idx : si;
    CUdeviceptr ref_y = d->d_surf[ref_idx];
    CUdeviceptr ref_uv = ref_y + (size_t)d->pitch * d->height;
    int uv_pitch = d->pitch;
    void *args[] = {
        &d->d_y_q, &d->d_uv_q, &d->d_y_pred, &d->d_uv_pred,
        &d->d_mb_skip, &d->d_mb_mv, &ref_y, &d->pitch, &ref_uv, &uv_pitch,
        &out_y, &d->pitch, &out_uv, &uv_pitch,
        &d->mb_w, &d->mb_h, &d->width, &d->height, &d->qp
    };
    if (d->launch(d->fn_idct, (unsigned)d->total_mbs, 1, 1, 32, 1, 1, 0, NULL, args, NULL) != 0) {
        d->surf_status[si] = 3; /* Error */
        return CUDA_ERROR_INVALID_VALUE;
    }
    d->sync();
    d->last_surf_idx = si;
    d->surf_status[si] = 2; /* cuvidDecodeStatus_Success */
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidGetDecodeStatus(void *hDecoder, int nPicIdx, int *pStatus) {
    gcl_dec_t *d = (gcl_dec_t *)hDecoder;
    if (pStatus) {
        if (d && d->num_surfaces > 0) {
            int st = d->surf_status[nPicIdx % d->num_surfaces];
            *pStatus = st ? st : 2;
        } else {
            *pStatus = 2;
        }
    }
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidMapVideoFrame64(void *hDecoder, int nPicIdx, uint64_t *pDevPtr, unsigned int *pPitch, void *pVPP) {
    gcl_dec_t *d = (gcl_dec_t *)hDecoder;
    (void)pVPP;
    if (!d || !pDevPtr || !pPitch) return CUDA_ERROR_INVALID_VALUE;
    *pDevPtr = d->d_surf[nPicIdx % d->num_surfaces];
    *pPitch = (unsigned int)d->pitch;
    return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidUnmapVideoFrame64(void *hDecoder, uint64_t devPtr) {
    (void)hDecoder; (void)devPtr; return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidMapVideoFrame(void *hDecoder, int nPicIdx, unsigned int *pDevPtr, unsigned int *pPitch, void *pVPP) {
    uint64_t va = 0;
    CUresult r = cuvidMapVideoFrame64(hDecoder, nPicIdx, &va, pPitch, pVPP);
    if (pDevPtr) *pDevPtr = (unsigned int)va;
    return r;
}

__declspec(dllexport) CUresult CUDAAPI cuvidUnmapVideoFrame(void *hDecoder, unsigned int devPtr) {
    (void)hDecoder; (void)devPtr; return CUDA_SUCCESS;
}

__declspec(dllexport) CUresult CUDAAPI cuvidCtxLockCreate(void **pLock, CUcontext ctx) {
    if (!pLock) return CUDA_ERROR_INVALID_VALUE;
    gcl_vid_lock_t *lk = (gcl_vid_lock_t *)calloc(1, sizeof(*lk));
    if (!lk) return CUDA_ERROR_OUT_OF_MEMORY;
    InitializeCriticalSection(&lk->cs);
    lk->ctx = ctx;
    HMODULE cu = GetModuleHandleA("nvcuda.dll");
    if (cu) {
        lk->push_ctx = (pfn_cuCtxPushCurrent_v2)GetProcAddress(cu, "cuCtxPushCurrent_v2");
        lk->pop_ctx  = (pfn_cuCtxPopCurrent_v2)GetProcAddress(cu, "cuCtxPopCurrent_v2");
    }
    *pLock = lk;
    return CUDA_SUCCESS;
}
__declspec(dllexport) CUresult CUDAAPI cuvidCtxLockDestroy(void *lck) {
    gcl_vid_lock_t *lk = (gcl_vid_lock_t *)lck;
    if (lk) { DeleteCriticalSection(&lk->cs); free(lk); }
    return CUDA_SUCCESS;
}
__declspec(dllexport) CUresult CUDAAPI cuvidCtxLock(void *lck, unsigned int flags) {
    (void)flags;
    gcl_vid_lock_t *lk = (gcl_vid_lock_t *)lck;
    if (lk) {
        EnterCriticalSection(&lk->cs);
        if (lk->ctx && lk->push_ctx) lk->push_ctx(lk->ctx);
    }
    return CUDA_SUCCESS;
}
__declspec(dllexport) CUresult CUDAAPI cuvidCtxUnlock(void *lck, unsigned int flags) {
    (void)flags;
    gcl_vid_lock_t *lk = (gcl_vid_lock_t *)lck;
    if (lk) {
        if (lk->ctx && lk->pop_ctx) { CUcontext prev = NULL; lk->pop_ctx(&prev); }
        LeaveCriticalSection(&lk->cs);
    }
    return CUDA_SUCCESS;
}
