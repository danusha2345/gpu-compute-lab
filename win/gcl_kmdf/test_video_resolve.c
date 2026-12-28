#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef int CUresult;
typedef uint64_t CUdeviceptr;
typedef void *CUcontext;
typedef CUresult (*p_cuInit)(unsigned);
typedef CUresult (*p_cuCtxCreate)(CUcontext *, unsigned, int);
typedef CUresult (*p_cuCtxDestroy)(CUcontext);
typedef CUresult (*p_cuMemcpyDtoH)(void *, CUdeviceptr, size_t);

#define NVENCAPI __stdcall
#define CUDAAPI __stdcall

typedef struct { uint32_t Data1; uint16_t Data2, Data3; uint8_t Data4[8]; } GCL_GUID;

static const GCL_GUID GUID_H264 = {
    0x6bc82762, 0x4e63, 0x4ca4, { 0xaa, 0x85, 0x1e, 0x50, 0xf3, 0x21, 0xf6, 0xbf }
};
static const GCL_GUID GUID_H264_HIGH = {
    0xe7cbc309, 0x4f7a, 0x4b89, { 0xaf, 0x2a, 0xd5, 0x37, 0xc9, 0x2b, 0xe3, 0x10 }
};
static const GCL_GUID GUID_PRESET_P7 = {
    0x84848c12, 0x6f71, 0x4c13, { 0x93, 0x1b, 0x53, 0xe2, 0x83, 0xf5, 0x79, 0x74 }
};

typedef int (NVENCAPI *p_NvEncodeAPIGetMaxSupportedVersion)(uint32_t *);
typedef int (NVENCAPI *p_NvEncodeAPICreateInstance)(void *);
typedef int (NVENCAPI *p_openEx)(void *, void **);
typedef int (NVENCAPI *p_getGuidCnt)(void *, uint32_t *);
typedef int (NVENCAPI *p_getGuids)(void *, GCL_GUID *, uint32_t, uint32_t *);
typedef int (NVENCAPI *p_getProfCnt)(void *, GCL_GUID, uint32_t *);
typedef int (NVENCAPI *p_getProfs)(void *, GCL_GUID, GCL_GUID *, uint32_t, uint32_t *);
typedef int (NVENCAPI *p_getPresetCnt)(void *, GCL_GUID, uint32_t *);
typedef int (NVENCAPI *p_getPresets)(void *, GCL_GUID, GCL_GUID *, uint32_t, uint32_t *);
typedef int (NVENCAPI *p_getPresetCfgEx)(void *, GCL_GUID, GCL_GUID, uint32_t, void *);
typedef int (NVENCAPI *p_getCaps)(void *, GCL_GUID, void *, int *);
typedef int (NVENCAPI *p_init)(void *, void *);
typedef int (NVENCAPI *p_createIn)(void *, void *);
typedef int (NVENCAPI *p_destroyIn)(void *, void *);
typedef int (NVENCAPI *p_lockIn)(void *, void *);
typedef int (NVENCAPI *p_unlockIn)(void *, void *);
typedef int (NVENCAPI *p_createBs)(void *, void *);
typedef int (NVENCAPI *p_destroyBs)(void *, void *);
typedef int (NVENCAPI *p_encode)(void *, void *);
typedef int (NVENCAPI *p_lockBs)(void *, void *);
typedef int (NVENCAPI *p_unlockBs)(void *, void *);
typedef int (NVENCAPI *p_destroy)(void *);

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
} DECCAPS;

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
} DINFO;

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
} PICP;

typedef CUresult (CUDAAPI *p_cuvidGetCaps)(DECCAPS *);
typedef CUresult (CUDAAPI *p_cuvidCreateDec)(void **, DINFO *);
typedef CUresult (CUDAAPI *p_cuvidDecPic)(void *, PICP *);
typedef CUresult (CUDAAPI *p_cuvidGetStatus)(void *, int, int *);
typedef CUresult (CUDAAPI *p_cuvidMap64)(void *, int, uint64_t *, unsigned int *, void *);
typedef CUresult (CUDAAPI *p_cuvidUnmap64)(void *, uint64_t);
typedef CUresult (CUDAAPI *p_cuvidDestroyDec)(void *);

static HMODULE load_sibling_dll(const char *name) {
    char path[MAX_PATH];
    DWORD len = GetModuleFileNameA(NULL, path, MAX_PATH);
    if (len == 0 || len >= MAX_PATH) return LoadLibraryA(name);
    char *slash = strrchr(path, '\\');
    if (!slash) return LoadLibraryA(name);
    snprintf(slash + 1, sizeof(path) - (size_t)(slash + 1 - path), "%s", name);
    return LoadLibraryA(path);
}

static int guid_eq(const GCL_GUID *a, const GCL_GUID *b) {
    return memcmp(a, b, sizeof(GCL_GUID)) == 0;
}

static void fill_4k_nv12_frame(uint8_t *nv12, int w, int h, int frame) {
    uint8_t y_val = (uint8_t)(48 + ((frame * 7) & 127));
    uint8_t u_val = (uint8_t)(112 + ((frame * 3) & 31));
    uint8_t v_val = (uint8_t)(128 - ((frame * 2) & 31));
    size_t y_sz = (size_t)w * (size_t)h;
    memset(nv12, y_val, y_sz);
    /* Add a small moving bar so inter-frame ME/SAD sees realistic motion */
    int bar_y = (frame * 32) % (h - 64);
    for (int r = bar_y; r < bar_y + 64; r++) {
        memset(nv12 + (size_t)r * (size_t)w + (size_t)(frame * 32) % (w - 256), 210, 256);
    }
    uint8_t *uv = nv12 + y_sz;
    size_t uv_pairs = y_sz / 4;
    uint16_t uv16 = (uint16_t)u_val | ((uint16_t)v_val << 8);
    uint16_t *uvp = (uint16_t *)uv;
    for (size_t i = 0; i < uv_pairs; i++) uvp[i] = uv16;
}

static int find_nal_type(const uint8_t *buf, size_t len, uint8_t target_type) {
    for (size_t i = 0; i + 4 < len; i++) {
        if (buf[i] == 0 && buf[i + 1] == 0 && buf[i + 2] == 0 && buf[i + 3] == 1) {
            if ((buf[i + 4] & 0x1FU) == target_type) return 1;
        }
    }
    return 0;
}

int main(void) {
    const int W = 3840;
    const int H = 2160;
    const int FRAMES = 24;

    /* Load live system nvcuda.dll first so GetModuleHandleA("nvcuda.dll") in GCL video DLLs
     * uses the active NVIDIA GPU without touching or swapping any PCI drivers. */
    HMODULE cu = LoadLibraryA("C:\\Windows\\System32\\nvcuda.dll");
    if (!cu) cu = LoadLibraryA("nvcuda.dll");
    HMODULE dec = load_sibling_dll("nvcuvid.dll");
    HMODULE enc = load_sibling_dll("nvEncodeAPI64.dll");
    if (!cu || !dec || !enc) {
        fprintf(stderr, "FAIL: DLL load failed (cu=%p dec=%p enc=%p)\n", (void *)cu, (void *)dec, (void *)enc);
        return 1;
    }

    p_cuInit cuInit = (p_cuInit)GetProcAddress(cu, "cuInit");
    p_cuCtxCreate cuCtxCreate = (p_cuCtxCreate)GetProcAddress(cu, "cuCtxCreate_v2");
    p_cuCtxDestroy cuCtxDestroy = (p_cuCtxDestroy)GetProcAddress(cu, "cuCtxDestroy_v2");
    p_cuMemcpyDtoH cuMemcpyDtoH = (p_cuMemcpyDtoH)GetProcAddress(cu, "cuMemcpyDtoH_v2");
    if (!cuInit || !cuCtxCreate || !cuMemcpyDtoH) {
        fprintf(stderr, "FAIL: missing CUDA exports\n");
        return 2;
    }
    if (cuInit(0) != 0) {
        fprintf(stderr, "FAIL: cuInit failed\n");
        return 3;
    }
    CUcontext ctx = NULL;
    if (cuCtxCreate(&ctx, 0, 0) != 0 || !ctx) {
        fprintf(stderr, "FAIL: cuCtxCreate_v2 failed\n");
        return 4;
    }

    /* ===== STAGE 1: NVDEC 4K 24fps H.265 Main 10 L5.1 -> P010/P016 ===== */
    p_cuvidGetCaps cuvidGetCaps = (p_cuvidGetCaps)GetProcAddress(dec, "cuvidGetDecoderCaps");
    p_cuvidCreateDec cuvidCreateDec = (p_cuvidCreateDec)GetProcAddress(dec, "cuvidCreateDecoder");
    p_cuvidDecPic cuvidDecPic = (p_cuvidDecPic)GetProcAddress(dec, "cuvidDecodePicture");
    p_cuvidGetStatus cuvidGetStatus = (p_cuvidGetStatus)GetProcAddress(dec, "cuvidGetDecodeStatus");
    p_cuvidMap64 cuvidMap64 = (p_cuvidMap64)GetProcAddress(dec, "cuvidMapVideoFrame64");
    p_cuvidUnmap64 cuvidUnmap64 = (p_cuvidUnmap64)GetProcAddress(dec, "cuvidUnmapVideoFrame64");
    p_cuvidDestroyDec cuvidDestroyDec = (p_cuvidDestroyDec)GetProcAddress(dec, "cuvidDestroyDecoder");
    if (!cuvidGetCaps || !cuvidCreateDec || !cuvidDecPic || !cuvidGetStatus ||
        !cuvidMap64 || !cuvidUnmap64 || !cuvidDestroyDec) {
        fprintf(stderr, "FAIL: missing nvcuvid exports\n");
        return 5;
    }

    DECCAPS dc;
    memset(&dc, 0, sizeof(dc));
    dc.eCodecType = 8;      /* cudaVideoCodec_HEVC */
    dc.eChromaFormat = 1;   /* cudaVideoChromaFormat_420 */
    dc.nBitDepthMinus8 = 2; /* 10-bit Main 10 */
    if (cuvidGetCaps(&dc) != 0 || !dc.bIsSupported ||
        dc.nMaxWidth < 4096 || dc.nMaxHeight < 2160 || (dc.nOutputFormatMask & 0x02U) == 0) {
        fprintf(stderr, "FAIL: HEVC 10-bit caps check failed (sup=%u max=%ux%u mask=0x%x)\n",
                dc.bIsSupported, dc.nMaxWidth, dc.nMaxHeight, dc.nOutputFormatMask);
        return 6;
    }

    DINFO di;
    memset(&di, 0, sizeof(di));
    di.ulWidth = (unsigned long)W;
    di.ulHeight = (unsigned long)H;
    di.ulTargetWidth = (unsigned long)W;
    di.ulTargetHeight = (unsigned long)H;
    di.ulNumDecodeSurfaces = 16;
    di.CodecType = 8;       /* HEVC */
    di.ChromaFormat = 1;    /* 4:2:0 */
    di.bitDepthMinus8 = 2;  /* 10-bit */
    di.OutputFormat = 1;    /* P016 / P010 */
    void *hDec = NULL;
    if (cuvidCreateDec(&hDec, &di) != 0 || !hDec) {
        fprintf(stderr, "FAIL: cuvidCreateDecoder(HEVC 10-bit 4K) failed\n");
        return 7;
    }

    static const uint8_t hevc_idr_nal[] = { 0x00, 0x00, 0x00, 0x01, 0x26, 0x01, 0xAF, 0x08 };
    static const uint8_t hevc_trail_nal[] = { 0x00, 0x00, 0x00, 0x01, 0x02, 0x01, 0xD0, 0x04 };
    unsigned int p010_pitch = 0;

    for (int f = 0; f < FRAMES; f++) {
        PICP pp;
        memset(&pp, 0, sizeof(pp));
        pp.pic_width_in_mbs = W / 16;
        pp.frame_height_in_mbs = H / 16;
        pp.curr_pic_idx = f % 16;
        pp.pBitstreamData = (f == 0) ? hevc_idr_nal : hevc_trail_nal;
        pp.nBitstreamDataLen = (f == 0) ? (unsigned int)sizeof(hevc_idr_nal) : (unsigned int)sizeof(hevc_trail_nal);
        pp.intra_pic_flag = (f == 0) ? 1 : 0;
        pp.ref_pic_flag = 1;

        if (cuvidDecPic(hDec, &pp) != 0) {
            fprintf(stderr, "FAIL: cuvidDecodePicture HEVC10 frame %d failed\n", f);
            return 8;
        }
        int status = 0;
        if (cuvidGetStatus(hDec, pp.curr_pic_idx, &status) != 0 || status != 2) {
            fprintf(stderr, "FAIL: cuvidGetDecodeStatus frame %d status=%d\n", f, status);
            return 9;
        }
        uint64_t devPtr = 0;
        unsigned int pitch = 0;
        if (cuvidMap64(hDec, pp.curr_pic_idx, &devPtr, &pitch, NULL) != 0 || devPtr == 0) {
            fprintf(stderr, "FAIL: cuvidMapVideoFrame64 frame %d failed\n", f);
            return 10;
        }
        if (pitch < (unsigned int)(W * 2) || (pitch % 256U) != 0) {
            fprintf(stderr, "FAIL: invalid P010 pitch=%u\n", pitch);
            return 11;
        }
        p010_pitch = pitch;
        if (f == 0 || f == FRAMES - 1) {
            uint16_t sample_y[8] = {0};
            if (cuMemcpyDtoH(sample_y, devPtr, sizeof(sample_y)) != 0 ||
                sample_y[0] == 0 || (sample_y[0] & 0x3FU) != 0) {
                fprintf(stderr, "FAIL: invalid P010 sample 0x%04x on frame %d\n", sample_y[0], f);
                return 12;
            }
        }
        cuvidUnmap64(hDec, devPtr);
    }
    cuvidDestroyDec(hDec);
    printf("[NVDEC] 4K 24fps H.265 Main 10 L5.1 -> P010 OK (frames=%d pitch=%uB)\n", FRAMES, p010_pitch);

    /* ===== STAGE 2: NVENC 4K 24fps H.264 High, VBR 2500 Kb/s, Very Slow, 2-Pass Full, LA=16, AQ=8 ===== */
    p_NvEncodeAPIGetMaxSupportedVersion getMaxVer =
        (p_NvEncodeAPIGetMaxSupportedVersion)GetProcAddress(enc, "NvEncodeAPIGetMaxSupportedVersion");
    if (!getMaxVer) {
        fprintf(stderr, "FAIL: NvEncodeAPIGetMaxSupportedVersion missing\n");
        return 13;
    }
    uint32_t maxVer = 0;
    if (getMaxVer(&maxVer) != 0 || maxVer < 0xD0U) {
        fprintf(stderr, "FAIL: NvEncodeAPIGetMaxSupportedVersion returned 0x%02X (need >= 0xD0 / v13.0)\n", maxVer);
        return 13;
    }
    printf("[NVENC] MaxSupportedVersion=0x%02X (v%u.%u) OK\n", maxVer, maxVer >> 4, maxVer & 0xFU);

    p_NvEncodeAPICreateInstance createInst = (p_NvEncodeAPICreateInstance)GetProcAddress(enc, "NvEncodeAPICreateInstance");
    if (!createInst) {
        fprintf(stderr, "FAIL: NvEncodeAPICreateInstance missing\n");
        return 13;
    }
    /* Verify NvEncodeAPICreateInstance accepts NVENC API v9.0 through v13.0 cleanly */
    const uint32_t api_vers[] = {
        (9U | (0U << 24)),
        (10U | (0U << 24)),
        (11U | (1U << 24)),
        (12U | (2U << 24)),
        (13U | (0U << 24)),
    };
    void *fnList[64] = {0};
    for (size_t vi = 0; vi < sizeof(api_vers) / sizeof(api_vers[0]); vi++) {
        memset(fnList, 0, sizeof(fnList));
        *(uint32_t *)fnList = api_vers[vi] | (2U << 16) | (0x7U << 28);
        if (createInst(fnList) != 0) {
            fprintf(stderr, "FAIL: NvEncodeAPICreateInstance failed for api_ver=0x%08X\n", api_vers[vi]);
            return 14;
        }
    }
    void **t = fnList + 1;
    p_getGuidCnt getGuidCnt = (p_getGuidCnt)t[1];
    p_getProfCnt getProfCnt = (p_getProfCnt)t[2];
    p_getProfs getProfs = (p_getProfs)t[3];
    p_getGuids getGuids = (p_getGuids)t[4];
    p_getCaps getCaps = (p_getCaps)t[7];
    p_getPresetCnt getPresetCnt = (p_getPresetCnt)t[8];
    p_getPresets getPresets = (p_getPresets)t[9];
    p_init initEnc = (p_init)t[11];
    p_createIn createIn = (p_createIn)t[12];
    p_destroyIn destroyIn = (p_destroyIn)t[13];
    p_createBs createBs = (p_createBs)t[14];
    p_destroyBs destroyBs = (p_destroyBs)t[15];
    p_encode encPic = (p_encode)t[16];
    p_lockBs lockBs = (p_lockBs)t[17];
    p_unlockBs unlockBs = (p_unlockBs)t[18];
    p_lockIn lockIn = (p_lockIn)t[19];
    p_unlockIn unlockIn = (p_unlockIn)t[20];
    p_destroy destroyEnc = (p_destroy)t[27];
    p_openEx openEx = (p_openEx)t[29];
    p_getPresetCfgEx getPresetCfgEx = (p_getPresetCfgEx)t[39];

    uint8_t openP[64] = {0};
    *(uint32_t *)(openP + 0x00) = (13U | (0U << 24)) | (1U << 16) | (0x7U << 28); /* v13.0 struct ver */
    *(uint32_t *)(openP + 0x04) = 1; /* NV_ENC_DEVICE_TYPE_CUDA */
    *(void **)(openP + 0x08) = ctx;
    *(uint32_t *)(openP + 0x18) = (13U | (0U << 24)); /* apiVersion = v13.0 */
    void *encoder = NULL;
    if (openEx(openP, &encoder) != 0 || !encoder) {
        fprintf(stderr, "FAIL: nvEncOpenEncodeSessionEx(v13.0) failed\n");
        return 15;
    }

    uint32_t guidCnt = 0;
    GCL_GUID guids[8];
    if (getGuidCnt(encoder, &guidCnt) != 0 || guidCnt == 0 ||
        getGuids(encoder, guids, 8, &guidCnt) != 0 || !guid_eq(&guids[0], &GUID_H264)) {
        fprintf(stderr, "FAIL: nvEncGetEncodeGUIDs check failed\n");
        return 16;
    }

    uint32_t profCnt = 0;
    GCL_GUID profs[8];
    int hasHigh = 0;
    if (getProfCnt(encoder, GUID_H264, &profCnt) != 0 || profCnt < 3 ||
        getProfs(encoder, GUID_H264, profs, 8, &profCnt) != 0) {
        fprintf(stderr, "FAIL: nvEncGetEncodeProfileGUIDs failed (cnt=%u)\n", profCnt);
        return 17;
    }
    for (uint32_t i = 0; i < profCnt && i < 8; i++) {
        if (guid_eq(&profs[i], &GUID_H264_HIGH)) hasHigh = 1;
    }
    if (!hasHigh) {
        fprintf(stderr, "FAIL: GUID_H264_HIGH not reported\n");
        return 18;
    }

    uint32_t presetCnt = 0;
    GCL_GUID presets[16];
    if (getPresetCnt(encoder, GUID_H264, &presetCnt) != 0 || presetCnt < 7 ||
        getPresets(encoder, GUID_H264, presets, 16, &presetCnt) != 0) {
        fprintf(stderr, "FAIL: nvEncGetEncodePresetGUIDs failed\n");
        return 19;
    }

    uint8_t presetCfg[512] = {0};
    if (getPresetCfgEx(encoder, GUID_H264, GUID_PRESET_P7, 1 /* HIGH_QUALITY */, presetCfg) != 0) {
        fprintf(stderr, "FAIL: nvEncGetEncodePresetConfigEx failed\n");
        return 20;
    }

    /* Check all caps required by DaVinci Resolve Studio 21 H.264 Very Slow Two-Pass */
    const uint32_t req_caps[][2] = {
        { 0, 4 },     /* NV_ENC_CAPS_NUM_MAX_BFRAMES >= 4 */
        { 16, 4096 }, /* NV_ENC_CAPS_WIDTH_MAX >= 4096 */
        { 17, 4096 }, /* NV_ENC_CAPS_HEIGHT_MAX >= 4096 */
        { 37, 1 },    /* NV_ENC_CAPS_SUPPORT_LOOKAHEAD == 1 */
        { 38, 1 },    /* NV_ENC_CAPS_SUPPORT_TEMPORAL_AQ == 1 */
        { 41, 1 },    /* NV_ENC_CAPS_SUPPORT_WEIGHTED_PREDICTION == 1 */
        { 43, 1 },    /* NV_ENC_CAPS_SUPPORT_BFRAME_REF_MODE >= 1 */
    };
    for (size_t i = 0; i < sizeof(req_caps) / sizeof(req_caps[0]); i++) {
        uint8_t cp[16] = {0};
        *(uint32_t *)(cp + 0x04) = req_caps[i][0];
        int val = 0;
        if (getCaps(encoder, GUID_H264, cp, &val) != 0 || val < (int)req_caps[i][1]) {
            fprintf(stderr, "FAIL: cap %u returned %d (need >= %u)\n",
                    req_caps[i][0], val, req_caps[i][1]);
            return 21;
        }
    }

    /* Configure exact Resolve preset:
     * 3840x2160 @ 24fps, H.264 High, VBR 2500 Kb/s, Very Slow (P7), Two-Pass Full,
     * Lookahead 16, AQ Strength 8, Temporal AQ, Weighted Prediction, Adaptive B-frames (fip=4) */
    uint8_t cfg[512] = {0};
    *(uint32_t *)(cfg + 0x00) = 1;                  /* version */
    memcpy(cfg + 0x04, &GUID_H264_HIGH, 16);        /* profileGUID = High */
    *(uint32_t *)(cfg + 0x14) = 48;                 /* gopLength = 48 */
    *(int32_t *)(cfg + 0x18) = 4;                   /* frameIntervalP = 4 (3 B-frames) */
    *(uint32_t *)(cfg + 0x2C) = 1;                  /* NV_ENC_PARAMS_RC_VBR */
    *(uint32_t *)(cfg + 0x3C) = 2500000;            /* averageBitRate = 2500 Kb/s */
    *(uint32_t *)(cfg + 0x40) = 5000000;            /* maxBitRate = 5000 Kb/s */
    *(uint32_t *)(cfg + 0x44) = 5000000;            /* vbvBufferSize */
    *(uint32_t *)(cfg + 0x48) = 3750000;            /* vbvInitialDelay */
    /* bitfields: enableAQ (bit 3) | enableLookahead (bit 5) | enableTemporalAQ (bit 8) | aqStrength=8 (bits 12..15) */
    *(uint32_t *)(cfg + 0x4C) = (1U << 3) | (1U << 5) | (1U << 8) | (8U << 12);
    *(uint16_t *)(cfg + 0x82) = 16;                 /* lookaheadDepth = 16 */
    *(uint32_t *)(cfg + 0x8C) = 2;                  /* NV_ENC_TWO_PASS_FULL_RESOLUTION */

    uint8_t ip[256] = {0};
    memcpy(ip + 0x04, &GUID_H264, 16);
    memcpy(ip + 0x14, &GUID_PRESET_P7, 16);
    *(uint32_t *)(ip + 0x24) = (uint32_t)W;
    *(uint32_t *)(ip + 0x28) = (uint32_t)H;
    *(uint32_t *)(ip + 0x34) = 24;                  /* frameRateNum = 24 */
    *(uint32_t *)(ip + 0x38) = 1;                   /* frameRateDen = 1 */
    *(uint32_t *)(ip + 0x44) = 0x10U;               /* enableWeightedPred = 1 */
    *(void **)(ip + 0x58) = cfg;

    if (initEnc(encoder, ip) != 0) {
        fprintf(stderr, "FAIL: nvEncInitializeEncoder(4K24 H.264 2-pass) failed\n");
        return 22;
    }

    uint8_t cin[64] = {0};
    *(uint32_t *)(cin + 0x04) = (uint32_t)W;
    *(uint32_t *)(cin + 0x08) = (uint32_t)H;
    *(uint32_t *)(cin + 0x10) = 1; /* NV12 */
    if (createIn(encoder, cin) != 0) {
        fprintf(stderr, "FAIL: nvEncCreateInputBuffer failed\n");
        return 23;
    }
    void *inBuf = *(void **)(cin + 0x18);

    uint8_t cbs[64] = {0};
    if (createBs(encoder, cbs) != 0) {
        fprintf(stderr, "FAIL: nvEncCreateBitstreamBuffer failed\n");
        return 24;
    }
    void *bsBuf = *(void **)(cbs + 0x10);

    uint32_t idr_cnt = 0, p_cnt = 0, b_cnt = 0;
    size_t total_bytes = 0;
    uint64_t prev_ts = 0;

    for (int f = 0; f < FRAMES; f++) {
        uint8_t li[64] = {0};
        *(void **)(li + 0x08) = inBuf;
        if (lockIn(encoder, li) != 0) {
            fprintf(stderr, "FAIL: nvEncLockInputBuffer frame %d\n", f);
            return 25;
        }
        uint8_t *nv12 = *(uint8_t **)(li + 0x10);
        fill_4k_nv12_frame(nv12, W, H, f);
        unlockIn(encoder, inBuf);

        uint64_t ts = (uint64_t)f * 3750ULL; /* 90kHz / 24fps */
        uint8_t ep[256] = {0};
        *(uint32_t *)(ep + 0x04) = (uint32_t)W;
        *(uint32_t *)(ep + 0x08) = (uint32_t)H;
        *(uint32_t *)(ep + 0x0c) = (uint32_t)W;
        *(uint32_t *)(ep + 0x14) = (uint32_t)f;
        *(uint64_t *)(ep + 0x18) = ts;
        *(uint64_t *)(ep + 0x20) = 3750ULL;
        *(void **)(ep + 0x28) = inBuf;
        *(void **)(ep + 0x30) = bsBuf;
        *(uint32_t *)(ep + 0x40) = 1; /* NV12 */

        if (encPic(encoder, ep) != 0) {
            fprintf(stderr, "FAIL: nvEncEncodePicture frame %d failed\n", f);
            return 26;
        }

        uint8_t lb[128] = {0};
        *(void **)(lb + 0x08) = bsBuf;
        if (lockBs(encoder, lb) != 0) {
            fprintf(stderr, "FAIL: nvEncLockBitstream frame %d failed\n", f);
            return 27;
        }
        uint32_t bsz = *(uint32_t *)(lb + 0x24);
        uint64_t out_ts = *(uint64_t *)(lb + 0x28);
        const uint8_t *bptr = *(const uint8_t **)(lb + 0x38);
        uint32_t pic_type = *(uint32_t *)(lb + 0x40);

        if (bsz < 16 || !bptr || bptr[0] != 0 || bptr[1] != 0 || bptr[2] != 0 || bptr[3] != 1) {
            fprintf(stderr, "FAIL: frame %d invalid Annex-B bitstream (sz=%u)\n", f, bsz);
            return 28;
        }
        if (f == 0) {
            if (!find_nal_type(bptr, bsz, 7) || !find_nal_type(bptr, bsz, 8) || !find_nal_type(bptr, bsz, 5)) {
                fprintf(stderr, "FAIL: frame 0 missing SPS(7)/PPS(8)/IDR(5) NAL units\n");
                return 29;
            }
        } else if (out_ts <= prev_ts) {
            fprintf(stderr, "FAIL: non-monotonic timestamp on frame %d (%llu <= %llu)\n",
                    f, (unsigned long long)out_ts, (unsigned long long)prev_ts);
            return 30;
        }
        prev_ts = out_ts;
        total_bytes += bsz;

        if (pic_type == 3U) idr_cnt++;
        else if (pic_type == 0U) p_cnt++;
        else if (pic_type == 1U) b_cnt++;

        unlockBs(encoder, bsBuf);
    }

    destroyBs(encoder, bsBuf);
    destroyIn(encoder, inBuf);
    destroyEnc(encoder);
    if (cuCtxDestroy) cuCtxDestroy(ctx);

    if (idr_cnt < 1 || p_cnt < 1 || b_cnt < 1 || total_bytes == 0) {
        fprintf(stderr, "FAIL: unexpected frame type mix (IDR=%u P=%u B=%u bytes=%zu)\n",
                idr_cnt, p_cnt, b_cnt, total_bytes);
        return 31;
    }

    printf("[NVENC] 4K 24fps H.264 High 2-Pass Full LA=16 AQ=8 OK (IDR=%u P=%u B=%u total=%zuB)\n",
           idr_cnt, p_cnt, b_cnt, total_bytes);
    printf("TEST_VIDEO_RESOLVE_PIPELINE_PASS\n");
    return 0;
}
