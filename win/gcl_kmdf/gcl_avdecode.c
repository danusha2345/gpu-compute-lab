/* Optional CPU decoder for H.264 (8/10-bit 4:2:0/4:2:2/4:4:4), HEVC (8/10/12-bit
 * 4:2:0/4:2:2/4:4:4), VP8, VP9 (8/10-bit), and AV1 (8/10-bit via libdav1d).
 * No FFmpeg structs cross the DLL boundary. */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdint.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
#include <libavcodec/avcodec.h>
#include <libavutil/dict.h>
#include <libavutil/error.h>
#include "gcl_av_api.h"

typedef struct {
    AVCodecContext *ctx;
    AVFrame *frame;
    AVPacket *packet;
    int codec;
    int drained;
    unsigned long long packets, outputs;
    int profile;
    LONGLONG qpc_freq;
    LONGLONG decode_ticks;
    LONGLONG win_decode_ticks;
    unsigned long long prof_frames;
} av_session;

static int av_profile_enabled(void) {
    const char *e = getenv("GCL6_AV_PROFILE");
    return (e && e[0] && strcmp(e, "0") != 0) ? 1 : 0;
}

static LONGLONG av_qpc_now(void) {
    LARGE_INTEGER t;
    QueryPerformanceCounter(&t);
    return t.QuadPart;
}

static const AVCodec *decoder(int codec) {
    if (avcodec_version() >> 16 != LIBAVCODEC_VERSION_MAJOR ||
        avutil_version() >> 16 != LIBAVUTIL_VERSION_MAJOR) return NULL;
    switch (codec) {
    case 4:  return avcodec_find_decoder_by_name("h264");
    case 8:  return avcodec_find_decoder_by_name("hevc");
    case 9:  return avcodec_find_decoder_by_name("vp8");
    case 10: return avcodec_find_decoder_by_name("vp9");
    case 11: {
        const AVCodec *c = avcodec_find_decoder_by_name("libdav1d");
        return c ? c : avcodec_find_decoder_by_name("av1");
    }
    default: return NULL;
    }
}

__declspec(dllexport) int gcl_av_support_v1(int codec) { return decoder(codec)!=NULL; }

__declspec(dllexport) void gcl_av_close_v1(void *opaque) {
    av_session *s=opaque;
    if (!s) return;
    if (s->profile && s->prof_frames > 0 && s->qpc_freq > 0) {
        double avg_ms = (1000.0 * (double)s->decode_ticks / (double)s->qpc_freq) / (double)s->prof_frames;
        fprintf(stderr,"[GCL6 AV PROF] total frames=%llu avg_decode_ms=%.3f (threads=%d)\n",
                s->prof_frames, avg_ms, s->ctx ? s->ctx->thread_count : 0);
        fflush(stderr);
    }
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
    s->codec=codec;
    s->profile=av_profile_enabled();
    if (s->profile) {
        LARGE_INTEGER f;
        QueryPerformanceFrequency(&f);
        s->qpc_freq=f.QuadPart;
    }
    s->ctx=avcodec_alloc_context3(dec);
    s->packet=av_packet_alloc();
    s->frame=av_frame_alloc();
    if (s->ctx && s->packet && s->frame) {
        SYSTEM_INFO si;
        GetSystemInfo(&si);
        int procs = (int)si.dwNumberOfProcessors;
        if (procs < 1) procs = 1;
        /* Universal thread scaling by logical CPU count (dwNumberOfProcessors).
         * HEVC frame-threading peaks at 16 threads (higher counts inflate per-thread DPB
         * startup cost and L3/memory contention). libdav1d scales best with 28 threads
         * and explicit max_frame_delay=12 on >=48-thread hosts. */
        int threads;
        if (codec == 8) {
            threads = (procs < 16 ? procs : 16);
        } else if (codec == 11) {
            if (procs >= 48) threads = 28;
            else if (procs >= 24) threads = 20;
            else threads = (procs < 16 ? procs : 16);
        } else if (codec == 4) {
            if (procs >= 48) threads = 24;
            else if (procs >= 24) threads = 20;
            else threads = (procs < 16 ? procs : 16);
        } else if (codec == 10) {
            threads = (procs < 16 ? procs : 16);
        } else {
            threads = (procs < 8 ? procs : 8);
        }
        const char *env_thr = getenv("GCL6_AV_THREADS");
        if (env_thr && env_thr[0]) {
            int req = atoi(env_thr);
            if (req >= 1) threads = (req > 64) ? 64 : req;
        }
        s->ctx->thread_count = threads;
        s->ctx->thread_type = FF_THREAD_FRAME | FF_THREAD_SLICE;
        s->ctx->max_pixels = 8192LL*8192;
        s->ctx->err_recognition = 0;
        /* Note: intentionally omit AV_CODEC_FLAG2_FAST to preserve bit-exact deblocking/output. */
        AVDictionary *opts = NULL;
        int frame_delay = 0;
        if (codec == 11 && dec->name && strcmp(dec->name, "libdav1d") == 0) {
            frame_delay = (procs >= 16) ? 12 : ((procs >= 8) ? 8 : 4);
            const char *env_fd = getenv("GCL6_AV1_FRAME_DELAY");
            if (env_fd && env_fd[0]) {
                int req_fd = atoi(env_fd);
                if (req_fd >= 0 && req_fd <= 64) frame_delay = req_fd;
            }
            if (frame_delay > 0) {
                char fd_buf[16];
                snprintf(fd_buf, sizeof(fd_buf), "%d", frame_delay);
                av_dict_set(&opts, "max_frame_delay", fd_buf, 0);
            }
        }
        int open_rc = avcodec_open2(s->ctx, dec, &opts);
        av_dict_free(&opts);
        if (open_rc >= 0) {
            fprintf(stderr,"[GCL6 AV] CPU decoder=%s upload=NV12/P016 threads=%d delay=%d thread_type=%d procs=%d\n",
                    dec->name, s->ctx->thread_count, frame_delay, s->ctx->thread_type, procs);
            return s;
        }
    }
    gcl_av_close_v1(s);
    return NULL;
}

static int pack_input_packet(AVPacket *pkt, int codec, const uint8_t *data, unsigned len) {
    int is_annexb = (len >= 3 && data[0] == 0 && data[1] == 0 && data[2] == 1) ||
                    (len >= 4 && data[0] == 0 && data[1] == 0 && data[2] == 0 && data[3] == 1);
    if (codec == 4 && !is_annexb && len >= 5) {
        /* 1. Check 4-byte big-endian length-prefixed MP4 avc1 NAL units */
        unsigned pos = 0, nals = 0;
        while (pos < len) {
            if (len - pos < 5) { pos = 0; break; }
            uint32_t nl = ((uint32_t)data[pos] << 24) | ((uint32_t)data[pos + 1] << 16) |
                          ((uint32_t)data[pos + 2] << 8) | (uint32_t)data[pos + 3];
            if (nl < 1 || nl > len - pos - 4) { pos = 0; break; }
            if ((data[pos + 4] & 0x80U) != 0) { pos = 0; break; }
            pos += 4 + nl;
            ++nals;
        }
        if (pos == len && nals > 0) {
            if (av_new_packet(pkt, (int)len) < 0) return -1;
            memcpy(pkt->data, data, len);
            pos = 0;
            while (pos < len) {
                uint32_t nl = ((uint32_t)data[pos] << 24) | ((uint32_t)data[pos + 1] << 16) |
                              ((uint32_t)data[pos + 2] << 8) | (uint32_t)data[pos + 3];
                pkt->data[pos] = 0; pkt->data[pos + 1] = 0;
                pkt->data[pos + 2] = 0; pkt->data[pos + 3] = 1;
                pos += 4 + nl;
            }
            return 0;
        }
        /* 2. Check ISO/IEC 14496-15 avcC configuration record */
        if (data[0] == 1 && len >= 7) {
            unsigned num_sps = data[5] & 0x1FU;
            unsigned hpos = 6, total_out = 0, hnals = 0;
            int ok_avcc = (num_sps >= 1);
            for (unsigned k = 0; ok_avcc && k < num_sps; ++k) {
                if (len - hpos < 2) { ok_avcc = 0; break; }
                unsigned nl = ((unsigned)data[hpos] << 8) | data[hpos + 1];
                hpos += 2;
                if (nl < 1 || nl > len - hpos) { ok_avcc = 0; break; }
                hpos += nl;
                total_out += 4 + nl;
                ++hnals;
            }
            unsigned num_pps = (ok_avcc && hpos < len) ? data[hpos++] : 0;
            for (unsigned k = 0; ok_avcc && k < num_pps; ++k) {
                if (len - hpos < 2) { ok_avcc = 0; break; }
                unsigned nl = ((unsigned)data[hpos] << 8) | data[hpos + 1];
                hpos += 2;
                if (nl < 1 || nl > len - hpos) { ok_avcc = 0; break; }
                hpos += nl;
                total_out += 4 + nl;
                ++hnals;
            }
            if (ok_avcc && hnals > 0 && hpos <= len &&
                total_out <= (unsigned)(INT_MAX - AV_INPUT_BUFFER_PADDING_SIZE)) {
                if (av_new_packet(pkt, (int)total_out) < 0) return -1;
                unsigned out = 0;
                hpos = 6;
                for (unsigned k = 0; k < num_sps; ++k) {
                    unsigned nl = ((unsigned)data[hpos] << 8) | data[hpos + 1];
                    hpos += 2;
                    pkt->data[out] = 0; pkt->data[out + 1] = 0;
                    pkt->data[out + 2] = 0; pkt->data[out + 3] = 1;
                    memcpy(pkt->data + out + 4, data + hpos, nl);
                    out += 4 + nl;
                    hpos += nl;
                }
                ++hpos; /* num_pps */
                for (unsigned k = 0; k < num_pps; ++k) {
                    unsigned nl = ((unsigned)data[hpos] << 8) | data[hpos + 1];
                    hpos += 2;
                    pkt->data[out] = 0; pkt->data[out + 1] = 0;
                    pkt->data[out + 2] = 0; pkt->data[out + 3] = 1;
                    memcpy(pkt->data + out + 4, data + hpos, nl);
                    out += 4 + nl;
                    hpos += nl;
                }
                return 0;
            }
        }
    }
    if (codec == 8 && !is_annexb && len >= 5) {
        /* 1. Check 4-byte big-endian length-prefixed MP4 hvc1 NAL units */
        unsigned pos = 0, nals = 0;
        while (pos < len) {
            if (len - pos < 6) { pos = 0; break; }
            uint32_t nl = ((uint32_t)data[pos] << 24) | ((uint32_t)data[pos + 1] << 16) |
                          ((uint32_t)data[pos + 2] << 8) | (uint32_t)data[pos + 3];
            if (nl < 2 || nl > len - pos - 4) { pos = 0; break; }
            if ((data[pos + 4] & 0x80U) != 0 || (data[pos + 5] & 0x07U) == 0) { pos = 0; break; }
            pos += 4 + nl;
            ++nals;
        }
        if (pos == len && nals > 0) {
            if (av_new_packet(pkt, (int)len) < 0) return -1;
            memcpy(pkt->data, data, len);
            pos = 0;
            while (pos < len) {
                uint32_t nl = ((uint32_t)data[pos] << 24) | ((uint32_t)data[pos + 1] << 16) |
                              ((uint32_t)data[pos + 2] << 8) | (uint32_t)data[pos + 3];
                pkt->data[pos] = 0; pkt->data[pos + 1] = 0;
                pkt->data[pos + 2] = 0; pkt->data[pos + 3] = 1;
                pos += 4 + nl;
            }
            return 0;
        }
        /* 2. Check 2-byte big-endian length-prefixed MP4 hvc1 NAL units */
        pos = 0; nals = 0;
        while (pos < len) {
            if (len - pos < 4) { pos = 0; break; }
            uint32_t nl = ((uint32_t)data[pos] << 8) | (uint32_t)data[pos + 1];
            if (nl < 2 || nl > len - pos - 2) { pos = 0; break; }
            if ((data[pos + 2] & 0x80U) != 0 || (data[pos + 3] & 0x07U) == 0) { pos = 0; break; }
            pos += 2 + nl;
            ++nals;
        }
        if (pos == len && nals > 0 &&
            (uint64_t)len + (uint64_t)nals * 2ULL <= (uint64_t)(INT_MAX - AV_INPUT_BUFFER_PADDING_SIZE)) {
            if (av_new_packet(pkt, (int)(len + nals * 2)) < 0) return -1;
            unsigned out = 0;
            pos = 0;
            while (pos < len) {
                uint32_t nl = ((uint32_t)data[pos] << 8) | (uint32_t)data[pos + 1];
                pkt->data[out] = 0; pkt->data[out + 1] = 0;
                pkt->data[out + 2] = 0; pkt->data[out + 3] = 1;
                memcpy(pkt->data + out + 4, data + pos + 2, nl);
                out += 4 + nl;
                pos += 2 + nl;
            }
            return 0;
        }
        /* 3. Check ISO/IEC 14496-15 hvcC configuration record */
        if (data[0] == 1 && len >= 23) {
            unsigned narr = data[22], hpos = 23, total_out = 0, hnals = 0;
            int ok_hvcc = (narr >= 1 && narr <= 32);
            for (unsigned a = 0; ok_hvcc && a < narr; ++a) {
                if (len - hpos < 3) { ok_hvcc = 0; break; }
                unsigned cnt = ((unsigned)data[hpos + 1] << 8) | data[hpos + 2];
                hpos += 3;
                for (unsigned k = 0; k < cnt; ++k) {
                    if (len - hpos < 2) { ok_hvcc = 0; break; }
                    unsigned nl = ((unsigned)data[hpos] << 8) | data[hpos + 1];
                    hpos += 2;
                    if (nl < 2 || nl > len - hpos) { ok_hvcc = 0; break; }
                    hpos += nl;
                    total_out += 4 + nl;
                    ++hnals;
                }
            }
            if (ok_hvcc && hpos == len && hnals > 0 &&
                total_out <= (unsigned)(INT_MAX - AV_INPUT_BUFFER_PADDING_SIZE)) {
                if (av_new_packet(pkt, (int)total_out) < 0) return -1;
                hpos = 23;
                unsigned out = 0;
                for (unsigned a = 0; a < narr; ++a) {
                    unsigned cnt = ((unsigned)data[hpos + 1] << 8) | data[hpos + 2];
                    hpos += 3;
                    for (unsigned k = 0; k < cnt; ++k) {
                        unsigned nl = ((unsigned)data[hpos] << 8) | data[hpos + 1];
                        hpos += 2;
                        pkt->data[out] = 0; pkt->data[out + 1] = 0;
                        pkt->data[out + 2] = 0; pkt->data[out + 3] = 1;
                        memcpy(pkt->data + out + 4, data + hpos, nl);
                        out += 4 + nl;
                        hpos += nl;
                    }
                }
                return 0;
            }
        }
    }
    if (av_new_packet(pkt, (int)len) < 0) return -1;
    memcpy(pkt->data, data, len);
    return 0;
}

typedef int (*gcl_av_emit_v2)(void *, int, int, const uint8_t *, int,
                              const uint8_t *, int, const uint8_t *, int,
                              int64_t, int, int);
typedef int (*gcl_av_emit_v3)(void *, int, int, const uint8_t *, int,
                              const uint8_t *, int, const uint8_t *, int,
                              int64_t, int, int, void *);

__declspec(dllexport) void gcl_av_frame_unref_v1(void *frame_ref) {
    if (frame_ref) {
        AVFrame *f = (AVFrame *)frame_ref;
        av_frame_free(&f);
    }
}

static int av_push_common(void *opaque, const uint8_t *data, unsigned len,
                          int64_t pts, gcl_av_emit emit_v1, gcl_av_emit_v2 emit_v2,
                          gcl_av_emit_v3 emit_v3, void *owner) {
    av_session *s=opaque;
    if (!s) return -1;
    /* Discontinuity reset without destroying parsed VPS/SPS/PPS or worker threads */
    if (!len && !data && !emit_v1 && !emit_v2 && !emit_v3) {
        avcodec_flush_buffers(s->ctx);
        s->packets=s->outputs=0;
        s->drained=0;
        return 0;
    }
    if ((!emit_v1 && !emit_v2 && !emit_v3) || len>INT_MAX-AV_INPUT_BUFFER_PADDING_SIZE || (len&&!data)) return -1;
    if (s->drained) {
        if (!len) return 0;
        avcodec_flush_buffers(s->ctx);
        s->packets=s->outputs=0;
        s->drained=0;
    }
    AVPacket *pkt=s->packet;
    if (len) {
        if (pack_input_packet(pkt,s->codec,data,len)<0) return -1;
        pkt->pts=pts;
        ++s->packets;
    }
    LONGLONG t_send = s->profile ? av_qpc_now() : 0;
    int rc=avcodec_send_packet(s->ctx,len?pkt:NULL);
    if (s->profile) {
        LONGLONG dt = av_qpc_now() - t_send;
        s->decode_ticks += dt;
        s->win_decode_ticks += dt;
    }
    av_packet_unref(pkt);
    if (rc==AVERROR_INVALIDDATA) {
        return 0;
    }
    if (rc==AVERROR_EOF && !len) {
        s->drained=1;
        return 0;
    }
    if (rc<0 && rc!=AVERROR(EAGAIN)) {
        return rc;
    }
    int skip_err=0;
    for (;;) {
        AVFrame *f=s->frame;
        LONGLONG t_recv = s->profile ? av_qpc_now() : 0;
        rc=avcodec_receive_frame(s->ctx,f);
        if (s->profile) {
            LONGLONG dt = av_qpc_now() - t_recv;
            s->decode_ticks += dt;
            s->win_decode_ticks += dt;
        }
        if (rc==AVERROR(EAGAIN) && len) {
            return 0;
        }
        if (rc==AVERROR_EOF && !len) {
            s->drained=1;
            fprintf(stderr,"[GCL6 AV] packets=%llu frames=%llu\n",s->packets,s->outputs);
            return 0;
        }
        if (rc==AVERROR_INVALIDDATA) {
            if (++skip_err<=32) continue;
            return 0;
        }
        if (rc<0) {
            return rc;
        }
        int w=f->width,h=f->height;
        int bit_depth=0,chroma_fmt=1,vsub_mul=1;
        switch (f->format) {
        case AV_PIX_FMT_YUV420P:
        case AV_PIX_FMT_YUVJ420P:
            bit_depth=8; chroma_fmt=1; vsub_mul=1; break;
        case AV_PIX_FMT_YUV420P10LE:
            bit_depth=10; chroma_fmt=1; vsub_mul=1; break;
        case AV_PIX_FMT_YUV420P12LE:
            bit_depth=12; chroma_fmt=1; vsub_mul=1; break;
        case AV_PIX_FMT_YUV422P:
        case AV_PIX_FMT_YUVJ422P:
            bit_depth=8; chroma_fmt=2; vsub_mul=2; break;
        case AV_PIX_FMT_YUV422P10LE:
            bit_depth=10; chroma_fmt=2; vsub_mul=2; break;
        case AV_PIX_FMT_YUV422P12LE:
            bit_depth=12; chroma_fmt=2; vsub_mul=2; break;
        case AV_PIX_FMT_YUV444P:
        case AV_PIX_FMT_YUVJ444P:
            bit_depth=8; chroma_fmt=3; vsub_mul=1; break;
        case AV_PIX_FMT_YUV444P10LE:
            bit_depth=10; chroma_fmt=3; vsub_mul=1; break;
        case AV_PIX_FMT_YUV444P12LE:
            bit_depth=12; chroma_fmt=3; vsub_mul=1; break;
        default:
            bit_depth=0; break;
        }
        int bps=(bit_depth>8)?2:1;
        int min_cw=(chroma_fmt==3)?w:(w/2);
        int valid=bit_depth>0 && w>=16 && h>=16 && w<=8192 && h<=8192 &&
            !((w|h)&1) && f->data[0] && f->data[1] && f->data[2] &&
            f->linesize[0]>=w*bps && f->linesize[1]>=min_cw*bps && f->linesize[2]>=min_cw*bps;
        int64_t out_pts=f->pts!=AV_NOPTS_VALUE ? f->pts :
                        (f->best_effort_timestamp!=AV_NOPTS_VALUE ? f->best_effort_timestamp : 0);
        int ok;
        if (emit_v3) {
            if (!valid) {
                av_frame_unref(f);
                ok = 0;
            } else {
                AVFrame *owned = av_frame_alloc();
                if (owned) {
                    av_frame_move_ref(owned, f);
                    int erc = emit_v3(owner, w, h, owned->data[0], owned->linesize[0],
                                      owned->data[1], owned->linesize[1],
                                      owned->data[2], owned->linesize[2],
                                      out_pts, bit_depth, chroma_fmt, owned);
                    if (erc != 2) av_frame_free(&owned);
                    ok = (erc > 0);
                } else {
                    int erc = emit_v3(owner, w, h, f->data[0], f->linesize[0],
                                      f->data[1], f->linesize[1],
                                      f->data[2], f->linesize[2],
                                      out_pts, bit_depth, chroma_fmt, NULL);
                    av_frame_unref(f);
                    ok = (erc > 0);
                }
            }
        } else if (emit_v2) {
            ok=valid && emit_v2(owner,w,h,f->data[0],f->linesize[0],
                f->data[1],f->linesize[1],f->data[2],f->linesize[2],
                out_pts,bit_depth,chroma_fmt);
            av_frame_unref(f);
        } else {
            ok=valid && emit_v1(owner,w,h,f->data[0],f->linesize[0],
                f->data[1],f->linesize[1]*vsub_mul,f->data[2],f->linesize[2]*vsub_mul,
                out_pts,bit_depth);
            av_frame_unref(f);
        }
        if (!ok) return -1;
        ++s->outputs;
        if (s->profile) {
            ++s->prof_frames;
            if ((s->prof_frames % 100ULL) == 0ULL && s->qpc_freq > 0) {
                double avg_ms = (1000.0 * (double)s->decode_ticks / (double)s->qpc_freq) / (double)s->prof_frames;
                double win_ms = (1000.0 * (double)s->win_decode_ticks / (double)s->qpc_freq) / 100.0;
                fprintf(stderr,"[GCL6 AV PROF] frames=%llu avg_decode_ms=%.3f win100_decode_ms=%.3f (threads=%d)\n",
                        s->prof_frames, avg_ms, win_ms, s->ctx->thread_count);
                fflush(stderr);
                s->win_decode_ticks = 0;
            }
        }
    }
}

__declspec(dllexport) int gcl_av_push_v1(void *opaque,const uint8_t *data,
        unsigned len,int64_t pts, gcl_av_emit emit, void *owner) {
    return av_push_common(opaque, data, len, pts, emit, NULL, NULL, owner);
}

__declspec(dllexport) int gcl_av_push_v2(void *opaque,const uint8_t *data,
        unsigned len,int64_t pts, gcl_av_emit_v2 emit, void *owner) {
    return av_push_common(opaque, data, len, pts, NULL, emit, NULL, owner);
}

__declspec(dllexport) int gcl_av_push_v3(void *opaque,const uint8_t *data,
        unsigned len,int64_t pts, gcl_av_emit_v3 emit, void *owner) {
    return av_push_common(opaque, data, len, pts, NULL, NULL, emit, owner);
}