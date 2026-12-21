/* Optional CPU HEVC/AV1 encoder. Only NV12 and elementary stream bytes
 * cross this DLL boundary. The caller serializes access to each session. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <libavcodec/avcodec.h>
#include <libavutil/opt.h>

#define EXPORT __declspec(dllexport)
typedef struct {
    AVCodecContext *ctx;
    AVFrame *frame;
    AVPacket *pkt;
    int codec, w, h, fn, fd, qp, gop, bitrate;
    int failed, drained;
    int64_t next;
} Enc;

static const AVCodec *backend(int codec) {
    if (avcodec_version() >> 16 != LIBAVCODEC_VERSION_MAJOR ||
        avutil_version() >> 16 != LIBAVUTIL_VERSION_MAJOR) return NULL;
    if (codec == 1) return avcodec_find_encoder_by_name("libkvazaar");
    if (codec == 2) return avcodec_find_encoder_by_name("libaom-av1");
    return NULL;
}

EXPORT int __cdecl gcl_avenc_available(int codec) { return backend(codec) != NULL; }

EXPORT void __cdecl gcl_avenc_close(void *opaque) {
    Enc *e = (Enc *)opaque;
    if (!e) return;
    avcodec_free_context(&e->ctx);
    av_frame_free(&e->frame);
    av_packet_free(&e->pkt);
    free(e);
}

static AVCodecContext *open_codec(Enc *e) {
    const AVCodec *codec = backend(e->codec);
    AVCodecContext *ctx = codec ? avcodec_alloc_context3(codec) : NULL;
    if (!ctx) return NULL;
    ctx->width = e->w;
    ctx->height = e->h;
    ctx->pix_fmt = AV_PIX_FMT_YUV420P;
    ctx->time_base.num = ctx->framerate.den = e->fd;
    ctx->time_base.den = ctx->framerate.num = e->fn;
    ctx->thread_count = 4;
    ctx->max_b_frames = 0;
    ctx->gop_size = e->gop;
    ctx->bit_rate = e->bitrate;
    ctx->flags |= AV_CODEC_FLAG_GLOBAL_HEADER | AV_CODEC_FLAG_LOW_DELAY;
    if (e->codec == 1) {
        char params[256];
        snprintf(params, sizeof(params),
                 "enable-logging=0,preset=ultrafast,owf=0,gop=0,period=%d,"
                 "bipred=0,threads=4,info=0,vps-period=1,%s=%d",
                 e->gop, e->bitrate ? "bitrate" : "qp", e->bitrate ? e->bitrate : e->qp);
        if (av_opt_set(ctx->priv_data, "kvazaar-params", params, 0) < 0) goto fail;
    } else {
        if (av_opt_set(ctx->priv_data, "usage", "realtime", 0) < 0 ||
            av_opt_set_int(ctx->priv_data, "cpu-used", 8, 0) < 0 ||
            av_opt_set_int(ctx->priv_data, "lag-in-frames", 0, 0) < 0 ||
            av_opt_set_int(ctx->priv_data, "row-mt", 1, 0) < 0 ||
            (!e->bitrate && av_opt_set_int(ctx->priv_data, "crf", e->qp, 0) < 0)) goto fail;
    }
    if (avcodec_open2(ctx, codec, NULL) < 0) goto fail;
    if (e->codec == 1 && (!ctx->extradata || ctx->extradata_size <= 0)) goto fail;
    return ctx;
fail:
    avcodec_free_context(&ctx);
    return NULL;
}

EXPORT void * __cdecl gcl_avenc_open(int codec, int w, int h, int fn, int fd,
                                     int qp, int gop, int bitrate) {
    if (!backend(codec) || w < 64 || h < 64 || w > 4096 || h > 4096 ||
        ((w | h) & (codec == 1 ? 7 : 1)) || fn <= 0 || fd <= 0 ||
        qp > (codec == 1 ? 51 : 63) || bitrate < 0 || gop < 1) return NULL;
    Enc *e = (Enc *)calloc(1, sizeof(*e));
    if (!e) return NULL;
    e->codec = codec;
    e->w = w; e->h = h; e->fn = fn; e->fd = fd;
    e->qp = qp < 0 ? 24 : qp;
    e->bitrate = qp < 0 ? bitrate : 0;
    e->gop = gop;
    e->frame = av_frame_alloc();
    e->pkt = av_packet_alloc();
    if (!e->frame || !e->pkt) goto fail;
    e->frame->format = AV_PIX_FMT_YUV420P;
    e->frame->width = w;
    e->frame->height = h;
    if (av_frame_get_buffer(e->frame, 32) < 0) goto fail;
    e->ctx = open_codec(e);
    if (!e->ctx) goto fail;
    return e;
fail:
    gcl_avenc_close(e);
    return NULL;
}

/* libaom 3.15 can defer the sequence header until its first packet.
 * Extract only the sequence OBU, excluding the temporal delimiter. */
static int sequence_obu(const AVPacket *pkt, uint8_t *dst, int cap) {
    int pos = 0;
    while (pos < pkt->size) {
        int start = pos;
        uint8_t head = pkt->data[pos++];
        if ((head & 0x83) != 2) return -1;
        if (head & 4) ++pos;
        uint64_t len = 0;
        for (int shift = 0; ; shift += 7) {
            if (pos >= pkt->size || shift > 49) return -1;
            uint8_t val = pkt->data[pos++];
            len |= (uint64_t)(val & 127) << shift;
            if (!(val & 128)) break;
        }
        if (len > (uint64_t)(pkt->size - pos)) return -1;
        pos += (int)len;
        if ((head >> 3) == 1) {
            if (!len || pos-start > cap) return -1;
            memcpy(dst, pkt->data+start, pos-start);
            return pos-start;
        }
    }
    return -1;
}

EXPORT int __cdecl gcl_avenc_headers(void *opaque, uint8_t *dst, int cap) {
    Enc *e = (Enc *)opaque;
    if (!e || e->failed || !dst || cap <= 0) return -1;
    if (e->ctx->extradata_size > 0) {
        if (cap < e->ctx->extradata_size) return -1;
        memcpy(dst, e->ctx->extradata, e->ctx->extradata_size);
        return e->ctx->extradata_size;
    }
    /* A separate encoder keeps the real GOP, timestamps and RC untouched. */
    AVCodecContext *probe = open_codec(e);
    int result = -1;
    AVFrame *f = e->frame;
    if (!probe || av_frame_make_writable(f) < 0) goto done;
    for (int plane = 0; plane < 3; ++plane)
        memset(f->data[plane], plane ? 128 : 16, (size_t)f->linesize[plane]*(plane ? e->h/2 : e->h));
    f->pts = 0;
    if (!avcodec_send_frame(probe, f) && !avcodec_receive_packet(probe, e->pkt))
        result = sequence_obu(e->pkt, dst, cap);
done:
    av_packet_unref(e->pkt);
    avcodec_free_context(&probe);
    return result;
}

EXPORT int __cdecl gcl_avenc_flush(void *opaque) {
    Enc *e = (Enc *)opaque;
    if (!e || e->failed) return -1;
    if (e->drained) return 0;
    if (avcodec_send_frame(e->ctx, NULL) < 0 ||
        avcodec_receive_packet(e->ctx, e->pkt) != AVERROR_EOF) {
        e->failed = 1;
        return -1;
    }
    e->drained = 1;
    return 0;
}

EXPORT int __cdecl gcl_avenc_frame(void *opaque, const uint8_t *nv12, int pitch,
                                   int force_idr, uint8_t *dst, int cap, int *key) {
    Enc *e = (Enc *)opaque;
    if (!e || e->failed || e->drained || !nv12 || pitch < e->w || !dst || cap < 1 || !key)
        return -1;
    *key = 0;
    AVFrame *f = e->frame;
    AVPacket *p = e->pkt;
    if (av_frame_make_writable(f) < 0) return -1;
    for (int y = 0; y < e->h; ++y)
        memcpy(f->data[0] + (size_t)y*f->linesize[0], nv12 + (size_t)y*pitch, e->w);
    for (int y = 0; y < e->h/2; ++y) {
        const uint8_t *uv = nv12 + (size_t)(e->h+y)*pitch;
        uint8_t *u = f->data[1] + (size_t)y*f->linesize[1];
        uint8_t *v = f->data[2] + (size_t)y*f->linesize[2];
        for (int x = 0; x < e->w/2; ++x) { u[x] = uv[2*x]; v[x] = uv[2*x+1]; }
    }
    /* Kvazaar can ignore an I request. A fresh encoder guarantees a new
     * independently decodable sequence at a forced discontinuity. */
    if (force_idr && e->next) {
        if (gcl_avenc_flush(e) < 0) return -1;
        avcodec_free_context(&e->ctx);
        e->ctx = open_codec(e);
        if (!e->ctx) goto fail;
        e->next = 0;
        e->drained = 0;
    }
    f->pts = e->next;
    if (avcodec_send_frame(e->ctx, f) < 0 || avcodec_receive_packet(e->ctx, p) < 0 ||
        p->pts != e->next || p->size <= 0 || p->size > cap) goto fail;
    *key = !!(p->flags & AV_PKT_FLAG_KEY);
    if (!e->next && !*key) goto fail;
    int size = p->size;
    memcpy(dst, p->data, size);
    av_packet_unref(p);
    if (avcodec_receive_packet(e->ctx, p) != AVERROR(EAGAIN)) goto fail;
    ++e->next;
    return size;
fail:
    e->failed = 1;
    return -1;
}
