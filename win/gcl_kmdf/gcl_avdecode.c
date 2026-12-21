/* Optional CPU decoder for complete HEVC Annex-B access units and AV1
 * low-overhead temporal units. No FFmpeg structs cross the DLL boundary. */
#include <stdint.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
#include <libavcodec/avcodec.h>
#include <libavutil/error.h>
#include "gcl_av_api.h"

typedef struct {
    AVCodecContext *ctx;
    AVFrame *frame;
    AVPacket *packet;
    int drained;
    unsigned long long packets, outputs;
} av_session;

static const AVCodec *decoder(int codec) {
    if (avcodec_version() >> 16 != LIBAVCODEC_VERSION_MAJOR ||
        avutil_version() >> 16 != LIBAVUTIL_VERSION_MAJOR) return NULL;
    return codec == 8 ? avcodec_find_decoder_by_name("hevc") :
           codec == 11 ? avcodec_find_decoder_by_name("libdav1d") : NULL;
}
__declspec(dllexport) int gcl_av_support_v1(int codec) { return decoder(codec)!=NULL; }
__declspec(dllexport) void gcl_av_close_v1(void *opaque) {
    av_session *s=opaque;
    if (!s) return;
    av_packet_free(&s->packet);
    av_frame_free(&s->frame);
    avcodec_free_context(&s->ctx);
    free(s);
}
__declspec(dllexport) void *gcl_av_open_v1(int codec) {
    const AVCodec *dec=decoder(codec);
    if (!dec) return NULL;
    av_session *s=calloc(1,sizeof(*s));
    if (!s) return NULL;
    s->ctx=avcodec_alloc_context3(dec);
    s->packet=av_packet_alloc();
    s->frame=av_frame_alloc();
    if (s->ctx && s->packet && s->frame) {
        /* Keep the frame delay within the surface budget in gcl_av_bridge.h. */
        s->ctx->thread_count=codec==8 ? 16 : 8;
        s->ctx->max_pixels=4096LL*4096;
        s->ctx->err_recognition=AV_EF_EXPLODE;
        if (avcodec_open2(s->ctx,dec,NULL)>=0) {
            fprintf(stderr,"[GCL6 AV] CPU decoder=%s upload=NV12 threads=%d\n",dec->name,s->ctx->thread_count);
            return s;
        }
    }
    gcl_av_close_v1(s);
    return NULL;
}
__declspec(dllexport) int gcl_av_push_v1(void *opaque,const uint8_t *data,
        unsigned len,int64_t pts, gcl_av_emit emit, void *owner) {
    av_session *s=opaque;
    if (!s || !emit || len>INT_MAX-AV_INPUT_BUFFER_PADDING_SIZE || (len&&!data)) return -1;
    if (s->drained) {
        if (!len) return 0;
        avcodec_flush_buffers(s->ctx);
        s->packets=s->outputs=0;
        s->drained=0;
    }
    AVPacket *pkt=s->packet;
    if (len) {
        if (av_new_packet(pkt,(int)len)<0) return -1;
        memcpy(pkt->data,data,len);
        pkt->pts=pts;
        ++s->packets;
    }
    int rc=avcodec_send_packet(s->ctx,len?pkt:NULL);
    av_packet_unref(pkt);
    if (rc<0) return rc;
    for (;;) {
        AVFrame *f=s->frame;
        rc=avcodec_receive_frame(s->ctx,f);
        if (rc==AVERROR(EAGAIN) && len) return 0;
        if (rc==AVERROR_EOF && !len) {
            s->drained=1;
            fprintf(stderr,"[GCL6 AV] packets=%llu frames=%llu\n",s->packets,s->outputs);
            return s->packets && !s->outputs ? -1 : 0;
        }
        if (rc<0) return rc;
        int w=f->width,h=f->height;
        int valid=f->format==AV_PIX_FMT_YUV420P && !(f->flags & (AV_FRAME_FLAG_CORRUPT|AV_FRAME_FLAG_INTERLACED)) &&
            !f->decode_error_flags && w>=16 && h>=16 && w<=4096 && h<=4096 &&
            !((w|h)&1) && f->data[0] && f->data[1] && f->data[2] &&
            f->linesize[0]>=w && f->linesize[1]>=w/2 && f->linesize[2]>=w/2;
        int ok=valid && emit(owner,w,h,f->data[0],f->linesize[0],
            f->data[1],f->linesize[1],f->data[2],f->linesize[2],
            f->pts==AV_NOPTS_VALUE ? 0 : f->pts);
        av_frame_unref(f);
        if (!ok) return -1;
        ++s->outputs;
    }
}

