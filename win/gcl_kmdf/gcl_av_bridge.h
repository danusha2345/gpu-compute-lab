/* Optional software codecs are resolved relative to this nvcuvid.dll.
 * The H.264 path must continue to work if the package is absent. */
#include "gcl_av_api.h"
extern IMAGE_DOS_HEADER __ImageBase;
static INIT_ONCE gcl_av_once=INIT_ONCE_STATIC_INIT;
static gcl_av_open av_open_fn;
static gcl_av_close av_close_fn;
static gcl_av_push av_push_fn;
static gcl_av_support av_support_fn;
static BOOL CALLBACK gcl_av_load(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    (void)once; (void)param; (void)ctx;
    wchar_t path[1024];
    DWORD n=GetModuleFileNameW((HMODULE)&__ImageBase,path,1024);
    if (!n || n>=1024) return TRUE;
    wchar_t *slash=wcsrchr(path,L'\\');
    if (!slash || wcscpy_s(slash+1,1024-(slash+1-path),L"gcl_av\\gcl_avdecode.dll")) return TRUE;
    HMODULE h=LoadLibraryExW(path,NULL,LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR|LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!h) return TRUE;
    av_open_fn=(gcl_av_open)GetProcAddress(h,"gcl_av_open_v1");
    av_push_fn=(gcl_av_push)GetProcAddress(h,"gcl_av_push_v1");
    av_close_fn=(gcl_av_close)GetProcAddress(h,"gcl_av_close_v1");
    av_support_fn=(gcl_av_support)GetProcAddress(h,"gcl_av_support_v1");
    if (!av_open_fn || !av_close_fn || !av_push_fn || !av_support_fn) {
        av_support_fn=NULL;
        FreeLibrary(h);
    }
    return TRUE;
}
static int gcl_codec_supported(int codec) {
    if (codec==4) return 1;
    const char *strict=getenv("GCL6_CUVID_STRICT");
    if ((codec!=8 && codec!=11) || (strict && !strcmp(strict,"1"))) return 0;
    return InitOnceExecuteOnce(&gcl_av_once,gcl_av_load,NULL,NULL) && av_support_fn && av_support_fn(codec);
}
static int gcl_av_output(void *owner,int w,int h,const uint8_t *y,int sy,
                         const uint8_t *u,int su,const uint8_t *v,int sv,
                         int64_t pts,int bit_depth) {
    gcl_parser_t *ps=owner;
    uint8_t bd_minus8=(bit_depth>8)?(uint8_t)(bit_depth-8):0;
    if (!ps->seq_sent || ps->width!=w || ps->height!=h || ps->bit_depth_minus8!=bd_minus8) {
        GCL_CUVIDEOFORMAT fmt={0};
        fmt.codec=ps->params.CodecType;
        fmt.chroma_format=1;
        fmt.bit_depth_luma_minus8=bd_minus8;
        fmt.bit_depth_chroma_minus8=bd_minus8;
        /* A drain can emit the delayed frames from up to sixteen frame threads
         * and the display reorder queue in a single parser call. */
        fmt.min_num_decode_surfaces=ps->params.CodecType==8 ? 24 : 16;
        fmt.coded_width=w; fmt.coded_height=h;
        fmt.display_area.right=w; fmt.display_area.bottom=h;
        fmt.progressive_sequence=1;
        if (!ps->params.pfnSequenceCallback) return 0;
        int rs=ps->params.pfnSequenceCallback(ps->params.pUserData,&fmt);
        if (rs<=0) return 0;
        if (rs>=4) ps->num_surfaces=(rs>32)?32:rs;
        if (getenv("GCL6_VIDEO_TRACE"))
            fprintf(stderr,"[GCL6 AV] sequence %dx%d bit_depth=%d surfaces=%d\n",
                    w,h,bit_depth,ps->num_surfaces);
        ps->seq_sent=1; ps->width=w; ps->height=h; ps->bit_depth_minus8=bd_minus8;
        ps->mb_w=(w+15)/16; ps->mb_h=(h+15)/16;
        ps->pic_idx=0;
    }
    GCL_CUVIDPICPARAMS pp={0};
    pp.curr_pic_idx=ps->pic_idx;
    pp.pic_width_in_mbs=ps->mb_w; pp.frame_height_in_mbs=ps->mb_h;
    gcl_sw_frame_t frame={&pp,y,(DWORD)sy,(DWORD)h,(DWORD)w,(DWORD)h,0,u,v,su,sv,bit_depth};
    gcl_sw_frame_t *prev=gcl_sw_current;
    gcl_sw_current=&frame;
    int ok=ps->params.pfnDecodePicture && ps->params.pfnDecodePicture(ps->params.pUserData,&pp) && frame.uploaded;
    gcl_sw_current=prev;
    if (!ok) return 0;
    if (ps->params.pfnDisplayPicture) {
        struct {int index,progressive,top,repeat; int64_t timestamp;} di={ps->pic_idx,1,0,0,pts};
        if (!ps->params.pfnDisplayPicture(ps->params.pUserData,&di)) return 0;
    }
    ps->pic_idx=(ps->pic_idx+1)%ps->num_surfaces;
    return 1;
}
static CUresult gcl_av_packet(gcl_parser_t *ps,const GCL_CUVIDSOURCEDATAPACKET *pkt) {
    if (pkt->payload_size && !pkt->payload) return CUDA_ERROR_INVALID_VALUE;
    if ((pkt->flags & 4U) && ps->av) { /* discontinuity: flush delayed pictures, keep VPS/SPS/PPS */
        av_push_fn(ps->av,NULL,0,0,NULL,NULL);
    }
    if (pkt->payload_size) {
        if (!ps->av) ps->av=av_open_fn(ps->params.CodecType);
        if (!ps->av) return CUDA_ERROR_NOT_SUPPORTED;
        int rc=av_push_fn(ps->av,pkt->payload,pkt->payload_size,
                          (pkt->flags&2U)?pkt->timestamp:INT64_MIN,gcl_av_output,ps);
        if (rc) {
            fprintf(stderr,"[GCL6 AV] packet failure %d\n",rc);
            return CUDA_ERROR_INVALID_VALUE;
        }
    }
    if (pkt->flags&1U) {
        if (ps->av && av_push_fn(ps->av,NULL,0,0,gcl_av_output,ps)) return CUDA_ERROR_INVALID_VALUE;
        if ((pkt->flags&16U) && ps->params.pfnDisplayPicture)
            ps->params.pfnDisplayPicture(ps->params.pUserData,NULL);
    }
    return CUDA_SUCCESS;
}